# 页面结构、列设置和分页核对表

更新于 2026-12-26 · [页面功能树](page-tree.md) · [验证记录](test-report.md) · [前后截图](#前后截图)

按[路由表](../frontend/src/router/index.ts)和[网关路径](../frontend/src/router/gateway.ts)核对 60 个带页面组件的路由定义。相同组件的不同入口分别列出，流量监控的子页签另列。历史地址按[兼容跳转](page-tree.md#兼容跳转)处理。下表中的数字是列表允许的每页最大条数，实际每页条数还取决于站点配置和浏览器偏好。

## 通用规则

- [加载状态](../frontend/src/components/common/LoadingState.tsx)按页面、区块或行内场景显示进度圈和本地化提示。表格初次请求不渲染占位行，普通刷新保留已有内容和滚动位置，仍沿用排序时的专用反馈。仅单元格等待时使用小号 [LoadingSpinner](../frontend/src/components/common/LoadingSpinner.tsx)。[账号详情](../frontend/src/components/admin/account/AccountRowDetails.tsx)按可见宽度排列四个周期，宽表滚动时不随列移出视口。见[测试截图](test-report.md#2026-12-26-账号详情与加载状态)。

- [IP 管理](../frontend/src/views/admin/ProxiesView.tsx)按实际行数收起短列表。长列表在内容区滚动，分页仍在右下方。自定义勾选列和内置勾选列采用相同的固定偏移，带展开按钮的账号列表按自身列宽定位。参见[复测记录](test-report.md#2026-12-26-ip-管理表格)。

- 桌面列表左上筛选、右上操作，表格在中间，底部左边显示总数，右边显示每页条数和翻页控件。窄屏搜索占一行，按钮换行，表格区可横向滚动或使用原有卡片。翻页只将当前列表滚回顶部。
- 「列设置」使用单独的[列图标按钮](../frontend/src/components/common/ColumnPicker.tsx)。菜单内只有复选项，可连续勾选。批量操作、导入、导出、刷新等各用原入口。列偏好按表区分，保留已有存储键，新表只写隐藏列名。浏览器拒绝写入时仍可在本次访问中切换。
- 保留原有必选列和业务限制。新接入表格固定主要标识、选择框及操作列。选列只控制显示，不改变请求权限。查询条件和每页条数变更后从首页取数。旧结果不会覆盖后发查询，超出末页的空响应最多追加一次[有效页请求](../frontend/src/composables/usePageRequest.ts)。
- 返回完整数组的接口按[当前筛选结果分页](../frontend/src/composables/useLocalPagination.ts)。带游标的事件按顺序加载，统计图、固定摘要、排序表单和会话只保留适用的操作。短列表在空受邀人页和不足最小页的个人兑换记录中按需省略页脚。

## 个人中心

| 页面 | 列表和查询方式 | 列设置 |
| --- | --- | --- |
| `/dashboard` | 统计卡、按密钥和模型查看趋势，移动端控件换行 | 图表 |
| `/keys` | 服务端 1000，保留选择和操作 | 独立 |
| `/usage` | 统计置顶，明细 1000，错误 100。密钥选择器按名称逐页取值 | 两表独立 |
| `/redeem` | 本人兑换记录 100，保留成功后的刷新 | 独立 |
| `/affiliate` | 受邀人 100，返利概览独立显示 | 独立 |
| `/available-channels` | 渠道、分组及模型搜索后本地分页 | 独立 |
| `/orders` | 服务端 100，筛选后回首页 | 个人订单独立 |
| `/tickets` | 工单列表 100，会话独立。关联密钥、可用订单逐页查询 | 卡片 |
| `/settings/mcp`、`/profile`、`/purchase` | 授权配置、个人资料、邮箱和 Google 绑定、验证器、密码与支付表单 | 表单 |

## 管理后台

| 页面 | 列表和查询方式 | 列设置 |
| --- | --- | --- |
| `/admin/dashboard` | 指标、趋势及固定榜单 | 摘要 |
| `/admin/gateway`、`/admin/gateway/upstream`、`/admin/gateway/rules` | 调度、上游及请求规则配置 | 表单 |
| `/admin/gateway/models` | 候选模型先筛选再本地分页。全选范围仍为筛选结果，排序按实际模型定位 | 勾选、标识和排序为必需字段 |
| `/admin/gateway/traffic` | 见下表 | 按子页区分 |
| `/admin/accounts`、`/admin/accounts/monitor` | 服务端 1000。「更多操作」只保留业务操作 | 各表独立 |
| `/admin/accounts/archive`、`/admin/accounts/profit` | 服务端 100 | 各表独立 |
| `/admin/groups`、`/admin/proxies`、`/admin/users` | 服务端 1000，分组选择按可用范围取全 | 各表独立 |
| `/admin/users/point-changes` | 服务端 100 | 独立 |
| `/admin/tickets` | 工单列表 100，保留当前会话 | 卡片 |
| `/admin/orders/dashboard` | 营收统计和按币种汇总的固定榜单 | 摘要 |
| `/admin/orders` | 服务端 100，关键字查询回首页 | 管理订单独立 |
| `/admin/orders/settings` | 渠道、金额与费率、订单规则、展示与帮助。支付实例按整体拖动排序，窄屏分行排列。取消频率的空配置显示后端实际默认值「滚动」「天」 | 表单 |
| `/admin/redeem`、`/admin/promo-codes`、`/admin/announcements` | 服务端 1000 | 各表独立 |
| `/admin/affiliates/invites`、`/admin/affiliates/rebates`、`/admin/affiliates/transfers` | 服务端 100 | 三表独立 |
| `/admin/affiliates/settings` | 返利表单和专属用户列表，列表 200 | 专属用户独立 |
| `/admin/risk-control` | 服务端 100，解封保留在操作列 | 独立 |
| `/admin/audit-logs` | 服务端 200 | 独立 |
| `/admin/settings` | 站点和页面偏好，含每页条数配置 | 表单 |
| `/admin/settings/access` | 注册、登录、用户默认值与管理密钥。密钥按名称、描述或前缀在当前授权范围内搜索后本地分页 | 授权卡片 |
| `/admin/settings/operations` | 邮件、通知和备份。备份记录按返回数组本地分页 | 备份记录独立 |

### 流量监控

| 查询参数 | 查询和呈现 |
| --- | --- |
| 无参数 | 流量概览及固定统计 |
| `?tab=analysis&view=records` | 请求明细 1000，独立列设置 |
| `?tab=analysis&view=errors` | 错误记录 500，独立列设置 |
| `?tab=analysis&view=performance` | 请求性能图表 |
| `?tab=billing` | 用量和计费统计 |
| `?tab=billing&view=ranking` | 选择前 20、50、100 或 200 名，按指标降序后在结果内分页，跨页名次连续。可选列，手机可切换排序指标 |
| `?tab=runtime` | 运行状态。请求明细弹窗 100，独立列设置 |
| `?tab=alerts` | 规则排序后本地分页，事件按时间和 ID 游标每次加载 10 条。两个列按钮分别控制对应列表 |
| `?tab=logs` | 系统日志 200，独立列设置 |

### 附属列表

| 操作 | 查询和呈现 |
| --- | --- |
| 归档用户、公告阅读状态 | 服务端 1000，各自选列。弹窗内的菜单保持在固定表头上方 |
| 账号收益详情、模型归因历史 | 日收益每次 100 条，按 `has_more` 继续获取。归因历史每页 10 条。各表独立选列 |
| 优惠码使用明细 | 用户及时间卡片，按服务端总数分页 |
| 密钥、分组、订单选择 | [分页载入选项](../frontend/src/utils/pageOptions.ts)，密钥每页 200、工单可用订单每页 100，按 ID 去重，密钥仅保留名称和 ID。分组沿用权限过滤 |

## 公共页面、授权与支付

| 页面 | 结构与验证边界 |
| --- | --- |
| `/key-usage` | 同一次查询返回按日和按模型的记录，两张表分别选列、本地翻页 |
| `/setup`、`/home`、`/login`、`/register`、`/email-verify`、`/forgot-password`、`/reset-password` | 初始化、访客和认证表单，验证空库与已安装时的入口行为 |
| `/auth/callback`、`/auth/wechat/payment/callback` | 通用授权回调与微信支付授权。别名 `/auth/oauth/callback` 处理 Google 和 GitHub 登录、补充注册资料及二次验证 |
| `/oauth/mcp/authorize`、`/payment/qrcode`、`/payment/result`、`/payment/stripe`、`/payment/airwallex`、`/payment/stripe-popup` | 授权、支付流程和结果，检查入口及缺少上下文的反馈 |
| `/custom/:id`、`/feature-unavailable`、`/:pathMatch(.*)*` | 未知自定义页、功能不可用和兜底页。未载入外部私有内容 |

## 前后截图

截图均为隔离测试环境的合成数据。页面使用中文浅色桌面主题和英文深浅色移动主题。

| 检查项 | 调整前 | 调整后 |
| --- | --- | --- |
| 账号列表独立列图标和勾选菜单 | [调整前](screenshots/page-layout-columns-before.png) | [调整后](screenshots/page-layout-columns-after.png) |
| 用户排行连续名次、独立选列和列表底部分页 | [调整前](screenshots/page-layout-ranking-before.png) | [调整后](screenshots/page-layout-ranking-after.png) |
| 归档用户弹窗内的列菜单和分页 | [调整前](screenshots/page-layout-archive-before.png) | [调整后](screenshots/page-layout-archive-after.png) |
| 手机上图表筛选控件换行 | [调整前](screenshots/page-layout-dash-before.png) | [调整后](screenshots/page-layout-dash-after.png) |
| 支付渠道的开关和编辑区适应窄屏 | [调整前](screenshots/page-layout-providers-before.png) | [调整后](screenshots/page-layout-providers-after.png) |
| 订单规则的时间窗口、单位和次数分开排列 | [调整前](screenshots/page-layout-rules-before.png) | [调整后](screenshots/page-layout-rules-after.png) |
| 管理员密钥操作区在 325 像素宽度下保持完整 | [调整前](screenshots/page-layout-access-before.png) | [调整后](screenshots/page-layout-access-after.png) |
