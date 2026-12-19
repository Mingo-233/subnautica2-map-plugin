import L from 'leaflet';
import 'leaflet/dist/leaflet.css';
import { CategoryMarkerCanvas, markerRadius, prepareCategoryMarkers } from './category-markers.js';
import { createPointLabels } from './point-labels.js';
import { emptyProgress, loadMapProgress, saveMapProgress } from './map-progress.js';
import { initPlayerPosition } from './player-position.js';
import { initSettings } from './settings.js';
import { createSmoothZoom } from './smooth-zoom.js';
import terrain from './terrain.json';
import './styles.css';

const icons = import.meta.glob([
  '/node_modules/lucide/icons/{waves,layers,ruler,map-pin,search,external-link,navigation,x,crosshair,locate,plus,minus,chevron-right,chevron-down,eye,eye-off,settings,rotate-ccw,circle-help}.svg',
  '/node_modules/lucide/icons/{building-2,landmark,life-buoy,flag,ship,radio,bed-single,database,cpu,box,circuit-board,backpack,puzzle,package,gem,diamond,hexagon,flask-conical,sparkles,recycle,fish,sprout}.svg',
  '/node_modules/lucide/icons/{anvil,battery-charging,cable,coins,flame,grip,layers-3,weight}.svg',
  '/node_modules/lucide/icons/{map-pin-plus,check,trash-2}.svg',
], {
  query: '?raw', import: 'default', eager: true,
});

const $ = (id) => document.getElementById(id);
const icon = (name) => icons[`/node_modules/lucide/icons/${name}.svg`];
for (const node of document.querySelectorAll('[data-icon]')) {
  node.innerHTML = icon(node.dataset.icon);
}
$('terrain-version').textContent = `底图 ${terrain.version}`;

const DATA = `${import.meta.env.BASE_URL}map/`;
const groupStyle = {
  Locations: ['map-pin', '#81e1d7'],
  Communications: ['radio', '#8db8ff'],
  Tech: ['cpu', '#c3a7f5'],
  Resources: ['gem', '#f5c775'],
  Wildlife: ['fish', '#80c7ee'],
  Plants: ['sprout', '#96cf9e'],
  Biological: ['waves', '#eb9e9a'],
  Other: ['sparkles', '#c6a9de'],
};
const categoryIcon = {
  'Abandoned Base': 'building-2', 'Alien Structure': 'landmark', Lifepod: 'life-buoy',
  'Point of Interest': 'flag', Wreck: 'ship', 'Data Terminal': 'bed-single', 'Databank Entry': 'database',
  'Data Box': 'box', Electronics: 'circuit-board', Equipment: 'backpack', Fragment: 'puzzle', 'Supply Crate': 'package',
  'Axum Bacterial Culture': 'flask-conical', 'Conduit Crystal': 'diamond', 'Creature Enamel': 'hexagon',
  'Metal Salvage': 'recycle', Copper: 'cable', Gold: 'coins', Lead: 'weight', Lithium: 'battery-charging',
  Quartz: 'diamond', Salt: 'grip', Silver: 'layers-3', Sulfur: 'flame', Titanium: 'anvil',
};
const resourceColor = {
  Atacamite: '#83d7a8', Celestine: '#81c9f2', Copper: '#ebaa86', Gold: '#efce6f',
  Lead: '#98a4cd', Lithium: '#e8aadb', Quartz: '#c5c9f1', Salt: '#b9d9e5',
  Silver: '#c6d1db', Sulfur: '#ecc566', Titanium: '#a0bfcb', Troilite: '#d98c73',
};
const expandedGroups = new Set(['Custom', 'Locations', 'Communications', 'Resources']);
const pageSize = 40;
const toMap = ({ x, y }) => L.latLng(-y, x);
const toWorld = ({ lat, lng }) => ({ x: lng, y: -lat, z: null });
const bounds = L.latLngBounds(terrain.corners.map(([x, y]) => toMap({ x, y })));
const overviewBounds = L.latLngBounds(bounds.getSouthWest(), bounds.getNorthEast());
const map = L.map('map', {
  crs: L.CRS.Simple, zoomControl: false, attributionControl: false,
  minZoom: -3.5, maxZoom: 3.5, zoomSnap: 0, zoomDelta: 0.5,
  scrollWheelZoom: false, wheelPxPerZoomLevel: 80,
  maxBounds: bounds.pad(0.7), maxBoundsViscosity: 0.85,
});
const zoomBy = createSmoothZoom(map);

