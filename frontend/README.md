# EasyApi 前端

使用 React 19、TypeScript、React Router、MobX、Tailwind CSS v4 与 Liquid SC。开发入口为 `pnpm dev`，执行 `pnpm build` 时先编译 TypeScript，再由 Vite 输出 `dist/` 供 Rust 服务使用。

## 请求与页面

1. [入口](src/main.tsx) 迁移旧浏览器存储，恢复主题、站点配置和语言，创建一个 React 根。
2. [路由表](src/router/index.ts) 先应用 [网关范围](src/router/scope.ts)，由 [React Router](src/router/navigation.tsx) 在加载页面前执行登录、管理员权限与功能开关判断。路径别名、查询参数与跳转目标在这里解析。
3. [App](src/App.tsx) 挂载语言和提示组件，负责站点标题、合规对话框及订阅状态变化。[Liquid](src/components/liquid.tsx) 直接导出 React 控件。
4. 迁移的页面通过 [view](src/ui/view.tsx) 与 [state](src/ui/state.ts) 使用 React 函数组件和 MobX。控制器按组件实例保存表单数据，注册监听和清理逻辑，使用回调传递操作结果。命名内容使用渲染函数。新增页面可直接使用 React hooks 和 observer。
5. 接口请求复用 `src/api/`。平台用户、API Key、上游账号与积分账务仍由原后端区分和处理。

## 回归范围

[React 规格](src/__tests__/react.spec.tsx) 覆盖登录回跳、开关和搜索清理。[历史规格](legacy-specs/README.md) 仍需逐项移植。旧文档中的组件后缀、模板语法和挂载示例是历史资料。现行路由和组件以 TSX 与路由表为准。
