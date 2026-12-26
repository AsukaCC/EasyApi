# EasyApi 前端

使用 React 19、TypeScript、React Router、MobX、Tailwind CSS v4 与 Liquid SC。开发入口为 `pnpm dev`，执行 `pnpm build` 时先编译 TypeScript，再由 Vite 输出 `dist/` 供 Rust 服务使用。

## 请求与页面

1. [入口](src/main.tsx) 迁移旧浏览器存储，恢复主题、站点配置和语言，创建一个 React 根。
2. [路由表](src/router/index.ts) 先应用 [网关范围](src/router/scope.ts)，由 [React Router](src/router/navigation.tsx) 在加载页面前执行登录、管理员权限与功能开关判断。路径别名、查询参数与跳转目标在这里解析。
3. [App](src/App.tsx) 挂载语言和提示组件，检查初始化状态，同步站点标题、图标和登录态，展示导航进度和提示。[Liquid](src/components/liquid.tsx) 直接导出 React 控件。
4. 迁移的页面通过 [view](src/ui/view.tsx) 与 [state](src/ui/state.ts) 使用 React 函数组件和 MobX。控制器按组件实例保存表单数据，注册监听和清理逻辑，使用回调传递操作结果。命名内容使用渲染函数。新增页面可直接使用 React hooks 和 observer。
5. 接口请求复用 `src/api/`。平台用户、个人 API Key、上游账号与积分账务由 Rust 服务分别处理。

## 列表和表单

管理端列表使用 [AdminPageLayout](src/components/layout/AdminPageLayout.tsx)，个人中心使用 [TablePageLayout](src/components/layout/TablePageLayout.tsx)。两者共享 [ListPage](src/components/layout/ListPage.tsx)。筛选靠左，操作和列设置靠右。IP 管理启用 `fitRows`，列表不满一屏时分页紧跟表格，超过一屏时滚动表格区域。表单、对话框、复选框、按钮和提示统一复用 Liquid 封装。文案同时维护中文与英文。

[DataTable](src/components/common/DataTable.tsx) 支持内置勾选与自定义 `select` 首列。固定列通过 `--data-table-select-width` 共用勾选宽度和名称偏移。带展开按钮的账号列表可覆盖该变量。参见[页面结构与分页核对表](../docs/page-layout-audit.md)。

## 本地检查

在前端目录执行以下命令。

| 命令 | 检查范围 |
| --- | --- |
| `pnpm source:check` | 从 `src/main.tsx` 和测试入口遍历静态导入、字符串动态导入、再导出与样式依赖，报告未引用的源文件 |
| `pnpm test:ci` | 先检查源文件，再运行 Vitest |
| `pnpm typecheck`、`pnpm build` | 类型检查与生产资源构建 |
| `pnpm style:check`、`pnpm icons:check`、`pnpm loading:check` | 样式、图标及等待动画检查 |

静态引用检查无法验证权限、路由跳转或浏览器布局。列宽和分页变更还需在桌面及手机宽度下复核。测试使用隔离的合成样本，面板从服务端读取业务数据。

[React 规格](src/__tests__/react.spec.tsx)覆盖登录回跳、开关和搜索清理。迁移前的文本规格及 Git 恢复方式见[历史规格索引](legacy-specs/README.md)。上游文件检查的已知差异见[页面差异](../docs/retired-ui.md)。
