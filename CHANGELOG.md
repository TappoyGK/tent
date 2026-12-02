# Changelog

このプロジェクトの主な変更履歴を記録します。  
フォーマットは [Keep a Changelog](https://keepachangelog.com/ja/1.1.0/) に準拠し、バージョニングは [Semantic Versioning](https://semver.org/lang/ja/) に従います。

## [0.3.1] - Unreleased

### Added
- 分割ペインの最小化（オートハイド折りたたみ）機能を追加（`Cmd+O` で個別トグル、`Cmd+Shift+O` でスロット内全ペイン一括トグル。左右分割は細い縦バー、上下分割は細い横バーへ縮み、クリックまたはキーボード移動でフォーカスが当たると復元・外れると再折りたたみ）
- 黄色・オレンジ通知の発火スナップショットを保持し、メインヘッダーの `○`/`×` ボタンおよび `Cmd+Y`/`Cmd+N` で正誤フィードバックを `~/.config/tent/status_feedback.jsonl` へ収集する機能を追加

### Changed
- `Cmd+1..9` / `Cmd+0` で現在アクティブなスロット番号を再度押したときの動作を、隣列スロットとの往復から「そのスロット内のターミナルモード ⇔ ブラウザモード切替」へ変更
- ペインサイズ変更時（最小化切替・境界ドラッグ・ウィンドウリサイズ）のターミナル描画を高速化（幅変更時の全行テキストキャッシュ破棄を廃止してスパン変化行のみ差分再シェイプ化、境界ドラッグ中は離した瞬間に 1 回だけ PTY リサイズを送信、デーモン側も PTY リサイズを先行実行）

### Fixed
- Web ページ内のテキスト入力欄や検索バー編集中に `Cmd+←` / `Cmd+→` で「戻る／進む」が誤爆する不具合、および広告・埋め込み iframe の読み込みで URL バーや保存 URL が上書きされる不具合を修正
- 内蔵ブラウザのスワイプ戻る／進むを `WKWebView` ネイティブ実装（`allowsBackForwardNavigationGestures`）へ統一し、自前 `ScrollWheel`/`Swipe` 横取りの二重発火等による戻りすぎ不具合を修正
- 内蔵ブラウザ（`WKWebView`）に標準 macOS Safari 互換の User-Agent を設定し、YouTube ライブチャット等で「お使いのブラウザのバージョンが古いようです」と表示される問題を修正

## [0.3.0] - 2026-11-29

### Added
- 内蔵ブラウザ（`WKWebView`）でのファイルダウンロードに対応（`~/Downloads` へ安全なファイル名・同名時連番付与で保存し、完了／失敗時に macOS ネイティブ通知を表示）
- 内蔵ブラウザのページズーム（`Cmd+=` / `Cmd+-` / `Cmd+Shift+0` / `Cmd+Opt+0`）と、訪問履歴のローカル保存（`~/.config/tent/browser_history.tsv`）および `Cmd+L` URL バーでの履歴補完ポップアップ（`↑`/`↓`/`Tab`/クリック選択）を追加

## [0.2.0] - 2026-11-29

### Added
- クリップボードに画像（PNG / TIFF）が入っている状態で `Cmd+V` を押した際、`/tmp/tent-drops/` へ PNG 保存してエスケープ済みファイルパスをターミナルへ貼り付ける機能を追加
- 開発ビルドのバージョン表示へ git 短縮ハッシュを自動付与（`v0.2.0-dev@<hash>`、タグ一致時は `v0.2.0`）およびリリース手順書（`docs/release.md`）を追加
- アクティブターミナルの画面・スクロールバックをクリアする `Cmd+K` ショートカットを追加
- バックグラウンドスロットで 5 秒以上動作していた出力が完了・入力待ちへ遷移した際に macOS デスクトップ通知を送信するよう対応
- Claude Code / agy / Codex 向けのライフサイクルフック通知 CLI（`tent hook`）・デーモンプロトコル v5（`TENT_PANE_ID` / `TENT_SOCKET` 注入・AI プロセス自動判別）・設定ガイド（`docs/ai-hooks.md`）を追加
- メインパネル下端にペインごとの最終更新時刻を表示するフッターを追加し、分割ペイン内の最新更新ペイン時刻を強調表示するよう対応
- ターミナルのダブルクリックによる単語選択・トリプルクリックによる行選択およびドラッグ時の画面端オートスクロールを追加
- 分割ペイン境界線のマウスドラッグおよび `Cmd+Ctrl+Arrow` キーボード操作によるリサイズ機能（比率の永続化含む）を追加
- ターミナルペイン（スクロールバック含む・ハイライト＆前後移動）および内蔵ブラウザペインで使える `Cmd+F` ペイン内検索機能を追加
- 上部ステータスバーに TenT 本体＋常駐デーモンの合計メモリ使用量モニターバー（1.0 GiB を 80% 基準ラインとし、超過時に赤色警告）を追加
- フォーカス中のターミナルペイン単位でフォントサイズを拡大・縮小・初期化できるショートカット（`Cmd+=` / `Cmd+-` / `Cmd+Shift+0` / `Cmd+Opt+0`）と、設定ファイル `config.toml`（フォント・カラーテーマ・シェル・スクロールバック上限。`[terminal]` の変更は `Cmd+Opt+R` による GUI 再起動後に新しく開くペインから反映）を追加
- デーモンプロトコル v6 へ更新し、GUI が読み込んで解決した `shell` と `scrollback_bytes` を新規ペイン作成時にデーモンへ直接渡すよう対応（デーモン側は `config.toml` を読まず、GUI とデーモン間の設定ずれを解消）
- `config.toml` に構文エラーや設定警告（値の誤り・利用不可フォント名・起動不可シェル等）がある場合に、起動時に macOS ネイティブダイアログで警告内容と `config.log` の場所を通知する機能（「ログを開く」ボタン付き）を追加

### Fixed
- デーモンが PTY・シェル・端末の生成に失敗した際に `DaemonEvent::Exited` を送るようにし、GUI に入力不能な空ペインが残る問題を修正
- `winit` を廃止して macOS ネイティブ AppKit（`src/platform/`）およびネイティブ `NSTextField` URL バーへ移行し、内蔵ブラウザや URL バーの編集・フォーカス・IME・終了時の不具合を修正
- GUI 側デーモン受信チャネルの有界化（バックプレッシャー有効化）・GUI 側のスクロールバック上限を 10MB からデーモン側と同じ 1MB へ削減（新規ペインおよび Replay 復元失敗時のフォールバック経路）・ブラウザサムネイルの GPU テクスチャ再利用＆キャプチャ間隔緩和＆`autoreleasepool` 適用・ファイルプロミス D&D の `NSOperationQueue` 再利用により、長時間稼働・大量出力時のメモリ膨張／リークを修正
- 内蔵ブラウザ（`WKWebView`）上のリンク・ボタン等でマウスカーソルがポインタ等に切り替わらない問題を修正（`WinitView::resetCursorRects` から表示中の子 `WKWebView` 領域を除外）
- 内蔵ブラウザ（`WKWebView`）フォーカス中に基本的な編集ショートカット（`Cmd+C` / `Cmd+V` / `Cmd+Shift+V` / `Cmd+X` / `Cmd+A` / `Cmd+Z` / `Cmd+Shift+Z`）が効くように修正
- リサイズによる折り返し変化・ビューポート上部の処理中表示・再出力後の古い通知フラグ保持によるターミナル状態（黄色／オレンジ）の偽陽性を修正
- 不可視 PTY 再描画や AI TUI の下部 UI 更新によるターミナル状態（緑／黄／時刻）の偽陽性を修正（AI フック受信セッションでは PTY 出力由来の汎用判定を抑止）
- `tent hook` が stdin JSON のトップレベルフィールドを厳密に解析し、`SubagentStop` / `SubagentStart`・トップレベル `agent_id` 付きの非許可待ち `waiting`/`idle`・`agy` のバックグラウンド残存（`fullyIdle: false`、`USER_CANCELED` を除く）を無視するよう修正（`PermissionRequest` / `Notification` の許可待ちと `working` は維持）
- `PermissionRequest` フックを持たない `agy` でパーミッション確認プロンプトが出た際に緑（作業中）のまま残る問題を修正（`Working` 中の無出力 1.2 秒以上＋アクティブ画面の `agy` 確認ダイアログ選択肢ペア検知による補完）

## [0.1.22] - 2026-11-27

### Added
- TenT カスタムアプリアイコンを追加（`assets/tent-icon.png`・`assets/tent-icon-256.png`・`assets/TenT.icns`）
- macOS の Dock / `Cmd+Tab` へ起動時にカスタムアイコンを自動適用
- GitHub Actions CI（`.github/workflows/ci.yml`）を追加（`macos-latest` で `fmt` / `clippy` / `test` を自動実行）
- macOS `.app` バンドル生成スクリプト（`scripts/bundle-macos.sh`）とタグ連動の GitHub Releases 配布ワークフロー（`.github/workflows/release.yml`）を追加

## [0.1.21] - 2026-11-26

### Added
- 初回公開リリース
- 10 スロット制ターミナル＆内蔵ブラウザ（`WKWebView`）ワークスペース
- `ghostty-vt`・`wgpu` / `glyphon`・常駐 PTY デーモン（プロトコル v3）によるセッション維持
- 左右・上下のペイン分割、マウスホバー／D&D 時のリアルタイムフォーカス追従
- 日本語 IME・Hiragino Sans フォールバック・DEC Mode 2026 同期描画
- Finder ファイルおよび macOS スクショ右下サムネイルの D&D 対応（`/tmp/tent-drops/` 自動退避）
- 2 本指スワイプによるブラウザ戻る／進む、再生中オーディオ表示
- ステータスバー（バッテリー・Wi-Fi・バージョン表示・ドラッグ操作タイマー）
- デュアルライセンス（MIT / Apache-2.0）
