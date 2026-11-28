# 系统架构地图

基线日期：2026-11-28。当前仓库约 2.1 万行 Go、6800 行前端资源和 57 个 Go 测试。

## 1. 系统上下文

```text
┌──────────────────────────── Windows 桌面 ────────────────────────────┐
│ MyGo / WebView2                                                       │
│   frontend/web  ──invoke(action, payload)──►  backend/desktop        │
│                                                   │                   │
│                                                   │ HTTP 127.0.0.1    │
│                                                   ▼                   │
│                                            backend/api              │
│                                                   │                   │
│                                                   ▼                   │
│                                            PostgreSQL               │
│                                                                       │
│ backend/desktop ──Playwright──► Chromium ──► 抖音直播页面              │
└───────────────────────────────────────────────────────────────────────┘
```

外部依赖只有抖音直播页面、飞书 Webhook 和本机 Docker/PostgreSQL。桌面端不直接访问原厂账户、业务或更新服务。

## 2. 模块职责

| 模块 | 唯一职责 | 拥有 | 允许依赖 | 禁止 |
| --- | --- | --- | --- | --- |
| `frontend/web/` | 桌面界面、表单、列表和视图状态 | 页面 DOM、草稿、选中项、前端缓存 | `invoke` 绑定 | 直接访问 API、数据库或 Playwright |
| `frontend/embed.go` | 把前端静态资源嵌入桌面二进制 | 静态资源清单 | `embed` | 业务逻辑 |
| `backend/desktop/` | MyGo 窗口、任务执行、浏览器自动化、桌面会话 | 登录 token、Playwright 页面、采集/直播运行状态 | `frontend`、本机 API、Playwright、文件系统 | 直接访问 PostgreSQL、原厂远程服务 |
| `backend/api/` | 本地 HTTP API、持久化、调度、业务规则 | PostgreSQL schema、模板、计划、历史、采集房间、直播任务 | PostgreSQL、飞书 Webhook | 导入桌面模块、操作 Playwright |
| `docs/` | 产品、证据和架构说明 | 设计决策 | 无 | 运行时代码 |
| `scripts/` | 构建、离线包和启动工具 | 发布流程 | 根目录配置、Docker | 业务状态 |

## 3. 依赖规则

1. 依赖方向只能是：`frontend → desktop → api → PostgreSQL`，以及 `desktop → Playwright → 抖音页面`。
2. `backend/api` 不得导入 `qihang.local/desktop/...`；`backend/desktop` 不得导入 `qihang.local/server`。
3. 前端不得直接调用 API 的 HTTP 路径；所有调用必须经过 `invoke(action, payload)`。
4. 桌面端不保存可恢复的业务真相。模板、计划、历史、采集房间和直播任务以 PostgreSQL 为准。
5. 桌面端只保存执行期状态和本机文件状态，例如 Playwright 资料目录、窗口置顶和当前页面。
6. API 不感知 WebView2、Playwright 页面或桌面窗口句柄。

## 4. 调用契约链

```text
frontend/web/workspace.js
  invoke("saveTemplate", payload)
        │
        ▼
backend/desktop/routes.go      workspaceRoutes
backend/desktop/workspace.go   Workspace.Request
        │  workspaceRoutes["saveTemplate"] = "/api/lottery/taskTemplateSave"
        ▼
backend/api/main.go  server.api  switch path
        │
        ▼
handler → PostgreSQL
```

`workspaceRoutes` 是 action 到 API 路径的桌面端权威表；`server.api` 是 API 路径的权威分派点。两边的对应关系由 `architecture_test.go` 自动检查。

## 5. 状态所有权

详见 `STATE.md`。核心原则：

- 可恢复的业务状态只归 PostgreSQL。
- 执行期状态只归桌面 `Workspace` 和 Playwright 会话。
- 视图状态只归前端。
- 本机文件状态只归桌面端，且必须有明确的目录和生命周期。

## 6. 技术栈

| 层 | 技术 | 版本/位置 |
| --- | --- | --- |
| 桌面壳 | MyGo + WebView2 | `github.com/egoist/mygo v0.10.0` |
| 桌面 Go | Go | `go 1.27.3`，根模块 `qihang.local/desktop` |
| 浏览器自动化 | Playwright Go | `v0.6100.0`，Chromium 运行时 1.61.1 |
| API | Go | `go 1.23`，模块 `qihang.local/server` |
| 数据库 | PostgreSQL | 16-alpine，Docker Compose |
| 数据访问 | pgx v5 | `backend/api` |
| 旧库导入 | modernc sqlite | `backend/api` |
| 前端 | 原生 HTML/CSS/JavaScript | `frontend/web/` |
| 发布 | MyGo + Docker + PowerShell | `scripts/`、`build/` |

## 7. 复杂度热点

| 文件 | 行数 | 问题 | 处理方向 |
| --- | ---: | --- | --- |
| `backend/desktop/lottery_collection_job.go` | 1098 | 采集生命周期、队列、页面、解析混在一个文件 | 按生命周期/队列/解析拆分 |
| `backend/desktop/live_lottery_task.go` | 905 | 启动、停止、状态、执行混在一起 | 按命令/查询/执行拆分 |
| `backend/api/main.go` | 875 | 启动、迁移、路由、模板和通用存储混在一起 | 拆成 `main.go`、`schema.go`、`router.go`、领域处理器 |
| `backend/api/live_lottery_tasks.go` | 868 | 多个命令和查询共处一文件 | 按命令/查询拆分 |
| `backend/api/bag_task.go` | 860 | 任务状态机和处理器混合 | 提取状态机与 HTTP 适配 |
| `frontend/web/workspace.js` | 6835 行文本 | 单文件承载全部 UI 状态和视图 | 先提取纯工具/常量，再按视图拆分 |

## 8. 当前规范偏离

- API schema 迁移仍写在 `main.go`，没有独立的 schema 权威文件。
- API 路由是手写 `switch`，桌面路由是 `map`，两边靠人工同步。
- 桌面与 API 各自定义任务、房间、模板和进度结构，缺少边界契约测试。
- 前端没有模块系统，全部逻辑共享一个全局作用域。
- 若干大文件超过 800 行，修改一个业务概念需要跨多个区块定位。

## 9. 非目标

- 不为了目录整齐而搬迁没有职责变化的代码。
- 不引入新的框架、ORM、状态库或前端构建链，除非有明确的复杂度收益。
- 不把跨进程 DTO 强行合并成一个共享 Go 包；跨进程边界需要稳定契约，而不是共享可变实现。

