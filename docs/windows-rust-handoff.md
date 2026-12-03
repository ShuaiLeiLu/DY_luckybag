# 智算 Rust 重构 Windows 端交接

从仓库 `main` 拉取源码，在 Windows x64 原生环境重新构建。Linux 本地编译和离线包产物已清理。

## 交付状态

本地回归通过 100 项 Rust API、175 项 Rust 桌面和 4 项前端桥接测试。桌面构建通过 93 项 Chromium 本地夹具测试。ARM64 与 AMD64 API 均通过空库启动、重启以及福袋和红包入库检查。Windows 真机、真实账号和第三方服务的验收由 Windows 接手方完成。

手工 CK 和 BitBrowser 的纯 HTTP 采集仍返回 `503`。这两条路径需要接通平台授权的采集接口。相关启动流程位于 `backend/rust-desktop/src/collection/job.rs`。现有生产发布流程仍使用 Go 构建入口，Rust 生产部署切换另行验证。

## 在 Windows 上构建

使用已安装 Rust、WebView2 Runtime 和 Docker Desktop 的 Windows x64 机器。Docker Desktop 使用 Linux 容器。打安装包时需要 PowerShell 7 和 NSIS。

```powershell
git pull --ff-only origin main
docker compose up -d --build --wait
cargo build --release --locked -p zhisuan-desktop
.\scripts\package-rust-desktop.ps1 -Executable .\target\release\zhisuan-desktop.exe
```

在独立空 PostgreSQL 库上验证注册、登录和三套内置模板。安装和升级由 Windows 接手方确认。Playwright 运行时准备和离线包导出见 [README](../README.md#rust-桌面构建与验收)。

## 真机与第三方验收

1. 验证 WebView2 登录页、原生桥接、重载和窗口尺寸。最小化后再启动应用，确认已有窗口恢复置前并继续工作。
2. 使用已获准的测试账号核对 BitBrowser 连接、目录同步、窗口操作、异常及离线处理。通过测试接收方核对飞书通知和日报。
3. 接通授权采集接口后，分别验证手工 CK 和 BitBrowser 采集。检查福袋和红包入库、跨轮去重、停止后迟到数据以及分房与回执。账号凭据在应用内输入，验收记录使用脱敏日志。

在交互式 Windows 桌面会话运行原生测试。

```powershell
cargo test --locked -p zhisuan-desktop --bin zhisuan-desktop instance::tests:: -- --test-threads 1
cargo test --locked -p zhisuan-desktop --bin zhisuan-desktop native::tests:: -- --include-ignored --test-threads 1
```

记录提交 ID、Windows 和 WebView2 版本、验收结果和日志位置。将当前 `503` 记为实现待完成。
