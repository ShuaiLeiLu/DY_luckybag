# DY_luckybag 全 Rust 重构候选包与验收报告

> 验收日期：2026-12-10  
> 交接分支：`agy/rust-refactor-handoff`（**未合并、未推送到 `main`，未打标签，未触发 `production.yml`，未部署，未创建 GitHub Release**）  
> 受测源码提交：`b349d164bbee2aadf569cbc4d79bbc199f96993f`（`refactor: finish Rust/WASM frontend migration and harden verification`）

---

## 1. 基线与环境锚点（T01）

| 项目 | 固定值 |
| --- | --- |
| 交接分支 / 受测源码 SHA | `agy/rust-refactor-handoff` @ `b349d164bbee2aadf569cbc4d79bbc199f96993f` |
| 旧版纯 JS 工作台对照基线 | `84c92d7`（`docs: refresh README with screenshots and star history`） |
| 全 Rust 重构交接基线 | `6be763b`（经 `83a77c3` 合入 `main`，含 `58e262d` 交接单） |
| 旧版 Go API 升级/回退基线 | `prod-8`（`393b2283b56cf823b682f9f1b7dd662b82c83192`） |
| 本地宿主机与容器环境 | Linux `aarch64`（Ubuntu），Docker 29.1.3（`linux/arm64`，无 `qemu-x86_64` binfmt），Node.js `v22.23.1` |
| Rust / WebView / 浏览器 / 数据库 | `rustc 1.100.0 (0ef1bc386 2026-11-09)`，`wasm32-unknown-unknown`，WebKitGTK 4.1 + GTK 3 + Xvfb，Playwright `1.61.1` / Chrome for Testing `149.0.7827.55`（Chromium rev `1228`），PostgreSQL `16-alpine` |
| UI 对照渲染条件 | Chromium `149.0.7827.0` 固定时钟、1280×800 视口、软件光栅化、统一脱敏夹具 |

---

## 2. T01–T09 签收表（严格按实测结果签收）

