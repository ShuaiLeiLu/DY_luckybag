# ADR-0006：分层样式表与设计令牌单一真相

- 状态：已替代（替代 ADR-0005；已被 ADR-0008 替代）
- 日期：2026-12-02

## 背景

ADR-0005 曾要求保持 `workspace-tokens.css` 与 `workspace.css` 两个样式文件。随后 2.0.10 界面重构与独立视图（桌面壳层、账号工作台右键菜单、我的背包、窗口排列、定时任务）引入了 5 个按视图拆分的样式表，共 7 个 CSS 文件；但 `architecture_test.go` 仅校验前两个文件，导致 8 个选择器在 `workspace.css` 与视图样式表之间重复覆盖，并遗留约 550 行已移除页面的死样式及 24 处硬编码色值。

## 决策

1. 正式采用 7 层显式级联顺序，并由 `backend/desktop/architecture_test.go` 的 `TestFrontendStyleOrder` 锁定精确加载顺序与 1:1 文件覆盖：
   1. `workspace-tokens.css`（唯一 `:root` 设计令牌来源）
   2. `workspace.css`（全局基础控件、认证、模板编辑器、统计页与响应式规则）
   3. `workspace-shell.css`（启动页、浮层、弹窗、设置抽屉覆写、底部状态栏与账号汇总条）
   4. `workspace-account-workspace.css`（工作台右键菜单）
   5. `workspace-backpack.css`（我的背包视图）
   6. `workspace-window-arrangement.css`（窗口排列弹出面板）
   7. `workspace-schedules.css`（定时任务侧栏与弹窗）
2. 禁止在 `workspace-tokens.css` 之外定义 `:root` 或编写原始 `#hex` 颜色字面量，由 `TestFrontendStyleOrder` 自动拦截。
3. 每个组件的主样式规则只归属一个样式表，不在 `workspace.css` 中保留已被视图样式表接管的重复基础定义。
4. 为全部 18 个前端 JS/CSS 文件设置显式行数预算（`TestFrontendFileBudget`），其中 `workspace.css` 收紧至 1600 行。

## 后果

- 新增颜色、阴影或状态色必须先在 `workspace-tokens.css` 注册语义令牌，防止离题色值回流。
- 新增或删除 CSS 文件必须同步更新 `index.html`、`TestFrontendStyleOrder` 与 `TestFrontendFileBudget`。
- 视图样式可以按模块独立并行修改，不再因单个 2000+ 行文件频繁冲突。
