# 架构优化任务池

## 1. 优先级定义

- P0：契约漂移或跨层耦合，可能导致功能错误。
- P1：高复杂度热点，影响变更定位和并行开发。
- P2：可维护性和一致性改进，风险较低。
- P3：长期演进，需产品决策或较大迁移。

## 2. 任务池

| ID | 优先级 | 任务 | 证据 | 状态 |
| --- | --- | --- | --- | --- |
| ARCH-001 | P0 | 建立架构地图、状态所有权、ADR、进度和任务池 | 本目录 | 完成 |
| ARCH-002 | P0 | 增加 action → workspaceRoutes → API 路径双向契约测试，并显式声明桌面内部路由 | `architecture_test.go` | 完成 |
| ARCH-003 | P0 | 增加前端嵌入资源覆盖检查 | `architecture_test.go` | 完成 |
| ARCH-004 | P1 | 拆分 `backend/api/main.go`：启动、schema、router、模板、通用存储 | 已拆为 `main.go`、`schema.go`、`router.go`、`json_store.go`、`task_templates.go`、`http.go` | 完成 |
| ARCH-005 | P1 | 提取 API schema 为单一权威 SQL 文件/常量 | 已独立到 `schema.go` | 完成 |
| ARCH-006 | P1 | 将 API 路由分派改为可测试的路由表，保留鉴权和 body 规则 | `backend/api/router.go`、`router_test.go` | 完成 |
| ARCH-007 | P1 | 拆分 `backend/desktop/lottery_collection_job.go` | 425 行 + `lottery_collection_rooms.go`、`lottery_collection_discovery.go`、`lottery_collection_scan.go` | 完成 |
| ARCH-008 | P1 | 拆分 `backend/desktop/live_lottery_task.go` | 637 行 + `live_lottery_commands.go` | 完成 |
| ARCH-009 | P1 | 拆分 `backend/api/live_lottery_tasks.go` 和 `bag_task.go` | 626/591 行 + `live_lottery_http.go`、`bag_task_http.go`、`bag_task_rules.go` | 完成 |
| ARCH-010 | P2 | 统一 API 响应 envelope 和错误码辅助函数 | 已评估：保持进程内显式 envelope，见 ADR-0003；`write`/`serverError` 已是现有辅助 | 不合并 |
| ARCH-011 | P2 | 为重复的 `activityTimingRange`、`liveAccountObservationResult` 和响应 envelope 建立字段契约测试 | `architecture_test.go` 的 `TestBoundaryDTOContract` | 完成 |
| ARCH-012 | P2 | 前端 `workspace.js` 提取常量、纯函数和 API action 清单 | 模板默认值与纯函数已到 `workspace-template-config.js` | 部分完成 |
| ARCH-013 | P2 | 用静态检查清理未使用代码 | `staticcheck -checks U1000` 通过；移除未使用的 `assignedLottery` | 完成 |
| ARCH-014 | P3 | 为模板/任务 JSON 建立显式 schema 和边界校验 | 目前多处 map/struct 解析 | 待确认 |
| ARCH-015 | P2 | 按视图拆分 `workspace.js` 的 DOM 逻辑 | 直播采集、诊断/通知/本地数据、账号浏览器分组、历史/统计和定时计划视图已独立；核心仍 2132 行 | 部分完成 |
| ARCH-016 | P3 | 评估 Playwright `ElementHandle` 到 `Locator` 的迁移 | 已评估：面板身份和开奖归属依赖固定 DOM 节点，见 ADR-0004 | 不迁移 |
| ARCH-017 | P2 | 增加前端加载冒烟测试，捕获脚本顺序、顶层运行错误和视图 DOM 状态 | `backend/desktop/frontend_smoke_test.go` | 完成 |
| ARCH-018 | P2 | 拆分 `task_schedules.go` 的 HTTP 解析/校验与调度运行时 | 416/332 行 + `task_schedules_http.go` | 完成 |
| ARCH-019 | P2 | 提取设计令牌为单一权威样式文件 | `frontend/web/workspace-tokens.css` | 完成 |
| ARCH-020 | P2 | 增加前端 `Workspace.*` 调用与桌面方法绑定契约测试 | `architecture_test.go` 的 `TestWorkspaceBindingContract` | 完成 |
| ARCH-021 | P2 | 将迁移 SQL 提为具名常量并加指纹测试 | `schema.go` 的 `schemaSQL`、`schema_test.go` | 完成 |
| ARCH-022 | P2 | 锁定 API 端口和数据库 DSN 在桌面、Compose、Dockerfile、构建脚本中的一致性 | `configuration_test.go` 的 `TestServiceConfigurationContract` | 完成 |
| ARCH-023 | P2 | 给前端脚本和样式设置文件行数预算，新增文件默认 800 行 | `architecture_test.go` 的 `TestFrontendFileBudget` | 完成 |
| ARCH-024 | P2 | 将单一 main 分支、单一 worktree 和逆向资料独立目录变成可执行检查 | `scripts/check-workspace-layout.ps1` | 完成 |
| ARCH-025 | P3 | 评估 `workspace.css` 按视图拆分 | 已评估：全局级联、无构建链，拆分只增加加载顺序耦合；见 ADR-0005 | 不拆分 |
| ARCH-026 | P2 | 为旧 SHA-256 密码兼容路径和 bcrypt 登录路径增加测试 | `backend/api/auth_test.go` 的 `TestVerifyPasswordSupportsBcryptAndLegacySHA256` | 完成 |

