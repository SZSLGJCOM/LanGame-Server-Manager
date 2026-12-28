const { deferred, flush, instanceActionFixture } = require("./helpers/instance-action-fixture.cjs");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const Module = require("node:module");
const path = require("node:path");
const test = require("node:test");
const React = require("react");
const { renderToStaticMarkup } = require("react-dom/server");
const { transpileTypeScript } = require("../scripts/typescript_source_tools.cjs");

require.extensions[".tsx"] = require.extensions[".ts"] = (module, filename) => {
  module._compile(transpileTypeScript(fs.readFileSync(filename, "utf8"), filename), filename);
};
const settle = () => new Promise((resolve) => setImmediate(resolve));
function details(id = "server-a", overrides = {}) {
  return {
    summary: { id, bind_ip: "127.0.0.1", autostart: true },
    auto_backup_on_stop: false, backup_retention_count: 3,
    settings_json: '{"server_name":"Preserve this configuration"}',
    ports: [{ name: "game", port: 27015, protocol: "udp" }],
    ...overrides
  };
}
function descendants(node) {
  if (!React.isValidElement(node)) return [];
  return [node, ...React.Children.toArray([node.props.children, node.props.action]).flatMap(descendants)];
}

function harness(save = async () => {}) {
  const hooks = [];
  const effects = [];
  const calls = [];
  let cursor = 0;
  let writes = 0;
  const equal = (left, right) => left?.length === right?.length && left.every((value, index) => Object.is(value, right[index]));
  const react = {
    ...React,
    useId: () => "policy-validation",
    useState(initial) {
      const slot = cursor++;
      if (!(slot in hooks)) hooks[slot] = { value: typeof initial === "function" ? initial() : initial };
      return [hooks[slot].value, (next) => {
        const value = typeof next === "function" ? next(hooks[slot].value) : next;
        if (!Object.is(value, hooks[slot].value)) writes++;
        hooks[slot].value = value;
      }];
    },
    useMemo(create, deps) {
      const slot = cursor++;
      if (!equal(hooks[slot]?.deps, deps)) hooks[slot] = { value: create(), deps };
      return hooks[slot].value;
    },
    useRef(initial) {
      const slot = cursor++;
      if (!(slot in hooks)) hooks[slot] = { current: initial };
      return hooks[slot];
    },
    useEffect(create, deps) {
      const slot = cursor++;
      if (equal(hooks[slot]?.deps, deps)) return;
      const previous = hooks[slot];
      hooks[slot] = { deps, create };
      effects.push(() => { previous?.cleanup?.(); hooks[slot].cleanup = create(); });
    }
  };
  const filename = path.resolve(__dirname, "../src/views/servers/InstanceAutostartEditor.tsx");
  const loaded = new Module(filename, module);
  loaded.filename = filename;
  const requireFromFile = Module.createRequire(filename);
  loaded.require = (id) => id === "react" ? react : requireFromFile(id);
  loaded._compile(transpileTypeScript(fs.readFileSync(filename, "utf8"), filename), filename);
  const props = {
    details: details(), t: (key, _params, fallback) => fallback ?? key,
    async onSaveAutostart(instanceId, autostart) {
      calls.push({ instanceId, autostart });
      await save(instanceId, autostart);
      if (props.details.summary.id === instanceId) props.details = { ...props.details, summary: { ...props.details.summary, autostart } };
    }
  };
  function render() {
    let root;
    for (let attempt = 0; attempt < 10; attempt++) {
      cursor = 0;
      const before = writes;
      root = loaded.exports.InstanceAutostartEditor(props);
      while (effects.length) effects.shift()();
      if (before === writes) break;
      assert.ok(attempt < 9, "component effects must settle");
    }
    const nodes = descendants(root);
    return {
      root, html: () => renderToStaticMarkup(root),
      // The chip itself is the toggle (settings-toggle-card checkbox); expose it with checkbox-like props for the scenarios below.
      toggle: { props: { checked: root.props.checked, disabled: Boolean(root.props.disabled || root.props.busy),
        onChange: (event) => root.props.onCheckedChange(event.target.checked) } },
      retry: nodes.find((node) => node.type === "button")
    };
  }
  return {
    props, calls, render, get writes() { return writes; },
    toggle(checked) { render().toggle.props.onChange({ target: { checked } }); },
    retry() { render().retry.props.onClick(); },
    unmount() { for (const hook of hooks) hook?.cleanup?.(); }
  };
}

