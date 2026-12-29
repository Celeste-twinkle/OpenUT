# 更新、移除及切回 VIVE Hub

- **更新中文版**　先結束 SteamVR 和 OpenUT。備份原資料夾，以同一個 fork 編譯的新版完整取代舊版檔案，保留原本的路徑。上游安裝程式可能覆蓋中文版的修改。
- **暫時切回 VIVE Hub**　結束 SteamVR，在 OpenUT 的「設定 → SteamVR」中啟用「VIVE Hub 驅動程式」。結束 OpenUT 後再啟動 VIVE Hub。
- **移除解壓縮版**　結束 SteamVR，恢復 VIVE Hub 驅動程式，取消註冊 OpenUT 驅動程式。確認成功後結束 OpenUT，再刪除解壓縮的資料夾。若使用安裝程式安裝，請從 Windows 的「已安裝的應用程式」解除安裝。若出現錯誤，請參閱[驅動程式修復說明](steamvr-driver.md)。

設定存放在 `%APPDATA%\OpenUT`，記錄、校正資料等存放在 `%LOCALAPPDATA%\OpenUT`。移除程式後仍會保留這些資料。若要完全清除，請先備份並確認其他版本不再使用這些檔案。
