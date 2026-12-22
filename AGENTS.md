# EasyApi 开发规范

本文件适用于整个仓库。EasyApi 的目标是用 Rust 替换 EasySub2api 后端，让原前端和现有数据继续可用。已进入分阶段实施；计划不代表功能已实现，以源码和实际测试证据为准。

## 开始任务前

本轮按固定上游版本重构范围内的模块和子模块，保留原有菜单、页面、API、后台任务和功能开关语义。分阶段开发只决定先后顺序；某实例没有启用的模块仍在验收范围内。功能精简由维护者另行决定，不以勾选表作为本轮开发依据。

维护者确认上游运行平台仅保留 OpenAI。账号、分组目标、网关、凭据刷新、后台任务与管理入口均按该范围执行。仅使用 OpenAI 分组，复合分组及路由只作历史保留。保留混合备份、原有关系与历史对账，保留 OpenAI 的共用协议、模型别名和自定义端点。新增平台须由维护者确认。HTTP 范围按[当前计划](docs/rewrite-plan.md#项目交付进度)统计。

OpenAI Live 继续按方案 A 重构和迁移，沿用订阅账号与设备证明，覆盖建会、双向控制与终态结算。缺少外部联测条件的场景可跳过，在报告中记为“未测（跳过）”并说明原因。

Rust 后端可以共用内部实现，但不能因此合并、改名或移动用户看到的模块与子模块。需要精简时，经维护者确认后单独提交变更，列明受影响的入口、数据保留方式和回退办法。

验收清单分别记录「范围内」和「已验证」：例如，验收 Key 查额度不能勾掉模型调用、扣费或历史图表。未接入项留在清单；保留可选模块也不等于在迁移时替用户开启它。

修改页面、导航、路由或功能开关时，在 Docker 功能验收阶段运行 `bash scripts/check-ui-scope.sh <固定上游 Git 仓库目录>`。它检查上游 Vue 视图和组件文件仍在，并标出路由表、侧栏、开关文件的差异以供人工审查；不能代替权限、直达路由和原页面操作的行为测试。

1. 先读 [页面功能清单](docs/page-inventory.md) 和 [重构与迁移计划](docs/rewrite-plan.md)。按固定上游提交查看对应 Vue 页面、API 客户端、Go 路由、handler 和测试，不以 README 或最新 `main` 代替契约。
2. 明确本次交付的页面操作、权限、依赖、输入输出、失败行为及验收测试。一次交付一个能从原界面验证的流程；不要顺带改导航或重构无关模块。
3. 上游基线升级、数据库更换、删除功能、破坏 HTTP/导入格式或显著改变 UI，须先记录备选、影响、迁移及回退方案，获得维护者确认。复制上游文件时保留适用许可证、版权声明，第三方资产单独核验。

## 后端与存储

- 默认 Rust 单进程模块化服务，HTTP 适配、业务规则和数据访问分开。handler 不写 SQL，持久层类型不直接序列化给前端；先复用模块，不提前拆微服务。
- 默认本机 SQLite/WAL，逐连接开启外键，设置有界连接池、锁等待与写队列。事务内不得做网络调用或等 SSE 结束；所有 SQL 绑定参数。新增迁移不改已发布脚本，并测试从空库和上一版本升级。
- 余额、倍率及计费使用经范围校验的精确定点表示，禁止用浮点累计。余额、流水及幂等记录在同一事务内提交；鉴权、额度和撤销不能只依赖内存缓存。
- HTTP 路径、方法、ID 字符串、字段名、缺失与 null、分页、错误码、状态码、流式结束及取消语义以旧客户端为准。实现前核对上游契约，重构后在本地 Docker 验证；不能以一律返回 200 或空数组冒充已支持。

## 数据、权限与界面

- [页面功能树](docs/page-tree.md)是当前页面的速查文档。新增、移除、改名或调整页面、菜单分组与顺序、路由、主要操作、访问权限或功能开关时，同一轮更新对应树枝、显示条件、兼容跳转和文档日期。按实际路由、导航和页面实现核对，移除的页面从功能树删除，仍生效的旧地址跳转仅列在兼容跳转表。

- 平台用户、用户 API Key、上游账号是不同对象，不共用导入器或按邮箱互相合并。旧库只读；迁移必须支持预检、重跑、对账与备份恢复。冲突不自动覆盖，不通过新建管理员、跳过二次认证或补发余额使导入“成功”。
- 敏感导入导出只允许授权操作。账号凭据、代理口令、`proxy_key`、密码哈希、TOTP、原始备份不得进入 Git、日志、报错、快照或测试样本；原始凭据的显式备份导出保留二次验证。密钥与数据库分离，测试仅用人工合成值。
- 保留上游页面入口、交互、响应式及多语言。维护者已指定使用 React 19、Tailwind CSS v4 和 `@asukacc/liquid-sc` 统一页面布局。原 Vue 页面通过共享适配层使用库组件，保留页面状态、权限校验和表单行为。提交 UI 调整时附原因和前后截图。
- 页面文案只保留操作所需的标签、输入约束、实际状态、错误反馈和必要确认。禁止重复导航或页头已有的标题、复述按钮含义、常驻展示可由界面表达的操作顺序或添加装饰性说明。中英文文案同步精简。

### 前端样式与组件规范

- **组件选型与禁令**：所有页面和弹窗的基础控件统一使用 `@asukacc/liquid-sc/<slug>` 或 `@/components/liquid` 共享封装（`LiquidButton`、`LiquidInput`、`InputGroup`、`LiquidTextarea`、`LiquidSelect`、`LiquidSwitch` / `Toggle`、`Checkbox`、`Badge`、`Tooltip`、`DropdownMenu`、`LiquidCard`、`Table` / `DataTable`、`Pagination`、`Dialog` / `BaseDialog`），通用工具从 `@asukacc/liquid-sc/utils` 导入。根级使用 `LiquidLocaleProvider` 和 `TooltipProvider` 跟随站点语言。禁止用原生 `<input>` / `<select>` / `<textarea>` / `<button role="switch">` 重复实现库组件；**严禁用 `LiquidButton` 包裹 `.toggle-thumb--on/off` 或 `.switch-thumb` 模拟开关**，严禁在 `LiquidButton` 上混挂旧 `.btn` / `.btn-*` 类。Base UI 触发器一律使用 `render`（禁止嵌套 `<button>`），导航链接使用 `buttonVariants`。
- **CSS 层叠与隔离**：`liquid.css` 基于 Tailwind CSS v4 `@layer` 运行。禁止编写无 `@layer` 的全局元素样式（`button`、`input`、`textarea`、`select`、`label`、`table`）或与 Tailwind 同名的无层级原子工具类（如 `.w-*`、`.px-*`、`.overflow-hidden`），以免压过 `@layer utilities` 导致组件错位或双层边框。所有遗留全局规则、响应式与触屏最小高度规则必须显式排除 `[data-slot]`、`[role='switch']`、`[role='checkbox']` 和 `[role='radio']`，不得覆盖开关或复选框的高度、内边距、对齐及 `transform`。新增或重构页面禁止引入 `views-*__panel-*` 等生成别名与旧 `data-s-*` 属性；改动旧页面时同步淘汰所涉假控件与冗余别名。
- **开关、表单与筛选对齐**：开关一律使用 `LiquidSwitch`（或 `Toggle`），整行配置使用 `flex items-center justify-between gap-4`，紧凑内联标签使用 `inline-flex items-center gap-2`，保持开关 `shrink-0` 并提供 `aria-label` 或关联 `Label`。搜索框使用 `InputGroup`（前置 `search` 图标 + `InputGroupInput`），管理端筛选项使用基于 Liquid Select / Combobox 的 `common/Select`；移动端搜索框占满首行，其余控件自适应换行。
- **管理端布局与高密度表格**：管理端统一采用顶部用户栏和左侧管理栏，右侧依次为搜索筛选区、操作按钮区、表格或正文区、分页，筛选与操作各占一行并按需显示；管理页使用 `AdminPageLayout`，列表默认用表格模式，正文页传 `table={false}`，自带状态的筛选工具栏可复用 `AdminToolbar`。用户端列表继续用 `TablePageLayout`。高密度表格和长文使用实底（`var(--card)` / `glass={false}`），悬浮组件（菜单、提示、弹窗）通过自身 `glass` 属性选择材质。表格单元格统一层次：主对象列采用「加粗名称 + 单行截断描述」，数值、配额与时间统一使用 `tabular-nums`，状态与分类使用 `Badge`（`size="sm"`），多维统计采用紧凑横向「图标 + 数值 + `Tooltip`」，行内多操作优先使用 `LiquidButton`（`variant="ghost" size="icon-sm"`）配合 `Tooltip` 与 `aria-label`。
- **Token、命名与静态检查**：`.css`/`.scss` 中禁止硬编码 `font-size` 数值（使用 `--font-size-*` / `--type-*` 或 Tailwind 文本类）、禁止非 `0` 的 `letter-spacing`、禁止引用已退役主题变量（如 `--border-color`、`--color-bg-secondary`）；前景色必须使用语义文本 Token（`--color-text-*` 或 Tailwind 语义色类），深色模式跟随 `html.dark`。自定义 BEM 类块名不超过 24 字符、总长不超过 48 字符，禁止数字序号后缀。修改样式或组件后须通过改动范围内的 `style-audit`（0 新增违规）、`icon-audit`、`loading-audit`，以及类型检查与构建。

## 完成标准

- 默认只汇报当前任务的结果、验证情况和需要关注的问题。仅在维护者明确要求时提供进度统计或项目待办。

- 按当前任务范围进行开发和定向验证，优先复用已有用例。历史重构计划中的待办不自动纳入当前任务。
- 每次完成代码、前端资源或部署配置修改后，重新构建本地 Docker 镜像并用新镜像重建当前项目的应用容器。先核对现有 Compose 项目、端口、配置和挂载，保留原数据卷、运行时卷与密钥。涉及数据库升级时先备份。更新后核对运行镜像、`/health` 和受影响流程，报告实际结果。
- 在[测试记录](docs/test-report.md)中记录本次验证的范围、预期、实际结果和复现依据。注明失败或未测的原因，复测时关联首次失败。

- 按受影响模块选用已有检查。Rust 项目可运行 `cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace`；涉及前端时可在前端目录运行 `pnpm typecheck`、`pnpm test:run`、`pnpm build`。
- 导入更改须有脱敏样本覆盖旧格式、重复、冲突、部分失败与回滚；计费更改须验证并发及进程中断不重复扣款；UI 更改须验证普通用户/管理员及桌面/移动端受影响流程。
- 同步更新清单或计划中的状态、契约差异和测试证据。交付说明列出实际运行的检查、未验证项、数据库升级及回退影响。仅改文档时核对来源、路径及链接即可。
