# 启航本地工作台 · 0.1.291 最终验收清单

日期：2026-11-30（2026-12-01 E294–E299 证据补记）

## 交付物

| 项目 | 路径 / 结果 |
| --- | --- |
| Windows 便携程序 | `build/windows-amd64/QihangLocal.exe`，15,765,504 字节，版本 0.1.291 |
| Windows 安装包 | `build/windows-amd64/qihang-local-setup-0.1.291-amd64.exe`，4,874,867 字节 |
| 便携程序 SHA-256 | `024360cfdb970bc3b22e73e4d5e3e6485b89275de92e5f3a19e5087ef9bf4388` |
| 安装包 SHA-256 | `f4dfcd7417b4922704173be66739dc1f2260c07577555c7e22124ea43737a031` |
| 离线交付目录 | `build/offline-windows-amd64-0.1.291-verified/` |
| 离线包清单 | 8 个文件；7 项 SHA-256 与 `SHA256SUMS.txt` 一致 |
| 后端镜像 | `qihang-replica-api:0.1.291`，linux/amd64，容器 healthy |
| 数据库 | PostgreSQL 16，沿用 `qihang-replica_qihang-postgres` 卷 |
| 本机健康检查 | `http://127.0.0.1:8788/health` 返回 `code=200`、`database=postgresql`、`ok=true` |
| 数据库基线 | users=6、task_templates=12、collected_bag_rooms=13、live_lottery_tasks=5、live_lottery_attempts=2、local_history=5、json_store=1、diagnostics=1（2026-12-01 审计） |
| 构建与回归证据 | `build/.qa/e283-original-flow-and-template-evidence.txt`、`build/.qa/e291-template-page-parity-smoke.json`、`build/.qa/e291-ui-parity-smoke.json`、`build/.qa/e291-start-flow-smoke.json`、`build/.qa/e291-template-match-fields.json`、`build/.qa/e291-window-arrangement-smoke.json` |

## 本机启动

```powershell
cd C:\workspace\dy\qihang-replica
docker compose up -d --no-build --pull never --wait
Invoke-RestMethod http://127.0.0.1:8788/health
.\build\windows-amd64\QihangLocal.exe
```

离线机：

```powershell
cd .\build\offline-windows-amd64-0.1.291-verified
.\start-offline.ps1
```

只启动服务可使用 `.\start-offline.ps1 -ServicesOnly`。停止服务并保留数据使用 `docker compose stop`。

## 已通过本机验收

- PRD-01、PRD-02、PRD-03、PRD-04：本地账号与独立窗口、模板与参数、旧配置迁移。
- PRD-06、PRD-08：活动采集链路与严格分房的本机隔离闭环。
- PRD-10、PRD-12、PRD-14：对应任务执行、红包分类和等待/收尾的本机流程。
- PRD-16、PRD-18、PRD-20：定时计划本机流程、历史与日报、诊断与部署。
- 0.1.291 的镜像、桌面程序、安装包和离线包已重建；`scripts\verify.ps1` 全量通过。该脚本只覆盖 Go 测试、`go vet`、前端语法和工作区布局，Playwright 冒烟与真实平台验收分别记录。
- 模板页已按原版恢复：默认模型 57 字段、`taskModelVersion=5`、任务类型标签、新建/重命名弹窗、30 字名称限制、卡片选择、顶部复制/重命名/删除/保存和侧栏刷新/新建。`e283` 为 `failures=[]`、`errors=[]`。
- 原版没有“活动下发”“活动批次”或“场次批次”用户步骤。用户选择窗口和模板后点击“开始任务”；采集已运行时直接启动任务，未运行时先启动采集，成功后才启动任务。活动详情由采集线程内部读取。
- 无 CK 取消分支已按原版顺序验证：先停止全部活动任务，再停止采集。原版采集工具条位于面板内，不是独立采集页或前置步骤。
- E293 只读真实平台复核补充：`/webcast/room/short_touch/` 6 次响应均为 78 字节，仅含 `data.short_touch_area`、`extra.now`、`status_code`，没有活动编号、截止时间、`lottery_info` 或 `red_packet_infos`；`room/web/enter` 仍存在且只含 `short_touch_area_config`，不是活动详情源。另一只读样本从 feed 的 20 间房、2 个福袋标记直读两条真实 `lottery_info` 详情（`7713887162198477604`、`7713887473798286122`）。见 `build/.qa/e293-short-touch-evidence.txt`、`build/.qa/e293-detail-readonly.txt`、`build/.qa/e293-p0-closure-audit.txt`。
- 0.1.291 的离线包 `playwright-runtime.zip` 复用已验证的 1.61.1 / chromium-1228 运行时，424 项，必需项齐全，非 Windows 条目为 0。

