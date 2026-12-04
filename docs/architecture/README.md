# 架构治理索引

本目录是智算本地工作台的架构权威说明。代码和自动化检查优先于本文；文档与检查不一致时，先修正检查或文档，再继续重构。

| 文件 | 用途 |
| --- | --- |
| `ARCHITECTURE.md` | 系统上下文、模块职责、依赖方向、技术栈和复杂度热点 |
| `STATE.md` | 状态与数据的所有权、持久化位置和生命周期 |
| `TASKS.md` | 重复实现清单、规范偏离清单、待确认决策和优化任务池 |
| `PROGRESS.md` | 每批治理的提交、验证和基线快照 |
| `decisions/` | 架构决策记录（ADR-0001 至 ADR-0008） |

## 自动化检查

桌面模块的架构、DTO 契约、配置和前端契约测试随 `go test ./...` 运行，当前机器可执行约束：

- 固定目录布局：`frontend/web/`、`frontend/embed.go`、`backend/desktop/`、`backend/rust-api/`、`mygo.json`、`docker-compose.yml`；禁止回流旧根目录 `public/`、`server/`。
- `mygo.json` 的 `main` 指向 `./backend/desktop`，Compose 使用 `backend/rust-api/Dockerfile`。
- 桌面模块与 API 模块禁止互相导入。
- **双向前端桥接契约（覆盖全部 `frontend/web/*.js`）**：
  - 任意前端脚本调用的 `invoke(action)` 必须存在于 `backend/desktop/routes.go` 的 `workspaceRoutes`，且每条 `workspaceRoutes` 记录必须至少被一个前端脚本调用（零死路由）。
  - 禁止在 `core-bridge.js` 之外直接调用 `Workspace.Request`（强制单一 `invoke()` 入口）。
  - 禁止动态 `Workspace.${...}` RPC 拼接；所有 `window.mygo.call('Workspace.*')` 必须对应真实桌面 `Workspace` 方法，且全部桌面导出 `Workspace` 方法必须被前端调用（双向零死 RPC）。
  - `workspaceRoutes` 映射的 API 路径必须存在于 `backend/rust-api/src/lib.rs` 的 `dispatch`；其余 API 路径必须为真实桌面直调并显式登记在 `desktopOnly` allowlist 中（共 23 条，零废弃/夹具路由）。
- **API HTTP 契约**由 Rust 的 `tests/http_contract.rs` 验证请求方法、来源、鉴权和正文上限。
- **跨进程 DTO 契约**由 `backend/desktop/dto_contract_test.go` 使用隔离 Rust 服务验证。
- **前端 DOM 静态契约（`TestFrontendDOMContract`）**：全部 `frontend/web/*.js` 中的静态 `get('id')` 必须存在于 `index.html` 或对应前端组件文件中。
- **脚本加载顺序与纯模块边界（`TestFrontendScriptOrder` / `TestFrontendConfigBoundary`）**：校验全部 17 个 JS 文件的加载顺序与 1:1 文件覆盖；`workspace-template-config.js` 必须保持 DOM-free。
- **12 层样式顺序与设计令牌单一真相（`TestFrontendStyleOrder`，见 ADR-0008）**：锁定全部 12 个 CSS 文件的精确加载顺序与 1:1 覆盖；禁止在 `workspace-tokens.css` 之外定义 `:root` 或编写原始 `#hex` 颜色字面量。
- **设计规则（`TestFrontendDesignRules`，见 ADR-0008 与 `docs/design/DESIGN.md`）**：统一使用 `workspace-tokens.css` 令牌（阴影走 `--shadow-*`，渐变/颜色走语义令牌，字重限 400/500/600，字号走 `--fs-*`，禁止表情符号图标）。
- **嵌入资源与文件预算**：`frontend/web/` 全部 31 个文件必须被 `frontend/embed.go` 嵌入；Go 与前端单文件上限 800 行（`TestFrontendFileBudget` / `TestGoFileLineBudget`）。
- **服务配置与认证兼容**由 `configuration_test.go` 和 Rust PostgreSQL 集成测试验证。

运行统一验证：

```powershell
.\scripts\verify.ps1
.\scripts\verify.ps1 -BuildApi
```

前端 Chromium 加载冒烟测试（需要 Windows Playwright 运行时）：

```powershell
$env:ZHISUAN_TEST_PLAYWRIGHT_ROOT = "$env:LOCALAPPDATA\ZhisuanLocal\PlaywrightRuntime\1.61.1"
go test ./backend/desktop -run TestFrontendLoadsWithoutErrors
```
