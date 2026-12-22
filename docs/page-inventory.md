# 页面功能基线

## 2026-12-21 分组颜色与策略精简

管理员的分组表格和移动卡片在名称后单列「分组颜色」，显示色块与 HEX，保留原有选色器和颜色回退规则。按维护者要求，分组不再提供推理强度上限、超限访问控制、推理强度映射或固定账号获取 Codex Model Manifest。新建和编辑忽略这些旧参数，读取不返回，普通编辑和复制不保留这些字段。历史配置不再控制请求，模型展示和账号级设置仍独立生效。无需数据库迁移。见[定向验证](test-report.md#2026-12-21-分组颜色与策略精简)。

快速查看当前菜单、页面路径、主要操作与显示条件，见[页面功能树](page-tree.md)。

## 2026-12-21 管理端页面布局

35 个管理端页面路由直接或通过共享组件使用统一布局。筛选与操作按需分行，列表页复用表格滚动区和分页，设置页与仪表盘按正文排布，不加重复页标题。运维告警事件、规则、Token 统计、系统日志及请求详情统一由 DataTable 渲染桌面表格与移动卡片。未调整入口、权限或接口；验证范围、前后截图和回退方式见[测试记录](test-report.md#2026-12-21-管理端布局与控件统一)。

## 2026-12-21 账号收益

账号收益按账号、平台、订阅档位与收益周期查询，默认本自然周。列表保留过期时间。详情、每日图表与归档账号展示积分收益和上游计费。迁移 0473 移除订阅周期成本设置表和每日汇总的毛利字段，停用成本设置接口、状态和到期状态筛选。历史导入源快照保留。回退使用镜像 `543fb9f884b7` 和备份 `before-simplify-account-profit-0473.sqlite`，恢复前核对备份后新增的流水及配置。

## 2026-12-21 账号监控

账号监控按账号筛选可用操作，前三项直接显示，其余收进「更多」。OAuth 主账号的刷新授权、重新登录授权和退出会话位于「更多」中。

当前分组支持按名称、订阅档位、账号类型和状态组合查询，切换档位或类型回到第一页，类型默认全部，可选 OAuth 或 API Key。测试账号连接、设置模型归因和开始归因测试以当前账号为目标，刷新授权、重新登录授权和退出会话仅适用于 OAuth 主账号。行内操作保留跨页勾选。

手动测试账号连接移至账号监控，按行选择模型并查看流式结果。文本测试默认使用糖果题，要求只返回整数，参考答案为 29。文本与图片的自定义提示词分别保存。

模型归因测试历史仅记录已完成和失败的测试。跳过、取消及进行中的任务仅显示当前状态，历史记录总数与分页使用同一筛选条件。

## 2026-12-21 账号列表

账号列表移除创建 Spark 影子账号的行内操作、确认框及创建接口。既有影子账号及主从关系保留，旧库仍可恢复关联。回退至镜像 `bc2a18aa94fa` 可恢复创建功能。

账号列表移除 Privacy 状态筛选和自动刷新。手动刷新、批量修改和导出沿用页面当前的筛选条件。行内「更多」按账号类型、可恢复状态和用量限制显示，空菜单隐藏。

账号列表移除 TLS 指纹模板和错误透传规则的入口、编辑控件与管理接口，网关按默认逻辑处理上游错误。历史配置仅保留在原库及旧库导入流程中，回退至镜像 0269f6c4cbe0 可恢复原功能。

账号列表移除定时测试与复制账号，包括操作菜单、管理接口、计划执行任务和对应迁移入口。保留账号监控中的手动连接测试、模型归因计划和分组复制。已复制的账号及历史测试记录保留在原库。回退至旧镜像后，原启用的计划可恢复执行。

API Key 账号移除生图尺寸档位，网关按不限档位调度。迁移 0471 清理存量及归档 API Key 账号的尺寸配置，导入时丢弃旧字段。OAuth 账号仍可配置尺寸档位。恢复旧设置需回退版本并还原升级前备份。

OpenAI API Key 账号的创建、编辑和批量操作移除手输白名单模型、池模式、自定义错误码、请求头覆写、临时不可调度规则、自动透传、图片桥接与 URL 转码、WS、Responses 与端点能力、自动探测上游倍率、长上下文计费、忽略 default 降级、Compact 及其映射、5h/7d 自动暂停开关、7d 阈值及过期自动暂停。保留常规模型映射、5h 阈值和上游费用限额。迁移 0470 清理存量 API Key 账号的对应设置，含归档账号。恢复原配置需回退版本并还原升级前备份。

移除账号保护、保护策略、诊断策略、请求完整性模式及对应的 `anti-degrade` 管理接口。并发按账号配置执行。迁移 0469 删除旧策略快照，启动时分批清理全部账号（含归档）的加密策略字段。导入时丢弃旧字段。回退代码无法恢复已删除的策略。

## 2026-12-21 平台网关

核心资源新增管理员入口 `/admin/platform-gateway`。选择 OpenAI 后进入 `?provider=openai`。配置通过 `GET/PUT /api/v1/admin/platform-gateway/openai` 读取与保存，修订号冲突返回 409。迁移 0468 在 panel_settings 新增配置与预热调度时间。回退用升级前的镜像与 SQLite 备份。原设置中的调度摘要继续读取部署策略。

请求身份和路由头用于 OAuth，位置覆盖用于网页搜索工具。Responses 支持按字段顺序移除、替换或拦截。新预热默认关闭，按服务时区执行。重置卡策略在已有自动重置检查时执行，仅适用于开启自动重置的账号。

额度重置卡按账号优先、留空跟随平台的顺序逐项读取。到期前使用优先，分钟数为 0 时关闭该条件。周额度不足时，剩余额度上限和自然重置最短剩余时间必须同时满足。每一天按 24 小时计算，平台 `weekly_min_reset_days` 默认为 0（不限制），下拉可选「不限制」及「至少 1 天」至「至少 6 天」。历史值 7 仅回显。账号设置可清空，明确选择 0 表示不限制天数。已有 7d 已用阈值换算为剩余上限显示。旧 5h 用卡字段仅兼容读取历史数据。

## 2026-12-21 平台设置、生图工作台与使用说明

平台设置移除自定义菜单编辑区，已有菜单数据和自定义页面继续可用。删除生图工作台页面、专用客户端、收藏及历史管理模块，保留通用图片网关和本地历史数据。移除使用说明阅读页、管理页、旧路由、开关、后端接口和旧库导入步骤。历史说明内容保留在数据库中。可用镜像 `9541c571df6b` 回退至本轮修改前的运行版本。

## 2026-12-21 账号过期时间

账号列表、账号监控、过期筛选和调度统一读取 `expires_at`。新建时手填日期优先，留空则取首次凭证中的订阅到期时间，缺失时留空。凭证刷新、重新授权和更新已有账号的 Codex 会话均保留过期时间。管理员可编辑或清空日期，也可从当前时间与原过期时间中较晚者起续期 30 天，或指定本地日期的 23:59:59。Spark 子账号跟随主账号。

迁移 0472 优先保留有效的原订阅截止时间，缺失时沿用原过期时间，合并后删除旧列。回退应配合镜像 `f4bc1b834494` 和备份 `before-unified-expiry-0472.sqlite`，恢复前核对备份后的数据变更。

## 2026-12-21 账号监控

迁移 0466 将自动巡检默认值改为关闭，升级时一次性关闭旧开关，保留最近统计和手动巡检入口。管理员重新开启后按已保存的设置运行。回退至 0465 使用镜像 `6b360e588792` 与 `before-monitor-default-off-0466.sqlite`，恢复前核对备份后的数据变更。

账号监控 `/admin/accounts/monitor` 默认选中首个 OpenAI 分组。无分组时仅显示「当前没有分组」。表格支持跨页勾选，切换分组清空勾选。上方提供批量设置模型归因、归因测试、刷新授权、重新登录授权和退出会话。账号列表 `/admin/accounts` 的「批量添加账号」先配置批次，再录入 API Key 或逐个授权 OAuth 账号。批次配置移除上游请求 ID 响应、自动透传、WS 模式、长上下文计费、Codex 官方客户端限制与指纹收敛、Compact 模式及专属映射、过期自动暂停调度、生图尺寸档位和临时不可调度。迁移 0465 保存巡检开关及最近统计。回退使用原镜像 454150492f16 和 before-account-monitor-0465.sqlite，需核对切换后变更的授权与账单。

## 2026-12-21 归档账号

归档账号按名称或 ID 搜索。管理员可直接查看最近一次已完成或失败的归因测试及累计积分收益，展开单行查看只读登录资料、测试详情、本周、近 30 天及累计收益。API Key 仅显示上游地址与掩码，关联账号显示主账号。归档期间暂停归因数据的定期清理，恢复后沿用原保留期。资料按归档版本单独读取。

账号列表的单条及批量操作改为归档。旧删除接口兼容归档语义。/admin/accounts/archive 供管理员查阅、恢复和确认永久删除。历史软删除账号纳入归档，早期已清除的分组和定时任务无法重建。迁移 0464 将账单关联到仅含 ID 和平台的历史标识，保留结算依据。回退使用原镜像 597ff42baf47 和升级前备份 before-account-archive-0464.sqlite，需先对账切换后的新增流水和账号操作。

## 2026-12-21 安全审计仅保留内容审核

管理员通过 /admin/risk-control 配置内容审核。按维护者要求移除提示词审核页面、接口、网关拦截、后台任务和导入字段。迁移 0463 移除专用配置及临时队列正文，旧任务、来源和事件表转为历史归档。回退使用原镜像 20277b6d3e59 与切换前备份 before-retire-prompt-audit-0463.sqlite，并核对切换后新增流水。

## 2026-12-21 移除用户消费等级

维护者要求取消等级倍率。移除用户等级管理、分配、默认规则、仪表盘等级和公告等级定向。新请求按分组倍率与适用的动态优惠计算，已结算账单保留。旧公告等级条件失去匹配能力。迁移 0462 取消注册自动分配，保留历史表。回退使用原镜像 06ce65d4145e 和切换前备份，先核对切换后新增用户及流水。

## 2026-12-21 管理端网关流量监控

按维护者要求移除渠道管理、定价、监控及其配置页面和管理接口，旧页面跳转到管理员专用的 /admin/gateway-traffic。监控沿用运维监控开关和请求快照。保留用户端可用渠道、分组默认价格查询及已有网关路由、计价数据。无需迁移，回退可用原镜像 c55c601a366c 与原数据卷。

## 2026-12-21 全站统一积分充值

按维护者要求取消站点类型。仅隐藏选择器仍允许套餐与赠送流程进入订阅结算，因此移除订单套餐管理、订阅购买、默认赠送、订阅兑换、到期任务及订阅分组计费入口。支付开关独立控制在线充值。用户调用按钱包积分计费，保留赠送积分及原有额度限制。上游 OpenAI 账号的订阅身份与用户计费分开处理。

旧订阅分组暂停接入，管理员可编辑为普通分组后恢复使用。历史订单、原有权益记录、对账及旧库导入继续保留，原权益不自动折算为积分。无需变更数据库结构。回退可恢复镜像 `4e450bfb0a29` 与原挂载，单独核对切换后人工调整的分组。移除 `/admin/orders/plans`，剩余 87 条路径，含 72 条页面路由和 15 条重定向。按要求仅重编译并启动 Docker。

## 2026-12-21 移除模型广场与法律文档

按维护者要求下线页面及配套功能。仅隐藏导航仍可通过直达路径访问，因此移除 `/model-plaza`、`/admin/model-plaza/settings`、`/legal/:documentId`、`/admin/settings/compliance` 和旧跳转 `/admin/settings/features/model-plaza`。同步撤下首页入口、功能开关、登录与注册协议确认、文档编辑、`/api/v1/model-plaza` 及相关公共和管理设置字段。路径由 93 条减至 88 条，含 73 条页面路由和 15 条跳转。

沿用原数据卷和历史设置表，保留旧库导入能力。网关模型列表、可用渠道及独立的管理员历史回执接口继续按原权限提供。无需迁移，回退可使用原镜像 `fdf54901de2d` 与现有挂载。按要求仅做 Docker 重编译和启动，跳过测试。

## 2026-12-20 网关执行架构

原有用户 Key、管理端账号与分组、网关设置和用量页沿用既有入口及 OpenAI 数据。后端 API 路径和开关见[网关说明](openai-gateway.md)，隔离环境核对结果见[定向记录](test-report.md#2026-12-20-openai-网关执行架构移植)。

## 2026-12-20 页面布局与组件升级

按当前路由表统计，93 条路径包含 16 条重定向与 77 条页面路由，共用 69 个视图。将 `@asukacc/liquid-sc` 从 0.2.0 升至 0.5.0。移除共享布局及分组、设置、工单等页面的重复标题和说明，页面名称用于导航和主区域的无障碍标签。列表页合并操作和筛选，短表分页跟随数据，仪表盘、登录、支付与文档调整窄屏布局。

本地镜像 `ae32d1f247e6` 的 77 条页面路由已在 1366px 与 375px 宽度下预览，页面主容器横向溢出 0 条。预览使用公共访问及管理员会话，安装、支付、模型广场、提示词审计和返利等受限状态使用浏览器内临时配置或示例数据。回调及支付页仅查看无外部参数时的状态。TypeScript 编译检查和镜像构建完成，健康端点返回 200。按要求跳过业务回归。回退可使用修改前镜像 `997c75df00d9` 和原挂载卷。

## 2026-12-20 移除用户端「我的订阅」与管理端「订阅管理」

按维护者要求，移除 `/subscriptions` 与 `/admin/subscriptions` 的路由、菜单、进度、轮询及自助和管理接口。撤下用户套餐列表，关闭自助购买和续费。保留独立的订单套餐配置、原有权益及历史订单，沿用现有数据表。前端路径从 95 条减至 93 条，其中管理路径从 56 条减至 55 条。回退可使用前一版镜像和原有数据卷。按要求跳过测试。

## 2026-12-20 移除生图工作台

按维护者要求，移除 `/image-workbench` 路由、个人导航与功能管理开关。工作台的生图、编辑、任务、收藏和历史管理界面随页面一并下线。路由由 96 条减至 95 条，含管理路径 56 条。保留其他客户端共用的图片网关接口、已有任务和浏览器本地记录。回退时恢复本次前端改动并重新构建镜像。按要求跳过测试。

## 2026-12-20 更正页面隐藏范围

恢复生图工作台、邀请返利和积分充值的个人导航。缺少生图开关时默认显示工作台。返利与充值按各自权限和开关加载内容，关闭时在原路径显示状态并向管理员提供功能管理链接。

以维护者最新说明为准，仅移除用户端「渠道状态」`/monitor`。取消其他页面的统一屏蔽，恢复管理端「渠道监控」、渠道定价、订阅、登录与合规及原网关范围过滤的入口，按原权限及已配置的开关显示。路由表由 61 条增至 96 条（含重定向），其中管理路径由 30 条增至 56 条。仪表盘周额度卡片、重复设置导航和部署确认弹窗沿用此前的精简。复用原数据表与接口，无需迁移。可回退至前一版镜像。按要求跳过测试。

## 2026-12-20 渠道状态与仪表盘周额度

按维护者要求，清理已由范围过滤器屏蔽的渠道状态菜单、监测设置和路由定义，移除 `/admin/dashboard` 的「账号周额度」卡片、首次请求和 30 秒轮询。范围内共 61 条路径，其中管理路径 30 条。保留历史数据和额度接口，无需迁移。回退时恢复本次前端改动并重建镜像。按要求跳过测试。

## 2026-12-20 移除登录与合规设置入口

按维护者要求，使用共享范围过滤器同时撤下侧栏的「登录与合规」和直达路径 `/admin/settings/compliance`。范围内路径由 62 条减至 61 条，管理路径由 31 条减至 30 条。保留已有登录协议配置和公开文档，回退时移除该过滤项并重建前端。按要求跳过本轮测试。

## 2026-12-20 渠道定价、用户订阅与设置导航

移除渠道重定向、渠道定价、我的订阅、订阅管理和订阅套餐共 5 条路径。范围内路径由 67 条减至 62 条，其中管理路径由 35 条减至 31 条。系统设置入口由侧栏提供，页面内保留各主题切换，删除重复的「系统设置」导航栏。分组编辑器通过 `/api/v1/admin/groups/model-pricing` 查询目录价。

## 2026-12-17 React 前端切换

原 368 个单文件组件均有同路径 TSX 实现。97 条路径定义与迁移前一致，当前范围内保留 67 条，其中 35 条管理路径。其余 30 条继续由原有范围过滤器排除。文件对应关系和路由数量仅统计源码。历史条目中的组件后缀对应当前同名 TSX。[入口和路由说明](../frontend/README.md)


## 2026-12-17 OpenAI 网关与业务范围调整

当前范围以[OpenAI 网关说明](openai-gateway.md)为准。管理员在设置的网关页只读查看部署策略。原高级调度控件撤下。普通用户及管理员菜单、直达路由同步过滤退役模块，保留历史文件供回退。下方历史页面清单不代表当前可达性。未运行页面验收，未采集截图。

## 2026-12-17 管理员手动测试连接

[Docker 27 至 29](test-report.md#2026-12-17-openai-连接弹窗与-docker-27-至-29)的连接弹窗只接受 OpenAI 账号。遵循模型目录及别名顺序，切换时清除旧选择。桌面和手机验证默认测试与重试，图片和 Compact 由前端单测覆盖。

`/admin/accounts` 行菜单中的普通订阅文本测试支持旧 `session` 无种子、严格完整性模式。原页面仍使用 `default` 模式，接收开始、内容、错误和完成事件。成员无权发起。真实订阅接口成功 1/1，桌面与手机失败展示、权限、边界及[合成事件重试](test-report.md#连接测试重试与管理操作)复测 7/7，均余 0（100.0%）。[Docker 26 记录](test-report.md#docker-26-真实订阅连接测试)。带种子身份、受保护的图片与 Compact、影子账号和定时任务成功路径未在本项验收。

## 2026-12-17 账号与代理编辑

`/admin/accounts` 单条与批量修改、关联代理资料更新均保留退役平台的既存用量快照。仅 OpenAI 可用于调度。[Docker 25 编辑、备份及离线账号检查](test-report.md#docker-25-定向检查) 21/21，余 0（100.0%）。[资料、通知、公告和用量等原页面操作](test-report.md#docker-24-页面补测与公告复测)通过 13/13，余 0（100.0%），公告删除通过按标题筛选复测。

`/admin/proxies` [原页面编辑](test-report.md#代理原页面复测)、[代理与公告补测](test-report.md#docker-25-代理与公告补测)复测去重分别为 1/1、6/6，均余 0（100.0%）。[账号批量编辑](test-report.md#docker-25-批量操作) 4/4、[个人 Key 权限与停用](test-report.md#docker-25-真实账号与个人-key) 5/5，均余 0（100.0%）。仅覆盖列明的字段与操作。

## 2026-12-17 OpenAI 账号目录与页面复测

`/admin/accounts` 的列表与详情均只投影 OpenAI 运行字段，保留自定义端点与模型别名。历史用量索引失效后重启仍可读，密封凭据与归档索引保持原样。[Docker 24 账号目录](test-report.md#docker-24-安装恢复与补充检查) 3/3、[真实账号离线复测](test-report.md#真实账号离线复测) 3/3、[改密、指南与 MCP](test-report.md#2026-12-17-docker-24-支付与原页面操作) 14/14，均余 0（100.0%）。真实文本生成与结算见 [Docker 24](test-report.md#docker-24-真实文本复测)。

## 2026-12-16 注册额度与调度设置

`/admin/settings/gateway` 调度阈值的界面、保存、读回和实际调度仅使用 OpenAI。`/admin/settings/access` 全局和登录来源额度只读写 OpenAI。设置接口拒绝旧 Grok 网关字段和混合写入，旧配置保留在库中。Docker 23 桌面与手机的设置检查 6/6，页面入口渲染 162/162，均余 0（100.0%）。[结果与复现](test-report.md#2026-12-16-openai-注册额度与-docker-23)

## 2026-12-16 OpenAI 账号编辑

`/admin/accounts` 仅编辑 OpenAI。模型预设、同步及监控绑定不再回退到旧平台。历史模型别名可读，已有自定义端点保留。导入账号优先级可以是 0，现允许原值保存。管理员桌面与手机的改名及读回、普通用户直达及写入拒绝均已在 Docker 21 通过。[测试记录](test-report.md#2026-12-16-openai-账号编辑与-docker-21)

| 编辑区 | 1280 px | 390 px |
| --- | --- | --- |
| Docker 20 | [优先级](evidence/openai-account/before-priority-1280.png) · [目录](evidence/openai-account/before-1280.png) | [优先级](evidence/openai-account/before-priority-390.png) · [目录](evidence/openai-account/before-390.png) |
| Docker 21 | [优先级](evidence/openai-account/after-priority-1280.png) · [目录](evidence/openai-account/after-1280.png) | [优先级](evidence/openai-account/after-priority-390.png) · [目录](evidence/openai-account/after-390.png) |

两版目录均为收窄后效果。优先级输入的范围变化由浏览器有效性和保存结果验证，截图只记录控件布局。

## 2026-12-16 设置保存

`/admin/settings/gateway` 的调度阈值只显示 OpenAI，随网关分区保存。退役的用量开关及设置请求已移除。`/admin/settings/access` 的全局和登录来源额度只发送 OpenAI，每个窗口可清空，显式零值保留。两处分开保存，避免提交不可见的默认值覆盖刚修改的调度阈值。[浏览器验证](test-report.md#2026-12-16-设置保存与-docker-19)

| 调度阈值 | 桌面 | 手机 |
| --- | --- | --- |
| 修改前 | [1280 px](evidence/openai-settings/before-1280.png) | [390 px](evidence/openai-settings/before-390.png) |
| 修改后 | [1280 px](evidence/openai-settings/after-1280.png) | [390 px](evidence/openai-settings/after-390.png) |

## 2026-12-16 个人 Key 导出

旧逻辑可能在无法识别分组时直接向错误的客户端导出。现在仅已绑定 OpenAI 分组的 Key 开放 CCS 确认和配置，其他 Key 只提示先分配分组，不改旧关联。保留自定义模型、子模型、路径、WS、目录、OpenCode 和按组开启的 Messages 配置。下图只截取合成站点的配置选项，正常 OpenAI 的交互保持一致。[验证记录](test-report.md#2026-12-16-个人-key-导出与-docker-18)

| 配置确认 | 桌面 | 手机 |
| --- | --- | --- |
| 修改前 | [1280 px](evidence/key-export/before-1280.png) | [390 px](evidence/key-export/before-390.png) |
| 修改后 | [1280 px](evidence/key-export/after-1280.png) | [390 px](evidence/key-export/after-390.png) |

## 2026-12-16 OpenAI 分组

创建和编辑分组直接使用 OpenAI，去掉平台选项、筛选、分组列表平台列和复合路由弹窗。新手引导从名称跳到倍率。创建时模型候选省略平台或传空白，均按 OpenAI 返回。显式指定已移除平台不返回候选。保留账号复制、模型转发、推理强度、图片计费、Live 及 Messages 映射。[测试结果](test-report.md#2026-12-16-openai-分组定向回归)

| 创建分组 | 桌面 | 手机 |
| --- | --- | --- |
| 修改前 | [1280 px](evidence/openai-groups/group-before-1280.png) | [390 px](evidence/openai-groups/group-before-390.png) |
| 修改后 | [1280 px](evidence/openai-groups/group-after-1280.png) | [390 px](evidence/openai-groups/group-after-390.png) |

## 2026-12-15 OpenAI 单平台

管理员新建账号只提供 OpenAI 的 OAuth 与 API Key，重新授权支持授权码和单个刷新令牌。用量页保留 OpenAI 额度窗口和 API Key 统计。删除其他平台的专属控件，避免提交已下线的授权和探测请求。分组、渠道和监控使用相同平台范围，自 2026-12-16 起创建和编辑分组固定为 OpenAI，移除平台筛选、切换和复合路由管理。旧平台记录在授权备份和对账中保留。[范围与回退](rewrite-plan.md#2026-12-15-运行平台仅保留-openai) · [验证记录](test-report.md#2026-12-15-openai-单平台定向回归)

| 管理操作 | 桌面 1280 px | 手机 390 px |
|---|---|---|
| 账号管理 → 添加账号 → 平台 | [改前](evidence/openai-only/account-platforms-before-1280.png) · [改后](evidence/openai-only/account-platforms-after-1280.png) | [改前](evidence/openai-only/account-platforms-before-390.png) · [改后](evidence/openai-only/account-platforms-after-390.png) |

## 历史增量记录

2026-12-15 · [v0.0.103 增量说明](rewrite-plan.md#2026-12-15-增量迁移目标-v00103)。分组管理 → 分时动态倍率 → 适用模型。此处按最终发出的模型计费，旧下拉合并公开别名与目标容易选错。现只提供目标与全部模型选项，已有别名保留在本条规则中，候选成功加载后提示重选。加载失败仍保留原值。普通用户无权读取管理候选，公开模型入口不变。

|页面|桌面 1280 px|手机 390 px|
|---|---|---|
|分时优惠适用模型|[变更前](evidence/v103/rates-before-1280.png) · [变更后](evidence/v103/rates-after-1280.png)|[变更前](evidence/v103/rates-before-390.png) · [变更后](evidence/v103/rates-after-390.png)|

2026-12-15 · [v0.0.102 增量说明](rewrite-plan.md#2026-12-15-增量迁移目标-v00102)。管理员在分组的分时动态倍率中可选全部模型或精确模型 ID。候选加载失败时保留已配置别名。普通用户首页按同一分组的不同适用范围显示优惠。批量编辑将修改范围与严格模式值分行，便于手机操作。

|页面|桌面 1280 px|手机 390 px|
|---|---|---|
|账号批量编辑|[变更前](evidence/v101/strict-before-1280.png) · [变更后](evidence/v101/strict-after-1280.png)|[变更前](evidence/v101/strict-before-390.png) · [变更后](evidence/v101/strict-after-390.png)|
|首页优惠|[变更前](evidence/v101/offers-before-1280.png) · [变更后](evidence/v101/offers-after-1280.png)|[变更前](evidence/v101/offers-before-390.png) · [变更后](evidence/v101/offers-after-390.png)|

2026-12-15 · [v0.0.101 增量说明](rewrite-plan.md#2026-12-15-增量迁移目标-v00101)。OpenAI 新建及导入默认不启用严格模式，编辑保留观察值，批量修改须明确选中。分组的分时动态倍率可逐条选择叠加用户倍率，用户首页仅列可用分组及有效订阅，显示优惠公式。系统设置中登录资料读取和写入分开授权。菜单与四平台范围不变。

2026-12-14 · [v0.0.99 增量说明](rewrite-plan.md#2026-12-14-差异落点与回退)。账号管理支持批量归因计划、重置券和中转档位设置。用量页补齐用户名及图片费用，邀请设置分别编辑双方奖励及有效期。沿用本地账号保护与诊断、原有四平台范围。[批量操作前](evidence/v99/billing-before-1280.png) · [批量操作后](evidence/v99/billing-after-1280.png) · [归因计划](evidence/v99/attribution-after-390.png) · [邀请奖励前](evidence/v99/rewards-before-390.png) · [邀请奖励后](evidence/v99/rewards-after-390.png)

模型广场设置使用独立表单。管理员可查看实际开放状态，设置登录要求，编辑或预览广场顶部的 Markdown 价格说明。启用和发布仍由功能管理入口控制。[桌面](evidence/plaza-settings/after-1280.png) · [手机](evidence/plaza-settings/after-390.png)

管理员工单和个人工单共用列表与会话详情。宽屏可边浏览工单边回复，窄屏在列表和详情之间切换。搜索及筛选位于列表区，工单资料可展开查看。退款审核、回复和状态操作仍按工单权限显示。[桌面](evidence/ticket-design/after-detail-1280.png) · [手机](evidence/ticket-design/after-detail-390.png)

2026-12-04 已完成全站 81 个直接渲染页面路由的布局结构重优化，并在桌面 1280 px 与手机 390 px 复验全部 162 组视口渲染（零横向溢出、零脚本报错）。全站统一采用「页头标题与 `#header-actions` 操作区 → `.toolbar-surface` 筛选工具面 → 实底表格/阅读卡片 → 分页/底部表单保存区」结构，修复了 Tailwind v4 样式层叠、渐变变量、浅色输入框边框、主按钮文字对比度及宽表空态偏移问题。巡检基线见[页面巡检记录](evidence/liquid-layout/routes.json)，本轮前后对比截图见 [测试记录](test-report.md#2026-12-04-全页布局结构重优化)。

运维监控默认显示健康分、请求量、SLA 和请求错误率，详细指标和系统资源可展开。运维设置按监控采集、告警运行、通知与策略进入。系统设置沿用六个保存分区，在分区内按主题切换表单；订单支付分为支付渠道、金额与费率、订单规则、展示与帮助。页内切换保留草稿。

账号管理页保留 OpenAI、Antigravity、DeepSeek、TypeSafe / Jev。新增与筛选共用平台清单，默认新增 OpenAI。退休平台的历史备份继续支持导入和导出；常规管理列表、选号和定时探测只涉及这四个平台。

**管理员 / 账号保护开关及审计日志。** 提交关闭保护但未确认时，返回确认错误，管理员可按账号和失败状态查到该次操作的开关值与确认值。审计记录省略此操作的原始请求体。

**管理员 / 账号连接测试与模型指纹。** 普通 OpenAI API Key 在仅设置完整性观察或严格模式时可继续探测。OpenAI 订阅凭据涉及身份改写，另行验收。非法配置在开始探测前返回配置错误。

**当前范围。** Grok 账号管理专属页面操作、专属账号任务和相应的历史待验收项已移出本轮。共用账号导入、分组关系、历史账务和 Grok 网关继续在范围内。下面的原页面记录保留用于追溯。

**账号管理 / Grok 浏览器授权。** 管理员粘贴回调时，完整回调的查询参数按字段解码，可从重复参数中读到首个可解码值。缺失状态时仍可在同一会话重新粘贴。手工输入的独立查询串有无效转义或未编码分号时，按原版回退到裸授权码处理。[回调实现](../src/accounts/refresh/grok/browser.rs)

**个人 Key / Live 钱包余额准入。** 迁移旧站配置后，低于最低余额的建会请求在设备证明步骤前被拒绝；余额达到门槛时可继续其余检查。钱包金额按八位小数比较。[共享网关准入](../src/personal_keys/gateway/eligibility.rs)

**个人 Key / OpenAI Live 的 JSON 与表单入口。** 两种请求均接受 SDP 和会话配置，保留 SDP 换行及会话扩展字段。配置模型转发时，改写后的会话用于内容审核。[Live 请求处理](../src/personal_keys/gateway/live/request.rs)

**个人 Key / OpenAI Live 建会。** 会话中的顶层模型先应用分组转发规则，再连同嵌套会话及响应模型检查退役状态。两个建会入口均在内容审核和计费准入前返回模型错误。[建会入口](../src/personal_keys/gateway/live.rs)

**管理员 / Live 用量详情与切换对账。** 旧站实时音频可有正的原价和实收，即使输入、输出、缓存及图片的数量和费用都为零。恢复已扣费通话时，如果明细上出现这些项目的费用，迁移报告会单列涉及的通话数，供维护者回查旧站用量。[源库核对](../src/bin/easyapi-users/live_cache.rs)

**管理员 / 账号管理 → 编辑 Grok OAuth 账号 → 媒体资格。** 管理员及完整权限管理 Key 可查询和保存自动、启用、禁用三种模式。仅有账号读取和编辑权限的 Key 即使匹配该账号所属分组，也无权操作这两个接口。恢复自动后重新根据现有计费观察判定资格。[原编辑弹窗](../frontend/src/components/account/EditAccountModal.vue) · [服务端实现](../src/accounts/grok_media.rs)

**管理员 / 账号管理 → 账号分组。** 账号列表的分组列从 `groups` 读取名称，编辑操作使用 `group_ids`。分组软删除后如仍有绑定，账号接口保留该分组 ID、优先级及关联时间，可见分组列表只展示可读取的分组。对于完整权限管理员，列表与详情提供同一份关联数据。[原页面](../frontend/src/views/admin/AccountsView.vue) · [关联响应](../src/accounts/list/memberships.rs)

**管理员 / Live 历史用量与迁移。** 对旧站已扣费、尚未标记关闭的通话，恢复前逐条核对候选库中展示的原请求模型、上游模型、用户倍率及账号侧金额，并对照源记录的微秒时间。核对有差异时，本批补记关闭和名额释放一起回滚。[历史用量投影](../src/bin/easyapi-users/archive/live.rs) · [恢复校验](../src/bin/easyapi-users/live_cache/identities.rs)

**管理员 / 用户等级规则与成员弹窗。** 目录和详情展示规则的默认标记、成员数及引用数。原成员弹窗按邮箱或用户名搜索，用批量替换移入所选用户。重复提交只统计实际变更人数。管理员会话和完整管理 Key 可以操作，单授予用户读取权限的 Key 返回 403。[规则页面](../frontend/src/views/admin/UserLevelsView.vue) · [成员弹窗](../frontend/src/components/admin/user/LevelRuleMembersDialog.vue) · [后端入口](../src/user_directory/levels.rs)

**用户等级、折扣参与条件与管理员批量等级。** 七天消费按服务端时区回溯，在夏令时切换周可覆盖 167 或 169 小时。14 天和 30 天等级用各自窗口选档，折扣资格继续看七天消费。管理客户端的批量等级接口、用户等级页、模型广场、公告受众和网关选价均使用部署时区。原前端只在管理 API 客户端定义了批量等级读取方法。批量等级接口接受管理员和完整权限管理 Key，只有 `users.read` 权限的 Key 返回 403。[批量等级](../src/user_directory/levels/profiles.rs) · [用户页](../src/groups/repo.rs)

**分组管理与用户折扣 / 规则窗口、个人额度。** 管理客户端提供规则用量摘要接口，管理员及完整权限管理 Key 可读。摘要区分旧等级规则和绝对时间窗口，用户端按窗口、消费门槛及个人额度显示参与状态。旧共享额度按用户分别计算，同组不同用户分别累计。固定前端只在管理 API 客户端定义了 `getDynamicRateUsage`，页面验收另查用户折扣入口和管理员保存规则操作。[管理 API 客户端](../frontend/src/api/admin/groups.ts) · [规则摘要](../src/groups/dynamic_usage.rs) · [用户折扣](../src/groups/repo.rs)

**管理员 / 分组管理 → 今日、昨日与累计用量。** 用量列按服务端时区展示各组实收，单组统计另列请求数、Key 数和原价总额。在午夜调整时钟的时区，今日与昨日沿用固定版的本地日界，读取迁入的已汇总日期时按源库的截止时刻衔接明细。管理员会话及完整权限管理 Key 可查询两项数据；仅授予分组读取和仪表盘读取权限的 Key 访问这两个接口会收到 403。[原页面](../frontend/src/views/admin/GroupsView.vue) · [汇总实现](../src/usage_history/admin/group_summary.rs)

**管理员 / 分组管理 → 用户 RPM 覆盖。** 原弹窗从倍率列表读取用户和 RPM，保存时提交整组 RPM，清空后沿用分组默认限额。提交零表示该用户在本组免受分组 RPM 限制，用户全局限额仍生效。完整权限的管理 Key 可保存和清空；只有 `groups.read` 的 Key 可读取列表。旧的倍率写入接口按原契约返回停用原因。[原弹窗](../frontend/src/components/admin/group/GroupRPMOverridesModal.vue) · [管理接口](../src/groups/overrides.rs) · [网关限额](../src/personal_keys/gateway/eligibility.rs)

**管理员 / Gemini Google One 套餐与 Drive 用量。** 单账号刷新返回套餐、Drive 总容量、已用量和更新时间。批量入口省略选择时，先按名称和 ID 取前 1,000 个 Gemini OAuth 账号，再筛选 Google One。显式选择时按 ID 去重，忽略不存在和类型不符的账号。Drive 请求失败时，单账号按原版返回 500，批量明细可区分缺少访问令牌及 Drive 返回的 HTTP 状态。[固定版账号仓储](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/repository/account_repo.go#L1196) · [刷新接口](../frontend/src/api/admin/accounts.ts)

**管理员 / 账号管理 → 批量刷新凭据。** 原页面提交选中的账号 ID，接口汇总成功数、失败数和逐账号的错误及警告。总数按提交条数计算，已存在账号重复提交只执行一次，缺失账号每次出现都列入失败明细。完整权限自定义管理 Key 可调用同一入口，仅获单账号刷新权限时返回 403。[页面调用](../frontend/src/api/admin/accounts.ts) · [批量处理](../src/accounts/batch_refresh.rs)

**管理员 / OpenAI 账号刷新接口。** 对已存的 OpenAI OAuth 账号，管理员或完整权限管理 Key 可用专属接口刷新。仅授予 `openai.tokens.refresh` 或 `accounts.refresh` 的管理 Key 应收到 403。账号只有访问令牌时，服务尝试获取可选资料，即使资料查询失败也可返回账号详情。原账号页的刷新按钮仍调用通用接口。[页面调用](../frontend/src/api/admin/accounts.ts) · [专属接口](../src/accounts/refresh.rs)

**管理员 / 账号管理 → 刷新 OAuth 凭据。** 原页面使用通用单账号刷新入口。管理员和完整权限 Key 可取得更新后的运行资料。受限管理 Key 须在同一条规则中匹配 `accounts.refresh`、账号类型、平台及分组；成功只返回 `id`、`status`，范围外账号返回 404。带影子账号的父账号及影子账号仍须由完整权限的管理员管理。[原页面调用](../frontend/src/api/admin/accounts.ts) · [刷新入口](../src/accounts/refresh.rs)

**管理员 / Grok 令牌刷新。** 管理员会话、全局管理 Key 和具有完整权限的自定义管理 Key 可以刷新调用方提交的令牌，也可以刷新指定 Grok 账号。前一个入口返回 OAuth 结果，后一个入口更新账号并返回账号资料。单独授予 OpenAI 令牌刷新权限的管理 Key 无权调用这两个 Grok 入口。[权限匹配](../src/auth/scoped.rs) · [刷新入口](../src/accounts/refresh/grok.rs)

**管理员 / 账号和代理管理 → 导入数据。** 使用原账号弹窗的多文件合并时，文件仍需提供小写的 `accounts` 与 `proxies` 数组。两个导入入口都支持记录内的混合大小写字段，例如 `Platform`、`Credentials`、`Proxy_Key` 和 `HOST`。账号预检会使用正式导入时的代理关联及回执规则。凭据与扩展属性内部的键区分大小写。[账号弹窗](../frontend/src/components/admin/account/ImportDataModal.vue) · [导入解码](../src/proxies/dto.rs)

**个人 Key / 浏览器重连 Live 通话。** 自有通话的两个 WebSocket 地址均读取服务端 CORS 主机配置。管理员可用字符范围指定允许的控制台主机并限定端口；不匹配的跨来源请求在升级前返回 403。同源浏览器和不带 Origin 的非浏览器客户端沿用原归属与握手检查。[控制入口](../src/personal_keys/gateway/live/control.rs)

**管理员 / 账号管理 → 浏览器授权。** Grok、Gemini 和 Antigravity 的授权窗口有 30 分钟可提交回调。管理员关闭弹窗后，后台定期回收过期会话。Gemini、Antigravity 的回调在截止前已开始兑换且租约仍有效时，可继续收取兑换结果。[会话清理](../src/accounts/oauth_expiry.rs)

**管理员 / Live 费用对账。** 迁入候选库的费用试算会核对已有历史用量。未决通话在本 Key 下已有同请求用量，或在其他 Key 下已有同请求 Live 用量时，计入 `receipt_or_uncertain`，不再累计预计费用。其中源端未见回执或用量、候选库仅查到用量的通话数单列为 `candidate_usage_without_receipt`。已扣费通话的关闭恢复也复核同一条件。[费用试算](../src/personal_keys/gateway/live/price_preview.rs)

**管理员 / 账号与代理备份导入。** 账号页合并文件后提交的包和代理页提交的包均可含大小写不同的包头字段。列表内空代理按序号提示缺少协议，账号页的空账号按序号提示缺少名称。列表本身缺失或为 null 时整包拒绝。旧界面照常展示成功数、失败数和行级原因。[共享包头](../src/proxies/dto.rs) · [账号导入](../src/accounts/import.rs)

**个人 Key / OpenAI Live 建会。** 使用开启 Live 的 OpenAI 分组时，普通单分组 Key 可提交原 JSON 或 multipart 表单。多分组或设置了模型转发的 Key 还可携带压缩的请求体。两个建会地址均沿用原路由顺序；解压成功后，客户端仍会收到对应的模型校验、内容审核或平台能力结果。[请求处理](../src/personal_keys/gateway/live.rs)

**管理员 / Live 迁移对账。** 迁移结果的 `live_cache_audit.calls_with_other_key_billing_receipt` 显示多少条通话映射在另一把 Key 下发现同一请求的扣费回执。热表和归档表同时命中同一通话时计一次。在费用试算中，这类未关闭的通话列入待核对数量。[迁移统计](../src/bin/easyapi-users/live_cache.rs)

**用户 / Grok 网页搜索与 X 搜索。** 每次成功搜索在用量记录中计一次，保留原入口和搜索费用。简易模式下可在零余额时搜索。启用 Key 金额窗口后，达到限额的请求在内容审核前返回 429；关闭时按原搜索审核规则处理。钱包和 Key 总额度的对账待 Docker 验收。[搜索入口](../src/personal_keys/gateway/responses_ws/http.rs) · [计费回执](../src/personal_keys/gateway/messages.rs)

**用户 / 用量记录与 Key 限额 · Grok 语音。** 简易模式下，TTS、STT 与实时语音按原音频单价展示用量费用。钱包余额和 Key 总额度保持原值；开启简易模式 Key 窗口限额且该 Key 设置了窗口时，用量计入相应的窗口统计。原界面的用量与钱包对账待 Docker 验收。[语音计量](../src/personal_keys/gateway/grok_voice_billing.rs) · [结算](../src/personal_keys/gateway/settlement.rs)

**管理员 / 账号管理 / 导入数据。** 原页面支持合并多份账号 JSON 再提交。管理员也可将同一请求体发给 `POST /api/v1/admin/accounts/data/preflight`，查看预计创建或复用的代理数、账号创建数和逐行失败原因。普通备份无需填写迁移来源；结果中的 `would_replay` 表示正式提交是否会复用已有回执。[原页面](../frontend/src/components/admin/account/ImportDataModal.vue) · [Rust 接口](../src/accounts/mod.rs)

**管理员 / Live 用量与迁移对账。** 对源站已经入账的通话，迁移报告中 `finalized_after_source_billing.installed_without_control_mapping` 单列补关成功但没有控制映射的数量。管理员可用原用量 ID 对照计费分组、模型和请求路径。原入口组缺失的历史通话也能对账。[源用量提取](../src/bin/easyapi-users/live_cache.rs) · [补关计数](../src/bin/easyapi-users/live_cache/identities.rs)

**会员 / 充值订单与支付结果。** 迁入待付充值单支持从原订单页核验付款，取消时先查询原支付实例。管理员可在订单详情核对实际渠道交易号、实收金额及付款审计，在钱包核对充值入账。支付宝、微信支付方式的有效订单继续参与后台漏通知查单。[会员核验](../src/user_directory/payment_orders/public_verify.rs) · [后台到期与查单](../src/user_directory/payment_orders/expiry.rs)

**当前范围。** Anthropic 原生账号的授权、上游调用、连接探测及专属额度操作已移出本轮。共用页面按所操作的账号平台验收。用户、账号导入、历史用量和账务查询仍覆盖旧记录。以下历史实施项依此筛选。[当前交付范围](rewrite-plan.md#项目交付进度)

**管理员 / 订单管理 / 重试充值。** 原订单列表的重试操作现可恢复已付款的迁入充值单。若旧站只发放了本金，重试后可在钱包流水和订单详情核对补发的赠金。历史回执与订单冲突时，原接口返回 HTTP 409 和 `RECHARGE_HISTORY_CONFLICT`。会员查询已付款订单时复用同一履约事务。[原页面](../frontend/src/views/admin/orders/AdminOrdersView.vue) · [履约入口](../src/user_directory/payment_orders/fulfillment.rs)

**管理员 / 迁移前核对 Live 费用。** 迁移工具输出钱包、订阅、用户 Key 总额度、Key 限额窗口和上游账号额度五项预计增量，可与原页面对应账项核对。窗口金额表示写入各窗口的单笔费用；账号额度使用倍率前通话价和冻结账号倍率，账号统计价另列。页面展示和实际扣费待 Docker 验收。[试算入口](../src/personal_keys/gateway/live/price_preview.rs)

**管理员 / 核对已结算的 Live 通话。** 可在用量详情核对零 Token、零图片的通话时长、费用和请求标识。迁移预检的 finalized_after_source_billing.installed_with_zero_actual_cost 单列实收为零且已补关的数量。其余补关通话仍按各自用量记录的实收金额对账。[迁移与计数](../src/bin/easyapi-users/live_cache/identities.rs)

**管理员 / 退款审批后核对商户。** 审批后、首次派发前更换实际支付商户时，工单详情显示退款失败原因并回到待管理员处理。若此前提交结果不明，查单仍保留原工单和冻结积分，恢复原商户配置后可以重查。[工单渠道核对](../src/user_directory/payment_orders/ticket_refund/channel.rs)

**管理员 / 关闭退款工单。** 对尚未提交的迁入退款，若已补录的支付宝应用或 Airwallex 商户、币种与原订单不符，或者微信支付配置无法创建渠道，工单详情可查看退款失败原因。对已提交的同类退款，关单会保留待核对状态和冻结积分。[工单用例](../tests/auth_http/support_tickets.rs)

**管理员 / 查询迁入退款与关闭工单。** 查单、关闭退款工单与后台恢复同笔退款时，执行中的渠道操作有两分钟认领期。首次提交未获得可核对的回执，订单显示退款待确认，积分保持冻结。已提交的易支付退款在查询入口返回 REFUND_QUERY_UNSUPPORTED，工单保留当前状态。[恢复逻辑](../src/user_directory/payment_orders/imported_refund.rs)

**会员与管理员 / 充值退款工单。** 旧订单只记录支付实例 ID 时，会员报价和管理员审批使用该实例的退款设置。下单时的支付方式可与实际渠道不同，例如支付宝支付走易支付。审批后可在原工单详情核对渠道结果及失败时释放的积分。[报价](../src/user_directory/payment_orders/refund_quote.rs) · [工单](../src/user_directory/payment_orders/ticket_refund.rs)

**管理员 / Live 切换对账。** Key 换组后，已扣费通话的关闭记录仍关联原入口组，包括已经归档的组。原 Key 在用量写入后删除的通话也可按冻结计费归属核对。预检报告可查看已补关数、换组数和释放的并发名额数。[候选库写入与计数](../src/bin/easyapi-users/live_cache/identities.rs)

**会员订单与管理员详情 / 迁入订阅到期。** 到期的待付订阅在查单和本地对账后显示 EXPIRED。绑定渠道请求失败且本地没有付款证据时，仍可完成到期处理。管理员详情可见系统写入的 ORDER_EXPIRED，会员可在钱包记录核对释放的充值和赠金。宽限期内确认混合付款后，可按同一单号查看恢复、付款、钱包补扣及订阅发放记录。[到期实现](../src/user_directory/payment_orders/expiry.rs) · [迟到付款](../src/user_directory/payment_orders/record.rs)

**会员与管理员 / 迁入订阅的取消与支付结果。** Stripe、Airwallex 确认收款后，会员可在原订单列表和支付结果页查看状态；订阅展示币种沿用空字符串，实际收款额保存在管理员审计。取消待付订阅时，若绑定渠道已收款，原接口返回 `already_paid`；未付订单取消后可在详情核对取消审计和释放结果。支付宝或微信方式的订单在有效期内还可由后台查单补收漏掉的通知。[签名回调](../src/user_directory/payment_orders/webhook.rs) · [Airwallex 回调](../src/user_directory/payment_orders/airwallex/notification.rs) · [取消](../src/user_directory/payment_orders/cancel.rs)

**会员与管理员 / 支付宝、微信支付的旧订阅订单。** 会员可在原支付结果页核验订单。签名回调确认迟到付款时，曾归档的取消订单重新出现在列表，详情显示恢复、付款与订阅履约审计。已付款时若发放中断，会员可再次核验并恢复发放。新购订阅仍按固定版本使用平台积分全额支付。[会员查单](../src/user_directory/payment_orders/public_verify.rs) · [固定版新购校验](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/payment_order.go#L238)

**会员 / 易支付结果页。** 迁入订阅可在会员订单核验和带续接令牌的返回页触发渠道查单。渠道确认付款后，页面可看到完成状态；会员已有同平台有效订阅时，新权益进入待激活列表。迟到回调恢复已取消订单时，管理员可在订单详情查看恢复、付款和订阅发放审计。[会员查单](../src/user_directory/payment_orders/public_verify.rs) · [令牌返回页](../src/user_directory/payment_orders/resume.rs)

**管理员 / 订单详情与失败重试。** 迁入订阅因分组停用或排队冲突而履约失败后，详情保留付款时间并记录失败时间、原因和审计。全钱包付款可在会员流水核对退回的充值、赠金；恢复分组后再重试，已释放的全钱包订单仍无法开通。混合付款可在排队冲突解除后重试，库存按届时可售量重新占用。[订单页](../frontend/src/views/admin/orders/AdminOrdersView.vue) · [履约实现](../src/user_directory/payment_orders/fulfillment/imported_subscription.rs)

**管理订单 / 重试开通与会员激活。** 管理员可在原订单列表对已收款且状态为失败的迁入订单点击重试。同平台存在有效或暂停但尚未到期的订阅时，新权益进入待激活列表，会员可确认放弃当前订阅并立即激活。已有其他待激活权益时，管理员会看到排队冲突。旧待激活记录缺少承诺的卡数时，重试从订单补齐数量和有效天数，卡由激活操作发放。混合支付补扣可在订单审计和钱包流水核对。[原管理入口](../frontend/src/views/admin/orders/AdminOrdersView.vue) · [订阅发放](../src/subscriptions/payment.rs) · [会员激活](../src/subscriptions/activate.rs)

**管理员 / 支付订单 / 重试履约。** 已付款的迁入订阅若在源站发过权益，管理员可在原订单页重试。后端核对分配审计、待激活记录或原订阅中独占一行的订单编号。补卡沿用原激活或订阅开始时间，套餐已售罄时已释放的库存无法重新占用。成功后可核对订单详情、套餐余量与会员卡记录。[原订单页](../frontend/src/views/admin/orders/AdminOrdersView.vue) · [权益核对](../src/subscriptions/payment.rs)

**会员充值与订阅购买 / 通知邮件语言。** 会员使用原支付页下单时，后台记住页面发送的语言。到账及开通通知优先使用用户偏好，也可通过订单收件邮箱匹配语言。没有语言头时沿用原有偏好。[页面发送的请求头](../frontend/src/api/client.ts) · [邮件模板选择](../src/user_directory/payment_orders/notice.rs)

**会员充值 / 微信付款。** 微信内打开充值页，尚未取得 OpenID 时可先完成公众号授权。回到充值页提交订单时，待支付订单过多或当日本金超限会显示对应原因。外部手机浏览器遇到商户未获 H5 支付授权时，原页面根据错误码提示其他付款方式。[页面提示](../frontend/src/views/user/paymentUx.ts) · [支付回包处理](../src/user_directory/payment_orders/wxpay.rs)

**管理员 / Live 通话迁移核对。** 预检报告的 `live_cache_audit.installed_source_controllers` 按等待接管、后台观察、代理已接管和源端已关闭分别统计实际写入候选库的通话。源端仍由代理控制、切换时已确认扣费并补关的通话，源状态计入 `proxy`，补关数见 `finalized_after_source_billing.installed`。[迁移说明](migration-report.md)

**管理员 / 旧 Live 通话对账。** 迁移预检列出已取得初始报价的旧通话中，固定价格、动态价格和无法试算的笔数。可同时核对客户价格、动态规则预计消耗的个人额度和账号侧用量。[迁移字段说明](migration-report.md)

**管理员 / OpenAI 高级调度与并发监控。** 新请求在评分后尝试实际取得账号名额。如果快照显示可用的账号刚好满载，调度器继续尝试后续候选。运营页可核对处理请求的账号和等待人数。成本排序扩展候选时，抢槽上限在同一次选号内共享。[调度器](../src/accounts/openai_ws/advanced.rs) · [HTTP 名额交接](../src/personal_keys/gateway/slots.rs)

**账号管理 / Grok 免费账号额度。** 凭据或附加信息中明确标记为免费套餐的 Grok OAuth 账号，达到滚动阈值后由调度器跳过。账号管理页的手动额度查询仍可使用。验收时从用量记录核对实际处理新请求的账号。[选号与历史用量](../src/accounts/grok_quota/free.rs)

**管理员 / Live 旧通话与账号用量对账。** 候选库预检可分别核对客户折扣前费用与账号侧用量。账号侧列出命中自定义按次价、采用客户倍率前总价和缺少资料的笔数。账号统计按原通话模型匹配，客户计费沿用账号的模型转发规则。[迁移记录](migration-report.md)

**管理员 / OpenAI 账号并发与用量明细。** 高级调度准备排队或从订阅池改用普通池时，会再次检查当前占用。此时订阅账号释放的名额可供本次请求使用。验收时从用量明细核对实际处理请求的账号。[调度实现与用例](../src/accounts/openai_ws/advanced.rs)

**管理员 / 分组利润控制与用量明细。** OpenAI 会话的原账号超出分组成本上限时，可从原用量明细查看本次实际处理请求的替代账号。原账号费率恢复且仍有资格时，近期会话可再次使用它。绑定到期或管理员停用绑定账号后，下一次成功请求可写入新账号。[会话读写](../src/personal_keys/gateway/openai_session.rs)

**管理员 / Live 迁移对账。** 预检报告新增 `pending_with_unverified_call_id`，列出未关闭通话中无法确认原始编号的笔数。这些记录同时计入 `pending_billing_inputs.unknown`。订阅费用明细中，已确认归属的零价报价也保留笔数，便于与到期订阅的正额报价分开核对。[迁移记录](migration-report.md)

**个人 Key / Alpha Search 与管理员用量明细。** 同优先级账号中，用户发起新会话时，传统调度会考虑自己的在途请求以及其他 Key 的占用。默认批量负载模式下，账号达到配置负载时优先尝试其他可用账号；关闭批量负载后，同一把 Key 可使用原账号剩余的物理槽。验收从原用量明细核对账号归属，并按 Key 核对扣款笔数。[选号实现](../src/accounts/openai_ws/legacy.rs) · [验收场景](../tests/auth_http/alpha_search.rs)

**管理员 / 历史用量与 Live 迁移对账。** 核对附带订阅编号的历史用量时，普通分组的已扣钱包记录也能匹配。实际扣费方式或账号倍率不符时，迁移预检保留待处理通话及其占用信息；可从报告核对补关和名额释放数。[回执比对](../src/bin/easyapi-users/live_cache.rs)

**个人 Key / OpenAI HTTP 与管理员并发监控。** 账号池有空位时可以转到合格账号。需要排队时，网关按当前分组的会话绑定、账号等待人数和部署配置确定等待上限。管理员可在原运维监控页查看队列人数；请求超时返回 429。界面沿用原控件，待 Docker 验证。[选号](../src/accounts/openai_ws.rs) · [并发监控](../src/accounts/ops_stats/concurrency.rs)

**个人 Key / 使用历史响应编号重连。** 客户端重新发起 Responses WebSocket 会话时，可以同时提交新输入及其完整工具调用记录。原分组或账号发生变化时，网关可在当前有权使用的分组内重建首轮，费用归入该组。只有工具输出且缺少对应调用时，需恢复原连接。管理员可在设置页调节历史响应和会话的选号权重，在用量明细核对实际账号与分组。[首帧准入](../src/personal_keys/gateway/responses_ws/wire.rs) · [权重排序](../src/accounts/openai_ws/advanced.rs)

**管理员 / 网关设置、账号管理与用量明细。** 打开 OpenAI 高级调度后，使用旧版 Responses 压缩入口时，能力已确认或强制开启的账号优先于同池中尚未探测的账号。前一档全部繁忙时可以使用后一档。管理员可从原用量明细核对实际选中的账号。Responses WebSocket 拨号期间有更高优先级的账号加入时，已取得槽位且仍符合资格的连接可继续发送首帧。[账号选择](../src/accounts/openai_ws.rs) · [压缩入口验收场景](../tests/auth_http/responses_http.rs)

**管理员 / Live 迁移对账。** 候选库报告的 `pending_price_preview.billing_routes` 按钱包、订阅及待核对原因列出笔数和折扣前金额，仅显示有报价的类别。各类金额之和应等于总报价。可用它核对旧通话冻结的费用归属，另从实际用量和账本核对扣款。[报价实现](../src/personal_keys/gateway/live/price_preview.rs)

**个人 Key / Responses WebSocket 连续调用。** 用户的 Key 绑定多个计费组时，连接按合格分组取得账号。管理员可在原用量明细核对每轮的分组、账号和费用。简易模式开启 Key 窗口限额后，同一连接超额时以 1008 关闭，理由为 `billing check failed`。关闭窗口限额时允许继续对话。待 Docker 验证。[连接与逐轮准入](../src/personal_keys/gateway/responses_ws/wire.rs) · [回执结算](../src/personal_keys/gateway/settlement.rs)

**个人 Key / HTTP Responses 与管理员用量明细。** Responses 的两个公开别名和 Codex 入口共用分组选号，compact 沿用压缩前的会话信息。用户可以用先前计数时的会话继续调用。管理员可在用量明细核对选中账号、实际计费组和费用。简易模式下可使用零余额 Key，周期窗口按部署设置记录。[入口与准入](../src/personal_keys/gateway/responses_ws/http.rs) · [选组及计费](../src/personal_keys/gateway/responses_ws.rs)

**个人 Key / Chat 调用与用量明细。** 使用多分组 Key 或主组与唯一显式绑定不同的旧 Key 时，用户可调用两个 Chat 别名，管理员可从原用量明细核对处理请求的账号、实际分组、订阅归属和费用。简易模式可在钱包余额为零时调用，按部署设置记录 Key 的周期窗口。[选号入口](../src/personal_keys/gateway/responses_ws.rs) · [结算实现](../src/personal_keys/gateway/settlement.rs)

**管理员 / Live 迁移对账。** 通话在源库已关闭时，入口分组缺失仍会显示在关闭记录的导入统计中。已确认归属、在候选库释放的账号、用户和 Key 名额计入 `slot_inventory.released_after_source_close`，可分别核对控制记录和实际并发占用。[候选库导入](../src/bin/easyapi-users/live_cache/identities.rs)

**个人 Key / OpenAI 分组的 Messages 调用。** 用户可先计数，再在同一会话发送消息。高级调度为新会话比较账号成本，并在后续调用中优先复用合格账号。管理员可在原用量明细核对实际处理消息的账号、分组、订阅或钱包扣款。[Messages 入口](../src/personal_keys/gateway/count.rs) · [验收场景](../tests/auth_http/chat_completions.rs)

**管理员 / 网关设置与个人 Key / 对话及 token 计数。** 对 OpenAI 账号启用高级调度后，提高上游成本权重会影响新对话选号。用同一会话先请求 `/v1/messages/count_tokens` 再调用 Chat，可沿用计数时已取得的合格账号。启用分组隐私要求后，计数和 Chat 会重新筛选账号。管理员可用原用量明细核对 Chat 选中的账号和费用。[计数入口](../src/personal_keys/gateway/responses_ws/input_tokens.rs) · [会话识别](../src/personal_keys/gateway/openai_session.rs)

**管理员 / 迁移预检与 Live 用量对账。** 对已有回执、无法补关的通话，候选库在 `pending_billing_inputs.observed` 中保留一笔。其中回执已核对、仍待补关的数量单列于 `source_billed_awaiting_close`，可与已补关数和释放的租约数核对。[候选库安装](../src/bin/easyapi-users/live_cache/identities.rs)

**个人 Key / Responses 语音回复与用量明细。** 在付费私有 WebSocket 会话中可选择输出声音、音频编码和语速，或在单轮请求中单独选择音频。客户端可接收音频增量和转录，按消息 ID 回查该连接已返回的带转录音频。管理员从原用量明细查看每轮模型、输入、缓存和输出计数。待 Docker 核对。[会话及单轮设置](../src/personal_keys/gateway/responses_ws/passthrough.rs) · [两轮请求场景](../tests/auth_http/responses_ws.rs)

**管理员 / 迁移对账与用量明细。** 旧 Live 通话属于 OpenAI 影子账号时，迁移工具按子账号 ID 保留账务归属。资料齐全且会话到期后，迁移预检可在 `live_cache_audit.pending_price_preview` 中汇总折扣前估算费用。已产生回执的通话继续走既有对账流程。[费用试算](../src/personal_keys/gateway/live/price_preview.rs)

**管理员 / 账号管理 / 导入与用量。** 从旧账号包导入 Grok 账号后，单账号用量卡片和批量刷新使用相同的套餐判定。有效的明确普通套餐提示优先；提示过期时，新的 4.5 用量窗口可判定 Heavy。账号列表的套餐筛选仍使用上游的索引规则。待 Docker 从导入入口和原管理页验证。[用量读取](../src/accounts/grok_quota/usage.rs) · [账号筛选索引](../src/accounts/tiers.rs)

**个人 Key / 等待图片生成和编辑。** 部署开启非流式图片保活后，慢请求会先收到 JSON 允许的空白。首个心跳提交 HTTP 200，调用方可从最终 JSON 的 `data` 或 `error` 判断结果。快速返回和带图片回合标识的 Codex 请求继续按最终状态返回。管理员可用用量明细核对换号后实际结算的请求。[响应处理](../src/personal_keys/gateway/images/keepalive.rs)

**个人 Key / 图片生成与编辑，管理员 / 用量明细。** 同一分组下的生成和编辑请求可以沿用显式会话。请求头优先于 JSON 的 `prompt_cache_key`。指定尺寸时只选支持该尺寸的账号，自动尺寸可以沿用符合条件的绑定账号。管理员可在用量明细核对实际选中的账号和图片费用。OAuth 图片流先返回成图、再明确报告服务端错误时，这次尝试不扣费。待 Docker 验证四个入口及原页面回显。[图片入口](../src/personal_keys/gateway/images.rs) · [编号与费用断言](../tests/auth_http/images.rs)

**用户 Key / Live 通话并发。** 用户的多个 Key 共享 Live 用户槽。管理员调低并发上限时，已经计入每分钟请求数、仍待取得用户槽的建会请求按最新上限判断。已满时返回 HTTP 429 和 `Live concurrency limit reached`。[Rust 准入](../src/personal_keys/gateway/live.rs)

**管理员 / 用量明细与迁移预检。** 迁移预检将已入账 Live 通话的冻结账号倍率与同一用量行的账号倍率核对。可在 `live_cache_audit.account_rate` 查看一致、不同、缺字段和非法值的计数；若显式倍率无法与用量行对齐，该笔留待对账。用户费用与账号倍率分别核对。[迁移核对](../src/bin/easyapi-users/live_cache.rs)

**管理员 / 网关设置与个人 Key / 向量调用。** 启用高级调度后，管理员修改“上游成本”权重可影响 `/embeddings` 和 `/v1/embeddings` 的账号选择。可在用量记录核对实际账号、分组和费用。向量和搜索在同优先级内优先使用较少其他 Key 竞争的账号，同一 Key 的每个请求各占一个并发槽。等待 Docker 从原页面及 API 验证。[选号](../src/accounts/openai_ws.rs) · [并发槽](../src/load.rs)

**管理员 / 系统设置 / 网关 / 调度权值覆盖。** 原有十个输入框可回显单项覆盖文本，并显示部署值作为占位提示。清空单项后继承部署值；合并后基础权重全零、和溢出或单项非法时，整次保存返回 400。打开粘性加权后，搜索在同档候选中使用会话权重；短期会话优先仍单独生效。等待 Docker 通过原页面验证。[管理设置](../src/settings/scheduler_weights.rs) · [搜索调度](../src/accounts/openai_ws/advanced.rs)

**管理员 / 系统设置 / 网关 / Top-K。** 原调度权值覆盖区可回读并保存 Top-K。正整数按十进制保存，清空继承部署设置，非法值返回 400。三个 Codex 搜索入口已使用该值。Docker 将验证实际选号、切换开关和配置回读。[设置存取](../src/settings/repo.rs) · [搜索选号](../src/accounts/openai_ws/advanced.rs)

**管理员 / 系统设置 / 网关 / OpenAI 实验调度策略。** 原“订阅优先”控件保存后影响 OpenAI 网关选号。关闭总开关时保留子开关取值。网关分区保存时省略服务端读取结果缺失且用户未改动的表单默认值，避免无关字段使整次保存失败。此改动限于表单提交，沿用原控件和布局。待 Docker 验收。[表单](../frontend/src/views/admin/SettingsView.vue) · [设置写入](../src/settings/repo.rs)

**迁移预检 / 已入账 Live 动态费率。** 管理员可在配对快照的分组价对账摘要中查看动态计划下的实收金额与账面倍率是否相符，回执或明细证据不足的记录另计。范围为已匹配计费归属、具备分钟价和时长的用量行。[对账摘要](../src/bin/easyapi-users/live_cache/tariff.rs)

**迁移预检 / Live 通话与用量明细。** 管理员可在配对快照报告的 `live_cache_audit.calls_with_conflicting_usage_details` 查看唯一身份匹配的用量中，有多少条无法与原通话模型及调用端点对齐。未关闭的这类通话保留待对账状态。[迁移预检](../src/bin/easyapi-users/live_cache.rs)

**迁移预检 / 缺少计费快照的 Live 通话。** 管理员可在候选库摘要查看从旧库补全计费资料并完成试算的通话数。该数量已包含在分组价或渠道价的计数内。资料不齐的通话继续列入待对账数。[摘要计算](../src/personal_keys/gateway/live/price_preview.rs)

**迁移预检 / 未决 Live 通话。** 管理员可从候选库摘要查看账号转发后命中渠道价格的通话数及折扣前合计。旧归档有明确无转发证据时继续使用原型号。影响迁移工具，页面操作沿用原流程。[试算入口](../src/bin/easyapi-users/candidate.rs)

**个人 Key / Codex 网页搜索和用量。** 主组为 OpenAI 的用户通过三个搜索入口调用服务。同一搜索会话优先复用所在分组的合格账号；普通调度下账号临时满载时可改用其他账号，原账号恢复容量后可继续复用。Key 绑定多个组时，重试可以换组，管理员可在用量记录中核对实际分组、账号和单次费用。简易模式保留用量，按配置更新 Key 窗口。待 Docker 验收。[调度与计费入口](../src/personal_keys/gateway/responses_ws/http/dispatch.rs)

**个人 Key / 向量请求失败后切换上游。** 账号返回普通模型校验错误时，调用方可读取上游状态码和错误内容。可切换的账号故障由网关在已绑定分组中重新选号，管理员可按回执核对成功分组和费用。[HTTP 调度](../src/personal_keys/gateway/responses_ws/http/dispatch.rs)

**个人 Key / 向量调用与用量记录。** 用户用绑定多个分组的 Key 调用向量模型时，入口分组处理模型转发，实际承接请求的分组决定订阅、倍率和用量归属。管理员可在用量记录中核对分组和账号。简易模式记录模型用量，启用 Key 窗口限制时更新窗口金额。Docker 待验。[调度实现](../src/personal_keys/gateway/responses_ws/schedule.rs)

**个人 Key / Live 建会与多分组额度。** 同一个 Key 绑定多个分组时，JSON 顶层或表单普通字段的模型经转发后用于识别额度平台。触及日、周或月限额时返回 HTTP 429 和重试时间。会话模型仍来自 session 对象。已配置路由的请求遇到停用型号或复合分组 OAuth 路由歧义时，在 Live 分组检查之前返回相应错误。[建会入口](../src/personal_keys/gateway/live.rs)

**个人 Key / 迁移时核对 Live 费用。** 管理员运行历史预检或生成候选库后，可在迁移摘要看到可试算的通话数、折扣前合计，以及已有账务证据、尚未到期或缺资料的数量。用量页和用户余额只显示已入账记录。[候选库入口](../src/bin/easyapi-users/candidate.rs)

**用量与账号迁移 / 未决 Live 通话。** 管理员制作候选库时可从迁移摘要查看多少通话已存在用量或扣费记录、多少未找到记录、多少证据不足。控制归属与计费资料分别保留，客户端重连仍受原身份和有效期限制。此阶段仅归档，后续实际扣费待接入。[迁移实现](../src/bin/easyapi-users/live_cache/identities.rs)

**个人 Key / 早期 Live 通话重连。** 对已入账且配对源库凭据完整的旧通话，切换后沿用原入口分组检查控制权限。历史用量的分组、订阅或计费类型与旧 Key 和通话记录不一致时，迁移摘要记录差异，保留原通话状态。待 Docker 验收。[归属对账](../src/bin/easyapi-users/live_cache.rs)

**用户、账号和个人 Key 的 Live 并发。** 如果旧服务在通话关闭后、释放名额前停止，迁移会从各维度移除能够归属到这通电话的残留占用。其他通话共用的租约按原期限保留，账号导入绑定后使用同一份并发记录。[并发恢复](../src/bin/easyapi-users/live_cache/slots.rs)

**账号管理与代理管理。** 从配对快照导入旧账号后，可在代理详情查看原先保留的备用代理，即使当前回退模式为 `none` 或 `direct`。管理员新增相同端点后，目标预检继续检查账号实际使用的代理及其备用配置。[快照读取](../src/bin/easyapi-users/proxy_route_policies.sql) · [预检](../src/accounts/import/fallback.rs)

**个人 Key / 使用 WebSocket 客户端。** 客户端可在首个生成请求之后紧接着发送会话控制帧。私有透传会按到达顺序处理，首个上游回包先交付给客户端。连接断开后，短时间内到达的终态仍可写入用量记录。Docker 待验。[连接处理](../src/personal_keys/gateway/responses_ws/wire.rs)

**账号管理 / 迁移预检。** 使用账号备份工具的 `--check-target` 可查看待恢复和已绑定账号的代理差异。选择恢复关联 Spark 子账号时，子账号也参与核对。手动回切会改变当前代理并清空回切原代理，预检分别显示两个端点的差异。此流程沿用原账号管理页面。[导入入口](../src/accounts/import.rs) · [预检工具](../scripts/import-account-backup.py)

**账号管理 / 迁移使用备用代理的账号。** 使用配对源快照导入单账号备份时，即使文件省略备用代理名称，也可从同一文件或目标库匹配原备用端点。管理员可先做目标预检，再在原账号详情核对主代理，在代理管理查看备用代理。备用端点只在另一个文件中时，先导入该依赖。当前代理、回切原代理或备用代理的状态、到期或预警配置与新采集的快照冲突时，首次绑定返回 409。待 Docker 验证。[来源匹配](../src/accounts/import/fallback.rs) · [预检工具](../scripts/import-account-backup.py)

**个人 Key / 续接使用外层响应 ID 的 WebSocket 调用。** 付费原生透传可处理上游在终态帧外层提供响应 ID 的调用。客户端按上游原字段位置读取 ID，完成的响应可供同一连接续接。管理员可在用量记录核对费用与模型声明。待 Docker 验证。[终态适配](../src/personal_keys/gateway/responses_ws/passthrough.rs) · [管理端用量字段](../src/usage_history/admin/repo.rs)

**个人 Key / 迁移后重连已结算的 Live 通话。** 媒体已到期、来源账务可核实且原映射仍有效时，候选库将通话标记为已关闭。采样后的 24 小时内，本人使用同一 Key 和入口分组重连预期得到 404，其他已通过入口鉴权的身份预期得到 403。符合条件的账号、用户和 Key 并发名额随关闭释放。待 Docker 验证。[控制归属](../src/personal_keys/gateway/live/identity.rs) · [迁移处理](../src/bin/easyapi-users/live_cache/identities.rs)

**账号管理 / 核对从旧实例恢复的账号配置。** 使用原账号导出数据和配对 PostgreSQL 快照制作候选库后，管理员可在 ZIP 迁移工具使用 `--check-target` 查看账号的并发、优先级、倍率、到期时间和自动暂停设置是否一致。结果按待导入及已绑定账号统计，并列出有差异的字段名。显式恢复的 Spark 子账号也参与对账。普通页面文件导入继续使用原接口。待 Docker 验收。[目标预检](../scripts/import-account-backup.py)

**个人 Key / 分段发送音频。** 原生透传连接可使用新版 audio.input 或旧版字段设置手动断句和输入格式。收到上游手动断句确认后即可追加。客户端可清空录入的片段，或显式提交后发起生成；收到提交确认后可读取或删除对应消息。若读取回包包含音频，服务校验其与已提交片段的摘要一致。待 Docker 功能验收。[会话控制](../src/personal_keys/gateway/responses_ws/wire.rs) · [消息归属](../src/personal_keys/gateway/responses_ws/passthrough/conversation.rs)

**个人 Key / 在原生透传会话中发送音频。** 客户端可随生成请求提交音频，或在轮次中及轮次之间追加音频消息，按消息 ID 读取、删除和接收上游转录通知。通知只在对应独立音频段已确认时交付，异步转录文本不回写客户端消息。随附文字参与审核。待 Docker 验收。[消息与回执](../src/personal_keys/gateway/responses_ws/passthrough/conversation.rs)

**个人 Key / 再次使用回答引用的图片。** 原生透传会话收到上游文件注释后，用户可在当前连接按文件 ID 附图，或把该图片放入函数、自定义工具结果。工具结果同时核对调用归属。收到 conversation.item.done 也可确认此前追加的消息；已指定消息 ID 的确认如携带不同文件，继续等待相符回包。重连后需重新取得引用。待 Docker 验收。[会话流程](../src/personal_keys/gateway/responses_ws/passthrough/conversation.rs)

**个人 Key / 在透传会话中附图。** 用户可先追加图文消息，或向本次连接中已收到的函数、自定义工具调用回传图文结果，再发起生成。支持图片 URL 和内嵌图片。服务端接受字符串和嵌套形式的图片地址，可按已确认的条目 ID 读取、删除。删除确认后该项退出后续追加输入。待 Docker 验收。[会话处理](../src/personal_keys/gateway/responses_ws/passthrough/conversation.rs)

**个人 Key、用户和账号管理 / 切换后的 Live 并发。** 旧服务中断后，一个通话可能已关闭，但某个 Redis 集合中的名额仍有效。个人 Key 列表按该 Key 的剩余租期展示；用户并发和账号调度分别按用户和已绑定来源账号的租期计算。单独的占用记录仅影响并发，控制重连沿用原通话归属。待 Docker 验收。[统计视图](../migrations/0429_live_slot_inventory.sql)

**个人 Key / 回传工具执行结果。** 客户端可在当前连接通过 conversation.item.create 提交函数或自定义工具的执行结果。支持字符串或 input_text 数组、文本帧或二进制 JSON 帧。收到上游确认后可按消息 ID 读取或删除该结果；下一轮生成可省略 input。提交与续轮均执行已配置的内容审核。待 Docker 验证。[处理入口](../src/personal_keys/gateway/responses_ws/wire.rs)

**个人 Key / 读取模型回答和在回答后插入消息。** 在同一透传连接中，客户端可操作已交付的助手文本消息、函数调用及自定义工具调用。生成仍在进行时，可读取或删除已经完成的输出项；两轮之间也可以上一轮返回的消息 ID 作为插入位置。重连后需要使用新连接收到的消息。待 Docker 验证。[处理入口](../src/personal_keys/gateway/responses_ws/passthrough/conversation.rs)

**个人 Key / 切换后重连 Live 通话。** 当旧库同时有活动、已到期和已关闭的通话时，迁移器按每条记录保存所属 Key、分组和剩余期限。原控制入口继续依照各自的归属与期限处理重连。待 Docker 验证。[归属迁移](../src/bin/easyapi-users/live_cache/identities.rs)

**个人 Key / 管理透传连接内的文本消息。** 在当前连接可向开头或指定消息之后插入，凭上游确认的 ID 读取和删除本人在此连接创建的文本消息。删除确认后该项退出下次生成的输入摘要。重连沿用原 Key 时仍需重建消息。待 Docker 验证。[会话项处理](../src/personal_keys/gateway/responses_ws/passthrough/conversation.rs)

**个人 Key / 分开发送消息和生成请求。** 原生透传客户端可在同一连接追加用户文本，收到会话项通知后直接发起生成。追加支持文本帧及二进制 JSON 帧。独立消息本身不创建模型调用流水；费用归属实际的生成轮次。待 Docker 验证。[网关入口](../src/personal_keys/gateway/responses_ws/wire.rs)

**个人 Key / Live 期间换组。** 通话按原入口分组保留控制归属。用户以已经换组的同一把 Key 访问原通话时，两个控制入口均返回 403；未到期的源租约仍计入用户并发，影响再次建会的可用名额。本机活动映射与迁入映射都在 WebSocket 升级后报告上游控制连接不可用。待 Docker 验证。[控制入口](../src/personal_keys/gateway/live/control.rs)

**个人 Key / 生成过程中切换下一轮的模型。** 客户端可以在当前回答结束前用文本或二进制 JSON 发送 `session.update`。服务端检查新模型能否由当前账号承接；当前回答按原模型结算，下一次省略模型的生成使用新的会话模型并重新检查服务档位。无效更新会关闭客户端连接，已经提交的请求仍按上游返回的终态用量结算。待 Docker 验证。[控制帧与计费](../src/personal_keys/gateway/responses_ws/paid.rs)

**个人 Key / 透传连接失败与用量。** 客户端可从关闭原因区分上游认证失败、其他握手拒绝、限流与连接超时。已连接后收到明确的首帧限流时，服务端撤销该轮未执行的计费预留。若先收到通知再收到带用量的终态，则按终态生成用量流水。页面行为待 Docker 验证。[帧处理](../src/personal_keys/gateway/responses_ws/paid.rs)

**账号管理 / Responses WebSocket 透传。** 原编辑页面的 `passthrough` 选项已接入 Rust。客户端可在当前连接上连续生成，并在两轮之间单独更新会话模型。未指定模型的后续生成使用会话模型，服务端重新应用模型映射和服务档位策略。已接入活动响应取消、终态用量、首个有效输出和后续读取超时。独立会话项操作与非 JSON 帧仍待实现。[原模式选择](../frontend/src/components/account/EditAccountModal.vue) · [帧处理](../src/personal_keys/gateway/responses_ws/passthrough.rs)

**账号管理 / OAuth WebSocket 模式与 Spark 子账号。** 管理员可沿用原页面保存的 `ctx_pool`、`shared`、`dedicated` 或 HTTP 桥接配置。Spark 子账号使用自己的分组、模型和并发设置，使用父账号的 OAuth 授权。网关在每轮重新选择账号，父授权变化后，旧连接和旧响应的连接绑定失效。待 Docker 验证。[账号选择](../src/accounts/openai_ws.rs) · [连接复核](../src/personal_keys/gateway/responses_ws/wire.rs)

**账号管理与个人 Key / OpenAI OAuth 的 Responses WebSocket。** 管理员保存的 OAuth HTTP 桥接模式现在可用于主账号。用户发起付费对话时，后端按本轮选中的账号执行服务档位的放行、过滤或拒绝规则。策略拒绝发生在请求发往上游与预留费用之前。已有连接中的主账号凭据发生轮换时，客户端需要重连。待 Docker 验证。[传输选择](../src/accounts/openai_ws.rs) · [策略执行](../src/personal_keys/gateway/responses_ws/wire.rs)

**个人 Key / Responses WebSocket 对话续接。** 客户端可重发包含纯文本和结构化消息的历史，也可在同一连接使用上一响应 ID 继续已有输入。显式 HTTP 桥接重连时接受客户端重新提交的单条文本消息对象，继续检查对上游历史项的引用。Grok 会将数组里的非空文本转换成用户消息。风控沿用最后一条输入文本。待 Docker 验证。[轮次准入](../src/personal_keys/gateway/responses_ws/paid.rs) · [历史重放](../src/personal_keys/gateway/responses_ws/paid/replay.rs)

**个人 Key / 切换后重连旧 Live 通话。** 原客户端在两个控制入口重连本人仍有效的旧映射时，先收到 WebSocket 升级，随后收到 1011 和 `live sideband closed`。使用另一把 Key 访问有效映射返回 403，映射过期返回 404。待 Docker 验收。[归属和期限](../src/personal_keys/gateway/live/identity.rs)

**个人 Key / Grok 对话重连。** 在同一个人 Key、分组及会话下重新提交历史时，网关会剥离上游已拒绝的推理密文，保留该条推理的可见摘要和新密文，移除已失效的压缩项。显式线程、Grok 会话头以及后台任务类型参与会话识别。用量页按上游实际返回的终态计量记录失败轮次。待 Docker 验收。[会话识别](../src/personal_keys/gateway/responses_ws/turn_state.rs) · [重放处理](../src/personal_keys/gateway/responses_ws/paid/replay.rs)

**个人 Key / Grok 工具结果与图片用量。** 客户端可以将含文本、图片或 JSON 的工具执行结果送回同一条 WebSocket。Rust 将图片随调用 ID 放入紧接工具结果的用户消息，使用上游的图像输入及缓存 token 明细生成回包和用量记录。原用量页面待 Docker 验证。[网关入口](../src/personal_keys/gateway/responses_ws/paid.rs) · [媒体转换](../src/personal_keys/gateway/responses_ws/http/grok/tools/media.rs)

**账号管理 / 数据导入结果。** 管理员重试迁移前已执行的导入时，结果面板可以显示原有计数和脱敏的代理告警。历史回执的失败明细或导入数量矛盾时，后端返回回执不可用，保留该次操作的幂等记录。原 Vue 页面待 Docker 验收。[原导入弹窗](../frontend/src/components/admin/account/ImportDataModal.vue) · [回执校验](../src/accounts/import/legacy.rs)

**个人 Key / Grok 工具调用与用量。** 原 Responses WebSocket 入口已接受 `input.additional_tools` 中的网页和 X 搜索声明。与顶层重复的追加声明只转发一次。HTTP Responses 的流式和缓冲响应遇到限流通知时，后续搜索完成事件继续参与用量结算。两项均待 Docker 验证。[工具准入](../src/personal_keys/gateway/responses_ws/paid.rs) · [搜索计量](../src/personal_keys/gateway/grok_search.rs)

**个人 Key、用户及账号管理 / 当前并发。** 旧 Live 会话在源映射有效期内仍按原用户、Key 和入口分组检查归属。用户面板和 Key 排序按有效租约计数。管理员将源账号导入并绑定后，账号并发和分组容量使用同一份租约证据。三个源集合有缺项或分数冲突时，只保留可核对的控制归属。原页面操作待 Docker 验收。[用户与账号计数](../src/load.rs) · [个人 Key 计数](../src/personal_keys/repo.rs)

**账号管理 / Grok OAuth 与个人 Key 的 WebSocket 调用。** 分组中的 OAuth 主账号现可用于 Responses WebSocket 文本转发。管理员通过原账号刷新操作更新同一授权后，已有连接下一轮会使用新令牌。管理员改换凭据后，旧连接在下一轮重新准入时结束。界面及账务行为待 Docker 验收。[连接校验](../src/personal_keys/gateway/responses_ws/wire.rs) · [授权更新](../src/accounts/refresh/grok.rs)

**个人 Key / Grok 会话压缩与用量明细。** 客户端可使用兼容的 HTTP 压缩入口，并将返回的密文或文字摘要放入下一轮输入。用量记录分别保存客户端入口与账号实际接收的端点。Grok API Key 的 WebSocket 触发轮次可通过用量页的原生压缩条件筛选。页面行为待 Docker 验收。[历史处理](../src/personal_keys/gateway/responses_ws/http/grok/tools/replay.rs) · [用量视图](../migrations/0426_grok_compact.sql)

**个人 Key / Grok WebSocket 与用量明细。** 开启付费 WS 转发后，个人 Key 可通过原 Responses WebSocket 入口调用分组中的 Grok API Key 账号。后续轮次可使用上一响应 ID 并切换获准的映射模型。用量明细按 WS 记录所属账号、缓存读取、搜索调用及费用。代码已接入，实际回显和扣费待 Docker 验收。[轮次处理](../src/personal_keys/gateway/responses_ws/paid.rs) · [Grok 桥接请求](../src/personal_keys/gateway/responses_ws/http/grok.rs)

**个人用量和管理员用量 / 请求类型与原生压缩筛选。** OpenAI API Key 账号的新桥接记录归入 WebSocket 请求。原生和桥接连接可以提交压缩触发项，并从结果中读取压缩摘要和密文。重放到下一轮的触发项也会计入桥接轮次。客户端声明的压缩能力随连接转发，账号配置的同名请求头优先。页面行为待 Docker 验收。[请求处理](../src/personal_keys/gateway/responses_ws/paid.rs) · [用量明细](../src/usage_history/record.rs)

**个人 Key / Responses WebSocket 的重连续接。** 显式或按阈值使用 HTTP 桥接时，客户端可在上游拒绝加密推理内容后，用同一 Key 和会话重新提交。已拒绝的推理项仍保留可见摘要，失效的压缩项移除，新密文继续转发。执行结果待 Docker 验收。[输入过滤](../src/personal_keys/gateway/responses_ws/http/encrypted.rs)

**账号管理 / Grok 账号用量。** 对有额度快照的旧账号，管理员手动对账或后台刷新成功后，用量面板会解除原先的重新授权提示。若刷新期间出现了新的重新授权事件，面板仍显示提示。待本地 Docker 验证。[用量读取](../src/accounts/grok_quota/usage.rs)

**首页 / WebSocket 连接数。** 使用 OpenAI API Key 账号的原生共享池时，面板计数包含已成功握手的备用连接。启动服务或单独打开首页时，计数从零开始；首个符合条件的网关请求可触发后台补充连接。相同归属的后续连接可直接复用。页面和账务结果待 Docker 验证。[连接池](../src/personal_keys/gateway/responses_ws/pool/connections.rs)

**个人 Key / Live 控制连接。** 从配对快照迁入的会话若已到媒体截止时间，两个原控制地址按 Redis 剩余有效期保留归属。原用户凭原 Key 和入口分组完成握手后收到关闭码 1011，另一已准入身份收到 403。映射到期后两者均收到 404。以上行为待 Docker 验收。[控制入口](../src/personal_keys/gateway/live/control.rs)

**OpenAI 网关 / Responses · 先提交上下文再正式调用。** 客户端可以在 generate=false 轮次发送文本上下文并要求上游返回用量。原生连接收到预热终态后，可在下一轮用响应 ID 继续；改变流式选项和客户端元数据时仍保留这个 ID。HTTP 桥接向上游提交重放输入，客户端重发同一前缀时只发送一份。功能行为待 Docker 验证。[请求与回执](../src/personal_keys/gateway/responses_ws/paid.rs)

**OpenAI 网关 / Responses · 桥接空输入预热。** 同时启用部署的 WS 预热与付费文本开关时，个人 Key 可向 OpenAI API Key 账号提交 `generate: false` 空输入请求。显式 HTTP 桥接或达到首帧阈值的连接会返回源站的 Responses 事件及实际用量。可使用成功终态的响应 ID 在同一连接继续提交输入。运行结果待 Docker 验证。[连接入口](../src/personal_keys/gateway/responses_ws/wire.rs)

**OpenAI 网关 / Responses · WebSocket 客户端工具。** 个人 Key 经 OpenAI API Key 账号走 HTTP 桥接时，可声明自定义工具、客户端工具搜索和命名空间函数。服务将适配后的函数提交上游，再将流式调用和终态输出还原；下一轮可用同一调用 ID 提交执行结果。工具名称冲突会在出站前返回错误。功能验证待本地 Docker 执行。[计费轮次](../src/personal_keys/gateway/responses_ws/paid.rs)

**OpenAI 网关 / Responses · 首轮服务不可用。** 原个人 Key 在桥接调用遇到临时服务故障时可沿用当前 WebSocket 等待替代账号。客户端只收到成功尝试的创建与输出事件。候选全部失败时收到 1013；已建立对话的后续请求仍由原账号处理。故障转移时，客户端提供给首个账号的轮次状态头随该次尝试结束。[连接入口](../src/personal_keys/gateway/responses_ws/wire.rs) · [轮次状态](../src/personal_keys/gateway/responses_ws/turn_state.rs)

**OpenAI 网关 / Responses · 客户端重连。** 显式 HTTP 桥接支持新连接携带响应 ID 和客户端自带历史重新发起请求。后端以本连接的输入拼装上游 POST，仅在同一连接内累计重放内容。首轮等待有效输出期间先暂存创建事件；上游省略创建时间时，创建事件和终态可复用本轮时间。[续接与准入](../src/personal_keys/gateway/responses_ws/wire.rs) · [事件与结算](../src/personal_keys/gateway/responses_ws/paid.rs)

**OpenAI 网关 / Live 控制接口。** 迁移后，对已恢复的关闭记录，调用者先通过个人 Key 和 Live 分组准入。保留期内，原用户、Key、入口组均匹配时返回 404，其他已准入身份返回 403。保留期结束后均返回 404。端到端结果待 Docker 验收。[归属查询](../src/personal_keys/gateway/live/identity.rs) · [候选库恢复](../src/bin/easyapi-users/live_cache/identities.rs)

**账号管理 / 同源迁移预检 · 核对分组。** 通过目标预检查看待恢复或已绑定账号的分组总数、缺失、多出、优先级变化和源分组删除状态变化。选择恢复关联子账号时同时核对子账号。重复导入保留目标的后续编辑，迁移 CLI 在标准错误中列出有差异的源账号 ID 及差异计数。[预检返回](../src/accounts/import.rs) · [迁移 CLI](../scripts/import-account-backup.py)

**OpenAI 网关 / Responses · 同线程重连。** 使用显式 HTTP 桥接或由大首帧自动切换的 OpenAI API Key 账号，后续请求会携带最近成功轮次的状态头。客户端可通过线程、会话或请求的 `prompt_cache_key` 标识对话；均缺失时按稳定输入前缀摘要查找。后台 memory 请求与主对话分别保存状态。账号密钥轮换后，已知属于旧凭据的状态会从桥接请求中移除。[状态匹配](../src/personal_keys/gateway/responses_ws/turn_state.rs)

**OpenAI 网关 / Responses · 大首帧自动走 HTTP。** 平台保留原账号编辑和客户端 WebSocket 入口。对于已具备原生 WebSocket 调度资格的 OpenAI API Key 账号，部署项 `gateway.openai_ws.http_bridge_enabled` 和 `http_bridge_threshold_bytes` 控制大首帧的计费转发。默认阈值为 15 MiB，已带上一响应 ID 的新连接沿用原续接流程。[部署配置](../src/gemini_config/openai_ws.rs) · [网关入口](../src/personal_keys/gateway/responses_ws/wire.rs)

**账号管理 / OpenAI API Key · Responses 传输模式。** 原账号配置选中 HTTP 桥接后，客户端仍使用 Responses WebSocket。后端按计费轮次向上游发起流式 HTTP 请求，上游明确返回 4xx 时释放该轮预留。同连接的多轮输入和工具调用可随续接请求重放。纯预热请求待接入。[传输实现](../src/personal_keys/gateway/responses_ws/http_bridge.rs) · [续接实现](../src/personal_keys/gateway/responses_ws/paid/replay.rs)

**迁移报告 · Live 历史用量。** 管理员可在候选库迁移结果的 `usage_billing_key_audit.live_usage` 查看重复结算身份数与额外用量行数。同一请求哈希分属不同个人 Key 时分别核对；请求与会话哈希不匹配的行计入无效身份。[对账实现](../src/bin/easyapi-users/billing_dedup/live.rs)

**Grok 账号管理 · 查看已保存的额度。** 管理员打开账号列表或详情时，可读取旧快照中的账单周期、周/月查询的失败窗口和按产品用量。原额度卡片可据这些字段的变化重新请求用量。账号响应按公开字段投影，原始请求头和产品记录的私有字段留在存储侧。[账号列表](../src/accounts/list.rs) · [快照投影](../src/accounts/grok_editor.rs)

**Live · 客户端在媒体到期后重连。** 对尚未标记关闭的会话，媒体到期后 5 分钟内，原身份且来源获准的客户端可完成 WebSocket 握手，随后收到 1011 和 `live sideband closed`。已标记关闭的记录从关闭时起保留身份 24 小时，在此期间原身份收到 404，其他有效身份收到 403。保留期结束后，控制入口返回 404。[归属查询](../src/personal_keys/gateway/live/identity.rs) · [握手与关闭](../src/personal_keys/gateway/live/control.rs)

**Live · 租约过期后的并发显示。** 一个会话超过 60 秒未续租后，个人 Key 列表、用户仪表盘及管理员并发统计释放该占用。普通网关请求可在原队列内继续，WebSocket 后续轮次重新检查剩余并发额度。会话身份和控制权限仍按各自截止时间检查。[租约截止时间](../migrations/0423_live_lease_heartbeat.sql) · [个人 Key 并发查询](../src/personal_keys/repo.rs)

**Live · 建会并发。** 用户从两个 Live 建会入口发起请求时，已有有效会话与普通请求共享用户并发上限。同用户更换个人 Key 后仍受该上限约束。超限返回 429。[建会入口](../src/personal_keys/gateway/live.rs)

**Live · 用户当前并发。** 用户在用量仪表盘查看自己的当前并发。管理员可在用户管理按当前并发排序，或在运维监控查看用户的占用与排队。三个入口均汇总普通请求和未关闭且未到期的 Live 记录；排队数单列。原有菜单、参数和权限沿用现有入口。[个人统计](../src/usage_history/dashboard.rs) · [管理员列表](../src/user_directory/repo.rs) · [运维监控](../src/accounts/ops_stats/concurrency.rs)

**账号迁移 · Spark 子账号代理回退。** 管理员用同源快照恢复关联的 Spark 子账号时，预检和正式导入会核对它的当前代理、回退前原代理及各自的备用端点。来源关系有歧义或目标回退策略不匹配时，现有导入入口返回冲突。[关联账号恢复](../src/accounts/import/linked_shadow.rs)

**1195 · 个人 Key / Responses WebSocket 多轮工具调用与断线重连。** 使用可复用原生 API Key 连接时，同一 Key 和分组可在重连首帧指定该连接上更早的已结算响应 ID；每个 ID 单独到期。客户端在原会话提交工具结果而省略响应 ID 时，网关可据上一已结算响应补齐。输入含实际工具调用上下文时按客户端提交的历史处理。[原生 WS 入口](../src/personal_keys/gateway/responses_ws/wire.rs)

**1194 · 个人 Key / Responses WebSocket 的重连续接。** 重新建立客户端连接后，首帧可带上模型名和前一条已结算响应的 ID，继续使用同一上游连接。原客户端仍持有连接时可有界等待；若响应绑定丢失，返回 1008 并提示重新开始会话。续接按本次请求的价格和权限处理，沿用上一次已核定的上下文 token 数和图像标记。[连接选择](../src/personal_keys/gateway/responses_ws/pool/connections.rs) · [计费用量](../src/personal_keys/gateway/responses_ws/paid.rs)

**1193 · 个人 Key / Responses WebSocket 重连，管理员仪表板 / 连接数。** 正常结束轮次后关闭客户端，或达到轮间空闲时限，上游连接可留在池内，仪表板仍计一条已建立连接。使用相同个人 Key 重新建连时，符合绑定条件的空闲连接可供新的首轮使用。每个客户端分别取得鉴权、并发槽位和计费凭据。异常终止的轮次直接丢弃上游连接。[连接与队列](../src/personal_keys/gateway/responses_ws/pool/connections.rs) · [会话结束与首轮复核](../src/personal_keys/gateway/responses_ws/wire.rs)

**1192 · 账号管理 / 当前并发和仪表板 / WS 连接数。** 同一 API Key 上游账号的原生 WS 请求结束后，账号详情的当前并发释放一个槽位；等待下一轮时，上游连接继续计入仪表板。新建轮次与 HTTP 请求共享管理员设定的账号并发上限。账号忙与上游池满的关闭码均为 1013，原因分别指出账号或连接池繁忙。仪表板显示本实例实际配置的连接上限。[账号详情](../src/accounts/list.rs) · [WS 轮次](../src/personal_keys/gateway/responses_ws/wire.rs) · [连接池计数](../src/personal_keys/gateway/responses_ws/pool.rs)

**1191 · 个人 Key / Responses WebSocket 的多轮调用和失败回执。** 已支持的 API Key 网关轮次在缺少事件类型时使用 `response.create`，后续轮次可同时沿用模型。非法 JSON 和 `response.append` 返回策略关闭原因。长响应按相邻上游数据事件计时，控制帧不延长等待。已转发部分响应后发生上游读取中断，客户端先收到 `response.failed`，再收到关闭码 1011。[原生连接处理](../src/personal_keys/gateway/responses_ws/wire.rs) · [计费轮次](../src/personal_keys/gateway/responses_ws/paid.rs)

**1190 · 账号管理 / API Key 账号的 Responses WebSocket 地址与代理。** 网关按账号详情中保存的上游基础地址生成握手目标，保留版本路径和查询参数。有代理的账号也可进入已支持的 WS 连接池模式。按部署的模式路由开关读取原布尔字段或模式字段，全局强制 HTTP 时退出 WS 候选。再次使用已连接的上游前核对账号地址、代理身份与配置、令牌和覆盖头。已打开的会话可在后续轮次发送二进制 JSON。[地址选择](../src/accounts/openai_ws/destination.rs) · [握手与会话](../src/personal_keys/gateway/responses_ws/wire.rs)

**1189 · 个人 Key 列表与详情的当前并发。** 原页面按 Key 显示正在占用用户槽位的请求数，加上该用户及 Key 名下未关闭、未过期的 Live 身份记录。列表支持升序和降序，并发相等时以 ID 同向排序，再按页显示。Responses WebSocket 等待首帧或下一轮时释放用户和 Key 请求槽。管理员的按用户及按组 Key 查询沿用固定版各自的数据字段。[原页面列](../frontend/src/views/user/KeysView.vue) · [读取与排序](../src/personal_keys/repo.rs) · [WebSocket 单轮生命周期](../src/personal_keys/gateway/responses_ws/wire.rs)

**1188 · 个人 API Key 迁移与「最近使用 IP」。** 原用户列表及管理员查看指定用户 Key 时，按该用户和 Key 查找最新有地址的用量。相同用量时间按记录 ID 倒序，清理过的记录退出列表查询。详情和按组查看沿用原字段语义。旧库中空的有序组列表可沿用主组，已撤销的 Key 在迁移后保留历史身份。[用户列表](../src/personal_keys/repo.rs) · [用量详情](../src/usage_history/record.rs) · [旧 Key 投影](../src/personal_keys/legacy.rs)

**1187 · 账号管理 / 批量编辑转发设置。** 原面板按选中账号或筛选结果保存上游地址、OpenAI 透传和 OAuth／API Key 各自的 WebSocket 模式。调整地址后，旧上游的计费探测结果失效。OpenAI OAuth 的命名空间开关可通过单账号或批量编辑保存；HTTP Responses 转发时保留或摊平工具声明，客户端可用原名称识别返回的调用。[批量编辑页](../frontend/src/components/account/BulkEditAccountModal.vue) · [详情与配置](../src/accounts/openai_ws.rs) · [HTTP 转发](../src/personal_keys/gateway/responses_ws/http/dispatch.rs)

**1186 · 账号管理 / 编辑账号与批量编辑。** 原账号详情可回读有序临时停调规则、预热拦截开关及自定义错误码。普通账号可按原编辑器提交规则。OAuth 或 Setup Token 关闭最后一个开关时，页面显式提交关闭值，以兼容空凭据对象表示无改动的原接口。上游账号支持修改地址、保留已有密钥或显式换钥。原批量编辑面板可提交预热拦截与错误码选项。菜单、布局和可见控件沿用原版。[编辑页](../frontend/src/components/account/EditAccountModal.vue) · [详情](../src/accounts/list.rs) · [保存](../src/accounts/edit.rs)

**1185 · 账号管理 / 套餐筛选。** OpenAI 账号探测、指纹采样或网关请求收到新套餐时，账号详情、套餐下拉框和筛选列表读取同一份套餐结果。已关联的 Spark 账号继承主账号套餐，凭据和限流状态各按原归属保存。旧记录套餐字段为空时归入“未识别”。[原列表](../frontend/src/views/admin/AccountsView.vue) · [套餐统计](../src/accounts/tiers.rs) · [列表过滤](../src/accounts/list.rs)

**1184 · 账号管理 / 测试连接与调度状态。** Antigravity OAuth 账号多轮遇到同一种上游 INTERNAL 500 时，原账号页可读取暂停截止时间与原因，或读取最终禁用状态。图片模型故障只写该模型的截止时间。普通 500、混合错误以及单次失败均不累计整轮。页面回显、定时探测与模型调用待 Docker 验收。[调度写入](../src/accounts/dispatch/gemini/internal500.rs) · [探测入口](../src/accounts/connection_test/antigravity/retry.rs)

**1183 · 账号管理 / 手动及定时连接测试。** 原弹窗和定时计划读取同一账号的模型限流与额外积分设置。短暂容量不足时等待上游恢复，模型长时间限流时返回模型与限流提示。明确耗尽额外积分时记录 5 小时的积分冷却。页面操作及定时结果留待 Docker 验收。[探测逻辑](../src/accounts/connection_test/antigravity/retry.rs)

**1182 · 账号管理 / 测试连接。** 点击 Antigravity OAuth 账号的测试按钮后，原弹窗可先显示请求模型，随后等待凭据准备与上游回复。仅收到开始事件时关闭弹窗可取消尚未开始的工作。成功时，非空文本一次返回，然后发送成功事件。手动和定时入口共用该流程。页面及历史回显待 Docker 核对。[原弹窗](../frontend/src/components/admin/account/AccountTestModal.vue) · [后端实现](../src/accounts/connection_test/antigravity.rs)

**1181 · 账号管理 / 连接测试与定时测试。** 旧 Antigravity OAuth 账号缺少主项目时，后端查询上游项目，必要时用上游返回的默认套餐登记项目。再次打开账号编辑器可以读取回填的项目。遇到令牌刷新失败，原临时不可调度详情可读取暂停截止时间与脱敏原因。页面交互和定时历史待 Docker 验收。[项目回填](../src/accounts/connection_test/antigravity_token.rs) · [临时暂停](../src/accounts/connection_test/repo.rs)

**1180 · 账号管理 / 手动连接测试与定时测试。** Antigravity OAuth 账号可用保存的项目与代理发起文本探测。弹窗显示请求模型，调度使用映射后的模型；返回内容合并为一个文本事件。定时计划走相同的后端入口。普通连接、历史结果及异常状态均待 Docker 验收。[探测实现](../src/accounts/connection_test/antigravity.rs)

**1179 · 账号管理 / Antigravity 用量。** 原账号列表批量加载额度，点击单个账号可强制刷新。Rust 返回逐模型用量、能力、旧型号转发、共享分组的 5 小时与周窗口，以及上游提供的套餐和 AI Credits。套餐或分组接口失败时，仍返回已取得的模型额度。账号验证或申诉链接从上游响应提取，错误正文中的凭据不回显。该平台 OAuth 账号的手动与定时连接测试仍待接入。[原用量控件](../frontend/src/components/account/AccountUsageCell.vue) · [统计字段](../src/accounts/antigravity_usage/report.rs)

**1178 · 账号管理 / Anthropic OAuth 主动刷新。** 管理员在账号用量单元格点击刷新，普通 OAuth 账号使用保存的访问令牌和代理获取 5 小时、7 天、Sonnet 与 Fable 窗口。主动响应缺 Fable 时显示已有被动采样。账号列表的批量查询和指定 passive 的单查继续读取本地快照；合成账号也使用快照。已配置专用 TLS 传输的主动查询仍待接入。[原刷新按钮](../frontend/src/components/account/AccountUsageCell.vue) · [查询入口](../src/usage_history/admin/account_usage.rs)

**1177 · Key 自助用量与模型目录。** 原 Key 查询页可读取今日和累计消耗、最近五分钟 RPM/TPM、平均耗时、每日用量及请求模型排行。每日用量支持 1 至 90 天；模型日期筛选独立于每日天数。各项仅查询当前凭据所属用户及 Key。简易模式的通用模型目录和 Antigravity 只读入口沿用身份及分组检查。原页面显示待 Docker 验收。[原查询页](../frontend/src/views/KeyUsageView.vue) · [历史统计](../src/usage_history/key_lookup.rs)

**1176 · 个人 API Key / 最近使用时间。** 用户用有效 Key 访问已关闭的 Live 功能后，Key 详情会显示此次使用时间，连续请求仍遵循既有更新间隔。建会及控制请求使用当前分组的 Live 开关。[个人 Key 详情](../src/personal_keys/repo.rs) · [Live 准入](../src/personal_keys/gateway/live.rs)

**1175 · 用量明细 / 历史 Live 通话。** 切换对账按每个用户 API Key 归属通话用量。同号其他 Key 的时长和费用从本通话核对中剔除。迁移摘要另列发现跨 Key 同号用量的会话数。[Live 对账](../src/bin/easyapi-users/live_cache.rs)

**1174 · 账号管理 / 文件导入、创建和改名。** 普通文件导入对超长或含空字符的名称返回行级错误，其他有效账号可继续导入。创建账号和单项改名也校验 100 字节上限。批量改名沿用旧数据库的 100 字符上限。[文件导入行](../src/accounts/dto.rs) · [创建](../src/accounts/create.rs) · [改名](../src/accounts/edit.rs) · [批量编辑](../src/accounts/bulk_metadata.rs)

**1173 · 用量明细 / 历史 Live 通话。** 面板迁移工具逐条核对 Live 用量与当前、归档扣费幂等键的关联。切换时可在迁移摘要查看不同关联状态的记录数，覆盖 Redis 会话已过期的记录。Live 成功建会、双向控制和新通话结算仍待接入。[历史用量](../src/bin/easyapi-users/archive/live.rs) · [扣费关联对账](../src/bin/easyapi-users/billing_dedup/live.rs)

**1172 · 个人 Key / Claude 消息计数。** 管理员在原账号表单为 Anthropic 服务账号设置模型映射、地区与代理后，个人 Key 可从 `/v1/messages/count_tokens` 或 `/messages/count_tokens` 发起计数。映射后的型号保留在请求体，URL 使用该型号的地区。上游正常返回时保留计数响应，换取凭据失败返回 502，限流沿用计数入口的错误处理。Docker 功能验收待执行。[原账号表单](../frontend/src/components/account/EditAccountModal.vue) · [账号调度](../src/accounts/dispatch.rs) · [Vertex 计数端点](../src/accounts/dispatch/vertex_messages.rs)

**1171 · 账号管理 / Bedrock 模型映射。** 原表单可以继续保存 AWS 应用推理配置 ARN 或 ID。个人 Key 调用该映射时，由 Rust 查询该配置的基础模型并计算用量上限；缓存写入和工具能力按基础模型处理。配置查询失败或模型不一致时，付费推理在预留余额前终止。用量明细中的上游模型保留实际调用的资源标识。页面及用量待 Docker 验证。[账号编辑](../frontend/src/components/account/EditAccountModal.vue) · [账号签名](../src/accounts/dispatch/bedrock.rs) · [调度](../src/personal_keys/gateway/count.rs)

**1170 · 账号管理 / OpenAI API Key 与系统日志。** 自动模式下，运营人员可按组件 `service.openai_probe` 查找已提交的探测结果。警告表示后续自动路由会使用 Chat Completions。探测期间编辑备注会保留新备注，切换到强制模式或更换代理端点后，旧请求的结果会丢弃。[账号保存](../src/accounts/edit.rs) · [探测写回](../src/accounts/responses_probe.rs) · [系统日志](../src/settings/ops/system_logs/sink.rs)

**1169 · 账号管理、个人 Key 与 Live 用量。** 原账号模型映射填写指向已收录 Claude 型号的 Bedrock 基础模型 ARN 或系统推理配置 ARN 后，付费 Messages 可解析对应的计量上限。区域由保存的账号配置决定。用量明细继续保留完整上游型号。旧 Live 用量迁移逐行核对用户请求型号、上游型号和记录时间。页面操作及扣费待 Docker 验证。[模型映射表单](../frontend/src/components/account/EditAccountModal.vue) · [准入计量](../src/personal_keys/gateway/messages.rs) · [历史用量迁移](../src/bin/easyapi-users/archive/live.rs)

**1168 · 账号管理、个人 Key 与用量明细。** 原账号页配置或导入的 Bedrock 账号可以参与付费消息调度。同步返回 JSON，流式把 AWS 事件转换为原 Messages 客户端可读的 SSE。用量查询可读取区域模型 ID，计费使用对应的 Claude 型号。本阶段仅改后端。真实服务响应、原页面显示及扣款仍待 Docker 核对。[原账号表单](../frontend/src/components/account/CreateAccountModal.vue) · [流式解码](../src/personal_keys/gateway/messages/bedrock.rs) · [用量视图](../migrations/0419_bedrock_messages.sql)

**1167 · 个人 Key 与 Bedrock 账号计数。** 原账号管理页配置或导入的 Bedrock 账号，在所属分组内可被计数请求选中。选中后原入口和根路径别名返回固定版的能力提示。分组没有可用账号时沿用调度错误。页面与网关结果待 Docker 核对。[账号表单](../frontend/src/components/account/CreateAccountModal.vue) · [网关](../src/personal_keys/gateway/count/native.rs)

**1166 · 账号模型映射和用量查询。** Anthropic 服务账号保存目录支持的 Vertex 日期版本后，个人 Key 可经原 Messages 入口调用。用户侧用量继续展示请求模型，管理员可查看实际发送的 `@日期` 模型及上游声明。前端沿用原表单和用量页面。同步、流式和两种角色的页面结果待 Docker 验收。[用量查询](../src/usage_history/admin/repo.rs) · [计量和回执](../src/personal_keys/gateway/messages.rs)

**1165 · 账号管理与个人 Key 调用 Vertex。** 原账号页面保存的 Anthropic 服务账号可参与用户付费 Messages 调度。项目和模型地区决定 Google 预测地址，同步与 SSE 请求分别使用对应方法。仅允许 OAuth 的分组排除服务账号。页面操作、实际回执和扣费待 Docker 验证。[原账号页面](../frontend/src/components/account/CreateAccountModal.vue) · [账号选择](../src/accounts/dispatch.rs)

**1164 · 账号管理的旧账号导入与容量显示。** 原账号备份经来源绑定后，账号详情、列表和分组容量使用已迁入的会话活动记录，网关可继续使用原分组选中的账号。计数按原分钟生效，会话按原最后活动时间计算空闲期限。导入预检给出预计恢复的成员数、已过期绑定数和保留的目标绑定数。沿用原页面，交互与调度待 Docker 验收。[容量恢复](../src/accounts/import/capacity.rs) · [账号会话](../src/accounts/dispatch/sessions.rs)

**1163 · 账号管理中的用户消息队列。** 原账号编辑器保存的串行或节流模式已接入 OAuth 与 Setup Token 账号的付费消息。未指定有效账号模式时读取部署配置，默认关闭。串行按账号独立等待，节流按当前分钟成功消息数与基础 RPM 决定发送延迟。队列等待中的流式请求沿用网关的 SSE 心跳。页面操作和响应时序待本地 Docker 验证。[账号字段读取](../src/accounts/capacity.rs) · [两种模式的转发](../src/personal_keys/gateway/count/queue.rs)

**1162 · 账号容量、分组容量与窗口费用阈值。** 原账号列表及详情提供当前活跃会话数，同一账号的并发请求按会话去重。分组容量按可调度账号归集占用。付费消息使用最大会话数和空闲超时，单独计数不登记会话。两条入口都应用窗口费用上限，达到上限后仅既有绑定可使用预留额度，到达预留上界时该账号退出候选。实际页面与调度结果待 Docker 核对。[容量页面](../frontend/src/components/account/AccountCapacityCell.vue) · [容量查询](../src/accounts/capacity.rs) · [窗口阈值](../src/accounts/dispatch/capacity.rs)

**1161 · 账号管理 / RPM 与分组容量。** Anthropic OAuth、Setup Token 的基础 RPM 和粘性缓冲由原账号表单配置；同一分组的会话匹配用于后续请求的账号选择。原账号容量控件和分组容量摘要读取当前分钟的请求数。窗口费用上限、最大会话数与队列的调度行为仍需接入。[容量控件](../frontend/src/components/account/AccountCapacityCell.vue) · [账号容量](../src/accounts/capacity.rs) · [会话键](../src/personal_keys/gateway/count/session.rs)

**1160 · 账号管理 / Anthropic 自定义 Base URL。** 原编辑控件可回显、修改和关闭 OAuth 或 Setup Token 账号的中继地址。个人 Key 的消息和 token 计数使用账号中继设置。API Key 账号使用自身的地址配置。待 Docker 验收页面回显和实际调用。[原编辑控件](../frontend/src/components/account/EditAccountModal.vue) · [回显与编辑](../src/accounts/capacity.rs) · [调度](../src/accounts/dispatch.rs)

**1159 · 账号管理、缓存设置与用量记录。** 普通 Anthropic OAuth 和 Setup Token 账号可供个人 Key 计数及发送消息。原缓存设置开启后，消息请求中已有的 ephemeral 断点使用 1h。原账号编辑页的缓存时长设置优先决定费用分类；仅启用全局注入时，按 5m 归类。用户和管理员用量记录读取此次回执的分类标记。真实服务响应、页面回显及专用保护账号仍待验证或补齐。[原账号表单](../frontend/src/components/account/CreateAccountModal.vue) · [用量记录](../src/usage_history/record.rs) · [缓存处理](../src/personal_keys/gateway/messages/cache_ttl.rs)

**1158 · 账号管理 / 导入备份与查看模型指纹。** 首次绑定到同源旧账号后，管理员可从原模型指纹弹窗查看旧库保存的当前任务。备份中的任务 ID、使用的 Key 或状态与源快照不一致时，导入返回冲突。已绑定账号取消任务后，重放原备份保留取消结果。普通备份导入和旧候选库沿用既有行为。页面操作待 Docker 验收。[导入与重跑](../src/accounts/import.rs) · [弹窗](../frontend/src/components/admin/account/ModelFingerprintModal.vue)

**1157 · 账号管理 / 模型指纹与连接测试提示词。** Anthropic OAuth、Setup Token 账号的手动和定时指纹任务已接入后台原生 Messages 采样，使用所选上游模型、分组和用户 Key。历史单会话模式沿用前轮对话，新独立模式逐轮建立输入。普通连接测试的 Claude Messages、Bedrock 与 OpenAI Responses 也会使用弹窗填写的文本，留空时保留各自默认探测内容。真实服务响应和原页面展示待验收。[模型指纹弹窗](../frontend/src/components/admin/account/ModelFingerprintModal.vue) · [采样任务](../src/accounts/fingerprint/jobs/sampler.rs) · [普通连接测试](../src/accounts/connection_test.rs)

**1156 · 账号管理 / 测试连接与定时测试。** Anthropic OAuth、Setup Token 账号可用保存的访问令牌请求固定 Messages 地址。弹窗使用选中的模型，留空时使用 claude-sonnet-4-6；API Key 的模型映射不参与这两种账号的探测。探测沿用文本增量、结束及错误事件，定时计划使用同一入口逻辑。管理员会话、全局管理 Key、全权限管理 Key 可发起手动测试。缺令牌时返回错误事件。真实上游结果及页面操作待 Docker 验收。[原弹窗](../frontend/src/components/admin/account/AccountTestModal.vue) · [探测请求](../src/accounts/connection_test/claude.rs) · [结果处理](../src/accounts/connection_test/repo.rs)

**1155 · 账号管理 / 保护设置和账号备份导入。** 管理员可通过原面板重提已保存且适用的同一专用策略。空模式使用 legacy。成功重提读取当前详情，保留其后编辑的并发与还原快照。无效配置会提示先还原或修复；关闭仍经原确认操作。首次绑定旧账号时，备份未携带的保护字段、旧标记省略的还原快照可从同源候选库恢复。首次启用、切换专用策略、升级模式一 v2 仍待实现。页面行为待 Docker 验收。[原面板](../frontend/src/components/account/AccountProtectionPanel.vue) · [保护操作](../src/accounts/protection.rs) · [绑定导入](../src/accounts/import.rs)

**1154 · 网关 Live / 按会话连接。** 两个控制地址分别为 `GET /v1/live/{call_id}` 和 `GET /backend-api/codex/{call_id}`。关闭分组 Live 开关会拒绝控制请求。未知、过期或本人已关闭的通话返回 404，使用另一把有效 Key 访问尚在期限内的通话返回 403。活动通话可进入握手及 Origin 检查，上游双向控制和实时结算仍待实现。[网关路由](../src/personal_keys/gateway.rs) · [归属判断](../src/personal_keys/gateway/live/identity.rs)

**1153 · 用量记录 / Responses HTTP 参考图。** 用户在文本请求中提交参考图后，个人和管理员用量页可从同一回执读取图片输入、缓存和费用。分组关闭图片生成时仍可提交参考图请求文字描述。原生接口接收图片 URL 和文件 ID。使用 Chat 回退的账号按原顺序传送文字和图片 URL。直接调用 Chat Completions 时，标准用户图片消息也可路由至 OpenAI 的 Chat 或 Responses 上游。功能待 Docker 验收。[回退转换](../src/personal_keys/gateway/responses_ws/http/response_input.rs) · [用量场景](../tests/auth_http/responses_http.rs)

**1152 · Live / 建会表单。** 两个建会入口的 multipart 字段支持 quoted-printable 内容传输编码。解码后的会话使用既有模型转发、停用模型检查与内容审核。功能待 Docker 验收。[表单实现](../src/personal_keys/gateway/live/request.rs) · [建会场景](../tests/auth_http/embeddings.rs)

**1151 · 用量记录 / WebSocket 图片输入。** 客户端可以随请求提交参考图，也可以把上轮结果回传用于描述。在已有图片上下文中只问文本时，后端按上游报告的本轮图片输入和缓存 token 结算。图片生成开关继续控制新生成操作。原用量页沿用现有图片输入和费用字段，页面显示待 Docker 验收。[逐轮计量](../src/personal_keys/gateway/responses_ws/paid.rs) · [用量字段](../src/usage_history/record.rs)

**1150 · 个人与管理员用量 / WebSocket 出图。** 通过 Responses 连接请求托管图片时，客户端可接收进度、预览和最终图片。用量记录按轮结算，同一张图出现在单项完成事件和响应终态时只计一次。继承型号后仍声明工具但只返回文本，按该轮文本报价结算。撤销图片权限后再次请求生成应被拒绝。待 Docker 从原用量入口核对。[转发实现](../src/personal_keys/gateway/responses_ws/paid.rs) · [合并场景](../tests/auth_http/composite_ws.rs)

**1149 · 个人与管理员用量 / Responses 混合出图。** 沿用原用量页和 /v1/responses 入口。图片工具有实际产出时，用量详情从同一回执读取张数、尺寸来源、档位分布和图像输出 token。分组或渠道指定 token 价格时按 token 计费，其他出图请求按图片报价计费。仅声明工具且未出图时显示原文本计费。同步和流式 HTTP 的页面与扣款结果待 Docker 验收。[用量记录](../src/usage_history/record.rs)

**1148 · 网关 / 工具参数与命名空间。** OpenAI、Anthropic、Grok 和兼容的国产平台会修复声明根部唯一的空类型及嵌套约束中的空 required。缺少根类型的 parameters 仅在 oneOf、anyOf 全部可证明为对象分支时补 object。OpenAI 额外处理不支持的正则；删除 patternProperties 的键时同步放开已有的 additionalProperties 限制。消息内容、默认值与示例按原值传递。Lite 在合并同名声明前应用这些规则。[Schema 处理](../src/personal_keys/gateway/responses_ws/tool_schema.rs) · [HTTP 转发](../src/personal_keys/gateway/responses_ws/http/dispatch.rs) · [WebSocket 转发](../src/personal_keys/gateway/responses_ws/wire.rs)

**1147 · 网关 / Responses Lite 工具声明。** 显式选择 Lite 的文本请求使用覆盖所有轮次的推理上下文，并关闭并行工具调用。已有 additional_tools 输入项可以与顶层命名空间合并；声明的 UUID 形式 ID 与同一请求内的引用同步缩短。HTTP 账号覆盖触发的格式错误和客户端自行选择 Lite 的错误分别处理。原界面及数据库结构沿用上一阶段。[HTTP 转发](../src/personal_keys/gateway/responses_ws/http/dispatch.rs) · [WebSocket 转发](../src/personal_keys/gateway/responses_ws/wire.rs)

**1146 · 网关 / Responses WebSocket 客户端工具。** 文本连接可携带函数、自定义工具、命名空间和客户端工具搜索声明。调用项、参数或自定义输入的增量及结束事件保留关联 ID；客户端可在同一连接用 previous_response_id 回传文本工具结果，沿用上一轮型号。推理摘要事件与加密上下文可随工具调用传递。托管搜索和托管生图的计量仍单独跟踪。[请求和事件](../src/personal_keys/gateway/responses_ws/paid.rs) · [连接准入](../src/personal_keys/gateway/responses_ws/wire.rs)

**1145 · 渠道管理 / 平台选项与账号管理 / Codex 图片工具。** 活动渠道可保存旧图片桥接开关，以及原表单六个平台的搜索模拟维度；其中 Anthropic Messages 按运行配置拦截搜索请求。OpenAI 账号编辑页可回读、保存或清除旧桥接选项与图片工具策略。Codex 文本请求按所选账号策略移除客户端图片命名空间，保留其他函数与显式声明的托管工具。原有图片权限与计费准入继续执行，托管生图成功和 WebSocket 的完整工具调用仍待验收与补齐。[账号配置](../src/accounts/openai_ws.rs) · [过滤规则](../src/personal_keys/gateway/responses_ws/image_intent.rs)

**1144 · 分组管理 / 模型转发、渠道管理 / Bedrock CC。** 分组的全匹配规则只作用于有名称的型号，模型列表按相同规则隐藏发生转发的源型号。管理员可以在原渠道表单给已绑定分组的活动渠道启用 Bedrock CC。Messages 使用转换后的请求校验输出额度，并将工具调用 ID 和结果引用按相同规则修正。Live 的建会准入已使用分组转发；成功建会及两个实时控制入口仍待接入可用的设备证明与活动会话。[渠道配置](../src/model_channels/config.rs) · [Messages](../src/personal_keys/gateway/count.rs) · [Live 准入](../src/personal_keys/gateway/live.rs)

**1143 · 平台用户登录与账号管理数据迁移。** 旧用户密码哈希如有 Rust 登录端无法解码的末位，预检报告计入 unsupported_password_hash_or_cost。迁移工具回读每个用户的角色、停用和归档状态、密码哈希、限额与二次认证绑定。账号备份 ZIP 中的并发、优先级、到期时间、凭据对象等已知字段类型有误时，工具在提交第一份文件前报告对应的源账号 UUID。前端沿用原界面。[平台用户](../src/bin/easyapi-users/rehearsal.rs) · [账号管理迁移工具](../scripts/import-account-backup.py)

**1142 · 管理员 / 账号管理 / OpenAI 连接测试。** 管理员选择的模型同时有转发和普通映射时，测试使用转发目标。普通测试按目标模型和账号协议选择文本或图像接口，Compact 模式沿用 Responses；普通 Responses 使用固定探测文本 hi，Chat 使用弹窗输入的文本。重新授权提交停用型号会返回 MODEL_RETIRED。原弹窗、账号存储及安全返回内容待 Docker 验收。[固定版测试分流](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/account_test_service.go#L735) · [账号凭据写回](../src/accounts/reauthorize.rs)

**1141 · 管理员 / 账号管理 / 创建与重新授权。** Gemini AI Studio 能力查询和授权链接可读取原部署配置，Code Assist 与 Google One 继续使用 CLI 客户端。Gemini、Antigravity 的浏览器授权操作及账号凭据写回允许全权限管理 Key；仅有账号凭据编辑权限的 Key 在独立的重新授权入口返回 403。原页面操作待 Docker 验收。[授权配置](../src/accounts/gemini_oauth.rs) · [凭据写回](../src/accounts/reauthorize.rs)

**1140 · 管理员 / 账号管理 / 测试连接。** 四个国产平台的 API Key 账号在原测试弹窗选择模型后可发起 Messages 连接测试，结果沿用开始、流式文本、完成或失败事件。账号管理 API 可读写这些账号已有的 Messages 鉴权方式，省略整个 extra 保留原配置，在完整 extra 中移除该字段可恢复默认。403 和后续成功探测对账号状态的影响待 Docker 验收。[原弹窗](../frontend/src/components/admin/account/AccountTestModal.vue) · [鉴权设置](../src/accounts/anthropic_apikey.rs) · [状态写入](../src/accounts/connection_test/repo.rs)

**1139 · 个人用量、渠道定价与运维日志。** 国产平台和 OpenCode Go 的 HTTP 文本调用、OpenAI 向量调用在候选模型均缺价时，个人用量保留实际 token 数和零费用。管理员可在系统日志按账号和回执查找缺价事件；显式配置为免费的调用不产生此告警。现有页面行为待 Docker 验收。[原网关计费](../src/personal_keys/gateway/messages.rs) · [用量落库](../src/personal_keys/gateway/responses_ws/paid.rs)

**1138 · 管理员 / 分组管理 / 允许访问 Live。** 管理员打开原开关时，后端返回本实例建会所用的不可用原因。原页面可取消或仍然开启分组权限。通过鉴权、分组和额度检查的合法建会请求使用相同的原因返回 503。[原分组表单](../frontend/src/views/admin/GroupsView.vue) · [建会](../src/personal_keys/gateway/live.rs)

**1137 · 管理员 / 账号管理 / 请求完整性。** 普通独立 OpenAI OAuth 账号在原面板选择观察或严格模式后，HTTP Responses 文本请求可以进入原网关。比对区分账号配置的模型别名、订阅接口允许省略的输出预算，以及工具、文本或推理字段的实际丢失。界面及调用结果待 Docker 验收。[管理预览](../src/accounts/protection/preview.rs) · [HTTP 调度](../src/accounts/openai_ws.rs)

**1136 · 管理员 / 渠道管理 / TypeSafe。** 原渠道页可为活动分组发布 TypeSafe 模型映射。System One 保留 jev-latest 原生请求和供应商回包，用量记录区分请求名、渠道目标和出站型号。选择“上游模型”作为限制条件时，选号检查账号自身映射。客户报价按所选计费来源解析。[渠道表单](../frontend/src/views/admin/ChannelsView.vue) · [选号](../src/accounts/openai_ws.rs) · [报价](../src/personal_keys/gateway/messages.rs)

**1135 · 管理员 / 渠道管理 / Kimi、智谱、MiniMax 和 OpenCode Go。** 原渠道表单支持为四个平台分别发布模型映射。Chat 以所属平台的渠道目标选号，账号映射再决定出站型号，OpenCode Go 的自适应规则按出站型号选协议。用量保留请求型号、渠道目标和实际出站型号。[渠道表单](../frontend/src/views/admin/ChannelsView.vue) · [账号选择及协议](../src/accounts/openai_ws.rs)

**1134 · 管理员 / 渠道管理 / DeepSeek 模型映射。** 可在原渠道编辑页给分组发布 DeepSeek 别名。Chat 按渠道目标选择账号，再应用账号自身的出站规则。用量历史沿用请求型号、渠道目标和实际账号字段。运行结果待本地 Docker 验收。[原页面](../frontend/src/views/admin/ChannelsView.vue) · [发布条件](../src/model_channels/config.rs) · [协议回显](../src/personal_keys/gateway/responses_ws/http/dispatch.rs)

**1133 · 管理员 / 分组管理 / 保存设置。** 管理员可随分组描述、模型转发配置一起提交详情中的 ID、排序值或账号计数。服务只写入该入口允许编辑的字段，排序仍走原排序入口。旧等级倍率格式错误时整个更新返回 400；受限管理 Key 继续要求请求只含模型展示配置。[原页面](../frontend/src/views/admin/GroupsView.vue) · [分组编辑](../src/groups/update.rs) · [固定版受限入口](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/handler/admin/custom_admin_key_group_models.go#L86)

**1132 · Live / 提交会话与切换对账。** 两个建会入口从 SDP 和 session 的普通表单值中取首项，支持空文件名，忽略同名上传文件。迁移工具按有效期和持久化用量列出仍未关闭的旧通话。成功的 WebRTC 建会及控制通道仍待接入。[表单解析](../src/personal_keys/gateway/live/request.rs) · [迁移记录](migration-report.md)

**1131 · 账号管理 / 请求完整性与开放接口。** 管理员在普通 OpenAI API Key 账号保存完整性模式后，个人 Key 的 Chat、Messages 和 Responses 入口可按账号能力使用原生 Chat 上游。具备向量或搜索能力的账号可处理对应的独立调用；能力、分组授权及计费仍由各入口判断。用量明细和重试结果待 Docker 验收。[账号选择](../src/accounts/openai_ws.rs) · [固定版向量发送](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/openai_embeddings.go#L20) · [固定版搜索发送](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/openai_alpha_search.go#L352)

**1130 · 账号管理 / 从旧版账号备份迁移。** 管理员使用 ZIP 迁移工具时，后部文件的已知包头或代理字段重复、代理字段类型错误、影子计数异常均可在联系候选服务前定位到源账号。重复提交同一来源绑定时，可检测回执和数据库行号同时偏离单账号包第 0 行的情况。[ZIP 工具](../scripts/import-account-backup.py) · [账号导入事务](../src/accounts/import.rs)

**1129 · 用户管理 / 用户详情与余额通知。** 迁移时保留旧用户所有有效的历史通知地址，包括超过当前新增上限的记录。旧字符串列表去掉首尾空白并跳过空项；对象列表按源字段顺序读取验证和停用标志。管理员查看在用、归档用户时的实际回显待 Docker 验收。[固定版读取规则](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/notify_email_entry.go) · [详情验收场景](../scripts/legacy_candidate_fixture.py)

**1128 · 账号保护 / 普通 OpenAI API Key 的 Responses 调用。** 管理员可同时配置原渠道模型别名、分组推理强度与账号严格检查。客户端的输出上限如果被上游拒绝，严格模式会终止该次调用；观察模式允许兼容重试。用量页对账、同一请求键重送及分组与复合路由场景待 Docker 验收。[网关实现](../src/personal_keys/gateway/responses_ws/http/dispatch.rs)

**1127 · 账号保护 / 请求完整性。** 管理员在原面板为普通 OpenAI API Key 开启严格检查后，个人 Key 可通过 Chat Completions 调用使用 Responses 的账号。工具定义及输出预算按转换后的协议比对。原生 Chat 上游和 OAuth 账号的严格检查仍待接入。同步、流式调用与用量读回待 Docker 验收。[网关实现](../src/personal_keys/gateway/responses_ws/http/dispatch.rs)

**1126 · 渠道管理 / Antigravity 模型映射。** 管理员可以在原页面发布 Antigravity 分组的模型别名和价格。个人 Key 通过 Messages 调用时，账号可接收的请求名和实际发送的渠道模型分别参与调度和用量记录。原生生成与计数沿用 Gemini 模型动作入口；Anthropic 协议的 count_tokens 在选到账号后仍返回固定版 404。页面、订阅金额和拒绝行为待 Docker 验收。[渠道表单](../frontend/src/views/admin/ChannelsView.vue) · [Messages 和计数调度](../src/personal_keys/gateway/count/antigravity.rs)

**1125 · 渠道管理 / Gemini 原生模型映射。** 管理员可以在原表单保存并发布 Gemini 平台的模型别名。个人 Key 使用别名计数或生成内容时，网关先应用渠道映射，再选账号并解析出站模型。管理员可按用量回执核对请求名、映射名和出站名。实际页面操作与金额待 Docker 验收。[原渠道页](../frontend/src/views/admin/ChannelsView.vue) · [调度实现](../src/personal_keys/gateway/gemini_models/schedule.rs)

**1124 · 渠道管理 / Grok 文本模型映射。** 管理员可在原渠道页为 Grok 分组发布映射和价格。网关用客户端请求名检查账号能否接单，再按渠道和账号配置解析出站模型。用量历史保留三者，可按请求核对模型与扣费。同步及流式响应、价格和拒绝行为待 Docker 验收。[计费与选模](../src/personal_keys/gateway/responses_ws.rs)

**1123 · Live / 旧会话并发占用。** 迁移报告可核对账号、用户和 Key 上仍保留的 Live 并发槽。同一租约占用三个维度时分别计槽，并另外给出去重后的租约数。控制通道的原身份接入、断线恢复及费用结算继续列为待实现。[迁移记录](migration-report.md)

**1122 · API Key / Grok 模型调用与本人用量。** 使用获准分组的 Key 从 Messages 接口发起同步或流式请求，客户端看到原请求模型。用量记录保留 Messages 入口、实际上游端点和结算分组，原生搜索费用按实际计数计算。此次沿用原有页面。界面读回与扣费对账待 Docker 验收。[网关](../src/personal_keys/gateway/responses_ws/http/provider_messages.rs) · [计费](../src/personal_keys/gateway/messages.rs)

**1121 · API Key / Antigravity Messages 与用量历史。** 多绑定 Key 可按有效倍率使用 Antigravity 账号。管理员给订阅组设置备用组时，通用入口可从备用组选号，用量仍记在订阅组。订阅组仅允许 OAuth 且没有合适账号时，请求可改用另一绑定组，并按该组规则扣费。专用入口与通用入口的这些操作待 Docker 验收。[账号选择](../src/personal_keys/gateway/count/antigravity.rs) · [账单回执](../src/personal_keys/gateway/messages.rs)

**1120 · API Key / 跨绑定组 token 计数。** 主分组为 OpenAI 时，转发规则指向 Claude 的计数请求可使用另一绑定组的 Anthropic 账号，返回上游 token 数。待 Docker 验收。[计数入口](../src/personal_keys/gateway/count.rs)

**1119 · API Key / 原生 Messages 与用量历史。** 用户使用绑定多个分组的 Key 调用 Claude 时，网关按倍率选择分组。订阅组无可用账号或上游拒绝后改用余额组时，用量历史按最终命中的组记录费用，入口分组继续控制请求的模型映射和网页搜索渠道设置。以上场景待 Docker 验收。[原生调度](../src/personal_keys/gateway/count/native.rs) · [用量准入](../src/personal_keys/gateway/messages.rs)

**1118 · API Key / 多分组兼容 Messages 与用量历史。** 用户可用绑定多个分组的 Key 调用兼容 Messages。入口分组控制权限和模型映射。可用分组按有效倍率排序，用户用量历史中的分组、订阅和价格随成功调用的分组记录。管理员撤销分组访问权或订阅到期后，重新选号会跳过该组。上述场景待 Docker 验收。[分组资格与排序](../src/personal_keys/gateway/ranked_groups.rs) · [用量回执](../src/personal_keys/gateway/messages.rs)

**1117 · API Key / 兼容 Messages 账号选择。** 简易模式下，用户以绑定单个分组的 Key 调用兼容 Messages 时，可使用其他分组的同平台账号。用量历史记录请求所属分组和实际使用的账号。管理员关闭入口分组的 Messages 权限后，新的调用返回 403。待 Docker 验收。[账号调度](../src/personal_keys/gateway/responses_ws.rs) · [等待与重新鉴权](../src/personal_keys/gateway/responses_ws/http/dispatch.rs)

**1116 · API Key / Messages 调用与用量历史。** 简易模式下，零余额用户可用有权限的 Key 调用 Messages。成功调用按准入时的价格记录用量。启用 Key 金额窗口且该 Key 配有窗口时，费用累计到窗口。达到限额后，再次调用返回 429。原生、Antigravity 及供应商兼容调用均待 Docker 验收。[调用入口](../src/personal_keys/gateway/count.rs) · [兼容入口](../src/personal_keys/gateway/responses_ws/http/dispatch.rs)

**1115 · API Key / 分组与 token 计数。** 简易模式下，零余额 Key 可以调用计数接口。开启金额窗口后，Anthropic、Antigravity 和 OpenAI 兼容计数在窗口耗尽时返回 429。Grok 本地估算仍可用。普通 Anthropic 计数可使用多个绑定组中的账号。OpenAI 兼容计数按倍率顺序尝试授权分组。待 Docker 验收。[计数准入](../src/personal_keys/gateway/count.rs) · [分组排序](../src/personal_keys/gateway/ranked_groups.rs)

**1114 · 用户管理 / 原生 Messages 与 token 计数的 RPM。** 标准模式下，通过准入后，即使账号不可用或写入计费回执失败，管理员仍可看到这次请求的分钟计数。一次客户端请求在服务内部换账号或等待账号时只计一次。Antigravity 计数入口仍区分空账号池和已选中账号但不支持计数这两种情况。待 Docker 验证。[原生计数与调度](../src/personal_keys/gateway/count.rs) · [Antigravity 计数](../src/personal_keys/gateway/count/antigravity.rs)

**1113 · 用户管理 / Responses 请求的 RPM 状态。** 标准模式下，用户和分组的分钟计数包含已准入但无可用账号的请求。单次 HTTP 请求内部重选账号只计一次。WebSocket 首次有效请求进入调度时计数，后续帧沿用该次准入。新连接独立计数。待 Docker 验证。[HTTP 调度](../src/personal_keys/gateway/responses_ws/http/dispatch.rs) · [WebSocket 帧处理](../src/personal_keys/gateway/responses_ws/wire.rs)

**1112 · 图片工作台 / 编辑与用量明细。** 管理员为 Key 绑定多个分组后，图片请求按实际倍率选择可用账号。命中订阅组时，用量明细和订阅扣费使用该组；低倍率组无账号或订阅超限时可回退到余额组。简易模式沿用仅记录用量及可选 Key 窗口规则。Grok 视频的任务查询仍按原用户和 Key 核对归属。待 Docker 验收。[图片计费](../src/personal_keys/gateway/images/repo.rs) · [视频任务](../src/personal_keys/gateway/images/video/lookup.rs)

**1111 · 图片工作台与 Grok 视频账号。** 简易模式下，只有一个绑定分组的 Key 可用同平台其他分组的可调度账号生成图片和视频。用量沿用请求的计费分组。视频查询和下载继续核对任务所有者和原账号。标准模式下，本组没有候选和本组账号不支持请求尺寸分别返回不同错误。多分组调度待完成。[媒体调度](../src/personal_keys/gateway/images/repo.rs) · [视频任务读取](../src/personal_keys/gateway/images/video/lookup.rs)

**1110 · 图片工作台与视频用量。** 简易模式下保留用量历史，启用 Key 金额窗口时按实际成本累计。标准模式下，余额耗尽后仍可查看或取消自己的异步图片任务，重新提交时再检查计费资格。待 Docker 验收。[图片入口](../src/personal_keys/gateway/images.rs) · [异步任务](../src/personal_keys/gateway/images/tasks.rs)

**1109 · 图片工作台 / 生成与编辑、Grok 视频创建。** 标准模式下，同一次请求在内部更换上游账号时只增加一次 RPM。请求通过准入后即使找不到可用账号，管理员仍可查看该次计数。排队后会重新核对 Key 归属及分组，生成、编辑和延长视频也走该流程。待 Docker 验收。[调度](../src/personal_keys/gateway/images/dispatch.rs) · [目标平台解析](../src/personal_keys/gateway/images/repo.rs)

**1108 · 用户管理 / RPM 状态与平台配额。** Gemini 模型动作、OpenAI 兼容 token 计数、Grok 视频查询与下载及 Live 建会的限流拒绝会保留已递增的分钟计数。分组先超限时仅增加分组计数，用户随后超限时保留两层计数。用户平台配额覆盖允许未分组调度的 Antigravity 专用入口，付费请求按实际费用累计。以上流程待 Docker 验收。[网关准入](../src/personal_keys/gateway/eligibility.rs) · [结算](../src/personal_keys/gateway/settlement.rs)

**1107 · 用量记录 / Live 费用。** 原用户用量页显示本次倍率，管理页还使用账号统计成本和账号倍率。迁移候选库按用量 ID 核对通话计费模式、用户倍率、账号倍率、统计成本和账号侧费用。配对 Redis 快照可查看按建会时分组分钟价推算的费用区间及区间外记录数。Docker 场景待测。[历史用量对账](../src/bin/easyapi-users/archive/live.rs) · [固定版管理页](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/frontend/src/views/admin/UsageView.vue)

**1106 · 账号管理 / 切换后重试已提交的复制请求。** 原页面沿用同一操作键。请求仍在处理时，有已提交且能定位的副本就返回该副本，否则提示处理中。失败冷却结束后可重试。旧成功回执重放其历史名称与原 UUID；随后页面刷新列表，加载当前绑定的账号。待 Docker 验证。[复制回执](../src/accounts/duplicate/legacy.rs)

**1105 · 迁移后重试账号复制。** 从旧管理页保留的操作键重试时，已绑定的原账号 UUID 与新页面 UUID 可定位同一个副本。源账号或历史副本尚未绑定、标记对应多个副本时，返回 409。导入预检与首次提交均核对账号文件中的复制标记。待 Docker 验证。[复制入口](../src/accounts/duplicate.rs) · [来源绑定](../src/accounts/import.rs)

**1104 · 账号管理 / 复制账号。** 原页面按源账号复用操作键。完整权限管理 Key 可复制支持的账号类型，副本暂停调度。相同身份重试已完成请求返回原回执；回执存储异常时可按身份、源账号与操作键只读找回已提交的副本。受限管理 Key 无权复制。待 Docker 验证。[复制入口](../src/accounts/duplicate.rs)

**1103 · 账号管理 / 单个新建 OpenAI OAuth 账号。** 管理员或完整权限管理 Key 新建含访问令牌的账号时，创建响应可显示服务器取得的隐私结果。供应商不可达时仍可读到已创建账号以及隐私设置失败状态。使用同一键重试已完成的提交，得到首次完成时的账号快照。待 Docker 验证。[账号创建](../src/accounts/create.rs) · [回执处理](../src/accounts/create/privacy.rs)

**1102 · 账号管理 / 轮换已有账号的凭据。** 管理 Key 可在授权范围轮换 API Key、OAuth 令牌及备份格式中的 session_key。凭据权限和接入地址编辑权限分别核对，单账号成功响应只有 ID、状态。管理员可在原详情查看各项凭据的存在标记，计费探测使用新密钥或地址后重新积累观测。待 Docker 验证。[受限编辑](../src/accounts/edit/scoped.rs) · [原详情](../src/accounts/list.rs)

**1101 · 账号管理 / 通过受限管理 Key 新建账号。** 调用方可在授权的平台、类型与分组内提交 OAuth 凭据，创建响应只返回账号 ID 和状态。管理员可以从原账号详情查看凭据是否已配置及隐私处理结果。受限新建 OpenAI 账号时，服务丢弃客户端提供的隐私结果，由后台实际请求决定。完整权限单建或批建 Antigravity OAuth 账号时，也在创建后处理隐私状态。页面行为待 Docker 验证。[新建账号](../src/accounts/create.rs) · [隐私状态写回](../src/accounts/privacy.rs)

**1100 · 账号管理 / 来源绑定与代理管理。** 旧站单账号文件可能只包含主代理。在新候选库首次绑定时，管理员已配置的主代理若指向不同的备用端点，预检和提交均返回冲突。可在代理管理修正后重试。若文件同时包含两个代理，来源绑定支持主代理排在备用代理之前。普通文件导入继续按文件行序处理。[绑定校验](../src/accounts/import/fallback.rs) · [代理导入](../src/proxies/repo.rs)

**1099 · 账号管理 / 列表与利润明细。** 从旧站绑定账号后，列表与详情展示源创建时间，利润弹窗可据此选择历史日期。在新候选库首次绑定时，详情也保留源更新时间。同一秒内混有毫秒和微秒精度的账号按实际时刻排序并分页。页面行为待 Docker 验收。[账号列表](../src/accounts/list.rs) · [利润弹窗](../frontend/src/components/admin/account/AccountProfitModal.vue)

**1098 · 账号管理 / 从旧站绑定账号。** 管理员迁移使用指定代理的旧账号时，应随账号导出对应代理。文件把指定代理改成直连、指向不同端点，或给原本直连的账号加上代理时，绑定会返回冲突。普通页面独立导入仍按所提交文件创建。实际行为待 Docker 验收。[来源绑定](../src/accounts/import/fallback.rs) · [导入工具](../scripts/import-account-backup.py)

**1097 · 分组管理 / OpenAI 分组的允许访问 Live 开关。** 原页面开启 Live，或已迁入的分组配置有实时分钟价时，该组下的常规模型请求可继续按原规则选路和计费。关闭 Live 时，网关在建会入口检查开关。待在 Docker 核对保存开关后的实际请求。[原分组表单](../frontend/src/views/admin/GroupsView.vue) · [网关分组判断](../src/groups/mod.rs)

**1096 · 账号管理 / 恢复原代理。** 通过来源快照绑定旧账号后，原账号详情可读取备用路由和原代理，并可通过既有操作恢复原代理。若导出文件只有备用代理，管理员可先在代理管理导入对应原代理，再重新预检。缺少匹配或匹配多条时，本次绑定返回冲突。重跑已成功的绑定保留管理员随后的回切。页面操作待 Docker 验收。[导入事务](../src/accounts/import.rs) · [账号回切](../src/accounts/proxy_fallback.rs)

**1095 · 账号管理 / 同步上游支持的模型。** 表单预览及已保存账号的手动同步会补齐模型与映射目标的能力字段。若上游给出上下文上限，优先保留该值；若公共注册表不可用或没有匹配供应商，仍展示同步到的模型及能力不完整提示。[目录结果](../src/accounts/models/preview.rs) · [匹配与补全](../src/accounts/models/registry.rs)

**1094 · 账号管理 / 编辑账号 / 同步上游支持的模型。** 已保存的普通 OpenAI OAuth 账号可从原同步控件读取模型目录。父账号为 Spark 子账号提供凭据，目录写入发起同步的账号。管理员会话和完整权限管理 Key 均可操作，受限 Key 不能预览或同步模型。Docker 交互待验收。[同步入口](../src/accounts/models/sync.rs) · [管理 Key 权限](../src/auth/scoped.rs)

**1093 · 账号管理 → 新建 / 编辑账号 → 同步上游支持的模型。** Antigravity API Key、Kimi、智谱、DeepSeek、MiniMax 和 OpenCode Go 接入原表单的预览与已保存账号的手动同步。预览返回目录，保存账号的同步额外写入模型快照。Gemini AI Studio OAuth 使用账号已有授权；仅填 API Key 的草稿无法提供 OAuth 访问令牌。后台写回前重新核对管理员及账号配置，防止使用旧结果覆盖并发编辑。页面操作待 Docker 验收。[原控件](../frontend/src/components/account/ModelWhitelistSelector.vue) · [请求构造](../src/accounts/models/discovery.rs)

**1092 · 账号管理 / 文件导入与账号详情。** 普通文件导入 OpenAI 账号时，即使文件缺少 extra，也会保存关闭的长上下文计费开关。文件显式开启时沿用该设置，非法值在原导入结果中标出对应行。账号详情和再次导出可读取保存值。[导入字段](../src/accounts/dto.rs) · [共用创建规则](../src/accounts/bulk_openai.rs)

**1091 · 网关 Live / 旧会话。** 管理员切换前可用迁移工具分别核对旧会话的入口分组与计费分组；原两个 Live 控制入口的实时连接仍待实现。[对账实现](../src/bin/easyapi-users/live_cache.rs)

**1090 · 账号调度开关与分组管理。** 原页面停用账号、修改分组或调整分组排序时，相应的调度数据和通知在同一事务内提交。新的选路请求按已提交的账号状态和组绑定选取候选。后台确认通知后，同一账号或分组的下次变更可再次发布。计划在 Docker 中验证停用、移组、重复编辑和服务重启后的实际选路。[账号选路](../src/accounts/dispatch.rs) · [分组写入](../src/groups/update.rs) · [通知处理](../src/accounts/scheduler_outbox.rs)

**1089 · 账号管理 / 新建与批量新建。** 原客户端每次单建或批建请求附带独立的操作键，适配开启严格幂等的站点。已获完整权限的调用方可用同一键重试自己提交的请求；同一管理员签发的两把完整权限 Key 分别创建和读取各自的结果。受限单建仍按原分组和字段权限返回 ID、状态。交互待 Docker 验证。[账号客户端](../frontend/src/api/admin/accounts.ts) · [创建入口](../src/accounts/create.rs)

**1088 · 账号管理 / 文件导入后的调度与隐私设置。** 成功导入的账号生成调度变更通知。勾选绑定默认分组时，普通导入选择该平台当前启用的默认分组并记录分组变更。首次通过普通文件新建 OpenAI 或 Antigravity OAuth 账号后，后台按该账号的代理和现有隐私状态尝试设置隐私，管理员可在原账号列表查看结果。来源迁移保留旧账号设置。页面和接口行为待 Docker 验证。[原导入弹窗](../frontend/src/components/admin/account/ImportDataModal.vue) · [Rust 导入](../src/accounts/import.rs)

**1087 · 账号管理 / 文件导入与保护开关。** 在原页面导入独立账号时，通用并发保护沿用新建账号的规则。已有正上限时继续使用该上限；普通 API Key 账号未指定上限时取 16。回退所用的快照由服务器为本次创建生成。固定额度窗口按导入时间初始化，配置非法会在导入结果中标出对应行。按来源恢复旧账号则保留导出时的保护开关、并发、优先级和窗口数据。[导入实现](../src/accounts/import.rs) · [原页面](../frontend/src/views/admin/AccountsView.vue) 在「从 CRS 同步」中新增的通用账号也使用新建保护设置；更新已有账号时保留本地保护开关和回退快照。[CRS 写入](../src/accounts/crs/write.rs)

**1086 · 用户管理 / 迁入用户余额调整。** 管理员在原页面给迁入用户调整余额前，服务核对该用户的赠金与冻结期初记录。重复提交切换前已成功的调账时，返回旧回执中的用户快照，受限管理 Key 只收到用户 ID。相同键更改参数返回 409，旧成功回执被截断时返回 503。页面操作待 Docker 验证。[管理调账入口](../src/user_directory/balance_write.rs) · [迁入回执处理](../src/user_directory/balance_write/legacy.rs)

**1085 · 推广返利 / 管理员充值。** 原推广设置页可保存管理员充值返利开关，管理接口也接收该页随表单提交的转入有效天数。新装站点在用户管理页追加充值余额时，推广总开关和管理员充值开关须同时开启才会按本金计提。邀请人可在原推广页面查看冻结额度。固定版把返利转为赠金时保留永久余额。[原设置页](../frontend/src/views/admin/SettingsView.vue) · [返利计算](../src/affiliates/rebate.rs)

**1084 · 管理设置 / 访问控制 / 新用户默认值。** 原表单读取和保存默认余额、订阅分组与有效天数，以及一个启用的用户等级规则。默认等级与等级管理页共用同一条记录。新建用户和注册使用生效的创建策略，已存在用户的余额、订阅及等级保留原值。[原页面](../frontend/src/views/admin/SettingsView.vue) · [设置实现](../src/settings/creation_policy.rs)

**1083 · 管理设置 / 访问控制 / 双因素认证。** 管理接口返回部署时校验过的固定密钥配置状态，原设置页据此显示启用开关及配置提示。站点首次开启或关闭后重新开启 TOTP 时，服务端也检查同一状态；缺少配置返回 400，同次提交的其他设置一起撤销。[原页面](../frontend/src/views/admin/SettingsView.vue) · [设置事务](../src/settings/repo.rs)

**1082 · 个人资料 / 双因素认证。** 绑定和停用验证器时，普通用户在启用邮箱验证的站点使用邮箱验证码，管理员使用密码。原弹窗通过既有接口查询验证方式与发送验证码。迁入站点的全局绑定开关和账号自身已绑定状态分别展示。管理员设置页的 TOTP 密钥已配置字段仍待接入。[用户弹窗](../frontend/src/components/user/profile/TotpSetupModal.vue) · [后端处理](../src/auth/mfa.rs)

**1081 · 系统设置 / 安全 / 会话 IP/UA 绑定。** 管理员可用原开关读取和保存绑定状态，默认关闭。旧客户端保存其他设置时保留原值。开启后，同一账号的多个浏览器会话独立处理：访问用户或管理员页面的会话若更换 IP 或浏览器标识，会收到 401 并需重新登录。自定义 Markdown 页面正文沿用用户 JWT 活跃记录。公开图片继续依原可见性设置展示。[原设置页面](../frontend/src/views/admin/SettingsView.vue) · [Rust 处理](../src/auth/session_network.rs)

**1080 · 用户管理 / 最近活跃时间。** 迁入用户访问需要登录的用户面板后，管理列表可按更新后的活跃时间显示和排序。模型广场对已登录用户使用同一规则。管理员浏览专用管理接口不会刷新自身活跃时间。个人资料中的最近登录时间仅随登录更新。[活跃记录](../src/auth/activity.rs) · [用户管理页面](../frontend/src/views/admin/UsersView.vue)

**1079 · Live 用量 / 账号计费倍率。** 管理员查看用量时，历史记录里的账号倍率取自通话结算。迁移预检将其与建会快照逐笔核对，当前表与归档表中的重复扣款指纹也单独核对，报告仅展示汇总数。Linux Docker 中的建会成功路径和控制通道仍待实现。[迁移预检](../src/bin/easyapi-users/live_cache.rs) · [原用量页](../frontend/src/views/admin/UsageView.vue)

**1078 · 账号管理 / 单个与批量新建。** 原页面继续使用原创建接口。完整权限管理 Key 可单个或批量新建；受限管理 Key 仅可单个新建，并须对全部目标分组有创建权限。传入空数组或 null 表示未分组，须具备未分组授权。倍率、调度、模型、网络与凭证各自校验。受限账号保存 OAuth 令牌和创建后隐私设置仍列在开发范围内。[原客户端](../frontend/src/api/admin/accounts.ts) · [账号创建](../src/accounts/create.rs)

**1077 · 账号管理 / 编辑账号与保护面板。** 普通编辑保存的 off、observe、enforce 可由原保护面板读回。只改备注会保留先前选择；显式提交 null 或提交不含该字段的完整 extra 后，面板读取账号的默认模式。提交无效模式会撤销同次修改的名称等字段。[账号编辑](../src/accounts/edit.rs) · [原面板](../frontend/src/components/account/AccountProtectionPanel.vue)

**1076 · Live / 历史用量归属。** 迁移前可用同一停写点的 PostgreSQL 和 Redis 副本核对用量记录中的计费分组、订阅与计费方式。用户所属入口分组与最终计费分组可以不同，报告以建会时保存的计费分组为依据。旧用量继续由原页面展示。[迁移对账](../src/bin/easyapi-users/live_cache.rs)

**1075 · 账号管理 / 多选账号操作。** 原页面的批量删除和清除错误支持完整权限管理 Key。限定分组的单账号删除、恢复权限仅用于对应单账号入口。批量删除对重复 ID 去重并按账号 ID 返回成功和失败项，同时选中父子账号时只执行一次级联。批量清除错误按输入项计数，重复 ID 分别计入结果。[原页面](../frontend/src/views/admin/AccountsView.vue) · [批量客户端](../frontend/src/api/admin/accounts.ts)

**1074 · 账号管理 / 测试弹窗选模型。** 原弹窗按账号读取模型列表。具有账号读取权限的管理 Key 可取得范围内账号的模型映射，直接模式沿用原目录。只有身份资料权限的 Key 请求模型列表时返回 403，目标账号超出读取范围时返回 404。[原弹窗](../frontend/src/components/admin/account/AccountTestModal.vue) · [模型接口](../src/accounts/models.rs)

**1073 · 账号管理 / 删除和清除错误。** 受限管理 Key 在授权范围内可清除普通账号的错误与限流，或删除整个账号及其各分组绑定。账号没有相应操作授权时返回 404；获得该操作授权后，若目标是影子账号或仍有 Spark 子账号，则返回 403。完整管理员删除父账号时一并归档关联的 Spark 子账号。[归档](../src/accounts/archive.rs) · [状态恢复](../src/accounts/recovery.rs)

**1072 · 账号管理 / 受限代理和身份资料编辑。** 有网络权限的 Key 可保留、指定或清除代理绑定，也可交由服务分配一个可用代理。受限接口中 `proxy_id: null` 保留绑定，明确直连或传空字符串会清除绑定。账号邮箱、组织与用户标识、套餐和凭证到期信息分别按凭证字段权限处理。套餐变更同步更新列表使用的套餐筛选值。[代理选择](../src/accounts/proxy_selection.rs) · [单账号编辑](../src/accounts/edit.rs)

**1071 · 账号管理 / 受限模型映射和编辑。** 管理员可为 Key 分别授权模型、状态、调度和分组编辑。模型映射与并发同时提交时，两项都需要对该账号的权限。受限批量请求返回成功、失败 ID 及逐项原因。单账号更新的响应只含 ID 和状态。替换分组时保留超出调用方管理范围的既有分组。[字段权限](../src/accounts/edit/scoped.rs) · [原客户端](../frontend/src/api/admin/accounts.ts)

**1070 · 账号管理 / 调度开关和批量编辑权限。** 管理员会话与完整权限 Key 可批量更新并发和分组。限定账号状态权限的 Key 可切换当前授权账号的调度开关。移出最后一个授权分组后，再次切换时服务重新检查账号范围。[原页面客户端](../frontend/src/api/admin/accounts.ts) · [调度接口](../src/accounts/schedulable.rs)

**1069 · 账号管理 / 添加、批量添加与复制。** 普通账号创建后，保护面板可读取通用并发上限。复制已关闭保护的 API Key 账号时，副本按新账号规则初始化保护。查看旧版模式一预览时可识别无效标记、v2 还原快照缺失和 v3 配置异常。[创建处理](../src/accounts/create.rs) · [只读预览](../src/accounts/protection/preview.rs)

**1068 · 分组管理 / 编辑及 Live 开关。** 固定版分组编辑弹窗的平台控件是禁用的；管理员 API 支持切换平台。离开 OpenAI 后，同次更新会关闭 Live、清理专用模型清单，并按最终平台校验回退配置。再次通过 API 切回 OpenAI 时可显式开启 Live，页面重新读取保存后的设置。[原页面](../frontend/src/views/admin/GroupsView.vue) · [分组编辑处理](../src/groups/update.rs)

**1067 · 账号管理 / 编辑账号。** 管理员打开编辑窗口后，即使保护设置在另一窗口发生变化，也可以保存新的并发或备注。服务在写入事务内保留最新的保护开关和还原快照。对已启用保护的旧账号，正并发值按管理员输入保存，零或负值采用该策略的默认上限；批量编辑沿用其独立规则。[账号编辑](../src/accounts/edit.rs) · [保护设置](../src/accounts/protection.rs)

**1066 · 账号管理 / 打开保护面板。** 原面板加载策略目录后可读取所选账号的当前并发、完整性配置、传输设置和账号修订时间。预览会说明影子账号、随机代理及不适用账号类型的限制。选择原生基线时可查看需确认的策略差异；专用策略的应用尚不可用。原面板没有握手观测数据时继续显示未验证。[原页面](../frontend/src/components/account/AccountProtectionPanel.vue) · [预览](../src/accounts/protection/preview.rs)

**1065 · 账号管理 / 保护面板。** 原列表和详情按已保存的配置显示开关、范围、模式和策略版本。原面板读取策略目录，在通用账号上可开关保护，批量启用按输入顺序返回成功 ID 和逐项失败原因，重复 ID 只处理一次。关闭或回退需显式确认，恢复历史配置时保留管理员之后修改的并发上限。OpenAI 账号完整性设置提供关闭、观察与严格三档。完整面板刷新的预览请求及应用指定策略仍待接入。[页面面板](../frontend/src/components/account/AccountProtectionPanel.vue) · [后端操作](../src/accounts/protection/repo.rs)

**1063 · 账号管理 / Spark 影子账号迁移。** 固定版导出会跳过影子账号。迁移工具可按已导出的父账号，从同一旧库快照恢复活跃子账号的名称、备注、模型设置、代理、分组和调度状态。管理员可先单独导入父账号，之后再补导子账号。原页面的 JSON 导入仍按原格式处理。[导入实现](../src/accounts/import/linked_shadow.rs)

**1062 · Live / 使用记录与迁移交接。** 原使用记录继续展示已导入的 Live 用量。切换前可在候选报告中核对旧服务是否留下仍受控制的会话，并检查已有用量的用户、个人 Key、上游账号和会话归属。旧控制通道的重连与新建会话仍待实现。[报告入口](../src/bin/easyapi-users/rehearsal.rs)

**1061 · 账号管理 / 已绑定账号重跑。** 迁移工具对旧 ZIP 再次预检或提交时，同时检查回执中的来源库、来源账号、目标账号与导入行。若恢复后的回执指向不同记录，工具返回错误并提示先对账。[迁移工具](../scripts/import-account-backup.py)

**1060 · 账号管理 / 从文件导入。** 当前选择的多份文件共用一次合并时间。遇到严格模式要求幂等键时，原窗口重新提交；连接中断后再次点击导入会使用相同的键和请求内容。重新选择文件会开始新操作。默认模式继续使用原请求。原窗口外观与结果字段沿用旧版。[导入窗口](../frontend/src/components/admin/account/ImportDataModal.vue) · [请求处理](../src/accounts/mod.rs)

**1059 · 用户登录、注册与通知邮箱 / 恢复后的验证。** 恢复服务后，备份时正在进行的第三方登录须重新发起；使用注册或通知邮箱验证码的用户须重新取码。已绑定身份和通知邮箱继续来自备份。[状态清理](../src/backup.rs)

**1058 · 安装 / 旧服务连接检查。** 原两步 SQLite 安装页继续用于初始化管理员。兼容旧安装客户端时，可选构建提供 `POST /setup/test-db` 和 `POST /setup/test-redis`，仅限未安装时请求部署配置的目标。已安装或已跳过向导时返回 403。旧库缺失时检查失败。[后端入口](../src/setup/diagnostics.rs)

**1056–1057 · 管理看板、管理员用量 / 图表刷新。** 首页和管理员用量页的组合快照支持带 ETag 的条件读取，内容相同时返回 304。趋势、模型、分组和用户趋势可复用与快照相同条件的图表数据。切换角色范围、模型来源、日期粒度或排行指标时按生效条件读取。用户消费排行榜缓存 5 分钟。权限、条件响应及流式图表待 Docker 联验。[快照 API](../frontend/src/api/admin/dashboard.ts) · [用户图表](../src/usage_history/admin/users.rs)

**1055 · 管理用量 / 选择用户。** 在原用户筛选框输入个人 API Key 的片段，按邮箱顺序返回所属用户，多把 Key 命中同一人时显示一次。归档用户可带删除标记返回；管理员用量页只列管理员。已删除 Key 的旧凭据无法用于反查。待 Docker 从两个入口核对结果、权限和 30 人上限。[用户选择器](../src/usage_history/admin/repo.rs) · [原页面 API](../frontend/src/api/admin/usage.ts)

**1053–1054 · 管理用量 / 统计卡片与筛选。** 原用量页自动读取可复用最近 30 秒内同一条件的汇总；手动刷新显示当前数值。用户选择器支持按备注查找归档用户，管理员用量页只列出管理员。搜索支持 Unicode 大小写和字面标点，返回原有展示字段。用户选择器按个人 Key 片段反查的兼容性仍待补齐。[原页面](../frontend/src/views/admin/UsageView.vue) · [选择器](../src/usage_history/admin/repo.rs)

**1051–1052 · 平台用户 / 离线迁移。** 运维人员可在暂存前查询新增、相同和冲突用户数，再决定是否执行整批暂存。沿用原用户页面及管理员确认方式。首次导入和恢复重跑待 Docker 核对。[迁移工具用法](../README.md)

**1049–1050 · 安装 / 首次管理员、确认与登录。** 未安装时，服务先提供原有两步 SQLite 安装页。此时直接访问业务注册接口返回 404。提交安装后，浏览器沿用同一端口进入登录页。再次请求安装，即使请求正文有误也应返回 403。部署时显式设置 `SKIP_SETUP` 为 `true`、`1` 或 `yes` 可关闭向导；此开关不产生管理员或安装记录。待 Docker 核对首次登录和不同启动模式。[安装服务](../src/setup.rs) · [原页面](../frontend/src/views/setup/SetupWizardView.vue)

**1047–1048 · 账号管理 / 导入后重试。** 新候选库可以识别旧服务已处理且未过期的显式幂等键。相同操作者按原请求重试时可取回数量和错误类别，文件或导入选项变化时报冲突。可重试的失败在等待期结束后沿用原账号导入流程。旧文件中的账号仍通过账号备份导入；原回执仅记录那次操作的结果。界面验收待 Docker。[账号导入入口](../src/accounts/mod.rs) · [请求与回执匹配](../src/accounts/import/legacy.rs)

**1045–1046 · 账号管理、代理管理 / 数据导入导出。** 账号与代理备份的读写支持完整权限的管理 Key。受限 Key 无权操作备份。站点启用二次验证时，原文导出要求已通过验证的管理员会话。账号导入在重试命中回执时返回原结果，预检可检查迁移绑定。原页面继续使用原入口。上述权限、重试和审计行为待 Docker 验收。[备份授权](../src/proxies/export.rs) · [导入回执](../src/accounts/import.rs)

**1043–1044 · 账号管理 / 数据导入，用户 / 个人 Key。** 迁移工具可用管理员会话预检旧账号 ZIP，返回每个账号在当前候选库中可新建、已绑定或冲突的判断。原页面继续通过原账号数据接口提交。新候选库拒绝把普通账号备份绑定到不同平台、类型或旧影子账号。个人 Key 的离线预检补查所属用户和单独存储的主分组，原个人 Key 页仍按旧归属展示。界面、权限与回滚行为待 Docker 验证。[目标预检工具](../scripts/import-account-backup.py) · [原账号接口](../src/accounts/mod.rs)

**1041–1042 · 管理员 / 系统设置 / 网关转发。** 原页面可保存或清空 Codex 版本，切换自动同步，读取生效值、来源和连接协议。关闭同步后可继续使用已保存的版本。版本现用于模型清单的出站协商，诊断中的 User-Agent 对应 OAuth 模型清单。页面操作与鉴权待 Docker 验证。[设置读取及校验](../src/settings/codex_versions.rs) · [模型清单请求](../src/accounts/codex_catalog/request.rs)

**1039–1040 · 分组管理 / Live 权限与个人 Key 建会。** OpenAI 分组的 Live 开关现在控制 `POST /v1/live` 和 `POST /backend-api/codex/realtime/calls`。原管理员开关、旧 Key 的组归属和模型转发规则参与准入；关闭时返回 403，非 OpenAI 分组返回 404。设备证明不可用的部署在通过准入后返回 503。成功返回 SDP、控制通道和新会话时长用量仍待实现。迁入的 OpenAI 分组按 ID 核对开关、状态、删除标志及分钟价。[网关](../src/personal_keys/gateway/live.rs) · [分组对账](../src/bin/easyapi-users/archive/live.rs)

**1037–1038 · 账号管理 / 超量积分，个人 API Key / Messages。** 原账号页的超量开关同时控制 Gemini 原生调用和 Antigravity OAuth Messages。后者在已知模型冷却时重查积分资格，免费请求明确被拒时最多追加一次付费请求。搜索按实际 Flash 目标核对冷却。管理员规则、账号撤销、用户 Key 权限与订阅参与派发前复核，钱包及用量继续使用原回执。原页面操作及扣费待 Docker 验收。[积分处理](../src/personal_keys/gateway/messages/antigravity/credits.rs) · [调度](../src/personal_keys/gateway/count/antigravity.rs)

**1035–1036 · 个人 API Key / 对话图片与使用记录。** Antigravity OAuth Messages 返回内嵌图片时，同步响应在正文中呈现图片，流式客户端收到对应文本增量。用户与管理员可在原用量记录读取图片输出 token 及费用，用户排行汇总纳入新回执的图片 token。展示和实际扣费待本地 Docker 联验。[响应转换](../src/personal_keys/gateway/messages/antigravity/streaming.rs) · [用量详情](../src/usage_history/record.rs)

**1033–1034 · 个人 Key / 内置搜索与会话续接。** 已配置项目的 Antigravity OAuth 账号可通过原 Messages 地址声明搜索工具，也可同时声明客户端函数。搜索词与来源沿用原响应格式。多轮消息可使用客户端指定的会话标识、文本系统消息及缓存提示。已丢失思考签名的旧记录可按文本继续对话。原账号与用量页面用于核对搜索限流、返回模型和扣费。待 Docker 验证。[搜索与会话转换](../src/personal_keys/gateway/messages/antigravity/request.rs)

**1031–1032 · 个人 Key / 流式对话、工具和账号用量。** 已配置项目的 Antigravity OAuth 账号可通过原 Messages 入口逐段返回正文、思考、签名、工具参数及上游附带的来源。余额、用量明细及账号记录沿用原界面。Docker 验收时核对一次调用经历续签、空响应重试和客户端断线后的实际发送次数、用量记录与余额流水。内置搜索调用和图片输出仍待开发。[响应转换](../src/personal_keys/gateway/messages/antigravity.rs) · [流式输出](../src/personal_keys/gateway/messages/antigravity/streaming.rs)

**1029–1030 · 个人 Key / 工具对话、图片提问和用量。** 已绑定 Antigravity OAuth 账号的个人 Key 可通过原同步 Messages 地址声明函数、收到工具调用，再按 ID 提交工具结果。支持直接发送 base64 图片，以及随工具结果发送图片、PDF。循环中保留上游返回的思考或工具签名。用量页沿用原账号及模型字段。项目已配置且有刷新凭据时，临期令牌可在首次发送前续签。流式客户端、远程附件和内置搜索仍待接入。验收将检查原界面上的账号用量、余额流水以及重复请求处理。[Messages 输入](../src/personal_keys/gateway/messages/antigravity/request.rs) · [账号调度](../src/accounts/dispatch/gemini.rs)

**1028 · 个人 API Key / Messages 与用量。** 对已绑定的 Antigravity OAuth 账号，个人 Key 可发起一次同步文本对话。请求可包含多轮历史、系统提示词和采样参数，返回原请求的模型名。平台额度、账号用量和回执复用 Messages 结算。要求设置隐私的分组只选取已保存 `privacy_set` 标记的账号。流式请求、工具往返、附件及临期令牌刷新仍待接入或验证。[转换](../src/personal_keys/gateway/messages/antigravity.rs) · [计费入口](../src/personal_keys/gateway/messages.rs)

**1026–1027 · 分组管理 / Live 开关与复制，使用记录 / Live。** 全权限管理 Key 可以查询原分组弹窗的 Live 环境能力，创建、复制、排序和删除分组。受限 Key 仍按原分组读取或模型编辑权限访问。复制沿用来源开关，副本初始停用。同一 Key 重试取得同一副本，不同 Key 可分别复制。用户及管理员的 Live 历史沿用原筛选项，源记录和候选库按 ID 排序核对。新建实时会话与控制通道待接入。[环境查询](../src/groups/live_capability.rs) · [复制](../src/groups/duplicate.rs) · [用量对账](../src/bin/easyapi-users/archive/live.rs)

**1025 · 账号管理 / 从 CRS 同步 / 确认。** 原弹窗勾选要新增的账号，已存在的来源 ID 即便未勾选也参与更新。显式传空列表时只更新已有账号，旧客户端省略列表时可新增全部。勾选同步代理时按端点复用或创建，取消勾选时保留原绑定。回执按四类账号的原顺序列出新增、更新、跳过及失败原因。已挂载，待 Docker 实测。[原弹窗](../frontend/src/components/account/SyncFromCrsModal.vue) · [Rust 入口](../src/accounts/crs/sync.rs)

**1024 · 账号管理 / 从 CRS 同步 / 预览。** “预览”按原弹窗契约返回两份清单，每行含来源 ID、种类、名称、平台及账号类型。沿用四类来源的排列顺序和空名称回退规则。软删除账号及 Spark 影子不占用来源 ID。预览后确认同步的写入步骤待实施。[原弹窗](../frontend/src/components/account/SyncFromCrsModal.vue) · [服务端分类](../src/accounts/crs.rs)

**1023 · 个人 Key 调用与账号管理。** 已导入的 Antigravity 自定义上游账号可通过专用或通用 Messages 入口处理已支持计费的 Claude 请求；非流式和流式回执均关联实际选中的账号。429 按模型记录恢复时间。OAuth 账号的 Messages 转换另行实现。[账号选择](../src/accounts/dispatch/gemini.rs) · [模型冷却](../src/accounts/dispatch/gemini/quota_limits.rs)

**1021–1022 · 账号管理、用户管理与个人 Key。** Grok 授权表单读取 `password_auth_enabled` 决定是否显示邮箱密码选项，默认关闭。已配置完整权限的自定义管理 Key 可修复用户身份，仅有用户读取权限的 Key 不能写入。个人 Key 从通用 Anthropic 计数地址访问 Antigravity 目标时，在账号可用情况下收到固定版的“不支持该平台”响应；专用及通用地址均保留。密码授权提交及 Antigravity Messages 仍待开发。[原表单](../frontend/src/components/account/OAuthAuthorizationFlow.vue) · [账号 API 客户端](../frontend/src/api/admin/grok.ts) · [通用计数](../src/personal_keys/gateway/count.rs)

**1020 · 管理员用户管理 / 手工绑定登录身份。** 原管理 API 客户端可为指定用户修复邮箱、OIDC、微信或钉钉身份，并可附带渠道、签发者和元数据。重复绑定保留原创建时间；请求明确给出元数据时整份替换。同一用户占用的微信旧别名可复用，其他用户占用主体或渠道时分别返回对应的 409。个人资料与登录继续通过各自的身份索引读取。原前端客户端和测试已有此方法，本轮没有增加菜单或控件。[客户端](../frontend/src/api/admin/users.ts) · [处理入口](../src/auth/admin_binding.rs)

**1019 · 图片工作台 / 重试失败或取消的任务。** 存储被关闭后，任务详情仍可通过原 Key 查询。重试时可复用已保留的正文，正文缺失时可由同一 Key 提交替换内容。接受后可凭原 ID 和回执中的轮询地址查看状态；若执行前图片权限已收回，任务详情显示失败。同一用户的另一把 Key 无权查看或重试该任务。[处理入口](../src/personal_keys/gateway/images/tasks.rs)

**1017–1018 · 个人 API Key 与用量明细。** TypeSafe 分组和可路由到 TypeSafe 的复合分组可提交原生评分问题。成功结算的同步调用在个人及管理端用量数据中使用 `/v1/systemone`。专用 Antigravity Anthropic 计数请求在选中账号后得到固定版的协议错误；Gemini SDK 的计数走原有独立路径。两个入口都沿用现有页面。[原生响应](../src/personal_keys/gateway/responses_ws/http/systemone.rs) · [用量视图](../migrations/0381_typesafe_systemone.sql)

**1016 · 个人 Key 调用与管理员 TypeSafe 连接测试。** 使用 Messages、Token 计数、Chat Completions 或 Responses 访问 TypeSafe 目标时，客户端收到 404 和原生路径提示。管理员账号连接测试的成功响应若包含 JSON 转义的凭据，将返回脱敏错误。原生路径的付费调用仍待接入。[调用入口](../src/personal_keys/gateway/count/routing.rs) · [连接测试](../src/accounts/connection_test/typesafe.rs)

**1014–1015 · 账号管理导入与客户端连接。** 普通账号文件仍按行返回结果。通过旧库迁移工具绑定账号时，若代理引用无法还原、复用配置冲突或历史绑定含警告，客户端显示源账号标识和冲突原因。已安装服务接收 Claude Code 批量遥测请求并忽略正文，该兼容操作没有页面控件。[迁移工具](../scripts/import-account-backup.py) · [通用路由](../src/lib.rs)

**1012–1013 · 账号管理的积分状态与 SDK 调用。** Antigravity OAuth 从账号扩展读取已有的积分开关。原账号状态控件可根据模型恢复时间和 `AICredits` 记录显示普通额度受限、积分可用或积分耗尽。供应商明确拒绝积分余额后标记五小时；超时、服务器错误和结构化容量不足各走相应处理。单账号分组中的生成请求可在一次计费预留内等待并恢复。[账号编辑](../src/accounts/overages.rs) · [额度处理](../src/accounts/dispatch/gemini/credits.rs)

**1010–1011 · 账号管理 / 模型限流与 Gemini SDK。** 原账号状态控件可从同一条账号记录读取模型与配额池的恢复时间。文本 Gemini、图片模型及 Pro Argon 的写入范围按照固定版区分；原生调度读取精确模型与固定版通用 Gemini 冷却键。上游报告共享容量不足时，网关等待重试，账号页保持相应的原有额度状态。模型 404 保留原 SDK 错误语义。Docker 中需核对状态控件、实际调用次数和钱包回执。[状态更新](../src/accounts/temp_rules.rs) · [网关选路](../src/accounts/dispatch/gemini.rs)

**1008–1009 · 个人 API Key、账号管理与 Gemini SDK。** 使用 Antigravity OAuth 账号时，SDK 的同步和流式生成读取账号的项目、令牌、模型映射与思考档位。同步模式收集多帧文本和图片，流式模式按帧返回；两者按映射后的模型处理图像计费。工具参数和结构化输出在服务端转换，项目身份及供应商诊断详情在公开拒绝响应中脱敏。原页面与真实供应商行为待验收。[账号派发](../src/accounts/dispatch/gemini/antigravity.rs) · [Schema 转换](../src/accounts/dispatch/gemini/schema.rs) · [错误返回](../src/accounts/dispatch/gemini/public_error.rs)

**1007 · 个人 API Key / Gemini SDK 流式生成与用量页。** SDK 可逐帧读取 AI Studio、Vertex 和项目型 OAuth 生成的内容。个人与管理员用量明细将本次调用显示为流式，并读取首帧耗时、输入、缓存、输出和图片计数。使用现有页面与筛选；待 Docker 验证正常结束、慢客户端、断流与恢复。Antigravity OAuth 生成仍在范围内。[派发](../src/personal_keys/gateway/gemini_models/call.rs) · [用量](../src/personal_keys/gateway/gemini_models/billing.rs)

**1005–1006 · 个人 API Key、Gemini SDK 和用量明细。** 同步生成复用现有个人 Key 和账号选路。原用量页可从回执读取输入、思考与输出的合计、缓存、图片张数、图片输出 token、尺寸档位及计费模式。图片张数独立于模型别名，只有没有实际图片证据时才回退到已知模型名。项目型 OAuth 将供应商 SSE 聚合为一次同步响应。原页面操作待 Docker 验证，原生流式生成和 Antigravity OAuth 生成继续开发。[历史字段](../src/usage_history/record.rs) · [SDK 入口](../src/personal_keys/gateway/gemini_models/call.rs)

**1004 · 个人 Key / 多轮 Gemini SDK 计数。** 会话追加消息时，计数可以沿用之前成功处理相同历史的可用账号。匹配限定于同一用户、Key、分组、客户端上下文及映射模型；到期或历史分叉后仍按调度规则选号。同步及流式内容生成仍待接入。[会话索引](../src/personal_keys/gateway/gemini_models/digest.rs)

**1003 · 个人 Key / Gemini CLI 会话计数。** CLI 连续使用同一会话标识时优先选择已绑定且可用的上游账号。账号故障切换后，原有会话的输入按缓存读取归类，供用量页读回。普通 SDK 已可通过相同的元数据会话标识、缓存文本或请求上下文命中既有账号绑定。多轮对话内容追加后的绑定匹配和同步、流式生成仍在实施。[调度](../src/personal_keys/gateway/gemini_models/schedule.rs) · [会话绑定](../src/personal_keys/gateway/gemini_models/session.rs)

**1002 · 个人 Key / Gemini SDK 计数及用量记录。** 普通与 Antigravity 专用入口均可接收计数请求；后端将账号、模型、缓存、思考及图像用量写入同一套历史数据。供应商仅返回总计数或服务使用文本估算时，计量不会把这个总数当作输入消耗。页面布局沿用旧版。同步与流式生成仍待接入，原页面读回及扣费待 Docker 验证。[计数入口](../src/personal_keys/gateway/gemini_models/call.rs) · [历史投影](../src/usage_history/record.rs)

**1001 · 个人 Key / Gemini SDK 计数与账号管理。** 后端按 Key 可用分组及账号模型映射选取账号，区分普通 Gemini 与强制 Antigravity 入口。账号管理中配置的凭据类型和代理决定计数请求的目的地。原 Vertex 手动及定时连接检查与计数共用项目、区域及认证构造。公开调用还需接入账务和使用记录，当前不能从 SDK 验证计数。[账号选择](../src/accounts/dispatch/gemini.rs) · [Vertex 请求](../src/accounts/gemini_request.rs)

**1000 · 风控与提示词审计 / Gemini 输入。** 分类器和关键词规则读取末条用户消息，分类器可识别内嵌图片与文件 URL。提示词审计读取两种拼写的系统指令、对话、批量子请求与媒体提示，并沿用后台设置的全文或最近一轮策略。搜索与向量入口在常用文本字段缺失时也能提取嵌套的媒体提示。原生 Gemini POST 仍待接入调度和结算，页面操作留待 Docker 验收。[分类输入](../src/settings/risk_control/input.rs) · [审计输入](../src/settings/prompt_audit/transcript.rs)

**0999 · 账号管理 / Gemini 连接检查与定时检查。** 原页面的模型、文本及图片提示输入继续使用。项目型 OAuth 发往 Code Assist 时携带固定版本的 CLI 请求头，AI Studio 仍按账号凭据发送。Vertex 账号复用同一上游动作选择逻辑。网关的原生 POST 调用待接入，这一阶段只覆盖上游请求构造。[连接检查](../src/accounts/connection_test/gemini.rs) · [上游请求](../src/accounts/gemini_request.rs)

**0998 · 个人 API Key → 普通 Gemini SDK 模型发现。** Gemini 与复合分组可用现有 Key 列出可见模型和读取详情。普通目录优先显示管理员配置的展示清单，沿用账号声明与分组转发。需要查询供应商时保留返回的分页令牌和可见模型元数据。详情在声明模式下拒绝未覆盖的名称，分组转发和复合分组规则可改变查询目标。[客户端配置](../frontend/src/utils/ccswitchImport.ts) · [目录实现](../src/personal_keys/gateway/gemini_models/studio.rs)

**0997 · 个人 API Key → 配置 Gemini 客户端。** 使用 Antigravity 专用地址时，客户端可通过 Gemini v1beta 列出可见模型，并按名称读取支持的方法。列表含展示名，单条详情保留协议名称与方法。已转发的源模型在列表隐藏，按源名查详情时返回目标模型。专用入口的目录查询不会产生模型调用或扣费。[客户端配置](../frontend/src/utils/ccswitchImport.ts) · [目录处理](../src/personal_keys/gateway/gemini_models.rs)

**0995–0996 · 账号管理 → 创建或重新授权 Anthropic 账号。** 选择 OAuth 或 Setup Token 后，原弹窗可生成对应范围的授权链接；管理员在供应商页面授权，再把返回的授权码粘贴回弹窗。兑换结果可交给既有创建或更新凭据入口。浏览器授权会话由发起管理员使用，带 state 的授权码在兑换前核对 state。服务重启后须重新生成链接。页面实际操作留待 Docker 验收。[发起授权](../frontend/src/composables/useAccountOAuth.ts) · [新建账号](../frontend/src/components/account/CreateAccountModal.vue) · [重新授权](../frontend/src/components/admin/account/ReAuthAccountModal.vue)

**0994 · 系统设置 → Claude Code 客户端版本。** 原页面可查看、启用和关闭稳定版自动同步，手动固定版本优先。同步成功后重新读取设置可看到新版本；关闭后继续保留上次结果。缺少开关时默认关闭。启用后重启，若已有有效同步值且其更新时间距今不足一小时，服务等待下一个小时周期。[原设置页](../frontend/src/views/admin/SettingsView.vue) · [设置读写](../src/settings/claude_versions.rs) · [后台同步](../src/settings/claude_versions/sync.rs)

**0992–0993 · 账号管理 → OpenAI 邀请。** 原组件打开邀请窗口时主动刷新资格，显示可用次数、标题和规则。管理员确认收件人同意后可向一个邮箱发送邀请。影子账号允许查询，发送须从母账号操作。受限管理 Key 分别校验查询和发送权限。页面交互与断连后的结果待 Docker 验收。[页面](../frontend/src/components/account/OpenAIReferralCell.vue) · [后端](../src/accounts/openai_quota/referrals/mod.rs)

**0989–0991 · 账号管理 → Claude 重置额度。** 原账号列表仅在 Anthropic OAuth 行显示查询按钮。查询返回可用次数、各项资格、冷却与周重置时间。可用时原页面弹出确认框，网络失败后沿用本次确认键。服务端重新查询资格并选择上游指定的下一项，返回兑换结果。客户端看不到组织 ID、额度凭据 ID 或账号令牌。原系统设置页的 Claude Code 手动版本与已同步版本可读，手动覆盖值可写。后台自动同步版本仍待接入。[原额度单元格](../frontend/src/components/account/ClaudeResetCreditsCell.vue) · [查询](../src/accounts/claude_reset/mod.rs) · [兑换](../src/accounts/claude_reset/redeem.rs)

**0987–0988 · 个人资料 → MCP 授权 → 客户端使用。** 客户端持访问令牌发现授权可用的工具。个人工具覆盖资料、额度、分组、渠道、Key、用量和订阅，管理员工具还覆盖用户、余额、分组、账号、订阅及运维总览。只读授权隐藏写工具，直接按名调用也会被拒绝。创建个人 Key 的成功回执允许返回本次生成的密钥；查询和列表移除凭据字段。授权页面沿用原 Vue 实现。37 个工具的实际操作仍待 Docker 核验。[工具清单与输入契约](../src/auth/mcp/transport/catalog.json) · [分发与脱敏](../src/auth/mcp/transport/dispatch.rs)

**0984–0986 · MCP 客户端与授权页。** 客户端注册时声明回调地址和授权类型。原授权页显示客户端名称、回调和资源地址，用户可拒绝或授予自己的权限，管理员可选择管理员权限和读写范围。管理员写授权要求当前会话已完成 TOTP 再验证。批准后的授权出现在个人 MCP 授权列表，可从原页面撤销。客户端换码、刷新及注销凭证已接入；实际管理工具调用留待 MCP 传输层接入。[原授权页](../frontend/src/views/auth/MCPOAuthAuthorizeView.vue) · [同意与拒绝](../src/auth/mcp/consent.rs) · [令牌交换](../src/auth/mcp/token.rs)

**0979–0983 · 第三方登录与个人资料。** 钉钉回调接入授权码交换、UnionID 与企业成员查询、补邮箱、密码绑定和注册选择。企业模式下可配置首次用户名及部门、姓名、企业邮箱属性同步。个人资料的微信卡显示主要身份、头像、脱敏提示和解绑条件，绑定入口按网页与公众号渠道设置显示。主邮箱表单可发码、首次设置密码或凭原密码更换邮箱；成功后须重新登录。页面实际操作待 Docker 验收。[钉钉回调页](../frontend/src/views/auth/DingTalkCallbackView.vue) · [绑定卡](../src/auth/connect_profile.rs) · [邮箱绑定](../src/auth/email_binding.rs)

**0978 · 个人资料 → 钉钉绑定卡。** 原绑定卡从用户资料读取绑定数、主要账号的显示名称、脱敏身份提示、验证时间和解绑权限。已绑定的账号在登录开关关闭后仍可查看。用户仅有这一种登录方式时，服务端拒绝解绑。旧候选库尚未迁入身份详情时可继续显示已有的绑定数。网页实际操作留到 Docker 验收。[原绑定卡](../frontend/src/components/user/profile/ProfileIdentityBindingsSection.vue) · [资料接口](../src/auth/connect_profile.rs)

**0976–0977 · 管理设置、登录和个人资料 → 钉钉。** 原系统设置页可保存钉钉应用、回调地址、企业限制和三个同步字段的键与显示名；密钥留空沿用原值。公开设置提供登录按钮开关。原登录按钮和个人资料绑定入口可发起授权。企业身份验证、回调后的账号选择、绑定摘要及实际资料同步待接入。[原登录按钮](../frontend/src/components/auth/DingTalkOAuthSection.vue) · [Rust 设置](../src/settings/dingtalk.rs) · [授权发起](../src/auth/connect_start.rs)

**0973–0975 · 登录和个人资料 → OIDC 回调。** 原回调页可继续已绑定账号登录、TOTP、当前账号绑定与资料采纳、新邮箱注册或同邮箱账号的密码绑定。首次授权时，若上游已验证邮箱、本地无同邮箱用户且注册策略允许，可直接注册。强制补邮箱或要求邀请码时进入原选择流程。[回调页](../frontend/src/views/auth/OidcCallbackView.vue) · [Rust 回调](../src/auth/oidc/callback.rs)

**0971–0972 · 个人资料 → 登录方式。** OIDC 绑定卡读取当前用户的绑定数、主要身份、脱敏主体提示及验证时间。提供方显式关闭时收起未绑定用户的发起入口。解绑沿用原 OIDC、微信、钉钉共用入口，删除该提供方的绑定后撤销当前用户的全部登录会话。OIDC 回调登录、微信与钉钉绑定卡的完整资料仍待接入。[绑定卡数据](../src/auth/connect_profile.rs) · [解绑](../src/auth/unbind.rs)

**0969–0970 · 系统设置 → 第三方登录 → 通用 OIDC。** 原设置页可保存提供方名称、客户端凭据、端点、回调、权限范围、签名与用户资料映射等 22 项设置。客户端密钥只回显配置状态。登录页和个人资料绑定入口可发起授权，支持 PKCE 和 nonce。回调后的令牌校验、账号归属和注册仍待接入。[设置页面](../frontend/src/views/admin/SettingsView.vue) · [OIDC 设置](../src/settings/oidc.rs) · [发起授权](../src/auth/connect_start.rs)

**0968 · 微信回调页提交邀请码。** 原页面可将邀请码、推荐码和资料采纳选项提交给微信专用入口。固定版本的新身份回调进入账号选择，提交邀请码后仍可继续注册或绑定。若已有服务端待办处于旧版直接注册阶段，服务端按当前邮箱要求决定进入选择页或完成注册。[页面](../frontend/src/views/auth/WechatCallbackView.vue) · [邀请码处理](../src/auth/wechat_oauth/pending/complete.rs)

**0965–0967 · 第三方登录 → 用邮箱注册或绑定已有账号。** 微信回调页选择新账号后可发验证码、提交注册表单，并选择是否采纳昵称和头像。填入已有邮箱时返回账号选择；绑定必须验证该账号的密码，启用 TOTP 时还须完成二次认证。通用入口也能处理 GitHub、Google 的待处理注册会话。微信旧邀请码入口仍待接入。[原页面](../frontend/src/views/auth/WechatCallbackView.vue) · [注册](../src/auth/pending_signup.rs) · [绑定](../src/auth/pending_bind.rs)

**0964 · 微信登录与绑定 → 回跳原页面。** 对于已绑定的微信身份，前端可从回调页继续登录或验证二次认证；个人资料发起的绑定支持确认昵称和头像。新身份进入原账号选择页面，后续表单提交仍待接入。实际页面操作留待 Docker 验收。[原回调页](../frontend/src/views/auth/WechatCallbackView.vue) · [服务端处理](../src/auth/wechat_oauth/pending.rs)

**0963 · 微信登录 → 已迁入用户的身份。** 候选库现在保留原微信身份 ID 到平台用户的关系，以及渠道、应用和 OpenID 到该身份的关系。微信平台回跳后按这些记录找到原用户仍待接入。[迁移实现](../src/auth/wechat_oauth/legacy.rs)

**0962 · 登录与个人资料 → 发起微信授权。** 桌面进入扫码页，微信内进入公众号授权页，显式渠道参数优先。个人资料沿用原绑定入口，从已登录用户的短期 Cookie 建立本次绑定证明。微信回跳、成功登录或完成绑定仍待实现和 Docker 验收。[授权入口](../src/auth/wechat_oauth.rs)

**0960–0961 · 系统更新 → 升级、回退与重启。** 发布构建出现新版时可点击升级；也可从原下拉列表选择最近三个较旧稳定版本之一回退。成功安装后页面显示重启按钮。空版本回退 API 使用上次安装留下的本地程序备份。系统操作占用时返回 409 和等待时间，重复提交已完成的同键请求可重取确认。页面操作、权限、服务重启后的版本仍待 Docker 验收。[页面](../frontend/src/views/admin/SystemUpdatesView.vue) · [发布与回退](../src/settings/system_updates/install.rs)

**0959 · 系统更新 → 升级、回退操作历史。** 数据迁移已能区分旧页面的三种成功结果：已是最新版、升级后需要重启、回退后需要重启。指定版本回退保留原版本字符串。原页面发起新的升级或回退仍待接入。[旧回执格式处理](../src/settings/system_updates/install_receipt.rs)

**0958 · 系统更新 → 重启服务。** 原页面在升级或回退安装成功后显示重启按钮。Rust 已接入该按钮调用的重启接口，同一管理员使用相同幂等键可重取操作编号。操作锁占用时返回等待时间。更新及回退安装仍待接入，按钮到服务重新就绪的流程待 Docker 验收。[原页面](../frontend/src/views/admin/SystemUpdatesView.vue) · [重启接口](../src/settings/system_updates/restart.rs)

**0957 · 系统更新 → 检查更新与回退版本。** 原页面可查询当前运行的 EasyApi 版本、最新发布说明及回退下拉选项。普通检查复用 20 分钟内的结果，强制检查重新读取发布记录。最新版本查询失败带警告返回；回退列表读取失败走页面的错误分支。更新、安装指定回退版本和重启按钮对应的写操作仍待开发。[原页面](../frontend/src/views/admin/SystemUpdatesView.vue) · [管理客户端](../frontend/src/api/admin/system.ts)

**0954–0956 · 账号管理 → 模型指纹 → 原生协议。** 管理员从现有弹窗选择 OpenAI Codex 账号或 Anthropic 平台的 Vertex 服务账号、模型及个人 Key。采样按账号模型映射调用，记录首段文本耗时、供应商用量和返回模型。更换任务或取消后，已收到的用量仍进入结算。Codex 主账号可接收套餐与限流状态更新，影子账号的测试归属保留在所选账号。OpenAI setup-token 可使用已有模型映射；Anthropic OAuth、setup-token 指纹传输仍待接入。弹窗状态、权限和扣款金额待 Docker 验收。[任务执行](../src/accounts/fingerprint/jobs/sampler.rs) · [流读取](../src/accounts/fingerprint/jobs/wire/stream.rs)

**0951–0953 · 账号管理 → 模型指纹 → Bedrock。** 管理员选择账号配置中的上游模型和个人 Key 后，通过原弹窗查看采样状态与有效样本数。签名使用账号区域、认证方式及会话凭据。管理员用量明细保留所选模型和实际区域模型；原生测试的上游 HTTP 路径字段留空。已实现的计量范围为当前可识别并定价的 Claude 模型。页面、计费和签名流程待 Docker 验收。[请求构造](../src/accounts/connection_test/bedrock.rs) · [用量明细](../src/usage_history/admin/repo.rs)

**0948–0950 · 账号管理 → 模型指纹 → 开始、取消和历史。** 管理员选择个人 Key 和模型后，原弹窗可通过已有接口读取队列状态、尝试数、有效样本数和评分。已接入 OpenAI、Anthropic 的 API Key 与 upstream 账号独立采样。取消或替换的任务通过任务 ID 和状态阻止旧结果回写。同一任务的用量明细按采样轮次关联，缓冲 JSON 回执保留空的首 Token 耗时。原生账号采样、历史会话模式及页面操作仍待分别实现或验收。[任务](../src/accounts/fingerprint/jobs/sampler.rs) · [用量明细](../src/usage_history/record.rs)

**0945–0947 · 渠道、账号与 Messages 网关。** 管理员可以在已绑定分组的渠道上启用 Anthropic 网页搜索模拟，单个 Anthropic API Key 账号可强制启用、停用或沿用渠道设置。客户端在 Messages 中只声明搜索工具时使用最后一条用户消息的查询文本，可接收结果链接、摘要与流式事件。管理设置页继续显示各供应商用量。上述流程待本地 Docker 验证。[渠道配置](../src/model_channels/config.rs) · [工具识别与响应](../src/personal_keys/gateway/messages/web_search.rs)

**0942–0944 · 系统设置 / 网页搜索模拟。** 原 Vue 表单可按顺序维护 Brave 和 Tavily 的密钥、额度、代理、订阅及到期时间。空密钥按供应商保留已保存的值，重复供应商和启用时缺密钥分别返回对应的错误。测试按钮发出搜索请求并返回标题、链接和摘要；重置按钮清除所选供应商的额度计数。用户 Messages 请求中按账号和渠道执行搜索仍待接入。设置页四项操作待 Docker 验收。[原页面](../frontend/src/views/admin/SettingsView.vue) · [设置实现](../src/settings/web_search.rs)

**0939–0941 · 管理员用量、运营看板、分组用量和清理。** 管理员可在原页面用同一筛选条件查询切换前后的用量；用户排行和模型下钻先合计同一用户的新旧记录。按账号查看利润或周额度时，已绑定的原账号与本地账号使用各自的明细。按日期、模型、账号清理时，两份明细共用批次和游标。清理后的页面结果、限权管理 Key 的字段范围和汇总刷新均待 Docker 核验。[原用量页面](../frontend/src/views/admin/UsageView.vue) · [用户排行](../src/usage_history/admin/users.rs) · [额度窗口](../src/usage_history/admin/quotas.rs)

**0936–0938 · 个人用量、Key 日用量和管理员钱包历史。** 迁入用户查询原用量页时，列表导出、详情、统计卡、模型、分组及趋势可读取同一用户的历史记录和切换后产生的回执。管理员的用户余额历史和点数变动可以按时间查看新增消费，清理可见用量后仍保留扣款记录。账号今日、历史窗口和管理员 Key 趋势也按两种来源累计。已实现的网关入口可对满足来源及权限条件的旧 Key 执行计数或结算，页面和协议行为待 Docker 验证。[原用量页](../frontend/src/views/user/UsageView.vue) · [统计与趋势](../src/usage_history/charts.rs) · [余额历史](../src/user_directory/balance_history.rs)

**0933–0935 · 钱包、订阅及个人 Key 用量。** 已接入的网关结算入口在扣款时登记防重记录。语音和视频按供应商请求或任务识别扣款，普通计费请求沿用服务端生成的请求号。超过账务保留天数后仍能识别同一笔扣款。迁入实例使用旧个人 Key 发起新请求、同时查看历史和新增用量的完整流程仍待接通。余额、订阅额度以及报表中的实际显示待 Docker 核验。[结算入口](../src/personal_keys/gateway/settlement.rs) · [页面基线](../frontend/src/views/user/UsageView.vue)

**0931–0932 · 管理员用量清理弹窗、用量列表与看板。** 完整迁入后，管理员用同一幂等键重试旧站已成功的创建请求，服务返回最初的任务快照；当前执行状态仍从清理任务列表读取。处理中的同一请求可返回重试等待时间。用量列表按配置清理超过保留期的明细，看板上仍在汇总保留期内的小时、日统计可继续读取。这些行为待 Docker 验收。[任务创建](../src/usage_history/admin/cleanup/create.rs) · [到期清理](../src/usage_history/admin/aggregation/retention.rs)

**0928–0930 · 管理员用量记录 → 清理弹窗。** 已接入“创建清理任务”。支持起止日期、用户、Key、账号、分组、模型、请求类型或流式标志、计费类型。显式请求类型优先于流式标志。执行过程中可刷新列表查看已清理行数或取消；任务成功后启用聚合的实例按时段重算看板。分组消费页读取已汇总的历史与水位之后的明细。原前端入口和显示待 Docker 验收。[原客户端](../frontend/src/api/admin/usage.ts) · [创建](../src/usage_history/admin/cleanup/create.rs)

**0926–0927 · 管理员用量记录 → 清理弹窗。** 历史列表支持分页，展示原时间范围、请求类型、筛选、创建人、任务状态和已清理行数。取消待处理或运行中的任务时记录操作者，重复操作保留首次取消时间。关闭清理开关后仍可浏览历史。新建和执行仍在开发；列表和取消待 Docker 验收。[原弹窗](../frontend/src/components/admin/usage/UsageCleanupDialog.vue) · [任务存取](../src/usage_history/admin/cleanup/repo.rs)

**0923–0925 · 管理看板的累计、今日与更新状态。** 原页面快照和统计 API 从同一组小时／日汇总读取费用、请求数、Token 数与活跃人数。普通用户范围可显示上次聚合时间与过期状态；RPM 和 TPM 从最近流水计算。历史回填沿用固定版的管理 API，操作需要完整管理权限。定时聚合与开关、时间边界及原看板显示待 Docker 验收。[原看板客户端](../frontend/src/api/admin/dashboard.ts) · [回填](../src/usage_history/admin/aggregation.rs)

**0920–0922 · 管理看板与账号计费探测。** 原管理端客户端可按日期、角色、粒度与排名数量查询 Key 趋势，也可按一组 ID 查询用量。已删除 Key 的历史消耗保留在经营报表。账号管理的倍率探测客户端可从重构后的网关读取分组、用户等级、活动折扣和最终倍率；旧版路径附带后继地址。页面交互与端到端探测待 Docker 核对。[看板客户端](../frontend/src/api/admin/dashboard.ts) · [账号探测客户端](../src/accounts/billing_probe.rs) · [网关响应](../src/personal_keys/gateway/key_billing.rs)

**0917–0919 · 返利的三个原页面流程。** 管理员在订单返利页按订单、用户、支付方式、状态与时间筛选，查看实际收款人及净返利。设置页可选择用户、编辑专属邀请码和返利比例、批量修改比例及重置。用户在邀请返利页点击划转后查看钱包余额，管理员可从划转记录回看该笔余额和额度快照。页面操作和权限待 Docker 验证。[订单明细](../frontend/src/views/admin/affiliates/AdminAffiliateRebatesView.vue) · [设置页](../frontend/src/views/admin/SettingsView.vue) · [用户返利页](../frontend/src/views/user/AffiliateView.vue)

**0916 · 邀请记录。** 管理员可以在原表格筛选、排序和翻页，查看这一邀请关系的累计返利，再点击用户查看概览。邀请记录使用应计毛额，用户概览中的可用额度另计冲正、预留与冻结到期时间。[原页面](../frontend/src/views/admin/affiliates/AdminAffiliateInvitesView.vue) · [查询](../src/affiliates/records/invites.rs)

**0915 · 管理员返利划转明细。** 从原页面按用户、日期区间和金额查看划转记录，再点击用户查看返利比例、邀请人数、已返利人数及额度。旧流水缺少快照时仅返回已记录的字段。原页面的邀请和订单返利两个列表仍待接入。[原表格与弹窗](../frontend/src/views/admin/affiliates/AdminAffiliateRecordsTable.vue) · [Rust 查询](../src/affiliates/records.rs)

**0914 · 管理端数据管理代理。** 原前端 API 客户端的健康查询显示已弃用；访问来源配置、S3 配置或备份任务时显示原服务的停用原因。原版未给这些方法单设 Vue 路由。管理员备份页继续通过独立的 `/admin/backups` 工作。[旧客户端](../frontend/src/api/admin/dataManagement.ts) · [Rust 接口](../src/settings/data_management.rs)

**0911–0913 · 备份管理 / 恢复按钮。** 原备份页提交当前管理员密码后可看到恢复中状态。下载和校验期间，可继续查看记录；重复恢复或删除正在恢复的记录返回冲突。分卷损坏时记录显示失败原因。SQLite 切换成功后旧面板会话失效，重新登录后可在备份页查看完成记录。旧 PostgreSQL 类型返回引导至旧库恢复和数据迁入的错误。以上交互待 Docker 验收。[原页面](../frontend/src/views/admin/BackupView.vue) · [恢复入口](../src/settings/object_storage/records/restore.rs)

**0909–0910 · 备份管理 / 服务重启后的进度。** 原列表和详情可显示迁入及本地任务中断后的失败原因。缺少恢复开始时间的旧记录保留完整宽限期，已归档的备份对象继续受到保护。清理上传残留不会删除失败记录，管理员可从原页面重试删除。管理页下载的 SQLite gzip 可交给离线恢复命令，页面上的恢复按钮仍待接入。[状态处理](../src/settings/object_storage/records/recovery.rs) · [离线恢复](../README.md#本机备份与恢复)

**0906–0908 · 备份管理 / 立即备份与计划。** 原页可提交立即备份、轮询进度与失败结果，保存启用状态、Cron、保留天数、保留份数、指定归档日期及月末规则。手动备份默认保留 14 天，传 0 时记录无过期时间。定时备份完成后执行保留策略，永久月度归档受保护。实际页面操作、分卷下载和后台执行留待 Docker 核对。[原页面](../frontend/src/views/admin/BackupView.vue) · [接口](../src/settings/object_storage/records.rs)

**0905 · 备份管理 / 删除确认。** 原页面删除月度归档时传入 `delete_archived=true`；直接请求或取消确认保留归档。服务拒绝删除正在备份或恢复的记录。对象清理失败后，管理员可在同一条记录上重试。沿用原页面和操作提示，待 Docker 验证。[原页面](../frontend/src/views/admin/BackupView.vue) · [删除入口](../src/settings/object_storage/records/delete.rs)

**0903–0904 · 备份管理 / 原页面初始化与下载。** 原备份页可读取当前定时计划、最近备份、分卷与月度归档信息，下载按钮使用独立的二次验证入口。普通用户和缺少完整权限的管理 Key 无权获取记录。S3 凭据继续使用已有备份存储配置。设置读回、分卷实际下载和迁移恢复均待 Docker 核验。定时计划编辑与执行、创建、删除和整库恢复仍在范围内。[原页面](../frontend/src/views/admin/BackupView.vue) · [Rust 入口](../src/settings/object_storage/records.rs)

**0902 · 用户和管理员用量记录 / 历史指纹请求。** 迁入时单列核对请求类型为 test 且请求号以 `fingerprint:` 开头的旧记录。付费用量保留列表可见性；零实付记录沿用七天列表过滤规则。原用量页的分类、金额和时间边界待 Docker 核对。[用量过滤](../src/usage_history/repo.rs) · [迁入校验](../src/bin/easyapi-users/archive.rs)

**0901 · 账号管理 / 排队后的指纹任务。** 原面板轮询最近结果与历史时可读取排队过期、账号暂停调度、额度耗尽、Key 失效等终态。已取消任务不会由扫描器重新入队。不同账号或旧任务的终态不能覆盖当前任务。实际采样和费用仍待开发。[原页面 API](../frontend/src/api/admin/modelFingerprint.ts) · [队列](../src/accounts/fingerprint/jobs/queue.rs)

**0899–0900 · 账号管理 / 模型指纹和账号导出。** 后端可根据三份有效回复计算模型及模型族概率。面板读回迁入结果时沿用原模型排序、概率与版本。后台清理到期快照后，账号导出保留同一账号的其他字段。新任务从原面板开始到生成结果及计费的完整流程仍在接入。[原面板](../frontend/src/components/admin/account/ModelFingerprintModal.vue) · [评分与结果格式](../src/modeltrace/mod.rs) · [导出数据的保留期](../src/accounts/fingerprint/retention.rs)

**0897–0898 · 账号管理 / 模型指纹任务。** 原弹窗的开始操作返回任务 ID、模型与初始状态；忙碌账号返回排队原因，额度耗尽或停调可显示跳过。最近一次结果和历史读取同一笔提交。取消当前任务后可重开弹窗查看终态，旧弹窗取消已被替换的任务返回冲突。已启用的到期计划可写入排队或准备失败记录。后台实际采样、费用与最终识别结果仍待接入，页面行为待 Docker 验证。[原面板](../frontend/src/components/admin/account/ModelFingerprintModal.vue) · [状态写入](../src/accounts/fingerprint/jobs/state.rs)

**0894–0896 · 账号管理 / 模型指纹选模与定时计划。** 管理员在原弹窗选定个人 Key 后可查询文本模型及推理档位。打开计划可读取启用状态、时间窗口、时区、每日次数和下次时间；保存时校验所选模型和 Key，原 Key 失效后仍可停用。已绑定来源的旧账号可读回旧计划。按时启动采样、执行历史及费用的联动仍待接入，原页面操作待 Docker 验收。[原弹窗](../frontend/src/components/admin/account/ModelFingerprintModal.vue) · [选模](../src/accounts/models/fingerprint.rs) · [保存计划](../src/accounts/fingerprint/schedule/edit.rs)

**0892–0893 · 账号管理 / 模型指纹的 Key 选择与迁入历史。** 在原弹窗按名称或 Key 的片段搜索，候选项只显示当前管理员可用于该账号的 Key 名称和 ID。旧库中的模型指纹历史可按原账号来源绑定，仍在七天展示期内的记录可通过原历史页查询。[原面板](../frontend/src/components/admin/account/ModelFingerprintModal.vue) · [Key 筛选](../src/personal_keys/fingerprint.rs)

**0891 · 账号管理 / 模型指纹查询。** 管理员在原账号面板查看最近一次模型指纹与分页历史。保留期内已过期的排队或运行记录显示中断。发起新采样、取消、计费和定时执行仍待接入。[原面板](../frontend/src/components/admin/account/ModelFingerprintModal.vue) · [查询接口](../src/accounts/fingerprint.rs)

**0890 · 账号管理 / 迁入账号的定时测试。** 管理员完成旧账号的来源绑定后，可在原面板通过原计划 ID 查看历史。启停、自动恢复、保留条数、模型、Cron 和上次／下次运行时间随源数据迁入；已停用的计划和未绑定账号的计划不会入队。已有同名账号或普通账号包不会触发绑定。待 Docker 核对原面板或同一组 API 返回的回复、错误与微秒时间。[账号导入入口](../src/accounts/import.rs) · [历史查询](../src/accounts/scheduled_tests/repo.rs)

**0887–0889 · 账号管理 / 定时测试。** 原面板可新增或编辑模型、五字段 Cron、启用状态、结果保留条数和成功后恢复开关，查看上次及下次运行时间。后台到期时使用同一账号连接测试流程，历史列表返回成功或失败、回复、错误、耗时及起止时间；移除计划同时清除该计划的历史。保留原面板及交互，定时执行和页面操作待 Docker 验收。[原面板](../frontend/src/components/admin/account/ScheduledTestsPanel.vue) · [面板接口](../src/accounts/scheduled_tests.rs)

**0885–0886 · 用户兑换页 / 管理员固定码代兑 API。** 原用户页提交余额、并发或订阅码后，可通过个人资料、兑换历史、订阅页及管理端点数流水核对权益。订阅排队已满、余额不足、券过期及失败次数超限分别返回对应错误。管理端固定码代兑供原 API 客户端使用，已归属同一用户的券可重复查询结果，其他用户提交同一已用码会收到冲突。未新增页面。Docker 尚待逐项操作。[原用户页](../frontend/src/views/user/RedeemView.vue) · [权益更新](../src/user_directory/redeem/rights.rs)

**0882–0884 · 兑换码管理 / 用户兑换历史。** 原管理员页可按类型、状态、码值或使用者邮箱查找，查看详情及已发放余额总额，导出 CSV，生成余额码、并发码和订阅码，单个过期或删除，批量修改备注、状态、分组和到期时间或删除。列表按当前时间呈现已过期状态，CSV 保留存储状态。历史接口返回本人最近 25 条。原用户页从中展示余额、并发与订阅三种记录。管理员调账及并发调整说明可随本人历史返回，普通券的运营备注仅对管理员可见。用户提交兑换和管理员指定用户代兑仍待开发，页面行为待 Docker 验收。[管理员页](../frontend/src/views/admin/RedeemView.vue) · [用户页](../frontend/src/views/user/RedeemView.vue) · [用户和管理员响应](../src/user_directory/redeem/response.rs)

**0880–0881 · 系统设置 / 支付。** 可修改付款金额范围、每日额度、订单超时、待付款上限、支付方式及渠道来源、充值和退款手续费、赠送档位、产品名称、帮助文案、取消限流及支付宝二维码设置。重新读回时采用当前配置，同一配置供已落地的支付接口和管理员写入端使用。修改普通渠道和设置支付总开关时，区分未提交、清空和禁用。原视图保存、重开及用户结账均待 Docker 核验。[原界面](../frontend/src/views/admin/SettingsView.vue) · [表单及数据映射](../src/user_directory/balance_write/payment_edit/fields.rs)

**0878–0879 · 支付管理 / 支付看板与订单管理。** 原看板可切换 7、30、90 天，读取今日与区间的充值金额、笔数、均价、趋势、支付渠道分布及各币种用户排行。待支付笔数跨时间范围。按订单实际网关退款额扣减收入，已归档充值仍参与统计。管理 Key 可以单独授权看板及订单读取、取消、履约重试或退款结果查询。原页面操作待 Docker 验收。[原看板](../frontend/src/views/admin/orders/AdminPaymentDashboardView.vue) · [Rust 看板](../src/user_directory/payment_orders/dashboard.rs)

**0876–0877 · Grok 实时语音、用量明细与钱包。** 个人 Key 通过根路径或 `/v1` 路径连接，可指定模型；缺省向供应商请求 `grok-voice-latest`。客户端可用文本或二进制帧发送 JSON，返回的事件以文本帧交付。计费识别含音频数据的事件，忽略仅含转写文字的事件。用户与管理员沿用原用量页面核对会话模型、入站路径和消费，钱包通过 `grok_realtime:` 请求号关联。无需新增 Vue 页面。[网关实现](../src/personal_keys/gateway/responses_ws/http/voices/realtime.rs)

**0874–0875 · Grok 语音、用量明细与余额流水。** TTS 接收文字，执行原有内容审核并返回供应商音频。STT 透传录音和媒体类型，优先采用转写响应中的时长。普通用户和管理员的用量查询保留首次计费的入站路径；钱包消费可按同一请求号关联。已为两个前缀、重复扣费和供应商拒绝编写契约用例，待 Docker 验收。[计量实现](../src/personal_keys/gateway/grok_voice_billing/measure.rs) · [用量视图](../migrations/0328_grok_voice_receipts.sql)

**0873 · Grok 分组语音价格与历史用量。** 管理员通过原分组编辑页设置实时语音、TTS 和 STT 单价后，同一组的文本和独立搜索仍按各自价格选路。旧用量迁入时，以原入站端点区分这三种语音业务，分别核对笔数、基础金额和实付金额。旧账号数据包继续沿用账号管理入口。[分组选路](../src/personal_keys/gateway/responses_ws.rs) · [历史用量对账](../src/bin/easyapi-users/archive.rs)

**0872 · Grok 网关自定义音色。** 原版通过 API 提供音色管理。使用 Grok 组的个人 Key，可读取和创建音色、按 ID 查看或修改资料、删除音色及下载录音。根路径与 `/v1` 前缀均已接入。该功能没有独立 Vue 菜单。权限和上游返回待 Docker 验收。[网关入口](../src/personal_keys/gateway/responses_ws/http/voices.rs)

**0870–0871 · Grok 分组、搜索与用量明细。** 个人 Key 可使用网页搜索或 X 搜索。查询文本支持原有两种字段，返回数默认 5、最多 20。X 搜索可指定账号范围、日期和媒体理解开关。管理员在分组中设置每千次搜索价格；历史明细和钱包流水使用同一搜索标识。页面行为待 Docker 核对。[搜索调用](../src/personal_keys/gateway/responses_ws/http/grok/standalone.rs) · [回执与流水](../migrations/0326_grok_standalone_search.sql)

**0868–0869 · 独立搜索、账号管理与用量明细。** OpenAI 组的 Key 可以从三种 Codex 搜索地址调用。账号能力缺省、明确启用 alpha_search 或启用 chat_completions 时可被选中；仅启用 embeddings 的账号排除。原分组编辑页中的搜索价格决定每次成功调用的费用，原用量详情读出 per_request 及实际端点。系统按账号和凭据版本保存搜索响应中的额度窗口，影子账号保留独立窗口。上述行为待 Docker 验收。[账号选择](../src/accounts/openai_ws.rs) · [搜索回执](../src/personal_keys/gateway/messages.rs)

**0866–0867 · 分组管理、运维系统日志与面板入口。** 管理员在分组表单配置独立搜索单价后，同组仍可进行普通文本和向量调用。系统日志沿用现有等级、采样、索引与筛选，记录实际调度组及平台的利润控制安装次数、成本超线、无效倍率和刷新失败次数。首次观察时采样，同组同平台的下一条累计值最早在五分钟后的下一次观察时产生。访问裸网关路径时，面板服务保留 API 响应；相邻页面路径仍可加载 Vue。菜单和表单沿用原版。独立搜索转发仍待实现。[分组配置](../src/groups/mod.rs) · [日志输出](../src/settings/ops/system_logs/sink.rs) · [面板服务](../src/web.rs)

**0864–0865 · 分组管理、原生 Messages 与 Responses WS。** Claude Code 专属组配置回退组后，非 CLI 调用沿用源组计费，调度账号受回退组利润设置约束。独立计数继续按原渠道规则选号。WS 在新连接发送首个模型请求前能改选成本合格的账号，已建立的响应链继续绑定原连接。管理员可在原用量页面核对实际账号与计费组。页面行为待 Docker 验证。[回退组](../src/personal_keys/gateway/count/fallback.rs) · [用量回执](../src/personal_keys/gateway/messages.rs)

**0863 · 分组管理中的利润控制。** 对 OpenAI 和 Grok 直连分组，管理员设置的最低利润率与安全缓冲参与文本调度。账号成本超线时由调度器选择其余合格账号。独立图片生成、编辑和免费 Token 计数仍按各自的能力、权限及限额处理。WS 每轮分别计算准入上限；面板、账单与实际调用结果待 Docker 核对。[调度与定价](../src/personal_keys/gateway/profit.rs)

**0861–0862 · 账号管理、向量调用与用量明细。** 已接入的向量入口支持使用原账号凭据中的能力设置筛选 OpenAI API Key 账号。仅启用 Chat 的账号不承接向量请求，向量专用账号可承接该请求。历史明细以 /v1/embeddings 记录入口和上游端点，并可展示图片输入 Token。原管理页面、使用记录、供应商返回错误和重复提交留待 Docker 验收。[能力解析](../src/accounts/dto.rs) · [用量视图](../migrations/0324_embeddings_receipts.sql)

**0859–0860 · Chat 调用、用量和运维错误详情。** 原生 Chat 输出后遇到中断时，调用方可收到带类型和错误码的 SSE；转 Responses 的调用仍按 Responses 事件反馈失败。自动换号和输出后的中断记录所选账号、代理及经过筛选的上游请求号。Docker 需核对调用方收到的字节、用量明细与运维详情是否对应。[输出与换号](../src/personal_keys/gateway/responses_ws/http/dispatch.rs) · [错误历史](../src/personal_keys/gateway/error_events/history.rs)

**0857–0858 · OpenAI 账号管理、模型清单和网关请求。** 管理员连接测试、Codex 模型列表、上游计费探测与已接入的文本、图片调用可共享同一 HTTP 代理的协商失败记录。触发临时降级时服务日志记录该事件。原页面继续使用现有接口和控件。协议协商、降级和到期恢复待 Docker 验收。[账号测试](../src/accounts/connection_test.rs) · [模型清单](../src/accounts/codex_catalog/request.rs) · [图片网关](../src/personal_keys/gateway/images/upstream.rs)

**0855–0856 · 切换前的异步图片任务。** 图片工作台沿用原任务 ID 查询状态。旧记录仅对原用户及原 Key 可见。已完成任务保留结果链接。执行结果尚不确定的任务可查询和取消，后续显式重试沿用原入口。后台仅接管来源队列中尚未开始且请求正文已恢复的任务。页面与计费待 Docker 验收。[状态与重试](../src/personal_keys/gateway/images/tasks/record.rs) · [后台消费](../src/personal_keys/gateway/images/tasks/worker.rs)

**0853–0854 · 迁移前创建的 Grok 视频。** 使用原用户的同一把 Key 和分组，可通过已迁入且尚有效的绑定查询原任务。原账号的迁移备份须已导入到同一来源；查询仍检查本地账号及分组状态。旧缓存中没有创建参数时，只有供应商给出可计量时长的完成结果才参与结算。Docker 仍需验证从旧客户端轮询到下载的完整流程。[归属与期限](../src/personal_keys/gateway/images/video/legacy.rs)

**0851–0852 · Grok 视频状态、下载和用量记录。** 创建视频后，原客户端可使用同一把 Key 轮询，或通过返回的本地地址分段下载。生成开关关闭后仍可查询已创建任务，账号移出组或任务过期后不能读取。用量页从结算回执读取视频计费模式和稳定请求 ID。页面及并发扣费待 Docker 验证。[查询和下载](../src/personal_keys/gateway/images/video/lookup.rs) · [用量明细](../src/usage_history/record.rs)

**0849–0850 · Grok 视频生成、编辑与延长。** 客户端可以通过两种路径前缀发起创建。Rust 后端读取原请求的模型、分辨率、时长和参考图；创建成功时透传供应商回执。视频任务绑定原用户、Key、分组和上游账号。原视频的轮询、下载和完成用量尚待接入，管理员已有的按模型、分辨率定价参与创建预估。[请求解析](../src/image_request/video.rs) · [创建记录](../src/personal_keys/gateway/images/video.rs)

**0847–0848 · 图片工作台异步生成与编辑。** 原工作台可提交任务，按返回地址查询，取消执行、删除历史或重试失败与已取消的任务。生成和编辑共用状态接口，切换至同一用户的另一把 Key 时查询返回 404。关闭对象存储后已接单的记录仍可读取。工作台刷新、签名链接访问和每次显式重试的账单将在 Docker 中验证。[前端客户端](../frontend/src/api/imageWorkbench.ts) · [任务接口](../src/personal_keys/gateway/images/tasks.rs)

**0845–0846 · 图片工作台 / Grok 同步生成、编辑和账号管理。** 原工作台的同步入口接受 JSON 生成和上传参考图编辑；编辑也支持 URL、混合文件和遮罩，最多三张源图。分组开关、管理员媒体资格设置、OAuth 周月账单观测参与选择。返回成功图片后按实际数量、尺寸归集用量，未返回图片的上游响应进入换号流程。异步提交、取消、重试和整页体验待后续接入与 Docker 验收。[原工作台](../frontend/src/api/imageWorkbench.ts) · [资格判定](../src/accounts/grok_media.rs) · [同步入口](../src/personal_keys/gateway/images.rs)

**0843–0844 · 图片生成、编辑与账号管理。** OAuth 驱动模型因套餐被拒绝时保留原图片账号状态。专用图片请求在首个下游事件前可按传输错误重新调度；预览发出后的失败沿用原流。原生 Responses 选择账号时按请求及映射模型识别图片冷却。界面、账号切换与用量流水待 Docker 核验。[失败调度](../src/personal_keys/gateway/images/dispatch.rs) · [账号冷却用例](../src/accounts/openai_ws/shadow_tests.rs)

**0841–0842 · 图片生成、编辑、用量与账号冷却。** OAuth 账号可通过 Responses 图片工具生成或编辑，用户仍调用原入口。预览和完成事件按生成、编辑分别命名。用量明细可显示实际供应商路径；管理员的工具不可用冷却设置作用于专用图片请求。原账号页、用量页和钱包待 Docker 核对。[图片入口](../src/personal_keys/gateway/images.rs) · [账号状态](../src/accounts/openai_health.rs)

**0839–0840 · OAuth 原生图片生成、编辑与用量。** 同一组原有图片入口可选择允许直调的 OAuth 模型。编辑预览与完成事件携带请求模型，在 URL 模式同时返回数据 URL 和编码图片。用量记录保存客户端入口、实际供应商路径、张数和费用。原页面的展示和余额核对安排在 Docker 同轮进行。[账号选择](../src/accounts/openai_ws.rs) · [事件转换](../src/personal_keys/gateway/images/stream/direct.rs)

**0837–0838 · 图片调用与用量明细。** 原分组可为图片端点指定 Token 价或强制按张收费。原用量页面可读取本次调用的计费模式、实际张数及分项费用。图片流按各事件观测的缓存和图片 Token 更新用量。页面行为待 Docker 核验。[图片报价](../src/personal_keys/gateway/images/price.rs) · [用量字段](../src/usage_history/record.rs)

**0835–0836 · 个人 Key 图片生成、编辑与用量明细。** 原图片接口可接收 API Key 账号的流式预览与完成事件。预览不计张数，同一图片重复出现只计一次。已结算的用量明细沿用现有页面的流式标记、首包耗时、数量和尺寸。图片工作台的异步任务仍待接入。[图片流处理](../src/personal_keys/gateway/images/stream.rs) · [用量投影](../src/usage_history/record.rs)

**0833–0834 · 图片生成、编辑与运维错误详情。** 同步 API Key 图片请求遇到确定拒绝时，可按账号健康与池配置重试。参数拒绝可回显供应商的状态、类型、代码、参数及脱敏消息。运维错误详情关联所选账号、代理、生成或编辑路径和已捕获的上游请求 ID；切换成功时保留恢复记录。原页面的展示、过滤及账号状态变化待 Docker 核验。[图片入口](../src/personal_keys/gateway/images.rs) · [运维错误记录](../src/personal_keys/gateway/error_events.rs)

**0831–0832 · 提示词审计历史与风控命中集合。** 历史事件沿用原页面列表、筛选与详情。列表保留脱敏预览，详情按事件 ID 解密正文；同任务的多条事件可以分别删除。队列保留旧任务状态及重试次数，运行时按旧租约与正文到期时间恢复。源站风控哈希参与原预检和删除流程。原界面待 Docker 核验。[事件读写](../src/settings/prompt_audit/events.rs) · [队列](../src/settings/prompt_audit/queue.rs)

**0829–0830 · 风控管理与提示词审计。** 迁移后的原管理页应回显旧站的总开关、引擎、适用分组、审计节点顺序与令牌配置状态。风控日志列表可按原时间和结果筛选历史记录，读取时关联用户当前状态。待 Docker 核对迁移前后页面与后台行为。[配置导入](../src/settings/security_import.rs) · [历史数据导入](../src/bin/easyapi-users/ops_alert_history/moderation.rs)

**0827–0828 · 管理员提示词审计 / 异步审核和运行概览。** 保存异步策略后，已接入的网关提交完整会话。管理员可在事件列表检查后台发现，也可在运行概览查看工作线程、队列、丢弃数、节点探测、判定数、故障切换及延迟分位值。固定 Vue 使用的 `redis_status` 字段在 Rust 服务中反映 SQLite 临时正文表的可读性。正式验收要核对开关切换、节点失败、重启恢复和面板读数。[运行概览](../frontend/src/features/prompt-audit/components/RuntimeOverview.vue) · [运行状态](../src/settings/prompt_audit/status.rs)

**0825–0826 · 管理员提示词审计 / 审计事件。** 原页面的列表、分页、关键词、风险与身份筛选、详情和三种删除方式已有 Rust 实现。列表仅取脱敏摘要，详情独立授权并解密正文。按筛选删除需指定开始及结束时间并使用预览结果确认。每批最多处理 200 个匹配项，预览后的新记录排除在范围外。同步审核可产生事件，异步处理与页面运行指标仍待接入。[页面](../frontend/src/features/prompt-audit/PromptAuditView.vue) · [事件入口](../src/settings/prompt_audit/event_http.rs) · [筛选删除](../src/settings/prompt_audit/delete_filter.rs)

**0822–0824 · 管理员提示词审计 / 策略与节点池。** 原页面独立载入配置、分组、状态及事件。策略与节点表单已接入，支持最近一轮、通过事件留存开关、节点优先级、按组启用、风险分类、工作线程及队列容量。并发保存校验配置版本。节点探测显示模型列表或实际模型调用的结果；令牌只显示配置状态，原令牌密文损坏时仍可修改其他节点或重新录入令牌。同步模式的模型调用已接入现有网关。异步队列、事件留存、状态面板和事件管理的效果仍在实施，整页待 Docker 验证。[原页面](../frontend/src/features/prompt-audit/PromptAuditView.vue) · [管理入口](../src/settings/prompt_audit.rs) · [节点探测](../src/settings/prompt_audit/probe.rs)

**0819–0821 · 风控管理 / 调用日志与个人 Key 文本网关。** 原风控页的模型、分组、关键词及分类引擎设置现覆盖 Chat、Responses、Messages，以及 Responses WebSocket 首轮与续接轮次。Chat 检查最后一条消息；Messages 跳过末尾系统事件；Responses 检查最后一项输入。计数接口沿用独立流程。风险日志使用请求关联 ID 和公开模型名，复合组可记录解析到的供应商。页面、阻断、扣款及重启后的联动待 Docker 验证。[输入提取](../src/settings/risk_control/input.rs) · [网关日志关联](../src/personal_keys/gateway/ingress.rs)

**0816–0818 · 管理员风控页、同步生图与参考图编辑。** 原页加载配置、状态与日志所需的风控接口已齐。管理员可查看审核 Key 的成功、失败和冻结期限，使用保存的 Key 或表单中的 Key 测试文本或图片，按哈希删除或清空风险集合。运行面板可读到手动探测之后的 Key 健康，以及网关预拦截调用和后台观察队列各自的计数。命中日志显示排队时间、分类器信息、违规计数、停用与邮件状态。独立提示词审计和其他网关入口仍待接入，整页效果待 Docker 验收。[原页面](../frontend/src/views/admin/RiskControlView.vue) · [Rust 接口](../src/settings/risk_control.rs) · [邮件发送](../src/settings/risk_control/notice.rs)

**0814–0815 · 系统设置、风控管理与同步生图。** 原系统设置中风控总开关已接入保存与公开设置读取。审核配置支持独立引擎档案、凭据遮罩、分组、模型和关键词。同步图片请求命中关键词时返回配置的状态码和消息；日志接口支持筛选，解封后保留此前记录。原风控页还依赖运行状态接口才能应用配置；外部引擎、邮件、观察与哈希处理继续跟踪。[原页面](../frontend/src/views/admin/RiskControlView.vue) · [Rust 接口](../src/settings/risk_control.rs)

**0812–0813 · 账号管理 / 图片 URL 转 Base64，图片工作台 / 并发限制。** 在原 OpenAI API Key 编辑页打开开关后，同步生图或编辑的响应可同时包含原 URL 和 b64_json。调用方明确请求 URL 时保留 URL 格式，下载失败的条目仍可按 URL 使用。部署启用独立并发后，生成、编辑及 Responses HTTP 的显式生图请求共用执行名额，普通文本请求和被动工具声明继续使用原并发策略。重构后的页面与实际请求效果待 Docker 验证。[账号字段](../src/accounts/openai_ws.rs) · [图片入口](../src/personal_keys/gateway/images.rs) · [配置](../src/gemini_config/image_concurrency.rs)

**0810–0811 · 图片工作台与用量记录。** 已接入个人 Key 同步生成和上传参考图编辑的 API Key 转发路径。工作台请求 4K、上游实际交付一张 2K 时，服务按接单时的 2K 价格结算，用量记录显示一张、2K、尺寸来源为输出。工作台异步提交、流式预览、账号 URL 转 Base64 开关与其他图片协议仍待接入；上述页面行为均待 Docker 验证。[工作台客户端](../frontend/src/api/imageWorkbench.ts) · [网关与回执](../src/personal_keys/gateway/images/repo.rs) · [用量记录](../src/usage_history/record.rs)

**0808–0809 · 图片工作台 / 同步生成、参考图编辑。** 后端已能读取原工作台的 JSON 参数和文件表单，构造目标模型的请求，保留图片、遮罩和标注。已接入的管理员账号生图连接测试共用 JSON 构造。个人工作台的同步成功流程、收费和历史明细仍待接线；本批没有新增对外路由。[原客户端](../frontend/src/api/imageWorkbench.ts) · [请求处理](../src/image_request.rs) · [管理员调用](../src/accounts/connection_test.rs)

**0807 · 分组管理 / 允许生成图片。** 原分组开关现控制个人 Key 的 Responses HTTP 请求及 WebSocket 首帧。禁用时显式选择生图会获得原版错误；文本请求中的被动图片工具声明和参考图仍按原有输入处理。独立图片生成和编辑端点、成功产图计费及工作台异步提交仍待接入。[分组开关存储](../src/groups/update.rs) · [请求分类](../src/personal_keys/gateway/responses_ws/image_intent.rs)

**0805–0806 · 系统管理 / 数据库备份 / S3 配置与异步生图对象存储。** 原表单可读取配置和密钥占位状态、保存目的地及检查连接。图片存储支持单独配置或复用备份桶凭据。未保存图片设置时读取部署配置，管理接口不回显 Secret Access Key。图片工作台的异步提交、同步回退、轮询和结果下载仍待实现。[原页面](../frontend/src/views/admin/BackupView.vue) · [原 API 客户端](../frontend/src/api/admin/backup.ts) · [Rust 接口](../src/settings/object_storage.rs)

**0803–0804 · 个人 Key / Grok Composer 图文 Chat，用户及管理员 / 用量明细。** 普通与流式调用支持在不同消息中附多张图片，实际的 Composer 消息按原顺序包含编号和描述。用量页在同一次调用中展示合并后的文本及缓存用量。固定上游的图片描述调用按文本计价，独立图片输入价只适用于主调用实际报告的图片计数。待 Docker 验收。[图文转换](../src/personal_keys/gateway/responses_ws/http/grok/composer.rs) · [Chat 结算](../src/personal_keys/gateway/responses_ws/http/chat.rs)

**0801–0802 · 个人 Key / Grok Chat Completions，用户与管理员 / 用量明细。** 原 Chat 入口支持普通和流式图文请求，后端按账号和模型选用上游协议。明细保留客户端入口、实际上游路径、图片输入数量和费用。Composer 模型的图片描述与辅助用量待接入。[Chat 入口](../src/personal_keys/gateway/responses_ws/http/chat.rs) · [回执](../src/personal_keys/gateway/responses_ws/paid.rs)

**0799–0800 · 个人 Key / Grok 图文 Responses，用户与管理员 / 用量明细。** 工具可随结果返回图片，下一轮请求可包含图文消息。原用量明细中的图片输入 Token 包含缓存图片，图片输入费用只计未命中部分，缓存图片的费用进入缓存读取栏。原分组与渠道中的图片输入价、缓存图片价分别生效，未设独立价时采用对应文本价。待 Docker 验收。[请求转换](../src/personal_keys/gateway/responses_ws/http/grok/tools/replay.rs) · [用量明细](../src/usage_history/record.rs)

**0797–0798 · 个人 Key / Grok 流式错误，账号管理 / 暂停调度。** 个人 Key 收到 Grok 流内限流时，已核验的 Token 计入该次调用。尚未输出时客户端可收到 429，已输出时通过原流传回失败事件。账号详情中的额度来自真实上游响应头。读取流超时可以在账号页体现为临时停调。[失败处理](../src/personal_keys/gateway/responses_ws/http/stream/failure.rs) · [超时写入](../src/accounts/stream_timeout.rs)

**0795–0796 · 账号管理、个人 Key 调用与用量。** 已授权的 Grok OAuth 账号可通过已有分组提供普通和流式文本 Responses。请求使用所选账号的端点、代理和文本模型映射。返回的配额会更新原账号详情，同一团队的限流按实际模型生效。保留原菜单及页面，功能状态待 Docker 验收。[账号选择](../src/accounts/openai_ws.rs) · [被动额度](../src/accounts/grok_quota/passive.rs)

**0793–0794 · 个人 Key / Grok 文本工具调用与用量。** 客户端可在原 Responses 入口声明自定义工具、命名空间函数和工具搜索，收到对应类型的调用后回传文本或结构化结果。追加的工具按声明去重，重名冲突定位到 tools。该协议的转换在 Rust 服务内完成，沿用原账号和用量页面。工具返回图片的流程仍待接入。[请求处理](../src/personal_keys/gateway/responses_ws/http/grok/tools.rs) · [流式工具事件](../src/personal_keys/gateway/responses_ws/http/stream/client_tools.rs)

**0791–0792 · 分组管理 / Grok 搜索定价，个人 Key / 网页和 X 搜索。** 原分组表单的千次搜索单价用于 Grok 的文本 Responses。客户端可声明 web_search、x_search，原用户和管理员用量页的总费用包含实际搜索附加费，Token 明细仍按原报价分项显示。后台按返回结果计数；同一调用在流中出现两次只计一次。原菜单、页面和公开 HTTP 地址沿用。本轮待 Docker 验收。[分组设置](../frontend/src/views/admin/GroupsView.vue) · [回执计量](../src/personal_keys/gateway/responses_ws/paid.rs)

**0789–0790 · 账号管理 / 临时停调规则，个人 Key / Grok 错误返回。** 管理员可在原 API Key 编辑弹窗查看和保存规则。普通 Grok 账号按错误范围暂停账号或指定模型；池模式可对命中管理员规则的 403 临时停调。发起文本请求的客户端能收到明确的内容审核拒绝，已开始输出的流通过错误事件结束。对话携带旧加密推理项、上游明确返回解码错误时，后端可在同一请求内修复输入；客户端沿用原入口。以上流程待 Docker 验收。[编辑器字段](../src/accounts/dto.rs) · [持久化](../src/accounts/grok_quota/passive.rs) · [流式处理](../src/personal_keys/gateway/responses_ws/http/stream.rs)

**0787–0788 · 账号管理 / Grok 调用后的额度和调度。** 成功调用带回配额头时，原账号详情可查看请求或 token 窗口的限额、剩余量和重置时间；成功响应缺少配额头时保留上次读数。普通 API Key 收到 429 后遵循上游重试时间。池模式账号仍可观察 429，原编辑弹窗支持池开关、重试次数及状态码。配置的账号或平台调度阈值可依据有效窗口暂停调度。[额度快照](../src/accounts/grok_quota/passive.rs) · [账号详情](../src/accounts/list.rs) · [账号编辑](../src/accounts/edit.rs)

**0785–0786 · 个人 Key 调用与用量页 / Grok 文本。** 原账号管理页配置 Grok API Key、分组和文本模型映射后，个人 Key 可通过已有 Responses 地址发送普通或流式请求。用量沿用本人和管理员的用量明细，按所选平台、请求模型、实际返回模型及缓存读取量记录。页面和菜单沿用原版。此流程的运行结果待 Docker 验收。[转发与结算入口](../src/personal_keys/gateway/responses_ws/http/dispatch.rs) · [用量契约](../tests/auth_http/responses_http.rs)

**0783–0784 · 账号管理 / Grok OAuth 自动续签。** 后台会续签访问令牌缺失或临近过期的活动账号。手工停调的账号保持停调，缺少刷新令牌的账号留给管理员对账。永久拒绝和临时故障分别反映到原账号状态与冷却时间；运维系统日志可按账号和平台查看后台刷新结果。此后台流程没有新增菜单。[周期扫描](../src/accounts/refresh/grok/reconcile/worker.rs) · [系统日志](../src/settings/ops/system_logs/sink.rs)

**0781–0782 · 账号管理 / 管理员 Grok OAuth 账号对账。** 通过原管理 API 可预览待修复的账号，按游标继续下一页，并显式应用修复。回执包含账号 ID、原因、动作、结果和计数。缺少刷新令牌的账号可停调，访问令牌缺失或接近到期时可续签。账号页面可查看修复后的状态。固定版本没有专用对账控件。[对账入口](../src/accounts/refresh/grok/reconcile.rs) · [账号详情](../src/accounts/list.rs)

**0779–0780 · 账号管理 / Grok 模型同步与预览。** 编辑已有账号可手动刷新上游模型列表、能力和映射诊断。上游不支持列表时，页面展示配置回退警告；最近一次成功查询的模型和时间保留。新建表单可使用 API Key 预览模型，预览不会创建账号。[模型选择器](../frontend/src/components/account/ModelWhitelistSelector.vue) · [同步与预览](../src/accounts/models/grok.rs)

**0777–0778 · 账号管理 / Grok 模型诊断。** 打开或刷新原编辑弹窗时，账号详情返回目录状态、最近尝试、观测时间及逐条映射结果。端点或账号来源已变更时仍可展示历史模型，但映射状态回到待核对。语音、媒体和通配映射独立处理。管理员另可通过原运行配置接口检查环境变量。弹窗的同步按钮和建号预览仍待后续接入。[编辑弹窗](../frontend/src/components/account/EditAccountModal.vue) · [详情投影](../src/accounts/grok_quota/diagnostics.rs)

**0775–0776 · 账号管理 / Grok 授权建号与首次额度。** 固定版一步建号 API 可直接保存浏览器授权结果，支持命名、指定组、代理、并发和优先级。原账号管理页的普通新建、批建和文件导入也会为成功新建的 Grok OAuth 账号安排首次额度查询。页面可沿用现有用量入口读取后续观测。名称为空时依次采用授权邮箱和默认名。[建号入口](../src/accounts/create/grok.rs) · [文件导入](../src/accounts/import.rs)

**0773–0774 · 账号管理 / Grok 手动额度查询。** 原客户端可读取账单、模型响应头或两者合并的结果。账单有额度时，页面可显示对应的本地窗口统计；账单缺少额度时，手动查询可显示模型状态码、额度头、最近探测时间及保存状态。200 无额度头会留下本次观测；429 无额度头或授权失败会保留旧读数。普通列表沿用只读账单的刷新流程。[原客户端](../frontend/src/api/admin/grok.ts) · [查询分支](../src/accounts/grok_quota/billing.rs)

**0771–0772 · 账号管理 / Grok 账单刷新。** 原列表、单条详情及批量用量刷新现在可读回周使用率、产品明细、预付余额、月限额和月消费。部分失败时仍展示有数据的窗口，可区分每个窗口的更新时间和本次请求状态。普通列表刷新仅请求账单。原管理员专用额度诊断和建号后的自动探测待接入。[原控件](../frontend/src/components/account/AccountUsageCell.vue) · [账单请求](../src/accounts/grok_quota/billing/http.rs)

**0769–0770 · 账号管理 / Grok 已保存用量。** 单条和批量查询可展示请求及 Token 余量、重试时间、套餐、最近观测和账单状态。缺少权威账单时展示滚动 24 小时统计；有权威账单时，使用仍在进行中的官方周、月账期并显示各自的本地用量。兼容额度重置调用对有效 OAuth 账号返回原版“不支持”原因。周、月账单联网更新及手动探测待接入。[原用量控件](../frontend/src/components/account/AccountUsageCell.vue) · [用量实现](../src/accounts/grok_quota/usage.rs)

**0767–0768 · 账号管理 / Grok 浏览器授权。** 原新建和重新授权弹窗请求授权链接，在 xAI 完成授权后粘贴回调。服务端支持完整回调地址、查询串和单独的授权码，校验状态和回调地址，向授权方提交 S256 PKCE 校验值。原表单可读取换回的令牌、到期时间和可选身份字段，再继续原有账号保存操作。原页面的授权回调和账号保存流程待 Docker 验收。[原表单调用](../frontend/src/composables/useGrokOAuth.ts) · [浏览器授权](../src/accounts/refresh/grok/browser.rs)

**0763–0766 · 账号管理 / Grok 媒体连接测试。** 原弹窗可选择图像生成、上传源图编辑、视频生成、语音合成、语音转写和实时连接。视频支持上传首帧，回显轮询进度，完成后展示地址或下载内容。转写接受上传音频，无上传时使用短静音 WAV。实时模式核对 WebSocket 握手并尝试展示首个服务端事件。页面交互、媒体播放和失败行为待本地 Docker 验收。[原弹窗](../frontend/src/components/admin/account/AccountTestModal.vue) · [媒体](../src/accounts/connection_test/grok/media.rs) · [视频](../src/accounts/connection_test/grok/video.rs) · [实时连接](../src/accounts/connection_test/grok/realtime.rs)

**0760–0762 · 账号管理 / Grok 续签与独立搜索。** 添加及重新授权表单可交换刷新令牌。已保存的 OAuth 账号可单条或批量续签。原连接测试弹窗在文本和搜索请求前检查令牌到期时间，搜索模式使用输入的查询，展示工具调用次数、来源数量和首段结果。图像、视频、语音、实时模式及原页面的 Docker 验收待完成。[原管理客户端](../frontend/src/api/admin/grok.ts) · [凭据轮换](../src/accounts/refresh/grok.rs) · [搜索结果](../src/accounts/connection_test/grok/search.rs)

**0758–0759 · 账号管理 / Grok 文本连接测试。** 原弹窗的文本模式按所选模型映射发起请求，即使所选名字属于媒体模型也保持文本模式；旧调用缺省模式时按映射后的模型族判定。可读取文本增量、结束或错误事件。请求使用账号固定端点或系统设置的默认端点、绑定代理及账号授权。列表可读回本次观测的请求数、Token 数和套餐信号。OAuth 续签、独立搜索、图像、视频、语音、实时模式以及页面操作验收待完成。[原弹窗](../frontend/src/components/admin/account/AccountTestModal.vue) · [请求构造](../src/accounts/connection_test/grok.rs)

**0756–0757 · 账号管理 / 连接测试 / OpenAI OAuth。** 对已支持配置的普通 Bearer OAuth 账号，原弹窗可选择文本或图像模型。文本显示所选模型、增量文字和最终状态；图像显示调用方式、上游修订提示词及携带 MIME 类型的图片。直接生成和 Responses 工具分别使用对应的返回格式。关闭弹窗会取消正在传输的请求。影子使用父凭据及自身模型映射，普通账号的全局额度窗口独立保存。Agent Identity 与启用保护的账号仍待补齐，页面行为待 Docker 验证。[原弹窗](../frontend/src/components/admin/account/AccountTestModal.vue) · [Rust 入口](../src/accounts/connection_test.rs)

**0754–0755 · 账号管理 / 重置额度与刷新用量。** 普通 OpenAI Bearer OAuth 账号可从原弹窗确认消耗一次重置额度。扣券成功后即使次数刷新失败，页面也能按回执显示警告和已读回的账号状态。手动停调开关独立保留。普通账号的单查和批查展示 5 小时、7 天窗口及该账号的本地用量。受限管理 Key 查询额度，普通全权限账号发送固定模型探测；影子仍使用专属窗口。未进行页面功能测试。[额度卡片](../frontend/src/components/account/OpenAIQuotaResetCell.vue) · [用量入口](../src/usage_history/admin/account_usage.rs)

**0752–0753 · 账号管理 / OpenAI 额度与 Spark 用量。** 原额度卡片可发起刷新，读回可用余额、重置次数和到期明细。刷新结果分别说明余额和次数是否保存；重载账号列表可读取已保存的展示值。Spark 用量的单查、批查及强制刷新按专属窗口展示 5 小时和 7 天用量。查询失败时保留此前读数和观测时间。普通 OAuth 用量主动探测和额度重置按钮待补。功能未测。[额度卡片](../frontend/src/components/account/OpenAIQuotaResetCell.vue) · [额度接口](../src/accounts/openai_quota.rs)

**0750–0751 · 网关与账号管理。** 现有 OpenAI HTTP 文本和计数入口可选择普通 Bearer OAuth 的 Spark 影子账号。账号管理的连接测试弹窗继续使用原入口，Compact 模式使用原账号模型映射和凭据所属账号的授权。默认启用保护的影子账号在管理探测中仍受原有保护配置检查限制。实时 Spark 额度、Agent Identity 和其余 OAuth 连接测试模式待补。Docker 功能验收未执行。[网关选路](../src/accounts/openai_ws.rs) · [账号探测](../src/accounts/connection_test.rs)

**0748–0749 · 模型网关 / OpenAI 兼容 Token 计数。** 现有计数入口可按分组与模型选取普通账号。OpenAI 客户端收到上游计数或适用的 OAuth 回退估算。国产供应商和 OpenCode Go 选中账号后返回本地估算。权限、返回值、错误和账号状态待 Docker 验收。[计数实现](../src/personal_keys/gateway/responses_ws/input_tokens.rs)

**0746–0747 · 模型网关 / Grok Token 计数。** 两个现有计数入口均支持 Grok 本地估算，原面板入口和字段沿用固定上游。空会话、纯文本、工具和图片按原计数口径处理。Docker 功能验收待执行。[网关实现](../src/personal_keys/gateway/count.rs)

**0745 · 模型网关 / Token 计数。** 原客户端可从根路径或版本化路径提交计数请求，现有 Anthropic 转发逻辑由两处共用。分组平台专用计数兼容与 Docker 验收仍待完成。

**0744 · 运维 / 错误详情 / 阶段耗时。** 原运维客户端的详情响应沿用既有字段，提供 Responses、Compact 与 Chat HTTP 的预处理、路由、上游、响应及适用的首 Token 毫秒数。其余协议按各自入口接入。从原页面打开详情时的接口返回及失败重试待 Docker 验证。[详情数据](../src/settings/ops/error_detail/filter.rs) · [运行时观测](../src/settings/ops/system_logs/access/timings.rs)

**0742–0743 · 管理员 / 系统设置 / 旧版管理员 API Key。** 原控件可显示配置状态、确认后轮换已有 Key、复制本次轮换返回的新值及删除。启用二次验证时沿用原页面验证流程；空配置和删除后的配置均不可再次生成。持旧全局 Key 的集成通过管理端现有接口访问，轮换或删除后下一次请求应被拒绝。待 Docker 验证原表单、实际权限及审计。[原表单](../frontend/src/views/admin/SettingsView.vue) · [后端接口](../src/settings/global_admin_key.rs)

**0740–0741 · 管理员 / 运维监控 / 实时流量。** 原前端导出 `subscribeQPS`，支持当前及上一版基础子协议。管理客户端订阅可读取一分钟内的请求数、QPS 和 TPS，收到 4001 后停止重连。固定版运维页顶部卡片使用 HTTP 定时刷新；本批保留其刷新方式。全局监控和实时开关、管理员身份、连接上限及反向代理规则待 Docker 验收。[原卡片](../frontend/src/views/admin/ops/components/OpsDashboardHeader.vue) · [订阅实现](../src/settings/ops/ws.rs)

**0737–0739 · 管理员 / 运维监控 / 请求明细与鉴权健康。** 原请求明细弹窗按成功、客户端错误或两者一起查询；支持平台、分组、账号、用户、Key、模型、请求 ID、耗时和关键字筛选。已恢复的上游错误保留在上游错误列表。鉴权健康为管理员 API，可查看网关查库并发和无效鉴权限流。受限管理 Key 的指标读取、敏感错误读取、错误处理、告警读写沿用原权限目录。原页面交互和权限待 Docker 验收。[请求明细弹窗](../frontend/src/views/admin/ops/components/OpsRequestDetailsModal.vue) · [查询](../src/settings/ops/drilldown.rs) · [健康接口](../src/personal_keys/gateway/auth_health.rs)

**0735–0736 · 管理员 / 运维监控 / 错误记录与详情弹窗。** 原表格可按时间、平台、分组、账号、阶段、归因、状态码和处理状态筛选，支持排序、搜索、分页。旧错误入口还支持用户、API Key 和用户角色范围。详情返回当时记录的诊断、模型映射、可空阶段耗时和上游尝试；从请求详情可展开按请求 ID 关联的上游错误。标记处理后再读取可看到状态变化，已删除 Key 的原名来自保留的 Key 行。完整原页面行为待 Docker 核对。[原详情弹窗](../frontend/src/views/admin/ops/components/OpsErrorDetailModal.vue) · [查询入口](../src/settings/ops/error_detail/list.rs)

**0734 · 管理员 / 运维监控 / 错误处理。** 原错误记录、请求错误和上游错误的标记已处理及重新打开接口已接入，三个入口共享状态并验证管理员权限和监控开关。列表、详情和页面刷新后回显待接入。[接口](../src/settings/ops/resolution.rs)

**0732–0733 · 管理员 / 运维监控 / 数据保留与作业心跳。** 原高级设置的清理开关、计划、错误与指标保留天数已接入后台。系统日志及清理审计使用日志表单的独立保留期。运维面板的作业心跳可展示最近运行时间、结果与八类清理数量。旧渠道探测明细和日报随同一作业维护，原版已停用的主动探测保持关闭。原表单和面板操作待 Docker 验收。[后台实现](../src/settings/ops/cleanup.rs) · [功能验收安排](test-report.md)

**0730–0731 · 管理员 / 运维监控 / 系统日志配置。** 原表单支持读取当前值、保存和恢复部署默认值。可设置日志等级、保存 HTTP 访问日志、按相同消息采样、调用位置、堆栈等级及保留天数。配置变更记录操作人，保存失败保留原策略。普通访问与网关入口拒绝分别统计；高频探针跳过访问日志。原生访问记录展示路由模板、请求标识、来源、状态码与耗时，可关联已选上游账号。定期清理及其余诊断来源待接入。[原表单](../frontend/src/views/admin/ops/components/OpsSystemLogTable.vue) · [运行时配置](../src/settings/ops/system_logs/config.rs)

**0728–0729 · 管理员 / 运维监控 / 系统日志。** 原日志表可按时间、主机、等级、组件、请求 ID、客户请求 ID、用户、Key、账号、平台、模型及关键字筛选与分页。管理员可清理匹配行，查看写入队列与失败计数。列表、清理和健康读取均检查管理员权限与监控开关。日志设置表单、可选 HTTP 访问日志、自动过期清理仍待接入。[原日志表](../frontend/src/views/admin/ops/components/OpsSystemLogTable.vue) · [管理员接口](../src/settings/ops/system_logs.rs)

**0726–0727 · 管理员运维 API / 入口拒绝历史与记录器健康。** 固定版没有单独页面。管理员可按时间、原因、路由族、协议、来源 IP、用户及 Key ID 查询分钟计数和首次、末次时间，可查询队列、溢出、丢弃与写入失败数。IPv6 按 /64 归并；未知用户和 Key 省略相应字段。读取受监控开关控制，记录器独立运行。[管理员接口](../src/settings/ops/ingress.rs)

**0724–0725 · 运维监控 / 总览、组合快照、GPT 型号统计（已接入，待 Docker）。** 总览返回 SLA、错误率、QPS/TPS、请求延迟、首 Token 延迟与逐请求输出速率，以及最新系统状态、作业心跳和健康分。窗口包含稳定整小时且使用汇总时，耗时按成功数加权，首 Token 延迟按实际样本数加权，尾部取最大值。快照包含总览、吞吐趋势、错误趋势，支持条件请求及 304。原可选卡片使用 30 分钟、1 小时、1 天、15 天或 30 天记录，按小写 `gpt` 开头的原始型号统计，请求量相同时按型号排序。系统容量展示当前 SQLite 池上限，Redis 池上限为空；导入的历史 Redis 读数仍可展示。[运维面板](../frontend/src/views/admin/ops/OpsDashboard.vue) · [原型号卡片](../frontend/src/views/admin/ops/components/OpsOpenAITokenStatsCard.vue) · [接口](../src/settings/ops/dashboard.rs)

**0722–0723 · 运维监控 / 四个历史图表。** 吞吐趋势按窗口选择 1 分钟、5 分钟或 1 小时粒度，补齐空桶，分别展示请求数、Token 和账号切换。按平台筛选后可查看前十分组。错误趋势保留已恢复的上游错误；错误分布按有效状态码显示前 20 项；成功请求延迟使用原六档区间。只导入用量的实例可查延迟，其他图表要求同源错误记录。排名同量时按标识稳定排序；非法时间返回指出字段的 400。小时、日汇总及其迁移已接入，总览与组合快照待接入。原页面操作待 Docker 核对。[原运维页](../frontend/src/views/admin/ops/OpsDashboard.vue) · [图表接口](../src/settings/ops/dashboard.rs) · [检查场景](test-report.md)

**0718–0721 · 运维监控 / 并发、实时流量、告警指标（已接入，待 Docker 验收）。** 管理员可按平台、分组查看账号容量、在用数和排队数；用户视图列出有活动或等待请求的启用用户。流量卡片支持 1、5、30 分钟和 1 小时的 QPS、TPS。CPU、内存、可调度账号队列及请求成功率、错误率、上游错误率已接入评估。Docker 回归需覆盖开关、筛选、HTTP 与 WebSocket 共用用户容量、等待期间断开、满队列和流式超时；用含 429、529、恢复重试及业务限制的合成流量核对各分母和峰值。[并发卡片](../frontend/src/views/admin/ops/components/OpsConcurrencyCard.vue) · [实时流量](../frontend/src/views/admin/ops/components/OpsDashboardHeader.vue) · [请求指标](../src/settings/ops/requests.rs)

**0716–0717 · 运维监控 / 账号可用性与告警自动评估（待 Docker 验收）。** 管理员接口返回平台、分组和账号状态以及限流、过载剩余时间。原并发卡片同时请求账号并发和可用性，账号及用户并发接口仍待接入。八种账号及分组告警、两种代理到期告警已接入后台采样，持续命中可生成事件，低于触发条件可自动解决。按规则与范围创建的静默影响事件生成，运行时全局或分级静默影响邮件通知。三个请求比例和三个系统指标待接入，固定版安装的两条旧延迟规则沿用上游未提供指标值的行为。[并发卡片](../frontend/src/views/admin/ops/components/OpsConcurrencyCard.vue) · [后台任务](../src/settings/ops/evaluator.rs)

**0714–0715 · 管理员 / 运维监控 / 告警规则、历史与静默（待 Docker 验收）。** 原面板可列出、新建、完整更新和删除规则，查看历史详情，按严重程度、状态、邮件状态、平台、分组、时间及游标查找事件。手动解决记录解决时间，静默记录规则、平台、可选分组与区域、截止时间、原因及操作人。部署和站点监控开关共同控制入口。自动产生事件、恢复和投递通知仍待实现。[原 API 客户端](../frontend/src/api/admin/ops.ts) · [规则接口](../src/settings/ops/rules.rs) · [事件接口](../src/settings/ops/events.rs)

**0713 · 渠道状态页 / 错误分类与样本（待 Docker 验收）。** 按选定时间、平台、分组和模型展示错误类别占比。参与健康评分的类别排在忽略类别之前。管理员可展开样本查看模型、错误类型、状态码、脱敏摘要和次数，普通用户只读取汇总数据。请在最终回归核对两类角色、无归属错误、已忽略类别、每类样本上限及同一请求在窗口外出现新错误的场景。[原客户端](../frontend/src/api/channelMonitorV2.ts) · [查询](../src/channel_monitor/errors.rs)

**0711–0712 · 渠道状态页 / 总览、模型、矩阵及公开分组状态（待 Docker 验收）。** 总览返回覆盖区间、健康评分和时间趋势。模型页展示配置中的模型以及有流量的型号，矩阵可按平台、分组和模型组合展开。普通用户可看到延迟分位数和健康度，吞吐由站点开关控制。公开分组状态可免登录访问经可见性检查的矩阵。管理员可读取运营计数及上游尝试数。错误分类与管理员样本仍待接入。[原客户端](../frontend/src/api/channelMonitorV2.ts) · [后端查询](../src/channel_monitor/overview.rs) · [验收安排](rewrite-plan.md)

**0708–0710 · 渠道状态页 / 用户排行和统计来源（待 Docker 验收）。** 用户可按原筛选项查看前十名和本人位置。管理员入口显示身份和计数，用户入口对他人匿名，并执行吞吐与排行开关。查询使用已提交的用量和错误共同覆盖区间，支持长期汇总及用户延迟分位数。后台从网关记录生成分钟指标、更新历史汇总，迁移时额外采集旧运维错误的分类数据。状态页快照、模型、矩阵和错误详情仍待接入。[原页面 API](../frontend/src/api/channelMonitorV2.ts) · [用户排行](../src/channel_monitor/ranking.rs) · [后台聚合](../src/channel_monitor/aggregate/mod.rs)

**0705–0707 · 渠道监控设置与状态页筛选项（待 Docker 验收）。** 功能管理中可分别保存启用、用户可见、默认间隔、吞吐展示、配额展示及排行设置。监控设置页可配置平台和模型、分组范围、刷新周期、健康评分阈值与忽略的错误分类。版本过期时保存应返回 409。状态页的平台、分组、模型选择器读取真实历史聚合数据；普通用户需通过功能开关，请求量只对管理员显示。待验收开关关闭、跨账号访问、过期编辑、空库与有历史流量的筛选结果。快照、矩阵和排行另项验收。[管理面板](../frontend/src/features/channel-monitor-v2/MonitorSettingsPanel.vue) · [客户端契约](../frontend/src/api/channelMonitorV2.ts)

**0704 · 用户 / 可用渠道（已接入，待 Docker 验收）。** 原页可按渠道和平台查看本人可绑定的分组、默认与高峰倍率、支持模型和展示价格。管理端可分别启用功能和对用户发布；未登录应先鉴权，普通用户访问未发布入口应得 404，管理员查看已关闭功能应得到空列表。待验收授权撤销、订阅过期、复合分组无模型、多语言及浏览器页面的价格明细。[用户页](../frontend/src/views/user/AvailableChannelsView.vue) · [处理器](../src/model_channels/available.rs)

**0703 · 管理 / 渠道迁移。** 原管理员渠道详情可读取候选库导入的渠道、绑定、价卡、分档与账号统计规则。待 Docker 对照旧实例核验字段、显示顺序、编辑及实际计费。

**0702 · 功能管理 / 模型广场，公开模型价目页（已接入，待 Docker 验收）。** 站点管理员可启用广场、单独控制用户可见性、要求登录及调整 Markdown 价格说明。原页面按分组展示实际渠道价和官方参考价；普通分组展示本平台模型，复合分组展开渠道配置的具体平台。Docker 验收需覆盖关闭或仅管理员可见、访客、无效令牌、登录用户的授权与过期订阅、个人等级折扣、图片档位和分组多语言。[原页面](../frontend/src/views/ModelPlazaView.vue) · [接口](../src/model_channels/plaza.rs) · [价格投影](../src/groups/admin_config/display.rs)

**0701 · 合规设置 / 登录条款，登录、注册及公开法律文档页（已接入，待 Docker 验收）。** 管理员可以增删、排序和编辑条款，配置弹窗或复选框。原前端按浏览器保存确认状态，更新文档内容、顺序或日期会生成新修订号。Docker 验收需覆盖关闭条款、首次确认、拒绝、相同版本复用、内容变更后重新确认以及文档直达链接。[设置实现](../src/settings/login_agreement.rs) · [登录页](../frontend/src/views/auth/LoginView.vue) · [注册页](../frontend/src/views/auth/RegisterView.vue) · [法律文档](../frontend/src/views/public/LegalDocumentView.vue)

**0700 · 平台设置 / 自定义菜单，侧栏 / 自定义页面（已接入，待 Docker 验收）。** 管理员可保存外部地址或 Markdown 菜单的标签、图标、顺序和可见性。旧式 `md:<slug>` 和 `page_slug` 都参与页面查找。登录用户按角色读取正文，超过 1 MiB 返回 413，缺失或不可见返回 404。原页面的相对图片从该页的图片目录读取，仅用户可见页面允许匿名图片请求。[平台设置表单](../frontend/src/views/admin/SettingsView.vue) · [原页面](../frontend/src/views/user/CustomPageView.vue) · [服务端](../src/pages.rs)

**0699 · 账号管理 / OpenAI OAuth，用户 API Key / Messages。** 普通主账号已接入原有 Messages 分组派发入口，支持同步与流式文本及客户端工具。上游回合状态随会话保存；用量页沿用已有入站与出站字段。账号选择、页面行为、错误与扣费安排在最终 Docker 功能回归中。[转发实现](../src/personal_keys/gateway/responses_ws/http/dispatch.rs)

**0698 · 用户 API Key / Messages 长对话，账号管理 / OpenAI API Key，用量详情 / 同次请求扣费。** 客户端提交原有聊天历史时，支持的 GPT/Codex 型号可识别同一账号与个人 Key 下的上一轮。首次转发采用最近 12 条消息，必要时保留更早的配对工具调用。上游拒绝旧 ID 与停用续接会触发不同的重放范围。原页面用量、余额及真实调用结果待 Docker 验收。[请求处理](../src/personal_keys/gateway/responses_ws/http/dispatch.rs) · [入口契约](../tests/auth_http/chat_completions.rs)

**0697 · 用户 API Key / Messages 多轮对话，账户管理 / OpenAI API Key，用户用量 / 请求扣费。** 在原分组启用 Messages 派发、账号使用 Responses 时，可用显式会话标识继续对话。适用型号也可从 Claude 元数据或临时缓存标记识别会话。上游拒绝续接时，网关可在同一次调用内恢复历史并完成回复。原页面、余额及会话行为待 Docker 验收。[转发实现](../src/personal_keys/gateway/responses_ws/http/dispatch.rs) · [入口契约](../tests/auth_http/chat_completions.rs)

**0696 · 管理员 / OpenAI 分组的 Messages 派发，用户 API Key / 模型调用。** 分组打开「允许 Messages 派发」后，原界面设置的精确型号映射优先于 Opus、Sonnet、Haiku 家族映射。分组型号用于选号；出站先查账号对请求型号的映射，再取分组目标。API Key 账号可通过 Chat Completions 或 Responses 接收请求，用量明细记录对应出站。开关、原表单以及真实调用待本地 Docker 验收。[型号规则](../src/groups/admin_config.rs) · [入口契约](../tests/auth_http/chat_completions.rs)

**0695 · 用户 API Key / Messages 经 Responses 账号，账号管理 / 协议选择，用量详情 / 出站端点。** 第三方账号按实际型号选中 Responses 时，用户可以通过原 Messages 入口接收同步 JSON 或流式 Messages 事件。客户端使用原请求型号继续对话和回传工具结果。用量详情分别显示 `/v1/messages` 入站和 `/v1/responses` 出站。两种调用方式、余额及页面显示待 Docker 验收。[请求转换](../src/personal_keys/gateway/responses_ws/http/provider_messages/responses_request.rs) · [入口契约](../tests/auth_http/chat_completions.rs)

**0694 · 用户 API Key / Messages，经 Chat Completions 账号；用量详情 / 入站和出站。** Kimi、智谱、DeepSeek、MiniMax 和 OpenCode Go/Zen 账号选用 Chat 协议时，用户可从 `/v1/messages` 提交系统提示、对话和客户端函数。同步与流式回复均沿用用户请求的型号名；工具调用和缓存用量转换为 Messages 字段。用量页保留原入站及实际 Chat 出站。原界面、计费和上游交互待 Docker 验收。[请求转换](../src/personal_keys/gateway/responses_ws/http/provider_messages/chat_request.rs) · [HTTP 契约](../tests/auth_http/chat_completions.rs)

**0693 · 用户 API Key / 原生 Messages，账号管理 / 协议选择，用量详情 / 入站和出站**。Kimi、智谱、DeepSeek、MiniMax 和 OpenCode Go/Zen 的 API Key 账号按映射后的型号选中 Anthropic 协议时，用户可以从 `/v1/messages` 提交文本、推理历史和客户端工具。同步回复保留供应商型号，流式回复保留原事件字段。用量详情按实际账号平台记录缓存读取、5 分钟及 1 小时写入；该流程的两个端点均为 `/v1/messages`。页面操作与计费行为待 Docker 验收。[原生请求](../src/personal_keys/gateway/responses_ws/http/provider_messages.rs) · [入口契约](../tests/auth_http/chat_completions.rs)

**0692 · 用户 Key / 原生 Messages，用户和管理员 / 用量详情**。原 Anthropic API Key 账号可接收固定价格文件内 26 个 Claude 型号 ID 的普通 Messages 请求，本轮新接入 24 个。同步与流式路径按实际出站型号检查输入和输出上限，保留账号映射、实际回包型号、缓存和实付明细。Opus 4.5 短名请求可按日期版回包恢复扣费。页面和调用行为待 Docker 验收。[模型与上限](../src/personal_keys/gateway/messages/models.rs) · [入口契约](../tests/auth_http/messages.rs)

**0691 · 管理员 / OpenAI 账号透传，用户 Key / Responses 工具调用**。原账号编辑器的透传设置决定 OpenAI API Key 是否转换客户端工具。普通 Responses 的两个 HTTP 入口接入同步和流式调用，支持自定义工具、工具搜索、发现的声明、命名空间子函数及历史调用 ID。客户端可从流中区分自由文本输入与搜索参数。开关读写、两种入口及用量明细待 Docker 验收。[入口契约](../tests/auth_http/responses_http.rs)

**0690 · 用户 Key / 流式 Responses，经原生 Messages 账号，用量详情 / 流式记录**。两条普通 Responses HTTP 入口可使用国产供应商或 OpenCode 的 Messages 账号。流式客户端可逐段读取文本、推理摘要、函数、自定义工具与工具搜索；达到输出上限时可从终止事件读取已生成内容和截断原因。用量详情沿用实际账号、出站端点、5 分钟及 1 小时缓存写入和实付。原界面操作待 Docker 验收。[HTTP 契约](../tests/auth_http/chat_completions.rs)

**0689 · 用户 Key / 同步 Responses，管理员 / 账号协议，用户及管理员 / 用量详情**。国产供应商或 OpenCode 账号选择 Messages 协议时，两条普通 Responses HTTP 入口可返回同步文本、推理摘要和客户端工具调用。用量详情保留 Responses 入站、Messages 出站、账号平台、缓存读写与实付。OpenCode 按映射后的型号选择协议的场景已写入契约，原页面及行为待 Docker 验收。[入口契约](../tests/auth_http/chat_completions.rs) · [回执视图](../migrations/0272_responses_messages.sql)

**0688 · 用户 API Key / Responses 客户端工具搜索**。使用 Chat 协议账号时，同步和流式请求都可以选择工具搜索。客户端提交搜索结果后，后续请求可以调用发现的函数、自定义工具或命名空间子函数；同名异义的声明会在发给账号前返回 400。两条 HTTP 入口的行为待 Docker 验收。[入口用例](../tests/auth_http/responses_http.rs)

**0687 · 用户 API Key / Responses 流式文本，用户及管理员 / 用量详情**。通过 Chat 账号请求流式 Responses 时，客户端可读取推理、文本、函数与自定义工具事件，最终响应沿用各项的 ID 和输出位置。账号与平台、Responses 入站、Chat 出站和实付金额沿用原用量详情。同步和流式路径均可使用顶层或 additional_tools 声明的函数、自定义工具、命名空间子函数。原表单、权限和页面操作待 Docker 验收。[同步及流式入口契约](../tests/auth_http/responses_http.rs) · [工具名转换](../src/personal_keys/gateway/responses_ws/http/response_input/tools.rs)

**0686 · 用户 Key / 同步 Responses，经 Chat 账号调用**。用户可用 Responses 文本输入发起同步调用，账号管理中的国产服务商、OpenCode 协议规则或 OpenAI API Key 的 Chat 模式决定实际出站。客户端可读取原请求的模型名、推理摘要、助理文本、函数和自定义工具调用及长度截断原因。用量页按 Responses 入站、Chat 出站展示此次调用。智谱同步路径已编写原入口契约，尚待 Docker 验收。[用量视图](../migrations/0271_responses_chat.sql) · [HTTP 契约](../tests/auth_http/responses_http.rs)

**0685 · 用户 Key / 原生 Responses，账号管理 / 协议，用量明细 / 平台归属**。DeepSeek、Kimi、MiniMax 账号在原表单选择 Responses 后，可接收两条 Responses HTTP 入口的文本请求。OpenCode Go/Zen 还可由映射后型号的规则选择 Responses。用量详情展示原入站和出站端点，按选中账号的平台计入用户额度。原界面的型号别名、同步回复和流式收尾待验收。[原页面调用契约](../tests/auth_http/responses_http.rs) · [选号](../src/accounts/openai_ws.rs)

**0684 · 用户 API Key / 国产供应商文本调用，管理员 / 账号协议和用量记录**。Kimi、智谱、MiniMax 可作为 Chat Completions 的直连分组或复合规则目标。按账号持续保存的型号映射、原协议选项与探测标记决定出站，用户和管理员用量明细沿用原入站、出站与实付字段。支持的文本型号包括 Kimi K3、Kimi Code、GLM 5 和 4 系列若干型号以及 MiniMax M 系列。模型、协议和实付均待 Docker 验收。[选号](../src/accounts/openai_ws.rs) · [账号表单预设](../frontend/src/components/account/credentialsBuilder.ts) · [入口契约](../tests/auth_http/chat_completions.rs)

**0683 · 管理员 / 账号管理 / Coding Plan 滚动用量**。原账号列表可向 Rust 请求 Kimi、智谱、MiniMax 和 OpenCode Go 的套餐配额。成功时按上游返回的窗口显示 5 小时、周或月用量及重置时间。后续成功响应清理已消失的窗口，无法识别窗口时保留上次快照。智谱与 MiniMax 的套餐名称随探测结果返回。原页面的首次加载、手动刷新与错误提示待验收。[列表单元格](../frontend/src/components/account/CNProviderQuotaCell.vue) · [窗口解析](../src/accounts/cn_balance/quota/windows.rs)

**0682 · 管理员 / 账号管理 / 按量余额**。Kimi 刷新显示人民币余额，DeepSeek 按供应商顺序显示各币种和可用状态。手动刷新更新快照，后台巡检根据全部币种与阈值决定停调或恢复。原账号列表、编辑弹窗和刷新按钮列入 Docker 验收。[余额单元格](../frontend/src/components/account/CNProviderBalanceCell.vue) · [实现](../src/accounts/cn_balance.rs)

**0681 · 用户 Key 调用、账号协议与用量详情（已接入，待验收）**。OpenCode 账号按映射后的型号和协议规则走 Messages，DeepSeek 账号可在原编辑器选择 Anthropic。两条 Chat 入口支持同步回复和流式文本。原用量详情显示 Chat 入站、实际出站协议、已计量的缓存总量和两种时长明细。可计价的 OpenCode 型号新增 MiniMax M3、M2.7、M2.5。本阶段覆盖文本和函数工具，其他型号、媒体、自适应推理与后台探测继续保留在范围内。[账号选择](../src/accounts/openai_ws.rs) · [用量详情](../src/usage_history/record.rs) · [入口契约](../tests/auth_http/chat_completions.rs)

**0680 · 用户 Key / OpenCode Go 与 Zen，管理员 / 账号协议、调度及用量详情（部分接入，待验收）**。直连分组和复合分组的 Chat 调用按账号映射后的型号选择原生 Chat 或 Responses。可使用原账号表单中的固定协议、有序规则和各协议地址。默认探测型号 GLM-5.3 已接入付费文本调用，同时覆盖 GLM-5.3-Flash、5.2 和 5.1 的文本输入。原用量详情记录实际账号、入站与出站端点，按 OpenCode 平台计入额度。Anthropic 出站、其他目录型号和媒体调用待接入。[选号](../src/accounts/openai_ws.rs) · [页面入口契约](../tests/auth_http/chat_completions.rs)

**0679 · 用户 Key / DeepSeek 文本调用，管理员 / 账号协议与用量归属（已接入，待验收）**。直连分组和复合分组的 Chat 规则可选择 DeepSeek API Key。原账号编辑器选择 Chat 或 Responses 后，两条 Chat 入口均按选中账号构造上游请求。统计区分普通输入与缓存读取，按实际平台扣减对应的用户额度。余额不足可触发临时停调。原生 Anthropic 出站、媒体、周期余额检测及提前恢复另列待办。[选号](../src/accounts/openai_ws.rs) · [入口契约](../tests/auth_http/chat_completions.rs)

**0678 · 用户 Key / Chat Completions，用量详情 / 入站和出站端点（OpenAI 文本桥接已接入，待验收）**。账号未探测、探测支持 Responses 或强制 Responses 时，原 Chat 入口可把文本、历史函数调用和工具结果转换为 Responses。同步客户端接收一份 Chat JSON；流式客户端接收 Chat 数据块，按请求决定是否附用量。账号管理中的原生 Chat 模式仍可选。用户用量详情显示 Chat 入站，管理员可查看最终账号及实际出站端点。[协议转换](../src/personal_keys/gateway/responses_ws/http/chat_bridge.rs) · [端点契约](../tests/auth_http/chat_completions.rs)

**0677 · 用户 Key / Chat Completions，用户与管理员 / 用量详情（原生文本分支已接入，待验收）**。两条原调用路径共用鉴权和回执。账号管理中强制 Chat、或自动模式下已探测为不支持 Responses 的 OpenAI API Key，可接收同步和流式文本请求。用量详情可区分入站 Chat 和实际出站端点。默认 Responses 桥接、OAuth、其他平台及媒体请求仍在验收范围。[入口](../src/personal_keys/gateway.rs) · [同步与流式处理](../src/personal_keys/gateway/responses_ws/http/chat.rs)

**0676 · 管理员分组 / 动态优惠，用户 Key / 原生文本，用量 / 实际倍率（已接入，待验收）**。管理员可从原分组编辑器新增、修改或清空规则。原生 Messages、Responses HTTP 和 WebSocket 按受理时的有效规则计价。同一规则的个人额度按账号成本累计，用户用量详情和管理员用量取最终实付及倍率。原菜单、表单和权限入口沿用上游。[原分组弹窗](../frontend/src/components/admin/group/GroupLevelRatesModal.vue) · [保存规则](../src/groups/update/discounts.rs) · [结算](../src/personal_keys/gateway/settlement/dynamic.rs)

**0675 · 用户 Key / 订阅文本调用；用量记录 / 按订阅筛选；管理员 / 计费对账（已接入，待验收）**。原生 Messages 与 Responses 已支持的文本请求可使用有效订阅。用量列表及详情按回执显示订阅 ID，用户和管理员均可按账务类型筛选。管理员对账可核对实际费用与对应订阅流水。原订阅失效后的未决费用保留原订阅身份。[用户及管理用量](../src/usage_history/record.rs) · [对账](../src/reconciliation/repo.rs)

**0674 · 用户 Key / 原生 Messages；用户及管理员用量 / Fable 5.2 和 Mythos 5.2（已接入，待验收）**。原 Key 使用说明中的两款 5.2 型号可直接作为上游目标，支持文本、图片和 PDF 输入，共享 1,048,576 Token 上下文，输出上限 128,000。普通模式下，省略 thinking 仍保留历史签名块和有数据的 redacted_thinking。账号透传保留原历史推理块。同步与流式的费用明细均从回执读取。[原控件](../frontend/src/components/keys/UseKeyModal.vue) · [转发实现](../src/personal_keys/gateway/messages.rs)

**0673 · 用户 Key / 原生 Messages；用户及管理员用量 / Fable 5 和 5.1**。两款型号可作为实际出站目标，支持同步和流式调用。原 Key 使用说明中的上下文与输出上限已接入，用户可提交 PDF 文档块。缓存读超过二十万 Token 的请求可随用量回执保存，费用按受理报价和渠道回包规则结算。页面及扣款待 Docker 验收。

**0672 · 管理员渠道与分组 / Fable 5.1 推理倍率；用量明细 / 输入费用（已接入报价，待验收）**。在已支持的原生文本请求中，按 Fable 5.1 型号计 Token 费时，生效的 max 等级默认使用三倍价。原价格卡可继承模型默认倍率、清空倍率表或单独给等级设价。用量明细从该次报价读取费用分项。直接向 Fable 上游发送原生 Messages 属于下一阶段。[价格解析](../src/personal_keys/gateway/tariff/group.rs)

**0671 · 渠道管理 / DeepSeek 文本定价；用户与管理员用量 / 费用分项（实现待验收）**。在已接入的原生文本调用中，若请求计价名或可采纳的回包计价名属于 DeepSeek，目录根据受理时刻选择费率。原渠道编辑器显示基础单价，管理员的价格卡及实例逐字段覆盖沿用显式配置。[目录报价](../src/model_channels/catalog.rs)

**0670 · 管理员 / 渠道管理 / 按上游响应型号计费**（原生文本路径已接入，待验收）。活动渠道可通过原表单选择 response_model。已支持的 Messages 和 Responses 调用按实报用量比较受理报价与回包报价。管理员配置的价格、出站型号和上游回包型号分别保留。用户用量明细读取实际采用的价格及计费模式。

**0669 · 管理员 / 用量记录 / 上游响应型号**（已接入，待验收）。在已支持的原生 Messages 和 Responses 文本调用中，原用量页可读取上游响应声明的型号，并按其与出站型号是否一致筛选。缺少声明时保留空值。按回包型号取价仍在实施范围内。

**0668 · 管理员 / 渠道管理 / 按上游模型筛选与计费（原生文本路径已接入，待验收）**。管理员在原渠道表单选择 upstream 并启用「限制模型」后，原生 Messages、Token 计数和 Responses 在选号时检查各账号映射后的型号。已支持的付费文本调用按对应协议的计费字段取价。压缩调用可能按出站型号准入、按压缩前的型号扣费。

**0667 · 用户 Key / 原生 Responses 文本、用户与管理员用量 / 费用明细（实例报价已接入，待验收）**。已支持的型号在 HTTP 受理时保存报价，换号沿用首次读取的价格目录。WebSocket 每回合读取当时的价格。客户按分组、渠道或目录价计费；渠道选择独立账号成本时，按实际出站型号保存账号报价。价格调整后的历史账单、服务等级和缓存期限列入验收。

**0666 · 用户 Key / 原生 Haiku Messages、用户与管理员用量 / 费用明细（已接入实例价格，待验收）**。Haiku 4.5 文本请求在受理时读取实例目录。用户账单按来源分组、渠道或目录报价，管理员可按实际出站型号查看独立账号成本。分组及渠道表单未填写的单价、渠道区间空隙和建缓存期限均有对应的报价依据。刷新价格后，新请求读取新版目录；已受理的请求及历史详情使用回执中的费用依据。

**0665 · 管理员 / 渠道编辑 / 同步模型与默认价格（实例目录已接入，待验收）**。两个控件读取同一实例的当前目录。镜像更新或本地价格文件修改后，管理员下次打开或刷新对应控件时能读取新数据。仅有图片按张价格的条目可以进入型号列表，默认 Token 价另行查询。渠道表单已保存的数值仍由管理员编辑。

**0664 · 管理员 / 渠道编辑 / 默认价格自动填充（离线目录已接入，待验收）**。在空白价格卡添加第一个模型时，原编辑器读取每 Token 的默认输入、输出、缓存和图片单价，再换算为每百万 Token 展示。管理员可继续修改并保存。缺少有效一小时缓存档时接口返回 null。退役或未找到的型号返回 found=false。运行时价格镜像、实例覆盖及实际扣费对账仍在验收范围内。

**0663 · 渠道管理 / 同步模型列表、分组与渠道模型定价 / 自定义别名 Token 价（部分接入，待验收）**。原渠道编辑器可读取固定上游离线目录中所选平台的型号。原生 Responses 文本及 Haiku Messages 可为无全局基础价的自定义别名设置平坦 Token 单价或渠道区间价。未填的分项和区间空隙按该别名的基础价计算。运行时目录刷新、实例价格覆盖和全量型号报价继续在范围内。

**0662 · 渠道管理 / 按请求型号计费，用户 Key / 原生文本调用（部分接入，待验收）**。管理员可为活动渠道选择 requested。开启「限制模型」时，允许列表检查调度器收到的型号。已支持的 Responses 和 Haiku 文本调用可按请求型号查分组与渠道报价；OpenAI 命中分组或账号转发时按出站型号计费。目录外别名已接入显式按次报价，Token 单价和区间的完整目录回退仍待接入。

**0661 · 分组管理 / Haiku 模型定价、用户与管理员用量 / 计费模式（已接入，待验收）**。管理员可用原分组表单给原生 Haiku Messages 文本调用配置 Token 单价、推理强度倍率和按次价格。相同计价型号优先取来源分组的价格，再取渠道价。按次、图片或视频模式的价格卡用于该文本调用时，按一次计价，在用量筛选器中保留配置的模式。独立图片和视频生成入口仍各自列入验收。

**0660 · 渠道管理 / Haiku 文本客户价、用户与管理员用量 / 费用明细（已接入，待验收）**。原渠道表单的 Token 平坦价、上下文区间及按次价已接入支持的 Haiku Messages 调用。用量明细按受理时的价格拆分输入、输出、缓存读和缓存写；账号统计可独立采用目录价或客户倍率前费用。其他型号、分组自定义价格及其他计费型号来源继续在验收范围内。

**0659 · 渠道管理 / Anthropic 型号映射、用户 Key / Messages 与 Token 计数（部分接入，待验收）**。原渠道表单可发布 Anthropic 映射。两条接口在调度分组按渠道目标核对允许列表，再按调度请求型号选择账号。Messages 把来源分组的渠道目标交给账号映射，计数正文直接使用账号映射。付费调用当前覆盖已接入的 Haiku 目录价，渠道自定义客户价及其他型号仍待接入。

**0658 · 渠道管理 / OpenAI 模型映射，管理员用量 / 模型映射链（原生 Responses 文本已部分接入，待验收）**。原渠道表单可发布 OpenAI 平台的精确映射和尾部通配。HTTP 使用请求型号检查账号是否支持，再将渠道目标交给所选账号转发。WebSocket 首次用渠道目标选号，后续回合重新读取映射。管理员用量表可展示请求型号、渠道目标及实际出站型号。当前客户计费覆盖已接入的固定文本目录和默认计费来源；其他协议和来源仍在范围内。

**0657 · 渠道管理 / 限制模型（默认计费来源已接入，待验收）**。管理员可在原渠道表单为绑定的活动渠道启用「限制模型」。当前原生 Responses HTTP、WebSocket 首次选号、Anthropic Messages 与 count_tokens 按实际调度分组及平台检查模型价列表。支持精确名称和末尾通配。空列表限制全部模型，关闭开关或停用渠道后解除该渠道的限制。渠道映射及其他计费来源继续保留在范围内。

**0656 · 管理员 / 渠道管理 / 账号统计定价规则，用户与管理员用量 / 账号成本（已接入原生文本流程，待验收）**。渠道表单可对已绑定的活动渠道发布规则。已接入的 Responses 与 Haiku Messages 文本调用，按实际账号或所属分组、分组平台和出站模型匹配首条适用规则。统计档位的 Token 总量包含输出。管理员用量明细及账号额度使用相应的统计成本；用户扣费沿用客户报价。多模态、订阅网关及其他尚未接入的调用路径继续保留在范围内。

**0655 · 渠道管理 / Token 区间价，分组管理 / 长上下文，用户及管理员用量 / 费用明细（部分接入，待验收）**。原渠道表单的区间价已接入固定目录内的 OpenAI Responses 文本调用。分组开启长上下文时，普通输入加缓存读写决定整次请求的价格档；未匹配时取目录价。关闭时，各种输入长度均取起点最小的有效档位。用量明细按请求受理时的报价计算，账号统计选择客户价时也使用该报价。自定义账号统计规则仍待接入。

**0654 · 渠道管理 / 模型价格，用户 Key / Responses，用户和管理员用量 / 账号成本（部分接入，待验收）**。原渠道表单保存的 OpenAI 平坦 Token 价、分时倍率与按次价可应用到已绑定分组。相同计费模型同时命中分组价和渠道价时使用分组价。管理员可选择让账号成本采用客户倍率前价格；关闭时，已接入的文本模型按实际出站型号的目录价计算账号成本。原用量字段继续显示账号倍率后的费用。渠道 Token 区间价、自定义账号统计规则、模型限制和映射等仍待接入。

**0653 · 管理员 / 渠道管理（部分接入，待验收）**。原渠道列表、详情、新建、编辑和删除已接入 Rust。管理员可按状态或名称、描述检索渠道，将分组绑定到渠道，停用后保留绑定，清空绑定或删除渠道后释放分组。渠道名与分组归属冲突返回 409。模型价、映射、分时价、账号统计规则可在未绑定或已停用渠道上编辑；已启用且绑定分组的渠道目前只能使用已接入的基础配置。价格目录同步、默认报价、网关策略和用户侧可用渠道仍在范围内。

**0652 · 分组管理 / 模型定价，用户 Key / Responses，用户及管理员用量 / 计费模式（部分接入，待验收）**。原分组编辑器的推理倍率按最终出站强度生效。例如 GPT-5.3-Codex 的 max 计入 xhigh 档，分组强制降至 high 时使用 high 档。文本按次调用按实报上下文选价，一次请求可从用量筛选器的 per_request 模式找到；费用明细保留 Token 数量、请求强度和实际强度。原菜单、页面和控件沿用固定版，浏览器操作及扣费对账待验收。

**0651 · 分组管理 / 模型定价，用户 API Key / Responses，用户及管理员用量 / 费用明细（部分接入，待验收）**。管理员在原分组编辑器保存文本模型的输入、输出及缓存单价。Rust 按计费模型匹配价格，精确名称优先，其次使用首条匹配的前缀通配规则。显式零价可把一个分项设为免费。历史明细按请求受理时的单价展示。已接入固定文本目录的平坦 Token 卡；推理强度倍率、按次卡、渠道定价及页面操作验收仍待完成。

**0650 · 用户用量 / 费用明细，管理员用量 / Token 明细，用户 API Key / Responses 缓存写入（部分接入，待验收）**。原用量明细可读取缓存写入总量、30 分钟和 12 小时分项、写入费用，统计使用总写入量。未能核实期限的用量只显示写入总量。用户和全权限管理员沿用原用量字段，受限管理密钥沿用原字段范围。两种期限、数学边界、余额恢复与原页面提示仍待按角色验收。

**0649 · 用户 API Key / Responses，分组与账号设置 / 服务等级，用量明细 / 历史价格（部分接入，待验收）**。6.2 Sol/Astra 的 ultrafast 根据请求开始时间计价，HTTP 换号沿用本次时间，WebSocket 连接中的后续请求使用各自时间。启用分组与账号长上下文开关后，6.1 Sol/Terra 的 OAuth 母账号仍使用普通上下文价格。6.1 Sol 的超快等级另行计价。分组强制 ultrafast 适用于支持该等级的 WS 和已接入的 OAuth HTTP 透传流程。

**0648 · 账号管理与分组管理 / 长上下文计价，用户用量 / 费用明细（部分接入，待验收）**。原有长上下文开关参与五款文本模型的 Responses 计费。GPT-5.6 Sol、Terra、Luna 的目录输入上限为 1050000，GPT-6 Sol、Luna 为 922000，输出上限均为 128000。跨过 272000 输入阈值且开关生效时，用量明细按升档价格展示输入、缓存读取、输出以及长上下文标记。运行期恢复、开关组合和页面操作待 Docker 验收。

**0647 · 用户 API Key / Responses 文本调用，钱包 / 用量扣费（部分接入，待验收）**。普通、流式及压缩响应按实际出站模型校验用量。GPT-5 至 GPT-5.3-Codex/Spark 本轮纳入的型号支持最多 272000 个输入和 128000 个输出 token。对使用独立计费模型的请求，历史用量按已保存版本拆分普通输入、缓存读取及输出费用。原菜单和页面沿用固定版。模型目录仍有未覆盖项，真实并发恢复与重放待验收。

**0646 · 账号管理 / OpenAI 模型映射，用户 API Key / 普通 OAuth 的 Responses HTTP（部分接入，待验收）**。透传关闭的 OAuth 母账号可按已有映射把自定义模型名路由到已计价的 GPT-4.1、mini 或 nano。网关保留原请求模型，处理系统消息、工具调用和压缩请求，按最终发送的输出上限估算在途金额。原页及账号开关沿用固定版本。Codex 主力模型费率、受限客户端策略、普通 OAuth 的成功结算和完整会话行为仍待补齐或验收。

**0645 · 系统设置 / 网关 / OAuth 调度参考倍率（已接入，待验收）**。原页面使用必填数值控件。管理员接口可保存非负值、以 null 清空并读回设置；整页提交仍待接入其他网关字段。低倍率优先开启且高级调度关闭时，该值控制 OAuth 与 API Key 之间的成本排序。清空后 OAuth 使用账号设置中的倍率，用量账单与钱包仍按原有计费配置结算。

**0644 · 用户 API Key / Responses HTTP，账号管理 / OAuth 状态（部分接入，待验收）**。在已接入费率的文本请求中，开启透传的普通 OpenAI OAuth 母账号可进入选号。网关在预留前处理临期令牌、不可续期的过期令牌和 OAuth 专用 Fast 规则。同步、流式和压缩响应均需验证；普通非透传 OAuth、仅官方客户端账号、Spark 子账号及 WebSocket 待接入。

**0643 · 账号管理 / 创建 OpenAI 账号 / Codex 会话导入（已接入，待验收）**。原创建弹窗可提交会话文件、粘贴多行内容、指定名称与目标组、选择是否更新已有账号。后端返回每项的创建、更新、跳过或失败状态，以及定位到条目的警告。只有 access token 时采用令牌和手工设置中较早的到期时间；命中已有可续期账号时保留原刷新凭据及其调度到期设置。

**管理密钥 / 受限 Codex 会话导入（已接入，待验收）**。凭据、调度、创建、改组、网络设置与模型配置分别验权。受限导入使用显式分组，支持直连、指定、随机及最少绑定代理；逐条回执省略已有账号名称和凭据。页面、普通用户拒绝、受限调用方及同批部分失败仍需在 Docker 中验证。

**0642 · 账号管理 / OpenAI 浏览器授权与重新授权（待验收）**。原弹窗可从生成的授权 URL 读取 state，随后提交授权码、会话 ID 及可选代理。独立交换返回前端需要的令牌信息，重新授权弹窗可继续调用原有凭据更新接口。直接建号入口支持指定名称、分组、优先级和并发数，响应返回脱敏账号。两种操作共用一次性授权会话。

**0641 · 账号管理 / 创建 OpenAI 账号（待验收）**。原弹窗的刷新令牌验证和个人访问令牌（PAT）创建已接入。前者展示调用方本次交换获得的信息，之后由页面提交建号；后者在身份验证成功后直接建号，回显脱敏账号详情。创建弹窗的浏览器授权码流程以及 Codex 会话文件导入仍待接入。

**0640 · 账号管理 / 刷新已保存的 OpenAI 账号（待验收）**。原账号行、批量操作与 OpenAI 专用刷新接口已接入。普通 OAuth 账号可交换新令牌，只有 access token 的账号可补全订阅信息，显式 PAT 账号可重新校验身份。工作区的到期时间与个人套餐分别处理。setup-token、子账号、普通用户以及无效 PAT 的拒绝分支纳入契约。创建弹窗中的独立交换与 PAT 新建操作仍待接入。

**0639 · 系统设置 / 网关客户端限制，账号管理 / Codex 开关（待验收）**。管理接口已接入最低与最高版本、黑名单、白名单、App Server 开关及引擎指纹规则。空白指纹设置回显固定版的四条默认规则，显式空数组按原样回显。原账号编辑器可回显、保存 OAuth 和 setup-token 的两个客户端开关，批量编辑可写入相同字段。原网关标签页还会提交其他策略字段，整页保存和用户调用的运行时拦截均待验收。

**0638 · 账号管理 / 迁移绑定与计费探测，系统设置 / 探测间隔（待验收）**。用旧账号包绑定候选库中的来源账号后，管理员可从原账号页面查看旧探测结果、探测开关及倍率同步开关。后台沿用源站全局开关与间隔。管理员在探测期间修改账号或代理时，过期请求须放弃写入，重新探测才产生对应新配置的快照。

**0637 · 系统设置 / 低上游倍率优先，账号管理 / 计费探测（已接入，待验收）**。管理员可通过原设置接口读写低倍率优先开关。原生 Responses 新请求在可用的 OpenAI API Key 账号之间比较成本。近期探测成功的账号使用请求发生时的高峰或平峰倍率，快照失效时采用账号配置的倍率。压缩请求优先选确认支持压缩的账号。已有 WebSocket 连接在每一轮复核所绑定的账号。

**0636 · 分组管理、用户 API Key 和用量明细（已接入，待验收）**。OpenAI 分组及路由到 OpenAI API Key 账号的复合分组可强制原生 Responses 使用 priority。WebSocket 对上游指定的 GPT-6 系列拼写优先使用分组强制的 ultrafast。握手时读取管理员 Fast 规则，每个 response.create 帧按用户及实际出站模型执行。启用「免费快速」且最终发送 priority 时，用户钱包按标准费率扣款，用量明细保留 priority 的分项和账号成本。目前付费文本覆盖 GPT-4.1、mini、nano。

**系统设置 / 网关策略，用户 API Key / Responses HTTP，用量明细（0635，待验收）。** 管理员接口可读取和保存原网关设置表单的 OpenAI Fast 规则、适用用户和模型白名单。原生 HTTP 转发按 Key 的所有者、账号类型及映射后的模型选择规则。拒绝返回 403，过滤会移除等级，强制优先会改为 priority。已接入的 GPT-4.1、mini、nano 文本调用按最终出站等级预留和结算，用户及管理员的本地用量明细可展示等级和费用分项。整个网关标签页会提交其他字段，仍需补齐整页保存契约。

**用户 API Key、钱包与用量明细 / GPT-4.1 系列（0634，待验收）。** 已接入原生 OpenAI API Key 账号的 GPT-4.1、mini 和 nano 标准文本费率，含 2025-04-14 版本。同步、SSE、WebSocket 与压缩请求共用预留和结算。历史明细按本次回执的费率显示输入、输出与缓存读取费用。管理员配置压缩专用模型时，实际出站模型与计费模型分别保留。

**用户 API Key / OpenAI Responses HTTP（0633，待验收）。** 普通客户端可以使用旧字段 max_tokens 调用已接入的 GPT-4.1 mini，原生 max_output_tokens 优先。账号模型映射决定是否保留 text.verbosity。带空图片占位的文本消息可继续按文本处理。余额和用量页按实际返回的用量结算，重试单次扣费仍需验收。

**账号管理、代理管理与用户 API Key / Anthropic 请求（0632，待验收）。** 账号包用 `proxy_key` 关联的代理可用于 Messages 及 token 计数。管理员在原代理页更换口令后，下一次调用读取新配置。两种请求都支持账号配置的上游路径前缀。Cloudflare 账号 REST 地址的 Messages 请求省略 beta 查询，计数请求保留它。付费验收目前覆盖已接入费率的 Haiku 4.5。

**账号管理 / 绑定导入已删除的旧账号（0631，待验收）。** 从新候选库导入时，若备份中的账号已在源快照软删除，返回 409 并标明源账号已删除。原账号仅停调时仍可绑定并保留停调。ZIP 工具可显示这两类来源冲突的具体原因：源账号已删除、Ollama 用量绑定不一致。

**账号管理 / 从旧系统恢复 Ollama 用量配置（0630，待验收）。** 管理员绑定旧账号备份后，原账号面板可读取只读源库里的会话配置状态、组开关与用量快照。导入时核对账号来源、官方挂载、原始 API Key 和实际代理。普通 JSON 导入继续清除这三项受管字段。

**账号管理 / Ollama Cloud 自动刷新（0629，待验收）。** 全局和账号组都启用自动刷新且已配置会话时，后台按最近模型活动更新原账号面板。成功观测至少间隔 15 分钟。共享同一 API Key 的成员可贡献活动，开关保持用户原有设置。

**账号管理 / Ollama Cloud 手动刷新（0628，待验收）。** 管理员可在原账号行刷新套餐、5 小时与 7 天用量窗口、余额和各窗口的模型请求数。同一账号组共享观测；30 秒冷却期间重复刷新返回剩余秒数。会话过期时面板可显示本次错误及上次成功数据。后台自动刷新仍待接入。

**账号管理 / Ollama Cloud 用量面板（0627，待验收）。** 原账号列表和详情展示官方挂载账号的会话配置状态、自动刷新开关及最近用量。管理员可保存、替换和删除会话。使用相同 API Key 的六类官方挂载账号共享这些操作；开关初始关闭。手动刷新按钮及后台采集留待后续接入。

**系统设置 / Ollama Cloud 用量（0626，待验收）。** 原设置页可读取和保存 Ollama 的全局自动刷新开关、最长等待和防抖时间。默认关闭，最长等待 60 分钟，防抖 1 分钟。账号行配置会话、手动刷新及后台执行仍待接入。

**系统设置与账号管理 / OpenCode Go 后台刷新（0625，待验收）。** 全局开关和账号组开关都启用时，服务在启动和其后的每分钟检查到期订阅组。首次获取、模型使用后的更新、失败后的重试均在后台执行。最近一次观测继续通过原账号行展示。

**账号管理 / OpenCode Go 用量手动刷新（0624，待验收）。** 管理员可在原账号行刷新 5 小时、周和月用量。结果供相同订阅 Key 的账号查看。失败时保留上次成功的窗口与抓取时间，另外记录本次失败原因。同组 30 秒内重复手动刷新返回剩余秒数。

**账号管理 / OpenCode Go 用量列与自动刷新开关（0623，待验收）。** 原列表和详情按订阅 Key 展示最近用量快照，管理员可在账号行切换同组账号的自动刷新开关。Go 账号与使用官方 Go 基址的六类挂载平台可共享状态。Zen 与非官方挂载地址没有该用量列。手动刷新和后台采集待接入。

**系统设置 / OpenCode Go 用量（0622，待验收）。** 管理员可读取和保存全局刷新开关、最长等待与防抖分钟数。初始值为关闭、15 分钟和 1 分钟。账号行的用量展示、手动刷新及后台执行另行验收。

**账号管理 / OpenCode Go 和 Zen 连接测试（0621，待验收）。** 原弹窗可用自定义提示词测试映射后的模型。未选模型时使用 glm-5.3。后端按账号固定协议或有序规则选择 Chat Completions、Messages 或 Responses，收齐有效响应后按顺序展示文本。

**账号管理 / Antigravity API Key 连接测试（0620，待验收）。** 原弹窗按所选模型发起连接。以 gemini- 开头的模型走 Gemini，其他模型及空选择走 Claude Messages。Claude 请求使用账号的模型映射、认证方式和请求头设置，并把上游文本增量送回弹窗。

**账号管理 / Bedrock 编辑与连接测试（0619，待验收）。** 原编辑弹窗可以保存区域、模型映射、API Key 或 AWS 签名凭据。连接测试按映射和区域选择模型，展示非流式 Invoke 响应的首段文字。缺凭据时，弹窗在开始事件后显示相应错误。

**账号管理 / Anthropic API Key 与 Vertex 服务账号连接测试（0618，待验收）。** 在原弹窗选择模型后，直连 API Key 通过 Messages 请求，Vertex 通过服务账号签名换取令牌后调用模型所在区域。文字逐段显示。HTTP 403 更新账号错误状态并关闭调度，401 在弹窗内报错。后续成功测试可清除错误，调度开关仍由管理员控制。

**账号管理 / Vertex AI 服务账号编辑及 Gemini 连接测试（0617，待验收）。** 原编辑器读取认证模式、项目、服务账号邮箱、区域和模型映射，可以更换 Vertex API Key。服务账号 JSON 通过存在性标记展示。Gemini 连接弹窗可按绑定代理发送文本或图像请求，无项目的 API Key 使用 Express 端点。Anthropic Vertex 的模型连接测试仍待接入。

**账号管理 / Gemini OAuth 连接测试（0616，待验收）。** 管理员从原弹窗测试 AI Studio 或带项目的 Code Assist 账号。接近过期时尝试刷新，启用项目自动发现的已有凭据可以补充项目和层级。文本和图像沿用 Gemini 流式预览。

**账号管理 / TypeSafe 连接测试（0615，待验收）。** 从原弹窗调用 System One，固定使用 jev-latest。上游返回成功的 JSON 对象时展示最多 2000 字节的原文预览，保留空白和完整字符。401、403 进入原账号错误状态；管理员可通过后续成功测试触发恢复。

**账号管理 / Gemini API Key 连接测试（0614，待验收）。** 原弹窗支持 AI Studio 文本和图像模型，依次展示模型返回的文字和内嵌图片。Antigravity API Key 选择 gemini- 开头的模型时复用原生 Gemini 流程。带布尔 synthetic_ui_test 标记的专用测试账号在本地返回上游规定的演示事件。

**账号管理 / OpenAI API Key 图像连接测试（0613，待验收）。** 从原模型选择器选择映射到 gpt-image 的模型，弹窗显示上游修订的提示词和 PNG 预览。单账号和批量编辑可保存图像尺寸档位，测试使用最低允许档位，三档全选或未配置时由上游选择。

**账号管理 / 连接测试 / 普通文本（0612，待验收）。** OpenAI API Key 的连接弹窗可发送自定义提示词，按手动协议设置或已有探测结论选择 Responses 和 Chat Completions，逐段显示文字。上游提前断开时弹窗显示错误。普通文本测试沿用现有账号恢复流程，压缩能力单独记录。

**账号管理 / 连接测试 / OpenAI API Key 压缩能力（0611，待验收）。** 管理员可从原弹窗发起 v2 压缩探测。探测按普通模型映射发送，编辑器可读取最近探测时间和已判定的支持状态。遇到限流或鉴权失败时更新相应账号状态。普通文本、图像、OAuth 和其他平台的连接测试仍在范围内。

**账号管理 / 批量编辑、用户及管理员用量 / 旧式 Responses 压缩（0610，待验收）。** 原批量编辑控件可保存账号的压缩模式和专用模型映射。已接入费率的 OpenAI API Key 调用按这些设置选择账号。用户历史显示规范化的入站端点，管理员的路径统计可区分显式压缩、嵌套子路径和从普通入口提升的请求。账号编辑器可显示旧数据中有效的最近压缩探测时间；通过连接测试弹窗主动刷新该状态仍待接入。

**用户用量、管理员用量 / 原生压缩筛选（0609，待验收）。** 已接入费率的 OpenAI API Key 文本流可在原 Responses 入口提交 `compaction_trigger`。两个用量列表的压缩筛选及用户详情读取同一笔消费的标记。仅携带历史压缩项的请求沿用普通流分类。旧式 compact 转发仍待实现。

**账号管理 / 自定义上游地址、API Key / Responses 文本调用（0608，待验收）。** 从旧账号包导入的 OpenAI API Key 可使用保存的路径前缀、版本段及租户查询参数。账号能力探测和原生 HTTP 文本调用共用端点拼接规则。部署可固定目标源，也可通过旧配置中的主机白名单管理自定义地址。

**账号管理 / 数据导入、代理管理 / 修改口令、用户用量 / Responses（0607，待验收）。** 旧账号包通过 `proxy_key` 关联的代理可用于已接入的 OpenAI API Key 原生 HTTP 文本调用。账号所属分组、部署目标源和费率仍参与准入。管理员修改代理口令后，下一次请求读取新配置。同步请求收到互相矛盾的终帧类型和响应状态时返回 502，保留回执供对账。

**用户用量 / 流式 Responses（0606，待验收）。** 直连 OpenAI API Key 的原生文本流在上游终帧输出为空时，用之前的文本、推理摘要和工具参数补全输出。缺失创建时间的响应对象沿用本次流的时间。流式用量仍根据上游报告的计数登记。

**用户用量 / 同步 Responses（0605，待验收）。** 直连 OpenAI API Key 的同步文本请求可从上游 SSE 终帧取得 JSON。终帧输出为空时，从已发送的输出项或增量还原内容。用量按同步请求展示，带有效用量的失败归本次实际账号，缺少终帧的截断响应保留原回执供对账。

**用户用量 / Responses 流式请求、账号管理 / 超时处理（0604，待验收）。** 直连 OpenAI API Key 在返回首个有效输出前可以切换账号。客户端先收到心跳时也可继续等待，失败账号的占位帧和响应头留在服务端。首次有效输出后，已报告的有效终帧用量归本次实际账号。管理员保存的流超时处理规则也用于原生 HTTP SSE。

**系统设置 / 网关转发、用户用量 / 首 Token 耗时（0603，待验收）。** 原生 Responses HTTP 流式请求读取设置页的统计口径。默认从首次可见内容开始计时，包含文本、工具参数及只在完成帧中返回的内容。旧语义口径可从更早的事件开始计时。此前保存的耗时继续展示原值。

**API Key / 原生 Responses 请求与用量（0602，待验收）。** 直连 OpenAI API Key 支持上游明确拒绝特定字段后的修正。调用中有工具历史时只删除被点名的工具项命名空间；上游拒绝输出上限时先调整余额预留。再次提交相同会话历史时，先剥离已确认失效的加密推理或压缩内容。重试共用本次请求的计费回执。

**账号管理 / OpenAI 模型调度（0601，待验收）。** 直连 API Key 的同一个目标模型遇到连续短时失败后，第二次冷却 10 秒，第三次及以后冷却 45 秒。其他模型仍可用。账号详情可读取 Codex 窗口快照，编辑时保留较新的服务端观测。原生 Responses HTTP 和已接入的 WebSocket 入口共用此状态。永久错误、管理员临时规则及额度限制继续在账号详情中按各自的恢复条件展示。

**账号管理 / 模型停调、错误恢复与限流（0600，待验收）。** 直连 OpenAI API Key 的 Responses HTTP 入口将明确的模型不存在记录到账号详情；相同账号的其他模型可继续使用。普通 403 按凭据累计，前两次暂停十分钟，第三次将账号置为错误并关闭调度。HTML 和 Cloudflare 1010 拒绝跳过计数。原管理控件可清除停调或错误；重新启用调度沿用已有开关。429 更新适用的用量窗口和限流截止时间。

**账号管理 / OpenAI API Key、系统设置 / 过载冷却、用户用量 / 流式消费（0599，待验收）。** 原生 Responses HTTP 文本请求收到可切换的 HTTP 拒绝时，可以使用同组其他可调度账号；成功用量归最终账号。普通账号的 529 读取管理员设置的冷却时间，容量降载按请求重试。确定性 400 可返回字段路径和错误码。

**用户用量 / 消费记录、账号管理 / OpenAI API Key（0598，待验收）。** 原生 Responses HTTP 文本调用已接入直连 API Key 账号与 GPT‑4.1‑mini 费率。同步和 SSE 分别进入原消费记录的同步、流式筛选；管理员可按账号配置的响应头查看上游请求编号。HTTP 使用三个原入口，账号无需启用 WebSocket。其他账号类型、模型计费、协议转换和 compact 子路径仍在重构范围。

**账号管理 / 池模式、用户用量 / Anthropic Messages（0597，待验收）。** 普通 API Key 和透传账号收到可切换的 HTTP 拒绝时，会按本次请求的剩余预算重选。启用池模式后，账号编辑器中保存的重试次数和状态码列表参与调度。可调度账号耗尽且最后一次上游返回 503 时，等待两秒再按当前账号状态选号。成功请求沿用原回执；最终拒绝释放占位。

**用户用量 / 消费记录、账号管理 / 原生 Anthropic Messages（0596，待验收）。** 普通付费流在首次输出前收到上游命名错误事件时，可切换到同组调度规则允许的其他账号。心跳也算已输出。成功换号的请求沿用原请求编号，用量记录归最终账号。部署可分别限制 SSE 单行字节、单事件字节、单事件行数和队列字节。

**用户用量 / 消费记录与错误请求、运维监控 / 网关错误（0595，待验收）。** 付费 Anthropic Messages 流中途断开、空闲超时或缺少结束帧时，用量历史按上游已经报告的输入、输出和缓存计数结算。普通模式的首帧过载与已有输出后的上游拒绝分别产生 HTTP 错误和流内错误。后者的运维记录保留实际客户端状态及上游语义状态。计数为零的正常结束流保留零费用记录。

**运维监控 / 错误过滤与用户用量 / 错误请求（0594，待验收）。** 管理员修改监控总开关及高级错误过滤设置后，原生 Messages、token 计数和已识别的付费 Responses WebSocket 错误记录按当前设置写入。默认忽略计数失败；关闭这项过滤后记录带计数标记，用户列表仍排除计数，按 ID 查看详情时检查归属和用户查看开关。关闭监控保留已有历史。付费 Messages 成功重试后另记一次运维事件，保存最终响应状态和最后一次上游拒绝状态。用户的错误列表按最终状态筛选。

**运维监控 / 设置、账号管理 / OpenAI 用量暂停（0593，待验收）。** 原设置页可保存实时监控开关、查询模式和采集间隔。其高级弹窗并发读写告警运行参数、通知邮件、高级设置和指标阈值。账号编辑器可设置 5 小时及 7 天的用量比例，也可逐窗口豁免。普通 Codex 远程清单和原生 Responses WebSocket 选号使用这些设置。告警求值、通知投递、指标采集及保留清理的实际运行仍在验收范围。

**账号管理 / 自动停调阈值（0592，待验收）。** 原生 Anthropic Messages 和 token 计数根据实际调度组读取账号阈值。Claude Code 专用组发生回退时检查目标组；允许无分组的 Key 仅检查未绑定分组的账号。账号详情沿用现有冷却原因及恢复时间。原生 Responses WebSocket 的预热和付费文本入口已接入 OpenAI 窗口判断，付费请求在上游握手后再次检查。

**系统设置 / 访问控制、账号管理 / 自动停调阈值（0591，待验收）。** 原设置页面显示 OpenAI、Anthropic、Grok、Kimi、智谱和 MiniMax 六个平台；固定上游的管理 API 还接受 OpenCode Go。管理员提交整张阈值表，可在普通 OpenAI、Anthropic 和 Grok 账号编辑器读取或清除单账号覆盖。普通 Codex 清单选号按 OpenAI 用量快照停调账号，账号详情显示触发窗口、使用百分比、阈值和恢复时间。固定名单沿用其独立资格规则。其他平台和转发入口的运行时停调仍待接入。

**账号管理 / OpenAI OAuth 与 Spark 影子账号的 Codex 清单（0590，待验收）。** 普通 Bearer OAuth 账号已接入固定名单与普通选号。清单每次向上游读取，保留原生模型字段；普通单账号响应在无需过滤时保留原始字节。影子使用自己的代理和母账号的授权；收到 401 后，账号管理中的冷却或错误状态归凭据持有者。Agent Identity 与真实客户端联调仍待完成。

**API Key / 普通账号的 Codex 模型清单（0589，待验收）。** 单 OpenAI 组没有本地模型清单时，可按账号优先级和最近使用时间选取自定义 API Key 上游。固定账号全部失败且管理员允许回退时，重新从当前组内候选开始选择。普通路径展示首个成功账号的模型，保留上游顺序和重复项。OAuth、影子账号和部分高级调度策略仍待接入。

**API Key / 固定账号的远程 Codex 模型清单（0588，待验收）。** 单 OpenAI 分组未命中本地配置模型时，可用已固定的自定义 API Key 账号读取上游清单。保留第一个成功账号的顶层字段，按固定顺序合并，同名模型采用最先出现的描述。部分失败仍展示成功账号的结果。模型筛选和 ETag 作用于合并后的客户端清单。OAuth、混合凭据固定组和普通调度仍待接入。

**API Key / 混合 GPT 模型清单（0587，待验收）。** 管理员配置的 GPT 公开别名可与已发布的型号同时出现在 Codex 选择器。未收录的 GPT 文本型号也可生成描述。GPT‑5.6 日期别名、Sol/Luna 的提供商前缀和自定义后缀按固定上游确定窗口、推理档位和服务层级；客户端继续使用原公开 ID。

**API Key / 组合分组的 Codex 选择器（0586，待验收）。** 公开模型沿用分组自定义清单。已启用的 Responses 或通用路由决定描述及账号能力来源；仅命中其他端点的模型保留公开描述。跨平台归属冲突时按上游限制推理选项与输入类型。路由到专用媒体模型的别名从文本选择器中移除。

**API Key / 单平台 Codex 模型清单（0585，待验收）。** 接入 Gemini、Antigravity、Kimi、智谱、DeepSeek、MiniMax 和 OpenCode Go。没有账号映射时，DeepSeek 按 Pro、Flash 顺序展示，MiniMax 按 M3、M2.7、M2.5 顺序展示。OpenCode Go 展示可调度账号的公开别名，使用公开模型的基础描述。

**API Key / 多组 Codex 选择器（0584，待验收）。** 多个有效分组的 Key 按主组和后续绑定顺序合并公开模型，同名只展示一次，主组转发规则可隐藏次组模型。每组自定义清单、自动模型显式选择及专用媒体过滤参与合并。OpenAI 固定上游默认目录中的 GPT‑5.2、5.3 Codex Spark、5.6、6 及其已发布文本型号可生成选择器描述。

**API Key / Anthropic 与 Grok 分组的 Codex 模型选择器（0583，待验收）。** 单组 Key 的 Codex 客户端可以按原入口读取分组默认模型、账号映射及自定义清单。Claude 短名、Haiku 上下文和各家族推理档位按固定上游生成。Grok Build 别名与 Grok 4.6 的上下文和推理选项分别处理；媒体生成模型从选择器过滤，文本模型的图片输入能力按候选账号共同支持情况生成。

**分组管理 / Codex 选择器的共享别名（0582，待验收）。** 单 OpenAI 组的多个账号可以把一个公开名映射到不同目标。快照齐全时按目标能力交集显示；显式映射冲突且缺快照时，普通自定义别名只显示文本输入、空推理档位。已接入普通自定义描述、DeepSeek 和 GPT‑6.2 Sol/Astra 的基础描述。公开别名及组筛选继续生效。

**分组管理 / Codex 清单的模型名称变体与通配规则（0581，待验收）。** 单 OpenAI 组内置的 GPT‑6.1 Sol、Terra 描述支持固定上游识别的提供商前缀及后缀。客户端仍看到公开名称。自定义清单从通配规则选出具体模型时，只合并可服务该名称的账号，各账号使用自己实际映射的名称查询同步快照。

**分组管理 / Codex 清单同步能力（0580，待验收）。** 单 OpenAI 组的 Sol、Terra 映射可读取账号已同步的模型元数据，按候选账号合并上下文窗口、推理档位、输入类型和工具能力。公开别名优先显示自己的名称。某个候选缺少快照时保留内置模型描述，并按候选共同声明处理工具字段。

**分组管理 / Codex 选择器中的模型别名（0579，待验收）。** 单 OpenAI 组显式映射到 gpt-6.1-sol、gpt-6.1-terra 且没有匹配的同步能力记录时，客户端可读取内置模型描述。公开别名保留自己的名称，映射到专用媒体模型的条目从清单排除。固定账号远程获取仍待接入。

**分组管理 / OpenAI 分组 Codex 清单（0578，待验收）。** 显式映射优先于固定名单。可调度账号的显式模型全部被选择范围、转发或媒体规则过滤时，选择器收到空清单并支持条件请求。固定账号已失效且禁止回退、允许回退但普通池为空，两种情况返回各自的上游错误说明。含可见模型的描述生成和远程清单获取仍在范围内。

**API Key / 客户端模型选择器（0577，待验收）。** 普通客户端可通过 `/models`、`/v1/models` 读取绑定分组的模型。分组管理的自定义列表顺序和模型转发隐藏规则参与生成。纯 TypeSafe 分组的 Codex 选择器按上游返回空清单，普通列表仍能显示 jev-latest。其他平台的 Codex 清单仍在开发。

**分组管理 / Codex 模型清单固定账号（0576，待验收）。** 管理页面回读清单时将已验证来源且仍在组内的旧账号引用显示为本地 ID。关闭状态下保留的账号列表也参与解析。显式保存启用清单时继续校验账号平台、状态和组成员关系。

**分组管理 / 迁移账号的模型路由（0575，待验收）。** 通过来源校验导入的组内账号可在原模型路由规则中按本地 ID 显示并参与优先选号。普通备份导入没有旧 UUID 绑定时，保留原引用供管理员核对。规则顺序和空列表均保留。

**账号管理 / 最近使用时间与计数请求（0574，待验收）。** count_tokens 的同优先级候选按账号页已有最近使用时间选择，空值优先。该辅助请求沿用非计费路径。

**账号管理 / 会话窗口与调度（0573，待验收）。** 付费 Anthropic Messages 的普通候选可按部署配置优先使用即将重置的账号窗口。使用账号页所读的同一窗口数据，空值及已过期窗口在此项排序中并列。

**账号管理 / 负载因子（0572，待验收）。** 付费 Anthropic Messages 调度读取既有 load_factor 与最近使用时间。账号的负载因子影响同优先级候选的分配，最终准入仍检查并发上限。count_tokens 继续使用独立的选号排序。

**模型路由 / 账号并发上限（0571，待验收）。** 优先账号满载时，付费 Messages 可选择同组其他有空位且支持该模型的账号；count_tokens 仍可使用满载账号。用户级并发、余额及最终账号并发继续在付费准入事务中检查。

**分组管理 / 模型路由优先账号（0570，待验收）。** 编辑启用模型路由后，已接入的 Anthropic 直连网关优先检查规则名单内的组成员；列表为空或没有合格成员时继续检查其他候选账号。普通回退使用目标组的规则和选号模型。

**分组管理 / 无效请求回退组（0569，待功能验收）。** 保留固定上游的目标选择、写入校验及回读。已配置该字段的分组可使用原生付费 Messages。供应商的普通 400 继续沿当前请求错误路径处理。

**账号管理 / 回退组账号模型映射（0568，待验收）。** Anthropic 付费 Messages 可以使用仅在组合回退组账号上声明的精确别名，映射到已接入费率的 Haiku。个人用量与按请求模型汇总的仪表板使用客户端别名。

**分组管理 / Anthropic 原组回退至组合组（0567，待验收）。** 普通客户端可按组合目标组的 any 路由选择 Anthropic 账号。Messages 与 count_tokens 转发时使用请求模型及所选账号映射；额度与账单继续归原组。

**分组管理 / 组合组普通回退（0566，待验收）。** 已解析到 Anthropic 的组合组可用普通回退组提供账号。支持 Anthropic 和组合目标组。已识别的 CLI 继续使用原组，Messages 和 count_tokens 均在原组检查额度。

**分组管理 / Claude Code 专属及普通回退（0565，待验收）。** Anthropic 直连组的 CLI 请求留在原组，普通请求按已保存的回退组选号。未指定目标、循环引用或无可用目标时返回调度错误。组合组的已识别 CLI 可以使用已接入的 Anthropic 路由。

**账号管理 / 拦截预热请求（0564，待功能验收）。** 直接调度的 Anthropic API Key 账号读取原 credentials.intercept_warmup_requests 布尔开关。开启后可在网关本地响应特定标题提示、Warmup、建议模式及 Claude Code 的 Haiku 单 token 探测，支持普通与流式返回。

**用量记录 / Anthropic Messages（0563，待功能验收）。** 已接入的 Haiku 路径保留客户端传给上游的 effort 原值，在用量记录中以小写显示 low、medium、high、xhigh 或 max。单独打开 thinking 时省略强度字段。个人与完整管理员用量读取同一回执。

**用量记录 / Responses WebSocket 推理强度（0562，待功能验收）。** 个人及完整管理员用量查询从原生回执读取请求与有效强度，缺失字段从 JSON 省略。受限管理员视图沿用原有字段范围。账号覆盖前的请求强度无法识别时，按固定上游以有效强度补记。

**账号管理 / 模型推理强度与付费 Responses WebSocket（0561，待验收）。** 网关按本轮模型选择账号配置的精确或最长前缀规则，补入或替换嵌套 reasoning.effort。分组的映射及上限随后生效。

**分组管理 / 推理强度与付费 Responses WebSocket（0560，待功能验收）。** 支持对显式 reasoning.effort 与 reasoning_effort 应用分组策略。精确模型优先于前后缀，再按匹配长度和配置顺序选择规则，最后才使用通用规则。用量记录的强度字段另行实施。

**分组管理 / 推理强度校验提示（0559，待功能验收）。** 强度上限和超限动作错误可显示输入值与允许值。无效映射可显示规则序号、匹配类型或重复的来源与模型范围。

**分组管理 / 推理强度（0558，待验收）。** 创建及编辑 OpenAI、组合分组可保存强度上限、超限动作和最多 64 条有序映射。模型范围支持精确、前缀、后缀匹配，未指定模型表示通用规则。分组复制与编辑共用规范化代码。

**分组管理 / 回退分组（0557，待验收）。** 创建和编辑可设置普通回退与无效请求回退。普通回退检查路径循环及直接目标的 Claude Code 专属限制；无效请求回退要求来源和目标均为 Anthropic 非订阅分组，并限制为一跳。

**分组管理 / 视频模型分辨率价格（0556，待验收）。** 管理员可在原编辑页更新或清空按模型及分辨率配置的每秒价格。支持 480p、720p、1080p 和对应别名，零价可以显式保存。视频调用及扣费按独立流程验收。

**分组管理 / 翻译（0555，待功能验收）。** 管理员可在原分组编辑页保存名称及描述的多语言版本。保存时规范语言标签、修剪译文空白，删除名称和描述均为空的语言。语言标签重复、无效或名称超过 100 个字符时整次保存失败。

**分组管理 / OpenAI 调度配置（0554，待验收）。** 分组编辑可保存 Messages 调度、Live、CCS Codex WebSocket 开关、默认模型和 Messages 模型映射。OpenAI 与组合分组均可保存 Fast、Ultrafast 和免费 Fast 设置。各入口的运行时行为另行验收。

**账号管理 / OpenAI 模型转发（0553，待验收）。** 单账号创建、编辑、批量更新和备份导入支持 model_forwarding。管理员账号详情可回读规则。批量设置转发可独立于 model_mapping 和推理力度配置提交，空对象清空转发规则。

**账号管理 / 数据导入与 Responses WebSocket（0552，待验收）。** 导入的 OpenAI API Key 账号可用 model_forwarding 为付费文本请求设置模型别名。账号级转发命中后优先于旧 model_mapping，目标仅改写一次。请求、发送和回执模型继续分别保存在用量记录中。

**分组管理 / 模型转发与 Responses WebSocket 用量（0551，待功能验收）。** 支持在文本请求中按分组规则改写模型，再使用组合路由和账号映射。命中分组转发时，含模型字段的响应事件回显客户端请求名，个人用量保留本轮来源名，账本保存实际发送及回执模型。

**分组管理 / 模型转发与 Anthropic 用量（0550，待功能验收）。** 消息及 Token 计数入口支持先按分组精确匹配或最长前缀改写模型，再执行组合路由和账号模型映射。付费消息的用量记录保留转发前的客户端名称。Responses WebSocket 的分组转发仍待接入。

**分组管理 / 模型转发（0549，待功能验收）。** 原编辑页提交的 model_forwarding 已接入分组写入。保存可新增和替换规则，删除全部行后保存清空规则。后端校验目标模型、通配符位置和去掉两端空白后的重复来源。各网关协议实际发送与计费另行验收。

**系统设置 / 网关与个人、管理员用量记录（0548，待功能验收）。** 付费 Responses WebSocket 的文本请求按连接使用当前首 token 模式。visible 识别可见文本或非空拒绝增量，semantic 也识别空增量与结构性输出事件。持有有效终态计量回执时，用量记录写入本轮时延或 null，两处用量查询读取相同数据。

**系统设置 / 网关 / OpenAI 首 token 计时模式（0547，待功能验收）。** 管理设置接口支持 openai_ttft_mode。visible 为默认值，semantic 为另一可选值。读取旧值及保存时兼容两端空白和大小写。流式请求对 first_token_ms 的实际计量另行核对。

**账号管理 / 自定义错误码停调（0546，待功能验收）。** 自定义错误码开启时，命中普通错误码会将直接调度的 Anthropic API Key 账号更新为 error 并关闭调度。空列表按全部状态码处理；429、529 等有专门处理分支的错误继续按相应策略处理。账号详情显示状态码与固定原因。

**账号管理 / 自定义错误码与消息重试（0545，待功能验收）。** 直接调度的 Anthropic API Key 账号可使用已有自定义错误码配置。开启且列表非空时，付费消息对列表外的大于 400 的 HTTP 错误在同一账号上退避重试；账号冷却也遵循该列表。普通及透传账号共用此策略。

**网关 / 付费消息 thinking 预算整流（0544，待功能验收）。** 普通 Haiku 账号在签名整流未命中、预算整流开启且上游 400 明确报告最低预算或 Baseten 最终回答预留限制时，可以在十秒窗口内以预算 32000 重试一次。adaptive 模式跳过调整。

**网关 / 付费消息工具签名重试（0543，待功能验收）。** 普通 Haiku 账号在首次签名重试后再次返回 400 时，只有签名规则命中且错误消息指向工具调用或结果，才会把历史工具块转为文本，向同一账号发送最后一次请求。工具名称、调用 ID、输入、结果和错误标记保留在文本中。

**网关 / Haiku 付费消息签名重试（0542，待功能验收）。** 普通账号启用 API Key 签名整流后，在首个上游 400 命中规则且发送开始后未满十秒时，消息入口移除顶层 thinking，将历史思考文本转成普通文本，再向同一账号发起请求。重试沿用首次登记的计费回执和最大输出数。

**网关 / Haiku 4.5 付费消息（0541，待功能验收）。** 请求可携带 thinking 模式和助手历史中的 thinking、redacted_thinking 块。普通账号首发时仅在 thinking 开启或自适应时保留签名非空的助手思考块，透传账号沿用传入的思考块。计费使用上游报告的输入和输出 token 数。

**请求整流器 / 签名错误与 token 计数（0540，待功能验收）。** 原设置页可读写整流总开关、Thinking 签名和预算子开关、API Key 签名开关与自定义关键词。普通 API Key 账号的计数请求在总开关和 API Key 开关均启用、映射后的模型属于 Claude 系列且上游返回匹配的 400 时，调整历史消息并重试一次。API Key 子开关默认关闭。

**网关 / token 计数（0539，待功能验收）。** 普通账号收到上游 404 时返回通用上游错误。透传账号收到明确指向 count_tokens 端点缺失的 404 时返回 not_found_error，供客户端回退到本地估算。其他 404 使用通用错误。

**账号管理 / 历史错误透传规则（0538）。** 旧库导入保留规则配置、创建时间与更新时间，网关已停用规则匹配。

**网关 / Anthropic 请求被上游拒绝（0536，待功能验收）。** 消息请求收到上游 400 且客户端尚未收到 SSE 首帧时，普通与透传账号共用正文返回逻辑。符合读取与凭据检查条件的正文原样返回；用量错误详情仅保留可公开的错误分类。

**网关 / Anthropic 消息错误（0535，待功能验收）。** 上游认证失败和无权访问对客户端返回 502，限流返回 429，过载返回 503。用量错误历史分别保存客户端和上游状态码，详情仅记录可公开的上游错误类型。

**网关 / 延迟加载工具的缓存标记（0534，待功能验收）。** Anthropic 消息和计数请求在普通、透传模式下都处理工具列表。工具顶层或 custom 内的 defer_loading 为布尔 true 时移除该工具顶层的 cache_control；其余字段按原结构转发。

**网关 / 消息与 token 计数（0533，待功能验收）。** 普通与透传消息转发时清理内容数组里文本为空字符串的块，包含工具结果的嵌套内容。普通计数请求采用相同处理；透传计数保留这些块。只含空格的文本、字符串形式的工具结果及图片保持原顺序。

**网关 / Haiku 图片输入（0532，待功能验收）。** 用户消息与客户端工具结果可携带图片。支持 PNG、JPEG、GIF、WebP 的 Base64 来源，以及 URL 来源；文字与图片按请求中的顺序转发。用量历史沿用上游回执里的输入和输出 token 数。

**网关 / Anthropic 客户端工具（0531，待功能验收）。** 已接入 Haiku 4.5 的自定义工具声明与 tool_choice。客户端收到 tool_use 后可在下一轮提交调用历史和文本 tool_result。模型返回的调用参数由客户端处理，两轮请求各自使用已验证的上游 token 计数结算。

**网关 / Claude Code 文本消息（0530，待功能验收）。** Haiku 4.5 文本消息校验可接受 metadata 和 claude-code-20250219 Beta 标记。普通账号先执行配置的 Beta 策略，透传账号沿用现有头部转发规则；版本限制在账号选择前执行。

**系统设置 / 网关 / Claude Code 版本限制（0529，待功能验收）。** 消息入口对识别出的 CLI 请求读取管理员保存的版本上下限，在账号调度和计费登记前返回越界错误。计数入口跳过此检查。普通 CLI 消息与单 token 探测请求分别按固定上游识别。

**账号管理与代理管理 / 备份导入（0528，待功能验收）。** 两个入口共用的备份解析支持包头类型和版本为 null，以及代理字符串、端口与预警天数为 null。代理缺协议、缺主机、无效端口分别标明所在行；账号导入继续按代理引用核对关联。proxies 和 accounts 必须是数组，可为空数组。

**账号管理 / 备份导入（0527，待功能验收）。** 导入旧账号行时，缺失或显式 null 的并发数、优先级按固定上游的零值解析，再执行平台规则。名称、平台、类型或凭据缺失会返回具体字段错误；并发、优先级或倍率为负时分别提示对应字段。错误位置沿用输入行号。

**系统设置 / 网关 / Grok（0525，待功能验收）。** 接入默认文本模型、跨客户端映射和默认服务地址模式的管理读写。默认值分别为 `grok-4.5`、开启和 `cli`。旧库的 false、0、off、disabled 忽略首尾空白和大小写后均关闭映射。实际转发选用的模型和地址仍待验收。

**系统设置 / 网关 / 模型兜底（0524，待功能验收）。** 管理接口已接入总开关、Anthropic 和 OpenAI 模型名。缺省关闭；旧库值精确为 `true` 时启用。空名称读回对应平台的上游默认值，非空名称按原文返回。整组网关设置保存及模型回退调用仍待验收。

**系统设置 / 网关 / Claude Code 客户端版本（0523，待功能验收）。** 管理接口可读写最低及最高版本。空串可清除限制，非空须为三段十进制数字；同次提交两端时校验上下限。原页面保存会发送 gateway 分区整组字段，尚未接入的字段会导致请求失败。请求时识别客户端并执行版本限制仍待实现。

**系统设置 / 网关转发 / Anthropic 缓存 TTL 注入（0522，待功能验收）。** 管理接口支持原开关的读取、保存与变更审计。默认关闭，旧库仅精确值 `true` 表示开启。固定上游把请求注入及按 TTL 调整计费限定在 Anthropic OAuth 和 Setup Token 账号；这两类账号的运行时调度仍待接入。

**网关与用量历史 / Anthropic 扩展事件（0521，待功能验收）。** 普通和透传模式均转发未知事件与非 JSON 文本。普通模式忽略扩展事件中的计数。透传模式可以从扩展事件读取 5 分钟、1 小时缓存创建明细，并在尚无缓存读取计数时采用 cached_tokens。扩展事件的输出计数不会覆盖 message_delta 用量。

**网关与用量历史 / 结束事件之后的响应（0520，待功能验收）。** 网关发送结束标记后继续转发后续完整事件。收到 EOF 后按最后校验的累计用量结算；已收到有效结束标记后发生传输读取错误时，按已接收的完整事件结算。业务错误使该流失去结算资格。客户端正常读完响应体时结算已提交。

**网关与用量历史 / Anthropic 流结束判定（0519，待功能验收）。** 已接入 JSON 结束事件和 `[DONE]`。透传还识别仅有事件名的 `message_stop` 和 EOF 前缺少空行的结束帧。流内收到错误、缺少开始消息或缺少结束标记时不进入结算。

**网关 / Claude Code 流式心跳（0518，待功能验收）。** 普通 Anthropic 消息请求识别入站 claude-cli 版本。自 2.1.193 起，文本、思考和工具输入块处于活动状态时，空闲心跳使用相同索引和类型的空增量。其他时段及透传模式使用 ping。

**系统设置与账号管理 / 流超时处置（0517，待功能验收）。** 直连 Anthropic 文本流在客户端仍连接且上游数据间隔超时时读取当前设置。启用处置后按账号累计，达到阈值时写入临时不可调度期限或错误状态与原因，并清除本轮计数。后续调度使用账号的新状态。

**网关 / 流式消息时限及心跳（0516，待功能验收）。** Anthropic 直连文本流分别读取等待响应头、流数据间隔和空闲心跳的部署配置。普通模式遇到上游空闲超时时返回 stream_timeout 事件，透传模式结束未完成的流。下游心跳不会延长上游的数据期限。

**网关与用量历史 / Haiku 4.5 流式文本（0515，待功能验收）。** 直连 Anthropic API Key 普通和透传消息请求可使用 stream=true。网关逐事件传输，累计用量进入现有结算事务，收到 message_stop 后完成结算再返回结束事件。历史记录区分 stream、sync 和 ws_v2，并保存 message_start 到达时的耗时。

**系统设置 / 流超时处理（0514，待功能验收）。** 原设置页可保存处理开关、动作、累计次数、统计窗口及临时不可调度时长。默认关闭，预设在十分钟内累计三次超时后暂停账号五分钟。实际流检测、计数和账号状态变更仍待接入。

**网关 / Anthropic 普通非流式消息响应（0513，待功能验收）。** 当上游返回账号映射后的模型名时，客户端收到请求中的别名。复合分组使用其公开模型名。用量回执保存上游实际返回的模型。普通消息兼容 cached_tokens，标准读取字段缺失或为零时补入上游报告的正值。

**账号管理 / Anthropic API Key 转发选项（0512，待功能验收）。** 原编辑弹窗可读取和保存透传开关、鉴权方式和联网搜索模拟模式；三个控件切回默认值后，编辑接口按原页面提交的 extra 清除对应字段。计数及已有费率覆盖的文本消息使用保存的鉴权和透传配置。

**账号管理 / 缓存时长覆写（0511，待功能验收）。** Anthropic OAuth 与 Setup Token 的账号列表、详情和单账号编辑返回启用状态及有效目标。启用后，目标为 1h 时显示一小时，其余值按上游规则显示五分钟。关闭后清除这两项配置。API Key 账号忽略这两个旧字段。

**网关与用量历史 / Haiku 4.5 文本缓存计费（0510，待功能验收）。** 非流式文本消息支持顶层或文本块中的五分钟和一小时缓存控制。回执记录缓存读取、写入总量及两种写入时长的原始明细。普通与管理端使用记录从同一回执读取用量和分项费用，汇总视图包含缓存读写量。

**网关 / Anthropic 透传文本消息（0509，待功能验收）。** 开启透传的直连 API Key 账号可处理已有 Haiku 4.5 费率覆盖的非流式文本消息。网关使用账号模型映射和凭据，按已确认用量结算，返回成功状态、允许的响应头和正文。需要还原复合模型别名时改写响应模型字段。

**网关 / 透传计数响应头（0508，待功能验收）。** 已接入原部署配置中的附加允许名单与强制删除名单。允许的多值头保留各个值。关闭配置开关后沿用固定默认名单。成功响应的正文媒体类型按计数接口契约设置。

**网关 / Anthropic 计数响应（0507，待功能验收）。** 普通与透传 API Key 计数入口遇到明确指向计数端点缺失的上游 404 时，返回客户端可用于本地估算的 not_found_error。其他上游 404 保留通用错误。普通计数成功时保留上游正文；两种模式均使用部署配置限制响应体大小。

**账号管理 / Anthropic API Key 鉴权及透传计数（0506，待功能验收）。** 普通直连账号的消息与计数请求读取账号表单保存的鉴权方案。开启透传后，计数入口使用账号自身凭据，保留白名单内的多值请求头并应用账号覆写，依实际 Beta 头处理请求体，按默认响应头名单返回成功正文。透传账号的计费消息仍待接入。

**系统设置 / Anthropic Beta 策略（0505，待功能验收）。** 原页面可按顺序读写规则，包括账号作用域、模型白名单、回退动作及自定义错误消息。普通直连 API Key 消息入口支持客户端 token 阻止和过滤，计数入口使用过滤规则，账号自定义头优先。已过滤为空的头允许进入现有非流式文本计费。其余 Beta 能力的计费、OAuth、透传、Bedrock、Vertex 和流式入口需分别接入。

**系统设置 / OpenAI 图片工具不可用冷却（0504，待功能验收）。** 原页面可读取并保存 1 至 120 分钟的设置，默认 30 分钟。迁入设置缺失、损坏或超出范围时回读默认值。图片网关处理工具不可用错误的运行时链路仍待接入。

**系统设置 / 529 过载冷却（0503，待功能验收）。** 原页面可独立读取和保存过载冷却开关及分钟数。直接 Anthropic 请求返回 529 时，启用状态下按保存的分钟数更新账号过载期限，关闭时跳过本次过载写入。

**系统设置 / 429 默认回避（0502，待功能验收）。** 原设置页可读取和修改开关与冷却秒数。直接 Anthropic 请求遇到缺少有效重置时间的 429 时使用此设置。默认启用 5 秒，启用时可设置 1 至 7200 秒。

**账号管理 / 429 窗口回显（0501，待功能验收）。** Anthropic 通用限流处理收到可解析的重置时间时，把 rejected 状态及五小时起止时间写入账号窗口。五小时头优先用于该窗口的终点。仅 Fable 耗尽、官方耗尽规则提前处理或缺少重置时间时保留原窗口。

**账号管理 / Fable 周窗口限流恢复（0500，待功能验收）。** 非流式消息成功响应报告 Fable 七天用量低于 95%，且没有拒绝或超阈标志时，恢复本机 Fable 周窗口期限。迁入模型记录仅在原因匹配且期限仍有效时清除，其他模型和账号级限制保留。

**账号管理 / 被动使用率采样（0499，待功能验收）。** 非流式 Anthropic 消息成功响应可更新五小时、七天及 Fable 七天窗口读数，单独收到周窗口数据也会保存。五小时窗口滚动时清空旧五小时读数，仍有效的周窗口保留。

**账号管理 / 五小时窗口实时采样（0498，待功能验收）。** 本地 Anthropic 非流式消息网关收到成功响应和五小时状态头后，保存当前窗口。列表、详情、被动用量和容量费用使用同一视图，首次采样前可回读迁入窗口。

**账号管理 / 会话窗口回显（0497，待功能验收）。** 列表及详情按目标账号的来源绑定读取旧窗口起点、终点及状态，包括已过期窗口。没有窗口时返回两个 null 和空状态字符串。费用统计仍根据窗口是否过期选择有效起点。

**账号管理 / 批量容量设置与消息队列模式（0496，待功能验收）。** 批量编辑按提交的键合并 RPM 与其他容量配置；未勾选的设置保留每个账号的原值。Anthropic OAuth 与 Setup Token 的编辑表单可回读 serialize、throttle 以及旧布尔开关对应的串行模式。

**账号管理 / 会话与 RPM 容量配置（0495，待功能验收）。** Anthropic OAuth 和 Setup Token 的列表、详情和编辑结果返回最大会话数、空闲超时和启用的基础 RPM、策略及粘性缓冲。原弹窗通过提交 extra 保存容量与窗口费用字段，通过省略对应字段关闭开关。

**账号管理 / 当前窗口费用（0494，待功能验收）。** Anthropic OAuth 与 Setup Token 账号可在列表和详情回读费用阈值、粘性预留额度，以及启用阈值时的窗口标准费用。费用进入账号列表的条件刷新。统计源不可用时省略当前费用字段。

**账号管理 / 列表自动刷新（0493，待功能验收）。** 列表与详情都读取单进程账号并发计数。管理员轮询列表时，筛选条件、分页和页面数据生成 ETag；标记匹配时返回无正文的 HTTP 304。权限检查先于条件匹配。

**账号管理 / 迁入账号的订阅档位（0492，待功能验收）。** 账号与旧库来源首次绑定后，详情、档位选择器和条件筛选使用旧库保存的档位。源值为 NULL 时进入“未识别”。批量更新仅把精确的 `__unrecognized__` 当作未识别条件，空格按普通查询值处理。

**账号管理 / 隐私模式筛选（0491，待功能验收）。** 列表计数、分页、条件导出和按筛选批量修改使用账号自身的隐私模式。未设置选项匹配缺少该键或值为空字符串的账号，显式 JSON null 单独处理。按 ID 导出保留勾选顺序。

**账号管理 / 上游计费倍率排序（0490，待功能验收）。** 原列头支持升降序，按请求时刻和探测快照的时区计算高峰倍率。未知值始终排在末尾，同值按 ID 同方向排序；列表先排序再分页。按筛选条件导出沿用相同顺序。

**账号管理 / 最后使用时间与负载系数（0489，待功能验收）。** 账号列表、详情读取微秒精度的最后使用时间，列表可按该列升降序分页。已绑定的迁入账号同时恢复旧负载系数，未设置时沿用原控件的缺省行为。

**账号管理 / 迁入账号的分组（0488，待功能验收）。** 按旧分组 UUID 恢复账号归属和每组优先级。完整快照中的未分组账号保留空归属；已有来源绑定重导时沿用目标库现有关系。

**账号管理 / 迁入账号的错误与临时禁用原因（0487，待功能验收）。** 来源绑定导入时恢复错误消息及临时禁用原因，沿用原详情与临时禁用状态入口。已清除的原因在重放绑定时保留目标账号的现状。

**账号管理 / 迁入账号的调度状态（0486，待功能验收）。** 已绑定来源的账号详情读取旧账号状态、允许调度开关和临时禁用结束时间。状态与开关分别保留，例如 active 账号可以禁止调度。

**账号管理 / 迁入的限流与过载期限（0485，待功能验收）。** 旧库快照和账号备份首次按来源绑定时，账号详情和列表使用旧账号的限流开始、恢复及过载结束时间。清除后重导同一备份沿用原绑定回执。真实请求触发 Gemini 冷却仍待接入。

**账号管理 / 部署配置中的 Gemini 额度（0484，待功能验收）。** 单行与批量用量窗口可使用服务启动时载入的旧 YAML 档位与策略。环境变量可以覆盖文件中的策略文本，库内设置继续最后应用。

**账号管理 / Gemini 额度查询后的状态恢复（0483，待功能验收）。** 完整权限的管理员成功读取用量后，处于 error 且错误信息匹配固定上游四类认证故障的账号可回到 active。单行与批量共用此规则，受限管理密钥仅获得其授权范围内的用量。其他限流、调度和临时禁用信息继续生效。

**账号管理 / Gemini 自定义额度（0482，待功能验收）。** 单行刷新与批量查询读取旧库策略。每日与每分钟可独立选择共享池，原有 Pro、Flash 窗口按各自的有效限额显示。

**账号管理 / Gemini 用量（0481，待功能验收）。** 单行刷新和批量读取按账号档位显示每日及每分钟配额。Google One 和 Code Assist 使用共享池，AI Studio 按 Pro、Flash 分开，按量付费档位省略无限制的日窗口。当前接入固定上游默认值，自定义配额仍待接入。

**账号管理 / 用量单行刷新和批量读取（0480，待功能验收）。** Anthropic OAuth 合成测试账号手动刷新可回读本地快照，只有布尔 `synthetic_ui_test=true` 才采用合成窗口统计。常规 Setup Token（专用渠道除外）按会话窗口估算五小时用量；原列表与刷新控件继续使用既有接口。

**账号管理 / 备份迁入（0479，待功能验收）。** 配套迁移命令在首次提交前逐文件检查备份类型、版本、记录总数及完整导入请求大小。格式或请求超限时可按来源账号 UUID 定位。原页面操作沿用 0478 的范围。

**账号管理 / 备份迁入（0478，待功能验收）。** 原页面继续按固定上游的四种账号类型逐项导入。带来源绑定的迁移备份额外接受 `bedrock`、`service_account`，管理员可用原账号详情查看恢复的类型及凭据存在标志。

**账号管理 / 迁入的 Anthropic 五小时用量窗口（0477，待功能验收）。** 来源绑定匹配时，单账号和批量被动用量可读取旧账号的窗口结束时间、剩余秒数和利用率。有效窗口优先采用数值采样，再按 rejected 或 allowed_warning 状态估算。窗口到期后清空重置时间和利用率。

**账号管理 / 用量读取授权（0476，待功能验收）。** 单个与批量用量入口支持受限管理密钥的 accounts.usage.read 规则，同一条规则须匹配账号类型、平台和分组。未分组账号单独匹配 include_ungrouped。批次中任一目标缺失或越权即返回统一的 404。批量与主动读取影子账号时还需授权其母账号。

**账号列表 / Anthropic 被动用量（0475，部分接入，待功能验收）。** 完整管理员可按账号或批量读取 OAuth、setup-token 的被动七日与 Fable 七日采样、更新时间和本地窗口流水统计。批量读取去重，缺失账号及尚未接入的渠道放在 errors 中。五小时会话窗口目前只具备上游缺少会话记录时的回退行为。

**账号管理 / 来源备份迁移预检（0474，待功能验收）。** 迁移命令支持离线核对带来源清单的 ZIP，输出来源 UUID 及 exported、shadow、unavailable 三类数量。原页面 JSON 导入入口继续使用既有接口。

**账号管理 / 来源绑定重导（0473，待功能验收）。** 已绑定的目标账号被删除后，再提交同一来源备份会收到 HTTP 409 与 `MIGRATION_TARGET_DELETED`。来源绑定保留，迁移脚本显示固定冲突原因。

**账号管理 / OpenAI Compact 模式编辑（0472，待功能验收）。** API Key、OAuth 与 setup-token 账号可回显 Compact 手动模式及已有能力观测。原编辑弹窗提交强制开启、强制关闭或删除手动设置恢复自动。OAuth 与 setup-token 使用原 OAuth WebSocket 字段，API Key 使用其专属字段。

**账号管理 / OpenAI API Key 路由模式编辑（0471，待功能验收）。** 原编辑弹窗可回显新旧 WebSocket 模式字段。提交 extra 时可以切换强制 Responses、强制 Chat Completions，或删除模式字段恢复自动。弹窗回传的旧能力探测值不会覆盖后台观测。

**账号管理 / OpenAI API Key Responses 探测（0470，待功能验收）。** 单个创建、批量成功创建、提交非空凭据编辑时异步探测。幂等重放不再次调度。详情可以显示已保存的支持标记；网络失败、读取失败、HTTP 200 内部失败及输出预算截断保留原值。

**账号管理 / 国产供应商账号模式与协议（0469，待功能验收）。** Kimi、DeepSeek、MiniMax、智谱 API Key 账号详情可回显账号模式与协议；智谱额外回显组织与项目。单个与批量创建及提交凭据编辑时写入固定上游的 Responses 能力标记。前三者显式选择 Responses 时标为支持，智谱保持自动模式且标为不支持。

**账号管理 / 批量创建（0468，待功能验收）。** 原 `POST /api/v1/admin/accounts/batch` 接入批量创建。响应按输入顺序列出账号名、成功时的 ID 或失败原因。OpenAI 长上下文计费开关在整批写入前校验，负倍率为单项失败。成功创建 OpenAI OAuth 账号后异步尝试设置隐私。

**账号管理 / 批量更新凭据字段（0467，待功能验收）。** 原管理客户端的 `batch-update-credentials` 已接入。支持 `account_uuid`、`org_uuid` 和 `intercept_warmup_requests`，按提交顺序返回成功和失败明细。所有账号先校验存在性；重复项保留。普通用户无写权限。

**账号管理 / Google One 层级刷新（0466，待功能验收）。** Drive 返回 HTTP 200 且额度结构可解析时才采纳观测。数字或布尔类型的额度字段会使本次层级刷新失败，批量刷新按账号记录失败。原渠道支持的十进制字符串、缺失值和 null 按固定上游处理。

**账号管理 / Antigravity 新建与重新授权（0465，待功能验收）。** 原弹窗可调用授权码交换、独立刷新令牌两个入口。返回令牌有效期及渠道可提供的邮箱、项目和套餐；沿用原弹窗后续的保存动作。渠道隐私设置在兑换后尝试执行。

**账号管理 / 设置隐私（0464，待功能验收）。** 管理员可从原页面提交 OpenAI 和 Antigravity OAuth 账号的隐私设置。前者返回训练设置状态，后者在设置及项目回读都确认后记录成功。已保存的 Antigravity 账号刷新后会尝试设置隐私，已确认成功的账号跳过自动设置。

**账号管理 / Antigravity 已保存账号刷新（0463，待功能验收）。** 单个和批量刷新按原账号代理兑换新令牌，查询项目及套餐，沿用渠道缺失的旧项目。无可用项目时先保存令牌，再返回原页面的暂缺项目警告；批量将其计入成功并按账号附警告。提交后的隐私设置仍待接入。

**账号管理 / Antigravity 重新授权地址（0461，待功能验收）。** 创建与重新授权弹窗可请求原 Google 授权地址。接口返回授权 URL、state 和会话 ID，使用固定回调及 S256 挑战。授权码交换、刷新令牌校验和已保存账号的刷新仍待接入。

**账号管理 / Gemini Google One 层级刷新（0460，待功能验收）。** 单账号和批量接口按账号代理查询 Drive 配额，更新存储观测与推断层级。批量按所选账号筛选，空列表先取按名称排序的前 1,000 个 Gemini OAuth 账号再筛选 Google One。单账号响应的 storage_info 返回账号详情可见的 extra 字段及三项 Drive 观测；固定上游会返回合并后的整个 extra 对象。

**账号管理 / Anthropic OAuth 与 setup-token 刷新（0459，待功能验收）。** 单个与批量入口使用账号代理向固定令牌端点提交 JSON。渠道返回新刷新令牌或授权范围时覆盖对应值，缺失时保留原值；缺少刷新令牌的账号返回失败。

**账号管理 / 批量刷新（0458，待功能验收）。** 原菜单调用批量刷新接口。已存在的重复账号只处理一次，缺失 ID 逐项报告，总数保留原请求长度。Gemini OAuth 使用已接入的渠道刷新；其余渠道仍在实施范围。

**账号管理 / 单个 Gemini OAuth 账号刷新（0457，待功能验收）。** 原账号刷新入口按账号代理请求新令牌，旧账号缺少授权模式时按 Code Assist 处理，保留渠道未轮换的刷新令牌。写回前重新核对权限和原账号凭据；返回原页面的脱敏账号详情。其他渠道和批量刷新仍待接入。

**账号管理 / Gemini 授权码交换（0456，待功能验收）。** 原弹窗的 exchange-code 接口读取加密会话、校验 state 并用 PKCE 换取令牌。AI Studio 保留手选层级，Code Assist 查询项目与层级，Google One 可查询项目和 Drive 配额。成功后返回原弹窗保存账号需要的令牌与元数据。

**账号管理 / Gemini 授权地址（0455，待功能验收）。** 创建账号弹窗可查询自定义 AI Studio 客户端的配置状态及所需回调地址。授权地址入口支持 Code Assist、Google One 和 AI Studio，保留原模式的回调、权限范围与项目参数。浏览器授权后返回的授权码交换仍待接入。

**账号管理 / 重新授权后保存凭据（0454，待功能验收）。** 重新授权弹窗提交的新凭据与原配置按键合并，保留未提供的模型映射、额度和调度参数。成功后清除账号错误、限流及临时不可调度状态，返回原详情格式。各渠道的授权码交换和单个、批量刷新仍须分别核对。

**账号管理 / 复制账号（0453，待功能验收）。** 原菜单调用 Rust 复制接口。API Key、Upstream、Bedrock 和服务账号可生成独立副本，初始暂停调度，保留分组优先级，清除本地用量及临时状态。影子账号及轮换凭据类型返回相应错误。

**账号管理 / 重复迁入同一来源账号（0452，待功能验收）。** 原账号包重新导出后，仅导出时间发生变化时可复用目标账号和批次。每份文件仍须通过其来源清单的摘要核对；账号、代理或导入选项变化时报告冲突。

**会员与管理员退款工单 / Airwallex（0451，待功能验收）。** 自助退款、工单审批和迁入未结退款接入原支付意图。有渠道退款号时查单，缺失回执时用原请求身份重送；渠道终态进入现有冻结款结算流程。

**会员充值 / Airwallex 异步付款通知（0450，待功能验收）。** 付款事件按原订单绑定的实例验签，核对账号、意图、站内订单、金额及币种，接入已有充值结算。已归档且允许恢复的取消订单也进入核对流程。

**会员与管理订单 / Airwallex 查单、取消及到期（0449，待功能验收）。** 结果页可按已保存的支付意图 ID 查单。支付成功时核对站内订单号、币种与金额后进入充值结算；取消与到期处理会查询渠道状态，并对匹配的未付交易尝试渠道取消。

**会员充值 / Airwallex 收银台下单（0448，待功能验收）。** 原下单入口支持 Airwallex 支付意图：返回渠道 intent ID、收银台 client secret、国家、币种和环境，订单保存渠道交易号。主动查单与异步到账仍待接入。

**支付渠道管理 / Airwallex 实例（0447，待功能验收）。** 原管理入口可启停实例，校验必要凭据、官方 API 地址、币种及国家代码；启用后通过现有结账信息接口提供方式和限额。交易创建与确认仍待接入。

**管理员设置 / 旧库微信连接配置（0446，待功能验收）。** 用户迁移工具读取旧库微信设置。旧版共用应用凭据按模式回退；有分项开关时保留显式关闭状态。候选库已有不同配置时中止。

**会员充值 / 微信支付授权与回调（0445，待功能验收）。** 原支付授权入口向公众号申请 OpenID，回调核对浏览器 state 后兑换授权码并签发 15 分钟续接令牌，通过片段返回原微信支付回调页面。

**会员充值 / 微信内下单（0444，待功能验收）。** 官方微信渠道按公众号 AppID 选择实例。微信内首次下单返回授权报价；带 OpenID 的订单调用 JSAPI 预支付并返回原页面需要的收银台签名字段。授权地址对应的后端跳转与回调仍待实施。

**管理员设置 / 微信连接凭据（0443，待功能验收）。** 原设置接口接收开放平台、公众号、移动应用和旧版共用凭据。管理员可查看 App ID 和密钥配置状态；公共接口提供各模式就绪开关。OAuth 跳转与回调仍待接入。

**会员充值与退款 / 迁入公众号订单（0442，待功能验收）。** 微信通知和退款识别实例的基础 AppID 与独立公众号 AppID。付款确认核对订单快照中的原应用；退款保存原应用并用它核对原交易。

**会员充值 / 微信授权返回后的下单参数（0441，待功能验收）。** 会员下单接口读取原微信续接令牌，按签名内容恢复 OpenID、支付方式、金额、订单类型和套餐。微信授权页、回调签发和 JSAPI 预支付仍待接入。

**退款工单 / 微信原路退款（0440，待功能验收）。** 会员自助退款与管理员审批复用现有冻结、工单事件与结算流程。微信受理后可查询原退款单号，迁入的未结退款也接入原订单对账入口。

**会员充值 / 微信异步到账（0439，待功能验收）。** 微信 API v3 加密通知接入现有充值订单。取消或过期后收到的付款按原支付实例和订单快照核对，已归档且允许恢复的订单进入同一入账流程。

**会员与管理订单 / 微信取消、到期与归档（0438，待功能验收）。** 本机微信余额订单在取消和到期前主动查单，已付时进入入账流程，未付且身份匹配时尝试关单。已取消订单归档时保留迟到付款恢复标志。微信异步通知仍待接入。

**会员充值 / 微信支付主动查单（0437，待功能验收）。** Native 和 H5 充值订单可在结果页按原商户号及站内订单号查询。确认已付后核对金额、币种、商户和应用，记录微信交易号并进入充值入账。

**会员充值 / 微信 Native 与 H5（0436，待功能验收）。** 桌面走扫码下单，外部手机浏览器走 H5 收银台。微信内浏览器与携带 openid 的请求仍待公众号授权和 JSAPI 续接。付款通知、主动查单与到账待接入。

**支付实例与会员收银台 / 微信支付官方渠道（0435，待功能验收）。** 管理员可创建、补录、启停官方微信支付实例，收银台沿用原微信支付方式和人民币限额。实际下单、查单、通知与退款待接入。

**管理订单与工单 / 迁入支付宝退款（0434，待功能验收）。** 管理查询、工单处理及后台扫描可推进有原实例、商户快照投影及退款身份的历史支付宝退款。恢复时核对渠道请求号与已保存回执号，成功后更新原退款、订单及关联工单。

**工单与管理订单 / 支付宝退款（0433，待功能验收）。** 新工单退款在审批或自动受理后可提交支付宝，管理端查询及后台扫描沿用原退款请求号。渠道结果不确定时保留资金预占，成功时进入既有订单、钱包和工单结算流程。

**会员与管理订单 / 支付宝取消、到期和归档（0432，待功能验收）。** 取消或到期前查询原支付宝实例，确认未付后尝试关闭渠道交易。已取消的本机余额订单可在原页面归档，并保留迟到付款的恢复标志。

**会员充值 / 支付宝异步到账（0431，待功能验收）。** 支付宝可用 POST 通知余额订单的付款结果。服务按订单绑定的实例验签，核对商户应用、金额和渠道交易号后入账。已确认付款但入账中断时，后续通知可重试。

**会员充值 / 支付宝主动查单（0430，待功能验收）。** 结果页按站内外部订单号向原支付宝实例查询余额订单。确认成功或交易完成后核对签名、订单号和金额，更新支付宝交易号并调用充值入账。异步通知和缺少商户绑定的历史订单仍待接入。

**会员充值 / 支付宝官方下单（0429，待功能验收）。** 手机默认走 H5，开启移动预下单时返回二维码及深链标志。桌面优先预下单，失败时回退到电脑网站支付，redirect 模式直接返回网页地址。网关付款后的查单、通知与入账仍待接入。

**支付实例与会员收银台 / 支付宝官方渠道（0428，待功能验收）。** 管理员可创建、启停实例，在原实例 ID 下补录密钥；会员收银台沿用支付宝入口和人民币限额。支付宝官方下单、查单和异步通知待接入。

**会员充值 / 旧订单缺少实例 ID（0427，待功能验收）。** 对新采集且原快照为空的迁入余额订单，查单和回调可使用唯一匹配的 EasyPay 实例，停用的历史实例参与匹配。多实例歧义时保留订单状态。

**会员充值 / 迁入 EasyPay 订单（0426，待功能验收）。** 有明确 EasyPay 渠道和原实例绑定的余额订单，在主动查单与异步通知时可使用旧表列或快照里的实例 ID。两处均有值时核对一致性。迁入的原快照有商户号时还须核对商户号。

**会员充值 / EasyPay 迟到付款（0425，待功能验收）。** 渠道可通过 GET 或 POST 通知充值结果。对有原实例及商户快照的余额订单，服务端在验签和主动查单后处理付款。可恢复的已归档取消订单参与同一流程。

**会员与管理订单 / EasyPay 取消、过期和归档（0424，待功能验收）。** 本机 EasyPay 充值订单在取消或到期前向原渠道查单。确认已付款时进入入账流程，会员与管理员取消入口返回 already_paid。已取消订单可归档，保存迟到付款恢复所需的订单记录。

**会员充值 / EasyPay 主动查单（0423，待功能验收）。** 订单结果页可用站内外部订单号向原商户查询。核对已支付状态、回显订单号与金额后，记录渠道交易号并调用充值入账事务。异步通知入口仍待接入。

**会员充值 / EasyPay 下单（0422，待功能验收）。** 弹窗模式生成签名的 submit.php 跳转链接，默认模式向 mapi.php 请求链接或二维码。移动端可使用渠道返回的 H5 链接。订单保存商户快照、支付详情和创建审计。支付完成后的通知验签、查单及到账仍待接入。

**支付实例管理与收银台 / EasyPay 启停（0421，待功能验收）。** 管理员可启用具备完整配置的 EasyPay 实例，会员收银台可显示其支付方式、自定义名称和限额。迁入实例可在原 ID 下补录签名密钥。实际下单、回调和入账仍待接入。

**管理工单 / 解决或关闭时核对退款（0420，待功能验收）。** 优先取工单最近的退款，无法匹配时按订单查找。本机与迁入记录均可主动恢复，处理完成后重新检查管理员权限与工单状态。渠道仍报告待定时，结单请求返回 REFUND_STILL_PENDING。

**管理员与会员工单 / 本机 Stripe 退款结算重试（0419，待功能验收）。** 收到最终渠道结果后先保存退款号。结算中断时详情可显示 PENDING 和 REFUND_SETTLEMENT_RETRY，管理员查询与后台任务使用已保存的回执继续结算，完成后更新订单及工单时间线。

**管理订单与工单 / 迁入退款首次提交失败（0418，待功能验收）。** 后台恢复尚未提交的已预占退款时，缺少交易号、实例缺失或快照不匹配等可确定原因进入退款详情。会员积分和邀请返利预占随订单失败一起释放，处理中或待管理员处理的关联工单可继续重试。有提交迹象的记录继续保留资金。

**管理订单与工单 / 迁入 Stripe 退款结算重试（0417，待功能验收）。** 渠道返回最终结果后先加密保存退款号和结果。账务写入失败时，查询可读到 PENDING、渠道退款号和 REFUND_SETTLEMENT_RETRY；后续查询或后台扫描从已保存的回执继续本机结算。

**管理订单与工单 / 迁入 Stripe 退款后台恢复（0416，待功能验收）。** 定时任务可处理待确认退款、超过两分钟的已预占退款及提交中记录。能解析原实例及其凭据时按原退款请求提交或查询，沿用手动查询的订单、资金与工单结算路径。

**支付实例管理 / 补录迁入 Stripe 凭据（0415，待功能验收）。** 原页面可按旧实例 ID 提交密钥并保留实例名称、渠道与退款开关。初次补录须提供非空 secretKey，原配置不可读时还须指定币种；需要验证 Webhook 时须补录 webhookSecret。存在进行中订单时拒绝凭据变更。

**管理订单 / 旧 Stripe 退款查询（0414，待功能验收）。** 手动查询迁入的待确认退款时，读取原订单、退款请求身份与同一实例的配置，按 Stripe 回执更新旧退款、订单和关联工单。只有脱敏配置的实例仍缺少渠道访问凭据。

**旧退款 / 邀请返利冲回（0413，待接入渠道）。** 资金层可按原订单入账顺序释放或冲回旧返利预占。成功时扣取邀请人实际冻结额，再从冻结返利、可用返利和钱包差额依次结算。

**旧退款 / 邀请人钱包冻结（0412，待接入渠道）。** 钱包层按原退款 ID 和冻结用途查找邀请人冻结，并核对原订单返利归属。结算流水进入邀请人的余额历史和积分明细，沿用 affiliate_refund 来源。

**旧退款 / 会员冻结积分（0411，待接入渠道）。** 钱包层可对迁入的会员退款冻结执行扣取或释放；余额历史和积分明细读取新结算流水。释放按冻结单返还全额奖励，奖励批次只恢复该冻结单的实际分配。

**旧工单 / 退款详情（0410，待功能验收）。** 管理员与会员从原详情页读取关联退款时，状态、金额和时间来自退款账务记录。加密恢复数据提供原因及渠道回执；较早版本缺少恢复记录时，从匹配工单、退款和订单的快照读取公开说明。

**管理订单 / 查询退款（0409，待功能验收）。** 原前端可调用退款查询 POST 路由，按订单定位最近的提交中或待确认退款。管理员可主动查询本机 Stripe 记录，正在执行的请求复用当前状态。旧退款查询仍待接入。

**会员工单 / 自助退款（0408，待功能验收）。** 符合报价资格时，创建工单会按可退额尝试自助退款。详情保留会员留言和资金处理结果；准备失败记录 REFUND_AUTO_FAILED，渠道明确失败显示退款单。Stripe 可进入后台恢复流程。

**管理工单 / Stripe 退款提交与恢复（0407，待功能验收）。** 本机 Stripe 实例的管理员审批持久化资金预占，提交后按渠道结果更新工单、订单和余额。后台定期处理尚无最终结果的本机退款，处理中禁止关单。会员自动退款仍待接入。

**管理工单 / 退款资金结算（0406，待功能验收）。** 提交前已确定失败的工单通过同一事务释放会员积分和邀请返利预占。资金层也支持成功扣取及重复回执检查，Stripe 的实际回执仍待接入。

**退款 / Stripe 渠道提交与查询（0405，客户端已编译）。** Rust 渠道客户端支持按稳定请求号提交退款、用同一请求恢复丢失的响应，以及按已知 Stripe 退款 ID 查询状态。原工单入口与后台恢复任务尚待调用。

**管理工单 / EasyPay 退款（0404，待功能验收）。** 对本机可读取完整配置的 EasyPay 实例，带交易号的审批先核对配置和订单快照中的商户号，再依照上游的退款查询能力返回失败原因。预占释放，工单详情沿用原入口。

**管理工单 / 渠道交易号缺失（0403，待功能验收）。** 批准正额退款时，缺少渠道交易号会产生一笔 FAILED 退款，订单转为 REFUND_FAILED，工单保留批准金额并可重试。会员在原详情页可看到失败原因。带交易号的渠道提交仍待接入。

**退款 / 会员积分与邀请返利预占（0402，待接入工单）。** 钱包层按退款 ID 将两类预占关联，并在同一保存点内处理。工单创建及审批仍需创建退款单并调用此事务。

**管理工单 / 退款批准失败后重试（0401，待功能验收）。** 合法的批准在退款准备失败后保留批准金额、审核人和审核时间，工单回到待管理员处理。重试使用已保存的金额。未通过金额或权限校验时不记录批准。

**邀请返利、余额历史与积分明细（0400，待功能验收）。** 成功结算会在原订单下生成邀请返利冲回流水。钱包明细区分扣取已冻结积分和补扣缺口，补扣可使充值余额为负。工单审批和渠道回调仍待接入此事务。

**邀请返利与钱包明细（0399，待功能验收）。** 预占已转入邀请人钱包的返利时，余额历史和积分明细读取实际冻结和释放的流水。正额退款的工单入口仍待接入。

**退款与邀请返利 / 预占和释放（0398，待功能验收）。** 钱包模块可按订单分配要冲回的返利，保存每笔入账的预占金额供释放。工单入口和已转入邀请人钱包的资金处理仍待接入。

**余额历史与积分明细 / 退款扣取与释放（0397，待功能验收）。** 历史查询接入本机冻结记录对应的结算流水。释放时返还全额冻结积分，原奖励批次仅恢复实际分配部分。渠道结果驱动该事务的路径仍待实现。

**余额历史与积分明细 / 退款冻结（0396，待功能验收）。** 查询已接入本机退款冻结流水，分别显示本金积分和奖励积分的变化。工单批准及自动退款入口仍待调用冻结事务。

**订单报价与管理工单 / 部分退款金额（0395，待功能验收）。** 会员查询、管理员代建与审批按十进制本金报价。重试沿用已保存的批准金额。

**会员和管理工单 / 结单后查看退款明细（0394，待功能验收）。** 详情使用工单当前关联的退款 ID。迁入时的快照指向旧退款时，页面可从当前退款账务及恢复记录读取金额、原因、状态与渠道回执。

**管理工单 / 结单时核对成功退款（0393，待功能验收）。** 对已迁入的成功退款，管理员解决或关闭工单时可修复订单累计金额。存在另一笔处理中的退款时，保留订单当前金额。

**管理订单 / 代建退款工单（0392，待 Docker 验收）。** 管理员按订单为所属会员发起工单，首条留言标为管理员发送，再进入批准流程。零可退额度保留可重试的审核记录，正额资金处理仍待接入。

**会员与管理工单 / 退款积分不足（0391，待功能验收）。** 可自动退款的订单因积分不足而没有可退本金时，工单仍进入待管理员处理，会员可查看自动退款失败事件。管理员批准时若仍无可退额度，工单保存批准金额并允许重试。

**管理工单 / 驳回退款（0390，待功能验收）。** 管理员驳回后，工单显示已解决和审核人，会员时间线显示可选留言与退款被驳回事件。批准和重试仍待接入资金处理。

**会员工单 / 提交人工退款申请（0389，待功能验收）。** 原工单表单可提交需要人工审核的订单，详情保留订单号和首条消息。同一订单已有活动退款工单时返回冲突。符合自动退款条件的订单仍待接入。

**管理工单 / 修改状态（0388，待功能验收）。** 管理员可以标记处理中、解决或关闭账号工单，会员时间线显示可选的管理员留言和状态事件。已关闭和已取消工单拒绝继续改状态。退款工单结单仍有渠道及账务分支待接入。

**会员工单 / 创建账号工单（0387，待功能验收）。** 原页面提交标题、首条消息和可选的本人 API Key。工单保存提交时的 Key 与分组名称，新建后进入待管理员处理状态。

**会员工单 / 取消、关闭、重开（0386，待功能验收）。** 会员可取消等待管理员首次处理的工单，可关闭待用户处理或已解决的工单。已解决工单可在七天内重开一次，详情时间线显示对应系统事件。

**会员和管理工单 / 查看详情和回复（0385，待功能验收）。** 两端可按时间顺序查看历史消息，回复后轮到对方处理。会员仅能打开本人工单，管理员详情额外显示工单所有者资料。终态工单保留历史并拒绝新回复。

**会员和管理工单 / 历史列表、摘要、已读（0384，待功能验收）。** 原入口支持分页、分类、状态、关键词及未读筛选。会员只能读取本人的工单；管理员可按用户名、邮箱和商户订单号查找。工单关闭后仍可查询历史，每位查看人单独保存读取时间。

**管理设置 / 工单开关（0383，待功能验收）。** 管理员可保存工单启用、用户可见、账号工单和退款工单四项设置。公开设置仅在工单启用且对用户可见时发布启用状态，并返回两个分类字段。会员和管理端工单的列表、摘要及处理流程仍待接入。

**会员订单 / 退款报价（0382，待功能验收）。** 原会员 API 可查询本人充值订单的人民币退款报价，按渠道退款开关、可用积分、既往退款和当前手续费率返回可退本金、渠道金额、积分及返利回收额。会员订单页的申请入口仍跳转退款工单。

**会员及管理订单 / 取消后归档（0381，待功能验收）。** 本地 Stripe 充值支持原取消及删除入口。取消前可按订单渠道查单；已归档订单对页面隐藏，匹配的迟到付款可恢复页面可见性并履约。管理员详情记录取消、归档、付款恢复及入账过程。

**会员订单 / 充值超时（0380，待功能验收）。** 本地 Stripe 余额充值超过订单期限后由后台查单。确认已付款则走原入账流程，未确认付款的超时订单可转为 EXPIRED 并记录系统审计。已付款但金额或订单身份不符的订单保留待核对。后台重新读取快照后才写入过期状态。

**支付 / 到账邮件（0379，待功能验收）。** 本地 Stripe 充值完成、钱包订阅购买成功后，向下单时保存的邮箱异步发送成功通知。原管理端中英文模板适用于这两类事件。充值邮件包含本金、积分及当前余额，订阅邮件使用分组、天数和有效订阅到期时间。

**管理订单 / 重试充值（0378，待功能验收）。** 原管理列表的失败订单重试按钮已接到本地 Stripe 余额充值。收款后入账失败会回滚本次余额、批次及返利写入，记录失败原因和审计；管理员重试成功后订单变为已完成。普通会员无权重试，建单失败且未付款的订单不能由重试补款。

**会员充值 / Stripe 异步到账（0377，待功能验收）。** 本地启用实例可通过原 Stripe 回调入口确认充值。验签实例、渠道快照、交易号、币种与金额相符后进入钱包入账流程。建单回执丢失时可从签名通知补齐交易号，取消后到账保留取消历史，订单页读取恢复后的状态。待 Docker 核对重复通知和实际余额。

**会员充值 / 迁入库返利（0376，待功能验收）。** 已核对返利设置、推广资料及历史流水的候选库，可对切换后本地创建的 Stripe 充值结算返利。开启推广但缺核对记录或来源不符时，已收款订单保持 PAID，等待核对。历史迁入订单仍按原记录展示。

**管理设置 / 充值返利策略（0375，待功能验收）。** 原管理设置接口可保存全局返利比例、有效天数与单人累计上限。固定上游的实际服务始终指定邀请人收款、冻结 168 小时；此前 0374 将非默认收款人列为待办，现已纠正。新充值按邀请人专属比例优先，历史返利扣除已冲回额后计算剩余额度。

**会员充值 / 邀请人返利（0374，待功能验收）。** 原生库默认收款规则下，本地 Stripe 充值完成后，邀请人的冻结额度及累计返利同步增加。订单可读回返利积分，推广明细沿用现有冻结流水。非默认收款人、有效期和单人封顶待接入。

**会员充值 / 钱包入账（0373，待功能验收）。** 本地 Stripe 充值确认收款后可将本金和赠送积分分别入账，进入原余额历史与积分明细。无需结算邀请返利时，完成状态、赠送批次与成功审计随余额一同提交。涉及邀请返利的订单仍需补齐后续处理。

**会员支付 / 主动查单（0372，待功能验收）。** 登录会员可凭商户单号读取本人订单；读取他人订单返回 403。本地 Stripe 订单已有渠道交易号时，会员查单和签名恢复可查询 PaymentIntent，核对支付成功后记录 PAID。钱包入账与 COMPLETED 状态待接入。

**支付结果页 / 商户单号查询（0371，待功能验收）。** 旧结果页可匿名读取已保存的状态、是否已支付和时间。每个客户端 IP 每分钟最多 20 次，超额返回 429。该入口只读本地订单，渠道主动对账属于持令牌或已登录的查询流程。

**支付结果页 / 恢复订单（0370，待功能验收）。** 已配置签名密钥且本地 Stripe 订单有规范化返回地址时，成功回执包含有效期 24 小时的恢复令牌。原公开 resolve 接口验签并匹配订单、用户和渠道快照，返回本地支付结果。待支付或已过期订单的渠道主动核实仍待接入。

**会员充值 / Stripe 返回地址（0369，待功能验收）。** 原前端传入浏览器站点的支付结果页。后端在联系 Stripe 前校验地址，保留请求主机和独立前端主机两种部署方式。非法地址返回 400，并保留失败订单。

**会员充值 / 本地 Stripe 建单（0368，待功能验收）。** 原充值入口将本地启用的人民币 Stripe 实例接入 PaymentIntent。订单先以待支付状态保存，渠道成功回执中的 client_secret 仅随建单结果交给原前端。会员支付确认、回调和到账另行验收。

**功能管理 / 支付（0367，待功能验收）。** 原页面通过管理设置接口分别提交支付总开关与会员可见性。关闭总开关会同时撤下会员入口；仅启用总开关时可以保持会员侧隐藏。公开设置、支付配置与会员 API 使用同一事务提交后的状态。

**管理支付 / Stripe 启停（0366，待功能验收）。** 本地实例可在创建或编辑时启用。结账页及渠道限额从已启用实例读取币种和限额，停用或删除会移除对应候选。支付配置支持从本地启用实例读取可发布键。实际收款仍待接入。

**管理支付 / 编辑本地停用渠道（阶段 0365，待功能验收）。** 原编辑表单可更新本地实例的名称、排序、支付方式、限额、支付模式和退款开关。留空密钥保留已保存的值。有在途订单时，修改受保护的配置、显式停用或移除支付方式会返回 409 和在途笔数。启用渠道和迁入实例编辑仍待接入。[编辑实现](../src/user_directory/provider_directory/managed/edit.rs)

**管理支付 / 删除渠道实例（阶段 0364，待功能验收）。** 删除前按实例 ID 统计 PENDING、PAID 和 RECHARGING 订单，存在任一种时返回 409。成功后从管理列表、结账候选和退款资格中移除，历史订单保留原实例 ID。删除最后一个启用的迁入 Stripe 实例后，配置和结账页停止显示其可发布键。[删除入口](../src/user_directory/provider_directory.rs)

**管理支付 / 新建停用渠道（阶段 0363，待功能验收）。** 原创建表单可以保存停用实例，重开列表时显示脱敏配置。退款开关可独立开启；允许用户直接退款需同时开启退款。启用渠道、编辑、删除及外部支付仍待接入。[创建实现](../src/user_directory/provider_directory/managed.rs)

**管理支付 / 渠道实例列表（阶段 0362，待功能验收）。** 原管理页通过 GET /api/v1/admin/payment/providers 读取启用和停用的渠道、排序、退款开关、限额和脱敏配置。相同排序以 UUID 稳定排列；旧候选库缺少完整目录时返回 503。创建、更新和删除渠道仍待实现。[管理列表](../src/user_directory/provider_directory.rs)

**会员支付 / 充值渠道配置失败（阶段 0361，待功能验收）。** 当已选实例的提供商类型无法识别时，充值提交返回 503 和对应实例，会员可在原订单列表查看 FAILED 订单的定价和实例 ID。无匹配实例及币种预检失败发生在建单前。正常配置的外部渠道仍待接入。[下单入口](../src/user_directory/payment_orders/create.rs)

**管理支付 / 钱包订阅订单来源（阶段 0360，待功能验收）。** 管理员订单详情可读取新钱包订单的客户端 IP、请求主机和 Referer，后两项按请求提供的值保存。会员详情和购买回执沿用原字段白名单。[钱包订单](../src/user_directory/payment_orders/purchase.rs)

**会员支付 / 充值渠道调度（阶段 0359，待功能验收）。** 提交充值时按含手续费的应付金额筛选实例，结合实例当日用量执行轮询或最少金额策略。全部超限时遵循固定上游回到原候选集。实际调用、待支付订单及回执写入仍待接入。[实例选择](../src/user_directory/payment_orders/dispatch.rs)

**会员支付 / 渠道实例来源（阶段 0358，待迁移演练）。** 新构建的候选库按固定上游保留每个启用渠道的实例 UUID、排序和支付模式。结账页继续读取聚合的支付方式与限额；实例选择、渠道调用和支付回执仍待接入。[快照实现](../src/bin/easyapi-users/payment_config.rs)

**会员支付 / 充值定价（阶段 0357，待功能验收）。** 充值提交按人民币本金匹配最高赠送档，将手续费向上进位到分，并独立计算渠道应付金额和钱包到账积分。每日额度读取定价中的本金。渠道订单写入、实际支付和到账回显待接入。[定价实现](../src/user_directory/payment_orders/pricing.rs)

**会员支付 / 充值方式和币种（阶段 0356，待功能验收）。** 充值提交沿用结账页的可见支付方式分组识别实例币种。原表单可收到混合币种、非人民币充值、无匹配实例三类错误，以及相应的支付方式或币种。已配置人民币实例的外部支付仍待接通。[充值入口](../src/user_directory/payment_orders/create.rs)

**会员支付 / 余额充值限额（阶段 0355，待功能验收）。** 原充值表单可收到两类 429 响应，分别提供本人待支付充值笔数上限、当日剩余可充值本金。已支付后进入退款流程的充值仍计入当天额度。钱包订阅走独立分支。额度内的外部充值仍待渠道下单实现。[限额实现](../src/user_directory/payment_orders/recharge_limit.rs)

**会员支付 / 钱包购买订阅（阶段 0354，待功能验收）。** 原结账页的订阅提交已接入 Rust 订单写入。首笔可立即生效，同平台有有效订阅时可排队一次，再次排队返回冲突。会员详情和管理员订单审计复用原入口。外部充值和微信恢复仍待接入。[钱包下单](../src/user_directory/payment_orders/purchase.rs)

**会员支付 / 订单订阅权益（阶段 0353，内部履约已接入，待订单入口调用）。** 已冻结的本地钱包订单可按下单快照立即激活订阅并发放重置卡，或在同平台已有有效订阅时排队。排队记录保留卡片数量及有效期。有效下单请求仍返回 503。[权益登记](../src/subscriptions/payment.rs)

**会员支付 / 冻结积分核销和释放（阶段 0352，内部事务已实现，待接入履约）。** 本地订阅冻结可登记一次核销或释放。核销扣减有限库存，将对应赠送批次金额转为已消费；释放恢复原充值余额、赠送余额和批次剩余额度。两种操作都解除库存预留并写入余额历史与积分变动。有效下单请求仍返回 503。[结算实现](../src/wallet/subscription_settlement.rs)

**会员支付 / 订阅订单冻结（阶段 0351，内部事务已实现，待接入下单）。** 冻结回执关联订单、赠送批次、钱包流水和有限库存预留；余额历史与积分变动已接入本地冻结流水，套餐目录计入新预留。有效下单请求仍返回 503。[冻结实现](../src/wallet/subscription_hold.rs)

**会员支付 / 提交订单校验（阶段 0350，部分实现，待验收）。** 原页面下单入口已识别充值与订阅请求，可返回金额字段冲突、充值范围错误、订阅支付方式错误、商品或分组不可用、余额不足及售罄原因。有效请求当前返回 503，订单创建、库存预留、钱包冻结、履约及外部渠道支付仍待实施。[下单入口](../src/user_directory/payment_orders/create.rs)

**会员支付 / 结账页首次加载（阶段 0349，待验收）。** 已接入原页面的 `GET /api/v1/payment/checkout-info`。返回当前用户钱包、渠道限额、在售套餐、充值配置及帮助信息。套餐功能说明按行拆分；只有启用跳转且最终选择官方支付宝时才返回开启状态。提交订单仍待接入。[结账实现](../src/user_directory/payment_plans/member.rs)

**会员支付 / 渠道限额（阶段 0348，待验收）。** 已接入 `GET /api/v1/payment/limits`。返回启用渠道的单笔上下限、每日限额、币种、自定义名称和全局范围。Stripe 子类型合并展示；支付宝及微信按可见来源选择实例，同方式币种冲突时隐藏该方式。结账页的聚合入口仍待实现。[限额计算](../src/payment_config/limits.rs)

**会员支付 / 配置和在售套餐（阶段 0347，待验收）。** 支付 store 使用的两个 GET 入口已接入。订阅关闭时套餐列表为空，下架商品不展示，售罄商品仍展示且可售量为零。分组名称跟随请求语言，列表输出高峰时段、倍率和额度字段。支付页面首次加载使用的结账聚合入口仍待接入。[会员读取](../src/user_directory/payment_plans/member.rs)

**支付管理 / 维护订阅套餐（阶段 0346，待验收）。** 原页面的创建、编辑、单项上下架和删除已接入 Rust。写操作使用全局 `payment.plans.write`，检查管理合规确认。调整库存时读取当前冻结量，进行中的订单会阻止删除商品。会员购买及结账仍待接入。[HTTP 契约](../tests/auth_http/payment_orders.rs)

**支付管理 / 订阅套餐列表（阶段 0345，待验收）。** 管理员和具备全局 `payment.plans.read` 的管理密钥可查看在售和下架套餐。列表包含分组、价格、有效期、重置卡、库存总量与可售量。空原价省略，无限库存的可售量为 null。套餐创建、编辑、删除和结账仍待实施。[HTTP 契约](../tests/auth_http/payment_orders.rs)

**订阅管理 / 密钥分配（阶段 0344，待验收）。** 单用户分配和批量分配均接入全局分配权限。仅写密钥收到新订阅或待激活记录的 ID，兼具读取权限时可见订阅字段或待激活记录的七个字段。批量响应保留逐用户状态和部分失败计数。[HTTP 契约](../tests/auth_http/admin_assign.rs)

**订阅管理 / 切换后重试密钥续期（阶段 0343，待验收）。** 携带原幂等键重试时，已核验的旧回执按当前权限返回。同键改天数返回冲突；命中尚未过期且正文无法核验的记录时返回 503，保留订阅到期时间。[跨切换契约](../tests/auth_http/subscription_lifecycle.rs)

**订阅管理 / 密钥调整有效期（阶段 0342，待验收）。** 具有全局 `subscriptions.extend` 权限的管理密钥可延长或缩短单项订阅。仅写密钥收到订阅 ID，同时具备读取权限时返回允许的订阅字段。重放使用相同的字段限制。[HTTP 契约](../tests/auth_http/subscription_lifecycle.rs)

**订阅管理 / 密钥撤销、恢复与重置（阶段 0341，待验收）。** 两种撤销入口共用撤销权限。恢复和单订阅额度重置各有独立权限，仅写密钥收到订阅 ID，同时具备订阅读取权限时返回允许读取的订阅字段。[HTTP 契约](../tests/auth_http/subscription_lifecycle.rs)

**订阅管理 / 密钥读取订阅（阶段 0340，待验收）。** 总表、详情、进度、按分组分页和按用户查询均接入全局订阅读取权限。受限密钥可读取记录标识、有效期、用量窗口、美元用量、分配信息和备注。进度接口沿用原响应。[HTTP 契约](../tests/auth_http/admin_subscription_list.rs)

**用量报表 / 管理密钥（阶段 0339，待验收）。** 全局 `usage.read` 可查询用量明细、统计和单用户用量。受限明细输出上游规定的 60 个字段，关联资源用 ID 表示。单用户用量入口沿用固定版本的兼容响应，返回周期与四个零值；明细和全站统计按实际用量数据查询。[HTTP 契约](../tests/auth_http/admin_usage.rs)

**用户管理 / 密钥读取用户资料（阶段 0338，待验收）。** 用户列表、详情、RPM 状态及单用户自定义属性已接入全局资料读取权限。受限列表与详情按权限返回公开资料、余额和分组字段，列表跳过订阅加载。[HTTP 契约](../tests/auth_http/admin_user_keys.rs)

**用户管理 / 余额调整与流水（阶段 0337，待验收）。** 管理密钥的余额读取权限可分页查看目标用户的钱包流水和累计充值。余额写入权限可调整余额，受限密钥的响应只包含目标用户 ID。重试成功的调整时沿用相同的可见字段。[HTTP 契约](../tests/auth_http/balance_write.rs)

**用户管理 / 平台额度与窗口重置（阶段 0336，待验收）。** 具有全局额度读取权限的管理密钥可查询用户各平台的额度、用量及窗口时间。额度写入权限可保存完整配置，或重置指定平台的日、周、月窗口。[HTTP 契约](../tests/auth_http/admin_user_keys.rs)

**代理管理 / 管理密钥候选列表和详情（阶段 0335，待验收）。** 受限密钥可分页搜索代理、按已有 ID 回显选择、读取单项详情。旧客户端请求无分页参数的全部候选时，从活跃且未过期的代理中随机抽取至多 50 项。受限查询仅取 ID、名称、协议、主机、端口、状态、到期时间。[候选查询](../src/proxies/read/candidates.rs)

**公告管理 / 管理密钥（阶段 0334，待验收）。** 列表、详情和阅读记录使用公告读取权限，创建及修改使用写入权限，删除使用独立删除权限。创建与修改结果保留密钥所属管理员 ID。[HTTP 契约](../tests/auth_http/announcements.rs)

**分组管理 / 密钥读取专属倍率和复合路由（阶段 0333，待验收）。** 全局分组读取权限可查询用户倍率、RPM 覆盖及复合分组的路由清单，沿用管理员页面的数据字段。仅限所选分组的模型读取权限无法访问这两个入口。[权限契约](../tests/auth_http/group_candidates.rs)

**分组管理 / 受限密钥保存模型展示配置（阶段 0332，待验收）。** 具有匹配分组和平台的模型写入规则时，可单独提交展示开关及有序模型列表。接口返回分组 ID、名称、平台和保存后的配置。[HTTP 契约](../tests/auth_http/group_candidates.rs)

**分组管理 / 管理密钥读取分组列表（阶段 0331，待验收）。** 分页列表和全部分组入口支持分组基础读取、模型读取及全局读取权限。受限列表按授权范围计算总数，按 ID 排序，基础行和模型行分别返回对应字段。`/all` 默认筛选活跃分组，显式包含停用分组时继续应用平台及名称筛选。[HTTP 契约](../tests/auth_http/group_candidates.rs)

**分组管理 / 密钥读取分组详情（阶段 0330，待验收）。** 基础分组规则返回 ID、名称、平台和状态；模型查看规则返回 ID、名称、平台及模型展示配置。两种规则都匹配时，沿用上游的模型视图。全局分组读取返回基础分组 DTO，全权限密钥读取管理员详情。[HTTP 契约](../tests/auth_http/group_candidates.rs)

**分组管理 / 已有分组的候选模型（阶段 0329，待验收）。** 编辑已有分组时，受限管理密钥可凭全局分组读取权限或匹配该分组的模型读取规则取得候选 ID。指定平台须与目标分组一致。默认目录读取权限仍只开放两个全局目录。[分组候选契约](../tests/auth_http/group_candidates.rs)

**模型管理 / 读取默认模型（阶段 0328，待验收）。** 管理 API 提供固定上游的 43 条 Antigravity 别名映射和创建分组时的平台候选列表。两项可由具有全局 `models.defaults.read` 权限的管理密钥读取。已有分组的账号模型候选仍按分组单独授权。[权限契约](../tests/auth_http/scoped_keys.rs)

**账号管理 / 历史统计弹窗（阶段 0327，待验收）。** 原页面请求近 30 天的使用历史、总计、峰值、模型和端点分布。后端按站点时区返回有记录的日期，日均指标按有用量天数计算。原页面图表、空状态和迁入账号读回待 Docker 验证。[原弹窗](../frontend/src/components/account/AccountStatsModal.vue)

**账号管理 / 今日统计（阶段 0326，待验收）。** 列表批量读取与单账号读取已接入。以站点时区零点为起点返回请求数、四类 token 总和、账号成本、标准成本和用户实付。批量按账号 ID 返回，保留无用量账号的零值。页面刷新、跨日和归档恢复读回待 Docker 验收。[统计接口](../src/usage_history/admin/today.rs)

**账号管理 / Grok 编辑表单和套餐徽标（阶段 0325，待验收）。** 账号编辑表单每次都会提交客户端工具缓存开关。列表和详情现提供原控件所需的开关值、套餐字段及新旧配额快照摘要。缺失的开关沿用页面默认值，旧数据中显式关闭或类型错误的开关显示关闭。原页面保存后刷新、套餐徽标与运行时缓存效果待分别验收。[原编辑页](../frontend/src/components/account/EditAccountModal.vue)

**账号管理 / Grok OAuth 媒体资格（阶段 0324，待验收）。** 原编辑弹窗先保存账号资料，模式发生变化时再单独保存媒体资格。读取接口返回自动、启用或禁用模式及判定原因。账号资料再次保存、部分保存提示和重开弹窗读回待 Docker 验收。[HTTP 契约](../tests/auth_http/grok_media.rs)

**个人资料 / 接收低余额邮件（阶段 0323，待验收）。** 余额跨阈值后，后台向已验证且启用的额外地址发送金额、阈值和充值链接。原模板含低余额提醒的独立退订链接。入队后修改偏好、原页面停用地址、中英文收信及重复投递均待 Docker 验收。[投递契约](../src/wallet/low_notice/delivery/tests.rs)

**个人资料 / 低余额提醒触发（阶段 0322，待验收）。** 已接通站点和用户开关、个人阈值及额外通知邮箱与原生钱包扣费。首次从阈值或更高余额跌至阈值以下时，已验证且未停用的额外地址进入提醒队列。同一用户、邮箱和 UTC 日期去重。实际收信与退订复核待接入。[扣费触发](../src/wallet/low_notice.rs)

**个人资料 / 额外通知邮箱（阶段 0321，待验收）。** 原页面可申请验证码并提交验证，成功后接口返回更新后的个人资料。验证旧地址保留原顺序、大小写和停用状态；新增地址最多三个。删除与启停继续沿用既有入口。实际收信、原页面操作和重启读回待 Docker 验收。[收信与验证契约](../tests/auth_http/registration_settings.rs)

**系统设置 / 邮件模板编辑器（阶段 0320，待验收）。** 已接入原页面的模板列表、详情、保存、恢复官方版本与草稿预览。13 类事件均保留中英文选项，覆盖记录按事件和语言独立保存。原页面编辑、切换、预览及恢复待 Docker 验收。[HTTP 契约](../tests/auth_http.rs)

**订阅 / 接收到期提醒（阶段 0319，待验收）。** 后台可向当前订阅邮箱发送含分组名、到期时间、剩余天数和退订链接的中英文提醒。收件语言优先使用用户偏好，再检查邮箱偏好。原模板覆盖、从邮件退订和阻止后续提醒均待本地 SMTP 实测。[投递实现](../src/subscriptions/expiry/reminders/delivery.rs)

**邮件 / 公开退订确认页（阶段 0318，待验收）。** 旧邮件中的链接可访问原 GET 入口，签名和有效期通过后返回 HTML 确认页，并记录指定邮箱的订阅到期或低余额提醒偏好。重复点击、过期、事务性邮件和正文转义分别验收。[HTTP 契约](../src/settings/unsubscribe/tests.rs)

**订阅 / 旧实例通知偏好（阶段 0317，待验收）。** 旧实例已退订的邮箱，以及同一订阅、邮箱和提醒窗口已有投递记录的用户，应在迁移后跳过相应提醒。需分别验收入队、实际收信和旧邮件退订链接。[兼容契约](../src/subscriptions/expiry/reminders/tests.rs)

**订阅 / 到期提醒扫描（阶段 0316，待验收）。** 活动订阅到期前 7、3、1 天进入对应提醒窗口。定时任务读取管理员开关与 SMTP 主机，收件人使用订阅所属用户的当前邮箱。页面启停、待发记录和真实收信分别验收。[扫描契约](../src/subscriptions/expiry/reminders/tests.rs)

**系统设置 / 订阅到期提醒（阶段 0315，待验收）。** 管理员可读写原通知设置页的到期提醒开关，默认开启。保存其他选项时保留当前值，公共设置继续只返回上游公开字段。原页面重开与订阅到期前 7、3、1 天的实际收信分别验收。[HTTP 契约](../tests/auth_http.rs)

**系统设置 / 账号限额通知迁入（阶段 0314，待验收）。** 从旧库恢复的管理员设置应显示原开关、收件人顺序和逐项验证、停用状态。旧字符串地址按上游语义显示为未验证，保留重复项。公共设置只公开开关。[迁移演练](../scripts/legacy_candidate_fixture.py)

**账号管理 / 配额告警邮件（阶段 0313，待验收）。** 跨阈值入队后，后台按收件人语言和已保存模板发送邮件，失败后延迟重试。端到端验收从原表单配置开始，逐项核对模板、收件人、金额与投递结果。[本地 SMTP 契约](../src/settings/smtp/quota/tests.rs)

**账号管理 / 配额告警触发（阶段 0312，待验收）。** 已接入付费文本请求跨过每日、每周或总额度剩余阈值时的通知入队。全局开关开启且邮箱已验证、未停用时才生成对应记录。原表单设置到实际收信的完整流程待 Docker 验收。[触发逻辑](../src/accounts/quota/alerts.rs)

**设置及账号管理 / 配额通知（阶段 0311，待验收）。** 原设置页保存全局开关及通知邮箱，原账号表单可保存每日、每周、总额度的固定或百分比阈值。关闭某维度后，再次打开表单应看到该维度配置已清除。实际邮件另行验收。[HTTP 契约](../tests/auth_http/accounts.rs)

**账号管理 / 重置配额用量（阶段 0310，待验收）。** 原操作菜单通过通用接口清零用量后用响应刷新账号行。限额、时区与固定窗口规则继续可读，窗口时间在后续计量时重新建立。原菜单、超限账号重新调度和专属额度入口分别验收。[HTTP 契约](../tests/auth_http/accounts.rs)

**账号管理 / 配额用量与付费文本调用（阶段 0309，待验收）。** 对已启用配额的账号，付费文本结算会更新详情中的总用量及已启用的周期用量。首次跨越阈值记录调度事件，后续账号选择检查配额。页面读回、真实调用、并发超限和重启恢复分别验收。[结算路径](../src/personal_keys/gateway/settlement.rs)

**账号管理 / 配额与固定重置（阶段 0308，待验收）。** 创建及编辑可保存每日、每周限额和时区，详情与列表读取当前用量及重置时间。原表单切换滚动与固定、非法配置反馈及真实请求达到限额后的行为分别验收。[HTTP 契约](../tests/auth_http/accounts.rs)

**账号管理 / 创建上游账号（阶段 0307，待验收）。** 原创建弹窗已有 POST 入口，可提交 OpenCode Go、Zen 的协议、模型规则及通用调度字段，返回脱敏详情。分组选择、代理引用、原弹窗完整操作及各平台专属表单仍需 Docker 验收。[创建契约](../tests/auth_http/accounts.rs)

**账号管理 / OpenCode 批量协议配置（阶段 0306，待验收）。** 上游批量接口可提交账号模式、协议、规则与分协议基址。原批量弹窗未提供这些专属控件，验收时通过 API 提交，在原单账号详情核对模式、协议和规则。[HTTP 契约](../tests/auth_http/account_bulk_update.rs)

**账号管理 / OpenCode Go 与 Zen 协议设置（阶段 0305，待验收）。** 旧账号包导入后，原编辑弹窗可读取模式、协议和有序规则。提交空数组保留显式空表，提交完整凭据对象时省略规则恢复默认表。创建入口和真实模型调用单独验收。[HTTP 契约](../tests/auth_http/accounts.rs)

**账号管理 / 批量模型限制与请求头覆写（阶段 0304，待验收）。** 模型限制可按选择或筛选提交，空映射清除限制，旧推理强度随映射替换。仅改请求头可跨平台选择；批量凭据更新遇到 Spark 影子时返回错误。原弹窗保存、重开及实际转发待 Docker 验收。[HTTP 契约](../tests/auth_http/account_bulk_update.rs)

**账号管理 / 批量代理与自动计费探测（阶段 0303，待验收）。** 批量弹窗可分配或清除代理、开启或关闭探测，支持按选择或按筛选提交。选择 Spark 影子时批量代理变更整批拒绝；选择母账号时更新其影子代理。原弹窗、选择范围、错误反馈及再次打开后的状态待 Docker 验收。[HTTP 契约](../tests/auth_http/account_bulk_update.rs)

**账号管理 / 长上下文计费（阶段 0302，待验收）。** 单账号编辑和批量弹窗可保存 OpenAI 账号开关。Spark 影子继承母账号设置，批量选中影子时返回继承数量。页面操作、文本 WebSocket 选取、实际扣费及历史流水分别验收。[HTTP 契约](../tests/auth_http/account_bulk_update.rs)

**账号管理 / 批量编辑端点能力和 Responses 模式（阶段 0301，待验收）。** 原批量弹窗可提交能力选择及自动、强制 Responses 或强制 Chat Completions 模式。切换到仅嵌入能力后清除强制路由。原弹窗、跨页筛选与实际转发待 Docker 验收。[批量契约](../tests/auth_http/account_bulk_update.rs)

**账号管理 / OpenAI API Key 端点能力（阶段 0300，待验收）。** 详情可读回旧包的布尔映射，原弹窗可用数组保存单项选择，同时选择两项时通过省略字段恢复默认。仅启用向量嵌入的账号应跳过文本 WebSocket 调度。[HTTP 契约](../tests/auth_http/accounts.rs)

**账号管理 / API Key 模型限制与映射（阶段 0299，接口待验收）。** 导入后可在普通详情读回模型映射，提交空映射可清除限制。OpenAI API Key 的紧凑模型映射与推理强度也可读写。原弹窗保存、重开与网关按新映射调用待 Docker 验证。[HTTP 契约](../tests/auth_http/accounts.rs)

**账号管理 / 自动刷新计费快照（阶段 0298，待验收）。** 全局设置与账号开关均启用后，后台扫描选中到期的活动账号；新快照和倍率沿用手动探测的提交路径。原页面开关、运行中关闭、列表刷新和重启后的下一次探测待 Docker 验证。[后台任务](../src/accounts/billing_probe/scheduler.rs)

**账号管理 / 多入口同时刷新计费探测（阶段 0297，待验收）。** 账号详情和批量页同时刷新同一账号时可取得同一次探测的快照。完成后再次刷新会触发新探测。页面关闭、权限撤销及真实请求计数待 Docker 验证。[探测入口](../src/accounts/billing_probe.rs)

**账号管理 / 批量计费探测（阶段 0296，待验收）。** 管理员可提交一组账号，分别取得快照或该账号的错误。输入重复时只返回一项，混合成功和失败时保留选择顺序。原页面选中账号、批量刷新及快照读回待 Docker 验证。[批量契约](../tests/auth_http/accounts.rs)

**账号管理 / 手动计费探测（阶段 0295，待验收）。** 管理员可通过原 POST 接口手动刷新一个账号，无需开启自动探测。账号详情和列表可读取最近快照；非 OpenAI 平台的官方域记为不支持，失败时保留之前的成功数据。页面刷新、重试时间与实际倍率回写待 Docker 验证。[HTTP 契约](../tests/auth_http/accounts.rs)

**账号管理 / 全局探测设置与独立开关（阶段 0294，待验收）。** 原接口可读取及保存探测间隔和全局开关，独立关闭账号探测同步关闭倍率同步。原页面联测、手动探测、快照刷新和定时执行分别验收。[契约](../tests/auth_http/accounts.rs)

**账号管理 / 计费探测与倍率同步设置（阶段 0293，待验收）。** 编辑接口接受原弹窗提交的两个布尔字段，详情与列表返回已保存状态。不支持的平台开启探测会报错；同一请求关闭同步后可保存手动倍率。完整表单、后台任务及其运行结果分别验收。[HTTP 契约](../tests/auth_http/accounts.rs)

**账号管理 / OpenAI WebSocket 请求头覆写（阶段 0292，待验收）。** 已接入直连 API Key 账号。管理员修改生效的握手头后，已有连接在下次提交时应返回路由失效；新连接应使用新值。原实时仪表盘在连接释放后应更新计数。[WebSocket 验收脚本](../scripts/check-realtime.cjs)

**账号管理 / Anthropic 请求头覆写后的网关行为（阶段 0291，待验收）。** 账号导入或编辑后，直连 Messages 与 CountTokens 采用有效覆写，忽略具名空值。CountTokens 根据最终 beta 头决定是否保留上下文管理、回退及回退额度字段。Docker 需从原编辑弹窗保存后实际调用并检查用量。[Messages 验收脚本](../scripts/check-messages.cjs) · [CountTokens 验收脚本](../scripts/check-count-tokens.cjs)

**账号管理 / 请求头覆写（阶段 0290，局部接口待验收）。** 详情可读回小写头名、规范化值和具名空值占位；提交非空凭据对象时可替换或移除覆写。原页面完整表单、模型目录和各协议实际转发分别验收。[HTTP 契约](../tests/auth_http/accounts.rs)

**账号管理 / 导入含登录资料的旧账号包（阶段 0289，待验收）。** 导入结果按行标记无效登录字段，同包有效行可导入。管理员专用查看入口可核对规范化的 TOTP。原多文件弹窗、错误定位及重新导入待 Docker 验收。[混合账号包契约](../tests/auth_http/accounts.rs)

**账号管理 / 登录资料（阶段 0288，接口待验收）。** 普通详情仅返回资料存在标志。管理员可通过原专用接口取回三个登录字段，编辑时可清空单项。完整弹窗、移动端和浏览器生成动态码待 Docker 验证。[接口契约](../tests/auth_http/accounts.rs)

**账号管理 / OpenAI OAuth 套餐及模型编辑（阶段 0287，局部接口待验收）。** 普通账号返回三项字符串映射，支持修改套餐与轮换令牌，详情只显示令牌存在标志。Docker 需从原弹窗验证保存、重开、母账号与影子套餐筛选及实际模型选择。[HTTP 契约](../tests/auth_http/accounts.rs)

**账号管理 / Spark 影子模型配置（阶段 0286，局部接口待验收）。** 影子详情和列表返回自身三项模型配置。管理员可通过单账号更新设置或清除映射，省略凭据对象保留映射。完整弹窗、映射后的实际调用需分别验收。[HTTP 契约](../tests/auth_http/accounts.rs)

**账号管理 / 单账号代理选择（阶段 0285，局部接口待验收）。** 原 PUT 路径可设置或清空代理，单独修改备注保留代理。母账号的显式选择同步到活动 Spark 影子。完整表单仍待接入凭据和平台选项，再从原弹窗验收。[HTTP 契约](../tests/auth_http/accounts.rs)

**账号管理 / 调度、到期及分组编辑（阶段 0284，局部接口待验收）。** 单账号更新可读取并保存调度字段，清空到期时间和负载因子，以空数组移除分组。完整表单还包含代理、凭据及平台字段，原页面联测待接入后执行。[HTTP 契约](../tests/auth_http/accounts.rs)

**账号管理 / 单账号编辑（阶段 0283，局部 API 已接入）。** 名称、备注及响应头配置可经原 PUT 路径更新，显式空扩展对象可清除响应头。普通详情保留凭据存在标志。原编辑弹窗会提交更多字段，页面保存、重开及实际调用仍待联测。[HTTP 契约](../tests/auth_http/accounts.rs)

**账号管理 / 用量记录的上游请求标识（阶段 0282，待验收）。** 对配置响应头的直连 Anthropic Messages 账号，新产生的管理用量记录可展示该标识。未配置、上游未返回或值为空时省略。个人用量列表继续沿用原公开字段；新产生的 WebSocket 记录省略此标识。[页面与接口验收脚本](../scripts/check-messages.cjs)

**账号管理 / 导入后查看上游请求标识响应头（阶段 0281，待验收）。** 账号列表及详情返回原编辑控件所需的有效响应头名称。已有私有配置中的无效值在管理页省略。编辑保存及网关实际采集需另行验证。[HTTP 契约](../tests/auth_http/accounts.rs)

**账号管理 / OpenAI OAuth 账号文件导入（阶段 0280，待验收）。** 原备份仅在 ID Token 中包含套餐时，导入后可用补全的套餐计算列表档位；备份中显式填写的非空资料优先。页面筛选、敏感导出及重导待 Docker 验收。[导入实现及合成样本](../src/accounts/import/openai.rs)

**退出登录 / 切换账号（阶段 0279，待验收）。** 有刷新令牌时提交撤销，无刷新令牌时提交空对象。退出响应在各自路径清除第三方 Cookie，离线退出继续清除本地登录状态。普通浏览器切换账号、原页面重载与实际 Cookie 存储待 Docker 验收。[客户端退出](../frontend/src/api/auth.ts)

**第三方登录 / 邀请注册（阶段 0278，待验收）。** 管理员启用推广、向用户显示推广且要求邀请码时，GitHub、Google 待注册页面可显示现有邀请码输入框。刷新页面重新读取策略。缺失或无效的邀请码允许在会话有效期内更正后重试。[页面](../frontend/src/views/auth/OAuthCallbackView.vue) · [HTTP 契约](../tests/auth_http/email_oauth.rs)

**第三方登录 / 已启用二次认证的已有账号（阶段 0277，待验收）。** GitHub、Google 回调页从地址栏清除临时挑战并显示已有登录弹窗，成功后继续站内跳转，取消返回登录。原菜单及其他回调状态继续沿用。桌面、移动端截图及页面行为待 Docker 验收。[回调页](../frontend/src/views/auth/OAuthCallbackView.vue)

**第三方登录 / 提交新用户注册（阶段 0276，待验收）。** GitHub 和 Google 待注册页面可提交密码及邀请码；后端采用服务商验证过的邮箱并直接返回令牌对。页面提交、登录后跳转、权益读回及失败后重试待 Docker 验收。[浏览器契约](../tests/auth_http/email_oauth.rs)

**第三方登录 / 新用户进入注册选择页（阶段 0275，待验收）。** GitHub 和 Google 回调转向原页面，页面可取得已验证邮箱、服务商、建议昵称与头像。刷新页面可以再次读取。表单提交、建号及后续登录待接入。[浏览器契约](../tests/auth_http/email_oauth.rs)

**第三方登录 / 首次绑定权益（阶段 0274，待验收）。** 管理页开启服务商首次绑定发放后，已有用户成功登录可在余额历史、积分明细、个人并发及订阅页核对权益。历史发放记录参与去重。订阅无法发放时回滚整批权益。[事务契约](../src/auth/email_oauth/first_bind/tests.rs)

**登录 / GitHub 和 Google 资料更新（阶段 0273，待验收）。** 成功回调后，原用户面板可读到补填的用户名。GitHub 优先选登录名，Google 优先选 given_name；平台用户名已有值时继续保留。身份记录更新显示名和头像地址，服务商移除字段后相应资料随之清除。[回调实现](../src/auth/email_oauth/callback.rs)

**登录 / 已有用户首次使用 GitHub 或 Google（阶段 0272，待验收）。** 已验证邮箱唯一匹配且具备登录资格的用户可建立服务商绑定。归档用户保有的主体不能转给同邮箱的新用户。回调重复提交时复查绑定归属；服务商默认权益及资料更新仍待接入。[事务契约](../src/auth/email_oauth/callback.rs)

**登录 / GitHub 与 Google 已绑定身份回调（阶段 0271，待验收）。** 已绑定、邮箱一致且满足资格的非 TOTP 用户可通过回调取得会话。GitHub 优先使用已验证主邮箱，Google 要求已验证邮箱。未知主体、首次绑定及 TOTP 续接仍待接入；错误在前端回调片段展示。[浏览器契约](../tests/auth_http/email_oauth.rs)

**登录与注册 / 迁入的第三方绑定（阶段 0270，数据层待验收）。** 候选库保留 GitHub、Google 各自的主体及用户归属，包括已归档用户。回调、邮箱不符的拒绝行为、归档用户拒绝登录及成功会话仍待接入。[迁移样本](../scripts/legacy_candidate_fixture.py)

**登录与注册 / GitHub 和 Google 授权启动（阶段 0269，待验收）。** 原客户端可获取授权 URL 或直接跳转；已启用动作验证码时需提交对应票据。服务商回调处理、待建号及会话签发仍在范围内。[HTTP 契约](../tests/auth_http/email_oauth.rs)

**系统设置 / 第三方登录，登录与注册页 / 服务商入口（阶段 0268，待验收）。** GitHub 与 Google 配置分别保存；密钥回显为配置状态。公开开关要求已启用且具备 Client ID 和密钥。原页面授权跳转、回调、建号及绑定另行验收。[设置契约](../tests/auth_http/registration_settings.rs)

**认证 / 旧客户端邀请码预检（阶段 0267，待验收）。** `POST /api/v1/auth/validate-invitation-code` 在邀请码开关生效时接受原样码值，区分未找到、不可用和可用，预检不消耗码。该客户端 API 与原注册页实际提交的推广邀请关系分别验收。[HTTP 契约](../tests/auth_http/registration_settings.rs)

**找回密码 → 申请邮件（阶段 0266，待验收）。** 原页面提交邮箱和人机验证凭据。功能开启时，未知、停用和有效账号收到相同提示。有效账号的邮件链接保留前端部署子路径，支持带加号的邮箱。两种语言、自定义模板、实际收信与重置待 Docker 联测。[HTTP 与邮件契约](../tests/auth_http/registration_settings.rs)

**找回密码 → 提交新密码（阶段 0265，待验收）。** 填写新密码并提交重置链接中的邮箱和令牌；过期、已使用或已被替换的令牌返回无效错误。有效提交更新密码并撤销已有会话。找回页的邮件申请和实际投递仍待接入。[提交契约](../tests/auth_http/registration_settings.rs)

**登录与注册 → 仅访问令牌的会话（阶段 0264，待验收）。** 刷新凭据写入失败时，密码登录、注册及通过 TOTP 的用户可凭访问令牌进入面板；访问会话保留数据库撤销检查。前端清除上次登录遗留的刷新信息。[会话契约](../tests/auth_http.rs)

**登录与注册 → 发布模式强制人机验证（阶段 0263，待验收）。** 发布部署要求验证时，无服务商返回 `TURNSTILE_NOT_CONFIGURED`；启用腾讯或阿里云时按对应服务商校验。通行密钥登录继续使用其动作验证规则。[认证实现](../src/settings/captcha/action.rs)

**系统设置 → 用户默认平台配额，注册页 → 新用户配额（阶段 0262，待验收）。** 管理接口读写全局日、周、月限额。邮箱来源中的空字段继承全局限额，零作为显式限额。注册后可通过用户平台配额入口核对快照。[注册契约](../tests/auth_http/registration_settings.rs)

**注册页 → 新用户默认订阅（阶段 0261，待验收）。** 注册完成后按配置顺序处理各组，缺失组跳过，重复来源复用已有记录。同平台首组可直接开通，后续组可在订阅页显示为待激活。[注册契约](../tests/auth_http/registration_settings.rs)

**注册页 → 优惠码，优惠码管理 → 使用记录（阶段 0260，待验收）。** 注册成功后尝试兑换，成功时返回奖励后的余额。名额耗尽仍可完成注册。奖励流水保留优惠码 ID 和发放时备注，删除优惠码后仍可从余额历史和积分明细核对。[HTTP 契约](../tests/auth_http/registration_settings.rs)

**注册页 → 提交与进入用户面板（阶段 0259，待验收）。** 已接入公开注册、邮箱验证码消费及访问和刷新令牌签发。注册提交与发码各自按 IP 每分钟最多五次。默认订阅、平台配额与优惠码入账仍在范围内。[HTTP 契约](../tests/auth_http/registration_settings.rs)

**注册页 → 建号，用户管理 → 初始余额明细（阶段 0258，事务层待验收）。** 新用户继承计算后的并发及 RPM，正初始余额记入赠送批次及流水，批次到期时间沿用固定上游的空值。余额历史和积分明细使用同一流水 ID。公开注册入口仍待接入。[建号契约](../tests/signup_creation.rs)

**注册页 → 新用户默认权益（阶段 0257，事务层待验收）。** 邮箱来源注册发放开启时，来源余额可覆盖为零，正并发和有效期可覆盖全局值，有效订阅列表可替换全局列表；RPM 取全局配置。原页面注册提交和实际发放仍待接入。[权益契约](../tests/signup_defaults.rs)

**系统设置 → 用户默认设置（阶段 0256，待验收）。** 管理页可读写新用户默认并发及 RPM。保存并发时最低取 1，RPM 为 0 表示不限；仅提交其中一项时保留另一项。注册提交和实际限额继承待接入。[HTTP 契约](../tests/auth_http/registration_settings.rs)

**注册页 → 验证码邮件语言（阶段 0255，待验收）。** 请求携带语言提示时优先使用该提示。无提示时按收件邮箱的旧版摘要查找迁入偏好，查不到使用英文。[无语言头的收信契约](../tests/auth_http/registration_settings.rs)

**注册页 → 收取验证码邮件（阶段 0254，待验收）。** 已接入迁入的中英文自定义模板，支持站点、收件人、验证码与有效期占位符。损坏模板触发旧版邮件回退。通知模板管理页及无语言提示时读取收件人偏好仍待接入。[渲染契约](../src/settings/smtp/verification.rs)

**注册页 → 发送邮箱验证码（阶段 0253，待验收）。** 请求通过注册策略和人机验证后入队，页面获得 60 秒倒计时；同一来源每分钟最多五次请求。后台生成并发送六位码。目前按请求语言选择官方中英文邮件，旧库自定义模板和注册提交仍待接入。[页面契约](../tests/auth_http/registration_settings.rs)

**密码登录 → 人机验证（阶段 0252，待验收）。** 启用 Turnstile、腾讯或阿里云验证码时，密码登录在校验密码前验证表单凭据。多家同时启用返回冲突；通行密钥登录沿用上游独立的动作验证范围。[登录契约](../tests/auth_http/captcha_settings.rs)

**系统设置 → 发送测试邮件（阶段 0251，待验收）。** 管理员可提交收件地址、表单 SMTP 和发件人字段。后端生成含站点名称的 HTML 邮件，SMTP 接受正文后返回成功。[投递契约](../tests/auth_http/registration_settings.rs)

**系统设置 → 测试 SMTP 连接（阶段 0250，待验收）。** 管理接口将表单与保存的配置合并，尝试连接和认证后返回结果。测试邮件和注册发码仍待接入。[契约用例](../tests/auth_http/registration_settings.rs)

**系统设置 → 迁入 SMTP 配置（阶段 0249，待验收）。** 候选库构建时读取旧服务的主机、端口、用户名、密码、发件地址、名称和 TLS 开关。旧库的 `smtp_from` 映射到管理页 `smtp_from_email`，密码只显示配置状态。[候选库契约](../scripts/legacy_candidate_fixture.py)

**系统设置 → SMTP 配置（阶段 0248，待验收）。** 管理接口读写主机、端口、用户名、发件地址、名称及 TLS 选项，密码仅返回已配置标志。已有配置收到空主机时保留连接字段；空密码保留原密文。测试连接、测试邮件和验证码实际投递仍待接入。[HTTP 契约](../tests/auth_http/registration_settings.rs)

**注册页 → 邮箱验证码（阶段 0247，存储层待验收）。** 六位数字验证码每个地址 60 秒可重发一次，有效期 15 分钟；五次机会，成功后立即消费。邮件投递、公开发码和注册提交入口待接入。[消费契约](../tests/signup_verification.rs)

**注册页 → 邮箱域名要求（阶段 0246，事务层待验收）。** 精确白名单只允许指定域名，通配白名单允许根域及子域。非空白名单以外的邮箱依配置拒绝或按可注册主域共用一个名额。归档用户释放其占用。[域名契约](../tests/signup_email.rs)

**注册页 → 邮箱去重，用户管理 → 黑名单匹配（阶段 0245，待验收）。** 注册事务可检查保留域、未归档用户的精确邮箱和收件箱别名、迁入黑名单。管理员黑名单匹配使用同一候选索引，继续只返回启用的非管理员。注册页提交仍待接入。[邮箱契约](../tests/signup_email.rs)

**注册页 → 邀请码提交（阶段 0244，事务层已实现）。** 支持主字段 `aff_code` 和旧字段 `invitation_code`。必填绑定与建号共同提交，可选绑定失败保留用户。公开注册路由、验证码和默认注册权益尚待接入。[事务契约](../tests/signup_invitation.rs)

**用户推广 → 绑定邀请人（阶段 0243，待验收）。** 页面提交邀请码后读回绑定结果、双方奖励和最新详情。重复提交同一邀请人的当前码返回已绑定；自邀、循环、已绑定后换绑及邀请人不可用分别处理。[绑定契约](../tests/auth_http/affiliate_code.rs)

**用户推广 → 详情（阶段 0242，待验收）。** 首次打开页面生成个人码；读回可用与冻结额度、实际返利比例、换码次数、绑定奖励和最近 100 名受邀人。列表展示脱敏邮箱，历史返利按当时的接收方累计。[详情契约](../tests/auth_http/affiliate_code.rs)

**用户推广 → 更换邀请码（阶段 0241，待验收）。** 原推广页可提交换码，响应含新码、月度上限、已用及剩余次数和下次重置时间。详情加载、绑定和返利转入仍待接入。[页面操作契约](../tests/auth_http/affiliate_code.rs)

**用户管理 → 余额历史、积分明细（阶段 0240，待验收）。** 两个页面可读取本地邀请绑定奖励，按同一交易 ID 对账。积分明细归入赠送积分增加，保留来源和入账前后的余额快照。[HTTP 契约](../tests/auth_http/balance_history.rs)

**邀请返利 → 绑定奖励批量执行（阶段 0239，待验收）。** 提交任务或查询活动任务时触发后台执行，进度查询读回每个已提交批次。处理双方均未归档的旧关系；已记录一方奖励的关系仅补另一方。新增流水在余额历史及积分明细页的展示待接入。[执行器](../src/affiliates/worker.rs)

**用户管理 → 永久删除迁入用户（阶段 0238，待验收）。** 删除用户支付订单时清空其他用户返利流水中的来源订单，保留对方的金额记录。该用户的钱包历史和对应幂等摘要在同一事务中清除。[页面契约](../tests/auth_http/user_grants.rs)

**邀请返利 → 补发任务进度（阶段 0237，查询待验收）。** 管理员可按任务 ID 读取配置快照、状态、关系数、发放计数及积分、失败信息和起止时间；成功提交与后续查询共用任务行映射。进行中任务的后台推进仍待接入。[查询实现](../src/affiliates/progress.rs)

**邀请返利 → 确认补发（阶段 0236，提交待验收）。** 管理员确认后创建 pending 任务，返回任务 ID、配置快照与预计处理关系数。功能关闭、预览过期和已有活动任务分别返回冲突原因。执行器及任务轮询仍待接入。[提交实现](../src/affiliates/start.rs)

**系统设置 → 邀请绑定奖励（阶段 0235，待验收）。** 管理员可读取和保存邀请人、受邀人各自的奖励积分与有效期。补发预览读取保存后的配置；错误配置返回 400，事务回滚。[设置契约](../tests/auth_http/registration_settings.rs)

**邀请返利 → 绑定奖励补发预览（阶段 0234，待验收）。** 管理员可查看未处理且双方未归档的邀请关系数、双方预估发放次数及积分。预览同时返回确认令牌，记录敏感读取审计。提交任务、发奖和中断续跑待接入。[预览实现](../src/affiliates.rs)

**邀请返利 → 旧钱包发奖记录（阶段 0233，迁移待验收）。** 候选库按旧流水的幂等键摘要定位原流水 UUID，可分别匹配邀请人和受邀人的奖励记录。实际发奖与中断续跑待接入。[钱包导入](../src/bin/easyapi-users/wallet_history.rs)

**邀请返利 → 绑定奖励补发任务（阶段 0232，迁移待验收）。** 候选库导入任务状态、奖励配置快照、处理关系数、双方发放计数与金额、失败信息和起止时间。管理员查询进行中的任务会涉及续跑，查询接口与执行器仍待接入。[任务字段](../src/bin/easyapi-users/affiliates.rs)

**邀请返利 → 历史返利与转入流水（阶段 0231，迁移待验收）。** 候选库迁入归属用户、来源用户和订单、冻结截止时间、转入后的余额快照及两类冲回金额。原页面查询和新流水写入待接入。[字段映射](../src/bin/easyapi-users/affiliates.rs)

**邀请返利 → 旧用户推广档案（阶段 0230，迁移待验收）。** 候选库导入个人推广码、邀请人、邀请人数、返利额度、个人比例、每月换码计数及绑定奖励版本。注册绑定、返利流水及原页面读回仍待接入。[字段映射](../src/bin/easyapi-users/affiliates.rs)

**功能管理 → 推广入口、注册页 → 邀请码（阶段 0229，待验收）。** 管理员可分别设置推广功能和用户可见性。注册页按公开设置显示可选或必填输入框；隐藏入口会同时清除必填规则。[开关联动契约](../tests/auth_http/registration_settings.rs)

**注册页 → 优惠码预检（阶段 0228，待验收）。** 每分钟十次的限额按解析出的客户端地址计数。可信反代后的两个地址可分别预检；启用转发 IP 兼容模式时使用已配置的转发头。[HTTP 契约](../tests/auth_http/promo_validation.rs)

**系统设置 → 面板限流（阶段 0227，待验收）。** 管理员保存限流配置后，可在操作审计查询提交状态及配置正文。读取设置及普通用户鉴权失败均不产生该动作。[页面操作契约](../tests/auth_http/announcements.rs)

**操作审计 → 优惠码管理（阶段 0226，待验收）。** 管理员创建、编辑及删除优惠码后，可按动作查找审计事件。详情中有效 UUID 标识被操作的记录，创建正文的 `code` 显示为 `***`。[页面操作契约](../tests/auth_http/promo_validation.rs)

**操作审计 → 管理密钥操作正文（阶段 0225，待验收）。** 详情可读取递归脱敏后的 JSON。列表继续省略正文。超过 256 KiB 的正文仅记录占位，超长显示内容按 UTF-8 边界截断并附标记。[详情用例](../tests/auth_http/scoped_keys.rs)

**操作审计 → 管理密钥操作查询参数（阶段 0224，待验收）。** 五个生命周期写接口在事件的 `extra.query` 中记录处理后的查询参数。重复参数按原顺序显示，已识别的敏感值显示为 `***`。[详情读回契约](../tests/auth_http/scoped_keys.rs)

**操作审计 → 管理员管理密钥（阶段 0223，待验收）。** 原列表可按动作查询管理员创建、编辑、轮换、撤销和移除密钥的事件。记录最终响应状态；成功编辑包含变更前后的全权标记。已编写包含升权被拒的六事件用例。[契约](../tests/auth_http/scoped_keys.rs)

**系统设置 → 创建与编辑管理密钥（阶段 0222，待验收）。** 支持设置名称、说明、启用状态、到期时间、IP 白名单与授权策略。创建全权密钥及从受限权限提升到全权均需显式确认。创建成功时可取得新凭据，编辑成功时返回更新后的详情。[契约用例](../tests/auth_http/scoped_keys.rs)

**系统设置 → 管理密钥轮换（阶段 0221，待验收）。** 轮换保留 ID、权限、到期时间与启用状态，返回新凭据和密钥详情。已撤销或不存在返回 404，读取旧摘要后记录发生冲突返回 409。[契约用例](../tests/auth_http/scoped_keys.rs)

**系统设置 → 管理密钥撤销与移除（阶段 0220，待验收）。** 撤销会停用密钥并更新时间，已撤销项仍可在列表查看。移除只隐藏已撤销项，保留密钥行与历史操作记录。两个操作均需管理员会话，并按实例开关检查近期二次认证。[契约用例](../tests/auth_http/scoped_keys.rs)

**操作审计 → 管理密钥权限（阶段 0219，待验收）。** 全权管理密钥可查询列表与详情；受限密钥在路由鉴权时收到 403。已通过路由鉴权和合规检查的全权密钥提交清空时收到 `STEP_UP_ADMIN_API_KEY_FORBIDDEN`。管理员会话继续要求当次验证码。[密钥契约](../tests/auth_http/scoped_keys.rs)

**操作审计 → 手动清空（阶段 0218，待验收）。** 原页面提交当次 TOTP 后，管理员会话可清空管理面审计事件并收到删除数量。成功时保留一条清空记录，可从列表查看操作者和删除行数。已编写缺码、未绑定、错误码、重放、成功及留痕失败回滚用例。[接口契约](../tests/auth_http/mfa.rs)

**系统设置 → 操作审计保留天数（阶段 0217，待验收）。** 管理员可读写天数，默认 180 天，0 为永久保留。未提交该字段时保留原值，负数读取为 0。后台任务在服务启动 5 分钟后首次执行，此后每 24 小时清理早于截止时间的事件。[设置用例](../tests/auth_http/audit_retention.rs)

**操作审计 → 管理密钥请求（阶段 0216，待验收）。** 已进入管理密钥鉴权的请求，结束后按实际响应写入 `admin.api_key.request`。摘要匹配后可记录创建者和密钥 ID、名称、全权标记；路由权限拒绝附原因。管理员可用原列表和详情查询，待验证拒绝与成功各一条及字段隔离。[请求契约](../tests/auth_http/scoped_keys.rs)

**操作审计 → 历史事件列表和详情（阶段 0215，待验收）。** 管理员会话可按时间、操作者、认证方式、动作、方法、来源 IP、成功状态或关键字查询。按时间和 ID 倒序分页，列表省略请求正文；详情返回旧库保存的脱敏正文。待验收原页面交互、历史导入和恢复。新增事件采集、保留期清理和现场 TOTP 验证清空仍待接入。[读取接口](../src/audit.rs)

**管理员合规确认 → 回执来源 IP（阶段 0214，待验收）。** 保存确认回执时采用请求开始处理时的转发设置。兼容模式按自定义头、固定代理头及私网回退顺序选址；关闭后使用可信代理链。再次打开合规状态时显示已保存的地址。[回执契约](../tests/auth_http/admin_compliance.rs)

**系统设置 → API Key IP 限制（阶段 0213，待验收）。** 管理设置接口可读写转发头兼容开关与有序的自定义 CDN 头名，公开设置省略两项。空列表清空头名，缺失或 null 保留当前有效值。旧版模式在实际请求中的取值、原页面整表保存仍待接入与验证。[管理设置用例](../tests/auth_http/forwarded_settings.rs)

**优惠码管理 → 管理密钥来源 IP（阶段 0212，待验收）。** 在可信代理链模式下，六个优惠码接口使用同一客户端地址校验白名单并记录最近使用 IP。待 Docker 验证多跳、未受信对端和无效头回退。旧版原始转发头模式及其系统设置仍在范围内。[接口契约](../tests/auth_http/scoped_keys.rs)

**优惠码管理 → 管理密钥写操作（阶段 0211，待验收）。** 全局权限 `promo.write` 对应创建和编辑，`promo.delete` 对应删除。全权密钥支持三项写操作。管理员会话和管理密钥均在实际写事务内复核身份及合规回执；密钥还复核摘要、有效期、来源 IP 和操作权限。[接口契约](../tests/auth_http/scoped_keys.rs)

**优惠码管理 → 受限管理密钥读取（阶段 0210，待验收）。** 全局权限 `promo.read` 已接入列表、详情与领取记录。受限调用领取记录时跳过用户摘要查询。密钥按创建者的有效管理员身份和合规回执检查；来源地址目前使用 TCP 对端。写入权限及操作审计仍待实施。[接口契约](../tests/auth_http/scoped_keys.rs)

**系统设置 → 管理密钥列表（阶段 0209，待验收）。** 管理员会话可读取迁入密钥的前缀、状态、权限策略、IP 限制和使用时间。列表保留已撤销项，排除已移除项。密钥管理写操作及密钥访问业务接口仍待开发。[契约用例](../tests/auth_http/scoped_keys.rs)

**优惠码管理 → 使用记录（阶段 0208，待验收）。** 管理员会话可按原页面分页读取领取记录，按记录 ID 倒序展示。普通在册用户附用户摘要，归档用户保留领取记录和原用户 ID；原页面会回退显示该 ID。权限为 `promo.read` 的受限管理员密钥仍需接入。[查询实现](../src/auth/promo/admin/usages.rs)

**优惠码管理 → 创建、编辑和删除（阶段 0207，待验收）。** 原表单可提交指定码值或由后端生成码值，支持奖励金额、赠送有效期、领取上限、状态、到期时间及备注。编辑保留已使用次数；删除按原外键行为清理该码的领取记录。注册实际到账、使用记录列表及受限管理员访问待接入。[写入实现](../src/auth/promo/admin/write.rs)

**优惠码管理 → 列表与详情（阶段 0206，待验收）。** 原管理员接口已接入按状态和码值查询、分页及五种排序。响应包含余额、赠送有效期、剩余次数计算所需的上限与已用次数、备注和可空到期时间。创建、更新、删除、使用记录与受限管理员访问仍待接入。[读取实现](../src/auth/promo/admin.rs)

**注册页 → 优惠码预检（阶段 0205，待验收）。** 原输入框和 URL 预填调用的 POST 路径已接入。匿名请求按来源 IP 每分钟限十次；同一有效码可重复预览金额。提交注册时的实际领取和后台管理留待后续实现。[契约用例](../tests/auth_http/promo_validation.rs)

**访问设置与公开注册页（阶段 0204，设置接口待验收）。** 管理员可保存注册相关字段。公开接口提供生效值，兼容普通域名、带 @ 前缀域名和通配符，按原顺序去重。注册提交、邮箱发码、域名额度和密码重置的业务入口仍待接入。[契约用例](../tests/auth_http/registration_settings.rs)

**系统设置 → 访问 → 验证码（阶段 0203，待验收）。** 原管理员 PUT 支持三家服务商的开关、参数、地域和凭据变更。写入与现有管理员设置共用事务。服务商响应、核验期间并发修改、权限撤销及原页面整节保存留待 Docker 功能验收。[接口用例](../tests/auth_http/captcha_settings.rs)

**系统设置 → 访问 → 认证来源默认授权（阶段 0202）。** 原管理员接口已接入部分字段保存、配额整体替换和订阅分组校验。原页面会一并提交同节的注册、验证码、OAuth 等配置；整页保存与权限、回滚的功能验收仍待完成。[契约用例](../tests/auth_http/auth_source_settings.rs)

**系统设置 → 认证来源默认授权（阶段 0201，读取待验收）。** 管理员可读取邮箱、OIDC、微信、GitHub、Google、钉钉的余额、赠送有效期、并发、订阅、发放开关与平台配额。LinuxDo 配置只迁入旧值。公开接口返回第三方注册强制邮箱开关。表单保存与实际发放待接入。[设置读取](../src/settings/auth_sources.rs)

**登录与个人资料 → 最近登录和邮箱身份（阶段 0199，待验收）。** 密码、TOTP 和通行密钥成功签发会话时更新最近登录和活跃时间。普通邮箱缺少对应身份时补建已验证记录；已有记录保留原所有者、来源和验证时间。保留域名的合成邮箱跳过回填。管理员用户列表读取更新后的活跃时间。[登录持久化](../src/auth/repo.rs)

**登录页 → 完成通行密钥登录（阶段 0198，待验收）。** 已接入新旧凭据断言验证及会话签发。个人资料页读取迁入凭据登录后的备份状态与使用时间。已准备合成旧凭据签名登录和重放用例，待全量重构后执行。[演练脚本](../scripts/legacy_candidate_fixture.py)

**登录页 → 发起通行密钥登录（阶段 0197，待验收）。** 匿名开始请求已接入站点开关、每 IP 每分钟 20 次限流、腾讯及阿里云动作验证码和 WebAuthn 挑战。原页面完成登录依赖后续断言验签及会话签发。[登录开始](../src/auth/passkeys/login.rs)

**安全设置与登录页 → 验证码配置读取（阶段 0196，待验收）。** 已接入 Turnstile、腾讯和阿里云的公开字段及管理员配置状态。站点密钥配置状态和阿里云 AccessKey ID 仅由管理员设置接口返回。保存修改、服务端验票和通行密钥登录仍待接入。[读取实现](../src/settings/captcha.rs)

**个人资料 → 注册通行密钥（阶段 0195，待功能验收）。** 原表单的开始和完成接口已经接入。沿用迁入的用户句柄，并将当前有效的旧、新凭据列入排除列表。注册成功的原生凭据可在同一列表查看、改名和凭当前密码删除。通行密钥登录和浏览器验收仍待完成。[注册实现](../src/auth/passkeys/registration.rs)

**个人资料 → 通行密钥（阶段 0194，已实现、待验收）。** 已接入迁入凭据的列表、改名和凭当前密码删除。所有者按会话确定；保留创建时间、最近使用时间与备份状态。注册、登录以及原页面桌面与移动端联调仍待完成。[管理接口](../src/auth/passkeys.rs)

**个人资料 → 通行密钥（阶段 0193）。** 候选库已支持加密归档旧用户句柄与凭据。原页面列表、改名、删除、注册及通行密钥登录仍待接入。迁移与功能验收留到全量重构后执行。[迁移记录](migration-report.md)

**用户平台配额 → 网关执行（阶段 0192）。** 已在原生 Anthropic Messages、Token 计数及 OpenAI Responses WebSocket 的余额模式接入平台配额检查，普通分组取分组平台，成功解析的复合路由取目标平台。日、周、月按顺序检查，达到限额返回 429 和 Retry-After。已有付费文本结算路径将平台用量与钱包扣费、回执更新合并提交。功能状态为已实现、待统一验收。[配额实现](../src/personal_keys/gateway/platform_quota.rs)

**用户管理 → 平台配额设置与窗口重置（阶段 0191）。** 管理员会话的全量替换和单窗口重置已接入原 PUT、POST 路径。保留已有平台的计数与起点，对移除的平台软删除，重新添加时创建新行。功能验收待全量重构后执行；受限管理员凭据的只写响应与网关限额执行仍待接入。[写入实现](../src/user_directory/platform_quotas/write.rs)

**用户平台配额（阶段 0190，实现中）。** 普通用户读取自己的配额；管理员可按用户 ID 查看配额与窗口起点。Rust 已接入原 GET 路径、积分与 USD 兼容字段及过期窗口展示。管理员设置、单窗口重置、网关限额执行待接入，功能验收统一安排在全量实现后。[实现](../src/user_directory/platform_quotas.rs)

**账号利润 → 全部历史（阶段 0189）。** 已接入原账号微秒级创建时间。利润列表和详情按来源绑定读取；在已恢复候选库通过原 HTTP 接口核对了跨 UTC 日期的历史起始日。最终功能验收按全量实现后的测试计划执行。[迁移报告](migration-report.md)

**账号利润 → 历史明细与累计值（阶段 0188）。** 在来源一致的迁移候选库中，列表和详情可按绑定的旧账号 ID 读取明细，保留仅有日汇总的日期及负利润。同日有明细时按上游规则重算。累计区间仍依赖目标保存的账号创建时间，本次使用合成原创建日期验证。[测试报告](test-report.md)

**账号利润 → 订阅成本（阶段 0187）。** 新绑定的迁移账号在利润列表、详情及 30 天指标中可读到归档订阅成本。Docker 已验证修改、清空与重放；本轮覆盖原页面调用的 HTTP 接口。旧日汇总、按源账号查询明细、原创建时间仍待接通。[测试报告](test-report.md)

**账号管理 → 原格式导入（阶段 0186）。** 管理员可在迁移候选库导入带来源清单的账号备份，获得旧账号 UUID、目标 UUID 与批次的对应关系。Docker 已验证目标详情可读及重启重放。原账号管理页面仍使用原格式导入，利润历史按新 UUID 读取待验收。[测试报告](test-report.md)

**账号管理 → 带来源标识的原格式备份（阶段 0185）。** 迁移工具调用既有管理员备份接口，将同名账号分别导出；已在 Docker 验证二次验证门控和目标导入。目标 UUID 的持久绑定与利润页归属仍待验收。[测试报告](test-report.md)

**账号管理 → 导入失败与重放（阶段 0184）。** 原格式导入中一行失败时，其余行的目标 UUID 和文件行号已从 Docker 验证；从目标账号读取旧利润历史仍待完成来源配对。[迁移报告](migration-report.md)

**账号利润 → 迁入历史归属（阶段 0183）。** SQLite 候选库和恢复副本均已保存原账号 ID 的利润日汇总和成本设置。原页面按新账号 UUID 读取这批来源记录仍待验收。[迁移报告](migration-report.md)

**账号利润 → 迁入历史归属（阶段 0182）。** 源库预检已验证新旧同名账号、账号改名以及历史数字 ID 的识别，迁入后从原页面按账号读取历史仍待验证。[测试报告](test-report.md)

**账号利润 → 多页排序（阶段 0181）。** 已通过 Rust HTTP 接口验证 1001 个账号的完整翻页、档位筛选末页和并发修改成本后的排名。原页面桌面与手机操作证据见阶段 0180。[测试报告](test-report.md)

**账号利润 → 列表、订阅成本及详情弹窗（阶段 0180）。** 已在桌面和手机浏览器通过原列表编辑成本并核对列表刷新与详情金额。手机宽度下三列随表格横向滚动，操作按钮可见并可点击。源库历史日汇总和大批量场景继续单列。[测试报告](test-report.md)

**账号利润 → 筛选、排序和翻页（阶段 0179）。** 已用上游 PostgreSQL 核对状态优先级、到期及档位组合、周配额排序与显示、未设成本和高精度金额跨页次序。Rust 列表及原页面仍待验收。[测试报告](test-report.md)

**账号利润 → 详情和历史（阶段 0178）。** 已从管理员接口验证原生用量生成六个统计窗口、历史翻页、用量清理后的保留和订阅成本覆盖。原列表入口、弹窗联调和旧库迁入对账继续单列验证。[测试报告](test-report.md)

**账号利润 → 历史日明细（阶段 0177）。** 已验证固定上游在用量清理后读取已存日汇总的规则，以及日利润的独立舍入。Rust 详情、列表和原页面仍待验证。[测试报告](test-report.md)

**账号利润 → 编辑订阅成本（阶段 0176）。** 已从 Rust 写入接口验证保存和清空、权限、数值精度及归档处理。原列表和弹窗读取接口以及从 UI 编辑后的自动刷新待验证。[测试报告](test-report.md)

**账号利润（阶段 0175）。** 收入、用量成本、订阅成本、历史分页及归档后的可见性已经固定上游数据库契约验证。原列表、详情弹窗和订阅成本编辑均在重构范围，Rust 端仍待接入。[测试报告](test-report.md)

**账号管理 → 按订阅档位批量修改和导出（阶段 0174）。** 桌面跨页全选后批量禁用调度，手机按档位更新优先级并下载文件。选中 ID、实际写入、文件内容和重启后状态已用 1001 个匹配账号和一个对照账号验证。[测试报告](test-report.md)

**账号管理 → 订阅档位筛选（阶段 0173）。** 原页面在 390px 和 1280px 下均可选择 Team Plus (1)。导入的两个账号中只显示匹配的 OAuth 父账号，API 返回总数 1。利润页使用同一选项查询，但该页的利润数据和操作仍待验收。[浏览器脚本](../scripts/check-proxy-export.cjs)

**账号管理 → 原格式文件导入（阶段 0172）。** 手机布局导入含 OAuth 档位输入和 API Key 账号的固定上游导出包，重启后复导字段已对账。档位下拉框及筛选行为仍待 Rust 接入。[测试记录](test-report.md)

**账号管理、账号利润 → 订阅档位筛选（阶段 0171）。** 两个既有页面共用管理员档位查询，按平台展示可选档位与账号数。固定上游统计已验证；Rust 查询、账号筛选和两个页面的端到端操作仍待验收。[账号表格筛选](../frontend/src/components/admin/account/AccountTableFilters.vue) · [利润页](../frontend/src/views/admin/AccountProfitView.vue)

**用户管理 → 删除曾处理他人订单的管理员（阶段 0170）。** 已在 HTTP 集成测试中验证取消、归档、降级和删除。重新打开数据库后，订单所有者访问已归档订单得到 404，两条事件保留历史操作人，释放的库存保持原值。[流程测试](../tests/auth_http/payment_orders.rs)

**用户管理 → 永久删除与历史退款（阶段 0169）。** 从固定 PostgreSQL 生成的 0087 候选库在删除退款申请人后，其他用户的退款仍保留原申请人 ID 与金额。已在恢复副本和重启后验证。[测试报告](test-report.md)

**用户管理 → 迁入用户永久删除（阶段 0168）。** 原页面使用的管理员删除 API 已在包含历史账务的恢复副本上验证。目标用户的余额、流水、冻结款、个人 Key、用量和订单记录清除，其他所有者的数据逐行对账通过。历史操作人引用的剩余差异见[迁移报告](migration-report.md)。

**用户管理 → 批量永久删除的二次认证（阶段 0167）。** 同一批次共享验证码弹窗。取消时保留需验证的选择，验证通过时只重试收到挑战的用户。普通失败项保留勾选，成功项移出选择。桌面取消与手机完成挑战已在 Docker 验证。[测试记录](test-report.md)

**用户管理 → 单用户永久删除的二次认证（阶段 0166）。** 已开启敏感操作验证时，从原确认框提交会打开 TOTP 弹窗。取消后用户仍可访问自己的账号，验证成功后只重试已确认的目标。批量删除开启二次认证的流程仍待验收。[浏览器断言](../scripts/check-user-purge-step-up.cjs)

**用户管理 → 批量永久删除（阶段 0165）。** 桌面与手机布局各勾选四名用户，管理员账号被拒绝后仍保持勾选，另外三名用户从列表移除。将失败账号改为普通用户后，再次确认只提交该账号。[浏览器验收](../scripts/check-user-purge.cjs)

**用户管理 → 单条永久删除（阶段 0164）。** Rust 已接通原删除确认弹窗。管理员在桌面、手机布局删除新建用户后，列表刷新，旧会话失效，重启后无法通过归档恢复。原批量入口继续按单用户调用，混合成功与失败的端到端重试待验证。[浏览器测试](../scripts/check-user-purge.cjs)

**用户管理 → 永久删除与批量删除（阶段 0163，上游行为已验证）。** 原界面的单条删除调用 `DELETE /api/v1/admin/users/{id}`，批量删除先去重，再按每组三个请求执行，并保留失败的选择供重试。上游路由应用二次验证，服务拒绝删除管理员。永久删除和历史归档恢复是两个独立入口。Rust 永久删除、原确认弹窗与二次验证的端到端验收待完成。[原客户端](../frontend/src/api/admin/users.ts) · [上游存储契约](../scripts/legacy_user_purge_test.go)

**用户管理 → RPM 状态（阶段 0162）。** 管理员接口返回用户在当前分钟的请求数、用户限额及各主分组的用量和限额来源。按 Key ID 倒序取前 1000 把未删除 Key，再将主分组去重并按 ID 排序。没有主分组时返回 `per_group: null`。固定版本的 Vue 源码中未找到该查询的调用点。[Rust 查询](../src/user_directory/rpm_status.rs) · [契约测试](../tests/auth_http/admin_user_keys.rs)

**用户管理 → 批量等级资料的旧库兼容（阶段 0161）。** Docker 候选库与备份恢复副本均已用普通用户和管理员会话检查访问权限。两名迁入用户的等级、档位和消费窗口逐项对照 PostgreSQL。受限管理员密钥另行验收。[对账用例](../scripts/legacy_access_fixture.py)

**用户管理 → 批量查询等级资料（阶段 0160）。** 固定版本管理员客户端提供 `getLevelProfiles`，Vue 源码中只找到定义和导出。接口按首次出现顺序返回用户资料，包含七天消费、所分配规则的窗口消费、当前档位和倍率。等级规则编辑页面单独验收。[原客户端](../frontend/src/api/admin/users.ts) · [契约测试](../tests/auth_http/user_levels.rs)

**用户管理 → 分组列 → 替换专属分组（阶段 0159）。** 在列设置显示「分组」，展开用户的专属分组，选择待替换的分组，再在原弹窗选择新分组并确认。成功后显示迁移的 Key 数并刷新用户列表。目标必须是活跃的专属标准组。主分组或有序分组列表中命中的未删除 Key 每把计一次。[原弹窗](../frontend/src/components/admin/user/GroupReplaceModal.vue) · [HTTP 契约](../tests/auth_http/user_grants.rs)

**用户管理 → 用户订阅列表（阶段 0158）。** 原管理员客户端提供 `listByUser`，当前源码只找到方法定义和导出。接口按创建时间倒序返回指定用户的所有未撤销订阅，忽略分页，包含分组和卡片摘要，省略用户与分配人的嵌套资料。[原客户端](../frontend/src/api/admin/subscriptions.ts) · [契约测试](../tests/auth_http/admin_subscription_list.rs)

**分组管理 → 分组订阅列表（阶段 0157）。** 原管理员客户端提供 `listByGroup`，本版只找到方法定义与导出。管理员可以按创建时间倒序分页查询组内未撤销订阅。结果含用户、分组、重置卡摘要及分配人 ID。原订阅管理总表的撤销和恢复操作另在桌面和手机回归。[原客户端](../frontend/src/api/admin/subscriptions.ts) · [契约测试](../tests/auth_http/admin_subscription_list.rs)

**分组管理 → 分组 API Key 列表（阶段 0156）。** 原管理员客户端提供 `getGroupApiKeys`，本版前端只找到定义和导出。查询按主分组或有序分组列表匹配，以 Key ID 降序分页。每项附所属用户摘要，`group_ids` 沿用上游在这个接口中返回的主分组投影。[原客户端](../frontend/src/api/admin/groups.ts) · [HTTP 契约](../tests/auth_http/admin_groups.rs)

**分组管理 → 容量（阶段 0155）。** 桌面 1280px 与手机 390px 的原页面均显示测试组的并发 0/7、会话 0/3、RPM 0/23，同页用量仍正确。共享账号对每个绑定组分别贡献上限，暂停、冷却和自动暂停的到期账号从容量中排除。并发使用网关活动快照；会话与 RPM 已用量沿用可选缓存缺席时的上游默认值，非零用量待接入。[页面验收](../scripts/check-group-usage.cjs)

**分组管理 → 创建 OpenAI 分组 → 允许访问 Live（阶段 0154）。** Linux Docker 下，管理员在原表单打开 Live 时看到「当前服务端不支持 Live」。点「取消」后开关仍关闭，点「仍然开启」后草稿开启。两个视口分别用鼠标和触摸验证，均未提交表单。[浏览器验收](../scripts/check-group-live.cjs)

**分组管理 → 动态倍率规则摘要（阶段 0153）。** 原管理员客户端提供 `getDynamicRateUsage`，在本版前端只找到定义和导出。服务端按原配置顺序返回规则窗口、折扣、个人额度及兼容状态。分组详情继续省略历史等级字段。[原客户端](../frontend/src/api/admin/groups.ts) · [HTTP 契约](../tests/auth_http/admin_groups.rs)

**分组管理 → RPM 覆盖（阶段 0150、0151）。** 在原弹窗修改已有用户，1280px 桌面保存 17，390px 手机保存 0，重开和重启后均可读取。两个视口均验证搜索用户、添加 RPM 为 23 的草稿、撤销、重新添加和保存。点击「清空全部」立即删除该组 RPM 配置，重开后列表为空，数据库保留历史倍率和用户。[浏览器测试](../scripts/check-group-rpm.cjs)

**分组管理 → 用量（阶段 0149）。** 桌面表格和手机卡片验证了同一分组的今日、昨日、累计实际扣费，分别显示 1.25、2.50 和 7.75 积分。容量列和实时能力单独验收。[原页面浏览器测试](../scripts/check-group-usage.cjs)

**账号管理 → Gemini API Key → 同步上游模型（阶段 0145）。** 管理员在原新建表单预览模型，也可在编辑已有账号时手动同步。桌面点击和手机触摸均显示了模拟供应商返回的模型 ID，并去除了 `models/` 前缀。[浏览器验收](../scripts/check-account-model-discovery.cjs)

**账号管理 → 编辑账号 → 同步上游模型（阶段 0144）。** 管理员可从原 OpenAI API Key 编辑弹窗重新读取供应商目录。桌面、手机分别同步到模型；第二次发现的新模型出现在编辑草稿中。此次验收覆盖模型目录和能力快照写入，表单白名单的手动保存仍待独立验收。[Docker 验收](../scripts/check-account-model-discovery.cjs)

**账号管理 → 新建账号 → 同步上游模型（阶段 0143）。** 桌面和手机的原 OpenAI API Key 表单均可用草稿凭据预览模型，结果出现在白名单选择器，关闭表单后账号总数保持不变。已有账号的手动同步另列验收。[原表单](../frontend/src/components/account/CreateAccountModal.vue) · [Docker 验收](../scripts/check-account-model-discovery.cjs)

**账号管理 → 测试连接 → 并发查询和取消（阶段 0142）。** 多个管理员请求同一账号配置的模型目录时，共享正在进行的加载。供应商返回 503 后普通查询显示账号映射，直连查询显示默认目录。关闭请求后，已开始的加载仍可供后续请求使用。[Docker 验收](../scripts/check-account-model-discovery.cjs)

**账号管理 → 测试连接 → OpenAI API Key 模型发现（阶段 0141）。** 模型目录未命中时查询供应商。桌面和手机原弹窗都能在重启后看到新发现的模型。404/405 且具有有效映射目标时可以生成配置目录，临时错误后下次打开仍可重试。[Docker 验收](../scripts/check-account-model-discovery.cjs)

**账号管理 → 测试连接 → 已导入的 OpenAI 模型目录（阶段 0140）。** 从原账号数据格式导入带目录快照的 API Key 账号后，管理员在桌面和手机的原弹窗均可看到上游自定义模型。凭据指纹失配时跳过快照。缓存缺失后的联网发现仍待实施。[浏览器验收](../scripts/check-account-homepage.cjs)

**账号管理 → 测试连接 → 选择模型（阶段 0139）。** 管理员从 Spark 影子行菜单打开原测试弹窗，在桌面和手机均能看到该账号映射的 Spark 模型。接口可读取内建目录、账号映射，或通过 `direct=true` 临时跳过映射。实时目录发现和点击测试后的模型调用仍在验收范围内。[弹窗](../frontend/src/components/admin/account/AccountTestModal.vue) · [桌面和手机验收](../scripts/check-account-homepage.cjs)

**账号管理 → Spark 影子账号（阶段 0137）。** 原列表和详情可读取父账号的邮箱、方案、隐私模式、订阅到期日与 ChatGPT 账号 ID。桌面和手机列表已验证邮箱、提示文本和平台列的到期日。创建影子账号的菜单操作另列验收。[Docker 脚本](../scripts/check-account-homepage.cjs)

**账号管理 → 账号名称与主页链接（阶段 0136）。** 管理员可从导入的 API Key 账号名称取得站点主页链接。原界面从 `credentials.base_url` 取站点来源，完整上游路径用于配置。平台列显示到期日，类型列显示方案及隐私状态。[原页面](../frontend/src/views/admin/AccountsView.vue) · [展示用例](../frontend/src/views/admin/__tests__/AccountsView.sparkShadow.spec.ts)

**个人 API Key 的历史逐日用量（阶段 0135）。** 已在旧库候选与恢复副本核对同一用户、同一把 Key 的逐日记录，覆盖缓存读写 token 和十位小数成本。[迁移验收](test-report.md)

**个人 API Key 的逐日用量（阶段 0134）。** 原客户端的 `getMyApiKeyDailyUsage` 可查询本人的一把 Key，默认最近 30 个自然日，最长 90 天。当前在前端源码只找到方法声明和导出。逐日数据按 HTTP 契约验收；现有仪表盘与 Key 列表分别做桌面和手机回归。[原客户端](../frontend/src/api/usage.ts) · [Docker 验收](../scripts/check-user-usage-dashboard.cjs)

**用户 API Key → 列表用量（阶段 0133）。** 原桌面和手机列表均按当前页的 Key ID 批量请求用量，保留自己的未使用 Key 的零值。已删除和其他用户的 Key 不进入返回集合。[页面验收](../scripts/check-user-usage-dashboard.cjs)

**用户仪表盘 → 用量统计与 API Key 趋势（阶段 0132）。** 普通用户可查看自己的累计及今日用量、Key 数量和趋势，筛选单个 Key。桌面和手机均已从原页面切换 Key，费用、并发和时间分桶另由 HTTP 测试核对。[页面验收](../scripts/check-user-usage-dashboard.cjs)

**用量记录 → 日期范围。** 原页面在桌面和手机布局均可取消最近七天草稿、应用新日期并重新读取用量。跨午夜后重开时的日期上限和快捷范围另由组件测试覆盖。[阶段 0131 验收](test-report.md)

**访问与用户设置 → 用户和重查询配额（阶段 0130）。** 管理员从原设置表单保存阈值后，一个普通用户的多个登录会话共用普通配额，用量查询同时消耗重查询配额。桌面和手机布局均已核验。[验收记录](test-report.md)

**访问与用户设置 → 历史限流配置（阶段 0129）。** 管理员在首次候选库和备份恢复库分别用原桌面和手机布局查看总开关、三档阈值和管理员豁免。迁移保留了旧实例的关闭状态。[验收记录](test-report.md)

**访问与用户设置 → 面板 API 限流（阶段 0128）。** 管理员从原桌面及手机页面修改公共 IP 每分钟配额，服务重启后保留最后一次保存的值。公网直连客户端访问公开设置与公开公告共用计数。认证用户、重查询配额与管理员豁免可保存，执行仍待接入。[浏览器验收](../scripts/check-panel-rate-settings.cjs)

**公告管理 → 迁移后的阅读状态（阶段 0127）。** 管理员在桌面候选库和手机恢复库均可从原阅读状态弹窗查到旧用户的阅读日期，页面请求保留微秒精度。[迁移验收](test-report.md)

**公告管理 → 阅读状态（阶段 0126）。** 原桌面和手机弹窗可搜索目标用户并显示是否符合展示条件及历史阅读时间。普通用户访问管理接口返回 403。[页面验收](../scripts/check-announcement-inbox.cjs)

**登录后公告 → 定向展示、弹窗与已读（阶段 0125）。** 桌面管理员和手机普通用户均从原弹窗标记同一公告为已读。个人未读列表随操作更新，两位用户的阅读状态独立。定向规则另有接口测试覆盖订阅到期、当前等级、用户 ID 和余额门槛。[页面验收](../scripts/check-announcement-inbox.cjs)

**公告管理 → 编辑公告（阶段 0124）。** 桌面表格和手机卡片均可打开原编辑表单。仅修改正文时，页面只提交 `content`，匿名接口读回同一公告的新正文。[页面验收](../scripts/check-announcement-publish.cjs)

**公告管理 → 创建公告（阶段 0123）。** 桌面与手机管理员使用原表单设置标题、正文、生效状态及横幅模式后发布。匿名接口可读回对应公开横幅。定向规则、静默草稿及时间窗口的接口用例另见测试报告。[页面验收](../scripts/check-announcement-publish.cjs)

**公告管理 → 删除公告（阶段 0121）。** 管理员在桌面表格及手机卡片打开原确认框。取消后横幅继续公开展示，确认后管理列表及公开接口均移除该条。管理详情按 UUID 查询。重复删除有效 ID 可重试。[浏览器验收](../scripts/check-admin-announcements.cjs) · [契约测试](../tests/auth_http/announcements.rs)

**公告管理 → 公告列表与预览（阶段 0120）。** 管理员可搜索标题或正文，按状态筛选，对结果排序、分页，并从原桌面表格或手机卡片打开 Markdown 预览。未登录及普通用户的管理列表请求分别返回 401、403。[浏览器验收](../scripts/check-admin-announcements.cjs) · [HTTP 用例](../tests/auth_http/announcements.rs)

**登录页 → 访客公告横幅（阶段 0119）。** 原页面读取公开横幅，显示标题与正文摘要。桌面和手机访客关闭横幅后，同一标签页刷新继续隐藏；定向内容从服务端响应中排除。[页面验收](../scripts/check-public-banners.cjs)

**用户仪表盘 → 分时优惠（阶段 0118）。** 原卡片展示每个活跃分组的一条当前优惠、折扣、截止时间及本人的参与状态。桌面管理员看到可参与活动，手机普通用户看到同一活动及未达消费门槛的提示。[页面验收](../scripts/check-dynamic-offers.cjs)

**用户仪表盘 → 消费等级（阶段 0117）。** 已接入本人等级、规则窗口消费、当前档位及完整进度列表。原页面在 1280px 管理员和 390px 普通用户视口均已核对档位并打开完整进度。相邻的分时优惠列表另行验收。[页面验收](../scripts/check-level-dashboard.cjs)

**用户管理 → 分组（阶段 0115）。** 专属分组选择弹窗仅在当前目录加载成功后允许保存。桌面和手机均已验证加载中、失败、重新打开后保存；成功提交只更新用户可用分组。[测试与截图](test-report.md)

**个人资料 → 登录方式 → OIDC 开关与名称（阶段 0114）。** 由实际公开设置决定原按钮的可见性及名称。在桌面管理员和手机普通用户页面均核对自定义名称并点击；数据库显式关闭后，手机资料页保留名称并隐藏按钮。[页面测试](../scripts/check-binding-start.cjs)

**个人资料 → 登录方式 → 发起第三方绑定（阶段 0113）。** 原按钮先请求短时 Cookie，再导航至提供方入口。本地 Docker 已测试 OIDC 按钮的这两步以及退出清理，覆盖桌面管理员和手机普通用户。提供方设置使用测试值，授权、回调、绑定持久化与解绑仍待接入。[页面测试](../scripts/check-binding-start.cjs)

**个人资料 → 头像与昵称来源（阶段 0112）。** 原页面显示匹配第三方身份的来源。1280px 管理员与 390px 普通用户均看到微信昵称来源，保存手动修改的昵称并刷新后，来源提示消失。头像来源和多提供方优先级另有 HTTP 用例。[页面验收](../scripts/check-profile-sources.cjs) · [接口用例](../tests/auth_http.rs)

**个人资料 → 登录方式 → 邮箱（阶段 0110）。** 原页面可显示本人邮箱的绑定状态。没有显式邮箱身份时，普通地址显示已绑定，第三方占位地址显示未绑定。本地 Docker 已覆盖桌面管理员及手机普通用户。[页面验收](../scripts/check-email-binding.cjs)

**个人资料 → 历史头像（阶段 0109）。** 候选库按用户 ID 保留原头像，归档用户和活动用户可以拥有同一邮箱且分别保留各自头像。第三方身份和头像来源标签仍待接入。[迁移实现](../src/bin/easyapi-users/user_attributes.rs)

**个人资料 → 头像（阶段 0108）。** 原控件可选择图片、预览、保存、替换或清除头像。390px 普通用户与 1280px 管理员在本地 Docker 完成两次保存并刷新核对，清除后恢复首字母显示。旧站头像迁入及来源标记仍待接入。[页面验收](../scripts/check-profile-avatar.cjs)

**个人资料 → 余额提醒 → 已保存的通知邮箱（阶段 0107）。** 支持启用、停用和移除本人已有地址，删除最后一项后原控件显示空列表。手机普通用户使用旧字符串格式、桌面管理员使用已验证的对象格式，分别完成启停、移除和刷新。[页面验收](../scripts/check-notify-emails.cjs)

**个人资料 → 余额提醒（阶段 0106）。** 用户可在原表单保存个人阈值、清空以恢复系统默认值、关闭及重新启用个人提醒。手机普通用户和桌面管理员均已在 Docker 中完成操作并刷新核对。[浏览器验收](../scripts/check-balance-notice-settings.cjs)

**个人资料 → 余额提醒（阶段 0105）。** 候选库沿用旧站余额提醒开关、默认阈值和充值链接。旧站开关只有小写 `true` 表示开启。原个人资料页的桌面及手机操作见阶段 0104。[迁移实现](../src/bin/easyapi-users/balance_notices.rs)

**个人资料 → 余额提醒（阶段 0104）。** 管理员可通过原设置接口配置站点开关、默认阈值和充值链接。原个人资料页按公开开关显示提醒卡片，无个人阈值时显示系统默认值。已在手机普通用户和桌面管理员视口验证启用及关闭。运营设置页整组保存、个人偏好写入及邮件投递继续单列验收。[浏览器检查](../scripts/check-balance-notice-settings.cjs)

**个人资料 → 余额提醒（阶段 0103）。** 打开原个人资料页时，`GET /api/v1/auth/me` 返回当前用户保存的提醒开关、阈值类型、阈值及额外通知邮箱。Docker 已验证原页面取得默认值。站点级显示开关、保存设置、验证地址及实际邮件投递仍待验收。[页面检查](../scripts/check-profile-password.cjs)

**个人资料 → 修改密码 → 迁入的双因素管理员（阶段 0102）。** 改密后，管理员使用新密码与原验证器登录。改密前尚未完成的登录挑战失效。另目录恢复后仍需原验证器，登录得到同一用户 ID 和管理员角色。本阶段通过 Docker HTTP 接口验收，页面操作见阶段 0100。[迁移演练](../scripts/legacy_candidate_fixture.py)

**个人资料 → 修改密码 → 迁入用户（阶段 0101）。** 固定上游 PostgreSQL 合成普通用户在 SQLite 候选库中使用原密码完成改密，原有两个会话失效。新目录恢复后使用新密码登录，角色、状态和余额与改密前一致。本阶段走原 HTTP 接口，原表单的桌面与手机操作见阶段 0100。[迁移验收](../scripts/legacy_candidate_fixture.py)

**个人资料 → 修改密码（阶段 0100）。** 已登录用户在原表单填写当前密码、新密码及确认值。旧密码错误时可继续提交，成功后表单清空，新密码可用于重新登录。Docker 已覆盖手机普通用户和桌面管理员。[浏览器验收](../scripts/check-profile-password.cjs)

**使用说明 → 编辑与阅读（阶段 0099）。** 管理员在原编辑器预览 Markdown、打开发布开关并保存；独立登录的普通用户在原阅读页看到标题及更新时间。已在本地 Docker 的 1280px 和 390px 视口验证。[浏览器验收](../scripts/check-usage-guide.cjs)

**系统设置 → 访问控制 → 前端地址（阶段 0098）。** 管理员可通过设置接口修改地址。在原页面展开邮箱验证和密码重置选项后，输入框显示保存的值。1280px 和 390px 均已覆盖。页面底部按钮保存整组访问控制设置仍待接入。[浏览器检查](../scripts/check-mcp-config.cjs)

**用户设置 → MCP → 授权页地址（阶段 0097）。** 客户端通过授权服务器发现文档取得原页面 `/oauth/mcp/authorize` 的地址。前端和 API 分开部署时，授权页可带前端站点的子路径；注册、交换和撤销端点继续使用 API 站点。本阶段验证了发现文档，用户提交授权的流程仍待接入。[Docker 检查](../scripts/check-mcp-config.cjs)

**用户设置 → MCP → 连接地址的客户端发现（阶段 0096）。** 页面继续显示部署配置的地址。客户端读取受保护资源元数据时，根路径入口和资源专用入口均返回配置的资源、授权服务器、范围、凭据传递方式及服务名称。两个入口的关闭态与公开跨域预检已在 Docker 验证。[协议与页面测试](../scripts/check-mcp-config.cjs)

**用户设置 → MCP → 连接地址（阶段 0095）。** 配置公开地址后，已登录用户可在原页面查看并复制地址。配置为空时显示重试操作。1280px 和 390px 均验证了两种状态。[原页面](../frontend/src/views/user/MCPView.vue) · [浏览器测试](../scripts/check-mcp-config.cjs)

**用户设置 → MCP → 授权记录（阶段 0094）。** 在原页面查看自己授权过的客户端、权限范围、有效期与最近使用时间。撤销确认窗可取消或确认，确认后刷新仍显示已撤销。跨用户撤销返回 404。页面顶部的连接地址另列验收。[桌面和手机测试](../scripts/check-mcp-grants.cjs)

**系统设置 → 访问控制 → 注册邮箱黑名单（阶段 0093）。** 原编辑器可保存完整名单，查看命中的启用中普通用户，暂缓后再次检查，确认时显示实际禁用人数。Gmail 与 Googlemail 的别名可命中同一收件箱，其他域名保留本地部分的点号。1280px 与 390px 均验证保存后仍可访问、确认后原用户会话被拒绝。[原页面](../frontend/src/views/admin/SettingsView.vue) · [Docker 浏览器验收](../scripts/check-email-blacklist.cjs)

**管理员 → 用户管理 → API Keys → 管理分组（阶段 0092）。** 在原弹窗选择多个分组并保存，顺序按选择先后保留。清空选择解除该 Key 的绑定，用户原有的访问权限保留。桌面与手机已实际操作。[Docker 验收](../scripts/check-admin-key-groups.cjs)

**管理员 → 用户管理 → 行内菜单 → API Keys（阶段 0091）。** 桌面表格与手机卡片均可从原菜单查看选中用户的 Key 名称、状态和凭据缩略显示。切换或关闭弹窗时清除旧结果。普通用户访问管理员接口返回 403。弹窗内的分组保存仍待接入。[原弹窗](../frontend/src/components/admin/user/UserApiKeysModal.vue) · [Docker 页面验收](../scripts/check-admin-user-keys.cjs)

**范围按本页开头的维护者决定执行。** 下表的阶段只决定先做什么。实例关闭的功能保留原开关；尚未实现或测试失败的功能留在验收清单中。完整重构验收后，再由维护者使用[精简评估表](scope-checklist.html)决定取舍。本轮无需勾选。

**如何看进度：** [页面范围检查脚本](../scripts/check-ui-scope.sh)核对原视图、组件是否保留，以及路由、侧栏、开关文件是否有差异。页面能否用原权限完成原操作，以[测试记录](test-report.md)为准，不能用文件数代替。

**管理员 → 账号管理 → 批量编辑 → 计费倍率（阶段 0090）。** 可勾选账号或编辑当前筛选结果，在原弹窗启用计费倍率，输入小数或零。取消后重开，先前的草稿已清除。成功后可从列表、详情和原账号导出文件核对倍率。选择包含启用上游计费倍率同步的账号时，服务端返回冲突及受影响数量。[原弹窗](../frontend/src/components/account/BulkEditAccountModal.vue) · [Docker 页面验收](../scripts/check-account-bulk-rate.cjs)

**管理员 → 账号管理 → 批量编辑 → 并发、优先级、负载因子和状态（阶段 0089）。** 桌面端勾选账号、手机端按搜索结果打开同一个原弹窗，四个字段可独立启用。只改账号状态时保留手动调度开关。负载因子留空时原页面提交 0，已保存的正值会保留。取消后重新打开可重新填写。[原批量编辑弹窗](../frontend/src/components/account/BulkEditAccountModal.vue) · [桌面和手机验收](../scripts/check-account-bulk-fields.cjs)

**管理员 → 账号管理 → 批量编辑 → 分组（阶段 0088）。** 勾选账号后可打开「批量编辑」，或直接按「更新账号」编辑当前筛选结果。在弹窗启用「分组」后选择完整的新分组列表，启用该字段并留空会清空绑定。按选择顺序写入每个组的优先级。取消丢弃本次选择。原弹窗在至少一条成功时关闭并刷新列表，全部失败时保留草稿。[批量编辑弹窗](../frontend/src/components/account/BulkEditAccountModal.vue) · [桌面及手机演练](../scripts/check-account-bulk-groups.cjs)

**管理员 → 账号管理 → 启用调度／停用调度（阶段 0087）。** 行内开关只作用于该行。批量按钮在勾选账号后出现，可作用于勾选的桌面行、手机卡片或跨页选中的搜索结果。全部成功后原页面更新可见开关并清空勾选。管理员重新开启开关时，尚未到期的临时禁调继续约束网关。原「批量编辑」仍有独立弹窗，各编辑字段分别验收。[原页面](../frontend/src/views/admin/AccountsView.vue) · [账号批量测试](../tests/auth_http/account_bulk_update.rs)

**管理员 → 账号管理 → 删除、批量删除（阶段 0086）。** 桌面账号行和手机卡片的删除按钮打开单账号确认窗。确认后账号从列表移除，取消可继续操作。勾选后的「批量删除」使用浏览器确认框，部分成功时页面刷新，保留失败账号的勾选，可直接重试。删除母账号同时移除其 Spark 影子；仅删除影子时母账号保留。原代理关联数量随删除而减少，已产生的模型用量仍可查询。[原账号页](../frontend/src/views/admin/AccountsView.vue) · [Docker 页面验收](../scripts/check-account-delete.cjs)

**管理员 → 账号管理 → 批量操作 → 重置状态（阶段 0085）。** 可勾选账号，也可选中当前筛选的全部结果。确认后按每个 UUID 清除错误、账号或模型限流、过载和临时禁调。取消确认保留所选账号；部分失败时显示成功和失败数，保留原整组选中项，可直接重试；全部成功后清除选中项并刷新列表。重置保留每个账号当时的调度开关。因上游永久错误而关闭调度的账号，清错后仍须重新启用。批量启停、刷新凭据和删除保留各自入口。[原工具栏](../frontend/src/components/admin/account/AccountBulkActionsBar.vue) · [原页面](../frontend/src/views/admin/AccountsView.vue) · [批量契约](../tests/auth_http/account_batch_reset.rs)

**管理员 → 账号管理 → 异常状态恢复（阶段 0084）。** 点击账号行或手机卡片的「临时不可调度」标记可查看触发时间、截止时间、命中的规则和错误摘要。关闭弹窗可保留状态，点击「恢复状态」后更新该行。账号菜单也可恢复限流、过载或凭据错误。管理员手动关闭的调度开关在恢复后继续关闭。模型级规则只影响映射到相同上游模型的请求，其他模型仍可使用。批量重置、其他平台触发规则和 OAuth 缓存另有验收项。[原弹窗](../frontend/src/components/account/TempUnschedStatusModal.vue) · [原菜单](../frontend/src/components/admin/account/AccountActionMenu.vue) · [桌面与手机演练](../scripts/check-account-recovery.cjs)

**管理员 → 账号管理 → 行内「调度」（阶段 0083）。** 每个账号有独立开关。点击后该行按钮等待响应，成功时显示服务端返回的状态，失败时保留原值并提示。重新打开手动调度后，仍在限流或临时禁调期的账号保留原状态标签。原列表筛选可按「可调度／不可调度／限流／临时不可调度」区分这些账号。勾选多条后的启停操作走独立的批量接口，继续单列验收。[原页面](../frontend/src/views/admin/AccountsView.vue) · [HTTP 契约](../tests/auth_http/account_schedulable.rs)

**管理员 → 代理管理、账号管理 → 到期切换与恢复（阶段 0082）。** 到期扫描会将启用的代理标为已过期。配置直连或可用备用代理的账号会改变绑定，可在代理列表点关联数量核对去向。账号页的「更多操作 → 列显示」可打开默认隐藏的代理列。已改投的账号显示「已回退」标记，悬停显示原代理名，点击「切回原代理」后刷新。连续改投保留最初来源。服务端可恢复到已过期或已归档的来源，已归档代理的名称不再显示。原控件及菜单沿用固定上游。[原账号页](../frontend/src/views/admin/AccountsView.vue) · [桌面和手机演练](../scripts/check-proxy-expiry.cjs)

**管理员 → 代理管理 → 质量检测（阶段 0081）。** 行内检测打开原报告弹窗，显示出口、评分、等级和每个目标的结果。基础连接失败时只显示这一项；连接成功后逐项检查 OpenAI、Anthropic、Grok 的固定端点。工具栏优先检测勾选项，未勾选时按当前筛选跨页收集，每次最多同时执行 3 个单条请求。关闭报告后可在原列表读回最近总评，停用代理也可检测。[原页面](../frontend/src/views/admin/ProxiesView.vue) · [客户端](../frontend/src/api/admin/proxies.ts)

**管理员 → 代理管理／账号管理 → 文件导入（阶段 0080）。** 两个原导入窗口都在提交后显示新增、复用、失败和逐行错误。新建的代理会在后台测试连接，稍后刷新代理列表可查看延迟或失败原因。代理文件每出现一次复用项就复测一次。账号文件中复用已有代理、或重提同一份有效回执时，沿用已有观测。账号与代理的绑定可在原「关联账号」入口核对。[代理导入窗口](../frontend/src/components/admin/proxy/ImportDataModal.vue) · [账号导入窗口](../frontend/src/components/admin/account/ImportDataModal.vue)

**管理员 → 代理管理 → 测试连接（阶段 0079）。** 行内按钮测试该代理。工具栏有勾选时只测试所选 UUID；没有勾选时按当前搜索和筛选跨页收集代理，每页 200 条，最多同时发起 5 个单条请求。单条操作显示成功或失败提示，工具栏按实际测试数量提示完成并刷新列表。停用代理也可以测试。 [原页面](../frontend/src/views/admin/ProxiesView.vue) · [原客户端](../frontend/src/api/admin/proxies.ts)

**管理员 → 代理管理 → 创建代理 → 快捷添加（阶段 0078）。** 在原弹窗粘贴多行代理地址。预览分别显示有效、无效和重复行数，只提交有效且在文本中首次出现的端点。返回时显示实际创建和跳过数，全部跳过时也会关闭弹窗并刷新列表。原文件导入仍使用独立的备份格式。 [原页面](../frontend/src/views/admin/ProxiesView.vue) · [接口契约](../tests/auth_http/proxy_batch_create.rs)

**管理员 → 代理管理 → 创建代理 → 标准添加（阶段 0077）。** 桌面和手机都沿用原创建表单。提交名称、协议、主机和端口，可选凭据、到期日和备用代理。取消会清空草稿，成功后弹窗关闭并重新加载列表。刷新可显示后台测得的延迟或失败标记。两个显式创建的相同端点有各自的 UUID。“批量添加”标签仍在原处，单独跟踪其后端实现。[页面演练](../scripts/check-proxy-create.cjs)

**管理员 → 代理管理 → 删除、批量删除（阶段 0076）。** 桌面行和手机卡片都保留原删除按钮。有关联账号的行会提示正在使用；其他行弹出确认窗。批量操作按所选 UUID 逐项处理，确认后显示删除和跳过的数量，清空勾选并刷新列表。取消后仍可继续选择。已归档账号和其他代理的备用引用保留原 UUID；历史引用不占用行内的账号数。[原页面](../frontend/src/views/admin/ProxiesView.vue)

**代理管理的单条统计（阶段 0075）。** 原前端 API 客户端可按代理 UUID 读取直接关联的未归档账号总数及其中启用的账号数。原列表通过列表接口取得行内计数，编辑窗从当前行填充字段，均未增加统计入口。原响应的请求数、成功率和平均延迟保留为 `null`。[前端 API 契约](../frontend/src/api/admin/proxies.ts)

**管理员 → 代理管理 → 编辑（阶段 0074）。** 在原桌面行和手机卡片打开编辑窗，可改名、修改地址或口令、选择或取消备用代理、清空到期日。取消会丢弃草稿。保存只修改所选 UUID，即使另一行指向同一端点，各行的关联账号仍可分别查看。单条详情沿用原客户端 API。[编辑和恢复演练](../scripts/check-proxy-edit.cjs)

**管理员 → 代理管理 → 导出／导出已选（阶段 0073）。** 沿用列表勾选、筛选栏、确认窗、文件名和导入弹窗。开启敏感操作二次验证后，确认导出会打开原有 TOTP 控件，取消则结束，验证成功后用刚才确认的范围下载文件。未勾选时支持按名称、状态和协议导出所有匹配页。受限管理 Key、代理测试和批量维护继续单列验收。

**账号管理 → 创建账号 → 代理；代理管理 → 创建代理 → 备用代理（阶段 0072）：** 前者展示启用代理的名称，后者选「备用代理」后按名称与主机端口选择。已停用代理不在两个选择器中，但仍保留在代理管理列表。原 Vue 组件、弹窗及菜单未改；本阶段只验收选择和取消，不把新增账号、保存代理或测速计为已完成。

**我的订阅及管理端进度（阶段 0070）：** 原页面、顶部订阅卡片和菜单不改。卡片仍用 `/subscriptions/active`，并不调用单条进度接口。另保留用户的进度列表和摘要，以及管理员按订阅 ID 查进度的只读 API。用户只看本人的有效订阅；摘要另含本人的待激活记录。日、周、月按原窗口分别展示，读取不触发额度重置、不消耗卡。页面操作和直接 API 分别验收。

**代理管理 → 关联账号（阶段 0071）：** 点击代理行的非零账号数，原弹窗显示直接引用该代理的未归档上游账号，按账号 ID 降序列出名称、平台／类型和备注。计数为零的行不可点击。只读操作，不导出凭据，不包括备用代理的间接引用；同名代理的账号按 ID 区分。此项不代表代理测试、质量检测或批量删除已接入。

**管理员 → 订阅管理 → 勾选已有订阅（阶段 0069）：** 保留四个批量按钮。调整期限可选生效或已到期项；重置配额和撤销只选生效项；恢复只选已撤销项。按钮括号显示本次可操作的条数。零天数、未选额度窗口不能提交；取消不写入。提交后显示各项失败原因、刷新订阅及待激活列表，保留失败项的勾选。若请求结果未知，原弹窗会锁定参数并允许重试同一操作；没有新增菜单或控件。

**管理员 → 订阅管理 → 分配订阅（阶段 0067–0068）：** 沿用原弹窗搜索用户、选择订阅组和有效天数。单条成功后关闭弹窗；勾选批量模式可添加最多 100 名用户，提交后弹窗保持打开，订阅和待激活列表均刷新。已开通和已排队的用户从选择栏移除，失败者保留并显示原因，可在原弹窗只重试这些用户。已有同平台订阅及待项时不会新增待项、延长期限或发卡。它的操作对象是用户，不是上面的已有订阅。

**管理员 → 订阅管理 → 单条调整期限（阶段 0065）：** 在生效或已过期的行点「调整」，沿用原天数输入框、取消和提交。页面按原截止日预判，已过期很久的行输入较短正天数可能在浏览器内就被拒绝；直接 API 可从现在续期。原页面不向暂停／撤销行显示此按钮，暂停项通过管理员 API 调整仍保持暂停。未改动页面或批量操作栏。

**管理员 → 订阅管理 → 通用额度重置（阶段 0066）：** 保留原单条 API，可独立选择日、周、月窗口，至少选择一项；缺失布尔字段按未选择处理。只清零选中的窗口并刷新对应起点，未选窗口、期限和重置卡保持不变。该能力没有新增页面控件；原页面的周限额确认仍是另一条批量接口。

**管理员 → 订阅管理 → 发放重置卡（阶段 0064）：** 原勾选栏打开数量／有效期弹窗，预计张数按所有选中行计算。确认后逐条显示实际发放数或失败原因，汇总只计实际新增的卡。已过期／暂停可收卡，并不代表可立即用卡；撤销项不能收卡。发卡不动原订阅用量、窗口或期限，未增删菜单和控件。

**管理员 → 订阅管理 → 直接重置周限额（阶段 0063）：** 行内按钮和勾选多条后的同名按钮都需要确认。取消不写入；确认后逐条显示结果。有效且配置了周限额的订阅从操作时刻开始新的七天窗口；已过期的行报告失败，不影响同批其他行。不会消耗重置卡，不改日／月窗口，也不延长期限。手机卡片为复选框留出间距，待激活列表排在订阅卡片之后。该操作不代表通用额度重置、批量延期或发卡已完成。

**管理员 → 订阅管理 → 单条撤销／恢复（阶段 0062）：** 沿用原行操作和确认框，取消不写入。撤销后在「已撤销」筛选可见；恢复不会延长有效期，已过期的期限不重新生效。该用户若有同平台仍有效的订阅（含暂停）、同平台待开通记录、同组未撤销记录，或原分组已归档，服务端拒绝恢复。卡数在原列表刷新后读取。这一项不包含批量操作。

**管理员 → 订阅管理 → 订阅列表（阶段 0061）：** [原页面](../frontend/src/views/admin/SubscriptionsView.vue)默认选择「生效中」，同时加载订阅、待激活记录和分组。管理员可以选择用户、状态、分组、平台，按页查看用户、分组、用量、重置卡和期限。手动选「全部状态」或「已撤销」可看到撤销历史；按 ID 的接口不返回已撤销项，不新增详情弹窗。列表的勾选框和写操作按钮仍在；0061 当时只验收查询。

**用户 → 我的订阅 → 自然到期（阶段 0060）：** 不新增操作或页面。有效的同平台旧订阅（含暂停）会推迟待项；失去最后一个阻塞项后，由后台开通并补足约定卡数。下次读取原页面时，用户能看到新订阅和卡数，对应待项消失。页面权限与是否发放权益是两件事：隐藏入口不会停用到期任务，查看页面也不会触发任务。

**用户 → 我的订阅 → 待激活 → 立即激活（阶段 0059）：** 沿用原有危险操作确认框。只在明确确认后结束本人同平台尚未到期的活跃／暂停订阅；若目标也是旧订阅，复用原 ID，按新期限重新计算，而非叠加剩余天数。支付来源的待项按原约定补卡；不会转移旧订阅的卡。管理员从用户端操作也只限本人，不能替其他用户确认。与原型对照、恢复结果见[测试记录](test-report.md)。

**用户 → 我的订阅 → 使用重置卡（`0058`）：** 保留原按钮、确认弹窗和成功后列表刷新。只能使用本人有效订阅的卡，管理员进入此页也不例外。先用最早到期的卡；使用后仅重开滚动七天周窗口。取消不扣卡。原页面每次独立确认使用不同的请求键。主动激活待项、管理员发卡与撤销仍分别验收。

**用户 → 我的订阅（`/subscriptions`，`0057`）：** 同页两条读取请求分别提供本人订阅（分组、显示用量、状态、实际重置卡数量和到期批次）和本人待激活列表。旧站关闭订阅或限制用户自助时继续限制访问；管理员从用户端读取也只能看到自己。管理员订阅页的待激活列表支持用户、组和平台筛选。使用重置卡、主动放弃并激活、购买套餐、管理员发卡及主管理表不随只读入口一起验收。未移除或重排任何控件。

**进入管理面板 → 部署与运营合规确认（`0046`）：** 沿用原强制弹窗，不增加菜单项。登录后读取本人状态；未确认就访问管理 API 返回 423。使用当前界面语言输入完整短语后，当前管理员的各会话可访问管理功能。另一位管理员要独立确认。此操作不等于修改 `/admin/settings/compliance` 上的站点登录协议，后者仍单列验收。

**管理员 → 订单管理（`/admin/orders`）**：`0044` 沿用原表格、搜索、筛选及「查看」弹窗。按下单时的姓名、邮箱、商户单号搜索，用原用户 UUID 过滤；用户已归档但订单未删除时仍可查。详情按时间显示原审计事件。`0045` 读取旧站总开关：关闭时隐藏订单子项、直达跳转功能设置，但保留支付设置子项。普通用户入口另受可见开关控制。

`0047` 接入**管理员删除已取消订单**的原确认弹窗。取消弹窗不删除；成功后列表、筛选计数和详情都不再显示该单。库存仍被预留或钱包冻结未对该用户释放时，拒绝归档，订单仍可查看。

**用户 → 我的订单（`/orders`，`0048`）：** 列表和详情仅返回本人订单，包括管理员从用户端发起的请求。沿用状态筛选、刷新、分页、删除确认和退款工单入口。用户归档和管理员归档共用同一条记录，任一端成功后两个入口都不再显示该单。退款资格含「可直接申请」和「可经审核」两组渠道 ID；显示入口不代表工单已受理或已退款。`0050` 接入已核对离线 `PENDING` 订单的取消请求；付款或完成证据存在、渠道字段非空、库存／冻结证据缺失时保留订单并返回 503。真实渠道查单、通知回调、补单、退款和支付设置编辑仍须独立验收。

`0049` 为「取消」准备套餐库存和订单预留的同源快照；`0050` 在此基础上新增本地取消事件、有效库存视图和钱包释放凭证。迁移升级不自动取消旧订单，真实支付渠道路径仍未接入。

**管理员 → 用户等级规则（`0037`）：** `/admin/users/levels` 沿用原规则列表、编辑弹窗及成员弹窗。新建时先创建规则，再以返回的基础层级 UUID 保存层级；编辑支持窗口、阈值、倍率和启停。切换默认规则不会搬动现有成员。成员可以搜索、批量转移、转回默认；有成员的规则不能停用或删除，引用中的层级不能移除。原生 Docker 两种宽度的验证和旧库恢复进度见[测试记录](test-report.md)。这不代表所有等级计费和管理 Key 已接入。

**用户管理 → 更多 → 充值／退款（`0040`）：** 原生管理员可在原弹窗填金额和备注，保存后列表刷新，结果也进入余额历史与积分变更页。手工调账不增加累计充值；退款最多扣除可用净余额，先消耗赠金批次。`set` 是同接口支持的旧客户端操作，不新增按钮。迁入的旧库暂不开放调账；全站支付设置和返佣另行验收。

`0041` 补的是上述弹窗的**旧数据依赖**：离线迁移核对真实赠金批次、奖励档位和两个返佣开关。对账结果只在候选库和迁移报告中提供；不改原页面，不把单项对账成功视为已开放充值或退款。

`0042` 区分两个入口：用户管理的“退款”是管理员扣减可用余额；订单退款还涉及支付退款单、钱包冻结单和赠金分摊。本阶段只迁入并核对后者的历史账务字段，没有改动两个入口或新增可执行退款按钮。

`0043` 沿用原余额历史弹窗和积分变动页：在有同源历史凭据的恢复库中，两个入口都可以同时显示迁入的交易和本地管理员流水。例如一笔净变动为零、但从充值转入赠金的调账，弹窗显示一笔，积分页显示两条。历史可读不代表已开放新调账。

**`/admin/users` → 点击余额 → 积分变动（`0039`）：** 保留原页面与入口。页面默认锁定所点用户的 UUID，可切到全部用户（含归档记录）。支持按邮箱或用户名、充值／赠送、增减和日期筛选，按拆分后的明细分页。快照缺失或所选桶的差额不一致时，原页面显示 `-`；不能据此推测历史余额。该页只读，没有新增调账操作。

**`/admin/usage` → 点击用量行中的用户邮箱 → 余额历史（`0038`）：** 管理员按用户 UUID 查看钱包流水、累计充值和分页；归档用户不可通过此接口读取。保留只读模式、列表样式和每页 15 条。仅调整未取得数据时的显示：累计充值未知显示 `—`；读取失败显示原有本地化失败提示，不再显示“暂无变动记录”或上一位用户的金额。它是按交易展示的弹窗，与按积分桶展示的独立页面不同。详见[阶段测试记录](test-report.md)。

来源：[EasySub2api 路由表（固定提交）](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/frontend/src/router/index.ts)。以下是源码盘点，不是运行截图或已通过的兼容性测试。共 97 条 `path` 声明，其中 16 条是重定向；另有 1 个 alias。路由不等于菜单，弹窗和同页页签不单计。下表花括号表示逐项展开；阶段以[计划](rewrite-plan.md)为准，表示目标交付时间而非当前完成状态。

**分组管理 → 复合路由：** 管理员在复合组行内打开原弹窗，可以新增、替换、停用或删除规则，也可以输入模型名和端点预览匹配结果。列表包含停用规则；预览跳过停用规则，不访问供应商、不产生消费。支持情况及迁移验证见[测试记录](test-report.md)。

**复合路由 → 本人用量：** 原生安装的 Anthropic 直连文本路径保留公开模型名；原用量页可以按请求模型查看已结算记录，管理员另可对照实际上送的模型和供应商返回的模型。`count_tokens` 选用自己的端点规则，不生成扣费明细。本项不增加页面，也不代表其他协议已经接入。

同一弹窗的 `responses` 规则现可用于原生 OpenAI WebSocket 文本请求。已验证原 `/usage` 在桌面和手机展示公开别名、WS 类型和费用；原错误详情页仍可查看供应商错误类型，未获准记录的别名不写入诊断。页面、菜单和默认开关均未改动。

**用户管理页进度（`0030`、`0031`、`0051`）：** 管理员可查看当前目录、打开归档列表，在原弹窗恢复用户。两种列表按 UUID 分开；恢复后，停用用户仍是停用，邮箱归属冲突时原归档行仍在。当前目录可按角色、状态、组名、个人 Key 绑定组和自定义属性筛选。多属性须由同一用户全部匹配，先计数、排序，再分页；归档目录忽略属性条件。已验证管理员属性定义列表和按页批量取值的 HTTP 接口。

**用户编辑 → 自定义属性（沿用 `0051`）：** 管理员可在原桌面或手机弹窗读取、修改、保存并重开该用户的属性值；提交未包含的属性保持原样，不需要改 Vue。资料、等级和属性是原页面的独立请求，属性校验失败不会撤销此前成功的资料修改。此项不覆盖二级统计和受限管理 Key。

**用户管理 → 创建用户（`0053`）：** 原生站点沿用原弹窗。用户建成后，如果所选等级未绑定成功，弹窗保留新用户 ID，重试不会再建一个用户或重复入账。旧库默认策略和非空默认订阅须另行对账，不能用手动创建代替旧用户导入。

`0054` 将同一弹窗接到已核对策略、默认订阅为空的迁入站点；`0055` 支持同源策略的非空列表。余额留空按旧站默认值入账，显式填写的值优先。设置不明时仍返回 503。配置有效时，管理员创建新用户后，原目录的订阅列读取已开通项；待激活项不提前显示为可用。没有变更菜单、Vue 表单或账号管理 JSON 格式。

**我的订阅 → 待激活（阶段对照）：** [原页面](../frontend/src/views/user/SubscriptionsView.vue)并行读取本人订阅和待激活列表。`0055` 的后台处理只针对本地新建用户的默认订阅；`0056` 迁入待项历史，`0057` 接入本人读取和管理筛选，`0058` 接入用卡，阶段 0059 接入本人的明确确认，阶段 0060 接入已核对来源的迁入待项自然到期。

`0056` 仅接入这两个页面的**旧数据来源**。历史已激活记录不作为新的开通请求；已取消项不重新排队。用户页须分别验本人当前订阅、待激活列表和重置卡汇总；管理员待激活卡片须另验会话权限、条件筛选和刷新。原菜单、控件与开关未改。

**到期后的展示差异：** 新建用户的可用组按实际到期时间切换，管理员目录仍按订阅的存储状态展示；全站过期状态回写完成前，目录可能同时列出已到期旧项和新项。不能用目录里仍有旧项来判断该组还能使用。

**用户管理 → 消费列（`0052`）：** 保留列设置和默认隐藏状态。用户启用消费列后，服务端先对全部匹配用户排序并分页，原页面再按当前页 ID 批量取金额。无消费用户显示总额零、没有平台记录时该平台显示「—」。原 Vue 桌面可从总消费、Claude 和 OpenAI 列头选择「今日」或「近30天」排序；手机卡片不提供列头菜单，但能选择显示列、逐条读数和翻页，并在同一浏览器中沿用桌面保存的排序。以上行为已在本地 Docker 验证，见[测试记录](test-report.md)。

**用户管理 → 属性配置（沿用 `0051`）：** 原弹窗可新增、编辑、停用、删除属性定义，编辑时标识不可改。停用仅隐藏填写入口，不删除历史值；确认删除则移除所有用户在该属性下的值，保留定义的归档记录。原弹窗的拖动图标未绑定排序事件；保留原 UI，排序按原 API 单独验证。桌面、手机及恢复行为见[测试记录](test-report.md)。

**用户管理 → 批量编辑限额：** 沿用原页面的勾选和确认弹窗，分别支持并发、RPM、显式零值及等级规则后置操作。重构后的服务仍排除归档用户；`all`、选中列表、500 个上限、重复 ID、无效 ID、失败整批回滚和旧并发 set/add 接口均按原服务契约处理。该页面仍属于完整功能范围，精简阶段再决定是否移除。

**用户管理 → 编辑（`0036`）：** 原 Vue 的主表单会一起发送邮箱、用户名、角色、备注、并发和 RPM，非空的新密码才随请求提交。成功后目录刷新，重开弹窗可见保存值；等级规则在主表单之后通过独立 PUT 替换。开启二次验证时，只有把普通用户提升为管理员才要求当前操作会话提供近期验证；原角色仍为管理员的日常资料编辑不打断。余额加减和自定义属性不是这一请求的一部分；独立等级规则管理页见本页 `0037` 记录。

**归档恢复与原登录页联测：** 在旧库候选快照的恢复实例中，两名状态原为 `active` 的归档用户分别通过桌面、手机原弹窗恢复，再用原密码和各自原验证器登录。恢复归档不会替其他用户释放邮箱，也不会把未验证邮箱变成已验证。本项不覆盖第三方登录或管理员编辑用户资料。

**管理员用量页按用户打开（`0032`）：** 原 `/admin/usage?user_id=…` 用 `GET /api/v1/admin/users/:id?include_deleted=true` 读取筛选框邮箱。恢复后的旧库在桌面和手机上均能区分同邮箱的当前与归档用户；筛选依据仍是 UUID。默认详情另取最近使用时间和用户专属倍率；包含归档时不加载这两项额外信息。受限管理 Key、余额历史弹窗明细及用户编辑不在本项验收中。

**用户目录倍率（沿用 `0032`）：** 当前与归档列表的响应都包含本页用户已配置的静态 `group_rates`；无非空倍率时省略。原 `UsersView.vue` 不展示专属倍率列。「授权分组」弹窗显示的是组默认倍率，仅提交 `allowed_groups`。目录读取不会更改授权、计费、RPM 或等级折扣。

**用户页分组筛选（`0033`）：** 已在原 Vue 桌面和手机用户页操作两个下拉框：授权组按名称筛选，只列活跃组；个人 Key 绑定组按组 ID 筛选，还列出停用组。两者均排除软删除组。管理员分页分组列表已接入；`/admin/groups` 整页操作仍待验收。

**用户页 → 更多 → 分组（沿用 `0033`）：** 原生库和旧库恢复实例均已在桌面及手机验证。弹窗仅展示活跃的标准组，显示组默认倍率；公开组不用授权，管理员可勾选专属组。保存后以完整勾选集合替换该用户原显式授权，重新打开能读回；用该普通用户的会话已验证撤销和重新授权会改变可见组。弹窗不改独立倍率或 RPM，也不代表通用用户编辑已完成。

**分组管理 → 排序（沿用 `0033`）：** 沿用原弹窗和拖动手势，保存活跃组显示顺序，停用组不显示也不被顺带重排。已验证桌面鼠标和手机宽度的触摸拖动、表格刷新、立即重开、重启和快照恢复。前端仅在排序保存成功后使分组列表缓存失效，避免弹窗短时间内显示旧顺序。这个入口不设置账号调度优先级。

**分组管理 → 编辑（只读部分）：** 原弹窗用列表行回显名称、描述、倍率和已选平台；管理员按 UUID 查询详情是独立接口，不是弹窗打开时的请求。原生及固定 PG 恢复实例均已在桌面与手机打开再取消。

**分组管理 → 创建／编辑 → 自定义模型列表：** 创建只显示所选平台的默认候选；编辑还可显示本组可调度账号提供的模型别名，原 Vue 把已保存的选择合并在前面。这里的勾选用于配置展示列表，不是实际网关调用白名单。

**分组管理 → 编辑 → 引用账号：** Anthropic 模型路由与 OpenAI 固定账号按 UUID 显示账号名称；找不到的账号显示 `#UUID`。桌面和手机均已验证打开、取消和读回配置不变。旧站用户迁移保留分组配置，后续单独导入同名账号不会替换旧 UUID。编辑保存、重新绑定和实际调度仍待独立验收。

**分组管理 → 编辑订阅组 → 说明和日额度：** 原表单已接入 Rust 写接口。桌面录入正额度，手机清空；整份表单提交成功后，刷新列表并重开仍能读回。按固定版本实际行为，日额度清空后显示 `0`，不是空输入框。保存这两项不能证明逐模型价格、动态折扣、跨组复制账号或实际调度已经完成。

**分组管理 → 编辑 → 逐模型定价：** 原价格卡按每百万 token 显示输入价，接口按每 token 保存。原生库已验证桌面新增、手机修改、刷新重开；旧站恢复副本另验已有模型从原价格改价，保留推理倍率和两位小数的利润百分比。HTTP 另验按次、图片和视频的价格配置及计价区间。分组不支持非空分时定价；不要与渠道管理的分时定价混为一项。网关按自定义价格结算仍待验收。

**分组管理 → 编辑 → 从分组复制账号：** 原多选控件只显示当前列表中有账号、平台兼容且不是自身的组。所选来源的成员按 UUID 取并集，替换目标原成员，来源组保持不变；重新打开弹窗时来源选择为空，它不是永久同步规则。创建分组时的复制是另一个入口，本项不覆盖。

**分组管理 → 新建分组：** 已验证原 Vue 创建普通 Anthropic 分组。桌面选择两个有重叠账号的来源，保存后列表显示去重后的成员数；手机不选来源也能保存空组。两端重新打开编辑弹窗都能读回新名称。入口只创建组和成员关联，不复制账号凭据，也不克隆来源组策略。

**分组管理 → 复制分组（`0034`）：** 点击该行的复制按钮立即新建停用副本，没有选项弹窗。名称依次加 ` (Copy)`、` (Copy 2)`，排序沿用来源。复制合格成员及其在组内的优先级；不复制用户授权、订阅或 Key。桌面端成功响应丢失后，刷新再点仍返回同一 UUID；手机端一次新的操作才产生第二个副本。固定账号清单、逐模型价目和长上下文计价按原版重置，见[迁移记录](migration-report.md)。高级策略编辑与实际调度另行验收。

**分组管理 → 删除分组（`0035`）：** 标准组、订阅组沿用原先的两种确认文案，取消不删除。确认后移除组内授权和成员；订阅组还会归档关联订阅。原标准组提示中的“不再属于任何分组”不是把 Key 改成可调度的无分组 Key：服务端保留原组 UUID，查额度会收到 `GROUP_DELETED`。已结算的账单不随分组删除。详见[测试记录](test-report.md)。

| 页面入口 | 用户在此做什么 | Rust 端必须保留的行为 | 阶段 |
|---|---|---|---|
| `/setup`、`/home`、`/login`、`/register`、`/email-verify`、`/forgot-password`、`/reset-password`、`/legal/:documentId` | 安装、进入站点、注册验证、登录找回、阅读协议 | 首次安装状态、公开配置、登录跳回、邮件校验和限流 | M1 |
| `/auth/callback`（alias `/auth/oauth/callback`）、`/auth/{oidc,wechat,dingtalk}/callback`、`/auth/dingtalk/email-completion`、`/auth/wechat/payment/callback` | 第三方登录、补邮箱及微信支付回跳 | 区分登录与支付回调；状态校验、身份绑定、错误回跳 | M1 基础；启用相应集成前完成 |
| `/dashboard`、`/keys`、`/usage`、`/key-usage` | 看概览，创建/撤销个人 Key，查用量，按 Key 自助查询 | 用户隔离、筛选分页、统计口径；公开查询不能暴露用户后台数据 | M2–M3 |
| `/profile`、`/settings/mcp`、`/oauth/mcp/authorize` | 修改资料与安全设置、配置和授权 MCP | 身份验证、授权范围、撤销和回调 | 资料 M2；MCP M4 |
| `/model-plaza`、`/usage-guide`、`/available-channels`、`/monitor`、`/custom/:id` | 看模型、使用指南、可用渠道、渠道状态、自定义页面 | 区分匿名/登录；模型广场可要求登录，公开监控仍受发布开关限制 | M4 |
| `/image-workbench` | 使用图像工作台管理生成结果 | 区分服务端任务与浏览器本地收藏；任务失败和权限状态 | M4 |
| `/subscriptions`、`/redeem`、`/affiliate`、`/tickets` | 查订阅、兑换、查看邀请返利、提交工单 | 验证归属，兑换只能入账一次，工单访问隔离 | M4 |
| `/purchase`、`/orders`、`/payment/{qrcode,result,stripe,airwallex,stripe-popup}` | 充值购买、查订单、收银台与结果 | 保留弹窗及回跳；结果页不能触发入账，重复通知不能多记账 | M4 |
| `/admin/users`、`/admin/users/{levels,point-changes}`、`/admin/groups` | 管理用户、归档恢复、批量限额、余额历史、等级、积分变更和分组 | 普通列表与归档分开；ID、有效邮箱唯一性、余额分桶、组权限、审计 | 核心 M2；等级等扩展 M4 |
| `/admin/accounts`、`/admin/proxies`、`/admin/accounts/profit` | 管理上游账号池和代理，筛选、批改、导入导出、检测、调度和收益 | 选中/按筛选导出、可不含代理、二次验证、部分成功反馈；调度、配额和收益与记录对应 | 导入与管理 M2；调度 M3；扩展 M4 |
| `/admin/channels/{pricing,monitor,monitor/settings}`、`/admin/model-plaza/settings`、`/admin/usage-guide/settings` | 渠道定价、监控、配置模型广场与指南 | 定价生效范围，管理配置和用户可见配置分离 | 计费依赖 M3；发布与监控 M4 |
| `/admin/dashboard`、`/admin/usage`、`/admin/usage/{users,admin}` | 看站点、用户及管理员用量 | 时间范围、聚合、明细分页；管理员用量与用户用量不可混算 | M3 |
| `/admin/ops`、`/admin/ops/settings`、`/admin/audit-logs`、`/admin/risk-control` | 运维监控、查操作记录、配置内容审核 | 管理权限、筛选、开关、保留期与脱敏；非必要不采集请求正文 | 审计底座 M1，其余 M4 |
| `/admin/{announcements,subscriptions,redeem,promo-codes,tickets}` | 发布公告、管理订阅、兑换码、优惠码和工单 | 状态流转、批量操作、可见范围、关联用户 | M4 |
| `/admin/affiliates/{invites,rebates,transfers,settings}`、`/admin/orders`、`/admin/orders/{dashboard,plans,settings}` | 管理邀请、返利、转账、支付订单、套餐及支付配置 | 归因和对账、通知幂等、退款与权限 | M4 |
| `/admin/settings/{features,updates,platform,compliance,access,gateway,operations}` | 管理功能开关、更新、平台、登录合规、用户准入、网关和邮件运维 | 配置按模块校验和持久化；备份恢复替换为新存储实现，不能复用旧库恢复逻辑 | 核心配置 M1；按模块补齐至 M4 |
| `/feature-unavailable`、`/:pathMatch(.*)*` | 区分功能不可用与地址不存在 | 保留关闭态、404、无权限及暂时加载失败之间的差别 | M1 |

**旧书签也算兼容面。** `/` → `/home`；`/admin` → `/admin/dashboard`；`/admin/channels` → `/admin/channels/pricing`；`/admin/accounts/{admin-usage,usage}` 分别转 `/admin/usage/{admin,users}`；`/admin/affiliates` → `/admin/affiliates/invites`；`/admin/settings` → `/admin/settings/features`；`/admin/settings/payment` → `/admin/orders/settings`。`/admin/settings/features/` 下的 `channel-monitor`、`available-channels`、`model-plaza`、`usage-guide`、`payment`、`risk-control`、`affiliate`、`ops-monitoring` 八个旧入口分别转至渠道监控设置、渠道定价、模型广场设置、指南设置、订单设置、风控、分销设置、运维设置。

**每页如何验收。** M0 在原前端录制角色、开关、URL（含直达/刷新）、关键操作、HTTP 请求/响应与截图。覆盖匿名、用户、管理员、仅后台模式，含无数据、无权限、功能关闭和加载失败。以 `/admin/accounts` 为例，分别测多选导出、不含代理导出、多个 JSON 合并、单行失败后成功行仍可见；不能只测页面可打开。未验收的模块不对生产用户宣称可用。

**`/admin/proxies` 代理文件导入。** 原桌面弹窗导入成功与失败行混合的合成文件，关闭后能看到成功行，刷新仍在；移动端重新导入同一有效行，显示复用而不新增。后端提供分页、名称搜索、协议与状态筛选、排序及关联账号计数。代理包中的 `accounts` 不在此入口导入；账号页、代理的其他管理操作及受保护的导出分别验收。

**`/admin/accounts` 多文件导入。** 已用未改动的原桌面、移动弹窗验证跨文件引用代理、部分成功、行错误、关闭后表格刷新、原批重提。只验收基础列表、分页以及平台、类型、名称、分组、到期等静态条件。账号列表只展示已知凭据摘要和存在标记，不展示嵌套代理口令或未知扩展。隐私、订阅档位及依赖运行时的部分筛选与排序未接入，不能用空结果代替。独立的会话文件导入、账号编辑和删除、调度分及用量等仍待实现；敏感导出见下。

**`/keys` 分组选择。** `GET /api/v1/groups/available` 按 `sort_order`、UUID 升序展示活跃且未归档的分组；标准公开组对登录用户可用、专属组须本人显式授权，管理员没有旁路。订阅组只认本人未软删、状态 `active` 且 `expires_at > now` 的订阅；该列表不按 `starts_at` 筛选。输出按请求语言选择名称和说明，不带译文表、账号数或内部路由配置。等级服务计算的有效倍率附到对应分组，不重排列表。独立的 `/api/v1/groups/rates` 遍历所有活跃组，返回等级系数乘命中的动态折扣，不等于可绑定组列表，也不是旧专属倍率表。原模型广场另有橱窗可见性逻辑，不能用上述授权结果替代。来源：固定版本的 `api_key_handler.go`、`api_key_service.go`、`group_repo.go`、`user_subscription_repo.go` 与 `user_level.go`。

**`/keys` 管理个人 Key。** 原 Vue 普通用户流程已实测：选专属组、创建、刷新、改名、停用再启用、两行批改、分别确认重置累计与窗口用量、删除。批改期间另一请求删除一行，原弹窗只列出该行失败；另一行已保存的额度在刷新后仍可见。重置测试的非零用量由隔离夹具提供；另见下述 `0020` 非流式消费验证。

**`/key-usage` 自助查额度（基础查询有历史验收记录，1177 已接入历史统计，待 Docker 验收）。** 原 Vue 桌面、移动页面在未登录状态下使用 Key 调真实接口并显示余量。Key 设了总额度或窗口限额时显示其自身限额；否则订阅组查本人的有效订阅，没有时不改显示钱包；其他组查本人的可用钱包余额。过期或额度耗尽可查询，但停用或撤销不能查询。按天趋势、模型统计、请求明细和用户中心 `/usage` 不是这项验收的内容，继续保留在计划内。

**`/profile` 身份绑定及 `/auth/*/callback`。** `0014` 迁入的身份和渠道仍在离线表中。原页面的查看、绑定、解绑和第三方回调仍须验收；迁移命令成功不能作为这些操作已可用的证据。

**专用客户端入口（不新增 Vue 菜单）。** 标准模式下，与 `/key-usage` 不同，`/antigravity/v1/usage` 不能用于已过期、额度耗尽或钱包余额不足的普通 Key。`/antigravity/models` 和 `/antigravity/v1/models` 返回同一专用目录，并隐藏被组规则改写的源模型名。这三个 GET 的准入与结果分别验收；不代替通用 `/v1/models`、Gemini 格式目录、账号池可用状态或实际请求转发。

**客户端输入 Token 计数（不新增页面）。** 原生新安装可以把 `/admin/accounts` 导入的 Anthropic 直连 API Key 账号用于 `/v1/messages/count_tokens`。普通调用方从 `/keys` 取得自己的个人 Key；即使 API 返回真实上游计数，面板也不应增加消费记录。`/v1/messages` 的模型生成及计费、其他账号类型和完整调度规则分别验收。旧库只读查询通过不等于能使用这条 POST。

**`/key-usage` 显示消费后的余量。** `0020` 在隔离环境开启收费端点，用原面板的账号和个人 Key 完成两笔非流式 Haiku 文本请求。原 Vue 桌面及移动端均从 `/v1/usage` 读到剩余额度 `3.25`。未新增菜单、修改页面或默认开启收费。

**`/usage` 查本人消费（`0021`、`0022`）。** 桌面和手机沿用原 Vue。原生安装显示已结算的非流式钱包请求；新构建并对账的旧站候选库显示源日志中的本人请求（含免费和 30 天以前的记录）。两者不混算。已验证本人明细、合计、请求模型分布、趋势、分组和跨用户拒绝；管理员在此页没有全站视角。旧候选库只升级仍不可查。管理员总览、订阅计费、导出及重查询限流未验收，入口和范围不删减。

**`/usage` → 错误请求（`0023`、`0024`）。** 沿用原页签和详情弹窗。在原生安装中，开关打开后，已登录用户只读本人的网关失败；桌面和手机已实际打开模拟上游的 429 详情，另一名用户无记录。关闭后服务端拒绝读取。`0024` 新建的旧站候选库可从对账归档读取本人历史；`0023` 候选库只升级仍没有归档证明。全站运维日志不是本页，保留其独立验收项。

**旧个人 Key 在 `/keys` 的显示。** `rehearse-keys` 中用原 Vue 和普通用户的旧密码验证列表，按原 UUID 从真实详情接口读取归属、组、停用/到期/额度耗尽状态、额度、IP 限制及最近使用时间。软删和其他所有者的记录不出现在列表中。演练中的 Key 接口只读，不提供修改 Key 或网关转发；由历史用量聚合的最近 IP、用量图表不在本次验收内。

**旧客户端的分组字段。** Vue 的创建和编辑均发送 `group_id`，服务端在写事务中核对本人权限。固定 Go 版本对数组有一处不对称：POST 接受单元素 `group_ids` 作为主组，PUT 将这个数组归一化为空切片后仍把切片指针传给服务，因此 `[]` 或合法的单元素数组都会清除绑定。两种方法都拒绝多元素、空白元素和冲突 ID。Rust 保留该可观察行为并有契约测试；需要指定分组的调用方使用 `group_id`，不要在 PUT 同时提交数组。

**`/admin/accounts` 文件导出。** 勾选行时优先按 ID；未勾选时导出支持的完整筛选集合，不受当前显示页大小限制。支持可选代理，默认开启；只有被所选账号直接引用的代理及其凭据才进入文件。原确认窗在二次验证时会挡住验证码按钮，现于确认后立即关闭，并固定已确认的范围供验证后重试。导航、筛选控件及导出文件格式未改。大批文件须按导入限额分包；不支持的筛选、空显式 ID 和异常密文不返回备份正文。

导出弹窗对照（合成数据，验证码为空）：[桌面修改前](evidence/account-export/before-desktop.png) / [修改后](evidence/account-export/after-desktop.png)，[移动端修改前](evidence/account-export/before-mobile.png) / [修改后](evidence/account-export/after-mobile.png)。改动仅限此页的弹窗切换与验证面板底色。

**`/admin/usage` → 消费核对（`0025`，Rust 扩展）。** 只在原管理端合并用量页工具栏增加只读入口，不增菜单或改变原时间筛选。可按请求号查找或按回执状态分页，未获得可靠计量的请求不算成功或失败。普通用户没有此权限。原版的全站用量、按用户/管理员筛选、聚合、导出与运维详情仍是独立验收项。

**管理端三个用量入口（`0026`）。** 已接入全部、普通用户、管理员三种明细列表及汇总卡，包括原生已结算用量、重新构建的旧库归档、用户和 Key 的筛选候选。管理员专页不能被 URL 参数改为全站。按模型差异过滤时，卡片和列表按差异计数，三种端点分布依旧按原版统计同范围的全部端点。

**用量页图表（仍为 `0026`）。** 三个原入口按对应角色显示趋势、分组和模型分布，模型来源切换到上游或映射时重新查询。趋势按查询时区选择日期、站点时区分桶；模型筛选比较原始用量字段，不影响两个分布，模型差异筛选则适用于三者。仅在缺失原始请求模型的范围内，不能生成请求模型或映射分布；已知上游、趋势和分组仍可独立取得。未改菜单或 Vue。

**用量页按用户展开与排行。** 模型、分组、端点的行展开以及同页「用户排行」读取 `GET /api/v1/admin/dashboard/user-breakdown`。只返回当前角色范围中有匹配记录的用户；按 ID 合计，不能用邮箱合并。请求模型、上游模型、映射匹配所选维度，端点按原始入站、上游或两段路径匹配。无分组 ID 的行不触发展开。排行默认按总 token 请求前 50 名，点列头换排序，点用户回到其用量明细。此处与图表不同：不按模型差异过滤；如果同时提供请求类型和流式标志，两者都需匹配。首页的单独用户趋势、消费排行和全站状态不计入本项。

**`/admin/dashboard` 首页用户趋势与消费排行。** 默认统计普通用户。趋势按整个期间的指标选人，再按请求时区逐日或逐小时补零，token 包含图像输入和输出。独立消费排行按实付、非图像 token、用户 ID 排序；全体实付、笔数和 token 不受榜单行数限制。快照中的 `users_trend` 只用角色和时间范围，固定按 token 选人；强制管理员的快照不能放宽。

**首页统计卡（`0027`）。** 原 Vue 由真实 `stats` 快照驱动。用户、Key 及账号数按当前站点计数，不随图表区间或消费角色变化。“正常”指状态启用且允许调度，与当前限流、过载计数可以重叠。近五分钟的 TPM 只含输入和输出 token；累计 token 另含缓存但不含图像。点击消费榜的具体用户保留日期和用户 ID；桌面、移动端的复验结果见[测试记录](test-report.md)。周配额和实时连接池指标是独立数据源，不因统计卡已显示而标为通过。

**首页账号周配额（`0028`）。** 原平台卡、组行和刷新按钮沿用。空组仍显示；无观察、零使用率或窗口内没有正账号成本时显示未知，仅有证据的账号参与点数估算。平台内跨组去重，分组按原排序；原页面没有点击组行的交互，分组账号分页单独验 API。被动观测来源和存储边界见[迁移记录](migration-report.md)。

**首页实时连接数（`0028`，不改 Vue）。** 管理首页保留原有「WebSocket 连接池」读数，进入页面时读取、页面可见时每 10 秒刷新；桌面及手机均已验收空闲、非零、上游主动关闭后的归零。读取本身不发起预热。个人 Key 的预热入口与管理员 JWT 的指标入口是两套不同权限；此项不覆盖 Responses 模型生成、流式计费或跨会话续接。

**本人用量 `/usage` 与管理端用量（`0029`）。** 沿用原「WS」类型，不新增入口。已结算的 Responses 文本请求进入同一页，入站端点统一为 `/v1/responses`；输入、输出与缓存读取分别计量。未取得终止计量的请求不进入成功用量。原桌面和手机页面已验证能显示六笔已结算记录及模型；用户与管理员按 `ws_v2` 的服务端筛选另有 Rust 契约测试。首 token 延迟仍为空，未宣称原页面所有列或所有网关协议已支持。

**WS 文本失败与续接（沿用 `0029`）。** 原 `/usage` 错误页签可查看本人已选定路由的 WS 生成错误，沿用开关、列表、筛选和详情弹窗。客户端收到失败终止且有有效 token 计量时，同一轮既有一次错误记录，也有一笔结算；不能把两张列表的行数相加作为派发量。已在桌面/手机打开上游 429 脱敏详情。`previous_response_id` 仅在当前已授权的物理连接内使用，无新菜单或前端改动。