## E294–E299 证据补记（2026-12-01）

- E294/E296 只读核对真实登录资料：E294 旧版 profile 端点返回 HTTP 200、`status_code=0`、真实用户编号，判定 `signed_in=true`；E296 原版 `get-account` 处理器返回真实用户资料（`id=723941267881224`、`nickname=霜降`），Cookie 头 4,890 字节。E295 被 harness 阻断（`outbound connection blocked`），不能作为平台成功回执。
- E297 在真实登录窗口、真实公开直播间完成一次免费福袋的页面 DOM joined/lost 观察与本机 PostgreSQL 入库（`activity_id=7714131426878556971`），并另记录一次 `prepared→joined`（`7714133105624599305`）。第一次 joined 只来自 PostgreSQL（日志 09:07:00 才开始）；`joined_receipt_hash`/`settled_receipt_hash` 是发往本机 API 的 update JSON 的 SHA-256，不是平台网络回执。
- E298 在 10 轮/200 房间只读发现 1 条未过期礼物红包详情（`popular_gift`，199 钻，`box_id_str=7714134070376680202`）；E299 在 20 轮/380 房间未发现免费红包（唯一有效样本 `popular_gift`，99 钻）。两者均未参与、领取、入库或扣费。
- 结论：E297 不是平台网络回执闭环；PRD-11、PRD-13、PRD-17 均不得据此勾选。PRD-07 仍缺真实红包详情入库和两类持续采集。

## E352 · 原版 2.0.10 隔离测试

- 测试交付为 `build/.qa/QihangLocal-e352.exe` 与 `qihang-replica-api:e352-210-qa`。正式部署仍使用原有运行栈。
- 在线人数在替身 HTTP 与独立 PostgreSQL 验证。一个房间的福袋和红包同步从 80 更新到 12000，过期记录和另一账号的记录保持 80。
- 付费红包在隔离 Chromium 复现同房详情、点击「抢」和读取余额不足，浏览器只提交准备状态，未提交参与。浏览器启动测试覆盖恢复、第三次失败退出、不可重试错误和取消。
- 1095 的触发字段和标签映射见 E354。本机 2.0.10 改动的真实平台验证仍待完成。

## E353 · 浏览器启动失败调度

- 隔离原版回放确认「开窗失败自动重新入队」默认关闭。关闭时最终失败停止并关窗。开启时保留任务，清理失败工作线程，3 秒后有资格重新进入队列。定时任务先走 5、10、20、40、60 秒退避。
- 本机隔离 PostgreSQL 验证默认关窗、重复失败报告、设置保存读回和定时退避。桌面测试验证手动重排会让出运行名额并再次通过同一队列获取名额。
- 测试产物为 `build/.qa/QihangLocal-e353.exe` 与 `qihang-replica-api:e353-browser-qa`。浏览器服务探测的版本差异和现场故障仍待验收。

## E354 · 1095 天禁言处置

- [x] 原版隔离回放读取账号资料、换算禁言时长，并在福袋和红包进房前检查。主进程根据已有设置停止、关窗和写入「禁言」标签。
- [x] 本机桌面回归验证 1095 天从账号资料进入任务，停止时不分房，忽略后继续分房。独立 PostgreSQL 核对两类活动、标签开关、重复报告与账号隔离。
- [ ] 真实禁言账号、真实飞书收件和同一活动的真实参与、开奖回执保持待验收。

