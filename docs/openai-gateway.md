# EasyApi 的 OpenAI 网关

## 2026-12-20 网关执行架构

本次按维护者要求移植 Codex Proxy RS 的 Rust 网关架构，唯一注册的上游为 OpenAI。上游基线为 `63955e6d0a7fa2a8338129ca1200618ff9acf50c`，保留 [Apache 许可](../src/gateway-core/LICENSE) 和[改编说明](../src/gateway-core/NOTICE)。EasySub2api 客户端接口沿用 `895bbb145` 的 OpenAI 范围。

- [服务装配](../src/personal_keys/gateway.rs) 初始化一次 [OpenAI 适配器](../src/personal_keys/gateway/openai.rs)，管理 HTTP 客户端、WebSocket 连接池、模型目录与 Live 来源。[API 层](../src/personal_keys/gateway/api.rs) 按已有别名和开关注册路由。
- [执行引擎](../src/gateway-core/src/engine.rs) 接管 HTTP 生成和图片请求的尝试循环。首轮由入口完成鉴权和计费准入。每次确定拒绝后，核心根据输出状态、续接约束、同账号预算和换号上限作决策。HTTP 和图片适配器分别负责响应、取消、原子替换或释放原凭证。WebSocket 由连接任务按轮创建执行状态，复用核心的失败决策与排除列表。Live 沿用独立的建会、控制和终态结算。
- [账号策略](../src/gateway-core/src/account.rs) 统一处理四种选择模式。OpenAI 将额度窗口、负载和健康信号投影给核心。额度重置优先模式以最早重置为容差起点，分数相同时按重置时间、占用率、上次使用时间和账号 ID 排序。
- [等待队列](../src/gateway-core/src/concurrency.rs) 使用 Tokio 通知。各等待队列管理器总计最多 1,024 个等待者，按资源 ID 排队，取消时归还位置并唤醒后继。运行槽位和 Live 已占用容量仍由 [EasyApi 准入层](../src/load.rs) 复核。
- 路由快照固定 Key、主组、有序组及模型选择。排队与重试重查权限和账号资格，映射或授权范围冲突返回 409。价格及账务沿用本地 SQLite 流程。部署策略在进程启动时加载，进程内队列适用于单副本。

本次选择在 EasyApi 内接入独立 Rust 核心库。另起完整 CPR 服务需要额外维护 PostgreSQL、Redis、Key 与账务同步。当前方案沿用 SQLite、现有 OAuth 凭据、管理界面和用量记录。回退时恢复此前镜像及原有两个挂载，数据库格式兼容。

## 使用与配置

不配置时默认智能调度和严格亲和。管理员在「设置 → 网关」查看实际生效的策略摘要。只读接口为管理员设置返回的 `openai_gateway_policy`。旧高级调度开关、低费率优先和 OAuth 调度倍率写入会被拒绝，原值保留供回退。调度权重不影响用户积分倍率或模型单价。

优先加载环境变量 `CONFIG_FILE` 指定的文件。未指定时按 `DATA_DIR`、`/app/data`、工作目录、`./config`、`/etc/easysub2api`、`/etc/sub2api` 顺序在每个目录查找 `config.yaml`、`config.yml`。将以下内容合并到已有的 `gateway` 节点，修改后重启服务。启动校验不接受未知的策略字段。这里展示默认值，本次没有改动部署文件。

```yaml
gateway:
  openai_gateway:
    strategy: smart
    affinity: strict
    session_hours: 24
    weights: [1.0, 0.8, 1.0, 0.5, 0.0, 0.0]
    reset_windows: [0.0, 0.0, 0.0]
    tolerance_minutes: 0
    same_account_retries: 3
    max_rotations: 3
    max_retry_after_seconds: 240
    key_concurrency: 0
    key_rpm: 0
    diagnostics: false
    keep_off_shift_sessions: true
    timezone: UTC
    shifts: []
```

