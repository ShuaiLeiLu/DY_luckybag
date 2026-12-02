# 系统架构地图

基线日期：2026-12-02。当前仓库约 3.03 万行 Go（桌面 70 文件 18,994 行、API 60 文件 11,339 行）、5,089 行前端脚本、2,298 行分层样式表和 168 个 Go 测试函数。全部 50 条 API 路由、27 条前端代理路由和 31 个桌面导出 RPC 均与真实业务 1:1 双向对齐，零废弃/夹具/迁移代码残留。

## 0. 工作区布局

```text
C:\workspace\dy\
├─ qihang-replica\        # 复刻软件主仓库
│  ├─ frontend\web\       # 前端静态资源（index.html + 11 JS + 7 CSS）
│  ├─ backend\desktop\    # 桌面宿主、任务执行、Playwright/BitBrowser、纯 HTTP 采集
│  ├─ backend\api\        # 独立 Go API 与 PostgreSQL 业务规则
│  ├─ docs\               # PRD、功能目录、架构文档与 ADR
│  ├─ scripts\            # 构建、验证、离线包与工作区检查脚本
│  └─ build\              # 生成产物，不属于源码
├─ reverse-engineering\   # 全部逆向样本、解包、脚本和输出
└─ README.md
```

复刻工程不导入 `reverse-engineering/`，Docker 构建上下文也不包含它。

## 1. 系统上下文

```text
┌──────────────────────────── Windows 桌面 ────────────────────────────┐
│ MyGo / WebView2                                                       │
│   frontend/web  ──invoke(action) / Workspace.*──►  backend/desktop   │
│                                                     │    │    │       │
│                             HTTP 127.0.0.1:8788 ◄───┘    │    │       │
│                                     ▼                    │    │       │
│                              backend/api                 │    │       │
│                                     │                    │    │       │
│                                     ▼                    ▼    ▼       │
│                                PostgreSQL         BitBrowser /        │
│                                 + 飞书            Playwright /        │
│                                                   抖音纯 HTTP 采集    │
└───────────────────────────────────────────────────────────────────────┘
```

外部依赖只有抖音直播页面/接口、本机 BitBrowser API、飞书 Webhook 和本机 Docker/PostgreSQL。桌面端不直接访问原厂远程账户、业务或更新服务。

## 2. 模块职责

| 模块 | 唯一职责 | 拥有 | 允许依赖 | 禁止 |
| --- | --- | --- | --- | --- |
| `frontend/web/` | 桌面界面、表单、列表和视图状态 | 页面 DOM、草稿、选中项、视图状态、设计令牌 | `invoke(action)`、`Workspace.*` 绑定 | 直接访问 HTTP API、数据库、Playwright 或绕过 `invoke` 调 `Workspace.Request` |
| `frontend/embed.go` | 把前端静态资源嵌入桌面二进制 | 静态资源清单 | `embed` | 业务逻辑 |
| `backend/desktop/` | MyGo 窗口、任务执行（`liveTaskRunner`）、Playwright/BitBrowser 浏览器控制、纯 HTTP/浏览器采集、桌面会话 | 登录 token、Playwright/BitBrowser 会话、采集/直播运行态、窗口置顶文件 | `frontend`、本机 API、Playwright、BitBrowser API、文件系统 | 直接访问 PostgreSQL、原厂远程服务 |
| `backend/api/` | 本地 HTTP API、持久化、匹配规则、调度、日报与通知 | PostgreSQL schema、模板、计划、历史、采集房间、直播任务状态机 | PostgreSQL、飞书 Webhook | 导入桌面模块、操作 Playwright/BitBrowser |
| `docs/` | 产品、证据和架构说明 | 架构地图与 ADR | 无 | 运行时代码 |
| `scripts/` | 构建、验证、离线包和启动工具 | 发布与校验流程 | 根目录配置、Docker | 业务状态 |

## 3. 依赖规则