test("autostart saves only the selected instance flag and preserves all configuration and policy fields", async () => {
  const state = harness();
  const before = structuredClone(state.props.details);
  state.toggle(false);
  await settle();
  assert.deepEqual(state.calls, [{ instanceId: "server-a", autostart: false }]);
  assert.deepEqual(state.props.details, { ...before, summary: { ...before.summary, autostart: false } });
  assert.equal(state.render().toggle.props.checked, false);
  assert.match(state.render().html(), /Policy saved/);
  state.unmount();
});

test("saving disables toggling and suppresses duplicate requests before the next render", async () => {
  const gate = deferred();
  const state = harness(() => gate.promise);
  const toggle = state.render().toggle;
  toggle.props.onChange({ target: { checked: false } });
  toggle.props.onChange({ target: { checked: true } });
  assert.equal(state.calls.length, 1);
  assert.equal(state.render().toggle.props.disabled, true);
  assert.equal(state.render().toggle.props.checked, false);
  assert.match(state.render().html(), /Saving policy/);
  gate.resolve();
  await settle();
  assert.equal(state.render().toggle.props.disabled, false);
  state.unmount();
});

test("failed updates expose the cause and retry the intended value without changing unrelated fields", async () => {
  let failing = true;
  const state = harness(async () => { if (failing) throw new Error("Database is temporarily unavailable"); });
  state.toggle(false);
  await settle();
  assert.equal(state.props.details.summary.autostart, true);
  assert.equal(state.render().toggle.props.checked, false);
  assert.match(state.render().html(), /role="alert"/);
  assert.match(state.render().html(), /Database is temporarily unavailable/);
  assert.doesNotMatch(state.render().html(), /Policy saved/);
  failing = false;
  state.retry();
  await settle();
  assert.equal(state.calls.length, 2);
  assert.equal(state.props.details.summary.autostart, false);
  assert.equal(state.render().retry, undefined);
  state.unmount();
});

for (const outcome of ["resolve", "reject"]) {
  test(`previous-instance ${outcome} does not affect the newly selected instance`, async () => {
    const gate = deferred();
    const state = harness(() => gate.promise);
    const staleToggle = state.render().toggle;
    state.toggle(false);
    state.props.details = details("server-b");
    assert.equal(state.render().toggle.props.checked, true);
    gate[outcome](new Error("Old save failed"));
    await settle();
    staleToggle.props.onChange({ target: { checked: false } });
    assert.equal(state.calls.length, 1);
    assert.equal(state.render().toggle.props.checked, true);
    assert.doesNotMatch(state.render().html(), /Old save failed|Policy saved/);
    state.unmount();
  });
}

test("an unmounted editor ignores save completion and stale events", async () => {
  const gate = deferred();
  const state = harness(() => gate.promise);
  const toggle = state.render().toggle;
  state.toggle(false);
  state.unmount();
  const writes = state.writes;
  gate.resolve();
  await settle();
  assert.equal(state.writes, writes);
  toggle.props.onChange({ target: { checked: true } });
  assert.equal(state.calls.length, 1);
});

test("clean flags follow refreshes and running instances remain editable for next app launch", () => {
  const state = harness();
  state.render();
  state.props.details = { ...state.props.details, summary: { ...state.props.details.summary, status: "Running", autostart: false } };
  assert.equal(state.render().toggle.props.checked, false);
  assert.equal(state.render().toggle.props.disabled, false);
  state.unmount();
});

