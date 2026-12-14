const assert = require("node:assert/strict");
const fs = require("node:fs/promises");
const os = require("node:os");
const path = require("node:path");
const { spawn, execFile, execFileSync } = require("node:child_process");
const { promisify } = require("node:util");
const { setTimeout: delay } = require("node:timers/promises");
const { randomUUID } = require("node:crypto");
const { monitorEventLoopDelay } = require("node:perf_hooks");
const { after } = require("node:test");
const { preProcessFile } = require("@typescript/typescript6");
const { pollBrowserEndpoint } = require("./runtime-browser-endpoint.cjs");

const execFileAsync = promisify(execFile);
const desktopRoot = path.resolve(__dirname, "../..");
const outputLimit = 64 * 1024;
// Hosted Windows first launches took 5–10 seconds and one reached the 15-second
// limit before DevTools was ready; later launches stayed below two seconds.
// Allow cold startup within the unchanged command ceiling and fixture budget.
const defaultBrowserStartupTimeoutMs = process.platform === "win32" ? 30000 : 15000;
let fixtureCacheRoot;

function fixtureUsesBundledDev({ development = true, reactTransform = true, fixtureMiddleware, bundleWithMiddleware = false }) {
  // Data-only middleware may opt in. Source request interception and production
  // transport fixtures retain native ESM URLs by default.
  return development && reactTransform && (!fixtureMiddleware || bundleWithMiddleware);
}

async function fixtureCacheDirectory({ fixturePath, development = true, reactTransform = true, fixtureMiddleware, bundleWithMiddleware = false }) {
  assert.match(fixturePath, /^[a-z-]+\.html$/, "Fixture must be an HTML entry in tests/helpers");
  // Only compiled dependencies survive between this worker's scenarios. Each
  // invocation still owns a fresh server, browser profile and mounted React tree.
  fixtureCacheRoot ??= fs.mkdtemp(path.join(os.tmpdir(), "langame-reliability-browser-cache-"));
  return path.join(await fixtureCacheRoot,
    `${fixturePath}-${development ? "dev" : "production"}-${reactTransform ? "react" : "raw"}`
      + `-${fixtureUsesBundledDev({ development, reactTransform, fixtureMiddleware, bundleWithMiddleware }) ? "bundled" : "esm"}`);
}

async function removeFixtureCache() {
  if (fixtureCacheRoot) {
    await removeScratch(await fixtureCacheRoot);
    fixtureCacheRoot = undefined;
  }
}

after(removeFixtureCache);

function browserTimeBudgets({ fixtureTimeoutMs = 45000, browserStartupTimeoutMs = defaultBrowserStartupTimeoutMs } = {}) {
  assert.ok(Number.isSafeInteger(fixtureTimeoutMs) && fixtureTimeoutMs > 0 && fixtureTimeoutMs <= 240000,
    "Fixture timeout must be a positive integer at most 240 seconds");
  assert.ok(Number.isSafeInteger(browserStartupTimeoutMs) && browserStartupTimeoutMs > 0 && browserStartupTimeoutMs <= 30000,
    "Browser startup timeout must be a positive integer at most 30 seconds");
  // Preparation, startup and cleanup share the existing command ceiling.
  // A larger startup phase limit does not grant extra total execution time.
  return { fixtureTimeoutMs, browserStartupTimeoutMs, commandTimeoutMs: fixtureTimeoutMs + 35000 };
}

/** Endpoint discovery, CDP connection and viewport setup share one startup phase. */
function browserStartupBudget(startedAt, timeoutMs, commandDeadlineMs, exited) {
  const expires = Math.min(startedAt + timeoutMs, commandDeadlineMs);
  const controller = new AbortController();
  let active = true;
  exited.then((exit) => {
    if (active) controller.abort(new Error(`Browser exited during startup: ${JSON.stringify(exit)}`));
  });
  return {
    signal: controller.signal,
    remaining() {
      controller.signal.throwIfAborted();
      const remaining = Math.floor(expires - performance.now());
      assert.ok(remaining > 0, "Browser DevTools startup exhausted its total time budget");
      return remaining;
    },
    dispose() { active = false; },
  };
}

function sampleHostResources() {
  const cpus = os.cpus();
  return {
    sampled_at_ms: performance.now(),
    available_parallelism: os.availableParallelism(),
    logical_cpus: cpus.length,
    total_memory_bytes: os.totalmem(),
    free_memory_bytes: os.freemem(),
    cpu_total_ms: cpus.reduce((sum, cpu) => sum + Object.values(cpu.times).reduce((total, time) => total + time, 0), 0),
    cpu_idle_ms: cpus.reduce((sum, cpu) => sum + cpu.times.idle, 0),
  };
}

function hostResourceUsage(start, end) {
  const total = end.cpu_total_ms - start.cpu_total_ms;
  const idle = end.cpu_idle_ms - start.cpu_idle_ms;
  const valid = start.logical_cpus > 0 && start.logical_cpus === end.logical_cpus
    && Number.isFinite(total) && total > 0 && Number.isFinite(idle) && idle >= 0 && idle <= total;
  return {
    available_parallelism: start.available_parallelism,
    logical_cpus: start.logical_cpus,
    total_memory_bytes: start.total_memory_bytes,
    free_memory_start_bytes: start.free_memory_bytes,
    free_memory_end_bytes: end.free_memory_bytes,
    sampled_for_ms: Math.round(end.sampled_at_ms - start.sampled_at_ms),
    // System-wide CPU time during this interval, not this fixture's CPU share.
    system_cpu_busy_fraction: valid ? (total - idle) / total : null,
  };
}

async function deadline(promise, milliseconds, label) {
  let timer;
  try {
    return await Promise.race([
      promise,
      new Promise((_, reject) => {
        timer = setTimeout(() => reject(new Error(`${label} exceeded ${milliseconds} ms`)), milliseconds);
      }),
    ]);
  } finally {
    clearTimeout(timer);
  }
}

async function waitForBrowserEndpoint(endpointReady, exited, timeoutMs = defaultBrowserStartupTimeoutMs, portFile) {
  const polling = new AbortController();
  const candidates = [endpointReady,
    exited.then((exit) => { throw new Error(`Browser exited during startup: ${JSON.stringify(exit)}`); })];
  if (portFile) candidates.push(pollBrowserEndpoint(portFile.profileDirectory, {
    deadlineMs: performance.now() + timeoutMs, signal: polling.signal,
    onObservation: portFile.onObservation,
  }).then((endpoint) => { portFile.onEndpoint(endpoint); return endpoint; }));
  try {
    return await deadline(Promise.race(candidates), timeoutMs, "Browser DevTools startup");
  } finally {
    polling.abort();
  }
}

