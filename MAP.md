# 深海迷航 2 互动地图

本地版支持拖动、缩放、按分类筛选点位、中英文搜索和 A/B 两点测距。

## 启动

开发环境需要 Node.js 20.19+ 或 22.12+。首次安装依赖后，地图、点位和测距都可离线使用。

```sh
npm ci
npm run dev:map
```

打开 [本地地图](http://127.0.0.1:5173/)。`npm run build:map` 生成 `dist/`，可用 `npm run preview:map` 在本机预览。运行 `npm run dev` 可在 Tauri 悬浮窗中使用地图。

## 查找资源和地点

在左侧「分类」展开「资源」，可单独勾选钛、石英等 16 个资源分类。每行右侧是该分类的点位总数。地图在图标旁显示点位名称，密集区域可放大查看，也可将鼠标移到图标上查看省略的名称。搜索栏会在已勾选分类中按中英文查找，点击「点位列表」可直接浏览已勾选的点位，选中条目会在地图上定位。

## 测距

1. 打开右上角的「测距」，点击「开始测距」。
2. 在底图上依次点击 A 点和 B 点，也可以点击地图上的图标、名称或左侧列表中的条目选点。
3. 地图会连接两点并显示以米计的水平直线距离。如果两点都是有深度数据的地图标记，还会显示三维直线距离。按 Esc 可退出选点，点击「清除」可移除当前测量。

距离使用游戏的笛卡尔世界坐标。水平距离用 X 和 Y 的差值计算，三维距离再计入 Z 的差值。缩放或拖动不影响测量结果。

## 数据来源

底图使用 Subnautica 2 Wiki 的 Proteus Map 137997 版，覆盖焦油区。原图瓦片已拼合、裁剪并转换为 WebP，以便离线使用。底图署名 Subnautica 2 Wiki 贡献者，适用 Wiki 的 CC BY-NC-SA 3.0 许可。 [底图来源](https://wiki.subnautica.com/sn2/Proteus_Map) · [许可](https://creativecommons.org/licenses/by-nc-sa/3.0/)

点位来自深海迷航知识库与碧蓝之星社区互动地图的 2026-12-10 快照，共 8 个分组、86 个分类、8,135 个点位。早期区域的名称位置参考 Joric 的区域数据。 [点位来源](https://map.subnauticawiki.com/) · [Joric 区域数据](https://github.com/joric/subnautica/blob/0ed5908/data/regions.json) · [Joric 上游许可](public/map/UNLICENSE)

在装有 `curl` 和 Python Pillow 的环境中，运行 `python3 scripts/import-map.py --points-only` 可更新点位快照。省略 `--points-only` 还会重建底图。