function overview() {
  map.closePopup();
  map.fitBounds(overviewBounds, { padding: [24, 36], animate: false });
}

L.imageOverlay(`${DATA}${terrain.file}`, bounds, {
  alt: 'Proteus EA 2.0 底图，覆盖焦油区', className: 'terrain-image',
}).on('error', () => { $('map').classList.add('terrain-unavailable'); }).addTo(map);
const grid = L.layerGroup().addTo(map);
for (let x = -4500; x <= 0; x += 250) {
  L.polyline([[-6000, x], [-2500, x]], gridStyle(x)).addTo(grid);
}
for (let y = 2500; y <= 6000; y += 250) {
  L.polyline([[-y, -4500], [-y, 0]], gridStyle(y)).addTo(grid);
}

function gridStyle(value) {
  return { interactive: false, color: '#8fe4e2', opacity: value % 1000 === 0 ? 0.16 : 0.09, weight: 1 };
}

const regionLayer = L.layerGroup().addTo(map);
const canvas = new CategoryMarkerCanvas({ padding: 0.4 });
const pointLayer = L.layerGroup().addTo(map);
const pointLabels = createPointLabels(map, toMap, showPoint);
const measurementLayer = L.layerGroup().addTo(map);
const lineStyle = { color: '#f9d079', weight: 2.5, dashArray: '7 6', interactive: false };
const distanceNumber = new Intl.NumberFormat('zh-CN', { maximumFractionDigits: 1, minimumFractionDigits: 1 });
const coordinateText = ({ x, y }) => `X ${Math.round(x)}   Y ${Math.round(y)}`;
const depthText = (z) => {
  if (z === null) return '深度未知';
  return z > 0 ? `海拔 ${Math.round(z)} m` : `深度 ${Math.round(Math.abs(z))} m`;
};
const formatDistance = (meters) => distanceNumber.format(meters);
const customCategory = {
  id: 'Custom::Marker', groupEn: 'Custom', groupZh: '自定义', nameZh: '我的标记',
  nameEn: 'Custom Marker', icon: 'flag', color: '#f0a0ef', count: 0, visible: true,
};
const categories = new Map([[customCategory.id, customCategory]]);
let points = [];
let visiblePoints = [];
let visibleCount = pageSize;
let selectedPoint = null;
let endpoints = [];
let selecting = false;
let previewLine = null;
let addingMarker = false;
let pendingMarker = null;
let visitedKeys = new Set();
let excludeVisited = false;
let progressReady = false;
let progressSaving = false;

function customPoint({ id, name, x, y, z }) {
  return {
    id, name, x, y, z, key: `custom:${id}`, custom: true, category: customCategory,
    searchText: `${name} ${customCategory.nameZh} ${customCategory.nameEn}`.toLocaleLowerCase(),
  };
}

function updateProgressControls() {
  const disabled = !progressReady || progressSaving;
  for (const id of ['marker-add', 'marker-add-map', 'marker-save', 'exclude-visited']) {
    $(id).disabled = disabled;
  }
  for (const button of document.querySelectorAll('.visit-marker, .delete-marker')) {
    button.disabled = disabled;
  }
}

function progressStatus(message) {
  $('progress-status').textContent = message;
  $('progress-status').hidden = !message;
}

