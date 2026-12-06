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