1. 依赖方向固定为：`frontend → desktop → api → PostgreSQL`，以及 `desktop → BitBrowser / Playwright / 抖音接口`。
2. `backend/api` 不得导入 `zhisuan.local/desktop/...`；`backend/desktop` 不得导入 `zhisuan.local/server`。
3. 前端不得直接调用 API 的 HTTP 路径；所有 HTTP API 代理必须经由 `workspace.js` 的 `invoke(action, payload)`；桌面原生能力经由静态字面量 `window.mygo.call('Workspace.*')`。
4. 桌面端不保存可恢复的业务真相。模板、计划、历史、采集房间、浏览器目录和直播任务以 PostgreSQL 为准。
5. 桌面端只保存执行期状态和本机文件状态（例如 Playwright 资料目录、BitBrowser 元数据缓存、窗口置顶）。
6. API 不感知 WebView2、Playwright 页面、BitBrowser 或桌面窗口句柄。
7. API 端口和默认数据库 DSN 在桌面、Compose、Dockerfile 和本地构建脚本中必须一致，由 `configuration_test.go` 锁定。

## 4. 调用契约链

```text
frontend/web/*.js
  invoke("saveTemplate", payload)          // 全前端唯一 API 代理入口
        │
        ▼
backend/desktop/routes.go      workspaceRoutes（双向校验，零死路由）
backend/desktop/workspace.go   Workspace.Request
        │  "/api/lottery/taskTemplateSave"
        ▼
backend/api/router.go          apiRoutes（50 条，策略表唯一真相：handler/public/body，全量 1 MiB 限流）
        │
        ▼
handler → PostgreSQL
```

桌面与 API 间的 12 组核心边界 DTO 由 `backend/desktop/dto_contract_test.go` 跨包 AST 递归展开并校对字段契约。

## 5. 技术栈

| 层 | 技术 | 版本/位置 |
| --- | --- | --- |
| 桌面壳 | MyGo + WebView2 | `github.com/egoist/mygo v0.10.0` |
| 桌面 Go | Go | `go 1.27.3`，根模块 `zhisuan.local/desktop` |
| 浏览器自动化 | Playwright Go + BitBrowser Local API | `v0.6100.0`，Chromium 运行时 1.61.1 |
| API | Go | `go 1.23`，模块 `zhisuan.local/server` |
| 数据库 | PostgreSQL | 16-alpine，Docker Compose |
| 数据访问 | pgx v5 | `backend/api`（仅保留 `pgx/v5` 与 `x/crypto` 两个直接依赖） |
| 前端 | 原生 HTML / 7 层 CSS / 11 模块 JS（无构建链） | `frontend/web/` |
| 发布与验证 | MyGo + Docker + PowerShell | `scripts/`、`build/` |

## 6. 复杂度热点（已治理与持续观察）

| 文件 | 行数 | 当前状态 | 说明 |
| --- | ---: | --- | --- |
| `backend/desktop/live_lottery_task.go` + `live_lottery_runner.go` | 317 + 456 | 已拆分 | 原 581 行 `executeLiveLotteryTask` 已拆分为 `liveTaskRunner` 阶段方法与主状态循环 |
| `backend/api/live_lottery_http.go` | 424 | 已拆分 | 原 273 行 `updateLiveLotteryTask` 已拆分为 `parse` / `control` / `attempt` / `alerts` 四阶段 |
| `backend/desktop/live_red_bag_browser.go` | 719 | 观察 | 单文件在 800 行预算内；`runBrowserRedBag` 涉及多段 iframe/ElementHandle 身份绑定（见 ADR-0004） |
| `backend/desktop/live_lottery_browser.go` | 653 | 观察 | 单文件在 800 行预算内；`runBrowserLottery` 与平台回执监听强相关，保持稳定 |
| `backend/api/live_lottery_tasks.go` / `live_lottery_batch.go` | 717 / 717 | 观察 | 均在 800 行预算内；事务状态机高度内聚 |
| `frontend/web/workspace.js` | 2008 | 预算 2050 | 承载登录、模板编辑与任务主编排；视图私有状态已归还各自模块 |
| `frontend/web/workspace.css` | 1454 | 预算 1600 | 已删除约 550 行死样式与重复覆写；设计令牌与 7 层级联均已自动校验 |

## 7. 非目标

- 不为了目录整齐而搬迁没有职责变化的代码。
- 不引入新的前端框架、打包构建链、ORM 或状态库。
- 不把跨进程 DTO 强行合并成共享 Go module（见 ADR-0003）。
