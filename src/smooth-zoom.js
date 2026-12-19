import L from 'leaflet';

export function createSmoothZoom(map) {
  const container = map.getContainer();
  let active = false;
  let frame = null;
  let targetZoom = 0;
  let anchorPoint;
  let anchor;
  let lastFrameTime = 0;

  function finish() {
    if (!active) return;
    active = false;
    cancelAnimationFrame(frame);
    frame = null;
    map._moveEnd(true);
  }

  function animate(now) {
    frame = null;
    const currentZoom = map.getZoom();
    const remaining = targetZoom - currentZoom;
    const elapsed = Math.max(0, now - lastFrameTime);
    lastFrameTime = now;
    const zoom = Math.abs(remaining) < 0.005
      ? targetZoom
      : currentZoom + remaining * (1 - Math.exp(-elapsed / 45));

    // Keep the world coordinate under the pointer stationary, including between wheel events.
    const offset = anchorPoint.subtract(map.getSize().divideBy(2));
    const center = map.unproject(map.project(anchor, zoom).subtract(offset), zoom);
    const boundedCenter = map._limitCenter(center, zoom, map.options.maxBounds);

    // Use the same continuous movement as Leaflet's pinch zoom. Renderers transform
    // their existing layers during the gesture and reproject them once on zoomend.
    map._move(boundedCenter, zoom, { pinch: true, round: false });
    if (!active) return;

    if (zoom === targetZoom) finish();
    else frame = requestAnimationFrame(animate);
  }

  function zoomBy(delta, point = map.getSize().divideBy(2)) {
    if (map.touchZoom?._zooming) return;
    if (map._animatingZoom) map._onZoomTransitionEnd();

    const previousTarget = active ? targetZoom : map.getZoom();
    const nextTarget = Math.max(map.getMinZoom(), Math.min(map.getMaxZoom(), previousTarget + delta));
    if (nextTarget === previousTarget) return;

    if (!active) {
      map._stop();
      map._moveStart(true, false);
      active = true;
      lastFrameTime = performance.now();
      anchorPoint = null;
    }

    if (!anchorPoint || !anchorPoint.equals(point)) {
      anchorPoint = point;
      anchor = map.containerPointToLatLng(point);
    }
    targetZoom = nextTarget;
    if (frame === null) frame = requestAnimationFrame(animate);
  }

  function onWheel(event) {
    const delta = L.DomEvent.getWheelDelta(event);
    if (!delta) return;
    L.DomEvent.stop(event);

    const step = Math.max(-1, Math.min(1, delta / map.options.wheelPxPerZoomLevel));
    zoomBy(step, map.mouseEventToContainerPoint(event));
  }

  L.DomEvent.on(container, 'wheel', onWheel);
  container.addEventListener('pointerdown', finish, true);
  window.addEventListener('sn:mode-transition-start', finish);
  window.addEventListener('sn:mode-changed', finish);
  map.on('movestart zoomstart resize', finish);
  map.on('unload', () => {
    cancelAnimationFrame(frame);
    L.DomEvent.off(container, 'wheel', onWheel);
    container.removeEventListener('pointerdown', finish, true);
    window.removeEventListener('sn:mode-transition-start', finish);
    window.removeEventListener('sn:mode-changed', finish);
    map.off('movestart zoomstart resize', finish);
  });

  return zoomBy;
}