async function persistProgress(nextPoints, nextVisited, nextExclude = excludeVisited) {
  if (!progressReady || progressSaving) return false;
  progressSaving = true;
  updateProgressControls();
  const customMarkers = nextPoints.filter((point) => point.custom).map(({ id, name, x, y, z }) => ({ id, name, x, y, z }));
  try {
    await saveMapProgress({ customMarkers, visitedKeys: [...nextVisited], excludeVisited: nextExclude });
    points = nextPoints;
    visitedKeys = nextVisited;
    excludeVisited = nextExclude;
    customCategory.count = customMarkers.length;
    $('custom-marker-count').textContent = customMarkers.length.toLocaleString('zh-CN');
    progressStatus('');
    return true;
  } catch (error) {
    console.error('保存地图记录失败', error);
    progressStatus('保存地图记录失败，请重试。');
    return false;
  } finally {
    progressSaving = false;
    $('exclude-visited').checked = excludeVisited;
    updateProgressControls();
  }
}

function updateScale() {
  const pixelsPerMeter = map.options.crs.scale(map.getZoom());
  $('map').classList.toggle('show-region-labels', map.getZoom() >= -2.5);
  const maxMeters = 106 / pixelsPerMeter;
  const exponent = 10 ** Math.floor(Math.log10(maxMeters));
  const meters = exponent * [5, 2, 1].find((step) => step * exponent <= maxMeters);
  $('map-scale').style.width = `${meters * pixelsPerMeter}px`;
  $('map-scale').textContent = meters >= 1000 ? `${meters / 1000} km` : `${meters} m`;
  $('zoom-in').disabled = map.getZoom() >= map.getMaxZoom();
  $('zoom-out').disabled = map.getZoom() <= map.getMinZoom();
}

const mobile = window.matchMedia('(max-width: 760px)');
function setPanel(id, open) {
  $(id).hidden = !open;
  $(id === 'layers' ? 'layer-toggle' : 'ruler-toggle').setAttribute('aria-expanded', String(open));
  if (id === 'layers') map.invalidateSize({ pan: false });
  pointLabels.refresh();
}

function placeLayerPanel() {
  setPanel('layers', !mobile.matches);
}

for (const [id, button] of [['layers', 'layer-toggle'], ['ruler', 'ruler-toggle']]) {
  $(button).addEventListener('click', () => {
    const open = $(id).hidden;
    if (mobile.matches && open) setPanel(id === 'layers' ? 'ruler' : 'layers', false);
    setPanel(id, open);
  });
}
$('close-ruler').addEventListener('click', () => {
  setPanel('ruler', false);
  $('ruler-toggle').focus();
});
mobile.addEventListener('change', placeLayerPanel);
$('zoom-in').addEventListener('click', () => zoomBy(map.options.zoomDelta));
$('zoom-out').addEventListener('click', () => zoomBy(-map.options.zoomDelta));
$('overview').addEventListener('click', overview);
map.on('zoomend', updateScale);
placeLayerPanel();
overview();

function endpointDetails(id, point, next) {
  const el = $(id);
  el.classList.toggle('is-next', next);
  el.classList.toggle('is-set', Boolean(point));
  const name = point?.name ?? (id === 'endpoint-a' ? '起点' : '终点');
  el.querySelector('strong').textContent = name;
  el.querySelector('strong').title = name;
  el.querySelector('small').textContent = point ? coordinateText(point) : '待选取';
}

