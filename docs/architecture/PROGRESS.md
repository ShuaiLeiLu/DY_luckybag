# 架构治理进度

| 批次 | 日期 | 提交 | 内容 | 验证 |
| --- | --- | --- | --- | --- |
| B0 | 2026-11-28 | 本次提交 | 建立架构地图、状态所有权、任务池、ADR 和自动化边界测试 | `go test ./...`、`go vet ./...` |
| B1 | 2026-11-28 | 本次提交 | 将桌面 action → API 路径表独立为 `backend/desktop/routes.go` | `go test ./...`、`go vet ./...` |
| B2 | 2026-11-28 | 本次提交 | 拆分 API 单体：`main.go`、`schema.go`、`router.go`、`json_store.go`、`task_templates.go`、`http.go`、`helpers.go` | 桌面/API 的 `go test ./...`、`go vet ./...`、`docker compose build api` |
| B3 | 2026-11-28 | 本次提交 | API 路由改为 `apiRoutes` 表，显式记录 handler、public 和 body 策略；新增路由表约束测试 | 桌面/API 的 `go test ./...`、`go vet ./...`、`docker compose build api` |

## 当前基线

- 仓库：`qihang-replica`
- 分支：`codex/architecture-governance`
- 基线提交：`b8e4f8e`
- 桌面模块：46 个 Go 文件，约 10,385 行
- API 模块：40 个 Go 文件，约 10,809 行
- 前端：4 个文件，约 6,835 行文本
- 测试：57 个 Go 测试函数

## 下一批

- B4：拆分 `backend/desktop/lottery_collection_job.go` 和 `live_lottery_task.go`。
- B5：拆分 `backend/api/live_lottery_tasks.go` 和 `bag_task.go`。
- B6：前端提取 action 清单、常量和纯函数，保持零构建依赖。

