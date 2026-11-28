# 架构治理进度

| 批次 | 日期 | 提交 | 内容 | 验证 |
| --- | --- | --- | --- | --- |
| B0 | 2026-11-28 | 本次提交 | 建立架构地图、状态所有权、任务池、ADR 和自动化边界测试 | `go test ./...`、`go vet ./...` |
| B1 | 2026-11-28 | 本次提交 | 将桌面 action → API 路径表独立为 `backend/desktop/routes.go` | `go test ./...`、`go vet ./...` |
| B2 | 2026-11-28 | 本次提交 | 拆分 API 单体：`main.go`、`schema.go`、`router.go`、`json_store.go`、`task_templates.go`、`http.go`、`helpers.go` | 桌面/API 的 `go test ./...`、`go vet ./...`、`docker compose build api` |
| B3 | 2026-11-28 | 本次提交 | API 路由改为 `apiRoutes` 表，显式记录 handler、public 和 body 策略；新增路由表约束测试 | 桌面/API 的 `go test ./...`、`go vet ./...`、`docker compose build api` |
| B4 | 2026-11-28 | 本次提交 | 拆分四个大文件：采集发现、直播命令、直播 HTTP、福袋 HTTP；Go 单文件预算降至 800 行 | 桌面/API 的 `go test ./...`、`go vet ./...`、`docker compose build api` |
| B5 | 2026-11-28 | 本次提交 | 为跨进程边界 DTO 和响应 envelope 增加 JSON 字段契约测试 | 桌面 `go test ./...`、`go vet ./...` |
| B6 | 2026-11-28 | 本次提交 | 前端提取模板默认值与纯函数到 `workspace-template-config.js`；增加脚本顺序和 DOM-free 边界检查 | 桌面 `go test ./...`、`go vet ./...`、jsdom 加载与纯函数断言 |
| B7 | 2026-11-28 | 本次提交 | API 路由双向契约：桌面内部路由进入显式 allowlist，未声明的新路由会使测试失败 | 桌面 `go test ./...`、`go vet ./...` |
| B8 | 2026-11-28 | 本次提交 | 静态检查清理未使用代码；记录 Playwright 弃用 API 迁移项 | `staticcheck -checks U1000`、桌面 `go test ./...` |
| B9 | 2026-11-28 | 本次提交 | 福袋任务筛选、预算和中奖停止规则独立为 `bag_task_rules.go`，并补充规则测试 | API `go test ./...`、`go vet ./...` |
| B10 | 2026-11-28 | 本次提交 | 记录无构建链前端模块化决策，明确纯模块优先和视图拆分边界 | 文档审查、桌面 `go test ./...` |
| B11 | 2026-11-28 | 本次提交 | 记录跨进程边界类型决策：保留显式 DTO，以契约测试防止字段漂移 | 文档审查、桌面 `go test ./...` |
| B12 | 2026-11-28 | 本次提交 | 增加 `scripts/verify.ps1`，统一运行前端语法、桌面/API 测试和静态检查 | `.\scripts\verify.ps1 -BuildApi` |
| B13 | 2026-11-28 | 本次提交 | 增加前端 Chromium 加载冒烟测试，验证脚本顺序、纯函数和页面错误 | 桌面 `go test ./...`（无运行时自动跳过） |
| B14 | 2026-11-28 | 本次提交 | 拆分定时计划的 HTTP 解析/校验与调度运行时，并补充时间解析测试 | API `go test ./...`、`go vet ./...` |
| B15 | 2026-11-28 | 本次提交 | 提取设计令牌到 `workspace-tokens.css`，增加样式加载顺序和令牌边界检查 | 桌面 `go test ./...`、`go vet ./...` |
| B16 | 2026-11-28 | 本次提交 | 增加前端 `Workspace.*` 调用与桌面方法绑定契约测试 | 桌面 `go test ./...`、`go vet ./...` |
| B17 | 2026-11-28 | 本次提交 | 将迁移 SQL 提为具名常量并增加 SHA-256 指纹测试 | API `go test ./...`、`go vet ./...` |
| B18 | 2026-11-28 | 本次提交 | 将历史/统计/日报视图拆到 `workspace-reports.js`，冒烟测试覆盖视图函数 | Chromium 冒烟测试、桌面/API `go test ./...` |
| B19 | 2026-11-28 | 本次提交 | 将定时计划视图拆到 `workspace-schedules.js`，冒烟测试覆盖计划列表和刷新 | Chromium 冒烟测试、桌面/API `go test ./...` |
| B20 | 2026-11-28 | 本次提交 | 将账号分组和浏览器窗口视图拆到 `workspace-browser-groups.js`，冒烟测试覆盖分组渲染与编辑 | Chromium 冒烟测试、桌面/API `go test ./...` |
| B21 | 2026-11-28 | 本次提交 | 工作区收敛为 `qihang-replica/` 与 `reverse-engineering/`；删除顶层兼容链接、`legacy/` 残留和 277 个历史构建包；新增 `prune-builds.ps1` | 目录审计、构建产物保留检查 |
| B22 | 2026-11-28 | 本次提交 | 将诊断、通知和本地键值视图封装到 `workspace-settings.js`，只暴露重置与按需加载入口 | Chromium 冒烟测试、桌面/API `go test ./...` |
| B23 | 2026-11-28 | 本次提交 | 将直播采集的轮询、状态、来源选择和看板徽标封装到 `workspace-collection.js` | Chromium 冒烟测试、桌面/API `go test ./...` |
| B24 | 2026-11-28 | 本次提交 | 增加服务配置契约测试，锁定 API 端口、Compose 映射、Dockerfile EXPOSE 和默认数据库 DSN | 桌面 `go test ./...` |
| B25 | 2026-11-28 | 本次提交 | 冒烟测试增加设置、采集和账号分组的 DOM 状态断言 | Chromium 冒烟测试 |
| B26 | 2026-11-28 | 本次提交 | 将采集扫描循环、工作页绑定和房间批量采集拆到 `lottery_collection_scan.go` | 桌面/API `go test ./...`、`go vet ./...` |
| B27 | 2026-11-28 | 本次提交 | 增加前端文件行数预算，新增脚本和样式默认不超过 800 行，现有大文件冻结当前规模 | 桌面 `go test ./...` |
| B28 | 2026-11-28 | 本次提交 | 记录 Playwright `ElementHandle` 保留决策，明确迁移前必须建立面板替换行为基线 | 文档审查、桌面 `go test ./...` |
| B29 | 2026-11-28 | 本次提交 | 增加工作区布局检查，锁定单一 main 分支、单一 worktree 和逆向资料独立归档 | `check-workspace-layout.ps1`、`verify.ps1` |
| B30 | 2026-11-28 | 本次提交 | 记录样式保持单文件与令牌分离的决策，明确拆分条件和 2350 行预算 | 文档审查、桌面 `go test ./...` |
| B31 | 2026-11-28 | 本次提交 | 为旧 SHA-256 密码兼容路径和 bcrypt 登录路径增加测试，保护已有账号升级 | API `go test ./...` |
| B32 | 2026-11-28 | 本次提交 | 修正架构索引中的测试范围，明确桌面和 API 两个 Go module 都要运行测试 | 文档审查 |
| B33 | 2026-11-28 | 本次提交 | 刷新当前基线和剩余待确认项，记录不再作为待办的三项决策 | 文件统计、`git log`、工作区检查 |

## 当前基线

- 仓库：`qihang-replica`
- 分支：`main`（只有本地 `main`，只有一个 worktree）
- 治理起点：`aac6fa5`（当前提交见 `git log`）
- 桌面模块：54 个 Go 文件，约 11,862 行
- API 模块：55 个 Go 文件，约 11,764 行
- 前端：`frontend/web/` 10 个文件 + `embed.go`；`workspace.js` 约 2,132 行，直播采集视图 164 行，诊断/通知/本地数据视图 256 行，账号浏览器分组视图 111 行，报告视图 352 行，计划视图 242 行，模板配置 214 行，设计令牌 47 行
- 测试：84 个 Go 测试函数

## 剩余待确认

- ARCH-012：是否把前端 action 字符串提取成常量表；当前 `workspaceRoutes` 和契约测试已经覆盖，提取会削弱静态解析，暂不实施。
- ARCH-014：模板/任务 JSON 的显式 schema 需要产品确认兼容边界，暂不实施。
- ARCH-015：`workspace.js` 剩余部分是模板、任务和账号的核心编排；继续拆分需要稳定接口，暂不为了行数拆成浅模块。
- 样式拆分、Playwright `ElementHandle` 迁移和旧密码兼容均已记录为明确决策，不再作为待办。