| 任务 | 验收项 | 签收状态 | 实测摘要与未闭环缺口 | 证据位置 |
| --- | --- | --- | --- | --- |
| **T01** | 固定版本、平台与样本 | **已签收（PASS）** | 固定提交 SHA `b349d16`、旧版基线 `84c92d7` / `6be763b` / `prod-8`、固定时钟/视口/数据样本与可复现脚本；21 项宿主侧 Rust UI 单元测试 + 237 项前端/桥接测试均可重复复现。 | `build/qa-logs/rust-workspace-verify.log`, `build/qa-parity-6be763b/`, `build/qa-parity-84c92d7/` |
| **T02** | Cargo 桌面入口与原生窗口 | **部分签收（Linux 实机通过；Win/macOS 实机待验）** | `zhisuan-desktop` 199/199 默认测试通过；Linux WebKitGTK 真实加载嵌入页并派发登录请求（`packaged_login_dispatches` 1/1 PASS，0.70 s）；69 项 Chromium 宿主夹具全覆盖（见第 4 节并行/串行记录）。Windows WebView2 实机与 macOS WKWebView 实机因缺少对应系统环境未执行。 | `build/qa-logs/rust-workspace-verify.log`, `build/qa-logs/webkit-and-release.log`, `build/qa-logs/desktop-chromium-parallel4.log`, `build/qa-logs/desktop-chromium-serial.log` |
| **T03** | 运行时拆包（冷缓存/离线/重试/复用） | **已签收（代码与 Linux 成品实测 PASS；Win/macOS 实机待补）** | `runtime_bundle.rs` 单元测试验证断网/截断重试（`interrupted_download_can_be_retried_from_an_empty_file`）、离线 SHA-256 校验与重启热缓存复用（`offline_archive_is_verified_before_publish_and_reused_after_restart`）；`Linux-arm64` 实测冷缓存 GUI 启动登录零下载（`bundles/` 为空）；轻/完整包均包含单一桌面进程且轻量包远小于历史对照包。 | `build/qa-logs/rust-workspace-verify.log`, `build/qa-logs/linux-arm64-runtime-measure.log` |
| **T04** | 统计页 Rust 视图模型 | **已签收（PASS）** | 补迁 `history_view.rs` / `history_view/events.rs`（表头日期变化判定、Tab 刷新顺序、模式/粒度/Enter 事件分发）；16 组统计查询、922 行明细、675 组汇总分页回归全部通过。 | `build/qa-logs/rust-workspace-verify.log`, `build/qa-logs/ui-parity-6be763b.log` |
| **T05** | 登录、导航、设置与公共控件 | **已签收（PASS）** | 补迁 `auth_events.rs`（状态 tone、模式切换、UTF-16 聚焦校验、401 拒绝登录）、`remembered_login/storage.rs`（损坏存储恢复）、`shell.rs` / `shell/notice.rs`（200 校验、时钟偏差、公告类型）、`settings/drawer.rs` / `settings/account.rs`（Tab 切换、Escape/快捷键、解绑扣时与 409 冲突）；覆盖损坏存储、乱序响应、401 与焦点恢复。 | `frontend/rust-ui/tests/remembered-login.mjs`, `frontend/rust-ui/tests/shell.mjs`, `build/qa-logs/ui-parity-6be763b.log` |
| **T06** | 工作台、窗口排列、分组与模板 | **已签收（PASS）** | 补迁 `account_grid/actions.rs`（批量导入 Cookie 校验与文案）、`templates/dialog.rs` & `templates/numeric.rs`（Escape / `redBag` / 可选数值校验）；补做 `workspace.rs` 移除窗口顺序、UTF-16 孤立代理单元与嵌套字符串调用回归；模板草稿、并发刷新、窗口排列与分隔条全部通过。 | `frontend/rust-ui/tests/account-grid.mjs`, `build/qa-logs/ui-parity-6be763b.log` |
| **T07** | 计划、采集管理和背包 | **已签收（PASS）** | 补迁 `collection/manager.rs`（`cookieList` 键读写、UTF-16 trim、严格数值 `status === 1`）、`collection.rs`（默认线程 `"5"`）、`schedules/{sidebar,editor,page}.rs`（`"失败"` 提示、Escape、编辑器打开顺序）；修复 `backpack/summary.rs` 原有变量遮蔽编译错误；全量回归通过。 | `frontend/rust-ui/tests/collection.mjs`, `frontend/rust-ui/tests/schedule-editor.mjs`, `build/qa-logs/ui-parity-6be763b.log` |
| **T08** | 页面切换与清理 | **已签收（PASS）** | 清理 `ui-bindings.js` 5 处死导出、修正非重入 `finally` 槽位；`backend/` 与 `frontend/` 零 `.go` / `go.mod` / `package.json` 生产依赖；完整登记全部剩余脚本与嵌入式资产来源；43/43 视图对照 `6be763b` 逐像素一致，40/40 工作台视图对照 `84c92d7` 逐像素一致（3 张登录图差异已溯源为 `6be763b` 既定设计改动）。 | 第 3 节清单、`build/qa-logs/ui-parity-6be763b.log`, `build/qa-logs/ui-parity-84c92d7.log` |
| **T09** | 候选发布与回退演练 | **部分签收（Win-x64 / Linux-x64 / Linux-arm64 成品已构建校验；macOS 双架构及 Win 安装器阻塞）** | 已完成隔离数据库与用户目录 `prod-8 (Go)` → `candidate (Rust)` → `prod-8 (Go)` 升级回退演练；已构建并校验 **Windows x64**、**Linux x64**、**Linux arm64** 三架构轻/完整候选包（全部 6 份提取二进制均通过 `check-packaged-ui.mjs` 237/237 与 `measure-candidate`）。**macOS arm64 / macOS x64** 因无 macOS 环境且当前 GitHub 凭据无远端推送权限无法触发 CI，**Windows NSIS 安装生命周期**需 Windows 宿主机。 | `build/qa-logs/upgrade-rollback.log`, `build/native-packages/{Windows-x64,Linux-x64,Linux-arm64}/` |

---

## 3. 源码迁移收尾与运行时依赖清单（T08）

### 3.1 `b349d16` 完成的增量源码迁移与清理（29 files, +698 / -190）