- `smart` 按负载与最近 60 秒压力、额度余量、健康、首个 Token 延时、重置、等待人数依次使用六个权重。最后一项只用于全忙排队。默认近优分差为 0.05，随参与计算的权重总和变化。账号优先级数值越小越先选。健康失败权重常规 0.2，容量失败 0.4，错误率半衰期 120 秒。
- `round_robin` 对同优先层候选按 ID 排序后按 Key 轮换。`sticky` 先选近期调度或使用过的账号。`quota_reset_priority` 优先较早重置，设正容差后在最早重置附近结合负载和剩余额度排序。重置权重按 5 小时、7 天、30 天依次配置，默认全零，智能策略默认不计重置分。只使用上游实际提供的额度快照，超出 8 小时忽略。权重范围 0 到 10，最多一位小数。
- `strict` 对仍合格的绑定账号优先等待，`preferred` 允许忙时临时分流，保留主绑定。被删除、停用、移出组或长时间不可用的绑定可失效。`relaxed` 跳过普通会话绑定。三者均受续接归属、模型、权限和额度限制。显式配置的 `gateway.openai_ws.sticky_session_ttl_seconds` 优先于小时值，持久绑定写入至少 1800 秒。响应 ID 归属 TTL 默认 3600 秒。
- Key 并发和每分钟请求数为 0 时不额外限流。排队继续使用原用户和账号容量设置。诊断开关打开后记录选号结果、账号 ID 和评分，不记录会话原文或密钥。实时面板统计当前进程 HTTP、图片和付费 WS 转发尝试，按近 60 秒完成次数、平均耗时毫秒、失败百分比和在途数展示。重试另计，流式图片按交接响应统计。面板不用于积分对账。
- 需要排班时，用下面的例子替换 `timezone` 和 `shifts`。账号 ID 和分组 ID 任一匹配就应用规则，多条规则取并集。星期一为 1，区间含起点不含终点，跨午夜按开始日。未匹配规则的账号全天可用。默认允许绑定会话在班外继续。

```yaml
timezone: Asia/Shanghai
shifts:
  - accounts: ["example-account-id"]
    groups: ["example-group-id"]
    days: [1, 2, 3, 4, 5]
    start_minute: 1320
    end_minute: 360
```

## 2026-12-17 全流程逻辑推演

以下 18 项均为源码逐分支检查。统计范围为逻辑推演，完成 18/18，余 0（100.0%）。实际行为测试未测（跳过），通过 0/18，余 18（0.0%）。根据维护者要求未启动程序、连接上游、访问实际数据库或运行 Docker。路径以 `src` 为根，表内 `G` 表示 `personal_keys/gateway`，`W` 表示 `G/responses_ws`。

