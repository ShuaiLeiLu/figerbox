# 界面设计准则

智纹浏览器的界面按苹果网站的设计语言制作。改界面之前请先读这两份文件：

- [apple/DESIGN.md](apple/DESIGN.md)：设计准则原文，一字未改。
- 本文件：原文用在本软件时的取舍。两者冲突时，以本文件为准。

## 来源

| 项目 | 内容 |
|---|---|
| 仓库 | https://github.com/VoltAgent/awesome-design-md/tree/main/design-md/apple |
| 版本 | 提交 `4482a96f9c1f2426ab08c570f86c84ee045534c8`（2026-05-17） |
| 许可 | MIT，见 [apple/LICENSE](apple/LICENSE) |

这份准则是第三方对苹果网站的分析，不是苹果官方文件。

## 变量和样式放在哪里

| 内容 | 文件 |
|---|---|
| 颜色、字号、字重、圆角 | `tailwind.config.js` |
| 按钮、输入框、表格等基础样式 | `src/index.css` |
| 共用组件 | `src/components/ui/`，统一从 `components/ui` 引入 |
| 窗口页专用部件 | `src/components/windows/` |

`tailwind.config.js` 替换了默认主题。没列在里面的颜色和字号不会生效，所以不要写 `bg-blue-500`、`text-[13px]` 这类样式。

## 必须遵守

1. **只有一种强调色**：蓝色 `primary`（#0066cc）。链接、主按钮、选中状态都用它。
2. **不用装饰渐变和阴影**。全软件只有登录页的标志有阴影（`drop-shadow-product`）。标志本身是品牌图形，保留原有配色。
3. **靠底色分区**：顶栏纯黑，侧栏浅灰 `parchment`，内容区白色。
4. **圆角只有五档**：5、8、11、18 像素，以及胶囊形。
5. **字重只用 400 和 600**。不用 500。
6. **每个页面的标题栏只放一个蓝色主按钮**，放在最右边。
7. **按下按钮时缩到 95%**。已在 `src/index.css` 全局设置。

## 页面怎么排

列表页从上到下固定为四块：

1. **标题栏** `PageHeader`：左边标题和分段切换，右边次要按钮和一个蓝色主按钮。
2. **筛选栏** `toolbar`：左边搜索和筛选，右边不常用的操作和刷新。
3. **表格** `data-table`：操作列放最后，加 `has-actions` 固定在右侧；没有数据时用 `TableEmpty`。
4. **底栏** `Pagination`：总数和翻页。勾选后，上方出现 `SelectionBar`，批量操作只放在这里。

每行最多直接露出三个操作，其余收进 `Menu`。

## 共用组件

新页面直接用这些组件，不要自己再写一遍。

| 组件 | 用途 |
|---|---|
| `PageHeader` | 标题栏 |
| `Modal` | 弹窗；`variant="drawer"` 是贴右侧的长表单，长表单要加 `closeOnEsc={false}` |
| `confirmDialog` / `promptDialog` | 确认和输入。不要用 `window.confirm`、`window.prompt`，后者在 Electron 里不会弹出 |
| `Field` | 表单的一行：标签和控件 |
| `SettingRow`、`Switch`、`Card` | 设置项、开关、带标题的卡片 |
| `SearchBox`、`Segment`、`DateRange` | 搜索、分段切换、日期范围 |
| `SelectionBar`、`Pagination` | 批量操作条、翻页 |
| `Menu` | 下拉菜单 |
| `EmptyState`、`TableEmpty` | 空状态 |
| `RefreshButton` | 刷新 |

## 基础样式

| 用途 | 写法 |
|---|---|
| 主按钮 | `btn btn-primary` |
| 次要按钮 | `btn btn-pearl` |
| 描边按钮 | `btn btn-ghost` |
| 危险操作 | `btn btn-danger`；最后确认用 `btn btn-danger-solid` |
| 图标按钮 | `btn-icon`，必须写 `title` 和 `aria-label` |
| 输入框、下拉框 | `field` |
| 标签 | `tag`，可加 `tag-success`、`tag-warning`、`tag-danger` |
| 表格 | `data-table` |

## 和原文不同的地方

原文描述的是展示产品的网页，本软件是信息密集的桌面工具，所以做了这些调整：

| 原文 | 本软件 | 原因 |
|---|---|---|
| 正文 17 像素 | 表格和表单 14 像素，标题 17 或 21 像素 | 一屏要看到足够多的窗口 |
| 按钮高 44 像素 | 工具栏 32 像素，登录页和首页 44 像素 | 桌面用鼠标操作 |
| 字距收紧 | 中文不收紧 | 汉字收紧后会粘连 |
| 12 像素文字行高 1.0 | 1.43 | 说明文字会换行 |
| 没有状态色 | 增加绿、橙、红 | 需要表示运行、警告和危险操作 |
| 次要文字 #7a7a7a | 次要文字 #6e6e73，占位文字和禁用文字仍用 #7a7a7a | 小字要看得清 |
| SF Pro 字体 | 依次使用系统里的 SF Pro、Inter、Segoe UI、苹方、微软雅黑 | SF Pro 不能随软件分发 |