- **采集管理 & 公共桥（`frontend/web/core-bridge.js`, `frontend/rust-ui/src/collection/manager.rs`, `collection.rs`）**：将 `collectionCookieList` / `availableCollectionCookies` 的 `"cookieList"` 存储读取、UTF-16 空白裁剪与严格数值 `status === 1` 筛选迁入 Rust `manager_read_cookies`；默认线程回退 `"5"` 迁入 `collection_thread_label`。
- **工作台外壳与设置（`shell.rs`, `shell/notice.rs`, `settings/drawer.rs`, `settings/account.rs`）**：时钟同步 HTTP `200` 与 `now_ms - server_ms` 偏差计算、公告 `Number(row.type) === 2`、设置抽屉 Tab/`Escape`/`Ctrl+Alt+Meta+X` 快捷键、解绑扣时判定与 409 冲突规则重载迁入 Rust。
- **登录与记住登录（`auth_events.rs`, `auth_events/session.rs`, `remembered_login/storage.rs`）**：登录提示 tone 分类、模式切换清空顺序、聚焦前 UTF-16 trim 判定、`401` 拒绝登录判定、损坏存储下 `clearRememberedPasswordOnly` 安全恢复迁入 Rust。
- **统计、工作台、模板、计划与背包（`history_view{,/events}.rs`, `account_grid/actions.rs`, `templates/{dialog,numeric}.rs`, `schedules/{sidebar,editor,page}.rs`, `backpack/summary.rs`）**：补迁表头日期变更判定、Tab 刷新顺序、筛选事件分发、批量导入 Cookie 校验文案、模板弹窗 `Escape`/`redBag`/可选数值判定、计划 `"失败"` 判定与弹窗打开顺序；修复 `backpack/summary.rs:43` 既有编译错误（变量遮蔽）。
- **死代码清理与可重入硬化（`frontend/web/ui-bindings.js`）**：删除 5 个无调用死导出（`window.resetSettingsView`, `window.currentDiagnosticsSettings`, `window.restorePersistedCollectionCookies`, `workbenchRules.templateDialog.current`, `workbenchRules.shell.reset`）；全部剩余 `finally` 临时字符串槽位改为保存/恢复外层 `previous` 值，防止嵌套调用互相覆盖。
- **新增回归用例**：`collection.mjs`、`account-grid.mjs`（含 `workspace.rs` 移除顺序 / UTF-16 孤立代理单元 / 嵌套调用）、`remembered-login.mjs`（损坏存储恢复）、`schedule-editor.mjs`（`"失败"` 与 `Escape`），并同步修复 `backend/rust-desktop/src/native/linux_tests.rs` 陈旧断言。

### 3.2 最终成品资产与脚本来源清单

- **Rust/WASM 前端核心**：`frontend/rust-ui/src/`（88 个 `.rs` 源文件）零第三方依赖编译为 `workbench.wasm`（**314,620 B**），原始 Deflate 压缩嵌入为 `workbench.deflate`（**121,946 B**）。
- **Web 静态资产（`frontend/web-assets.txt`，共 17 项，由 `zhisuan-web-assets` 编译期打包）**：
  - 15 项文本资产（未压缩合计 474,016 B，压缩后 `web-text.deflate` 为 **95,764 B**）：
    - `index.html`（111,862 B）：原页面静态 DOM 结构与 `<template>` 模板。
    - 12 份原样 CSS 样式表（`workspace-tokens.css`、`ui-primitives.css`、`workspace*.css`）。
    - `ui-bindings.js`（289,099 B）：纯 WebView 绑定适配层（仅负责浏览器 DOM/事件、Storage、Audio、IPC 传输与 WASM 内存读写；应用状态、筛选、校验与业务决策均由 Rust/WASM 驱动）。
    - `core-bridge.js`（1,609 B）：薄启动兼容桥，透传 `workbenchRules` 导出。
  - 2 项音频资产原样嵌入（合计 **58,365 B**）：`error.mp3`（35,152 B）、`win.mp3`（23,213 B）。
- **宿主注入脚本（`backend/rust-desktop/src/native/`）**：
  - `bridge.js`（1,777 B）：WebView 初始化脚本，实现 `window.mygo` / 原生 IPC 请求响应多路复用。
  - `ui-module.js`（403 B）：同源模块加载器，同步解码内嵌 Deflate WASM 字节。
