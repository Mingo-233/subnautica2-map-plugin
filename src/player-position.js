import L from 'leaflet';

const STALE_AFTER_MS = 10_000;
const MINIMAP_ZOOM = -0.5;
const PLAYER_MARKER_SIZE = 40;

function formatDepth(z) {
  if (typeof z !== 'number' || !Number.isFinite(z)) return '深度未知';
  return z > 0 ? `海拔 ${Math.round(z)} m` : `深度 ${Math.round(Math.abs(z))} m`;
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

  const playerPane = map.createPane('playerPosition');
  playerPane.style.zIndex = '625';

  let enabled = false;
  let following = false;
  let minimap = window.__snOverlay?.state.mode === 'view';
  let lastPose = null;
  let lastReceivedAt = 0;
  let marker = null;
  let staleTimer = null;
  let zooming = false;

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

  function updateMinimapView() {
    if (minimap && enabled && lastPose) {
      map.setView(toMap(lastPose), MINIMAP_ZOOM, { animate: false });
    }
  }

  function renderPose(pose) {
    if (!pose || !Number.isFinite(pose.x) || !Number.isFinite(pose.y)) return;
    lastPose = pose;
    lastReceivedAt = Date.now();

    const latLng = toMap({ x: pose.x, y: pose.y });
    if (!marker) {
      marker = L.marker(latLng, {
        pane: 'playerPosition',
        icon: L.divIcon({
          className: 'player-marker',
          html: `<div class="player-marker-inner">
            <span class="player-pulse" aria-hidden="true"></span>
            <span class="player-heading" aria-hidden="true" hidden></span>
            <span class="player-core" aria-hidden="true"></span>
          </div>`,
          iconSize: [PLAYER_MARKER_SIZE, PLAYER_MARKER_SIZE],
          iconAnchor: [PLAYER_MARKER_SIZE / 2, PLAYER_MARKER_SIZE / 2],
        }),
        keyboard: false,
      }).addTo(map);
    } else {
      marker.setLatLng(latLng);
    }

    // Keep the marker DOM so the pulse animation continues between position updates.
    const heading = marker.getElement()?.querySelector('.player-heading');
    if (heading) {
      heading.hidden = !Number.isFinite(pose.yaw);
      // UE yaw starts at +X (right on the map) and turns toward +Y (down).
      // The marker arrow starts at the top, so rotate it an extra quarter turn.
      if (!heading.hidden) heading.style.transform = `rotate(${(pose.yaw + 90).toFixed(1)}deg)`;
    }

    const tooltip = `当前位置 · X ${Math.round(pose.x)}  Y ${Math.round(pose.y)} · ${formatDepth(pose.z)}`;
    marker.bindTooltip(tooltip, { direction: 'top', offset: [0, -25] });

    if (minimap) {
      updateMinimapView();
    } else if (following && !zooming) {
      map.panTo(latLng, { animate: true, duration: 0.25 });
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
        renderPose(pose);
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
  map.on('zoomstart', () => { zooming = true; });
  map.on('zoomend', () => {
    zooming = false;
    // A zoom animation started in operation mode may finish after the mode switch.
    if (minimap) requestAnimationFrame(updateMinimapView);
  });
  map.on('resize', updateMinimapView);
  window.addEventListener('sn:layout-settled', updateMinimapView);

  window.addEventListener('sn:mode-changed', (event) => {
    minimap = event.detail?.mode === 'view';
    if (minimap && enabled) {
      map.closePopup();
      updateMinimapView();
    }
  });

  listen('player-position', (event) => {
    if (!enabled) return;
    renderPose(event.payload);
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