async function waitForFixtureReport({ session, url, result, exited, timeoutMs }) {
  const expires = performance.now() + timeoutMs;
  if (session) {
    const navigation = await session.command("Page.navigate", { url }, timeoutMs);
    assert.equal(navigation.errorText, undefined, "Fixture navigation failed");
  }
  const remaining = Math.ceil(expires - performance.now());
  assert.ok(remaining > 0, "Fixture navigation exhausted its total time budget");
  return deadline(Promise.race([
    result,
    exited.then((exit) => { throw new Error(`Browser exited before reporting: ${JSON.stringify(exit)}`); }),
  ]), remaining, "Real ReactDOM reliability fixture");
}

async function prepareFixtureServer(server, fixturePath, compilationErrors) {
  await server.listen();
  if (server.config.experimental.bundledDev) {
    // Bundled Vite resolves this hook after either output or a build error.
    // Both checks are necessary: a resolved initial build does not imply success.
    const bundled = server.environments.client.bundledDev;
    assert.equal(typeof bundled?.waitForInitialBuildFinish, "function", "Vite bundled-dev readiness hook changed");
    await bundled.waitForInitialBuildFinish();
    if (compilationErrors.length) throw new Error(`Fixture compilation failed: ${compilationErrors.join("; ")}`);
    assert.ok(bundled.hasBuildOutput, "Bundled fixture must produce initial output");
    const address = server.httpServer?.address();
    assert.ok(address && typeof address !== "string" && Number.isSafeInteger(address.port)
      && address.port > 0 && address.port <= 65535, "Bundled fixture must have a bound TCP port");
    // Bundled Vite generates its static client before port:0 is bound.
    // Regenerate its fallback address with the actual port; a failed initial
    // WebSocket must never fall back to :0 and then send through an unset socket.
    assert.equal(typeof bundled.storeStaticFiles, "function", "Vite bundled-dev client generation hook changed");
    server.config.server.port = address.port;
    await bundled.storeStaticFiles();
    return;
  }
  const entryUrl = `/tests/helpers/${fixturePath}`;
  const html = await fs.readFile(path.join(__dirname, fixturePath), "utf8");
  const transformed = await server.transformIndexHtml(entryUrl, html);
  const scripts = [...transformed.matchAll(/<script\b[^>]*\bsrc\s*=\s*["']([^"']+)["'][^>]*>/gi)];
  assert.ok(scripts.length > 0, "Fixture HTML must declare its entry scripts");
  const client = server.environments.client;
  // Vite's public idle promise is one-shot, so it cannot certify subsequent
  // warmups; check request ownership before inspecting pending transforms.
  assert.ok(client._pendingRequests instanceof Map, "Vite request ownership changed");
  const entryUrls = [];
  for (const [, src] of scripts) {
    const entry = new URL(src.replaceAll("&amp;", "&"), `http://fixture.local${entryUrl}`);
    assert.equal(entry.origin, "http://fixture.local", "Fixture entry scripts must remain local");
    const url = entry.pathname + entry.search;
    entryUrls.push(url);
    const result = await client.transformRequest(url);
    assert.ok(result && typeof result.code === "string", "Fixture entry did not transform");
  }
  async function drainTransforms() {
    for (;;) {
      if (compilationErrors.length) throw new Error(`Fixture compilation failed: ${compilationErrors.join("; ")}`);
      const requests = [...client._pendingRequests.values()].map(({ request }) => request);
      const optimizer = client.depsOptimizer;
      const processing = optimizer?.metadata.depInfoList.flatMap((dependency) => dependency.processing ? [dependency.processing] : []) ?? [];
      if (requests.length === 0 && !optimizer?.scanProcessing && processing.length === 0) break;
      await Promise.all([...requests, ...processing, ...(optimizer?.scanProcessing ? [optimizer.scanProcessing] : [])]);
      // Vite commits optimizer metadata on its own event-loop turn. Yield work,
      // not a fixed delay, and recheck newly discovered transforms and bundles.
      await new Promise((resolve) => setImmediate(resolve));
    }
    if (compilationErrors.length) throw new Error(`Fixture compilation failed: ${compilationErrors.join("; ")}`);
  }
  await drainTransforms();
  const modules = [];
  const visited = new Set();
  function enqueue(module) {
    if (visited.has(module)) return;
    visited.add(module);
    modules.push(module);
  }
  for (const url of entryUrls) {
    const module = await client.moduleGraph.getModuleByUrl(url);
    assert.ok(module, `Fixture entry is missing from the module graph: ${url}`);
    enqueue(module);
  }
  // Vite's graph also includes plugin watch files, which are not importable.
  // Follow actual ESM imports in transformed code, including lazy imports.
  for (let index = 0; index < modules.length;) {
    const wave = modules.slice(index, index + 4);
    index += wave.length;
    const dependencies = await Promise.all(wave.map(async (module) => {
      const result = module.transformResult ?? await client.transformRequest(module.url);
      assert.ok(result && typeof result.code === "string", `Fixture module did not transform: ${module.url}`);
      if (module.type === "css") return [];
      const imports = preProcessFile(result.code, true, false).importedFiles;
      const dependencies = [];
      for (const { fileName } of imports) {
        const url = new URL(fileName, new URL(module.url, "http://fixture.local"));
        if (url.origin !== "http://fixture.local") continue;
        const dependency = await client.moduleGraph.getModuleByUrl(decodeURI(url.pathname) + url.search);
        assert.ok(dependency, `Fixture import is missing from the module graph: ${url.pathname}${url.search}`);
        dependencies.push(dependency);
      }
      return dependencies;
    }));
    for (const imports of dependencies) for (const module of imports) enqueue(module);
  }
  await drainTransforms();
}

async function browserExecutable() {
  const explicit = process.env.LANGAME_RELIABILITY_BROWSER;
  const candidates = explicit ? [explicit] : [
    process.env.ProgramFiles && path.join(process.env.ProgramFiles, "Google/Chrome/Application/chrome.exe"),
    process.env["ProgramFiles(x86)"] && path.join(process.env["ProgramFiles(x86)"], "Microsoft/Edge/Application/msedge.exe"),
    process.env.LOCALAPPDATA && path.join(process.env.LOCALAPPDATA, "Google/Chrome/Application/chrome.exe"),
  ];
  for (const candidate of candidates.filter(Boolean)) {
    try {
      if ((await fs.stat(candidate)).isFile()) return path.resolve(candidate);
    } catch (error) {
      if (error.code !== "ENOENT") throw error;
    }
  }
  throw new Error("Chrome/Edge is required; set LANGAME_RELIABILITY_BROWSER to an installed executable");
}

