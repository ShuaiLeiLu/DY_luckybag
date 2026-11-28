# ADR-0001：前后端与模块边界

状态：已接受
日期：2026-11-28

## 背景

代码原先集中在桌面 Go 包和 API Go 包中，前端资源、桌面执行、HTTP API、持久化和调度混在少数大文件里。需要在不改变现有功能和数据契约的前提下，建立清晰的模块边界，支持多个 Agent 并行修改。

## 决策

1. 前端只放在 `frontend/web/`，由 `frontend/embed.go` 嵌入桌面二进制。
2. 桌面 Go 只放在 `backend/desktop/`，负责 MyGo 窗口、任务执行、Playwright 和桌面会话。
3. API Go 只放在 `backend/api/`，负责 HTTP API、PostgreSQL、调度和外部通知。
4. 依赖方向固定为 `frontend → desktop → api → PostgreSQL`，以及 `desktop → Playwright → 抖音页面`。
5. 跨进程契约通过显式 action/path 和 JSON 边界传递，不共享可变 Go 状态。
6. 可恢复的业务状态以 PostgreSQL 为唯一权威；桌面只保存执行期和本机文件状态。
7. 架构约束用 `backend/desktop/architecture_test.go` 自动检查，随 `go test ./...` 运行。

## 后果

- 前端、桌面和 API 可以独立演进，但契约漂移会被测试拦截。
- API 和桌面各自保留边界 DTO；这是有意的进程隔离，不是重复实现。
- 大文件拆分可以在同一包内渐进进行，不改变对外行为。
- 任何跨层捷径（前端直连 API、桌面直连数据库、API 导入桌面）都会被检查拒绝。