function renderMeasurement() {
  pointLabels.refresh();
  $('map').classList.toggle('is-measuring', selecting);
  $('measure-label').textContent = selecting ? '退出选点' : endpoints.length === 1 ? '继续测距' : endpoints.length === 2 ? '重新测距' : '开始测距';
  $('clear').disabled = endpoints.length === 0;
  const [a, b] = endpoints;
  endpointDetails('endpoint-a', a, selecting && !a);
  endpointDetails('endpoint-b', b, selecting && Boolean(a) && !b);
  $('ruler-status').textContent = selecting
    ? `点击地图或点位，选取 ${a ? 'B 点' : 'A 点'}。`
    : b ? (a.z === null || b.z === null ? '选择两个有深度的点位可测三维距离。' : '已计入两点的深度差。')
      : a ? '已保存起点，可继续选取终点。' : '在地图上依次选取起点和终点。';
  $('distance').textContent = '—';
  $('spatial-result').hidden = true;
  previewLine = null;
  measurementLayer.clearLayers();
  for (const [index, point] of endpoints.entries()) {
    const letter = index === 0 ? 'A' : 'B';
    L.marker(toMap(point), {
      icon: L.divIcon({ className: 'measured-pin', html: letter, iconSize: [26, 26] }),
      interactive: false, keyboard: false, zIndexOffset: 1000,
    }).addTo(measurementLayer);
  }
  if (selecting && a && !b) {
    previewLine = L.polyline([], { ...lineStyle, opacity: 0.65 }).addTo(measurementLayer);
  }
  if (!b) return;

  const distance = Math.hypot(b.x - a.x, b.y - a.y);
  const reading = formatDistance(distance);
  $('distance').textContent = reading;
  if (a.z !== null && b.z !== null) {
    $('spatial-distance').textContent = `${formatDistance(Math.hypot(distance, b.z - a.z))} m`;
    $('spatial-result').hidden = false;
  }
  L.polyline(endpoints.map(toMap), lineStyle).addTo(measurementLayer);
  if (distance > 0) {
    const center = toMap({ x: (a.x + b.x) / 2, y: (a.y + b.y) / 2 });
    L.marker(center, {
      icon: L.divIcon({ className: 'distance-pin', html: `<span>${reading} m</span>`, iconSize: [0, 0] }),
      interactive: false, keyboard: false, zIndexOffset: 1100,
    }).addTo(measurementLayer);
  }
}

function setSelecting(next) {
  if (next && addingMarker) setAddingMarker(false);
  selecting = next;
  if (selecting) {
    map.closePopup();
    map.doubleClickZoom.disable();
  } else {
    map.doubleClickZoom.enable();
  }
  renderMeasurement();
}

function choosePoint(point) {
  endpoints.push(point);
  setSelecting(endpoints.length < 2);
}

$('measure').addEventListener('click', () => {
  if (!selecting && endpoints.length === 2) endpoints = [];
  setSelecting(!selecting);
});
$('clear').addEventListener('click', () => {
  endpoints = [];
  renderMeasurement();
});
document.addEventListener('keydown', (event) => {
  if (event.key !== 'Escape') return;
  if (selecting) setSelecting(false);
  if (addingMarker) setAddingMarker(false);
  if (pendingMarker) closeMarkerForm();
});
map.on('click', (event) => {
  if (addingMarker) openMarkerForm(toWorld(event.latlng));
  else if (selecting) choosePoint(toWorld(event.latlng));
});
map.on('keypress', (event) => {
  if (event.originalEvent.key !== 'Enter') return;
  if (addingMarker) openMarkerForm(toWorld(map.getCenter()));
  else if (selecting) choosePoint(toWorld(map.getCenter()));
});
map.on('mousemove', ({ latlng }) => {
  $('cursor-coordinates').textContent = coordinateText(toWorld(latlng));
  previewLine?.setLatLngs([toMap(endpoints[0]), latlng]);
});
map.on('mouseout', () => previewLine?.setLatLngs([]));

function dom(tag, text, className) {
  const node = document.createElement(tag);
  if (text) node.textContent = text;
  if (className) node.className = className;
  return node;
}

function decorativeIcon(name, className) {
  const node = dom('span', '', className);
  node.setAttribute('aria-hidden', 'true');
  node.innerHTML = icon(name);
  return node;
}

function setSidebarView(view) {
  const showCategories = view === 'categories';
  $('show-categories').setAttribute('aria-pressed', String(showCategories));
  $('show-points').setAttribute('aria-pressed', String(!showCategories));
  $('category-scroll').hidden = !showCategories;
  $('point-results').hidden = showCategories;
}

