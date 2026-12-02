# 架构优化任务池

## 1. 优先级定义

- P0：契约漂移、正确性缺陷、数据丢失风险或跨层耦合。
- P1：高复杂度热点、重复实现、样式/模块边界治理。
- P2：可维护性、死代码清理和一致性改进。
- P3：需产品决策、兼容性确认或高风险大迁移。

## 2. 任务池（2026-12-02 治理收敛）

| ID | 优先级 | 任务 | 证据 | 状态 |
| --- | --- | --- | --- | --- |
| ARCH-001 ~ ARCH-026 | P0–P3 | 首轮架构治理基线（B0–B33） | 见 `PROGRESS.md` | 完成 |
| ARCH-027 | P0 | 全目录前端桥接契约守卫、消除动态 RPC 拼接、`workspace-ck.js` 经由 `invoke()`、修复解绑 409 错误处理崩溃与 `routes.go`/`workspace.go` 死分支 | `architecture_test.go`、`routes.go`、`workspace.go`、`workspace-settings.js`、`workspace-ck.js`、`workspace-collection.js` | 完成（B34） |
| ARCH-028 | P0 | `backend/api/router.go` 消除硬编码路径特例，完全由 `apiRoutes` 策略表驱动并修正未知路径 404 顺序 | `backend/api/router.go`、`router_test.go` | 完成（B35） |
| ARCH-029 | P1 | 统一 `beijingZone`（消除误放于 `sqlite_import.go` 的 `legacyZone`）与 `helpers.go` 权威数值解析，修复 `bagJSONTruthy` 漏判 `float64(0)` | `backend/api/helpers.go`、`helpers_test.go`、`bag_spend.go` | 完成（B35） |
| ARCH-030 | P0 | 统一日报数值 SQL 正则（修复小数钻石统计静默丢失）、消除 `local_daily_history` 第三次全表扫描、删除死函数 `enrichHistoryWindowMeta` | `backend/api/daily_account_stats.go`、`statistics.go`、`history.go`、`daily_account_stats_test.go` | 完成（B36） |
| ARCH-031 | P1 | 消除 `templateMatchCriteria` 经 `json.Number` 字符串化的回环解析，统一模板与采集匹配校验及默认剩余时间常量，复用 `roomActivityID` | `backend/api/room_assignment.go`、`collected_bag_match.go`、`bag_task_rules.go`、`collected_red_bag.go` | 完成（B37） |
| ARCH-032 | P0 | 跨进程边界 DTO 契约由 3 组扩展至 12 组（支持嵌入式结构体展平），修复 `scheduledBrowserTask.TemplateID` 遮蔽并命名化 `syncBrowserCatalog*` | `backend/desktop/dto_contract_test.go`、`bitbrowser_api.go`、`live_schedule_dispatch.go` | 完成（B38） |
| ARCH-033 | P0 | 消除 `diagnostics` 双份写覆盖风险（`workspace-settings.js` 唯一持有）、修复登出背包状态泄漏、移除隐藏按钮 IPC 技巧、归还视图状态所有权、去重 CK/时间/鉴权工具并清死代码 | `workspace-settings.js`、`workspace-window-arrangement.js`、`workspace-backpack.js`、`workspace-schedules.js`、`workspace-reports.js`、`workspace.js` | 完成（B39） |
| ARCH-034 | P1 | 清理 `workspace.css` 约 550 行死样式与 8 处重复覆写、全量令牌化 24 处硬编码色值、锁定 7 层样式顺序与零原始 hex 守卫、记录 ADR-0006 替代 ADR-0005 | `workspace-tokens.css`、`workspace.css`、`workspace-shell.css`、`workspace-schedules.css`、`architecture_test.go`、`ADR-0006` | 完成（B40） |
| ARCH-035 | P1 | 去重桌面采集 Feed/详情解码与 4 处进度累加、合并 `OpenAccountPage`/`OpenAccountRoom`、删除死文件 `backpack_room_probe.go` 与未调用导出 RPC | `live_room.go`、`lottery_collection_*.go`、`collection_http_worker.go`、`live_lottery_commands.go` | 完成（B41） |
| ARCH-036 | P1 | 拆分 273 行 `updateLiveLotteryTask` 为 `parse` / `control` / `attempt` / `alerts` 四阶段并补单元测试 | `backend/api/live_lottery_http.go`、`live_lottery_http_test.go` | 完成（B42） |
| ARCH-037 | P1 | 拆分 581 行 `executeLiveLotteryTask` 为内聚 `liveTaskRunner` 阶段方法与主状态机循环 | `backend/desktop/live_lottery_task.go`、`live_lottery_runner.go` | 完成（B43） |
| ARCH-038 | P3 | 评估移除遗留 API 夹具/迁移接口（14 条 `desktopOnly` 保留路由）与桌面旧版数据迁移文件（`legacy_history.go`、`legacy_schedules.go`、`legacy_templates.go`、`report.go`、`templates.go` 及 `goleveldb` 依赖） | 见下节「待确认」 | 待确认 |
| ARCH-039 | P3 | 评估拆分 `runBrowserLottery`（428 行）与 `runBrowserRedBag`（399 行）及移除仍被 `collection_cookie_test.go` 测试覆盖的旧版 Chromium Cookie 采集器 | 涉及强耦合 DOM/ElementHandle 时序与历史回归用例 | 待确认 |

