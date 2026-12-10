# 一般メニュー、ツールバー、ビュー、設定、ダイアログおよびステータス (ja)

project = プロジェクト
rover-system = ローバーシステム
doorbell-system = ドアベルシステム (チュートリアル)
new-blank-project = 新規空プロジェクト
toggle-explorer = エクスプローラー
toggle-inspector = インスペクター
toggle-ai = AI アシスタント
sync-and-git = 同期 & Git

general = 一般
interconnection = 相互接続
action-flow = アクションフロー
state-transition = 状態
sequence = シーケンス
geometry = ジオメトリ
grid = グリッド
browser = ブラウザー

interchange = 相互変換 (.kpar / JSON / XMI)
auto-layout = 自動レイアウト
save-layout = レイアウト保存
reset-wire-routing = 配線をリセット
orientation-tb = 上下
orientation-lr = 左右
palette = パレット
wire = 配線:
fit = 全体表示
format = 整形

connect = 接続
disconnect = 切断
commit-git-snapshot = Git スナップショットをコミット
settings = 設定
online = オンライン
syncing = 同期中
offline = オフライン
undo = 元に戻す
redo = やり直す
cmd = コマンド:
diagnostics = 診断
history = 履歴

tab-explorer = モデルエクスプローラー
tab-diagram = SysML v2 ダイアグラム
tab-details = 詳細
tab-code-editor = .sysml コード
tab-ai = AI
tab-traceability = トレーサビリティ
tab-verification = 検証

display-and-hidpi = 表示と HiDPI スケーリング
auto-hidpi = 自動 HiDPI ブースト
detected-dpi = OS ネイティブ DPI スケール
ui-scale = UI ズーム倍率
base-font-size = 基本フォントサイズ (pt)
language = 言語
language-auto = システム既定
reset-defaults = 既定値に戻す
close = 閉じる

rename-title = 要素の名前変更
apply = 適用
cancel = キャンセル

status-imported-files = { $count ->
   *[other] { $count } 個のモデルファイルをインポートしました
}
status-saved-files = { $count ->
   *[other] { $count } 個のファイルを { $target } に保存しました
}

save-to-target-tip = { $target } に保存 (Ctrl+S)
save-model-tip = モデルを保存... (Ctrl+S)
sync-display-name = 表示名:
sync-your-name-hint = お名前
sync-ws-url = サーバー WebSocket URL:
sync-git-requested = Git スナップショットのコミットを要求しました...
sync-peer-file = ファイル
sync-peer-view = ビュー
sync-peer-selected = 選択中
status-ready = 準備完了

split-pkg-subtitle = パッケージ: { $pkg } (元ファイル: { $file })
split-pkg-new-file = 新しいワークスペースファイル (.sysml):
split-pkg-browse = 参照...
split-pkg-add-import = 親パッケージに `private import { $pkg }::*;` を追加
split-pkg-preserve-imports = 親ファイル/パッケージの import を保持
split-pkg-switch-file = エディターのアクティブファイルを新しいファイルに切り替え
split-pkg-save-disk = 新しいファイルをただちにディスクへ保存
split-pkg-disk-path = ディスク上のパス: { $path }

view-textual = テキスト表記
view-textual-tip = 標準 SysML v2 テキスト表記として表示 (Views::asTextualNotation)
view-flip-orientation-tip = 上下 / 左右を切り替え
view-save-layout-view-tip = ノード位置・サイズ・ポート・配線をこの .sysml ビュー内の @DiagramLayout に保存
view-save-layout-root-tip = このルートを公開する新しい SysML view ブロックを作成し @DiagramLayout を .sysml に保存
export-menu = エクスポート...
export-save-svg = SVG を保存...
export-save-png = PNG を保存...
export-save-puml = PlantUML (.puml) を保存...
export-save-mermaid = Mermaid (.mmd) を保存...
export-copy-svg = SVG をコピー
export-copy-puml = PlantUML をコピー
export-copy-mermaid = Mermaid をコピー
export-theme-label = テーマ:
export-theme-light = ライト
export-theme-dark = ダーク
cjk-font-loading = CJK フォントを読み込み中...
cjk-font-unavailable = CJK フォントを利用できません (Noto Sans CJK をインストールするか fonts/ に配置してください)
theme-appearance = 外観
theme-label = テーマ
theme-dark = ダーク
theme-light = ライト
theme-toggle-tip = ダーク / ライトテーマを切り替え

