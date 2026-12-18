# 迁移前的组件测试

此目录保存 184 份依赖原测试挂载工具或模板编译器的规格。路径对应原来的 `src/`，文件以 `.txt` 结尾，供逐项迁移和对照。Vitest 不加载本目录。移植场景时使用 React Testing Library，并把可执行的规格放回对应模块的 `__tests__` 目录。

当前关键场景在 [React 用例](../src/__tests__/react.spec.tsx)。归档项未计入通过数。
