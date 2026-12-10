# 通用菜单、工具栏、视图、设置、对话框与状态消息 (zh-CN)

project = 项目
rover-system = 漫游车系统
doorbell-system = 门铃系统（教程）
new-blank-project = 新建空白项目
toggle-explorer = 浏览器
toggle-inspector = 检查器
toggle-ai = AI 助手
sync-and-git = 同步与 Git

general = 常规
interconnection = 互联
action-flow = 动作流
state-transition = 状态
sequence = 时序
geometry = 几何
grid = 网格
browser = 浏览

interchange = 互操作 (.kpar / JSON / XMI)
auto-layout = 自动布局
save-layout = 保存布局
reset-wire-routing = 重置连线路径
orientation-tb = 纵向
orientation-lr = 横向
palette = 面板
wire = 连线:
fit = 适应视图
format = 格式化

connect = 连接
disconnect = 断开
commit-git-snapshot = 提交 Git 快照
settings = 设置
online = 在线
syncing = 同步中
offline = 离线
undo = 撤销
redo = 重做
cmd = 命令:
diagnostics = 诊断
history = 历史

tab-explorer = 模型浏览器
tab-diagram = SysML v2 图表
tab-details = 详情
tab-code-editor = .sysml 代码
tab-ai = AI
tab-traceability = 可追溯性
tab-verification = 验证

display-and-hidpi = 显示与 HiDPI 缩放
auto-hidpi = 自动 HiDPI 增强
detected-dpi = 系统原生 DPI 缩放
ui-scale = 界面缩放比例
base-font-size = 基础字号 (pt)
language = 语言
language-auto = 系统默认
reset-defaults = 恢复默认设置
close = 关闭

rename-title = 重命名元素
apply = 应用
cancel = 取消

status-imported-files = { $count ->
   *[other] 已导入 { $count } 个模型文件
}
status-saved-files = { $count ->
   *[other] 已保存 { $count } 个文件至 { $target }
}

save-to-target-tip = 保存至 { $target } (Ctrl+S)
save-model-tip = 保存模型... (Ctrl+S)
sync-display-name = 显示名称:
sync-your-name-hint = 您的名称
sync-ws-url = 服务器 WebSocket URL:
sync-git-requested = 已请求提交 Git 快照...
sync-peer-file = 文件
sync-peer-view = 视图
sync-peer-selected = 当前选中
status-ready = 就绪

split-pkg-subtitle = 包: { $pkg } (来自 { $file })
split-pkg-new-file = 新建工作区文件 (.sysml):
split-pkg-browse = 浏览...
split-pkg-add-import = 在父包中添加 `private import { $pkg }::*;`
split-pkg-preserve-imports = 保留外层文件/包的 import 声明
split-pkg-switch-file = 将编辑器当前文件切换至新文件
split-pkg-save-disk = 立即将新文件保存到磁盘
split-pkg-disk-path = 磁盘路径: { $path }

view-textual = 文本视图
view-textual-tip = 以标准 SysML v2 文本表示法显示视图 (Views::asTextualNotation)
view-flip-orientation-tip = 切换 纵向 / 横向
view-save-layout-view-tip = 将节点位置、尺寸、端口和连线保存为该 .sysml 视图中的 @DiagramLayout
view-save-layout-root-tip = 新建暴露该根元素的 SysML view 块并将 @DiagramLayout 保存到 .sysml
export-menu = 导出...
export-save-svg = 保存 SVG...
export-save-png = 保存 PNG...
export-save-puml = 保存 PlantUML (.puml)...
export-save-mermaid = 保存 Mermaid (.mmd)...
export-copy-svg = 复制 SVG
export-copy-puml = 复制 PlantUML
export-copy-mermaid = 复制 Mermaid
export-theme-label = 主题:
export-theme-light = 浅色
export-theme-dark = 深色
cjk-font-loading = 正在加载 CJK 字体...
cjk-font-unavailable = CJK 字体不可用（请安装 Noto Sans CJK 或放置到 fonts/ 目录）
theme-appearance = 外观
theme-label = 主题
theme-dark = 深色
theme-light = 浅色
theme-toggle-tip = 切换深色 / 浅色主题