测试版为 `build/.qa/QihangLocal-e354.exe` 和 `qihang-replica-api:e354-muted-qa`。[E354 原版与本机证据](../HANDOFF.md#e354--1095-天禁言识别与标签)

## E355 · 福袋回执归属

- [x] 复核 E300 真实免费福袋，活动编号一致，包含评论条件提交成功、平台开奖响应和页面未中奖结果。
- [x] 独立 Chromium 回放无「已参与」标记的场次，确认参与及开奖的两份响应摘要。独立 PostgreSQL 验证同场两份平台哈希入库、拒收错房间以及重复报告。
- [ ] 在获准环境中，通过本机正常任务完成同一真实福袋的参与与开奖响应入库。真实红包领取和开奖待验收。

[E355 原版、现场与本机证据](../HANDOFF.md#e355--福袋同场平台回执归属)

## 未通过真实验收

| 编号 | 卡点 |
| --- | --- |
| PRD-05 | 真实账号掉线、恢复、当场收尾和异常触发仍需获准场次。 |
| PRD-07 | E293/E297 已取得真实福袋详情并完成一次本机入库；E297 的 joined/lost 是页面 DOM + 本机 PostgreSQL，不是平台网络回执。E298/E299 只读发现真实红包详情但未入库。已登录账号的两类持续采集、真实红包详情/入库、本机上传与 PostgreSQL 全链路仍需现场回执；只读直连不能替代本机闭环。 |
| PRD-09 | 原版客户端只生成 `filters`、`order` 和概率/排序/调剂请求标志，未包含候选排序、权重或调剂算法；原厂服务端的多候选、初筛概率、排序、智能进人及调剂结果仍缺可核对回包。E265 已确认不能在本机自造算法。 |
| PRD-11 | E297 两条真实免费福袋记录来自页面 DOM 和本机 PostgreSQL，其中第一场参与时间来自数据库。E300 独立浏览器取得另一场免费福袋的同场网络响应。E355 两侧隔离回归已通过，正式任务仍缺同一真实活动的两个平台哈希入库。粉丝团福袋待验证。 |
| PRD-13 | E298 在 10 轮/200 房间只读发现 1 条礼物红包详情（`popular_gift`，199 钻），E299 在 20 轮/380 房间未发现免费红包（唯一样本 `popular_gift`，99 钻）；均未参与、领取、入库或扣费。真实六类红包、点赞条件、参与、开奖和实际扣费仍未取得。 |
| PRD-15 | 真实验证码、禁言、掉线、余额不足、浏览器退出后的处置与收尾未取得。 |
| PRD-17 | E297 是手动开始任务，E298/E299 是只读发现；真实定时计划的逐窗口派发、参与、开奖和停止仍未取得。 |
| PRD-19 | 本机逐件清空已接通，隔离测试覆盖点击顺序、回执计数、单价边界和批量预筛；真实礼物卡片、`/props/consume/` 回执、库存变化和扣费对账仍未取得。 |
| PRD-21 | 真实飞书收件、真实直播页礼物栏/评论区联动及剩余异常触发未取得；窗口“一键排列”仍缺原版 `/windowbounds/flexable` 浏览器服务回包，本机未用猜测逻辑替代。 |
| PRD-22 | 原厂服务是否接受同名模板新建仍缺原始服务端回包。 |

## 原版操作口径

原版 `Home.js:2971-3071` 的真实顺序是：校验分组和窗口 → 解析每个窗口的主模板与临时休息模板 → `setRequiredTypes(requiredTypes)` → 采集已运行时直接 `lottery:start`；采集未运行时先 `checkConfig("home")`、`startCollect(requiredTypes)`，成功后才启动任务。三处 `lottery:start` 负载只有 `accounts`、`config`、`taskConcurrency`、`type`。

原版没有“活动下发”“活动批次”或“场次批次”字段。首页 `webcast/feed` 只提供房间身份和活动标记；福袋 `lottery_info`、红包 `red_packet_infos` 由采集线程内部读取。采集上传队列的 `batch` 是请求分片，本机批量任务的 `batch_id` 只用于停止和状态查询。

E283 用 REA 复核原包身份、`Home.js:2971-3071` 和 `Collect.js:512-618`，并重跑 `e283-template-page-parity-smoke.cjs`；模板默认模型 57 字段、`taskModelVersion=5`，页面无活动下发/活动批次/场次批次文案。原版采集工具条位于面板内，不是独立采集页或前置步骤。

详细需求和证据见 [PRD](PRD.md)、[原版功能目录](original-feature-catalog.md) 与 [交接记录](../HANDOFF.md)。
