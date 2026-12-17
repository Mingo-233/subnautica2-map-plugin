"""Import the community terrain and the Wiki's public location data."""

import argparse
from collections import Counter
from concurrent.futures import ThreadPoolExecutor
from io import BytesIO
import json
from math import isfinite
from pathlib import Path
from subprocess import check_output
from tempfile import TemporaryDirectory

from PIL import Image


PROJECT = Path(__file__).resolve().parent.parent
OUTPUT = PROJECT / 'public' / 'map'
DATA = 'https://raw.githubusercontent.com/joric/subnautica/0ed59081058883bfb011e75f76461bd8d1e6f768'
WIKI = 'https://map.subnauticawiki.com/data'
TILES = 'https://wiki.subnautica.com/sn2/images'
TERRAIN_VERSION = '137997'
# Game-world coordinates of the full Proteus tile pyramid in metres, with Y increasing south.
TERRAIN_NORTHWEST = (-3868.4, 2684.6)
TERRAIN_WIDTH = 3276.8

REGIONS = {
    'Anemone Hills': '海葵丘陵', 'Plateaus': '高原区', 'Leadzone': '铅矿区',
    'Blighted Coral': '枯萎珊瑚区', 'North Raceway': '北部水道', 'Shallows': '浅滩',
    'Root Canyon': '根系峡谷', 'Graveyard': '坟场', 'Tufa Towers': '凝灰岩塔',
    'South Raceway': '南部水道', 'Power Plant': '发电站', 'Observatory': '观测站',
}


def fetch(url):
    return check_output(['curl', '-fsSL', '--retry', '2', '--max-time', '30', url])


def read_tile(tile):
    x, y = tile
    data = fetch(f'{TILES}/SN2_EA_Map_Tile_3_{x}_{y}.png?{TERRAIN_VERSION}')
    with Image.open(BytesIO(data)) as image:
        if image.size != (512, 512):
            raise ValueError(f'Unexpected terrain tile size at {x}, {y}: {image.size}')
        return x, y, image.convert('RGBA')


def import_terrain():
    tiles = [(x, y) for y in range(8) for x in range(8)]
    terrain = Image.new('RGBA', (4096, 4096))
    with ThreadPoolExecutor(max_workers=8) as pool:
        for x, y, image in pool.map(read_tile, tiles):
            terrain.paste(image, (x * 512, y * 512))
    area = terrain.getchannel('A').getbbox()
    if area is None:
        raise ValueError('The terrain tiles are empty')
    left, top, right, bottom = area
    metres_per_pixel = TERRAIN_WIDTH / terrain.width
    west, north = TERRAIN_NORTHWEST
    filename = f'terrain-{TERRAIN_VERSION}.webp'
    metadata = {
        'version': TERRAIN_VERSION,
        'file': filename,
        'corners': [
            [round(west + left * metres_per_pixel, 3), round(north + top * metres_per_pixel, 3)],
            [round(west + right * metres_per_pixel, 3), round(north + bottom * metres_per_pixel, 3)],
        ],
    }
    with TemporaryDirectory(dir=OUTPUT) as directory:
        temporary = Path(directory) / filename
        terrain.crop(area).save(temporary, 'WEBP', quality=92, method=6)
        temporary.replace(OUTPUT / filename)
    (PROJECT / 'src' / 'terrain.json').write_text(json.dumps(metadata, indent=2) + '\n', encoding='utf-8')


def import_regions():
    features = json.loads(fetch(f'{DATA}/data/regions.json'))['features']
    regions = []
    for feature in features:
        title = feature['properties']['title']
        ring = feature['geometry']['coordinates'][0][:-1]
        x = sum(point[0] for point in ring) / len(ring) / 100
        y = sum(point[1] for point in ring) / len(ring) / 100
        regions.append([REGIONS.get(title, title), round(x, 1), round(y, 1)])
    return [*regions, ['焦油区', -2475, 3490]]


def point_values(marker):
    x, y, z = marker['x'], marker['y'], marker.get('z')
    depth = marker.get('depth')
    if not all(isfinite(value) for value in (x, y)):
        raise ValueError(f"Missing world coordinates for {marker['id']}")
    if z is not None:
        # The world Z coordinate is in centimetres, like X and Y. Some rows
        # in the source round the separate depth field using a different scale.
        elevation = round(z / 100, 4)
    else:
        elevation = -depth if depth is not None else None
    return [marker['categoryId'], marker['nameZh'], marker['nameEn'], round(x / 100, 4), round(y / 100, 4), elevation]


def import_points():
    snapshot = json.loads(fetch(f'{WIKI}/markers.json'))
    categories = json.loads(fetch(f'{WIKI}/categories.json'))['categories']
    markers = snapshot['markers']
    actual_counts = Counter(marker['categoryId'] for marker in markers)
    declared_counts = {category['id']: category['count'] for category in categories}
    if (
        actual_counts != Counter(declared_counts)
        or len(declared_counts) != len(categories)
        or len({marker['id'] for marker in markers}) != len(markers)
    ):
        raise ValueError('The Wiki marker and category counts do not match')

    category_fields = ('id', 'groupEn', 'groupZh', 'nameZh', 'nameEn', 'count', 'visible')
    data = {
        'builtAt': snapshot['builtAt'],
        'categories': [{key: category[key] for key in category_fields} for category in categories],
        'points': [point_values(marker) for marker in markers],
        'regions': import_regions(),
    }
    with TemporaryDirectory(dir=OUTPUT) as directory:
        temporary = Path(directory) / 'points.json'
        temporary.write_text(json.dumps(data, ensure_ascii=False, separators=(',', ':')) + '\n', encoding='utf-8')
        temporary.replace(OUTPUT / 'points.json')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--points-only', action='store_true', help='Keep the existing terrain image')
    args = parser.parse_args()
    OUTPUT.mkdir(parents=True, exist_ok=True)
    if not args.points_only:
        import_terrain()
    import_points()
