# 修復 SteamVR 驅動程式

按 OpenUT 右上角的齒輪，選擇 **SteamVR**。在「OpenUT 驅動程式」旁按「註冊」或「取消註冊」。若畫面要求重新啟動，請重新啟動 SteamVR。操作失敗時再依下列步驟處理。

## 手動註冊或取消註冊

結束 OpenUT 和 SteamVR，在 **OpenUT.exe 所在的資料夾**開啟 PowerShell。若 SteamVR 安裝在其他位置，請修改第一行的路徑。

```powershell
$vr = "C:\Program Files (x86)\Steam\steamapps\common\SteamVR\bin\win64\vrpathreg.exe"
$driver = (Resolve-Path .\openut).Path
```

- 若要註冊，請執行 `& $vr adddriver $driver`。
- 若要取消註冊，請執行 `& $vr removedriver $driver`。若已刪除程式資料夾，請直接將 `$driver` 設為原本驅動程式資料夾的完整路徑。

重新開啟 OpenUT，回到設定確認註冊狀態。移動程式前請先取消舊路徑的註冊。

## 恢復 VIVE Hub

請先嘗試在 OpenUT 的 SteamVR 設定中啟用 VIVE Hub 驅動程式。若已移除 OpenUT，請結束 SteamVR，開啟 `%LOCALAPPDATA%\openvr\openvrpaths.vrpath`，找出 `config` 指向的資料夾。備份裡面的 `steamvr.vrsettings`，僅在 `driver_vive_ultimate_tracker` 內有 `"enable": false` 時將其改成 `"enable": true` 並儲存。

[返回快速入門](README.md)
