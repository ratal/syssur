# AI 助手聊天与提供商设置 (zh-CN)

ai-clear = 清空
ai-undo = 撤销 AI
ai-undo-tip = 撤销上一轮 AI 所做的全部模型修改
ai-settings-tip = 在设置中配置 AI 提供商、CLI 代理或本地 LLM
ai-include-context = 包含上下文
ai-prompt-hint = 让 Syssur AI 编辑 part、端口、需求、状态...（Enter 发送，Shift+Enter 换行）
ai-stop = 停止
ai-send = 发送
ai-empty-heading = 让 Syssur AI 检查、创建或重构您的 SysML v2 模型:
ai-starter-1 = 总结该模型架构并列出所有警告或错误。
ai-starter-2 = 新增一个带输出端口的 Sensor 子系统 part def，并在系统中将其连接。
ai-starter-3 = 检查所有需求并解释未满足或违反的约束。
ai-role-user = 您
ai-cli-debug-log = { $count ->
   *[other] CLI 调试日志 ({ $count } 行)
}

ai-detected-heading = 检测到的本地代理与提供商
ai-rescan = 重新扫描
ai-scanning-hint = 正在扫描已安装的 CLI 代理、Ollama/LM Studio 与环境变量 API 密钥...
ai-no-backends-hint = 未检测到本地 CLI 代理 (claude, gemini, codex, opencode)、运行中的 Ollama/LM Studio 或环境变量 API 密钥。
ai-detection-details = 检测详情
ai-active = 当前使用
ai-use = 使用
ai-provider-config = 提供商配置
ai-provider-label = 提供商:
ai-cli-auth-hint = 使用您已认证的本地 CLI 代理（无需 API 密钥）。
ai-cli-binary-label = CLI 可执行文件:
ai-model-override-label = 模型覆盖:
ai-default-cli-config-hint = 默认（来自 CLI 代理配置）
ai-extra-flags-label = 额外参数:
ai-extra-flags-hint = 可选的空格分隔 CLI 参数
ai-base-url-label = 基础 URL:
ai-model-label = 模型:
ai-api-key-label = API 密钥:
ai-optional = 可选
ai-show = 显示
ai-hide = 隐藏
ai-detected-env-var = 已从环境变量检测到 { $var }
ai-remember-api-key = 记住 API 密钥
ai-max-steps-prefix = 最大步数:
ai-no-key-local = 本地服务器无需 API 密钥
ai-save-settings = 保存 AI 设置
ai-refresh = 刷新
ai-refresh-tip = 从此 CLI 代理或提供商 API 查询可用模型
ai-available-models = 可用模型:
ai-default-cli-config = 默认（CLI 配置）
ai-choose-model = 选择模型
ai-context-length-label = 上下文长度：
ai-context-length-auto = 自动（Ollama 默认）
ai-context-length-tip = 发送给 Ollama 的上下文窗口 (num_ctx)。设为 0 / 自动以使用服务器默认值。
ai-allow-all-tools = 允许代理无需确认即可运行任何工具
ai-allow-all-tools-tip = 包括以您的用户权限在工作区副本之外运行 shell 命令。关闭时，代理只能编辑文件。
