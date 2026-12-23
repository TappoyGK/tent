# TenT

macOS 向けの 10 スロット制ターミナル＆内蔵ブラウザワークスペースです。  
`ghostty-vt`・`wgpu` / `glyphon`・`wry`（`WKWebView`）と常駐 PTY デーモンを組み合わせています。

## 主な機能

- **10 スロット管理（`Cmd+1..9` / `0`）**: サイドバーにライブサムネイル・作業ディレクトリ名・出力中／入力待ち LED を表示（Claude Code / agy / Codex のフック連携は [docs/ai-hooks.md](docs/ai-hooks.md) を参照）。ドラッグ＆ドロップでスロット順の入れ替えや折りたたみが可能
- **ペイン分割 & フォーカス追従**: 左右・上下分割（`Cmd+D` / `Cmd+Shift+D`）、マウスホバーおよびファイル D&D 時のリアルタイムフォーカス切替
- **内蔵ブラウザ（`WKWebView`）**: ターミナルと同じスロット／分割ツリー内でブラウザを管理（`Cmd+B` / `Cmd+Shift+B`）。2 本指スワイプの戻る／進む、再生中オーディオ表示、URL の `Cmd+Click` 起動、`~/Downloads` へのファイルダウンロード（同名時連番付与・完了通知）に対応
- **常駐 PTY デーモン**: GUI を再起動（`Cmd+Opt+R`）しても各ペインのシェル・TUI セッション（画面状態・代替スクリーン・モード）を維持したまま自動再接続
- **日本語・macOS 統合**: 日本語 IME プリエディット、Hiragino Sans フォールバック、DEC Mode 2026 同期描画、Finder ファイルおよびスクショ右下サムネイルの D&D に対応
- **ステータスバー**: バッテリー・Wi-Fi・バージョン表示、メモリ使用量モニターバー（緑: TenT 本体＋デーモン・1.0 GiB 基準ライン / 青紫: ペイン内で動く子プロセスの合計）、ドラッグ操作でセットできる簡易タイマー

## 動作要件

- macOS
- Rust ツールチェーン（[rust-toolchain.toml](rust-toolchain.toml) で指定）

## ビルド・実行

```bash
# 開発ビルドで起動
cargo run

# リリースビルド
cargo build --release

# macOS アプリバンドル（dist/TenT.app）の生成
./scripts/bundle-macos.sh
# /Applications へ配置して起動する例:
# cp -R dist/TenT.app /Applications/ && open /Applications/TenT.app

# テスト・フォーマット・Lint
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

## 主なショートカット

| ショートカット | 動作 |
| --- | --- |
| `Cmd+1..9` / `Cmd+0` | スロット切替（同じ番号の再押しでそのスロット内のターミナル ⇔ ブラウザをトグル） |
| `Cmd+Opt+1` / `Cmd+Opt+2` | 1-5 列 / 6-0 列の折りたたみ |
| `Cmd+\` | サイドバー全体の表示切替 |
| `Cmd+D` / `Cmd+Shift+D` | 左右分割 / 上下分割 |
| `Cmd+W` | フォーカス中のペイン／ブラウザを閉じる |
| `Cmd+[` / `Cmd+]` | 前後のペインへ移動 |
| `Cmd+Opt+Arrow` | 方向指定でペイン移動 |
| `Cmd+Ctrl+Arrow` | 分割ペイン境界をリサイズ（境界線のマウスドラッグにも対応） |
| `Cmd+O` / `Cmd+Shift+O` | ペイン最小化トグル（個別 / スロット内全ペイン一括。フォーカス中は展開・外れると再折りたたみ） |
| `Cmd+Y` / `Cmd+N` | 黄色・オレンジ通知の正誤フィードバック記録（○: 正解 / ×: 実は Active。ヘッダーの `○`/`×` ボタンにも対応、`~/.config/tent/status_feedback.jsonl` へ追記） |
| `Cmd+B` / `Cmd+Shift+B` | ターミナル ⇔ ブラウザ切替 / ブラウザを左右分割で追加 |
| `Cmd+L` / `Cmd+R` | URL バーへフォーカス / ページ再読み込み |
| `Cmd+Left` / `Cmd+Right` | ブラウザ戻る / 進む（2 本指スワイプ対応） |
| `Cmd+Click` / `Cmd+Shift+Click` | URL を内蔵ブラウザ / 外部ブラウザで開く |
| `Cmd+C` / `Cmd+V` | コピー / ペースト |
| `Cmd+F` | ペイン内検索（ターミナル・内蔵ブラウザ両対応、`Enter` / `Shift+Enter` / `Cmd+G` / `Cmd+Shift+G` / `Esc`） |
| `Cmd+K` | 画面・スクロールバックをクリア |
| `Cmd+=` / `Cmd+-` | フォーカス中ペインのフォントサイズ／ブラウザページズーム拡大・縮小（`Cmd++` / テンキー `+/-` 対応） |
| `Cmd+Shift+0` / `Cmd+Opt+0` | フォーカス中ペインのフォントサイズ／ブラウザページズームを既定値へ初期化 |
| `Cmd+Opt+R` | TenT 本体再起動（デーモン上のセッションは維持） |
| `Cmd+/` / `Cmd+?` | ショートカットヘルプ表示 |

## 設定ファイル（`config.toml`）

起動時に以下のパスから設定ファイルを読み込みます（ファイルが存在しない場合や未指定項目は既定値を使用します）。

1. `~/Library/Application Support/TenT/config.toml`
2. `~/.config/tent/config.toml`（上記が存在しない場合のフォールバック）

```toml
[font]
family = "Menlo"          # 等幅フォント名（ターミナルペイン本体・IME プリエディットに適用）
size = 13.5               # 既定フォントサイズ（pt、範囲: 8.0 〜 36.0）