async function browserCommand(endpoint, method, params = {}, timeoutMs = 3000, signal) {
  signal?.throwIfAborted();
  assert.ok(timeoutMs > 0, "CDP command requires a remaining time budget");
  const startedAt = performance.now();
  const progress = { socket_open_ms: null, command_sent_ms: null };
  const socket = new WebSocket(endpoint);
  let removeListeners = () => {};
  try {
    return await deadline(new Promise((resolve, reject) => {
      const failed = () => reject(new Error(`${method} connection failed`));
      const closed = () => reject(new Error(`${method} connection closed before response`));
      const aborted = () => reject(signal.reason);
      const opened = () => {
        try {
          progress.socket_open_ms = Math.round(performance.now() - startedAt);
          socket.send(JSON.stringify({ id: 1, method, params }));
          progress.command_sent_ms = Math.round(performance.now() - startedAt);
        } catch (error) { reject(error); }
      };
      const received = ({ data }) => {
        try {
          const message = JSON.parse(data);
          if (message.id !== 1) return;
          if (message.error) reject(new Error(JSON.stringify(message.error)));
          else resolve(message.result);
        } catch (error) { reject(error); }
      };
      socket.addEventListener("error", failed);
      socket.addEventListener("close", closed);
      socket.addEventListener("open", opened);
      socket.addEventListener("message", received);
      signal?.addEventListener("abort", aborted, { once: true });
      removeListeners = () => {
        socket.removeEventListener("error", failed);
        socket.removeEventListener("close", closed);
        socket.removeEventListener("open", opened);
        socket.removeEventListener("message", received);
        signal?.removeEventListener("abort", aborted);
      };
    }), timeoutMs, method);
  } catch (error) {
    error.message += `; CDP progress: ${JSON.stringify(progress)}`;
    throw error;
  } finally {
    removeListeners();
    socket.close();
  }
}

function browserLogEnvironment(scratch) {
  return { ...process.env, CHROME_LOG_FILE: path.join(scratch, "chrome_debug.log") };
}

async function readBrowserLog(scratch) {
  try {
    const handle = await fs.open(path.join(scratch, "chrome_debug.log"), "r");
    try {
      const info = await handle.stat();
      if (!info.isFile()) return { state: "not-file" };
      const bytes = Buffer.alloc(Math.min(info.size, outputLimit));
      const { bytesRead } = await handle.read(bytes, 0, bytes.length, Math.max(0, info.size - bytes.length));
      return { state: "read", truncated: info.size > outputLimit, tail: bytes.toString("utf8", 0, bytesRead) };
    } finally {
      await handle.close();
    }
  } catch (error) {
    return { state: error.code === "ENOENT" ? "missing" : "read-error", code: error.code ?? "UNKNOWN" };
  }
}

function browserNetworkDiagnostics(fixtureUrl) {
  const origin = new URL(fixtureUrl).origin;
  const requests = new Map();
  const failures = [];
  let droppedRequests = 0;
  let droppedFailures = 0;
  let observationErrors = 0;
  const enumValue = (value) => typeof value === "string" && /^[A-Za-z0-9_-]{1,128}$/.test(value) ? value : null;
  return {
    observe({ method, params }) {
      if (method === "Network.requestWillBeSent") {
        const url = new URL(params.request.url);
        if (url.origin !== origin) { requests.delete(params.requestId); return; }
        if (!requests.has(params.requestId) && requests.size === 256) {
          requests.delete(requests.keys().next().value);
          droppedRequests++;
        }
        requests.set(params.requestId, { path: url.pathname.slice(0, 500), type: enumValue(params.type), status: null });
      } else if (method === "Network.responseReceived") {
        const request = requests.get(params.requestId);
        if (request) request.status = params.response.status;
      } else if (method === "Network.loadingFinished") {
        requests.delete(params.requestId);
      } else if (method === "Network.loadingFailed") {
        const request = requests.get(params.requestId);
        requests.delete(params.requestId);
        if (!request) return;
        if (failures.length === 16) { failures.shift(); droppedFailures++; }
        failures.push({ ...request,
          error: /^net::ERR_[A-Z0-9_]+$/.test(params.errorText) ? params.errorText.slice(0, 128) : "unknown",
          canceled: params.canceled === true, blocked_reason: enumValue(params.blockedReason),
          cors_error: enumValue(params.corsErrorStatus?.corsError) });
      }
    },
    observationFailed() { observationErrors++; },
    snapshot() { return { failures: failures.map((failure) => ({ ...failure })),
      dropped_requests: droppedRequests, dropped_failures: droppedFailures, observation_errors: observationErrors }; },
  };
}

async function openViewportSession(endpoint, timeoutMs = 3000, signal, networkDiagnostics) {
  signal?.throwIfAborted();
  assert.ok(timeoutMs > 0, "Viewport connection requires a remaining time budget");
  const socket = new WebSocket(endpoint);
  let sequence = 0;
  let pending = false;
  let removeListeners = () => {};
  try {
    await deadline(new Promise((resolve, reject) => {
      const opened = () => resolve();
      const failed = () => reject(new Error("Viewport DevTools connection failed"));
      const aborted = () => reject(signal.reason);
      socket.addEventListener("open", opened);
      socket.addEventListener("error", failed);
      socket.addEventListener("close", failed);
      signal?.addEventListener("abort", aborted, { once: true });
      removeListeners = () => {
        socket.removeEventListener("open", opened);
        socket.removeEventListener("error", failed);
        socket.removeEventListener("close", failed);
        signal?.removeEventListener("abort", aborted);
      };
    }), timeoutMs, "Viewport DevTools connection");
  } catch (error) {
    socket.close();
    throw error;
  } finally {
    removeListeners();
  }
  const observeNetwork = ({ data }) => {
    try { networkDiagnostics.observe(JSON.parse(data)); }
    catch { networkDiagnostics.observationFailed(); }
  };
  const removeObserver = () => {
    socket.removeEventListener("message", observeNetwork);
    socket.removeEventListener("close", removeObserver);
  };
  if (networkDiagnostics) {
    socket.addEventListener("message", observeNetwork);
    socket.addEventListener("close", removeObserver);
  }
  return {
    isOpen() { return socket.readyState === WebSocket.OPEN; },
    async command(method, params = {}, timeoutMs = 3000, signal) {
      signal?.throwIfAborted();
      assert.ok(timeoutMs > 0, "Viewport command requires a remaining time budget");
      assert.equal(pending, false, "Viewport DevTools commands must remain sequential");
      assert.equal(socket.readyState, WebSocket.OPEN, "Viewport DevTools connection is closed");
      pending = true;
      const id = ++sequence;
      try {
        return await deadline(new Promise((resolve, reject) => {
          const failed = () => reject(new Error(`${method} connection closed`));
          const aborted = () => reject(signal.reason);
          const received = ({ data }) => {
            try {
              const message = JSON.parse(data);
              if (message.id !== id) return;
              if (message.error) reject(new Error(JSON.stringify(message.error)));
              else resolve(message.result);
            } catch (error) { reject(error); }
          };
          socket.addEventListener("message", received);
          socket.addEventListener("error", failed);
          socket.addEventListener("close", failed);
          signal?.addEventListener("abort", aborted, { once: true });
          removeListeners = () => {
            socket.removeEventListener("message", received);
            socket.removeEventListener("error", failed);
            socket.removeEventListener("close", failed);
            signal?.removeEventListener("abort", aborted);
          };
          socket.send(JSON.stringify({ id, method, params }));
        }), timeoutMs, method);
      } catch (error) {
        removeObserver();
        socket.close();
        throw error;
      } finally {
        removeListeners();
        pending = false;
      }
    },
    close() { removeObserver(); socket.close(); },
  };
}

