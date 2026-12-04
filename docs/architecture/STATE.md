# 状态所有权地图

## 1. 权威状态

| 状态 | 权威来源 | 持久化 | 读取方 | 写入方 |
| --- | --- | --- | --- | --- |
| 本地用户、密码、会话、设备解绑 | `backend/rust-api` + PostgreSQL `users` / `local_sessions` | PostgreSQL | 桌面登录、API 鉴权 | API |
| 模板、模板别名 | `task_templates` / `task_template_aliases` | PostgreSQL | 前端模板页、桌面任务启动 | API |
| 全局诊断与窗口排列配置 | `diagnostics` | PostgreSQL | 前端 `component-settings.js`（唯一前端持有者）、桌面任务/排列 | API（前端统一经 `component-settings.js` 的 `loadDiagnosticsSettings` / `patchDiagnosticsSettings` 读写） |
| JSON 键值存储（如 BitBrowser API 配置） | `json_store` | PostgreSQL | 桌面/前端 | API |
| 历史、日报、中奖与送礼统计 | `local_history` | PostgreSQL | 前端统计页、飞书日报 | API |
| 定时计划、运行记录 | `local_task_schedules` / `local_task_schedule_runs` | PostgreSQL | 前端定时侧栏、桌面调度 | API |
| 浏览器分组、窗口、模板绑定、钱包余额 | `browser_groups` / `browser_windows` | PostgreSQL | 前端工作台/背包/CK、桌面执行 | API（由 BitBrowser 目录同步或本地更新） |
| 采集房间和指标 | `collected_bag_rooms` | PostgreSQL | 桌面匹配、API 分房 | API |
| 直播任务、尝试、通知 | `live_lottery_tasks` / `live_lottery_attempts` / `local_schedule_feishu_notices` | PostgreSQL | 桌面执行、前端状态 | API |
| 当前登录 token、用户 ID | 桌面 `Workspace` | 内存 | 桌面 API 代理 | 桌面登录/登出流程（`resetSessionRuntimeLocked` 统一重置） |
| Playwright/BitBrowser 页面与资料 | 桌面 `workspaceBrowsers` + `bitbrowser_api.go` | 内存 + `%LOCALAPPDATA%\ZhisuanLocal\PlaywrightProfiles` | 桌面任务执行 | 桌面 |
| 采集运行状态 | 桌面 `Workspace.collection` | 内存 | 桌面状态查询、前端采集条 | 桌面（`recordCollectionProgress` 统一累加） |
| 直播运行状态 | 桌面 `Workspace.liveLottery` | 内存 | 桌面状态查询、前端任务板 | 桌面 |
| 窗口置顶 | `window-topmost` 文件 | 本机文件 | 桌面启动 | 桌面设置 |
| 采集 CK 列表 | 浏览器 `localStorage['cookieList']` | WebView2 localStorage | 前端 `collectionCookieList()` / `availableCollectionCookies()`（单一读取来源） | `component-ck-manager.js`（并同步给桌面定时采集） |
| 背包视图状态（库存、勾选、送礼进度） | `component-backpack.js` | 内存 | 背包视图 | `component-backpack.js`（登出时由 `resetBackpackView()` 彻底清空） |
| 定时计划视图状态（编辑态、轮询、分组） | `component-schedules.js` | 内存 | 定时任务侧栏与弹窗 | `component-schedules.js`（登出时由 `resetTaskSchedulesView()` 清空） |
| 统计查询状态（`historyQuery`/`historyResult`） | `component-reports.js` | 内存 | 统计页 | `component-reports.js`（登出时由 `resetHistory()` 清空） |
| 模板编辑与工作台核心状态 | `component-templates.js`、`component-task-board.js` | 内存 + 账号级模板缓存 | 模板与任务工作台 | 对应组件模块（由 `ZApp.runResets()` 统一重置） |

## 2. 生命周期

- API 启动：连接 PostgreSQL、执行迁移（`schemaSQL` 指纹锁定，保留存量表结构兼容）、恢复直播定时任务与飞书日报调度。
- 桌面启动：创建 MyGo 窗口、加载嵌入前端、恢复窗口置顶、初始化 Playwright/BitBrowser 管理器。
- 登录：桌面代理 API 登录，保存 token 和用户 ID（不向页面暴露 token），通过 `resetSessionRuntimeLocked` 清理旧会话运行态。
- 登出 / 改密 / 设备解绑 / 401：桌面通过 `resetSessionRuntimeLocked(true)` 清理采集、定时派发、直播任务与排列缓存；前端 `showAuth()` 同步调用 `resetCollectionView()`、`resetBackpackView()`、`resetTaskSchedulesView()`、`resetSettingsView()`、`resetHistory()`、`resetTemplate()`，杜绝跨账号状态泄漏。
- 任务执行：桌面 `liveTaskRunner` 负责账号浏览器启动、在线/禁言观察、分房、参与、开奖结算与异常处置，每阶段向 API 持久化状态。

## 3. 禁止的状态复制

- 前端各模块不得各自缓存同一后端配置的完整对象再整包回写（已消除 `workspace-window-arrangement.js` 与 `workspace-settings.js` 对 `diagnostics` 的双份写覆盖风险）。
- 纯配置模块（`workspace-template-config.js`）不得持有可变 DOM 引用（`templateRedChoices` 已迁回 `workspace.js`）。
- 桌面不得把 API 的模板、计划或历史复制成长期本地数据库。
- API 不得保存 Playwright 页面、窗口句柄或浏览器进程状态。
