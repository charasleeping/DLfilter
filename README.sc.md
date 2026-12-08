# DLFilter

按标题、社团、作品 ID 或类型相似度搜索本地 DLsite 目录。支持 RJ、BJ 和 VJ，实际覆盖范围取决于已安装的目录。

[English](README.md) · [日本語](README.jp.md) · [正體中文](README-tc.md) · 简体中文

## 开始使用

1. 从 [GitHub Releases](https://github.com/charasleeping/DLfilter/releases) 下载适合你电脑的 ZIP，并完整解压。
2. Windows 打开 `start.bat`，macOS 和 Linux 打开 `start.command`。使用期间请保持启动窗口开启。
3. 点击齿轮打开目录设置，下载目录或导入搜索用的 [`works-serving.zip`](https://github.com/charasleeping/DLfilter/releases/download/v2.0/works-serving.zip)。旧版 `works-db.zip` 需要先转换。

## 搜索和更新

可组合关键词、必需类型、排除类型及其他筛选条件。偏好类型用于按相似度排序，随机搜索会先抽取作品再排序。

在目录设置中检查新作或补收指定日期的作品。更新会保留已收集的翻译标题和评论投票。评论者标签只需启动一次即可持续收集，并可查看总体进度。还可收集官方英文、繁体中文和简体中文标题。浏览器会记住搜索设置，你也可以另存命名预设。

[安装指南](docs/installation.md) · [目录维护](docs/database.zh-cn.md) · [API](docs/api.md) · [开发](docs/DEVELOPMENT.md)

由 [charasleeping](https://github.com/charasleeping/DLfilter) 恢复维护，基于 [snowmeow2 的 DLfilter](https://github.com/snowmeow2/DLfilter)。
[MIT 许可证](LICENSE)
