# DLFilter

Search a local DLsite catalogue by title, circle, product ID, or genre similarity. DLFilter supports RJ, BJ, and VJ IDs, with coverage determined by the installed catalogue.

English · [日本語](README.jp.md) · [正體中文](README-tc.md) · [简体中文](README.sc.md)

## Get started

1. Download the native ZIP for your computer from [GitHub Releases](https://github.com/charasleeping/DLfilter/releases) and extract the entire folder.
2. Open the included launcher (`start.bat` on Windows, `start.command` on macOS and Linux). Keep its window open while you use the app. On macOS, put the extracted folder in `~/Applications` if Terminal cannot read it from Downloads.
3. Open **Catalogue settings** using the gear icon. Choose **Download catalogue**, or import [`works-serving.zip`](https://github.com/charasleeping/DLfilter/releases/download/v2.0/works-serving.zip) for offline setup. Older maintenance archives such as `works-db.zip` need conversion before import.

## Search and discover

Combine keywords with required or excluded genres and other filters. **Preferred genres** rank results by similarity. **Random** draws from the filtered catalogue and sorts the picks by similarity when preferred genres are selected.

Use **Check for catalogue updates** to fetch new releases from DLsite or **Backfill date range** to collect older releases. Updates preserve collected titles and reviewer votes. Start reviewer-tag collection once and follow overall progress in Catalogue Settings. You can also collect available English, Traditional Chinese, and Simplified Chinese titles. Search preferences are remembered in your browser, and named presets can be saved separately.

## Guides

- [Installation, troubleshooting, and legacy ZIP conversion](docs/installation.md)
- [Catalogue updates and maintenance](docs/database.md)
- [Local API](docs/api.md) · [Development](docs/DEVELOPMENT.md)

Revived by [charasleeping](https://github.com/charasleeping/DLfilter), based on [snowmeow2’s DLfilter](https://github.com/snowmeow2/DLfilter). [MIT license](LICENSE).