function showPoint(point, locate = false) {
  if (addingMarker) {
    openMarkerForm(point);
    return;
  }
  selectedPoint = point;
  pointLabels.highlight(point);
  for (const row of $('points-list').querySelectorAll('button')) {
    row.classList.toggle('is-selected', Number(row.dataset.point) === point.id);
  }
  if (mobile.matches && locate) setPanel('layers', false);
  if (locate) map.setView(toMap(point), Math.max(map.getZoom(), -0.25), { animate: false });
  if (selecting) {
    choosePoint(point);
    if (mobile.matches && $('ruler').hidden) setPanel('ruler', true);
    return;
  }

  const popup = dom('div', '', 'poi-popup');
  const popupLayer = L.popup({ offset: [0, -7], autoPanPadding: [16, 18] }).setLatLng(toMap(point)).setContent(popup);
  const coordinates = dom('div', '', 'poi-popup-coordinates');
  coordinates.append(
    dom('span', `X ${Math.round(point.x)}  Y ${Math.round(point.y)}`),
    dom('span', `· ${depthText(point.z)}`),
  );
  popup.append(dom('strong', point.name), coordinates);
  const actions = dom('div', '', 'poi-popup-actions');
  actions.setAttribute('role', 'group');
  actions.setAttribute('aria-label', '点位操作');
  const visit = dom('button', '', 'visit-marker');
  visit.type = 'button';
  visit.setAttribute('aria-pressed', String(point.visited));
  visit.title = point.visited ? '取消已去过' : '标记为已去过';
  visit.setAttribute('aria-label', visit.title);
  visit.disabled = !progressReady || progressSaving;
  visit.append(decorativeIcon('check'), dom('span', point.visited ? '已去过' : '去过'));
  const actionError = dom('div', '保存失败，请重试。', 'marker-action-error');
  actionError.hidden = true;
  visit.addEventListener('click', async () => {
    if (!popupLayer.isOpen() || progressSaving) return;
    const nextVisited = new Set(visitedKeys);
    if (nextVisited.has(point.key)) nextVisited.delete(point.key);
    else nextVisited.add(point.key);
    if (!await persistProgress(points, nextVisited)) {
      actionError.hidden = false;
      return;
    }
    const wasOpen = popupLayer.isOpen();
    applyFilters();
    if (wasOpen && visiblePoints.includes(point)) showPoint(point);
  });
  actions.append(visit);
  const usePoint = dom('button', '', 'measure-marker');
  usePoint.type = 'button';
  usePoint.title = '从此处开始测距';
  usePoint.setAttribute('aria-label', usePoint.title);
  usePoint.append(decorativeIcon('ruler'), dom('span', '测距'));
  usePoint.addEventListener('click', () => {
    endpoints = [point];
    setPanel('ruler', true);
    setSelecting(true);
  });
  actions.append(usePoint);
  if (point.custom) {
    const remove = dom('button', '', 'delete-marker');
    remove.type = 'button';
    remove.title = '删除标记';
    remove.setAttribute('aria-label', remove.title);
    remove.append(decorativeIcon('trash-2'));
    remove.disabled = !progressReady || progressSaving;
    remove.addEventListener('click', async () => {
      if (!popupLayer.isOpen() || progressSaving) return;
      const nextVisited = new Set(visitedKeys);
      nextVisited.delete(point.key);
      if (!await persistProgress(points.filter((item) => item !== point), nextVisited)) {
        actionError.hidden = false;
        return;
      }
      applyFilters();
    });
    actions.append(remove);
  }
  popup.append(actions, actionError);
  popupLayer.openOn(map);
}

function setAddingMarker(next) {
  if (next) {
    if (selecting) setSelecting(false);
    map.closePopup();
    if (mobile.matches && !$('layers').hidden) setPanel('layers', false);
    setPanel('ruler', false);
  }
  addingMarker = next;
  $('map').classList.toggle('is-adding-marker', next);
  $('marker-hint').hidden = !next;
  for (const id of ['marker-add', 'marker-add-map']) $(id).setAttribute('aria-pressed', String(next));
  if (next || selecting) map.doubleClickZoom.disable();
  else map.doubleClickZoom.enable();
}