rail-explorer = 模型浏览器
rail-traceability = 可追溯性
rail-verification = 验证
rail-ai = AI 助手
rail-settings = 设置

cmd-pal-trigger = 搜索元素、视图与命令…  (Ctrl+K)
cmd-pal-hint = 输入搜索元素、视图或操作（或使用 `> part x : T` 执行快捷命令）…
cmd-pal-empty = 没有匹配的元素、视图或命令
cmd-pal-kind-action = 操作
cmd-pal-kind-view = 视图
cmd-pal-kind-cli = 快捷命令
cmd-pal-act-toggle-theme = 切换深色 / 浅色主题
cmd-pal-act-toggle-focus = 切换画布选中聚焦模式
cmd-pal-act-toggle-ports = 显示 / 隐藏端口标签
cmd-pal-act-toggle-explorer = 显示 / 隐藏模型浏览器
cmd-pal-act-toggle-inspector = 显示 / 隐藏检查器面板
cmd-pal-act-open-verification = 打开验证仪表板
cmd-pal-act-open-traceability = 打开可追溯性矩阵
cmd-pal-act-open-ai = 打开 AI 助手
cmd-pal-act-open-settings = 打开设置

hud-zoom-in-tip = 放大
hud-zoom-out-tip = 缩小
hud-zoom-reset-tip = 重置缩放至 100%
hud-fit-tip = 缩放图表以适应视口
hud-focus = 聚焦
hud-focus-tip = 聚焦模式: 选中元素时淡化无关连线
hud-ports = 端口
hud-ports-tip = 显示 / 隐藏端口名称（低于 45% 缩放自动隐藏）
hud-help-tip = 画布导航与键盘快捷键
hud-help-title = 画布快捷键
hud-help-pan = 拖动画布 / 中键拖动: 平移画布
hud-help-zoom = 鼠标滚轮: 以指针为中心缩放
hud-help-move = 拖动节点: 移动模块
hud-help-multiselect = Ctrl/Shift+点击 或 框选背景: 多选
hud-help-wire = Shift+拖动端口 -> 端口: 创建连接
hud-help-palette = Ctrl+K: 打开命令与符号面板
hud-banner-wiring = 正在从 { $node }.{ $port } 连线 ({ $kind }): 点击目标端口 (Esc 取消)
hud-banner-rel = 正在建立 { $rel } 关系: 点击目标节点 (Esc 取消)
hud-banner-tool = 工具: { $tool } (点击画布或容器放置, Esc 取消)
hud-banner-selected = 已选中 { $count } 个节点 (拖动移动, Esc 取消选中)
alm-sync = ALM同步
alm-sync-tip = 与 Codebeamer、OSLC 或 ReqIF 同步需求和约束
alm-tab-connection = 连接与跟踪器
alm-tab-preview = 差异预览与冲突
alm-provider = 提供程序：
alm-base-url = 服务器 / 目录 URL：
alm-project-id = 项目 ID：
alm-auth-mode = 认证方式：
alm-username = 用户名：
alm-password = 密码：
alm-token = Bearer 令牌：
alm-remember-creds = 在本地记住凭据
alm-test-connection = 测试连接并加载跟踪器
alm-trackers-heading = 跟踪器映射
alm-add-tracker = + 添加跟踪器
alm-direction = 同步方向：
alm-preview-diff = 预览差异
alm-apply-sync = 应用所选
alm-reqif-import = 导入 ReqIF...
alm-reqif-export = 导出 ReqIF...
cmd-pal-act-open-alm = 打开 ALM / Codebeamer 同步
recent-workspaces = 最近的工作区
recent-workspaces-empty = （无最近工作区）
clear-recent-workspaces = 清除最近记录
alm-discover-fields = 获取字段
alm-oauth-sign-in = 通过 SSO 登录
alm-auth-url = 授权 URL：
alm-token-url = 令牌 URL：
alm-client-id = 客户端 ID：
alm-scopes = 权限范围：
about-heading = 关于 Syssur
about-version = 版本：
about-commit = 提交：
about-build-date = 构建日期：
about-runtime = 运行时：
about-copy-info = 复制版本信息
about-copied = 版本信息已复制到剪贴板
