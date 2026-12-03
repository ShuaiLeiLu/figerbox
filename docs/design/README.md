# 界面设计准则

智纹浏览器的界面遵循 **纯正 macOS / Apple HIG 极简浅色桌面端** 设计体系。修改或新增界面前请先阅读：

- [apple/DESIGN.md](apple/DESIGN.md)：完整的桌面端视觉规范（色彩、字阶、微阴影、外壳、首页 Bento 工作台、反模式约束）。
- 本文件：工程落地的快速索引与组件约定。

## 变量和样式放在哪里

| 内容 | 文件 |
|---|---|
| 颜色、字号、字重、圆角、微阴影 | `tailwind.config.js` |
| 按钮、输入框、卡片、表格、弹窗基础样式 | `src/index.css` |
| 共用 UI 组件 | `src/components/ui/`，统一从 `components/ui` 引入 |
| 应用外壳（浅色毛玻璃顶栏、分组源列表侧边栏） | `src/components/TopBar.tsx`、`src/components/Sidebar.tsx` |
| 窗口页专用部件 | `src/components/windows/` |

> `tailwind.config.js` 替换了 Tailwind 默认主题。未声明的颜色、字号与阴影不会生成，请始终使用已定义的语义 Token，不要写 `bg-blue-500` 或任意魔法值。

## 必须遵守

1. **统一浅色通透外壳**：顶栏、侧边栏与首页背景统一使用浅灰 `parchment`（`#f5f5f7`），卡片与主工作区使用纯白 `canvas`（`#ffffff`），严禁使用纯黑顶栏或营销页式的黑底大横幅。
2. **单一强调色**：仅使用系统蓝 `primary`（`#0066cc` / `#0071e3` / `primary-soft: #eef5ff`）表达主操作与激活态；绿、橙、红仅用于运行状态、提醒与危险操作。
3. **克制的微阴影层级**：通过极淡半透明描边（`border-black/[0.06]`）和预设的 `shadow-xs` / `shadow-card` / `shadow-card-hover` / `shadow-popover` / `shadow-modal` 区分平面层次，禁止使用装饰渐变与重阴影。
4. **圆角规范**：仅使用五档圆角（`6 / 8 / 12 / 16px`）及胶囊形（`rounded-full`）。
5. **字重规范**：主要使用 `400` 和 `600`，所有数字、序号、时间、IP 统一加 `.tnum`。
6. **清晰的主操作**：每个页面标题栏只放一个蓝色主按钮（`btn btn-primary`），置于最右侧。
7. **微按压反馈**：按钮按下微缩至 `97%`（已在 `src/index.css` 全局统一配置）。

## 页面骨架

### 首页（`DashboardPage`）
- 基于 `bg-parchment` 画布的 Bento 布局：顶部轻问候栏 → 白色核心运行概览主卡（含快捷入口） → 紧凑 5 列可点击资源指标卡（整卡可点 + 右上角 `>`） → 下半双栏工作区（左：最近窗口快捷启停；右：最近团队动态）。

### 列表页
从上到下固定为四块：
1. **标题栏** `PageHeader`：左边标题和分段切换，右边次要按钮和一个蓝色主按钮。
2. **筛选栏** `toolbar`：左边搜索和筛选，右边辅助操作和刷新。
3. **表格** `data-table`：操作列放最后，加 `has-actions` 固定在右侧；无数据时用 `TableEmpty`；每行直接露出最多三个操作，其余收进 `Menu`。
4. **底栏** `Pagination`：总数和翻页。多选后上方出现 `SelectionBar`，批量操作统一放在这里。

## 共用组件与基础样式

| 用途 | 组件 / 类名 |
|---|---|
| 标题栏 / 分段 / 搜索 / 刷新 | `PageHeader`、`Segment`、`SearchBox`、`RefreshButton` |
| 弹窗与抽屉 | `Modal`（长表单用 `variant="drawer"` 且加 `closeOnEsc={false}`） |
| 确认与输入对话框 | `confirmDialog`、`promptDialog`（勿用 `window.confirm/prompt`） |
| 表单与设置 | `Field`、`SettingRow`、`Switch`、`DateRange` |
| 卡片表面 | `.hig-card`（静态 Bento 卡）、`.hig-card-interactive`（可点击卡）、`Card`（带标题内容卡） |
| 主 / 次 / 描边 / 危险按钮 | `btn btn-primary`、`btn btn-pearl`、`btn btn-ghost`、`btn btn-danger`、`btn btn-danger-solid` |
| 图标按钮 | `btn-icon`（必须写 `title` 和 `aria-label`） |
| 表格与菜单 | `data-table`、`Menu`、`SelectionBar`、`Pagination`、`EmptyState`、`TableEmpty` |
| 状态标签 | `tag`、`tag-success`、`tag-warning`、`tag-danger` |
