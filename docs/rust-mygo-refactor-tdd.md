# Rust 后端与 MyGo 桌面重构 TDD 任务表

> 历史方案。当前实施依据为 [全 Rust 重构 PRD 与 TDD](rust-native-desktop.md)。

配套 [重构 PRD](rust-mygo-refactor-prd.md)。负责人按角色分工，合并顺序由依赖决定。功能迁移以一个能从候选包入口跑通的用户场景为提交单位。

## 2026-12-09 候选版验收记录

正式对照为 `prod-8`（`393b2283`），工作树起点为 `84c92d72` 加当时未提交的改动。起点补丁的 SHA-256 为 `110cca5bad8faa620ca1e8bd72cfab74d57474c463c4ae2e5caf1b55aef92ddf`。本轮交付为候选版，生产切换仍待平台和业务签收。

| 任务 | 已有证据 | 尚待签收 |
| --- | --- | --- |
| T01 | 下载并校验了正式发布的 Windows ZIP。原工作树有 36 个公开绑定，正式版还有旧密码恢复入口，取并集为 **37 个**。候选壳测试逐个核对名称和参数数量，Rust 测试核对 27 个 action 的路由。 | 正式版仅有 Windows 资产，其他平台须用源码对照。继续逐项核对原 PRD 的业务副作用。 |
| T02、T03 | Windows 与 Linux 运行独立 Rust 进程并测试 stdio 调用。覆盖并发回包、原始 JSON 整数、页面作废、进程异常和退出。Windows UI 实测第二次启动返回已有窗口、子进程 PID 唯一、关窗后 Rust 进程退出。 | 其他平台的窗口激活、置顶、右键交互、异常退出后的人工恢复。 |
| T04 | Windows 轻量包和含运行时包均在隔离 PostgreSQL 上完成注册、登录、三套模板展示、新建、复制、删除、修订冲突，以及旧格式 DPAPI 登录信息恢复。 | 完整账号操作、历史数据集以及其他平台的页面验收。 |
| T05 | Windows 冷启动和登录未创建浏览器运行时目录。含运行时包在仅有不可用下载地址的情况下，用随包归档安装驱动和 Chromium 并打开测试页面。夹具覆盖传输中断后重试、哈希不符、零字节缓存修复、并发安装及复用。 | 发布地址上的首次下载、中断后重试、完整安装占用，以及其他平台现场结果。 |
| T06–T09 | Windows 实际候选包从页面绑定模板、启动和停止隔离任务，测试直接查询 PostgreSQL 确认该窗口恰有一条已停止的任务。单独运行全部 68 项浏览器/Node 夹具，通过本地 Chromium、外部浏览器连接、采集、任务、调度和回执回归。Windows 常规 Rust 库测试 167 项通过。Rust API 在隔离 PostgreSQL 的 72 项集成测试通过。 | 按原历史清单复核真实浏览器账号、同场回执、余额与库存对账、定时派发和飞书收件。 |
| T10 | 在同一隔离 PostgreSQL 库依次运行正式版 Go API、按生产 Dockerfile 构建的 Rust API、再切回旧 API。两版均可读取账号、会话、窗口、计划、日报、模板和偏好，旧版能读回新版修改。Windows NSIS 安装文件清单含壳和 Rust 进程。完整离线介质已导出并逐文件校验；在隔离 Compose 副本上从介质导入镜像，使用仅内部网络运行 `-ServicesOnly`、注册并读取三个模板。 | 真实旧数据样本、安装器原地升级/卸载，以及一台全新 Windows 机器的完整离线安装。 |
| T11 | Windows 与 Linux x64 各生成轻量包和含运行时包。修复了 Linux 上加载 `/index.html` 重定向导致的白屏。在 Debian 12 的隔离图形会话中，解压包实际渲染登录页，键盘登录后数据库出现一个会话和三个内置模板。Linux 含运行时包另通过了禁外网冷缓存安装、本地 Chromium 打开及二次缓存复用。macOS 两种架构已交叉编译 Go 壳。 | macOS 仍需原生 Rust 构建、应用签名和窗口验收。四平台最终资产与逐项业务证据齐备后统一切换，随后移除旧业务执行器和旧窗口入口。 |

### Windows 体积对照

压缩大小与解包文件长度均以字节计。源码对照和两个候选包使用相同 ZIP 压缩方式，浏览器与驱动的内容取自已校验的正式包。