async function verifyViewport(session, expected, waitForResize = false, timeoutMs = 3000, signal) {
  const evaluated = await session.command("Runtime.evaluate", {
    expression: waitForResize ? `new Promise(resolve => {
      const measure = () => {
        if (innerWidth !== ${expected.width} || innerHeight !== ${expected.height}) return;
        removeEventListener("resize", measure);
        resolve({ width: innerWidth, height: innerHeight });
      };
      addEventListener("resize", measure);
      measure();
    })` : "({ width: innerWidth, height: innerHeight })",
    awaitPromise: waitForResize, returnByValue: true,
  }, timeoutMs, signal);
  assert.equal(evaluated.exceptionDetails, undefined, "CSS viewport inspection failed");
  const actual = evaluated.result?.value;
  assert.deepEqual(actual, expected, "Browser CSS viewport must match the requested dimensions");
  return actual;
}

async function browserProcessSnapshot(endpoint, pid) {
  const processes = await browserCommand(endpoint, "SystemInfo.getProcessInfo");
  assert.ok(Array.isArray(processes?.processInfo), "DevTools did not return a process snapshot");
  const pids = processes.processInfo.map((entry) => entry?.id);
  assert.ok(pids.includes(pid), "DevTools must identify the browser process owned by this test");
  assert.ok(pids.every((id) => Number.isSafeInteger(id) && id > 0), "DevTools returned an invalid process identity");
  return [...new Set(pids)];
}

function alive(pid) {
  try { process.kill(pid, 0); return true; } catch (error) {
    if (error.code === "ESRCH") return false;
    throw error;
  }
}

function remainingCleanupTime(cleanupDeadlineMs) {
  assert.ok(Number.isFinite(cleanupDeadlineMs), "Browser cleanup requires its shared command deadline");
  const remaining = Math.ceil(cleanupDeadlineMs - performance.now());
  assert.ok(remaining > 0, "Owned browser cleanup exhausted its shared command time budget");
  return remaining;
}

async function waitForBrowserProcesses(pids, cleanupDeadlineMs) {
  while (pids.some(alive)) {
    const remaining = remainingCleanupTime(cleanupDeadlineMs);
    await new Promise((resolve) => setTimeout(resolve, Math.min(25, remaining)));
  }
}

async function closeBrowser(child, exited, endpoint, cleanupDeadlineMs) {
  if (child.exitCode !== null || child.signalCode !== null || !child.pid) return null;
  if (endpoint) {
    let socket;
    try {
      const connectionTimeoutMs = Math.min(2000, remainingCleanupTime(cleanupDeadlineMs));
      socket = new WebSocket(endpoint);
      await deadline(new Promise((resolve, reject) => {
        socket.addEventListener("error", () => reject(new Error("Browser.close connection failed")));
        socket.addEventListener("open", () => {
          socket.send(JSON.stringify({ id: 1, method: "Browser.close" }));
          resolve();
        }, { once: true });
      }), connectionTimeoutMs, "Browser.close connection");
      await deadline(exited, Math.min(3000, remainingCleanupTime(cleanupDeadlineMs)), "Browser.close");
    } catch {
      // The fallback below terminates only this still-running process and its tree.
    } finally {
      socket?.close();
    }
  }
  let terminationError = null;
  if (child.exitCode === null && child.signalCode === null) {
    try {
      if (process.platform === "win32") {
        await execFileAsync("taskkill.exe", ["/PID", String(child.pid), "/T", "/F"], {
          // Preserve the one owned termination attempt even if the observation
          // budget is exhausted. The unchanged command watchdog remains final.
          windowsHide: true, timeout: 5000, maxBuffer: outputLimit,
        });
      } else {
        process.kill(-child.pid, "SIGKILL");
      }
    } catch (error) {
      terminationError = error;
    }
  }
  try {
    // taskkill requests asynchronous Windows termination. Keep observing the
    // original ChildProcess exit callback within the existing command ceiling;
    // neither taskkill success nor a PID health check proves that handle exited.
    await deadline(exited, remainingCleanupTime(cleanupDeadlineMs), "Owned browser process exit");
  } catch (error) {
    throw terminationError ? new AggregateError([terminationError, error],
      `Browser termination and exit observation failed: ${terminationError}; ${error}`) : error;
  }
  return terminationError;
}

async function confirmBrowserExit(child, processIds, processSnapshotKnown, terminationError, cleanupDeadlineMs, closed) {
  let phase = "Browser tree exit";
  try {
    if (!child?.pid) return true;
    if (processSnapshotKnown) {
      assert.ok(processIds.includes(child.pid), "The process snapshot must include the owned browser root");
      await waitForBrowserProcesses(processIds, cleanupDeadlineMs);
      if (child.exitCode !== null || child.signalCode !== null) {
        // Root exit and a CDP PID snapshot can precede closure of inherited
        // stderr. Wait for ChildProcess.close before deleting its log/profile.
        phase = "Browser stdio close";
        await deadline(closed, remainingCleanupTime(cleanupDeadlineMs), "Owned browser stdio close");
        return true;
      }
    }
  } catch (error) {
    throw terminationError ? new AggregateError([terminationError, error],
      `${phase} could not be verified: ${terminationError}; ${error}`) : error;
  }
  if (terminationError) throw terminationError;
  return false;
}

async function removeScratch(scratch) {
  const parent = path.resolve(os.tmpdir());
  const target = path.resolve(scratch);
  assert.equal(path.dirname(target), parent, "Scratch must be a direct child of os.tmpdir()");
  assert.ok(path.basename(target).startsWith("langame-reliability-browser-"));
  assert.equal((await fs.lstat(target)).isSymbolicLink(), false, "Scratch root must not be a link");
  await fs.rm(target, { recursive: true, force: false, maxRetries: 5, retryDelay: 100 });
  await assert.rejects(fs.stat(target), { code: "ENOENT" });
}