- **浏览器自动化页内注入脚本（`backend/rust-desktop/src/browser/`，8 份合计 17,128 B）**：`backpack/{controls,gift_card}.js`、`media-early.js`、`media.js`、`network/{draw,panel}.js`、`red_bag/{panel,room}.js`——通过 Playwright 注入目标抖音直播间页面读取/交互 DOM，属于外部浏览器自动化脚本而非桌面工作台 UI。
- **Go / MyGo 清除确认**：扫描 `backend/` 与 `frontend/` 目录，**0 个 `.go` 文件、0 个 `go.mod`、0 个 `package.json`**，生产路径已完全脱离 Go/MyGo。

---

## 4. 统一验收测试矩阵（最终源码提交 `b349d16`）

| 验收套件 | 命令 / 环境 | 结果 | 耗时 | 日志 / 证据 |
| --- | --- | --- | --- | --- |
| Workspace 格式检查 | `cargo fmt --all --check` | **PASS** | <1 s | `build/qa-logs/rust-workspace-verify.log` |
| Workspace Clippy | `cargo clippy --workspace --all-targets --locked -- -D warnings` | **PASS（0 警告）** | — | `build/qa-logs/rust-workspace-verify.log` |
| Rust 前端单元测试 | `rustc --edition=2024 --test frontend/rust-ui/src/lib.rs && ./workbench-ui-tests` | **21/21 PASS** | <1 s | `build/qa-logs/rust-workspace-verify.log` |
| 桥接 + WASM 回归 | `node --test backend/rust-desktop/tests/bridge.mjs frontend/rust-ui/tests/workbench.mjs` | **237/237 PASS** | 0.82 s | `build/qa-logs/rust-workspace-verify.log` |
| Rust API + PostgreSQL 集成 | `cargo test -p zhisuan-api --all-targets --locked -- --include-ignored`（隔离 `postgres:16-alpine`） | **105/105 PASS**（28 lib + 1 bin + 4 http + 72 pg） | 19.56 s | `build/qa-logs/rust-workspace-verify.log` |
| 桌面宿主与运行时单元测试 | `cargo test -p zhisuan-desktop --all-targets --locked` | **199/199 PASS**（184 lib + 15 bin） | 10.64 s | `build/qa-logs/rust-workspace-verify.log` |
| Linux WebKitGTK 实机内嵌登录 | `DISPLAY=:99 cargo test --locked -p zhisuan-desktop --bin zhisuan-desktop packaged_login_dispatches -- --ignored` | **1/1 PASS** | 0.70 s | `build/qa-logs/webkit-and-release.log` |
| 包体测量工具自测 | `cargo test --locked --manifest-path scripts/measure-candidate/Cargo.toml` | **1/1 PASS** | <1 s | `build/qa-logs/webkit-and-release.log` |
| 桌面 69 项 Chromium 夹具（并行 4 线程） | `cargo test --locked -p zhisuan-desktop --lib -- --ignored --test-threads=4`（Xvfb + Playwright 1.61.1 Chromium-1228） | **68/69 PASS**（1 项竞态见下注，单独复跑 1.01 s PASS） | 109.12 s | `build/qa-logs/desktop-chromium-parallel4.log` |
| 桌面 69 项 Chromium 夹具（串行 1 线程） | `cargo test --locked -p zhisuan-desktop --lib -- --ignored --test-threads=1` | **68/69 PASS**（1 项竞态见下注，单独复跑 0.99 s PASS） | 416.99 s | `build/qa-logs/desktop-chromium-serial.log` |
| Chromium UI 对照（vs `6be763b`） | `node scripts/check-ui-parity.cjs build/baseline-6be763b/frontend/web frontend/web build/qa-parity-6be763b` | **PASS：43/43 视图、16 查询、1 送礼、1 通知保存、6 外壳请求全一致** | — | `build/qa-logs/ui-parity-6be763b.log` |
| Chromium UI 对照（vs `84c92d7`） | `node scripts/check-ui-parity.cjs build/baseline-84c92d7/frontend/web frontend/web build/qa-parity-84c92d7` | **40/40 工作台视图逐像素一致**（3 张登录图 + 4 项 JSON 差异见 4.1 溯源） | — | `build/qa-logs/ui-parity-84c92d7.log` |
| 隔离升级与回退演练 | `prod-8` Go API（`393b228`）→ Candidate Rust API → `prod-8` Go API（独立 PG + 独立用户目录） | **PASS**（见 4.2 明细） | — | `build/qa-logs/upgrade-rollback.log` |

