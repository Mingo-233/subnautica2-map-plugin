import L from 'leaflet';
import { LANDMARK_MARKER_RADIUS, markerRadius } from './category-markers.js';

const LABEL_HEIGHT = 18;
const LABEL_GAP = 3;

function overlaps(a, b) {
  return a.left < b.right && a.right > b.left && a.top < b.bottom && a.bottom > b.top;
}

export function createPointLabels(map, toMap, onSelect) {
  const container = map.getContainer();
  const pane = map.createPane('pointLabels');
  pane.style.zIndex = '590';
  pane.style.pointerEvents = 'none';
  const layer = L.layerGroup().addTo(map);
  const tooltip = L.tooltip({ direction: 'top', offset: [0, -11], opacity: 1, className: 'map-point-tooltip' });
  const context = document.createElement('canvas').getContext('2d');
  context.font = `600 11px ${getComputedStyle(container).fontFamily}`;
  const textWidths = new Map();
  let points = [];
  let highlighted = null;
  let drawn = new Set();
  let frame = null;

  function obstructionBounds() {
    const origin = container.getBoundingClientRect();
    const selector = '.ruler-panel, .chart-compass, .map-readouts, .map-controls, .region-label span';
    return [...container.parentElement.querySelectorAll(selector)]
      .filter((node) => node.getClientRects().length > 0)
      .map((node) => {
        const rect = node.getBoundingClientRect();
        return {
          left: rect.left - origin.left - 2, right: rect.right - origin.left + 2,
          top: rect.top - origin.top - 2, bottom: rect.bottom - origin.top + 2,
        };
      });
  }

  function render() {
    frame = null;
    layer.clearLayers();
    drawn = new Set();
    const size = map.getSize();
    const viewport = L.bounds([3, 3], [size.x - 3, size.y - 3]);
    const occupied = obstructionBounds();
    const projected = [];
    for (const point of points) {
      const location = toMap(point);
      const position = map.latLngToContainerPoint(location);
      if (!viewport.contains(position)) continue;
      const { x, y } = position;
      const radius = markerRadius(point);
      const priority = point === highlighted ? 0 : radius === LANDMARK_MARKER_RADIUS ? 1 : 2;
      projected.push({ point, location, x, y, radius, priority });
      if (priority < 2) {
        occupied.push({ left: x - radius, right: x + radius, top: y - radius, bottom: y + radius });
      }
    }
    projected.sort((a, b) => a.priority - b.priority);

    for (const { point, location, x, y, radius } of projected) {
      const name = point.visited ? `✓ ${point.name}` : point.name;
      if (!textWidths.has(name)) textWidths.set(name, Math.ceil(context.measureText(name).width) + 10);
      const textWidth = textWidths.get(name);
      const width = Math.min(textWidth, size.x < 500 ? 160 : 230);
      const top = y - LABEL_HEIGHT / 2;
      const leftPositions = [x + radius + LABEL_GAP, x - radius - LABEL_GAP - width];
      for (const left of leftPositions) {
        const box = { left, right: left + width, top, bottom: top + LABEL_HEIGHT };
        if (!viewport.contains([box.left, box.top]) || !viewport.contains([box.right, box.bottom])) continue;
        if (occupied.some((other) => overlaps(box, other))) continue;

        const text = document.createElement('span');
        text.textContent = name;
        L.marker(location, {
          pane: 'pointLabels', keyboard: false, bubblingMouseEvents: false,
          icon: L.divIcon({
            className: point.visited ? 'map-point-label is-visited' : 'map-point-label', html: text,
            iconSize: [width, LABEL_HEIGHT], iconAnchor: [x - left, LABEL_HEIGHT / 2],
          }),
        }).on({
          click: () => onSelect(point),
          mouseover: () => showHover(point),
          mouseout: hideHover,
        }).addTo(layer);
        occupied.push(box);
        if (width === textWidth) drawn.add(point);
        break;
      }
    }
  }

  function refresh() {
    if (frame === null) frame = requestAnimationFrame(render);
  }

  function hideHover() {
    tooltip.remove();
  }

  function showHover(point) {
    if (drawn.has(point)) return;
    const text = document.createElement('span');
    text.textContent = point.visited ? `${point.name} · 已去过` : point.name;
    tooltip.setLatLng(toMap(point)).setContent(text).addTo(map);
  }

  map.on('moveend resize zoomend', refresh);
  map.on('movestart', hideHover);

  return {
    refresh,
    hideHover,
    showHover,
    setPoints(next) {
      points = next;
      hideHover();
      refresh();
    },
    highlight(point) {
      highlighted = point;
      hideHover();
      refresh();
    },
  };
}
