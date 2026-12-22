# EasyApi 页面功能树

更新于 2026-12-21 · [公共页面](#公共页面) · [用户端](#用户端) · [管理端](#管理端) · [授权与支付流程](#授权与支付流程) · [显示条件](#显示条件) · [兼容跳转](#兼容跳转)

管理端速查　[概览与核心资源](#概览与核心资源) · [用户与业务](#用户与业务) · [监控与审计](#监控与审计) · [系统配置](#系统配置)

按当前导航顺序排列。带路径的节点可定位到页面，下层列出主要操作。标有「直达」的页面可通过地址或相关流程打开。

## 公共页面

~~~text
访客
├── 首页 /home
├── 初始化向导 /setup · 设置初始管理员
├── 登录 /login · 密码、通行密钥、第三方登录、二次验证
│   ├── 忘记密码 /forgot-password · 发送重置邮件
│   └── 重置密码 /reset-password
├── 注册 /register · 邀请码、优惠码
│   └── 邮箱验证 /email-verify · 验证或重发验证码
└── 密钥用量查询 /key-usage · 查询额度、消耗和每日用量
~~~

## 用户端

~~~text
顶部导航（登录后）
├── 仪表盘 /dashboard · 个人统计、按密钥查看用量和趋势
├── API 密钥 /keys
│   ├── 创建、复制、编辑、批量修改、启停、删除
│   └── 分组、额度、限流、有效期、IP 黑白名单
├── 使用记录 /usage · 筛选明细、趋势与分布、错误请求、导出 CSV
├── 积分充值 /purchase · 选择金额和支付方式、创建订单
├── 我的订单 /orders · 查询、取消、删除、提交退款工单
├── 工单中心 /tickets · 新建、回复、取消、关闭、重新打开
├── 兑换 /redeem · 兑换码核销、兑换历史
├── 可用渠道 /available-channels · 搜索渠道、查看分组与支持的模型
├── 邀请返利 /affiliate · 绑定或重置邀请码、复制邀请链接、提取返利
└── 自定义页面 /custom/:id · 按已有用户菜单配置和顺序显示

头像菜单
├── 个人资料 /profile · 资料、密码、余额提醒、二次验证、通行密钥
└── 外观与账户操作 · 主题色、背景、明暗模式、语言、退出登录

MCP 接入 /settings/mcp（直达）
├── 复制服务地址、查看和撤销授权
└── 客户端授权 /oauth/mcp/authorize · 查看权限、允许或拒绝
~~~

## 管理端

顶部为用户导航，左侧为管理菜单。右侧按需显示搜索与筛选、操作按钮、表格或正文、分页。筛选与操作分行显示，窄屏搜索框独占首行。仪表盘在正文展示指标与图表，设置页用选项卡切换表单。运维监控仅在全屏时显示独立页标题。

### 概览与核心资源

~~~text
概览
└── 仪表盘 /admin/dashboard · 统计指标、用量趋势、模型分布、用户消费排行

核心资源
├── 账号管理
│   ├── 账号监控 /admin/accounts/monitor
│   │   ├── 默认选择首个分组，可按名称、订阅档位、账号类型和状态筛选，切换分组清空勾选，无分组时显示「当前没有分组」
│   │   ├── 号池统计 · 账号总数、可调度、异常、停用
│   │   ├── 表格 · 账号、状态、调度、并发、模型归因、最近使用、优先级、过期时间、操作
│   │   ├── 行内操作 · 测试账号连接（默认糖果题，仅返回数字）、设置模型归因、开始归因测试
│   │   │   └── 更多 · 超过 3 项时显示，OAuth 主账号可刷新授权、重新登录授权、退出会话
│   │   ├── 模型归因 · 点击结果查看测试进度、结果与历史记录，历史仅统计已完成和失败的测试
│   │   ├── 巡检 · 立即巡检、每 5 分钟自动巡检（默认关闭）、查看结果
│   │   ├── 批量设置模型归因 · 选择参考账号、密钥、模型、请求格式和思考强度，设置每日次数与时段或停用定时测试
│   │   ├── 批量归因测试 · 跨页选择账号，立即提交任务，提交失败保留勾选
│   │   └── OAuth 主账号批量操作 · 刷新授权、重新登录授权、退出本地会话
│   ├── 账号列表 /admin/accounts
│   │   ├── 搜索与筛选 · 关键词、平台、订阅档位、账号类型、到期状态、账号状态、分组
│   │   ├── 默认显示 · 账号（名称下方按颜色显示订阅档位）、状态（不可排序）、调度、并发、用量、分组色块（每组一个，简易模式隐藏）、最近使用、过期时间、操作
│   │   ├── 平台默认隐藏，可在「显示列」中开启
│   │   ├── 用量 · 5h / 7d 使用率及重置倒计时，预估费用（按 7d 窗口估算）与 Codex 额度同排显示
│   │   ├── 单行展开 · 5h、7d、今日、近 30 天的 Token、请求数、积分和上游计费
│   │   ├── OAuth · 账号、密码、2FA、动态验证码及倒计时，Spark 子账号由主账号管理
│   │   ├── OAuth 主账号自动用卡 · 创建、编辑、批量修改可设置到期前分钟数、周额度剩余上限和 7d 自然重置最少剩余天数，默认留空，逐项优先使用账号值
│   │   ├── API Key · 上游地址、脱敏 API 密码、模型白名单与常规模型映射，生图调度不限尺寸档位，编辑时可设置 5h 用量阈值，创建和编辑时可设置上游费用日、周、总限额（USD），默认不限，留空或 0 不限，达到任一限额自动停调
│   │   ├── 手动刷新、选择显示列、创建、编辑、导入导出、批量修改、单个或批量归档，并发上限使用账号配置值
│   │   ├── 批量添加账号 · 配置分组、代理、并发、优先级、过期时间和常规模型映射，OAuth 支持额度重置卡，API Key 支持用量限制
│   │   │   ├── 批量录入 API Key 或进入 OAuth 授权队列，短信和邮件验证在授权页完成
│   │   │   └── 账号名称前缀 · 留空时使用开始添加时的本地时间，同批共用，格式为 YYYY-MM-DD-HH:mm-账号名
│   │   ├── 行内操作 · 编辑、归档，有可用操作时显示「更多」
│   │   │   ├── OAuth 账号可查询用量、查询重置次数、刷新额度，主账号可刷新凭据、重新授权、重置和推荐邀请
│   │   │   └── 异常或限流等状态可恢复，已设置用量限制的 API Key 可重置用量
│   │   └── 过期时间 · 留空时取首次凭证的订阅到期时间，后续可手动编辑、续期 30 天或指定日期
│   ├── 归档账号 /admin/accounts/archive
│   │   ├── 搜索、恢复、永久删除 · 账号、最近模型归因测试、累计收益
│   │   └── 单行展开 · 只读账号资料、归因测试结果、本周／最近 30 天／累计收益
│   └── 账号收益 /admin/accounts/profit
│       ├── 收益周期 · 本周收益（默认，站点时区周一零点起）、最近 30 天收益（含今天）、累计收益
│       ├── 单行表头，每个账号一行 · 名称、平台、订阅档位、过期时间、7 天额度使用率、积分收益、上游计费、Token、操作
│       └── 按账号、平台及订阅档位筛选 · 选择显示列、按指标排序、查看收益详情及每日记录
├── 分组管理 /admin/groups · OpenAI 分组、名称后独立显示分组颜色（色块和 HEX，可自定义）、模型转发、模型展示、允许生图、通用倍率、动态倍率、请求限速
│   └── 生图按上游用量与模型价表计费，缺少生图用量时按默认单张价格计费。Codex 网页搜索按官方默认单价计费
├── 平台网关 /admin/platform-gateway
│   └── OpenAI /admin/platform-gateway?provider=openai · 保存配置、撤销更改
│       ├── 上游请求身份、请求位置覆盖（定位网关直连出口，回填国家代码、地区、城市、时区）、请求国家、数据驻留与账号路由
│       ├── WebSocket 存活时间、空闲、流式空闲及建连超时
│       ├── Guardian 自动审核、OAuth 账号定时预热
│       ├── 额度重置卡（限开启自动重置的账号）· 账号留空的项目跟随平台，到期前优先使用，其次判断周额度剩余上限和 7d 自然重置剩余时间（平台默认不限制，可选至少 1 天至至少 6 天）
│       └── Codex 桌面端与 CLI 最低版本、请求隐私规则
├── 网关流量监控 /admin/gateway-traffic · 请求总数、成功率、错误、Token、分钟趋势
└── IP管理 /admin/proxies · 代理增改、批量添加、备用代理、连通性与质量检测
~~~

站点按积分充值。上游账号的过期时间首次取自凭证，刷新凭据时保留原值。账号列表的移除操作统一进入归档，只有在归档账号中永久删除才会清除账号、凭据和定时任务。历史账单保留。

### 用户与业务

~~~text
用户与业务
├── 用户管理
│   ├── 用户列表 /admin/users
│   │   ├── 新建、编辑、启停、批量操作、归档用户恢复
│   │   └── 积分增减、余额历史、密钥、可用分组、配额、自定义属性
│   └── 积分变动 /admin/users/point-changes · 按用户、方向、日期查询余额和变动原因
├── 工单管理 /admin/tickets · 筛选、回复、更新状态、审核和重试退款
├── 订单管理
│   ├── 支付概览 /admin/orders/dashboard · 收入趋势、支付方式、用户排行
│   ├── 订单管理 /admin/orders · 订单详情、取消、重试、删除、退款及进度查询
│   └── 支付设置 /admin/orders/settings
│       └── 支付渠道、金额与费率、订单规则、展示与帮助
├── 兑换码 /admin/redeem · 批量生成与修改、复制、导出、删除
├── 优惠码 /admin/promo-codes · 创建、编辑、复制注册链接、使用记录、删除
├── 邀请返利
│   ├── 邀请记录 /admin/affiliates/invites
│   ├── 返利记录 /admin/affiliates/rebates
│   ├── 提取记录 /admin/affiliates/transfers
│   └── 返利设置 /admin/affiliates/settings · 比例、接收方、冻结期、上限、绑定奖励
└── 公告 /admin/announcements · 编辑、定向发布、通知方式、预览、阅读状态
~~~

### 监控与审计

~~~text
监控与审计
├── 使用记录 /admin/usage · 全部、普通用户、管理员，支持筛选、排行、导出和清理
│   ├── 用户使用记录 /admin/usage/users（直达）
│   └── 管理员使用量 /admin/usage/admin（直达）
├── 运维监控
│   ├── 监控面板 /admin/ops
│   │   ├── 监控概览 · 并发、切换率、吞吐量
│   │   ├── 请求分析 · 延迟、错误趋势与分布、请求详情
│   │   ├── 告警中心 · 告警事件和规则
│   │   └── 系统日志
│   └── 运维监控设置 /admin/ops/settings · 实时采集、查询模式、采集间隔、运行与策略设置
├── 安全审计
│   └── 内容审核 /admin/risk-control
│       ├── 配置审核范围、运行参数、拦截响应、风险阈值、关键词和留存规则
│       └── 文本与图片试审、审核日志、解封用户、清理命中记录
└── 操作日志 /admin/audit-logs · 条件筛选、请求详情、清理日志
~~~

### 系统配置

~~~text
系统配置
└── 系统设置
    ├── 平台设置 /admin/settings/platform
    │   ├── 站点与链接 · 名称、标识、首页、站点与 API 地址
    │   └── 布局 · 首页样式、表格分页等
    ├── 功能管理 /admin/settings/features
    │   ├── 启用与用户可见性 · 可用渠道、支付、工单中心、邀请返利
    │   └── 启用开关 · 风控中心（内容审核）、运维监控
    ├── 访问与用户 /admin/settings/access
    │   └── 注册与安全、登录方式、用户默认值、管理密钥
    ├── 网关与调度 /admin/settings/gateway
    │   └── 调度与探测、转发与用量、冷却与重试、客户端策略
    ├── 邮件与运维 /admin/settings/operations
    │   └── 邮件投递、通知提醒、数据备份
    └── 系统更新 /admin/settings/updates · 检查版本、更新、回滚、重启
~~~

## 授权与支付流程

~~~text
第三方登录
├── 通用回调 /auth/callback（别名 /auth/oauth/callback）
├── 微信回调 /auth/wechat/callback
├── 钉钉回调 /auth/dingtalk/callback
│   └── 补全邮箱 /auth/dingtalk/email-completion
└── OIDC 回调 /auth/oidc/callback

充值支付
├── 微信支付授权回调 /auth/wechat/payment/callback
├── 二维码支付 /payment/qrcode（需登录并开启支付）
├── Stripe 支付 /payment/stripe
│   └── 支付弹窗 /payment/stripe-popup
├── Airwallex 支付 /payment/airwallex
└── 支付结果 /payment/result · 查询订单状态
~~~

## 显示条件

| 入口 | 显示与访问规则 |
| --- | --- |
| 积分充值、邀请返利 | 常规模式保留顶部入口，用户侧关闭时页面显示关闭状态。 |
| 我的订单、可用渠道 | 顶部导航按对应的用户侧开关显示。普通用户直达关闭的功能时转到 `/feature-unavailable`。 |
| 工单中心 | 开启时可新建。关闭后有历史工单的用户仍可进入查看。 |
| 支付、返利、运维监控 | 管理侧的支付概览和订单列表、三类返利记录、监控面板随对应开关显示。各自的设置入口保留。 |
| 简易模式 | 顶部保留仪表盘、API 密钥及已配置的用户自定义页。管理侧保留仪表盘、账号管理、平台网关、网关流量、IP管理、工单管理、使用记录、安全审计，并提供 API 密钥和网关设置快捷入口。 |
| 仅后台模式 | 普通用户访问受保护页面时转到登录页，管理员可进入管理端。 |

未匹配路径由 `/:pathMatch(.*)*` 处理，显示 404 页面。

## 兼容跳转

| 入口或旧地址 | 当前目标 |
| --- | --- |
| `/` | `/home` |
| `/admin` | `/admin/dashboard` |
| `/admin/settings` | `/admin/settings/gateway` |
| `/admin/affiliates` | `/admin/affiliates/invites` |
| `/admin/accounts/usage` | `/admin/usage/users` |
| `/admin/accounts/admin-usage` | `/admin/usage/admin` |
| `/settings/upstream?provider=openai` | `/admin/platform-gateway?provider=openai` |
| `/admin/channel`、`/admin/channels`、`/admin/channels/pricing` | `/admin/gateway-traffic` |
| `/admin/channels/monitor`、`/admin/channels/monitor/settings`、`/admin/settings/features/channel-monitor` | `/admin/gateway-traffic` |
| `/admin/settings/features/available-channels` | `/admin/settings/features` |
| `/admin/settings/payment`、`/admin/settings/features/payment` | `/admin/orders/settings` |
| `/admin/settings/features/risk-control` | `/admin/risk-control` |
| `/admin/settings/features/affiliate` | `/admin/affiliates/settings` |
| `/admin/settings/features/ops-monitoring` | `/admin/ops/settings` |

## 维护依据

页面变更时同步更新对应分支、显示条件、跳转和日期。按[路由与权限](../frontend/src/router/index.ts)、[顶部导航](../frontend/src/components/layout/AppTopNav.tsx)、[管理侧栏](../frontend/src/components/layout/AppSidebar.tsx)、[功能管理](../frontend/src/views/admin/FeatureManagementView.tsx)和[页面实现](../frontend/src/views)核对。历史变更见[页面功能基线](page-inventory.md)。