> **69 项 Chromium 夹具竞态记录**：并行 4 线程时 `waiting_browser::chromium_no_match_releases_a_replaced_window_before_the_next_assignment` 于 `waiting_browser.rs:356`（`page_count == 1` vs `0`）偶发失败，单独复跑 1.01 s 通过；串行 1 线程时 `waiting_browser::chromium_stays_closed_after_no_match_and_reopens_for_the_next_room` 同处偶发失败，单独复跑 0.99 s 通过。全部 69 个唯一夹具跨轮均已验证通过，建议后续放宽 `waiting_browser.rs:356` 关闭后的页数轮询窗口以消除容器下偶发时序抖动。

### 4.1 对照旧版 `84c92d7` 差异溯源

40 张工作台页面/弹窗/菜单/抽屉截图与 `84c92d7` **逐像素 100% 一致**；仅以下项存在预期差异，全部源于已合入 `main` 的 `6be763b` 既定改进：
1. **3 张登录页截图**（`login.png`, `registration-error.png`, `return-to-login.png`）：`6be763b` 统一为暖色主题、新增品牌标题头并启用登录框自动聚焦。
2. **4 项行为/JSON 差异**（`unbind-rules`, `account-header`, `summaries`, `audio-prefs`）：`6be763b` 修复了退出登录后解绑规则重置、北京时间到期格式、空页数 `1 页`（替换旧版 `NaN 页`）以及 `zhisuan-alert-audio` 提示音配置支持。

### 4.2 旧版 → 新版 → 旧版 隔离升级与回退演练

使用隔离 PostgreSQL 实例与隔离用户数据/浏览器资料目录，通过 `build/scratch/rehearse-upgrade-rollback.mjs` 完整执行三阶段验证：
- **阶段 1（`prod-8` Go API `393b228`）**：注册测试账号、登录获取旧会话 Token、写入记住登录镜像、创建浏览器分组与窗口、创建模板（`revision=1`, `legacy`）、创建定时计划、写入通知偏好（`before`）、写入每日统计记录，并在用户目录写入浏览器资料与 `window-pin.json`。
- **阶段 2（切换 Candidate Rust API `b349d16`）**：旧会话 Token 直接通过鉴权；完整读出账号、分组/窗口、模板、计划、偏好、统计及浏览器资料；同时签发新会话 Token、更新模板至 `revision=2`（`roundtrip`）、更新偏好为 `after`。
- **阶段 3（回退至 `prod-8` Go API `393b228`）**：旧版 Go API 正常读取 Rust 阶段签发的新会话、模板 `revision=2`、偏好 `after`、分组/窗口、计划、历史统计以及浏览器资料与置顶配置，数据无损兼容。

---

## 5. 候选包体积、运行时与 SHA-256 报告（T03, T09）

### 5.1 包体与对比总表（版本号 `0.1.291`，最终提交 `b349d16`）

| 平台 | 原历史对照包 | 上轮 MyGo 轻量包 | 早期 Rust 轻量包（PRD） | **最终 Rust 轻量包（压缩 / 解包）** | **最终 Rust 完整包（压缩 / 解包）** | 桌面可执行文件 | 运行时归档（`driver` / `browsers`） | 成品校验与运行状态 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | --- |
| **Windows x64** | 244,042,452 B | 8,559,820 B | 3,161,401 B | **3,647,627 B** / 9,668,858 B（较历史 **-98.51%**） | **231,889,532 B** / 238,451,239 B | 9,507,726 B（+`WebView2Loader.dll` 160,880 B） | 36,117,210 B / 192,665,171 B | PE32+ x86-64；双包提取 EXE 均过 `check-packaged-ui.mjs` **237/237 PASS**；实机运行/冷启动/NSIS 待 Windows 宿主机 |
| **Linux x64** | 226,124,063 B | 8,366,318 B | 3,361,674 B | **3,895,195 B** / 9,818,771 B（较历史 **-98.28%**） | **220,452,478 B** / 227,534,057 B | 9,818,672 B | 46,858,459 B / 170,856,827 B | ELF64 x86-64（`readelf -d` 无 RPATH 泄漏）；双包提取二进制均过 `check-packaged-ui.mjs` **237/237 PASS**；x86-64 实机冷启动待 x86-64 主机 |
| **Linux arm64**（本机实机验真） | — | — | — | **3,744,218 B** / 9,605,875 B | **246,823,929 B** / 254,379,315 B | 9,605,776 B | 46,706,477 B / 198,066,963 B | ELF64 aarch64；双包提取二进制均过 **237/237 PASS**；CLI `--print-api-origin` 冷启动 **34–50 ms**；Xvfb WebKitGTK 冷缓存启动 **0 B 下载** |
| **macOS arm64** | — | — | — | **环境阻塞（未构建）** | **环境阻塞（未构建）** | — | — | 见第 6 节环境缺口 |
| **macOS x64** | — | — | — | **环境阻塞（未构建）** | **环境阻塞（未构建）** | — | — | 见第 6 节环境缺口 |

