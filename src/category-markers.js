import L from 'leaflet';

export const LANDMARK_MARKER_RADIUS = 11;

export function markerRadius(point) {
  return point.custom || point.category.groupEn === 'Locations' || point.category.groupEn === 'Communications' ? LANDMARK_MARKER_RADIUS : 9;
}

export const CategoryMarkerCanvas = L.Canvas.extend({
  // Use Leaflet's circle-marker bounds and hit testing for the icon layer.
  _updateCircle(layer) {
    if (!this._drawing || layer._empty()) return;
    const { x, y } = layer._point;
    const radius = layer.getRadius();
    this._ctx.drawImage(layer.options.sprite, x - radius, y - radius, radius * 2, radius * 2);
  },
});

async function makeSprite(icon, color) {
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="56" height="56" viewBox="0 0 28 28">
    <rect x="1" y="1" width="26" height="26" rx="7" fill="#10242c" fill-opacity=".94"
      stroke="${color}" stroke-opacity=".55" stroke-width="1.3"/>
    <g transform="translate(4 4) scale(.833333)">${icon.replace('currentColor', color)}</g>
  </svg>`;
  const image = new Image();
  image.src = `data:image/svg+xml,${encodeURIComponent(svg)}`;
  await image.decode();

  const sprite = document.createElement('canvas');
  sprite.width = image.naturalWidth;
  sprite.height = image.naturalHeight;
  sprite.getContext('2d').drawImage(image, 0, 0);
  return sprite;
}

function makeVisitedSprite(sprite) {
  const visited = document.createElement('canvas');
  visited.width = sprite.width;
  visited.height = sprite.height;
  const context = visited.getContext('2d');
  context.globalAlpha = 0.55;
  context.drawImage(sprite, 0, 0);
  context.globalAlpha = 1;
  context.beginPath();
  context.arc(43, 43, 12, 0, 2 * Math.PI);
  context.fillStyle = '#84e2d7';
  context.fill();
  context.strokeStyle = '#10242c';
  context.lineWidth = 3;
  context.stroke();
  context.beginPath();
  context.moveTo(37, 43);
  context.lineTo(41, 47);
  context.lineTo(49, 39);
  context.lineCap = 'round';
  context.lineJoin = 'round';
  context.stroke();
  return visited;
}

export async function prepareCategoryMarkers(categories, getIcon) {
  const sprites = new Map();
  await Promise.all([...categories].map(async (category) => {
    const key = `${category.icon} ${category.color}`;
    if (!sprites.has(key)) sprites.set(key, makeSprite(getIcon(category.icon), category.color).then((sprite) => ({
      sprite, visitedSprite: makeVisitedSprite(sprite),
    })));
    const { sprite, visitedSprite } = await sprites.get(key);
    category.sprite = sprite;
    category.visitedSprite = visitedSprite;
  }));
}
