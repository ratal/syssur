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