## 3. 重复实现清单

| 语义 | 现有位置 | 权威实现 | 处理 |
| --- | --- | --- | --- |
| action → API 路径 | `workspaceRoutes`、`server.api` | 桌面表 + API 分派，契约测试 | 保持双端显式，自动校验 |
| API 响应 envelope | `apiResponse`（桌面）、`response`（API） | 各进程边界各自定义 | 不强行共享，统一字段语义 |
| 房间/活动时间范围 | 桌面 `activityTimingRange`、API `activityTimingRange` | API 持久化规则，桌面执行读取 | 评估提取契约包或保持显式 DTO |
| 账号观察结果 | 桌面/API `liveAccountObservationResult` | API 持久化 | 评估共享 JSON 契约 |
| 模板结构 | 前端表单、API JSONB、桌面代理 | API 持久化 + 前端编辑 | 禁止桌面再定义持久字段 |
| 任务状态字符串 | 前端、桌面、API | API 状态机 | 逐步提取常量并加测试 |

## 4. 规范偏离清单

- Go 源文件已全部拆分到 800 行以内，架构测试强制该预算。
- 前端视图逻辑仍集中在 `workspace.js`；模板配置和纯函数、直播采集、诊断/通知/本地数据、账号浏览器分组、历史/统计、定时计划已独立，视图拆分边界见 ADR-0002。
- 已具备跨模块导入、资源嵌入、action/path 双向契约、脚本顺序、DTO 字段和文件规模检查；仍缺前端运行时行为自动化测试。
- 迁移 SQL 已独立到 `schema.go`，但仍是单一大 SQL 常量；后续按领域拆分时需要保持执行顺序。
- API 路由表与桌面路由表分别维护路径字符串，已由 `architecture_test.go` 和 `router_test.go` 双重校验。
- API 端口和默认数据库 DSN 仍分别写在桌面、Compose、Dockerfile 和本地构建脚本中，已由 `configuration_test.go` 锁定一致性；修改时必须同步更新并运行该测试。
- 前端文件已设置行数预算；`workspace.js` 和 `workspace.css` 是仅有的两个临时例外，拆分后必须同步下调预算。
- `workspace.css` 仍有 2291 行；设计令牌已独立，已评估保持单文件并把预算冻结在 2350 行，见 ADR-0005。

## 5. 待确认

- 是否引入前端构建链或 ES modules；当前保持零构建依赖。
- 是否建立跨模块 `contracts` Go 包；需评估双模块依赖和版本管理成本。
- 是否把部分桌面执行状态持久化；当前设计以 API 为业务真相。