| 资产 | 下载字节 | 解包文件字节 |
| --- | ---: | ---: |
| 正式发布的 `prod-8` Windows 包 | 237,408,034 | 559,783,348 |
| 同一工作树，Go 业务入口加传统运行时目录 | 244,042,452 | 559,910,496 |
| MyGo + Rust 本地轻量候选 | 8,559,820 | 20,480,512 |
| MyGo + Rust 本地含运行时候选 | 239,648,714 | 251,936,192 |

默认包相对同工作树对照减少 **96.49%**。含运行时包比 `prod-8` 大约 2.24 MB。驱动归档为 37,429,652 字节，Chromium 等浏览器文件归档为 194,026,028 字节。完整包保留两个压缩归档，首次展开到缓存还需写入约 545 MB 文件。因此解包列不能充当最终磁盘占用。BitBrowser 的目录查询和独立打开页面可直接访问 Local API，依赖 CDP 的操作仍需要 Playwright 驱动。原始量测、测试日志和起点补丁保存在本机 `build/.qa/rust-mygo-baseline/`。

### Linux 体积对照与使用条件

| Linux x64 资产 | 下载字节 | 解包文件字节 |
| --- | ---: | ---: |
| 同一工作树的 Go 客户端及完整运行时 | 226,124,063 | 552,484,149 |
| MyGo + Rust 本地轻量候选 | 8,366,318 | 20,405,687 |
| MyGo + Rust 本地含运行时候选 | 227,379,262 | 240,710,635 |

Linux 轻量包相对源码对照减少 **96.30%**。两平台的含运行时包都把驱动和浏览器分开保存；默认下载体积的收益取决于用户是否需要浏览器。Linux 使用系统 GTK 3 和 WebKitGTK 4.1。运行 Chromium 还需对应系统库，本次 Debian 验收包括 NSS 和 NSPR。

本地交付的四个压缩包连接 `127.0.0.1:8788`。轻量包可直接使用已有兼容缓存；若首次使用浏览器，可选同平台含运行时包，或将其中两个带 SHA-256 的运行时归档放在 Rust 可执行文件旁。CI 生产候选按版本固定 HTTPS 地址。正式分发前还需上传对应归档并从发布地址验收首次下载。Windows 完整离线介质另含 Rust API 和 PostgreSQL 镜像。

### 重跑候选包验证

1. 在目标平台执行 `cargo build --release --locked -p zhisuan-desktop --no-default-features --bin zhisuan-service`。本地包默认连接回环端口 8788。UI 验收时设置构建变量 `ZHISUAN_API_ORIGIN=http://127.0.0.1:38788`，测试脚本只接受独立回环端口。
2. 执行 `node scripts/mygo-candidate.mjs windows/amd64 build/candidate`。脚本将 Rust 可执行文件交给 MyGo 的资源打包机制，Windows 主程序与子进程位于同一目录，macOS 位于同一应用内。可在输出目录参数后显式传入 Rust 可执行文件，以及与编译期 SHA-256 对应的两个运行时归档。下载地址、哈希和各平台构建命令见[候选构建工作流](../.github/workflows/rust-mygo-candidate.yml)。
3. Windows 准备测试用轻量包、含运行时包和当前 Rust API 镜像后，运行 `./scripts/check-windows-candidate.ps1 -LightDirectory <轻量包目录> -BundledDirectory <含运行时包目录> -ApiImage <测试镜像>`。脚本创建独立数据库、测试账号与临时窗口，并在结束后移除测试容器和卷。测试用户无需提供账号或 Cookie。
4. Windows 本机离线导出使用连接 8788 的本地构建。用 `scripts/package-rust-desktop.ps1` 同时传入 `-Executable` 和 `-ServiceExecutable` 生成安装包，再用 `scripts/export-offline.ps1 -ReleaseDirectory <产物目录>` 导出完整介质。生产 API 包和独立测试端口包会被离线导出入口拒绝。
5. 两版 API 镜像准备好后，运行 `./scripts/check-api-upgrade.ps1 -PreviousImage <prod-8 镜像> -CandidateImage <Rust 镜像>`。脚本对临时数据库执行旧版写入、新版读取和修改、旧版读回，保留用户正在运行的 PostgreSQL。

## 执行顺序与交付证据

每个任务先在旧版跑出期望行为，再添加能在候选实现上暴露缺口的失败测试（Red），提交最小实现使其通过（Green），最后整理重复代码并重跑相关回归（Refactor）。已通过的既有实现直接纳入回归，避免人为破坏实现制造红灯。任务记录包含用例 ID、版本、平台、输入夹具、失败断言、通过记录和产物位置。

