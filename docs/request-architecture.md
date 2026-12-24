# EasyApi 架构与请求流程

2026-12-23 · 当前工作区实现。示例采用普通 OpenAI 分组、钱包积分计费、HTTP `POST /v1/responses` 文本请求。图中的组件按职责划分，部署时共用一个 Rust 进程。

## 1. 系统边界

模型客户端直接请求网关。浏览器里的管理页面负责配置、运营和查询，不参与每次模型转发。

```mermaid
flowchart TB
    UI["管理端与用户端 · React"] -->|面板会话| Panel
    Client["SDK / Codex / 应用"] -->|用户 API Key| Entry
    subgraph App["EasyApi · Axum / Tokio"]
        Panel["面板 API · /api/v1"]
        Panel --> Config["用户、Key、分组、账号"]
        Panel --> Rules["网关策略、模型、上游、请求规则"]
        Rules -->|发布已提交的调度策略| Policy["当前调度策略"]
        Policy -->|每个请求或新回合取一次| Gateway
        Panel --> Business["充值、优惠码、邀请、工单"]
        Panel --> Reports["用量、积分变动、账户统计"]
        Entry["模型 API · /v1"] --> Gateway["鉴权、协议适配、计费准入"]
        Gateway <-->|选路与失败决策| Core["gateway-core"]
        Gateway --> HTTP["上游 HTTP 客户端"]
        HTTP -->|响应与计量| Billing["用量持久化与结算"]
        Jobs["后台任务 · 额度、聚合、对账"]
    end
    Config --> DB[("SQLite / WAL")]
    Rules -->|校验后保存| DB
    Business --> DB
    DB --> Reports
    DB -->|权限、价格与额度| Gateway
    Billing --> DB
    Jobs <--> DB
    HTTP <-->|账号凭据 · 可选代理| OpenAI["OpenAI 上游"]
```

用户 API Key 确定调用者和分组权限。网关从符合条件的上游账号中选取一个，使用该账号的凭据向目标端点发送请求。调度器只负责选择和重试决策，网络调用与数据库写入由网关适配层执行。

