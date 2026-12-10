# DY_luckybag 全 Rust 重构交接单

交接日期为 2026-12-10，接手方为 agy。项目位于 `ShuaiLeiLu/DY_luckybag`，从 `main` 的最新提交继续。重构源码基线为 `6be763be47c7f71560e6a5d038d61ee9fe59607e`。旧工作台源码可从 `84c92d7` 单独检出，用作界面和行为对照。 [main 分支](https://github.com/ShuaiLeiLu/DY_luckybag/tree/main) · [重构源码基线](https://github.com/ShuaiLeiLu/DY_luckybag/commit/6be763be47c7f71560e6a5d038d61ee9fe59607e)

## 目标与执行约束

- 桌面宿主、API、本机任务和应用自有前端逻辑以 Rust 源码构建。沿用原 HTML、CSS、图片、字体、音效及系统 WebView。保持现有 UI、交互、业务功能与旧数据兼容。以迁移前工作台已支持的能力及历史证据为准。 [全 Rust PRD 与 T01–T09](rust-native-desktop.md) · [产品 PRD](PRD.md) · [功能目录](original-feature-catalog.md)
- 先完成全部源码迁移和清理，再集中编译、运行测试和打包。迁移中可以补回归用例、梳理测试数据、静态核对调用链和资源清单。现有 `rust-mygo-refactor-*` 文档只用于查历史对照。
- 所有提交推送到 `main`。每次推送的最新提交包含 `[skip ci]`，跳过由推送触发的 GitHub Actions。源码收尾后按 B5 做候选验证。生产发布、推送标签、部署和创建 Release 另行授权。 [生产发布触发条件](../.github/workflows/production.yml) · [GitHub Actions 跳过规则](https://docs.github.com/en/actions/how-tos/manage-workflow-runs/skip-workflow-runs)

## 交接时的状态

| 范围 | `6be763b` 已接入源码 | 仍需交付 |
| --- | --- | --- |
| 后端与宿主 | Rust API、原生桌面入口、运行时拆包、系统 WebView。旧 Go/MyGo 主路径已移除。 | 用最终提交验证四平台的宿主、IPC、离线及运行时准备。 |
| 工作台前端 | 登录、导航、设置、工作台、模板、计划、报表、背包和采集管理已有 Rust/WASM 入口。生产页面清单中还有 `ui-bindings.js`、`core-bridge.js`，另有宿主提供的 WASM 加载脚本。 | 按实际入口查完两份脚本，迁走仍由 JS 持有的应用状态、筛选、校验和决策，逐项解释剩余的 WebView 绑定。 |
| 包体 | 独立 Rust crate `zhisuan-web-assets` 压缩文本资源，WASM 单独压缩，MP3 原样嵌入。已有归档内容验证和体积报告入口。 | 用最终提交生成包，从实际成品校验资源、WASM 和 MIME，并测量四平台下载大小、解包体积和冷启动。 |
| 验收 | 较早的 Windows 和 Linux 候选曾通过部分安装、前端、宿主和 API 验证。 | 交接提交尚未统一编译、运行测试或重新打包。最终全量功能、全页 UI、旧版升级回退、macOS 双架构真机和最新体积数据均待补齐。 |

历史包体只供对照。全 Rust PRD 记录的较早 Windows x64 和 Linux x64 轻量包分别为 3,161,401 B 和 3,361,674 B，对应原历史包为 244,042,452 B 和 226,124,063 B。资源与 WASM 压缩后的节省量以最终同口径实测为准。`build/` 下早期产物可能只存在于原机器。 [历史实测与复现](rust-native-desktop.md)

## A. 先完成源码迁移

- [ ] **梳理生产入口（T08）。** 从 `frontend/web/index.html`、`frontend/web-assets.txt` 和宿主提供的 `ui-module.js` 查到实际加载路径。对照 `frontend/rust-ui/src/`，逐项标出逻辑的拥有者、调用入口和回归用例。在 `core-bridge.js` 优先核对登录与忙碌状态、模板及工作台的共享状态、`collectionCookieList` 和 `availableCollectionCookies` 的 JSON 兼容和筛选规则。区分应用状态、传入 WASM 的原始对象和只服务 DOM 的临时句柄。 [页面入口](../frontend/web/index.html) · [资源清单](../frontend/web-assets.txt) · [公共桥](../frontend/web/core-bridge.js)
- [ ] **收尾登录、设置和公共控件（T05）。** 复核认证恢复、账号切换、导航、通知、确认框和多选控件。将仍在 JS 决定的行为移入 Rust，保留登录后挂载顺序、Enter、Escape、焦点与错误反馈。用合成账号覆盖旧存储损坏、读写失败、迟到成功和 `401`。
- [ ] **收尾工作台和模板（T06）。** 优先追踪账号目录、已加载分组、模板缓存和编辑态的状态所有权。保留窗口与分组顺序、账号隔离、原 storage 键、严格类型匹配、带前导零的 ID、未保存草稿、冲突重试和回执顺序。移除窗口集合已在 `workspace.rs` 管理，`withString` 已在退出时恢复外层值。对这两项补做顺序、UTF-16 和嵌套调用回归。 [工作台 Rust 状态](../frontend/rust-ui/src/account_grid/workspace.rs) · [WebView 绑定](../frontend/web/ui-bindings.js)
- [ ] **收尾报表、定时、采集界面和背包（T04、T07）。** 优先检查 `historyQuery`、`editingTaskSchedule`、`scheduleBrowserGroups`、`taskSchedulePlans`、`backpackInventories`、`backpackQueriedAccounts` 的更新入口。Rust 管理剩余查询、筛选、分页、缓存、选择、批次与回执判断。用本地夹具核对旧字段、空结果、重复 ID、部分失败、取消、并发和切换账号后的回执。 [WebView 绑定](../frontend/web/ui-bindings.js) · [逐页任务与待验收项](rust-native-desktop.md#当前源码变更与待验收项)
- [ ] **清理替代代码（T08）。** 从页面入口、资源清单与 Cargo 构建路径移除已被替代或无调用的旧实现。WebView 绑定承担浏览器 API、DOM 操作、原始值转换和异步传输，应用状态及决策由 Rust 管理。登记最终交付物中每个脚本的来源及调用方，确认生产路径已经脱离 Go/MyGo。保留对照夹具和实际使用的工具。

## B. 源码收尾后统一验证

| 顺序 | 工作 | 验收与记录 |
| --- | --- | --- |
| B1（T01） | 固定最终提交、对照版本、脱敏数据、时钟、视口、缩放、字体、系统与 WebView 版本。 | 每条用例有基线、输入、复现命令与预期。实际结果绑定最终受测 SHA。 |
| B2（T02–T07） | 安装 `wasm32-unknown-unknown` 目标后，跑 workspace 格式与 Clippy、Rust API/PostgreSQL 集成、桌面、前端 WASM 和桥接回归。再生成默认特性 Release。 | 覆盖正式入口、单实例、置顶恢复、IPC、右键、退出与任务状态刷新。失败要定位、修复并复跑。若 Chromium 夹具在并行下重现失败，同时记录串行与并行结果。 [验证脚本](../scripts/verify.ps1) · [前端回归入口](../frontend/rust-ui/tests/workbench.mjs) |
| B3（T01、T08） | 用 `check-ui-parity.cjs` 复用现有旧版/新版对照，补足实际 WebView 的完整页面和交互。 | 按功能目录逐项对照截图、控件文本、布局、键盘顺序、焦点和动作结果。覆盖空态、错误、加载、重复操作和重试。记录截图和差异修复。 [界面对照脚本](../scripts/check-ui-parity.cjs) |
| B4（T03、T09） | 在独立数据库与用户目录副本上执行旧版 → 新版 → 旧版。测运行时的冷缓存、断网重试、完整包离线与热缓存。 | 核对旧账号、已记住登录、模板、分组、计划、统计记录与浏览器资料。桌面至少核对应用标识、路径、启动和退出，Windows 再验静默安装、升级和卸载。登录时不下载浏览器运行时，按需准备时显示进度，复用缓存时新增下载为零。 [API 升级脚本](../scripts/check-api-upgrade.ps1) · [Windows 安装生命周期脚本](../scripts/test-windows-installer.ps1) |
| B5（T09） | 为 Windows x64、Linux x64、macOS arm64、macOS x64 各生成轻量和完整包。用实际解出的程序启动并校验资源、WASM、MIME 和架构。 | 记录同平台历史对照、压缩与解包字节、首次及重复下载字节、可执行文件/运行时体积、冷启动和 SHA-256。轻量包小于同平台历史包。两包业务功能一致。macOS 双架构各有实际启动和升级回退证据。 [候选工作流](../.github/workflows/native-desktop.yml) · [打包脚本](../scripts/package-native.sh) · [成品校验](../scripts/check-packaged-ui.mjs) · [测量工具](../scripts/measure-candidate/Cargo.toml) |

优先用隔离环境和脱敏夹具跑验收。Windows WebView2 用 `check-windows-candidate.ps1`，Linux 使用 PRD 的 WebKitGTK/Xvfb 用例。缺少原生环境时，源码收尾后可从 `main` 手动运行 `native-desktop.yml` 的四平台候选构建，获取 Actions Artifacts。运行前核对选择的提交和工作流步骤。涉及账号与数据的用例继续使用隔离环境。 [Windows 候选验证](../scripts/check-windows-candidate.ps1) · [原生运行复现](rust-native-desktop.md#复现)

## 交回条件

- 交回 `main` 上的最终提交、T01–T09 逐项签收表、四平台候选包及校验和、测试日志、UI 对照、升级回退记录和包体报告。
- 每项验收注明提交、平台、命令、结果和证据位置。缺设备、旧数据样本或环境时，记录具体阻塞和已完成的独立项。只有实际通过的项可签收。
- 交付止于候选包和验收报告，生产发布另行授权。