async function runBrowserFixture({ fixturePath = "runtime-browser.html", keyboard = false, pointer = false, screenshotPath, viewport,
  deviceScaleFactor = 1, reducedMotion, fontSelector, development = true, reactTransform = true, contentSecurityPolicy, fixtureMiddleware,
  bundleWithMiddleware = false, fixtureCleanup = false, fixtureTimeoutMs = 45000, browserStartupTimeoutMs = defaultBrowserStartupTimeoutMs } = {}) {
  assert.match(fixturePath, /^[a-z-]+\.html$/, "Fixture must be an HTML entry in tests/helpers");
  const { commandTimeoutMs } = browserTimeBudgets({ fixtureTimeoutMs, browserStartupTimeoutMs });
  // Automatic desktop fitting can render at 0.75 physical pixels per CSS pixel
  // on 1080p displays, independently of the Windows DPI setting.
  assert.ok(Number.isFinite(deviceScaleFactor) && deviceScaleFactor >= 0.75 && deviceScaleFactor <= 3,
    "Device scale factor must be between 0.75 and 3");
  assert.ok(viewport || deviceScaleFactor === 1, "DPI emulation requires an explicit CSS viewport");
  assert.ok(reducedMotion === undefined || (viewport && ["reduce", "no-preference"].includes(reducedMotion)),
    "Motion emulation requires an explicit viewport and a supported preference");
  if (fontSelector !== undefined) {
    assert.ok(viewport && typeof fontSelector === "string" && fontSelector.length > 0 && fontSelector.length <= 200,
      "Font inspection requires a viewport and a bounded DOM selector");
  }
  if (viewport) {
    for (const dimension of [viewport.width, viewport.height]) {
      assert.ok(Number.isInteger(dimension) && dimension >= 320 && dimension <= 4096, "Viewport dimensions must be bounded CSS pixels");
    }
  }
  const windowSize = viewport ?? (screenshotPath ? { width: 1280, height: 900 } : null);
  const executable = await browserExecutable();
  const scratch = await fs.mkdtemp(path.join(os.tmpdir(), "langame-reliability-browser-"));
  const nonce = randomUUID();
  let server;
  let child;
  let exited;
  let closed;
  let endpoint;
  let pageTargetId;
  let viewportSession;
  let networkDiagnostics;
  let browserStartedAt;
  let startupResourceStart;
  let terminationError = null;
  const startup = { timeout_ms: browserStartupTimeoutMs, endpoint_ready_ms: null, endpoint_source: null,
    devtools_port_file: null, viewport_ready_ms: null,
    fixture_requested_ms: null, exit: null, stdio_closed_ms: null, browser_product: null, host_resources: null };
  function finishStartupObservation() {
    if (startupResourceStart && !startup.host_resources) {
      startup.host_resources = hostResourceUsage(startupResourceStart, sampleHostResources());
    }
  }
  let stderr = "";
  let browserLog;
  let report;
  let failure;
  let processIds = [];
  let processSnapshotKnown = false;
  let retainedScratch = null;
  const cleanupErrors = [];
  async function pageEndpoint(waitForTarget = false, startupBudget = null) {
    assert.ok(endpoint, "Browser DevTools endpoint is not ready");
    const browserUrl = new URL(endpoint);
    const expires = performance.now() + 5000;
    do {
      const timeoutMs = startupBudget ? startupBudget.remaining() : 3000;
      const timeoutSignal = AbortSignal.timeout(timeoutMs);
      const signal = startupBudget ? AbortSignal.any([startupBudget.signal, timeoutSignal]) : timeoutSignal;
      const response = await fetch(`http://${browserUrl.host}/json/list`, { signal });
      assert.equal(response.ok, true);
      const target = (await response.json()).find((page) => page.type === "page"
        && (pageTargetId ? page.id === pageTargetId : page.url.includes(nonce)));
      if (target?.webSocketDebuggerUrl) return target.webSocketDebuggerUrl;
      assert.ok(waitForTarget && (startupBudget || performance.now() < expires), "Owned fixture page was not found");
      await delay(startupBudget ? Math.min(25, startupBudget.remaining()) : 25, undefined,
        startupBudget ? { signal: startupBudget.signal } : undefined);
    } while (true);
  }
  // This is a hard bound even if a library retains an open handle after an error.
  // Normal failures run the asynchronous cleanup below before this last resort.
  const commandDeadlineMs = performance.now() + commandTimeoutMs;
  // The browser root and its observed descendants share the command's remaining
  // budget. Reserve the existing server-close limit and one second for scratch
  // removal; the hard watchdog still bounds every phase to the same total time.
  const browserCleanupDeadlineMs = commandDeadlineMs - 6000;
  const watchdog = setTimeout(() => {
    console.error(`Browser reliability exceeded its ${commandTimeoutMs / 1000}-second command deadline`,
      JSON.stringify({ fixturePath, startup, error: failure?.message }));
    if (child?.pid && child.exitCode === null && child.signalCode === null) {
      try {
        if (process.platform === "win32") {
          execFileSync("taskkill.exe", ["/PID", String(child.pid), "/T", "/F"], {
            windowsHide: true, timeout: 5000, stdio: "ignore",
          });
        } else process.kill(-child.pid, "SIGKILL");
      } catch (error) { console.error(`Owned browser termination failed: ${error}`); }
    }
    process.exit(1);
  }, commandTimeoutMs);
  watchdog.unref();
  try {
    const [{ createServer, createLogger }, { default: react }] = await Promise.all([import("vite"), import("@vitejs/plugin-react")]);
    const compilationErrors = [];
    const logger = createLogger("error");
    const logError = logger.error.bind(logger);
    logger.error = (message, options) => {
      if (compilationErrors.length < 8) compilationErrors.push(String(message).slice(0, 1000));
      logError(message, options);
    };
    let receiveReport;
    let rejectReport;
    const result = new Promise((resolve, reject) => { receiveReport = resolve; rejectReport = reject; });
    // Observe early middleware failures while the server is still starting.
    result.catch(() => {});
    server = await createServer({
      configFile: false,
      ...(fixtureUsesBundledDev({ development, reactTransform, fixtureMiddleware, bundleWithMiddleware }) ? {
        experimental: { bundledDev: true },
        input: `tests/helpers/${fixturePath}`,
      } : {}),
      root: desktopRoot,
      cacheDir: await fixtureCacheDirectory({ fixturePath, development, reactTransform, fixtureMiddleware, bundleWithMiddleware }),
      appType: "mpa",
      optimizeDeps: { entries: [`tests/helpers/${fixturePath}`] },
      logLevel: "error",
      customLogger: logger,
      define: { "import.meta.env.DEV": JSON.stringify(development) },
      resolve: { alias: { "@tauri-apps/api/event": path.join(__dirname, "runtime-browser-events.ts") } },
      server: { host: "127.0.0.1", port: 0, strictPort: true, hmr: false,
        ...(contentSecurityPolicy ? { headers: { "Content-Security-Policy": contentSecurityPolicy } } : {}) },
      plugins: [...(reactTransform ? [react()] : []), {
        name: "runtime-reliability-result",
        configureServer(vite) {
          if (fixtureMiddleware) vite.middlewares.use(fixtureMiddleware);
          vite.middlewares.use((request, response, next) => {
            if (request.url?.split("?")[0] === `/tests/helpers/${fixturePath}`) {
              startup.fixture_requested_ms ??= Math.round(performance.now() - browserStartedAt);
            }
            if (keyboard && request.url?.startsWith(`/__reliability_key/${nonce}/`)) {
              if (request.method !== "POST") { response.writeHead(405).end(); return; }
              const key = request.url.split("/").at(-1);
              const codes = { Tab: 9, Escape: 27, Enter: 13, End: 35 };
              if (!Object.hasOwn(codes, key)) { response.writeHead(400).end(); return; }
              void (async () => {
                const page = await pageEndpoint();
                const params = { key, code: key, windowsVirtualKeyCode: codes[key] };
                await browserCommand(page, "Input.dispatchKeyEvent", { ...params, type: "keyDown",
                  ...(key === "Enter" ? { text: "\r", unmodifiedText: "\r" } : {}) });
                await browserCommand(page, "Input.dispatchKeyEvent", { ...params, type: "keyUp" });
                response.writeHead(204).end();
              })().catch((error) => { rejectReport(error); response.writeHead(500).end(); });
              return;
            }
            if (pointer && request.url === `/__reliability_pointer/${nonce}`) {
              if (request.method !== "POST") { response.writeHead(405).end(); return; }
              let body = "";
              let oversized = false;
              request.setEncoding("utf8");
              request.on("error", rejectReport);
              request.on("data", (chunk) => {
                body += chunk;
                if (Buffer.byteLength(body) > 1024) {
                  oversized = true;
                  response.writeHead(413).end();
                  request.destroy();
                }
              });
              request.on("end", () => {
                if (oversized) return;
                let event;
                try { event = JSON.parse(body); } catch { response.writeHead(400).end(); return; }
                if (!event || typeof event !== "object" || Array.isArray(event)
                  || Object.keys(event).some((key) => !["type", "x", "y", "deltaX", "deltaY"].includes(key))
                  || !["move", "click", "wheel", "drag"].includes(event.type)
                  || (event.type === "drag" ? ![event.deltaX, event.deltaY].every((value) => Number.isFinite(value) && Math.abs(value) <= 2048)
                    : event.deltaX !== undefined || (event.type === "wheel" ? !Number.isFinite(event.deltaY) || Math.abs(event.deltaY) > 1200 : event.deltaY !== undefined))
                  || ![event.x, event.y].every((value) => Number.isFinite(value) && value >= 0 && value <= 4096)) {
                  response.writeHead(400).end(); return;
                }
                void (async () => {
                  const page = await pageEndpoint();
                  const params = { x: event.x, y: event.y, pointerType: "mouse" };
                  await browserCommand(page, "Input.dispatchMouseEvent", { ...params, type: "mouseMoved", button: "none" });
                  if (event.type === "wheel") await browserCommand(page, "Input.dispatchMouseEvent", {
                    ...params, type: "mouseWheel", deltaX: 0, deltaY: event.deltaY,
                  });
                  if (event.type === "click" || event.type === "drag") {
                    await browserCommand(page, "Input.dispatchMouseEvent", {
                      ...params, type: "mousePressed", button: "left", buttons: 1, clickCount: 1,
                    });
                    if (event.type === "drag") {
                      params.x += event.deltaX; params.y += event.deltaY;
                      await browserCommand(page, "Input.dispatchMouseEvent", {
                        ...params, type: "mouseMoved", button: "left", buttons: 1,
                      });
                    }
                    await browserCommand(page, "Input.dispatchMouseEvent", {
                      ...params, type: "mouseReleased", button: "left", buttons: 0, clickCount: 1,
                    });
                  }
                  response.writeHead(204).end();
                })().catch((error) => { rejectReport(error); response.writeHead(500).end(); });
              });
              return;
            }
            if (request.url !== `/__reliability_result/${nonce}`) return next();
            if (request.method !== "POST") { response.writeHead(405).end(); return; }
            let body = "";
            let oversized = false;
            request.setEncoding("utf8");
            request.on("error", rejectReport);
            request.on("data", (chunk) => {
              body += chunk;
              if (Buffer.byteLength(body) > outputLimit) {
                oversized = true;
                rejectReport(new Error("Browser report exceeded its byte budget"));
                request.destroy();
              }
            });
            request.on("end", () => {
              if (oversized) return;
              try {
                receiveReport(JSON.parse(body));
                response.writeHead(204).end();
              } catch (error) {
                rejectReport(error);
                response.writeHead(400).end();
              }
            });
          });
        },
      }],
    });
    const preparationStartedAt = performance.now();
    await deadline(prepareFixtureServer(server, fixturePath, compilationErrors), 15000, "Fixture server startup");
    startup.fixture_preparation_ms = Math.round(performance.now() - preparationStartedAt);
    const address = server.httpServer.address();
    assert.ok(address && typeof address !== "string");
    const url = `http://127.0.0.1:${address.port}/tests/helpers/${fixturePath}?nonce=${nonce}`;
    let receiveEndpoint;
    const endpointReady = new Promise((resolve) => { receiveEndpoint = resolve; });
    function publishEndpoint(value, source) {
      if (endpoint) return;
      endpoint = value;
      startup.endpoint_source = source;
      startup.endpoint_ready_ms = Math.round(performance.now() - browserStartedAt);
      if (!viewport || startup.viewport_ready_ms !== null) finishStartupObservation();
      receiveEndpoint(endpoint);
    }
    startupResourceStart = sampleHostResources();
    browserStartedAt = performance.now();
    child = spawn(executable, [
      // Keep the observed Edge compatibility relaunch from detaching the owned
      // browser PID and its DevTools stderr pipe from this fixture.
      ...(path.basename(executable).toLowerCase() === "msedge.exe" ? ["--edge-skip-compat-layer-relaunch"] : []),
      "--headless", "--remote-debugging-port=0", "--remote-debugging-address=127.0.0.1",
      // Loopback fixtures must not wait for the host's system PAC initialization.
      "--no-proxy-server",
      ...(windowSize ? [`--window-size=${windowSize.width},${windowSize.height}`, "--force-device-scale-factor=1"] : []),
      `--user-data-dir=${path.join(scratch, "profile")}`, "--no-first-run", "--no-default-browser-check",
      "--disable-background-networking", "--enable-logging", "--v=1", viewport ? "about:blank" : url,
    ], { windowsHide: true, detached: process.platform !== "win32", stdio: ["ignore", "ignore", "pipe"],
      env: browserLogEnvironment(scratch) });
    closed = new Promise((resolve) => {
      child.once("close", () => {
        startup.stdio_closed_ms = Math.round(performance.now() - browserStartedAt);
        resolve();
      });
    });
    exited = new Promise((resolve) => {
      child.once("error", (error) => {
        startup.exit = { error: String(error), elapsed_ms: Math.round(performance.now() - browserStartedAt) };
        resolve({ error });
      });
      child.once("exit", (code, signal) => {
        startup.exit = { code, signal, elapsed_ms: Math.round(performance.now() - browserStartedAt) };
        resolve({ code, signal });
      });
    });
    child.stderr.on("data", (data) => {
      stderr = (stderr + data.toString()).slice(-outputLimit);
      const value = stderr.match(/DevTools listening on (ws:\/\/127\.0\.0\.1:\d+\/devtools\/browser\/[\w-]+)/)?.[1];
      if (value) publishEndpoint(value, "stderr");
    });
    const startupBudget = browserStartupBudget(browserStartedAt, browserStartupTimeoutMs, browserCleanupDeadlineMs, exited);
    try {
      await waitForBrowserEndpoint(endpointReady, exited, startupBudget.remaining(), {
        profileDirectory: path.join(scratch, "profile"),
        onObservation: (observation) => { startup.devtools_port_file = observation; },
        onEndpoint: (value) => publishEndpoint(value, "port-file"),
      });
      if (viewport) {
        // A CDP-created blank target needs no HTTP request before emulation is set.
        const target = await browserCommand(endpoint, "Target.createTarget", { url: "about:blank" },
          startupBudget.remaining(), startupBudget.signal);
        assert.ok(typeof target.targetId === "string" && target.targetId.length > 0, "Viewport target was not created");
        pageTargetId = target.targetId;
        const targetEndpoint = await pageEndpoint(true, startupBudget);
        networkDiagnostics = browserNetworkDiagnostics(url);
        viewportSession = await openViewportSession(targetEndpoint, startupBudget.remaining(), startupBudget.signal, networkDiagnostics);
        await viewportSession.command("Network.enable", {}, startupBudget.remaining(), startupBudget.signal);
        // Window size includes browser chrome. Keep this session connected because
        // Chromium clears device metrics when its owning DevTools client detaches.
        await viewportSession.command("Emulation.setDeviceMetricsOverride", {
          width: viewport.width, height: viewport.height, deviceScaleFactor, mobile: false,
        }, startupBudget.remaining(), startupBudget.signal);
        await verifyViewport(viewportSession, viewport, true, startupBudget.remaining(), startupBudget.signal);
        if (reducedMotion !== undefined) {
          await viewportSession.command("Emulation.setEmulatedMedia", {
            features: [{ name: "prefers-reduced-motion", value: reducedMotion }],
          }, startupBudget.remaining(), startupBudget.signal);
          const motion = await viewportSession.command("Runtime.evaluate", {
            expression: "matchMedia('(prefers-reduced-motion: reduce)').matches", returnByValue: true,
          }, startupBudget.remaining(), startupBudget.signal);
          assert.equal(motion.exceptionDetails, undefined, "Motion preference inspection failed");
          assert.equal(motion.result?.value, reducedMotion === "reduce", "Browser motion preference must match the scenario");
        }
        startup.viewport_ready_ms = Math.round(performance.now() - browserStartedAt);
        finishStartupObservation();
      }
    } finally { startupBudget.dispose(); }
    const fixtureResourceStart = sampleHostResources();
    const fixtureLoopDelay = monitorEventLoopDelay({ resolution: 20 });
    fixtureLoopDelay.enable();
    try {
      report = await waitForFixtureReport({ session: viewportSession, url, result, exited, timeoutMs: fixtureTimeoutMs });
    } finally {
      fixtureLoopDelay.disable();
      startup.fixture_wait = {
        ...hostResourceUsage(fixtureResourceStart, sampleHostResources()),
        node_event_loop_max_delay_ms: fixtureLoopDelay.count > 0 ? fixtureLoopDelay.max / 1e6 : null,
      };
    }
    assert.equal(report.status, "passed", report.error || JSON.stringify(report));
    assert.ok(endpoint, "Browser did not publish its isolated DevTools endpoint");
    processIds = await browserProcessSnapshot(endpoint, child.pid);
    processSnapshotKnown = true;
    const version = await browserCommand(endpoint, "Browser.getVersion");
    startup.browser_product = version.product;
    report.browser_product = version.product;
    report.browser_executable = path.basename(executable);
    if (viewportSession) {
      report.viewport = await verifyViewport(viewportSession, viewport);
      const motion = await viewportSession.command("Runtime.evaluate", {
        expression: "matchMedia('(prefers-reduced-motion: reduce)').matches", returnByValue: true,
      });
      assert.equal(motion.exceptionDetails, undefined, "Fixture motion preference inspection failed");
      report.reduced_motion = motion.result?.value;
      if (reducedMotion !== undefined) {
        assert.equal(report.reduced_motion, reducedMotion === "reduce", "Fixture must retain its requested motion preference");
      }
      const scale = await viewportSession.command("Runtime.evaluate", {
        expression: "devicePixelRatio", returnByValue: true,
      });
      assert.equal(scale.exceptionDetails, undefined, "DPI inspection failed");
      assert.equal(scale.result?.value, deviceScaleFactor, "Browser DPR must match the requested scale");
      report.device_scale_factor = scale.result.value;
      if (fontSelector) {
        await viewportSession.command("DOM.enable");
        await viewportSession.command("CSS.enable");
        const document = await viewportSession.command("DOM.getDocument");
        const node = await viewportSession.command("DOM.querySelector", { nodeId: document.root.nodeId, selector: fontSelector });
        assert.ok(node.nodeId, "Font inspection target must exist");
        const rendered = await viewportSession.command("CSS.getPlatformFontsForNode", { nodeId: node.nodeId });
        report.platform_fonts = rendered.fonts;
      }
    }
    if (screenshotPath) {
      assert.equal(path.isAbsolute(screenshotPath), true, "Screenshot output must be absolute");
      const repository = path.resolve(desktopRoot, "../..");
      const relative = path.relative(repository, screenshotPath);
      assert.ok(relative.startsWith(`..${path.sep}`) || path.isAbsolute(relative), "Screenshot output must be outside the repository");
      const capture = await browserCommand(await pageEndpoint(), "Page.captureScreenshot", { format: "png" });
      await fs.writeFile(screenshotPath, Buffer.from(capture.data, "base64"));
    }
  } catch (error) {
    failure = error;
    finishStartupObservation();
    startup.failed_after_ms = browserStartedAt === undefined ? null : Math.round(performance.now() - browserStartedAt);
    if (endpoint && child?.exitCode === null && child.signalCode === null && !startup.browser_product) {
      try { startup.browser_product = (await browserCommand(endpoint, "Browser.getVersion")).product; }
      catch (versionError) { startup.version_error = String(versionError); }
    }
    if (endpoint && child?.exitCode === null && child.signalCode === null) {
      try {
        const evaluation = {
          expression: `({ path: location.pathname, ready_state: document.readyState,
            reduced_motion: matchMedia('(prefers-reduced-motion: reduce)').matches,
            forced_colors: matchMedia('(forced-colors: active)').matches,
            fixture_text: document.getElementById('fixture')?.textContent?.slice(0, 1000) ?? null,
            scripts: [...document.scripts].slice(0, 8).map(script => script.src && new URL(script.src).pathname),
            script_resources: performance.getEntriesByType('resource')
              .filter(resource => resource.initiatorType === 'script' || resource.initiatorType === 'link')
              .slice(-24).map(resource => {
                const url = new URL(resource.name);
                return { path: url.pathname.slice(0, 500), status: resource.responseStatus ?? null,
                  duration_ms: Math.round(resource.duration),
                  start_ms: Math.round(resource.startTime), fetch_ms: Math.round(resource.fetchStart),
                  request_ms: Math.round(resource.requestStart), response_ms: Math.round(resource.responseStart),
                  end_ms: Math.round(resource.responseEnd), transfer_bytes: resource.transferSize,
                  version: url.searchParams.get('v')?.match(/^[a-f0-9]{8,64}$/i)?.[0] ?? null };
              }),
            resource_count: performance.getEntriesByType('resource').length })`,
          returnByValue: true,
        };
        // The same CDP stream delivers earlier network events before this reply.
        // The fixture's HTTP result can otherwise overtake its failure event.
        const page = viewportSession?.isOpen()
          ? await viewportSession.command("Runtime.evaluate", evaluation)
          : await browserCommand(await pageEndpoint(), "Runtime.evaluate", evaluation);
        startup.page_at_failure = page.exceptionDetails ? { exception: page.exceptionDetails.text } : page.result?.value;
      } catch (pageError) { startup.page_observation_error = String(pageError); }
    }
    if (networkDiagnostics) startup.network_at_failure = networkDiagnostics.snapshot();
  } finally {
    let treeExited = false;
    let exitVerificationFailed = false;
    // Capture the mounted fixture first, then let React finish its own cleanup
    // and report errors from the page and its preview frames before browser exit.
    if (fixtureCleanup && startup.fixture_requested_ms !== null && endpoint && child?.exitCode === null && child.signalCode === null) {
      try {
        const result = await browserCommand(await pageEndpoint(), "Runtime.evaluate", {
          expression: "globalThis.__reliabilityFixtureCleanup()", awaitPromise: true, returnByValue: true,
        });
        assert.equal(result.exceptionDetails, undefined, "Fixture React cleanup failed");
        const cleanup = result.result?.value;
        assert.ok(cleanup && Array.isArray(cleanup.browser_errors), "Fixture must report cleanup errors");
        assert.deepEqual(cleanup.browser_errors, [], "Fixture or preview emitted errors before cleanup");
        assert.equal(cleanup.native_dialogs, 0, "Fixture or preview invoked a native dialog");
        if (report) report.fixture_cleanup = cleanup;
      } catch (error) { cleanupErrors.push(error); }
    }
    // A failed/timed-out page may not have reached the normal snapshot step.
    // Try again before Browser.close removes our opportunity to observe its tree.
    if (!processSnapshotKnown && endpoint && child?.pid && child.exitCode === null && child.signalCode === null) {
      try {
        processIds = await browserProcessSnapshot(endpoint, child.pid);
        processSnapshotKnown = true;
      } catch (error) { cleanupErrors.push(error); }
    }
    if (viewportSession) viewportSession.close();
    if (child) {
      try { terminationError = await closeBrowser(child, exited, endpoint, browserCleanupDeadlineMs); }
      catch (error) { cleanupErrors.push(error); }
    }
    try {
      treeExited = await confirmBrowserExit(child, processIds, processSnapshotKnown, terminationError, browserCleanupDeadlineMs, closed);
    } catch (error) { exitVerificationFailed = true; cleanupErrors.push(error); }
    if (server) {
      try { await deadline(server.close(), 5000, "Fixture server shutdown"); } catch (error) { cleanupErrors.push(error); }
    }
    // Read diagnostics before deleting an exited browser's profile. File errors
    // are observations only and must not replace the original test failure.
    if (failure || cleanupErrors.length || !treeExited) browserLog = await readBrowserLog(scratch);
    // Retain the profile if process exit or stdio closure could not be verified.
    if (treeExited) {
      try { await removeScratch(scratch); } catch (error) {
        retainedScratch = scratch;
        cleanupErrors.push(error);
        browserLog ??= await readBrowserLog(scratch);
      }
    } else {
      retainedScratch = scratch;
      const reason = exitVerificationFailed ? "Owned browser cleanup verification failed" : "Owned browser process-tree exit is unverified";
      cleanupErrors.push(new Error(`${reason}; retained fixture scratch: ${scratch}`));
    }
  }
  // This fixture has completed its bounded cleanup; its timer must not outlive
  // either a successful return or a failure caught by a subsequent test.
  clearTimeout(watchdog);
  if (failure || cleanupErrors.length) {
    throw Object.assign(new AggregateError([failure, ...cleanupErrors].filter(Boolean),
      `Browser reliability failed: ${[failure, ...cleanupErrors].filter(Boolean).map(String).join("; ")}\nBrowser startup: ${JSON.stringify(startup)}\nBrowser log: ${JSON.stringify(browserLog)}\n${stderr}`),
    { retainedScratch, browserPid: child?.pid, browserExecutable: path.basename(executable), browserStartup: startup,
      browserTerminationDiagnostic: terminationError ? String(terminationError) : null,
      browserExited: !child?.pid || child.exitCode !== null || child.signalCode !== null });
  }
  return { ...report, browser_startup: startup, browser_termination_diagnostic: terminationError ? String(terminationError) : null,
    browser_processes_observed: processIds.length, browser_processes_remaining: 0, browser_exited: true, scratch_removed: true };
}

module.exports = { runBrowserFixture, removeScratch, closeBrowser, confirmBrowserExit, hostResourceUsage,
  browserTimeBudgets, browserStartupBudget, waitForBrowserEndpoint, waitForFixtureReport, prepareFixtureServer, openViewportSession,
  fixtureUsesBundledDev, fixtureCacheDirectory, removeFixtureCache, browserCommand, browserLogEnvironment, readBrowserLog,
  browserNetworkDiagnostics };
