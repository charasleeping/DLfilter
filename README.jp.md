# DLFilter

ローカルの DLsite カタログを、タイトル、サークル名、作品 ID、ジャンルの類似度から検索できます。RJ・BJ・VJ に対応し、検索できる作品はインストールしたカタログによって異なります。

[English](README.md) · 日本語 · [正體中文](README-tc.md) · [简体中文](README.sc.md)

## はじめ方

1. [GitHub Releases](https://github.com/charasleeping/DLfilter/releases) からお使いの環境に合う ZIP を取得し、フォルダーごと展開します。
2. Windows では `start.bat`、macOS と Linux では `start.command` を開きます。使用中は起動ウィンドウを開いたままにしてください。
3. 歯車からカタログ設定を開き、カタログをダウンロードするか、検索用の [`works-serving.zip`](https://github.com/charasleeping/DLfilter/releases/download/v2.0/works-serving.zip) を読み込みます。旧形式の `works-db.zip` は変換が必要です。

## 検索と更新

キーワード、必須・除外ジャンルなどの条件を組み合わせられます。好みのジャンルは類似度順に並べるために使い、ランダム検索では抽選後に並べ替えます。

カタログ設定から新作の更新や過去の期間の収集ができます。収集済みの翻訳タイトルとレビュー票は引き継がれます。レビュアータグの収集は一度開始すると連続して進み、全体の進捗を確認できます。 英語・繁体字中国語・簡体字中国語の公式タイトルも収集できます。ブラウザーは検索設定を記憶し、名前付きプリセットも保存できます。

[インストール](docs/installation.md) · [カタログ管理](docs/database.jp.md) · [API](docs/api.md) · [開発](docs/DEVELOPMENT.md)

[snowmeow2 の DLfilter](https://github.com/snowmeow2/DLfilter) を [charasleeping](https://github.com/charasleeping/DLfilter) が復活させました。
[MIT ライセンス](LICENSE)
