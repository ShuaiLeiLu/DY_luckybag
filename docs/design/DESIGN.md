# 智算 macOS 暖色桌面界面设计规范

本规范彻底替代旧版基于网页画廊风格的规范，面向桌面客户端工作台（1280×800 默认窗口、960×620 最小窗口），以 **macOS Human Interface Guidelines（AppKit / Sequoia 桌面应用风格）** 与 **全量组件化前端体系** 为核心设计准则。

- 设计令牌单一真相：`frontend/web/workspace-tokens.css`
- 复用原语组件库 `frontend/web/ui-primitives.css`、`frontend/rust-ui/src/dom.rs` 和 WebView 公共控件绑定
- 架构与规范守卫：`backend/desktop/architecture_test.go`（`TestFrontendStyleOrder`、`TestFrontendDesignRules`、`TestFrontendComponentContracts`）

---

## 1. 设计理念（macOS Desktop Philosophy）

1. **桌面窗口秩序（Sidebar + Content Split）**：左侧固定暖砂石色 **Source List 边栏**（216px），承载品牌标识、四大工作区导航与底部连接/设置/账号状态；右侧为独立内容画布，顶部配备半透明磨砂 **Window Toolbar**，底部保留紧凑桌面状态栏。
2. **暖色系舒适工作台（Warm Tactile Palette）**：抛弃冷色调湖蓝与薄荷底色，采用暖雪花石膏（`#f7f4f0`）、暖砂边栏（`#efeae3`）、象牙白卡片（`#ffffff`）与暖香槟汇总通栏（`#f3ece2`）；唯一主强调色采用温润而高对比的**暖柿琥珀色（`#c2520f`）**，白字对比度 ≥ 4.6:1。
3. **同心圆角与层次感（Concentric Radii & Elevation）**：遵循 macOS 同心圆角梯级——内联标签 `5px`、按钮与输入控件 `6px`、分组盒子与浮层 `10px`、模态表单与设置窗口 `14px`、胶囊开关与搜索/状态徽标 `9999px`。用暖棕细线分隔、浅层桌面微阴影与局部磨砂玻璃构建物理深度。
4. **全量组件化（Component-First Architecture）**。按钮、分段控制器（Segmented Control）、开关（Switch）、分组表单（Inset GroupBox）、下拉多选（MultiSelect）、数据表格、KPI 汇总栏、弹窗表单（Modal Sheet）和浮动提示（Popover / Context Menu / Toast）复用原语样式、HTML 模板和 Rust 公共控件规则。WebView 绑定负责创建和操作节点，各业务视图通过公共入口挂载。
5. **高密度信息可读性（Tabular Precision）**：16 列账号实时状态表与统计明细全量启用 `tabular-nums` 等宽数字，左三列横向滚动固定，清晰区分状态徽标（运行中 / 异常 / 待命）与收益数字。

---

## 2. 暖色系令牌（Tokens）

### 2.1 文字与强调色

| 令牌 | 值 | 用途与对比度 |
| --- | --- | --- |
| `--text` | `#211d1a` | 主标题、正文、表单标签（暖炭褐） |
| `--text-2` | `#574f49` | 次要说明、开关标签、辅助信息 |
| `--text-3` | `#736960` | 表头、单位、占位文字、次级注脚 |
| `--accent` | `#c2520f` | 暖柿琥珀：主按钮、选中指示、开关开启、焦距高亮 |
| `--accent-hover` | `#a94308` | 主按钮悬停 |
| `--accent-active` | `#933906` | 主按钮按下 |
| `--accent-text` | `#a84208` | 浅底上的可点击强调文字与标签 |
| `--accent-soft` | `#fdf0e6` | 侧栏选中、表格选中行、多选标签软底 |
| `--accent-ring` | `rgba(194, 82, 15, 0.28)` | 键盘焦点外环 |
| `--on-accent` | `#ffffff` | 强调底色文字 |

### 2.2 表面、玻璃与分隔线

| 令牌 | 值 | 用途 |
| --- | --- | --- |
| `--canvas` | `#f7f4f0` | 工作台主画布与登录场景暖底 |
| `--sidebar` | `#efeae3` | 左侧 Source List 边栏底色 |
| `--surface` | `#ffffff` | 卡片、分组表单、表格、分段控制滑块 |
| `--surface-2` | `#fbf9f6` | 粘性表头、表单次级底面 |
| `--surface-recessed` | `#e7e0d7` | Segmented Control 凹槽轨道与内嵌滑槽 |
| `--surface-hover` | `#f2ece4` | 列表行与菜单默认悬停态 |
| `--surface-summary` | `#f3ece2` | 暖香槟 KPI 汇总条底色 |
| `--surface-glass` | `rgba(251, 249, 246, 0.86)` | 工具栏与 macOS 右键菜单磨砂玻璃底 |
| `--line` | `rgba(56, 40, 26, 0.10)` | 暖棕 1px 细分隔线 |
| `--line-strong` | `rgba(56, 40, 26, 0.19)` | 输入框与按钮边框线 |
| `--scrim` | `rgba(33, 25, 18, 0.34)` | 弹窗遮罩（配合 `backdrop-filter: blur(8px)`） |

### 2.3 语义状态色