function openMarkerForm({ x, y, z }) {
  setAddingMarker(false);
  pendingMarker = { x, y, z };
  $('marker-coordinates').textContent = `${coordinateText(pendingMarker)} · ${depthText(z)}`;
  $('marker-name').value = '';
  $('marker-status').hidden = true;
  $('marker-modal').hidden = false;
  // Prevent the global game hotkeys from intercepting marker names while typing.
  window.__TAURI__?.core.invoke('set_settings_open', { open: true }).catch(() => {});
  $('marker-name').focus();
}

function closeMarkerForm() {
  if (!pendingMarker) return;
  pendingMarker = null;
  $('marker-modal').hidden = true;
  window.__TAURI__?.core.invoke('set_settings_open', { open: false }).catch(() => {});
}

for (const id of ['marker-add', 'marker-add-map']) {
  $(id).addEventListener('click', () => setAddingMarker(!addingMarker));
}
$('marker-stop').addEventListener('click', () => setAddingMarker(false));
$('marker-close').addEventListener('click', closeMarkerForm);
$('marker-cancel').addEventListener('click', closeMarkerForm);
$('marker-modal').addEventListener('click', (event) => {
  if (event.target === $('marker-modal')) closeMarkerForm();
});
$('marker-form').addEventListener('submit', async (event) => {
  event.preventDefault();
  if (!pendingMarker || progressSaving) return;
  const name = $('marker-name').value.trim();
  if (!name) {
    $('marker-status').textContent = '请输入标记名称。';
    $('marker-status').hidden = false;
    return;
  }
  const id = points.reduce((lowest, point) => Math.min(lowest, point.id), 0) - 1;
  const markerPosition = pendingMarker;
  const point = customPoint({ id, name, ...markerPosition });
  if (!await persistProgress([point, ...points], visitedKeys)) {
    $('marker-status').textContent = '保存标记失败，请重试。';
    $('marker-status').hidden = false;
    return;
  }
  const stillEditing = pendingMarker === markerPosition;
  if (stillEditing) closeMarkerForm();
  $('custom-marker-filter').checked = true;
  $('poi-search').value = '';
  applyFilters();
  if (stillEditing) showPoint(point);
});

let viewBeforeModeChange = null;
window.addEventListener('sn:mode-transition-start', () => {
  map.stop();
  viewBeforeModeChange = { center: map.getCenter(), zoom: map.getZoom() };
});

window.addEventListener('sn:mode-changed', (event) => {
  if (event.detail?.mode === 'view') {
    setAddingMarker(false);
    closeMarkerForm();
    if (selecting) setSelecting(false);
    map.closePopup();
    pointLabels.hideHover();
  }
  map.stop();
  map.invalidateSize({ animate: false });
});
window.addEventListener('sn:layout-settled', () => {
  map.invalidateSize({ animate: false });
  if (viewBeforeModeChange) {
    // The responsive sidebar can invalidate the map without preserving its center.
    // Restore the view using the final container dimensions, before player tracking runs.
    const { center, zoom } = viewBeforeModeChange;
    viewBeforeModeChange = null;
    map.setView(center, zoom, { animate: false, reset: true });
  }
  if (!bounds.overlaps(map.getBounds())) {
    map.fitBounds(bounds, { padding: [24, 36], animate: false });
  }
  pointLabels.refresh();
});
window.addEventListener('sn:settings-opening', closeMarkerForm);

