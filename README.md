<div align="center">

# 智算本地工作台

**面向抖音直播福袋与红包场景的跨平台全 Rust 本地任务工作台**

[![GitHub Release](https://img.shields.io/github/v/release/ShuaiLeiLu/DY_luckybag?style=flat-square&logo=github&label=Release)](https://github.com/ShuaiLeiLu/DY_luckybag/releases)
[![GitHub Stars](https://img.shields.io/github/stars/ShuaiLeiLu/DY_luckybag?style=flat-square&logo=github&label=Stars)](https://github.com/ShuaiLeiLu/DY_luckybag/stargazers)
[![GitHub Forks](https://img.shields.io/github/forks/ShuaiLeiLu/DY_luckybag?style=flat-square&logo=github&label=Forks)](https://github.com/ShuaiLeiLu/DY_luckybag/forks)
[![Last Commit](https://img.shields.io/github/last-commit/ShuaiLeiLu/DY_luckybag?style=flat-square&logo=git&label=Last%20Commit)](https://github.com/ShuaiLeiLu/DY_luckybag/commits/main)
[![Issues](https://img.shields.io/github/issues/ShuaiLeiLu/DY_luckybag?style=flat-square&logo=github&label=Issues)](https://github.com/ShuaiLeiLu/DY_luckybag/issues)

[![Platforms](https://img.shields.io/badge/Platform-Windows%20%7C%20macOS%20%7C%20Linux-0078D4?style=flat-square)](https://github.com/ShuaiLeiLu/DY_luckybag/releases)
[![Rust](https://img.shields.io/badge/Rust-Edition%202024-000000?style=flat-square&logo=rust)](https://github.com/ShuaiLeiLu/DY_luckybag)
[![WASM](https://img.shields.io/badge/Frontend-Rust%20%2F%20WASM-654FF0?style=flat-square&logo=webassembly)](https://github.com/ShuaiLeiLu/DY_luckybag)
[![PostgreSQL](https://img.shields.io/badge/PostgreSQL-16-4169E1?style=flat-square&logo=postgresql)](https://github.com/ShuaiLeiLu/DY_luckybag)
[![Playwright](https://img.shields.io/badge/Playwright-Chromium%201.61.1-2EAD33?style=flat-square&logo=playwright)](https://github.com/ShuaiLeiLu/DY_luckybag)

本地账号 · 模板化任务 · 纯 HTTP 采集 · 浏览器自动化 · 背包清理 · 定时调度 · 数据统计 · 飞书通知

[功能特性](#功能特性) · [界面预览](#界面预览) · [下载与发布](#下载与发布) · [快速开始](#快速开始) · [系统架构](#系统架构) · [项目状态](#项目状态与边界) · [更新日志](CHANGELOG.md) · [Star History](#star-history)

</div>

> 截图中的账号、分组和任务数据均为演示数据。账号名、分组名、有效期等信息已做脱敏处理。

<p align="center">
  <img src="docs/images/workbench.png" alt="智算本地工作台 - 任务面板" width="100%" />
</p>

<p align="center">
  <sub>任务面板：账号分组、直播间采集、模板分配、批量启停与实时汇总</sub>
</p>

## 项目简介

智算本地工作台是一个面向抖音直播间福袋与红包任务场景的原生桌面工作台，现已完成桌面宿主、本机 API 与核心前端逻辑的 **全 Rust 重构**（支持 Windows x64、macOS Apple Silicon / Intel、Linux x64）。

- **原生轻量桌面壳**：基于 `Rust 2024 + Tao + Wry`，直接复用系统原生 WebView（Windows WebView2 / macOS WKWebView / Linux WebKitGTK）。静态前端资源通过独立 crate `zhisuan-web-assets` 进行 DEFLATE 压缩并内嵌至可执行文件，前端核心业务逻辑编译为 **Rust / WebAssembly (WASM)**。标准轻量发行包仅约 **3.2 MB**（相比历史 ~230 MB 发行包缩减约 **98%**）。
- **本机 Rust API 与持久化**：基于 `Axum 0.8 + SQLx + PostgreSQL 16`，完整承接 50 条业务路由，统一管理本地账号、任务模板、定时计划、采集房间、历史统计与直播任务状态机。
- **浏览器自动化与纯 HTTP 采集**：内置纯 HTTP 直播间采集与冷却去重逻辑，并支持 Playwright Chromium 1.61.1（按需自动拉取校验匹配运行时，或使用 `-bundled` 完整离线包）及 BitBrowser Local API。
- **本地优先**：默认使用独立本地账号（`bcrypt` 密码哈希 + Windows DPAPI 记住登录加密）与本机 PostgreSQL 数据存储，不访问原厂远程账户、业务或更新服务。

## 功能特性

| 模块 | 主要能力 |
| --- | --- |
| 任务面板 | 账号分组管理、窗口加载与自定义排列、可调分栏、模板单行/批量分配、单窗/批量启停、实时状态与汇总、中奖/异常提示音 |
| 任务模板 | 福袋/红包模板创建、复制、重命名与编辑，支持筛选条件、混合节奏、消耗上限、轮次限制、休息策略与临时任务 |
| 直播间采集 | 多线程纯 HTTP 直播活动扫描、活动去重与冷却、CK 手动录入/分组导入/批量检测、采集状态轮询与停止控制 |
| 背包管理 | 按账号分组批量查询礼物库存、价值与到期汇总、明细浏览及自动送礼清理进度追踪 |
| 浏览器执行 | Playwright Chromium 持久化资料、运行时按需拆包或离线包、BitBrowser Local API、断线自动重连检测与账号掉线检测 |
| 定时调度 | 按北京时间配置跨日/多分组定时计划，支持启停、编辑、删除与运行记录追踪 |
| 自动化流程 | 智能分房、进房检测、开奖等待、连续任务、休息切换、异常检测和平台回执记录 |
| 数据统计 | 日报、中奖记录与礼物明细三类报表，按日期、分组和账号汇总参与、中奖、钻石、礼物及净收益 |
| 通知能力 | 飞书机器人 Webhook 集成，支持中奖提醒、定时日报、账号掉线和验证码提醒 |
| 本地优先 | 独立本地账号、bcrypt 密码、跨平台桌面会话、PostgreSQL 命名卷和本机隔离 API |

更细的已验证行为、边界条件和验收记录见 [详细实现与验收记录](docs/DETAILED-NOTES.md) 与 [全 Rust 重构 PRD 与 TDD](docs/rust-native-desktop.md)。

## 界面预览

| 任务模板 | 数据统计 |
| :---: | :---: |
| ![任务模板](docs/images/templates.png) | ![数据统计](docs/images/statistics.png) |

<p align="center">
  <img src="docs/images/login.png" alt="登录与本地账号" width="72%" />
</p>

<p align="center">
  <sub>登录与本地账号：首次使用可在桌面端创建独立账号，数据保存在本机 PostgreSQL</sub>
</p>

## 技术栈

| 层级 | 技术 |
| --- | --- |
| 桌面宿主 | Rust 2024、Tao 0.38、Wry 0.58、系统原生 WebView（WebView2 / WKWebView / WebKitGTK 4.1） |
| 前端与资源 | Rust → WebAssembly (`wasm32`)、静态 HTML / 分层 CSS、精简 WebView 桥接脚本、`zhisuan-web-assets` DEFLATE 压缩内嵌 |
| 本机 API | Rust 2024、Axum 0.8、SQLx 0.8、Tokio |
| 数据库 | PostgreSQL 16 |
| 浏览器自动化 | Playwright Chromium 1.61.1（按需拆包 / 离线归档）、BitBrowser Local API |
| 构建与发布 | Cargo、Docker Compose、GitHub Actions（四平台自动构建与 Release）、NSIS（Windows 安装包） |

## 系统架构

```mermaid
flowchart LR
    WASM[frontend/rust-ui<br/>Rust / WASM] --> UI[frontend/web<br/>HTML · CSS · WebView 桥]
    UI -->|invoke / Workspace.*| DESKTOP[backend/rust-desktop<br/>Tao + Wry 原生宿主]
    DESKTOP -->|HTTP 127.0.0.1:8788| API[backend/rust-api<br/>Axum + SQLx]
    API --> DB[(PostgreSQL 16)]
    API --> FEISHU[飞书 Webhook]
    DESKTOP --> COLLECT[纯 HTTP 直播采集]
    DESKTOP --> PLAYWRIGHT[Playwright Chromium]
    DESKTOP --> BITBROWSER[BitBrowser Local API]
    PLAYWRIGHT --> LIVE[抖音直播页面]
    COLLECT --> LIVE
```

核心依赖方向固定为：

```text
frontend (rust-ui + web) -> rust-desktop -> rust-api -> PostgreSQL
rust-desktop -> Playwright / BitBrowser / 纯 HTTP 采集 -> 抖音直播页面
```

- `frontend/rust-ui/` 编译为 WASM，承载前端核心状态、表单校验、统计投影与业务决策。
- `frontend/web/` 仅保留静态页面结构、样式令牌、提示音与精简 WebView 桥接（`core-bridge.js`、`ui-bindings.js`），所有 API 请求统一经由 `invoke(action, payload)` 进入桌面宿主。
- `backend/rust-desktop/` 负责原生窗口、本机会话、压缩资源分发、纯 HTTP 采集、Playwright/BitBrowser 调度与 API 代理。
- `backend/rust-api/` 管理 PostgreSQL schema 迁移、模板、计划、历史、采集房间与直播任务状态机；默认仅监听 `127.0.0.1:8788`。

## 目录结构

```text
DY_luckybag/
├─ frontend/
│  ├─ rust-ui/                # Rust/WASM 前端核心逻辑、状态模型与回归测试
│  ├─ web/                    # 静态 HTML、分层 CSS、WebView 桥接脚本与提示音
│  └─ web-assets.txt          # 嵌入桌面程序的静态资源清单
├─ backend/
│  ├─ rust-desktop/           # Rust 原生桌面宿主、zhisuan-web-assets 与任务执行器
│  └─ rust-api/               # Rust API（50 条业务路由）、PostgreSQL 迁移与镜像
├─ docs/
│  ├─ images/                 # README 脱敏截图
│  ├─ architecture/           # 架构地图、状态所有权与 ADR-0001~0008
│  ├─ rust-native-desktop.md  # 全 Rust 桌面重构 PRD、TDD 与实测数据
│  ├─ rust-refactor-handoff.md# 全 Rust 重构交接与验证清单
│  ├─ PRD.md                  # 产品需求文档
│  └─ DETAILED-NOTES.md       # 详细实现、验证与部署记录
├─ scripts/                   # 校验、四平台打包、离线导出与 Release Notes 脚本
├─ deploy/                    # 生产 Docker Compose、部署脚本与 Caddy 配置
├─ .github/
│  ├─ workflows/              # production.yml（生产发布）与 native-desktop.yml（四平台构建）
│  └─ release.yml             # GitHub Release 自动分类配置
├─ CHANGELOG.md               # 版本更新日志（发布时自动汇总到 Release）
├─ docker-compose.yml         # 本地 API 与 PostgreSQL 编排
├─ desktop.json               # 桌面应用标识与版本号配置
└─ Cargo.toml                 # Rust workspace 配置
```

## 下载与发布

### 生产客户端下载

每次发布后，可在 [GitHub Releases](https://github.com/ShuaiLeiLu/DY_luckybag/releases) 直接下载各平台客户端，每个版本均附带**本次更新重点、按模块分类的变更明细、影响范围统计及文件 SHA-256 校验和**：

| 平台 | 标准轻量包（推荐，约 3 MB） | 完整离线包（含浏览器运行时，约 220+ MB） | 启动方式 |
| --- | --- | --- | --- |
| Windows 10/11 (x64) | `Zhisuan-<版本>-Windows-x64.zip` | `Zhisuan-<版本>-Windows-x64-bundled.zip` | 解压后双击 `ZhisuanLocal.exe` |
| macOS (Apple 芯片) | `Zhisuan-<版本>-macOS-arm64.zip` | `Zhisuan-<版本>-macOS-arm64-bundled.zip` | 解压后打开 `ZhisuanLocal.app` |
| macOS (Intel) | `Zhisuan-<版本>-macOS-x64.zip` | `Zhisuan-<版本>-macOS-x64-bundled.zip` | 解压后打开 `ZhisuanLocal.app` |
| Linux (x64) | `Zhisuan-<版本>-Linux-x64.tar.gz` | `Zhisuan-<版本>-Linux-x64-bundled.tar.gz` | 解压后运行 `./zhisuan-local` |

- **标准轻量包**：体积小、下载快，首次执行浏览器任务时按需自动下载并校验匹配的 Playwright Chromium 运行时，后续复用本地缓存。
- **完整离线包（`-bundled`）**：随包附带 Playwright 驱动与 Chromium 归档，适合无外网或受限网络环境。

### 版本发布机制

- **版本标签**：`Production release` 工作流基于 `desktop.json` 自动生成语义化标签（如 `v0.1.291`；同一版本号重复发布时自动递增为 `v0.1.291-r2`）。
- **清晰变更记录**：`scripts/release-notes.sh` 会自动合并 [CHANGELOG.md](CHANGELOG.md) 中对应版本的中文更新摘要、手动触发时填写的「更新重点」，以及自上一版本以来的全部提交（按模块标注并分类为新功能、问题修复、优化与重构等）。
- **历史更新记录**：完整版本演进见 [CHANGELOG.md](CHANGELOG.md)。

## 快速开始

### 运行与构建环境要求

| 场景 | 要求 |
| --- | --- |
| Windows 客户端 | Windows 10/11 x64、Microsoft Edge WebView2 Runtime（Win11 内置） |
| macOS 客户端 | macOS 12+（Apple Silicon 或 Intel） |
| Linux 客户端 | Linux x64、GTK 3、WebKitGTK 4.1 及 Chromium 系统依赖 |
| 本地自托管 API | Docker Desktop（Linux 容器）或本地 PostgreSQL 16 |
| 从源码构建 | Rust stable（支持 edition 2024）、`wasm32-unknown-unknown` 目标、Node.js 24+；打包 Windows 安装器需 PowerShell 7 与 NSIS |

### 方式一：本地离线整包部署（Windows）

1. 生成或获取完整的 Windows 本地离线部署包（包含桌面程序、Docker 镜像与 Playwright 运行时）。
2. 解压后保留目录结构，不要只复制单个可执行文件。
3. 在离线包目录运行 `.\start-offline.ps1`，脚本会导入镜像、启动本机 API 与 PostgreSQL、安装 Playwright 运行时并打开桌面。
4. 仅启动后端服务时可运行 `.\start-offline.ps1 -ServicesOnly`。
5. 首次启动后在登录页创建本地账号；账号和业务数据仅保存在本机。

### 方式二：从源码运行

```bash
git clone https://github.com/ShuaiLeiLu/DY_luckybag.git
cd DY_luckybag

# 1. 启动本地 Rust API 与 PostgreSQL（默认监听 127.0.0.1:8788）
docker compose up -d --build --wait

# 2. 添加 WASM 编译目标并构建原生桌面端
rustup target add wasm32-unknown-unknown
cargo build --release --locked -p zhisuan-desktop
```

构建完成后启动可执行文件：

- **Windows**：`.\target\release\zhisuan-desktop.exe`
- **Linux / macOS**：`./target/release/zhisuan-desktop`

> Linux 构建前需安装系统依赖：`sudo apt-get install -y libgtk-3-dev libwebkit2gtk-4.1-dev`。本地 API 可通过 `http://127.0.0.1:8788/health` 检查服务与数据库连接状态。

### 首次使用流程

1. 在登录页创建本地账号并登录。
2. 在任务面板中添加账号分组和浏览器窗口。
3. 使用 Playwright 时，在打开的 Chromium 窗口中完成抖音账号登录；使用 BitBrowser 时，先在设置中配置本地 API 地址与 Token。
4. 在模板页创建或调整福袋、红包模板（首次读取模板时会自动初始化内置模板）。
5. 在任务面板准备 CK 并启动直播间采集，采集完成后选择模板并开始任务。
6. 在统计页查看日报、中奖和礼物明细，在「设置 → 通知设置」中配置飞书机器人 Webhook。

## 构建与验证

### 统一验证（Docker 隔离环境，Windows PowerShell）

```powershell
.\scripts\verify.ps1
.\scripts\verify.ps1 -BuildApi
```

`verify.ps1` 会自动启动临时 PostgreSQL 容器，执行前端脚本检查、Rust/WASM 前端单元测试、桥接测试、`cargo fmt`、`cargo clippy`、API 集成测试与桌面测试；`-BuildApi` 额外构建 Rust API 镜像。

### 常用本地检查与打包命令

```bash
# 格式、静态检查与测试
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test -p zhisuan-desktop --all-targets --locked
rustc --edition=2024 --test frontend/rust-ui/src/lib.rs -o /tmp/workbench-ui-tests && /tmp/workbench-ui-tests
node --test backend/rust-desktop/tests/bridge.mjs frontend/rust-ui/tests/workbench.mjs

# 跨平台原生归档打包（Windows-x64 / macOS-arm64 / macOS-x64 / Linux-x64）
GITHUB_REPOSITORY=ShuaiLeiLu/DY_luckybag bash scripts/package-native.sh Linux-x64 dist v0.1.291
```

Windows 安装程序（NSIS）与本地离线包导出：

```powershell
cargo build --release --locked -p zhisuan-desktop
.\scripts\package-rust-desktop.ps1 -Executable .\target\release\zhisuan-desktop.exe
.\scripts\export-offline.ps1 `
  -ReleaseDirectory .\build\.qa\windows-amd64-rust-0.1.291 `
  -Destination .\build\.qa\offline-windows-amd64-rust-0.1.291
```

## 配置与数据

| 项目 | 默认位置或说明 |
| --- | --- |
| 本机 API | `http://127.0.0.1:8788`（健康检查：`/health`） |
| PostgreSQL 数据卷 | Compose 命名卷 `zhisuan-postgres` |
| Windows 本地数据目录 | `%LOCALAPPDATA%\ZhisuanLocal\`（含 `PlaywrightProfiles`、`PlaywrightRuntime\1.61.1`、`WebView2`） |
| macOS 本地数据目录 | `~/Library/Caches/ZhisuanLocal/` |
| Linux 本地数据目录 | `$XDG_CACHE_HOME/ZhisuanLocal/`（默认 `~/.cache/ZhisuanLocal/`） |
| 飞书通知 | 在「设置 → 通知设置」中保存 Webhook |
| 版本号同步 | 同步维护 `desktop.json`、`docker-compose.yml` 与 `CHANGELOG.md` |

## 项目状态与边界

- **Rust API**：已通过空库部署、重启、历史版本升级/回退演练及 PostgreSQL 集成测试。
- **Rust 桌面与前端 WASM**：旧 Go/MyGo 主路径已移除，Windows x64 与 Linux x64 已通过多轮本地回归、前端 WASM 测试与隔离浏览器夹具验证；全量源码收尾、全页 UI 逐项签收与 macOS 双架构真机验收按 [全 Rust 重构交接单](docs/rust-refactor-handoff.md) 持续推进。
- **纯 HTTP 采集与浏览器执行**：已完成 1:1 纯 HTTP 直播间采集、冷却去重、CK 管理与红包/福袋回执处理；真实账号与平台现场环境仍建议先在独立测试环境验收。
- **合规边界**：本项目不隶属于抖音或原软件服务方，不提供账号、邀请码、Cookie 或平台授权。

## 文档索引

| 文档 | 内容 |
| --- | --- |
| [更新日志](CHANGELOG.md) | 各版本更新重点与变更历史 |
| [全 Rust 重构 PRD 与 TDD](docs/rust-native-desktop.md) | 全 Rust 架构范围、迁移进展、包体实测与验收条件 |
| [全 Rust 重构交接单](docs/rust-refactor-handoff.md) | 源码收尾清单、四平台候选验证与签收标准 |
| [详细实现与验收记录](docs/DETAILED-NOTES.md) | 功能验证、边界条件、构建打包和部署细节 |
| [产品需求文档](docs/PRD.md) | 产品目标、角色、流程和验收要求 |
| [原版功能目录](docs/original-feature-catalog.md) | 原软件功能清单与对照信息 |
| [系统架构](docs/architecture/ARCHITECTURE.md) | 模块职责、依赖规则和技术栈 |
| [架构决策记录](docs/architecture/decisions/) | ADR-0001 至 ADR-0008 |
| [Windows 端交接](docs/windows-rust-handoff.md) | 真机构建、第三方服务验收与采集说明 |
| [最终验收清单](docs/final-acceptance-checklist.md) | 0.1.291 验收记录 |

## 参与贡献

1. Fork 仓库并从 `main` 创建功能分支。
2. 保持 `frontend -> rust-desktop -> rust-api -> PostgreSQL` 的依赖方向，不绕过 `invoke()` 直接访问 HTTP API。
3. 推荐使用约定式提交（如 `feat(desktop): ...`、`fix(collection): ...`），并在 [CHANGELOG.md](CHANGELOG.md) 的 `Unreleased` 区域补充用户可见变更，以便 Release 自动生成清晰的更新说明。
4. 提交前运行 `.\scripts\verify.ps1` 或对应平台的 Cargo / 前端测试。
5. 涉及界面变更时同步更新脱敏截图（禁止包含真实账号、Cookie、路径或房间号）。

## 许可证

仓库暂未附带 `LICENSE` 文件。使用、分发、商业授权或二次发布前，请先与仓库作者确认。

---

## Star History

以下是项目在 GitHub 上的 Star 增长趋势，图表由 Star History 实时生成。

如果图表未加载，可打开 [Star History 动态页面](https://star-history.com/#ShuaiLeiLu/DY_luckybag&Date) 查看。

<p align="center">
  <a href="https://star-history.com/#ShuaiLeiLu/DY_luckybag&Date">
    <picture>
      <source media="(prefers-color-scheme: dark)" srcset="https://api.star-history.com/svg?repos=ShuaiLeiLu/DY_luckybag&amp;type=Date&amp;theme=dark" />
      <source media="(prefers-color-scheme: light)" srcset="https://api.star-history.com/svg?repos=ShuaiLeiLu/DY_luckybag&amp;type=Date" />
      <img alt="GitHub Star History" src="https://api.star-history.com/svg?repos=ShuaiLeiLu/DY_luckybag&amp;type=Date" width="100%" />
    </picture>
  </a>
</p>