| 任务 / 牵头 | 依赖 | 先写的失败断言 | 通过条件与回归入口 |
| --- | --- | --- | --- |
| T01 固定基线 / QA、发布 | 起点 | 在测试副本去掉一个桥接方法、一条 action 或一个后台计划用例，完整性检查应逐项报缺。 | 固定上一正式发布 tag、当前工作树快照（含未提交差异摘要）、四平台旧资产摘要。按下节建立逐项清单，跑旧包记录真实结果及既有失败。按 PRD 体积口径生成对照包，记录 release 配置及每平台预算。 |
| T02 无窗口 Rust 入口 / Rust | T01 | 合成壳启动进程，在慢请求后发快请求并取消前者；验证响应归属、非法参数、EOF 及待处理请求收尾。 | Rust 库可由独立进程调用，协议有版本及请求 ID；覆盖分段输入、并发、断管和协议版本不匹配。退出后本次进程释放资源；正式目标不链接 Tao/Wry。 |
| T03 MyGo 壳与生命周期 / 桌面 | T02 | 打包运行，旧页面请求跨重载迟到、第二次启动、子进程意外退出时，断言页面不会串回包、重复执行或无限等待。 | 系统 WebView 正常加载四个主入口；二次启动聚焦原窗，置顶可恢复，外部页面不能调用本地桥；同一实例只有一个后端。覆盖退出、未完成写操作、错误提示和手动恢复。复用 JS 桥测及原生真机用例。 |
| T04 登录到模板 / Rust、前端 | T03 | 从实际登录页输入测试凭据后读取模板。切账号时插入旧请求迟到响应，制造同名、删除、保存修订冲突与网络错误。 | 逐项跑 PRD-01/02/03/22，校验页面选择、草稿、运行快照和服务端写入。生产构建使用指定 API，本地构建使用本机 API，配置缺失有明确错误。Windows 候选包完成首个纵向切片。 |
| T05 运行时与分包 / 发布、Rust | T01（可与 T02 并行），联调需 T03 | 扫描轻量包清单；空缓存离线打开主界面；首次主动使用时模拟中断、错架构、校验失败、缓存损坏、两个并发安装。 | 轻量包按需安装成功后完成一次浏览器操作；已有有效缓存和 BitBrowser 独立路径零下载。含运行时包在断网环境从本地介质启动浏览器。首次下载失败后可重试且不污染原缓存或用户资料。输出分项字节数。 |
| T06 浏览器与窗口 / 桌面、Rust | T04、T05 | 用旧用户资料和两类浏览器跑连接检测、分组同步、打开/删除任务窗口、排列、掉线与恢复；注入连接失败。 | 新旧窗口 ID、配置、错误和实际窗口状态一致。BitBrowser/兼容 Local API 在授权测试环境验证，Playwright 使用隔离资料目录，关闭任务不误关其他窗口。 |
| T07 采集与分房 / Rust、QA | T06 | 对手工 CK 和分组来源分别回放空 CK、拒绝确认、两类活动、过期、重复、取消后迟到数据及无候选分房。 | 从工具条和任务启动入口覆盖范围、并发、在线人数和批量上传；核对实际入库、去重、窗口与活动归属。分开记录授权现场结果及历史缺口。复用 collection、room_assignment 测试。 |
| T08 执行器与定时 / Rust、QA | T07 | 模拟多批并发、单窗/选中/全部停止、任务重启、重复回执、跨日派发、账号异常和余额不足。 | 核对 PRD-08 至 PRD-17 对应行。逐类活动记录加入、开奖、金额、终态、关窗和通知，数据库幂等；同一计划窗口只派发一次。复用 tasks、schedule_workers、task_updates 和原 Go 回执夹具。 |
| T09 报表、背包和设置 / Rust、前端 | T04、T06，最终联调需 T08 | 以同一套历史数据比较日界、零值、缺值、账号隔离；模拟背包清理仅部分成功、通知失败及偏好重载。 | 四个主入口走实际桥接。逐项对齐历史/日报/礼物、钱包与库存、飞书、诊断、校时、声音、自动排列和原有兼容返回值；对账覆盖 DB、页面和测试接收方。 |
| T10 升级、离线与回退 / 发布、QA | T04、T05，完整回归需 T06–T09 | 在旧数据副本上升级并重复启动，再切回旧包；清空缓存并封禁外网运行 Windows 离线脚本及仅服务模式。 | 核对旧登录资料（按系统原能力）、配置、浏览器资料、账号绑定、模板修订、计划、历史和 PostgreSQL 卷。重复升级不重复导入，回退可读；便携、安装、离线介质各留记录。 |
| T11 多平台候选发布 / 发布、QA | T01–T10 | 故意移除 Rust 子进程文件、换入错误架构、重复携带浏览器或移除某项功能的验收记录，发布检查必须失败。 | 四个原生平台各自产出轻量/含运行时包，在干净环境运行打包后的入口并走功能矩阵；Windows 额外验证完整离线部署。上传体积报表、校验值、逐项差异、现场证据、回退记录。候选包构建前移除旧业务依赖，旧版保留为对照和回滚资产。只推广已在四个平台签收的同一批候选产物。 |

