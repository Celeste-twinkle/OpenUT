# 更新、移除和切回 VIVE Hub

- **更新中文版**　先关闭 SteamVR 和 OpenUT。备份原目录，用同一 fork 编译的新版本替换整套文件，保留原来的目录路径。上游安装程序可能覆盖中文改动。
- **临时切回 VIVE Hub**　退出 SteamVR，在 OpenUT 的「设置 → SteamVR」中启用「VIVE Hub 驱动程序」。退出 OpenUT 后再启动 VIVE Hub。
- **移除解压版**　退出 SteamVR，恢复 VIVE Hub 驱动程序，取消注册 OpenUT 驱动程序。确认成功后退出 OpenUT，再删除解压目录。若使用安装程序安装，请从 Windows 的「已安装的应用」卸载。遇到错误时参阅[驱动修复说明](steamvr-driver.md)。

配置保存在 `%APPDATA%\OpenUT`，日志、校准记录等数据保存在 `%LOCALAPPDATA%\OpenUT`。移除程序不会自动清空这些数据。若准备彻底清除，请先备份并确认其他版本不再使用这些文件。
