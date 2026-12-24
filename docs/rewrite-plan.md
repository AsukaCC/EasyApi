# EasyApi：Rust 后端重构与迁移计划

## 2026-12-24 移除账户菜单的 GitHub 入口

按维护者截图移除侧栏账户菜单中的固定仓库链接。该入口仅对管理员显示，桌面侧栏、折叠栏和移动端抽屉共用同一组件。直接删除链接与两种语言的专用文案，避免用样式隐藏后仍可被键盘访问。保留可配置文档、联系支持、管理员引导、第三方登录和系统更新。无需迁移，回退可恢复前一版前端镜像。

## 2026-12-24 系统测试专用账号

维护者指定所有系统测试由专用账号执行，流量记录显示“系统测试”。在用户表里创建普通账号会同时引入登录、密钥、余额和管理操作。改用独立的单例测试身份，只能通过服务端已有的测试流程写入请求，不能签发令牌，也不能参与网关鉴权。人工测试仅允许管理员登录会话，禁止管理密钥代发。后台对定时任务与冷却复测的发起人复核管理员资格。上游认证仍用被测账号自身的凭据。

迁移 0476 新增独立的系统测试请求表和管理端查询视图。个人历史、已入账费用及业务请求保持不变。旧归因计划和冷却复测继续使用原目标及时间，忽略旧个人密钥引用。测试不扣用户余额、额度，不产生返利。升级前备份原卷，保留旧镜像。回退前暂停自动测试并核对升级后新增请求及账务，旧版本只支持带个人密钥的计划，不能直接用旧库覆盖新增数据。

## 2026-12-24 账号监控的模型归因冷却

维护者指定仅在模型归因明确不匹配或测试超时时暂停该账号 24 小时，到期自动复测。直接写停用或复用临时不可调度时间会覆盖管理员意图，且到点后可能在复测前重新放量。采用独立持久化的冷却条件，覆盖网关、监控、手动连接测试和归因任务。只认本地测试终态，不回放历史记录。复测按触发时加密保存的目标执行。自 0476 起复核管理员资格和上游账号准入条件，忽略旧个人密钥引用。其他结果解除本次限制，保留人工停调、停用和原有限流。

迁移 0475 仅新增可空字段与到期扫描索引，现存账号初始无归因冷却。升级前在原卷备份 SQLite。回退使用升级前的镜像和配套备份，先核对升级后的授权、用量和账单变化。旧镜像无法执行新限制，回退前需核对尚在冷却的账号。

## 2026-12-24 统一列表页布局

维护者指定管理后台和个人中心的列表都按参考图排版。沿用各页分开的工具卡会继续占用纵向空间，逐页复制又容易失去一致性。改为共享列表容器、工具栏和分页，桌面左上筛选、右上操作、中间内容、左下总数和右下分页。空间不足时按顺序换行，宽表在内容区内滚动。保留各页已有批量操作、筛选、统计图表、快捷键与权限。个人使用记录优先展示明细，统计从工具栏打开。流量监控的日志配置、内容审核的运行状态和引擎配置原先占用多屏，改为从对应列表右上角打开弹窗。保留配置读写、状态刷新和数据清理确认。

前端沿用原分页接口，管理端请求明细使用已有的精确计数参数，避免误把还有下一页的标记当成总数。路由、认证、数据库均不变。保留原配置与数据卷。回退使用镜像 `easyapi-easyapi:before-list-layout-7a1328358977` 重建应用。

## 2026-12-24 流量监控整合管理端请求记录

维护者要求把请求记录详情并入流量监控并移除独立的管理端使用记录。直接删除页面会丢失消费核对、角色筛选、导出和清理入口，保留两套列表则会重复查询。采用一个流量监控入口，按需显示请求明细和用量与计费。保留请求与上游错误、耗时统计，以及监控受限时仍可使用的用量查询。用户个人中心的 `/usage` 不变。

原 `/admin/usage`、普通用户与管理员子路径及账号管理旧链接转到流量监控，保留用户、账号、角色和日期条件。仪表盘排行和模型归因直接使用新的入口。沿用原管理权限、API、计费、回执、历史数据和清理任务，不迁移数据库。回退可使用 `easyapi-easyapi:before-request-records-4c5c4ad730ab` 在原卷上重建应用，恢复旧菜单和路由。

## 2026-12-24 以流量监控为主整合运维

维护者要求检查重复入口，优先使用网关流量监控。两个页面都查询 `/api/v1/admin/ops/dashboard/snapshot-v2`，一页另外读取进程实时指标，另一页还承担并发、系统诊断、告警、日志和采集配置。仅保留原流量页会丢失排障入口，直接拼接两个面板会重复请求和展示。采用一个管理入口、按需加载的分区和共用筛选条件。

保留 `/admin/gateway/traffic`，在此查看流量、请求分析、运行状态、告警、系统日志和监控设置。旧运维入口与设置书签跳到对应分区，保留筛选和告警、错误深链。仅管理员可访问，简易模式与部署限制仍生效。网关实时指标独立于运维历史服务。无数据库、采集协议或鉴权变更。回退时使用原镜像 `easyapi-easyapi:before-traffic-1999d20a0a9a` 和现有卷，恢复分开的菜单与页面。

## 2026-12-24 功能入口自动显示

维护者要求移除功能管理页，按实际配置决定展示。单独隐藏菜单会让旧开关继续拦截请求，因此同步调整公开设置、管理设置和业务入口。保留各模块配置入口、已存在的历史记录、运行模式与访问权限。支付取结账时可用的人民币渠道，邀请返利取正数返利或绑定奖励，可用渠道取生效的渠道与用户有权访问的分组。未设置的全局返利比例按零计算，明确保存的比例与奖励不改写。工单使用内置服务，运维遵守部署限制，内容审核仍按审核策略和引擎执行。

旧功能管理地址转到平台设置，已有模块快捷地址继续跳到对应页面。原总开关和发布位只保留历史存储，旧表单回传不修改有效状态。此方案不需要数据库迁移或重置本地配置。可用原挂载和镜像 `easyapi-easyapi:before-auto-features-1674e6be2cfe` 回退，旧版将重新采用保留的开关值。详见[显示条件](page-tree.md#显示条件)和[测试记录](test-report.md#2026-12-24-功能入口自动显示)。

## 2026-12-23 分组模型转发入口合并

维护者要求在功能重复时移除分组管理中的模型重定向。两个编辑器均写入同一分组的 `model_forwarding`，保留网关模型管理的映射和预览，删除旧表单及其写入字段。分组表格保留直达模型管理的操作。展示列表单独保存，只比较原展示配置，不回写转发规则。旧客户端的完整模型快照继续校验。无需改表或迁移已存规则。回退可使用原挂载和镜像 `easyapi-easyapi:before-group-forwarding-8833aa5ed446`。

旧编辑器的目标模型候选提示移至模型管理，仍允许手输自定义目标。见[测试记录与截图](test-report.md#2026-12-23-分组模型转发入口合并)。

## 2026-12-23 侧栏项目名称与版本

本地镜像 `8833aa5ed446` 的界面和触摸验证见[测试记录与截图](test-report.md#2026-12-23-侧栏项目名称与版本)。

按维护者要求，Logo 右侧分两行显示项目名称和小号版本徽标，移除 Rust build。只让徽标触发更新弹窗，避免点名称或行内空白时误开。沿用自定义站点名称，空值和原默认名 EasySub2api 在此处显示为 EasyApi。保留 Logo 导航、收起时的箭头和原权限。仅调整侧栏展示，不改站点设置或数据。可复用原挂载及镜像 `easyapi-easyapi:before-site-badge-fec886f93efd` 回退。

## 2026-12-23 系统更新弹窗

已在本地镜像 `fec886f93efd` 验证，详见[测试记录与截图](test-report.md#2026-12-23-系统更新弹窗)。沿用 `SystemUpdatesView.tsx` 文件位置实现 Liquid Dialog，路由表不再加载此视图。旧地址只做兼容跳转。

维护者要求用当前页面内的弹窗取代独立更新页。复用更新视图和现有接口，移除页面外壳与独立页面路由，避免跳转丢失筛选和未提交内容。常规模式管理员从两种菜单均可打开，移动端先收起抽屉。旧书签经权限检查后在管理仪表盘打开弹窗。普通用户仍返回个人仪表盘，简易模式不打开。无需数据迁移，回退可复用原端口、挂载和镜像 `easyapi-easyapi:before-update-dialog-82c2a798e112`。

## 2026-12-23 侧栏构建版本

已在本地 Docker 镜像 `82c2a798e112` 验证，详见[测试记录与截图](test-report.md#2026-12-23-侧栏构建版本)。无需迁移，回退可复用原挂载和镜像 `easyapi-easyapi:before-version-35b4ba08dbca`。

参考维护者提供的版本徽标，Logo 后显示 Rust build 和当前版本，保留此前隐藏项目名、仅常规模式管理员可见和点击进入系统更新页的约定。直接沿用原版本查询会在未命中缓存时访问外网，改为已鉴权的版本接口直接返回运行中二进制的版本号。响应字段和权限不变，检查新版本仍由原检查接口完成。不写数据库或公开配置。上一版本镜像为 `35b4ba08dbca`。

## 2026-12-23 侧栏顶部与菜单切换

已在本地 Docker 验证，见[测试记录与截图](test-report.md#2026-12-23-侧栏顶部与菜单切换)。上一版镜像保留为 `easyapi-easyapi:before-header-1c71265e8a18`。

按维护者要求，侧栏顶部隐藏项目名称，将「系统更新」从系统设置子菜单移到 Logo 后，保留原有常规模式管理员可见条件和页面权限。只保留一个入口，避免重复选中系统设置。个人中心和管理后台原来使用与容器相同的悬浮底色，改为区分悬浮、已选和键盘焦点。站点名称配置、登录页、更新操作和存储保持不变。回退可使用上一版镜像 `1c71265e8a18` 与原挂载。

## 2026-12-23 登录后统一侧栏

已在本地 Docker 验证，见[操作与截图](test-report.md#2026-12-23-登录后统一侧栏)。原镜像保留为 `easyapi-easyapi:before-sidebar-a0c5926fe68f`，需要回退时可将其重新标记为 `easyapi-easyapi:latest`，再执行 `docker compose up -d --no-build --no-deps easyapi`。

维护者要求把顶部用户导航并入侧边，并调整各端样式。保留横排导航会继续在窄屏截断，将全部个人入口堆在管理列表末尾又会增加滚动距离。本次采用一个侧栏，管理员在个人中心和管理后台之间切换菜单，普通用户只显示个人入口。头像、余额与账户操作固定在底部，手机通过紧凑标题栏打开抽屉。保留原路径、角色、功能开关、历史工单、自定义页面、引导和未保存编辑拦截。仅改登录后页面的界面，无数据库迁移。可通过还原本次前端修改并重建镜像或切回更新前镜像恢复原布局，沿用原数据与运行时挂载。

## 2026-12-23 网关管理与后台导航

已实施并部署至本地 Docker。实际入口、显示条件和旧链接见[页面功能树](page-tree.md#概览网关与账号资源)。调度策略使用 0474 单例表，模型管理复用分组表，请求规则复用原设置事务。升级、权限、写入冲突、页面和协议验证见[本次记录](test-report.md#2026-12-23-网关管理与导航)。

维护者已要求移除旧网关业务、补齐新网关配置与模型页面、简化后台模块和页面路由。旧版把调度混在系统设置，平台页只有一个 OpenAI 入口，分组模型只能在完整编辑表单内调整。继续扩充这三处会产生重复设置，另建独立服务又需要同步账号和计费数据。采用现有 Rust 引擎和独立管理页面，沿用 OpenAI、普通分组和单进程部署范围。

- 退役旧高级调度、上游低费率优先、OAuth 调度倍率的管理读写、权重与界面残留。历史值不清库，旧写入明确拒绝。去掉多平台选择页和旧网关设置入口。继续支持生效中的上游设置、冷却、准入、计费、代理、共用协议与功能开关。保持用户端、管理权限、历史账单和平台凭据不变。
- 原生 Anthropic 转发使用的整流器、Beta 规则和第三方搜索模拟不再用于 OpenAI。同步退役后台卡片、读写与测试入口、账号编辑时的探测和旧转发路径，旧模型回退、Claude 客户端版本和缓存注入不再接受在线配置，历史表与离线导入保留。OpenAI 的原生搜索工具、Messages 转换及计数接口按原权限使用，不迁移为搜索模拟。
- 后台按职责区分网关、账号资源、用户与业务、监控审计和系统设置。统一使用 `/admin/gateway` 及其子路径，旧收藏直接跳转。调度页管理选择策略、亲和、重试、限流、权重和排班。模型页复用分组候选、展示和转发配置，避免出现第二套映射数据。简易模式延用分组限制。
- 调度覆盖项独立保存，带版本检查，首次部署继续使用部署策略，可清除覆盖并恢复部署配置。新建数据库和旧版升级都须验证，升级现有实例前备份。回退时先停止写入，保留新库和密钥，用升级前镜像与配套快照恢复。需要保留升级后数据时先在副本验证仅回退新增策略存储。

## 2026-12-20 OpenAI 网关执行引擎替换

采用 Codex Proxy RS 的 Rust 执行架构，按 EasyApi 现有 HTTP、WebSocket 与 SQLite 契约适配。核心库负责调度、等待队列、请求快照与故障重选。唯一上游为 OpenAI。详见[网关架构与回退](openai-gateway.md)。项目交付、HTTP 注册和全量 Docker 验收分母沿用原表。

## 2026-12-20 仅移除用户端渠道状态

维护者更正范围后，恢复渠道定价、订阅及其他页面的路由、菜单与配套接口，沿用数据库中的权限与开关。恢复订阅的原有后台任务及计费规则。保留管理端渠道监控，撤下用户端 `/monitor` 和对应的公开及用户监控接口。详见[页面清单](page-inventory.md)。回退可使用前一版镜像及现有挂载。

## 2026-12-20 取消部署与运营合规确认

维护者要求移除强制确认。仅隐藏弹窗会导致管理 API 继续返回 423，故同时取消登录、路由和管理请求的回执前置条件。旧客户端仍可访问原有文档、查询和显式提交接口，历史回执按原版本保存。管理员角色、管理 Key 授权、审计和敏感操作二次验证继续独立执行。沿用原数据库，回退前后端镜像即可恢复原确认流程。

## 2026-12-17 React 前端切换

按维护者要求移除 Vue 运行时、单文件组件和构建插件。保留页面 URL、原接口与当前 OpenAI 业务范围。入口使用 React 19 和 React Router。363 个页面或组件通过共享的 React 与 MobX 控制器复用业务逻辑。详见[前端说明](../frontend/README.md)。

本次源码任务包括盘点、框架切换、页面迁移、依赖及脚本清理、编译及静态核查，完成 5/5，余 0（100.0%）。历史项目交付仍为 5/8，余 3（62.5%）。后端 HTTP 注册 645/645，余 0（100.0%）。Docker 验收 1/2，余 1（50.0%）。后端兼容、功能回归及最终报告仍未完成。回退时先保存后续工作，再整体恢复迁移前的前端源码、配置与锁文件，按原锁文件安装并构建。数据库无需变更。


## 2026-12-17 OpenAI 网关与业务范围调整

本次维护者指定新的交付范围。保留 EasyApi 账号、用户、积分账务和所需依赖，OpenAI 调度参考 codex-proxy-rs 的固定提交 f19b3c6b37。参见[调度、配置、退役范围与回退](openai-gateway.md)。本次 6 项为调度、会话、并发、重试与结算衔接、入口收窄、全流程推演，完成 6/6，余 0（100.0%）。历史项目 5/8，余后端兼容、功能回归、最终报告 3 项（62.5%），后端 HTTP 注册 645/645，余 0（100.0%），Docker 1/2，余 1（50.0%）。这三项是调整前口径，撤下旧路由后不可作为本版本覆盖率。

## 2026-12-17 OpenAI 连接弹窗和本地部署

[Docker 27 至 29](test-report.md#2026-12-17-openai-连接弹窗与-docker-27-至-29)移除连接弹窗的其他平台模式和模型偏好，按 OpenAI 目录选择，保留别名。27 整合 28/28、操作 13/13，29 使用同一后端，定向复测 7/7，均余 0（100.0%）。保留 SQLite 0461 和原卷。29 回退至 28 会恢复低对比度按钮。

## 2026-12-17 手动订阅连接测试

Docker 26 [个人 Key 真实生成及计费](test-report.md#docker-26-真实个人-key-计费复测)通过 5/5，管理连接实测通过 1/1，均余 0（100.0%）。Docker 25 在管理接口拒绝未保存身份种子的 `session`、`enforce` 账号。Docker 26 复用原生 HTTP 身份条件，对手动订阅文本探测的最终 JSON 和预期模型、原输入与设置进行完整比对。保留原有默认请求，额外接受可选 `reasoning_effort`。不改变后台任务、影子账号、设备身份与 Compact 的保护条件。无数据库变更，回退到 25 会恢复该场景的拒绝行为。[真实账号、原页面及 Rust 结果](test-report.md#docker-26-真实订阅连接测试)

## 2026-12-17 OpenAI 账号编辑与历史记录

单条编辑、批量修改、代理变更和影子同步保留退役平台的已有用量快照。原本按旧平台重算用量索引可能损失历史数据，故仅保留 OpenAI 当前所需的计费探测失效处理。退役协议字段禁止批量写入。SQLite 0461、授权备份和原路由不变。回退至 24 前备份，避免用旧版本修改带历史快照的账号。[Docker 25 定向检查](test-report.md#docker-25-定向检查)通过 21/21，余 0（100.0%）。[真实订阅文本](test-report.md#docker-24-真实文本复测) 5/5，余 0（100.0%）。

[Docker 25 统一入口](test-report.md#docker-25-整合入口)首轮 27/28，余 1（96.4%），账号保护复测后去重 28/28，余 0（100.0%）。[真实账号离线权限检查](test-report.md#docker-25-真实账号与个人-key) 5/5，余 0（100.0%），临时 Key 停用后重启仍拒绝请求。保留原账号和密钥。Live 成功路径仍需设备证明提供方、实际建会、控制转发和终态结算。带持久种子的 Codex 会话兼容和对应批量设置仍待处理。

## 2026-12-16 设置与账号调度

调度阈值与全局及各登录来源的注册额度只处理 OpenAI。管理设置不再提供 Grok 网关默认值。仅在界面隐藏会留下直调写入，整体覆盖映射又会丢失旧数据，故服务端拒绝混合更新，仅替换存量对象的 OpenAI 项。保留旧表、导入原文与恢复途径。SQLite 沿用 0461。回退到 21 将恢复旧设置语义。[Docker 22](test-report.md#2026-12-16-openai-调度阈值与-docker-22) 与 [Docker 23](test-report.md#2026-12-16-openai-注册额度与-docker-23) 各通过 58/58，真实账号原配置复测 5/5，均余 0（100.0%）。脚本合并原 44 项及设置 6、编辑 4、导出 4 项，单列复测不累加。

## 2026-12-16 仅使用 OpenAI 分组

按维护者要求取消平台选择、复合分组及其五个路由管理操作。仅隐藏表单仍可通过 API 派发，自动转换旧组又会改变 Key 的权限和计费。采用 0461 收紧运行视图，拒绝非 OpenAI 写入，保留原始分组、路由、绑定、历史用量和备份。旧 Key 不自动重绑。保留 OpenAI 模型转发和多分组排序。升级前排空请求、备份数据库并单独保存密钥。回退时恢复配套旧镜像和升级前备份，核对增量账务。

## 2026-12-15 运行平台仅保留 OpenAI

维护者确认移除其他上游平台及关联逻辑。仅隐藏选项仍会允许旧 Key 和任务进入调度，直接删除旧数据又会破坏备份、分组关系及账务核对。因此收紧运行视图、写入校验、网关和前端入口，删除专属路由和任务。0460 曾允许复合分组路由到 OpenAI，现由 0461 替代。保留 OpenAI 自定义端点、模型别名、Messages 和 Live，第三方站点登录不受影响。下文多平台记录按历史范围阅读。

升级前排空请求，备份 SQLite 并分开保管密钥。0460 只替换运行视图，保留所有原始记录，不重新绑定旧 Key。需要回退时停服并恢复升级前镜像及配套备份，单独核对升级后新增流水。

## 2026-12-15 增量迁移目标 v0.0.103

固定到远端 `main` 与 `v0.0.103^{}` 共同指向的 [895bbb145](https://github.com/AsukaCC/EasySub2api/tree/895bbb145330b837e5bee817749dda7a13326dac)。[与 v0.0.102 对比](https://github.com/AsukaCC/EasySub2api/compare/v0.0.102...v0.0.103) 共 3 个提交，20 个文件，增加 387 行，删除 80 行。沿用现有四平台限制。

按维护者要求迁移到最终上游模型匹配。继续按公开别名计费会导致同一目标的不同别名无法共用优惠。保留旧配置，管理员核对并重选映射目标后生效。公开模型列表沿用原名，旧账单保持冻结。无新路由、数据库迁移或自动改写。切换前备份规则并排空在途请求，回退时恢复 v0.0.102 镜像及原别名配置，保留已结算流水。

本次按 v0.0.102 以后的增量单独计 5 组。完成 4 组，余 1 组，80.0%。前次 6 组保持原验收记录。详见[定向测试](test-report.md#2026-12-15-v00103-目标模型优惠)。

- [x] 分组管理候选。`purpose=dynamic_rate` 使用数据库中的平台，按分组、复合路由、渠道和可调度账号收集目标。每一层统一删来源再加目标，OpenAI 透传和 compact 单独处理。
- [x] 分时优惠弹窗。保留 Liquid 组件、缺失值与中英文提示，不自动修改历史规则。
- [x] Rust 分组排序和 HTTP 费用冻结。已知最终模型只检查该模型和默认范围，预选时冻结各范围有资格的规则。图片也按实际账号模型选择。重试沿用原收据。
- [x] WS 轮次计费。每轮独立匹配最终模型，定向验证连发三轮及 HTTP 账单。另有旧版也会失败的 WS 异常帧回归，见报告。
- [ ] Live 成功建会后的费率冻结。已实现并单测会话模型和 `gpt-live` 回退。服务缺少 DeviceCheck 提供方及成功建会路径，`Session::billing_rate` 尚无生产调用。历史快照沿用原规则，不追溯重算。

### 2026-12-16 OpenAI 真实账号复测

真实 `gpt-6.2-sol`、`low` 已验证原配置与关闭指纹的隔离副本，5/5，余 0（100.0%）。原配置为未保存种子的旧会话，保留完整性检查。允许上游用量中的 attribution 对象后，SSE 终态、一次扣款及限额 Key 重启后对账通过。[结果与边界](test-report.md#2026-12-16-openai-真实账号复测与-docker-重建-14)

### 2026-12-15 OpenAI 真实账号联测

[定向检查](test-report.md#2026-12-15-openai-分组真实账号定向检查)共 5 项，通过 1，余 4（20.0%），与版本增量和全量验收分开统计。`session` 会话指纹与严格模式同时启用时，OAuth 账号在本地选号阶段被排除。仅在隔离副本关闭会话指纹后，`gpt-6.2-sol` 的 `low` 请求收到文本，但流以失败结束，调用未结算。待补齐指纹配置与选号兼容，定位流式终态及用量落账失败。

## 2026-12-15 增量迁移目标 v0.0.102

核对远端 `main` 和标签 `v0.0.102^{}`，均为 [9b2d6c796](https://github.com/AsukaCC/EasySub2api/tree/9b2d6c7965db0f596a8fbbe6386e4805162fe78a)。[上游 v0.0.99 至 v0.0.102](https://github.com/AsukaCC/EasySub2api/compare/v0.0.99...v0.0.102) 共 7 个提交，61 个文件（后端 38、前端 20、文档 3），增加 1,223 行，删除 213 行。此前五组加上模型专属优惠，增量实现与定向验证 6/6，余 0，100.0%。[测试证据](test-report.md#2026-12-15-v00102-增量复测)和下方项目交付统计分列。

第六组在分时动态规则 JSON 中新增可选的 `model`，空值沿用分组默认规则。去除首尾空白后最多 512 字节，拒绝通配符、换行和 NUL。Rust 按渠道映射前的请求模型精确匹配，先选有资格的模型专属规则，再回退分组默认，同范围取实际倍率最低者。分组排序和计费使用同一请求模型，WS 每轮按当轮请求定价。冻结的账单仍按选定规则和个人额度结算。首页按分组和模型分别展示，分组计数去重。无新增 HTTP 路径或数据库迁移。

上线前核对旧规则是否需叠加用户倍率，单独授权登录资料读取。回退到旧版前应先排空请求、导出配置并移除或禁用模型专属规则，旧程序可能把它们解释成全组优惠。再恢复旧镜像和原配置，保留已经产生的流水。四个平台的范围和 v0.0.89 历史统计口径不变。

## 2026-12-15 增量迁移目标 v0.0.101

按维护者要求对齐 [main 与标签 v0.0.101](https://github.com/AsukaCC/EasySub2api/tree/37d52a216367b24a4891dc6ebee9a1a4f8973b3d)。首次查询 GitHub Releases/latest 返回 v0.0.100，12 月 15 日复核时已指向 v0.0.101。`git -C ../EasySub2api diff --stat 773983343 37d52a216` 涉及 5 个提交、52 个文件（后端 30、前端 20、文档 2），新增 922 行、删除 166 行。保留 v0.0.89 交付统计基线和 v0.0.99 对照镜像。整库替换会覆盖本地平台范围、保护与界面适配，采用 Rust 增量更新。

分五组核对实现与定向测试。① OpenAI 严格模式设置和批量校验。② Codex 等价转换与脱敏诊断。③ 动态倍率选择、预览与分段计费。④ 首页优惠可见性和规则编辑。⑤ 独立登录资料读取权限及父账号范围。无新增路由或表。既有受限密钥不追加授权。缺省规则按上游关闭叠加，若要保持原计价须显式开启。部署前备份配置、排空在途账单，回退时先撤销新权限并排空新账单，恢复旧镜像和配置，保留已结流水。

## 2026-12-13 增量迁移目标 v0.0.99

维护者要求迁移最新版本差异。GitHub 最新发布重定向、远端 main 和 v0.0.99 指向 [773983343](https://github.com/AsukaCC/EasySub2api/tree/773983343095b9a3a0449c9b4168f6985b906fb6)。与保留的 v0.0.89 验收基线比较，325 个文件变更，新增 15,097 行、删除 36,983 行。按两个提交的最终行为核对，含中间版本撤回项。复核命令为 `git -C ../EasySub2api diff --stat 385a7400 773983343`。

采用增量移植，复用 SQLite、定点计费、现有 Vue 适配层和四平台范围。整体替换会覆盖本地页面调整，直接执行 PostgreSQL 293 会删除旧保护配置并改变 TLS 设置。按既有维护要求保留旧保护入口和 7 个接口，待另行批准后再考虑下线并先备份恢复所需的原值。中间版本新增又撤回的文本导入入口不引入。升级前可用原镜像回退，新增配置须兼容缺省值，既有受限密钥不自动追加权限。

增量核对按以下 10 组跟踪，完成以实现与对应场景验证为准。

1. 联网搜索鉴权和管理端错误提示。
2. 受限管理密钥的登录资料与模型归因权限、账号范围和脱敏。
3. 模型归因批量时段、额度暂停、ModelTrace v6 和历史兼容。
4. GPT-6.3 Astra、版本快照、Codex 目录与提示模板、参考价格。
5. 服务档位结算与请求、响应记录及账户配置。
6. Codex 额度、积分调度和手动、自动重置券。
7. 文本体积限制、Alpha Search、限流与 Retry-After。
8. HTTP、SSE、WebSocket 错误与 Chat / Responses 工具、推理和多模态兼容。
9. Antigravity 消息转换、流式用量、重试与渠道模型同步。
10. 其余管理员和用户操作差异、前端适配、旧数据回归与发布核对。

### 2026-12-14 差异落点与回退

v0.0.89 至 v0.0.99 共 17 个提交，后端变动 193 个文件、前端 110 个、其他 22 个。10 组差异均已落到本地代码并执行定向检查，完成 10/10，余 0，100.0%。增量验收口径限于本地实现与对应场景。全库独立累计 625/639，余 14，97.8%，尚未完成全量交付。[定向验证及剩余项](test-report.md#2026-12-14-扩展失败复测和增量发布核对)。

再次用 `git ls-remote origin HEAD 'refs/tags/v0.0.99^{}'` 和 GitHub 最新发布重定向复核目标。以下对应本仓库实现，历史版本的页面盘点仍以 v0.0.89 为准。增量测试独立记录在[测试报告](test-report.md)。

| 组 | 实现落点 | 验证重点 |
| --- | --- | --- |
| 1 | `settings/web_search` | Tavily Bearer、管理端 400 和会员拒绝 |
| 2 | `auth/scoped.rs`、`accounts/edit/scoped.rs`、`accounts/fingerprint` | 登录资料限写、归因读写、逐账号校验、跨组和所有者隔离 |
| 3 | `accounts/fingerprint/jobs/sampler.rs`、`modeltrace/score.rs`、`BulkFingerprintModal.vue` | Rust 负责任务、采样、额度与结算。通过 rquickjs 运行随包固定的 ModelTrace v6 评分核心，限制 128 MiB 和 30 秒，无文件和网络接口。保留旧结果和 MIT 声明 |
| 4 | `accounts/model_names.rs`、`responses_ws/astra.rs`、`gateway/tariff.rs`、`model_list/profiles` | 6.3 Astra 最终模型、日期快照、努力上限、Codex 模板、四档报价 |
| 5 | `fast_policy.rs`、`gateway/settlement.rs`、`gateway/response_model.rs` | 原请求、上游观察和结算分别保存，降档报价冻结并支持恢复 |
| 6 | `accounts/openai_quota`、`scheduling_threshold.rs`、`openai_health.rs` | OAuth 母账号显式启用、用券幂等、并发探测合并、额度过期重查 |
| 7 | `gateway/encoded_body.rs`、`accounts/availability.rs`、`http/rejection.rs` | 解压大小上限、Alpha Search、429 与全池冷却 503 的重试提示。`GATEWAY_RETRY_AFTER_MAX_SECONDS` 默认 300 |
| 8 | `responses_sse.rs`、`responses_ws/http` | 敏感错误、工具调用、思考量、图片、会话隔离、直连 Chat 推理别名。`OPENCODE_USER_AGENT_VERSION` 接受三段数字，缺省 1.19.6 |
| 9 | `messages/antigravity`、`gateway/gemini_models`、`accounts/dispatch/gemini`、`model_channels/mod.rs` | 提示顺序、计量、SDK 注释兼容、额度换号与渠道目录映射 |
| 10 | `SettingsView.vue`、两类 `UsageView.vue`、`UsageTable.vue` | 邀请奖励独立配置、用户名与图片费用、异步响应顺序。沿用已有导航和 Liquid 界面 |

升级前停止写入，保留原镜像、完整一致的 SQLite 备份和单独保管的对应密钥。0457 增加模型报价，0458 为调用表增加可空的档位和定价证据，0459 增加加密选券和冷却表。未引入上游删除保护数据的迁移。回退须先停新服务，单独保存升级后新增流水和未决兑换，恢复原版数据库、配套密钥和镜像，核对余额、流水、兑券状态后再开放流量。不要直接降级打开新库或重放未决扣款。空库及 0456 测试库重开验证不替代全量迁移恢复。

## 项目交付进度

2026-12-21 起，按维护者要求，暂不安排后端兼容、全量功能回归和最终测试报告。以下任务表与统计保留原阶段记录。日常工作按当前任务范围验证和汇报。

| 任务 | 状态 | 依据 |
| --- | --- | --- |
| 1. 梳理固定上游的页面和模块范围 | 完成 | [页面功能基线](page-inventory.md) |
| 2. 制定 Rust、SQLite 与兼容迁移计划 | 完成 | 本文的架构决策、迁移路径及交付条件 |
| 3. 建立仓库开发与报告规范 | 完成 | [AGENTS.md](../AGENTS.md) |
| 4. 实现范围内完整 Rust 后端、原界面兼容及两类旧数据导入 | 暂不安排 | [页面与子模块实施记录](page-inventory.md) |
| 5. 全量重构后在本地 Docker 分功能回归及复测 | 暂不安排 | [测试记录](test-report.md) |
| 6. 在本地 Docker 演练迁移、重跑、对账与恢复 | 完成 | [迁移记录](migration-report.md) |
| 7. 汇总并交付最终迁移报告 | 完成 | [固定版迁移验收报告](migration-report.md)，运营切换未执行 |
| 8. 汇总并交付最终测试报告 | 暂不安排 | [阶段测试记录](test-report.md) |

### 历史阶段统计

| 统计范围 | 总数 | 完成 | 剩余 | 完成率 |
| --- | ---: | ---: | ---: | ---: |
| 项目交付（上表 8 项） | 8 | 5 | 3 | 62.5% |
| Rust 后端 HTTP 方法与路径（v0.0.103，OpenAI 范围，合并可选配置与安装诊断） | 645 | 645 | 0 | 100.0% |
| [Rust HTTP 行为回归（第 85 轮，legacy-postgres）](test-report.md#docker-26-真实订阅连接测试) | 774 | 774 | 0 | 100.0% |
| [Rust 非 HTTP 单元和集成回归（第 86、87 轮）](test-report.md#rust-第-87-轮及迁移复测) | 879 | 879 | 0 | 100.0% |
| [前端 Vitest 第 89 轮](test-report.md#2026-12-17-openai-连接弹窗与-docker-27-至-29) | 2279 | 2279 | 0 | 100.0% |
| 全量重构后的本地 Docker 验收 | 2 | 1 | 1 | 50.0% |

[HTTP 全量回归](test-report.md#2026-12-16-http-归档边界与全量回归)在 774 项中用 49 项归档保护检查替换退役平台的成功派发，0 失败、0 忽略。HTTP 注册和用例通过率均不能代表所有模块已完成。Docker 定向 234/234、退役路由 107/107、真实账号 5/5、迁移演练 3/3，均余 0（100.0%）。Docker 全量 1/2，余 1（50.0%）。

**交付前验证 · 2026-12-16**　[安装与页面](test-report.md#2026-12-16-交付前回归与恢复演练)和[管理端操作](test-report.md#2026-12-16-管理端交互与迁移复测)原有 187 项，新增目录用量、订阅管理及 WS 多轮 3 项。[多轮复测](test-report.md#2026-12-16-openai-候选和多轮结算复测)通过后又增加映射优惠、账号转发与新建组默认候选 3 项，随后增加[支付配置与重启](test-report.md#2026-12-16-支付与归档隔离回归) 3 项，新增[历史权益隔离](test-report.md#2026-12-16-历史权益与账号批量更新) 3 项和[账号批量与备份](test-report.md#2026-12-16-docker-账号批量与备份回归) 8 项，随后新增[支付权限与只读容器备份恢复](test-report.md#2026-12-16-后端回归与迁移用量对账)各 3 项，再增加[OpenAI 重试与隐私筛选](test-report.md#2026-12-16-openai-重试与隐私筛选) 6 项和图片生成关闭时识图计费 1 项，再新增 [OAuth、导入重放和备份格式](test-report.md#2026-12-16-openai-授权和调度回归) 11 项，新增[归档账号只读](test-report.md#2026-12-16-归档账号只读与-openai-用量刷新) 3 项，累计 234/234，余 0（100.0%）。退役路由另计 107/107，余 0（100.0%）。页面渲染与操作分开核验。候选库独立恢复、旧库默认演练和组合迁移各 1/1，余 0（100.0%），迁移交付条件已满足，见[迁移记录](migration-report.md)。首次原生安装只初始化未使用的默认种子。SQLite 沿用 0461。

| 原计划任务（暂不安排） | 原核验范围 |
| --- | --- |
| 4 后端与导入 | 接入订阅账号 Live 设备证明、建会、控制和结算，补齐有种子的会话指纹与批量编辑兼容，处理严格 lint |
| 5 功能 | 从原菜单核验管理员和普通用户流程，覆盖启用与关闭、HTTP 与流式请求、并发扣款、后台任务、重启恢复，复测并记录失败项 |
| 8 测试报告 | 按模块去重汇总原始失败、复测、跳过和遗留风险，列出可复现命令、镜像及版本 |

**当前范围 · 2026-12-16**　从 650 项中移出复合路由的列表、创建、修改、删除和预览 5 项。固定版 752 项中共排除 107 项，默认覆盖 639 项，加可选配置 643 项，合并安装诊断后 645 项。已排除项无注册。此处仅衡量 HTTP 注册。[分组回归](test-report.md#2026-12-16-openai-分组定向回归)

**历史范围 · 2026-12-15**　[HTTP 盘点](../scripts/check-http-scope.py)已切到 v0.0.103。上游去重后从 759 项变为 752 项，净减 7 项。沿用此前已排除的 28 项，另移出 74 项旧平台专属管理、探测与网关操作，范围从 731 项降到 650 项。默认注册 644 项，开启可选配置后 648 项，合并安装诊断后 650 项。102 个已排除操作均未注册。此处只衡量路由注册，功能及恢复验收单独统计。[本轮报告](test-report.md#2026-12-15-openai-单平台定向回归)

**历史范围 · 移出 Anthropic 平台。** 本轮扣除 8 个平台专属 HTTP 操作。账号管理下生成普通和 Setup Token 授权链接、交换两种授权码、两种 Cookie 授权共 6 项，另有 Claude 重置额度查询和兑换 2 项。后两项虽挂在 OpenAI 管理路径，固定版服务要求 Anthropic OAuth 账号。原 759 项扣至 751 项，已匹配的 754 项扣除 6 项为 748 项，未匹配的 5 项扣除 2 项为 3 项。此次增幅来自范围调整。实际平台为 Anthropic 的运行场景退出本轮待办，其他平台的共用协议、迁移和数据查询继续验收。历史批次沿用当时的统计范围。 [固定版路由](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/server/routes/admin.go#L484) · [额度服务的账号条件](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/claude_reset_credits.go#L105) · [盘点脚本](../scripts/check-http-scope.py)

### 历史范围调整与 OpenAI Live 接入

维护者将运行账号限定为 OpenAI、Antigravity、DeepSeek、TypeSafe / Jev。账号专属 HTTP 范围从 736 减至 731，扣除 Gemini OAuth 能力、发起授权、交换授权码和 Google One 的单个及批量等级刷新。共用协议、保留平台通过自定义端点使用的配额功能继续保留。下文的 Grok 网关等实施记录按历史范围阅读。迁移 0456 添加运行账号视图，备份及历史账务继续使用原表。部署回退使用升级前备份及对应镜像。

Grok 账号管理退出本轮开发与验收。固定版的 13 个 Grok 管理操作及账号媒体资格的 GET、PUT 共扣除 15 项，其中 12 项此前已匹配，3 项未匹配。分母从 751 降至 736，已匹配数从 748 降至 736。历史阶段记录按当时范围保留。混合账号备份、分组关系、历史对账和 Grok 网关继续纳入交付。

OpenAI Live 沿用方案 A。缺少账号、设备或上游环境时，可跳过对应外部联测，报告记为“未测（跳过）”并列明原因。

| 流程 | 已确认的行为 | 待补的接入资料 |
| --- | --- | --- |
| OpenAI Live 新通话 | 保留订阅账号建会，使用对应设备证明建立控制连接，按通话终态结算。 | OpenAI 支持本服务取得该订阅账号设备证明的接口或 SDK 说明，包括适用环境以及建会与控制连接如何使用同一份证明。 |

2026-12-02 接入资料核对：

- Grok Build 文档列出交互式登录命令。本次查阅的公开资料未说明第三方后端怎样完成密码授权或将已有 Web SSO 会话兑换为 Build OAuth 令牌。固定版的能力查询和运行诊断均受管理员合规签收约束，Rust 已沿用该权限要求。[Build 登录命令](https://docs.x.ai/build/modes-and-commands) · [固定版签收中间件](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/server/middleware/admin_compliance.go) · [Rust 查询入口](../src/accounts/refresh/grok/sanity.rs)
- OpenAI 的订阅账号集成文档说明了 Responses 请求，实时控制文档说明了使用创建会话的项目凭据建立控制连接。本次查阅的资料未给出订阅账号 Live 建会和控制连接所需的设备证明接口。[订阅账号接入](https://developers.openai.com/siwc/token-sharing-open-source/codex-app-server) · [实时控制连接](https://developers.openai.com/api/docs/guides/voice-server-controls)

Live 分别跟踪建会、双向控制、终态计费与重复关闭。[固定版 Live 建会](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/openai_live.go#L178)

### 实施记录

账号保护开关和还原入口在解析出有效操作后，将开关值及确认值附在成功或失败响应上供审计中间件记录。未确认关闭的操作在配置写入前返回 400。[Rust 入口](../src/accounts/protection.rs) · [固定版处理](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/handler/admin/anti_degrade_handler.go#L124)

账号连接测试与指纹任务已按固定版区分普通账号探测和 OpenAI 订阅凭据的身份改写。合法的完整性模式不再单独阻止普通 API Key 探测。订阅凭据的改写检查及需要额外防降级策略的账号仍有缺口。[探测判断](../src/accounts/connection_test.rs) · [固定版出站行为](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/account_protection_probe.go)

Live 迁移的并发租约盘点同时检查心跳和 Redis 集合剩余寿命，集合在采样时到期即计入过期。复核方法见[迁移记录](migration-report.md)。

Grok 手动回调的查询字段解析已对照固定版修正。验收复用原 HTTP 用例，用同一会话验证解析失败、修正输入及并发兑换。[固定版解析](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/pkg/xai/oauth.go#L600) · [待测场景](test-report.md)

余额计费准入已接入旧站 `billing.minimum_balance_reserve`。优先级从高到低为 EasyApi 显式覆盖、旧站环境变量、旧站 YAML、默认值。Docker 回归覆盖旧配置启动和 Live 钱包余额临界值。[配置实现](../src/gemini_config.rs) · [待测场景](test-report.md)

**任务 4 · Live 建会请求。** JSON 和 multipart 入口均保留 SDP 文本及原始会话对象，模型转发只替换首个匹配字段的值。准入阶段按更新后的会话取内容审核字段。两种输入格式的上游调用仍待接入。[请求实现](../src/personal_keys/gateway/live/request.rs) · [固定版建会请求](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/openai_live.go#L360)

**任务 4 · Live 建会的会话模型。** 两个入口共享对原始会话 JSON 的模型查找。会话模型转发和退役校验按固定版 GJSON 的读取顺序执行。模型通过校验后再进入内容审核和计费准入。成功建会按方案 A 对接订阅账号设备证明。[请求解析](../src/personal_keys/gateway/live/request.rs) · [固定版退役校验](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/retired_models.go#L44)

**任务 4 · Live 已扣费通话的恢复。** 对源站已经扣费、尚未标记关闭的通话，迁移器现在还核对输入、输出、缓存写入、缓存读取、图片输入和图片输出六项费用。固定版的实时音频按时长计价，两种定价路径均只填写总价和实收。源记录出现非零分项时计入迁移报告并保留待对账。安装时发现候选库分项异常会回滚补关和名额释放。[固定版音频选价](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/openai_gateway_usage.go#L685) · [恢复实现](../src/bin/easyapi-users/live_cache/identities.rs)

**任务 4 · Grok OAuth 账号的媒体资格。** 编辑弹窗使用的资格查询和保存接口已接入完整权限管理 Key。写入时在同一事务内复核权限、保留其他账号设置并回读保存结果。自动判定沿用固定版的 JWT 与旧账号字段优先级。旧数据中数字型套餐字段按文本标签解释，JWT 的数字套餐声明按供应商枚举解释。SQLite 版本为 0455。本项修正两个已注册入口的行为。[资格接口](../src/accounts/grok_media.rs) · [自动判定](../src/accounts/grok_media/observations.rs) · [固定版权限目录](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/pkg/adminaccess/catalog.go#L94)

**任务 4 · 账号管理的分组绑定。** 固定版按账号加载关联记录，再按分组 ID 加载可见分组。Rust 的管理员列表、详情现按相同顺序构造 `account_groups`、`group_ids` 和 `groups`。每条关联带账号、分组、优先级和创建时间。受限管理 Key 沿用原权限投影。SQLite 0455 为新绑定记录时间；从旧站快照首次绑定时写入源微秒值，并在同一事务内逐条回读。已有绑定的预检会报告时间差异。[管理员响应](../src/accounts/list/memberships.rs) · [迁移对账](../src/accounts/import/groups.rs) · [固定版关联加载](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/repository/account_repo.go#L3656)

**任务 4 · OpenAI Live 迁移时恢复已扣费通话。** 迁移器从同一 PostgreSQL 快照读取终态用量的微秒时间、原始请求模型、上游模型、用户倍率、账号倍率、账号统计成本及账号计费点数。候选库按同一笔用量逐字段核对，连同扣费回执、用户实收和计费路由校验成功才补记关闭、释放对应名额。模型空值和账号价格缺失沿用源记录。SQLite 沿用 0454。成功建会、上游控制传输和新通话结算仍待实现。[切换恢复](../src/bin/easyapi-users/live_cache/identities.rs) · [固定版通话关闭顺序](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/openai_live.go#L901)

**任务 4 · 管理员编辑等级规则与分配成员。** 目录和详情批量加载档位及其引用数，单人分配查询沿用旧客户端的空值与统计字段。按原版重建档位时间，编辑应答中的倍率保留八位，保存后按四位读取。成员批量变更在同一事务内校验用户、规则及权限，成员页对搜索词按字面匹配。HTTP 路径统计沿用上表，本批功能待 Docker 验收。[成员管理](../src/user_directory/levels/members.rs) · [规则](../src/user_directory/levels/rules.rs) · [固定版仓储](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/repository/user_level_rule_repo.go)

**任务 4 · 用户等级的滚动消费。** 固定版在部署时区往前推 7、14、30 个日历日，读取起点及之后、计算时刻之前的正消费。管理员批量等级、用户详情、模型广场、按等级投放的公告和网关选价现沿用同一时区。顶层 `window_from` 按原契约在七天规则下显示日历起点，其他规则下显示往前 168 小时；每条规则始终显示自己的日历起点。完整权限管理 Key 可查询批量等级。SQLite 0454 补齐已有已核对历史库中缺失的近期消费事件。数据库升级、功能及迁移恢复待在 Docker 验证。[固定版等级选择](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/user_level.go#L336) · [窗口计算](../src/groups/rates.rs) · [升级脚本](../migrations/0454_level_spend_window.sql)

**任务 4 · 分组动态折扣。** 原管理 API 的规则摘要现支持完整权限管理 Key。规则保存、摘要和实际选价共用固定版 Go 的时间解析与 UTC 窗口键。迁入的个人或旧共享额度可带超过八位的小数。参与资格按原门槛判断，展示保留个人额度原值，管理摘要和入账按八位小数取整。SQLite 沿用 0453。已有冻结报价使用整数额度，旧值 0 表示不限额。正额度取整后为零时，新冻结报价把额度记为 JSON null，入账时按零可用额度处理。退回旧程序前须先结清含此值的在途请求，或恢复切换前的一致备份。Docker 场景见[测试记录](test-report.md)。[固定版规则](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/user_level_rules.go) · [个人用量与计费选价](../src/groups/rates.rs)

**任务 4 · 分组实收的午夜边界。** 固定版页面请求和后台任务分别经过两次 Go 自然日转换，已发布日汇总的明细起点则由 PostgreSQL 将截止日期转换为 UTC。Rust 已分别接入这两种计算。分批回填按每条明细的本地日期累计，遇到重复或缺失的午夜时，将相关日期放在同一写事务中。重新接手处于时钟跳变处的截止日期时，从当日最早有效时刻或首笔保留明细开始，保留之前已发布的分组实收。沿用 SQLite 0453。[固定版日期函数](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/custom_group_usage_rollup.go#L23) · [固定版明细起点](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/repository/custom_group_usage_rollup_repo.go#L13) · [Rust 回填](../src/usage_history/admin/group_summary/rollup.rs)

**任务 4 · 分组费用统计与旧库对账。** 完整权限自定义管理 Key 可读取用量汇总和单组统计。汇总累计实收，详情累计原价。本地生成的单组单日合计可能超过源库单条用量的精度上限，汇总现按十位定点小数读取。历史汇总时区或截止日期失效时，明细回退起点对齐固定版 SQL 的 Unix 纪元。迁移时从候选库读回分组、日期、金额及汇总状态再提交。SQLite 沿用 0453。待 Docker 核对夏令时午夜跳变时的分日边界。[固定版汇总查询](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/repository/custom_group_usage_rollup_repo.go#L13) · [明细统计](../src/usage_history/admin/group_stats.rs)

**任务 4 · 分组用户 RPM 覆盖。** 保存与清空操作在同一 SQLite 写事务中校验调用凭证并替换本组 RPM。按原始用户 ID 去重后再解析数据库 UUID。两个拼写指向同一用户且均有待写额度时，整批返回错误；清空和赋值同时指向该用户时保留赋值。逐用户写入已合为一次批量 upsert。SQLite 沿用 0453；Rust 仍按现有数据库限制拒绝超过有符号 32 位的额度，固定 Go 版本在写库前会窄化该数值。Docker 回归待执行。[固定版仓储](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/repository/user_group_rate_repo.go#L358) · [Rust 实现](../src/groups/overrides.rs)

**任务 4 · OpenAI Live 终态回执。** 固定版按通话时长结算音频，终态用量行没有视频计量。迁移器在源库确认回执时检查视频数量、分辨率和时长，在候选库补关前再次核对。下一步在 Docker 用同时含实时音频和视频历史的源快照验收。新建通话的实际终态扣费仍待实现。[固定版终态](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/openai_live.go#L1036) · [候选库核对](../src/bin/easyapi-users/live_cache/identities.rs)

**任务 4 · 旧账号 ZIP 整包预检与重跑。** 本地导入工具与 Rust 的账号、代理及包头解码器现按同一套 ASCII 字段名检查大小写变体。已知行字段或账号、代理数组重复时，整包预检先报告来源账号，再退出。重复标量包头按出现顺序处理。提交仍使用导出文件原字节。回执连接中断时，工具报告当条来源 UUID 和操作阶段，可在同一目标重跑原 ZIP。数据库沿用 0453。[导入工具](../scripts/import-account-backup.py) · [Rust 解码器](../src/proxies/dto.rs)

**任务 4 · 本机恢复的目录发布。** Linux 和 macOS 的 `easyapi restore` 在目标同级的私有目录中完成解压、SQLite 校验、会话清理和同步。完整数据库以不可覆盖的目录重命名一次发布。旧用户候选库的发布复用同一操作。恢复进程在发布前退出后可向同一新目标重试；若目标已出现，应先核对已发布数据。SQLite 沿用 0453。[恢复实现](../src/backup.rs) · [候选库发布](../src/bin/easyapi-users/candidate.rs)

**任务 4 · Gemini Google One 套餐刷新。** 单账号和批量入口按完整管理权限处理。上游批量 handler 请求一页 10,000 条，但仓储执行查询时将页长限制为 1,000。Rust 已按实际分页行为修正，显式指定账号 ID 时仍可刷新该页之外的账号。写回 Drive 用量与套餐前，服务复核调用凭证、账号凭据和当前代理地址。数据库沿用 0453。[上游处理](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/handler/admin/account_handler.go#L3079) · [实际分页上限](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/pkg/pagination/pagination.go#L53) · [Rust 实现](../src/accounts/gemini_oauth/tier_refresh.rs)

**任务 4 · 账号批量刷新凭据。** 固定版的批量入口要求完整管理权限。Rust 现可用完整权限自定义管理 Key 读取候选账号、逐账号刷新并读取汇总，每一步均复核原凭证。单账号的 `accounts.refresh` 规则继续用于单账号入口。数据库沿用 0453。[固定版批量处理](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/handler/admin/account_handler.go#L1760) · [固定版权限表](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/pkg/adminaccess/catalog.go#L95) · [Rust 实现](../src/accounts/batch_refresh.rs)

**任务 4 · OpenAI 已存账号刷新。** 专属入口接受完整权限管理 Key。账号持有刷新令牌时，即使调用方断开，服务进程仍持有该账号的刷新租约并等待上游结果，收到替换令牌后先复核权限并写库，再请求可选账号资料。该入口返回普通账号详情。通用入口的受限调用继续使用原有的 60 秒期限。Docker 验收待执行。[固定版处理](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/handler/admin/openai_oauth_handler.go#L310) · [Rust 实现](../src/accounts/refresh.rs)

**任务 4 · 通用单账号刷新与受限管理 Key。** `POST /api/v1/admin/accounts/{id}/refresh` 按固定版的 `accounts.refresh` 权限复核账号范围、影子关联和凭证写入。受限请求的处理期限为 60 秒，成功仅返回账号 ID 和状态；OpenAI 的令牌与补充资料在最终范围校验后一起写入。普通管理页面和完整权限 Key 在返回运行资料前复核权限。沿用 SQLite 0453 和原页面。HTTP 路径匹配数沿用上表。[固定版处理](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/handler/admin/custom_admin_key_accounts.go#L188) · [Rust 刷新实现](../src/accounts/refresh.rs)

**任务 4 · Grok 令牌刷新权限。** 按固定版管理权限表，自定义管理 Key 需要完整权限才能刷新调用方提供的 Grok 令牌或指定 Grok 账号。Rust 在出站前以及返回令牌或写入账号前均核对原调用凭证。复用现有刷新租约，HTTP 路径统计和 SQLite 版本沿用上一轮。Grok 密码及 SSO 三个操作仍在范围内，未计入已匹配。[固定版权限表](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/pkg/adminaccess/catalog.go#L94) · [刷新入口](../src/accounts/refresh/grok.rs)

固定版的密码登录依赖外部代解验证码服务；SSO 校验和批量转换共用浏览器会话兑换流程。维护者已选择方案 A，原页面三个操作均保留。所需接入资料见本文的上游接入决定。[固定版服务契约](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/grok_oauth_service.go#L240)

**任务 4 · 旧备份的账号行和代理行。** 账号预检、应用及代理导入现支持固定版已知行字段的 ASCII 大小写变体。原始文件摘要和 Rust 账号行回执仍按各自原输入核对。早期 Rust 回执丢失了非小写代理字段的信息，升级后若无法确认同一请求，返回 409。冲突拼写返回 400；这是与 Go 按出现顺序读取重复字段的差异。数据库沿用 0453。功能验证见[待测场景](test-report.md)。[固定版数据定义](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/handler/admin/account_data.go#L27) · [Rust 导入事务](../src/accounts/import.rs)

**OpenAI Live / 控制连接的浏览器来源。** 固定版的两个控制入口共用 coder/websocket 的有序主机模式。Rust 在创建网关时编译配置，支持指定端口、单字符、多字符、字符组、取反范围及转义。跨来源匹配遇到无效主机模式即停止；URL 配置项本身解析失败时跳过。合法 IPv6 地址继续按完整地址和显式端口匹配。已迁入的通话仍按 Key、用户和入口分组核对归属。数据库沿用 0453。实际连接上游需要与该通话关联的设备证明及控制传输，继续列为未完成。[固定版处理](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/handler/openai_live.go#L223) · [固定版依赖的匹配规则](https://github.com/coder/websocket/blob/v1.8.14/accept.go#L228) · [Rust 匹配](../src/personal_keys/gateway/live/origins.rs)

**管理员账号授权 / 过期会话后台清理。** 固定版 Grok、Gemini 和 Antigravity 各自每五分钟清理一次临时授权会话。Rust 服务启动后扫描这三类 SQLite 会话，随后每五分钟再扫描。每个写事务最多删除 256 条；尚在有效交换租约内的 Gemini、Antigravity 回调可继续完成。此项属于任务 4，沿用 SQLite 0453。[固定版 Grok](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/pkg/xai/oauth.go#L224) · [Gemini](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/pkg/geminicli/oauth.go#L89) · [Antigravity](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/pkg/antigravity/oauth.go#L343) · [后台任务](../src/accounts/oauth_expiry.rs)

**OpenAI Live / 迁入通话的用量与扣费核对。** 固定版按通话摘要写入扣费回执和用量，两者可以独立留存。任务 4 已把候选库的历史用量纳入已扣费通话的补关和未决费用试算。补关时，同一 Key 出现第二条同请求用量或另一把 Key 出现同请求 Live 用量，整批回滚。试算时即使没有扣费回执，同样的用量证据也会将该通话转入待核对计数。SQLite 升至 0453。[固定版结算](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/openai_gateway_usage.go#L571) · [候选库补关](../src/bin/easyapi-users/live_cache/identities.rs) · [试算](../src/personal_keys/gateway/live/price_preview.rs)

**账号与代理管理 / 旧备份包头及空行。** 两个管理入口按 ASCII 大小写读取包头，校验版本、类型、导出时间与影子账号计数。账号预检、正式导入和迁入的 Go 回执共用包头解码。数组内的 null 代理或账号按空行进入对应校验。重复声明账号或代理数组时返回 400，避免对同一份备份选取不同的记录。SQLite 沿用 0452。此项属于任务 4。[共享包头](../src/proxies/dto.rs) · [旧回执](../src/accounts/import/legacy.rs)

**OpenAI Live / 带路由规则的压缩建会请求。** 固定版在组合分组、多分组或存在模型转发规则时先读取请求体。两个 Rust 建会入口已在该步骤支持 gzip、x-gzip、zlib 封装的 deflate 和 zstd。请求体在解压前受网关大小配置限制，解压后上限为 64 MiB，zstd 窗口上限为 8 MiB。解析失败、超限分别返回 400、413，正常解码后继续执行原模型校验、审核和准入。本项属于任务 4，成功建会、控制转发及终态扣费仍待接入。[固定版路由](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/server/routes/gateway.go#L507) · [固定版解码](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/pkg/httputil/body.go#L233) · [Rust 入口](../src/personal_keys/gateway/live.rs)

**OpenAI Live / 跨 Key 的旧扣费回执。** 固定版在扣费完成后另写用量日志。迁移时按通话请求标识查询源端热表和归档表。只要另一把 Key 已有回执，保留未决账务资料并停止该通话的补关和费用试算。候选库安装与试算也按通话标识复核。此项属于任务 4，范围与统计分母沿用上表。[固定版入账顺序](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/openai_gateway_usage.go#L587) · [迁移核对](../src/bin/easyapi-users/live_cache.rs)

**Grok 独立搜索 / 简易模式与请求准入。** 网页搜索、X 搜索及其别名已按固定版顺序在内容审核前检查计费资格。有 RPM 限额的标准模式请求先记录一次，切换账号时重新检查资格。成功的简易模式搜索保存费用及受理时的 Key 窗口策略，结算与恢复均读取同一回执。属于任务 4，SQLite 升至 0451。[固定版搜索入口](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/handler/gateway_web_search.go#L84) · [固定版结算](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/gateway_usage_billing.go#L1045) · [Rust 实现](../src/personal_keys/gateway/messages.rs)

**Grok 语音 / 简易模式计费。** 固定版 TTS、STT 和实时语音都交给 RecordUsage，并按部署模式决定是否只更新 Key 窗口。Rust 的 HTTP 与 WebSocket 入口已接入简易准入，结算按受理时保存的模式及窗口开关处理，服务重启后可继续处理已计量回执。属于交付任务 4，SQLite 升至 0450。[固定版语音入口](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/handler/grok_audio.go#L271) · [固定版计费](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/openai_gateway_usage.go#L571) · [Rust 回执](../src/personal_keys/gateway/grok_voice_billing.rs)

**账号管理 / 普通备份预检。** 交付任务 4 已接入普通 JSON 的回滚试算，复用正式导入的权限、去重、逐行处理及回执逻辑。已迁入的 Go 成功回执可预览，可重试回执在试算事务内演练更新。预检完成后回滚，正式提交成功后才派发后台探测。带来源清单的预检继续返回原对账字段。[导入事务](../src/accounts/import.rs) · [固定版导入](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/handler/admin/account_data.go#L228)

**OpenAI Live / 已收款通话缺少控制映射。** SQLite 0449 支持在缺少原入口组、候选库缺少对应归属或映射已超过保留期时补记通话关闭。安装时逐项核对同一源快照的计费回执与用量行，包括实际计费分组、订阅、模型、入口和上游路径。独立关闭记录只关联历史用量。专属于该通话的剩余租约名额在同一事务内释放。本项计入交付任务 4。[迁移实现](../src/bin/easyapi-users/live_cache/identities.rs) · [固定版关闭顺序](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/openai_live.go#L901)

**迁入待付充值单。** 会员查单、签名回调、取消前查单及后台到期已接入历史订单的支付实例绑定。旧交易号只有商户订单号时，经核验的渠道回执可写回实际交易号。五渠道复用已有收款与钱包履约事务。此项计入交付任务 4，路由统计沿用上表，功能结果待 Docker 验收。[实例绑定](../src/user_directory/payment_orders/provider_binding.rs) · [查单与核款](../src/user_directory/payment_orders/reconcile.rs) · [固定版订单生命周期](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/payment_order_lifecycle.go)

**订单管理 / 迁入充值单重试。** 已付款的旧充值单从原管理页重试时，先核对原本金、赠金的幂等键、对应流水及赠金批次，再补发缺项。原站已经发放的返利和已核销的充值码也参与核对。仍处于有效处理期的订单沿用五分钟租约。范围包含会员查询已付订单时恢复履约；旧待支付订单各渠道的收款确认与到期处理另行跟踪。属于交付任务 4。[固定版履约](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/payment_fulfillment.go#L335) · [原钱包流水](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/repository/user_wallet_repo.go#L233) · [Rust 恢复实现](../src/user_directory/payment_orders/fulfillment/imported_recharge.rs)

**OpenAI Live / 旧通话的终态计费试算。** 迁移器对已到期且没有扣费回执的通话，在同一候选库快照中分别计算普通模式的各个账项，以及简单模式下启用 Key 窗口计费时的增量。先确定动态费，再判断关联订阅能否承担该笔消费。试算不写流水。新通话建会、控制及实际终态结算仍属任务 4。[固定版计费命令](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/gateway_usage_billing.go#L345) · [固定版事务顺序](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/repository/usage_billing_repo.go#L116) · [Rust 分项试算](../src/personal_keys/gateway/live/price_preview/postings.rs)

**OpenAI Live / 已结算通话的切换顺序。** 使用量历史和计费去重记录均写入候选库后，迁移器逐笔核对来源、用量行 ID、通话摘要、Key、用户、账号、时长、记录时间及原价和实收。固定版本的 Live 终态记录使用音频时长，Token 与图片计数为零。源端计量矛盾时保留未决资料。候选库回执与源端已核实回执不符时，整批补关及名额释放回滚。此项属于任务 4，新增通话的结算仍待实现。[上游终态结算](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/openai_live.go#L901) · [候选库核对](../src/bin/easyapi-users/live_cache/identities.rs)

**微信支付 / 原退款编号与补提。** 查单优先使用历史回执编号。需要补提时使用最初的请求编号；旧记录没有请求编号时，用原商户订单号和分金额生成固定编号。渠道回执按当次操作的编号核对。适用本地与迁入退款，待 Docker 验收。[固定版微信退款恢复](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/payment/provider/wxpay.go#L490) · [Rust 实现](../src/user_directory/payment_orders/wxpay/refund.rs)

**本地退款工单 / 审批后派发。** 管理员审批、会员自助退款和后台恢复共用渠道核对。派发时在认领事务中读取实际配置，比较审批时封存的渠道、实例和订单身份，再用本次读取的配置在事务外请求渠道。首次提交前发现商户变更会写入失败原因并释放冻结；提交后发现差异会保留原退款和资金，允许管理员重新查询。后台只接手已等待两分钟的 RESERVED 工单。属于交付任务 4，沿用 SQLite 0448。[派发](../src/user_directory/payment_orders/ticket_refund/dispatch.rs) · [固定版执行与恢复](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/payment_refund_v2.go#L777)

**充值退款 / 支付实例配置和商户快照。** 工单退款和迁入退款首次提交前，使用实际配置核对支付宝应用、Airwallex 商户与币种及微信支付构造参数。能确定失败时，失败原因和积分释放在同一事务写入。已提交的迁入退款在当前配置无法核对时保留原状态和冻结积分。此项计入任务 4；SQLite 沿用 0448。[固定版提交顺序](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/payment_refund_v2.go#L838) · [渠道检查](../src/user_directory/provider_directory/managed/refund.rs)

**充值退款 / 并发查单和提交结果不明。** 订单查询、工单处理、后台扫描共用迁入退款认领。认领和退款版本在同一写事务提交，凭原请求编号到渠道核对。接手后，前一请求的迟到响应只能读取当前状态。首次调用无有效回执时，原订单转 REFUND_PENDING，退款记录转 PENDING 并记 PROVIDER_SUBMISSION_UNCERTAIN。后续查询失败时保留资金和原结果，管理员可以再查。属交付任务 4，待 Docker 功能与迁移验收。[固定版认领和结果不明处理](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/payment_refund_v2.go#L809) · [Rust 恢复入口](../src/user_directory/payment_orders/imported_refund.rs)

**充值退款 / 原支付实例。** 会员报价、管理员退款工单和迁入退款恢复按订单快照或原实例列定位支付实例，再读取实例的渠道类型。仅有支付方式、显式实例冲突或快照渠道冲突的订单无法派发。提交状态不明的旧退款在本地首次查询时保存渠道核对资料，保留原提交时间。此项计入交付任务 4。[固定版退款实例](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/payment_refund.go#L50) · [实例解析](../src/user_directory/payment_orders/provider_binding.rs) · [恢复事务](../src/user_directory/payment_orders/imported_refund.rs)

**OpenAI Live / 扣费后原分组归档或 Key 删除。** 切换时按固定版顺序核对终态用量与扣费回执，再写关闭记录和释放该通话独占的租约。旧分组已归档、Key 已移组时保留原分组。Key 已软删除时，须以源库核对原所有者、删除时间不早于用量时间、冻结计费归属及终态回执。此项属于交付任务 4，待 Docker 演练。[归属核对](../src/bin/easyapi-users/live_cache.rs) · [候选库写入](../src/bin/easyapi-users/live_cache/identities.rs)

**迁入订阅 / 到期释放（SQLite 0448）。** 扫描到期的待付订阅时，后台在写事务外按原渠道查单，使用站点时区处理到账。未付款时重新读取订单和渠道绑定，核对冻结归属，原子更新到期状态、释放库存及钱包并写系统审计。全钱包且无渠道交易的订单可凭原冻结处理。混合付款在到期后五分钟内确认到账时，可使用已释放库存和钱包的迟到付款流程。绑定可核对且没有付款证据时，已尝试的首次渠道查询失败也可按固定版推进本地取消或到期。已报告付款后复查失败、金额不符、订单身份或资金证据冲突时保留订单。项目交付任务 4 进行中。[到期工作线程](../src/user_directory/payment_orders/expiry.rs) · [释放事务](../src/user_directory/payment_orders/cancel.rs) · [固定版到期检查](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/payment_order_lifecycle.go#L462)

**迁入订阅 / Stripe、Airwallex 与取消前查单。** 两个渠道已接入旧订阅的签名回调、会员查单、归档恢复和中断后发放。Stripe 按渠道最小单位换算；Airwallex 保留回执的实际精度。会员和管理员取消有渠道的迁入订阅时，先在事务外查单；查到付款或付款金额冲突时返回 `already_paid`。确认未付后复核订单、归属及渠道绑定，沿用既有库存和钱包释放事务。渠道无应答的后续处理见 0448；订单不符或状态不明时保留待付。后台每轮按创建时间主动核验最多 20 笔尚未到期的支付宝、微信方式订单（含易支付代理方式），核验使用站点时区。过期释放见 0448。项目交付任务 4 进行中。[取消](../src/user_directory/payment_orders/cancel.rs) · [查单](../src/user_directory/payment_orders/reconcile.rs) · [定期核验](../src/user_directory/payment_orders/expiry.rs) · [固定版生命周期](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/payment_order_lifecycle.go#L389)

**迁入订阅 / 支付宝与微信支付。** 两个官方渠道的签名回调、会员查单和带令牌的支付返回页共用原订单的币种、商户与实例绑定。无固定实例的迁入订单从完整渠道目录判定唯一候选，已确认收款的订单在履约中断后可由会员再次核验。SQLite 0447 使源站已归档的取消订单、迁入后在本地归档的取消订单可接收迟到回调。正常查询仅在确认收款后恢复可见。Stripe、Airwallex、取消与定期核验进展见上节。项目交付任务 4 进行中。[渠道绑定](../src/user_directory/payment_orders/provider_binding.rs) · [确认与恢复](../src/user_directory/payment_orders/record.rs) · [固定版历史实例选择](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/payment_refund.go#L32)

**会员支付 / 易支付迁入订阅订单。** 已接入签名回调、会员主动查单与支付返回页查单。确认付款后使用站点时区发放或排队，自动履约独立于管理员重试审计。签名回调沿用渠道查单复核，并核对商户、实例、金额和交易号。已取消的可见订单可恢复；超过过期宽限期的回执只记审计。后续官方渠道与归档恢复进展见 0447。交付任务 4 进行中。[易支付回调](../src/user_directory/payment_orders/easypay/notification.rs) · [查单](../src/user_directory/payment_orders/easypay.rs) · [固定版到账处理](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/payment_fulfillment.go#L144)

**管理订单 / 迁入订阅重试失败（SQLite 0446）。** 核对来源后，订阅信息缺失、分组停用、排队或库存冲突时回滚本次发放，再记录订单失败及审计。钱包全额付款释放可核实的未扣冻结，混合付款保留仍有效的冻结；两类订单均只释放可归属本单的库存。已扣资金保留。数据库写入失败回滚本次处置。易支付进展见上节；其他渠道和实际验收仍待完成。项目交付任务 4 进行中。[失败处置](../src/user_directory/payment_orders/fulfillment/imported_subscription.rs) · [固定版履约](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/payment_fulfillment.go#L545)

**管理订单 / 迁入订阅首次发放与钱包结算（SQLite 0445）。** 管理员重试已付款订单时，冻结仍有效则按原充值及赠金分摊扣除冻结，混合支付的冻结已释放则以订单幂等键核对旧流水，必要时按可用赠金和充值余额补扣。既无分配审计、有效来源记录，也无精确订单备注时，按站点时区和平台已有订阅直接开通或排队。钱包变动、库存、权益、成功审计与订单完成一并提交。失败释放进展见 0446。计入交付任务 4。[履约入口](../src/user_directory/payment_orders/fulfillment/imported_subscription.rs) · [钱包结算](../src/wallet/imported_subscription.rs) · [固定版分配与排队](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/subscription_activation.go#L140)

**管理订单 / 迁入订阅履约重试。** 对有付款时间、源端钱包已结算且已有权益依据的订阅订单，管理端可以补卡、消费库存并完成订单。库存已释放时按当前可售数量重占，待激活订阅的卡留到激活时发放。后续首次发放与钱包结算见上方 0445 实施记录。计入交付任务 4，SQLite 升至 0444。[重试事务](../src/user_directory/payment_orders/fulfillment/imported_subscription.rs) · [固定版履约](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/payment_fulfillment.go#L627)

**下单通知 / 收件语言。** 充值及订阅下单通过身份、订单输入和取消频率检查后，按原页面的 `Accept-Language` 更新用户及邮箱的通知语言。语言变更单独提交，实际下单重新核对权限、配置和套餐。后续库存、余额或网关拒绝订单时，已保存的语言仍可用于下一封通知。此项计入交付任务 4，沿用 SQLite 0443。[Rust 下单](../src/user_directory/payment_orders/create.rs) · [固定版下单顺序](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/payment_order.go#L57)

**会员充值 / 微信授权、下单与限额。** 微信内浏览器需要 OpenID 时，先按选中的官方支付实例返回授权入口和报价。拿到 OpenID 后，实际下单在写事务内检查待支付订单数和用户当日充值额度。用户额度按 UTC 自然日统计本金，实例按站点时区统计实付金额，两者均利用既有付款日期投影筛选记录。H5 预下单遇到固定版识别的商户未获授权错误时，原页面可展示微信内打开或扫码提示。计入任务 4，SQLite 沿用 0443。[Rust 下单](../src/user_directory/payment_orders/create.rs) · [固定版下单顺序](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/payment_order.go#L153)

**Live 通话迁移 / 控制状态对账。** SQLite 0443 为已迁入的通话保存源快照中的控制状态。迁移器逐行回读，并核对源端已关闭数、源端未关闭数与切换时依据回执补关的笔数。0442 候选库启动时可用原部署密钥恢复证据完整的旧映射。本项计入任务 4，运行中的 Sideband 接管和转发仍待实现。[导入](../src/bin/easyapi-users/live_cache/identities.rs) · [旧库恢复](../src/personal_keys/gateway/live/source_controller.rs)

**Live 迁移 / 通话折扣与个人额度。** 候选库预检新增普通计费模式的客户价格试算。旧通话冻结的费率方案指定动态规则时，读取该用户的钱包余额、该规则在对应分组与窗口的个人已用额，并复用网关结算的精确定点分摊。订阅通话按冻结方案的回退倍率试算。交付任务 4 仍在进行，终态扣费及释放租约待接入。[试算实现](../src/personal_keys/gateway/live/price_preview/dynamic.rs) · [固定版扣费](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/repository/usage_billing_repo.go#L166)

**OpenAI 高级调度 / 选号时取得实际并发槽。** 首次选择账号时按当前候选顺序尝试取得进程内名额。成本差异使同一 compact 能力档的候选超出 Top-K 时，订阅池、普通池和刷新后的选号合计最多尝试 64 次有并发上限的账号。已知满载账号跳过抢槽。预算耗尽后，排队依次考虑未尝试且快照有空位、已尝试且快照有空位、未尝试且满载、已尝试且满载的账号。HTTP、图片、输入计数及 Responses WebSocket 接手同一个名额，持槽复核沿用已有名额。Rust 在同一 SQLite 事务中复核最终账号。属于交付任务 4，待 Docker 回归。[Rust 选号](../src/accounts/openai_ws/advanced.rs) · [固定版抢槽和排队](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/openai_account_scheduler.go#L1491)

**Grok 调度 / 免费 OAuth 账号的滚动额度。** 新选号时，按账号汇总滚动窗口内的输入、输出、缓存写入和缓存读取 Token。默认阈值为 24 小时内 475,000 Token。首次读取、缓存过期或统计失败时先放行，后台合并同一账号的查询。已接入旧账号编号与本地编号的用量映射。属于交付任务 4，SQLite 版本沿用 0442。[调度实现](../src/accounts/grok_quota/free.rs) · [固定版额度规则](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/grok_free_quota_gate.go)

**OpenAI Live / 候选库按通话试算账号用量。** 迁移预检已接入固定版终态结算中的账号用量计算。客户价格按转发后的计费模型和媒体时长计算，账号统计规则按原通话模型、源账号和冻结分组匹配。命中有效按次价时整通算一次，其余使用客户倍率前的总价，再乘以冻结的账号倍率。该金额用于对账，实际终态扣费、建会与控制转发仍属交付任务 4。[结算预检](../src/personal_keys/gateway/live/price_preview.rs) · [固定版账号用量](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/gateway_usage_billing.go#L426)

**OpenAI 高级调度 / 选等待账号前刷新负载。** 完成数据库中的资格筛选后，在同一把进程锁下采样候选账号的在途请求、等待数和 Key 占用，再计算负载与物理空位。初选需要等待、改用普通池或降低图片能力档时，再采样一次；占用变化才重新排序。后续已将实际抢槽、成本扩展时的预算和等待顺序接入选号，见本节当期实施记录。属于交付任务 4，沿用 SQLite 0442。[高级调度](../src/accounts/openai_ws/advanced.rs) · [固定版负载刷新](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/openai_account_scheduler.go#L1527)

**OpenAI 调度 / 成本上限下的会话绑定。** 付费 HTTP 和 Responses WebSocket 首帧在取得账号槽后，按实际计费分组的利润控制设置写入绑定。当前绑定仍有效时，成本临时超限的账号可由其他账号代为处理，原绑定的账号和两个到期时间均保留。绑定过期或原账号停用时可重新建立绑定。读取时按部署模式核对分组成员关系并区分本次重试排除。属于交付任务 4，SQLite 沿用 0442。[固定版终检](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/openai_profit_control.go#L380) · [会话读写](../src/personal_keys/gateway/openai_session.rs)

**Live 迁移 / 损坏的通话编号与结算试算。** Redis 中尚未关闭的通话即使丢失编号或编号与键摘要不符，候选库也保留加密的账务资料并计入待核对项。冻结快照省略实时语音单价时，分组报价沿用每分钟 0.05；省略或置空客户倍率时按零报价。正额订阅报价按源采样时间检查订阅状态。属于交付任务 4，实际终态入账仍待接入。[恢复实现](../src/bin/easyapi-users/live_cache/identities.rs) · [费用试算](../src/personal_keys/gateway/live/price_preview.rs)

**OpenAI 传统调度 / 同优先级账号的并发选择。** 关闭高级调度时，支持旧部署项 `gateway.scheduling.load_batch_enabled` 和对应的环境变量。默认批量读取负载，先在负载低于 100% 的账号中尝试取得物理槽；关闭批量读取后，按排序逐个排除物理槽已满的账号。两种模式都在相同能力档和优先级内比较 Key 的在途占用，并保留近期会话优先。交付任务 4 进行中，沿用原数据库结构。[固定版选号](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/openai_gateway_scheduling.go#L1010) · [Rust 选号](../src/accounts/openai_ws/legacy.rs)

**Live 迁移 / 已入账通话的恢复。** 比对旧用量时，从冻结的分组类型和订阅编号推导实际扣款方式，并分别核对分组、订阅与用量行的计费类型。快照省略账号倍率时按固定版零值核对。冷热扣费指纹按原仓库规则去除两端空白后比较。证据齐全的通话可在候选库补关；归属或金额倍率冲突时保留待对账记录。属于交付任务 4。[固定版用量归属](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/openai_gateway_usage.go#L405) · [导入实现](../src/bin/easyapi-users/live_cache.rs)

**OpenAI HTTP / 满载账号排队。** 分组会话命中选中账号时，若该账号的等待人数低于会话上限，使用 `sticky_session_wait_timeout` 和 `sticky_session_max_waiting`（默认 120 秒、3 人）。达到阈值、换号或新会话使用普通配置（默认 30 秒、100 人）。四项均读取旧 YAML 与部署环境变量。传统 HTTP 选号也计入进程内已占槽，排队后重新鉴权并扣除本请求已持的槽。属于交付任务 4，无数据库迁移。成本排序扩展时的实际抢槽预算已接入，待 Docker 验收。[固定版等待分支](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/openai_account_scheduler.go#L1645) · [排队实现](../src/personal_keys/gateway/slots.rs)

**OpenAI Responses WebSocket / 首帧跨组续接。** 客户端提供完整工具上下文或独立文本时，首帧按当前合格分组选号；同组历史账号参与高级调度的亲和权重。实际恢复到原物理连接时保留历史编号及用量上下文。切组、换账号或绑定失效时使用客户端自带输入，出站首帧和本轮计费输入均移除旧响应编号。未配对的工具结果及依赖远端的引用仍要求有效的原连接。已接入原生连接、透传和 HTTP 桥接的首帧处理，属于交付任务 4，待 Docker 行为回归。[固定版首帧续接](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/handler/openai_gateway_handler.go#L2550) · [Rust 实现](../src/personal_keys/gateway/responses_ws/wire.rs)

**OpenAI 调度 / compact 和 Responses WebSocket。** 压缩请求在每个订阅或普通账号池内统一评分，分别对已支持和能力未知的账号取 Top-K。先尝试已支持档；两档账号不会因同优先级的 Key 竞争或会话偏好互换。全部明确禁用时保留 compact 专属错误。WS 首帧有历史响应编号时，将它纳入候选组的加权抽样。拨号后复核原账号的资格、渠道和成本，符合条件时保留已取得的连接；超出冻结成本上限时仍允许换号。属于交付任务 4。跨组移动可重建的首帧续链仍待补齐。[固定版压缩分档](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/openai_account_scheduler.go#L1095) · [固定版首帧参数](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/handler/openai_gateway_handler.go#L2167) · [Rust 调度](../src/accounts/openai_ws/advanced.rs)

**Live 迁移 / 未入账报价归属。** 候选库对每笔成功报价分别累计笔数和折扣前金额。读取通话冻结的分组类型和订阅编号，再按源采样时刻核对导入订阅的归属和正额扣款资格。标准组带有同一用户可查的订阅编号时仍计入钱包。资料格式异常、订阅缺失或已删除、归属冲突、订阅失效单列。仍属交付任务 4，终态结算及 Docker 演练待完成。[固定版结算](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/openai_live.go#L981) · [候选库报价](../src/personal_keys/gateway/live/price_preview.rs)

**Responses WebSocket / 分组、会话与简易模式结算。** 首帧按入口规则解析型号和平台，OpenAI 选号使用转发型号、会话和上游成本策略。拨号后在实际发帧前复核账号，连接和历史响应关联到选中的计费组。下一轮重新定价及检查 Key 周期额度。简易模式允许零余额，SQLite 0442 在 WS 回执中保存准入时的窗口开关。普通模式按实际组结算，首轮上游拒绝后可转组替换待结算回执。计入交付任务 4。[固定版逐轮检查](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/handler/openai_gateway_handler.go#L2083) · [Rust 长连接](../src/personal_keys/gateway/responses_ws/wire.rs)

**HTTP Responses / 账号选择与简易模式。** 普通和 compact 请求按入口分组解析后的模型审核，选号前再次核对模型和平台。OpenAI 使用分组会话与高级调度，显式生图请求跳过上游 token 成本权重。失败转组时同一事务更新回执的计费归属。SQLite 0441 保存简易模式回执，供重启时恢复 Key 周期窗口。属于交付任务 4，行为待 Docker 验收。[固定版入口](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/handler/openai_gateway_handler.go#L596) · [Rust 入口](../src/personal_keys/gateway/responses_ws/http.rs)

**Chat Completions / 多分组选号与简易模式结算。** 两个 Chat 入口在分组转发及复合路由后确定审核模型和平台，以实际绑定组的资格、渠道限制和费率选号。换组重试时，在同一写事务内转移待结算的回执。简易模式使用平台账号池，SQLite 0440 将每次请求的计费方式和 Key 窗口策略固定到回执，供重启恢复。属于交付任务 4，待 Docker 验证。[固定版 Chat](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/handler/openai_chat_completions.go#L165) · [固定版简易模式](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/openai_gateway_usage.go#L571) · [回执处理](../src/personal_keys/gateway/messages.rs)

**Live 迁移 / 关闭后遗留的并发名额。** 固定版在关闭成功后按账号、用户、Key 和租约编号释放名额。若源库已经关闭通话，且原分组缺失或无法导入，候选库现在也能按这四项证据释放唯一归属于该通话的剩余名额。若仅有扣费回执，仍须在候选库写入并回读关闭记录才释放。属于交付任务 4，待 Docker 验证。[迁移处理](../src/bin/easyapi-users/live_cache/identities.rs) · [固定版关闭及释放顺序](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/openai_live.go#L938)

**OpenAI 分组 / Messages 账号选择。** 付费 `/v1/messages` 已使用固定版的路由型号、会话摘要、Top-K 和上游成本权重选号。单一显式绑定与主组不同的旧 Key 按绑定组筛选，计费沿用实际选中组。入口组仍控制 Messages 权限和分发型号。属于交付任务 4，Docker 待验。[固定版选号及抢槽](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/handler/openai_gateway_handler.go#L1202) · [Rust 调度](../src/personal_keys/gateway/responses_ws/schedule.rs)

**OpenAI 账号调度 / Chat Completions 与 Messages token 计数。** 两个 Chat 别名使用转发型号选号，高级调度按 Top-K 和上游成本权重选择合格账号。计数入口也使用 Top-K，按固定上游跳过 token 成本比较。会话标识依次取请求头、正文的 `prompt_cache_key`、稳定请求内容。绑定按分组读写，计数仅在取得账号槽后续期。属于交付任务 4，实际选号与账务待 Docker 核对。[固定版 Chat 选号](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/handler/openai_chat_completions.go#L165) · [固定版计数选号](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/handler/openai_gateway_count_tokens.go#L161) · [Rust 选号](../src/personal_keys/gateway/responses_ws/schedule.rs)

**迁移恢复 / 已扣费但未关闭的 Live 通话。** 旧库回执匹配后，迁移工具携带该通话的账务资料直到候选库写入并回读关闭记录。源入口分组缺失、目标绑定不可用或控制记录在安装前过期时，资料按已有回执归档，供迁移对账。候选库仅在关闭写入成功后处理可唯一归属的并发租约。属于交付任务 4，待 Docker 验证。[补关与归档](../src/bin/easyapi-users/live_cache/identities.rs) · [固定版关闭顺序](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/openai_live.go#L938)

**个人 Key / OpenAI Responses 私有 WebSocket 音频输出。** 付费连接可在会话或单轮选择音频输出。终态按上游汇总的输入、输出和原缓存字段计费，Realtime 的单数用量明细经校验后回传。回查同一连接已返回的助手音频消息时，核对转录及返回的音频内容。本项归入交付任务 4。OpenAI Live WebRTC 的成功建会、控制连接和终态结算另计。[音频配置和用量](../src/personal_keys/gateway/responses_ws/passthrough/audio.rs) · [消息核对](../src/personal_keys/gateway/responses_ws/passthrough/output.rs) · [固定版终态用量](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/openai_ws_v2/passthrough_relay.go#L923)

**OpenAI Live / 旧通话计费恢复。** 固定版按通话归属账号读取转发规则和冻结的计费字段，影子账号在用量结算时还要解析一级 OpenAI OAuth 主账号。迁移工具已将有效影子账号接入未决通话的费用试算，主账号已删除、类型不符或本身是影子时保留待对账。原始转发对象中只有字符串目标参与型号匹配。本项属于交付任务 4。成功建会、Sideband 中继和新通话的终态扣费仍待实现。[源库投影](../src/bin/easyapi-users/live_cache.rs) · [固定版结算](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/openai_live.go#L981) · [主账号解析](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/credential_shadow.go#L13)

**Grok / 导入后查询账号用量。** 单账号用量和批量用量按固定版重新解析旧套餐字段。对于含义模糊的付费标签，先使用 24 小时内的 4.5 套餐提示，再按独立的响应头观测时间判断当前 4.5 请求或 token 限额。其他型号的观测沿用旧提示的原时间。此项归入交付任务 4。HTTP 分母与匹配数沿用上表，功能待 Docker 验证。[用量实现](../src/accounts/grok_quota/usage.rs) · [固定版套餐逻辑](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/pkg/xai/subscription_tier.go#L158)

**本次 HTTP 入口复核。** 固定版去重后 759 项，扣除 Anthropic 专属 8 项，范围内 751 项。Rust 默认配置匹配 741 项，合并可选配置匹配 748 项。Grok 管理的三个 POST 仍缺失。两个 Gemini 模型动作通配入口按单段和多段的非空模型路径核对，需在同一配置中均注册 POST 才计入匹配。空路径、尾斜杠、权限、实际调用和扣费留给 Docker 行为回归。[盘点脚本](../scripts/check-http-scope.py) · [Rust 路由](../src/personal_keys/gateway.rs)

**OpenAI Images / 非流式长请求。** 已接入固定版部署项 `gateway.image_nonstream_keepalive_interval`，默认 0 秒关闭，可配置 5 至 60 秒。生成和编辑在首次取得账号槽后开始计时，等待首个槽时保留原 HTTP 状态。超过间隔后发送空格和换行，账号重选期间继续保活，最终成功或错误正文仍为一份 JSON。原生 Codex 的图片回合请求须读取真实 HTTP 状态，服务对带非空 `X-Codex-Image-Turn-Id` 的请求关闭保活。内部异步执行器直接读取最终状态用于失败重试。属于交付任务 4，待 Docker 验证。[Rust 响应](../src/personal_keys/gateway/images/keepalive.rs) · [固定版处理顺序](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/handler/openai_images.go#L253)

**OpenAI Images / 生成与编辑。** 四个图片入口已接入高级调度。先按请求尺寸筛选，再在每档内按调度权重和 Top-K 选号。客户端显式会话按计费组复用，绑定账号满载时可换档，所有档都忙时回到首个可用候选档排队。按固定版，图片选号时上游 token 成本权重为零。已接入同步成功、可计费流输出及 OAuth 图片桥接错误的调度反馈。OAuth 图片流已发出成图后收到明确的上游 5xx 错误时，该次尝试免于结算。其余网关错误归因及并发行为仍待核对。属于交付任务 4，Docker 待测。[账号选择](../src/accounts/openai_ws/advanced.rs) · [会话绑定](../src/personal_keys/gateway/openai_session.rs) · [固定版图片入口](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/handler/openai_images.go#L155)

**OpenAI Live / 建会并发准入。** 两个建会入口在每分钟请求数写入后重新读取 Key、用户、绑定分组、额度和并发上限。在同一 SQLite 写事务内查询有效 Live 租约并取得本进程用户槽。限额在两次读取之间调低时，新上限立即生效；同一次请求只计一次 RPM。属于交付任务 4，待 Docker 验证。[建会入口](../src/personal_keys/gateway/live.rs) · [固定版处理顺序](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/handler/openai_live.go#L77)

**迁移恢复 / 已入账 Live 的账号倍率。** 固定版在写用量行时使用通话快照中的账号倍率。Rust 在为已入账通话补做关闭前，对照该倍率和原账本的四位小数值。冲突记录保留待对账，原来的扣费回执继续防重。本项属于后端交付任务 4；新通话的建会、控制及终态扣费仍待完成。[固定版入账逻辑](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/openai_gateway_usage.go#L413) · [迁移实现](../src/bin/easyapi-users/live_cache.rs)

**OpenAI 高级调度 / Embeddings 和同优先级账号。** 两个向量入口已接入 Top-K。上游成本权重默认是 0。开启后按同池账号的参考倍率和样本覆盖率评分；钱包和用量回执仍使用实际计费组及模型价格。向量和搜索的高级选号考虑账号上其他 Key 的数量、本 Key 的在途请求及空闲时间。SQLite 0438 记录本地最后选号时间，0439 接入配对旧快照的选号时间和原过期时间。待完成其余入口的高级选号、完整错误反馈和并发竞争核验。属于交付任务 4。[选号](../src/accounts/openai_ws/advanced.rs) · [配对迁移](../src/bin/easyapi-users/account_selection.rs) · [固定版成本因子](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/openai_account_scheduler.go#L2741)

**OpenAI 高级调度 / 权重与搜索会话回退。** 原网关设置页可编辑十项权重及粘性加权开关。三个搜索入口在高级模式下按候选池的优先级、负载、队列、错误率、首字延迟、窗口结束时间及额度余量评分。搜索请求按固定版规则关闭上游成本评分，且没有上一响应 ID。非加权粘性会话可按部署阈值临时转移，保留原账号绑定。已接入共用成功回执、搜索及向量转发的部分失败反馈；其余入口的完整失败归因、选号，以及按账号上竞争 Key 数、本 Key 在途请求和空闲时长调整同优先级顺序的逻辑仍待接入。属于交付任务 4，Docker 待验。[设置读写](../src/settings/scheduler_weights.rs) · [评分及回退](../src/accounts/openai_ws/advanced.rs) · [固定版评分](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/openai_account_scheduler.go#L977)

**OpenAI 高级调度 / 搜索 Top-K。** 三个 Alpha Search 入口在高级调度开启时，按候选池内的优先级、负载和排队数评分，取前 K 个按权重无放回抽取，并处理近期会话、同档会话和订阅池回退。管理员可保存 Top-K 或清空以继承部署值，缺省为 7。搜索权重及运行时样本的接入范围见上项。属于后端交付任务 4，Docker 待验。[选号实现](../src/accounts/openai_ws/advanced.rs) · [固定版选号](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/openai_account_scheduler.go#L1045)

**网关设置 / OpenAI 高级调度的订阅优先。** 管理员可保存总开关与订阅优先开关。两个开关同时开启时，已接入共用选号器的 OpenAI 入口按实际可用容量优先选有订阅的 OAuth 账号；没有可用订阅账号时再选普通账号。本项属于后端交付任务 4。搜索入口的 Top-K 进展见上项。其他入口的加权选号、运行时评分和权重覆盖仍待接入。[固定版分池逻辑](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/openai_account_scheduler.go#L1420) · [Rust 选号](../src/accounts/openai_ws.rs)

**旧数据迁移 / Live 动态倍率对账。** 恢复工具按通话创建时选中的规则及备用倍率判断计费计划。仅列出候选规则的快照继续按冻结静态价对账。对可核对的动态计划，用用量行的标准费用和实际费用复核账面倍率，结果进入迁移预检摘要。属于交付任务 4。[固定版选取规则](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/gateway_usage_billing.go#L381) · [固定版加权倍率](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/repository/usage_billing_repo.go#L307) · [对账实现](../src/bin/easyapi-users/live_cache/tariff.rs)

**旧数据迁移 / 已入账 Live 通话收尾。** 恢复关闭前，将 Redis 记录的原始模型和入口与 PostgreSQL 唯一匹配的用量行逐项核对，并检查固定版上游端点。归属、时长、去重和通话明细均吻合后，候选库才能补做关闭。冲突通话的已有回执继续参与防重。属于交付任务 4，待 Docker 验收。[固定版终态计费](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/openai_live.go#L990) · [恢复逻辑](../src/bin/easyapi-users/live_cache.rs)

**旧数据迁移 / 早期 Live 通话费用恢复。** 旧 Redis 通话缺少创建时计费快照时，从配对 PostgreSQL 的原 Key、当前分组、上游主账号和通话指定订阅读取资料，按固定版恢复计费字段并归档。候选库摘要增加 `hydrated_quotes`，表示已纳入费用试算的补全记录数。实际终态入账和 Docker 演练仍待完成。[固定版恢复逻辑](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/openai_live.go#L949) · [源库投影](../src/bin/easyapi-users/live_cache/hydrate.sql)

**旧数据迁移 / Live 计费模型。** 配对快照现在对 OpenAI 主账号按源端账号转发规则解析通话模型。未决通话的折扣前费用试算用解析后的型号选择渠道价。已观察到账务回执的记录继续单独计数。属于交付任务 4，Docker 演练待执行。[固定版计费模型](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/account_model_forwarding.go) · [试算实现](../src/personal_keys/gateway/live/price_preview.rs)

**个人 Key / Codex 网页搜索。** 三个 POST 入口 `/alpha/search`、`/v1/alpha/search`、`/backend-api/codex/alpha/search` 共用调度与回执。主组须为 OpenAI，多绑定时用入口转发后的模型确定额度平台，按成功分组的单次价格与倍率结算。账号缺少搜索端点时允许切换，普通请求错误直接返回。简易模式按准入时配置累计 Key 滑动窗口。属于交付任务 4。同一实例在十秒窗口内收到 20 次符合条件的 OpenAI OAuth 429 后，搜索遇到该类限流即停止切号。搜索会话优先使用显式会话头，缺少时使用搜索 ID。按候选分组查找绑定，账号满载时可临时换号。SQLite 0434 保存绑定和 30 分钟优先期限，高级调度的完整加权排序仍待接入。功能验收待执行。[分组选号](../src/personal_keys/gateway/responses_ws/schedule.rs) · [固定版排序](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/openai_gateway_scheduling.go#L1242) · [固定版 429 窗口](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/openai_account_runtime_block_fastpath.go#L528) · [固定版搜索入口](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/handler/openai_alpha_search.go#L22) · [Rust 调度](../src/personal_keys/gateway/responses_ws.rs) · [回执结算](../src/personal_keys/gateway/settlement.rs)

**个人 Key / Embeddings 错误与切组。** 已按固定版区分上游普通校验失败、请求级过载和账号故障。普通校验失败直接返回上游响应。账号故障允许使用其他分组的合格账号，沿用原回执，按成功账号的分组入账。请求级过载允许依账号配置追加至多一次尝试。属于交付任务 4，待 Docker 验证。[固定版失败处理](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/handler/openai_embeddings.go#L241) · [Rust 失败分类](../src/personal_keys/gateway/responses_ws/http/rejection.rs)

**个人 Key / Embeddings 分组选路与结算。** 两个 POST 入口对多绑定 Key 按转发后的型号解析平台，按有效绑定、订阅及用户费率选择支持 Embeddings 的 OpenAI 账号。只有一个显式绑定的旧 Key 也按该组计费。简易模式沿用平台账号池，记录用量，并按准入时的开关统计 Key 滑动窗口。属于交付任务 4，Docker 待验。 [固定版调度](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/openai_account_scheduler.go#L2097) · [Rust 选号与计价](../src/personal_keys/gateway/responses_ws.rs)

**Live 建会的路由与平台额度。** 两个入口均按固定版先处理外层模型，再执行 Live 分组检查、会话模型校验和计费准入。多分组 Key 的外层型号可决定预检哪个平台额度。历史 Key 的显式绑定按原顺序去重，空列表才使用主组。属于交付任务 4，成功建会及终态结算仍在开发。[上游路由](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/server/routes/gateway.go#L507) · [Rust 入口](../src/personal_keys/gateway/live.rs)

**Live 未决通话的费用试算。** 候选库安装扣费去重记录及渠道配置后，对已到媒体期限、归属可核对的通话，按创建时的倍率、源账号和计费分组试算折扣前金额。渠道按次价支持 realtime 档位，其他情况使用快照分钟价。实际结束时间可能早于媒体期限，动态折扣和最终入账仍属交付任务 4。[报价实现](../src/personal_keys/gateway/live/price_preview.rs)

**Live 切换时保留未决结算资料。** 制作候选库时从配对 Redis 读取通话的模型、创建和到期时间、计费快照、订阅及请求来源，并与 PostgreSQL 用量及冷热扣费去重表核对。原通话标识摘要匹配后，对尚未完成关闭且无已核实终态的记录独立归档。即使控制映射不能迁入或在安装期间过期，结算资料仍可保留。属于交付任务 4，实际费用计算及入账仍待接入。[采集及分类](../src/bin/easyapi-users/live_cache/pending.rs) · [固定版计费参数](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/openai_live.go#L981)

**Live 早期通话的终态恢复。** 固定上游对缺少计费快照的通话从旧 Key 读取计费分组，并沿用 Redis 通话记录里的订阅。候选库用同一恢复点的 PostgreSQL 账号、Key、分组和订阅核对用量归属，在原有终态回执条件满足时恢复关闭。原入口分组仍用于控制归属。属于交付任务 4，待 Docker 验收。[上游补全计费信息](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/openai_live.go#L949) · [Rust 对账](../src/bin/easyapi-users/live_cache.rs)

**Live 通话关闭后的并发恢复。** 固定版在 Redis 写入关闭状态、清空控制方并设置 24 小时保留期，随后释放账号、用户和 Key 的名额。制作候选库时，已恢复的关闭记录可以释放同一通话独占的残留租约。关闭时间沿用源缓存，避免延长控制归属。属于交付任务 4，待 Docker 演练。[固定版关闭与释放](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/openai_live.go#L939) · [Rust 恢复](../src/bin/easyapi-users/live_cache/identities.rs)

**账号迁移中的备用代理。** 固定版允许代理切到直连或禁用回退后保留原备用代理。新候选库采集这个关联，首次导入按端点恢复并保留原模式。再次预检按账号实际关联的代理核对，管理员另建相同端点不会造成误报。属于交付任务 4，待 Docker 验收。[上游配置更新](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/admin_proxy.go#L109) · [Rust 导入](../src/accounts/import/fallback.rs)

**个人 Key / Responses WebSocket 控制帧和断开后的结算。** 付费原生透传在拨号和准入期间保留已经到达的后续帧，首轮首次向客户端成功交付上游帧后才处理控制。客户端断开后继续读取上游最多 1.2 秒，窗口内的有效终态沿用本轮账务事务。窗口结束仍无终态时释放连接，保留发送中回执供对账。此项属于交付任务 4。[Rust 转发](../src/personal_keys/gateway/responses_ws/paid.rs) · [固定版转发时序](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/openai_ws_v2/passthrough_relay.go#L321)

**账号导入预检。** 主账号和选择恢复的 Spark 子账号分别核对当前代理及故障回切的原代理。端点匹配后，按快照中实际采集的字段核对回退策略、主备代理状态、到期时间和预警天数。首次导入有配置冲突时回滚，已绑定账号预检发现差异时保留管理员修改。此项属于交付任务 4，待 Docker 验收。[后端核对](../src/accounts/import/fallback.rs) · [命令行汇总](../scripts/import-account-backup.py)

**账号管理 / 还原单账号导出省略的备用代理。** 固定上游只为本次导出的代理写出名称，选择单个账号时，主代理可能只带 fallback_mode=proxy。来源绑定导入按配对快照核对主、备端点，用实际匹配的备用代理 ID 建立关系。备用代理可已存在于目标库，也可位于本文件后续行。新采集的快照同时核对代理状态、到期 Unix 秒及预警天数，覆盖当前路由、回切原代理和显式恢复的 Spark 子账号。冲突会回滚这一笔导入。本项属于交付任务 4，Docker 待验收。[导入处理](../src/accounts/import/fallback.rs) · [固定版导出范围](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/handler/admin/account_data.go#L558)

**Responses WebSocket / 终态用量与响应归属。** 付费原生透传按固定版读取 response.id、response_id，以及仅在终态适用的顶层 id。计费前核对本轮已见的响应标识。终态未重复声明模型时可沿用本轮无冲突的上游声明；整轮均未声明模型时用已冻结报价结算，可观测模型字段留空。已包含合法用量而省略 status 的完成事件也可结算。通用 response.done 携带取消、未完成或失败状态时按该状态处理后续续接与计费。续接使用已结算响应的 ID。Docker 尚待验收，交付进度见上表。[Rust 计费](../src/personal_keys/gateway/responses_ws/paid.rs) · [固定版用量关联](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/openai_ws_v2/passthrough_relay.go#L704)

**Live 切换 / 已入账通话的关闭与并发释放。** 固定版先记账，再关闭 Redis 通话并释放账号、用户和 Key 的租约。Rust 从配对快照制作候选库时，核对媒体期限、归属、计费路径、用量时间、时长及去重记录，补做中断的关闭步骤。只有单一通话引用的租约才能提前释放。待实现的部分包括新通话建立、双向控制和未入账通话的终态结算。交付和测试计数见上表。[来源核对](../src/bin/easyapi-users/live_cache.rs) · [固定版关闭顺序](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/openai_live.go#L901)

**账号迁移 / 导出文件与配对源库的配置对账。** 制作候选库时采集未删除账号的并发、优先级、账号计费倍率、到期时间和到期自动暂停设置。按来源绑定导入时，旧文件缺失的并发、优先级、倍率及到期自动暂停设置可从快照补齐。到期时间省略或为空均按原导出语义核对为无期限。若首次写入后的值与快照冲突，整笔账号事务回滚。对已绑定账号再运行目标预检，会报告管理员后来修改的字段。HTTP 入口及其统计沿用上表。[字段对账](../src/accounts/import/export_settings.rs) · [固定版导出](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/handler/admin/account_data.go#L187)

**Responses WebSocket / 分段音频与手动提交。** 原生私有透传支持在生成期间及轮次之间追加、清空、提交音频。上游会话明确确认手动断句后才接受追加，防止自动生成绕过逐轮计费准入。会话可设置输入格式；省略模型时沿用当前连接的模型并复核账号。清空释放暂存容量；提交把已发送片段的合并摘要和长度计入续轮回执与预留，下一轮使用显式生成请求及上游终态结算。收到提交确认后可按上游分配的条目 ID 读取、删除或接收转录通知。服务端自动断句及自动发起生成仍待接入。HTTP 匹配数见上表。[缓冲状态](../src/personal_keys/gateway/responses_ws/passthrough/audio.rs) · [固定版控制帧与生成帧](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/openai_ws_v2_passthrough_adapter.go#L1165)

**Responses WebSocket / 音频输入与转录通知。** 私有原生透传支持生成时提交内嵌音频，也可使用独立用户消息追加。WAV、MP3 嵌套格式和 Realtime 的 Base64 音频字段沿用客户端表示。上游转录增量、完成、失败通知须指向本连接已确认且未删除的独立音频段。客户端随附的转录文字进入内容审核；本地没有音频识别。终态音频 token 已含在输入、输出总量中，按原模型汇总结算并回传明细。缓冲式音频输入及 Live 建会仍待实现。[音频计量](../src/personal_keys/gateway/responses_ws/passthrough/audio.rs) · [固定版用量读取](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/openai_ws_v2/passthrough_relay.go#L923)

**Responses WebSocket / 在独立消息中引用图片文件。** 用户消息和工具结果可带 input_image.file_id。固定上游透传独立会话帧；Rust 针对上游账号可能由多个个人 Key 共用的情况，只允许本连接已经交付的 file_citation 或 file_path 注释中的 ID。增量注释、完整输出项及成功终态都可以提供引用。来源不明、混用 URL 与文件 ID、不同连接的引用均拒绝。文件由当前上游账号解析，本地审核收到原消息可见的文本和媒体字段，仅有 ID 时无法检查文件像素。计费沿用已有视觉输入用量。独立音频和连接外文件的个人归属仍待接入。[会话归属](../src/personal_keys/gateway/responses_ws/passthrough/conversation.rs) · [固定版控制帧转发](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/openai_ws_v2_passthrough_adapter.go#L1165)

**Responses WebSocket / 独立追加图片输入。** 私有透传连接上的用户消息和客户端工具结果可带 HTTP(S) 图片 URL 或内嵌图片数据，可混合文本。追加与续轮复用原有审核策略；独立附图进入视觉输入计费，分组的图片生成开关继续控制生成请求。调用关联、图片地址及 detail 在创建确认、读取时核对。下一轮生成可省略 input，按终态记录图片输入和缓存 token；图片本身只发送一次。独立音频和仅有 file_id 的图片仍待接入。路由数沿用上表。[会话归属](../src/personal_keys/gateway/responses_ws/passthrough/conversation.rs) · [生成计费](../src/personal_keys/gateway/responses_ws/paid.rs) · [固定版逐轮用量](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/openai_ws_v2_passthrough_adapter.go#L1222)

**Live / 切换时恢复各维度的并发占用。** 固定版先标记关闭，再单独释放 Redis 租约；在创建映射之前也可能已经取得名额。候选库现在从用户、Key 和账号各自的 Redis 集合恢复仍有效的成员，按该集合 TTL 和最后心跳计算截止时间。即使通话映射缺失、已关闭或部分维度已释放，个人 Key 页、用户并发准入和已绑定来源的账号调度仍各按本维度计数。SQLite 0429 保留 0428 已安装映射的原读取方式。新候选库使用独立集合快照，包括源集合为空的情况。后台每分钟分批清理到期的导入租约与已关闭满 24 小时的控制映射。建会、双向控制及终态结算仍待实现。[SQLite 迁移](../migrations/0429_live_slot_inventory.sql) · [源集合采集与恢复](../src/bin/easyapi-users/live_cache/slots.rs) · [固定版租约释放](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/repository/concurrency_cache.go#L845)

**Responses WebSocket / 独立提交工具执行结果。** 个人 Key 可在原生透传连接回传函数或自定义工具的文本结果，并在下一次生成时省略 input。服务用当前生成的计费回执关联已交付的工具调用，即使第一条完成事件只带 call_id，也可定位本轮。客户端结果须与当前连接中唯一的调用及类型匹配。已删除的具名调用、存在歧义的调用及旧连接的调用均拒绝。按已配置的策略审核结果文本，向上游保留原格式，按生成终态结算。此项扩展了固定版对独立会话帧的审核。媒体会话项仍待接入。路由与 Docker 统计见上表。[调用关联](../src/personal_keys/gateway/responses_ws/passthrough/output.rs) · [固定版控制帧](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/openai_ws_v2_passthrough_adapter.go#L1092)

**Responses WebSocket / 操作模型生成的文本及工具调用。** 原生透传在当前响应的输出项完成事件或成功终态交付后登记消息 ID。客户端可按 ID 读取、删除或在其后插入用户消息。读取时比对文本分段、拒绝文本及返回的注释，接受省略注释的纯文本回包。函数及自定义工具调用按消息 ID 操作，读取时同时核对调用 ID、名称、命名空间和原始参数。连接只保存模型输出的摘要，计费沿用生成终态用量。输出项登记超过现有会话容量时，在终态交付后以 1009 关闭。独立提交工具执行结果及媒体会话项仍待实现。[会话项](../src/personal_keys/gateway/responses_ws/passthrough/conversation.rs) · [终态及转发](../src/personal_keys/gateway/responses_ws/paid.rs)

**Live 迁移 / 混合状态通话。** 同一批 Redis 记录可能按任意顺序包含活动、已到期和已关闭通话。候选库现在按实际写入顺序读取加密暂存文件，每条记录仍按自己的状态计算保留期。入库后逐条读回用户、Key、入口分组、会话期限、来源账号和租约，再核对各状态的总数。同 Key 同请求标识被其他类型用量占用的通话单独计数。待 Docker 验收。[顺序与读回核验](../src/bin/easyapi-users/live_cache/identities.rs) · [计费身份核对](../src/bin/easyapi-users/live_cache.rs)

**Responses WebSocket / 用户会话项的定位、读取与删除。** 原生透传支持在开头或指定的已确认用户消息之后插入文本。在当前连接按消息 ID 转发读取和删除，收到对应的删除确认后更新审核输入、回执摘要和后续预留。重连时重新建立会话项归属。当前支持客户端创建的纯文本用户消息；模型输出、工具和媒体项仍待接入。HTTP 路由统计沿用上表，Docker 待验收。[会话项处理](../src/personal_keys/gateway/responses_ws/passthrough/conversation.rs)

**Responses WebSocket / 独立追加用户文本。** 付费透传连接在生成期间和轮次之间均可接收 `conversation.item.create`。消息按顺序追加，上游接收一次；后续 `response.create` 可省略 input。追加前复核个人 Key、分组、模型及当前账号，用已配置的内容审核策略检查用户文本。与固定版只抽取生成帧提示词的行为相比，此处也检查即将发往上游的独立文本。后续生成对当前会话输入做审核、预留及回执区分，按上游终态用量结算。指定前序项、工具及媒体项和其他会话项操作仍待实现。[会话处理](../src/personal_keys/gateway/responses_ws/passthrough.rs) · [固定版控制帧与计费元数据](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/openai_ws_v2_passthrough_adapter.go#L1092)

**Live / 建会并发和换组后的控制重连。** 原服务按用户、Key、账号保留 Live 租约，按建会时的分组鉴别控制请求。迁移器现按原入口分组安装控制映射；Key 随后换组时，只要用户、Key 和原分组仍存在且有效，并发占用继续按原租约截止时间计算。两个控制入口对分组不匹配返回 403。本人访问仍有效的本机或迁入映射时先升级，当前实例缺少对应上游控制连接时以 1011 关闭。成功建会仍需可用设备证明、上游连接、双向控制和终态结算。[迁移实现](../src/bin/easyapi-users/live_cache/identities.rs) · [控制归属](../src/personal_keys/gateway/live/identity.rs) · [固定版控制鉴权](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/openai_live.go#L559)

**Responses WebSocket / 生成期间更新会话模型。** 已将活动轮次和轮次之间的 `session.update` 接到同一套模型映射、个人 Key 和已连接账号复核。生成中的更新复用该轮持有的账号并发名额，仅在上游写入成功后设置后续轮次的默认模型。当前请求沿用提交时的路由和计费模型。控制请求被拒后，服务仍读取正在执行的生成结果以便结算。范围限于会话模型字段，其他会话配置、独立会话项和非 JSON 数据帧仍待补齐。[会话复核](../src/personal_keys/gateway/responses_ws/wire.rs) · [生成与结算](../src/personal_keys/gateway/responses_ws/paid.rs) · [固定版会话模型与用量元数据](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/openai_ws_v2_passthrough_adapter.go#L1057)

**Responses WebSocket / 握手拒绝与限流计费。** 原生透传遇到上游握手 401、403 或其他 4xx 时返回 1008；429 和连接超时返回 1013。握手在写入新轮次计费预留之前完成。已提交生成后，首个文本事件明确限流且无响应标识、用量或输出时释放本次预留，返回 429。其余限流通知继续等待同一连接的终态计量。与固定上游首次限流处理的差异为本次请求直接返回限流，无跨账号重发。尚待 Docker 验收。[握手](../src/personal_keys/gateway/responses_ws/wire.rs) · [计费](../src/personal_keys/gateway/responses_ws/paid.rs) · [固定上游](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/openai_ws_v2_passthrough_adapter.go#L1513)

**Responses WebSocket / 原生透传。** Rust 已接入账号或部署默认的 `passthrough` 模式。每个下游会话单独拨号，多个轮次沿用同一上游连接，关闭后释放。客户端可在轮次间通过 `session.update` 改模型。后续生成先复核个人 Key、模型路由、服务档位和余额，再转发并按终态用量结算。支持文本及携带 JSON 的二进制数据帧。尚待补齐独立会话项操作、活动轮次内的会话控制、非 JSON 二进制帧与首次限流换号。功能验收待全量后端完成后执行。[网关](../src/personal_keys/gateway/responses_ws/wire.rs) · [固定上游适配器](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/openai_ws_v2_passthrough_adapter.go#L683)

**Responses WebSocket / OpenAI OAuth 原生连接池与 Spark 子账号。** 主账号和通过父凭据校验的 Spark 子账号可按账号模式建立原生 WSv2 连接。连接申请、预热与轮次复核按 OAuth 专用容量系数计算。显式 HTTP 桥接及达到首帧阈值的自动桥接沿用已授权的固定接收地址。选中子账号时同时校验其分组和模型范围、父授权健康及凭据版本。独立的 `passthrough` 模式仍待接入。上游成功握手、多轮结算与迁移回退待 Docker 验收。[连接池](../src/personal_keys/gateway/responses_ws/pool/connections.rs) · [固定版协议选择](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/openai_ws_protocol_resolver.go#L39)

**Responses WebSocket / OpenAI OAuth 主账号 HTTP 桥接。** 付费 WS 入口读取账号类型对应的模式与开关，在显式或部署默认的 `http_bridge` 模式下选择 OAuth 主账号，使用固定 Codex Responses 地址。网关在每轮选号时处理令牌过期与刷新，按所选账号类型执行服务档位策略。原生 OAuth 连接池和借用父凭据的子账号仍待接入。路由统计沿用上表。待 Docker 验收。[Rust 选号](../src/accounts/openai_ws.rs) · [固定版传输选择](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/openai_ws_forwarder_ingress.go#L85)

**Responses WebSocket / 重发历史与无新增输入的续接。** 固定上游的 HTTP 桥接在一条连接内重建输入序列。新连接使用客户端提供的历史。Rust 现接受混合文本与消息的历史数组、单条文本消息对象，以及只提供上一响应 ID 的轮次。重放时逐项比较前缀，沿用已有输入和工具调用。原生连接保留响应 ID 的归属检查。待 Docker 验证。[重放实现](../src/personal_keys/gateway/responses_ws/paid/replay.rs) · [固定上游序列合并](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/openai_ws_forwarder_payload.go#L686)

**迁入的 Live 会话 / 控制重连。** 旧会话的控制映射只保存归属、摘要和期限。两个控制入口在本人通过握手和 Origin 检查后升级 WebSocket，并以 1011 报告无法接管。新建通话、活动媒体的双向控制和终态计费仍在任务 4 内。待 Docker 验收。[控制入口](../src/personal_keys/gateway/live/control.rs) · [固定上游处理顺序](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/handler/openai_live.go#L194)

**Grok WebSocket / 加密历史重连。** 固定版桥接在上游以 HTTP 400 或 SSE 错误码 `invalid_encrypted_content` 拒绝输入后记录已发送密文的摘要，供客户端后续请求使用。本次把 Grok 接入该流程，重放前同时清理当前输入和已存的历史。流内通知后继续读取终态计量。实现沿用已有路由，待 Docker 验证。[Rust 桥接](../src/personal_keys/gateway/responses_ws/http_bridge.rs) · [固定版拒绝处理](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/openai_ws_http_bridge.go#L284)

**个人 Key / Grok WebSocket 工具结果。** 付费 Responses WS 现接受单条或数组中的结构化工具结果及旧式工具角色消息。Grok 的 HTTP 与 WS 共用图片输入识别，WS 按实际提交给上游的重放内容处理图片计量。保留客户端工具调用 ID 和结果顺序。待 Docker 验证。[轮次准入](../src/personal_keys/gateway/responses_ws/paid.rs) · [固定版图片提升](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/openai_gateway_grok_model_input.go#L283)

**账号管理 / 重复提交旧版导入。** 迁移器按原 Go handler 核对账号失败数与错误明细，允许代理创建时另外产生备用代理告警。管理员用相同幂等键重试时，Rust 会把非空结果中的账号、代理总数与指纹对应的原请求逐类对账。矛盾回执返回 HTTP 503，并保留已执行标记。沿用已有接口，待 Docker 验收。[导入重放](../src/accounts/import/legacy.rs) · [固定版导入逻辑](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/handler/admin/account_data.go)

**Grok Responses 的会话缓存与搜索计量。** WebSocket 可从首帧的 `additional_tools` 提取客户端声明的网页与 X 搜索工具，与顶层声明合并后转发。各轮用首帧的会话依据、个人 Key 和当轮映射模型生成缓存 ID。已对齐顶层输入文本、空白内容块、工具参数数值的规范化。Responses 在限流通知后继续读取已完成搜索和终态计量，按调用 ID 去重。OAuth 账号的自动工具缓存策略仍待处理。交付 3/8，余 5（37.5%），HTTP 方法与路径 754/759，余 5（99.3%），Docker 验收 0/2，余 2（0.0%）。[缓存实现](../src/personal_keys/gateway/responses_ws/http/grok/cache.rs) · [固定版会话依据](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/openai_content_session_seed.go#L191) · [固定版搜索计数](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/grok_search_count.go#L56)

**Live 会话迁移与并发。** 候选库现在保留媒体期限内的有效控制归属。控制映射、媒体期限和多维租约分别按源端截止时间处理。用户与 Key 按有效租约去重，上游账号在原账号导入绑定后参与计数。活动控制连接、建会和最终结算仍在任务 4 内。交付 3/8，余 5（37.5%），HTTP 方法与路径 754/759，余 5（99.3%），Docker 验收 0/2，余 2（0.0%）。[迁移实现](../src/bin/easyapi-users/live_cache/identities.rs) · [固定版 Redis 并发语义](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/repository/concurrency_cache.go#L132)

**Grok OAuth 的 Responses WebSocket 文本转发。** 付费 WS 入口已接入分组中的 Grok OAuth 主账号。每轮使用账号的 Responses HTTP 地址和代理，获取或刷新授权后重新核对个人 Key、分组、模型和账号状态，再建立计费预留。上游明确拒绝 OAuth 请求时，沿用 HTTP 的同账号处理约定。已建立的桥接连接可沿用同一授权刷新后的令牌；管理员更换凭据、代理或出站地址时，原客户端须重新连接。OAuth 特定的工具缓存策略、OpenAI OAuth 的 WS 转发及 Live 建会与结算仍待核对和实施。交付 3/8，余 5（37.5%），方法与路径匹配 754/759，余 5（99.3%），Docker 验收 0/2，余 2（0.0%）。[选号与刷新](../src/personal_keys/gateway/responses_ws/wire.rs) · [固定版 Grok 桥接](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/openai_ws_forwarder_ingress.go#L85)

**Grok 上下文压缩。** Rust 已接入显式 HTTP 压缩、非流式触发项提升，以及 Grok API Key 的 WebSocket 触发项转发。显式 HTTP 压缩向账号原 Responses 地址请求摘要，关闭流式输出、缓存会话和工具选择，按普通响应计量，保留上游响应 ID。普通 HTTP 与 WS 桥接重放历史时按顺序拆出密文和可见摘要。WS 转发原触发项并按实际重放输入标记用量。Grok OAuth 的 WS 准入、Live 建会与控制仍在任务 4 内。Docker 验收待执行。[请求与回包转换](../src/personal_keys/gateway/responses_ws/http/grok/compact.rs) · [固定上游契约](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/openai_gateway_grok_compact.go)

**Grok API Key 的 Responses WebSocket 转发。** 普通 Grok 分组与解析到 Grok 的复合路由现可选用 API Key 账号，逐轮按映射模型向账号的 Responses 地址发起流式 POST。会话使用首轮输入、个人 Key 和当轮模型派生缓存标识，沿用现有分组搜索价格。已接入服务端用量与额度观察，遇到错误通知时等待终态或正常流结束，以识别随后到达的计量。Grok OAuth 账号、Grok 压缩和 Live 仍在任务 4 内。当前项目交付 3/8，余 5（37.5%），HTTP 路径匹配 754/759，余 5（99.3%），重构后 Docker 验收 0/2，余 2（0.0%）。[账号选择](../src/accounts/openai_ws.rs) · [桥接](../src/personal_keys/gateway/responses_ws/http_bridge.rs) · [固定上游的多轮场景](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/openai_ws_http_bridge_test.go#L715)

**Responses WebSocket 的传输和压缩记录。** OpenAI API Key 原生连接按本轮入站输入识别压缩触发项，HTTP 桥接按拼好历史后的出站输入识别。两个分支向原用量页报告 WebSocket 类型和压缩标记。桥接预留与重试继续使用原 WS 请求标识。重构后的 Docker 验收将核对用量筛选、历史数据和重复扣费。Grok 的 WS 桥接与 Live 建会仍在任务 4 内。[计费轮次](../src/personal_keys/gateway/responses_ws/paid.rs) · [SQLite 0425](../migrations/0425_responses_ws_http_bridge.sql) · [固定上游的桥接记录](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/openai_ws_http_bridge.go#L363)

**Responses WebSocket / HTTP 桥接的加密历史。** API Key 账号的上游以 HTTP 400 或流内 error 事件明确返回 `invalid_encrypted_content` 后，按个人 Key、入口分组和会话记住本次已发送密文的摘要。同会话再次提交时，在计算重放前缀前同步清理当前输入与已保存的输入。普通 HTTP Responses 请求也按个人 Key 隔离摘要，使用同一显式会话标识时可沿用记录。Grok 的 HTTP 调度现在识别刷新服务维护的三个重新授权字段，管理员完成刷新后可继续用该账号转发。[桥接](../src/personal_keys/gateway/responses_ws/http_bridge.rs) · [历史重放](../src/personal_keys/gateway/responses_ws/paid/replay.rs) · [账号调度](../src/accounts/openai_ws.rs)

**Grok OAuth 对账与后台刷新。** 成功轮换凭据时，在同一 SQLite 事务内清除本次刷新前的重新授权标记、原因和时间。提交前比较三项原值，保留在途新增的授权事件。已核对固定上游的手动对账默认每页 50 条、上限 500 条，后台候选页大小由部署配置独立决定。[凭据提交](../src/accounts/refresh/grok/reconcile/repair.rs) · [固定版对账实现](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/grok_oauth_reconciliation.go)

**Responses 原生 WebSocket · 共享池自动补充连接。** OpenAI API Key 的首轮请求通过账号复核和准入后，连接池按账号上限、实例剩余名额、已用连接和等待数决定补充多少次握手。部署沿用固定版的最小空闲目标、目标利用率和批次冷却时间。备用连接绑定当前个人 Key、分组、账号凭据、地址、请求头和代理，握手成功后可供后续连接获取。固定上游会将普通 Responses HTTP 请求标记为 HTTP 并按此选择上游协议。内部 WSv2 转发器可按配置发送 generate=false 预热帧。参见[固定版协议选择](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/openai_client_transport.go#L63)。[Rust 连接池](../src/personal_keys/gateway/responses_ws/pool/connections/prewarm.rs) · [固定版目标连接数](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/openai_ws_pool.go#L1916)

**Live 控制接口 · 已到媒体截止时间的迁移记录。** 候选库制作器从同一 Redis 事务读取时钟、映射和剩余有效期，检查会话摘要、起止时间，再以目标用户、个人 Key、入口分组安装控制身份。两个控制入口按原映射到期时间结束查询。这类记录保持未关闭状态，不能续租或占用并发；历史账务继续独立核对。仍在媒体期限内的通话恢复、新建会话、实时控制及结算待实施。[迁移器](../src/bin/easyapi-users/live_cache/identities.rs) · [固定版保存窗口](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/openai_live.go#L318)

**Responses WebSocket · 带业务输入的预热和正式请求。** 同时开启预热和付费文本时，带顶层 input_text 项、client_metadata 和 stream_options 的预热进入完整计费准入。原生 WebSocket 向源站发送 generate=false，严格续接比较忽略 generate=false、流式选项和轮次元数据，保留其他参数差异。只收到空生命周期事件并成功完成的原生文本预热，按零 token 和当轮计价规则结算；下一轮预留可使用已发送输入的估算。桥接预热按 HTTP 源站实际用量结算，继续请求时复用当前连接的历史。自动连接池预热待实现。[固定版对话示例](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/openai_ws_forwarder_ingress_test.go#L675) · [严格续接比较](../src/personal_keys/gateway/responses_ws/paid/replay.rs)

**Responses WebSocket · OpenAI API Key 的桥接预热。** 固定版 HTTP 桥接会移除空输入预热帧中的 `generate: false`，源站可能生成内容。Rust 在确认首帧使用桥接后按计费规则重新选号，后续轮次按实际连接的传输方式准入。出站前建立预留，按上游终态的用量结算。支持账号显式桥接及首帧达到部署阈值的桥接。带业务输入的预热见上条实施记录，OAuth、Grok 及原生连接池的自动预热仍待实现。[固定版 HTTP 请求准备](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/openai_ws_http_bridge.go#L72) · [轮次调度](../src/personal_keys/gateway/responses_ws/wire.rs)

**Responses WebSocket · 工具调用与续接。** OpenAI API Key 的显式和按首帧阈值启用的 HTTP 桥接共用工具转换。网关在计费预留前处理声明、工具选择和历史输入，用展开后的请求估算输入，保留原请求的幂等身份。回传时按轮次恢复自定义调用与命名空间，按上游终态结算。已编入本地 Docker 待验收场景。[请求与回执](../src/personal_keys/gateway/responses_ws/paid.rs) · [固定版桥接](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/openai_ws_http_bridge.go#L224)

**Responses WebSocket · HTTP 桥接首轮临时服务错误。** 上游返回已识别的临时服务错误，或 SSE 在空的创建、排队、进行中事件后明确报告临时服务失败时，网关可在同一客户端连接重新调度原首帧。每次排除已失败账号，执行当前权限、分组、账号并发及价格检查，使用原计费预留和计价时点。达到部署换号上限或候选用尽时返回关闭码 1013。带用量的错误、已输出的轮次、源站断线与其他拒绝另行处理。OAuth、Grok 和纯预热分支仍待补齐。[固定版首轮调度](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/handler/openai_gateway_handler.go#L2107) · [Rust 实现](../src/personal_keys/gateway/responses_ws/wire.rs)

**Responses WebSocket · 显式 HTTP 桥接的重连首帧。** 已接入新连接带 `previous_response_id` 的计费请求。固定上游为每个入站连接新建重放序列，首帧采用客户端重新提交的输入。Rust 继续核验用户、Key、渠道、账号与价格，原生连接续接须命中该身份的连接绑定。桥接首轮的占位事件暂存到模型输出或终态。流缺少终态时返回错误。上游错误触发的跨账号重试仍待接入。[固定版桥接循环](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/openai_ws_forwarder_ingress.go#L487) · [后端入口](../src/personal_keys/gateway/responses_ws/wire.rs)

**Live 控制接口 · 迁移关闭后的归属。** 配对 PostgreSQL 和 Redis 制作候选库时，迁移器核对已关闭会话的标识摘要、时间窗口和目标身份，恢复仍处于原 24 小时保留期的归属记录。活动会话的创建、控制及原生计费仍待实现。此项复用已有控制接口和 SQLite 表。[迁移实现](../src/bin/easyapi-users/live_cache/identities.rs) · [固定版关闭操作](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/repository/gateway_cache.go#L172)

按固定上游源码核对，当前范围内待匹配的 3 个 HTTP 方法与路径分布如下。Docker 验收时再用完整路由注册表复核。

| 模块 | 待匹配的子模块操作 | 方法与路径数 |
| --- | --- | ---: |
| Grok 账号管理 | 密码授权、SSO 令牌校验和账号转换 | 3 |

[固定版管理路由](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/server/routes/admin.go) · [固定版网关路由](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/server/routes/gateway.go) · [固定版安装路由](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/setup/handler.go)

HTTP 数字按上次注册盘点加源码增量统计。0700 新增三个页面 GET 入口，0702 新增 `GET /api/v1/model-plaza`。0704 新增 `GET /api/v1/channels/available`。0705 接入管理员监控配置的读取和更新，0707 接入管理员与用户的监控筛选项查询。0710 接入两个用户排行入口。0711–0712 接入两种角色的快照和模型查询、两种角色及免登录的矩阵查询，共七个 GET 入口。0713 接入用户与管理员的两条错误分类 GET 路由。0714–0715 接入告警规则列表、新建、更新、删除，告警事件列表、详情、状态更新及静默创建。0716 新增管理员账号可用性查询。0718、0721 新增账号并发、用户并发及实时流量三个 GET 入口。0722 接入吞吐趋势、错误趋势、错误分布和延迟直方图四条 GET 路由。0724–0725 接入总览、组合快照和 OpenAI Token 统计三个 GET 入口。0726–0727 接入入口拒绝历史与记录器健康两个管理员 GET 入口。0728–0729 接入系统日志列表、按条件清理及写入健康三个管理员入口。0730–0731 接入运行时日志设置的读取、更新与重置三个管理员入口。0734 接入三个错误处理状态 PUT 入口。0735–0736 接入旧错误、请求错误、上游错误三组列表与详情，以及请求错误的上游关联查询，共七个 GET 入口。0737–0738 接入运维请求明细和鉴权健康两个 GET 入口，0739 对齐五种管理 Key 的运维权限。0740–0741 接入运维实时 WebSocket GET 握手并对齐面板限流顺序。0742–0743 接入旧全局管理 Key 的状态查询、轮换与删除三个入口。0745 接入计数请求的根路径别名。0752–0753 新增 OpenAI 账号额度查询及额度卡片刷新，沿用原账号用量的单条与批量入口读取 Spark 窗口。0754 新增普通 OAuth 账号额度重置。0755 在已有单查和批查入口补齐普通 OAuth 用量。0760–0761 新增 Grok 指定账号续签和表单换取令牌的两个 POST 入口，0762 搜索模式复用原连接测试入口。0767–0768 新增 Grok 授权链接和授权码交换两个 POST 入口。0770 新增 Grok 账号额度重置入口，返回固定版规定的 501。0773 新增管理员 Grok 手动额度查询 GET 入口。0775 新增 Grok 授权码建号 POST 入口。0777 新增 Grok 运行配置诊断 GET 入口。0781 新增管理员 Grok OAuth 账号对账 POST 入口。0805–0806 新增两种对象存储的读取、保存和连接检查共六个入口。0810–0811 新增同步生成和编辑的四个 POST 入口（各有带 /v1 和根路径两种形式）。0814–0815 新增风控配置读写、日志查询和用户解封四个入口。0816–0818 新增风控运行状态、审核 Key 探测、删除单个哈希和清空哈希四个入口。0822–0824 新增独立提示词审计配置读取、保存及节点探测三个入口。0825–0826 接入事件列表、详情、单条删除、批量删除、筛选删除预览及确认六个入口。0827–0828 新增提示词审计运行状态 GET 入口。0847–0848 接入图片工作台异步生成、编辑、查询、取消与重试在两种前缀下的十个入口。0849–0850 接入 Grok 视频创建别名及生成、编辑、延长的两套前缀，共八个 POST 入口。0851–0852 接入 Grok 视频查询和下载，两套前缀各有 8 个 GET 入口。0861–0862 接入 POST /v1/embeddings 和 POST /embeddings。0868–0869 接入 POST /v1/alpha/search、/alpha/search 与 /backend-api/codex/alpha/search。0870–0871 接入 Grok 的网页搜索、X 搜索及各自根路径别名，共四个 POST 入口。0872 新增 Grok 自定义音色的两组前缀，每组六个方法与路径组合。0874–0875 接入 TTS 和 STT 的四个 POST 入口。0876–0877 新增两个实时语音 GET 握手入口。0878–0879 新增一个管理员支付看板 GET，既有订单入口补齐权限。0880–0881 新增一个管理员支付配置 PUT。0882–0884 新增九个管理员兑换码入口及一个用户兑换历史入口。0885–0886 新增用户兑换与管理员代兑两个 POST 入口。0887–0889 新增五个账号定时测试入口。0891 新增最近一次模型指纹与分页历史的两个 GET 入口。0892–0893 新增模型指纹的 Key 选择 GET 入口。0894–0896 新增选模 GET 和定时计划 GET、PUT 三个入口。0897–0898 新增提交和取消的两个 POST 入口。0903–0904 接入备份列表、单条详情、计划读取和下载链接四个 GET 入口。0905 接入管理员删除备份的 DELETE 入口。0906–0908 新增立即备份 POST 和计划保存 PUT 两个入口。0911–0913 新增管理员恢复备份 POST。0914 接入固定上游数据管理代理 17 个已弃用入口。0915 接入返利划转记录与用户概览两个 GET 入口。0916 接入邀请记录 GET。0917 接入返利订单 GET，0918 接入专属用户两个 GET 与三个写入口，0919 接入用户划转 POST。0920–0921 接入管理员 API Key 趋势与批量用量，0922 接入计费倍率查询及兼容路径。0923–0925 新增管理看板历史回填 POST，原统计与快照读取相同的汇总。0926–0927 接入用量清理任务列表 GET 和取消 POST。0928–0930 接入清理任务创建 POST、分批执行及报表重算。0942–0944 新增网页搜索模拟的四项管理操作。0957 新增系统版本、更新检查与可回退版本三个 GET。0958 新增管理员重启 POST。0960–0961 新增管理员升级与回退两个 POST。0962 新增微信登录发起 GET、POST 和绑定发起 GET。0964 新增微信 OAuth 回调 GET。0965–0967 新增通用发码、通用和微信建号、通用和微信密码绑定五个 POST。0968 新增微信邀请码提交 POST。0970 新增 OIDC 登录 GET、POST 及绑定 GET。0972 新增用户第三方账号解绑 DELETE 入口。0973–0975 新增 OIDC 回调 GET 和三个注册绑定 POST。0977 新增钉钉登录 GET、POST 及绑定发起 GET。0979–0981 新增钉钉回调及三个注册绑定入口。0982 复用资料路由，0983 新增主邮箱发码和绑定。0984–0986 增加 MCP 注册、授权预览和决定、令牌交换与撤销五项。0987–0988 接入管理 MCP 的 POST、GET 和 DELETE 三个入口。0989–0991 接入 Claude 重置额度查询与确认兑换两个入口。0992–0993 接入 OpenAI 邀请资格刷新与邀请发送两个入口。0995–0996 接入 Anthropic 普通授权与 Setup Token 的链接生成和授权码兑换四项。0997 接入 Antigravity 的 Gemini 模型列表和详情两个入口。0998 接入普通 Gemini 模型列表及详情两个 GET 入口。1002 在普通与 Antigravity 两个 Gemini 模型动作入口挂载 POST，每个入口计一次。1015 新增公共客户端遥测 POST 入口。1017–1018 新增 System One 和 Antigravity 专用计数两个 POST。1020 新增管理员绑定登录身份 POST。1021 新增 Grok 登录能力查询 GET。1023 新增 Antigravity 专用 Messages POST。1024–1025 新增 CRS 同步预览及确认同步两个 POST。1039 新增两个 Live 建会 POST，1041 新增 Codex 出站诊断 GET，含可选配置累计匹配 738 项。全量注册盘点将在 Docker 阶段重跑。页面行为、后台任务与计费正确性另按模块核对；这些功能的整体实现比例尚未核定。[路由盘点脚本](../scripts/check-http-scope.py)

**旧账号迁移 · 分组归属和优先级。** 制作 SQLite 候选库时，逐条核对来源账号、父子归属、分组、软删除状态、优先级及关联创建时间。按未删除主账号、未删除子账号、已删除账号分别统计源关联数，另计涉及已删除分组的关联数。首次绑定账号需读回实际写入的关系。重跑目标预检会比较当前绑定和来源快照，同组数下的替换也能定位。固定上游按账号与分组联合主键保存优先级。[上游实体](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/ent/schema/account_group.go) · [候选库归档](../src/bin/easyapi-users/account_groups.rs) · [分组对账](../src/accounts/import/groups.rs)

**Responses 网关 · 桥接轮次状态。** OpenAI API Key 的 HTTP 桥接读取握手携带的 `x-codex-turn-state`，在上游终态通过校验并完成结算后保存返回的新值。同连接继续发送最近的有效状态；重连按个人 Key、分组和线程或会话匹配，区分后台请求类型，并核对上游账号、凭据版本及目标地址。沿用部署的会话有效期。跨连接使用上一响应 ID 继续历史输入仍待接入。[轮次状态](../src/personal_keys/gateway/responses_ws/turn_state.rs) · [固定版桥接循环](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/openai_ws_forwarder_ingress.go#L605)

**Responses 网关 · 计费首帧的传输选择。** 可走原生 WebSocket 的 OpenAI API Key 账号，首轮计费请求未携带上一响应 ID 时按首帧大小选择上游传输。采用固定版默认值（开启，15 MiB），支持原 YAML 配置及环境变量。首帧达到阈值即通过现有 HTTP 桥接，后续轮次沿用连接选定的传输。完整功能行为待 Docker 验收，OAuth、Grok 与纯预热仍待接入。[首帧选择](../src/personal_keys/gateway/responses_ws/wire.rs) · [固定版判定](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/openai_ws_http_bridge.go#L54)

**Responses 网关 · OpenAI API Key 的 HTTP 桥接。** V2 路由显式选择 `http_bridge`，或账号继承该默认模式时，已接入计费请求。每轮向账号的 Responses 端点发送 HTTP POST，把 SSE 事件送回原 WebSocket。同连接续接会重建历史输入和工具调用，终态沿用现有结算。OAuth、Grok 及跨连接续接仍待实现。[账号选择](../src/accounts/openai_ws.rs) · [上游桥接](../src/personal_keys/gateway/responses_ws/http_bridge.rs)

**迁移 · Live 历史结算身份。** 迁移工具按固定上游的个人 Key 和请求哈希组合核对 Live 用量。另列同一有效身份关联多条用量的身份数及多出的行数，逐行比对用量 ID、Key、请求和会话的关联。该核对覆盖已失去 Redis 映射的记录。新会话的原生计费仍待接入。[对账实现](../src/bin/easyapi-users/billing_dedup/live.rs) · [上游用量唯一索引](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/migrations/027_usage_billing_consistency.sql#L32)

**Grok 账号管理 · 额度卡片增量刷新。** 固定版页面比较账号行内的账单与额度快照，决定是否更新卡片。Rust 列表和详情现在也投影周期起止、按产品用量、账单部分失败窗口、观测来源和重试间隔。此项沿用现有读取入口；SSO 转换建号仍待实现。[账号行投影](../src/accounts/grok_editor.rs) · [固定前端的比较逻辑](../frontend/src/utils/accountUsageRefresh.ts)

**Live · 到期会话的控制连接。** 两个控制入口按固定上游的映射保留期核对 Key、用户和分组。媒体已到期、记录仍开放的会话，在合法握手后发送 1011 关闭帧。活动会话的上游控制转发、设备证明、建会、持续续租和终态计费仍待实现。本批沿用原路由。[Rust 控制入口](../src/personal_keys/gateway/live/control.rs) · [固定上游控制入口](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/handler/openai_live.go#L194)

**Live · 心跳过期与网关请求排队。** SQLite 0423 按固定版 60 秒租约核算并发，最长受会话自身截止时间限制。HTTP 用户槽位等待期间重新读取租约，原生 Responses WS 每轮准入和选路复核也读取剩余容量。用户、Key 与运维并发展示采用同一租约截止时间。控制通道产生心跳、上游账号租约和终态计费仍待接入。[固定版计数与续租](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/repository/concurrency_cache.go#L170) · [Rust 用户槽位](../src/load.rs)

**Live · 建会前的用户并发限制。** 两个建会入口按当前授权用户读取 SQLite 中未关闭、未到期的会话，按剩余额度竞争普通请求槽位。同一用户的不同 Key 共用上限。当前读数按会话身份表计算；上游另有 60 秒心跳租约，续租与提前释放仍待实现。本批未增加 HTTP 路由。[准入逻辑](../src/personal_keys/gateway/live.rs) · [上游并发计数](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/repository/concurrency_cache.go#L100)

**Live · 用户当前并发。** 用户用量仪表盘、管理员用户列表和运维用户并发接口现汇总普通请求槽位与用户未关闭且未到期的 Live 记录。用户列表按该值排序后分页。三处复用同一后端查询。本阶段只覆盖显示，建会、按心跳续租、控制通道与终态计费仍在后端任务内。[用户并发统计](../src/load.rs) · [固定版用户列表](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/handler/admin/user_handler.go#L542)

**账号迁移 · Spark 子账号代理回退。** 账号管理的同源恢复已补齐 Spark 子账号的代理策略核对。新候选库采集当前代理和到期回退前原代理的策略，首次绑定时核对回退方式及备用端点。合并到既有账号迁移恢复场景。项目交付 3/8，余 5（37.5%），HTTP 方法与路径匹配 754/759，余 5（99.3%），Docker 验收 0/2，余 2（0.0%）。[采集实现](../src/bin/easyapi-users/linked_shadows.rs) · [恢复实现](../src/accounts/import/linked_shadow.rs)

**1195 · 个人 Key / Responses WebSocket 历史响应续接和工具结果续接。** 可复用的原生 API Key 连接现可按每次已结算的响应 ID 找回。重连首帧继续执行 Key、分组、账号、模型与连接身份检查。连接有多条匹配同名响应时按当前调用者隔离，仍有歧义则拒绝。同一客户端后续轮次省略响应 ID、提交含调用 ID 的工具结果且未附实际工具调用时，使用上一已结算响应处理上下文和计费。历史输入的完整重放、预热和其他传输分支待实现。项目交付 3/8，余 5（37.5%）；HTTP 方法与路径 754/759，余 5（99.3%）；Docker 验收 0/2，余 2（0.0%）。[上游绑定实现](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/openai_ws_state_store.go#L202) · [上游工具结果续接](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/openai_ws_forwarder_payload.go#L397)

**1194 · 个人 Key / Responses WS 跨客户端续接最近一次计费响应。** 在原生 API Key 池模式下，已提交用量的完成响应可供同 Key、同分组的重连客户端通过 `previous_response_id` 续接。首帧仍须指定模型，按新请求执行权限、渠道、当前账号和计费检查；该轮复用原物理连接。并发借出、原连接结束、凭据或代理变化、响应绑定过期时不能切到另一条连接续接。项目交付 3/8，余 5（37.5%），HTTP 注册 754/759，余 5（99.3%），Docker 验收 0/2，余 2（0.0%）。较早响应的续接、历史输入重放、自动预热和其他 WS 传输分支仍待补齐。[固定版连接绑定](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/openai_ws_forwarder_ingress.go#L1761) · [Rust 首轮准入](../src/personal_keys/gateway/responses_ws/wire.rs)

**1193 · 原生 Responses WebSocket 的空闲连接复用与排队。** 同一用户 Key 的新连接可接手同账号、凭据和代理绑定下已干净结束的物理连接。等待、握手及复用完成后，先按当前用户权限、分组、账号和价格规则复核，再发送首个模型帧。账号连接数用尽时等待释放，实例没有新连接名额、等待队列已满或获取超时时返回繁忙关闭。V2 路由下账号显式选择 dedicated 时新建上游连接。项目交付 3/8，余 5（37.5%），HTTP 注册 754/759，余 5（99.3%），Docker 验收 0/2，余 2（0.0%）。自动预热、跨连接 previous_response_id 续接及其他 WS 传输分支仍待实现。[固定版池获取逻辑](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/openai_ws_pool.go#L1489) · [Rust 连接池](../src/personal_keys/gateway/responses_ws/pool/connections.rs)

**1192 · 账号管理当前并发与 WebSocket 连接池容量。** 原生 API Key WS 在每个轮次取得与 HTTP 共用的账号请求槽，首轮在握手前取得，后续轮次重新检查。计费轮次在读完终态、处理用量后释放。拨号后因利润条件换号时释放原账号和连接池槽位。实例池容量、每账号硬上限、按并发动态计算开关及 API Key 系数可读取固定版部署配置。空闲入站连接受每 Key 的入站配置约束。[固定版轮次并发](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/handler/openai_gateway_handler.go#L2410) · [连接数计算](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/openai_ws_pool.go#L2287) · [Rust 准入](../src/personal_keys/gateway/responses_ws/wire.rs)

**1191 · Responses WebSocket 长响应与断线。** 原生 API Key 连接池的预热和计费轮次按事件等待上游，下游已收到部分响应后若上游读超时或断线，发送带响应 ID 的失败终态并以 1011 关闭。支持原配置的读写超时、二进制 JSON 上游事件和省略事件类型的入站请求。项目交付 3/8，余 5（37.5%）。HTTP 注册 754/759，余 5（99.3%）。Docker 验收 0/2，余 2（0.0%）。WS HTTP 桥接、透传、OAuth 及跨客户端的连接复用仍待实现。[固定版读事件及失败处理](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/openai_ws_forwarder_ingress.go#L884) · [计费轮次](../src/personal_keys/gateway/responses_ws/paid.rs)

**1190 · Responses WebSocket 的账号出站连接与读超时。** 连接池模式下，API Key 账号按自身地址、代理和现有部署地址策略握手；要求公网解析时，代理只连接已检查的 IP，Host 和 TLS 仍使用原域名。API Key 选路读取部署的 WS 开关、强制 HTTP、账号类型与协议开关。旧路由取按类型和兼容布尔字段；V2 模式路由优先取账号模式，缺失时回退布尔字段与部署默认值。首帧、轮间和拨号超时读取原 YAML 或对应环境变量。首帧默认 30 秒，轮间默认 300 秒（零表示关闭），拨号默认 10 秒。项目交付 3/8，余 5（37.5%）。HTTP 注册 754/759，余 5（99.3%）。Docker 验收 0/2，余 2（0.0%）。OAuth 出站、WS 透传与 HTTP 桥接等后端行为仍待实现。[固定版握手目标](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/openai_ws_forwarder_payload.go#L29) · [Rust 握手](../src/personal_keys/gateway/responses_ws/wire.rs)

**1189 · 个人 Key 并发与 Responses WebSocket 准入。** 已取得用户槽位的请求同步登记 Key，队列等待者不计数。WebSocket 入口按 Key 限制连接数，默认 64，配置为零时关闭该项限制；每轮单独竞争用户槽位。个人列表按请求计数和 Live 身份表汇总排序。项目交付 3/8，余 5（37.5%）。HTTP 注册 754/759，余 5（99.3%）。Docker 验收 0/2，余 2（0.0%）。Live 真实建会、租约续期、控制与结算仍待实现。[固定版列表排序](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/api_key_service.go#L655) · [请求槽位](../src/personal_keys/gateway/slots.rs) · [入口配置](../src/gemini_config.rs)

**1188 · 迁移逐条对账及用量 IP。** 个人 Key 写入候选库后，在同一事务按所属用户、主组与有序组、策略、定点用量、窗口和时间戳回读，并用候选库密钥核对凭据。生成候选库时核对已验证行数与源行数。网关四处原生用量写入使用请求解析出的客户端地址，列表仅查询本页的 Key。项目交付 3/8，余 5（37.5%）。HTTP 注册 754/759，余 5（99.3%）。Docker 验收 0/2，余 2（0.0%）。[对账](../src/bin/easyapi-users/rehearsal.rs) · [固定版最近使用 IP 查询](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/repository/api_key_repo.go#L615)

**1187 · 账号批量转发配置与 OAuth 工具命名空间。** 批量变更上游地址复用凭据事务、影子账号检查及调度通知，按提交字段使计费探测快照失效。原 OpenAI 模式字段按选中项合并。普通 OAuth HTTP Responses 默认保留命名空间，显式开启或使用 Compact 时摊平函数声明，并按单次选号保存的映射还原回执。项目交付 3/8，余 5（37.5%）；HTTP 路由匹配 754/759，余 5（99.3%）；Docker 验收 0/2，余 2（0.0%）。专用 WebSocket 转发与 Live 仍待完成。[批量写入](../src/accounts/bulk_credentials.rs) · [固定版批量服务](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/admin_account.go#L957) · [固定版命名空间契约](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/openai_responses_namespace.go)

**1186 · 账号编辑器的连接错误策略。** 补齐普通账号临时停调规则的读写、上游账号换钥、批量预热与错误码编辑。详情和单账号保存共用字段形状检查，批量沿用原有事务和 Spark 影子账号限制。仅提交登录信息时保留其他配置。已有路由和数据库结构继续使用。项目交付共 8 项，完成 3、余 5（37.5%）；HTTP 路由共 759 条，匹配 754、余 5（99.3%）；Docker 验收共 2 项，完成 0、余 2（0.0%）。[字段约束](../src/accounts/dto.rs) · [批量写入](../src/accounts/bulk_credentials.rs)

**1185 · OpenAI 套餐回写与账号筛选。** 付费网关、普通及 Compact 连接测试、模型指纹在收到有效的 429 套餐反馈时，按实际账号类型计算凭据校验值，并在同一事务更新套餐筛选字段。OAuth 主账号套餐变更同步至关联 Spark 账号，产生对应调度通知。对旧版本已有同名套餐的记录，再次收到有效反馈时也可校准筛选字段和校验值。刷新、编辑及重新授权共用套餐继承逻辑。项目交付 3/8，余 5（37.5%）。HTTP 注册 754/759，余 5（99.3%）。Docker 验收 0/2，余 2（0.0%）。[上游套餐触发器](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/migrations/256_account_model_routing_rules.sql#L108) · [交易回写](../src/accounts/openai_health/quota.rs) · [套餐筛选字段](../src/accounts/tiers.rs)

**1184 · Antigravity 连续 INTERNAL 500 的调度与恢复。** 手动探测、定时探测及 Gemini 原生生成路径按账号累计整轮失败。三次发送均返回指定 INTERNAL 错误才记一轮。普通模型首轮暂停 30 分钟、第二轮暂停 2 小时，第三轮按部署配置禁用或沿用第二档。图片模型仅冷却当前模型，默认 2 分钟。成功探测或实际网关成功响应清除轮数。SQLite 保存首轮起 24 小时的固定窗口，配套旧 Redis 快照可随账号绑定恢复。项目交付 3/8，余 5（37.5%）。HTTP 注册 754/759，余 5（99.3%）。Docker 验收 0/2，余 2（0.0%）。其余协议适配及专用传输仍待核对。[调度处理](../src/accounts/dispatch/gemini/internal500.rs) · [固定上游](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/antigravity_internal500_penalty.go)

**1183 · Antigravity 连接探测的模型限流和积分。** 手动及定时探测识别 429、503 中的模型限流与容量不足。短于 7 秒的配额等待在原账号再试一次，较长等待写回模型限制。容量不足按秒重试，耗尽后同模型共享 10 秒冷却。普通请求优先使用免费额度，账号已启用额外积分且积分可用时才能发送积分请求。项目交付 3/8，余 5（37.5%）。HTTP 注册 754/759，余 5（99.3%）。Docker 验收 0/2，余 2（0.0%）。连续 INTERNAL 500 惩罚、专用传输及 Live 会话等行为仍待补齐。[Rust 实现](../src/accounts/connection_test/antigravity/retry.rs) · [固定版重试](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/antigravity_gateway_retry.go) · [固定版积分](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/antigravity_credits_overages.go)

**1182 · Antigravity OAuth 连接测试的开始事件与普通重试。** 手动和定时探测先返回请求模型的 SSE 开始事件，再准备凭据、补项目和发送请求。网络发送失败或收到 500、502、504、529 时，沿用同一账号、请求标识和请求体，最多尝试三次。上述 HTTP 错误命中已配置的临时不可调度规则时，写入账号或模型状态并终止重试。返回文本前复核权限及账号快照。项目交付 3/8，余 5（37.5%）。HTTP 注册 754/759，余 5（99.3%）。Docker 验收 0/2，余 2（0.0%）。429/503 的结构化限流、额外积分和连续 INTERNAL 500 的惩罚，以及专用请求字段仍需对齐。[固定版重试](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/antigravity_gateway_retry.go#L467) · [Rust 探测](../src/accounts/connection_test/antigravity.rs)

**1181 · Antigravity OAuth 探测前的项目回填与临时暂停。** 手动和定时连接探测先保存已轮换的令牌，再经账号代理查询缺失的主项目。按账号记录五分钟查询间隔。回填前核对权限、账号、代理和刷新租约。查不到项目时仍可使用旧备用字段。令牌刷新失败后临时停止调度十分钟，保留已有的更长暂停期。项目交付 3/8，余 5（37.5%）。HTTP 注册 754/759，余 5（99.3%）。Docker 验收 0/2，余 2（0.0%）。该探测仍需补齐专用请求字段、SSE 首事件时机、重试和额外积分处理。[固定版令牌流程](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/antigravity_token_provider.go#L97) · [项目回填](../src/accounts/connection_test/antigravity_token.rs)

**1180 · 账号管理的 Antigravity OAuth 连接探测。** 手动和定时入口共用项目、代理和账号凭据，按配置映射模型，保留页面请求的模型名。探测合并流式文本后检查凭据回显，沿用定时结果记录和恢复流程。当前覆盖已有项目、普通传输的文本探测。项目自动回填、专用请求字段、限流重试和额外积分分支仍需对齐。项目交付 3/8，余 5（37.5%）。HTTP 注册 754/759，余 5（99.3%）。Docker 验收 0/2，余 2（0.0%）。[后端入口](../src/accounts/connection_test.rs) · [固定版探测流程](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/antigravity_gateway_service.go#L355)

**1179 · Antigravity 账号额度单查与批查。** 两个管理入口已接入账号代理、项目与 OAuth 凭据查询，出网后按当前权限、账号类型、凭据和代理重新核对返回范围。普通读取复用短期缓存，手动刷新跳过旧结果。无访问令牌时按固定版返回空额度卡。HTTP 注册 754/759，余 5（99.3%）。项目交付 3/8，余 5（37.5%）。Docker 验收 0/2，余 2（0.0%）。后续补 Antigravity OAuth 连接测试，继续核对专用传输、授权与 Live 流程。[固定版额度获取](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/antigravity_quota_fetcher.go#L49) · [管理入口](../src/usage_history/admin/account_usage.rs) · [连接测试分支](../src/accounts/connection_test.rs)

**1178 · 账号用量刷新。** 已接入普通 Anthropic OAuth 单账号的主动查询，对相同账号和凭据代理配置合并并发请求，成功样本缓存 3 分钟，错误缓存 1 分钟。出网后复核读权限与账号绑定，凭据或代理变化会丢弃旧结果。固定版批量接口对 Anthropic OAuth 和 Setup Token 读取被动快照。项目交付 3/8，余 5（37.5%）。HTTP 方法与路径 754/759，余 5（99.3%）。Docker 验收 0/2，余 2（0.0%）。专用传输的 Anthropic 主动查询和 Antigravity 的单查、批查仍在交付任务 4 内。[固定版批量行为](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/account_usage_service.go#L571) · [主动查询](../src/accounts/claude_usage/mod.rs)

**1177 · 接入 Key 自助查询的历史统计。** Rust 在同一鉴权快照读取额度、累计和今日用量、每日趋势、按请求模型的用量及费用。统计分项读取，归档优先使用账号成本明细，缺失时读取旧个人账本中的账号计费积分；两者均缺失时仍可查额度、日表和汇总。简易模式按原契约处理模型目录准入和订阅展示。项目交付 3/8，余 5（37.5%）；HTTP 方法与路径 754/759，余 5（99.3%）；Docker 验收 0/2，余 2（0.0%）。[固定版用量接口](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/handler/gateway_handler.go#L1275) · [后端实现](../src/personal_keys/gateway/usage.rs)

账号管理的用量刷新也有已注册接口内的缺口。1177 盘点时列入普通 Anthropic OAuth 和 Antigravity 的用量刷新。1178 已核实 Anthropic 批量读取被动快照，普通 OAuth 单账号主动查询已接入。合成账号的本地快照、被动采样和本地消费统计分别验收。这两项归入交付任务 4，HTTP 注册分母保持 759。[固定版主动查询](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/account_usage_service.go#L359) · [当前单查与批查](../src/usage_history/admin/account_usage.rs)

**1176 · Live 入口与个人 Key 最近使用时间。** 固定版中间件在鉴权通过后更新最近使用时间，再进入 Live 分组检查。Rust 建会和控制入口现按这个顺序处理被分组规则拒绝的请求，并复用既有写入防抖。项目交付 3/8，余 5（37.5%）。HTTP 注册 754/759，余 5（99.3%）。Docker 验收 0/2，余 2（0.0%）。[固定版鉴权](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/server/middleware/api_key_auth.go) · [建会](../src/personal_keys/gateway/live.rs) · [控制](../src/personal_keys/gateway/live/control.rs)

**1175 · Live 迁移对账中的同号请求。** 固定版用量表按请求 ID 和用户 API Key 联合去重。Rust 对账现按这两个字段关联 Redis 会话与 PostgreSQL 用量，同号其他 Key 的用量单独计数。项目交付 3/8，余 5（37.5%）。HTTP 注册 754/759，余 5（99.3%）。Docker 验收 0/2，余 2（0.0%）。[固定版唯一索引](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/migrations/027_usage_billing_consistency.sql) · [迁移对账](../src/bin/easyapi-users/live_cache.rs)

**1174 · 账号名称在导入和编辑时的长度限制。** 固定版创建和单项改名经过 Ent，名称上限为 100 个 UTF-8 字节。原批量编辑直接写 PostgreSQL 的 varchar(100)，可产生超过 100 字节的历史名称。Rust 分别按对应写入路径校验，允许同源迁移保留此类名称。项目交付 3/8，余 5（37.5%）；HTTP 注册 754/759，余 5（99.3%）；Docker 验收 0/2，余 2（0.0%）。[Rust 名称校验](../src/accounts/dto.rs) · [固定版仓储](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/repository/account_repo.go)

**1173 · 旧 Live 结算记录的迁移对账。** 迁移工具按用量行检查原用户 Key 与请求 ID 在当前及归档扣费幂等表中的对应关系。候选 SQLite 从历史用量重建请求标签，再按 Key 逐行比对。仅有历史用量时也能完成这项核对；如另有 Redis 副本，报告会区分仍在通话但已有扣费键的情况。项目交付 3/8，余 5（37.5%）。HTTP 注册 754/759，余 5（99.3%）。Docker 验收 0/2，余 2（0.0%）。[源库与候选库对账](../src/bin/easyapi-users/billing_dedup/live.rs) · [固定版结算顺序](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/openai_live.go#L901-L952)

**1172 · Anthropic Vertex 独立 token 计数。** 两个原计数入口现在可选分组内符合调度条件的 Anthropic 服务账号。固定 Go 的通用计数构造器默认调用 Anthropic，Rust 对 Google 服务账号采用 Anthropic Vertex SDK 的供应商适配，在账号配置的项目和模型地区调用 `count-tokens:rawPredict`。完成 SQLite 准入事务后才换取 Google Bearer。计数沿用原权限和额度门槛，无付费推理回执。项目交付 3/8，余 5（37.5%）。HTTP 注册 754/759，余 5（99.3%）。Docker 验收 0/2，余 2（0.0%）。[固定版计数](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/gateway_count_tokens.go#L428-L451) · [SDK 计数适配](https://github.com/anthropics/anthropic-sdk-python/blob/v0.75.0/src/anthropic/lib/vertex/_client.py#L381-L408) · [Rust 转发](../src/personal_keys/gateway/count.rs)

**1171 · Bedrock 应用推理配置的付费 Messages。** 当账号映射到应用推理配置 ARN 或 ID 时，网关使用所选账号及代理查询 AWS GetInferenceProfile。只有响应标识一致、配置处于 ACTIVE 且所有区域均指向同一已收录 Claude 型号时才采用该型号的 token 上限。查询结束后重新鉴权和选号，能力缓存按账号、凭据、代理端点和配置标识区分。原资源标识用于 InvokeModel、账号价格规则匹配和用量记录。项目交付 3/8，余 5（37.5%）。HTTP 入口 754/759，余 5（99.3%）。Docker 验收 0/2，余 2（0.0%）。[固定版 Bedrock 转发](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/gateway_bedrock.go) · [AWS 查询契约](https://docs.aws.amazon.com/bedrock/latest/APIReference/API_GetInferenceProfile.html) · [解析](../src/personal_keys/gateway/count/bedrock_profile.rs) · [准入与报价](../src/personal_keys/gateway/messages.rs)

**1170 · OpenAI API Key 自动探测与运营日志。** 创建或编辑账号触发 Responses 探测时，Rust 读取同一快照中的凭据和代理。写回前核对凭据、代理端点、自动模式和原探测值，只合并能力标记。成功提交后，系统日志记录账号、上游 HTTP 状态及判定；判定为不支持时使用警告级别。项目交付 3/8，余 5（37.5%）；HTTP 注册 754/759，余 5（99.3%）；Docker 验收 0/2，余 2（0.0%）。[探测实现](../src/accounts/responses_probe.rs) · [固定版探测契约](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/openai_apikey_responses_probe.go#L223-L254)

**1169 · Bedrock 模型 ARN 计量与 Live 迁移对账。** 对包含 Claude 型号的基础模型 ARN 和 AWS 系统推理配置 ARN，Messages 用资源中可核对的型号确定输入、输出和缓存上限。请求仍发往账号指定地区，回执保存原 ARN。由任意资源 ID 指代模型的应用推理配置尚待解析。旧 Live 用量的逐行对账新增请求型号、上游型号与微秒级记录时间。固定版 Live 建会在选号之前要求设备证明，完整建会、双向控制和时长结算仍待接入。项目交付 3/8，余 5（37.5%）。HTTP 路径 754/759，余 5（99.3%）。Docker 验收 0/2，余 2（0.0%）。余项为完整后端、功能回归、迁移恢复与两份最终报告。[固定版建会顺序](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/openai_live.go#L176) · [ARN 识别](../src/accounts/model_names.rs) · [旧库对账](../src/bin/easyapi-users/archive/live.rs)

**1168 · 个人 Key 经 Bedrock 发送付费 Messages。** 同步调用使用 InvokeModel，流式调用使用 InvokeModelWithResponseStream。调度复用账号模型映射、地区、代理和分组限制。每次发送按实际请求体签名或使用账号的 API Key。两条路径共用 Claude 计量，回执分别保存计量名和 AWS 实际模型。模型级 429 冷却与内容过滤已有处理。当前覆盖可与 Claude 计量目录对应的型号，任意 ARN 的计量仍待核对。项目交付 3/8，余 5（37.5%）。HTTP 匹配 754/759，余 5（99.3%）。Docker 验收 0/2，余 2（0.0%）。余项为完整后端、功能回归、迁移恢复及两份最终报告。[固定版转发](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/gateway_bedrock.go) · [授权](../src/accounts/dispatch/bedrock.rs) · [付费转发](../src/personal_keys/gateway/messages.rs)

**1167 · Bedrock 的独立 token 计数。** 个人 Key 请求计数时，Bedrock 账号按所属分组、优先级、额度和冷却参与原选号流程；只允许 OAuth 的分组排除该类型。固定版在选中 Bedrock 后本地返回 404，错误类型为 `not_found_error`。Rust 按同一顺序返回，期间无需向 AWS 请求或写入付费消息回执。Bedrock 付费 Messages 转发仍待完成。项目交付 3/8，余 5（37.5%）；HTTP 匹配 754/759，余 5（99.3%）；Docker 验收 0/2，余 2（0.0%）。余项为完整后端、功能回归、迁移恢复与两份最终报告。[固定版处理](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/gateway_count_tokens.go) · [选号](../src/accounts/dispatch.rs) · [网关响应](../src/personal_keys/gateway/count/native.rs)

**1166 · Vertex 日期版本的转发、计量和记录。** 原账号映射可指定 `claude-sonnet-4-5@20250929` 等固定目录已有的修订版。预测地址、地区选择和渠道价格规则仍读取实际模型名。计量按对应原生版本执行输入、输出与缓存上限，价格目录先查实际拼写，再查对应日期的精确条目。同步和 SSE 使用同一计量逻辑，独立 `count_tokens` 仍待处理。项目交付 3/8，余 5（37.5%）；HTTP 匹配 754/759，余 5（99.3%）；Docker 验收 0/2，余 2（0.0%）。剩余交付包括后端、功能回归、迁移恢复及两份最终报告。[计量](../src/personal_keys/gateway/messages/models.rs) · [价格匹配](../src/model_channels/catalog.rs)

**1165 · 个人 Key 的 Anthropic Vertex 付费消息。** 在原 Messages 入口选择 Anthropic 服务账号，使用账号项目、模型地区和代理向 Google 换取 Bearer，分别调用同步与流式预测。凭据交换在准入事务结束后执行，失败时释放此次预留。下游沿用原消息用量结算。当前计费仅接纳原生 Messages 已识别的模型拼写；Vertex 的 `@日期` 模型、独立 token 计数仍待补齐。项目交付 3/8，余 5（37.5%）；HTTP 方法与路径匹配 754/759，余 5（99.3%）；Docker 验收 0/2，余 2（0.0%）。剩余交付为完整后端、功能回归、迁移恢复及两份最终报告。[调度](../src/accounts/dispatch.rs) · [Vertex 授权](../src/accounts/dispatch/vertex_messages.rs) · [消息转发](../src/personal_keys/gateway/messages.rs)

**1164 · 旧账号的会话占用、分组绑定与分钟计数。** 制作候选库时可读取配套 Redis 快照并与只读 PostgreSQL 账号范围核对。源账号第一次绑定到目标账号时，在同一事务内恢复当前分钟的计数、未到期会话桶及可用的分组绑定。已在目标生效的分组绑定优先。账号预检与正式导入分别返回容量统计，重复导入复用首次回执。项目交付 3/8，余 5（37.5%），HTTP 方法与路径匹配 754/759，余 5（99.3%），Docker 验收 0/2，余 2（0.0%）。[快照采集](../src/bin/easyapi-users/anthropic_capacity.rs) · [账号绑定](../src/accounts/import/capacity.rs) · [固定版会话存储](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/repository/session_limit_cache.go)

**1163 · 原生 Anthropic 账号消息队列。** 付费 Messages 按原始末条用户消息决定是否排队，每次选中账号后读取该账号的模式，沿用旧布尔开关及部署级默认值。串行模式按账号持有有期限的锁，收到上游成功响应头、请求结束或客户端断连时释放。排队期间取消或同一会话后续消息失败时保留上一次已服务的会话占用；节流模式允许并发。等待超时后仍连接的请求继续转发。延迟按当前分钟负载确定，不附加随机扰动。单独计数、工具结果及其他账号类型沿用各自路径。项目交付 3/8，余 5（37.5%），HTTP 方法与路径匹配 754/759，余 5（99.3%），Docker 验收 0/2，余 2（0.0%）。[队列准入](../src/personal_keys/gateway/count/queue.rs) · [固定版请求处理](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/handler/gateway_handler.go#L509)

**1162 · Anthropic 账号会话数与窗口费用。** 原账号的最大会话数、空闲分钟数、窗口费用上限与粘性预留已接入 Rust 调度。付费消息在准入写事务中占位，阻塞新会话时继续选其他可用账号。费用以当前有效窗口内的标准费用累计，使用十进制定点比较新会话和粘性会话的边界。窗口观察不可用时按固定版跳过该项软限制，用户、Key、余额和订阅的准入仍照常执行。队列模式仍待接入。项目交付 3/8，余 5（37.5%），HTTP 方法与路径匹配 754/759，余 5（99.3%），Docker 验收 0/2，余 2（0.0%）。[会话占位](../src/accounts/dispatch/sessions.rs) · [窗口费用](../src/usage_history/admin/account_usage.rs) · [固定版准入](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/gateway_scheduling.go#L1199)

**1161 · Anthropic 账号 RPM 与会话绑定。** 消息和 token 计数在选择账号时按当前分钟应用基础 RPM、粘性缓冲及粘性豁免策略。成功消息的回执首次进入已计量状态时记录一次，部分中断流保留原结算规则。分组容量和账号列表、详情读取同一计数。后续继续接入会话数量限制和窗口费用准入。交付 3/8，余 5（37.5%），HTTP 方法与路径 754/759，余 5（99.3%），Docker 验收 0/2，余 2（0.0%）。[调度](../src/accounts/dispatch.rs) · [固定版成功计数](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/handler/gateway_handler.go#L732)

**1160 · Anthropic 自定义中继。** 账号编辑与原生消息、计数入口读取同一组账号配置。OAuth 与 Setup Token 按管理员设置连接中继，账号指定的代理交给中继使用。空地址或未通过出站策略的地址无法参与调度。路由匹配数没有新增。项目交付共 8 项，完成 3、余 5（37.5%）。HTTP 方法与路径共 759 项，匹配 754、余 5（99.3%）。Docker 验收共 2 项，完成 0、余 2（0.0%）。[调度](../src/accounts/dispatch.rs) · [固定版中继契约](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/gateway_upstream_request.go#L930)

**1159 · Anthropic 普通授权账号进入原生网关。** 两个账号类型可经原 Messages 与 count_tokens 入口调度，使用 EasyApi 标识、固定提供方地址和 Bearer。仅 OAuth 分组过滤 API Key，原界面保存的账号、组织和邮箱元数据及模型指纹记录可随账号保留。缺少或临近到期的 OAuth 访问令牌支持一次续签并重做准入。续签失败时仅沿用当前库中仍保有的访问令牌，由提供方验证并按 401 处理。账号缓存分类、全局请求缓存开关、同步及 SSE 用量、计费和回执标记已接通。带专用保护或自定义中继的账号仍需单独补齐。项目交付 3/8，余 5（37.5%），HTTP 方法与路径匹配 754/759，余 5（99.3%），Docker 验收 0/2，余 2（0.0%）。[选择器](../src/accounts/dispatch.rs) · [计费与回执](../src/personal_keys/gateway/messages.rs) · [固定版网关](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/gateway_forward.go)

**1158 · 绑定旧账号时恢复当前模型指纹任务。** 固定上游从账号当前标记领取排队任务。候选库现在单独采集该标记，首次导入时可补回 ZIP 省略的字段；若 ZIP 自带的任务与源快照冲突，预检和正式导入均返回 409。已绑定账号重跑沿用原绑定结果。项目交付 3/8，余 5（37.5%），HTTP 方法与路径匹配 754/759，余 5（99.3%），Docker 验收 0/2，余 2（0.0%）。[固定版队列](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/repository/account_model_fingerprint_queue.go) · [绑定逻辑](../src/accounts/source_snapshot.rs)

**1157 · 原生 Anthropic 模型指纹采样。** 后台可领取普通 OAuth、Setup Token 两种账号的队列任务，用保存的 Bearer 请求固定 Messages 端点。采样按轮读取文本、首次文本时间、输入、输出、缓存读取与写入，并使用同一笔测试回执结算。原生模型按各提供方解析价格；Vertex 与 Codex 的指纹采样跳过普通账号映射，Codex 保留显式模型转发。对照固定版本的 applyAccountTestPrompt，修正了普通连接测试在有自定义提示词时仍发送 hi 的情况。项目交付 3/8，余 5（37.5%）；HTTP 方法与路径匹配 754/759，余 5（99.3%）；Docker 验收 0/2，余 2（0.0%）。专用账号保护、真实上游兼容、并发扣费与中断恢复待分别实现或验收。[采样传输](../src/accounts/fingerprint/jobs/wire.rs) · [计费回执](../src/personal_keys/gateway/fingerprint.rs) · [固定版采样](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/account_model_fingerprint.go#L257) · [普通提示词契约](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/account_test_prompt.go#L15)

**1156 · Anthropic OAuth 与 Setup Token 账号连接探测。** 原账号管理 POST 与定时任务已接入固定 Messages 端点，显式使用 EasyApi 客户端标识、Bearer 和普通流式文本请求。管理员在原弹窗选定的模型随请求传递；成功或 403 沿用账号恢复或错误状态处理。全权限管理 Key 可执行手动测试，开始发送探测及记录结果时重新核对权限和账号。协议对真实提供方的适用性、专用保护配置的探测仍待核实或补齐。交付 3/8，余 5（37.5%）；HTTP 方法与路径匹配 754/759，余 5（99.3%）；Docker 验收 0/2，余 2（0.0%）。[探测处理](../src/accounts/connection_test.rs) · [固定版服务](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/account_test_service.go#L432)

**1155 · 管理员重复应用已有账号保护策略与绑定导入。** 新增一个 POST 入口，支持权限检查、按账号类型判断适用性，以及对已保存且符合条件的同一策略进行幂等重提。新应用、实际切换专用策略及模式一 v2 升级仍待实现，目前返回 501。首次从备份绑定独立账号时，对照同源 PostgreSQL 快照恢复保护字段；重跑沿用原绑定。HTTP 方法与路径新增 1 项，累计 754/759，余 5（99.3%）。整体功能实现率尚未核定。项目交付 3/8，余 5（37.5%）。Docker 验收 0/2，余 2（0.0%）。[管理入口](../src/accounts/protection.rs) · [来源核对](../src/accounts/protection/legacy.rs) · [固定版管理接口](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/handler/admin/anti_degrade_handler.go#L75)

**1154 · Live 控制连接准入。** 已注册固定版两个 GET 入口，加入用户、Key、分组、会话期限、关闭状态和 WebSocket 握手检查。已知活动会话通过身份及来源检查后，当前实例仍因缺少上游 Live 传输返回 503。待实现成功建会时写入归属、上游控制帧转发、控制权交接及按通话时长结算。方法与路径匹配从 751 增至 753，分母仍为 759。项目交付共 8 项，完成 3、余 5（37.5%）。Docker 验收共 2 项，完成 0、余 2（0.0%）。[控制入口](../src/personal_keys/gateway/live/control.rs) · [固定版控制入口](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/handler/openai_live.go#L191)

**1153 · 原生 Responses HTTP 参考图与 Chat 回退。** 已在账号选路、图片输入报价和同步／流式终态结算中接入参考图。读取缓存图片 token 时按同一回执区分普通输入、新图、缓存文本与缓存图片。直接进入 Chat Completions 的图片消息也按实际账号协议转发，原生 Chat 与 Responses 桥接共用图片计量。沿用生成权限和图片报价入口控制新增图片。项目交付共 8 项，完成 3、余 5（37.5%）。HTTP 方法与路径共 759 项，匹配 751、余 8（98.9%）。全量重构后的 Docker 验收共 2 项，完成 0、余 2（0.0%）。[账号与计费准入](../src/personal_keys/gateway/responses_ws/http/dispatch.rs) · [固定版 Chat 转换](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/pkg/apicompat/chatcompletions_responses_bridge.go)

**1152 · Live 建会表单与旧会话控制权。** 两个 Live 建会入口在校验模型前解码采用 quoted-printable 的 multipart 表单值。迁移预检按固定版 Redis 存储核对控制记录能否保留到通话截止。检查并发槽时再次核对控制权持有者，区分同一状态下发生的接管。成功建会、控制连接和实时结算仍待实现。项目交付 3/8，余 5（37.5%），HTTP 方法与路径匹配 751/759，余 8（98.9%），Docker 验收 0/2，余 2（0.0%）。[建会表单](../src/personal_keys/gateway/live/request.rs) · [固定版控制记录](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/repository/gateway_cache.go)

**1151 · Responses WebSocket 参考图和历史续轮。** 原生客户端可提交图片地址、文件 ID 或上一轮返回的图片调用项。按最新已结算的同模型响应续轮时，保留图片上下文，仅以本轮上游输出计新增图片。只返回文本时，按当轮报价处理图片输入及其缓存明细。项目交付共 8 项，完成 3、余 5（37.5%），HTTP 方法与路径共 759 项，匹配 751、余 8（98.9%），Docker 验收共 2 项，完成 0、余 2（0.0%）。[网关实现](../src/personal_keys/gateway/responses_ws/paid.rs) · [固定版逐轮计量](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/openai_ws_v2/passthrough_relay_image_usage_test.go)

**1150 · Responses WebSocket 逐轮出图与计费。** 连接首轮及继承型号的续轮均按当轮请求核对图片权限，连接上游后再次核对权限和账号。托管图片工具复用 HTTP 的价格快照和结算逻辑，图片预览可实时转发，最终结果按同一回执去重计量。按固定版保留 WebSocket 连接槽位和上游单条消息 16 MiB 限制，客户端读入上限默认 64 MiB，可由配置调整。项目交付 3/8，余 5（37.5%），HTTP 方法与路径匹配 751/759，余 8（98.9%），Docker 验收 0/2，余 2（0.0%）。[逐轮转发与结算](../src/personal_keys/gateway/responses_ws/paid.rs) · [验收安排](test-report.md)

**1149 · 普通 Responses HTTP 混合出图。** 声明 image_generation 的请求按账号的 Responses 能力和请求尺寸选路，准入时保存文本与图片报价。普通 JSON 和流式终态按实际图片计数结算同一笔调用，未出图沿用文本报价。WebSocket 的逐轮托管工具计量仍待实现。项目交付 8 项，完成 3、剩余 5（37.5%）；HTTP 方法与路径 759 项，匹配 751、剩余 8（98.9%）；重构后 Docker 验收 2 项，完成 0、剩余 2（0.0%）。[结算实现](../src/personal_keys/gateway/responses_ws/paid.rs) · [验收安排](test-report.md)

**1148 · 工具参数 JSON Schema。** 根据固定版工具解析器，在 Responses HTTP、Messages 的供应商转发及 Lite WebSocket 中按本次所选账号修复工具声明。解析原始 JSON 成员以识别重复的根类型；同一原始请求可按重选账号应用不同的正则规则。项目交付 3/8，余 5（37.5%）；HTTP 方法与路径 751/759，余 8（98.9%）；Docker 验收 0/2，余 2（0.0%）。托管工具计量与剩余入口继续跟踪。[固定版源码](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/openai_responses_schema_parser.go) · [Rust 实现](../src/personal_keys/gateway/responses_ws/tool_schema.rs)

**1147 · Responses Lite 客户端工具。** HTTP 转发按本次选择的账号、请求头及请求体标记确定 Lite 格式；WebSocket 按每一轮的请求体标记处理。命名空间移入输入项，同名相同定义去重，冲突报错。请求保留原始内容供重选账号和完整性校验。尚待对齐固定版对工具参数 JSON Schema 的修复，以及托管工具按实际用量结算。项目交付 3/8，余 5（37.5%）；HTTP 方法与路径 751/759，余 8（98.9%）；Docker 验收 0/2，余 2（0.0%）。[固定版契约](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/openai_responses_lite_tools.go) · [Rust 转换](../src/personal_keys/gateway/responses_ws/lite.rs)

**1146 · WebSocket 客户端工具调用与续轮。** 固定版按连接保留最近一次请求型号。Rust 已在逐轮鉴权、审核和账号重选前解析续轮型号；文本计费请求可携带客户端工具声明、工具选择、并行选项、调用历史与结果。按选中账号应用图片命名空间策略，完整性校验继续读取原帧。函数调用、参数增量、调用结果回传和终态用量进入同一条既有结算流程。项目交付 3/8，余 5（37.5%），HTTP 方法与路径 751/759，余 8（98.9%），Docker 验收 0/2，余 2（0.0%）。[固定版 WebSocket](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/openai_ws_forwarder_ingress.go) · [客户端工具类型](../src/personal_keys/gateway/responses_ws/paid/client_tools.rs) · [计费转发](../src/personal_keys/gateway/responses_ws/paid.rs)

**1145 · 原渠道表单与 OpenAI 账号图片工具设置。** 对齐固定版原渠道表单接受的搜索模拟平台和旧 Codex 桥接字段。固定版在普通文本请求中不会因旧桥接值为 true 而注入托管图片工具。账号的显式工具策略支持原编辑页读写及已导入的旧字段。HTTP 每次选中账号后从原请求构建该次转发内容；WebSocket 文本帧按当次账号策略处理可移除的客户端图片声明，连接重验后仍须匹配。保留原请求供完整性检查。项目交付 3/8，余 5（37.5%），HTTP 方法与路径 751/759，余 8（98.9%），Docker 验收 0/2，余 2（0.0%）。[固定版图片控制用例](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/openai_image_generation_controls_test.go) · [渠道配置](../src/model_channels/config.rs) · [HTTP 转发](../src/personal_keys/gateway/responses_ws/http/dispatch.rs) · [WebSocket 转发](../src/personal_keys/gateway/responses_ws/wire.rs)

**1144 · 分组模型转发与渠道 Bedrock CC 兼容。** 分组转发以非空型号参与匹配，精确规则优先于最长前缀；转发结果与原串相同就保留原值。已接入 Live 建会准入、复合分组、普通网关与型号列表。渠道管理允许活动渠道绑定分组并启用 Bedrock CC；Messages 首次调度和重选账号都从原始请求构建该次出站请求。按入口分组的活动渠道读取开关，按渠道映射后的型号转换请求体与 beta 头，然后进行计费准入。原版 CountTokens 独立处理。项目交付 3/8，余 5（37.5%），HTTP 方法与路径 751/759，余 8（98.9%），Docker 验收 0/2，余 2（0.0%）。[分组转发](../src/groups/mod.rs) · [渠道读取](../src/model_channels/repo.rs) · [请求转换](../src/personal_keys/gateway/count/bedrock_cc.rs)

**1143 · 两类旧数据的迁移校验。** 平台用户预检按 Rust 登录解码器的 bcrypt 盐及校验值编码检查旧记录。构建候选库时，在同一事务中逐人回读登录、权限、目录和归档字段，按用户解密核对已写入的 TOTP 因子，并核对来源绑定数和防重放状态。账号备份 ZIP 则在首次发送请求前检查所有账号行的已知字段类型。项目交付 3/8，余 5（37.5%），HTTP 方法与路径 751/759，余 8（98.9%），Docker 验收 0/2，余 2（0.0%）。[用户预检](../src/bin/easyapi-users/preflight.rs) · [候选库核对](../src/bin/easyapi-users/rehearsal.rs) · [账号备份](../scripts/import-account-backup.py)

**1142 · OpenAI 账号的模型转发与连接测试。** 原页面发起的文本、Compact 和图像连接测试，以及模型目录、可用性检查和网关调度，共用账号转发规则的匹配逻辑。先试原模型名，未命中时再去除首尾空白，转发优先于普通映射；其他平台的旧凭据中即使残留此字段也不会启用 OpenAI 账号转发。重新授权按创建、编辑时的规则校验合并后的转发目标。项目交付 3/8，余 5（37.5%），HTTP 方法与路径匹配 751/759，余 8（98.9%），Docker 验收 0/2，余 2（0.0%）。[固定版账号规则](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/account_model_forwarding.go#L48) · [规则解析](../src/accounts/model_forwarding.rs) · [连接测试](../src/accounts/connection_test/openai.rs)

**1141 · 账号管理 / 浏览器 OAuth 与凭据写回。** 已注册的 Gemini 能力查询、授权、换码，Antigravity 授权、换码、刷新，以及账号重新授权写回，共七个接口接入全权限管理 Key。处理器在写事务或返回上游凭据前复查权限。Gemini AI Studio 将旧 YAML 的客户端标识、密钥和授权范围用于授权、换码及账号刷新，同名非空环境变量按字段覆盖。项目交付 3/8，余 5（37.5%），HTTP 方法与路径匹配 751/759，余 8（98.9%），Docker 验收 0/2，余 2（0.0%）。[固定版权限](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/pkg/adminaccess/catalog.go#L95) · [管理 Key 路由](../src/auth/scoped.rs) · [Gemini 配置选择](../src/accounts/gemini_oauth.rs)

**1140 · 账号连接测试 / 国产平台 API Key。** 固定上游的账号连接测试将 DeepSeek、Kimi、智谱和 MiniMax 交给 Messages 处理；管理员探测和计划任务在 Rust 中共用模型映射、流事件解析和账号状态更新。显式地址依照账号配置；旧账号缺少地址时取原账号表单为该平台提供的 Messages 地址，并检查现有白名单。按固定上游默认白名单，直接使用 api.deepseek.com 需要部署配置允许该主机。国产探测使用普通文本消息。项目交付 3/8，余 5（37.5%），HTTP 方法与路径 751/759，余 8（98.9%），Docker 验收 0/2，余 2（0.0%）。[固定版分流](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/account_test_service.go#L407) · [原页面的平台地址](../frontend/src/components/account/credentialsBuilder.ts) · [Rust 连接测试](../src/accounts/connection_test/claude.rs)

**1139 · 文本和向量调用的缺价用量。** DeepSeek、Kimi、智谱、MiniMax、OpenCode Go 的 HTTP 文本请求及 OpenAI Embeddings 按计费来源依次查找候选模型。候选全部缺价时，保留上游用量，以零费用快照结算，并在保存用量后记录可按账号和回执定位的告警。显式价格仍走原计费规则。新增 SQLite 0406 以保存没有固定价卡的供应商文本回执。项目交付 3/8，余 5（37.5%），HTTP 方法与路径 751/759，余 8（98.9%），Docker 验收 0/2，余 2（0.0%）。[固定版计费](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/openai_gateway_usage.go#L276) · [Rust 选价](../src/personal_keys/gateway/responses_ws.rs) · [回执迁移](../migrations/0406_provider_text_receipts.sql)

**1138 · Live 能力查询、建会诊断与旧会话截止时间。** 分组管理和两个建会入口共用本实例的设备证明诊断。在符合宿主环境要求但尚无可用证明提供方的 Apple Silicon 上，管理页也会显示不可用原因。切换预检独立读取旧会话的到期时间，创建时间异常时仍能列出尚未到期的通话。WebRTC 成功建会和两个控制通道继续待实现。SQLite 沿用 0405。项目交付 3/8，余 5（37.5%），HTTP 路由匹配 751/759，余 8（98.9%），Docker 验收 0/2，余 2（0.0%）。[环境诊断](../src/groups/live_capability.rs) · [切换预检](../src/bin/easyapi-users/live_cache.rs)

**1137 · 普通 OpenAI OAuth 账号的 HTTP 请求完整性。** 管理预览与选号共用模式判定。普通独立 OAuth 账号可以使用原有 HTTP Responses 转发，按账号映射和固定上游的协议等价规则比对受保护字段。重试沿用同次尝试的快照。严格模式在费用预留前拦截首次请求的有损转换，观察模式记录差异字段并继续。影子账号和指定身份策略的完整性调度仍待处理。SQLite 沿用 0405。项目交付 3/8，余 5（37.5%），HTTP 方法与路径 751/759，余 8（98.9%），Docker 验收 0/2，余 2（0.0%）。[请求比对](../src/personal_keys/gateway/responses_ws/integrity/codex.rs) · [固定版请求完整性](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/openai_mode1_integrity.go)

**1136 · TypeSafe 渠道映射和 System One 结算。** 原生评分接口以 jev-latest 选号、转发和绑定协议回执。请求名、渠道名、上游模型与响应声明按渠道的计费来源取价。直连组可用显式价或目录价；复合组的别名须有显式价，否则回落实际型号。上游限制检查使用账号映射，客户的渠道定价单独保存。SQLite 沿用 0405。项目交付 3/8，余 5（37.5%），HTTP 方法与路径 751/759，余 8（98.9%），Docker 验收 0/2，余 2（0.0%）。[固定版原生入口](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/handler/gateway_systemone.go#L198) · [固定版计费来源和回退](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/gateway_usage_billing.go#L966) · [客户报价](../src/personal_keys/gateway/messages.rs)

**1135 · 四个平台的渠道发布与文本报价。** Kimi、智谱、MiniMax 和 OpenCode Go 的活动渠道可发布模型映射。原生 Chat 保留上游回包；Chat 转 Responses 或 Anthropic 使用渠道目标回显。默认计费先查渠道目标，缺价时继续查账号解析后的型号。国产账号和 OpenCode Go 套餐在请求报价与响应重算两处均要求含 Claude 的候选型号有显式分组价或渠道价。所有候选均缺价时的零成本用量及告警仍待接入。项目交付 3/8，余 5（37.5%），HTTP 方法与路径 751/759，余 8（98.9%），Docker 验收 0/2，余 2（0.0%）。SQLite 沿用 0405。[固定版 Chat 选号](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/handler/openai_chat_completions.go#L166) · [固定版价格候选](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/openai_gateway_usage.go#L275) · [Rust 网关](../src/personal_keys/gateway/responses_ws.rs)

**1134 · DeepSeek 渠道模型映射。** 活动渠道可绑定分组并发布 DeepSeek 映射。Chat 按渠道目标检查候选账号；Messages 和 Responses 保留各自的调度输入。原生 Chat 直传供应商响应，跨协议 Chat 回复使用渠道目标。数据库沿用 0405。项目交付 3/8，余 5（37.5%），HTTP 方法与路径 751/759，余 8（98.9%），Docker 验收 0/2，余 2（0.0%）。[固定版 Chat 选号](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/handler/openai_chat_completions.go#L166) · [调度](../src/personal_keys/gateway/responses_ws.rs)

**1133 · 分组管理 / 编辑已有分组。** 核对固定版 UpdateGroupRequest 声明的 66 个字段后，移除全权限更新遇到额外字段就返回 501 的分支。全权限的新建与编辑按顶层 JSON 标签的 ASCII 大小写绑定字段，模型转发字典保留模型名原文。旧等级倍率在绑定时检查数值格式；计费继续使用已生效的配置。受限管理 Key 单列模型展示写入口。SQLite 沿用 0405。项目交付 3/8，余 5（37.5%），HTTP 方法与路径匹配 751/759，余 8（98.9%），Docker 验收 0/2，余 2（0.0%）。[全权限与受限入口](../src/groups/admin.rs) · [写入事务](../src/groups/update.rs) · [固定版请求](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/handler/admin/group_handler.go#L191)

**1132 · Live 建会表单与切换时的未关闭通话。** 两个建会入口处理 multipart 时按原版 Go 的规则读取带空文件名的表单值。配对快照对账以 Redis 扫描开始时的毫秒时间为基准，列出未到期、已到期及无法核定期限的未关闭通话，各自核对持久化用量。正常建会、控制通道和新通话结算仍待实现。项目交付 3/8，余 5（37.5%），HTTP 方法与路径匹配 751/759，余 8（98.9%），Docker 验收 0/2，余 2（0.0%）。[表单适配](../src/personal_keys/gateway/live/request.rs) · [旧会话核对](../src/bin/easyapi-users/live_cache.rs) · [固定版入口](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/handler/openai_live.go#L116)

**1131 · 普通 OpenAI API Key 的协议选择与完整性设置。** 账号设为观察或严格模式时，网关按最终上游协议选择处理方式。固定版 Chat 直转及 Messages、Responses 转 Chat 共用原生 Chat 发送器；Chat 转 Responses 和原生 Responses 文本请求使用 Responses 快照。Embeddings 和普通 API Key 的 Alpha Search 按独立接口选择具有对应能力的账号。项目交付 3/8，余 5（37.5%），HTTP 方法与路径匹配 751/759，余 8（98.9%），Docker 验收 0/2，余 2（0.0%）。[Rust 账号选择](../src/accounts/openai_ws.rs) · [固定版 Chat 分流](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/openai_gateway_chat_completions.go#L149) · [固定版原生 Chat 发送器](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/openai_gateway_cc_pipeline.go#L178)

**1130 · 账号管理备份导入。** ZIP 本地预检在第一个账号提交前核对全部文件的已知包头、代理字段类型和重复键、影子计数及原始 JSON 摘要边界。带来源绑定的单账号导入重跑时，Rust 同时核对落库行和回执均为第 0 行；导入脚本也核对服务端回执的行号。项目交付 3/8（37.5%），HTTP 方法与路径匹配 751/759（98.9%），Docker 验收 0/2（0.0%）。[本地预检](../scripts/import-account-backup.py) · [绑定核对](../src/accounts/import.rs)

**1129 · 旧用户余额通知邮箱迁移。** 预检和候选构建共用收件人解析，历史字符串列表保留有效地址顺序及重复项，按上游读取规则设为未验证。对象格式保留验证和停用状态。候选写入后逐用户核对备注、最近活动及通知设置。暂存数据继续保留源格式。默认及全特性 Rust 全目标编译、格式检查通过。Docker 行为验收待执行。[迁移解析](../src/bin/easyapi-users/notice_emails.rs) · [候选回读](../src/bin/easyapi-users/rehearsal.rs)

**1128 · 原生 Responses 完整性与同一账号重试。** 对普通 OpenAI API Key，Rust 在分组转发、复合路由、渠道映射和推理强度策略生效后，保存本次尝试受保护的字段。账号随后改写出站模型或移除客户端声明的输出预算时，严格模式返回固定版 400 错误。上游明确拒绝参数后，修改后的请求须再与同一快照比较；严格模式在增加费用预留或重发前结束。观察模式继续既有重试与结算流程。SQLite 沿用 0405。项目交付 3/8，余 5（37.5%），HTTP 方法与路径 751/759，余 8（98.9%），Docker 验收 0/2，余 2（0.0%）。[快照](../src/personal_keys/gateway/responses_ws/integrity.rs) · [重试实现](../src/personal_keys/gateway/responses_ws/http/dispatch.rs) · [固定版策略与映射顺序](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/handler/openai_gateway_handler.go#L652) · [固定版重试前的校验](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/openai_gateway_forward.go#L1162)

**1127 · 普通 OpenAI API Key 的 Chat 请求完整性检查。** 账号启用观察或严格检查后，Rust 根据所选账号的实际出站协议决定能否转发。在 Chat 转 Responses 时，以已转换的模型、工具、输入和输出预算为基准，比较最终发送的数据。沿用原账号保护面板与 SQLite 0405。项目交付 3/8，余 5（37.5%），HTTP 方法与路径 751/759，余 8（98.9%），Docker 验收 0/2，余 2（0.0%）。[调度实现](../src/accounts/openai_ws.rs) · [请求转换](../src/personal_keys/gateway/responses_ws/http/dispatch.rs) · [固定版快照位置](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/openai_gateway_chat_completions.go#L267)

**1126 · Antigravity 渠道发布与 Messages 调度。** 渠道页可发布 Antigravity 映射。Messages 以调度输入核对账号支持范围，以该输入在账号上的映射检查“上游模型”价格限制。通过筛选后，透传账号将渠道目标写入消息体，OAuth 适配器再按自身配置解析渠道目标。无账号映射时使用传入名称。原生 Gemini 动作沿用先映射再调度的路径。沿用 SQLite 0405。项目交付 3/8，余 5（37.5%），HTTP 方法与路径 751/759，余 8（98.9%），Docker 验收 0/2，余 2（0.0%）。[选模实现](../src/accounts/dispatch/gemini.rs) · [固定版调度](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/handler/gateway_handler.go#L351) · [固定版转发](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/handler/gateway_handler.go#L560)

**1125 · Gemini 原生渠道模型映射。** 原渠道页可发布 Gemini 映射。原生计数、同步和流式生成在一次请求内共用渠道目标，会话摘要和切换账号时的调度沿用该目标。调度重新核对渠道限制。计费先查所选来源，有价则使用；缺价时依次查询账号出站模型和传给适配器的模型。仅有模型别名时仍可按实际模型的价格形成回执。普通 Gemini 生图响应缺少可数图片时，张数兜底检查适配器收到的名称和账号出站模型。沿用 SQLite 0405。项目交付 3/8，余 5（37.5%），HTTP 方法与路径 751/759，余 8（98.9%），Docker 验收 0/2，余 2（0.0%）。[原生计费](../src/personal_keys/gateway/gemini_models/billing.rs) · [固定版价格回退](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/gateway_usage_billing.go#L967)

**1124 · Grok 文本渠道映射与计费。** 原渠道表单可发布 Grok 平台的映射。计费来源为渠道映射、且映射改变了模型时，Rust 优先按渠道目标查询报价，支持只有自定义价格的别名；账号实际出站模型仍须可调度、可计费。原始请求名和供应商返回名分别进入用量回执。文本映射适用于已接入的文本网关，独立搜索、语音和媒体请求使用各自的服务模型。本阶段沿用 SQLite 0405。项目交付 3/8，余 5（37.5%），HTTP 方法与路径匹配 751/759，余 8（98.9%），Docker 验收 0/2，余 2（0.0%）。[渠道发布](../src/model_channels/config.rs) · [固定版计费候选顺序](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/openai_gateway_usage.go#L279)

**1123 · Live 切换前反向核对并发槽。** 固定上游先获取账号、用户和 Key 三个槽位，再保存会话。迁移工具在配对快照中从三类槽位反查可识别的会话记录，覆盖只有槽位、没有会话和槽位挂在错误身份下的情况。按 Redis 观测时间统计仍在 60 秒有效期内、已过期和时间分值异常的未匹配项，另列受影响租约的去重数。成功建会、两个控制入口及新会话结算仍在重构范围内。项目交付 3/8，余 5（37.5%），HTTP 方法与路径匹配 751/759，余 8（98.9%），Docker 验收 0/2，余 2（0.0%）。[旧库核对](../src/bin/easyapi-users/live_cache/slots.rs) · [固定版建会顺序](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/openai_live.go)

**1122 · Grok API Key 的 Messages 与搜索计费。** 原 `POST /v1/messages` 支持将请求转给授权的 Grok API Key。入口分组决定访问权限，账号的 Responses 能力配置决定使用 Responses 或 Chat Completions。Responses 路径转换用户函数、原生网页搜索及搜索结果，按去重后的供应商调用计费。重新选择计费组时使用新组的搜索单价。SQLite 0405 扩展 Messages 回执，分别记录入站与上游端点。普通账号的两种输出模式、仅支持 Chat 的账号、复合组重试以及数据库升级均待 Docker 验证。项目交付 3/8，余 5（37.5%）；HTTP 方法与路径匹配 751/759，余 8（98.9%）；Docker 验收 0/2，余 2（0.0%）。[固定版 Messages 契约](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/openai_gateway_messages.go) · [Rust 请求转换](../src/personal_keys/gateway/responses_ws/http/dispatch.rs) · [回执升级](../migrations/0405_grok_messages.sql)

**1121 · Antigravity Messages 的多分组调度与计费。** 专用入口和解析到 Antigravity 的通用入口按请求定价时刻对有资格的绑定组排序。入口组提供模型和渠道映射，候选组检查账号类型、隐私设置、渠道限制、利润控制及订阅资格。通用入口可按管理员配置使用备用组的账号，费用仍归入命中的绑定组。专用入口固定使用 Antigravity。账号排队或刷新后重新鉴权；同次请求使用积分前再核对原组、订阅、账号和回执。免费 OAuth 调用收到 5xx 且尚未向客户端输出时，可使用原回执重新选号，换组后按新组报价。已派发积分且结果不确定的请求保留待对账。SQLite 版本 0404。项目交付 3/8，余 5（37.5%），HTTP 方法与路径匹配 751/759，余 8（98.9%），Docker 验收 0/2，余 2（0.0%）。[调度实现](../src/personal_keys/gateway/count/antigravity.rs) · [积分复核](../src/personal_keys/gateway/messages/antigravity/credits.rs) · [固定版分组调度](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/gateway_scheduling.go#L107)

**1120 · 跨平台主分组的原生 token 计数。** 多绑定 Key 通过入口组模型转发识别 Claude 后，以 Anthropic 平台核对准入和平台额度，在有权使用的绑定组账号池中计数。只有付费 Messages 使用倍率排序及计费组投影。项目交付 3/8，余 5（37.5%），HTTP 方法与路径匹配 751/759，余 8（98.9%），Docker 验收 0/2，余 2（0.0%）。[固定版计数处理](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/handler/gateway_handler.go#L1883) · [Rust 实现](../src/personal_keys/gateway/count.rs)

**1119 · 原生 Anthropic Messages 的多分组调度。** 入口分组解析模型转发、组合路由和渠道映射。Rust 在同一 SQLite 事务按请求定价时刻的有效倍率、组 ID 遍历有资格的绑定组，按候选组处理客户端限制、渠道、账号阈值及利润控制。命中组决定订阅与计费，切换账号所属的调度组可以不同。订阅准入后改用钱包时，原生和兼容 Messages 都复核钱包及平台额度。重新选号时跨组重建原回执并按新组报价，同组保留原价。当前原生调度仅覆盖已接入的 Anthropic API Key 账号；Antigravity 多分组和 Grok Messages 仍待实施。SQLite 沿用 0404。项目交付 3/8，余 5（37.5%），HTTP 方法与路径匹配 751/759，余 8（98.9%），Docker 验收 0/2，余 2（0.0%）。[固定版调度](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/gateway_scheduling.go#L96) · [Rust 账号选择](../src/personal_keys/gateway/count/native.rs) · [计费回执](../src/personal_keys/gateway/messages.rs)

**1118 · 多分组 Key 的兼容 Messages 调度与结算。** 普通多分组 Key 先按入口分组转发后的模型识别平台，组合分组沿用显式路由，入口分组控制 Messages 权限。兼容处理器按请求定价时刻的有效倍率和组 ID 依次尝试有资格的绑定组，过滤已失效订阅、超出周期限额的订阅和已撤销的专属组授权。每组使用自己的账号池、渠道、调度阈值和适用的利润控制。准入回执记录命中组、订阅及费率。上游可重试拒绝后换到新组时，在同一事务内按新组更新原回执，保留请求 ID 和原始请求摘要；同组重试使用已记录费率。简易模式继续按回执中的窗口设置结算。原生 Anthropic、Antigravity 的多组付费路径及 Grok Messages 仍需对齐。SQLite 沿用 0404。项目交付 3/8，余 5（37.5%），HTTP 方法路径匹配 751/759，余 8（98.9%），Docker 验收 0/2，余 2（0.0%）。[兼容账号选择](../src/personal_keys/gateway/responses_ws/schedule.rs) · [回执替换](../src/personal_keys/gateway/messages.rs) · [固定版选组](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/openai_account_scheduler.go#L2102) · [固定版 Messages 调用](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/handler/openai_gateway_handler.go#L1283)

**1117 · 简易模式下单绑定 Key 的兼容 Messages 调度。** 对 `/v1/messages`，入口分组控制调用权限和计费，同平台的其他分组可以提供账号。选账号、检查调度阈值和区分模型不支持与暂时无容量时使用同一候选范围。订阅组须有有效订阅和可用的周期额度。需要刷新 OAuth 时，从已鉴权的写事务复核选定账号和凭据，在远端请求前释放事务；刷新或等待后重新鉴权和选号。多绑定付费 Messages 的分组排序、尝试顺序和实际计费组仍待实现。SQLite 沿用 0404。项目交付 3/8，余 5（37.5%），HTTP 方法路径匹配 751/759，余 8（98.9%），Docker 验收 0/2，余 2（0.0%）。[调度实现](../src/personal_keys/gateway/responses_ws.rs) · [固定版账号池](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/openai_gateway_scheduling.go#L1391) · [固定版订阅检查](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/user_level.go#L750)

**1116 · Messages 简易模式计费与恢复。** 原生、Antigravity 及供应商兼容入口按简易模式校验身份、分组和可选的 Key 金额窗口，支持零余额请求。原生单绑定按平台选择账号。SQLite 0404 将简易模式、是否累计窗口及请求费率保存在同一回执中；换账号保留窗口策略，修改输出上限时按回执判断是否预占钱包。正常结算和中断恢复共用同一事务，更新用量历史和适用的 Key 窗口。多绑定 Messages 选组和供应商兼容账号池仍待对齐。项目交付 3/8，余 5（37.5%），HTTP 方法路径匹配 751/759，余 8（98.9%），Docker 验收 0/2，余 2（0.0%）。[准入与回执](../src/personal_keys/gateway/messages.rs) · [结算](../src/personal_keys/gateway/settlement.rs) · [固定版 Messages 计费](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/gateway_usage_billing.go#L1045) · [固定版兼容计费](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/openai_gateway_usage.go#L572)

**1115 · token 计数的简易模式和账号范围。** Anthropic、Antigravity 和 OpenAI 兼容计数沿用 Key 身份与分组权限。简易模式允许零余额，按开关检查三个 Key 金额窗口。Grok 继续本地估算。原生 Anthropic 单组 Key 在简易模式按平台选择账号，多个绑定组的候选合并去重，并核对组状态和访问资格。兼容入口按当前可用分组的实际倍率逐组选择账号，账号刷新时复核原绑定及命中组。账号阈值处理使用同一候选范围。沿用 SQLite 0403。项目交付 3/8，余 5（37.5%），HTTP 匹配 751/759，余 8（98.9%），Docker 验收 0/2，余 2（0.0%）。[原生选择器](../src/accounts/dispatch.rs) · [兼容计数](../src/personal_keys/gateway/responses_ws/input_tokens.rs) · [固定版原生账号池](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/gateway_scheduling.go#L897) · [固定版兼容分组排序](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/openai_account_scheduler.go#L2102)

**1114 · 原生 Messages 与 token 计数准入。** 标准模式按入口检查请求模型；组合分组需解析出支持的目标才进入 RPM 准入。已写入的 RPM 在选择账号前独立提交。原生 Messages 和 Antigravity 排队、刷新账号或切换时重新授权并复核资格。Antigravity 信用额度重试复核原绑定。兼容计数入口刷新期间也核对初次认证的用户、Key、分组与平台。Grok 本地估算沿用固定版独立处理。简易模式的文本计数准入与调度仍待对齐。沿用 SQLite 0403。项目交付 3/8，余 5（37.5%），HTTP 匹配 751/759，余 8（98.9%），Docker 验收 0/2，余 2（0.0%）。[原生调度](../src/personal_keys/gateway/count.rs) · [Antigravity](../src/personal_keys/gateway/count/antigravity.rs) · [固定版标准准入](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/handler/gateway_handler.go#L248) · [固定版 Grok 本地估算](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/handler/openai_gateway_count_tokens.go#L16)

**1113 · Responses 网关的请求限额。** 标准模式按一次 HTTP 请求或一次 WebSocket 连接累计 RPM。账号选择前独立提交分钟计数，超限拒绝也提交；随后重新授权，复核 Key 归属、分组、平台及计费资格。排队、切换账号、调度阈值更新、握手后复核和同连接后续帧共享首次准入状态。复合分组仍在解析出目标平台后检查配额。原生 Messages 的排队与切换、简易模式和多分组调度仍需核对。沿用 SQLite 0403。项目交付 3/8，余 5（37.5%），HTTP 匹配 751/759，余 8（98.9%），Docker 验收 0/2，余 2（0.0%）。[Rust 准入](../src/personal_keys/gateway/responses_ws.rs) · [固定版 WebSocket 准入](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/handler/openai_gateway_handler.go#L2068)

**1112 · 图片和视频的多分组调度。** Rust 从 Key 当前绑定的、平台匹配的活动分组中选择，核对专属组授权、订阅有效期和日／周／月用量。按用户实际倍率从低到高尝试分组，倍率相同时按分组 ID 排序。图片回执固化实际命中组的价格、倍率和订阅，账户切换或排队后重新选择。Grok 视频按分组选择账号，查询仍限定任务原账号；按固定上游，完片计费使用查询请求的分组和订阅。普通 OpenAI 图片初次调度失败时区分尺寸不支持、模型不支持与暂时无账号。其他网关的多分组调度与 RPM 待逐项对齐。沿用 SQLite 0403。项目交付 3/8，余 5（37.5%），HTTP 匹配 751/759，余 8（98.9%），Docker 验收 0/2，余 2（0.0%）。[候选与排序](../src/personal_keys/gateway/ranked_groups.rs) · [上游排序](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/user_level.go) · [上游计费组选择](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/gateway_usage_billing.go) · [上游视频完片计费](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/handler/grok_media.go)

**1111 · 媒体账号调度。** 单分组 Key 在简易模式下按目标平台选择图片及视频账号。标准模式的单分组 Key 只选本组账号。账号选择、阈值暂停、请求中刷新 OAuth 和 Grok 额度查询都使用同一调度范围。查询视频时先按用户、Key 和分组查任务，再限定原账号。尺寸诊断在简易模式下按平台查持久可调度账号。多分组 Key 的分组排序、逐组回退及命中组的计费订阅仍待对齐。沿用 SQLite 0403。项目交付 3/8，余 5（37.5%），HTTP 匹配 751/759，余 8（98.9%），Docker 验收 0/2，余 2（0.0%）。[账号范围](../src/accounts/scheduling_pool.rs) · [上游账号候选](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/openai_gateway_scheduling.go) · [上游分组排序与计费选择](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/openai_account_scheduler.go)

**1110 · 简易模式的图片和视频计费。** 零余额可以提交图片或视频。图片派发、视频完片计量时将计费模式和 Key 窗口开关固化到回执，恢复后按原模式结算。开启窗口时累计实际费用，钱包、订阅和 Key 总额保持原值。简易模式的媒体账号选择范围待对齐。项目交付 3/8，余 5（37.5%），HTTP 匹配 751/759，余 8（98.9%），Docker 验收 0/2，余 2（0.0%）。[图片回执](../src/personal_keys/gateway/images/repo.rs) · [视频结算](../src/personal_keys/gateway/images/video/billing.rs)

**1109 · 图片生成、编辑与视频创建的 RPM。** 对齐固定上游的处理顺序。标准模式下，先检查用户、Key、分组、媒体权限及目标平台，再检查余额、平台配额和 RPM，随后才选上游账号。在账号不可用或限流时保留本次应计的分钟计数。账号刷新、排队和内部切换会复核资格，旧回执在获得替换回执的事务内处理。其他网关入口的 RPM 和简易模式媒体计费仍待核对。项目交付 3/8，余 5（37.5%），HTTP 方法与路径匹配 751/759，余 8（98.9%），Docker 验收 0/2，余 2（0.0%）。沿用 SQLite 0402。[调度](../src/personal_keys/gateway/images/dispatch.rs) · [上游图片处理](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/handler/openai_images.go) · [上游 Grok 媒体处理](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/handler/grok_media.go)

**1108 · 网关准入与计费。** Gemini 模型动作、OpenAI 兼容 token 计数、Grok 视频查询与下载和 Live 建会在扣余额、选账号之前保存已触发的 RPM 计数。Gemini 和兼容计数在需要重新选账号时复核当前权限与配额。开启未分组 Key 调度时，Antigravity 专用入口也按用户的平台配额准入并在付费结算时累计。其他网关入口仍需逐项核对 RPM 事务边界。项目交付 3/8，余 5（37.5%），HTTP 方法与路径匹配 751/759，余 8（98.9%），Docker 验收 0/2，余 2（0.0%）。沿用 SQLite 0402。[准入事务](../src/personal_keys/gateway/eligibility.rs) · [上游平台归属](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/gateway_usage_billing.go)

**1107 · Live 历史用量与建会价格。** 候选构建将原用量页展示的定价字段纳入逐行摘要。有配对缓存时，按建会快照中的分组分钟价、用户倍率和用量行的整毫秒时长，以十进制核对基础费用及实际费用的可能区间。动态费率候选单列，渠道按次定价可能产生不同费用。成功建会、控制通道和新通话结算待实现。项目交付 3/8，余 5（37.5%）；HTTP 方法与路径匹配 751/759，余 8（98.9%）；Docker 验收 0/2，余 2（0.0%）。[区间核对](../src/bin/easyapi-users/live_cache/tariff.rs) · [固定版音频计价](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/billing_service.go)

**1106 · 旧账号复制回执接续。** 从同一源事务采集尚未过期的管理员及管理 Key 复制回执。按固定上游的方法、路由、身份和来源账号 UUID 核对指纹。成功回放经脱敏的原响应，处理中及无法解析的回执允许找回已提交的同操作副本，冷却期结束后的接管和本地复制回执共用写事务。项目交付 3/8，余 5（37.5%）；HTTP 匹配 751/759，余 8（98.9%）；Docker 验收 0/2，余 2（0.0%）。[Rust 处理](../src/accounts/duplicate/legacy.rs) · [固定版协调器](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/idempotency.go) · [固定版复制处理器](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/handler/admin/account_handler.go)

**1105 · 接续固定上游已提交的账号复制。** 从只读 PostgreSQL 快照采集存活账号的有效复制操作摘要。新候选库将其与来源绑定对照，区分本地副本、已迁入的旧副本、待绑定和归属冲突。旧、新源账号 URL 上同一身份和请求键使用相同的本地回执。历史协调器中的处理中、失败以及仅存于过期或已删除账号回执中的结果仍需单独核对。项目交付 3/8，余 5（37.5%）；HTTP 方法与路径 751/759，余 8（98.9%）；Docker 验收 0/2，余 2（0.0%）。[快照采集](../src/bin/easyapi-users/account_profit.rs) · [固定版复制操作摘要](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/admin_account.go)

**1104 · 账号复制的授权与中断恢复。** 复制入口按完整权限在事务内复核管理身份和确认记录。完整权限管理 Key 的回执按 Key 与当前策略隔离，管理员会话继续使用原回执。严格模式检查操作键。读取回执失败时重新鉴权，仅可返回该操作已经提交的副本及恢复响应头。项目交付 3/8，余 5（37.5%）；HTTP 匹配 751/759，余 8（98.9%）；Docker 验收 0/2，余 2（0.0%）。[复制实现](../src/accounts/duplicate.rs) · [固定版复制与恢复用例](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/handler/admin/account_handler_duplicate_test.go)

**1103 · 完整权限单建 OpenAI OAuth 账号。** 对持有访问令牌的账号，先提交建号，再按该账号的代理请求供应商设置隐私，最后将观测结果写入账号与创建回执。客户端中途断开时服务继续执行。SQLite 0400 记录带幂等键请求的处理租约；相同提交处理期间返回 409，服务重启后可在租约到期时用原键继续处理。写回前复核管理员、令牌、代理端点与隐私状态。已有最终回执继续直接重放。项目交付 3/8，剩 5（37.5%）。HTTP 方法与路径匹配 751/759，剩 8（98.9%）。Docker 验收 0/2，剩 2（0.0%）。[单建流程](../src/accounts/create/privacy.rs) · [固定版建号入口](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/handler/admin/account_handler.go)

**1102 · 受限管理 Key 轮换已有账号凭据。** 受限单账号 PUT 和批量编辑共用字段解析。替换密钥或令牌需凭据权限，修改接入地址需网络权限，按账号当前范围逐项授权。写入时合并已授权字段、校验 OpenCode 账号配置，在同一事务更新密文、凭据摘要和调度通知。现存计费探测快照按实际保存的密钥、地址、请求头配置与代理变更失效。项目交付 3/8，剩 5（37.5%）。HTTP 方法与路径匹配 751/759，剩 8（98.9%）。Docker 验收 0/2，剩 2（0.0%）。[受限补丁](../src/accounts/edit/scoped.rs) · [账号更新](../src/accounts/edit.rs) · [固定版字段与权限](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/custom_admin_key_accounts.go) · [固定版探测身份](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/admin_account.go)

**1101 · 受限管理 Key 创建 OAuth 账号。** 单账号创建按凭据写入权限接收固定版的令牌字段，沿用加密存储和只含 ID、状态的创建响应。OpenAI 与 Antigravity OAuth 新账号提交后异步设置隐私。外部请求前和结果写回前，服务均按本次提交字段复核 Key 的策略与账号当前分组。完整权限新建和批建 Antigravity OAuth 账号共用提交后的隐私处理。完整权限 OpenAI OAuth 单建的同步隐私结果及幂等回执、已有账号的受限凭据轮换仍需对齐。项目交付 3/8，剩 5（37.5%）。HTTP 方法与路径匹配 751/759，剩 8（98.9%）。Docker 验收 0/2，剩 2（0.0%）。[受限创建](../src/accounts/create/scoped.rs) · [固定版字段契约](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/custom_admin_key_accounts.go) · [固定版创建服务](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/admin_account.go)

**1100 · 旧账号首次绑定时核对备用代理。** PostgreSQL 快照记录普通账号及父账号的当前代理、可回切原代理各自的回退模式与直接备用端点。Rust 在首次绑定事务内核对两者，支持单账号导出省略备用名称。来源绑定文件内的代理按依赖顺序处理，重名引用返回冲突。项目交付 3/8，剩 5（37.5%）。HTTP 方法与路径匹配 751/759，剩 8（98.9%）。Docker 验收 0/2，剩 2（0.0%）。[来源快照](../src/bin/easyapi-users/account_fallback.rs) · [绑定核对](../src/accounts/import/fallback.rs) · [固定版导出与导入](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/handler/admin/account_data.go)

**1099 · 迁入账号的创建时间与更新时间。** 从固定 PostgreSQL 快照采集微秒时间。首次绑定将两者用于目标账号，并用同一更新时间计算额度记录的观测时间。账号列表按时间顺序混排原生记录和迁入记录。SQLite 0399 给已绑定且可追溯来源的账号补回创建时间。项目交付 3/8，剩 5（37.5%）。HTTP 方法与路径匹配 751/759，剩 8（98.9%）。Docker 验收 0/2，剩 2（0.0%）。[来源读取](../src/bin/easyapi-users/account_profit.rs) · [首次绑定](../src/accounts/import.rs) · [固定版备份字段](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/handler/admin/account_data.go)

**1098 · 旧账号首次绑定时核对当前代理。** 固定上游在导出时允许省略代理，此时账号文件也会省略代理引用。新候选库区分普通账号的直连、指定代理和到期回退，在预检及实际写入时由同一事务对比提交文件的路由。已绑定的同一请求走原回执。项目交付 3/8，剩 5（37.5%）。HTTP 方法与路径匹配 751/759，剩 8（98.9%）。Docker 验收 0/2，剩 2（0.0%）。[来源采集](../src/bin/easyapi-users/account_fallback.rs) · [绑定检查](../src/accounts/import/fallback.rs) · [固定版导出](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/handler/admin/account_data.go)

**1097 · 同一分组使用 Live 与常规模型接口。** Rust 网关接收分组配置时允许布尔型 Live 开关及八位定点实时分钟价，常规文本和向量请求按各自费率结算。两个 Live 控制通道、成功建会与新通话结算仍待接入。固定上游的建会流程需要服务端设备证明，本地 Linux Docker 无此提供方。项目交付 3/8，剩 5（37.5%）。HTTP 方法与路径匹配 751/759，剩 8（98.9%）。Docker 验收 0/2，剩 2（0.0%）。[分组配置](../src/groups/mod.rs) · [固定版建会与计费](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/openai_live.go)

**1096 · 旧账号恢复原代理。** 固定版账号文件只引用当前代理。迁移工具从同一 PostgreSQL 快照补取正在回退的普通账号和父账号的原代理。首次绑定时在同一事务内核对当前路由、定位唯一的原代理，并保存原页面回切所需的关联。来源端点已删除或身份不唯一、目标代理缺失或匹配多条时返回冲突。来源绑定保留账号备注及历史到期秒数。项目交付 3/8，剩 5（37.5%）。HTTP 匹配 751/759，剩 8（98.9%）。Docker 验收 0/2，剩 2（0.0%）。[来源快照](../src/bin/easyapi-users/account_fallback.rs) · [绑定实现](../src/accounts/import/fallback.rs) · [固定版导出](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/handler/admin/account_data.go)

**1095 · 账号模型能力补全。** 原账号表单预览和手动同步在上下文、输入类型或推理能力缺失时，按固定版本的供应商匹配规则从 models.dev 补充数据。目录请求和公共注册表请求分开，后者可使用账号代理，只查询固定的公共目录地址。完整元数据快照记录实际来源。项目交付完成 3/8、剩 5（37.5%），HTTP 方法与路径匹配 751/759、剩 8（98.9%），Docker 验收完成 0/2、剩 2（0.0%）。[注册表](../src/accounts/models/registry.rs) · [固定版实现](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/upstream_model_metadata.go)

**1094 · 管理 Key 与 OpenAI OAuth 模型同步。** 固定版完整权限管理 Key 可预览目录和同步已保存账号，受限 Key 无权执行这两个操作。普通 OpenAI OAuth 账号复用已有模型清单请求，使用已保存的授权和配置的客户端版本。成功写入和上游 401 状态处理均在事务内重新校验权限、凭据归属与请求配置。固定版未支持的平台及账号类型返回 400。项目交付完成 3/8、剩 5（37.5%），HTTP 方法与路径匹配 751/759、剩 8（98.9%），Docker 验收完成 0/2、剩 2（0.0%）。[模型同步](../src/accounts/models/sync.rs) · [上游权限目录](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/pkg/adminaccess/catalog.go) · [上游模型目录同步](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/upstream_model_metadata.go)

**1093 · 账号管理的上游模型预览与同步。** 接入 Kimi、智谱、DeepSeek、MiniMax、OpenCode Go 的 OpenAI 格式目录，以及使用 API Key 的 Antigravity 兼容网关。国产账号使用 Anthropic 协议时按平台和接入模式选择模型目录地址。已保存的 Gemini OAuth 账号可用 AI Studio 接口，凭据到期前使用既有续签和项目发现流程；Code Assist 账号收到原客户端可读的配置错误。仍按部署的出站地址规则校验目标。项目交付共 8 项，完成 3、剩 5（37.5%）。HTTP 方法与路径共 759 项，匹配 751、剩 8（98.9%）。Docker 验收共 2 项，完成 0、剩 2（0.0%）。[模型同步](../src/accounts/models/sync.rs) · [固定版模型目录](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/upstream_models.go)

**1092 · 账号管理的普通备份导入。** 普通导入创建 OpenAI 账号时，长上下文计费缺省写入 false，显式布尔值按原值保存。新建、复制和普通导入共用该规则。按来源绑定迁移时保留字段缺失的历史含义。已注册接口的兼容性仍需按功能验收。[导入](../src/accounts/dto.rs) · [固定版账号创建](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/admin_account.go)

**1091 · 旧 Live 会话切换前对账。** 迁移工具按原字符串核对用户、个人 Key 和入口分组，另按 Redis 服务器时间读取账号、用户和 Key 的并发租约。计费分组仍按创建时的计费快照对账。两个实时控制通道、成功建会和实时结算仍待实现。本轮项目交付共 8 项，完成 3，剩 5（37.5%）。HTTP 方法与路径共 759 项，匹配 751，剩 8（98.9%）。Docker 验收共 2 项，完成 0，剩 2（0.0%）。[来源对账](../src/bin/easyapi-users/live_cache.rs) · [固定版 Live 服务](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/openai_live.go)

**1090 · 调度通知的消费及分组写入。** Rust 网关选取候选时在 SQLite 读事务内查询当前账号、组绑定、调度状态和时限。0396 增加调度查询索引并接入服务启动后的通知消费。每次轮询分别确认最多 200 条账号及分组通知、释放去重键，清理写入超过十秒的已处理通知。分组新建、编辑、排序、复制及删除在业务事务内发布通知，重复的待处理分组变更合并。默认每秒轮询一次，沿用原配置 `gateway.scheduling.outbox_poll_interval_seconds`。项目交付 3/8，剩余 5（37.5%）；HTTP 匹配 751/759，剩余 8（98.9%）；Docker 验收 0/2，剩余 2（0.0%）。[消费者](../src/accounts/scheduler_outbox.rs) · [固定版消费](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/scheduler_snapshot_service.go) · [固定版分组写入](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/repository/group_repo.go)

**1089 · 账号单建和批建的幂等回执。** 完整权限管理 Key 使用已验证的 Key ID 和当前策略摘要区分回执。管理员会话与旧全局管理 Key 共用操作命名空间，回执仍核对管理员和提交内容。开启严格幂等模式后，完整权限创建必须携带请求键。受限单建继续使用固定版本的独立权限流程。项目交付完成 3/8，剩余 5（37.5%）；HTTP 匹配完成 751/759，剩余 8（98.9%）；Docker 验收完成 0/2，剩余 2（0.0%）。[Rust 账号创建](../src/accounts/create.rs) · [固定版管理端幂等契约](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/handler/admin/idempotency_helper.go)

**1088 · 账号文件导入与提交后的处理。** 普通导入与单个新建共用默认分组选择和绑定逻辑。账号记录、调度通知、组绑定和导入回执在一个事务内写入。按来源恢复的组通知使用旧绑定的优先级顺序，单独补回 Spark 影子时只为新恢复的子账号发布通知。旧回执重放直接返回。普通导入的隐私设置和 Grok 额度探测在事务提交后调度；开始提交后，HTTP 客户端断开仍可完成任务分发。上游后台调用采用尽力执行语义。调度通知的消费与缓存同步仍待接入。本阶段新增 HTTP 路径为 0，项目交付 3/8、HTTP 匹配 751/759、Docker 验收 0/2。[文件导入](../src/accounts/import.rs) · [固定版账号仓储](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/repository/account_repo.go) · [固定版账号服务](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/admin_account.go)

**1087 · 文件新建与按来源恢复的账号配置。** 固定版文件导入调用账号新建服务。Rust 普通导入现复用创建时的保护初始化和日、周额度窗口规则。按来源迁移走恢复路径，包括旧库批量编辑留下的有符号调度数值与 Grok OAuth 的零并发。原始提交仍用于幂等和来源校验。指定策略的应用入口以及专用策略初始化仍待完成。项目交付 3/8，HTTP 匹配 751/759，重构后 Docker 验收 0/2。[固定版导入](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/handler/admin/account_data.go) · [固定版新建服务](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/admin_account.go) · [固定版账号存储](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/repository/account_repo.go) CRS 同步在逐账号事务内读取本地保护配置，新建账号按服务端规则初始化，更新时保留已确认的保护设置，并使保护标记中的并发上限与账号上限一致。[固定版仓储更新](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/repository/account_protection.go)

**1086 · 迁入钱包的管理员调账。** 已接入同一来源快照的旧调账回执、用户期初赠金和冻结分配核对。旧成功请求重放，处理中或冷却期的请求返回 409。冷却结束后，接管标记、余额、流水、适用的返利和本地回执在同一事务提交。已接管但丢失有效本地回执时返回 503。调账遵循部署的幂等键强制开关及回执有效期。项目交付 3/8，HTTP 匹配 751/759，Docker 验收 0/2；功能测试待完整重构后执行。[钱包核对](../src/user_directory/balance_write/policy.rs) · [固定版调账入口](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/handler/admin/user_handler.go)

**1085 · 管理员追加充值与推广返利。** 管理设置读写两个缺失字段。已接入原生 SQLite 钱包的充值、阶梯赠金、邀请人冻结返利与请求回执同事务提交。充值按本金计提，支付订单沿用原订单计提基数；两条入口共用邀请人专属比例、累计上限和 168 小时冻结规则。管理员充值产生的返利流水使用空订单号。迁入钱包的管理员调账仍需接管旧接口幂等回执并核对赠金批次。HTTP 匹配沿用 751/759。[管理充值](../src/user_directory/balance_write.rs) · [固定版充值服务](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/admin_user.go)

**1084 · 新用户默认值。** 在同一设置事务中接入 `default_balance`、`default_subscriptions` 和 `default_user_level_rule_ids`。余额以八位定点保存，订阅复用分组类型、重复及有效期校验，等级复用现有默认规则切换逻辑。SQLite 0394 将管理员保存的默认值应用于后续的建号策略；迁入用户的历史余额及源策略记录继续可供核对。分认证来源的注册授权仍按其原优先级处理。HTTP 匹配沿用 751/759，原页完整保存待 Docker 验收。[设置处理](../src/settings/creation_policy.rs) · [固定版更新契约](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/handler/admin/setting_handler_update.go)

**1083 · 管理员开启 TOTP。** 管理设置 GET 和 PUT 返回只读字段 `totp_encryption_key_configured`。关闭转为开启时依据部署配置检查；迁入或已有站点在开启状态下可以保存原值或关闭。用户因子继续由 EasyApi 持久根密钥派生的专用密钥保护。本项复用现有接口，计数见上表。[Rust 实现](../src/settings/repo.rs) · [固定版设置处理](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/handler/admin/setting_handler_update.go)

**1082 · 迁入后的二次验证。** 全局 TOTP、敏感操作二次验证和用户已绑定因子分别处理。用户管理验证器时按角色和当前邮箱验证策略选择凭据，落库前复查策略及当前会话。发码复用既有验证邮件队列。已修复 1081 中审计保留期与会话绑定暂存记录的读取次序；顺序错误会导致候选构建校验失败。复用原页面和接口，HTTP 匹配仍为 751/759。待对齐原设置页对 TOTP 加密密钥配置状态的读写条件。[固定版验证器服务](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/totp_service.go) · [候选库安全设置](../src/bin/easyapi-users/security_settings.rs)

**1081 · 安全设置 / 会话 IP 与 User-Agent 绑定。** 原设置字段已接入 Rust 的签发、用户和管理员面板鉴权、浏览器 WebSocket、可选登录的模型广场以及刷新轮换。登录按原规则从请求取可信客户端 IP，规范化 User-Agent 后签发可选摘要。启用绑定且指纹变化时，撤销该会话；面板请求另写安全审计。旧会话首次刷新时补齐绑定。复用现有接口，HTTP 方法与路径匹配仍为 751/759。[请求校验](../src/auth/session_network.rs) · [会话轮换](../src/auth/repo.rs) · [固定版中间件](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/server/middleware/session_binding.go)

**1080 · 用户面板会话活跃时间。** 已在用户面板限流前、模型广场公开限流后接入活跃记录。写事务内复查用户和会话，对迁入的带时区时间按实际时刻比较，距上次满十分钟才更新。管理员专用路由使用固定版的独立鉴权规则。原安全设置中的可选会话 IP/UA 绑定仍待实现，后续需覆盖登录签发、刷新、撤销、审计与旧会话兼容。沿用 751/759 的 HTTP 方法与路径统计。[活跃记录](../src/auth/activity.rs) · [固定版用户鉴权](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/server/middleware/jwt_auth.go) · [固定版管理鉴权](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/server/middleware/admin_auth.go)

**1079 · Live 历史结算对账。** 迁移预检和候选构建对唯一匹配的通话对比建会快照中的账号倍率与用量行实际保存的倍率，按原 PostgreSQL 的四位小数舍入规则核对，保留零倍率。配对缓存进一步区分当前表独有、归档表独有、两表指纹一致和冲突的扣款键。历史分组配置省略 Live 开关或单价时，按默认关闭和未定价核对。成功建会、控制通道和新会话结算仍待开发。HTTP 方法与路径匹配沿用 751/759。[迁移核对](../src/bin/easyapi-users/live_cache.rs) · [上游结算服务](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/openai_live.go)

**1078 · 管理 Key 创建上游账号。** 已在单个创建的写事务内复查管理 Key、管理员确认记录、目标平台和账号类型，并逐个核对目标分组及请求字段。受限请求必须显式传入 group_ids，支持 API Key、接入地址、身份资料、模型映射、代理选择、倍率、调度和 OpenAI OAuth 连接选项。按固定版分流，受限单次提交独立建号，只返回 ID 和状态；完整权限单个及批量创建沿用原幂等回执。受限 OAuth 令牌字段及其建号后隐私任务仍待接入。复用两个既有接口，方法与路径匹配仍为 751/759。[受限创建](../src/accounts/create/scoped.rs) · [原版受限处理器](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/handler/admin/custom_admin_key_accounts.go)

**1077 · 账号管理 / 请求完整性设置。** 单个及批量新建、复制、普通编辑和备份导入使用相同的模式校验。提交完整 extra 时按该对象设置或清除显式模式，省略整个 extra 时保留保存值。原生 Responses 转发在仅观察模式记录无效出站 JSON，严格模式返回错误。已核对固定版“应用策略”只读取查询参数 mode；恢复原生基线使用显式确认的关闭入口。专用策略应用仍待完成，HTTP 方法与路径匹配仍为 751/759。[账号写入](../src/accounts/edit.rs) · [固定版完整性规则](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/account_request_integrity.go)

**1076 · Live / 切换时的计费归属。** 迁移预检和候选库构建读取配对快照时，从旧 Redis 会话的建会计费快照提取实际计费分组、订阅 ID 和钱包／订阅类型。仅对已唯一匹配用户、个人 Key、上游账号与会话的旧用量比较这三项。此项按迁移工具计入实施记录，HTTP 路由匹配仍为 751/759。成功建会、控制通道与新会话结算待开发。[对账实现](../src/bin/easyapi-users/live_cache.rs) · [固定版建会及结算](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/openai_live.go)

**1075 · 账号管理 / 批量删除与清除错误。** 两个既有批量入口接入完整权限管理 Key。每个删除事务覆盖一个根账号及其 Spark 子账号；清除错误按输入逐项提交。每次写入都在事务内复查 Key、当前权限和管理员确认记录。账号操作失败时记录该项结果，授权被撤销时终止后续写入。HTTP 方法与路径匹配仍为 751/759。[批量归档](../src/accounts/archive.rs) · [批量恢复](../src/accounts/batch_reset.rs) · [固定版处理器](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/handler/admin/account_handler.go)

**1074 · 账号管理 / 获取可用模型。** 原模型选择器的 GET 入口接入管理 Key。使用与账号列表相同的读取规则，要求平台、账号类型、分组三者在同一规则内匹配。OpenAI 需要等待上游目录时先释放数据库事务，返回前重新核对当前 Key 和分组。复用已有 HTTP 入口，仍匹配 751/759。[模型目录](../src/accounts/models.rs) · [固定版权限目录](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/pkg/adminaccess/catalog.go)

**1073 · 单账号删除与清除错误。** 两个既有接口分别按 `accounts.delete` 和 `accounts.recover` 授权，在同一写事务中复查管理 Key、平台、账号类型、当前分组及父子关系，再执行归档或恢复。共享账号可由其中一个匹配分组授权删除，操作影响整个账号。受限响应仅含 ID 与状态。HTTP 方法与路径数沿用 751/759。[资源授权](../src/accounts/edit/scoped.rs) · [归档](../src/accounts/archive.rs) · [固定版服务](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/custom_admin_key_accounts.go)

**1072 · 受限账号编辑 / 代理选择与身份资料。** 原账号 PUT 和已授权的批量入口识别 `proxy_id`、`proxy_mode` 和旧 `random_proxy` 字段。随机和最少绑定模式仅从启用且未过期的代理中选择，查询和账号写入在同一个 SQLite 写事务内。受限身份字段按 `accounts.credentials` 授权，可与独立授权的代理设置或模型映射一起提交。原 Codex 导入复用相同的代理选择。受限 Key 的上游接入地址与密钥、令牌轮换仍待接入。HTTP 统计沿用原分母及已匹配数。[代理选择](../src/accounts/proxy_selection.rs) · [字段权限](../src/accounts/edit/scoped.rs) · [固定版契约](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/custom_admin_key_proxy_selection.go)

**1071 · 受限管理 Key / 模型映射和账号字段。** 单账号 PUT 和批量 POST 接入逐字段授权，支持模型映射、名称与备注、状态与调度、有效期、倍率和账号分组。批量模型写入入口要求明确列出 1 至 100 个 ID，各账号在自己的写事务中验证当前分组、类型、平台和字段权限。按原顺序去重后逐项返回结果。受限 Key 写入网络配置和凭证中的其他字段仍待接入。[账号写入](../src/accounts/edit/scoped.rs) · [批量入口](../src/accounts/bulk_update.rs) · [固定版服务](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/custom_admin_key_accounts.go)

**1070 · 管理密钥 / 账号调度与批量编辑。** 原调度开关可由具备 `accounts.status` 且范围匹配的 Key 操作，受限返回只含账号 ID 和状态；影子账号及有关联子账号的母账号须由完整管理员操作。完整权限 Key 的批量编辑共用原管理员实现，逐账号改分组时重新核验写权限。受限 Key 批量修改模型映射仍待接入。沿用已有 HTTP 方法与路径。[调度写入](../src/accounts/schedulable.rs) · [批量更新](../src/accounts/bulk_update.rs) · [固定版服务](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/custom_admin_key_accounts.go)

**1069 · 新建与复制账号的通用并发保护。** 单个和批量新建按固定版排除表单中的旧保护快照和种子。适用通用保护的账号按本次并发创建服务端快照，正值照录，非正值采用 16。复制账号按来源当前并发创建独立快照，并保持暂停调度。专用 OAuth 策略和 Live 仍待完成。沿用已有 HTTP 入口。[新建](../src/accounts/create.rs) · [复制](../src/accounts/duplicate.rs) · [固定版账号保护](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/account_protection.go)

**1068 · 管理 API 切换分组平台及 Live 历史用量核对。** 固定版管理员 PUT 支持更新平台。Rust 在同一事务里按目标平台处理 Live 开关、模型清单及回退分组，渠道计费下次读取时从分组表取得当前平台。原 Vue 编辑弹窗的平台按钮为禁用。候选库报告增加 Live 时长对账。没有新增 HTTP 入口，路由匹配仍为 751/759。成功建会、控制通道和新会话结算仍待实现。[分组编辑](../src/groups/update.rs) · [固定版分组服务](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/admin_group.go)

**1067 · 编辑迁入账号的并发与保护设置。** 单账号保存按数据库中最新的保护开关和策略计算并发，并同步历史标记。旧表单带回的受管字段不再妨碍更新备注等普通字段。候选库报告另列账号引用旧 TLS 模板的数量。沿用既有入口，HTTP 方法与路径匹配仍为 751/759。[账号编辑](../src/accounts/edit.rs) · [固定版并发规则](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/account_protection.go)

**1066 · 账号管理 / 单账号保护预览。** 原面板初始化和手动预览已接入管理员 GET。按账号类型、父子关系及固定或随机代理返回适用原因，列出切回原生基线的差异。专用策略可以查看已保存的配置，当前服务尚不能应用。配置的非标准 TLS 显示为未验证。HTTP 匹配由 750 增至 751，分母仍为 759。[接口](../src/accounts/protection/preview.rs) · [固定版预览](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/account_anti_degrade.go)

**1065 · 账号管理 / 保护设置与回退。** 按固定版策略目录、Vue 客户端及 Go handler 对齐五个方法与路径。管理员可读取八项策略，启停通用并发保护，逐账号批量启用，确认后恢复该账号保存的配置，并对 OpenAI 账号保存完整性模式。原生 Responses API Key 的 HTTP 和 WebSocket 在出站前比较请求字段，严格模式发现语义变化时拒绝转发。专用 OAuth 策略的启用及完整性规范化仍待实现，策略预览和应用两个入口待接。HTTP 匹配由 745 增至 750，总数仍为 759。Live 控制通道依赖有效建会、来源身份核对和会话结算，本轮继续列为未完成。[管理入口](../src/accounts/protection.rs) · [原客户端](../frontend/src/api/admin/accountProtection.ts) · [出站比较](../src/personal_keys/gateway/responses_ws/integrity.rs)

**1064 · 管理 / TLS 指纹模板。** 原列表、详情、新建、局部编辑和删除已接入 SQLite。历史候选库构建同步迁入原模板及 UUID。沿用 759 项分母，本次按源码新增 5 项匹配，从 740 增至 745；出站连接应用模板仍待实现。Docker 验收将复核完整路由表并从原界面操作。[Rust 入口](../src/accounts/tls_profiles.rs) · [原前端客户端](../frontend/src/api/admin/tlsFingerprintProfile.ts)

**1063 · 账号迁移 / 父子绑定。** SQLite 0391 保存按旧库来源与父子 UUID 加密的 Spark 配置。显式恢复时，父子绑定、分组和代理在同一账号导入事务内提交，重跑会核对目标父子关系、绑定回执及导入行号。此项沿用现有导入与预检入口，HTTP 匹配仍为 740/759。功能验证待全量重构后在 Docker 执行。[候选库采集](../src/bin/easyapi-users/linked_shadows.rs) · [导入工具](../scripts/import-account-backup.py)

**1062 · Live 控制通道 / 切换时的会话与用量对账。** `check-history` 和 `build-candidate` 接入配对快照核对。按 Redis 会话状态统计来源 PostgreSQL 中的用量匹配、缺失、归属不符和多行，再按同一用户 Key 与请求标识查找当前及归档计费幂等记录。结果写入候选报告。此项覆盖旧会话交接，两个控制通道 GET、成功建会及新会话结算仍待实现。HTTP 匹配仍为 740/759。[迁移核对](../src/bin/easyapi-users/live_cache.rs) · [固定版结算顺序](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/openai_live.go)

**1061 · 迁移账号 / 校验重跑指向的目标。** 对已绑定的来源，预检和正式重跑从 SQLite 重新读取目标账号、导入批次和行号，与持久绑定回执核对。仍有效的短期回执须与持久回执一致。冲突中止当前事务，保留待对账的记录。[绑定与重放](../src/accounts/import.rs)

**1060 · 账号管理 / 导入的确认与重跑。** 原账号数据 POST 按部署的 `idempotency.observe_only` 决定是否要求显式幂等键，新回执按 `default_ttl_seconds` 到期。默认模式沿用 Rust 已有的按导入内容重试；严格模式的导入窗口在收到缺键错误后，为当前文件选择生成随机键。ZIP 工具按来源库和账号 UUID 构造固定键。前端只调整请求处理，未增加页面或控件。固定 HTTP 方法与路径数沿用 1058。[导入事务](../src/accounts/import.rs) · [固定版协调器](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/idempotency.go)

**1059 · 备份恢复 / 待完成的身份验证。** 备份副本和恢复候选库清理第三方待完成登录及注册、通知邮箱验证码，避免恢复后再次接受备份时有效的一次性证明。复用现有 WAL 快照恢复场景，源码路径计数沿用 1058。[备份实现](../src/backup.rs)

**1058 · 安装向导 / 可选的旧服务连接检查。** 通过 `setup-diagnostics` 构建接入两个原 POST 地址。部署者分别配置目标主机和端口，安装前可用原请求字段验证已有 PostgreSQL 库或 Redis 逻辑库。SQLite 仍是主存储。跨配置源码匹配从 738 增至 740；默认构建本批新增 0 个路径。Docker 验收时分别盘点两种构建并验证实际连接。[接口实现](../src/setup/diagnostics.rs) · [固定版契约](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/setup/handler.go)

**1056–1057 · 管理看板快照、图表与排行榜。** 两个快照入口按角色、日期、时区、筛选项和所选图表复用 30 秒结果。快照与独立图表共用趋势、模型、分组及用户趋势的查询结果。相同查询在取得 SQLite 连接前协调并发加载；返回缓存或 304 前均复核权限及历史来源。用户消费排行按固定版本使用 5 分钟缓存。沿用既有路径，覆盖数仍为 738/759。[快照读取](../src/usage_history/admin/dashboard.rs) · [固定上游契约](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/handler/admin/dashboard_snapshot_v2_handler.go)

**1055 · 管理用量 / 按个人 Key 查找所属用户。** 两个用户选择器复用原授权和角色范围。账号资料匹配时直接返回展示字段；其余候选在读取事务中按所属用户和 Key ID 解密比对，合并后按邮箱排序，最多返回 30 位用户。新增 SQLite 0390 排序索引。固定 HTTP 匹配数仍为 738/759。[用户选择器](../src/usage_history/admin/repo.rs) · [固定上游用户筛选](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/repository/user_repo.go)

**1053–1054 · 管理用量统计与筛选。** 两个统计入口共用 30 秒有界缓存，按实际日期范围、角色、用户、账号、Key、组、模型和计费等有效筛选区分结果。同一查询的并发读取在开启数据库事务前排队。手动刷新直接读取当前汇总，保留其他读取者已有的缓存。管理员用量页的详情、图表和选择器支持完整权限管理 Key。既有路径计数为 738/759。[统计入口](../src/usage_history/admin/stats_cache.rs) · [固定版统计契约](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/handler/admin/usage_handler.go)

**1051–1052 · 旧平台用户暂存前预检。** 可指定来源 UUID，在只读目标上核对用户、活跃邮箱、暂存密文和来源快照缺行。正式暂存自行重查当前数据。Docker 阶段在既有迁移恢复流程内核对预检与实际写入。项目交付仍为 3/8，HTTP 方法与路径仍为 738/759，Docker 验收仍为 0/2。[预检入口](../src/bin/easyapi-users/main.rs) · [暂存逻辑](../src/bin/easyapi-users/stage.rs)

**1049–1050 · 首次安装与管理员创建。** 可执行程序在同一监听地址先提供安装向导、静态页面和健康检查。安装事务提交后进入业务服务，并启动定时任务。同库另一进程完成安装时也能切换。已有平台用户（含软删除用户）时只补安装标记，保留用户、权限及非原生调度策略。空库首次管理员并发额度在普通模式为 5，在简单模式为 30。支持原部署开关 `SKIP_SETUP`。SQLite 两步向导沿用既定存储适配。固定版的 `/setup/test-db`、`/setup/test-redis` 仍在未匹配项中，本批覆盖数为 738/759。[启动流程](../src/main.rs) · [安装事务](../src/store.rs) · [固定上游入口](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/cmd/server/main.go)

**1047–1048 · 旧 Go 账号导入回执跨版本重试。** 从同一份 PostgreSQL 快照清点有效回执，迁入 SQLite 0389，并核对来源、行数和逐行字段。原账号导入入口按操作者、方法、路径及固定版 JSON 字段顺序匹配请求。命中旧成功回执时返回脱敏结果；正在处理及退避中的请求返回 409。允许重试的旧失败回执与新导入在同一事务中转为成功。此批复用原入口，HTTP 范围仍为 738/759。交付和验收数量见上表。[快照迁移](../src/bin/easyapi-users/account_import_replays.rs) · [运行时回执](../src/accounts/import/legacy.rs) · [固定版数据结构](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/handler/admin/account_data.go)

**1045–1046 · 管理 Key 的备份权限与导入重试。** 对齐固定上游的账号及代理数据入口。两把完整权限管理 Key 即使属于同一管理员，也各自保存账号导入回执；当前 Key 的权限在数据库事务内重查。同一 Key 重试已完成的导入会返回重放响应头。预检继续回滚。备份操作的审计只记录操作信息和结果。待补旧 Go 导入回执的迁移与跨版本重试。该批复用原路由，源码覆盖仍为 738/759。[账号导入](../src/accounts/import.rs) · [固定上游回执规则](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/handler/admin/idempotency_helper.go)

**1043–1044 · 迁移前核对个人 Key 与上游账号。** `check-keys` 和 `stage-keys` 对所属用户、主分组和有序分组使用相同的来源校验。账号 ZIP 新增逐账号目标预检，在真实候选库事务中经过来源绑定、分组恢复、代理及回执写入后回滚。SQLite 0388 用来源 ID 对齐平台、类型及父账号关系。该预检是迁移工具的扩展入口，固定上游 HTTP 覆盖仍为 738/759。待 Docker 验证回滚、预检后正式导入、重跑和恢复。[账号导入](../src/accounts/import.rs) · [个人 Key 预检](../src/bin/easyapi-users/key_stage.rs)

**1041–1042 · 系统设置 / Codex 版本与出站诊断。** 原设置接口支持手填版本和自动同步开关。模型清单与诊断共用手填、已同步、内置版本的优先级。后台每六小时查询公开的稳定版发布记录，写入前重查开关和已有版本。诊断显示模型清单使用的 EasyApi 标识及进程连接配置。普通推理转发的版本协商仍待核对。SQLite 0387 及旧设置的迁移恢复待 Docker 验收。[设置与诊断](../src/settings/codex_versions.rs) · [版本同步](../src/settings/codex_versions/sync.rs)

**1039–1040 · OpenAI Live 建会准入与分组迁移核对。** 接入固定上游两个 POST。两条路径接受 JSON 或 multipart 的 SDP 和会话，执行原 Key 与分组开关检查、模型转发、停用模型校验、内容审核、计费资格及即时用户并发检查。准入后返回当前环境的设备证明不可用原因。Linux Docker 对应上游的平台限制。当前 Rust 服务尚未实现可用证明下的成功建会、Sideband、会话租约及按时长结算。候选库增加旧 OpenAI 分组开关及每分钟价格的逐组对账。源码路由增加 2 项；完整 Live 功能仍在开发中。[创建入口](../src/personal_keys/gateway/live.rs) · [上游处理器](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/handler/openai_live.go)

**1037–1038 · Antigravity OAuth Messages 的账号积分。** 对照固定版的积分预检和免费配额分类，账号显式开启超量积分后，可在模型免费额度冷却时首发积分请求。普通请求只有收到完整的免费配额耗尽 429 才可在同一账号追加一次积分请求。每次使用积分前，以原 Key 在数据库事务内重查准入、分组、原账号、模型和超量设置；派发复用请求 ID、预留和 RPM。明确积分耗尽时设置五小时冷却，模型容量不足或付费结果不确定时保留各自的处理语义。HTTP 路由增量 0，功能与账务运行结果待 Docker 验收。[积分派发](../src/personal_keys/gateway/messages/antigravity/credits.rs) · [账号状态](../src/accounts/dispatch/gemini/credits.rs)

**1035–1036 · Antigravity OAuth Messages 图片输出和账单。** 同步及流式响应按上游内容顺序将内嵌图片转换为 Markdown 图片，沿用响应大小和敏感数据检查。计量从候选输出的 IMAGE 明细读取；图片 token 与总输出分别受本次预留上限约束。用户的 token 计费按剩余正文和图片分别计算。目录缺少独立图片费率时沿用有效输出费率，渠道配置缺少图片价时取零，回执冻结费率。账号自定义规则独立计算账号统计费。SQLite 0386 持久化图片计量并更新汇总视图，普通 Messages 的输入输出校验沿用原契约。新增 HTTP 方法与路径 0 项，累计 735/759。Docker 仍待功能和恢复验收。[响应](../src/personal_keys/gateway/messages/antigravity.rs) · [价格](../src/personal_keys/gateway/tariff/group.rs) · [迁移](../migrations/0386_antigravity_image_output.sql)

**1033–1034 · Antigravity OAuth 的内置搜索及多轮输入。** 已按固定版把搜索工具的类型和名称别名映射为一次 Google Search 声明；与函数混用时发送两种声明及服务端工具调用开关。普通和专用 Messages 路由在首次选号、续签与重选时沿用同一请求模式。搜索走 Flash，按 Flash 的思考预算计算预留及发送上限，保留按渠道设置使用的映射模型及供应商实际返回的模型。选号读取搜索目标与共享冷却，搜索 429 按搜索目标记录。支持正文中的系统文本、原缓存提示及无 schema 的普通函数声明；系统消息按出现顺序追加到顶层系统文本后。已有会话标识优先，未提供时按固定版从用户消息派生。缺失真实签名的历史思考块按普通文本发送，同时关闭该次上游思考预算。新增方法与路径 0 项，累计 735/759。图片输出计费、积分回退及其他模块行为仍待接入。[请求转换](../src/personal_keys/gateway/messages/antigravity/request.rs) · [选号与搜索冷却](../src/accounts/dispatch/gemini.rs) · [计费预留](../src/personal_keys/gateway/messages.rs)

**1031–1032 · Antigravity OAuth 流式 Messages 与空响应重选。** 专用和通用 Messages 入口支持把上游 SSE 增量转换为原客户端的文本、思考、签名和工具参数。同步与流式均可显示上游已提供的搜索词及来源。客户端断开后限时读取计量，正常结束帧在结算成功后发送。同步和流式的干净空响应可走同账号重试和受配置限制的换号；已发送流式事件、读错误和计量不全均有独立处理。续签后重新检查权限和分组，沿用原请求的 RPM 计数。新增方法与路径 0 项，HTTP 匹配仍为 735/759。内置搜索请求、图片输出计费、积分回退、OpenAI Live 及其他模块行为仍待完成。[流式转换](../src/personal_keys/gateway/messages/antigravity/streaming.rs) · [重试选号](../src/personal_keys/gateway/count/antigravity.rs)

**1029–1030 · Antigravity OAuth 同步工具调用、图片输入与按需续签。** Messages 支持普通及嵌套 custom 工具声明，沿用 Gemini 的 schema 清理和展开限制。多轮结果按调用 ID 关联名称，Claude 模型按原顺序接收函数结果，再接收结果中的内嵌媒体。上游函数调用转换为带 ID 和参数的 `tool_use`，停止原因取 `tool_use`。显式与自适应思考按所选模型计算上游预算，并用同一有效输出上限预留额度。对于已配置项目的账号，访问令牌缺失或临期时可用原 refresh token 续签。请求最多等待 8 秒，重新鉴权和选号后才创建付费回执。现有流式及内置搜索请求仍按账号能力选择。新增方法与路径 0 项，累计源码匹配 735/759。待完成 OAuth 客户端流式响应、内置工具、积分回退及失败冷却等行为。[请求转换](../src/personal_keys/gateway/messages/antigravity/request.rs) · [响应聚合](../src/personal_keys/gateway/messages/antigravity.rs) · [刷新与重新调度](../src/personal_keys/gateway/count.rs)

**1028 · Antigravity OAuth 同步文本 Messages。** 专用入口和解析到该平台的通用入口可选择具有项目 ID、有效访问令牌和可用模型额度的 OAuth 账号。支持多轮文本、系统提示词、三个采样参数、上游模型映射及现有 Messages 计费。上游使用项目级 SSE，聚合时分别保留正文、思考、签名、模型声明和最终用量。未接入流式客户端、工具、图片、按需续签及积分回退。这些请求仍按已有账号能力选路。SQLite 升至 0385。HTTP 源码匹配仍为 735/759，行为待 Docker 验收。[请求与响应转换](../src/personal_keys/gateway/messages/antigravity.rs) · [账号调度](../src/accounts/dispatch/gemini.rs)

**1026–1027 · Live 分组管理与旧用量对账。** 固定版中完整权限的自定义管理 Key 可查询 Live 环境，创建、复制、排序和删除分组。Rust 在原入口重查权限，复制回执按 Key 及策略隔离。SQLite 0384 支持从旧库恢复复制操作的结果。迁移工具对旧 Live 用量按记录 ID 核对归属、模型、入口、通话时长和费用。沿用已登记的 HTTP 路由，Live 创建会话、控制通道与新会话结算仍待实现。[分组处理](../src/groups/admin.rs) · [Live 对账](../src/bin/easyapi-users/archive/live.rs)

**1025 · 账号管理的 CRS 确认同步。** 接入 `POST /api/v1/admin/accounts/sync/crs`。按已知来源 ID 更新已有账号，按选择列表新增账号。来源或本地映射重复时逐行报错。四类账号分别转换凭据、并发与计费设置，代理和账号使用同一保存点写入。整批提交后对 OAuth 账号尝试刷新，刷新前重新检查账号版本和操作者权限。Docker 阶段核对部分失败、重跑和原弹窗回执。[同步入口](../src/accounts/crs/sync.rs) · [存储](../src/accounts/crs/write.rs)

**1024 · 账号管理的 CRS 同步预览。** 原同步弹窗可向 Rust 提交来源地址和登录信息。服务使用独立的 CRS 主机白名单读取导出，按现有账号的 CRS ID 返回四类账号的新增和已存在列表。实际执行同步、选择新增项及更新既有账号仍待实施。[预览入口](../src/accounts/crs.rs) · [来源请求](../src/accounts/crs/remote.rs)

**1023 · Antigravity Messages 自定义上游账号。** 开启付费 Messages 后，专用入口以及通用入口解析到 Antigravity 的请求可使用已导入的 `upstream` 账号转发。准入、账号并发、同步响应和 SSE 沿用 Messages 的计量流程，平台限额及渠道定价按 Antigravity 处理。已知计费模型和请求选项沿用现有 Messages 校验。其他账号类型、更多协议选项及实际扣费仍待完成或验证。[选路](../src/personal_keys/gateway/count/antigravity.rs) · [转发与计费](../src/personal_keys/gateway/messages.rs)

**1021–1022 · Grok 登录方式、身份修复权限和 Antigravity 计数。** 新增管理员 GET `/api/v1/admin/grok/oauth/capabilities`。账号页读取部署开关；密码授权提交仍待实现。按固定版管理 Key 权限表，完整权限 Key 也可调用 1020 的身份修复入口。两个已有的通用 Anthropic 计数入口现在支持 Antigravity 分组和解析到该平台的复合目标。选择账号前在当前鉴权事务内复核目标；选中后返回固定版 404，余额不足和无账号分别保留各自的错误。项目交付 3/8，Docker 验收 0/2。[配置](../src/gemini_config.rs) · [账号入口](../src/accounts/refresh/grok/sanity.rs) · [计数选路](../src/personal_keys/gateway/count/antigravity.rs)

**1020 · 管理员绑定用户登录身份。** 新增 `POST /api/v1/admin/users/{id}/auth-identities`。邮箱、OIDC、微信和钉钉的绑定使用原登录与个人资料读取的归属索引。同一事务更新身份与可选渠道；发现其他用户占用时返回 409，撤销整笔更新。SQLite 0382 增加旧邮箱身份原文、三种渠道的加密记录和来源对账。前端沿用原 API 客户端。此项为源码匹配新增一个 POST；四种身份的实际登录和迁移恢复待 Docker 验收。[绑定实现](../src/auth/admin_binding.rs) · [迁移](../migrations/0382_admin_identity_bindings.sql)

**1019 · 图片工作台的异步任务重试。** 两种前缀下的十个入口已在 0847–0848 计入。对象存储关闭后，原用户使用原 Key 仍可恢复失败或取消的任务；有已保留的请求时复用原文，缺失时接受显式替换。重试沿用任务 ID，后台执行时重新检查原 Key 和图片权限。异步 JSON 提交优先检查流式标志；请求对象上传失败时限时清理本次对象。上述行为纳入 Docker 验收。当前剩余开发包括 Antigravity Messages、实时会话、已注册接口行为及两类旧数据导入的兼容核对。[重试](../src/personal_keys/gateway/images/tasks.rs) · [后台执行](../src/personal_keys/gateway/images/tasks/worker.rs)

**1017–1018 · TypeSafe 原生调用与 Antigravity 的 Anthropic 计数入口。** 新增两个 POST。System One 校验问题、审核扩展文本，按分组和模型选择 TypeSafe API Key，保留原始 JSON 并按上游计量结算。Antigravity 专用计数路径执行 Key 鉴权、分组模型转发、余额或订阅检查和选号；固定版选中该平台的账号后返回 404。两条路径的运行行为待 Docker 验收。剩余开发包含 Antigravity Messages、异步图片任务、实时会话，以及已注册接口的兼容性和两类旧数据导入。[System One](../src/personal_keys/gateway/responses_ws/http/systemone.rs) · [Antigravity 计数](../src/personal_keys/gateway/count/antigravity.rs)

**1016 · TypeSafe 分组的协议检查。** 固定上游在四种文本入口解析目标平台后拒绝 TypeSafe。Rust 的 Messages、count_tokens、Chat Completions 和 Responses 现在会对 TypeSafe 目标返回带原生调用路径的 404；分组模型转发、显式组合规则和多分组模型检测参与判断。运维记录将该拒绝计为本地业务限制。Responses 子路径按照完整入站路径选择协议。管理员连接测试沿用原生请求，对 JSON 转义的凭据回显也执行预览脱敏。下一步接入原生 `POST /v1/systemone` 的请求校验、内容审核、选号、转发、回执和结算。当前 HTTP 统计沿用上表。[分组判定](../src/personal_keys/gateway/count/routing.rs) · [固定上游](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/handler/gateway_systemone.go)

**1014–1015 · 账号迁移的代理核对与通用客户端入口。** 绑定来源的导入在事务内核对已有代理的端点、凭据、名称、状态、到期和备用配置。任何单行代理错误或降级提示均中止本次账号绑定，历史回执中已有的导入警告在重跑时返回冲突。新增已安装服务的 `POST /api/event_logging/batch`，按固定上游忽略请求正文并返回空的 200 响应。该入口在源码盘点中增加一项。代理修改沿用已有 HTTP 入口。[账号导入](../src/accounts/import.rs) · [通用路由](../src/lib.rs) · [固定上游契约](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/server/routes/common.go)

**1012–1013 · 单账号 503 与可选上游积分。** 对照固定提交的 `IsSingleAntigravityAccountGroup`、`handleSingleAccountRetryInPlace` 和 `antigravity_credits_overages.go`。按原授权分组中的可调度账号数识别单账号，在 503 选号耗尽后沿用原地重试模式。单账号的结构化模型配额 503 最多追加三次，长等待每次上限 15 秒、合计 30 秒，短等待只追加一次。容量不足沿用独立预算。积分请求由账号配置中的布尔值 `allow_overages` 控制；在模型普通配额冷却或明确免费配额耗尽时使用供应商的 GOOGLE_ONE_AI 计费类型，发出前重读账号开关。时间戳与账号凭据仍分开处理。开启积分时保留带有明确原因的停调记录，供管理员规则继续约束调度。运行时计费和恢复待 Docker。 [账号选择](../src/accounts/dispatch/gemini.rs) · [退避](../src/accounts/dispatch/gemini/quota_limits.rs) · [积分派发](../src/accounts/dispatch/gemini/credits.rs)

**1010–1011 · Gemini 原生调用的限流与容量恢复。** 固定提交 `385a7400` 的 `GetFallbackModel` 只定义 Anthropic 与 OpenAI。Antigravity 模型不存在时沿用原 404 处理，全局回退开关不会引发备用模型请求。Rust 已区分 Google RPC 的模型配额与共享容量不足。短配额等待一次，长配额或重试后仍受限时事务写入模型冷却。容量不足按模型限时重试并短暂抑制重复重试。已明确拒绝的调用在取消后释放计费预留。当前仍需补齐单账号分组的 503 处理、可选积分计费以及其余网关协议。[限流与等待](../src/accounts/dispatch/gemini/quota_limits.rs) · [重试](../src/accounts/dispatch/gemini/retry.rs) · [回退设置](../src/settings/model_fallback.rs)

**1008–1009 · Antigravity OAuth 原生 Gemini 生成。** 复用两条已注册 POST，增加思考变体、令牌刷新、项目选择和 prod/daily 目的地选择。同步模式按帧聚合文本和图片，流式读错时发送错误事件；无法确定用量的已派发请求保留回执。图像预留和结算按实际转发模型判定。工具参数与结构化输出支持本地引用展开、组合类型、元组、枚举及约束转写。循环引用、过深或超出展开空间预算时返回 400。上游调用使用 EasyApi 客户端标识。专用重试、冷却与供应商兼容性按后续阶段核对；模型回退的固定版行为见 1010–1011。[派发](../src/accounts/dispatch/gemini/count.rs) · [Schema 规范化](../src/accounts/dispatch/gemini/schema/normalize.rs) · [计量](../src/personal_keys/gateway/gemini_models/billing.rs)

**1007 · Gemini SDK 原生流式生成。** 普通与强制入口均按账号类型派发 `streamGenerateContent`。AI Studio、Vertex 与静态 API Key 按行发送 SSE，项目型 OAuth 解开 Code Assist 的响应封装。请求按当前派发账号记录首个数据帧的延迟。客户端断开后限时读取上游，正常结束按最后的用量及单帧最大图数结算；传输结果不明的回执留作对账。复用已登记的两个 POST。[流式读取](../src/personal_keys/gateway/gemini_models/stream.rs) · [回执](../migrations/0380_gemini_stream.sql)

**1005 · Gemini SDK 同步生成。** 普通入口及 Antigravity 的 API Key 路径接入 `generateContent`。AI Studio 与 Vertex 返回 JSON，项目型 OAuth 聚合上游 SSE，生成与计数分别使用独立的幂等摘要。收到明确拒绝后按账号策略处理；生成已发出且传输结果不明时保留回执供对账。流式原生调用与 Antigravity OAuth 的供应商转发仍在实施。[派发](../src/accounts/dispatch/gemini/count.rs) · [聚合](../src/accounts/dispatch/gemini/collect.rs)

**1006 · 同步生成的用量与结算。** 回执冻结请求尺寸对应的单价和计费规则。按候选响应里的图片数据或文件地址计张，无可数图片时按请求模型或映射模型判定是否按一张计量。显式 token 规则使用供应商用量，按张结算保留图片输出 token 和张数。Vertex 支持多区域的服务账号使用实际请求区域对应的目录 token 价格，显式分组与渠道价格沿用各自规则。两个动作复用已注册的 POST。Docker 验收时逐笔核对钱包或订阅账、账号统计和原用量页。[计量](../src/personal_keys/gateway/gemini_models/billing.rs) · [结算](../src/personal_keys/gateway/settlement.rs) · [迁移](../migrations/0379_gemini_sync_generation.sql)

**1004 · Gemini SDK 多轮会话匹配。** 首次计数成功后，后端在内存中保留会话消息摘要五分钟。客户端追加新轮次且没有命中直接绑定时，按分组、用户与 Key、IP、归一化 User-Agent、平台及渠道映射模型查找最长的完整消息前缀，再按当前权限和账号状态选号。索引最多保留 16,384 条。下一步仍需接入生成响应、流式断连结算与其余网关入口。[摘要索引](../src/personal_keys/gateway/gemini_models/digest.rs) · [选择及结算](../src/personal_keys/gateway/gemini_models/call.rs)

**1003 · Gemini CLI 计数沿用会话账号。** 在固定版识别的临时目录哈希及可选客户端标识出现时，读取分组内一小时有效的账号绑定。调度仍检查账号资格、容量和分组限制。准入与续绑使用同一事务，已有绑定的请求在故障切换后按缓存读取价计入输入。同号重试保留原用量分类。缺少 CLI 标识时，普通 SDK 可按 metadata 会话、显式缓存文本或 Key、IP、归一化 User-Agent 与消息文本匹配同一请求上下文。多轮对话追加消息后的最长摘要前缀匹配、同步及流式生成仍待接入。本批复用两个已计数的 POST。[会话](../src/personal_keys/gateway/gemini_models/session.rs) · [计量](../src/personal_keys/gateway/gemini_models/billing.rs)

**1002 · Gemini SDK 计数、结算与用量历史。** 两个 POST 入口支持 `countTokens`，支持冒号及斜杠动作写法。服务在最终鉴权和选号的事务中预留回执，再访问供应商。以实际 usageMetadata 结算，估算返回值只用于 SDK；简易模式保留历史及已开启的 Key 金额窗口。损坏的用量响应保留在途回执供对账。按账号规则处理重试、耗尽、冷却及错误脱敏。同步生成、流式生成、粘性会话及跨账号缓存计费仍待实现。两个 POST 计入路由匹配，全量后端交付仍在进行中。[入口](../src/personal_keys/gateway/gemini_models/call.rs) · [账务](../src/personal_keys/gateway/gemini_models/billing.rs) · [迁移](../migrations/0377_gemini_count_receipts.sql)

**1001 · Gemini 原生调用的账号调度和计数转发。** 鉴权后按平台、分组、模型映射、渠道、利润门、账号状态、配额及并发选取账号。等待账号槽或刷新 OAuth 后重新鉴权。实现 AI Studio、Vertex 的计数请求和 Antigravity OAuth 本地零值，按固定版处理同账号重试、OAuth 权限范围不足和文本估算；供应商的 usageMetadata 单独解析。下一步将计数接入专用计费回执、进程恢复、历史投影和公开 POST，再接同步与流式生成、跨账号切换和取消。两条 POST 仍计入剩余 34 项。[账号调度](../src/personal_keys/gateway/gemini_models/schedule.rs) · [计数执行](../src/accounts/dispatch/gemini/count.rs) · [重试](../src/accounts/dispatch/gemini/retry.rs)

**1000 · Gemini 原生调用的入站处理。** 已实现普通与 Antigravity 路径的 Key 鉴权、两种动作写法、模型转发、审计和用户槽。等待用户槽后，在新的 SQLite 事务中复核用户、Key、分组、并发上限及转发目标。标准模式复用余额或订阅、平台额度和 RPM 准入；简易模式按部署开关检查 Key 的三个金额窗口。普通模型目录已复用目标解析。原生 POST 的账号调度、供应商响应和计费尚未贯通，两条 POST 均未计入覆盖。下一步先接通 countTokens，按实际选中的账号区分普通转发和 Antigravity OAuth 兼容返回，并将预估数量与计费用量分别处理。[入站](../src/personal_keys/gateway/gemini_models/inbound.rs) · [模型与分组](../src/personal_keys/gateway/gemini_models/target.rs)

**0999 · Gemini 原生调用的上游请求构造。** AI Studio 请求按动作构造模型路径。项目型 OAuth 的计数仍使用 AI Studio，生成使用 Code Assist 的项目封装、CLI 请求头和上游 SSE。Vertex 的项目端点优先选取请求显式引用的缓存区域，Express 使用全局端点。原账号手动及定时连接检查已使用这套代码。公开 POST 的鉴权后调度、响应转换、重试及结算待接入，两条模型调用路由继续计入未完成。接入 countTokens 时，按固定版区分本地构造错误、上游可重试故障耗尽与 OAuth 权限范围不足。后两种可回退到文本估算，返回的 totalTokens 与用于结算的 usage 分别处理。搜索与向量接口共用的风控输入处理已补齐 Gemini 格式图片。[请求构造](../src/accounts/gemini_request.rs) · [Vertex 区域](../src/accounts/vertex.rs) · [内容提取](../src/settings/risk_control/input.rs)

**0998 · 普通 Gemini 模型发现。** 接入 `GET /v1beta/models` 和 `GET /v1beta/models/{model}`。复合分组按 Gemini 端点解析目标。优先使用分组展示清单，然后检查全部可调度 Gemini 账号的模型映射。任一账号未声明清单时，按凭据类型、优先级和上次使用时间选择账号查询 AI Studio。服务端应用分组转发，在指定上游错误下使用固定版的 18 个备用模型。模型生成、流式取消和用量结算仍待重构。[目录处理](../src/personal_keys/gateway/gemini_models/studio.rs) · [账号选择](../src/accounts/gemini_directory.rs)

**0997 · Antigravity 专用网关 → Gemini SDK 模型发现。** 新增列表及详情两个 GET 入口，复用套餐、余额、分组和 IP 鉴权。专用路径使用固定上游的 20 个 Gemini 模型。列表隐藏已转发的源名，详情按精确或最长前缀规则返回目标名；未配置转发的合法名称也可查询。Google 凭据优先级和错误结构仅用于对应网关入口。本批只覆盖模型发现；普通 Gemini 目录的上游查询、模型调用和计费分别跟踪。[SDK 入口](../src/personal_keys/gateway/gemini_models.rs) · [鉴权](../src/personal_keys/gateway/ingress.rs)

**0995–0996 · 账号管理 → Anthropic 浏览器授权。** 新建账号和重新授权弹窗使用的四个 POST 入口已接入。普通 OAuth 与 Setup Token 分别生成完整与仅推理的授权范围，兑换时使用同一短期会话内的 PKCE 验证值。服务端返回原表单需要的令牌、数值型到期时间和可选的组织、账号与邮箱字段。兑换前后复核管理员权限。会话在本进程保存，30 分钟失效；并发兑换同一会话只允许一个在途请求。登录用户记录导入和账号备份导入仍分别走原入口。本批覆盖浏览器授权码方式，Cookie 授权入口仍在剩余范围内。[授权码流程](../src/accounts/anthropic_oauth.rs) · [短期会话](../src/accounts/browser_sessions.rs) · [原账号重新授权](../src/accounts/reauthorize.rs)

**0994 · 系统设置 → Claude Code 版本自动同步。** 现有设置 GET、PUT 和服务启动流程接入原页面的开关。显式启用后按小时读取官方发布信息，首选最新稳定版，失败时从最近 30 条发布中筛选。只在发现较新稳定版时写同步值与时间，写入时再次检查开关和库中当前版本。SQLite 0376 支持从旧站保留开关、已同步版本及上次更新时间。没有新增 HTTP 路径。后续仍需补齐 42 个 HTTP 方法与路径和已有入口的行为缺口，再进行 Docker 验收。[设置读写](../src/settings/claude_versions.rs) · [后台任务](../src/settings/claude_versions/sync.rs) · [数据库升级](../migrations/0376_claude_version_sync.sql)

**0992–0993 · 账号管理 → OpenAI OAuth 邀请。** 接入资格刷新和邀请发送两个 POST。资格由服务端按当前凭据确定活动并计算可用次数，影子账号可使用母账号查询。发送前重新查资格、验证确认与账号权限；上游确认发送后独立刷新并保存快照。两个入口沿用已有 OAuth 和代理处理；Agent Identity 身份链仍待接入。下一步继续处理未覆盖的后端功能。[资格与发送](../src/accounts/openai_quota/referrals/mod.rs) · [上游契约](../src/accounts/openai_quota/referrals/upstream.rs)

**0989–0991 · 管理账号的 Claude 原生重置额度。** 新增查询 GET 和确认兑换 POST，复用原组件、账号中的 OAuth 范围与当前代理。查询按上游时间窗及可用条件投影。兑换分别协调本地账号和上游组织，发送前在同一事务保存确认回执与组织标记。明确报告服务不可用时，其他确认须等待 15 分钟；结果不明时等待 24 小时。相同确认在回执保留期内复用结果。旧库中的在途记录、有效回执及组织状态随候选库迁入。下一批补齐 OpenAI 账号邀请状态刷新与发送，以及 Claude Code 版本自动同步任务。[重置资格](../src/accounts/claude_reset/credits.rs) · [确认与组织状态](../src/accounts/claude_reset/redeem/receipts.rs) · [迁入](../src/bin/easyapi-users/claude_reset.rs)

**0987–0988 · 从 MCP 客户端使用已有管理功能。** POST 处理初始化、工具发现和调用。GET 与 DELETE 先鉴权，再按固定版返回 405 并声明仅支持 POST。工具目录沿用基线的 14 个个人操作和 23 个管理员操作。协议入口和内部操作分别限流，工具仅能调用目录中绑定的方法和路径。下一步补齐账号管理中 Claude 重置额度查询与兑换等缺口。全量完成后在 Docker 核验授权边界、原管理操作与迁入凭证。[协议处理](../src/auth/mcp/transport/rpc.rs) · [权限与分发](../src/auth/mcp/transport/dispatch.rs)

**0984–0986 · MCP 客户端注册、用户同意、令牌及迁移。** 接入公开注册、原授权页预览与决定、授权码交换／刷新及客户端撤销五个 HTTP 方法与路径。注册由签名客户端 ID 保存元数据，只有用户同意才创建授权记录。兑换校验当前用户状态、凭据版本、角色、资源和 PKCE；已用授权码或刷新凭证重放会在同一写事务中撤销整项授权。候选库迁入旧签名密钥、授权码与凭证摘要，并保留消费及撤销状态。下一步接入 MCP 传输层，按用户和管理员、只读和可写权限过滤固定上游的 37 个管理工具（14 个用户工具、23 个管理员工具），并对接实际管理请求。[授权端点](../src/auth/mcp/mod.rs) · [迁入与对账](../src/bin/easyapi-users/mcp.rs)

**0979–0983 · 钉钉回调、企业属性同步和个人资料绑定。** 钉钉新增回调 GET，以及建立账号、密码绑定、邀请码提交三个 POST。企业成员的注册豁免在写事务内复核；企业资料通过加密队列异步同步。资料页从迁入或新绑定的微信身份读取卡片。主邮箱新增发码与绑定两个 POST，复用验证码、别名判重、首次绑定权益及会话撤销。覆盖数按固定上游路由增量计算。下一阶段接入 MCP 客户端注册与用户授权。[钉钉回调](../src/auth/dingtalk.rs) · [同步队列](../src/auth/dingtalk/sync.rs) · [主邮箱](../src/auth/email_binding.rs)

**0978 · 钉钉身份归属迁入与资料页。** 由固定上游的提供方键和区分大小写的 UnionID 确定身份。候选库保留原账号绑定的用户 ID、身份 ID 和加密详情，核对每条记录和来源总数。个人资料及已有解绑入口接上同一份数据。此次复用现有 HTTP 路径，统计仍为 699/759。下一步接入钉钉授权码交换和企业成员查询，再完成回调及注册绑定。[候选库身份导入](../src/bin/easyapi-users/identities.rs) · [归属与对账](../src/auth/connect_identity.rs) · [绑定摘要](../src/auth/connect_profile.rs)

**0976–0977 · 钉钉设置与授权发起。** 接入原表单的 16 项设置、公共登录开关和旧配置迁入。管理员保存企业资料同步配置时补建用户属性，已有属性只更新显示名称。登录 GET 跳转至提供方，POST 返回授权地址；绑定 GET 校验当前用户的绑定凭据。登录请求沿用验证码，POST 每个客户端 IP 每分钟限 20 次。配置关闭或不可用时返回原回调页的错误片段。后续继续旧钉钉身份归属、企业成员与部门查询、回调登录、建号及绑定。[管理配置](../src/settings/dingtalk.rs) · [授权发起](../src/auth/connect_start.rs)

**0973–0975 · OIDC 回调与注册绑定。** 接入回调 GET、创建账号 POST、密码绑定 POST 和旧邀请码提交 POST。授权码交换支持三种客户端认证及 PKCE；ID Token 校验签发方、受众、nonce、签名及时间边界，多受众还校验 azp。资料映射沿用 GJSON 路径。令牌和用户资料端点的响应均限 1 MiB；令牌请求和携带访问令牌的资料请求禁用自动重定向。UserInfo 与 ID Token 给出不同邮箱时，验证标记只适用于对应地址。RSA 验签使用 ring 支持的 2048–8192 位密钥，EC 支持 P-256、P-384 和 P-521。待处理会话与浏览器绑定；同邮箱候选、已绑定身份和登录用户的绑定授权分别核对。创建账号、关联身份及签发会话在同一写事务完成。下一项为钉钉的管理配置、旧设置导入和网页登录。[提供方交互](../src/auth/oidc/provider.rs) · [令牌校验](../src/auth/oidc/token.rs) · [账号选择](../src/auth/wechat_oauth/pending.rs)

**0971–0972 · 旧 OIDC 身份迁入与个人资料解绑。** 候选库保留来源身份 ID 和用户 ID，对签发方与主体按原值建立联合索引，逐行核对密文内容和归属，并与源快照总数对账。个人资料读取 OIDC 绑定摘要。共用解绑入口在写事务内校验身份和剩余登录方式，仅在实际删除后撤销全部会话。下一项为 OIDC 回调的令牌校验、已绑定用户登录及新用户选择。[导入](../src/auth/oidc/ownership.rs) · [解绑](../src/auth/unbind.rs) · [待验收场景](../tests/auth_http/oidc.rs)

**0969–0970 · OIDC 管理配置、迁移与授权发起。** 管理接口接入原表单的 22 个字段。公开的开关与名称继续读取原 SQLite 列，其余 20 个配置项写入独立密文表。原库迁入后保留显式关闭的兼容开关，存在冲突时终止候选库生成。登录支持 GET 跳转与 POST 返回授权地址；绑定 GET 验证当前登录凭据。缺少所需的授权、令牌或签名公钥端点时，服务先结束读事务，再读取发现文档。本批新增 3 个 HTTP 方法与路径。下一项是回调的 state、PKCE、ID Token 与用户资料校验，随后对接已绑定身份和待处理账号选择。[设置](../src/settings/oidc.rs) · [授权发起](../src/auth/connect_start.rs) · [旧库导入](../src/bin/easyapi-users/oidc_settings.rs)

**0968 · 微信旧版邀请码提交。** 接入原客户端的 `POST /api/v1/auth/oauth/wechat/complete-registration` 以及每 IP 每分钟 10 次的独立限流。当前回调产生的选择会话继续返回顶层 `pending_session`，保留操作机会。对服务端保存的旧版无步骤会话，启用邮箱验证或强制补邮箱时持久化选择状态；其余情况按注册开关、邀请码和微信身份归属完成注册。新用户、初始余额流水、默认订阅队列、身份、渠道、会话消费及登录会话在同一事务落库。提交后沿用原注册流程处理订阅队列、额度快照和促销码。已有绑定按原用户校验，启用 TOTP 时须先完成验证。下一项为管理员 OIDC 配置、旧配置导入及授权发起。[处理逻辑](../src/auth/wechat_oauth/pending/complete.rs) · [待验收场景](../src/auth/wechat_oauth/pending.rs)

**0965–0967 · 待处理 OAuth 会话的注册与绑定。** 接入通用发码、创建账号、绑定已有账号三个 POST，以及微信专用创建与绑定两个 POST。发码前校验浏览器会话；已有邮箱进入账号选择。注册在同一写事务内消费验证码、创建用户、绑定身份并签发会话。已有账号分支在事务外校验密码，在事务内重新核对账号状态和归属。启用 TOTP 时，身份绑定、首次绑定权益及登录延后至二次认证通过。下一项为微信旧邀请码提交及其与账号选择页间的状态转换。[发码](../src/auth/pending_code.rs) · [注册](../src/auth/pending_signup.rs) · [绑定](../src/auth/pending_bind.rs)

**0964 · 微信授权回调与浏览器会话交换。** 接入回调 GET，校验 state、浏览器及渠道后在数据库事务外换取微信用户信息。双 Web 渠道要求 UnionID，单渠道允许 OpenID。Rust 读取 0365 的身份和渠道索引，匹配历史用户后修复渠道关联。原待处理会话交换入口支持返回账号选择、完成当前用户绑定或兑换登录凭证；启用 TOTP 的已绑定用户须先通过二次认证。后续接入账号选择页的注册、绑定已有账号及邀请码提交三个 POST。账号选择还依赖原前端共用的待注册邮箱发码入口；建号与绑定已有账号同时核对通用接口和微信专用接口。[回调](../src/auth/wechat_oauth/callback.rs) · [会话交换](../src/auth/wechat_oauth/pending.rs)

**0963 · 迁移旧微信身份与渠道。** `check-history`、`build-candidate` 读取同一旧库快照中的身份和渠道行，与加密暂存逐条比对。生成候选库时按原身份 ID 保留平台用户归属，并为渠道、App ID 和 OpenID 的组合建立带密钥的索引。候选库须通过来源行数、归属和解密回读核对。当前覆盖率维持 681/759；微信授权回调接入后再增加 HTTP 计数。[候选库导入](../src/auth/wechat_oauth/legacy.rs) · [对账](../src/bin/easyapi-users/rehearsal.rs)

**0962 · 微信 OAuth 发起授权。** 桌面扫码、微信内公众号授权共用登录起点；GET 跳转，POST 返回授权地址。个人资料的绑定起点校验当前会话，固定绑定意图。三个入口均遵循后台模式开关；普通登录起点检查操作验证码，POST 单独限流。回调阶段须按固定上游依次核对微信主体、渠道及 App ID 对应的 OpenID、旧 OpenID 主体，兼容 `wechat-main` 和 `wechat` 两种提供方键；归属冲突应中止流程。随后接入待注册与绑定选择。[授权入口](../src/auth/wechat_oauth.rs) · [微信设置](../src/settings/wechat_connect.rs)

**0960–0961 · 系统更新 → 安装与回退。** 接入原页面使用的两个 POST，沿用全权管理认证、幂等命名空间、旧回执、退避与共享系统操作锁。下载与校验在数据库事务外执行，安装前复核权限，切换意图与成功回执一并提交，待磁盘替换完成返回。重启由原页面单独触发。Docker 使用独立程序卷，在同一镜像重建容器时保留安装结果。后续仍需在 Docker 验证真实版本切换、断连与中断恢复。[写接口](../src/settings/system_updates/install.rs) · [发布包](../src/settings/system_updates/package.rs) · [切换恢复](../src/settings/system_updates/switch.rs)

**0959 · 系统更新 → 旧升级与回退操作。** 迁移预检按操作分别统计未过期回执，候选库写入后核对指纹、状态、期限与加密结果。同一幂等键在不同管理 Key 策略下沿用各自的作用域。升级安装和回退安装的 HTTP 写入口待接入，本阶段没有新增方法与路径。[预检](../src/bin/easyapi-users/preflight.rs) · [候选库迁入](../src/bin/easyapi-users/install_replays.rs)

**0958 · 系统更新 → 重启服务。** 接入管理员重启 POST。在同一 SQLite 写事务内验证权限、检查系统操作锁、递增重启代数并写入幂等回执。服务观察到新代数后排空请求与后台工作，在 Unix 上重新执行启动时定位的程序。同库进程分别观察代数。升级与回退安装仍待实现，页面全流程待 Docker 验收。[重启接口](../src/settings/system_updates/restart.rs) · [进程生命周期](../src/main.rs)

**0957 · 系统更新页的版本查询。** 接入当前版本、检查更新、可回退版本三个 GET。Rust 二进制的当前版本取 Cargo 包版本，更新来源取当前项目的 `AsukaCC/EasyApi` 发布记录。手动检查支持 `force=true`；获取最新版本失败时优先返回有效缓存并附警告，无缓存时返回当前版本及警告。回退候选从最近 15 条发布中排除草稿、预发布、重复、当前及较新版本，降序取前三个。登录管理员、原全权管理 Key 和具有 `system.read` 的管理 Key 可读。此批次增加三个方法与路径，源码匹配累计 675/759。升级、执行回退和重启三个写入口仍待接入。[HTTP 与版本筛选](../src/settings/system_updates.rs) · [发布记录客户端](../src/settings/system_updates/github.rs)

**0954–0956 · OpenAI Codex 与 Anthropic Vertex 原生模型指纹。** Codex 按所选账号的普通模型映射构造 Responses 请求，主账号使用自己的 OAuth 凭据，影子账号复核母账号凭据后使用自己的代理。未指定输出上限时按模型价卡预留，按供应商实际报告的用量结算。429 可更新账号限流窗口，只有主账号写入其套餐类型。Vertex 使用服务账号、项目、模型地区和日期映射，事务提交后换取令牌并发起流式请求。两种传输复用带 Key 的旧单会话任务；独立采样按轮创建会话。下一步补齐 Anthropic OAuth 与 setup-token、Agent Identity 等账号条件及其他网关行为。项目交付 3/8，HTTP 匹配 672/759，Docker 验收 0/2。[采样](../src/accounts/fingerprint/jobs/sampler.rs) · [传输](../src/accounts/fingerprint/jobs/wire.rs) · [用量结算](../src/personal_keys/gateway/fingerprint.rs)

**0951–0953 · Bedrock 原生模型指纹。** 从原账号管理入口提交独立采样时，按所选目录 ID 直接构造 Bedrock InvokeModel 请求，复用区域解析、SigV4 和 API Key 认证。每次用量按选定 Key 结算，保存实际调用的区域模型 ID；计费 Token 上限来自已支持的 Claude 模型族。上游返回标准 JSON，管理报表按固定版记为流式测试并记录首段文本耗时。迁入的 Bedrock 单会话任务如有有效 Key，三轮共用仅驻内存的对话；普通旧单会话记录缺少 Key 时报告计费失败。原生 OpenAI OAuth、Anthropic OAuth、setup-token、Vertex 等传输及其他历史模式仍待接通。[采样](../src/accounts/fingerprint/jobs/sampler.rs) · [传输](../src/accounts/fingerprint/jobs/wire.rs) · [结算](../src/personal_keys/gateway/fingerprint.rs)

**0948–0950 · 账号管理的模型指纹采样。** 后台已接入 OpenAI、Anthropic 平台的 `apikey` 和 `upstream` 账号独立 JSON 采样。队列领取后重查模型目录，每次发送前检查账号、凭据标识、代理绑定、个人 Key 和分组。自动协议先发 Chat，首个有效样本前遇协议格式拒绝可改用 Messages。最多尝试六次，取得三份有效样本即评分。每次发送独立登记和结算。当前接受已有价卡支持的模型。后续补齐原生凭据传输、历史会话模式和其余网关行为。本批次沿用已有管理入口，HTTP 统计仍为 672/759。[采样任务](../src/accounts/fingerprint/jobs/sampler.rs) · [计费](../src/personal_keys/gateway/fingerprint.rs)

**0945–0947 · 付费 Messages 的网页搜索模拟。** 已从首次发送和换账号重试入口接入。仅当请求只声明一个搜索工具、全局已启用且账号覆盖或 Key 分组绑定的渠道允许时使用。识别旧账号布尔值；账号为默认值或旧值 false 时读取渠道的 Anthropic 开关。Brave 和 Tavily 共用原设置页配置。限额供应商按剩余额度加随机权重排序；账号代理优先，供应商代理连接失败进入五分钟冷却。成功搜索在同一事务确认供应商用量与计量回执，随后复用钱包或订阅结算。现有 Anthropic API Key 调度流程已接入，其他账号类型仍受各自调度实现进度限制。此批次没有新增方法与路径。后续继续补全未实现的网关账号类型、模型指纹采样及其他缺口。[搜索入口](../src/personal_keys/gateway/messages/web_search.rs) · [供应商调度](../src/settings/web_search/runtime.rs)

**0942–0944 · 系统设置中的网页搜索模拟。** 接入固定版本的配置读取、保存、管理员搜索测试和额度重置四个 HTTP 操作。原页面支持显示和复制已保存的 Key，管理员配置接口经鉴权返回字段并设置私有无缓存响应头。一般设置只提供有效开关。Brave 和 Tavily 的请求格式、响应投影以及代理选择已接入；测试按钮按保存顺序选择可用供应商，使用一次 15 秒总超时。旧 PostgreSQL 设置和可选 Redis 额度快照已有候选库安装与读回核对。下一步接入付费 Messages 请求的搜索工具识别、账号和渠道开关、额度预留与失败回滚、流式与非流式响应及用量回执。原页面联测与迁移恢复留待本地 Docker。[管理路由](../src/settings/web_search.rs) · [供应商适配](../src/settings/web_search/provider.rs) · [候选库导入](../src/bin/easyapi-users/web_search.rs)

**0939–0941 · 管理员用量、经营看板和清理任务。** 迁入后的管理员用量列表按共同条件取一页 ID，再分别读取两种格式的详情。账号筛选区分本地 ID 和同源绑定的原 ID。统计卡、模型与端点下钻、用户排行、账号利润和周额度均按每笔回执的精度累计；小时和日汇总按用户去重，分组日汇总分别推进新旧明细的日期边界。手动清理和到期清理选取同一批新旧明细，保留本地结算回执与已迁入的媒体扣款标识。以下阶段继续补齐仍缺的 HTTP 操作、已注册入口下的功能及其迁移依赖，其中包括系统设置的网页搜索模拟和模型指纹采样。项目交付 3/8，HTTP 方法路径匹配 668/759，Docker 验收 0/2。[用量查询](../src/usage_history/admin/repo.rs) · [小时汇总](../src/usage_history/admin/aggregation/rollup.rs) · [清理执行](../src/usage_history/admin/cleanup/worker.rs)

**0936–0938 · 迁入后使用个人 Key 并查看新旧用量。** 网关在 Key 鉴权事务内核对同源的用量、防重、分组、等级、订阅、账号来源及平台额度清单。按钱包计费还须有同源余额流水、点数、赠送批次和冻结记录。普通 HTTP 与 Responses WebSocket 使用同一准入判断，后续请求仍走各协议的账号选择、额度和费率控制。SQLite 0354 让个人页先对两份明细共同筛选、排序和分页，再按来源生成 DTO；统计、趋势、Key 日用量与批量费用按每笔来源换算后累加。管理员余额和点数页可读取切换后的钱包扣款，账号用量窗口和 Key 趋势也纳入新回执。下一步补齐管理员全站用量、清理任务、聚合和分组报表的双来源处理。完整恢复和旧 Key 实际消费留待 Docker 验收。[网关准入](../src/personal_keys/gateway/eligibility.rs) · [个人用量](../src/usage_history/repo.rs) · [钱包扣款](../src/wallet/debit.rs)

**0933–0935 · 用量计费防重与历史归档。** 迁移工具按 API Key 和请求号合并旧站防重热表与归档表，同键指纹冲突时停止构建候选库。SQLite 保存带密钥的请求摘要、指纹和两张源表各自的时间。原生结算在同一写事务登记计费身份、钱包或订阅扣款、Key 用量和结算回执。启动时按游标补录 0352 及以前已结算的回执。看板聚合按配置的账务保留天数分批将热记录移出到期索引，归档后仍可按 Key 和请求号识别原扣款。本阶段未新增公开路径。迁入实例继续使用原生及历史来源各自的调度与查询条件；下一步需让已验证的迁入账号、分组和个人 Key 能按原策略消费，并让同一页面连续读取迁入和新增的用量。[候选库迁入](../src/bin/easyapi-users/billing_dedup.rs) · [原生结算](../src/personal_keys/gateway/billing_keys.rs) · [后台归档](../src/usage_history/admin/aggregation/retention.rs)

**0931–0932 · 清理任务重放和用量明细保留期。** 创建任务按固定上游的管理员身份、限定管理 Key 策略和有序请求字段核对旧回执。旧站已成功的请求重放首次结果，处理中及退避中的请求返回冲突，过了退避的失败回执可在 SQLite 写事务中接管。看板聚合或回填结束后按结束时间计算保留期，每六小时至多登记一次到期清理。执行器每批最多处理一万条明细，保存来源、时区、截止点及游标；结束前复查游标前新出现的旧明细。分组日消费按受影响日期更新，经营看板小时和日累计沿用各自的保留期。通用历史计费防重记录的冷热归档及各协议的结算对接仍待开发。本轮没有新增 HTTP 路径。[回放处理](../src/usage_history/admin/cleanup/replay.rs) · [保留期执行器](../src/usage_history/admin/aggregation/retention.rs)

**0928–0930 · 用量清理的创建、执行和统计更新。** 管理员提交原弹窗后，Rust 按用户时区计算清理区间，将任务与本次写入的幂等回执一同提交。后台按时间和 ID 分批处理，可取消或在超时后继续认领。每批同步更新已删行数和分组统计水位。原生结算记录继续用于钱包和请求重放。清理成功后，启用聚合的实例重算受影响时段的报表；分组日消费同时支持定时更新和中断后继续计算。后续补齐原 PostgreSQL 实例仍有效的清理创建回执跨迁移重放，以及经营报表的自动用量保留期限清理。本阶段行为待 Docker 验收。[创建入口](../src/usage_history/admin/cleanup/create.rs) · [执行器](../src/usage_history/admin/cleanup/worker.rs) · [分组汇总](../src/usage_history/admin/group_summary/rollup.rs)

**0926–0927 · 管理员用量清理任务列表、取消与历史迁入。** 原弹窗从 SQLite 读取任务和筛选条件，保留倒序分页、累计清理数及已取消任务的审计时间。完整管理员可取消待处理与运行中的任务。升级前已迁入的 SQLite 实例缺少任务来源证明时提示历史不完整。接下来实现任务创建与幂等回放、分批清理、进程重启续跑，以及删除后分组和看板汇总更新。功能验收随全量 Docker 回归执行。[HTTP](../src/usage_history/admin/cleanup.rs) · [只读迁入](../src/bin/easyapi-users/usage_cleanup.rs)

**0923–0925 · 管理看板历史回填、定时聚合与旧报表迁入。** 新增固定版管理 API `POST /api/v1/admin/dashboard/aggregation/backfill`。回填默认关闭，与定时聚合开关独立；启用后校验起止时间、范围及管理员权限。SQLite 0348 按来源和站点时区保存小时／日汇总、活跃用户、进度与处理队列。工作进程按 UTC 日分段，按站点时区统计；游标随汇总提交，可从已提交位置接续。看板的累计和今日指标读取日汇总，RPM、TPM 读取最近五分钟的流水。普通用户口径返回水位与过期状态，管理员和全站口径沿用原快照字段。迁入工具从同一只读快照搬运聚合值和活跃用户明细。分组日汇总后台同步、原始用量与计费幂等记录各自的保留清理及删除后的范围重算仍须接入。[回填与调度](../src/usage_history/admin/aggregation.rs) · [汇总读取](../src/usage_history/admin/aggregation/overview.rs) · [迁入](../src/bin/easyapi-users/dashboard_aggregation.rs)

**0920–0922 · 管理员 Key 用量与网关倍率查询。** 管理端趋势按角色及时间段选出文本 Token 用量最高的 Key，批量查询按原 Key ID 返回近 30 天及今日实付费用。固定版 12 个经营报表入口接入 `dashboard.read`，命中缓存时仍复核权限。网关提供新旧两条只读倍率查询路径，与扣费共用分组、等级和活动折扣选择规则。过期或额度耗尽的 Key 可在符合用户、分组及 IP 权限时查询。两条路径保留各自的对象名称与兼容响应头。`run_mode=simple` 时这两个倍率接口返回固定版的 404；其他模块的简易模式行为仍需逐项核对。[看板实现](../src/usage_history/admin/keys.rs) · [倍率查询](../src/personal_keys/gateway/key_billing.rs)

**0917–0919 · 返利明细、专属配置与用户划转。** 管理员可按原页面查询订单级返利，包括已归档订单、两类实际收款人及预留／已冲正额。金额排序按上游列精度先排后分页。设置页可分页查看专属用户、查找候选人、保存邀请码和比例、批量设置或清除比例、重置为系统邀请码。单人同时提交两项时，沿用先保存邀请码再校验比例的顺序；批量比例在同一事务提交。用户划转先解冻到期返利并留出冲正预留，同时提交钱包赠送额度、永久赠送批次、钱包流水和返利快照。新增七组方法与路径。[订单明细](../src/affiliates/records/rebates.rs) · [专属配置](../src/affiliates/custom/write.rs) · [用户划转](../src/affiliates/transfer.rs)

**0916 · 管理员查看邀请记录。** 按邀请人、受邀人或邀请码搜索，按绑定时间过滤，支持按累计返利排序。合计使用八位定点数，统计同一受邀人作为来源、发给邀请双方任一人的历史应计流水。先排序后分页，邀请时间缺失时回落到档案创建时间。订单返利明细仍待接入。[邀请记录](../src/affiliates/records/invites.rs)

**0915 · 管理员查看返利划转与用户概览。** 划转列表支持搜索、按用户时区筛选、七种排序字段和分页。四个历史快照字段分别读回，金额排序保留八位小数精度。用户概览按邀请关系去重统计有返利的受邀人，计算可用额度时计入已到期冻结额、扣除已冲正及预留冲正额；查询在同一读事务完成。邀请记录与订单返利列表尚待接入。[划转列表](../src/affiliates/records.rs) · [用户概览](../src/affiliates/records/overview.rs)

**0914 · 数据管理代理 / 保留已弃用接口。** 固定上游在 `registerDataManagementRoutes` 中注册 17 个组合，实际服务的 `GetAgentHealth` 始终返回停用，`EnsureAgentEnabled` 始终返回弃用原因。Rust 保留这 17 个入口及前置鉴权。合法的配置、来源、S3 和任务请求以 503 返回 `DATA_MANAGEMENT_DEPRECATED` 和原 socket 路径。健康查询返回 200 和 `enabled=false`。四类敏感写入先验证 step-up；请求体、来源类型和路径 ID 的校验按原 handler 顺序处理。原生 SQLite 备份使用独立的备份管理接口。[代理路由](../src/settings/data_management.rs) · [输入校验](../src/settings/data_management/binding.rs)

**0911–0913 · 备份管理 / 从原页面恢复 SQLite。** 管理员通过当前二次验证策略并重新输入自己的密码，服务复核身份和密码版本后建立独占恢复记录，返回 202。候选库按目录顺序下载分卷并校验大小和已记录的 SHA-256，核对 gzip、SQLite 完整性、外键、迁移链和密钥指纹。旧版原生 SQLite 归档从 0342 起可在候选文件内升级。切换时持久记录“已就绪”，服务排空请求，共享同库的 EasyApi 服务进程均退出旧运行环境后，使用 SQLite 备份事务安装。完成标记随候选库一起提交，重启可辨别切换前后并清理私有文件。恢复完成后重新登录。旧 postgres 类型仍通过 PostgreSQL 恢复和数据迁入工具处理。源码匹配增加一个 POST，Docker 行为待验证。[恢复入口](../src/settings/object_storage/records/restore.rs) · [启动与切换](../src/backup/cutover.rs)

**0909–0910 · 中断备份处理与离线恢复。** 服务启动后按到期索引检查历史备份、恢复及新任务。35 分钟宽限期内的操作继续受保护，旧恢复记录缺少开始时间时从首次发现起计时。中断状态提交后另行领取对象清理，分卷按序删除，失败保留目录供管理员处理。已有恢复命令可直接读原页面下载的 SQLite gzip，校验后发布到新目录。页面内恢复、从 S3 自动拼卷和服务切换仍待实现。此次新增后台与 CLI 行为，HTTP 覆盖仍为 632/759。[中断处理](../src/settings/object_storage/records/recovery.rs) · [恢复命令](../src/backup.rs)

**0906–0908 · 立即备份、定时备份与保留策略。** 原页面的创建与保存计划两个入口已接入。SQLite 在线快照通过完整性、外键、迁移链和密钥指纹核验，再清除快照内的临时会话并以 gzip 流式上传。超过 4 GiB 的 gzip 按固定大小分卷，先保存有序对象名、大小和 SHA-256，再上传。HTTP 返回初态后后台继续工作；当前实例新建的任务超过中断宽限期会标记失败。调度使用计划时区和五字段 Cron，同一分钟仅领取一次，成功后按普通备份、有限归档及永久归档的原规则清理。归档检查点与完成记录在同一事务提交。仍待接入服务内恢复、迁入旧中断记录的收尾及中断后的对象清理。新备份在文件名增加唯一标识，防止同秒覆盖。[手动创建](../src/settings/object_storage/records/create.rs) · [调度](../src/settings/object_storage/records/schedule/worker.rs) · [保留策略](../src/settings/object_storage/records/schedule/retention.rs)

**0905 · 备份管理 / 删除已有备份。** 管理员可按原页面删除记录。进行中的备份或恢复返回冲突，月度归档需显式确认。删除先取单文件对象，再按分卷索引去重处理；配置缺失时沿用旧版的目录删除行为。SQLite 0341 为同一记录设置有期限的删除占用，释放写事务后处理 S3，成功后核对占用者再移除记录。部分失败保留目录，重复操作可继续删除。创建备份、编辑与执行计划、服务内恢复和中断任务恢复尚待接入。[删除实现](../src/settings/object_storage/records/delete.rs)

**0903–0904 · 备份管理的历史记录、计划读取和下载。** 固定上游的四个管理员 GET 入口已接入。备份列表、单条详情和计划来自 SQLite；下载从已完成记录取得对象名，经现有管理员二次验证策略后使用当前备份 S3 配置生成一小时 GET 链接。分卷按序号返回，下载保留附件文件名。用户迁移工具可从 PostgreSQL 的 `backup_records` 和 `backup_schedule` 设置迁入元数据。编辑和执行定时备份、创建、删除与恢复仍待接入。[备份接口](../src/settings/object_storage/records.rs) · [迁移](../src/bin/easyapi-users/backup_records.rs)

**0902 · 旧用户的指纹采样费用对账。** PostgreSQL 只读预检在用量报告中单列原版指纹请求的笔数、零实付笔数、Token 总数、基础费用和实付费用。安装候选 SQLite 库后按原请求类型和区分大小写的请求号前缀识别同一组记录，重新计算金额并逐行核对七天列表可见性标志。对账失败回滚本次历史安装。此项用于迁入旧用量，新采样的实时结算仍待开发。[对账实现](../src/bin/easyapi-users/archive.rs)

**0901 · 模型指纹排队期间的状态复核。** Rust 后台每五秒按开始时间及账号 ID 分页复核排队任务，每页最多 128 项。单轮扫描已用三十秒时，在当前页结束后保留游标，下轮接续。重启从最早的一页继续。排队超时优先记录 `queue_expired`，账号停调或额度耗尽记录对应跳过原因；带协议的任务在 Key 撤销或失去可用分组后记录准备失败。发布终态前在写事务中复核任务 ID、状态、当前账号及 Key，并同步最近快照和历史。繁忙账号继续排队。可运行任务的采样领取、用量结算、运行中取消及评分回写仍待接入。[队列扫描](../src/accounts/fingerprint/jobs/queue.rs) · [状态写入](../src/accounts/fingerprint/jobs/state.rs)

**0899–0900 · 模型指纹评分及账号快照保留期。** Rust 已实现三组独立数字样本的解析、有效性检查、18 个候选模型的评分及两个模型族的概率汇总。固定版参考库及三组对照样本已逐字节核对。SQLite 0338 为加密账号包增加下次检查时间与索引。后台按到期顺序每分钟最多检查 256 个账号，在单账号事务中移除七天前的指纹并通知调度；已检查且无指纹的账号在下次密文更新后重新检查。队列领取、实际采样、取消时中止请求、用量结算及结果回写仍待接入。HTTP 匹配数沿用 625/759。[评分](../src/modeltrace/score.rs) · [账号快照清理](../src/accounts/fingerprint/retention.rs)

**0897–0898 · 模型指纹的手动提交、取消和定时入队。** Rust 接入原面板的两个 POST 入口。手动提交复核管理员、Key、目标账号和选模；根据可调度性、用量窗口与本机活动决定排队或跳过。SQLite 在同一写事务保存账号最近快照、历史和调度变更；同一账号已有有效任务时返回 409。定时扫描按到期时间及账号排序，对旧计划沿用 UTC 整点，提交时核对所有者、原选项和时段，原子推进下次时间。准备失败的有效计划可保存失败历史。取消按账号与任务 ID 定位，已结束的同一任务可重读。原弹窗的提交和取消能更新持久状态；后台领取及真实模型采样、结果评分、用量结算和正在采样时的连接中止仍待开发。[提交与取消](../src/accounts/fingerprint/jobs.rs) · [到期扫描](../src/accounts/fingerprint/schedule/due.rs)

**0894–0896 · 账号模型指纹选模、定时计划及旧计划迁入。** 原面板新增一条选模 GET 和定时计划 GET、PUT 两条入口。选模先核对个人 Key 的归属、可用额度和分组，再按账号查询文本模型、名称和推理档位。启用计划时验证选模、协议和档位，写入前再次核对权限与账号配置。停用计划可在 Key 失效后操作。SQLite 0337 保存计划、审计用户和下次时间，原版无窗口的计划保持 UTC 整点，新计划按指定时区和每日次数排时。旧库计划进入独立候选库，仅在同源账号绑定后可从面板读取。待开发项包括采样提交、队列领取、到期执行、取消、费用记录，以及面板配置的 Codex 客户端版本和供应商连接保护模式。当前 Codex 模型清单使用内置默认版本，保护模式账号启用计划会返回未支持。[模型清单](../src/accounts/models/fingerprint.rs) · [计划读写](../src/accounts/fingerprint/schedule.rs) · [迁移记录](migration-report.md)

**0892–0893 · 模型指纹的 Key 选择与旧历史迁入。** 接入原弹窗的 Key 列表。按当前管理员、有效期、定点额度和实际账号分组筛选，支持复合分组、多分组及旧单分组。迁移在同一只读 PostgreSQL 快照采集历史，按原 ID、账号、开始时间与快照逐条对账。模型列表、提交、取消、队列、计划与扣费仍待补齐。[Key 筛选](../src/personal_keys/fingerprint.rs) · [历史迁入](../src/bin/easyapi-users/fingerprint_history.rs)

**0891 · 账号模型指纹的最近结果与分页历史。** 新增两个管理员 GET 接口。最近结果读取账号已有快照，历史按开始时间和 ID 倒序读取 SQLite 0336 的加密记录，沿用固定版七天保留期。已登记 Docker 场景。剩余开发包括旧历史迁入、模型与 Key 选择、采样队列、取消及开销记录。[读取实现](../src/accounts/fingerprint/repo.rs) · [契约用例](../tests/auth_http/account_fingerprint.rs)

**0890 · 将旧库的定时测试计划和执行历史绑定到迁入账号。** `check-history` 与 `build-candidate` 从同一个只读 PostgreSQL 快照读取两张表，逐行核对候选库，报告来源计划数、结果数和归属已删除账号的计划数。第一次按源库及原账号 ID 导入账号时，同一事务移动计划、历史及账号绑定并写导入回执。普通账号包沿用原格式。原 ID 冲突会撤销本次导入，重放已成功的导入沿用原回执。已接入的五个 HTTP 入口沿用现有路径，待 Docker 验证。下一项继续处理账号模型指纹的执行、排队和历史查询。[旧库采集与核对](../src/bin/easyapi-users/scheduled_tests.rs) · [账号绑定](../src/accounts/scheduled_tests/legacy.rs)

**0887–0889 · 账号管理 / 定时连接测试。** 已接入按账号列计划、创建、部分修改、删除和查看执行历史五个入口。后台按分钟扫描到期计划，最多同时探测十个账号，读取连接测试完成事件后保存结果、裁剪历史并推进下次执行时间。手动测试保留管理员授权，定时测试按启用计划与领取令牌复核；计划停用、修改或删除会撤销已领取任务的后续写入权限。启用成功恢复时，保存结果前还会比对探测时的账号状态，避免覆盖后来发生的账号变更。无法产生下次执行时间的计划不会重复触发。待对齐的内容包括手动连接测试尚未支持的账号类型和保护模式，以及同一上游时钟驱动的模型指纹队列。Docker 将核对实际触发、重复领取、恢复和页面展示。[面板接口](../src/accounts/scheduled_tests.rs) · [后台执行](../src/accounts/scheduled_tests/worker.rs) · [Docker 场景](test-report.md)

**0885–0886 · 用户兑换与管理员代兑。** 新增用户提交兑换、管理员创建固定码并代兑两个 POST 入口。余额券变更奖金或扣减余额，并写入可从余额历史和点数变动查询的流水。并发券按整数调整，并发下限为零。订阅券支持即时生效、同平台排队、缩短及到期。已用券状态变更后仍核对消费证据。代兑兼容省略类型的旧客户端，重试复用原码条款及首次成功回执。这些流程待 Docker 验收。后续对照上游的账号定时测试计划、执行结果与后台调度。[兑换事务](../src/user_directory/redeem/consume.rs) · [代兑](../src/user_directory/redeem/target.rs)

**0882–0884 · 兑换码管理与用户兑换历史。** 新增 10 个 HTTP 入口。管理员可筛选、查详情、看统计、导出 CSV、单条删除或过期、批量修改或删除，以及一次生成 1–100 个余额、并发或订阅码。生成使用独立的请求指纹及加密回执，重复提交可读回首次结果。用户侧读取本人最近 25 条兑换记录，关联分组随请求语言显示。生成、修改和读取均已接入 Rust，功能待 Docker 验收。下一项为用户兑换和管理员指定用户代兑。按固定版本，在同一事务中标记消费并应用权益，分别处理正负余额、并发下限、订阅排队及缩短。另对照一小时 20 次失败限制、同一消费的重试，以及管理员修改已消费券状态后能否重复入账。[兑换码路由](../src/user_directory/redeem.rs) · [批量生成](../src/user_directory/redeem/generate.rs)

**0880–0881 · 系统设置 / 支付与独立接口。** 原设置页使用 `/api/v1/admin/settings` 的读写接口。新增 `PUT /api/v1/admin/payment/config`，两种入口更新同一份配置，用户结账、退款报价和订单限流读取更新后的值。普通充值的金额与点数倍率固定为 1。赠送档位、支付渠道、产品名称前后缀和文案支持分别更新与清空。Docker 待核对跨入口保存、结账与迁移回退。下一项是管理员兑换码列表和金额、状态统计。[支付配置](../src/user_directory/balance_write/payment_edit.rs) · [跨入口契约](../tests/auth_http/payment_config.rs)

**0878–0879 · 管理员支付看板及订单权限。** 原页面按 7、30、90 天读取充值净收入、订单数、均价、支付方式和每币种前十名。报表包含时间范围内已付款的归档及退款充值订单，全额退款保留笔数。新增 SQLite 0330 付款时间索引。订单列表、详情与看板共用 `payment.read`；取消、重试履约及查询退款结果分别使用上游对应的独立权限。管理员归档沿用全权限。待 Docker 验收权限、金额及迁移前后报表。[报表实现](../src/user_directory/payment_orders/dashboard.rs) · [权限](../src/auth/scoped.rs)

**0876–0877 · Grok 实时语音。** 接入 `GET /realtime` 和 `GET /v1/realtime`。Grok 组个人 Key 经余额或订阅鉴权、模型转发和账号并发调度后建立双向连接。准入按一分钟预估，按次规则和分组音价分别参与预留；实际费用按会话模型、接入时的报价和经过的时长结算。只有任一方向出现有效音频且按原规则结束才记账。服务端为每个会话生成独立请求号。当前使用无压缩 WebSocket，原版支持的可选压缩协商仍待补齐。全量功能回归及迁移恢复待 Docker 执行。[实时语音网关](../src/personal_keys/gateway/responses_ws/http/voices/realtime.rs) · [语音报价](../src/personal_keys/gateway/grok_voice_billing.rs)

**0874–0875 · Grok 文字转语音与语音转文字。** 根路径和 `/v1` 路径共用 Grok 组鉴权、账号选择和转发。首次发送前保存用户单价与倍率，换号时沿用用户报价并记录所选账号的成本。按实际字符数或转写时长生成回执，并通过已有结算事务更新余额、额度和历史用量。同一 Key 遇到迁入的语音扣费号时返回冲突供核对。实时语音 WebSocket 的会话转发、断开计量仍待实现。[HTTP 网关](../src/personal_keys/gateway/responses_ws/http/voices.rs) · [计价与去重](../src/personal_keys/gateway/grok_voice_billing.rs)

**0873 · 旧语音计费记录与分组兼容。** 迁移工具读取同一只读 PostgreSQL 快照中的用量、扣费去重表及其归档，按 API Key 和固定版强制请求号合并，保留三处来源标记。重跑时独立生成候选库，对账数应一致。TTS、STT 和实时语音历史金额分别按十位小数核对；原分组的语音定价不再阻止同组的文本和搜索调度。本批新增 SQLite 0327，HTTP 方法与路径累计数仍为 592。在线语音的准入预估、计量、落账和断线回收仍在实施范围内。[迁移实现](../src/bin/easyapi-users/voice_charges.rs) · [重复扣费约束](../migrations/0327_legacy_grok_voice_charges.sql)

**0872 · Grok 自定义音色。** 接入列表、创建、读取、更新、删除与录音下载。音色请求复用账号选择、凭据刷新、代理和并发槽，可重试的上游故障最多再换三个账号。按上游行为保留请求正文、音频响应和状态，账号管理操作不产生音频账单。下一步处理文字转语音、语音转文字与实时语音各自的计量和扣费。[Rust 音色入口](../src/personal_keys/gateway/responses_ws/http/voices.rs)

**0870–0871 · Grok 网页搜索和 X 搜索。** 四个入口读取运行时默认文本模型、审核原查询，并通过 Responses 发起独立工具请求。X 搜索保留账号范围、起止日期和媒体开关。返回结果按供应商来源或引用校验 URL，再合并标题与摘要。每次调用使用独立账务标识，当前账号返回可重试错误时最多再尝试三个账号；分组千次单价与倍率沿用首次准入的快照。SQLite 0326 保留原入站别名，旧用量迁移补充两类搜索的笔数和金额对账。复合分组按所带模型解析目标，网页和 X 搜索继续要求 Key 归属 Grok 分组。OAuth 供应商连接、历史导入和面板行为待 Docker 核对。[搜索协议](../src/personal_keys/gateway/responses_ws/http/grok/standalone.rs) · [账务迁移](../migrations/0326_grok_standalone_search.sql)

**0868–0869 · Codex 独立搜索。** 三个 POST 入口共用 OpenAI 分组鉴权、入站审核、并发槽、利润终检与账务回执。API Key 和普通 OAuth 账号转发独立搜索；标记为 PAT 的账号经 hosted web_search 取得文本与引用，缺少账号元数据时先通过已有校验流程补齐。一次成功按分组单价计费，缺省 0.01、显式零价免费。成功搜索记录零 Token，重试保留首次准入的单价和倍率，失败或重定向不结算。数据库迁移到 0325。运行时 Codex 客户端版本、粘性会话的选路与上游 429 的分层换号策略仍在网关任务内。[协议实现](../src/personal_keys/gateway/responses_ws/http/alpha_search.rs) · [用量视图](../migrations/0325_alpha_search_receipts.sql)

**0866–0867 · 分组利润日志和搜索兼容。** 已接入利润控制的调度路径按实际分组和平台累计准入判断。原分组表单保存单次搜索价格后，可继续按文本和向量各自的费率调用。Rust 面板服务按固定版区分独立搜索等网关别名与网页导航。旧用量导入新增独立搜索笔数、基础金额、实付金额及经 Responses 转发笔数的源库和候选库对账。独立搜索的三个 POST 入口仍待实现。[利润计数](../src/accounts/profit_control.rs) · [旧用量对账](../src/bin/easyapi-users/archive.rs)

**0864–0865 · Anthropic 回退组与 WebSocket 首次换号。** 原生 Messages 以实际调度组的利润率和缓冲筛选账号，用户售价和动态折扣取自 Key 所属组。一次请求等待账号槽、上游拒绝后重试或重新进入候选池，都保留原定价时刻和已排除的超线账号。免费计数复用原有渠道与权限检查。Responses WS 在发送首条模型请求前复查握手账号，超线时先归还连接槽，再连接合格账号，否决上限为十次；已开始的响应链保持绑定。尚待补齐按分组汇总的运行日志和其他协议入口。[利润规则](../src/personal_keys/gateway/profit.rs) · [WS 准入](../src/personal_keys/gateway/responses_ws/wire.rs)

**0863 · 分组利润控制。** OpenAI、Grok 直连分组的 HTTP 文本和向量调度按请求开始时的分组倍率、用户等级与有效动态折扣计算用户售价，再扣除最低利润率和安全缓冲。按固定版保留阈值相等、免费账号与相对容差。候选过滤与即时取得账号槽在同一 SQLite 写事务内，等待账号槽后重新读取账号倍率，释放并排除超线账号。同一 HTTP 请求累计十次终检否决后结束选号，上游重试沿用原价。Responses WebSocket 每条请求独立取价，发送前复查拨号后的账号。独立图片和不计费的 Token 计数走各自原有策略。待补原生 Anthropic 付费调度、回退组选价、利润观测，以及 WebSocket 首次拨号后候选变化时的换号。路由数量沿用上表。[调度实现](../src/personal_keys/gateway/profit.rs) · [验收场景](test-report.md)

剩余 5 项按以下顺序执行。

1. 完成后端。Gemini 已接入目录、计数、普通同步及流式生成；Antigravity 的静态 API Key 可走对应路径。Antigravity OAuth 已接入同步及流式派发，已接入模型配额、单账号 503 退避及可选上游积分。继续补齐其他网关协议与未匹配的 HTTP 入口。其余工作包括对齐 Codex 运行时版本与账号粘性调度，对齐 Grok 搜索的供应商连接细节，继续补齐其他网关入口，Docker 阶段核对账号切换时的排队与计费。继续补齐其余协议、长流边界、媒体与面板功能。Gemini SDK 已调用内容审核；继续补齐异步媒体等入口。OpenAI 的 Agent Identity 鉴权及启用保护的账号仍待补齐。继续对照各协议的阶段耗时与入口观测。继续把其余模块的诊断接入运行时日志，并为其余网关接入入口拒绝统计。其余网关协议、媒体、面板接口、后台任务及两类旧数据导入继续按固定版本补齐。
2. 后端全量完成后，在本地 Docker 按原模块做功能回归、修复和复测。
3. 在同一 Docker 验收阶段验证旧数据导入、重复与冲突处理、对账和恢复。
4. 根据实际迁移演练交付最终迁移报告。
5. 根据各轮功能结果交付最终测试报告。

开发中只做必要的格式和编译检查。Docker 验收按功能合并既有场景，用例总数随全量清单去重后确定，每轮测试结束记录计划、实际结果和剩余问题。

## 实施记录

0861–0862 接入两条 Embeddings POST 路由。请求走用户 Key 鉴权、用户与账号并发控制、OpenAI 目标分组、账号能力筛选和模型映射。保留批量输入、编码格式、向量维数和供应商返回的向量正文。按计量时的输入、缓存、图片及输出 Token 与调用前冻结的价格结算。重试和别名共用请求标识。分组利润终检以及 Docker 账务和重启恢复仍待核对。[服务入口](../src/personal_keys/gateway/responses_ws/http.rs) · [响应与计量](../src/personal_keys/gateway/responses_ws/http/embeddings.rs)

0859–0860 对齐 Chat 文本流中断。原生 Chat 按行转发，区分空正文、未终止的 SSE 和非 SSE 正文。允许切换时保留失败账号与上游请求号；已发出输出或已有用量时保留同次调用的计量。Responses 转 Chat 区分传输层错误与缺少终态，尚无可核实终态的正用量留待对账。未增加 HTTP 路由。逐协议核对帧超限、无效计量、等待超时及客户端取消仍在后端实施范围内。[原生 Chat](../src/personal_keys/gateway/responses_ws/http/chat.rs) · [Responses 转 Chat](../src/personal_keys/gateway/responses_ws/http/stream.rs)

0857–0858 接入 OpenAI 出站 HTTP/2 协议配置。部署文件与环境变量控制启停、代理回退、错误数、观测窗口和回退期限。默认在 TLS 握手中协商 HTTP/2，HTTP(S) 代理在窗口内累计两次兼容错误后，后续请求使用 HTTP/1.1 十分钟。成功收到响应头即可重置错误计数，超时、请求中的 HTTP 状态和读取响应正文时的中断各自处理。网关已接入文本转发、输入 Token 计数及图片生成与编辑，同一进程内的管理员连接测试、Codex 模型清单与上游计费探测共用代理状态。新增传输依赖及锁文件，SQLite 沿用 0323。[协议设置与回退](../src/gemini_config/openai_http2.rs) · [网关连接池](../src/personal_keys/gateway/count.rs)

0855–0856 接入旧异步图片任务迁移。候选库保存原任务 ID、用户与 Key 归属、状态和结果，区分页面所示到期时间与 Redis 实际保留期限。只读检查原队列的未投递和待确认消息，按独立的请求对象键从对象快照读取原文。只有已排队、首次执行、消息仍可消费且有可用正文的任务才恢复自动派发。处理中与正文缺失等任务保留状态供查询、取消和显式重试。[迁移入口](../src/bin/easyapi-users/image_cache.rs) · [SQLite 0323](../migrations/0323_legacy_image_tasks.sql)

0853–0854 接入旧 Grok 视频任务迁移。候选库独立保留绑定、创建计价参数、临时领取和持久账务去重。绑定按原用户、Key、分组和任务计算，须匹配同一来源账号备份的导入记录。绑定有效但创建参数已过期时，供应商也未返回时长的查询可正常返回结果，等待后续可计量的完成观测。SQLite 0322 支持只读导入、去重和到期清理。本批沿用已有查询和下载入口。[任务读取](../src/personal_keys/gateway/images/video/legacy.rs) · [离线迁移](../src/bin/easyapi-users/video_cache.rs)

0851–0852 接入 Grok 视频状态与内容下载。两个前缀及三个操作别名均按用户、Key、分组、未过期的任务和创建时的供应商账号查询。下载支持 Range，中继链接从原账号地址重建，官方签名地址使用独立请求头。状态和下载以相同任务标识领取完成回执，按实际时长与创建分辨率计算费用。SQLite 在写入计量后可重试结算，钱包或订阅、用量和额度共用现有结算事务。旧 PostgreSQL 历史用量的原始视频计量可随用户迁移。旧 Redis 在途任务仍待迁入。[查询与绑定](../src/personal_keys/gateway/images/video/lookup.rs) · [完成计量](../src/personal_keys/gateway/images/video/billing.rs) · [历史导入](../src/bin/easyapi-users/archive.rs)

0849–0850 接入 Grok 视频创建、编辑和延长。原路径使用既有网关鉴权、媒体生成许可、内容审核、用户和账号并发及 Grok 媒体资格检查。提交时按视频计价预估并发占用，收到供应商任务 ID 后将索引与用户、Key、分组、账号和创建参数绑定，释放占用。HTTP 成功但无任务 ID 的响应仍透传。创建阶段没有结算，状态与内容 GET、完成计费和用量明细仍在剩余范围内。[媒体入口](../src/personal_keys/gateway/images.rs) · [创建及在途金额](../src/personal_keys/gateway/images/video.rs) · [视频请求](../src/image_request/video.rs)

0847–0848 接入 OpenAI 和 Grok 分组的异步图片任务。生成与编辑沿用原页面请求，提交后返回查询地址，读、删和重试按用户与 Key 双重归属过滤。SQLite 0319 保存队列、执行租约与加密终态。请求正文加密写入对象存储，临时写入失败可使用有界内存。后台重新鉴权，通过同步图片网关调用和计费。租约接管与自动重试共用一次执行的幂等键，显式重试沿用任务 ID 并开启新一轮生成。原路由的成功响应、重启与费用仍待 Docker 验收。[任务入口](../src/personal_keys/gateway/images/tasks.rs) · [队列执行](../src/personal_keys/gateway/images/tasks/worker.rs) · [对象存储](../src/settings/object_storage/artifacts.rs)

0845–0846 接入 Grok 分组和解析到 Grok 的复合分组的同步图片生成、编辑。账号按媒体资格、模型规则和账号状态选择。首次缺少账单观测的 OAuth 账号在 SQLite 事务外合并探测周、月窗口，回到原调度重新鉴权并确认资格。图片编辑规范化引用、上传与遮罩，按实际成图结算。无图响应换号，内容拒绝返回原请求；回执冻结分组价格和个人适用倍率，保存 Grok 平台用于额度归集。固定版本的 computePeakAwareMultipliers 对文本和图片都返回基础倍率。工作台异步任务和视频仍待接入。[图片请求](../src/image_request/grok.rs) · [资格探测](../src/accounts/grok_quota/billing.rs) · [回执](../src/personal_keys/gateway/images/repo.rs)

0843–0844 对齐 OAuth 图片失败后的调度。驱动模型的套餐拒绝跳过图片账号健康处罚。原生请求在交付首个下游事件前遇到正文中断或缺少成图时按错误类型处理；已发预览或心跳后的失败在原流结束。工具流显式完成但无图时发送 SSE 错误。原生 Responses 选账号时把渠道改写前的模型也纳入图片冷却匹配。当前出站 HTTP/2 配置与实际重置分类仍待接入。[拒绝处理](../src/personal_keys/gateway/images/bridge/failure.rs) · [流处理](../src/personal_keys/gateway/images/stream.rs) · [账号选择](../src/accounts/openai_ws.rs)

0841–0842 接入 OAuth 图片的 Responses 工具路径。映射后的模型决定是否先直调。允许回退的原生模型收到 404 或 405 后在同一账号和预留下改走工具路径，两款 2.6 模型保留直调限制。同步请求聚合上游事件，流式请求转发预览、在完成时合并去重图片。结算保存实际供应商路径，优先采信完整有效的工具用量。首个下游事件前的结构化拒绝进入调度，已发预览后的拒绝在原流结束。专用入口收到明确工具不可用信号后，使用管理员配置的分钟数记录账号图片能力冷却。[请求构造](../src/image_request/codex.rs) · [同步回包](../src/personal_keys/gateway/images/bridge.rs) · [流式回包](../src/personal_keys/gateway/images/bridge/stream.rs)

0839–0840 接入固定版清单内 OAuth 模型的原生图片生成和编辑，支持同步 JSON 和流式 SSE。编辑流使用 image_edit 事件名，保留请求模型与客户端指定的返回格式。供应商在流式请求中返回整段 JSON 时，按图片逐条发送完成事件，末条携带用量。并发许可延续到流结束或排空期限。已有成果的中断按实际输出结算。原生端点不可用时的 Responses 工具回退、首个事件前的错误换号、Grok 网关和异步工作台仍待实现。[图片入口](../src/personal_keys/gateway/images.rs) · [原生事件转换](../src/personal_keys/gateway/images/stream/direct.rs)

0837–0838 接入 OpenAI API Key 图片生成和编辑的按 Token 计费。接单时保存分组或渠道报价，按供应商回报拆分普通和图片输入、输出及缓存费用。分组启用强制按张后沿用图片张数和尺寸报价。流式用量逐事件解析，每类计数取最后一个非零观测，恢复计费读取同一份冻结报价。下一步补齐 OAuth、Grok 媒体转发与异步任务。[报价](../src/personal_keys/gateway/images/price.rs) · [流式计量](../src/personal_keys/gateway/images/stream/evidence.rs)

0835–0836 接入 OpenAI API Key 图片生成和编辑的流式响应。转发保留事件原始字节，复用现有 SSE 行、事件和队列限制。对同一图像结果去重，分开记录首包耗时、实际张数及尺寸。客户端断开后在期限内继续读取上游，已交付的部分成果走原计费事务。上游返回普通 JSON 时按普通响应读取，保留请求的流式标记。功能与升级结果留待本地 Docker。[图片流处理](../src/personal_keys/gateway/images/stream.rs) · [计量](../src/personal_keys/gateway/images/stream/evidence.rs) · [数据库 0316](../migrations/0316_image_stream_receipts.sql)

0833–0834 同步图片生成与编辑接入 OpenAI API Key 账号诊断、错误透传规则、同账号重试与跨账号切换。已确认的 HTTP 拒绝走账号健康和调度流程；替换旧计费凭据、新账号授权和重新预留在一个事务内完成。上游可能已接单的连接或响应中断保留待核对凭据。运维记录关联原图片端点、账号、代理和各阶段耗时。图片错误正文读取遵循固定版的诊断长度配置，启用留存时按现有运维规则提取脱敏字段。流式图片、OAuth/Grok 媒体和异步任务仍在剩余范围。[转发](../src/personal_keys/gateway/images.rs) · [重试与切换](../src/personal_keys/gateway/images/dispatch.rs) · [错误映射](../src/personal_keys/gateway/responses_ws/http/rejection.rs)

0831–0832 接入固定版提示词审计历史任务、事件、在途正文与风控哈希集合。迁移工具在同一 PostgreSQL 只读快照中读取用户和审计记录；从配对的 Redis 副本读取仍有效的正文及风控集合。候选库按原任务、事件及时间对账，恢复列表筛选、详情及逐项删除所需的数据。[历史导入](../src/bin/easyapi-users/prompt_history.rs) · [Redis 读取](../src/bin/easyapi-users/prompt_cache.rs) · [SQLite 0315](../migrations/0315_prompt_audit_history.sql)

0829–0830 旧用户迁移工具从只读快照导入风控总开关、旧内容审核策略和独立提示词审计策略。候选库逐项核对引擎配置、分组、节点顺序与凭据。历史风控日志接入按行导入和对账，保留原有封禁与通知标记。提示词任务、事件及旧缓存仍待处理。[策略迁移](../src/settings/security_import.rs) · [历史日志](../src/bin/easyapi-users/ops_alert_history/moderation.rs)

0827–0828 提示词审计异步模式接入现有 Chat、Messages、Responses HTTP / WebSocket 与同步图片入口。网关按组投递，原风控继续独立决定是否放行。SQLite 同事务保存脱敏任务与加密临时正文，后台限并发领取、重试并恢复失效租约。运行状态入口读取实际队列、处理计数、探测结果及判定耗时。固定版该页 10 个管理入口均已注册。旧站审计数据迁入、其他网关协议及本地 Docker 验收仍待完成。[队列](../src/settings/prompt_audit/queue.rs) · [后台处理](../src/settings/prompt_audit/worker.rs) · [运行状态](../src/settings/prompt_audit/status.rs)

0825–0826 同步审核在 SQLite 同一事务内写入已完成任务和需要留存的事件。风险事件始终留存，通过事件由策略控制。管理员可筛选、翻页、查看详情，按单项、勾选项或预览的时间范围删除。预览签发五分钟确认令牌，绑定管理员、筛选摘要和快照范围。固定版 10 个提示词审计管理入口已接入 9 个，运行状态入口及异步审核后台待完成。以上行为将在本地 Docker 核验。[事件存储](../src/settings/prompt_audit/events.rs) · [筛选删除](../src/settings/prompt_audit/delete_filter.rs)

0822–0824 独立提示词审计接入 10 个管理入口中的 3 个。原页面可读取与保存策略、更新节点池、探测已保存或临时节点。版本校验、替换节点顺序与令牌加密在同一 SQLite 写事务内完成。同步模式接入现有 Chat、Messages、Responses HTTP、Responses WebSocket 及同步图片入口，按分组和会话范围向优先节点发起实际分类；复用原风控时保留原风控阻断优先级。异步模式配置已可保存，任务投递和处理、同步结果落库、事件列表与详情、删除确认及运行指标尚待接入。两个审核系统的记录分别验收。[配置](../src/settings/prompt_audit/config.rs) · [同步执行](../src/settings/prompt_audit/guard.rs) · [测试安排](test-report.md)

0819–0821 接入个人 Key 的 Chat Completions、Responses HTTP（含 compact）、Messages 及 Responses WebSocket 的内容审核。按协议选取最近一轮输入，关键词和预拦截使用同一套管理配置。WebSocket 每轮在供应商转发与创建回执前检查，阻断时返回错误事件并以 1008 关闭。下一步继续补齐独立提示词审计和其余媒体协议。现有入口注册数沿用上次统计。[输入提取](../src/settings/risk_control/input.rs) · [WebSocket 入口](../src/personal_keys/gateway/responses_ws/wire.rs)

0816–0818 风控管理的八个固定 HTTP 入口均已登记。原页面能通过运行状态查询读取进程计数、按引擎区分的 Key 健康与冻结、后台队列、风险哈希数及最近清理结果。图片同步生成和编辑共用关键词、哈希及 OpenAI / TypeSafe 外部审核。预拦截在获取生图名额前完成，观察模式将分类交给后台，关键词与分类结果的日志、停用和邮件由有界队列处理。命中与未命中日志按不同期限清理。独立提示词审计、多协议接线和 Docker 行为验收继续跟踪。[审核入口](../src/settings/risk_control/gateway.rs) · [引擎与探测](../src/settings/risk_control/probe.rs) · [队列及计数](../src/settings/risk_control/runtime.rs)

0814–0815 接入系统风控开关，管理员可分别保存 OpenAI、TypeSafe 审核配置。同步生成与编辑先检查分组和模型，再按配置匹配提示词。关键词命中在获取生图名额、预留费用与外发前返回，日志与计数达到阈值触发的用户停用同事务写入。管理员可按结果、日期、模型或关联对象查询日志，并恢复用户状态。外部引擎执行、观察队列、运行状态、哈希、邮件及保留期清理仍待接入。原风控页载入依赖运行状态接口，整页操作仍待联调。[配置接口](../src/settings/risk_control.rs) · [图片入口](../src/personal_keys/gateway/images.rs) · [违规计数与查询](../src/settings/risk_control/logs.rs)

0812–0813 对齐 OpenAI API Key 账号的图片 URL 转 Base64 开关及网关独立生图并发设置。按账号配置逐张回填，保留 URL、已有图片字段和计费依据。图片下载复用出站策略、校验公网地址，经过代理时使用已校验的 IP，TLS 校验图片原域名。图片生成、编辑和显式生图的 Responses HTTP 请求共用并发限额。排队期间没有数据库事务，超时或取消释放排队名额。两项复用已有路由；Docker 阶段验证设置回显、在途限流与实际图片交付。[回填逻辑](../src/personal_keys/gateway/images/backfill.rs) · [并发控制](../src/personal_keys/gateway/images/concurrency.rs)

0810–0811 接入个人 Key 的 Images 同步生成与编辑。OpenAI 原生 API Key 账号可按分组权限、模型映射和尺寸接收请求。发送前保存分档报价与倍率；收到图片后按实际张数、尺寸和原始输入上下文结算。客户端断开后，已发送的请求在部署配置的图片等待期限内继续读取上游（默认 900 秒，从断开起算）；进程中断时可从已计量回执恢复结算，发送结果不明的请求保留待对账。新图片回执加入用户与管理员用量记录，缓存读写与普通输入分别计数。已登记四条原路径，流式、OAuth、Grok 与按 token 计价仍待实现。全部场景留待本地 Docker 验收。[网关](../src/personal_keys/gateway/images.rs) · [冻结报价](../src/personal_keys/gateway/images/price.rs) · [持久回执](../migrations/0309_image_receipts.sql)

0808–0809 实现 Images 同步生成与编辑的请求处理及非流式输出计数。JSON 与 multipart 可在复合路由解析前保留公开模型名，解析后将账号模型写入实际请求。表单保留文件内容和各部分头，已接入管理员 OpenAI API Key 生图连接测试的 JSON 请求构造。计数识别 data 和 Responses 输出项，以产图规格确定计费档位，并提供无可识别输出时的固定版回退口径。个人 Key 的专用 Images 路由尚待接入选号、预留及结算。[请求](../src/image_request.rs) · [文件编辑](../src/image_request/multipart.rs) · [输出计数及尺寸](../src/image_request/output.rs)

0807 接入 Responses 的分组生图权限。HTTP 在校验请求和选择账号时检查权限，WebSocket 在首帧识别显式工具选择，并在选路时复核图片模型。禁用组拒绝图片模型、原生工具及显式选择；被动声明工具目录和输入参考图片继续走已有文本或图文流程。沿用已注册的路径。下一步接同步 Images 生成和编辑的成功请求，按实际返回的图片数量、规格和准入时报价结算，再接后台任务。[权限判断](../src/personal_keys/gateway/responses_ws/image_intent.rs) · [HTTP 入口](../src/personal_keys/gateway/responses_ws/http.rs) · [WebSocket 首帧](../src/personal_keys/gateway/responses_ws/wire.rs)

0805–0806 接入管理员备份页的图片存储和备份 S3 表单。每个表单可读取、保存配置及检查连接，共六项方法与路径。保存复核管理员权限和原二次验证策略。备份表单检查指定桶，图片表单在所选前缀内写入随机命名的临时对象、读回比对并尝试清理。复用模式在检查时读取备份凭据，允许单独选桶和前缀。固定上游工作台首先尝试异步提交；任务提交、执行及同步回退仍待实现。[配置入口](../src/settings/object_storage.rs) · [S3 请求](../src/settings/object_storage/s3.rs) · [原工作台客户端](../frontend/src/api/imageWorkbench.ts)

0803–0804 接入个人 Key 的 Grok Composer 图文 Chat。服务在同一账号、代理和已校验端点按消息顺序向 grok-build-0.1 请求描述，再将文本送到 Composer。辅助请求不携带主会话标识。按固定版的用量复制规则，辅助输入、输出、缓存读取与缓存创建合并到主调用，以 Composer 报价结算一次。主调用和每个辅助请求分别校验模型限额。SQLite 0307 记录图片序号与计量状态，供中断对账使用。原页面及注册路径沿用。[请求转换](../src/personal_keys/gateway/responses_ws/http/grok/composer.rs) · [回执](../src/personal_keys/gateway/grok_composer.rs) · [结算](../src/personal_keys/gateway/settlement.rs)

0801–0802 接入个人 Key 的 Grok Chat Completions。API Key 走原生 Chat；已授权 OAuth 在映射模型、请求字段和会话条件均适配时走 Responses，并向客户端还原 Chat JSON 或 SSE。原生 Chat 隔离会话标识；同步成功响应缺少有效用量时返回 502。两条路径沿用 SQLite 0306 的图片计量与回执。Composer 图文辅助调用仍待接入。[协议选择](../src/personal_keys/gateway/responses_ws/http/dispatch.rs) · [请求适配](../src/personal_keys/gateway/responses_ws/http/grok/chat.rs)

0799–0800 接入 Grok Responses 的工具结果图片和图文消息。连续工具结果先按调用 ID 配对，图片汇总到随后的用户消息。网关保留图片引用，由选定上游读取。SQLite 0306 在已有调用回执记录图片输入和其中命中缓存的数量。JSON、实时 SSE、缓冲 SSE 共用计量逻辑，按准入快照拆分文本、未缓存图片及缓存费用。用户和管理员的用量明细读取相同回执。接下来的 Chat Completions 与媒体生成协议仍在范围内。[工具结果转换](../src/personal_keys/gateway/responses_ws/http/grok/tools/media.rs) · [分项报价](../src/personal_keys/gateway/tariff/group.rs) · [回执迁移](../migrations/0306_grok_image_input.sql)

0797–0798 对齐 Grok 文本流的限流错误和上游读取超时。实时请求在首段输出前收到单独的 429 错误帧时继续读取同一次响应；如果后面有可核验用量，先结算，再返回限流。缓冲转 JSON 时保留首个错误的响应语义，并从同一响应的后续终态取用量。仅收到限流帧且正常结束时释放该次预留。HTTP 200 的配额头继续作为独立观测。上游读取空闲采用全局正值，配置为零时 Grok 使用固定版的 180 秒；超时会按原账号和代理版本写入两分钟暂停，已有更长的暂停期限优先。流中已产生输出或用量时保留该次调用用于结算或对账。[实时事件](../src/personal_keys/gateway/responses_ws/http/stream.rs) · [缓冲终态](../src/personal_keys/gateway/responses_ws/http/buffered.rs) · [超时状态](../src/accounts/stream_timeout.rs)

0795–0796 接入已授权 Grok OAuth 账号的文本 Responses。个人 Key 的普通与流式请求使用所选账号的模型映射、端点和代理。固定上游的请求路径要求同时具备访问令牌和刷新令牌，到期前一小时内尝试续签。续签使用账号租约，在事务外请求授权服务器，写回时复核凭据及代理，再从个人 Key 鉴权入口选择账号。授权服务器报错时返回服务不可用。OAuth 调用被上游拒绝后终止该请求。文本上游的 429 或免费额度耗尽会按团队和实际模型暂停同团队后续调度；账号详情保存被动额度，成功响应只可清除请求发出时已观察到的同一组冷却时间。团队模型冷却按固定上游保存在服务进程内。仍待 Docker 验证普通调用、并发续签及冷却竞态。[选择与路由](../src/accounts/openai_ws.rs) · [续签](../src/accounts/refresh/dispatch.rs) · [团队限流](../src/accounts/grok_quota/team.rs)

0793–0794 接入 Grok API Key 文本 Responses 的客户端工具协议。网关将追加声明和已完成工具搜索中的发现项并入本次请求，按原有映射转换自定义工具、命名空间函数、工具选择和调用历史。工具名冲突在上送前返回 400 并标明 tools。历史调用和结果先按显式标识及唯一别名配对，结果先于调用时仍可关联；缺少标识时生成的编号避开客户端已有编号。普通 JSON、实时 SSE 和缓冲 SSE 都向客户端还原工具名称和类型。对已映射工具的搜索计数沿用固定上游三条响应路径的取样位置。含工具图片的回传待媒体协议及计费接入。[工具适配](../src/personal_keys/gateway/responses_ws/http/grok/tools.rs) · [历史配对](../src/personal_keys/gateway/responses_ws/http/grok/tools/replay.rs) · [响应映射](../src/personal_keys/gateway/responses_ws/http/response_input/passthrough.rs)

0791–0792 接入 Grok API Key 文本 Responses 的原生网页与 X 搜索。准入时保存分组千次单价，按返回的调用计数，在 Token 费用上加收搜索费用。默认每千次 5 美元，显式零价保留。非流式、实时 SSE 和缓冲 SSE 使用同一计数规则，流内完成事件与最终输出按调用标识或同类无标识项的序号去重。终态确认成功、有搜索调用且缺少 usage 时，沿用固定版的零 Token 计量。中断且缺少终态的请求保留待对账。SQLite 0305 使进程恢复可用原报价和次数复算；路由注册数沿用上一轮。[计数与单价](../src/personal_keys/gateway/grok_search.rs) · [价格与用量回执](../migrations/0305_grok_search_receipts.sql) · [结算事务](../src/personal_keys/gateway/settlement.rs)

0789–0790 已接入 Grok API Key 文本调用的错误处理。完整的上游拒绝按内容审核、模型额度、账户账期、支付、容量及服务异常分类。账号与模型暂停期限和配额头在同一写事务内处理，按请求发出时的账号凭据及代理版本校验。原账号编辑器可保存临时停调规则。HTTP 403 诊断截断时直接结束请求，以免误判并切换账号。SSE 中明确的内容拒绝也终止调用，已收到用量的终态事件沿用现有结算顺序。对于上游明确返回的加密推理输入解码错误，网关按固定版规则整理输入，用原凭据、缓存标识和计费预留至多重试一次。普通输入与工具消息保留。其他 SSE 错误和已授权 OAuth 的转发仍在范围内。[账号状态处理](../src/accounts/grok_quota/rejection.rs) · [HTTP 拒绝](../src/personal_keys/gateway/responses_ws/http/rejection.rs) · [SSE 错误](../src/personal_keys/gateway/responses_ws/http/stream/failure.rs)

0787–0788 接入 Grok API Key 文本请求的被动额度观测。成功响应和 429 在收到响应头时处理，普通观测按账号每 30 秒至多保存一次，窗口耗尽和 429 可立即写入。在短写事务里复核账号凭据、代理 ID 和代理端点版本，再保存快照并更新调度事件。普通账号的冷却截止时间只能延长，池模式账号按原重试设置处理 429。调度阈值读取请求和 token 窗口中用量占比最高者的重置时间。原 API Key 编辑器可以回显、保存和关闭池模式。OAuth 团队共享冷却、其他错误类型和工具用量继续跟踪。[额度观测](../src/accounts/grok_quota/passive.rs) · [调度阈值](../src/accounts/scheduling_threshold.rs) · [编辑器字段](../src/accounts/dispatch/pool.rs)

0785–0786 接入 Grok API Key 的原生 HTTP Responses 文本调用。个人 Key 可经 Grok 分组或组合路由选择账号，沿用已有准入、占用和结算。旧账号模型映射命中后规范化 Grok 别名；没有命中时保留路由选出的模型名。普通和流式响应共用文本价目，已登记 25 个模型名。固定版未提供部分型号的独立输出上限，暂用原模型目录的上下文窗口作为本地准入上界。端点沿用部署出站策略，启用白名单时须包含实际使用的 xAI 或代理主机。两个 POST 入口均已登记，HTTP 注册覆盖仍为 509/759。动态自定义上游型号、Grok 专用额度观测、托管工具及媒体计费待补齐。[调度](../src/accounts/openai_ws.rs) · [请求转换](../src/personal_keys/gateway/responses_ws/http/grok.rs) · [价目迁移](../migrations/0304_grok_responses_prices.sql)

0783–0784 接入 Grok OAuth 后台定期续签。服务启动后按部署开关扫描活动且可调度的 Grok OAuth 账号。默认每五分钟检查、每页 200 行，单轮预算四分钟。刷新窗口按账号 ID 分散；缺少刷新令牌或仍在刷新失败冷却中的账号跳过。后台与管理员对账共用提供方并发、速率限制及账号轮换租约。每页处理结束才推进内存游标，超时后从最后完整页续扫。关闭服务时停止发起新尝试，已取得的替换令牌仍按原凭据版本有条件地提交。后台任务沿用现有 HTTP 路径，注册覆盖仍为 509/759。[后台任务](../src/accounts/refresh/grok/reconcile/worker.rs) · [条件写入](../src/accounts/refresh/grok/reconcile/repair.rs) · [部署参数](../src/gemini_config/token_refresh.rs)

0781–0782 接入管理员 Grok OAuth 对账 POST 入口。默认按 UUID 预检一页活动、可调度的 Grok OAuth 账号。显式应用时复核管理权限、账号状态、完整凭据和代理，沿用轮换租约，按实际结果区分修复、停调、跳过和失败。换码遵循部署的并发、频率、单次超时与重试参数。提供方客户端配置错误中止本页后续刷新，仍可处理缺失刷新令牌的账号。固定前端无专用对账页面。[对账入口](../src/accounts/refresh/grok/reconcile.rs) · [条件修复](../src/accounts/refresh/grok/reconcile/repair.rs) · [刷新配置](../src/gemini_config/token_refresh.rs)

0779–0780 接入 Grok 已保存账号的手动目录同步和新建表单预览，沿用原客户端的两个 POST 入口。先在短事务内复核权限、凭据、代理和端点并记录观测，再在事务外按需查询能力注册表；写入能力时再次复核。实时成功、配置回退与错误各自保留对应的尝试状态。注册覆盖仍为 508/759（默认配置 504）。[账号同步](../src/accounts/models/grok.rs) · [能力补全](../src/accounts/models/registry.rs) · [原客户端](../frontend/src/api/admin/accounts.ts)

0777–0778 接入管理员 Grok 运行配置诊断和账号编辑页的目录诊断读取。运行配置报告核对四个端点、两个进程开关及固定版网关范围，管理员查询不访问上游。账号详情根据账号 ID、类型、端点和目录成功时间比较模型映射；允许沿用同源过期目录中的正向记录，只有同源且六小时内成功取得的目录可证明已知文本模型缺失。API Key 的端点查询参与来源摘要，回执的端点移除用户信息、查询及片段。无法解析的配置在诊断中回传空值；授权端点沿用 Rust 出站客户端对用户信息和片段的限制。原页面的手动同步及预览仍待接入。[运行配置](../src/accounts/refresh/grok/sanity.rs) · [目录诊断](../src/accounts/grok_quota/diagnostics.rs)

0775–0776 接入 Grok OAuth 授权码建号，以及普通单建、批建、管理页面数据包导入和授权码建号后的自动额度查询。只有本次提交成功的新账号进入本实例的 FIFO 队列，同时最多执行 3 项、等待上限 64 项；单项最长等待 25 秒。授权码交换继承会话代理时，账号本身只绑定建号请求显式指定的代理。账号写入前再次复核授权人及实际换码代理。幂等重放、迁移来源绑定和事务失败均跳过 Grok 自动查询。后台额度与模型目录沿用已有处理。[授权码建号](../src/accounts/create/grok.rs) · [后台队列](../src/accounts/grok_quota/import_probe.rs)

0773–0774 接入管理员 Grok OAuth 手动额度查询及查询后的模型目录同步。先刷新账单；有使用率、有效月限额或套餐时直接返回账单。其余情形按原设置的端点和账号代理发起固定模型的单次 Responses 请求，读取响应头后关闭连接。账单和主动观测可分别或合并返回；模型拒绝请求且已取得部分账单时，响应附带脱敏的探测错误。模型探测不受手工停调影响。成功查询异步更新模型 ID、来源范围与最近尝试；同范围的成功目录缓存六小时。SQLite 写入时复核授权、凭据、代理及观测版本。新增一个 HTTP 方法和路径匹配，累计 506/759。[手动查询](../src/accounts/grok_quota/admin.rs) · [主动探测](../src/accounts/grok_quota/billing/active.rs) · [模型目录](../src/accounts/grok_quota/billing/catalog.rs)


0771–0772 原账号用量单查与批查可刷新 Grok OAuth 的周、月账单。服务端并发请求两个账期，按账号配置绑定代理和自定义转发路径，使用 OAuth Bearer 与 EasyApi 客户端标识。读取完整且不足 10 分钟的快照时复用本地数据；自动尝试间隔为 1 分钟，强制请求可直接刷新。并发的刷新共用在途请求，网络调用在事务外完成。成功窗口可更新金额、使用百分比及时间，失败窗口保留此前的读数和窗口时间；全失败保存最近尝试状态，并对强制刷新返回错误。落库前重新检查权限、凭据、代理和快照版本。原有 HTTP 入口累计匹配 505/759。公开上游对本客户端的实际授权、手动查询的主动探测及 Docker 验收仍待核对。[账单读取与保存](../src/accounts/grok_quota/billing.rs) · [窗口合并](../src/accounts/grok_quota/billing/summary.rs)

0769–0770 为 Grok 账号接入用量单查和批查。两者均从已保存的额度和账单观测读取展示字段，按实际窗口汇总本地请求、Token 和费用。受限管理 Key 复用账号访问范围检查。OAuth 强制刷新账单及管理员主动查询仍待接入，现阶段显式报告无法刷新。新增重置入口按固定版校验权限、账号、平台和类型，对有效 OAuth 账号返回 501 及原错误码。未新增数据库迁移。[用量投影](../src/accounts/grok_quota/usage.rs) · [账号用量入口](../src/usage_history/admin/account_usage.rs) · [重置接口](../src/accounts/grok_quota/admin.rs)

0767–0768 接入 Grok 浏览器授权链接和授权码交换。依据固定版授权参数及回调解析规则，生成独立会话标识、状态、nonce 和 S256 挑战值。SQLite 0303 记录加密的待交换会话，绑定发起管理员，30 分钟过期；在写事务中校验后移除校验值，再向上游发送请求。保留表单显式选择另一个代理的行为，返回回执前复核管理员权限和实际选用的代理。授权响应禁止缓存。累计 HTTP 方法与路径匹配 504/759。按授权码一步建号、导入后探测及额度查询仍待接入。[浏览器授权](../src/accounts/refresh/grok/browser.rs) · [交换与字段投影](../src/accounts/refresh/grok.rs)

0763–0766 在现有账号连接测试 POST 接入 Grok 的图像、视频、TTS、STT 和实时模式。媒体请求按账号选择媒体端点，保留自定义转发前缀和绑定代理。图像发送前检查已识别格式的最小尺寸；编辑按原格式携带源图，支持一次临时传输错误重试。视频创建后轮询最多 60 秒，实时握手最长 12 秒，可再等 3 秒读取首个事件。HTTP 路由匹配累计仍为 502/759。启用保护配置的账号和原页面操作待后续验证或补齐。[模式与出站请求](../src/accounts/connection_test/grok.rs) · [视频](../src/accounts/connection_test/grok/video.rs) · [实时握手](../src/accounts/connection_test/grok/realtime.rs)

0760–0762 接入 Grok 手动续签、临期刷新和独立搜索。单账号、批量和连接测试竞争同一账号的刷新租约。轮换后在写入事务中复核权限、账号身份和绑定代理，保留模型映射和自定义端点。表单换取令牌的响应禁止缓存，已保存账号的续签返回脱敏详情。搜索请求使用固定模型和原工具设置，按上游规则读取调用和来源。两个新增入口使路由累计达到 502/759。正式功能验证待 Docker。[续签实现](../src/accounts/refresh.rs) · [搜索实现](../src/accounts/connection_test/grok/search.rs)

0758–0759 接入 Grok 文本连接测试。管理员从原弹窗选择文本或提交旧版默认模式，按账号映射和系统端点设置发送 Responses 请求，输出文本增量及终止事件。API Key 和持有有效访问令牌、刷新令牌的 OAuth 账号可进入该路径，目标地址沿用对应账号类型的出站策略。上游请求数与 Token 额度、Retry-After、套餐信号写入旧版用量快照；根据限流时间、账期、免费额度或临时错误更新账号状态，授权、账号及代理在落库时复核。缺失或过期访问令牌的续签、其余测试模式及 Grok 全量网关仍待实施。沿用已有 HTTP 入口，本批累计匹配 500/759。[请求与流](../src/accounts/connection_test/grok.rs) · [额度](../src/accounts/grok_quota.rs) · [失败分类](../src/accounts/grok_quota/failure.rs)

0756–0757 接入原管理员账号测试弹窗的普通 OpenAI Bearer OAuth 文本与图像请求，复用已有 POST 入口。文本使用所选账号的模型映射、凭据所属账号的授权及原测试短消息；监听 Responses 文本和终止事件。在处理响应体前保存普通账号的额度头，结束后复核账号与代理状态，再决定是否恢复调度。图像按固定模型列表走直调 JSON 或 Responses 图像工具，后者支持 `OPENAI_IMAGES_MAIN_MODEL`。图像结果沿用原事件格式。开启暂未支持保护配置及 Agent Identity 的账号继续单列跟踪。本批路由匹配数量沿用 500/759。[请求构造](../src/accounts/connection_test/openai.rs) · [图像请求和结果](../src/accounts/connection_test/oauth_image.rs) · [状态保存](../src/accounts/connection_test/repo.rs)

0754–0755 接入账号管理页普通 OpenAI Bearer OAuth 的额度重置，以及单条和批量用量刷新。扣券前核对权限、账号和工作区，确定扣券后先恢复调度状态，再刷新次数缓存并回读账号。影子账号须从父账号入口操作。用量页按权限选择查询方式，受限管理 Key 读取全局额度，影子账号只读取 Spark 额度，全权限普通账号通过固定模型请求的响应头读取窗口。原页面与 API 客户端沿用固定版。Agent Identity 仍待实现。功能留待 Docker 验收。[重置](../src/accounts/openai_quota/redemption.rs) · [用量](../src/accounts/openai_quota/windows.rs)

0752–0753 接入 `GET /api/v1/admin/openai/accounts/{id}/quota` 和 `POST /api/v1/admin/openai/accounts/{id}/quota/refresh`。普通 Bearer OAuth 和 Spark 影子可按凭据所属账号及代理读取额度、余额和重置次数详情。GET 返回上游读数，POST 把两份展示快照保存到所查的账号行，分别返回保存状态。受限管理 Key 要能访问子账号及父账号，显示身份信息还需两者的身份读取权限。查询后再次检查授权和凭据版本。Spark 的账号用量单查和批查从专属 `codex_bengalfox` 读取窗口并更新影子行，统计使用影子账号对应的本地请求流水。普通 OAuth 用量页主动探测、Agent Identity 和消耗重置次数另行实施。[额度查询与刷新](../src/accounts/openai_quota.rs) · [Spark 窗口](../src/accounts/openai_quota/windows.rs) · [用量入口](../src/usage_history/admin/account_usage.rs)

0750–0751 为已接入的 OpenAI HTTP 请求补齐普通 Bearer OAuth 影子账号选路。按子账号检查分组、模型、并发、代理和用量归属，按父账号读取访问令牌、ChatGPT 工作区、Messages 会话标识与长上下文计费开关。父账号暂停直接调度或进入全局限流时，影子仍可独立成为候选；父凭据进入临时冷却、父账号到期自动暂停或归档后排除影子。需刷新时复核子账号分组及父子凭据版本，使用父账号的刷新锁。网关凭据级 401 更新父账号，普通 429 保留 Spark 独立窗口。管理员账号连接测试的 Compact 模式支持普通 Bearer OAuth 及已支持保护配置下的影子账号；回写时复核父凭据版本。管理页普通 OAuth 文本和图片连接测试、启用保护策略的完整探测、Agent Identity、Spark 实时额度及其他网关协议继续跟踪。[选路](../src/accounts/openai_ws.rs) · [凭据刷新](../src/accounts/refresh/dispatch.rs) · [管理页 Compact](../src/accounts/connection_test/openai.rs)

0748–0749 接入普通 OpenAI API Key 和 Bearer OAuth 账号的计数转发。计数沿用分组派发开关、渠道与模型映射、配额及账号可用性判断，选中可用账号后向 Responses 的 input_tokens 端点提交转换好的对话和工具。API Key 使用账号自定义地址，OAuth 使用固定平台地址。账号代理及请求头覆写走现有实现。OAuth 在上游明确缺少权限或端点时可回退本地计数。普通 403、模型不存在及限流按上游错误处理。Kimi、智谱、DeepSeek、MiniMax 和 OpenCode Go 选择账号后在本地计数。上述路径不创建模型调用回执或钱包扣费。影子账号借用父凭据、Agent Identity 及全部调度策略的等价性仍待实现或验证。本批沿用两个计数入口和现有 SQLite 结构。[派发](../src/personal_keys/gateway/count/routing.rs) · [上游请求及回退](../src/personal_keys/gateway/responses_ws/input_tokens.rs) · [请求体和本地计数](../src/personal_keys/gateway/responses_ws/http/provider_messages/token_count.rs)

0748–0749 已通过 Rust 格式检查及锁定依赖的离线全工作区、全目标、全特性编译，含上述待运行契约。无新增数据库迁移。本轮未运行 Docker 功能测试。

0746–0747 在已有 Token 计数入口接入 Grok 本地估算，按原分组、复合路由或多组 Key 的目标平台选择。沿用 Key 准入及余额／订阅校验。通过后按 Anthropic 会话转换为 Responses 输入，用模型对应的 o200k_base 或 cl100k_base 计算消息、图片头和工具用量，最小返回 1。分词在受限并发的阻塞任务中执行；Grok 计算无需上游账号、网络或计费回执。Messages、计数及 Responses / Chat HTTP 入口对齐上游 JSON 读取行为，支持 UTF-8 BOM 和引号内的原始控制字节，并在转义扩展后检查大小。本批复用已有接口，无 SQLite 变更。[Grok 派发](../src/personal_keys/gateway/count/routing.rs) · [本地分词](../src/personal_keys/gateway/responses_ws/http/provider_messages/token_count.rs) · [请求体处理](../src/personal_keys/gateway/json_body.rs)

0746–0747 已通过 Rust 格式检查及离线锁定依赖的全工作区、全目标、全特性编译，含 Grok 准入、派发和请求体边界的待运行契约。本轮功能用例未执行，正式 Docker 验收仍为 0/2。

0745 接入固定版 `POST /messages/count_tokens`。根路径与 `/v1/messages/count_tokens` 共用原有 Rust 计数实现及鉴权、入口拒绝记录。固定上游的 Grok 本地估算与 OpenAI 兼容计数桥接仍待实现。[路由](../src/personal_keys/gateway.rs)

0744–0745 已通过 `cargo fmt --all -- --check` 和 `cargo check --workspace --all-targets --all-features --locked -j 2`，含待运行的计数与网关契约。正式 Docker 验收仍为 0/2。

0744 接入 Responses、Compact 与 Chat Completions HTTP 网关错误详情的分阶段耗时。按固定 Go handler 的边界，从通过 Key 中间件之后计入请求预处理时间，进入用户并发队列时开始计算路由耗时，每次实际转发分别测量上游等待及响应处理。重试时更新本次转发的观测值。成功返回流式结果且识别到首 Token 时才保留对应耗时。复用 SQLite 错误详情字段。[观测实现](../src/settings/ops/system_logs/access/timings.rs) · [网关转发](../src/personal_keys/gateway/responses_ws/http/dispatch.rs)

0742–0743 原设置页已接入旧全局管理员 API Key 的状态读取、已有密钥轮换与删除。新装及已删除的实例禁止新建。轮换在事务中核对管理员会话、合规确认与原二次验证开关，新值随成功响应返回。管理入口接受管理员 JWT。持钥访问其他已接入的管理路由时，按原 ID 顺序选择首位有效管理员，绑定本次请求的操作人并在持久化操作的鉴权点复核。管理 Key 不获得浏览器会话或二次验证授权。SQLite 0300 和候选迁移器保存来源、带密钥摘要和加密的显示值；迁移、实际页面和轮换后撤销均待 Docker。[设置接口](../src/settings/global_admin_key.rs) · [鉴权](../src/auth/subject.rs) · [导入](../src/bin/easyapi-users/scoped_keys.rs)

0742–0743 已通过 Rust 格式检查和锁定依赖的全工作区、全目标、全特性编译。固定版前端范围检查核对 98 个视图和 247 个组件，缺失 0 个。

0740–0741 接入原管理客户端的 QPS/TPS WebSocket 订阅入口。握手接受浏览器子协议中的管理员 JWT，只协商原协议名。部署、站点或实时开关关闭时，已鉴权的合法握手返回关闭码 4001。服务限制总连接和单 IP 连接，校验 Origin，并按原环境配置识别可信代理。连接共享最近一分钟的请求和 Token 采样，每五秒刷新、每两秒推送；空闲约半分钟后停止采样。固定前端的运维页按原有节奏请求 HTTP 实时流量，订阅函数供管理 API 客户端使用。[订阅客户端](../frontend/src/api/admin/ops.ts) · [WebSocket](../src/settings/ops/ws.rs) · [采样](../src/settings/ops/ws/cache.rs)

面板限流按固定上游的注册顺序使用已核验的管理员身份。开启管理员豁免时放行；关闭后，同一管理员的会话和授权管理 Key 共用用户窗口，含管理支付路由。合规确认入口继续独立鉴权并计入相同窗口。旧全局 Key 的持钥鉴权仍待接入。Docker 验收需覆盖实际握手和这两种限流配置。[管理员中间件](../src/admin_compliance.rs) · [限流](../src/settings/rate.rs)

0740–0741 已通过 Rust 格式检查和全工作区、全目标、全特性锁定依赖编译，含待运行契约。固定版 98 个视图、247 个组件缺失 0 个。固定上游运维路由表有 48 个方法与路径组合，对应 41 个不同路径，其路径均可在 Rust 源码定位。Docker 握手、指标和权限结果待验收。

0737–0739 原运维面板的请求明细可合并已结算用量和客户端失败记录，支持分页、筛选和按耗时排序。旧数据按所需来源核对采集清单，补采字段随 SQLite 0299 安装。鉴权健康读取当前进程的查询并发、拒绝数与无效鉴权限流计数。受限管理 Key 按固定上游目录分别授权运维指标、错误明细、错误处理、告警读取和告警修改，业务处理器在数据库事务中再次核对权限。两个接口及权限矩阵均待 Docker 验收。[请求明细](../src/settings/ops/drilldown.rs) · [鉴权健康](../src/personal_keys/gateway/auth_health.rs) · [权限映射](../src/auth/scoped.rs)

0737–0739 已通过 Rust 格式检查和锁定依赖的全工作区、全目标、全特性编译，包含待运行契约。固定版前端范围检查覆盖 98 个视图、247 个组件，缺失 0 个。Docker 验收仍为 0/2。

0735–0736 管理员的错误记录列表、请求与上游错误列表、三条详情接口及关联查询已接入。关联查询优先按请求 ID 精确匹配；没有请求 ID 时采用客户端请求 ID。请求视图按客户端状态判定可见失败，上游视图保留已恢复的供应方错误。列表按有效状态码排序和筛选，默认排除业务限制。管理详情按当前用户、分组、上游账号及 Key 关联展示名称和处理状态。原生网关的已接入路径记录选中账号、出站端点与型号、已观测的上游 HTTP 失败及切换。其他网关来源和原生分阶段耗时仍需接入。[读取入口](../src/settings/ops/error_detail.rs) · [筛选](../src/settings/ops/error_detail/filter.rs) · [旧数据采集](../src/bin/easyapi-users/ops_alert_history/detail_source.sql)

0735–0736 已通过 `cargo fmt --all -- --check` 和全工作区、全目标、全特性 `cargo check --locked`。静态界面范围检查核对固定版 98 个视图和 247 个组件，缺失 0 个，路由表、侧栏及功能开关文件与基线一致。上述检查未执行功能用例，Docker 验收仍为 0/2。

0734 管理员可通过原错误、请求错误和上游错误三条接口标记已处理或重新打开。三者按同一原始 ID 修改状态，标记时保存操作时间及管理员，重新打开清除时间并记录操作人。迁移工具保留旧处理状态，最后一份原记录清除时同步删除处理标记。列表、详情读取及原页面端到端操作待接入验证。[接口](../src/settings/ops/resolution.rs) · [迁移](../migrations/0297_ops_error_resolution.sql)

0732–0733 运维清理作业按原五段 cron 和时区运行，默认每天 02:00。部署开关、原高级设置、运行时系统日志保留期共同决定清理范围。按原错误 ID 去重统计，分别处理入口拒绝、告警、系统日志、日志清理审计、分钟指标和小时／日汇总。每一时槽持久登记，同一时槽至多启动一次，限时 30 分钟。若运行中断，已提交批次保留，后续调度继续清理符合条件的记录。旧探测历史按 UTC 日生成汇总并维护水位，保留 30 天。两项后台任务未新增 HTTP 入口。[调度和计数](../src/settings/ops/cleanup.rs) · [探测日报](../src/settings/ops/cleanup/probes.rs) · [候选库迁移](../src/bin/easyapi-users/ops_alert_history/probes.rs)

0732–0734 已通过 `cargo fmt --all -- --check` 与 `cargo check --workspace --all-targets --all-features --locked -j 2`，包含迁移工具和待运行的契约用例。本轮未启动 Docker 或执行功能测试。

0730–0731 原系统日志表单已接入运行时配置。服务启动加载部署默认值和已存配置；读取、更新与重置沿用管理员鉴权和监控开关。配置提交后更新当前记录器，数据库写入失败保留原策略。等级、调用位置、错误堆栈及按消息采样影响已接入的日志来源，访问日志开关控制 SQLite 索引；其他进程约每 30 秒同步该开关。已接入 API 的访问日志带请求标识、HTTP 状态、来源与耗时，流式响应释放和 WebSocket 生命周期均有记录路径。动态路径采用路由模板以免将用户输入带入索引。保留天数已持久化，实际按期删除待实现。[配置接口](../src/settings/ops/system_logs/config.rs) · [访问日志](../src/settings/ops/system_logs/access.rs) · [写入策略](../src/settings/ops/system_logs/output.rs)


0730–0731 已通过 `cargo fmt --all -- --check` 和 `cargo check --workspace --all-targets --all-features --locked -j 2`，覆盖服务、迁移工具及待运行契约。本轮没有执行功能用例或启动 Docker。

0728–0729 原运维面板的系统日志列表、清理和记录器健康已接入。查询和清理使用相同的维度、时间和通配符筛选；无条件清理返回 400。清理记录操作人、目标条件和受影响行数，屏蔽自由搜索词。后台记录器目前接收订阅与代理维护、运维采样、聚合、告警任务的警告。一次最多写入 200 条，写失败最多退避 60 秒，健康接口分别统计写失败和丢弃条数。SQLite 0293 可导入历史日志及清理审计。服务端运行时日志设置、访问日志开关和保留期作业待接入。[日志筛选及清理](../src/settings/ops/system_logs/repo.rs) · [后台记录器](../src/settings/ops/system_logs/sink.rs) · [Docker 待测流程](test-report.md)


0728–0729 已通过 `cargo fmt --all -- --check` 与 `cargo check --workspace --all-targets --all-features --locked -j 2`，包含迁移工具与待运行的管理员 HTTP 用例。尚未执行功能用例或 Docker 验收。

0726–0727 已接入入口拒绝的准入分类、限流、后台合并、管理员查询和历史迁移。目前覆盖 Messages、CountTokens、Responses HTTP/WebSocket、Chat、Models 和 Usage。首次准入读取动态转发 IP 设置，记录器在一个短锁内按分钟累计；高并发资源占用留待 Docker 验收。格式和全特性全目标编译通过，含待运行的 HTTP 契约；SQLite 9 个查询形态通过 EXPLAIN，页面范围核对 98 个视图、247 个组件，缺失 0 个。[网关准入](../src/personal_keys/gateway/ingress.rs) · [后台写入](../src/settings/ops/ingress/runtime.rs)

0724–0725 接入管理员运维面板总览、组合快照和可选的 GPT 型号统计。短窗口直接读取用量与错误记录；稳定的完整小时使用汇总，两端按实际范围补入原始记录。显式 preagg 缺少汇总而有流量时返回 409，auto 切换到原始记录。总览还读取最近一分钟速率、系统快照、作业心跳及逐请求输出速率，按固定版规则算健康分。组合快照在同一 SQLite 读事务内生成三块数据，命中 30 秒缓存前重新检查权限与监控开关。可选卡片按原始型号分组，支持前 N 名和分页。[总览](../src/settings/ops/dashboard/overview.rs) · [快照](../src/settings/ops/dashboard/snapshot.rs) · [型号统计](../src/settings/ops/dashboard/token_stats.rs)


0724–0725 开发检查通过。已运行 `cargo fmt --all -- --check` 和 `cargo check --workspace --all-targets --all-features --locked -j 2`，覆盖迁移工具与待运行契约。SQLite 对 16 个使用共享查询的语句形态完成 EXPLAIN 编译；固定版 UI 范围核对覆盖 98 个视图、247 个组件，缺失或为空 0 个。功能、缓存命中、查询降级和导入后实际读数待 Docker 验收。

0722–0723 管理员运维面板接入四个图表，支持全站、平台与分组筛选。吞吐趋势支持按平台展开及查看请求量前十的组。错误趋势分别统计业务限制、SLA 错误及上游错误。SQLite 0291 保存原小时、日汇总，后台在稳定窗口计算新汇总，按全站、平台及分组三层发布并记录作业心跳。面板总览与组合快照仍待实现。[页面实施记录](page-inventory.md) · [汇总作业](../src/settings/ops/aggregation.rs) · [旧数据处理](migration-report.md)


0722–0723 开发检查通过。已运行 `cargo fmt --all -- --check` 和 `cargo check --workspace --all-targets --all-features --locked -j 2`；四图与汇总窗口的契约用例已参与编译。上游页面结构核对覆盖 98 个视图、247 个组件，缺失或为空 0 个。图表实际读数、作业运行、迁移与恢复留到 Docker 功能验收。[待验收场景](test-report.md)

0718–0721 接入管理员账号并发、用户并发和实时流量三个 GET 接口。已接入的付费 HTTP 网关在用户或账号满额时排队，账号等待前释放 SQLite 写事务，唤醒后重新鉴权并选号。普通流式请求按协议在排队时发送保活；客户端断开、超时和选号切换须在 Docker 核对占用释放及计费。WebSocket 握手与 HTTP 共用用户容量，上游连接池仍有独立限制。[并发统计](../src/accounts/ops_stats/concurrency.rs) · [网关等待](../src/personal_keys/gateway/slots.rs)

运维采样记录全局分钟快照与作业心跳。告警表单的 16 种指标现均有取值路径，包含 CPU、内存、可调度账号等待数及三种请求比例。原始请求按固定版规则区分成功、业务限制、SLA 错误与已恢复的上游错误。窗口覆盖缺少分类的原生历史错误时跳过比例评估。实时流量按所选时间窗计算平均值、按自然分钟计算峰值、按最近 60 秒计算当前值。仍须覆盖尚未接入的协议及鉴权前错误，核对新旧实例统计差异。旧系统快照及请求错误的原始分类随旧库只读迁移，升级和回退见迁移记录。[指标采样](../src/settings/ops/system_metrics.rs) · [流量接口](../src/settings/ops/traffic.rs) · [迁移记录](migration-report.md)

0718–0721 开发检查通过。已运行 `cargo fmt --all -- --check` 与 `cargo check --workspace --all-targets --all-features --locked -j 2`，后者包含迁移工具和待运行用例。SQLite 在内存结构中完成 10 条新增查询及写入语句的 EXPLAIN 编译。固定上游结构核对覆盖 98 个视图和 247 个组件，缺失或为空 0 个。功能、实际容器资源读数与 PostgreSQL 迁移结果留待 [Docker 验收](test-report.md)。

0716–0717 接入管理员账号可用性查询及告警后台任务。查询按平台、分组及账号展示可用、限流、过载、错误与临时停调状态。告警和页面共用状态判断。已有 10/16 种表单指标可参与评估，包含八种账号及分组指标、已到期及即将到期两种代理指标。规则按配置间隔执行，采样缺失或中断超过两个间隔时清除连续命中计数。事件更新时重新核对规则版本、监控开关及租约，按持续时间、活动事件、静默范围和最近触发时间判断触发或恢复。

邮件在事件提交后发送，按通知开关、最低严重级别、全局及规则静默、每小时收件人次数及语言选择模板。任一地址投递成功后记录发送标记。SQLite 0288 保存后台租约与任务心跳。Rust 格式、全特性库与二进制编译、98 个视图及 247 个组件的结构核对通过。Docker 待验收多分组状态、两类静默、连续触发与恢复、租约竞争、邮件送达和历史心跳对账。[账号可用性](../src/accounts/ops_stats.rs) · [后台评估](../src/settings/ops/evaluator.rs) · [心跳迁移](migration-report.md)

0714–0715 管理面板的告警规则、历史事件与静默已接入八个方法与路径。管理员可编辑规则、分页筛选事件、查看详情、手动解决及按范围设置静默。规则列表保留固定版本安装的八条规则，包含新表单不再接受的两条延迟指标。迁移可保留旧实例删光规则的状态，事件和静默的历史引用独立于当前规则。后台告警评估与邮件发送另行实现。[规则](../src/settings/ops/rules.rs) · [历史与静默](../src/settings/ops/events.rs) · [迁移记录](migration-report.md)

开发检查覆盖 Rust 格式、库及二进制的全特性编译和 98 个视图、247 个组件的结构核对。Docker 阶段需验证原界面、访问控制、时间范围及相同时间的游标翻页、重复解决、删除规则后的历史、三张旧表的源目标对账及恢复。事件时间筛选的非法起止时间返回 400 并指出字段；固定版返回 Go 时间解析器的错误文本。

0713 接入渠道状态页的错误分类。按当前功能开关、角色、配置范围、模型筛选和指标覆盖区间读取分类版本 1 的计数。普通用户可看占比和忽略标记；管理员另可看计数、状态码和分组后的脱敏样本。样本仅取每个请求最新的合格错误，再按固定版先取频次前 400 个组合、筛选显示模型、每类至多五个的顺序处理。比较新旧事件时考虑所选时间窗之外的后续记录。新采集的网关样本与旧库样本分别处理；旧库采集、回读及回退条件见迁移记录。Rust 格式、库与二进制的全特性编译、SQLite 查询编译及 98 个视图和 247 个组件的结构核对通过。真实旧库的 PostgreSQL 查询、HTTP 权限、回退与性能均待 Docker 验收。[分类与样本查询](../src/channel_monitor/errors.rs) · [待运行契约](../src/channel_monitor/errors/tests.rs) · [迁移记录](migration-report.md)

0712 接入渠道监控矩阵的管理员、登录用户和免登录查询。支持按平台、平台与分组、平台与模型、平台与分组及模型四种方式展开。每行独立计算总览和趋势，保留配置内无流量的分组与模型，公共接口按 IP 限流并执行可见性开关。请求的分组与管理员配置无交集时，Rust 对空行和指标都执行分组范围过滤，返回空矩阵。固定版 Go 的空行生成在该边界会回退到全部活动分组；此项差异列入 Docker 验收。[矩阵投影](../src/channel_monitor/overview/matrix.rs) · [公共限流](../src/settings/rate.rs)

0711 接入登录用户、管理员的渠道状态快照和模型查询。快照使用用量与错误共同覆盖的窗口，按显示精度绘制趋势；7 天、14 天窗口将小时数据合并为两小时。模型查询保留已配置且无流量的模型，按原规则合并其他型号。计分时使用请求量、剔除忽略类别后的错误率、首个 Token 延迟及缓存命中率。先计算健康评分，再按访问入口返回指标。登录用户的快照屏蔽运营计数、配置的分组与模型清单，吞吐率由独立开关控制。[查询](../src/channel_monitor/overview.rs) · [评分](../src/channel_monitor/config/health.rs) · [Docker 待执行用例](../src/channel_monitor/overview/tests.rs)

0711–0712 沿用 SQLite 0284，未修改数据库和前端。开发检查包括 Rust 格式、库与二进制的全特性编译、SQLite 对 18 个查询形态的 EXPLAIN 编译，以及 98 个视图和 247 个组件的结构核对。Docker 需核对三种入口、公开开关与限流、显示精度、忽略错误、延迟分位数、模型归并、空行、评分和迁移前后的查询结果。

0708–0710 已运行并通过 `cargo fmt --all -- --check` 和 `cargo check --lib --bins --all-features --locked -j 2`。页面结构核对覆盖固定上游 98 个视图、247 个组件，缺失或为空 0 个。已编写分钟与跨精度重算、排行权限与本人位置的用例，留到本地 Docker 执行。

0710 接入原渠道状态页的用户排行。按实际覆盖的时间窗、启用的平台、分组与显示模型筛选，返回请求数前十名并补充本人。没有流量的本人排名为 0。同请求数按用户 ID 排序，使 SQLite 重复查询结果稳定。管理员入口保留身份与运营计数，用户入口对他人匿名，沿用隐藏吞吐和隐藏排行开关。错误率按分类忽略比例调整，延迟分位数从对应用户的直方图读取。待 Docker 核对不同角色、筛选、排名、缺失历史与迁移后的数据。[排行](../src/channel_monitor/ranking.rs) · [覆盖区间](../src/channel_monitor/window.rs)

0709 接入真实网关流量的分钟聚合与固定区间汇总。首次计算最近两小时，之后按进度补算停机时段、刷新最近十分钟并回填历史。后台在 SQLite 事务内更新指标、用户指标、错误类别、延迟直方图和覆盖进度。12 小时和 1 天的汇总在常规十分钟刷新落在同一桶内时延后，历史长窗口和边界会触发重算。Docker 待核对首次回填、停机恢复、重复计算及保留期。[聚合任务](../src/channel_monitor/aggregate/mod.rs) · [固定区间](../src/channel_monitor/aggregate/rollups.rs)

0708 增加 SQLite 0284，迁移时从同一旧库快照采集合格运维错误的分类与去重信息，包含没有归属用户的错误。原诊断文本只在源库分类时使用；候选库记录分类、统计维度和重算所需的请求标记。0283 候选升级后可继续读取原聚合，要完整重算须重新采集旧库。[迁移记录](migration-report.md)

0705–0707 已通过 Rust 格式和全特性编译检查，前端结构核对覆盖 98 个视图、247 个组件。以上检查计入开发记录，Docker 功能验收仍为 0/2。

0707 渠道状态页的筛选项已接入用户与管理员路由。使用当前配置和用量、错误共同覆盖的时间段统计平台、分组及模型。支持分钟数据和长期汇总表，7 天、14 天的筛选项按已保留的小时数据计数。保留固定版平台与模型组合值和仅配置、无流量的可选项。管理员可读取请求数，普通用户按原接口返回 0。[筛选项实现](../src/channel_monitor/dimensions.rs)

0706 接入四类历史监控数据。旧库的分钟表、固定时间汇总表和聚合进度共九张表，在候选库中逐行核对，分别报告源目标数量。SQLite 用区间长度区分分钟和汇总数据。新流量的滚动聚合、补录、清理及其并发行为仍待实现。[历史迁移](../src/bin/easyapi-users/monitor_history.rs)

0705 渠道监控的功能开关和配置编辑已接入原管理页。保存时在同一数据库事务内校验管理员权限、开关和旧版本号。读取和保存分别遵循上游的健康阈值默认值与平台列表规范化规则。候选迁移保留配置原文、修改人、时间及版本。源码格式和全特性编译检查与 Docker 功能验收分别记录。[监控配置](../src/channel_monitor/config.rs) · [管理页](../frontend/src/views/admin/ChannelMonitorFeatureSettingsView.vue)

本轮（0703–0704）已通过 Rust 格式、库和二进制的全特性编译检查。前端结构核对覆盖固定版 98 个视图及 247 个组件，缺失 0 个。功能及迁移演练留待全量重构后的本地 Docker 验收。

0704 接入用户「可用渠道」。管理端分别保存启用和用户可见开关。原用户页面按当前可绑定分组筛选渠道；订阅分组要求有效订阅，专属标准分组要求授权。普通分组仅展示本平台，复合分组按渠道内的模型平台展开，无模型时保留空平台段。渠道名、分组名称和模型按上游各自规则排序，个人倍率沿用原页面的独立接口。[用户查询](../src/model_channels/available.rs) · [上游页面](../frontend/src/views/user/AvailableChannelsView.vue)

0703 接入旧渠道数据到候选库。从同一只读快照采集七张表，按原顺序投影主价卡、账号统计规则及各自的价格分档，保留 UUID、十进制价格和渠道时间。候选库逐渠道回读配置与绑定，再核对七类记录的独立总数。真实导入、价格展示与计费等待 Docker 验收。[迁移投影](../src/bin/easyapi-users/model_channels.sql) · [写入与对账](../src/bin/easyapi-users/model_channels.rs)

0702 接入模型广场。网页沿用原有功能管理与设置入口，支持分别启用模块、发布给用户、要求登录和保存价格说明。查询从同一 SQLite 快照读取访问权限、分组、个人等级折扣和渠道配置。匿名访客可查看公开订阅分组；取得授权或持有有效订阅的登录用户可查看对应专属分组。展示仅含用户可见字段，分组价格覆盖、图片档位、分平台模型合并与 LiteLLM 参考价分别计算。格式与全特性编译检查通过。旧渠道及价卡的完整迁移仍待实施，真实页面和价格在 Docker 阶段验收。[广场查询](../src/model_channels/plaza.rs) · [分组可见性](../src/groups/plaza.rs) · [上游聚合规则](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/channel_plaza.go)

0701 接入登录条款。管理员可按原设置表单保存开关、弹窗或勾选模式、更新日期及有序 Markdown 文档。后端对文档 ID、标题和正文使用固定上游的规范化规则，公共设置返回条款修订号。原登录和注册页用该修订号匹配浏览器已有的确认记录，法律文档页按 ID 读取正文。本轮运行 Rust 格式和全特性编译检查。旧修订号逐字节比对、实际确认及跨版本重确认均待本地 Docker 验收。[Rust 实现](../src/settings/login_agreement.rs) · [固定上游](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/setting_public.go)

0700 接入自定义菜单页面。管理员保存原平台表单时提交的菜单、主题、站点展示、表格分页和自定义端点按原字段写入 SQLite。普通用户的公共设置过滤管理员菜单。正文读取要求有效登录会话，图片请求按菜单可见性独立判断，目录列表沿用管理员合规确认。文件目录读取原定价配置的 `data_dir/pages`。旧库候选迁移增加 11 个平台设置键并逐条回读。Docker 待验收场景包括保存与排序、两种 Markdown 配置格式、两种角色的正文和图片、缺失和过大文件、旧设置及文件恢复。[页面接口](../src/pages.rs) · [设置读写](../src/settings/platform.rs) · [固定上游](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/handler/page_handler.go)

0699 接入普通 OpenAI OAuth 主账号的 Messages 文本和客户端函数转发。沿用现有分组派发权限、型号规则、账号访问令牌刷新和代理配置，通过固定的 OAuth Responses 端点出站。转换保留全量历史和工具调用 ID，按实际出站参数预留额度，并复用 Messages 同步、流式计量和结算。会话标识按上游账号身份派生；服务端保存上游返回的回合状态，按账号、个人 Key 和会话隔离。缺少上游账号 ID 的旧记录在受理事务中取得或创建持久会话命名空间。客户端自带回合状态的来源处理、强制指令模板、特殊凭据／影子账号、Grok 与媒体出站仍在待办中。本次后端库及二进制通过 `cargo check --lib --bins --all-features --locked`；实际端到端行为在全量重构后的 Docker 验收中核对。[账号选择](../src/accounts/openai_ws.rs) · [转发与计量](../src/personal_keys/gateway/responses_ws/http/dispatch.rs) · [请求变换](../src/personal_keys/gateway/responses_ws/http/oauth.rs)


0698 接入 OpenAI API Key 的 Messages 无标识续接与长历史重放。本批实现共 4 项，已完成 4 项、未完成 0 项，完成率 100.0%。

| 任务 | 实施记录 |
| --- | --- |
| 对话历史识别 | 没有显式会话、有效元数据或临时缓存标记时，从入站 JSON 的 system 和消息原文生成固定版摘要。按上游账号和个人 Key 查找最近成功对话的最长匹配前缀。 |
| 长对话与客户端工具 | 初次调用和旧 ID 失效重试取最近 12 条原 Messages 消息。若边界截断工具调用或结果，向前扩展直至所有成对记录都保留；上游明确不支持续接后使用完整历史。 |
| 上游任务工具提示 | 按最终输入排列开发者消息、兼容提示与本轮内容。完整历史、裁剪、续接与恢复都复用同一提示，计费预留覆盖两种恢复请求。 |
| 进程内索引 | 成功回执更新最近使用顺序和摘要前缀。会话与前缀索引分别采用固定上游的 16,384 条上限，按 sticky_response_id_ttl_seconds 过期。失败的首次请求无需占用已绑定会话的名额。 |

下一流程是原 OpenAI 分组下的 OAuth Messages 调用，核对选号、原版请求变换、会话标识与 turn-state 传递、同步／流式计量。多账号调度与其他供应商仍在完整范围内。[摘要索引](../src/personal_keys/gateway/responses_ws/http/messages_session/digest.rs) · [重放规则](../src/personal_keys/gateway/responses_ws/http/messages_session/replay.rs) · [固定上游](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/openai_gateway_messages.go)

0697 接入 OpenAI API Key 的 Messages → Responses 多轮会话。实现共 3 项，已完成 3 项、未完成 0 项，完成率 100.0%。

| 本批任务 | 实现与边界 |
| --- | --- |
| 识别显式会话、Claude metadata 和 ephemeral 缓存标记 | 上游请求体使用原版派生的缓存键，session_id 使用调用方 Key 隔离后的 UUID。客户端传入 conversation_id 时同步替换。 |
| 用成功回执续接下一轮 | 进程内按上游账号、个人 Key、会话定位 response ID。同步或流式取得可计量的成功回复后绑定，续接时保留最新输入及关联的工具调用。并发晚到回执按版本检查。 |
| 处理失效或不支持的响应 ID | 明确的 400／404 失效诊断触发同账号重放一次。明确不支持时，在绑定有效期内停用续接。重复发送共用按完整请求估算的预留。有生成迹象或诊断不完整时，留下待核回执。 |

0697 的初始缓存容量为每个网关实例 4096 个会话，读写按原版 sticky_response_id_ttl_seconds 的配置期限生效，默认一小时。缺少上述会话信号时的原始对话摘要匹配、首次重放的 12 条历史窗口及工具提示仍待实施。OAuth、Grok 与其他模块继续列入完整验收范围。[会话实现](../src/personal_keys/gateway/responses_ws/http/messages_session.rs) · [固定上游](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/openai_messages_continuation.go)

0696 接入 OpenAI 分组到 API Key 账号的 Messages 文本调用。每次选号先应用分组精确或家族规则，分别核对候选对选号型号的支持、所选账号对请求型号的映射。未配置家族目标时，Opus 使用 gpt-5.6-sol，Sonnet 使用 gpt-5.3-codex，Haiku 使用 gpt-5.6-luna。账号协议探测及强制模式决定 Chat 或 Responses 出站。账号推理强度可覆盖请求，分组上限仅应用于显式或账号配置的强度。数据库 0277 允许该路径保存原生 OpenAI 平台与真实出站，继续按 Messages 请求标记去重。[账号选择](../src/accounts/openai_ws.rs) · [请求转换](../src/personal_keys/gateway/responses_ws/http/provider_messages/openai.rs) · [固定上游映射规则](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/openai_messages_dispatch.go)

后续继续原版针对 GPT/Codex 多轮 Messages 的缓存键、历史裁剪与续接，随后覆盖 OAuth 会话变换、Grok、其他协议和媒体路径。生产流量切换与两类旧数据迁移仍待全量重构后的 Docker 演练。


0695 接入第三方 API Key 的 Messages → Responses 文本和客户端函数路径。同步及流式调用均向上游请求 SSE；同步客户端等待终态并汇总输出项，流式客户端收到 Messages 的开始、内容块、增量与终止事件。转发时按账号映射型号，保留历史函数 ID 和可回放的推理签名。按实例最小输出上限构造请求，沿用固定上游 API Key 的 Accept 白名单及账号覆盖。计量接受终态 response.usage 或事件顶层 usage，结算后才发送完成。已输出后断流或缺少最终用量时保留回执待核。[Rust 回包](../src/personal_keys/gateway/responses_ws/http/provider_messages/responses_reply.rs) · [固定上游](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/openai_gateway_messages.go)

下一流程为 OpenAI 分组独立的 Messages 派发，核对开关、精确型号映射、Claude 家族默认型号、账号协议与用量归属。OAuth、Grok、多模态输入和托管工具计价继续纳入全量实施及 Docker 验收。

0694 接通第三方 API Key 账号的 Messages → Chat Completions。选号按实际模型和账号协议处理。转换时将工具结果紧随对应的助理调用，保留工具历史中的明文推理；按实例下限发送 max_completion_tokens。智谱的显式 effort 依据目标 GLM 型号转换。同步回包使用首个 choice；流式回包将思考、文本及工具参数写成 Anthropic 事件，工具名延迟到达时缓存已有参数。发送 message_stop 前持久化用量，缺少覆盖最终输出的用量时留下待核回执。[请求](../src/personal_keys/gateway/responses_ws/http/provider_messages/chat_request.rs) · [回包](../src/personal_keys/gateway/responses_ws/http/chat/messages_reply.rs) · [固定上游](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/pkg/apicompat/chatcompletions_anthropic_bridge.go)

下一流程是第三方 Messages 经 Responses 协议的出站与回包。OpenAI 分组自己的 Messages 派发型号策略、Grok、其余媒体及托管工具仍在重构范围内。

0693 接入第三方 API Key 的原生 Messages 文本请求。直接供应商分组可用；复合分组先应用组内模型转发，再按 messages 规则解析目标，在调度前校验原分组的授权。账号映射后才选择出站协议，保留历史 thinking 签名、工具 ID 和客户端 stream 选项。智谱 GLM-5.3 将显式 effort 转为供应商值；四家国产平台修复 input_schema 中的根 type:null 与 required:null。Ollama Cloud 的 DeepSeek 请求按实际出站地址读取账号输出上限。[固定上游](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/openai_gateway_messages_anthropic_native.go) · [Rust 适配](../src/personal_keys/gateway/responses_ws/http/provider_messages.rs)

同步路径读取完整 JSON 后核算；流式路径逐帧转发，将 message_stop 留到用量持久化后交付。若缺少终止帧或最终输出用量，回执留待对账。下一项是 Messages 入站经 Chat 协议出站的请求、回复与计量，其后接入 Responses 协议。其余供应商、媒体和托管工具仍在完整验收范围内。[回复与结算](../src/personal_keys/gateway/responses_ws/http/chat/anthropic.rs)

0692 扩展 Anthropic 账号的原生 Messages 入站。固定版价格文件内全部 26 个 Claude ID 的 max_input_tokens 和 max_output_tokens 已与 Rust 型号表核对，原 Fable 和 Mythos 的共享上下文上限继续按使用页配置。分组、渠道与目录报价沿用受理快照。相同型号的短名及日期名归属用于核验普通回包和恢复扣款；渠道采用回包价时仍按实际声明取价。常用推理、工具增量、缓存期限及 effort 的 Beta 标记经过既有账号策略后进入计量路径。SQLite 0273 扩展缓存回执上限。[型号表](../src/personal_keys/gateway/messages/models.rs) · [升级脚本](../migrations/0273_native_claude_model_limits.sql) · [上游价格与上限](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/resources/model-pricing/model_prices_and_context_window.json)

下一批按固定上游 gateway.go 的平台分流接入国产和 OpenCode 账号的独立 Messages 入站。先处理原生 Messages 出站的直连组与复合组、供应商请求体处理、请求重试边界、真实平台和出站端点的回执，再处理 Chat 与 Responses 出站。Sonnet 5 和 5.5 的限额、特殊计价模式、其他媒体路径及剩余页面继续列入范围。[上游分流](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/openai_gateway_messages.go)

0691 接入 OpenAI API Key 透传账号的原生 Responses 客户端工具。请求存在顶层工具且包含客户端工具类型时才转换；单独声明命名空间沿用原协议。每次选号按原始请求重建映射，识别历史调用 ID 及已发现的工具。同步 JSON、聚合 SSE、实时 SSE 均从本次映射恢复客户端工具类型。实时流按调用缓冲函数参数，在自定义输入完成时发出对应事件，搜索参数随输出项交付；终态计量读取上游原始事件。已向客户端发出输出后遇到断流，使用已知响应 ID 和下一序号返回失败。[转发](../src/personal_keys/gateway/responses_ws/http/dispatch.rs) · [流式转换](../src/personal_keys/gateway/responses_ws/http/stream/client_tools.rs) · [固定上游](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/pkg/apicompat/responses_client_tools.go)

后续继续独立 Messages 入站、其他模型和平台的协议与计价、媒体输入及剩余页面。上述工具仅接入普通 HTTP 文本请求的明确路径。

0690 接入流式 Responses 经 Messages 账号的文本路径。相邻文本块共享一个助理输出项，每个分块分别发布 content_part.added、文本增量、文本完成及 content_part.done。工具、推理和文本输出项使用稳定 ID。客户端工具按本次请求映射还原。正常完成发布 response.completed，长度截断发布 response.incomplete，最终事件附已发布的输出以及合计用量。Messages 转换流随终止事件结束。[事件转换](../src/personal_keys/gateway/responses_ws/http/chat/responses/messages_stream.rs) · [固定上游转换](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/pkg/apicompat/anthropic_to_responses_response.go)

已开始向客户端写事件后，上游缺少结束依据时，沿用已发布的响应 ID 和序号发送 response.failed。客户端断开后继续读取 Messages 的最终计量，按原回执结算。[流式读取与结算](../src/personal_keys/gateway/responses_ws/http/chat/anthropic.rs)

后续接入 OpenAI API Key 原生 Responses 的客户端工具适配，核对同步、流式、命名空间、工具历史和错误返回。独立 Messages 入站的其他平台、Claude 专用推理签名、多模态及剩余模块继续纳入重构。

0689 接入同步 Responses 经国产或 OpenCode 的原生 Messages 账号。选号依据原账号配置与模型映射，上游请求使用 Messages 的凭据头、工具及对话块并要求 SSE。Rust 收齐后将推理、工具和文本整理成一份 Responses JSON，恢复客户端模型名、自定义工具、命名空间和客户端搜索。用量合计包括普通输入、读缓存和写缓存；未收到结束依据或计量未覆盖最后输出时保留待核回执。[转发](../src/personal_keys/gateway/responses_ws/http/dispatch.rs) · [原生工具适配](../src/personal_keys/gateway/responses_ws/http/response_input/native.rs) · [固定上游](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/openai_gateway_responses_anthropic_native.go)

下一项为同一路径的客户端流式 Responses 生命周期、断开后计量及失败收尾。Claude 专用推理签名、多模态、独立 Messages 入站与各模块最终验收仍在范围内。

0688 接入 Responses 经 Chat 账号的客户端工具搜索。声明顺序为顶层工具、additional_tools、可用的搜索发现。成功状态或缺省状态的搜索结果可扩充本次请求，原始结果同时作为工具历史传给账号；重复发现跳过，名称、命名空间或参数声明冲突返回 400。字符串简写按自定义工具处理。流式回包等待工具名确定类型，搜索参数随输出项收尾交付。[声明与历史](../src/personal_keys/gateway/responses_ws/http/response_input.rs) · [固定上游](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/pkg/apicompat/chatcompletions_responses_bridge.go)

下一流程为 Responses 经 Messages 协议账号的出站、返回转换及用量归属。OpenAI API Key 原生 Responses 透传中的函数工具适配、托管工具计价和媒体输入仍待接入。

0687 接入普通 Responses HTTP 经 Chat 账号的流式文本回复。供应商收到 include_usage，原客户端按序收到 response.created、输出项、增量和收尾事件。长度截断沿用固定上游的 response.completed，响应内状态为 incomplete。仅回报推理的回复补出助理文本。正常收尾先结算，再交付完成事件和 [DONE]；客户端断开后继续读取上游。缺少覆盖最后输出的用量、ID 冲突或没有结束证据时保留待核回执。[读取与结算](../src/personal_keys/gateway/responses_ws/http/chat.rs) · [事件转换](../src/personal_keys/gateway/responses_ws/http/chat/responses/stream.rs) · [固定上游](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/pkg/apicompat/chatcompletions_responses_bridge.go)

Responses 转 Chat 时合并顶层与 additional_tools 的客户端工具。命名空间子函数和历史调用共用 64 字节名称规则，超长名称在 UTF-8 边界截断并追加哈希。去重与撞名检查在出站前完成，返回时从本次请求的映射还原子函数归属。后续需补 tool_search 调用与发现结果、Responses 经 Anthropic Messages、独立 Messages 入站及多模态等剩余范围。

0686 接入 Responses 经 Chat 协议转发的同步文本请求。按账号配置与映射后的型号选择协议，按请求构造 Chat messages、工具与输出限制，再把第一条回复转换成 Responses 的 output 和 usage。国产非原生 Responses、非 Anthropic 模式使用 Chat，OpenCode 依据型号规则，OpenAI API Key 读取强制或探测模式。回报的型号在对外还原用户别名前记录，缺少有效用量的调用保留待核回执。[转发与受理](../src/personal_keys/gateway/responses_ws/http/dispatch.rs) · [同步回转](../src/personal_keys/gateway/responses_ws/http/chat/responses.rs) · [固定上游](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/openai_gateway_responses_chat_fallback.go)

下一项为相同路径的流式事件：按到达顺序产生推理、文本和工具 item，保持 ID 与 output_index 稳定，收尾时回传完整用量、长度终止状态和结束标记，处理断开后的结算。其后接入 Responses 经 Messages、工具命名空间、其他输入类型和独立 Messages 入站。

0685 接入 DeepSeek、Kimi、MiniMax、OpenCode 的原生 Responses HTTP 文本路径。复合规则使用 Responses 入站名称。显式指定原生协议的四家账号发送 store=false，移除服务端续接字段。普通 HTTP 遇到非空 previous_response_id 按原入口校验。回执核算使用实际平台的型号上限，保留供应商返回的 ID、型号声明及缓存计数。流式与缓冲读取的第三方回执均校验同一次响应的事件 ID 一致。OpenAI WS 保留原续接身份校验。[请求与回执](../src/personal_keys/gateway/responses_ws/http.rs) · [上游回执处理](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/openai_gateway_response_handling.go)

下一流程按账号实际协议把 Responses 请求转换为 Chat 或 Messages，回转为原客户端需要的 JSON 或 SSE。需保留真实出站路径、不同协议的缓存计价和重试身份。智谱、直接 Messages、多模态及其余页面仍在全量验收范围内。

0684 将国产供应商接入两条 Chat Completions 文本路径。选号后才按 payg/coding、保存的协议和 Responses 探测结果确定供应商地址。智谱沿用 Chat 与 Anthropic；Kimi 和 MiniMax 也可选原生 Responses。直连与复合分组均以实际账号平台准入、检查调度阈值、扣减平台额度并保存回执。Kimi 与智谱的原生 Chat 请求将 developer 角色转为 system。MiniMax 官网 M3 与 OpenCode Go/Zen 采用各自的上下文和输出上限。[账号与协议](../src/accounts/cn_protocol.rs) · [转发](../src/personal_keys/gateway/responses_ws.rs)

Kimi 套餐的并发 403 读取实例短冷却配置，窗口耗尽 403 取最近一个未来的 5 小时或周重置点，缺失时临时停调十分钟。套餐 429 的纯频率限制且已知用量低于 90% 时走原通用流程，窗口耗尽走快照冷却；余额不足的 402 或特定 429 留给余额巡检或冷却到期恢复。此次计价沿用固定 Go 的后备价，包括按 K2.6 计价的 kimi-for-coding。型号上下文与输出限制按固定目录逐条核对。[窗口判断](../src/accounts/openai_health/cn.rs) · [费率](../src/personal_keys/gateway/tariff.rs) · [模型目录](https://github.com/anomalyco/models.dev/tree/1d451ccc62d94439efb59214c576db0b7481d427)

后续将独立 Responses 入站按目标账号协议转发并保留真实入站与出站。直接 Messages 入站、多模态计价、目录其余型号、其他平台及页面流程仍在全量范围内。

0683 接入原 GET `/api/v1/admin/cn-providers/accounts/{id}/quota`。按账号模式和地址选择供应商，使用原授权头和代理。在后台巡检中先处理按量余额，再以最多四个并发刷新活跃国产 coding 账号；管理员暂停调度的活跃套餐账号仍能刷新窗口。OpenCode Go 的此入口与网页订阅用量刷新各自保存原格式。[请求与快照](../src/accounts/cn_balance/quota.rs) · [周期巡检](../src/accounts/cn_balance/scheduler.rs)

阈值判断读取 Kimi、智谱、MiniMax 的额度窗口；月度阈值只适用于 Kimi 与 OpenCode Go。国产供应商完整模型调用及从网关选号触发阈值判断仍需随对应平台接入。智谱、MiniMax 通过解析主机名识别官方域名，第三方地址路径中出现品牌域名不会触发携带账号 Key 的探测。供应商业务错误正文以不含凭据的错误提示返回。[调度判断](../src/accounts/scheduling_threshold.rs) · [入口契约](../tests/auth_http/account_connection.rs)

下一流程为用户 Key 从国产供应商分组发起文本调用，核对原协议选择、模型映射、配额与回执。Docker 功能验收和两类迁移演练均在全量实施后执行。

0682 接入 Kimi 和 DeepSeek 按量余额。完整管理权限、同账号并发查询合并、外部请求超时和事务内身份复核覆盖手动刷新。周期任务默认十分钟检查一次，阈值默认 0.5，停调持续两个周期。手动刷新只写快照。非成功 HTTP 结果省略供应商原始正文，畸形成功响应返回 502，身份或快照已变化时拒绝覆盖。下一项为 Coding Plan 滚动配额和后台巡检。[余额契约](../tests/auth_http/account_connection.rs) · [周期任务](../src/accounts/cn_balance/scheduler.rs)

0681 接入 Chat → 原生 Anthropic Messages 的文本流程。按实际账号决定地址、凭据头及模型上限。OpenCode Go 的 MiniMax M3 总上下文为 1,000,000，最大输出 131,072。Zen 对应为 512,000 和 128,000。价格依据固定版上游 billing_service.go，模型上限参考固定版模型目录。[计价](../src/personal_keys/gateway/tariff.rs) · [Go 型号目录](https://github.com/anomalyco/models.dev/tree/1d451ccc62d94439efb59214c576db0b7481d427/providers/opencode-go/models) · [Zen 型号目录](https://github.com/anomalyco/models.dev/tree/1d451ccc62d94439efb59214c576db0b7481d427/providers/opencode/models)

已为文本、工具历史、同步及流式回复编写契约。客户端断开时读取上游终止用量；上游缺少结束证据或计量不足时保留待核回执。用量与计费冻结缓存时长，按有效报价分档计算，并在明细超过总量时按比例封顶。[流读取](../src/personal_keys/gateway/responses_ws/http/chat/anthropic.rs) · [定价契约](../src/personal_keys/gateway/tariff/group_tests.rs)

下一项是原账号列表的国产供应商余额探测及停调恢复，继续补齐其余供应商协议、型号、媒体与页面操作。完整重构后启动本地 Docker，逐模块验收并记录每轮计划、逐项实际结果和复测。

0680 接入 OpenCode Go/Zen 的 Chat 和 Responses 文本出站。根据账号模式、映射后的模型和有序规则选择协议及地址。原生 Chat 接收 Responses 形状的文本输入时，保留连续工具调用所属的助理轮次，按调用顺序放置结果。会话优先使用请求头与原始输入中的标识。402 余额不足进入可恢复停调；429 先读取账号额度快照中最早的未来重置时间。主动阈值停调取达标窗口中最晚的未来重置时间。[输入转换](../src/personal_keys/gateway/responses_ws/http/response_input.rs) · [窗口判断](../src/accounts/scheduling_threshold.rs)

GLM 四个型号按固定上游 billing_service.go 的分支选基础费率。模型上限取固定版本的模型目录与供应商说明。5.1 总上下文 200,000，5.2、5.3 与 5.3-Flash 为 1,000,000，最大输出均为 131,072。Flash 的多模态输入单列待办。[费率](../src/model_channels/catalog/fallback.rs) · [模型目录](https://github.com/anomalyco/models.dev/tree/1d451ccc62d94439efb59214c576db0b7481d427/models/zhipuai) · [智谱说明](https://docs.bigmodel.cn/cn/guide/models/text/glm-5.3)

下一项是 Chat 入站到 Anthropic Messages 的请求转换、流式终止、取消及缓存用量归属。其余 OpenCode 型号、上游余额探测、其他平台及原页面流程继续按固定提交实施。Docker 功能验收和两类导入演练留到全量重构完成后。

0679 接入 Chat 入站到 DeepSeek API Key 的文本请求。直连分组使用自己的平台，复合分组使用命中的 Chat 规则。选号、渠道限制、响应报价和平台额度沿用同一归属。按账号协议向原生 Chat 或无默认版本前缀的 Responses 端点发送；原生 Chat 的助理历史补齐缺失的 reasoning_content，出站剥离重复的 [1m] 后缀。分时价格仍取固定上游目录，Flash 和 Pro 文本计量采用 1M 上下文、384K 输出上限。输出上限以供应商说明补充，费率以固定提交为准。[实现](../src/personal_keys/gateway/responses_ws.rs) · [模型上限来源](https://api-docs.deepseek.com/quick_start/pricing)

下一项为 OpenCode 的按模型协议分流，并继续接入原生 Anthropic 出站、其他平台、余额探测与恢复。全量实现后再进行本地 Docker 功能验收、两类旧数据导入演练和账务对账。

0678 接入 OpenAI 的 Chat → Responses 文本路径。每次选号后决定协议，支持普通 API Key 和已接入的 Codex OAuth 账号。普通 Chat 入参强制上游流式返回，兼容将 Responses 的 input 提交给 Chat 端点的客户端。保留函数结果配对、推理内容、响应格式和缓存会话。普通 API Key 使用转换后的输出上限预留额度；OAuth 去除上限时按型号上限预留。已拒绝的请求可换协议重发，复用同一回执及幂等标识。[调度与预留](../src/personal_keys/gateway/responses_ws/http/dispatch.rs) · [请求转换](../src/personal_keys/gateway/responses_ws/http/chat_bridge/request.rs)

下一步继续核对跨平台 Chat 路由，优先接入按供应商协议分流的账号及复合分组。兼容上游的媒体输入计价、专属工具和特殊凭据仍在范围内。OAuth 真实认证、混合账号切换、迁移演练和页面操作留待全量 Docker 验收。

0677 接入原生文本 Chat Completions。复用账号探测策略，按实际出站地址处理版本路径，换号时从原始消息重建请求。流式请求强制上游返回用量，保留其他流选项；按最后一份有效计量结算。用户 Key 的重复请求识别区分 Chat 与 Responses，两个 Chat 别名共享身份。已提交上游的未知费用保留回执待核对。[账号选择](../src/accounts/openai_ws.rs) · [转发与计量](../src/personal_keys/gateway/responses_ws/http/chat.rs)

下一步接入固定版默认的 Chat → Responses 路径。重点覆盖普通 API Key 和 OAuth 的选号差异、工具调用与推理内容往返、同步客户端读取上游 SSE、流式失败和取消；再补其他平台与多模态计价。旧用户和账号导入演练及全页面回归仍按全量完成后的计划执行。

0676 接入分组动态优惠从配置到结算的流程。分组创建和编辑接受绝对时间窗以及旧版每日时段，按固定版 NormalizeDynamicRateRules 保存。省略或传 null 保留原配置，空数组清空。旧每日时段可读取与替换，网关参与计价的是生效的绝对时间窗。选取规则时检查滚动七日消费及个人用量，先按系数、再按 ID 升序。[配置处理](../src/groups/update/discounts.rs) · [规则选择](../src/groups/rates.rs)

Messages、Responses HTTP 首次受理保存胜出规则及静态倍率，HTTP 换号保留规则身份，WebSocket 每回合重选。SQLite 写事务按充值与赠金净余额、个人剩余额度及账号计量成本分配折扣，余额不足以覆盖的部分按静态倍率结算。仅订阅请求的折扣可用钱包金额为零。免费 Priority 的用户标准费用、账号统计成本、上游账号配额分别按固定版计价依据计算。旧 shared_quota_amount 按用户独立生效。恢复使用原报价及规则，读取结算时的余额与已用量。[受理](../src/personal_keys/gateway/messages.rs) · [结算](../src/personal_keys/gateway/settlement.rs)

下一阶段接入用户 Key 的 Chat Completions，两条原路径为 `/v1/chat/completions` 和 `/chat/completions`。按固定上游路由区分平台及复合分组，覆盖请求转换、同步与流式用量、取消和原账务回执。此前接入的管理员账号连接测试属于另一个入口。其他协议、原页面流程、旧用户与账号导入演练继续列入全量验收。

0675 接入已支持原生文本型号的订阅 Key 计费，涵盖 Messages 同步和 SSE、Responses HTTP（含 compact）以及 WebSocket 的独立回合。在当前授权事务中按用户和分组读取有效订阅，回执冻结订阅 ID。HTTP 换号时核对原订阅，WS 下一回合重新鉴权。订阅请求接受原有的周期额度和并发检查。钱包预算仅累计钱包请求。[准入与回执](../src/personal_keys/gateway/messages.rs) · [周期额度](../src/personal_keys/gateway/eligibility.rs)

对照固定提交的 gateway_usage_billing.go、usage_billing.go 和 usage_billing_repo.go。统一命令在记账前把实际费用舍入至八位小数，订阅累计值保留原有十位精度。按订阅 ID、用户、分组、有效期及删除状态复核后，同一事务更新三项周期用量、流水、Key 额度、适用的账号计量和用量记录。订阅被替换或过期时，正额回执保留待对账，启动恢复继续处理其他回执。回包报价采纳依据上游 responseModelBillingAdoptable 比较舍入前的基础价，极小正价仍可在实际扣费时舍入为零。[结算](../src/personal_keys/gateway/settlement.rs) · [报价比较](../src/personal_keys/gateway/tariff/group.rs)

下一步继续接入分组动态费率。重点核对受理时的规则快照、结算时个人和共享额度分配、充值余额对折扣的约束，以及失败恢复后的实际倍率。其他协议、页面行为和用户与账号迁移对账继续纳入全量验收。

0674 将 Fable 5.2 与 Mythos 5.2 接入原生 Messages。请求和回执使用账号映射后的型号校验上下文和输出，渠道仍可按原规则选取计价名。普通转发按照固定版本 gateway_forward.go 和 gateway_request.go 处理助理的历史推理块；透传与 count_tokens 分别沿用各自的转发路径。固定上游的 validateClaudeOpus55Request 仅在测试中调用。原生转发因此让上游处理采样组合及 between_tools 的拒绝。[网关](../src/personal_keys/gateway/messages.rs) · [契约](../tests/auth_http/messages.rs)

下一步优先接入订阅 Key 的付费文本请求。现存准入已可检查有效订阅和周期额度，Messages 与 Responses 的付费入口仍显式拒绝订阅。需贯通受理时绑定订阅 ID、按实际费用写入周期用量、幂等结算及用量页账务类型，并覆盖换号、流中断、订阅更换和重启恢复。其他协议及原用户与账号数据迁移对账继续列入全量范围。

0673 接入 Fable 5 与 5.1 的原生 Messages 调用。按账号映射后的实际型号校验请求和回执，普通 JSON、SSE 和中断流使用同一组额度。对照固定版本 UseKeyModal.vue 的 1,048,576 上下文与 128,000 输出上限；上下文含普通输入、缓存读、缓存创建及输出。支持用户消息中的 PDF 文档块。裸回包型号、出站型号与用来结算的报价分别保存。两款模型的原生回执均要求冻结报价。[网关](../src/personal_keys/gateway/messages.rs) · [恢复](../src/personal_keys/gateway/settlement.rs)

0672 已接入 Fable 5.1 的 Token 推理倍率。分组或渠道显式配置优先，缺省时 max 使用三倍价，显式空倍率表取消默认加价。历史账单由受理报价恢复。[定价](../src/personal_keys/gateway/tariff/group.rs)

0671 已接入 DeepSeek 的分时目录报价，保留实例逐字段覆盖，并按受理时刻冻结客户及需要的账号目录报价。[目录](../src/model_channels/catalog.rs)

0670 已接入原生文本路径的 response_model 渠道选价。只有确定可识别、无声明冲突且满足价格与来源约束的回包报价才可采用，实际采用的报价随计量回执写入 SQLite 0260。管理员用量读取审计字段，钱包恢复读取冻结的报价。[采用规则](../src/personal_keys/gateway/tariff/group.rs) · [迁移](../migrations/0260_response_price_quote.sql)

下一阶段继续对齐其他 Claude 原生型号的请求限制、内容块和恢复行为，订阅调度、用户及账号导入对账继续在全量范围内。

0669 让管理员用量接口读取网关实际观察到的回包型号。每次请求或 WS 回合独立记录，Responses 优先取终止事件的型号。历史回执的计量校验沿用旧字段，新回执另存计量型号。下一步接入 response_model 渠道选价，处理冲突、报价来源与恢复。

0668 接入渠道 upstream 来源。固定上游 gateway_scheduling.go、gateway_forward.go 与 openai_gateway_scheduling.go 均在候选账号循环内检查映射结果。Anthropic 用调度分组与该账号对调度请求的映射检查限制，来源分组负责 Messages 计费。OpenAI 按渠道转发目标、账号转发、透传、OAuth 型号归一与旧 compact 映射解析候选。HTTP 重选账号时重新筛选；WebSocket 第一次选号和拨号后复核时使用渠道限制。[Anthropic 选号](../src/accounts/dispatch.rs) · [OpenAI 选号](../src/accounts/openai_ws.rs)

计费遵循 forwardResultBillingModel、gateway_usage_billing.go 和 openai_gateway_usage.go。Messages 优先采用交给账号转发前的请求型号，再按原规则回退。普通 Responses HTTP 优先采用转发结果的 BillingModel，可能与压缩后出站型号不同；WS 文本以该回合的原始请求型号取价。命中分组或账号转发的 Responses 只用具体出站型号。来源、配置和目录快照沿用原受理与恢复机制。[Messages 准入](../src/personal_keys/gateway/messages.rs) · [Responses 选价](../src/personal_keys/gateway/responses_ws.rs)

后续接入 response_model 的成功回包计费，核对一条回复中声明冲突、型号价格来源、媒体请求、降价上限及恢复时的原始费用依据。其余协议、订阅和导入对账继续按全量范围实施。

0667 接入原生 Responses 已支持文本型号的实例计价。HTTP 在同一请求内共用目录快照，WebSocket 在新回合读取现行目录，拨号后复核准入。客户卡和出站账号卡分别保存。目录价格缺项、Priority 分项、Flex、Ultrafast 促销截止时点、长上下文、短期和 12 小时缓存写依据固定版 pricing_service.go、billing_service.go 与 model_pricing_resolver.go 处理。GPT-5.6 静态回退和内嵌目录的长上下文规则分别保留。[报价实现](../src/personal_keys/gateway/tariff/group/openai.rs) · [回合准入](../src/personal_keys/gateway/responses_ws.rs)

后续接入渠道 upstream 逐账号限制及选价，再对齐 response_model 的成功回包计费。其他协议、订阅调度和迁移演练继续列入全量范围。

0666 将原生 Haiku 4.5 Messages 的结算接入实例目录。按固定版本的 gateway_usage_billing.go、model_pricing_resolver.go、pricing_service.go、billing_service.go 与 account_stats_pricing.go 核对。实际出站型号用于校验协议和用量上限；客户计费名称按渠道来源、复合分组与具体出站型号解析。分组卡优先于渠道卡。平坦 Token 卡继承目录中未填的字段，渠道区间独立从零起价，间隙使用目录基础价。账号规则、客户倍率前成本、出站目录成本按原渠道设定分别处理。[请求准入](../src/personal_keys/gateway/messages.rs) · [结算](../src/personal_keys/gateway/settlement.rs)

同一 HTTP 请求换号继续使用首次读取的目录和分组开关。准入同时持久化客户报价及实际需要的账号目录报价。普通输入、缓存读及创建共同参与阈值判断，输出使用自己的倍率；配置的长上下文档或最低有效 above_*k_tokens 档参与计算，分组可关闭。历史详情从原回执取价。协议目前支持已接入的 Haiku 4.5 原生文本与缓存。其他 Claude 型号的协议、计量上限及型号专属价格继续按固定基线接入。[长上下文档](../src/model_channels/catalog/context.rs) · [定价与预留](../src/personal_keys/gateway/tariff/group.rs)

下一步接入原生 Responses 文本的实例报价，覆盖请求型号与出站型号、优先等级、日期价、长写缓存、账号成本和 WebSocket 每回合重读。订阅网关、其他协议、用户与账号迁移演练继续在全量验收范围内。

0665 接入实例价格源。启动时从旧 YAML 的 pricing 段和对应 PRICING_* 环境变量读取配置，环境变量优先。先读 pricing.data_dir 下的 model_pricing.json，缓存可用时后台检查更新。缓存缺失或无效时尝试远端，再尝试 fallback_file。默认路径没有外部离线文件时，使用内嵌的固定上游目录字段。配置的价格主机、下载代理与直接连接回退沿用旧配置。[加载与刷新](../src/model_channels/catalog/runtime.rs) · [部署入口](../src/main.rs)

同名模型优先使用主目录，fallback_file 仅补缺失的有效条目。override_file 按字段作用于两种来源，还可增加独立型号；null 删除字段，显式零保持免费。DeepSeek 的输入、输出、读缓存三个覆盖字段分别记录。存在多项模糊匹配时按型号排序选取，原版部分查找依赖 Go map 顺序。两份本地层在构建前后内容一致才发布。远端正文校验且成功解析后按正文计算 SHA-256，并以临时文件替换缓存。远端或本地层刷新失败后，读者继续使用上次成功发布的目录。[价格字段合并](../src/model_channels/catalog/layers.rs)

默认每十分钟检查一次。有 hash_url 时比较远端哈希文件首个字段，未设置时按缓存年龄及 update_interval_hours 检查。remote_url 为空时继续检查本地文件。静态配置可通过 CONFIG_FILE 指向容器内的旧 YAML；pricing.data_dir 指向 EasyApi 的可写缓存目录，fallback_file 和 override_file 可使用只读挂载。[Compose 配置](../compose.yaml)

下一步将实例目录接入网关预留、分项扣费和回执恢复。须按受理时间冻结所用费率，核对同一 HTTP 请求换号、WebSocket 每回合和过期回执恢复；区分用户账单、账号统计及服务等级价。upstream、response_model、其他协议和全量数据迁移继续列入范围。

0664 接通原 PricingEntryCard.vue 使用的 GET /api/v1/admin/channels/model-pricing。该控件在首次添加模型且尚未填写文本价格时读取默认值，编辑器负责单位换算。接口先复核渠道读权限。目录保留原 174 个型号的八个价格字段和缺失状态，读取时处理精确名、提供商前缀、已知拼写及日期别名。报告图片输入、图片缓存读和图片输出，区分 1 小时价为 null 与缺省 12 小时字段。[离线价格目录](../src/model_channels/catalog.tsv) · [HTTP 契约](../tests/auth_http/channels.rs)

目录以固定上游离线文件为依据。系列回退取确定的目录行，固定上游 Go 在部分模糊查找中遍历无序 map，多候选异价时两端可能不同。内置提供商卡单独查找，避免把内置免费 SKU 和未知 SKU 混淆，也避免将内置卡加入按平台同步的离线列表。DeepSeek 按查询名称应用基础价策略。[系列匹配](../src/model_channels/catalog/family.rs) · [提供商内置价格](../src/model_channels/catalog/fallback.rs)

后续先补运行时价格源的加载、覆盖、刷新失败时保留上一次有效目录，再对齐网关按请求型号查价、预留与回执恢复。渠道编辑器的默认价格字段少于结算所需字段，接入计费时还需处理优先等级、缓存期限、长上下文和计费时点。

0663 接入原 ChannelsView 的「同步模型」读取流程及目录外别名的文本报价。固定上游的 SyncPricingModels 先校验平台，再按 LiteLLM provider 返回排序型号并排除退役项。Rust 从固定上游离线目录提取通过 parsePricingData 字段筛选的 174 组型号与提供商，复用渠道管理读权限。前端仍由原表单负责添加缺少的条目和保存编辑。当前数据来源为固定离线目录。远端刷新及 fallback_file、override_file 的覆盖和重载仍待接入。[目录与匹配](../src/model_channels/catalog.rs)

model_pricing_resolver.go 在找不到全局价格、但命中管理员配置时，从空 ModelPricing 开始填入单价。Rust 对此类分组卡和渠道卡分别冻结具体价格。未填单价为零，区间间隙也为零；关闭长上下文时仍采用首个有效档位。已覆盖的 Responses 全局计价型号可通过提供商前缀和大小写解析；出站型号及回执目录身份继续严格校验。命中尚未接入的全局费率时，补齐其自身基础费率仍是范围内工作。[报价](../src/personal_keys/gateway/tariff/group.rs) · [区间](../src/personal_keys/gateway/tariff/group/interval.rs)

下一步把双方共用的全局基础价格接入渠道表单默认价和网关报价，再完成 upstream 逐账号限制及 response_model 回包计费。

0662 接入 requested 渠道来源。按固定上游 gateway_forward.go、openai_gateway_usage.go、account_model_forwarding.go、gateway_usage_billing.go 与 openai_gateway_handler.go 复核。HTTP 以及 Anthropic 调度用当前调度请求名检查限制，WS 首次调度用传入调度器的渠道目标。HTTP 换号保留首次受理的计费来源、分组规则和渠道价格；原 Key 所在组负责客户报价，回退组负责可用账号选择。[渠道路由](../src/model_channels/repo.rs) · [Haiku 准入](../src/personal_keys/gateway/messages.rs)

Responses 普通 HTTP 先查请求名，未定价时依次查账号映射的计价名、渠道目标与实际出站名。透传与原生 WS 文本略过普通 HTTP 的账号计价字段。分组或账号转发命中后只取实际出站名。WS 首回合已有复合路由、且未命中分组转发时，按复合路由目标记录请求名；后续回合按当回合型号。拨号后再次准入，以最终受理时的报价更新连接上的计量依据。目录外按次卡使用独立报价快照，目录身份仍可用于核验实报用量及恢复。[Responses 选号与报价](../src/personal_keys/gateway/responses_ws.rs)

下一步补齐目录外别名 Token 价的基础费率查询、缺失分项和区间空隙，以及其他计价来源 upstream、response_model。还需覆盖运行期目录同步、订阅网关、其他平台协议和迁移对账。

0661 接入原 GroupsView 的 model_pricing 表单。固定上游 model_pricing_resolver.go 在同一型号上先匹配分组卡，Token 卡忽略自定义区间，按次卡按实报上下文选档。gateway_usage_billing.go 以用户 Key 的分组解析价格。对应的原生 Haiku Messages 调用读取来源分组的模型规则，回退分组用于选号；准入后换号沿用首轮受理的规则集。没有匹配的分组卡时继续查渠道及目录价。[分组价格匹配](../src/personal_keys/gateway/tariff/group.rs) · [准入与结算](../src/personal_keys/gateway/messages.rs)

分组或渠道的按次、图片、视频模式用于 Haiku 文本调用时均计一次，历史详情及筛选器保留各自的计费模式。Token 模式继承已接入的 Haiku 目录项，支持缓存读写、显式零价和推理强度倍率。下一步对照渠道 requested 计费来源在调度限制、改写前型号、组与账号转发、HTTP 换号和 WebSocket 回合中的取值；upstream、response_model 及目录外自定义别名继续保留。

0660 对照固定版 model_pricing_resolver.go、billing_service.go 和 account_stats_pricing.go，接入 Haiku 渠道客户定价。平坦 Token 卡继承 Haiku 目录中未填写的单价，显式零价有效。仅填缓存写价时，5 分钟与 1 小时使用同价。写入总数超过期限分项之和时，余量计入短期限；分项合计过量时按比例归一。上下文区间使用普通输入、缓存读和创建总量选档，空隙用目录价；关闭分组长上下文开关时使用起点最小的有效 Token 档。按次价按实际上下文选档。见 [Token 价格](../src/personal_keys/gateway/tariff/group.rs) 和 [区间解析](../src/personal_keys/gateway/tariff/group/interval.rs)。

默认渠道计费来源优先使用渠道目标，未命中映射时使用请求的计价型号。已识别目录型号可用自己的目录价；复合别名没有显式价格时回到具体出站型号。准入冻结费用依据，换号沿用受理时间计算分时价，恢复从回执读取。用户历史展示客户价分项，账号统计可使用单独的目录基数。后续仍需接入分组自定义价、其他计费来源，以及固定目录以外型号的完整候选回退。

0659 对照固定版 gateway_handler.go 的 Messages 与 CountTokens、gateway_count_tokens.go 的普通及透传分支、gateway_forward.go 的准入和响应改写。Rust 在实际调度分组检查渠道限制，来源分组决定付费请求的正文改写和用量归属。换号时沿用受理回执保存的渠道映射；新请求按当前配置解析。普通 Messages 的账号映射会将响应中的实际型号还原为转交账号前的型号，复合分组仍沿用其公开别名。见 [调度与正文处理](../src/personal_keys/gateway/count.rs) 和 [付费准入](../src/personal_keys/gateway/messages.rs)。

已接入的 Haiku 文本请求要求中间型号和出站型号均有可用目录价。匹配尚未支持的客户价格卡时会在发往上游前返回计费错误。下一步接入 Haiku 渠道客户报价，覆盖缓存读写和期限、余额预留与恢复，随后处理其他计费来源及目录外别名。

0658 接入原管理表单的 OpenAI 模型映射。依据固定上游 channel_service.go、openai_gateway_handler.go、openai_account_scheduler.go、account_model_forwarding.go 和 openai_gateway_usage.go。平台内按小写名称匹配，精确优先，尾部通配的目标按原样替换整段型号。复合分组先解析平台和路由。HTTP 将调度使用的请求型号与实际转发的渠道目标分别传给账号选择器；新建 WS 用渠道目标选号。若启用限制，按相应调度输入解析允许列表。HTTP 同一请求发生重试时保存首次渠道映射，WS 按回合更新。

在固定目录支持的原生 Responses 文本调用中，默认 channel_mapped 来源使用命中的渠道目标；命中组或账号 model_forwarding 时继续按实际出站型号计价。账号的常规 model_mapping 仍可改变出站型号。输出上限与回包模型校验使用实际出站型号。准入写入中间型号，恢复扣款使用已保存的报价。管理员用量列表根据回执重建箭头链，目标与出站相同时显示两段。

仍需接入 Anthropic 等平台的渠道映射、requested / upstream / response_model 来源，以及固定文本目录之外自定义别名的完整候选价回退。下一步核对 Anthropic Messages 的原请求选号、渠道改写正文、账号映射及 count_tokens 独立路径，补齐对应契约。

0657 接通固定上游 ChannelsView.vue 的 restrict_models 开关。依据 channel_service.go 的 checkRestricted、gateway_scheduling.go 和 openai_account_scheduler.go，在默认 channel_mapped 计费来源且渠道映射为空时，检查调度接收的型号。优先用实际平台的精确名称，再匹配尾部通配。仅允许列表匹配成功时继续选号，后续账号级转发不扩大允许范围。普通请求与 compact 共用入口。Anthropic 的 Claude Code 回退使用实际调度分组，复合分组使用解析出的具体平台。WS 在新连接选号时检查，后续回合复用该连接上的账号。

HTTP 首次被限制时按固定版的持久配置诊断 404 或 503。只查询所属平台中已激活、允许调度的账号及其模型配置。临时限速、过载或过期不影响此诊断。已有上游失败后再换号时保留原上游错误。WS 选号遇到限制以 1013 和上游原因关闭。没有创建计费回执的拒绝请求可在管理员放行后用原幂等键重试。见 [调度限制查询](../src/model_channels/repo.rs) 和 [账号支持诊断](../src/accounts/availability.rs)。

下一步接入渠道模型映射和计费模型来源。分别核对请求名、渠道映射名、账号出站名、上游回报名，覆盖按账号过滤、HTTP 换号和 WebSocket 回合快照。

0656 接入渠道账号统计规则。以固定版 account_stats_pricing.go、channel_repo_account_stats_pricing.go、channel_handler.go 及原渠道表单为依据。任一账号 ID 或分组 ID 命中即可进入规则；逐条检查模型，规则内精确优先，再按顺序选尾部通配。空平台适用于所有分组，复合分组使用其保存的平台。出站型号直接匹配，保留上游统计规则对型号名称的处理。

对当前原生文本调用，按次及图片统计卡每次取一份正的默认按次价。Token 统计卡以普通输入、输出、缓存读写之和选档，在空隙使用该卡的平坦价；使用实际推理强度倍率。缓存按对应平台的期限计价。命中首条适用规则但没有正金额时，回到渠道配置的客户基数或目录价。准入时验证可达用量的最大账号金额能以十位小数保存。HTTP 换号按冻结的规则集为新账号和出站型号重新匹配，恢复时读取 SQLite 保存的账号报价。见 [统计报价](../src/personal_keys/gateway/tariff/account_stats.rs)。

下一步接入渠道限制模型、模型映射与计费模型来源，核对直达路由、组合分组与切换账号时的出站和计费型号。默认模型价查询、目录同步、用户可用渠道及完整协议验收继续保留。

0655 接入渠道 Token 区间价。对照固定上游 model_pricing_resolver.go、channel.go 和 billing_service.go，按下界开、上界闭的区间选档，输出不计入选档长度。档位内采用该档的文本单价和上游缓存写入规则；间隙采用固定目录，应用父卡的实际推理强度倍率。分时倍率对两者都生效。分组关闭长上下文时固定使用起点最小的有效档。两种分档方式均跳过目录长上下文附加费。

准入分别计算可达档位和未覆盖区间的最高预留。受理时保存单价，HTTP 换号沿用首次读取的渠道配置和分组开关。结算、历史明细和账号统计的客户价基数共用实报用量选档。实现及边界契约见 [区间报价](../src/personal_keys/gateway/tariff/group/interval.rs) 和 [价格契约](../src/personal_keys/gateway/tariff/group_tests.rs)。

下一步接入渠道自定义账号统计规则，按实际出站账号、平台和模型匹配，并用包含输出的 Token 总量选统计档位。模型限制、映射、目录同步及其他协议继续保留。

0654 将活动渠道的模型价格接入原生 Responses 文本请求。准入事务读取绑定和价格，一次 HTTP 请求换号时保留首次受理的渠道配置，按新计费型号重新匹配；每个 WS 回合重新读取。先匹配分组价，再匹配具体平台的渠道价，最后使用固定目录。渠道模型精确匹配优先于前缀通配，并为已识别的 Codex 别名查询基名。平坦 Token 卡按准入时刻和渠道时区确定分时倍率，按次卡按完整输入选择档位。

账号统计使用独立的价格来源。有活动渠道时，「应用模型定价到账号统计」开启会选客户倍率前费用；关闭则为当前支持的 Responses 文本选择实际出站模型的目录版本。回执保存渠道 ID、来源和版本，恢复时按实报用量复算。账号基数按十位小数落库，账号配额和历史报表各自应用账号倍率。用户收款按既有钱包精度结算。

下一步接入渠道 Token 区间价和自定义账号统计规则。两者的区间计数不同：客户 Token 卡按输入（含缓存）选择区间，账号统计规则还计入输出。需要覆盖分组关闭长上下文时的首档、未命中回退、不同账号的规则归属及换号时重新匹配。模型限制、映射、用户可用渠道、目录同步及完整协议范围继续保留。

0653 接入固定版 ChannelsView.vue 使用的五项渠道管理操作。SQLite 的渠道名使用精确唯一约束；每个分组只能归属一个渠道。写事务内复核管理员权限、名称及分组冲突，渠道配置和绑定一起提交。原列表支持状态筛选、名称与描述字面搜索、排序和分页。

编辑配置区分省略、null 和空集合。web_search_emulation 兼容旧客户端按平台更新，其他功能配置按原表单覆盖。模型价格与映射分别检查通配冲突；主价格、账号统计价格和区间单价使用固定上游对应列的小数位数，分时价支持时区、午夜结束和区间重叠校验。嵌套价格和统计规则在成功编辑时按上游仓储语义重建。统计规则即使关闭「应用模型定价到账号统计」也可能生效。

当前有效分组绑定可用于基础配置。网关尚未消费模型限制、映射、价格、账号统计规则和渠道专属功能时，启用带这些策略的绑定会返回 501，保留修改前状态。下一步接通准入、换号和结算时的渠道策略，先核对分组价、渠道价、目录价优先级，以及独立的账号统计成本。随后补齐默认模型报价、目录同步及用户可用渠道的权限与功能开关。

0652 接入原分组编辑器的文本推理强度倍率和按次价格。以固定版 GroupsView.vue、openai_gateway_request_body.go、openai_ws_forwarder_v2.go、model_pricing_resolver.go 与 billing_service.go 为依据。HTTP 在最终正文构造时读取强度，普通 OAuth 包含 Codex 对 minimal 的改写。WS 每个付费回合先应用账号和分组策略，再按出站模型解析强度。未命中倍率时取 1。请求强度与实际强度随准入写入；Token 卡将倍率计入标准和服务等级两套单价，免费 Fast 继续按标准价计算用户实收。

原生 Responses 文本调用的按次卡每个回合计一次。用已计量的普通输入、缓存读写之和，按原顺序查找下界开、上界闭的首个档位。档位缺少按次价或按次价为零时取默认价。按次价乘实际推理倍率和用户倍率，钱包金额最后舍入。并发预留取该卡配置的最高单次价格，避免实际输入落入更高档位时低估在途费用。历史用量保留真实 token 数量，按次模式的输入、输出及缓存费用分项均为零，总费用与实收独立展示。

下一阶段接入管理员模型渠道。固定版管理 API 包括列表、详情、创建、更新、删除、模型默认价与同步模型。逐项核对分组绑定冲突、模型映射、价格来源、分时价、账号统计价和用户可见渠道。渠道、订阅网关、多模态与其他协议继续保留在全量范围。

0651 对照固定版 model_pricing_resolver.go 的 matchGroupModelPricing、applyTokenOverrides 和 billing_service.go 的 computeTokenBreakdown，接入原生 Responses 的分组平坦 Token 定价。解析逻辑复用分组管理的数据类型，候选顺序保留原样，按计费模型名匹配。未命中时使用已接入的固定目录；命中尚未支持的模式时，付费请求在发送正文之前返回计费错误。分组 Token 卡的 intervals 按上游忽略，官方长上下文阈值与组、账号开关继续参与计费。

本次请求的标准单价、有效等级单价与长上下文策略在准入事务内写入 SQLite 回执。HTTP 换号按首次受理的规则重新匹配新计费模型。放开输出上限的重试、同步、SSE、WS 终帧、扣费恢复及历史用量共用已冻结价格。分项使用十进制，钱包基准金额和实收金额分别在最终入账精度舍入。支持范围限于当前固定目录、可表示的钱包金额及十进制标度绝对值不超过 4096 的单价。

下一步补齐按实际出站推理强度收费、按次价格和模型渠道的管理、存储与覆盖顺序。完整订阅网关、多模态及其他协议继续保留在验收范围。

0650 对照固定上游 openai_gateway_response_handling.go、openai_gateway_usage.go、billing_service.go 和 openai_cache_write_ttl_test.go，接入原生 Responses 文本回包的缓存写入。普通输入扣除读缓存与写缓存，长上下文阈值计入三者。嵌套写入总数优先，显式零覆盖顶层旧字段。只有两个非负整数期限桶相加等于总写入量时才分别计价，明细缺失、残缺或不一致时整笔使用汇总写价。

固定目录中 11 个模型 ID 的普通写价与 12 小时写价分别为输入价的 1.25 与 2.5 倍。计费按冻结的费率版本、服务等级和长上下文开关计算，分组免费 priority 单独计算用户实收。预留取估算输入的最高写入价，最终扣费取上游实报用量。同步、SSE、compact 和已接入的 WS 共享用量解析。钱包恢复读取原始分桶，原用量列表和统计使用同一写入总量。

下一步接入分组和渠道对文本费率的覆盖。需要核对命中顺序、显式零价、未配置字段、12 小时写价的回退、区间规则及已准入请求的费率快照。多模态、订阅和其他协议仍在全量范围内。

0649 接入固定上游 GPT-6 Astra（含 gpt-6）、6.1 Sol/Terra、6.2 Astra/Sol 的原生 Responses 文本计价。HTTP 在首次选号前固定本次计价时间，WebSocket 在每个回合收到客户端帧时固定。两款 6.2 的 ultrafast 在 2027-03-01 08:00:00 UTC 前按标准价三倍，从该时刻起按六倍。6 Astra 和 6.1 Sol 的 ultrafast 始终六倍。组免费 Fast 继续仅影响 priority 的用户实收。

价格目录明确列出上限的型号使用目录数值。6 Astra 和 6.1 Sol 缺少独立输入限额条目，按固定 Codex 描述及 UseKeyModal 的上下文窗口分别校验输入输出合计 1050000、872000，单次输出最多 128000。普通与压缩终帧以及重启恢复共用这些限制。6.1 Sol/Terra 的普通 OAuth 母账号按实际出站模型豁免长上下文附加费，其他已支持模型沿用组与账号开关。普通 HTTP 与透传 HTTP 的组强制等级分别沿用上游 openai_gateway_forward.go 与 openai_gateway_passthrough.go。

后续需接入缓存写入的期限分桶、用量历史与恢复，补齐更多模型别名、渠道价、订阅与其他协议。动态定价覆盖和完整网关设置仍待开发。

0648 接入 GPT-5.6 Sol、Terra、Luna 和 GPT-6 Sol、Luna 的固定目录文本费率。对照固定版 openai_gateway_usage.go、model_pricing_resolver.go 和 billing_service.go，选号时读取 OpenAI 账号的长上下文开关与有效分组开关。无分组时只取账号开关。分组显式关闭时仍可按普通价调用。账号缺少开关时按关闭处理，既有组配置缺少字段时沿用本仓库组 DTO 的默认值。

准入把有效策略写入费率版本。普通输入与缓存读取合计严格超过 272000 时，开启长上下文计费的整次请求按输入及缓存读取两倍、输出一点五倍计算。预留、重试、同步或流式结算、历史分项和重启恢复共用该版本。下一步核对 Astra、6.1、6.2 的 ultrafast 价、活动价时间边界与 OAuth 免收长上下文附加费的条件。渠道与组自定义费率、多模态和其他协议仍在全量范围内。

0647 已接入 23 个原生 Responses 文本模型 ID，覆盖 GPT-4.1 系列与本轮 GPT-5 至 GPT-5.3-Codex/Spark 的指定版本。选号确定出站模型后，HTTP 和 WebSocket 按其输入、输出上限校验。因上游拒绝 max_output_tokens 而移除该字段时，网关按该模型上限重新预留。独立的计费模型和费率版本随请求落库，供重启恢复与历史用量读取。

固定版价格目录中，GPT-4.1 与 mini 的 2025-04-14 日期版没有专属 priority 价，新回执按标准价两倍计算。旧回执仍可按当时费率复核。后续需覆盖更长上下文、账号与组的计价开关、动态目录、渠道覆盖及多模态计费。

0646 对照固定上游 account.go、openai_model_mapping.go、openai_gateway_forward.go、openai_codex_transform.go 及 pkg/openai 的模型指令选择。普通非透传 OpenAI OAuth 母账号可承接已有费率的原生 Responses HTTP 文本请求。显式转发优先，其次使用账号模型映射，压缩专用映射可独立指定出站模型。空映射复用模型清单的外部模型族过滤。按目标与计费模型检查是否可计价，候选不满足条件时继续选号。

普通 OAuth 在出站前处理系统消息、推理、函数声明及调用 ID。沿用已随项目保存的默认指令，系统文本追加到指令之前并以 developer 身份保留在输入中。压缩请求用 JSON，普通请求向上游请求 SSE，下游按调用者的 stream 选择回包方式。该转换会移除原生输出上限。单独提交旧 max_tokens 的非 Codex 方言按上游顺序可重新写入 max_output_tokens。按最终有效上限和转换后正文大小估算余额占用，终帧使用相同上限校验。幂等摘要仍取客户端原始请求。

下一阶段接入固定价格目录的 Codex 主力文本模型。gpt-5.3-codex 的输入与输出上限分别为 272000、128000，现有 GPT-4.1 三种费率的上限分别为 1047576、32768。需要同时对齐预留、各等级分项、拒绝后重试、终帧及重启恢复，并扩展旧回执的 SQLite 约束。高级调度、完整网关设置、会话头、其余账号类型和协议仍在全量范围内。

0645 对照固定版 SettingsView.vue、setting_handler_update.go、setting_parse.go 和 openai_account_scheduler.go，接入网关设置中的 OAuth 调度参考倍率。原字段缺失时默认 1，管理员显式清空后按各 OAuth 账号自身倍率排序，数值 0 单独保留。仅在原低倍率优先开关启用且高级调度关闭时参与旧排序。API Key 继续使用有效探测值或账号倍率。准入与账单继续使用既有计费配置。候选库同步区分旧库缺失、空文本和数值。

0644 对照固定版 openai_gateway_passthrough.go、openai_gateway_request_body.go、openai_token_provider.go 和 token_refresher.go，接入已开启透传的 OpenAI OAuth 母账号原生 Responses HTTP 文本流程。选号后在余额预留前判断有效期。临期且可续期的账号共用管理端刷新租约，释放写事务后请求供应商，重选时复核授权、账号与凭据。每次准入对同一账号最多尝试续期一次。过期且无法续期的凭据按当前代际记录认证错误。普通请求维持客户端同步或流式回包，compact 采用 JSON，ChatGPT 账号头来自保存的凭据。

下一步继续原网关整页设置和普通 OAuth 请求的模型、输入与计费契约。高级调度评分、受限客户端账号、子账号、WebSocket、其他协议和全部费率仍在全量范围内。

0643 对照固定版 CreateAccountModal.vue、admin/accounts.ts、account_codex_import.go、受限管理密钥的 handler、service 及仓储候选查询，接入 `POST /api/v1/admin/accounts/import/codex-session`。单个或多个文本可以包含嵌套数组、连续 JSON 对象和逐行令牌。普通会话、仅 access token 与 agentIdentity 分别处理。按原规则匹配同一工作区的成员，批内重复跳过。新建、覆盖、保留续期凭据及单项失败均返回逐项结果。每项使用保存点，整批写入与幂等回执同事务提交。

管理员和全权限管理密钥沿用原弹窗的字段。受限密钥要求显式提供 group_ids，按账号当前归属核对凭据、调度及扩展字段权限。新建逐组验权，更新保留授权范围外的原组，限制计费倍率；自动代理在同一事务中按随机或最少绑定选择。受限回执按密钥及策略隔离，省略账号名。创建后的隐私设置在事务提交后执行。

下一阶段按固定上游核对 OpenAI OAuth 的原生 Responses HTTP 调用，从可用账号选择、凭据有效性与刷新开始，随后接入出站转发、流式结束、失败和计费。WebSocket、agentIdentity 任务生命周期及其他协议仍在全量范围内。Codex 导入更新模式需要读取候选身份，大库写锁持续时间和吞吐留到全量实现后的 Docker 验收。

0642 对照固定版 useOpenAIOAuth.ts、CreateAccountModal.vue、ReAuthAccountModal.vue、openai_oauth_handler.go、openai_oauth_service_state_test.go 与 openai/oauth.go，接入 generate-auth-url、exchange-code 和 create-from-oauth 三个 POST 入口。生成链接时使用 S256、固定上游的十六进制 state 与校验串；可选回调地址和代理沿用原客户端契约。会话按实例保存 30 分钟，服务重启后重新授权。原设置中仅有 openai.tokens.refresh 的调用方密钥无法使用这三个入口。

回调检查会话与 state 后选择代理。显式回调地址和代理优先，否则使用生成链接时的值。同一会话已有交换请求时返回 409，避免同时消耗授权码。供应商成功返回有效令牌后，在补全订阅信息之前删除会话。直接建号在写事务中重新验证权限和显式代理，再保存账号、凭据及组绑定；失败时数据库事务回滚。已兑换的授权码无法用于第二次建号。令牌交换成功到结果交付或落库之间中断时，须重新授权。

下一阶段核对原账号管理的 Codex 会话文件导入，包括单项解析、批量兼容、重复匹配、受限调用方授权及脱敏回执。OAuth 实际选号、转发、扣费和供应商客户端请求头的兼容性仍在全量计划内。

0641 对照固定版 CreateAccountModal.vue、useOpenAIOAuth.ts、accounts.ts、openai_oauth_handler.go、account_codex_import.go、admin_account.go 和 adminaccess/catalog.go。新增 POST /api/v1/admin/openai/refresh-token 与 POST /api/v1/admin/openai/create-from-codex-pat。交换时 refresh_token 优先，空白时读取 rt；client_id 可选。独立交换返回秒数形式的 expires_at 和 expires_in，没有轮换值时 refresh_token 为空串；已保存账号的刷新继续使用持久化格式。

受限管理密钥须有 openai.tokens.refresh 才能交换其提交的令牌。选择代理时校验实际数据库记录是否启用且未到期，响应前再检查权限，受限请求的供应商错误统一脱敏。PAT 创建只允许管理员会话和全权限管理密钥。显式指定的代理缺失时返回 404。代理发生变更时取消创建。凭据扩展按固定源过滤受保护字段，账号、来源标记和分组在同一事务写入，提交后异步确认隐私设置。SQLite 沿用 0243。

下一项为创建和重新授权的浏览器授权码流程，覆盖生成授权链接、回调 state 匹配、一次性交换、失败重试及直接建号。动态客户端身份头、OAuth 实际转发、计费及其他协议仍待对齐与验收。

0640 对照固定上游的 account_handler.go、openai_oauth_handler.go、openai_oauth_service.go、openai_codex_pat_service.go 和 openai_privacy_service.go，接入已保存 OpenAI 账号的单个、批量与供应商专用刷新。三者共用管理员权限校验、加密存储与每账号刷新租约。OAuth 交换成功先提交新凭据，再查询可选的订阅与隐私信息。再次写入前复核账号、凭据与代理，手工编辑冲突返回 409。两个提交之间退出时，已提交的新令牌可用于恢复，订阅信息可能仍是旧值。

只有 access token 的账号用现有凭据查询订阅。显式个人访问令牌（PAT）用 whoami 校验身份，成功后清除五个 OAuth 专用字段。供应商返回空 access token 时拒绝写入，防止清空可用凭据。供应商请求错误正文统一脱敏。实际供应商对身份请求头的要求待核验，现阶段未对齐固定版的动态客户端标识。下一项为原创建弹窗的独立令牌交换与 PAT 创建流程，包括授权范围与回包差异；OAuth 网关实际选号、转发和扣费仍在范围内。

0639 对照固定版 SettingsView.vue 的 gateway 字段集合、EditAccountModal.vue、BulkEditAccountModal.vue、setting_handler_update.go、setting_parse.go、setting_gateway_runtime.go 和 handler 白名单契约。Rust 管理设置按提交字段保存五个字符串，显式 null 清空。版本采用三段数字，成对提交时比较上下限。黑名单接受只有 originator 的规则，白名单校验 originator 和每个 UA 条目。指纹规则校验类型与有效匹配项，保留原始 JSON 字符串中的顺序。App Server 开关省略或为 null 时沿用旧管理读数，成功保存按上游写入规范布尔文本。

原页面在 OAuth 与 setup-token 上均能保存账号级父子开关。固定版 account.go 的 IsCodexCLIOnlyEnabled 只让 OAuth 账号参与请求限制。候选库采集六项全局设置；账号级开关沿用账号包 extra。现有付费入口只选择 API Key 账号，用户调用的 403、版本边界、账号切换和计费仍在全量范围内。网关标签页还有其他策略字段要接入，整页保存尚待验收。

下一项先接入 OpenAI 账号凭据刷新。固定版 account_handler.go 的单账号与批量入口共用 refreshSingleAccount；OpenAI 服务针对 refresh token、只有 access token、个人访问令牌、setup-token 与 Spark 子账号有不同分支。补齐旧凭据的保留、轮换后的持久化和并发提交后，再将实际 OAuth 选号、请求限制及其计费接到网关。

0638 对照固定版 account_data.go 的 DataAccount 和导出逻辑、upstream_billing_probe.go 的全局设置与失败快照、account_repo.go 的到期排序及条件更新。旧站账号包携带 extra、代理引用与账号倍率。候选库从同一只读源快照提取探测开关、倍率同步开关及历史快照，恢复全局探测间隔。绑定时比对实际平台、类型、Key、目的地、有效请求头、代理端点和定点倍率。批内冲突回滚，重复绑定返回既有回执。

后台按到期时间选取最多 20 个账号，同时间的绑定账号按来源 ID 排序。探测发出前在账号读取事务内固定代理，回写前复核凭据、代理端点及状态、探测开关和原快照。旧成功快照缺少有效期时，后续失败记录从原接收时间加当前两倍间隔。契约已编写，待全量功能验收。后续继续原网关设置表单与账号策略，核对 Codex 客户端限制适用的账号类型、设置校验及允许和拒绝分支。

0637 对照固定版本 SettingsView.vue 的低倍率优先控件、setting_handler_update.go、openai_gateway_scheduling.go、openai_account_scheduler.go 和 upstream_billing_probe.go。接入原生 Responses HTTP 和 WebSocket 的 OpenAI API Key 选号。先检查平台、账号排除、调度状态、配额、模型和出站目标，按可用容量与压缩能力分层。旧调度打开低倍率优先时，层内优先采用成本较低的账号，平局再按账号优先级、负载和最近使用时间选择。SQLite 用在途回执索引按账号计算占用；在同一次鉴权事务内选号和预留。既有 WebSocket 每帧复核原账号，防止负载或价格变化把后续帧送往其他连接。

计费探测可使用 ok 快照或 failed 快照中仍有效的上一次成功结果。没有 fresh_until 的旧 ok 快照可按 received_at 到 next_probe_at 的间隔推算双倍有效期。调度按快照中的时区重算当前高峰倍率，不把上次探测时的 effective_rate_multiplier 当成现价。账号本地倍率有定点存储，新请求的用户费率、账号成本和钱包回执沿用既有规则。原设置接口读回布尔值时按固定版进行精确比较，调度读取旧库文字时兼容首尾空白及大小写。高级调度开启时旧排序开关失效。高级调度自身的评分、OAuth 参考倍率、完整会话亲和与等待队列仍待接入。

下一项核对旧库账号的计费探测开关、倍率同步和快照在绑定账号备份时的恢复。普通账号 JSON 导入会清理这些受管数据，已有来源绑定流程目前只针对 Ollama 用量恢复了相应数据。网关整页保存及其余协议、计价与订阅工作仍纳入全量计划。

0636 对照固定版 openai_ws_forwarder_ingress.go、openai_gateway_request_body.go、openai_gateway_forward.go 与 openai_gateway_usage.go，接入原生 Responses 的 WebSocket 会话策略和分组快速模式。预热、付费首帧和后续帧均在出站前检查。被拦截时发出 policy_violation 事件并以 1008 关闭，完整原因保留在事件中。付费调用建立上游连接后重新鉴权、选号并按最新分组设置复核，再预留同一条回执。客户端原帧参与幂等校验。

普通 HTTP 转发按原实现只处理分组强制 priority。WebSocket 先判断分组是否对当前模型强制 ultrafast，再判断强制 priority。全局 Fast 策略可进一步改写或清除等级。若最终仍是 priority 且该组启用了免费快速，用户实扣按标准价乘用户倍率，账号成本和费用分项仍用 priority。首次预留、调整输出上限、终帧计量与恢复结算共用定点费率计算。SQLite 0240 固定本次回执的收费方式。

后续补齐网关设置表单其余字段及实际调度行为，优先核对低上游倍率优先的账号排序、可用性及压缩请求的选择顺序。其余付费协议、完整价格目录和订阅调度继续列入全量范围。

0635 已核对固定上游 SettingsView.vue 的 gateway 分区保存逻辑、OpenAIFastPolicyUserSelector.vue、admin/settings.ts、setting_handler.go、SetOpenAIFastPolicySettings，以及 openai_gateway_request_body.go 的用户优先级、模型匹配和拒绝回包。网关设置接口新增 openai_fast_policy_settings，保持数组顺序、字符串用户 ID、可选字段与 null 语义。原生 Responses HTTP 每次选号后在同一 SQLite 快照读取策略，先判断该用户的规则，再判断全局规则。已识别的等级适用过滤、阻断、透传及强制优先。未知值在原生 HTTP 路径保留原请求字段，沿用固定上游的标准计费解释。

固定上游 openai_gateway_forward.go 在接受请求后从实际出站正文取 serviceTier，并将它交给 openai_gateway_usage.go。Rust 在出站前把同一等级固定在付费回执上。GPT-4.1 和 mini 的 priority 文本单价分别为标准价的 1.75 倍，nano 为 2 倍。三种模型的 flex 为标准价的 0.5 倍，ultrafast 按固定目录及 billing_service.go 的默认 2 倍。按十位小数分别累计输入、输出及缓存读取费用；准入、放宽输出上限后的再次预留、恢复结算与历史分项读取同一费率。供应商回包提供 token 数量。未携带出站等级的旧回执保留原有幂等指纹。

下一步接入 WebSocket 会话的策略快照、逐帧规则与拒绝事件，以及分组的强制优先、超快、按标准价向用户收费开关。后者需要分别核算上游账号成本与用户实扣。原前端网关标签页还提交客户端版本、指纹等设置，当前严格字段校验可能拒绝整页保存；这些字段和对应行为须同步补齐后再验收原页。其他付费协议、模型目录和订阅调度仍在全量范围内。

0634 对照固定版 model_prices_and_context_window.json、openai_gateway_forward.go 的 billingModel 与 upstreamModel、openai_gateway_usage.go 及 openAIForwardingBillingModel，接入 GPT-4.1 与 nano 的原生 Responses 标准文本费率。两者使用与 mini 相同的输入、输出上限。按账号映射后的计费模型预留；常规压缩映射可另选实际出站模型，分组或账号显式转发时采用最终出站目标计费。按出站模型校验供应商返回的模型及 token 计数，终帧可报告同一模型的日期别名。对同账号参数重试沿用原费率，对已确认拒绝后的账号切换在同一事务中更换回执并按新目标计算预留。

SQLite 0237 在原 message_calls 上增加计费模型差异和费率版本。旧回执沿用原协议标记、费用和幂等摘要。新回执按十位小数定点累加三种 token 成本，再分别计算八位钱包基价及乘倍率后的实际扣款。启动恢复读取已计量回执的费率、模型和计数，复核金额后同事务处理钱包与流水。渠道指定计价模型、在线更新的价格目录、非默认服务等级、订阅和其他协议继续列入范围。下一步对照固定上游的优先级服务等级费率、请求等级改写及响应实际等级，覆盖预留、重试、历史展示和恢复。

0633 对照固定版 openai_gateway_forward.go、openai_gateway_request_body.go、openai_gateway_service_hotpath_test.go、SupportsVerbosity 和 pkg/openai/request.go，适配 OpenAI API Key 账号的原生 Responses HTTP 请求。普通客户端将 max_tokens 转成 max_output_tokens，同时带两者时保留原生值，移除 max_completion_tokens、prompt_cache_retention、prompt_cache_options 和 safety_identifier。按请求头识别的 Codex 客户端或部署启用 gateway.force_codex_cli 时保留这些字段。鉴权仍由用户 Key 与账号策略决定。只有输出上限实际转成原生字段或请求带原生上限时，才用该上限作预留。

同一模型能力判断供模型清单与 Responses HTTP 转发共用。按映射目标移除不支持的 text.verbosity，保留 text.format。HTTP 出站清除空的 previous_response_id，非空值沿用现有入口校验。按上游规则清理 input 数组及消息 content 中空的 base64 图片占位，移除清理后失去全部内容的消息，在有效输入上检查文本计费范围。幂等摘要沿用准入前的请求数据，重试或切换账号按本次目标重建出站正文。下一项核对原生网关费率的版本化和恢复结算，连同历史费用分项、模型映射及协议各自的用量边界一起验收。

定价实施需保留单价精度。固定目录中的 GPT-4.1 nano 缓存读取单价为 0.000000025，先转成钱包的八位小数会发生舍入。扩展模型前，应在请求准入时固定费率版本，用定点或十进制累加各项成本后按目标精度舍入，并让重启恢复和历史明细读回同一版本。SQLite 0029、0210、0212、0225 对现有协议和费率名有约束，迁移时须覆盖既有同步、SSE 和 WS 回执。

0632 对照固定版 gateway_forward.go、gateway_count_tokens.go、gateway_anthropic_passthrough.go、anthropic_messages_url.go 及相应 Go 契约，实现 Anthropic API Key 账号选择后的 HTTP 传输。选号在同一 SQLite 快照读取账号、代理端点和加密认证信息，计数、同步和 SSE 请求都按该账号选客户端。一次请求内部的重试复用其代理，切换账号时重新选取。代理客户端按账号、端点标签和解析地址缓存，最多 32 项。代理记录不可读时报错。

账号有自定义 base_url 时使用部署固定源或旧配置的 URL 白名单；无配置沿用官方地址。与管理员连接测试共用 Messages URL 组装，按 Go 解码再转义基础路径，保留 Cloudflare REST 与计数端点的查询差异。需要检查地址时，在事务提交后解析；付费请求在发出前解析失败会释放本次预留。过滤回传响应头、错误正文和用量追踪 ID 中的敏感信息。下一项继续对齐原生 Responses HTTP 的参数兼容和按模型定价；其他供应商协议、OAuth 及订阅结算继续保留在全量计划。

0631 对照固定版账号 Ent 结构及 SoftDeleteMixin，将 accounts.deleted_at 纳入原创建时间和调度状态的只读投影。源库软删除行进入候选库删除记录表，校对总数、账号和 UTC 微秒。绑定事务在读回回执和导入账号、代理前检查该记录。ZIP 预检亦对齐 Rust 对可空 type 和 version 包头的处理。下一项继续核对付费网关目前支持的模型、费率及协议，逐条对齐模型映射后的出站请求。

0630 为绑定迁移接入旧账号的 Ollama 会话、开关和快照。固定版 account_data.go 的账号包携带 extra；组状态取值同时依赖 account_repo_ollama_cloud_usage.go 中的账号和 ollama_cloud_usage.go 中的更新时间、同时间的源账号 ID。check-history 与 build-candidate 在同一 PostgreSQL 只读快照采集相关字段，按未删除的账号计数，包含已停调成员。候选库逐行验证会话密文、字段形状、账号身份与代理，使用候选库密钥二次加密并读回对账。绑定事务以账号包解析出的实际代理和精确 Key 核对归档，保留源更新时间。已迁入组发生变化或与独立账号冲突时中止绑定；重跑沿用绑定回执，不会再次写入历史状态。后续按固定版核对 Ollama 上游模型请求参数与其余付费协议。

0629 接入 Ollama 后台调度。与 OpenCode 复用到期计算、租约和选组代码，两者各有独立的配置、并发名额及数据库索引。每分钟最多选 20 组，同时刷新最多 4 组。成功后等待至少 15 分钟并考虑新活动、防抖及最长等待，失败后遵守退避。已接入的 Anthropic API Key Messages、OpenAI Responses HTTP 和 WebSocket 路径记录适用的失败活动，结算成功沿用既有活动更新。其余付费协议随相应网关补齐。下一项核对绑定迁移中旧系统的账号级会话与用量状态。

0628 接入原账号行 POST /api/v1/admin/accounts/{id}/ollama-cloud-usage/refresh。对照固定版 refreshAccount、refreshLoadedAccount、persistFailure、ollama_cloud_usage_parser.go、对应 Go 测试及 Vue 客户端，按组合并正在执行的刷新，最多同时处理四组。读取管理员权限、组身份、会话及绑定代理后释放读事务，访问固定官方设置页，禁用跳转，超时 15 秒，响应体上限 512 KiB。Rust 使用 HTML5 DOM 解析套餐、进度条、重置时间、余额和两种时间窗口下的模型请求次数。页面原文不会进入快照。回写事务复查管理员、有效组状态及代理，防止等待网络期间替换的会话收到旧观测。按请求发起时刻计算冷却、失败退避及 Retry-After 下限。

下一项为后台调度。固定版 ListDueOllamaCloudUsageAccounts 先按活动和快照筛选，再按 API Key 去重，首次观测优先，最多 20 组。成功采集后最短间隔为 15 分钟。需覆盖模型请求实际发出后的上游拒绝和传输失败，以及旧库活动时间的承接。

0627 对照固定版账号路由、OllamaCloudUsageCell.vue、account_ollama_cloud_usage.go、ollama_cloud_usage.go 和 account_repo_ollama_cloud_usage.go，接入单账号状态查询、会话保存与删除、账号组开关。分页查询一次读取涉及的 Ollama 组，最新配置会话的账号提供开关，只允许同一密文的成员提供更新的有效快照。写事务复核管理员、分组和成员；切换开关时检查完整受管状态是否仍对应实际成员。编辑更换 API Key 时分离旧状态，换代理时清理该账号的快照。

下一项接入手动刷新，包括官方设置页中 5 小时及 7 天窗口、余额和模型请求数解析，再接入按模型活动触发的后台刷新。

0626 根据固定版 ollama_cloud_usage.go、account_ollama_cloud_usage.go、SettingsView.vue 及对应客户端测试接入 GET、PUT /api/v1/admin/accounts/ollama-cloud-usage/settings。Ollama 最长等待范围为 15 至 1440 分钟，防抖为 1 至 60 分钟且须短于最长等待。两个供应商共用参数解码和事务逻辑，各自保留路由、存储表、默认值、限制和错误原因。旧配置支持大小写混合字段名及按出现顺序重复赋值。下一项核对 Ollama 账号组、固定加密密钥、会话保存与删除、手动刷新和后台任务。

0625 对照固定版本 opencode_go_usage.go 的 RunDue、refreshAccount、openCodeGoUsageAutoRefreshDueAt 和 repository 的 ListDueOpenCodeGoUsageAccounts。按组取全部存活成员最近使用时间，先选到期项再按组去重。每轮最多 20 组，首次观测优先，并发上限为 4，手动和后台共享同组正在执行的请求。成功快照至少间隔 5 分钟，后续活动按防抖和最长等待计算；失败快照须有新活动并满足服务端退避。出站前复核开关、账号和活动，提交前复核租约、组身份、代理和观测。固定提交中专用的 scheduleOpenCodeGoUsageActivity 只有定义；调用 ScheduleLastUsedUpdate 的用量结算路径提供实际活动时间。Rust 使用已有的结算时间和旧库迁入的 last_used_us。付费协议尚未接入的路径随对应网关模块验收。

0624 接入 POST /api/v1/admin/accounts/{id}/opencode-go-usage/refresh。读取组身份后合并同进程内的并发请求，最多同时请求 4 个组。通过账号绑定的代理向固定 https://opencode.ai/zen/go/v1/usage 请求 JSON，禁用重定向，超时 15 秒，响应体上限 512 KiB。写入前重新核对管理员、订阅组、代理与已读受管状态。返回请求账号对应的组状态。上游失败写入状态、HTTP 状态码及固定错误原因，保留上次成功数据和时间，并计算含 Retry-After 的下次可重试时间。下一项开发为后台选组、最近模型请求时间记录、到期复核及并发执行。

0623 对照固定版 opencode_go_usage.go 的 GetState、ResolveOpenCodeGoUsageAccounts、SetAutoRefresh，以及 account_repo_opencode_go_usage.go 的组成员选择与写入条件。SQLite 0230 用部署密钥对原始 API Key 做带用途标识的 HMAC，保留大小写和首尾空白。原列表每页用一次查询解析涉及的组，包含当前页之外的同组成员。最后更新的成员提供开关，同一时刻按 ID 排序，快照取最近一次有效观测。直接查询不符合条件的账号返回 eligible=false。组开关在一次写事务中检查管理员、成员与受管状态并更新全部成员。单账号改 Key、切换 Zen 或离开官方挂载基址时清理旧状态，换代理时清除该账号快照。手动刷新与按模型使用时间触发的后台任务仍待实施。

0622 接入原 OpenCodeUsageSettings.vue 使用的 GET、PUT /api/v1/admin/accounts/opencode-go-usage/settings。读取旧值时对两个时间分别取默认值或限制范围。写入时最长等待为 5 至 1440 分钟，防抖为 1 至 60 分钟，且须短于最长等待。缺失或为零的防抖值取 1。授权与写入在同一事务内完成。下一项接入账号用量的身份判定、编辑失效规则与跨账号状态。

0621 对照固定版 account_test_service_opencode.go、opencode_go.go，以及 Responses 到 Chat Completions 和 Anthropic 的转发器。原请求模型用于弹窗开始事件，映射后的模型用于选协议与出站。自定义规则按首个命中求值，显式空表回退 Chat。Zen 的 qwen3.8-max 优先于 qwen 通配规则。各协议可配置独立地址，继续使用部署的 URL 白名单、账号代理和请求头覆写。同步 Responses 收到 SSE 时复用付费网关的终帧组装，Messages 检查结束事件后再显示完整文字。当前实现处理管理员文本探测。上游专用客户端标识及会话头、供应商错误对账号限流的影响、付费转发仍待核对。下一项为 OpenCode Go 用量设置、账号快照和后台刷新。

0620 对照固定版 routeAntigravityTest、testClaudeAccountConnection 和 Account.GetBaseURL，接入 Antigravity 静态 API Key 的 Claude 路径。按请求模型前缀选择协议，再处理上游模型映射。Claude 模式给已设置的基础地址追加 /antigravity，未设置时沿用默认 Anthropic 地址。Gemini 测试仍按 buildGeminiAPIKeyRequest 直接读取账号基础地址。Antigravity OAuth 与 upstream 中转、OpenCode、其他付费协议与后台任务继续列入范围。

0619 对照固定版 account_test_service.go 的 testBedrockAccountConnection 与 bedrock_request.go，将管理员弹窗接入区域级 Bedrock Invoke。API Key 使用 Bearer，SigV4 绑定区域、正文及可选临时会话。恢复了 Gemini、Anthropic 与 Bedrock 共同使用的 Vertex 模块接口，并核对两种发布商的原有契约可以编译。下一项核对 OpenCode Go 和 Zen 的模型协议选择与连接测试。

0618 按固定版 account_test_service.go、vertex_service_account.go、anthropic_messages_url.go、anthropic_apikey_auth.go 及 account_repo.go 的 SetError 接入两条管理员连接测试路径。模型映射按精确键、最长通配前缀处理。Anthropic Vertex 仅在未命中映射时转换别名和日期后缀。模型和项目进入 streamRawPredict 路径，区域覆盖优先，账号的 us 和 eu 直接用于 Anthropic 区域端点。Google 服务账号令牌缓存按实际平台、账号、凭据和代理标签隔离。

Anthropic API Key 使用现有账号基础地址和代理。原生 Messages 默认带 beta 查询，Cloudflare 账号 REST 端点使用无查询路径。认证类型复用调度代码的 x-api-key、Bearer 和 Ollama Cloud 判断，账号级请求头覆写最后应用。请求使用 hi、临时缓存控制和 1024 输出上限。原版直连请求还附带 CLI 及 Stainless 运行时标识，当前 Rust 构造器仅设置协议、认证及用户覆写的请求头，该差异仍待验收。普通连接测试保留固定版的正常 EOF 完成语义，传输失败或明确错误事件结束为失败。上游错误正文使用本地消息替代，避免凭据进入错误状态。

下一项为 Bedrock 管理员连接测试，核对模型与区域前缀、API Key、SigV4、非流式 JSON 及弹窗事件。Anthropic OAuth、Antigravity、其余提供商、付费调度和后台任务继续纳入全量验收。

0617 根据固定版 vertex_service_account.go、vertex_locations.go、account_test_service.go 和原创建、编辑弹窗接入 Vertex Gemini 管理员连接测试。服务账号 JSON 接受旧字段的字符串和对象，支持 PKCS#1 与 PKCS#8 RSA 密钥，通过固定 Google OAuth 端点交换 RS256 断言。响应体上限 1 MiB，HTTP 超时 15 秒。每个 Store 使用 32 个带异步锁的令牌缓存槽，按账号、凭据及代理标签区分条目。Google 两种认证模式共用原模型映射和 Gemini 事件解析，项目级端点按模型区域覆盖、账号区域和固定多区域支持表选择主机。项目名为单点或双点时明确报错，避免 URL 归一化改变项目路径。编辑器按字段形状展示非敏感设置，未回传的服务账号私钥保存在原加密记录中。下一步对齐 Anthropic Vertex 的模型规范化、请求体、流式事件及错误状态。生产供应商链路、账号调度及计费仍待后续验收。

0616 对照固定版 account_test_service.go、gemini_token_provider.go、gemini_token_refresher.go 和 refresh_policy.go，接入 Gemini OAuth 连接测试。AI Studio 使用账号基础地址，带项目的账号只向固定 Code Assist 地址发送包装后的请求，两者均使用 Bearer。Google One 默认模型按原账号类型选择。自动刷新与手动刷新共用 SQLite 租约，网络操作在事务外，写入前核对管理员、账号和代理快照。仅字符串 true 启用无项目时的自动发现。当前 Code Assist 模型请求缺少旧版 CLI User-Agent，真实提供商兼容性待核验。下一项为 Vertex AI 两种凭据模式。

0615 对照固定版 account_test_service_typesafe.go、typesafe/client.go、account.go 与对应 Go 契约。TypeSafe API Key 使用原生 /v1/systemone 和 Bearer 头，以提示词作为 state，空值回退到固定连接测试文本。接受带 /v1 或 /V1 的基础路径。读回最多 4 MiB，校验 JSON 对象，按 UTF-8 边界截取原始正文预览。错误处理使用本地描述；上游回显当前请求敏感信息时终止预览。401 与 403 在复核凭据、代理和账号状态后写入停调，恢复沿用原管理操作。此处接入管理员连接测试。用户 API Key 的 System One 计费入口保留在全量计划。下一项继续账号弹窗的 Gemini OAuth，分别核对 AI Studio、Code Assist、令牌刷新和运行状态。

0614 对照固定版 account_test_service.go、gemini_upstream_url.go 的模型动作构造逻辑及 upstream_path_guard.go。静态 Gemini API Key 仅按精确键映射模型，空模型使用 gemini-3.5-flash。模型路径片段与 Responses 子路径共用上游规则，使用 x-goog-api-key 认证，文本与图像请求分别设置系统指令与响应模态。只展示第一候选的 parts，支持 AI Studio 与 response 包装事件；先处理文本、图片，再判断 finishReason，正常 EOF 或 [DONE] 均可结束，传输错误与流内错误终止本次测试。读取单行上限沿用已配置的网关响应大小。

布尔 synthetic_ui_test 先于平台路由处理，直接使用固定合成事件和成功恢复逻辑。普通账号发往上游的连接测试仍复核账号快照。下一项接入 TypeSafe 账号原生 System One 测试和错误停调；Gemini OAuth、Vertex Service Account、其他协议与后台任务继续在全量范围内。

0613 对照固定版 account_test_service.go、openai_image_size_routing.go 和 Vue 尺寸控件。普通模式先按账号映射识别图像模型，再向 images/generations 提交单图请求；compact 模式仍优先。按 1K、2K、4K 顺序读取旧账号设置，兼容混合大小写、重复和未知项。管理员可通过原编辑和批量编辑界面修改设置。图片 JSON 读取使用部署现有的响应大小上限，错误事件使用本地描述。图像端点返回 401 或 429 时仅报告本次错误，成功可恢复账号。下一项为 Gemini AI Studio API Key 的流式文本与图像连接测试；付费生图、OAuth 与其余模块仍在范围内。

0612 对照固定版 openai_compat/upstream_capability.go、account_test_prompt.go、account_test_service.go 及原弹窗，接入 OpenAI API Key 普通文本连接测试。模型目录和弹窗共用协议选择。默认走 Responses，明确要求 Chat 或自动模式探测为不支持 Responses 时走 Chat。发送映射后模型和原提示词，空提示词使用 hi，Responses 使用仓库中与上游字节相同的默认 instructions。

逐行读取 SSE，Responses 需收到 response.completed 或 response.done；Chat 接受 [DONE]，或在读到 finish_reason 后正常 EOF。输出通过四项有界队列传给弹窗，响应体驱动上游读取，客户端取消时释放请求。单行限制 2 MiB，网络总限时三分钟。普通文本成功后执行账号恢复，压缩快照单独维护。当前普通文本出站使用标准内容协商和账号自定义头；依赖特定客户端身份或保护策略的链路仍待对齐。下一项为同一弹窗的 OpenAI API Key 图像模型、尺寸档位和预览事件。

0611 对照固定版 AccountTestModal.vue、account_handler.go 的 Test、account_test_service.go 的 testOpenAICompactConnection 和 openai_compact_probe.go，接入原管理接口的 OpenAI API Key 压缩模式。请求使用账号绑定的代理和头配置。发出请求和等待 SSE 时释放数据库连接；写入前再次核对管理员资格、账号凭据、代理和相关运行状态。相同快照下才提交探测时间、明确的能力判定、用量窗口及必要的错误恢复。

服务端限制读取 2 MiB，截断且尚未发现压缩项时保留既有能力判定。非 200 的 2xx 带有效压缩项会保存支持状态，同时弹窗显示该 HTTP 状态错误。错误文本使用本地描述，避免上游回显密钥。下一项为同一弹窗的普通文本协议选择、增量输出、结束及中断行为。OAuth、其他平台和后台任务继续纳入全量验收。

0610 对照固定版 openai_gateway_handler.go、openai_gateway_request_body.go、upstream_path_guard.go、openai_gateway_scheduling.go 及 openai_compact_stream_bridge.go，接入三个已注册 Responses HTTP 入口的旧式 compact 转发。解码并校验后缀后拼接账号端点，保留账号查询参数。显式 compact 先裁剪请求字段，同步调用使用原生费率的默认输出预留。prompt_cache_key 可用于本地会话识别。裸入口的非流式 trigger 提升到 /compact；非布尔 stream 的旧客户端依上游转换规则决定是否把同步结果包装为 SSE。布尔 true 的裸入口仍走 0609。

同组候选按账号压缩模式和探测状态筛选，已知支持优先，未知能力按原候选顺序回退，force_off 排除。专用映射作用于实际转发模型。初始选号与重试沿用同一规则；旧式出站后缀纳入隐式幂等摘要。压缩返回对象缺少 model 时按已选已定价型号结算，响应与管理员上游实报字段保留缺失状态。缺少可核算用量的成功响应返回 502，保留回执供对账。兼容桥等待上游响应头及正文时按既有配置发送延迟首拍的心跳，按同步回执结算。上游在准入排队阶段也可能先提交心跳，需在完整调度接入后核对。

下一项为账号管理的连接测试弹窗及压缩能力探测，先接入 OpenAI API Key 使用原生 v2 实际响应更新账号状态，再推进 OAuth、其他账号类型与后台任务。

0609 对照固定版 openai_gateway_handler.go、openai_compact_body_signal.go、account.go 和原用户、管理员用量页，接入三个已有 Responses HTTP 入口的原生流式压缩。输入数组中出现精确类型 compaction_trigger 且 stream 为布尔 true 时，在账号头覆写后补齐 remote_compaction_v2，已声明该项时保留原有各行。普通请求沿用客户端能力声明。已有 compact_model_mapping 的旧账号也可参与普通和原生流式调度，这两类请求采用普通模型映射。当前实现限于已接入的文本费率和账号类型。

准入与换号在同一事务写入回执的 native_compaction_v2，保留原始请求摘要、回执号与显式幂等规则。0227 视图将该标记提供给已有筛选，用户详情从回执取值。下一项处理旧式 /responses/compact 的能力调度、专用映射、普通请求提升、子路径及同步计量，继续核对账号批量编辑入口。

0608 对照固定上游 openai_endpoint_url.go、openai_gateway_request_body.go、urlvalidator/validator.go 及 config.go。原生 HTTP Responses 从本次所选账号的加密记录读取 base_url。普通前缀追加 /v1/responses，版本段追加 /responses，完整端点只移除片段。保留查询参数的顺序、重复项及编码。模型清单、账号 Responses 能力探测与上游计费探测复用版本路径规则。已识别的查询凭据按原值与编码值参与请求编号、错误及响应头的回显过滤。

HTTP 显式配置 EASYAPI_OPENAI_ORIGIN 时仍核对协议、主机和端口。未显式指定时，未填写地址的账号使用官方端点，自定义地址读取部署的 security.url_allowlist。旧 YAML 支持主机列表、启用开关、私有地址及明文 HTTP 开关，对应环境变量优先。关闭主机名单仍执行协议和私有地址检查。默认策略对自定义目的地进行有界 DNS 解析，直连客户端绑定校验过的地址。代理模式同时执行本地目的地检查，HTTP 转发代理和远端 DNS 的 SOCKS 代理自行解析远端域名。客户端缓存区分账号、代理凭据标签、固定解析的主机和地址集合。解析在 SQLite 事务结束后执行，发送前失败会释放未用回执。

下一阶段对照原 Responses 压缩入口，核对 compact 路径、账号能力设置、请求格式和账单中的压缩标记。OAuth 调度、其他协议和运维后台任务仍在重构范围。

0607 接入原账号管理的代理绑定。固定上游 openai_gateway_forward.go 从当前账号取代理交给 HTTP 出站层。Rust 在同一准入事务内读取账号、代理端点与凭据，接受代理管理支持的 HTTP、HTTPS、SOCKS5 和 SOCKS5H。网络请求在事务提交后发出。代理绑定缺失或解密失败时，在创建回执前返回错误。WebSocket 仍用自己的选号规则。出站连接按账号和代理端点、凭据的 HMAC 标签复用，进程内最多缓存 32 个代理客户端。请求编号和响应头过滤代理口令及 Basic 凭据回显。

同步聚合保留固定上游 extractCodexFinalResponse 和 extractOpenAINonCompletedTerminalResponse 所选事件的类型。入账前复用流式路径的终帧校验，矛盾状态返回 502 并保留 sending。两种取消拼写可以互认，合法取消按实际用量结算。这项本地账务校验比上游的 JSON 提取更严格。下一项核对账号自定义 base_url 的版本路径、查询参数和部署允许的目标。OAuth、WebSocket 代理、其他协议及后台任务继续纳入全量验收。

0606 对照固定版 openai_gateway_response_handling.go、openai_sse_data.go 和 openai_responses_created_at.go，接入直连文本流的终帧输出和创建时间。普通多行 JSON 仍按一个事件读取。缺少空行的连续完整 JSON 按事件分别处理，保留 SSE 的 id、retry、注释、事件名称与相应行尾。正整数创建时间在单次上游尝试内复用，未提供时首次需要再取当前时间；已输出后合成的中断终帧也沿用该时间。

文本、推理摘要、工具调用在已配置的 SSE 单事件字节预算内累积。上游提供的非空终帧输出优先。累积超限时释放副本，如上游最终仍需本地重建则返回错误，已确认的终帧用量先入账。当前路径只支持已接入费率的原生文本请求。后续对齐同步终帧类型与内部状态的交叉校验，继续接入账号代理、OAuth 和其余协议与后台任务。

0605 对照固定上游 openai_gateway_response_handling.go、openai_sse_data.go 和 apicompat/responses_to_chatcompletions.go，实现直连 OpenAI API Key 同步请求收到 SSE 时的聚合。按媒体类型或行首帧标记识别；支持多行 JSON、未用空行分隔的完整事件。优先取首个失败或成功终帧，未完成和取消也可取其响应对象。空输出按完成项、压缩项或文本、推理、工具增量复原。提取 JSON 后去除原内容摘要。失败附可验证终帧用量时先结算；缺终帧时保留响应正文及待对账回执。下一项对齐真正流式请求的时间戳和输出字段。

0604 对照固定上游 openai_gateway_response_handling.go、openai_gateway_passthrough.go、openai_first_output_timeout.go 及 openai_gateway_handler.go，将原生 Responses SSE 接入已有准入和换号循环。判定依据为已完整解析的 SSE 事件。元数据、空工具参数及空内容占位暂存；心跳只提交稳定响应头。首次有效输出后释放客户端原请求副本。暂存达到 64 KiB 后下次追加会尝试转入匿名临时文件。文件创建失败可继续使用有界内存，总暂存上限 8 MiB。

首输出前的可重试错误、空完成、提前断流进入现有回执转移流程；普通错误帧与 response.failed 各自按原分类判断。语义 429 独立于 HTTP 200 的额度头；请求级容量不足沿用有界重试。系统设置中的错误透传规则可在首输出前返回规定的 JSON 错误。若终帧已经报告可核算用量，先结算，保留原回执；命中终止规则后也保留这笔用量。首输出后失败使用原 SSE 连接，错误详情经脱敏，缺少可信用量的回执留待对账。

部署支持 gateway.openai_first_output_timeout_seconds 与 gateway.openai_high_effort_first_output_timeout_seconds 以及同名大写 GATEWAY_ 环境变量。基础默认 0，启用范围 30–600 秒；高推理强度覆盖默认 0，启用范围 30–1800 秒。每次选号后的同一次转发共用等待响应头与首输出的截止时刻；实际启用时按账号超时规则记录。下一步对齐同步 Responses 收到上游 SSE 时的终帧提取、响应体重建及失败回退。OAuth、代理、其他协议与后台任务继续在全量范围。

0603 将固定上游 openai_gateway_passthrough.go 的可见输出与语义事件计时规则接到原生 HTTP SSE。管理员保存的 openai_ttft_mode 在转发前读取，WebSocket 复用相同的设置读取和首 Token 判定。开发契约从设置 API 切换口径并核对回执，另从原用量列表核对展示。下一阶段处理流内拒绝与首次输出前换号，区分可安全重放与用量不确定的在途请求。

0602 对照固定版 openai_responses_rejected_field_retry.go、openai_gateway_forward.go 和 openai_encrypted_content_lineage.go，在一个直连 HTTP 尝试内最多修正六次明确拒绝的字段，invalid_encrypted_content 可独立修正一次。同账号沿用同一回执与 RPM 准入；删除 max_output_tokens 前在短事务中扩大当前回执的预留，余额不足则保留本次上游拒绝。字段修改发生在账号的转发副本；原始载荷用来计算幂等摘要。失效密文仅在进程内按分组、会话保存摘要，过期时间读取 gateway.openai_ws.sticky_session_ttl_seconds，默认 3600 秒。跨协议与 OAuth 流程仍在重构范围。

0601 依据固定版 openai_account_model_transient.go 和 openai_ws_forwarder_support.go，在同一网关进程内跟踪直连 OpenAI API Key 的账号与映射后目标模型。键附带当前凭据标签，换钥后新请求从新记录开始。首次失败记录次数，后续按 10 秒及 45 秒退避；距离上次失败超过半小时重算，最多保留最近使用的 4096 组。原生 HTTP 的 500、502–504、520–524 及明确的处理类 400 可计数。请求级过载、上下文超限、已生效的临时规则及账号池允许重试的错误沿用各自行为。WebSocket 握手及付费文本回合中的 error、response.failed 复用相同分类；显式 529 不按 5xx 模型错误计。已计量的完成响应按凭据清除 403 及对应模型的短时失败。后续补 HTTP 拒绝字段修正、首次输出前的 SSE 换号、OAuth 与代理转发；其余原功能继续在验收范围。

0600 对照固定版 ratelimit_service.go、openai_account_runtime_block_fastpath.go 和 openai_403_counter_cache.go 接入直连 API Key 的拒绝状态。403 在首个命中后的三小时固定窗口计数。加密账号数据、凭据标签和调度状态在同一短写事务内核对；成功计量随回执清计数。请求级过载仅在首个命中规则明确指定模型时写入模型冷却，匹配字段取上游错误对象。429 优先用耗尽的 Codex 周窗口，其次为短窗口，再按兼容响应头、错误正文与部署兜底解析。正文支持 GoUsageLimitError 的英文恢复时长。下一阶段接入账号与模型组合的连续短时错误，随后处理请求修正、SSE 首次语义输出前的恢复及其他账号类型。

0599 接入直连 OpenAI API Key 在 Responses HTTP 收到拒绝响应头后的换号。按固定版 openai_gateway_forward.go、openai_gateway_upstream_errors.go、openai_gateway_handler.go 和 failover_loop.go 处理状态码、上下文窗口错误、容量降载及临时处理错误。候选排除集对单次请求有效；同账号重试遵循池配置，容量降载最多额外尝试一次。换号前重新检查 Key、分组、模型能力和当前账号，重建转发参数；内部尝试不增加 RPM。替换回执沿用原 ID、费率倍率、请求摘要和时间。首次 2xx 后的传输中断继续按已发送请求对账。

普通 529 复用过载冷却设置，按发出请求时的凭据版本记录。错误规则仅参与客户端最终错误表示；公开上游参数和消息经脱敏，监控保留归一化信息。重试成功使用最终账号结算并记录此前上游状态。下一步核对 401、402、403、429 的账号／模型运行时状态、特定字段拒绝后的请求修正及 SSE 首次语义输出前的恢复。OAuth、代理、Chat 兼容、更多费率与可选任务继续在全量重构范围。

0598 接入固定上游的三个原生 Responses HTTP POST 入口 `/v1/responses`、`/responses`、`/backend-api/codex/responses`。当前交付限于已核实费率的 GPT‑4.1‑mini 及其日期型号、匹配部署 origin 的直连 OpenAI API Key 账号和可按该费率结算的文本请求。鉴权和额度检查复用个人 Key 准入，HTTP 与 WebSocket 独立选号，三个 HTTP 别名共用幂等空间。按 `openai_gateway_handler.go`、`openai_stream_validation.go` 和 `upstream_request_id.go` 核对请求校验和记录来源。有效终止响应先保存计量再结算，传输中断且无法确认用量的回执保留待对账。

SQLite 0225 增加 HTTP 传输标志，原用量筛选继续区分同步、流式与 WS。下一阶段补齐 OpenAI 拒绝后的账号切换、旧端点选择、拒绝详情与运行时账号状态。OAuth、代理、动态定价、其他协议、compact 及可选后台任务继续在全量验收范围内。

0597 将 Anthropic Messages 的 HTTP 拒绝接入原有换号及原子转移回执流程。固定版本 gateway_forward.go 和 gateway_anthropic_passthrough.go 对 401、403、429 及 5xx 允许换号。普通模式另按部署 gateway.failover_on_400 和 GATEWAY_FAILOVER_ON_400 判断已完整读取的兼容性 400，默认关闭。规则匹配上游消息字段，保留候选耗尽后的错误映射。完整非流式 2xx 的 JSON 解析失败采用上游语义 502；普通模式还检查上游结构体已声明计数字段的 wire 类型。读取中断及已解析但无法可信计费的结果进入原对账流程。

按 account.go、ratelimit_service.go 和 failover_loop.go 接入 API Key 池模式。次数默认 3，范围 0–10；缺省状态码为 401、403、429，显式空数组关闭按状态码的同账号重试。重试间隔 500 毫秒，重新准入时不把本请求的预留算成竞争负载。对 502 耗尽按原账号凭据版本记录一分钟临时停调。池模式保留显式临时规则和自定义错误码配置。503 的候选耗尽退避不重置总切换次数；等待期间释放数据库事务，取消请求可终止等待。

下一阶段推进 OpenAI Responses 的 HTTP POST 入口，对照固定路由、非流式响应、流式终止与用量结算。粘性会话和强制缓存计费、多协议转发及运维后台任务继续纳入全量重构。

0596 接入固定上游的 SSE 传输限制，以及原生 Anthropic API Key 付费 Messages 首次输出前的命名错误换号。部署读取 YAML 和环境配置，单行默认 500 MiB，事件默认跟随行上限，单事件默认 4096 行，队列默认 8 MiB。合法的大帧可独占队列，接收端取走帧后释放预算。

换号重新鉴权，从客户端原始字节和请求头构造新请求，排除本次已拒绝的账号，沿用最大切换次数和分组调度规则。SQLite 写事务内校验旧回执、释放原占位并使用原编号重新准入；保留最初的请求摘要、倍率和创建时间，按新账号重新计算占位并检查容量。提交后才向新账号发送请求。已开始的流、无可验证用量的传输故障分别按原有中断及对账路径处理。下一项核对普通 HTTP 上游拒绝的换号条件、单账号池的重试以及候选耗尽行为。

0595 对照固定版 gateway_upstream_response.go、gateway_forward.go、gateway_anthropic_passthrough.go 和 gateway_handler.go，将原生 Messages 的 HTTP 响应头延迟到首个 SSE 事件或心跳。普通模式识别命名的上游错误帧，首个输出前的 overloaded_error 采用 529 语义，其他命名错误采用 403 语义。错误映射复用运维透传规则。已经开始的响应保留线上状态并发送终止错误帧。透传模式继续转发上游帧，按结束标志判断流是否完成。

中途缺少结束标记、读取中断、超时或超过帧限制时，已验证且为正的上游计数沿用同一条计费回执，先持久化 metered 再事务结算。计数可以只含输入或缓存，未报告的响应模型保持空值。普通模式命名错误帧触发的拒绝释放发送回执，不产生账单。其他无法确认用量的中断保留待对账状态。运维记录读取实际 HTTP 状态、已应用的错误规则及最近上游失败。下一步接入 SSE 部署配置中的行、事件与队列限制，以及首个输出前的跨账号切换。其余网关协议和运维后台任务继续在总范围内。

0594 已把运维总开关和高级过滤设置接到现有原生网关错误记录入口。Messages 和计数按返回给客户端的错误响应前 8 KiB 及其中解析出的消息匹配；Responses WebSocket 使用公开给客户端的错误对象。规则可以跳过监控；转发层隐藏的上游文本不参与匹配。错误表继续只写归一化消息、允许的类型和实际观测到的状态码。计数请求先读设置，需写入时在同一短写事务内复核设置并插入。

付费 Messages 的状态码重试、签名修复和思考预算修复成功后，使用最终客户端状态、最后一次被重试的上游状态和固定的脱敏说明写一条记录。结算先于诊断写入；普通成功请求跳过此写入。

后续补齐已提交 SSE 响应后的独立错误记录、其他协议，以及运维查询、指标采集、告警求值、报表、通知投递和清理。

0593 接入原 OpsFeatureSettingsView、OpsRuntimeSettingsCard 和 OpsSettingsDialog 使用的设置读写。运维高级弹窗四个请求各自提交。首次读取缺失的邮件、告警和指标设置时生成各自的默认记录；高级设置缺失时结合部署清理开关返回默认配置。服务端同时检查部署 ops.enabled 和数据库 ops_monitoring_enabled，监控关闭时四组接口返回 OPS_DISABLED。管理员会话及全权限管理 Key 有权操作这些设置。原页面的实时开关、查询模式和指标采集间隔通过系统设置接口保存。

普通 Codex 清单及 Responses WebSocket 在选号事务中读取 OpenAI 用量比例默认值，正的账号阈值优先，同窗口显式禁用优先于两种阈值。达到比率的账号仅从该次候选中排除；窗口重置、快照过期或修改阈值后重新判断。固定清单继续使用原有资格规则。下一项先接入网关错误记录的运维开关与筛选，再推进实际告警、监控采集、报表和清理任务。

0592 已将账号停调接入原生 Anthropic Messages、count_tokens 和 OpenAI Responses WebSocket。Anthropic 的 5 小时窗口取自本地或迁入的会话窗口，7 天窗口取自账号快照。沿用固定版 account_scheduling_threshold_eval.go 对数字和字符串用量的解释，多项超限取最晚恢复时间。阈值检查与 Anthropic 选号使用同一写事务；回退组只参与选号，Key 准入及账务沿用原组。WebSocket 发现需停调时回滚当前准入，在独立短写事务内重查并保存冷却，再重新鉴权选号，拨号期间释放事务。

下一步对照上游运维设置和账号编辑器，补齐 OpenAI 5 小时及 7 天用量比例暂停。其余平台的调度、协议转发和后台任务继续按固定上游范围实施。

0591 将系统设置字段 `account_scheduling_thresholds` 接入既有管理员鉴权、二次验证及字段变更审计。写入接受上游七个平台的整数百分比。省略或提交 null 保留旧值，提交对象整体替换，默认 OpenAI、Anthropic、Grok 为 100。读取旧配置时忽略未知平台，已知平台超出范围取 100。账号覆盖字段 `account_scheduling_threshold` 从原加密凭据读取，编辑器可用 null 恢复继承。Spark 影子凭据编辑仍受原限制。

普通 OpenAI Codex 清单选号读取同组账号的 5 小时和 7 天快照。有效账号覆盖值优先于全局值，100 关闭这项阈值判断。OAuth 快照身份冲突、达到两小时的快照和已经重置的窗口排除在判断之外。多个窗口达标时取较晚的重置时间，同时重置时取较高的利用率。通常只用读事务；需要停调时在短写事务内重读成员、配置和快照，并提交账号状态及调度事件。即使池为空也提交冷却。后续仍需将同项策略接入 Messages、Responses WebSocket 和其余平台，另行接入运维高级设置中的 5 小时及 7 天全局比例阈值。原访问设置整节保存与其他字段的组合仍待验收。

0590 接入普通 OAuth 和 Spark 影子的远程清单。请求准备时在同一短事务解析成员、代理和凭据归属；普通选号对母账号检查 active、自动暂停到期和临时不可调度时间。OAuth 的目的地固定，只取认证所需的 Bearer、账号 ID 和 FedRAMP 字段。OAuth 原生清单逐次获取；客户端 ETag 按最终响应生成。固定组允许混合凭据的成功结果参与有序合并。OAuth 的 401 进入账号状态处理；404、405 沿用 OAuth 自身的终止规则。状态写入前在写事务内比对原凭据标签。上游错误正文只取有限前缀用于识别原因，持久记录使用固定文案。

当前 OAuth 出站 User-Agent 标识为 EasyApi，Version 使用内置默认值，真实上游对该客户端标识的接受情况尚未验证。面板版本配置、合法客户端协商、Agent Identity、运维归因和高级调度阈值仍待接入。

0589 接入普通 Codex 清单和固定失败后的调度回退。固定上游部署配置默认允许 10 次切换，处理器遇到非正值时使用 3 次。每次尝试在新的 SQLite 读取事务内核对成员关系、启用状态、到期策略、持久冷却、API Key 定点额度、账号自己的 5 小时和 7 天自动暂停配置；解析请求后释放事务。普通模式只处理选定账号的响应。自定义端点的 401 终止，404、405、429、5xx、可重试传输故障与无效清单允许切换。失败排除集仅在本次普通调度中使用。后续补运维全局暂停阈值、账号调度阈值的持久冷却写入、运行时隔离、Key 级选号、OAuth 与影子账号，以及客户端版本和运维归因。

0588 接通固定账号均为 OpenAI API Key 时的远程模型清单。授权读取事务中解析成员、凭据和代理，事务结束后并发访问配置的上游。支持 Codex 清单及 OpenAI data 列表、模型描述补全、专用媒体与退役过滤、公开名去重、最终 ETag。客户端缓存验证与上游缓存验证各用自己的 ETag；共享刷新按账号、URL、代理与实际请求头摘要隔离。缓存保留原始响应，读取时结合当前账号快照生成描述。保留 30 秒新鲜期、5 分钟旧值窗口、64 条缓存和单条 1 MiB 原始响应上限。

待接入普通调度选取与有界账号切换、OAuth 与影子账号、客户端版本动态设置和运维归因。包含未支持凭据的固定组继续返回 501。固定组全部失败且允许回退时，有可调度候选的请求仍等调度路径实现。后续需对照固定上游核验原生清单与同步工具字段冲突、无 slug 项的原始 JSON 去重及大清单内存占用。

0587 接入本地生成的 GPT 自定义型号描述，替换遇到未收录 GPT 名称即返回 501 的分支。展示名按服务端规范拼写匹配，推理默认值按 Codex 的独立查找键匹配，指令模板依据原目标名选择。补入固定上游 GPT‑5.1 模板，账号图片输入和 Responses Lite 的 Sol/Luna 别名判定复用模型名识别。远程清单仍需接入账号凭据与代理、响应转换、固定账号有序合并、重试及缓存。

0586 将单组合分组接入 Codex 描述生成，复用管理界面路由预览的匹配优先级。批量读取组内持久启用的能力候选，在同一读取事务中按 Responses 规则、显式账号归属、模型名依次解析。路由清单不可用或仅命中其他端点时，跳过账号归属与名称推断；映射冲突按固定上游的能力约束处理。后续继续补齐非常规 GPT 名称以及远程 OpenAI 清单、固定账号合并和调度回退。

0585 接入其余七种具体平台的单组 Codex 清单。复用多组清单的 Codex 默认型号和过滤规则。Gemini 和 Antigravity 优先匹配原始模型名及其通配规则，未命中时再解析 customtools 别名。DeepSeek 空映射账号按固定上游支持清单参与能力计算，识别重复的 [1m] 后缀。OpenAI 转发规则参与实际元数据目标解析。下一项是单组合组的 Responses 路由、跨平台模型归属及冲突处理。

0584 将多组 Codex 入口接入模型列表合并，复用普通列表的可调度账号目录、分组顺序与转发过滤。按固定上游 BuildCodexModelsManifestForGroups 的实际调用，解析出多个组且无强制平台时按公开名生成描述，不把单组账号的同步能力外推给整张清单。TypeSafe 不贡献 Codex 模型，组合组的 Codex 目录排除该平台；DeepSeek、MiniMax 使用各自的 Codex 默认型号。补齐固定 OpenAI 默认文本目录的描述、GPT‑5.2 指令及 Astra 官方端点工具默认值。其他平台的单组路由、非常规 GPT 名称、远程拉取及调度回退继续实施。

0583 将单 Anthropic、Grok 组接入通用 Codex 清单。模型来源按可调度账号选择，能力比较沿用持久启用的组内账号。源模型和目标模型均检查媒体用途与退役状态。Grok 图片输入优先读取已同步的输入类型，缺失时按账号端点与具体文本模型判断。两种模型族的描述也可用于单 OpenAI 组的公开别名。其他平台及跨组清单、其余 GPT 系列、远程清单和调度回退待继续实施。

0582 单 OpenAI 组 Codex 清单按固定上游的 uniqueCodexMappedModel、groupCodexModelMetadata 处理不同映射目标。能力完整时逐账号取快照，缺失且显式冲突时按公开模型的规则限制推理与模态。普通自定义模型和 DeepSeek 走配置描述模板。GPT‑6.2 Sol/Astra 在快照合并后应用固定的上下文、服务层级、推理档位和输入类型。剩余工作包括其他 GPT 系列、Claude、Grok、跨组清单、上游获取及失败回退。

0581 在分组 Messages 映射和 Codex 清单生成之间复用 GPT‑6.1 模型名称识别。Sol 接受有效日期和 ultra，Terra 支持上游规定的空格、下划线及推理档位写法。沿用原始名称查找快照、生成公开 slug 和处理 Terra 的 Responses Lite；通配候选按账号转发、透传、模型白名单与 OAuth 默认模型范围判定。多个不同目标的描述能力、其他模型族以及固定账号的远程获取和回退仍需补齐。

0580 将已支持的两种 Codex 描述接入账号 upstream_model_metadata 投影。分组优先级和账号优先级决定首个非空显示字段的读取顺序。推理及输入类型使用规范化交集，上下文窗口和最大窗口分别检查各候选的声明；Sol 规范名称沿用固定上游对推理和模态的保护。其他模型族、别名目标冲突、远程清单及回退仍在开发范围内。

0579 接入单 OpenAI 分组中 Sol、Terra 两种规范 ID 的基础描述。使用固定上游附带的官方 JSON，保留扩展字段和 model_messages。读取所有持久启用的组成员确定别名指向，再按实际候选账号种类处理工具能力。已到期且自动暂停的账号可参与能力比较，其固定清单请求和普通调度仍受到期限制。剩余工作包括其他模型族、名称变体、同步元数据覆盖、目标冲突、远程清单及回退。

0578 接入单 OpenAI 组清单的显式映射优先级、空池错误与固定名单资格。组内账号的持久启用状态和到期策略用于固定名单；普通候选与显式映射还要求临时冷却结束。显式来源支持启用的自定义清单用通配映射补入具体模型名。固定名单通过迁移来源解析旧账号引用。当前仍需实现可见描述生成、上游清单获取、多个固定账号合并、部分失败及普通调度重试。

0577 接入普通模型目录和 Codex 请求分流。普通目录按主组及绑定顺序合并模型，对可调度账号读取映射，并应用各组的自定义清单与隐藏规则。多组结果再次按主组过滤。固定上游依据为 gateway_handler.go 的 Models、collectModelIDsForGroups、modelIDsForGroup 及 gateway_service.go 的 GetAvailableModels。三个 Codex 入口已支持纯 TypeSafe 清单和 ETag。其余分组目前返回 501；后续接入配置生成、固定账号、调度回退及模型元数据。

0576 将分组管理详情和列表中 Codex 模型清单的 account_ids 接入旧账号绑定解析。只有清单、没有模型路由的分组也参与同一次批量查询。原有顺序、启用及回退开关随配置回读。清单端点使用固定账号获取模型及回退调度仍须独立交付。

0575 分组模型路由在管理详情、列表及 Anthropic 选号时解析迁移前的账号 UUID。批量查询只处理规则中出现的引用，要求绑定来源匹配迁移清单，目标账号仍为该组成员且未删除。与已有本地账号 ID 相同的引用保留本地含义。原始配置继续用于迁移对账。

0574 在原生 Anthropic count_tokens 的账号选择中接入最近使用时间。固定上游 gateway_scheduling.go 的 selectAccountForModelWithPlatform 在路由候选和普通候选中均优先从未使用过的账号，其次取更早的 LastUsedAt。直接 API Key 路径沿用当前组资格检查和优先级。会话亲和及其他类型账号仍待接入。

0573 付费 Anthropic Messages 的普通负载选号接入部署项 gateway.scheduling.prefer_soonest_reset，默认关闭，环境变量 GATEWAY_SCHEDULING_PREFER_SOONEST_RESET 可覆盖 YAML。开启后，同优先级普通候选优先使用重置时间最早且在未来的会话窗口，再比较负载率与最近使用时间。模型路由名单内的排序与 count_tokens 继续使用各自的上游规则。

0572 在已接入的付费 Anthropic Messages 选号中按账号负载因子计算整数负载率；未配置因子时使用并发上限，二者均未配置正数时分母为 1。可用候选按路由名单、优先级、负载率及最近使用时间排序，付费请求的完全平局随机打散。负载分子目前取未结算回执数；等待数、粘性会话与优先选择特定会话窗口另行接入。

0571 直连 Anthropic 的付费 Messages 选号先检查候选账号是否有空位，再按模型路由与账号优先级排序。占用量与账本准入一致，使用 state 非 settled 的请求数，零上限沿用无限制语义。count_tokens 沿用原排序。全部合格账号满载时的等待队列、超时与粘性会话仍待实施。

0570 在直连 Anthropic Messages 和 count_tokens 选号中读取实际调度组的 model_routing。规则先匹配非空精确项，再匹配末尾星号；重叠通配符在 Go 基线中由 map 遍历决定，Rust 选择最长前缀。组内优先账号仍需通过已实现的可调度性、模型与凭据检查。并发已满时的等待、负载感知及粘性会话另行跟踪。

0569 更正此前对无效请求回退的判断。核对固定提交 385a740 的字段引用后，确认管理端和鉴权缓存保留 fallback_group_id_on_invalid_request，原生 Messages 处理与选号路径未使用该字段切换分组。Rust 已允许启用该设置的分组继续按正常路径计费。普通 Claude Code 回退仍由 fallback_group_id 控制。

0568 将账号对模型别名的精确映射结果从选号传入付费 Messages 准入。原组合组和回退组合组采用相同规则：所选账号须精确声明别名，最终发送模型须有已支持费率。请求别名、实际发送模型和供应商回执模型继续分别记录。其他协议、费率及无效请求回退仍待接入。

0567 接入 Anthropic 原组回退到组合组后首次解析为 Anthropic 的路径。固定上游 gateway_scheduling.go 的两个选号入口使用 any，解析结果保留在调度上下文；gateway_forward.go 和 gateway_count_tokens.go 按 handler 中的请求模型应用账号映射。Rust 分别传递选号模型与请求模型。付费准入仍限已接入费率；仅在目标组声明所有权的未定价别名、非 Anthropic 平台和无效请求回退另行跟踪。

0566 接入已解析到 Anthropic 的组合分组普通回退。按固定上游 composite_platform.go 的 resolveCompositeRouteDecision，进入另一组合组时沿用请求上下文中的解析结果；原组解析出的模型和账号所有权要求继续参与目标组选号。Anthropic 原组进入组合目标组时需要另行核对首次解析及转发语义，其他协议和无效请求回退仍待实施。

0565 在直连 Anthropic Messages 与 count_tokens 选号时执行 Claude Code 专属限制。原组和回退目标均为 Anthropic 时，普通客户端可沿配置链选择目标组账号。额度检查、RPM、回执与费率继续使用 API Key 原组。组合组转入回退组、跨平台回退、无效请求回退仍待实施。

0564 按固定上游 gateway_handler.go 的 detectInterceptType 和两种响应实现，在 Anthropic API Key 的 Messages 路由接入账号级预热拦截。选定账号并校验调用资格后识别请求，命中时直接响应。验收覆盖开关、普通转发、预热、建议模式、单 token 探测和结算笔数。

0563 已接入付费原生 Haiku Messages 的 output_config.effort；普通与流式共用准入回执。按固定上游 gateway_handler.go 的 submitForwardUsage 和 gateway_request.go 的 NormalizeClaudeOutputEffort 记录显式强度。其它模型、跨账号重试和其它 output_config 字段仍需分别接入。

0562 为已接入的 Responses Mini WebSocket 写入请求与有效推理强度。与准入回执在同一事务提交，结算后通过原生用量接口读取。待全量测试核对缺省、显式请求、账号覆盖、模型后缀和受限管理员响应；其它协议仍需逐入口接入。

0561 将账号级推理强度接入付费文本 WebSocket，每次按复核后的账号配置和本轮模型独立求值。Docker 验收覆盖分组转发、组合路由、账号转发和强度覆盖共同生效的情况。用量记录的原始及实际强度字段以及其他协议入口仍待接入。

0560 付费文本 Responses WebSocket 每轮在新一轮准入事务中读取分组推理强度策略。按请求模型选择一条映射，再降级或拒绝超限值。拒绝时在登记计费回执前以 WebSocket 1008 关闭；准入摘要保留策略改写前的载荷。实际发包、拒绝后无账单、计费及连接行为待 Docker 验收。账号级推理覆盖、其它协议及用量中的请求强度与实际强度仍待接入。

0559 补齐分组推理策略的业务校验错误详情与规则序号。待验收时在原页面提交一组含错误的多行规则，核对 HTTP 响应、提示以及回读状态。实际网关请求的推理强度策略仍需按协议接入。

0558 接通分组推理强度策略写入。显式提交的非法配置返回 HTTP 400，并区分上限、动作与映射错误码。部分错误消息目前使用通用说明，上游会定位具体值或规则序号。网关逐请求应用映射和上限、拒绝响应、用量中原始及实际强度仍需逐协议实现和验证。

0557 接通分组回退配置保存。校验和更新在同一 SQLite 写事务中进行，编辑订阅类型时重新检查原有无效请求回退。在 Docker 验收原分组选择器及其清除操作时，需区分上游接口对 null（保留）和空字符串（清除）的处理。网关实际回退的触发条件、权限、扣费与用量归属仍需独立实现和验证。

0556 接通分组视频价格编辑。创建、编辑和回读共用价格表规范化逻辑；每次显式提交替换整表。全量验收时分别检查分组页面保存、API 回读、旧数据及实际视频调用计价。

0555 接通分组编辑页 i18n 整表替换，沿用创建时的语言标签和名称长度校验。已迁入的译文仅在显式提交对象时替换。全量重构后核对管理端编辑和清空、用户端语言选择和默认文本、重启回读以及失败回滚。

0554 将分组创建和更新的 OpenAI 调度配置写入统一到同一事务路径，补齐编辑时返回 501 的字段。按固定上游的平台规则保留或清零，并复用现有 Messages 模型名规范化。Docker 验收需核对原编辑页打开、保存、清空、权限与重启回读，同时对相应协议的准入、路由和计费分别验收。

0553 接入账号级转发规则的写入与读取。规则来源允许末尾通配符，来源和目标均检查退役模型，去除两端空白后检查重复来源。混合平台批量设置会拒绝整批。全量重构后验收单条创建和更新、普通用户权限、批量更新与备份混合行失败，并结合 0552 场景核对最终发送模型。

0552 接入旧备份中的 OpenAI 账号级模型转发。WebSocket 在分组和组合路由选出模型后，按账号转发规则解析最终发送名。计价范围外的路由别名需要账号转发命中或已有的组合路由账号所有权证据，最终发送模型仍需有受支持费率。Docker 验收应对照两条规则的优先级、发送帧和结算，并覆盖原有无账号规则的路径。账号创建、编辑与批量更新接口的转发规则规范化仍待核对。

0551 接通 Responses WebSocket 的分组转发。每轮在退役检查和组合路由前解析来源模型，按目标模型检查计价与账号资格。已有连接可以在同一账号、相同凭据和请求头下处理独立的新模型请求；带 previous_response_id 的请求仍检查当前连接锚点与路由。付费发送前重新核对权限、路由及并发资格。需在 Docker 验证首轮、续接、切换模型和撤销路由；完整非文本协议及跨账号故障转移仍待实施。

0550 已接入 Anthropic API Key 消息与 Token 计数的分组模型转发。分组规则只应用一次，随后检查目标模型是否退役，再选择组合路由和账号。付费准入检查路由模型与实际发送模型，幂等摘要保留客户端请求内容。同步及 SSE 响应复用已有模型名恢复逻辑。需在 Docker 核对普通及透传、组合路由、精确与通配匹配，以及相同请求号重交后的单次扣费。Responses WebSocket 尚待实施。

0549 接通分组创建、编辑时的模型转发规则保存。固定上游依据为 GroupsView.vue、admin/group_handler.go 和 service/group_model_forwarding.go。全量重构后从原页面修改已有规则、清空并重启回读，核对普通用户权限、非法批次回滚和迁入规则保留。Anthropic 消息及计数、Responses WebSocket 对实际模型改写仍有拒绝分支，需继续接通并验证请求模型、上游模型和账单归属。

0548 已将付费 Responses WebSocket 的文本事件接入 0547 的模式设置。每次建立上游连接时读取模式，每轮从读取客户端请求帧开始计时，首次符合条件的事件决定首 token 耗时。总耗时也从该轮请求帧起算，包含路由、建连与准入。待全量重构后验证模式切换、续接、取消和断连结算。其它流式协议及非文本事件仍按各自入口跟踪。

0547 接入网关页 openai_ttft_mode 的读写、审计字段及旧值迁入。Docker 验收需覆盖两个选项、空值、无效批次回滚及重启后读取。网关整页仍有未接入的字段；流式入口的可见输出和语义事件计时边界仍需对照固定上游逐协议实现与验证。

0546 接入自定义错误码的账号停调。Docker 验收分别使用空列表的 418 和显式列表的 422，核对账号详情、调度开关和下一次请求；另需核对临时不可调度规则优先级及恢复操作。跨账号故障转移仍待实施。

0545 接入按账号错误码配置执行的同账号通用重试。Docker 验收需覆盖配置关闭、空列表、列表内外、首次失败后成功、连续耗尽、十秒窗口、冷却和单次结算。跨账号故障转移仍待实施。

0544 接入预算整流。Docker 验收分别核对普通和透传账号、设置开关、两类上游约束、adaptive、32000 与 32001 的上限边界、并发余额不足、流式计量和重复提交。需要用一次大于原输出上限的成功回执核对流水。

0543 接入工具签名第二阶段重试。Docker 验收核对首次签名错误、第二次工具签名错误和第三次成功的实际发包与单次结算，还需检查非工具错误、十秒窗口耗尽、流式响应、第三次被拒和中断待对账。thinking 预算调整仍待实施。

0542 接入普通 Haiku 付费消息签名整流的首次重试。Docker 验收需覆盖开启及关闭设置、透传账号、同步及流式响应、重试前已耗尽十秒、重试连接中断、同键重交和单次结算。工具签名的第二次重试及预算调整仍待实施。

0541 接入 Haiku 4.5 付费消息的 thinking 参数、历史块和普通账号首发筛选。Docker 验收使用同一段签名、无签名及 redacted 历史切换普通与透传账号，核对实际发包、返回正文、重复提交和每笔结算。付费消息收到 400 后的签名重试和预算整流仍待实施。

0540 接入请求整流器管理接口、旧设置迁入和普通 API Key 的计数重试。Docker 验收覆盖原页面保存、缺失及损坏的旧配置、默认关闭、自定义关键词与内置签名错误、模型映射、透传例外、一次重试后再次失败和计费回执。付费消息的签名及预算整流仍待分别接入。

0539 对齐普通和透传账号的计数端点缺失响应。Docker 验收用同一账号切换模式，对照明确指向计数端点和一般资源缺失的 404，再核对 429 正文及消息计费回执数。普通计数请求的签名错误重试仍待接入。

0538 接入旧库错误透传规则的只读采集和候选库写入。Docker 验收使用固定上游 PostgreSQL 和 SQLite 0218，比对旧规则的 UUID、三个列表、优先级、启停、监控选项和微秒时间，再从原弹窗读取并触发启用及停用规则。重跑和冲突回滚须分别验收。

0537 接入账号管理页的错误透传规则和 Anthropic 消息入口。Docker 验收需从原弹窗新建、排序、编辑、启停和删除规则，对照普通用户权限、优先级、any/all 匹配、8 KiB 关键词边界、错误监控与账务回执，再验证重启后规则仍生效。历史规则迁入、其他网关入口及故障转移仍待实施。

0536 接入默认 400 正文返回。Docker 验收覆盖同步与请求流式但首帧尚未发出的场景，逐字节对照返回正文，并核对错误历史、同键重试、凭据回显、空正文、512 KiB 边界和异常断流。Rust 在正文超限、读取不完整、非 UTF-8 或识别到账户密钥或自定义头值时回退通用 400；固定上游默认可返回截断的字节。自定义错误规则和故障转移仍待接入。

0535 接入 Anthropic 消息入口在收到上游 HTTP 错误、尚未开始向客户端输出时的默认状态映射。Docker 验收按账号隔离 401、403、404、429、503 和 529，核对响应、本人错误详情和数据库回执。400 原始正文、自定义错误透传规则、账号重试和故障转移仍待接入。

0534 接入延迟加载工具的缓存标记清理。Docker 验收需用相同工具列表走普通、透传账号的消息和计数入口，核对顶层与嵌套布尔值、字符串、数值、空值，以及相邻工具各自的缓存标记。

0533 接入消息与普通计数入口的嵌套空文本清理。Docker 验收按普通和透传账号分别发送消息及计数请求，对照合成上游收到的顶层内容、工具结果、空格与图片，并核对计数请求和消息结算的区别。

0532 接入用户消息和工具结果的图片块。Docker 验收需覆盖图片与文字混排、仅图片输入、缓存控制、URL 和 Base64 来源，并核对发送给上游的内容、错误响应、重试及最终流水。Files API 的 file_id 来源仍待独立接入。

0531 接入 Haiku 客户端工具的两轮调用。Docker 验收需核对工具定义、调用 ID、参数、结果与账单，分别检查重复提交和会产生额外费用的服务端工具。流式工具参数片段、带图片的工具结果及服务端工具费用仍待分别验收或实施。

0530 接入已支持文本费率下的 CLI 标记与请求元数据。Docker 验收使用上下限相等的版本分别发送同步和流式文本，对照上游请求体与头、客户端输出和每笔结算。其他 Beta 组合与工具请求仍需按协议和计费条件接入。

0529 已将 0523 的上下限设置接到 Anthropic 消息入口。Docker 验收需核对已识别 CLI 的上下限等值、越界、关闭限制、普通 SDK、两种元数据格式及 count_tokens 例外，并检查拒绝时上游调用次数和新增计费记录。通过版本校验后的请求仍按对应模型和协议的进度验收。

0528 接入旧备份中代理字段和包头的显式 null。Docker 验收需向账号导入和代理导入分别提交混合备份，核对有效代理、无效代理及依赖失败代理的账号，并核对缺少必需数组时的整包拒绝。

0527 对齐账号备份中 null 与缺失字段的解析和行级必填校验。Docker 验收时通过原导入页提交混合批次，核对有效账号保存的并发与优先级、无效行序号与错误说明，再重交同批数据核对回执和实际账号数。

0526 接入候选库设置逐表对账输出。Docker 迁移验收时，对同一旧库快照各运行一次候选库验证和发布，比较两份输出中的 `setting_rows_audit` 与源库聚合计数，并核对后台页面对缺失与显式空值的显示。

0525 已接入网关分区 Grok 三项设置的读取、部分更新、审计及旧库迁入。待按上游核对 Grok 转发时的模型映射、账号指定地址和全局地址模式优先级，随后在 Docker 用原页面保存、重载并与实际请求交叉核对。整页保存仍依赖其余网关字段接入。

0524 接入模型兜底设置的读写、审计、部分更新及旧库迁入。固定上游在 Antigravity Gemini 调用路径检查总开关，而 GetFallbackModel 只对 Anthropic 与 OpenAI 返回模型名。验收需对照实际平台和错误条件核对上游请求次数；不得从设置回显推断已实现失败重试。网关分区剩余字段仍须接入后测试整页保存。

0523 已接入 Claude Code 版本上下限的读取、保存、审计和旧库迁入。后续需处理原 gateway 分区的其余字段并通过原页面整体保存；运行时版本检查按固定上游限定到已识别的 Claude Code 客户端，count_tokens 例外。Docker 中应同时验证缺失版本、越界版本、等于边界和普通客户端的行为。

0522 已接入全局 1h 缓存 TTL 开关的管理 API 与迁入。后续在 OAuth 和 Setup Token 消息路径上接入请求体已有 ephemeral 块的 TTL 替换，以及普通响应和结算的 TTL 分类。账号级覆盖优先；仅启用全局注入时，固定上游将缓存创建用量归入 5m。Docker 验收应分别使用 API Key、OAuth 和 Setup Token 账号核对上游请求、返回字段及账务。

0521 已接入 Anthropic 扩展事件的转发和缓存计数采集。Docker 验收时，通过账号编辑入口切换透传，使用相同上游响应核对两种模式的正文与用量历史。缓存 TTL 配置对普通流计数和响应字段的影响仍待核对。

0520 已调整 0519 记录的首个结束事件后提前关闭问题。Docker 验收需核对重复结束事件、尾部用量更新、结束后业务错误及连接重置。普通和透传模式还需对照固定上游检查含未知事件或非 JSON 数据时的转发及用量判定。

0519 接入 Anthropic 流结束标记和透传尾帧处理。待核对首个结束事件之后上游仍发送数据的情况，如 `message_stop` 后附加 `[DONE]`。现实现结算后发送首个结束事件并关闭，下次需对照固定上游的后续事件转发和读取错误行为。

0518 接入普通 SSE 下 Claude Code 的空增量心跳。Docker 需安排版本边界、普通和透传账号、不同块交错、未知增量以及消息结束后的行为对照。核对实际心跳时序、流内容、最终用量和账务回执。

0517 接入 SSE 空闲超时到账号处置的写入。Docker 验收需通过设置页分别保存关闭、none、临时暂停和错误状态，观察多请求共享固定窗口、跨账号隔离、首次超时后重启、达到阈值后的账号详情与调度、点击恢复后的选择。另测凭据轮换、已有更长期限、客户端先断开和处置写入失败。

0516 接入流式消息的响应头等待、数据间隔和 ping 心跳，解除之前的 30 秒整请求时限。Docker 需验证持续超过 30 秒的活跃流、连续心跳期间上游停滞、半个透传事件、三项时限分别关闭，以及客户端断线后的记账。超时后的账号累计及处置、特定客户端使用的空增量心跳仍待接入。

0515 接入直连 Haiku 4.5 文本 SSE。Docker 需覆盖逐事件到达、跨块及 CRLF、缓存明细增量、身份重放、客户端断开后上游完成、无结束事件、落账期间中断，以及流式筛选与实际扣款。当前直连 HTTP 客户端的总超时仍为 30 秒，单事件上限 1 MiB，慢客户端写等待为 30 秒。可配置的流间隔超时、心跳及超时后的账号处置仍待接入。

0514 接入流超时处理设置及旧库迁入。Docker 需通过原页面核对默认、边界、三个动作、关闭时校验和重启回读。后续须接入 SSE 数据间隔检测、按账号累计、阈值到达后的动作及其对调度的影响。

0513 接入普通消息成功响应的模型还原、缓存读取字段补全、状态及响应头过滤。Docker 需对照普通和透传账号、复合分组、上游返回不同模型、未改写时正文原文、改写后的校验头与回执模型。流式消息的逐事件改写仍待接入。

0512 接入原 Anthropic API Key 编辑弹窗的转发配置。Docker 需从已有备份读取选项，经编辑页切换 Bearer、x-api-key 和透传开关，检查真实出站头、清空后的备份、权限与重启回读。联网搜索模拟的配置保存和工具调用执行分别验收，后者仍待实现。

0511 接入账号级缓存时长覆写的编辑和回显。Docker 需从旧备份导入两种适用账号，通过原页面保存 1h、5m、关闭，核对列表、详情与重新导出的备份。OAuth 与 Setup Token 网关仍需实现响应明细改写、最终计费分类和用量标记，包括上游已返回目标时长的情况。

0510 接入非流式 Haiku 4.5 文本的标准缓存费率。Docker 验收需核对两个写入时长同时存在、只返回合计、明细超过合计、只有明细、兼容字段 cached_tokens，以及用量页、余额和账本之间的一致性。复测并发请求、计量后中断、重启恢复和旧回执。强制缓存计费、自定义费率和流式缓存用量仍待接入。

0509 接入已有 Haiku 4.5 文本费率的非流式透传消息。Docker 需验证账户选择、模型映射、请求头和正文处理、结算、重复幂等键、进程中断恢复、成功状态和原始响应。当前出站请求使用 identity 编码；压缩响应、其余费率、工具及缓存用量、流式消息和上游错误透传仍须分别接入。

0508 接入透传计数的响应头配置。Docker 轮次需挂载旧 YAML，分别验证默认值、开启与关闭、环境变量覆盖、两份名单包含同一头、多值头、禁止手动复制的传输头和正文媒体类型。透传消息和流式入口仍需接入并单独验收。

0507 接入计数端点缺失 404 分类、普通成功响应原文及读取上限。Docker 需核对普通与透传的端点缺失、模型缺失、其他状态、嵌套错误、压缩错误正文、账号临时禁用规则和读取超限。运维高级设置中的计数错误记录开关及开启记录后的历史归类仍待接入。

0506 接入直连 Anthropic API Key 的鉴权模式及透传计数。Docker 需通过原账号表单切换鉴权和透传，核对模型映射、请求头覆写、空文本块、请求体清理、压缩响应、账号归属及零扣费。仍需实现透传消息（含流式）、自定义响应头过滤配置、明确表示不支持计数的 404 及其运维记录语义。

0505 接入 Beta 策略设置、旧配置迁入和已支持的普通直连 Anthropic API Key 入口。Docker 验收时通过原页面修改规则，核对默认策略、显式清空、首条命中 block 的消息、模型映射前后的匹配、计数请求、账号覆写、拒绝时零上游调用及零计费预留。继续补齐其他账号类型和模型的请求与计费路径。

0504 接入 OpenAI 图片工具不可用冷却的设置和迁入路径。全量重构前需接入图片网关对工具缺失错误的识别及图片模型限流；Docker 验收要区分工具不可用、图片 429、普通文本调用及已有错误码处理策略。

0503 接入 529 过载冷却设置、旧库迁入和网关处理。Docker 验收需覆盖分钟边界、关闭开关、原有期限、凭据轮换、重启，以及数据库设置读取失败时采用部署配置。其他网关的 529 处理仍需单独核对。

0502 接入 429 默认回避设置的读写、迁入和 Anthropic 网关消费。Docker 验收应通过原页面保存关闭、最小及最大秒数，模拟无重置时间与带明确期限的 429，对照冷却时间并重启核对持久性。其余平台的调度路径仍需分别验证。

0501 接入通用 429 响应到账号会话窗口的写入。Docker 验收需分别核对调度冷却时间和页面窗口终点，覆盖五小时与七天重置头并存、仅聚合头、缺少有效重置头、模型级耗尽以及与成功响应交错。可配置的兜底冷却和流式入口仍需核对。

0500 已接入非流式消息的 Fable 周窗口恢复。Docker 需覆盖恰好 95%、显式拒绝或超阈、不同原因、迁入旧记录、重复恢复、429 与成功响应乱序，并验证后续 Fable 调度选取。主动用量查询和流式入口的恢复仍需核对。

0499 接入被动用量密文更新及周用量投影。Docker 验收应同时核对只有周窗口的响应、窗口滚动、重启、凭据轮换和并发写入。流式与 429 采样、Fable 模型限流恢复仍需分别实现和验证。

0498 接入非流式消息成功响应的五小时状态与起止时间。Docker 验收需覆盖秒及毫秒重置时间、越界回退、预测整点、已有迁入窗口、并发采样和重启。流式、429、使用率采样及限流清除需分别对照上游并验证。

0497 已接入来源绑定的会话窗口回显。全量重构后在 Docker 比对旧库微秒值、空值、过期状态、分页和倍率排序，并核对账号列表自动刷新。新请求从上游响应头采样窗口的写入流程仍需接入。

0496 接入批量修改 RPM 和消息队列配置。全量实现后用两条初始缓冲值不同的账号，在原页面分别按勾选和筛选提交，检查关闭 RPM 和恢复全局队列设置后的读回及导出。配置回显、实时计数、请求串行及节流分别验收。

0495 已接入 Anthropic 账号容量配置编辑。Docker 验收应先导入旧备份，通过原弹窗回读、修改、关闭并重新导出。核对手工缓冲优先级、并发数与最大会话数的默认缓冲、RPM 下限和上限。当前活跃会话数、实时 RPM 与调度限额须另行验证。

0494 接入账号容量列的窗口标准费用。全量重构后的 Docker 验收应覆盖有效窗口、到期整点回落、部署时区、无结算记录、迁入账号 ID 绑定，以及新增结算后自动刷新。固定上游的活跃会话、RPM 及调度侧的费用限制仍需分别验证。

0493 接入账号页条件刷新。Docker 验收需通过原页面观察首次加载、相同查询的 304、切换筛选及页码，以及请求进行中和取消后的并发数。记录大列表耗时和响应流量；每次轮询仍需生成当前页以检查实时字段。调度评分、窗口费用、会话数及 RPM 的页面行为需分别核对。

0492 接入账号库已保存的订阅档位。全量重构后的 Docker 验收应对照 PostgreSQL 和候选 SQLite，核对归档行数及 NULL 数量。从同一备份分别做普通导入和首次来源绑定，对照列表、条件导出、批量目标；修改账号后重导，确认保留修改结果。

0491 已接入账号隐私模式筛选。全量重构后的 Docker 验收需导入含不同隐私状态的合成备份，通过原页面核对数量、跨页选择、条件导出及批量编辑目标。单独验证子账号自身值与父账号展示值不同的情形。实现先用 SQL 缩小范围，再逐条解密，并在当前事务内复用匹配 ID。大账号池需记录列表延迟、内存和批量写事务持锁时间。

0490 接入账号列表及筛选导出的上游计费倍率排序。Docker 验收应覆盖成功及失败的可用快照、旧快照、过峰时间点、未知值、并列 ID、分页及显式 ID 导出顺序。此排序需扫描并解密全部匹配账号，需记录大账号池下的耗时与内存。

0489 接入账号最后使用时间的迁入、已结算本地请求回填及列表排序。Docker 验收需核对新旧账号混排、空值、同一微秒的 ID 次序、延迟结算和重放；同时核对迁入负载系数及编辑后的重导。未产生本地结算的调用路径需按固定上游独立核对。

0488 接入账号分组关联快照及首次绑定恢复。Docker 验收需核对多分组优先级、同名不同 ID、未分组、源分组已软删除、快照后删除或恢复分组、管理密钥范围、调度选取和更改归属后重导。首次绑定失败须核对账号及同批代理的回滚。

0487 接入旧账号 error_message 与 temp_unschedulable_reason 的加密归档和绑定恢复。Docker 验收需从旧库导入自由文本、结构化原因、空值和超限记录，核对详情、临时禁用状态、清除后重导及密文损坏时的回滚。

0486 从旧库采集账号状态、允许调度及临时禁用期限，并在首次绑定时恢复。Docker 验收需分别检查 disabled、error、active 且禁止调度、临时禁用尚未到期及到期后的账号，核对列表、详情、修改后重导和调度选取。原始错误消息与临时禁用原因的迁移仍待接入。

0485 接入旧账号已有的限流与过载期限。Docker 验收需从 PostgreSQL 快照迁入含过期、有效、空和亚秒期限的账号，核对原页面、调度选取、管理员清除及跨回执有效期的重导。固定上游的 Gemini 消息请求在 429 时按响应体及账号类型设置冷却，实时派发与写入另行验收。

0484 接入旧 YAML 的 gemini.quota.tiers 与 gemini.quota.policy。Docker 验收需挂载合成配置，分别核对显式路径、目录搜索、环境变量替代文件策略、库内局部覆盖、文件缺失和无效 YAML 的启动结果。账号调度冷却仍待接入。

0483 接入 Gemini 单行和批量用量查询成功后的认证错误恢复。Docker 验收需分别检查管理员、全权密钥和受限密钥，以及查询失败、并发修改、普通错误、恢复写入失败时的账号状态及调度通知。旧 YAML 配置及调度冷却仍待接入。

0482 接入旧数据库 gemini_quota_policy 的采集、回读及 V1/V2 限额解析。默认额度先应用 GEMINI_QUOTA_POLICY 环境变量，再应用库内规则。旧 YAML 配置文件的直接读取、tiers 配置和调度冷却策略仍待接入。Docker 演练覆盖设置缺失、空值、旧档位别名、共享日池配合独立分钟池、非零流水及回退。

0481 接入 Gemini 默认配额和按请求模型汇总的本地流水。后续接入配置文件与旧库设置中的 V1、V2 配额覆盖及其优先级，核对查询成功后的账号错误状态恢复。Docker 验收需覆盖历史绑定与原生流水、账号隔离、Flash/Lite 归类、分钟边界、洛杉矶夏令时切换、用量超过上限及批量部分失败。

0480 实现 Anthropic 合成账号手动刷新和通用 Setup Token 的五小时估算。Docker 验收需核对单行、批量、合成统计优先级、真实流水及过期窗口，并观察合成账号刷新时的对外请求数。普通 OAuth 主动查询与 Gemini、Antigravity、Grok 专用渠道仍待实现。

0479 将来源绑定 ZIP 的离线预检对齐 Rust 接口接受的格式头、10000 条记录上限和 8 MiB 请求上限。验收时分别将格式错误及超限条目放在有效账号后，用预检与正式命令核对定位结果和候选库写入数，再用恰好达到上限的有效备份核对实际提交与回执。来源或凭据冲突另用候选库验收。

0478 补齐固定上游导出器能写出、普通页面导入器不接受的两种账号类型。Docker 验收需分别从旧库导出 Bedrock 和服务账号，用原页面提交同一数据，再用来源绑定 ZIP 迁入，核对逐项错误、凭据脱敏、绑定回执及重导后的账号数。

0477 接入旧库五小时会话窗口迁移与回读，窗口流水统计使用有效的旧窗口起点。消息网关当前只选择 Anthropic API Key，OAuth、setup-token 的实时响应头采集仍待接入。Docker 验收需从 PostgreSQL 快照迁入合成账号，绑定后在列表核对有效、过期和缺失窗口，并对账窗口内费用。

0476 为账号用量两个入口接入密钥路由权限及读取事务内的账号范围复核。Docker 验收应分别覆盖未分组、多个分组、跨规则条件不能拼接、缺失或已删除目标、影子与母账号独立授权、密钥撤销及完整管理员原有行为。

0475 接入管理员账号用量批量入口及单个被动读取，复用历史来源绑定与窗口流水统计。后续接入真实五小时会话记录、各渠道主动查询、受限管理密钥的账户范围校验及合成 UI 样本覆盖。Docker 需用原列表混合账号、单行手动刷新及历史库对账分别验收。

0474 为带来源清单的账号 ZIP 增加离线结构预检，正式导入也会在第一次提交前扫描所有条目。Docker 演练需覆盖三类状态、靠后文件损坏而前面的账号尚未提交、离线预检后目标库报告来源或凭据冲突。

0473 在来源绑定重放前核对目标账号的删除状态。Docker 验收须通过管理接口删除目标账号，分别在回执有效和过期时重导，并核对绑定、账号数量、脚本退出状态与迁移对账清单。

0472 补齐 OpenAI Compact 模式与 OAuth、setup-token 的 WebSocket 设置回显和保存。验收分别核对历史观测、三种账号的弹窗保存、Compact 专用模型映射及实际派发；后两项不以模式字段回显为通过依据。

0471 接入单个 OpenAI API Key 的 Responses 与 WebSocket 模式保存及回显。Docker 需覆盖迁入旧开关、显式关闭、切回自动、并发探测及重新打开弹窗。原生 WS 池已识别能力标记字段；HTTP 自动分流与各 WebSocket 传输方式仍需独立核对。

0470 接入 OpenAI API Key Responses 探测的三个管理入口。探测使用已配置的账号代理和允许的上游地址；请求在数据库事务外执行，写回时核对账号加密数据与代理 ID。待核对固定上游的 Codex 探测请求头、TLS 配置、实际网关分流与并发变更后的重探行为。Grok 导入探测仍待接入。

0469 接入四个国产供应商的账号模式、协议编辑及按平台判定的 Responses 状态。状态与凭据在同一事务内保存；导入时沿用旧数据。Docker 需用原编辑弹窗核对回显和无新密钥时的保存，再独立核对实际派发协议。OpenAI API Key 的网络探测以及 Grok 创建后探测仍待接入。

0468 接入批量创建主流程、幂等回执及 OpenAI OAuth 隐私设置。后续接入固定上游创建后触发的 OpenAI API Key Responses 能力探测、Grok 导入探测。Docker 验收分别核对部分成功、写入中断、回执重放、后台动作和重启后的账号数量。

0467 已接入批量修改指定账号凭据字段的独立入口。Docker 验收需覆盖缺少账号时整批无写入、缺失值与显式 null、重复账号、Spark 影子账号逐项失败、失败项重试，以及与其他凭据修改交错时的保存结果。

0466 修正 Drive 回执解析及状态判断。固定上游 `GetStorageQuota` 对 JSON 字段类型错误与十进制字符串解析失败有不同处理。Docker 需同时验单个与批量层级刷新失败后数据库保留原观测。已核对 `RefreshTier` 的 `storage_info` 来自完整账号 extra，Rust 目前仅返回账号详情可见字段及 Drive 观测。迁入账号的未知扩展可含私有数据，完整 extra 的响应兼容性仍为开放项。

0465 已接入 Antigravity 的 `exchange-code` 和 `refresh-token`。两条路径共用令牌响应构造、可选项目发现和隐私设置。验收分开核对授权会话单次使用、渠道失败后重试、未轮换刷新令牌时的前端回退、原页面保存账号和后续刷新。

0464 已接入管理员手动设置隐私和 Antigravity 凭据刷新后的隐私设置。刷新结果与隐私结果分别记录。重新授权弹窗的授权码交换与独立刷新令牌入口仍待实施。Docker 验收用模拟渠道确认两种操作的页面回显、账号并发修改和项目缺失警告。

0463 接入已保存 Antigravity OAuth 账号的刷新、项目查询及项目缺失警告。后续仍需接入刷新后的隐私写入与验证、重新授权弹窗的 exchange-code 和 refresh-token。Docker 验收应覆盖两种项目响应、原项目回退、无项目时回执、令牌轮换及并发覆盖保护。

0462 补齐快照与恢复时的临时授权清理。Docker 验收应分别从在线库和含待完成授权的同结构旧快照生成恢复库，核对已登记通行密钥、账号及其他持久配置。0089 成本设置升级演练改为校验 0090 文件摘要，可复用于后续候选镜像。

0461 接入 Antigravity auth-url，会话保留 30 分钟，加密保存 PKCE 校验值与代理快照。下一步接入 exchange-code、refresh-token 和单个/批量刷新，保留项目缺失时的成功警告并核对隐私设置。

0460 接入 Gemini 单个与批量 refresh-tier。Docker 验收须覆盖空选区、混合类型、重复项、Drive 未知层级与限流重试、刷新期间修改账号，以及响应 storage_info 的字段兼容性。其他渠道令牌刷新仍待实施。

0459 接入 Anthropic OAuth 与 setup-token 的单个和批量刷新。继续核对其余渠道的令牌有效期、项目恢复与隐私设置副作用。Docker 演练核对轮换、并发刷新、模型映射保留、代理与中断恢复。

0458 接入 batch-refresh，以 10 为并发上限，复用单账号刷新占用、凭据冲突检测和事务写回。下一步继续接入其余 OAuth 渠道，包括 Antigravity 缺少项目时的成功警告。Docker 验收要覆盖混合成功与失败、重复项、批量与单账号同时刷新和权限撤销。

0457 接入单个 Gemini OAuth 账号刷新，处理旧客户端绑定、Code Assist 缺少项目和 Google One 的 Drive 层级缓存。Docker 演练覆盖并发点击、撤销权限、迁入账号与刷新期间重新授权；后续接入其他渠道及批量刷新。

0456 接入 Gemini 授权码交换，复用创建授权地址时的客户端、回调和代理快照。短事务占用会话，网络调用在事务外执行；交换成功立即消费会话。Docker 需覆盖失效 state、并发兑换、渠道成功后进程中断、代理覆盖、项目发现及层级回退。下一步接入已保存账号的令牌刷新。

0455 实现 Gemini 管理端 capabilities 和 auth-url。SQLite 0190 保存加密的 PKCE 会话及代理快照，窗口为 30 分钟。下一步接入 exchange-code，核对 state、会话有效期、重复提交、代理选择及令牌有效期；随后接入各模式的项目和订阅层级识别。

0454 接入原重新授权弹窗的 apply-oauth-credentials 接口。持久化复用现有加密、额度观测、调度通知及清错流程。Docker 验收覆盖凭据合并、类型切换、配置保留、影子与母账号类型限制、事务回滚。下一步接入渠道令牌交换与刷新并检查代理、并发轮换及失败返回。

0453 接入原管理页复制账号操作。SQLite 事务包含副本、分组、调度事件和带键请求的回执。后续 Docker 验收覆盖并发点击、回执过期重试、无分组源账号、代理回退中的源账号、影子账号与轮换凭据拒绝，以及事务中断。继续核对原账号管理页其余操作。

0452 修复带来源清单的账号备份重跑。每份备份先核对原始文件摘要，再按来源、账号、代理和导入选项核对已有绑定。Docker 需验收回执过期、旧绑定升级、并发重试和内容冲突。

0451 接通 Airwallex 原路退款与恢复。使用固定上游的确定性退款请求 ID 和各币种金额精度。Docker 验收需覆盖旧退款恢复、重复查单、终态后本地结算中断及跨币种金额核对。

0450 接入 Airwallex webhook。验证时间戳与原始正文 HMAC，取消及无关事件不产生充值流水，支付成功后按原实例与快照恢复。下一步接入退款提交、查询及迁入未结退款对账。

0449 接入 Airwallex 主动查单、到账确认与渠道取消。订单号及意图 ID 必须相符，CNY 金额复用原一分钱容差。付款确认和钱包入账分别提交，支持后续幂等恢复。后续接入异步通知与退款。

0448 接入 Airwallex 鉴权与支付意图创建。按凭据、环境和账号复用未过期令牌；下单使用原确定性请求号、定点金额和回跳地址。下一步接入支付意图查询、通知、取消及退款。

0447 接入 Airwallex 实例启停与会员结账方式。下一步按固定上游接入渠道鉴权、支付意图创建、主动查单、异步通知与退款。

0446 将数据库中的微信连接设置接入用户迁移预检采集与候选库安装。Docker 演练需要从固定上游 PostgreSQL 分别迁入旧共用配置、独立模式配置与关闭状态，核对后台及支付入口。

0445 接入微信支付 OAuth start 和 callback，保留原支付路径专用 Cookie 与前端片段格式。后续 Docker 验收应从微信内充值进入，覆盖授权、回调、续接、预支付和异步到账。

0444 接入公众号凭据和微信下单选择。以 mpAppId 优先、基础 appId 回退；预支付回执验签后生成微信收银台签名。下一步实现 OAuth start、回调换取 OpenID、续接令牌签发与原页面回跳。

0443 接入原管理页微信连接配置读写及公共能力字段。SQLite 0188 增加加密配置表。下一步将公众号配置接入支付实例选择及 OAuth 授权，再完成 JSAPI 下单。

0442 修复已使用独立 mpAppId 的微信订单在通知和退款中的应用匹配。下单前的公众号凭据配置、OAuth 回调签发与 JSAPI 预支付仍待接入。

0441 实现微信下单续接令牌的消费端。复用支付密钥及历史验证密钥，分别校验令牌类型、签名、有效期与支付方式。后续接入公众号配置、授权回调签发及 JSAPI 收银台。

0440 接通微信退款工单派发与迁入未结退款查询。提交前按站内订单号查询原微信交易总额；恢复时先查原退款单号，渠道查询失败后按同号重送。回执身份、金额或币种不符时保留待核对状态。后续继续微信内 OAuth、JSAPI 预支付和授权恢复。

0439 接通微信官方支付回调。按启用实例验证原文签名、时间、公钥标识和密文，匹配订单后复用查单金额核对与幂等充值。公众号 OAuth、JSAPI 续接与微信退款仍待实施。

0438 将微信官方充值接入会员和管理员取消、到期扫描及归档。关单按原商户号向站内订单号对应的 close 端点发送签名 POST，验证 204 空正文回执。普通结果页查单保持只读渠道行为。下一步接入微信加密通知与归档订单付款恢复。

0437 接通微信支付会员主动查单，GET 请求按实际查询路径与空正文签名，复用 API v3 回执验签。付款金额按整数分核对；已付但金额无效时重查一次。后续接入微信异步通知、关闭交易以及公众号授权与 JSAPI 续接。

0436 接入微信官方余额充值 Native 与 H5 下单，使用 API v3 请求签名并核对回执时间、公钥标识和原文签名。H5 发送付款客户端 IP，回跳保留恢复令牌和支付方式。微信内 OAuth、JSAPI 预支付和恢复授权仍待接入。

0435 接入微信支付官方实例配置。启用时按固定上游检查七项必填字段、32 字节 API v3 密钥、PKCS#8 RSA 私钥和 PKIX RSA 公钥；缺项及格式错误返回原错误码和字段元数据。下一步接入微信 Native、H5 和 JSAPI 下单。

0434 将带明确支付宝渠道和原实例绑定的迁入退款接入工单、管理查询和后台恢复。首次提交前在旧记录上持久化提交时间和原应用 ID；已提交的退款按原请求身份查询。仍需核对更早迁入、缺少来源快照的记录以及其他支付渠道。

0433 接入本机新建的支付宝工单退款。申请时固定实例、应用 ID、站内外部订单号和退款请求号，首次提交后通过相同请求号查询，渠道未确认到账且符合上游重试条件时沿用原号提交。复用既有资金冻结、终态回执和本地结算重试。后续接入旧库迁入的支付宝退款恢复。

0432 将本机支付宝余额订单接入会员与管理员取消、到期扫描及可恢复归档。取消查单对未付款响应或渠道明确报告交易不存在的响应尝试 trade.close，单独验证关单回执签名；普通结果页查单只读取渠道状态。已付或已付但金额不匹配时保留原有付款保护。迁入订单的库存、冻结资金及历史商户绑定仍需按来源核验。

0431 接入支付宝 POST 异步通知。RSA2 验签后重新读单，核对原实例、应用 ID、外部订单号和金额，再沿用付款审计及充值幂等记录。下一步处理支付宝取消、到期、归档恢复及缺少绑定的历史订单。

0430 接入支付宝会员主动查单。查单与预下单共用原始 JSON 验签，按操作名取对应回执；查询期间不占用 SQLite 事务。已付但金额无效时重查一次，确认时保存渠道交易号和付款审计。下一步接入异步通知、订单取消和到期处理。

0429 接入支付宝 RSA2 签名的手机网站支付、桌面网站支付和扫码预下单。网关请求在保存订单后执行，预下单成功回执以原始 JSON 验签。支付宝与 EasyPay 共用回跳地址、支付详情和订单创建审计逻辑。下一步对照交易查询及异步通知补齐支付确认、交易号更新和充值入账。

0428 接入支付宝官方实例创建、启停、迁入补录和收银台渠道展示。上游在创建启用实例时检查 appId 和 privateKey，初始化交易客户端时加载支付宝公钥。下一步接入手机网站支付、桌面预下单和电脑网站支付。另已核对固定上游工单退款要求 RefundQueryProvider，EasyPay 按原契约返回 REFUND_RECOVERY_UNSUPPORTED。

0427 接入缺少实例 ID 的迁入 EasyPay 余额订单。原库明确没有快照时，根据渠道列、支付方式和包含停用实例的完整目录查找唯一实例。无渠道列时跨渠道判断是否唯一。写入付款前再次解析实例，保留原订单的空渠道列。早期导入时遗漏的身份字段、退款兼容和其他支付渠道仍待处理。

0426 在离线订单迁入时提取原快照的实例、渠道、商户、支付模式和币种字段，供查单和回调共用。原快照未记商户号时，使用明确绑定的 EasyPay 实例确认。后续补齐缺少实例绑定或渠道列的旧订单解析、早期迁入记录的身份补录和退款能力。

0425 接入 EasyPay 异步通知，按订单原实例验签并在事务外确认渠道付款，随后重新读取订单、检查原商户与金额并进入已有充值流程。需继续核对缺少快照的旧订单、新旧退款流程和其他渠道；Docker 阶段验收恢复后的页面状态、资金与审计。

0424 将本机 EasyPay 充值接入取消、过期扫描与归档。事务外查单，写入前重新核对订单快照；迁入订单继续按原来源核对库存与冻结。沿用上游语义，网关请求失败或明确未付时可继续取消或过期。下一步补齐 EasyPay 异步通知验签、主动确认和归档订单恢复。

0423 接入 EasyPay 结果页主动查单，兼容顶层及 data 内的响应字段。查询访问原实例，已支付但金额无效时再查一次。付款状态和审计先提交，钱包入账沿用原订单的幂等记录。下一步补齐通知验签、回调后的主动确认，以及取消和过期前核对渠道状态。

0422 接通会员余额充值的 EasyPay 下单入口，按实例模式、自定义方式、移动端标志和子渠道号构造签名参数。订单在网关调用前提交，返回后重新读取订单并更新支付详情。下一步接入通知验签、按外部订单号查单和幂等充值入账。

0421 接入 EasyPay 创建、启停及迁入实例的凭据补录。公开渠道记录支持自定义支付方式，同时限制 Stripe 密钥和 Webhook 查询只读取 Stripe 实例。下一步接入 EasyPay 下单、通知验签、查单和充值入账。

0420 接入管理端结单时的退款恢复，释放 SQLite 写事务后执行渠道操作，重新加载工单再提交状态和留言。修复累计金额时在两类退款中查找最近一次成功记录，存在处理中的退款则保留当前累计值。后续继续完善其他支付渠道。

0419 将本机 Stripe 的终态回执独立提交到现有加密退款记录，再用一个事务更新资金、订单、退款及工单事件。结算失败会回滚资金变动并保留待重试状态。后续继续对齐工单解决或关闭时主动查询待定退款的行为，以及其他支持查询的支付渠道。

0418 将迁入退款首次提交前的确定失败接入账务事务，包括缺少交易号、原实例缺失、快照实例或渠道类型不匹配，以及能读取实际配置时的 Stripe 币种与 EasyPay 检查。仅有脱敏目录且无法确认凭据的实例继续等待补录。后续补齐本机退款的回执留存和其他渠道。

0417 将迁入 Stripe 的终态回执先独立提交，再在事务内结算积分、返利、订单和工单。重复查询和重启恢复共用回执，导入器拒绝本机确认标记。下一步处理迁入退款首次提交前可确定的失败，继续对齐本机退款的回执恢复及其他渠道。

0416 接入迁入 Stripe 退款后台扫描，按创建时间与 ID 每批读取最多 25 笔。已预占记录在渠道调用前写入首次提交时间和 SUBMITTING 状态。来自旧服务的重试可能刷新 submitted_at，因此无渠道回执号时以可证明的最早时间限制幂等重放。后续补齐渠道已确认但本地结算中断后的回执留存、提交前确定失败分支及其他支付渠道。

0415 接入原支付实例编辑入口。管理员可按原 ID 补录迁入 Stripe 的 secretKey 与可选 webhookSecret。凭据变更沿用待支付订单保护，事务同时写入加密配置、生效渠道及旧目录过滤标记。下一步接入旧退款后台扫描与其他支付渠道。

0414 接入旧 Stripe 退款的管理端手动查询。渠道调用在事务外，扣取或释放会员资金及邀请返利、退款记录、订单和关联工单在同一写事务提交。后续需接入旧渠道配置恢复、旧记录后台扫描及其他支付渠道。

0413 关联迁入返利预占与原退款，排除已明确分给其他未结算退款的份额。邀请人冻结、返利池、补扣流水及入账冲回在同一保存点更新。下一步接通旧退款渠道查询，以及会员资金、订单与工单的外层结算事务。

0412 实现迁入邀请人钱包冻结的扣取与释放，使用实际冻结金额及原批次，重复回执核对终态。下一步在同一事务内处理旧返利入账的预占、返利池与剩余差额，接通旧退款渠道结果。

0411 实现迁入会员退款冻结的结算事务，核对订单与退款归属、期初冻结对账、退款金额与奖励批次差异。后续将该事务与旧返利预占、渠道结果及工单状态关联，再接受旧退款的恢复请求。

0410 核对迁入工单的退款、用户和订单归属；详情查询优先使用账务状态与恢复记录，避免快照遮蔽已结算金额或状态。仍需实现旧冻结和渠道回执的恢复结算。

0409 接入管理订单的退款查询路由与管理员权限。手动查询可跳过后台轮询间隔，执行中的认领仍受保护。没有待查记录返回原 404 原因码，旧库待确认记录保留独立的恢复缺口。

0408 接通会员工单自助退款，复用退款准备、资金预占和 Stripe 渠道提交。自助申请使用 SELF_SERVICE 来源、工单级幂等键和全额申请指纹。独立渠道适配、历史退款恢复与全量功能验收继续跟踪。

0407 接入本机 Stripe 管理工单退款的持久化认领、事务外提交、成功扣取、失败释放、待定及后台恢复。超出 Stripe 幂等键保留窗口且没有渠道退款 ID 时维持待定，需人工对账。待接入会员自动退款、旧记录及其他支持查询的渠道。

0406 将会员积分和邀请返利结算集中到退款资金预占记录，第二项失败时回滚第一项并保留原冻结。工单提交前失败分支已调用。后续在同一外层事务更新渠道退款、订单和工单，并在事务外提交 Stripe 请求。

0405 实现 Stripe 退款 HTTP 客户端，按币种精度转换最小单位，校验返回的支付意图、退款金额和币种。下一步持久化待提交退款，在事务内认领、提交事务后调用客户端，按渠道结果结算、释放或保留预占，并接入后台恢复。

0404 接通本机 EasyPay 实例的退款提交前失败处理。固定上游 EasyPay 未实现按请求号查询退款，不应向其提交退款。其他具备查询能力的渠道仍需实现事务外提交、查询和恢复；只有脱敏目录的迁入实例仍待接入实际配置。

0403 接通管理员审批与代建工单中缺少渠道交易号的确定失败分支。在一个数据库事务内完成预占、释放、保存失败退款、更新订单及工单。下一步扩展至有效交易号的 RESERVED 记录、提交认领、事务外渠道调用、结果查询及中断恢复，并接入会员自动退款。

0402 实现会员积分与邀请返利的共同资金预占事务，保存各自实际生成的关联 ID，按请求参数识别重放。下一步由工单退款写入器在同一外层事务内保存退款金额、累计目标、渠道请求身份及订单状态，再提交给渠道。

0401 对齐管理工单在退款准备失败后的审核状态，覆盖渠道开关变更和报价失败。正额退款仍须接入退款记录、资金预占、渠道提交和恢复；当前正额路径返回 503。

0400 实现本机退款预占的成功结算。按本次实际冻结额扣取钱包积分，再冲回冻结和可用返利，余额不足时从邀请人钱包补扣。原入账只冲回本次分配额。下一步将退款记录、订单、工单、会员积分和返利预占放进同一事务，再接入事务外渠道提交、回调与重启恢复。

0399 将邀请人钱包冻结和释放接入返利预占事务，按实际可用积分和奖励批次记录分配。下一步对照上游处理成功退款时的冻结扣取、返利冲回和不足额的补扣，再与工单及渠道结果衔接。

0398 实现按原订单入账顺序预占返利，计入邀请人的跨订单既有预占，计算需从邀请人钱包冻结的金额。尚需冻结已转入钱包的返利、处理成功冲回，并同退款单、会员钱包和渠道执行连通。

0397 实现本机退款冻结的扣取和释放事务。重复同向结算复用原结果，反向结算返回冲突错误。下一步接入资金预占、返利、退款请求与渠道返回，验证订单、工单与钱包状态一起恢复。

0396 实现退款积分预占的 SQLite 事务，记录冻结前后余额、原奖励批次实际分配及重复请求的身份。下一步在同一事务内创建退款记录、预占返利并关联订单与工单，再接入渠道提交和结果恢复。

0395 统一退款报价和部分批准的金额输入，保留原始十进制值并按分校验，再应用订单剩余额和可退上限。后续正额资金预占应使用同一报价结果。

0394 接入退款关联变更后的详情回读。沿用匹配的展示快照；需要回读时核对用户、订单和加密记录身份，只返回固定上游的展示字段。正额退款预占、渠道执行与对账继续实施。

0393 将迁入的成功退款接入结单事务。按订单最近一笔成功退款的累计目标修复本金、手续费、渠道金额、积分与返利字段。仍需接入正额预占、渠道提交与查询、成功扣取及失败释放，以及关联退款更新后的详情回读验收。

0392 接入管理员代建退款工单与共享批准流程，同时迁入旧退款请求号、幂等键、指纹和渠道退款号。下一步在运行时读取这些记录以对账，并实现正额退款冻结、提交、结算和释放。

0391 接入零可退额度的自动退款失败事件和人工批准、重试处理。按当前报价决定能否预占。有正额可退本金时仍需实现钱包冻结、推荐返利冲回、渠道提交与重放、结算和失败释放。

0390 接入退款审核接口的驳回操作，记录审核人、审核时间、解决时间与系统事件。批准金额及重试条件已接入校验，通过校验的批准和重试目前返回 503。后续接入预占、渠道执行与退款状态同步。

0389 将会员订单报价逻辑复用于创建退款工单。在写入事务里检查订单归属、可退款状态、渠道与活动工单。人工申请进入待管理员处理；自动退款分支当前返回 503，仍需接入钱包预占、渠道请求、失败事件及对账。

0388 接入管理员工单状态接口和时间线。退款结单按工单优先、订单次之查找退款。已失败、无退款且订单未处于退款中可继续；订单仍在退款但缺记录返回冲突。曾成功的退款需要修复订单投影，已预占和渠道处理中的退款需要执行或查询，均留待结算模块接入。

0387 接入会员创建账号工单。创建与摘要复用上游开关逻辑，工单、首条消息和初始已读记录在同一事务提交。退款工单仍待接入订单报价、自动退款、管理员审核与渠道结算。

0386 接入会员工单取消、关闭及重开，三个原入口与详情按钮共用状态判定。继续接入工单创建、管理员状态处理与退款审核、结算。

0385 接入双方工单详情和回复。归属、角色、终态检查及消息和活动时间更新在同一事务中完成。账号工单创建、取消、关闭、重开、管理员状态流转和退款结算仍待接入。

0384 接入工单列表、摘要及标记已读。迁入库从原工单及读取表生成带来源的核对记录；UI 列表与摘要分别沿用上游对管理员自有工单的未读判定。消息、详情、创建、回复、状态流转及退款审核仍待接入。

0383 接入原管理设置和公开设置的工单字段及旧库策略迁移。固定上游工单服务创建账号工单时读取模块可用性，创建退款工单时还读取支付用户可用性。两个分类设置独立保存。后续按原工单 API 接入摘要、历史记录、提交、处理及退款结算。

0382 接入会员退款报价。订单、渠道、策略、钱包及返利从同一读事务读取，金额按分、积分按八位小数计算。历史单缺本金时核对渠道本金快照，并以累计目标减去已退值。后续需将工单退款预占、渠道执行、待退款核对与结算接到相同订单规则。

0381 接入本地 Stripe 余额充值的会员及管理员取消、归档与迟到付款恢复。按角色及订单归属查单后，写事务内重新核对操作人、订单状态及快照。其他渠道及迁入订单的渠道查单、取消和归档后收款仍需按各自的凭据与账务记录接入。

0380 接入本地 Stripe 余额充值过期任务。服务启动即扫描，此后每 60 秒扫描，单轮限时 30 秒，按创建时间和订单 ID 分页。库存与钱包预占释放、迁入订单过期、微信及支付宝未到期主动对账、待退款对账仍需补齐。Docker 待核对原列表、并发回调和大批量积压。

0379 接入充值及钱包订阅购买成功后的邮件。履约事务提交后按固定上游启动 30 秒异步任务，检查原投递记录、解析收件人语言和模板，通过 SMTP 发送。进程中断可能造成漏发，SMTP 接收与本地回执写入之间也存在间隔。支付后台任务、迁入订单履约和其余渠道继续跟踪。

0378 接入原管理订单重试 API，复用本地 Stripe 充值事务。已付款、本次履约失败及处理超过五分钟的本地充值单进入同一入账流程，已完成订单拒绝再次人工重试。历史迁入订单和订阅重试还需按其原始兑换、钱包及权益记录逐笔核对。后台任务和到账通知继续单独跟踪。

0377 接入本地 Stripe 充值的原始请求体验签、实例匹配及异步入账。无关事件和已验证的未知订单返回空 200；处理失败允许渠道重试。支付后续仍需补齐后台重试、到账通知、其他支付渠道及迁入实例的凭据配置。

0376 将迁入库的返利结算接到同源迁移核对记录。既有设置逐字段回读、推广资料及流水逐行回读与计数均通过后，新候选库记录迁入来源及期初条数。运行期用已认证支付快照匹配来源。后续继续接 Stripe 签名回调、后台入账重试和到账通知；迁移、重跑、并发及恢复演练留到本地 Docker 功能验收。

0375 接入全局返利比例、期限和单人封顶的管理读写及原生库充值应用。固定提交的设置 handler、运行时收款人 accessor 都固定为 inviter，冻结为 168 小时，覆盖此前阶段关于切换收款人的计划。迁移工具同步采集和写入期限、封顶。旧候选库是否完整采集、历史返利和冲回是否对账，仍需建立可核验的依据，才能启用迁入库的新返利结算。

0374 接入原生库邀请人收款的默认充值返利。以含赠送的到账积分为基数，优先采用邀请人专属比例，其次使用已保存的全局比例，默认 20%，返利冻结 168 小时。修正跳过返利审计的基数。后续需接入管理员策略写入、被邀请人收款、期限与封顶、迁入策略核对，再继续签名回调和后台履约重试。

0373 接入已确认本地 Stripe 充值的幂等钱包入账，会员查单和签名恢复均可重试 PAID 订单。已覆盖返利关闭的订单以及原生库中启用推广但无邀请人的订单。仍需补齐邀请返利、到账通知、主动清理已到期赠送余额、后台履约重试和签名回调。迁入的历史收款需单独核对已有流水及发放凭据。

0372 接入会员 verify 和签名恢复对本地 Stripe 订单的主动确认。外部查询在数据库事务外执行，确认时重新核对订单快照，付款时间和 ORDER_PAID 审计同事务提交。后续需接入 PAID 订单的幂等钱包入账与失败重试、签名回调、付费回执丢失时的关联恢复，以及过期恢复和异常金额的完整审计。

0371 接入旧版支付结果页按商户单号查单，复用现有客户端 IP 解析与单进程计数窗口。后续需接入已登录会员的 verify、Stripe 主动查单与回调，并验证同一付款通过多个入口确认时只入账一次。

0370 接入 Stripe 建单的令牌签发和公开结果页 resolve 查询。待补齐待支付及已过期订单主动查单、签名回调、幂等入账和旧结果页按商户单号的限速查询。后续 Docker 按用户操作对账，包括关闭浏览器后重开、订单已取消和渠道成功但本地回执丢失。

0369 接入本地 Stripe 建单的 return_url 校验，按固定上游运行代码清除查询参数与片段。同一提交的旧单测仍预期保留查询参数，验收采用实际服务行为。接下来需接入签名恢复令牌与结果页查单，并继续完成回调验签、幂等入账和中断恢复。

0368 已接入本地 Stripe PaymentIntent 建单。SQLite 先提交含原始表单的加密订单，随后按商户订单号调用渠道。成功时复核金额、币种和订单关联，并在同一事务保存渠道交易号和创建审计。明确的客户端拒绝写入失败状态，结果未知保持待支付。下一步补齐 return_url 校验与恢复令牌、回调验签、主动查单、幂等入账和中断恢复。迁入渠道的脱敏快照仍需补录凭据。

0367 接入原「功能管理」页的支付开关写入，解决原生安装即使配置启用渠道也始终在下单入口返回支付关闭的问题。适用于原生库与已核对来源的迁入库。待继续接入 Stripe PaymentIntent 建单、收款结果持久化、回调与恢复，并补齐订单设置页其他字段的写入。

0366 已接入本地 Stripe 启停与结账读取。保存启用实例时检查 secretKey 和币种，并沿用结账输出的可发布键格式检查；后者比上游构造器严格。下一步接入外部支付建单、支付结果持久化、回调和中断恢复。其他渠道启用与迁入实例凭据补录继续保留在计划中。

阶段 0365 接入本地停用渠道的部分字段更新，复用加密配置读写。密钥留空、在途订单保护和退款开关联动在同一事务完成。后续需实现启用时的配置验证、收款方式冲突检测和迁入实例凭据补录，再与实际支付请求及回执联调。[编辑契约](../tests/auth_http/payment_config.rs)

阶段 0364 接入本地及迁入支付实例的删除保护。在同一写事务内核对当前订单状态并删除本地配置或登记迁入实例删除记录。待验并发下单与删除、退款目录、最后一个 Stripe 实例的可发布键及历史详情。后续仍需补齐渠道启用、编辑和实际支付请求。[HTTP 契约](../tests/auth_http/payment_config.rs)

阶段 0363 接入停用渠道的创建、脱敏回显和会员退款资格读取。本地运行配置使用独立派生密钥加密，迁移目录继续保留上游脱敏投影。创建响应沿用配置字符串格式，主动移除敏感字段。下一步补齐启用时各提供商配置校验、收款方式冲突、编辑与删除保护，再接实际渠道请求。[创建契约](../tests/auth_http/payment_config.rs)

阶段 0362 接入完整管理员的支付渠道列表和旧实例脱敏目录导入，沿用固定上游的敏感字段清单和空值语义。下一步是渠道编辑、运行凭据的独立加密存储和实例调度后的实际支付请求。完整重构后核验管理员及普通用户读回、禁用实例、脱敏字段和恢复副本。[管理列表](../src/user_directory/provider_directory.rs)

阶段 0361 提取钱包与充值共用的订单编号、交易号、用户快照、有效期和来源字段，接入未知提供商的失败订单写入。此类错误无需网络调用，可在同一事务内持久化最终 FAILED 状态。下一步接入可用支付实例的运行配置、待支付订单提交、事务外渠道调用和回执更新。[订单写入](../src/user_directory/payment_orders/opening.rs)

阶段 0360 将请求来源接入实际钱包购买流程，按连接地址和部署的可信代理设置解析客户端 IP，并将来源主机及页面随订单加密保存。外部充值仍需将同类来源与实例、定价、支付请求及回执一起落库。Docker 验收需分别核对代理部署和直接连接、管理员与会员读回。[HTTP 契约](../tests/auth_http/payment_config.rs)

阶段 0359 将渠道当日用量与实例选择接入下单。按站点时区和支付方式（含旧别名）读取充值订单，当日创建且仍待支付、或当日已支付的订单各计一次实付金额。渠道限额按分比较，按原排序选择，同排序以 UUID 稳定排序。待接入实例配置与选定实例的支付请求、订单及回执，另验微信 JSAPI 的 AppID 筛选。当前实现逐笔读取匹配支付方式的历史充值记录，高数据量时的写事务占用待测。[实例选择](../src/user_directory/payment_orders/dispatch.rs)

阶段 0358 补齐了渠道调度需要的实例身份、排序和支付模式。迁移演练将在首次构建和重复构建的候选库中逐实例对账。下阶段按真实实例核对已支付和待支付的当日渠道金额，再接入限额筛选、轮询与最少金额策略。[迁移演练](../scripts/legacy_payment_config_fixture.py)

阶段 0357 已将充值定价接入下单入口，计算本金、手续费、应付金额、基础与赠送积分、到账积分及档位快照。下阶段需要将应付金额用于实例调度，将该份定价和所选实例写入订单，并通过渠道回执、履约与钱包流水核对成交结果。[定价与边界用例](../src/user_directory/payment_orders/pricing.rs)

阶段 0356 将可见支付方式归一化、实例币种一致性、人民币限制和候选实例存在性接入充值提交。这些检查先于用户待支付数量与日限额。后续需接入精确定价、按实际渠道实例和使用额调度、订单与上游回执持久化。[HTTP 契约](../tests/auth_http/payment_config.rs)

阶段 0355 接入充值待支付笔数与每日本金限额。当前按用户流式读取可见的加密充值订单，覆盖创建于往日且在 UTC 当日支付的历史订单。待验证个人历史订单量较大时的下单延迟及对其他写入的影响。下一步接入外部充值定价、渠道选择与实际订单写入，继续跟踪成功通知、来源字段和微信恢复。[充值契约](../tests/auth_http/payment_config.rs)

阶段 0354 已将钱包订阅下单、库存与余额复核、权益分配、成功审计及加密订单读回接入同一 SQLite 写事务。取消频率限制读取历史审计与切换后的用户取消记录。接下来补齐完成通知、请求来源字段、外部充值的待支付及每日额度、支付渠道调用和微信恢复。完整重构后在 Docker 验收实际购买、并发及故障恢复。[HTTP 契约](../tests/auth_http/payment_config.rs)

阶段 0353 在同一保存点核对已加密的 PAID 订单与本地冻结回执，按订单来源登记订阅或排队记录、核销冻结积分与预留库存，并写入分配审计。重放沿用已记录的激活或排队结果，已激活订阅按原激活时间补齐缺失卡片。下一步将支付订单创建、完成状态、失败恢复和成功响应接入 HTTP 流程。[履约实现](../src/subscriptions/payment.rs)

阶段 0352 将冻结核销或释放、库存变更、批次分配与流水写入同一保存点。同一订单与冻结 ID 的同类重放沿用已有结果，相反操作返回冲突。后续将核销与订阅激活或排队、重置卡登记和订单状态更新接入同一外层履约事务，并接入失败释放。[事务契约](../tests/wallet_debit.rs)

阶段 0351 为订阅订单写入器提供冻结操作。外层订单写事务须先建立本人 PAID 钱包订单，再调用保存点内的预留。按套餐现价检查净余额，按创建时间与 ID 冻结赠送批次，其余从充值余额冻结；同订单同交易号重放返回已有冻结 ID。后续需接入实际订单写入、激活或排队、冻结核销、库存消耗和失败恢复。[事务契约](../tests/wallet_debit.rs)

阶段 0350 实现订单入口的第一段校验，复用会员支付权限、已核验的支付配置和当前商品目录。充值解析 amount 与 principal_amount 后按十进制位数和上下限检查；订阅按商品现价检查本人可用积分与当前冻结库存。下一阶段需在写事务内复核并落库，补齐取消频率、同平台待激活订阅和订单数量限制。微信恢复令牌及外部渠道调用仍待接入。[请求校验](../src/user_directory/payment_orders/create.rs)

阶段 0349 接入结账聚合读取，在同一 SQLite 读事务内复核会员支付权限并读取渠道、商品、配置及本人钱包。结账套餐响应省略销售状态与排序字段，功能说明返回字符串数组。独立套餐列表保留原字段。下一步实施创建订单的支付方式、金额、库存预留与钱包冻结规则。[结账契约](../tests/auth_http/payment_config.rs)

阶段 0348 从已核验的支付配置快照提供渠道限额，按启用实例及来源设置计算展示范围。取值逻辑用于会员读取；创建订单时的额度及扣费校验仍待实现。下一阶段接入结账聚合读取，包括本人钱包、套餐功能说明数组和官方支付宝跳转设置。[会员读取](../src/user_directory/payment_plans/member.rs)

阶段 0347 接入 `GET /api/v1/payment/config` 和 `GET /api/v1/payment/plans`。两个入口在读事务内复核用户与支付访问权限，复用已核验的支付配置。会员套餐按在售状态筛选，沿用原功能说明字符串及金额别名。结账页另需渠道限额、钱包摘要和按行拆分的功能说明；下一阶段接入渠道限额来源。[接口实现](../src/user_directory/payment_plans/member.rs)

阶段 0346 接入套餐管理 POST、PUT 和 DELETE。新增独立的可编辑商品表，列表与写回执使用相同的当前库存视图。创建时按两位小数存价，PUT 保留未提交的商品字段。删除前在同一写事务检查可见订单的当前状态，覆盖 PENDING、PAID 和 RECHARGING。下一步核对会员可购套餐入口、销售开关、分组资料与结账依赖。[套餐维护](../src/user_directory/payment_plans/write.rs)

阶段 0345 接入管理员支付套餐列表。读取时在同一事务内复核权限、数据源和商品资料完整性。按上游排序字段升序返回，同序套餐使用 ID 稳定排序。只读旧库快照现同时采集套餐详情和库存。下一阶段接入商品创建、修改和删除，包括冻结库存校验与管理密钥写权限。[列表实现](../src/user_directory/payment_plans.rs) · [库存迁移](../src/bin/easyapi-users/stock_inventory.rs)

阶段 0344 接入 `subscriptions.assign` 的两个 POST 入口。单项分配和批次中的每次写入均在事务内复核当前权限，按密钥所属管理员记录分配人。立即生效的管理密钥回执使用小写字段名，管理员会话沿用原有服务对象格式。排队记录按读取权限限制回执字段。[分配实现](../src/subscriptions/assign.rs)

阶段 0343 补齐阶段 0342 的旧管理密钥续期回执迁移路径。只读 PostgreSQL 快照采集全部未过期的密钥幂等摘要，按当前策略识别续期范围，校验成功回执后写入候选库。原策略不可识别或回执不可核验时仅保留摘要。新服务沿用现有本地回执查询，未命中时检查旧范围、指纹及截止时间。[迁移器](../src/bin/easyapi-users/scoped_replays.rs)

阶段 0342 将单订阅有效期调整接入管理密钥授权。写事务复核当前策略、创建者、合规确认及数据源，沿用原到期日计算和待激活队列更新。新服务的管理密钥幂等记录按密钥 ID 和策略摘要隔离，管理员会话继续使用原有摘要。切换前的管理密钥幂等记录导入仍待补齐。[有效期调整](../src/subscriptions/extend.rs)

阶段 0341 接入订阅撤销、恢复及单项额度重置的四个管理接口。在写事务中复核密钥、策略、所属管理员及合规确认。恢复和重置按当前读取权限选择回执字段；撤销保留原确认消息。撤销及恢复的操作人随订阅状态变更一并记录。[回执与授权](../src/subscriptions/admin.rs)

阶段 0340 在五个订阅 GET 入口的读事务中复核 `subscriptions.read`。受限订阅记录按固定上游的 18 个允许字段输出，跳过嵌套用户、分配人、分组及重置卡查询。复用列表与详情各自的状态计算，进度沿用原查询和数据源检查。[订阅读取](../src/subscriptions/admin.rs)

阶段 0339 将三个用量 GET 入口接入全局报表读取权限。读事务复核密钥和当前策略，受限列表按上游字段清单生成响应，跳过分组详情加载。单用户用量校验 UUID，周期缺失时取 month，显式空值按空字符串返回。此端点的固定响应由上游 `admin_user.go` 中的 `GetUserUsageStats` 决定。[读取实现](../src/usage_history/admin/mod.rs)

阶段 0338 接入 `users.read` 的四个 GET 入口。列表和详情在事务内复核当前策略，并按固定上游的字段白名单返回结果。叠加余额权限时，普通详情补充冻结充值额，列表和包含删除记录的详情返回零。叠加分组权限时，普通详情在无覆盖时返回空倍率对象。[字段投影](../src/user_directory/scoped.rs)

阶段 0337 将用户余额流水与余额调整分别接入 `users.balance.read` 和 `users.balance.write`。事务内核对密钥、创建者及当前权限，写入时复核合规确认。密钥写入的幂等回执按密钥 ID 和策略区分，受限密钥在首次写入及重放时均只收到用户 ID。管理员会话继续使用原有回执摘要。[调整实现](../src/user_directory/balance_write.rs)

阶段 0336 将用户平台额度的 GET 接入 `users.quotas.read`，将替换配置和重置窗口接入 `users.quotas.write`。三个入口在各自事务内复核凭证，写入继续核验合规确认并以密钥所属管理员记录操作。保留现有数据源检查、金额别名和响应字段。[写入实现](../src/user_directory/platform_quotas/write.rs)

阶段 0335 将三个代理候选 GET 接口接入全局 `proxies.read` 权限。查询事务内复核密钥策略，受限读取直接投影公开列。分页按 ID 降序，每页最多 100 条。已选 ID 去重并按传入顺序分页。全部候选数组通过响应头返回总数、页码、页大小和总页数。[读取入口](../src/proxies/read.rs)

阶段 0334 按固定上游权限目录接通公告管理的六个接口。查询和修改在各自事务内复核会话或密钥、创建者身份及所需权限。写事务继续校验合规确认。[权限映射](../src/auth/scoped.rs) · [公告存储](../src/announcements/repo.rs)

阶段 0333 将分组专属倍率和复合路由的两个 GET 入口接入全局 `groups.read` 权限。在读取事务内复核密钥、创建者和当前策略，再调用已有的数据源检查、倍率和路由查询。修改倍率、删除和创建路由的操作继续单独授权。[权限映射](../src/auth/scoped.rs)

阶段 0332 接入受限分组模型配置写入。按 64 KiB 限制读取请求，在写事务内复核密钥、创建者、分组及平台。模型数量上限 1024，单个 ID 上限 512 字节，校验后去空白、保持顺序去重。仅修改展示配置和更新时间，调度事件随事务提交。[配置写入](../src/groups/admin.rs)

阶段 0331 接通分组列表的密钥授权。全局分组读取沿用原管理员列表，资源规则列表复用详情的字段选择，在分页前核对每个组的授权并按名称搜索。固定上游在受限列表查询时省略 status，基础行返回空字符串；详情仍返回实际状态。[分组读取](../src/groups/admin.rs)

阶段 0330 接入已有分组的 GET 详情授权。在读取事务中复核密钥和创建者，并按当前分组 ID、平台及规则选择输出字段。受限密钥访问范围外分组和不存在的分组均返回 404。分组列表和模型配置写入继续单独实施。[分组详情](../src/groups/admin.rs)

阶段 0329 将已有分组的候选模型接口接入管理密钥授权。先检查路由权限，再在读取分组和账号模型的事务内复核密钥和创建者。资源规则须同时匹配分组和平台；分组不可见返回 404，受限读取请求的平台与分组不一致返回 400。普通管理员和全权限密钥沿用平台覆盖行为。[分组读取实现](../src/groups/admin.rs)

阶段 0328 接入固定上游的 Antigravity 默认映射 GET 接口，并为两个静态模型目录接通全局读取权限。受限密钥复用现有验证、撤销及审计流程。创建分组时只取平台目录，已有分组继续查询已绑定账号的模型。账号自定义映射和网关实际选模另行验收。[默认映射](../src/accounts/antigravity-default-mapping.json)

阶段 0327 接入单账号历史统计。支持 1 至 90 天，非法范围沿用默认 30 天。复用今日统计的来源绑定和定点金额，在一次读取中累计每日、模型和端点指标。保留旧接口的 days 算法（两个零点之间的完整 24 小时数加一）、用户实付别名、峰值并列时的最早日期及无用量时的 null 字段。[历史统计](../src/usage_history/admin/account_history.rs)

阶段 0326 接入账号单项和批量今日统计，复用现有原生结算与旧用量归档的数据源判定和定点金额计算。归档通过账号导入来源关联旧 ID。批量接口先校验管理员会话，去重并排序 ID，支持 30 秒缓存、ETag 和 304 条件响应。平台配额和主动探测仍独立实施。[统计接口](../src/usage_history/admin/today.rs)

阶段 0325 补齐 Grok 编辑弹窗保存资料时必带的客户端工具缓存开关。通用账号更新支持显式 true 和 false，读取账号时提供套餐徽标所用的账单计划、模型、时间和配额窗口。服务端接收表单时忽略回传的观测摘要，保留事务内最新的完整快照。实际请求对开关的应用、主动配额探测与媒体转发继续单独实施。[表单字段](../src/accounts/grok_editor.rs)

阶段 0324 接入账号编辑页的 Grok OAuth 媒体资格读取和保存接口。自动模式使用账单、配额、凭据等级和访问令牌等级判定；手动模式使用账号扩展中的布尔值。专用接口在事务内检查管理员权限、更新加密记录并登记调度事件。账号创建、通用编辑和 JSON 导入也校验该字段。实际媒体请求的候选筛选、探测和转发仍须独立接入及验收。[资格接口](../src/accounts/grok_media.rs)

阶段 0323 接入低余额提醒的后台 SMTP 投递。领取和投递回执分开提交，网络请求在事务外执行。发起发送前再次检查全局和个人开关、有效收件人以及迁入的退订与已发记录。使用收件人的语言、余额模板和签名退订链接，模板损坏时使用固定上游的回退正文。[后台任务](../src/wallet/low_notice/delivery.rs)

阶段 0322 将低余额提醒入队接入原生钱包用量扣费事务。沿用上游的扣费后可用余额加实际费用还原比较起点，个人阈值优先于全局设置；累计充值为正时按百分比精确计算，余额比较后才舍入显示值。重复结算复用钱包回执。下一步接入模板、退订与历史已发键复核和 SMTP 投递。[低余额入队](../src/wallet/low_notice.rs)

阶段 0321 接入个人资料的额外通知邮箱发码与验证。发送前为邮箱和用户预留并发名额，SMTP 成功后启动一分钟冷却和十分钟用户频率窗口，失败则释放预留。验证码有效期十五分钟，五次失败后拒绝继续尝试。验证、消费和资料写回在同一事务中完成。低余额通知实际投递仍须单独实现及验收。[实现](../src/auth/notify_code.rs)

阶段 0320 将管理员邮件模板编辑器的五个 API 接入原客户端。官方正文、变量顺序和预览样例取自固定上游，迁移工具从同一目录枚举 26 个旧模板键。保存校验事件允许的占位符、主题字符数与 HTML 字节数。恢复删除所选语言的覆盖记录。具体事件的触发与投递仍逐项验收。[模板管理](../src/settings/mail_templates.rs)

阶段 0319 接入订阅提醒 SMTP 任务。按租期领取候选，渲染前和发起投递前核对当前订阅、用户、分组、配置、退订与投递历史。成功后在事务内保存 v2 已发键与回执。失败任务到期可重试。退订链接依次使用 API 基址、前端基址或相对路径，新实例首次使用时生成并加密保存签名密钥。[投递任务](../src/subscriptions/expiry/reminders/delivery.rs)

阶段 0318 接入旧邮件退订入口、可选事件校验和迁入密钥的验签。原邮箱和事件映射到 v2 偏好键，订阅提醒入队复用该键。新邮件生成签名链接、投递前重新核对偏好和实际 SMTP 发送仍待接入。[退订入口](../src/settings/unsubscribe.rs)

阶段 0317 接入通知退订和历史投递记录的只读迁移、预检计数与候选库逐键对账。订阅提醒扫描按每批 200 条读取，按上游 SHA-256 键识别待跳过的订阅与邮箱，退订偏好优先读 v2，任一版本的已投递记录都抑制重复入队。发送前复核、退订入口、模板与投递任务仍待接入。[提醒扫描](../src/subscriptions/expiry/reminders.rs)

阶段 0316 在订阅状态更新与待激活订阅处理后接入到期提醒扫描。按剩余时长向上取整到 24 小时，使用已有活动订阅到期索引定位三个窗口。按订阅、窗口与邮箱去重，移除已失效的待发记录，保留已投递记录。下一步接入历史投递和退订偏好、退订链接、模板与投递前复核。[扫描实现](../src/subscriptions/expiry/reminders.rs)

阶段 0315 接入订阅到期提醒的管理员设置、变更审计和旧库迁移。只读快照保留原键缺失与显式值，构建候选库时检查目标冲突。后续需接入活动订阅的 7、3、1 天提醒扫描、收件人退订、去重、模板及投递，再从原设置页验证启停。[开关迁移](../src/bin/easyapi-users/expiry_notice.rs)

阶段 0314 将全局账号限额通知开关和收件人列表接入完整历史预检及候选库构建。仅旧值 `true` 开启通知。兼容字符串数组和对象数组，损坏或混合格式在预检时报错。候选库已存在不同的非默认配置时报告冲突。原设置页读回、启用后的告警投递和备份恢复对账待 Docker 验收。[迁移逻辑](../src/bin/easyapi-users/quota_notices.rs)

阶段 0313 接入账号配额告警投递。服务原子领取快照，随后按邮箱语言渲染默认或自定义模板，使用已有 SMTP 设置发送，并按领取次数核对回写。租期 120 秒，单次发送限时 90 秒，失败从 30 秒开始退避，最长一小时。旧库的全局配额通知设置迁入、其他网关协议的计量及完整 Docker 验收仍待完成。[投递任务](../src/settings/smtp/quota.rs)

阶段 0312 将账号配额告警入队接入付费文本结算事务。按固定剩余值或剩余百分比判定首次跨越，首次到达阈值即触发。按账号、维度、规范化邮箱和 UTC 日期去重。账号告警在上游属于管理员通知；按收件人语言选择模板、SMTP 投递与投递结果回写待接入。[触发及收件人筛选](../src/accounts/quota/alerts.rs)

阶段 0311 接入配额通知设置。管理员可保存全局开关及收件人，公共设置仅返回开关。账号编辑按原表单替换每日、每周、总额度的通知开关、阈值与单位，API Key 和 Bedrock 详情保留扩展字段，并投影已开启的开关与正阈值。结算后的跨阈值判断、收件人选择及邮件投递仍待接入。[账号字段](../src/accounts/quota.rs) · [全局设置](../src/settings/repo.rs)

阶段 0310 接入原账号菜单的通用配额重置 POST。重置清零总、日、周用量并删除窗口起点和下次重置时间，保留配额配置。账号写入与调度事件使用同一事务，返回更新后的详情；Spark 影子返回上游专用错误码。OpenAI、Grok 专属额度操作另行验收。[重置实现](../src/accounts/quota.rs)

阶段 0309 接入原生 Anthropic 文本与 OpenAI 文本 WebSocket 的账号配额选择及付费结算。选择时检查总、日、周窗口，付费回执保存账号计量标记及请求时倍率。结算按基础费用乘账号倍率舍入八位小数，与钱包和请求状态在同一事务提交。已派发的并发请求可跨过阈值，后续调度跳过已用尽账号。其余网关协议与通知仍待接入。[账号计量](../src/accounts/quota/meter.rs)

阶段 0308 接入账号创建、编辑时的每日与每周固定配额窗口。按配置时区计算下一次重置和当前窗口起点，过期起点在有正额度限制时归零。编辑沿用服务端用量。API Key 与 Bedrock 账号列表及详情返回有效限额、当前用量和重置时间。实际网关扣减、并发限额和超限拒绝另行接入与验收。[配额窗口](../src/accounts/quota.rs)

阶段 0307 接入管理员账号创建 POST 的通用保存路径及 OpenCode 校验。账号、分组、调度事件与加密回执随事务提交；无显式分组时选取平台的活动默认组。带键重试返回首次响应，复用代理创建的回执实现并区分操作作用域。创建后隐私设置、平台能力探测、配额窗口初始化及平台专属表单语义尚待补齐。[创建实现](../src/accounts/create.rs)

阶段 0306 接入批量 OpenCode 协议配置，先规范化请求规则，再校验每个 OpenCode 账号合并后的凭据。Go 订阅切换为 Zen 时清除旧用量快照及自动刷新状态。提交请求头覆写时清除计费探测快照。原创建弹窗及实际按模型选择原生端点待接入。[批量凭据实现](../src/accounts/bulk_credentials.rs)

阶段 0305 接入 OpenCode 账号包导入、详情及单账号协议编辑。规则保留顺序，校验数量、模式长度、通配符位置及原生协议，错误指出规则下标。导入同时校验 API Key、Go/Zen 模式、协议与分协议基址的字段类型。创建弹窗、批量配置和实际按模型选择原生端点仍待接入。[规则校验](../src/accounts/opencode.rs)

阶段 0304 接入批量模型映射、推理强度和请求头覆写。模型路由字段要求目标同平台，更新时成对替换，非 OpenAI 平台移除推理强度。请求头按字段合并，复用单账号校验。批量凭据更新拒绝包含 Spark 影子的目标。协议配置和各平台实际转发仍需继续接入与验收。[批量凭据保存](../src/accounts/bulk_credentials.rs)

阶段 0303 接入批量账号名称、代理和计费探测字段。省略代理保留原分配，显式 null 或空白字符串清除代理。探测开关校验批次内所有目标，关闭时清除计费快照并关闭倍率同步。批量提交代理时清除计费探测快照，代理发生变化时按平台及原账号身份清理 OpenCode Go 或 Ollama 用量快照。其余模型映射、协议与请求头批量配置仍待接入。[批量编辑](../src/accounts/bulk_metadata.rs)

阶段 0302 接入长上下文计费开关的单账号与批量保存。单独编辑影子时从母账号读取有效值；仅选择影子批量修改开关时返回上游错误码；选择母账号时同步其 Spark 影子并记录调度事件。文本 WebSocket 调度识别布尔开关。模型长上下文阈值、分组策略和实际扣费仍须接入与验收。[批量保存](../src/accounts/bulk_openai.rs) · [单账号保存](../src/accounts/edit.rs)

阶段 0301 接入原批量更新接口的 OpenAI API Key 端点能力和 Responses 路由模式。仅嵌入能力会清除强制模式，同时选择两项能力恢复默认。混合平台、缺失账号或强制模式缺少文本能力时，事务回滚并返回目标账号信息。向量嵌入转发和其他批量配置仍待接入。[批量配置](../src/accounts/bulk_openai.rs)

阶段 0300 接入 OpenAI API Key 的文本生成和向量嵌入能力设置。单账号保存与详情读回兼容字符串数组和旧布尔映射；文本 Responses WebSocket 在选取账号时执行能力限制。批量能力编辑及嵌入请求转发需分别接入与验收。[账号选择](../src/accounts/openai_ws.rs)

阶段 0299 接入普通 API Key 账号的模型映射编辑和详情读回，以及 Gemini、Antigravity、Grok OAuth 的模型映射。OpenAI API Key 额外支持紧凑模型映射和推理强度。保存使用可见字段替换规则，保留省略的身份凭据。平台协议、端点能力与完整表单仍待接入。[编辑实现](../src/accounts/edit.rs)

阶段 0298 接入服务启动时及每分钟的计费探测扫描。SQLite 记录最近扫描分钟，按索引选取至多 20 个已开启、活动且到期的账号，未探测者优先。同账号与手动、批量入口共享探测任务和并发名额；定时任务在发送及写回前检查开关和到期状态。[后台扫描](../src/accounts/billing_probe/scheduler.rs)

阶段 0297 将同一服务实例内针对同一账号的重叠手动及批量探测合并。进行中的任务占一个探测名额，完成后释放并移除；新刷新重新探测。每个请求独立复核管理员权限，首个请求断开不会取消已启动的任务。定时探测仍待接入。[并发处理](../src/accounts/billing_probe/flights.rs)

阶段 0296 接入原批量计费探测 POST。请求先校验 1 至 20 个非空 ID，再按首次出现顺序去重并返回逐账号结果。单账号和批量请求共用四个并发名额。跨请求的同账号探测合并和定时任务仍待接入。[批量探测](../src/accounts/billing_probe.rs)

阶段 0295 接入单账号手动计费探测 POST。探测在数据库事务外执行，优先读取新路径，遇到 404 或 405 再请求旧路径。解析器核对倍率组合、峰时窗口与观测时间；回写仅使用声明的基础倍率，按四位定点舍入。提交前重新核对账号、代理引用、凭据、快照及同步开关。批量、同账号请求合并及定时执行待接入。[手动探测](../src/accounts/billing_probe.rs)

阶段 0294 接入原探测设置的 GET、PUT 及单账号独立开关 PUT。全局默认开启，间隔 30 分钟，可设为 5 至 1440 分钟。单账号开关仅用于支持探测的平台和类型。手动单次、批量和定时探测、快照持久化与倍率回写仍待接入。[设置实现](../src/accounts/probe_settings.rs)

阶段 0293 接入单账号 PUT 的上游计费探测和倍率同步设置。启用同步同时开启探测，关闭探测同时关闭同步；手动倍率根据本次请求生效后的同步状态校验。实际发起探测和后台倍率回写需独立接入与验收。[单账号更新](../src/accounts/edit.rs)

阶段 0292 接入直连 OpenAI API Key 的 Responses WebSocket 握手覆写。网关在默认协议头之后应用有效配置，每轮复核连接使用的配置，付费轮次在握手后再次复核。活动连接配置发生变化时沿用已有的路由失效响应，客户端重连后取得新配置。[握手与复核](../src/personal_keys/gateway/responses_ws/wire.rs)

阶段 0291 接入直连 Anthropic API Key 账号的 Messages 和 CountTokens 请求头覆写。二者从所选账号构造最终出站头；CountTokens 按最终 beta 标志清理请求体，Messages 按最终协议头校验现有计费条件。其他协议、流式与扩大计费范围仍待接入。[账号路由](../src/accounts/dispatch.rs) · [CountTokens](../src/personal_keys/gateway/count.rs)

阶段 0290 接入账号包与单账号编辑的请求头覆写校验。OpenAI、Anthropic 的 API Key 及 Grok API Key、OAuth 账号可读回和更新覆写。模型目录查询复用相同的头部限制。完整表单与其他实际转发路径仍待接入。[覆写规则](../src/accounts/header_overrides.rs)

阶段 0289 将单账号编辑的登录资料校验接入原账号包导入流程。按行校验用户名、密码的类型及字节长度，并规范化 TOTP；错误行返回固定原因及行号。跨批次查重同时考虑提交凭据、OpenAI 资料补全后及 TOTP 规范化后的摘要。下一步接入请求头覆写和平台配置。[导入实现](../src/accounts/import.rs)

阶段 0288 接入普通上游账号登录资料的更新和管理员专用查看接口。支持用户名、密码、Base32 或 otpauth URI，读取接入原操作名的审计。OpenAI OAuth 支持与前一阶段公开配置一起保存，其他平台完整表单仍待接入。下一步核对旧账号包导入的登录资料校验、请求头覆写与平台配置。[登录资料实现](../src/accounts/login_records.rs)

阶段 0287 接入普通 OpenAI OAuth 账号单账号更新中的套餐、公开标量、三项模型映射和 OAuth 令牌。编辑器可见字段按提交替换，省略的令牌及尚未投影的旧字段保留。后续接入登录记录、请求头覆写、平台选项和完整弹窗。[编辑实现](../src/accounts/edit.rs)

阶段 0286 接入 Spark 影子账号 PUT 的模型映射、紧凑模型映射和推理强度。非空映射对象可写入或替换，显式空对象清除映射。影子拒绝身份凭据和类型变化，母账号有活动影子时也拒绝类型变化。普通账号的非空凭据更新及完整表单待接入。[编辑实现](../src/accounts/edit.rs)

阶段 0285 接入单账号 PUT 的代理选择。省略字段保留绑定，显式 null 或空白字符串清除绑定，代理 UUID 会在写事务中解析并核对当前代理。母账号显式提交时同步活动 Spark 影子，影子直接提交的代理值沿用母账号设置。实际切换清除旧计费探测快照。后续继续接入凭据及平台扩展。[编辑实现](../src/accounts/edit.rs) · [影子同步](../src/accounts/proxy_fallback.rs)

阶段 0284 接入单账号 PUT 的并发、优先级、状态、负载因子、到期时间、到期暂停、计费倍率和分组替换。单账号的非正负载因子或到期时间会清除对应配置，Grok OAuth 并发最低为 1。倍率采用现有四位定点表示，分组替换与其他字段共用写事务。后续继续接入代理、凭据与平台扩展。[更新实现](../src/accounts/edit.rs)

阶段 0283 接入单账号 PUT 的名称、备注和上游请求标识响应头更新。服务端复核管理员及合规确认，将私有配置、调度通知与更新结果置于同一事务。当前入口接受已接入的局部字段；原编辑弹窗的完整提交含调度、凭据、分组及平台扩展，仍待适配。[实现](../src/accounts/edit.rs)

阶段 0282 接入直连 Anthropic API Key 账号的 Messages 计量响应头。调度器读取账号配置的有效字段名，计量只记录该头的值，去除首尾空白并在 UTF-8 字符边界截至 128 字节。OpenAI Responses WebSocket 计量按固定上游保留空值。[Messages 计量](../src/personal_keys/gateway/messages.rs) · [WS 计量](../src/personal_keys/gateway/responses_ws/paid.rs)

阶段 0281 接入账号备份中 `extra.upstream_request_id_header` 的逐行校验和管理员读回。合法名称保留大小写，清除首尾空白。类型错误、超出 64 字节或不符合 HTTP 字段名语法时，该账号行返回错误。后续单独接入网关响应头采集和用量记录。[导入校验](../src/accounts/dto.rs) · [管理页数据](../src/accounts/list.rs)

阶段 0280 接入原账号文件的 OpenAI OAuth 资料补全。在保存私有凭据和计算订阅档位前，导入器按固定上游读取 ID Token 中的邮箱、套餐、ChatGPT 账号和用户标识、组织标识。已过期令牌也可提供导入资料。跨批次重复检查同时查询补全前后的摘要。[账号文件导入](../src/accounts/import.rs) · [资料提取](../src/accounts/import/openai.rs)

阶段 0279 补齐退出登录的 OAuth 清理流程。按固定上游清除待注册、绑定、OIDC、微信登录及支付流程的 18 个 Cookie。退出请求显式带齐浏览器和待注册令牌时，核对两个摘要并消费有效记录；普通浏览器的路径匹配由清除 Cookie 的响应处理。仅有访问令牌时原页面也调用退出接口。[退出实现](../src/auth/mod.rs)

阶段 0278 修复 GitHub、Google 待注册页面无法填写必填邀请码的问题。固定上游的待注册响应将 `invitation_required` 固定为 false；Rust 交换接口按当时的有效注册策略返回该字段，提交时在建号事务中再次校验。原客户端已经按此字段展示并提交邀请码。[待注册实现](../src/auth/email_oauth/callback/pending.rs)

阶段 0277 接入 GitHub 和 Google 登录的 TOTP 续接。固定上游邮箱服务商回调直接返回令牌。为满足仓库保留二次认证的要求，已启用 TOTP 的用户进入已有验证码弹窗。成功验证前暂存服务商资料，之后复查主体归属和邮箱，在验证码消费及登录事务内提交绑定与资料。[回调](../src/auth/email_oauth/callback.rs) · [验证码事务](../src/auth/mfa/repo.rs)

阶段 0276 接入 GitHub 和 Google 的完成注册入口。凭据哈希在写事务外计算，随后在事务内复核会话、主体、邮箱、注册及邀请策略，创建账号、写入绑定和登录记录并标记消费。提交后处理订阅任务、配额快照和优惠码。后续核对已有用户的 TOTP 登录续接及其余上游模块。[完成注册](../src/auth/email_oauth/callback/pending/complete.rs)

阶段 0275 接入 GitHub 和 Google 已验证邮箱未匹配用户时的待注册回调。原页面可重复交换浏览器绑定的临时会话，取得注册选项和建议资料。下一阶段接入两个服务商的完成注册接口、账号创建及一次性消费，再处理已有用户的 TOTP 续接。[待注册实现](../src/auth/email_oauth/callback/pending.rs)

阶段 0274 接入 GitHub 和 Google 已有用户的首次绑定权益。每次符合资格的登录按来源开关检查发放记录，按配置赠送带到期时间的余额、增加并发并开通或排队订阅。发放使用独立保存点，失败可在随后登录时重试。下一步继续处理待注册用户和 TOTP 续接。[权益实现](../src/auth/email_oauth/first_bind.rs)

阶段 0273 接入 GitHub 和 Google 登录资料映射。首次建立绑定写入已验证邮箱及服务商资料，重复登录替换当前资料；平台用户名为空时尝试补填，保留现有名称。下一步继续处理首次绑定的来源权益、待注册及 TOTP 续接。[回调与契约](../src/auth/email_oauth/callback.rs)

阶段 0272 接入 GitHub 与 Google 已验证邮箱首次匹配已有平台用户。绑定归属、账号资格和会话写入共用一个写事务。已有主体优先按原绑定处理；未绑定主体按规范化邮箱精确查找，重名冲突不选取用户。后续接入服务商资料更新、首次绑定权益、待注册及二次验证续接。[实现及事务契约](../src/auth/email_oauth/callback.rs)

阶段 0271 接入 GitHub、Google 回调及已有绑定的会话签发。校验状态与服务商 Cookie 后换取令牌，核对已验证邮箱及精确主体归属，在事务内完成资格复查、令牌对会话写入与登录记录。后续接入已有邮箱首次绑定、首次绑定权益、待注册身份及二次验证续接。[回调实现](../src/auth/email_oauth/callback.rs)

阶段 0270 补齐 GitHub 和 Google 回调识别旧身份所需的候选库数据。从同一旧库快照逐条核对绑定的身份 ID、原用户、服务商、键、主体和验证时间，再核对源与候选总数。下一步将归属查询接入回调，并核验服务商返回的主体与已验证邮箱。[迁入逻辑](../src/bin/easyapi-users/identities.rs)

阶段 0269 接入 GitHub 和 Google OAuth 授权启动。GET 返回 302，POST 返回授权地址并按服务商分别限流。入口执行后端模式及动作验证码检查，生成随机状态，保留前端返回路径、推广码及优惠码。相对返回路径额外拒绝反斜杠，避免浏览器将其解析为站外路径。下一步实现回调校验、换取令牌、获取已验证邮箱和本地身份处理。[启动实现](../src/auth/email_oauth.rs)

阶段 0268 接入 GitHub 和 Google 邮箱登录配置。管理接口读取和部分保存两种服务商的开关、Client ID、回调地址、前端返回地址与密钥。登录与注册页读取公开可见开关。下一步接入 GET 与 POST 授权启动、人机验证、状态 Cookie，再处理回调、待注册身份和会话签发。[配置实现](../src/settings/email_oauth.rs)

阶段 0267 接入旧客户端公开邀请码校验和候选库兑换码迁入。校验逐字匹配兑换码，注册建号继续按上游校验推广邀请关系。兑换、管理及钱包入账仍需分别实施与验收。接下来继续第三方登录配置、授权入口、回调与绑定。[校验实现](../src/auth/invitation.rs)

阶段 0266 接入找回密码申请、异步投递和成功投递后的 30 秒冷却。使用管理页配置或部署配置生成链接，复用已迁入的邮件语言和密码重置模板。同一账号的任务在单进程内串行，SMTP 请求在事务外执行。下阶段继续按固定上游核对第三方身份登录与绑定入口。[申请与投递](../src/auth/send_code.rs)

阶段 0265 接入公开重置密码提交。用 32 字节随机数生成令牌，仅存摘要与 30 分钟到期时间；新签发覆盖旧令牌，提交时原子消费。密码写回按账号版本检查并撤销已有会话。下一步接入申请入口、邮件队列、中英文重置模板与成功投递后的 30 秒冷却。[重置实现](../src/auth/reset.rs)

阶段 0264 接入密码登录、TOTP 登录与注册的访问令牌回退。服务端先提交经过身份和权限校验的会话，再附加刷新凭据。刷新写入失败时返回访问令牌和用户，省略刷新字段。前端切换到这种响应时清理旧刷新凭据、过期时间及定时器。后续按固定基线继续其他认证入口及找回密码流程。[会话实现](../src/auth/mod.rs)

阶段 0263 接入发布部署的认证验证码要求。启动时读取 `SERVER_MODE` 和 `TURNSTILE_REQUIRED`，默认分别为 `release` 和 `false`。发布模式要求验证、且所有服务商均关闭时，密码登录、发码及需要验证人机票据的注册提交返回 503。下一步核对令牌对签发失败时的访问令牌回退。[部署契约](../src/settings/captcha/action/deployment_tests.rs)

阶段 0262 接入全局默认平台配额的管理读写、旧配置迁入及邮箱注册快照。注册读取 11 个平台的全局日、周、月限额，并在邮箱注册来源发放开启时逐字段覆盖。建号提交后单独写入，保留既有非空限额和用量，快照失败保留账号。下一步核对会话签发降级及发布部署的人机验证要求。[快照实现](../src/settings/signup_quotas.rs)

阶段 0261 接入注册默认订阅。建号事务按配置顺序保存待发任务，提交后逐项发放并记录结果；未完成的任务由既有恢复进程继续处理。注册沿用上游 `auth_default` 来源、来源 ID 和备注，同平台已有有效订阅时进入待激活队列。后续接入注册平台配额快照及会话签发降级。[发放逻辑](../src/subscription_defaults/mod.rs)

阶段 0260 接入注册优惠码。建号后单独开启写事务，复查功能开关、状态、有效期、名额与使用记录；赠送批次、余额、钱包流水、兑换记录与使用次数共同提交。优惠码失败保留账号。后续继续接入默认订阅、平台配额及会话签发降级。[兑换事务](../src/auth/promo/apply.rs)

阶段 0259 接通公开注册提交、独立 IP 限流、邮箱验证与会话签发。开启邮箱验证且已提交验证码时跳过重复人机票据验证。密码哈希在事务外执行，建号时复查邮箱验证开关，注册响应按新用户 ID 校验身份并签发令牌对。默认订阅、平台配额、优惠码实际发放及上游签发失败时的降级行为仍待接入。[提交接口](../src/auth/register.rs)

阶段 0258 接入邮箱建号持久化事务。事务复查注册开关、邮箱占用及域名策略，按默认权益创建普通用户、邮箱身份与初始赠送流水，随后完成邀请绑定并提交。余额历史与积分明细可读取这笔交易。下一步接入公开注册提交、验证码与密码处理、订阅发放、平台配额快照、优惠码和会话签发。[建号事务](../src/user_directory/signup.rs)

阶段 0257 实现邮箱注册事务内的默认权益计算。读取有效建号策略中的余额与订阅、全局有效期、并发与 RPM，仅在邮箱来源开启注册发放时应用对应覆盖。下一步将结果用于建号、初始钱包入账、默认订阅发放，并接入平台配额快照与会话签发。[默认权益计算](../src/settings/signup_defaults.rs)

阶段 0256 接入用户默认设置中的全局并发及 RPM，支持管理接口部分保存、旧库设置迁入和读回。注册建号仍需结合全局默认值和邮箱来源覆盖，将最终限额、余额及默认订阅应用到新账号。[设置实现](../src/settings/registration.rs)

阶段 0255 接入旧通知语言偏好迁移和注册发码的语言选择。有非空语言头时按顺序取第一个识别的标签，均不匹配则使用英文；无提示时在投递阶段按邮箱摘要查库。后续接入注册建号、默认权益、优惠码与会话签发，以及支付下单时记录语言偏好。[发码任务](../src/auth/send_code.rs)

阶段 0254 接入固定上游 13 类通知事件的中英文模板迁移。注册发码按所选语言读取自定义主题和 HTML，模板为空使用官方版本，读取或校验失败使用旧版验证码邮件。SMTP 拒收后结束该次投递。下一步补齐未提供语言头时按收件人查询语言、注册提交和默认权益；其余事件的发信与管理页仍在范围内。[模板实现](../src/settings/smtp/verification.rs)

阶段 0253 接入注册页发码入口。验证码在容量 100 的队列中由三个后台任务处理，复用 0247 的冷却与消费规则、0252 的人机验证和 SMTP 配置。已接入官方中英文模板。旧库自定义模板、收件人语言回退和模板异常回退仍需补齐；随后接入注册提交、默认权益、优惠码与会话签发。[公开接口](../src/auth/send_code.rs)

阶段 0252 补齐密码登录与公开发码所需的共用人机验证逻辑，已接到密码登录路由。Turnstile 按小写字段提交表单，腾讯与阿里云复用既有签名调用；远端请求在数据库事务结束后执行。下一步接入公开发码、队列与验证码模板；发布模式的强制验证部署选项仍待接入。[验证码校验](../src/settings/captcha/action.rs)

阶段 0251 接入管理页测试邮件，复用测试连接的配置合并、TLS 和认证逻辑。以 SMTP 接受 DATA 为成功条件，邮件使用上游 HTML、UTF-8 与 quoted-printable 编码。下一步接入注册邮件队列和验证码模板。[投递实现](../src/settings/smtp/test.rs)

阶段 0250 接入管理员 SMTP 连接测试。连接支持隐式 TLS 及 STARTTLS，成功响应需要通过 PLAIN 认证。认证后忽略 QUIT 异常。后续复用连接逻辑接入测试邮件和注册投递。[SMTP 探测](../src/settings/smtp/test.rs)

阶段 0249 接入 SMTP 旧设置的快照收集、加密暂存、候选库安装和逐字段读回；非空密码用候选库配套密钥重新加密，并在安装事务内解密对账。下一步核对管理端测试连接、测试邮件与注册发码队列。[安装流程](../src/bin/easyapi-users/smtp.rs)

阶段 0248 接入 SMTP 管理设置读写，按固定上游清理输入、设置默认端口 587，保存时在事务内复核管理员身份。下一步迁入旧 SMTP 配置并对账，随后接入实际连接、队列、模板及注册验证码投递。[设置实现](../src/settings/smtp.rs)

阶段 0247 将注册验证码的生成、重发冷却、失败计数和一次性消费接入 SQLite 写事务。地址按上游小写规则独立索引；派生密钥与数据库分开。后续对接实际邮件队列、模板和 SMTP 配置，再在注册入口按上游顺序验证。[存储实现](../src/auth/signup_verification.rs)

阶段 0246 将白名单与域名限额接入建号前邮箱检查，采用固定上游 x/net v0.62.0 的 10,133 条规则，覆盖公共与私有后缀。后续公开注册和邮箱发码入口均需调用检查，建号时还需在写事务重新核验。[域名实现](../src/auth/signup_domain/mod.rs)

阶段 0245 接入注册收件箱检查和管理员黑名单查询索引。准备在建号写事务插入用户之前调用，同一收件箱内的停用用户仍占用地址。下一步按固定上游公共后缀表实现注册域名限额和精确／通配白名单，并在公开注册路由接入验证顺序。[收件箱检查](../src/auth/signup_email.rs)

阶段 0244 完成注册邀请事务。它读取可见性和必填开关，在原建号事务内绑定邀请人，可选绑定用保存点隔离双方发奖失败。下一步接入注册邮箱与别名去重、域名限额、验证、来源默认权益及会话签发，再从原注册页核验。必填缺失的预检还须在邮箱验证之前执行。[事务实现](../src/affiliates/bind.rs)

阶段 0243 接入个人推广页绑定接口。写事务复核身份、可见性、邀请关系及祖先链，同时更新邀请人数、关系版本和双方独立钱包凭据；成功后读回详情。下一步核对注册入口与注册奖励的提交、异常补偿及旧用户行为。[绑定实现](../src/affiliates/bind.rs)

阶段 0242 接入推广页详情，复用换码流程的身份、开关和时区规则。打开页面会尝试解冻到期返利，可用额度扣除预留冲回；解冻失败时回滚该操作后继续查询。固定上游当前将新返利接收方设为邀请人。下一步将首次绑定和同一邀请人重复提交接入详情读回与双方发奖流程。[详情实现](../src/affiliates/detail.rs)

阶段 0241 接入个人邀请码换码。在写事务内复核用户身份、推广运行状态及可见性，按应用时区的自然月使用三次额度。首次换码可创建推广档案。下一步接入推广详情、首次绑定与注册绑定，核对重复提交后的关系及双方钱包流水。[换码实现](../src/affiliates/code.rs)

阶段 0240 将本地发奖纳入原生钱包及迁入钱包的历史查询、总数、排序和筛选。奖励计入赠送积分，累计充值沿用钱包中的原值。后续核对注册绑定时的双方奖励及已有关系的重复请求。[奖励流水投影](../migrations/0118_affiliate_point_events.sql)

阶段 0239 接入每批最多 100 条的补发执行器。批次同时提交余额、赠送批次、独立奖励流水、关系版本及任务进度；当前批次失败时回滚并尝试标记任务失败。重启后首次查询活动任务时恢复。固定上游的绑定奖励赠送批次没有到期时间。后续补齐余额历史展示，并核验多批次、中断与迁移恢复。[事务实现](../src/affiliates/worker.rs)

阶段 0238 修正用户永久删除与新迁移表的外键依赖。移除支付订单前解除返利流水中的订单引用；移除钱包流水前清理归属该流水的幂等摘要。继续实施补发执行器时需将新增发奖凭据的归属和删除行为纳入同一契约。[删除事务](../src/user_directory/purge.rs)

阶段 0237 接入任务详情路由。按固定上游省略空错误和空起止时间，新建任务在提交事务内读回同一投影。下一步按最多 100 条关系一批处理，钱包发奖、关系版本、累计进度须随批次原子提交，活动任务在提交及查询时触发续跑。[进度接口](../src/affiliates/progress.rs)

阶段 0236 接入补发任务提交。SQLite 写事务内重新验证操作者、合规回执、运行开关、预览令牌和活动任务，成功时保存配置快照。管理员 JWT 的成功审计含任务 ID 与关系数。后续实现批量发奖事务、进度查询与中断续跑。[任务提交](../src/affiliates/start.rs)

阶段 0235 接入系统设置中的四项绑定奖励字段，管理员读取与补发预览共享存储解析。积分按八位小数保存；非零奖励的显式有效期必须为 1 至 3650 天，零奖励采用上游默认和上限。后续在提交补发任务的写事务内重新核验确认令牌。[设置保存](../src/settings/rewards.rs)

阶段 0234 接入固定上游的补发预览路由。配置和关系来自同一读事务，按受邀人 ID 有序遍历，采用上游 MD5 范围摘要与 SHA-256 令牌格式。奖励估算按八位小数定点计算。下一步提交任务时需重新核验预览令牌，并在写事务内检查启用状态与活动任务。[预览契约](../tests/auth_http/registration_settings.rs)

阶段 0233 在源库计算钱包幂等键 UTF-8 字节的 SHA-256 摘要，并将每条摘要与历史流水在同一候选库事务写入，检查唯一性、逐行读回和总数。后续将历史匹配与新发奖记录、余额更新、关系版本及任务进度接入写事务。[摘要表](../migrations/0115_wallet_idempotency.sql)

阶段 0232 接入历史邀请奖励补发任务的清点、暂存、安装及逐行对账。固定上游按关系版本选择待处理项，钱包流水幂等键分别标记邀请人及受邀人侧发奖。后续需将这两类流水凭据接入发奖事务，并实现任务查询触发续跑。[任务映射](../src/bin/easyapi-users/affiliates.rs)

阶段 0231 接入历史返利流水。源表结构核验后按流水 UUID 暂存，在用户和支付订单历史安装后再写入流水，逐字段读回并核对总数。下一步核对邀请绑定奖励的发放凭据和历史补发任务。[候选库安装](../src/bin/easyapi-users/candidate.rs)

阶段 0230 将推广档案接入用户迁移。预检清点源表，构建候选库时校验列名、类型和可空性，按用户 UUID 读取并暂存，安装时核对逐行字段和总数。后续核对返利流水与绑定奖励幂等记录，再接入注册绑定。[源表契约](../src/bin/easyapi-users/affiliates.rs)

阶段 0229 接入管理员推广开关和注册页公开字段。管理员读取运行状态与可见性，公开字段按两者共同决定。关闭或隐藏入口时，在同一事务内清除已存的邀请码必填规则。邀请关系绑定、注册提交与奖励到账继续按固定上游实施。[设置逻辑](../src/settings/registration.rs)

阶段 0228 将现有认证限流中间件接到客户端地址解析，涵盖登录、二次认证、刷新、通行密钥登录、TOTP 写操作及优惠码预检。每次限流前读取已迁入的转发设置，读取失败时终止请求。回归重点为可信代理链、直连和管理员切换转发设置。注册提交与实际发奖仍待实现。[限流入口](../src/auth/rate.rs)

阶段 0227 补齐面板限流设置保存的管理员审计。由固定上游的 PUT 路由推导动作 `admin.settings.panel_rate_limit.update`，沿用既有鉴权及正文脱敏。后续继续核对其余管理写接口与注册发放流程。[动作映射](../src/audit/key_lifecycle.rs)

阶段 0226 接入管理员 JWT 优惠码创建、编辑、删除的审计。动作取自固定上游的路由模板与 HTTP 方法，记录最终状态；路由参数仅保留有效优惠码 UUID，上游则保存原始参数。后续核对其余已接入管理写接口的审计覆盖。[动作映射](../src/audit/key_lifecycle.rs)

阶段 0225 接入五个管理密钥写接口的审计正文。释放鉴权连接后采集有界前缀，再回填正文及剩余帧供业务处理。JSON 遍历深度上限 24，脱敏后保留至多 16 KiB 加截断标记；非 JSON 占位仅展示媒体类型，省略参数。后续补核流异常、其他管理面变更和认证事件。[采集实现](../src/audit/body.rs)

阶段 0224 接入管理密钥生命周期事件的查询串脱敏。按表单解码字段名和值后重新编码，保留条目顺序；原始百分号转义写法可能变化。含结构化载荷标记的值整体遮蔽，涉及此类普通参数时可见内容少于上游文本替换方式。下一步核对有界请求正文捕获、敏感字段目录及详情读回。[查询脱敏](../src/audit/redact.rs)

阶段 0223 对五个管理密钥写路由接入管理员 JWT 审计。认证完成后记录合规拒绝和业务响应，使用固定路由模板及上游动作名。成功创建、编辑和轮换由业务层提供密钥 ID 和权限标记。请求正文与查询串的上游脱敏规则、其他管理面操作及恢复回读仍待补齐。[事件写入](../src/audit/key_lifecycle.rs)

阶段 0222 接入管理密钥创建和编辑。全局与资源权限按固定目录分开校验，检查分组 UUID、账号类型、平台和数量限制。编辑按读取时的版本条件写入，保留既有过期时间及原凭据。下一步接入管理员对密钥生命周期操作的审计，并核对恢复副本行为。[写入接口](../src/settings/scoped_keys/write.rs)

阶段 0221 接入管理密钥轮换。在写事务中复核管理员会话、合规与临时授权，按读取的旧摘要有条件替换密钥摘要并返回详情。后续继续创建与编辑、权限规则校验及生命周期操作审计。[接口实现](../src/settings/scoped_keys.rs)

阶段 0220 接入独立管理密钥的撤销和列表移除。在同一写事务复核会话、合规回执、临时授权和记录状态。已编写并发撤销、移除前置条件、重复提交和历史保留用例。下一步接入轮换、创建与编辑，以及这些操作本身的审计事件。[接口实现](../src/settings/scoped_keys.rs)

阶段 0219 对齐操作审计的全权与受限密钥路由。密钥和 JWT 同时提交时按密钥身份处理，清空前单独检查交互式管理员身份。同一验证码并发清空的用例要求只有一次成功，且留痕只写一次。其他管理面事件及 MCP OAuth 机器凭据仍待接入。[清空鉴权](../src/audit/clear.rs)

阶段 0218 接入手动清空。SQLite 写事务中复核会话与管理员角色、消费当次验证码、确认合规回执、删除事件并写入 `admin.audit_log.clear`。复用既有持久化失败计数及验证码时间步。后续核对机器凭据错误细节、并发及其他管理面事件。[清空实现](../src/audit/clear.rs)

阶段 0217 接入审计保留期配置和后台清理。每轮读取一次持久化天数，以 UTC 计算截止时间，每批独立提交最多 5,000 条，单轮超时 10 分钟。SQLite 按时间与 ID 索引选批，截止时刻的事件保留。后续接入现场 TOTP 验证的主动清空与清空回执。[清理实现](../src/audit/retention.rs)

阶段 0216 将管理密钥鉴权接入事件表。来源 IP 沿用本次白名单判断的地址，业务事务释放后按最终响应写入审计。SQLite 写入失败时保留业务响应，只输出固定错误提示。与上游异步队列的性能差异待负载验收。下一步核对保留期清理、TOTP 清空及其他管理面事件。[审计写入](../src/audit/scoped_request.rs)

阶段 0215 接入历史管理面操作审计的迁移、管理员分页查询及详情。源表与支付审计分开核对，保留没有操作者的事件。列表与总数使用同一读事务。下一步将管理密钥认证失败、权限拒绝和实际响应结果写入同一事件表，并核对创建者归属、脱敏及重复记录。[审计查询](../src/audit/repo.rs)

阶段 0214 接入合规回执的请求来源 IP，在读取确认正文前取一次配置并释放连接。旧设置变更中的在途请求与后续请求分别有契约断言。管理密钥白名单目前仅实现可信代理链；会话绑定、请求审计与部署配置回退仍需逐条对照。[回执接口](../src/admin_compliance.rs)

阶段 0213 接入转发 IP 配置的旧库采集、候选库逐值核对与管理员读写。头名保留首见顺序，规范化大小写后最多 16 项。存储中的头名列表损坏时按关闭与空列表读取，下一次成功的设置保存写回有效值。下一阶段接入请求处理，核对设置变更前后管理密钥、会话及审计取址。[设置实现](../src/settings/forwarded_ip.rs)

阶段 0212 接入固定上游关闭旧版转发头开关时的管理密钥 IP 解析。部署入口为环境变量 `SERVER_TRUSTED_PROXIES`。只有 TCP 对端属于可信集合时才解析转发链，从右向左取第一个未受信地址。接下来核对持久化的 `api_key_acl_trust_forwarded_ip`、`forwarded_client_ip_headers` 与请求级设置快照，补齐系统设置、会话及审计消费者。[解析实现](../src/client_ip.rs)

阶段 0211 接入优惠码管理密钥写入与删除。路由匹配按固定上游的方法和路径，写事务重新检查权限变化、密钥轮换、撤销和创建者权限。已编写读取请求正文期间撤权后拒绝创建的契约用例。后续继续接入管理密钥请求审计、代理部署来源 IP 和管理密钥生命周期操作。[事务实现](../src/auth/promo/admin/write.rs)

阶段 0210 将迁入管理密钥接入三个优惠码 GET 路径。请求使用不可逆摘要恒时比对，校验启用状态、撤销、有效期、来源地址、创建者和管理员合规确认。最近使用时间写回 SQLite。受限权限仅返回回执本身，全权凭据沿用完整摘要。后续接入请求审计、受信代理来源 IP 语义、已授权写操作和更多路由。[认证实现](../src/auth/scoped.rs)

阶段 0209 接入独立管理密钥源表迁移和管理员 JWT 列表。列表沿用固定上游 60 项权限定义、顺序、标签与作用域。迁入的凭据仍需接入请求认证、来源 IP 和授权范围检查、最近使用时间更新，再接入优惠码读取时的受限投影。密钥创建、修改、轮换、撤销与移除也在实施范围内。[列表实现](../src/settings/scoped_keys.rs)

阶段 0208 接入管理员会话的优惠码使用记录列表。总数、当前页、用户摘要共用一次只读快照；历史领取金额取自回执。下一步覆盖受限管理员凭据认证、权限匹配与省略用户摘要的响应；注册时事务发放及实际页面验收仍待实施。[接口用例](../tests/auth_http/promo_validation.rs)

阶段 0207 接入优惠码管理员创建、编辑与删除。赠送有效期回退到迁入的站点全局设置，缺失时为 90 天。管理员写事务复核会话，编辑保留已用次数，并支持通过零时间戳清除过期时间。后续接入使用记录分页、受限管理员字段可见性、注册领取事务与原管理页面的 Docker 验收。[写入契约](../tests/auth_http/promo_validation.rs)

阶段 0206 接入优惠码管理员列表和详情。复用 0107 候选库数据，按定点金额排序并保留 PostgreSQL 对空到期时间的排序顺序。注册服务在固定上游先创建用户，再独立尝试领取优惠码；领取失败时注册仍成功。后续实现注册及发放时须保留这一事务边界，并核对钱包流水、领取回执、次数及有效期。[后台契约用例](../tests/auth_http/promo_validation.rs)

阶段 0205 接入注册页优惠码预检和历史使用记录迁移。查询保留站点开关、后台模式、大小写匹配、过期与用尽状态，以及零奖励省略字段。预检只读；下一步接入注册发放、历史领取幂等及赠送余额有效期。邀请码检查及管理员优惠码管理仍待开发。[预检接口](../src/auth/promo.rs)

阶段 0204 接入注册、邮箱验证、密码重置、优惠码、邀请码、邮箱后缀白名单及域名配额的设置读写和旧库迁移。密码重置受邮箱验证约束，邀请码受邀请返利启用及用户可见性约束。后续接入注册提交、发码、域名配额预留及首次授权发放；访问设置中的 OAuth 配置也仍待开发。[注册设置](../src/settings/registration.rs)

阶段 0203 已接入管理员验证码配置保存。三家服务商共用互斥检查，腾讯校验正整数 App ID 及三项凭据，Turnstile 与阿里云在上游规定的字段变化时向服务商探测。写事务提交前复核配置快照与管理员会话。访问设置整页仍依赖注册、OAuth 等字段，注册和首次绑定的实际授权仍待开发。[保存实现](../src/settings/captcha/write.rs)

阶段 0202 已在管理员设置 PUT 接入六种认证来源的默认授权字段和第三方注册强制邮箱开关。提交与管理员会话复核、其他已支持字段和变更审计共用事务。保存部分字段时保留未提交的配额，空对象清空配额；有效期、分组类型和重复分组按来源处理。访问设置整节提交还含注册、验证码和 OAuth 等字段，需继续接入。注册与首次绑定的实际授权事务也待开发。[设置写入](../src/settings/auth_sources/write.rs)

阶段 0201 接入七种认证来源默认设置的只读快照迁移、六种来源的原管理员读取字段，以及第三方注册强制邮箱的公开开关。设置保存、注册与首次绑定的幂等发放仍待实施。Docker 功能验收安排在全量实现后。[设置读取](../src/settings/auth_sources.rs)

阶段 0200 接入授权回执和邮箱身份来源的迁移。SQLite 保留各登录提供方的注册与首次绑定回执，新候选库报告包含逐行核对后的回执数量。已编写同一用户不同原因、归档用户以及原始微秒时间的对账断言。后续接入提供方默认设置，以及按回执幂等发放余额、并发额度和订阅的事务流程。[迁移记录](migration-report.md)

阶段 0199 完成三个登录入口的邮箱身份回填和登录时间写入，已编写首次登录、重复登录、归属冲突、TOTP 挑战与会话事务回滚的契约用例。迁移候选库保留来源用户最近登录时间。仍需接入登录事件审计，核对旧身份元数据为 `auth_service_dual_write` 时的首次绑定默认授权。新建的登录回填身份使用 `auth_service_login_backfill` 来源，不触发此授权。功能验收留到全量重构后执行。[契约用例](../tests/auth_http.rs)

阶段 0198 接入通行密钥登录完成接口。一次性挑战在验签前消费。原生凭据与迁入凭据均按原始凭据 ID 及所有者句柄查找，使用 WebAuthn 库校验来源、RP、挑战、用户验证与签名。在写事务中再次核对凭据及用户权限，更新计数、克隆告警、备份状态、最近使用时间，并签发可刷新的会话。已编写合成旧公钥迁入后的签名登录脚本；旧凭据多算法、原生虚拟认证器、并发撤销、TOTP 与后台模式、登录审计及邮箱身份回填仍需逐项核对。[完成接口](../src/auth/passkeys/assertion.rs)

阶段 0197 接入原通行密钥登录开始接口。启用腾讯或阿里云验证码时，按源站地域调用对应 HTTPS 验证 API；仅启用 Turnstile 时按上游动作验证码规则继续。通过校验后生成无用户名的挑战，要求用户验证，SQLite 单独保存认证密文和五分钟过期时间。默认使用 TCP 对端 IP。两家验票服务的正负响应、签名及代理部署的 IP 语义仍待验收。登录完成端的凭据校验、重放处理和会话签发待接入。[开始接口](../src/auth/passkeys/login.rs)

阶段 0196 接入登录验证码配置迁移与原设置接口读取。继续实施客户端证明的服务端校验，按固定上游区分通行密钥登录开始请求的腾讯、阿里云及仅 Turnstile 三种配置，再接通登录挑战、断言验签及会话签发。已为候选库和恢复副本编写字段可见性及空密钥断言。功能结果待全量重构后的 Docker 演练记录。[候选库用例](../scripts/legacy_candidate_fixture.py)

阶段 0195 开发检查已通过 `cargo check --locked --lib`、`cargo fmt --all -- --check`、`cargo clippy --locked --workspace --all-features --all-targets -- -D warnings` 和候选库演练脚本的 Python 语法检查。尚未执行注册用例、Docker 构建或浏览器操作。

阶段 0195 接入通行密钥注册。原页面提交当前密码后，服务端生成要求用户验证和可发现凭据的挑战。SQLite 加密保存注册状态，五分钟过期；完成请求在校验凭据前消费挑战。原生凭据与迁移归档独立存储、合并展示。后续继续实现可发现凭据登录、迁入凭据的公钥解析、签名计数更新及登录会话。在全量重构后，用虚拟认证器和原页面验收完整注册与登录流程。[注册实现](../src/auth/passkeys/registration.rs)

阶段 0194 已接入旧通行密钥的所有者管理、管理员开关、公开配置状态与来源开关迁移。部署使用 `WEBAUTHN_ENABLED`、`WEBAUTHN_RP_ID`、逗号分隔的 `WEBAUTHN_RP_ORIGINS` 及可选的 `WEBAUTHN_RP_DISPLAY_NAME`。配置有效时，缺失的站点开关默认启用。原注册和登录入口仍待实现，当前不能交付为可用的通行密钥登录方式。后续接入 WebAuthn 挑战、校验、凭据计数更新、登录会话与撤销检查。全量重构后按原页面逐项在 Docker 验收。[迁移记录](migration-report.md)

阶段 0193 已实现两张通行密钥源表的快照采集和 SQLite 0097 候选库安装。按来源、记录类别、用户 UUID 和记录 UUID 绑定密文，逐行解密回读并核对两类记录总数。已编写独立候选库与恢复副本的归档断言，格式检查和全特性严格 Clippy 通过。下一步接入通行密钥功能开关、所有者管理及注册和登录仪式。[迁移实现](../src/bin/easyapi-users/passkeys.rs)

阶段 0192 已将平台限额接入当前原生文本路由，以及已支持的付费 Messages 和 Responses WebSocket 结算事务。SQLite 沿用 0096。格式与全特性严格 Clippy 检查通过，已补充零限额拒绝上游调用及并发重试仅累计一次的契约断言。全量实现后在 Docker 逐项验证，还需覆盖跨时区窗口边界、复合路由、订阅豁免与进程恢复；其他网关入口随其重构接入。[待执行的契约测试](../tests/auth_http/messages.rs)

阶段 0191 已实现管理员会话的平台配额修改、软删除、单窗口重置及审计记录。SQLite 沿用 0096。格式检查与全特性严格 Clippy 通过；保留已有用量、别名冲突及重置范围的契约用例已编写，待全量重构后执行。下一步接入网关限额检查、用量结算，并在受限管理员凭据接入时补齐只写权限的响应。[待执行契约用例](../tests/auth_http/admin_user_keys.rs)

阶段 0190 已接入用户平台配额的快照采集、SQLite 0096 候选库安装与双角色读取。全目标、全特性严格 Clippy 已通过。接下来实现原管理界面的全量替换、窗口重置，以及计费时的限额检查与用量更新。迁移与 HTTP 功能用例待全量重构后执行。[页面清单](page-inventory.md)

按维护者最新安排，先完成固定上游的完整功能实现，再在本地 Docker 按原模块和子模块逐项测试。每轮结束向维护者列出本轮计划、逐项预期和实测结果、遗留问题及下轮计划，详见 [开发规范](../AGENTS.md)。此前阶段结果作为历史记录保留。

阶段 0189 已接入 PostgreSQL 账号创建时间归档与 SQLite 0095。已绑定账号的利润查询使用原始创建时间计算历史起始日。升级与重新建库的处理见 [迁移报告](migration-report.md)。

阶段 0188 验证了有来源绑定时，利润列表与详情可读取归档明细及仅存日汇总的日期。下一步在只读 PostgreSQL 快照中采集账号 UUID 与原创建时间，验证候选库、首次导入与已有绑定的累计范围，随后联测 PostgreSQL→SQLite→原页面。[迁移报告](migration-report.md)

阶段 0187 已为新绑定账号安装归档订阅成本并保留设置时间。继续验证利润页的原账号创建时间、按源标识读取归档明细及仅存日汇总的日期，核对重叠日期的取值规则与历史负利润。针对阶段 0186 既有绑定，迁移报告提供源值和目标值的只读对账查询。[迁移报告](migration-report.md)

阶段 0186 已落地旧账号 UUID 与目标 UUID 的持久绑定，SQLite 升至 0094。继续按原菜单开发账号利润列表与详情的旧数据读取，逐项核对日汇总、同时保有明细的日期、负利润、原创建时间及订阅成本编辑与清空。保留全量模块验收范围。[迁移报告](migration-report.md)

阶段 0185 已支持从管理员备份接口按源 UUID 单独导出，并按来源清单核对单账号文件。下一步将验证后的来源信息与目标导入批次、新 UUID 持久关联，检查冲突、重放和历史利润读取。SQLite 仍为 0093。[迁移工具使用方法](migration-report.md)

阶段 0184 已验证目标批次、原始文件行号和新 UUID 的对应关系及重放行为，并实测源选择结果会移除重复、缺失和归档账号。待实现可核对的源 ID 到实际文件行的配对及持久绑定，再验证历史利润页面。[测试报告](test-report.md)

阶段 0183 已完成来源利润记录归档、候选构建及恢复字段对账。下一步应在获得可核对的来源账号映射后接入页面，验证导入时原 ID 与新 UUID 的归属、历史用量和日汇总的重叠日期。路由范围沿用阶段 0180。[测试记录](test-report.md)

阶段 0182 已在固定上游源库验证历史数字账号标识、同名复用与名称快照变化。迁入阶段需分别处理源标识的原样保存和目标账号的绑定，并覆盖同名及孤立记录。路由和 SQLite 结构沿用阶段 0180。[迁移记录](migration-report.md)

阶段 0181 已在本地 Docker 验证 1001 个账号的利润分页、筛选和并发读写。数据库版本和路由范围沿用阶段 0180。旧 PostgreSQL 源库独有日汇总及订阅成本的迁入、恢复和逐行对账仍待实施。[测试报告](test-report.md)

阶段 0180 已接入账号利润列表，已从原页面验证编辑成本、重新加载列表及打开详情。大账号池性能和源库独有日汇总的实际迁入、恢复及对账待验证。固定上游 759 个方法与路径组合中，Rust 默认匹配 230 个，各配置合计 234 个，剩余 525 个。[测试报告](test-report.md)

阶段 0179 已验证利润列表的固定上游排序和筛选。Rust 列表需在分页前按定点金额及原始配额排序，并独立计算界面显示的周配额。零成本、未设置成本、显示金额相等但精确值不同均有样本。[测试报告](test-report.md)

阶段 0178 已接入 `GET /api/v1/admin/accounts/{id}/profit`，SQLite 0091 保存每日汇总并按应用时区生成历史分页。原利润列表 GET、弹窗浏览器操作以及迁入源库独有日汇总仍在范围内。固定上游路由重新清点，默认 229/759，各配置合计 233/759，剩余 526 个。[测试报告](test-report.md)

阶段 0177 已验证原始用量部分保留、整日清理以及利润独立舍入时的上游读取结果，并新增只读迁移清点。下一步接入利润详情和日汇总存储时须覆盖这三种情况，随后验证旧库迁入及列表。SQLite 仍为 0090。[测试记录](test-report.md)

阶段 0176 已实现账号利润设置 PUT 接口，SQLite 0090 保存账号订阅成本。原利润列表与详情的 GET 接口、旧库历史收益对账及页面操作继续按 0175 的上游契约实施。固定上游路由重新清点，默认 228/759，各配置合计 232/759，剩余 527 个。[测试记录](test-report.md)

阶段 0175 已取得账号利润的固定上游 PostgreSQL 样本。Rust 适配须按配置时区划分自然日，并分别计算用量成本、历史每日利润和带订阅成本的 30 日利润。后续接入时用相同样本核对三个管理员接口及原页面操作。路由匹配数沿用 231/759。[测试记录](test-report.md)

阶段 0174 已验证账号管理页按档位跨页全选、过滤更新及文件导出。账号利润页和 PostgreSQL 历史档位的逐行迁入仍待接入。路由范围沿用 231/759。[测试记录](test-report.md)

阶段 0173 已接入管理员账号档位汇总及列表筛选。路由清点默认 227/759，各配置合计 231/759，剩余 528 项。下一步仍需核对 PostgreSQL 的历史档位，以及利润页数据和按档位批量操作的端到端行为。[测试记录](test-report.md)

阶段 0172 已验证原账号包中档位输入字段的 Docker 页面往返。旧库已存档位和影子关系需要单独从数据库对账，后续继续接入 Rust 写入及筛选。路由范围沿用 230/759。[迁移报告](migration-report.md)

阶段 0171 以固定 Go 仓储和 PostgreSQL 触发器建立账号订阅档位的对照用例。Rust 侧接入时需覆盖旧账号回填、原格式导入、档位写入、影子继承、筛选与分页。当前覆盖沿用 230/759。[测试记录](test-report.md)

阶段 0170 完成订单归档与取消事件的历史操作人兼容，升级前后的订单、库存和资金关联已用合成数据核对。现有 HTTP 方法与路径匹配仍为 230/759，剩余 529 项。[测试报告](test-report.md)

阶段 0169 已在 SQLite 0087 保留源库退款申请人，完成空值、跨用户历史 ID、恢复、删除后重启及 0086 升级验收。本地归档与取消订单的操作人外键仍待处理。路由范围沿用 230/759。[测试报告](test-report.md)

阶段 0168 已在 Docker 验证迁入普通用户永久删除后的数据隔离，覆盖钱包、冻结款、历史用量和订单审计。继续验收跨用户操作人引用，包括退款申请人以及本地订单操作人。路由范围沿用 230/759。[迁移报告](migration-report.md) · [测试报告](test-report.md)

阶段 0167 已验收用户管理原批量删除入口的二次认证。固定上游的各配置路由匹配仍为 230/759，剩余 529 项。迁入用户复杂账务及跨用户操作人引用仍待对账。[测试报告](test-report.md)

阶段 0166 接通原单用户删除确认框和现有 TOTP 弹窗。已验证取消与授权后重试；开启二次认证的批量删除、旧库复杂账务及跨用户引用待验收。HTTP 方法与路径覆盖沿用阶段 0164 的 230/759。[测试报告](test-report.md)

阶段 0165 完成用户管理页批量删除部分失败与重试的 Docker 验收。继续沿用阶段 0164 的 230/759 项路由覆盖；已绑定二次认证的挑战及迁入用户复杂账务仍待验证。[测试报告](test-report.md)

阶段 0164 接入管理员永久删除用户。固定上游 759 项 HTTP 方法与路径中，默认配置匹配 226 项，各配置合计 230 项，剩余 529 项。单用户原页面已在新建 Docker 库验证；迁入用户的订单、资产与跨用户操作人引用仍需对账。[测试记录](test-report.md)

阶段 0163 为用户永久删除建立了固定上游的可执行存储契约。Rust 实现需要在一个写事务内按用户归属清理数据，并处理钱包、付款记录、订阅、身份和个人 Key 的关联。已用两名合成用户验证目标隔离和外键失败回滚。Rust 方法与路径盘点仍沿用 0162 的 229/759。[测试报告](test-report.md)

阶段 0162 接入管理员查询用户当前分钟 RPM 的接口。默认配置匹配 225/759 项 HTTP 方法与路径，各配置合计匹配 229 项，剩余 530 项。[页面清单](page-inventory.md)

阶段 0161 验证从固定上游 PostgreSQL 导入后，管理员批量等级资料在 SQLite 候选库和备份恢复副本中都能与源数据对账。接口范围沿用 0160，各配置合计匹配 228/759 项。受限管理员密钥权限继续列入验收。[迁移报告](migration-report.md)

阶段 0160 接入管理员批量等级资料查询。固定上游共 759 项 HTTP 方法与路径，默认配置匹配 224 项，各配置合计 228 项，剩余 531 项。[页面清单](page-inventory.md)

阶段 0159 接入用户管理页的专属分组替换。目标分组校验、用户授权和个人 Key 更新在同一写事务内完成。固定上游 759 项 HTTP 方法与路径中，默认配置匹配 223 项，各配置合计 227 项，剩余 532 项。[页面清单](page-inventory.md)

阶段 0158 接入管理员按用户查询订阅，保留上游数组返回格式和用户范围。固定上游共 759 项 HTTP 方法与路径，默认匹配 222 项，各配置合计 226 项，剩余 533 项。[测试报告](test-report.md)

阶段 0157 接入管理员按分组查询订阅。固定上游 `admin/groups` 下的 27 项 HTTP 方法与路径均已注册；原有页面操作、受限管理员密钥权限、动态规则与网关计数仍独立验收。默认配置匹配 221/759 项，各配置合计 225/759 项，剩余 534 项。[测试报告](test-report.md)

阶段 0156 接入管理员按分组查询个人 API Key 的原接口。默认配置匹配 220/759 项方法与路径，各配置合计 224/759 项，仍有 535 项待接入。查询同时支持主分组和次要分组，保留原所有者摘要及分页契约。[页面清单](page-inventory.md)

阶段 0155 接入分组容量汇总的可调度账号筛选、配置上限和运行时并发。默认配置匹配 219/759 项 HTTP 方法与路径，各配置合计 223/759 项，剩余 536 项。Anthropic OAuth 与 SetupToken 的会话注册、空闲过期、转发成功后的 RPM 计数和读取仍在范围内。[原页面验收](page-inventory.md) · [测试报告](test-report.md)

阶段 0154 接入分组管理页的 Live 环境查询。路由盘点默认匹配 218/759 项，各配置合计 222/759 项，剩余 537 项。分组设置保存和 Live 会话调用继续独立验收。容量汇总须按可调度账号计算并发、会话和 RPM，仍待接入。[页面清单](page-inventory.md)

阶段 0153 已接入分组动态倍率摘要。固定上游 759 项 HTTP 方法与路径中，默认匹配 217 项，各配置合计 221 项，剩余 538 项。分组容量汇总、实时能力、动态规则的完整编辑及实际计费继续分项验收。[页面清单](page-inventory.md) · [测试报告](test-report.md)

阶段 0152 接入管理员分组倍率的旧 PUT 和 DELETE。固定版 Go 服务对有效请求返回 400 和停用原因；Rust 侧同样拒绝修改历史倍率。路由盘点为默认 216/759 项，各配置合计 220/759 项，剩余 539 项。[测试记录](test-report.md)


阶段 0151 完成原 RPM 弹窗搜索、新增、撤销和清空操作的桌面与手机验收。固定上游仅在保存时提交新增行，「清空全部」点击后立即提交。路由盘点沿用阶段 0150，各配置合计匹配 218/759 项。[测试报告](test-report.md)

阶段 0150 接入分组的用户倍率与 RPM 列表，以及 RPM 整组替换和清空操作。网关的用量资格检查使用最新用户分组覆盖，独立执行用户全局上限。路由盘点为默认 214/759 项，各配置合计 218/759 项，剩余 541 项。[测试报告](test-report.md)

阶段 0149 接入分组管理页用量汇总，使用服务端配置时区的自然日，读取原生结算明细或迁入的分组日汇总与后续明细。默认路由匹配 211/759 项，各配置合计 215/759 项，尚缺 544 项。原生结算历史目前逐条汇总，后台日桶发布任务及大数据量性能仍待验收。[测试报告](test-report.md)

阶段 0148 接入管理端单分组统计。固定上游 759 项方法与路径中，默认匹配 210 项，各配置合计 214 项，尚缺 545 项。用量汇总、容量汇总和实时能力各有独立契约，仍待接入。[测试报告](test-report.md)

阶段 0147 修复渠道监控复制客户端 UUID 幂等键过长，复验分组复制、用户列表分组筛选选项及 Docker 跨实例账号文件导入。保留固定上游模块范围。前端全量剩余 76 项失败，路由盘点仍为各配置合计匹配 213/759 项。[测试报告](test-report.md)

阶段 0146 在当前代码与阶段 0145 镜像上复验两条数据入口：旧用户的 PostgreSQL 候选构建与恢复，以及固定 Go 导出的账号管理文件。两项通过。路由范围沿用阶段 0144，各配置合计匹配 213/759 项。[迁移报告](migration-report.md) · [测试报告](test-report.md)

阶段 0145 在既有草稿预览和已有账号同步接口接入 Gemini API Key 的 AI Studio 模型目录。路由范围沿用阶段 0144，各配置合计匹配 213/759 项。Gemini OAuth 的令牌获取、Code Assist 的错误语义及第三方能力补全仍待验收。[测试报告](test-report.md)

阶段 0144 接入已有 OpenAI API Key 和 upstream 类型账号的显式同步，桌面和手机已验收 API Key 分支。路由盘点为默认 209/759 项，各配置合计 213/759 项，尚缺 546 项。其他平台、OAuth 账号、models.dev 能力补全、媒体分类及 Codex 工具能力继续保留在范围内。[测试报告](test-report.md)

阶段 0143 接入草稿模型预览的 OpenAI API Key 与 upstream 类型分支，页面验收覆盖 API Key。固定上游 759 项方法与路径中，默认配置匹配 208 项，各配置合计 212 项，仍缺 547 项。已有账号显式同步、其他平台的预览、models.dev 能力补全、完整媒体模型分类和 Codex 工具能力字段仍待接入。[测试报告](test-report.md)

账号的手动模型同步分两项验收。编辑已有账号调用 `POST /api/v1/admin/accounts/{id}/models/sync-upstream`；新建表单用尚未保存的凭据调用 `POST /api/v1/admin/accounts/models/sync-upstream-preview`。已配置模型兜底时原选择器显示警告；正常发现时合并白名单，元数据不完整时给出对应提示。[原选择器](../frontend/src/components/account/ModelWhitelistSelector.vue)

阶段 0142 验证了模型查询遇到 503 时共享供应商请求、区分普通与直连回退，以及客户端取消后的继续加载。沿用阶段 0141 的接口。OAuth Codex 清单、显式同步和模型元数据、TLS 指纹及其他代理类型仍待验收。[测试报告](test-report.md)

阶段 0141 已接入 OpenAI API Key 和 upstream 类型的普通模型列表发现、缓存写入与成功请求的并发复用，Docker 已验证 API Key 账号及绑定 HTTP 代理的读取。继续验收 OAuth Codex 清单、显式同步及其模型元数据、TLS 指纹、其他代理类型，以及并发失败时共享同一错误的语义。沿用已有查询路由，最近路由盘点为各配置合计 211/759。[页面清单](page-inventory.md)

阶段 0140 接入 OpenAI 账号已有模型目录缓存的读取与配置校验，沿用阶段 0139 的模型查询接口。下一步补齐缓存未命中时的供应商发现、并发加载和保存，以及手动同步入口。[迁移报告](migration-report.md)

阶段 0139 接入管理员账号模型目录的本地分支。固定上游 759 项方法与路径中，默认配置匹配 207 项，各配置合计匹配 211 项，尚余 548 项。OpenAI 账号的缓存与实时发现、Grok 运行时目录及实际模型调用继续分项验收。[测试报告](test-report.md)

阶段 0138 接入管理员创建 Spark 影子账号的写接口。固定上游 759 项路由中默认匹配 206 项，各配置合计 210 项，尚余 549 项。创建流程已有原页面验收，运行时调度与计费另列验收。[页面清单](page-inventory.md)

阶段 0137 补齐账号管理列表与详情的订阅到期日及影子账号父级展示字段。创建 Spark 影子账号仍待接入；路由范围沿用 0134 的盘点。[页面清单](page-inventory.md)

阶段 0136 补齐账号管理列表和详情的 `base_url` 字段。沿用已有路由，上次盘点各配置合计匹配 209/759 项。前端全量剩余 84 项失败。[测试报告](test-report.md)

阶段 0135 完成个人 Key 逐日用量在合成旧库迁入和备份恢复后的对账。路由范围沿用阶段 0134，仍有 550 项方法与路径待匹配。[迁移报告](migration-report.md)

阶段 0134 接入个人 API Key 的逐日用量明细。固定上游 759 项路由中默认匹配 205 项，各配置合计 209 项，剩余 550 项。盘点按 HTTP 方法和路径计数，页面、权限、开关和后台任务仍逐项验收。[测试报告](test-report.md)

阶段 0133 接入用户 API Key 的批量用量查询。固定上游 759 项路由中默认匹配 204 项，各配置合计 208 项，剩余 551 项。单把个人 Key 的逐日明细仍待接入。[测试报告](test-report.md)

阶段 0132 接入用户仪表盘统计和独立趋势接口，固定上游 759 项路由中默认匹配 203 项，各配置合计 207 项，剩余 552 项。用户用量模块中的批量 API Key 用量查询仍待接入。[测试报告](test-report.md)

阶段 0131 完成原用量页面日期筛选的桌面和手机 Docker 验收。前端全量剩余 89 项失败，路由匹配继续沿用阶段 0130 的 205/759 项。[测试记录](test-report.md)

阶段 0130 为已接入的用户会话面板路由执行每用户普通配额和重查询配额，管理员会话遵循豁免开关。可信代理地址解析、受限管理密钥的按 Key 计数及 MCP 传输额度仍待接入。路由盘点默认匹配 201/759，各配置合计 205/759。[测试报告](test-report.md)

阶段 0129 已接入历史面板限流配置迁入，并在恢复后的原页面核对五项设置。可信代理地址解析、认证主体和重查询的计数执行仍待接入。沿用阶段 0128 的路由盘点，各配置合计 205/759。[测试报告](test-report.md)

阶段 0128 接入面板 API 限流配置读写，以及公网直连来源访问公开设置和公告的共享限流。固定上游 759 项路由中，默认匹配 201 项，各配置合计 205 项，剩余 554 项。旧库限流配置迁入、可信代理配置、认证主体计数和其他公开模块继续列入验收范围。[测试记录](test-report.md)

阶段 0127 已接入旧公告和逐用户已读记录的候选库迁移。桌面候选和手机恢复库均已从原管理界面核对历史阅读时间。路由盘点沿用阶段 0126 的各配置合计 203/759；受限管理密钥和公共公告 IP 限流仍待接入。[测试报告](test-report.md) · [迁移记录](migration-report.md)

阶段 0126 接入管理员会话的公告阅读状态查询。各配置合计匹配 203/759 项路由，默认匹配 199 项。受限管理密钥的授权及精简响应、公告旧库迁移仍待接入。[测试报告](test-report.md)

阶段 0125 接入登录用户公告列表、未读筛选与标记已读。管理端逐用户阅读状态及旧库公告和已读记录的迁入仍待实施。固定上游共 759 项路由，默认匹配 198 项，各配置合计 202 项。[测试报告](test-report.md)

阶段 0124 接入公告部分更新。固定上游共 759 项路由，默认匹配 196 项，各配置合计 200 项。登录用户的定向公告、已读记录以及旧库公告迁入仍待实施。[测试报告](test-report.md)

阶段 0123 接入公告创建；编辑、登录用户接收定向公告、已读记录与历史迁入仍待接入。固定版 759 项路由中，默认匹配 195 项，各配置合计 199 项。[测试报告](test-report.md)

阶段 0122 修复公告弹窗及订阅进度测试的收集问题。两个文件的 16 项用例已纳入全量执行并通过；全量前端仍有 97 项失败。公告发布、编辑、已读记录和历史数据迁移继续按原范围推进。[测试报告](test-report.md)

阶段 0121 接入公告按 ID 查询及删除。发布、编辑、已读记录及旧公告迁入仍待接入。路由盘点默认匹配 194 项，各配置合计 198/759 项。[测试报告](test-report.md)

阶段 0120 接入公告管理列表和原页面预览。发布、编辑、删除、按 ID 查询、逐用户已读状态和历史数据迁入仍待接入。固定上游 759 项路由中，默认配置匹配 192 项，各配置合计匹配 196 项。[测试报告](test-report.md)

阶段 0119 接入原访客页面的公开公告查询。后续仍需实现登录后的定向公告和已读记录、管理页发布及编辑、历史公告迁入，并将公开设置与公开公告接入上游共用的匿名 IP 限流策略。[迁移记录](migration-report.md)

阶段 0118 接入仪表盘分时优惠，活动归组、筛选、个人额度和资格排序以固定版用户等级服务为准。路由盘点默认匹配 190 项，各配置合计 194/759 项。[测试报告](test-report.md)

阶段 0117 接入仪表盘本人消费等级，复用分组费率的消费窗口、档位与个人折扣额度计算。本次路由盘点默认匹配 189 项，各配置合计 193/759 项。[测试报告](test-report.md)

阶段 0116 修复两组前端验收用例的运行环境。全量前端未处理异常从 7 个降至 0 个，剩余 97 项断言或用例失败。风险控制后端仍需独立验收。[测试报告](test-report.md)

阶段 0115 修正用户分组弹窗的保存状态及关闭重开时旧请求的处理，保持原管理 API 的分组授权更新契约。[测试报告](test-report.md)

阶段 0114 接入数据库及部署环境中的 OIDC 公开开关与名称。管理页保存完整提供方配置、服务端授权、回调和身份写入仍待实施。[迁移记录](migration-report.md)

阶段 0113 接入原页面使用的绑定 Cookie，以及供 API 客户端取得 OIDC、微信、钉钉授权路径的独立接口。下一步仍需接入提供方配置、授权与回调、身份归属写入及读回。[页面清单](page-inventory.md)

阶段 0112 接入本人资料的头像与昵称来源提示，按固定上游提供方顺序、主身份及当前资料值推断。第三方绑定状态、绑定和解绑流程仍需分别实施。[页面清单](page-inventory.md)

阶段 0111 验证普通用户使用原登录页进入仪表盘并刷新读取本人资料，修正登录测试的 API 模拟路径。全部模块继续按固定上游验收。前端全量仍有 106 项失败、7 个运行错误。[测试报告](test-report.md)

阶段 0110 接入个人资料页的邮箱身份摘要，按所属用户返回绑定数量、展示邮箱、脱敏提示及可用的验证时间。OIDC、微信、钉钉身份摘要、来源标记和实际绑定操作仍待接入。[页面清单](page-inventory.md)

阶段 0109 将固定上游的历史头像加入用户迁移预检、候选库构建和逐字段对账。第三方身份摘要、显示名称及头像来源标签继续单列验收。[迁移报告](migration-report.md)

阶段 0108 接入本人头像的写入和读取。独立 SQLite 表保存内联图片或外部地址，个人资料的组合更新在同一事务内提交。固定上游 PostgreSQL 的历史头像、第三方身份摘要与头像来源仍待迁移及验收。[迁移报告](migration-report.md)

阶段 0107 接入已保存通知邮箱的启停、移除和原页面使用的本人资料读回。邮箱发码、验证与实际投递，以及资料中的头像和第三方身份摘要仍待实施。[页面清单](page-inventory.md)

阶段 0106 接入个人资料页保存余额提醒开关和个人阈值的操作。本人资料写入和读回共用一个事务。头像存储、第三方身份摘要、额外邮箱管理和邮件投递仍待接入。[页面检查](../scripts/check-balance-notice-settings.cjs)

阶段 0105 接入旧站余额提醒的三项全局设置，按固定上游读取语义构建候选库。运营设置页整组保存、个人偏好写入、邮箱验证和邮件投递仍待验收。[迁移记录](migration-report.md)

阶段 0104 接入站点余额提醒三个设置项的管理员读写及公开读取，使用原个人资料页验证显示开关和默认阈值。旧站 PostgreSQL 中这些设置的迁入、运营设置页整组保存、用户偏好写入及邮件投递仍待接入。[迁移记录](migration-report.md)

阶段 0103 补齐原个人资料页刷新所需的余额提醒字段。后续仍需接入站点级余额提醒设置、个人偏好写入及通知邮箱管理。[测试记录](test-report.md)

阶段 0101、0102 已在独立 SQLite 候选库验证迁入普通用户与双因素管理员的改密及备份恢复。统一管理审计的事件检索与旧数据迁移仍待实施。[迁移报告](migration-report.md)

阶段 0099 在旧站候选库迁移中接入使用说明。按固定上游保留发布状态、Markdown、正文行的 UTC 更新时间，以及缺少正文与显式空正文的区别。[迁移实现](../src/bin/easyapi-users/usage_guide.rs) · [页面清单](page-inventory.md)

阶段 0098 接入管理员设置中的 `frontend_url` 读写。单字段提交支持替换、显式清空及省略，更新后公开授权发现端点立即反映新值。原访问控制设置整组提交、邮件验证与重置链接发放仍待验收。[HTTP 契约](../tests/auth_http/mcp_grants.rs)

状态：实施中，尚不能切换生产。M0 已盘点源码。M1 已验证安装、密码与双因素登录、会话、JWT 管理权限、使用说明和本地快照恢复；邮件、其他身份方式、管理 Key、系统设置及审计未完成。M2 已验证个人 Key 面板管理和独立候选库的旧用户登录、余额、组权限与个人 Key 恢复；账号/代理 JSON 走独立导入。M3 已验证公开额度自查、Antigravity 三个只读接口、Anthropic `count_tokens`，以及回环模拟上游的非流式 Messages 和流式 Responses WS 文本计费、重启补账和用量明细。管理端可查看汇总、趋势、模型与分组、用户排行、周配额和实时 WS 连接数。WS 明确取消和掉线只在本文限定的文本路径通过；完整首页、其他协议、订阅计费和调度尚未验收。详见[迁移记录](migration-report.md)和[测试记录](test-report.md)。

基线：[AsukaCC/EasySub2api @ 385a740](https://github.com/AsukaCC/EasySub2api/tree/385a7400af04b522122bcf9343009d8519955719)。原系统为 Vue 前端、Go 后端、PostgreSQL 和 Redis。以[页面清单](page-inventory.md)定义用户可见范围，以[开发规范](../AGENTS.md)约束后续实现。阶段划分不等于删减功能。

**HTTP 范围核对（2026-11-22）。** 固定上游通过安装后服务器注册了 756 个方法与路径，独立安装向导注册了 4 个，两者共有 `GET /setup/status`，合计 759 个。在临时 SQLite 上组装 Rust 路由器，默认配置匹配 186 个，计入可选网关后匹配 190 个，569 个待接入。管理面前缀单列为 126/484，其中代理 14/14、订阅 14/14、用户 26/36、分组 15/27、账号 23/95。账号分母包含定时计划模块为账号注册的一个入口。可用 `python3 scripts/check-http-scope.py <固定上游检出> --missing` 列出每个待接入方法及原路径。[上游路由组装](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/server/router.go#L117) · [核对脚本](../scripts/check-http-scope.py)

阶段 0100 接入个人资料中的修改密码表单。在 SQLite 写事务内重新验证当前会话，再由身份变更触发器撤销该用户的会话。统一管理操作审计的事件检索和旧审计数据迁移仍待实施。[改密契约](../tests/auth_http/password.rs)

**MCP 授权服务器发现（阶段 0097）。** 客户端可读取授权页、注册、交换及撤销端点的位置和支持的授权方式。授权页按旧库前端地址、部署值、MCP 服务地址的顺序解析。客户端注册、同意授权、令牌交换、刷新和撤销以及 MCP 调用继续单列验收。[发现接口](../src/mcp_discovery.rs)

**MCP 受保护资源发现（阶段 0096）。** 客户端可在站点根路径及资源专用路径读取资源元数据。授权服务器元数据需要按原设置解析前端地址，后续仍须验收授权同意、令牌交换与实际管理调用。[Rust 路由](../src/mcp_discovery.rs)

**用户设置 → MCP → 连接地址（阶段 0095）。** 已接入 `GET /api/v1/user/mcp/config` 的登录校验、配置关闭与启用状态，使用原页面完成复制和重试。协议发现、OAuth 授权同意、令牌交换与实际管理调用仍待接入。[连接地址配置](../src/mcp_config.rs) · [页面验收](../scripts/check-mcp-config.cjs)

**用户设置 → MCP → 授权记录（阶段 0094）。** 支持原页面查询及撤销自己的授权。原 PostgreSQL 授权记录进入独立 SQLite 候选库，随用户快照按字段对账。连接地址、授权同意、授权码交换、访问令牌和刷新令牌、协议调用及审计事件继续单列验收。[页面实现](../frontend/src/views/user/MCPView.vue) · [Rust 接口](../src/user_directory/mcp_grants.rs)

**系统设置 → 访问控制 → 注册邮箱黑名单（阶段 0093）。** 原编辑器读取和替换名单后，可按新增邮箱或完整名单核对用户，管理员再确认批量禁用。名单保存、用户状态和权限复核均落在 SQLite。注册、发码接口使用黑名单的流程和旧 MCP 授权迁入另列验收。[原编辑器](../frontend/src/components/admin/settings/RegistrationEmailBlacklistEditor.vue) · [后端](../src/user_directory/email_blacklist.rs)

**用户管理 → API Keys → 管理分组（阶段 0092）。** 接入管理员 JWT 对 `PUT /api/v1/admin/api-keys/:id` 的访问。SQLite `0073` 分开保留主组和绑定顺序；单主组更新可以与原有顺序并存。多组写入校验目标及订阅资格，授予专属标准组权限。组合请求先完成限速用量重置，再重新检查授权并更新绑定。受限管理 Key 鉴权仍单列验收。[Rust 实现](../src/personal_keys/admin_groups.rs) · [固定版数据库对照](../scripts/legacy_proxy_edit_test.go)

**用户管理 → API Keys（阶段 0091）。** 从原行内菜单读取指定用户的个人 Key。管理员会话及合规确认在查询事务内复核。前端打开弹窗或切换目标用户时加载对应页，丢弃过期响应。管理 Key 鉴权、修改 Key 分组、多分组展示、最近使用 IP 和实际并发仍须分别接入。[读取入口](../src/personal_keys/mod.rs) · [权限与分页契约](../tests/auth_http/admin_user_keys.rs)

原弹窗的「管理分组 → 保存」向 `PUT /api/v1/admin/api-keys/:id` 提交有序的 `group_ids`。固定版先检查每个目标组的状态与订阅资格，随后取首组作主组，向持有人授予专属标准组访问权。空数组解除所有绑定。旧客户端另可提交单个 `group_id` 或请求重置 5 小时、1 天、7 天的限速用量。固定上游处理器 10 项测试通过；单组服务的 18 项用例在独立进程中有 14 项通过，另 4 项退出码为 2。下一阶段须以有效 UUID 对照真实持久层，覆盖分组顺序、显式解绑、授权、组合请求及失败后的数据状态。[原处理器](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/handler/admin/apikey_handler.go#L38) · [多分组服务](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/admin_group.go#L1256)

**账号管理 → 批量编辑倍率（阶段 0090）。** 账号选择和按筛选更新共用原批量接口。已接入精确到四位小数的存储、同步冲突和事务回滚。原文件导出、备份及恢复继续使用 SQLite 版本 `0072`。[倍率实现](../src/accounts/bulk_rate.rs) · [测试记录](test-report.md)

单看 `admin.go` 中的方法声明是 476 项，其中旧渠道监控和模板的 15 个入口位于固定版未调用的注册函数。实际安装后注册的是监控 V2；管理支付和受限管理 Key 还有其他文件注册的接口。原页面、开关及旧监控的可达性继续按各自契约验收。HTTP 计数只记录匹配模板及允许的方法，权限、字段、页面操作及后台任务分别跟踪。[上游监控注册调用](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/server/routes/admin.go#L117)

**账号管理 → 批量编辑调度字段（阶段 0089，SQLite `0072`）。** 并发、优先级、负载因子、状态与手动调度可一次提交。账号字段、周用量投影和批量调度通知一起提交；若请求含分组，继续使用已验收的逐账号重绑流程。普通账号按固定版存储有符号并发和优先级，启用防降级的账号收到非正并发时使用 16。读列表和详情沿用原负载因子字段的省略规则。后续继续接入批量倍率、代理、凭据和平台设置，并独立验证调度器如何使用负载因子。[Rust 写入](../src/accounts/scheduling_fields.rs) · [验收记录](test-report.md)

**账号管理 → 批量编辑 → 分组（阶段 0088）。** 沿用同一个批量更新 API。接受按 UUID 或筛选选出的账号、显式分组数组以及与调度开关的组合。目标非空时先验证所有组，随后提交账号字段，再逐个账号替换分组。每个账号的旧绑定、替换后的顺序和调度通知在同一写事务处理。清空绑定沿用原仓储的空数组分支。组不存在时整批拒绝，单账号重绑失败时返回该账号的失败项并继续其余账号。代理、并发、优先级、负载因子、倍率、状态、凭据和其他平台字段仍在批量编辑范围内。[原 Go 分组写入](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/repository/account_repo.go#L2123) · [Rust 分组写入](../src/accounts/bulk_groups.rs)

后续批量编辑的数值字段已在固定版 PostgreSQL 16 实测。普通账号可以存储负并发与负优先级，开启 `anti_degrade.enabled` 的账号把非正并发写为 16。已设置的正负载因子在批量提交 0 后保留原值，超过 10,000 的值会拒绝整次更新。历史 SQLite 账号表约束为非负并发及优先级，后续迁移须同时核对旧数据、合法边界、调度读取与备份恢复。[原服务与仓储对照](../scripts/legacy_proxy_edit_test.go)

**账号管理工具栏的批量启停调度（阶段 0087，SQLite `0071`）。** 已注册 `POST /api/v1/admin/accounts/bulk-update`，账号模块共注册固定版 94 个方法与路径中的 23 个。原页面的两个启停按钮提交显式 UUID 数组。服务端也接受按名称、平台、类型、状态、组和到期状态选择目标。权限复核、符合条件的账号更新、周配额展示数据更新和批量调度通知在同一个 SQLite 事务内提交。回执保留原始标识的顺序与出现次数。混合提交其他批量编辑字段时会报错，避免只写入其中的调度开关。代理、分组、倍率、凭据、平台专属编辑、隐私及订阅档位筛选和受限管理 Key 继续单列验收。[原工具栏](../frontend/src/components/admin/account/AccountBulkActionsBar.vue) · [Rust 实现](../src/accounts/bulk_update.rs) · [验收记录](test-report.md)

**单条与批量删除上游账号（阶段 0086，SQLite `0071`）。** 接入 `DELETE /api/v1/admin/accounts/:id` 与 `POST /api/v1/admin/accounts/batch-delete`，账号管理的 94 个方法与路径中已注册 22 个。单删接受原路径 UUID 写法，重复删除成功。批删先按原字符串剔除空值、排序并去重，检查整组 UUID，再按选中的母账号归并影子，排序返回成功 ID、失败 ID 及错误。合法的非标准 UUID 写法在批量预查时按原字符串匹配，未匹配项计入失败。空结果数组保留为 `[]`。[Rust 删除服务](../src/accounts/archive.rs) · [原处理器](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/handler/admin/account_handler.go#L1558)

SQLite 在一个写事务内复核管理员会话、权限和合规确认，归档母账号及其直接 Spark 影子，清理分组与定时测试计划及结果，并记录各账号的原分组。固定 Go 服务先单独删除影子，再删除母账号，仓储在提交后尝试写调度通知。Rust 将这组操作一起提交，任一环节失败均可重试。批次中的其他母账号各自提交。已发出的调用继续按其原账号 UUID 结算。定时计划的创建、执行、历史迁入和调度通知消费仍须独立验收。[上游服务](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/admin_account.go#L1314) · [迁移记录](migration-report.md)

下一项沿用账号工具栏的「启用调度／停用调度」和「批量编辑」。它们共用 `POST /api/v1/admin/accounts/bulk-update`。显式勾选、按筛选选择全部、代理字段缺失或显式清空、逐账号分组结果，以及平台专属字段各有契约。固定 Go 服务相关的 21 个顶层用例实跑 19 个通过。两项失败分别是原测试用两位数字作分组 UUID，以及混合渠道冲突用例预期报错但服务返回成功。后续使用真实 UUID 和实际分组状态验证这些路径。[原客户端](../frontend/src/api/admin/accounts.ts) · [上游批量更新测试](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/admin_service_bulk_update_test.go)

**批量重置账号状态（阶段 0085，SQLite `0070`）。** 已接入 `POST /api/v1/admin/accounts/batch-clear-error`。每个有效标识独立事务提交，事务内复查管理员会话与合规确认。重复标识按原输入次数计数，失败项保留输入中的标识，全部成功时 `errors` 为 null。SQLite 每个批次依次执行单账号写入，固定 Go 服务每批最多并发处理十项。已完成前一项后发生角色或合规变更，后续写入即停止。账号调度事件继续按标准 UUID 去重。[批量处理](../src/accounts/batch_reset.rs) · [共用恢复事务](../src/accounts/recovery.rs) · [固定版处理器](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/handler/admin/account_handler.go#L1693)

固定版账号仓储的 `SetError` 会同时设置 `status=error` 和 `schedulable=false`。阶段 0084 的 Rust 实现只写了前者，现已修正。直连 Anthropic API Key 还接入固定版的三类永久 400 判据，即组织停用、余额耗尽和需要身份验证。新错误只保存分类摘要，普通参数错误保留原账号状态。OAuth 令牌缓存失效、其他平台的错误处理、受限管理 Key 和后台调度消费仍待各自验证。[上游仓储](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/repository/account_repo.go#L1668) · [错误分类及写回](../src/accounts/temp_rules.rs)

0085 为单条与批量删除建立了上游对照。固定 Go 处理器的三个原测试已验证批量结果按标识排序、选中母账号及影子时只提交母账号、剔除重复和空标识后为空则返回 400。在临时 PG16 调用原删除服务，已实测母账号和 Spark 影子软删除、各自的分组和定时测试计划及结果清理、带原分组信息的调度通知，以及未选账号隔离。单删不存在的合法 UUID 仍返回成功，批量预查中的非法 UUID 会使整次预查失败。对应的 Rust 契约与本地 Docker 结果列于阶段 0086。[固定版批量用例](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/handler/admin/account_handler_batch_delete_test.go) · [固定版删除仓储](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/repository/account_repo.go#L1012)

**代理到期与账号恢复（阶段 0082，SQLite `0069`）。** Rust 在启动时和之后每分钟独立扫描，使用到期索引查找候选。每条代理在自己的事务内复核状态、期限和备用配置；事务内遇到停用或已到期的备用节点则继续沿链查找。直连会清空当前绑定，配置为保留、环路、归档或找不到目标时维持现有绑定。记录首次来源、更新受影响的账号观测及暂存调度通知与改投同时提交。手动恢复的事务包含有效 Spark 影子的代理同步。调度事件消费、经备用代理的实际模型请求、受限管理 Key 以及 Spark 影子创建仍在全量验收清单内。[Rust 后台任务](../src/accounts/proxy_fallback.rs) · [原恢复服务](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/admin_account.go#L1379-L1390)

有两处故障处理采用 SQLite 事务加强一致性。固定 Go 扫描遇到仓储错误会提前返回，改投后的汇总通知失败时仅记日志；Rust 遇到某条代理的错误会回滚该条、继续处理其余候选，已提交的通知可在重启后补发。手动恢复时，Rust 将母账号、有效 Spark 影子及通知放在同一事务，避免影子写入失败后母账号已经失去来源而无法重试。[固定版扫描](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/repository/proxy_repo.go#L632-L695) · [Rust 恢复](../src/accounts/proxy_fallback.rs)

按固定版 `registerAccountRoutes` 核对，`/api/v1/admin/accounts` 下有 94 组方法和路径。阶段 0085 的 Rust 服务已注册 20 组，其中 8 组用于管理员用量列表、筛选与图表，6 组用于账号列表、详情、文件导入、文件导出、切回原代理和行内调度开关，5 组用于单账号异常查询及清理，1 组用于批量重置状态。其余 74 组继续保留在重构范围。端点内的权限、筛选、运行时字段和页面操作各自验收。[固定版路由](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/server/routes/admin.go#L389) · [账号路由](../src/accounts/mod.rs)

**账号行内调度（阶段 0083）。** `POST /api/v1/admin/accounts/:id/schedulable` 沿用原 UI 和账号详情响应。SQLite 事务内复核管理员权限和合规状态，更新指定 UUID 的开关、更新时间、依赖该时间的周额度投影，并记录一次账号变化。固定 Go 会记录通知写入错误并继续。Rust 在通知失败时返回 503 并回滚开关。固定版先尝试登记变更再读取账号，Rust 在缺失或归档账号返回 404 时也回滚通知。原生网关按持久化开关选择新请求。调度事件消费、受限管理 Key、其余网关协议和勾选多条后的批量更新继续单列。[Rust 写入](../src/accounts/schedulable.rs) · [固定 Go 仓储](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/repository/account_repo.go#L2824)

**单账号异常状态恢复（阶段 0084，SQLite `0070`）。** 已接入临时禁调的 GET 和 DELETE，以及 `recover-state`、`clear-rate-limit`、`clear-error` 三个 POST。按动作分别清理指定 UUID 的错误、账号与模型限流、过载或临时禁调。统一恢复在健康账号上可重复执行。直连 Anthropic API Key 的 token 计数和非流式 Messages 已接入账号规则，模型别名按实际发送的模型匹配。新触发规则仅保存 HTTP 错误摘要。其他原生错误分支、OAuth 刷新、调度事件消费、其他平台的规则和连续错误累计仍待实施。[恢复事务](../src/accounts/recovery.rs) · [规则实现](../src/accounts/temp_rules.rs) · [固定版恢复服务](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/ratelimit_service.go#L1630)

阶段 0083 遗漏了固定上游调度通知的未读去重。自 `0070` 起，同一账号已有待处理的单账号变更通知时，后续操作复用该条通知。旧的通知行原样保留。完整消费者读事件、释放去重键并同步缓存的流程继续单列。[增量迁移](../migrations/0070_pending_scheduler_change.sql) · [固定版调度队列](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/repository/scheduler_outbox_repo.go)

**代理质量检测（阶段 0081）。** 已接入 `POST /api/v1/admin/proxies/:id/quality-check`，固定版代理管理的 14 组 HTTP 方法与路径均已注册。原报告与列表各自使用对应的字段，普通连接测试保留最近一次质量评分。质量检测沿用两次管理员权限复核、全局探测并发上限和编辑后的端点校验。代理到期及账号恢复的后续进展见阶段 0082。调度通知消费与受限管理 Key 权限范围仍待验收。慢建连和多次重定向下的响应头计时差异另列为质量检测兼容项，见测试报告。[固定版路由](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/server/routes/admin.go#L573-L590) · [Rust 实现](../src/proxies/quality.rs) · [到期任务](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/proxy_expiry_service.go)

阶段 0081 制定的后台验收流程为代理到期切换。固定版服务启动后立即扫描，随后每分钟检查。按每条代理的事务核对标记过期、转至备用代理或直连、保留首次来源代理、备用链无解以及账号观测失效。通过原代理列表和关联账号弹窗确认结果，并在重启后复核绑定及实际变更账号的调度事件。[固定版持久层](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/repository/proxy_repo.go#L632-L805)

**文件导入后探测（阶段 0080）。** 两个既有导入接口都在 SQLite 写事务内复核管理员会话与合规确认。提交成功后，新建代理在有并发上限的队列执行探测。代理文件的复用项按输入顺序逐条重读 UUID，同一 UUID 可出现多次；账号文件只为实际新建的代理派发。网络等待期间没有持有数据库事务。探测使用进程内队列，强停可能中断在途工作，管理员可通过原测试连接按钮重新测量。代理方法与路径已注册 13/14，剩余的质量检测接口以及代理到期切换、受限管理 Key 等分别列入后续验收。[Rust 导入调度](../src/proxies/latency.rs) · [固定上游代理导入](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/handler/admin/proxy_data.go) · [固定上游账号导入](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/handler/admin/account_data.go)

下一项代理页面验收为 `POST /api/v1/admin/proxies/:id/quality-check`。行内操作打开单条报告，工具栏批量操作汇总各状态数量。需核对基础连接失败时提前结束、逐目标结果与分数等级、列表回显、勾选及筛选跨页范围，并用本地响应夹具验证超时、取消、权限和端点在途修改。[固定版服务](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/admin_proxy.go#L261-L351) · [原页面](../frontend/src/views/admin/ProxiesView.vue)

**手动测试代理（阶段 0079，SQLite `0068`）。** 接入 `POST /api/v1/admin/proxies/:id/test`。固定版 14 个代理方法与路径组合已注册 13 个，剩余接口为质量检测。手动测试和创建后的后台探测共用传输逻辑。网络请求在 SQLite 事务外执行；结果按实际探测的端点写回。固定上游的代理文件导入还会给新建项安排探测，给复用项安排重新测试。固定版账号文件导入也会对新增代理调用创建服务。后续将分别核对两个导入入口的新增、复用、失败和回滚，并验证探测只在事务提交后开始。 [固定版手动测试](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/admin_proxy.go#L215-L259) · [导入行为用例](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/handler/admin/proxy_data_handler_test.go#L217)

**代理批量添加（阶段 0078）。** 已接入 `POST /api/v1/admin/proxies/batch`。固定版代理的 14 个方法与路径组合已注册 12 个，余下手动连通性测试、质量检测。后台创建探测、手动测试、质量检测仍分别验收。批量接口先解码完整请求，再逐项复核管理员权限并在一个写事务内查重与创建。未归档行按主机、端口、用户名和口令判重，包括停用项。同地址的不同协议算重复，已归档行允许重新创建。 [上游处理器](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/handler/admin/proxy_handler.go#L352-L401) · [Rust 实现](../src/proxies/batch_create.rs)

**订阅（`0057` 至阶段 0070）**：已接回本人读取、用卡、手动激活和后台自然到期。管理员订阅页已接入列表、筛选、详情、单条撤销／恢复、直接重置周限额、手工发卡、单条期限调整及单条／批量分配；另保留无页面按钮的通用额度重置 API。已有订阅的四种批量调整、用户进度及摘要、管理员单条进度已接入，实测范围见[测试报告](test-report.md)。受限管理 Key、强制幂等策略和邮件提醒仍须验收，不能据此精简原菜单、控件或开关。

**进度与摘要（阶段 0070，无新增迁移）。** 对照固定版注册 `GET /api/v1/subscriptions/progress`、`GET /api/v1/subscriptions/summary`、`GET /api/v1/admin/subscriptions/:id/progress`。同一读事务中区分原始用量与列表展示用量：进度使用原始值，摘要按展示归零后的月用量作定点求和。未初始化或未设正额度的窗口不出现在进度里。普通用户没有 `/:id/progress` 路由。

**导入后核对代理关联（阶段 0071）。** 已接入代理页「关联账号」弹窗的 `GET /api/v1/admin/proxies/:id/accounts`。引用关系从账号表按代理 ID 读取，备注从各自的加密记录提取；只输出上游约定的四个必有字段及可选备注，不输出凭据、代理口令或绑定键。仍需分别实现代理管理里的新增、编辑、删除、质量检测等入口；不改原菜单。

**代理管理（阶段 0077）。** 固定版 14 个方法与路径已注册 **11 个**。原“标准添加”已支持显式重复、按请求重放和后台延迟探测。单条创建、归档、再导入以 UUID 区分记录。带计数的列表提供探测结果，详情和备份沿用各自的字段。后续三个接口为批量创建、手动连通性测试和质量检测。批量创建须按主机、端口、用户名和口令跨协议判重，逐项提交并报告创建和跳过数量。受限管理 Key、代理到期切换、调度通知消费及全站其他模块仍在范围内。[创建实现](../src/proxies/create.rs) · [原路由](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/server/routes/admin.go#L576-L590)

批量创建的下一组契约还需区分页面和直接 API。原页面会先排除错误端口、未知协议和本次粘贴的重复项。固定 Gin 处理器只在顶层 `proxies` 切片上声明 `required,min=1`，没有逐项 `dive`。实际用原处理器和测试存储确认，未知协议与端口零仍传到了服务层。固定 PG16 对照已实际保存该组合，空主机则被拒绝。SQLite 当前的协议和端口约束会拒绝该组合，批量接口需处理并验证这个契约差异。[PG 对照用例](../scripts/legacy_proxy_edit_test.go)[原表单](../frontend/src/views/admin/ProxiesView.vue) · [固定版请求绑定](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/handler/admin/proxy_handler.go#L336-L395)

**代理模块进度（阶段 0076）。** 单条和批量删除接入后，已注册固定版 14 个代理方法与路径中的 **10 个**。删除前在写事务内复核管理员身份和合规确认，并检查未归档的直接关联账号。批量按输入顺序独立提交，单项存储错误保留其他项的结果。剩余四项为单条创建、批量创建、连通性测试和质量检测；受限管理 Key、到期切换及调度通知消费继续单独验收。[删除实现](../src/proxies/archive.rs) · [固定版服务](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/admin_proxy.go#L161-L203)

待接入的创建操作有两种判重规则。单条创建按 `admin.proxies.create` 确认键重放，显式新建允许不同 UUID 共用端点。原批量创建则按未归档代理的主机、端口、用户名和口令检查重复，跨协议也会跳过，按创建与跳过数量返回。原文件导入另有自己的引用处理规则。两种创建均要验证后台延迟探测，以及在原列表读取结果。[批量创建处理器](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/handler/admin/proxy_handler.go#L352-L401) · [原仓库判重查询](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/repository/proxy_repo.go#L453-L470)

**代理模块进度（阶段 0075）。** 固定上游的 14 个方法与路径组合中，Rust 已注册 8 个：分页列表、启用候选、单条详情、单条编辑、关联账号、单条统计、文件导入和文件导出。统计按 UUID 读取当前账号状态，历史用量中没有代理 UUID 的指标继续返回 `null`。剩余 6 项是单条创建、单条删除、批量创建、批量删除、连通性测试和质量检测。受限管理 Key、调度通知消费、探测写回和到期切换任务继续单独验收；保留原页面与全部选择项。[原版统计实现](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/admin_stats.go#L87-L116)

0075 制定的原页面写入验收分两条流程。创建窗需验证主备与到期字段、`admin.proxies.create` 幂等回执和创建后的异步延迟探测，重试应能取回原 UUID。删除窗需验证取消、仍有直接关联账号时拒绝、上游软删除、按 UUID 隔离历史绑定，以及混合批量删除逐项返回结果。探测使用受控测试端点，创建或删除分别对照升级前备份恢复。[创建和删除处理器](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/handler/admin/proxy_handler.go) · [上游代理实体](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/ent/schema/proxy.go)

**代理详情与编辑（阶段 0074，SQLite `0065`）。** 加上按 UUID 的 GET 和 PUT，Rust 已接入固定上游代理路由中的 7/14 项。按原编辑窗合并字段，保留未提交的口令和到期日，支持显式移除备用代理。直接绑定账号的探测快照、额度展示所用数据和持久通知在代理写事务中一起更新。仍需验收后台通知消费、探测结果的条件写回、受限管理 Key，以及单条统计、创建、删除、连通性测试、质量检测、批量创建和批量删除。[固定版本的代理服务](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/admin_proxy.go)

**代理管理的备份导出（阶段 0073，无新增迁移）。** 已接入独立的 `GET /api/v1/admin/proxies/data`，复用账号导出所用的管理员会话校验、二次认证和代理凭据封装。账号包与代理包沿用各自的入口和数据范围。参数解析沿用固定版行为。有效选中 ID 优先，纯空 ID 走筛选分支，无关参数被忽略，非法 ID 返回 400。与现有导入限额配对，超过上限时返回 413。备用代理在旧格式中的恢复边界见[迁移报告](migration-report.md)。

固定上游在代理管理路由组注册了 14 个方法与路径组合。到阶段 0073，Rust 已注册其中 5 个，即列表、启用候选、关联账号、文件导入和文件导出。仍须接入单条详情与统计、创建／修改／删除、连通性测试、质量检测、批量创建及批量删除。已注册项的受限管理 Key 权限和后台副作用继续单列验收。后续接入原编辑表单时，分别验证清空到期日、保留未改的密码、修改备用代理，以及地址或凭据变化时关联账号的探测缓存失效。[上游代理路由表](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/server/routes/admin.go#L573-L592)

**账号表单选择代理（阶段 0072，无新增迁移）。** 原账号页读取 `GET /api/v1/admin/proxies/all`，不带计数；代理页配置备用代理时读取同一路径的 `with_count=true` 版本，按创建时间倒序提供直接关联的账号数。二者都不分页，只选数据库状态为启用的代理，不按到期日另行筛除。已接入管理员会话，不借此开放受限管理 Key。取消选择不会写入；提交账号或代理变更另行验收。

**下一项：代理管理的独立备份导出。** 按固定版 `GET /api/v1/admin/proxies/data` 核对按勾选与按筛选两种范围，旧格式的 `accounts` 必须为空。先验证二次认证及失败不泄露，再在原弹窗验证下载、独立卷重新导入和引用范围。不能用账号包的附带代理导出或选择器 GET 替代这项验收。

**已有订阅批量操作（阶段 0069，数据库 `0064`）。** `POST /api/v1/admin/subscriptions/bulk-action` 对原始 1 至 100 个 ID 验证，按去除首尾空白后的首次出现顺序执行。原弹窗在发送前先排序去重；直接 HTTP 不重排。调整期限、重置所选窗口、撤销、恢复复用单项事务规则。本地按项将变更与回执一起提交，重试只补未提交项；仅已确认合规的管理员 JWT 和来源核实的库在本阶段范围内。无键请求断线后仍执行，但不能自动去重。

支付模块沿用原版流程，分开验收：`0044` 接入管理员订单列表、详情和审计；`0045` 读取同源旧站支付配置，管理员入口与用户可见性分开验证。`0047` 接入管理员归档已取消订单；`0048` 验证用户查看本人订单、读取退款资格、归档本人已取消订单；`0050` 接入仅限离线、无渠道付款证据的待支付订单取消，以及库存／钱包释放事务。配置写入、渠道管理、真实渠道查单、付款通知、迟到回调、履约重试和退款仍须分别验收。见[测试记录](test-report.md)。

**管理操作的共用前提（`0046`）：** 管理员须本人确认合规。检查放在身份与角色验证之后，包含支付管理路由；新安装、旧库升级和新建候选均不生成确认记录。此检查不代替敏感导出的二次验证、操作审计或订单状态校验。

**管理员订单归档（`0047`）：** `DELETE /api/v1/admin/payment/orders/:id` 在 SQLite 写事务内复查管理员会话、可见性、订单状态及同源库存和冻结记录。一条唯一归档记录同时隐藏原单并形成审计，失败时两者均不发生。只验收离线候选中的管理操作，不调用渠道，不代表旧站和新站可同时收单。

**离线待支付订单取消（`0050`）：** `POST /api/v1/payment/orders/:id/cancel` 与 `POST /api/v1/admin/payment/orders/:id/cancel` 共用取消核心，但分别校验用户本人归属和管理员权限。只有 `PENDING` 且付款类型、交易号为空，并且来源库存／冻结快照可逐项核对时才写入取消事件；库存释放、钱包解冻、赠金分摊恢复、释放流水和审计在一个 `BEGIN IMMEDIATE` 事务内提交。付款或完成证据、渠道字段非空、库存／冻结异常或写入失败均不视为取消成功。该项不实现支付渠道查单、通知回调或退款。

**订阅管理：发放重置卡（阶段 0064）。** 已接入原勾选栏与弹窗。每条订阅独立提交卡和结果；可重复读取的请求回执与不随回执过期而删除的原卡分开保存。迁入站点须另核对发卡确认记录；权限、重试、混合批次和恢复的实测范围见[测试报告](test-report.md)。发卡不包含续期。

**单条调整期限（阶段 0065）：** 已接入 `POST /api/v1/admin/subscriptions/:id/extend`，接收 −36500 至 36500 之间的非零整数 `days`。未到期项按配置时区从原截止时刻加减日历日，已到期项从现在延长，不能再缩短；上限为 2099-12-31 23:59:59 UTC。期限、状态、同用户同平台待激活项的预计时间以及带键请求的回执在同一事务内提交。原页面的本地预判与直接 API 分开验证。

**管理员单条通用额度重置（阶段 0066，无新增迁移）：** 已接入 `POST /api/v1/admin/subscriptions/:id/reset-quota`，至少选择日、周、月之一；缺失布尔字段按 `false` 处理。日窗口取站点时区当天零点，周/月窗口取重置时刻，仅更新选定窗口。写入响应返回更新后的订阅字段，不查询卡账本；实际卡数从详情 GET 读取。过期但未撤销的订阅仍按固定版可重置，已撤销项返回 404。该接口不使用幂等键；[原订阅页](../frontend/src/views/admin/SubscriptionsView.vue)的行内确认仍调用 `resetWeekly`，不新增按钮。

**管理员手工分配单条订阅（阶段 0067，无新增迁移）。** 原弹窗选择一名用户、订阅组和 1–36500 天，提交 `POST /api/v1/admin/subscriptions/assign`；直接 API 省略天数或传非正整数时取 30 天，超过 36500 在 HTTP 层拒绝。

- 无同平台阻塞项时直接开通，不发重置卡，不造已激活的历史待项。有仍有效的活跃或暂停订阅时，按最晚到期的阻塞项排队；若此时已有同平台待项，则报告冲突，不重复排队。
- 原单条分配无幂等键，不自动重试。`active` 返回订阅；`pending` 返回待项。管理员会话响应对嵌套用户与分组执行显式公开字段白名单；不直接序列化旧服务的身份和内部配置对象。受限管理 Key 仍单独验收。见[迁移报告](migration-report.md)及[测试记录](test-report.md)。

**管理员批量分配订阅（阶段 0068，无新增迁移）。** 原弹窗切换批量模式后调用 `POST /api/v1/admin/subscriptions/bulk-assign`。按出现顺序逐用户独立提交；同一 ID 不去重，汇总按出现次数计算，`statuses` 用原 ID 做键、保留最后一次状态。直接开通或重新开通旧项计入 `created_count`，排队只计入成功数，`reused_count` 为 0。待项标记 `admin_bulk_assignment`，不发卡。不能把未知结果当失败自动重试。对应证据与尚未验证的范围见[测试记录](test-report.md)。

**后续订阅验收。** 后续仍需单独验收受限管理 Key、强制请求键配置、长时间锁争用和邮件提醒；这些未完成项不能通过隐藏按钮或精简菜单处理。

## 1. 架构决策：先面向单机自托管

建议 Rust + Tokio + Axum 提供 HTTP/SSE，Serde 显式定义兼容 DTO，SQLx 管理 SQLite 连接与版本化 SQL 迁移。先交付单二进制、一个本机持久数据卷；默认不要求安装 PostgreSQL 或 Redis。前端沿用固定版本 Vue 源码及锁文件，不重新设计页面。先验证旧前端不改动能否通过 Rust 接口工作，再决定是否调整个别控件。

| 方案 | 对本项目的取舍 |
|---|---|
| **SQLite + WAL（默认）** | 用户、分组、代理、余额和用量需要关联查询、事务和索引；单机无需数据库服务。WAL 允许读写并行，但同时只有一个写事务，不能部署在多台机器共用的网络文件系统上。见 [SQLite 官方说明](https://sqlite.org/wal.html)。 |
| PostgreSQL | 保留为未来多实例或持续高并发写入选项。首版只在离线用户迁移工具中读取旧 PostgreSQL，不维护双写。 |
| 嵌入式 KV | 部署也轻，但分页筛选、唯一性、关联和对账都要自行维护；本项目不优先。 |

读请求用小型连接池，写事务限时、排队并施加背压；按实际查询为用户/时间、账号/时间和活动邮箱建索引。非关键指标可汇总批写，扣费和配额不可降级成可丢的异步消息。用 WAL checkpoint、备份 API 和恢复演练验证运维流程，不直接复制正在写的主库文件。Redis 原承担的功能逐项分类：短期缓存/单机并发许可可在内存；一次性兑换、撤销、幂等键、账务、必须恢复的任务进度落库。

性能不是选型的既定结论。M0 先采集原部署 CPU/RSS、数据库体积、代表性请求量和 p95；M3 在相同硬件与合成数据上比较分页、账号选择、用量写入和并发扣款，记录吞吐、p95/p99、锁等待、队列深度、WAL 增长。放行前由维护者按实际峰值冻结目标；要求无丢账、无重复扣费、无未处理锁错误。超过预算先查执行计划与事务长度；仍不达标或必须多机写入时，重开数据库选型，不以放松持久性换分数。

## 2. 两条独立的数据迁移路径

**平台身份、分组与个人 Key（`0015`，未切流）：** `stage-identities` 暂存第三方身份及渠道归属。`check-keys`、`stage-keys`、`rehearse-keys` 分别完成只读预检、加密暂存和私有内存面板演练。新增的 `build-candidate` 将同一批用户、期初余额、组权限和个人 Key 写入独立的可重启面板库；不覆盖待迁库，不自动启动服务。[迁移报告](migration-report.md)区分候选库已迁入的字段和仍未接入的旧站策略。全量模块仍在范围内。

**个人 API Key 验收范围。** 来源是固定版 `public.api_keys`，不是管理密钥表，也不是账号管理的 JSON 文件。原 Vue `/keys` 不增加迁移按钮。下表为完整放行条件；面板候选库的验证记录见[测试报告](test-report.md)，不能替代网关或生产切换验收。

| 核对项 | 通过条件 |
|---|---|
| 归属与分组 | 用源 UUID 核对 Key、用户与组。除 `group_id` 外读取旧库兼容列 `group_ids`（上游迁移 `071`、`api_key_repo.go`）；不因只读 Ent 模型漏掉数组。多组、相互矛盾或找不到归属的记录不得静默改为默认组；分别测试无组、单组和无法无损映射的情况。 |
| 状态与凭据 | 保留原 UUID、状态、绝对过期时间和软删除；同邮箱不同 UUID 不能看到对方的 Key。不重签、不顺带启用。有效凭据只进加密字段与带密钥的查询摘要，不入日志或报告。软删除记录不生成可用凭据；相同源记录重跑零新增，改属或凭据冲突不得覆盖。 |
| 额度与限制 | 按十进制对账累计额度和已用量，并逐项验证 5 小时、1 天、7 天的限额、已用量和窗口起点。区分原始计量值与过期窗口在页面显示的零；保留 IP 白名单和黑名单，非法规则不得被丢弃后放行。 |
| 页面与网关分开验收 | 从旧库保留可空的 `last_used_at`，不能把已有记录显示为从未使用。用不同用户在原 `/keys` 检查列表、详情、状态和额度；另在网关验证停用、过期、超额及无权分组的 Key 无法消费。面板测试不能替代网关测试。 |

**候选库验收标准：** 在新的受控目录生成可重启的数据库，拒绝覆盖既有目标，不放宽内存演练对磁盘库的保护。整批对账成功才发布文件；指定目标路径不得出现半成品。重启后安装入口须保持关闭，不得自动增设管理员或恢复旧站会话。用旧密码、原验证器和不同角色核对用户、五项余额、授权、订阅与 Key；再验证备份恢复。该测试不写旧 PG、待迁 SQLite 或开发卷。

**普通网关准入首批（`0017`）：** 专用 Antigravity 用量与目录 GET 已区别于公开自查端点，检查 Key 状态、有效期、累计额度、钱包或本人订阅。需要窗口维护时，释放只读快照，在写事务中重新鉴权、维护和回读。不按浏览器时区计算日额度。此处通过是请求能继续进入处理程序，不等于可以上送或已经计费；余额预留、实际协议请求的并发与专属限流、流水和幂等扣费仍是 M3 放行条件。

**下一步：隔离网关消费验收。** `0016` 已验证 `GET /v1/usage` 的基础身份核对及无组策略。不要把该路由允许过期、耗尽的查询规则复用为消费授权。先对照固定 Go 版的 `api_key_auth.go`、`api_key_auth_google.go` 和各自路由，为消费请求核对停用、归档、到期、额度耗尽、IP 与分组限制；用模拟上游统计实际调用次数，拒绝的请求不得上送或扣款。随后对照 `usage_billing_repo.go`，验证成功、重复、失败和进程重启四条路径；核对余额、Key 窗口、用量流水和幂等记录。另行验收历史图表、可信反代配置和各协议差异。

### A. 平台用户：从旧库迁移，不从账号备份推断

依据：[用户 schema](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/ent/schema/user.go)、[用户管理路由](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/server/routes/admin.go)。在该基线用户管理页与对应路由中未发现与账号备份等价的用户文件导入导出。**默认输入选定为旧 PostgreSQL 一致性快照**（可从备份恢复到隔离实例，以只读账号连接）。不让 Web 上传或执行任意 SQL，也不把管理列表响应当作可恢复密码的备份。若实际使用的是历史 CSV/JSON，先取得脱敏样本与来源版本，单独建适配器和契约测试。

| 数据 | 映射与冲突规则 | 验收 |
|---|---|---|
| 用户身份与资料 | 保留字符串 UUID、邮箱、用户名、备注、注册来源、角色、状态、创建/修改/活动/软删时间；只读识别源版本，拒绝猜测旧数字 ID。同 ID 不同人或有效邮箱冲突隔离，归档用户不占活动邮箱。管理员角色须在预检中单列确认。 | 总数按角色/状态/归档对齐；同邮箱软删除后重用不串号。 |
| 登录与安全 | 原 bcrypt 哈希按原字节导入，首次登录验证后才可升级算法。第三方身份按提供方和外部身份标识关联，不按邮箱猜测。TOTP 由受控离线流程验证旧密钥并重新加密；缺材料时阻止该用户切换，走已核验恢复流程，不静默关闭 MFA。会话不迁，切换后重新登录。 | 合成样本覆盖原密码、禁用用户、第三方身份和已开启 MFA 的用户。 |
| 钱包与限制 | 逐项迁移 `recharge_balance`、`bonus_balance`、`frozen_recharge_balance`、`frozen_bonus_balance`、`total_recharged`、并发/RPM、余额通知配置。原 `decimal(20,8)` 不能全域装进乘以 10⁸ 的 SQLite i64；离线精确解析，选用定标十进制串 + Rust 精确运算，或经业务范围证明再用整数，溢出拒绝，不做 REAL 转换。 | 每个用户每个桶及全库汇总逐位对账，覆盖小数、高值、冻结余额。导入快照不再次生成充值收入。 |
| 关联记录 | 先迁组、用户，再迁允许组、认证身份、自定义属性/配额；逐表决定 API Key、订阅、余额流水、历史用量、订单和返利是否迁入或保留在只读历史库。快照与历史流水分开，不能重放旧流水形成新余额。未确认的数据集列入报告，依赖它的功能不得切换。 | 按源 ID 对照，新库外键无孤儿；业务方确认历史可查询范围、旧 Key 续用或轮换方案。 |

运维 CLI 的用法见 [README](../README.md)。`stage` 仅做身份加密暂存；`prepare-wallets` 写待迁钱包。`rehearse-login` 将已逐户核对的五项金额复制到隔离内存库，登录使用同一套 Rust HTTP 处理器，但不签发可在正式实例使用的会话。生产钱包的所有权转交、账务对账和永久激活仍待验收。

### B. 上游账号：直接兼容“账号管理 → 数据导入”

依据：[Go 数据包实现](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/handler/admin/account_data.go)、[原前端导入弹窗](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/frontend/src/components/admin/account/ImportDataModal.vue)。文件是数据包本身，**不是 HTTP 请求外壳**。

| 兼容点 | Rust 实现和验证要求 |
|---|---|
| 文件头 | `type` 接受 `easysub2api-data`、`sub2api-data`、`sub2api-bundle` 及空/缺省；`version` 接受 `1`、`0` 或缺省。当前 Go 导出可以不带这两项。`proxies` 和 `accounts` 必须是数组，允许空数组；保留 `exported_at`，`skipped_shadows` 只作提示。未知版本拒绝，不试写。 |
| 代理 | 保留 `proxy_key`、名称、协议、主机、端口、认证、状态、到期、备用代理名、回退模式和预警天数。先解析代理与复用键，再关联账号；重名、缺失及前向备用引用均留测试。复用键可能包含口令，不显示原文。 |
| 账号 | `name/platform/type/credentials`、可选 `notes/extra/proxy_key`、并发、优先级、倍率、Unix 秒过期时间和到期自动暂停。凭据/扩展中的平台特有 JSON 结构不得被 DTO 裁掉；校验非空凭据、非负数、类型 `oauth/setup-token/apikey/upstream`。原文件不含账号主键、完整组关系或影子账号调度配置，不承诺恢复这些数据。 |
| UI 与 HTTP | 原界面按选中 ID 或当前筛选导出，可选择是否带代理；保留 `GET /api/v1/admin/accounts/data` 的敏感导出 step-up。导入弹窗逐个校验多个文件，再合并发送 `POST /api/v1/admin/accounts/data`，正文为 `{data, skip_default_group_bind}`，界面传 `true`，后端缺省也为 `true`。保留 `proxy_created/reused/failed` 和 `account_created/failed` 对应的五个原字段及 `errors[]`；按行失败仍可查看成功项。 |
| 幂等与安全 | 包头错误整包拒绝；行级错误按旧协议返回。相同提交重试用批次幂等键和行序号去重，不把同名账号当同一个账号。跨批次疑似重复进入预检确认。限制文件大小、行数和 JSON 深度；离线导入不主动联网验证凭据，数据库只存受保护的凭据。 |

代理页的独立入口 `POST /api/v1/admin/proxies/data` 已与固定版 `proxy_data.go`、原 Vue 弹窗及真实 Rust 服务核对。新建时按文件顺序查备用名称，未找到则降为 `none` 并提示；重名无法唯一识别或同一引用指向不同端点时拒绝猜测。错误只返回行号和原因，不返回可能含口令的 `proxy_key`；不发起联网探测。此页的结果不计为账号管理页导入验收。

`0013` 已另外验证账号页多文件合并、部分错误回显、持久化列表及备份往返。开关缺省按 `true`；不因重试时导出时间变化而新建同一批数据。按选中 ID、按已支持的静态筛选、排除代理、开启保护时通过同一会话 TOTP 后导出，均有回归。隔离 Docker 新库使用自己的密钥，导入后再导出的合成账号和代理字段一致。平台专用规则、账号编辑、完整筛选、影子账号和旧用户激活仍须验证，M2 未完成。

另有独立的 `POST /api/v1/admin/accounts/import/codex-session`，使用 `content/contents`、更新选项及逐项 `created/updated/skipped/failed` 结果；不是上述备份包格式。M2 分开验证这两个账号入口，只以授权管理员提供的合成样本测试。

最小测试集：无头的真实结构合成导出、三种历史类型、空代理、引用缺失、禁用/过期代理、多文件、影子跳过提示、单行失败、未知版本、同批重试、导出再导入。比较恢复后业务字段与界面计数，不以“JSON 能反序列化”作为迁移通过。

## 3. 交付顺序与放行条件

`0018`：第一条 POST 按固定版 `GatewayHandler.CountTokens` 单独检查计费资格、选本组或未分组的直连账号并上送，不记录消费。下一项是实现可计费请求的原子结算：先用受控上游覆盖计量成功、失败、并发、重试和中断；对账必须同时覆盖钱包、Key 窗口、用量明细和去重记录。旧站平台额度和 RPM 覆盖策略、代理、账号运行时冷却、粘性调度、不同协议的请求改写仍在验收范围内。

本轮覆盖固定上游基线中除 Anthropic 平台专属能力以外的模块和子模块。实例是否启用某项功能仅影响配置与切换验证，不影响是否实现。历史记录的迁移范围单独确认，不用于裁剪对应模块。[精简评估表](scope-checklist.html)留待重构验收后使用。

`0019` 实现上述结算中的**钱包扣款**，不是完整的收费请求。输入是服务端已核价的消费，内部函数要求调用方提供写事务；没有新增收费 HTTP 接口。赠金按实际发放批次先进先出，剩余从充值余额扣。后续将 Key 总额及滚动窗口、用量明细、整笔请求去重与钱包一并提交；随后用受控上游验证定价、预留及释放、上游已接收但本地尚未记账时的恢复。钱包回执不能授权重发上游请求。

`0020` 将原生钱包的一类非流式 `/v1/messages` 接入 `0019`。先持久化在途请求，再在事务外上送；获得有效计量后，钱包、启用的 Key 计量和消费事件同一事务结算。未取得可靠计量的请求保留待核对，不在重启后重放。原用户页面可以查到扣款后的 Key 余量，但尚不能按请求查历史。下一阶段优先验证原 `/usage` 的本人明细、时间筛选和汇总，再补管理员未决对账、流式、完整价目及订阅调度。这些项目直至验收前都保留在范围内。

`0021` 接通原 `/usage` 的本人明细、筛选分页、总计、模型分布、趋势与分组，未改 Vue；读取和显示的范围是具备完整请求模型的原生已结算消费。模拟请求的列表、图表、钱包和 Key 可逐笔核对；在途请求及估算不计入历史。当时从旧站 `public.usage_logs` 仅抽取近 30 天的正消费，作为等级计算输入，不能用来还原明细。

`0022` 单独迁入旧站全时段用户用量日志；`check-history` 与 `build-candidate` 使用相同的逐批投影、归属核验和读回对账。归档不改变等级近 30 天的计算口径、不重新扣费，也不开放旧库流量。重启及恢复后的原界面已验证，生产规模耗时、容量与真实切换未测。

`0023` 接通原 `/usage` 错误请求页签、本人列表和脱敏详情，保留原查看开关。已验证原生新请求、无记录的用户和跨用户拒绝。旧站重建保留源开关，但开启不表示旧运维日志已迁完；历史不完整时返回 503。未改用户端 Vue。平台设置整页保存仍需补齐其他配置，不因单字段 API 通过而结束验收。

`0024` 为旧站用户错误历史增加独立对账清单。迁移时只保留直接归属的用户投影，不迁移管理员运维表；核对数量、可见范围、所有者和时间后才发布。既有候选库只升级不取得历史证明。以[测试记录](test-report.md)区分接口、恢复和原页面的实测结果。

`0025` 在原 `/admin/usage` 增加只读弹窗，从本地回执区分上游结果未知、已计量待结算与已结算。按请求号复查、筛选与翻页均不重发、不结算。旧库无原生凭证时保持不可用。

`0026` 接入原管理端用量列表、用户及 Key 候选、基础汇总和端点分布。浏览器核对三个角色视图；迁移验收分别核对用户实付和账号成本。不把只读历史重新记账。

`0026` 后续不改库表：用量三个原页面的趋势、模型与分组图表复用同一角色与日期范围，三种模型来源可按原交互切换。显式结束日期按原看板加 24 小时，与明细按次日当地零点结束的口径在夏令时边界可能不同。

同一 schema 的后续交付：原 `user-breakdown` 返回按用户 ID 聚合的模型、分组及端点明细，也支持同页「用户排行」的排序、Top N 和点击用户返回明细。不改入账、权限或菜单。迁移候选无管理员清单时仍报错，不用空榜代替缺历史。

**管理首页的数据接口。** `users-trend`、快照中的 `users_trend` 和独立 `users-ranking` 已接入；趋势和消费榜对图像 token、并列名次和 Top N 的处理不同，详见[测试记录](test-report.md)。无表结构或 Vue 变更。

**管理首页统计卡（`0027`）已接入。** 实体数使用当前安装的数据，消费统计按角色从同一 SQLite 事务直接计算。普通范围的更新时间是本次读取快照的时间，不是旧站预聚合任务的水位。真实规模下反复扫描全量历史的成本尚未测定，预聚合、缓存与 ETag/304 仍是独立交付项。

**首页账号周配额（`0028`）。** 已接入平台和分组汇总、独立账号分页接口及原生非流式 Anthropic 成功消息的七日观察；仪表板读取不访问供应商。平台用户迁移不推断旧站账号绑定。按供应商持续采集的其余路径随对应网关交付，不能把兼容旧快照视为已实现全平台采集。

**首页实时指标已接入（仍为 `0028`）。** `GET /api/v1/admin/dashboard/realtime` 保留六项：前四项（活跃请求、RPM、平均响应耗时、错误率）按固定版返回零，后两项来自本实例真实上游连接数和容量。服务存在且空闲时是 `0 / 512`；关闭预热入口不等于没有服务。预留中的拨号占容量但不计已连接。原 Vue 的 10 秒可见轮询已在桌面和手机验证。此阶段不改菜单和开关默认值。

**首个可计费 Responses WS 流程（`0029`）。** 以独立默认关闭的开关开放直连 `gpt-4.1-mini` 纯文本。回环夹具已验证有无显式请求号、取消有无用量、客户端断线、结算故障及强制重启；本人和管理员按 WS 类型读取用量，不改原 Vue。完整协议和生产兼容尚未验收。见[测试记录](test-report.md)。

**Responses WS 错误和续接（沿用 `0029`）。** 原错误页签已接入有归属的文本 turn；生成错误与费用证据独立，同一会话只续接最后一次已结算的完成响应，不跨连接继承身份。已在隔离 Docker 核对详情可见性和钱包。跨会话连接池、拒绝后的上游账单核销、代理、OAuth、工具与图像、订阅和动态计费、完整调度、受限管理 Key、预聚合及大库性能仍在全量范围。

**M2 用户目录（`0030`，部分接入）。** `/admin/users` 当前列表与归档列表已接入 Rust；它们与用量页用户选择器、用户详情和恢复写操作是不同的契约。以下项目分别验收，不以两个 GET 可用宣称整个用户管理模块完成。

以下是**验收清单，不是精简选项**。依据固定版的 `UsersView.vue`、`ArchivedUsersModal.vue`、`admin/user_handler.go`、`admin/custom_admin_key_users.go`、`repository/user_repo.go` 和 `dto.UserFromServiceAdmin`：

- [x] 核对迁移代码的数据来源：旧库暂存整行用户数据；候选库按原 UUID 写入身份、状态、创建／更新时间、`deleted_at` 和五项钱包金额。`0030` 新构建时也写入管理员备注、最后活跃时间和余额通知设置；旧候选库不自动补写缺失资料。
- [x] 当前列表只排除软删除记录，停用用户仍在；归档列表仅显示软删除记录。原生 HTTP 契约已核对同邮箱不同 ID、归档时间、透支金额、分页及空态。PG 恢复演练单独记录在测试报告。
- [ ] 对照两种默认顺序（当前按创建时间倒序，归档按删除时间倒序）及并列项 UUID 顺序。验跨页、空页、搜索首尾空格及 100 个 Unicode 字符上限；搜索还须核对备注和 Key 匹配行为，不在日志或响应里显示凭据。
- [ ] 分别验证角色／状态、授权组名、未删除 Key 实际绑定组、自定义属性组合和订阅加载；当前页请求 `include_subscriptions=true`，归档页不加载订阅。实时并发以全部匹配用户的运行值排序后再分页，不用配置上限或当前页排序代替。
- [x] **用户目录消费列：管理员接口（`0052`）。** 全平台、Anthropic、OpenAI 的今日／近 30 天六种排序均在分页前执行，同额按 ID 同向排序。原 Vue 另以当前页 ID 请求 `POST /api/v1/admin/dashboard/users-usage`，返回正额实付合计及平台分项；无费用用户保留零值。已验证跨页顺序、十位小数、旧账号平台来源、站点日界线和近 30 天窗口。见[测试记录](test-report.md)。
- [x] **消费列原页面与缓存（沿用 `0052`）：** 已在本地 Docker 的原 Vue 验证列设置、今日与近 30 天显示值、桌面排序和两种宽度的翻页。手机卡片无列头排序按钮；桌面已选排序在同浏览器窄屏刷新后保留。批量接口按站点日期和排序、去重后的原始 ID 字符串集合缓存 30 秒，命中前仍查管理员权限。
- [x] **消费列的 UUID 输入（管理员会话）：** 混入非法 UUID 时整批返回固定 500，不带统计或快照头；合法但不存在的 UUID 返回零。等价的非规范写法保持各自的响应键，只有规范写法的键取得实际费用。匿名和普通用户仍先返回 401、403。
- [ ] **消费列剩余验收：** 受限管理 Key 的访问和生产数据规模的响应时间，不能由完整管理员的浏览器演练代替。
- [x] `0051`：管理员会话读取属性定义及按页批量取值；当前目录按多个 `attr[UUID]` 的交集筛选。已通过 Rust 契约和隔离 Docker 迁移接口演练；旧候选缺少同源属性清单时不返回假空表。`last_used_at` 升序将从未使用的用户排在第一页。此项不覆盖属性编辑、受限管理 Key 或浏览器验收。
- [x] 查看归档：在原生安装和从快照恢复的 PG 候选库中，用原 Vue 桌面和手机打开当前列表与归档弹窗，分别验证空态及同邮箱不同 ID 的记录。HTTP 测试另验匿名 401、普通用户 403 和管理员会话读取。
- [ ] 验收受限管理 Key 的访问权限和字段白名单；用户详情与目录列表分别验收。
- [x] 恢复归档（`0031`，管理员会话）：从原弹窗调用 `POST /api/v1/admin/users/:id/restore`。已测原生库恢复、重复提交、邮箱占用与身份归属冲突、审计及迟发错误整笔回滚。保留停用状态和钱包；旧会话失效，已删除的个人 Key 不重新签发。权限和余额直接从 SQLite 读取，没有额外的鉴权或余额缓存需要刷新。
- [x] 旧库无冲突归档用户：在 PG 候选库的快照恢复实例上，从原 Vue 桌面和手机弹窗各恢复一人，用本人原密码和原验证器登录。另验邮箱复用冲突仍被拒、验证码不能重放、重启后身份和审计可对账。详见[阶段测试记录](test-report.md)。
- [x] 管理员会话读取详情（`0032`）：默认查询读取最近使用时间和专属倍率；`include_deleted=true` 读取基础资料。已在恢复后的 PG 候选库用原桌面、手机用量页按 ID 回显当前／归档的同邮箱用户，并独立验过鉴权、非法或不存在的 ID、旧库三条倍率／RPM 配置及迁移类型不匹配的反例。
- [x] 当前和归档用户列表按本页用户 UUID 批量读取 `group_rates`。有倍率 `0` 时返回零；无配置或只有 RPM 时省略字段。两表均不新增专属倍率列，`include_deleted=true` 的基础详情也不加载倍率。
- [x] **用户资料保存（`0036`）：** 管理员会话提交原编辑表单，保存身份、备注、并发和 RPM；对角色提升、降级和停用执行独立检查。原生库和固定 PG 候选库的快照恢复实例都已在原 Vue 桌面、手机宽度完成保存、重开和重启核对，见[测试报告](test-report.md)。
- [x] **用户管理 → 创建用户（`0053`，原生站点管理员会话）：** 原弹窗提交 `POST /api/v1/admin/users`，新用户可用表单密码登录。已核对重复邮箱、分组写入失败回滚和创建管理员时的会话二次验证、操作者审计。
- [x] **创建时的期初余额及后续等级绑定（原生站点）：** 余额留空使用创建策略中的默认值，显式零不入账；充值和赠金不计入累计充值。手机端实测等级请求失败后，在同一弹窗重试只发出等级绑定请求，重启后仍只有一笔期初入账。
- [x] **旧站创建策略（`0054`）：** 从原用户所在的只读快照采集默认余额和订阅顺序；源缺有效余额时可读取操作者确认的同来源旧部署配置摘录。分别验证缺证据、来源错误、有效空列表和非空列表；已有候选直接升级不推断默认值。
- [x] **非空默认订阅（`0055`，管理员会话）：** 对同源策略按配置顺序发放。同平台第一项立即生效、第二项排队、第三个不同来源被拒，重复来源不延长有效期，单项业务失败不撤销新用户。原 Vue 桌面／手机已在 PG 候选实操，重启后核对两名用户的权益和期初流水。
- [ ] **创建策略的其他入口：** 设置页编辑默认订阅、受限管理 Key 创建用户、注册时的默认权益仍需各自验证；此次未改页面或原功能开关。
- [x] **旧站待激活数据（`0056`，仅离线迁移）：** `check-history`、两次 `build-candidate` 和备份恢复均与合成 PG16 样本逐字段一致，含三种状态、已归档阻塞订阅、放弃列表及约定卡数。关联错误的候选未发布。见[迁移报告](migration-report.md)及[实测记录](test-report.md)。
- [x] **读取（`0057`）：** 已发卡明细和批次对账、本人订阅和待项、管理员待项筛选。页面显示不修改账本。
- [x] **用卡（`0058`，原页默认确认流程）：** 本人实际扣卡与周窗口原子更新、同键回放、原生与迁入站点的桌面／手机确认、服务重启和恢复后不重复扣卡均已验证。自定义重试策略与上游可选嵌套资料的兼容边界见报告；不包括发卡。
- [x] **本人主动激活（阶段 0059）：** 原 `activate-now` 的明确确认、目标组失效及延后、旧期限与约定卡的原子提交、并发确认、取消不写均已验证。PG 候选的普通用户桌面、管理员本人手机及恢复后复验见[测试记录](test-report.md)。不含管理员代办操作。
- [x] **自然到期（阶段 0060）：** 已验证恰好到期、尚余一微秒、暂停、归档以及无下一项。启动和一分钟定时扫描均不依赖用户访问订阅页面；自然激活不主动放弃旧期限。重启及快照恢复保留订阅和卡 ID。
- [x] **已核对来源的迁入待项：** 实测无预计时间和已到期两条路径、改约到最长阻塞期限、目标组失效延后五分钟、其他失败回滚并延后一分钟、同批其他用户继续推进、每批 100 条与手动确认竞争。普通用户与管理员本人原页分别呈现 0／3 张卡，见[测试记录](test-report.md)。
- [x] **管理员手工发卡（阶段 0064）：** 单条和混合批次的原页面确认、旧确认回放、发放账本与恢复对账已验证；这不包括撤销已发卡。
- [ ] **后续独立验收：** 管理员目录的「无下一项／有下一项／暂停项」完整展示矩阵、按开关发送到期邮件。保留已撤销卡的数据状态；原订阅管理路由只有撤销订阅，没有单张撤卡入口，不另造按钮。未核对同源待项和已发卡历史的旧候选仍不开放全局后台写入。单列补测旧版默认分组 ID 非标准文本表示、未来待项占绝大多数时的定时查询负载，不以小样本代替压力测试。
- [x] **编辑弹窗：等级规则。** 已接入 `GET /api/v1/admin/users/level-rules`、`GET /api/v1/admin/users/:id/level-rules` 和 `PUT /api/v1/admin/users/:id/level-rules`。原页面并行读取可用规则与目标用户规则；主表单成功后再单独替换分配。空数组沿用旧站语义回到启用的默认规则；多规则、禁用规则、不存在规则、归档用户和非管理员均拒绝。此项只验收单用户编辑弹窗。
- [x] **用户管理 → 批量编辑限额：** 保留原 Vue 的选择、确认、并发／RPM 独立开关及等级规则后置 PUT 顺序。Rust 同时兼容 `batch-limits` 与旧 `batch-concurrency`，保留 500 个选中 ID 限制、`all` 语义、软删除排除、显式 0、原子回滚和旧接口的 set/add/clamp 行为；原生 Docker 已在 1280／390 宽度和重启后核对，网关回环已验证热更新 RPM 与 429，不代表完整生产调度或管理 Key 已完成。
- [x] **等级管理页 `/admin/users/levels`（`0037`，管理员会话）：** 规则创建、编辑、启停、设置默认、删除、成员搜索分页、批量分配及其保护行为已接入 Rust。原生安装及固定版 PG 候选库恢复实例均通过原 Vue 桌面／手机实操和重启核对；HTTP 单独覆盖拒绝、原子回滚和定点精度。迁入的公告、动态分组有引用时禁止移除层级；旧候选库缺少来源清单时拒绝破坏性操作。见[测试记录](test-report.md)。
- [x] **用户编辑 → 已有定义的属性值：** 管理员会话按用户读取和保存，保留未提交值、既有记录 UUID 和创建时间；已在原生 Docker 验证原桌面、手机弹窗重开及重启。迁入值、失败回滚和正则兼容边界见[测试记录](test-report.md)。
- [x] **管理属性定义（管理员会话，沿用 `0051`）：** 原配置弹窗可新增、编辑、取消及确认删除；原有排序 API 按数组位置写入。删除只清除该定义的用户值，定义归档后允许复用标识；事务失败则整批回滚。此项没有新增拖动交互，也不代表受限管理 Key 或 Go 正则全语法已经验收。见[测试记录](test-report.md)。
- [ ] **用户编辑弹窗的其他操作与调账：** 并发调整历史与独立余额操作分别验收。平台 MCP 授权及旧授权撤销、受限管理 Key 不因资料保存通过而记为完成。
- [ ] **独立余额调账：以固定版 HTTP 行为验收。** 原弹窗提交 `add`／`subtract`，旧 API 另支持 `set`；HTTP 金额必须大于 0，包括 `set`。人工赠金传入 `bonus_validity_days` 时校验旧范围（0 表示未指定，非零为 1–3650），但固定版不给新批次设置到期日。扣减先按创建时间、ID 消耗可用赠金批次，再扣充值余额；`balance_type` 不强制选择扣减桶。`set` 会把另一余额桶归零并调整剩余赠金批次，不能实现成“只替换一个字段”。这些是兼容性用例，不是对外开放写入的证明。
- [ ] **调账依赖与隔离：** 单独验证充值奖励档位、符合开关条件时仅对新增充值本金返佣、余额历史与积分分桶明细、同幂等键并发重试及冲突。按管理员会话、普通用户、归档目标及受限管理 Key 分别验权；受限 Key 成功及重放均只返回目标 `id`。旧库只迁入期初余额或只读流水，不等于已迁入可供扣减的历史赠金批次。
- [x] `0040` 原生安装、管理员会话：已接入 `add`、`subtract`、`set`、档位奖励、余额历史和积分变更查询。原 Vue 的桌面充值和手机退款在临时 Docker 卷通过，强制重启后重放不会再入账。
- `0041` 在同一只读 PG 快照迁入历史赠金批次、充值奖励档位和管理员充值涉及的两个返佣开关；对每个用户分别核对可用与冻结赠金，保留源侧差异。[迁移记录](migration-report.md)说明了如何查看差异以及为什么该清单不能用于授权写账。
- `0042` 迁入冻结单、批次分摊和支付退款的账务字段，并核对用户冻结余额、批次冻结额、退款单的订单归属及其钱包冻结引用。登记源内差异，不执行扣款或退款。
- [x] 恢复库新旧流水合并读取（`0043`）：余额历史每笔交易一行，积分页按非零桶拆分。相同时间按公开交易 ID 排序，新旧事件共享来源编号不等于同一笔交易；公开交易 ID 冲突则拒绝升级或写入。权限与迁移清单仍单独校验，不开放余额写入。
- [ ] 另行验收旧订单、工单、退款幂等与渠道状态、返佣事务、完整支付配置、支付设置页编辑、受限管理 Key 和失败重试退避，再开放相应的候选库写入。必要输入缺失时不能按零奖励或无返佣发放。
- [x] **管理员订单查询（`0044`、`0045`）：** 原列表、筛选、分页、详情、审计及入口开关已单独核对；不从 `0042` 的退款表推算全部订单。
- [x] **管理员归档已取消订单（`0047`，离线候选库）：** 原桌面和手机弹窗操作、仍被预留时的拒绝、并发、重启与备份恢复已验证；原订单与钱包账不变。这不包含用户端删除或迟到的支付回调。
- [x] **我的订单（`0048`，离线候选库）：** 已验证本人订单列表、详情、退款资格读取、归档已取消订单，以及与管理员入口共享归档结果。覆盖原桌面／手机页面、普通用户／管理员权限、来源后台模式及备份恢复。显示退款入口不代表退款已接入。见[测试报告](test-report.md)。
- [x] **离线待支付订单取消（`0050`，SQLite 合成数据）：** 已验证用户和管理员入口的权限边界、无渠道字段的 `PENDING` 订单取消、只释放对应库存预留、重复取消拒绝、钱包解冻与赠金分摊恢复、释放失败整笔回滚，以及 `paid_at` 存在时保留订单并返回 503。`0049` 到 `0050` 原地升级不生成取消或释放事件。尚未验证真实渠道查单、付款通知、迟到回调、退款、履约重试或 Docker 页面操作。
- [ ] **取消待支付订单：** 验证仅本人、仅 `PENDING`，以及有渠道交易号或支付类型时主动查询支付状态。覆盖已支付、同时收到付款、状态条件更新未命中的分支；核对库存和钱包冻结只释放一次，不能把取消当作列表归档。
- [x] **取消的前置数据：套餐库存与订单预留（`0049`）。** 同一只读 PG 快照迁入并对账，另卷恢复后逐行验证；保留套餐冻结数差异及缺少套餐的预留，不启用取消写入。
- 后续按固定版 `cancelCore` 验收：有效已付款返回 `already_paid` 并走支付通知，即使履约需要重试；已付款但金额无效时再查一次。查询未付款时支持关闭的渠道需关闭上游订单。固定版查单失败会继续尝试本地取消；仅当条件更新命中时才实际释放库存、钱包冻结及记审计，未命中仍可能返回 `cancelled`。测试须分别断言响应和账务事实，不能以成功响应推定已释放。偏离旧行为的处理需另行确认。
- [ ] **其他订单操作：** 履约重试、退款工单受理及执行仍须验收。`POST .../refund/query` 可能推进退款状态，不当作只读详情的一部分。面板全局按用户限流仍须跨模块对齐。
- [x] **管理用量表 → 用户余额历史只读弹窗（`0038`）：** 点击用量行邮箱后按用户 UUID 分页读取钱包流水。已核对并列时间按 UUID 倒序、`capture` 仅展示为零、来源编号为空时回显动作、累计充值独立于流水和。原生已结算扣费重启不重复，固定版 PG 候选库的快照恢复实例已通过桌面／手机翻页及重启核对。[测试报告](test-report.md)记录旧库不完整时的处理与截图。
- [x] **用户列表 → 余额 → 积分变更页（`0039`，管理员会话）：** 保留原 Vue；按用户或全站查询，按非零原始桶拆行，支持关键词、分类、增减方向、日期与分页。固定版 PG 的 18 笔合成交易与恢复实例的 35 行逐字段一致，桌面和手机已从余额按钮进入并操作。仅覆盖只读查询，受限管理 Key 和调账写入另外验收。详见[测试记录](test-report.md)。
- [x] 用户页按组筛选（`0033`，管理员会话）：桌面和手机均能按授权组名或个人 Key 绑定组 UUID 查到目标用户。授权组候选仅含活跃组，Key 绑定组候选也含停用组；均排除软删除组。
- [x] 管理员分页分组目录读取：已测平台、状态、专属组、名称／描述搜索、分页和按账号数排序；普通用户接口不返回管理定价或路由配置。此项只验收读取。
- [x] 「授权分组」弹窗端到端（沿用 `0033`）：原生临时库、固定 PG 候选库的快照恢复实例均已在原 Vue 的桌面／手机宽度核对勾选与默认倍率；撤销、重新授权、重开和普通用户可见性通过。Rust 契约另验同一把 Key 的只读额度访问随授权变化。专属倍率、等级折扣及 RPM 不由此弹窗修改，通用用户编辑另行验收。
- [x] 管理员会话在原分组页拖动排序，桌面鼠标／手机触摸操作均已在 Docker 验证。保存后立即重开回显新顺序；容器重启及从备份另库恢复后，核对每个 UUID 的排序值。失效或已删除目标整批回滚。
- [x] **管理员会话读取分组详情和基本表单回显：** 单独验 `GET /api/v1/admin/groups/:id` 的字段、权限、停用组、删除及缺失目标和账号计数。原 Vue 编辑弹窗另验名称、描述、倍率及不可编辑的平台选择；打开后取消，不保存、不重复取详情。
- [x] **创建／编辑的模型候选：** 创建按平台返回固定目录，编辑追加本组可调度账号的映射名称。原生及固定 PG 快照恢复实例的桌面／手机已核对勾选与取消；一个验证已导入账号别名，一个验证已保存但不在候选中的模型。此项不含保存或实际调用。
- [x] **编辑表单的引用账号（只读）：** 原生库的 Anthropic 路由和恢复副本的 OpenAI 固定账号均已在桌面／手机原弹窗验证有效名称及失效 `#UUID`；固定 PG 候选库恢复后另行导入同名账号，旧路由仍按原 UUID 显示为失效。打开后取消不写入。此项不含重新绑定、保存或网关选路。
- [x] **编辑订阅组的日额度与说明：** 原桌面表单提交 `12.34`，原手机表单清空后发送 `null`；写入、刷新和重开分别读回 `12.34` 和 `0`。固定版 HTTP 会把显式 `null` 转成零，并非数据库 NULL。缺省不改，负数才清空。同一表单清空媒体单价则发送 `-1`。
- [x] **编辑逐模型价格配置：** 原生原表单可新增文本模型条目、改价、保存和重开。HTTP 覆盖同平台模型模式冲突、价格和区间、推理倍率及拒绝分时配置；迁入数据及 UI 换算边界见[迁移记录](migration-report.md)。此项不含运行时计费。
- [x] **编辑已有分组 → 从分组复制账号：** 原页面桌面多选、手机单选，验证替换、去重、刷新与重新打开，并在原生库和 PG 迁移副本按账号 UUID 核对重启及快照。复制不更改来源组。历史绑定优先级迁移和真实调度顺序仍需独立验收。
- [x] **新建普通分组，可选复制成员：** 原表单以管理员会话创建 Anthropic 标准组，验证不选来源、双来源去重、完整提交、刷新和重开；原生库与固定 PG 迁入的恢复副本均按组和成员 UUID 核对重启及快照。HTTP 另验重名、并发、错误优先级和绑定失败回滚。详见[测试记录](test-report.md)。
- [x] **整组复制（`0034`，管理员会话）：** 原桌面与手机的行内按钮直接创建停用副本，保留排序及每条合格绑定的优先级。已验证无请求体、响应丢失后刷新重试、独立第二次复制、重启及快照读回。对调度变更通知仅验证与副本同事务写入，不代表后台消费或生产调度已验收。
- [ ] **网关应用逐模型价格：** 固定 `model_pricing_resolver.go` 写校验按平台，而 `matchGroupModelPricing` 读匹配不按条目平台过滤：精确名优先，其次是列表中的第一个匹配通配符。分组 token 卡仅覆盖基础价，不应用卡内 token 区间，长上下文阶梯由官方预设和开关决定。按次、图片、视频须另验档位价。对照分组、渠道、基础价的优先级，按请求固定所用价格，逐笔验证计量、结算重试、流水及历史读回，不把编辑后的新价格追溯应用到旧请求。
- [ ] **完整编辑保存：** 尚需接入动态折扣写入、推理与调度策略、翻译等。逐项验证原完整表单及独立调用；不能用额度、单价或成员复制演练代替。当前不支持的变更拒绝整次写入。
- [ ] **创建高级策略：** 普通创建与整组复制均不能替代非默认动态折扣、模型转发、降级组或推理策略的创建验收；这些创建写入目前会显式拒绝。
- [x] **删除分组（`0035`，管理员会话）：** 原生及固定 PG 迁入的恢复实例均验证桌面标准组、手机订阅组的确认、取消、删除及重启。已验证软删除分组及复合路由、仅订阅组归档关联订阅、清除授权和成员、保留 Key 的原组 ID 并拒绝查额度。快照复核既有归档时间、历史账单及钱包。并发、通知持久化、故障回滚和旧复制回执另有 Rust 契约测试。
- [x] **复合路由管理（管理员会话）：** 原 Vue 弹窗可列出、创建、修改、预览和软删除规则。隔离原生 Docker 已验证桌面与手机操作、重启和快照；当前迁移演练结果见[测试记录](test-report.md)。
- [x] **复合组的 Anthropic 直连文本：** `messages` 和 `count_tokens` 按各自端点解析；验证账号精确归属、公开别名与上游模型、固定 Haiku 价表及回执。验收限原生安装和回环模拟供应商，见[测试记录](test-report.md)。
- [x] **复合组的 OpenAI Responses WS 直连文本：** 原生安装的固定 mini 价表，在隔离 Docker 验证逐轮解析、同连接续接、路由撤销、扣费及重启，原桌面和手机用量页读回公开别名。只覆盖直接绑定的 OpenAI API Key，不含 Grok。
- [ ] **其他复合组选路与模型展示：** 保留 Grok WS 及其他平台、组级模型转发、自定义计价、会话模型省略与切换、工具/图像和其他流式协议。模型展示配置保存独立验收；管理预览不能代替真实网关调用。
- [ ] **账号与用量统计：** 核对分组账号、容量、用量汇总及详情，不用目录行的账号计数代替。
- [ ] **用户专属倍率和 RPM：** 验原弹窗读取、修改、清空及重开后的值；与用户授权弹窗互不代替。
- [ ] **受限管理 Key：** 单独核对可见分组、允许的操作及响应字段白名单，不沿用完整管理员会话的验收结果。

| 阶段 | 工作 | 结束条件 |
|---|---|---|
| M0 固定基线 | 已完成源码清单。下一步在隔离环境运行上游，用合成数据采集关键页面截图、网络契约、备份包及只读库样本；列出实际启用功能、来源版本和容量。 | 原前端、固定 SHA、角色/功能开关矩阵和样本可重复验证；迁移范围及性能预算确认。 |
| M1 服务底座 | Rust 工程、SQLite 迁移/备份、日志脱敏、健康检查；打通 setup → 登录 → 管理页；实现角色、会话、MFA、step-up、公开设置。 | 不依赖 PG/Redis 即可安装和重启；原前端可登录；普通用户不能访问管理接口；恢复演练通过。 |
| M2 首个可用管理流程 | 分组/用户/Key、账号/代理管理、用户离线迁移与账号 JSON 导入导出。优先让运营人员在原界面看到自己的数据。 | 旧密码与 MFA 验证、余额对账、两类导入重跑、部分失败报告、筛选导出和前端列表回显全部通过。此阶段不是生产网关。 |
| M3 网关闭环 | 选一条实际使用的上游协议先打通 Key 鉴权 → 选账号 → 转发/流式取消 → 限额/计费 → 用量可查，再逐项覆盖固定基线中的其他协议，包括当前实例未启用的协议。 | 用模拟上游验证非流/流式、断连、上游错误和超时；并发扣款无重复，UI 统计与明细一致，达到约定负载。 |
| M4 功能补齐 | 按固定基线逐项核对页面、API、上游协议和后台任务，包括目标实例当前未启用的模块。在隔离环境用合成数据验证可选模块的开启与关闭行为。 | 每项均有真实实现和对应的回归证据；未完成项继续跟踪，不能因菜单隐藏、功能关闭或主流程通过而宣布完整重构完成。 |
| M5 切换上线 | 在隔离副本演练全流程，备份并验证恢复；生产停止旧端写入及后台任务，取最终一致快照，导入、对账和冒烟通过再切流。 | 任一核对失败不开放写入。保留旧实例只读；新端尚无写入时可直接切回，已有新账务时先冻结并对账、补回差额及已处理事件，再决定回退，不能直接指回旧库。 |

**切换前待确认：** 用用户、账号、代理和登录四条流程的脱敏样本做演练；与维护者确认生产部署方式、旧 Key 的续用或轮换策略，以及历史数据迁入新库还是留在可查询的只读库。这些是数据切换决策，不改变对应功能的重构范围。

**验收后精简（独立于本轮）：** 完整功能清单逐项验收后，由维护者使用[精简评估表](scope-checklist.html)选择要调整的模块。每项先核对关联页面、API、后台任务和旧数据的影响，再决定是否实施。未勾选、默认关闭或尚未验收均不代表批准删除。
