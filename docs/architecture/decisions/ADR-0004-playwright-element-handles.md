# ADR-0004：面板读取保留 ElementHandle

- 状态：已接受
- 日期：2026-11-28

## 背景

`staticcheck` 的 SA1019 报告 Playwright `ElementHandle` 相关 API 已弃用。当前采集和任务执行会在面板打开后保存 `ElementHandle`，用于确认面板仍是同一个 DOM 节点，并把开奖回复绑定到该面板。

## 决策

1. 暂不把面板身份和开奖读取迁移到 `Locator`。
2. `Locator` 每次操作会重新查询；如果面板被替换，重新查询可能命中新面板，削弱 `roomPanelStillCurrent` 和开奖回复归属。
3. 新代码优先使用 `Locator`；只有需要固定某个已确认 DOM 节点的场景继续使用 `ElementHandle`。
4. 迁移前必须建立面板替换、开奖回复和过期面板的行为测试；迁移单独提交，不与业务改动混合。

## 后果

- SA1019 告警保留，记录为已知技术债。
- 任何 `ElementHandle` 迁移必须先补行为基线，不能只做 API 替换。
- 如果 Playwright 未来移除 `ElementHandle`，再按上述测试基线执行完整迁移。