function renderPoints() {
  $('points-count').textContent = `${visiblePoints.length.toLocaleString('zh-CN')} 个`;
  $('list-message').hidden = visiblePoints.length > 0;
  $('list-message').textContent = '当前图层中没有匹配的点位。';
  $('show-more').hidden = visiblePoints.length <= visibleCount;
  const items = visiblePoints.slice(0, visibleCount).map((point) => {
    const item = dom('li');
    const row = dom('button', '', 'poi-row');
    row.classList.toggle('is-selected', point === selectedPoint);
    row.classList.toggle('is-visited', point.visited);
    row.type = 'button';
    row.dataset.point = point.id;
    row.addEventListener('click', () => showPoint(point, true));
    const categoryIcon = decorativeIcon(point.category.icon, 'category-icon');
    categoryIcon.style.setProperty('--category-color', point.category.color);
    const label = dom('span', '', 'poi-label');
    label.append(dom('strong', point.name), dom('small', `${coordinateText(point)} · ${depthText(point.z)}`));
    if (point.visited) label.append(dom('span', '✓ 已去过', 'poi-visited-label'));
    row.append(categoryIcon, label, decorativeIcon('chevron-right', 'poi-arrow'));
    item.append(row);
    return item;
  });
  $('points-list').replaceChildren(...items);
}

function applyFilters() {
  const query = $('poi-search').value.trim().toLocaleLowerCase();
  const checked = [...$('filter-options').querySelectorAll(':checked')];
  const activeCategories = new Set(checked.map((input) => input.value));
  for (const point of points) point.visited = visitedKeys.has(point.key);
  $('visited-count').textContent = points.filter((point) => point.visited).length.toLocaleString('zh-CN');
  const matchingCategories = points.filter((point) => activeCategories.has(point.category.id) && (!excludeVisited || !point.visited));
  const selection = matchingCategories.length;
  $('selection-count').textContent = `已选 ${selection.toLocaleString('zh-CN')} / ${points.length.toLocaleString('zh-CN')} 个点位`;
  $('hide-all').disabled = checked.length === 0;
  $('show-all').disabled = checked.length === categories.size;
  visiblePoints = matchingCategories.filter((point) => point.searchText.includes(query));
  if (selectedPoint && !visiblePoints.includes(selectedPoint)) {
    selectedPoint = null;
    pointLabels.highlight(null);
  }
  visibleCount = pageSize;
  $('points-scroll').scrollTop = 0;
  map.closePopup();
  pointLayer.clearLayers();
  // Draw personal markers on top of the built-in point icons.
  const drawOrder = [...visiblePoints.filter((point) => !point.custom), ...visiblePoints.filter((point) => point.custom)];
  for (const point of drawOrder) {
    L.circleMarker(toMap(point), {
      renderer: canvas, radius: markerRadius(point), sprite: point.visited ? point.category.visitedSprite : point.category.sprite,
      stroke: false, bubblingMouseEvents: false,
    }).on({
      click: () => showPoint(point),
      mouseover: () => pointLabels.showHover(point),
      mouseout: pointLabels.hideHover,
    }).addTo(pointLayer);
  }
  pointLabels.setPoints(visiblePoints);
  renderPoints();
}

function renderCategories() {
  const grouped = new Map();
  for (const category of categories.values()) {
    if (!grouped.has(category.groupEn)) grouped.set(category.groupEn, []);
    grouped.get(category.groupEn).push(category);
  }
  for (const [group, items] of grouped) {
    const section = dom('details', '', 'category-group');
    section.open = expandedGroups.has(group);
    const summary = dom('summary');
    summary.append(
      decorativeIcon('chevron-down', 'category-chevron'),
      dom('span', items[0].groupZh, 'category-title'),
      dom('span', `${items.length} 类`, 'group-count'),
    );
    section.append(summary);
    for (const category of items) {
      const label = dom('label', '', 'category-row');
      label.style.setProperty('--category-color', category.color);
      const checkbox = dom('input');
      checkbox.type = 'checkbox';
      checkbox.value = category.id;
      checkbox.checked = category.visible;
      const count = dom('span', category.count.toLocaleString('zh-CN'), 'category-count');
      if (category === customCategory) {
        checkbox.id = 'custom-marker-filter';
        count.id = 'custom-marker-count';
      }
      label.append(
        checkbox,
        decorativeIcon(category.icon, 'category-icon'),
        dom('span', category.nameZh, 'category-name'),
        count,
      );
      section.append(label);
    }
    $('filter-options').append(section);
  }
}