## T01 的覆盖清单

每个用例至少记录以下列。一个桥接方法可以对应多行，例如同一方法在 Playwright 与 BitBrowser 上的行为不同。旧版成功、新包失败或待验的行直接阻断切换。旧版及新包都受外部条件限制的行要附历史编号、复现条件和待验负责人，禁止勾选为功能通过。

| 用例 ID | 原需求 / 场景 | 平台 / 部署模式 | 入口、输入与预期副作用 | 旧版结果 | 新包结果 | 证据 | 对应任务 |
| --- | --- | --- | --- | --- | --- | --- | --- |
| AUTH-01 | PRD-01/02，空库首次登录读取模板 | Windows x64 / 本地 | 从登录页注册登录，读到三套内置模板，再打开一次数量仍为三 | 待采集 | 待执行 | 记录页面、API 与模板行数 | T04 |
| COL-01 | PRD-06/07，停止后收到上一轮响应 | Windows x64 / 测试库 | 开始采集、停止、投递旧响应，旧响应不能计入新一轮 | 待采集 | 待执行 | 记录轮次、状态与数据库变化 | T07 |

初始盘点以当前工作树为准，T01 需对两个版本分别取集合并做差集检查。以下 36 个公开方法均带有 `Workspace.` 前缀。按名字核对完成后，仍需验证参数、返回形状及副作用。

| 覆盖范围 | 方法 |
| --- | --- |
| 通用请求与壳交互 | Request、WindowAlwaysOnTop、SetWindowAlwaysOnTop、ShowContextMenu |
| 窗口与浏览器 | CheckBrowserRuntime、CheckBrowserApiStatus、SyncBrowserCatalog、ClearExceptionTags、ArrangeAccountWindows、SetWindowAutoArrangeConfig、RemoveTaskWindows、OpenAccountBrowser、OpenAccountPage、OpenAccountRoom |
| 采集 | LotteryCollectionStatus、StartLotteryCollection、StopLotteryCollection、CheckLotteryCookies、ImportCollectionCookiesFromGroups、SetLotteryCollectionThreadCount、SetLotteryCollectionScope、SetScheduledCollectionCookies、TakeAutoImportedCollectionCookies |
| 执行与并发 | LiveLotteryRunStatus、StartBoundLiveTasks、StartLiveTasksUsingGroupCollection、StopLiveLotteryTask、StopSelectedLiveLotteryTasks、StopAllLiveLotteryTasks、LiveTaskConcurrency、SetLiveTaskConcurrency |
| 钱包周边与通用能力 | ReadAccountBackpack、ClearBackpackGifts、GetGiftImages、CheckBeijingTime、GetAd |

对 `Request` 逐个枚举 [Go action 表](../backend/desktop/routes.go) 与 [Rust action 表](../backend/rust-desktop/src/routes.rs) 的 27 项，逐一验证 action、路由、DTO、鉴权、错误码及 retryable。加入空值、大整数 ID、超限输入、会话失效和修改后重读。枚举全部前端 JS 调用点、服务端路由和后台调度事件，补齐间接或纯后台入口。置顶和右键菜单单独从壳验证。每项历史产品条目也须落到用例或既有差距，即使没有对应按钮。

## 开发与发布验证入口

- 日常回归使用 [verify.ps1](../scripts/verify.ps1)，包含 Go 契约、Rust API 与独立 PostgreSQL、桌面测试和前端 JS。CI 必须提供 Node 并确认 JS 测试实际执行。
- 在已配置浏览器夹具的机器运行 `./scripts/verify.ps1 -Browser -BuildApi`；另跑新增的 stdio 协议、MyGo 原生启动、包清单与升级测试。协议测试替身不能充当候选包冒烟结果。
- 发布复核按 [历史验收清单](final-acceptance-checklist.md) 和 [Windows 真机步骤](windows-rust-handoff.md) 回看全部待验项。平台标签为 Windows x64、macOS arm64、macOS x64、Linux x64；每条证据带提交、资产摘要及运行环境。标注外部服务不可用、跳过、仅夹具或真机通过。