[网关后台](openai-gateway.md#使用与配置)分开管理调度策略、模型映射、上游配置、请求规则与流量。修改调度策略后，新请求和 WebSocket 新回合使用已提交的版本，已经开始的调用重试时继续使用原版本。模型管理和分组编辑共享同一份分组数据。展示列表只影响目录，转发仍会检查账号、模型和分组授权。

## 2. 请求何时真正发出

```mermaid
flowchart TD
    A["客户端 POST /v1/responses"] --> V["固定当前调度策略版本"] --> B{"Key、IP、用户和分组有效？"}
    B -->|否| ERR["返回错误，未向模型发出请求"]
    B -->|是| C["读取请求体，解析模型和流式参数，执行内容检查"]
    C -->|不通过| ERR
    C -->|通过| D["申请并发名额，复核授权与模型路由"]
    D --> E{"选择可用账号"}
    E -->|没有合格账号| ERR
    E -->|繁忙且允许排队| Q["退出数据库事务，等待唤醒"]
    Q -->|重新选择| D
    Q -->|等待失败| ERR
    E -->|取得账号名额| F["适配上游请求，核对价格、余额及额度"]
    F -->|准入失败| ERR
    F -->|通过| G["写入 sending，提交准入事务"]
    G --> H["按账号端点和代理配置发出 HTTP 请求"]
    H --> I{"上游结果"}
    I -->|接受| J["处理 JSON 或 SSE，见图 3"]
    I -->|明确拒绝| K["判定能否安全重试，见图 4"]
    I -->|传输结果不明| L["结束本次尝试，保留待核对信息"]
```

排队结束后会重新验证权限、账号和路由。首次尝试锁定的 Key、分组及模型选择发生冲突时会拒绝继续。发出请求前的 `sending` 是本地请求凭据，单凭它无法确认上游已接收请求。

图中取得账号名额后的[请求适配](openai-gateway.md#2026-12-23-codex-请求适配)按账号和协议执行。OpenAI OAuth 每次从原文生成出站副本，完成 Chat 转换、历史和工具规范化、账号上下文隔离，再按实际出站上限预留费用。提交准入事务后才压缩和发送。换号时重新生成副本，不复用上次的压缩数据或会话状态。

## 3. 响应与扣费时序

```mermaid
sequenceDiagram
    autonumber
    participant C as 客户端
    participant G as EasyApi 网关
    participant D as SQLite
    participant O as OpenAI
    C->>G: 提交模型请求
    G->>D: 检查访问权限、计费条件，写入 sending
    D-->>G: 准入事务提交完成
    G->>O: 发出上游请求
    alt 流式输出
        loop 增量内容
            O-->>G: SSE 事件
            G-->>C: 转发可交付的内容
        end
        O-->>G: 终态事件和用量
    else 非流式输出
        O-->>G: 完整响应和用量
        G->>G: 校验响应，提取计量信息
    end
    G->>D: 持久化可信用量，提交 metered
    G->>D: 按价格和倍率结算，更新钱包、额度和费用事件
    D-->>G: 同一结算事务提交 settled
    G-->>C: 完成响应或结束事件流
```

图示为有可信用量的正常完成路径。流式客户端看到首段内容时，最终费用可能尚未确定。取消或失败事件也可能包含可计费用量。判断扣费时应同时核对请求凭据与钱包流水。

## 4. 明确拒绝后的重试

```mermaid
flowchart TD
    A["一次上游尝试失败"] --> B{"明确拒绝且可安全重放？"}
    B -->|否| Stop["终止重试，按失败类型处理凭据"]
    B -->|是| C{"已交付业务内容或客户端断开？"}
    C -->|是| Stop
    C -->|否| D{"按失败类别、等待时间和剩余次数决策"}
    D -->|同账号等待| W["等待退避时间，继续监听客户端连接"]
    W -->|连接断开| Stop
    W -->|到时| R["重新准入并替换旧凭据"]
    D -->|候选操作为换号| E{"允许切换账号？"}
    E -->|否| Stop
    E -->|是| X["排除已失败账号，选择其他账号"]
    X --> R
    D -->|不可重试或预算耗尽| Stop
    R -->|成功| Next["发起下一次尝试"]
    R -->|失败| Stop
```

携带 `previous_response_id` 的 HTTP 续接请求禁止换号。服务类失败耗尽同账号重试机会后直接返回。明确未发送或已确认拒绝的凭据可按代码路径释放。结果不明的网络故障不能据此认定上游未执行。

## 5. 结算恢复与用量查询

```mermaid
flowchart TD
    S["sending · 准入已通过"] -->|取得可信用量并提交| M["metered · 待结算"]
    S -->|明确未发出或拒绝| R["释放或替换请求凭据"]
    S -->|结果不明且缺少用量| U["等待核对，启动时不重发"]
    M --> T["结算事务"]
    T -->|提交成功| F["settled · 已结算"]
    T -->|提交前中断| M
    Boot["服务启动恢复"] -->|扫描 metered| T
    F --> V["可见的本地用量记录"]
    V --> Report["usage_report_rows"]
    Old["满足归档读取条件的迁入记录"] --> Report
    Report --> List["流量监控 · 请求分析 · 请求明细"]
    Report --> Stats["汇总与图表"]
```

成功结算会在同一事务内更新适用的余额、额度、费用事件与凭据状态。重复处理已结算凭据会直接返回。启动恢复只补结算，不再次调用模型。管理端列表和汇总分别发起查询，汇总有短时缓存，默认列表在部分筛选条件下只向后多取一条来判断是否还有下一页。

## 源码导航

| 问题 | 代码入口 |
| --- | --- |
| 服务在哪里启动和装配？ | [后台任务与启动恢复](../src/main.rs) · [Axum 路由](../src/lib.rs) · [SQLite 连接](../src/store.rs) |
| 哪个入口接到客户端请求？ | [API 路由](../src/personal_keys/gateway/api.rs) · [HTTP 入口与 launch](../src/personal_keys/gateway/responses_ws/http.rs) |
| 为什么请求未发出？ | [鉴权](../src/personal_keys/gateway/ingress.rs) · [分组校验](../src/personal_keys/gateway/usage.rs) · [准入与估算](../src/personal_keys/gateway/messages.rs) |
| 后台设置如何生效？ | [管理路由](../frontend/src/router/gateway.ts) · [调度发布](../src/settings/gateway_policy.rs) · [存储与排班](../src/settings/gateway_policy/repo.rs) · [请求规则](../src/settings/gateway_rules.rs) |
| 为什么选择这个账号？ | [候选选择](../src/gateway-core/src/account.rs) · [等待队列](../src/gateway-core/src/concurrency.rs) · [策略说明](openai-gateway.md) |
| 在哪里发送、切换或停止？ | [Call::prepare、Dispatch::exchange、OpenAiHttp::replace](../src/personal_keys/gateway/responses_ws/http/dispatch.rs) · [重试决策](../src/gateway-core/src/engine.rs) |
| 何时交付内容和扣费？ | [SSE](../src/personal_keys/gateway/responses_ws/http/stream.rs) · [用量持久化](../src/personal_keys/gateway/responses_ws/paid.rs) · [结算和恢复](../src/personal_keys/gateway/settlement.rs) |
| 后台如何查询？ | [用量视图](../migrations/0464_account_archive.sql) · [列表查询](../src/usage_history/admin/repo.rs) · [统计缓存](../src/usage_history/admin/stats_cache.rs) · [请求明细与统计](../frontend/src/views/admin/gateway/TrafficRecords.tsx) · [单次请求详情](../frontend/src/views/admin/gateway/TrafficRequestDialog.tsx) |

其他入口各有独立的生命周期。图片请求见[图片调度](../src/personal_keys/gateway/images/dispatch.rs)，WebSocket 见[按轮处理](../src/personal_keys/gateway/responses_ws/wire.rs)，Live 见[建会入口](../src/personal_keys/gateway/live.rs)。
