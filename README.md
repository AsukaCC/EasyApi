# <img src="frontend/public/logo.svg" alt="" width="32" height="32"> EasyApi

EasyApi 是一个自托管的 OpenAI 网关和管理面板。管理员把上游账号分配给不同分组，设置模型转发、计费倍率和调度规则。用户用自己的 API 密钥调用模型，查看用量、积分和请求记录，无需接触上游凭据。

后端使用 Rust、Axum 和 SQLite，前端使用 React 19、TypeScript、Tailwind CSS 4 和 Liquid SC。默认部署只运行一个应用容器，由同一进程提供面板和网关，无需另装 PostgreSQL 或 Redis。

[快速启动](#快速启动) · [首次接入](#首次接入) · [网关接口](#网关接口) · [面板导航](#面板导航) · [本机备份与恢复](#本机备份与恢复) · [旧站迁移](#旧站迁移) · [本地开发](#本地开发)

## 快速启动

安装 Docker 和 Docker Compose，在仓库根目录运行以下命令。

```sh
docker compose up -d --build easyapi
docker compose ps
```

| 用途 | 默认地址 |
| --- | --- |
| 首次安装，创建管理员 | [http://127.0.0.1:18080/setup](http://127.0.0.1:18080/setup) |
| 已安装站点登录 | [http://127.0.0.1:18080/login](http://127.0.0.1:18080/login) |
| 检查服务状态 | [http://127.0.0.1:18080/health](http://127.0.0.1:18080/health)，正常时返回 `{"status":"ok"}` |
| 客户端 Base URL | `http://127.0.0.1:18080/v1` |

[Compose](compose.yaml) 默认仅将容器的 `8080` 端口发布到宿主机回环地址。可在仓库根目录的 `.env` 中设置 `EASYAPI_HOST_PORT` 更换宿主端口。修改后运行 `docker compose up -d easyapi`，并相应调整上述地址。

如需自动安装，在首次启动前将 `AUTO_SETUP=true`、`ADMIN_EMAIL` 和 `ADMIN_PASSWORD` 写入 `.env`。初始密码至少 8 个字符，且 UTF-8 编码不超过 72 字节。字母、数字、符号须至少包含两类。已安装的实例会跳过初始化，修改管理员密码请使用「个人资料」。请勿提交 `.env`、密钥、数据库或含凭据的导出文件。

## 首次接入

新安装的站点不会预填演示用户、代理、上游账号、订单或请求记录。初始化管理员后，未接入的列表为空，首次使用可按下面的步骤配置。已安装的站点继续使用原数据卷，升级镜像不会自动删除业务数据。

下面以常规模式下的一个 OpenAI 分组为例。**上游账号**用于网关访问模型服务，**平台用户**持有积分和分组权限，**个人 API 密钥**用于客户端鉴权。

1. 在「管理后台 → 账号资源 → 分组管理」**创建普通 OpenAI 分组**，确认倍率、限流和生图权限。
2. 在「账号管理 → 账号列表」**添加上游账号**，选择 OpenAI OAuth 或 API Key，关联到该分组。使用自定义端点时检查上游地址，确认账号已启用并允许调度。
3. 在「网关 → 模型管理」选择分组，**核对模型**。「模型映射」决定请求转发到哪个模型，「展示列表」决定客户端能看到哪些模型。需要转发别名时，在这里配置并预览。
4. 在「用户管理 → 用户列表」**检查用户状态和分组权限**。使用专属分组时给用户授权，按需充值积分。
5. 用户登录后，在「个人中心 → API 密钥」选择该分组并**创建个人密钥**。在客户端填写上表中的 Base URL 和这把密钥。

### 验证一次调用

先用 `GET /v1/models` 查看可见模型。下面的 Bash 示例在当前终端读取个人密钥，不把密钥写入示例文件。

```bash
base_url='http://127.0.0.1:18080/v1'
read -rsp 'EasyApi API Key: ' api_key </dev/tty
printf '\n'
printf 'Authorization: Bearer %s\n' "$api_key" | curl -fsS -H @- "$base_url/models"
```

在同一个终端中，将 `gpt-4.1-mini` 换成当前分组实际可用的模型 ID，再发送一次非流式文本请求。**这一步会访问上游，成功后可能扣除积分。**

```bash
printf 'Authorization: Bearer %s\n' "$api_key" | \
  curl -fsS -H @- "$base_url/responses" \
    -H 'Content-Type: application/json' \
    -d '{"model":"gpt-4.1-mini","input":"Reply with OK.","stream":false}'
unset api_key
```

用户在「个人中心 → 使用记录」查看自己的请求。管理员在「网关 → 流量监控 → 请求分析 → 请求明细」按用户、密钥、模型或请求号查找同一笔调用。若模型可见但调用失败，先检查积分、分组授权和账号调度状态，再到「请求分析 → 错误请求」查看失败阶段。

## 网关接口

当前仅调度 **OpenAI** 上游账号。客户端协议可以不同，网关负责转换和转发。以下是常用路径，完整注册见[网关路由](src/personal_keys/gateway/api.rs)。

| 方法与路径 | 用途 |
| --- | --- |
| `GET /v1/models` | 查询当前密钥可见的模型 |
| `POST /v1/responses` | Responses 文本生成，支持非流式 JSON 和流式 SSE 返回 |
| `POST /v1/chat/completions` | Chat Completions 兼容请求 |
| `POST /v1/embeddings` | 向量嵌入 |
| `POST /v1/images/generations`、`POST /v1/images/edits` | 图片生成与编辑，受分组权限和上游能力限制 |
| `POST /v1/messages/count_tokens` | Messages 格式的输入 Token 计数 |
| `POST /v1/messages` | 可选的 Messages 兼容调用，默认关闭 |
| `GET /v1/usage` | 个人密钥用量和额度，也可在 `/key-usage` 页面查询 |
| `GET /v1/easysub2api/billing` | 查询分组计费信息，要求密钥已绑定分组且站点为常规模式 |

面板接口使用 `/api/v1` 前缀。模型客户端使用 `/v1` 和 `Authorization: Bearer <个人 API 密钥>`。在会自动拼接接口路径的客户端中，Base URL 填到 `/v1` 即可。

### 可选协议

下列变量均在 [compose.yaml](compose.yaml) 中声明，默认值为 `0`。按需在 `.env` 中设置为 `1`，再运行 `docker compose up -d easyapi`。普通 HTTP Responses 和 Chat Completions 无需开启这些选项。

| 环境变量 | 生效范围 |
| --- | --- |
| `EASYAPI_PAID_MESSAGES` | 注册 `POST /v1/messages`，仍需满足分组和账号条件 |
| `EASYAPI_OPENAI_WS_WARMUP` | 启用 Responses WebSocket 预热通道 |
| `EASYAPI_OPENAI_WS_PAID_TEXT` | 启用 Responses WebSocket 计费文本回合 |

任一 Responses WebSocket 选项开启后，`GET /v1/responses` 才接受 WebSocket 升级。Live 使用单独的 `POST /v1/live` 建会和 `GET /v1/live/{call_id}` 控制通道，要求分组允许 Live，并具备可用的订阅账号和设备证明。

## 面板导航

仪表盘是两套侧栏的第一个独立入口。管理员点击「管理后台」打开 `/admin/dashboard`，点击「个人中心」打开 `/dashboard`。「个人资料」`/profile` 位于个人中心的「工作区」和管理后台的「系统配置」。侧栏底部的账户菜单提供积分概览、外观、语言和退出登录。常规模式下，管理员点击项目名下方的版本号可打开系统更新弹窗。

### 登录与个人资料

新设密码（注册、找回、个人改密及管理员设置）采用与初始密码相同的规则。空格计入长度，不单独算一类。表单会实时提示强度及未满足的条件。已有密码可继续登录，管理员编辑用户时密码留空即保持不变。

用户在「个人资料」中设置用户名、管理邮箱、修改密码或启用验证器。所有用户都能设置 2FA，首次启用需验证本人身份并输入验证器生成的验证码。已开启 2FA 的用户通过 Google 登录时也要完成二次验证。

每个验证器验证码只能使用一次。刚完成绑定或登录时，如果应用仍显示上一组验证码，等它刷新后再输入。禁用 2FA 时须同时输入当前密码和新的 6 位验证器验证码，邮箱验证码不能替代。禁用成功后需重新登录。

管理员在「系统设置 → 访问与用户 → 登录方式」中填写 Google 客户端 ID 和密钥，保存并启用。按 [Google 网页应用授权配置](https://developers.google.com/identity/protocols/oauth2/web-server) 将回调地址设为 `https://站点域名/api/v1/auth/oauth/google/callback`，与 Google 控制台登记值保持一致。前端回调默认使用 `/auth/oauth/callback`。不要将密钥写入仓库。

已有用户先用原方式登录，在「个人资料」中绑定 Google 账号。同邮箱不会自动合并账户。解绑时须保留可用的邮箱密码登录方式。未配置的第三方登录入口默认隐藏，微信支付的公众号授权在支付设置中单独管理。


| 管理入口 | 路径 | 主要操作 |
| --- | --- | --- |
| 调度策略 | `/admin/gateway` | 设置账号选择、会话亲和、并发、重试和排班 |
| 模型管理 | `/admin/gateway/models` | 按分组维护模型转发、候选与展示列表 |
| 上游配置 | `/admin/gateway/upstream` | 配置请求身份、上游连接、WebSocket 超时、客户端最低版本与隐私规则 |
| 请求规则 | `/admin/gateway/rules` | 配置密钥准入、额度窗口、模型目录版本、冷却与 Fast/Flex 规则 |
| 流量监控 | `/admin/gateway/traffic` | 查看流量、请求和计费明细、运行状态、告警与日志。右上角齿轮打开监控设置 |
| 账号管理 | `/admin/accounts`、`/admin/accounts/monitor` | 维护上游账号、测试连接、模型归因，查看归档账号与账号收益 |
| 分组与 IP | `/admin/groups`、`/admin/proxies` | 管理普通分组、倍率、权限和上游代理 |
| 用户管理 | `/admin/users`、`/admin/users/point-changes` | 管理用户、充值、退款、查看积分变动及来源 |
| 工单与订单 | `/admin/tickets`、`/admin/orders` | 处理工单、订单与退款，在 `/admin/orders/settings` 配置支付 |
| 邀请返利 | `/admin/affiliates/invites`、`/admin/affiliates/settings` | 查看邀请关系，设置绑定奖励、充值返利比例、上限和专属规则 |
| 内容审核与操作日志 | `/admin/risk-control`、`/admin/audit-logs` | 查看审核记录、配置策略、核查管理操作 |
| 系统设置 | `/admin/settings`、`/admin/settings/access`、`/admin/settings/operations` | 配置站点、注册与安全、邮件、通知和数据备份 |

运行状态的齿轮默认打开指标阈值，修改后只影响指标标色。要修改触发告警的条件，请到「告警中心」编辑规则。告警评估间隔、静默和收件人在同一个监控设置弹窗中管理。

### 账号测试与冷却

只有登录的管理员可以发起账号连接和模型归因测试。测试请求使用专用系统测试身份，在「流量监控 → 请求分析」按「系统测试」筛选，单独记录上游用量，不扣个人积分。

模型归因明确不符或测试超时会触发 **24 小时归因冷却**。冷却期间账号暂停调度和常规测试。到期后按原目标自动复测，仍不符或超时则继续冷却。其他结果（包括未能归因）解除本项限制，其他停用与限流条件仍然生效。

### 用户服务与邀请

- 用户在 `/keys` 管理个人密钥，在 `/usage` 查看使用记录，在 `/tickets` 提交工单。`/available-channels` 只展示用户有权访问的渠道和分组。个人中心始终提供积分充值 `/purchase` 和我的订单 `/orders`。未开放在线充值时，充值页提示联系管理员，用户仍可查询自己的历史订单。
- 账务就绪后，用户在 `/affiliate` 复制邀请码或注册链接。奖励和返利比例都为零时也能邀请。链接沿用当前访问域名，从 `127.0.0.1` 复制的链接只适用于本机。
- 用户列表的「邀请人」列只读。管理员从「操作 → 更多 → 编辑邀请人」指定、换绑或解除关系。解除后用户可以自行重新绑定。更正不会补发奖励、变更已入账返利归属或重置受邀人的累计返利上限。
- 绑定奖励按配置即时发放，永久有效。受邀人自助充值和管理员追加充值均按规则计算返利。每笔返利冻结 7 天（168 小时）后，系统自动将扣除退款及预留后的返利计入邀请人的赠送积分，永久有效。邀请人无需在线。

完整菜单、显示条件和旧地址跳转见[页面功能树](docs/page-tree.md)。

## 本机备份与恢复

Compose 使用两个命名卷。更换镜像时保留原 Compose 项目名和卷，避免误连到新建的空卷。

| 卷 | 容器内目录 | 内容 |
| --- | --- | --- |
| `data` | `/data` | SQLite 数据库 `easyapi.sqlite`、默认签名密钥 `easyapi.sqlite.session-key` 及其他应用数据 |
| `runtime` | `/var/lib/easyapi-runtime` | 按镜像内二进制版本管理的运行文件和已安装更新 |

**升级前先备份数据库，并单独妥善保存匹配的签名密钥和部署配置。** 默认密钥在首次启动时生成。使用 `EASYAPI_SIGNING_KEY_FILE` 时，需让进程能读取原来的 32 字节二进制密钥。Unix 系统仅允许文件所有者访问该文件。容器部署还需在 Compose 中显式挂载文件并传入容器内路径。

- 在「系统设置 → 邮件与运维 → 数据备份」创建或恢复快照。恢复前核对快照时间和备份后的写入，按页面提示验证管理员身份。恢复会影响当前站点，需要重新登录。
- 更新源码并确认备份可用后，执行 `docker compose up -d --build easyapi`。检查 `docker compose ps` 和 `/health`，再登录核对账号与数据。`docker compose down` 默认保留命名卷，附加 `-v` 会删除卷。

### 命令行快照

以下示例适用于本机已安装 `easyapi` 二进制的环境，路径为示例。备份目录需提前建好并限制访问。快照文件和恢复目标目录必须是新路径。

```sh
EASYAPI_DATA_DIR=/srv/easyapi easyapi backup /secure-backups/panel-01.sqlite

EASYAPI_SIGNING_KEY_FILE=/srv/easyapi/easyapi.sqlite.session-key \
  easyapi restore /secure-backups/panel-01.sqlite /srv/easyapi-restored
```

`restore` 会校验 SQLite 完整性、外键、迁移记录和密钥指纹，清除旧会话，写入新的数据目录。启动恢复副本时将 `EASYAPI_DATA_DIR` 指向新目录，并继续指定原签名密钥。先隔离验证，确认无误后再切换服务。详见[快照与恢复实现](src/backup.rs)。

## 旧站迁移

上游账号、平台用户和整站快照的导入方式不同。旧站兼容资料以 EasySub2api `v0.0.103` 为基线，历史数据中保留的其他平台和复合分组不参与当前调度。

| 数据来源 | 入口 |
| --- | --- |
| 账号核心配置 JSON | 在「账号列表」勾选本页账号并选择「批量导出账号配置」。在目标站点打开「批量操作 → 批量导入账号」，可直接选择导出的 JSON。文件含明文凭据，妥善保管。分组、代理和调度设置由目标站点管理。 |
| 旧版账号或代理备份 | 「账号列表 → 批量操作 → 批量导入账号」可单独确认导入旧版整包。独立的代理文件使用「IP 管理 → 导入」。旧整包可能包含代理口令。 |
| EasyApi SQLite 快照 | 使用[本机备份与恢复](#本机备份与恢复)中的面板或命令行流程，准备匹配的密钥。 |
| 旧平台 PostgreSQL 用户、个人密钥、余额和历史记录 | 使用独立的 [easyapi-users](src/bin/easyapi-users/main.rs) 工具。默认应用镜像不包含该工具。 |

<details>
<summary>旧平台用户迁移与对账步骤</summary>

在隔离环境中准备只读的旧 PostgreSQL 副本和由当前版本初始化的独立 SQLite 暂存库。通过 `EASYAPI_LEGACY_PG_URL` 提供只读连接，`TARGET_SQLITE` 指向暂存库文件。将敏感参数保存在受控环境中。

```sh
cargo build --locked --features legacy-postgres --bin easyapi-users
target/debug/easyapi-users check "$TARGET_SQLITE"
```

1. 先检查预检报告中的身份冲突、余额和关联记录。为同一来源固定一个非零 UUID，后续命令使用同一个 `SOURCE_UUID`。包含管理员时，核对后再显式传入 `--include-admins`。
2. 依次执行 `stage`、`prepare-wallets`、`stage-groups`、`stage-identities`、`check-keys`、`stage-keys`。每个子命令后传入 `"$TARGET_SQLITE" "$SOURCE_UUID"`。暂存和预检不会切换线上用户。
3. 使用 `check-history` 核对历史，再用 `build-candidate` 生成独立候选库。旧验证器和依赖 Redis 的历史数据可能需要 `EASYAPI_LEGACY_TOTP_KEY_FILE` 和 `EASYAPI_LEGACY_REDIS_URL_FILE`。

以下示例仅适用于已核对管理员的批次，`NEW_DIR` 必须是尚不存在的目录。

```sh
target/debug/easyapi-users check-history "$TARGET_SQLITE" "$SOURCE_UUID" --include-admins
target/debug/easyapi-users build-candidate "$TARGET_SQLITE" "$SOURCE_UUID" "$NEW_DIR" --include-admins
```

退出码 `2` 表示有数据问题或待确认项，`1` 表示执行失败。出现冲突时先核对来源和报告，避免覆盖或跳过数据。确认 `published: true` 后，使用候选目录的 `data/` 和配套的 `secrets/session-key` 隔离验证登录、权限、余额与流水。候选库可写，发布目录不会自动切换线上服务。更多细节见[迁移与对账记录](docs/migration-report.md)。

</details>

## 本地开发

[Cargo.toml](Cargo.toml) 指定 Rust 1.91 和 Edition 2024。[Dockerfile](Dockerfile) 使用 Node.js 22 和 pnpm 10.24.0 构建前端。以下命令均从仓库根目录执行。

### 后端

默认监听 `127.0.0.1:8080`，数据目录为 `./data`，与 Compose 命名卷分开。可用 `EASYAPI_BIND` 和 `EASYAPI_DATA_DIR` 修改。

```sh
cargo run --locked --bin easyapi
```

### 前端

另开终端启动前端。Vite 默认端口为 `3000`，将 `/api`、`/v1` 和 `/setup/` 请求转到后端。开发时可用 `VITE_DEV_PROXY_TARGET` 指定后端，也可将其设为 `http://127.0.0.1:18080`，直接连接已启动的本地 Docker 实例。

```sh
pnpm --dir frontend install --frozen-lockfile --ignore-scripts
pnpm --dir frontend dev --host 127.0.0.1
```

### 构建与检查

按改动范围选择执行以下命令。若要用 Rust 直接提供面板，前端构建完成后设置 `EASYAPI_WEB_DIR=frontend/dist`，再启动后端。

```sh
cargo test --locked -p gateway-core
pnpm --dir frontend typecheck
pnpm --dir frontend test:ci
pnpm --dir frontend style:check
pnpm --dir frontend icons:check
pnpm --dir frontend loading:check
pnpm --dir frontend build
```

`test:ci` 先检查前端文件引用，再执行 Vitest。仅排查孤立模块可执行 `pnpm --dir frontend source:check`。核对旧站文件差异时参见[上游页面差异](docs/retired-ui.md)。

已启动 Compose 服务时，可在 Bash 中使用下列命令检查个人密钥的启停、重启生效和用量记录。脚本使用临时容器和合成账号。

```bash
node scripts/check-openai-key-lifecycle.cjs "$(docker compose images -q easyapi)"
```

## 项目资料

- [页面功能树](docs/page-tree.md) · [前端开发说明](frontend/README.md)
- [系统架构与请求流程图](docs/request-architecture.md) · [OpenAI 网关与调度配置](docs/openai-gateway.md)
- [页面功能清单](docs/page-inventory.md) · [重构与迁移计划](docs/rewrite-plan.md) · [测试记录](docs/test-report.md)

EasyApi 使用 [MIT 许可证](LICENSE)。网关执行引擎和部分请求适配代码改编自 Codex Proxy RS，详见 [Apache-2.0 许可证](src/gateway-core/LICENSE)和[改编说明](src/gateway-core/NOTICE)。另见 [OpenAI Codex 声明](src/personal_keys/gateway/model_list/profiles/NOTICE)和[模型归因组件许可证](src/modeltrace/LICENSE)。
