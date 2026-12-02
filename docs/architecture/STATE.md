# 状态所有权地图

## 1. 权威状态

| 状态 | 权威来源 | 持久化 | 读取方 | 写入方 |
| --- | --- | --- | --- | --- |
| 本地用户、密码、会话 | `backend/api` + PostgreSQL `users` / `local_sessions` | PostgreSQL | 桌面登录、API 鉴权 | API |
| 模板、模板别名 | `task_templates` / `task_template_aliases` | PostgreSQL | 前端模板页、桌面任务启动 | API |
| JSON 设置、诊断 | `json_store` / `diagnostics` | PostgreSQL | 桌面设置页 | API |
| 历史、日报、礼物统计 | `local_history`、`daily_report_*` | PostgreSQL | 前端历史/日报页 | API |
| 测试福袋/红包任务 | `test_bag_tasks` | PostgreSQL | 前端测试任务页 | API |
| 定时计划、运行记录 | `local_task_schedules` / `local_task_schedule_runs` | PostgreSQL | 前端定时页、桌面调度 | API |
| 浏览器分组、窗口、模板绑定 | `browser_groups` / `browser_windows` | PostgreSQL | 前端账号页、桌面执行 | API |
| 采集房间和指标 | `collected_bag_rooms` | PostgreSQL | 桌面匹配、API 分房 | API |
| 直播任务、尝试、通知 | `live_lottery_tasks` / `live_lottery_attempts` / `local_schedule_feishu_notices` | PostgreSQL | 桌面执行、前端状态 | API |
| 当前登录 token、用户 ID | 桌面 `Workspace` | 内存 | 桌面 API 代理 | 桌面登录流程 |
| Playwright 页面、浏览器资料 | 桌面 `workspaceBrowsers` | 内存 + `%LOCALAPPDATA%\ZhisuanLocal\PlaywrightProfiles` | 桌面任务执行 | 桌面 |
| 采集运行状态 | 桌面 `Workspace.collection` | 内存 | 桌面状态查询 | 桌面 |
| 直播运行状态 | 桌面 `Workspace.liveLottery` | 内存 | 桌面状态查询 | 桌面 |
| 窗口置顶 | `window-topmost` 文件 | 本机文件 | 桌面启动 | 桌面设置 |
| 页面草稿、选中项、列表缓存 | 前端模块变量 | 内存 | 前端视图 | 前端 |

## 2. 生命周期

- API 启动：连接 PostgreSQL、执行迁移、恢复定时任务和日报调度。
- 桌面启动：创建 MyGo 窗口、加载嵌入前端、恢复窗口置顶、初始化 Playwright 管理器。
- 登录：桌面代理 API 登录，保存 token 和用户 ID；不把 token 暴露给前端。
- 任务启动：桌面先建立账号浏览器页，再向 API 请求分房；API 返回任务和房间契约。
- 任务停止/退出：桌面取消执行上下文、关闭任务页；API 结束对应持久任务。
- 服务重启：PostgreSQL 中的计划和任务继续；桌面内存状态重新建立。

## 3. 禁止的状态复制

- 前端不得缓存可作为业务真相的模板、计划或历史；缓存只用于渲染。
- 桌面不得把 API 的模板、计划或历史复制成长期本地数据库。
- API 不得保存 Playwright 页面、窗口句柄或浏览器进程状态。
- 同一业务概念不得同时由前端、桌面和 API 各自定义一套持久字段。