## 3. 重复实现收敛记录

| 语义 | 原多套位置 | 权威实现 | 当前状态 |
| --- | --- | --- | --- |
| 前端调用后端 API | `invoke()` 与 `workspace-ck.js` 直调 `Workspace.Request` | `workspace.js` 的 `invoke(action, payload)` | 已归一 + 自动化禁止回流 |
| `diagnostics` 前端缓存 | `workspace-settings.js` 与 `workspace-window-arrangement.js` 各自缓存整包写回 | `workspace-settings.js`（`loadDiagnosticsSettings` / `patchDiagnosticsSettings`） | 已归一 |
| `cookieList` 读取 | `workspace.js`、`workspace-ck.js`、`workspace-collection.js` 三份拷贝 | `workspace.js` 的 `collectionCookieList()` / `availableCollectionCookies()` | 已归一 |
| 北京时间格式化（前端） | `workspace.js` 与 `workspace-reports.js` 两份 `Intl.DateTimeFormat` | `workspace.js` 的 `formatDateTimeBeijing()` | 已归一 |
| 北京时间时区（API） | `sqlite_import.go` 的 `legacyZone` 被 8 个核心文件借用 | `backend/api/helpers.go` 的 `beijingZone` | 已归一 |
| 数值 JSON 解析（API） | `helpers.go`、`collected_bag_rooms.go`、`live_online.go` 多套重复解析 | `backend/api/helpers.go`（`readID`/`readNonnegativeCount`/`readNonnegativeFloat`/`readNonnegativeInt`） | 已归一 |
| 日报数值 SQL 判定 | `daily_account_stats.go`（小数）与 `statistics.go`（仅整数） | `dailyNumericObserved()` + `dailyStatisticsSelectExprs()` | 已归一 |
| 模板匹配条件与默认剩余时间 | `room_assignment.go`、`collected_bag_match.go`、`bag_task_rules.go` | `defaultCollectedMatchCriteria`、`criteria.valid()`、`lotteryTemplateRemaining`/`redBagTemplateRemaining` | 已归一 |
| 采集 Feed/详情解码与进度累加 | `collection_http_worker.go` 与 Playwright 采集管线多份拷贝 | `decodeVerifiedCollectionFeed`、`decodeCollectionDetailActivities`、`recordCollectionProgress` | 已归一 |
| 设计色值与阴影 | 24 处分散硬编码 `#hex` | `frontend/web/workspace-tokens.css`（自动化零 hex 校验） | 已归一 |

## 4. 待确认（需产品或兼容性拍板）

1. **旧版迁移与 API 夹具保留策略（ARCH-038）**：`legacy_history.go`、`legacy_schedules.go`、`legacy_templates.go`、`report.go`、`templates.go`（含 `goleveldb` 依赖）及 `architecture_test.go` 中 14 条保留给后端夹具/历史回归的 API 路由在当前 2.0.10 界面已无前端入口。在确认外部回归脚本与存量用户不再需要后，可单批整套删除。
2. **`localStorage` 键名统一**：当前存在 `zhisuan-*`、`cookieList`、`home_group_panel_height`、`fuqi-backpack-query-groups` 四种历史键名；直接改名会影响存量用户本机已保存 CK/分组选择，需决定是否做一次性读写迁移后再统一前缀。
3. **浏览器自动化深层重构（ARCH-039）**：`runBrowserLottery`、`runBrowserRedBag` 与 `collection_cookie_test.go` 的旧版 Chromium 采集测试强依赖真实 Playwright DOM 时序，建议在具备隔离 Chromium 实跑验证条件时单批处理。
4. **模板/任务 JSON 显式 Schema（ARCH-014）**：需产品确认旧版 57 字段兼容边界后再定型严格 Schema。
