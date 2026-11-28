# ADR-0002：无构建链的前端模块化

- 状态：已接受
- 日期：2026-11-28

## 背景

桌面界面由 `frontend/web/index.html`、`workspace.css` 和 `workspace.js` 直接嵌入 WebView2。当前没有打包器、转译器或 ES module 构建流程，CSP 只允许加载本地脚本。`workspace.js` 仍承载大量 DOM 绑定、视图状态和事件处理。

直接引入前端构建链会增加发布、离线包、调试和供应链复杂度；直接按视图拆成多个共享全局变量的脚本，又可能把隐式耦合扩散到更多文件。

## 决策

1. 继续使用经典脚本和显式 `<script defer>` 顺序，不引入打包器或 ES module 构建链。
2. 优先提取自包含的纯模块。当前 `workspace-template-config.js` 只包含模板默认值、选择表和纯函数，不访问 DOM。
3. 脚本顺序由 `architecture_test.go` 检查：纯配置模块必须先于 `workspace.js`。
4. 纯配置模块由 `architecture_test.go` 检查不得出现 `document`、`window` 或 `get(`。
5. DOM 绑定的视图逻辑只有在能定义稳定输入输出并建立行为验证时才提取。`workspace-collection.js`、`workspace-settings.js`、`workspace-browser-groups.js`、`workspace-reports.js` 和 `workspace-schedules.js` 在加载冒烟测试通过后成为视图模块，加载顺序为 `workspace.js` 之后。
6. 当一个视图拥有独立的可变状态和事件集合时，优先用 IIFE 封装，只向 `workspace.js` 暴露最小接口。`workspace-settings.js` 只暴露 `resetSettingsView` 和 `ensureDiagnosticsLoaded`。
7. 不为了减少行数而把共享全局状态的函数搬到新文件；这类搬迁不构成模块边界。

## 后果

- 当前前端仍有一个较大的 `workspace.js`，但模板配置和纯规则已经可以独立修改和验证。
- 新增纯前端模块必须同时更新 `index.html`、`frontend/embed.go` 和脚本顺序检查。
- 如果未来引入构建链，应单独提交 ADR，说明发布、离线包和 CSP 的迁移方案，不能与业务改动混在一起。
