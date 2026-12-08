# DLFilter

依標題、社團、作品 ID 或類型相似度搜尋本機 DLsite 目錄。支援 RJ、BJ 和 VJ，實際涵蓋範圍取決於已安裝的目錄。

[English](README.md) · [日本語](README.jp.md) · 正體中文 · [简体中文](README.sc.md)

## 開始使用

1. 從 [GitHub Releases](https://github.com/charasleeping/DLfilter/releases) 下載適合你電腦的 ZIP 並完整解壓縮。
2. Windows 開啟 `start.bat`，macOS 和 Linux 開啟 `start.command`。使用期間請保持啟動視窗開啟。
3. 點選齒輪開啟目錄設定，下載目錄或匯入搜尋用的 [`works-serving.zip`](https://github.com/charasleeping/DLfilter/releases/download/v2.0/works-serving.zip)。舊版 `works-db.zip` 須先轉換。

## 搜尋與更新

可組合關鍵字、必要類型、排除類型及其他篩選條件。偏好類型用於依相似度排序，隨機搜尋會先抽取作品再排序。

在目錄設定中檢查新作或補收指定日期的作品。更新會保留已收集的翻譯標題及評論投票。評論者標籤只需啟動一次即可持續收集，並可查看整體進度。也可收集官方英文、正體中文和簡體中文標題。瀏覽器會記住搜尋設定，你也可以另存具名預設。

[安裝指南](docs/installation.md) · [目錄維護](docs/database.zh-tw.md) · [API](docs/api.md) · [開發](docs/DEVELOPMENT.md)

由 [charasleeping](https://github.com/charasleeping/DLfilter) 恢復維護，基於 [snowmeow2 的 DLfilter](https://github.com/snowmeow2/DLfilter)。
[MIT 授權條款](LICENSE)
