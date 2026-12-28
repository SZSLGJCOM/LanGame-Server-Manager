import type { AppUpdateCheckResult, AppUpdateInstallEvent, AppUpdateState } from "./types";

export function appUpdateReleaseUrl(version: string | null | undefined): string | null {
  // Release preparation supports stable versions and publishes exact v<version> tags.
  if (!version || version.length > 64 || version !== version.trim()
    || !/^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$/.test(version)) return null;
  return `https://github.com/SZSLGJCOM/LanGame-Server-Manager/releases/tag/v${version}`;
}

export function createInitialAppUpdateState(currentVersion: string): AppUpdateState {
  return {
    status: "idle",
    currentVersion,
    contentLength: null,
    error: null,
    downloadedBytes: 0,
    downloadPercent: 0
  };
}

export function appUpdateStateFromCheck(result: AppUpdateCheckResult): AppUpdateState {
  const update = result.status === "available" ? result.update : null;
  const currentVersion = result.status === "available" ? result.update.currentVersion : result.current_version;
  return {
    ...createInitialAppUpdateState(currentVersion),
    status: result.status,
    availableVersion: update?.version ?? null,
    releaseNotes: update?.body ?? null,
    publishedAt: update?.date ?? null
  };
}

export function reduceAppUpdateInstallEvent(state: AppUpdateState, event: AppUpdateInstallEvent): AppUpdateState {
  if (event.event === "started") {
    return { ...state, status: "downloading", contentLength: event.data.content_length, downloadedBytes: 0, downloadPercent: 0, error: null };
  }

  if (event.event === "progress") {
    const downloadedBytes = state.downloadedBytes + event.data.chunk_length;
    const downloadPercent = state.contentLength && state.contentLength > 0
      ? Math.min(100, Math.round((downloadedBytes / state.contentLength) * 100))
      : state.downloadPercent;
    return { ...state, status: "downloading", downloadedBytes, downloadPercent };
  }

  if (event.event === "finished") {
    return { ...state, status: "downloading", downloadPercent: 100 };
  }

  return { ...state, status: "installing", downloadPercent: 100 };
}

export function failAppUpdateState(state: AppUpdateState, error: unknown): AppUpdateState {
  const message = error instanceof Error ? error.message : String(error);
  return { ...state, status: "failed", error: message || "Application update failed." };
}