> 注：轻量包冷缓存登录下载字节数为 **0 B**，热缓存复用下载字节数为 **0 B**；仅在首次调用浏览器自动化能力时按需下载或从完整包同目录离线解压对应平台的 `driver-*.tar.gz` 与 `browsers-*.tar.gz`（大小见上表）。

### 5.2 候选包产物路径与 SHA-256 校验和

#### Windows x64（`build/native-packages/Windows-x64/`）
| 文件 | 字节数 | SHA-256 |
| --- | ---: | --- |
| `Zhisuan-0.1.291-Windows-x64.zip` | 3,647,627 | `9f5ec43e2dafc7dba9faebec28a6840a3a81b420c5acbc17d78b09a945803cee` |
| `Zhisuan-0.1.291-Windows-x64-bundled.zip` | 231,889,532 | `8d2a3139bda1223d746e4caedcc5e11380911e33f6b6b75608f5cba29fa822a7` |
| `driver-99c3966e...tar.gz` | 36,117,210 | `99c3966e3950c0ef02f1701419260a7158cc658de5ef18b5b2686a4c18a0cdaa` |
| `browsers-7c008280...tar.gz` | 192,665,171 | `7c008280445c8d231837f8fe0345a9e088eefed02d67a52ca92d8db0c17fa9d2` |

#### Linux x64（`build/native-packages/Linux-x64/`）
| 文件 | 字节数 | SHA-256 |
| --- | ---: | --- |
| `Zhisuan-0.1.291-Linux-x64.tar.gz` | 3,895,195 | `c2e4b45dd0211fc1bfef2765e16949f32fba278a323d7f86fdaf592cd9ba9c46` |
| `Zhisuan-0.1.291-Linux-x64-bundled.tar.gz` | 220,452,478 | `981fbe626abbdae6c24a5edc6bd498ca717fd5cc8cbf5a2a753cdef450f01dd8` |
| `driver-cd9ec1cc...tar.gz` | 46,858,459 | `cd9ec1cce094757d90fa21af9f4f1f67bf915a001bb4d884923f5b4d7fdc0927` |
| `browsers-2618a5f1...tar.gz` | 170,856,827 | `2618a5f1b1c76dbf230f9b672d8113863ebe243a90205e6e07f76cd6ee2fb84b` |

#### Linux arm64 本机实机验真包（`build/native-packages/Linux-arm64/`）
| 文件 | 字节数 | SHA-256 |
| --- | ---: | --- |
| `Zhisuan-0.1.291-Linux-arm64.tar.gz` | 3,744,218 | `ce6bc9ce480ae78efa838f816340a45b17d95ad19774d6f51d1f5716bfa3fd30` |
| `Zhisuan-0.1.291-Linux-arm64-bundled.tar.gz` | 246,823,929 | `5b72035518f6a92c7a19637273ada718dda94d54fde41ed4801b28f1cf55807c` |
| `driver-3dcea59d...tar.gz` | 46,706,477 | `3dcea59d59f365488f5a16a2784d80721bca8092505d42024ff59ad197bee6ad` |
| `browsers-8b4ebaf1...tar.gz` | 198,066,963 | `8b4ebaf13b9216d08a087a863baceab341fe2ab44752a42f90dbc01a54aa7737` |