[colors]
theme = "nord"            # プリセット: "default" / "tokyo-night" / "nord" / "solarized-dark" / "gruvbox-dark" / "light"
# background = "#10141c"  # 任意で 6 桁 HEX 個別上書きが可能（ターミナルペイン本体に適用）
# foreground = "#d8dee9"
# cursor = "#88c0d0"

[terminal]
shell = "/bin/zsh"        # 新規ペイン起動時のシェル（絶対パス推奨。`~` 展開・`PATH` および `/opt/homebrew/bin` 等からの検索に対応。引数付き文字列は不可。未設定時は $SHELL → /bin/zsh）
scrollback_bytes = 1000000 # スクロールバック上限（バイト数、範囲: 1,000 〜 10,000,000、既定: 1,000,000 ≒ 約 1MB）
```

> [!NOTE]
> - `Cmd+=` / `Cmd+-` によるフォントサイズ変更はフォーカス中のターミナルペイン単位で動作し、セッション終了時にはリセットされます（永続的な既定サイズは `[font] size` で設定します）。ペインの分割やウィンドウ縮小で 10 列 × 4 行未満になった場合、フォントサイズは自動縮小せずペイン矩形内でクリップされます。
> - `[colors]` と `[font] family` はターミナルペイン本体と IME プリエディットに適用されます（サイドバーやステータスバー等の UI クロームは固定テーマです）。
> - `[terminal]`（`shell` / `scrollback_bytes`）の変更は `Cmd+Opt+R` で GUI を再起動したあと、新しく開くペインから反映されます（すでに開いているペインは作成時の設定のまま維持されます）。なお、旧バージョンのデーモンに接続中でステータスバーに **「Upgrade」** ボタンが表示されている間は、デーモンをアップグレードするまで `[terminal]` の設定は反映されません。
> - 設定ファイルの構文エラーや存在しないフォント名・シェル指定などの警告は `~/Library/Logs/TenT/config.log` に記録され、起動時に警告ダイアログでも通知されます（ダイアログからログファイルを直接開けます）。

## 構成

```text
src/
├── main.rs            # エントリポイント・アプリ初期化・メイン状態管理
├── app_events.rs      # ウィンドウ・入力・マウスイベント処理
├── app_handler.rs     # イベントループハンドラ・デーモンイベント反映・再描画制御
├── app_shortcuts.rs   # ショートカットディスパッチ・ペイン内検索・URL バー編集
├── app_state.rs       # 選択・ドラッグ・検索・タイマー等の UI 状態構造体
├── config.rs          # config.toml 読み込み・テーマ配色・シェル検証・設定ログ
├── hook_cli.rs        # AI エージェント監視フック CLI（`tent hook`）
├── key_map.rs         # キー入力・US/JIS レイアウト対応
├── layout.rs          # ウィンドウ・サイドバー・ステータスバーのレイアウト計算
├── state.rs           # セッション状態の永続化（state.conf）
├── browser/           # WKWebView ライフサイクル・スワイプ・ショートカット監視
├── daemon/            # 常駐 PTY デーモン（Unix ソケット・プロトコル管理）
├── macos/             # macOS 固有処理（CWD 取得・D&D・バッテリー/Wi-Fi・通知）
├── platform/          # macOS ネイティブ AppKit ウィンドウ・NSTextField・IME 統合
├── renderer/          # wgpu / glyphon による描画（ペイン・サイドバー・バー・ヘルプ）
├── slot/              # 10 スロット・分割ツリー・セッション復旧
└── terminal_pane/     # ghostty-vt ラッパー・スナップショット・テキスト選択・検索
```

## データ・ログの保存先

- セッション状態: `~/.config/tent/state.conf`
- ブラウザ訪問履歴: `~/.config/tent/browser_history.tsv`
- デーモンソケット: `~/.config/tent/daemon.sock`
- 設定ファイル: `~/Library/Application Support/TenT/config.toml`（フォールバック: `~/.config/tent/config.toml`）
- 設定警告ログ: `~/Library/Logs/TenT/config.log`
- パニックログ: `~/Library/Logs/TenT/panic.log`

## リリース・開発手順

バージョニング規則とリリースブランチの運用手順は [docs/release.md](docs/release.md) を参照してください。

## ライセンス

Copyright (c) 2026 TAPPOY G.K.

TenT は [MIT](LICENSE-MIT) または [Apache-2.0](LICENSE-APACHE) のいずれかを選択して利用できます。
