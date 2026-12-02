# 系统架构地图

基线日期：2026-11-28。当前仓库约 2.33 万行 Go、3430 行前端脚本和 81 个 Go 测试。

## 0. 工作区布局

```text
C:\workspace\dy\
├─ qihang-replica\        # 唯一 Git 仓库，只有 main 分支和当前工作区
│  ├─ frontend\web\       # 前端静态资源
│  ├─ backend\desktop\    # 桌面宿主与执行层
│  ├─ backend\api\        # 独立 Go API
│  └─ build\              # 生成产物，不属于源码
├─ reverse-engineering\   # 全部逆向样本、解包、脚本和输出
└─ README.md
```

顶层不再保留 `app/`、`src/`、`resources/`、`qihang-legacy-reference/` 或 `qihang206.exe` 兼容链接。复刻工程只引用 `reverse-engineering/` 下的真实路径，Docker 构建上下文不包含该目录。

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
2. `backend/api` 不得导入 `zhisuan.local/desktop/...`；`backend/desktop` 不得导入 `zhisuan.local/server`。
3. 前端不得直接调用 API 的 HTTP 路径；所有调用必须经过 `invoke(action, payload)`。
4. 桌面端不保存可恢复的业务真相。模板、计划、历史、采集房间和直播任务以 PostgreSQL 为准。
5. 桌面端只保存执行期状态和本机文件状态，例如 Playwright 资料目录、窗口置顶和当前页面。
6. API 不感知 WebView2、Playwright 页面或桌面窗口句柄。
7. API 端口和默认数据库 DSN 在桌面、Compose、Dockerfile 和本地构建脚本中必须一致，由 `configuration_test.go` 检查。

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
backend/api/router.go  apiRoutes 路由表
        │
        ▼
handler → PostgreSQL
```

`workspaceRoutes` 是 action 到 API 路径的桌面端权威表；`apiRoutes` 是 API 路径、鉴权策略和请求体策略的权威表。两边的对应关系由 `architecture_test.go` 双向检查：前端可达路径必须存在，桌面内部路径必须在显式 allowlist 中声明。路由表自身的 public/raw-body 约束由 `backend/api/router_test.go` 检查。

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
| 桌面 Go | Go | `go 1.27.3`，根模块 `zhisuan.local/desktop` |
| 浏览器自动化 | Playwright Go | `v0.6100.0`，Chromium 运行时 1.61.1 |
| API | Go | `go 1.23`，模块 `zhisuan.local/server` |
| 数据库 | PostgreSQL | 16-alpine，Docker Compose |
| 数据访问 | pgx v5 | `backend/api` |
| 旧库导入 | modernc sqlite | `backend/api` |
| 前端 | 原生 HTML/CSS/JavaScript | `frontend/web/` |
| 发布 | MyGo + Docker + PowerShell | `scripts/`、`build/` |

## 7. 复杂度热点

| 文件 | 行数 | 问题 | 处理方向 |
| --- | ---: | --- | --- |
| `backend/desktop/lottery_collection_job.go` | 425 | 采集生命周期与状态；房间集合、发现和扫描队列已独立 | 保持为采集状态机 |
| `backend/desktop/lottery_collection_scan.go` | 336 | 扫描循环、工作页绑定、房间批量采集 | 保持为采集执行管线 |
| `backend/desktop/live_lottery_task.go` | 637 | 执行循环；启动/停止/状态已独立 | 观察执行阶段边界 |
| `backend/api/live_lottery_tasks.go` | 626 | 任务模型与更新事务；HTTP 适配已独立 | 后续拆分更新事务 |
| `backend/api/bag_task.go` | 591 | 状态机与推进；HTTP 适配和筛选/预算规则已独立 | 观察轮次推进边界 |
| `backend/api/task_schedules.go` | 416 | 调度运行时；HTTP 解析与校验已独立 | 观察计划启动和收尾边界 |
| `frontend/web/workspace.css` | 2291 | 视图样式集中；设计令牌已独立 | 按视图拆分样式 |
| `frontend/web/workspace.js` | 2132 | 核心 UI 状态和事件；模板配置、直播采集、诊断/通知/本地数据、账号浏览器分组、历史/统计和定时计划视图已独立 | 继续按视图拆分 DOM 逻辑 |
| `frontend/web/workspace-collection.js` | 164 | 直播采集的轮询、状态、来源选择和看板徽标；IIFE 封装 | 保持为 workspace.js 之后的自治模块 |
| `frontend/web/workspace-settings.js` | 256 | 诊断设置、通知设置和本地键值数据；IIFE 封装，只暴露重置和按需加载 | 保持为 workspace.js 之后的自治模块 |
| `frontend/web/workspace-browser-groups.js` | 111 | 账号分组和浏览器窗口的视图与事件 | 保持为 workspace.js 之后的视图模块 |
| `frontend/web/workspace-reports.js` | 352 | 历史、统计和日报视图 | 保持为 workspace.js 之后的视图模块 |
| `frontend/web/workspace-schedules.js` | 242 | 定时计划编辑、列表和面板预览 | 保持为 workspace.js 之后的视图模块 |

## 8. 当前规范偏离

- 桌面与 API 各自定义任务、房间、模板和进度结构；关键边界 DTO 已有契约测试，其余仍待覆盖。
- 前端没有模块系统，全部逻辑共享一个全局作用域。
- 若干大文件超过 800 行，修改一个业务概念需要跨多个区块定位。
- 前端脚本和样式已设置行数预算；`workspace.js` 和 `workspace.css` 是临时例外，拆分后必须下调。

## 9. 非目标

- 不为了目录整齐而搬迁没有职责变化的代码。
- 不引入新的框架、ORM、状态库或前端构建链，除非有明确的复杂度收益。
- 不把跨进程 DTO 强行合并成一个共享 Go 包；跨进程边界需要稳定契约，而不是共享可变实现。

