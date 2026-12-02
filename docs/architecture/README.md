# 架构治理索引

本目录是智算本地工作台的架构权威说明。代码和自动化检查优先于本文；文档与检查不一致时，先修正检查或文档，再继续重构。

| 文件 | 用途 |
| --- | --- |
| `ARCHITECTURE.md` | 系统上下文、模块职责、依赖方向、技术栈和复杂度热点 |
| `STATE.md` | 状态与数据的所有权、持久化位置和生命周期 |
| `TASKS.md` | 重复实现清单、规范偏离清单和优化任务池 |
| `PROGRESS.md` | 每批治理的提交、验证和后续动作 |
| `decisions/` | 架构决策记录（ADR） |

## 自动化检查

桌面模块的架构、配置和前端契约测试随 `go test ./...` 运行，当前约束：

- 前端、桌面后端和 API 后端的固定目录存在，旧的根目录 `public/`、`server/` 不再出现。
- `mygo.json` 的 `main` 指向 `./backend/desktop`，Compose 的 API 构建上下文指向 `./backend/api`。
- 桌面端和 API 端不互相导入对方的 Go 模块。
- 前端 `invoke(action)` 使用的 action 必须存在于桌面 `workspaceRoutes`。
- 桌面 `workspaceRoutes` 的 API 路径必须能在 `backend/api` 的 `apiRoutes` 表中找到。
- 未被前端 `workspaceRoutes` 暴露的 API 路由必须在 `architecture_test.go` 的桌面内部 allowlist 中声明。
- 前端 `window.mygo.call('Workspace.*')` 调用的每个方法都必须存在于桌面 `Workspace` 类型。
- API 路由表必须为每个路径提供 handler；只有注册和登录公开；只有两个导入接口使用原始请求体。
- 桌面与 API 的 `activityTimingRange`、`liveAccountObservationResult` 和响应 envelope 必须保持 JSON 字段契约。
- `workspace-template-config.js` 必须先于 `workspace.js` 加载，且保持 DOM-free；`workspace-collection.js`、`workspace-settings.js`、`workspace-browser-groups.js`、`workspace-reports.js` 和 `workspace-schedules.js` 必须在 `workspace.js` 之后加载。
- `workspace-tokens.css` 必须先于 `workspace.css` 加载；设计令牌只能在该文件维护。
- `frontend/web/` 中的每个静态文件都必须被 `frontend/embed.go` 嵌入。
- 单个 Go 源文件不超过 800 行，防止新的单体文件继续增长。
- 前端脚本和样式有行数预算；新增文件默认不超过 800 行，`workspace.js` 和 `workspace.css` 是仅有的临时例外。
- API 端口、Compose 映射、Dockerfile EXPOSE 和默认数据库 DSN 必须一致。
- 旧 SHA-256 密码兼容路径和 bcrypt 登录路径必须同时可验证。
- 在本机整理后的工作区中，`verify.ps1` 还会检查单一 `main` 分支、单一 worktree 和顶层无兼容链接。

运行：

```powershell
go test ./...
Set-Location backend\api
go test ./...
```

前端加载冒烟测试需要 Windows 上的 Playwright 运行时：

```powershell
$env:ZHISUAN_TEST_PLAYWRIGHT_ROOT = "$env:LOCALAPPDATA\ZhisuanLocal\PlaywrightRuntime\1.61.1"
go test ./backend/desktop -run TestFrontendLoadsWithoutErrors
```