| 令牌 | 值 | 用途 |
| --- | --- | --- |
| `--success` / `--success-bright` / `--success-soft` | `#1e6f43` / `#2d9f5d` / `#e9f5ee` | 运行中、已连接、收益正值、可用状态 |
| `--warning` / `--warning-soft` | `#a66005` / `#fef5e4` | 等待、提示预警 |
| `--danger` / `--danger-soft` / `--danger-line` | `#c12b2b` / `#fdecec` / `#f5c2c2` | 异常、失效、停止、删除操作 |

### 2.4 macOS 质感阴影与微渐变

只允许通过令牌使用，禁止在组件/视图样式表中手写原始 `box-shadow` 或 `gradient(`：

- `--grad-accent-btn` / `--grad-accent-btn-hover`：暖珀主按钮顶部受光微渐变
- `--grad-push-btn` / `--grad-push-btn-hover`：macOS 推按按钮顶部微高光
- `--grad-auth-backdrop`：登录舞台极浅暖日照背景渐变
- `--shadow-control`：按钮、分段滑块、开关圆钮的轻量压感阴影
- `--shadow-card`：分组盒子、KPI 卡片的浅浮层阴影
- `--shadow-popover`：窗口排列面板、多选菜单、右键菜单浮层阴影
- `--shadow-sheet`：居中 macOS Sheet 弹窗与偏好设置窗口深层阴影

---

## 3. 排版尺度（Typography）

只使用令牌 `--fs-*`（禁止裸数值字号），字重仅使用 `400`（正文）、`500`（标签/控件强调）、`600`（标题/汇总数值）：

| 令牌 | 大小 | 用途 |
| --- | --- | --- |
| `--fs-hero` | `36px` | 启动页与登录页品牌标题 |
| `--fs-lead` | `24px` | 统计大号 KPI 数字 |
| `--fs-title` | `18px` | 窗口工具栏标题、弹窗 Sheet 标题、面板汇总数字 |
| `--fs-strong` | `14px` | 分组标题、表单区块头、次级强调 |
| `--fs-body` | `13px` | macOS 标准桌面控件、正文、表格单元格 |
| `--fs-fine` | `12px` | 表头、侧栏次级元信息、按钮微尺寸、单位说明 |
| `--fs-micro` | `11px` | 状态小标签、侧栏分区头 |

---

## 4. 窗口骨架与组件体系

```text
┌─────────────────────────────────────────────────────────────────────────┐
│ 左侧边栏 (216px, --sidebar) │ 主内容区 (--canvas / --surface)             │
│  [算盘徽标] 智算             │  Window Toolbar (48px, 磨砂 + 标题 + 操作)  │
│  工作区                      │  ───────────────────────────────────────  │
│   ▸ 面板                     │  工作区主内容（SplitView / Grid / Table）    │
│   ▸ 任务模板                 │                                           │
│   ▸ 统计                     │                                           │
│   ▸ 我的背包                 │                                           │
│  ──────────────────────────  │  ───────────────────────────────────────  │
│  ● 浏览器 API 状态            │  暖香槟汇总条（面板/统计视图）              │
│  ⚙ 偏好设置      👤 用户信息  │                                           │
├─────────────────────────────────────────────────────────────────────────┤
│ 底部状态栏 (28px)：运行时长                               账号 · 到期时间   │
└─────────────────────────────────────────────────────────────────────────┘
```

### 标准组件清单（`ZUI` / `.mac-*`）

- `ZUI.Button` / `ZUI.IconButton`：推按（默认）、主动作（`.primary`）、描边次动作（`.secondary`）、危险（`.danger`）、幽灵图标按钮（`.icon-btn`）。
- `ZUI.SegmentedControl`：统一承载登录切换、统计模式、统计粒度、福袋范围、设置标签页、定时筛选、背包过滤。
- `ZUI.Switch`：独立开关统一采用 macOS 滑块样式。
- `ZUI.StatusBadge`：胶囊状态标签（`neutral` / `running` / `warning` / `error`）。
- `ZUI.GroupBox` & `ZUI.FormRow`：macOS Inset Grouped 容器（10px 圆角卡片 + 1px 行间分隔）。
- `ZUI.MultiSelect`：带已选标签与弹出选项列表的通用多选框。
- `ZUI.ModalSheet`：居中 macOS 表单弹窗，支持 Esc 关闭、遮罩点击关闭与焦点归位。
- `ZUI.KpiStrip`：暖香槟底色多列数值汇总通栏。
- `ZUI.ContextMenu` & `ZUI.Toast` & `ZUI.EmptyState` & `ZUI.SplitView`。

---

## 5. 架构守卫约束

1. **零散落色值**：`workspace-tokens.css` 之外禁止任何 `#hex` 颜色、`rgba()`、`linear-gradient()`、`box-shadow` 原语。
2. **零裸字号**：所有 `font-size` 必须引用 `var(--fs-*)`，字重仅限 `400 / 500 / 600`。
3. **无表情符号图标**：统一使用 `index.html` 矢量 `<symbol id="icon-...">`。
4. **CSP 严格合规**：`default-src 'none'; script-src 'self'; style-src 'self'`，零外部资源与构建链依赖。
5. **跨层契约不变**：`invoke(action, payload)` 与显式 `window.mygo.call('Workspace.*')` 保持 1:1 静态可检。
