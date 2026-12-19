const PROGRESS_KEY = 'sn-map-progress-v1';
const LEGACY_MARKERS_KEY = 'sn-map-custom-markers-v1';

export function emptyProgress() {
  return { customMarkers: [], visitedKeys: [], excludeVisited: false };
}

function normalizeProgress(progress) {
  const ids = new Set();
  const customMarkers = (progress.customMarkers ?? []).filter((point) => {
    if (!point || !Number.isSafeInteger(point.id) || point.id >= 0 || ids.has(point.id) ||
      typeof point.name !== 'string' || !point.name.trim() ||
      !Number.isFinite(point.x) || !Number.isFinite(point.y) ||
      (point.z !== null && !Number.isFinite(point.z))) return false;
    ids.add(point.id);
    return true;
  });
  return {
    customMarkers,
    visitedKeys: [...new Set((progress.visitedKeys ?? []).filter((key) => typeof key === 'string'))],
    excludeVisited: Boolean(progress.excludeVisited),
  };
}

export async function saveMapProgress(progress) {
  const invoke = window.__TAURI__?.core?.invoke;
  if (invoke) {
    await invoke('save_map_progress', { progress });
  } else {
    localStorage.setItem(PROGRESS_KEY, JSON.stringify(progress));
  }
}

export async function loadMapProgress() {
  const invoke = window.__TAURI__?.core?.invoke;
  const stored = invoke
    ? await invoke('load_map_progress')
    : JSON.parse(localStorage.getItem(PROGRESS_KEY) ?? 'null');
  if (stored != null) return normalizeProgress(stored);

  // Import the custom markers saved by earlier versions on the same WebView profile.
  const legacy = localStorage.getItem(LEGACY_MARKERS_KEY);
  if (legacy === null) return emptyProgress();
  const progress = normalizeProgress({ customMarkers: JSON.parse(legacy) });
  await saveMapProgress(progress);
  localStorage.removeItem(LEGACY_MARKERS_KEY);
  return progress;
}
