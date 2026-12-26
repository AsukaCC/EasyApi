# EasyApi 迁移验收报告

本文件保留 2026-12-16 的迁移检查与当时的结论。已移除文件链接到对应的 Git 历史，未归档的文件标明原路径。当前功能见[页面功能树](page-tree.md)，后续检查见[测试记录](test-report.md)。

## 2026-12-16 固定版交付结论

**合成数据迁移演练通过 3/3，余 0，100.0%。运营数据尚未切换。** 本结论覆盖 EasySub2api v0.0.103（`895bbb145330b837e5bee817749dda7a13326dac`）到 EasyApi SQLite 0461 的本地演练。源端使用一次性 PostgreSQL 16、Redis 7.4 和固定版导出的账号与代理。迁移读取只读快照，测试脚本只在隔离源中准备、破坏和还原夹具。旧库真实行数、停机时间、生产差额和外部服务状态仍须在实际切换前核验。真实 OpenAI 文本联测单列，未将真实账号作为迁移样本。

| 验收任务 | 核对结果 | 证据 |
| --- | --- | --- |
| 独立候选与恢复 | 333 条源迁移，未知校验链拒绝。分别核对静默表缺失和无权限、复制记录、重置回执、同邮箱不同用户，独立重建及恢复库通过完整性与外键检查 | [候选专项](#2026-12-16-固定上游候选库恢复专项)，1/1 通过 |
| 面板用户与个人 Key | 第 21 次完成重跑、冲突及损坏回滚、密码与 MFA、权限、钱包和订阅核对。强杀后在另一目录恢复，重新登录核验待处理记录和幂等性 | [默认演练](test-report.md#2026-12-16-openai-重试与隐私筛选)，1/1 通过 |
| 账号与代理联合恢复 | 第 22 次发现调度并发和保护上限联动，第 23 次复核两值及其余字段。原管理员导入固定 Go 导出文件，核对代理回退、分组顺序、倍率、个人 Key 与恢复后凭据 | [组合演练](test-report.md#2026-12-16-归档账号只读与-openai-用量刷新)，1/1 通过 |

第 25 次用 `easyapi-next26-check:local` 重跑下方联合命令。333 条源迁移、面板与账号代理合并验证、重跑及恢复通过 1/1，余 0（100.0%）。同场景累计仍为 3/3，余 0（100.0%）。[第 25 次复测](test-report.md#rust-第-87-轮及迁移复测)

第 24 次复测使用 `easyapi-real-check:local`（`95dddf5fc2df`）及下方组合参数。合成源的身份与 MFA、个人 Key 和分组顺序、倍率、账号和代理、支付及钱包、订阅、归档冲突、重跑与恢复均通过，脚本退出 0。该轮 1/1，余 0（100.0%），累计仍为 3/3。后续 Docker 18 沿用相同服务二进制及 SQLite 版本。[测试记录](test-report.md#2026-12-16-docker-17-与工作区复测)

### 数据去向和差额处理

- 平台用户、身份、分组、个人 Key 和期初钱包按源 UUID 分别预检和暂存。保留禁用、归档及同邮箱不同身份。候选校验通过后才可发布。未核准管理员、来源冲突、归档损坏或余额不符时停止，不创建替代管理员或重置验证因素。
- 上游账号和代理独立导入。普通 JSON 不含完整旧分组关系。依赖源绑定的资料须用匹配的来源清单和备份恢复。跳过的影子账号保持未导入，须单独核对父子关系。混合备份可按授权导出，敏感导出保留二次验证。SQLite [0460](../migrations/0460_openai_only.sql) 和 [0461](../migrations/0461_openai_groups.sql) 收窄运行视图，原表、Composite 路由、旧 Key、关联和流水保留。旧 Key 不自动转入 OpenAI。
- 合成样本逐项核对 12 个 MCP 授权字段、5 个钱包字段、6 条冻结、4 条分配、2 条支付退款和 6 条授权记录。保留 2 条孤儿预留及冻结差异。分配不相符的管理员调账被拒绝，普通用户调账重放只记一次。差额按记录保留供人工复核，不能把演练结果当作运营库已平账。
- 旧 Live 账务和归档按来源核查。新通话需要设备证明、建会、双向控制和终态计费，仍未通过。未自动启用可选模块。外部支付、邮箱等生产回调及独立浏览器扩展选项不计入本次三项迁移结论。

### 复现和切换条件

用 [迁移演练脚本](../scripts/smoke-legacy-users.py) 创建隔离源。准备 `cargo build --locked --features legacy-postgres --bins` 的同版两个二进制。若设置 `CARGO_TARGET_DIR`，脚本须使用相同目录。默认和组合演练的原镜像为 `easyapi-openai-check:local`。`PROXY_GO_TEST` 指向在固定上游 `backend/internal/handler/admin` 用 Go overlay 加载 [导出夹具](../scripts/legacy_proxy_wire_test.go) 后以 `go test -c` 生成的测试程序。

```sh
python3 scripts/smoke-legacy-users.py ../EasySub2api --candidate-core
python3 scripts/smoke-legacy-users.py ../EasySub2api --candidate-image easyapi-openai-check:local
python3 scripts/smoke-legacy-users.py ../EasySub2api --candidate-image easyapi-openai-check:local \
  --proxy-go-test "$PROXY_GO_TEST" --account-rates --admin-user-keys --email-blacklist --ordered-key-groups
```

1. 切换前停止新写入并排空请求、后台作业和回调，冻结同一恢复点的源库与 Redis。记录未决请求、订单和订阅队列，保存旧镜像与一致性备份。数据库和配套密钥分开保管。预留压缩包、展开库和独立恢复目录空间。
2. 在副本上完成预检、构建、重复运行和授权导入。新候选使用自己的密钥。按来源、所有者、状态、精确金额与时间逐项核对，确认外键、权限、恢复登录、原 Key 和重复提交。后台任务可在启动时写入，验证只使用独立恢复副本。差额没有处置结论时不切流。
3. 回退时先停新写入，另存恢复点后的请求、支付、退款、用量、钱包及权益变化。恢复旧版镜像与该恢复点对应的库和密钥，在隔离目录重新核验。按幂等标识逐笔核对新增和未决账务，禁止直接用旧程序打开新库或批量重放。核准后再恢复流量，保留原始证据。

以下为分轮记录。早期“待演练”仅在上文明确列出复测证据的范围内更新。

## 2026-12-16 两类导入与恢复核验

第 21 次默认完整演练通过 1/1，余 0（100.0%）。执行 `python3 scripts/smoke-legacy-users.py ../EasySub2api --candidate-image easyapi-openai-check:local`。使用 PostgreSQL 16 合成源的独立模板副本验证面板，与原两行冲突和损坏回滚样本隔离。Redis 7.4 与对应快照配对。两个独立候选的快照、外键、MCP 12 个字段、原始密码和 TOTP、个人密钥、订阅队列、库存、用量及五个钱包字段已核对。强杀和异目录恢复后检查 6 条冻结、4 条分配、2 条支付退款和 6 条授权记录。混合分配有差额的管理员调账被拒，普通用户的调账回放未重复入账。未自动修复源数据差额。

第 22 次组合演练 0/1，余 1（0.0%）。使用固定上游 Go 导出器生成合成代理和账号，导入已迁移面板。批量更改并发时原生保护配置同步上限，旧断言只更新了外层字段。第 23 次按新旧上限和其余字段完全一致复测，组合演练通过 1/1，余 0（100.0%）。独立备份格式和导入重放已分别通过 4/4，余 0（100.0%）。两类导入、重跑、对账、强杀和恢复条件满足，迁移任务可交付。具体命令和逐项结果见[测试记录](test-report.md#2026-12-16-归档账号只读与-openai-用量刷新)。

本轮仅使用一次性环境，不包含运营数据切换、独立浏览器扩展选项和外部服务联测。SQLite 沿用 0461。恢复须使用匹配密钥及一致性备份，在空目录完成核验后再切换。回退保留切换前目录及对应镜像，先停止新写入并核对恢复点后新增的订单、余额、用量与订阅变动。

## 2026-12-16 固定上游候选库恢复专项

在 Docker 的 PostgreSQL 16 合成库执行固定提交 `895bbb145` 的 333 条 SQL。迁移 CLI 在同一只读、可重复读快照下工作。仅接受精确匹配的 333 条和旧版 `385a7400` 的 332 条校验链。合成库用删除 293 的登记行模拟旧链识别，仅证明旧链校验兼容。伪造第 334 条时已拒绝。未接触运营库和真实上游账号。

- `037_ops_alert_silences.sql` 全文执行会删除静默表。记录 `ops_alert_silences_table_present` 和实际行数。表存在但无权读取时中止，避免将缺少权限误报为空表。
- 复制操作归档先写数量，再按账号 ID 流式加密写入明细，写完复核条数。读取时核验每帧认证、目标行与清单。损坏或顺序异常中止生成。临时暂存文件无需跨版本升级。
- 第 9 次完整演练发现旧重置回执明细先于计数写入，读端首先校验数量帧而中止。修复后由同一只读事务先写数量再写明细，保留条数核对和每帧认证。专项中新增一条有效处理中回执和一条已过期回执，候选、独立重建与恢复库均只保留前者。旧重置接口继续关闭。复制账号的运行态验证改用 OpenAI，历史归档仍按原平台核对。
- `python3 scripts/smoke-legacy-users.py ../EasySub2api --candidate-core` 通过。空归档、含两条有效复制和一条静默的归档、独立重建分别用 `easyapi restore` 恢复。两名同邮箱但有效状态不同的用户保留。每份库均通过完整性与外键检查。此专项 1/1，余 0（100.0%）。完整演练与明细见[测试报告](test-report.md#2026-12-16-管理端交互与迁移复测)。

第 10 次复测通过历史重置归档后停在工单可见性。固定版迁移 240 默认隐藏工单，合成源现在明确开启显示。第 11 次通过该检查及两个候选库的 MCP 授权字段核对，随后发现脚本误用优惠码和使用明细的快照下标。改为分别核对源记录数、全部用户 ID 集合及两份库的外键，并逐查询对比两个独立快照。诊断只输出查询序号。完整演练 0/1，余 1（0.0%）。[复测记录](test-report.md#2026-12-16-订阅布局和付费回执复测)

第 12 次通过独立重建逐查询比较、定时订阅、强杀异目录恢复和订阅调整。批量分配夹具创建已退役的 Grok 组返回 400。第 13 次改为两个不同的合成用户在 OpenAI 组内分配，并在重启后核对权益。原始归档和全量外键核对不变，只有运行态列表按 OpenAI 筛选。[演练明细](test-report.md#2026-12-16-openai-候选和多轮结算复测)

第 13 次新建用户继承了合成源的默认订阅，批量结果不一致。第 14 次仅在一次性恢复分支停用新用户默认订阅并核对空权益，批量和重新登录恢复通过。库存四个计划、十二条订单关联与源库相符，两项孤儿预留和一处冻结差异保持原值，未自动平账。钉钉和 SMTP 脱敏检查因 Python 局部变量遮蔽未完成，已分开命名后启动第 15 次演练。完整演练 0/1，余 1（0.0%）。[测试记录](test-report.md#2026-12-16-历史权益与账号批量更新)

第 15 次通过钉钉与 SMTP 检查，资料脱敏断言遇到 Decimal 序列化错误。第 16 次仅调整脱敏比较，通过后发现概览预期混用了日表和明细。第 17 次修正统计来源，普通概览通过，管理员日表使用了错误的请求数列名。改用固定上游列 `admin_requests` 后在新镜像 `0e34415db580` 启动第 18 次。三类概览、趋势、排行榜、用量权限通过，退役路径空 404 与旧脚本预期不一致。第 19 次保留源库混合记录，改按退役路径空 404、OpenAI 目录、未启用 Messages 时拒绝且余额不变核验。详情见[后端回归与迁移用量对账](test-report.md#2026-12-16-后端回归与迁移用量对账)。

第 19 次通过退役入口、模型目录、用量权限和异目录恢复。脚本错误地把已对平的普通用户当作冻结分配有差额的用户。第 20 次以实际存在差额的管理员验证调账拒绝，普通用户在独立恢复分支验证成功入账与重放。账本、归档、MFA 和清理通过，随后恢复两行源样本时 SQL 失败，未记录 SQL 文本或原始行。第 21 次改为从 PostgreSQL 合成库复制 `panel_rehearsal`，分别运行候选服务和原库冲突验证，镜像 `a6be19bd20d7`。详见[分轮结果](test-report.md#2026-12-16-openai-重试与隐私筛选)。

同一镜像使用临时卷独立完成面板备份创建、错误密码拒绝、异步恢复及旧会话撤销。macOS 使用独立租约避免解压期间锁住 SQLite，Docker 只读根目录用数据卷存放临时文件。需为未压缩数据库与压缩包同时留出空间。未引入新迁移。

旧组保留原平台文本，不批量改名或重新授权。未删除的历史 `OpenAI`、`OPENAI` 有效或暂停订阅按原到期时刻阻止提前发放。旧 Composite 不参与阻塞。三种情况在隔离 Docker 停机写入后重启核验通过，3/3，余 0（100.0%）。回退到不兼容大小写的旧程序前，须先核对仍有效的非小写 OpenAI 订阅与待发放队列，避免权益重叠。

迁移相关改动涉及独立 CLI 和首次安装时的默认组初始化，原有安装、旧组和个人 Key 不重绑。未增加 SQLite 迁移。回退时保留源快照、配套密钥与原库，丢弃未发布候选，旧 CLI 在旧版匹配的迁移链上运行。原生安装如需撤销，先核对新建组上的密钥与账务，不直接改变平台。

**2026-12-16 · SQLite 0461**　[迁移脚本](../migrations/0461_openai_groups.sql)只重建 `managed_groups` 视图。原始分组、复合路由、账号绑定、Key 和流水保留。旧组不自动转换，需使用服务时由管理员核对后另行配置 OpenAI 分组及授权。独立 Docker 空库、0459 和 0460 升级通过定向检查，旧组 Key 调用模型列表被拒绝。未在实际实例执行。切换前排空请求并备份，回退使用升级前镜像及配套数据库和密钥，核对新增账务。[定向证据](test-report.md#2026-12-16-openai-分组定向回归)

**2026-12-15 · SQLite 0460**　[迁移脚本](../migrations/0460_openai_only.sql)重建运行账号视图并增加分组视图。保留原表中的所有账号、分组、Key 和历史数据。独立 Docker 空库和从 0459 升级均通过定向检查。升级后 OpenAI 可见，旧分组 Key 请求模型列表得到 403，混合导出仍包含两个平台。`legacy-postgres` 下 `easyapi-users` 编译检查通过。真实旧库全量重跑、金额对账和还原尚未执行。回退需要排空请求，恢复升级前镜像与数据库备份，保留独立密钥并核对切换期间新增流水。[定向测试](test-report.md#2026-12-15-openai-单平台定向回归)

Live 待结算归档按源库和通话摘要定位。同一归档帧重复提交时，核对索引、回执状态及解密内容；完全一致可重用原密文，冲突则回滚本次写入。此项只涉及历史证据归档，沿用 SQLite 0455。[归档事务](../src/personal_keys/gateway/live/billing_archive.rs)

**Live 并发槽位到期边界。** 三个集合的心跳均有效时，任一集合剩余 0 毫秒即将该共享租约计为过期。独立盘点时该集合的成员也按过期统计。剩余 1 毫秒按该毫秒截断，永久集合仍受其他集合及心跳期限约束。复用同一冻结快照即可重做盘点。SQLite 沿用 0455。[共享租约](../src/bin/easyapi-users/live_cache/leases.rs) · [独立成员](../src/bin/easyapi-users/live_cache/slots.rs)

旧站最低余额按 `EASYAPI_MINIMUM_BALANCE_RESERVE`、`BILLING_MINIMUM_BALANCE_RESERVE`、YAML `billing.minimum_balance_reserve` 顺序取首个配置，缺省为 0.000001。旧站门槛介于两个可表示余额之间时取上界。切换演练须用同一组临界余额请求对照。SQLite 版本仍为 0455；回退到前一服务版本时，用 EasyApi 环境变量显式指定等效的八位小数门槛。[启动入口](../src/main.rs)

**Live 按时长结算的费用明细（待 Docker 演练）。** 报告字段 `live_cache_audit.matched_usage_with_token_or_image_costs` 统计匹配到唯一用量、但其文本、缓存或图片费用未能确认为全零的通话。已扣费待补关的通话遇到这类源记录时保留待对账资料。若源端明细全零，安装时仍逐项读取候选库中的十进制数，零值缺失或混入其他费用都会回滚本次补关事务。可从同一冻结快照重做候选库。沿用 SQLite 0455，本次只更新迁移工具；回退工具后重做候选库会采用旧版校验。[源端统计](../src/bin/easyapi-users/live_cache.rs) · [候选库事务](../src/bin/easyapi-users/live_cache/identities.rs)

**SQLite 0455 · 账号与分组的关联创建时间（待演练）。** 带来源清单的父账号和已选择恢复的影子账号首次绑定时写入 PostgreSQL `account_groups.created_at` 的微秒值。预检的 `created_at_changed` 统计两边都存在、但时间不同或目标时间未知的关联；普通账号备份 JSON 本身不包含旧站分组关系。SQLite 0454 及之前已写入的本地绑定无法区分旧绑定与管理员后来重建的同名绑定，升级后时间为 null。如需从旧站还原这些时间，可从同一冻结源快照重新制作候选库。重跑已有绑定只对账，保留管理员后续调整。新建或重新绑定时记录本地创建时间，修改优先级保留原时间。回退到 0454 时停写、保存升级后的数据，再恢复升级前的 SQLite 一致备份和配套密钥。[数据库升级](../migrations/0455_account_group_created.sql) · [导入及预检](../src/accounts/import/groups.rs) · [汇总脚本](../scripts/import-account-backup.py)

**OpenAI Live 已扣费通话恢复（待 Docker 演练）。** 在写入候选库的关闭记录前，迁移器逐笔核对与源库完全相同的微秒时间、原请求与上游模型、用户倍率、账号倍率、账号统计成本和账号计费点数。固定版 Live 以通话模型作为请求模型，上游模型字段为空。源端已记录矛盾模型时，保留账务资料待核对；旧记录缺少请求模型时保留其空值。价格使用精确十进制比较，账号成本未设置与显式零分别处理。字段不符时整个安装事务回滚，待修复候选历史后可从原快照重跑。使用 SQLite 0454，数据库结构无升级。旧版迁移器仅执行此前已有的恢复校验，回退演练使用切换前备份及对应密钥。[源库读取](../src/bin/easyapi-users/live_cache.rs) · [候选库核对](../src/bin/easyapi-users/live_cache/identities.rs)

**管理员编辑等级规则（待 Docker 核对）。** 本批沿用 SQLite 0454。原档位在编辑前保留迁入时间。只改规则名称也会刷新档位的创建和更新时间，档位 ID 和已保存的四位倍率保留。若需恢复编辑前的档位时间，须从编辑前备份核对恢复。待用同一旧库快照核对未编辑、已编辑、恢复后三个状态。[规则更新](https://github.com/AsukaCC/EasyApi/blob/f23233d4dd4f2b13b78291207f1238072dcc041a/src/user_directory/levels/rules.rs) · [倍率持久化](https://github.com/AsukaCC/EasyApi/blob/f23233d4dd4f2b13b78291207f1238072dcc041a/src/user_directory/levels/tiers.rs)

**SQLite 0454 · 用户等级消费窗口（待演练）。** 新导入从同一只读 PostgreSQL 快照提取最近 768 小时及之后的正消费，为最长 30 个本地日历日保留足够明细。投影写入时逐行对照事件 ID、用户、时间及金额文本，再核对总行数。运行时仅计算落入实际规则窗口的消费。私有演练和上线服务读取同一 `EASYAPI_TIMEZONE`，默认 `Asia/Shanghai`。从 0453 升级时，0454 从有已核对清单的历史明细补回缺少的事件 ID，保留源金额的小数文本及已有记录。只有旧消费投影、缺少历史清单或明细的实例，需从对应源快照重新制作候选库，才能核对缺失时段。升级前保留数据库和配套密钥；回退时停写，核对升级后的账务后恢复对应备份。待 Docker 对照回拨日前后的等级、额度及选价。[导入](../src/bin/easyapi-users/access.rs) · [版本升级](../migrations/0454_level_spend_window.sql)

**分组动态折扣与在途报价（待 Docker 演练）。** 旧分组的绝对窗口按固定 Go 服务读取，UTC 起点继续用作个人用量计数键。旧共享额度在个人额度缺失或非正时作为每人的限额。SQLite 版本仍为 0453。新程序可继续结算旧整数额度快照，0 表示不限额。对于正数但入账取整后为零的额度，新程序将快照的额度写成 JSON null，旧程序无法读取该快照。回退前应先结清这些请求并对账，或使用切换前的数据库与对应密钥恢复。待核对同一源快照迁入后规则状态、个人额度和实收。[规则读取](../src/groups/rates.rs) · [结算](../src/personal_keys/gateway/settlement/dynamic.rs)

**分组日汇总 / 时区在午夜变化。** 旧站已发布的日期、金额、时区与截止日期仍按源快照导入。读取时，截止日期处的重复午夜取较晚的 UTC 时刻；午夜缺失时按跳变前偏移转换。若源库恰好以重复午夜为截止日，较早的那段重复时间尚未进入日汇总，也早于明细读取起点；应分别对照源快照当时的显示值和该日回填后的完整金额。后续回填按明细的实际本地日期重算，保留截止日期之前仍在保留范围内的日汇总。升级沿用 SQLite 0453；早期 Rust 实例已经生成且位于当前回填范围之前的日汇总，需要与同一组的历史明细核对，本次升级不会自动重算这些日期。若降级，受影响日期的页面统计会恢复旧算法。[明细查询](../src/usage_history/admin/group_summary.rs) · [回填实现](../src/usage_history/admin/group_summary/rollup.rs)

**旧库分组每日实收。** 候选库按日期及分组 ID 读回所有日汇总，逐行金额参与整份结果的 SHA-256 核对，同时核对源实例、汇总截止日、最早保留时间、时区和行数。若两个分组的金额互换，即使总额、行数相同，也会在提交历史用量事务前报错。可从同一份源快照重新生成候选库。沿用 SQLite 0453，回退导入工具将失去此项写后核对。真实 PG 到 SQLite 演练待执行。[导入与读回](../src/bin/easyapi-users/archive/rollups.rs)

**OpenAI Live 回执含有视频计量。** 已有扣费记录且用量归属相符时，视频数量非零、分辨率或视频时长有值的记录继续留待对账。报告字段 `live_cache_audit.matched_usage_with_video_meter` 统计具有单条归属匹配用量且含视频计量的通话。候选库出现源回执没有的视频计量时，补关与释放名额的事务整批回滚。旧版源库完全没有这三列时，仍可导入。SQLite 沿用 0453，回退工具会失去该项回执校验。[源库检查](../src/bin/easyapi-users/live_cache.rs) · [历史用量导入](../src/bin/easyapi-users/archive.rs)

**旧账号 ZIP 的大小写与回执丢失。** `--check-only`、`--check-target` 和正式导入在读取整包时都核对已知字段。标量包头遇到 null 沿用前值；账号与代理的已知字段遇到相同或大小写不同的重复拼写时，工具输出来源账号 UUID 并在首个 HTTP 请求前停止。准备发送每条请求前，工具对再次读出的成员字节复核 SHA-256，再原样提交。正式请求如果失去响应，保留已打印的映射，用同一 ZIP、目标和管理员身份重跑。工具重复发送同一请求键和正文，服务通过持久来源绑定核对目标账号。此处更改 CLI 和待验用例，无 SQLite 升级；回退工具会恢复原本地预检及错误提示。重跑对账待 Docker 演练。[导入 CLI](../scripts/import-account-backup.py) · [来源绑定事务](../src/accounts/import.rs)

**本机恢复中断与重试。** Linux 和 macOS 使用 `easyapi restore SNAPSHOT NEW_DATA_DIR` 时，只有数据库通过完整性、外键、迁移链和密钥指纹校验并完成会话清理后，最终数据目录才会出现。发布前强制退出可能留下 `.easyapi-restore-*` 工作目录，其中可能含有明文业务数据。使用原快照、原密钥和仍不存在的目标重试。若已发布后父目录同步报错，先核对最终目录中的库、余额、角色和授权组，再决定后续操作。SQLite 沿用 0453，回退应用会恢复先创建目标目录再安放数据库的行为。本项尚待 Docker 恢复演练。[操作命令](../README.md#本机备份与恢复) · [恢复与并发测试](../tests/backup.rs)

**迁入的 Gemini Google One 账号。** 旧实例超过 1,000 个 Gemini OAuth 账号时，恢复后应分别核对空选择批量刷新和显式指定页外账号。原访问令牌、代理关联及历史 Drive 用量参与写回校验。SQLite 沿用 0453。回退应用后，空选择会再次扩大至前 10,000 个账号，并恢复对自定义管理 Key 的旧限制。写回与批量选择（旧路径 `src/accounts/gemini_oauth/tier_refresh.rs`）

**迁入的管理 Key 与账号批量刷新。** 恢复演练须检查旧自定义 Key 的完整权限及撤销状态。批次按账号提交，在执行中撤销 Key，已提交的轮换会保留，尚未获准写回的账号保留旧凭据。若供应商已使旧令牌失效，则需重新授权该账号。沿用 SQLite 0453；回退应用会恢复原先批量入口对自定义 Key 的限制。[逐账号事务](../src/accounts/refresh.rs) · [批次权限](../src/accounts/batch_refresh.rs)

**迁入的 OpenAI 账号与完整权限管理 Key。** SQLite 版本沿用 0453。恢复实例后，需核对旧 Key 的完整权限、撤销状态和旧账号的代理关联。如果供应商已消耗旧刷新令牌，但管理 Key 在首次本地写回前被撤销，或服务进程在该次提交前退出，管理员可能需要重新授权账号。仅 HTTP 客户端断开时，仍在运行的服务会继续处理已开始的轮换。回退应用会恢复旧版的专属入口权限和断连行为。[写回及权限复核](../src/accounts/refresh.rs)

**旧管理 Key 的单账号刷新规则。** 恢复实例沿用迁入的规则、账号类型和分组关系。通用刷新入口按当前关联授权，每次写回前再次核对。若供应商已轮换令牌，账号在保存前移出授权组，本地保留先前凭据；供应商作废原令牌时需要有权管理员重新授权。SQLite 沿用 0453，回退程序会恢复旧版对受限调用的处理。旧库恢复后需用同一把 Key 分别核对组内和组外账号。[权限表](../src/auth/scoped.rs) · [账号范围](../src/accounts/edit/scoped.rs)

**旧管理 Key 与 Grok 令牌刷新。** 已迁入的自定义管理 Key 沿用存储的策略、来源 IP 限制及撤销状态。具有完整权限的 Key 现在可使用两个 Grok 刷新入口。若在上游已经轮换令牌后、本地保存前撤销该 Key，操作会被拒绝；原令牌若已由供应商作废，需要有权管理员重新授权该账号。SQLite 沿用 0453，程序回退会恢复旧版的调用权限范围。旧 Key 在恢复实例上的行为待 Docker 演练。[管理 Key 校验](../src/auth/scoped.rs) · [账号刷新事务](../src/accounts/refresh.rs)

**旧账号包重试与 SQLite 0453。** 带来源清单的导入先用原始包字节核验 SHA-256，再核对源账号类型及资料。升级前使用小写代理字段的请求沿用原回执；账号字段原有拼写参与本机请求摘要。旧版忽略过非小写代理字段时，重试可能返回 409。遇到该结果，按源文件、旧批次结果和目标代理关联对账，确认尚缺的记录后另行提交。降级前保留原始文件和回执：旧程序重试这类批次时可能把已写入的代理解码成另一条记录。本次无需变更数据库结构。重跑、对账及恢复待 Docker 演练。[请求身份处理](../src/accounts/import.rs) · [旧站回执](../src/accounts/import/legacy.rs)

**管理员 OAuth 临时会话。** 本轮沿用 SQLite 0453 及现有到期索引。使用同一数据库重启后，首次后台扫描可以回收停机期间过期的 Grok、Gemini 和 Antigravity 授权会话。通过 EasyApi 备份恢复时，备份流程会清除这三类临时会话，尚在授权页的管理员需重新发起授权。本轮回退可沿用同版本数据库；已清除的过期会话继续按原流程重新申请。[清理任务](../src/accounts/oauth_expiry.rs) · [备份处理](../src/backup.rs)

**SQLite 0453 / 候选库历史用量。** 从 0452 升级时，为请求标识符合 Live 摘要格式的历史用量建立非唯一索引和查询视图。相同摘要的记录全部保留。补关只接受唯一匹配的历史用量；同一 Key 的其他用量和跨 Key 的 Live 用量会阻止补关及租约释放。跨 Key 的普通请求允许复用请求标识。试算汇总中的 `candidate_usage_without_receipt` 是待核对通话数的子集，表示源端未观察到账务证据、候选库仅命中历史用量。回退到 0452 前，先核对升级后的写入，再恢复升级前配对的 SQLite 备份和密钥。升级与恢复待 Docker 演练。[迁移脚本](../migrations/0453_live_usage_request_lookup.sql) · [升级用例](../tests/session_upgrade.rs)

**旧账号或代理 JSON 包头。** 导入器读取六个固定版包头字段时接受混合大小写。带来源清单的请求继续用原始数据字节校验 SHA-256，迁入 Go 回执按原字段顺序重建指纹。普通包内的空记录进入行级错误统计。来源绑定的单账号导入仍须满足整批成功条件。SQLite 沿用 0452，无数据库升级或回退步骤。重放及恢复待 Docker 演练。[包头](../src/proxies/dto.rs) · [回执核验](../src/accounts/import/legacy.rs)

**SQLite 0452 / Live 通话在另一把 Key 下有扣费回执。** 从 0451 升级会为账务去重表的 `request_tag` 建立普通索引，两把 Key 下相同的请求标识都可保留。若源数据只有其他 Key 的回执，未决记录归入 `unknown`；本 Key 已有用量或回执的，归入 `observed`。两种情况均保留对账资料。若安装时才发现其他 Key 的冲突，整批补关事务回滚。回退到 0451 时，先对账升级后的写入，再恢复升级前配对的数据库与密钥。[索引](../migrations/0452_live_billing_receipt_lookup.sql) · [安装复核](../src/bin/easyapi-users/live_cache/identities.rs)

**SQLite 0451 / Grok 独立搜索。** 从 0450 升级时，已有网页搜索和 X 搜索回执保留标准模式及原钱包预留。新受理的简易模式请求保存计费模式与窗口开关，恢复流程据此处理已计量请求。回退前按请求 ID 核对切换期间的用量、钱包及 Key 窗口，再恢复升级前的 SQLite 备份与配对密钥。[0451 迁移](../migrations/0451_grok_search_simple_billing.sql) · [升级用例](../tests/session_upgrade.rs)

**SQLite 0450 / Grok 语音回执。** 从 0449 升级后，已有语音请求沿用原标准计费与钱包预留。新受理的简易模式语音回执记录准入模式和窗口计量开关，结算中断后可由启动恢复流程重跑。回退时核对切换期间的语音用量、Key 窗口及钱包流水，再恢复升级前配对的数据库与密钥。0449 升级和中断恢复演练待 Docker。[迁移脚本](../migrations/0450_grok_voice_simple_billing.sql) · [升级用例](../tests/session_upgrade.rs)

**普通账号 JSON 的迁移预检。** 使用有账号导入权限的管理员身份，将原界面的请求体（含 `data.accounts`、`data.proxies` 和原分组绑定选项）提交到 `POST /api/v1/admin/accounts/data/preflight`。如计划使用幂等键，预检和导入传同一键。在目标库状态相同的条件下，比对预检的 `data.result` 与正式导入的 `data`。若 `would_replay` 为真，计数属于先前回执；部分旧成功回执只有空对象。预检本身会释放写事务，正式提交时会重新读取当前库。SQLite 沿用 0449，无新增升级或回退步骤。[导入与回滚](../src/accounts/import.rs) · [旧回执核验](../src/accounts/import/legacy.rs)

**SQLite 0449 / 已入账 Live 通话的关闭凭据。** 从 0448 升级会创建 `live_unmapped_closures`，既有未决记录保留原状态。要恢复旧候选库中仅标记为 observed 的通话，从配对的 PostgreSQL、Redis 快照重做候选库，以取得可核对的用量和去重回执。补关时保存来源、通话摘要、用量 ID、原用户、Key、账号和可取得的入口组，并回读核对。只有唯一归属的活跃租约名额可因补关而释放。回退使用切换前备份及配套密钥，并核对切换期间的通话、收款与租约。迁移恢复演练待 Docker。[0449 迁移](../migrations/0449_live_unmapped_closures.sql) · [安装与核对](../src/bin/easyapi-users/live_cache/identities.rs)

**SQLite 0448 / 切换时仍待付的充值单。** 切换前保留原支付实例 ID、渠道配置和商户订单号。按原实例补录商户密钥后，再从会员核验或签名回调入口确认收款。空快照且无实例 ID 的订单需要唯一匹配的历史渠道。保留商户号作为查单依据，用原币种和精确实收核对付款，按订单关联本金、赠金与返利。回退前暂停收款处理，先核对切换后新增的第三方实收、付款审计与积分流水，恢复配对的数据库及密钥后补核期间回执。本次沿用 0448，实际恢复结果待 Docker 演练。[渠道绑定](../src/user_directory/payment_orders/provider_binding.rs) · [履约对账](../src/user_directory/payment_orders/fulfillment/imported_recharge.rs)

**SQLite 0448 / 恢复旧充值单的部分入账。** 订单投影从同一 PostgreSQL 快照保存关联充值码的 ID、使用状态及使用人是否与订单一致，随加密订单写入候选库。恢复时按订单号与旧幂等键核对本金、赠金，累计充值额只增加此次新入账部分。旧候选库的订单带充值码但缺少核销证据时，如果仍有金额待发，应从配对源副本重新制作候选库。库结构沿用 0448。回退时先停止履约，核对切换后新增的充值流水、赠金批次和返利，再恢复同一时点的 SQLite 与密钥。[订单投影](../src/bin/easyapi-users/payment_orders/projection.rs) · [源账核对](../src/user_directory/payment_orders/fulfillment/imported_recharge.rs)

**SQLite 0448 / 旧 Live 通话的未决费用。** 从同一时点配对的 PostgreSQL、Redis 副本重新生成候选库，可取得新增的 `normal_mode_postings` 和 `simple_mode_postings`。按原运行模式读取对应一组。每笔通话独立使用快照中的余额与个人额度，合计值不能用作多笔依次扣款的切换余额。普通模式若需向失效订阅记正额，则整笔计入 `unavailable_quotes`；金额无法确定时保留待核状态。试算无数据库结构升级或账务写入，回退沿用原候选库及配套密钥。待 Docker 演练。[报价与资金来源](../src/personal_keys/gateway/live/price_preview.rs) · [分项汇总](../src/personal_keys/gateway/live/price_preview/postings.rs)

**SQLite 0448 / 已结算 Live 通话的回执对账。** 候选库先导入历史用量与计费去重记录，再补关已在源站结算的通话。每笔补关按同源指纹、用量行、身份与金额核对，实收为零的补关数计入 finalized_after_source_billing.installed_with_zero_actual_cost。matched_usage_with_token_or_image_counts 记录身份匹配但 Token 或图片计数异常的笔数。候选回执冲突时停止制作候选库，补关及关联名额释放随事务回滚；从配对的源副本重新演练。表结构沿用 0448，已有候选库需重建以取得此次核对结果。[导入顺序](../src/bin/easyapi-users/candidate.rs) · [逐笔核对](../src/bin/easyapi-users/live_cache/identities.rs)

**SQLite 0448 / 恢复已审批的本地退款。** 继续读取原加密工单中的渠道绑定，无须重写旧工单。恢复候选库后，先核对实际渠道配置、退款的提交时间和渠道回执。若提交后更换商户，仍须在原商户核对同一退款；若审批后、提交前已确定失败，则核对工单失败事件及对应积分释放流水。回退前停派发并对账，再恢复同一时点的数据库和密钥。待 Docker 演练。[工单恢复](../src/user_directory/payment_orders/ticket_refund/dispatch.rs)

**SQLite 0448 / 迁入退款的实例配置。** 仅有脱敏渠道目录时无法检查原凭据，退款保留到补录后处理。有完整本地配置时，恢复流程按原订单商户快照及是否已经提交决定能否释放冻结。回退前须将已释放的冻结单和退款失败流水与切换后快照对账。本项沿用已有表结构，待 Docker 恢复演练。[迁入退款事务](../src/user_directory/payment_orders/imported_refund.rs)

**SQLite 0448 / 退款恢复期间中断。** 本地认领保存在已有加密退款记录，旧候选库缺少该字段时可以首次认领。恢复服务在两分钟认领期结束后使用原渠道和原退款请求编号查询。查单重试保留源提交时间，Stripe 的幂等期限沿用原起点。回退前停派发和查单，逐笔对照渠道回执、订单退款状态与冻结积分，保存切换后记录，再恢复配对备份和密钥。沿用 0448 表结构。[加密记录](../src/user_directory/payment_orders/refund_recovery.rs) · [恢复逻辑](../src/user_directory/payment_orders/imported_refund.rs)

**SQLite 0448 / 迁入退款的渠道归属。** 迁入的 RESERVED 退款在首次本地提交时记录原渠道；已在源端提交的 SUBMITTING、PENDING 退款在首次可执行的本地查询前封存渠道资料。重启后按同一渠道核对，写入回执前复核退款版本。首次查询保留源提交时间，供 Stripe 的重试期限检查。既有 Airwallex、支付宝恢复记录沿用原字段。无结构升级；回退前停退款派发和恢复任务，核对已发出的退款请求、渠道回执和冻结积分，保存新增记录后恢复同一时点的数据库及配套密钥。[恢复实现](../src/user_directory/payment_orders/imported_refund.rs)

**SQLite 0448 / 已归档身份的 Live 关闭记录。** 重新从配对的 PostgreSQL、Redis 副本生成候选库时，保留已确认关闭的通话与原用户、Key、分组的外键。原 Key 已软删除时，只有当所属用户一致、删除时间不早于唯一匹配用量、冻结计费归属与回执一致时才可恢复中断的关闭。目标身份行缺失时仍保留未决账务资料。核对 finalized_after_source_billing、各状态的 installed_after_key_group_change 及租约计数。沿用 0448，无结构升级。此前生成的候选库须从同一对源副本重新演练；回退可恢复切换前的候选库和配套密钥。[源库证据](../src/bin/easyapi-users/live_cache.rs) · [候选库投影](../src/bin/easyapi-users/live_cache/identities.rs)

**SQLite 0447 → 0448 / 到期释放钱包。** 升级在迁移事务内复制原取消释放流水，保留流水 ID、订单、冻结、用户、金额分桶、前后余额和时间，已有释放原因归为 `cancelled` 并继续关联原取消记录。升级后系统到期释放的原因是 `expired`，绑定原订单；管理员或会员取消的流水仍须有对应取消记录。开户余额、期初库存及原冻结在升级时沿用原值。切换后须对账同单的到期审计、库存释放、钱包释放及可能的迟到补扣，核对套餐权益数量。回退前停止工作线程、回调和订单写入，留存切换后新增资金与权益记录，再恢复同一时点的 0447 备份与配套密钥。带历史流水升级、空库初始化、重跑与恢复待 Docker。[升级脚本](../migrations/0448_expired_order_wallet_releases.sql) · [升级场景](../tests/session_upgrade.rs)

**SQLite 0447 / 旧订阅的外币收款、取消与补查。** 本批次复用 0447。来源币种与渠道快照均有值时须一致；旧候选缺少源字段时使用可核验的快照，缺少两处依据时保留待处理。Stripe 日元按整数最小单位核对，ISK、UGX 按渠道的百倍整数编码还原；Airwallex 三位小数付款按原精度记入审计。切换后，后台查单和前台取消均可能触发到账和权益发放。回退前停止回调、查单与订单写入，保存新增的支付、取消、库存、钱包和权益记录，并逐单核对渠道回执；恢复使用同一备份时点的数据库和配套密钥。实际恢复与重跑待 Docker 演练。[币种来源](../src/user_directory/payment_orders/provider_binding.rs) · [支付记录](../src/user_directory/payment_orders/record.rs)

**SQLite 0446 → 0447 / 已归档的取消订单。** 升级新增已删除取消订单的商户单号索引，调整渠道查询视图。旧订单的状态、删除时间、列表可见性和资金在升级时保持原值。渠道确认到账时，服务在同一事务中保存源删除时间至加密记录、清除当前删除标记、重封订单和写到账审计。本地归档按原事件时间恢复审计，保留归档行与库存释放记录。可在此前未保存源币种的候选库中使用可核对的人民币快照。回退至 0446 需停止受理，核对并保存切换后的订单、归档、权益、钱包和库存写入，再恢复升级前数据库与配套密钥。升级及恢复演练待 Docker。[升级脚本](../migrations/0447_reconcile_archived_payments.sql) · [升级用例](../tests/session_upgrade.rs)

**旧订阅订单 / 易支付渠道币种。** 新导入保留 PostgreSQL 原始 currency 字段于加密订单中，原页面的订阅展示币种沿用空字符串。易支付按人民币核对，源列为空时沿用渠道币种，显式非人民币或冲突快照阻止自动履约。此前生成的候选库若缺少原列，仅在快照能证明币种时可自动处理；若两处均无依据，应从固定来源重新生成候选库并核对，保留已写账务。此项复用 0446，回退时按下节完成对账和恢复。[导入投影](../src/bin/easyapi-users/payment_orders/projection.rs) · [币种判定](../src/user_directory/payment_orders/provider_binding.rs)

**SQLite 0445 → 0446 / 失败订单释放。** 升级复制现有捕获及补扣流水，并为每笔本地失败释放保留订单、套餐、时间和钱包分桶流水。源库的冻结、分摊及库存快照保留供对账。升级自身不会解冻或释放库存。回退须停止受理，保存并核对切换后新增的订单、卡权益、库存、钱包分桶及流水，再恢复升级前数据库和配套密钥。带捕获及补扣记录升级、重跑和恢复均待 Docker 演练。[升级脚本](../migrations/0446_failed_subscription_releases.sql) · [升级场景](../tests/session_upgrade.rs)

**SQLite 0444 → 0445 / 订阅冻结与迟到付款。** 升级新增迁入订阅的本地钱包流水，保留原冻结、分摊和历史交易。重试前按来源核对钱包、冻结、赠金和交易清单。捕获冻结从冻结桶扣除原分摊并把赠金分摊转入已花费。迟到补扣按订单查询历史幂等摘要、交易类型、归属及金额，摘要冲突时保留现场。无旧扣款时可依旧版规则使用赠金并形成充值透支。升级本身不会扣款。回退至 0444 须停止受理，保存并对账新增订单、权益、库存、钱包流水和赠金变动，配套恢复升级前数据库和密钥。带冻结升级及恢复待本地 Docker 演练。[升级脚本](../migrations/0445_imported_subscription_wallet.sql) · [升级用例](../tests/session_upgrade.rs)

**SQLite 0443 → 0444 / 迁入订阅履约。** 新增按订单唯一的库存消费记录。升级时原始库存、冻结数量及订阅期限均沿用，首次成功重试才写入消费记录、更新可售库存、修复缺失的卡并完成订单。旧站的原始库存快照继续用于对账。回退至 0443 须停止受理新订单，保存升级后新增的订单审计、卡及库存变化，并配套恢复升级前数据库与密钥。空库初始化、0443 升级、备份恢复及重跑均待 Docker 演练。[升级脚本](../migrations/0444_imported_subscription_inventory.sql) · [升级用例](../tests/session_upgrade.rs)

**通知语言 / 迁移后的更新。** 原库按用户 ID 和规范化邮箱摘要保存的偏好继续使用现有表。下单携带有效语言头时更新这两条记录，空白或缺失时继续使用迁入值。版本回退后旧程序仍能读取新保存的 `zh`、`en`。SQLite 版本沿用 0443。[旧格式导入](../src/bin/easyapi-users/notification_records.rs) · [偏好读写](../src/auth/send_code.rs)

**充值订单 / 历史付款日期索引。** SQLite 沿用 0443。导入或升级后的订单若缺少付款日期投影，或投影仍待回填，用户限额和实例用量继续读取加密订单内的时间及金额。已回填记录按本次统计起点筛选，实例用量另核对待支付订单的创建时间。回退上一版程序后恢复逐笔读取，订单、余额和日期投影均可继续使用。[用户每日限额](../src/user_directory/payment_orders/recharge_limit.rs) · [实例日用量](../src/user_directory/payment_orders/dispatch.rs)

**SQLite 0442 → 0443 / Live 控制状态。** 新导入逐笔保存 `source_controller`。原始控制者标识不落库。使用旧候选库及配套密钥启动时，服务从同一来源的加密归档核对通话摘要、用户、Key、分组、账号和起止时间，分批补录能核实的未关闭映射。旧库中无法确认的源状态保留 NULL。原库已关闭的映射与迁移时依据回执补关的映射可能具有相同的本地关闭时间，升级时不能据此推断源状态。回退时使用升级前的数据库备份及配套密钥，切回前另行保存并核对升级后的账务写入。空库、旧库升级和恢复演练待 Docker 验收。[迁移脚本](../migrations/0443_live_source_controller.sql) · [恢复条件](../src/personal_keys/gateway/live/source_controller.rs)

**Live 客户价格 / 动态费率。** 新字段 `live_cache_audit.pending_price_preview.candidate_customer_price` 统计已取得初始报价的通话。每通单独使用同一份候选库余额和个人规则计数，`amount` 为逐通普通计费报价之和，`personal_quota_usage` 为对应的账号侧额度用量之和。多通共享同一余额或额度时，实际入账顺序会影响可享折扣的金额。预检保留已有的 `before_dynamic_discounts` 和订阅归属分项。SQLite 仍为 0442，回退到上一版工具时报告省略这组字段。[价格计算](../src/personal_keys/gateway/live/price_preview/dynamic.rs)

**Live 待结算通话 / 账号侧金额。** 报告在 `live_cache_audit.pending_price_preview.account_usage` 汇总两类报价数、账号资料不足数和八位小数金额。统计范围为源采样时已到期、没有扣费回执且可取得客户报价的通话。缺少或置空账号倍率按零，负值按一，格式异常计入资料不足。余额、用量账本和租约均无写入；SQLite 沿用 0442，回退工具仅影响报告输出。[预检实现](../src/personal_keys/gateway/live/price_preview.rs) · [固定版账号规则](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/account_stats_pricing.go#L256)

**Live 迁移 / 通话编号和零价记录。** 未关闭通话的编号缺失或摘要不符时，归档加密账务资料，标记编号未经确认，并计入 `pending_with_unverified_call_id` 与 `unknown`。迁移跳过该笔控制映射、租约释放和报价。报价阶段仅在正额试算时检查订阅是否仍生效，所有带订阅编号的记录仍核对订阅归属。SQLite 沿用 0442；回退旧导入器后重新生成候选库，会丢失本次补存的待核对资料，可从同一对源快照重建。[固定版通话读取](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/repository/gateway_cache.go#L240) · [固定版订阅扣款条件](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/repository/usage_billing_repo.go#L120)

**已入账 Live 通话的恢复判定。** 对有冻结快照的旧通话，普通分组即使附带订阅编号也按钱包回执核对，订阅分组须有订阅编号才按订阅核对。同时比对用量行上的订阅编号。冷热扣费指纹两端的空格可忽略；中间字符不同仍为冲突。快照省略的账号倍率按零核对，整个快照缺失的旧通话走已有补全流程。数据库沿用 0442。回退本次导入器可从同一对只读快照重新生成候选库，需重新核对补关数和释放名额。待 Docker 演练。[导入实现](../src/bin/easyapi-users/live_cache.rs) · [演练夹具](../scripts/legacy_candidate_fixture.py)

**旧 Live 通话 / 费用归属预检。** 数据库沿用 0442。预检在同一个只读快照中，按标准模式对冻结费率报价、汇总归属。缺失或已删除的订阅列入 `subscription_unavailable`，用户不匹配列入 `subscription_owner_mismatch`，归属字段格式异常列入 `invalid_snapshot`。订阅组的订阅已过期、停用或其所属组已删除时列入 `subscription_inactive`。此分类核对正额扣款资格，零价通话仅计笔数。预检无账务写入，回退工具仅影响报告字段。[分类实现](../src/personal_keys/gateway/live/price_preview.rs) · [固定版订阅更新条件](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/repository/usage_billing_repo.go#L326)

**SQLite 0441 → 0442 / Responses WebSocket。** 新列 `ws_simple` 默认为零，旧回执继续按原策略预留和结算。新简易模式回执记录计费组及 Key 窗口策略，重启恢复时可据此核对用量并避免钱包扣款。回退须在停止受理后保存并对账升级后的回执，再配套恢复升级前的数据库备份。空库初始化及在途回执升级均待 Docker 演练。[迁移脚本](../migrations/0442_responses_ws_simple_billing.sql) · [旧库夹具](../tests/session_upgrade.rs)

**SQLite 0440 → 0441 / HTTP Responses 回执。** 新列 `responses_simple` 默认值为零，既有回执保留原来的预留及恢复方式。新简易请求冻结 Key 周期窗口开关，结算及幂等核对读取回执中的策略。回退须配套恢复升级前备份；若升级后已受理请求，应先保存并对账新增回执。空库和含 0440 在途回执的升级均待本地 Docker 演练。[迁移脚本](../migrations/0441_responses_http_simple_billing.sql) · [升级场景](../tests/session_upgrade.rs)

**SQLite 0439 → 0440 / Chat 简易模式。** 新回执保存 `chat_simple` 标记，预留余额视图、重启结算与扣费指纹读取该标记。既有回执默认取零，按原计费方式恢复。回退到旧程序时配套恢复升级前的数据库备份；在 0440 已接收新请求的情况下，切回前须对账并保留新增回执，旧程序无法按新标记恢复它们。空库初始化和带旧回执升级均待 Docker 验收。[迁移脚本](../migrations/0440_chat_simple_billing.sql) · [旧回执场景](../tests/session_upgrade.rs)

**已关闭 Live 通话的残余名额。** 导入工具现在可独立恢复源库已提交的租约释放，即使原入口分组无法安装。它要求通话摘要、关闭时间、已清空的控制者和唯一租约相符，逐项匹配账号、用户或 Key，仅修改候选库。SQLite 沿用 0439。回退旧迁移工具并重新生成候选库时，这类名额会按旧租约时间到期。待 Docker 对账。[关闭证据](../src/bin/easyapi-users/live_cache/identities.rs) · [名额核对](../src/bin/easyapi-users/live_cache/slots.rs)

**旧 Key 的 OpenAI Messages 分组和会话绑定。** SQLite 沿用 0439。旧 Key 仅显式绑定一个组且与主组不同时，Messages 请求按绑定组选取账号与计费，分组会话摘要写入既有绑定表。回退旧程序后，这类请求将再次使用旧选号逻辑，已结算回执沿用原格式。Docker 将按订阅与钱包分别核对。[分组处理](../src/personal_keys/gateway/responses_ws.rs) · [待验场景](../tests/auth_http/chat_completions.rs)

**OpenAI Chat 和计数入口的会话绑定。** 沿用 SQLite 0439。Chat 与计数把会话摘要和账号写入既有分组绑定表，与搜索和图片共用。同一分组和会话在新版本续期后，回退程序的搜索或图片请求仍可读到这条绑定，直至到期。Docker 将核对跨入口回读和原用量账本。[会话存取](../src/personal_keys/gateway/openai_session.rs)

**Live 旧库已有回执、候选库未能补关。** 使用新迁移工具从同一配对快照重新生成候选库，可将原入口分组缺失或目标绑定不可用的通话保留在加密账务归档中。归档标记为已有回执，费用预估跳过该笔，租约按原到期时间处理。沿用 SQLite 0439。切回旧迁移程序重新生成候选库可能遗漏这类对账资料。恢复演练待执行。[迁移逻辑](../src/bin/easyapi-users/live_cache.rs) · [归档读回](../src/personal_keys/gateway/live/billing_archive.rs)

**Responses 私有 WebSocket / 语音回合。** 此改动沿用 SQLite 0439 和现有每轮用量回执。音频配置适用于当前连接，按模型及聚合计数入账；单数分类明细随终态回给调用方。回退旧程序后须重新建立连接，音频输出设置可能被旧版本拒绝，历史用量仍使用既有格式。账本回读待 Docker 演练。[用量处理](../src/personal_keys/gateway/responses_ws/paid.rs)

**OpenAI Live / 影子账号计费资料。** SQLite 沿用 0439。配对源快照中，主账号通过平台、类型、删除状态和一级关系核对后，迁移工具按子账号的转发规则确定报价模型。缺失旧计费快照时，由 Key、分组、订阅和子账号补全已有归档字段。重新生成候选库才能将此前未采集的资料纳入试算。回退旧迁移工具后，从同一恢复点重建的候选库会将这些影子通话列为资料不足。本轮试算只读账本，实际对账和恢复待 Docker 演练。[快照补全](../src/bin/easyapi-users/live_cache/hydrate.sql) · [未决输入](../src/bin/easyapi-users/live_cache/pending.rs)

**Grok 旧账号包 / 套餐与观测时间。** 沿用 SQLite 0439。旧包中的套餐标签、4.5 提示时间、最后响应头时间和更新时间按原字段导入。读取时分别计算提示和窗口的有效期，旧凭据中的数字标签按原值展示。回退到上一版程序后，账号卡片恢复旧的套餐判定；回退后仍可读取原格式的观测快照。导入重跑、行数对账与用量核对待 Docker 演练。[合成旧包与对账断言](../tests/auth_http/grok_usage.rs) · [快照字段](../src/accounts/grok_quota/snapshot.rs)

**部署配置 / 非流式图片保活。** 本轮沿用 SQLite 0439。旧部署文件中的 `gateway.image_nonstream_keepalive_interval` 由新服务读取，也可用 `GATEWAY_IMAGE_NONSTREAM_KEEPALIVE_INTERVAL` 覆盖。缺省值和显式 0 都关闭保活。回退到上一版 Rust 服务后，图片请求在最终响应就绪时才发送响应头。用户、账号及余额导入格式沿用既有版本。[部署配置](../src/gemini_config.rs)

**图片显式会话与搜索绑定。** 本次沿用 SQLite 0439。新的图片流结算判断适用于新请求，历史已结算图片费用继续按原回执对账。生成、编辑及搜索使用既有 `openai_search_sessions` 表，按分组和同一密钥摘要读写，兼容此前保存且仍有效的搜索绑定。回退到上一版本后，搜索继续读取该表；同一组、同一会话在新版本经图片请求写入或续期后，旧程序的搜索可能命中新绑定的账号。Docker 恢复演练将核对升级前绑定、跨入口续期、回退后读取及过期清理。[会话读写](../src/personal_keys/gateway/openai_session.rs)

**已入账 Live 通话的账号倍率。** 恢复关闭和释放租约之前，按源用量表四位小数精度核对冻结账号倍率。源端将显式负倍率回退为 1，JSON null 对应 Go 数值字段的零值。历史快照缺少该字段时沿用原有凭据、通话归属、计费分组、时长和明细核对。显式值非法或与用量行不一致时，保留未决记录、已有回执及源租约的原到期时间。沿用 SQLite 0439；旧快照保持只读，可由同一恢复点重新生成候选库。Docker 切换和恢复尚待验证。[源端覆盖规则](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/openai_gateway_usage.go#L413) · [归档字段](../src/bin/easyapi-users/live_cache/pending.rs)

**SQLite 0437 → 0438 → 0439 · OpenAI 最后选号时间。** 0438 新建本地选择表，账号与选择时间关联；既有实例从空表开始。0439 增加旧库选号归档及查询视图。配对旧 Redis 与 PostgreSQL 时，迁移工具按源库未删除的 OpenAI OAuth 和 API Key 账号读取选号时间与原过期时间。导入账号后，调度器按来源、原账号 ID 和当前账号绑定读取仍有效的时间，并与本地记录取较新值。未提供 Redis 的预检报告中 `openai_selection_audit.redis_supplied` 为 false。[0438](../migrations/0438_openai_last_scheduled.sql) · [0439](../migrations/0439_openai_source_selections.sql) · [采集与安装](../src/bin/easyapi-users/account_selection.rs)

迁移摘要的 `fresh_request_leases` 是按源 Redis 采样时间统计的在途请求数。成员标识不进入归档，Rust 的请求槽由实际处理请求的进程持有。源实例尚有在途请求时，新服务不能接管这些连接；切换演练须记录旧请求结束和新流量进入的时间，并核对两侧回执。回退使用升级前的一致备份、配套密钥和对应版本程序，对账备份后的业务写入。升级、双实例竞争和回退均待 Docker 验证。[固定版租约](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/repository/key_scheduling.go) · [升级场景](../tests/session_upgrade.rs)

**SQLite 0436 → 0437 · OpenAI 调度权重。** 新增权重表及可空的粘性加权开关。升级后权重表为空，实例继承部署值和已有 Top-K。迁移逐键收集十项旧设置，保留缺失行、空串及原文，以源目标行数和逐项回读核对。进程内错误率与首字延迟样本在重启后重新采集。回退使用 0436 程序及升级前一致备份、配套密钥，核对备份后的业务写入。Docker 升级及旧库演练待执行。[迁移脚本](../migrations/0437_openai_scheduler_weights.sql) · [候选库导入](../src/bin/easyapi-users/candidate.rs) · [升级用例](../tests/session_upgrade.rs)

**SQLite 0435 → 0436 · 搜索 Top-K。** 新增可空的管理覆盖字段。升级后沿用部署值。旧库导入保留原始配置文本，包括空串及缺失值；管理读取会去掉首尾空白。会话仍以原带密钥摘要存储，调度使用的种子仅在内存计算。回退使用 0435 程序和升级前一致备份、配套密钥，并核对切换后的写入。升级及源库导入均待 Docker 验证。[迁移脚本](../migrations/0436_openai_scheduler_top_k.sql) · [升级用例](../tests/session_upgrade.rs) · [旧库演练](../scripts/legacy_candidate_fixture.py)

**SQLite 0434 → 0435 · OpenAI 订阅优先。** 新增可空的文本字段，已安装 Rust 实例升级后沿用旧高级调度总开关，新字段缺省关闭。配对源迁移保留原字段文本及缺失、空串的差异；总开关关闭的实例即使已有子开关配置，也继续按普通调度处理。回退使用 0434 程序、升级前一致备份与配套密钥，并核对切换后的业务写入。升级及旧实例迁入待 Docker 演练。[迁移](../migrations/0435_openai_subscription_priority.sql) · [配置对账](../src/bin/easyapi-users/panel_rate_limit.rs)

**Live 用量的动态倍率核对。** `live_cache_audit.group_tariff` 读取原费率计划选中的规则。选中且优于备用倍率的计划计入 `paid_with_dynamic_plan`，进一步按实收金额与账面倍率的算术关系计入 `dynamic_amount_matches_logged_multiplier`、`dynamic_amount_differs_from_logged_multiplier` 或 `dynamic_multiplier_unverified`。后者包括缺少一致回执、通话明细冲突、缺少倍率或标准费用过小。标准费用先按账本八位精度处理，有效倍率按四位核对。实际使用的折扣额度还取决于当时的钱包和个人额度。本次改动仅读取源数据生成摘要，沿用 SQLite 0434，回退工具版本可重建原格式报告。Docker 演练待执行。[实现](../src/bin/easyapi-users/live_cache/tariff.rs)

**已入账 Live 通话的恢复关闭。** 候选库对照 Redis 通话模型、入口以及 PostgreSQL 用量的模型、入口和上游端点。若唯一匹配身份的用量明细不符，报告增加冲突数，未关闭通话的加密归档记录比对结果，保留已有回执。恢复关闭不会因此触发或释放并发槽。SQLite 沿用 0434，旧源库只读。回退此次迁移工具变更可从同一配对源快照重建候选库。Docker 演练待执行。[核对实现](../src/bin/easyapi-users/live_cache.rs) · [归档](../src/bin/easyapi-users/live_cache/pending.rs)

**SQLite 0433 → 0434 · 搜索会话绑定。** 新表按分组和会话的带密钥摘要保存账号及两个到期时间。升级后从空表开始，第一次成功准入时建立绑定；已有搜索回执和钱包流水沿用原记录。重启后可复用有效绑定，仍需通过账号资格和计费检查。回退使用 0433 程序、升级前的一致备份及配套密钥，并核对备份后的计费流水。升级、并发及重启行为待 Docker 演练。[迁移脚本](../migrations/0434_openai_search_sessions.sql) · [升级场景](../tests/session_upgrade.rs)

**Live 历史快照补全。** 当旧 Redis 计费字段缺失或为空白时，从配对旧库读取 OpenAI 主账号、Key 额度与三个窗口、计费组的倍率和分钟价，以及通话记录指定的订阅。补全字段独立加密归档，原始字段保留。源账号、计费组或指定订阅缺失时，继续列为资料不足；已观测账务的记录继续单列。沿用 SQLite 0433，回退旧程序后旧工具会忽略新增字段，生成候选库可从同一恢复点重跑。该流程仅试算，尚待 Docker 恢复演练。[采集](../src/bin/easyapi-users/live_cache/hydrate.sql) · [费用试算](../src/personal_keys/gateway/live/price_preview.rs)

**Live 账号转发与切换对账。** 新采集的 OpenAI 主账号通话在加密归档中增加可选字段 `billing_model`。候选库用该字段查找渠道报价。旧归档有无转发证明时按原型号处理，其余资料不足的记录单列。SQLite 仍为 0433，用户余额和账务流水不受试算影响。回退旧工具后，配置过转发的账号重新计入资料不足。待 Docker 演练。[采集](../src/bin/easyapi-users/live_cache/pending.rs) · [试算](../src/personal_keys/gateway/live/price_preview.rs)

**SQLite 0432 → 0433 · 搜索回执。** 新搜索回执固定保存额度平台与简易计费标志。0432 历史回执的两个字段分别为 NULL 和 0，恢复时沿用 OpenAI 额度归属和原钱包预留。新简易搜索仅按回执记录的开关累计 Key 窗口。切换前保存一致的 0432 数据库备份和配套密钥。回退时使用旧程序与该备份，逐笔核对切换后的用量、流水与在途回执。空库、上一版本升级、中断恢复及回退均待 Docker 演练。[迁移脚本](../migrations/0433_alpha_search_billing.sql) · [恢复结算](../src/personal_keys/gateway/settlement.rs) · [升级场景](../tests/session_upgrade.rs)

**平台范围调整。** 旧快照中存在 Anthropic 账号或分组时，用户、账号关系、用量和账务仍按原始身份迁移、对账；混合备份继续使用原导入格式。该平台的上游登录或实际调用已移出验收。沿用 SQLite 0432。[当前交付范围](rewrite-plan.md#项目交付进度)

**SQLite 0431 → 0432 · 向量请求计费模式。** 新增不可更改的简易模式回执标记，历史行默认 0。恢复服务按原回执决定是否扣款以及是否累计 Key 窗口。简易模式的在途向量请求从钱包预留统计中排除。旧 Key 的主组和显式绑定按原字段读取。待 Docker 演练空库、0431 升级、中断恢复及回退。回退到 0431 程序时应配套恢复升级前的数据库备份，并核对切换后的新增流水。[数据库迁移](../migrations/0432_embeddings_simple_billing.sql) · [结算入口](../src/personal_keys/gateway/settlement.rs)

**旧 Key 的主组与有序绑定不一致。** 网关从 group_ids 取得有效绑定并按原序去重，列表为空时使用 group_id。已有数据可直接读取，SQLite 沿用 0431。回退程序后，旧版多组调度会再次把不同的主组追加到列表。两种旧记录的行为留待 Docker 演练。[固定版绑定规则](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/api_key.go#L82) · [Rust 读取](../src/personal_keys/gateway/usage.rs)

**Live 费用预检。** 使用配对源副本时，`live_cache_audit.pending_price_preview` 列出分组、渠道两类报价数和八位小数的折扣前合计。按源端采样时已到期的完整媒体窗口估算，实际提前挂断会缩短计费时间。当前覆盖可确认模型未被账号转发的 OpenAI 主账号。归属未知、已见回执和缺少关键字段的记录继续留存。沿用 SQLite 0431，本次试算只读取候选库；回退工具版本后报告恢复原字段。[试算实现](../src/personal_keys/gateway/live/price_preview.rs)

**SQLite 0430 → 0431 · 未决 Live 结算资料。** 新表用配套归档密钥加密保留通话计费输入，按来源账号和个人 Key 的扣费请求摘要建立索引，逐条读回核对。报告中的 `live_cache_audit.pending_billing_inputs` 仅输出计数。

- `observed` 表示同 Key 已有用量或去重记录，现有证据尚不足以补做关闭。
- `none_observed` 表示两张源去重表均可核对、Key 归属一致，且未发现冲突或相关用量。这一结果仅描述采样时点。
- `unknown` 表示源表、归属或跨 Key 的证据不足。

直接升级旧候选库只建空表，需要配对的 PostgreSQL 和 Redis 副本才能重建这些资料。切换前保存 0430 一致备份和配套密钥，回退时恢复该副本，并对账切换后的写入。此步不生成费用流水。升级与恢复待 Docker 演练。[建表脚本](../migrations/0431_live_billing_inputs.sql) · [加密归档](../src/personal_keys/gateway/live/billing_archive.rs)

**早期 Live 通话缺少计费快照。** 从同一恢复点的 PostgreSQL 和 Redis 读取数据。报告在 `live_cache_audit.billing_route` 的 `matched_usage_same_legacy_route` 和 `matched_usage_different_legacy_route` 分别统计可重建计费归属且有唯一身份匹配用量的相符、相异通话。快照损坏或缺少所引用的源记录时不作该项比较。已入账通话满足终态核对条件后仅补做关闭及名额释放。沿用 SQLite 0430，回退使用切换前一致备份与配套密钥。实际恢复待 Docker 演练。[源字段读取](../src/bin/easyapi-users/live_cache/leases.rs) · [候选库处理](../src/bin/easyapi-users/live_cache.rs)

**已关闭 Live 通话的残留名额。** 从配对 PostgreSQL 和 Redis 副本制作候选库后，可在 `live_cache_audit.slot_inventory.released_after_source_close` 查到实际释放的名额数。核对源通话标识、原关闭保留期、空控制方、租约唯一性和各维度归属，保留原关闭时间。此步骤无账务写入。既有候选库如需补采，以配对源副本重建。沿用 SQLite 0430，回退时恢复切换前的一致备份和配套密钥。实际恢复待 Docker 演练。[源状态写入](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/repository/gateway_cache.go#L171) · [候选库恢复](../src/bin/easyapi-users/live_cache/identities.rs)

**未启用的备用代理配置。** 要核对直连或禁用回退模式下的备用关系，请从配对的上游恢复点重建候选库。旧快照缺少这两种模式下的关系证据。首次绑定要求目标依赖唯一，已绑定预检按具体关联的记录核对端点与设置。沿用 SQLite 0430，回退使用切换前一致备份和配套密钥。恢复结果待 Docker 演练。[来源采集](../src/bin/easyapi-users/proxy_route_policies.sql) · [端点核对](../src/proxies/migration.rs)

**Responses 连接切换与未决回执。** 付费私有透传在客户端断开后等待迟到终态，等待窗口为 1.2 秒。向客户端写入失败也采用该窗口，窗口内无终态的请求保留发送中回执。切换前排空在途请求，按回执核对用量与费用流水，恢复时使用一致的 SQLite 0430 备份及配套密钥。本次无数据库迁移。实际恢复待 Docker 演练。[结算入口](../src/personal_keys/gateway/responses_ws/paid.rs)

**目标预检的代理对账。** `proxy_routes` 分列待恢复和已绑定账号，按当前路由和回切原路由列出各字段的比较数与差异数。旧候选库缺少路由证据时计入 `unreported_accounts`，缺少策略字段时只统计可核对项。正式重跑沿用绑定回执。SQLite 沿用 0430，无新增表；回退时恢复一致备份与配套密钥，并核对备份后的写入。实际恢复待 Docker 演练。[导入工具](../scripts/import-account-backup.py) · [路由证据](../src/accounts/import/fallback.rs)

**来源绑定账号的备用代理。** SQLite 沿用 0430。新制候选库的加密路由快照记录主、备代理的状态、到期 Unix 秒和预警天数；已有快照按实际采集字段核对。导入器按带密钥的端点摘要匹配备用关系。文件中只有主代理时，目标应已有唯一对应的备用端点；同一文件包含两者时先处理备用行。首次绑定发现缺少依赖或配置不符时回滚账号、代理和回执。重跑已绑定账号沿用原回执。回退时恢复切换前的一致候选库与配套密钥，并核对切换后的写入。实际恢复待 Docker 演练。[快照采集](../src/bin/easyapi-users/proxy_route_policies.sql) · [恢复与核对](../src/accounts/import/fallback.rs)

**原生透传的上游响应 ID。** 连接使用核实的响应 ID 续接生成。固定版对原生 WebSocket 将上游 HTTP 请求头 ID 留空，候选库继续沿用这一语义。来源未声明模型时，按请求报价结算并保留空的观测模型字段。SQLite 沿用 0430，既有流水无需补写。切换或回退前排空在途生成，保存一致的数据库和配套密钥，按回执与费用流水核对。恢复结果待 Docker 演练。[终态持久化](../src/personal_keys/gateway/responses_ws/paid.rs)

**Live 已入账但未关闭的通话。** 候选库依据配对 PostgreSQL 和 Redis 副本完成关闭，使用 Redis 采样时间作为恢复关闭时间。只有可核实的唯一 Live 用量、匹配的去重记录和有效的来源归属才可触发恢复。没有充分证据的通话沿用原映射期限。报告的 `finalized_after_source_billing` 分列暂存数、安装数和实际释放的成员数，从安装的并发成员总数减去释放数即可得留存数。多个通话共用的租约按原期限保留。整个事务只写候选库控制和并发记录。沿用 SQLite 0430；回退时恢复切换前的一致候选库与配套密钥，或重新从同一对源快照制作。旧 Redis 始终只读。恢复结果待 Docker 演练。[候选库安装](../src/bin/easyapi-users/live_cache/identities.rs) · [租约采集](../src/bin/easyapi-users/live_cache/slots.rs)

**SQLite 0430 · 账号导出配置对账。** 使用与旧账号 ZIP 配对的 PostgreSQL 来源制作新候选库时，预检报告在 `linked_rows.account_export_settings` 列出有快照的账号数，包含活动父子关系中的未删除账号。倍率保留十进制精度，到期时间按固定上游导出格式换算 Unix 整秒。首次绑定时可补齐四项非空配置。固定版导出无期限账号会省略到期时间，省略和显式空均按无期限核对，冲突时整笔回滚。已绑定账号的目标预检通过 `export_setting_differences` 列出差异。旧候选库直接升级后沿用原导入流程，汇总中单列缺少快照的账号。要补齐源证据可从配对源重新制作候选库。升级前保存一致的 0429 备份与配套密钥；回退时恢复该副本，并对账快照之后的写入。实际恢复待 Docker 演练。[SQLite 迁移](../migrations/0430_account_export_settings.sql) · [采集与安装](../src/bin/easyapi-users/account_profit.rs) · [差异核对](../src/accounts/import/export_settings.rs)

**分段音频切换。** SQLite 沿用 0429。临时缓冲保存片段汇总长度与摘要；已提交条目和上游分配的 ID 仅在原连接有效。升级或回退前排空在途生成，核对生成回执、用量及扣费流水；未提交的录音需由客户端在新连接重新发送。旧版本可使用单条内嵌音频输入。待 Docker 恢复演练。[音频状态](../src/personal_keys/gateway/responses_ws/passthrough/audio.rs)

**原生透传音频会话。** 数据库沿用 SQLite 0429。音频细项随终态回传，持久账务使用已有输入、缓存及输出字段。升级或回退前排空正在生成的轮次，按回执核对流水。音频会话项和转录通知均限于当前连接，回退后需重新连接并使用旧版本支持的输入格式。恢复结果待 Docker 演练。[结算流程](../src/personal_keys/gateway/responses_ws/paid.rs)

**会话中的图片文件引用。** SQLite 沿用 0429。已交付的结构化文件引用仅在当前连接内有效，与现有会话项共用容量限制。切换或回退前排空正在生成的轮次并核对图片输入和缓存用量；重连后重新取得引用。回退程序支持通过 URL 或内嵌图片追加会话项。待 Docker 演练。[会话状态](../src/personal_keys/gateway/responses_ws/passthrough/conversation.rs)

**透传图片输入的计费兼容。** SQLite 沿用 0429，新流程使用现有图片输入 token 与缓存 token 字段。临时图文消息与工具结果保存在当前连接。升级或回退前让在途生成结束，核对图片输入、其中的缓存部分及用量流水。回退时客户端需重新建立会话，旧程序无法接收独立附图。Docker 切换与恢复待验收。[计费实现](../src/personal_keys/gateway/responses_ws/paid.rs)

**SQLite 0429 · Live 并发租约。** 新候选库在同一事务安装控制映射和按维度采集的 Redis 租约。每条租约只保存维度、主体、成员摘要和绝对截止时间；账号占用经来源与账号双重绑定生效。迁移报告在 slot_inventory 下新增 staged_memberships、installed_memberships、expired_before_install 和 unavailable_target，后三项之和应等于暂存数。已用 0428 切换的库升级后仍按当时采集的映射读取，新增独立维度须从配对源重新制作候选库。升级前保留一致的 0428 备份和配套密钥；回退时停写，恢复该备份，核对切换后的流水。新租约只影响并发；关闭后 24 小时到期的映射和过期导入租约分批回收。实际升级、对账与恢复待 Docker 演练。[迁移 SQL](../migrations/0429_live_slot_inventory.sql) · [到期清理](../src/personal_keys/gateway/live/identity.rs)

**工具结果与计费回执。** SQLite 沿用 0428。工具调用归属及尚存会话项仅保留在当前连接；下一轮回执沿用既有请求摘要格式，结算读取生成终态。切换或回退前等待在途生成结束并核对回执和流水。新连接需重新取得工具调用，旧版本无法接收独立回传的工具结果。Docker 恢复演练待执行。[会话状态](../src/personal_keys/gateway/responses_ws/passthrough/conversation.rs)

**模型输出项的连接状态。** 沿用 SQLite 0428。文本和工具调用的输出项 ID、内容摘要和删除标记保留在本次连接，切换或回退前让已提交的生成收到终态并核对用量。新连接重新建立消息归属。上一版仅支持操作客户端创建的文本消息。Docker 恢复演练待执行。[持有范围](../src/personal_keys/gateway/responses_ws/passthrough/conversation.rs)

**Live 通话混合迁移及用量对账。** 原版通话关闭前先按 Key 与请求标识结算。候选库报告新增 `calls_with_non_live_usage_on_same_key`，记录同 Key 同标识下已有其他请求类型流水的通话数，供管理员核对账单。Live 自身的用量和扣费凭据分别计数。控制记录按 Redis 采集顺序暂存和安装，在同一事务逐条核对归属和期限。沿用 SQLite 0428，暂存文件仅在当次迁移进程内使用。回退时可恢复切换前备份；使用旧程序重新制作混合状态候选库仍可能遇到暂存记录顺序错误。待 Docker 恢复演练。[迁移实现](../src/bin/easyapi-users/live_cache.rs) · [固定版用量唯一索引](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/migrations/027_usage_billing_consistency.sql#L32)

**透传会话项的切换与回退。** 沿用 SQLite 0428。消息归属、在途读取和删除均保存在当前连接中。切换时让在途生成完成并对账；客户端重建会话并取得新确认后方可操作消息。退回上一版本时只能继续使用原来的顺序追加。Docker 恢复演练待执行。[会话项状态](../src/personal_keys/gateway/responses_ws/passthrough/conversation.rs)

**透传连接内追加的会话文本。** 沿用 SQLite 0428。独立消息在当前连接内保存，生成时使用现有计费回执和终态用量。切换或回退前让已提交的生成完成，核对用量和余额；断开重连后由客户端重建会话。回退到上一版后独立追加帧将被拒绝。Docker 恢复演练待执行。[请求处理](../src/personal_keys/gateway/responses_ws/wire.rs)

**Live 原入口分组与当前 Key 分组。** 沿用 SQLite 0428。候选库按建会时的用户、Key 和入口分组写入映射，另计已换组的记录数 `installed_after_key_group_change`，该数包含在 `installed` 内。缺少原分组、目标主体已删除或 Key 所有人不符的记录仍不安装。原账号绑定和租约期限继续决定是否占用账号名额。回退到上一版重新制作候选库时，已换组的映射可能被跳过，需在切换或回退时对照有效租约检查并发。Docker 恢复演练待执行。[映射安装](../src/bin/easyapi-users/live_cache/identities.rs)

**活动生成中的会话模型更新。** 沿用 SQLite 0428。会话默认模型和待确认更新保存在连接内，当前轮次的请求模型保存在既有计费回执中。升级或回退前结束活动生成，核对原模型的终态回执和用量流水。重连时客户端需重新提交会话模型。Docker 恢复演练待执行。[会话状态](../src/personal_keys/gateway/responses_ws/wire.rs)

**透传握手与限流窗口。** SQLite 沿用 0428。本次共用现有账号限流到期字段；OpenAI 上游的有效 Retry-After 可延长该账号的冷却。切换或回退前结束活动连接，核对已报告用量的终态、仍处于 sending 的预留及账号冷却截止时间。Docker 恢复演练待执行。[限流状态](../src/accounts/openai_health/quota.rs)

**原生 WS 透传模式。** 已导入账号原有的 `passthrough` 设置以及部署默认模式可用于新连接。数据库沿用 SQLite 0428，用户、账号导入格式和已有用量回执无需转换。切换及回退前结束活动透传连接，核对末轮响应、未结算预留与钱包流水。回退到上一版后，配置了该模式的账号无法承接原生透传连接。[模式解析](../src/gemini_config/openai_ws.rs)

**OpenAI OAuth 原生池与 Spark 子账号。** 沿用 SQLite 0428 的账号关联、凭据版本和用量回执。部署时读取 `gateway.openai_ws.oauth_enabled` 及 `oauth_max_conns_factor`，默认分别为 true 和 5.0。切换或回退前结束活动连接，核对主账号、子账号的计费回执与用户流水；进程重启后客户端需重新建立连接并提交上下文。回退到上一版后，仅主账号的显式 HTTP 桥接可继续使用。待 Docker 恢复演练。[配置](../src/gemini_config/openai_ws.rs) · [子账号凭据视图](../migrations/0301_openai_shadow_credentials.sql)

**OpenAI OAuth 主账号的桥接配置。** SQLite 仍为 0428。旧账号记录里的 OAuth 专用 WS 模式和开关沿用原字段，已有授权的接收地址固定为 Codex Responses。切换和回退前结束使用该模式的客户端连接，对账其用量回执及余额流水。回退到上一版后，OAuth 主账号无法继续承接该类 WS 请求。恢复演练待 Docker 执行。[账号设置与调度](../src/accounts/openai_ws.rs)

**Responses WebSocket 的文本历史。** 本批采用 SQLite 0428。重放内容只属于当前下游连接，重连时由客户端重新发送。更新后的程序可接收文本历史数组和无新增输入的续接请求。回退前结束这些连接，并核对期间已结算用量，旧程序对上述输入的支持较少。此变更无需转换平台用户或上游账号记录。[重放状态](../src/personal_keys/gateway/responses_ws/paid/replay.rs)

**切换中的 Live 通话。** SQLite 0428 的控制映射可以核对旧会话的归属和期限。原通话的设备证明没有迁入，客户端接管控制会收到关闭帧。重连只读取控制映射，原用户、Key 和账号的并发占用按已有租约到期。本次沿用原库结构，回退程序后重连该类活动映射将再次得到 HTTP 503。切换时仍需核对源端通话及已结算用量。待 Docker 演练。[映射读取](../src/personal_keys/gateway/live/identity.rs)

**Grok 加密历史重连。** 失效标识只在进程内按有效期保留密文摘要。本批沿用 SQLite 0428、用户与账号导入格式、原计费回执。重启或回退后相同旧密文可能再次被上游拒绝。切换前结束活动连接并核对已返回用量的失败轮次与钱包流水。恢复演练待 Docker 执行。[摘要缓存](../src/personal_keys/gateway/responses_ws/http/encrypted.rs)

**Grok 工具输出图片。** 本批沿用 SQLite 0428 和已有账号、Key、用量及钱包记录。升级后新增的工具结果格式可在同一连接内重放。回退需结束该版本打开的连接，并对账期间已结算的用量及钱包流水。旧版本对结构化工具结果的接入范围较窄。[计量入口](../src/personal_keys/gateway/responses_ws/paid.rs)

**旧账号导入回执。** 生成候选库时保留可核对的计数及脱敏错误类别。失败明细矛盾的条目保留原指纹、状态和到期时间，结果置空。预检和候选库报告分别列出带结果、缺失结果、处理中及可重试的条数。已有结果的条目还须在重放时匹配原请求条数，之前生成的候选库也执行这项核对。空成功回执沿用固定版的空对象语义。SQLite 仍为 0428，回退旧二进制后，旧候选库将按原有较宽松规则重放。正式切换前须在 Docker 验证备份恢复后的重复提交。[迁移采集](../src/bin/easyapi-users/preflight.rs) · [回执校验](../src/accounts/import/legacy.rs)

**Grok 缓存标识与搜索用量。** 本批沿用 SQLite 0428 及已有用量回执格式，用户和账号导入格式无变更。工具参数数值和空内容的规范化会改变部分请求的临时缓存标识，切换后的首轮可能重新建立上游缓存。历史账单按原回执保留。回退时需对账切换期间已经结算的搜索次数和钱包流水。[标识派生](../src/personal_keys/gateway/responses_ws/http/grok/cache.rs) · [既有搜索回执](../migrations/0305_grok_search_receipts.sql)

**SQLite 0428 · 活动 Live 映射。** 新增可空的源映射截止、源账号 ID、租约摘要和截止时间。迁移器在配对的 Redis 副本上先定位集合，再于同一事务采集会话字段、映射剩余时间、三个集合的成员分数和剩余时间。安装时核对候选库中的用户、Key 和入口分组。租约按最后一次共同心跳的整秒时间加 60 秒计算，并受集合、映射和媒体到期时间约束。只有建立源库与目标账号的导入绑定后，账号维度才显示占用。候选库报告分别统计缺少租约、安装核对时租约已到期和仍有效的映射条数。账务沿用独立迁移对账。升级前保存 0427 一致快照及配套密钥，回退时停写、恢复该快照并对账快照后的写入。空库、0427 升级和恢复均待 Docker 演练。[迁移 SQL](../migrations/0428_live_cutover.sql) · [Redis 采集](../src/bin/easyapi-users/live_cache/leases.rs)

**SQLite 0427 · Grok OAuth 授权刷新。** 上游账号表增加可空的内部授权标识，旧账号首次读取时沿用已有凭据摘要。请求刷新、手动刷新和后台对账在同一事务中保存令牌和授权标识；同一授权允许已连接的 WS 在下一轮续接。直接改换凭据会更新标识。该字段留在库内，旧用户及账号管理的导入文件沿用原格式。升级前保留 0426 快照与配套密钥。回退时停写并恢复配套备份；需要核对快照后发生的令牌轮换及用量，已失效的旧令牌须重新授权。升级、回退和账务对照待 Docker 演练。[迁移 SQL](../migrations/0427_grok_oauth_grant.sql) · [升级场景](../tests/session_upgrade.rs)

**SQLite 0426 · Grok 压缩用量。** 新增可空的请求类型字段，区分显式 HTTP 压缩、普通 HTTP 触发提升和 WS 触发轮次。既有记录默认空值。平台用户和上游账号继续使用既有导入格式。上线前保留 0425 的一致备份及配套密钥；回退时停写，在独立目录恢复原库，核对快照之后的用量与余额。空库、0425 升级和备份恢复均待 Docker 演练。[数据库迁移](../migrations/0426_grok_compact.sql) · [升级场景](../tests/session_upgrade.rs)

**Grok WebSocket 的新用量。** 此分支使用 SQLite 0425 的桥接标记和已有 Grok 搜索计费字段。账号仍使用原导入格式、分组、凭据和代理配置。恢复时应一并核对同一 Key 的 WS 账务记录、搜索次数、实际费用与钱包流水。历史行按原有记录读取。本项恢复演练待全量后端完成后执行。[计费入口](../src/personal_keys/gateway/messages.rs) · [现有迁移](../migrations/0425_responses_ws_http_bridge.sql)

**SQLite 0425 · WebSocket 用量记录。** 目标库给新记录增加桥接与压缩标志，旧记录的新增标志取零，已有 HTTP 压缩字段继续参与筛选。旧版未保存的桥接出站方式和 WS 压缩标志无法从账务行追溯。此次升级涉及在线用量表和读取视图，旧用户与账号导入格式沿用原约定。升级前保留 0424 一致快照和配套密钥，回退时停写，在新目录恢复快照，并逐笔核对快照后的扣费与用量。空库、升级和恢复待 Docker 演练。[迁移 SQL](../migrations/0425_responses_ws_http_bridge.sql) · [升级场景](../tests/session_upgrade.rs)

**Responses 加密历史的切换影响。** 失效密文的摘要只保存在进程内的有界缓存，使用部署的会话有效期。服务重启或回退后，源站可能再次拒绝旧密文，网关收到拒绝后重建记录。账号重新授权标记沿用原加密字段和 SQLite 0424，迁移恢复演练待执行。[摘要缓存](../src/personal_keys/gateway/responses_ws/http/encrypted.rs)

**Grok OAuth 旧账号的重新授权状态。** SQLite 0424 继续使用原加密账号字段。导入时保留原标记，成功刷新后才同步更新旧标记和轮换凭据。程序回退可继续使用已提交的新凭据；恢复旧备份后需核对源端是否已轮换刷新令牌。[刷新提交](../src/accounts/refresh/grok/reconcile/repair.rs)

**Responses 连接池配置。** Rust 从原 `gateway.openai_ws` 读取 `min_idle_per_account`、`pool_target_utilization`、`prewarm_cooldown_ms`，默认值分别为 4、0.7、300 毫秒；对应大写环境变量可覆盖。载入配置时，最小空闲目标须小于等于每账号最大空闲数。物理连接驻留内存，SQLite 沿用 0424。升级或回退会结束现有 WebSocket，新进程在首次业务准入后重新建立连接。实际迁移和恢复待 Docker 验收。[部署配置](../src/gemini_config/openai_ws.rs)

**Live · 恢复到期通话的控制归属。** SQLite 0424 增加可空的原 Redis 映射到期时间。已有记录沿用原保留规则。候选摘要的 `ended_identities` 单列媒体已到期且尚未关闭的身份，包含安装、安装前失效、绑定异常等计数。切换时须核对源 Redis 与目标系统时钟。恢复期间以源端观察到的剩余时长推算绝对截止时间，计费仍以历史用量和扣款记录对账。回退使用切换前备份和原程序；0423 程序会忽略新字段，不能直接用它读取这类候选记录。待 Docker 演练。[库升级](../migrations/0424_live_mapping_expiry.sql) · [迁移器](../src/bin/easyapi-users/live_cache/identities.rs)

**Responses 带业务输入的预热。** 已启用预热和付费文本的部署沿用现有账号传输模式。业务预热拥有独立的计费预留和结算记录，延续上下文所用的输入估算只参与后续预留。计费记录继续使用 SQLite 0423；发布切换会结束在途连接，核对预热与正式调用时应按各自轮次的回执核算用量。恢复演练待 Docker 验证。[计费与响应交付](../src/personal_keys/gateway/responses_ws/paid.rs)

**Responses 桥接预热的切换影响。** 管理员沿用原账号的 WebSocket 模式。部署同时启用预热和付费文本时，走 HTTP 桥接的空输入预热可能产生余额流水，费用取决于源站报告的用量。原生连接的非生成式预热继续校验零用量。账务使用 SQLite 0423 的计费记录，切换回旧进程前需对账发送中轮次及已结算流水。迁移恢复结果待 Docker 演练。[计费实现](../src/personal_keys/gateway/responses_ws/paid.rs)

**Responses 桥接工具转换。** 工具名称、调用 ID 映射及参数分片按当前请求保存在内存。继续使用现有账号传输配置、SQLite 0423 及原请求的计费身份。升级和回退均会结束现有 WebSocket；需要续接的客户端须重新提供所需历史。迁移恢复待 Docker 演练。[轮次处理](../src/personal_keys/gateway/responses_ws/paid.rs)

**Responses 首轮重新调度 · 账务与回退。** 复用 SQLite 0423 的 `message_calls`。收到明确拒绝后，替代账号的预留在同一事务中接手原请求 ID、计价数据和创建时间；选不出替代账号时释放已拒绝的预留。有用量迹象的错误或终态缺失时保留原记录供对账。回退沿用现有库，已结算记录按原请求身份读取。迁移恢复的实际结果待 Docker 演练。[预留替换](../src/personal_keys/gateway/messages.rs) · [失败处理](../src/personal_keys/gateway/responses_ws/paid.rs)

**Responses WebSocket · 切换后的桥接续接。** 切换服务会结束现有客户端连接。显式 HTTP 桥接的客户端可在新连接首帧重新提交所需输入和原响应 ID，服务按本次输入计费。仅持有旧响应 ID 的客户端无法据此取回旧对话正文。沿用 SQLite 0423 和原账号配置，回退可使用切换前的服务与数据库备份。[输入重放](../src/personal_keys/gateway/responses_ws/paid/replay.rs)

**Live 会话 · 迁移关闭后的控制归属。** 制作候选库时用同批 Redis 时间和毫秒级剩余有效期还原关闭时间，核对原会话 ID 的 SHA-256 摘要；加密暂存与候选库保存摘要和归属字段。报告的 `live_cache_audit.closed_identities` 列出标识异常、窗口异常、缺少入口分组、暂存、安装时过期、目标绑定不符和成功安装数量。源数据缺失、Key 已撤销、主组已变化等情况可导致旧归属无法恢复。历史用量单独对账；关闭归属恢复不会再次扣款或占用并发。沿用 SQLite 0423，回退可使用切换前的库与原 Redis 剩余有效期。运行时结果待迁移演练。[安装实现](../src/bin/easyapi-users/live_cache/identities.rs)

**账号分组 · 源快照与当前目标对账。** 候选制作报告的 `linked_rows.account_group_memberships` 包含所有来源绑定，按账号归属的三个子计数之和等于总数；涉及软删除分组的绑定可能与其中任一类重叠。账号迁移 CLI 的 `--check-target` 在 `group_memberships` 中分别汇总 `would_restore` 和 `already_bound`，后者读取本次预检时的实际关系。优先级只比较双方共有的绑定，分组删除状态按全部源绑定比较；差异可以重叠。缺少分组快照或使用旧预检接口的账号计入 `unreported_accounts`。SQLite 沿用 0423；回退程序后原绑定可读，但预检不再返回这些对账数。Docker 演练尚待执行。[候选归档](../src/bin/easyapi-users/account_groups.rs) · [目标对账](../src/accounts/import/groups.rs) · [CLI 汇总](../scripts/import-account-backup.py)

**Responses 桥接 · 重连状态的生命周期。** 轮次状态使用进程内有界缓存，在会话有效期内按身份和上游归属读取。重启或回退服务会清空这部分状态。继续沿用 SQLite 0423、现有账号凭据版本和计费流水，无需补写旧记录。回退后桥接请求不再恢复本次新增的状态头；恢复演练待 Docker 阶段填写。[缓存和归属](../src/personal_keys/gateway/responses_ws/turn_state.rs)

**Responses 网关 · 原部署的桥接阈值。** Rust 读取既有 YAML 和对应的 `GATEWAY_OPENAI_WS_HTTP_BRIDGE_ENABLED`、`GATEWAY_OPENAI_WS_HTTP_BRIDGE_THRESHOLD_BYTES` 环境变量。配置变更只影响新连接的传输选择，沿用 SQLite 0423。回退到上一版后，连接池账号的大首帧重新使用原生上游 WebSocket。数据恢复结果待 Docker 演练。[配置解析](../src/gemini_config/openai_ws.rs)

**Responses HTTP 桥接 · 账号配置与用量。** 服务读取账号现有的 V2 模式和部署默认值，继续使用 SQLite 0423 及既有 WebSocket 计费表。无需转换用户或上游账号记录。回退到上一版后，在 V2 模式下配置为 HTTP 桥接的账号将失去本次新增的计费转发能力。数据恢复结果待 Docker 演练。[模式选择](../src/gemini_config/openai_ws.rs) · [计费转发](../src/personal_keys/gateway/responses_ws/paid.rs)

**Live · 历史用量和结算身份的一致性。** 报告中的 `repeated_usage_identities` 统计同一 Key 下出现多条有效 Live 用量的会话哈希数，`excess_usage_rows` 统计每组超出首行的总条数。源 PostgreSQL 与候选 SQLite 分别计算，再按用量 ID 核对身份及冷热计费键归属。只输出汇总数；重复用量本身不能证明重复扣款。沿用 SQLite 0423，回退程序会减少报告字段。实际对账结果待 Docker 迁移演练。[对账实现](../src/bin/easyapi-users/billing_dedup/live.rs)

**Grok 账号快照 · 旧数据读取。** 列表与详情直接读取现有加密账号记录中的账单和额度快照，无需改写旧数据或升级 SQLite。回退服务后，列表再次省略周期边界、部分失败窗口及产品用量等字段，原始快照仍留在记录中。[快照投影](../src/accounts/grok_editor.rs)

**Live · 到期控制记录的读取窗口。** 继续使用 SQLite 0423。两个控制入口用既有的媒体截止和关闭时间计算身份可查期限，旧记录无需转换。回退到上一版服务后，原身份访问媒体到期但尚未标记关闭的会话会直接收到 HTTP 404。恢复演练待 Docker 验收执行。[归属查询](../src/personal_keys/gateway/live/identity.rs) · [会话表](../migrations/0411_live_call_identity.sql)

**Live · SQLite 0422 升级至 0423。** 新迁移增加可空的最近心跳时间、计算出的租约截止时间和相应的用户索引。既有会话沿用创建时间计算首个租约，保留原归属、会话截止时间和关闭标记。升级本身不会续租。回退时恢复升级前备份及其配套密钥。空库建表、从 0422 升级及恢复均待 Docker 演练。[迁移脚本](../migrations/0423_live_lease_heartbeat.sql) · [前版本升级用例](../tests/session_upgrade.rs)

**Live · 建会并发读取。** 建会使用现有 SQLite 0422 索引读取该用户的有效会话，无新增迁移。回退服务后，建会入口恢复只检查普通请求槽位的行为。[读取条件](../src/personal_keys/gateway/live/identity.rs) · [用户索引](../migrations/0422_live_owner_concurrency.sql)

**Live · 用户当前并发。** 本次读数沿用 SQLite 0422 的本地会话身份记录与用户索引。旧 Redis 的租约仍在迁移报告中单独对账。当前展示以本地会话结束时间和关闭标记为准；实际心跳失效早于会话到期的情况随租约实现验收。本次无需升级数据库，回退程序后相应页面恢复旧统计口径。[本地会话表](../migrations/0411_live_call_identity.sql) · [旧租约核对](../src/bin/easyapi-users/live_cache/leases.rs)

**账号迁移 · Spark 子账号代理回退。** 新候选库在子账号的加密快照中保存代理的回退方式、备用端点摘要和来源是否可解析。首次绑定按来源核对，冲突时整笔回滚。既有候选库仍按其已保存的端点信息核对；若要验证历史回退策略，使用同一只读来源快照重新生成候选库。沿用 SQLite 0422。回退时用相应版本的备份与配套密钥，旧程序仅核对端点。恢复和回退均待 Docker 演练。[快照查询](../src/bin/easyapi-users/proxy_route_policies.sql) · [子账号恢复](../src/accounts/import/linked_shadow.rs)

**1195 · 进程内 WS 历史响应的保留范围。** 每个已结算响应沿用已有有效期配置，且不得超过物理连接寿命。每个进程最多保存 65,536 条绑定，容量超限时先回收最早到期的条目。连接关闭时清除该连接的全部绑定。服务重启或回退后，客户端需新开会话。SQLite 最新迁移仍是 0422，本轮没有数据库升级步骤。[历史索引](../src/personal_keys/gateway/responses_ws/pool/connections/history.rs)

**1194 · WS 响应绑定的生命周期。** 使用已有的 `gateway.openai_ws.sticky_response_id_ttl_seconds`。每条可复用的物理连接最多保留一条最近完成响应的绑定，有效期同时受配置和连接寿命限制。绑定仅在当前服务进程内，服务重启、回退、连接回收均会失效。SQLite 仍为 0422，无数据升级步骤。[绑定与回收](../src/personal_keys/gateway/responses_ws/pool/connections.rs)

**1193 · WS 空闲连接与队列配置。** 可读取 `gateway.openai_ws.max_idle_per_account` 和 `queue_limit_per_conn` 及对应环境变量，默认分别为每账号 12 条空闲连接、每条物理连接 64 个等待名额。空闲上限须小于或等于每账号连接硬上限，为零时关闭归还的连接。连接池只在当前服务进程内持有传输，不向 SQLite 写入连接或等待者。SQLite 仍为 0422，回退服务后客户端重新连接。[配置](../src/gemini_config/openai_ws.rs) · [归还和到期](../src/personal_keys/gateway/responses_ws/pool/connections.rs)

**1192 · WS 容量配置。** 迁入的账号继续使用现有并发字段。`gateway.openai_ws` 下的 `max_total_conns`、`max_conns_per_account`、`dynamic_max_conns_by_account_concurrency_enabled`、`apikey_max_conns_factor` 及对应环境变量生效。显式 EasyApi 总上限继续优先，默认实例上限 512，每账号硬上限 128，动态系数默认 5。SQLite 仍为 0422，无数据升级步骤。回退到上一版将恢复原先的连接数计算与账号并发显示。[容量配置](../src/gemini_config/openai_ws.rs) · [启动入口](../src/main.rs)

**1191 · WebSocket 事件读写超时。** 原部署的 `gateway.openai_ws.read_timeout_seconds`、`write_timeout_seconds` 及对应环境变量用于 API Key 原生 WS 轮次，默认分别为 900 秒和 120 秒。SQLite 仍为 0422，无数据升级步骤。回退服务后会恢复旧实现的整轮超时和断线回执，已建立连接须重连。[部署配置](../src/gemini_config/openai_ws.rs)

**1190 · 已迁入账号的 WebSocket 上游地址和代理绑定。** 继续使用 SQLite 0422。API Key 账号从原加密凭据读取基础地址，按当前代理绑定出站；显式部署来源限制仍生效。旧部署默认按原布尔开关选择 WS 账号。仅保存模式字符串的账号需要启用原 V2 模式路由配置，或由原面板正常保存对应启用字段。超时配置读取部署文件或环境。回退可使用原数据库和密钥，旧程序对带路径的地址或代理账号可能无法选路。迁入后连接与回退待 Docker 演练。[目标与来源限制](../src/accounts/openai_ws/destination.rs) · [代理传输](../src/proxies/forward/public_image.rs)

**1189 · 个人 Key 的运行中并发与 Live 查询索引。** SQLite 0422 在未关闭的 Live 身份记录上增加用户、到期时间和 Key 索引，支持迁移后按用户查看当前占用。旧的用量历史不会恢复为活跃请求，进程内普通请求计数随请求结束释放。升级前保存一致的数据库备份及配套密钥，回退时恢复该备份并使用原版本服务。空库升级、从 0421 升级和恢复待 Docker 验证。[0422 索引](../migrations/0422_live_owner_concurrency.sql) · [运行中请求计数](../src/load.rs)

**1188 · 个人 Key 与旧用量 IP。** 候选库逐条检查个人 Key 的字段、可查找性及凭据解密结果，已删除的记录要求密文和查找摘要均为空。候选报告新增 verified_personal_keys。SQLite 0421 给原生回执新增可空 IP，并给两类历史建索引。旧原生回执无法补推 IP，迁入记录继续使用源值。升级前保存一致的 SQLite 备份和配套密钥，回退时恢复该备份并切回原二进制。升级、重跑、恢复待 Docker 演练。[迁移脚本](../migrations/0421_usage_client_ip.sql) · [候选库对账](../src/personal_keys/legacy.rs) · [重跑断言](../scripts/legacy_candidate_fixture.py)

**1187 · 历史转发配置与计费探测快照。** SQLite 沿用 0420。已迁入的账号地址、透传与 WebSocket 配置、命名空间开关均从原加密字段读取，缺省命名空间开关按关闭处理。批量再次提交地址会清除该账号的旧计费探测快照，已启用的后台探测可重新采集。回退使用相同数据库和密钥，旧程序对这些批量字段和命名空间开关的支持有限。迁入回读、快照失效与回退待 Docker 演练。[批量写入](../src/accounts/bulk_credentials.rs) · [配置读取](../src/accounts/openai_ws.rs) · [迁移后场景](../tests/auth_http/accounts.rs)

**1186 · 旧账号的错误处理策略与密钥编辑。** SQLite 沿用 0420，继续使用已加密的账号凭据对象。详情显示形状受支持的旧规则，编辑时保留省略的敏感字段。升级或回退均沿用配套数据密钥。回退后已保存的策略仍在凭据对象中，旧版编辑器对部分账号类型的回显与修改有限。迁入回读、重跑和恢复待 Docker 演练。[账号读写](../src/accounts/edit.rs) · [规则格式](../src/accounts/temp_rules.rs) · [账号加密](../src/accounts/crypto.rs)

**1185 · 历史套餐与关联账号。** SQLite 继续使用 0420。导入旧账号时使用现有来源绑定和套餐快照。候选库缺少子账号套餐行时，首次建立 Spark 绑定继承目标主账号的套餐；来源中明确记录的套餐或空值仍由原绑定触发器恢复。重跑返回原绑定。升级后遇到新的有效套餐反馈，可修复旧版保存的套餐索引和 OAuth 校验值。回退程序可读取原格式字段，需核对回退后新增反馈是否再次造成套餐不一致。实际导入、回退及对账待 Docker 验收。[关联账号恢复](../src/accounts/import/linked_shadow.rs) · [来源套餐恢复](../migrations/0202_legacy_account_tiers.sql) · [校验值更新](../src/accounts/openai_health/quota.rs)

**1184 · SQLite 0420 与旧 Antigravity 失败轮数。** 新版本增加运行计数与待绑定计数两张表。迁移工具读取同一 PostgreSQL 快照中有效账号对应的旧 Redis 键，核对数量并保存原到期毫秒数。未提供 Redis 时在摘要标明 redis_supplied 为 false。首次同源账号导入只恢复尚未过期的轮数，预检回滚；重跑读取原回执。普通账号文件可继续导入。现有 0419 实例升级后新表为空，旧 Redis 轮数需从配套快照制作候选库。回退使用升级前的 0419 数据库备份、对应程序与配套密钥，回退前核对升级后的新增业务记录。升级、导入及回退均待 Docker 演练。[迁移脚本](../migrations/0420_antigravity_internal_errors.sql) · [快照采集](../src/bin/easyapi-users/antigravity_internal_errors.rs) · [绑定恢复](../src/accounts/import.rs) · [固定版 Redis 到期规则](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/repository/internal500_counter_cache.go)

**1183 · 迁入账号的模型限流与积分开关。** 手动和定时探测读取原账号加密附加字段中的 allow_overages 及 model_rate_limits，继续使用已有的模型、共享范围和 AICredits 截止时间。未设置开关的账号按关闭处理。SQLite 沿用 0419，回退使用原账号字段，进程内的上游容量冷却随重启释放。迁入、回退读取及到期行为待 Docker 演练。[积分状态](https://github.com/AsukaCC/EasyApi/blob/dfda81d802774b467f03f3d402cc61a3173fa5ae/src/accounts/dispatch/gemini/credits.rs) · 模型限制写入（旧路径 `src/accounts/connection_test/antigravity/retry.rs`）

**1182 · 迁入账号的连接测试规则。** 探测读取原有临时不可调度规则与作用范围。普通上游错误命中规则后，账号级暂停沿用现有截止时间字段，模型级暂停沿用加密附加字段中的模型限制。SQLite 版本仍为 0419。回退程序可继续读取已保存的暂停状态。待 Docker 核对迁入规则的触发、原页面回显及回退读取。探测（旧路径 `src/accounts/connection_test/antigravity.rs`） · [规则写入](../src/accounts/temp_rules.rs)

**1181 · 旧 Antigravity OAuth 账号的项目字段。** 使用原账号 ID 和绑定代理，首次探测缺少主项目的账号时可将查得的项目写回加密凭据，保留旧备用字段。并发变更凭据或代理时丢弃过期结果。SQLite 沿用 0419，回退程序可继续读取已回填的项目和已轮换的令牌，已有暂停窗口按原截止时间到期。待 Docker 验证回退后的读取与调度。项目回填（旧路径 `src/accounts/connection_test/antigravity_token.rs`） · [令牌保存](../src/accounts/connection_test/gemini_token.rs)

**1180 · 迁入的 Antigravity OAuth 账号连接探测。** 优先读取凭据中的项目 ID，同时支持旧凭据或附加字段中的 antigravity_project_id。令牌轮换沿用加密字段和刷新租约。SQLite 版本为 0419；回退时应保留已轮换的新令牌。切换后的手动探测、定时运行与恢复待 Docker 验收。[令牌准备](../src/accounts/connection_test/gemini_token.rs) · [项目读取](https://github.com/AsukaCC/EasyApi/blob/dfda81d802774b467f03f3d402cc61a3173fa5ae/src/accounts/dispatch/gemini/antigravity.rs)

**1179 · Antigravity 账号迁移后的额度读取。** 使用现有加密账号凭据、项目和绑定代理，短期额度缓存在进程内。SQLite 沿用 0419，无需额外导入配额或改写旧备份。回退程序后进程内额度缓存释放。切换后从原账号列表核对单查、批查及代理变更后的结果，待 Docker 验收。[额度查询](../src/accounts/antigravity_usage/mod.rs) · [绑定与缓存](../src/accounts/usage_cache.rs)

**1178 · 迁移账号的主动用量刷新。** 沿用 SQLite 0419。刷新读取现有账号凭据与代理；被动窗口写回同一账号的加密数据、会话窗口与周额度投影。旧采样和旧凭据的结果不会覆盖较新记录。回退程序可继续读取写入的被动窗口，进程内的主动响应缓存随重启释放。迁移后刷新与回退读取待 Docker 验收。[采样写回](../src/accounts/claude_usage/mod.rs) · [会话窗口](../src/accounts/session_window.rs)

**1177 · Key 的迁移前后历史图表。** 沿用 SQLite 0419 与现有迁移清单，用原用户 ID 和 Key ID 查询可见的新回执与旧记录。旧账本可使用账号成本与倍率，或迁移时保存的精确账号计费积分。两者均缺失时省略受影响日期范围的模型排行。此次更改为查询逻辑，回退程序无需回写账本。切换后的金额精度、日期过滤、跨 Key 隔离待 Docker 核对。[查询实现](../src/usage_history/key_lookup.rs) · [混合账本用例](../tests/auth_http/mixed_history.rs)

**1176 · 个人 Key 最近使用时间。** 切换后，已通过鉴权的 Live 请求在被分组开关拒绝时也会更新现有 last_used_at 字段。沿用已有的条件写入，SQLite 版本维持 0419。回退程序会恢复旧写入时机。新行为待 Docker 验收。[时间戳写入](../src/personal_keys/gateway/usage.rs) · [Live 入口](../src/personal_keys/gateway/live.rs)

**1175 · 对账时区分不同 Key 的同号 Live 请求。** 配对 Redis 副本时，当前会话的时长、冻结费率和账目仅与同一用户 API Key 下的用量比较。其他 Key 或无 Key 的同号记录单独计入 live_cache_audit.calls_with_other_key_usage，按受影响会话计数。此项使用只读查询，SQLite 沿用 0419。回退程序会恢复此前按请求 ID 汇集用量的报告口径。恢复演练待执行。[源库核对](../src/bin/easyapi-users/live_cache.rs)

**1174 · 恢复旧批量编辑写入的账号名称。** 上游批量编辑允许 varchar(100) 范围内的多字节名称。同源绑定恢复按字符校验，并原样保存。普通导入走新建规则，名称超过 100 字节时在回执标出对应行。SQLite 沿用 0419，无需升级表结构或回填旧记录。软件回退会恢复此前的写入校验。恢复及重放结果待 Docker 验收。[原账号表](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/migrations/001_init.sql) · [导入实现](../src/accounts/dto.rs)

**1173 · Live 幂等键覆盖与跨切换重复扣费核对。** 面板迁移摘要的 `usage_billing_key_audit.live_usage` 按历史 Live 用量行统计当前表独有、归档表独有、两表均有、未观察到幂等键及无有效会话身份五类。工具核对同一 Key 下的请求 ID，源库与候选库逐行分类有差异时终止发布；源库本来就缺少幂等键的用量保留原状。配对 Redis 时，`live_cache_audit.open_call_expiry` 的各期限分组额外列出用量匹配且有键、有键但缺用量、有键但用量冲突的笔数。统计不会触发补扣。SQLite 沿用 0419，回退迁移程序后可按原格式读取候选库。迁移恢复演练待执行。[持久账目对账](../src/bin/easyapi-users/billing_dedup/live.rs) · [候选发布前核验](../src/bin/easyapi-users/billing_dedup.rs) · [Redis 对账](../src/bin/easyapi-users/live_cache.rs)

**1172 · 已迁移的 Anthropic 服务账号可参与计数。** SQLite 沿用 0419，计数读取既有密封凭据、分组绑定、代理和型号地区覆盖。无需补写历史账单。回退程序恢复旧的计数选号行为。迁移轮待从旧库迁入相应绑定，核对计数前后的用户余额与账单笔数。[账号调度](../src/accounts/dispatch.rs) · [计数转发](../src/personal_keys/gateway/count.rs)

**1171 · 已导入 Bedrock 账号的应用配置映射。** SQLite 沿用 0419。映射和凭据继续使用原格式，配置解析缓存只存在于进程内。新付费回执分别保存解析出的基础型号与实际调用的配置标识，重启后可按冻结报价结算。回退程序后，旧版可沿用 0419 读取这些字段，对新的不透明配置请求仍采用旧准入规则。Docker 迁移轮待核对旧映射导入、重启和回退后对账。[回执](../src/personal_keys/gateway/messages.rs) · [恢复结算](../src/personal_keys/gateway/settlement.rs) · [0419 迁移](../migrations/0419_bedrock_messages.sql)

**1170 · 已导入账号的能力标记。** 沿用 SQLite 0419 和原账号数据格式。管理员后续编辑普通 OpenAI API Key 触发探测时，结果合并到该账号最新保存的扩展字段。回退程序可读取同一字段；回退后的探测沿用旧写回逻辑。导入、重跑及恢复仍待 Docker 验收。[账号探测](../src/accounts/responses_probe.rs) · [账号导入](../src/accounts/import.rs)

**1169 · 旧 Live 用量按模型和时间核对。** PostgreSQL 预检读取每条 Live 回执的 requested_model、upstream_model 和 created_at，候选 SQLite 库安装时逐行摘要核对两个原始可空型号以及 UTC 微秒时间。即便总笔数、时间范围、时长和扣款总额均相同，单笔错位仍会令该批次对账失败。数据库沿用 0419，回退程序后恢复原版对账字段。回退前需核对新记录中以 ARN 调用的交易。升级与恢复留待 Docker 验收。[对账实现](../src/bin/easyapi-users/archive/live.rs) · [候选库写入](../src/bin/easyapi-users/archive.rs)

**1168 · Bedrock 付费回执，待演练。** SQLite 从 0418 升至 0419 时给 message_calls 增加可空且写入后不可变的 bedrock_upstream_model，并更新用量视图。旧行保留空值，继续使用已有型号；新交易分别保存实际 Bedrock 型号与计量型号。用户和账号导入格式沿用原格式。回退使用升级前的 0418 备份和对应服务程序，恢复前先导出并对账升级后的新流水，避免丢失这段时间的交易。本轮未执行数据库升级或恢复。[迁移脚本](../migrations/0419_bedrock_messages.sql) · [计费写入](../src/personal_keys/gateway/messages.rs)

**1167 · 已导入的 Bedrock 账号参与计数选号。** 复用账号类型、凭据字段、模型映射和分组关系。本次沿用 0418 数据库；回退服务程序即可恢复此前的计数选号行为。[调度](../src/accounts/dispatch.rs)

**1166 · SQLite 0418，Vertex 付费消息的上游版本。** 新增可空的上游版本列，按原生日期名称写计量模型，按实际发送的名称写上游版本，两个字段随准入一起入库。原回执该列为空，历史视图回退到原字段。用量和扣款幂等标识保留实际发送的模型名。回退使用升级前配套备份及 0417 二进制；切换前应对账升级后的新增交易。空库、0417 升级和备份恢复均留待 Docker 演练。[迁移脚本](../migrations/0418_vertex_messages_revision.sql) · [结算](../src/personal_keys/gateway/settlement.rs)

**1165 · 已导入的 Anthropic 服务账号用于付费消息。** 读取原 `service_account_json` 或 `service_account`、项目、地区及模型地区覆盖。复用已加密保存的账号凭据与代理，Google 签发的短期令牌驻留内存。本次无需升级数据库，回退可使用上一版二进制。账号备份的导入、重跑与实际调用留待迁移验收。[服务账号读取](../src/accounts/vertex.rs) · [账号调度](../src/accounts/dispatch.rs)

**1164 · SQLite 0417，旧 Redis 账号容量。** 0416 升级添加容量归档表和毫秒到期字段，已有运行记录沿用原秒级期限。制作候选库时，通过已有 EASYAPI_LEGACY_REDIS_URL_FILE 提供与停止写入后的 PostgreSQL 配套的 Redis 快照；未提供时在报告标记 redis_supplied 为 false。候选记录以源账号 UUID 归属，会话标识在 SQLite 仅保存与网关一致的带密钥摘要。候选报告核对分钟计数行、会话桶、成员与去重后的分组绑定。旧候选库升级后相应归档为空，要迁入仍有效的缓存需从配套源快照重新制作候选库。账号首次绑定按当时期限恢复。超过源分钟的计数自然失效，已恢复的成员仍须符合账号空闲时限才计入活跃会话。CLI 的目标预检将首次导入预计数量与已绑定账号原回执分列，实际导入继续输出原账号映射。消息排队锁在切换前排空。回退使用停写并完成对账的升级前数据库和配套密钥。实际升级、重跑与恢复待 Docker 演练。[迁移脚本](../migrations/0417_legacy_anthropic_capacity.sql) · [分组绑定归档](../src/bin/easyapi-users/anthropic_capacity/bindings.rs) · [导入工具](../scripts/import-account-backup.py)

**1163 · 消息队列切换。** 沿用 SQLite 0416，从已导入账号的加密 extra 读取新旧队列字段。部署配置可使用原 YAML 字段或对应环境变量。串行锁与最近一分钟的释放时间仅保存在当前进程，切换或重启后重新建立。切换及回退时先排空旧实例的在途消息、核对发送回执，再切换流量，避免两个进程同时按各自的锁放行同一账号。数据库与密钥无需转换，实际切换恢复待 Docker 迁移轮验证。[租约生命周期](../src/load/message_queue.rs) · [部署参数](../src/gemini_config/user_message_queue.rs)

**1162 · SQLite 0416，账号会话占用。** 新表保存账号级到期时间、会话摘要、活动时间和在途回执引用。升级自 0415 时占用为空。固定上游 Redis 里仍有效的会话占用尚未导入，切换后的首批请求会重新登记。现有加密账号配置、原生费用回执和同源历史用量沿用现有读取路径。迁移轮需核对空库和 0415 升级、进程重启、计量恢复与会话到期。回退前停写并对账新回执，使用相配的升级前备份和密钥。本轮未执行数据库升级。[迁移脚本](../migrations/0416_anthropic_account_sessions.sql) · [费用来源](../src/usage_history/admin/account_usage.rs)

**1161 · SQLite 0415，账号分钟计数与会话绑定。** 两张新增运行状态表分别按账号保留最近一分钟桶、按分组和会话摘要保存一小时绑定。升级时两表初始为空；旧 Redis 内仍有效的短期绑定及当分钟计数尚无导入步骤，切换时可能重新选账号、当分钟按零起算。旧账号配置及计费回执沿用 0414 的数据。Docker 迁移轮需核对从空库和 0414 升级、原分钟内重启、跨分钟、到期及配套备份恢复。回退使用升级前的数据库与密钥，先核对切换后的用量和余额变更。本轮未执行数据库升级。[迁移脚本](../migrations/0415_anthropic_account_capacity.sql) · [绑定与计数](../src/accounts/dispatch/capacity.rs)

**1160 · 账号导入的自定义中继与代理引用。** SQLite 沿用 0414。调度读取现有账号加密数据中的 custom_base_url_enabled、custom_base_url 和已解析的代理引用。本轮没有改写旧数据或执行迁移。回退本轮程序后，已导入的中继字段仍在原库存储，旧程序可能无法调度这类账号。Docker 迁移轮需核对同一账号在重跑和恢复后仍指向同一代理。[导入](../src/accounts/import.rs) · [代理装载与编码](../src/proxies/forward.rs)

**1159 · SQLite 0414，Anthropic 缓存计费回执。** 增加 cache_ttl_overridden，默认值为 0。已有 Rust 回执沿用原用量分类与标记。新回执在 sending 转为 metered 的同一条更新中写入 5m/1h 数量、标记和费用，恢复结算读取已保存值。旧 PostgreSQL 用量档案继续使用原记录中的标记。迁移轮需核对升级前后的旧账、两种目标时长及进程中断后的单次结算；回退前停写并对账切换后回执，使用配套旧库备份和密钥恢复。本轮未执行数据库升级。[迁移脚本](../migrations/0414_anthropic_cache_ttl_usage.sql) · [原生回执](../src/personal_keys/gateway/messages.rs) · [历史投影](../src/usage_history/repo.rs)

**1158 · SQLite 0413，独立账号当前模型指纹快照。** 新候选库从同一只读 PostgreSQL 快照提取活动独立账号的 model_fingerprint，按来源和账号 UUID 加密。预检报告以 linked_rows.account_fingerprint_snapshots 记录带此键的账号数。SQLite 用 NULL 表示旧候选库未采集，用空 BLOB 表示已确认缺键，显式 JSON null 随字段加密。历史表、定时计划和关联子账号沿用各自的归档流程。旧候选库需要这项校验时，可从对应来源重新制作候选库。尚未运行升级或恢复；回退前应停写并对账升级后的任务与扣款，再恢复配套的升级前备份和密钥。[数据库迁移](../migrations/0413_account_fingerprint_snapshot.sql) · [源采集](../src/bin/easyapi-users/account_observations.rs)

**1157 · 已迁入账号的模型指纹采样。** SQLite 沿用 0412。后台可领取 Anthropic OAuth、Setup Token 的有效排队快照；每轮按既有选定 Key、分组、账号及计费记录检查后再采样。原生协议的测试用量保留请求模型、实际发送模型及提供方报告的模型。Docker 迁移轮应对照旧库核对已绑定账号的历史与排队期限，检查重跑、任务取消及进程中断后回执是否重复。此次未运行迁移或切换服务。[队列领取](../src/accounts/fingerprint/jobs/queue.rs) · [按轮结算](../src/personal_keys/gateway/fingerprint.rs) · [历史迁移](../src/bin/easyapi-users/fingerprint_history.rs)

**1156 · 已导入 Anthropic 账号的连接探测。** 服务从账号密文读取 OAuth 与 Setup Token 的 access_token，使用已有代理绑定和账号类型。此次只调整探测与管理权限，数据库版本沿用 0412。迁移验收时可从账号管理页任选两类已绑定账号核对缺令牌、选模、权限和探测后的账号状态；账号重跑与对账仍在 Docker 迁移轮执行。[连接入口](../src/accounts/connection_test.rs) · [请求构建](../src/accounts/connection_test/claude.rs)

**1155 · SQLite 0412，独立账号保护配置。** 新候选库从只读 PostgreSQL 采集活动独立账号的保护标记、开关、作用域与完整性模式。预检的 `linked_rows.account_protection_snapshots` 记录实际带这些字段的账号数。影子账号沿用已加密的完整子账号配置。SQLite 用 NULL 标识未采集，用零长 BLOB 标识已核对且没有这些字段，非空快照以来源及旧账号 UUID 绑定加密并回读核对。首次绑定时从来源补回缺失的顶层字段和标记中缺失的 prev；显式值冲突返回 409，普通 JSON 导入沿用原流程。已有候选库升级后保留未采集状态。0412 尚未执行；回退前停写，保全并对账切换后新增绑定和业务记录，再恢复升级前数据库、密钥及服务版本。[0412 脚本](../migrations/0412_account_protection_snapshot.sql) · [采集与安装](../src/bin/easyapi-users/account_observations.rs) · [来源核对](https://github.com/AsukaCC/EasyApi/blob/f23233d4dd4f2b13b78291207f1238072dcc041a/src/accounts/protection/legacy.rs)

**1154 · SQLite 0411 Live 会话归属。** 新表使用 SHA-256 通话标识摘要、用户、Key、分组、创建、到期及关闭时间完成控制连接的查找。已发布的身份和期限固定，关闭后不可重新打开。升级时创建空表。旧 Redis 会话仍按切换预检和排空流程处理，本次没有拷贝活动控制权或上游凭据。迁移尚未执行。回退时先停写并核对升级后的会话与扣款，再恢复配套的升级前数据库、密钥及服务版本。[迁移脚本](../migrations/0411_live_call_identity.sql) · [只读归属查询](../src/personal_keys/gateway/live/identity.rs)

**1153 · SQLite 0410 参考图计量。** 升级时成对复制旧 Grok 与 OpenAI WebSocket 图片输入和缓存计数，重建历史视图及终态约束，允许普通 Responses HTTP、Chat Completions 和两者之间的协议转换回执存储同类计数。回执保留客户端与上游两个端点。迁移尚未执行。Docker 迁移轮需核对旧回执标识、类型、费用、计数和终态写保护。回退须停写，对账并保全切换后新增扣款，再恢复升级前数据库、对应密钥与旧服务版本。[迁移脚本](../migrations/0410_responses_http_image_input.sql) · [升级场景](../tests/session_upgrade.rs)

**1152 · 旧 Live 控制记录有效期和持有者。** 切换预检在同一个只读 Redis 事务内采集当前时间、会话元数据和控制记录剩余毫秒数。按开闭状态统计没有缓存有效期、缓存早于通话截止、截止未知等情况，另统计活动控制器无持有者、闲置或已关闭控制器残留持有者、旧记录缺字段。二次读取并发槽时也核对控制权持有者。报告仅输出计数。SQLite 版本沿用 0409，回退此工具版本无需转换数据。实际结果待 Docker 演练。[核对实现](../src/bin/easyapi-users/live_cache.rs) · [租约复核](../src/bin/easyapi-users/live_cache/leases.rs)

**1151 · SQLite 0408 → 0409。** 放宽两个既有图片输入计数字段的适用范围，允许原生 Responses WebSocket 在只返回文本时保存图片输入及缓存子集。脚本成对复制历史计数，保留旧 Grok 回执的请求标识和扣款指纹，重建用量视图及终态写入触发器。Docker 演练将对比旧 Grok 回执的请求标识、费用、图片输入及缓存数量，并验证结算后不能重写。实际库尚未升级。回退前先停写，对账新增扣款和待结算回执，使用成对的升级前数据库备份、密钥和旧程序恢复。[0409 脚本](../migrations/0409_responses_image_input.sql) · [升级场景](../tests/session_upgrade.rs)

**1150 · SQLite 0407 → 0408。** WebSocket 图片轮复用原 HTTP 回执报价列。脚本在替换列约束前逐行复制已有非空报价，并重建三个触发器。Docker 升级场景须核对旧 HTTP 回执的报价原文、请求标识、类型和预留金额，以及升级后报价的不可变性。实际库尚未升级。回退时先停写，对账切换后的用量、扣款及待结算回执，再使用配套的升级前数据库备份、独立密钥和旧服务版本恢复。[0408 脚本](../migrations/0408_responses_socket_image_quote.sql) · [升级场景](../tests/session_upgrade.rs)

**1149 · SQLite 0406 → 0407。** 普通 Responses HTTP 回执新增可空图片报价。旧回执以空值沿用原价，发送中的混合回执可在进入已计量状态时保存图片证据，重启结算使用入站时保存的价格。升级脚本同时更新历史用量视图。Docker 演练将从空库和 0406 升级，核对旧记录与新回执，并在停写后验证备份、密钥和钱包流水。回退前须对账升级后产生的扣款及待结算回执，再恢复配套的升级前备份和服务版本。本轮仅编写迁移，实际库未升级。[迁移脚本](../migrations/0407_responses_image_quote.sql) · [升级场景](../tests/session_upgrade.rs)

**1143 · 用户登录资料与账号备份预检。** 平台用户导入在只读 PostgreSQL 快照中统计 bcrypt 编码问题。候选 SQLite 库逐人核对身份、哈希、角色、状态、目录与登录限制；绑定 TOTP 的用户还需用目标密钥验证保存的因子及其启用时间。候选报告增加 verified_totp_bindings，仅输出已核对的绑定数。账号 ZIP 导入先检查全部文件中的账号字段类型，再发送单账号请求；业务冲突仍由目标预检或提交事务判定。SQLite 沿用 0406，可回退工具与服务版本，旧版的核对范围较少。实际迁移、重跑和恢复结果待 Docker 演练。[候选库核对](../src/bin/easyapi-users/rehearsal.rs) · [因子写入](../src/auth/mfa/repo.rs) · [账号备份预检](../scripts/import-account-backup.py)

**1141 · 旧部署配置 / Gemini OAuth。** Rust 读取旧 YAML 的 `gemini.oauth.client_id`、`client_secret` 和 `scopes`，同名非空环境变量逐项优先。客户端配置由服务读取，与用户记录、账号备份分开。SQLite 沿用 0406。若回退至仅从环境获取客户端配置的 Rust 版本，须恢复对应的环境变量并重启。旧配置加载与刷新结果待 Docker 演练。[固定版字段](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/config/config.go#L155) · [部署配置](../src/gemini_config.rs) · [换码](../src/accounts/gemini_oauth/exchange.rs)

**1139 · SQLite 0405 → 0406。** 新迁移替换 message_calls 的插入触发器，允许五个供应商平台在 HTTP 文本调用时保存 provider-text-v1 及冻结的报价；已有回执行和价卡不需改写。回退时先停写，核对备份点之后的用量、未结算回执和钱包流水，再恢复升级前一致备份及对应密钥。旧程序无法识别新回执版本。空库安装、从 0405 升级及恢复待 Docker 演练。[迁移脚本](../migrations/0406_provider_text_receipts.sql) · [旧回执场景](../tests/session_upgrade.rs)

**1138 · 旧 Live 通话的截止时间核对。** 配对 Redis 副本中创建时间损坏而到期时间有效的未关闭会话，按到期时间与采样时钟比较，计入已到期或未到期，并参与最晚期限汇总。时长与费用仍需要各自的源数据才能核对。此项修改的是只读预检的汇总算法，当前 SQLite 版本为 0405。恢复演练待 Docker 执行。[切换预检](../src/bin/easyapi-users/live_cache.rs) · [固定版读取](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/repository/gateway_cache.go#L240)

**1132 · 未关闭 Live 通话的截止时间与用量。** 提供配对 Redis 副本时，报告 live_cache_audit.open_call_expiry 以扫描开始时的 redis_sample_ms 为参照，将有效身份的 pending、observer 和 proxy 会话分为未到期、已到期和无法确定期限三组。每组分别列出唯一匹配的用量、没有用量、身份不符及多条用量；latest_unexpired_deadline_ms 给出样本中最晚的未到期截止时间。实际停写点与副本读取时刻可能不同。原网关先提交结算再标记关闭，核对遗留费用时应同时查看扣费幂等记录。应用库沿用 0405，回退迁移工具即可恢复旧报告格式。结果待 Docker 演练。[对账实现](../src/bin/easyapi-users/live_cache.rs) · [固定版结算顺序](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/openai_live.go#L901)

**1130 · 账号备份 / 结构预检与绑定对账。** 本地检查只在导入包和代理的固定字段处拒绝重复键，账号及其扩展对象按源字节传递。代理整数按有符号 64 位读取。单账号导出按源工具检查跳过影子的数量，摘要覆盖 JSON 值本身。目标读取已有绑定时，若账号数据或回执行号偏离第 0 行即返回 MIGRATION_BINDING_INCONSISTENT，需核对候选库和原始备份。应用库沿用 0405，无新增 SQL 迁移。回退工具和服务版本会恢复之前的预检及重跑判定。零写入和重跑结果待 Docker 演练。[源导出](../scripts/account-export/main.go) · [预检工具](../scripts/import-account-backup.py) · [目标导入](../src/accounts/import.rs)

**1129 · 平台用户 / 余额通知邮箱。** 从同一冻结快照重建候选库可应用本次规范化。源暂存记录和摘要保留原值，候选库写入固定版可读的小写字段对象数组，空列表写为 []。写入后在同一连接回读个人资料和通知设置。应用库沿用 0405，既有候选库需重建才会更新这些字段。回退可使用原迁移工具和切换前备份。旧格式、重复字段、重跑与恢复的实际结果待 Docker 演练。[预检](../src/bin/easyapi-users/preflight.rs) · [写入与核对](../src/bin/easyapi-users/rehearsal.rs)

**1123 · 配对 Redis 快照中的 Live 并发残留。** 迁移预检和候选构建的 `live_cache_audit.slot_inventory` 列出实际扫描到的槽位、已匹配会话的槽位，以及缺少匹配引用的槽位和租约数。匹配同时要求槽位类别、所属身份原值和租约一致，关闭但尚留在快照的会话也是有效引用。无对应会话、会话元数据不完整、租约出现在别的身份下，都可能产生未匹配项。有效期以读取 Redis 副本时的服务器时间为准，演练与生产停写点之间的时间差会改变新鲜度。临时 SQLite 只保存槽位键和租约的摘要，报告输出计数。工具只读旧库，沿用应用库版本 0405，回退迁移工具即可恢复原报告格式。实际恢复结果待 Docker 演练。[反向核对](../src/bin/easyapi-users/live_cache/slots.rs) · [正向核对](../src/bin/easyapi-users/live_cache/leases.rs)

**1122 · SQLite 0404 → 0405。** 升级脚本扩展现有回执的入口约束，允许 Grok 的 Messages 调用分别记录 Responses 或 Chat Completions 上游。脚本逐行保留已有的 Messages 标志及简易计费模式，重建价格校验、不可变约束、钱包预占视图和用量历史视图。升级会重写回执表，实际耗时与临时空间待使用代表性数据库测量。回退时停止新请求，核对未结算回执，恢复升级前的一致备份及配套密钥，对账备份后的用量、扣款和搜索次数。空库安装、0404 升级和备份恢复均待本地 Docker 演练。[升级脚本](../migrations/0405_grok_messages.sql) · [升级样本](../tests/session_upgrade.rs)

**1116 · SQLite 0403 → 0404。** 新回执保存 Messages 计费模式，旧回执按原模式继续结算。钱包预占查询排除简易模式的 Messages、Gemini 和媒体回执，账号和用户的并发占用仍单独计算。切换前保存一致备份和配套密钥。回退时先停止接收新请求，处理待结算回执，再恢复与 0403 程序配套的数据库、密钥并对账备份后的用量及余额。旧服务直接结算新库中的简易回执会有误扣风险。升级、重跑及恢复演练均待 Docker 验收。[升级脚本](../migrations/0404_messages_billing_mode.sql) · [旧回执样本](../tests/session_upgrade.rs)

**1110 · SQLite 0402 → 0403。** 新增不可变的媒体计费模式字段。旧回执默认使用原标准模式。升级后创建的简易模式图片回执、完片视频回执分别保存计量时适用的规则。回退到旧程序时恢复升级前的 SQLite 备份及其配套独立密钥，避免将简易回执按标准模式扣费。升级与恢复演练待 Docker 验收。[迁移脚本](../migrations/0403_media_billing_mode.sql) · [恢复结算](../src/personal_keys/gateway/settlement.rs)

**1107 · Live 历史价格与用量字段对账。** 同一 PostgreSQL 快照与 SQLite 候选库按用量 ID 顺序核对用户倍率、账号倍率、统计成本、账号侧费用及计费模式，保留十进制有效位和空值。字段不一致时原有逐行摘要核对会阻止发布。有配对缓存时，报告新增 `live_cache_audit.group_tariff`。仅对唯一匹配身份、计费分组、订阅和计费类型的行比较价格。分钟价显式 null 使用 0.05，零价按免费处理，缺少价格证据单独计数。分组价格推算与账面金额的偏差仅用于排查，渠道价可能覆盖分组价，动态折扣可能改变实际费用。该检查沿用 SQLite 0402，只读历史数据，回退迁移工具即可恢复原报告格式。[配对核对](../src/bin/easyapi-users/live_cache.rs) · [逐行摘要](../src/bin/easyapi-users/archive/live.rs)

**1106 · 切换时尚未过期的账号复制请求。** SQLite 0402 增加复制回执表。新候选库按作用域、键摘要、请求指纹、锁期限、到期时间及状态逐条核对，成功响应先脱敏，再加密保存。原响应中的旧 UUID 和名称用于重放；实时恢复按 0401 的来源绑定返回目标账号。截断响应仍占用原键。仅升级已有 0401 候选库会得到空回执表，补齐当时的回执需要同一份 PostgreSQL 快照。降级使用升级前的一致备份和配套密钥，对账备份后已接管的请求及新增副本。[迁移脚本](../migrations/0402_legacy_account_duplicate_receipts.sql) · [候选库安装](../src/bin/easyapi-users/duplicate_replays.rs)

**1105 · 账号复制记录与切换后重试。** SQLite 0401 增加来源清单及按操作摘要索引的历史账号表。构建候选库时逐行对账，并记录总数。按来源首次导入时，文件中的有效复制标记须与旧库一致。恢复同一次操作需要原身份、原请求键及对应账号的来源绑定。0400 候选库升级后缺少旧库摘要，接续旧操作需从同一 PostgreSQL 快照重建候选库。回退到 0400 使用升级前的一致备份与配套密钥，复核备份之后的绑定、回执和新增副本。[数据库迁移](../migrations/0401_legacy_account_duplicates.sql) · [候选库构建](../src/bin/easyapi-users/account_profit.rs)

**1103 · 建号中断与恢复。** SQLite 0400 新增账号创建隐私任务表，关联已有幂等回执，记录目标摘要和租约。0399 及更早版本的已完成回执升级后继续重放。服务在外部请求和本地提交之间退出时，保留期内用原管理身份、原键和原请求重试，租约到期后可继续；供应商可能再次收到相同的关闭训练请求。降级前核对待处理表与账号状态，回到 0399 使用升级前的一致备份和配套密钥，另行对账备份后建号及供应商隐私状态。[迁移脚本](../migrations/0400_account_create_privacy.sql) · [恢复处理](../src/accounts/create/privacy.rs)

**1102 · 切换后轮换已绑定账号凭据。** 本次沿用 SQLite 0399。管理员轮换目标账号密钥或接入地址后，与原配置关联的计费观测会失效。回退代码版本时，已经提交的轮换仍保存在目标库。如需从较早备份恢复数据库，需核对备份后在供应商侧轮换的密钥与本地账号，恢复演练待 Docker 执行。[账号更新](../src/accounts/edit.rs) · [原绑定回执](../src/accounts/import.rs)

**1101 · 切换后用受限管理 Key 新建账号。** 此流程使用现有 SQLite 0399 账号密文、权限记录与分组关系。新建触发的隐私设置可能在供应商端生效，服务版本回退后这些外部设置仍然有效；可在原账号页面查看状态并与供应商端核对。旧库账号首次绑定和已绑定回执仍沿用来源恢复流程。[建号权限](../src/accounts/create/scoped.rs) · [隐私结果](../src/accounts/privacy.rs)

**1100 · 核对代理自身的回退关系。** 新候选库将回退模式和直接备用端点的带密钥摘要加入账号路由密文，复用 SQLite 0399。对普通账号和父账号的当前代理、可回切原代理，首次绑定均要求模式一致；指定备用代理时，目标端点须唯一且与源匹配。该核对覆盖直接备用关系。旧候选仍按已有字段核对，需要新证据时从同一停写点重建候选。已绑定的重跑读取既有回执。回退服务版本后，旧代码只能核对原有字段；切换前需另行对账随后新增的绑定。[来源采集](../src/bin/easyapi-users/account_fallback.rs) · [首次绑定](../src/accounts/import/fallback.rs)

**1099 · 账号时间字段。** SQLite 0399 在来源清单中增加可空的更新时刻。已有绑定能按来源找到旧创建时刻时，升级会修正目标创建时间并保留本地更新时间。首次绑定旧候选库时优先采用可核对的历史字段；未归档更新时间的记录沿用原有导入规则。需要全部源更新时间时，从同一停写点重建候选库。回退到 0398 请使用升级前的一致备份及配套密钥，并核对备份后的账号编辑与绑定。[迁移脚本](../migrations/0399_account_source_timestamps.sql) · [时间字段导入](../src/accounts/import.rs)

**1098 · 旧账号的当前路由。** SQLite 0398 给来源账号清单增加可空列。新建候选库用空字节串表示普通账号直连，指定代理保存在与来源及账号关联的密文中，到期回退沿用 0397 的独立记录。候选构建按三类来源行数对账。0397 及更早的候选库仅升级结构时，新列为 NULL；需要核对首次绑定的普通账号路由时，请从原停写点快照重建候选。重跑已成功的绑定沿用原回执。降级可恢复 0397 时的一致备份和配套密钥，需单独对账备份后新增绑定及管理员的代理修改。[升级脚本](../migrations/0398_account_assigned_routes.sql) · [来源统计](../src/bin/easyapi-users/preflight.rs)

**1097 · 迁入 OpenAI 分组的 Live 开关和实时分钟价。** 配置从既有分组记录读取，SQLite 沿用 0397。迁移恢复时，用该组 Key 核对普通模型调用的计费，同时确认 Live 开关的读回值。该行为修复可随服务版本回退，无新增数据转换。[分组快照对账](../src/bin/easyapi-users/archive/live.rs) · [分组配置](../src/groups/mod.rs)

**1096 · 迁入账号的代理回退状态。** SQLite 0397 新增来源账号回退关系归档表。构建新候选库时，迁移工具从只读快照提取当前和原代理，并按账号加密保存用于比对的带密钥摘要。已升级的旧候选库此表为空；需要这项数据时须从同一停写点重新构建候选，并在首次绑定前准备相应代理。已绑定账号重跑沿用原回执。回退到 0396 使用操作前的一致备份和配套密钥，另行核对其后手工回切、账号路由与到期状态。迁移恢复演练待执行。[结构升级](../migrations/0397_account_fallback_origins.sql) · [来源采集](../src/bin/easyapi-users/account_fallback.rs) · [比对](../src/accounts/import/fallback.rs)

**1095 · 账号管理文件 / 已有模型能力。** 导入后首次手动同步可读取旧快照的上下文上限，并对缺项查询公共注册表。有完整能力可保存时，在账号加密记录内写入模型及来源。SQLite 沿用 0396；恢复同步前的能力快照可使用操作前的目标库备份及配套密钥。恢复演练待 Docker 验收。[快照写入](../src/accounts/models/sync.rs)

**1094 · 迁入 OpenAI OAuth 账号后的模型同步。** 目标实例使用迁入账号的授权、父子关系及代理。普通 OAuth 账号成功同步后更新目标账号的加密目录，若上游拒绝凭据，按现有规则更新凭据所属账号的认证状态或冷却期。SQLite 仍为 0396；回退到同步前状态需使用操作前的目标库备份及配套密钥。迁移、重跑与恢复尚待 Docker 演练。[同步写回](../src/accounts/models/sync.rs) · [认证状态](../src/accounts/codex_catalog/oauth.rs)

**1093 · 迁入账号的模型目录。** 普通导入或来源绑定后的账号使用已有凭据、代理和协议配置发起手动同步。成功同步会替换目标账号的本地目录快照；Gemini OAuth 续签或自动发现项目时也可能更新该账号的加密凭据。迁移和恢复后需在原页面按账号核对目录，回退服务时应保留供应商已轮换的新凭据。SQLite 沿用 0396，无结构升级或历史数据回填。本项待 Docker 演练。[凭据准备](../src/accounts/connection_test/gemini_token.rs) · [快照写入](../src/accounts/models/sync.rs)

**1092 · 账号文件的长上下文计费开关。** 普通导入新建的 OpenAI 账号与手工创建使用相同默认值。通过来源绑定恢复时仍区分历史字段缺失、显式关闭及显式开启。本批无需回填，SQLite 沿用 0396。[导入字段处理](../src/accounts/dto.rs)

**1091 · 来源 Live 控制归属及并发租约。** 有配套 PostgreSQL 和 Redis 快照时，check-history 和 build-candidate 报告新增 control_binding 与 concurrency_leases。控制归属按来源 Key 核对用户和入口分组；租约按会话是否关闭分别统计，用 Redis TIME 与三个有序集合的分数判断读取时的状态。扫描期间变化的会话单列。该对账仅读取来源副本；运行中的通话仍由旧网关处理。SQLite 版本为 0396，本批回退迁移工具无需反向转换。实际迁移和恢复待 Docker。[对账](../src/bin/easyapi-users/live_cache.rs) · [租约查询](../src/bin/easyapi-users/live_cache/leases.rs)

**1090 · SQLite 0396 调度通知。** 升级为两张通知表增加消费状态和查询索引，分组通知另有待处理去重键。升级前的通知视为待消费，保留原有账号、分组与绑定记录。服务启动后处理遗留通知，备份恢复后继续处理待消费行。此处涉及 Rust 本地队列。退回 0395 时先停写，核对升级后的业务变更，使用升级前的数据库一致备份及其配套外部密钥恢复。空库升级、0395 升级、重启及恢复均待 Docker 验收。[0396 迁移](../migrations/0396_scheduler_outbox.sql) · [消费事务](../src/accounts/scheduler_outbox.rs)

**1089 · 旧 Rust 账号创建回执的过渡。** SQLite 沿用 0395。旧单建、批建回执包含管理员与请求的指纹，同一管理员曾签发管理 Key 时，无法由该指纹还原凭据来源。新服务遇到仍有效的旧回执且来源不明时返回 503，保留旧行；未签发过管理 Key 的管理员会话仍可按旧指纹重放。已软删除的管理 Key 也参与来源判断。遇到 503 后先用原建号结果核对目标账号；过期后按新请求处理。回退旧服务时，它无法读取新作用域的回执，须核对切换后的账号并排空在途重试，或使用配套备份和密钥恢复至切换前状态。上述行为待 Docker 演练。[回执读取与写入](../src/proxies/create/receipt.rs)

**1088 · 来源绑定的调度通知。** 首次导入父账号或补回关联影子时，账号与组通知在该次来源绑定事务中生成。保留源组 ID 和优先级，同时核对已归档分组的删除状态。预检回滚这些通知，重跑复用已绑定账号。迁入账号沿用源隐私状态。SQLite 沿用 0395；旧绑定回执重放不会补发历史通知。回退时如需撤销已提交的导入，应使用配套的导入前数据库备份及密钥，并核对切换后新增的绑定、回执和调度记录。数据库恢复演练待 Docker 执行。[来源绑定](../src/accounts/import.rs) · [关联影子恢复](../src/accounts/import/linked_shadow.rs)

**1087 · 恢复旧账号的调度值与额度窗口。** 在候选库按来源绑定单个账号时，保留导出时的有符号 32 位优先级、并发、保护开关和额度窗口。普通页面导入创建独立账号，会初始化保护和配额；已有绑定重跑沿用已提交的回执。SQLite 沿用 0395，无结构升级。此前已绑定且并发值在导入时被归一化的账号不会由此次变更追溯改写；需用原导出和候选库对账，涉及这类账号时从切换前备份重建候选并复核后续修改。恢复演练待 Docker 执行。[数据规则](../src/accounts/dto.rs) · [导入与重放](../src/accounts/import.rs) · [旧库字段类型](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/migrations/001_init.sql) CRS 外部账号同步按新建和更新分别处理。远端元数据不能覆盖已有账号的保护开关、范围和回退快照。[同步写入](../src/accounts/crs/write.rs)

**1086 · 迁入管理员调账回执。** SQLite 0395 新建独立的来源清单和调账回执表。预检从同一只读快照采集仍有效的管理员会话及管理 Key 策略回执。构建候选库时加密可重放的用户快照，核对各行、来源和数量，输出可重放、不可读、处理中、可重试失败四类计数。旧候选仅升级结构时，两张表为空；从原一致快照重建后才能为迁入钱包启用调账。回退至 0394 前先停写，独立保留数据库备份与对应外部密钥，核对切换后新增的余额变动、赠金、返利和回执，再恢复升级前的配套版本。恢复演练待 Docker 执行。[0395 迁移](../migrations/0395_admin_balance_replays.sql) · [候选库回执核对](../src/bin/easyapi-users/balance_replays.rs)

**1085 · 旧站推广返利设置。** 候选库构建在同一来源快照中采集并回读专用转入天数，管理员充值开关沿用旧充值策略记录。若专用天数缺失、为空、非整数或非正数，设置页按旧赠金有效天数回显，上限 3650 天，两个值均不可用时取 90 天。固定版转入流水的赠金到期时间为空，实际入账继续沿用该行为。SQLite 沿用 0394；需从相同来源快照重建才能补入旧候选遗漏的专用设置。回退时保留新产生的充值及返利流水并核对幂等回执。功能与迁移恢复待 Docker 演练。[候选库构建](../src/bin/easyapi-users/candidate.rs) · [固定版转入实现](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/repository/affiliate_repo.go)

**1084 · 创建用户的默认值。** SQLite 0394 更新创建策略视图。首次升级沿用本地或已对账的旧站默认余额及订阅。管理员后续修改写入独立设置行，源记录继续用于迁移对账；旧站缺少可核实的创建策略时维持原来的受限状态。默认等级沿用现有等级规则表。本次升级不遍历用户或补发余额。退回 0393 时用旧版本及匹配密钥恢复升级前的一致备份，先核对恢复点之后的新建用户、订阅和资金流水。升级、迁入后修改和备份恢复均待 Docker 验收。[SQLite 迁移](../migrations/0394_creation_policy_settings.sql) · [候选库来源校验](../src/bin/easyapi-users/creation_defaults.rs)

**1083 · 迁入站点的 TOTP 开关与部署密钥。** 迁入的启用状态取自源库，管理接口另行显示当前部署是否提供有效的 `TOTP_ENCRYPTION_KEY`。缺少该配置的已启用站点仍能保存原值；关闭后再次启用须配置 32 字节十六进制密钥并重启服务。原生及迁入验证器沿用现有封装和恢复密钥，本次没有重写因子或改变恢复依赖。SQLite 版本为 0393，无新增迁移；恢复效果待 Docker 演练。[密钥加载](../src/auth/keys.rs) · [设置更新](../src/settings/repo.rs)

**1082 · 全局双因素策略。** 从同一 PostgreSQL 快照读取 totp_enabled 和 step_up_enabled，沿用固定版的精确字符串 true 语义。预检及构建在候选库中一起写入、核对两个开关，并在 two_factor_policy 下报告来源行数及生效值。关闭新绑定时，历史用户已绑定的验证器仍单独迁入；已开启的敏感操作二次验证继续要求本会话完成验证。审计保留期与会话绑定的采集及还原共用有序清单。SQLite 仍为 0393，已发布候选库需从同一源快照重建才能纳入这两个开关。原演练恢复流程待 Docker 验证。[安全设置](../src/bin/easyapi-users/security_settings.rs) · [预检](../src/bin/easyapi-users/preflight.rs) · [构建](../src/bin/easyapi-users/candidate.rs)

**1081 · 旧安全设置及会话的升级。** SQLite 0393 增加可空的刷新凭据绑定摘要和安全设置表。旧平台的 session_binding_enabled 原值逐项采集并在候选库回读对账，缺失时默认关闭。已有 Rust 会话无需批量重签，下次刷新时记录该请求的指纹。部署回退需还原升级前的数据库备份及配套密钥，回退点之后的会话和业务写入随数据库恢复点回退。空库、0392 升级与备份恢复待 Docker 验收。[数据库迁移](../migrations/0393_session_binding.sql) · [候选库构建](../src/bin/easyapi-users/candidate.rs)

**1080 · 迁入用户的后续活跃记录。** 旧库导入的最近活跃时间保存在用户目录。用户实际使用面板且距该时间满十分钟后，服务更新同一条记录，保留最近登录时间。更新只涉及自己的既有目录行，按绝对时间识别历史时区偏移。SQLite 版本沿用 0392，本项不需要转换或回退表结构。真实迁移及恢复待 Docker 演练。[用户导入](../src/bin/easyapi-users/rehearsal.rs) · [活跃记录](../src/auth/activity.rs)

**1079 · Live 账号倍率与扣款重试。** 配对快照的 live_cache_audit 增加 account_rate 和 billing_fingerprints。前者仅核对用户、个人 Key、上游账号、通话标识都唯一匹配的用量，报告倍率一致、不同、缺失及无效的数量。旧用量行的 NULL 按上游约定计为 1，显式 0 保留。后者统计每个缓存会话在当前及归档扣款表中独有、相同或冲突的指纹。两表冲突会使已有候选构建流程拒绝导入。若缺少 Redis 快照则该审计仍为空。分组设置缺字段时按服务默认值与源库对比。此项只读，SQLite 仍为 0392。[迁移实现](../src/bin/easyapi-users/live_cache.rs) · [分组核对](../src/bin/easyapi-users/archive/live.rs)

**1078 · 迁入账号后的管理操作。** SQLite 版本仍为 0392，本轮没有数据库迁移。创建使用现有账号密封存储并在同一事务写入分组。受限管理 Key 创建只回传 ID 和状态；旧账号备份继续走原有导入器，预检、重跑和恢复留待 Docker 演练。[账号创建](../src/accounts/create.rs) · [受限写入](../src/accounts/create/scoped.rs)

**1077 · 账号导入 / 请求完整性模式。** SQLite 沿用 0392。带来源的预检及提交、普通备份导入共用账号行校验。缺失或 null 使用账号默认模式，三种显式值保留；未知字符串、数字或布尔值记为该行失败，可按原行号修正后重跑。原有库中已存在的无效值可用账号编辑器替换为合法模式，或显式清除。新规则也用于复制账号。[导入行解析](../src/accounts/dto.rs) · [校验](https://github.com/AsukaCC/EasyApi/blob/f23233d4dd4f2b13b78291207f1238072dcc041a/src/accounts/protection.rs)

**1076 · Live / 计费分组与订阅对账。** 提供配对快照时，查看 `live_cache_audit.billing_route`。前三项统计有效身份缓存记录中计费归属字段可解析、缺失、损坏的数量。后两项仅统计有可解析快照且有唯一身份匹配用量的会话，记录实际计费归属一致或有差异的数量。钱包方式以空订阅核对数据库 NULL。报告只包含计数；快照缺失时保留未知状态。SQLite 沿用 0392，本轮只读历史数据。[实现](../src/bin/easyapi-users/live_cache.rs) · [固定版缓存字段](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/repository/gateway_cache.go)

**1075 · 迁入账号 / 批量操作中断后的对账。** 沿用 SQLite 0392。批次执行到一半失去权限时，已提交的账号变更保存在目标库。重新操作前，可按原请求 ID 核对软删除时间、父子账号、分组以及错误与限流状态。重新提交删除时，已归档 ID 会列入找不到账号的失败项。迁移恢复演练仍待 Docker 执行。[归档](../src/accounts/archive.rs) · [错误恢复](../src/accounts/recovery.rs)

**1074 · 迁入账号 / 模型选择器。** 沿用 SQLite 0392。旧格式导入的模型映射、账号实际分组和已有管理 Key 规则共同决定迁移后可查询的目录。Docker 迁移验收时，使用同一合成账号对照管理员和限定分组 Key 的结果，并在解除授权分组后复查访问状态。[导入账号验收场景](../tests/auth_http/accounts.rs)

**1073 · 迁入账号 / 归档与清除错误。** 沿用 SQLite 0392。对迁入账号执行删除时，需对账软删除时间、原分组绑定的清理、定时测试计划和调度变更记录。清除错误时应按账号核对状态、错误信息及限流重置时间。数据库恢复演练需使用操作前的备份核对这些关联数据，尚待 Docker 验证。[归档实现](../src/accounts/archive.rs) · [恢复实现](../src/accounts/recovery.rs)

**1072 · 已迁入账号 / 代理绑定和身份资料。** 沿用 SQLite 0392。管理员在新服务编辑迁入账号时，随机和最少绑定两种选项最终保存选中的代理 ID。套餐类型在同一账号事务内重算，其他已保存的凭证字段继续保留。切换或回退时，可对账实际变更账号的代理 ID、套餐和到期数据。原始备份及旧库仍可用于原迁移恢复流程。[代理保存](../src/accounts/edit.rs) · [字段解析](../src/accounts/edit/scoped.rs)

**1071 · 已迁入账号 / 模型映射和共享分组。** SQLite 沿用 0392。受限映射更新在事务内合并到目标账号现有加密凭证并更新凭证摘要，分组归属按当前 SQLite 绑定复核。切回旧程序前需对账切换后实际修改的映射、分组及批量部分成功的账号。历史源库和账号绑定回执沿用原迁移流程。[字段更新](../src/accounts/edit.rs) · [分组授权](../src/accounts/edit/scoped.rs)

**1070 · 旧账号分组与调度权限。** SQLite 沿用 0392。服务按当前账号和分组绑定校验调度权限，可用于已迁入的账号。批量修改或清空绑定后，下次写入会重新判断账号范围。回退前需记录新增的分组变更和调度开关写入，以供核对。[调度写入](../src/accounts/schedulable.rs) · [分组保存](../src/accounts/bulk_groups.rs)

**1069 · 历史账号保护快照与新副本。** SQLite 仍为 0392。直接从历史备份导入账号走原有恢复路径。管理员随后复制符合条件的账号时，副本以自己的并发值建立新快照。退回旧程序前应核对本次新建的账号并保留配套密钥和一致备份，旧程序的部分调度路径不能识别通用并发标记。[账号导入](../src/accounts/import.rs) · [复制](https://github.com/AsukaCC/EasyApi/blob/f23233d4dd4f2b13b78291207f1238072dcc041a/src/accounts/duplicate.rs) · [调度](../src/accounts/dispatch.rs)

**1068 · 旧 Live 会话时长。** 提供旧 Redis 后，候选报告的 `live_cache_audit.duration` 统计身份和会话唯一匹配的用量。以旧会话创建和到期时间的差值为上限，分别报告范围内、越界、缺少用量时长和会话时间窗口不可用的数量。时间窗口缺失时优先记入该类。旧缓存已过期的会话仍只能依据持久化用量核对。此项只读取数据，不重新计费。SQLite 沿用 0392；如需撤回分组平台的手动变更，需一并恢复切换时清理的专用配置。[旧缓存核对](../src/bin/easyapi-users/live_cache.rs) · [固定版结算](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/openai_live.go)

**1067 · 核对账号引用的 TLS 模板。** 构建候选库时，在采集模板的同一 PostgreSQL 只读快照里清点含模板选择字段的未删除账号。报告的 `tls_profile_references` 给出总数以及匹配模板、引用缺失、随机选择、空值、类型错误五项数量，包括已停用该设置的账号。该字段描述旧库引用，实际迁入的账号和恢复后的运行行为仍待 Docker 对账。清点不修改来源或补建模板。SQLite 仍为 0392，回退本批服务无需数据库转换；账号编辑已写入的并发和快照继续保留。[清点查询](../src/bin/easyapi-users/tls_profiles.rs) · [候选报告](../src/bin/easyapi-users/rehearsal.rs)

**1066 · 迁入账号的保护预览。** 管理员可在同一读取事务内核对既有账号的策略版本、身份配置就绪状态、并发与修订时间。历史策略标记和较新的保护开关分别读取。预览不更新加密记录，不生成身份种子，也不返回凭据、种子或还原快照。SQLite 沿用 0392，回退此读取入口无需数据库转换。已迁入的专用策略仍需在 Docker 核对运行能力。[读取实现](https://github.com/AsukaCC/EasyApi/blob/f23233d4dd4f2b13b78291207f1238072dcc041a/src/accounts/protection/preview.rs)

**1065 · 迁入账号的保护状态。** SQLite 沿用 0392。列表、详情和保护操作读取既有加密账号配置。历史稀疏快照仅恢复明确记录的字段；版本化标记要求恢复快照，记录中的 null 表示清除原值。缺少必需快照或旧并发值类型不符时回滚本次操作。回退不会撤销后来手动设置的并发上限。批量开启逐账号提交，需保留返回的成功 ID 和失败项，使用原账号映射对账。源快照中启用了专用策略的账号仍需单独验收。回退程序前应核对新写入的开关、并发和完整性模式，按需恢复操作前一致的数据库和配套密钥。[配置恢复](https://github.com/AsukaCC/EasyApi/blob/f23233d4dd4f2b13b78291207f1238072dcc041a/src/accounts/protection.rs) · [加密写入](https://github.com/AsukaCC/EasyApi/blob/f23233d4dd4f2b13b78291207f1238072dcc041a/src/accounts/protection/repo.rs)

**1064 · 旧 TLS 模板。** SQLite 0391 → 0392 增加独立模板表及查询视图。`build-candidate` 从旧 PostgreSQL 快照读取模板 UUID、名称、描述、开关、各参数数组和创建、更新时间；保留数组顺序及重复元素，逐行读回对账并核对总数。同名不同 ID 等冲突会中止候选构建。已有候选库只升级结构时模板表为空，旧模板需从原快照重建。回退请恢复升级前的一致备份和配套密钥，先核对备份后的模板及账号编辑。[迁移](../migrations/0392_tls_fingerprint_profiles.sql) · [采集字段](../src/bin/easyapi-users/tls_profiles.rs)

**1063 · 账号管理 / 活跃 Spark 子账号。** 0390 → 0391 新增加密配置表与来源清单。请用同一停写恢复点的旧库重建包含历史数据的候选库，单独升级旧候选数据库只会建立空表。先按原流程导出父账号，再用 `--include-linked-shadows --check-target` 核对待创建与已绑定的子账号数；正式导入去掉 `--check-target`。仅有父账号文件也可以恢复其活跃子账号；只有跳过条目的 ZIP 缺少父账号文件。来源已软删除的子账号保留历史，不重新激活。每个父账号独立提交，代理不匹配、目标已有其他子账号或绑定冲突时本次事务回滚。父子分别输出 UUID 映射。降级时恢复升级前一致的 SQLite 备份和配套密钥，并单独核对备份点后的新增写入。[迁移脚本](../migrations/0391_legacy_spark_shadows.sql) · [命令工具](../scripts/import-account-backup.py)

**1062 · 旧 Live 会话交接。** 为历史预检或候选库构建提供同一停写恢复点的 PostgreSQL 与 Redis 副本时，`live_cache_audit` 列出 pending、observer、proxy、closed 四类会话，每类报告匹配、无用量、身份不符及多条用量。另列当前与归档计费幂等表是否存在，以及用量匹配与幂等键可见性的四种组合。同一键跨表只计一次。未提供 Redis 时该字段为 null；空库、扫描重复、字段缺失或途中已过期、无效记录分别表达。扫描前已过期的会话无法由该统计覆盖。简单模式也可能只有用量；幂等键仅证明记录存在，金额仍按旧流水对账。会话摘要用于批量查询；报告只输出数量，无会话原文或设备证明。发现差异时可在旧端完成在途会话后重新取配对快照。SQLite 仍为 0390，工具对来源只读，回退工具无需转换候选库。[迁移实现](../src/bin/easyapi-users/live_cache.rs) · [历史用量金额核对](../src/bin/easyapi-users/archive/live.rs)

**1061 · 恢复候选库后的账号映射。** SQLite 仍为 0390。重跑时核对来源映射、目标 UUID、目标账号导入批次和行号；两份回执即使写着相同的错误行号也会被拒绝。发现不一致时返回 503 `MIGRATION_BINDING_INCONSISTENT`，事务回滚。恢复时可凭来源库与账号 UUID 在一致备份中核对原始绑定；不应删除冲突回执后重新导入。旧版服务缺少该项核验，降级前需先对账。[绑定实现](../src/accounts/import.rs) · [恢复场景](../tests/auth_http/accounts.rs)

**1060 · 导入回执的重跑和到期。** SQLite 沿用 0390。已有回执保留原到期时间，新回执使用部署配置。旧 Rust 版本若按含首尾空格的键保存了回执，第一次重试应提交原拼写；有效期内会按同一操作者把它迁至规范键。若两种拼写已有独立的有效回执则返回冲突。固定版合法键去首尾空白后至多 128 字节，字符限于可打印的非空格 ASCII。早期 Rust 接受的超长或含内部空格的键现返回 400，遇到这类历史请求需先对账。ZIP 预检与提交按同一来源账号构造键，预检回滚，正式绑定保留在独立来源映射中。回退旧版前应对账升级后的写入、持久来源绑定和仍有效的导入回执，重试已规范化的键时使用规范拼写。[导入事务](../src/accounts/import.rs) · [迁移工具](../scripts/import-account-backup.py)

**1059 · 快照中的临时身份验证。** 创建备份时在副本事务内清除第三方待完成会话及注册、通知邮箱验证码；恢复时对既有副本执行相同清理，在线旧版归档先升级候选库再清理。SQLite 版本仍为 0390。回退到旧程序后，已清理的验证码和登录流程需要重新发起。现有恢复用例将分别检查来源、备份副本和恢复库。[备份与离线恢复](../src/backup.rs) · [在线恢复](../src/backup/cutover.rs)

**1058 · 安装诊断与旧库只读边界。** SQLite 版本仍为 0390。对已存在的 PostgreSQL 库建立独立只读会话执行 `SELECT 1`；旧版会尝试创建缺失的数据库，EasyApi 对这种请求返回 400。Redis 按提交的身份和逻辑库验证 PING。两项检查均不保存凭据，不触发迁移。需要撤回诊断入口时，用默认特性重新构建服务，沿用相同的 SQLite 数据卷与配套密钥。只读行为与实际协议结果待 Docker 验证。[实现](../src/setup/diagnostics.rs)

**1056–1057 · 看板快照与迁移后首次查询。** SQLite 沿用 0390，图表缓存位于服务内存。候选库启动后按自身的用户、权限及已核对的历史来源重新生成快照。ETag 由当前服务的快照表示生成，切换时旧客户端可能需要重新接收一次完整响应。回退本批程序无需转换数据表；新旧服务的缓存分别在进程内重建。迁移与恢复后的图表数值仍待 Docker 核对。[查询入口](../src/usage_history/admin/dashboard.rs) · [缓存和条件响应](../src/usage_history/admin/dashboard/snapshot.rs)

**1055 · SQLite 0389 → 0390，按个人 Key 反查用户。** 新迁移为已有和归档用户建立邮箱、ID 排序索引。新旧个人 Key 继续按原所有者和 Key ID 绑定解密，仅检查未删除记录。备份恢复需要配套的数据库与密钥；旧库经软删除替换或已在迁移时清除的凭据无法恢复。回退前停写、核对升级后写入，并在独立目录恢复升级前的一致备份与配套密钥。空库、0389 升级及恢复后的查询待 Docker 验证。[0390 索引](../migrations/0390_usage_user_picker.sql) · [候选库恢复场景](../scripts/legacy_candidate_fixture.py)

**1053–1054 · 恢复后的用量统计。** SQLite 沿用 0389。统计缓存只存在当前服务进程，两类导入文件和回退步骤沿用上一版。迁移恢复验收时使用固定日期分别比较普通用户、管理员的首次统计与强制刷新结果，并核对恢复后首次访问的缓存状态。[统计入口](../src/usage_history/admin/stats_cache.rs)

**1051–1052 · 平台用户迁移预检与重跑。** 原 `check TARGET` 继续用于旧库盘点。带来源 UUID 时，使用目标密钥比对同来源暂存记录，旧库与目标均只读。单行可新增数与整批可提交数分别报告。暂存密文认证失败时终止。沿用 SQLite 0389，回退到上一版工具可运行原盘点和暂存命令。恢复后与正式暂存的对照结果待 Docker 验收。[暂存事务](../src/bin/easyapi-users/stage.rs) · [恢复场景](../scripts/smoke-legacy-users.py)

**1049–1050 · 恢复库的首次安装保护。** 沿用 SQLite 0389。完整候选库继续读取已有安装标记。缺失标记但已有平台用户时，完成安装只写入非原生安装标记，保留原有角色、密码和并发额度；即使用户全部软删除，也按已有数据处理。`SKIP_SETUP` 仅按本次部署关闭向导。旧程序回退前，备份数据库及配套密钥；含用户但缺标记的副本须使用修复后的程序或从具有原安装标记的一致备份恢复，以免旧程序新建管理员。[安装事务](../src/store.rs) · [候选库安装标记](../src/bin/easyapi-users/candidate.rs)

**1047–1048 · SQLite 0388 → 0389，旧账号导入回执。** 新候选库从同一来源快照迁入未过期的账号导入幂等键摘要、请求摘要、状态、等待期限和到期时间。成功结果保留五项数量及可识别的错误类别，旧错误名称、代理标识和自由文本在写暂存档案前移除。已截断或无法解析的成功结果保留键占用，原请求返回 503，以免重复执行。已有候选库升级后会创建空表。需要完整回执时从含有效回执的同一来源快照重建候选库；旧候选库已保存的 scoped Key 摘要仍参与冲突检查。回退到 0388 时恢复升级前的一致备份和配套密钥，并对账恢复点后新增的账号、代理和已完成的重试。恢复演练待 Docker。[迁移脚本](../migrations/0389_account_import_replays.sql) · [投影与对账](../src/bin/easyapi-users/account_import_replays.rs)

**1045–1046 · 账号导入回执及回退。** 数据库沿用 SQLite 0388。管理员会话和全局管理 Key 可以继续使用此前 Rust 服务写入的回执，完整权限管理 Key 的新回执按 Key ID 和策略区分。迁移来源仍按来源库和账号 UUID 绑定。旧 Go 的账号导入回执尚待接入，跨版本重放待验证。回退时保留一致备份与配套密钥，按来源绑定及新增账号、代理数量对账，再决定是否重提导入。[回执与来源绑定](../src/accounts/import.rs)

**1043–1044 · SQLite 0387 → 0388，账号备份目标预检。** 新生成的候选库按来源账号 UUID 保存平台、账号类型和父账号 UUID。绑定普通凭据备份时核对平台与类型，并要求来源账号没有父账号。此前生成的候选库升级后没有这份来源清单，继续使用该候选库已有的来源、删除状态、分组与代理校验。需补齐这项核对时，从同一旧库快照重建候选库。升级前保存一致备份及匹配密钥；回退使用 0387 程序恢复到新目录，并对账恢复点后的导入及业务写入。[来源采集](../src/bin/easyapi-users/account_profit.rs) · [新表](../migrations/0388_legacy_account_kinds.sql)

`python3 scripts/import-account-backup.py --check-only accounts.zip` 用于本地文件核验。提供管理员会话后可执行 `python3 scripts/import-account-backup.py --check-target TARGET_URL accounts.zip`。每个已导出账号在独立事务中预检，回滚新增账号、代理、来源绑定及回执，再检查下一条。成功输出待新建与已绑定数，业务冲突输出来源 UUID 和脱敏原因，存在失败时退出码非零。影子和不可用条目仅汇总数量。各次预检只观察请求当时已提交的数据，先前预检的拟新增记录对后续条目不可见。正式导入按 ZIP 顺序再次校验。个人 Key 预检同时校验来源所属用户、主分组与所有顺序分组。迁移恢复实测待执行。[预检工具](../scripts/import-account-backup.py) · [事务与回执](../src/accounts/import.rs)

**1041–1042 · SQLite 0386 → 0387。** 新表保存手填版本、同步版本及同步开关。旧库导入按键核对缺失、空值和原值，并保留同步时间供启动时判断是否需要查询新版本。候选库按采集顺序读回这些设置及相邻的 Codex 客户端限制与 Grok 设置。发布前核对加密暂存文件已全部读取，存在多余记录时中止。降级时用 0386 程序、匹配密钥和升级前一致备份在新目录恢复，另行对账升级后的写入。空库升级、旧库导入及恢复待 Docker 演练。[迁移](../migrations/0387_codex_versions.sql) · [候选库对账](../src/bin/easyapi-users/candidate.rs)

**1039–1040 · Live 分组配置对账。** 迁移工具在同一只读 PostgreSQL 快照读取全部 OpenAI 分组，在尚未发布的 SQLite 候选库按相同 ID 顺序重读。核对分组 ID、状态、删除标志、Live 开关和分钟价，保留八位小数精度，区分未定价与显式零价。报告列出分组数、启用且在用的分组数、显式定价数；配置分配到错误分组时，对账会中止候选库生成。沿用 SQLite 0386；建会被拒时不会新增会话或扣款。重跑与恢复留待 Docker，回退服务后仍可读取同版本数据库。[候选库对账](../src/bin/easyapi-users/archive/live.rs)

**1037–1038 · 已导入账号的超量开关与积分冷却。** SQLite 沿用 0386，读取账号现有的布尔字段 `allow_overages`。缺失或关闭时走普通配额。明确积分耗尽时，在已有的模型冷却集合中记录 `AICredits`；更新按账号、凭据版本及代理核对，清除过期标记须与发起请求时读到的值相同。回退前核对已发送的待对账请求、供应商积分用量和本地钱包流水；恢复备份后应保留备份时点之后的对账依据。旧格式导入、重跑和恢复待 Docker 演练。[账号积分状态](https://github.com/AsukaCC/EasyApi/blob/dfda81d802774b467f03f3d402cc61a3173fa5ae/src/accounts/dispatch/gemini/credits.rs)

**1035–1036 · SQLite 0385 → 0386。** 新增 Antigravity Messages 图片输出计数，旧回执默认 0，已有 SDK 图片字段和旧库导入字段继续使用。触发器限定图片用量在发送到计量完成的状态转换时写入；图片计量进入扣款幂等校验。统计视图为新回执纳入该字段。升级前保留一致性备份；回退时先停止新请求，对账已发送、已计量和已扣款回执及升级后的余额流水，再恢复匹配的服务版本和备份。空库安装、从 0385 升级、重启补结算及恢复均待 Docker 验证。[增量迁移](../migrations/0386_antigravity_image_output.sql) · [结算恢复](../src/personal_keys/gateway/settlement.rs)

**1033–1034 · 搜索请求与历史会话。** 数据库沿用 0385。请求中的会话标识、历史思考和搜索工具在转发时处理。已有用户及已导入账号继续使用既有模型映射、凭据和计费回执；搜索 429 可写入账号扩展中既有的 Flash 限流字段。回退前应核对账号冷却到期时间、搜索调用的实际消耗和回执状态。缺少思考签名的输入仅在本次转发时按文本转换。迁移、重跑及恢复待 Docker 验证。[账号模型选择](../src/accounts/dispatch/gemini.rs) · [输入转换](https://github.com/AsukaCC/EasyApi/blob/171bb0b5bf23b28e8f85991cce2bef42f3a60e94/src/personal_keys/gateway/messages/antigravity/request.rs)

**1031–1032 · 流式计量、重选与恢复。** 本批继续使用 SQLite 0385，用户与账号导入格式沿用既有实现。流式和同步请求沿用同一套回执及用量流水。恢复或回退前须核对已发送请求、待对账回执、终端用量和实际扣费，特别是客户端断线、末帧传输失败及切换账号的调用。已提交到授权方的刷新令牌轮换也须随账号备份核对。恢复结果待 Docker 演练。[结算入口](../src/personal_keys/gateway/messages.rs) · [重试与重新授权](../src/personal_keys/gateway/count.rs)

**1029–1030 · 旧账号凭据与工具用量。** 数据库沿用 0385。导入账号可继续使用原加密的项目 ID、访问令牌、到期时间及刷新令牌。Messages 按需刷新只更新凭据，沿用已配置的项目、套餐和代理。新回执使用既有 Antigravity 标记及计费字段。恢复时核对工具轮次的使用记录、缓存用量、实际扣款数与刷新后的账号可用性。若授权方已轮换刷新令牌，恢复旧备份后须核对令牌是否仍有效，必要时重新授权。升级与恢复留待 Docker 演练。[凭据刷新](../src/accounts/refresh/antigravity.rs) · [结算接入](../src/personal_keys/gateway/messages.rs)

**1028 · SQLite 0385，OAuth Messages 回执。** 0385 替换插入约束，允许 Antigravity 平台的 OAuth 和自定义上游账号创建 Messages 回执，原有的回执标志约束继续生效。升级使用既有凭据密文、分组、代理及用量数据，无历史回执改写。回退前对账升级后新增的调用与余额流水，使用 0384 一致性备份及配套密钥恢复。空库、0384 升级和恢复待 Docker 演练。[迁移脚本](../migrations/0385_antigravity_oauth_messages.sql)

**1026–1027 · SQLite 0384，分组复制回执与 Live 用量。** 从只读 PostgreSQL 快照采集尚未过期的管理员及自定义 Key 分组复制回执，在候选库核对数量、指纹、锁期限、过期时间及密文。成功回执与作用域、幂等键摘要、请求指纹绑定。未能还原正文时可按原操作 ID 找回尚存副本。旧候选库仅升级结构无法补回快照数据，可从原快照重建；老式自定义 Key 回执仅有指纹且找不到副本时返回 503。Live 历史按使用记录 ID 有序比对归属、会话与请求 ID、模型、端点、时长和精确到十位小数的费用，报告仅给出汇总。旧库中仍在通话的会话及其实时结算另行处理。回退到 0383 前对账新写入的分组及复制回执，使用对应版本的一致备份和配套密钥。恢复与回退待 Docker 演练。[迁移](../migrations/0384_group_duplicate_replays.sql) · [回执导入](../src/bin/easyapi-users/duplicate_replays.rs) · [Live 核对](../src/bin/easyapi-users/archive/live.rs)

**1025 · CRS 确认同步与恢复。** 沿用 SQLite 0383，新增或更新的账号与代理直接使用现有加密格式。已有分组、备注、倍率和来源导入批次保留。遇到同批重复 ID、本地歧义或来源冲突时保留旧记录。每行的代理和账号一起回滚或提交。程序回退可以继续读取已写数据；若须撤销本轮数据变更，恢复同步前的一致性备份和配对密钥，并对账备份后新流水及已轮换的 OAuth 凭据。重跑及恢复待本地 Docker 演练。[账号写入](../src/accounts/crs/write.rs) · [合成样例](../src/accounts/crs/tests.rs)

**1024 · 旧账号的 CRS 来源映射。** 沿用 SQLite 0383。预览从账号导入时保存的加密扩展读取 `crs_account_id`，与来源导出逐项对照。即便显示名相同，也按来源 ID 区分。部署时沿用 `security.url_allowlist.crs_hosts` 或 `SECURITY_URL_ALLOWLIST_CRS_HOSTS`。远端 CRS 的导出协议要求包含凭据；本地只解析页面需要的字段，预览没有账号、代理或凭据写入。回退本阶段程序无需转换数据库。待 Docker 演练从账号管理文件导入后预览、再次预览以及来源拒绝。[预览](../src/accounts/crs.rs) · [CRS 出站配置](../src/gemini_config/upstream.rs)

**1023 · SQLite 0383 与 Antigravity Messages 回执。** 新增不可修改的回执标记；历史记录默认取 0，新结算按实际平台更新限额。旧用户、Key 和账号文件格式沿用原约定。Docker 中分别从空库及 0382 升级，并核对旧回执与新增流水。回退前保存升级后新增流水及待对账回执，再恢复升级前库和对应密钥，避免旧程序按 Anthropic 限额处理新回执。[迁移](../migrations/0383_antigravity_messages.sql) · [结算](../src/personal_keys/gateway/settlement.rs)

**1021–1022 · 部署开关与旧 Key 权限。** SQLite 沿用 0382。Grok 登录选项读取原部署文件的 `gateway.grok.password_auth_enabled`，非空的 `GATEWAY_GROK_PASSWORD_AUTH_ENABLED` 环境变量优先。迁移时随部署恢复该设置。旧 Key 的完整权限策略、个人 Key 分组、模型路由和账号绑定继续从原有记录读取；恢复时核对目标账号与钱包流水。程序回退无需转换本批数据，新增的身份修复记录按 1020 的备份与对账要求处理。[配置读取](../src/gemini_config.rs) · [权限分派](../src/auth/scoped.rs) · [网关选路](../src/personal_keys/gateway/count/routing.rs)

**1020 · SQLite 0382 与旧用户登录身份。** 迁移工具在同一只读来源快照中清点邮箱身份及邮箱、OIDC、钉钉的渠道。生成候选库时按原主键和父身份写入加密原文，核对数量与解密内容后登记来源。微信继续使用原索引；父身份已改为新别名时，其他渠道可以沿用旧键并通过原父 ID 核对。旧候选库直接升级只会建表：需要用到新增来源数据的修复操作须从完整快照重新生成并对账候选库。已有 OIDC、钉钉单身份及微信归属可继续使用各自的有效来源记录。旧版本地身份缺少创建时间时，优先取已存的时间或 UUIDv7 中的创建毫秒；两者都缺失时以首次修复时间补记。回退时恢复升级前的 SQLite 和配套密钥，另行核对升级后新增、解绑及修复的身份。恢复演练待 Docker。[迁移脚本](../migrations/0382_admin_identity_bindings.sql) · [原文投影](../src/auth/admin_binding/legacy.rs) · [数量对账](../src/bin/easyapi-users/rehearsal.rs)

**1019 · 恢复已有图片任务。** 数据库沿用 SQLite 0381。恢复后核对任务归属、原 Key、状态、密钥和请求对象的绑定。仅留在进程内的请求正文会在重启或回退时丢失；失败或取消的任务可由原用户用原 Key 提交替换正文，沿用任务 ID。迁入的请求密文仍按原绑定解密。恢复演练时需比对重试前后任务轮次、用量回执和余额，核对实际扣款次数。[任务记录与密文绑定](../src/personal_keys/gateway/images/tasks/record.rs) · [后台执行](../src/personal_keys/gateway/images/tasks/worker.rs)

**1017–1018 · SQLite 0381 与旧账号。** 0381 登记 Jev 的固定价格版本、约束新建同步回执的平台，并更新用量视图中的入站与上游端点。用户和账号导入文件的字段沿用旧格式。Docker 恢复时从 0380 的备份升级，核对已有历史行、新计费回执、钱包及订阅。回退到 0380 时需恢复升级前的数据库与配套密钥，并对账升级后产生的扣款。Antigravity 计数拒绝无需新增数据表。[迁移脚本](../migrations/0381_typesafe_systemone.sql)

**1016 · 迁入的 TypeSafe 路由。** 沿用 SQLite 0380，读取已有的分组平台、模型转发规则、组合路由和 Key 的分组顺序。此次升级只改变入站协议判定与连接测试的预览处理；程序回退无需转换源文件或账号记录。恢复阶段应复查原始绑定顺序及模型别名，并核对被拒绝请求的计费回执数。[分组判定](../src/personal_keys/gateway/count/routing.rs)

**1014 · 旧库账号绑定与代理冲突。** 使用 SQLite 0380。绑定前在同一事务内校验将要复用的代理；备份给出备用名称时，目标须唯一且与现有绑定一致。固定上游按所选账号导出时可能省略范围外的备用名称，此时若使用代理回退，已有目标必须保留有效的备用代理引用，源备用身份仍需在迁移对账时核对。新导入遇到代理降级或错误时整笔回滚。旧版已提交且带警告的绑定重跑返回 `MIGRATION_PROXY_CONFLICT`；按源和目标快照人工对账，旧绑定仍留存。回退程序无需转换数据，旧程序可再次接受带警告的绑定。恢复演练待 Docker。[复用检查](../src/proxies/repo.rs) · [迁移回执](../src/accounts/import.rs)

**1012–1013 · 旧账号的积分开关与耗尽状态。** 沿用 SQLite 0380，从加密账号 extra 读取原有的 `allow_overages` 和 `model_rate_limits.AICredits`。缺失开关的导入账号默认关闭积分，已有明确启用的账号可继续使用供应商付费积分。单账号退避仅在当次调用内有效。恢复或回退应核对快照后的钱包、订阅和在途回执，并另行核对供应商侧已消费的积分，本地数据库回退不能撤销该支出。Docker 恢复演练待执行。[账号状态](../src/accounts/temp_rules.rs) · [派发](https://github.com/AsukaCC/EasyApi/blob/dfda81d802774b467f03f3d402cc61a3173fa5ae/src/accounts/dispatch/gemini/credits.rs)

**1010–1011 · 旧账号的模型冷却和会话绑定。** 沿用 SQLite 0380。账号原有加密扩展中的 `model_rate_limits` 同时承载精确模型与配额池记录；一次事务更新相应范围，并保留并发回执中较晚的恢复时间。记录生效前核对账号凭据版本与代理。模型配额触发解绑时按会话和原账号条件删除，保留已换到其他账号的绑定。十秒共享容量抑制为进程内状态，重启后由下一次供应商响应重新建立。回退程序无需新增数据库脚本；较早程序对共享冷却键的调度处理有差异，切换时应对账在途回执及剩余冷却。实际恢复留待 Docker。[账号写入](../src/accounts/temp_rules.rs) · 会话绑定（旧路径 `src/personal_keys/gateway/gemini_models/session.rs`）

**1008–1009 · 项目型账号生成与恢复。** 沿用 SQLite 0380，本批没有新增或执行迁移。旧账号继续从既有加密凭据、扩展字段和代理关联读取配置；供应商令牌轮换后，旧快照中的刷新令牌可能失效。回退时使用一致数据库快照与配对密钥，先对账快照后的在途回执、钱包及订阅流水，保留仍有效的加密凭据。实际恢复待本地 Docker 演练。[令牌刷新](../src/accounts/refresh.rs) · [回执版本](../migrations/0380_gemini_stream.sql)

**1007 · SQLite 0380 原生流式调用回执。** 新增不可修改的 `gemini_stream` 标记，既有回执取默认值零。历史视图据此区分同步和流式调用，首帧耗时沿用原字段。请求标识、载荷摘要与钱包计量指纹分开标识流式动作；恢复结算使用请求的冻结报价。升级和恢复均待 Docker 实际演练。回退到 0379 时使用升级前的一致数据库快照及配对密钥，切换前先对账快照后新增的在途、已计量与已结算调用。[0380 迁移](../migrations/0380_gemini_stream.sql) · [结算](../src/personal_keys/gateway/settlement.rs)

**1005–1006 · SQLite 0379 同步生成回执。** 新增动作标记、冻结图片报价和张数。已有计数回执的动作与报价为空，张数默认为零；旧目录价格版本保留。SQLite 从冻结的价格和实际张数重算已计量回执，原用量查询可读计费模式。数据库只保存计费所需的尺寸、价格及计量数字，原始图片和文件 URI 无需落库。此轮仅编写迁移，空库升级、0378 升级和恢复均待 Docker 演练。回退 0378 时使用升级前的一致快照及配套密钥；升级后如已有生成，先对账在途回执、已结算调用、钱包和订阅，再决定切换。[0379 迁移](../migrations/0379_gemini_sync_generation.sql) · [恢复结算](../src/personal_keys/gateway/settlement.rs)

**1004 · 恢复后的多轮会话。** 沿用 SQLite 0378。直接绑定从库中读取，五分钟多轮历史摘要仅在进程内存中使用。进程重启后从新成功的调用重建摘要索引。恢复演练需分别核对有效直接绑定、已过期绑定及重启后的首轮多轮匹配。摘要实现（旧路径 `src/personal_keys/gateway/gemini_models/digest.rs`）

**1003 · SQLite 0378 保存 Gemini CLI 临时账号绑定。** 新表仅持有带密钥的会话摘要、账号 ID 和过期时间。已有库升级时从空表开始，后续 CLI 或普通 SDK 计数创建绑定并按到期索引分批回收。回退到 0377 使用配对的升级前备份和密钥，先对账快照后的调用、余额及额度；过期绑定可在后续请求重新建立。恢复与到期行为待 Docker 核验。[0378 脚本](../migrations/0378_gemini_session_accounts.sql)

**1002 · SQLite 0377 与 Gemini 计数回执。** 迁移为既有回执增加可空的上游端点、默认零的简易模式标记和图像输出计数，更新准入约束及两个历史视图。旧用户、Key 和上游账号继续使用原有标识。回退至 0376 应恢复升级前的一致数据库备份及配套密钥；若升级后已有调用，先对账新增回执、余额和额度，避免丢失恢复点之后的账。空库升级、旧库升级、重启和备份恢复待 Docker 演练。[0377 脚本](../migrations/0377_gemini_count_receipts.sql) · [结算](../src/personal_keys/gateway/settlement.rs)

**1001 · 旧账号的 Gemini 计数与限流。** SQLite 仍为 0376。读取现有的账号凭据、代理、模型映射及分组关联。收到 429 时按上游给定重置时间、账号类型或配额层级更新既有冷却字段；写入时核对凭据版本和代理关联。回退本批程序无需转换数据库，已写入的冷却继续按存储时间到期。恢复演练将核对重启后的账号选择、冷却时间和调用流水。[限流处理](https://github.com/AsukaCC/EasyApi/blob/dfda81d802774b467f03f3d402cc61a3173fa5ae/src/accounts/dispatch/gemini/cooldown.rs)

**1000 · 旧 Key 的风控、审计及限额。** SQLite 版本沿用 0376。入站处理读取已迁入的用户与 Key、分组转发、审核策略和 Key 窗口。简易模式的限额开关读取部署配置 simple_mode_key_rate_limit_enabled 或环境变量 SIMPLE_MODE_KEY_RATE_LIMIT_ENABLED，默认关闭。迁移恢复验收中应使用达到窗口限额的合成 Key，复核开关与分组转发行为。回退本批代码无需转换数据库，实际恢复结果待 Docker 演练。[部署配置](../src/gemini_config.rs) · [金额窗口](../src/personal_keys/gateway/eligibility.rs)

**0999 · Gemini 账号连接和上游区域。** 继续使用迁入账号已有的凭据类型、项目、基础地址、区域、模型与区域映射、代理关联。请求中引用的 Vertex 缓存区域只影响该次请求。沿用 SQLite 0376，本批无数据迁移，回退应用无需转换库表。迁移恢复阶段将用合成的项目型 OAuth 与 Vertex 账号验证恢复后的模型映射和区域选择。[账号请求构造](../src/accounts/gemini_request.rs) · [Vertex 账号处理](../src/accounts/vertex.rs)

**0998 · 恢复后的普通 Gemini 模型目录。** 沿用 SQLite 0376，回退应用版本无需修改表结构。读取旧分组的平台、展示清单与转发规则，以及账号归属、调度状态、优先级、凭据、代理关联。目录查询使用已迁入的个人 Key。OAuth 凭据到期时复用带租约的刷新，启用项目自动探测的 OAuth 账号可在凭据快照仍匹配时保存项目 ID 与层级。候选库场景已加入用原非 Gemini 分组的 Key 查询两个普通入口并核对错误。实际迁移、恢复及回退验证留到 Docker 阶段。[候选库场景](../scripts/legacy_candidate_fixture.py) · [账号选择](https://github.com/AsukaCC/EasyApi/blob/dfda81d802774b467f03f3d402cc61a3173fa5ae/src/accounts/gemini_directory.rs)

**0997 · 迁入后查询 Antigravity 的 Gemini 模型目录。** 沿用 SQLite 0376。读取现有个人 Key、用户余额或订阅，以及分组的 model_forwarding。恢复后用旧 Key 验证授权状态和转发规则，目录读取只触发既有最近使用时间及必要的订阅窗口维护。候选库验收脚本已加入旧通配映射的列表与详情检查，留待 Docker 执行。[旧数据样本](../scripts/legacy_access_fixture.py) · [候选库场景](../scripts/legacy_candidate_fixture.py)

**0995–0996 · 浏览器授权与旧 Anthropic 账号。** 本批沿用 SQLite 0376。PKCE 验证值、state 和本次代理仅随短期授权会话存在于服务内存。迁移切换或重启时，未完成的浏览器授权需从原弹窗重新发起；已保存的凭据继续使用现有账号加密存储和导入格式。恢复演练须核对恢复点后重新授权的账号是否仍能使用供应商当前凭据。[短期会话](../src/accounts/browser_sessions.rs) · [重新授权写入](../src/accounts/reauthorize.rs) · [账号导入](../src/accounts/import.rs)

**0994 · SQLite 0376 与 Claude Code 版本同步。** 升级保留原设置行，增加自动同步开关及同步版本行的时间戳。0375 库没有该时间，升级后沿用空值；缺少开关时服务保持关闭。重建候选库时，从同一只读 PostgreSQL 快照采集开关、版本和同步行更新时间，按 UTC 秒保留并核对。回退至 0375 使用升级前一致数据库快照和配套密钥，恢复点后修改的设置须单独对账。空库升级、旧库迁入和恢复待 Docker 执行。[迁移脚本](../migrations/0376_claude_version_sync.sql) · [旧库采集](../src/bin/easyapi-users/preflight.rs) · [候选库读回](../src/bin/easyapi-users/candidate.rs)

**0992–0993 · 账号邀请资格快照。** 本批沿用 SQLite 0375。原账号导入路径保留账号的 extra，在线资格刷新将 codex_referral_snapshot 写入选中账号的加密数据。账号编辑时忽略表单回送的旧快照。回退时使用配对的数据库快照与密钥恢复，恢复后重新查询资格；已经发出的邀请须到供应商侧核实。账号导入读回与回退演练待 Docker 验收。[账号导入](../src/accounts/import.rs) · [编辑保护](../src/accounts/openai_ws.rs) · [快照写入](../src/accounts/openai_quota/referrals/mod.rs)

**0989–0991 · SQLite 0374、0375。** 0374 保留原 Anthropic 网关设置，并允许存放手动和已同步的 Claude Code 版本。0375 新建兑换回执、组织状态、短期锁和来源清单。候选库从固定 PostgreSQL 快照读取两个幂等命名空间中的有效记录，保留请求摘要、原状态、锁和过期时间；可解析的成功回执筛选字段后加密，安装时核对读回值与两类记录数。源站已截断的成功回执保留已消费状态，不能重发。

0373 或更早版本生成的候选库升级后可查询额度。兑换需要相同来源的回执迁入清单，须从原只读快照重建候选库并对账。回退前停止兑换，保存一致快照与配套密钥，核对恢复点后的兑换、在途请求、组织限制及 OAuth 续签。已在供应商端消费的额度不会随本地快照回退。空库升级、候选库重建和恢复均待 Docker 演练。[版本迁移](../migrations/0374_claude_client_version.sql) · [回执表](../migrations/0375_claude_reset_receipts.sql) · [旧库采集与对账](../src/bin/easyapi-users/claude_reset.rs)

**0987–0988 · 迁入后使用管理 MCP。** 本批沿用 SQLite 0373。服务按资源地址、访问凭证摘要、父授权、用户状态和凭据版本识别旧授权。客户端首次使用与后续调用可更新最近使用时间，工具操作写入现有审计表。回退须对账恢复点后的撤销、凭证轮换以及工具产生的业务写入，特别是管理员余额调整。恢复演练待 Docker 执行。[访问鉴权](../src/auth/mcp/transport/access.rs) · [凭证迁入](../src/bin/easyapi-users/mcp.rs)

**0984–0986 · SQLite 0373 与 MCP 旧授权。** 0373 增加授权码、凭证摘要和旧客户端签名密钥的加密存储。原生实例从部署密钥派生专用签名键；候选库在同一源快照中读取旧站 MCP 签名键，保留旧客户端 ID 的验签方式。迁入前逐条确认授权码所属客户端、资源与父授权一致；候选库读回核对每条摘要、到期时间、消费时间及行数。旧候选库仅有授权摘要时，需从原快照重建以保留旧凭证。恢复须配对一致快照与密钥，对账恢复点后签发、消费、轮换及撤销记录，防止已用凭证恢复为可用。Docker 恢复待验。[迁移脚本](../migrations/0373_mcp_authorization.sql) · [数据投影](../src/bin/easyapi-users/mcp.rs) · [候选库演练](../scripts/legacy_candidate_fixture.py)

**0979–0983 · SQLite 0372 与绑定资料。** 0372 增加每个钉钉身份至多一条的加密企业资料同步任务。解绑级联删除待办；worker 在网络查询后再核对任务版本、归属和属性开关。微信卡复用 0365 身份明细，旧候选库缺少明细时可显示已有绑定数。主邮箱变更更新用户、登录身份、权益和会话版本。回退须恢复升级前一致快照及其配对密钥，逐人对账恢复点后新增账号、邮箱更换、OAuth 绑定与解绑、撤销的会话、待办、权益和已写属性。Docker 重跑、对账与恢复尚待执行。[0372](../migrations/0372_dingtalk_profile_sync.sql) · [资料同步](../src/auth/dingtalk/sync.rs) · [邮箱身份](../src/auth/email_binding.rs)

**0978 · SQLite 0371 与钉钉身份归属。** 新增钉钉身份密文表和来源计数表。对原提供方键与 UnionID 使用独立密钥生成精确匹配索引，同一个 UnionID 在不同提供方键下可分别保留，大小写不同的 UnionID 也可分别归属。逐行核对原用户 ID、身份 ID 和密文解封后的原记录。源快照和候选库行数一致后写入来源计数。已有 0370 库升级后，资料页可使用旧的绑定摘要，完整详情需要从旧库重建候选库。回退时使用升级前的一致快照和匹配密钥，并核对期间发生的解绑与会话撤销，防止恢复已撤销的登录方式。Docker 迁移恢复尚未执行。[迁移脚本](../migrations/0371_dingtalk_identity_ownership.sql) · [候选库对账](../src/bin/easyapi-users/rehearsal.rs)

**0976–0977 · SQLite 0370 与旧钉钉配置。** 从 0369 升级新增独立密文表。旧库快照按原始字符串采集 16 个设置键，在私有候选库事务内写入并逐键读回核对，区分缺失、空串及显式关闭。目标已有值时要求键集合与值一致；迁入设置时不触发用户属性定义的补建或改名。旧钉钉身份归属迁入仍待完成。回退使用升级前一致快照及匹配密钥，先核对升级后修改的钉钉配置、属性名称和新增的属性记录。空库升级、候选库重建和恢复均待 Docker 验收。[迁移脚本](../migrations/0370_dingtalk_connect_settings.sql) · [候选库安装](../src/bin/easyapi-users/oidc_settings.rs)

**0973–0975 · OIDC 回调使用 0369 身份索引。** 从已对账的候选库按原签发方和主体解析归属。旧候选库缺少同一来源的 OIDC 计数凭据时，回调中止。OIDC 待处理会话使用现有加密存储，访问令牌、ID Token、授权码和客户端密钥均不写入待处理记录。旧微信会话及 TOTP 上下文继续可读。此次无需新增 SQLite 迁移。回退应核对新注册的用户、注册权益、绑定及会话，恢复一致快照与匹配密钥；在途 OIDC 登录重新发起。迁移恢复待 Docker 验收。[身份存取](../src/auth/oidc/ownership.rs) · [会话](../src/auth/wechat_oauth/pending.rs)

**0971–0972 · SQLite 0369 与旧 OIDC 身份归属。** 从 0368 升级会新增 OIDC 身份索引、来源计数表及邮箱绑定依据表。新候选库按原用户、签发方和主体关联，保留大小写，加密保存原记录，允许已有资料页摘要在旧候选库升级后继续显示绑定数。只升级表结构无法补齐来源主体及验证时间；完整详情需从同一只读旧库重新生成候选库。回退使用升级前的一致数据库备份和配套密钥，并核对切换后的解绑与会话撤销，避免重新开放已撤销的访问。迁移、重跑和恢复仍待 Docker 演练。[迁移脚本](../migrations/0369_oidc_identity_ownership.sql) · [身份对账](../src/auth/oidc/ownership.rs)

**0969–0970 · SQLite 0368 与 OIDC 配置。** 新表加密保存 20 个私有配置项，并将字段名与密文绑定。原公开开关与名称继续存放在 panel_settings。空库和已有 0367 库升级后，新表初始为空。生成新候选库时从只读 PostgreSQL 快照提取私有字段，加密暂存，按原值写入并解密核对。字段缺失、空串和显式 false 各自保留。已有私有配置与来源不同则中止。旧候选库仅升级表结构无法补齐原配置，需从原来源重新生成候选库，核对切换后的新写入。回退使用升级前一致备份和配套密钥。升级、重跑与恢复留待 Docker 演练。[迁移脚本](../migrations/0368_oidc_settings.sql) · [导入](../src/bin/easyapi-users/oidc_settings.rs)

**0968 · 微信邀请码与旧会话。** 本批沿用 SQLite 0367。加密待办可保存旧完成步骤；缺少该字段的 0366/0367 微信记录保留原账号选择行为。按切换计划，旧 Go 实例的浏览器会话在切换后重新授权。微信合成地址用于原用户记录；独立的邮箱登录身份仅绑定可用的真实地址。遇到同邮箱而微信身份不同的存量记录时保留原所有者。回退使用同一时点的数据库与密钥备份，核对新增用户、微信身份和注册权益。[会话读写](../src/auth/wechat_oauth/pending.rs) · [注册写入](../src/user_directory/signup.rs)

**0965–0967 · SQLite 0367 与待绑定账号。** GitHub、Google 的短期注册会话增加可空的候选账号字段，升级前的行默认为空。微信在原加密会话内保存同一信息，旧记录缺少字段时按空值读取。候选账号和已验证的身份归属分别保存。TOTP 待办使用原列支持的 JSON 对象，已有邮箱 OAuth 二次认证数据继续使用原读取方式。回退时恢复升级前的一致数据库备份及配套密钥，按原 ID 核对切换后的新增用户、身份、权益和登录记录。升级与恢复留待 Docker 演练。[迁移脚本](../migrations/0367_pending_email_choice.sql) · [二次认证](../src/auth/mfa/repo.rs)

**0964 · SQLite 0366 与微信回调。** 保留 0365 的身份和渠道 ID、索引及密文，允许历史渠道通过稳定身份 ID 追溯已规范化的主身份。新增加密的短期待处理会话，保存浏览器摘要和过期时间；授权码、微信访问令牌不写入该表。旧候选库缺少 0365 的来源对账记录时，微信回调中止；遇到其他用户占用的旧记录（含软删除用户）保留原归属，交由迁移对账处理。回退应恢复升级前一致备份和配套密钥，核对切换以来的新增绑定和其他写入。[迁移脚本](../migrations/0366_wechat_pending.sql) · [身份匹配](../src/auth/wechat_oauth/ownership.rs)

**0963 · SQLite 0365 与旧微信身份。** 从 0364 升级会创建微信身份、渠道及来源计数表。完整候选库生成流程会封存原身份和渠道记录，按原 ID 关联，分别核对源端和目标端总数；同一来源重建候选库时保留原始关联。旧版服务共用的 `wechat-main` 和 `wechat` 两个键出现多用户归属冲突时，预检报告冲突并中止。匹配不使用邮箱。

历史候选库单独升级表结构无法还原原 OpenID。切换前用原只读来源及对应暂存库在新目录重新生成候选库，核对来源及两项计数。对已经承接新写入的实例，应先保留当前数据库、配套密钥及增量记录；本轮仅实现新候选库的完整投影，存量在线实例补录仍待处理。回退使用升级前一致备份与配套密钥，涉及切换后新写入时需另行对账。[迁移脚本](../migrations/0365_wechat_identity_ownership.sql) · [逐行核对](../src/auth/wechat_oauth/legacy.rs)

**0962 · 微信授权发起的迁移影响。** 继续读取已迁入 SQLite 的加密渠道配置，本次无需升级表结构。Go 与 Rust 的短期绑定证明格式不同；切换服务前已经发起的微信授权应重新开始，绑定用户须先建立有效的 Rust 登录会话。用户和上游账号的导入格式沿用当前方案；旧微信身份在回调阶段的归属核对仍待完成。[渠道配置](../src/settings/wechat_connect.rs) · [授权状态](../src/auth/wechat_oauth.rs)

**0960–0961 · SQLite 0364 与程序文件恢复。** 从 0363 升级时创建安装切换表。新记录只在已准备好当前与目标程序文件时写入；程序启动或再次处理安装时会完成已提交的切换。备份遇到待切换记录应在切换完成后重试。数据库快照和配套密钥不含程序文件。Docker 的程序卷按镜像内原始二进制摘要分目录保存已安装的版本和上一份程序备份，更换镜像使用对应目录。旧版程序与当前数据库不兼容时，停写，保留当前数据，在独立目录用与旧程序匹配的一致备份和密钥恢复并核对增量。进程在切换意图提交前被强制终止时，程序目录可能留有未使用的临时文件。以上均待 Docker 演练。[0364](../migrations/0364_system_install_switch.sql) · [程序卷启动](../scripts/docker-entrypoint.sh) · [备份校验](../src/backup.rs)

**0959 · SQLite 0363，升级和回退回执。** 从 0362 升级增加操作回执表及分操作来源清单。旧 PostgreSQL 候选库预检分别统计升级与回退，保留未过期的成功、处理中与可重试失败记录。可识别的成功结果绑定作用域、键摘要和指纹加密。无法解析的成功结果保留键与原状态，并记入来源清单的 unreadable_successes。脚本本身不会补录已迁入实例的旧记录；完整候选库从同源 PostgreSQL 快照重新构建。回退使用升级前一致备份与配套密钥，须核对备份后新增的数据。待 Docker 验证重建及恢复。[0363 脚本](../migrations/0363_system_install_receipts.sql) · [候选库逐行对账](../src/bin/easyapi-users/install_replays.rs)

**0958 · SQLite 0362，重启回执和系统操作锁。** 空库或从 0361 升级时创建重启状态、回执和来源清单，初始重启代数为零。旧 PostgreSQL 候选库迁入时核对未过期回执及仍有效的锁，保存可识别的锁持有者编号。未知编号只保留锁期限。已迁入的旧 SQLite 实例如缺同源重启清单，调用重启接口会返回 503。应保留现库及独立密钥，用同源 PostgreSQL 快照在独立目录重建候选库，对账并核对切换后新增数据再安排切换。回退使用升级前的一致备份和配套密钥在独立目录恢复。安装、重跑、回退和恢复均待 Docker 实测。[0362 脚本](../migrations/0362_system_restart.sql) · [回执迁入](../src/bin/easyapi-users/restart_replays.rs)

**0957 · SQLite 0361，系统发布信息缓存。** 0360 升级时新建按发布仓库区分的缓存表，首次查询成功后写入版本、发布说明和时间。EasyApi 的发布记录从当前仓库重新读取；旧 Go 服务的版本缓存不适用于 Rust 发布包。安装与恢复均从实际运行的 Cargo 包读取当前版本。回退前停写并保全当前数据库与配套密钥，使用独立目录恢复升级前一致备份。空库安装、0360 升级、恢复和缓存过期均待 Docker 核验。[0361 脚本](../migrations/0361_system_release_cache.sql) · [缓存读写](../src/settings/system_updates/cache.rs)

**0954–0956 · SQLite 0360 的指纹任务续接。** 本轮沿用 0360 表结构。迁入后执行带个人 Key 的 Codex 或 Vertex 单会话任务时，须核对账号来源绑定、模型映射与原 Key 的归属；影子账号另核对母账号关联。采样过程中新增的套餐类型、限流窗口、用量回执与扣款需纳入切换后对账。演练时保留同一恢复点的数据库和密钥，恢复后复查原任务状态与新产生的逐轮扣款。迁移、重跑与恢复均待 Docker 执行。[任务状态](../src/accounts/fingerprint/jobs/state.rs) · [回执](../src/personal_keys/gateway/fingerprint.rs)

**0951–0953 · SQLite 0360。** 新指纹回执保存计费时的账号平台，原生回执另存实际区域模型。既有回执字段为空时沿用旧读法，历史扣款保留原值。恢复点之后须对账个人 Key、钱包或订阅流水、平台额度、账号额度及单会话任务状态。回退到 0359 时停写并保全当前库与密钥，在另一目录恢复升级前的一致备份。已更新历史备份样本，升级及恢复仍待本地 Docker 演练。[0360 迁移](../migrations/0360_fingerprint_native_model.sql) · [恢复样本](../tests/auth_http/object_storage.rs)

**0948–0950 · SQLite 0359 与模型指纹账务。** 为新采样保存稳定的任务轮次 ID 和上游端点，以唯一索引约束同一轮次，结算账本同时检查迁入的账务标识。历史用量视图将此类回执列为测试请求并关联原任务。进程在收到可持久化用量前退出时，保留发送中的回执供管理员对账；十分钟后释放该回执的并发与钱包预留。已落盘用量沿用启动结算恢复。回退至 0358 时先停写，保管当前库和密钥，在独立目录恢复升级前一致备份，并核对恢复点后的任务、上游用量、钱包与订阅流水。旧库升级及回退待 Docker 演练。[迁移脚本](../migrations/0359_fingerprint_sample_receipts.sql) · [恢复样本](../tests/auth_http/object_storage.rs)

**0945–0947 · SQLite 0358。** 复用 0357 的供应商设置和旧额度计数。新增的预留表按供应商窗口绑定，清零删除对应预留；供应商代理冷却以本地代理 ID 记录。新增的搜索计量标志对现有回执默认取 0。旧库保留原值，候选库升级后才写入新请求。回退到 0357 时停写，保留当前库与配套密钥，另行恢复升级前的一致备份，并对恢复点后的额度、清零记录及钱包或订阅流水对账。计量和恢复效果待 Docker 演练。[迁移 SQL](../migrations/0358_web_search_reservations.sql) · [备份升级样本](../tests/auth_http/object_storage.rs)

**0942–0944 · SQLite 0357 与网页搜索设置迁入。** 候选库保留 PostgreSQL 的供应商顺序、开关、订阅和到期时间；以 SQLite 库外密钥加密保存 API Key，并核对读回值。代理保存原 ID 及带密钥的身份摘要。对应代理随后通过账号管理 JSON 导入时，仅在唯一匹配且端点凭据一致时使用；无法匹配时跳过该供应商。提供旧 Redis 快照时同时迁入 Brave、Tavily 的额度计数和原过期时间，演练摘要记录是否提供了 Redis。缺少 Redis 时旧计数无法对账。退回 0356 前停写，保管现库及配套密钥，在另一目录恢复升级前备份，并核对恢复点之后的设置编辑和额度重置。升级和恢复尚待 Docker 演练。[迁移 SQL](../migrations/0357_web_search_settings.sql) · [安装与读回核对](../src/settings/web_search/migration.rs)

**0939–0941 · SQLite 0355、0356 与清理任务的账号归属。** 0355 建立新旧用量共同视图并延续个人页原有列；金额保留各自的原始表示。0356 为新建的账号清理任务保存两侧 ID，并从以前已保存的绑定回填。迁入的任务按上游账号 ID 查同源映射；缺少本地绑定时只选择该原账号的历史明细。手动清理时本地回执保留，迁入的语音和视频保留用于识别既有扣款的标识。回退到 0354 前需停写、保存当前库和配套密钥，在独立目录恢复升级前一致备份，核对备份之后的新消费、任务和清理结果。升级、重跑和恢复均待 Docker 演练。[只读视图](../migrations/0355_usage_report_rows.sql) · [清理任务迁移](../migrations/0356_cleanup_account_scope.sql) · [保留期执行](../src/usage_history/admin/aggregation/retention.rs)

**0936–0938 · SQLite 0354 与迁入后的新消费。** 0354 建立个人用量只读视图，并在迁移事务中检查历史用量 ID 与本地请求 ID 的重号。发现重号时升级失败并保留原记录，插入和改名也受相同约束。来源缺失的候选库仍需从原快照重建。完整候选库可沿用旧个人 Key、本地绑定的账号及原钱包余额；实扣按可用赠送批次的先后顺序分摊，余额或冻结对账中已记录的差异保留原值。切换点后产生的扣款属于 SQLite，回退时需停写，保留库、配套密钥与未决请求，并逐笔对账切换后的消费、Key 和订阅计量。恢复先前的一致备份会回到该备份的账务时点。真实切换与回退尚未演练。[升级 SQL](../migrations/0354_personal_usage_history.sql) · [结算前核对](../src/wallet/debit.rs)

**0933–0935 · SQLite 0353，旧站通用计费防重键。** 同一只读 PostgreSQL 快照内读取两张防重表并按 Key、请求号核对。两边都有的记录保留热表行号、两次创建时间和原归档时间；缺表在报告中为 null，存在的空表计为 0。候选库逐条核对带密钥的请求摘要、指纹、来源、行号及时间，再核对冷热数量。源表间指纹冲突中止迁入。旧 SQLite 候选库原地升级只能补录它已有的原生已结算回执，旧站历史防重键须从源快照重新生成。原生钱包回执使用实际扣款时间与指纹；早期订阅或零费用回执缺少扣款时间时，补录使用已有计量时间。回退时在独立目录恢复升级前的一致备份、配套密钥和匹配程序，核对恢复点之后新增的扣款及未决请求。正式重跑、切换与回退待 Docker 演练。[迁移脚本](../migrations/0353_usage_billing_dedup.sql) · [迁入与读回](../src/bin/easyapi-users/billing_dedup.rs)

**0931–0932 · SQLite 0351、0352。** 在同一只读 PostgreSQL 快照中迁入清理任务及尚未到期的创建回执。预检列出回执数量，候选库按来源对账摘要、状态、锁期限、有效期和密文。成功响应只接受空对象或符合原 DTO 的创建快照。无法还原的成功响应保留摘要，重试返回 503。仅升级旧候选库无法补齐回执快照，此时新带键请求须先用原 PostgreSQL 快照重新生成候选库；已有本机成功回执仍可读取。0352 保存每个来源及时区的用量清理进度。原生结算记录和钱包流水保留，旧库明细在候选 SQLite 中清理。需要回退时，在独立目录用升级前一致备份、原密钥及匹配程序恢复，单独对账恢复点之后的计费和清理任务。候选库重跑与回退均待 Docker 演练。[回执迁入](../src/bin/easyapi-users/cleanup_replays.rs) · [0351](../migrations/0351_cleanup_replays.sql) · [0352](../migrations/0352_dashboard_usage_retention.sql)

**0928–0930 · SQLite 0350 与迁入后清理。** 原生用量清理保留结算回执和钱包流水，个人、管理员、运维及监控的用量查询排除已清理明细。迁入库在候选 SQLite 内删除匹配用量，旧音频及视频已计费请求保留去重所需的 Key、用户和请求标识。每批同步清理该批次对应的消费等级统计事件。迁入中的任务按原来源和原账号筛选执行；从新面板提交的账号筛选使用已绑定的旧账号 ID，管理用量明细和图表按相同绑定查询。原 PostgreSQL 的清理创建幂等回执跨切换重放待接入。回退 0349 时，用升级前的一致备份、原密钥和匹配程序恢复到新目录，切换前核对恢复点之后的任务状态、日志清理和新增账务。升级与恢复待 Docker 演练。[数据库迁移](../migrations/0350_usage_cleanup_execution.sql) · [分批清理](../src/usage_history/admin/cleanup/worker.rs)

**0926–0927 · SQLite 0349 与原站清理任务。** 只读预检从同一 PostgreSQL 快照按任务 ID 取数，候选库按来源写入并读回比对任务状态、筛选、已删行数、错误及操作时间。任务错误以绑定任务 ID 的密文保存。源任务的 pending/running 状态照录，执行器尚待接入。仅升级旧 SQLite 候选库不能补出该快照中的旧任务，须用原快照重新生成候选库。需要退回 0348 时使用升级前快照、原密钥和旧程序恢复到新目录，单独对账升级后发生的取消等写入。迁入、重跑与恢复均待 Docker 演练。[迁移脚本](../migrations/0349_usage_cleanup_tasks.sql) · [读回核对](../src/usage_history/admin/cleanup/repo/legacy.rs)

**0923–0925 · SQLite 0348 与历史经营报表。** PostgreSQL 预检在原只读快照中读取小时、日、两级活跃用户与聚合水位。按普通用户和管理员拆分请求、Token、时长、费用及活跃人数，金额按整数字符串迁入，候选库逐行读回对账；即使对应请求已按原站保留策略删除，原日汇总仍可迁入。预检和目标服务的 `EASYAPI_TIMEZONE` 应使用原站时区，默认 Asia/Shanghai。本轮也修正了备份目录计数在迁移临时文件中的顺序，使安装端能依次读取数量、计划、检查点与记录。此前已迁入的 SQLite 库升级后，可从保留的明细重新聚合；已清理明细对应的旧汇总需要使用原 PostgreSQL 快照重新生成候选库。回退到 0347 前停写并保管现库和配套密钥，在独立目录恢复升级前备份，核对恢复点之后的业务写入。真实旧库对账、重跑与恢复待 Docker 演练。[数据库迁移](../migrations/0348_dashboard_aggregation.sql) · [旧汇总迁入](../src/bin/easyapi-users/dashboard_aggregation.rs) · [备份记录迁入](../src/bin/easyapi-users/backup_records.rs)

**0920–0922 · 旧用量与倍率资料的读取。** SQLite 版本沿用 0347。看板使用本站原生流水或已有对账清单的旧用量，保留历史 Key ID 和软删除记录。倍率查询直接读取已导入的分组、用户等级、活动规则及个人已用额度；查询只读，不消费额度，也不刷新 Key 最近使用时间。未新增迁移脚本或导入字段，本轮回退可切回前版服务。迁入后看板汇总、各倍率字段及近 30 天边界待在 Docker 与源记录对账。[统计](../src/usage_history/admin/keys.rs) · [定点倍率](../src/groups/mod.rs)

**0917–0919 · 旧返利订单、专属配置与新划转。** 旧订单沿用已加密的订单快照提取应付与实付金额，保留已归档订单及历史收款人；读取无需改写旧流水。专属比例写入沿用旧库两位小数的精度，管理员重置保留用户自行换码的月度计数。SQLite 0347 更新钱包历史视图，使新划转按 bonus 动作和原始来源显示。回退至 0346 应停写、保存现库与密钥，从升级前快照恢复并核对恢复点之后的划转、赠送批次、钱包流水和返利余额。旧 PostgreSQL 和账号包格式沿用既有迁入路径。升级和回退待 Docker 演练。[视图迁移](../migrations/0347_affiliate_transfer_history.sql) · [划转事务](../src/affiliates/transfer.rs)

**0916 · 旧邀请关系。** 查询复用 0346 的应计流水来源索引和已迁入的原始关系，保留旧流水向受邀人发放返利的历史。旧记录缺少绑定时间时显示关系档案创建时间。本次查询无新增迁移。[查询实现](../src/affiliates/records/invites.rs)

**0915 · 迁入的返利划转流水与用户概览。** 复用已有的邀请关系与返利流水迁入格式。SQLite 0346 为划转时间、应计流水的来源及收款人新增两个部分索引。回退到 0345 时使用升级前的库和配套密钥，核对快照之后的余额变化。待 Docker 核对快照缺列、日期精度、两类历史收款人及冲正金额。[索引迁移](../migrations/0346_affiliate_admin_records.sql) · [旧库字段映射](../src/bin/easyapi-users/affiliates.rs)

**0914 · 旧数据管理代理。** 固定版代理服务已弃用，配置和任务 API 保留停用状态。迁入不会启动代理，服务不从这些接口写入 PostgreSQL、Redis 或 S3 配置。此项沿用 0345；SQLite 备份目录及用户和账号两类迁入仍按各自入口处理。[代理入口](../src/settings/data_management.rs)

**0911–0913 · 从管理员备份恢复与服务切换。** SQLite 0345 保存恢复记录、占用令牌、切换阶段和加密的失败结果。单对象和分卷归档都先写入独立候选库，可识别从 0342 开始且迁移校验和匹配的原生备份。升级、密钥校验和临时会话清理在候选库进行。成功切换会回退到快照时刻的业务数据，同时登记本次恢复的完成记录。恢复期间沿用选中快照中已有的月度归档保护；待切换记录与文件按同一令牌核对。恢复过程中需要容纳当前数据库、压缩归档、解压候选库及 SQLite 日志的本机空间。恢复旧 PostgreSQL 归档仍需先还原到 PostgreSQL，再使用对应的迁入工具。回退前停写并保存当前库与原密钥，使用升级前的独立快照恢复到 0344，核对恢复点之后的用户、余额、用量和备份对象。实机切换与回退待 Docker 演练。[0345 迁移](../migrations/0345_backup_restore.sql) · [候选库与切换事务](../src/backup/cutover.rs)

**0909–0910 · 中断记录和压缩快照。** SQLite 0344 给已有目录及新迁入的记录建立待检查索引，迁入过程保留原始进度供对账。服务启动后按原始时间核对操作，恢复开始时间缺失时首次补记时间。实际删除对象发生在状态提交和领取清理任务之后。对象存储未配置时保留失败记录与对象名。回退前停写，保存现库、原密钥与对象版本，在独立目录用相应版本恢复 0343 快照；需分别核对回退点之后的目录状态和远端对象。离线恢复命令现接受原始 SQLite 或其 gzip，校验压缩尾部、解压长度、数据库完整性、迁移链和密钥指纹后发布。旧 PostgreSQL 备份仍须使用 PostgreSQL 工具恢复。[0344 迁移](../migrations/0344_backup_recovery.sql) · [压缩格式](../src/backup/gzip.rs)

**0906–0908 · SQLite 备份文件与调度状态。** 0342 新增单条创建任务占用，0343 记录调度分钟与已处理的月度归档日期。旧 PostgreSQL 目录继续使用原类型、对象名及分卷；平台用户迁入工具同时读取、校验并在候选库读回 `backup_monthly_archive_checkpoint`。新生成的归档标为 `sqlite`，文件扩展名为 `.sqlite.gz`。新归档排除本次上传尚在进行的目录记录与占用，避免恢复后误清理远端原件。恢复 SQLite 快照需要独立保管的原密钥。回退到 0341 前停写、停调度、等待上传与清理结束，保留现库与密钥，在独立目录恢复升级前的快照。核对恢复点后新增和删除的对象，已删除的对象需从对象版本或独立副本恢复。待 Docker 演练新库与增量升级、断点迁入、分卷重组与恢复。[创建任务](../migrations/0342_backup_creation.sql) · [调度状态](../migrations/0343_backup_scheduler.sql) · [候选库读回](../src/bin/easyapi-users/backup_records.rs)

**0905 · 迁入备份的删除与回退。** SQLite 0341 保存正在删除的记录 ID、占用者及到期时间，配合 0340 目录表使用。完整的旧分卷清单参与对象删除；S3 未配置时沿用旧版行为，仅删除目录记录。若已从对象存储删除部分或全部分卷，恢复旧 SQLite 快照只恢复目录；恢复文件需要对象版本或独立副本。Docker 待演练部分失败重试和保留目录。回退到 0339 前停写并保留现库与配套密钥，等待进行中的删除结束，核对备份目录和对象实际状态。[SQLite 0341](../migrations/0341_backup_deletions.sql)

**0903–0904 · 旧库备份目录与计划。** SQLite 0340 新建加密备份元数据表和单行计划表。只读预检逐条投影固定上游可返回的字段，核对 ID 唯一性，并在报告中给出备份笔数。安装候选库时保留原 ID、类型、对象路径、分卷顺序与校验值、归档规则、恢复进度及时间，逐条解密读回并比对总数。冲突使目录与计划在同一事务内回滚。旧 PostgreSQL 备份继续标为 postgres。本阶段仅迁移目录与计划；访问原归档需要在已有备份存储配置中指向原存储桶。保留旧对象与原密钥。回退时停写，在独立目录恢复 0339 备份并核对恢复点后的变更。SQLite 升级、重复导入和恢复仍待 Docker 演练。[SQLite 0340](../migrations/0340_backup_records.sql) · [候选库安装](../src/bin/easyapi-users/backup_records.rs)

**0902 · 平台用户历史指纹用量。** 预检输出 `usage_audit.fingerprint`，包含笔数、零实付笔数、Token、基础及实付费用。金额字段以十的负十次方为单位输出整数字符串。在候选库再次汇总相同请求，逐行校验免费记录的列表过滤标志。旧用量维持只读历史，导入不触发新扣款。本项复用历史表，恢复后可重做同源预检，与升级前备份和候选报告对照。[对账实现](../src/bin/easyapi-users/archive.rs) · [合成样本](../scripts/legacy_candidate_fixture.py)

**0901 · 旧账号包中的排队指纹。** SQLite 0339 新增可空的排队开始时间（微秒）和部分索引。升级后已有待检查或带保留期限的账号重新分批核对，账号包导入沿用相同发现流程。管理员提交、取消及后台发布终态时，同一事务更新索引、加密快照和历史。其他账号包字段（含未知字段）保留。候选库中的独立历史不能自行产生排队任务。回退前停写并保留现库及配套密钥，独立恢复 0338 备份并对账恢复点后的取消、跳过与失败记录。待在 Docker 验证空库、增量升级、导入重跑及恢复。[迁移 0339](../migrations/0339_model_fingerprint_queue.sql) · [导入后的索引建立](../src/accounts/fingerprint/retention.rs)

**0899–0900 · 历史评分兼容与七天清理。** 历史快照沿用原结果与 revision，新增的评分逻辑用于新采样。SQLite 0338 增加可空整数检查时间及部分索引，已有账号和新导入账号默认等待扫描。读取失败或无法解析所选时间戳时保留密文，延后一小时重试。到期删除只涉及账号包内的 `extra.model_fingerprint`，独立历史继续按开始时间清理。

Docker 待核对空库与 0337 升级、两类导入重跑及备份恢复。回退前停写、保全当前库与密钥，在独立目录恢复升级前备份，核对恢复点后的账号编辑、指纹与自然到期记录。旧快照的原始内容须从清理前的备份恢复。[SQLite 0338](../migrations/0338_model_fingerprint_retention.sql) · [清理事务](../src/accounts/fingerprint/retention.rs)

**0897–0898 · 指纹任务写入与恢复。** 沿用 SQLite 0336 的加密历史和 0337 的计划表。手动或定时提交会更新账号包中的最近一次指纹及独立历史；定时提交同时推进下次时间。旧快照已有有效租期时保留原任务，取消时比对 ID 并保护其他账号的同名历史。迁入且绑定的启用计划具备到期入队条件，停用或未绑定的计划保留原状态。回退时停写并保留现库与配套密钥，在独立目录恢复原备份，核对恢复点之后的任务 ID、终态和计划时刻，避免把已取消任务重新排队。该流程尚待 Docker 演练。[历史和最近快照](../src/accounts/fingerprint/jobs/state.rs) · [计划推进](../src/accounts/fingerprint/schedule/due.rs)

**0894–0896 · 模型目录与旧模型指纹定时计划。** 目录继续使用账号加密数据中的缓存。配置哈希或配置模型不匹配时重建。SQLite 0337 新增独立计划表。预检在同一只读 PostgreSQL 快照统计并采集 `model_fingerprint_schedules`，候选库逐行加密保存原 options，读回核对来源账号、审计用户、启停状态、微秒时间及完整 JSON。仅同源账号显式绑定后可查，唯一键冲突使绑定事务回滚；上游账号包和平台用户的导入入口分开。缺少这张表数据的旧候选库须从同源快照重建。回退时停写，保留现库与配套密钥，独立恢复 0336 备份，核对恢复点后编辑的计划、账号绑定和 OAuth 令牌轮换。尚待 Docker 演练。[SQLite 0337](../migrations/0337_model_fingerprint_schedules.sql) · [采集与对账](../src/bin/easyapi-users/fingerprint_history.rs) · [迁移样本](../scripts/legacy_candidate_fixture.py)

**0892–0893 · 旧模型指纹执行历史。** 复用 SQLite 0336。从固定上游的 `model_fingerprint_runs` 逐行读取原 ID、来源账号、微秒时间和快照 JSON。候选库加密保存快照，读回比对各字段，报告写入来源行数。只有同源账号显式绑定后才能按本地账号查询；源库已有且超过七天的记录可参与首次迁入对账，服务随后依照保留期清理。原账号包格式沿用固定版本。此前构建且缺少指纹历史的候选库，需要从同源备份重新构建。回退前停写并保存现库和配套密钥，在独立目录恢复切换前备份并核对新增绑定与执行记录。待 Docker 验证。[采集与安装](../src/bin/easyapi-users/fingerprint_history.rs) · [加密与对账](../src/accounts/fingerprint/repo.rs)

**0891 · 模型指纹历史存储。** SQLite 0336 为加密快照建立独立历史表，可按本地账号或来源账号定位。账号包里的最近一次快照继续随账号读取。历史表与账号来源绑定的结构已落地，旧库历史批量迁入仍待验证和对账。Docker 将从 0335 备份升级，并核对快照读取与七天保留边界。回退时停写，保留当前库及配套密钥，从独立目录恢复 0335 备份，核对恢复点之后的账号操作和历史记录再切换。[0336 迁移](../migrations/0336_model_fingerprint_history.sql)

**0890 · PostgreSQL 定时测试记录迁移。** SQLite 0335 增加待绑定的计划、历史和来源计数，并为已迁入结果增加加密正文。快照里的每条计划和结果保留原 UUID，历史关联原计划；分块暂存后核对每行字段，结果回复和错误文本加密保存并读回核对。报告只含数量。账号管理按来源显式绑定时移入正式表并清除该账号的待绑定记录。服务使用候选库配套密钥读取历史，其他账号的待绑定记录继续保留。源库中已软删除账号沿用导入限制。[SQLite 0335](../migrations/0335_legacy_scheduled_tests.sql) · [核对与安装](https://github.com/AsukaCC/EasyApi/blob/f23233d4dd4f2b13b78291207f1238072dcc041a/src/bin/easyapi-users/scheduled_tests.rs)

已有 0334 库升级后，可以继续读取原有本地历史。此前创建的候选库缺少 PostgreSQL 的这两张表，补齐时需从同源快照重建候选库并重新绑定账号。绑定后，已启用且到期的计划可被调度器领取。回退时停写并保存现库及配套密钥，在独立目录恢复 0334 快照，用匹配版本核对恢复点后的账号绑定、探测和计划编辑。重建、恢复与冲突回滚均待 Docker 演练。[合成迁移样本](../scripts/legacy_candidate_fixture.py)

0887–0889 新增 SQLite 0334，在 0071 的计划与结果表之外保存运行中的领取令牌及有效期，修改或删除计划会清除旧领取记录。升级沿用 SQLite 中已有的计划和历史。中断时，已提交结果与下次执行时间一起保留；未提交的时段在租约到期后可重新探测，供应商可能再次收到请求。原账号管理导出包的账号及代理结构没有计划和执行历史字段，旧 PostgreSQL 中这两类记录的单独迁入仍待开发。按源库标识和原账号 ID 查找已落地的账号映射后，才能绑定计划、关联其结果并逐计划对账；没有映射的账号需单列。源库结果含供应商回复和错误文本，对账报告仅记录数量与差异。[账号来源映射](../migrations/0094_account_import_origins.sql)[原版账号包定义](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/handler/admin/account_data.go) · [0334 迁移](../migrations/0334_scheduled_test_claims.sql)

Docker 待从 0333 快照升级，逐计划对照启停、保留上限、历史笔数、时间与结果。回退时停写并备份当前库和配套密钥，在独立目录恢复 0333 快照，核对恢复点后的计划编辑、已发出探测和新增结果，再以匹配版本切换。恢复演练尚未执行。

0885–0886 新增 SQLite 0333。升级时从既有券的使用状态、使用者及使用时间建立已消费 ID 清单。随后导入已用券或完成新兑换时由触发器维护清单，管理员修改状态、删除兑换记录不会清除消费标记。办理新兑换时还检查旧钱包幂等摘要、来源流水、奖金批次和订阅发放记录，防止历史权益重复发放。新余额流水记录带符号金额及两个余额桶的前后值。旧候选库写钱包前需有同源的历史流水、点数明细和奖金批次，订阅券需能核对原待生效记录。旧用户库和上游账号数据包的输入格式沿用现有导入器。

Docker 待从 0332 快照升级，对照归档用户的历史已用券，再复核新兑换的流水、并发及订阅。回退前停写并保存当前库与配套密钥，在独立目录恢复 0332 快照，核对恢复点后的新券、消费标记、资金和订阅权益后再切换。[0333 迁移](../migrations/0333_redeem_consumption.sql) · [恢复样本](../scripts/legacy_candidate_fixture.py)

0882–0884 新增 SQLite 0332。迁移将已有本地管理员调账按原 ID、使用者、时间、金额和备注补入兑换记录，随后调账与记录由同一事务写入。导入的旧券保留原主键、八位小数和使用时间。状态、类型及用户历史查询新增索引。生成记录的幂等回执使用既有加密存储，备份恢复时配套保留原密钥。大批量 CSV 导出在一个只读快照内读取，超过 64 KiB 后使用私有临时文件；传输时已释放数据库事务。

待演练从空库及 0331 升级、旧库重建、恢复和服务重启后复核详情与列表，重点检查归档用户、精确金额及历史调账仅记一次。回退时停写并备份现库与密钥，在独立目录恢复 0331 快照，用匹配版本逐笔核对恢复点后的发码、兑换、调账及面板修改，再决定切换。上述步骤尚未执行。[0332 迁移](../migrations/0332_redeem_code_products.sql) · [旧格式合成样本](../scripts/legacy_candidate_fixture.py)

0880–0881 新增 SQLite 0331。持有历史校验信息的原配置保留，管理端变更按当前环境或来源分别写入 `payment_config_overrides`，充值档位与 API 读回值在同一事务内更新。显式保存支付功能的使用者可见性后，直接更新支付总开关时保留这项设置。原表只记录过启用状态和有效可见性，升级时把当时的有效值作为已有配置的可见性默认值。新导入的后台配置载入支付宝和微信的面板来源与开关。旧版候选库没有保存对应路由开关时，须从旧库复核这两个字段；历史管理界面已保存的路由选择值仍可读回。

回退前停写并备份当前库和密钥，用匹配版本在独立目录恢复 0330 快照，核对恢复点之后的配置变更、费率、已确认订单及钱包流水，再切换。跨库恢复、财务对账与页面验证待 Docker 执行。[数据库迁移](../migrations/0331_payment_config_overrides.sql) · [档位和输入校验](../src/user_directory/balance_write/payment_edit/fields.rs)

0878–0879 新增 SQLite 0330。每笔充值订单建立付款时间索引，金额与退款明细继续保存在订单记录中。从 0329 升级后，首次读取看板时每批最多回填 64 笔，同一批在独立事务内提交。新建和更新订单在原写入事务中维护索引。旧 PostgreSQL 导入按订单 ID 对照原付款微秒值和空值，同时对账充值总笔数及已付款笔数。Docker 尚待演练大批量回填、中断续跑及恢复后的看板复核。

回退时先停写并备份当前数据库和配套密钥，在独立目录恢复 0329 一致快照，核对恢复点之后的新收款、退款及其他写入后再切换。[迁移脚本](../migrations/0330_payment_report_dates.sql) · [旧订单导入与对账](../src/bin/easyapi-users/payment_orders.rs)

0876–0877 新增 SQLite 0329。回执可保存实时会话模型及冻结的分钟单价，旧语音用量查询索引同时覆盖 `grok_audio:` 和 `grok_realtime:`。完成计量的会话通过已有事务同步更新钱包或订阅和用量。服务在收到会话结束信号、保存计量之前发生进程中断时，原预留属于未确认记录，应在对账时单列。回退前停写并备份现库与密钥，在独立目录恢复 0328 一致快照，核对切换后的新会话消费和其他业务写入。旧平台用户与账号导入格式沿用原契约。空库、0328 升级及备份恢复待 Docker 演练。[0329 迁移](../migrations/0329_grok_realtime.sql) · [回执核对](../src/reconciliation/repo.rs)

0874–0875 新增 SQLite 0328，保存新语音请求的冻结报价、实际字符数或时长，以及可公开的扣费请求号。旧回执的新增列为空。按 Key 和原始语音请求号给旧用量建立局部索引，以便兼容只有用量记录的旧候选库。进程中断后可从已计量回执恢复结算；收到成功响应头后未完整读到结果的记录保留待核对。回退前停写并备份现库与配套密钥，在独立目录恢复 0327 快照，逐笔核对切换后的余额、语音回执及其他写入。空库升级、旧库升级及恢复均待 Docker 演练。[0328 迁移](../migrations/0328_grok_voice_receipts.sql) · [恢复结算](../src/personal_keys/gateway/settlement.rs)

0873 新增 SQLite 0327。完整用户候选库从旧用量、扣费去重表及其归档汇集 `grok_audio:` 和 `grok_realtime:` 记录。相同 ID 在不同 Key 下分别保留。同一 Key 下两张扣费表的指纹冲突会终止生成。新索引使用目标密钥计算请求号和指纹摘要；`voice_charge_audit` 列出身份数、各来源计数及实际可读的扣费表名称。只有用量记录的身份单独标示，便于核查源库是否有扣费证据。新回执与历史身份的同键冲突由 SQLite 约束拦截。另在 `usage_audit.grok_voice` 按 TTS、STT、实时语音列出原有账单笔数、基础与实付金额，不按当前分组价格重算。

从 0326 直接升级仅建立索引表及约束。已有候选库若要获得旧扣费归档的覆盖，需要保留只读旧库并重新构建候选库，核对新旧候选之间的业务写入。回退时停写，保存现库和密钥，在独立目录用匹配版本恢复升级前快照，再核对恢复点之后的业务变动。完整迁移与恢复待 Docker 演练。[索引迁移](../migrations/0327_legacy_grok_voice_charges.sql) · [旧库采集和候选库对账](../src/bin/easyapi-users/voice_charges.rs)

0872 沿用 SQLite 0326。音色资料与录音由供应商按上游身份保存；恢复时使用原账号凭据和代理，核对同一上游账号的已知音色 ID 和录音。用户迁移和账号备份沿用已有格式，本地快照不包含供应商录音。若需恢复已在供应商端删除的音色，单独核对供应商保留策略。该项尚待 Docker 演练。

0870–0871 新增 SQLite 0326。旧回执的搜索入口列默认为空，新 Grok 回执保存实际访问的别名、搜索计数及调用时的千次价格。旧用户用量导入新增 `usage_audit.grok_search`，分别核对网页与 X 搜索笔数，并以十位小数定点整数核对两者合计的基础金额、实付金额。原用户与账号备份沿用既有导入格式。Docker 演练将从空库及 0325 升级，核对原历史、换号后回执、重复导入与恢复。回退时停写并保留 0326 库，在独立目录恢复一致的 0325 快照和配套密钥，再核对快照后的流水。[数据库迁移](../migrations/0326_grok_standalone_search.sql) · [源库与候选库对账](../src/bin/easyapi-users/archive.rs)

0868–0869 新增 SQLite 0325，扩大回执插入校验，更新已结算用量视图。独立搜索回执保存调用时的组价与倍率，新用量统一显示 /v1/alpha/search；PAT 转发的实际上游显示 /v1/responses。旧搜索明细继续保留源端金额及路径，旧分组价和账号备份沿用原格式。首次使用缺少元数据的 PAT 时，服务复用原账号的代理校验并保存回传字段。Docker 需演练从空库和 0324 升级，对照旧搜索对账、普通文本账单与重启后的搜索回执。回退时停写，保存 0325 数据库和密钥，在独立目录恢复配套 0324 快照，逐笔对账切换后的搜索、其他消费与账号变化。[SQLite 迁移](../migrations/0325_alpha_search_receipts.sql) · [结算恢复](../src/personal_keys/gateway/settlement.rs)

0866–0867 沿用 SQLite 0324。旧分组的 `web_search_price_per_call` 由原分组行导入，保留零价、自定义小数与缺省。利润累计数在进程重启后重新开始，已写入 SQLite 的日志按既有保留策略处理。预检和候选库报告新增 `usage_audit.alpha_search`，按三种原入站路径核对历史搜索笔数、其中实际上游为 `/v1/responses` 的笔数，以及基础与实付金额的十位小数定点整数。导入读取原账单金额；历史售价与当前组价可以不同。两端对账失败会中止候选库生成。回退仍使用一致快照、对应二进制及密钥，核对快照之后的业务写入。上述场景待 Docker 实测。[旧分组投影](../src/groups/mod.rs) · [历史用量导入](../src/bin/easyapi-users/archive.rs)

0864–0865 继续使用 SQLite 0324。Anthropic 回退组复用原有组配置、个人等级与折扣，结算写入已有的计费组、实际账号、冻结倍率和折扣字段。Docker 迁移演练需核对旧站开启利润控制的源组及回退组，分别检查普通请求、CLI、计数、换号及重启恢复后账单归属。回退服务前需核对在途请求与已提交回执。[分组与定价](../src/personal_keys/gateway/profit.rs) · [账务准入](../src/personal_keys/gateway/messages.rs)

0863 使用 SQLite 0324 现有列。旧分组的利润开关、最低利润率、安全缓冲及账号成本倍率决定开关生效后的可用账号。Docker 迁移演练将核对导入前后的这些字段、可用账号和已结算金额，并验证重跑后保持一致。本批没有执行数据迁移。[分组配置](../src/groups/admin_config.rs) · [分组售价和准入](../src/personal_keys/gateway/profit.rs)

0861–0862 新增 SQLite 0324，扩展调用回执和用量视图，使向量请求可按冻结价格恢复结算并单列图片输入。原账号的 openai_capabilities 仍从已有凭据字段读取；缺失或 null 使用原默认值，数组和布尔映射均可用于能力筛选。旧调用不需要补填列。回退前保留并对账升级后的新增流水，服务与数据库按同一个一致性备份点恢复。空库和上一版本升级、重复结算及恢复均待 Docker 演练。[迁移脚本](../migrations/0324_embeddings_receipts.sql) · [结算](../src/personal_keys/gateway/settlement.rs)

0859–0860 使用既有调用回执、结算与运维历史表，数据库版本和旧用户、旧账号导入格式沿用上一批。Docker 迁移演练需核对切换时已在途的聊天调用：重复提交同一请求标识后的回执数、扣费和账号归属，以及未取得可核对计量的待处理记录。本批未执行迁移或恢复。[回执结算](../src/personal_keys/gateway/responses_ws/paid.rs)

0857–0858 为部署增加 `gateway.openai_http2`。可通过 `enabled`、`allow_proxy_fallback_to_http1`、`fallback_error_threshold`、`fallback_window_seconds`、`fallback_ttl_seconds` 配置，环境变量为相应大写字段加 `GATEWAY_OPENAI_HTTP2_`。布尔默认启用，三个数值默认 2、60、600，零使用默认数值，负数在配置加载时拒绝。切换服务时内存中的代理降级窗口重新开始。SQLite 与密钥沿用 0323；回退可先使用 `GATEWAY_OPENAI_HTTP2_ENABLED=false` 恢复 OpenAI 的 HTTP/1.1 出站行为，或恢复上一服务镜像。Docker 仍需验证新旧部署、连接协商及迁移前后已接单的调用次数。[配置实现](../src/gemini_config/openai_http2.rs)

0855–0856 新增 SQLite 0323。使用同一停写恢复点的 PostgreSQL 和 Redis 副本，以及旧对象存储中 `image-tasks/` 前缀的只读目录副本。将 `EASYAPI_LEGACY_IMAGE_OBJECTS_DIR` 指向该前缀目录，其直接子目录为各个 `imgtask_…` 对象 ID，内含原始二进制 `request`。请求对象 ID 可与公开任务 ID 不同。迁移读回加密的正文与结果，核对任务数、重复和过期数；按 `image_cache_audit` 核对可调度、保留待查、缺失正文、已裁剪消息和无记录的队列消息。未提供 Redis 时报告明确标记，不能据此确认源服务无任务。已丢失的内存正文无法恢复，有明确对象键的未完成任务需要提供对象目录以区分源对象缺失与尚未采集。回退前停写，保存当前库和密钥，在独立目录恢复 0322 一致快照，对账切换后的生成请求和账单。旧对象快照只读。[导入器](../src/bin/easyapi-users/image_cache.rs) · [对象读取](../src/bin/easyapi-users/image_cache/objects.rs) · [迁移脚本](../migrations/0323_legacy_image_tasks.sql)


0853–0854 新增 SQLite 0322。生成或验证候选库时，旧用量日志、热去重表和冷归档中的视频扣费标识按 Key 去重后迁入。配套 Redis 副本沿用 `EASYAPI_LEGACY_REDIS_URL_FILE`，只读扫描账号绑定、创建参数和已领取标记，各自保留到期时间。候选报告 `video_cache_audit` 记录是否提供 Redis、持久标识数、三类有效缓存数、读取与安装时过期数、重复扫描数，以及仍缺持久依据的领取数。未提供 Redis 时仅能核对持久标识，无法确认旧站是否仍有在途任务。出现无持久依据的领取时，应结合旧服务和供应商账单对账；临时领取过期后按后续完成观测处理。绑定会通过同源账号备份标识解析到本地账号。回退前停写并备份当前库与配对密钥，在独立目录恢复 0321 一致快照，核对恢复点后的扣款、待完成任务和账号映射。实际切换与恢复留待 Docker 演练。[SQLite 0322](../migrations/0322_legacy_grok_video.sql) · [候选迁移](../src/bin/easyapi-users/video_cache.rs) · [查询与计费](../src/personal_keys/gateway/images/video/legacy.rs)

0851–0852 新增 SQLite 0321，保存视频完成计量与结算回执。升级时原有任务和余额保留，历史记录不会触发补扣。查询完成任务时也会按用户、Key 和固定版的稳定请求 ID 查已迁入的用量，旧站已有对应记录就跳过扣费。用户迁移工具在源 PostgreSQL 提供视频用量列时，复制原始数量、分辨率和时长并逐行读回；缺少整组列的旧版源保留空值。已安装的历史数据补录以及 Redis 在途任务、原账号归属和旧扣费标记的迁入仍待处理。Docker 演练需对账完成任务、历史用量与已计量待结算记录。回退前停写并备份当前库与配对密钥，在独立目录恢复 0320 一致快照，对账恢复点后的视频扣款和已接单任务。[SQLite 0321](../migrations/0321_grok_video_receipts.sql) · [回执与结算](../src/personal_keys/gateway/images/video/billing.rs) · [历史用量导入](../src/bin/easyapi-users/archive.rs)

下一步迁入旧 Redis 视频任务时，要在同一停写恢复点核对三类记录。固定版用 `grok_video_pending:` 保存创建参数，用分组下的 `sticky_session:` 保存上游账号绑定，用 `grok_video_billed:` 临时标记计费领取。创建参数默认保留 24 小时，领取标记保留 48 小时，有效期分别迁移。仅有领取标记、没有持久账单的任务需要单独对账。候选库应保留可核实的原始到期时间和账号归属，再开放旧任务查询。[上游绑定与计费](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/grok_media.go) · [上游 Redis 键](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/repository/gateway_cache.go)

0849–0850 新增 SQLite 0320。新表保存创建任务的用户、Key、分组、供应商账号、模型、时长、分辨率与任务 ID 的带密钥摘要。创建期间的额度预留纳入现有并发视图，绑定成功即释放；进程退出后的未续约预留在 120 秒后失效。待核对 0319 升级、旧网关 Redis 视频绑定、创建后重启、并发预留和历史流水。回退时停写并保留 0320 库与配对密钥，在独立目录恢复 0319 一致快照，对账切换期间已被供应商接受的任务，再决定是否需要重新提交。[SQLite 0320](../migrations/0320_grok_video_jobs.sql) · [任务绑定](../src/personal_keys/gateway/images/video.rs)

0847–0848 新增 SQLite 0319，已有用户、账号和余额沿用现有表。新表保存任务归属、请求对象索引、执行租约、有效期和加密结果。队列恢复需要数据库、配对密钥及对应对象存储。请求仅保存在内存的降级任务重启后可能需重新提供正文。固定上游 Redis 已有的临时图片任务尚未接入本表；切换时须核对在途请求、终态与原对象，避免重复生成。回退演练应停写，保存 0319 一致快照、密钥及对象，使用独立目录恢复 0318 快照，并对账恢复点后的调用和扣费。[SQLite 0319](../migrations/0319_image_tasks.sql) · [任务记录](../src/personal_keys/gateway/images/tasks/record.rs)

0845–0846 继续使用 SQLite 0318，复用加密账号内已有的媒体资格覆盖与账单快照字段。新 Grok 图片回执把供应商平台写入现有 HTTP 平台列，供结算和平台额度使用。迁移演练需覆盖自动与手动资格账号、历史 OpenAI 回执、新 Grok 回执，以及同一请求的流水、分组订阅和平台额度对账。回退按既有库与配对密钥恢复点核对新增费用。[资格与快照](../src/accounts/grok_quota/billing.rs) · [回执记录](../src/personal_keys/gateway/images/repo.rs)

0843–0844 使用 SQLite 0318。图片错误处理复用既有回执和账号冷却字段，无新增数据库迁移。Docker 迁移演练需核对已冷却账号的图片和文本可用性、重试后的单笔流水，以及恢复后回执与余额的一致性。[回执处理](../src/personal_keys/gateway/images/repo.rs) · [账号选择](../src/accounts/openai_ws.rs)

0841–0842 继续使用 SQLite 0318。OAuth 图片工具回执写入实际供应商路径，已有直调及 API Key 回执按既有规则展示。账号图片能力冷却复用加密账号数据中的 model_rate_limits 和管理员已有分钟设置。迁移恢复时比对来源与目标的冷却范围、失效时间、旧回执和回退后的新流水；恢复前停写并保存当前库及配对密钥，对账恢复点后的账务。[图片凭据](../src/personal_keys/gateway/images/repo.rs) · [冷却设置](../src/settings/cooldown.rs)

0839–0840 使用 SQLite 0318，在用量视图读取已结算图片回执的实际供应商路径。旧回执缺少该字段时回退到原图片入口。迁移演练需按同一请求 ID 比对升级前后的用户、账号、余额、流水及用量入口，同时核对升级后 OAuth 生成与编辑的上游路径。回退前停止写入、保存当前库和配对密钥，在独立目录恢复 0317 一致快照，对账恢复点后产生的费用。Docker 升级与恢复待执行。[SQLite 0318](../migrations/0318_codex_image_endpoint.sql) · [回执](../src/personal_keys/gateway/images/repo.rs)

0837–0838 新增 SQLite 0317，允许写入 images-v2 图片凭据，并在用量视图中投影实际计费模式。已有 images-count-v1 凭据继续用接单时保存的按张报价结算。Docker 迁移演练需覆盖升级前已计量待结算的旧凭据、新版按 Token 回执、重复恢复、用量明细及余额对账。回退时停写并保留当前库和配对密钥，在独立目录恢复升级前的一致快照，核对恢复点后新增的流水。[SQLite 0317](../migrations/0317_image_token_pricing.sql) · [结算](../src/personal_keys/gateway/settlement.rs)

0835–0836 新增 SQLite 0316，调整图片计费凭据的插入约束，允许同步及流式两种 HTTP 模式。已有凭据和余额沿用原记录。升级后按请求 ID 核对流式用量、首包耗时、实际张数和费用，重点核对上游中断后的部分结算及仍处于 sending 的凭据。回退前停写、保存当前库和配对密钥，核对升级后新增账款，再在独立目录恢复升级前的 0315 一致快照。本地 Docker 升级与恢复待验收。[数据库 0316](../migrations/0316_image_stream_receipts.sql) · [图片回执](../src/personal_keys/gateway/images/repo.rs)

0833–0834 沿用 SQLite 0315。同步图片切换复用已有计费凭据和运维历史表，同一事务替换确定被拒绝的预留。新账号重新核验权限、配额和价格后接单，旧拒绝不会形成成功用量。图片端点支持旧配置 gateway.log_upstream_error_body 和 gateway.log_upstream_error_body_max_bytes；默认启用，详情截取上限为 2048 字节，仅保存脱敏投影。切换前后均应按请求标识对账；遇到连接中断、无法取得完整结果的在途凭据，需要核对供应商记录及本地流水。在独立目录恢复升级前的一致备份和配对密钥，切回前核对恢复点后新增的图片费用、账号冷却和错误记录。[凭据写入](../src/personal_keys/gateway/images/repo.rs) · [重试事务](../src/personal_keys/gateway/images/dispatch.rs)

0831–0832 增加 SQLite 0315。迁移保留历史任务、事件的 ID、可空分组、快照、配置版本、结果、队列尝试与领取次数、处理时间和脱敏错误。事件正文按事件 ID 重新加密并读回。0315 保留旧数据库的事件分页序号，支持同一任务的多条事件，逐条删除时最后一个关联事件决定是否清理任务。[SQLite 迁移](../migrations/0315_prompt_audit_history.sql) · [历史导入](https://github.com/AsukaCC/EasyApi/blob/f23233d4dd4f2b13b78291207f1238072dcc041a/src/bin/easyapi-users/prompt_history.rs)

执行带候选库的旧用户迁移时，使用停止旧端写入后取得的 PostgreSQL 与 Redis 配对副本。把 Redis 连接 URL 写入仅所有者可读的文件，通过 `EASYAPI_LEGACY_REDIS_URL_FILE` 传入路径；本机可用回环地址或 Unix socket，远程使用校验证书的 TLS。Redis 客户端只随离线迁移工具编译。导入器逐页读取风控哈希并核对唯一数，对在途任务在一个 Redis 事务中读取两个版本的键、服务器时间和剩余毫秒数，优先采用新键。安装时已到期的正文不再写入，源端已缺失的正文保留原任务供后台按缺失处理。候选报告的 `prompt_cache_audit` 记录是否提供 Redis、哈希数量、源端有／无正文的任务数及安装前到期数。源站存在在途任务或配置了哈希预检时需要 Redis 副本；其他情况下可以仅迁 PostgreSQL，此时哈希数量标记为空，不能据此确认历史集合为空。[Redis 读取](../src/bin/easyapi-users/prompt_cache.rs) · [目标事件及正文](https://github.com/AsukaCC/EasyApi/blob/f23233d4dd4f2b13b78291207f1238072dcc041a/src/settings/prompt_audit/import.rs)

回退 0315 前停写并备份当前库及配对密钥，在独立目录恢复升级前的 0314 一致快照。先核对恢复点后新账务、同任务多事件、队列状态和未到期正文。保留两套源副本，实际恢复与密钥验证安排在本地 Docker。

0829–0830 沿用 SQLite 0314。只读快照中的三项配置按键加密暂存。候选库通过 EASYAPI_LEGACY_TOTP_KEY_FILE 解开旧 TypeSafe 密钥与提示词节点令牌，再用目标实例密钥保存。任一密文认证失败或已有策略内容冲突时，整组策略回滚。摘要仅含项数、总开关和配置版本。旧风控日志以原 ID、微秒时间、可空关联及经脱敏的页面详情导入，逐行读回并核对总数。历史封禁与邮件结果作为记录保存。保留只读源、候选库的一致备份及配对密钥。切换后如有写入，回退前先对账。提示词历史任务、事件、临时正文与旧风控哈希集合仍待处理，迁移恢复尚未在 Docker 执行。[配置导入](../src/bin/easyapi-users/security_settings.rs) · [内容审核](../src/settings/risk_control/import.rs) · [节点配置](https://github.com/AsukaCC/EasyApi/blob/f23233d4dd4f2b13b78291207f1238072dcc041a/src/settings/prompt_audit/import.rs) · [历史日志](../src/bin/easyapi-users/ops_alert_history/moderation.rs)

0827–0828 新增 SQLite 0314，给审计任务增加领取版本、次数及重试时间，并新增按任务 ID 加密的临时正文表。0313 的同步任务和事件沿用原记录。新入队的临时正文最长可读取 30 分钟，成功及最终失败时删除，过期行由后台回收。恢复数据库和配对密钥后，工作线程按有效期处理排队和重试任务，超过 90 秒的处理租约由定时回收重新分配。实例级处理计数重启后重新累计。回退前先停止接流量，排空队列或登记在途任务，保存数据库一致备份及配对密钥，核对恢复点后的账款与事件。旧站 Redis 临时任务、提示词审计配置、历史任务及事件导入仍待接入，升级和恢复尚待 Docker 演练。[迁移脚本](../migrations/0314_prompt_audit_queue.sql) · [队列持久化](https://github.com/AsukaCC/EasyApi/blob/f23233d4dd4f2b13b78291207f1238072dcc041a/src/settings/prompt_audit/queue.rs)

0825–0826 新增 SQLite 0313，建立独立的提示词审计任务和事件表。升级后两表初始为空；同步审核从启用时开始产生记录。任务保存脱敏摘要，事件正文以实例密钥按事件 ID 单独加密。按筛选删除同时清理已删除事件对应的孤立任务。旧站任务、事件与加密正文迁入仍待接入。升级前保留数据库的一致备份和配对密钥；回退到 0312 前停写并另存当前库，核对恢复点后新增的审核记录与业务流水。空库、升级、备份恢复及完整提示词可读性留待 Docker 验证。[迁移脚本](../migrations/0313_prompt_audit_events.sql) · [存储与读取](https://github.com/AsukaCC/EasyApi/blob/f23233d4dd4f2b13b78291207f1238072dcc041a/src/settings/prompt_audit/events.rs)

0822–0824 新增 SQLite 0312，将独立提示词审计配置存入单例记录。空库与从 0311 升级的实例，首次保存前使用版本 1 和关闭状态。节点令牌按节点 ID 和用途使用实例的持久密钥加密；保留数据库和配对密钥即可恢复，损坏令牌可逐个重录。与固定上游显式配置 TOTP 加密密钥的部署约定不同，EasyApi 使用现有实例密钥文件及库内指纹校验。旧站 prompt_audit_config、节点令牌转密、旧任务与事件的迁入尚待接入。回退到 0311 的服务前先停止新请求并备份数据库和密钥，核对恢复点之后的账款、封禁及配置变更；旧服务缺少独立提示词审计阻断能力。升级与回退待本地 Docker 演练。[迁移脚本](../migrations/0312_prompt_audit_config.sql) · [配置持久化](https://github.com/AsukaCC/EasyApi/blob/f23233d4dd4f2b13b78291207f1238072dcc041a/src/settings/prompt_audit/repo.rs)

0819–0821 沿用 SQLite 0311。文本网关复用已保存的风控配置、日志、封禁计数与风险哈希，用户和上游账号导入格式沿用现有实现。启用风控的实例升级后，文本命中可按原配置累计到用户停用阈值；关闭开关的实例继续关闭。回退服务前排空审核队列，保留数据库与配对密钥，核对升级窗口内的停用、解封和计费流水。迁移恢复演练待全量重构完成后在本地 Docker 执行。[审核配置读取](../src/settings/risk_control/repo.rs) · [命中落库](../src/settings/risk_control/logs.rs)

0816–0818 新增 SQLite 0311，用固定版 SHA-256 格式保存判险输入，按命中标记和时间给日志增加清理索引。空库和升级库的新哈希集合初始为空，旧站 Redis 哈希集合尚待迁入。备份需同时保留数据库与配对密钥。恢复后可重读审核配置、哈希、日志和用户状态，按进程统计的调用计数、冻结时间与最近清理状态随重启重置。正常关闭服务会等待审核队列排空；进程强制退出时尚未处理的内存队列可能丢失。回退 0310 前须停写，保留当前快照，核对备份后新增的哈希、封禁、解封、邮件回执及账款。空库、升级和恢复待本地 Docker 演练。[迁移脚本](../migrations/0311_content_moderation_hashes.sql) · [队列和停机处理](../src/settings/risk_control/runtime.rs) · [日志保留期](../src/settings/risk_control/maintenance.rs)

0814–0815 新增 SQLite 0310。既有库升级后总开关默认关闭，双引擎配置首次保存时使用实例密钥加密。新表保存脱敏的命中日志，自动停用沿用用户状态字段。旧站风控配置和历史日志的导入仍待接入。升级前保存 SQLite 一致备份及配对密钥；回退到 0309 前先停写，核对备份后新增的封禁、解封、配置和账款，避免恢复后意外重新启用用户。空库、升级及恢复在全量重构后的 Docker 阶段验证。[迁移脚本](../migrations/0310_content_moderation.sql) · [配置持久化](../src/settings/risk_control/repo.rs)

0812–0813 沿用 SQLite 0309。旧账号包的 extra.images_url_to_b64_json 保存在原加密凭据记录中。只有 OpenAI API Key 账号显式为 true 时才启用；迁移演练将分别核对开启、关闭、缺失三种值及账号导出。独立生图并发从 gateway.image_concurrency 与对应环境变量读取，默认关闭。回退前保留数据库、配对密钥及部署配置，并处理在途生图回执；旧服务会缺少独立限流及图片回填行为。数据库升级、恢复及旧数据对账均留待本地 Docker。[账号字段](../src/accounts/openai_ws.rs) · [图片并发配置](../src/gemini_config/image_concurrency.rs)

0810–0811 新增 SQLite 0309，给 message_calls 增加图片入口、冻结报价、实际输出和图片输出 token，更新用量视图及约束。旧文本回执的图片字段为空或零。升级前备份数据库及配对密钥；回退时先停止接收新请求，对账已发出但结果不明的请求及已计量待结算回执，再恢复旧库和配对密钥并核对备份后的流水。旧服务无法结算新增类型，单换旧二进制不足以回退。空库安装、从 0308 升级及恢复均待 Docker 验证。平台用户与账号导入格式沿用已有约定。[迁移脚本](../migrations/0309_image_receipts.sql) · [结算代码](../src/personal_keys/gateway/settlement.rs)

0808–0809 沿用 SQLite 0308。同步图片请求处理与非流式输出计数在内存中进行，本批没有改动用户、账号导入或既有计费回执。此批单独回退无需转换数据库。个人 Key 生图的预留、实际产图信息和结算恢复将在后续迁移中接入并演练。[输出计量](../src/image_request/output.rs)

0807 沿用 SQLite 0308。Responses 鉴权读取已有分组配置的 allow_image_generation，旧分组缺省为关闭；已允许无组调度的 Key 保留原权限。没有数据库迁移或数据回填。回退到上一服务版本后，该版本的 Responses 入口缺少本次显式生图权限检查。迁移恢复时须通过原分组页面与个人 Key 请求交叉核对已保存的开关值。[授权查询](../src/personal_keys/gateway/usage.rs) · [分组配置默认值](../src/groups/dto.rs)

0805–0806 新增 SQLite 0308，将备份 S3 与异步图片存储的管理员设置按用途加密保存；空库和旧库初始均无新记录。首次保存前，图片设置读取原 image_storage 部署配置及 IMAGE_STORAGE_* 环境变量。备份页面已保存的密钥可留空重存；图片改为复用备份时单独的图片凭据从新配置中移除。回退到 0307 前需保留新库、配对密钥及运行时配置，核对备份后改动的存储目的地和账款。此批未迁移旧站已保存在数据库中的对象存储设置。升级与恢复待本地 Docker 验证。[数据库迁移](../migrations/0308_object_storage_settings.sql) · [加密记录](../src/settings/object_storage/repo.rs) · [部署配置](../compose.yaml)

0803–0804 新增 SQLite 0307，既有回执无需回填。新表按主回执与图片序号记录发送及用量，区分已发送但结果未知、已返回且未报告用量、已报告用量。表中不保存图片地址、描述、会话标识或凭据。成功主调用以合并用量结算。结果未知的在途回执保留供对账；明确拒绝的尝试沿用原回执释放或转移流程。回退前核对备份以来的辅助调用、预留和已结算流水，恢复 0306 一致备份及配对密钥。空库初始化、0306 升级及中断恢复待 Docker 演练。[数据库迁移](../migrations/0307_grok_composer_probes.sql) · [回执读写](../src/personal_keys/gateway/grok_composer.rs)

0801–0802 沿用 SQLite 0306。Grok Chat 调用在现有回执中保存客户端与上游路径、用量和图片分项。回退时须核对备份后新产生的 Chat 回执、在途预留与已结算账款，保留数据库和配对密钥。旧数据导入、重跑和恢复仍待本地 Docker 演练。[结算](../src/personal_keys/gateway/settlement.rs) · [现行迁移](../migrations/0306_grok_image_input.sql)

0799–0800 新增 SQLite 0306。既有回执的图片输入和图片缓存数默认均为零；无独立图片价的旧快照仍可按原文本价读取。新回执在同一计量写入中保存图片计数和费用。恢复已计量调用时，服务使用准入时冻结的报价复算，并把图片计数纳入扣款幂等校验。回退前保存数据库与配对密钥，恢复 0305 一致备份并逐笔对账此后的账款及在途请求。新版本产生的图片回执需用理解 0306 的程序处理。空库初始化、0305 升级、进程中断和备份恢复均待本地 Docker 演练。[数据库变更](../migrations/0306_grok_image_input.sql) · [恢复结算](../src/personal_keys/gateway/settlement.rs)

0797–0798 沿用 SQLite 0305。Grok 流内失败的用量写入既有模型调用回执，读取空闲后的暂停沿用账号的临时停调期限与原因。切换或恢复前核对仍在发送、已计量和已结算的回执，特别是限流后带用量的失败终态及未收到完整终态的请求，避免重复扣费。Docker 迁移恢复仍待执行。[缓冲流结算](../src/personal_keys/gateway/responses_ws/http.rs) · [回执写入](../src/personal_keys/gateway/responses_ws/paid.rs)

0795–0796 沿用 SQLite 0305，读取既有加密账号记录中的 Grok OAuth 凭据、到期时间、团队与端点。访问令牌续签后会更新加密凭据和版本，复核完成后才用于模型调用。恢复旧备份可能取回已由上游轮换的旧令牌；切换前应对账最新凭据及对应密钥，并核对备份以来的扣费回执。服务重启后重建进程内团队模型限流，SQLite 仍保留账号级额度和暂停期限。Docker 迁移与恢复演练待执行。[凭据写回](../src/accounts/refresh.rs) · [团队限流](../src/accounts/grok_quota/team.rs)

0793–0794 沿用 SQLite 0305。工具名称映射和历史配对标识仅用于本次请求。搜索费仍以报价快照和已计量次数结算，涉及已映射工具的计数按响应路径生成。回退应保留当前数据库与配对密钥，对账备份后的扣款、已计量回执和仍在途的工具调用。恢复演练待 Docker 验收。[配对实现](../src/personal_keys/gateway/responses_ws/http/grok/tools/replay.rs) · [搜索计量](../src/personal_keys/gateway/grok_search.rs)

0791–0792 新增 SQLite 0305，在既有请求回执内保存 Grok 千次搜索报价和实际计数。升级前回执报价为空、次数为零，可沿用原价结算。迁移不回填历史搜索费。报价在准入时写入，次数在回执从发送中转为已计量时写入；重启恢复使用同一回执。生产回退前须保存数据库与配对密钥，恢复升级前一致备份后核对备份之后的扣款、在途请求及用量流水。旧二进制不能复算包含搜索费用的新回执。空库初始化、0304 升级和恢复待 Docker 演练。[SQLite 0305](../migrations/0305_grok_search_receipts.sql) · [准入快照](../src/personal_keys/gateway/messages.rs) · [结算恢复](../src/personal_keys/gateway/settlement.rs)

0789–0790 沿用 SQLite 0304。旧 API Key 的临时停调规则继续从加密凭据读取。账号冷却沿用调度表，模型冷却沿用账号加密记录里的模型截止时间。固定上游的部分模型暂停仅存在于进程内，本实现将其保留至截止时间，重启后仍可读取。回退时使用配对密钥与一致备份，对账备份后的扣款、凭据轮换、账号及模型冷却期限。解码错误的输入修复仅作用于本次上行请求，不产生迁移字段。重复导入、重启和恢复结果待 Docker 演练。[账号状态事务](../src/accounts/grok_quota/passive.rs) · [临时规则](../src/accounts/temp_rules.rs)

0787–0788 沿用 SQLite 0304。被动额度和调度阈值写入账号既有加密记录，冷却沿用账号调度表。旧账号没有配额头时可继续调用；已导入的有效池模式设置可在原编辑弹窗查看。回退时用对应密钥和一致备份恢复，并核对备份之后的计费回执、凭据轮换和仍有效的上游窗口。重跑及恢复待 Docker 演练。[观测事务](../src/accounts/grok_quota/passive.rs) · [账号池配置](../src/accounts/dispatch/pool.rs)

0785–0786 新增 SQLite 0304，向既有价格版本表登记 25 个 Grok 文本模型名，未更新存量账号、用户或余额。新服务可用这些版本建立用量回执。回退到 0303 前，需核对备份后已发生的上游消耗、扣款和回执，再用对应版本的程序、数据库一致备份和密钥恢复。升级、重跑和恢复结果待 Docker 演练。[价格版本迁移](../migrations/0304_grok_responses_prices.sql) · [回执价目](../src/personal_keys/gateway/tariff.rs)

0783–0784 沿用 SQLite 0303。离线迁移工具不启动续签任务。新旧服务同时运行且持有同一批上游授权时，两套数据库各有自己的轮换租约；并行演练可在候选服务设置 TOKEN_REFRESH_ENABLED=false，切换时按部署计划交接后台续签。生产启动读取旧配置 token_refresh.enabled 或对应环境变量，默认开启。扫描游标保存在当前进程，重启会从头核对，已提交的凭据、账号状态与冷却保存在数据库。恢复旧快照后，需核对恢复点之后上游已轮换的凭据。[部署配置](../compose.yaml) · [服务生命周期](../src/main.rs)

0781–0782 继续使用 SQLite 0303。对账预检只读；实际修复会轮换现有加密账号的凭据，或写入停调、临时冷却及调度事件。账号状态、密文与调度事件在同一事务提交，Rust 从本地库取令牌，没有独立的 Grok 令牌缓存失效步骤。迁移后可先预检并保存脱敏计数，逐页核对缺失和过期账号；恢复旧快照后应重新核对备份之后已经轮换的上游授权。真实迁移与恢复待 Docker 演练。[修复写入](../src/accounts/refresh/grok/reconcile/repair.rs)

0779–0780 沿用 SQLite 0303。管理员手动同步使用账号现有的加密记录保存最近尝试、已观测目录及模型能力。配置回退不更新上一次真实观测的模型和时间。恢复备份后可在同一个账号检查来源、最近成功时间、映射及同步结果；备份之后的凭据轮换须单独核对。新建预览仅返回本次结果。此项仍待 Docker 恢复演练。[同步写入](../src/accounts/models/grok.rs) · [目录合并](../src/accounts/grok_quota/billing/catalog.rs)

0777–0778 沿用 SQLite 0303，读取已有加密账号内的 grok_observed_models。源账号 ID、类型或模型端点变化会影响目录指纹；成功时间和历史模型仍可核对。部署时通过 Compose 传入既有 XAI_BASE_URL 和 XAI_GROK_UNSAFE_ALLOW_CONCURRENCY_GT_ONE 即可在运行配置诊断查看设置。回退使用对应的部署配置与程序，诊断读取本身没有写入。[Compose 配置](../compose.yaml) · [目录来源](../src/accounts/grok_quota/diagnostics.rs)

0775–0776 沿用 SQLite 0303。授权建号沿用现有加密账号记录、分组和代理关联。交互式文件导入在提交后安排 Grok 额度查询；带旧站迁移来源的行与幂等重放跳过这一步。队列仅在进程内保存，重启后的账号仍可手动查额度。恢复时核对账号数、来源绑定、分组、代理以及备份后的凭据轮换和实际额度消耗。[导入事务](../src/accounts/import.rs) · [账号存储](../src/accounts/create.rs)

0773–0774 沿用 SQLite 0303。手动额度观测使用原加密账号中的额度快照，可更新限流时间；账号原有的手工停调设置独立保存。模型目录使用既有的 grok_observed_models，成功目录和最近尝试按开始时间分别合并。回退时核对备份后的凭据轮换、上游实际模型消耗、限流读数及目录时间。真实切换和恢复仍待 Docker 演练。[额度快照](https://github.com/AsukaCC/EasyApi/blob/dfda81d802774b467f03f3d402cc61a3173fa5ae/src/accounts/grok_quota/billing/active.rs) · [目录保存](../src/accounts/grok_quota/billing/catalog.rs)

0771–0772 沿用 SQLite 0303。账单刷新更新原加密账号快照、套餐和周用量索引；旧快照缺少单独窗口时间时，可按已有窗口数据补用原更新时间。失败尝试不改旧窗口金额；临期凭据的正常轮换沿用现有租约与账号存储。回退前检查备份后的令牌轮换以及最新账单，实际导入重跑和恢复对账待 Docker 演练。[快照合并](../src/accounts/grok_quota/billing/summary.rs) · [轮换写入](../src/accounts/refresh/grok.rs)

0769–0770 沿用 SQLite 0303。已导入的 Grok 账号可读取既有加密账号数据内的账单和额度快照，本地用量沿用账号来源映射和用量流水。管理员用量查询可按原规则清理可恢复的认证错误；额度重置入口不写库。切换核对项目包括历史窗口统计、原账单时间和查询后的账号状态。两类旧数据导入和恢复仍待 Docker 演练。[用量入口](../src/usage_history/admin/account_usage.rs) · [历史流水映射](../src/usage_history/admin/today.rs)

0767–0768 新增 SQLite 0303，保存 Grok 浏览器授权发起人、过期时间和加密的 PKCE 会话。上游授权码与令牌回执只用于本次交换，账号记录仍由原保存流程写入。开始交换即移除数据库内的校验值；进程中断或上游拒绝后需重新取得授权链接。备份和恢复均清除这类临时会话。升级前用 0302 程序创建一致备份；回退时以对应版本和独立密钥恢复到单独目录，核对备份后新增的账号及令牌轮换。旧用户和账号包格式沿用原版。实际升级和恢复待 Docker 演练。[0303 迁移](../migrations/0303_grok_oauth_sessions.sql) · [备份清理](../src/backup.rs)

0763–0766 沿用 SQLite 0302。媒体、语音和实时探测读取既有账号的模型映射、代理和凭据。上传媒体、视频任务标识、转写和预览只在本次请求内使用。非实时 HTTP 探测继续复用既有账号额度快照。回退时核对备份后的凭据轮换、探测产生的额度消耗和仍在上游处理的视频任务；本地恢复无法取消已提交的远端作业。实际对账与恢复待 Docker 演练。[媒体端点](../src/accounts/connection_test/grok.rs) · [视频任务](../src/accounts/connection_test/grok/video.rs)

0760–0762 沿用 SQLite 0302。账号包内的刷新令牌、客户端 ID、代理、模型映射和自定义端点继续从已有字段读取。轮换后的凭据更新现有加密记录，公开表单到期时间为 Unix 秒，存入账号时使用 UTC RFC3339。独立搜索复用原额度快照。恢复旧备份无法撤销 xAI 已完成的轮换；切回前须核对备份以来的轮换，必要时重新授权账号，再恢复调度。进程在上游返回与 SQLite 提交之间退出时也需对账。两类旧数据的实际迁移和恢复留待 Docker 演练。[凭据保存](../src/accounts/refresh.rs) · [账号字段](../src/accounts/refresh/grok.rs)

0758–0759 沿用 SQLite 0302。Grok 文本测试读入现有账号的凭据、模型映射、端点和代理。请求及 Token 窗口写入现有加密账号数据的 `grok_usage_snapshot`；可识别原有 4.5 套餐信号和账期结束时间。只保存经筛选的额度头、计数、时间和运行状态，错误正文不落库。回退使用一致备份和配套密钥，核对备份之后的额度观测、停调时间与凭据轮换。旧账号包与回退恢复待 Docker 对账。[观测写入](../src/accounts/connection_test/repo.rs) · [窗口解析](../src/accounts/grok_quota.rs)

0756–0757 沿用 SQLite 0302 和原账号包。连接测试读取现有父子关系、账号代理、模型映射、OAuth 工作区及图像尺寸设置。Responses 图像工具在 Compose 中可沿用原部署的 `OPENAI_IMAGES_MAIN_MODEL`。普通账号响应头产生的额度记录保存在已有加密扩展字段。旧包导入、账号状态恢复和回退后的流水对账仍待 Docker 演练。[图像配置](../compose.yaml) · [窗口写回](../src/accounts/connection_test/repo.rs)

0754–0755 新增 SQLite 0302，为同一账号与工作区保存消费请求 UUID、工作区 HMAC、当前持有者和占用到期时间。上游结果不明时重试沿用同一 UUID；收到明确结果并清理后，新一次确认产生新 UUID。该表仅用于新后端的操作恢复，两类旧数据导入格式沿用原版本。回退时从升级前一致备份、独立密钥和对应旧程序恢复到独立目录；切换前逐笔核对备份之后的消费及未决请求，恢复本地数据库不能撤销已发生的上游扣券。普通 OAuth 用量窗口仍保存在已有账号扩展字段。0301 升级、带未决请求恢复和对账均待 Docker 演练。[0302](../migrations/0302_openai_quota_redemptions.sql) · [重试记录](../src/accounts/openai_quota/redemption/attempt.rs)

0752–0753 沿用 SQLite 0301。展示快照保存在已有账号加密记录的 `codex_credits_snapshot` 和 `codex_reset_credit_snapshot` 字段，原账号管理数据含这些字段时按已知展示结构读取。Spark 探测只更新影子账号的额度窗口与对应统计投影。迁移演练须核对父子关系、查询父账号代理、余额原始小数文本、到期时间、账号重载与重跑后的窗口归属。回退可在独立目录使用升级前一致备份、对应密钥和旧程序，并核对备份后的凭据轮换与业务流水。实际演练待 Docker。[快照与旧字段投影](../src/accounts/openai_quota/usage.rs) · [存储](../src/accounts/openai_quota/repo.rs)

0750–0751 增加 SQLite 0301 只读视图，根据既有父子关系和父账号状态解析可用凭据。升级沿用原加密记录和独立密钥，影子账号无需保存父令牌副本。Docker 迁移轮须核对父子关联、分组、凭据刷新归属和用量归属，并演练从 0300 备份升级。回退使用升级前一致备份、对应密钥和旧程序在单独目录恢复，对账切换后新增用量、轮换或撤销的凭据。实际迁移及恢复待验收。[0301](../migrations/0301_openai_shadow_credentials.sql)

0742–0743 新增 SQLite 0300。平台用户候选迁移在同一只读快照读取 `settings.admin_api_key`，经加密暂存后，使用目标目录独立密钥计算鉴权摘要并加密显示字符串。目标逐项回读核对来源、摘要和显示值。缺项与空值都登记为未配置。不同来源或凭据冲突阻止发布；在相同候选上重跑旧快照也不能复活已删除的 Key。原生数据库升级后没有旧 Key 时，原页面显示未配置。0299 历史候选升级后缺少采集记录时管理接口返回 503，需要从原快照重建候选。回退用升级前一致备份、配套密钥及旧程序恢复到单独目录；切回前核对备份后的轮换、撤销及业务写入，以免恢复已撤销的凭据。实际演练待 Docker。[0300](../migrations/0300_global_admin_key.sql) · [只读采集](../src/bin/easyapi-users/preflight.rs) · [安装](../src/bin/easyapi-users/scoped_keys.rs)

0740–0741 沿用 SQLite 0299。实时订阅复用当前 SQLite 用量、错误及同源历史清单，连接、最近样本和限流窗口只存于进程。迁移部署时若已有 `OPS_WS_*` 的来源策略、可信代理列表或连接限制，可通过 Compose 传入原值。切换时客户端重新握手；回退可使用 0299 上一版程序。Docker 迁移轮需用同一源快照对账滚动窗口，并验证重启后重新采样。[部署变量](../compose.yaml) · [代理及限额](../src/settings/ops/ws/policy.rs)

0737–0739 新增 SQLite 0299。旧用量除原页面字段外，按需保留运维查询使用的脱敏请求 ID 和模型标签；在同一事务内逐行回读并登记来源与数量。错误明细保留源库可空耗时及历史账号平台。已有历史数据的 0298 实例如缺少补充采集，涉及该来源的查询返回 503；从固定版只读快照重建候选，再按来源及数量对账。原生实例直接升级，前期未采集的分段耗时仍为空。网关每次鉴权查询 SQLite，健康接口将 Redis 失效队列和订阅器显示为停用；查库与限流计数属于当前进程。回退时在独立目录以升级前一致备份、配套密钥和旧程序恢复，再对账备份后的业务写入。实际重跑、回退与恢复待 Docker。[0299 迁移](../migrations/0299_ops_request_drilldown.sql) · [用量投影](../src/bin/easyapi-users/archive.rs) · [错误投影](../src/bin/easyapi-users/ops_alert_history/detail.rs)

0735–0736 新增 SQLite 0298。候选库从固定版 PostgreSQL 同一快照按原错误 ID 采集管理详情，覆盖未归属用户、CountTokens 和已恢复错误，分别保留客户端状态与展示用上游状态。事件中的代理归属使用历史快照；旧事件缺少代理 ID 和直连标记时显示 unknown。只归档诊断显示字段，响应中的自由文本、请求地址及嵌套响应经过脱敏，隐藏的请求 ID 按来源与目标密钥稳定映射以支持精确关联。错误处理记录仍来自 0297。目标逐行回读、核对源目标数量并记录同源清单。永久删除用户与定时清理均在删除原错误时清理对应详情。[迁移](../migrations/0298_ops_error_details.sql) · [旧库字段](../src/bin/easyapi-users/ops_alert_history/detail_source.sql) · [脱敏](../src/ops_log_redact/detail.rs)

0297 原地升级可读取已有原生记录可还原的字段。已有旧库迁入记录的实例需要从原只读快照重建候选才能得到历史管理详情；缺少补充采集时列表返回历史资料未就绪，已知原 ID 的缺失详情返回 503。升级前没有记录的原生耗时和上游尝试无法追溯。回退用升级前一致备份、匹配的密钥和旧程序在独立目录恢复，对账备份后的新写入、处理标记和清理。实际迁移和恢复待 Docker。

0734 新增 SQLite 0297。候选库导入原运维错误的处理标记、可空处理时间与操作人，保留已重新打开却仍有操作人的行。安装依赖同源错误 ID，逐行回读并对账行数。0296 原地升级后可记录新的处理操作；要补历史状态，从原快照重建候选库。回退在独立目录用升级前一致备份、匹配密钥与旧程序恢复，并对账升级后的状态修改。实际核对待 Docker。[处理状态迁移](../src/bin/easyapi-users/ops_alert_history/resolution.rs) · [0297](../migrations/0297_ops_error_resolution.sql)

0732–0733 新增 SQLite 0295、0296。从同一只读快照采集未归属用户的 CountTokens 错误 ID 与时间、旧渠道探测明细、日报及聚合水位。候选库回读每条投影，按表核对数量，并按去重后的原始错误 ID 总数与源清单对账。探测配额快照保留已知额度字段、时间及 SQL NULL 与 JSON null 的区别，诊断文本脱敏。需隐藏的模型名按来源和目标密钥生成稳定标识，使明细与日报的分组可对应。0294 原地升级只处理库内已有的记录；补齐上述旧数据需从原快照重建候选。回退时用升级前一致备份、同一密钥与旧程序恢复到独立目录，并核对备份后的业务写入。已被保留策略删除的数据需从备份恢复。迁移、重跑、恢复及对账结果待 Docker 演练。[0295](../migrations/0295_ops_cleanup.sql) · [0296](../migrations/0296_probe_history.sql) · [采集与核对](../src/bin/easyapi-users/ops_alert_history.rs)

0730–0731 新增 SQLite 0294，在迁移事务中扩展运维设置名称约束并复制已有八种设置。迁移工具从同一只读快照额外采集 `ops_runtime_log_config`，保留缺行、空串和已保存配置的区别；扩展字段按日志脱敏规则投影，无法解码的非空配置保留读取时回落到部署默认值的行为。安装时逐项回读暂存投影，冲突仍使本组回滚。既有 0293 实例升级后可使用部署配置或在原表单保存新值；恢复原实例的覆盖配置需从原快照重建候选。回退使用升级前一致备份、匹配密钥与旧程序，在独立目录恢复并核对后续业务写入。实际升级和恢复待 Docker。[0294](../migrations/0294_ops_runtime_logging.sql) · [配置投影](../src/settings/ops/system_logs/config.rs)

0728–0729 新增 SQLite 0293，旧库只读快照增加系统日志与清理审计两表。保留原 ID、UTC 微秒时间、可空关联、操作人和删除行数。诊断正文按现有摘要规则限长脱敏；扩展字段递归处理，屏蔽请求体、凭据、备份、自由搜索词和可疑字段名。候选库按脱敏后的各行与源端行数核对，摘要新增 `ops_system_log_rows` 和 `ops_log_cleanup_audit_rows`。0292 原地升级可以采集新警告；已迁移实例重建同源候选后可检索旧日志。回退在独立目录恢复升级前一致备份、匹配密钥及旧程序，需对账备份后的写入与日志清理。源目标对账和恢复均待 Docker。[0293](../migrations/0293_ops_system_logs.sql) · [采集与核对](../src/bin/easyapi-users/ops_alert_history/system_logs.rs) · [脱敏规则](../src/ops_log_redact.rs)

0726–0727 新增 SQLite 0292。迁移从同一只读快照采集入口拒绝聚合，保留原 ID、分钟桶、全部维度、计数及四个业务时间，逐行回读并对账。演练摘要增加 `ops_ingress_reject_rows`。0291 原地升级后可记录新请求；已迁候选需从原快照重建以补齐旧记录及同源清单。回退至独立目录时使用升级前一致备份、匹配密钥与旧程序，并核对快照后的业务写入。实际迁移和恢复待 Docker。[0292](../migrations/0292_ops_ingress_rejections.sql) · [采集与写入](../src/bin/easyapi-users/ops_alert_history/ingress.rs)

0724–0725 沿用 SQLite 0291。总览读取同一候选库的小时汇总、用量、错误、系统快照与心跳，按原业务时间筛选；型号卡片使用历史原始型号，输出速率使用原始请求类型、图片字段、Token 与耗时。只导入用量时可以查询 GPT 型号卡片，总览还需要同源错误清单。原地运行这批代码无需升级数据库结构，程序回退可使用对应 0291 版本；从更早版本升级及恢复旧汇总依照下方 0723 记录。候选库与旧实例的图表对账待 Docker 演练。[窗口合并](../src/settings/ops/dashboard/overview/segments.rs) · [型号统计](../src/settings/ops/dashboard/token_stats.sql)

0723 新增 SQLite 0291。小时、日汇总从同一只读 PostgreSQL 快照采集，保留 ID、UTC 时段、平台、组、请求与错误计数、Token、延迟与首 Token 延迟统计、实际首 Token 样本数和创建／计算时间。源端 DATE 按 UTC 午夜转换。候选库在事务中逐行回读，按表核对数量，摘要新增 `ops_hourly_rows`、`ops_daily_rows`。这两个作业的标准 UTC 起止时间摘要可随心跳保留，自由格式的旧文本仍按诊断规则脱敏。[迁移脚本](../migrations/0291_ops_metric_rollups.sql) · [源数据与目标字段](../src/bin/easyapi-users/ops_alert_history/rollups.rs)

从 0290 直接升级会建立汇总表，启用作业后生成当前稳定窗口的数据。要恢复旧实例早期小时和日报，须从固定版旧库快照重建候选。回退时使用升级前的一致备份、匹配密钥及 0290 程序恢复到独立目录，对账备份后的业务写入。源目标逐项比较、重跑、冲突回滚及恢复列入 Docker 迁移验收，结果待记录。

0719–0720 新增 SQLite 0289、0290。只读采集旧库的系统快照，并逐条保留快照时间、原 ID、维度、资源与请求统计以及空值。从同一快照提取非 CountTokens 运维错误的 ID、微秒时间、维度、状态、业务限制标记、是否归因于上游及账号切换次数，覆盖未关联用户与最终成功的记录。候选库写入后按行回读，并分别核对源目标数量，演练摘要增加 `ops_system_metric_rows` 与 `ops_request_error_rows`。错误投影只保存计算指标需要的字段。[系统快照迁移](../src/bin/easyapi-users/ops_alert_history/system_metrics.rs) · [错误投影](../src/bin/easyapi-users/ops_alert_history/request_errors.rs)

原 0288 实例升级后开始写入新采样；已有原生错误缺少业务限制和归因标记，其所在窗口暂缺 SLA 百分比。已迁移的旧实例须从原只读快照重新生成候选，才能补齐历史快照和 SLA 分类。回退时用升级前一致备份、匹配密钥及旧程序恢复至独立目录，并核对备份之后的新增写入。Docker 尚待验证源目标计数、零行、重复生成、冲突拒绝、失败回滚与恢复。[0289](../migrations/0289_ops_system_metrics.sql) · [0290](../migrations/0290_ops_request_inputs.sql)

0717 新增 SQLite 0288，保存评估任务的短期租约和各后台作业最近运行、成功、失败、耗时与结果。实例间通过配置的锁名和过期时间竞争租约，进程退出后可在到期时接手。旧库心跳从同一只读快照采集，保留作业名称、时间和耗时，旧错误文本与自由格式结果按诊断摘要规则限长、脱敏；标准告警评估计数串完整保留。加密暂存后逐条回读候选数据并核对总数，演练输出增加 `ops_heartbeat_rows`。已有 0287 候选原地升级后会产生新的运行心跳，要补旧心跳须从旧快照重建候选。回退时用 0287 程序、匹配密钥和升级前备份恢复到独立目录，核对备份后的业务写入。迁移、重跑与实际恢复留待 Docker。[0288 迁移](../migrations/0288_ops_evaluator.sql) · [历史心跳迁移](../src/bin/easyapi-users/ops_alert_history.rs)

0714–0715 新增 SQLite 0286、0287。全新安装生成固定版八条告警规则。旧库候选从同一只读快照采集规则、事件和静默，保留 UUID、原筛选和维度 JSON、通知标记、可空字段及微秒时间。仅首次安装且未经修改的规则集可被旧规则全集替换，源端零条也按零条迁移。已编辑、删除或导入的目标规则集会阻止替换。历史和静默插入保留已删除规则的引用，逐行回读比较并按表核对总数。演练输出分别提供 `ops_alert_rule_rows`、`ops_alert_event_rows`、`ops_alert_silence_rows`。[规则迁移](../src/bin/easyapi-users/ops_alert_rules.rs) · [事件和静默迁移](../src/bin/easyapi-users/ops_alert_history.rs)

0285 及更早候选直接升级只会获得安装规则与空历史，补齐旧业务记录需从旧库快照重新生成候选。Docker 需核对删光规则、已编辑目标拒绝覆盖、历史孤立引用、重复生成、部分失败及备份恢复。回退时停止写入，使用升级前的一致备份、匹配密钥和旧程序恢复到独立目录，并清点快照后新增的写入。

0713 新增 SQLite 0285。旧库在只读事务内按原优先级选取错误摘要的前 600 个字符，在源端计算样本类别和分组摘要、遮蔽 Bearer 与 sk 标记，屏蔽命中敏感格式的消息。候选库写入有界展示文本、状态码、类别、是否有原请求 ID 和带密钥的分组标记。候选生成时逐行回读，分别对账合格错误数及样本投影数，演练输出记录 `monitor_error_samples`。网关从可取得的上游消息或网关诊断生成样本，缺少原诊断的旧原生记录沿用既有摘要。结构化正文及疑似凭据的样本显示为 `[redacted]`，仍保留所属类别和数量。原状态页可查每类最多五条。

已有 0284 候选库升级后仍可读分类汇总，补齐历史样本须从旧库重新生成候选。回退到 0284 时停止写入，在独立目录恢复升级前的一致快照、匹配密钥和旧程序，核对快照后的业务写入。源目标计数、重跑、归并、权限及恢复结果留待 Docker 演练。[0285 迁移](../migrations/0285_monitor_error_samples.sql) · [源端投影](../src/bin/easyapi-users/monitor_errors.sql) · [候选回读](../src/bin/easyapi-users/monitor_errors.rs)


0708–0710 使用 SQLite 0284。候选迁移在只读源库对符合条件的运维错误分类，覆盖无归属用户的记录。逐行回读目标并核对总数，用 HMAC 标记同一请求，保留源记录 ID、维度、分类、上游受影响标志和尝试数。新增的原生网关记录写入可观测的尝试数，升级前原生记录缺少尝试明细，按既有字段分类、尝试数默认为 0。排行使用既有用户和历史聚合。0283 候选升级后可读已有汇总，完整重算需要从固定版旧库重新生成带错误采集清单的候选。[0284 迁移](../migrations/0284_monitor_error_inputs.sql) · [采集和核对](../src/bin/easyapi-users/monitor_errors.rs)

回退至 0283 时停止写入，将升级前的一致快照、匹配密钥与 0283 程序恢复到独立目录，并核对快照后的业务变更。Docker 阶段需对比源目标合格错误数、去重后数量、无归属错误、跨时间精度的统计、用户排行与恢复结果。

0706 新增 SQLite 0283。从同一只读快照导入八张监控数据表及一张聚合进度表，记录每张表的数量。按时间精度区分 60、300、3600、43200、86400 秒，保留分类版本、用户维度、直方图区间与样本数、微秒时间和空覆盖时间。目标库用主键区分各精度，同一事务逐行回读，并分别核对分钟与汇总行数。正式验收需比较源目标各时间窗的筛选项、进度、分桶与计数，以及重跑、冲突和恢复。[历史表](../migrations/0283_channel_monitor_history.sql) · [历史导入](../src/bin/easyapi-users/monitor_history.rs)

0705 新增 SQLite 0282。候选库逐键保留七项旧监控设置，单独导入监控配置版本、原启用位、平台与模型次序、分组范围、评分字段、修改人和微秒时间。按原服务契约，返回的配置对象中 enabled 为 true，访问入口由站点的运行开关控制。导入只覆盖安装自带且从未编辑的单例配置，逐字段回读后提交。0282、0283 回退时停止写入，用相应升级前快照、匹配密钥和旧二进制恢复到新目录，再核对后续写入。实际升级、重跑及恢复留待 Docker。[配置表](../migrations/0282_channel_monitor_config.sql) · [配置导入](../src/bin/easyapi-users/channel_monitor.rs)

0704 新增 SQLite 0281，用于保存可用渠道的启用和用户可见开关。候选库保留两个旧键的缺失或原始文本；空库默认关闭。回退时停止写入，使用 0280 程序和升级前的一致快照、匹配密钥恢复到独立目录，核对快照后的设置及业务变更。[设置表](../migrations/0281_available_channels.sql)

0703 将固定上游的渠道、分组绑定、主定价、主分档、账号统计规则、规则定价及规则分档投影到既有 SQLite 渠道表。旧渠道描述为 SQL NULL 时在界面显示为空文本。主价卡和规则价卡分别读列，保持十进制精度；规则与分档按旧排序值和 ID 排序。暂存帧加密并支持单渠道跨帧。写入候选副本时校验配置可解码、渠道属性、分组外键、完整配置文本、绑定列表与七类行数；冲突使候选发布失败。目标保存页面和计费使用的字段，绑定行自身的历史流水号、嵌套行的审计时间仍须从旧库追溯。回退可丢弃未发布的候选副本。Docker 待验收项目包括重复与冲突、超单帧数据、权限、源目标价卡对账和快照恢复。渠道特性的运行时支持仍逐项跟踪。[源字段投影](../src/bin/easyapi-users/model_channels.sql) · [候选写入](../src/bin/easyapi-users/model_channels.rs)

0702 新增 SQLite 0280，候选库逐键保留 `model_plaza_enabled`、`model_plaza_user_visible`、`model_plaza_require_auth` 和 `model_plaza_description` 的缺失状态或原始文本。已有启用记录且可见性为空或缺失时按原版对用户可见。候选迁移仍需补齐渠道、渠道分组绑定、定价和分档记录，才能对账旧实例的实际广场价目。升级前保留一致性快照及配套密钥；回退至 0279 时恢复快照并核对升级后的业务写入。实际升级及回退安排在 Docker 验收。[设置表](../migrations/0280_model_plaza.sql) · [旧库采集](../src/bin/easyapi-users/preflight.rs) · [候选库写入](../src/bin/easyapi-users/candidate.rs)

0701 新增 SQLite 0279。候选库从旧 PostgreSQL 读取登录条款的开关、模式、更新日期、文档列表，保留缺失键、空文本和原始 JSON，写入后逐键对账。条款和平台展示设置超过 1 MiB 时分块加密暂存，块按键名、偏移和长度校验后还原。确认记录由原前端保存在浏览器；同一来源下的原修订号兼容性待 Docker 演练。回退至 0278 时恢复升级前一致性快照和配套密钥，另行核对升级后的设置及业务写入。[数据库迁移](../migrations/0279_login_agreement.sql) · [大字段迁移](../src/bin/easyapi-users/display_settings.rs)

0700 新增 SQLite 0278，保存平台表单的 11 个展示设置。候选库生成流程从旧 PostgreSQL 只读读取这些键，保留键缺失、空值和原始文本，按键回读、核对总数并记录审计计数。0700 的单个设置暂存上限为 1 MiB，0701 已为平台展示设置补充分块迁移。用户与上游账号导入格式沿用原协议。[迁移脚本](../migrations/0278_platform_presentation.sql) · [旧库采集](../src/bin/easyapi-users/preflight.rs) · [候选库写入](../src/bin/easyapi-users/candidate.rs)

Markdown 与图片需要随文件目录单独迁移。读取固定版本的 `pricing.data_dir`（环境变量 `PRICING_DATA_DIR`），在目标位置恢复整个 `pages/` 并保留相对路径。默认 Docker 布局对应 `/data/pages`。切换或回退前保存一致的 SQLite 快照、配套密钥和该目录的同一版本，回退至 0277 时恢复升级前快照并对账切换后的写入。文件恢复、用户和管理员可见性及旧菜单条目均待 Docker 演练。

0699 沿用 SQLite 0277。普通 OpenAI OAuth 账号使用既有 ChatGPT 账号字段建立会话命名空间；缺少这些字段和可用旧种子的记录首次受理时将随机种子写入原加密账号数据。进程内回合状态随重启清空。回退前排空调用并对账。最终迁移报告在 Docker 的旧用户及账号导入、重跑、对账和恢复演练后汇总。

0698 沿用 SQLite 0277、现有平台用户和上游账号导入格式。历史摘要、前缀索引和 response ID 都按进程保存。更新或回退前排空在途请求、核对用量，再重启相应版本；首次请求从客户端携带的原始历史识别新会话。锁文件已有的 hashlink 0.10.0 用于有界最近使用缓存。存量用户、账号、用量和余额的迁移、恢复仍待 Docker 演练。[会话实现](../src/personal_keys/gateway/responses_ws/http/messages_session.rs) · [依赖锁文件](../Cargo.lock)

0697 沿用 SQLite 0277 以及原用户和账号导入格式。近期 response ID 和停用标记仅存于进程内，迁移与回退时无须导出会话缓存。服务重启后下一轮依赖客户端携带的历史。支持旧配置 gateway.openai_ws.sticky_response_id_ttl_seconds 及其环境变量，默认 3600 秒。切换版本前排空调用并对账待核回执。实际双类导入、对账及恢复仍待本地 Docker 演练。[配置](../src/gemini_config.rs) · [会话存储](../src/personal_keys/gateway/responses_ws/http/messages_session.rs)

0696 新增 SQLite 0277，允许 OpenAI API Key 的 Messages 入站回执记录 Chat 或 Responses 出站。沿用现有 OpenAI 平台的 NULL 标记，按原约束复制第三方入口标记；0276 与 0277 的历史用量视图定义经静态比对一致。已编写 0276 升级契约，核对旧 Responses 出站、缓存与幂等标记。平台用户和账号备份沿用原导入格式。回退前需停接、排空在途调用、核对升级后新增的流水，再恢复升级前一致备份及配套密钥。实际升级和恢复待 Docker 验收。[迁移脚本](../migrations/0277_openai_messages_dispatch.sql) · [升级契约](../tests/session_upgrade.rs)

0695 新增 SQLite 0276。第三方 Messages 回执可保存 Responses 出站，沿用现有列组合，写入时区分客户端同步与流式选项，入站幂等域继续使用 Messages。升级复制原入口标记，0275 与 0276 的用量视图定义经静态比对一致。已编写从 0275 升级的契约，核对既有 Chat 出站端点、缓存读写和幂等标记；空库安装、实际升级以及用户和账号导入待 Docker 演练。[升级脚本](../migrations/0276_messages_responses.sql) · [升级契约](../tests/session_upgrade.rs)

回退至 0275 前停止接单并排空在途请求，对账升级后新增的扣费及待核回执。旧版无法表示 Messages 入站经 Responses 出站的组合，恢复时使用升级前一致备份及配套外置密钥，保留备份后新增流水供对账。

0694 新增 SQLite 0275，扩大第三方 Messages 回执允许的出站协议。升级事务复制原入口标记并重建不可变约束；0274、0275 的历史用量视图定义相同。新 Chat 出站用原缓存扣费字段；账号凭据、平台用户和个人 Key 的导入格式沿用原约定。[升级脚本](../migrations/0275_messages_chat.sql) · [0274 升级契约](../tests/session_upgrade.rs)

切回 0274 前需要停止接单，收齐在途回执，对账新增的用量、钱包与订阅流水。0274 无法表示 Messages 入站且 Chat 出站的新回执，须使用升级前的一致备份和配套密钥恢复。空库、升级、导入和回退演练均留待本地 Docker 验收。

0693 新增 SQLite 0274。message_calls 新增不可变的 provider_messages 标记；旧行默认 0。历史 Responses 调用即使发往 `/v1/messages`，入站仍显示 `/v1/responses`。新标记为 1 时，回执必须关联支持的供应商平台、HTTP 调用和 Messages 出站；入站幂等键与原生 Messages 共享作用域。平台用户、个人 Key 和上游账号继续使用原有导入格式。[升级脚本](../migrations/0274_provider_messages.sql) · [升级契约](../tests/session_upgrade.rs)

回退至 0273 需先停止接入、排空在途调用，对账升级后的余额、流水和待核回执，再恢复升级前的一致备份及配套外置密钥。旧版本无法区分新回执的真实入站。空库安装、0273 升级、两类旧数据导入与恢复均待本地 Docker 演练。

0692 新增 SQLite 0273。升级事务复制原生 Messages 历史回执的缓存读取、写入总数、5 分钟和 1 小时写入数；用量视图继续从实际入站、出站及订阅归属生成明细。固定价格文件中 12 个百万输入型号可持久化至 1,000,000 的缓存计数，Fable / Mythos 仍可记录至 1,048,576。用户记录、个人 Key 和上游账号沿用各自导入流程。升级前排空在途调用并保存一致的数据库备份及配套外置密钥；回退至 0272 前核对升级后新增的用量、钱包和订阅流水，使用配套备份恢复。旧版上限无法表示部分新回执。空库、0272 升级及恢复演练待 Docker 验收。[升级脚本](../migrations/0273_native_claude_model_limits.sql) · [升级契约](../tests/session_upgrade.rs)

0691 沿用 SQLite 0272。OpenAI 账号从现有 extra 字段读取透传开关，主字段 openai_passthrough 的布尔值优先，旧字段 openai_oauth_passthrough 作为回退；未显式配置时沿用关闭状态。工具名与调用 ID 的映射在每次请求尝试内重建，无需转换旧库或修改导入文件。回退服务前排空在途请求并对账，已发出工具事件而上游缺少终态用量的回执保留待核。平台用户、个人 Key 与上游账号的导入和备份恢复仍待 Docker 演练。[账号开关](../src/accounts/models.rs) · [SQLite 回执](../migrations/0272_responses_messages.sql)

0690 沿用 SQLite 0272，无新增 DDL。Messages 流式出站使用 Responses HTTP 入站身份与原幂等域，按最终计量记录实际平台、出站协议和缓存写入时长。回退本阶段前停接新调用，等待仍在读取上游的流结束，核对已结算扣款与待核回执。平台用户与上游账号继续按原格式独立导入。实际旧库升级、两类数据导入及备份恢复按全量 Docker 验收计划执行。[回执约束](../migrations/0272_responses_messages.sql) · [结算入口](../src/personal_keys/gateway/responses_ws/http/chat/anthropic.rs)

0689 新增 SQLite 0272，扩展 Responses 出站协议和缓存时长约束。迁移复制旧 Responses 出站值和原 5 分钟／1 小时写入量，重建用量视图和不可变触发器。Chat 入站与 Responses 入站仍各自使用原幂等域。平台用户与账号管理数据继续分别导入。[迁移脚本](../migrations/0272_responses_messages.sql) · [0271 升级契约](../tests/session_upgrade.rs)

升级前停接请求、等在途结算并备份数据库及对应外置密钥。写入 Messages 出站的新 Responses 回执后，0271 无法表示其端点；回退须使用升级前的一致备份，对账并处理备份之后的调用流水。升级耗时、旧库与两类导入的预检、重跑及恢复均待 Docker 演练。

0688 沿用 SQLite 0271，无新增 DDL。发现的工具及名称映射仅在单次请求中使用。平台用户记录和上游账号仍沿用各自的导入格式；预检、重复导入对账和备份恢复待全量重构后在 Docker 演练。回退此阶段前须等在途调用结束并核对回执与扣款。[回执结构](../migrations/0271_responses_chat.sql)

0687 沿用 SQLite 0271。流式桥接复用 responses_http_stream、responses_upstream、实际平台、报价与幂等标识。命名空间对应表仅供本次转发，账号备份和旧用户记录继续按原格式独立导入。无新增 DDL。[回执约束](../migrations/0271_responses_chat.sql) · [受理](../src/personal_keys/gateway/responses_ws/http/dispatch.rs)

切换或回退前停接新请求并等待在途流结束。按回执核对钱包扣款和平台额度，单列上游断流、缺少最终用量或响应 ID 冲突的待核记录。恢复数据库时需同时核对外置密钥及备份之后的流水。实际旧库升级、两类导入、重跑与恢复仍待全量 Docker 演练。

0686 新增 SQLite 0271。message_calls 新增可空 responses_upstream，旧记录默认 NULL，继续从原字段解释。Responses 转 Chat 的新回执以独立字段保存真实出站，并校验 HTTP 入口和不可变约束。用户用量视图优先读取这个出站字段，入站仍从原字段判断。仅设置了新字段的回执将该端点纳入账务指纹。请求幂等摘要仍依据 Responses 入口计算。[升级脚本](../migrations/0271_responses_chat.sql) · [结算指纹](../src/personal_keys/gateway/settlement.rs)

从 0270 升级的历史回执契约已补。回退前应停写，分别清点同步桥接中已结算及缺少用量的待核回执，对账钱包、平台额度和恢复点之后的流水。回退使用同一时点的数据库备份、服务版本与外置密钥。用户旧库和账号管理包继续独立迁移，两类导入与实际恢复待验收。

0685 新增 SQLite 0270。由 0269 升级时逐行保留旧回执的 chat_platform，允许普通 Responses HTTP 记录实际账号平台。chat_upstream 非空继续标识 Chat 入站。新增回执仍须与账号平台一致，写入后平台不可变。账务指纹与平台额度沿用原结算逻辑。已补旧约束拒绝、升级后允许的记录，以及平台不符和 WS 记录的拒绝契约。[迁移](../migrations/0270_responses_platform.sql) · [升级契约](../tests/session_upgrade.rs)

回退至 0269 前停写，按账号核对待结算及已扣款的第三方 Responses、平台额度、钱包和备份后的流水。恢复同一时点的数据库、程序与外置密钥。平台用户和账号管理备份仍分别导入，真实旧库升级、导入重跑及恢复待 Docker 演练。

0684 新增 SQLite 0269，仅追加 responses_text_price_models 的型号拼写与不可变价格版本。旧回执、用户、账号与钱包均沿用原记录。MiniMax 的大小写拼写保存相同费率身份，Kimi K3 与 k3 共用计价版本，k3-256k 保留自己的上限。账号管理包中的 account_mode、api_protocol、base_url、model_mapping 和配额窗口由 Rust 直接读取。平台用户旧库继续走独立导入路径。[升级脚本](../migrations/0269_cn_text_models.sql) · [0268 源库升级契约](../tests/session_upgrade.rs)

回退前停写并核对 0269 新型号的在途、待结算和已扣款回执，以及 403/429 产生的限流或停调。旧程序可能无法解释新型号回执，恢复 0268 须使用同一时点的数据库、程序与外置密钥，并单独核对备份后的流水。升级、导入和恢复仍待全量 Docker 演练。

0683 沿用 SQLite 0268。Coding Plan 继续按供应商前缀读取旧账号 extra 的 5h、weekly、monthly 用量、重置时间和 usage_updated_at。新的探测成功后，缺席窗口的数值和重置时间写为 null。失败保留全部旧窗口。在旧库和账号管理包中分别核对用户、账号归属及同一账号的快照；不可将套餐用量计为用户钱包金额。持久化入口（旧路径 `src/accounts/cn_balance.rs`） · 窗口字段（旧路径 `src/accounts/cn_balance/quota.rs`）

回退前停周期任务和手动刷新，记录探测更新时间、窗口与调度暂停原因。恢复同一时点的数据库和外置密钥时，需核对备份时点后新增的调用流水。没有本阶段 DDL，旧库导入、账号包重跑、余额与配额对账及回退仍待演练。

0682 沿用 SQLite 0268。原账号管理包的余额字段保存在账号加密 extra 内，读取时校验金额、币种、时间与嵌套结构。平台用户记录与上游账号包继续分别导入。启用出站白名单的实例应核对实际供应商主机，默认含 api.moonshot.cn，DeepSeek 官方 api.deepseek.com 需显式配置。快照字段（旧路径 `src/accounts/cn_balance/snapshot.rs`） · [地址策略](../src/gemini_config/upstream.rs)

回退前停止余额巡检，核对带 cn_balance_low 原因的临时停调及到期时间。本阶段仅更新上游账号状态和快照，用户钱包沿用原流水。整库恢复使用同一时点的数据库、程序和外置密钥。旧包导入、对账与恢复尚待 Docker 演练。

0681 新增 SQLite 0268。现存 Chat 回执逐行复制原出站端点和平台，新回执可记入 Messages 端点。新增 5 分钟、1 小时缓存写入原始计数，历史默认均为 0，账务指纹在两项为零时继续使用旧序列化形式。新增三款 MiniMax 型号价格版本。已写 0266、0267 源库升级的回执身份契约，实际行数、耗时及金额差额待测。[升级脚本](../migrations/0268_anthropic_chat.sql) · [升级契约](../tests/session_upgrade.rs)

回退至 0267 前应停写并核对待决及已结算调用、钱包和平台额度，单独处理备份时点后产生的流水。恢复同一时点的数据库、程序版本与外置密钥。原用户记录和账号管理备份仍走独立导入流程，两类旧格式的本轮导入、对账、回退均待 Docker 演练。

0680 新增 SQLite 0267。脚本复制 0266 已有的 Chat 平台标识，保留端点、请求标识与扣款数据，对新回执校验所选账号的平台并冻结平台标识。增加四个 GLM 文本型号对应的价格版本。原用户记录与账号管理备份继续使用各自的导入流程。开启地址白名单的实例需要核对 OpenCode 账号实际出站主机；固定上游默认 upstream_hosts 列表未包含 opencode.ai。[升级脚本](../migrations/0267_chat_platforms.sql) · [地址策略](../src/gemini_config/upstream.rs) · [0266 升级契约](../tests/session_upgrade.rs)

回退到 0266 前停写，对账升级后产生的 OpenCode 回执、钱包流水及平台额度，留存一致性备份、匹配密钥和程序版本。0266 的平台约束只接受 DeepSeek，回退须恢复升级前配套备份并处理备份时点后的业务。升级耗时、恢复、两类数据导入及金额差额待 Docker 演练。

0679 新增 SQLite 0266。DeepSeek Chat 的回执增加不可修改的 chat_platform，配套登记五个文本型号的价格版本。旧回执的新列默认为 NULL，恢复时沿用既有账务归属。新回执按冻结的平台更新额度，重选账号时校验平台；升级契约包含从 0265 恢复旧的待结算回执。[迁移脚本](../migrations/0266_deepseek_chat.sql) · [恢复契约](../tests/session_upgrade.rs)

回退至 0265 前先停写、核对未决调用、实付流水及用户平台额度。恢复升级前成套数据库备份与匹配密钥，单独核对升级后新产生的账务，避免回退时丢失已扣款记录。旧平台用户和账号管理备份的导入、升级与回退演练均待全量实现后执行。

0678 沿用 SQLite 0265。Chat 入站、Responses 出站的调用使用既有回执列记录实际协议。换号时保留原请求 ID，最终费用归属于实际接受请求的账号。读取旧 YAML 的 gateway.min_output_tokens 与同名环境变量 GATEWAY_MIN_OUTPUT_TOKENS，默认值 128；转换普通 Chat 请求时作用于显式输出上限。用户和账号导入格式沿用既有契约。[配置读取](../src/gemini_config.rs) · [回执受理](../src/personal_keys/gateway/responses_ws/http/dispatch.rs)

本阶段程序回退至 0677 时，SQLite 结构一致。停写后先核对已受理请求与账务回执；恢复旧程序后，默认 Chat 桥接的请求将失去对应服务能力。升级、恢复、旧用户和账号管理备份导入等待 Docker 演练。

0677 新增 SQLite 0265，在调用回执中冻结 Chat 的出站端点，用量视图据此区分入站与出站。既有记录该列为空，保留原端点和幂等摘要。平台用户及账号管理文件沿用原有导入格式。[迁移脚本](../migrations/0265_chat_completions.sql) · [0264 升级契约](../tests/session_upgrade.rs)

升级与回退待 Docker 演练。回退到 0264 前先停写，核对升级后产生的 Chat 回执、钱包和订阅流水以及未决请求；恢复同一时点的 SQLite 备份、程序和外置密钥，避免在旧版本重复提交已结算请求。

0676 新增 SQLite 0264。新受理回执可保存规则快照和最终倍率。旧回执这两列为空，升级后按原报价恢复。个人用量继续用用户、分组、规则 ID 和 UTC 窗口起点标识。已导入的等级引用保留为源数据证据，管理员显式替换规则后按新配置计算该分组的动态等级引用。用户迁移与账号管理备份仍沿用原格式。[迁移](../migrations/0264_dynamic_rate.sql) · [上一版回执升级契约](../tests/session_upgrade.rs)

切换前停写，保存同一时点的 SQLite 一致性备份、程序版本及外置密钥。回退至 0263 前，逐笔核对备份后新增回执、钱包或订阅流水、个人优惠额度及分组修改，再恢复对应版本。升级、回退和两类旧数据导入仍待本地 Docker 演练。

0675 新增 SQLite 0263。message_calls 增加可空订阅 ID，并在受理后固定该值。既有回执沿用钱包身份，即使分组后来调整为订阅。新表 subscription_usage_charges 按回执 ID 唯一记录实际订阅费用。用量视图据此区分订阅和钱包，调度视图计算两类在途调用的占用。用户记录与账号管理文件继续使用原导入格式。[迁移](../migrations/0263_subscription_usage.sql) · [0262 升级契约](../tests/session_upgrade.rs)

切换前停写并保存一致性备份、对应程序和外部密钥。对账时逐笔核对已结算回执、日周月用量、Key 额度及钱包流水，考虑订阅窗口重置和管理员变更。已过期或被替换的原订阅可能留下已计量回执，应按原 ID 核对。回退至 0262 前清点备份后产生的订阅费用、周期重置及其他交易，恢复同一时点的库、程序与密钥并完成对账后再接流量。升级、回退和旧数据导入均待本地 Docker 演练。

0674 新增 SQLite 0262。两款 5.2 型号与 Fable 5、5.1 共用 1,048,576 的缓存列上限。升级复制四项历史缓存计数并重建原用量视图；历史回执保留原始报价和扣款身份。已静态比对 0261 的复制语句和视图定义。用户迁移输入和账号管理文件格式沿用原契约。[升级脚本](../migrations/0262_signed_messages_cache_limits.sql) · [0261 大额缓存及恢复用例](../tests/session_upgrade.rs)

切换前停写并保存一致性数据库备份、同版程序和外部密钥。回退至 0261 前核对升级后受理的 5.2 请求、未决回执和钱包流水，处理备份时点之后的业务后再恢复接流量。原地升级耗时、临时磁盘需求和回退均待副本演练。

0673 新增 SQLite 0261。迁移逐列复制已有回执的缓存读、创建、5 分钟及 1 小时计数，再重建原用量视图。Fable 5 和 5.1 的缓存列上限扩至 1,048,576，其他型号保留 200,000。用户文件与账号管理备份格式沿用原契约。[升级脚本](../migrations/0261_native_messages_cache_limits.sql) · [旧回执恢复用例](../tests/session_upgrade.rs)

切换前停写，制作 SQLite 一致性备份并保存对应外部密钥与配置；大库须在副本上实测列迁移耗时及空间。若回退到 0260，先核对升级后所有已受理及已结算的 Fable 请求、钱包和账号用量，恢复同一时点的升级前库与程序，对账并处理备份后产生的业务再接流量。迁移、回退和耗时均待演练。

0672 继续使用 SQLite 0260。Fable 5.1 生效的推理倍率在报价时计入单价，已计量回执按持久化报价结算。旧报价不回填。已有分组和渠道中的 null 或省略字段继承默认倍率，显式空对象关闭基础价的推理加价。旧用户及账号备份格式沿用既有契约。

回退至 0671 前清点使用该计价名的活动渠道和分组，留存配置、在途回执及余额流水。旧程序可读取已保存的报价，重新受理 Fable 5.1 相关请求时可能改选基线报价或无法报价。升级、回退及实际费用对账安排在全量 Docker 验收。[报价与恢复契约](../src/personal_keys/gateway/tariff/group_tests.rs)

0671 沿用 SQLite 0260 的报价快照。新受理的请求可以使用 DeepSeek 时段费率，历史回执的费用及恢复依据来自原快照。回退至 0670 前，记录启用 requested 或 response_model 的受影响渠道，在停写窗口对账余额、流水、在途请求及两份报价。旧程序可读取已有报价，切回后新请求的型号选价会变化。用户记录及账号文件沿用既有格式。迁移与回退演练待 Docker 验收。

0670 新增 SQLite 0260。message_calls.response_price_quote 保存实际采用的回包报价，对应型号取自该行的 response_model。只有未冲突且带原报价的计量回执可以保存采用报价。原预留报价继续保留，历史行的新列为空。恢复逻辑可继续使用原报价处理升级前在途的请求。用量历史视图与费用分项现在优先读取采用报价。[升级脚本](../migrations/0260_response_price_quote.sql) · [0259 历史回执契约](../tests/session_upgrade.rs)

回退至 0259 时先停写，清点已启用 response_model 的渠道，核对升级后的余额、流水、在途回执及两个报价。旧程序无法按新报价恢复扣款。保存当前库的一致性备份与外部密钥，在维护窗口恢复升级前同一时点的库、密钥、渠道配置与程序，再对账升级后的业务。用户和账号管理文件沿用原导入格式。尚未执行切换或回退演练。

0669 新增 SQLite 0259。对已有回执，response_model_conflict 为 NULL，恢复时仍读取原 response_model。对新计量的回执，metered_response_model 用于校验计量型号，response_model 用于管理员审计。冲突与型号差异分别写入 response_model_conflict 和 response_model_mismatch。用户记录与账号管理文件沿用原导入格式。[迁移脚本](../migrations/0259_response_model_observation.sql) · [升级契约](../tests/session_upgrade.rs)

回退到 0258 前须停写，保存当前库的一致性备份和配套外部密钥，逐笔核对升级后的余额、扣款和在途回执。恢复升级前同一时点的库与密钥，用对应程序启动。升级后的审计型号可能与计量型号不同，直接删列会丢失此区别。升级、回退及对账演练均待 Docker 验收。

0668 沿用 SQLite 0258。渠道表继续保存原 billing_model_source、restrict_models、model_mapping 和 model_pricing 字段。活动渠道首次可在已接入的原生文本调度路径使用 upstream；已结算及在途回执使用受理时写入的报价。用户记录和账号管理文件沿用现有导入格式。

若需回退到 0667，先停写并清点采用 upstream 的活动渠道，备份数据库、密钥及渠道配置，核对在途与已结算回执。旧版本的选号逻辑不支持此来源；切换前在维护窗口恢复变更前的渠道配置，或将受影响渠道停用并核对其分组调度影响。回退演练待全量重构后执行。[渠道读取](../src/model_channels/repo.rs)

0667 新增 SQLite 0258。新受理的 Responses 请求以 responses_catalog_quote 保存客户目录报价，使用独立出站目录价时一并保存 responses_account_catalog_quote。配置报价沿用 group_text_quote。两个新字段均可为空，原回执继续使用既有版本及扣款指纹。新增触发器保护已保存的报价。[迁移脚本](../migrations/0258_responses_catalog_quotes.sql) · [上一版本升级及重复恢复契约](../tests/session_upgrade.rs)

回退至 0257 前先停写，保存当前数据库及 WAL 一致性备份、相应外部密钥和实例价格文件。按升级前停写时点一起恢复旧库和密钥，将升级后新增的回执、扣款与余额逐项对账后再切换。旧用户与账号管理导入格式沿用原契约。升级和回退演练待全量实现后执行。

0666 新增 SQLite 0257。升级时逐字复制旧 haiku_text_quote，给无分组 Haiku 请求提供相同的报价存储，并新增 haiku_account_catalog_quote 保存出站目录价。两个字段在受理后均受不可改写触发器保护。升级前已计量的回执沿用自己的报价及幂等指纹。新旧回执均由现有恢复流程结算。旧用户、用户 Key、账号管理文件的格式本轮沿用原契约。[迁移脚本](../migrations/0257_haiku_catalog_quote.sql) · [升级与恢复用例](../tests/session_upgrade.rs)

切换演练时须记录在途回执、钱包余额、流水条数、用户费用和账号成本，再逐项对账。若需回退 0256，停写并备份 SQLite、外部密钥及实例价格文件，保留新写入的账目以便对账。恢复同一时点的 0256 数据库备份、配置和对应程序后再接流量。恢复旧备份会回到备份时的余额和账单，备份后的业务需要另行核对。尚未执行升级或回退演练。

0665 沿用 SQLite 0256。迁移已有价格配置时，将旧缓存 model_pricing.json 复制至 EasyApi 的 pricing.data_dir，挂载旧实例使用的 fallback_file、override_file，并保留其 remote_url、hash_url、检查周期、代理和价格主机配置。路径按容器内文件系统解析，运行时会更新目标缓存及旁边的 model_pricing.sha256。备份时保留原始配置文件和价格层；合并后的价格仅在内存发布。回退 0664 后，渠道编辑器重新使用程序内的离线目录，已保存的渠道价格继续来自 SQLite。

当前覆盖实例目录的型号列表与默认价预填。钱包、历史账单与回执的费率兼容仍待独立接入和对账。用户和账号管理导入格式本轮没有变动。[价格加载实现](../src/model_channels/catalog/runtime.rs)

0664 的默认报价查询只读，沿用 SQLite 0256。没有新增数据库升级，也没有触及用户记录、上游账号和凭据导入器。管理员保存表单后，自动填充的单价按现有渠道配置持久化。回退 0663 会失去本次的默认价读取入口，已保存的价格按原有规则保留。旧实例若启用远端目录或价格覆盖文件，默认价仍需在切换前按其实际来源对账。迁移演练待全量实现后执行。

0663 沿用 SQLite 0256 和现有报价快照格式。已受理的旧请求仍可从快照结算。新版本可为没有全局基础价的显式 Token 别名卡受理请求。回退至 0662 后，这类新请求可能收到计费错误；在途扣款及重启后的对账仍需在 Docker 验证。用户记录、账号管理导入格式沿用原版本。

原渠道页本轮读取固定离线目录。旧实例使用的远端镜像或自定义价格文件尚未迁入；此类实例的型号列表及价格差异须在切换前单独对账。固定目录投影与上游 Git 对象逐对核对一致。[离线型号清单](../src/model_channels/catalog.tsv)

0662 沿用 SQLite 0256，复用渠道 JSON 的 billing_model_source 和原回执中的请求名、出站名、费率版本、报价快照。旧回执按原数据结算。新 WS 首回合遇到无分组转发的复合路由时，requested_model 按固定上游记录为路由目标，历史数据保留写入时的名称。用户和账号导入文件格式沿用原版本。

回退到 0661 前先用当前版本处理在途回执，记录已启用并绑定分组的 requested 渠道及其报价，再在停写窗口恢复经核对的渠道配置。旧服务只支持 channel_mapped 活动绑定；仅替换二进制会改变新调用的准入与计费。回退演练、重启恢复和实际流水对账待 Docker 验收。

0661 的 [SQLite 0256 迁移](../migrations/0256_haiku_text_quote.sql) 将 Haiku 报价字段推广到独立分组。升级将原 haiku_channel_quote 逐字复制到 haiku_text_quote，允许有分组且无渠道的已接入调用存入报价，继续禁止事后改写。已有报价沿用原幂等指纹算法；此前的目录回执仍为空。用量视图可区分 Haiku 文本请求应用的图片、视频与按次价格卡。用户及账号管理导入格式沿用原契约。

升级需要删除旧列并重建用量视图。切换前停止写入并保存一致数据库和对应密钥，为 SQLite 重写表及 WAL 留出空间。回退前使用当前版本处理在途回执、核对计费流水、保存升级后新增记录，再按对账后的兼容备份恢复 0255 及旧配置。0255 升级、两次开库恢复及账目对照待本地 Docker 实测。

0660 新增 [SQLite 0255](../migrations/0255_haiku_channel_quote.sql)。message_calls 的可空字段 haiku_channel_quote 保存受理时的 Haiku 渠道客户价，写入后禁止更改。新视图可识别按次回执，历史 0254 记录无需回填。对有报价的新回执，恢复会核对实收并将报价计入幂等指纹。平台用户及上游账号导入格式沿用既有契约。

回退前暂停相关流量，使用当前版本结清在途回执，核对用户余额、扣款流水与账号统计。保存升级后新增的账目，再按一致备份恢复旧服务所需的数据库和配套密钥。旧版无法按新快照恢复，重新开放渠道前须恢复旧版支持的配置。尚待本地 Docker 验证 0254 升级、重复开库、断点恢复和切换对账。

0659 沿用 [SQLite 0254](../migrations/0254_channel_mapped_model.sql)。新受理的 Anthropic Messages 可在现有回执中保存渠道中间型号，扣款和历史查询仍按来源分组归属，账号记录实际提供服务的账号。计数请求无需回填。平台用户与上游账号沿用原导入格式，本轮未执行数据迁移。

回退前暂停使用 Anthropic 渠道映射的流量，在当前版本结清在途请求并核对余额、回执及账号用量。保存渠道配置和一致备份；恢复旧服务前把渠道改回旧服务支持的配置。切换与恢复仍待 Docker 验收。

0658 的 [SQLite 0254 迁移](../migrations/0254_channel_mapped_model.sql) 为 message_calls 新增可空的 channel_mapped_model。已准入的中间型号禁止改写。0253 回执升级后该列为空；历史展示可从已有请求名和出站名生成两段映射链，旧记录没有足够信息恢复中间步骤。新回执的中间型号进入扣款幂等指纹，既有回执沿用原计算方式。平台用户和账号管理的导入格式沿用既有契约。

切换前保存一致数据库及配套密钥。回退前停止受影响渠道的准入，用当前版本处理在途请求并核对同期流水和模型映射。旧版网关无法执行新增的渠道转发语义，须先恢复旧版支持的渠道配置和配套备份，再开放对应流量。0253 升级、重复开库和切换后的数据对账待本地 Docker 实测。

0657 沿用 SQLite 0253。限制开关、分组绑定、平台和模型价列表均读取原有渠道配置，无需回填或重算历史流水。旧版可读这些字段，但不会在网关执行本轮放开的限制。需要回退且已有渠道依赖此限制时，先停止受影响分组的流量并保存渠道配置；恢复具备等价限制的服务后再开放流量。用户及账号数据导入契约沿用原格式。本轮未执行实际切换或数据迁移。

0656 新增 [SQLite 0253](../migrations/0253_account_stats_quote.sql)。message_calls 的 account_stats_quote 保存选定账号的统计报价。匹配规则时在准入事务写入，写入后禁止修改；回执中原有的客户或目录来源继续作为零价回退依据。0252 的旧回执升级后该列为空，历史流水沿用已有价格与幂等指纹。用户及账号导入格式沿用原契约。

升级前保存一致数据库和配套密钥。升级后分别核对未命中规则的旧账、使用规则的新账、用户扣款和账号额度。旧程序读不到新报价，回退前应停止准入并使用当前版本处理在途回执，保全升级后账目及渠道修改，再按已对账的备份恢复旧库和密钥。0252 升级及重复开库契约已补充；真实升级、恢复和迁移对账待 Docker 验收。

0655 沿用 SQLite 0252，在原 group_text_quote 字段保存动态 Token 区间及目录回退价。新版本可读取旧平坦价与按次价回执。关闭分组长上下文时仅保存固定首档，沿用平坦价格式。平台用户、用户 Key 及上游账号导入格式沿用既有契约。

旧程序无法读取动态 token_intervals 回执。回退须先停止准入，用当前版本处理在途回执并对账，保存本轮新增流水与统计。保留升级前的一致数据库和对应密钥，以便恢复旧版所需的历史数据格式。升级、回退及旧数据导入仍待本地 Docker 验收。

0654 的 [SQLite 0252 迁移](../migrations/0252_channel_billing.sql) 给请求回执增加渠道 ID、账号统计价格来源、上游目录版本和账号成本。四个新字段对旧回执均为空。旧流水、计费版本和幂等指纹沿用原值。新请求在准入时锁定渠道身份与成本策略；账号成本在结算事务内和扣费、计量状态一并提交。历史渠道 ID 可在删除渠道后继续读取。

升级前保留一致数据库备份和配套密钥。核对 0251 在途回执及旧历史，升级后分别核对用户实际扣款、账号成本、账号倍率与额度。旧程序不能恢复启用渠道计费的新回执。回退前保全并对账升级后流水和渠道变更，再恢复升级前的库与密钥。旧平台用户和账号包的导入入口沿用原格式。升级与回退尚待实测。

0653 的 [SQLite 0251 迁移](../migrations/0251_model_channels.sql) 新增模型渠道表及分组绑定表。0250 的已有分组升级后没有自动分配渠道。新建渠道和原有支付渠道分别存储。本轮未导入旧库的渠道配置，也未执行平台用户与上游账号迁移。渠道价以十进制写入；账号统计卡与主价格卡按各自旧表列的精度保存。

升级前保存一致数据库备份和对应密钥。升级后核对原分组数量及 ID，检查首次启用的渠道与分组归属。回退前保全升级后写入的渠道、绑定以及同期用户和账单数据，再恢复升级前的配套备份。已编译从 0250 升级、重复开库的契约；恢复及数据对账待 Docker 验收。

0652 的 [SQLite 0250 迁移](../migrations/0250_responses_reasoning_levels.sql) 扩展原生回执的请求及实际推理强度取值，逐行复制旧值，再删除旧列。准入后这两个字段禁止改写。native_usage_history 依据价格快照显示 token 或 per_request 模式。0249 的 Token 快照和早期空快照仍可读取，升级无需重算历史金额。平台用户、用户 Key 和上游账号继续使用各自的原导入入口。

升级前留存一致数据库备份与配套密钥。0250 的删列会重写回执表，大库写锁与磁盘峰值待测。升级后按请求 ID 对账旧强度、价格快照、按次档位、用量明细及钱包流水。旧二进制无法处理按次快照和新增强度；回退前核清并保全备份后新增的账单与凭据更新，再恢复升级前备份及密钥。0249 升级、重复开库与回退演练尚待 Docker 验收。

0651 的 [SQLite 0249 迁移](../migrations/0249_responses_group_quote.sql) 在 message_calls 增加可空的 group_text_quote，保存分组文本价格快照。旧回执的快照为空，沿用既有费率和扣费指纹。新字段从准入起禁止更新。新分组价回执的扣费指纹覆盖快照、缓存读写、等级、计费模型及目录版本。旧用户、用户 Key、上游账号沿用各自的导入入口。

从 0248 升级前保存一致的数据库备份与配套密钥。按请求 ID 对照在途回执、用户及管理员用量分项、实收和钱包流水，特别核对改价前已计量的请求与改价后的首单。旧程序按目录复算，回退前需核清升级后产生的回执与流水，再恢复配套备份和密钥。空库、0248 升级、恢复及大库升级锁耗时待 Docker 验收。

0650 的 [SQLite 0248 迁移](../migrations/0248_responses_cache_writes.sql) 给 message_calls 增加三个默认零的写入计数，更新 native_usage_history 的缓存写入总量，并锁定已计量回执的三个值。0247 及更早的回执继续使用旧指纹。新回执发生缓存写入时，把写入总量及两个期限值纳入扣费指纹。用户记录、用户 Key 和上游账号的源数据导入格式沿用原入口。

升级前保存一致备份和匹配密钥。新增 CHECK 时 SQLite 需要核验存量行，大库写锁持续时间待测。升级后按请求 ID 核对未缓存输入、缓存读写、两个期限、费用及钱包流水，并核对原历史回执的零默认和报表合计。旧二进制无法复算含写缓存的回执；回退前核清备份后的扣费、在途回执与凭据更新，再恢复匹配的备份。数据库升级与回退演练待 Docker 验收。

0649 的 [SQLite 0247 迁移](../migrations/0247_responses_ultrafast.sql) 向 0246 的费率目录追加 16 对模型与版本，涵盖普通、长上下文、活动价和别名；新建约束触发器要求活动费率回执记录 ultrafast 等级。历史行继续使用原版本。用户记录和上游账号包的旧格式沿用已记录的迁移流程。

升级前留存一致备份与配套密钥。切换时按请求 ID 核对费率版本、实际出站模型、服务等级、三项 token、费用及钱包流水。特别核对活动结束前收到而在结束后完成的请求，以及中断后恢复的扣费。回退 0246 须先对账并保全备份后的新增账单和凭据变更，再恢复匹配版本的数据库与密钥。升级与回退演练待 Docker 验收。

0648 的 [SQLite 0246 迁移](../migrations/0246_responses_long_context.sql) 向 0245 的费率目录追加五款模型各两种计价版本，共十行。旧回执继续使用原版本。新回执的版本同时标识准入时的有效长上下文开关，因此恢复在途扣费及重看历史账单时可以复现当时的价格。

0245 升级前保存一致备份及匹配密钥。切换后按请求 ID 对账新费率版本、未缓存输入、缓存读取、输出、收费金额与钱包流水。回退到 0245 前应核清新增版本的请求及备份后的写入，用升级前备份和密钥恢复。升级、回退与恢复后的扣费对账均待 Docker 演练。

0647 的 [SQLite 0245 迁移](../migrations/0245_responses_text_catalog.sql) 扩展 message_calls 的独立计费模型，复制旧 billing_model 和 price_version，保留未版本化 mini 回执的 NULL 值。新目录包含 25 个模型与费率版本组合。新写入的 Responses 回执须匹配目录，原回执的计费身份继续锁定。

0244 升级前应保留一致的 SQLite 备份及对应密钥。回填、检查和删除旧列会扫描或重写账单表，迁移期间需要写锁及数据库和 WAL 的额外磁盘空间。大库升级时间与空间峰值待测。切换前后按请求 ID 核对出站模型、计费模型、费率版本、余额及钱包流水。旧程序不能处理新增费率，回退须恢复升级前备份和匹配密钥，并对账升级后新增的扣费、凭据轮换及未结请求。源平台用户和账号包继续沿用原导入格式。

0646 沿用 SQLite 0244，读取账号包中的 model_mapping、model_forwarding、compact_model_mapping 和透传设置。普通 OAuth 调用沿用既有的请求回执、费率版本与账号加密凭据。切换前后按请求 ID 核对账号、请求模型、出站模型、压缩计费模型及实际钱包流水。遇到发送结果不确定的回执，应先对账再决定是否重新提交。回退旧程序后普通非透传 OAuth 母账号退出这条选号路径，已发生的轮换或计费仍需保留。源用户、用户 Key 和上游账号数据格式没有新增迁移步骤；恢复与余额对账待 Docker 演练。

0645 新增 SQLite 0244，给 panel_settings 增加可空文本列 openai_oauth_scheduling_rate_multiplier。源库只读采集保留文本，缺行映射为 SQL NULL，空字符串保留清空语义。切换时需核对旧值、管理页回显和低倍率开关；默认参考值为 1，显式清空或无法解析时使用 OAuth 账号账单倍率参与排序。数据库升级、空库导入及重复迁移留待 Docker 验收。回退旧二进制时使用升级前备份和对应密钥，并对账备份之后的凭据、余额和流水。

0644 沿用 SQLite 0243。运行时续期会更新加密凭据，已过期且没有刷新令牌或供应商拒绝认证的账号可能出现永久错误或临时停调。旧用户记录与账号包格式继续沿用原导入入口。回退程序时核对每个受影响账号的最新有效凭据和调度状态，供应商端已经完成的轮换无法通过恢复旧库撤销。实际切换、刷新中断和恢复对账待演练。

0643 沿用 SQLite 0243。Codex 会话入口写入目标库的上游账号、加密凭据、组绑定和账号变更记录。只有调用方传入幂等键时才创建加密回执。受限调用的回执按管理密钥与策略隔离。来源为显式提交的会话文本；旧平台用户库、用户 API Key 和原账号包各自沿用已有迁移入口。原始 sessionToken 只记录是否出现。

切换前应留存匹配密钥的数据库备份。按批次结果中的索引和账号 ID 对账创建数、更新数、跳过数与失败数，并核对账号分组、代理、到期设置及受限操作的可见范围。单项回滚应保留原凭据和绑定。恢复旧备份会丢失备份之后提交的更新，须核对供应商端最近有效的凭据及已执行的隐私设置。大批量导入的锁等待、回执重放、断电恢复和切换回退均待 Docker 演练。

0642 沿用 SQLite 0243。浏览器授权的会话 ID、state、PKCE 校验串和授权时的代理地址仅在当前实例内存保存，重启或回退后需要重新生成授权链接。独立交换只向已授权调用方返回结果。直接建号将新凭据按现有账号密钥加密，账号和组绑定同事务写入，提交后尝试确认隐私设置。

切换前后需对账已通过授权码新建的账号、显式或默认组绑定及管理员重新授权产生的凭据变更。备份只能恢复已提交的本地数据，供应商已消费的授权码不能回退。若在远端兑换成功后、本地交付前中断，应重新执行浏览器授权。旧用户和账号导入格式本轮无变更，恢复演练仍待全量重构后的 Docker 测试。

0641 沿用 SQLite 0243 与现有密钥，两个创建弹窗入口均未改变旧账号包和平台用户导入格式。调用方提交的刷新令牌仅用于本次交换，该操作不写入账号库。新建 PAT 账号沿用加密凭据信封、定点倍率与账号分组表。信封记录校验后的身份、身份来源、UTC 导入时间及原版使用的令牌 SHA-256 指纹。普通页面响应返回账号详情，显式导出仍走原有二次验证。

回退程序前需核对本轮创建的账号、组绑定和隐私状态。恢复旧备份时归档备份以后创建的账号及其关联，恢复后用匹配密钥对账。独立交换已在供应商侧发生的轮换需使用调用方收到的最新令牌或重新授权。本轮未执行数据迁移或回退演练。

0640 沿用 SQLite 0243、已有账号加密信封及刷新租约表，账号包和平台用户导入格式沿用原接口。本轮刷新后首次写入可能改变凭据、套餐、账号变更记录和隐私状态。供应商没有返回新 refresh token 时保留现有值；成功校验 PAT 后清除 refresh_token、id_token、expires_at、expires_in、client_id，保留本地模型映射等设置。

恢复时应对账备份之后发生的凭据轮换。数据库备份无法恢复供应商已经撤销的令牌，须恢复最新有效凭据或重新授权。远端轮换成功至本地首次事务提交之间仍可能中断。首次提交完成后才请求可选订阅数据，期间中断仅影响后续步骤；旧租约过期后可再次操作。以上恢复路径待 Docker 演练。

0639 [SQLite 0243](../migrations/0243_codex_client_settings.sql) 新增六项 Codex 客户端设置的键值表。0242 升级后新表为空，服务按固定上游回显缺省值。新构建的候选库从同一只读 PostgreSQL 快照采集配置，对存在的设置逐字写入，逐行读回并核对总数。缺失行、空字符串、字符串形式的 JSON null 和空数组分别保留。原账号包内的账号级开关沿用已有加密字段。

已有 0242 候选库需用同一源快照重新构建才能带入旧站的六项设置。在有首尾空格的旧 App Server 布尔文本上，管理读取采用精确的 true 比较，首次成功保存设置后会写回规范文本。回退前保存设置修改及账号变更记录，用升级前备份与对应密钥恢复，再对账备份之后的写入。候选库、升级及回退的 Docker 演练均待执行。

0638 增加 [SQLite 0242](../migrations/0242_legacy_billing_probes.sql)。升级创建账号探测归档表与旧全局设置表。已有绑定、运行中的探测开关和上次扫描分钟由原表保留。从 0241 或更早候选库升级无法补出源站的历史值，需用同一只读 PostgreSQL 快照重新构建候选库并绑定备份。当前未执行实际切换。

`check-history` 和 `build-candidate` 收集未软删账号中携带三个探测字段之一的记录。每条归档按来源与账号加密，写入后解密核对内容及总行数。全局开关默认开启，缺省间隔 30 分钟，旧库显式关闭时保留关闭。普通 JSON 导入清理文件中的探测字段。来源绑定使用候选库归档，账号倍率或路线冲突返回 409 并回滚。既有成功绑定重跑保留之后的管理员编辑。回退需停止写入、保存绑定回执和备份后发生的业务变更，再恢复升级前的数据库与匹配密钥并对账。源库预检、恢复副本和回退均待本地 Docker 验证。

0637 新增 [SQLite 0241](../migrations/0241_openai_scheduling_settings.sql)。从 0240 升级时两个新字段初始为空，旧调度保留默认关闭的低倍率优先开关。迁移工具新建候选库时，逐字迁入 openai_low_upstream_rate_priority_enabled 和 openai_advanced_scheduler_enabled，并核对写入值。后者用于判断旧排序是否适用。现有 0240 候选库需从相同的只读源快照重新生成，才能带入源库原值。账号探测快照的来源绑定恢复仍待接入。

切换后，新请求可能落到不同账号。回退前停止接收请求、排空或核对连接和在途回执，并记录设置编辑、实际调用账号、账号配额与钱包变动。恢复升级前的数据库备份和匹配密钥，单独对账备份后的业务流水。尚待 Docker 验证旧库升级、候选库导入、重复打开及回退。

0636 增加 [SQLite 0240](../migrations/0240_priority_at_standard.sql)。0239 及以前的回执升级时，priority_at_standard 默认为 0。已有 priority 用量保留原费率和原幂等指纹。新回执仅在实际出站等级为 priority 且启用免费快速时记录 1，写入后不能修改。恢复已计量请求时使用回执中的收费方式。旧 PostgreSQL 分组的三个已有布尔开关沿用原分组导入逻辑。

回退前停止接收新请求，排空连接，区分 sending、metered、settled，按回执核对用户实扣、钱包流水及账号成本。旧程序无法复核按标准价向用户收费的新 priority 回执。须先用升级版本完成可恢复结算并保存差额记录，再从升级前的数据库备份与匹配密钥恢复、对账备份后的业务变更。0239 升级、备份恢复和实际数据迁移尚待本地 Docker 演练。

0635 新增 [SQLite 0238](../migrations/0238_openai_fast_policy.sql) 和 [SQLite 0239](../migrations/0239_responses_service_tier.sql)。从旧 PostgreSQL 新建候选库时，工具逐字保留 openai_fast_policy_settings、核对读回值，并区分缺失与空字符串。迁入的策略按原用户 ID 生效。已生成的候选库升级时该列为空，如需恢复旧规则，请用相同源快照重新生成候选库。旧用量没有记录服务等级，升级后保留 NULL 和原金额。新增回执在出站前保存有效等级，已计量请求恢复时采用这一等级；管理员随后修改规则只影响后续选号。

回退前停止新请求并排空流量，备份数据库和对应外部密钥，区分 sending、metered 和 settled，核对期间的规则修改、用量、钱包和账号成本。旧版本无法复核按等级计费的回执，须在升级版本完成可恢复结算并核对差额，再恢复与 0237 匹配的备份和密钥，单独对齐备份后发生的业务变更。源库导入、在途回执与回退演练均待 Docker 验收。

0634 新增 [SQLite 0237](../migrations/0237_responses_price_versions.sql)。两列可空，旧同步、流式、WS 及 Messages 回执保留原分类和计费解释。新 GPT-4.1 与 nano 回执在出站前写入费率版本，压缩专用映射造成的计费模型差异同时存入回执。原用户、账号包和密钥格式沿用旧版。已有 OpenAI 账号现在可能承接这两个模型的付费流量。升级前备份一致性数据库和对应外部密钥。回退前停接新请求，排空流量并核对 sending、metered、钱包扣款和用量事件；保留升级后发生的全部变动并完成对账，再从对应 0236 的备份和密钥恢复。旧程序无法解释新增模型的历史费用，已有新流水的实例需要另行对齐这些余额变动。空库、上版升级和回退演练留待全量 Docker 验收。

0633 沿用 SQLite 0236 和原账号包格式。本次影响已迁入 OpenAI API Key 账号收到的 Responses HTTP 请求。迁移配置可读取旧 YAML 的 gateway.force_codex_cli 或环境变量 GATEWAY_FORCE_CODEX_CLI，默认关闭。旧客户端带 max_tokens 的请求现在可进入付费流程。回退前排空请求并核对在途回执、钱包扣款及历史用量，然后切回前一服务版本并保留当前库和配套密钥。旧客户端字段、预留与扣费对账留待 Docker 演练。

0632 沿用 SQLite 0236。原账号包中的代理引用仍在导入时解析为目标代理 ID，出站时从同一数据库快照读取该代理。更改代理地址或口令后，后续请求使用新端点标签。启用前核对从旧账号迁入的 base_url、部署固定源或白名单，以及已绑定代理。升级后这些账号能实际承载原生 Anthropic 请求，期间可能产生用量及扣费；回退前停止新流量、排空请求，对账在途回执、已入账用量和钱包流水，保留数据库、代理编辑和配套密钥。实际导入到调用、故障恢复和回退演练待 Docker 验收。

0631 新增 [SQLite 0236](../migrations/0236_legacy_account_deletions.sql)。新候选库从 PostgreSQL 记录每个软删除源账号的 ID 和删除时间，预检与发布分别报告 linked_rows.soft_deleted_accounts。绑定这些账号返回 MIGRATION_SOURCE_ACCOUNT_DELETED，已停调但存活的账号继续采用其原调度状态。已生成候选库直接升级后没有历史删除数据，有效的来源删除校验需要使用对应源快照重新生成候选库。回退前排空导入、备份库与配套密钥，对账升级后的绑定和拒绝记录，再恢复匹配的 0235 备份。回退后的旧程序不会核验此删除归档。Docker 切换及回退待验收。

0630 新增 [SQLite 0235](../migrations/0235_legacy_ollama_usage.sql)。升级已有 SQLite 实例会创建空归档表。需要恢复旧系统账号级 Ollama 用量时，使用原 PostgreSQL 一致性快照和匹配原会话密文的 TOTP_ENCRYPTION_KEY 运行 check-history、build-candidate，再对新候选库执行账号绑定。既有候选库单纯升级或重放旧绑定回执无法补出这些数据。密钥单独配置；没有会话密文的记录无需该密钥。预检报告的 linked_rows.ollama_account_usage 记录含受管字段且未删除的源账号数，候选库校验相同行数并逐条读回。平台、API Key 或实际代理不匹配、会话不可验证、同组已有独立成员或迁移后受管值出现冲突时中止。已停调账号继续采用源库调度状态。回退前停止写入并排空刷新，备份数据库及匹配的外部密钥，核对新增绑定、代理、活动与快照，再恢复对应 0234 的一致性备份。真实切换及恢复演练仍未执行。

0629 新增 [SQLite 0234](../migrations/0234_ollama_cloud_usage_schedule.sql)。已建立分组索引的账号进入待处理队列，原会话、快照和开关保留。失败模型调用的活动每 10 秒分批提交，强制终止进程可能丢失尚未提交的活动，影响下次自动刷新时间。回退前停流量、排空活动队列和进行中的刷新、备份数据库及配套密钥，核对期间活动时间与组快照，再恢复对应的 0233 备份。升级与回退演练待全量验收。

0628 沿用 SQLite 0233。手动刷新沿用原账号记录内的 ollama_cloud_usage_snapshot，按组事务更新快照、更新时间与周用量投影。第一次成功观测写入抓取时间；后续失败保留上次数据与抓取时间，另记尝试时间和失败原因。回退前停写并核对期间的组快照、会话更换和开关，恢复相同时间点的库与匹配密钥。旧系统会话、快照迁入及 Docker 回退演练仍待验收。

0627 新增 [SQLite 0233](../migrations/0233_ollama_cloud_usage_groups.sql)。启动时分批读取存量加密记录，只向缺失的用途索引写入分组 HMAC 或空串。不可解密的记录保留待处理；会话保存使用独立部署配置 TOTP_ENCRYPTION_KEY，沿用固定版 AES-256-GCM 与 Base64 格式。普通账号包导入过滤会话、开关及快照，数据库升级和旧系统受控迁移分别验收。此次未演练旧会话迁移或切换。回退前停写，保存数据库及配套密钥，核对升级期间组成员、会话替换、删除和开关变更，再恢复对应 0232 备份。

0626 新增 SQLite 0232。旧库预检按固定配置名收集 ollama_cloud_usage_settings，候选库按相同顺序读取加密帧，保留缺失、空串和配置原文。目标已有值触发冲突，已写行数与原文纳入对账。升级 0231 后新表初始为空，原 OpenCode 设置保留。回退前停写、对账两个供应商的设置和期间的账号快照，保留数据库与密钥，再恢复配套的 0231 备份。本次迁移覆盖全局设置，Ollama 的账号会话与快照仍待单独验证。

0625 新增 SQLite 0231，保存后台扫描租约，以及账号是否需要重新建立调度索引、最近观测与最早重试时间。已存在的分组索引进入待处理队列，升级本身不改变原凭据、开关、快照或账号状态。已有实例启用全局及账号开关时，新服务启动即可按原配置发起刷新。回退前排空刷新，保存数据库及匹配密钥，核对升级后的组快照和开关，再恢复至对应的 0230 备份。实际升级、并发进程、恢复和对账留待 Docker 验收。

0624 沿用 SQLite 0230。手动刷新会更新组成员加密记录内的 opencode_go_usage_snapshot 和账号更新时间，保留各成员的其他字段。原账号包格式和全局刷新设置不变。回退前停止刷新、保存库与密钥、对账同组账号的快照及后续编辑。真实环境的刷新、回退与对账待验收。

0623 新增 SQLite 0230。分组索引只保存部署密钥生成的 HMAC。旧库重开时每批最多处理 8 条待投影账号，仅读现有加密凭据并回填索引，不改变账号原文、修改时间或开关。损坏的旧凭据保留待处理标记，后续打开可重试，账号本身仍需从备份修复。新建、复制、导入及更换凭据均在原事务内维护索引。恢复 0229 前应停写、保存数据库及配套密钥、核对组开关与账号变更，再恢复同一时间点的备份。实际升级、恢复与对账留待 Docker 验收。

0622 新增 SQLite 0229，opencode_go_usage_settings 表初始为空，首次读取使用关闭、15 分钟、1 分钟。旧库预检和候选库安装采用同一设置名和帧顺序，分别处理缺失、空串和原始文本，按原文对账，遇到目标冲突终止写入。回退前排空写入，保存升级前 0228 的一致性备份及配套密钥，对账升级后的设置及其他业务变更。恢复旧备份会丢失其后的写入，需单独留存并核对恢复点之后的变更。真实导入、重跑、恢复及对账均未测。

0621 沿用 SQLite 0228。从已有账号包的 account_mode、api_protocol、protocol_rules、api_base_urls 及模型映射读取出站配置。缺失规则、显式空规则表有不同语义。部署迁移时核对 URL 白名单是否包含实际使用的 OpenCode 主机。回退后核对管理员连接测试引起的账号状态恢复。尚未在 Docker 执行旧包导入。

0620 沿用 SQLite 0228。Antigravity 静态账号读取旧包中的 base_url、api_key、model_mapping 以及已有请求头设置。Claude 测试在构造请求时附加路径，原记录无需回填。回退前核对曾因 403 停调或测试成功而恢复的账号。实际导入与回退尚待验收。

0619 继续使用 SQLite 0228。Bedrock 的区域、模型映射及签名凭据沿用旧账号包字段。回退服务前保存数据库及对应密钥，核对测试期间的账号编辑和状态恢复记录。旧库导入、重跑及恢复对账待全量验收。

0618 沿用 SQLite 0228。直连读取既有 api_key、base_url、模型映射、代理、认证方案及请求头覆写。Anthropic Vertex 读取原加密服务账号 JSON、项目和区域，临时访问令牌只保存在进程内。管理员测试收到 403 时可令账号进入错误状态并关闭调度。回退前保存数据库及配套密钥，核对测试后产生的账号状态和调度开关。成功恢复错误状态后仍须按原调度意图核对开关。旧库导入、恢复、前后对账均未测。

0617 沿用 SQLite 0228。Vertex 读取现有加密账号中的 auth_mode、api_key、service_account_json 或 service_account，保留原项目、区域、精确模型映射和代理关联。固定上游普通账号包校验只接受 oauth、setup-token、apikey、upstream；service_account 的既有迁移路径要求绑定迁移来源。此次没有更改普通包校验。运行时换取的短期令牌仅存进程内，重启后重新获取。回退前保存库及配套密钥，核对编辑器已轮换的 API Key、更新后的区域、模型映射和账号状态。实际导入、重跑、备份恢复和对账未测。

0616 沿用 SQLite 0228 和既有账号包结构。读取旧凭据中的 access_token、refresh_token、expires_at、project_id 与自动发现设置。成功刷新会更新现有加密凭据和标签。回退前备份当前库及配套密钥，核对供应商是否已轮换刷新令牌，恢复旧备份可能恢复到已失效的令牌。实际导入、备份恢复和对账均待全量验收。

0615 沿用 SQLite 0228。TypeSafe 账号使用旧包中的 api_key、base_url 和代理绑定。部署启用上游主机白名单时须迁移实例实际配置；固定上游与当前默认名单均未列入 api.typesafe.ai。管理员预览由 HTTP 响应流传输；账号错误信息仅写入本地状态描述。回退后仍应核对测试产生的鉴权停调与恢复记录。实际导入、重跑和恢复对账待全量验收。

0614 沿用 SQLite 0228 和原账号包格式。Gemini API Key 从既有 credentials 读取凭据、base_url、模型映射及绑定代理，直接对旧字段求值。synthetic_ui_test 仅接受布尔 true；字符串和缺失标记按普通账号处理。测试成功可清除可恢复运行状态，降级后这些写入仍有效。旧包实际导入、恢复与前后对账待 Docker 验收。

0613 沿用 SQLite 0228。账号包中的 openai_image_size_tiers 继续存放在账号 extra。缺失、无有效值及三档全选按不限尺寸读取，无需回填。降级后较旧服务对该字段的展示与编辑能力有限，回退前保留账号包与数据库一致性备份。管理员测试产生的预览仅随当前 SSE 响应传输。备份恢复、导入重跑和对账待全量 Docker 验收。

0612 沿用 SQLite 0228 和既有导入格式。普通文本测试读取旧账号包中的模型映射、base_url、代理、协议覆盖和已记录的 Responses 支持标志，无需回填。测试成功可清除账号的既有可恢复状态；401 可停调，429 可写入限流截止时间。回退服务后仍需保留并核对这些运行状态。Docker 导入、恢复与对账均待全量重构完成后执行。

0611 沿用 SQLite 0228。连接测试将观测写入现有加密账号字段及限流时间列。平台用户和账号包沿用原导入器与格式，无需回填。回退服务后，已经写入的探测结论、401 停调和 429 限流仍会影响账号调度。需要恢复探测前状态时，按账号核对探测后的人工编辑与限流变更。实际导入、备份恢复、前后对账待 Docker 验收。

0610 新增 SQLite 0228。message_calls 记录旧式压缩的出站后缀和显式入站标记。现有回执默认无后缀，0227 写入的原生压缩标记继续保留。原用户列表、管理员列表及端点分布从对应记录取值。旧账号包中已保存的压缩模式、探测状态及压缩模型映射沿用原字段，平台用户导入格式沿用现有实现。

部署前保存 0227 一致性备份及其配套密钥。回退前排空压缩调用，对账升级后新增交易及 sending、metered 回执。恢复旧库会丢失备份时点后的写入，须先核对并处理差额。已编写 0227 升级及二次启动契约；实际备份、迁移、恢复和账务对账待 Docker 验收。

0609 新增 SQLite 0227。message_calls 增加 native_compaction_v2，默认 0。已有 0226 回执沿用原请求类型，归档用量继续读导入的原标记。native_usage_history 将新字段作为压缩筛选依据。旧用户和账号导入格式沿用现有实现。

部署前保留 0226 一致性备份和配套密钥；回退前排空请求并核对升级后新增的回执、钱包扣款及在途金额。恢复旧库会回到备份时点，有新增交易时须先对账并处理差额。已准备从 0226 迁移及重复启动契约。真实迁移与恢复仍待 Docker 验收。

0608 沿用 SQLite 0226。原账号包的 base_url 和 proxy_key 通过既有导入入口与加密存储读取，无需回填。迁移部署时需带上旧配置的 security.url_allowlist 及实际生效的环境变量。显式设置 EASYAPI_OPENAI_ORIGIN 会限制 HTTP 请求的目标源。配置未显式指定该变量时，自定义地址遵循上游主机名单。真实环境的 DNS、TLS 和远端代理解析尚待 Docker 验收。

回退到 0607 前排空在途请求，核对 sending、metered 回执与用量、钱包流水，保留 SQLite 一致性备份、配套密钥和部署配置。回退后依赖自定义主机、路径或查询参数的账号可能无法被原生 HTTP 选中，旧版读取主机名单时还依赖环境变量。

0607 沿用 SQLite 0226。旧账号包已有的代理引用继续解析为本地代理 ID；转发直接读取已加密的代理凭据。代理 HTTP 客户端和派生标签仅保存在进程内。本阶段没有用户记录、账号导入格式或数据库升级操作。新增契约通过原账号导入入口重复提交合成包，绑定分组后发起调用，并通过代理编辑入口轮换口令；尚待 Docker 实测。

回退到 0606 前排空在途请求，核对状态有冲突的 sending 回执、metered 回执、用量和钱包流水，保留一致性备份与配套密钥。回退后绑定代理的 OpenAI API Key 再次被原生 HTTP 选号排除；代理绑定、已有用量和凭据轮换继续保存在库中。旧平台用户实际迁移与备份恢复仍待验收。

0606 沿用 SQLite 0226。终帧输出与创建时间按上游尝试在内存中处理，已确认的消费使用既有回执和账务事务。无表结构、旧用户记录或账号导入格式变更。回退前排空活跃流、核对未完成回执及钱包流水，保留一致性备份和配套密钥。回退到 0605 后，新流恢复此前的终帧处理；历史用量继续按原值读取。尚待实际导入、恢复和对账演练。

0605 继续使用 SQLite 0226。同步聚合结果写入现有同步用量历史；失败且可信的终帧计数沿用现有账单，无终帧的回执保持 sending。无新增表、回填或用户与账号导入格式变更。回退前排空在途请求，核对 sending、metered、历史与钱包流水，保留 SQLite 一致性备份及对应密钥。回退到 0604 后，新同步请求不再执行本阶段的 SSE 聚合。导入及恢复演练待全量实现。

0604 沿用 SQLite 0226。Responses 流式重试使用现有 sending 回执与钱包流水；带用量的失败终帧仍归原账号结算。超时观测使用既有账号超时计数及管理策略。暂存的 SSE 帧随请求结束释放。平台用户、用户 Key、账号导入和历史用量格式沿用原方案，本阶段无需数据回填。

回退前排空正在读取上游的流，核对 sending 和 metered 回执，保存 SQLite 一致性备份及对应密钥。回退到 0603 后，新请求使用此前的流式发送行为，已有账单和已记录的账号超时状态继续生效。旧库导入、迁移对账和恢复演练待全量重构后执行。

0602–0603 继续使用 SQLite 0226。字段修正更新已有 sending 回执的费用预留；成功后原消费者、原 Key 和原回执登记实际用量。失效密文摘要保存在进程内，重启后首次遇到同一失效内容可能需要再向上游重试。原生 HTTP 流式调用从本阶段起按已保存的 openai_ttft_mode 写入已有 first_token_ms 列，历史耗时继续按原值读取。用户记录和账号导入格式沿用既有方案。

回退前排空转发并核对 sending、metered 回执，保存一致性数据库备份及配套密钥。本阶段回退二进制无需逆向修改表结构；新流量将使用旧版本的首 Token 统计和拒绝处理逻辑。导入对账、恢复演练与实际切换仍待全量验收。

0601 沿用 SQLite 0226。按模型的短时失败次数和秒级冷却保存在网关进程中，重启后重新计数。持续性账号错误、模型停调、403 固定窗口和钱包仍由已有数据库表保存。本阶段没有新增导入字段。回退到前一阶段前须排空转发并核对在途回执；已生成的账单和导入数据沿用现有格式。旧库导入、用户记录与账号管理格式对账及回退演练仍待全量重构后执行。

0600 将 SQLite 0225 升至 0226，新增 openai_forbidden_counts，以账号为主键，保存凭据标签、次数及到期秒数。历史账号从空计数开始；升级脚本只建表。新增的升级契约核对原密文、原状态、限流与停调时间，尚待运行。账号管理导入、平台用户及个人 Key 继续使用原格式。回退前排空转发，核对 sending、metered 回执，保留升级前一致性备份与配套密钥。恢复 0225 时对备份后的钱包流水、账号状态与新请求单独对账。本轮没有运行旧库迁移或恢复演练。

0599 沿用 SQLite 0225。Responses HTTP 换号在同一短事务内转移已有 sending 回执；已结算历史与原钱包流水无需回填。过载时间使用现有账号状态列，普通 529 核对 credential_tag 后写入。平台用户、个人 Key 和账号管理的旧格式沿用既有导入器。本轮未执行导入或恢复演练。

回退到 0598 前排空在途转发、核对 sending 与 metered 回执，保留一致性备份和对应密钥。已入账消费仍归实际结算账号，已写入的过载截止时间继续有效。

0598 将 SQLite 从 0224 升至 0225。`message_calls.responses_http_stream` 对旧行取 NULL；新 HTTP 同步记 0、SSE 记 1，用量视图据此区分原生 HTTP、Messages 和 WebSocket。无需回填历史钱包流水。平台用户、用户 Key 与上游账号沿用各自导入格式。本轮仅准备升级与结算恢复用例，旧库导入、升级及恢复演练均未执行。

切换前排空在途请求并核对 sending、metered 回执，保存升级前的一致性数据库备份和配套密钥。回退到 0224 时恢复该备份及密钥，核对备份后新增的请求、钱包流水与余额再恢复服务。旧版按费率推断 WebSocket，不能用旧二进制直接读取含新 HTTP 回执的库。

0597 继续使用 SQLite 0224。调度读取账号管理已导入的 pool_mode、pool_mode_retry_count、pool_mode_retry_status_codes；缺失值按原网关默认值处理。账号冷却、计费回执和钱包复用已有表，本阶段无需回填平台用户或重写上游凭据。旧网关的兼容性 400 开关可从 YAML 或环境读取。回退到 0596 前排空在途请求，保留数据库与配套密钥并核对 sending 回执；先前记录的临时停调截至时间仍生效。旧库导入及恢复演练待全量验收。

0596 沿用 SQLite 0224。换号使用现有 message_calls 回执、账号准入和钱包表，不需要回填。平台用户、个人 API Key 和账号管理导入格式沿用已有契约。本轮新增的 SSE 限制从部署配置读取。回退到 0595 前应排空在途请求并核对待对账回执，保留数据库和对应密钥；回退后该版本使用原 SSE 限制及单账号命名错误处理逻辑。数据库恢复与旧项目导入演练仍待全量重构后执行。

0595 沿用 SQLite 0224。部分流用量使用现有 message_calls、钱包扣款及用量流水；响应模型未报告时保留 NULL。原用户、API Key 和上游账号导入格式无需调整。本轮未执行迁移或恢复演练。回退至 0594 可继续识别已持久化的 metered 和 settled 回执；切换前需排空在途请求，对 sending 回执按请求及上游用量单独对账。已完成的部分用量扣费保留原账。

0594 沿用 SQLite 0224。网关复用 ops_settings 里的监控开关与高级配置，新收集的计数错误写入已有 user_error_events.is_count_tokens 列，客户端和上游状态码分别保存。Messages 成功重试用现有状态列记录，无需回填旧请求。既有平台用户、账号管理导入格式及旧错误行无需转换。未执行迁移演练。回退到 0593 时，保留库和密钥即可继续读已有历史；新增流量恢复旧版的记录和筛选行为。

0593 新增 SQLite 0224 的 ops_settings 表。候选库从只读 PostgreSQL 快照迁入监控总开关、实时开关、默认查询模式、指标采集间隔、告警运行设置、通知邮件配置、高级设置及指标阈值八个原始文本键。迁入时区分缺失和空值，按原文读回对账。目标已存在同名设置时，本表整批写入回滚。账号导入仍从加密 extra 读取已有的比例及逐窗口豁免。部署配置 ops.enabled 和 ops.cleanup.enabled 可分别由 OPS_ENABLED、OPS_CLEANUP_ENABLED 覆盖。

本轮未执行迁移演练。回退到 0223 二进制时应恢复升级前的一致性 SQLite 备份及配套密钥，并对备份时间点后的新请求、账单和配置调整单独对账。

0592 使用 SQLite 0223。Anthropic 5 小时截止时间通过 current_account_session_windows 读取原库绑定或较新的本地观测；7 天截止与用量沿用账号加密快照。WebSocket 与 Messages 产生的冷却写入既有账号状态及调度事件。无需升级库表或回填，未执行迁移演练。回退至 0591 后，已写入的冷却继续生效至原定期限，后续该类请求恢复此前的选号逻辑。

0591 新增 SQLite 0223，增加 `scheduling_threshold_settings` 表。空库及升级库以无显式记录表示默认值。原 PostgreSQL 的 `public.settings` 中键为 `account_scheduling_thresholds` 的记录进入同一只读快照和加密暂存流；候选安装时按原始文本写入并对账，缺失、空字符串和存在分别计数。账号级覆盖继续存于原加密凭据。冷却沿用秒级时间列，亚秒重置时间向上取整，避免提前恢复。

尚未运行迁移演练。回退 0589/0590 的二进制时应恢复升级前的一致性 SQLite 备份和对应密钥，旧迁移校验器会拒绝含 0223 的库。备份时间点之后的设置调整及运行数据须单独对账。

0590 沿用 SQLite 0222，通过已有 `parent_account_id`、代理绑定、加密凭据和凭据标签读取迁入的 OAuth 账号。新增读取部署项 `rate_limit.oauth_401_cooldown_minutes` 和环境变量 `RATE_LIMIT_OAUTH_401_COOLDOWN_MINUTES`，缺省或非正值使用 10 分钟。可恢复的 401 更新凭据持有者的冷却期限；永久撤销或缺少刷新凭据时写入错误状态并关闭调度。回退到 0589 后，OAuth 远程清单回到未接入状态，已写入的冷却和错误仍保留。重新授权后的恢复按账号管理流程办理。迁入数据对账和容器重启后的行为留待全量验收。

0589 沿用 SQLite 0222，普通清单直接读取已有账号优先级、最近使用时间、凭据、分组绑定及额度。部署项 `gateway.max_account_switches` 支持环境变量 `GATEWAY_MAX_ACCOUNT_SWITCHES` 覆盖。未执行数据迁移或切换。回退到 0588 后，含可调度候选的普通清单和固定失败后的普通调度恢复返回 501，无需数据回填。迁入组解绑、账号过期及额度状态的端到端对账留待 Docker 验收。

0588 使用 SQLite 0222。固定账号次序及旧账号 ID 的本地解析沿用迁入的分组配置和来源绑定，凭据与代理从授权读取快照中解析。新增缓存位于进程内，重启后重新向上游拉取。回退至 0587 后，已配置远程 API Key 的固定账号清单恢复返回 501，无需转换或恢复数据。

0587 沿用 SQLite 0222，直接读取现有组清单、账号映射及快照，无须回填。GPT‑5.1 指令模板随二进制分发，目录保留 Codex 许可证与版权声明。回退到 0586 后，清单包含未收录的 GPT 目标时可能再次返回 501。

0586 沿用 SQLite 0222。组合分组读取既有启用路由、账号归属与迁入的路由清单状态。清单不完整时仅按公开名展示可见模型，并按映射冲突限制能力。回退至 0585 会恢复单组合分组 Codex 入口的 501 响应，无需恢复数据库。

0585 使用 SQLite 0222。新增平台读取已有的分组清单、账号映射、转发配置和能力快照，无需改表或回填。回退到 0584 后，这七种平台的单组 Codex 入口恢复返回 501，OpenAI 的账号转发目标也恢复此前的描述解析方式。

0584 沿用 SQLite 0222。直接读取个人 Key 已存的主组和有序绑定，读取时合并，不改写旧绑定或账号映射。回退至 0583 后，多有效组 Codex 清单和本轮新增的 GPT 描述可能返回 501。无需数据转换。

0583 沿用数据库版本 0222。服务从迁入组内账号的映射、同步元数据和已有端点配置生成 Anthropic、Grok 清单。回退至 0582 后，新支持的单组 Codex 请求恢复返回 501。此变更不需要数据回填或数据库结构回滚。

0582 继续使用 SQLite 0222。客户端模型描述在读取账号映射和同步快照时生成，无需改写旧记录。回退到 0581 后，新支持的模型族或显式冲突场景可能再次返回 501。内置指令模板随服务二进制分发，沿用已有 OpenAI Codex 版权和许可声明。

0581 沿用 SQLite 0222。读取时识别原先保存在模型映射中的名称变体，保留同步快照的键和原始账号数据。回退至 0580 后，依赖这些变体或混合通配候选的清单可能再次返回 501。无需回滚表结构或重导账号。

0580 沿用 SQLite 0222。直接读取账号加密记录中已有的模型元数据快照，支持无快照的旧记录。回退至 0579 后，匹配到同步记录的清单再次走尚未支持的响应路径。无需转换数据库或重新导入数据。

0579 沿用 SQLite 0222。模型描述来自随二进制内置的资源，使用现有组和账号的映射关系生成。镜像增加资源许可证与版权声明。回退到 0578 后，可见的 Sol、Terra 清单再次返回 501。数据库及迁入的账号无需转换。

0578 沿用 SQLite 0222。在同一读取事务内按组成员关系和已验证来源解析固定账号。显式模型读取自本地账号凭据的模型映射。回退至 0577 后，单 OpenAI 组的上述判断恢复为 501。无需数据转换或重新导入。

0577 继续使用 SQLite 0222。目录从现有账号数据、分组配置和 Key 绑定读取。普通目录遇到缺少清单配置或转发规则的旧分组时返回 503，需用完整来源核对并补全。查询沿用网关的 Key 最近使用时间更新。回退至 0576 后失去本轮新增的模型列表入口，无需回滚数据库结构。本轮尚未执行迁移演练。

0576 沿用数据库版本 0222，Codex 清单与模型路由共享同一账号来源映射。读取不改写原始账号列表；回退到 0575 后仍以来源 UUID 保存的清单项将再次显示旧值。无需重新导入账号或分组。

0575 沿用 SQLite 0222。候选库保存上游分组模型路由的原始 UUID，读取时使用 account_import_origins 及现有分组成员关系解析本地账号，无需重导。回退至 0574 后，仍以旧 UUID 存储的规则会再次显示旧值。管理员显式保存过的本地 ID 仍按本地引用使用。

0574 直接读取 last_used_us，兼容已绑定的旧账号历史值及没有使用记录的账号。沿用数据库版本 0222；回退到 0573 后计数请求的同优先级账号恢复按 ID 排序。

0573 沿用 SQLite 0222，查询 current_account_session_windows 以复用迁入的窗口与迁入后的本机观测。上游 YAML 与同名环境变量可继续控制此排序。回退到 0572 后，选号恢复按原有负载和最近使用时间排序。

0572 使用已有账号字段 load_factor、last_used_us 及未结算请求的部分索引，数据库版本保持 0222。回退到 0571 会恢复按账号空位、路由名单、优先级及 ID 排序的旧行为。导入的账号调度字段无需重写。

0571 使用现有账本和 message_inflight_account 部分索引，数据库版本保持 0222。回退到 0570 后，优先账号满载时，付费消息可能在尚有其他可用账号的情况下收到并发错误。

0570 直接读取现有 groups.admin_config 内的 model_routing 和账号本地 ID，数据库版本仍为 0222。配置中未匹配本组成员的账号 ID 不产生优先级。回退到 0569 时，已启用且带非空规则的分组会再次被直连策略检查拒绝。

0569 沿用 SQLite 0222。已有分组配置和关联 ID 无需重导；回退到 0568 后，设置过无效请求回退组的分组会再次被付费 Messages 的配置检查拒绝。

0568 直接使用现有账号的 model_mapping 和 0222 账本。回退到 0567 会再次拒绝仅由组合回退组账号精确映射的未定价别名；历史已计量回执的结算仍按已保存的发送模型复核。

0567 读取已有的回退组 ID、组合路由和账号模型映射，继续使用数据库版本 0222。回退到 0566 后，Anthropic 原组指向组合目标组的普通请求会再次因调度限制而失败。既有组关系无需重导。

0566 沿用 0222 数据库和已有分组规则、回退关系及账号绑定。回退服务到 0565 后，Claude Code 专属组合分组的普通客户端会再次收到调度拒绝。待演练时应核对历史已结算行和原组倍率。

0565 读取现有分组的 claude_code_only 与 fallback_group_id。账号分组关系、API Key 绑定及历史用量均无需重写，数据库版本继续使用 0222。回退到 0564 后，配置为 Claude Code 专属的组会再次被 Anthropic 直连调度拒绝。

0564 直接读取原账号备份和现有加密凭据中的 intercept_warmup_requests，仅布尔 true 开启。沿用数据库版本 0222。回退到 0563 服务后，含此字段的账号会被当时的直接调度器跳过，含显式 false 的账号也受影响。导入和回退行为待 Docker 演练。

0563 新增 SQLite 迁移 0222。迁移将 0221 的有效强度逐行复制到允许 max 的可空列，再替换原列；原 NULL 行仍为 NULL。DROP COLUMN 会重写账本表，升级演练须记录锁持有时间和磁盘用量，对账迁移前后的行数、余额及强度分布。回退到 0221 使用升级前一致备份和对应密钥，单独保留升级后账本供对账。尚未执行升级或恢复。

0562 新增 SQLite 迁移 0221，在 message_calls 增加可空的 requested_reasoning_effort 和 reasoning_effort。既有行保持 NULL，旧 PostgreSQL 归档继续使用原 JSON。恢复至 0220 时应使用升级前的一致备份和配套密钥；另保留升级后快照供新增用量对账。尚未执行升级和回退演练。

0561 读取已有账号加密凭据中的 model_reasoning_efforts。无需新增数据库迁移或重导备份。回退服务后，原有 WebSocket 选号逻辑会跳过含此凭据字段的账号。

0560 使用已迁入的分组推理策略进行 WebSocket 准入，不改 SQLite 结构或历史账单。回退到此前版本后，配置了非默认推理策略的分组会重新受到旧网关准入限制。

0559 调整推理策略校验的错误详情，继续使用原有配置字段及复制分组时的旧值清理逻辑。无需数据库升级或数据回填。

0558 复用 groups.config 的推理强度上限、超限动作及有序映射数组。无需改表或重导。保存分组时会规范化旧策略，非法的旧上限清空，非法映射表清空，不受支持的平台恢复默认处理。回退服务可读取原格式，恢复被清理的旧配置需使用编辑前备份。

0557 继续使用 groups.config 中原有的两个回退分组 ID，无新增数据库迁移。省略字段或传 null 可保留迁入值。编辑时已有的无效请求回退目标会按编辑后的平台、订阅类型和目标当前状态重新检查，管理员可用空字符串清除无效引用。回退程序可继续读取原格式。

0556 使用现有 groups.config 中的 video_model_prices。编辑省略此字段或提交 null 时保留旧价格表，显式提交对象时以规范化结果替换。SQLite 无需升级。单独回退服务可继续读取已保存的模型和分辨率价格；若需撤销覆盖操作，应从编辑前备份恢复价格表。

0555 继续使用 groups.i18n。编辑时省略 i18n 或提交 null 会原样保留库中的旧译文，显式提交对象则替换整份翻译。无需新增迁移或重新导入。回退程序仍能读取这些译文；要恢复被替换或清空的内容，需使用编辑前备份。

0554 复用 groups.config 和 groups.admin_config 保存调度开关与模型映射，无数据库升级。已导入的 OpenAI 分组在省略字段时保留旧值。编辑其他平台的分组时，按上游清除该平台不适用的配置；组合分组可保留 Fast 系列设置。回退程序可继续读取同一数据库；若需撤销编辑造成的值变更，应从编辑前备份恢复对应字段。

0553 导入时规范化 model_forwarding，保留原始、既有处理阶段及最终凭据指纹的查重路径。非法规则写入逐行导入结果，错误消息省略规则内容。已落库账号不做全表重写，现有加密格式和 SQLite 版本继续使用。回退旧程序仍可解密读取本阶段保存的账号，旧版本导入查重和规则校验应单独演练。

0552 直接读取已导入账号加密凭据中的 model_forwarding。现有备份无需转换，SQLite 无需升级。新请求按最终发送模型校验计价资格，旧账单沿用原记录。单独回退本阶段程序后，旧调度会跳过带此字段的 OpenAI WebSocket 账号。

0551 直接读取现有分组模型转发规则。WebSocket 转发沿用现有请求、发送及回执模型字段，历史用量无需回填。单独回退程序后，已写入的账单仍可读取，依赖新规则的连接需要使用旧版支持的模型入口。

0550 直接读取分组已保存或迁入的 model_forwarding，沿用现有用量字段和账本，不新增 SQLite 迁移。新请求保存客户端模型名与实际发送的模型名，历史记录无需重算。回退 Rust 服务后，旧实现会拒绝需要分组改写的 Anthropic 请求；升级期间写入的用量仍可读取。

0549 继续使用 groups.model_forwarding。编辑未提交此字段或显式提交 null 时保留库中原值；提交对象时替换规则，空对象清空。本阶段无需重导或改表。单独回退程序后可读取本阶段保存的规则。若需撤销规则内容，应从编辑前的分组备份恢复该字段。

0548 沿用 0220 中的连接计时模式和 0212 中的 `message_calls.first_token_ms`。新增的付费 WebSocket 记录与终态用量一起保存时延。历史记录沿用原值，无需回填或重导。单独回退本阶段 Rust 程序可继续使用 0220 数据库，已写入时延仍可查询。数据库升级、恢复及旧数据对账留待 Docker 演练。

0547 新增 SQLite 0220，在 panel_settings 保存可空 openai_ttft_mode。候选迁入逐值保留旧 PostgreSQL 设置并回读核对，读取时缺省及无效旧值使用 visible。回退到 0219 时，用升级前一致备份及配套密钥在独立目录恢复；另保留 0220 快照供升级后写入对账。

0546 沿用 SQLite 0219，使用既有账号状态、调度开关和加密错误说明。回退至 0545 后，已因自定义错误码停调的账号仍保留该状态；恢复调度前需核对错误原因及凭据。

0545 沿用 SQLite 0219，从已有账号凭据封装读取 custom_error_codes_enabled 和 custom_error_codes。生效条件是启用且包含数字错误码。回退至 0544 后，携带这些凭据字段的直接调度账号会再次被旧筛选跳过。

0544 沿用 SQLite 0219。预算重试提高最大输出数时，在原 sending 回执上重新计算预估费用，通过写事务核对该用户所有未结算请求及可用余额。余额不足时回滚调整，返回首个 400。回退至 0543 后停止预算重试，原有已结算流水保留；切换期间仍在发送的回执继续对账。

0543 沿用 SQLite 0219。两次签名重试使用原消息的计费回执、账号和幂等标识。回退至 0542 后首次重试收到工具签名错误时直接返回；回退前尚在发送的回执仍需对账。

0542 沿用 SQLite 0219。付费消息的签名重试使用现有设置、账号和 sending 回执。重试传输中断时 Rust 保留该回执待对账；固定上游在此处可恢复首个 400 正文。回退至 0541 后普通付费消息恢复首次 400 的错误处理，回退前仍在发送的请求需要对账。

0541 沿用 SQLite 0219。Haiku 思考消息使用现有消息摘要、幂等回执、输入和输出用量字段；历史流水无需重算。回退至 0540 后，携带 thinking 参数的付费请求再次被旧校验拒绝。

0540 新增 SQLite 0219，在 panel_settings 增加可空 rectifier_settings 列。候选迁入保留 PostgreSQL 原值，分别处理缺失、空串及 JSON 文本，写入后回读核对。缺配置时 API Key 签名整流默认关闭。回退至 0218 应在独立目录恢复升级前一致备份及配套密钥，保留升级后的配置与业务写入以供对账。

0539 沿用 SQLite 0218。计数入口根据账号现有透传开关处理 404，无需转换数据。回退至 0538 后普通账号再次对明确指向计数端点缺失的错误返回本地估算提示。

0538 沿用 SQLite 0218。预检统计旧表 error_passthrough_rules；生成候选库时在同一只读快照按 UUID 采集，通过已有加密暂存写入。映射保留全部规则字段，三个列表的 SQL NULL 或 JSON null 按上游接口转换为空数组，时间戳统一为 UTC 并保留微秒。每条写入后比对配置和时间，整表行数一致才提交。冲突会回滚本批，原库继续只读。回退候选生成工具至 0537 后，新生成的候选库缺少这批历史规则。

0537 新增 SQLite 0218，创建错误透传规则表及优先级、启用规则索引。新库和从 0217 升级的库初始规则集为空。旧 PostgreSQL 实例中的自定义规则仍待迁移和逐条对账。切换前保存一致备份及匹配密钥。回退时用 0217 程序在独立目录恢复升级前备份，另外保留 0218 快照及升级后的规则和业务写入以供对账。

0536 沿用 SQLite 0217。上游 400 的客户端正文仅在处理本次请求时使用；历史沿用原有错误类型和双状态码字段，确定拒绝仍释放发送回执。回退至 0535 后客户端恢复通用 400。

0535 沿用 SQLite 0217，现有错误记录保留当时返回的客户端状态码。部署后新增记录使用新的映射，同时保留上游状态码。回退到 0534 后，新请求恢复原有错误响应；两个版本使用相同的待对账回执状态。

0534 沿用 SQLite 0217。延迟加载工具的缓存标记在请求登记前清理；现有回执及历史用量无需转换。回退至 0533 后该标记会再次发往上游。

0533 沿用 SQLite 0217。付费消息在登记后发送前清理空文本块。回退至 0532 后，消息中的空块和普通计数请求中的嵌套空块会再次发送给上游。

0532 沿用 SQLite 0217。Haiku 图片输入使用现有的消息回执和 token 计费字段。回退至 0531 后，图片请求会被旧内容校验拒绝，已结算的用量保留原值。

0531 沿用 SQLite 0217。客户端工具消息使用原有调用标识、消息摘要和账务表。回退至 0530 后工具消息会被请求校验拒绝，已提交的历史用量按原值保留。

0530 沿用 SQLite 0217。请求元数据参与已有请求摘要，CLI 标记沿用现有转发与费率路径。回退至 0529 后，带此标记或元数据的文本请求会再次被旧的请求校验拒绝。

0529 沿用 SQLite 0217。已迁入的 Claude Code 最低、最高版本开始参与消息入口判断。切换前应核对两个字段与原实例一致；回退至 0528 后仍保有设置值，消息入口恢复为此前未执行版本限制的行为。

0528 沿用 SQLite 0217。导入旧备份时 null 代理标量按上游零值解码，行级校验继续生效。新建代理缺少名称时使用 imported-proxy，缺少状态时使用 active。回退服务后，含这些 null 的备份可能在包解析阶段被拒绝。

0527 沿用 SQLite 0217。旧账号备份中显式 null 的并发数与优先级可进入与字段省略相同的导入流程。升级前若同一批次已产生部分失败回执，回执在既有 24 小时幂等窗口内仍可能重放；可仅提交此前失败的行。回退服务会恢复旧解析行为，已入库的数值继续保留。

0526 候选库验证和发布成功时，命令输出的 `setting_rows_audit` 按使用通用逐项导入器的设置表列出四个计数。对每张表，`source_rows` 是快照中存在的键数，`missing_keys` 是在收集范围内但源库缺失的键数，`empty_values` 是存在且值为空字符串的键数，`verified_rows` 是逐值读回一致的行数。成功写入报告前还核对候选表总行数。该统计包括 Anthropic、模型兜底和 Grok 设置表；其他专用导入器按各自报告核验。数据库继续使用 0217。

0525 新增 SQLite 0217 Grok 网关设置表。旧库三个键按原始文本迁入候选库并逐项读回，管理接口按固定上游规则解释旧值。空库、0216 升级、旧库重导及数据对账待 Docker 演练。回退至 0216 应恢复升级前一致性备份，并单独核对备份后的流水。

0524 新增 SQLite 0216 模型兜底设置表，记录旧库总开关及两个平台的模型名。迁入候选库时按原值读回并核对行数，源键缺失时由读取接口使用平台默认值。待验证空库安装、0215 升级、源库重导及回退。退回 0215 应恢复升级前一致性备份，并核对备份后的新增业务数据。

0523 新增 SQLite 0215。迁移在原设置表中保留 0214 的缓存 TTL 行，并扩充允许的键。旧库迁入沿用原始字符串逐项读回，版本缺失时管理接口显示空串。0214→0215、空库安装和旧库数据对账待验收。回退至 0214 应使用升级前一致性备份，并单独核对升级后的写入。

0522 新增 SQLite 0214 设置表。预检从旧库 settings 收集 `enable_anthropic_cache_ttl_1h_injection`，候选库沿用逐值读回及行数核对。源键缺失时保留默认关闭，存在时保留原始文本。升级前保存 0213 数据库的一致性备份；需要退回 0213 时恢复该备份并核对备份后产生的新流水。空库、0213 升级、重跑和回退演练待 Docker 验收。

0521 继续使用 SQLite 0213。透传账号可采集扩展事件的缓存明细并记入已有流水字段。回退到 0520 后，含未知事件或普通文本的响应可能提前中断。已写入的缓存用量无需转换。

0520 沿用 SQLite 0213 和现有导入格式。网关开始采纳结束标记之后收到并校验的累计用量。回退会恢复按首次结束标记提前结算的行为，现有历史流水按原值保留。

0519 沿用 SQLite 0213，用户记录与账号备份格式沿用现有版本。回退服务会恢复旧版流结束判定，只使用 `[DONE]` 结束的请求会再次被判定为未完成。历史已结算记录继续保留。

0518 沿用 SQLite 0213。客户端版本与当前活动块只在流式请求期间使用，继续使用旧部署的心跳间隔。回退服务后普通流仅发送 ping 心跳。

0517 新增 SQLite 0213，以账号 ID 保存流超时次数及首次超时确定的窗口截止时间。升级后从空窗口开始，旧服务 Redis 中尚未到期的临时计数未迁入。账号错误原因、停用期限和流超时设置沿用已有格式。回退使用升级前备份及配套密钥，并核对升级后产生的账号状态和账务流水。

0516 沿用 SQLite 0212。流式文本入口启动时读取旧 gateway.response_header_timeout、stream_data_interval_timeout、stream_keepalive_interval，默认分别为 600、180 和 10 秒，支持对应的 GATEWAY_* 环境变量覆盖。三项均允许零以关闭；数据间隔的非零值为 30 至 300 秒，心跳的非零值为 5 至 30 秒。回退服务会恢复旧的 30 秒整请求时限。

0515 新增 SQLite 0212，记录 Anthropic 流式请求类型和首个消息事件耗时，更新本地用量视图。旧回执的新增标记默认为零，原 WebSocket 与普通消息保持各自分类。回退前须处理在途和待对账请求，恢复配套备份及密钥并对账备份后的流水。

0514 新增 SQLite 0211，候选库只读采集 stream_timeout_settings 原文并回读对账。直接升级 0210 后采用默认关闭配置。恢复旧自定义值时可从旧快照生成候选库，或在原设置页录入。回退使用升级前数据库及对应密钥。

0513 沿用 SQLite 0210。消息在恢复客户端模型名之前写入上游实际模型和已确认用量，历史回执无需回填。回退服务后，普通消息恢复此前的响应生成方式。

0512 沿用 SQLite 0210 及原账号备份的 extra 字段，包含 anthropic_passthrough、anthropic_apikey_auth_scheme 和 web_search_emulation。编辑页恢复默认值后，备份移除对应键；单独修改账号名称等未提交 extra 的操作保留原设置。回退无需转换数据库。

0511 继续使用 SQLite 0210。账号备份沿用 extra 中的 cache_ttl_override_enabled 和 cache_ttl_override_target。导入已有启用配置时按账号类型回显有效目标；管理员通过编辑页关闭后再次导出，两项会从该账号移除。回退服务前应保留当前备份，以便核对编辑后的账号状态。

0510 新增 SQLite 0210。已有账务回执的 Haiku 缓存版本和计数默认为零，继续按原费率及原幂等指纹恢复。新消息在预留时记录缓存版本，计量时将用量和金额写入同一行。切回旧服务前须对账并处理在途回执；回退数据库使用对应备份和密钥，另行对账备份后发生的扣费。

0509 透传文本消息沿用已有账号 extra 开关、密文凭据、费率版本及 message_calls 结算记录。SQLite 保持 0209。回退服务前需核对在途和待对账请求；回退后的旧服务仅对透传账号提供计数入口，已结算流水继续保留。

0508 透传计数启动时读取旧部署文件的 security.response_headers.enabled、additional_allowed、force_remove。三个对应的 SECURITY_RESPONSE_HEADERS_* 环境变量按字段覆盖，名单可用逗号分隔。开关默认开启，附加与删除名单默认为空。SQLite 仍为 0209。回退服务后透传计数恢复固定默认名单。

0507 计数入口读取原部署配置 gateway.upstream_response_read_max_bytes，默认 128 MiB，环境变量 GATEWAY_UPSTREAM_RESPONSE_READ_MAX_BYTES 优先。配置必须为正整数。SQLite 仍为 0209。回退服务后计数入口恢复此前的响应大小限制；本轮没有数据库升级。

0506 沿用 SQLite 0209 和已有的加密账号备份格式。直连派发读取账号 extra 中的 anthropic_apikey_auth_scheme 和 anthropic_passthrough。开关缺失时使用普通模式；仅布尔 true 启用透传。升级及回退服务均无需转换这两项数据。旧备份导入后实际转发及回退复演待 Docker 验收。

0505 新增 SQLite 0209，候选库采集旧库 settings 中的 beta_policy_settings 原文并逐值对账。升级 0208 候选库后该列为空，使用固定上游默认规则。保留原自定义规则可从原 PostgreSQL 快照生成候选库，或在原设置页重新录入。显式空规则列表允许清空策略。回退时恢复升级前数据库备份和配套密钥。

0504 新增 SQLite 0208。候选库只读采集 openai_images_oauth_unavailable_cooldown_settings 并按原值回读核对。0207 候选库升级后此项使用默认 30 分钟；恢复旧值可从原快照生成候选库或通过原页面录入。回退使用升级前备份及对应密钥。

0503 新增 SQLite 0207。候选库从旧库 settings 采集 overload_cooldown_settings 并逐项回读核对。直接升级旧候选库使用默认值；需保留旧设置时，可从原快照生成候选库或在原设置页录入。正常缺省配置为启用 10 分钟，读取失败时网关回退至部署配置。回退使用升级前备份及密钥。

0502 新增 SQLite 0206。候选库随面板限流设置只读采集 rate_limit_429_cooldown_settings，保留缺失、空串和原始 JSON 并回读核对。既有 0205 候选库升级后使用默认配置，要恢复原值可在原页面设置，或从原快照重新生成候选库。回退使用升级前备份及密钥。

0501 沿用 SQLite 0205。通用 429 的窗口与对应账号冷却在同一事务内提交，使用已有实时窗口表，来源归档无需转换。回退保留已保存的窗口，后续 429 的写入行为随版本改变。

0500 新增 SQLite 0205 的 Fable 观测时间列。现有期限和迁入记录保持原值，首次后续观测开始记录微秒时间。无需重导，回退使用升级前备份及对应密钥。

0499 新增 SQLite 0204，从已有五小时采样回填微秒级观测时间。新响应在同一写事务内核对凭据和时间，更新账号原有密文、周用量投影和观测时间。升级无需重导账号，回退使用升级前备份与对应密钥。

0498 新增 SQLite 0203。实时窗口表以目标账号 ID 为主键，保存采样时间、起止时间及状态。读取时实时记录优先，原始来源归档仍可独立对账。升级 0202 无需重导账号；回退使用升级前备份及密钥，备份之后的实时采样不在其中。

0497 从现有 bound_account_session_windows 读取首次来源绑定对应的历史窗口，SQLite 沿用 0202。已采集会话窗口的候选库无需重导。单独账号文件缺少该元数据时按空值回显。回退仅影响响应字段。

0496 沿用 SQLite 0202。原账号备份的 user_msg_queue_enabled 为 true 且没有非空显式模式时，页面读为 serialize。批量更新复用密文写事务，保留未提交的键。升级无需重导，回退保留批量操作已写入的配置。

0495 沿用 SQLite 0202。容量配置直接读取账号备份中已有的 extra，显式编辑时更新对应字段并保留其余私有扩展。新建和编辑容量配置时基础 RPM 的有效范围为 0 到 10000。升级无需重导。回退后旧版本对新增编辑流程的支持受限，已保存的配置随账号密文保留。

0494 沿用 SQLite 0202。账号阈值及预留额度从已有密文读取，窗口起点取已绑定的旧账号会话窗口。迁入统计沿用用量归档与账号来源映射，新建实例沿用本地已结算回执。本次无需重导，回退仅影响费用字段的读取和显示。

0493 沿用 SQLite 0202。列表 ETag 按请求生成，客户端跨版本携带旧标记时可通过一次 200 响应取得新标记。部署和回退均无需转换已有账号数据。

0492 新增 SQLite 0202。迁移程序随账号创建时间逐行采集并回读 accounts.subscription_tier，按旧账号 ID 写入归档并核对行数，包括源值为 NULL 的账号。首次绑定在同一事务内恢复档位，NULL 转为目标账号的未识别值。旧 0201 候选库升级后归档表为空，要带入历史档位须从原快照重新生成候选库。单独导入账号备份仍从文件内容推断档位。回退使用升级前备份及对应密钥。

0491 直接读取备份导入后已存在于账号密文中的 extra.privacy_mode，沿用 SQLite 0201。此次无需改写历史账号或重新导入。回退到 0490 后，隐私筛选恢复为旧版本行为；已经提交的批量编辑按正常业务数据保留。

0490 使用已有账号密文中的探测快照计算排序键，SQLite 沿用 0201。导入器清理旧备份的探测状态，缺少快照的迁入账号在取得可用观测前按未知值排序。回退后此排序入口恢复为旧版本行为。

0489 新增 SQLite 0201。候选库从只读 accounts 快照采集 last_used_at 和 load_factor，首次来源绑定时写入目标账号。旧库负载系数超出目标有效范围会使候选库生成失败。原生库升级按每个账号已结算请求的最大 measured_us 回填，没有记录则为空。后续本地结算按测量时间单调更新。已有 0200 候选库需要从原快照重新生成才能补入这两个历史字段；回退使用升级前备份。

0488 新增 SQLite 0200。迁移从 PostgreSQL account_groups 采集复合主键、priority 和 created_at，以同一快照中已迁入的组核对全部引用和删除状态，逐行回读并对账归档行数。首次绑定时按 ID 恢复归属和优先级，分组缺失或删除状态变化会返回 HTTP 409，回滚该文件的导入。创建时间以微秒留在归档表中。旧 0199 候选库升级后没有来源分组清单，需从原快照重新生成候选库才能恢复历史归属。回退使用升级前备份。

0487 新增 SQLite 0199。只读快照中的非空原因组合经有界加密暂存写入候选库密文表，以来源 UUID 与旧账号 UUID 作为认证数据，逐条解密回读并核对总数。NULL 与空文本在目标账号详情均表示为空。首次来源绑定时使用目标账号 ID 重新加密，重放沿用已有绑定。升级 0198 候选库会得到空归档表，恢复旧原因需从原快照重新生成候选库。回退使用升级前备份与对应密钥。

0486 新增 SQLite 0198。从 PostgreSQL accounts 采集 status、schedulable 和 temp_unschedulable_until，按源账号逐行回读并核对归档行数。首次来源绑定在同一事务内恢复，临时禁用结束时间向上取整到秒。0197 候选库升级后新增的归档表为空，需从原快照重新生成候选库才能带入这些字段。回退使用升级前备份。

0485 新增 SQLite 0197。账号 ZIP 省略的 rate_limited_at、rate_limit_reset_at、overload_until 从只读 PostgreSQL 的 accounts 表采集，候选库保留微秒值。首次绑定时核对来源与旧 ID，开始时间向下取整到秒，解除期限向上取整到秒，空值继续为空。既有 0196 候选库升级只增加表与触发器。需要恢复历史期限时，从原快照重新生成候选库并绑定账号。回退使用升级前备份。

0484 迁移旧实例的 Gemini 配额时，可只读挂载原 YAML 并将 CONFIG_FILE 指向容器内路径。未指定时依次检查 DATA_DIR、/app/data、当前目录、./config、/etc/easysub2api、/etc/sub2api 中的 config.yaml 或 config.yml。服务启动读取一次，配置变更需重启。规则顺序为默认额度、文件 tiers、文件 policy（非空 GEMINI_QUOTA_POLICY 环境变量优先）、库内策略。SQLite 沿用 0196，备份和恢复命令沿用原流程；回退到 0483 后需要重新核对依赖 YAML 的额度。

0483 无新迁移，数据库沿用 0196。成功读取 Gemini 额度时，符合固定上游恢复条件的账号会更新状态和加密错误消息，并记录调度变更。恢复后回退程序版本不会还原原错误；需复原测试前数据时使用候选库备份和对应密钥。

0482 新增 SQLite 0196，用专表保存旧 PostgreSQL 的 gemini_quota_policy。迁移沿用只读快照的设置采集及候选库逐值、行数核对；区分缺失和空文本。既有 0195 候选库升级后新表为空，需从原快照重新生成候选库以带入历史策略。回退使用升级前备份及对应密钥。跨数据库的实际迁入与回读待 Docker 演练。

0481 复用迁入的 Gemini 凭据档位和现有 SQLite 0195 的账号绑定。旧 OAuth 账号只有 project_id 时沿用 Code Assist 默认档位，支持旧档位别名。窗口内实付按定点累计，费用不写回余额或流水。此项无需数据库升级。使用自定义 Gemini 配额的实例仍需迁入策略并核对限额；默认档位的实现不足以验收这些实例。

0480 复用账号备份迁入的加密 extra 和 0195 的来源绑定窗口视图。读取过程无需更新凭据、流水或来源绑定。仅当账号带布尔测试标记时，Anthropic 五小时回显可使用已存的合成计数；通用 Setup Token 仅读取五小时估算及实际流水。本项无需数据库升级或数据回填。

0479 修改 ZIP 导入命令。每份账号文件需是 UTF-8 JSON，兼容缺省格式头及 Rust 接口接受的旧别名。请求大小按实际发送的来源元数据及原始文件字节计算，错误诊断只使用来源 UUID 和固定原因。数据库沿用 0195，回退此脚本会失去新增的提交前检查，已写入的来源绑定继续保留。

0478 使用现有 SQLite 0195，沿用文件摘要校验、事务内来源核对、凭据加密及绑定记录。此项无需数据库升级。回退前保留候选库及对应密钥的备份；回退到 0477 后，从空候选库重新迁入这两类账号会被拒绝。旧库到候选库的实际恢复待 Docker 验证。

0477 新增 SQLite 0195。迁移命令在旧 PostgreSQL 账号扫描中提取 session_window_start、session_window_end 和 session_window_status，复用逐行回读校验。窗口记录通过来源清单和账号绑定投影到新账号。升级已存在的 0194 候选库只增加空表与视图；历史窗口需由原快照重新生成候选库。回退使用升级前备份。完整 PostgreSQL 导入及恢复待 Docker 演练。

0476 沿用 SQLite 0194。账号用量授权从现有密钥策略和当前账号分组关联计算；账号迁入后的授权结果取决于目标库的实际分组。部署回退不涉及数据格式变更。

0475 沿用 SQLite 0194，从账号加密 extra 读取迁入的七日观测。五小时窗口缺少会话起止记录时，按上游规则从本地时区当前整点累计可用流水，历史流水使用来源账号绑定关联。迁入真实会话窗口及实时采集仍待实现。

0474 可在持有备份的本地机器运行 `python3 scripts/import-account-backup.py --check-only accounts.zip`。此命令无需目标 URL 或登录会话，核对清单和文件一一对应、来源 UUID、SHA-256、每个导出文件的单账号及代理数组结构；输出来源 UUID 与三类条目数量。凭据业务规则、目标库已有账号及绑定在正式导入时核对。沿用 SQLite 0194。

0473 沿用 SQLite 0194。重导遇到 `MIGRATION_TARGET_DELETED` 时，目标账号已被删除，来源绑定仍可用于追溯。迁移对账应将其列为冲突并核对删除记录；脚本只输出源账号 ID、HTTP 状态和已知原因。此变更不修改已有绑定数据。

0472 沿用 SQLite 0194。账号详情从既有加密数据投影 Compact 模式和布尔观测。保存配置时保留后台的 Compact 支持标记，恢复自动时清除手动模式。迁入旧记录后的回显及回退前后比对待 Docker 演练。

0471 沿用 SQLite 0194，账号详情读取旧版 WebSocket 开关。原弹窗保存新模式时会删除已省略的旧开关，后台探测结果保留。回退编辑前核对原始模式、开关及之后发生的探测更新。

0470 沿用 SQLite 0194，结果写入原账号加密数据内的 `extra.openai_responses_supported`。迁入账号读取时不触发网络请求。创建或编辑后发起的探测没有持久任务记录，进程中断后应核对能力标记；后续凭据编辑可触发新的探测。

0469 沿用 SQLite 0194。既有账号详情从加密凭据读取账号模式、协议及智谱组织/项目。创建或提交凭据编辑时从当前协议生成两项 Responses 状态；旧记录的读取不会触发回填。迁移演练需核对旧账号重新保存后的模式、能力标记及原有密钥。

0468 沿用 SQLite 0194。批量创建复用账号加密存储和现有回执表，批量与单个创建使用独立的幂等键作用域；成功行与本批回执在同一事务提交，失败行回滚至其保存点。回退前按成功项 ID 核对后续修改及已发生的渠道隐私设置。

0467 沿用 SQLite 0194。对导入账号的批量编辑只改指定凭据字段，以最新加密数据重算标记并事务内记录调度事件。回退这些业务编辑需按成功账号明细核对备份，保留同一账号后续的其他修改。本阶段未执行备份恢复演练。

0466 沿用 SQLite 0194。修正作用于后续 Drive 配额观测。此变更不会识别或修复历史上已写入的零值；仅凭零值无法判断原响应是否包含类型错误。公开响应仍投影可见字段，未知扩展保存在账号加密数据内。

0465 新增 SQLite 0194，在 Antigravity 临时授权会话上记录兑换请求标识和可重试时间。内存库中已核对 0193 单表升级保留原行且两个字段默认分别为 NULL、0；空库顺序执行全部 SQL 后完整性检查通过。回退应结束进行中的兑换并使用升级前备份，重新发起临时授权；渠道已轮换的凭据需对账。完整的应用启动升级及恢复演练待 Docker 验收。

0464 沿用 SQLite 0193。管理员执行设置或刷新触发设置后，隐私结果写入账号原有加密数据的 `extra.privacy_mode`。回退数据库只影响本地状态；已提交给渠道的隐私偏好需在渠道端核对。此阶段未演练迁移或回退。

0463 沿用 SQLite 0193。Compose 增加原部署的 ANTIGRAVITY_OAUTH_CLIENT_SECRET 配置项，刷新使用该值与已有客户端 ID。迁入账号的已保存项目、邮箱和凭据按原格式处理。回退前按账号核对已发生的令牌轮换；缺少项目的成功回执同样可能已轮换令牌。

0462 沿用 SQLite 0193。备份和恢复命令在目标临时副本内清除未完成的 Passkey 登录挑战与注册、Gemini 与 Antigravity 的授权会话；恢复后重新发起这些流程。长期通行密钥、平台用户及已保存的上游账号不在清理范围。源库及传入的备份文件继续只读。旧备份仍须使用与其迁移链和签名密钥匹配的版本恢复。

0461 新增 SQLite 0193，为 Antigravity 授权建立单独的临时会话表。Compose 读取原部署的 ANTIGRAVITY_OAUTH_CLIENT_ID，旧进程内的待办授权需重新发起。用户和账号导入格式沿用原实现。回退时核对升级后写入，恢复一致性备份后重新发起未完成授权。

0460 沿用 SQLite 0192。手工层级刷新更新原账号加密记录中的 tier_id、Drive 限额、用量、观测时间和订阅层级索引。候选库演练须核对其他配置、账号 ID 和凭据未受影响。回退应用时保留已更新的记录；恢复旧快照后需重新采集快照之后的观测。

0459 沿用 SQLite 0192 及既有账号导入格式。迁入的 Anthropic 账号按原记录使用刷新令牌；渠道成功响应中的有效期以原字符串格式写回。回退前需核对已轮换的账号，旧快照中的刷新令牌可能已失效。

0458 沿用 SQLite 0192。批量刷新中每个成功账号独立提交凭据更新；其他账号失败时，已完成的渠道轮换及本地写入保留。回退需按账号核对轮换结果，批次整体回滚不能恢复渠道令牌。用户及账号备份输入格式沿用现有实现。

0457 新增 SQLite 0192，创建账号刷新占用表，保存账号 ID、尝试 ID 和截止时间。迁入用户、账号及原备份格式沿用现有实现。进程中断后占用最多保留 15 分钟；若渠道已经轮换刷新令牌而本地尚未提交，可能需要重新授权。回退时应核对升级后发生的轮换及账号写入，恢复快照无法撤销渠道侧轮换。

0456 增加 SQLite 0191，为 0190 的 Gemini 授权会话添加交换尝试编号和可重试时间，现有未过期会话默认可用。平台用户及账号备份格式沿用原实现。进程在渠道已兑换而本地未返回令牌时，管理员可能需要重新授权；回退应恢复升级前一致性备份并核对升级后的写入。

0455 新增 SQLite 0190，仅创建 Gemini OAuth 临时会话表及过期索引。Compose 接受旧环境变量 GEMINI_OAUTH_CLIENT_ID、GEMINI_OAUTH_CLIENT_SECRET、GEMINI_OAUTH_SCOPES 以及 GEMINI_CLI_OAUTH_CLIENT_ID、GEMINI_CLI_OAUTH_CLIENT_SECRET。部署时沿用原环境配置，数据库不保存客户端密钥。旧进程内尚未完成的授权需重新发起。升级与回退演练应核对原账号和用户数据，并在回退时使用升级前的一致性备份、核对其后写入。

0454 沿用 SQLite 0189。重新授权时读取原账号加密记录，只更新传入的凭据和额外配置键，同时更新凭据索引、订阅层级和运行状态。备份及用户迁移输入格式沿用既有实现；迁入账号需在 Docker 演练中验证重新授权前后的模型映射、分组、额度与敏感备份。回退应用后应保留最后成功轮换的凭据，恢复旧库快照可能需要重新授权。

0453 新增 SQLite 0189，在 upstream_accounts 添加可空的复制操作摘要和针对有效副本的唯一索引。已有账号该列为空；本次未回填上游历史请求的复制关系。旧账号备份及用户记录的输入格式沿用现有实现。Docker 演练须从 0188 升级，核对账号数量、凭据与分组，再验证新副本可重试。回退时恢复升级前一致性备份，另行核对升级后的写入。

0452 沿用 SQLite 0188，调整账号来源绑定和回执中受密钥保护的内容指纹。旧绑定首次升级时重放原始账号备份及其原清单，核对成功后同事务更新绑定和匹配回执。原文件遗失且只有不同摘要的新导出时，旧绑定无法自动证明两份内容一致，并将保留冲突。若需回退旧二进制，应使用升级前库备份并核对其后的账号写入及来源绑定。

0451 沿用 SQLite 0188。迁入未结 Airwallex 退款按原支付意图、渠道账号、币种、原请求号或已有退款回执恢复。本地首次提交前保存渠道绑定。回退前分别对账渠道退款终态与本地冻结、释放及扣回流水。

0450 沿用 SQLite 0188。Airwallex 切换时需核对原实例通知密钥、渠道账户及站内订单号，检查回调早于下单回执、归档后迟到付款和重复投递对应的付款审计与钱包流水。

0449 沿用 SQLite 0188。Airwallex 查单使用原支付实例和意图 ID，核对渠道账号后记录付款审计及确认标记。回退前核对已付款待充值订单、已取消但渠道回执不确定的交易，以及充值流水。

0448 沿用 SQLite 0188。新建 Airwallex 订单保存原币种、可选渠道账号和支付意图 ID。切换或回退时，尤其需按站内订单号及确定性请求号核对渠道已受理但本地未取得意图 ID 的订单；报告中省略渠道令牌与收银台密钥。

0447 沿用 SQLite 0188。管理端恢复旧 Airwallex 实例时需补齐 API 与通知密钥，并核对原客户端 ID、官方 API 地址、币种和账户 ID。候选库切换与回退前应按实例 ID 对账启用状态和会员限额。

0446 沿用 SQLite 0188。迁移读取旧库 public.settings 中 16 个微信连接设置键；无配置行时跳过。安装时使用候选库密钥加密，读回核对；已有相同有效配置可重跑，冲突中止安装。原部署文件或环境变量中的凭据需在切换时另行核对。

0445 沿用 SQLite 0188。切换时需核对公众号凭据、外部 API 地址和回调域名，保持支付续接签名密钥可用。浏览器 OAuth 上下文使用原 Cookie 名称、路径及编码，切换演练需覆盖跨版本发起和回调。

0444 沿用 SQLite 0188。新建微信内支付订单将实际公众号 AppID 写入原订单快照，切换前需核对后台公众号凭据、支付实例 AppID 和商户号；回退前对账已提交预支付但尚未收到付款确认的订单。

0443 新增 SQLite 0188，创建 wechat_connect_settings 表。空库及 0187 升级后，微信模式默认关闭。备份或恢复新配置需保留数据库及其对应的应用加密密钥；恢复至 0187 备份前，需核对升级后的设置变更。旧库微信设置自动导入和备份恢复尚待演练。

0442 沿用 SQLite 0187。旧库订单投影保留 merchant_app_id。对使用独立公众号 AppID 的订单，切换前需按原商户、应用、订单号抽查付款通知和退款回执，回退时对账对应充值及退款流水。

0441 沿用 SQLite 0187。切换时仍在有效期内的微信支付续接令牌依赖原支付签名密钥或受支持的旧验证密钥。迁移演练应使用合成令牌核对旧端签发、新端消费及过期边界，记录结果时省略令牌、OpenID 和密钥。

0440 沿用 SQLite 0187。微信迁入退款优先按原渠道退款单号查询，缺失时使用原请求号。切换与回退前应核对原商户、站内订单号、微信交易号、退款单号、整数分金额及冻结资金处置；渠道已终结而本地尚未结算的记录需单独核对。

0439 沿用 SQLite 0187。微信回调使用启用实例的 API v3 密钥及原订单商户与应用快照。切换与回退时按站内订单号、微信交易号核对归档恢复记录、已付款待入账订单及钱包流水，尤其应核对回调重送期间的交易。

0438 沿用 SQLite 0187。微信官方本机余额订单归档后保存 recover_on_payment 标志。渠道关单没有回执时，本地取消或过期与微信端状态可能不同。切换或回退前应按原商户号、站内订单号核对关单和迟到付款。

0437 沿用 SQLite 0187。主动查单确认后将微信交易号、付款时间和确认标记保存到原加密订单。回退时核对站内订单号与微信交易号、付款审计、充值流水以及已付款待结算记录。缺少原商户或应用快照的旧记录仍需回查来源。

0436 沿用 SQLite 0187。微信官方充值订单保存原商户号、应用 ID、币种及外部订单号；网关调用在本地订单提交后执行。回退前按外部订单号核对已生成二维码、H5 地址的订单，以及网关已受理但本地未取得回执的订单。

0435 沿用 SQLite 0187。迁入微信支付实例可在原 ID 下补录商户私钥、微信支付公钥及 API v3 密钥，原目录缺少的应用 ID、商户号、证书序列号和公钥 ID 须一并提供。回退时应核对实例配置与启停状态，保留同一时点的加密数据库和配套密钥。

0434 沿用 SQLite 0187。已提交的迁入支付宝退款优先用旧请求号查询；仅保留渠道退款号时，可依支付宝以请求号作为退款号的契约查询。两个非空号码冲突时保留预占。切换前需逐笔核对两个号码、订单号、应用 ID、预占与渠道结果；此前未采集支付快照的副本仍需回查来源。

0433 沿用 SQLite 0187。新建的支付宝工单退款在原加密退款表中保存支付实例、应用 ID、站内外部订单号及稳定的退款请求号。回退前按该请求号核对支付宝回执、钱包预占、累计退款金额和工单事件。已迁入且尚未结算的支付宝退款还需对接历史恢复流程。

0432 沿用 SQLite 0187。本机已取消的支付宝余额订单沿用已有归档表的 recover_on_payment 标志，以便迟到通知查回原订单。回退时核对取消与过期审计、站内外部订单号对应的渠道交易状态，以及归档后新增的付款审计和充值流水。渠道关单调用失败时，本地取消状态不能证明网关已关单。

0431 沿用 SQLite 0187。支付宝回调与主动查单共用付款确认标记、交易号和充值流水。回退前应按站内订单号与支付宝交易号核对已收款待入账记录、已完成订单和重复通知，保留同一时点的钱包与审计数据。

0430 沿用 SQLite 0187。支付宝查单使用订单原实例及商户应用快照。已确认订单在加密记录中保存付款确认标记；实际交易号可替换下单时记录的站内外部订单号。回退前核对站内外部订单号、支付宝交易号、付款审计、充值流水和会员余额。

0429 沿用 SQLite 0187。支付宝新充值订单在加密快照中保留商户应用 ID，并保存站内外部订单号、支付链接或二维码。回退或接管前需对账已经生成支付页面或预下单的订单；此时订单中的支付交易号可能仍是站内外部订单号，实际支付宝交易号应在付款确认时核对。

0428 沿用 SQLite 0187。管理员可在迁入支付宝实例的原 ID 下补录私钥和交易所需公钥。实例目录中缺少 appId 时须同时补录。公开渠道表保存支付方式、限额与模式；密钥随实例加密保存。回退前需核对实例启停状态和已补录的配置。

0427 沿用 SQLite 0187。新采集时记录 PostgreSQL 原支付快照为空对象或 NULL 的证据，保存在加密订单内部。已有 SQLite 副本缺少此标记时仍需回查来源。缺少实例 ID 的历史订单可经唯一匹配的原渠道确认到账；回退时核对付款审计、充值流水与渠道订单，保留旧字段的原始值。

0426 沿用 SQLite 0187。重新从 PostgreSQL 采集时，仅选取已知支付身份字段，写入订单的加密快照。原快照为空时也保存已采集的空对象。此前只迁入币种的 SQLite 副本缺少这项证据，需回到同一来源核对；本轮不会在已有账务上重放旧库。回退时核对迁入订单在新端确认的付款与充值流水。

0425 沿用 SQLite 0187。迟到的 EasyPay 通知可能使已归档的取消订单重新可见并产生充值流水。回退前应核对原渠道交易号、订单恢复审计、会员余额及幂等流水。缺少实例或商户快照的旧订单仍需兼容性核查。

0424 沿用 SQLite 0187。本机已取消的 EasyPay 充值订单归档时保存 recover_on_payment 标志及归档审计。迁入订单按旧来源保留原库存和冻结核验。回退时需核对取消、过期、归档及随后发生的渠道付款，异步通知恢复仍待接入。

0423 沿用 SQLite 0187。EasyPay 主动确认后在加密订单中保存确认标记、渠道交易号与付款时间，入账写入已有充值流水。迁入记录需匹配原实例、商户快照与可读取的实例配置。回退前需按站内外部订单号核对渠道付款、订单状态及充值流水。

0422 沿用 SQLite 0187。新建 EasyPay 订单沿用现有加密订单记录，保存实例 ID、商户号快照、支付链接和可用的渠道交易号。回退前需对账已提交网关但仍待确认的订单，保全支付详情及创建审计；恢复数据库备份不会取消网关端订单。

0421 新增 [SQLite 0187](../migrations/0187_active_payment_channels.sql)，将 active_stripe_channels 改名为 active_payment_channels，原有行与外键随表保留。EasyPay 密钥仍写入原实例 ID 绑定的加密配置。旧二进制按原表名访问渠道，回退需恢复匹配的 0186 备份并对账升级后的配置及业务写入。升级与回退待演练。

0420 沿用 SQLite 0186。结单操作可推进同一工单或订单的迁入退款；修复订单累计值同时考虑本机与迁入的成功退款。回退时需一并对账该操作触发的退款回执、资金变动、订单金额以及工单状态和留言。

0419 沿用 SQLite 0186。本机 Stripe 工单退款在已有加密记录中保存渠道终态，旧记录继续通过原请求身份查询。回退前需对账 REFUND_SETTLEMENT_RETRY 记录的渠道回执、资金预占、订单及工单事件，保留同一时点数据库和配套密钥。

0418 沿用 SQLite 0186。后台扫描只对没有提交时间、渠道退款号或本机首次提交标记的 RESERVED 记录执行提交前失败结算，记录失败原因和认领时间。回退时应同时对账退款失败、订单、关联工单、会员冻结释放及邀请返利释放流水。

0417 沿用 SQLite 0186。渠道终态及退款号保存在原退款 ID、订单与用户绑定的加密记录中。迁入工具拒绝携带本机确认或首次提交时间标记的输入。回退前应对账带 REFUND_SETTLEMENT_RETRY 的退款，保全回执、冻结、订单和工单的同一时点备份。

0416 新增 [SQLite 0186](../migrations/0186_imported_refund_scan.sql)，为三种待恢复状态建立按创建时间和 ID 排序的部分索引。新认领的迁入退款在已有加密恢复记录中保存本机首次提交时间。切换回旧服务前需停掉恢复任务，对账已提交和已结算的渠道退款、工单、资金冻结及结算流水；恢复提交前的本机数据库备份不能撤销已发生的渠道退款。

0415 沿用 SQLite 0185。补录按原实例 ID 保存加密配置，并按数据来源屏蔽旧目录中的同一条目。删除已补录实例后继续屏蔽原条目。回退涉及 managed_payment_providers、active_stripe_channels 和 removed_payment_providers，应从同一备份恢复并配套使用原加密密钥。管理员提交凭据的归属和渠道可用性仍需验收。

0414 沿用 SQLite 0185。恢复旧 Stripe 退款需要匹配的原实例配置和可解密的退款身份。查询有回执后更新 SQLite 内的迁入账务副本；回退时需保全旧冻结单、本机结算流水、退款回执、订单及工单的一致备份。仅有脱敏目录时仍待恢复实例凭据。

0413 新增 [SQLite 0185](../migrations/0185_imported_affiliate_reservations.sql)。既有本机预占的 imported 标志默认为 0，旧退款在结算时按原入账顺序认领可归属的预占份额并标记来源。回退需保留分配、原冻结、钱包补扣、邀请返利余额和冲回流水的同一时点备份。升级与恢复待演练。

0412 新增 [SQLite 0184](../migrations/0184_imported_affiliate_point_events.sql)。迁入冻结结算沿用 0183 流水，积分明细按关联冻结单的用途区分会员与邀请人。升级只更新视图。若已有邀请人结算，回退至 0183 会使其积分明细显示为会员退款来源，需保留完整冻结单与流水对账。

0411 新增 [SQLite 0183](../migrations/0183_imported_refund_settlements.sql)。每个原冻结单只允许一笔本机结算流水，升级时新表为空。恢复需一起保全旧冻结单、奖励批次、钱包余额和本机结算流水；仅回退结算表可能导致重复扣取。升级与恢复待演练。

0410 沿用 SQLite 0182。导入候选库写入工单退款快照前，核对该工单引用的退款 ID、用户和订单；冲突出错并回滚当次工单历史事务。已有数据直接按退款账务行回读。缺少加密恢复记录时，只有匹配的旧详情快照可提供公开说明，已存在但无法解密的记录仍报错。

0409 新增 [SQLite 0182](../migrations/0182_refund_query_claim.sql)。查询执行标志用于区分正在调用渠道与等待下一次后台轮询。升级时已有提交中或待确认的记录沿用其原认领期限。回退前需核对在途查询和渠道状态，保全原请求号及资金预占。

0408 沿用 SQLite 0181。会员自助退款写入已有本机退款表，加密记录保存自助来源、原留言和稳定请求号。恢复与回退应同时保全会员工单、退款记录、关联预占、订单、渠道结果和密钥。

0407 新增 [SQLite 0181](../migrations/0181_refund_dispatch.sql)。既有终态记录沿用原状态，新增下次检查时间及每订单最多一笔在途退款的约束。恢复需配套同一时点的资金预占、加密请求身份、退款状态、实例配置及密钥。若已提交渠道请求，回退前先核对渠道结果；本地冻结及稳定请求号不得丢弃。

0406 新增 [SQLite 0180](../migrations/0180_refund_fund_settlement.sql)。0179 已失败的本机退款，只有归属一致且所有已关联冻结都有释放证据时才补记 release。其余记录保留空值。回退前保全退款终态、钱包流水、返利分配和订单的同一时点备份。升级恢复待 Docker 验证。

0405 沿用 SQLite 0179。Stripe 客户端恢复提交时需要原支付意图、请求号、金额与币种；已有渠道退款 ID 时按该 ID 查询。旧记录的恢复和数据对账仍待接入、演练。

0404 沿用 SQLite 0179。EasyPay 退款读取本机加密的实例配置和已有订单快照，失败原因存入原退款记录。只有脱敏目录的历史实例无法验证完整配置，仍待迁移验收。

0403 新增 [SQLite 0179](../migrations/0179_ticket_payment_refunds.sql)。本机工单退款关联 0178 的资金预占，按工单保存尝试序号。退款原因、金额、累计目标和渠道请求身份在加密记录内；旧退款数据继续沿用旧表。恢复需配套保管同一时点的工单、订单、资金流水及支付历史密钥。升级、重启与回退演练待 Docker 验收。

0402 新增 [SQLite 0178](../migrations/0178_refund_fund_reservations.sql)。新表保存本机退款资金预占的请求指纹、金额、钱包冻结 ID 与返利预占 ID。从 0177 升级后新表为空，同 ID 的旧独立冻结不会被自动认领。回退需保全同一时点的关联表、冻结、返利入账与钱包余额。升级与恢复待 Docker 演练。

0401 沿用 SQLite 0177。审批失败后的金额与审核信息写入已有工单字段，无需转换历史记录。升级前已丢失的批准金额不能从重试请求推断。

0400 新增 [SQLite 0177](../migrations/0177_affiliate_refund_capture.sql)。预占记录增加冲回流水 ID 以识别重复结算，钱包事件表复制原记录并增加补扣类型。原来已释放的记录保留终态，旧记录的冲回流水 ID 默认为空。已有成功结算时，恢复 0176 前需对账渠道结果，并保全同一时点的返利流水、退款预占、钱包、批次和明细。升级与恢复待 Docker 演练。

0399 新增 [SQLite 0176](../migrations/0176_affiliate_refund_wallet.sql)，记录邀请人钱包冻结流水和实际奖励批次分配。0175 升级后新表为空，旧预占只有应冻结金额，不能据此补记钱包扣款或释放。回退需恢复同一时点的钱包、批次、返利预占与流水。升级和恢复待 Docker 演练。

0398 新增 [SQLite 0175](../migrations/0175_affiliate_refund_reservations.sql)。新表记录本机退款和返利入账的分配关系。已有预占继续计入可分配额度。回退前应一起保留退款预占、各笔分配记录及返利流水，避免释放其他退款已占用的份额。

0397 新增 [SQLite 0174](../migrations/0174_refund_point_settlements.sql)。0173 冻结记录继续使用原 ID，每笔冻结最多有一条结算记录。回退前需一并保全结算记录、余额及奖励批次，避免恢复后的已结算冻结再次被处理。升级、回退演练待 Docker 验收。

0396 新增 [SQLite 0173](../migrations/0173_refund_point_holds.sql)。新表保存本机退款积分冻结，历史记录沿用原迁入表。新表初始为空。恢复至 0172 前，若已有冻结，应保留相应退款、余额、奖励批次与流水的一致备份。升级与恢复待 Docker 演练。

0395 沿用 SQLite 0172。退款金额解析变更仅影响后续报价与审核；重试时从已保存的 JSON 金额读取，无需重写历史记录。

0394 沿用 SQLite 0172。详情回读不会写库。退款关联变更后，原快照无法展示当前退款时需有同源账务记录、恢复记录与配套密钥。

0393 沿用 SQLite 0172。从加密恢复记录读取最近成功退款的原因，用原累计目标重写订单并更新关联工单。需要修复金额而缺失恢复记录时会回滚当前结单事务。回退前应保存订单、工单和新增时间线消息，以及解密所需的原密钥。

0392 新增 [SQLite 0172](../migrations/0172_refund_recovery_records.sql)。候选库从只读源逐笔收集退款恢复字段，使用候选库支付历史密钥加密，认证数据含退款、订单与用户 ID。写入后解密比对并核对退款总数。0171 候选库原地升级只建空表；已有旧退款时须从同一来源重建以取得原请求号。回退前保存配套数据库、密钥以及新建工单和审核记录。Docker 迁入、升级及恢复待验。

0391 沿用 SQLite 0171。零额度失败时，会员工单写入系统事件；人工批准保存审核人、审核时间、批准金额和待管理员处理状态。恢复旧备份前须保留这些记录，此分支没有资金流水。

0390 沿用 SQLite 0171。恢复旧备份前应保留新增的审核人、审核及解决时间、工单状态和相关消息。驳回操作仅更新工单与时间线。

0389 沿用 SQLite 0171。人工退款申请写入绑定订单的工单、初始消息与已读记录，本次创建不会改变余额或写入渠道退款。回退或重建前应保存新增工单及关联记录。

0388 沿用 SQLite 0171。管理员改状态会同时更新工单时间并写入可选留言和系统事件。退款检查使用来源已核对的订单与退款记录。恢复旧备份前应保留新增的状态、活动时间和消息。

0387 继续使用 SQLite 0171。新建账号工单仅引用本人 Key 的 ID 和显示名称、分组 ID 和名称；名称快照随工单保存。恢复旧备份前应保留备份后新增的工单、首条消息、读取记录。

0386 沿用 SQLite 0171。会员操作更新活动时间和状态，重开时清除解决时间并登记次数，同时保存系统事件。回退前需保留状态变更和事件记录。

0385 新增 [SQLite 0171](../migrations/0171_ticket_messages.sql)。迁移时核对历史消息及关联退款的数量和回读结果，退款归档仅供工单详情展示。0170 迁入候选库原地升级后的 messages 和 refunds 核对字段为空，详情须待从同一只读源重建。回退或重建前须保留新回复和工单状态变更。

0384 新增 [SQLite 0170](../migrations/0170_support_ticket_history.sql)。候选库构建读取固定上游工单主记录及每位查看人的已读时间，保留原 ID、两侧活动时间和订单关联。逐条回读并核对条数后记录来源。0169 迁入候选库原地升级后缺少历史核对记录，工单读取会返回 503。未切流实例可从只读源重建；回退或重建已有新写入的实例前需保留升级后的已读标记。工单消息尚待迁移。

0383 新增 [SQLite 0169](../migrations/0169_support_ticket_settings.sql)。迁移器在旧库只读事务中读取四项工单设置，向候选库写入并核对返回值。旧库已启用工单且可见键为空或缺失时用户可见；分类开关识别 false、0、off、disabled，缺省为启用。0168 候选库原地升级后模块默认关闭，若旧库曾启用，需核对旧设置并恢复，或从只读源重建尚未切流的候选库。回退前保存升级后变更的四项设置。历史工单及消息迁移另行跟踪。

0382 沿用 SQLite 0168。退款报价只读，不新增退款记录或冻结额度。旧单报价依赖本金或渠道本金、历史已退金额及已冲回积分、渠道目录、钱包和订单返利流水。迁移演练需核对分次退款尾差、旧单缺快照错误和恢复副本报价。

0381 新增 [SQLite 0168](../migrations/0168_recover_archived_stripe_orders.sql)。归档记录增加付款恢复标记，历史行默认关闭；本地 Stripe 充值取消并归档后，付款核对视图仍可定位该单。收款恢复基础状态后，原列表重新可见，归档历史保留。回退至 0167 的视图定义会再次隐藏已归档后恢复的订单。回退前须核对归档标记、恢复审计、订单及钱包流水。升级与备份恢复演练待执行。

0380 沿用 SQLite 0167。扫描读取已有加密订单及其到期时间，覆盖升级前由 Rust 创建的 Stripe 充值。迁入的历史展示记录缺少本地建单凭证，跳过过期写入。回退应用会停止该扫描；升级期间产生的 EXPIRED、迟到付款恢复记录和钱包流水需一并保留对账。

0379 沿用 SQLite 0167。到账通知复用已迁入的邮件模板、用户语言和投递历史。支付事件没有提醒周期，旧版投递键以收件人摘要结尾，现行版本按同一事件、订单及收件人计算 v2 键。新投递在 SMTP 接收成功后写 v2 记录。回退或恢复备份时需保留同期订单、账务及投递记录，迁入历史订单不补发邮件。跨版本去重与恢复演练待执行。

0378 沿用 SQLite 0167。重试将本地 Stripe 订单的失败时间、原因及审计保存在现有加密订单记录；钱包入账和成功状态一同提交。回退应用前需核对失败订单、重试审计、入账流水与返利。旧版本不能从管理页面重试这些失败单。历史迁入订单的独立履约凭证仍待接入。

0377 新增 [SQLite 0167](../migrations/0167_recovered_payment_order_status.sql)，仅重建订单状态视图。基础订单仍待支付时显示取消记录，回调恢复付款后显示基础订单的实际状态。取消记录原样保留。升级演练需从 0166 核对取消与恢复两类订单、付款审计和钱包流水；恢复旧视图会让已恢复订单再次显示取消，回退前须冻结写入并对账，避免丢失升级后收到的款项。尚未在 Docker 执行升级和恢复演练。

0376 新增 [SQLite 0166](../migrations/0166_affiliate_rebate_import.sql)。新建候选库在设置、邀请资料及返利流水回读通过后保存来源、实际存在的策略项数、资料与流水条数。来源与支付快照一致时，允许切换后新建的本地订单按迁入策略结算。旧候选库升级只建立空表；尚未切流的候选库可从同一只读源重新构建。已产生新写入的库需保留新增订单与账务并单独对账。回退至 0165 前应核对升级后已完成的充值、赠送批次及返利冻结流水。演练待执行。

0375 沿用 SQLite 0165，将原站的 affiliate_rebate_duration_days 和 affiliate_rebate_per_invitee_cap 纳入预检与候选库设置安装。未采集这些字段的旧候选库不能仅凭缺值判断旧站未设置上限。Docker 演练需对比源设置、邀请资料创建时间、每对用户的累计返利及已冲回额，再核对新充值的到账额度。回退应用前保留返利策略与新增流水快照。

0374 沿用 SQLite 0165。在同一充值事务中更新邀请人冻结及累计额度，写入带付款用户、订单 ID 和解冻时间的返利流水、订单返利积分及审计。回退或恢复时应按订单核对充值两类流水及推广冻结流水。迁入库开启推广的情况仍需补齐旧站策略证据。

0373 新增 [SQLite 0165](../migrations/0165_payment_recharge_credits.sql)。每笔本地充值的本金和赠送流水分别以订单号和账户类型保证唯一，保存入账前后余额。升级不回填历史充值。回退到 0164 前先冻结写入，核对新增流水、累计充值、赠送批次、钱包余额和订单完成状态；升级与恢复演练待本地 Docker 验收。

0372 沿用 SQLite 0164。主动查单确认收款后，更新既有加密订单并添加付款审计。恢复时需区分已确认收款的 PAID 与已完成入账的 COMPLETED，按渠道交易号、付款时间和钱包流水逐笔核对。迁入实例补录凭据与 PAID 后恢复发放仍待接入。

0371 新增 [SQLite 0164](../migrations/0164_payment_order_trade_lookup.sql)，为未删除订单的商户单号建立非唯一索引。迁入历史若存在可见重号，公开查询返回未找到。索引不改写历史订单；升级耗时与恢复 0163 备份待 Docker 演练。限流窗口保存于服务进程，进程重启后重新计数。

0370 沿用 SQLite 0163。Compose 透传 PAYMENT_RESUME_SIGNING_KEY 与 TOTP_ENCRYPTION_KEY，默认均为空。原部署显式配置的 32 字节十六进制 TOTP 密钥可作为旧令牌验证密钥；仅配置该密钥时也用于签发。恢复或回退需保留与源订单对应的签名配置，密钥不随数据库迁移。跨 Go/Rust 令牌及密钥轮换演练待 Docker 验收。

0369 沿用 SQLite 0163。在本地 Stripe 新订单的加密快照中按需保存规范化返回地址。早期订单可以没有该字段。拒绝非法返回地址的订单沿用既有 FAILED 状态；恢复演练需核对失败订单仍能按用户查询、没有渠道交易号和钱包变动。

0368 沿用 SQLite 0163。本地 Stripe 待支付订单通过既有加密记录保存规范化请求表单和渠道身份；创建回执中的 client_secret 不写入订单或审计。恢复副本或回退应用前，需按商户订单号与渠道交易号对账，尤其是渠道已受理但本地尚未保存回执的待支付订单。恢复流程尚待实现与演练。

0367 新增 [SQLite 0163](../migrations/0163_payment_feature_settings.sql)。新表保存管理员在原生安装或特定迁入来源上修改的支付开关，升级时默认空表，沿用旧库已核对的状态。来源核对失败时，新视图也不返回有效开关。回退 0162 需恢复升级前备份，核对升级后的开关及订单写入；升级和恢复演练待 Docker 阶段执行。

0366 新增 [SQLite 0162](../migrations/0162_active_stripe_channels.sql)。旧版本创建的本地实例均为停用状态，升级无需解密回填。启用后在配置写事务中保存公开渠道信息与可发布键，删除实例时级联清理。固定上游未规定多个启用 Stripe 的取键顺序，本地优先沿用仍有启用实例的迁入快照，其次按本地实例 ID 升序取首行。升级前备份数据库及独立密钥；回退到 0161 使用配套备份，先核对升级后新增的配置和账务写入。空库升级、旧库升级与恢复核对待 Docker 演练。

阶段 0365 沿用 SQLite 0161。新建本地渠道的加密文档保存创建时间，既有密文仍可读。早期本地记录缺少创建时间时，编辑回执省略该字段。更新同时提交退款开关和重新加密的配置，回退代码无需转换表结构；恢复后应核对配置、退款开关和在途订单保护。[本地存储](../src/user_directory/provider_directory/managed.rs)

阶段 0364 新增 SQLite 0161。删除本地实例会移除其加密配置；迁入实例按来源及 UUID 保存删除记录，原始目录和历史订单继续用于对账。0160 升级时删除表为空。回退需要使用升级前数据库备份和配套密钥，并核对新发生的删除，以免已移除渠道重新参与收款或退款。[数据库迁移](../migrations/0161_removed_payment_providers.sql)

阶段 0363 新增 SQLite 0160，本地渠道配置密文绑定实例 UUID 和退款开关。由 0159 升级只增加空表，已有目录继续从迁移快照读取。回退需使用升级前备份与配套密钥，并核对升级后创建的实例及退款设置。空库、升级和备份恢复待 Docker 演练。[数据库迁移](../migrations/0160_managed_payment_providers.sql)

阶段 0362 新增 SQLite 0159。新候选库从同一 PostgreSQL 快照读取全部支付实例，按上游规则移除敏感配置键，使用候选库密钥加密管理目录并校验读回。运行凭据仍待单独接入。0158 旧候选升级时只创建空表，需从对应上游重建候选库以取得完整目录；回退使用升级前的备份及配套密钥。空库、旧版升级和恢复演练待 Docker 验收。[数据库迁移](../migrations/0159_payment_provider_directory.sql)

阶段 0361 沿用 SQLite 0158。新充值失败订单写入现有加密订单表，保留选定实例 UUID、本金、应付金额、赠送档和来源。恢复后按交易号核对 FAILED 订单及本人列表，检查没有入账流水。回退代码无需表结构转换，切回旧库前仍需对账新增记录。[订单写入](../src/user_directory/payment_orders/opening.rs)

阶段 0360 沿用 SQLite 0158，新增钱包订单的来源字段存入现有加密订单文档。旧订单的来源仍取自历史快照，缺失时不回填。回退本阶段代码无需修改表结构，恢复副本时仍需配套数据库密钥。[钱包订单](https://github.com/AsukaCC/EasyApi/blob/f23233d4dd4f2b13b78291207f1238072dcc041a/src/user_directory/payment_orders/purchase.rs)

阶段 0359 沿用 SQLite 0158。调度使用启用实例快照中的原 UUID 与已迁入订单的 provider_instance_id 对账，读取加密订单中的创建时间、支付时间和应付金额。老快照缺失实例身份时需要从旧源重建候选库。该步骤没有新增持久化写入，回退代码无需转换已有数据。[渠道用量与调度](../src/user_directory/payment_orders/dispatch.rs)

阶段 0358 沿用 SQLite 0158，在新候选库的渠道快照 JSON 内附上实例 UUID、排序和支付模式。旧快照仍可用于页面展示；其缺失字段只能从对应的上游来源补齐，目前可通过重新构建候选库获取。导入器只投影启用实例的这些字段，快照沿用原有公开配置白名单。此阶段回退无需转换表结构；尚待实际验证首次与重复构建的结果。[导入实现](../src/bin/easyapi-users/payment_config.rs)

阶段 0357 沿用 SQLite 0158 和已有的赠送档、手续费配置。定价在下单时计算，既有订单仍以原支付记录中的金额为准。此阶段只读，无数据回填或回退转换。迁移副本应按旧配置逐档核对手续费、赠送额与本金限额。[定价实现](../src/user_directory/payment_orders/pricing.rs)

阶段 0356 从同一来源的支付配置和渠道快照读取支付方式、来源及币种。迁移副本应分别验证空渠道目录、单币种和多币种实例。缺少渠道快照的旧候选库仍需补入对应来源的快照。沿用 SQLite 0158，此阶段回退代码无需转换数据。[渠道快照](../migrations/0156_checkout_channels.sql)

阶段 0355 沿用 SQLite 0158。充值限额从当前订单视图及原加密快照计算，沿用迁移后的支付时间、本金和取消记录。该检查只读，没有新增表或数据回填，回退本阶段代码无需转换数据库。迁移副本后续按用户核对待支付笔数、UTC 当日充值本金与剩余额度。[实现](../src/user_directory/payment_orders/recharge_limit.rs)

阶段 0354 继续使用 SQLite 0158。新钱包订单在同一事务提交支付记录、冻结与核销流水、库存消耗、订阅或排队回执和两条审计。完成时随状态重新加密订单，沿用既有密钥和读回接口。切回旧实例前，需按交易号对账切换后新增的订单、用户余额、赠送批次、库存及订阅权益。尚待恢复副本演练。[订单写入](https://github.com/AsukaCC/EasyApi/blob/f23233d4dd4f2b13b78291207f1238072dcc041a/src/user_directory/payment_orders/purchase.rs)

阶段 0353 沿用 SQLite 0158。订单权益读取已加密的订单快照，激活来源、待激活记录、重置卡与分配审计沿用现有表。恢复后需按订单 ID 对账订阅或排队记录、卡片批次、核销流水及分配审计。本轮无数据库结构变更。[事务契约](../tests/wallet_debit.rs)

阶段 0352 新增 SQLite 0158，结算表按冻结 ID 唯一保存核销或释放流水。由 0157 升级时，原冻结继续占用预留库存，已有余额和批次保持原值。回退须使用 0157 备份与对应密钥，并对账切换后所有已结算订单的库存、冻结金额、批次剩余及流水。空库升级和恢复副本仍待 Docker 演练。[数据库迁移](../migrations/0158_subscription_hold_settlements.sql)

阶段 0351 新增 SQLite 0157，为切换后的订阅订单保存冻结回执、赠送批次分配及冻结前后余额，并将预留计入套餐读视图。由 0156 升级时新增表为空，旧库存和冻结记录沿用原表。回退使用 0156 备份及配套密钥，已产生新订单时须先核对订单、库存、钱包、批次及流水。恢复副本验证待 Docker 演练。[数据库迁移](../migrations/0157_subscription_order_holds.sql)

阶段 0350 沿用 SQLite 0156。订单预检读取当前商品、钱包和开关，无新增持久化记录或数据转换。恢复演练需用同一请求比对原库与恢复副本的金额范围、余额不足、商品销售状态与可售库存。[HTTP 契约](../tests/auth_http/payment_config.rs)

阶段 0349 沿用 SQLite 0156。结账读取使用已迁入的渠道快照、套餐及当前钱包，展示金额按现有定点余额计算。恢复演练需按同一用户比对可用、冻结、透支和总余额，并核对套餐与支付方式。此次回退无需数据库转换。[恢复演练](../scripts/legacy_payment_config_fixture.py)

阶段 0348 新增 SQLite 0156，保存启用渠道的公开展示资料及两个可见来源设置，与支付配置同事务写入并读回。需要解密的历史 Stripe、Airwallex、易支付配置使用旧密钥取得展示字段。候选库缺少这份快照时，限额读取返回 503。由 0155 升级的已迁移实例需从原快照重新构建候选库；回退可恢复 0155 备份及配套密钥。本地 Docker 将核对原库、候选与恢复副本的方式、币种、名称及上下限。[迁移脚本](../migrations/0156_checkout_channels.sql)

阶段 0347 沿用 SQLite 0155。会员支付配置和在售套餐读取现有配置、商品、分组和库存记录。恢复演练需核对会员可见性、订阅开关、分组译名、峰时倍率、可售量及价格别名。此次服务回退无需转换数据。[HTTP 契约](../tests/auth_http/payment_config.rs)

阶段 0346 新增 SQLite 0155。从已有 0154 快照初始化可编辑套餐，新的候选库在写入套餐快照时同步建立可编辑记录。编辑和删除保留原库存、商品快照、订单和取消记录。列表与写入校验使用扣除已释放预留后的冻结数。回退时使用 0154 备份及对应密钥，另行对账并保留切换后新增、修改、删除的商品。空库、升级、重建及恢复副本均待本地 Docker 演练。[迁移脚本](../migrations/0155_managed_payment_plans.sql)

阶段 0345 将 SQLite 从 0153 升至 0154。套餐的 17 项资料按原 ID 写入详情表，价格按 PostgreSQL 定点文本保存，库存及预留沿用现有表。详情、库存和订单预留在同一事务内逐行读回核对。含套餐的旧候选库升级后须用新迁移器从原库重新构建，缺少详情时列表返回 503。回退使用升级前备份及配套密钥。空库升级、原库与恢复副本的价格、销售状态、库存和重置卡对账均待 Docker 演练。[SQLite 迁移](../migrations/0154_payment_plan_details.sql) · [合成对账样本](../scripts/legacy_stock_fixture.py)

阶段 0344 沿用 SQLite 0153。密钥分配沿用现有订阅记录、同平台待激活队列与分配来源。恢复时比对立即生效与排队两种记录的 ID、分配人、到期或预计激活时间，并按用户核对批次部分失败后的实际入库数量。[单项分配](https://github.com/AsukaCC/EasyApi/blob/dfda81d802774b467f03f3d402cc61a3173fa5ae/src/subscriptions/assign.rs) · [批量分配](https://github.com/AsukaCC/EasyApi/blob/dfda81d802774b467f03f3d402cc61a3173fa5ae/src/subscriptions/assign/bulk.rs)

阶段 0343 新增 SQLite 0153，在候选库单独保存仍有效的旧密钥幂等记录及已核验的续期响应。迁移报告的 `scoped_admin_replay_audit.records` 包含所有未过期密钥范围的记录，`replayable` 仅计可返回的续期回执。预检演练、发布与重新构建均须核对这两个数。由 0152 升级的旧候选库缺少密钥回执清单；携带幂等键的新续期请求若未命中本地回执，将返回数据源未核验错误。切换前应用新迁移器从原快照重新生成候选库。回退应恢复升级前的数据库和对应密钥，并对账切换后新增的续期及队列变更。[迁移脚本](../migrations/0153_scoped_extend_replays.sql) · [恢复演练](../scripts/legacy_reset_card_fixture.py)

阶段 0342 沿用 SQLite 0152。切换后的管理密钥续期回执写入现有回执表。当前迁移器只搬运普通管理员会话的历史续期回执；旧库仍有效的管理密钥回执若未迁入，跨切换重试可能再次调整订阅。该缺口保留在迁移验收范围内，需覆盖在旧服务执行、在新服务重试并比对到期时间与队列的流程。[回执迁移](../src/bin/easyapi-users/weekly_replays.rs)

阶段 0341 沿用 SQLite 0152。密钥发起的操作复用现有订阅、待激活队列和操作事件表。恢复演练需对照撤销时间、恢复后的订阅 ID、当前排队关系、重置窗口与操作人，核对已有重置卡数量。本阶段无需表结构升级。[生命周期](https://github.com/AsukaCC/EasyApi/blob/dfda81d802774b467f03f3d402cc61a3173fa5ae/src/subscriptions/lifecycle.rs)

阶段 0340 沿用 SQLite 0152。恢复副本中按旧订阅、用户和分组 ID 核对分配人、撤销时间、备注、窗口起点和用量，并分别检查总表与单项详情返回的状态。本阶段无需表结构升级或数据回填。[订阅读取](https://github.com/AsukaCC/EasyApi/blob/dfda81d802774b467f03f3d402cc61a3173fa5ae/src/subscriptions/admin.rs)

阶段 0339 沿用 SQLite 0152。全站用量读取继续使用原生结算记录或既有管理用量归档。恢复演练需在相同查询窗口内比对标识、上游模型、费用及统计总数，并检查受限明细只含允许字段。单用户兼容响应无法用于用量对账。[归档和明细](../src/usage_history/admin/repo.rs)

阶段 0338 沿用 SQLite 0152。恢复副本中需按旧 ID 核对迁入用户的资料、分组、倍率、余额和自定义属性。分别比对列表与单项的冻结余额，以及添加和撤销权限后的字段集合。本阶段无需表结构升级或数据回填。[用户读取](../src/user_directory/mod.rs)

阶段 0337 沿用 SQLite 0152。原生钱包的余额调整、流水和幂等回执仍在同一事务提交。旧管理员会话的回执可沿用，管理密钥通过独立摘要写入同一张回执表。恢复演练需分别核对迁入历史流水和切换后原生钱包的调整金额、累计充值与回执，验证在回执有效期内重试不会重复入账。[调整实现](../src/user_directory/balance_write.rs)

阶段 0336 沿用 SQLite 0152 和既有平台额度归档。恢复后需对同一用户比对日、周、月的上限、用量和起始时间，覆盖切换后通过管理密钥更改的上限与重置的单个窗口。本阶段无需表结构升级或回退脚本。[额度读取](../src/user_directory/platform_quotas.rs)

阶段 0335 沿用 SQLite 0152，从现有代理视图读取迁入记录。受限查询无需解密认证字段。恢复演练需核对旧代理的状态、到期时间、已选 ID 顺序和受限密钥的授权范围。本阶段无需数据转换或回退脚本。[候选查询](../src/proxies/read/candidates.rs)

阶段 0334 使用既有 SQLite 0152，无需升级表结构。恢复副本中应核对公告创建人和更新人、阅读回执及三种密钥的权限与撤销状态。回退服务版本时应保留切换后新增或编辑的公告及阅读记录。[公告存储](../src/announcements/repo.rs)

阶段 0333 沿用 SQLite 0152。管理密钥查询使用现有的用户倍率覆盖、复合路由记录及各自的迁移清单；读取无需转换数据。恢复副本中需核对同一分组通过管理员会话及全局分组读取密钥返回的倍率、RPM 和路由内容。[倍率查询](../src/groups/overrides.rs) · 路由查询（0461 已下线）

阶段 0332 沿用 SQLite 0152，在现有分组配置对象内更新模型展示字段。恢复演练需同时核对开关、模型顺序、其他配置和切换后产生的调度事件。更新缺少配置对象的历史记录会返回错误并回滚。[请求校验](../src/groups/update/selection.rs)

阶段 0331 沿用 SQLite 0152，列表从已有分组、模型展示配置和密钥策略生成。该阶段不修改分组记录。恢复验收需比对受限密钥的可见分组 ID、分页总数、模型展示配置和停用分组筛选结果。[列表及详情](../src/groups/admin.rs)

阶段 0330 沿用 SQLite 0152，读取既有分组策略和模型展示配置。读取详情不会改写分组或规则。恢复演练需分别使用基础、模型、全局分组读取和全权限密钥核对分组字段，尤其检查其他分组的规则不能扩大本分组可见字段。[权限判定](../src/settings/scoped_keys.rs)

阶段 0329 沿用 SQLite 0152，从既有管理密钥策略读取所选分组、全部分组及平台范围。读取候选列表不会修改账号映射或分组绑定。恢复后需核对规则中的分组 ID 与恢复库的实际分组，以及密钥撤销状态和拒绝访问回执。[规则判定](../src/settings/scoped_keys.rs)

阶段 0328 沿用 SQLite 0152。默认模型别名来自固定上游常量，不写入账号凭据或分组配置。迁入账号的 `model_mapping` 仍由账号导入流程保留。恢复演练须核对显式自定义映射、未设置映射的账号和迁入管理密钥的授权状态。[目录及读取实现](../src/accounts/models.rs)

阶段 0327 沿用 SQLite 0152。历史统计从原生结算或校验过的管理员归档读取。迁入账号按来源关联旧账号 ID，使用每条用量记录当时的成本及倍率。恢复演练需要在相同的时区和时间段比对旧库的每日金额、模型、两个方向的端点以及峰值日。此读取流程没有数据库升级或持久化写入。[历史统计](../src/usage_history/admin/account_history.rs)

阶段 0326 沿用 SQLite 0152。今日统计读取原生已结算记录或现有管理员用量归档；账号经导入重新分配 ID 时，按来源及旧 ID 查账。统计不修改余额、用量、来源绑定或账号记录。恢复副本上须对照旧库同一时区、同一日期、同一账号的五项统计，覆盖倍率和账号成本覆盖值。[归档 HTTP 契约](../tests/auth_http/admin_usage.rs)

阶段 0325 沿用 SQLite 0152。已导入账号的缓存开关、账单、新旧配额快照继续来自既有加密扩展，首次读取不会改写旧值。表单保存仅写入提交的设置，快照以库中观测记录为准。回退时核对切换后修改的开关值；数据库与对应密钥的恢复和页面读回待 Docker 演练。[表单字段](../src/accounts/grok_editor.rs)

阶段 0324 沿用 SQLite 0152 和账号加密扩展格式。旧账号 JSON 的布尔型 `grok_media_eligible` 保留原值，null 清除覆盖，Grok 行的其他类型进入导入错误结果。专用接口仅更改覆盖值；切换前备份和回退副本须配套保留密钥，并对账切换后的账号编辑。旧格式混合导入、恢复后资格读回仍待 Docker 验证。[账号导入校验](../src/accounts/dto.rs)

阶段 0323 新增 SQLite 0152，为低余额提醒记录领取期限和标识。0151 的未投递记录升级后可领取；投递前按迁入的 v2 与旧键核对偏好和已发状态。成功回写在同一事务内保存历史键与队列回执。SMTP 接受后且回写前进程中断可能重发，恢复副本须结合 SMTP 接受记录对账。回退使用升级前备份及对应密钥，核对切换后产生的偏好和回执。[迁移 SQL](../migrations/0152_balance_low_delivery.sql)

阶段 0322 新增 SQLite 0151，用于保存低余额提醒的收件人、UTC 日期、扣费后可用余额、有效阈值和充值链接。空库与 0150 升级库从空队列开始；迁入的用户邮箱与阈值继续沿用资料表。恢复或回退时须核对升级后产生的扣费回执及提醒记录，旧程序无法处理新队列。空库、0150 升级及恢复副本对账待 Docker 演练。[迁移 SQL](../migrations/0151_balance_low_alerts.sql)

阶段 0321 新增 SQLite 0150，持久化通知验证码摘要、短期发送预留和用户频率限制。旧实例未完成的验证码需要重新申请；已迁入用户的额外邮箱和状态继续保存在原资料表中。回退时使用升级前数据库及对应密钥，核对切换后新增或已验证的地址。0149 升级、发信期间重启及恢复副本均待 Docker 验证。[迁移 SQL](../migrations/0150_notify_email_codes.sql)

阶段 0320 沿用 SQLite 0149。管理员编辑器读写既有的通知模板覆盖表；旧库迁入的同名覆盖可在原设置页继续编辑。恢复官方版本会删除单个事件和语言的覆盖记录，需要还原自定义内容时从操作前备份核对该键值。候选库迁入、页面读回、恢复及实际投递待 Docker 验证。[模板目录](../src/settings/mail_templates/catalog.json)

阶段 0319 新增 SQLite 0149，保存 API 基址、订阅提醒领取标识和到期时间。完整候选库构建读取旧库 API 基址并核对写入结果。0148 的待发提醒升级后可领取。恢复副本时核对待发状态、历史投递与 SMTP 接受记录；邮件被接受后、写回前进程退出可能造成重发。回退须携带数据库与对应密钥，并对账切换后的偏好与已发记录。[迁移 SQL](../migrations/0149_reminder_delivery.sql)

阶段 0318 新增 SQLite 0148。完整候选库构建读取旧库退订签名密钥，去除首尾空白，加密写入专用表并解密对账。密钥缺失或为空时保留空表；直接升级 0147 的库需另从原库构建候选库才能验证旧邮件链接。恢复副本必须携带对应外部密钥；回退到原服务前须对账切换后写入的退订偏好。旧邮件点击及恢复演练待 Docker 实测。[迁移 SQL](../migrations/0148_email_unsubscribe_secret.sql)

阶段 0317 新增 SQLite 0147。完整历史预检和候选库构建迁入旧库 `notification_email_preference:`、`notification_email_delivery:` 前缀记录，保留原键和值，含空字符串。对账检查逐键值与记录总数，遇到冲突回滚。直接从 0146 升级时新表为空，已有候选库需从旧库重新构建才能带入这些记录。回退须保留原数据库及密钥，核对恢复点后新增的投递与偏好。旧链接签名密钥迁移另行实施。[迁移与对账](../src/bin/easyapi-users/notification_records.rs)

阶段 0316 新增 SQLite 0146，空库及升级库从空的订阅到期提醒表开始，运行时扫描填充待发记录。旧实例的历史投递与退订偏好仍待迁入，实际投递尚未接入。回退演练须保留数据库和对应密钥，核对待发记录及原实例的已发标记。0145 升级、恢复副本及扫描对账待 Docker 验证。[迁移 SQL](../migrations/0146_subscription_expiry_reminders.sql)

阶段 0315 新增 SQLite 0145，空库与升级库以 NULL 表示继承上游默认开启。旧设置去首尾空白、忽略大小写后，`false`、`0`、`off`、`disabled` 均迁为关闭，其余显式值迁为开启。候选库事务保留相同生效值，拒绝与源值不同的显式目标配置。回退演练使用升级前备份与对应密钥，记录升级后管理员对开关的改动。0144 升级和恢复副本读回待 Docker 验证。[迁移 SQL](../migrations/0145_subscription_expiry_notice.sql)

阶段 0314 沿用 SQLite 0144。历史预检读取旧库 `account_quota_notify_enabled` 和 `account_quota_notify_emails`，构建候选库时在事务内写入并读回。旧字符串数组清理首尾空白、跳过空地址，其余条目保留顺序及重复，默认未验证。对象数组保留验证和停用标志。格式损坏会阻止构建，错误消息不含地址。切换前可丢弃候选库重新构建；已切换实例的回退需核对切换后新增的告警和投递结果。源库只读、恢复副本及真实页面读回待 Docker 验证。[实现及重跑契约](../src/bin/easyapi-users/quota_notices.rs)

阶段 0313 新增 SQLite 0144，为告警队列保存下次可领取时间和尝试次数。0143 中未投递的记录升级后立即可领取，已投递记录继续跳过。恢复副本时应核对 SMTP 接受记录与数据库的投递时间。SMTP 接受与 SQLite 确认之间中断可能造成重发。回退演练使用升级前备份、对应密钥及升级后的投递记录。空库、0143 升级和恢复对账待 Docker 验证。[迁移 SQL](../migrations/0144_account_quota_delivery.sql)

阶段 0312 新增 SQLite 0143，用于保存跨阈值时的账号名称、平台、维度、收件人和金额快照。新库及升级库从空队列开始；后续结算生成的通知按账号、维度、邮箱与 UTC 日期去重。旧程序回退后无法处理该队列。恢复时需核对结算回执与待投递记录，0142 升级及恢复副本对账留待 Docker 验证。[迁移 SQL](../migrations/0143_account_quota_alerts.sql)

阶段 0311 新增 SQLite 0142，为全局配额通知设置添加开关及收件人列表，升级默认关闭且列表为空。账号级字段沿用原加密扩展。空库、0141 升级、旧实例全局收件人迁入及恢复副本对账尚待验证。回退演练使用升级前备份与对应密钥。[迁移 SQL](../migrations/0142_account_quota_notifications.sql)

阶段 0310 沿用 SQLite 0141。管理员执行通用重置时，加密账号扩展中的累计用量与窗口时间被修改；请求回执和历史扣款不受该操作影响。恢复重置前的用量需对照操作前备份、对应密钥与重置后的计费记录。旧包导入后的重置及恢复副本对账待 Docker 验证。[重置事务](../src/accounts/quota.rs)

阶段 0309 新增 SQLite 0141，为付费请求回执记录准入时是否启用账号配额。旧回执默认关闭计量，升级后恢复时沿用旧行为。新结算写入加密账号扩展字段；回退到旧程序会影响后续计量。回退演练需保留数据库及密钥，并对账升级后产生的真实扣款、用量和未结算回执。空库、0140 升级与恢复副本均待 Docker 验证。[迁移 SQL](../migrations/0141_account_quota_meter.sql)

阶段 0308 沿用 SQLite 0140。配置和计算出的窗口起点及重置时间写入账号加密扩展字段。已有固定窗口首次编辑时，早于当前周期的起点会更新，对应旧用量会清零；恢复编辑前的用量需使用操作前备份与对应密钥。旧包字段读回、窗口对账及恢复演练待 Docker 验证。[窗口实现](../src/accounts/quota.rs)

阶段 0307 沿用 SQLite 0140。新账号写入现有加密账号表，带键创建的回执复用现有加密回执表，并使用独立的账号操作标签。回退程序保留账号和分组，但缺少新的创建入口；恢复演练需携带数据库对应密钥，同时核对代理及账号两种创建回执。旧包导入与手工创建仍使用各自的重复处理规则。[创建保存](../src/accounts/create.rs)

阶段 0306 沿用 SQLite 0140。批量编辑将合并后的 OpenCode 协议配置及凭据摘要写回当前账号。由 Go 切换到 Zen 时移除旧 Go 用量快照和自动刷新标记，回退程序不会恢复这些字段；恢复编辑前状态需使用对应备份及密钥。旧包批量更新后的导出、重导与恢复副本待 Docker 核验。[保存路径](../src/accounts/bulk_credentials.rs)

阶段 0305 沿用 SQLite 0140。导入时规范化协议规则的模式字符串，剔除规则对象中的额外字段，并保留数组顺序。重复检查同时比较本次输入规范化前后的凭据摘要。程序回退后配置仍在加密凭据中；恢复被清除的规则需要操作前备份及对应密钥。历史导入记录、重复导入及恢复副本待 Docker 核验。[导入实现](../src/accounts/import.rs)

阶段 0304 沿用 SQLite 0140。批量保存把模型与请求头配置写入现有加密凭据，并在同一事务更新凭据摘要。回退程序会保留已写入的配置。迁入后批量变更、旧包重导、恢复副本上的模型选择及请求头转发待 Docker 对账。[写入逻辑](../src/accounts/bulk_credentials.rs)

阶段 0303 沿用 SQLite 0140。批量编辑会写入现有账号名称、代理引用及加密扩展字段。母账号代理与其 Spark 影子代理在同一事务内变更；快照清除后需要重新探测。回退程序保留已写入的值，恢复操作前的代理和快照需使用操作前备份及对应密钥。导入后批量编辑、备份恢复及探测状态对账待 Docker 验证。[写入路径](../src/accounts/bulk_metadata.rs)

阶段 0302 沿用 SQLite 0140。已有 OpenAI 账号在单账号编辑提交扩展字段时沿用已保存的布尔值，缺省按关闭处理。批量保存母账号与同步影子在同一事务内写入加密配置。程序回退后已保存值仍在，恢复原配置需使用变更前备份和对应密钥。旧包导入后开关读回、重复导入与恢复副本对账待 Docker 验证。[保存实现](../src/accounts/edit.rs)

阶段 0301 沿用 SQLite 0140。批量编辑合并加密凭据与扩展配置，能力变化同步更新凭据摘要。程序回退后写入的模式和能力仍保存在原字段。迁入账号批量编辑后的备份重导、查重及恢复副本的路由选择待 Docker 验证。[保存逻辑](../src/accounts/bulk_openai.rs)

阶段 0300 沿用 SQLite 0140。旧账号包中的能力数组与布尔映射保存在原加密凭据内。回退程序后已有配置仍在，旧版 WS 调度可能跳过携带该字段的账号。恢复副本上的端点设置和实际路由待 Docker 对账。[能力判定](../src/accounts/dto.rs)

阶段 0299 沿用 SQLite 0140。导入账号的模型映射继续保存在原有加密凭据中，编辑时重新计算凭据摘要；程序回退保留已写入的映射。旧包再次导入、模型选择与恢复副本对账待 Docker 验收。[账号编辑](../src/accounts/edit.rs)

阶段 0298 新增 SQLite 0140，保存探测索引重算标记、到期时间及全局最近扫描分钟。旧账号首次参与扫描时分批读取加密配置计算索引，原开关与快照继续决定是否到期。配置更新触发重算。Docker 需核对空库、0139 升级、包含历史快照的恢复副本，以及回退到升级前备份及对应密钥后的账号状态。[迁移 SQL](../migrations/0140_billing_probe_schedule.sql)

阶段 0297 沿用 SQLite 0139，重叠请求的共享状态仅存在于服务进程内。迁入账号的快照和倍率仍由原事务写入；重启后新的刷新重新探测。恢复副本上的并发刷新及进程中断前后的快照对账待 Docker 验证。[探测任务](../src/accounts/billing_probe.rs)

阶段 0296 沿用 SQLite 0139。批量探测逐账号复用手动探测事务，更新账号快照和符合条件的倍率。回退后已提交的结果仍在数据库。迁入账号的混合批次、重复 ID 及恢复副本逐项对账待 Docker 验证。[批量写入路径](../src/accounts/billing_probe.rs)

阶段 0295 沿用 SQLite 0139。手动探测在现有账号加密扩展写入快照，符合条件时在同一事务更新倍率定点列。回退程序后已写入的倍率仍然生效，恢复探测前值需使用原备份或重新设置。迁入后首次探测、失败时旧快照保留及数据库恢复待 Docker 验证。[提交逻辑](../src/accounts/billing_probe.rs)

阶段 0294 新增 SQLite 0139，创建全局计费探测设置表并写入固定上游默认值。该迁移仅写入全局设置，账号自身的探测资格和已保存开关另行控制。Docker 需核对从空库和 0138 升级、重启读回；回退演练使用升级前数据库备份及对应密钥。[迁移 SQL](../migrations/0139_billing_probe_settings.sql)

阶段 0293 沿用 SQLite 0138，探测与同步开关复用加密扩展字段，手动倍率写入现有定点列。旧账号包导入继续清理受管探测字段。迁入后由管理员启用，回退程序后数据库保留已保存的设置。恢复副本的开关、倍率及后台探测状态待 Docker 核对。[账号编辑](../src/accounts/edit.rs)

阶段 0292 沿用 SQLite 0138。Responses WebSocket 握手从迁入账号的现有加密凭据读取覆写。程序回退后，旧调度器可能跳过携带覆写字段的 OpenAI API Key 账号。旧账号包迁入、数据库恢复后的握手与计费待 Docker 验证。[账号选择](../src/accounts/openai_ws.rs)

阶段 0291 沿用 SQLite 0138。直连 Anthropic 接口读取已迁入账号的加密覆写配置；配置会影响后续发送的请求。程序回退后旧调度器可能跳过带覆写字段的账号。迁入账号与恢复副本在两条接口上的可调度性、计费及头部实际发送待 Docker 验证。[调度读取](../src/accounts/dispatch.rs)

阶段 0290 沿用 SQLite 0138。新导入的覆写配置在账号凭据加密前校验并规范化，跨批次检查包括以前各阶段的摘要。旧库没有批量回填；模型目录出站时跳过旧配置内的受保护头。回退后已保存的规范形式仍在库中。重导旧包和恢复副本的实际发送需在 Docker 核验。[导入](../src/accounts/import.rs) · [共用规则](../src/accounts/header_overrides.rs)

阶段 0289 沿用 SQLite 0138。新导入的有效 TOTP 以规范形式保存，查重也匹配同一输入在规范化前及 OpenAI 资料补全前的旧摘要。已有账号不回填，既有回执按原逻辑重放。程序回退后已保存的规范化值仍可读；重导同一原包、旧版本回执到期后的行为及备份恢复待 Docker 演练。[凭据导入](../src/accounts/import.rs)

阶段 0288 沿用 SQLite 0138，登录资料保存在现有账号加密字段。专用查看接口可读取已迁入资料；经编辑的 TOTP 保存为规范化形式，省略的敏感字段继续保留，账号摘要同步更新。程序回退会保留已提交的编辑；恢复轮换前的值需要原备份和对应密钥。旧包逐行校验与恢复后的读回仍待验证。[加密资料读写](../src/accounts/login_records.rs)

阶段 0287 沿用 SQLite 0138。旧格式导入与普通 OpenAI OAuth 凭据编辑共用摘要算法；轮换在同一事务写入加密内容、摘要、母账号与活动 Spark 影子的套餐字段。回退程序后轮换结果仍在库内，恢复旧令牌需要轮换前备份及对应密钥。导入、轮换、重复识别和恢复后的实际对账待 Docker 验证。[凭据摘要](../src/accounts/crypto.rs) · [编辑契约](../tests/auth_http/accounts.rs)

阶段 0286 沿用 SQLite 0138，影子模型配置写入自身原有加密字段并更新摘要。现有影子映射可随详情读取。旧版账号文件仍按上游约定排除影子；数据库快照恢复后的映射及母账号归属待 Docker 对账。[详情实现](../src/accounts/list.rs)

阶段 0285 沿用 SQLite 0138 的代理引用、影子归属及加密配置。单账号换代理与影子同步同事务提交，程序回退后已写入的引用仍有效。迁入账号更换代理后的备份导出、旧计费快照失效及恢复副本读回待 Docker 验收。[编辑实现](../src/accounts/edit.rs)

阶段 0284 沿用 SQLite 0138。单账号编辑复用账号调度列及分组关系表；回退程序后已提交的到期、倍率和分组继续保存在库内。旧包导入后再编辑、受保护导出和恢复副本的配置对账待 Docker 验收。[编辑实现](../src/accounts/edit.rs)

阶段 0283 沿用 SQLite 0138。单账号局部更新复用现有账号行、加密配置及调度事件。回退程序后已提交的名称、备注及响应头仍保存在数据库。迁入账号及恢复副本上的局部更新、私有凭据保留和调度读取待 Docker 核验。[实现](../src/accounts/edit.rs)

阶段 0282 使用已有 `message_calls.upstream_request_id` 列，沿用 SQLite 0138。新计量记录使用账号配置的 HTTP 响应头，WebSocket 新记录为空。已写入的本地历史及从旧库迁入的上游标识保留原值。升级与回退均影响后续写入，跨版本记录及恢复后读回待 Docker 对账。[计量写入](../src/personal_keys/gateway/messages.rs)

阶段 0281 沿用 SQLite 0138。新导入包在写入现有加密扩展字段前校验请求标识响应头名称。已有数据库没有回填，读取管理详情时只投影有效名称。升级及回退无需转换数据，原包导入、导出及恢复对账待 Docker 验收。[字段校验](../src/accounts/dto.rs)

阶段 0280 沿用 SQLite 0138。新导入的 OpenAI OAuth 账号按旧文件的 ID Token 补全缺失资料，保存至原加密凭据字段。已有账号不批量回填，已有导入回执照旧重放。回退程序后已写入的资料仍在凭据中。Docker 需以合成旧包逐项对账导入、重新导出、跨批次重复及恢复副本。[导入路径](../src/accounts/import.rs)

阶段 0279 沿用 0138 结构，退出时匹配的待注册记录写入已有消费时间字段。旧版设置在固定 OIDC、微信及支付路径的 Cookie 由新版退出响应清理。回退程序后已清除的 Cookie 需重新授权获取。浏览器切换及恢复库退出待 Docker 验收。[会话消费](../src/auth/email_oauth/callback/pending.rs)

阶段 0278 沿用 0138 数据库结构，待注册页读取现有推广开关、推广可见性及注册邀请码设置。升级或回退该代码无需转换数据。迁入库和恢复库的有效设置、页面读回及已建立的邀请关系待 Docker 对账。[策略实现](../src/settings/registration.rs)

阶段 0277 新增 0138，为临时 TOTP 登录记录增加可空 JSON 对象，保存第三方来源、已验证资料、时区及发起时的绑定状态。原密码登录挑战保留空值。使用原有五分钟到期及备份清理机制；恢复后须重新发起登录。回退须使用 0137 版本、升级前快照与配套密钥并核对期间新增登录及权益。升级及恢复待 Docker 验证。[迁移](../migrations/0138_oauth_factor_challenge.sql)

阶段 0276 新增 0137，记录待注册会话消费时间，以及新用户或从旧库重新迁入用户的注册来源。已有 SQLite 行没有可靠来源时保留空值；候选库构建从原用户记录读取并核对来源。回退使用 0136 版本、升级前快照和配套密钥；须先对账升级后新增用户、身份、钱包及订阅。0136 升级、源库到候选库的注册来源逐行对账及备份恢复仍待 Docker 演练。[升级脚本](../migrations/0137_oauth_registration.sql) · [用户投影](../src/bin/easyapi-users/rehearsal.rs)

阶段 0275 新增 SQLite 迁移 0136。新表保存两个独立随机值的摘要、服务商主体、已验证邮箱、资料、返回地址、推广码、优惠码与到期时间。浏览器 Cookie 有效期 10 分钟，服务端记录有效期 15 分钟。快照和恢复在副本中清除该表；恢复后须重新开始第三方登录。回退使用 0135 对应二进制、升级前快照与原密钥，切换前须核对升级后的新增业务数据。升级、回退及副本清理待 Docker 演练。[升级脚本](../migrations/0136_pending_email_registrations.sql) · [备份契约](../tests/backup.rs)

阶段 0274 新增 SQLite `0135`，保存首次绑定赠送流水及变动前后余额，并纳入原有积分和余额历史视图。沿用迁入的首次绑定发放记录和旧钱包幂等摘要，升级不追溯发放。回退或恢复须按同一恢复点核对发放记录、余额与批次、并发、订阅及待激活记录。0134 升级及恢复后重复登录待 Docker 验收。[升级脚本](../migrations/0135_first_bind_wallet.sql)

阶段 0273 新增 SQLite `0134`，已有绑定的资料初始为空对象。下次成功 OAuth 回调会更新资料；从旧库重建候选库可在登录前带入邮箱、验证标记、服务商登录名、用户名、显示名及头像地址，并逐行核对。源记录的其他元数据沿用原加密暂存。回退时应核对恢复点之后补填的用户名及绑定资料。[升级脚本](../migrations/0134_email_oauth_profile.sql)

阶段 0272 的 SQLite `0133` 在旧身份迁移清单增加已核对的 GitHub 和 Google 源绑定数。重建候选库时将数量与对账结果同事务提交。旧候选库仅执行 SQL 升级后此字段为空，已有绑定可继续精确查找；首次按邮箱绑定需从原库重建以确认历史主体归属。回退前对账恢复点后新增的绑定和会话。0132 升级、重建与恢复读回待 Docker 演练。[升级脚本](../migrations/0133_oauth_projection_count.sql)

阶段 0271 沿用 SQLite `0132` 的绑定归属及现有会话表。升级前应从旧库重建有绑定数据的候选库，并核对客户端密钥、回调地址和自定义端点。服务商响应内容读取上限为 1 MiB，端点请求超时为 20 秒，禁止自动跟随重定向；错误响应正文不传给浏览器。回退和恢复时核对切换后的登录记录与会话撤销。[回调实现](../src/auth/email_oauth/callback.rs)

阶段 0270 新增 SQLite `0132`。候选库由已核对的旧身份暂存记录建立 GitHub、Google 绑定表，按原身份 ID 及区分大小写的服务商、键和主体保存归属，外键关联原用户。构建中出现唯一键冲突、逐行差异或数量不符即失败。0131 候选库直接升级只建空表，需要从固定旧库重建以带入原绑定。回退使用同一恢复点的数据库与独立密钥。旧库迁入、重复构建和恢复读回待验收。[结构](../migrations/0132_email_oauth_identities.sql)

阶段 0269 沿用 SQLite `0131`，授权启动状态保存在浏览器的十分钟 Cookie。Compose 新增两种服务商的授权、令牌、用户资料、邮箱端点及 scopes 环境变量。默认使用固定上游的官方地址；旧部署自定义端点或权限范围时，切换和回退容器需带入对应配置。回调接通后须验收完整往返。[容器配置](../compose.yaml)

阶段 0268 增加 SQLite `0131`。候选库从旧设置逐项迁入 GitHub 和 Google 共十项配置，保留缺失与空字符串，密钥用签名根密钥的独立派生密钥加密后解密核对。升级已有候选库只建立两条空配置，需从旧库重建才能带入原设置。来自旧部署的配置须通过对应的 `GITHUB_OAUTH_*` 和 `GOOGLE_OAUTH_*` 环境变量带入容器；显式数据库开关优先。回退前保留同一恢复点的库、独立密钥及部署配置，并核对之后发生的密钥轮换。[结构升级](../migrations/0131_email_oauth_settings.sql) · [候选库样本](../scripts/legacy_candidate_fixture.py)

阶段 0267 的 SQLite `0130` 新增兑换码表。候选库从旧 PostgreSQL 的 `redeem_codes` 逐行迁入 13 个字段，对账金额文本、微秒时间、空值、使用人及分组。历史候选库需从源库重建才能带入码记录。回退到 0129 使用对应版本备份；旧服务仍依赖原 PostgreSQL 记录。空库与 0129 升级、源库重跑、候选库对账及恢复读回留待 Docker 演练。[迁移脚本](../migrations/0130_redeem_codes.sql) · [合成样本](../scripts/legacy_candidate_fixture.py)

阶段 0266 新增 SQLite `0129`，保存用户 ID 和最近一次成功投递的时间。沿用已迁入的前端地址、邮件配置、语言和模板。旧 Redis 在途申请及投递冷却标记不迁入，切换后可重新申请。回退至 0128 前使用同一恢复点的备份并对账其后发生的换密与会话撤销。空库、0128 升级、备份恢复及恢复后的重新申请待验收。[迁移脚本](../migrations/0129_password_reset_delivery.sql)

阶段 0265 新增 SQLite `0128`，外键绑定重置令牌到用户，保留 SHA-256 摘要及到期时间。旧 Redis 在途链接不迁入，切换后需重新申请。备份命令清理副本中的重置令牌；回退或恢复前需核对恢复点以来的密码更新与会话撤销。0127 升级、恢复及重发邮件待 Docker 验收。[迁移脚本](../migrations/0128_password_reset_tokens.sql)

阶段 0264 新增 SQLite `0127`，旧会话默认可刷新。新建仅访问会话的过期时间按访问令牌期限保存，刷新和按刷新令牌退出只查询已启用刷新的会话。恢复或回退后须核对恢复点以来的会话撤销与 MFA 状态，并验证正常令牌对仍可轮换。0126 升级、恢复及撤销检查待 Docker 执行。[迁移脚本](../migrations/0127_access_only_sessions.sql)

阶段 0263 沿用 SQLite `0126`。认证验证码的发布部署要求来自进程环境，默认关闭。旧实例若通过配置文件启用了 `turnstile.required`，在切换或恢复的容器中须同步设置 `TURNSTILE_REQUIRED` 及对应 `SERVER_MODE`，重启后生效。三个服务商的数据库开关与密钥沿用既有迁入流程。[容器配置](../compose.yaml)

阶段 0262 沿用 SQLite `0126`，候选库额外迁入旧设置 `default_platform_quotas`。已构建候选库需重新构建才能带入旧全局限额。新注册快照保留已有平台行的非空限额、用量与窗口；历史用户不批量重算。回退或恢复前应核对恢复点之后注册的账号、平台限额与用量。候选库重建、恢复及实际限额读回待 Docker 验收。[迁移样本](../scripts/legacy_candidate_fixture.py)

阶段 0261 新增 SQLite `0126`，重建默认订阅任务表，原顺序、组、天数及处理结果原样复制并标记为管理员建号来源。新注册任务与用户一起提交，既有用户不补发。回退需恢复同一时间点的用户、任务、订阅与待激活凭据，并对账恢复点之后的发放。0125 升级、旧未完成任务继续执行及恢复演练待 Docker 验收。[迁移脚本](../migrations/0126_signup_subscription_jobs.sql)

阶段 0260 新增 SQLite `0125`。本地优惠码奖励单独记录幂等摘要、备注及余额快照，并纳入现有积分和余额历史。迁入的使用记录及既有钱包摘要参与判重，已有用户不补发。回退或恢复前需对账恢复点后新增账号、优惠码使用次数与使用记录、赠送批次、余额及奖励流水。空库、0124 升级及恢复副本待 Docker 验收。[迁移脚本](../migrations/0125_signup_promo_credits.sql)

阶段 0259 沿用 SQLite `0124`，注册使用既有用户、邮箱身份、验证码摘要、初始钱包流水与会话表。切换前应从候选库验证迁入的注册开关、邀请码及邮箱策略；恢复时一并核对已消费验证码和新增账号、钱包及会话。尚未完成默认订阅、平台配额和优惠码权益发放，实际切换与恢复留待全量验收。[注册入口](../src/auth/register.rs)

阶段 0258 新增 SQLite `0124`，单独保存注册初始余额的本地流水和旧版幂等键摘要，并将该流水纳入余额历史与积分明细。迁入用户不补发初始余额。恢复或回退前须按同一恢复点核对新增用户、邮箱身份、邀请关系、钱包余额、赠送批次和流水；旧版程序无法展示新表中的注册流水。空库升级、0123 升级及备份恢复待 Docker 验收。[迁移脚本](../migrations/0124_signup_wallet_credits.sql)

阶段 0257 沿用 SQLite `0123`，注册默认权益从既有全局建号策略和邮箱来源设置计算。该阶段仅读取配置，无需重算历史用户余额或订阅。切换时须在候选库及恢复副本核对全局值、注册发放开关和来源覆盖，并在建号入口完成后验收实际写入。[计算实现](../src/settings/signup_defaults.rs)

阶段 0256 沿用 SQLite `0123`。候选库从旧设置读取 `default_concurrency` 及 `default_user_rpm_limit`，复用注册设置表逐键读回原值。已有候选库需重新构建才能带入这两项。旧部署通过配置文件自定义默认并发、且旧库缺少此设置的实例，切换时须核对 `DEFAULT_USER_CONCURRENCY`，未设置时采用上游默认值 5。该变更不更新已有用户的并发和 RPM。[合成迁移样本](../scripts/legacy_candidate_fixture.py)

阶段 0255 新增 SQLite `0123`，将旧设置中的用户及邮箱通知语言按原键值迁入，包含空值及未关联活跃用户的历史偏好。候选库逐键读回并核对总数，冲突导致事务回滚。已有候选库需重新构建才能带入旧偏好；直接升级时新表为空。回退可恢复升级前备份，先对账恢复点后的业务写入。实际升级、恢复和验证邮件收取待 Docker 验收。[迁入与对账](../src/bin/easyapi-users/notification_records.rs)

阶段 0254 新增 SQLite `0122` 存放通知模板。候选库按固定上游 13 类事件的 26 个语言键读取旧设置，保留原 JSON、空值和缺失的区别，在同一事务中逐键读回对账。已构建候选库须重新构建才能带入旧模板；仅升级程序会使用官方模板。回退可恢复升级前一致备份，恢复前需核对恢复点后的业务写入。空库升级、从 0121 升级及恢复后的实投均待 Docker 验证。[迁移脚本](../migrations/0122_notification_email_templates.sql)

阶段 0253 沿用 SQLite `0121`，公开发码使用候选库中的 SMTP 配置、注册规则和数据库外密钥。队列驻留进程内，重启后中断的投递需等冷却期结束再申请。旧库自定义通知模板尚未迁入，使用此配置的实例仍有切换差异。恢复副本的发码、消费和模拟收信待 Docker 验收。[投递实现](../src/auth/send_code.rs)

阶段 0252 沿用 SQLite `0121`，密码登录读取已有或迁入的人机验证开关和密钥。在源库开启验证的实例上，切换和恢复副本需核对密钥与真实验证服务响应，再检查登录和二次认证；未启用的实例保持原配置。[认证入口](../src/auth/mod.rs)

阶段 0251 沿用 SQLite `0121`。测试邮件直接使用已保存或迁入的 SMTP 配置，表单覆盖值仅用于当前请求。恢复副本应核对发件地址、名称、站点名称及测试收件箱实际收到的内容。[测试邮件实现](../src/settings/smtp/test.rs)

阶段 0250 沿用 SQLite `0121`。连接测试读取保存的 SMTP 配置，在内存中解密密码后发起认证；表单覆盖值仅用于本次请求。恢复副本的连接测试、TLS 信任链和失败响应待 Docker 验收。[连接接口](../src/settings/smtp/test.rs)

阶段 0249 沿用 SQLite `0121`。从只读 PostgreSQL 快照读取七项 SMTP 设置，暂存文件使用加密帧；安装器只写入默认配置行，并在同一事务读回核对。密码缺失或空字符串保存为未配置；非空密码按源字节核对，错误不包含原值。已构建的候选库需要重新构建才能带入旧设置。切换及恢复后验证依赖对应的数据库外根密钥。[迁入与对账](../src/settings/smtp.rs)

阶段 0248 新增 SQLite `0121`。新表默认主机为空、端口 587、TLS 关闭。管理员保存的新密码通过 XChaCha20-Poly1305 加密，恢复需要同一数据库外根密钥。单独升级尚不会导入旧库的 SMTP 配置。回退到升级前备份需核对升级后修改的配置；实际恢复与旧库迁入待验收。[迁移脚本](../migrations/0121_smtp_settings.sql)

阶段 0247 新增 SQLite `0120`，仅保存邮箱与验证码的带密钥摘要、签发时间和已用次数；派生密钥来自既有数据库外的根密钥。旧服务 Redis 中的在途验证码不导入，切换后需重新申请。恢复备份后、开放注册前应清空 `signup_verification_codes`，避免重新接受恢复点以来已消费的码。回退切换与恢复演练待 Docker 验收。[迁移脚本](../migrations/0120_signup_verification.sql)

阶段 0246 沿用 SQLite `0119`。域名名额由现存未归档用户按当前设置计算，迁入用户无需回填计数。回退本阶段程序不会写回源库或修改白名单。后续需核验恢复副本中精确域、子域和私有后缀的注册行为。[规则版本](../src/auth/signup_domain/NOTICE)

阶段 0245 新增 SQLite `0119`，为未归档用户建立注册邮箱候选索引。原邮箱及历史重复记录保留。ASCII 地址按虚拟列筛选，含非 ASCII 字符的地址再由 Rust 归一化判定。旧版本回退可恢复升级前一致备份，须先对账恢复点后新增和修改的用户。空库、0118 升级与备份恢复待 Docker 验收。[迁移脚本](../migrations/0119_signup_email_probe.sql)

阶段 0244 沿用 SQLite `0118`。新注册用户通过同一邀请档案和钱包幂等凭据关联迁入邀请人。必填邀请码无效时回滚建号；可选邀请码失败时保存新用户、撤回该次绑定与奖励。切换验证还须从旧库候选副本通过注册页核对身份、邀请人数和双方钱包。[事务用例](../tests/signup_invitation.rs)

阶段 0243 沿用 SQLite `0118`。已迁入的同一邀请关系重试时保持原版本，历史漏发继续由补发任务处理。新绑定读取迁入和本地钱包凭据，发奖与关系、邀请数和赠送批次同事务提交。恢复前需对账恢复点后的关系、双方余额、奖励流水与赠送批次；恢复演练待 Docker 执行。[绑定事务](../src/affiliates/bind.rs)

阶段 0242 沿用 SQLite `0118`，候选库构建时额外读取源设置 `affiliate_rebate_rate`。此前已构建的候选库若要保留源库自定义比例，需从源库重新构建并对账；缺失或无效时详情按上游默认 20% 展示。有个人专属比例时优先使用。打开页面可能同时更新冻结截止时间、冻结及可用额度，恢复备份时须一起核对这些字段；旧源库仍只读。[合成迁移样本](../scripts/legacy_candidate_fixture.py)

阶段 0241 沿用 SQLite `0118`。换码读取迁入档案的月起点和次数，同月继续计数，跨月从一次开始。写入新码时清除自定义标记，保留原邀请关系和额度。回退程序后已提交的新码仍在库中；恢复旧备份前需核对恢复点后分发的新码和当月用量。实际恢复与原页面读回待 Docker 验收。[持久化实现](../src/affiliates/code.rs)

阶段 0240 新增 SQLite `0118` 只读视图。它从现有本地发奖流水生成积分明细，无需复制或重算余额。退回上一阶段程序后新增发奖仍保存在原表；余额历史及积分明细的展示依赖本阶段查询。空库、0117 升级与备份恢复后的页面读回待 Docker 验收。[视图定义](../migrations/0118_affiliate_point_events.sql)

阶段 0239 新增 SQLite `0117`，将本地发奖流水与既有迁入流水分别保存，按同一钱包幂等键的摘要判重。旧候选库存在尚未补齐摘要的钱包记录时，绑定奖励写入会在凭据校验失败时回滚。切换前应从源库重建并核对摘要。回退须将任务进度、双方余额、关系版本、赠送批次及流水恢复至同一时间点；恢复点后的发奖需单独对账。[SQLite 迁移](../migrations/0117_affiliate_wallet_credits.sql)

阶段 0238 沿用 SQLite `0116`。永久删除涉及旧钱包和返利订单的用户时，候选库按事务清理相关外键。源库只读。恢复已提交的永久删除需使用删除前备份，并核对恢复点之后的其他钱包变动。[清理顺序](../src/user_directory/purge.rs)

阶段 0237 沿用 SQLite `0116`。2026-12-24 移除历史补发的进度查询，旧任务配置与进度仅保留用于[迁移对账](../src/bin/easyapi-users/affiliates.rs)。

阶段 0236 沿用 SQLite `0116`。2026-12-24 移除历史补发任务提交和续跑逻辑。回退镜像前须核对旧的待处理任务，避免恢复已停用的补发流程。

阶段 0235 沿用 SQLite `0116`。管理员仅保存本次提交的字段，金额按八位小数保存。2026-12-24 起[运行时设置](../src/settings/rewards.rs)不再保存邀请奖励和返利的有效天数。

阶段 0234 新增 SQLite `0116`。候选库按原字符串迁入邀请人、受邀人各自的奖励积分及历史有效天数。2026-12-24 起天数仅作历史对账，已发赠送批次保持原值，新发绑定奖励永久有效。

阶段 0233 新增 SQLite `0115`，保存钱包幂等键的 32 字节摘要及原流水 UUID。旧候选库缺少原键，单独升级只能创建空表；应从源库重新构建并对账后再启用发奖续跑。回退应保留源库及切换前备份，核对切换后的钱包写入。[迁移实现](../src/bin/easyapi-users/wallet_history.rs)

阶段 0232 新增 SQLite `0114`。补发任务按原 UUID 和状态迁入，同一时刻仅允许一条 pending 或 running 记录。恢复历史数据需重新构建候选库；回退使用升级前备份。切换时须核对源库最后一批已提交的任务计数、关系版本和钱包流水，再启用续跑。实际恢复与重跑尚待验收。[迁移脚本](../migrations/0114_affiliate_reward_backfills.sql)

阶段 0231 新增 SQLite `0113` 返利流水表，金额以十进制文本保存；非空来源订单引用已有支付历史。旧记录中的空余额快照保留为空。已有候选库需从固定上游重新构建以导入历史流水。回退至升级前备份时须对账恢复点之后的写入；恢复演练待 Docker 验收。[迁移脚本](../migrations/0113_affiliate_ledger.sql)

阶段 0230 新增 SQLite `0112` 推广档案表。候选库按源用户 UUID 保留邀请关系，金额按十进制文本转存，时间保留微秒，旧记录中的空绑定时间及奖励版本照原值保留。升级仅建表，已有候选库需从固定上游重新构建才能取得历史档案。回退使用升级前备份；切换后若发生邀请关系或返利变更，需先对账恢复点后的写入。[SQLite 迁移](../migrations/0112_user_affiliates.sql)

阶段 0229 沿用 SQLite `0111`，读取既有充值策略中的推广开关与注册设置中的用户可见性。旧策略启用且缺少可见性值时，按上游默认对用户可见。回退程序保留已保存的开关和已清除的必填状态；旧版本的公开接口缺少推广可见字段。恢复读回待验收。[设置读取](../src/settings/repo.rs)

阶段 0228 沿用 SQLite `0111`。认证限流使用既有转发设置和部署的可信代理列表。计数保存在进程内，服务重启后重新开始；回退到上一阶段将恢复按 TCP 对端计数。真实反代部署仍待 Docker 验证。[限流实现](../src/auth/rate.rs)

阶段 0227 沿用 SQLite `0111` 和既有审计表，无需升级或回填。回退程序后新保存的限流配置将缺少本阶段新增的事件；恢复副本的限流配置和历史事件仍待对账。[审计实现](../src/audit/key_lifecycle.rs)

阶段 0226 沿用 SQLite `0111`，新优惠码操作写入既有审计表。此次无需转换历史行或调整表结构；退回上一阶段程序后，已写事件仍可按原字段查询，恢复副本读回待验证。[事件写入](../src/audit/key_lifecycle.rs)

阶段 0225 沿用 SQLite `0111` 和既有 `audit_logs.request_body`。新管理密钥操作保存脱敏显示正文或占位；旧事件沿用原记录。恢复副本读回正文及占位待 Docker 验收。[事件写入](../src/audit/key_lifecycle.rs)

阶段 0224 沿用 SQLite `0111`，对新管理密钥生命周期事件写入脱敏后的 `extra.query`。迁入事件沿用源库已保存的附加信息。恢复副本的新增事件回读待 Docker 验收。[事件写入](../src/audit/key_lifecycle.rs)

阶段 0223 沿用 SQLite `0111`。新增的密钥生命周期审计写入原事件表，可与迁入记录按动作和操作者一起查询。恢复旧快照后，需另行核对恢复点之后的事件与对应密钥状态。[事件实现](../src/audit/key_lifecycle.rs)

阶段 0222 沿用 SQLite `0111`。新建管理密钥保留摘要，编辑迁入密钥保留 ID、创建者及原摘要。恢复旧快照前应核对恢复点之后新建的密钥、权限收回、禁用、有效期和来源 IP 限制，确认恢复后的授权状态再开放流量。[写入实现](../src/settings/scoped_keys/write.rs)

阶段 0221 沿用 SQLite `0111`。轮换迁入的管理密钥时保留其 ID、前缀、权限和生命周期字段，仅更新摘要与更新时间。恢复轮换前快照可能重新接受旧凭据，须在开放流量前对账恢复点后的轮换和撤销；无法确认当前摘要时应撤销或重新轮换。[轮换实现](../src/settings/scoped_keys.rs)

阶段 0220 沿用 SQLite `0111`。迁入的独立管理密钥可写入撤销和隐藏时间；摘要与历史审计记录继续保留。若从操作前的快照恢复，须在重新开放管理 API 前对账并重新应用恢复点之后的密钥撤销，防止已撤销凭据在恢复副本重新生效。[实现](../src/settings/scoped_keys.rs)

阶段 0219 沿用 SQLite `0111`。迁入密钥的 `full_access` 标志用于审计读取授权。回退到前一阶段二进制后，这两个读取接口恢复此前的密钥访问行为。若需恢复旧快照，先核对恢复点之后的管理密钥请求事件。[权限实现](../src/auth/scoped.rs)

阶段 0218 沿用 SQLite `0111`。确认清空会同时移除迁入与新建的管理面审计记录；同一事务追加清空留痕。回退二进制不能找回已确认删除的记录，历史查询可在独立目录恢复清空前的一致备份。本轮仅编译与静态检查，未执行清空。[实现](../src/audit/clear.rs)

阶段 0217 新增 SQLite `0111`。候选库采集并回读核对旧 `audit_log_retention_days` 原值，保留 0 的永久保留语义。空库或从 `0110` 升级后缺失设置时默认 180 天；源值非法时也回退 180 天。服务首次清理可能删除已超过期限的历史事件，回退二进制不能恢复这些事件。回退到 `0110` 须在独立目录恢复升级前一致备份与匹配密钥，另行核对恢复点后的写入。[迁移脚本](../migrations/0111_audit_settings.sql)

阶段 0216 沿用 SQLite `0110`。新管理密钥请求与迁入的操作审计记录共表，部署切换后可按认证方式及动作筛选。退回上一阶段二进制仍可读取已有事件；恢复更早快照前应核对快照之后新增的审计与业务记录。[事件写入](../src/audit/scoped_request.rs)

阶段 0215 新增 SQLite `0110`。采集 PostgreSQL `audit_logs` 时校验列名、类型和可空性，通过加密暂存将历史事件写入候选库，在同一事务逐行回读并核对总数。保留 UUID、可空操作者、微秒时间、原脱敏正文和附加信息。由 `0109` 升级时新表为空，历史导入通过候选库工具执行。回退使用升级前快照、原密钥和 `0109` 对应二进制在独立目录恢复，先核对恢复点后的写入。[迁移映射](../src/bin/easyapi-users/audit_logs.rs)

阶段 0214 沿用 SQLite `0109`。候选库中的转发设置用于后续管理员确认写入的回执。历史回执保留原 IP；同一管理员重新确认时更新记录。退回上一阶段二进制后，新确认按旧逻辑记录 TCP 对端。端到端恢复演练待完整重构后执行。[回执存储](../src/admin_compliance/repo.rs)

阶段 0213 新增 SQLite `0109`。迁移工具从一致快照采集两个转发 IP 设置，在候选库分辨缺失、空串和原始正文，核对内容与行数后提交。由 `0108` 升级时新表为空；全新原生安装按固定上游建库默认写入开启与空列表。旧部署仅在配置文件或环境变量中设置两项时，部署配置回退仍待接入。回退到 `0108` 使用升级前快照、匹配密钥和旧二进制，在独立目录恢复并核对升级后写入。空库、版本升级和恢复副本均待 Docker 演练。[迁移脚本](../migrations/0109_forwarded_ip_settings.sql)、[候选与恢复样本](../scripts/legacy_candidate_fixture.py)

阶段 0212 沿用 SQLite 0108。使用可信代理链模式的候选实例需将旧部署的 `server.trusted_proxies` 映射到 `SERVER_TRUSTED_PROXIES`（逗号分隔的 IP 或 CIDR）。空值或含无效规则的列表退回 TCP 对端。旧实例启用了原始转发头或自定义 CDN 头时，相关配置仍待迁移。回退旧二进制后新请求恢复原有的对端 IP 判定，最近使用 IP 仍保存最近一次成功认证的记录，部署切换须核对代理后的允许与拒绝场景。[接口契约](../tests/auth_http/scoped_keys.rs)

阶段 0211 沿用 SQLite 0108。恢复候选库后，原管理密钥的全局权限可用于创建、编辑或删除优惠码。回退无需转换数据库；恢复升级前备份时需核对之后的优惠码写入与级联删除的领取记录。运行时行为待 Docker 验收。[权限实现](../src/auth/scoped.rs)

阶段 0210 沿用 SQLite 0108。认证读取候选库原有摘要和 IP、权限、有效期及撤销字段，凭据验证后更新最近使用时间和来源 IP。升级及回退无需转换数据库。受限密钥跨恢复副本读取与并发撤销场景待统一验收。[认证实现](../src/auth/scoped.rs)

阶段 0209 新增 SQLite 0108。独立候选库核对源表 16 列的名称、类型和可空性，以加密临时帧迁入摘要、IP 限制、权限策略、创建者及包括撤销和移除在内的微秒时间，逐行回读并核对总数。已有候选库就地升级仅建空表；历史记录须从只读源快照重建。回退使用升级前备份和配套密钥，并核对备份之后的密钥生命周期变更。运行时鉴权尚待接入。[迁移实现](../src/bin/easyapi-users/scoped_keys.rs)

阶段 0208 沿用 SQLite 0107。原领取记录 API 读取候选库中的历史回执，归档用户的记录可按原用户 ID 对账。合成演练增加迁入后从管理员接口读取八位小数金额及微秒时间的断言。回退服务无需转换数据库。[候选库演练](../scripts/legacy_candidate_fixture.py)

阶段 0207 沿用 SQLite 0107，将全局赠送有效期纳入候选库设置迁移。已有候选库需从原快照重新生成或由管理员设置该值，缺失时采用 90 天。回退时核对备份后的优惠码增删、编辑和站点有效期变更；已删除的领取记录需从删除前备份恢复。[写入实现](../src/auth/promo/admin/write.rs)

阶段 0206 沿用 SQLite 0107。优惠码管理员列表与详情读取已迁入的原 ID、金额、时间与计数。本阶段无需数据库升级，回退服务后无需转换数据。原页面与候选库对账待 Docker 验收。[读取实现](../src/auth/promo/admin.rs)

阶段 0205 新增 SQLite 0107。候选库先迁入优惠码，再迁入引用优惠码及用户的使用记录；两表检查源列、可空性与类型，逐行回读并核对数量。金额保留十进制文本，时间保留微秒，使用记录保留原用户归属。就地升级仅创建空表；旧优惠码和历史领取回执需从原快照重建独立候选库。回退使用升级前备份及配套密钥，对账备份后新增记录。[迁移实现](../src/bin/easyapi-users/promo.rs)

阶段 0204 新增 SQLite 0106。新建原生实例沿用上游初始注册开关。已有实例升级仅建表和初始化触发器。独立候选库从原只读快照迁入七个注册相关设置和返利用户可见性；原始文本逐行回读并核对数量，非法历史邮箱后缀仅在展示时过滤。还原已有实例的原站配置需从原快照重新生成候选库。回退使用升级前备份及配套密钥，并核对升级后的配置写入。[SQLite 迁移](../migrations/0106_registration_settings.sql)

阶段 0203 沿用 SQLite 0105 和既有验证码配置表。管理员轮换凭据与旧候选库导入使用同一加密格式，配置名参与密文认证。回退需使用匹配的数据库备份与密钥，并对账备份后轮换的服务商凭据。恢复后读取和验票待 Docker 演练。[配置写入](../src/settings/captcha/write.rs)

阶段 0202 沿用 SQLite 0105。新写入复用候选库的默认授权配置表。升级后修改过配置的实例回退时，需对账备份之后的管理员设置变更。Rust 格式和全目标全特性严格 Clippy 通过，UI 范围检查覆盖 98 个视图和 247 个组件。保存、恢复及业务发放待功能验收。[设置写入](../src/settings/auth_sources/write.rs)

阶段 0201 新增 SQLite 0105。构建独立候选库时，从同一个只读源快照采集七种认证来源各七项设置和第三方注册强制邮箱开关；缺失键与空文本分别编码，逐项回读并核对数量后提交。已有候选库就地升级仅创建空表，要恢复旧配置需从原快照重建候选库并对账。回退使用升级前备份与配套密钥，单独核对备份后的写入。合成导入、恢复和页面读取用例待全量重构后的 Docker 验收。[迁移实现](../src/bin/easyapi-users/auth_source_settings.rs)

阶段 0200 的 SQLite 0104 保留旧站点按用户、提供方、原因区分的注册和首次绑定授权回执。新候选库检验源表结构，从用户快照所在的只读事务采集回执，每行核对 UUID、归属、原因和两个时间戳，并在总数一致后记录来源清单。迁入邮箱身份区分旧双写来源和登录回填来源，其他来源仍标记为 legacy。已有候选库升级只建空表，不能据此认定原用户从未领取授权；需从原快照重建独立副本核对。回退需恢复升级前数据库及配套密钥并对账后续写入。合成迁移演练待全量重构后执行。[回执迁移](../src/bin/easyapi-users/provider_grants.rs)

阶段 0199 的 SQLite 0103 增加可空的最近登录时间。新候选库从同一用户快照读取 `last_login_at`，保留原时间及空值。此前构建的候选库就地升级后该列为空，下次成功登录时记录新时间。旧时间须以原快照对账。回退需恢复升级前数据库及配套密钥，并核对升级后新增的会话和邮箱身份。已编写逐用户时间对账，待 Docker 演练。[迁移脚本](../migrations/0103_last_login.sql)

阶段 0198 的 SQLite 0102 为原生凭据增加计数异常标记，另表保存已迁入凭据登录后的计数、备份状态、告警及最近使用时间。首次验签使用来源记录的 COSE 公钥和计数。回退到 0101 需恢复升级前数据库及配套密钥，先对账升级后的会话、撤销和计数更新，避免恢复已失效的访问权。Docker 迁移和恢复演练待全量重构后执行。[存储变更](../migrations/0102_passkey_login_state.sql)

阶段 0197 的 SQLite 0101 为登录挑战增加独立表和过期索引。数据库保存令牌摘要和认证密文。该表只用于短期登录请求，升级无需转换用户、账号或已注册凭据。回退沿用升级前数据库和配套密钥并对账后续业务写入；用户需要重新发起未完成的登录。功能与恢复演练待执行。[迁移脚本](../migrations/0101_passkey_login.sql)

阶段 0196 的 SQLite 0100 新增验证码公开和私有设置表。新候选库从同一只读快照采集三种服务的 15 个源键，保留缺失和空字符串的区别。私有字段使用候选库配套根密钥派生的独立密钥加密，安装时逐条核对内容并核对记录数。已有候选库就地升级只建立空表，需从对应来源重建独立候选库才能获得旧配置。回退需恢复升级前数据库及配套密钥并对账新增写入。本阶段也修正通行密钥和平台配额的暂存帧读取次序；Docker 构建、恢复及验票待验收。[迁移脚本](../migrations/0100_captcha_settings.sql)

阶段 0195 的 SQLite 0099 为原生注册增加句柄、凭据及一次性注册状态。已有来源句柄的用户继续使用原值；来源计数仅统计迁入记录。恢复服务仍需配套密钥。回退到 0098 需恢复升级前数据库及密钥，先对账升级后新增、改名和撤销的凭据。升级、恢复和 WebAuthn 功能演练均待全量实现后执行。[迁移脚本](../migrations/0099_passkey_registration.sql)

阶段 0194 的 SQLite 0098 增加所有者改名、撤销状态和站点通行密钥开关。新构建的候选库将来源开关与凭据从同一只读快照迁入，使用候选库自己的根密钥生成凭据查找摘要和认证密文。改名、删除后仍可对账原快照。0097 生成的候选库使用迁移暂存密钥封装归档，仅升级表结构无法解密旧记录。尚未投入写入的候选库应从相同源快照重新构建到独立目录。已有新写入的实例需保留现库和配套密钥，另行对账再切换。回退需成对恢复原快照和密钥，并核对快照后发生的撤销，避免已撤销凭据重新生效。合成演练已补入脚本，尚未执行。[候选库演练](../scripts/legacy_candidate_fixture.py)

截至 2026-11-23，未读取生产数据，未执行生产迁移。以下记录已搬迁的代码与已验证的行为，不代表完成全量功能或数据迁移。

## 现有数据如何迁入

阶段 0193 的 SQLite 0097 加入通行密钥归档。新版候选库构建会在同一只读 PostgreSQL 快照中采集 `passkey_user_handles` 和 `passkey_credentials`，包括只有用户句柄的记录。每条记录经加密临时文件传递，候选库存储带密钥的查找摘要与认证密文，回读解密核对原始快照后在事务内写入来源和计数。旧候选库从 0096 就地升级会建立空表；要恢复旧记录需从对应快照重新构建并使用配套密钥。回退到 0096 应恢复升级前一致的数据库与密钥。本项编译与静态检查已通过，演练尚待全量重构后执行。[验收样本](../scripts/legacy_candidate_fixture.py)

阶段 0190 的 SQLite 0096 为用户平台配额新增按用户和平台索引的配额表与迁移来源清单。候选库构建按原 UUID 采集全部 15 个字段，覆盖软删除、空限额、零限额、十位小数和微秒时间戳。旧候选库就地升级只创建表，重建候选库才能取得源配额。回退到 0095 使用升级前快照及配套密钥。已编写候选库与恢复副本的对账断言，待全量功能测试时执行。[迁移实现](../src/bin/easyapi-users/platform_quotas.rs)

阶段 0189 的 SQLite 0095 新增旧账号创建时间归档及来源计数。新版 `build-candidate` 从同一 PostgreSQL 只读快照读取每个账号的 UUID 和创建时间，经原有加密临时文件分行传递，按微秒写入候选库、回读每行并核对总数。绑定账号的利润列表和详情使用该时间计算累计区间；目标账号自身的导入时间仍有独立记录。新候选库的来源清单存在时，导入快照中没有的源账号返回 409。

0094 就地升级会建立空表。需要原时间时，从对应源快照另建候选库并重放受信账号文件，已有业务写入须在切换前另行对账。回退到 0094 使用升级前的 SQLite 一致备份和配套密钥。[采集与对账实现](../src/bin/easyapi-users/account_profit.rs) · [0095 升级脚本](../migrations/0095_legacy_account_creation.sql)

阶段 0188 使用来源绑定和来源一致的利润、用量清单读取历史。旧日汇总按原账号 ID 取值；有明细的日期按原服务时区重算，记到目标账号的日汇总中，读取时该日期只计一次。归档原值保留。SQLite 仍为 0094，无新增迁移脚本；利润查询会写入重新计算的日汇总，如要精确恢复旧版本的汇总缓存，应恢复查询前备份及配套密钥。本次 Docker 演练直接设置合成原创建时间，真实候选库仍需迁移该字段以还原默认历史区间和累计统计。[测试报告](test-report.md)

阶段 0187 开始，首次绑定源账号时，会在创建目标账号的同一事务中迁入该源 UUID 的订阅成本，保留十位小数及源设置的创建、更新时间。源库中无成本记录时目标留空，普通账号导入仍沿用既有行为。已绑定账号的重复导入保留管理员之后的修改和清空。SQLite 版本仍为 0094。

对于在 0186 就已经绑定的候选库，可在只读副本上执行下列查询，核对归档金额与目标当前金额（后者以十位小数的整数单位保存）。目标记录缺失可能是旧版尚未复制或管理员主动清空，重放 ZIP 会保留当前状态。全新候选库可从原快照重新构建并首次绑定；已有管理操作的实例应保留当前值并按核对结果处理。回退恢复升级前一致的 SQLite 快照和配套密钥，另行核对快照后的业务写入。

```sql
SELECT b.source_account_id, b.account_id, s.subscription_cost_points AS archived_points,
       t.cost_e10 AS target_units_e10
FROM account_import_origins b
JOIN legacy_account_profit_manifest m ON m.source_id = b.source_id
JOIN legacy_account_profit_settings s ON s.account_id = b.source_account_id
LEFT JOIN account_profit_settings t ON t.account_id = b.account_id
ORDER BY b.source_account_id;
```

阶段 0186 在 SQLite 0094 新增持久来源绑定。准备好 0185 导出的受信 ZIP，以及从同一来源迁入利润清单的候选库。将目标端管理员会话放入环境变量 `EASYAPI_IMPORT_SESSION`，执行：

```sh
python3 scripts/import-account-backup.py "$TARGET_URL" "$PRIVATE_BACKUP_DIR/accounts.zip"
```

工具先核对清单与全部文件摘要，再逐个账号提交原始 JSON 字节，输出源与目标 UUID。每个账号及其代理、绑定、回执在同一事务内提交；中途失败可用同一 ZIP 重跑。不同文件占用同一源账号或候选库来源不符会返回 409。来源身份取决于管理员提供的清单和来源 UUID，摘要仅核对字节。SQLite 0094 可从 0093 自动升级；回退需恢复升级前一致的数据库快照和配套密钥，升级后新增的绑定和导入数据应另行核对。Docker 使用合成来源清单，真实数据切换、从 PostgreSQL 到已绑定利润页面的端到端核对仍待执行。[目标导入工具](../scripts/import-account-backup.py) · [Docker 演练](../scripts/check-account-origin.cjs)

阶段 0185 增加逐账号导出工具。使用已授权的源端管理员会话；源端启用 step-up 时，先在同一会话完成二次验证。将访问令牌通过环境变量 `EASYAPI_EXPORT_SESSION` 传入，沿用构建候选库时指定的来源 UUID。每个待选账号 UUID 在输入文件中占一行。

```sh
go run scripts/account-export/main.go "$SOURCE_URL" "$SOURCE_UUID" "$PRIVATE_BACKUP_DIR/accounts.zip" < selected-uuids.txt
```

每个有效 UUID 对应 ZIP 中一个原账号管理 JSON 文件，文件内行号为 0，并包含原接口随该账号返回的代理。清单记录来源 UUID、账号 ID、文件名、文件字节的 SHA-256 及缺失或跳过影子的结果。重复请求 ID 只导出一次。来源 UUID 由操作者提供；文件哈希用于核对内容，两者都不是源系统签名。一次导出是多次独立 HTTP 读取，需与旧库快照核对时间及归属。单账号响应上限为 8 MiB。输出 ZIP 包含明文凭据，应写到仓库之外的私有备份目录。工具以 0600 创建临时文件，完整成功后才发布新的目标路径；失败可使用同一选择清单重跑。恢复目标账号映射时还需记录导入批次和新 UUID。[导出工具](../scripts/account-export/main.go)

阶段 0184 已验证，目标侧可凭 `batch_id` 和零基 `row_index` 定位该批成功导入的账号 UUID。失败行保留位置空缺，回执中的错误号从 1 开始。源侧请求 ID 列表可包含重复、缺失和归档记录，且上游导出还会跳过影子账号；建立映射时仍需逐行核对实际导出文件的来源 ID。任意文件或原勾选次序都不能独立证明历史归属。此轮仅使用合成数据，SQLite 仍为 0093。[测试报告](test-report.md)

阶段 0183 的 `check-history` 和 `build-candidate` 已接入旧利润日汇总及订阅成本。SQLite 0093 新增独立源数据归档和来源计数清单。迁移工具在同一 PostgreSQL 快照中按原 ID 顺序分行读取，经加密临时文件送入 SQLite 候选库；在单个事务内插入两表、逐字段回读并核对总数。金额用 PostgreSQL 定点文本保存。UUID 和早期数字文本均保持原样。已对两次建库及另目录恢复进行合成数据核验。本次没有绑定 JSON 新分配的账号 ID，也没有变更生产库。回退到 0092 应使用升级前的配套数据库快照与密钥，重新建候选库仍需保留原 PostgreSQL 数据。[迁移实现](../src/bin/easyapi-users/account_profit.rs)

阶段 0182 在现有利润预检中增加同名复用、改名和历史数字 ID 计数。上游迁移 264 将早期 BIGINT 账号标识转为 TEXT；迁入日汇总和设置时需要原样保存这一标识，包括没有对应现存账号的记录。原账号 JSON 导入为目标账号分配新 UUID；展示名称可能在同平台被其他账号复用，名称快照也可能早于改名。文件导入后的历史归属仍需源 ID 和目标 ID 的可靠对应关系。本阶段完成源库清点，关联安装及恢复对账待验收。[源库预检结果](test-report.md)

阶段 0181 使用独立 Docker 卷验证 1001 个账号的导入后利润分页。历史日期手工植入合成日汇总，近期日期由原生用量生成；两个来源均计入累计。此次验证未通过 PostgreSQL 导入器读取源库，也未改变 SQLite 0092 或本地预览卷。[测试记录](test-report.md)

阶段 0180 的最终 0092 为缺少排序字段的账号配额投影建立部分索引。启动时分批读取账号数据，成功解密后替换投影，无法解密的账号保留旧值和观测记录。Docker 已验证 0091→0092 后旧账号和原有汇总可从利润页读取、可更新订阅成本。测试过程中在本地未安装的预览库试用过一个先清空投影的临时版本；停服核对 130 张非迁移表、库结构以及 0091 及以前的迁移记录均与快照相同后，保留完整临时库副本并从升级前卷内快照 `/data/pre-profit180.sqlite` 启动最终迁移。回退时须使用对应密钥和升级前镜像，快照后的修改需另行保留。未演练生产切换或迁入旧 PostgreSQL 日汇总。[迁移 SQL](../migrations/0092_account_profit_quota_sort.sql)

阶段 0179 的源库列表实测表明，汇总中相差一个十位小数单位的金额足以改变账号的跨页顺序，即使两项在 Go 返回值中显示相同。历史日汇总对账需使用数据库精确值，配额排序和显示还需保留原始配额快照及其时间。此阶段未改 SQLite 0091 或执行实际迁入。[测试结果](test-report.md)

阶段 0178 新增 SQLite 0091，按账号 ID 和自然日保存每日收入、成本、利润及请求数、token 数。三个金额分别以十位小数的整数文本持久化。已在独立 Docker 卷验证 0090→0091 及汇总重启保留。本地预览升级前快照位于预览卷内 `/data/pre-profit178.sqlite`，恢复需配套原密钥；恢复该快照会回到升级前数据。此次未执行 PostgreSQL 历史日汇总迁入及恢复演练。[迁移 SQL](../migrations/0091_account_profit_daily_rollups.sql)

阶段 0177 新增账号利润源库清点。在已配置只读 PostgreSQL 连接的环境中，按旧服务实际统计时区运行以下命令（示例使用上海）。查询在同一只读快照内按账号和自然日比较明细和已存汇总，仅输出计数。

```sh
psql -X -v ON_ERROR_STOP=1 -v stats_timezone=Asia/Shanghai -f scripts/check-legacy-account-profit.sql
```

迁入需分别保存历史收入、成本和利润的十位小数值。对仅存汇总的日期保留原行，明细仍存在的日期按原查询重新汇总；请求数不同提示两者需要复核，请求数相同仍需对账金额。已归档或无法找到账号的记录保留原账号 ID 并分别核对。已验证合成源库的清点，SQLite 日汇总迁入和恢复演练待实施。[测试记录](test-report.md)

阶段 0176 的 0090 只新增 `account_profit_settings`。以文本保存 10 位小数的非负定点整数，支持上游 NUMERIC(20,10) 超过有符号 64 位的范围。账号归档保留设置。Docker 已在独立卷验证 0089→0090 及进程重启；历史 PostgreSQL 成本记录尚未迁入。回退可恢复升级前完整数据库和匹配密钥，升级后新增的成本设定需要另行保留。此次未演练生产切换或回退。[迁移 SQL](../migrations/0090_account_profit_settings.sql)

阶段 0175 已在一次性上游源库确认，账号软删除后历史利润仍可从数据库读取，原管理员列表排除该账号。迁入时须分别对账历史日汇总、原始用量与账号订阅成本，归档账号继续保留历史归属。此次只使用合成数据，未执行这些记录的 SQLite 导入，SQLite 版本仍为 0089。[契约测试结果](test-report.md)

阶段 0174 沿用 SQLite 0089。在新建 Docker 卷中验证了从原账号包格式导入后按档位批量修改和再导出，重启后仅匹配账号的状态发生预期变化。本次无数据库升级；旧 PostgreSQL 已存档位的迁入继续单独验收。[测试记录](test-report.md)

阶段 0173 的 SQLite 0089 新增账号订阅档位列及索引。原格式账号文件在导入事务内计算档位；创建影子账号时复制父账号当时的档位。0088 的既有账号按加密字段及原账号创建时间回填，再为影子复制父账号值。预览库升级前已备份至数据卷 `/data/before-tiers-0089.sqlite`，回退采用旧版本、匹配密钥及升级前备份，另行保存并对账后续写入。此回填不能还原只存在于旧 PostgreSQL 的历史档位，源库逐行迁入及对账仍待实现。[升级用例](../tests/auth_http/accounts.rs) · [迁移脚本](../migrations/0089_account_subscription_tier.sql)

阶段 0172 已确认，原账号管理包可保留父账号的档位输入字段；源库已保存的顶层档位、影子账号 ID 和父子关系没有写入此格式。包内的 `skipped_shadows` 仅为数量。精确迁入历史档位和影子关系需对照旧库，不能从该计数重建账号。测试使用独立 Docker 卷、SQLite 0088 及合成账号，无数据库升级。[测试记录](test-report.md)

阶段 0171 验证旧库 accounts.subscription_tier 是写入时确定的历史值。配额观察时间和父账号写入涉及的列均可能改变结果；迁移 PostgreSQL 记录时需对照源库已存档位。原账号包能否独立还原旧库全部档位仍待验收。本阶段无 SQLite 升级，继续使用 0088。[测试记录](test-report.md)

阶段 0170 的 SQLite 0088 将订单取消及归档事件的操作人 ID 保留为历史字段。新事件仍检查操作人存在，历史事件允许其操作人随后被永久删除。0087 升级样本覆盖既有归档、取消、释放库存和钱包释放关联，外键检查通过。本地 Docker 预览升级前已备份至数据卷内的 `/data/before-order-0088.sqlite`。需要回退时使用旧版本、匹配的签名密钥和升级前备份；如已有新写入，先单独保存并核对增量。[迁移脚本](../migrations/0088_order_event_actors.sql) · [升级测试](../tests/session_upgrade.rs)

阶段 0169 的 SQLite 0087 增加可空的退款申请人字段 `legacy_payment_refunds.requested_by`。从固定 PostgreSQL 源库新建候选时按原 UUID 或 NULL 导入；已有 0086 数据库升级后，该列为 NULL，升级程序无法从订单所有者推断原申请人。需要恢复该字段时，可从保留的只读源库重建候选并对账；已发生本地写入的库仍需单独处理这些增量。降级使用升级前备份和对应版本服务，保留升级后的库供核对。[迁移脚本](../migrations/0087_refund_requester.sql) · [升级测试](../tests/session_upgrade.rs)

本地 Docker 已从迁入库恢复副本，删除一名有历史账务的普通用户，重新启动服务并对比删除前后两份备份。其他用户的钱包、历史用量、订单和退款逐行保留。数据库沿用 0086；成功删除后的数据恢复需要操作前备份。[阶段 0168 测试](test-report.md)

阶段 0168 对照固定上游的用户永久删除逻辑。上游保留其他用户退款上的 `requested_by`，即使它指向已删除用户。SQLite 0086 的退款投影包含归属和金额，但缺少这个历史操作人字段。另有本地订单归档和取消记录通过外键引用操作人，曾任管理员的用户降级后仍可能因此无法删除。这两项继续纳入兼容性验收。[上游契约用例](../scripts/legacy_user_purge_test.go) · [退款导入字段](../src/bin/easyapi-users/wallet_holds.rs)

阶段 0167 在新建 Docker 卷验证了批量删除取消、验证后重试及重启后会话失效。数据库版本仍为 SQLite 0086，回退前端无需改表。已成功提交的永久删除需从操作前备份恢复。此次未执行旧库导入，包含历史账务或跨用户操作人引用的迁入用户仍待验证。[测试记录](test-report.md)

阶段 0166 沿用 SQLite 0086，变更集中于单用户删除确认后的前端二次认证。新建 Docker 卷验证了已绑定验证器的管理员取消及完成挑战的行为，回退前端无需改表。本轮未重跑旧库迁移，最近一次旧库用户等级资料对账见阶段 0161。[测试记录](test-report.md)

阶段 0165 沿用 SQLite 0086。新建 Docker 库上已验证批量删除分别提交：一个账号被拒绝时其他三项成功提交，失败项可单独重试；桌面和手机两批共八个账号完成后，重启仍查不到对应记录。本轮未运行旧 PostgreSQL 数据迁移，迁入用户的复杂账务与跨用户引用继续列入验收。[测试记录](test-report.md)

阶段 0164 沿用 SQLite 0086。永久删除在单笔事务中清理目标用户的资料和相关记录。失败会回滚；成功后的数据恢复需要操作前备份，回退服务版本不会撤销已提交的删除。本轮验证新建用户，旧库复杂账务待演练。若已降级为普通用户的旧管理员仍被他人的订单归档或取消记录作为操作人引用，现有 SQLite 外键可能使删除回滚。只读 Docker 镜像使用可写数据卷作为 SQLite 临时文件目录。[测试记录](test-report.md)

阶段 0163 在独立 Docker PostgreSQL 中验证永久删除的源库语义。目标用户的 Key、个人用量和订阅随用户删除；外键阻止删除时，本次事务内已清除的关联审计记录也恢复。导入后的历史归档用户继续按独立的归档恢复流程验收。此阶段没有修改 SQLite 0086 或迁移器，也未在 SQLite 候选库执行永久删除。[测试记录](test-report.md)

阶段 0162 沿用 SQLite 0086。用户 RPM 状态只读现有用户限额、Key 的主分组、分组配置、个人覆盖和网关分钟计数。服务回退无需转换数据。本轮未演练旧 Redis 当前分钟计数的交接；最近的 PostgreSQL 候选与恢复演练见阶段 0161。[测试记录](test-report.md)

阶段 0161 在本地 Docker 演练了旧用户等级资料的迁移与恢复。使用合成 PostgreSQL 源，普通用户近七天消费为 1，十四天规则窗口消费为 5，命中第二档，倍率为 0.8。候选库和从备份恢复到新目录的副本均与 PostgreSQL 一致，另一名管理员的资料也独立对账。SQLite 仍为 0086，本次演练未作数据库升级或生产切换。[测试记录](test-report.md)

阶段 0160 沿用 SQLite 0086。批量等级资料从现有等级规则、用户分配、档位和消费记录计算，查询不写入数据，回退服务无需改表。Docker 新卷验证了重启后的等级资料；本次未重跑旧库导入，合成 PostgreSQL 与恢复副本的最近一次演练见阶段 0156。[测试记录](test-report.md)

阶段 0159 沿用 SQLite 0086。管理员替换分组会更新指定用户的分组授权、个人 Key 主分组和有序分组列表，保留列表顺序和重复项。服务版本回退无需改表，已提交的授权和 Key 归属继续生效。原来就属于目标组的 Key 可能与迁移来的 Key 混在一起，需要精确恢复操作前状态时使用操作前备份。最近一次合成 PostgreSQL 迁移与恢复演练见阶段 0156。[测试记录](test-report.md)

阶段 0158 沿用 SQLite 0086，用户订阅查询只读现有订阅、分组与重置卡。Docker 新建卷的两条历史状态不同的订阅在强停重启后可按用户取回，回退服务版本无需转换数据。本轮未重跑旧 PostgreSQL 迁移，最近一次候选与备份恢复见阶段 0156。[测试记录](test-report.md)

阶段 0157 的分组订阅查询读取现有订阅、用户、分组和重置卡。SQLite 沿用 0086，回退服务版本无需数据转换。此次验证新建 Docker 卷内的过期和有效订阅在强停重启后可按分组检索；未复跑旧 PostgreSQL 演练，最近一次候选与备份恢复记录见阶段 0156。[验收记录](test-report.md)

阶段 0156 使用固定上游 332 条迁移创建合成 PostgreSQL 源。候选及恢复副本中，同一把旧 Key 都能通过主分组和次要分组检索，返回原 ID、原凭据和用户归属，已用额度与源值 999999999999.99999999 一致。SQLite 沿用 0086，本阶段新增只读接口，服务版本回退无需更改数据库。本次覆盖用户与个人 Key 的旧库迁移，账号管理文件导入最近一次演练见阶段 0155。[迁移夹具](../scripts/legacy_key_fixture.py) · [测试记录](test-report.md)

阶段 0155 在新建 Docker 卷按账号管理 JSON 格式导入合成 API Key 账号，再通过批量更新绑定分组。原界面分别读回配置的并发 7、会话 3 和 RPM 23。SQLite 沿用 0086，容量查询只读现存组、账号绑定和加密配置，回退服务版本无需转换数据库。此次未复跑旧 PostgreSQL 迁移，最近一次候选与备份恢复验收为阶段 0153。[Docker 夹具](../scripts/smoke-setup.py)

阶段 0154 的 Live 环境查询以当前服务端的操作系统和应用运行环境为输入。它不读写旧用户、账号凭据或分组开关。SQLite 沿用 0086，回退该查询只涉及服务版本。本次使用全新 Docker 卷验证原新建表单，PostgreSQL 候选及备份恢复最近一次见阶段 0153。[测试报告](test-report.md)

阶段 0153 在本地 Docker 用固定上游 332 条迁移建立合成 PostgreSQL 源。迁移工具将旧动态倍率规则的等级列表写入 SQLite 分组配置；旧源中为空的列表也显式保存。普通分组详情仍省略该字段。管理员在首次候选库及备份恢复副本分别查到同窗规则的 active 和 legacy 状态，额度和折扣一致。SQLite 版本沿用 0086。早期候选库中的规则若缺少该字段，摘要返回 503；用当前迁移工具从原 PostgreSQL 生成独立候选库并对账。已产生新写入的实例须另行核对这些变动后再切换。回退可使用切换前备份及对应服务版本。此次仅使用合成数据。[源库夹具](../scripts/legacy_access_fixture.py) · [恢复断言](../scripts/legacy_candidate_fixture.py)

阶段 0152 保留原分组倍率的读写契约。兼容旧客户端的 PUT 和 DELETE 均拒绝写入，Docker 合成夹具验证历史倍率和同组 RPM 覆盖保留。SQLite 版本为 0086，无升级或回退脚本变化；本轮未重跑 PostgreSQL 迁移。[验收记录](test-report.md)

阶段 0151 在原生合成数据卷验证清空 RPM 后的持久化结果。重启后原管理员倍率仍为 0.1234，RPM 为 NULL，另一用户的纯 RPM 配置行已删除，用户本身仍存在。SQLite 版本 0086，本轮未更改迁移脚本，也未重跑旧 PostgreSQL 迁移。[只读数据库核查](../scripts/smoke-setup.py)

阶段 0150 使用既有分组覆盖表。保存或清空 RPM 保留原用户的历史倍率，显式零值可跨服务重启保留。SQLite 版本仍为 0086。应用回退后覆盖值继续保存在数据库，旧版网关按分组默认限额执行。此次在原生 Docker 测试卷验证了保存、重启和清空；旧 PostgreSQL 候选库重建最近一次见阶段 0149。[重启验收](../scripts/smoke-setup.py)

阶段 0149 新增 SQLite 0086，记录旧库已发布的逐日实际扣费、汇总时区、保留起点和发布日期上界。运行 `python3 scripts/smoke-legacy-users.py ../EasySub2api --candidate-image easyapi-summary149:local`，完成固定上游 332 条迁移的合成 PostgreSQL 演练。候选库及恢复副本的各分组今日、昨日、累计金额与 PostgreSQL 对账一致，夹具含 123.4567890123 的历史日桶。SQLite 0085 旧候选库直接升级后没有源发布状态，此接口返回 503。用原 PostgreSQL 重新生成独立候选库即可补齐。原生安装直接读取已结算明细。回退应使用升级前备份及对应旧版应用；备份后的新增业务记录须另行对账。[迁移脚本](../migrations/0086_group_usage_rollups.sql) · [候选库验收](../scripts/legacy_candidate_fixture.py)

阶段 0148 在本地 Docker 镜像 `easyapi-stats148:local` 上运行 `python3 scripts/smoke-legacy-users.py ../EasySub2api --candidate-image easyapi-stats148:local`，退出码 0。候选库首次管理员登录后，逐组核对固定上游 PostgreSQL 的现存 Key 数、活跃 Key 数、历史请求数及原始费用。目录测试随后会创建个人 Key，因此在备份前再次记录各组统计值。恢复后以新会话读取，四个字段均与备份前一致。本阶段使用合成数据，SQLite 仍为 0085，回退应用无需更改数据库。[逐组对账](../scripts/legacy_candidate_fixture.py)

阶段 0147 用两个独立安装验证账号与代理文件迁移。新安装用自己的管理员登录，首次导入收到 HTTP 423 和 `ADMIN_COMPLIANCE_ACK_REQUIRED`，按该实例返回的确认短语提交后，同一份文件成功创建一个账号和一个代理。再次导出的两组记录与源文件一致。演练使用合成数据，数据库仍为 0085，无升级或回退脚本变更。旧用户 PostgreSQL 演练最近一次见阶段 0146。[Docker 演练](../scripts/smoke-setup.py)

阶段 0146 使用阶段 0145 的服务镜像和固定上游的 332 条 PostgreSQL 迁移，在隔离的合成数据上复跑旧用户演练。独立构建候选库，再从备份恢复到新目录。两处逐日用量的日期、token 和精确成本均与源库一致；管理员读取旧个人 Key 的归属、状态和归档记录也通过对账。恢复后仍要求原管理员 TOTP，已撤销的会话与挑战继续失效。钱包历史逐项对账 18 条源记录。

另一次独立 Docker 演练使用固定 Go 导出器生成代理及账号文件，经过原导入页面后，重启服务并核对授权导出的账号凭据和代理关联。两项演练均以退出码 0 完成。沿用 SQLite `0085`，本阶段仅更新验收记录，生产数据与生产切换仍待独立验收。[用户迁移演练](../scripts/smoke-legacy-users.py) · [账号文件互验](../scripts/check-proxy-wire.py)

阶段 0145 沿用 SQLite `0085` 和既有账号 JSON 格式。Gemini 手动同步写入原加密账号记录，配置指纹使用账号实际平台；OpenAI 仍使用原平台标识。新建表单预览不写账号。退回 0144 可使用同一数据库，已保存的 Gemini 信息保留，Gemini 手动同步入口恢复旧服务行为。本阶段使用合成账号 JSON，未重跑旧 PostgreSQL 演练。[指纹实现](../src/accounts/models/cache.rs)

阶段 0144 沿用 SQLite `0085`。管理员显式同步时用已保存的凭据和代理请求模型列表；提交时再检查账号版本、代理和权限，将目录与能力快照写入同一加密记录。503 不替换原目录；404/405 使用配置回退时保留先前的能力快照。回退至 0143 后该版本可以读取相同格式的目录，手动同步写入口随服务回退。未重跑旧 PostgreSQL 演练。[同步实现](../src/accounts/models/sync.rs)

阶段 0143 沿用 SQLite `0085`。模型预览使用新建表单的临时凭据，处理过程中只读取管理员身份，不创建账号或写入目录快照。服务回退到 0142 后可继续使用同一数据库，草稿预览入口随服务回退。本阶段未重跑旧 PostgreSQL 候选库演练。[预览实现](../src/accounts/models/preview.rs)

阶段 0142 沿用 SQLite `0085` 和原加密目录格式。进行中的查询按服务实例、账号 ID、配置指纹和代理归集，供应商失败时无需向数据库写入失败记录。回退至阶段 0141 可直接读取相同数据库；旧版本可能对同批失败请求重复查询供应商。本次没有重跑旧 PostgreSQL 迁移。[实现](../src/accounts/models/discovery.rs)

阶段 0141 沿用 SQLite `0085`。查询成功时，服务将模型 ID、同步时间和配置指纹写入现有加密账号数据的 `extra.upstream_model_catalog`。供应商端点不支持查询时生成的快照同时保存映射目标。写入核对原密文、代理、类型和有效状态；网络请求在事务外完成。回退到阶段 0140 可直接读取新缓存。本轮使用原格式的合成账号 JSON，未重跑旧 PostgreSQL 演练。[目录发现](../src/accounts/models/discovery.rs)

阶段 0140 可从加密的账号数据读取 `extra.upstream_model_catalog`。读取时核对固定上游使用的配置指纹；由配置生成的目录另核对映射目标。SQLite 仍为 `0085`，没有数据回填。回退至阶段 0139 后，该版本使用本地模型目录，原账号和缓存仍保存在数据库。本轮使用合成 JSON 导入，未重跑旧 PostgreSQL 迁移或恢复演练。[缓存读取](../src/accounts/models/cache.rs)

阶段 0139 沿用 SQLite `0085`。管理员选择模型时，服务按原账号 ID 读取已加密保存的账号映射和透传设置。`direct=true` 仅作用于本次读取，不改写凭据。回退到阶段 0138 可直接使用原数据库，新增的模型查询入口随服务回退。本轮使用通过原账号 JSON 格式导入的合成记录，未重跑旧 PostgreSQL 迁移或备份恢复。[目录实现](../src/accounts/models.rs) · [契约测试](../tests/auth_http/accounts.rs)

阶段 0138 沿用 SQLite `0085`。由原行菜单创建的影子保存父账号 ID、独立 Spark 模型映射和调度设置，不保存父账号的登录令牌。账号、分组及调度事件在同一写事务中提交。回退至 0137 后可读取已创建的影子，新建入口恢复到旧服务行为。账号备份仍遵循上游跳过影子的导出规则。本轮未重跑旧库演练。[创建实现](../src/accounts/shadow.rs)

阶段 0137 沿用 SQLite `0085`。管理账号查询按已有的 `parent_account_id` 找到有效父账号，在读取时解密并选取五个展示字段。普通账号从自身已保存的凭据读回订阅到期日。无需改写账号或重新导入；回退到 0136 后，原记录与父子关联继续保留。本次使用隔离测试卷建立父子关联，未重跑 PostgreSQL 迁移演练。[读取实现](../src/accounts/list.rs)

阶段 0136 的管理账号列表与详情从现有加密凭据中读回 `base_url`。带自定义路径的账号 JSON 沿用原导入格式，已有账号无需转换。SQLite 仍为 `0085`；回退至 0134 的服务时，列表会再次省略该字段，已保存的地址仍保留在原账号记录中。[读取逻辑](../src/accounts/list.rs)

阶段 0135 补齐个人 Key 历史逐日用量的合成旧库对账。在 SQLite 候选服务和备份恢复后的新目录，普通用户按原 Key ID 查询，结果均与源 PostgreSQL 独立汇总一致，包括同日多笔、十位小数成本和跨日筛选。演练沿用 SQLite `0085` 和阶段 0134 的服务镜像，本阶段仅修改验收脚本和报告，无需应用数据库升级或执行数据回退。[测试报告](test-report.md)

阶段 0134 沿用 SQLite `0085`。逐日明细按用户和 Key 在同一读事务中查归属、归档状态与用量。费用使用原生记录或历史档案各自的定点精度读取。本阶段仅新增查询，回退到 0133 可继续使用同一数据库。本轮以合成原生计费记录验收，旧库逐日金额对账尚待迁移演练。[聚合实现](../src/usage_history/charts.rs) · [接口测试](../tests/auth_http/messages.rs)

阶段 0133 沿用 SQLite `0085`。个人 Key 列表的批量用量在同一读事务中核对归属和归档状态，读取原生或已迁入用量的实际费用、token 和请求数。无需转换数据或重新扣款；服务回退无需还原数据库。本轮使用本地合成数据，未重跑旧库迁移演练。[批量查询](../src/usage_history/batch_keys.rs)

阶段 0132 的用户仪表盘汇总和趋势查询沿用 SQLite `0085`，按登录用户读取本机已结算记录或既有旧库用量档案。没有新增迁移、账本写入或重算扣费。需要平台归属的正费用历史记录若缺少可核实的来源，汇总返回历史不完整错误。回退服务无需恢复数据库。本阶段未重跑 PostgreSQL 候选库演练。[汇总查询](../src/usage_history/dashboard.rs)

阶段 0130 沿用 SQLite `0085` 和阶段 0129 的限流配置迁移。启动新服务后，已保存的用户及重查询阈值对已接入的面板路由生效；关闭总开关、某档阈值为零或管理员豁免时，按配置跳过相应计数。单进程窗口在重启时清零。回退至阶段 0129 可使用同一数据库，已保存的用户及重查询阈值在旧服务中不执行。[实现](../src/settings/rate.rs)

阶段 0129 将旧 `settings.panel_rate_limit_settings`（即 `settings` 表中同名 key 的 value）纳入历史预检和候选库构建。读取使用只读源事务；原文进入加密暂存，再在候选 SQLite 的 `panel_settings.panel_rate_limit_settings` 中逐字回读。缺失保留为 SQL NULL，显式空串保留为空串。源值超过 1 MiB 或候选已存在不同配置时中止。沿用 SQLite `0085`，没有新增表结构。旧服务与本阶段服务对 JSON `null` 等边界值的解释存在版本差异；回退服务前需核对实际生效配置，恢复历史快照还需对账其后的写入。[迁移实现](../src/bin/easyapi-users/panel_rate_limit.rs) · [读取逻辑](../src/settings/rate.rs)

阶段 0128 将 SQLite 从 `0084` 升到 `0085`，在面板设置中加入可空的限流配置字段。原生旧库缺省时沿用固定上游默认值，公共 IP 每分钟 300 次。管理员从原页面保存的配置写入 SQLite；一分钟窗口内的计数由单进程内存维护，重启重新计数。旧 PostgreSQL 中已自定义的 `panel_rate_limit_settings` 仍待候选库迁入与对账。回退使用升级前快照与对应密钥，快照后保存的设置和其他写入需要另行对账。[数据库变更](../migrations/0085_panel_rate_limit.sql)

阶段 0127 在历史数据预检与候选库构建中纳入 `announcements` 和 `announcement_reads`。迁移按公告、阅读记录的顺序安装，逐行回读全部字段并核对两张表的行数。公告保留旧 ID、定向 JSON、通知方式、展示窗口和操作人。SQLite `0084` 为历史阅读记录保存源 ID 和创建时间，首次阅读时间仍沿用原字段，精度为微秒。从 `0083` 升级时，本地已有阅读记录的两个来源字段均为空。回退到升级前快照需使用相应密钥，并对账快照之后的写入。[数据库变更](../migrations/0084_legacy_announcement_reads.sql) · [字段映射](../src/bin/easyapi-users/user_attributes.rs)

阶段 0126 沿用 SQLite `0083`。阅读状态查询在同一个读事务中读取目标公告、用户和已读记录，归档后仍可查询历史阅读时间。本次发布与回退无需数据库升级。旧 PostgreSQL 公告及已读记录尚待迁入和对账。[数据访问](../src/announcements/status.rs)

阶段 0125 将 SQLite 从 `0082` 升级至 `0083`，添加按用户和公告唯一的已读表。升级从空的已读表开始，现有公告保留。删除用户或公告时由外键级联清理对应已读记录。回退到升级前快照需要匹配的密钥，并需对账快照后新增的阅读状态和其他业务写入。旧 PostgreSQL 公告及已读记录迁移仍待完成。[迁移脚本](../migrations/0083_announcement_reads.sql)

阶段 0124 继续使用 SQLite `0082`。公告编辑在同一写事务中重新核对权限、读取现有记录并更新。未提交的展示时间保留原精度，创建人和创建时间保持原值。服务版本回退无需变更表结构；还原已经提交的编辑需要历史数据或备份。本轮使用合成公告。[数据访问](../src/announcements/repo.rs)

阶段 0123 沿用 SQLite `0082`，部署及回退不需要升级数据库。创建公告在单个事务内核对管理员和合规确认，写入 UUIDv7、操作人、时间及定向规则。旧 PostgreSQL 历史公告迁入和对账仍待实施；本轮只使用合成公告。[创建实现](../src/announcements/create.rs)

阶段 0121 沿用 SQLite `0082`。公告删除按固定版执行硬删除。回退服务版本不能恢复已删除的公告；恢复此类数据需要删除前的快照及匹配密钥。验收仅删除隔离 Docker 库和临时测试库中的合成公告。[数据访问](../src/announcements/repo.rs)

阶段 0120 复用 SQLite `0082` 的公告表。管理列表只读，复用现有权限、字段及索引，此阶段部署和回退均无需数据库升级。验收使用合成草稿及归档公告；旧 PostgreSQL 公告、定向规则和已读记录的迁移对账仍待完成。[数据访问](../src/announcements/repo.rs)

阶段 0119 新增 SQLite `0082` 公告表和活动公告查询索引。旧实例升级后从空公告表开始。PostgreSQL 历史公告和已读记录仍待迁入；用户记录及上游账号的导入格式沿用原契约。回退到 `0081` 应恢复升级前的数据库快照及匹配密钥，快照之后产生的数据需另行对账。[迁移脚本](../migrations/0082_announcements.sql) · [升级测试](../tests/session_upgrade.rs)

阶段 0118 沿用 SQLite `0081`。优惠列表读取已有分组规则、订阅、等级、消费与个人活动额度，部署和回退无需数据库升级。本轮在临时库和本地 Docker 使用合成规则验证，未重跑 PostgreSQL 迁移与恢复演练。[HTTP 用例](../tests/auth_http/groups.rs)

阶段 0117 的仪表盘等级只读 SQLite `0081` 中的规则、档位、用户指派、消费事件、分组与个人折扣用量。部署和回退均无需数据库升级。此次使用合成 SQLite 记录和 Docker 临时安装，未重跑旧站 PostgreSQL 迁入与恢复演练。[等级接口用例](../tests/auth_http/groups.rs)

阶段 0115 仅调整分组弹窗。SQLite 沿用 `0081`，部署或回退前端资源均无需数据库升级；本轮用后端专项验证更新分组时保留已有个人倍率，未重跑 PostgreSQL 迁移演练。[分组授权用例](../tests/auth_http/user_grants.rs)

阶段 0114 升至 SQLite `0081`。候选库分别迁入 PostgreSQL 的 `oidc_connect_enabled` 和 `oidc_connect_provider_name`。开关记录仅小写 `true` 表示启用，缺少记录时沿用部署默认。空白名称回退到部署名称，再回退到 `OIDC`。从 `0080` 升级后两列均为 NULL。原站仅在 YAML 配置这两个值时，需在目标部署设置对应的 `OIDC_CONNECT_ENABLED`、`OIDC_CONNECT_PROVIDER_NAME`。本阶段覆盖公开展示字段，客户端凭据和授权端点配置仍待迁入。回退时在新目录恢复升级前快照、配套密钥和 `0080` 服务，对账恢复点之后的业务写入。[升级脚本](../migrations/0081_public_oidc_settings.sql) · [旧库读取与对账](../src/bin/easyapi-users/oidc_settings.rs)

阶段 0113 沿用 SQLite `0080`。绑定准备接口只读现有用户会话，退出沿用已有会话撤销逻辑。无需数据库升级。回退应用时已签发的浏览器绑定 Cookie 最长保留十分钟。本轮未重跑旧站数据导入；最近一次候选与恢复对账见阶段 0112。[接口实现](../src/auth/binding.rs)

阶段 0112 升至 SQLite `0080`。从固定版旧库生成候选时，迁移器从已核对的加密身份记录中提取用户、提供方、键及主记录排序时间，并保存展示名和头像地址的 SHA-256 用于精确比对。该表只参与资料来源推断。从现有 `0079` 原地升级会创建空表，历史来源需从旧库快照重新构建候选库。回退需在独立目录恢复升级前的一致备份，使用配套密钥和 `0079` 程序，再对账升级后的写入。[数据库迁移](../migrations/0080_profile_identity_sources.sql) · [迁移实现](../src/bin/easyapi-users/identities.rs)

阶段 0111 仅修正登录测试。SQLite 仍为 `0079`，无需升级或数据回退。本轮在临时空库创建用户核对登录，历史用户的导入和恢复沿用阶段 0110 的演练记录。[测试报告](test-report.md)

阶段 0110 升至 SQLite `0079`。从固定上游重新构建候选库时，迁移器从已通过加密暂存核对的邮箱身份行中提取所属用户、提供方、标识、展示邮箱和时间；资料记录不授予登录权限。从 `0078` 原地升级时，保留现有邮箱登录记录，新增资料表初始为空。若需历史元数据，须从旧库快照重新构建候选库。回退使用 `0078` 程序与升级前一致备份恢复到独立目录，升级后的业务写入需先对账。[迁移脚本](../migrations/0079_profile_email_identities.sql) · [迁移实现](../src/bin/easyapi-users/identities.rs)

阶段 0109 将 SQLite 升至 `0078`。原 PostgreSQL 头像的记录 ID、所属用户 ID、存储类型、存储键、URL、内容类型、字节数、SHA-256、创建和更新时间共十项进入加密暂存，在候选库写入后逐项读回。时间统一以 UTC 微秒表示，内联图片原样迁入。预检和构建结果的 `avatar_records` 给出记录数。已有本地头像升级后保留，来源 ID 为空。回退需使用 `0077` 程序和配套升级前备份恢复至独立目录；恢复点之后的写入需另行对账。[升级脚本](../migrations/0078_avatar_source_id.sql) · [迁移实现](../src/bin/easyapi-users/user_attributes.rs)

阶段 0108 升至 SQLite `0077`，新增按用户 ID 关联的头像表。升级不会为已有用户生成头像。回退到 `0076` 时，使用升级前快照及匹配密钥恢复至独立目录；恢复点之后上传、替换、清除头像及其他写入需另行对账。旧站 PostgreSQL 的 `user_avatars` 尚未导入。[数据库迁移](../migrations/0077_user_avatars.sql)

阶段 0107 沿用 SQLite `0076`。本人修改通知邮箱时，旧字符串数组会在事务中按上游规则转换为对象数组；旧地址默认未验证，已有对象的验证状态保留。启停修改首个匹配地址，移除删除全部匹配地址。回退服务版本后原读取接口仍能读取对象数组；恢复已移除地址需要相应的操作前备份。本阶段使用合成 SQLite 样本，未重跑 PostgreSQL 全量迁移。[契约测试](../tests/auth_http.rs)

阶段 0106 沿用 SQLite `0076` 的个人资料行保存余额提醒开关和阈值，额外通知邮箱沿用原值。此次无需数据库升级；回退服务版本后，阶段 0103 的读取接口仍可读取已保存的值。本轮未重新运行旧库迁移演练。[数据访问](../src/auth/repo.rs)

阶段 0105 在用户迁移的只读 PostgreSQL 快照中采集 `balance_low_notify_enabled`、`balance_low_notify_threshold` 和 `balance_low_notify_recharge_url`。候选库保留阈值与充值链接原文，开关按上游规则转换。源行缺失时沿用关闭、零、空链接。三项设置在同一 SQLite 事务中落库并逐项核对，超出暂存单条 1 MiB 上限会中止构建。原库和输入库均保留；切换前可丢弃候选目录后重新构建。沿用 SQLite `0076`。[实现](../src/bin/easyapi-users/balance_notices.rs) · [演练](../scripts/legacy_candidate_fixture.py)

阶段 0104 将 SQLite 升至 `0076`。站点余额提醒默认关闭，默认阈值为零，充值链接为空。新字段仅作用于站点设置，已有用户偏好保存在原表中。旧站 PostgreSQL 的这三个全局设置仍待迁入。回退使用 `0075` 程序、对应密钥和升级前的一致备份恢复至独立目录，升级后如有写入，须先停止写入并对账。[迁移脚本](../migrations/0076_balance_notice_settings.sql)

阶段 0103 复用 SQLite `user_directory_profiles` 中已迁入的四项余额提醒偏好。`/auth/me` 按当前会话的用户 ID 读取，历史字符串邮箱转换为未验证、未停用的条目。缺少资料行的早期候选库继续省略这些字段。此项为只读取值，沿用 SQLite `0075` 和既有导入器，回退服务版本无需转换数据库。本阶段未重新执行 PostgreSQL 全量迁移。[读取实现](../src/auth/repo.rs)

阶段 0102 使用固定上游 PostgreSQL 的合成双因素管理员验证改密。将改密后的候选库备份恢复到独立目录，并使用该候选库的密钥启动服务。恢复前的访问令牌、刷新令牌与待完成登录挑战均被拒绝，新密码配合迁入的原验证器可登录原管理员 ID。沿用 SQLite `0075`。如回退到改密前的快照，密码也会回到该快照时的状态。[迁移演练](../scripts/legacy_candidate_fixture.py)

阶段 0101 在第二份独立候选库中修改迁入普通用户的密码。新目录使用该候选库的签名密钥恢复改密后的快照，新密码可登录；原密码及备份前的会话被拒绝。原候选库仍可使用旧密码登录，源 PostgreSQL 与迁移输入继续通过演练的摘要核对。使用 SQLite `0075`，没有新增数据库迁移。选择回退快照时需区分改密前后的身份状态。[演练代码](../scripts/legacy_candidate_fixture.py)

阶段 0100 沿用 SQLite `0075`，使用现有 bcrypt 密码字段和身份变更触发器。改密与撤销原会话在同一事务完成。回退到上一阶段镜像后，用户继续使用新密码登录，已撤销的会话保持失效。本阶段浏览器样本为临时新建账号，旧库账号改密仍待专项验收。

阶段 0099 将旧 PostgreSQL 使用说明的发布开关、Markdown 正文和更新时间投影到 SQLite `0075` 已有字段。缺少正文行时沿用原默认说明，显式保存的空正文保留为空。两次独立构建与另目录恢复后，测试核对到相同的正文、开关和 UTC 秒级显示时间。1 MiB 正文通过预检，超限一个字节时整次构建失败，目标目录未发布。旧站与原输入库保持原状。回退可继续使用迁移前实例及备份；本阶段无需数据库降级。[迁移实现](https://github.com/AsukaCC/EasyApi/blob/f23233d4dd4f2b13b78291207f1238072dcc041a/src/bin/easyapi-users/usage_guide.rs) · [候选库及恢复验收](../scripts/legacy_candidate_fixture.py)

阶段 0098 复用 SQLite `0075` 的前端地址字段；阶段 0097 的旧值继续用于管理员回显和授权发现。保存操作沿用现有事务与变更字段审计。回退到阶段 0097 镜像后，发现接口仍读取最后一次保存的地址；需要撤销配置更新时，在回退前恢复原值。

阶段 0097 新增 SQLite `0075`，为 `panel_settings` 增加默认空字符串的 `frontend_url`。候选构建从只读 PostgreSQL 快照读取该设置，加密暂存并在写入后逐字回读。带显式端口及编码子路径的合成源值已在两份独立候选库和另目录恢复后的快照中逐字对账。部署配置使用 `SERVER_FRONTEND_URL`；该配置与 `MCP_PUBLIC_URL` 均由运营者提供。回退使用升级前快照及原签名密钥，在独立目录用旧镜像恢复。本地预览已在升级前创建并验证 `/data/pre-0097.sqlite`。[SQLite 迁移](../migrations/0075_frontend_url.sql) · [候选库对账](../scripts/legacy_candidate_fixture.py)

阶段 0096 的两条公开资源发现路由读取部署变量 `MCP_PUBLIC_URL`，沿用 SQLite `0074`。本阶段无数据库写入或新迁移，回退到阶段 0095 镜像后两个路由恢复到上一版的行为。阶段 0094 的授权记录和阶段 0095 的连接配置继续按原步骤迁移。

阶段 0095 的 MCP 连接地址来自部署变量 `MCP_PUBLIC_URL`。迁移时沿用原部署的显式地址，留空时原页面显示连接配置不可用。本阶段沿用 SQLite `0074`，没有新增迁移脚本或数据写入。修改地址或回退到上一阶段镜像时重建服务容器即可。OAuth 令牌的导入与验证仍待实施。[启动配置](../src/main.rs) · [Compose 配置](../compose.yaml)

阶段 0094 复用 SQLite `0074` 的 MCP 授权表。候选库生成器在只读 PostgreSQL 事务内统计源行、核对列类型，逐行加密暂存。写入独立候选库时核对 12 个字段和行数，报告字段为 `mcp_grant_records`。三条合成授权在两次独立构建和新目录恢复后的备份中均与 PostgreSQL 相符，包含不同所有者、只读标记、资源、令牌版本、空值、有效期及微秒级最近使用和撤销时间。迁移不签发令牌，迁入的历史凭据能否继续用于协议访问仍待独立验证。应用回退使用操作前快照及其签名密钥恢复至独立目录。[迁移与对账](../src/bin/easyapi-users/user_attributes.rs) · [恢复演练](../scripts/legacy_candidate_fixture.py)

0093 联合迁移演练使用 `python3 scripts/smoke-legacy-users.py ../EasySub2api --email-blacklist --candidate-image easyapi-blacklist93:local`，退出码 0。已在候选库及另目录恢复副本读回有效地址顺序，按邮箱别名匹配到同一原用户 ID；持有人通过原密码登录，普通会话读取管理名单返回 403。固定版 332 份 PostgreSQL 迁移建立合成源库，最终复核包含钱包、个人 Key、归档冲突、MFA 和源库一致性。[联合演练](../scripts/legacy_candidate_fixture.py)

阶段 0093 新增 SQLite `0074`。现有安装从 `0073` 升级时名单为空；旧 PostgreSQL 的 `settings.registration_email_blacklist` 随候选库构建迁入，按固定版读取规则过滤无效条目并保留有效条目的顺序。保存或迁入名单后，已有用户维持原状态，管理员另行确认时才禁用。Docker 实测新名单跨重启保留，旧镜像从升级前快照另目录恢复，原个人 Key 及其绑定均可读回。新增的 MCP 授权表可记录本地授权撤销，历史授权及令牌的迁入另列验收。[SQLite 升级](../migrations/0074_registration_email_blacklist.sql) · [候选库构建](../src/bin/easyapi-users/creation_defaults.rs) · [回退测试](../scripts/check-key-group-upgrade.cjs)

0092 联合演练使用 `python3 scripts/smoke-legacy-users.py ../EasySub2api --ordered-key-groups --admin-user-keys --candidate-image easyapi-key-groups92:local`，退出码 0。332 份固定上游 PostgreSQL 迁移建立合成源库，管理员与持有人在候选库及另目录恢复后均核对了旧 Key。实际检查包含主组 B、列表 A/B 的顺序、缺少分组的冲突、钱包和权限。最终镜像 `easyapi-key-groups92:verified` 另经原页面、SQLite 升级和回退演练验证。[合成记录及字段断言](../scripts/legacy_key_fixture.py)

阶段 0092 使用 `0073` 迁移保留每个个人 Key 的有序分组列表。旧 SQLite 卷中已绑定的单组按原值初始化；旧 PostgreSQL 的主组与有序列表分别迁入，两者可有不同的首项。预检会拒绝缺少同来源分组的记录。已在 Docker 用 `0072` 创建带分组的 Key 并备份，升级后核对原凭据、主组及列表，再清空绑定；旧镜像从升级前快照在独立目录恢复，读回原凭据及原分组。[迁移脚本](../migrations/0073_personal_key_groups.sql) · [升级与回退演练](../scripts/check-key-group-upgrade.cjs)

| 数据来源 | 操作入口 | 已有验收依据 |
|---|---|---|
| 固定旧版 PostgreSQL 的平台用户 | 离线运行 `easyapi-users`，从只读源预检、分阶段导入，使用 `build-candidate` 创建独立 SQLite 候选库 | 以合成源库验证旧密码、TOTP、用户身份归属及归档状态；管理员迁入需显式选择。见[联合演练入口](../scripts/smoke-legacy-users.py)。 |
| 平台用户的钱包与个人 API Key | 同一只读来源分别核对钱包余额桶、流水、Key 归属、额度与权限 | 联合演练在候选库和快照恢复副本读回原数据，授权范围与管理操作分别检查。见[钱包核对](../scripts/legacy_proxy_candidate_fixture.py)及[Key 核对](../scripts/legacy_key_fixture.py)。 |
| 原「账号管理」导出的账号与代理 JSON | 以管理员身份从原页面文件导入，按返回结果核对每一行 | 已用固定版 Go 导出文件验证凭据及代理绑定。目标库分配新账号 UUID；文件未承载的账号分组、负载因子、手动调度及影子关联需从数据库核对。见[账号文件导入](../src/accounts/import.rs)。 |
| 已运行 EasyApi 的 SQLite 卷 | 使用匹配的服务版本、迁移链和签名密钥升级；另存操作前快照 | 本轮实际从 `0071` 升至 `0072`，另库恢复并核对账号设置。仅复制账号 JSON 无法代替数据库快照。见[升级演练](../scripts/check-account-settings-upgrade.py)。 |

生产源库的版本、记录总量和逐笔对账结果仍待在实际副本上核实。下文按阶段记录已测试的格式、失败行为和回退条件。

## 计费倍率与管理员读取用户 Key（阶段 0090、0091）

这两个阶段沿用 SQLite `0072`。账号倍率沿用原账号导出字段；同步冲突会拒绝整批修改。管理员查看用户 Key 只读现有个人 Key 表，按所属用户和软删除状态取数。已迁入的单组绑定继续按原 UUID 展示；迁入含多个绑定的原记录仍会在预检中报错。需要撤销倍率写入时，使用操作前的 `0072` 快照与配套密钥恢复到独立目录，再复核倍率、钱包及 Key 归属。[文件核对](../scripts/legacy_proxy_candidate_fixture.py) · [旧 Key 核对](../scripts/legacy_key_fixture.py)

0090 单独的联合演练在访问 Docker 候选服务时触发客户端 5 秒超时，当次没有完成倍率核对。0091 联合复验采用 30 秒请求超时，命令为 `python3 scripts/check-proxy-wire.py ../EasySub2api --migrated-user-keys easyapi-keys91:local`，涵盖同一候选服务的账号倍率和管理员 Key 目录。[演练入口](../scripts/check-proxy-wire.py)

0091 已在候选库和另目录恢复的新会话分别读回两个用户的原个人 Key，逐条核对 ID、原凭据、状态、额度、已用额度、最后使用时间、分组及到期；归档条目被排除，普通用户对管理员入口的请求返回 403。原 Go 文件的账号按勾选提交 `0.37555` 后导出 `0.3756`，恢复时先读回该值，再按筛选改为零。两次导出均核对原凭据、代理绑定和其余账号字段，钱包余额及个人 Key 归属均通过核验。[联合演练](../scripts/legacy_candidate_fixture.py)

## 批量编辑账号调度字段（阶段 0089）

SQLite `0072` 重建账号设置表，放开并发和优先级的非负约束，新增可空的负载因子。原账号 UUID、凭据密文和检索标记原样复制。迁移事务暂存并恢复以外键关联的周用量观测，原有账号的负载因子初值为 NULL。升级前使用 `easyapi backup` 保存 SQLite 快照，另行保管匹配的签名密钥。回退应使用升级前快照及原版本，先对账快照后的写入。[迁移 SQL](../migrations/0072_account_scheduling_fields.sql) · [上一版升级测试](../tests/session_upgrade.rs)

原账号 JSON 包含并发和优先级，省略负载因子、账号状态和手动调度开关。用批量 API 写入负值后，导出文件可含负值；固定上游的文件导入器会拒绝负并发或负优先级。要完整还原这类账号应使用数据库快照。演练已用旧镜像恢复操作前快照，并用新镜像恢复负载因子为 18 的快照。另在 10,000 个合成账号和 10,000 条周观测上，实际运行迁移 SQL，在删表后进程退出；重开时所有旧字段逐条一致，重试后外键及完整性检查通过。[上游导入校验](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/handler/admin/account_data.go#L691) · [升级中断演练](../scripts/check-account-settings-upgrade.py)

阶段 0089 的完整联合演练通过。332 份固定版 PostgreSQL 迁移建立源库，旧管理员使用旧密码和 TOTP 完成验证，在 SQLite 候选库更新原 Go 文件导入的账号；另目录恢复后再次登录，先读到负载因子 17，再次验收并发、负优先级和状态。按 UUID 导出复核了凭据、代理绑定和两个可导出数值。普通用户受限、钱包各余额桶及个人 Key 归属在两次核对中均一致，最后的冲突、事务回滚、损坏数据和迁移链检查全部通过。复验命令为 `python3 scripts/check-proxy-wire.py <固定上游检出> --migrated-candidate easyapi-scalar89:compose`，镜像 ID 为 `sha256:7ef3a3c20bb63ef7b6637045a6b1592061259bc15b8dc40bbd6c7753a9532574`。[候选库及恢复核对](../scripts/legacy_proxy_candidate_fixture.py)

## 批量替换分组（阶段 0088）

沿用 SQLite `0071`。每个绑定保存已有账号和组的 UUID，优先级从 1 开始。已有绑定按原值读取；仅在明确提交分组数组时替换该账号的绑定。固定版账号 JSON 没有分组 UUID 和绑定优先级，迁移这两项需要另行核对绑定表或使用同库快照。分组编辑使用已有的账号分组表和通知表，无新增 SQL 迁移。[旧文件字段](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/handler/admin/account_data.go#L60) · [前后状态验证](../scripts/check-account-bulk-groups.cjs)

本地从阶段 0087 的空卷通过原 JSON 导入三个账号，显式跳过默认组绑定。在阶段 0088 上分别验证双组替换、仅对筛选目标清空、重启、恢复已绑定快照。恢复后按导入所得 UUID 和绑定优先级逐项比对。操作前快照可由阶段 0087 镜像还原，恢复时需重新登录。新写入在回退前仍须按快照时间对账。[Docker 演练](../scripts/check-account-bulk-groups.cjs)

固定上游 332 份 PostgreSQL 迁移建立的合成源库中，原管理员以旧密码及 TOTP 登录。在候选库和另目录恢复副本上均通过原 Go 账号文件重绑分组、部分失败、按筛选清空、凭据导出、钱包及个人 Key 对账。随后运行末尾的损坏数据用例时，宿主同时构建新版本，旧演练使用的迁移 CLI 被替换，终止于迁移链版本校验。后续演练启动时把服务和 CLI 一起复制到该次演练的临时目录。[联合迁移脚本](../scripts/smoke-legacy-users.py)

## 批量启停调度与账号备份（阶段 0087）

沿用 SQLite `0071`。原账号文件导入后由目标库分配账号 UUID；勾选、调度开关、临时禁调和快照恢复都按该 UUID 核对。账号 JSON 备份沿用固定版格式，跳过所有有母账号的影子，只为实际导出的普通账号收集代理。有跳过项时返回 `skipped_shadows`，零项时省略。单独导出影子得到空的账号和代理数组。调度开关随 SQLite 快照保存。普通账号的凭据和代理绑定可经原账号文件迁入。[固定版导出](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/handler/admin/account_data.go#L119) · [Rust 导出](../src/accounts/export.rs) · [切换测试](../scripts/check-account-bulk-scheduling.cjs)

在阶段 0086 镜像通过原格式导入 1,002 个合成账号，保存操作前快照后，阶段 0087 镜像读取同一个卷。停调搜索结果再恢复其中两条，重启和操作后快照恢复均读得相同的 999 个停调 UUID，未选账号继续启用。另用阶段 0086 镜像还原操作前快照，以原用户重新登录，停调数为零。回退时应先处理快照之后的写入。测试使用本地隔离卷。[快照和回退核对](../scripts/check-account-bulk-scheduling.cjs)

固定上游 PostgreSQL 16 的 332 份迁移用于建立隔离源库。阶段 0087 候选和独立恢复副本均以原管理员密码及 TOTP 登录，按勾选的 UUID 启调，再按原账号名称筛选停调。两次均验证管理员权限、普通用户拒绝、合法缺失 UUID 的回执和运行时开关。原 Go 文件中的凭据和代理绑定、迁入用户的钱包及个人 Key 权限在操作前后均一致。[联合验证入口](../scripts/check-proxy-wire.py) · [候选库验收](../scripts/legacy_proxy_candidate_fixture.py)

## 上游账号删除（阶段 0086）

SQLite 从 `0070` 升级到 `0071`，增加定时测试计划、执行结果、外键和索引。已有账号及归档时间原样保留，升级后两张新表为空。原账号导入导出文件继续承载账号配置、凭据和代理引用。固定版账号 JSON 不带源账号的数据库主键；用此格式导入时由候选库分配 UUID，后续升级和恢复保留该 UUID。旧用户和个人 Key 的源 ID 通过独立的 PostgreSQL 迁移核对。旧 PostgreSQL 的定时计划与执行结果需在相应模块迁移时单独对账。删除只归档上游账号，保留其 UUID 及已结算或在途调用的外键；同时清理关联分组、计划和结果。文件导出与代理关联列表会排除已归档行。历史导入回执继续按原有效期重放。[增量迁移](../migrations/0071_account_test_plans.sql) · [删除事务](../src/accounts/archive.rs) · [升级测试](../tests/session_upgrade.rs)

一次性 Docker 卷由阶段 0085 创建，从原文件接口导入 8 个合成账号，再用测试 SQL 设置代理绑定和母账号与 Spark 影子的关系。备份并升级后，测试 SQL 为每个账号加入一项定时计划和一条测试结果。通过原页面删除后剩 1 个未选账号，它的代理引用、OAuth 凭据导出、定时计划与测试结果均可读回。在途的回环 Messages 调用在账号删除后完成结算；此前的一笔扣款与本次扣款均指向原账号或其关联的历史调用。强停重启后再次核对，再用原密钥将删除后快照还原到独立目录。两笔扣款和钱包余额均逐字段相符，SQLite 完整性通过，外键异常零行。[本地升级和恢复演练](../scripts/check-account-delete.cjs)

回退用阶段 0085 镜像搭配操作前的 `0070` 快照。本地还原后可读回 8 个原账号，调用前的用量和扣款均为零。0085 镜像明确拒绝还原 `0071` 快照。实际回退需要对账快照之后的用量、扣款及其他写入。

在临时 PostgreSQL 16 执行固定版 332 个迁移后，以原管理员的密码和 TOTP 登录 Rust 候选。首次迁入以及独立快照恢复后的两次演练，都通过原 Go 格式额外导入两条测试账号。普通用户无法删除它们。管理员单删第一条，再批删第二条、已删的第一条和重复标识，结果为两项、成功一项、失败一项。两条归档记录均从详情和显式导出范围移除。原账号的代理关联和凭据导出、迁入用户的钱包各项和个人 Key 权限在两次操作前后均相符。此联合演练使用 `easyapi-delete86:local`，镜像 ID 为 `sha256:f1dec8ab86b98eeac5e6b5ecc0997ff368ca40c3086c909babac99472dff0a32`。[旧库与账号文件联合验收](../scripts/legacy_proxy_candidate_fixture.py)

## 批量重置状态（阶段 0085）

沿用 SQLite `0070`，没有新增迁移或导入字段。原账号管理文件包含账号配置、凭据和代理引用，运行时状态与 EasyApi 通知则由数据库快照保存。版本升级保留已有调度开关；旧服务可能在上游永久错误后留下已开启的值，也可能是管理员后续主动开启，升级时无法从现值区分，故沿用存量值。新服务观察到的永久鉴权或账单错误会同步关闭该账号调度。批量清错保留原账号 UUID、绑定、凭据和调度开关。[重置实现](../src/accounts/batch_reset.rs) · [上游错误写入](../src/accounts/temp_rules.rs)

在阶段 0084 镜像写入 1,004 个合成上游账号并保存操作前快照，阶段 0085 镜像使用同一卷完成部分失败、重试及跨页重置。强停后启动读回已重置账号、原停调值与未选账号状态。SQLite `quick_check` 通过，`foreign_key_check` 零行。旧镜像配旧快照可回退到操作前；新旧镜像均能配操作后快照读回新状态，其中 OAuth 文件的原凭据也重新核对一致。回退到旧镜像会恢复旧版的鉴权错误处理行为，批量重置入口随版本回退。回退到旧快照还需另行对账快照之后的写入。[快照演练](../scripts/check-account-batch-reset.cjs)

临时 PostgreSQL 16 执行了固定版的 332 个迁移。用迁入管理员的原密码及 TOTP 登录，在第一次导入和快照恢复后的两个目录分别用原 Go 账号文件操作。将同一账号的标准 UUID、紧凑大写形式和一个缺失 UUID 同时提交，得到总数 3、成功 2、失败 1；再次只提交紧凑形式得到成功 1 且 `errors` 为 null。普通用户提交返回 403。两次操作后均核对原 UUID、手动停调值、代理引用和原凭据导出，联合夹具同时核对用户钱包及个人 Key 归属。[迁移夹具](../scripts/legacy_proxy_candidate_fixture.py) · [测试报告](test-report.md)

在同一批次的计费演练中，普通用户向回环上游发送了一次 Messages。原个人 Key 产生一笔用量及扣款，经过管理员清错和手动启用后仍为同一笔。在强停重启和分别使用 0084、0085 镜像恢复操作后快照后，逐字段对账用量、钱包余额表和扣款流水均一致。使用 0084 恢复操作前快照后，钱包回到调用前的余额，用量和扣款流水均为空。离线联合迁移演练也已运行至结束，覆盖首次候选和恢复目录的原用户登录、TOTP、钱包、个人 Key 与原账号文件。[计费与快照验证](../scripts/check-account-batch-reset.cjs) · [联合演练入口](../scripts/check-proxy-wire.py)

## 单账号异常状态和调度通知（阶段 0084）

SQLite 从 `0069` 升级到 `0070`。调度通知新增可空去重键和针对非空键的唯一索引。旧行仍可查询，升级后同一账号的多次变更只保留一条待处理通知。旧账号加密数据缺少新增的两个原因字段时按空字符串读取。原管理文件继续接受 `credentials.temp_unschedulable_rules`；文件中的模型级限流可随 `extra.model_rate_limits` 迁移。账号级运行状态、手动调度开关和错误原因需从源端另行核对，固定 Go 的账号文件不携带这些字段。新网关只将 HTTP 状态摘要存入原因，避免上游错误原文夹带请求内容或凭据。[数据库迁移](../migrations/0070_pending_scheduler_change.sql) · [原因读取](../src/accounts/recovery.rs) · [固定版文件字段](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/handler/admin/account_data.go#L60)

在独立 Docker 卷上由阶段 0083 镜像生成两条旧事件和升级前快照。新镜像读取同一账号 UUID，经多次异常与恢复后，旧事件两条、新待处理事件一条，SQLite 完整性检查通过、外键异常零行。带有效禁调原因的快照用原密钥还原到新目录后，管理员重新登录可读回相同截止时间、关键词、规则序号和摘要，再解除禁调。另一份运行库解除禁调后经过强停、重启，仍读回恢复后的状态。回退用阶段 0083 镜像及升级前快照；旧镜像会拒绝还原 `0070` 快照。切换时需核对快照后新增的用户、账务和账号写入。[Docker 恢复演练](../scripts/check-account-recovery.cjs)

另在临时 PostgreSQL 16 建立固定版全部 332 个迁移，离线迁入合成平台用户、钱包和个人 Key。用迁入管理员的原密码和 TOTP 登录新服务，再导入固定 Go 处理器导出的账号与代理文件。管理员可读取和清理该 UUID 的状态，普通用户调用恢复接口返回 403。账号手动停调值、代理绑定与原凭据导出均逐项相符。使用原密钥还原候选库并重新登录，重复上述核对。用户钱包、累计充值和个人 Key 所有权也在两次操作前后核对。这次联合演练使用 `easyapi-recovery84:verified`，镜像 ID 及全站遗留失败见测试报告。[联合迁移夹具](../scripts/legacy_proxy_candidate_fixture.py) · [测试记录](test-report.md)

## 账号行内调度（阶段 0083）

沿用 SQLite `0069`。升级时直接读取账号已有的 `schedulable`。原账号管理文件的 `DataAccount` 没有这个字段，新导入账号采用原服务的默认值。需要保留停调状态时，可用源侧清单逐账号核对并设置。同一 EasyApi 实例的 SQLite 快照会保存开关、账号 UUID、当前代理绑定和调度事件。平台用户、余额和个人 Key 仍走各自的迁移流程。[固定版文件结构](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/handler/admin/account_data.go#L60) · [SQLite 账号字段](../migrations/0013_account_import.sql)

本次用阶段 0082 镜像导入 A、B 两个账号并备份，在同一独立卷用新镜像完成调度操作，再次备份。强停后重新启动，新版本读回 B 的停调状态。使用原密钥和独立目录，旧镜像还原操作前快照得到两者启用，旧镜像和新镜像分别还原操作后快照都得到 A 启用、B 停调。回退后由阶段 0082 提供服务，行内修改开关的 API 也随之回退。使用升级前快照会回退拍摄快照之后的其他写入，需按实际写入重新对账。[快照演练](../scripts/check-account-schedulable.cjs)

临时 PostgreSQL 16 执行固定版全部 332 个迁移。用迁入的管理员原密码和 TOTP 登录 Rust 候选库，导入固定 Go 处理器导出的账号文件。该账号起初启用。普通用户尝试切换得到 403，管理员可以启用和停调同一 UUID。切换前后再次导出，账号凭据、代理引用及其余原文件字段逐项相等。使用原密钥还原到独立目录并重新登录后，先读回停调状态，再次执行相同的切换与文件核对。[联合迁移夹具](../scripts/legacy_proxy_candidate_fixture.py)

## 代理到期与账号恢复（阶段 0082）

SQLite 从 `0068` 升级到 `0069`。既有账号保留当前代理 UUID，新字段中的首次回退来源和父账号初始为空，维度为 `global`。已有归档关系、代理凭据及导入回执沿用原数据。服务启动后立即处理已达期限且仍启用的代理，所以核对升级前后的绑定时，需将后台确实触发的改投单列。固定 Go 的 DataAccount 文件只记录当前代理引用。如果在旧系统已经改投，从该文件迁入的账号会指向导出时的当前代理，无法凭文件找回更早的来源或 Spark 父子关系。若需迁入这段旧系统运行状态，还需要从旧库单独核对和映射，本阶段只验收文件能表达的数据。已经在 EasyApi 中记录的回退来源和待发通知，可随 SQLite 快照及单独保管的原密钥恢复。[固定版账号文件字段](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/handler/admin/account_data.go#L60-L74) · [增量迁移](../migrations/0069_proxy_fallback.sql) · [后台和恢复事务](../src/accounts/proxy_fallback.rs)

用阶段 0081 镜像在独立卷中建立五条代理和六个账号，保存升级前快照。新版本启动时有四个账号改投，其中三个转至备用，一个转为直连。两个管理员页面恢复操作之后，剩余一个绑定备用的账号在下一次到期时转为直连，仍能切回最初来源。测试在调度表写入失败后强停容器，重启补发一个事件，再次重启数量稳定。[Docker 故障和恢复演练](../scripts/check-proxy-expiry.cjs)

还原时提供原密钥并使用新的目标目录。阶段 0081 镜像配升级前快照，验证原绑定；阶段 0082 镜像配升级后快照，验证直连、来源 UUID 与恢复操作。阶段 0081 镜像尝试还原 `0069` 快照时拒绝执行。回退点之后的账号改动及其他写入，需要在实际切换前单独对账。[快照恢复实现](../src/backup.rs)

联合迁移使用临时 PG16 执行固定上游全部 332 个建库迁移。候选库中，原管理员凭原密码和 TOTP 登录，导入固定 Go 处理器导出的代理文件和账号管理文件。逐字段核对 Go 来源账号、关联代理 UUID 和凭据等值。另以 Go 文件中账号的结构建立独立的到期样本，验证其改投、普通用户收到 403、管理员切回和重复切回的 400。用原密钥把候选快照还原到新目录，重新登录后重复整条流程。两次均核对了平台用户数、四类钱包余额、累计充值及个人 Key 所有权。源库、快照、候选库各用独立位置，全程使用合成数据。本轮重跑使用镜像 `easyapi-proxy82:local`，镜像 ID 见测试报告。[迁移夹具](../scripts/legacy_proxy_candidate_fixture.py) · [联合演练](../scripts/check-proxy-wire.py) · [测试报告](test-report.md)

## 代理质量报告（阶段 0081）

沿用 SQLite `0068`。已导入的代理沿用原 UUID，管理员第一次发起质量检测后，列表才有本次评分、等级和时间。新检测覆盖旧质量字段，普通连接测试只刷新连通性，并保留已有评分。完整逐目标结果随请求返回，SQLite 中保存列表所需摘要、最近时区和可选诊断编号。[观测存储](../src/proxies/latency.rs) · [报告字段](../src/proxies/quality.rs)

使用阶段 0080 镜像在临时卷播种 205 条合成代理，阶段 0081 镜像读取同一卷。在独立目录验证了旧镜像还原升级前快照，以及新旧两个镜像各自还原检测后的快照。强停再启动后逐项比较代理列表与检测后记录。回退到较早快照前需核对快照之后的其他写入；阶段 0080 可读新快照中的评分字段，质量检测接口自阶段 0081 起提供。[Docker 恢复演练](../scripts/check-proxy-quality.cjs)

临时 PG16 执行固定版 332 个迁移脚本后，迁入管理员用原密码和 TOTP 登录候选库，导入固定 Go 导出的代理和账号文件。普通用户检测代理收到 403。候选库及独立目录恢复后的服务分别通过原管理员质量检测，并核对失败项、78 分、B 级、列表评分和检测时间。相同演练还核对账号绑定、备用代理、旧用户钱包和个人 Key，均使用合成数据。[候选库联合演练](../scripts/legacy_proxy_candidate_fixture.py)

## 原代理文件和账号文件的后台探测（阶段 0080）

本阶段沿用 SQLite 迁移 `0068`。已有卷可用原密钥启动，旧代理保留 UUID 和观测值。只有发起新的文件导入才按对应入口的规则派发探测。账号及其代理引用、导入回执仍在同一事务提交。端点的网络凭据以密文持久化，等待执行的队列只携带 UUID 和新建端点的带密钥摘要。[代理导入](../src/proxies/repo.rs) · [账号导入](../src/accounts/import.rs)

用阶段 0079 镜像在临时卷中建立含两条代理的旧快照，再由 `easyapi-proxy80:local` 打开同一卷。桌面、手机各导入一个带代理绑定的账号。分别注入代理引用写入失败和外键延迟到提交时失败。后者在写完账号回执后才报错。两个入口均返回 503，解除故障后重提成功。强停时已提交的代理和账号文件回执仍可读取，在途探测可能没有结果。需要补测时可在原代理列表手动测试连接。[Docker 演练](../scripts/check-import-probes.cjs)

已在三个独立目录还原：阶段 0079 镜像读取旧快照，两个版本分别读取新快照。使用同一新快照的两个恢复实例都核对了代理 UUID、账号计数、观测及中断批次的回执。旧快照仅含升级前的两条代理，实际回退到较早快照前需先核对之后的新增账号和其他写入。[快照验收](../scripts/check-import-probes.cjs)

固定上游的 332 个迁移脚本已在临时 PG16 执行。用迁入管理员的原密码和 TOTP 登录候选库后，导入固定 Go 处理器导出的代理文件，两条代理都产生了预期的不可达观测。再导入账号文件，复用其中一条、绑定一个账号，重提得到同一回执。归档备用代理后，在候选库与独立目录恢复实例都核对了主代理 UUID、失败观测、账号 UUID、凭据、主备关系、用户钱包和个人 API Key。样本均为合成数据。[联合迁移入口](../scripts/check-proxy-wire.py) · [候选库对账](../scripts/legacy_proxy_candidate_fixture.py)

## 手动测试代理（阶段 0079，沿用 SQLite `0068`）

本阶段复用代理 UUID、凭据密文和 `proxy_latency` 观测表。手动测试更新当前端点的观测；用户、钱包、个人 Key 和上游账号的导入格式继续使用原契约。连接失败会清掉先前成功的耗时、出口 IP 和地理信息，保留内部最近一次已知时区及既有质量信息。响应与列表分别组装，内部缓存字段不随列表返回。 [实现](../src/proxies/latency.rs) · [数据契约](../tests/auth_http/proxy_test.rs)

本地先用阶段 0078 镜像导入含启用及停用代理的合成文件并备份，再在同一临时卷启动新版。手动测试后强停、重启，两条观测及 UUID 保持一致。用原密钥分别将升级前快照交给旧版，将测试后的快照交给新版和旧版，在三个独立目录恢复并重新登录核对。回退到 0078 后可读取测试后的观测，旧版缺少手动测试接口；若改用更早快照，恢复点之后的写入不在快照中。 [Docker 回退演练](../scripts/check-proxy-test.cjs)

临时 PG16 已应用固定上游 332 个迁移脚本。合成管理员以旧密码与原 TOTP 登录，普通用户调用手动测试被拒绝。导入原 Go 导出的账号及代理文件后，候选库和恢复实例均实测已知不可达端点，返回脱敏失败并更新相应 UUID 的列表状态。对账通过，包括上游账号绑定与凭据、归档备用代理、用户钱包和个人 Key。候选服务与最终镜像内的 `easyapi` 可执行文件 SHA-256 相同。 [联合演练](../scripts/legacy_proxy_candidate_fixture.py)

## 代理快捷添加（阶段 0078，SQLite `0067 → 0068`）

固定版批量接口能够保存未知协议和 PostgreSQL 有符号 32 位端口。新版迁移因此重建代理表，以兼容这些历史值。单条创建、页面输入和文件导入各自沿用原校验。升级复制代理 UUID、归档标记、凭据密文、主备关系、账号绑定、导入引用和延迟观测，并保留原创建回执。旧代理首次参与同地址判重时，用原密钥解密凭据并补上带密钥的等值查询摘要。SQLite 可用部分索引定位地址与摘要；升级无需批量解密旧凭据。 [迁移 SQL](../migrations/0068_batch_proxies.sql) · [升级用例](../tests/session_upgrade.rs)

批量 API 在开始写入前拒绝 JSON 类型错误。单条创建失败计入跳过，判重异常则中止并保留此前已提交的条目。原批量响应仅返回计数；发生中止时，重新载入列表可核对已写入的代理。回退需使用升级前快照和对应密钥在独立目录启动旧镜像，先核对快照之后的新写入。 [接口用例](../tests/auth_http/proxy_batch_create.rs)

本地 Docker 在 `easyapi-proxy77:local` 建立含停用代理的升级前快照，新版启动同一卷后通过原页面添加两条代理。强停再启动，使用新快照和原密钥在独立目录恢复全部三条原 UUID，再次提交时全部跳过。用旧镜像恢复升级前快照只看到原停用项。专项升级测试另覆盖环形主备关系、已归档代理与账号、延迟和回执；外键检查没有发现无效引用。 [恢复演练](../scripts/check-proxy-batch.cjs) · [SQLite 升级测试](../tests/session_upgrade.rs)

联合迁移使用执行过固定上游 332 个迁移脚本的临时 PG16 和合成用户。使用迁入管理员的原密码与 TOTP 登录，导入固定 Go 导出的代理和账号文件，再用快捷添加提交一个相同凭据但协议不同的端点及一个新端点。结果为新增 1、跳过 1。立即再提交及独立目录恢复后重提都为新增 0、跳过 2。复核原账号绑定、备用代理 UUID、钱包和个人 Key 后，联合演练通过。全程使用本地测试库和临时卷。 [候选库对账脚本](../scripts/legacy_proxy_candidate_fixture.py) · [联合演练入口](../scripts/check-proxy-wire.py)

## 标准创建、回执与延迟观测（阶段 0077，SQLite `0066 → 0067`）

新增创建回执表和延迟观测表。升级前已有的用户、钱包、个人 Key、上游账号、代理 UUID、主备关系和归档时间沿用原记录。旧代理的延迟起初为空。代理网络身份发生变化或代理归档时，触发器清除对应观测。后台探测返回后，数据库只接受 UUID 仍可见且网络身份与探测时一致的结果。[迁移脚本](../migrations/0067_proxy_creation.sql)

显式创建允许同端点多条记录。新建代理和其导入引用在同一事务落库。有幂等键时，事务还写入回执。请求摘要使用密钥保护，回执对密码脱敏后加密，另行保管原签名密钥才能恢复。有效期内重试已归档代理的创建请求仍返回原 UUID。用户的离线迁移和账号管理文件导入继续使用各自的入口。[创建契约](../tests/auth_http/proxy_create.rs)

本地用阶段 0076 的镜像生成含既有代理的升级前快照，再用新版本打开原卷。新建、设置备用、强停重启后，从升级后快照在新目录恢复，复核 UUID、凭据、备用引用、延迟和回执。回退演练用原密钥、`easyapi-proxy76:local` 和升级前快照另目录恢复。回退到较早快照会丢失其后的创建和其他新写入，实际切换前需先冻结写入并对账。[Docker 演练](../scripts/check-proxy-create.cjs)

联合演练从固定版 PostgreSQL 的 332 条迁移建立合成源库。迁入的管理员用旧密码和 MFA 登录，将 Go 导出的代理文件和账号管理文件依次导入同一候选库，再以原主代理为备用新建一条代理。另目录恢复后，重新登录并用原创建键重放，核对返回 UUID 和掩码、详情中凭据、原账号的代理引用、已归档备用记录、用户数、五项钱包值和个人 Key 归属。复现命令为 `python3 scripts/check-proxy-wire.py "$UPSTREAM" --migrated-candidate`，脚本先编译匹配当前迁移链的本机服务及迁移 CLI。首次复跑使用了旧 CLI，预检因迁移链不符而拒绝，未放宽校验。[候选库核对](../scripts/legacy_proxy_candidate_fixture.py) · [运行入口](../scripts/check-proxy-wire.py)

## 代理软删除（阶段 0076，SQLite `0065 → 0066`）

升级在代理表新增可空的 `deleted_at` 和两个只读视图。原行初始都可见，启用、停用状态保持原值。存量 UUID、加密凭据、导入别名、主备关系和账号绑定均沿用原记录，无需重新导入。[迁移脚本](../migrations/0066_proxy_archive.sql)

删除只归档所选 UUID。直接绑定任一未归档账号时会拒绝；已归档账号和其他代理上的备用引用保留。归档记录退出列表、选择器、详情、统计和代理备份。导出的主代理仍可带 `fallback_mode=proxy`，其备用已归档时旧文件没有对应的备用名称。单靠该文件不能还原这段历史关系。重新导入相同端点可创建新 UUID，历史绑定仍指向旧 UUID；当只剩一个当前端点匹配时，新账号可通过原端点键绑定它。重放已成功的账号导入回执保持原结果。[账号及代理契约](../tests/auth_http/proxy_delete.rs)

已用 `0066` 候选重跑合成平台用户迁移，固定 PostgreSQL 16 来源的密码、MFA、归档身份、钱包和个人 Key 经重启及新目录恢复后对账通过。原 Go 账号文件和代理文件则通过两个独立的 Rust Docker 卷往返验证。[本阶段测试记录](test-report.md)

**两条迁移路径在同一候选库的对账。** 用旧 PG 管理员的原密码与 MFA 登录，先导入原 Go 代理管理导出的主备代理，再导入原 Go 账号管理导出的 API Key 类型上游账号。回执为创建两个代理、随后创建一个账号并复用一个代理；重跑账号包回执保持一致。主代理因直接绑定而拒绝删除，备用代理可归档。备份恢复到新目录后，旧会话失效，重新登录的旧管理员可按原 UUID 找到上游账号，凭据、代理键、并发、优先级与 Go 文件相符。平台用户总数及指定旧用户的五项钱包值与导入前相同，个人 Key 归属与权限也独立通过核对。源用户由只读 PG 数据生成，两份文件由固定 Go 的原处理器在合成内存存储上实际导出。[联合演练](../scripts/legacy_proxy_candidate_fixture.py)

回退前冻结写入，用当前镜像备份现库并单独保管匹配密钥。用 `0065` 镜像和原密钥把升级前备份恢复到新目录，核对原代理清单、凭据、主备及账号关系。实测旧镜像的恢复命令拒绝较新的快照，未生成目标数据库。恢复升级前的快照需要另行核对快照之后的写入。演练使用合成数据。[升级与回退脚本](../scripts/check-proxy-delete.cjs)

## 代理单条统计（阶段 0075，沿用 `0065`）

统计读取代理 UUID 下未归档账号的当前状态，历史用量不含可验证的代理归属，三个请求指标继续返回 `null`。从 0074 升级无需回填或重导；恢复副本应按代理的 UUID 分别对账。回到相同数据库版本的 0074 程序会失去统计接口。从更早的 `0064` 版本升级或向其回退，按下节的备份步骤执行。

## 代理编辑与账号绑定（阶段 0074，SQLite `0064 → 0065`）

升级前暂停写入，用原程序执行一致备份并单独保管对应密钥。新版本在同一事务内重建代理和引用表，保留代理 UUID、加密凭据、备用代理关系及账号绑定，允许不同 UUID 使用相同的协议、地址、端口和凭据。首次升级创建空的调度通知表。升级契约覆盖循环备用关系及归档账号，外键在迁移期间保持启用。[迁移脚本](../migrations/0065_proxy_edit.sql) · [升级测试](../tests/session_upgrade.rs)

旧代理包、账号包的字段保持兼容。旧文件用端点字段生成的键无法区分完全相同的端点。目标库已有多个匹配时，该代理或账号行会报告冲突；有唯一归属的自定义引用仍可绑定。空库导入时，相同端点可能被复用。要精确保留重复端点的两个 UUID 和各自关联，请使用 SQLite 一致备份与配套密钥恢复，逐项核对 UUID 和绑定。[导入契约](../tests/auth_http/proxy_edit.rs)

Docker 演练用 `0064` 实例导入主备代理和一个账号，备份并停机后，以 `0065` 镜像接管同一卷。桌面与手机编辑后，把两个 UUID 调为相同端点，再导入两个账号，唯一别名成功，歧义键失败。强停重启并从编辑后的备份恢复，两个 UUID、凭据及各自关联均通过对账。

同一数据库版本另跑了平台用户与账号文件两条迁移。Docker PostgreSQL 16 应用固定上游 332 条迁移后，以只读账号预检并从合成旧库构建 SQLite 候选；核对旧密码与 MFA、精确钱包和个人 Key 归属，并在新目录恢复后核对桌面和手机创建的两笔开户流水。原 Go 代理管理导入、导出以及账号文件导出，均与最终 Rust 镜像完成互读和重启对账。[平台用户演练](../scripts/smoke-legacy-users.py) · [账号与代理互读演练](../scripts/check-proxy-wire.py)

回退演练在新目录使用 **备份对应版本的恢复命令和原密钥**。首次用新程序恢复旧备份时，迁移版本校验拒绝了该操作。改用旧镜像恢复升级前备份后，原管理员可重新登录，原代理配置和账号关联均可读。恢复升级前快照会丢失快照之后的写入；实际回退前应冻结写入、另存当前备份并核对新增记录。[Docker 演练](../scripts/check-proxy-edit.cjs)

## 代理管理页的独立备份（阶段 0073，数据库仍为 `0064`）

来源为固定版的 `backend/internal/handler/admin/proxy_data.go`。文件含 UTC 秒级导出时间、代理数组、空账号数组，可直接交给原「代理管理 → 导入」。勾选时仅导出指定代理；按筛选导出时跨页读取并保留排序。状态、到期时间、预警天数、备用策略及范围内的备用代理名称均沿用原字段。授权导出的文件含可用凭据，应按凭据保管。

恢复关联时，旧格式只携带备用代理名称。勾选主代理及其备用代理，导出器会将范围内无环的备用依赖排在引用者之前。**按筛选导出**保持列表排序，旧导入器按文件顺序处理，向后引用可能降级。同名目标、循环或漏选备用代理的文件无法保证重建关系。恢复时核对回执中的逐行错误、代理数量和实际备用关系。

已验证两个文件入口。用上游 Go 的代理管理处理器读取 Rust 文件并重新导出，新实例可导入，重复导入复用两条；再用上游账号管理导出的一条合成账号从原账号弹窗导入，复用同一代理，重启后按凭据和关联字段对账通过。Go 侧运行固定版本的原处理器，存储和测速使用测试替身。两种文件均在本地内存管道传递。

平台用户仍走独立的只读旧库迁移流程。本次用固定版 332 条 DDL 建立临时 PostgreSQL 16 源库，重新构建并恢复 SQLite 候选库；旧身份、旧密码和 MFA、钱包、个人 Key 归属均通过演练。两名归档用户恢复后仍能用各自的原密码和二次认证登录。原桌面／手机页面创建的两名新用户在快照恢复后各保留一笔开户入账，原用户余额未变。[演练证据](test-report.md)

本阶段无 SQL 迁移、回填或旧库写入。切回上一镜像即可撤回新增导出接口和验证弹窗；在目标库已经导入的记录会保留。需要撤销目标库导入时，使用导入前的备份恢复，并核对备份后发生的其他写入。

## 账号及备用代理选择器（阶段 0072，仍为 `0064`）

- 无数据库升级或数据回填，也不需要重导平台用户或账号管理 JSON。选择器读取既有代理 ID 和启用状态；需要计数时按该 ID 统计直接关联且未归档的上游账号，不按同名代理推断关系。
- 到期时间与启用状态是两个字段：不因读取候选列表而停用代理、刷新期限或改绑账号。未生成延迟或质量检测结果时不伪造字段。本次没有迁移旧 Redis 探测缓存或读取生产数据。
- 回退到 0071 程序不涉及降库，原代理和引用数据保留；两个表单会再次缺少候选接口。账号和代理备份的显式导出授权与普通面板读取分别验收。

## 账号 JSON 导入后的代理关联核对（阶段 0071，无数据库升级）

- 无须重导或回填，不改变原账号包、代理包、平台用户或个人 Key。新接口只读已有的 `upstream_accounts.proxy_id` 和相应账号的加密备注。关联缺少配套账号数据时返回 503，不返回误导性的空摘要。没有关联的合法 UUID 则与原版一致，返回空列表。
- 回退到上一版只会使代理页点开账号数后无法读取弹窗内容，不需要降库或恢复快照。迁入环境应保留数据库与其配套的外置密钥；不要从账号名称或代理名称重建关联。

## 订阅进度与摘要（阶段 0070，无数据库升级）

- 沿用 `0064` 的订阅、分组、窗口、重置卡及待激活记录；没有新增表、改写旧行或改变用户／账号导入格式。已在该版本的实例无需重新导入。受旧站策略限制或来源未核实的候选仍按各接口的读策略拒绝服务，不推定为零用量或空卡账本。
- 对账时区分两个读数：跨日后，列表或摘要可以显示零，但原始进度仍显示窗口中已消耗的额度、倒计时为零；这不是数据丢失。归档分组的本人有效订阅仍计入摘要，但不会显示在进度列表中。不要用任何一项展示值覆盖原记录。
- 用固定上游 332 条迁移生成的合成 PG16 旧库构建候选。逐用户核对有效项、分组、周额度、秒级截止及精确日用量；管理员单条另核对已到期和已撤销项。用卡两次后在新目录恢复，重新登录及管理员二次认证，日用量仍与来源一致、可用卡恰好少两张。[对账夹具](../scripts/legacy_admin_subscription_fixture.py)只读来源，不把登录凭据写入报告。
- 回退到 0069 程序将失去这三个端点，无须降库或恢复旧快照。保留当前数据库和外置密钥。合成候选验证不构成生产切换批准。

## 已有订阅批量操作（阶段 0069，数据库 `0063 → 0064`）

- [迁移脚本](../migrations/0064_admin_bulk_action.sql)新增请求表、逐项结果与来源清单；不改用户、账号 JSON、已有期限、用量或卡账本。从 `0063` 就地升级不会补造旧回执。既有旧站候选没有同源清单时，不开放这条批量写接口；在新目录从同一旧站快照重新预检、对账、构建候选，不能覆盖已产生新权益的实例。
- 导入固定命名空间 `admin.subscriptions.bulk-action` 的未过期记录。只留确认键摘要、请求指纹、有效期和可核验的公共结果。只重放已成功保存、行数和计数相符、ID 可核对的回执；处理中、截断或错误文案不可安全投影时保留占位，原键请求拒绝执行。过期记录不导入。可在 `admin_bulk_action_replay_audit` 对比记录数和可重放数，两者不必相等。
- 本次合成 PG16 样本有四条：预检、构建和重复构建均得到 3 条未过期、其中 1 条可重放；第 4 条已过期。重新提交成功旧键时没有再次延期，已保留的未知项拒绝执行；候选 SQLite 中没有测试私密标记。另向一条真实迁后订阅和一个不存在的 ID 提交同一新批次，强停和恢复后核对订阅只延长两天、待项同步顺延、旧卡和余额外的订阅窗口不变。该项不验证生产并发量或真实用户数据。
- 回退前暂停写入，用当前程序做一致备份并单独保管密钥；按订阅 ID 在新目录核对截止时间、窗口、撤销状态、卡数、待项阻塞关系及已提交回执。不可通过降库或覆盖写入前快照丢弃已发权益或成功回执；旧版不能识别新回执时保留写入冻结，完成对账后再决定切换。

## 管理员批量分配订阅（阶段 0068，数据库仍为 `0063`）

- 未改用户或账号导入格式、SQLite 表结构和导入器。导入旧权益不会触发批量分配。只有管理员主动提交时才逐条写入；新待项来源为 `admin_bulk_assignment`、无来源 ID，保留分配人、阻塞项和激活时间，不发重置卡。
- 批量不是一个事务，也没有幂等回执。响应中直接开通的订阅以 `id` 标识；已排队和失败的用户只在状态或错误里出现。若中途断连或停机，前面已提交的项仍可能生效。先按用户和平台核对订阅及待项，再决定是否补发。不要通过重新导入或重发原批来重建历史。
- 回退前停止新写入、备份当前 SQLite 并单独保管匹配的密钥。在新目录验证旧程序能读取最新有效期、待项来源、阻塞关系和卡数后再切换。回到旧程序会失去新接入的批量 HTTP 入口，不应以写入前的快照覆盖已发放的权益。恢复演练的实测结果见[测试记录](test-report.md)。
- [PG16 合成旧库演练](../scripts/legacy_admin_assign_fixture.py)：在迁入的禁用用户已有单条分配及待项时，对另一平台发送同一用户三次，依次开通、排队、报告冲突。强停重启及恢复到新目录后，实际只新增一条订阅和一条批量待项，期限与阻塞关系均匹配。原平台待项、此前核对的窗口和卡摘要未变，用户仍禁用；恢复目录拒绝旧管理员令牌，使用原双因素重新登录后复核通过。

## 管理员单条分配订阅（阶段 0067，数据库 `0063`）

- 默认组、支付履约和管理员手工分配不是同一种来源。本次不修改导入器，不为已有用户重跑分配；直接开通只写订阅，排队写 `source_type=admin_assignment`、空 `source_id`、实际管理员、被阻塞订阅和预计开通时间。两种操作均不发卡。只有已确认订阅及待项来源的候选或原生库才允许写入。
- 同组旧期限若已到期，沿用原订阅 ID、原分配人和卡记录，重开用量窗口、追加备注。新建的订阅与待项才记录本次分配人。管理员禁用用户的登录状态不会因分配操作被更改。普通管理员会话的直接开通响应保留原订阅字段大小写；嵌套的 `User`、`AssignedByUser`、`Group` 只返回显式公开字段，不复制原 Go 对象的密码哈希或内部配置。没有验收受限管理 Key；HTTP 请求绑定错误不逐字复制 Go 解析器文字。
- 接口不去重：第一次可能直接开通，重发可能变成新待项。结果不明时先按用户核对两个列表。回退前停写，在独立目录恢复写入后的快照和对应密钥，按订阅 ID、期限、分配人、待项阻塞关系及卡数对账；不要覆盖新权益，也不要重新提交分配来补历史。
- [合成旧库对账](../scripts/legacy_admin_assign_fixture.py)：迁入的禁用用户在独立副本上开通 13 天，同组再次分配只新增一个待项，未延长首个期限。实际 `blocked_by`、预计开通时间、原分配人和卡数在强停、新目录恢复、重新登录后保持一致。迁入用户仍被标记为禁用，原订阅的日/周/月窗口和卡摘要未变。没有访问生产数据库。

## 管理员单条通用额度重置（阶段 0066，无新增迁移）

- 该接口只更新 `user_subscriptions` 已有的日、周、月用量与窗口字段，不新增表、不改变旧用户、Key、订阅期限、重置卡或待激活记录，因此从 `0063` 升级无需新的数据库脚本。
- 旧库导入不创建重置回执：固定版该接口没有幂等键，迁入实例沿用已核对的订阅与窗口快照。已撤销订阅不开放写入；过期但未撤销的订阅可按原服务读取并重置。
- **合成 PG16 → SQLite 实测：** 在固定上游 332 条迁移生成的旧库上只读导入，在 SQLite 恢复副本中验证：非零旧日用量可重置，空选和撤销项均被拒且无写入。选择日/月后，日窗口在站点当天零点、月窗口在操作时刻，未选的周窗口与周用量、期限和卡摘要保持原值。`SIGKILL` 后原实例仍读到写后状态；备份恢复至新目录后，旧令牌被拒，通过原管理员双因素登录后再次核对一致。见[恢复脚本](../scripts/legacy_admin_quota_fixture.py)及[测试记录](test-report.md)。没有使用生产数据。
- 回退前停止写入，并用当前程序备份**包含最新重置及后续消费**的库，分开保管匹配的密钥。本阶段与上一阶段同为 `0063`；在新目录验证旧程序读取快照，核对三项用量、窗口起点、期限和卡数后再决定切回。不要用重置前的快照覆盖运行库，也不要重发请求来重建历史窗口；即便附请求键，这条接口也不会去重。

## 管理员单条调整订阅期限（阶段 0065，数据库 `0063`）

- [0063 迁移](../migrations/0063_admin_extend.sql)创建请求回执、到期索引和来源清单，不重写历史期限。仅升级旧候选不会补造对账证据，不能开放这项写操作；平台用户、个人 Key 和上游账号 JSON 仍各走原有路径。
- 在同一 PostgreSQL 只读快照取 `admin.subscriptions.extend` 范围内的未过期键，按原 `:id` 路由模板、管理员、规范化订阅 UUID 和天数匹配请求。`admin_extend_replay_audit.records` 为迁入键数，`replayable` 为可返回历史结果的键数。过期键不迁入。损坏、处理中、归属不符或无法核验的历史结果保留键到原有效期；同参返回 503，异参返回 409，两者均不再执行延期。
- 仅迁入通过格式校验的订阅字段。若历史回执含用户、分组或分配人对象，只有与候选中独立生成的公开字段摘要一致时才可重放；资料变更可能使一份原本成功的回执不可重放，不用今天的资料替换昨天的回执。检查预检报告的两个计数之差后再决定切换。
- **合成 PG16 → SQLite 对账：** 空库为 `records=0, replayable=0`；有历史记录时，[预检、构建及重建](../scripts/legacy_candidate_fixture.py)均为 `records=5, replayable=1`。成功回执保留原截止时间 `2031-01-03T07:08:09Z`，四个无法核实的请求均未修改期限，同键异参返回 409。随后在独立副本上从原页面调整有效订阅，再通过 API 为已到期订阅续期。`SIGKILL` 重启及新目录恢复后，两笔带键调整均返回已保存的结果，未二次调整；旧会话不能用于恢复库，原用户重新登录后可核对期限、卡数和用量。见[恢复脚本](../scripts/legacy_admin_extend_fixture.py)和[测试记录](test-report.md)。
- 回退前停写并保留变更后的快照与匹配的签名密钥。按订阅 ID 核对期限、状态、同平台待项及请求回执；恢复旧版程序时用版本匹配的快照在新目录验证，不以更早的快照覆盖其后已生效的调整，不能双写。

## 管理员发放重置卡（阶段 0064，数据库 `0062`）

- [0062 迁移](../migrations/0062_admin_issue.sql)不创建或变更任何卡；它建立发卡请求、逐项结果和旧站来源核对表。原生安装可使用原弹窗；已导入旧站的实例仅升级表结构不开放发卡。平台用户和账号管理 JSON 的导入方式不变。
- 构建新候选时，从与卡账本相同的 PostgreSQL 只读快照，核对 `admin.subscriptions.issue_reset_cards` 范围内未过期的键。`admin_issue_replay_audit.records` 是保留的键数，`replayable` 是可安全重放的回执数。处理中或损坏的旧确认保留键并拒绝重试，同键异参冲突；同一键在「直接重置周限额」的历史不代替发卡记录。只迁允许的结果字段，不复制任意旧错误文字。
- 单条确认的卡按来源、目标和序号去重，记录原卡主、组、发放人、批次和 UTC 到期时间。回退前停写，保存**发卡后的**数据库及匹配密钥，逐张核对新增、消费、过期及撤销状态。旧版本配其匹配快照恢复到独立目录；不能只恢复较旧快照继续发卡，也不要双写。未实现的受限管理 Key、可配置强制请求键及全局操作审计不在本次验收内。
- **合成旧库的恢复结果：** 预检、构建及重建分别核对到 3 个有效确认键、其中 1 个可重放（空库为 0/0）。重试旧成功确认返回历史实发 7 张的回执，卡账本不变；处理中、合计损坏的旧确认均未重新执行，异参复用键返回冲突。随后用原界面实发的 5 张卡在恢复后属于原用户、分组和订阅，发放人正确，两个批次分别为 2 张／7 天、3 张／17 天；每张旧卡所有字段与写入前相同。见[恢复验证脚本](../scripts/legacy_admin_issue_fixture.py)和[测试记录](test-report.md)。

## 管理员直接重置周限额（阶段 0063，数据库 `0061`）

- [SQLite 迁移](../migrations/0061_admin_weekly.sql)新增请求、逐行结果和来源核对表。升级不清零任何用量，不重开旧窗口，不消耗卡，也不为旧候选补造来源记录。原生安装沿用现有数据；平台用户的旧库导入与账号管理 JSON 仍是两个独立入口。
- [只读导入器](../src/bin/easyapi-users/weekly_replays.rs)从同一 PG 快照读取 `admin.subscriptions.reset_weekly` 范围内未过期的确认记录；候选报告列出 `admin_weekly_replay_audit.records`（保留的键）和 `replayable`（其中有可用回执的键）。保留摘要与原到期时间，仅复制经核验的结果字段。处理中、损坏或不能安全表达的回执，仍保留键，匹配重试时返回 503，不再重置；不同请求复用键返回 409。能安全重放的历史确认也不会写入新的额度窗口。
- 原页面 JWT 管理员确认可使用请求键，每条新窗口与该项回执在同一 SQLite 事务提交。与旧服务默认兼容，未带请求键的独立调用可执行，但不能保证自动重试不重复；未验收上游可配置的强制请求键模式或受限管理 Key。该接口不代替通用重置及批量作业接口。
- 旧候选若缺少同源清单，本接口返回 503。先停写并保留数据库、匹配密钥和运行后快照；从原来源构建**独立候选**后对账，或将旧版本与匹配快照及密钥恢复到另一个目录。按订阅核对新增周窗口和期间用量，不能用较旧的候选覆盖运行后数据，也不要双写。见[本阶段测试记录](test-report.md)。
- **本地 PG16 → SQLite 对账通过：** [候选核对](../scripts/legacy_candidate_fixture.py)中，空库为 0 个键、0 个可重放；有旧数据的预检、构建及重建均为 3 个键、1 个可重放。重试成功的旧请求返回原时间 `2020-01-01T01:02:03.123456Z`；处理中和损坏键均拒绝执行，改参数复用旧键返回冲突，三种情况都未改变原订阅。随后在独立副本上按原界面确认新的单条及混合批次；强停、新目录恢复及重新登录后，两张原卡、日／月用量与期限仍一致，新周窗口与最后一次成功回执时间相符。仅使用合成数据，见 `.cache/weekly63-pg-layout.log`。

## 管理员撤销／恢复单条订阅（阶段 0062，数据库 `0060`）

- [0060 迁移](../migrations/0060_subscription_admin_events.sql)只创建本地撤销／恢复事件表和索引，不修改任何旧记录，不推测历史操作人。平台用户仍走旧库只读迁移，上游账号仍走原账号管理 JSON；两者没有合并。缺少同源待项或发卡清单的候选不开放这两项写操作。
- 撤销保留原订阅、精确用量、卡和指派关系，同一事务重算该用户同平台待项。最后一项阻塞消失时，待项可以在下一次后台扫描开通，不在撤销请求中直接发放。恢复会保存原撤销时间到本地事件，清除订阅上的软删除标记；截止时间不变，已经到期的 `active` 恢复为 `expired`。冲突、分组已归档或事件无法写入时整笔不生效。这里比旧服务先软删再刷新缓存和待项的失败路径更严格，避免客户端看到错误、数据却已经撤销。
- 回退前停止新服务、保存运行后快照，按订阅 ID 核对撤销／恢复事件、待项的新期限及后台可能已发放的卡。旧版须配匹配快照和密钥恢复到独立目录；不能直接以停写前的旧库覆盖新发生的权益，也不能让两个实例同时受理写操作。本地事件不代替全站管理审计。
- **本地演练结果：** 在 PG16 迁入的隔离副本中完成七次单条操作，顺序和操作人一致，十二张卡操作前后逐行相同。已撤销且已到期的旧订阅恢复为 `expired`，保持原指派和截止时间，原撤销时间在本地恢复事件中精确到微秒。强停重启与新目录恢复后均核对通过；没有操作生产库。见[测试记录](test-report.md)。

## 管理员订阅查询（阶段 0061，无新 SQL 迁移）

- 沿用 `0059` 数据库、原用户迁移工具以及独立的账号管理 JSON 格式。查询不改订阅、卡和授权，不补造缺失的历史；迁入库须有同一来源的待项及已发卡核验记录。用户端订阅开关不能代替管理员权限或来源检查。
- 对账时按订阅 ID 比较原所有人、分组、指派人、期限、备注和软删除时间。列表以 `revoked` 展示已撤销行，卡数来自与该订阅、用户、分组同时匹配的真实卡；不再可见的关联对象只保留外键。详情接口对已撤销行返回 404，这并不代表迁丢了数据。列表会按当前时间显示过期和用量窗口，详情保留数据库值。
- 本次没有数据回填或降级 SQL。演练仍只启动备份副本，保留独立密钥和原快照；开始服务会触发上一阶段的后台到期处理，不能将启动后的全部变化归于查询，也不要以重跑导入覆盖运行后的记录。
- 本地 PG16 合成源的三条订阅（当前、过期、撤销各一条）和九张卡已逐项核对。备份恢复后再次核对原 ID、指派、备注、期限和微秒级撤销时间，恢复副本拒绝旧会话。此结果覆盖这组样本，不是生产全量对账。见[测试记录](test-report.md)。

## 自然到期（阶段 0060，数据库 `0059`）

- **升级与启动分开处理。** [0059 迁移](../migrations/0059_subscription_expiry_scan.sql)只建索引和资格视图，不改旧期限、待项、卡或入库格式。**启动新服务不是只读演练**：首次扫描立即运行；已有同源待项及发卡证据的候选，即使用户端订阅开关关闭，也可能标记活跃订阅过期、改约、开通新期限及发卡。旧统计清单描述导入时的快照，不能当作运行后的实时计数。
- **哪些数据会被写入。** 原生库或同源已验证候选：非归档 `active` 的期限到达即改为 `expired`，不改原截止时间；已到时间或没有预计时间的 `PENDING` 才参与发放。未证明旧站待项与卡同源时不扫描其历史；例外仅限本机创建审计留下的、能精确匹配来源和分组的零卡默认待项。原用户记录与上游账号 JSON 的导入方式没有变化。
- **演练与回退。** 先保留冻结的候选库及独立签名密钥，再将副本交给新服务。检查待项的状态、预计时间、阻塞订阅 ID、实际生效的期限以及卡的来源和序号。自动发放记录 `scheduled` 和空的放弃名单；没有必要人为确认。回退先停新服务，保留运行后副本用于对账；不要用旧二进制覆盖新库。使用旧版匹配的备份及密钥恢复到新目录，先核对期间发生的权益变化，再决定切换；勿让新旧服务同时承担真实权益发放。

## 本人主动激活待项（阶段 0059，数据库仍为 `0058`）

本次没有新的导入格式或 SQL 迁移。启动、升级、查看页面均不因这个新接口而激活历史待项。旧站候选须有同来源的站点配置、待项及已发卡清单；缺少证据的站点不按“零张历史卡”补发。此操作不消耗重置卡，不要求 `0058` 的用卡确认键清单。普通用户仍受旧站订阅和后台模式开关约束。

`activate-now` 成功的写入是一笔事务：结束本人同平台的有效阻塞项；开通或重开目标期限；按 `(来源类型, 来源 ID, 目标订阅 ID, 序号)` 补足缺卡；最后标记待项 `ACTIVATED/immediate`。以前已经用掉或撤销的卡也占用序号。保留原来的预计激活时间及阻塞订阅指针作历史参照，实际放弃的订阅另记。目标组失效时仅记录失败原因，将重试时间延后五分钟，不改变权益；其他写入失败不应有部分结果。

**对账及回退：** 源清单描述迁入时点，不随迁后确认改写。冻结新写入后，按待项 ID 核对实际放弃记录、开通后的期限和窗口、卡的来源及序号。在考虑恢复旧快照前先核对迁后有效变更，否则会重新开放已放弃的订阅，或丢掉新发的卡。以一致整库快照及配套密钥演练恢复；不能用旧 PG 和新 SQLite 同时承接确认。平台用户与账号管理 JSON 的两条迁移路径均未更改。

## 使用订阅重置卡的确认记录（`0058`）

只迁移 `user.subscriptions.consume_reset_card` 在只读 PG 事务开始时尚未到期的键。`reset_replay_audit.records` 是有效键数，`replayable` 是其中可还原成功结果的数量，两者的差值是**已保留、不可重新执行**的键。它们不是卡数。其他接口的回执（可能含凭据）和已到期键不迁入，报告不列出请求键或响应正文。

成功回执按字段读取历史订阅、用量、卡数、到期批次和窗口时间；核对方法、路由、用户、订阅组成的指纹及候选库中订阅与用户／组的对应关系。回放历史结果，不用当前卡数重算。可选的嵌套用户、组资料及非白名单字段不从旧回执搬入。未完成、失败、过长（超过 64 KiB）、截断或无法验证的回执只保留键摘要、指纹与**原到期时间**：相同请求返回 503，不再扣卡；不同用户或订阅重用键返回 409。这是离线重建时的保守处理，不模拟旧站进行中的锁和失败退避。

**本地对账样例：** 源有 6 条合成请求记录，排除 1 条过期和 1 条其他接口记录，`records=4`、`replayable=1`。另 3 条分别为处理中、成功但截断、成功但订阅指纹不匹配。两次独立构建都得到相同结果，没有把响应中的合成隐私标记带入 SQLite。独立启用订阅的候选库中又从原页完成 2 次确认，重启及备份恢复后可分别取回当时结果（剩余 1 张、0 张），最终余量仍为 0。同步保留原 9 张卡的迁入基线，不能用操作后的数量反推源快照。

**升级与回退：** [0058](../migrations/0058_reset_card_replays.sql) 不补造历史。已有 `0057` 候选可继续读取以前核实的列表，但用卡返回 503，直到从冻结的同一旧源重建候选并核对发卡及回执两份清单。新生成的成功回执默认保留 24 小时；不覆盖旧实例自定义的幂等配置。不能让新旧站同时用卡。回退前冻结新写入并清点迁后卡状态、周窗口和成功回执，再恢复兼容版本的整库快照及密钥。仅恢复旧账本会让已经使用的卡重新可用。

## 订阅已发卡账本（`0057`）

`check-history` 和 `build-candidate` 从同一只读 PG 快照取 `subscription_reset_cards`，核对固定版 16 列的类型和可空性，逐行保留卡 ID、订阅、用户、组、原始状态、发卡和用卡人、来源、批次、批内序号及五个微秒时间戳。迁入前允许历史订阅已归档；拒绝订阅与用户或组不匹配、同批混用来源或订阅、序号冲突。一个来源可以分多批，非连续序号不补齐。敏感行只经有界加密暂存和未发布事务；迁移报告不输出持卡人或业务来源编号。

`reset_card_audit.records = available + consumed + expired + revoked` 是**原始状态**对账；`batches` 是原批次数。它不等于 `pending_subscription_audit.reset_card_count`（约定数量），也不等于原页面的当前可用数（已过有效期的 `available` 显示为过期）。待项和发卡分别有同源清单；缺少一份不能解释成历史为零。

**本地结果：** 两个持卡人、四批八张卡在两次独立构建及一次备份恢复后均与 PG16 源记录逐字段一致。测试中的约定卡数为 5，迁入实卡数仍为 8。无补发、无扣卡，详情见[测试记录](test-report.md)。

**升级与回退：** [0057 迁移](../migrations/0057_subscription_reset_cards.sql)只建结构，不读取旧源，不补发卡，不运行订阅写操作。旧 SQLite 仅升级时可以保留已证实的待项，但已发卡未经核对时，启用的订阅列表返回 503。需恢复历史时冻结旧源，构建新目录，核对数量和归属后演练恢复；不能把新候选直接覆盖已承接写入的数据库。回退使用升级前一致快照与配套密钥，先清点迁后写入，不原地降级。账号管理 JSON 不经此流程。

## 旧站订阅发放与待激活记录（`0056`）

`check-history` 在未发布的临时库完成校验；`build-candidate` 从同一只读 PG 快照构建独立目录。两者核对固定版 `pending_subscriptions` 的 22 列，逐行回读：原 UUID、来源、用户、目标组、阻塞及激活订阅、放弃订阅的有序数组、指派人、备注、错误、各时间戳和重置卡约定均保留。时间存为微秒；SQL NULL 与空数组有别。不会按现有组的平台、订阅状态或当前时间改写历史。

`pending_subscription_audit` 的 `records` 应等于 `pending + activated + cancelled`；`reset_card_count` 是上述所有记录的约定卡数总和，不能用它核对已发放的卡。阻塞订阅和放弃的每个订阅必须属于记录所指用户；已激活链接还必须属于目标组。关联错误、重复非空来源、重复同用户同平台待项、无法识别的结构、单行超过 1 MiB 或计数不符均拒绝发布。仅在候选事务成功时登记同来源的 `legacy_pending_manifest`；报告不输出原备注、错误或来源业务编号。数据库不是整库加密，应按含私有资料的备份保管。

**升级与回退：** [0056 迁移](../migrations/0056_legacy_pending_manifest.sql)只建审计表；没有审计行表示过去没有核对此项，不表示旧站零记录。要补历史须从冻结旧源构建新候选，不向已承载新写入的 SQLite 库直接合并。回退保留旧源及升级前一致备份和配套密钥，先核对升级后新增写入，不原地降级。导入不产生默认权益任务、不激活已到期历史待项、不迁 `subscription_reset_cards` 实体；账号管理 JSON 导入不受影响。

## 创建后的默认订阅（`0055`）

[升级脚本](../migrations/0055_default_subscription_grants.sql)新增任务表和发放凭证表，使用 `0054` 已核对的策略；没有策略的候选不会凭空得到默认值。升级不扫描旧用户、不补发订阅、不重放期初余额。用户、期初流水及发放任务一起提交；其后按配置顺序，每项独立写入订阅、来源凭证和处理结果。服务恢复时只接续未处理的任务。重复来源不延长有效期；业务拒绝记在 `default_subscription_jobs.outcome`，不撤销用户或其他项目。

`0055` 只处理新建用户的系统默认订阅。后台按有界批次复查到期项；尚有有效的同平台订阅（包括暂停项）时推迟到最晚到期时间，不提前使用下一项。该版不迁旧 PG 待项；历史待项从 `0056` 起另行导入，重置卡实体仍未迁入。旧用户迁移和账号管理 JSON 仍为两条独立路径。回退须冻结写入并保存 `0055` 的一致备份和独立密钥，核对迁后身份、期初流水、未完成任务及权益，再使用升级前备份；不支持原地降级或把新增权益写回 PG。

**隔离演练结果：** 同一合成 PG16 快照两次构建候选，均回读四项配置和八位小数默认余额。两位迁后新用户各有一个五天生效订阅和一个九天待激活项，普通组被跳过，重复来源没有续期；备份中每人只有一笔期初流水，全部旧钱包五个字段未变。完整重跑和冷启动证据见[测试报告](test-report.md)。

## 迁入站点创建用户（`0054`）

[迁移器](../src/bin/easyapi-users/creation_defaults.rs)在读取原用户的同一个 PostgreSQL 快照中只取 `default_balance` 和 `default_subscriptions`。有效余额必须能与旧服务的数值表示和八位定点账本无损核对。缺少或无法解析普通十进制时，可提供旧部署有效 `default.user_balance` 的最小 JSON 摘录，格式见 [README](../README.md)；同来源 UUID 是操作者的声明，不是自动从 YAML 或运行环境提取的证明。已识别但不能无损表示的金额、暂不支持的记法不会用摘录覆盖。

订阅数组按原顺序保留有效项和重复项，跳过空组或非正天数，最多 36500 天；无法核对的结构（如错误字段类型）不视为已知为空。候选库回读设置并与原身份来源核对。`0054` 当时只在余额可核对且订阅确认为空时开放管理员创建；这项限制在 `0055` 有条件解除。采集设置不修改既有用户、余额或订阅，不启用网关调度。

已有 `0053` 候选直接升级不会生成该行。需开放入口时，从同一冻结数据及部署配置构建到**新目录**，比较两次 `creation_defaults_audit`，不要手工更改 SQLite 的标记。回退用升级前的一致备份；若已有迁后创建，须先冻结写入并保全新增身份、钱包、分组和等级，对账后再切回。

**PostgreSQL 16 隔离实测：** 缺少回退配置的预检仍可完成，但标记不可创建；无效 PG 值加错误来源的文件会中止构建且不发布候选目录。有效 PG 值优先于文件。使用正确来源的部署回退值建成两名用户后，从备份启动独立实例，两名用户的 UUID、密码登录和余额保留。备份中恰有各自的一笔期初赠金（`2.12345678` 和 `4.25000000`），旧用户钱包五个金额字段逐项与 PG 合成源相同。这验证的是迁后新写入能恢复，不是把迁后创建的数据回写到 PostgreSQL。

## 原生站点创建用户（`0053`）

[`0053`](../migrations/0053_admin_user_creation.sql) 新增创建策略和创建审计，区分期初入账与管理员调账。升级时不创建用户，不补发余额或赠金，不把已有钱包流水推断为创建事件。新安装或已确认为原生的 SQLite 站点使用初始余额零；从 PG 迁入的库不生成这份策略，管理员即使显式指定余额也不能绕过检查。这个入口不是导入工具，旧用户迁移及「账号管理」的 JSON 格式没有变化。

新建用户、邮箱身份、分组、审计和期初入账在一个事务中写入。赠金进入可用批次且无到期日；充值期初金额不计累计充值。前端选择的等级是单独请求。回退到 `0052` 时使用升级前的一致备份；若已创建用户，先停止写入，核对迁后身份、已选等级和账务，不可用旧快照覆盖新用户。

**隔离演练：** 在固定版 PostgreSQL 16 合成库生成的候选实例及其备份恢复实例上，分别以管理员提交带期初余额的创建请求。两次都返回 `503 USER_CREATION_POLICY_UNAVAILABLE`，按邮箱回查均未创建用户；旧身份、原钱包、重建和恢复的对账也通过。下一步开放该入口前，须核对旧库 `default_balance` 和旧部署的 `default.user_balance` 回退值，并验证默认订阅的实际发放与排队。不能仅凭用户数据已迁入就假定新用户的余额为零、订阅为空。见[测试记录](test-report.md)。

## 用户目录消费列（`0052`）

新建候选库时，[用量迁移器](../src/bin/easyapi-users/archive.rs)从用量记录所属的同一只读 PostgreSQL 快照采集账号平台，不排除已归档账号。平台单独保存在历史行中，不写入用户响应，也不用于创建账号或恢复调度权限。账号管理 JSON 导入仍是独立流程。普通分组优先采用分组平台；只有复合组、空平台或无分组才使用这份账号平台记录。

[`0052`](../migrations/0052_usage_account_platform.sql) 只增可空列，不改金额、时间或钱包。直接从 `0051` 升级的旧行保持 NULL（未采集），新快照的空字符串表示已查证无平台。缺少证据不影响全平台消费排序；只有所查询用户和时间窗内有正额记录需要这份证据时，平台排序或批量分项才返回 503。不能用独立 JSON 导入的账号补写。需要补齐时，从同一旧站快照重建到独立目录，核对原金额及平台分项。回退使用升级前的一致备份；已有新写入时先冻结写入并核对差异，不用旧快照覆盖当前库。

**消费列缓存不迁移。** 批量接口使用面板实例内的 30 秒只读缓存，不增加 SQLite 迁移或备份内容，不修改金额或钱包。重启或从备份启动新实例时，首次读取从库中计算；同一站点跨日不复用上一日结果。无需清理旧库或重新导入账号。

**批量查询的 UUID 兼容只影响读取。** 遇到非法 ID 时，整批查询失败，不再给出误导性的零消费结果；同一 UUID 的不同合法拼写仍按旧接口分别返回。这不改变数据库里的用户 ID、历史用量、钱包或账号管理 JSON 格式。已有 `0052` 实例只需更新程序，无需重建候选库或回填数据。

## 用户目录自定义属性（`0051`）

新建候选库时，[属性迁移器](../src/bin/easyapi-users/user_attributes.rs)从同一只读 PostgreSQL 快照读取属性定义和值，保留原 UUID、用户归属、启用状态、归档时间和空值。候选库逐行回读、核对两张表的数量，并在同一事务内写入来源记录。迁移报告只列数量，不列用户填写的内容。

直接升级 `0050` 只建立新表，不补写来源记录。旧候选库未核对属性时，无属性条件的用户列表仍可使用；读取属性或按属性筛选返回 503，而不是显示为空。要恢复旧站属性，应从原始一致快照构建独立候选库并核对，不要手工补来源记录或覆盖已经产生新写入的库。回退应使用升级前的备份；有新写入时先对账。

**迁入后的编辑。** 属性值写入沿用 `0051`，没有新增 DDL，也不更新迁入时的来源行数清单。编辑按用户 UUID 和定义 UUID 定位，只修改 SQLite 中提交的值；旧候选缺少同源清单也不能写入。切回旧站前须单独对账并保留这些迁后修改，不能用原 PostgreSQL 快照覆盖。

**本地恢复演练已通过：** 在固定 PG 派生的独立恢复实例上，从原桌面和手机编辑弹窗先后覆盖同一条合成属性值。容器重启及再次备份后按源 UUID 核对：仍只有一条记录，值为最后一次保存内容，创建时间与源 PG 一致（精确到微秒）。原目标库及来源表集合摘要不变；详见[测试记录](test-report.md)。

**定义管理与回退。** 定义写入也使用 `0051`，不修改 PostgreSQL。编辑或停用不重写已填值；确认删除则在同一事务内硬删除该定义的所有值并软删除定义。用相同标识重建的是新 UUID，不会找回原值。需要恢复时，把删除前的备份还原到独立目录，按定义及值 UUID 对账；不要整库覆盖删除后其他用户产生的修改。来源清单记录的是迁入时数量，不是当前数量。

## 离线待支付订单取消与钱包释放（`0050`）

`0050` 不改写 `payment_history_records` 原密文，而是新增唯一的 `order_cancellations` 事件，并通过 `current_payment_orders`、`current_order_inventory` 和 `current_plan_stock` 叠加出当前状态。取消事件只释放该订单对应的套餐预留；不会按套餐批量扣减其他订单，也不会把库存对账差异当成可释放库存。用户入口和管理员入口使用同一事务核心，前者额外校验原订单的用户 UUID，后者要求管理员会话和合规确认。

钱包冻结只在 `wallet_hold_id` 明确指向同一用户、同一订单且用途为 `subscription_order` 时处理。服务会重新核对冻结单、余额桶、赠金分摊、期初清单和积分／流水来源；充值与赠金金额按八位定点数校验，释放凭证使用唯一冻结单和订单约束。取消事件、赠金恢复、余额解冻、释放流水和审计在同一个 `BEGIN IMMEDIATE` 事务内提交，任一写入失败都会回滚全部变化。

本阶段只允许离线快照中 `payment_type` 和 `payment_trade_no` 均为空的 `PENDING` 订单。已有 `paid_at`、`completed_at` 或渠道字段时返回 `503 PAYMENT_PROVIDER_QUERY_UNAVAILABLE`，保留 `PENDING`，不把缺少渠道适配器解释为“未支付”。真实支付渠道查单、付款通知、迟到回调、退款、补单和履约重试尚未实现。

`0049` 数据库升级到 `0050` 只建立新表、索引、触发器和视图；不会扫描旧订单、取消订单、释放库存或解冻钱包。回退须在独立目录使用 `0049` 二进制和升级前一致备份；若 `0050` 已产生取消或释放事件，不能直接让旧二进制接管同一卷并继续收款，应先冻结写入并对账。

## 取消订单的库存依据（`0049`）

`check-history` 和 `build-candidate` 在读取旧订单的同一只读事务里采集套餐 UUID、总库存、冻结数，以及每笔订单的套餐引用、库存状态、预留／消耗／释放时间（UTC 微秒）。无限库存保留 `NULL`，售罄的有限库存保留 `0`。订单已从列表移除也不能从库存核对中剔除。分批流式搬迁逐行核对，再验证来源、订单数和预留差异。未迁入产品价格和上下架配置，也没有释放库存或钱包冻结。

在迁移命令的 JSON 结果中，`stock_inventory_audit` 的 `reserved` 包含所有 `RESERVED` 订单；`orphan_reservations` 是其中套餐为空或套餐已不存在的订单数，`plans_with_difference` 是源套餐冻结数与指向该套餐的预留单数不相等的套餐数。两项应分别检查，不相加；候选构建成功表示与源一致，不表示源数据不存在差异。在候选库的只读副本上可以这样定位：

```sql
SELECT p.id, p.stock_frozen, COUNT(r.id) AS reserved_orders
FROM legacy_plan_stock p LEFT JOIN legacy_order_inventory r
  ON r.plan_id=p.id AND r.inventory_status='RESERVED'
GROUP BY p.id,p.stock_frozen HAVING p.stock_frozen<>COUNT(r.id);
SELECT o.id,o.plan_id FROM legacy_order_inventory o
WHERE o.inventory_status='RESERVED'
  AND NOT EXISTS (SELECT 1 FROM legacy_plan_stock p WHERE p.id=o.plan_id);
```

**升级与回退：** `0048` 的 SQLite 原地升级不填充库存。`legacy_stock_manifest` 没有记录表示未知，不表示零库存；要取得清单，须使用同源旧库和匹配密钥，在新目录重建候选。已有本地归档等写入不会随旧 PG 重建，不能覆盖当前卷。回退须另卷恢复升级前的一致快照、旧二进制和对应密钥。本阶段不改变旧订单可见性、开关或收付款行为。

**本地实测：** 隔离 PG 样本有 4 个套餐、12 笔订单、3 笔预留；其中 2 笔预留找不到套餐，另有 1 个套餐冻结数与预留单数不符。构建后及备份另卷恢复后均与原 PG 逐项相同；没有改动旧库、暂存库或账务。详见[测试报告](test-report.md)。

## 用户订单、归档操作者和退款资格（`0048`）

- **原地升级**保留 `0047` 已归档订单的隐藏状态、历史密文、事件 ID 与操作者；旧事件仍显示 `admin`，新用户事件显示 `user:<原用户 UUID>`。不猜测旧站访问策略，不代填退款资格清单。已开启用户支付但缺少旧站后台模式记录时，普通用户请求返回 503；来源或条数不符的渠道清单也不当成空数组。
- **独立重建**用同一只读 PG 快照采集旧站 `backend_mode_enabled`（固定版只识别字面 `true`），以及 `payment_provider_instances` 的 `id`、`refund_enabled`、`allow_user_refund`。仅带出允许退款的 ID；保留停用但仍允许处理历史退款的渠道。不导入退款凭据。超过 10 万个允许退款的渠道时拒绝此次迁移，不截断。构建报告给出两个渠道计数和旧站是否仅管理员；`setting_rows` 仍是先前的显示设置行数。此项不更改目标登录策略，仅在用户支付接口同时执行本地和来源限制。
- **恢复与回退**：用匹配密钥和一致 SQLite 快照恢复到新目录。旧 PG 并没有迁入后新增的本地归档。回退至 `0047` 时，用旧二进制和升级前快照另卷恢复，保留当前卷备查；升级后才由用户或管理员归档的订单可能重新出现，不是返还款项。不要把新旧两边同时作为可写支付系统。
- 来源访问策略单独存在 `legacy_payment_access_policy`。构建时将策略与同来源的支付配置关联读回；升级原地旧库时不会生成一条默认允许记录。原支付设置 JSON 仍只包含原显示字段。
- **合成迁移实测：** 迁入 9 笔订单，恢复后 2 个历史退款渠道的资格不变（1 个可直接申请，另 1 个仅可走审核）。普通用户与管理员各归档 2 笔，4 笔本地事件的操作者与原身份相符；原支付、钱包和冻结记录均未改写。重启及另卷恢复结果见[测试记录](test-report.md)。

## 管理员归档已取消订单（`0047`）

| 场景 | 数据变化及操作要求 |
|---|---|
| SQLite 从 `0046` 原地升级 | 新增归档事件表和可见订单视图，不改原订单密文、历史审计或迁入清单。已有订单仍可查询。旧候选缺少归档所需的库存／冻结信息时，删除已取消订单返回 `503 PAYMENT_ORDER_ARCHIVE_UNAVAILABLE`，不把缺失字段解释为无冻结。 |
| 从同源旧 PG 重建候选 | 使用原暂存库、匹配密钥和同一只读来源，向**新的空目录**执行 `build-candidate`。工具在同一 PG 快照中读取 `inventory_status` 和可空的 `wallet_hold_id`，校验源列类型及库存状态；将来源标识和这两项绑定在单笔订单密文中，逐条解密比对，不向页面或报告输出内部字段。引用冻结单时，还须在同源冻结清单中查到属于原订单用户的 `released` 记录。 |
| 管理员确认删除 | `payment_order_archives` 以订单 ID 唯一，仅写本地操作者、来源、UTC 归档时间和审计信息。原加密行不改写；列表计数、分页及详情经 `visible_payment_orders` 隐藏该单。不动支付渠道、冻结、退款或钱包。 |
| 备份和回退 | 升级前用旧版制作一致快照，独立保存匹配密钥；有后续写入的当前卷也要单独备份，不能用旧 PG 重建结果覆盖。旧 PG 不包含本地归档等后续写入。回退用旧二进制配升级前快照和原密钥，在另一卷恢复；升级后才归档的订单会重新可见。这是恢复旧视图，不是账务回滚。 |

**兼容差异：** 固定版按冻结单 ID 检查 `released`；Rust 还核对冻结单的用户 UUID。历史数据若把已释放的冻结单引用到另一个用户，返回 `409 ORDER_CANCELLATION_INCOMPLETE`，保留订单供核查，不自动改归属。

**合成迁移实测：** 带归档测试数据的独立候选从 PG 迁入 6 笔订单。经原页面归档两笔，预留中的第三笔被拒绝。将归档后的 SQLite 备份与操作前候选逐行对比，原支付历史、迁入清单、钱包与冻结账和退款均未改写；备份另库恢复后保留两条本地归档记录且不恢复旧会话。见[测试报告](test-report.md)。

本次来源为离线快照；库存和冻结检查不能证明仍在接单的旧 PG 在快照之后没有变化。未验证在线双写、迟到支付回调或退款补偿，不应让新旧两边并行处理同一批订单。

## 管理员合规确认（`0046`）

- SQLite 只新增按管理员 ID 关联的确认表。`0045` 升级、全新安装和 PG 候选构建均不填默认值。当前阶段不复制旧 PG `settings` 中的合规记录，即使旧站已有确认，也请本人在候选面板重新确认；不根据角色、`--include-admins`、邮箱或浏览器缓存推定同意。只读源库不变。
- 接受时验证活动管理员会话和当前语言的短语；写入版本、两种文档路径、UTC 时间及可取得的连接对端 IP、User-Agent。反向代理后可能记录代理 IP，不采信客户端自报的转发头。确认只归属当前会话对应的管理员；旧版或不匹配的文档记录不放行。
- 同版 SQLite 备份包含确认记录但不包含活动会话。升级前制作数据库快照并保存匹配的外部密钥；如需回退，用旧二进制和升级前快照在独立卷恢复。不在已写入确认的新库上降级，不把回退当作延续合规检查。该表不写钱包、订单、账号或支付设置。

## 支付显示配置与订单入口（`0045`）

- `check-history`、`build-candidate` 各自在读取用户、钱包和订单的同一只读 PG 事务内读取配置。仅采集 26 个可用设置键；缺行按固定版处理。充值档位与同源钱包策略对账，显示接口区分 `null` 和 `[]`。倍率固定为 1。支付总开关只有字面值 `true` 才开启；用户可见开关缺行或全空白时跟随总开关。保留 `ALIPAY_MOBILE_PRECREATE_DEEP_LINK` 的运行时覆盖。显示金额不用于记账；十六进制浮点设置需人工核查，不静默当作默认值。
- 只读启用的 Stripe 实例；明文 JSON 或历史 AES-256-GCM `iv:tag:ciphertext` 均只投影 `publishableKey`。旧密文需要通过 `EASYAPI_LEGACY_TOTP_KEY_FILE` 提供匹配的旧密钥。密文损坏、把私钥填在公钥字段、启用实例间公钥不一致都会阻止发布。不复制原渠道配置、私钥或其他渠道凭据。报告 `payment_config_audit` 仅含实际设置行数、启用 Stripe 实例数、管理员和用户两种有效开关。
- **升级与回退：** 先用 v44 程序创建一致备份，单独保存其匹配密钥。原地升级只增加空表与读取视图，保留原订单和余额；没有同源配置时管理员支付配置返回 503，而非虚构开或关。使用同源只读 PG、配套暂存库与密钥向**独立目录**重建候选库，对账后再评估切换；重建不会合入当前实例后来的写入。回退使用原版本、升级前备份和匹配密钥恢复到另一目录，不覆盖现场。
- **合成演练结果：** 同源读取 26 项设置、2 条启用的 Stripe 配置（同一公钥，分别为明文和旧密文）。总开关关闭、总开关开启但用户不可见的候选库分别验证；重复构建、启动、备份恢复和重启未改变开启分支的显示配置，来源数据摘要未变。本地 Docker 完整退出 0。此项不开放旧库调账、支付配置 PUT、实际收款、退款或渠道调用。页面和 API 的验证范围见[测试记录](test-report.md)。

## 管理员支付订单和审计（`0044`，只读）

- `check-history` 与 `build-candidate` 在各自的只读一致快照中，从 `payment_orders` 和 `payment_audit_logs` 读原管理员接口的字段。对照原表类型、精度、可空性，流式写入加密暂存，逐条写入并解密比对候选库。验收核对订单总数（含软删）、软删数、审计总数、找不到订单的审计数，以及订单用户和退款单归属。不修复无父审计、不为它补订单、不向归档用户补发余额。
- 订单 UUID、归属、时间、状态、支付类型、原商户单号及下单时的邮箱/姓名作为查询索引存储，**SQLite 文件不是整库加密**。管理员展示字段（包括支付链接、二维码、备注、审计正文）使用候选库独立密钥派生的 AEAD 加密，绑定索引。私有 `provider_snapshot` 不复制，仅允许在余额订单计算展示币种时读取其中的字符串 `currency`。财务数直接读取为十进制 JSON 数字，无浮点中转；时间保留微秒。不要公开数据库或配套密钥。
- **升级与回退：** 用 v43 程序备份并单独保管匹配密钥，再升级。原地升级只增加空表和索引，不签发来源清单；旧候选库没有同源记录时 HTTP 返回 `503 PAYMENT_ORDER_HISTORY_UNAVAILABLE`。要填历史，另建目标目录，用同源只读 PG、用户暂存与配套密钥执行 `check-history` 再 `build-candidate`。这不是原地合并；先核对当前候选库内的后续写入。回退在独立目录用原版本、原备份和原密钥恢复，不删除新库，也不把新库交给旧程序。

## 恢复库的新旧钱包流水（`0043`，只改读取）

- v42 升级新增 SQLite 视图和交易 ID 冲突检查，不复制或重放流水，不重建历史清单，不改余额、赠金批次、支付策略、登录或网关开关。来源一致的旧候选库不必为此次升级重读 PG；缺少旧账或分桶清单的库不会因此得到证明。余额弹窗仍只对未归档的目标用户开放，积分页保留按 UUID 查询归档用户的能力。
- 余额弹窗以交易计数，积分页按真实非零分桶计数；不把凭证、幂等回执或支付退款核账表算成额外交易。恢复库不引入原生网关扣费流水。累计充值读取钱包记录，不能用流水金额之和替代。
- **升级前：** 用 v42 程序创建一致备份并妥善保存匹配密钥。可在备份的只读连接执行 `SELECT count(*) FROM admin_wallet_events a JOIN legacy_wallet_history h ON h.id=a.id;`，期望为 0。结果非零时，`0043` 会拒绝升级；保留原库，两边分别与来源核对。不要为了通过升级而删除流水、改交易 ID 或关闭约束。升级后两张表的新写入和 ID 更新受同一限制。
- **回退：** 用原版本和匹配密钥在独立目录恢复 v42 一致快照；不要用旧二进制直接打开新结构。先保留并核对升级后产生的数据，尤其是面板修改。读视图本身不产生需冲销的账务记录。

本地 Docker 验证：原候选恢复库保留了 18 笔 PG 流水和 35 条分桶明细。仅在另一份恢复副本加入一笔合成双桶调账后，目标用户可查 18 笔交易和 35 条分桶明细，全体用户有 37 条分桶明细；重启后结果相同。旧库写入口仍关闭，未调用外部支付渠道。两种屏宽的原页面翻页和复现命令见[测试报告](test-report.md)。

## 冻结款项、批次分摊与支付退款（`0042`）

`check-history` 和 `build-candidate` 读取同一份只读 PG 快照中的 `wallet_holds`、`wallet_hold_allocations` 和 `payment_refunds`，不调用支付渠道。保留冻结单和批次的 UUID、退款单对订单与冻结单的引用、原状态、拆分金额及微秒时间。CNY 金额和手续费率保留两位小数，积分保留八位小数；`NULL` 时间或冻结单引用不补值。仅投影核账所需字段，不复制支付渠道请求号、重试键、请求指纹、退款原因或错误原文。

- 核对每笔冻结的本金、赠金和已退款拆分；分摊必须属于同一用户的真实赠金批次。退款单必须与源订单同属一人。若退款单指向冻结单，其用途、引用的退款 UUID、本金、扣除过期抵扣后的赠金都必须一致。错误归属、无法表示的精度或相互矛盾的金额会使构建失败，不发布目录。
- 按用户分别重算仍为 `held` 的本金与赠金，与期初冻结余额比较；按批次重算仍冻结的分摊，与批次冻结额比较。差异保留在候选库，不自动扣除、释放、补批次或重新退款。支付退款可以冻结无批次覆盖的赠金债务；这类冻结单独计数，不能自动当成遗失的批次。
- v41 原地升级只增加表和索引，不重建任何历史。需冻结来源、用旧库及匹配暂存另建候选目录；没有来源时不能通过手填清单开放写入。回退时，用旧版本和匹配密钥在独立目录恢复升级前一致备份，保留并核对升级后发生的业务变更。

这是旧站钱包与支付退款的**对账数据**，不是可以提交的退款命令；不包含完整订单、工单和返佣账本，也不迁移渠道重试凭据。旧库调账、重新发起退款和网关扣款均未因此放行。操作查询见 [README](../README.md)。

本地 Docker 用合成旧库完成了两次候选构建和备份恢复。恢复后的 6 笔冻结、4 条分摊、2 笔支付退款在保留字段上与源库一致，预置的 1 名用户和 2 个批次的冻结额差异均被保留，未改写余额。完整演练退出 0；拒绝用例与验证边界见[测试记录](test-report.md)。

## 旧钱包赠金批次与调账策略（`0041`）

`check-history` 和 `build-candidate` 从同一只读事务读取固定版 `public.wallet_bonus_grants`、用户期初余额和三个相关设置。导入保留原批次和用户 UUID、六个金额字段、来源、状态、微秒时间与可空到期日。原版允许各生命周期金额合计小于原始赠金额，导入不分摊差额。逐行写入候选库后，用定点数重新累计可用与冻结额，逐用户与 PG 独立聚合以及此前迁入的期初余额核对。负余额也保留原符号。

- **源内差异和迁移错误分开处理。** 若候选库漏行、金额精度不符、档位冲突或来源归属无效，构建失败，不发布目录。如果 SQLite 和 PG 逐用户一致，但 PG 自己的批次合计与用户余额不同，允许生成面板候选库，记录两边的原值，不改余额或补发赠金。`wallet_grant_audit.owners_with_difference` 是这种差异的人数，包括归档用户，不等同于余额损失。见 [README 的核对方法](../README.md)。
- **仅迁入三项策略。** 充值奖励档位接受旧 `min_amount` 别名，规范为 `threshold_cny`；另迁入 `affiliate_enabled` 和 `affiliate_admin_recharge_enabled`。确认源设置表可读后，缺失的设置行按固定版默认值处理；空白档位、JSON `null`、`[]` 均表示没有档位。无效档位不静默变为空，未知布尔值不当作关闭。这不是完整支付配置，也不迁入支付凭据、返佣关系或已支付的佣金。
- **升级与回退。** 对已有 v40 数据只建表和索引，不从现有余额签发清单。要填充历史，使用冻结的 PG 和匹配的暂存库重建新目录；仅持有旧候选备份无法补全。即使所有用户的两项赠金金额吻合，候选库的管理员调账、网关扣款仍保持关闭。升级前留存一致快照和匹配密钥；在独立目录用旧版本恢复升级前快照，不让旧程序直接打开新结构，也不覆盖已有本地面板变更。

固定版合成 PG 的本地 Docker 演练已通过：恢复后 6 个批次逐字段一致，6 名用户中识别出预设的 3 名源内差异用户，全部原期初余额保留，两个启用的返佣开关没有被重置。详见[测试记录](test-report.md)。

## 管理员余额调账（`0040`）

`0040_admin_wallet.sql` 新建管理员调账流水、净变动凭证、幂等回执和充值策略表，不修改或重放已存在的余额与消费流水。首次原生安装、已有原生安装升级均取得空档位、返佣关闭的本地策略；旧库候选升级不生成此策略。写账事务合并更新余额、永久赠金批次、凭证和回执。个人 API Key、账号导入 JSON 和旧 PG 均没有新增写入路径。

**迁入和回退限制：** 有旧期初余额但尚未核验历史批次、奖励及返佣策略的候选库，写接口返回 `503 WALLET_POLICY_UNAVAILABLE`；读取原快照不受影响。不要手动翻转 `native_dispatch` 解除限制。升级前备份 SQLite 和匹配的外部密钥。若已经发生调账，旧程序不识别新增流水，不能直接换回旧二进制；停写并保留升级后副本，核对新流水后再决定是否恢复升级前一致快照。

**已在恢复实例验证：** 以固定版 PostgreSQL 合成库重建 SQLite 候选库并从备份恢复。管理员对同一用户提交增加、设值和扣减均被拒绝；三次尝试后该用户的期初余额未变，余额历史 18 笔和积分变动 35 条仍与源数据一致。此结果验证的是未完成对账时能安全拒写，并不表示旧站钱包已可接管。命令与日志见[测试记录](test-report.md)。

## 用户列表的积分变更记录（`0039`）

- **已有原生 SQLite：** 直接读取扣费时保存的充值／赠送金额和前后余额，不复制流水。升级增加读取索引，不修改余额、原流水 UUID、请求去重记录或 Key 配额。
- **从固定版 PostgreSQL 重建候选库：** `check-history`、`build-candidate` 在同一只读快照额外核验并抽取 `source_type`、`snapshot_version`、两桶的原始金额及四个余额快照。保留原交易和用户 UUID；核验每条记录、拆桶后的条数、两个原始金额合计后，事务才写入独立的分桶清单。即使 `capture` 的展示变更额为零，原始分桶额仍参与迁移对账。账号管理 JSON 导入路径不变。
- **只有 v38 候选库或备份：** 升级不会推算历史余额或签发空清单。历史弹窗仍可按原条件读取；独立积分变更页返回 `503 POINT_CHANGES_UNAVAILABLE`。要取得完整页面，从原源库与相应暂存重新生成独立候选目录；有候选库本地变更时先单独对账，不直接覆盖。没有原源库时无法补齐。
- **回退：** 升级前保留 v38 数据库一致性备份和匹配密钥；用 v38 二进制恢复到新目录。升级后已写入的扣费、Key 计量和其他变更须先停写核对，不运行反向 SQL，不重放钱包交易。此验收不开放充值、扣款、退款或旧库网关写入。

## 用户余额历史（`0038`）：供管理员查看，不用于重新结算

- **原生库升级：** 给 `wallet_usage_debits` 的每一条已有扣费记录补一个稳定的公开 UUID。持有原会话的用户不需要重新登录。新增扣费在同一事务中取得公开 UUID，重试沿用原记录；没有消费就没有流水。对于能关联到已结算请求的记录，弹窗使用用量页已有的 `client:<调用 UUID>`；无法关联的历史扣费按原接口回退为 `debit`，不返回内部去重摘要。
- **固定版 PostgreSQL → SQLite 候选库：** `check-history` 和 `build-candidate` 在同一只读源快照中检查 `public.wallet_transactions` 类型，分批读取原交易 UUID、所属用户 UUID、动作、带符号八位小数、来源编号、备注和微秒时间。加密临时文件中的每行有大小上限；仅向未发布的候选副本写入。逐行核对上述字段，校验用户外键、条数和精确金额合计，最后登记来源 ID。CLI 的 `wallet_history_audit` 只输出 `records` 和 `amount_sum`；后者包含 `capture` 的**原始**金额，不是累计充值或本次充值金额。不复制幂等键、元数据或旧系统内部凭据。
- **使用限制：** 没有历史清单、或清单与用量归档来源不同的旧候选库返回 `503 WALLET_HISTORY_UNAVAILABLE`。用原源和对应暂存重新建一个候选目录，不手工补空清单。期初五项钱包金额仍独立对账，不重放流水。这里迁入的是原弹窗需要的历史字段，不是足以接管冻结、退款或支付业务的完整账本；不启用旧候选库收费。上游账号管理 JSON 不受此迁移影响。
- **回退：** 升级前停写，用 v37 二进制备份数据库并单独保管匹配密钥。在新目录用 v37 恢复该备份；不要让旧程序打开 v38 数据库。若升级后已产生扣费，先停写并逐笔核对备份之后的请求、流水、钱包和 Key 额度，再决定切回；不能直接用旧快照覆盖现库或重复扣款。

## 用户等级规则与旧引用（`0037`）

SQLite 新增规则和层级的创建／修改时间、按规则查询成员的索引、旧公告和动态分组的层级引用及其来源清单。原地升级不重分配用户，也不从 UUID 或升级时刻推算旧时间；未知时间为 `null`。新建业务规则写入真实时间；只改名称或窗口不重写层级。用户迁移仍走只读 PostgreSQL；上游账号管理 JSON 格式未变。

重建候选库时，从同一源快照复制时间与引用 `(层级 UUID, 消费方类型, 消费方 ID)`，对账后登记来源。同一分组的多项动态条件指向同一层级只计一次。旧 SQLite 候选库仅运行结构升级不会得到历史引用；没有可核对来源清单时，读取、非破坏性编辑和创建可用，但删除规则或移除层级返回 503。需从固定版源及对应暂存数据另建候选库核对，不要手补空清单或把候选库改为原生安装。引用表保护原 ID，不等于已迁移公告正文或实现完整动态折扣。

升级前停写，用旧二进制生成一致备份，保管对应密钥。回退时用同一旧版本在独立目录恢复升级前备份；若升级后已发生写入，先冻结、核对成员、默认规则、层级引用及按新倍率产生的账务，不能直接覆盖数据库或重新计费。本次使用合成数据，未更改生产库。

## 管理员编辑用户资料（`0036`）

`0036` 只新增角色变更与并发调整记录，不改写旧用户、身份、密码、会话、钱包或导入 JSON，不从当前并发值推断历史调整。一次真实变更记录操作者、目标、时间及差额；并发变更有独立的随机 32 位十六进制记录号。记录不包含密码、凭据、邮箱或备注。这里还不是完整的旧站兑换码／调账历史迁移。

管理员通过 `PUT /api/v1/admin/users/:id` 保存。缺失和 `null` 保持原值，空备注和 0 RPM 可明确提交；原 DTO 接受 `balance`，但不在这个接口调账。邮箱更换先查活动用户的规范化邮箱和新身份的所有者，只移除目标用户自己的旧主邮箱身份，保留其他别名及已有身份的 UUID、验证状态。没有来源清单的候选库拒绝身份写入；不要手补清单或改安装标记。

角色、密码、邮箱或状态实际发生改变会按现有触发器撤销目标用户的登录会话；改备注、并发和 RPM 不撤销会话。角色与并发审计和资料在同一事务中提交。旧站角色变更另有 MCP 授权撤销，本地尚未接入 MCP 授权体系，不能据此宣称生产权限迁移完整。

已在固定上游 PostgreSQL 的合成数据上验证「构建 SQLite 候选库 → 快照恢复 → 解除用户归档 → 原页面编辑资料 → 重启再备份」。对同一用户连续两次改并发，只记录本次调整（+2、+1），不补造迁移前的调整。恢复的旧邮箱身份仍未验证，既有会话、钱包和历史用量对账通过。详见[本轮测试记录](test-report.md)。

## 用户批量编辑限额（沿用 `0036` 页面契约）

批量限额写入复用现有 `users.concurrency` 与 `users.rpm_limit`，没有新增 SQLite 表或迁移脚本，也不虚构旧站的单人并发调整历史。候选库导入的用户会继续保留这两个配置值；账号管理 JSON 是独立对象，不会通过邮箱或账号名合并用户记录。

管理员批量写入在 SQLite `BEGIN IMMEDIATE` 内完成鉴权、目标解析和更新。选中列表最多 500 个原始元素，空字符串与 `null` 不命中，重复 UUID 只计一次；`all=true` 忽略列表并覆盖全部未归档用户，包括停用用户和管理员。显式 `0` 是有效更新，负值或超出旧 PostgreSQL int4 范围拒绝；任意触发器或写入错误会整批回滚。旧 `batch-concurrency` 的 set/add、负结果夹到 0 仍保留。

回退只需恢复升级前的 SQLite 一致备份；批量写入不会自动撤销已经写入的限额，因此回退前应按 UUID 保存操作前值并在需要时显式恢复。该功能没有独立的迁移历史，报告和日志不包含凭据、密码或真实用户数据。

## 用户编辑弹窗的等级规则分配（无新 SQL 迁移）

SQLite 的 `user_level_rules`、`user_level_tiers` 和 `user_level_assignments` 已由既有 `0009_live_groups.sql` 创建，旧 PostgreSQL 候选库导入器也已经按源 UUID 写入规则、层级和用户分配。本轮只增加管理员 HTTP 适配，不改导入格式、规则 UUID、层级金额或倍率。

`GET /api/v1/admin/users/level-rules` 返回可用规则和已有层级字段；`GET /api/v1/admin/users/:id/level-rules` 返回目标用户当前显式分配；`PUT` 在 `BEGIN IMMEDIATE` 内校验活动用户、规则存在且启用、基础层级存在，再以单用户唯一键替换分配。空 `rule_ids` 使用启用的 `is_default=1` 规则，沿用固定版服务的回退行为。响应不伪造旧库没有的 `created_at`、`updated_at` 或引用统计；前端编辑弹窗只依赖规则名称、窗口、启用状态和层级倍率。

固定 PostgreSQL 迁移、快照恢复和原 Vue 桌面／手机演练均通过。该项只覆盖用户编辑弹窗的分配，不代表等级规则管理页或动态折扣、等级历史、批量分配已完成。

升级前停写，使用现有备份命令生成一致快照并保管对应密钥。需要回退时用原版本在独立目录恢复升级前快照，核对之后发生的资料、角色、调整记录及钱包流水；勿直接覆盖活动数据库或因回退而重新启用已撤销的权限。

## 原生复合组的 Responses WebSocket 文本（无新 SQL 迁移）

- 使用现有复合规则和组成员绑定；不修改用户迁移、账号 JSON、SQLite 表或原开关。旧站候选库不因此获得派发权限。OpenAI 账号不会代发 Grok 或其他平台的目标。
- 每笔回执分别记录客户端公开名（`requested_model`）、实际发出的模型（`model`）和原始供应商回报（`response_model`，已取得有效计量时）。与固定上游首帧的 `InitialRequestModel` 不同，本地历史始终保留实际客户端输入的名称。当前路径不支持组级转发；首帧事件仅在回报名称等于实际发送名称时展示复合目标，之后明确指定模型的轮次才还原为其请求名。供应商另报的已知版本保持原样。
- 固定 Go 实现在首帧解析复合路由，后续轮次可使用组与渠道映射。本实现每轮重新检查当前复合规则、在提交付费回执前再校验一次；有效目标或账号改变时要求重连，不迁移旧连接的 `previous_response_id`。未确认的上游结果不自动重发。
- 回退无需反向 DDL。停流并断开存量 WS，保留数据库和对应密钥，在现有消费核对页面核对 `sending`、`metered` 和已结算记录；关闭 `EASYAPI_OPENAI_WS_PAID_TEXT` 并重启只阻止新的收费轮次，不撤销历史流水。

## 原生复合组的 Anthropic 派发（无新 SQL 迁移）

规则从 `0035` 的当前组读取；模型归属只能使用本地账号 UUID 的有效绑定。请求继续记在原个人 Key、用户、复合组和实际账号名下。`message_calls.requested_model` 记录公开名称，`model` 是账号映射后实际发送的名称，`response_model` 是供应商原始回报。补账仍按回执中的 `messages-v1` 和已核验的上游模型，不查当前路由，不改历史记录。计数不写收费回执。

本次不修改两个旧数据导入入口，不把旧组自动绑定到同名账号，不更改 `native_dispatch` 或默认关闭的收费开关。回退前先停止接收新请求，核对并保留 `sending`、`metered`、已结算流水及配套密钥；关掉收费入口不会撤销历史消费。若需恢复旧快照，应恢复到独立目录对账，不能覆盖后续流水。

## 删除分组与旧站复合路由（`0035`）

**复合路由管理与预览，无新迁移。** 管理端直接使用 `0035` 已迁入的 UUID 和时间戳。列表读取活动及停用规则，不显示归档行；创建同名规则不会复用已归档 UUID。已有 `gemini` 端点规则保留原值，原管理 API 的写入及预览请求不接受该端点，也不会把它当作 `any` 规则。候选库若缺同来源路由清单，管理接口返回 `503 GROUP_ROUTES_INCOMPLETE`，不会用空列表冒充迁移成功。用户迁移不搬运上游账号凭据；预览仅检查本地按 UUID 绑定的账号，不靠来源账号名称补绑定。

规则写入立即生效于后续管理预览，不追溯历史账单。回退配置前在独立目录恢复操作前快照，并按组及路由 UUID 比对活动规则、归档行和之后的写入。回退应用版本本身不会撤销规则。本项不改变网关开放范围。

**升级前**停写并取得 SQLite 一致快照，分开保管匹配的签名密钥。新表保存复合路由，包括已归档的行；新增按组定位授权和订阅的索引。新构建候选库从同一个只读 PG 快照读取路由，核对字段类型、来源行数及每一行的 UUID、归属、模型匹配、平台、端点、优先级、启用、备注和微秒时间戳，然后登记来源。来源确实没有路由时，零行清单有效。旧候选库仅升级结构不会获得这份证明；删除返回 `503 GROUP_ROUTES_INCOMPLETE`。应以同一只读源重新 `build-candidate` 到新目录，并单独对账旧候选库后来发生的写入，不手工补清单。

**删除后的数据**：组和组下的复合路由软删除，显式用户授权、账号绑定移除；只有删除订阅组才软删除原未归档的订阅。此前归档的记录保留原时间。用户、上游账号、历史用量和钱包不删除；个人 Key 保留原组 ID，不能回落到未分组调度。软删除不会触发针对物理删除的外键级联。变更及调度通知同一事务提交；与固定 Go 版提交后再通知不同，本地通知写入失败也会回滚删除。后台消费通知及网关按复合路由选路不属本项证明。

**撤销误删**：不能只清空组的 `deleted_at`。在独立目录恢复删除前快照，按组 UUID 核对授权、绑定及优先级、订阅和复合路由原来的归档状态；先区分后续写入和旧 Key，再决定恢复哪些数据。本次不提供线上反删除接口，不用整库回退覆盖新交易。

## 整组复制与旧候选库升级（`0034`）

升级前停写，保存 SQLite 一致快照并单独保管匹配的签名密钥。`0034` 显式保存绑定优先级（既有本地绑定为 `50`）、组默认有效期、复制操作摘要；新增临时幂等回执和组变更通知表。从旧 PostgreSQL 重新构建候选库会保留原分组的有效期和操作摘要。`0033` 旧候选库此前未保存这些字段：仅运行升级不会补出原值，既有组的有效期标为未知，复制时拒绝猜测。应从同一已核对的只读来源重新构建到**新目录**，另行核对候选库生成后的写入，不就地覆盖。

原 Vue 的复制按钮会新建一个停用分组。它保留排序和默认有效期，只保留译文中的说明，不保留译名；固定账号清单重置、长上下文计价关闭、逐模型价目为空。按源绑定的 UUID 和优先级写入，排除归档账号；仅 OAuth 的组还排除 `apikey`，不按当前是否可调度过滤。不会克隆账号、凭据、授权、订阅或个人 Key。普通创建／编辑表单中的「复制账号」是另一种操作，新绑定取默认优先级 `50`。旧库用户迁移和账号管理 JSON 均**不负责还原历史账号绑定或其优先级**。

副本、绑定和通知在同一 SQLite 写事务内落库；通知持久化不等于调度器已消费。24 小时回执用于重放，登记的成功操作摘要则关联仍未归档的副本，回执过期也不会新建第二份。失败的有键请求可保留 5 秒退避记录，不留下空组。回退须在独立目录用升级前快照和匹配密钥恢复，对照受影响的组及后续授权或交易；不要删除 SQLx 迁移记录或用旧整库覆盖后续写入。

固定 PG 16 合成源库中为一条既有分组设置了非默认的 **91 天**有效期，并保存此前复制的操作摘要。新建 SQLite 候选库逐字段核对天数；恢复到独立容器后，以同一管理员、来源和请求键重试，返回迁移前的原分组 UUID。该恢复不依赖迁入旧站短期回执，也不会重发调度通知。

## 迁入后新建普通分组（沿用 `0033`）

管理员 `POST /api/v1/admin/groups` 新分配 UUID，不使用调用方提交的 ID，也不把来源组配置或账号凭据复制到新组。记录与选择复制的成员关系在同一笔 SQLite 写事务里提交；来源不存在或绑定写入失败都不留下新组。固定 Go 版先校验来源，再创建组和写关系；Rust 保留校验顺序，并避免后一步失败留下空组。重名返回 `409 GROUP_EXISTS`，不能把重复提交当成幂等重放。无需 DDL 升级、回填或重新导入用户。

| 创建输入 | 裸 API 省略字段 | 原 Vue 表单默认提交 |
|---|---|---|
| 分组倍率、长上下文计价 | `0`、`false` | `1`、`true` |
| 日／周／月额度 | 未配置（NULL） | 显式 `null` 按固定契约写 `0` |
| 来源组 | 空组 | 未选择时 `[]`，仍创建空组；选择后只绑定去重的成员 |

来源组非空时，创建响应返回插入的 `account_count`，活跃数由随后 GET 重算。创建服务接收但不启用 `model_routing_enabled`；OpenAI 固定账号清单不能在创建时开启。消息映射只在 OpenAI 组保留；映射键去空白后若冲突且目标不同，Rust 拒绝而不依赖遍历顺序覆盖。保存配置不表示网关已使用该策略。

需要撤销时，先核对新组 UUID、成员、之后新增的授权、Key 与订阅等引用；在独立目录恢复变更前快照作对照，只处理本次新增的数据。不要直接用旧整库覆盖之后的交易。此次夹具使用独立导入的合成账号，不是原 PG 账号绑定或优先级的迁移证明。

固定 PG 16 合成源库生成的 SQLite 恢复副本已实测：原页面创建的两个新组在重启后分别有 3 和 0 个成员，逐项核对 UUID；原组排序未改，新组排序为 `0`。写后快照复核组与成员关系，并与旧用量、成本、钱包扣款逐行比对；此次操作未改变迁移源与暂存输入。详见[测试记录](test-report.md)。

## 编辑已有组：跨组复制账号绑定（沿用 `0033`）

这是迁入后的管理员操作，不是旧库账号绑定迁移器。它只替换目标组的成员关系，不克隆账号、不读取凭据，也不按名称把新导入的账号接回旧 UUID。缺省、`null` 或 `[]` 均保留原绑定；指定非空来源列表才替换。如果所选来源没有成员，或过滤后全空，目标会被清空。操作前应按组 UUID 留存成员清单及快照。

固定版 `admin_group.go` 先提交组字段，再校验来源、清空并重绑。Rust 有意将组字段和绑定放在同一笔 `BEGIN IMMEDIATE` 事务，来源无效或写入失败时不会留下半次保存。源组归档即不可选，停用不等于归档。未启用过滤时旧版直接复制绑定表；支持 OAuth 限制的平台启用该项时，跳过归档账号及 `apikey`，但不按调度状态过滤。PUT 的组计数仍来自复制前，提交后用 GET 查新成员。

此步没有 DDL 或回填。上游新建绑定统一写优先级 `50`，不继承源关系的优先级；截至 `0033` 关系表只有成员 ID 对，这个默认值是隐含的。`0034` 才显式保存优先级。回退服务不会撤销绑定；要撤销操作，应在独立目录恢复操作前快照，按 UUID 核对并恢复目标成员，避免覆盖之后的其他分组或账务变更。

## 迁入后编辑逐模型定价（沿用 `0033`）

不改 DDL，不需回填。管理员 PUT 不含 `model_pricing` 或传 `null` 都保留原列表，传 `[]` 才清空；传非空数组是整体替换，不按模型名合并。价格以十进制 JSON 数字写入现有 SQLite 文本列，不走 REAL。推理倍率 `null`（继承）与 `{}`（显式空表）保留区别；固定版明确废弃的 `max_reasoning_effort_multiplier` 即便为 `null` 也不能静默丢弃。迁移投影遇到该字段应报错，由维护者核对价格后再迁，不能直接用默认值替代。

**从原页面编辑可能改变的不止眼前的价格。** Vue 将每百万 token 价格按十位有效数字换算，保存时为每项写入当前分组平台，并把空计费模式写为 `token`；分组的 token 表单不提交自定义区间。迁移本身不通过此表单，也不能把表单保存后的变化说成数据库的舍入。含跨平台旧条目、长精度单价或历史区间的分组，先在副本比对整份价目，再决定是否保存。回退服务不会撤销已保存的价目；要撤销应从变更前快照核对该组并恢复目标字段，不用覆盖整个钱包库。

固定 PG 16（332 份迁移）的 `migration-catalog` 恢复副本已从原表单完成两次改价。迁入时精确读回每 token `0.0000000123`；桌面、手机先后提交每百万 token `0.025`、`0.00125`，重启后读回每 token `0.00000000125`，原有 `high: 1.125` 及利润率保持。源库与暂存库均未被改价；旧用量与消费记录、钱包扣款逐行未变。含两位小数的利润百分比此前会阻止整个表单提交，仅将控件步长调为 `0.01`，不更改余额或已有比例。见[测试记录](test-report.md)。

## 编辑已迁入的分组：额度与媒体单价（沿用 `0033`）

**迁入旧值与迁入后保存是两步。** 本次没有 DDL、不回填旧值、不自动重跑导入。原 Vue 保存订阅组时发送整份表单，原本未配置的额度可能因表单中的显式 `null` 变成数值 `0`，即使只修改了说明。固定版 `group_handler.go` 的 `optionalLimitField.ToServiceInput`、`admin_group.go` 的 `normalizeLimit` 及 `group_repo.go` 的 Set/Clear 调用决定此行为；不能只按前端注释理解。`HasDailyLimit` 等方法只将正数视为已设置上限，不能把存储的 `0` 一概解释成不许消费。

| PUT 输入 | 日／周／月额度 | 媒体及按次单价 |
|---|---|---|
| 未提交字段 | 保留旧值 | 保留旧值 |
| JSON `null` | 存 `0`；空白额度字符串亦同 | 保留旧值 |
| 数字 `0` | 存 `0` | 显式零价 |
| 负数（表单清价用 `-1`） | 清成 NULL | 清成 NULL，使用默认价 |

额度支持同周期 points／USD 两种字段名；两者同时出现时，先对照原输入再转换（`null` 与 `0` 冲突）。金额在可表示的八位小数、倍率在四位小数内精确比较；超出支持精度的输入拒绝，不经过 SQLite REAL。写事务保留未知存储字段，不改动源数据、钱包、订阅记录或个人 Key。回退旧服务版本**不会撤销已保存的值**；如需还原，对照变更前快照按 UUID 重放已核对的字段，恢复至新目录核验，不覆盖后续交易。

已在固定 PG 16 快照迁入的 `migration-plan` 分组上演练：只在恢复副本编辑，桌面填入 `12.34`，手机清空；重启后额度仍为 `0`，说明及分组详情一致。源数据和暂存输入摘要不变。该额度演练不覆盖逐模型定价及跨组复制绑定。

## 分组配置中的账号引用（沿用 `0033`）

`model_routing`（模型路由）及 `codex_models_manifest_config.account_ids`（固定账号）保存的是上游账号 UUID，不是平台用户 UUID、邮箱或账号名称。新接入的管理员账号详情 GET 按 UUID 读取当前未删除的账号，停用或暂不可调度不影响名称回显。有效引用显示当前名称，缺失或软删除的引用在原弹窗中保留 `#UUID`。损坏的账号资料报 503，不伪装成账号不存在。

旧站用户迁移会保留这些分组配置，但不会重建上游账号身份。原账号管理 JSON 不携带可恢复的原 UUID，单独导入会分配新 UUID；管理员须核对实际账号后另行重绑，不能按同名、同平台或导入行号猜配。只读查看和取消都不产生映射、调度或配置写入。本次不新增 DDL，不需要为此重建 SQLite 候选库，回退服务版本不改变分组数据。分组保存、绑定重建和网关执行仍独立验收。

已在固定 PostgreSQL 16 合成源库实际演练：迁移前的 `model_routing` 指向源账号 UUID；仅在候选库的快照恢复副本中另行导入同名账号。新 UUID 查详情为 200，旧 UUID 为 404，原分组在桌面和手机仍显示旧 `#UUID`。恢复副本的操作没有改动源库或暂存输入摘要。该演练没有验证自动重绑，也不要求重导数据。

## 创建／编辑分组：模型候选（沿用 `0033`）

两条只读 GET 不新增表、不写分组、不需要重新导入。创建从固定版本目录取值；编辑在同一读事务中读取未删除组，并加入本组可调度账号的模型映射名称。账号来源是按原账号管理格式导入的加密数据与现有分组绑定；平台用户迁移不会凭空恢复这些绑定。已保存的 `models_list_config.models` 仍由 Vue 合并并勾选，即使某个模型已不在候选中。回退本次服务版本不需要回滚数据库，不会改动已有选择。

固定 Go 版先按绑定优先级、再按账号优先级查询，单账号映射键没有顺序保证。SQLite 当前未投影独立的绑定优先级：默认目录顺序逐项保留，额外候选按现有账号优先级与 UUID 稳定遍历；不把此差异当作调度优先级迁移已完成。候选展示不连接供应商，也不证明模型可以调用或计费。

## 管理员调整分组顺序（沿用 `0033`）

候选库按原 UUID 迁入 `groups.sort_order`，本次不新增 DDL，不要求为排序重新导入。原界面只提交活跃组，未列出或未提交的分组保持原值。写入只改排序列，不改分组状态、价格、授权、账号绑定或钱包。上游还会通知调度器更新分组；当前单机面板按 SQLite 实时排序，不以此次验证替代完整调度器的事件同步验收。

合成 PostgreSQL 16 演练包含活跃组排序 `-15` 和停用组排序 `93`。从 SQLite 候选库快照另库恢复后，先按 UUID 核对未删除分组与 PG 源排序一致，再在桌面和手机拖动保存。重启该副本，核对所有排序值与保存后完全一致；演练前后源表和 SQLite 暂存输入摘要相同。此次未更新常驻验收实例，独立演示和一次性演练都不是生产切换。

分组详情读取不新增迁移。`GET /api/v1/admin/groups/:id` 直接读取候选库中已有的分组配置和 `groups.sort_order`；账号计数是运行时投影，只统计未删除账号及其调度状态。详情基础记录可读而计数查询失败时不伪造计数，返回基础分组配置；分组配置本身缺失仍返回 `503`，删除或不存在的 UUID 返回 `404`。编辑保存及调度器事件同步仍须独立验收。

需要能撤销一次重新排序时，先记录全部未删除分组的 UUID 和原排序值（含停用组）。回退应用版本不回滚这些值；如需恢复顺序，应在核实没有后续编辑后，用受支持版本按 UUID 重放原排序。若借助升级前一致快照，应恢复至新目录比对，不覆盖快照后发生的授权、交易或其他数据。本轮测试在一次性实例进行。

## 候选库中的用户分组授权写入（沿用 `0033`）

不新增数据库迁移，也不要求重新导入已对账的候选库。原管理弹窗保存的是这个用户的**完整显式授权集合**，不是增量：旧库中指向停用组或订阅组的显式授权，若弹窗未展示且未提交，保存后也会从 `user_allowed_groups` 移除。不会删除订阅、重绑个人 Key、改动钱包或覆盖独立的倍率／RPM 配置。撤销专属组授权后，已绑定该组的 Key 仍存在，但请求会重新检查当前授权。

省略 `allowed_groups` 或传 `null` 不写入；传 `[]` 才清空。写入时沿用固定版用户更新的邮箱身份规则：已有身份保留原 ID 和验证状态；仅缺失且归属可核对的普通邮箱身份，按旧更新路径用当前时间补建；合成第三方占位邮箱不补建。旧候选库缺少同源邮箱归属记录则拒绝写入，归属冲突或返回资料不完整会回滚整笔更新。与归档恢复的规则不同，迁移本身不会触发该更新。回退服务版本不会撤销已保存的授权；恢复旧快照前须对账随后发生的授权、撤销、邮箱归属与账务变化，不直接覆盖运行卷。

**本地验收实例：** `127.0.0.1:55239` 已更新，卷为 `easyapi-acceptance_data`。升级前镜像保留为 `easyapi-acceptance:prior-grants-0033`（`sha256:0fa840c50c0105c678a73f0357a1b77d4ab9cac6674656d5564229b6f40e6c2c`），现运行 `sha256:641997eb7c29b7ae0e02b934cd8dc790c29fcf4e5f26e93b70eb206d95b4f425`。卷内一致快照 `/data/before-grants-0033.sqlite` 和 `/data/after-grants-0033.sqlite` 经只读核对，分别有 32 和 33 项成功迁移，两库均为 0 名用户。这一次库结构升级来自分组目录的 `0033`，不是授权写入新增了迁移。验收实例健康、待安装，匿名 PUT 返回 401，收费及 WS 预热保持关闭。浏览器写入只在另建的一次性实例上验证，未在本实例安装或灌入夹具。

## 管理员分组目录（`0033`）

`groups.admin_config` 保存管理端读取的利润、模型定价、路由和模型列表等配置，与普通用户可读字段分开。升级只为能识别的原生默认组填初值；旧候选库没有从原 PG 提取这些字段，保留 SQL `NULL`。需要输出的分组行缺配置时，管理目录返回 503，不用零价格或空路由代替未知值。这个迁移不修改用户授权、Key 绑定或钱包。

旧候选库需从同一固定版本的只读 PG 快照重新 `build-candidate` 到新目录。已用合成数据核对恢复副本中的利润率 `0.1234`、模型输入单价 `0.0000000123`、推理倍率 `1.125` 和模型列表，源 PG 与暂存库保持不变。分组目录最初只在隔离演练中验证；后续验收实例升级见上节。回退时停写，在新目录用升级前 `0032` 一致快照、匹配密钥和旧镜像恢复；核对升级后的新增业务数据，不直接降级或覆盖运行库。

## 用户目录读取已迁倍率（沿用 `0032`）

此次仅改服务读路径，不新增 DDL 或回填；原生安装、已有同源迁移记录的 `0032` 候选库均无需重新导入。仅升级表结构、缺少倍率迁移记录或其来源与用量记录不符时，当前列表、归档列表和默认用户详情都返回 `503 USER_DIRECTORY_INCOMPLETE`，即使请求页为空。此时在新目录从同一只读快照重建候选库并复核，不能手工补记录。`include_deleted=true` 的基础详情无需这两份来源记录。回退本次只读变更可以使用上一份 `0032` 服务镜像，不必倒回业务数据；两个列表会失去本次补齐的倍率字段。

演练检查了 4 条旧配置的完整用户／组 ID、倍率、RPM 与来源行数，包括同邮箱的当前与归档用户在同一组拥有不同倍率。专用实例 `127.0.0.1:55239` 已更新至 `sha256:0fa840c50c0105c678a73f0357a1b77d4ab9cac6674656d5564229b6f40e6c2c`，更新前镜像为 `easyapi-acceptance:prior-directory-rates`。运行卷与更新前备份 `/data/acceptance-before-directory-rates.sqlite` 经只读查验均有 32 项迁移、0 名用户。实例健康、待安装、匿名访问归档列表返回 401，收费与预热关闭。浏览器使用的是另外的临时恢复实例。

## 用户详情与旧站分组倍率（`0032`）

新增 `user_group_overrides`，以用户和分组的 UUID 作联合主键；`legacy_group_override_manifest` 记录来源与行数。`check-history` 和 `build-candidate` 在同一只读 PG 快照采集 `user_group_rate_multipliers`，只接受固定版 UUID、`numeric(10,4)` 和整数 RPM 类型。倍率按万分之一存为整数，保留 NULL 与零的区别；RPM 也不把 NULL 改成零。只写入演练或新候选库，不向用户授权分组，不改钱包、Key 的扣费倍率或网关限流。

`0031` 库升级到 `0032` 不会自动获得旧站倍率或对账证明。旧候选库需要在新目录从同一来源重新构建；仅升级而未重建时，默认用户详情不会把未知的倍率报告成空配置。原用量页的包含归档查询本来就不取倍率，所需身份、资料及钱包已经迁入即可读取。回退时停止写入，用 `0031` 镜像、升级前的一致快照和匹配密钥在新目录恢复；升级后的业务写入须另行核对，不直接覆盖运行卷。

**当时的实测结果。** 合成 PG 16 的三条记录在独立候选库逐行核对通过，源库与暂存库摘要不变。专用实例 `127.0.0.1:55239` 当时运行镜像 `sha256:8b61fab2e33665f1fb22cbf0f29370b702873f9eb1518af0de13b65793184796`；只读查验运行库有 32 项迁移、0 名用户，升级前快照 `/data/acceptance-before-user-detail.sqlite` 有 31 项迁移、0 名用户。旧镜像保留为 `easyapi-acceptance:prior-user-detail`。当时健康正常、仍待安装，匿名详情 401；收费和 WS 预热关闭。此实例不含浏览器演练样本，未执行生产切流。

## 恢复归档及邮箱身份（`0031`）

此版本增加邮箱身份、来源核对记录与恢复审计三张表，升级本身不解绑、不验证也不恢复用户。生成新的旧站候选库前运行 `stage-identities`；构建时按原 ID、所有者、业务键、加密整行和数量核对 `auth_identities`，只将 `provider_type=email` 且 `provider_key=email` 的身份写入在线表，保留源身份 ID、subject、所有者及可空的验证时间。第三方身份和渠道不因此开放登录。旧候选库没有同源归属证明，恢复接口返回 `503 EMAIL_IDENTITY_SOURCE_INCOMPLETE`；从固定快照重建到新目录，不要手工补标记。

**归档恢复对账（合成 PG 16，沿用 `0031`）。** 从同一份 6 用户快照构建独立 SQLite 候选库，迁入 3 条未验证的邮箱登录身份、7 个个人 Key 和 6 条用量记录。最初为 3 名当前用户、3 名归档用户；管理员从已恢复的副本操作后为 5 名当前用户、1 名归档用户。两名用户沿用本人原密码和不同的原 TOTP，无须重设；五项钱包值未变，未把邮箱标为已验证，每人留下 1 条恢复审计。剩余 1 人因邮箱已归另一 UUID 而保留归档。源库和暂存库摘要不变；此演练不改变数据库版本、回退步骤或生产切换结论。

本地专用验收实例 `127.0.0.1:55239` 已升级，镜像 `sha256:e0d42b20293ec64c7a8ce8b67e086c1c8d055cdf7291ebafe5ea06b4202c53e1`。只读核对升级前快照 `/data/acceptance-before-user-restore.sqlite` 为 30 项迁移，运行库为 31 项，均为零用户；当前健康、待安装、匿名恢复 401，三项收费与预热开关均为 0。回退镜像标签 `easyapi-acceptance:prior-user-restore` 的 Rust 二进制和整棵前端静态目录均与升级前运行实例的 SHA-256 相符。需要回退时先停写，用旧镜像、升级前快照和匹配密钥在**新目录**恢复。升级后发生的恢复、会话撤销和邮箱归属变动须单独对账；不要让旧快照恢复已失效的权限。未做生产切换。

## 管理员用户目录（`0030`）

新增按用户 ID 关联的管理员资料和当前／归档目录索引。原生安装已有用户采用本站原生默认资料；旧站候选库只升级表结构，不给之前未投影的资料填默认值。列表发现缺资料、钱包或无法确定用量来源时返回 503。以相同旧库快照、已有暂存数据和匹配密钥在**新目录**重建候选库，才可按原 UUID 查询备注、最近活跃时间和余额通知设置。旧版通知邮箱字符串不会自动成为已验证地址。个人 Key 与上游账号导入仍为两条不同路径。

此迁移不恢复用户、不开放旧站调度，也不改变钱包、账务或已有开关。回退前停写、对账：用 `0029` 镜像、匹配密钥和升级前一致性备份恢复到独立目录；不要把旧二进制指向新库或用旧快照覆盖之后的变更。

**合成旧库对账。** 用固定版 332 项迁移建立 PostgreSQL 16 测试库，演练确认源库和原暂存输入未变。候选库重启和异目录恢复后，同邮箱的当前管理员和归档用户仍使用各自 UUID；当前管理员充值余额 `999999999999.99999999`，归档用户透支 `2.00000002`。新旧两种格式的通知邮箱均未被误标为已验证。这里只验证了查看归档，未执行用户恢复或生产切换。

**本地专用验收实例。** `127.0.0.1:55239` 使用镜像 `sha256:ac9386446e51bb6473f0e6725c37ee80c20e6dda3a4cdc4d056d605099365d30`。独立容器只读挂载验收卷核对：升级前快照 `/data/acceptance-before-user-directory.sqlite` 有 29 条成功迁移、无目录资料表；运行库有 30 条成功迁移、已建该表，二者用户数均为 0。原镜像保留为 `easyapi-acceptance:prior-user-directory`。健康检查正常、仍待安装、匿名读归档为 401，Messages 收费、WS 预热和 WS 文本收费均关闭；有数据的业务验证使用上面的隔离候选库，不在此实例灌入样本。

## WS 错误与同连接续接（沿用 `0029`）

本次没有 SQL 迁移，不重导用户、账号或历史错误。WS 新错误使用原 `user_error_events` 记录 `openai`、`/v1/responses` 和请求类型 3；不回填升级前发生的错误。只有当前连接持有可续接的响应号和上下文 token 数，重启不恢复对话，也不存储提示词以便重放。`message_calls` 的 `upstream_request_id` 仍是已有计量证据，不是跨会话查询上下文的授权。平台身份走只读 PostgreSQL，网关账号走原 JSON，互不代替。

回退应用前先停止新生成，等在途请求结束，核对未确认、待结算和已结算回执。旧 schema 29 镜像可读取同结构的历史；重启会结束活动连接，也不再支持新的续接。若需要恢复数据，在独立目录用一致快照和匹配密钥恢复，并单独对账快照之后的写入。上游拒绝不代表掌握供应商账单；未获得可信计量的 `sending` 仍占用在途容量，不得靠改请求号重新派发。

**本地升级：** 专用实例 `127.0.0.1:55239` 已保留原镜像标签 `easyapi-acceptance:prior-ws-turns` 和一致快照 `/data/acceptance-before-ws-turns.sqlite`。快照和升级后数据库均为 schema 29，安装、请求回执及错误记录数均为 0。新实例健康、仍待安装；两个收费开关和预热开关均关闭。实测 `GET /v1/responses` 为 404，匿名读取 `/api/v1/usage/errors` 为 401。未调整 `18080`、`55121`。

**两条导入路径已分别复验：** `smoke-legacy-users.py --browser` 在应用固定 332 份迁移的 PostgreSQL 16 合成源上通过：原密码及验证器登录、个人 Key 归属与限制、余额对账、候选库重启和异目录恢复均通过。全部／普通／管理员用量为 6／5／1 笔，实付为 105／104／1；旧源和暂存输入均未改变。上游账号及代理的原格式 JSON 则由 `smoke-setup.py` 单独验证。这些都不是生产迁移结果。

## Responses 流式文本回执（`0029`）

- 在 `message_calls` 增加费率版本和缓存输入数，重建 `native_usage_history` 视图。`0028` 的原生回执全部来自同步 Messages，默认 `messages-v1`、缓存 0；旧回执摘要、扣款额、钱包及 Key 计数不重新计算。WS 回执使用 `responses-mini-v1`，普通输入存去除缓存后的数量，缓存另存。恢复时按最初费率复算，不按当前价格或当前开关判断已发生的消费。
- 升级不会启用收费或主动连接供应商。旧用户和个人 Key 仍从只读 PostgreSQL 构建候选库，上游账号及代理仍走独立 JSON 导入。旧站归档用量不改写成原生回执，迁移候选库仍无调度权。
- 回退前关闭新流量，等待在途请求结束，保全现库并分别对账 `sending`（上游结果未确认）、`metered`（本地有计量待结算）、`settled`（已入账）。在独立目录用 `0028` 镜像、升级前一致快照和匹配密钥恢复。不要让旧二进制直接打开 `0029`，不要用快照覆盖升级后的写入，尤其不能靠重发未决消费补账。

本地专用验收实例 `127.0.0.1:55239` 已保存旧镜像 `easyapi-acceptance:prior-ws-paid` 与一致快照 `/data/acceptance-before-ws-paid.sqlite`。只读核实快照为 schema 28、升级库为 29，两者的安装、账号、回执各为 0。新实例健康且仍待安装，两个收费入口及预热均保持关闭，`GET /v1/responses` 返回 404，管理实时指标匿名 401。未操作 `18080` 或 `55121` 实例。

另外用 PG16 合成旧站（固定 332 份迁移）复跑 `smoke-legacy-users.py --browser`。候选库重启及异目录恢复后，原登录、验证器、Key 归属与不同角色用量仍通过，全部/普通用户/管理员分别为 6/5/1 笔，源和暂存输入未改变。此处与 WS 夹具的六笔新消费无关。

## 首页实时连接数（沿用 `0028`）

本次是应用升级，没有新表、数据转换或凭据回填。连接数、预留槽位和会话均属进程，重启从零开始，不从旧 PostgreSQL 或备份重建连接。平台用户和个人 Key 仍走旧库只读迁移；上游账号和代理仍走账号管理 JSON，不按邮箱或账号名称关联。预热默认关闭；迁移候选的调度禁令独立于环境变量，同样适用于预热。读取管理指标不解密上游账号，不访问供应商，不改变费用。

升级前在专用验收实例保留镜像 `easyapi-acceptance:prior-realtime` 与一致快照 `/data/acceptance-before-realtime.sqlite`。同结构回退可先关闭预热并用旧镜像重启，现有 WS 会断开；如需还原数据，使用升级前快照及匹配密钥在独立目录恢复，勿覆盖后续写入。未触碰生产库。

本地 `55239` 升级后只读核实：健康检查成功，schema 28，安装数和上游账号数均为 0，收费与预热均关闭；匿名读取新指标为 401。另在隔离环境复跑固定 332 份上游脚本的 PostgreSQL 16 合成迁移、候选库重启和异目录恢复；全部/普通/管理员用量分别为 6/5/1 笔，源库和暂存输入未改变。这些是实验数据，不是生产切换结果。

## 账号周配额（`0028`）

- 表结构增加脱敏投影、可空的临时停调到期时间、原生七日观测表，以及原生/归档按账号和时间检索的索引。升级不会设置临时停调策略、触发调度、扣款或访问供应商。索引建立和旧密文回填的时间随数据量增长，大库上线前需另行测量。
- 升级前保存 SQLite 一致快照和匹配密钥。启动校验密钥后，每批最多读取 16 个尚未投影的旧账号；成功后不再解密，失败则保留空标记。涉及该账号的配额查询拒绝返回误导性的汇总；修复原始密文后重启可重试。账号管理 JSON 在过滤受保护字段后同事务投影。仅记录时间、百分比、枚举来源和模型冷却时间，不复制口令、任意来源文本、模型名称及备注。原凭据导出保护不变。
- 平台用户、个人 Key 与上游账号仍走独立导入流程。新导入的账号使用新 UUID，不靠名称关联旧历史；没有可证明的账号成本时，不把旧站总用量分摊给它。没有活跃组时返回 `platforms: []` 而非 Go 的 `null`，以兼容原 Vue 的 `.length` 空态。没有实时快照不等于 0% 已用。
- 回退时停写并核对升级后的计量与导入，在独立目录用 `0027` 程序、升级前快照和原密钥恢复，不让旧程序直接打开新库。
- 本地专用验收实例的升级前镜像为 `easyapi-acceptance:prior-weekly-quotas`，快照为 `/data/acceptance-before-weekly-quotas.sqlite`。升级后只读验证 schema 28、安装数 0、七日观测数 0；`127.0.0.1:55239` 健康、仍待安装，收费关闭，配额接口匿名返回 401。未调整其他本地实例。

## 管理首页及账号冷却（`0027`）

新增四个可空时间字段，记录账号限流开始、重置、过载到期及 Fable 模型限制到期。升级已有账号时不改变状态或调度开关，不根据旧错误日志补造冷却。原生直连 Anthropic 账号在收到受支持的上游 429/529 后写入状态；不会因为查询首页而探测上游、重放请求或扣款。

用户及个人 Key 仍从旧站独立迁移，上游账号及代理仍走账号管理 JSON。首页的账号数是本地已导入的数据，不是原 PostgreSQL 的账号总数；孤立的未删除账号身份缺少运行资料时返回 503。历史成本继续核对同一来源的管理清单。候选库不因本次升级开放调度；旧站自定义冷却策略及成功响应触发的窗口更新暂未迁入。

回退前先停写并对账，在新目录使用 `0026` 二进制、升级前快照与匹配密钥恢复；不要让旧程序直接打开 `0027`，也不要把升级后发生的扣款或冷却丢掉再开放调度。专用验收实例已单独保存旧镜像 `easyapi-acceptance:prior-home-overview` 和一致快照 `/data/acceptance-before-home-overview.sqlite`。升级后在 `127.0.0.1:55239` 实测健康、待安装、收费关闭，新接口匿名 401。未接触生产数据。

## 管理端用量图表：不新增迁移（沿用 `0026`）

**管理首页的用户趋势和消费排行**只读取原生已结算日志，或 `0026` 同源且已核对的旧站归档。迁移文件已保留源日志的 `image_input_tokens` 和 `image_output_tokens`；它们计入首页用户趋势，但不计入首页消费排行的 token，不要把两张图的差额补记到钱包或 Key。旧库不重写，身份迁移与账号/代理 JSON 导入均无变化。已有完整清单的候选库无需为这两个接口重建；缺清单仍返回 503。

本次在 PG16 合成源与候选库上分别验证了角色总额及逐日 Top 1，重启与异目录恢复后仍一致。专用本地验收实例更新前另存了实际运行镜像 `easyapi-acceptance:prior-home-users` 与卷内一致备份 `/data/acceptance-before-home-users.sqlite`；更新后仅绑定 `127.0.0.1:55239`，仍未初始化、收费关闭，健康检查正常，两个受保护接口匿名访问均为 401。未改其他常驻实例或生产数据。

**按用户展开及用量页排行**也直接读取现有候选库。按日志所属用户 ID 聚合，邮箱用于显示；保留缓存创建加读取的 token、标准成本、用户实付和账号成本。不写新的用量或费用事件；缺失原生请求模型的旧记录仍可用于不要求模型的排行，不能借此推断未知别名。由用量图表版本更新至下钻版本之前，专用本地验收实例已保留旧镜像 `easyapi-acceptance:prior-user-breakdown` 和一致快照 `/data/acceptance-before-user-breakdown.sqlite`；密钥须独立保管，回退时不要覆盖后续写入。

只读查询沿用 `0026` 管理历史清单和原生已结算记录。同源、已核对并包含全部管理字段的 `0026` 候选库无需重建；旧候选库如果只有用户历史，仍需按下一节从只读来源另建候选库。此次没有历史回填、余额转换或请求重放，也不改变平台用户、账号管理 JSON 的导入方式。账号成本与用户实付分别核对；映射展示取请求模型和实际发送模型，不用响应模型或日志中的映射链代替。

本地未初始化验收实例更新前保留了前一版 `0026` 镜像 `easyapi-acceptance:prior-usage-charts` 和一致备份 `/data/acceptance-before-usage-charts.sqlite`。这是同一数据结构的应用更新。回退演练应在另一个目录用升级前快照和单独保管的匹配密钥恢复；有后续写入的实例需先停写、核对差额，不直接覆盖。跨 `0025` 的回退仍按下节处理。

## `0026`：管理端用量列表与统计

旧用户和账号管理仍使用两条独立的导入路径。这个版本只扩展用量历史，不因日志里出现某个账号就创建可调度账号。旧站用量从同一只读 PG 快照生成两份字段集合：用户原有明细与单独的管理字段。后者包括上游模型、路径和请求号、模型差异、映射、账号成本与倍率；关联账号只取 ID 和名称，不读取凭据。迁移逐条比对写入的管理字段并核对数量，两份同源清单在同一个候选库事务内发布。`check-history` 仅验证；`build-candidate` 只发布到新目录。账号成本按旧站的账号成本基数乘账号倍率计算，不用用户实付代替，两者也不相加为消费。

从 `0025` 原地升级时，不重写旧钱包、Key 用量、事件或成功回执。原生新记录可保存经校验的上游响应模型，以及格式有效的上游请求号；旧记录没有这些信息时保持未知，不按“模型一致”计数。已迁入的用户明细仍可读，**仅升级的旧候选库没有管理员历史清单**，管理历史查询会返回 503。需要该功能时，在旧源只读副本及同源暂存库的副本上重新预检并构建候选库，比较来源、归属、数量和金额；不能用新候选库覆盖运行以来已有写入的库。

**回退：** 保留升级前的一致快照、独立保管的匹配密钥和 `0025` 镜像；另保留旧源只读副本。停写后用旧镜像在新目录恢复升级前快照，对账升级后的真实写入，再决定切换。不能仅退镜像继续写 `0026` 数据库。仅验证了合成数据，未进行生产容量或切换验证。

## `0025`：管理员只读消费核对

在 `message_calls` 上增加两个按创建时间及请求号排序的索引，一个用于未结算记录，一个用于指定状态。**无新业务表、无历史回填、无账户或余额转换**；旧用户迁移及账号/代理 JSON 保持原有的两条独立路径。升级大库仍需预留建索引的磁盘空间和写锁时间，未测生产规模。

新接口在一个读事务中核验管理会话、查询原生回执、用量事件和钱包流水。`sending` 不是失败凭证，`metered` 不是已扣款；无原生来源的旧库不生成回执。账目不一致只报告，不自动修复。金额核对不等价于核验外部账单、完整钱包或历史全部费率。存储或启动检查失败时须保全数据库，不能靠在线弹窗恢复。

**回退：** 升级前在旧实例生成一致快照，分开保管匹配的签名密钥。需要回退时停写并保全现库，在**新目录**用 `0024` 二进制、升级前快照及对应密钥恢复。核对升级后新增请求和账务、确认没有漏账或重复派发后再考虑切换；不要删除索引冒充版本回退，也不要用快照直接覆盖有新写入的库。

## `0024`：旧站用户错误历史

`check-history`（只验证）和 `build-candidate`（发布到新目录）从同一命令内的只读 PG 快照分别读取成功用量和 `public.ops_error_logs`。原 `/usage` 用户页在查看开关开启、错误和用量清单来源相符时读取归档。空清单与无清单不同：有完整对账的空源可以显示零条；只升级 `0023` 不生成清单，历史仍返回 503。重建不是将现用候选库与旧站合并。

| 源记录 | 迁移与核对 |
|---|---|
| 有 `user_id` | 按原 UUID 写入独立错误表；不依赖邮箱或 Key 推断。核对每名所有者的总行数、列表可见行数、计数行数、首末 UTC 微秒，再核对全表。若有直接所有者却无法在候选用户表找到，或现存 Key 属于另一用户，不发布。 |
| 已恢复、计数与策略事件 | 同一归属规则下，计数请求单独分桶；其他行按客户端状态码区分列表可见与已恢复。原 `cyber_policy` 即使客户端状态为 200 也可列出；业务额度错误不被排除。按 ID 的详情只检查直接归属，不改写源状态。 |
| 无 `user_id` | 只计入 `unowned`；即使 Key 能关联到有效用户，也不导入详情。CLI 报告只含汇总，无用户 ID、原始凭据或逐条消息。 |

**保留字段与差异。** 迁入原 ID、时间、归属、Key/组引用、请求模型、平台、状态、请求类型、流式标志和源客户端 IP；标准入站路径去除查询参数和片段。历史 IP 仍是个人数据。归一化消息代替原文，不导入原始 User-Agent、Header、请求正文、账号、内部上游模型或内部上游地址。上游响应正文至多取 8 KiB 在内存内识别允许的 `error.type`，仅重建后的类型进入加密暂存和候选库。无法识别、超限或非 JSON 时详情正文留空。最终 SQLite、备份及所需磁盘空间需由操作者单独保护；错误表不参加结算或重放。

**回退。** 演练只构建新目录，放弃候选库不会改动旧站。现用实例升级前须留一致快照及匹配密钥。需要回退时先停写并保全当前库，用 **`0023` 二进制、升级前快照和对应密钥在新目录恢复**；逐项核对期间的会话撤销、Key、钱包、在途消费、开关与新增归档，确认后再开放。不能原地删清单降级或靠重发请求补历史。生产停写切换与回退未演练。

## `0023`：错误请求查看开关与原生错误记录

| 来源 | 升级或迁移的结果 | 登录用户所见 |
|---|---|---|
| 原生安装 | `0022 → 0023` 新增默认关闭的查看开关、按用户/时间和用户/Key/时间索引的独立错误表。升级不生成历史，不改成功用量、钱包和请求去重。 | 管理员开启后，可查本阶段支持的 `/v1/messages` 失败及脱敏详情；尚未核实调用方身份的失败不归给任何用户。关闭后返回 403。 |
| 从旧站重新构建候选库 | 在同一只读 PostgreSQL 快照读取配置，仅源值为文本 `true` 时开启；缺失或关闭照原义处理。此版本**未迁入** `public.ops_error_logs`。 | 开启时返回 `503 ERROR_HISTORY_INCOMPLETE`，关闭时返回 403。`0022` 已对账的成功用量仍可读。仅升级原候选库不补源数据，新增开关默认关闭。 |

**数据与隐私。** 用户侧错误不是计费凭证。保留可归属的状态码、归一化说明、已知请求模型，以及存在时的直连客户端 IP；不收集请求正文、Header 或 User-Agent。与原实现可能显示上游原文不同，本实现只从有界响应中提取允许的 `error.type` 并重建 JSON；未知类型或非 JSON 不存正文。错误归档写入失败、或进程在取得最终结果前被终止，都不能用来判定没有消费，也不能据此重发请求。库与快照本身不是加密数据库，含 IP 等数据的文件须限制访问，报告不列个人明细。

**回退。** 停写并保全当前库。使用 **`0022` 二进制、升级前的一致快照与匹配密钥** 在新目录恢复。开放写入前，逐项核对快照之后的用户变更、授权与 Key 撤销、钱包流水、在途消费、查看开关和新错误记录。`0022` 不读取新增归档；保留原库供核对。不得原地降级、重放未决请求或靠退库冲销消费。生产回退未演练。

## `0022`：旧站用户用量明细

| 操作 | 结果 |
|---|---|
| 只升级 `0021` 数据库 | 增加归档表、对账清单、用户范围索引和原生已结算视图；不补录历史、不改变金额。早期候选库没有对账清单，`/usage` 仍返回 `503 USAGE_HISTORY_INCOMPLETE`。 |
| `check-history` | 用同一来源 UUID、已暂存的用户、钱包、组、Key 及配套密钥执行只读预检。私有副本完成逐行导入、读回对账和完整性检查后删除，不发布目录、不监听。 |
| `build-candidate` | 重新读取固定版本 PG 的可重复读、只读快照，在**新目录**发布完整候选库。用原 UUID 关联，不以邮箱、Key 名称或账号管理 JSON 合并。缺失所有者、存在但属于另一人的 Key、记录超限或总数/金额不符时不发布；不覆盖已有目录。 |

**对什么账。** `public.usage_logs` 的用户字段按游标每批 32 行读取，单条投影最多 1 MiB。加密临时文件与最终 SQLite 数据库是两回事：后者不是加密数据库，应将临时目录、目标和备份放在访问受限的加密卷，配套密钥分开保管。最终库可能包含源日志中的用户代理、IP、会话标识和私有上游模型；公开报告只给汇总，不记录这些明细。在候选库发布前逐项对比源与 SQLite 的笔数、首末 UTC 微秒、输入/输出/缓存 token 的合计、标准及实际费用。金额按 `10^-10` 单位精确比较，不经浮点或写回钱包。

**什么没迁。** 本次只提供原 `/usage` 的用户视角，保留源账号与订阅 ID，不据此恢复上游凭据、日志的管理字段、实时订阅账本或全部关联对象。等级计算仍只读取原口径的近 30 天正消费。历史不写 `message_calls`、钱包扣款或个人 Key 计量，候选库的计数与收费转发仍关闭。错误请求是另一类数据，不能从成功日志补造。全量性能和生产停写切换未验证。

**回退。** 演练从未写入旧 PG 或待迁 SQLite，停用新候选即可。已有实例升级前须停写，保存 `0021` 的一致快照并单独保存匹配密钥。需回退时先保全当前库，用 **`0021` 二进制、升级前快照与配套密钥在新目录恢复**；逐项核对快照之后的用户、授权、Key 撤销和额度、钱包及在途消费，再决定是否恢复服务。不要原地降级、重放旧请求或用新候选覆盖在用面板。下面 `0021` 的限制是当时的行为，不表示 `0022` 构建并对账的新候选仍缺明细。

**`0021` 用户用量历史。** 升级 `0020` 时为 `message_calls` 加入可空的 `requested_model`、`duration_ms`，以及已结算记录的用户/时间、用户/模型索引。新请求记录客户端实际提交的模型名与调用耗时，不保存正文或凭据。不根据旧上游模型推算请求别名，也不回写历史金额或重放消费。历史 PG 的近 30 天正消费事件是等级计算输入，不是明细；旧用户迁移、个人 Key 迁移和账号管理 JSON 仍是原有路径。

面板只读接口依登录用户授权，按计量时刻筛选已结算行。候选库或筛选范围内存在无法辨认请求模型的旧行时，返回 `503 USAGE_HISTORY_INCOMPLETE`，不返回部分合计。安全兼容差异：列表内嵌的 `api_key` 只提供 ID、归属和名称，不回传可调用的 Key 或完整策略；不向用户返回上游模型名和账号倍率。原生记录目前没有 User-Agent 或来源 IP 的采集，不能据此还原访问轨迹。

回退 `0021`：升级前停写并取得 `0020` 一致快照，单独备份匹配密钥；需要回退时先停写并保全当前库，再用 **`0020` 二进制、升级前快照和原密钥在新目录恢复**。逐笔核对快照之后的钱包、Key 额度、已确认及未决消费，并复核撤销/停用后才可重新开放。不要在新库上原地降级、以换请求号重发或把恢复旧快照当作冲销。本轮验证向前升级，不宣称已演练带真实流量的 `0021 → 0020` 回退。

**`0020` 升级与未决消费核对。** 升级前停写，保存 `0019` 的一致快照并单独备份匹配的密钥。新增的 `message_calls` 从空表开始，不推算、复制或重放旧消费；旧 PostgreSQL 用户记录和账号管理 JSON 的导入路径均不变。升级不开放收费端点，也不将历史候选库标记为可消费。

对事故库先保全一致快照，再在只读副本上查：

```sql
SELECT id, state, created_us FROM message_calls WHERE state <> 'settled' ORDER BY created_us, id;
```

- `sending`：本地没有可靠计量，不能由超时推断供应商是否已处理；保留占用与请求标记。用请求时间、账号和供应商侧证据人工核对。没有证据就留待核查，不换号重发，不删行、不手改金额或解冻。
- `metered`：上游已回报计量。启动时按固化的 v1 价格重算并核对金额，再只补本地事务；收费开关关闭也会补账。若核价不符或存储失败，服务停止启动，保留原始证据，不跳过错误上线。
- 如需退回 `0019`，停止新旧进程写入，保留故障库；在**新目录**用 `0019` 程序、升级前快照及匹配密钥恢复。逐笔对账快照后的消费（含未知上游结果）、余额、额度、授权和撤销，再决定是否重新开放。旧快照不能自动冲销已交付消费或恢复已撤销 Key。

| 项目 | 已实施 | 尚缺的证据 |
|---|---|---|
| 原生收费文本请求（`0020`） | `0019` 升级保留已有钱包流水。新请求保存关联号、请求标记、账号、费率和计量，不存请求/回复正文或上游密钥。结算后可按调用 ID 核对消费事件，按个人 Key 与请求标记核对钱包流水。 | 当前仅验证固定价普通钱包和单模型。历史消费明细、完整价目、订阅、未知消费的运维处置与审计未完成；不得把旧站流量切到此服务。 |
| 钱包扣款（`0019`） | `0018` 升级只新建赠金批次和钱包消费流水表及索引；不把已有的赠金余额拆成虚构批次，不重放消费，不改变安装来源或账号 JSON。经核对固定版 `user_wallet_repo.go`，扣款只使用实际批次，按 `created_at, id` 依序扣，剩余扣充值，冻结与累计充值不动。 | 历史批次、冻结明细、旧流水与请求去重归档尚未迁入，旧库不能开放收费。回退须停写，使用 `0018` 程序、升级前一致快照及匹配密钥在新目录恢复；逐笔对账快照后的交易、撤销与额度，不直接降级或删除流水。 |
| 首条上游 POST 的放行边界（`0018`） | 增加安装来源标记、按用户和分组记录的分钟请求计数及分组索引。只有 `0018` 以后的原生首次安装会在安装事务内标记为已知默认策略。旧安装原地升级、离线生成的候选库均不会自动开放上送；原账号、余额、面板、额度查询不因此改变。 | 候选库还缺完整的平台额度、用户分组 RPM 覆盖及上游调度策略；在这些数据可重核前不能开放模型流量。回退使用 `0017` 程序、升级前一致快照及匹配的独立密钥，恢复至新目录；先核对期间的 Key 撤销、钱包和窗口变化。不能靠手改标记、关闭最低余额或重置计数放行。 |
| 分组转发规则与订阅窗口（`0017`） | 新的 `build-candidate` 从已核对的源分组行读取 `model_forwarding`，与面板可见配置分列保存；不向客户端公开转发目标。升级不会修改余额、Key 或窗口。已知原生默认组初始化为空规则；未保留源规则的旧候选组保留为未知，访问专用目录返回 503，须从同一来源重新生成候选库。首次鉴权后的窗口维护是运行时写入，不是迁移动作。 | 迁移前记录旧站时区并保留一致快照与独立密钥。回退用 `0016` 程序、升级前快照及匹配密钥恢复到新目录，先核对期间的授权、撤销、用量及窗口变化，不能直接恢复已撤销的 Key 或滚回授额。目录正确不证明模型选账号、实际转发或扣费正确。 |
| 未分组 Key 策略（`0016`） | 从 `0015` 升级仅新增布尔设置 `allow_ungrouped_key_scheduling`，新库和升级库默认关闭，不改 Key、钱包或计量值。离线访问演练及候选库从同一旧 PG 快照取该设置，仅源值为 `true` 字符串时开启。管理员修改有效值时记录审计。 | 目前约束用量查询；未验证消费、其他准入配置或生产切换。回退时先停写，用 `0015` 程序、升级前一致快照和匹配的独立密钥恢复到新目录；核对快照后的停用、撤销与授权变更，重做撤销或轮换后才可开放。不可直接原地降级或让旧快照复活已撤销的 Key。 |
| 可重启的面板候选库（沿用 `0015`） | `build-candidate` 使用已核对的源快照和加密暂存，在独立内存库还原面板用户、五项金额、分组、授权、订阅、倍率输入和个人 Key；不重放交易、不搬迁旧会话。要求有活跃的迁入管理员，关闭安装入口。只在校验快照和独立密钥后发布一个新目录；不会覆盖或激活待迁库。 | `0015` 的副本不含支付订单；从 `0044` 重新构建的候选库另含管理员订单及审计的只读字段，但不能执行支付。完整准入策略、第三方身份在线绑定、上游账号池、生产容量和切换仍须单独验收。 |
| 旧个人 API Key（`0015`） | `check-keys` 对已暂存用户和分组只读预检，`stage-keys` 按原 UUID 和原所有者保存加密行并对账。未删除凭据的 HMAC 与原生个人 Key 使用同一查重算法；已删除记录在 PostgreSQL 查询内去掉凭据，不生成查找索引。兼容分组不能无损表示、IP 规则非法、与原生 Key 冲突或暂存内容被改动时不覆盖。`rehearse-keys` 在独立内存库恢复用户、授权、原凭据和用量，只开放本人的列表和详情。 | 不激活持久目标，不搬迁旧网关会话、按 IP 的历史明细或所有用量日志；授权页面看见旧 Key 不代表已验证生产网关准入、限额或扣费。 |
| 迁入用户的可选组与倍率（无新增 SQL 迁移） | `rehearse-access` 在独立内存库去掉安装自带的默认组、等级和指派，按旧 UUID 还原公开/专属组、显式授权、活动与归档订阅。分组关系须逐行匹配既有加密暂存；规则、档位、本人指派、近 30 日起的正消费与个人折扣额度从同一只读 PG 快照读取。恢复原库后仍能复演，退出不回写待迁库。 | 已证明普通用户在原 Key 表单可见和可选的数据，不是持久发布、个人 Key 导入、历史消费流水迁移或网关扣费。源站角色、动态规则和消费规模的完整生产验收仍待进行。 |
| 旧用户隔离登录（无新增迁移） | 只读 PG 快照和待迁 SQLite，逐行核对 UUID、有效邮箱索引、摘要、加密正文及五项期初余额。只把登录必需字段和余额投影到使用独立密钥的内存库；保留角色、禁用/归档状态、时间和限制，不转移旧会话。旧因子按用户 ID 重新加密，作废演练开始时及相邻的旧码时间窗。新库实际登录可读到已核对的期初余额，没有补建缺失的待迁钱包、补发金额或重放流水。 | 只验证隔离副本的密码与 TOTP。退出即丢弃，待迁库不用回滚。没有发布分组、等级、订阅、第三方登录或历史账务；没有验证旧站全部登录策略、大批量内存开销、真实双系统停写与防重放切换，不能据此启用生产登录。 |
| 第三方登录身份与渠道（`0014`） | `stage-identities` 读取与用户相同的只读 PG 快照，保留 `auth_identities` 和 `auth_identity_channels` 的原 UUID、所属用户/身份、来源、验证时间、签发方和扩展字段。完整行加密；索引用带密钥、区分身份与渠道的完整业务键摘要。按同源外键关联，不按邮箱或相似显示名合并。微信兼容键命中不同用户、渠道与父身份的提供方不符均阻止本批。 | 仅离线暂存已绑定的身份，不导入待完成的 OAuth 会话、通行密钥或历史身份关联决策，不启用第三方回调或签发新会话。预检对微信兼容键的歧义检查针对本次源快照；多来源联合激活仍需另行核对。 |
| 管理员显式账号备份 | 不新增数据库迁移。筛选导出读取同一个 SQLite 快照；按 ID 导出以显式范围为准，按首次出现顺序去重。原版无头 JSON 仅包含账号和关联代理，不含面板用户或内部 ID；不带代理时不输出 `proxy_key`。保护开关开启时必须有有效的同会话 TOTP 授权。已验证跨两个独立安装的文件往返，不需要复制源签名密钥。 | 备份文件是明文，不等同于加密 SQLite 备份。两种备份应分别保管；仍须保留原数据。原格式不包含完整组关系、内部 UUID、运行时调度状态或影子调度配置。备用代理若未被任一选中账号直接引用，不会连带导出，其关系不能据此重建。尚不能按隐私、订阅档位或运行时调度结果导出；未实现的筛选返回错误，不退回全量导出。 |
| 账号管理混合包 | `0013` 追加上游账号加密正文、组关系、导入回执，不改变 `0012` 的既有代理关联，不为旧关联行编造凭据。账号正文按记录 ID 绑定，加密密钥与查询标签密钥分离。适配无头及三种历史包头、版本 0/1。离线导入只读原文件，不连接上游。 | 不是旧平台用户激活或完整账号备份往返。回退需停写、核对升级后新增的数据，用 `0012` 对应程序、升级前一致快照及配套密钥恢复到新目录；不要在新库原地降级。 |
| 个人 Key 的用量与重试回执 | `0011` 为原生 Key 增加精确累计用量、三个窗口的值及起点。此前无网关消费，旧行初值为零，不增加任何账务流水。既有凭据、配置和回执保留。新创建请求记录不含 `key` 字段的原始响应元数据，旧版回执在首次编辑前补齐；重试只能从仍存在的本人 Key 读取凭据。 | 从 `0010` 升级已测，未迁移旧 PG Key 或历史用量。降级需用 `0010` 程序、升级前快照和匹配密钥恢复到新目录；先停写并核对之后的改组、停用、删除及额度变动，不直接原地降级。 |
| 本地个人 Key | 新增 `0010_personal_keys.sql`，不回改旧迁移。从 `0009` 升级保留原会话和分组，不为旧用户签发 Key。按独立派生密钥加密，绑定所有者及记录 ID；唯一索引与重试指纹使用 HMAC。删除会清空当前凭据密文和索引，释放自定义值。暂停写入后如需回退，使用 **0009 二进制、升级前快照和原密钥**恢复到新目录，先核对新增及已撤销 Key，不允许恢复旧凭据后直接切流。 | 只证明本地原生 Key 的面板管理与隔离恢复；未导入旧 PG 的 Key，未启用网关。恢复到删除前的快照会恢复当时的凭据，开放前须重放后续撤销或轮换。 |
| Vue 前端 | 从 `385a7400af04b522122bcf9343009d8519955719` 引入 frontend、上下游共用的两份合规原文及 MIT 许可证。保留组件图标的第三方许可。 | 页面存在不等于后台已实现；逐角色、开关和各页操作尚需对照。 |
| 服务安装 | 用 Rust/Axum 读取安装状态。SQLite 使用 WAL、FULL 同步、逐连接外键和有界连接池。首个管理员的 bcrypt 哈希及安装完成标记原子写入；失败可重试。 | 仅证明空库安装与重启留存，不是旧用户导入。 |
| 安装页契约差异 | Rust 只接受 `admin` 配置，不接收 PG、Redis 或监听地址。原安装页适配为管理员资料和确认两步，成功后无需重启。运行参数由部署配置提供。 | 老的自动安装脚本需调整请求体；删除外部存储连接控件不是删除业务模块。 |
| 旧平台用户 | 离线 `easyapi-users check` 在固定上游结构的隔离 PG 只读快照中核查用户、归档、身份冲突、密码格式及旧验证器，按八位小数核对充值、赠送、两类冻结及累计充值。`stage` 写入 `0006` 的隔离表，首次暂存 2 条、同源重跑新增 0 条，有新增又有冲突时整批回滚。 | 合成数据，不是生产盘点。仅核查密码格式，不证明旧密码已经可在 Rust 面板登录。分组、订阅与身份暂存另列；旧 Key 和流水仍未导入，未激活用户或变动实际余额。 |
| Rust 试用库升级 | 新增 `0002`、`0003` 迁移；已验证从仅有 `0001` 的合成库原地升级，不重置管理员或重新开放安装。会话按用户持久化，仅存刷新令牌摘要；签名密钥独立于数据库，以指纹核对。 | 这是 Rust 试用版本之间的升级，不是 PostgreSQL 迁移。恢复时需数据库及匹配密钥；缺失或错配不能启动。降级应恢复升级前的一致备份，不直接让旧程序读写新库；完整恢复演练仍待做。 |
| 期初余额 | `0007` 新增钱包表。原生用户通过外键与自己的钱包关联，升级时为已有 Rust 用户初始化零值（此前无正式钱包写入）。`prepare-wallets` 将同源、已核验暂存用户的五项金额写入单独的待迁记录；不与同 UUID 的本地钱包混用。首次准备 2 个、重跑新增 0 个，恢复副本也可重新核对。 | 此步不迁移历史流水、持有/冻结明细、订单或返利；没有向任何活跃用户充值。激活时还需校验归属、关联明细及全量账务，在同一事务内接管，不能用重放旧流水代替。 |
| 分组与订阅关系 | `0008` 新增 3 张离线表和同源用户索引。`stage-groups` 在与用户复核相同的 PG 只读快照中采集完整分组、显式授权、所有订阅行；不将失效、软删或重复订阅历史折叠成组 ID。读完源快照再持有 SQLite 写锁，按来源、表及业务主键认证密文，逐行回读、对照外键和总数；冲突不覆盖。 | 此处仅为**待迁记录**。不创建本地用户、上线组或订阅，不使分组对某人可用；等级、折扣依赖记录、订阅额度执行、可用组 HTTP 接口及账号 JSON 仍未验收。 |
| 密码登录与会话 | 原登录表单、当前用户基本资料、刷新、登出与全部撤销已实测。登录及 `/me` 已返回本人钱包的五项源金额、可用、透支和总额。仅后台模式下普通用户不能使用自助接口；不接收旧会话。 | 组、通知及第三方身份字段仍待接入。只读余额展示不是网关扣费、充值或钱包变更能力。 |
| 验证器与二次登录 | `0005` 从 `0004` 升级时，原会话不会获得 MFA 或敏感操作授权。新绑定密钥使用 XChaCha20-Poly1305 加密并绑定用户 ID。快照保留正式绑定，清除绑定中间态、临时登录凭据和会话授权。离线暂存已用 Go 合成样本验过旧 AES-GCM 格式：有正确密钥时转换并封存在新密文内；缺失或错误密钥拒绝该批。 | `stage` 不写 `totp_factors`，不能凭暂存结果声称旧用户已能双因素登录。全局开关不能使既有用户退回纯密码登录。没有实现邮件验证码发送或验证。 |
| 设置与权限 | `0004` 新增设置及变更记录表；`0005` 增加 TOTP 及敏感操作开关。管理页面 JWT 需校验实时角色，变更仅记录字段名。使用说明支持编辑、发布、关闭、读者访问和重启留存。 | 设置接口只支持 README 所列字段，未知字段整包拒绝。后台敏感操作开关已接入会话级授权；远程备份、管理 API Key 和 WebSocket 鉴权仍待实现。 |
| 本地快照 | SQLite 在线备份 API，源库只读；备份与还原均不携带可用的面板会话。校验后才发布结果，禁止覆盖已有库；旧库和签名密钥分开保管。 | 限已验证的本地 SQLite 格式。远程备份、S3、计划任务、业务对账及真实切流回退未验收。 |
| 代理 JSON 导入 | `0012` 新增代理、键索引及账号归属/代理关联表。管理员在原代理页导入；代理用户名和口令按记录 ID 加密，复用索引和文件引用仅保存 HMAC。同批错误行不影响成功行，数据库故障整批回滚。SQLite 重启和隔离恢复后，合成口令仍可由授权管理员读取，快照中未检出其明文。 | 此入口不创建上游账号或平台用户。账号页混合包、显式导出在 `0013` 另测；独立代理页导出、联网探测与调度尚未验收。降级须先停写并对账，在新目录用 `0011` 程序、升级前的快照及匹配密钥恢复；旧版本不能保留升级后新增的代理。 |

**切换结论：不具备生产切换条件。** 当前 SQLite 文件不能替换原库。不将浏览器能打开的旧页面或程序启动成功计为业务等价。后续在最终演练中记录源版本、匿名计数与分桶对账、失败项、回退演练及签收结论；不保存凭据和明细个人数据。

**`0015` 回退。** 升级前用 `0014` 程序备份目标库，并分开保管配套密钥。升级只增加离线表、索引和可空的最近使用时间，不为已有 Key 编造历史。需回退时停止写入，用 `0014` 程序、升级前的快照和匹配密钥恢复到新目录；核对快照之后的删除、停用和额度变更，不能让旧快照复活已撤销的 Key。保留固定来源副本供重跑，不原地删表降级。

**`0014` 回退。** 两张新表默认为空；从 `0013` 升级不会改写原用户、会话或已暂存资料。退回时先停写，核对升级之后的业务变动；用 `0013` 二进制、升级前的快照及其密钥恢复到新目录。旧版没有新增身份暂存表，要保留旧 PG 只读副本供再迁移，不原地删除迁移或覆盖新库。

**混合包重跑与冲突。** 在 24 小时回执窗口内，同一管理员、相同有序内容和相同开关重跑复用原回执；换显式请求键视为新的操作，原键改载荷返回 409。跨批若平台、类型和清理后的完整凭据对象完全匹配，不按名字覆盖。先按行号核对原文件，去掉已存在的行，只提交修正项；确需另建时单独提交已核对的行，显式指定 `confirm_existing_credentials: true`。该选项仅在管理 API 提供。凭据轮换或对象内容变化不能依靠此规则识别同一上游身份。未知嵌套字段保留在密文中，常规列表不透传；短暂的登录残留与系统管理的探测状态不还原。授权导出的合成账号在新库可还原本次所测字段；导入成功不代表平台专用校验、调度或实际转发已兼容。

**备用代理的迁移边界。** 原导入器只向前查找已经存在的代理名。若备用链全部被所选账号直接引用且名称唯一，Rust 按备用项优先输出，不依赖 UUID 的先后。不会额外收集未选中的备用代理或口令。备选不在包中、备用名称重复或互相引用形成环时，不能把 JSON 当作无损备份；在空目标先试导，逐行核对 `errors` 以及目标代理的实际备用关系，保留源库和快照。

**`0009` 线上分组。** 新增独立的本地分组、用户授权、订阅、等级和用量读取所需的表；空库与 `0008` 升级均有默认公开组和基础等级。升级为原生未归档用户分配基础等级，不将暂存用户、分组、历史订阅或授权自动发布，不补记消费。在线接口使用本地正式记录；将旧库的权限、等级、用量及默认组安全接管仍须另行对账。回退时使用 `0008` 二进制、匹配密钥和升级前的一致备份恢复至新目录；回退前单独核对升级后的所有写入。

**`0007` 回退：** 升级前用 `0006` 对应二进制制作一致备份，独立保管原密钥；如需退回，用相同旧版本恢复该备份到新目录。旧快照不含升级后准备的期初余额，不让旧程序直接打开新库。

**`0008` 回退：** 使用 `0007` 程序在升级前创建快照并独立保管密钥。回退时用原版本在新目录恢复；恢复点之后的暂存记录需重新导入。如果升级后已有其他业务写入，先停止写入并对账，不直接覆盖运行库。

**暂存及回退边界。** `0006` 只新增 `legacy_user_stage` 和索引；`0005` 升级不会默认激活用户或改变会话权限。临时文件和 SQLite 中的用户正文按行加密并绑定来源与用户 UUID，另存 UUID、密钥化的内容摘要和活动邮箱索引。暂存不接触生产源库；源选择应是可信的只读隔离副本。已用本机备份及恢复命令验证密文不变、匹配密钥可再次核对，错配密钥拒绝。恢复运行目录和当前库须分开；回退到 `0005` 时用旧版本与配套的升级前快照、匹配密钥，不在新库上手动删除迁移记录。
