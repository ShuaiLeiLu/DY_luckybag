# 架构治理进度

| 批次 | 日期 | 提交 | 内容 | 验证 |
| --- | --- | --- | --- | --- |
| B0–B33 | 2026-11-28 | `aac6fa5..1d6d84a` | 首轮架构治理基线：模块拆分、`apiRoutes`/`workspaceRoutes`、设计令牌、配置/路由/文件预算测试与工作区收口 | `scripts/verify.ps1` |
| B34 | 2026-12-02 | `bcd2188` | 全目录前端桥接契约守卫（`TestWorkspaceRouteContract` 双向、`TestWorkspaceBindingContract` 禁直调 `Workspace.Request` 与动态拼接、11 脚本顺序、`TestFrontendDOMContract`）；修复 `unwrap()` 缺失 `.code` 与 `loadUnbindRule` 拼写崩溃；清理 `routes.go`/`workspace.go` 死分支并抽取 `resetSessionRuntimeLocked` | `scripts/verify.ps1` |
| B35 | 2026-12-02 | `307e717` | `backend/api/router.go` 消除硬编码路径特例，完全由 `apiRoutes` 策略表驱动并修正未注册路由 404 顺序；`helpers.go` 统一 `beijingZone`（取代 `legacyZone`）与权威数值解析；修复 `bagJSONTruthy` 对 `float64(0)` 的漏判 | `scripts/verify.ps1` |
| B36 | 2026-12-02 | `388e752` | 统一日报数值 SQL 正则（修复小数钻石统计静默丢失）；合并日报统计到单次 `enriched` 查询消除第三次全表扫描；删除死函数 `enrichHistoryWindowMeta` 与冗余 `userID` 参数；新增 `daily_account_stats_test.go` | `scripts/verify.ps1` |
| B37 | 2026-12-02 | `3343f59` | 消除 `templateMatchCriteria` 的 `json.Number` 字符串化回环解析，直接构建并由统一 `criteria.valid()` 校验；统一福袋/红包默认剩余时间常量并复用 `roomActivityID` | `scripts/verify.ps1` |
| B38 | 2026-12-02 | `963f770` | 独立 `dto_contract_test.go`，支持嵌套结构体展平并将跨进程 DTO 契约从 3 组扩展至 12 组；修复 `scheduledBrowserTask.TemplateID` 字段遮蔽；命名化 `syncBrowserCatalogGroup`/`Window` 并补齐 `liveLotteryPrize` JSON 标签 | `scripts/verify.ps1` |
| B39 | 2026-12-02 | `e5fb05e` | 消除 `diagnostics` 双份写覆盖（`workspace-settings.js` 唯一持有 `loadDiagnosticsSettings`/`patchDiagnosticsSettings`）；修复登出背包状态泄漏（`resetBackpackView`）；移除隐藏按钮 IPC 技巧；归还背包/计划/统计状态所有权与纯模块边界；去重 CK/时间/认证校验并清理死 JS | `scripts/verify.ps1` |
| B40 | 2026-12-02 | `d325efc` | 删除 `workspace.css` 约 550 行死样式与 8 处重复覆写；24 处硬编码色值全量令牌化；`TestFrontendStyleOrder` 锁定 7 层样式顺序与零原始 hex 约束；收紧 18 个前端文件预算；新增 `ADR-0006` 替代 `ADR-0005` | `scripts/verify.ps1` |
| B41 | 2026-12-02 | `55e2715` | 合并 `OpenAccountPage`/`OpenAccountRoom`；提取 `decodeVerifiedCollectionFeed`、`decodeCollectionDetailActivities` 与 `recordCollectionProgress` 消除 4 处重复；删除死文件 `backpack_room_probe.go`、死采集入口与未调用导出 RPC，收缩内部方法可见性 | `scripts/verify.ps1` |
| B42 | 2026-12-02 | `9a4f4f0` | 将 273 行 `updateLiveLotteryTask` 拆分为 `parseLiveLotteryUpdate`、`applyLiveLotteryControlUpdate`、`applyLiveLotteryAttemptUpdate`、`dispatchLiveLotteryUpdateAlerts` 四阶段并新增 `live_lottery_http_test.go` | `scripts/verify.ps1` |
| B43 | 2026-12-02 | `a978349` | 将 581 行 `executeLiveLotteryTask` 拆分为内聚 `liveTaskRunner`（`live_lottery_runner.go`）与 160 行主状态循环（`live_lottery_task.go`） | `scripts/verify.ps1` |
| B44 | 2026-12-02 | `88e5660` | 刷新 `ARCHITECTURE.md`、`STATE.md`、`TASKS.md`、`PROGRESS.md`、`README.md` 基线与待确认决策清单 | `scripts/verify.ps1` |
| B45 | 2026-12-02 | `53edc92` | 删除桌面 5 个废弃文件（`legacy_history.go`、`legacy_schedules.go`、`legacy_templates.go`、`report.go`、`templates.go`）、手动分房/旧 Chromium 采集/旧运行时探测死代码，移除 `goleveldb`/`snappy` 依赖，并升级 `TestWorkspaceBindingContract` 为双向守卫（31/31 导出 RPC 全量匹配） | `scripts/verify.ps1` |
| B46 | 2026-12-02 | `d08d6af` | 删除 API 5 个废弃文件（`sqlite_import.go`、`legacy_task_schedules.go`、`template_archive.go`、`scheduler.go`、`winning_statistics.go`）及 18 条无业务调用路由，精简 `router.go` 去除 `apiBodyRaw`/`unlimitedBody`，顺手修复 `matchTaskRoom` 原地修改调用方切片隐患，移除 `modernc.org/sqlite` 及 10 个传递依赖 | `scripts/verify.ps1` |
| B47 | 2026-12-02 | `d31e9ce` | 删除本地测试福袋模拟器 4 个文件（`bag_task.go`、`bag_task_http.go`、`bag_kind.go`、`bag_template_sync.go`）、3 条测试任务路由、定时任务 `localTest` 分支与剩余死函数（`resolveBagSpendGuard`、`saveBrowserActivities` 等）；全库 Go/JS 零未引用生产函数 | `scripts/verify.ps1` |
| B48 | 2026-12-02 | 本次提交 | 更新全部架构治理文档至最终去废基线并执行最终全量验证 | `scripts/verify.ps1` |

## 当前基线（2026-12-02）

- 隔离工作区：`C:\workspace\dy\.worktrees\arch-governance`（分支 `arch/governance-2026-12`，起点基线 `0b8b571`，主目录 `C:\workspace\dy\qihang-replica` 未改动）
- 桌面模块：70 个 Go 文件，18,994 行，131 个 Go 测试函数，31/31 导出 `Workspace` RPC、27/27 `workspaceRoutes` 双向 100% 匹配
- API 模块：60 个 Go 文件，11,339 行，37 个 Go 测试函数，50 条 `apiRoutes`（27 条前端代理 + 23 条桌面直调，零废弃/夹具路由）
- 前端：`frontend/web/` 19 个文件（`index.html` + 11 个 JS 共 5,089 行 + 7 层 CSS 共 2,298 行）+ `frontend/embed.go`
- 自动化测试总数：168 个 Go 测试函数 + 11 个 JS 语法检查，全部通过