function setAllCategories(checked) {
  for (const input of $('filter-options').querySelectorAll('input')) input.checked = checked;
  applyFilters();
}

$('filters').addEventListener('change', applyFilters);
$('exclude-visited').addEventListener('change', async () => {
  const checked = $('exclude-visited').checked;
  if (await persistProgress(points, visitedKeys, checked)) applyFilters();
  else $('exclude-visited').checked = excludeVisited;
});
$('poi-search').addEventListener('input', () => {
  setSidebarView($('poi-search').value.trim() ? 'points' : 'categories');
  applyFilters();
});
$('show-categories').addEventListener('click', () => setSidebarView('categories'));
$('show-points').addEventListener('click', () => setSidebarView('points'));
$('show-all').addEventListener('click', () => setAllCategories(true));
$('hide-all').addEventListener('click', () => setAllCategories(false));
$('show-more').addEventListener('click', () => {
  const next = visibleCount;
  visibleCount += pageSize;
  renderPoints();
  $('points-list').children[next]?.querySelector('button').focus();
});

async function loadData() {
  const response = await fetch(`${DATA}points.json`);
  if (!response.ok) throw new Error(`点位数据读取失败（${response.status}）`);
  const data = await response.json();
  for (const category of data.categories) {
    const [fallbackIcon, color] = groupStyle[category.groupEn] ?? groupStyle.Other;
    categories.set(category.id, {
      ...category,
      icon: categoryIcon[category.nameEn] ?? fallbackIcon,
      color: category.groupEn === 'Resources' ? resourceColor[category.nameEn] ?? color : color,
    });
  }
  await prepareCategoryMarkers(categories.values(), icon);
  const catalogPoints = data.points.map(([categoryId, chinese, english, x, y, z], id) => {
    const category = categories.get(categoryId);
    overviewBounds.extend(toMap({ x, y }));
    return {
      id, category, name: chinese || english || category.nameZh, x, y, z,
      // Catalog order can change between data imports. Identical records describe the same location.
      key: `catalog:${JSON.stringify([categoryId, english || chinese, x, y, z])}`,
      searchText: `${chinese} ${english} ${category.nameZh} ${category.nameEn}`.toLocaleLowerCase(),
    };
  });
  let progress = emptyProgress();
  try {
    progress = await loadMapProgress();
    progressReady = true;
  } catch (error) {
    console.error('读取地图记录失败', error);
    progressStatus('读取本地地图记录失败，请重新加载地图。');
  }
  visitedKeys = new Set(progress.visitedKeys);
  excludeVisited = progress.excludeVisited;
  $('exclude-visited').checked = excludeVisited;
  const savedMarkers = progress.customMarkers.map(customPoint);
  customCategory.count = savedMarkers.length;
  points = [...savedMarkers, ...catalogPoints];
  for (const [name, x, y] of data.regions) {
    const label = dom('span', name);
    const className = name === '焦油区' ? 'region-label major-region' : 'region-label';
    L.marker(toMap({ x, y }), {
      icon: L.divIcon({ className, html: label, iconSize: [0, 0] }),
      interactive: false, keyboard: false, zIndexOffset: -500,
    }).addTo(regionLayer);
  }
  renderCategories();
  $('catalog-status').hidden = true;
  $('poi-search').disabled = false;
  $('filters').disabled = false;
  updateProgressControls();
  $('data-source').title = `点位快照 ${data.builtAt.slice(0, 10)}`;
  applyFilters();
}

renderMeasurement();
initSettings();
initPlayerPosition(map, toMap);
loadData().catch((error) => {
  console.error(error);
  for (const id of ['catalog-status', 'list-message']) {
    $(id).textContent = '点位数据加载失败。';
    $(id).hidden = false;
  }
});
