# AI アシスタントチャット & プロバイダー設定 (ja)

ai-clear = クリア
ai-undo = AI を元に戻す
ai-undo-tip = 直前の AI ターンによるすべてのモデル編集を元に戻す
ai-settings-tip = 設定で AI プロバイダー、CLI エージェント、またはローカル LLM を構成
ai-include-context = コンテキストを含める
ai-prompt-hint = Syssur AI に part・port・要求・状態などの編集を依頼... (Enter で送信、Shift+Enter で改行)
ai-stop = 停止
ai-send = 送信
ai-empty-heading = Syssur AI に SysML v2 モデルの調査・作成・リファクタリングを依頼:
ai-starter-1 = このモデルアーキテクチャを要約し、警告やエラーを一覧表示してください。
ai-starter-2 = 出力ポートを持つ新しい Sensor サブシステム part def を追加し、システムに接続してください。
ai-starter-3 = すべての要求を確認し、未充足または違反している制約を説明してください。
ai-role-user = あなた
ai-cli-debug-log = { $count ->
   *[other] CLI デバッグログ ({ $count } 行)
}

ai-detected-heading = 検出されたローカルエージェント & プロバイダー
ai-rescan = 再スキャン
ai-scanning-hint = インストール済み CLI エージェント、Ollama/LM Studio、環境変数 API キーを検出中...
ai-no-backends-hint = ローカル CLI エージェント (claude, gemini, codex, opencode)、稼働中の Ollama/LM Studio、または環境 API キーが見つかりません。
ai-detection-details = 検出の詳細
ai-active = 使用中
ai-use = 使用
ai-provider-config = プロバイダー設定
ai-provider-label = プロバイダー:
ai-cli-auth-hint = 認証済みのローカル CLI エージェントを使用します (API キー不要)。
ai-cli-binary-label = CLI バイナリ:
ai-model-override-label = モデル上書き:
ai-default-cli-config-hint = 既定 (CLI エージェント設定を使用)
ai-extra-flags-label = 追加フラグ:
ai-extra-flags-hint = スペース区切りの任意 CLI フラグ
ai-base-url-label = ベース URL:
ai-model-label = モデル:
ai-api-key-label = API キー:
ai-optional = 任意
ai-show = 表示
ai-hide = 非表示
ai-detected-env-var = 環境変数 { $var } を検出しました
ai-remember-api-key = API キーを記憶する
ai-max-steps-prefix = 最大ステップ:
ai-no-key-local = ローカルサーバーでは API キーは不要です
ai-save-settings = AI 設定を保存
ai-refresh = 更新
ai-refresh-tip = この CLI エージェントまたはプロバイダー API から利用可能なモデルを取得
ai-available-models = 利用可能なモデル:
ai-default-cli-config = 既定 (CLI 設定)
ai-choose-model = モデルを選択
ai-context-length-label = コンテキスト長:
ai-context-length-auto = 自動 (Ollama 既定)
ai-context-length-tip = Ollama に送信するコンテキストウィンドウ (num_ctx)。0 / 自動でサーバー既定値を使用します。
ai-allow-all-tools = エージェントに確認なしですべてのツールの実行を許可
ai-allow-all-tools-tip = ワークスペースのコピー外でも、ユーザー権限でのシェルコマンド実行を含みます。オフの場合、エージェントはファイルの編集のみ可能です。