rail-explorer = モデルエクスプローラー
rail-traceability = トレーサビリティ
rail-verification = 検証
rail-ai = AI アシスタント
rail-settings = 設定

cmd-pal-trigger = 要素・ビュー・コマンドを検索…  (Ctrl+K)
cmd-pal-hint = 要素・ビュー・操作を検索（クイック CLI は `> part x : T` のように入力）…
cmd-pal-empty = 一致する要素・ビュー・コマンドがありません
cmd-pal-kind-action = 操作
cmd-pal-kind-view = ビュー
cmd-pal-kind-cli = クイック CLI
cmd-pal-act-toggle-theme = ダーク / ライトテーマを切り替え
cmd-pal-act-toggle-focus = ダイアグラムのフォーカスモードを切り替え
cmd-pal-act-toggle-ports = ポートラベル表示を切り替え
cmd-pal-act-toggle-explorer = エクスプローラーを表示 / 非表示
cmd-pal-act-toggle-inspector = インスペクターを表示 / 非表示
cmd-pal-act-open-verification = 検証ダッシュボードを開く
cmd-pal-act-open-traceability = トレーサビリティマトリクスを開く
cmd-pal-act-open-ai = AI アシスタントを開く
cmd-pal-act-open-settings = 設定を開く

hud-zoom-in-tip = 拡大
hud-zoom-out-tip = 縮小
hud-zoom-reset-tip = ズームを 100% に戻す
hud-fit-tip = ダイアグラムを画面に合わせる
hud-focus = フォーカス
hud-focus-tip = フォーカスモード: 選択要素に関係のない配線を淡色表示
hud-ports = ポート
hud-ports-tip = ポート名を表示 / 非表示（45% 未満で自動非表示）
hud-help-tip = キャンバス操作とキーボードショートカット
hud-help-title = キャンバス操作一覧
hud-help-pan = 背景ドラッグ / 中ボタンドラッグ: パン移動
hud-help-zoom = マウスホイール: カーソル位置を中心に拡大縮小
hud-help-move = ノードをドラッグ: ブロックを移動
hud-help-multiselect = Ctrl/Shift+クリック または 背景ドラッグ: 複数選択
hud-help-wire = Shift+ポートをドラッグ: ポート間を配線・接続
hud-help-palette = Ctrl+K: コマンド＆シンボルパレットを開く
hud-banner-wiring = { $node }.{ $port } から配線中 ({ $kind }): 接続先ポートをクリック (Esc でキャンセル)
hud-banner-rel = { $rel } 関連: 対象ノードをクリック (Esc でキャンセル)
hud-banner-tool = ツール: { $tool } (キャンバスまたはコンテナをクリック, Esc でキャンセル)
hud-banner-selected = 選択中: { $count } ノード (ドラッグで移動, Esc で解除)
alm-sync = ALM同期
alm-sync-tip = Codebeamer・OSLC・ReqIFと要件および制約を同期
alm-tab-connection = 接続とトラッカー
alm-tab-preview = 差分プレビューと競合
alm-provider = プロバイダー:
alm-base-url = サーバー / カタログURL:
alm-project-id = プロジェクトID:
alm-auth-mode = 認証方式:
alm-username = ユーザー名:
alm-password = パスワード:
alm-token = Bearerトークン:
alm-remember-creds = 認証情報をローカルに保存
alm-test-connection = 接続テスト＆トラッカー取得
alm-trackers-heading = トラッカーマッピング
alm-add-tracker = + トラッカー追加
alm-direction = 同期方向:
alm-preview-diff = 差分プレビュー
alm-apply-sync = 選択を適用
alm-reqif-import = ReqIFインポート...
alm-reqif-export = ReqIFエクスポート...
cmd-pal-act-open-alm = ALM / Codebeamer 同期を開く
recent-workspaces = 最近開いたワークスペース
recent-workspaces-empty = （最近のワークスペースなし）
clear-recent-workspaces = 履歴をクリア
alm-discover-fields = フィールドを取得
alm-oauth-sign-in = SSOでサインイン
alm-auth-url = 認証URL:
alm-token-url = トークンURL:
alm-client-id = クライアントID:
alm-scopes = スコープ:
about-heading = Syssur について
about-version = バージョン:
about-commit = コミット:
about-build-date = ビルド日:
about-runtime = ランタイム:
about-copy-info = バージョン情報をコピー
about-copied = バージョン情報をクリップボードにコピーしました