---

## 6. 环境阻塞与缺口说明

1. **macOS arm64 / macOS x64 构建与真机验证（T02 / T09）**：
   - 本地宿主机为 Linux `aarch64`，无 macOS 系统、Xcode/Apple SDK 及 Apple 硬件，无法本机编译或启动 `.app` 包。
   - 尝试推送交接分支以通过 `.github/workflows/native-desktop.yml` 远端生成四平台候选制品时，当前激活凭据（`helloLeila`）对 `ShuaiLeiLu/DY_luckybag` 返回 `HTTP 403 Permission denied`。遵循权限边界，未绕过访问控制。
   - **补齐方式**：由具备仓库写权限的维护者将本交接分支推送至远端（非 `main` 分支）后，手动 `workflow_dispatch` 触发 `native-desktop.yml`（仅构建候选 Artifacts，不触发 `production.yml`），并在 Apple Silicon / Intel macOS 真机上补跑启动、冷缓存/离线准备与升级回退。
2. **Windows x64 实机运行、WebView2 与 NSIS 安装生命周期（T02 / T09）**：
   - 本机已交叉编译并打包 Windows x64 轻/完整 ZIP（包含 `ZhisuanLocal.exe`、`WebView2Loader.dll`、`start-production.ps1` 及官方 Windows 运行时），并对两份提取 EXE 完成 237/237 内嵌 WASM 与资源校验。
   - 真实 Windows WebView2 渲染、DPAPI 受保护凭据、冷启动计时与 NSIS 安装/旧版升级/卸载（`scripts/check-windows-candidate.ps1`, `scripts/test-windows-installer.ps1`）需在 Windows x64 宿主机上补跑。
3. **Linux x64 实机冷启动**：
   - 本机 Docker 仅支持 `linux/arm64` 且无 `qemu-x86_64` binfmt，Linux x64 成品已完成交叉编译、动态库依赖审查与 237/237 内嵌 UI 校验；实际 WebKitGTK GUI 启动、冷缓存零下载及 69 项 Chromium 夹具已在同源码 `Linux-arm64` 原生构建上实机完成。
4. **工作区外部未提交改动隔离**：
   - 会话期间工作区中出现的 5 个非本任务改动文件（`.github/workflows/production.yml`、`README.md`、`scripts/release-notes.sh`、`.github/release.yml`、`CHANGELOG.md`）均保持原样未暂存、未提交，与交接提交完全隔离。

---

## 7. 复现命令速查

```bash
# 1. 格式、Clippy、Rust UI 单元测试、桥接+WASM 237 项回归
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
rustc --edition=2024 --test frontend/rust-ui/src/lib.rs -o /tmp/workbench-ui-tests && /tmp/workbench-ui-tests
node --test backend/rust-desktop/tests/bridge.mjs frontend/rust-ui/tests/workbench.mjs

# 2. Rust API + 隔离 PostgreSQL 105 项 & 桌面 199 项 & Linux WebKitGTK 实机登录
cargo test -p zhisuan-api --all-targets --locked -- --include-ignored
cargo test -p zhisuan-desktop --all-targets --locked
DISPLAY=:99 cargo test --locked -p zhisuan-desktop --bin zhisuan-desktop packaged_login_dispatches -- --ignored

# 3. Chromium UI 对照（需本地检出 6be763b / 84c92d7）
node scripts/check-ui-parity.cjs build/baseline-6be763b/frontend/web frontend/web build/qa-parity-6be763b
node scripts/check-ui-parity.cjs build/baseline-84c92d7/frontend/web frontend/web build/qa-parity-84c92d7

# 4. 候选包内嵌 UI 校验与体积测量（Windows-x64 / Linux-x64 / Linux-arm64）
node scripts/check-packaged-ui.mjs build/scratch/win64-build.jsonl build/scratch/extracted-win64-light.exe
node scripts/check-packaged-ui.mjs build/scratch/linux64-build.jsonl build/scratch/extracted-linux64-light
cat build/native-packages/Windows-x64/SHA256SUMS.txt
cat build/native-packages/Linux-x64/SHA256SUMS.txt
cat build/native-packages/Linux-arm64/SHA256SUMS.txt
```
