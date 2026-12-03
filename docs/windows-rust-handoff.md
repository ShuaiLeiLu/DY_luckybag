# 智算 Rust 重构 Windows 端交接

从仓库 `main` 拉取源码，在 Windows x64 原生环境重新构建。Linux 本地编译和离线包产物已清理。

## 交付状态

本地回归通过 100 项 Rust API、175 项 Rust 桌面和 4 项前端桥接测试。桌面构建通过 93 项 Chromium 本地夹具测试。ARM64 与 AMD64 API 均通过空库启动、重启以及福袋和红包入库检查。Windows 真机、真实账号和第三方服务的验收由 Windows 接手方完成。

手工 CK 和 BitBrowser 的纯 HTTP 采集仍返回 `503`。这两条路径需要接通平台授权的采集接口。相关启动流程位于 `backend/rust-desktop/src/collection/job.rs`。现有生产发布流程仍使用 Go 构建入口，Rust 生产部署切换另行验证。

## 在 Windows 上构建

使用已安装 Rust、WebView2 Runtime 和 Docker Desktop 的 Windows x64 机器。Docker Desktop 使用 Linux 容器。打安装包时需要 PowerShell 7 和 NSIS。

```powershell
git pull --ff-only origin main
cargo build --release --locked -p zhisuan-desktop
.\scripts\package-rust-desktop.ps1 -Executable .\target\release\zhisuan-desktop.exe
```

在独立空 PostgreSQL 库上验证注册、登录和三套内置模板。仓库默认 Compose 配置使用固定容器名和持久卷。验收时为 PostgreSQL 和 API 使用独立容器，并为 PostgreSQL 新建数据卷。桌面连接本机的 `127.0.0.1:8788`，该端口应由本次验收 API 提供。启动 API 前先确认测试库的 `public` schema 中有 0 张表，健康检查通过后再验证首次迁移。安装和升级由 Windows 接手方确认。Playwright 运行时准备和离线包导出见 [README](../README.md#rust-桌面构建与验收)。

## 真机与第三方验收

1. 验证 WebView2 登录页、原生桥接、重载和窗口尺寸。最小化后再启动应用，确认已有窗口恢复置前并继续工作。
2. 使用已获准的测试账号核对 BitBrowser 连接、目录同步、窗口操作、异常及离线处理。使用本机智纹时，在智算的浏览器配置中明确保存 `127.0.0.1` 和 `54545`。如果该端口的 `/health` 返回 `fingerbox-desktop-local-api`，请先在智纹桌面登录，智算配置的 Token 可以留空，桌面 Local API 会复用登录会话。直连需要鉴权的独立后端时，填写对应的 Local API Token。工作台按原版流程同步已分组的窗口。需要在工作台使用智纹总目录里的未分组窗口时，先在智纹为它指定分组。选用测试窗口核对打开、排列、关闭和离线提示。通过测试接收方核对飞书通知和日报。
3. 接通授权采集接口后，分别验证手工 CK 和 BitBrowser 采集。检查福袋和红包入库、跨轮去重、停止后迟到数据以及分房与回执。账号凭据在应用内输入，验收记录使用脱敏日志。

在交互式 Windows 桌面会话运行原生测试。WebView2 用例各在独立测试进程运行。隔离启动桌面时，使用较短的临时目录，确保完整的 MyGo socket 路径少于 100 字节。

```powershell
cargo test --locked -p zhisuan-desktop --bin zhisuan-desktop instance::tests:: -- --test-threads 1
$tests = cargo test --locked -p zhisuan-desktop --bin zhisuan-desktop -- --list |
    Select-String '^native::tests::(\w+): test$'
foreach ($test in $tests) {
    $name = $test.Matches[0].Groups[1].Value
    cargo test --locked -p zhisuan-desktop --bin zhisuan-desktop "native::tests::$name" -- --exact --include-ignored
    if ($LASTEXITCODE -ne 0) { throw "原生验收失败：$name" }
}
```

记录提交 ID、Windows 和 WebView2 版本、验收结果和日志位置。将当前 `503` 记为实现待完成。

## 采集交接

原 Go 桌面在 `backend/desktop/collection_http_worker.go` 和 `backend/desktop/collection_group_job.go` 组织两条纯 HTTP 路径。手工 CK 来自工具条。分组路径先读取用户选择的浏览器窗口。两条路径先取得房间列表及活动类型，由本机服务按账号和活动类型查重，再并发读取福袋和红包详情，最后将符合有效期的活动批量写入本机 API。停止信号随请求和上传队列传递。工作台收到采集启动成功回包后才启动直播任务。采集上传回执和后续参与、开奖的实际平台回执分别核对。

接入平台授权接口后，使用测试库按两条来源分别核对入库、跨轮去重、停止后的迟到响应以及同场参与和开奖回执。
