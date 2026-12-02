# ADR-0003：跨进程边界类型保持显式

- 状态：已接受
- 日期：2026-11-28

## 背景

桌面端模块 `zhisuan.local/desktop` 和 API 模块 `zhisuan.local/server` 是独立 Go module，通过本机 HTTP 通信。两边都需要表达活动时间范围、账号观察结果和响应 envelope。可选方案有：

1. 新建共享 `contracts` Go module，两端共同依赖。
2. 在两端各自保留显式 DTO，用契约测试约束 JSON 字段。

## 决策

采用方案 2。

- 桌面和 API 各自保留 `activityTimingRange`、`liveAccountObservationResult` 等边界 DTO。
- 两端 JSON 字段由 `backend/desktop/architecture_test.go` 的 `TestBoundaryDTOContract` 检查。
- 响应 envelope 保持进程内定义：API 使用 `response`，桌面使用带 `retryable` 的 `apiResponse`。
- 不建立共享 `contracts` module，不把两个进程的内部结构强行合并。

## 理由

- 两个 module 的构建、版本和发布节奏不同；共享 module 会增加依赖管理和离线构建成本。
- 边界类型是协议，不是共享实现；显式 DTO 能让字段变化在两端评审时可见。
- 契约测试已经能防止字段漂移，收益高于新增一层共享抽象。

## 后果

- 修改边界字段时，必须同时修改两端并运行桌面模块测试。
- 不允许把 API 的数据库模型直接嵌入桌面结构；桌面只声明自己消费的字段。
- 如果未来出现第三个 Go 消费者，再评估提取独立 contracts module，并单独提交 ADR。
