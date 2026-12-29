# 修复 SteamVR 驱动程序

在 OpenUT 右上角打开设置，选择 **SteamVR**。在「OpenUT 驱动程序」旁点击「注册」或「取消注册」。如果提示重启，请重启 SteamVR。操作失败时再用以下方法。

## 手动注册或取消注册

退出 OpenUT 和 SteamVR，在 **OpenUT.exe 所在目录**打开 PowerShell。若 SteamVR 装在其他位置，请修改第一行的路径。

```powershell
$vr = "C:\Program Files (x86)\Steam\steamapps\common\SteamVR\bin\win64\vrpathreg.exe"
$driver = (Resolve-Path .\openut).Path
```

- 要注册，请运行 `& $vr adddriver $driver`。
- 要移除注册，请运行 `& $vr removedriver $driver`。如果已经删除程序目录，请直接将 `$driver` 设为原先的驱动文件夹完整路径。

启动 OpenUT，返回设置检查注册状态。移动程序前请先取消旧路径的注册。

## 恢复 VIVE Hub

优先在 OpenUT 的 SteamVR 设置中启用 VIVE Hub 驱动程序。如果程序已经删除，退出 SteamVR，打开 `%LOCALAPPDATA%\openvr\openvrpaths.vrpath`，查找 `config` 指向的目录。备份该目录下的 `steamvr.vrsettings`，仅当 `driver_vive_ultimate_tracker` 内有 `"enable": false` 时将其改为 `"enable": true`，然后保存。

[返回快速入门](README.md)