test("the selected instance autostart failure is reported as activity feedback", () => {
  const state = harness();
  state.props.jobs = [
    { id: "other", target_id: "server-b", kind: "StartInstance", label: "Autostart Other", status: "Failed", detail: "Other instance" },
    { id: "this", target_id: "server-a", kind: "StartInstance", label: "Autostart Server", status: "Failed", detail: "Executable unavailable" }
  ];
  assert.match(state.render().html(), /Executable unavailable/);
  assert.doesNotMatch(state.render().html(), /Other instance/);
  state.unmount();
});

test("autosave payload and signatures never include a stale autostart flag", () => {
  const { buildAutoSaveInstanceSettingsInput, instanceSettingsInputSignature } = require("../src/views/settings/useAutoSaveInstanceSettings.ts");
  const input = buildAutoSaveInstanceSettingsInput({ details: details(), bindIp: "127.0.0.1", autostart: false,
    autoBackupOnStop: false, backupRetentionCount: "3", settingsJson: "{}" });
  assert.equal(Object.hasOwn(input, "autostart"), false);
  assert.equal(Object.hasOwn(JSON.parse(instanceSettingsInputSignature(input)), "autostart"), false);
});

test("autostart saves preserve newer configuration and cannot restore a removed instance", async () => {
  const gate = deferred();
  const saved = details("a");
  saved.summary.autostart = false;
  const latest = details("a", { settings_json: '{"name":"Changed meanwhile"}', backup_retention_count: 12 });
  const { actions, state } = instanceActionFixture({ api: { updateInstanceAutostart: () => gate.promise } });
  state.selected = { details: latest };
  state.detailsById.a = latest;
  const pending = actions.handleSaveAutostart("a", false);
  gate.resolve(saved);
  await pending;
  for (const current of [state.selected.details, state.detailsById.a]) {
    assert.equal(current.summary.autostart, false);
    assert.equal(current.settings_json, latest.settings_json);
    assert.equal(current.backup_retention_count, 12);
  }
  assert.equal(state.instances[0].autostart, false);

  const lateSave = actions.handleSaveAutostart("a", false);
  const other = { details: details("b") };
  state.selectedId = "b";
  state.selected = other;
  state.instances = [other.details.summary];
  state.detailsById = { b: other.details };
  await lateSave;
  assert.equal(state.selected, other);
  assert.equal(Object.hasOwn(state.detailsById, "a"), false);
  assert.deepEqual(state.instances, [other.details.summary]);
});

test("a slow panel read keeps its new configuration without reverting the saved autostart flag", async () => {
  const before = details("a");
  const poll = deferred();
  const saved = { ...before, summary: { ...before.summary, autostart: false } };
  const h = instanceActionFixture({ api: {
    readInstanceDetails: () => poll.promise,
    updateInstanceAutostart: async () => saved
  } });
  h.onPanelLoaded("a", { details: before });
  const reading = h.reader().load("a", {
    signal: new AbortController().signal, onProgress() {}, onUpdate: patch => h.onPanelLoaded("a", patch)
  });
  await flush();
  await h.actions.handleSaveAutostart("a", false);
  assert.equal(h.state.selected.details.summary.autostart, false);
  poll.resolve({ ...before, backup_retention_count: 12 });
  await reading;
  for (const current of [h.state.selected.details, h.state.detailsById.a]) {
    assert.equal(current.summary.autostart, false);
    assert.equal(current.backup_retention_count, 12);
  }
  assert.equal(h.state.calls.filter(call => call.name === "readInstanceDetails").length, 1);
});

test("archived autostart uses the same control and refuses writes even when called directly", async () => {
  const state = harness();
  state.props.readOnly = true;
  const before = structuredClone(state.props.details);
  assert.equal(state.render().toggle.props.disabled, true);
  state.toggle(false);
  await settle();
  assert.deepEqual(state.calls, []);
  assert.deepEqual(state.props.details, before);
  assert.equal(state.render().toggle.props.checked, true);
  state.unmount();
});
test("autostart is a checkbox chip, not a popover", () => {
  const state = harness();
  const html = state.render().html();
  assert.match(html, /settings-toggle-card[^>]*>[\s\S]*type="checkbox"[^>]*checked=""/);
  assert.doesNotMatch(html, /maintenance-chip__panel|aria-expanded/);
  state.unmount();
});
