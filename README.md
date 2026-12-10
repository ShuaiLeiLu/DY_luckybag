<div align="center">

# 智算本地工作台

**面向抖音直播福袋与红包场景的 Windows 本地任务工作台**

[![GitHub Stars](https://img.shields.io/github/stars/ShuaiLeiLu/DY_luckybag?style=flat-square&logo=github&label=Stars)](https://github.com/ShuaiLeiLu/DY_luckybag/stargazers)
[![GitHub Forks](https://img.shields.io/github/forks/ShuaiLeiLu/DY_luckybag?style=flat-square&logo=github&label=Forks)](https://github.com/ShuaiLeiLu/DY_luckybag/forks)
[![Last Commit](https://img.shields.io/github/last-commit/ShuaiLeiLu/DY_luckybag?style=flat-square&logo=git&label=Last%20Commit)](https://github.com/ShuaiLeiLu/DY_luckybag/commits/main)
[![Issues](https://img.shields.io/github/issues/ShuaiLeiLu/DY_luckybag?style=flat-square&logo=github&label=Issues)](https://github.com/ShuaiLeiLu/DY_luckybag/issues)

[![Windows](https://img.shields.io/badge/Windows-10%2F11%20x64-0078D4?style=flat-square&logo=windows)](https://github.com/ShuaiLeiLu/DY_luckybag)
[![Rust](https://img.shields.io/badge/Rust-edition%202024-000000?style=flat-square&logo=rust)](https://github.com/ShuaiLeiLu/DY_luckybag)
[![PostgreSQL](https://img.shields.io/badge/PostgreSQL-16-4169E1?style=flat-square&logo=postgresql)](https://github.com/ShuaiLeiLu/DY_luckybag)
[![Playwright](https://img.shields.io/badge/Playwright-Chromium%201.61.1-2EAD33?style=flat-square&logo=playwright)](https://github.com/ShuaiLeiLu/DY_luckybag)

本地账号 · 模板化任务 · 浏览器自动化 · 定时调度 · 数据统计 · 飞书通知

[功能特性](#功能特性) · [界面预览](#界面预览) · [快速开始](#快速开始) · [系统架构](#系统架构) · [项目状态](#项目状态与边界) · [Star History](#star-history)

</div>

> 截图中的账号、分组和任务数据均为演示数据。账号名、分组名、有效期等信息已做脱敏处理。

<p align="center">
  <img src="docs/images/workbench.png" alt="智算本地工作台 - 任务面板" width="100%" />
</p>

<p align="center">
  <sub>任务面板：账号分组、直播间采集、模板分配、批量启停与实时汇总</sub>
</p>

## 项目简介

智算本地工作台是一个面向 Windows x64 的本地桌面任务工作台，用于组织抖音直播间中的福袋、红包任务。项目将界面、任务执行、浏览器自动化和数据持久化拆分到明确的模块中，通过本机 HTTP API 与 PostgreSQL 协调运行。

桌面端基于 Rust、Tao/Wry 和 WebView2，前端静态资源在编译时嵌入可执行文件。Rust API 负责账号、模板、计划、采集房间、历史记录和直播任务状态，PostgreSQL 保存业务数据。Playwright Chromium 与 BitBrowser Local API 用于浏览器窗口和直播页面的受控操作。

项目默认仅使用本机账号和本机数据库，不访问原厂远程账户、业务或更新服务。本地账号独立于原软件账号；任务调度和浏览器控制在本机执行，直播页面操作仍需要联网。

## 功能特性

| 模块 | 主要能力 |
| --- | --- |
| 任务面板 | 账号分组、窗口加载与排列、模板分配、单窗/批量启停、运行状态与任务汇总 |
| 任务模板 | 福袋、红包模板创建与编辑，筛选条件、消耗上限、轮次限制、休息策略和临时任务 |
| 直播间采集 | 采集线程数配置、直播活动扫描、活动去重、CK 管理、采集状态与停止控制 |
| 浏览器执行 | Playwright Chromium 持久化资料、BitBrowser Local API、任务标签页和账号掉线检测 |
| 定时调度 | 按北京时间配置分组任务，支持启停、编辑、删除和运行记录 |
| 自动化流程 | 分房、进房、开奖等待、连续任务、休息切换、异常检测和回执记录 |
| 数据统计 | 按日期、分组和账号汇总参与、中奖、钻石、礼物及净收益 |
| 通知能力 | 飞书机器人 Webhook、中奖提醒、日报、账号掉线和验证码提醒 |
| 本地优先 | 本地账号、bcrypt 密码、桌面会话、PostgreSQL 命名卷和本机 API |

更细的已验证行为、边界条件和验收记录见 [详细实现与验收记录](docs/DETAILED-NOTES.md)。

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
| 桌面壳 | Rust 2024、Tao、Wry、WebView2 |
| 前端 | HTML、CSS、Rust/WASM 与迁移中的 JavaScript 组件 |
| 本机 API | Rust、Axum 0.8、SQLx |
| 数据库 | PostgreSQL 16 |
| 浏览器自动化 | Playwright Chromium 1.61.1、BitBrowser Local API |
| 部署与打包 | Cargo、Docker Compose、PowerShell、NSIS |

## 系统架构

```mermaid
flowchart LR
    UI[frontend/web] -->|invoke / Workspace.*| DESKTOP[Rust Desktop<br/>WebView2]
    DESKTOP -->|127.0.0.1:8788| API[Rust API<br/>Axum]
    API --> DB[(PostgreSQL 16)]
    API --> FEISHU[飞书 Webhook]
    DESKTOP --> PLAYWRIGHT[Playwright Chromium]
    DESKTOP --> BITBROWSER[BitBrowser Local API]
    PLAYWRIGHT --> LIVE[抖音直播页面]
```

核心依赖方向固定为：

```text
frontend -> desktop -> api -> PostgreSQL
desktop -> Playwright / BitBrowser -> 直播页面
```

- `frontend/web/` 只负责界面和视图状态，所有能力通过 `invoke(action, payload)` 进入桌面绑定。
- `backend/rust-desktop/` 负责 WebView2 宿主、本机会话、任务执行、Playwright 和本机 API 代理。
- `backend/rust-api/` 管理 PostgreSQL schema、模板、计划、历史、采集房间和直播任务。
- 桌面与 API 通过 `127.0.0.1:8788` 通信，API 不直接暴露到公网。

## 目录结构

```text
DY_luckybag/
├─ frontend/
│  ├─ rust-ui/                # 编译为 WebAssembly 的前端规则
│  └─ web/                    # HTML、CSS、JavaScript 界面
├─ backend/
│  ├─ rust-desktop/           # Rust 桌面宿主、WebView2 桥接、任务执行
│  └─ rust-api/               # Rust API、PostgreSQL 迁移和容器镜像
├─ docs/
│  ├─ images/                 # README 截图
│  ├─ architecture/           # 架构地图、ADR、状态与任务说明
│  ├─ PRD.md                  # 产品需求文档
│  └─ DETAILED-NOTES.md       # 详细实现、验证和部署记录
├─ scripts/                   # 构建、验证、打包和离线导出脚本
├─ deploy/                    # 生产 Compose 与 Caddy 配置
├─ docker-compose.yml         # 本地 API 与 PostgreSQL
├─ desktop.json                  # 桌面应用与版本配置
└─ Cargo.toml                 # Rust workspace
```

## 快速开始

### 环境要求

- Windows 10/11 x64
- Microsoft Edge WebView2 Runtime
- Docker Desktop，使用 Linux 容器
- Rust stable，支持 edition 2024；仅从源码构建时需要
- PowerShell 7 和 NSIS；仅生成安装包时需要

### 生产客户端下载

每次合入 `main` 后，[GitHub Releases](https://github.com/ShuaiLeiLu/DY_luckybag/releases) 会发布连接生产 API 的客户端，并附带本次更新内容：

| 平台 | 文件 |
|---|---|
| Windows 10/11 x64 | `Zhisuan-<版本>-Windows-x64.zip` |
| macOS Apple 芯片 | `Zhisuan-<版本>-macOS-arm64.zip` |
| macOS Intel | `Zhisuan-<版本>-macOS-x64.zip` |
| Linux x64 | `Zhisuan-<版本>-Linux-x64.tar.gz` |

当前构建方案默认生成轻量包，首次使用 Playwright 时按需准备运行时。同平台文件名含 -bundled 的包随附运行时；各平台安装说明见 Release 页面。手动运行 `Production release` 工作流时可填写“更新重点”，它会写在自动生成的提交记录之前。

### 方式一：使用离线包

1. 从 [GitHub Releases](https://github.com/ShuaiLeiLu/DY_luckybag/releases) 下载完整的 Windows 离线包。
2. 解压后保留目录结构，不要只复制单个可执行文件。
3. 在离线包目录运行 `start-offline.ps1`，脚本会导入镜像、启动 API 和 PostgreSQL、安装 Playwright 运行时并打开桌面。
4. 仅启动服务时可运行 `start-offline.ps1 -ServicesOnly`。
5. 首次启动后在登录页创建本地账号；账号和业务数据仅保存在本机。

### 方式二：从源码运行

```powershell
git clone https://github.com/ShuaiLeiLu/DY_luckybag.git
Set-Location DY_luckybag

docker compose up -d --build --wait
rustup target add wasm32-unknown-unknown
cargo build --release --locked -p zhisuan-desktop
.\target\release\zhisuan-desktop.exe
```

本地 API 默认监听 `http://127.0.0.1:8788`，可通过 `/health` 检查数据库连接。

### 首次使用

1. 在登录页创建本地账号并登录。
2. 在任务面板中添加账号分组和浏览器窗口。
3. 使用 Playwright 时，在打开的 Chromium 窗口中完成对应账号登录；使用 BitBrowser 时，先配置本地 API 地址和 Token。
4. 创建或调整福袋、红包模板；首次读取模板时会生成三套内置模板。
5. 先准备并启动直播间采集，采集成功后再选择模板并开始任务。
6. 在统计页查看参与、中奖、钻石和礼物记录，在通知设置中配置飞书机器人。

## 构建与验证

统一验证入口：

```powershell
.\scripts\verify.ps1
.\scripts\verify.ps1 -BuildApi
```

`verify.ps1` 会运行 Rust 格式检查、Clippy、API 集成测试、桌面测试和前端脚本检查；`-BuildApi` 额外构建 Rust API 镜像。

### Rust 桌面构建与验收

```powershell
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test -p zhisuan-desktop --all-targets --locked

cargo build --release --locked -p zhisuan-desktop
.\scripts\package-rust-desktop.ps1 -Executable .\target\release\zhisuan-desktop.exe
```

导出离线包：

```powershell
.\scripts\export-offline.ps1 `
  -ReleaseDirectory .\build\.qa\windows-amd64-rust-0.1.291 `
  -Destination .\build\.qa\offline-windows-amd64-rust-0.1.291
```

Windows 真机、第三方浏览器和真实平台回执的验收步骤见 [Windows 端交接](docs/windows-rust-handoff.md)。

## 配置与数据

| 项目 | 默认位置或说明 |
| --- | --- |
| 本机 API | `http://127.0.0.1:8788` |
| 健康检查 | `http://127.0.0.1:8788/health` |
| PostgreSQL | Compose 命名卷 `zhisuan-postgres` |
| Playwright 资料 | `%LOCALAPPDATA%\ZhisuanLocal\PlaywrightProfiles` |
| Playwright 运行时 | `%LOCALAPPDATA%\ZhisuanLocal\PlaywrightRuntime\1.61.1` |
| 飞书通知 | 在「诊断设置 → 通知设置」中保存 Webhook |
| 版本号 | 同步维护 `desktop.json` 与 `docker-compose.yml` |

## 项目状态与边界

- Rust API 已通过空库部署、重启、迁移和 PostgreSQL 集成验证。
- Rust 桌面已通过本地回归、前端桥接和 Chromium 隔离夹具测试。
- 手工 CK 和 BitBrowser 的纯 HTTP 采集路径仍返回 `503`，需要接入平台授权采集接口后才能进行现场验收。
- 真实账号、平台扣费、参与回执和开奖回执仍需在独立 Windows 测试环境中验证。
- 仓库中的发布工作流已改用 Cargo 打包桌面端。各平台的验收状态见全 Rust 重构 PRD。
- 本项目不隶属于抖音或原软件服务方，不提供账号、邀请码、Cookie 或平台授权。

## 文档

| 文档 | 内容 |
| --- | --- |
| [详细实现与验收记录](docs/DETAILED-NOTES.md) | 功能验证、边界条件、构建打包和部署细节 |
| [产品需求文档](docs/PRD.md) | 产品目标、角色、流程和验收要求 |
| [全 Rust 重构 PRD 与 TDD](docs/rust-native-desktop.md) | 产品范围、迁移顺序、体积口径和发布条件 |
| [原版功能目录](docs/original-feature-catalog.md) | 原软件功能清单与对照信息 |
| [系统架构](docs/architecture/ARCHITECTURE.md) | 模块职责、依赖规则和技术栈 |
| [架构决策记录](docs/architecture/decisions/) | ADR-0001 至 ADR-0008 |
| [Windows 端交接](docs/windows-rust-handoff.md) | 真机构建、第三方服务验收和采集交接 |
| [最终验收清单](docs/final-acceptance-checklist.md) | 0.1.291 验收记录 |

## 参与贡献

1. Fork 仓库并从 `main` 创建功能分支。
2. 保持 `frontend -> desktop -> api -> PostgreSQL` 的依赖方向，不绕过 `invoke()` 直接访问 HTTP API。
3. 提交前运行 `.\scripts\verify.ps1`。
4. 涉及界面变更时同步更新截图；截图只使用演示数据，并对账号、分组、Cookie、路径、房间号等信息脱敏。
5. 在 Issue 或 Pull Request 中说明变更范围、验证方式和已知限制。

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
