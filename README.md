# EasyApi

EasyApi 使用 Rust 和 SQLite 0461，兼容固定版 EasySub2api v0.0.103。**运行平台仅保留 OpenAI**，创建分组无需选择平台。旧平台和 Composite 仅保留历史数据、授权备份与对账，旧 Key 不自动重绑。支持模型映射、共用协议与自定义端点。下文多平台说明为历史记录。

本地已用真实订阅账号验证 `gpt-6.2-sol` 低推理强度的[流式文本、单笔结算](docs/test-report.md#docker-26-真实个人-key-计费复测)和[管理员连接测试](docs/test-report.md#docker-26-真实订阅连接测试)。Live 成功建会、控制与结算仍缺设备证明和生产接入，暂不建议切换生产流量。[交付进度](docs/rewrite-plan.md#项目交付进度) · [迁移验收](docs/migration-report.md) · [测试记录](docs/test-report.md) · [页面清单](docs/page-inventory.md) · [开发规范](AGENTS.md)

[整合回归在 Docker 27 完成，29 为同一后端及连接弹窗样式复测](docs/test-report.md#2026-12-17-openai-连接弹窗与-docker-27-至-29)。本地 Docker 回归需要当前镜像和升级前的 0460 镜像、Docker Compose、Python 3、Node.js、Playwright、Chrome 及前端锁定依赖（含 `ws@8.19.0`）。按环境设置 `NODE_PATH` 和 `CHROME_BIN`。在仓库根目录运行以下命令。

```sh
python3 scripts/check-openai-acceptance.py easyapi-next27-check:local easyapi-0460-check:local
```

脚本固定两个本地镜像 ID，在一次性站点运行 28 组检查，包括 OpenAI 回归、退役路由、账号目录与编辑归档保护、双宽度页面、安装恢复、保护、HTTP 和 WebSocket 计费及 18 组管理操作。管理操作默认并发 2 组，资源有限可加 `--jobs 1`。加 `--only setup` 单测安装恢复，或 `--only supplemental` 单测目录、编辑归档、保护与三种 WebSocket 场景。脚本不读取常驻卷，也不调用真实模型。真实账号、外部 Live 与全量迁移另行验证。

同为 SQLite 0461 的前后两个本地版本可单独验证原页面操作。使用以下命令跑 13 组，覆盖个人 Key 停用与重启、受保护账号的连接测试、账号批量编辑、代理创建与恢复、公告管理及发布。需要 `sqlite3`、本地 Node 22 夹具镜像和上述浏览器依赖。这里的第二个镜像用于同版本快照回退，不能换成 0460。

```sh
python3 scripts/check-openai-acceptance.py easyapi-next27-check:local easyapi-next26-check:local --only operations
```

管理员在账号菜单中选择“测试连接”可测试未保存身份种子的 `session` 订阅账号。普通文本请求保留完整性检查。`POST /api/v1/admin/accounts/{id}/test` 的订阅文本请求可额外指定 `reasoning_effort`，例如 `low`。原页面不指定时沿用默认请求。桌面和手机端的拒绝、错误提示和重试可用 `node scripts/check-openai-protected-probe.cjs easyapi-next29-check:local` 离线复测。脚本只使用合成账号，首次请求走容器内后端，重试时由浏览器回放成功事件，真实联网结果单列。

**随父账号恢复 Spark 影子账号。** 对按同一旧库快照构建、包含 0391 或更高版本影子账号清单的候选库，管理员可运行 `python3 scripts/import-account-backup.py --include-linked-shadows --check-target TARGET_URL accounts.zip`。工具使用 `EASYAPI_IMPORT_SESSION`，分别输出父、子账号预检数量。正式导入时去掉 `--check-target`，保存输出的源、目标 UUID 用于对账。ZIP 需包含父账号文件，原页面的单独 JSON 导入仍可照常使用。[迁移说明](docs/migration-report.md)

**旧客户端的安装连接检查（可选）。** 使用 Compose 时，设置 `EASYAPI_BUILD_FEATURES=setup-diagnostics` 重新构建，并按需设置 `EASYAPI_SETUP_PG_TARGET`、`EASYAPI_SETUP_REDIS_TARGET` 为各服务的单个 `主机:端口`（IPv6 使用 `[地址]:端口`）。未安装时，原请求可对相应目标验证既有数据库连接。凭据来自当次请求。PostgreSQL 支持原四种 SSL 模式；服务环境配置了 `PGSSLCERT`、`PGSSLKEY` 或 `PGOPTIONS` 时会拒绝该检查。Redis TLS 使用系统信任的证书。默认构建使用两步 SQLite 安装页。

**管理员 → 订阅管理 → 已有订阅的批量操作（阶段 0069）：** 保留原勾选栏的调整期限、重置配额、撤销和恢复。每条订阅独立提交，弹窗列出失败原因，列表只保留失败项的勾选。未收到响应时可从原弹窗用同一确认键重试；不要改参数或换新键重发。此流程不同于下方的批量分配。数据库升级至 `0064`，既有迁入站点需另核对旧站回执，见[迁移说明](docs/migration-report.md)。

**管理员 → 订阅管理 → 分配订阅（阶段 0067–0068）：** 原弹窗可为一名用户分配，也可勾选批量模式为最多 100 名用户分配同一订阅组和期限。无同平台阻塞时直接开通，有阻塞则排队，已有阻塞和待项时报告冲突；这两种分配都不发重置卡。批量提交后弹窗只留下失败者，可以单独重试。若请求中断、未收到结果，先查订阅及待激活列表，不要整批重发。数据库沿用 `0063`。

**管理员 → 订阅管理 → 通用额度重置（阶段 0066，无新增迁移）：** 保留原 `POST /api/v1/admin/subscriptions/:id/reset-quota`，请求可选择日、周、月窗口，至少一个为 `true`。只清零选中的用量并重置对应窗口起点，不改变未选窗口、订阅期限或重置卡；省略的布尔字段按 `false` 兼容处理。原页面的周限额按钮仍走独立批量接口，未新增 UI。

**管理员 → 订阅管理 → 调整期限（阶段 0065，数据库 `0063`）：** 原行操作可延长或缩短一条订阅。未到期从原期限算，已到期只能从当前时间延长；不重置用量，也不发卡。原页面本身不发幂等键，请勿自动重试无键请求。旧站候选须先核对历史调整回执，见[迁移记录](docs/migration-report.md)。批量调整仍单独验收。

**管理员 → 订阅管理（阶段 0064，数据库 `0062`）：** 在原页面勾选订阅后使用「发放重置卡」，为每条订阅设置相同的数量与有效期。发卡不重置用量、不续订；过期和暂停的订阅可收卡，撤销的订阅不再收卡。旧站需先对账发卡历史与确认记录，见[迁移报告](docs/migration-report.md)。

**管理员 → 订阅管理（阶段 0063，数据库 `0061`）：** 原页面支持单条或勾选多条「直接重置周限额」。不消耗卡、不影响日／月用量；混合批次逐条显示成功和失败。已迁入旧站的实例需要先核对同源的历史确认记录，不能仅升级表结构就开放这项写操作。[迁移及回退说明](docs/migration-report.md)。

**管理员 → 订阅管理（阶段 0062，数据库 `0060`）：** 原页面可撤销、恢复单条订阅。撤销保留期限、用量和卡，恢复不会续期或补发卡；已有冲突权益时拒绝恢复。其他批量操作、手工分配、发卡和通用额度重置仍在重构范围内。

**管理员 → 订阅管理（阶段 0061，数据库仍为 `0059`）：** 原列表可按用户、分组、平台和状态筛选，显示实际卡数。「全部」包括已撤销记录，按 ID 的详情接口则不返回已撤销记录。此阶段只接回查询，不代表原页面上的写操作已可用。

**我的订阅 · 自然到期（阶段 0060，数据库 `0059`）：** 服务启动及之后每分钟检查一次。旧订阅仍有效时，即使已暂停，也会保留期限并推迟新权益；到期后才发放。与手动确认共享同一笔发放事务。**迁移演练请在副本上启动服务**：已核对来源的候选库即使无人登录、订阅菜单已关闭，也可能被后台写入。管理员手工发卡、撤销及提醒邮件仍单列验收。

**我的订阅 · 立即激活（阶段 0059，无新数据库迁移）：** 普通用户或管理员可在原页面确认激活**自己的**待项。确认会放弃同平台仍有效的旧期限（包括暂停中的订阅），开通目标订阅，并按约定补发尚未发过的卡。取消不改变订阅。

**我的订阅 · 使用重置卡（`0058`）：** 沿用原确认弹窗。确认一次消耗一张有效卡，只重开周额度窗口，不重置日／月用量。同一个有效请求键重发不会重复扣卡；两次独立确认仍算两次操作。旧站候选库还须核对用卡请求记录，只有发卡账本时仍不能扣卡。详见[迁移说明](docs/migration-report.md)和[测试记录](docs/test-report.md)。

**我的订阅（`0057`）：** 原页面读取本人的订阅、重置卡余量与到期分布，以及待激活记录。页面读取不发卡、不消耗卡、不激活订阅；这些操作仍在重构范围内。迁移工具新增 `reset_card_audit`，只统计旧站已发卡账本；旧站用户与上游账号 JSON 仍分别导入。[迁移说明](docs/migration-report.md)列明何时需要重新构建候选库。

**旧站订阅记录（`0056`）：** `check-history` 和 `build-candidate` 新增 `pending_subscription_audit`，报告待激活、已激活、已取消的记录数。`reset_card_count` 是这些记录上约定的卡数合计，不是旧站已发卡数。迁移本身不会开通或延长订阅。已有 SQLite 候选仅升级不会获得这份历史，见[迁移记录](docs/migration-report.md)。

**我的订单（`0048`）：** 原 `/orders` 页面可按状态查看本人订单，删除已取消且库存、冻结检查通过的订单。用户删除也从管理员列表隐藏，有独立的用户审计，不触发退款。页面按旧渠道的退款资格显示工单入口；实际受理工单和真实退款仍未接入。旧 SQLite 候选库不会自动获得旧站的访问策略和退款渠道名单，升级方法见[迁移报告](docs/migration-report.md)。

**库存对账（`0049`）：** 旧库迁移报告新增 `stock_inventory_audit`，可核对套餐冻结数、订单预留数及缺少套餐的预留记录；只核对，不会释放库存或更改订单状态。查看[差异定位及回退方法](docs/migration-report.md)。

**离线待支付订单取消（`0050`）：** 在原订单页面/API 入口基础上，用户本人和管理员都可取消已核对、且 `payment_type` 与 `payment_trade_no` 为空的 `PENDING` 订单；取消在 SQLite 写事务中记录事件，并释放该订单对应的库存预留和钱包冻结。付款时间、完成时间或渠道字段已有值时返回 503，保留待处理状态，不假装完成渠道查单。真实支付渠道查询、付款通知、迟到回调、退款和履约重试仍未接入。

**管理员订单归档（`0047`）：** 原订单页的「删除」保留为软删除。已确认合规的管理员可以归档已取消、未占用库存、且没有冻结款或冻结款已对该用户释放的迁入订单。归档只隐藏订单并记录操作者，不改变余额，不发起退款。旧候选库仅原地升级不会补齐冻结和库存证据；参见[迁移与回退](docs/migration-report.md)。

**管理员首次进入面板（`0046`）：** 安装、由旧版 SQLite 升级或从旧 PostgreSQL 新建候选库后，每位管理员须在原中英文合规弹窗确认当前版本，才能使用管理 API，包括订单查询、账号导入和设置修改。登录和普通用户功能不要求此确认。迁移授权 `--include-admins` 不能代替本人确认；备份恢复与回退注意事项见[迁移报告](docs/migration-report.md)。

`0044` 接入管理员订单列表、筛选和带审计记录的详情。`0045` 接入原订单入口使用的支付配置读取：管理员看旧站总开关，普通用户还受旧站用户可见开关限制。v44 候选库原地升级后仍可保留原订单，但不会自动补出支付配置；需用同一只读 PG 和原暂存资料在**新目录**重新构建。只恢复显示设置和 Stripe 公钥，不迁移渠道私钥，不开放支付设置写入、取消、重试或退款。见[迁移步骤和回退边界](docs/migration-report.md)。

`0043`：恢复库的余额历史和积分变动现在同时读取迁入交易和本地管理员流水。不重放旧账、不改变实际余额，也不开放旧库调账或网关扣费。升级前请留存一致备份及匹配密钥；遇到新旧流水共用同一交易 ID 时升级会停止，处理方法见[迁移报告](docs/migration-report.md)。

原 `/admin/users` 列出未归档用户（含停用用户），归档弹窗只列出软删除记录（`0030`）。`0031` 接入弹窗的“恢复”：不改变停用状态，不重新签发 Key 或会话。邮箱已被另一账号使用或绑定时拒绝恢复。旧候选库仅升级表结构不会补齐管理资料或邮箱身份归属；请从同一只读来源重新构建到新目录。

`0032` 接入管理员按 UUID 读取用户详情。当前和归档列表均按本页用户返回专属分组倍率；原用户页不新增倍率列。默认详情不返回归档用户；原用量页面以 `include_deleted=true` 回显历史用户的邮箱，不读取倍率。旧候选库若缺少同源的倍率迁移记录，两个列表和默认详情返回 `503 USER_DIRECTORY_INCOMPLETE`；从同一只读来源重新 `build-candidate`，不要手工补来源记录。这里返回的是静态配置，不是账单实际使用的倍率。

`0033` 接入管理员分组目录。原用户页可按授权组或个人 Key 绑定组筛选；后者也可选停用组。「授权分组」保存会替换该用户的显式授权集合，不会修改分组本身或已绑定 Key 的组 ID。旧候选库只升级结构不会得到管理定价和路由，新建候选库及授权写入的回退注意事项见[迁移记录](docs/migration-report.md)。分组增删改和通用用户编辑仍未完成。

管理员可在「分组管理 → 排序」拖动活跃分组并保存。处理一批排序时，任一目标不存在或已软删除，整批不生效。该操作不需要新的数据库迁移，也不改变组权限。

`0034` 接入原分组行的「复制」按钮：副本默认停用，保留合格成员的组内优先级，不复制用户授权、订阅或 Key。同一操作在响应丢失后重试不会多建一组。已有旧站候选库不能仅靠升级补齐原分组有效期；升级前快照和重建步骤见[迁移报告](docs/migration-report.md)。

`0035` 接入管理员删除分组，保留原确认弹窗。绑定到已删分组的个人 Key 不会改为无分组 Key。旧站候选库需从同一来源重建并核对复合路由后，才能执行删除；升级和误删恢复见[迁移报告](docs/migration-report.md)。

`0036` 接入原 `/admin/users` 编辑表单的邮箱、密码、用户名、备注、角色、并发和 RPM；用户启停及授权分组同样按 UUID 校验。开启敏感操作二次验证时，提升其他用户的角色必须由当前管理员会话完成验证。余额不是这个接口的写入字段。原生 Docker 与浏览器专项：`python3 scripts/smoke-setup.py --user-edit`。等级规则、自定义属性和单独的余额调整尚未验收。

管理员可在复合分组的原「模型路由」弹窗中管理和预览规则。预览不调用供应商、不收费。原生安装的 Anthropic `count_tokens`、非流式文本 `messages` 和 OpenAI 直连文本 Responses WebSocket 已接入同一套规则。收费仍默认关闭，其他平台和协议仍在重构范围内。

## 本地运行

从仓库根目录执行 `docker compose up -d --build`，打开 `http://127.0.0.1:18080/setup`。首次安装会创建测试管理员，请勿公开未初始化的实例。数据存放在本项目的 `data` 命名卷；`docker compose down` 会保留卷。可通过 `EASYAPI_HOST_PORT` 更换宿主端口。

本机开发可用 `cargo run --locked`，默认监听 `127.0.0.1:8080`，数据库在 `data/`。前端执行 `pnpm --dir frontend install --frozen-lockfile --ignore-scripts` 和 `pnpm --dir frontend build` 后，设置 `EASYAPI_WEB_DIR=frontend/dist` 即可让 Rust 提供页面。`EASYAPI_DATA_DIR` 可指定新的隔离数据目录。

`python3 scripts/smoke-setup.py` 在随机 Compose 项目和空卷中执行测试，结束只清理本次测试资源。`cargo test --locked --workspace` 执行后端测试。浏览器验证可运行 `node scripts/check-setup-ui.cjs`，需要 debug 二进制、已构建的 React 前端、可解析的 Playwright 包及 Chromium（可设置 `CHROME_BIN`）。

会话签名密钥默认首次启动生成，位于数据卷的 `easyapi.sqlite.session-key`，与数据库分文件保存。也可在首次启动前设置 `EASYAPI_SIGNING_KEY_FILE` 指向权限为 `0600` 或 `0400`、进程可读的 32 字节随机二进制文件（容器需挂载并传入环境变量）。恢复时使用匹配的密钥，不要把密钥放入仓库或报告。`node scripts/check-setup-ui.cjs --login` 验证登录及页面刷新；仪表板的业务数据尚未接入。

管理员可在原 `/admin/usage-guide/settings` 编辑并发布使用说明，登录用户在 `/usage-guide` 阅读。`node scripts/check-setup-ui.cjs --guide` 验证真实表单、发布、前端渲染和重载。设置接口目前支持站点名称、副标题、仅后台模式、指南开关和正文，以及 `totp_enabled`、`step_up_enabled`；包含未支持字段的保存请求会整体拒绝。

开启站点 TOTP 后，可在原 `/profile` 通过当前密码绑定验证器。绑定或解除绑定会注销旧会话；重新登录时，已绑定的用户还需输入验证器的新验证码。已用过的验证码不能重复使用，请等下一组数字。关闭站点绑定入口不会取消既有用户的二次登录要求。开启敏感操作保护需管理员本人已绑定验证器，关闭保护需在同一会话完成最近 15 分钟内的二次验证。邮件验证模式和旧用户激活尚未完成。

## 在原代理管理页导入备份

在 `/admin/proxies` 点击“导入”，选择原项目导出的代理 JSON 文件。弹窗显示新建、复用和失败数；部分失败时关闭弹窗即可刷新列表。错误中的 `#N` 是 `proxies` 数组内从 1 开始的行号，不含原始口令。此入口不处理包里的 `accounts`，也不会探测导入的地址。

导入后可在代理行点击非零账号数，按名称和备注核对关联账号。若代理行仍在、但创建账号或备用代理的选择器里找不到它，先检查其状态是否为启用；两个选择器都不会列出已停用代理。选择后点取消不会改变账号绑定或备用关系。

## 在原账号管理页导入备份

管理员打开 `/admin/accounts` → “更多操作” → “导入”，可同时选择多份含 `proxies` 和 `accounts` 数组的 JSON。代理可以放在另一份文件中。缺代理的账号会按合并后的账号行号报错，关闭弹窗即可看到其余成功行。按原顺序重交同一批文件，同一管理员在 24 小时内获得首次回执；回执中的“新建”不是本次又新增。此流程不创建面板用户、不验证上游服务能否使用。

同一菜单的“导出”可按勾选的账号，或未勾选时按当前受支持的筛选条件下载 JSON。默认带关联代理；不带代理时也会去掉账号里的代理引用。**文件包含原始账号凭据，带代理时还可能包含代理口令**，请先启用敏感操作保护，下载后加密保管，勿上传到工单或仓库。超出单包 8 MiB 或账号与代理合计 10,000 行时，缩小选择范围分批导出；不要丢弃原备份。具体不在此格式中的数据见[迁移报告](docs/migration-report.md)。

## 旧平台用户：预检、暂存、期初余额与分组关系

在隔离副本中运行；**这些命令不会创建可登录用户、启用管理员、改变可用余额或生成充值流水**。账号管理页导出的账号/代理 JSON 是另一种数据，不传给此工具。默认面板镜像不含迁移 CLI，也不要求 PostgreSQL。用以下命令在本机单独构建：

```sh
cargo build --locked --features legacy-postgres --bin easyapi-users
target/debug/easyapi-users check /path/to/test/easyapi.sqlite
target/debug/easyapi-users check /path/to/test/easyapi.sqlite "$SOURCE_UUID"
target/debug/easyapi-users stage /path/to/test/easyapi.sqlite "$SOURCE_UUID"
target/debug/easyapi-users prepare-wallets /path/to/test/easyapi.sqlite "$SOURCE_UUID"
target/debug/easyapi-users stage-groups /path/to/test/easyapi.sqlite "$SOURCE_UUID"
target/debug/easyapi-users stage-identities /path/to/test/easyapi.sqlite "$SOURCE_UUID"
```

- 来源：在私有环境中设置 `EASYAPI_LEGACY_PG_URL`，连接从可信备份恢复的隔离 PostgreSQL，使用只可读 `public` 相关表的专用非特权角色。非本地连接强制验证服务器证书及主机名；回环 IP 或 Unix socket 的明文测试需显式 `sslmode=disable`。支持 v0.0.103（`895bbb145`，333 条）及 v0.0.89（`385a740`，332 条）的完整迁移链。`source_revision` 表示匹配的兼容基线。记录增减或校验和不符时拒绝迁移，不要修改源迁移记录来绕过检查。
- 如果有已绑定的旧验证器，设置 `EASYAPI_LEGACY_TOTP_KEY_FILE` 为上游 TOTP 加密密钥文件（64 位十六进制文本，只允所有者访问）；不要提供用户的验证码或种子。`stage` 还需目标库自己的 32 字节二进制签名密钥：默认数据库文件名加 `.session-key`，自定义路径用 `EASYAPI_SIGNING_KEY_FILE`。两类密钥不可互换。
- 目标必须是当前 Rust 版本已建好结构的可信 SQLite 文件。`check` 不写业务数据，报告身份、冲突、五项定点金额总计和部分关联表行数。`stage` 自行重复预检，用固定非零 `SOURCE_UUID` 标识同一个来源实例；该值由操作者首次指定并保管，重跑不要更换。有管理员时先核对报告，再明确加 `--include-admins`。不提供这个参数不会跳过管理员继续写入。
- 若要在暂存前核对同一来源的既有记录，使用带 `SOURCE_UUID` 的 `check`。它需要与 `stage` 相同的目标密钥和管理员确认参数，使用只读目标连接。`user_stage_check.new` 表示可单独新增的用户数，整批预测新增数见 `would_insert`。存在暂存冲突时后者为 0；预检的 `changes_written` 始终为 0。只有前置检查通过后才输出这组计数。
- 相同输入重跑零新增；发现冲突不覆盖，整批回滚。退出 `0` 表示该子命令通过，`2` 表示有数据问题或待确认项（看 JSON `issues`），`1` 表示环境、版本、权限或完整性错误。暂存含敏感密文，应使用受控目录及加密介质，并留足临时文件、SQLite 和 WAL 空间；整批写事务期间会占用目标写锁，不在营业实例演练。大规模输入的耗时和容量上限尚未测定。
- `prepare-wallets` 使用与 `stage` 相同的来源 UUID、只读旧库和密钥；含管理员的批次同样需显式 `--include-admins`。它复核源用户与暂存密文，对每个用户的充值、赠送、两类冻结和累计充值写入**待迁期初余额**，逐户回读后与源快照独立汇总比对。`wallet_openings` 计数单位是钱包，不是用户记录或充值笔数。与 `stage` 中的加密个人资料不同，金额为 SQLite 中的定标十进制文本；数据库、快照和导出的汇总报告应视为敏感数据。未接管或激活这些钱包，不能在面板上使用。

- `stage-groups` 同样要求先用 `stage` 暂存相同来源的完整用户集，并沿用相同的管理员确认选项。它加密暂存 `groups`、`user_allowed_groups`、`user_subscriptions` 的完整行（包括归档订阅），核查同源用户、分组及可空分配人外键；不会把数据发布到面板或赋予权限。`linked_rows` 为各源表行数，`group_stage` 合计三类记录的处理数，不是获授权用户数。已有数据与来源不一致时保留原库，不覆盖。单行的旧库 JSON 表示超过 1 MiB 时整批拒绝。

本地面板的密码登录、双因素登录和 `/api/v1/auth/me` 返回当前登录用户的实际钱包摘要，沿用原版 UI。接口返回 JSON 数字；核账使用 CLI 的定标字符串，不使用浏览器浮点数或页面四舍五入后的显示值。

**用原密码和验证器试登录（仅隔离演练）。** 在 macOS/Linux 上，对已经完成 `stage` 和 `prepare-wallets` 的同一份测试数据运行 `easyapi-users rehearse-login /path/to/test/easyapi.sqlite "$SOURCE_UUID"`。来源含管理员时仍需明确加 `--include-admins`。旧 PG 与待迁 SQLite 都只读；整批用户内容和五项期初余额一致后，程序才在单独的内存库中创建可试登录的用户。不会写回或接管待迁钱包，不创建充值流水。演练复制目标面板的仅后台登录限制，不迁移旧站的全部准入策略。

成功时 stdout 第一行 JSON 的 `socket` 指向私有目录内的 Unix 套接字。只提供 `POST /api/v1/auth/login`、`POST /api/v1/auth/login/2fa`、`GET /api/v1/auth/me`，不提供安装、管理或转发接口，不监听 TCP。`last_step` 是已作废的最后一个验证码时间步：请等验证器显示未来的新码。不要将真实密码、种子或令牌放入命令行。可用 `python3 scripts/smoke-legacy-users.py /path/to/upstream-checkout --browser` 在全合成数据上复验（需已构建的两个二进制、Docker、Go、React 产物、Playwright 与 Chromium）。Ctrl-C 或五分钟后演练结束；会话和余额副本一同消失。用成功的演练登录不能证明正式实例已能切换。

`stage-identities` 单独迁移旧平台的第三方登录绑定，不处理上游账号 JSON。先执行 `stage`，再用同一来源 UUID 与管理员确认选项运行。`identity_stage` 统计身份和渠道**记录数**，不是用户数。首次以 2 条身份、1 条渠道为例应为 `inserted: 3`，原样重跑应为 `inserted: 0, unchanged: 3`。发现渠道提供方不一致、微信兼容键指向不同用户，或目标记录与来源不一致时停下核对，不能按邮箱合并或覆盖。成功后仍需单独验收登录回调和用户激活，不会创建会话。

**核对旧用户的分组和倍率。** 同一来源先完成 `stage`、`prepare-wallets`、`stage-groups`，再运行 `easyapi-users rehearse-access /path/to/test/easyapi.sqlite "$SOURCE_UUID"`（有管理员仍需 `--include-admins`）。在登录演练的三个接口之外，私有套接字增加两个 GET：`/api/v1/groups/available` 返回本人可绑定的组；`/api/v1/groups/rates` 按原客户端契约返回全部活跃组的个人倍率系数，其结果不能解释为授权。此命令不创建个人 Key。分组、授权、订阅必须与同一 PG 快照逐行相符；等级规则、档位、用户指派、近 30 日起的正消费和个人动态额度从该快照直接读取。演练退出即丢弃这些数据，不把历史消费当成新的扣款。大库内存和耗时尚未测定，仅在受控隔离环境运行。

原 `/keys` 页面支持选择本人分组、创建、查找和复制个人 Key，也可编辑、启停、批量修改、重置累计或窗口用量和确认删除。`GET /api/v1/groups/available` 返回本地化的公开、专属授权及有效订阅组，`GET /api/v1/groups/rates` 返回各活跃组的个人等级与折扣系数。新库带 `default` 公开组和基础等级。个人 Key 的密文随库备份，恢复须持有匹配的独立密钥。分组管理和旧库生产切换尚未完成；模型转发和扣费的已验范围见下文。

## 用个人 Key 查询额度

原 `/key-usage` 页面不需要面板登录。输入自己的个人 Key 后，页面调用 `GET /v1/usage`：配置过额度或窗口限制的 Key 返回其限额与已用量；其余 Key 按分组显示本人的订阅或可用钱包余额。过期或额度耗尽不妨碍查询，停用、撤销、用户禁用或 IP 不允许则无法查询。无组 Key 默认不放行。此接口不接受 URL 中的凭据，不扣费；IP 限制按直接连接地址判断，不信任客户端传来的代理头。尚无完整历史趋势和模型统计，查询成功不代表 Key 能调用模型。

### 专用客户端查询

`GET /antigravity/v1/usage`、`GET /antigravity/models` 和 `GET /antigravity/v1/models` 要求 Key 未过期、总额度未耗尽。钱包分组要求余额为正；订阅分组要求本人有有效、未超限的订阅，不能用钱包替代。模型目录反映固定版本和组转发规则，不代表某个上游账号在线。这些请求不转发、不扣费；订阅首次使用或窗口到期时会持久化窗口变化。原 `/key-usage` 页面仍允许用过期 Key 调用 `/v1/usage` 自查。

启动前应将 `EASYAPI_TIMEZONE` 设为旧站同一 IANA 时区（缺省 `Asia/Shanghai`）。订阅日额度按该时区的日历日刷新；周、月分别按 7、30 个实际日滚动。不能依赖浏览器时区，不要在未对账时切换时区。

## 用原生 Anthropic 账号计数输入 Token

新安装的 `0018` 服务支持 `POST /v1/messages/count_tokens`。客户端提交自己的个人 Key、`model` 和 `messages`，得到上游返回的 `input_tokens`。只支持可调度的 Anthropic `apikey` 直连账号；账号管理 JSON 的 `credentials.api_key` 用于上游，个人 Key、面板令牌和 Cookie 不会转发。分组 Key 只选本组账号；未分组 Key 需要原管理开关开启，且只选未分组账号。请求不扣款，但仍检查余额或订阅、Key 金额窗口和 RPM。

默认上游为 `https://api.anthropic.com`。自托管兼容端须由部署方设置 `EASYAPI_ANTHROPIC_ORIGIN`（精确 HTTPS 源，不含路径），并在账号 `credentials.base_url` 中配置同一源。仅本机回环 IP 允许 HTTP；禁用重定向和环境代理。`EASYAPI_MINIMUM_BALANCE_RESERVE` 缺省为 `0.000001` 积分。离线重现正反例：`python3 scripts/smoke-count-tokens.py`，只使用临时数据库和无外网的容器。

迁入实例从同一份旧站快照核对分组、账号绑定、个人额度和防重清单。钱包请求另核对余额、点数、赠送和冻结账本。资料缺失时返回 503，可从旧站重新构建完整候选库。符合条件的 Anthropic API Key 账号可按本组调度策略直连或使用配置的代理，迁入场景待 Docker 验收。

## 在隔离环境验证收费文本请求（`0020`）

`EASYAPI_PAID_MESSAGES=0`（默认）不注册 `POST /v1/messages`。用 `python3 scripts/smoke-messages.py` 可在断网的临时容器中验证该接口，无需供应商凭据。加 `--browser` 后，Playwright 和 Chromium 通过随机本机端口直接访问同一 release 镜像内的React 前端；不需要宿主机另起 debug 服务。发送模拟请求时显式设为 `1`，浏览器查看结果时设为 `0`。完整迁入实例按上述来源清单核对准入。

仅支持 Anthropic 直连 `apikey`、普通钱包、`claude-haiku-4-5` 及 `claude-haiku-4-5-20251001` 的非流式纯文本。按固定基线价格和上游回报的输入、输出 token 计价，不接受客户报价。订阅、动态价格、缓存或工具计量、流式及其他模型仍待实现。首笔允许按实际用量透支，在途预估不是最终扣款或硬限额。

复合组可用公开别名显式路由到上述模型，或由本组账号的精确映射声明归属。跨平台同名而无显式规则时拒绝派发；已发送但回报模型不在价表内的请求保留待核对，不按别名猜价。隔离复验：`python3 scripts/smoke-messages.py --composite --browser`。

`Idempotency-Key` 是本阶段的可选扩展，同一把个人 Key 下重复的显式请求号不会再次上送（通常返回 409，不回播回复）。不带该头，只防相同正文的无显式号请求在未结算时重复。服务端 `X-Client-Request-ID` 是核对号，不是客户端的幂等键。断线、超时或 5xx **不代表未消费**：不要换号盲重试。保留已有核对号，按[迁移报告](docs/migration-report.md)检查未决记录；本阶段不承诺端到端恰好执行一次。

## 原管理端用量页（`0026`）

`/admin/usage` 查看全部用量，`/admin/usage/users` 仅看普通用户，`/admin/usage/admin` 仅看管理员。角色取自**日志所属用户的当前角色**，不是操作人的角色，也不是 API Key 的名称。管理员可以按请求号查明细，按日期、用户、Key、账号、组、模型和请求类型筛选；统计卡显示请求数、token、用户实付和账号成本。请求号只影响列表。未结算的原生请求另看下方「消费核对」。

三个入口沿用React 前端，显示按小时或按天的趋势，以及模型、分组分布。模型可切换「请求模型」「上游模型」「映射」；上游指实际发送的模型，不是响应里返回的模型。与固定版相同，页面的模型筛选影响趋势，但不会缩小模型或分组分布。模型、分组的账号成本和用户实付分别展示，不应相加。

点击模型、分组（有分组 ID）或端点行，可展开查看每名用户的请求数、token 和费用。切到「用户排行」可切换排序和 Top N；点选用户会带着该用户筛选返回用量明细。榜单取前 N 名，不是全站总额。缺失端点在分布图标作 `unknown`，但展开时按原版精确匹配存储值，因此可能没有用户行。

原生安装读取已结算记录。旧站候选库只读取已按 `0026` 核对的管理员历史，不与原生数据叠加。已有同源完整清单的不必重导；只有用户历史的旧候选库返回 `503 USAGE_HISTORY_INCOMPLETE`。用量导出和清理仍待验收。

**管理首页（`0028`）：** React 前端 首页显示全站统计卡、用户趋势、消费榜及账号周配额。周配额按各账号的七日观察窗口和账号成本估算；刷新只读 SQLite，不调用上游。实体数反映当前安装；迁移旧站平台用户不会自动导入上游账号。独立 `dashboard/stats` 只统计普通用户消费，快照的消费范围随角色选择；调整图表日期不会改写累计值。预聚合缓存及大库性能仍待验收。

**WebSocket 连接数：** 首页每 10 秒可见时刷新，显示本进程已握手的上游连接数 / 全局上限，默认启动时为 `0 / 512`。查看仪表板不会触发上游连接。实例上限读取 `gateway.openai_ws.max_total_conns`，显式 `EASYAPI_OPENAI_WS_MAX_TOTAL` 可覆盖（1–65536）。账号每轮与 HTTP 共用并发槽，轮间空闲的连接仍计入连接池。`EASYAPI_OPENAI_WS_WARMUP=1` 单独开启 Responses WS v2 的空输入预热，默认关闭。若同时开启 `EASYAPI_OPENAI_WS_PAID_TEXT=1`，带业务输入的预热也可转发，按所在渠道的计价规则结算。HTTP 桥接会移除 generate=false，预热可能产生实际用量。当前原生 WS 支持按部署和账号配置启用池模式的 API Key，可直连或使用账号代理。`EASYAPI_OPENAI_ORIGIN` 选定一个目标源，默认官方 HTTPS，也可指定运维批准的 HTTPS 或字面回环 HTTP源；从导入账号中仅选择与该源匹配者。旧站候选库不因设置这些变量获得调度权。

共享池会在原生请求通过准入后按需补充备用握手。后台握手只占连接名额，面板计入已建立连接。旧配置 `gateway.openai_ws.min_idle_per_account`、`pool_target_utilization`、`prewarm_cooldown_ms` 的默认值为 4、0.7 和 300 毫秒；每个账号与整个实例的上限同时生效。

**原生 Responses HTTP 的自定义上游地址。** OpenAI API Key 的同步和流式文本调用沿用账号导入时保存的 `base_url`。例如，`https://provider.example/team/v2?tenant=a` 对应的请求路径为 `/team/v2/responses?tenant=a`。部署显式设置 `EASYAPI_OPENAI_ORIGIN` 时，账号地址须与该源的协议、主机和端口相符。未设置时，填写了地址的账号使用旧 YAML 的 `security.url_allowlist` 配置，可用 `SECURITY_URL_ALLOWLIST_ENABLED`、`SECURITY_URL_ALLOWLIST_UPSTREAM_HOSTS`（逗号分隔）、`SECURITY_URL_ALLOWLIST_ALLOW_PRIVATE_HOSTS` 和 `SECURITY_URL_ALLOWLIST_ALLOW_INSECURE_HTTP` 覆盖。当前本地 Docker 验收状态见[测试记录](docs/test-report.md)。

## 在隔离环境验证流式文本计费（`0029`）

`0029` 支持独立验证 Responses WS v2 的文本计费。用 `python3 scripts/smoke-realtime.py --paid` 复现收费、取消与重启；用 `--turns` 复现同连接续接及错误详情。两者使用临时 Docker、锁定的前端依赖、Playwright 和 Chromium，不需要供应商账号。`EASYAPI_OPENAI_WS_PAID_TEXT=1` 仅开启这个生成入口，与空输入预热、Anthropic 消息收费分别控制，默认均关。仅限原生直连池账号、普通钱包、固定价格的 `gpt-4.1-mini` 及 `gpt-4.1-mini-2025-04-14`；不支持工具、图像、优先层或订阅。不是生产开通建议。

复合组可为 `responses` 端点配置公开别名，或由本组账号精确声明模型。每轮都重新检查路由；续接只接受当前连接上最近成功的响应 ID。如果路由改到另一个目标或账号，应重新连接。已结算记录按公开请求名展示；供应商回报与实际发送模型不同时，不强制改写为别名。上面两条复验命令加 `--composite` 即可验证复合组。

生成帧为 `response.create`，使用 `store:false`、流式文本输入，可指定 `max_output_tokens`。每个 turn 可给独立的 `event_id`（本地幂等扩展，不转发）；同一把个人 Key 的相同显式号再次提交返回 409，不回播。无显式号只防相同正文在未结算时重复，结算后再次发送即为新消费。`response.cancel` 可在当前 turn 内使用；如指定 `response_id`，须与收到的响应号相同。取消操作本身不等于免单。客户端断开后仍有限时等待可靠计量；有证据才记账，无证据保留待核对，不自动重发。用量页的输入不含已计入「缓存读取」的部分。

`previous_response_id` 只接受同一条连接、同一请求模型上最近一次已完成并已结算的响应。不传则独立生成；新连接、重启或重新握手不能接续，不能换用其他人的响应号。每轮重新核验个人 Key、分组、调度资格和上游凭据。上游报错可在 `/usage` 的「错误请求」页签查本人记录（需开启查看开关）。失败终止有有效计量时仍产生一笔用量；缺失计量或计数矛盾时不扣款、不释放未决记录、不自动重放。仅保留白名单错误分类，不保存上游错误原文。

## 管理员核对原生消费回执（`0025`）

打开 `/admin/usage` → **消费核对**。默认列出未结算的本地请求，也可选“已结算”，或输入 HTTP 消息响应头 `X-Client-Request-ID` 精确查询。WS 的 `event_id` 不是这个本地请求号。弹窗有自己的筛选条件，不继承图表的日期或角色筛选。“上游结果未确认”不表示请求未被处理，不能据此重发；“已计量待结算”表示已有本地计量但尚未完成记账。展开记录可对照回执、用量事件和带负号的钱包流水；零费用没有扣款是正常情况。“无记录”不等于零。

这是 Rust 对原页面的扩展，只展示本地证据，不联系上游、不扣款、不退款，也不能批量确认。管理员会话可读 `GET /api/v1/admin/usage/reconciliation?state=pending&limit=20`；把返回的 `next_cursor` 作为 `before` 取下一页，或单用 `request_id` 按 UUID 查找。无原生派发策略的旧安装及迁移候选库返回 `503 NATIVE_RECEIPTS_UNAVAILABLE`，不是“零条消费”。本功能不取代原管理员用量统计、旧站运维或供应商账单。

## 在原用户页查消费与错误请求（`0021` 至 `0024`）

登录后打开 `/usage`，可按日期、请求模型、个人 Key 或分组筛选本人明细并查看汇总、模型分布、分组统计和按小时或天的趋势。管理员在这个页面也只能看自己。公开的 `/key-usage` 仍是另一项服务，不需要登录面板，也不会因此开放面板历史。

- 原生安装：只统计已结算消费；若筛选范围可能包括缺少请求模型的 `0020` 行，返回 `503 USAGE_HISTORY_INCOMPLETE`，不猜测模型或部分汇总。
- 用 `0022` 新构建的旧站候选库：读取已核对的 `public.usage_logs` 全时段用户记录，包含零消费，不重放扣款。只升级早期候选库不会得到这些记录，仍返回相同的 503。新建候选库不是合并工具，已有副本上产生的修改不会带进新目录。
- 原生新安装：管理员可在已登录的管理会话中向 `PUT /api/v1/admin/settings` 仅提交 `{"allow_user_view_error_requests":true}`。刷新原 `/usage`，进入「错误请求」，点击状态码查看自己的失败详情。关闭（默认）时页签隐藏，直接请求也返回 403。该开关只控制查看，不控制收费。当前验证的是上述单字段 API 和用户页面，未验证原平台设置整页保存。
- 用 `0024` 从同一份旧站快照重新构建候选库时，会保留原开关，并迁入 `public.ops_error_logs` 中有直接用户归属的错误。原开关开启后，用户可查本人的历史错误与脱敏详情。原开关关闭时仍返回 403；旧候选库只升级、不重建，即使开启也仍返回 `503 ERROR_HISTORY_INCOMPLETE`，不是“没有错误”。这些记录不扣款，不开放旧站 Key 的模型调用，也不代替管理员对账。

## 旧个人 API Key

这条路径针对旧 PostgreSQL 的 `api_keys`。它不处理管理 API Key，也不接受账号管理页的账号或代理 JSON。先在隔离副本上完成同一来源的 `stage`、`stage-groups`；要试登录还须完成 `prepare-wallets`。使用带 `legacy-postgres` 的离线二进制、同一个来源 UUID 和目标库配套密钥：

```sh
easyapi-users check-keys "$TARGET_SQLITE" "$SOURCE_UUID"
easyapi-users stage-keys "$TARGET_SQLITE" "$SOURCE_UUID"
easyapi-users rehearse-keys "$TARGET_SQLITE" "$SOURCE_UUID"
```

来源包含管理员时，逐条核对后显式加 `--include-admins`。`check-keys` 只读，报告预计新增、未变和冲突数；`stage-keys` 只写加密暂存，发现冲突整批回滚。不要删除冲突行后重跑来跳过对账。`rehearse-keys` 重新核对源快照、加密暂存、待迁钱包及组权限，只在私有内存库中提供登录、分组和两个本人 Key 的 GET 接口；不会开放 Key 写入或上游调用。原生面板的授权响应可含本人 Key 明文，演练不得转发到公共监听地址或记录响应正文。

## 生成可重启的面板候选库（不切流）

在受控的 Linux 或 macOS 主机上，先对同一份隔离源完成 `stage`、`prepare-wallets`、`stage-groups`、`stage-identities` 和 `stage-keys`。候选库命令只读源 PG 和待迁 SQLite，不连接上游模型、不启动服务。输出目录必须不存在，父目录应由操作者独占。确认迁入的管理员后运行：

```sh
easyapi-users check-history "$TARGET_SQLITE" "$SOURCE_UUID" --include-admins
easyapi-users build-candidate "$TARGET_SQLITE" "$SOURCE_UUID" "$NEW_DIR" --include-admins
```

迁移 Live 用量时，`check-history` 或 `build-candidate` 可通过 `EASYAPI_LEGACY_REDIS_URL_FILE` 读取配对的旧 Redis 副本。候选报告中的 `live_cache_audit` 按控制状态列出会话数、用量归属及计费幂等键核对结果。未提供 Redis 时显示 `null`。已过期缓存无法覆盖的历史用量仍按 `usage_audit.openai_live` 对账。参见[迁移记录](docs/migration-report.md)。

迁移账号管理数据时，核对两次报告中的 `linked_rows.ollama_account_usage` 和 `linked_rows.soft_deleted_accounts`。前者统计带 Ollama 受管字段的未删除账号，后者统计源库中已软删除的账号。若旧账号存有 Ollama 会话，预检、构建及使用候选库时须单独配置能解密该会话的 `TOTP_ENCRYPTION_KEY`。使用删除前导出的备份绑定在源快照中已删除的账号会返回 HTTP 409。SQLite 升级本身无法补齐旧候选缺少的源数据。[迁移记录](docs/migration-report.md)

`creation_defaults_audit` 用于判断迁入后管理员能否创建用户。`balance_origin=pg` 表示余额来自同一只读 PostgreSQL 快照；`deployment` 表示使用操作者从同一旧部署核对的有效 `default.user_balance`。若返回 `missing_deployment`，可在预检和构建时将 `EASYAPI_LEGACY_CREATION_DEFAULTS_FILE` 指向只含 `{"source_id":"<与命令相同的来源 UUID>","user_balance":"2.12345678"}` 的本地 JSON 文件（金额为示例，必须替换为实际值）。不要传整份旧配置、口令或数据库 URL。数据库的有效值优先，文件不是覆盖参数。缺少文件仍能生成候选库，但不能据此给新用户默认发零余额。

`subscriptions: 0` 表示已确认没有有效默认订阅，`null` 表示无法确认，正数表示归一化后的条数（含重复项）。从 `0055` 起，余额和订阅策略都已核对时，即使列表非空，`creation_enabled` 也为 `true`。这表示可创建新用户，不保证每项订阅都能开通：同平台已有有效期时下一项排队，停用组、普通组和多出的待激活项各自跳过。不会给导入的旧用户补发。两次构建应使用同一冻结源和部署配置摘录；回退与历史待激活数据边界见[迁移记录](docs/migration-report.md)。

第一条在私有临时目录完成同一套构建与对账，正常结束后删除副本，输出 `published: false`。第二条独立读取当次快照，成功后输出 `published: true`。对同一份冻结源比对 `usage_audit` 的行数、首末 UTC 微秒、token 总数、标准和实收金额（`base_e10`、`paid_e10` 为十位小数整数单位）。请为临时目录和输出目录预留磁盘；数据库与快照包含个人历史，使用受限、加密的本地卷。

`error_audit` 是独立的错误历史对账结果。先核对 `source_rows = unowned + owned`，再核对 `owned = listed + count_tokens + recovered`。后两个桶不进用户列表，但仍按原规则允许所有者查看已知 ID 的脱敏详情。无主记录只计数，不按 Key 补归属。源未冻结时两次命令可能读取不同快照，不应直接比较结果后上线。

`wallet_grant_audit` 列出赠金批次数 `records`、核对的用户数 `owners`、可用或冻结赠金与源期初余额不一致的人数 `owners_with_difference`，以及实际读取的充值策略条数 `setting_rows`（最多 3 条）。要排查源数据差异，在**私有候选库的只读副本**中查询：

```sql
SELECT user_id, records, opening_bonus, batch_remaining, opening_frozen, batch_frozen
FROM legacy_grant_openings WHERE matches_opening = 0 ORDER BY user_id;
```

不要仅比较全站合计，两名用户的差额可能互相抵消。差异数为零也不等于具备扣费或返佣条件。此命令不补发赠金或开放旧钱包写账。

`wallet_hold_audit` 分别报告冻结单、分摊和支付退款的数量，以及 `owners_with_difference`（冻结余额不符的用户数）、`grants_with_difference`（冻结分摊不符的批次数）。`held_refunds_with_unallocated_bonus` 是仍冻结且部分赠金没有分摊到批次的支付退款单数；原版允许这种赠金债务。以下只读查询用于逐笔核对，不能作为手工释放或再次退款的依据：

```sql
SELECT user_id, opening_recharge, held_recharge, opening_bonus, held_bonus
FROM legacy_hold_openings WHERE matches_opening=0 ORDER BY user_id;
SELECT grant_id, frozen_amount, held_allocated FROM legacy_hold_grant_differences ORDER BY grant_id;
```

命令在内存里逐行核对用户、五项余额、授权和个人 Key，要求至少有一名活跃且未归档的源管理员。通过对账、SQLite 完整性、外键、迁移链和密钥指纹校验后才发布目录。输入里原有的其他原生账号不会合并进来。已有目标即使是空目录也拒绝覆盖；重做演练需用另一个全新目录。异常中止后不要从 `.easyapi-candidate-*` 私有临时目录启动或恢复。

只有输出 `published: true` 后才启动验收。`data` 子目录存数据库，`secrets` 存新生成的密钥；**不能沿用暂存库的密钥**。必须使用空闲的回环端口，勿将候选实例接入公网、生产反代或开发卷。例如：

```sh
EASYAPI_DATA_DIR="$NEW_DIR/data" EASYAPI_SIGNING_KEY_FILE="$NEW_DIR/secrets/session-key" \
  EASYAPI_BIND="127.0.0.1:$TEST_PORT" easyapi
```

候选实例已关闭安装入口，需用旧密码和原验证器的新码登录。它运行当前 Rust 面板，**不是只读服务器**；测试操作只应作用于该副本。候选库沿用同一源快照中的未分组 Key 调度开关；这不代表其他旧站准入策略、第三方登录、支付和完整历史账本已迁入。账号管理的 JSON 仍走独立导入。离线分开保管库和密钥，备份/恢复用下节命令；回退此次演练只需停止候选实例，原库无须还原。

## 本机备份与恢复

管理员也可以在备份管理页选择已完成的 SQLite 备份，输入当前管理员密码并按页面提示完成验证。服务下载并验证归档后短暂重启，恢复到快照时刻；重新登录后可查看结果。旧 PostgreSQL 归档需要先恢复到 PostgreSQL 环境，再使用数据迁入工具。

以下是本机运维 CLI，不是管理页面的备份、下载或 S3 接口。`backup` 从 `EASYAPI_DATA_DIR` 的运行库取一致快照。输出文件必须不存在，输出目录须预先创建并由操作人独占。快照包含敏感业务数据，**不是加密归档**；单独保管签名密钥，并对备份介质加密和限制访问。仅从可信来源恢复，不把上传的任意 SQLite 文件作为快照。

```sh
EASYAPI_DATA_DIR=/srv/easyapi easyapi backup /secure-backups/panel-01.sqlite
EASYAPI_SIGNING_KEY_FILE=/keys/original.session-key easyapi restore /secure-backups/panel-01.sqlite /srv/easyapi-recovered
```

管理页下载的单文件 `.sqlite.gz` 也可直接传给同一条 `restore` 命令。分卷备份需按目录中的序号核对长度和 SHA-256，再顺序拼接为一个 gzip 文件。程序按文件内容识别压缩格式并校验完整数据流。

在 Linux 和 macOS 上，恢复期间的数据保存在目标同级的私有工作目录。最终目录通过一次重命名发布。若进程中断且目标仍不存在，可用原快照和原密钥重试同一目标。残留的 `.easyapi-restore-*` 目录可能含有业务数据，确认对应进程已退出后可清理。

恢复目录必须不存在。程序验证 SQLite 完整性、外键、与本二进制匹配的迁移记录及密钥指纹，并清除面板会话。用相同的 `EASYAPI_SIGNING_KEY_FILE` 及新的 `EASYAPI_DATA_DIR` 在独立端口启动恢复实例，重新登录并对账后再决定切换。旧库或备份保留不动。当前只支持本项目匹配版本的 SQLite，不接受旧 Go 项目的 PostgreSQL 备份。密钥指纹用于防止拿错密钥，不证明备份来源可信。
