# ADR-0008：macOS 暖色桌面风格与全量组件化前端体系

- 状态：已接受（替代 ADR-0006、ADR-0007）
- 日期：2026-12-04

## 背景

ADR-0007 引入的网页画廊风格（顶部横向导航、湖蓝+薄荷扁平无阴影通栏）与桌面工作台的使用心智不符；同时原前端将 1268 行 HTML 与 2011 行脚本集中在 `index.html` 与 `workspace.js` 中，缺乏可复用的 UI 原语与视图组件边界。

用户要求按 **macOS 桌面设计风格** 重新设计界面，抛弃现有 `docs/design/DESIGN.md`，采用**偏暖色调**主题，并完成**整套前端体系的组件化重构**。

## 决策

1. **全面替代视觉规范**：重写 `docs/design/DESIGN.md` 为 macOS 暖色桌面设计规范（Source List 左侧边栏、磨砂窗口工具栏、同心圆角、分组表单卡片、Segmented Control、macOS Switch、Centered Sheet 弹窗、暖柿琥珀强调色 `#c2520f` 与暖雪花石膏/砂石表面体系）。
2. **无构建链的组件化架构**：保持 WebView2 CSP 与桌面内嵌零构建链约束，将 `frontend/web/` 重构为清晰的四层组件结构：
   - **令牌层**：`workspace-tokens.css`（唯一 `:root` 颜色/阴影/渐变/字号/圆角定义）
   - **UI 原语层（原方案）**：`ui-primitives.css` + `core-ui.js`（`ZUI` 通用组件库）。全 Rust 重构后，公共控件由 Rust 页面启动入口挂载，DOM 操作通过 `ui-bindings.js` 实现。
   - **核心运行时**：`core-bridge.js`（唯一 `invoke` 代理、统一状态重置注册中心 `ZApp`、公共格式化）
   - **业务组件与外壳层**：`component-shell.js`、`component-auth.js`、`component-task-board.js`、`component-collection.js`、`component-ck-manager.js`、`component-schedules.js`、`component-window-arrangement.js`、`component-templates.js`、`component-reports.js`、`component-backpack.js`、`component-settings.js`、`workspace.js`（精简入口编排），以及各组件对应样式表。
3. **保持后端与测试契约**：保留全部 27 条 `invoke(action)`、32 个 `Workspace.*` 原生调用、DOM 语义 ID 与 `localStorage` 键名兼容。
4. **更新自动化守卫**：更新 `backend/desktop/architecture_test.go` 的样式顺序、脚本顺序、文件预算、DOM 契约（支持组件内创建 ID）与 macOS 设计令牌规则校验。

## 后果

- `index.html` 只保留文档头、CSP、矢量图标库与语义挂载点，彻底消除上千行静态模板堆积。
- 新增 UI 控件优先复用 `ZUI` 组件库与 `.mac-*` 原语样式，确保全应用视觉与交互一致。
- 所有视觉变更通过 `workspace-tokens.css` 统一调控，禁止在下游样式表中出现裸色值、裸阴影或裸渐变。
