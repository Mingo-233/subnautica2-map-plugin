import L from 'leaflet';

const STALE_AFTER_MS = 10_000;

function formatDepth(z) {
  if (typeof z !== 'number' || !Number.isFinite(z)) return '深度未知';
  return z > 0 ? `海拔 ${Math.round(z)} m` : `深度 ${Math.round(Math.abs(z))} m`;
}

function buildMarkerHtml(yaw) {
  const hasYaw = typeof yaw === 'number' && Number.isFinite(yaw);
  const rotation = hasYaw ? ` style="transform: rotate(${yaw.toFixed(1)}deg)"` : '';
  return `<div class="player-marker-inner${hasYaw ? ' has-heading' : ''}">
    <span class="player-pulse" aria-hidden="true"></span>
    <span class="player-heading"${rotation} aria-hidden="true"></span>
    <span class="player-core" aria-hidden="true"></span>
  </div>`;
}

export function initPlayerPosition(map, toMap) {
  const tauri = window.__TAURI__;
  const invoke = tauri?.core?.invoke;
  const listen = tauri?.event?.listen;

  const locateBtn = document.getElementById('locate-player');
  const readoutEl = document.getElementById('player-readout');
  if (!invoke || !listen || !locateBtn || !readoutEl) {
    return { setEnabled: () => {} };
  }

  let enabled = false;
  let following = false;
  let lastPose = null;
  let lastReceivedAt = 0;
  let marker = null;
  let staleTimer = null;

  function updateFollowButton() {
    locateBtn.hidden = !enabled;
    locateBtn.classList.toggle('is-active', following);
    locateBtn.setAttribute('aria-pressed', String(following));
    locateBtn.title = following ? '正在跟随玩家（拖动地图可取消）' : '定位并跟随玩家';
  }

  function updateReadout() {
    readoutEl.hidden = !enabled;
    if (!enabled) return;

    if (!lastPose) {
      readoutEl.textContent = '玩家位置：等待游戏坐标…';
      readoutEl.classList.add('is-waiting');
      readoutEl.classList.remove('is-stale');
      return;
    }

    const stale = Date.now() - lastReceivedAt > STALE_AFTER_MS;
    readoutEl.classList.remove('is-waiting');
    readoutEl.classList.toggle('is-stale', stale);
    const coords = `X ${Math.round(lastPose.x)}  Y ${Math.round(lastPose.y)}`;
    const depth = formatDepth(lastPose.z);
    readoutEl.textContent = stale
      ? `玩家 ${coords} · ${depth}（信号暂停）`
      : `玩家 ${coords} · ${depth}`;

    if (marker) {
      const el = marker.getElement();
      if (el) el.classList.toggle('is-stale', stale);
    }
  }

  function renderPose(pose, centerNow = false) {
    if (!pose || !Number.isFinite(pose.x) || !Number.isFinite(pose.y)) return;
    lastPose = pose;
    lastReceivedAt = Date.now();

    const latLng = toMap({ x: pose.x, y: pose.y });
    const icon = L.divIcon({
      className: 'player-marker',
      html: buildMarkerHtml(pose.yaw),
      iconSize: [28, 28],
      iconAnchor: [14, 14],
    });

    if (!marker) {
      marker = L.marker(latLng, {
        icon,
        zIndexOffset: 1000,
        keyboard: false,
      }).addTo(map);
    } else {
      marker.setLatLng(latLng);
      marker.setIcon(icon);
    }

    const tooltip = `当前位置 · X ${Math.round(pose.x)}  Y ${Math.round(pose.y)} · ${formatDepth(pose.z)}`;
    marker.bindTooltip(tooltip, { direction: 'top', offset: [0, -12] });

    if (following || centerNow) {
      map.panTo(latLng, { animate: !centerNow, duration: 0.25 });
    }
    updateReadout();
  }

  function clearMarker() {
    if (marker) {
      marker.remove();
      marker = null;
    }
    lastPose = null;
    lastReceivedAt = 0;
  }

  async function refreshInitialPose() {
    if (!enabled) return;
    try {
      const pose = await invoke('get_player_position');
      if (enabled && pose) {
        renderPose(pose, false);
      }
    } catch {
      // ignore
    }
  }

  function setEnabled(nextEnabled) {
    enabled = Boolean(nextEnabled);
    if (!enabled) {
      following = false;
      clearMarker();
      if (staleTimer) {
        clearInterval(staleTimer);
        staleTimer = null;
      }
    } else {
      if (!staleTimer) {
        staleTimer = setInterval(updateReadout, 2000);
      }
      refreshInitialPose();
    }
    updateFollowButton();
    updateReadout();
  }

  locateBtn.addEventListener('click', () => {
    if (!enabled) return;
    if (!lastPose) {
      following = !following;
      updateFollowButton();
      return;
    }
    following = !following;
    updateFollowButton();
    if (following) {
      map.setView(toMap({ x: lastPose.x, y: lastPose.y }), Math.max(map.getZoom(), -0.5), {
        animate: true,
      });
    }
  });

  map.on('dragstart', () => {
    if (following) {
      following = false;
      updateFollowButton();
    }
  });

  listen('player-position', (event) => {
    if (!enabled) return;
    renderPose(event.payload, false);
  }).catch(() => {});

  window.addEventListener('sn:tracking-changed', (event) => {
    setEnabled(Boolean(event.detail?.enabled));
  });

  // Initialize from current saved settings.
  invoke('get_settings')
    .then((payload) => {
      setEnabled(Boolean(payload?.config?.playerTracking));
    })
    .catch(() => {});

  return { setEnabled };
}
