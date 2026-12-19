# UE4SS 安装包（仅用于方便下载，不打入应用安装包）

- **文件**：`UE4SS_v4.0.0.zip`（8.4 MB）
- **来源**：[RE-UE4SS Official Releases (v4.0.0)](https://github.com/UE4SS-RE/RE-UE4SS/releases/tag/v4.0.0)
- **许可**：MIT License（见压缩包内 `ue4ss/LICENSE`）

## 安装方式

1. 下载 `UE4SS_v4.0.0.zip`，打开本悬浮窗的「设置 → 实时玩家位置（UE4SS）」，开启实时定位，等待自动扫描游戏目录。
2. 点击「自动解压安装 UE4SS」，选择下载的 ZIP 文件。程序自动将 `dwmapi.dll` 和 `ue4ss` 文件夹安装到《深海迷航 2》的 `Subnautica2\Binaries\Win64\`（或 `WinGDK\`）目录，并将 `ue4ss\UE4SS-settings.ini` 中的 `GuiConsoleEnabled` 设置为 `0`，随后写入定位脚本。
3. 确认定位脚本写入成功后保存设置。如果游戏已经运行，请重启游戏。只有找到游戏目录后才能安装 UE4SS，确认 UE4SS 已安装后才能手动写入定位脚本。Windows 下定位脚本就绪后才能保存启用实时定位的设置。

如果已有 UE4SS 安装，自动安装会保留原有的设置和 `mods.txt`，并更新重名文件及定位脚本。