| 号 | 场景和预期 | 源码推演结果与依据 |
|---|---|---|
| 1 | 未登录、普通用户不能读取管理策略和诊断 | 管理设置走 Admin 鉴权，实时接口要求 DashboardRead。见 settings/mod.rs 和 G/responses_ws.rs 的 dashboard。 |
| 2 | 用户停用、Key 过期或来源 IP 不匹配，阻止派发 | G/usage.rs 的 authorize、authorize_owner_and_group 校验 Key、用户、IP、组状态及 OpenAI 平台。运行资格由 SQLite 决定。 |
| 3 | 排队中撤销绑定或切换组，不沿用旧权限 | G/responses_ws.rs 的 select_turn 固定 Key ID、主组和有序组，重入不一致返回 409。图片在 G/images/dispatch.rs 重新鉴权、比较绑定。 |
| 4 | 余额、订阅、组价、别名与模型权限 | W/schedule.rs 在获授权的候选组内检查模型限制、费用上限和计价渠道。select_billing_group 后以实际组绑定。重试复用请求计价时点，资格仍须复查。 |
| 5 | 账号停用、过期、冷却、隐私、代理及凭据刷新 | accounts/openai_ws.rs 的 scan 对候选和胜出账号均做检查。W/http/dispatch.rs 在需要更新凭据时进入重选路径，网络等待与数据库事务分离。 |
| 6 | 周日晚 22 时至周一 2 时的班次 | gemini_config/openai_gateway.rs 的 on_duty 将周一 01:59 归入周日，02:00 截止。班外新会话跳过，已绑定会话受配置控制。 |
| 7 | 同层智能近优与轮询 | accounts/openai_ws/scheduler.rs 的 choose 对 0、0.04、−0.6 的同层分数按默认容差保留前两名。轮询可包含第三名。openai_health/transient.rs 在互斥锁中分配游标。 |
| 8 | 粘性、额度重置及过期样本 | sticky 取最近使用者，quota_reset_priority 在时间戳 50 和 100 间优先 50。无可用窗口时回退，未知余量使用中性估计。 |
| 9 | 相同根线程和重复首消息保持归属，不跨 Key 或组 | G/openai_session.rs、W/turn_state.rs 优先根线程、显式会话和线程，再看缓存键或首条用户消息。工具表变化不改变首消息种子。摘要加入 Key ID，查写按实际组隔离。 |
| 10 | 绑定账号满载、临时不可用和失效 | strict 优先绑定并等待，preferred 可转给空闲候选且不覆盖有效主绑定，relaxed 不读写普通绑定。权限与硬性资格先于评分。 |
| 11 | WS 增量续接和连接丢失 | W/wire.rs、W/paid.rs 校验原连接、最新可续接响应和模型。丢失归属时提示 previous_response_not_found，要求去掉 ID 并发送完整历史。HTTP 延续旧契约，不接受直接携带 previous_response_id 的增量续接。 |
| 12 | Key 限流、队满、超时与取消 | G/slots.rs、load.rs 在 Key 超限时返回 429，等待者按票号晋升。取消和超时释放占位并唤醒后续请求。账号重试共用等待截止，重试不重复占 Key 配额。 |
| 13 | 容量、服务异常和 Retry-After | G/recovery.rs 按账号与请求分别限次。容量可同号退避后换号，503 server_error 同号耗尽即返回。接受秒、毫秒或 HTTP 日期，超过上限不缩短后强行同号重试。 |
| 14 | 模型额度耗尽、参数错误和预算耗尽 | W/signals.rs 对模型级错误按账号、模型和凭据版本冷却。明确不合格的换号不计普通轮转，仍受最多 31 次额外预算动作限制。上下文超限和内容策略错误停止。 |
| 15 | SSE 心跳、已输出、用量证据或断流 | G/messages/stream.rs 区分心跳和业务输出。W/http/dispatch.rs、stream.rs 在输出后停止自动重放。上游结果不明时保留待核对收据，明确拒绝才能进入替换流程。 |
| 16 | 图像请求、失败重试及部分输出 | G/images/dispatch.rs、images/stream.rs 在同一事务中替换已拒绝收据。已交付预览、已生成图片或传输中断时限制重试。可信图像结果进入 measure。 |
| 17 | 并发扣账、进程中断与重启 | G/settlement.rs 使用 BEGIN IMMEDIATE，settled 再入直接返回，metered 与余额、流水和计费身份同事务结算。恢复仅重扫 metered，无可信计量的 sending 需要对账。 |
| 18 | 充值、积分调整和已退役模块 | user_directory/balance_write.rs 与 payment_orders/fulfillment.rs 保留原积分和充值赠送，停止新增推广返佣。已记账返佣保留。lib.rs、main.rs 和前端 router/scope.ts 分别限制入口、后台探测和导航。 |

## 变更边界与回退

保留账号、用户、个人 Key 和积分账务，以及账号代理、分组授权、原支付退款和订阅、计价、审计、安全与备份等依赖。撤下公告、工单、推广、MCP、自定义页面、模型广场、可用渠道、独立渠道监测、使用指南、系统更新和旧功能管理入口。旧模块源码、历史表和部分兼容设置字段仍在。尚未完成旧菜单对应测试预期的整体更新。

没有新增表、改迁移脚本、转换数据或改变 SQLite 0461。切换前保留原程序与配置，停发新请求，待正在传输的调用结束并核对未决收据，再同时切换前后端。回退时恢复原程序和配置，继续使用同一数据库和密钥。新旧亲和摘要不互认，旧绑定自然过期。回退不会自动补发停用期间的返佣。上线前应核查尚未入账的历史充值订单，切换后才入账且此前未记返佣的订单也按新规则处理。

健康、轮询、模型暂时冷却、Key 速率和 WS 连接归属仅当前进程有效，重启会重置。不会把上游私有上下文复制到其他账号。Live 仍缺可用设备证明成功链路。未验证并发时序、真实设备与上游、前端操作及截图、历史付款和重启恢复。下一轮可使用合成数据验证这些项目，单独记录结果。
