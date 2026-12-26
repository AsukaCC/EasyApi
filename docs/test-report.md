# 测试记录（阶段性，非最终验收）

## 2026-12-26 仪表盘卡片边缘

在 1752×1261 深色模式展开侧栏，打开 `/dashboard` 和 `/admin/dashboard`。统计卡和 Token 卡的 1 px 外描边被主内容区裁掉，预期左右描边完整，列宽、位置和滚动行为不变。仅为这两个仪表盘的滚动容器左右各留出 1 px，并用外边距保持内容对齐。

- 普通用户首卡仍位于 (308, 16)，尺寸仍为 345×124。滚动区左边界由 308 移到 307，右边界由 1724 移到 1725。截图中 y=78 处的 x=307、1724 均从背景色变为描边色。个人中心[改前](screenshots/dashboard-edge-before.png) · [改后](screenshots/dashboard-edge-after.png)，管理后台[改前](screenshots/dashboard-edge-admin-before.png) · [改后](screenshots/dashboard-edge-admin-after.png)。
- 隔离容器中对比新旧镜像。两种角色均测 1752×1261 深色侧栏展开与收起、390×844 手机，普通用户加测 1366×768 浅色展开与收起。8 组首卡和正文尺寸、位置均保持不变，无横向溢出。首次脚本误以为管理员登录直接进入后台，改为显式访问 `/admin/dashboard` 后复测通过。
- `pnpm build`（含类型检查）、`test:ci`（162 个文件、1,230 项）、样式、图标和加载检查通过。`check-ui-scope.sh` 对固定上游 `895bbb145330` 仍返回 1，109 条均与[已退役界面清单](retired-ui.md)一致，无新增缺失。
- 本地 Compose 重建至 `1da1d9c29b2a`，保留端口 18080、数据卷和运行时卷。容器内 258 个前端文件与本地构建逐字节一致，`/health` 返回 200。两条页面路由按[前端路由回退规则](../src/web.rs)在 `Accept: */*` 下返回 404，使用浏览器的 `Accept: text/html` 复测均为 200。刷新当前仪表盘后确认左侧描边完整。无数据库迁移，回退可用 `easyapi-easyapi:before-dashboard-edges-92bf475e91b0` 重建应用容器。

## 2026-12-26 新密码强度与登录回填

本地 Docker 从 `3a3f8ee4eab7` 更新至 `92bf475e91b0`。初验镜像 `b1ab282988a6` 与补充邮箱用例后的最终镜像程序摘要和前端文件一致。使用隔离网络、临时 SQLite 和合成账号验证写操作。自动填充另在当前服务的登录页直接测试，没有提交任何真实账号凭据。规则与回退说明见[页面清单](page-inventory.md#2026-12-26-设置新密码)。

| 复现与预期 | 实测结果 | 界面对照 |
| --- | --- | --- |
| 在 Chrome 触发邮箱自动填充，移入、聚焦和移出输入框，文字区域应与图标底色连续 | 旧版中间有矩形色块。用 Chrome 的 `Autofill.trigger` 确认实际进入 `:autofill`，新版本在桌面及手机的浅色与深色模式下均通过。填充区底色与外框一致，文字与光标使用当前主题前景色，聚焦仍显示外框 | 深色 [改前](screenshots/password-login-dark-before.png) · [改后](screenshots/password-login-dark-after.png)，浅色 [改前](screenshots/password-login-light-before.png) · [改后](screenshots/password-login-light-after.png) |
| 注册或重置时输入单类字符、两类字符、中文和超过 72 字节的密码 | 显示未满足的条件或强度。7 个中文字符加标点符合要求，24 个汉字再加一位数字超限。直接提交弱密码返回 400，注册验证码和重置令牌仍可用于后续合规提交 | [改前](screenshots/password-registration-before.png) · [改后](screenshots/password-registration-after.png) |
| 普通用户和管理员打开个人资料，检查当前密码、输入新密码与确认密码 | 仅新密码显示强度。桌面中文和手机英文分别完成新用户注册、改密、会话退出和重新登录。首尾空格原样保留，已有 6 位密码登录通过 | [改前](screenshots/password-profile-before.png) · [改后](screenshots/password-profile-after.png) |
| 管理员创建或编辑用户，直接提交弱密码、生成密码、编辑时留空 | 新建和改密拒绝弱密码，生成 16 位密码并默认遮挡，留空保留旧凭据。初测手机端按表格行查找编辑按钮超时，按实际卡片内的按钮重测通过 | [改前](screenshots/password-user-before.png) · [改后](screenshots/password-user-after.png) |
| 在未安装实例设置初始管理员密码 | 两种视口均验证弱密码无法继续、超长提示和合规密码放行，桌面实际完成安装。初始化之前公开配置接口返回 404，前后版本表现相同，向导正常工作 | [改前](screenshots/password-setup-before.png) · [改后](screenshots/password-setup-after.png) |

- 首次绑定邮箱的密码框显示强度并拒绝旧的弱密码，换绑邮箱的当前密码框不显示强度。桌面与手机分别验证两种模式。新增 `password::only_first_email_binding_sets_a_new_password`，使用本地签发的同一验证码在弱密码被拒后成功绑定，换绑时允许验证已有的 6 位密码。两种操作均使用新邮箱重新登录成功。
- 前端 `pnpm test:ci` 162 个文件、1,230 项通过，`pnpm build` 含 TypeScript 检查通过。改动文件 ESLint、样式、图标、加载审计通过。Chrome 覆盖 1732 × 1261 和 390 × 844。未测（跳过）其他浏览器原生回填、真实外部邮件及第三方登录，使用本地 HTTP 测试验证发码、重置与待注册会话。
- Rust 1.91 在 Docker 中使用 `cargo test --locked` 验证。密码规则单测 1 项、安装 2 项、认证 HTTP 定向 22 项通过（首轮 21 项，补充邮箱用例后全部复测）。首次编译新增重置测试时临时令牌类型不可序列化，改为借用字符串后通过。复现认证测试用 `cargo test --locked --test auth_http -- password:: password_login_checks forgot_password_hides reset_password_consumes signup_with_email_code weak_password_does_not_consume pending_account:: email_binding email_oauth:: disable_requires_both_current_password email_verification_for_factor_changes profile_form_edits`。改动 Rust 文件格式检查通过。
- 扩展认证测试 43 项中 41 项通过。使用本轮修改前的源码和测试单独复跑，确认原有两项同样失败。`signup_subscriptions_keep_order_source_and_receipts` 未查到预期订阅任务，`level_rule_editor_lists_assignments_and_preserves_default_fallback` 返回 400，提示用户 ID 无效。本轮未更改这两项业务逻辑和预期结果。
- `scripts/check-ui-scope.sh` 对固定上游 `895bbb145` 返回 1。109 个缺失路径与[已移除清单](retired-ui.md)逐项一致，与上一轮输出相同，无新增缺失。Compose 配置、端口 18080 和两个卷不变，应用容器已重建，`/health` 返回 `ok`，6 个关联页面返回 200，部署的 258 个静态文件与本地构建逐字节一致。无数据库迁移，回退可用镜像 `easyapi-easyapi:before-password-3a3f8ee4eab7`。

## 2026-12-26 禁用双因素认证与重复验证

在本地 Docker 中对比 `bbd39ca46f7a` 与 `3a3f8ee4eab7`，用 Chrome、隔离网络、临时数据库及合成的普通用户和管理员验证。截图仅包含空表单、脱敏账号和提示，未对真实账户执行绑定、禁用或改密。

| 复现与预期 | 实际结果 | 界面对照 |
| --- | --- | --- |
| 全新会话直接打开 `/login`，输入刚用于绑定的验证码。应拒绝重复使用，并保留登录弹窗 | 旧版出现翻译键和英文错误。初版修订仍未加载资料词包，将登录提示移入公共词包并补充[直接访问测试](../frontend/src/i18n/__tests__/namespaceLoad.spec.ts)。复测中英文标题和提示均正确。按真实时间等待验证器刷新后，可用新码完成同一登录挑战 | 中文 [改前](screenshots/totp-check-login-before.png) · [改后](screenshots/totp-check-login-after.png)，英文 [改前](screenshots/totp-mobile-login-before.png) · [改后](screenshots/totp-mobile-login-after.png) |
| 输入错误的 6 位码。错误通知使用当前语言，左右边框一致，长文本能换行 | 旧版把重复用码也当作普通错误。新版错误通知仅保留状态图标、文案和关闭按钮。初版在生产构建中受样式层顺序影响，改为在 Tailwind 后引入，复测左内边距 14 px、上下内边距 8 px、左右边框各 1 px，320 px 宽屏无横向溢出 | 中文 [改前](screenshots/totp-check-toast-before.png) · [改后](screenshots/totp-check-toast-after.png)，英文 [改前](screenshots/totp-mobile-toast-before.png) · [改后](screenshots/totp-mobile-toast-after.png) |
| 个人资料中禁用 2FA。必须同时校验当前密码与新的验证器码 | 旧版仅要求单项证明。新版缺任一项不能提交，支持粘贴含空格的验证码。提交刚登录用过的码或错误密码均返回 400，弹窗保留。下一组新码与正确密码提交成功后回到登录页，重新登录显示可启用 2FA。已验证 1732、1440、390、320 px 宽度，涵盖亮暗模式和两种语言 | 中文 [改前](screenshots/totp-check-disable-before.png) · [改后](screenshots/totp-check-disable-after.png)，英文 [改前](screenshots/totp-mobile-disable-before.png) · [改后](screenshots/totp-mobile-disable-after.png) |

- [HTTP 回归用例](../tests/auth_http/mfa.rs)在旧实现上首次运行 6 项失败 3 项。单独的密码或邮箱验证码均能禁用，重复验证码归为普通错误。修订后 6 项全过，覆盖开启邮箱验证、两种角色、并发禁用只成功一次、旧会话撤销、重复 5 次不增加错误计数、真正错误仍触发限制。首次绑定方式不变。
- 项目固定 Rust 1.91 Docker 环境，设置 `RUST_MIN_STACK=33554432`。扩展筛选首次 19 项通过 18 项。额外命中的 [user_levels 用户等级用例](../tests/auth_http/user_levels.rs#L27)期望 403 实得 404，换回修改前的认证模块单独复跑仍为 404。定向执行 `cargo test --locked --test auth_http -- mfa totp step_up factor 2fa google profile_ --skip user_levels::` 通过 18 项，`cargo test --locked --lib -- auth::mfa auth::email_oauth` 通过 8 项。未测（跳过）外部 Google 授权，未使用第三方真实账号。
- Windows Rust 1.96 原生测试在 [discovery.rs](../src/accounts/models/discovery.rs#L498) 已有的 `StatusCode` 导入处报 E0432，改用项目固定的 Docker 工具链复测如上。`cargo fmt --all -- --check` 有范围外既有差异。三个本次修改的 Rust 文件用 `rustfmt --edition 2024 --check --config skip_children=true` 检查通过。

## 2026-12-26 个人资料并入主导航

普通用户的个人资料应随「工作区」滚动，管理员从「系统配置」进入本人资料，折叠和手机菜单只能有一个资料入口。账户按钮仍在底部。

| 场景 | 实际结果 | 界面对照 |
| --- | --- | --- |
| 桌面个人中心 | 位于使用记录之后，折叠后图标仍可访问，当前路由只高亮一次 | 展开 [改前](screenshots/profile-main-nav-before.png) · [改后](screenshots/profile-main-nav-after.png)，折叠 [改前](screenshots/profile-main-rail-before.png) · [改后](screenshots/profile-main-rail-after.png) |
| 管理后台 | 系统设置之后保留入口，点击进入本人资料，账户菜单无重复项 | [改前](screenshots/profile-main-admin-before.png) · [改后](screenshots/profile-main-admin-after.png) |
| 手机抽屉 | 点选后抽屉关闭，底部账户按钮与导航不重叠 | [改前](screenshots/profile-main-mobile-before.png) · [改后](screenshots/profile-main-mobile-after.png) |

[菜单配置](../frontend/src/components/layout/__tests__/AppSidebar.spec.ts)和[侧栏交互](../frontend/src/components/layout/__tests__/UnifiedNavigation.spec.tsx)首次运行 40 项失败 9 项，调整后 40 项通过，包含简洁模式。部署后用同镜像隔离复测 1732 × 1261、1440 × 900、820 × 1180、390 × 844（两种角色）、320 × 568、844 × 390 共 7 组。桌面端逐帧检查悬停时按钮和弹窗边界，位移均为 0。

### 本轮前端与部署复核

- `pnpm test:ci` 通过 161 个文件、1227 项测试。类型检查、构建、修改文件 ESLint、样式、图标与加载检查通过。构建仍提示 Sass 旧接口和 Browserslist 数据更新。
- `bash scripts/check-ui-scope.sh <固定上游仓库> v0.0.103` 返回 1。报告与上次交付一致，缺少的 109 个路径逐项对应[已登记退役项](retired-ui.md)，无新增缺失。
- 用新镜像 `3a3f8ee4eab7` 重建 Compose 的 `easyapi` 服务。保留 `127.0.0.1:18080`、`easyapi_data`、`easyapi_runtime` 和原配置。启动时首次健康请求连接尚未就绪，自动重试及后续 `/health` 均正常。登录、资料、两端仪表盘、兑换和订单页面均返回 200。部署资源与隔离复测镜像逐文件一致，本地 Vite 复构的 257 份资源也一致。
- 无数据库迁移。回退可将本地备份镜像 `easyapi-easyapi:before-profile-route-bbd39ca46f7a` 恢复为 Compose 应用镜像并仅重建应用容器。回退会恢复底部资料入口和旧版单项禁用条件。

## 2026-12-26 侧栏个人资料与账户菜单

取自本地应用镜像 `fd72c59e3679` 和 `bbd39ca46f7a` 的前端资源，在隔离容器和临时数据库中用合成账户复测。浏览器为 Chrome。截图只包含侧栏相关区域。

| 复现与预期 | 实际结果 | 截图 |
| --- | --- | --- |
| 普通用户打开 `/profile`，在侧栏收起和展开时依次划过账户按钮两端、弹窗控件和退出按钮。菜单定位应保持稳定 | 在 1732 × 1261 下逐帧读取弹窗边界。原先按钮跟随指针，弹窗横向移动 2 像素、纵向移动 1 像素。两种宽度复测均为 0，弹窗宽度从 224 / 242 统一到 280 像素 | 收起 [改前](screenshots/account-profile-rail-before.png) · [改后](screenshots/account-profile-rail-after.png)，展开 [改前](screenshots/account-profile-sidebar-before.png) · [改后](screenshots/account-profile-sidebar-after.png) |
| 从管理后台或个人中心打开自己的资料，收起侧栏时仍应能识别入口 | 账户按钮上方保留独立的个人资料链接，弹窗不再重复。折叠后有提示，支持 Enter 打开、当前页高亮和浏览器返回。首次按 tooltip 角色查找超时，改用组件实际渲染的 `data-slot="tooltip-content"` 和中英文标签复测通过 | [收起提示](screenshots/account-profile-rail-hint.png) |
| 手机抽屉打开账户菜单，应同时看见资料入口。点击资料后抽屉关闭 | 在 390 × 844 下，管理员可见重播引导，用户没有管理入口。弹窗位于资料入口上方，点击可进入资料页。桌面与平板从侧栏右侧打开，桌面使用 Esc 关闭后焦点回到账户按钮 | [改前](screenshots/account-profile-mobile-before.png) · [改后](screenshots/account-profile-mobile-after.png) |
| 管理员横屏使用折叠侧栏，应能访问最后一项和底部账户入口 | 首轮 844 × 390 时中间只剩 24 像素。高度不超过 28rem 时改为顶部控件与菜单一起滚动。844 × 390、768 × 375、854 × 360 下均能到达末项，底部入口保持可见。最初脚本假定管理员登录后位于后台，实际起点为个人中心。显式从 `/admin/dashboard` 和 `/dashboard` 打开资料后，返回各自原页 | [横屏复测](screenshots/account-profile-short-rail.png) |
| 英文、触屏、自定义背景下展开主题色并重置背景 | 首轮重置按钮单独换行。320 × 568 和 390 × 844 下复测四个按钮同排，点击区域约 37 × 40 像素，重置前后弹窗边界不变 | [首次](screenshots/account-profile-appearance-before.png) · [复测](screenshots/account-profile-appearance-after.png) |

- 普通用户和管理员覆盖中英文、明暗主题、平板侧栏及抽屉、键盘、主题色、切换语言与退出登录。账号权限、资料接口和路由未变。测试使用临时账户，没有读取或改写本机用户资料。
- `pnpm test:ci` 通过 160 个文件的 1,219 项测试，其中统一导航 17 项。类型检查、生产构建、样式、图标、加载检查、改动文件 ESLint 和空白检查通过。固定上游 v0.0.103 的 `scripts/check-ui-scope.sh` 返回 1，列出的 109 个路径与[已退役清单](retired-ui.md)逐项相符，输出与改前一致。
- 本地 Compose 只重建 `easyapi`，配置哈希、端口、数据卷与运行时卷未变。首次比对时，`vendor-dayjs` 输出与引用哈希有差异。同一源码按容器的 Vite 构建参数复测，257 个静态文件与运行容器逐字节一致。`/health` 正常，`/profile`、`/dashboard`、`/admin/dashboard`、`/orders`、`/redeem` 返回 200。无数据库变更，回退可使用 `easyapi-easyapi:before-account-menu-fd72c59e3679` 重建应用。

## 2026-12-26 页面背景与加载反馈

普通用户和管理员使用 Chrome、隔离容器、临时数据库及合成账户。修改前取自镜像 `77a0f9c5b119`，复测取自运行镜像 `fd72c59e3679` 的 `/srv/web`。未使用本机业务数据或真实支付渠道。

| 复现与预期 | 实际结果 | 截图 |
| --- | --- | --- |
| 在兑换页展开侧栏账户菜单，缩小占用并保留原操作 | 1732 × 1261 中文桌面从 288 × 302 缩至 242 × 242。390 像素手机的管理员菜单从 288 × 358 缩至 272 × 314。320 像素英文界面展开配色仍无横向溢出，Esc 可关闭 | [改前](screenshots/page-account-menu-before.png) · [改后](screenshots/page-account-menu-after.png) |
| 我的订单使用相同的深色测试背景，观察侧栏、表头和列表 | 侧栏和外层面板使用 Liquid 玻璃底色。默认深色自定义背景下不透明度为 62%，减少透明度时约 73%，高对比度下使用实底。数据行及账户弹层保留实底 | [改前](screenshots/page-orders-wallpaper-before.png) · [改后](screenshots/page-orders-wallpaper-after.png) |
| 未开放充值时，面板占满内容区并居中显示提示、刷新和订单入口 | 桌面从 896 × 274 改为 1396 × 1229，手机从 366 × 250 改为 366 × 762。另在临时环境配置测试渠道，模拟首次读取返回 503，桌面和手机均能在原面板重试，恢复到充值表单 | 桌面 [改前](screenshots/page-purchase-empty-before.png) · [改后](screenshots/page-purchase-empty-after.png)，手机 [改前](screenshots/page-purchase-mobile-before.png) · [改后](screenshots/page-purchase-mobile-after.png) |
| 使用记录展开 Token 趋势，从近 24 小时切到近 7 天，再刷新 | 明细、统计和快照按 8 毫秒延时回放，桌面与手机统计区高度变化分别从 28、110 像素降为 0，加载提示均为 0 帧。520 毫秒回放可见加载反馈，保留已有统计、趋势和空结果，两端高度变化仍为 0 | 桌面 [改前](screenshots/page-usage-refresh-before.png) · [改后](screenshots/page-usage-refresh-after.png)，手机 [改前](screenshots/page-usage-mobile-before.png) · [改后](screenshots/page-usage-mobile-after.png) |

- 使用记录逐帧采样 `.usage-report` 高度、节点连接状态和加载提示可见性。用合成的非空结果，将第一次筛选延时 890 毫秒，看到加载提示后重置并用 8 毫秒返回。原统计、SVG 和记录保留到新结果到达，晚到响应未覆盖新结果。单独让明细或统计返回 503，失败区域均可重试，不再把旧记录当作新结果。
- 1500 像素中文管理端和 390 像素英文个人中心共检查 22 次页面访问，包含两端仪表盘、账号、用户、代理、流量明细与计费、订单、个人资料、密钥、工单、兑换、邀请等。加载结束后无残留进度条或页面横向溢出。未配置可用渠道时验证了暂不可用页面。未逐一实测所有弹窗、已配置渠道的在线查询和真实付款。
- 首轮样式复测发现图标层先于 Tailwind 基础层加载导致边距丢失，调整导入顺序后复测侧栏与上下边距通过。后台订单在无支付配置时按既有规则跳转，临时配置合成渠道后可打开订单与看板。旧渠道创建入口在当前版本不可用，验收未依赖该入口。部署后两次辅助检查未加载到静态目录，增加目录校验并重新运行，页面扫描和并发查询均通过。
- `pnpm test:ci` 通过 160 个文件、1,217 项测试，覆盖 160 毫秒阈值、快速完成、取消、组件卸载、空结果刷新、下拉框和按钮防重。前端类型检查、构建、改动文件 ESLint、样式、图标、加载检查及改动范围空白检查通过。固定上游 v0.0.103 的 `scripts/check-ui-scope.sh` 返回 1，109 个缺失文件与[退役清单](retired-ui.md)逐项相符，无新增缺失。
- 仅重建本地 Compose 的 `easyapi` 应用，端口、配置哈希和两个原卷保持不变。`/health` 返回正常，`/redeem`、`/orders`、`/usage`、`/purchase` 等页面返回 200。容器内 257 个静态文件与本地构建逐一比对相同。无数据库迁移，需要回退时可用 `easyapi-easyapi:before-loading-77a0f9c5b119` 重建应用。

## 2026-12-26 登录验证器粘贴与自动填充

- 复现使用隔离容器、临时数据库和合成账户。Chrome 在旧镜像 `5e4c910d6a96` 中通过标准剪贴板事件粘贴带分组空格的验证码可以登录。用 Playwright `keyboard.insertText` 直接向第一格插入同样的文本时，只填入一格，未发出验证请求。原有单格长度限制和自动填充长度限制会在清理空白前截断输入。
- 预期与复测结果一致。新版在任一格接收整段输入，清理空白和不可见分隔符后整体替换，登录只提交一次。首次补充测试在旧实现上有 5 项失败，修复后 `pnpm exec vitest run src/components/auth/__tests__/TotpDialogs.spec.tsx` 全部 8 项通过。覆盖剪贴板格式、无剪贴板数据时的直接插入、全角数字、前导零、部分及超长内容、失败重试、绑定时显式确认和停用验证。
- 使用部署镜像 `77a0f9c5b119` 和其前端资源，普通用户及管理员分别在 1280×900 亮色和 390×844 深色浏览器中完成绑定和登录。实测过期码被拒绝后清空并聚焦首格、重新插入成功、部分输入后整段粘贴、逐位输入及退格、分组自动填充。每次完整输入只发一次 `POST /api/v1/auth/login/2fa`。未使用实际用户的剪贴板、账户或验证器。外部密码管理器及用户使用的具体浏览器版本未单独联测。
- `pnpm test:ci` 通过 160 个文件、1,213 项测试。类型检查、构建、改动文件 ESLint、样式、图标与加载检查通过。固定上游 v0.0.103 的 `scripts/check-ui-scope.sh` 返回 1，109 个缺失路径与[已退役清单](retired-ui.md)逐项一致。
- 本地 Compose 仅重建应用容器，端口、数据卷及运行时卷保持原状。`/health` 正常，登录、个人资料和第三方回调页面均返回 200，在线验证码脚本与镜像一致。无数据库迁移，需要回退时可切回 `easyapi-easyapi:before-otp-5e4c910d6a96`。
- [桌面弹窗](screenshots/totp-login-desktop.png)修复前后空白状态截图完全一致，[手机深色弹窗](screenshots/totp-login-mobile.png)保留六格布局。截图不包含验证码。

## 2026-12-26 个人资料与登录方式

个人资料只保留用户名、邮箱、已配置或已绑定的 Google 账号、验证器、密码和按站点配置显示的提醒。个人验证器默认可用，已有验证器继续生效。敏感管理操作的再次验证是独立策略。旧登录方式下线后，微信支付的公众号授权仍在支付设置中。

| 核对项 | 预期与结果 |
| --- | --- |
| 登录和个人资料 | 普通用户、管理员均可编辑用户名，管理邮箱，进入验证器设置。未配置 Google 时隐藏绑定按钮。无头像上传、通行密钥、钉钉、通用 OIDC、微信登录入口。 |
| Google 登录 | 隔离容器连接本地模拟提供方，使用浏览器真实跳转与 Cookie 验证授权码、PKCE、注册密码确认、绑定、登录、二次验证和解绑。取消授权、未验证邮箱、归属冲突、重复回调均未写入新绑定。解绑后同邮箱无法直接登录。 |
| 管理设置 | 桌面英文与手机中文均验证启停、回调生成、保存后重载和不回显密钥。旧开关随保存请求提交时返回 400，未部分改写其他配置。 |
| 界面检查 | `pnpm build`（含 TypeScript 检查）与 `pnpm test:ci` 通过，160 个测试文件共 1,209 项。改动的 39 个 TS / TSX 文件通过 ESLint，样式、图标和加载状态审计通过。 |
| 上游差异 | `bash scripts/check-ui-scope.sh <基线仓库> v0.0.103` 返回 1。逐项对照[旧路径清单](retired-ui.md)，109 个路径全部登记。本次新增 10 个旧登录、头像及通行密钥组件或视图。 |

首次验证中，旧登录测试仍预期已下线的入口可调用，升级断言仍查询管理端全局开关。更新为验证路由和字段缺失。管理员邮箱身份写入曾因 SQL 占位符数量不符返回 503，修正后重新验证权限、重复绑定、归属冲突和回滚。第三方注册设置测试也拆分为保存有效参数与拒绝旧字段两组。外部 Google 授权和真实邮件投递未测，隔离测试未使用真实账号及第三方密钥。

在 Docker 的 Rust 构建阶段运行以下定向检查，合计 40 项通过。随后仅删除了未被调用的钉钉属性同步辅助方法，按最终源码重新构建发布镜像并复测浏览器流程。

- `cargo test --locked --test auth_http` 筛选个人资料、登录来源配置、邮箱绑定、管理员修复、Google、2FA 和微信支付相关用例，26 项通过。
- `cargo test --locked --lib -- auth::email_oauth auth::mfa settings::captcha::action::deployment_tests` 通过 10 项，覆盖会话失效、身份归属、已绑定用户邮箱变化、首次绑定与授权回调。管理员在隔离环境中还完成了启停验证器、修改密码及重新登录。
- `cargo test --locked --test session_upgrade -- v76_upgrade v77_upgrade`、`cargo test --locked --test profile_upgrade` 及 `cargo test --locked --test backup -- wal_snapshot` 通过 4 项。覆盖旧头像删除、已登记验证器与身份归属保留、升级重跑、备份清理临时绑定请求。启用 `legacy-postgres` 的用户导入程序编译检查通过，未连接真实旧库。改动范围内 Rust 格式检查通过。
- 本地应用由镜像 `a69070ab46fa` 更新为 `5e4c910d6a96`。保留 `easyapi_data`、`easyapi_runtime` 和原端口，数据库由 476 升至 477。启动初次探测连接提前关闭，重试与后续访问 `/health` 均返回正常，容器重启次数为 0。SQLite 完整性正常，外键错误、头像列、旧验证开关和旧登录运行表均为 0。用户、管理员和验证器数量与升级前相同。未授权读取资料、查看 2FA 或发起绑定返回 401，旧登录与 Passkey 入口返回 404。未配置 Google 时公共登录开关为关闭状态。
- 需要回退时先停止写入，保全升级后的数据，再将升级前数据库备份恢复至原数据目录，沿用原签名密钥并启动旧镜像。切回旧快照会丢失快照后的写入，须提前对账。仅替换镜像无法恢复已删除的列。

截图均使用隔离环境中的合成账户，不含真实用户、密钥和验证器二维码。

| 场景 | 调整前 | 调整后 |
| --- | --- | --- |
| 普通用户桌面 | [原资料页](screenshots/profile-desktop-before.png) | [个人资料](screenshots/profile-desktop.png) |
| 手机深色模式 | [原头像区](screenshots/profile-mobile-before.png) | [资料与 2FA](screenshots/profile-mobile.png) · [已绑定 Google](screenshots/profile-google-linked.png) |
| 管理员与新用户 | — | [管理员资料](screenshots/profile-admin.png) · [Google 设置](screenshots/profile-google-settings.png) · [注册密码确认](screenshots/profile-google-register.png) |

## 2026-12-26 注册、密钥弹窗与个人仪表盘

个人仪表盘原本重复侧栏入口，注册时容易输错密码，创建密钥时开关的触控区超出正文，两条滚动条占用了表单空间。以下截图取自隔离环境的空表单和个人概览。

| 场景 | 调整前 | 调整后 |
| --- | --- | --- |
| 个人仪表盘 | [顶部快捷操作](screenshots/personal-home-before.png) | [概览和用量筛选](screenshots/personal-home.png) |
| 邮箱注册 | [原表单](screenshots/registration-before.png) | [确认密码](screenshots/registration.png) |
| 手机注册，深色 | [原表单](screenshots/registration-mobile-before.png) | [确认密码](screenshots/registration-mobile.png) |
| 创建密钥 | [原弹窗](screenshots/key-dialog-before.png) | [并排字段和可选设置](screenshots/key-dialog.png) |
| 手机创建密钥，深色 | [原弹窗](screenshots/key-dialog-mobile-before.png) | [单列布局](screenshots/key-dialog-mobile.png) |

用 Chromium 加载本地应用静态资源，把测试 API 指向同镜像的临时容器，禁用外网，使用内存数据卷和合成用户。覆盖中文亮色桌面、中文深色手机、英文桌面和窄屏。没有向正式实例提交表单、发送真实验证邮件或调用外部账号。

- 普通用户进入 `/dashboard`，正文不再有跨页链接或快捷导航，刷新能重新请求统计，侧栏保留。直达 `/keys?create=1` 仍能打开表单。
- 在 `/register` 留空确认密码、输入不同密码、重新修改第一遍密码，均阻止提交。两次一致后直接注册成功。模拟启用邮箱验证后能转到验证页，确认值不进入请求或待验证资料。
- 在 `/keys` 创建、编辑密钥，切换自定义密钥、IP、速率和有效期，核对草稿、额度和保存结果。以正文滚动尺寸减去可见尺寸衡量溢出，1732 × 1261 下默认创建表单由横向 9、纵向 7 像素降至 0，390 × 844 下由 11、13 像素降至 0。320 × 640 下两项也均为 0。展开全部选项后窄屏允许正文纵向滚动，可直接访问底部按钮。
- 管理员实测分组、账号、用户弹窗。320 像素宽时长表单可纵向浏览，无横向溢出。检查多分组搜索与展开、模型列表和提示层。1280 和 390 像素宽时分组、账号新增及编辑均返回 200。个人资料启用二次验证弹窗在 390 × 844 和 720 × 420 可打开并取消，无溢出。登录、设置、停用和敏感操作的验证码输入由组件测试覆盖，未绑定真实验证器。
- 首轮调整账号表单后修正一处 JSX 条件表达式，复测类型检查通过。浏览器脚本改为等待弹窗布局稳定、悬停检查实际提示层、手机定位卡片后复测通过。隔离环境首次缺少二次验证密钥，改用临时密钥后复测通过。
- 在 `frontend` 执行 `pnpm test:ci`，161 个文件、1,214 个用例全部通过。`pnpm build` 含类型检查，构建通过。样式、图标、加载检查及本次 TSX/TS 文件 ESLint 均通过。固定上游 `v0.0.103` 执行 `scripts/check-ui-scope.sh` 仍返回 1，报告的 99 个旧路径与[已登记清单](retired-ui.md)逐一相符，与改动前无差异。
- 重建本地 `easyapi` 应用后运行镜像 `a69070ab46fa`，端口 `127.0.0.1:18080`、配置、数据卷和运行时卷保持不变。`/health` 返回正常，注册、仪表盘、密钥、分组及账号页面均返回 200。无数据库迁移，可用保留镜像 `easyapi-easyapi:before-dialogs-db303ebf97e2` 回退。

## 2026-12-26 平台设置

原页面用整张卡片重复说明一个开关，站点信息和链接分散在多行。现将品牌、联系与链接并排，窄屏自动换行，仅管理员访问保留一行开关和影响说明。两个标签共用一个表单和保存入口。

| 界面 | 调整前 | 调整后 |
| --- | --- | --- |
| 站点与链接 | [原页面](screenshots/platform-settings-before.png) | [双栏表单](screenshots/platform-settings.png) |
| 布局 | [原页面](screenshots/platform-layout-before.png) | [首页、列表与端点](screenshots/platform-layout.png) |
| 手机深色主题 | [原页面](screenshots/platform-settings-mobile-before.png) | [单栏表单](screenshots/platform-settings-mobile.png) |

- 浏览器加载本地 Docker 的前端资源，接口请求仅发往无外网、使用临时内存卷的同版本服务。管理员在 320、390、820、1280、1732 像素宽度下打开 `/admin/settings`，检查中英文和深浅主题。两个标签及手机新增端点均无横向溢出。初测小屏保存按钮另起一行，收紧标签和按钮后复测同排。普通用户在桌面和手机直达均被拦截。
- 上传超过 300 KB 的图片显示错误，上传小 SVG 后可预览并恢复默认标志。切换预设与自定义颜色、修改站点信息后切到布局，编辑首页、分页和端点，切回后草稿保留。默认每页 3 条时未发送更新请求。改为 25 并填写 `20, 10, 25, 25` 后保存，`PUT /api/v1/admin/settings` 仅含平台的 14 个字段。接口回读与刷新确认分页选项为 `10, 20, 25`，自定义端点添加和移除均已保存。加载设置返回 503 时禁用提交。
- 复查访问与用户、邮件与运维、订单设置的标签和保存入口，以及支付帮助图片上传与移除。初测把备份分页按钮计入标签，模拟故障时漏匹配时区参数，测试初始化脚本还在邮件预览沙箱访问了本地存储。限定主导航和顶层窗口、按请求路径匹配后复测通过，未改变预览沙箱。
- [平台组件用例](../frontend/src/views/admin/settings/__tests__/PlatformSettings.spec.tsx)最初使用不同的 MobX 初始化方式，改用页面实际的 `reactive` 后复测无该警告。前端 `pnpm test:ci` 通过 158 个文件、1204 项测试。类型检查、构建、改动文件 ESLint、样式、图标和加载检查通过。构建仍提示 Sass 旧接口与 Browserslist 数据更新。固定上游 v0.0.103 范围检查返回 1，99 个差异与[退役清单](retired-ui.md)完全一致。
- 本地应用已重建并运行镜像 `db303ebf97e2`。前端设置页脚本和样式与本地构建校验值一致，`/health` 和请求 HTML 的 `/admin/settings` 均返回 200。原端口、数据卷、运行时卷和密钥保持不变，无数据库迁移。未向本地站点提交设置，回退可使用 `easyapi-easyapi:before-settings-aa770707c478`。

## 2026-12-26 EasyApi 默认标志

旧版图形和图像标题仍指向 EasySub2api。新标志使用[透明 SVG](../frontend/public/logo.svg)，保留原有地址和站点自定义设置。对比[更新前](screenshots/logo-before.png)与[更新后](screenshots/logo-after.png)，另见[手机登录](screenshots/logo-mobile.png)、[侧栏](screenshots/logo-sidebar.png)和[移动抽屉](screenshots/logo-drawer.png)。

- 浏览器核对桌面浅色、深色及 320 和 390 像素宽的手机登录页。默认标志无圆角裁切，导航链接及版本更新区域保持分开。首次测量侧栏图标为 30 × 32，按钮边框和内边距占用宽度。去掉多余内边距后，在隔离实例上以普通用户和管理员分别复测，展开、折叠及抽屉内均为 32 × 32，手机顶栏为 28 × 28，跳转目标正确。初次手机抽屉检查受登录校验提示和引导遮挡，复测使用已读引导的临时会话，等提示消失再操作。
- 登录、注册、公开首页两种布局和 Key 查询页共 7 组窗口配置。浏览器对公开配置使用受控响应，分别检查自定义 PNG、清空和无效地址，页面与标签图标同步，未改本地站点配置。检查 16 像素图标以及深浅底色下的[预览](login-visuals.md#easyapi-标志)。
- `pnpm test:ci` 通过 157 个文件、1199 项测试。类型检查、构建、修改文件 ESLint、图标与加载检查通过。样式初检发现同一行遗留两条旧选择器，移除后复查通过。构建仍有 Sass 旧接口和 Browserslist 数据更新提示。固定上游范围检查退出码为 1，99 条路径与[已登记的退役项](retired-ui.md)逐项一致，本次无新增。
- 本地 Compose 已重建应用，运行镜像 `aa770707c478`。端口、数据卷、运行时卷与密钥保持原样，无数据库迁移。`/health`、`/logo.svg` 和带 `Accept: text/html` 的 `/login` 均返回 200。直接用未声明 HTML 的命令行请求访问登录路由按原有规则返回 404。图标为 `image/svg+xml`，内容与源文件一致。可用 `easyapi-easyapi:before-logo-4bfb0e2082b8` 回退。

## 2026-12-26 登录页流线背景

此前独立的插画栏占用较大，手机上会把登录表单往下推。本次用[内联流线](login-visuals.md)代替芯片插画，表单始终居中。对照图均为空表单。

| 浏览器窗口 | 调整前 | 调整后 |
| --- | --- | --- |
| 浅色桌面 1498 × 1261 | [芯片](screenshots/login-tech-day.png) | [流线](screenshots/login-flow-day.png) |
| 深色桌面 1440 × 900 | [芯片](screenshots/login-tech-dark.png) | [流线](screenshots/login-flow-dark.png) |
| 竖屏 390 × 844 | [芯片](screenshots/login-tech-mobile.png) | [流线](screenshots/login-flow-mobile.png) |
| 横屏 812 × 375 | [芯片](screenshots/login-tech-landscape.png) | [流线](screenshots/login-flow-landscape.png) |

- 在本地 Docker 的 `/login` 上，Chrome 分别以 1366 × 768、390 × 844 和 320 × 568 窗口验证曲线起伏与光点移动。将动画时间设置到 0 至 71 秒内的 10 个时间点，包含 14 秒循环边界。表单、卡片、页头边界稳定，输入框点击正常。初测手机背景在两端被截断，取消 SVG 默认宽度限制并调整竖屏角度后通过。
- 初次切换系统减少动态效果时，全局规则会触发短暂的 SVG 描边过渡。对流线禁用额外过渡后，切换当帧和重绘后均无背景动画，恢复偏好后可正常播放。构建产物和页面请求中均无旧版芯片 WebP。
- 当前邮箱密码模式下测试 495 个窗口尺寸，表单居中，无横向溢出、页头页脚遮挡或提交按钮移出首屏。另测 27 组路由、配置、尺寸和语言组合，覆盖长站名、可选登录方式、输入提示、密码可见性、键盘顺序、主题与语言切换。多入口长表单允许纵向滚动。
- 隔离临时实例实测管理员和普通用户的桌面、手机密码登录及跳转均通过，错误密码返回 401，重试返回 200。注册、密码找回和重置、二次验证弹窗用受控响应验证。未使用真实第三方授权、邮件、硬件通行密钥及二次验证码。
- `pnpm build` 含类型检查，`pnpm test:ci` 共 157 个文件、1194 项测试通过。变更文件 ESLint、样式、图标和加载检查通过。构建仍有 Sass 旧接口及 Browserslist 数据更新提示。执行 `bash scripts/check-ui-scope.sh <固定上游仓库> v0.0.103` 返回 1，逐项比对 99 条均为[已登记的退役路径](retired-ui.md)，本次未新增。
- 构建并重建本地 EasyApi 应用容器后，运行镜像为 `4bfb0e2082b8`，保留原数据卷、运行时卷及密钥。`127.0.0.1:18080` 上的 `/health` 和 `/login` 均返回 200。无数据迁移，回退镜像为 `easyapi-easyapi:before-login-flow-62ab4d6ca2ee`。

## 2026-12-26 登录页视觉设计

将原单卡登录页改为[响应式网关插画和登录表单](../frontend/src/components/auth/LoginLayout.tsx)。桌面浅色 1498 × 1261 [改前](screenshots/auth-login-1498-after.png) / [改后](screenshots/login-tech-day.png)，手机深色 390 × 844 [改前](screenshots/auth-login-390-after.png) / [改后](screenshots/login-tech-mobile.png)。另见[深色桌面](screenshots/login-tech-dark.png)、[手机横屏](screenshots/login-tech-landscape.png)和[插画来源](login-visuals.md)。改前截图与本轮改动前重新采集的空表单逐字节相同。

| 验证范围 | 预期与实际结果 |
| --- | --- |
| 页面布局 | 在 Docker 提供的 `/login` 上使用 Chrome，保持实例当前邮箱密码模式，在 320 至 1920 像素宽、375 至 1261 像素高的 495 种尺寸组合中检查页面宽高、图文边界和提交按钮位置。第一次横屏 812 × 375 多出 13 像素滚动，375 × 667 多出 9 像素。改用横屏两栏、竖屏按表单剩余高度缩放插画后复测，未见意外滚动、图文重叠或按钮超出首屏。 |
| 主题、语言与入口 | 27 组尺寸、配置及路由组合通过。实测深浅主题首屏分别只请求对应的一张 WebP，启用减少动态效果后信号动画停止。切换主题和中英文保留已填信息，页签标题同步变化，密码仍隐藏。Tab、空格、显示密码、长站名和英文输入提示通过。临时替换公开配置响应检查可选登录方式，入口多时允许纵向滚动，无横向溢出。双列按钮检查改用浏览器返回的布局小数值，避免取整产生 1 像素误差。 |
| 隔离账号登录 | 使用本次镜像、禁用外网和内存卷启动临时实例，浏览器加载本地正式静态资源，API 转至隔离实例。管理员在 1498 和 320 像素宽、普通用户在 1280 和 390 像素宽均通过真实密码登录并跳回原请求的仪表盘。短密码被前端拦截，提交中输入与按钮锁定。手机错误密码返回 401，重试成功返回 200。临时容器及数据已移除。 |
| 关联流程 | 320 和 1280 像素宽分别用受控响应验证注册邀请码和优惠码、注册失败保留表单、找回密码、重置密码、二次验证弹窗。第三方服务、真实邮件、硬件通行密钥和真实二次验证码未联测，未使用个人凭据。 |
| 前端检查 | `pnpm typecheck`、`pnpm build`、变更文件 ESLint、`style:check`、`icons:check`、`loading:check` 和 `pnpm test:ci` 通过。共 157 个测试文件、1194 项测试。构建仍提示 Sass 旧接口和浏览器兼容数据更新。 |
| 上游范围 | `bash scripts/check-ui-scope.sh <固定上游仓库> v0.0.103` 退出 1。逐路径比对，99 项均已登记在[退役清单](retired-ui.md)，本次没有新增缺失。 |
| 本地部署 | `docker compose build easyapi` 后仅重建应用，运行镜像 `62ab4d6ca2ee`，端口仍为 `127.0.0.1:18080`，保留 `easyapi_data`、`easyapi_runtime` 和原密钥。健康检查及登录页均返回 200。没有数据库升级。回退镜像为 `easyapi-easyapi:before-login-design-04ab67ac2aef`。 |

## 2026-12-26 登录与密码表单

在本地 Docker 的 `/login` 复现了邮箱图标遮字、密码锁图标压到边框和显示密码按钮另起一行。旧页面用绝对定位叠放图标，未给实际输入控件预留空间。改为 [LiquidInput 的内置前缀和密码按钮](../frontend/src/components/auth/AuthForm.tsx)，同时清理 128 个仅供这些认证界面使用的样式别名。对比生成样式后，其余选择器和声明一致。

| 验证 | 结果 |
| --- | --- |
| 登录前后截图 | 桌面 1498 × 1261 [修复前](screenshots/auth-login-1498-before.png) / [修复后](screenshots/auth-login-1498-after.png)，深色手机 390 × 844 [修复前](screenshots/auth-login-390-before.png) / [修复后](screenshots/auth-login-390-after.png)。均为空表单。 |
| 浏览器布局 | Chrome 检查 18 组页面、尺寸、语言和配置组合，覆盖 320 至 1498 像素宽、平板和横屏。输入框与主按钮等宽、高 44 像素。登录图标居中且与文本区域无交叠。Tab、空格及点击切换密码通过。窄屏单点登录名称初测撑宽按钮，英文注册与重置提示初测被截断。修正后复测所有页面无横向溢出，输入提示文字实测可完整显示。双列第三方入口按整行总宽核对。 |
| 密码登录 | 同镜像的断网临时容器使用两个内存卷，在临时库安装并创建合成账号。通过实际前端访问受保护页面，管理员与普通用户各跑桌面和移动两种尺寸。短密码未发起请求，错误密码返回 401，重试成功返回 200。请求期间表单锁定，成功后分别回到原管理端和个人仪表盘。 |
| 可选流程 | 使用浏览器隔离响应验证自定义品牌、配置显隐、长名称、注册必填邀请码、优惠码校验、注册冲突后保留表单、两次密码不一致、找回与重置成功状态、二次验证弹窗。首次注册脚本在路由替换前填写了旧表单，等待注册页专属控件就绪后，320 和 1280 像素复测通过。未联测外部邮件、第三方授权、硬件通行密钥、外部验证码和真实动态口令。 |
| 前端检查 | 在 `frontend` 运行 `pnpm build`（含类型检查）、`pnpm test:ci`（157 个测试文件，1,193 项通过）、`pnpm style:check`、`pnpm icons:check`、`pnpm loading:check` 和改动文件 ESLint，均通过。新增[登录回归用例](../frontend/src/views/auth/__tests__/LoginView.spec.tsx)。 |
| UI 范围 | `bash scripts/check-ui-scope.sh <上游仓库> v0.0.103` 退出 1。固定提交 `895bbb145` 下列出的 99 个缺项与[退役清单](retired-ui.md)逐项一致，没有新增缺项。 |
| 本地部署及回退 | Compose 服务 `easyapi` 已使用镜像 `04ab67ac2aef` 重建。端口 `127.0.0.1:18080`、卷 `easyapi_data` 和 `easyapi_runtime` 不变。健康检查 200。首次未声明接收 HTML 的请求按 [SPA 路由规则](../src/web.rs) 返回 404，携带 `Accept: text/html` 复测登录页 200，浏览器直达通过。无数据库迁移。回退可将 `easyapi-easyapi:before-auth-ui-8a52698f1ba9` 重新标为 `easyapi-easyapi:latest` 后仅重建该服务。 |

## 2026-12-26 账号批量操作

[账号列表](../frontend/src/views/admin/AccountsView.tsx)的操作范围和数据格式见[功能清单](page-inventory.md#2026-12-26-账号批量操作)。目标是仅处理本页勾选的账号，配置文件可在没有源站分组和代理的新站导入。所有写入验证使用临时 SQLite 库或断网、临时卷的同版本容器。没有使用真实凭据或请求真实上游。

| 检查 | 预期及实际结果 |
| --- | --- |
| 桌面与手机 | 浏览器读取本机容器发布的前端资源，API 指向隔离容器。1498、1280、390、320 像素，中英文和明暗主题都只显示五项操作。空列表可导入，其他四项禁用。普通用户在桌面和手机直达均返回个人仪表盘，调用管理接口返回 403。 |
| 导出与导入 | 同选一个 OAuth、一个 API Key，取消确认时无请求。TXT 精确匹配一行登录资料，跳过 API Key。JSON 有两个账号，未出现分组、代理、调度、倍率或本地 ID。导回原站报告重复，换用独立的合成凭据后新增一条，关闭弹窗即刷新。 |
| 编辑与归档 | 隔离库 6 条中选 2 条，提交后仅这 2 条的优先级改变。再次选中归档后留下其余 4 条。首次脚本定位到了库组件的隐藏输入框，改用可见复选框复测通过。 |
| 服务端 | Docker 中执行 `RUST_MIN_STACK=33554432 cargo test --locked --test auth_http -- account_export accounts::ordinary_backup_preview accounts::account_bundle accounts::login_records_ accounts::import_accepts_null_numeric`，15 项通过。覆盖普通用户、管理密钥、二次验证开启但未绑定、空选择、失效选择、影子账号、混合结果、异库还原、预检、回执重放和存储故障回滚后重试。见[新增用例](../tests/auth_http/account_export_selected.rs)。未用真实 TOTP 完成授权。 |
| 首测与复测 | 首轮 11 项通过、3 项失败。已恢复原接口 `Cache-Control: no-store`，将两条旧用例改为检查已退役的保护与请求完整性字段不回写，14 项复测通过。新增原库回导用例曾多创建 1 条，现对同名候选补查核心凭据，去掉本地扩展后不重复创建。同名不同凭据仍能新增。加入写入中断用例后 15 项通过。 |
| 前端 | `pnpm build`（含类型检查）、`pnpm test:ci`（156 个文件，1,188 项）、改动范围 ESLint、`style:check`、`icons:check`、`loading:check` 通过。首次 320 像素英文按钮溢出 8 像素，手机长列表滚动后批量栏不可见。缩短标签并调整卡片裁切后，四个宽度的按钮均无溢出，手机滚动后仍可用。 |
| 固定上游 | `bash scripts/check-ui-scope.sh <固定上游仓库> v0.0.103` 返回 1。对照 [99 条已退役路径](retired-ui.md#路径清单)，集合一致，无新增差异。 |
| 本机部署 | `docker compose build easyapi` 后以 `up -d --no-build --no-deps --force-recreate easyapi` 重建应用，镜像 `8a52698f1ba9`。`127.0.0.1:18080` 和两个命名卷保持不变，`/health` 返回 200，未认证的导入、预检与导出均返回 401。重建前后均为 1 个用户、0 个上游账号、0 个代理，无外键异常。无数据库升级，保留旧镜像 `easyapi-easyapi:before-account-portable-c70679508514`。 |

合成账号截图　[调整前](screenshots/account-batch-before.png) · [调整后](screenshots/account-batch-after.png) · [移动端](screenshots/account-batch-mobile.png) · [空列表导入](screenshots/account-batch-import.png)。截图中 OAuth 用量获取失败源于测试容器断网，未进行真实上游联测。

## 2026-12-26 本机运行库演示数据清理

**预期**　清空本地站点的演示业务及其衍生记录，保留原管理员、登录会话、钱包、系统测试身份、真实配置和真实操作记录。

- 按[前次隔离演练](#2026-12-26-项目清理)的方法核对导入前后快照、主键和关联关系。再次核实 35 个上游账号和 5 个支付渠道均使用演示配置。与前次相比，多识别出 78 条演示账号的失败或中断额度测试，以及 1 条与演示账号复制时间吻合的过期回执。
- 本次按维护者要求对运行库执行清理。先在断网的临时副本演练，停止本机应用并取得独占锁后，重新备份最新库并逐表核对。事务内共清理 57 张表的 8,589 条记录。模拟中断回滚后原始数据一致，重复清理无新增变动，提交前双向比对 429 张表的保留数据均一致。没有使用先前的演练副本覆盖运行库。
- 服务启动后，运行库与备份的 `PRAGMA integrity_check` 均为 `ok`，`PRAGMA foreign_key_check` 均无异常。逐表扫描已知演示名称、邮箱域名和示例地址，没有命中。恢复运行后后台任务继续写入真实日志和监控采样，清理数以事务内核对结果为准。
- 从浏览器核对原管理员可继续访问后台。用户列表仅 1 名管理员，账号、分组、代理、积分变动和工单列表均为 0 条。导入前已软删除的默认分组保持原状态。管理仪表盘的密钥数、账号数、累计请求和 Token 均为 0。原标签页刷新并清除过期勾选后也显示 0 条。
- 同一个 Docker 容器恢复运行，端口、镜像、原数据卷和运行时卷均不变。`/health` 正常，未登录访问用户和账号管理接口均返回 401。本次仅操作本地业务数据并更新记录，无代码、配置或数据库结构变更。备份和清理清单仅保存在本机。恢复备份会回到清理前的状态，需先保护此后新增的数据。

## 2026-12-26 账号详情与加载状态

**复现条件**　以本地 Docker 的新旧前端资源配合断网临时实例，使用合成的 API Key 账号、OAuth 账号和统计值。将表头列宽拉至合计 1,592 px，展开首行，横向滚至末尾。在请求返回前分别检查初次加载、保留现有行的刷新和展开区统计，在 503 响应后点击重试。截图只使用隔离样本。

| 场景 | 调整前 | 调整后 |
| --- | --- | --- |
| 桌面展开详情 | [统计超出可见范围](screenshots/account-usage-details-before-1498.png) | [连接信息与四个周期](screenshots/account-usage-details-after-1498.png) |
| 手机展开详情 | [需横向查看](screenshots/account-usage-details-before-390.png) | [双列用量卡](screenshots/account-usage-details-after-390.png) |
| 桌面初次加载 | [占位行](screenshots/account-usage-loading-before-1498.png) | [居中加载](screenshots/account-usage-loading-after-1498.png) |
| 手机初次加载 | [占位卡片](screenshots/account-usage-loading-before-390.png) | [居中加载](screenshots/account-usage-loading-after-390.png) |

- [账号详情](../frontend/src/components/admin/account/AccountRowDetails.tsx)在 1498 px 宽的窗口中从 1,592 px 收至 1,133 px 可见区，原先超出视口的 10 处表头与数值消除，左右滚动时边界保持不变。390 px 窗口原先有 5 处越界。1498、[1280 英文深色](screenshots/account-usage-details-en-1280.png)、1024、768、390、320 px 复测均无裁切或整页横向溢出。第一版的 13 位 Token 数在手机换行，调整字号和单位顺序后，同一数字在桌面及[手机](screenshots/account-usage-large-390.png)均完整占一行。
- [桌面刷新](screenshots/account-usage-refresh-1498.png)及[手机刷新](screenshots/account-usage-refresh-390.png)保留已展开的统计值，等待时旧行不可操作。API Key 编辑弹窗正常，关闭后仍可重新展开。模拟统计失败后能独立重试。OAuth 资料在 1498、390、320 px 可编辑并取消。局部窗口统计优先于 30 天汇总中的同名窗口。77 条记录触发虚拟滚动后可滚到末行并返回首行，展开区正常恢复。
- 在桌面和手机上延迟 IP 管理、归档账号、个人密钥、邀请返利、个人仪表盘及公开查额度页的请求。每个受测等待区域有一个带本地化状态的进度圈，完成或失败后退出。手机开启减少动态效果后检测到动画为 `none`。普通用户直达账号管理被拦截。未连接真实上游，未修改实际账号与密钥。
- [加载测试](../frontend/src/components/common/__tests__/LoadingState.spec.tsx)和[账号详情测试](../frontend/src/components/admin/account/__tests__/AccountRowDetails.spec.tsx)新增 11 项。首次 OAuth 测试遗漏已配置登录账号的标记，并使用了错误的输入事件，补全标记并触发实际的 input 事件后通过。样式检查首次指出 20 个过期例外，随旧类一起删除，后续还移除了公开查询按钮旧图标的例外。未放宽审计规则。
- 在 `frontend` 运行 `pnpm test:ci` 通过 155 个测试文件、1,184 项测试。依赖检查、`typecheck`、`build`、`style:check`、`icons:check`、`loading:check` 和变动范围 ESLint 均通过。固定版 `bash scripts/check-ui-scope.sh <固定仓库> v0.0.103` 返回 1。原有 98 项差异之外，仅新增已删除的 `components/common/Skeleton.tsx`。核对[完整路径表](retired-ui.md)与脚本输出一致。
- 重建 EasyApi 镜像和应用容器，核对后端程序摘要、运行环境、端口和两个原命名卷均未改变。`/health` 正常，未登录访问账号管理接口为 401。首次未指定 HTML 请求头的路径探测返回 404，按[站点路由逻辑](../src/web.rs)使用 `Accept: text/html` 重试，账号列表、IP 管理、个人密钥和公开查额度页均为 200。无数据库迁移。

## 2026-12-26 IP 管理表格

在相同的 1498 × 1261 窗口、8 行合成代理记录下，[IP 管理](../frontend/src/views/admin/ProxiesView.tsx)原先的勾选列实际宽度是 34 px，固定名称偏移是 52 px。表头和正文都多出 18 px 空隙，协议列也被覆盖 18 px。原列表占满可用高度，末行到分页间距达 651 px。

[DataTable](../frontend/src/components/common/DataTable.tsx)为自定义选择列和内置勾选列使用同一套固定列规则。IP 管理启用 [fitRows](../frontend/src/components/layout/AdminPageLayout.tsx)，长表仍在内容区滚动。验证用断网临时实例和保留地址段内的合成代理，不访问真实代理。截图中的连接结果只属于隔离环境。

| 场景 | 修改前 | 修改后 |
| --- | --- | --- |
| 中文亮色，1498 px | [左侧空隙及过远的分页](screenshots/ip-list-before-1498.png) | [勾选列和名称相接](screenshots/ip-list-after-1498.png) |
| 中文深色，390 px | [手机卡片](screenshots/ip-list-before-390.png) | [手机卡片](screenshots/ip-list-after-390.png) |

| 修复后，23 条记录 | 第一页，20 条 | 末页，3 条 |
| --- | --- | --- |
| 中文亮色，1280 px | [列表滚动](screenshots/ip-page-1280.png) | [分页随内容收起](screenshots/ip-page-last-1280.png) |
| 英文深色，1024 px | [列表滚动](screenshots/ip-page-1024.png) | [分页随内容收起](screenshots/ip-page-last-1024.png) |

- [组件测试](../frontend/src/components/common/__tests__/DataTableActions.spec.tsx)覆盖两种勾选列和操作列已保存宽度，共 3 项通过。
- 浏览器实测初始状态的表头、正文前两道列间距均为 0 px，左右滚动时勾选与名称仍相接。中文亮色 8 行的末行到分页间距为 16 px，英文深色 1280 px 下为 15 px。
- 每页 20 条时，第一页内部滚动，点击第二页请求 `page=2`，仅剩 3 行时分页随表格收起。返回第一页回到表格顶部。管理员空列表显示「暂无代理」，桌面和移动端可打开并关闭添加弹窗，无整页横向溢出。普通用户请求代理列表返回 403。未测试外部代理可达性。

## 2026-12-26 项目清理

**预期**　下线实现和本机演示记录可独立清理。现行页面、管理权限、网关注册、账务与历史导入保持原先行为。保留测试需要的合成输入和旧版导入结构，不新增数据库迁移。

**范围**　按应用、动态导入和测试入口移除 117 个前端文件，包含 70 个 TSX、22 个 TS 和 25 个 CSS。同步清理废弃的样式选择器、文案、9 份旧模板说明及孤立截图。184 份未执行的文本规格已逐一核对历史对象并保留[索引与读取方式](../frontend/legacy-specs/README.md)。后端移除 52 个 Rust 文件和 5 个旧查询片段，集中在未挂载的渠道监控、订阅管理、旧平台调度和预热模拟。已发布迁移、OpenAI 调度、共享协议、自定义端点、历史对账及到期任务保留。仅用于接口契约回归的部分旧平台请求构造移入测试编译范围。

| 检查 | 复现和实际结果 |
| --- | --- |
| 前端单测 | 清理前 7 项失败并有未捕获错误，包含已下线页面断言、过期接口和测试环境的 AbortSignal。第一次复测还暴露分页回顶选择器问题。修正后 `pnpm --dir frontend test:ci` 通过 153 个文件、1,173 项。下线模块的 5 个测试文件随原逻辑移除，两个固定列测试新增 |
| 资源与静态检查 | `source:check` 通过 806 个应用与测试源文件，`typecheck`、`build`、`style:check`、`icons:check`、`loading:check` 通过。对变动的 TS、TSX 和新审计脚本运行 ESLint，零警告。`git diff --check` 和改动范围的 Rust 格式检查通过 |
| Rust 编译与单测 | 宿主 Windows 工具链受 OpenSSL 环境限制，使用 Docker 的 Rust 1.91。首次检查发现旧图片与注册测试接口过时，清理中还发现容量类型、会话窗口测试引用和状态索引问题。修正后 `cargo check --locked --workspace --all-features --all-targets` 与默认库检查通过。账号连接、会话、历史回执、到期提醒、并发、网关策略和 HTTP 请求适配共 54 项，`signup_defaults`、`image_request` 共 4 项，`gateway-core` 5 项通过。默认库仍有 97 条编译告警，主要为未使用的内部定义或字段 |
| 路由 | 按 [HTTP 范围脚本](../scripts/check-http-scope.py)提取固定 Go 基线，用 [Rust 路由探针](../examples/http_route_inventory.rs)分别运行本轮改动前的源码副本和清理后的源码。715 个样例路径包含固定上游与本项目扩展入口，默认和 `setup-diagnostics` 两种构建各检查默认及可选配置。全部输出逐字节一致。固定历史口径仍有 102 个方法与模板组合未匹配，清理前后相同。仅核对注册，未作全功能验收 |
| 旧文件核对 | `bash scripts/check-ui-scope.sh <固定仓库> v0.0.103` 返回 1。清理前 34 项，清理后 98 项，新增的 64 条均能对应到移除清单。未改变检查规则，见[逐项清单](retired-ui.md) |
| 页面与权限 | 使用实际构建资源和隔离实例。桌面管理员验证账号列表与编辑、自定义端点、仪表盘、运行状态、积分变动、账号收益和分组。普通用户验证仪表盘、密钥、使用记录、邀请、兑换和充值。手机复查账号、积分变动及个人端主要入口。普通用户直达管理地址被拦截，管理员接口未登录返回 401 |
| 密钥链路 | `node scripts/check-openai-key-lifecycle.cjs <镜像>` 通过。普通用户无权编辑上游账号，旧参数不会触发部分更新。停用的密钥重启后仍被拒绝，恢复后可读模型，无额外用量及扣费。未向外部模型发送真实请求 |
| 容器 | 同一 Compose 项目重新构建镜像并重建应用，核对镜像与运行程序摘要、端口、两个原命名卷、运行配置及 `/health`。个人端和管理端页面可访问 |
| 文档 | 核对 590 处历史失效引用。493 处按实际 Git 对象链接到对应提交，93 处保留旧路径，4 处注明历史截图未归档。根目录和前端 README、文档目录的本地文件链接已逐项检查 |

**本机数据**　逐项交叉核对演示导入前、导入后和本次清理前的快照。一次复核检测到 5 条支付配置的密文不同，保护检查停止试删。用现有凭据读取逻辑在断网、只读的环境作等值核对，确认均为演示渠道，支付配置及实际退款开关保持一致，差异为显示顺序和默认字段。35 个演示上游账号的凭据也与对应样本一致。仅记录数量和判定结果。

首次尝试直接清理运行库和自动切换时，审批拦截了两项操作。保留原始库和项目自带工具生成的快照，在原卷的独立目录建立副本。副本清理 55 张表中的 8,510 条演示记录，逐表双向比对 429 张表的保留数据，模拟回滚恢复一致，重复执行无额外变更。SQLite 完整性与外键检查通过。使用匹配的原密钥在断网临时容器启动副本，健康检查和 IP 管理入口返回 200，匿名代理接口返回 401。当时未切换副本，后续结果见[运行库清理记录](#2026-12-26-本机运行库演示数据清理)。原库、备份、清理清单和密钥均不进入 Git。

核对数量时使用制作副本当时的同一份只读快照。[标准备份](../src/backup.rs)会清除登录会话等临时数据，生成时间也更早，不能用它和副本的总行数差计算演示记录数。复核时原站仍有 8 条演示代理，独立副本为 0 条，保留 1 名原管理员。切换前须在暂停写入后重新取最新快照并复核，以免遗漏新写入的记录。

## 2026-12-26 积分变动备注

管理员调账原先将 `source_id` 画在备注上方。UUID 和带前缀的账本编号会占多行，手机卡片也有同样的问题。末列现在复用「备注」文案，仅显示备注正文。空白和只重复关联编号的备注显示「—」。保留 `source` 列设置键，账本、查询参数和返回字段不变。按用户查看时，加载和空结果均不显示用户编号。

| 合成数据，隔离空库 | 调整前 | 调整后 |
| --- | --- | --- |
| 桌面中文 | [1498 px](screenshots/point-changes-before-1498.png) | [1498 px](screenshots/point-changes-after-1498.png) |
| 手机中文 | [390 px](screenshots/point-changes-before-390.png) | [390 px](screenshots/point-changes-after-390.png) |
| 桌面英文深色 | [1280 px](screenshots/point-changes-before-1280.png) | [1280 px](screenshots/point-changes-after-1280.png) |

- [积分变动测试](../frontend/src/views/admin/__tests__/PointChangesView.spec.tsx)在修改前 3 项均失败，复现旧列标题和筛选回显编号。`pnpm --dir frontend test:run src/views/admin/__tests__/PointChangesView.spec.tsx` 修改后 3 项通过。含积分显示、用户管理、表格、列设置、分页、导航和多语言的定向测试共 25 个文件，169 项通过。`style:check`、`icons:check`、`loading:check`、改动范围 ESLint、`typecheck` 和 `build` 通过。
- 用本地容器的页面资源和同镜像的隔离实例核验。通过临时管理员对测试用户写入 22 笔调账，访问 `/admin/users/point-changes`。检查前 20 条和次页 2 条，显示备注、来源、积分及前后余额，无内部编号。隐藏备注、刷新、重新显示，按用户筛选、搜索无结果、返回全部用户均通过。普通用户桌面及手机直达均受阻，直接查询接口返回 403。
- 在相同视口比较首行，中文桌面由 80 降至 52 px，手机由 326 降至 247 px。初次改动后英文深色 1280 px 仍需横向滚动 17 px。收紧窄表间距并允许文本换行后，1100、1280 px 英文样本均无横向滚动。
- `bash scripts/check-ui-scope.sh <固定上游目录> v0.0.103` 对照 `895bbb145`。变更前后均因 34 个历史缺失或空文件返回 1，输出一致。
- 运行 `docker compose build easyapi` 和 `docker compose up -d --no-build --no-deps --force-recreate easyapi`。最终镜像 `8a559ee76f4b` 与应用进程校验一致，`/health` 返回 `ok`，页面入口返回 200，匿名访问积分变动接口返回 401。端口、配置及双卷不变，无数据库升级。回退可将 `easyapi-easyapi:before-point-notes-10d2522610bb` 重新标记为 `easyapi-easyapi:latest` 后按原配置重建应用。

## 2026-12-26 日期筛选与侧栏选中样式

流量监控日期按钮原有高亮光圈，展开后预设和日期字段留白较大。现在鼠标悬浮和展开使用浅底色，键盘操作仍有焦点提示。中文预设排成两行，英文保留两列，起止日期与标签对齐。两套侧栏去掉当前页左侧色条。截图使用隔离环境的合成账号。

| 场景 | 调整前 | 调整后 |
| --- | --- | --- |
| 流量监控 · 日期悬浮 | [1498 px](screenshots/date-range-traffic-hover-before-1498.png) | [1498 px](screenshots/date-range-traffic-hover-after-1498.png) |
| 流量监控 · 弹层与侧栏 | [1498 px](screenshots/date-range-traffic-open-before-1498.png) | [1498 px](screenshots/date-range-traffic-open-after-1498.png) |
| 流量监控 · 手机 | [390 px](screenshots/date-range-traffic-open-before-390.png) | [390 px](screenshots/date-range-traffic-open-after-390.png) |
| 流量监控 · 英文深色 | [1280 px](screenshots/date-range-traffic-open-before-1280.png) | [1280 px](screenshots/date-range-traffic-open-after-1280.png) |
| 个人使用记录 · 手机 | [390 px](screenshots/date-range-usage-open-before-390.png) | [390 px](screenshots/date-range-usage-open-after-390.png) |

- 本地 Docker 提供前端资源，浏览器请求转到同镜像的临时空库。使用管理员访问 `/admin/gateway/traffic?tab=analysis`、普通用户访问 `/usage`。在 1498 和 390 px 中文亮色、1280、820 和 320 px 英文深色视口，检查按钮、当前路由、预设和自定义日期。中文桌面触发器由 38 降至 32 px，弹层由 360 × 398 缩至 320 × 213 px，手机 390 px 下由 358 × 438 缩至 320 × 253 px。最窄视口下弹层宽 296 px，左右各留 12 px，内容未溢出。
- 应用「近 7 天」后再选「近 14 天」按 Esc，或选「今天」点击面板外部，均保留已应用值且未发出新请求。应用预设和提交自定义日期各触发一次明细查询，日期参数正确且返回 200。日期无效时不能应用。按 Esc 先关日历，再关外层并回到触发按钮。管理仪表盘应用「近 14 天」后刷新，积分变动应用后点击「搜索」才查询。两页均在 1498、390、320 px 验证。
- [日期组件测试](../frontend/src/components/common/__tests__/DateRangePicker.spec.tsx)首轮 6 项有 4 项失败。修正关闭后草稿残留，等待子控件完成日期同步，补充跨午夜和嵌套日历用例。`pnpm --dir frontend test:run src/components/common/__tests__/DateRangePicker.spec.tsx` 复测 8 项通过。页面、公共组件、导航等定向测试共 95 个文件、725 项通过。`style:check`、`icons:check`、`loading:check`、改动范围 ESLint、`typecheck`、`build` 通过。
- `bash scripts/check-ui-scope.sh <固定上游目录> v0.0.103` 对照 `895bbb145`，前后均报告 34 个缺失或空文件并返回 1，两次输出一致，本次未新增差异。
- `docker compose build easyapi` 后用 `docker compose up -d --no-build --no-deps --force-recreate easyapi` 重建。运行镜像 `10d2522610bb`，进程与镜像校验一致，端口 `127.0.0.1:18080`、配置、环境和双卷不变。`/health` 返回 `ok`，上述四个前端入口均返回 200，匿名请求 `/api/v1/admin/usage` 和 `/api/v1/usage` 均返回 401。未升级数据库。回退时将 `easyapi-easyapi:before-range-90284ecd4ec8` 重新标记为 `easyapi-easyapi:latest` 并按原配置重建应用。

## 2026-12-26 仪表盘入口与管理端布局

原来切换到个人中心后仍会显示管理数据，个人仪表盘还列在工作区下方。两个区域现以独立的仪表盘开头，切换时同步页面和菜单。管理端复用个人中心的概览卡和 Token 构成条，保留管理员的全站统计、成本、性能和明细入口。

| 场景 | 调整前 | 调整后 |
| --- | --- | --- |
| 管理员点击「个人中心」 | [桌面](screenshots/dashboard-switch-before-1498.png) | [桌面](screenshots/dashboard-switch-after-1498.png) |
| 普通用户打开抽屉 | [手机](screenshots/dashboard-personal-before-390.png) | [手机](screenshots/dashboard-personal-after-390.png) |
| 管理端统计与趋势 | [桌面](screenshots/dashboard-admin-before-1498.png) | [桌面](screenshots/dashboard-admin-after-1498.png) |
| 管理端筛选和概览 | [手机](screenshots/dashboard-admin-before-390.png) | [手机](screenshots/dashboard-admin-after-390.png) |

Chromium 读取本地 Docker 提供的前端资源。登录与统计接口使用隔离临时库。对有数据、长名称和故障场景使用合成响应。截图仅含测试数据。

| 复现与预期 | 结果 |
| --- | --- |
| 在管理用户列表与个人密钥页切换区域，核对侧栏首项、地址、正文、前进、后退、刷新和重复点击。普通用户尝试直达 `/admin/dashboard`。 | 1498×1261、820×1024、390×844 通过。展开侧栏、收起图标栏和抽屉均进入对应仪表盘，重复点击已打开的首页不增加历史记录。普通用户回到 `/dashboard`，没有管理菜单或管理 API 请求。普通用户个人首页正文在桌面和手机上的前后截图像素一致。 |
| 用 8 个模型、12 位用户和剩余消费构造数据。切换模型明细、消费榜和趋势指标，进入用户请求记录。 | 1498、820、390、320 像素宽度通过，覆盖中英文和亮暗主题。首次加载管理快照从两次合为一次，趋势和模型共用同一时段。用户趋势分两图，各 6 人。消费榜带上用户和日期跳转到流量监控的普通用户请求明细。 |
| 切换近 7 天和按小时，刷新，分别模拟快照和模型明细返回 503，再点击重试。 | 切换日期收起原模型明细，时段更新保留全局概览。快照和明细均可重试恢复。初测小时刻度重叠、图例纵向堆叠及手机刷新换行，修正后同日、跨日刻度实测无重叠。键盘切换数据点时提示保留完整日期与时间。 |
| 前端检查 | 首轮导航测试中两例因普通对象未模拟路由响应式更新而失败。改用可观察路由后 124 项通过。最终在 `frontend` 运行 `pnpm test:run` 定向覆盖布局、仪表盘、图表、页面、路由、国际化与相关组件，94 个文件共 717 项通过。`pnpm typecheck`、`pnpm build`、`pnpm style:check`、`pnpm icons:check`、`pnpm loading:check` 和改动 TS/TSX 的 ESLint 通过。 |
| 上游范围对照 | `bash scripts/check-ui-scope.sh <固定仓库> v0.0.103` 对照 `895bbb145`。98 个视图、248 个组件中 34 项缺失或为空，退出码 1。改动前后完整输出哈希相同，未新增缺失项。 |
| 部署与权限 | `docker compose build easyapi` 后使用 `docker compose up -d --no-build --no-deps --force-recreate easyapi` 重建。运行镜像 `90284ecd4ec8`，二进制校验一致，`/health` 返回 `ok`，两个首页均为 200，两侧统计接口未登录均为 401。另用同一镜像在无外网、临时空库中分别登录管理员与普通用户，桌面和手机的权限跳转与实际统计接口返回均符合预期。保留 `127.0.0.1:18080`、原环境配置、数据卷和运行时卷。 |

仅变更前端，无数据库迁移。需要回退时，将 `easyapi-easyapi:before-dashboard-806f9386208b` 重新标记为 `easyapi-easyapi:latest`，使用上述不构建命令重建应用容器。

## 2026-12-26 亮色主题与对比度

账号页原来的亮色内容区接近纯白，表头、间隔行和选中项难区分。将页面底色从 `#f5f5f7` 调至 `#dce3ec`，列表实底从白色调至 `#f0f3f7`，统一应用与 Liquid 控件的文字、交互和状态颜色。保留分组色和主题色偏好。

| 截图场景 | 调整前 | 调整后 |
| --- | --- | --- |
| 账号列表，展开第四行 | [桌面](screenshots/light-theme-accounts-before-1498.png) | [桌面](screenshots/light-theme-accounts-after-1498.png) |
| 勾选第一行并悬浮第三行 | [桌面](screenshots/light-theme-selection-before-1498.png) | [桌面](screenshots/light-theme-selection-after-1498.png) |
| 账号卡片 | [手机](screenshots/light-theme-accounts-before-390.png) | [手机](screenshots/light-theme-accounts-after-390.png) |
| 个人仪表盘 | [手机](screenshots/light-theme-dashboard-before-390.png) | [手机](screenshots/light-theme-dashboard-after-390.png) |
| 支付概览的时间选择 | [桌面](screenshots/light-theme-orders-before-1498.png) | [桌面](screenshots/light-theme-orders-after-1498.png) |

使用本地 Chromium 加载镜像静态资源，接口连接隔离临时库。只用合成管理员、普通用户和示例账号。展开行初测时测试数据缺少各时段的小计字段，按客户端结构修正样本后重跑。截图中没有真实账号、密钥或交易。按浏览器计算色值换算 sRGB 相对亮度，检查小字达到 4.5∶1、必要控件轮廓达到 3∶1。

| 检查范围 | 实测结果 |
| --- | --- |
| 账号页 1498 × 1261 中文、820 × 1024 英文、390 × 844 中文 | 展开、勾选、取消勾选、列菜单与侧栏悬浮正常，手机卡片显示选中底色和左侧标记。固定列与滚动列在选中和悬浮时分别同色。主按钮文字 7.02∶1，当前侧栏项 5.50∶1，选中底上的正常、暂停、限流和错误文字 5.26–5.34∶1，关闭的开关与复选框轮廓均为 3.50∶1 |
| 六种预设强调色、纯黑和纯白自定义强调色 | 初测纯黑选中行的暂停文字为 4.21∶1。加深辅助文字、状态色和边框，降低选中底色混合比例。复测八种颜色中，选中底上的状态文字及编辑、归档图标最低 4.65∶1，关闭开关及复选框轮廓最低 3.09∶1 |
| [页面核对表](page-layout-audit.md)中后台 38 个、个人 11 个入口或子视图 | 1498 像素亮色首屏按实际路由和可见 DOM 核对，检查文字与父级背景的叠加色。修复分组零值、渠道费率、批量操作分隔符、统计与计费、支付、注册、个人资料和 MCP 的局部颜色。重测 49 个入口及子视图，抽查的文字无低于 4.5∶1 项，无整页横向溢出或未捕获脚本异常。另测手机亮色和深色下的个人页与后台页面 |
| 支付概览切换时间 | 原选中按钮白字与浅蓝底对比度为 1.59∶1。改用 Liquid 按钮的选中样式，切换及切回时只有一个按钮处于按下状态，亮色切换前后均为 7.02∶1 |
| 深色回看 | 账号列表展开态、手机个人仪表盘、兑换与可用渠道截图与原镜像逐像素相同。账号勾选态及列菜单仅两个批量操作分隔点颜色变化。分组和运行状态的差异集中在动态样本、时间和采集值。局部按钮、图标和文字跟随组件的深色样式，深色基础色未调整 |

首屏抽查跳过隐藏、禁用及降低透明度的元素，不覆盖所有滚动位置、浮层、图表画布、背景图片或自定义配色。深色导航与个别统计按钮仍有低于 4.5∶1 的样本。用原镜像静态文件重测管理与个人仪表盘、用量与计费和支付概览，得到相同的低对比度项和数值。本轮目标仅为亮色主题。

- 前端样式、图标、加载动画检查，改动 TypeScript 文件的 ESLint，`pnpm typecheck` 和 `pnpm build` 通过。主题、布局、视图、公共组件、账号、路由及多语言等相关测试共 91 个文件、699 个用例通过。构建仍有 pnpm 配置和 Sass 旧接口提示。
- 对固定上游 `895bbb145330b837e5bee817749dda7a13326dac` 运行 `bash scripts/check-ui-scope.sh <上游目录> v0.0.103` 仍返回 1，报告 34 个缺失或空文件，改动前后输出的 SHA-256 相同。
- 本机 Compose 应用镜像为 `806f9386208b`。核对运行二进制、配置、环境、卷及 `127.0.0.1:18080`，`/health` 返回 `ok`，`/admin/accounts` 返回 200，未登录访问 `/api/v1/admin/accounts` 返回 401。无数据库迁移。回退可将本地保留的 `easyapi-easyapi:before-light-d2adb002691a` 重新标为 `easyapi-easyapi:latest`，保持原配置和卷执行 `docker compose up -d --no-build --no-deps --force-recreate easyapi`。

## 2026-12-25 页面结构、列设置与分页查询

[逐页核对表与前后截图](page-layout-audit.md)覆盖 64 个页面组件路由定义。按固定上游 `895bbb145330b837e5bee817749dda7a13326dac` 核对旧客户端及服务端分页约定，再按现有 React 路由、Rust 接口上限和实际网络参数验证。此次仅调整前端及相关文档。

### 布局和查询

使用本地 Chromium、隔离临时库及合成身份，分别检查管理员、普通用户和未登录入口。页面静态资源来自本地镜像或本轮构建，授权接口转到隔离实例。浏览器仅在指定场景替换合成数据或总数，不使用业务数据库的账户或交易记录。

| 场景及复现条件 | 预期与结果 |
| --- | --- |
| 访问个人 11 个入口和后台 38 个入口或子页签，使用 1498 像素中文浅色、375 和 820 像素英文深色 | 检查实际路径、页面、工具栏、列表和页脚宽度。375 像素初测支付配置存在外溢。修正后桌面和手机复测各 49 项，连同平板共 147 项，均未发现误跳转、未捕获脚本错误或上述布局容器横向溢出。未配置 MCP 的隔离实例按接口约定返回 503，页面正常渲染 |
| 桌面与手机分别打开 29 个列表场景的 30 个列图标，逐项切换一列再恢复 | 通过。仅展示列勾选项，菜单在视口内。告警事件与规则各自选列，账号更多菜单不含列设置。桌面抽查 8 个入口刷新后保留选择。使用记录的请求、错误视图独立存储，禁用存储时仍能操作 |
| 29 处翻页，按每页 20 条依次进入第 2、3 页，再改为每页 10 条 | 通过。28 处使用真实查询并在浏览器替换分页总数为 47，核对查询参数、末页禁用和恢复首页。可用渠道使用隔离库中 47 条合成渠道，第二页首条为第 21 条，末页搜索回首页。翻页后列表滚回顶部 |
| 26 个服务端列表请求第 3 页时，模拟总数从 47 缩减为 11，当前页返回空记录 | 全部仅补查一次第 1 页。个人兑换、受邀人由服务端限制页码，可用渠道为本地分页，未纳入此项。单测另覆盖乱序响应和取消 |
| 站点偏好为 1000，选项含 10、20、100、200、500、1000 | 请求、当前每页条数、可选上限一致。首次短记录的兑换与空受邀人未渲染分页，补入合成总数 505 后复查，两页均限制为每页 100 |
| 模拟 213 把密钥、115 笔订单，检查使用记录和工单的选择器 | 读取后续页，能选中末尾密钥，订单按每页 100 继续加载。单测覆盖重复 ID 和失效查询 |
| 排行 47 人、候选模型 47 个、备份 47 条，公开查用量 30 天及 47 个模型 | 排行可切换前 50 和前 20、按指标排序，第二页从第 21 名开始，跳转用户请求明细的查询返回 200。模型筛选、跨页调整顺序和定位、备份选列与翻页通过。公开查询只请求一次，两张表独立选列及翻页 |
| 归档用户和公告阅读弹窗，模拟 47 条，切换每页条数并翻页 | 初测菜单被弹窗表头遮挡，修正浮层层级。复测两种宽度下可操作，隐藏、恢复、搜索和页大小变化正常 |
| 系统和支付设置共 13 个子页签，分别用 325、375、820、1498 像素打开 | 初测支付渠道、订单取消规则和 325 像素的管理密钥操作区溢出。修正后 52 个组合均通过。启用支付方式、修改取消窗口和次数、切换单位及禁用均仅在隔离表单内验证，未保存。空配置显示滚动窗口和天 |
| 管理密钥返回 47 条合成记录，含长名称 | 四种宽度均可翻到末页。名称、前缀、描述筛选及回车回到正确结果，清空恢复首页。仅一次列表 GET，创建表单可见，未提交创建、授权、轮换或删除 |
| 空库及已安装环境分别访问初始化向导，访客和普通用户访问后台，访问回调、未知地址和支付入口 | 空库展示初始化，已安装实例按权限跳转。访客访问后台转登录，普通用户转个人仪表盘。认证与支付只验证缺少上下文时的界面及访问限制，没有发起外部登录、支付或实际业务写入 |

首次验证还遇到浏览器复用上次页大小、移动端定位到隐藏表格、排行样本 ID 无效和错误列偏好写入抛错。隔离测试改为每项初始化页大小、按可见控件和隔离身份验证，应用为存储失败增加降级，复测通过。

### 检查和部署

- `pnpm --dir frontend typecheck`、`pnpm --dir frontend build`、`style:check`、`icons:check`、`loading:check` 和改动范围内 ESLint 均通过。样式审计无新增违规，仍有 5114 个存量类。构建保留 pnpm 配置与 Sass 旧接口告警。
- 下列定向测试 86 个文件、613 项通过。初测修正当前 Vitest 不支持的断言、已迁移渠道页及 Stripe 构建分包的过时测试，备份格式化函数引用修正后重新完成类型检查和构建。

```powershell
pnpm --dir frontend test:run src/views src/components/layout src/components/common src/components/channels src/components/charts src/components/payment src/components/support src/components/admin/user src/components/admin/announcements src/components/admin/usage src/components/admin/account src/composables src/router src/i18n src/utils/__tests__/tablePreferences.spec.ts src/utils/__tests__/pageOptions.spec.ts
```

- `bash scripts/check-ui-scope.sh <固定上游目录> v0.0.103` 仍返回 1。对照 98 个 Vue 视图和 248 个组件，报告 34 个缺失或空文件。与改动前同命令输出逐字节一致，未新增差异。此检查不等同于当前 React 路由可用性。
- `docker compose build easyapi` 后执行 `docker compose up -d --no-build --no-deps --force-recreate easyapi`。容器 `easyapi-easyapi-1` 使用镜像 `d2adb002691a`，运行二进制与镜像校验一致，`127.0.0.1:18080`、环境及挂载 `easyapi_data` 和 `easyapi_runtime` 保持不变。`/health` 返回 `ok`，`/redeem` 返回 200，未登录查询两种兑换历史接口均为 401。
- 无数据库迁移。回退可将保留的 `easyapi-easyapi:before-pages-79d2efab6d7e` 重新标记为 `easyapi-easyapi:latest`，再按上面的无构建命令重建同一服务。新列偏好仅在本地浏览器内。此次未运行全量历史功能回归，也未对真实密钥、外部支付、第三方回调或备份恢复进行写入验证。

## 2026-12-25 个人兑换与历史分页

**复现与目标**　原页面重复显示兑换码标题，逐条使用独立卡片。准备 47 条记录，无参数接口仅返回最近 25 条，页面没有翻页入口。目标是让本人可以浏览全部兑换历史，少量记录保持紧凑，兑换后优先看到最新记录。见[功能与接口](page-inventory.md#2026-12-25-个人兑换与历史分页)。

**验证结果**

- 已核对固定上游 `v0.0.103`（`895bbb145330b837e5bee817749dda7a13326dac`）的原页面、客户端及兑换接口。`bash scripts/check-ui-scope.sh <固定仓库> v0.0.103` 返回 1。98 个视图和 248 个组件中既有 34 个缺失或为空，输出散列与前次一致。本次未调整菜单、路由或权限。
- Docker 内 `cargo test --locked --test auth_http -- redeem_records::` 初测 5 个通过、1 个旧用例仍期待已退役的订阅码核销成功。按[现有核销逻辑](../src/user_directory/redeem/consume.rs)修正断言，验证拒绝后不消耗兑换码、不创建订阅。复测 [6 个用例](../tests/auth_http/redeem_records.rs)全部通过。覆盖未登录、本人隔离、相同时间的排序、管理调整过滤、跨页无重复、每页上限和越界页、无参数旧数组及并发核销。改动范围 `rustfmt --check` 通过。
- `pnpm --dir frontend test:run` 定向运行[兑换组件](../frontend/src/views/user/__tests__/RedeemView.spec.tsx)、邀请页、侧栏、路由及国际化测试，共 84 个通过，其中兑换组件 8 个。`adminUIRequest.spec.ts -t redeem` 两个请求标记用例通过。此前扩大运行整个请求标记文件时，`/subscriptions` 和 `/subscriptions/active` 两条旧断言仍失败，未改动退役订阅接口。`typecheck`、`build`、改动文件 ESLint、`style:check`、`icons:check`、`loading:check` 通过。
- Chrome 使用本地新容器的前端和隔离实例的登录会话，模拟空数据、1 条、47 条及 503 错误。普通用户与管理员个人中心均可翻页、切换每页条数和失败重试，翻页回到列表顶部。820 像素宽英文界面初测长分组名会遮住右侧变动，平板将兑换时间和码合并显示后复测通过。另用长分组名和大额积分检查 320、768、844、1100、1280 像素宽度，无横向溢出。手机横屏可纵向滚动到页脚。
- 相同镜像另起临时容器，禁用外部网络，使用内存卷和合成账号。普通用户通过真实接口兑换 27 次，分页总数为 27，无参数请求仍为 25 条。从第 2 页提交新码，成功回到第 1 页，新记录排首位。管理员个人中心也能核销。重复兑换返回 409，输入保留、总数不变。未在原实例核销兑换码或调整积分。
- `docker compose build easyapi` 和 `docker compose up -d --no-build --no-deps --force-recreate easyapi` 完成。运行镜像 `79d2efab6d7e`，进程与镜像校验值一致，`/health` 返回 `ok`，`/redeem` 返回 200，匿名调用两种历史请求都返回 401。端口 `127.0.0.1:18080`、配置、环境、`easyapi_data`、`easyapi_runtime` 均保留。无数据库迁移。需回退时将本机保留的 `easyapi-easyapi:before-redeem-85645fe82339` 标记为 `easyapi-easyapi:latest`，再按上述命令无构建重建服务。

**隔离环境截图**　多条场景使用同一组 47 条合成记录，旧页面最多显示 25 条。另见[平板深色模式](screenshots/redeem-after-many-820.png)、[手机末页](screenshots/redeem-after-last-390.png)及[加载失败](screenshots/redeem-after-offline-390.png)。

| 场景 | 桌面改前 | 桌面改后 | 手机改前 | 手机改后 |
| --- | --- | --- | --- | --- |
| 单条 | [查看](screenshots/redeem-before-one-1498.png) | [查看](screenshots/redeem-after-one-1498.png) | [查看](screenshots/redeem-before-one-390.png) | [查看](screenshots/redeem-after-one-390.png) |
| 多条 | [查看](screenshots/redeem-before-many-1498.png) | [查看](screenshots/redeem-after-many-1498.png) | [查看](screenshots/redeem-before-many-390.png) | [查看](screenshots/redeem-after-many-390.png) |

## 2026-12-25 个人中心充值与订单入口

**复现**　未配置支付的实例原先隐藏两项菜单。普通用户在桌面和手机直接打开 `/purchase` 或 `/orders`，均跳到 `/feature-unavailable`。预期能查看未开通提示及本人订单，继续限制实际支付和退款资格。见[入口与条件](page-tree.md#显示条件)和[本次改动](page-inventory.md#2026-12-25-个人中心充值与订单入口)。

**测试结果**

- 使用 `v0.0.103`（`895bbb145330b837e5bee817749dda7a13326dac`）核对侧栏、支付页面、路由、结账与本人订单契约。`bash scripts/check-ui-scope.sh <固定仓库> v0.0.103` 返回 1。98 个视图和 248 个组件中既有 34 项缺失或为空，输出与前次基线一致。已人工核对本次菜单、登录及扫码支付条件。
- `pnpm --dir frontend test:run src/components/layout/__tests__/AppSidebar.spec.ts src/router/__tests__/feature-access.spec.ts src/views/user/__tests__/payment src/components/payment/__tests__/ src/api/__tests__/settings.paymentVisibleMethods.spec.ts src/utils/__tests__/featureFlags.spec.ts src/i18n/__tests__/` 通过 23 个文件、154 项。首轮 4 个失败来自两条旧订阅下单与微信恢复预期、两条沿用 Vue 源码格式的断言。按当前仅积分充值的契约和 React 绑定调整，并验证拒绝恢复旧套餐。[新增页面用例](../frontend/src/views/user/__tests__/PaymentView.spec.tsx)覆盖空渠道、关闭余额充值、非人民币或全不可用渠道、微信回调、404、503 重试和刷新后恢复。简易模式由侧栏单测覆盖。`pnpm --dir frontend build` 包含类型检查，生产构建、样式、图标、加载、改动文件 ESLint 及 `git diff --check` 均通过。
- Docker 内 Rust 1.91 运行 `cargo test --locked --test auth_http -- feature_availability::payment_and_refund_follow_the_last_usable_checkout_method my_orders::` 通过 4 项。覆盖[停用或移除最后一个渠道](../tests/auth_http/feature_availability.rs)、[本人订单及权限](../tests/auth_http/my_orders.rs)。后端未改动。
- 本机 Chrome 加载部署后的前端，API 转至断网且使用内存卷的临时 Docker 实例。普通用户和管理员的个人中心均能从侧栏和直达地址进入，中英文及明暗主题下检查了 360、375、390、820、1228 和 1498 像素宽的页面。无配置时只查本人订单，跳过结账、退款渠道与下单，旧回调参数清除，扫码页仍受限。临时启用合成渠道后点击「刷新」，可选择金额并启用确认按钮。取消后关闭渠道，仍能查订单。空订单来自实际接口，非空历史列表在接口成功后注入合成记录，筛选已完成订单时从第 1 页查询。未调用真实支付服务，未执行扣款或退款。
- `docker compose build easyapi` 后执行 `docker compose up -d --no-build --no-deps --force-recreate easyapi`。容器镜像 `85645fe82339`，运行二进制与镜像摘要一致。端口 `127.0.0.1:18080`、`easyapi_data`、`easyapi_runtime`、环境和 Compose 配置未变。`/health` 返回 `ok`。首次不带 HTML 类型请求前端路径返回 404，按[静态资源处理](../src/web.rs)使用浏览器的 `Accept` 头重测充值页和订单页均为 200。未登录访问结账和订单接口均为 401。无数据库升级，未开启本地站点支付。回退可将 `easyapi-easyapi:before-personal-pay-83579c08af2c` 重新标为 `easyapi-easyapi:latest` 并重建应用容器，使用原卷。

**隔离实例前后对照**

| 页面 | 桌面改前 | 桌面改后 | 手机改前 | 手机改后 |
| --- | --- | --- | --- | --- |
| 侧栏 | [查看](screenshots/payentry-before-nav-1498.png) | [查看](screenshots/payentry-after-nav-1498.png) | [查看](screenshots/payentry-before-nav-390.png) | [查看](screenshots/payentry-after-nav-390.png) |
| 积分充值 | [查看](screenshots/payentry-before-purchase-1498.png) | [查看](screenshots/payentry-after-purchase-1498.png) | [查看](screenshots/payentry-before-purchase-390.png) | [查看](screenshots/payentry-after-purchase-390.png) |
| 我的订单 | [查看](screenshots/payentry-before-orders-1498.png) | [查看](screenshots/payentry-after-orders-1498.png) | [查看](screenshots/payentry-before-orders-390.png) | [查看](screenshots/payentry-after-orders-390.png) |

## 2026-12-25 配置去重与监控设置

**目标与边界**　避免同一字段被多个入口改写。监控只保留一个标色阈值来源。当前网关不使用的客户端限制不参与编辑。保存系统设置后不覆盖其他分区的草稿。保留旧接口、历史值与权限。范围见[页面树](page-tree.md)和[网关入口](openai-gateway.md#2026-12-25-配置入口)。

**复现与结果**

- Docker 内使用 Rust 1.91，挂载 tests 构建上下文。`cargo test --locked --lib -- settings::ops::advanced settings::ops::dashboard:: settings::ops::rules::` 通过 8 项，`cargo test --locked --test auth_http -- ops_settings::` 通过 14 项。[新增用例](../tests/auth_http/ops_settings.rs)验证兼容告警接口投影、旧值不覆盖主阈值、空值清除与重设、两个同时修改只成功一次、跨字段保存、无效 Cron 和越界值拒绝、锁与邮件历史配置保持不变。修改范围的 rustfmt 检查通过。
- 前端运行 `pnpm --dir frontend test:run src/views/admin/ops/ src/views/admin/gateway/__tests__ src/views/admin/settings/__tests__ src/router/__tests__/feature-access.spec.ts src/stores/__tests__/adminSettings.retry.spec.ts src/api/__tests__/settings. src/i18n/__tests__/ src/views/admin/__tests__/codexFingerprintSignals.spec.ts src/views/admin/affiliates/__tests__/`，27 个文件、150 项通过。`pnpm --dir frontend build` 中的类型检查与生产构建通过，样式、图标、加载、改动文件 ESLint 和 `git diff --check` 通过。
- 首轮类型检查发现旧编译目标不支持 `Object.hasOwn`，ESLint 指出两处多余分号。统一表单回填后复测通过。扩大测试范围时，两个旧断言仍要求下发订阅数组。按[注册默认值](../src/settings/signup_defaults.rs)与现有登录来源表单改为校验旧输入不会回写，以及额度、并发、赠送积分与发放时机仍可保存，复测通过。
- 上游固定为 `v0.0.103`（`895bbb145330b837e5bee817749dda7a13326dac`）。`bash scripts/check-ui-scope.sh <固定仓库> v0.0.103` 仍返回 1，98 个视图和 248 个组件中既有 34 项缺失或为空，输出与本轮之前的记录逐字一致。
- 浏览器使用 Chrome 和临时 Docker 实例，网络隔离，数据和运行时使用临时内存卷。仅加载本机前端资源，所有 API 和安装请求均发往测试实例。模拟管理员及普通用户，覆盖 325、375、390、820、1498 像素宽度，中英文和明暗模式。首次跨页检查时，测试脚本向沙箱邮件预览框架写入浏览器存储，产生 SecurityError。改为仅在顶层初始化测试登录状态后复测通过，预览框架的沙箱保持原样。
- 系统设置四个分区依次保存，返回 200。该测试实例平台、访问、支付、邮件各提交 14、120、21、11 个字段，任意两次提交的字段集合均无交集。访问分区含六种登录来源各六个字段，旧订阅、未展示的倍数及监控字段均未提交。其他分区保存后账号阈值和返利比例不变。
- 从旧设置标签和两个旧书签进入，确认时段保留和齿轮打开对应分区。测试刷新 45 秒、SLA 98.5%、告警间隔 87 秒、按级别静默、合成收件人去重、5 小时阈值 82.5% 和 Fast/Flex 设置的保存与回读。缩短保留期至 0 后取消，原数据保留。并发修改返回 409，保留草稿并能重新加载。非默认采集配置在普通访问后不变，主动恢复只提交实时采集、查询模式和采集间隔三个字段。匿名访问 401，普通用户 403。`OPS_ENABLED=false` 的临时实例返回 404，只保留三个可访问标签，配置和额度窗口不发请求。
- 先用 `ba7e7bd7eae6` 验证完整交互，再优化小屏按钮布局。最终 `docker compose build easyapi` 并以 `docker compose up -d --no-build --no-deps --force-recreate easyapi` 重建。运行镜像 `83579c08af2c`，二进制摘要与镜像一致。桌面和手机复查流量监控、弹窗和请求规则成功。`127.0.0.1:18080`、`easyapi_data`、`easyapi_runtime`、环境和 Compose 配置未变。`/health` 返回 ok，相关前端路由 200，未登录配置接口 401。
- 无数据库升级或批量改写。可将本地镜像 `easyapi-easyapi:before-settings-49b210ec0f7d` 重新标记为 `easyapi-easyapi:latest` 并按上面的命令重建应用，保留原卷。回退不撤销管理员主动保存的值。未向真实邮箱投递，未使用真实上游、生产账号或业务数据执行测试。

**同一组合成环境的前后截图**

| 操作 | 桌面 1498 | 手机 390 |
| --- | --- | --- |
| 监控采集与常规设置 | [调整前](screenshots/config-collection-before-1498.png) · [调整后](screenshots/config-collection-after-1498.png) | [调整前](screenshots/config-collection-before-390.png) · [调整后](screenshots/config-collection-after-390.png) |
| 告警评估与静默 | [调整前](screenshots/config-alerts-before-1498.png) · [调整后](screenshots/config-alerts-after-1498.png) | [调整前](screenshots/config-alerts-before-390.png) · [调整后](screenshots/config-alerts-after-390.png) |
| 准入与额度窗口 | [调整前](screenshots/config-rules-before-1498.png) · [调整后](screenshots/config-rules-after-1498.png) | [调整前](screenshots/config-rules-before-390.png) · [调整后](screenshots/config-rules-after-390.png) |
| 服务等级 | [调整前](screenshots/config-tiers-before-1498.png) · [调整后](screenshots/config-tiers-after-1498.png) | [调整前](screenshots/config-tiers-before-390.png) · [调整后](screenshots/config-tiers-after-390.png) |

## 2026-12-24 运行状态页面重排

[流量监控 → 运行状态](../frontend/src/views/admin/gateway/TrafficView.tsx) 原先需要展开统一的详情栏，指标散落且占用过多垂直空间。目标是打开页面就可以看到健康评分、实时吞吐、并发、时段指标与资源，保留明细和趋势操作。按原入口 `/admin/gateway/traffic?tab=runtime` 验证，未调整路由、权限、后端或数据库。

| 同组模拟数据 | 调整前 | 调整后 |
| --- | --- | --- |
| 桌面 1538 × 1261，待机 | [原布局](screenshots/runtime-layout-1538-before.png) | [新布局](screenshots/runtime-layout-1538-after.png) |
| 桌面 1538 × 1261，有流量 | [原指标](screenshots/runtime-layout-active-1538-before.png) | [新指标与两张趋势图](screenshots/runtime-layout-active-1538.png) |
| 手机 390 × 844，待机 | [原布局](screenshots/runtime-layout-390-before.png) | [新布局](screenshots/runtime-layout-390-after.png) |

- `pnpm --dir frontend test:run src/views/admin/ops/components/__tests__ src/views/admin/gateway/__tests__/traffic.spec.ts src/i18n/__tests__/namespaceLoad.spec.ts src/components/charts/d3/__tests__/D3LineChart.spec.tsx` 通过 5 个文件、47 项测试。[新增用例](../frontend/src/views/admin/ops/components/__tests__/OpsRuntime.spec.tsx) 覆盖待机、有效零值、无样本、资源异常、阈值、实时采样窗口、明细按钮、全屏与空图提示。
- `pnpm --dir frontend build`（含类型检查）、改动文件 ESLint、`style:check`、`icons:check` 和 `loading:check` 通过。首次类型检查发现语言包的键与已有运行设置重名，改用 `runtimeView`。浏览器复查发现空图提示仍引用旧键，修正后补测两种空图，核对中英文可见文字、按钮名称与标题均无未解析的键。`bash scripts/check-ui-scope.sh <固定上游目录> v0.0.103` 仍返回 1，列出 34 个历史缺失或空文件，输出与改动前逐字节相同。
- Playwright 使用运行中容器提供的页面，API 连接同镜像、无外网、临时卷的隔离实例。未经改写的 API 在桌面和手机均可加载，管理员读取快照为 200，普通用户为 403，未登录为 401。普通用户直达页面回到个人仪表盘。未使用现有管理员凭据或真实流量。
- 使用合成快照分别检查 [320 px 手机](screenshots/runtime-layout-active-320.png)、390 px 手机、[820 px 英文深色](screenshots/runtime-layout-active-820.png)、1150 px 和 1538 px 桌面。待机、有流量、[诊断与性能展开](screenshots/runtime-layout-details-1538.png) 均无页面横向溢出。近 30 分钟吞吐与近 5 小时切换分别显示，缺少有效样本时比率显示破折号，实际队列零值保留。另验证定时刷新间隔提示、[全屏](screenshots/runtime-layout-fullscreen-820.png)、Esc 退出、关闭实时采集和关闭监控模块。
- 在桌面和手机上切换 5 分钟实时窗口、用户并发、平台、分组、账号和历史时段，打开后台任务、时长、时段请求、时段错误、上游错误明细。桌面另验 SLA 错误筛选、吞吐请求明细、重置和 SVG 下载。首次分组测试使用不符合接口格式的示例标识，换用合成 UUID 后两端通过。模拟 SQLite 异常确认诊断，模拟快照 503 验证失败提示、同条件保留读数与手动刷新恢复。
- `docker compose build easyapi` 后用 `docker compose up -d --no-build --no-deps --force-recreate easyapi` 部署镜像 `49b210ec0f7d`。容器进程校验值与镜像一致，`/health` 返回 `ok`，普通及全屏页面均为 200。环境配置、`127.0.0.1:18080`、`easyapi_data` 和 `easyapi_runtime` 均保持原状。没有数据库迁移。需回退时把 `easyapi-easyapi:before-runtime-design-cf1bce2ede8d` 重新标记为 `easyapi-easyapi:latest` 并用上述不带构建的命令重建服务。

## 2026-12-24 运行状态清理旧版运维展示

原资源区将 Redis 连接与 Go 协程作为当前服务的状态，旧快照可触发无关告警，排队数也放在协程卡片里。现在[资源区](../frontend/src/views/admin/ops/components/OpsSystemResources.tsx)单独显示全局排队采样，保留 CPU、内存、SQLite 连接池与任务明细。未改动菜单、路由、监控权限或数据导入。

| 合成场景 | 调整前 | 调整后 |
| --- | --- | --- |
| 1538 px 桌面 | [旧资源区](screenshots/ops-runtime-1538-before.png) | [新资源区](screenshots/ops-runtime-1538-after.png) |
| 390 px 手机 | [旧资源区](screenshots/ops-runtime-390-before.png) | [新资源区](screenshots/ops-runtime-390-after.png) |

- 使用同一组合成指标，设置 `redis_ok=false`、协程数 17,567、队列深度 7。原页面显示 Redis 失败与协程严重，新页面无旧指标或旧故障提示。CPU 24.5%、内存 37.5%、SQLite 活跃连接 3/12（25%）、排队 7 和任务明细均保留。[英文深色全屏](screenshots/ops-runtime-820-fullscreen.png)和[窄屏](screenshots/ops-runtime-320-after.png)也通过。首次基线截图断言受 CSS 英文大写影响，改为忽略大小写后复现旧版展示。
- [资源组件测试](../frontend/src/views/admin/ops/components/__tests__/OpsSystemResources.spec.tsx)、流量监控和语言包测试共 27 项通过，覆盖旧快照、空值与零、SQLite 故障、失败任务、全屏和中英文提示。`pnpm --dir frontend build`（含类型检查）、改动文件 ESLint、样式、图标和加载检查通过。固定上游 `v0.0.103` 的 `scripts/check-ui-scope.sh` 仍报告 34 个缺失或空文件，输出与改动前一致。
- Rust 1.91 Docker 中运行 `cargo test --locked --lib -- settings::ops::dashboard:: settings::ops::rules::` 和 `cargo test --locked --test auth_http -- ops_settings::`，分别通过 7 和 11 项。首次新增测试使用了未启用的时钟接口，改用固定时间后通过。[评分测试](../src/settings/ops/dashboard/overview/health.rs)在空库迁移后写入旧快照，核验接口仍可读旧字段，正常数据库不会因旧缓存故障扣分，数据库异常仍扣分。单文件 rustfmt 检查通过。
- 首次在临时实例复测时发现 SQLite 已打开 4 个连接，其中 3 个空闲，旧算法仍显示 100%。改为按活跃连接与上限计算，新增 0/4、1/4、4/4 和上限缺失用例，分别显示 0%、25%、100% 或不显示比例。只调整展示，连接池配置和告警规则未变。
- 使用 Playwright 加载本地新容器的静态资源，接口由同镜像的无外网临时容器提供。合成历史快照验证资源区和诊断，另用未经改写的采样核验桌面、手机均显示 1 个活跃连接、3 个空闲连接、上限 4、占用率 25%。管理员可展开和收起指标、查看后台任务明细与排队提示，内容审核的「运行队列」提示不再指向旧缓存。普通用户直达时返回个人仪表盘。快照接口未登录返回 401，普通用户返回 403，管理员返回 200。
- `docker compose build easyapi` 后执行 `docker compose up -d --no-build --no-deps --force-recreate easyapi`。最终运行镜像 `cf1bce2ede8d`，程序校验通过，`/health` 返回 `ok`，浏览器访问运行状态、全屏和内容审核均为 200。保留原环境、端口 `127.0.0.1:18080`、`easyapi_data` 和 `easyapi_runtime` 两个卷。无数据库迁移。可使用 `easyapi-easyapi:before-ops-display-6d09193e09ff` 回退。

## 2026-12-24 个人仪表盘、使用记录、密钥与邀请列表

### 页面验证

原仪表盘右侧的快捷操作占用了一整列，趋势只能按密钥查看。使用记录的统计需要单独打开弹窗，密钥的固定操作列挡住其他内容，邀请页没有翻页入口。复测使用相同的合成账号和统计数据，截图不含真实用户或凭据。

| 页面 | 桌面 1538 px | 手机 390 px | 操作复测 |
| --- | --- | --- | --- |
| 仪表盘 | [调整前](screenshots/personal-dashboard-1538-before.png) · [调整后](screenshots/personal-dashboard-1538-after.png) | [调整前](screenshots/personal-dashboard-390-before.png) · [调整后](screenshots/personal-dashboard-390-after.png) | [密钥与模型组合](screenshots/personal-model-filter.png) · [手机模型分布](screenshots/personal-mobile-models.png) |
| 使用记录 | [调整前](screenshots/personal-usage-1538-before.png) · [调整后](screenshots/personal-usage-1538-after.png) | [调整前](screenshots/personal-usage-390-before.png) · [调整后](screenshots/personal-usage-390-after.png) | [页内趋势](screenshots/personal-inline-trend.png) |
| API 密钥 | [调整前](screenshots/personal-keys-1538-before.png) · [调整后](screenshots/personal-keys-1538-after.png) | [调整前](screenshots/personal-keys-390-before.png) · [调整后](screenshots/personal-keys-390-after.png) | [更多操作](screenshots/personal-key-menu.png) |
| 邀请返利 | [调整前](screenshots/personal-affiliate-1538-before.png) · [调整后](screenshots/personal-affiliate-1538-after.png) | [调整前](screenshots/personal-affiliate-390-before.png) · [调整后](screenshots/personal-affiliate-390-after.png) | [受邀人第二页](screenshots/personal-invite-page.png) |

- [仪表盘](../frontend/src/views/user/DashboardView.tsx)应保留个人概览，按最近七个本地自然日统计。全部密钥共 3,978 次请求，选中 `gpt-5.3-codex` 后为 1,734 次，叠加第二把密钥后为 578 次、351.4K Token、21.39 积分。切换指标、点选和取消模型、刷新、失败重试及无数据状态符合预期。模型分布保留当前密钥下的所有模型，便于直接切换。
- [使用记录](../frontend/src/views/user/UsageView.tsx)顶部汇总与明细共用条件。切换模型后请求数同步更新，重置后恢复。Token 趋势、模型、分组和端点分布均在原位展开，未生成统计弹窗。
- [API 密钥](../frontend/src/views/user/KeysView.tsx)在桌面保留使用、编辑和更多操作。1538 px 视窗下，原 1,516 px 宽的表格已适配 1,168 px 的可用宽度。首次窄屏复查发现勾选框与名称重叠、触屏指标被裁切、图表辅助表格撑宽页面。修正后使用超长名称及百万配额在 320 和 375 px 复测通过，窄屏宽表只在表格内滚动。
- [邀请返利](../frontend/src/views/user/AffiliateView.tsx)按用户分页，默认每页 20 人。107 人按每页 20 人可翻到第六页，最后一页 7 人。切换每页 10 人后回到第一页和列表顶部，桌面表格在卡片内滚动，手机使用卡片列表。绑定邀请人和钱包更新不重置当前页。

### 检查与复现

- 前端运行 `pnpm --dir frontend build`（含类型检查）、改动文件 ESLint、`style-audit`、`icon-audit`、`loading-audit`，均通过。Vitest 在 [DashboardView](../frontend/src/views/user/__tests__/DashboardView.spec.tsx)、[UsageSummary](../frontend/src/views/user/__tests__/UsageSummary.spec.tsx)、[AffiliateView](../frontend/src/views/user/__tests__/AffiliateView.spec.tsx)、DataTableActions、Pagination、D3LineChart 和 pointsDisplayBoundaries 共 7 个文件中通过 35 项测试。
- Docker 中以 Rust 1.91 运行 `RUST_MIN_STACK=33554432 cargo test --locked --test auth_http -- affiliate_code:: mixed_history::personal_usage_pages_and_charts_include_both_ledgers_after_import`，11 项通过。首次新增分页测试缺少充值策略初始化，补齐测试夹具后复测通过。[邀请用例](../tests/auth_http/affiliate_code.rs)验证同一绑定时间下的稳定排序、按人汇总、脱敏、每页最多 100 人、旧版无参响应和用户隔离。[混合历史用例](../tests/auth_http/mixed_history.rs)验证新旧流水按密钥及模型联合筛选和空结果。改动的四个 Rust 文件通过 rustfmt 检查。
- Playwright 使用新容器提供的前端资源，覆盖管理员和普通用户，视窗宽度 320、390、820 和 1538 px，包含深色英文模式。另用同一镜像启动无外网、临时数据库的独立容器，实际创建 21 条邀请关系，验证第二页、脱敏、鉴权和跨用户隔离。管理员桌面和普通用户手机均走通个人仪表盘、创建快捷入口、密钥菜单与编辑、用量汇总、邀请翻页。非零图表数据使用合成响应和混合流水用例核验，未发起真实计费请求。
- 两项独立检查未通过。`bash scripts/check-ui-scope.sh <上游仓库> v0.0.103` 对固定提交 `895bbb145` 报 34 个历史缺失或空文件，输出与改动前一致。扩大测试范围时，[管理端实时容量测试](../tests/auth_http/dashboard_quotas.rs)要求 `average_response_time` 和 `error_rate` 为整数 `0`，现有接口返回 `0.0`，严格 JSON 比较失败。本轮未修改该管理端接口或断言。

### 本地 Docker

执行 `docker compose build easyapi` 和 `docker compose up -d --no-build --no-deps --force-recreate easyapi`。运行镜像与新镜像均为 `6d09193e09ff`，监听 `127.0.0.1:18080`，环境配置及 `easyapi_data`、`easyapi_runtime` 卷保持不变。`/health` 返回 `ok`，浏览器请求携带 `Accept: text/html` 时四个页面均返回 HTTP 200。命令行探测不带该声明时，`/dashboard` 按[前端路由规则](../src/web.rs)返回 HTTP 404。未登录访问用量汇总、仪表盘快照、个人邀请和密钥列表均返回 HTTP 401。无数据库迁移，回退可用保留镜像 `easyapi-easyapi:before-personal-pages-e2b4d865a800` 重建应用容器。

## 2026-12-24 充值返利自动入账

[个人邀请页](../frontend/src/views/user/AffiliateView.tsx)原先只在读取时解冻，需手动转入。现在期满自动计入永久赠送积分，打开的邀请页跟随钱包余额更新，管理员可在「入账记录」查看历史和新增流水。对照固定上游 `v0.0.103` 的 `user/aff/transfer` 路由、处理器与客户端，保留旧客户端接口及授权校验。

- [后台结算](../src/affiliates/settlement/tests.rs)通过 5 项测试。冻结截止前 1 微秒保持不变，截止时入账，截止后 1 微秒只处理下一批。并发执行和重开 SQLite 不重复入账。旧余额最小精度为 0.00000001 积分。跨 64 人分页首个用户注入写入失败，其解冻、赠送批次、余额、回执和流水全部回滚，后续 69 名用户正常到账，删除用户跳过。撤销故障后仅重试未成功的余额。另覆盖全额冲回、部分退款预留跨过到期日后确认或取消、已入账退款占用钱包时另一笔正常发放。
- 中断恢复验证使用临时卷中的 2500 名合成用户，每人一笔已到期的 0.00000001 积分。管理端读到 149 笔已提交流水时，确认容器绑定测试卷且网络隔离，向其进程发送 SIGKILL。用同一测试卷重启后，核对 2500 个不同用户各有一条转入流水、一条钱包回执和一个无到期时间的赠送批次。余额精确，待入账和冻结余额均为 0，外键检查通过。临时卷已清理。
- 实际进程验证使用禁止外网的临时 Docker 容器与独立测试卷。按 10% 为同一受邀人追加充值 15 和 30 积分，按相同幂等键各重试一次。核对两笔原始冻结期限均为 604800 秒，提前调用转入接口返回 400。仅调整合成快照时间，第一笔已到期、第二笔 15 秒后到期，另有已解冻未转入的 0.125 积分。邀请人离线时启动服务，首笔入账 1.625，下一轮定时入账 3。普通用户访问管理流水返回 403，再次调用旧接口返回 400。重启后仍为两笔，赠送积分 4.625、充值积分 0。未等待真实 7 天或向真实支付平台下单。
- [退款保护](../src/wallet/affiliate_refund/quota.rs)初测发现旧库有未对应到具体冻结批次的余额。首版按原订单限制扣减，导致 `imported_refund_hold` 未按预期产生 0.15 积分的补扣。改为先保护尚未解冻的净额，再使用未分配冻结余额。该用例和 `refund_wallet` 两项均复测通过。
- [接口测试](../tests/auth_http/affiliate_code.rs)共 14 项通过，另见 [管理员充值](../tests/auth_http/balance_write.rs)、[返利设置](../tests/auth_http/registration_settings.rs) 和 [支付通知重试](../tests/auth_http/payment_config.rs)。在 Docker 的 Rust 1.91 构建阶段运行 `cargo test --locked --lib -- affiliates::`、`cargo test --locked --test refund_wallet --test imported_refund_hold` 和 `cargo test --locked --test auth_http -- affiliate_code:: balance_write::affiliate_admin_principal registration_settings::affiliate_saves registration_settings::optional_invitations registration_settings::retired_backfill payment_config::alipay_signed_notifications`。额外启用 `--features legacy-postgres` 的两项合成测试通过，覆盖归档订单与历史收款人查询、已确认充值重试只入账一次。共 24 项 Rust 定向用例通过。改动文件的 rustfmt 检查通过。
- [浏览器场景](../frontend/src/views/user/__tests__/AffiliateView.spec.tsx)在独立容器使用合成账户，390 像素手机页面一直打开，钱包刷新后冻结中由 3.00 自动变为 0.00，未点击按钮或重载页面。普通用户与管理员在 320、375、390、820、1366、1538 像素的中英文、浅深色界面进行定向验证。首次用空流水断言手机表头超时，确认移动端空列表采用空态，加入合成流水后复测卡片字段与桌面表头均通过。前端 `AffiliateView`、`AdminAffiliateSettingsView`、`oauthAffiliate`、`AppSidebar`、`SidebarMenu`、`feature-access`、`pointsDisplayBoundaries` 共 66 项通过。类型检查、Vite 构建、ESLint 和样式、图标、加载审计通过。固定上游页面清单检查仍有 34 个既有缺失项，输出与改动前一致。

- 部署前在数据卷内完成并校验 SQLite 快照，未新增数据库迁移。用镜像 `e2b4d865a800` 重建本地应用，核对进程与镜像中的二进制摘要一致，环境、端口和两个卷保持不变。`/health` 返回 `ok`，个人邀请及管理邀请记录、入账记录、返利设置页面均为 200。未登录访问个人详情、转入接口和管理员流水均为 401。回退可使用 `easyapi-easyapi:before-auto-rebate-5c834fff437b`，已入账批次及流水保留，回退后新到期的返利恢复旧版手动处理。

| 个人邀请页 | 调整前 | 调整后 |
| --- | --- | --- |
| 桌面 | [1538](screenshots/affiliate-credit-before-1538.png) | [1538](screenshots/affiliate-credit-after-1538.png) |
| 手机 | [390](screenshots/affiliate-credit-before-390.png) | [390](screenshots/affiliate-credit-after-390.png) |

## 2026-12-24 邀请返利侧栏图标居中

修正[分享图标](../frontend/src/components/icons/Icon.tsx)内部偏右的箭头。浏览器从内容审核页展开邀请返利，测得箭头横坐标由 15 改为 12，与底框中心一致。视口 1538、1280、820、390、360 像素下，图标中心与相邻菜单横向偏差为 0，桌面收起和展开均正常。中英文、浅深色、邀请记录和返利设置跳转及普通用户个人邀请入口均复测通过。

侧栏和路由 38 项测试、类型检查、构建、ESLint 与样式、图标、加载审计通过。上游 v0.0.103 页面检查仍有 34 个既有缺失项，输出不变。镜像 `5c834fff437b` 重建后健康检查正常，原环境与挂载保留，无数据库迁移。回退镜像为 `easyapi-easyapi:before-sidebar-icon-82203b282ae1`。

| 侧栏 | 调整前 | 调整后 |
| --- | --- | --- |
| 桌面 | [1538](screenshots/affiliate-icon-before-1538.png) | [1538](screenshots/affiliate-icon-after-1538.png) |
| 手机 | [390](screenshots/affiliate-icon-before-390.png) | [390](screenshots/affiliate-icon-after-390.png) |

## 2026-12-24 内容审核的解封按钮移至操作列

- [审核记录](../frontend/src/views/admin/RiskControlView.tsx)的处置状态与管理操作分列。Chrome 在 1538、1280 像素下横向滚到末尾，「解封」仍固定在右侧「操作」列。390、360 像素下按钮出现在卡片底部，无可用操作时不显示空白分隔栏。中文浅色与英文深色均验证通过，输入摘要仍能打开详情。
- 使用本地 Docker 提供的页面、同镜像隔离实例与合成审核记录。已启用、未自动封禁或缺少用户标识的记录不显示解封按钮。模拟首次请求失败，按钮可重试。再次点击向隔离实例发送一次 `POST /api/v1/admin/risk-control/users/{user_id}/unban`，请求中防止重复操作，验证用户恢复启用、同一用户的两行按钮同时消失、历史标记保留。普通用户在桌面及手机直达均返回个人仪表盘。未对本地站点用户执行解封。
- 在 `frontend` 运行 `pnpm test:run src/views/admin/__tests__/RiskControlView.spec.tsx src/components/common/__tests__/DataTableActions.spec.tsx src/i18n/__tests__/riskControlLocales.spec.ts src/router/__tests__/feature-access.spec.ts`。首次测试替身缺少国际化导出，补充原模块及分页字段后 26 项通过。类型检查、构建、改动文件 ESLint、样式、图标和加载审计通过。`bash scripts/check-ui-scope.sh <固定上游目录> v0.0.103` 报告 34 个既有缺失项，输出与前次相同。
- 已使用镜像 `82203b282ae1` 重建应用，原端口、环境、二进制文件、数据卷及运行时卷一致。`/health` 正常，`/admin/risk-control` 浏览器请求返回 200。无需数据库迁移。构建沿用本轮开始时工作区的网关界面，不包含旧运行镜像中的预留平台选择器。回退镜像为 `easyapi-easyapi:before-unban-436ca9ae025b`。

| 审核记录 | 调整前 | 调整后 |
| --- | --- | --- |
| 桌面 | [处置单元格](screenshots/risk-unban-before-1538.png) | [固定操作列](screenshots/risk-unban-after-1538.png) · [横向滚动后](screenshots/risk-unban-scrolled-1538.png) |
| 手机 | [处置字段](screenshots/risk-unban-before-390.png) | [卡片操作区](screenshots/risk-unban-after-390.png) |

## 2026-12-24 用户列表只从操作菜单编辑邀请人

- 按维护者要求移除[邀请人列](../frontend/src/views/admin/UsersView.tsx)重复的编辑按钮及其中英文提示，保留[操作 → 更多 → 编辑邀请人](../frontend/src/components/admin/user/UserRowActions.tsx)。原接口、权限和邀请关系规则不变。
- 在 1450 和 390 像素宽的浏览器中使用本地部署页面及同镜像的隔离测试库。已绑定、未绑定的邀请人字段均无可点击控件。管理员从更多菜单依次换绑、确认解除、重新指定，每次保存后核对该行与接口返回，结果一致。普通用户直达用户列表时返回个人仪表盘，未请求管理列表。未改动本地用户数据。
- 前端执行 `pnpm test:run src/components/admin/user/__tests__ src/api/__tests__/admin.users.spec.ts src/views/admin/affiliates/__tests__`，23 项通过。样式、图标、加载审计、类型检查及构建通过。`bash scripts/check-ui-scope.sh <固定上游目录> v0.0.103` 返回 1，与上轮逐项比对，仍为原有 34 项差异。
- 本地应用容器已使用镜像 `7f39e17850c2` 重建。执行文件与镜像一致，原端口、配置、环境和挂载保持不变。`/health` 和浏览器请求 `/admin/users` 均返回 200。无需数据库迁移。回退至保留镜像 `easyapi-easyapi:before-inviter-menu-c12ef1b5e509` 即恢复列内按钮。

| 合成账号截图 | 调整前 | 只读字段 | 操作菜单 |
| --- | --- | --- | --- |
| 桌面 | [原表格](screenshots/inviter-after-admin-1450.png) | [当前表格](screenshots/inviter-menu-list-1450.png) | [更多](screenshots/inviter-menu-more-1450.png) |
| 手机 | [原卡片](screenshots/inviter-after-admin-390.png) | [当前卡片](screenshots/inviter-menu-list-390.png) | [更多](screenshots/inviter-menu-more-390.png) |

## 2026-12-24 个人邀请入口和用户列表邀请人编辑

- 问题和预期。旧镜像的零奖励安装返回 `affiliate_enabled=false`，个人菜单缺少邀请入口，桌面和手机直达 `/affiliate` 都跳到 `/feature-unavailable`。现应可分享、注册、补填和查看记录。只有完整管理员可更正关系，历史返利不改归属。
- 对照 `v0.0.103` 的页面、注册与邀请契约。用户列表增加可选的 `inviter`，管理端写入与按邀请码查找为本站扩展。[页面功能](page-inventory.md#2026-12-24-个人邀请与后台更正邀请人)和[变更影响](rewrite-plan.md#2026-12-24-个人邀请与管理员更正邀请人)已更新。
- Docker 中以独立构建上下文复制测试目录，执行 `RUST_MIN_STACK=33554432 cargo test --locked --features legacy-postgres --test auth_http -- affiliate_code:: balance_write:: registration_settings::optional_invitations registration_settings::affiliate registration_settings::registration_policy feature_availability:: payment_config::confirmed_local_recharge payment_config::imported_recharge registration_settings::invitation_preview registration_settings::retired_backfill admin_user_keys::user_read_keys user_directory::current_and_archived_directory user_directory::user_detail user_directory::directory_sorts`。初轮日志没有新用例。核对容器内测试源并更新测试入口时间戳后重编，最终通过 31 项。覆盖[绑定、关系变更及历史归属](../tests/auth_http/affiliate_code.rs)、[受限密钥](../tests/auth_http/admin_user_keys.rs)、[注册策略](../tests/auth_http/registration_settings.rs)、[充值和上限](../tests/auth_http/balance_write.rs)。验证了零奖励不入账、归档及停用候选、自己及循环邀请、失效原值、并发重试、写入中断回滚、解除后重新自助绑定不重复发奖。
- 前端在 `frontend` 执行 `pnpm test:run src/components/layout/__tests__/AppSidebar.spec.ts src/router/__tests__/feature-access.spec.ts src/components/admin/user/__tests__ src/api/__tests__/admin.users.spec.ts src/views/admin/affiliates/__tests__ src/utils/__tests__/oauthAffiliate.spec.ts src/stores/__tests__/adminSettings.retry.spec.ts src/views/user/__tests__/AffiliateView.spec.tsx src/components/layout/__tests__/SidebarMenu.spec.tsx`，10 个文件 80 项通过。首次样式检查发现一个已失效的邀请页旧类名，删除该基线条目后，`pnpm style:check`、`pnpm icons:check`、`pnpm loading:check`、`pnpm typecheck`、`pnpm build` 均通过。
- 真实浏览器加载部署的静态资源。API 指向同镜像的临时 Docker 实例，禁用外网，数据库和运行时使用独立内存卷。中文浅色 1450 和 390 像素均验证普通用户通过侧栏进入、复制邀请码和链接、自动填入注册表单、注册成功后核对邀请人及名单、补填和重新生成。剪贴板用测试替身核对写入内容。管理员个人中心也能邀请。在用户列表按邀请码或邮箱搜索，验证换绑、循环拦截、解除前未提前写入、确认后解除、重新指定，以及并发更正时返回 409 并刷新。
- 英文深色测试覆盖 320、1150 和 1350 像素。换绑前后管理员分别充值 10、20 积分，比例 10%，受邀人累计上限 2.5。原、新邀请人分别冻结 1、1.5 积分，后台两条流水归属正确。首测把已绑定用户误作为未绑定，修正测试预期后确认显示已绑定状态且无补填框。各页面均无整页横向滚动。没有在本地业务库注册或修改真实用户，没有测试公网访问和外部邮件投递。
- `bash scripts/check-ui-scope.sh <固定上游目录> v0.0.103` 返回 1。98 个视图、248 个组件中已有的 34 项差异与上一轮名单逐项相同。本次涉及的页面无新增缺失。改动文件 `rustfmt --check` 仅在 `src/auth/scoped.rs` 与 `src/audit/key_lifecycle.rs` 的旧账号、渠道代码报告差异。与 HEAD 比较，格式化增删行逐行一致，其余受测文件通过。`git diff --check` 通过。
- 重建本地 `easyapi` 应用，镜像 `c12ef1b5e509`，应用执行文件与镜像匹配。原端口 `127.0.0.1:18080`、配置、环境、数据和运行时卷保持不变。`/health` 返回 200。浏览器请求带 `Accept: text/html` 时个人页、用户列表和注册页均返回 200，不声明 HTML 的普通请求按原 SPA 规则返回 404。公开设置允许邀请、注册非必填。未登录请求邀请详情、候选查询、更新邀请人均返回 401。
- 无数据库迁移。已保留 `easyapi-easyapi:before-inviter-400f0cc3b7c1`。回退镜像会恢复原菜单和旧额度计算方式，已提交的关系与流水保留。需撤回个别换绑时先在新版本更正。分享链接使用浏览器当前站点域名，本机回环地址不能供其他设备访问。

| 合成账号截图 | 调整前 | 调整后 | 编辑邀请人 |
| --- | --- | --- | --- |
| 个人邀请 · 桌面 | [入口不可用](screenshots/inviter-before-user-1450.png) | [分享与邀请记录](screenshots/inviter-after-user-1450.png) | — |
| 个人邀请 · 手机 | [入口不可用](screenshots/inviter-before-user-390.png) | [分享与邀请记录](screenshots/inviter-after-user-390.png) | — |
| 用户列表 · 桌面 | [原列表](screenshots/inviter-before-admin-1450.png) | [邀请人列](screenshots/inviter-after-admin-1450.png) | [弹窗](screenshots/inviter-edit-1450.png) |
| 用户列表 · 手机 | [原用户卡片](screenshots/inviter-before-admin-390.png) | [邀请人字段](screenshots/inviter-after-admin-390.png) | [弹窗](screenshots/inviter-edit-390.png) |

## 2026-12-24 邀请奖励与充值返利

- 预期为绑定即发永久赠送积分，充值返利只冻结 168 小时。管理员追加本金和自助充值共享专属比例、累计上限和冲回后的可用额度。普通用户不能修改配置，历史补发接口不可再执行。对照固定上游 `v0.0.103` 和维护者本次要求，旧设置只供导入对账。
- 在 Docker 的 Rust 构建阶段复制 `tests`，使用 `RUST_MIN_STACK=33554432 cargo test --locked --features legacy-postgres --test auth_http -- affiliate_code:: balance_write:: payment_config::confirmed_local_recharge payment_config::imported_recharge registration_settings::affiliate registration_settings::configured_rewards registration_settings::retired`，18 项均通过。[绑定与转入](../tests/auth_http/affiliate_code.rs)核对绑定失败整笔回滚、重试不多发、冻结不可提前转入、到期只解冻一次，以及转入批次到期时间为空。通过测试库调整冻结截止时间模拟到期，未实际等待七天。`cargo test --locked --test refund_affiliate` 的冲回预留、释放和扣回测试通过。
- [管理员充值](../tests/auth_http/balance_write.rs)验证旧开关关闭和旧期限已过时仍按本金返利，赠送、扣减、设置余额不触发。并发重试同一回执只记一次，注入返利流水失败时余额、流水同时回滚。只存有旧专属比例而站点没有启用返利时不产生无法领取的返利。[支付履约](../tests/auth_http/payment_config.rs)初测发现迁入站点尚未核对返利来源时，本地订单提前从 PAID 变为 COMPLETED。增加来源核验后，来源缺失或不匹配时保持 PAID，核对完成才履约。混合来源净返利 2.75、上限 3 时，管理员充值 20 只增加 0.25。实付金额升降序均将无支付订单的管理员充值排到有金额记录之后。
- [设置与已移除接口](../tests/auth_http/registration_settings.rs)验证旧客户端回传的五项字段被忽略、读取时省略，错误奖励不部分保存。历史补发预览、执行和进度三条路由均返回 404，原 pending 任务未续跑。旧数据导入脚本保留历史行核对，更新运行时断言，Python 语法检查通过。未连接外部 PostgreSQL 或实际支付渠道。
- 在 `frontend` 运行 `pnpm style:check`、`pnpm icons:check`、`pnpm loading:check`、`pnpm typecheck`、`pnpm build` 均通过。`pnpm test:run` 定向检查[返利设置](../frontend/src/views/admin/affiliates/__tests__/AdminAffiliateSettingsView.spec.tsx)、邀请参数、路由权限、公共表格与列表等 13 个文件共 75 项通过。使用 Git Bash 运行 `bash scripts/check-ui-scope.sh <固定上游仓库> v0.0.103` 返回 1，检查 98 个视图和 248 个组件，与上次检查相比缺失项均为相同的 34 个，未新增。
- 使用 Chrome 与隔离的同版本 Docker 服务，临时数据库和密钥仅存在于内存卷。使用合成账号在桌面和手机上验证规则保存、仅提交变更字段、错误值阻止提交、专属用户搜索、新增、重复码拦截、批量调整、重置确认和旧地址跳转。普通用户直达管理页跳转到仪表盘，读写设置与读取专属用户均为 403。另在两个视口模拟列表加载和保存各失败一次，独立重试成功，失败期间输入保留。
- 断网测试容器使用真实应用二进制和两个临时内存卷。已提交后强制中止服务进程，在相同卷重启并重试绑定与充值，双方绑定奖励各一次，本金及返利也各一次。另两笔发送后不读响应，立即中止及延迟 50 毫秒中止时，重启后分别观察到未提交和已提交。用原幂等键各重试两次，三笔本金合计 300，返利三笔合计 45，未发现半笔入账或重复发放。
- 部署后的静态资源分别验证中文浅色 320、390、768、1024、1538 像素和英文深色 320、1366 像素。初测平板固定操作栏遮挡比例，手机端保存按钮换行、日期占位文字截断。改用图标按钮、缩短列名和筛选提示后，768 像素下表格与可视区同宽 631 像素，390 像素下四项设置与保存按钮同屏，日期筛选显示开始和结束日期。专属比例限两位小数，避免服务端把 0.001% 舍入为零。
- 用两个普通会员分别在桌面和手机绑定合成邀请码，双方即时奖励为 30 和 15。重复提交同一笔管理员充值 100，再追加赠送 50，按 15% 专属比例只冻结 15。按邮箱及“管理员充值”搜索正确，管理员备注未出现在明细中。[用户列表的充值按钮](../frontend/src/components/admin/user/UserBalanceModal.tsx)向每位测试会员追加 60，均只发出一个带幂等键的请求，返利记录显示 9，赠送积分余额不变。
- `docker compose build easyapi` 后执行 `docker compose up -d --no-build --no-deps --force-recreate easyapi`。更新筛选提示前后后端二进制摘要一致，最终镜像 `400f0cc3b7c1`，容器 `easyapi-easyapi-1`。环境变量、127.0.0.1:18080、`easyapi_data` 和 `easyapi_runtime` 一致。`/health`、返利设置、返利记录和个人返利页面均为 200，未登录访问管理设置、专属用户和返利记录接口均为 401，已移除的补发预览为 404。所有业务写入验证使用独立容器，未向日常使用的实例写入测试数据。
- 无数据库升级。原镜像保留为 `easyapi-easyapi:before-affiliate-rules-0a4d63832c38`。回退镜像不撤销已发积分及冻结流水，旧设置和补发入口会恢复，需先核查未完成的历史任务。

| 返利设置 | 调整前 | 调整后 |
| --- | --- | --- |
| 桌面 1538 × 1261 | [旧表单](screenshots/affiliate-rules-before-1538.png) | [规则和专属用户](screenshots/affiliate-rules-after-1538.png) |
| 手机 390 × 844 | [旧表单](screenshots/affiliate-rules-before-390.png) | [紧凑表单](screenshots/affiliate-rules-after-390.png) |

## 2026-12-24 账号收益列表对齐

- 在本机 18080 端口加载前端资源，用断网临时 Docker 容器的内存卷导入 33 个合成账号。操作检查使用实际收益和档位接口。截图额外模拟非零收益与额度快照，错误检查单次模拟 503，未读取或写入本地业务库，未调用上游。
- 对照账号列表和归档账号，原收益表格有深色横线，窄屏只能左右滚动。改用相同的表格与行样式后，1538 × 1261 下九列可见，悬停时九个单元格底色一致，额度提示保留剩余比例、重置时间与采样时间。初测操作列拖动区多占 4 像素，取消该列的拖动柄后复测，可视宽度和内容宽度均为 1168 像素。768、1024 像素下在表格内部横向滚动到最右，名称与操作列位置不变。
- 中英文、明暗主题检查覆盖 320 至 1538 像素。390 像素下首屏列表按每页 20 张卡片渲染，排序菜单可用。中文桌面及手机均验证第二页 13 条、切换每页 50 条、搜索、平台与档位联动、三种周期、五种排序、四个可选列、打开及关闭详情、空结果和失败后刷新。排序首选降序，再次操作切换升序，切换指标回到第一页且仅发一次请求。切换周期更新排序字段，显隐列不触发列表请求。英文 1366 和 320 像素下，键盘或触屏排序与列菜单均可用。
- 普通用户在 1440 和 390 像素下直达管理页均跳回仪表盘，未发管理列表请求，直接请求该接口返回 403。匿名请求返回 401。
- [新增页面用例](../frontend/src/views/admin/__tests__/AccountProfitView.spec.tsx)与表格、账号操作、布局等共 10 个测试文件 48 个用例通过。前端 `pnpm style:check`、`pnpm icons:check`、`pnpm loading:check`、`pnpm typecheck`、`pnpm build` 通过。对固定版本 `895bbb145` 执行 `bash scripts/check-ui-scope.sh <上游目录> v0.0.103` 仍返回 1，逐项比较与前次相同的 34 个缺项，无新增。
- 使用 `docker compose build easyapi` 和 `docker compose up -d --no-build --no-deps --force-recreate easyapi` 更新至 `0a4d63832c38`。核对 127.0.0.1:18080、环境变量、数据卷、运行时卷保持不变，`/health` 与管理页均返回 200。无数据库迁移。回退可将本地 `easyapi-easyapi:before-profit-table-38ea193d78c7` 重新标记为 `easyapi-easyapi:latest`，按相同方式仅重建应用容器。

| 界面 | 调整前 | 调整后 |
| --- | --- | --- |
| 桌面 1538 × 1261 | [独立表格](screenshots/account-profit-table-before-1538.png) | [共享账号表格](screenshots/account-profit-table-after-1538.png) |
| 手机 390 × 844 | [横向表格](screenshots/account-profit-table-before-390.png) | [卡片与排序](screenshots/account-profit-table-after-390.png) |

## 2026-12-24 用户充值入口与列表操作对齐

对照固定上游 `895bbb145` 的用户页面、管理 API、路由与余额处理逻辑，将积分旁和菜单内重复的「充值」合并到操作列首位。保留原弹窗、余额调整接口、幂等请求头和权限限制。用本地镜像的页面资源及断网临时容器验证，账号、用户与金额均为合成数据。未写入实际用户余额，未执行真实上游授权或导入导出。

- 桌面 1440 和手机 390 像素宽度下，管理员操作普通用户时，按钮顺序为充值、编辑、启停、更多。管理员行不出现启停、删除及多余分隔线。「更多」不再重复充值。充值 2 积分、退款 1 积分各发送一次 `POST /api/v1/admin/users/:id/balance`，均带幂等请求头，分别为 `add` 和 `subtract`，余额和列表刷新一致。点积分数值和菜单里的积分变动记录均跳转到对应的 `user_id`。普通用户不能进入管理页，读列表和写余额都返回 403。
- 中文桌面用户菜单由 192 像素调整到 144 像素，图标起点差由 28 像素降至 0。用户、账号、账号监控行菜单使用实色背景，图标按钮保持正方形。英文 1366 和 320 像素宽度下可用回车打开用户菜单、Esc 返回触发按钮。「更多操作」可滚动和连续切换列，验证导入与重新授权弹窗可打开并取消，账号监控的退出会话确认可取消。初次检查误将工具栏「更多操作」当作行内按钮，改用表格行与卡片范围定位后复测通过。
- 在临时浏览器中把 `admin-users-table-sort:column-widths` 和 `account-table-sort:compact:column-widths` 的 `actions` 设为 72，复现用户、账号操作区分别溢出 74 和 24 像素。解除操作列最大宽度限制后，768、1024 和英文 1280 像素宽度下无裁切。其余列仍按已保存宽度显示。
- 320 像素宽度下，分组和个人密钥卡片原先分别溢出 24 和 108 像素，390 像素下密钥卡片仍溢出 38 像素。共享表格支持按钮换行后，复测这两种宽度的分组、个人密钥、用户、公告、IP 和优惠码，操作区均靠左且无横向溢出。公告、IP、优惠码与个人密钥列表使用合成响应。流量监控初次无请求样本，明细按钮按预期禁用。补充合成趋势、告警和错误请求响应后，桌面与手机的告警规则、请求详情操作按钮均与内容左边界对齐。
- 首次单测用了本项目 Vitest 版本不支持的断言，改为直接核对调用参数和次数。前端运行 `pnpm test:run`，覆盖[用户操作](../frontend/src/components/admin/user/__tests__/UserRowActions.spec.tsx)、[账号操作](../frontend/src/components/admin/account/__tests__/AccountActionMenu.spec.tsx)、[列宽](../frontend/src/components/common/__tests__/DataTableActions.spec.tsx)、用户 API、账号选择、管理页布局、列表滚动、分组颜色与流量监控，9 个文件共 45 项通过。`pnpm typecheck`、`pnpm build`、`pnpm style:check`、`pnpm icons:check`、`pnpm loading:check` 通过。`bash scripts/check-ui-scope.sh <固定上游目录> v0.0.103` 返回 1，逐项比对与上次相同的 34 项历史缺失，无新增。
- 本地执行 `docker compose build easyapi`、`docker compose up -d --no-build --no-deps --force-recreate easyapi`。最终运行镜像 `38ea193d78c7`，端口、配置、环境、数据卷和运行时卷不变。`/health` 和浏览器访问 `/admin/users`、`/admin/accounts`、`/admin/accounts/monitor`、`/admin/groups`、`/admin/gateway/traffic`、`/keys` 均返回 200，匿名访问用户列表接口返回 401。无数据库迁移，回退镜像为 `easyapi-easyapi:before-user-actions-ea5ef99b18ee`。

| 页面与宽度（像素） | 原界面 | 新界面 |
| --- | --- | --- |
| 用户列表 · 1440 | [修改前](screenshots/row-actions-before-users-menu-1440.png) | [修改后](screenshots/row-actions-after-users-menu-1440.png) |
| 用户卡片 · 390 | [修改前](screenshots/row-actions-before-users-menu-390.png) | [修改后](screenshots/row-actions-after-users-menu-390.png) |
| 账号行内菜单 · 390 | [修改前](screenshots/row-actions-before-accounts-menu-390.png) | [修改后](screenshots/row-actions-after-accounts-menu-390.png) |
| 账号工具栏 · 390 | [修改前](screenshots/row-actions-before-tools-390.png) | [修改后](screenshots/row-actions-after-tools-390.png) |
| 账号监控 · 390 | [修改前](screenshots/row-actions-before-monitor-menu-390.png) | [修改后](screenshots/row-actions-after-monitor-menu-390.png) |
| 分组管理 · 320 | [修改前](screenshots/row-actions-before-groups-320.png) | [修改后](screenshots/row-actions-after-groups-320.png) |
| 个人密钥 · 320 | [修改前](screenshots/row-actions-before-keys-320.png) | [修改后](screenshots/row-actions-after-keys-320.png) |

## 2026-12-24 分组颜色快捷编辑

管理员可在 `/admin/groups` 直接改色，减少列表中的重复信息和打开整份编辑表单的操作。对照固定上游 `895bbb145` 和本地[分组更新逻辑](../src/groups/update.rs)，复用 `PUT /api/v1/admin/groups/:id`，请求体只传 `color`。浏览器加载本地 Docker 页面资源，API 写入隔离容器的临时库。测试使用合成账号和 6 个演示分组，未改动现有分组。

- 中文桌面 1440 和手机 390 像素宽度下，名称后的「颜色」只显示色块。点按预设色立即保存，选回当前颜色不发请求。自定义颜色支持取色器和十六进制输入，非法值无法提交。按 Esc 或点关闭按钮丢弃未提交的改动。模拟一次 503 后，列表保留原色，草稿可重试，成功刷新后颜色一致。
- 英文桌面 1536 和手机 320 像素宽度下，首次发现弹窗关闭按钮的点击范围造成 1 像素横向溢出。将按钮内移后，四种宽度均无横向溢出。用键盘打开弹窗、修改颜色并连续按回车，在请求延迟 850 毫秒时只发出一次更新。除颜色和更新时间外，返回的 47 个字段保持不变。
- 普通用户在桌面和手机均无法直达管理页，直接改色返回 403。管理员提交无效颜色返回 400。匿名访问分组列表接口返回 401。
- 首次类型检查发现账号列表仍需只读色块，恢复 `GroupSwatch` 后复测通过。在 `frontend` 运行 `pnpm test:run`，覆盖[选色器](../frontend/src/components/admin/group/__tests__/GroupColor.spec.tsx)、分组复制、排序、用量汇总与模型展示，6 个文件共 23 项通过。`pnpm typecheck`、`pnpm build`、`pnpm style:check`、`pnpm icons:check` 和 `pnpm loading:check` 通过。`bash scripts/check-ui-scope.sh <固定上游目录> v0.0.103` 仍报告与改动前相同的 34 项历史缺失，本次未新增缺失。
- 运行 `docker compose build easyapi` 和 `docker compose up -d --no-build --no-deps --force-recreate easyapi`，确认运行镜像 `ea5ef99b18ee`。端口、环境和两个挂载卷保持不变。`/health` 和浏览器访问 `/admin/groups`（Accept 为 `text/html`）返回 200。无数据库迁移。保留回退镜像 `easyapi-easyapi:before-group-color-a3fe9d965e11`，回退后原编辑表单仍可修改已保存的颜色。

| 检查位置 | 修改前 | 修改后 | 预设色保存后再次打开 |
| --- | --- | --- | --- |
| 桌面深色 | [原列表](screenshots/group-color-before-list-1440.png) | [仅显示色块](screenshots/group-color-after-list-1440.png) | [已选中绿色](screenshots/group-color-after-selected-1440.png) |
| 手机浅色 | [原卡片](screenshots/group-color-before-list-390.png) | [仅显示色块](screenshots/group-color-after-list-390.png) | [已选中绿色](screenshots/group-color-after-selected-390.png) |

## 2026-12-24 移除账户菜单的 GitHub 入口

移除侧栏账户菜单中管理员专属的固定仓库链接和中英文 `nav.github`。对照固定版本 `895bbb145` 的 `AppNavUserModule.vue`，该项为直达外链，没有独立后端请求。用本地 Docker 页面资源、隔离临时库和合成用户进行下列检查，未访问外部仓库。

- 修改前，在 `/admin/affiliates/settings` 打开账户菜单，桌面、折叠侧栏和手机抽屉各有一个 GitHub 外链。修改后这三个位置及平板图标栏和抽屉均无该外链。桌面和手机菜单各缩短 40 像素。管理员仍能看到新手引导，普通用户在 `/keys` 使用的菜单没有该管理员操作。两种角色均可从菜单跳到 `/profile`。
- 复测 1440、900 和 390 像素宽度。在英文环境中额外提供合成文档地址和联系信息，确认文档地址未被误删，支持信息和语言设置可见。未改动第三方登录和系统更新。
- 首次测试在管理员界面等待普通用户工单菜单，定位失败。改为直接定位账户菜单按钮后复测通过。在 `frontend` 运行 `pnpm test:run`，选择 [UnifiedNavigation](../frontend/src/components/layout/__tests__/UnifiedNavigation.spec.tsx)、[AppSidebar](../frontend/src/components/layout/__tests__/AppSidebar.spec.ts) 和 [feature-access](../frontend/src/router/__tests__/feature-access.spec.ts)，共 52 项通过。`pnpm typecheck`、`pnpm build`、`pnpm style:check`、`pnpm icons:check` 和 `pnpm loading:check` 通过。`bash scripts/check-ui-scope.sh <固定上游目录> v0.0.103` 仍报告 34 个历史缺失项，输出与改动前相同。
- 本地执行 `docker compose build easyapi` 和 `docker compose up -d --no-build --no-deps --force-recreate easyapi`。容器使用镜像 `a3fe9d965e11`，原端口、环境、数据卷和运行时卷不变。`/health`、`/admin/affiliates/settings`、`/keys`、`/profile` 返回 200，匿名访问 `/api/v1/auth/me` 返回 401。无数据库迁移。可用保留镜像 `easyapi-easyapi:before-account-menu-6030f2bbde87` 回退。

| 检查位置 | 修改前 | 修改后 |
| --- | --- | --- |
| 桌面管理员菜单 | [深色](screenshots/account-menu-before-admin-1440.png) | [深色](screenshots/account-menu-after-admin-1440.png) · [英文及配置文档](screenshots/account-menu-en-admin-1440.png) |
| 手机账户菜单 | [管理员](screenshots/account-menu-before-admin-390.png) | [管理员](screenshots/account-menu-after-admin-390.png) · [普通用户](screenshots/account-menu-after-user-390.png) |

## 2026-12-24 可用渠道的模型展示

在 `/available-channels` 使用临时用户、独立的临时数据库和合成渠道复现截图问题。浏览器加载本地 Docker 的实际页面资源，登录与设置走隔离实例，渠道列表返回可复现的合成样本。未使用真实用户的登录信息或配置。

- **背景**　原模型浮层在深色和浅色下的背景不透明度分别为 22% 和 18%，表格字样和分隔线穿透浮层。改用 `glass={false}` 的 Liquid Popover，独立实底、边框和阴影。浏览器读取浮层的计算背景并用 Canvas 检查透明通道，明暗主题均为 255，元素不透明度为 1。
- **等高与折叠**　用 3、4、19、8、1、0 个模型的六个渠道对照。1440 像素宽时桌面行高原为 51 至 282 像素，现均为 72 像素。390 像素宽时手机卡片原为 217 至 433 像素，现均为 217 像素。初测时超长名称可能独占第二行，导致只剩省略按钮，手机末项还少一条分隔线的高度。为按钮预留宽度，收窄末个长标签，最后一项保留透明边框后复测通过。
- **交互**　普通用户中文 1440×900 深色、390×844 浅色，管理员英文 1536×900 浅色、430×900 深色均通过。支持悬停、触摸、键盘 Tab 切换和 Esc 关闭。点「…」可查看 19 个模型，最后一个模型仍可打开价格。搜索其名称时命中项排到首位，清空后顺序恢复，未命中时显示空态。
- **响应式**　增加超长名称、长描述、多分组和连续超长模型样本，在 320 至 2400 像素间做 20 次宽度检查，各宽度内行高一致，模型最多两行，无半截标签、按钮覆盖或页面横向滚动。根字号放大至 125% 后，在 390、1152、1366、1920 像素宽度复核通过。
- **定向测试**　在 `frontend` 运行 `pnpm typecheck`、`pnpm build`、`pnpm style:check`、`pnpm icons:check`、`pnpm loading:check` 均通过。`pnpm test:run` 选择 [AvailableChannelsTable](../frontend/src/components/channels/__tests__/AvailableChannelsTable.spec.tsx)、[feature-access](../frontend/src/router/__tests__/feature-access.spec.ts)、[UnifiedNavigation](../frontend/src/components/layout/__tests__/UnifiedNavigation.spec.tsx)、[featureFlags](../frontend/src/utils/__tests__/featureFlags.spec.ts)，共 44 项通过。首次导航测试出现异步渲染和 MobX 写入警告，改为等待数据及在 action 内修改测试配置，复测未再出现。运行 `bash scripts/check-ui-scope.sh <固定上游目录> v0.0.103` 仍有 34 个历史缺失项，与本次改动前输出相同。
- **部署与回退**　执行 `docker compose build easyapi` 和 `docker compose up -d --no-build --no-deps --force-recreate easyapi`。本机镜像 `6030f2bbde87`，端口 `127.0.0.1:18080`、环境与两个原卷保持不变。`/health`、`/available-channels` 返回 200，匿名访问 `/api/v1/channels/available` 返回 401。无数据库升级。可用保留的 `easyapi-easyapi:before-channel-layout-56e7f3558d59` 重建应用回退。

| 验证场景 | 修改前 | 修改后 |
| --- | --- | --- |
| 桌面深色 | [浮层透底与行高不齐](screenshots/channel-models-before-1440.png) | [列表](screenshots/channel-models-after-list-1440.png) · [模型价格](screenshots/channel-models-after-price-1440.png) · [完整列表](screenshots/channel-models-after-all-1440.png) |
| 手机浅色 | [浮层透底与卡片高度不齐](screenshots/channel-models-before-390.png) | [列表](screenshots/channel-models-after-list-390.png) · [模型价格](screenshots/channel-models-after-price-390.png) · [完整列表](screenshots/channel-models-after-all-390.png) |

## 2026-12-24 系统测试专用账号

本轮仅检查管理员测试、系统记录和相关账务。功能测试使用隔离的临时数据库、合成凭据和模拟上游。没有在运行中的业务账号上发起测试。

- **授权和归属**　管理员零余额、无个人密钥时可以从账号监控选择目标模型。普通用户、全局管理密钥和全权限管理密钥不能发起测试。系统测试身份没有用户行和个人密钥。旧客户端的密钥列表只返回一个不含凭据的兼容项。提交旧密钥引用不改变测试归属。流量监控可按系统测试筛选，个人记录和管理员个人请求均不含这些记录。
- **升级和后台任务**　使用 `node scripts/check-system-test-account.cjs easyapi-easyapi:before-system-tests-43554e7346a9 easyapi-easyapi:latest e9f565d32859`。从空库安装旧版，创建一份旧归因计划，将个人密钥设为过期。复用临时卷升级后，连接测试上游报告 11 个输入 Token（含 3 个缓存）及 4 个输出，明细显示 8 个新输入、3 个缓存和 4 个输出。旧计划准时执行，模拟超时触发冷却。发起人改为普通用户后，直接调用、到期复测和下一次定时扫描均未再发送采样。余额与扣款流水不变，完整性、外键检查通过。
- **调度和计量**　运行 `node scripts/check-fingerprint-cooldown.cjs easyapi-easyapi:latest e9f565d32859`，另以 `--stall` 模拟长时间未结束的响应。归因明确不符、超时续期、无法归因恢复均通过。每轮 7 次独立采样对应 7 条系统记录，合计 600 输入、1800 输出，个人余额、密钥额度和扣费笔数未变。常规请求携带系统身份元数据仍按原密钥扣款。并发提交同一结果只更新一次上游配额，中断的测试不会自动重放。
- **前端**　`pnpm typecheck`、`pnpm build`、`style:check`、`icons:check`、`loading:check` 和 8 个文件的 40 项定向测试通过。浏览器用 1440×900 深色和 390×844 浅色各检查管理员单次、批量测试、排除冷却账号、筛选请求和打开详情，以及普通用户直接访问拦截。两种宽度没有页面级横向溢出。对照固定版本 `895bbb145` 运行 `scripts/check-ui-scope.sh` 仍报告 98 个视图、248 个组件中的 34 个历史缺失项，输出与改动前完全相同。
- **首次失败与复测**　初次构建遇到未启用的时钟接口、依赖可选导入功能的测试辅助方法和两个未传用量对象的图片单测。分别改用系统时钟、在合成库通过管理接口轮换旧密钥、为图片单测补充实际用量断言。前端首次使用了当前测试库不支持的断言，改为分别检查调用次数和参数后通过。统计测试初次因合成库没有安装标记返回 503，按正式安装方式补齐测试前置数据。连续测试时发现汇总沿用旧缓存，系统测试专用统计和图表已单独读取当前数据。
- **后端复测**　在 Docker 构建环境运行 `cargo test --locked --lib -- accounts::fingerprint:: system_tests:: accounts::connection_test:: usage_history::admin::cleanup::`，共 38 项通过。`cargo test --locked --test auth_http` 按 `account_fingerprint::`、`account_connection::`、`admin_usage::`、`admin_usage_charts::`、`proxy_test::` 和 SMTP、内容审核、对象存储、三项计费探测用例筛选，36 项通过。另以 `usage_cleanup::` 核对清理，3 项通过。隔离库执行清理时仅清掉 7 条目标测试记录，3 条普通业务记录全部保留。
- **接口复测**　首次代理测试遇到 SQLite 写锁，返回 503。改为在网络测试结束后记录结果，短时写锁按同一请求号有限次补写，避免重复向代理发送请求。更新了已退役账号选项和旧管理密钥权限的断言，覆盖废弃参数忽略、无效开关返回 400 和管理密钥发起测试返回 403。再次验证流式响应、图片预览和用量。浏览器连续两轮测试后，系统测试汇总从 3 条更新到 5 条。
- **本机部署**　保留旧镜像 `easyapi-easyapi:before-system-tests-43554e7346a9`。用 SQLite 在线备份在 `easyapi_data` 卷生成 `/data/before-system-tests-0476.sqlite`，权限 0600。备份版本 0475，`PRAGMA quick_check` 通过。执行 `docker compose build easyapi` 和 `docker compose up -d --no-build --no-deps --force-recreate easyapi`，确认容器使用镜像 `56e7f3558d59`。环境、原数据卷、运行时卷和端口 `127.0.0.1:18080` 保持不变。升级后版本 0476，系统测试身份仅一条，在用户与个人密钥中均为零条。快速完整性检查和新增表外键检查通过。`/health`、账号列表、账号监控及系统测试页面返回 200，未登录读取测试记录、列举模型或提交连接与归因测试均返回 401。浏览器验证使用本机新构建的页面资源，API 指向同版本的临时隔离库。
- **范围与回退**　未连接真实上游，未对真实用户发起测试。需要回退时先暂停任务，保留升级后数据并核对新增账务，再配对使用 0475 备份和旧镜像，避免覆盖升级后的业务记录。

| 操作 | 改动前 | 改动后 |
| --- | --- | --- |
| 批量归因测试 | [桌面](screenshots/system-test-before-bulk-1440.png) · [手机](screenshots/system-test-before-bulk-390.png) | [桌面](screenshots/system-test-after-bulk-1440.png) · [手机](screenshots/system-test-after-bulk-390.png) |
| 单次归因测试 | 原先需要个人密钥 | [桌面](screenshots/system-test-after-single-1440.png) · [手机](screenshots/system-test-after-single-390.png) |
| 请求明细 | [桌面](screenshots/system-test-before-requests-1440.png) · [手机](screenshots/system-test-before-requests-390.png) | [桌面](screenshots/system-test-after-requests-1440.png) · [手机](screenshots/system-test-after-requests-390.png) |
| 请求详情 | 原先归属个人用户 | [桌面](screenshots/system-test-after-detail-1440.png) · [手机](screenshots/system-test-after-detail-390.png) |

## 2026-12-24 账号管理侧栏样式

在 `/admin/accounts` 复现桌面名称出现独立边框、箭头出现小块底色且比相邻菜单右偏 12 像素。旧链接悬停规则与按钮的展开样式分别生效。调整后由[整行](../frontend/src/components/layout/AppSidebar.css)显示背景，[链接和展开按钮](../frontend/src/components/layout/SidebarMenu.tsx)分别保留交互及键盘焦点。

Chrome 加载本地 Docker 静态资源，登录和业务接口使用无外网临时容器与合成用户。中文深色 1440×900 和英文浅色 1280×800 下，名称与箭头高度均为 38 像素，箭头可点击区域宽 42 像素，与“用户管理”的箭头横坐标相同。两处悬停截图在各自尺寸下的哈希一致。验证 Tab 和 Shift+Tab 焦点、空格及 Enter 展开收起、名称直达列表、当前页高亮、收窄侧栏后从浮层选择监控页。平板 768×920 与手机 390×844 点击整行展开收起，选择账号列表才关闭抽屉。普通用户桌面和手机无管理入口，均可进入个人密钥页。六组验证均通过。

[修复前](screenshots/account-menu-before-label-1440.png) · [修复后](screenshots/account-menu-after-label-1440.png) · [收起状态](screenshots/account-menu-after-closed-1440.png) · [手机抽屉](screenshots/account-menu-after-drawer-390.png)

在 `frontend` 执行 `pnpm style:check`、`pnpm icons:check`、`pnpm loading:check`、`pnpm typecheck`、`pnpm build` 和 `pnpm test:run src/components/layout/__tests__ src/router` 均通过，11 个测试文件共 116 项。固定上游 `bash scripts/check-ui-scope.sh <固定仓库> v0.0.103` 报告 34 个既有缺失或空文件，与修复前结果一致。人工核对了固定版侧栏、现有导航、路由和角色入口。

重建本地 Compose 镜像并重建 `easyapi` 应用。运行镜像 `43554e7346a9` 与构建结果一致，仅前端资源层变化。原环境、端口与两个卷均保留，无数据库升级。健康检查、账号列表及监控页均返回 200，未登录管理接口返回 401。可用 `easyapi-easyapi:before-account-menu-1b6f96d619cb` 回退。

## 2026-12-24 账号监控的模型归因冷却

账号监控需要区分“明确识别到其他模型”和“无法确认模型”，并且在复测完成前保持停调。入口、状态与访问条件见[页面清单](page-inventory.md#2026-12-24-账号监控的模型归因冷却)，数据和回退边界见[迁移计划](rewrite-plan.md#2026-12-24-账号监控的模型归因冷却)。

测试只使用合成账号、随机生成的测试密钥和本地回环服务。数据库升级在临时卷中先用上一版镜像初始化 0474，创建手动停调的账号，再以新镜像升级到 0475。新字段均为空，原调度值保持关闭，`PRAGMA quick_check` 返回 `ok`。另用空卷验证全新初始化。升级本机应用前已保留 0474 一致性备份和旧镜像。

首次在隔离 Docker 中提交归因任务时，普通请求能到达回环服务，归因在第一条采样前返回 `billing_failed`，未进入冷却。定位到未映射目标重复写入 `billing_model`，违反 0245 的差异字段约束。现仅在计费模型和请求目标不同时写入覆盖值，价格、余额校验及幂等结算流程不变。

复测中，三次任务依次产生接受其他模型、超时、未能归因的结果，7 个采样请求均完成独立结算。此时账号已解除冷却，网关却仍返回 503。OpenAI 调度器原先将持久化的 `model_fingerprint` 当成未知配置，先允许此观察字段并保持其他未知传输配置不可用。单测通过后端到端复测仍返回 503。在隔离库中只交替使用归因前后的账号加密记录，同一请求分别返回 200 和 503，排除余额及限流时间因素。

继续将复现步骤缩短为读取一次归因模型列表，不提交测试。读取前 HTTP 200，读取后 503。定位到选择器还保存了 `upstream_model_catalog`，OpenAI 传输配置检查将这份目录缓存拒绝。现在模型目录缓存和最新归因结果均按观察数据处理，仅允许对象或空值，其他未知配置仍然拒绝。冷却以数据库中的独立状态为准。

在 Docker 的 Rust 1.91 构建环境中，`cargo test --locked --lib -- accounts::fingerprint:: accounts::pool_monitor:: accounts::openai_ws::shadow_tests modeltrace::` 通过 22 项。覆盖目标 `gpt-6.2-sol` 与明确归因 `gpt-5.6-luna`、同一模型的别名、候选排名、样本不足、请求超时和计算超时。模拟重启、并发到期扫描和错过常规计划时段，验证只入队一次，复测完成前 HTTP 和 WebSocket 均不可选，复测后保留人工停调及过载限制。单独模拟 429 和连续无有效样本的响应，两者均未进入冷却。

扩展后重跑 6 项冷却及选号测试，全部通过，含 WebSocket 已占槽续接。首次单独筛选新增 HTTP 用例未匹配，重新编译 `auth_http` 后，`account_fingerprint::` 的 6 项与 `responses_account_state::`、`responses_ws::ws_receipt_recovery_splits_cache` 各 1 项均通过。验证了普通用户 403、筛选和统计互斥、两种测试返回 409、调度开关不能绕过冷却，以及历史可读。

额外选跑 `responses_http::codex_text_limit_retry_and_concurrent_recovery_use_one_versioned_debit`。中断重开、并发恢复与单次扣款断言均通过，后续旧分组定价断言在 `tests/auth_http/responses_http.rs:3369` 报 `RowNotFound`。该断言依赖 [已退役的 model_pricing 字段](../src/groups/mod.rs)，未恢复旧功能。另在临时卷中给 `wallet_usage_debits` 添加仅测试用的中断触发器，确认首个采样已计量、未扣款、未误冷却。撤销触发器后以同一临时卷连续启动两次，两次均只有一张已结算回执、一笔扣款及一条幂等记录。

前端在 `frontend` 目录执行样式、图标、加载动画审计、`pnpm typecheck`、`pnpm build` 和定向 `pnpm test:run`，均通过。46 个测试文件共 393 项，包含两项冷却状态展示用例。固定上游 `bash scripts/check-ui-scope.sh <固定仓库> v0.0.103` 仍未通过，98 个视图和 248 个组件中有 34 个既有缺失或空文件，与改动前检查结果逐行一致。

Chrome 预览用隔离后端及合成管理员、普通用户。模拟上游真实返回 408，管理员可按“冷却中”筛选，账号监控和账号列表均禁用调度开关，历史与计划设置可打开，详情不显示开始测试。普通用户直达管理页面跳转，管理接口返回 403。另用合成列表响应覆盖同时显示模型不符、测试超时、复测中和正常账号的场景，验证仅勾选冷却账号时禁用批量测试，混选时只提交其余目标。中文检查 1440 和 390 像素，英文检查 320、768 和 1440 像素，页面无横向溢出。

最终版本在 Docker 内运行以下两组测试，分别通过 23 项和 8 项。前端复跑审计、类型检查、构建和上述 393 项测试均通过。

```sh
cargo test --locked --lib -- accounts::fingerprint:: accounts::pool_monitor:: accounts::openai_ws::shadow_tests modeltrace:: --test-threads=3
cargo test --locked --test auth_http -- account_fingerprint:: account_monitor:: responses_account_state:: ws_receipt_recovery_splits_cache --test-threads=3
node scripts/check-fingerprint-cooldown.cjs easyapi-easyapi:latest e9f565d32859
node scripts/check-fingerprint-cooldown.cjs easyapi-easyapi:latest e9f565d32859 --stall
```

[隔离脚本](../scripts/check-fingerprint-cooldown.cjs) 使用本地 Node 22 镜像（可将 `e9f565d32859` 换成本机的 Node 22 镜像名）、无外网容器和一次性数据卷。两轮均通过。读取模型列表前后，同一会话请求均为 200。以 `gpt-6.2-sol` 为目标，使用仓库中的合成样本使分类器判定为 `gpt-5.4`。冷却截止时间精确为任务结束后 86,400,000 毫秒，手动归因和连接测试返回 409，只有该账号的网关返回 503，回环服务未收到新的业务请求。

仅提前临时库的到期时间，未调整系统时钟或本机业务数据。后台自动复测时仍禁止调度和手动测试。一轮返回 HTTP 504，另一轮返回 HTTP 200 后中断响应体传输并等待 90 秒，两轮都重新冷却 24 小时。再次模拟到期，复测未能归因，冷却字段全部清空，同一会话恢复 200。每轮 3 条归因历史、7 个不同采样请求、7 张已结算回执。未调用真实外部模型，未等待自然经过 24 小时。

联调还发现弹窗的下拉选项被遮罩挡住。将层级修正限定在对话框内打开的选择器。重建后使用实际 Docker 静态资源和隔离后端复测 1440×900 深色桌面及 390×844 浅色手机。合成管理员混选正常与冷却账号，用鼠标和触控选择密钥、模型并提交，两端都只有正常账号发出一次请求并返回 200。冷却筛选、历史查看及普通用户访问限制复测通过。

[桌面调整前](screenshots/fingerprint-cooldown-before-1440.png) · [桌面调整后](screenshots/fingerprint-cooldown-after-1440.png) · [手机调整前](screenshots/fingerprint-cooldown-before-390.png) · [手机调整后](screenshots/fingerprint-cooldown-after-390.png) · [手机冷却状态](screenshots/fingerprint-cooldown-status-390.png) · [手机筛选结果](screenshots/fingerprint-cooldown-filter-390.png)

本机 Compose 使用 `docker compose up -d --no-build --no-deps --force-recreate easyapi` 切换至重建镜像 `1b6f96d619cb`，运行镜像一致。保留原环境、密钥、端口 `127.0.0.1:18080`、数据卷 `easyapi_data` 和运行时卷 `easyapi_runtime`。升级后版本为 0475，账号表完整性检查通过，到期扫描索引存在，未按历史记录触发冷却。健康检查及两个管理页面以浏览器请求头访问均返回 200，未登录访问监控及冷却筛选接口均返回 401。启动后未发现归因任务警告或进程崩溃。

回退材料为本机镜像 `easyapi-easyapi:before-fingerprint-cooldown-b383320be06d` 及原卷内权限为 0600 的 `/data/before-fingerprint-cooldown-0475.sqlite`。备份完整性检查通过。恢复前须核对升级后的账务和冷却状态，不能直接覆盖新增业务数据。

## 2026-12-24 统一列表页布局

目标是让筛选、操作和分页在相同位置出现，减少首屏中表格上方的常驻内容。入口和条件见[页面树](page-tree.md)，布局契约见[页面清单](page-inventory.md#2026-12-24-统一列表页布局)。

Chrome 加载本地 Docker 静态资源。登录后的 API 使用网络隔离、临时存储的同版本容器，创建合成管理员、普通用户、工单、普通分组和 OpenAI 账号，回环服务模拟成功和错误响应。未使用真实账号及上游凭据。订单列表仅在测试浏览器中模拟支付可用。内容审核记录和已配置渠道的展示使用合成响应。未执行真实支付、外部 IP 地区查询、日志删除或解封。

| 操作与预期 | 实际结果 |
| --- | --- |
| 1440 × 900 和 390 × 844 下检查 21 个管理端与 5 个个人端列表视图 | 52 次检查均无页面横向溢出或未翻译的字段。另在 320、820 像素宽度验证换行和表格内部滚动，360、1366 像素下抽查英文。 |
| 2274 × 1033 宽屏上使用 10 条账号检查对齐和隔行底色 | 首次发现管理端宽度限制在 1440 像素，可展开记录按分组重复使用首行底色。取消列表宽度上限，按数据行索引着色。复测搜索框与总数的左缘重合，功能区与翻页区的右缘重合，10 行交替使用两种底色。 |
| 账号、用户与分组。筛选靠左，操作靠右，选择后显示批量工具栏 | 展开和收起附加筛选、选择全部结果、从用户搜索框选择 API Key 分组均通过。33 条分组记录每页 20 条可前后翻页，切换 50 条后只剩一页。 |
| 短列表与空结果。左下显示总数，只有一页时禁用前后翻页 | 积分变动查无结果时仍显示 0 条，重置恢复。空工单、单行账号、审计日志筛选均验证。 |
| 个人使用记录与管理端请求明细。首屏直接展示明细，计数在各页一致 | 首测 22 条请求时，管理端按旧参数仅显示 21 条。改为使用已有的精确计数参数后，桌面和手机两端均显示 22 条，第二页和返回第一页通过。桌面表体独立滚动，页脚不随表体移动。 |
| 个人统计、请求详情和导出。普通用户不能访问管理接口 | 个人统计弹窗、列设置、错误请求切换和 CSV 下载通过。管理员旧地址跳转、请求详情、按请求号查找、清除条件、Excel 下载通过。按请求号筛选隐藏清理操作。普通用户直达管理端时未发出管理端明细请求。 |
| 工单、系统日志与内容审核。弹窗关闭后可继续操作原列表 | 管理端仅未读、清除筛选、两端打开会话均通过。日志按关键词和客户端请求 ID 检索，取消编辑不保存，临时库中改保留天数再打开可读回，取消清理未发送删除请求。审核记录详情、搜索、运行状态、引擎与会话、内容审计设置均可打开。 |
| 有条件的列表。未配置时沿用原访问限制 | 无支付配置的订单入口和未配置的渠道入口按权限跳转。初次仅模拟渠道入口时，真实接口按配置返回 404。补齐合成响应后检查到手机搜索图标与文字重叠，改用共享搜索框，桌面和手机刷新、无结果、按模型搜索均通过。 |

前端在 `frontend` 目录执行 `pnpm typecheck`、`pnpm build`、`node scripts/style-audit.mjs`、`node scripts/icon-audit.mjs` 和 `node scripts/loading-audit.mjs`，均通过。首次扩展测试有三个旧断言仍预期订阅分组单列。按现有分组契约验证历史订阅归入已停用且可筛选，未修改业务逻辑。精确计数补测后一共 45 个文件 391 个用例通过。导航测试仍有测试环境 MobX 与 React act 警告。

~~~sh
pnpm test:run src/router src/views/admin/gateway/__tests__ src/components/layout/__tests__ src/api/__tests__/requestRecords.spec.ts src/utils/__tests__/pointsDisplayBoundaries.spec.ts src/utils/__tests__/formatMoneyUnits.spec.ts src/i18n/__tests__ src/views/admin/ops/utils/__tests__ src/composables/__tests__/useRoutePrefetch.spec.ts src/stores/__tests__/adminSettings.retry.spec.ts src/components/common/__tests__/Pagination.spec.tsx src/composables/__tests__/usePersistedPageSize.spec.ts src/components/support/ticketMessages.spec.ts src/components/account/__tests__ src/utils/__tests__/accountSelection.spec.ts src/views/admin/__tests__/AdminPageTitles.spec.ts src/views/admin/__tests__/apiKeyGroupFilterOptions.spec.ts src/api/__tests__/admin.groups src/components/payment/__tests__/orderUtils.points.spec.ts
~~~

从仓库根目录运行 `bash scripts/check-ui-scope.sh <固定上游仓库> v0.0.103`，基线为 `895bbb145330b837e5bee817749dda7a13326dac`。98 个视图和 248 个组件中有 34 个历史路径缺失或为空，脚本退出 1。与上一次清单逐项比对，路径集合相同。

本地执行 `docker compose build easyapi` 和 `docker compose up -d --no-build --no-deps --force-recreate easyapi`。运行镜像 `b383320be06d` 与构建一致，绑定 `127.0.0.1:18080`，挂载 `easyapi_data:/data` 和 `easyapi_runtime:/var/lib/easyapi-runtime`，环境配置未变。`/health` 和页面直达返回 200，匿名访问个人用量、管理账号和系统日志接口均返回 401。无数据库迁移。需要回退时，将 `easyapi-easyapi:before-list-layout-7a1328358977` 恢复为本地应用镜像标签并以原 Compose 配置重建应用。

图例补充　[宽屏账号列表，10 条合成账号](screenshots/list-admin-accounts-after-2274.png) · [请求明细，22 条合成记录](screenshots/list-traffic-paging-1440.png)

| 合成数据截图 | 调整前 | 调整后 |
| --- | --- | --- |
| 账号列表 | [桌面](screenshots/list-admin-accounts-before-1440.png) · [手机](screenshots/list-admin-accounts-before-390.png) | [桌面](screenshots/list-admin-accounts-after-1440.png) · [手机](screenshots/list-admin-accounts-after-390.png) |
| 个人使用记录 | [桌面](screenshots/list-user-usage-before-1440.png) · [手机](screenshots/list-user-usage-before-390.png) | [桌面](screenshots/list-user-usage-after-1440.png) · [手机](screenshots/list-user-usage-after-390.png) |

## 2026-12-24 流量监控整合管理端请求记录

目标是让管理员在一个入口完成请求排查和消费核对，保留个人中心与历史数据。见[页面清单](page-inventory.md#2026-12-24-流量监控整合管理端请求记录)和[回退方案](rewrite-plan.md#2026-12-24-流量监控整合管理端请求记录)。

Chrome 加载本地 Docker 的前端。已登录场景将 API 转发到同镜像、禁用外部网络且使用临时存储的测试容器。仅设置合成管理员、普通用户、分组、密钥和账号，使用回环模拟上游产生一次成功和一次 400 响应。未使用现有账号或调用真实 OpenAI。清理只查任务列表，未提交删除。

| 操作与条件 | 预期 | 实际 |
| --- | --- | --- |
| 访问[五个旧地址](page-tree.md#兼容跳转)，切换明细、统计和排行 | 统一进入流量监控，筛选和权限不变 | 全部、普通用户、管理员分别落到对应角色。用户、日期、账号和测试请求筛选保留，重置后恢复全部。打开明细时不请求性能快照 |
| 从明细行、详情图标或概览的时段请求列表打开同一条成功请求 | 能核对本次请求的路由、用量、时延和扣费 | 请求号与模拟记录一致。按完整请求号或本地 UUID 均能查到同一记录，消费核对显示已结算，关闭弹窗后保留查询条件 |
| 对时段请求的详情查询注入重复匹配、零匹配、503 | 不误选第一条，失败后可以重试 | 分别提示多条记录、未命中、加载失败，均不显示账单。恢复成功响应后点击重试可查看详情和回执 |
| 切换用量统计、用户排行、错误请求和性能分析，测试导出和清理入口 | 各区按需取数，费用与明细一致 | 统计和图表均显示 0.00055200 积分。用户排行沿用筛选。错误列表和时延分布返回 200。Excel 下载成功，按请求号或单一角色筛选时不显示清理 |
| 普通用户、匿名访问 | 管理明细与个人用量隔离 | 普通用户打开五个旧地址和两个新入口均回到个人仪表盘，个人 `/usage` 正常加载。管理用量、回执、时段请求接口对普通用户返回 403，对未登录请求返回 401 |
| 关闭历史监控或向前端提供简易模式身份 | 继续提供请求明细与用量统计，无历史运维请求 | 临时容器 `OPS_ENABLED=false` 时成功。模拟简易模式身份也通过。直接使用 `RUN_MODE=simple` 未通过界面模式断言，[现有身份接口](../src/auth/mod.rs#L1010)固定返回 `standard`。本次未更改全站身份与菜单策略 |

验证与复现

- 中文桌面 1440×900、触屏 390×844，另测英文深色 320、360、820、1280 像素宽度。首次窄屏英文标签相邻过紧，改按标签内容分配宽度。初版小额用量在图表中显示为零，统一积分展示精度，并按卡片宽度安排图表。原性能页用例在数据返回前读取结果，改为等待直方图请求完成后复测。
- 前端执行 `pnpm typecheck`、`pnpm build`、`pnpm style:check`、`pnpm icons:check`、`pnpm loading:check` 通过。首次类型检查缺少计费分支收窄，样式检查发现旧别名，修正后复测通过。扩测中英文命名空间时有 2 项缺少 `getLocaleMessage`，补齐读取方法和新路由断言后通过。定向 Vitest 共 32 个文件、216 项通过，侧栏用例仍有 React `act` 提示。
- 复现命令为 `pnpm test:run src/router src/views/admin/gateway/__tests__ src/components/layout/__tests__ src/api/__tests__/requestRecords.spec.ts src/utils/__tests__/pointsDisplayBoundaries.spec.ts src/utils/__tests__/formatMoneyUnits.spec.ts src/i18n/__tests__ src/views/admin/ops/utils/__tests__ src/composables/__tests__/useRoutePrefetch.spec.ts src/stores/__tests__/adminSettings.retry.spec.ts`。主要新增用例覆盖[筛选与模式](../frontend/src/views/admin/gateway/__tests__/recordFilters.spec.ts)、[请求号回查](../frontend/src/api/__tests__/requestRecords.spec.ts)、[旧地址](../frontend/src/router/__tests__/feature-access.spec.ts)与[积分显示](../frontend/src/utils/__tests__/formatMoneyUnits.spec.ts)。
- `bash scripts/check-ui-scope.sh <固定上游仓库> v0.0.103` 对照 `895bbb145330b837e5bee817749dda7a13326dac`，退出码 1。98 个视图和 248 个组件中 34 个缺失或为空。对照[前次记录](#2026-12-24-以流量监控为主整合运维)增加 1 个，即本次按要求移除的管理端 `UsageView.tsx`。其余 31 个在当前 HEAD 已缺失，另 2 个是此前移除的分组模型重定向字段和功能管理页。未修改检查规则。
- `docker compose build easyapi` 后执行 `docker compose up -d --no-build --no-deps --force-recreate easyapi`。运行镜像 `7a1328358977`，服务 `127.0.0.1:18080`，`/health` 返回 200。环境配置与两个卷 `easyapi_data`、`easyapi_runtime` 均保持原样。无数据库迁移。

截图均为合成数据

| 设备 | 原管理端 | 整合后 |
| --- | --- | --- |
| 桌面 | [使用记录](screenshots/traffic-records-before-1440.png) · [请求分析](screenshots/traffic-analysis-before-1440.png) | [请求明细](screenshots/traffic-records-after-1440.png) · [详情](screenshots/traffic-detail-with-check-1440.png) · [用量统计](screenshots/traffic-billing-after-1440.png) |
| 手机 | [使用记录](screenshots/traffic-records-before-390.png) · [请求分析](screenshots/traffic-analysis-before-390.png) | [请求明细](screenshots/traffic-records-after-390.png) · [详情](screenshots/traffic-detail-with-check-390.png) · [用量统计](screenshots/traffic-billing-after-390.png) |

## 2026-12-24 单次 Responses 请求的转发与结算

按[请求流程](request-architecture.md)核对普通 OpenAI 分组、平台 Key、上游 API Key 与钱包计费。在 Docker 构建容器内用临时 SQLite 和回环模拟上游验证，测试阶段使用 `--network=none`。未挂载应用数据卷，未联测真实上游或 OAuth 账号。

首次运行 `cargo test --locked --offline --test auth_http -- responses_http::responses_http_accounts_for_unary_and_stream_without_enabling_ws responses_http::codex_text_limit_retry_and_concurrent_recovery_use_one_versioned_debit --test-threads=1`，两条综合测试均失败。[第 619 行](../tests/auth_http/responses_http.rs#L619)仍要求旧的 `POST /api/v1/admin/channels` 返回 200，实际为 404。[第 3369 行](../tests/auth_http/responses_http.rs#L3369)依赖已退役的[分组 model_pricing 字段](../src/groups/mod.rs#L28)，查询自定义报价记录返回 `RowNotFound`。

复测在容器内临时新增独立用例，沿用[同一模拟上游、账号和请求构造](../tests/auth_http/responses_http.rs#L9)，不创建旧渠道或设置旧分组报价。下列结果只覆盖所列场景，原综合用例仍失败。

| 场景与复现条件 | 预期 | 实测 |
| --- | --- | --- |
| 按[备用账号配置](../tests/auth_http/responses_http.rs#L576)创建两账号，主账号优先级 1，备用 90。向 `POST /v1/responses` 发送 `gpt-4.1-mini`、`stream=true`、`max_output_tokens=16`、`input=stream-switch` | 主账号仅有空事件后明确失败，允许换号。只展示成功结果，结算一次 | 模拟上游调用 2 次，实时 RPM 为 2，活动数归零。客户端收到 `response.completed`，未见主账号失败事件。用响应 `x-client-request-id` 关联到备用账号的 `settled` 记录。普通输入 80、缓存输入 20、输出 10，使用记录和钱包扣款各 1 条 |
| 使用同一 Key 和相同 `Idempotency-Key` 重发上例 | 阻止重复发送 | 返回 409，上游调用数仍为 2 |
| 同一接口使用新幂等键，改用[stream-late](../tests/auth_http/responses_http.rs#L149) | 已输出文字后停止重试，按可信用量结算 | HTTP 200 后先收到文字，再收到 `response.failed`。上游仅尝试 1 次，输入 10、输出 1，扣款 1 条 |
| 复用[模型映射、参数重试与并发恢复场景](../tests/auth_http/responses_http.rs#L3252)至第 3353 行，首次结算通过临时触发器中断，移除触发器后并发调用两次恢复 | 只补结算，不重发推理或重复扣款 | 映射后上游共收到 2 次请求，恢复后次数不变，扣款与使用记录各 1 条。原幂等键重发返回 409 |

## 2026-12-24 以流量监控为主整合运维

依据固定版 `895bbb145` 的监控面板、管理 API、运维路由与测试，对照整合前镜像 `1999d20a0a9a` 和[现有入口](page-tree.md#兼容跳转)。目标是在一个入口查看流量与排障，复用相同筛选条件下的历史数据，保留运维独有能力。

### 页面、权限与数据

Chrome 从本地应用加载页面。管理员和普通用户的 API 请求均发往断网、使用临时存储的同版测试容器。只使用合成账号与分组。另对图表非零值、简易模式及故障响应使用合成数据。

- 在 1440×900 桌面和 390×844 触屏进入 `/admin/ops?tr=1h`，跳到 `/admin/gateway/traffic` 并保留时间。侧栏只保留网关下的流量监控。概览各读取一次实时指标和历史快照。依次打开请求分析、运行状态、告警中心、系统日志和监控设置，共享时间不变，未重复请求快照。运行状态展开后才请求实时 QPS 和 TPS。原运维页首次进入会同时发出 9 个运维监控请求，本项计数不含账号、分组和全局设置。
- 选择近 5 分钟、1 小时、6 小时、24 小时和 30 分钟，核对快照、时长分布、错误分布以及手动刷新时的请求参数。新建合成 OpenAI 分组，选择分组与平台，切换分析、请求明细和运行状态后仍携带对应条件，取消分组后请求移除分组 ID。自定义时间提交后，快照与请求明细的起止时间一致。
- 点击请求总数和错误请求的数值区域，分别打开请求与错误明细。请求明细用起止时间，错误请求用 `request-errors` 查询。旧上游错误、告警规则和设置书签能打开对应内容。全屏可通过 Esc 返回。告警规则可创建草稿和打开编辑。采集间隔清空不会发送更新，填写合法值后保存并重新打开可读回。通知与策略弹窗及运行配置可打开。
- 普通用户访问新旧管理地址返回用户仪表盘，访问实时和历史管理接口返回 403。简易模式仅显示概览。模拟监控禁用或快照失败时实时指标仍可读，不发出多条替代查询，服务恢复后刷新可重试。未发送真实告警、执行日志清理或调用外部模型。

### 问题及复测

首次测试仍要求旧监控组件提供全屏标题，现改为检查新流量页仅在全屏提供标题。浏览器首次打开告警页时空草稿导致渲染异常，现按编辑状态加载。修复页签被长内容挤压、窄屏错误趋势操作溢出及触屏整卡点击区域缩小。320、390、768、1024、1440 像素宽度检查未发现页面横向溢出，覆盖中英文和明暗两种主题。

在 Docker 的第一次筛选复测中，地址变化后历史查询仍使用初次进入时的条件。等待后仍可复现。改为按当前条件执行请求，并补充时间与分组回归用例。重新构建后连续切换和手动刷新均发出正确参数，桌面、手机及自定义时间复测通过。

### 构建和回退

- 前端 `pnpm typecheck`、`pnpm build`、style-audit、icon-audit、loading-audit 通过。Vitest 定向运行布局、路由、网关、运维、管理设置重试、国际化键、管理页标题和路由预加载相关测试，21 个文件共 235 项通过。新增[筛选及刷新测试](../frontend/src/views/admin/gateway/__tests__/traffic.spec.ts)。
- `bash scripts/check-ui-scope.sh <固定上游仓库> v0.0.103` 返回 1。346 个视图及组件中有 33 项缺失或为空，其中 31 项在当前 HEAD 已缺失，其余为此前明确移除的分组模型重定向字段和功能管理页。本次整合没有新增缺失文件。
- `docker compose build easyapi` 后用 `docker compose up -d --no-build --no-deps --force-recreate easyapi` 重建。运行镜像 `4c5c4ad730ab`，容器进程二进制一致。保留 127.0.0.1:18080、`easyapi_data` 和 `easyapi_runtime`。健康检查及新旧页面入口返回 200，匿名查询实时、快照和阈值接口均返回 401。无数据库迁移。[回退方式](rewrite-plan.md#2026-12-24-以流量监控为主整合运维)。

截图中的非零流量为模拟数据。桌面 [原流量页](screenshots/gateway-traffic-before-1440.png) · [原运维页](screenshots/gateway-ops-before-1440.png) · [合并后概览](screenshots/gateway-traffic-after-1440.png) · [运行状态](screenshots/gateway-runtime-after-1440.png)。手机 [原流量页](screenshots/gateway-traffic-before-390.png) · [原运维页](screenshots/gateway-ops-before-390.png) · [合并后概览](screenshots/gateway-traffic-after-390.png) · [运行状态](screenshots/gateway-runtime-after-390.png)。

## 2026-12-24 功能入口自动显示

依据维护者要求和固定基线 `895bbb145` 的功能管理页、设置接口与业务入口，验证移除手动总开关后的行为。范围、入口和回退分别见[页面基线](page-inventory.md#2026-12-24-功能入口自动显示)、[显示条件](page-tree.md#显示条件)和[迁移计划](rewrite-plan.md#2026-12-24-功能入口自动显示)。

### 管理和个人菜单

Chrome 使用 1440×900 桌面和 390×844 触屏窗口。前端从本地应用加载，写操作只发往断网、临时存储的合成站点，分别使用管理员和普通用户。未使用现有账号、数据库或真实支付凭据。另用英文核对桌面管理端和手机个人中心的入口、配置页与未配置提示。

- 管理员打开 `/admin/settings/features`、旧可用渠道配置地址，均转到 `/admin/settings`。展开系统设置只显示平台设置、访问与用户、邮件与运维。支付、返利、风控和运维书签转到各自的配置页。普通用户直达管理地址转到仪表盘，写管理设置返回 403。
- 空站点保留内置账号工单。充值、我的订单、邀请返利和可用渠道在侧栏隐藏，直达显示功能暂不可用。使用合成配置依次验证仅返利、返利和支付同时可用、仅支付、全部清空。管理员在返利设置填入 8 再清零，无须重载即可看到管理记录与个人菜单同步变化。旧表单的启用与用户可见字段不改变状态。
- 专属分组未授权时隐藏可用渠道，授权后可以进入且仅加载一次渠道详情，撤权后隐藏，停用最后一条渠道后公开状态为假。旧渠道写接口已退役，首次用它建数据得到 404。复测在临时库预置一条合成历史渠道，通过管理接口修改分组授权，采用实际应用二进制和真实读取接口。手机初测误选隐藏的桌面单元格，改用可见内容复测通过。

| 对照范围 | 变更前或配置为空 | 变更后或已配置 |
| --- | --- | --- |
| 系统设置 · 桌面 | [原功能页](screenshots/features-before-1440.png) | [平台设置](screenshots/features-after-1440.png) |
| 系统设置 · 手机 | [原功能页](screenshots/features-before-390.png) | [设置菜单](screenshots/features-after-390.png) |
| 个人中心 · 手机 | [无支付及返利配置](screenshots/features-empty-390.png) | [可用支付方式与返利](screenshots/features-configured-390.png) |

### 定向检查与基线差异

- 前端执行 `pnpm typecheck`、`pnpm build` 和 style、icon、loading 三项审计，均通过。首次类型检查发现重复翻译键和未使用参数，首轮单测仍依赖旧的独立支付状态请求，修正后 [导航](../frontend/src/components/layout/__tests__/UnifiedNavigation.spec.tsx)、[路由](../frontend/src/router/__tests__/feature-access.spec.ts)、设置缓存、功能状态与支付配置等 19 个文件、236 个用例通过。
- 扩展到支付组件、支付视图和设置 API 等 28 个文件时，293 个通过，6 个失败。用未修改的 `171bb0b` 单独复测，失败名称完全相同。包括 `settings.authSourceDefaults` 两项、`paymentFlow` 一项、`paymentUnitBoundaries` 两项、`paymentWechatResume` 一项。
- `bash scripts/check-ui-scope.sh <固定上游目录> v0.0.103` 返回 1。346 个基线文件有 33 个已移除，31 个在 `171bb0b` 即缺失，另一个为前一轮移除的分组模型转发组件。本轮新增差异为按要求删除的功能管理视图。未补空壳文件。
- Docker 内以 `RUST_MIN_STACK=33554432 cargo test --locked --test auth_http -- feature_availability::` 复现[自动显示检查](../tests/auth_http/feature_availability.rs)。首次测试使用了格式错误的合成支付字段，工单、OAuth 注册、支付历史和运维用例仍依赖旧开关。改用有效格式和当前配置条件，保留未登录 401、越权拒绝、凭据脱敏、旧库对账、订单归属与重复写入检查。
- Rust 扩展复测覆盖注册、OAuth、邀请、工单、运维、内容审核、支付配置、订单与钱包并发重试。75 个用例中 69 个通过，新增的 4 个自动显示用例全部通过。第一次扩展检查有 14 个失败，调整旧开关预期并补足支付和奖励样本后，其中 9 个通过，另 5 个在 `171bb0b` 也失败。最终增加钱包并发与管理员充值两项，前者通过，后者未通过。对 `git archive 171bb0b` 导出的未修改基线使用相同筛选，70 个用例中 64 个通过，6 个失败。与工作区逐项比对，失败名称一致，管理员充值返利在相同断言处失败。
- 已有失败涉及订阅商品页、含订阅的订单校验、订阅汇率字段、积分购买订阅、注册发放订阅和管理员充值返利。无可用支付方式时订单提交会提前返回 `PAYMENT_DISABLED`，同名旧用例的失败断言可能早于基线。没有恢复旧订阅或隐藏失败。
- 返利比例缺省为零，绑定奖励可单独启用入口。个人明细与管理员概览均验证零比例、个人比例和清除覆盖。浏览器确认仅绑定奖励时显示 0%，设置后显示 7.25%。仅有美元支付方式时不显示人民币充值。
- 当时的[在线充值完成逻辑](../src/user_directory/payment_orders/fulfillment.rs)对新返利仍取零，[管理员充值](../src/user_directory/balance_write.rs)也没有接入[返利入账函数](../src/affiliates/rebate.rs)。该次检查未新增资金发放、未补发历史返利。2026-12-24 的新规则和实测见[邀请奖励与充值返利](#2026-12-24-邀请奖励与充值返利)。未连接真实支付平台，未执行全量回归。

### 本地部署

`docker compose build easyapi` 后用 `docker compose up -d --no-build --no-deps --force-recreate easyapi` 重建应用。运行镜像为 `1999d20a0a9a`，进程可执行文件与镜像内二进制一致，保留 `127.0.0.1:18080`、`easyapi_data:/data` 和 `easyapi_runtime:/var/lib/easyapi-runtime`。未增加数据库迁移。健康检查、公开设置及前端入口返回 200。匿名读取管理设置、工单摘要和结账信息均返回 401。回退镜像为 `easyapi-easyapi:before-auto-features-1674e6be2cfe`，回退后恢复读取原发布开关。

## 2026-12-23 分组模型转发入口合并

「分组管理 → 模型重定向」与「模型管理 → 模型映射」都通过 `PUT /api/v1/admin/groups/:id` 写入 `model_forwarding`。合并后仅模型管理编辑转发规则。分组管理保留模型页快捷入口和独立的展示列表。见[页面树](page-tree.md#管理端)。

- Chrome 在 1440×900 桌面和 390×844 触屏窗口加载本地 Docker 页面。API 请求发往断网、临时卷、合成账号的独立同版本容器。创建和编辑分组的请求均无转发规则及其快照，未改列表时编辑请求也没有 `models_list_config` 或 `expected_model_settings`。从分组行直达对应模型管理，候选提示、手输目标、重复校验、精确匹配和通配符预览均通过。保存后再次编辑分组，规则不变。手动清空后刷新，规则保持为空。
- 打开分组弹窗后模拟另一管理员修改转发。分别保存分组说明和展示列表，两次均返回 200，回读保留最新规则。只改展示时，快照仅含原展示列表。并发修改同一展示列表返回 409，保留弹窗并提示刷新，旧说明与旧列表均未覆盖新数据。普通用户直达两个页面均跳转到仪表盘，读取和更新分组均返回 403。初次手机脚本只查找桌面表格行，补充移动端卡片选择器后通过。
- 在 `frontend` 执行 `pnpm test:run src/views/admin/gateway/__tests__ src/views/admin/__tests__/groups src/components/admin/group/__tests__ src/components/layout/__tests__ src/router/__tests__ src/views/admin/__tests__/AdminPageTitles.spec.ts`，19 个文件共 199 项通过。类型检查、生产构建、style-audit、icon-audit、loading-audit 和 `git diff --check` 通过。
- Docker 中执行 `cargo test --locked --test auth_http -- gateway_policy::group_form_saves_preserve_concurrent_forwarding_and_check_only_the_catalog gateway_policy::model_rules_and_visible_catalog_save_together_without_changing_access_or_price group_create::group_model_forwarding_create_replace_preserve_and_clear group_duplicate::duplicate_receipt_redacts_nested_keys_and_rechecks_actor gateway_admission::model_list_aliases_use_group_policy_and_codex_validators` 和 `cargo test --locked --lib -- group_forwarding_requires_a_name_and_rewrites_at_most_once`，共 6 项通过。改动的 Rust 文件通过 rustfmt 检查。
- `bash scripts/check-ui-scope.sh <EasySub2api 仓库> v0.0.103` 返回 1。固定上游的 98 个视图、248 个组件中有 32 个文件缺失，31 个在 `171bb0b` 已缺失，本次新增差异是按要求移除的 `GroupModelForwardingFields.tsx`。
- 额外运行 `embeddings::embeddings_aliases_select_an_embedding_key_and_settle_the_reported_image_subset` 未通过。原用例第 91 行要求返回已退役的 `web_search_price_per_call`，旧镜像 `8833aa5ed446` 也不返回该字段。仅在临时副本调整该断言后，模拟上游第 40 行的账号预期与实际选择不符，第 123 行得到 502。临时还原改动前的分组快照校验逻辑复测，结果相同。仓库内该用例与账号调度未改。未调用外部付费上游。
- `docker compose build easyapi` 后执行 `docker compose up -d --no-build --no-deps --force-recreate easyapi`。运行镜像 `1674e6be2cfe` 与构建结果一致，进程使用镜像内二进制，保留 `127.0.0.1:18080`、`easyapi_data` 和 `easyapi_runtime`。`/health`、`/admin/groups`、`/admin/gateway/models` 返回 200，未登录访问两个分组列表接口返回 401。无数据库迁移。回退镜像见[迁移计划](rewrite-plan.md#2026-12-23-分组模型转发入口合并)。

| 编辑分组（合成数据） | 调整前 | 调整后 |
| --- | --- | --- |
| 桌面 | [1440px](screenshots/group-forward-before-1440.png) | [1440px](screenshots/group-forward-after-1440.png) |
| 手机 | [390px](screenshots/group-forward-before-390.png) | [390px](screenshots/group-forward-after-390.png) |

## 2026-12-23 侧栏项目名称与版本

原侧栏将 Rust build 和版本号放在同一按钮中，标签和空白也会打开弹窗。现按[页面树](page-tree.md#系统配置)将名称置于徽标上方，名称为静态文本，徽标是独立按钮。空值和原默认名称在侧栏显示为 EasyApi，自定义名称沿用站点配置。无数据迁移。

- 在 `frontend` 执行 `pnpm test:run src/components/layout/__tests__ src/router/__tests__ src/stores/__tests__/app.spec.ts src/utils/__tests__/featureFlags src/views/admin/__tests__/SystemUpdatesDialog.spec.tsx src/views/admin/__tests__/AdminPageTitles.spec.ts`，15 个文件 205 项通过。`pnpm typecheck`、`pnpm build`、style-audit、icon-audit、loading-audit 和 `git diff --check` 通过。
- Chrome 加载 Docker 页面，覆盖 320–1440px、桌面与抽屉、收起状态、中英文和深浅色。名称为 12px，版本为 10px。示例版本 v0.1.0 的可点击范围在桌面为 63×18px，在手机抽屉为 63×24px，均与可见徽标重合。长名称、长版本独立截断，读取失败仍保留箭头。名称无焦点，Tab 从 Logo 进入版本按钮，Enter 可打开弹窗，Escape、关闭按钮和遮罩可关闭。
- 390px 手机初测发现浏览器将名称上的触点重定向至下方按钮。记录原始落点并过滤偏移点击后，在 320px 和 390px 复测名称、徽标右侧 6px 空白均无动作，直接点徽标只触发一次检查。另测名称左右边缘、抽屉关闭和 Logo 返回对应仪表盘通过。均使用浏览器触摸模拟，未测实体设备。
- 同镜像、禁用外网的隔离服务以合成账号验证。管理员在 1440px 和 390px 点击名称、空白均无请求，点击版本徽标才打开弹窗，关闭保留原地址。普通用户在 820px 和 360px 无版本入口或系统管理请求。简易模式由前端模拟及单测覆盖。未执行安装、回退或应用内重启。
- `docker compose build easyapi` 和 `docker compose up -d --no-build --no-deps easyapi` 后，运行镜像为 `8833aa5ed446`，保留 `127.0.0.1:18080`、`easyapi_data` 和 `easyapi_runtime`。健康检查返回 200，未登录读取版本和检查更新均返回 401。`bash scripts/check-ui-scope.sh <EasySub2api 仓库> v0.0.103` 仍返回 1，31 个缺失文件均已在 `171bb0b` 缺失，本轮新增 0 项。

| 合成数据截图 | 调整前 | 调整后 |
| --- | --- | --- |
| 桌面默认名称 | [1440px](screenshots/site-header-before-expanded-1440.png) | [1440px](screenshots/site-header-after-expanded-1440.png) |
| 深色自定义名称 | [1280px](screenshots/site-header-before-expanded-1280.png) | [1280px](screenshots/site-header-after-expanded-1280.png) |
| 手机抽屉 | [390px](screenshots/site-header-before-expanded-390.png) | [390px](screenshots/site-header-after-expanded-390.png) |
| 普通用户 | [1360px](screenshots/site-header-before-expanded-1360.png) | [1360px](screenshots/site-header-after-expanded-1360.png) |

另见[长名称与预发布版本](screenshots/site-header-after-expanded-1180.png)和[平板图标栏](screenshots/site-header-after-rail-820.png)。

## 2026-12-23 系统更新弹窗

侧栏版本徽标在原页面打开 [系统更新弹窗](page-tree.md#系统配置)，避免跳转时丢失用户输入。独立页面和相关样式已移除。原视图文件改为 Liquid Dialog，保留接口和构建类型限制。

- 在 `frontend` 运行 `pnpm test:run src/components/layout/__tests__ src/router/__tests__ src/stores/__tests__/app.spec.ts src/utils/__tests__/featureFlags src/views/admin/__tests__/SystemUpdatesDialog.spec.tsx src/views/admin/__tests__/AdminPageTitles.spec.ts`，15 个文件 203 项通过。`pnpm typecheck`、`pnpm build`、style-audit、icon-audit、loading-audit 和 `git diff --check` 通过。
- Chrome 加载本地 Docker 资源，覆盖管理后台、管理员个人中心、桌面收起、平板图标栏、手机抽屉、中英文和深浅色。更新操作期间阻止重复提交，平时可用关闭按钮、Escape 或遮罩退出，焦点返回徽标或手机菜单按钮。实测弹窗关闭后保留手工修改的未保存数值、查询参数、锚点和菜单选择。手机横屏 568×320 首测正文可见高度 97px，改为按空间并排放置按钮后复测 145px。长版本号和超长发布说明未造成横向溢出。
- 原页面首次检查发出两次请求，调整后打开弹窗仅一次，点击检查更新才带 `force=true`。使用合成响应复测首次检查 503 后重试、未联网时的失败提示、空结果与缓存区分、源码构建限制、选择回退目标、安装和回退仅提交一次、重开后仍提示重启、重启失败可重试。日志作为纯文本显示，非法外链不渲染。涉及写入的请求全部由浏览器模拟拦截。
- [兼容跳转](page-tree.md#兼容跳转)覆盖未登录、普通用户、常规与简易模式管理员。常规管理员用旧书签打开仪表盘弹窗，关闭后刷新不再弹出。普通用户首次浏览器测试缺少仪表盘统计模拟数据，补齐后复测通过。普通用户和简易模式均无更新入口。原个人仪表盘开发模式下的属性警告与上一条记录一致。
- 同一镜像另起禁用外网、临时存储的隔离服务。合成管理员在 1440px 和 390px 打开、手动检查、关闭及访问旧书签成功，系统更新相关请求均为 GET。普通用户在 820px 和 360px 不发出管理系统请求。未实际连接 GitHub、安装、回滚或执行应用内重启，未测实体设备。
- `docker compose build easyapi` 和 `docker compose up -d --no-build --no-deps easyapi` 后运行镜像为 `fec886f93efd`，已比对运行程序。保留 `127.0.0.1:18080`、`easyapi_data` 和 `easyapi_runtime`。无数据库迁移。健康检查和旧地址的 SPA 入口返回 200，未登录的版本和检查更新接口返回 401。`bash scripts/check-ui-scope.sh <EasySub2api 仓库> v0.0.103` 返回 1，31 个缺失文件均在 `171bb0b` 已缺失，本轮新增 0 项。

| 合成数据截图 | 原独立页面 | 当前弹窗 |
| --- | --- | --- |
| 桌面浅色 | [1440px](screenshots/system-updates-before-1440.png) | [1440px](screenshots/system-updates-after-1440.png) |
| 桌面深色 | [1280px](screenshots/system-updates-before-1280.png) | [1280px](screenshots/system-updates-after-1280.png) |
| 手机竖屏 | [390px](screenshots/system-updates-before-390.png) | [390px](screenshots/system-updates-after-390.png) |

另见[平板](screenshots/system-updates-after-820.png)、[手机横屏](screenshots/system-updates-after-568.png)及[手机选择回退版本](screenshots/system-updates-rollback-390.png)。

## 2026-12-23 侧栏构建版本

根据版本徽标示例，在 Logo 后显示 Rust build、本机版本和圆形上箭头，不显示项目名。沿用[系统更新](page-tree.md#系统配置)的入口与权限，绿色箭头只表示入口。版本取自运行中的二进制，是否有新版本由更新页检查。

- 在 `frontend` 运行 `pnpm test:run src/components/layout/__tests__ src/router/__tests__ src/stores/__tests__/app.spec.ts src/utils/__tests__/featureFlags`，13 个文件 135 项通过。并发读取合并、失败可重试，读取本机版本后仍可单独检查更新。`pnpm typecheck`、`pnpm build`、style-audit、icon-audit 和 loading-audit 通过。
- Docker 中执行 `cargo test --locked --test auth_http -- scoped_keys::running_version_requires_admin_and_leaves_the_release_cache_empty scoped_keys::system_reader_sees_cached_release_without_other_administrative_access`，2 项通过。未登录 401、普通用户 403、管理员 200，版本查询不写发布缓存。两处 Rust 文件通过 rustfmt 检查。
- 在 Chrome 中用合成数据验证 Docker 页面，覆盖 320–1440px、手机横竖屏、平板图标栏、中英文、深浅色和菜单悬浮与焦点。标准管理员首次只查询一次本机版本，简易模式隐藏入口。模拟版本接口返回 503 后，桌面键盘和手机点按仍可进入更新页，页面查询成功后恢复版本号。手机初测未启用触摸模拟，启用后复测通过。
- 首测长版本号使侧栏横向溢出 187px。允许换行并截断后，[长版本示例](screenshots/sidebar-version-long.png)无横向溢出。更长的连续字符曾使提示内容达到 752px，允许断行后实测内容与提示框均为 320px。收起后的圆箭头从组件默认的 12px 调整至 18px。普通用户直达更新页被带回仪表盘时，开发环境仍有原仪表盘的 `apiKeys` 和 `selectedApiKeyId` 属性警告。
- 同镜像、禁用外网的临时容器使用合成账号。1440px 和 390px 管理员均显示 `v0.1.0`，点击前只读取 `/api/v1/admin/system/version`，进入更新页才请求 `check-updates`，仅发起 GET。820px 和 360px 普通用户无入口，直达返回个人仪表盘，未请求系统管理接口。未连接外网检查最新版本，未实际升级、回滚或执行应用内重启，未测实体设备。
- `docker compose build easyapi` 和 `docker compose up -d --no-build --no-deps easyapi` 后，镜像为 `82c2a798e112`，运行程序与镜像一致。原端口 18080、数据卷与运行时卷保留，无数据库迁移。健康检查与更新页 HTML 返回 200，未登录查询版本和检查更新均返回 401。`bash scripts/check-ui-scope.sh <EasySub2api 仓库> v0.0.103` 返回 1，31 个缺失文件在 `171bb0b` 已全部缺失，本轮新增 0 项。

| 合成数据截图 | 调整前 | 调整后 |
| --- | --- | --- |
| 浅色桌面 | [1440px](screenshots/sidebar-version-before-1440.png) | [1440px](screenshots/sidebar-version-1440.png) |
| 深色桌面 | [1280px](screenshots/sidebar-version-before-1280.png) | [1280px](screenshots/sidebar-version-1280.png) |
| 平板图标栏 | [820px](screenshots/header-after-admin-rail-820.png) | [820px](screenshots/sidebar-version-820.png) |
| 手机抽屉 | [390px](screenshots/header-after-admin-default-390.png) | [390px](screenshots/sidebar-version-390.png) |

## 2026-12-23 侧栏顶部与菜单切换

按[页面树](page-tree.md#系统配置)将系统更新移到 Logo 后方，腾出项目名称占用的空间。原悬浮底色与切换区底色相同，浅色和深色下难以看清指向的入口。

- 在 `frontend` 执行 `pnpm test:run src/components/layout/__tests__ src/router/__tests__ src/stores/__tests__/app.spec.ts src/utils/__tests__/featureFlags`，13 个文件 133 项通过。`pnpm typecheck`、`pnpm build`、样式、图标与加载检查通过。新增用例覆盖图标顺序、唯一选中项、抽屉关闭、简易模式及普通用户权限。
- Chrome 加载 Docker 资源，覆盖 320–1440px、展开与收起、抽屉、横竖屏、键盘和中英文。鼠标移到另一项时，文字和背景颜色均有变化，已选项保持高亮。Tab 聚焦显示描边。图标提示初测按 ARIA 角色查找失败，改为核对 Liquid 的可见提示内容与链接的无障碍名称后通过。补齐模拟仪表盘统计，复测普通用户直达更新地址返回个人仪表盘。
- 同镜像、禁用外网的临时容器用合成账号复测。管理员在 1440px 和 390px 点击图标进入更新页，只发出版本查询，系统设置不重复选中。普通用户在 820px 和 360px 无图标，无管理系统请求。首次定位仪表盘时同时命中 Logo 和菜单链接，限定导航区后复测通过。未执行升级、回滚或重启，未连接外网验证最新版本，未测实体设备。
- `bash scripts/check-ui-scope.sh <EasySub2api 仓库> v0.0.103` 仍报 31 个缺失文件，均已在 `171bb0b` 中缺失，本轮新增 0 项。本地 `docker compose build easyapi` 后重新创建应用容器，镜像 `35b4ba08dbca`、两处原挂载与端口 18080 已核对。健康检查和更新页 HTML 返回 200，未登录查询版本返回 401。无数据库变更。

| 合成数据截图 | 调整前 | 调整后 |
| --- | --- | --- |
| 浅色 · 悬浮个人中心 | [原布局](screenshots/header-before-admin-hover-1440.png) | [悬浮态](screenshots/header-after-admin-hover-1440.png) |
| 深色 · 悬浮管理后台 | [原布局](screenshots/header-before-admin-other-1280.png) | [悬浮态](screenshots/header-after-admin-other-1280.png) |
| 平板图标栏 | [原布局](screenshots/header-before-admin-rail-820.png) | [更新图标](screenshots/header-after-admin-rail-820.png) |
| 手机抽屉 | [原布局](screenshots/header-before-admin-default-390.png) | [更新图标](screenshots/header-after-admin-default-390.png) |
| 普通用户 | [原布局](screenshots/header-before-user-default-1440.png) | [仅站点标志与收起按钮](screenshots/header-after-user-default-1440.png) |

## 2026-12-23 登录后统一侧栏

原顶部个人菜单在窄屏截断，还与管理员侧栏占用两块导航区域。按[页面功能树](page-tree.md#用户端)合并后，切换菜单应保留当前页面，选择具体链接才触发路由和未保存修改确认。账户操作应在各尺寸均可访问。

| 检查 | 实测结果与复现方式 |
| --- | --- |
| 前端 | 在 `frontend` 运行 `pnpm test:run src/components/layout/__tests__ src/router/__tests__ src/stores/__tests__/app.spec.ts src/utils/__tests__/featureFlags`，13 文件 130 项通过。覆盖个人与管理菜单、权限、历史工单、未读刷新、开关、自定义排序、折叠与引导。初测旧模板字符串和已退役开关断言失败，改为验证 React 交互、当前支付开关与订阅开关已移除。新增整页用例补全模拟站点文档配置后通过。 |
| 样式与构建 | `pnpm typecheck`、`pnpm build`、`node scripts/style-audit.mjs`、`node scripts/icon-audit.mjs`、`node scripts/loading-audit.mjs` 均通过。移除旧导航生成的 43 个样式别名及基线对应项，无新增豁免。 |
| 实际页面 | Chrome 加载本地 Docker 静态资源，合成工单和日志数据。检查 320–1440px、767/768 与 1099/1100 边界、横竖屏、中英文、触控和键盘。抽屉选页、Esc、遮罩关闭和焦点归还通过。已修复窄屏箭头溢出、平板重复引导目标及两个账户菜单之间外观不同步，重测明暗模式、主题色、上传和重置背景通过。 |
| 引导 | 从账户菜单重播引导。初测横屏弹层遮挡链接、切换桌面后仍指向旧节点。调整说明区滚动和链接重新绑定后，在 390×844、740×360、844×390、390×844、1440×900、390×844 间两轮切换，目标均可点击。另在 320×568、568×320、820×920 和 1440×900 点击分组管理，均进入实际分组页并高亮创建入口。 |
| 身份与数据 | 同镜像临时容器使用隔离网络、内存卷和合成账号。管理员在调度策略编辑后切到个人中心，取消离开保留输入，确认放弃后进入密钥页，再切回管理进入操作日志。普通用户直达管理网关转回个人仪表盘，无管理接口请求。工单摘要、个人资料与手机退出验证通过。未使用本机业务账号，未测实体移动设备或 Safari。 |
| 上游范围 | `bash scripts/check-ui-scope.sh <EasySub2api 仓库> v0.0.103` 对照 `895bbb145` 的 98 个视图与 248 个组件，仍报 31 个缺失文件。与 `git ls-tree -r --name-only 171bb0b -- frontend/src` 对照，31 项均在改动前已缺失，本轮新增 0 项。未为通过检查恢复退役功能。 |
| 本地部署 | `docker compose build easyapi` 后执行 `docker compose up -d --no-build --no-deps easyapi`。容器运行镜像 `1c71265e8a18`，进程与镜像二进制一致。127.0.0.1:18080 的 `/health`、操作日志、网关、密钥、个人资料和个人仪表盘 HTML 均为 200。个人和管理工单摘要未登录均为 401。未迁移数据库，保留数据和运行时卷。 |

以下截图使用合成数据。

| 场景 | 调整前 | 调整后 |
| --- | --- | --- |
| 管理员 · 桌面 | [双导航](screenshots/nav-before-admin-1440.png) | [管理后台](screenshots/nav-after-admin-1440.png) |
| 管理员 · 平板 | [原布局](screenshots/nav-before-admin-820.png) | [图标栏](screenshots/nav-after-admin-820.png) |
| 管理员 · 手机 | [原页面](screenshots/nav-before-admin-390.png) · [原菜单](screenshots/nav-before-drawer-admin-390.png) | [标题栏](screenshots/nav-after-admin-390.png) · [侧栏](screenshots/nav-after-drawer-admin-390.png) · [账户菜单](screenshots/nav-account-admin-390.png) |
| 普通用户 · 桌面 | [原顶部菜单](screenshots/nav-before-user-1440.png) | [个人中心](screenshots/nav-after-user-1440.png) |
| 普通用户 · 手机 | [原顶部菜单](screenshots/nav-before-user-390.png) | [标题栏](screenshots/nav-after-user-390.png) · [个人侧栏](screenshots/nav-after-drawer-user-390.png) |

## 2026-12-23 网关管理与导航

**范围与预期**　以 EasySub2api `895bbb145` 相关页面、接口和 Codex Proxy RS `63955e6d` 的调度机制为对照，限普通 OpenAI 分组。验证管理员能从[五个网关入口](page-tree.md#概览网关与账号资源)完成配置、冲突时保留草稿、新请求使用已提交的调度策略。普通用户不得进入，简易模式不得直达分组模型。旧业务下线不清理历史数据，旧收藏按[兼容表](page-tree.md#兼容跳转)跳转。

**后端**　在 Dockerfile 的 Rust 1.91 构建阶段复制测试目录，设置 `RUST_MIN_STACK=33554432`。以下均使用合成数据，模拟上游仅监听回环地址。

| 检查 | 结果与复现依据 |
| --- | --- |
| 调度与协议 | 165 个库测试通过。运行 `cargo test --locked --lib -- gateway_policy:: gateway_rules:: responses_ws:: gateway::count:: gateway::messages:: gateway::images:: image_request::codex`，覆盖策略快照、重新打开、HTTP、WebSocket 和图片处理。 |
| 旧库升级 | `cargo test --locked --test session_upgrade -- gateway_policy_v473` 通过。从 0473 升级后策略为空、修订号 0，旧上游配置和历史开关值不变，再次打开只保留一行。隔离容器另从空库完成安装。 |
| 访问与并发 | [接口用例](../tests/auth_http/gateway_policy.rs)覆盖未登录 401、普通用户 403、无效排班 400、策略与模型并发更新 409、不同规则字段独立提交、恢复到部署默认、旧接口 404 和旧字段 400。 |
| 调度与计费 | `auth_http` 定向运行共 17 项通过。普通组、账号出口、映射后计价、计数不扣费、会话和长历史重试、断线与恢复均核对实际响应和数据库记录。修改亲和策略后，下一次计数从绑定账号的 13 切换为优先账号的 17。重试保持每轮一次扣款。 |
| 离线导入 | `cargo test --locked --features legacy-postgres --test auth_http -- web_search::imported_provider_waits_for_matching_proxy_and_rejects_conflicting_rerun` 通过。未找到对应代理时保留导入依赖，冲突重跑被拒绝。没有启用在线搜索模拟。 |

接口复现命令使用下列过滤项。进程恢复用例会在子进程内再次运行，未重复计数。

```sh
cargo test --locked --test auth_http -- \
  gateway_policy:: group_model_forwarding_create_replace_preserve_or_clear \
  retired_group_policies_are_ignored_on_create_read_and_update \
  codex_adapter_reserves_by_mapped_model gateway_ttft_mode_normalizes \
  fast_policy_settings_preserve stream_timeout_settings_validate \
  image_tool_cooldown_rejects overload_cooldown_settings fallback_cooldown_settings \
  openai_group_messages_dispatch_uses_group_for_selection_and_account_for_egress \
  openai_count_messages_chat_and_responses_share_affinity_and_paid_calls_use_token_cost \
  simple_openai_messages_embeddings_and_search_recovery \
  chat_completions::messages_session_recovers chat_completions::messages_digest_recovers \
  --test-threads=3
```

**前端与导航**　在 `frontend` 内运行 `pnpm typecheck`、`pnpm build`、`node scripts/style-audit.mjs`、`node scripts/icon-audit.mjs`、`node scripts/loading-audit.mjs` 均通过。`pnpm test:run src/views/admin/gateway src/router src/views/admin/__tests__/groupsModelsList src/utils/__tests__/modelForwarding` 通过 9 个文件、78 条用例。新增的调度与请求规则后端文件通过定向 rustfmt 检查，`git diff --check` 无输出。项目仍有 Rust 编译警告。

- 使用 Chromium 在 1440 × 900 和 390 × 844 复测发布版。通过合成接口覆盖管理员编辑、普通用户跳转、简易模式直达、冲突后保留草稿、表单校验、离开确认、失败重试、Fast/Flex、运维监控关闭时显示实时数据。分组行内入口保留选中分组。11 个旧地址全部按表跳转，旧平台参数移除，其他查询条件保留。英文深色在 1440 和 360 宽度检查五页，无横向溢出。
- 另以发布版静态页面连接同镜像的断网临时容器，API 请求通过容器内回环地址交给真实后端。使用临时管理员安装、登录和新建普通组，实测排班与限流保存、刷新、恢复部署配置、模型转发和展示同时保存、请求阈值和上游空闲超时保存并读回。读取流量页和平台设置，未出现浏览器运行错误。合成截图没有使用本地用户、凭据或账务。
- `bash scripts/check-ui-scope.sh <固定上游目录> v0.0.103` **未通过**。扫描 98 个视图、248 个组件，31 个旧入口或组件缺失，涉及订阅、旧渠道、固定 Manifest 账号和推理强度等。逐路径对照 `git ls-tree -r --name-only 171bb0b -- frontend/src`，31 个文件在改动前均已缺失。本次新增缺项为 0。另核对侧栏、路由与开关文件以及实际跳转，不恢复已退役功能。

**初测与复测**　初次扩展协议测试使用已退役的订阅分组、强制 Chat、高级调度权重、旧利润与隐私条件。按当前普通分组重新设置用例，保留合成请求、重放与账务断言，复跑通过。离线导入编译首次缺少旧登录协议和模型广场的键名，按已有约束仅在离线特性中补齐，再测通过。前端初测引用旧充值名称和订阅模式，校正现行路由后通过。浏览器第一次快捷入口检查误选侧栏链接，改按带 `group` 的行内地址定位。冷启动时简易模式曾在用户信息返回前放行模型页，现先等用户刷新完成，新增延迟和失败用例，桌面及手机复测均跳转到仪表盘。

**本地发布**　保留旧镜像 `easyapi-easyapi:before-gateway-admin-65c39f07156f`。在线 SQLite 一致性备份校验为 0473 且 `quick_check=ok`，更新前最后一份位于本机独立 Docker 卷。执行 `docker compose build easyapi` 和 `docker compose up -d --no-build --no-deps easyapi`，Compose 已重建应用容器，运行镜像 `a0c5926fe68f`，进程可执行文件与镜像一致。沿用 `127.0.0.1:18080`、`easyapi_data`、`easyapi_runtime` 和原密钥。只读检查 0474、`quick_check=ok`，策略仍跟随部署，未写入测试设置。

`GET /health` 返回 200。初次用通用请求头访问页面得到 404，按浏览器 `Accept: text/html` 复测新入口和旧链接返回 200。无凭据的策略、规则、排班对象及 Responses、Chat、计数请求返回 401。旧整流、Beta 和搜索模拟接口返回 404。当前实例付费 Messages 与付费文本 WebSocket 保持关闭，`/v1/messages` 为 404。隔离容器启用后，Messages 无凭据返回 401，WebSocket 三个入口分别验证无凭据 401、合成有效 Key 升级 101，空钱包在主入口返回 403。真实外部上游、用户计费、设备证明未测（跳过），避免动用真实账号与额度。回退需先核对备份后的写入，再配套恢复旧镜像、0473 备份与原密钥，见[回退说明](openai-gateway.md#使用与配置)。

**页面对照**　从混合设置中独立调度与请求规则，去掉单一平台的中间选择页。分组模型在专页预览和调整顺序。实时流量独立于历史统计。

| 页面 | 桌面 | 手机 |
| --- | --- | --- |
| 原网关设置与调度策略 | [改前](screenshots/gateway-1440-before.png) · [改后](screenshots/gateway-1440-after.png) | [改前](screenshots/gateway-390-before.png) · [改后](screenshots/gateway-390-after.png) |
| 平台选择与上游配置 | [改前](screenshots/upstream-1440-before.png) · [改后](screenshots/upstream-1440-after.png) | [改前](screenshots/upstream-390-before.png) · [改后](screenshots/upstream-390-after.png) |
| 账号排班 | [桌面](screenshots/gateway-shifts-1440.png) | [手机](screenshots/gateway-shifts-390.png) |
| 模型管理 | [映射](screenshots/gateway-models-1440.png) · [展示](screenshots/gateway-catalog-1440.png) | [映射](screenshots/gateway-models-390.png) · [展示](screenshots/gateway-catalog-390.png) |
| 请求规则 | [桌面](screenshots/gateway-rules-1440.png) | [手机](screenshots/gateway-rules-390.png) |
| 流量监控 | [桌面](screenshots/gateway-traffic-1440.png) | [手机](screenshots/gateway-traffic-390.png) |

## 2026-12-23 Codex 请求适配

**范围与预期**　以 [Codex Proxy RS 固定版本](openai-gateway.md#2026-12-23-codex-请求适配) 为准。验证 OAuth、官方 Responses API Key、Chat、HTTP 桥接与 WebSocket 的出站副本。确认会话和凭据隔离，工具名可还原，未交付终态时不能误报成功，普通输入、缓存和推理用量不重复累计。所有网络测试使用合成账号、本机回环服务或拒绝 CONNECT 的测试代理。

**协议与传输**　移入上游 7 个编码用例，核对字符串、空白、显式 store、系统角色、Lite 历史和未知业务字段。回环服务解压级别 3 的 zstd 报文，返回 created、文本增量和 completed 事件。首次断言把 10 个总输入误当成普通输入，复测确认普通输入 7、缓存输入 3、输出 4、总量 14，其中推理 2 已含在输出中。另测缺失计数、总量冲突、输出上限、工具别名冲突和重复终态。

**对照与复现**　在项目 Dockerfile 的 Rust 1.91 构建阶段额外复制 tests，设置 `RUST_MIN_STACK=33554432`，用 `cargo test --locked --test auth_http -- responses_http:: responses_ws:: responses_account_state:: --test-threads=4` 对比。基线用 Git `171bb0b` 的 responses_ws 网关源码，其他模块保持当前工作区。基线 12 通过、16 失败。修改后增加一条合成代理拒绝测试，13 通过、16 失败，失败名称和断言逐项一致。首轮旧 OAuth 用例提前停在 max_tokens 的小额预留断言，改为按实际出站模型预留后与基线一样停在原管理接口的 404。新用例独立验证三种输出上限和 Chat 的映射模型、费用预留、代理拒绝以及零钱包扣款。

**定向复测**　同一构建环境执行 `cargo test --locked --lib -- responses_ws:: gateway::images:: image_request::codex`，149 项通过。使用 `cargo test --locked --test auth_http --` 加下列名称片段和 `--test-threads=4`，9 项通过。其中 7 项也在上述 29 项对照测试内，两组结果不累加。

| 验证内容 | 用例名称片段 |
| --- | --- |
| 预留、压缩和代理 | `codex_adapter_reserves_by_mapped_model`、`streaming_compaction_uses_responses_and_marks_only_triggered_calls`、`responses_http_uses_the_saved_proxy_after_password_rotation` |
| 过期、拒绝和重新选择 | `responses_oauth_expiry_and_fast_policy_precede_forwarding_and_billing`、`responses_rejections_update_the_account_and_admin_recovery_controls`、`oauth_bridge_reselects_after_expiry_and_applies_policy_before_spending` |
| 收据恢复、图片切换和断流结算 | `ws_receipt_recovery_splits_cache_and_preserves_the_protocol_in_history`、`definitive_image_failover_settles_once_and_ambiguous_success_blocks_replay`、`api_key_image_stream_drains_and_settles_completed_images_once` |

图片流用例首次期望单张 0.25000000，实测 0.20100000。在 `171bb0b` 的图片和 Responses 网关代码上复现。测试数据依赖已退役的 `image_price_2k`，移除该字段后按当前默认 2K 单价 0.134 × 1.5 校验，单张 0.20100000、两张 0.40200000。复测同时验证断流、部分完成和重复请求 409。生产定价逻辑未修改。最后重跑 29 项对照测试，仍为 13 项通过、16 项失败，逐项比对失败用例和源码断言，均与基线一致。失败用例中断后的行为未验证。

**部署复核**　执行 `docker compose build easyapi` 和 `docker compose up -d --no-build --no-deps --force-recreate easyapi`。运行镜像 `65c39f07156f`，容器进程与镜像内程序一致，重启计数 0。保留 `127.0.0.1:18080`、`easyapi_data:/data` 和 `easyapi_runtime:/var/lib/easyapi-runtime`。健康检查 `GET /health` 返回 200 和 `{"status":"ok"}`。无凭据 POST 到 `/v1/responses`、`/v1/responses/compact`、`/responses`、`/backend-api/codex/responses`、`/v1/chat/completions`、`/chat/completions` 和 `/v1/images/generations` 均返回 401。没有数据库迁移，可使用保留镜像 `easyapi-easyapi:before-adapter-efa806b9c74f` 和原挂载回退。

**WebSocket**　当前 Compose 沿用关闭状态，升级请求返回 405。另以同一镜像、禁用外网和两个临时内存挂载启动隔离实例，开启 `EASYAPI_OPENAI_WS_PAID_TEXT=1`。通过安装与管理接口创建合成用户、普通 OpenAI 分组和密钥。绑定分组但余额为零时 `/v1/responses` 返回 403。仅向临时钱包加入测试余额后，`/v1/responses`、`/responses`、`/backend-api/codex/responses` 的无凭据握手均为 401，带有效密钥均为 101。测试仅到握手，隔离实例已清理。真实 OpenAI 端到端调用未测（跳过），避免使用真实账号和产生费用。

## 2026-12-23 请求架构图

核对[请求架构文档](request-architecture.md)与 HTTP Responses 入口、调度引擎、发送适配器及结算代码。预期能追踪正常请求、排队重选、失败终止及重启补结算。使用 Mermaid 11.12.2 在 Chrome 逐一渲染 5 个图块，全部成功，23 个相对链接目标均存在。对话中的时序图在 320 和 736 像素宽度切换 4 个场景，均无横向溢出。仅验证文档与示意图，未发起真实上游请求。

## 2026-12-23 优惠码金额读取

管理员打开 `/admin/promo-codes` 时，列表请求连续返回 503。只读核对发现 6 条优惠码和 6 条使用记录的奖励金额均为整数字符串，原读取逻辑要求固定八位小数。预期能精确读取这些记录，拒绝超出精度的非零尾数，不改写历史数据。

- Docker 构建环境运行 `RUST_MIN_STACK=33554432 cargo test --locked --test auth_http -- promo_validation:: signup_promo`，8 项通过。合成数据覆盖列表、详情、历史使用记录、权限、预检、增删改、兑换写入、并发最后一个名额及写入失败回滚。新增用例验证原值保留、新流水固定八位和超精度拒绝。未使用真实优惠码兑换。
- 本地 Compose 重建应用容器，运行镜像 `efa806b9c74f`，健康检查 200。重新打开管理页后，访问日志显示 `GET /api/v1/admin/promo-codes` 返回 200，耗时 2 ms。内置浏览器未提供页面读取工具，未目视核对表格。
- 沿用原数据卷和运行时卷，无数据库迁移。可用 `easyapi-easyapi:before-promo-353e9d50798c` 重建应用回退，旧版读取整数字符串会再次报错。

## 2026-12-22 工单会话

对照 v0.0.103 的 SupportTicketWorkspace.vue、supportTickets.ts、管理端路由与处理器、support_ticket.go 和本地 support_tickets.rs。旧界面在缺少翻译时直接显示事件名。本次将系统事件和人工对话分开，缩短列表并为窄屏提供独立会话区。

- 运行 pnpm typecheck、Docker Vite 构建、style/icon/loading 审计，均通过。Vitest 的 ticketMessages 和 AdminPageLayout 共 8 项通过，含中英文事件、状态、未知字段、异常载荷和人工消息。
- Chrome 合成数据验证管理员和用户在 1440×900、390×844 下查看工单、切换会话、模拟回复及退款按钮权限。首次检查发现列表行受通用按钮样式挤压，窄屏详情仍显示筛选。修正选择器后重新构建并复查通过。未向真实用户发送消息，未执行真实退款或修改工单状态。
- 本地镜像 353e9d50798c 运行中，健康检查 200。登录后的实际工单详情显示「工单已关闭」，未再出现 TICKET_CLOSED。保留数据卷、运行时卷，无数据库升级。可用 easyapi-easyapi:before-tickets-20c01b6d5805 回退。
- check-ui-scope.sh 对照 v0.0.103 仍报告既有 31 个缺项。本次没有删除页面或组件。

[桌面修改前](screenshots/tickets-1440-before.png) · [桌面修改后](screenshots/tickets-1440-after.png) · [手机修改前](screenshots/tickets-390-before.png) · [手机修改后](screenshots/tickets-390-after.png)

## 2026-12-22 积分变动来源

**本地实库复测。** 上次浏览器使用模拟数据，未覆盖本地短小数。管理员默认查询返回 503，原因是后端要求流水金额和快照固定带 8 位小数，SQL 也只排除了固定格式的零。改用定点金额解析，分页和统计前排除各种零值。Docker 内运行 `cargo test --locked --test auth_http -- point_changes:: mixed_history::`，9 项通过，覆盖短小数、零值、分页、快照和超精度拒绝。重建后运行镜像 `20c01b6d5805`，健康检查 200，原登录页面点击搜索后正常展示第 1 至 20 条，加载失败提示消失。未改写流水或余额，无数据库迁移。回退镜像 `easyapi-easyapi:before-point-fix-b41555537164` 会恢复原格式限制。

对照 v0.0.103 的 PointChangesView.vue、pointChanges.ts、admin.go 和 point_changes.go 及其测试。原来源栏只能识别充值和赠送，现将业务来源与积分类型分开查询，保留原来的用户定位、时间和增减筛选。

| 检查 | 预期与实际 |
| --- | --- |
| Docker Rust，`cargo test --locked --test auth_http point_changes::` | 2 项通过。未登录和普通用户分别返回 401、403。合成订阅来源拆成 2 条，叠加赠送与扣除条件后为 1 条。未知来源查询为 0，分页保留正确总数。 |
| 前端 | 首次类型检查发现当前 TS 目标不支持 Object.hasOwn，改用 Map 后 pnpm typecheck 通过。Docker Vite 构建、style/icon/loading 审计、AdminPageLayout 的 2 项 Vitest 测试通过。 |
| Chrome 合成数据，1440×900 及 390×844 | 管理员查看同订单的充值与赠送、筛选 API 调用、重置恢复全部记录均通过。普通用户直达跳转仪表盘。浏览器使用模拟 API，未查询真实用户流水。 |
| 本地 Docker | 重建后运行镜像 b41555537164，原 easyapi_data 和 easyapi_runtime 保留。健康检查与 HTML 页面均返回 200，未登录访问来源查询返回 401。 |
| bash scripts/check-ui-scope.sh 上游目录 v0.0.103 | 未通过，仍有上次记录的 31 个缺项，本次未移除页面或组件。 |

[桌面修改前](screenshots/points-1440-before.png) · [桌面修改后](screenshots/points-1440-after.png) · [手机修改前](screenshots/points-390-before.png) · [手机修改后](screenshots/points-390-after.png)

无需数据库升级。回退可用提交 171bb0b 重新构建应用并沿用原卷。

## 2026-12-21 分组颜色与策略精简

为便于查看颜色并按维护者要求移除四项分组设置，调整列表、表单、管理 API 及网关。对照 v0.0.103（895bbb145）的 GroupsView.vue、groups.ts、admin.go、group_handler.go 及对应测试。页面、路由、角色权限与分组模型展示入口保留。

| 模块与复现方式 | 预期与实际 | 状态 |
| --- | --- | --- |
| 前端 TypeScript、Vite、style/icon/loading 审计、Vitest 分组套件 | 删除未使用的 ctx 参数，将旧 Vue 模板测试更新为 React 源码检查。复测类型、构建、审计及 21 个用例通过 | 通过 |
| Chrome 合成用户，1440×900 和 390×844，拦截 API | 名称后显示颜色，编辑及创建均无四个字段，提交载荷不含旧键，普通用户直达跳转仪表盘。未操作真实业务数据 | 通过 |
| Docker Rust，RUST_MIN_STACK=33554432，cargo test --locked --test auth_http，分组、复制、调度及旧策略用例 | 本机 OpenSSL 构建失败，改在 Linux 容器执行。修正旧字段预期、订阅样本、未删除账号绑定数及固定账号调用次数后，16 个用例通过。另测 admin_groups::operator_group_catalog，按现有 DTO 更新字段集合并增加颜色断言后通过 | 通过 |
| chat_completions::retired_group_effort_rules_neither_reject_nor_rewrite_requests | 含旧拒绝或降档及映射规则的分组请求 high，模拟上游收到 high。包含在上述 16 项内 | 通过 |
| chat_completions::openai_group_messages_dispatch_uses_group_for_selection_and_account_for_egress | 模拟 Responses 上游预期 gpt-4.1-mini，实际收到 gpt-4.1，断言失败使网关返回 502。未改模型路由，需单独排查 | 失败 |
| bash scripts/check-ui-scope.sh 上游目录 v0.0.103 | 报告 31 个缺项，含此次移除的 CodexManifestAccountsField 和 ReasoningEffortPolicyFields，另 29 项不在此次修改范围 | 失败 |
| 本地 Compose 重建 | 镜像 d565bad4e2f8，进程与镜像二进制一致，保留两卷及环境。健康检查和分组 HTML 均 200，匿名管理接口 401 | 通过 |

截图使用合成数据。桌面列表[改前](screenshots/group-color-1440-before.png)／[改后](screenshots/group-color-1440-after.png)，编辑[改前](screenshots/group-edit-1440-before.png)／[改后](screenshots/group-edit-1440-after.png)。移动列表[改前](screenshots/group-color-390-before.png)／[改后](screenshots/group-color-390-after.png)，编辑[改前](screenshots/group-edit-390-before.png)／[改后](screenshots/group-edit-390-after.png)。

本轮未升级数据库。可用本地镜像 `easyapi-easyapi:before-groups-bc0e8dafe9a5` 和原卷重建。旧版可重新启用未编辑分组的历史规则，已经编辑清理的字段需要按原设置重配。

## 2026-12-21 本地 Docker 重新编译与启动验证

首次构建命中缓存，随后通过临时 Compose 覆盖重新执行两端编译，保留依赖缓存。未改仓库构建配置。

| 模块与复现条件 | 预期 | 实际 | 状态 |
| --- | --- | --- | --- |
| Compose 配置，比较 `config --hash easyapi` 与原容器标签 | 配置一致 | 一致，原端口 127.0.0.1:18080 | 通过 |
| 前端，镜像内执行 Vite 构建 | 成功生成入口 | 构建成功，index.html 校验值与原版一致 | 通过 |
| Rust，镜像内执行 Cargo release 构建 | 编译成功 | 628 条警告，二进制与原版一致 | 通过 |
| 应用，`docker compose up -d --no-build --no-deps --force-recreate easyapi` | 使用新镜像并沿用配置和卷 | 运行镜像 `bc0e8dafe9a5`，环境变量和 easyapi_data、easyapi_runtime 均保留 | 通过 |
| 启动后 GET /health、/、/admin/users、/api/v1/admin/users | 健康、页面可访问、匿名管理请求被拒绝 | 启动瞬间空响应，重试健康 200。管理页默认 curl 请求 404，按 src/web.rs 指定 `Accept: text/html` 后首页及管理页均 200，匿名接口 401 | 通过 |

无数据库升级。可用本地同内容镜像 `easyapi-easyapi:rollback-bee637181944` 和原卷重建。

## 2026-12-21 管理端布局与控件统一

范围：35 个管理端页面路由（31 个直接使用共享布局，3 个返利入口和 1 个工单入口通过共享组件接入），不计 17 个重定向。布局覆盖 35/35，余 0（100.0%）；运维主表迁移 5/5，余 0（100.0%）。本次未变更接口、路由或数据库。因旧版样式叠加导致搜索图标遮字、操作列遮住日期，改用共享工具栏并调整密集表格宽度。

| 模块与复现条件 | 预期 | 实际 | 状态 |
| --- | --- | --- | --- |
| 前端构建与样式，前端目录执行本地 `tsc --noEmit`、`vite build`、`node scripts/{style,icon,loading}-audit.mjs`（分别执行） | 无类型错误，构建和审计通过 | 5/5，余 0（100.0%）；样式审计保留 5664 个历史类 | 通过 |
| Vitest 定向：AdminPageLayout、TablePageLayout、AdminPageTitles、docUrlSanitization、Select、D3LineChart | 行顺序、表单提交、滚动、全屏标题、下拉事件与键盘交互、色差及图表读数符合预期 | 85/85，余 0（100.0%） | 通过 |
| 全量 `vitest run`，按套件和用例名对比改前清单 | 不引入新失败，并记录未通过项 | 911/949，余 38（96.0%），相比原 39 个失败用例无新增；另有 ChannelsView.webSearchEmulation 套件无法收集，未算入 949 | 全量未通过 |
| Chrome 首轮，合成管理员 35 路由及普通用户仪表盘，1440×960、390×844，亮暗各一轮 | 不白屏、不意外跳转、主页面不横溢、搜索图标不遮字、无脚本报错 | 140/144，余 4（97.2%）；账号列表编辑弹窗首次监听解构空旧值报错 | 失败 |
| 上项复测，首次监听兼容无旧值；再用 Docker 产物重复相同矩阵 | 账号列表 4 种组合不报错，其他页面无回退 | 本地构建及 Docker 产物分别 144/144，去重计 144/144，余 0（100.0%）。浏览器拦截业务接口，未配置的次要请求返回空结果；不代表真实业务验收 | 通过 |
| 本机 Compose 重建，核对挂载、`/health`、管理页 HTML、匿名管理 API | 两卷保持、健康、HTML 200、匿名请求 401 | 镜像 `3886b4565cd6`；保留 `easyapi_data`、`easyapi_runtime`，4/4，余 0（100.0%） | 通过 |
| 固定上游结构对照 | `check-ui-scope.sh` 使用 v0.0.103 对应 Git 对象 | 本机未找到含该提交的上游仓库，0/1，余 1（0.0%） | 未测 |

截图（合成数据）：用户列表 [改前](screenshots/admin-layout-users-390-light-before.png) / [改后](screenshots/admin-layout-users-390-light-after.png)；账号监控 [改前](screenshots/admin-layout-accounts-monitor-1440-light-before.png) / [改后](screenshots/admin-layout-accounts-monitor-1440-light-after.png)；深色仪表盘 [改前](screenshots/admin-layout-dashboard-1440-dark-before.png) / [改后](screenshots/admin-layout-dashboard-1440-dark-after.png)。

本地 pnpm 11 与原锁配置不兼容，开发检查通过不写锁文件的依赖安装运行；Docker 按仓库 pnpm 10.24.0 冻结锁构建。新旧后端二进制校验值相同。回退可使用原镜像 `217d95e779cf` 和原挂载重建应用，无需库迁移。下一轮补固定上游对照、真实角色与写入操作回归，单独处理遗留测试。项目交付 5/8，余 3（62.5%）；后端 HTTP 注册 645/645，余 0（100.0%）；全量 Docker 验收 1/2，余 1（50.0%）。后端兼容、全量功能回归和最终测试报告仍待完成。

## 2026-12-20 OpenAI 网关执行架构移植

基线为 Codex Proxy RS `63955e6`。核对兼容接口、移植核心、接入 OpenAI、构建核验和本地部署完成 5/5，余 0（100.0%）。单元检查通过 5/5，余 0（100.0%）。隔离 Docker 定向检查首批 16/16，追加并发重复请求与单槽排队两项后 18/18，余 0（100.0%）。项目交付 5/8，余 3（62.5%）。HTTP 注册 645/645，余 0（100.0%）。全量 Docker 验收 1/2，余 1（50.0%）。仍需后端兼容、功能回归和最终报告。

首轮构建发现图片错误分类仍使用旧方法、选号观察时存在借用冲突。修正后 Docker 构建成功。新增路由快照与额度同分处理后再次构建，最终镜像 `fdf54901de2d`。核心库通过 `cargo fmt --check -p gateway-core`、`cargo check --locked --offline -p gateway-core` 和 `cargo test -p gateway-core --locked --offline`。单元检查分别覆盖跨午夜排班、会话亲和、优先级与近优候选、超长等待建议、单账号及全局重试次数，预期与实际一致。

下表各行均使用独立数据卷和合成身份。A 为 `node scripts/check-openai-failover.cjs easyapi-easyapi:latest`，B 为 `node scripts/check-openai-live-admission.cjs easyapi-easyapi:latest`。C 至 E 复用 A 的建站、账号和请求方法，运行时替换回环响应，未向仓库加入临时脚本。

| 模块与复现条件 | 预期 | 实际 | 状态 |
| --- | --- | --- | --- |
| A Responses 529，建议 5 秒 | 503，保留 5 秒 | 503，5 秒 | 通过 |
| A Responses 529，建议 90 秒 | 503，限制到 20 秒 | 503，20 秒 | 通过 |
| A Responses 529，无效建议 | 503，去掉建议 | 503，无建议 | 通过 |
| A Responses 529，建议 604801 秒 | 503，去掉建议 | 503，无建议 | 通过 |
| A Messages 计数，开启隐私要求 | 拦截无标记账号，合格账号免费计数 | 503 后切换到合格池，返回 17，用量 0 | 通过 |
| A 付费 Responses 重复幂等键 | 收费一次，重放冲突 | 200、409，用量 1，费用 0.0000072 | 通过 |
| A Chat 视觉输入，禁用生成 | 返回描述，重复请求拒绝，按文本计费 | 返回描述，409，费用 0.0000072 | 通过 |
| B Live 分组禁用 | 建会与控制均被拒绝 | 两种请求均被拒绝 | 通过 |
| B Live /v1/live | JSON 与 multipart 准入一致 | 一致 | 通过 |
| B Live 直接建会路径 | 两种内容类型准入一致 | 一致 | 通过 |
| B Live 缺失通话 | 拒绝控制连接 | 拒绝 | 通过 |
| B Live 拒绝后查询 | 用量、钱包与额度无扣费 | 均无扣费 | 通过 |
| C 两个账号，首个返回 429 model_rate_limit_exceeded，模拟端拒绝相同身份 | 换号成功，原幂等键仅结算一次 | 200、重放 409，用量 1 | 通过 |
| C SSE 返回 response.completed | 收到终态，新增一条用量 | 收到终态，累计 2 条 | 通过 |
| D 启用 WS 付费文本和账号 WS v2，模拟端返回 delta 与 completed | 一轮计费成功 | 收到终态，用量 1 | 通过 |
| D 图片生成，开启分组权限，1024×1024 合成响应 | 返回一张图片，新增一条用量 | 200，一张，累计 2 条 | 通过 |
| E 同一幂等键并发提交两次 | 一次成功一次冲突 | 200、409，用量 1 | 通过 |
| E 单账号并发上限 1，模拟端延迟 160ms，同时提交五个不同幂等键 | 全部完成并分别结算 | 5 个 200，累计 6 条 | 通过 |

本地 Compose 重建后核对镜像 ID、端口及两个挂载，`/health` 返回 200，未带凭据的 `POST /v1/responses` 返回 401。部署开关沿用原值，付费 Messages、WS 预热及付费 WS 文本均为 0。真实上游 OAuth、设备证明及完整 Live 通话未测（跳过），本轮采用回环服务，未使用真实凭据。下轮外部联测覆盖真实授权和 Live 终态结算。数据库无需升级，回退镜像为 `ae32d1f247e6`。

## 2026-12-20 渠道定价与用户订阅移除

定向检查 5 项完成 4 项，余 1 项（80.0%）。以下记录截至维护者要求停止测试时，后续设置导航改动按要求跳过测试。

| 场景 | 预期与实际 | 状态 |
| --- | --- | --- |
| 编译及路由 | cargo fmt 通过，首次 tsc 报 3 项未使用声明，清理后 tsc 通过。feature-access 和 client 通过 38/38，余 0（100.0%） | 通过 |
| 已移除入口 | 隔离容器 fbc473288d15，渠道、套餐、订阅读写返回预期 404，订阅组创建及订阅码生成返回 400 | 通过 |
| 积分和分组 | 标准组和余额兑换码创建成功，管理员查询 gpt-4o 目录价格命中，普通用户返回 403 | 通过 |
| 页面 | 1366 和 390 宽，管理员分组页和用户密钥页无退役导航和轮询，直接访问旧页显示 404。固定版范围脚本缺失 0，路由、侧栏、开关差异提示退出 1 | 通过 |
| 旧库回退 | 预期保留渠道与订阅历史并拒绝旧分组 Key，原本地镜像 5aa24ba4a58c 已不可用，待具备旧版本后复查 | 未测 |

项目交付 5/8，余后端兼容、功能回归、最终报告 3 项（62.5%）。Rust HTTP 历史注册 645/645，余 0（100.0%）。Docker 全量验收 1/2，余功能回归 1 项（50.0%）。

## 2026-12-20 取消部署与运营合规确认

本轮定位、前后端修改、重建、权限和浏览器验证完成 5/5（100.0%，余 0）。Docker 最终镜像 `5aa24ba4a58c`，沿用原数据和运行时卷，健康检查正常。

| 模块与场景 | 预期与复现 | 实际结果 | 状态 |
| --- | --- | --- | --- |
| 登录与控制台 | 未提交确认的管理员刷新 /dashboard，再从侧栏进入 /admin/dashboard | 原先出现阻塞弹窗，修复后桌面直接进入，390 × 844 刷新可见管理控制台 | 通过 |
| 管理 API | 登录后读取合规状态、用户、设置和订单 | required 为 false，未写入回执，三项管理接口均为 200，匿名读取用户为 401 | 通过 |
| 客户端与路由 | Vitest 运行 client.spec.ts 和 feature-access.spec.ts | 首轮 36/37（97.3%，余 1），风控测试预期已退出范围的设置路径 | 失败 |
| 前端复测 | 按当前路由核对已关闭功能的跳转 | 37/37（100.0%，余 0） | 通过 |
| 权限与限流 | node scripts/check-admin-payment-rate.cjs easyapi-easyapi:latest | 初测公告路径返回 404。改用用户列表复测，匿名 401、普通用户及受限 Key 403、超限 429，支付权限独立，3/3（100.0%，余 0） | 通过 |
| Rust 管理接口 | cargo test --locked --test auth_http，按改动模块过滤 | 首轮 120/128（93.8%，余 8），角色撤销使旧会话失效，订单测试缺安装状态。首次复测 126/128（98.4%，余 2），原生安装影响转发设置，后台模式限制普通用户 | 失败 |
| Rust 复测 | 角色撤销验证 401，使用相应安装数据，写入站点名称验证权限 | 128/128（100.0%，余 0），包含历史回执、管理员读写和角色撤销 | 通过 |

固定上游 v0.0.103 的 check-ui-scope.sh 检查 98 个视图和 248 个组件，缺失 0，路由、侧栏、开关存在差异，退出码 1。本次路由仅取消确认状态预取。普通用户按接口验证，普通用户浏览器操作留待全量回归。项目交付 5/8（62.5%，余 3），Rust HTTP 注册历史基线 645/645（100.0%，余 0），Docker 全量验收 1/2（50.0%，余 1）。剩余后端兼容、功能回归和最终测试报告。[范围与回退](rewrite-plan.md#2026-12-20-取消部署与运营合规确认)

## 2026-12-20 安装页白屏复测与管理员自动安装

上轮 HTTP 冒烟仅验证资源可下载。浏览器实际打开 `/setup` 时白屏，控制台报 `Cannot access 'Yl' before initialization`。本轮原有定位、重建、桌面与手机交互 4 项，按维护者要求新增环境变量安装、登录、重启 3 项，复测后完成 7/7，余 0（100.0%）。

| 模块与场景 | 预期 | 实际结果与复现依据 | 状态 |
| --- | --- | --- | --- |
| 安装 · 首次浏览器检查 | 显示管理员表单 | 镜像 `0638ac1b7074` 的 `vendor-misc` 和 `vendor-react` 相互导入，React 初始化前被读取 | 失败 |
| 构建 · 白屏复测 | 消除上述循环引用，重建镜像 | 修改 Vite 分包，执行 `docker compose up -d --build`，镜像 `0d76759fc107` 恢复表单 | 通过 |
| 安装 · 桌面 | 填写一致的密码后可继续 | 通过“下一步”看到 SQLite 和测试邮箱 | 通过 |
| 安装 · 手机 | 390 × 844 可操作 | 通过“下一步”进入准备安装页 | 通过 |
| 部署 · 配置管理员 | 启用自动安装后创建初始管理员 | 最终镜像 `52429c99a168` 的 `/setup/status` 返回 completed。隔离空卷默认进入向导，启用自动安装且缺少密码时拒绝启动 | 通过 |
| 认证 · 登录 | 登录后具备管理员身份 | `POST /api/v1/auth/login` 返回 200，`GET /api/v1/auth/me` 确认邮箱和 admin 角色，注销成功 | 通过 |
| 部署 · 重启 | 保留账号并关闭安装入口 | `docker compose restart easyapi` 后健康检查、登录、身份及注销复测通过，重复安装返回 403，原浏览器从安装页跳转至登录页 | 通过 |

安装前原浏览器曾请求未开放的业务接口，令牌刷新返回 404。安装后登录页未再出现该错误。未测试登录后管理页面。固定上游 v0.0.103 的 `check-ui-scope.sh` 核对 98 个页面和 248 个组件，缺失 0，因已有路由、侧栏、功能开关差异返回 1。后续功能回归继续核对权限与菜单。数据库沿用现有版本，回退构建时保留原卷和密钥。

按[交付计划](rewrite-plan.md#项目交付进度)，项目交付 5/8（62.5%，余 3），Rust HTTP 注册历史基线 645/645（100.0%，余 0），Docker 全量验收 1/2（50.0%，余 1）。剩余后端兼容、功能回归及最终测试报告。

## 2026-12-20 Windows 本地 Docker 启动

本轮覆盖镜像构建、容器启动和 HTTP 冒烟，完成 3/3，余 0（100.0%）。

| 模块与场景 | 预期 | 实际结果与复现依据 | 状态 |
| --- | --- | --- | --- |
| 部署 · 从源码构建 | Compose 生成应用镜像 | `docker compose up -d --build` 成功生成 `easyapi-easyapi:latest` | 通过 |
| 部署 · Linux 容器入口 | Windows 检出后可启动，挂载数据卷与运行时卷 | 首次启动退出 255。镜像内 `#!/bin/sh` 行尾为 `0d 0a` | 失败 |
| 部署 · 入口复测 | 固定入口脚本为 LF 后重建可启动 | 重跑 `docker compose up -d --build`，`docker inspect` 确认运行新镜像，挂载 `easyapi_data` 和 `easyapi_runtime`，监听 `127.0.0.1:18080` | 通过 |
| 安装 · HTTP 冒烟 | 健康检查正常，首次安装入口和前端资源可访问 | `/health` 返回 `200` 和 `status: ok`，`/setup/status` 返回 `needs_setup: true`，带 `Accept: text/html` 请求 `/setup` 和随后请求入口脚本均返回 `200` | 通过 |

安装向导提交和完整业务流程留待功能回归。项目交付 5/8，余 3（62.5%），Rust HTTP 注册历史基线 645/645，余 0（100.0%），Docker 全量验收 1/2，余 1（50.0%）。剩余交付为后端兼容、功能回归和最终测试报告。[交付计划](rewrite-plan.md#项目交付进度)

## 2026-12-17 React 前端切换

本轮为编译及静态核查。生产构建和新 React 规格的单独 TypeScript 编译均通过，完成 2/2，余 0（100.0%）。生产构建执行 `pnpm build`，仍提示部分资源分块超过 500 kB。静态对照 368/368 个组件路径，余 0（100.0%），未发现活动代码、依赖或锁文件引用旧框架。

| 模块 | 预期及静态依据 | 实际状态 |
| --- | --- | --- |
| 路由与登录 | 未登录访问受限路径先转登录，验证成功后携带查询参数回跳。检查 navigation.tsx 和 LoginView.tsx | 未测（跳过） |
| Liquid 控件 | 切换开关向父组件传递一次新值。检查 Toggle.tsx | 未测（跳过） |
| 搜索 | 卸载时清除延迟查询。检查 SearchInput.tsx | 未测（跳过） |

按维护者要求跳过本地行为测试和 Docker 验收。[新增规格](../frontend/src/__tests__/react.spec.tsx) 执行通过 0/3，待验证 3（0.0%）。未采集浏览器截图。184 份原框架专用测试已[归档](../frontend/legacy-specs/README.md)，尚未完成对应的 React 回归覆盖。后续重点验证管理员与普通用户权限、双因素登录、动态表格、弹窗、移动端、账号操作及积分账务显示。历史验收数据未变化。


## 2026-12-17 OpenAI 网关与业务范围调整

[全流程源码推演明细](openai-gateway.md)覆盖鉴权、调度、续接、重试、并发、计量、恢复和管理，完成 18/18，余 0（100.0%）。按维护者要求不执行本地行为测试和 Docker 验收，18 项运行验证通过 0，待 18（0.0%），独立于历史统计。未接触实际数据库和上游，未重建镜像或部署。全目标编译首次发现图像分支共享函数可见性错误，修正后复查通过。静态检查 3/3，余 0（100.0%），包括 Rust 的 `cargo check --offline --locked --all-targets`、`cargo fmt --all -- --check` 和前端 `vue-tsc --noEmit`。Rust 仍有未使用代码等警告。新增 5 个单元用例只编译，未执行。实际并发扣款、历史充值订单、取消与断流、WS 续接、Live 和重启恢复仍待运行验证。

**2026-12-17 交付摘要**　Docker 26 的 `gpt-6.2-sol`、`low` 真实订阅[个人 Key 文本与单笔结算](#docker-26-真实个人-key-计费复测) 5/5、[管理员连接](#docker-26-真实订阅连接测试) 1/1、[Rust HTTP 第 85 轮](#docker-26-真实订阅连接测试) 774/774、[非 HTTP 第 86、87 轮](#rust-第-87-轮及迁移复测) 879/879、[Docker 27 整合和操作](#2026-12-17-openai-连接弹窗与-docker-27-至-29) 28/28 和 13/13、Docker 29 弹窗 7/7、[迁移](migration-report.md) 3/3，均余 0（100.0%）。项目 5/8，余 3（62.5%）。Docker 全量 1/2，余 1（50.0%）。[本轮分项记录](#docker-26-整合与回归)。Live 成功链路尚未接入，未切换生产流量。

## 2026-12-04 模型广场设置

改版前，两个可编辑字段与六个系统设置入口共用布局，通用表单初始化还会读取支付渠道、限流和探测配置。独立页面按访问权限、价格说明和保存操作排列。测试使用隔离的 Docker 数据卷和合成账号。

| 模块与计划 | 实际结果 | 状态 |
| --- | --- | --- |
| 设置入口与结构 | 旧链接进入同一路径，只有一个主标题。广场关闭时可见真实状态，初次加载保存按钮禁用，页面无横向溢出。请求记录中没有原表单的四类限流和探测请求 | 桌面、手机通过 |
| Markdown 编辑和保存 | 预览显示标题，返回编辑保留原文。模拟保存返回 503 后保留草稿，重试只提交说明字段，刷新后能恢复内容 | 桌面、手机通过 |
| 登录要求与用户侧效果 | 修改开关只提交登录字段，已开放的广场要求登录后匿名 API 返回 401，普通用户登录可读到已保存说明，直达管理设置返回仪表盘 | 桌面、手机通过 |

本轮 1280 px 和 390 px 各 3 项，共 6 项，通过 6，待完成 0，完成率 100.0%。Vue 类型检查和镜像构建通过。范围检查找齐固定上游 98 个视图与 247 个组件，脚本提示本轮路由组件替换和此前侧栏差异。数据库沿用现有版本。回退镜像为 `easyapi-local-launch-easyapi:before-plaza-settings`。

[浏览器复测脚本](../scripts/check-plaza-settings.cjs) · [桌面改前](evidence/plaza-settings/before-1280.png) · [桌面改后](evidence/plaza-settings/after-1280.png) · [手机改前](evidence/plaza-settings/before-390.png) · [手机改后](evidence/plaza-settings/after-390.png)

## 2026-12-04 全页布局结构重优化

使用隔离 Docker 镜像 `easyapi-local-launch-easyapi:page-layout-redesign`（保留回退镜像标签 `easyapi-local-launch-easyapi:before-page-layout-redesign`）与合成账号，重构全站 81 个路由对应页面的底层样式层叠与布局结构：将 `_reset.scss` 纳入 `@layer base` 并补齐 `--ui-*` 渐变变量、修正 `_interaction.scss` 全局输入框边框与 `_components.scss` 主按钮前景色、为 `AppLayout` 增加统一 `.page-head` 与 `#header-actions` 操作区、为 `DataTable` 空态提供粘性居中容器，并将公开/认证/用户/管理端表格/运维/设置页面统一为「页头操作区 → `.toolbar-surface` 筛选区 → 实底表格/正文卡 → 分页/底部操作区」层次，移除系统设置页遮挡表单的悬浮保存栏。

| 本轮计划及预期 | 实际结果 | 状态 |
| --- | --- | --- |
| 全站 81 个路由在 1280 px 与 390 px 直接渲染，无文档级横向溢出或运行错误 | `scripts/check-page-layouts.cjs` 实测 `{ rendered: 162 }`，两种视口均零溢出、零脚本异常 | 通过 162，待完成 0 |
| 六个系统设置分区、支付草稿、运维采集校验与保存、策略分类、监控展开与普通用户 403 权限限制 | `scripts/check-settings-layout.cjs` 1280 px 与 390 px 各 3 项及普通用户权限 1 项全部通过 | 通过 7，待完成 0 |
| 前端类型检查、生产构建与核心布局/表格/标题单测（含修复既有 `UserLevelsView` 标题断言） | `pnpm typecheck`、`vite build` 通过；6 个测试文件（`AppSidebar`、`TablePageLayout`、`DataTable`、`AdminPageTitles` 等）50/50 通过 | 通过 50，待完成 0 |
| 上游页面结构完整度核查 | `bash scripts/check-ui-scope.sh ../EasySub2api` 核对 98 个视图、247 个组件，缺失 0 个；仅提示历史 `AppSidebar.vue` 适配差异 | 结构差异已复核 |
| 浅色 / 深色 / 手机端可视化截图巡检（含首轮 5 项样式缺陷修复与二轮手机端按钮换行复测） | 58 张截图全部零溢出、零报错；首轮发现的主按钮蓝底蓝字、工具栏纵排拉高、浅色输入框无边框、设置保存栏遮挡、手机端按钮挤压均已修复并通过复测 | 复测通过 58，待完成 0 |

前后对比截图见 `docs/evidence/page-layout-redesign/`：
[首页改前](evidence/page-layout-redesign/before-home-light-1280.png) / [改后](evidence/page-layout-redesign/after-home-light-1280.png) ·
[模型广场改前](evidence/page-layout-redesign/before-model-plaza-light-1280.png) / [改后](evidence/page-layout-redesign/after-model-plaza-light-1280.png) ·
[暗色登录改前](evidence/page-layout-redesign/before-login-dark-1280.png) / [改后](evidence/page-layout-redesign/after-login-dark-1280.png) ·
[个人 Key 桌面改前](evidence/page-layout-redesign/before-user-keys-light-1280.png) / [改后](evidence/page-layout-redesign/after-user-keys-light-1280.png) ·
[个人资料改前](evidence/page-layout-redesign/before-user-profile-light-1280.png) / [改后](evidence/page-layout-redesign/after-user-profile-light-1280.png) ·
[充值页改前](evidence/page-layout-redesign/before-user-purchase-light-1280.png) / [改后](evidence/page-layout-redesign/after-user-purchase-light-1280.png) ·
[账号管理改前](evidence/page-layout-redesign/before-admin-accounts-light-1280.png) / [改后](evidence/page-layout-redesign/after-admin-accounts-light-1280.png) ·
[用户管理桌面改前](evidence/page-layout-redesign/before-admin-users-light-1280.png) / [改后](evidence/page-layout-redesign/after-admin-users-light-1280.png) ·
[用户管理手机改前](evidence/page-layout-redesign/before-admin-users-light-390.png) / [改后](evidence/page-layout-redesign/after-admin-users-light-390.png) ·
[代理管理改前](evidence/page-layout-redesign/before-admin-proxies-light-1280.png) / [改后](evidence/page-layout-redesign/after-admin-proxies-light-1280.png) ·
[运维监控改前](evidence/page-layout-redesign/before-admin-ops-light-1280.png) / [改后](evidence/page-layout-redesign/after-admin-ops-light-1280.png) ·
[平台设置改前](evidence/page-layout-redesign/before-admin-settings-platform-light-1280.png) / [改后](evidence/page-layout-redesign/after-admin-settings-platform-light-1280.png)。

统计汇总：本轮验收场景共 277 项（162 路由视口 + 7 设置/权限 + 50 单元测试 + 58 视觉巡检），已完成 277 项，未完成 0 项，完成率 100.0%。项目交付共 8 项，已完成 3 项，未完成 5 项，完成率 37.5%；已登记范围内 Rust HTTP 路径共 731 项，完成匹配 731 项，未完成 0 项，完成率 100.0%；正式 Docker 功能回归与迁移恢复共 2 项，已完成 0 项，未完成 2 项，完成率 0.0%。本次仅改动前端样式与布局模板，无数据库结构变更或后端逻辑改动；未重跑全量历史 Vitest（含既有 jsdom `PointerEvent` 与历史用例差异），本地运行容器未主动重启，可直接切换至 `easyapi-local-launch-easyapi:page-layout-redesign` 或回退 `easyapi-local-launch-easyapi:before-page-layout-redesign`。下一轮继续按模块执行正式 Docker 功能回归与旧库迁移恢复验收。

## 2026-12-04 工单页面改版

使用隔离 Docker 数据卷和合成账号。首测分别在 1280 px 与 390 px 运行以下三项场景，6 项均通过。截图复核发现英文单数文案异常，修正后按相同场景复测。

| 模块与场景 | 预期与实际结果 | 状态 |
| --- | --- | --- |
| 工单管理 · 查看与回复 | 以普通用户 API 新建账号工单，管理员从列表打开对应标题，发送回复后消息出现在时间线 | 两种宽度通过 |
| 个人工单 · 读取消息 | 切换到普通用户，从自己的工单列表进入详情，读到管理员刚发送的内容 | 两种宽度通过 |
| 工单管理 · 筛选与返回 | 输入无匹配搜索词，空状态允许清除筛选；清除后恢复工单。手机从详情返回列表；两个视口均无文档级横向溢出 | 两种宽度通过 |

前后截图见[原桌面布局](evidence/ticket-design/before-detail-1280.png)、[新桌面布局](evidence/ticket-design/after-detail-1280.png)与[新手机布局](evidence/ticket-design/after-detail-390.png)。固定上游检查覆盖 98 个视图和 247 个组件，缺失 0 个。脚本仍提示上轮侧栏按钮替换差异。后续功能验收需覆盖退款审批、退款重试及完整状态流转。本次只更新前端资源，版本回退镜像为 `easyapi-local-launch-easyapi:before-ticket-design`。

## 2026-12-04 共享布局与 Liquid 组件

隔离容器使用合成管理员、普通用户和空库安装环境。页面测试按路由和视口计数，覆盖入口首屏、页面级横向溢出和浏览器运行错误。支付页和 OAuth 回调覆盖本地可显示的状态。真实支付和外部授权成功状态仍待联测。

| 本轮计划及预期 | 实际结果 | 状态 |
| --- | --- | --- |
| 81 个入口在 1280 px、390 px 显示 | 首轮有 6 次前置条件跳转。使用空库安装及登录支付用户后，162 个入口与视口组合均直接渲染，未发现页面级横向溢出或未捕获的脚本错误 | 通过 162，待完成 0 |
| 六个设置分区、支付草稿、运维保存和监控明细可操作，普通用户受权限限制 | 两种宽度各通过 3 项，普通用户直达跳转且管理 API 返回 403 | 通过 7，待完成 0 |
| 管理员启用并发布指南，普通用户能读取内容 | 两种宽度均能操作组件库开关、保存文档并读取更新 | 通过 2，待完成 0 |
| 定向组件测试覆盖发送验证码、诊断按钮、输入法搜索、Stripe 和 Airwallex | 初版桥接出现按钮状态延迟，已改为同一 React 树内同步更新，修正后 5 个测试文件通过 | 通过 57，待完成 0 |
| 类型、构建、上游结构 | vue-tsc 和 Docker 构建通过。98 个视图及 247 个组件文件均存在，范围脚本提示侧栏差异。人工核对为主题切换及折叠按钮组件替换 | 结构差异已复核 |
| 全量前端 Vitest | 初版运行有失败，ReceiptReview 测试文件长期未返回，已中止该轮。最终版已完成上列定向复测 | 全量待复核 |

复现用[逐页巡检](../scripts/check-page-layouts.cjs)、[设置回归](../scripts/check-settings-layout.cjs)和[指南发布](https://github.com/AsukaCC/EasyApi/blob/f23233d4dd4f2b13b78291207f1238072dcc041a/scripts/check-usage-guide.cjs)。[逐路由结果](evidence/liquid-layout/routes.json) · [手机登录改前](evidence/liquid-layout/login-before.png) · [改后](evidence/liquid-layout/login-after.png) · [桌面设置改前](evidence/liquid-layout/settings-before.png) · [改后](evidence/liquid-layout/settings-after.png)

本轮项目交付共 8 项，完成 3，剩余 5，完成率 37.5%。已登记的范围内 Rust HTTP 路径共 731 项，完成匹配 731，剩余 0，覆盖率 100.0%。全量重构后的两项 Docker 验收完成 0，剩余 2，完成率 0.0%。下一轮包括复杂表单和弹层的操作、全量前端回归、业务功能验收与迁移恢复。数据库沿用现有版本，本地镜像回退标签为 `easyapi-local-launch-easyapi:before-liquid-layout`。

## 2026-12-03 运维监控和系统设置改版

本轮使用隔离 Docker 镜像和合成账号。每个视口验证三组场景，另计普通用户权限一项。复现使用 [布局复验脚本](../scripts/check-settings-layout.cjs)。

| 计划 | 实际结果 | 状态 |
| --- | --- | --- |
| 桌面和手机各验证系统设置六个分区、19 个主题及支付草稿 | 1280 px 和 390 px 都可切换主题。支付金额填写 19 后切换主题再返回，输入保留 | 通过 2 项 |
| 桌面和手机各验证运维设置、保存和策略分类 | 首测输入 13 秒得到 60 秒。修正前端范围后，两种宽度均显示越界提示；93 秒保存后刷新读回一致。运行设置及策略弹窗四个主题均可进入 | 复测通过 2 项 |
| 桌面和手机各验证监控总览及明细 | 各展示四项摘要，展开后可见输出速率明细，收起后返回摘要 | 通过 2 项 |
| 普通用户访问管理设置 | 运维监控、运维设置和支付设置直达均返回用户仪表盘，管理设置 API 返回 403 | 通过 1 项 |

本轮 7 项，完成 7 项，剩余 0 项，100.0%。全项目交付 3/8，余 5 项，37.5%；既有 HTTP 注册覆盖折算 731/731，余 0 项，100.0%；正式 Docker 验收 0/2，余 2 项，0.0%。全部配置字段的逐项保存仍属功能回归。截图见工作区 `.cache/settings-{before,after}-{ops,collection,payment}-{1280,390}.png`。固定上游结构检查确认 98 个页面和 247 个组件均存在。已部署本地 18080，核验健康响应和三个管理入口资源哈希。无数据库迁移，上一镜像保留为 `easyapi-local-launch-easyapi:before-settings-redesign`。

## 2026-12-03 本地 Docker 镜像更新与账号平台复测

关联 12 月 2 日整镜像内存不足及后端功能未测项。本轮用仓库 Dockerfile 构建默认 release 镜像，临时交换空间在构建后已撤销。Compose 项目 `easyapi-local-launch` 已在原数据卷和运行时卷上部署镜像 `sha256:5f221907f27b807c238295d72989951d98fd2f253ab522af2a7e2376c7cbaf88`。升级前快照在数据卷的 `/data/pre-platform-scope/20261203.sqlite`，对应旧镜像标签为 `easyapi-local-launch-easyapi:pre-platform-scope`。

| 本轮场景 | 预期与实际 | 结果 |
| --- | --- | --- |
| 桌面账号管理 | 1280 px 创建弹窗仅有四个平台，逐个点击均可选中 | 通过 |
| 移动账号管理 | 390 px 创建弹窗同样只有四个平台且可切换 | 通过 |
| 支持平台新增 | OpenAI、Antigravity、DeepSeek、TypeSafe / Jev 均成功创建合成账号 | 通过 |
| 已移除平台新增 | Anthropic 等七个旧平台和未知平台均返回 HTTP 400 | 通过 |
| 历史导入与分页 | 七个旧平台均可导入，管理列表总数仍为四，第二页返回两条，按 Grok 筛选得到零条 | 通过 |
| 备份导出 | 导出包含全部十一种平台的测试账号 | 通过 |

以上用 [账号平台复验脚本](../scripts/check-account-platforms.cjs) 在同一镜像的独立容器运行。实际部署另核验 18080 健康响应、账号管理页入口资源哈希、运行进程二进制哈希和两个原卷。场景 6 项，通过 6 项，余 0 项，100.0%。真实上游模型调用留待功能回归。

全项目 8 项完成 3 项，余 5 项，37.5%。按既有统计范围折算 HTTP 注册 731/731，余 0 项，100.0%。正式 Docker 功能回归及迁移恢复验收 0/2，余 2 项，0.0%。其余任务是完整后端交付及两份最终报告。

## 2026-12-02 Anthropic 原生账号移除复查

| 计划 | 实际结果 | 状态 |
| --- | --- | --- |
| 删除原生 OAuth 授权处理器、会话缓存及其权限声明后编译 Rust 工作区 | 全目标、全特性离线 `cargo check` 通过，有未使用代码告警 | 通过 |
| 编译调整默认平台和批量用量轮询的两个 Vue 组件 | Vue SFC 的 script 和 template 编译均成功 | 通过 |
| 核对固定上游的页面及导航结构 | `bash scripts/check-ui-scope.sh ../EasySub2api` 核对 98 个页面、247 个组件，缺失 0 项 | 通过 |
| 新版完整 Docker 镜像复验 | 待构建并部署后核验直接新增、授权、续签和调度，复用上轮场景 | 未测 |

本轮检查 4 项，完成 3 项，余 1 项，75.0%。项目交付 3/8，余 5 项，37.5%。按既有范围折算 HTTP 注册 731/731，余 0 项，100.0%。正式 Docker 验收 0/2，余 2 项，0.0%。本次清理没有新增数据库迁移。

## 2026-12-02 账号平台精简

| 模块和验证计划 | 预期与实际 | 结果 |
| --- | --- | --- |
| 账号创建弹窗，桌面 1280 px | 隔离 Docker 的新前端展示 OpenAI、Antigravity、DeepSeek、TypeSafe / Jev 四项，每项点击均被选中 | 通过 |
| 账号创建弹窗，移动端 390 px | 同样显示四项，各平台按钮均可切换 | 通过 |
| 定时测试，扫描与领取 | 在内存 SQLite 执行迁移 0456 和 worker 实际查询。12 条合成记录和到期计划包含四个保留平台、七个移除平台和一个未知值。扫描及领取均仅返回四个保留平台，原表仍有 12 行 | 通过 |
| 后端，构建默认 release Docker 镜像 | 4 GB Docker Desktop 下 Rust 编译因内存不足终止。再次尝试期间原 EasyApi 容器被 OOM 终止，已取消构建并恢复原服务，健康接口返回 ok | 失败 |
| 账号新增与拒绝 | 待在新版完整镜像上核验四个平台创建成功，旧平台及未知平台被拒绝 | 未测 |
| 混合导入、分页与导出 | 待在新版完整镜像上核验历史账号导入后仅出现在备份，管理页总数准确 | 未测 |

当轮场景 6 项，通过 3 项，未完成 3 项，完成率 50.0%。页面测试使用新版前端加原后端的隔离预览镜像。桌面及移动端的变更前后截图在本地 `.cache/account-platforms-{before,ui}-{1280,390}.png`。复现脚本为 [账号平台检查](../scripts/check-account-platforms.cjs)，最后一个参数 `ui` 仅验证界面。Rust 全目标全特性编译检查通过，移除路由留下了未使用代码告警。固定版结构检查核对 98 个页面和 247 个组件，缺失 0 项。

项目交付 8 项，完成 3 项，余 5 项，37.5%。按旧盘点扣除 5 个 Gemini 专属操作，范围内 HTTP 匹配折算 731/731，余 0，100.0%，尚未重新执行全量盘点。正式 Docker 验收 2 项，完成 0 项，余 2 项，0.0%。下一轮复测整镜像构建、账号管理 API 及混合备份，再部署本地实例。

## 2026-12-02 本地 Docker 启动与复测

关联下方“本地 Docker 提前验证”。本轮在 Docker Desktop 临时设为 6144 MiB 内存、8192 MiB 交换空间后，用原 Dockerfile 构建默认 release 镜像成功。恢复原资源设置并重启容器后，健康接口返回 `{"status":"ok"}`，安装状态为 `needs_setup=true`，安装页包含应用挂载点。保留的 Compose 项目为 `easyapi-local-launch`，使用独立数据卷，只发布本地回环端口 18080。

在同一镜像的独立临时容器中执行 `python3 scripts/smoke-protection.py easyapi-local-launch-easyapi`。计划与结果如下，6 项通过，失败 0，未测 0（100.0%）。

| 模块与场景 | 预期与实际 | 状态 |
| --- | --- | --- |
| 健康与安装页 | /health 返回 ok，/setup 返回带应用挂载点的 HTML | 通过 |
| 安装与登录 | 初始化后可登录管理员账号、回读角色并完成合规签收 | 通过 |
| 账号导入 | 合成 OpenAI 账号导入计数为 1，账号列表可读回 | 通过 |
| 保护与诊断预览 | 启用通用保护并设置严格完整性模式，预览返回启用和 enforce | 通过 |
| 关闭拒绝与失败审计 | 未确认关闭返回 400；保护仍启用，审计详情中两个布尔值均为 false，请求体为空 | 通过 |
| 确认还原 | 确认关闭后回读预览为关闭 | 通过 |

本轮覆盖启动和账号保护的六项冒烟场景。项目交付 3/8，剩 5（37.5%）；HTTP 路由匹配 736/736，剩 0（100.0%）；完整 Docker 功能回归与迁移恢复 0/2，剩 2（0.0%）。下一轮按模块补全功能回归和旧库迁移恢复。[复现脚本](../scripts/smoke-protection.py)

## 2026-12-02 本地 Docker 提前验证

维护者要求现在验证当前工作区。Docker 29.4.1，Linux ARM64，8 CPU，内存 4,108,828,672 字节。后端 HTTP 功能计划 6 项，通过 0，失败 0，未测 6，完成率 0.0%。构建结果单列。项目交付 3/8，剩 5（37.5%）；范围内路由匹配 736/736，剩 0（100.0%）；完整 Docker 功能回归、迁移恢复合计 0/2，剩 2（0.0%）。

| 构建与复测 | 预期 | 实际 | 状态 |
| --- | --- | --- | --- |
| 首次默认 Dockerfile 构建 | 生成发布镜像 | Vite 被终止，BuildKit 报 ResourceExhausted | 失败 |
| 首次失败后单独构建 web 阶段 | 生成前端产物 | 成功。在 web 容器中核实 index.html 有应用挂载点，引用的 5 个 JS/CSS 文件均存在且非空 | 通过 |
| 复用 web 阶段再次构建发布镜像 | 生成后端二进制及镜像 | rustc 编译 easyapi 库时因内存不足被终止 | 失败 |
| 后端低内存复测 | 生成可运行的测试镜像 | 临时使用 Cargo 单任务、EasyApi 包 opt-level=0、codegen-units=1024，仍在同一库编译阶段报 ResourceExhausted | 失败 |

| 模块与场景 | 预期 | 实际 | 状态 |
| --- | --- | --- | --- |
| 启动与页面 | /health 正常且安装页可访问 | 无后端镜像 | 未测 |
| 安装登录 | 初始化 SQLite、登录管理员并签收 | 同上 | 未测 |
| 账号导入 | 合成 OpenAI 账号可导入、读回 | 同上 | 未测 |
| 账号保护 | 通用保护开启，预览显示严格模式 | 同上 | 未测 |
| 失败审计 | 未确认关闭返回 400，审计详情记录两个布尔值，省略请求体 | 同上 | 未测 |
| 保护还原 | 确认关闭后回读为关闭 | 同上 | 未测 |

下一轮在可用内存更大的 Linux ARM64 构建环境复测。执行 `docker build --target web -t easyapi:web-verification .`，随后执行 `docker build -t easyapi:local-verification .` 和 `python3 scripts/smoke-protection.py easyapi:local-verification`。[HTTP 验证脚本](../scripts/smoke-protection.py)

**待 Docker 验收 · 账号保护 / 拒绝关闭的审计。** 计划 1 组，通过 0，未测 1。管理员启用保护并调整并发上限后，提交缺少确认的关闭操作。预期返回 HTTP 400、原因 PROTECTION_CONFIRM_REQUIRED；审计状态为 400，enabled 和 confirm 均为 false，原始请求体为空。再次查看预览仍启用保护，并发上限保留。实际待 Docker 执行。[账号管理 HTTP 用例](../tests/auth_http/accounts.rs)

**待 Docker 验收 · 账号诊断与完整性模式。** 两组场景，通过 0，未测 2。用普通 OpenAI API Key 分别设置 observe、enforce，通过原页面发起连接测试和模型指纹任务，期望进入正常探测。再用非法模式核对拒绝行为，并确认需要身份改写的订阅凭据仍执行独立检查。回归用例 `integrity_settings_distinguish_key_probes_from_subscription_requests`。[代码](../src/accounts/connection_test.rs)

Grok 账号管理的专属测试移出本轮验收；以下历史计划中涉及该模块的场景均按范围外处理。混合账号备份和历史账务仍需验收。OpenAI Live 的外部联测缺少依赖时可跳过，逐项记录原因并计入未测。本地 Live 迁移用例已加入同一归档帧重跑、相同标识的内容冲突，以及冲突后再次导入原帧的检查，待 Docker 执行。[迁移用例](../src/bin/easyapi-users/live_cache/identities.rs)

**待 Docker 验收 · 迁移 / Live 并发租约。** 计划 1 组，通过 0，未测 1（0.0%）。在同一采样时刻，使用三个相同有效心跳，分别将其中一个集合的剩余寿命设为 0 毫秒、1 毫秒和永久。预期分别返回过期、1 毫秒后到期和其他集合的最早到期时间，核对报告中有效与过期的数量。实际待 Docker 执行。[回归用例 remaining_set_lifetime_bounds_the_shared_lease](../src/bin/easyapi-users/live_cache/leases.rs)

**待 Docker 验收 · Grok 手动授权回调重试。** 共 2 组，通过 0，未测 2（0.0%）。复用[账号授权 HTTP 用例](../tests/auth_http/grok_oauth.rs)。

| 模块 | 场景与预期 | 实际 | 状态 |
| --- | --- | --- | --- |
| 账号管理 / Grok 浏览器授权 | 完整回调只有损坏的 code，或粘贴的独立查询串包含未编码分号；未另填 state 时均返回 HTTP 400 和 GROK_OAUTH_STATE_REQUIRED，保留会话 | 待 Docker | 未测 |
| 账号管理 / Grok 浏览器授权 | 同一会话重新提交完整回调，首个 code 转义损坏、第二个有效且带编码的加号。上游收到解码后的第二个值，并发提交只兑换一次 | 待 Docker | 未测 |

**待 Docker 验收 · 余额准入与旧配置。** 计划 2 组，通过 0，未测 2（0.0%）。

| 模块 | 场景与预期 | 实际 | 状态 |
| --- | --- | --- | --- |
| 迁移 / 配置 | 用旧站 YAML 的 0.100000000000000001 启动，依次加入旧环境变量、EasyApi 环境变量，验证后加入的显式值优先；移除所有设置后恢复 0.000001 | 待 Docker | 未测 |
| 个人 Key / Live | 余额分别为 0.10000000 和 0.10000001，使用上述 YAML、开通 Live 的钱包分组及有效 Key。前者返回余额不足，后者通过余额门槛；两者独立于设备证明结果判断 | 待 Docker | 未测 |

配置回归用例为 `migrated_balance_reserve_preserves_the_wallet_boundary`。[用例](../src/gemini_config.rs)

**待 Docker 验收 · Live 建会请求保真。** 计划 2 组，通过 0，未测 2（0.0%）。两组复用 [both_formats_retain_sdp_and_patch_only_the_selected_model](../src/personal_keys/gateway/live/request.rs)。

| 模块与子模块 | 场景 | 预期 | 实际结果 | 状态 |
| --- | --- | --- | --- | --- |
| Live / JSON 建会 | 提交带多行 SDP、重复模型键和扩展字段的会话 | 保留 SDP 换行。原模型无映射时保留会话 JSON；命中规则时只替换首个模型值 | 待 Docker | 未测 |
| Live / multipart 建会 | 用普通表单字段提交同一份 SDP 和会话 | 产生同一份待发送数据，包含正确转义的目标模型、原扩展字段和数字文本 | 待 Docker | 未测 |

**待 Docker 验收 · Live 会话模型解析。** 计划 3 组，通过 0，未测 3（0.0%）。在两个建会入口各提交一遍原始 JSON。三种场景的首个模型值均为退役型号，同名字段的后续值为合成型号。复用[原有 HTTP 回归用例](../tests/auth_http/embeddings.rs)。

| 模块与子模块 | 场景 | 预期 | 实际结果 | 状态 |
| --- | --- | --- | --- | --- |
| Live / 建会 | 会话顶层重复 model | HTTP 400，返回退役型号提示 | 待 Docker | 未测 |
| Live / 建会 | session 对象内重复 model | HTTP 400，返回退役型号提示 | 待 Docker | 未测 |
| Live / 建会 | response 对象内重复 model | HTTP 400，返回退役型号提示 | 待 Docker | 未测 |

**待 Docker 验收 · Live 用量费用明细与补关。** 计划 2 组，完成 0，未测 2（0.0%）。项目交付共 8 项，完成 3，剩余 5（37.5%）。后端 HTTP 注册共 751 项，匹配 748，剩余 3（99.6%）。Docker 验收共 2 项，完成 0，剩余 2（0.0%）。

| 模块与子模块 | 场景与预期 | 实际结果 | 状态 | 复现依据 |
| --- | --- | --- | --- | --- |
| Live / 源端终态回执 | 数量均为零的用量行带 0.0000000001 缓存读取费，报告单列该通话。在其余条件满足的待补关记录中，非零或未知分项阻止补关 | 待 Docker | 未测 | [旧库演练](../scripts/legacy_candidate_fixture.py) · [recovery_requires_consistent_source_receipts](../src/bin/easyapi-users/live_cache.rs) |
| Live / 候选库补关 | 将全零分项中的图片输出费改为 0.0000000001，或移除缓存读取费，补关与租约释放事务应回滚。恢复原明细后重跑 | 待 Docker | 未测 | [interleaved_calls_survive_rewind_and_rollback](../src/bin/easyapi-users/live_cache/identities.rs) |

开发期已通过 Rust 格式检查、全特性工作区全目标编译和演练脚本 Python 语法检查。

**待 Docker 验收 · Grok 账号媒体资格。** 计划 2 组，通过 0，未测 2（0.0%）。项目交付共 8 项，完成 3，剩余 5（37.5%）。HTTP 注册共 751 项，匹配 748，剩余 3（99.6%）。Docker 验收共 2 项，完成 0，剩余 2（0.0%）。

| 模块与子模块 | 场景与预期 | 实际结果 | 状态 | 复现依据 |
| --- | --- | --- | --- | --- |
| 账号管理 / 媒体资格权限 | 完整管理 Key 可读取和保存。账号分组、平台与类型均匹配的读取及编辑 Key 访问 GET、PUT 均返回 403。非法模式返回 400，回读仍为原模式 | 待 Docker | 未测 | [media_eligibility_requires_full_access_and_preserves_legacy_tier_observations](../tests/auth_http/grok_media.rs) |
| 账号管理 / 自动判定 | 旧数字套餐字段配合空计划的成功快照返回 billing_inconclusive。手动启用后恢复自动，再次得到同一原因。另用原编辑流程保存带 403 的快照，恢复自动后得到 billing_forbidden | 待 Docker | 未测 | [后端 HTTP 场景](../tests/auth_http/grok_media.rs) · [原弹窗用例](https://github.com/AsukaCC/EasySub2api/blob/895bbb145330b837e5bee817749dda7a13326dac/frontend/src/components/account/__tests__/EditAccountModal.grokMediaEligibility.spec.ts) |

本轮通过 Rust 格式检查、默认及全特性的工作区全目标编译。路由盘点启动后已停止，注册数沿用上次记录。上述场景排入全量重构后的 Docker 功能回归。

**待 Docker 验收 · 账号分组绑定、回读与升级。** 计划 3 组，通过 0，未测 3（0.0%）。项目交付 3/8，剩 5（37.5%）。后端 HTTP 匹配 748/751，剩 3（99.6%）。Docker 验收 0/2，剩 2（0.0%）。

| 模块与子模块 | 场景与预期 | 实际结果 | 状态 | 复现依据 |
| --- | --- | --- | --- | --- |
| 账号管理 / 旧站分组导入 | 用同一源库快照和账号备份导入，详情返回对应分组、优先级 17、时间 2020-02-29T10:11:12.345678Z；影子账号按自己的绑定恢复 | 待 Docker | 未测 | [旧站迁移演练](../scripts/legacy_candidate_fixture.py) · [影子账号场景](../src/accounts/import/linked_shadow/tests.rs) |
| 账号管理 / 分组预检与重跑 | 首次写入时间被改变 1 微秒则整批回滚。正式导入后变更绑定，预检查出差异，重跑保留编辑；已软删除分组的关联仍可从完整权限账号接口读取 | 待 Docker | 未测 | [bound_account_groups_use_source_ids_and_preserve_later_edits](../tests/auth_http/accounts.rs) |
| 恢复 / SQLite 0454 → 0455 | 旧绑定时间未知，重新绑定生成时间，单改优先级保留该时间。从备份恢复时核对升级前的关系和优先级 | 待 Docker | 未测 | [v454_membership_times_distinguish_old_links_from_new_bindings](../tests/session_upgrade.rs)，另需切换前备份 |

开发期已通过 Rust 格式检查、默认及全部特性的工作区全目标编译，并核对了导入汇总脚本和迁移演练脚本的 Python 语法。下一轮 Docker 验收时通过原账号页面对照列表、详情、预检和重跑结果。

**待 Docker 验收 · 旧 Live 通话已扣费后的中断恢复。** 计划 3 组，通过 0，未测 3（0.0%）。项目交付 3/8，剩 5（37.5%）。后端 HTTP 匹配 748/751，剩 3（99.6%）。Docker 验收 0/2，剩 2（0.0%）。

| 模块与子模块 | 场景与预期 | 实际结果 | 状态 |
| --- | --- | --- | --- |
| Live / 关闭恢复 | 候选时间只差 1 微秒、原请求模型缺失、上游模型改变，逐一注入，预期各次都回滚。源记录已有矛盾模型时保留待核对 | 待 Docker | 未测 |
| Live / 账号与用户计价 | 分别改变用户倍率、账号倍率、计费点数，或将未设置的账号成本改成零，预期各次均提示价格差异 | 待 Docker | 未测 |
| Live / 重跑 | 恢复字段，从同一快照重跑，数值相同且尾随零不同的价格可通过核对，已收款通话补记关闭并释放应释放的名额 | 待 Docker | 未测 |

本批已通过 Rust 格式检查及默认特性、全部特性的全目标编译。以上复用 `terminal_usage_retains_original_model_and_trimmed_ingress` 和 `interleaved_calls_survive_rewind_and_rollback`。完整验收另用固定版 PostgreSQL 与配对 Redis 快照验证源查询及候选安装。[迁移用例](../src/bin/easyapi-users/live_cache/identities.rs)

**待 Docker 验收 · 等级管理。** 本批计划 4 组，通过 0，未测 4（0.0%）。项目交付 3/8，剩 5（37.5%）。HTTP 注册匹配 748/751，剩 3（99.6%）。重构后 Docker 验收 0/2，剩 2（0.0%）。

| 模块与子模块 | 场景与预期 | 实际结果 | 状态 | 复现用例 |
| --- | --- | --- | --- | --- |
| 用户等级 / 权限与分配 | 管理员和完整权限 Key 可操作，用户读取 Key 返回 403。未分配用户的规则为 null | 待 Docker | 未测 | `level_management_keys_move_members_and_restore_the_default` |
| 用户等级 / 编辑档位 | 即时应答倍率 0.98765，回读 0.9877。仅改名称也刷新档位时间，破坏已有引用的修改整笔回滚 | 待 Docker | 未测 | `partial_update_refreshes_tier_timestamps_and_destructive_edits_need_complete_references` |
| 规则成员 / 批量替换 | 去重计数，重复操作影响 0 人，混入已删除用户时整批失败，移出后回到默认规则 | 待 Docker | 未测 | `members_and_batch_only_change_selected_live_assignments` |
| 规则成员 / 查询 | 按 Unicode 大小写搜索，百分号和下划线按字面匹配。命中 201 人时，请求页长 250，前两页分别取 200、1 人，响应页长为 250 | 待 Docker | 未测 | `member_search_uses_literal_text_and_caps_database_pages_at_200` |

开发检查已通过 `cargo fmt --all -- --check` 和 `cargo check --workspace --all-targets --locked --offline`，后者在默认特性和 `--all-features` 下各执行一次。重构完成后，在本地 Docker 执行以上用例并从原成员弹窗核对实际行为。[HTTP 用例](../tests/auth_http/user_levels.rs)

**待 Docker 验收 · 等级消费窗口与导入。** 计划 4 组，通过 0，未测 4（0.0%）。项目交付 3/8（37.5%，剩 5），后端 HTTP 匹配 748/751（99.6%，剩 3），重构后 Docker 验收 0/2（0.0%，剩 2）。

| 模块与子模块 | 场景与预期 | 实际结果 | 状态 |
| --- | --- | --- | --- |
| 用户等级 / 夏令时 | 纽约 2025-03-10 与 11-03 正午的七天窗口分别为 167 和 169 小时。用起点前后、终点前后的六笔合成消费核对七天消费 24、14 天消费 30、30 天消费 31、个人折扣及网关档位 | 待 Docker | 未测 |
| 用户管理 / 批量等级 | 按同一时刻、同一用户在单人等级逻辑与批量 API 对账。七天规则与顶层展示相同，14/30 天规则的顶层时刻比计算时刻早 168 小时。完整权限管理 Key 成功，只授予用户读取权限返回 403 | 待 Docker | 未测 |
| 旧用户迁移 / 费用输入 | 配置纽约时区，从回拨后的同一只读快照导入，核对第 721 小时的正消费。旧用户演练、候选库及上线服务读取相同等级和额度。重跑后事件条数及金额一致 | 待 Docker | 未测 |
| 恢复 / SQLite 0453 → 0454 | 在已核对的历史库中补入缺失的 721 小时前正消费；已有事件只留一份，零、负数和 769 小时前的事件均跳过。恢复升级前的备份后核对原行 | 待 Docker | 未测 |

开发检查已通过 Rust 格式检查及默认、全特性的全目标编译。Docker 复现用例为 `calendar_spend_start_preserves_nanoseconds_in_a_gap_and_a_fold`、`batch_profiles_and_gateway_use_local_spend_windows`、`profile_batch_preserves_order_and_separates_rule_spend_from_seven_day_spend` 和 `v453_level_inputs_recover_missing_costs_from_verified_history`。迁移与恢复场景另需同一份冻结的 PostgreSQL 源数据和对应备份。[等级场景](https://github.com/AsukaCC/EasyApi/blob/f23233d4dd4f2b13b78291207f1238072dcc041a/src/user_directory/levels/profiles.rs) · [升级场景](../tests/session_upgrade.rs)

**待 Docker 验收 · 分组动态折扣。** 计划 4 组，通过 0，未测 4（0.0%）。项目 3/8（37.5%，剩 5），后端方法与路径匹配 748/751（99.6%，剩 3），重构后 Docker 验收 0/2（0.0%，剩 2）。

| 模块与子模块 | 场景与预期 | 实际结果 | 状态 |
| --- | --- | --- | --- |
| 分组管理 / 规则摘要 | 管理员及完整权限管理 Key 可读，只有分组与仪表盘读取权限的 Key 返回 403。旧等级字段标记为 legacy，投影缺少来源信息时报 503 | 待 Docker | 未测 |
| 分组管理 / 规则窗口 | 单数字小时、逗号小数和数字时区按 Go 归一到同一 UTC 键；九位以后截断，非法分隔符、闰秒及倒置窗口不能生效 | 待 Docker | 未测 |
| 用户动态折扣 / 参与资格 | 七天消费从零增至 0.00000001 后达到 0.000000001 门槛。旧共享额度 1.000000001 按个人展示，已用 1 时仍满足资格，已用 1.00000001 时显示额度用尽 | 待 Docker | 未测 |
| 网关 / 入账与历史预估 | 使用 0.000000001 的个人额度并同时配置较高的旧共享额度。正额度取整为零时按原价、消耗折扣额度 0；旧整数零仍表示不限额度。重读冻结报价和 Live 历史预估应给出相应结果 | 待 Docker | 未测 |

复现时运行 `dynamic_rate_summary_preserves_rule_order_and_legacy_metadata`、`group_usage_summary_counts_paid_cost_on_the_correct_side_of_the_rollup_boundary`、`window_keys_follow_go_rfc3339_nano`、`migrated_offer_compares_threshold_and_quota_before_rounding`、`frozen_quota_keeps_zero_limit_distinct_from_unlimited` 及 `positive_personal_cap_survives_rounding_in_imported_calls`，再对照模拟上游请求的实收与历史预估。 [窗口用例](../src/groups/discount_window.rs) · [用户接口用例](../tests/auth_http/groups.rs)

**待 Docker 验收 · 分组用量在午夜换时。** 计划 3 组，通过 0，未测 3（0.0%）。项目交付 3/8（37.5%，剩 5），后端 HTTP 路由匹配 748/751（99.6%，剩 3），重构后 Docker 验收 0/2（0.0%，剩 2）。

| 模块与子模块 | 场景与预期 | 实际结果 | 状态 |
| --- | --- | --- | --- |
| 分组管理 / 昨日用量 | 圣保罗 2018-11-04 跳过午夜；安曼 2021-03-26 从 01:00 开始。今日、昨日的 UTC 起点分别与固定版 Go 输出核对 | 待 Docker | 未测 |
| 分组管理 / 日汇总回填 | 圣保罗样本四笔实收依次为 1、2、4、8；旧截止日落在缺失的午夜。回填一次推进至 11 月 5 日，再执行时无新增汇总；累计保持 15 | 待 Docker | 未测 |
| 迁入汇总 / 重复午夜 | 哈瓦那 2020-11-01 存在两个 00:00。源快照以当日为截止时读较晚午夜后的明细；重建后两段重复小时都归入 11 月 1 日，四笔样本累计 15，昨日 14 | 待 Docker | 未测 |

开发检查已通过 Rust 格式检查及默认、全特性的全目标编译。Docker 阶段运行 `report_days_match_the_two_source_midnight_conversions`、`group_days_follow_receipt_dates_across_missing_and_repeated_midnights`，并用相同样本、时区数据和截止日期对照固定上游。[回归用例](../src/usage_history/admin/group_summary/rollup.rs)

**待 Docker 验收 · 分组费用统计与迁移。** 计划 3 组，通过 0，未测 3（0.0%）。项目交付 3/8（37.5%，剩 5），范围内后端 HTTP 路由匹配 748/751（99.6%，剩 3），重构后 Docker 验收 0/2（0.0%，剩 2）。

| 模块与子模块 | 场景与预期 | 实际结果 | 状态 |
| --- | --- | --- | --- |
| 分组管理 / 统计权限 | 完整权限 Key 和管理员会话读回相同的用量汇总与单组统计，仅获分组与仪表盘读取权限的 Key 两项均返回 403 | 待 Docker | 未测 |
| 分组管理 / 今日、昨日和累计 | 分别准备跨午夜明细、失效时区记录、纪元前明细和超过单行精度的日汇总；按有效日汇总和明细核对到小数点后十位。对夏令时午夜跳变另与固定版对照 | 待 Docker | 未测 |
| 迁移 / 每日分组费用 | 候选库两个分组实收对调时，整批历史用量回滚。清除模拟故障后，使用原始数据重新导入并核对分组、金额及日期 | 待 Docker | 未测 |

用例为 `group_usage_summary_counts_paid_cost_on_the_correct_side_of_the_rollup_boundary`、`group_stats_preserve_historical_cost_after_key_deletion` 和 `candidate_compares_each_group_day_before_publishing`。运行用例后，使用同一份迁入数据核对分组页费用列。[统计接口用例](../tests/auth_http/admin_groups.rs) · [候选库对账用例](../src/bin/easyapi-users/archive/rollups.rs)

**待 Docker 验收 · 分组管理的用户 RPM 覆盖。** 计划 3 组，通过 0，未测 3（0.0%）。项目交付 3/8（37.5%，剩 5），范围内后端 HTTP 路由匹配 748/751（99.6%，剩 3），重构后 Docker 验收 0/2（0.0%，剩 2）。

| 模块与子模块 | 场景与预期 | 实际结果 | 状态 |
| --- | --- | --- | --- |
| 分组 / RPM 授权 | 通过原弹窗和完整权限 Key 保存及清空，重开弹窗读回结果。只读 Key 可读取、写入返回 403。完整权限 Key 调用已停用的倍率写入返回原 400 原因 | 待 Docker | 未测 |
| 分组 / 批量保存与回滚 | 相同用户 ID 重复提交取末值。同一 UUID 两种拼写，一条为 null 时保留赋值，均有赋值时返回 500 并保留整组原值。不存在的目标用户同样回滚 | 待 Docker | 未测 |
| 网关 / RPM 生效 | 给用户设置 0，验证其在本组仍受用户全局 RPM 限额约束；清空后读取分组默认额度，核对历史倍率未被清除 | 待 Docker | 未测 |

接口用例为 `rpm_overrides_replace_only_the_group_rpm_column_atomically` 和 `group_override_writes_require_full_management_key`。弹窗及网关验证须使用同一分组和用户。[待运行的接口用例](../tests/auth_http/admin_groups.rs) · [网关取值](../src/personal_keys/gateway/eligibility.rs)

**待 Docker 验收 · OpenAI Live 终态回执。** 计划 2 组，通过 0，未测 2（0.0%）。项目交付 3/8（37.5%，剩 5），后端 HTTP 路由匹配 748/751（99.6%，剩 3），重构后 Docker 验收 0/2（0.0%，剩 2）。

| 模块与子模块 | 场景与预期 | 实际结果 | 状态 |
| --- | --- | --- | --- |
| 迁移 / 源通话核对 | 对照正常 Live 行，分别给已付款的 Live 行加入非零视频数量、仅分辨率、仅时长。异常行保留待核对，汇总计数增加，三列均不存在的旧库照常迁入 | 待 Docker | 未测 |
| 迁移 / 候选库补关 | 候选用量单独加入视频时长，再安装控制记录。预期报告回执不符、整批补关回滚。还原候选数据后原回执可再次核对 | 待 Docker | 未测 |

回归用例为 `recovery_requires_consistent_source_receipts` 和 `interleaved_calls_survive_rewind_and_rollback`。源表列布局和实际读回另在配对 PostgreSQL、Redis 与 SQLite 的迁移演练验证。[源回执条件](../src/bin/easyapi-users/live_cache.rs) · [候选库用例](../src/bin/easyapi-users/live_cache/identities.rs)

**待 Docker 验收 · 旧账号 ZIP 预检与重跑。** 计划 3 组，通过 0，未测 3（0.0%）。项目交付 3/8（37.5%，剩 5），后端 HTTP 路由匹配 748/751（99.6%，剩 3），重构后 Docker 验收 0/2（0.0%，剩 2）。

| 模块与子模块 | 场景与预期 | 实际结果 | 状态 |
| --- | --- | --- | --- |
| 账号导入 / 整包预检 | ZIP 末条含大小写冲突、重复已知行字段或错误类型，输出该来源 UUID，HTTP 连接数为零 | 待 Docker | 未测 |
| 账号导入 / 旧格式 | 混合大小写包头、合法重复标量和 null 可读取；凭据内大小写、扩展字段原文及摘要保留；预检后成员字节发生变化时停止发送该条 | 待 Docker | 未测 |
| 账号导入 / 丢失回执 | 第二条提交后连接中断，仅第一条输出映射；重跑保持各条原请求键、请求体和已绑定目标 UUID | 待 Docker | 未测 |

开发检查已通过导入工具与用例的 Python 字节码编译。Docker 阶段运行 `python3 -m unittest discover -s tests -p test_account_backup_preflight.py`。该用例模拟连接丢失；真实服务重启及回执到期后的绑定重放使用已有的账号来源演练。[CLI 用例](../tests/test_account_backup_preflight.py) · [实际服务演练](../scripts/check-account-origin.cjs)

**待 Docker 验收 · 本地 SQLite 恢复。** 计划 3 组，通过 0，未测 3（0.0%）。项目交付 3/8（37.5%，剩 5），后端 HTTP 路由匹配 748/751（99.6%，剩 3），全量重构后的 Docker 验收 0/2（0.0%，剩 2）。

| 模块与子模块 | 场景与预期 | 实际结果 | 状态 |
| --- | --- | --- | --- |
| 迁移恢复 / CLI 中断 | 读取未完成的压缩流期间终止恢复进程，最终目录仍不存在，残留工作目录仅当前用户可访问 | 待 Docker | 未测 |
| 迁移恢复 / 并发重试 | 使用原快照和原密钥向同一路径发起两次恢复，只有一次可以发布，另一请求提示目标冲突 | 待 Docker | 未测 |
| 迁移恢复 / 钱包与访问权限 | 恢复库内充值余额、赠金精确到小数后八位，角色及授权组与快照一致；旧面板会话清零 | 待 Docker | 未测 |

开发检查已通过 `cargo fmt --all -- --check` 和默认、全特性配置的 `cargo check --workspace --all-targets --locked --offline -j 1`。复现用例为 `wal_snapshot_restores_to_new_dir_and_drops_old_sessions`。截断 gzip、错配密钥以及旧用户候选库遇到竞争创建的空目录仍复用已有场景。[CLI 快照与恢复](../tests/backup.rs) · [旧库候选目录](../src/bin/easyapi-users/candidate.rs)

**待 Docker 验收 · Gemini Google One 套餐刷新。** 计划 4 组，通过 0，未测 4（0.0%）。项目交付 3/8（37.5%，剩 5），后端 HTTP 路由匹配 748/751（99.6%，剩 3），重构后 Docker 验收 0/2（0.0%，剩 2）。

| 模块与子模块 | 场景与预期 | 实际结果 | 状态 |
| --- | --- | --- | --- |
| 账号管理 / 套餐刷新权限 | 完整权限 Key 可以调用两个入口，仅有单账号凭据刷新规则的 Key 调用均返回 403 | 待 Docker | 未测 |
| 账号管理 / 批量选择 | 空选择只检查前 1,000 个 Gemini OAuth 账号；显式重复选择排第 1,001 的 Google One 账号，计入一次 | 待 Docker | 未测 |
| 账号管理 / Drive 查询失败 | 缺令牌时单账号返回 500 和 internal error，批次保留逐账号原因；Drive 返回 403 时批次展示状态码 | 待 Docker | 未测 |
| 账号管理 / 配额写回 | 模拟取得 2 TiB 配额后写入 Pro 和已用量；同 ID 的代理地址已改则返回 409；管理员会话撤销后保留上次写入值 | 待 Docker | 未测 |

开发检查已通过 `cargo fmt --all -- --check` 和默认、全特性配置的 `cargo check --workspace --all-targets --locked --offline -j 1`。复现用例为 `tier_refresh_selects_only_google_one_accounts_and_reports_individual_failures`、`drive_quota_retries_transient_failures_and_redacts_denials`、`quota_writeback_rechecks_the_original_proxy_and_operator`。Drive 通讯用例使用回环服务依次返回 503、200、403，数据库写回用例使用合成配额。原页面到 Drive 的完整流程待 Docker 验收。[HTTP 用例](../tests/auth_http/accounts.rs) · [Drive 用例](../src/accounts/gemini_oauth/discovery.rs) · 写回用例（旧路径 `src/accounts/gemini_oauth/tier_refresh.rs`）

**待 Docker 验收 · 账号批量刷新权限与部分失败。** 计划 3 组，通过 0，未测 3（0.0%）。项目交付 3/8（37.5%，剩 5），范围内后端 HTTP 路由匹配 748/751（99.6%，剩 3），全量重构后的 Docker 验收 0/2（0.0%，剩 2）。

| 模块与子模块 | 场景与预期 | 实际结果 | 状态 |
| --- | --- | --- | --- |
| 账号管理 / 批量刷新 | 完整管理 Key 提交同一账号两次和一个不存在的账号，返回共 3 项、成功 1、失败 1，错误指向缺失 ID，后续调用使用已轮换的令牌 | 待 Docker | 未测 |
| 账号管理 / 批量刷新准入 | 普通用户及仅有单账号刷新规则的 Key 提交同一入口，均返回 403 | 待 Docker | 未测 |
| 账号管理 / 批量刷新期间撤销 | 合成供应商收到刷新请求时撤销调用 Key，此账号未提交的新令牌不会写入，接口返回 401 | 待 Docker | 未测 |

本轮已通过 `cargo fmt --all -- --check` 和默认、全特性配置的 `cargo check --workspace --all-targets --locked --offline -j 1`。复现用例为 `grok_refresh_uses_the_rotated_token_across_account_actions` 和 `batch_refresh_counts_missing_rows_and_deduplicates_existing_accounts`。[合成供应商场景](../tests/auth_http/account_connection.rs) · [批次计数场景](../tests/auth_http/accounts.rs)

**待 Docker 验收 · OpenAI 已存账号刷新。** 计划 3 组，通过 0，未测 3（0.0%）。项目交付 3/8（37.5%，剩 5），范围内后端 HTTP 路由匹配 748/751（99.6%，剩 3），Docker 验收 0/2（0.0%，剩 2）。

| 模块与子模块 | 场景与预期 | 实际结果 | 状态 |
| --- | --- | --- | --- |
| OpenAI 账号 / 专属刷新权限 | 两种受限 Key 均返回 403；完整 Key 刷新仅含访问令牌的账号，在元数据查询失败时仍返回账号 ID，响应不含令牌原文 | 待 Docker | 未测 |
| OpenAI 账号 / 处理中撤销 Key | 在元数据请求期间撤销管理 Key，最终写回返回 401，旧密文保留，租约释放 | 待 Docker | 未测 |
| OpenAI 账号 / 刷新时客户端断开 | 取消已进入令牌交换的 HTTP 请求，同时刷新同账号返回 409；回环代理关闭后释放租约并保留旧密文 | 待 Docker | 未测 |

开发检查已通过 `cargo fmt --all -- --check`，以及默认和 `--all-features` 两种配置的 `cargo check --workspace --all-targets --locked --offline -j 1`。复现用例为 `openai_account_refresh_rechecks_the_key_and_keeps_an_inflight_grant_leased`。它使用本机代理和合成账号。成功轮换后的分步写入另见 `rotation_is_durable_while_optional_lookup_holds_the_lease`；两项都待 Docker 执行。[HTTP 场景](../tests/auth_http/accounts.rs) · [写回场景](../src/accounts/refresh/openai/tests.rs)

**待 Docker 验收 · 通用单账号刷新。** 本轮计划 3 组，通过 0，未测 3（0.0%）。项目交付 3/8（37.5%，剩 5），范围内 HTTP 路由匹配 748/751（99.6%，剩 3），重构后的 Docker 验收 0/2（0.0%，剩 2）。

| 模块与子模块 | 场景及预期 | 实际 | 状态 |
| --- | --- | --- | --- |
| 账号管理 / 刷新权限 | 仅有 OpenAI 调用方令牌权限返回 403；权限与资源命中不同规则、账号在组外及不存在均不能刷新，后两类目标均返回 404 | 待 Docker | 未测 |
| 账号管理 / 通用刷新结果 | 单组匹配的受限 Key 成功轮换后仅收到 ID 和状态，完整权限 Key 能读取 Grok 账号的运行诊断 | 待 Docker | 未测 |
| 账号管理 / 轮换期间变组 | 供应商接收刷新请求后将账号移出授权范围，返回 404，凭据密文保持原值，租约释放 | 待 Docker | 未测 |

本轮已通过 `cargo fmt --all -- --check` 及默认、全特性两种配置的 `cargo check --workspace --all-targets --locked --offline -j 1`。复现用例为 `grok_refresh_uses_the_rotated_token_across_account_actions`。其余平台的成功轮换、OpenAI 与 Antigravity 的隐私结果、超时、程序重启及旧库恢复仍待对应模块验收。[HTTP 用例](../tests/auth_http/account_connection.rs)

**待 Docker 验收 · Grok 刷新与自定义管理 Key。** 本轮计划 3 组，通过 0，未测 3（0.0%）。项目交付 3/8（37.5%，剩 5），后端 HTTP 路由匹配 748/751（99.6%，剩 3），重构后的 Docker 验收 0/2（0.0%，剩 2）。

| 模块与子模块 | 验收场景及预期 | 实际 | 状态 |
| --- | --- | --- | --- |
| Grok 授权 / 调用方令牌刷新 | 完整权限 Key 收到轮换结果，只有 OpenAI 令牌刷新权限的 Key 返回 403 | 待 Docker | 未测 |
| 账号管理 / 指定 Grok 账号刷新 | 完整权限 Key 更新凭据并取得账号资料，响应中无令牌；批量刷新及连通性检查可接续使用轮换后的凭据 | 待 Docker | 未测 |
| 账号管理 / 刷新期间撤销调用权限 | 在供应商接收请求后撤销 Key；原始令牌入口及指定账号入口均返回 401，账号凭据保持原值，租约清除 | 待 Docker | 未测 |

本轮已通过 `cargo fmt --all -- --check` 和默认、全特性两种配置的 `cargo check --workspace --all-targets --locked --offline -j 1`。复现用例为 `grok_refresh_uses_the_rotated_token_across_account_actions`。供应商由本地测试服务模拟，通过请求到达与释放信号确定撤销时机。全量回归及旧库恢复均在后端完成后启动。[HTTP 场景](../tests/auth_http/account_connection.rs)

**待 Docker 验收 · 旧备份行字段。** 计划 4 组，通过 0，未测 4（0.0%）。项目交付 3/8（37.5%，剩 5），HTTP 路由匹配 748/751（99.6%，剩 3），Docker 验收 0/2（0.0%，剩 2）。

| 模块与场景 | 预期 | 实际 | 状态 |
| --- | --- | --- | --- |
| 账号管理 / 混合备份预检、应用、重试及导出 | 两个账号关联同一代理，缺失代理的账号按行失败；导出保留凭据及扩展键大小写。与已知键冲突的拼写拒绝整包 | 待 Docker | 未测 |
| 代理管理 / 两个入口混合字段及空行 | 合法代理写入，空值按对应字段校验；重复已知字段返回 400 | 待 Docker | 未测 |
| 账号管理 / 旧回执 | 命中旧 Rust 有歧义的代理自动键或显式键时返回 409；迁入的 Go 回执忽略未知顶层扩展，预检回滚，正式提交可重试 | 待 Docker | 未测 |
| 来源绑定 / 原始文件与分组 | 混合拼写按原字节核验摘要；分组冲突回滚，修复后预检与写入匹配 | 待 Docker | 未测 |

开发检查已通过 `cargo fmt --all -- --check` 和默认、全特性两种配置的 `cargo check --workspace --all-targets --locked --offline -j 1`。复现入口为[账号 HTTP 用例](../tests/auth_http/accounts.rs)和[代理 HTTP 用例](../tests/auth_http/proxies.rs)。下一轮功能测试在后端重构完成后执行。

**待 Docker 验收 · Live 控制连接的授权来源。** 本轮 3 组场景，通过 0，待测 3（0.0%）。项目交付 3/8（37.5%，剩 5），HTTP 方法与路径匹配 748/751（99.6%，剩 3），重构后 Docker 验收 0/2（0.0%，剩 2）。[主机模式用例](../src/personal_keys/gateway/live/origins.rs) · [控制入口场景](../tests/auth_http/embeddings.rs)

已通过 `cargo fmt --all -- --check` 及默认、全特性两种配置的 `cargo check --workspace --all-targets --locked --offline -j 1`。

| 模块与场景 | 预期 | 实际 | 状态 |
| --- | --- | --- | --- |
| Live / 控制台域名范围及端口 | 命中范围并符合端口时通过来源校验；范围外或端口不同返回 403 | 待 Docker | 未测 |
| Live / 配置顺序 | 跳过无效 URL；跨来源请求仅能命中首个无效主机模式之前的规则。同源请求可继续握手 | 待 Docker | 未测 |
| Live / IPv6 与两个重连入口 | 显式 IPv6 地址与端口按字面匹配；两个控制入口均先验证通话归属。缺少上游控制传输时预期握手后关闭 | 待 Docker | 未测 |

**待 Docker 验收 · 管理员账号授权会话。** 共 3 组场景，通过 0，待测 3（0.0%）。项目交付 3/8（37.5%，剩 5），HTTP 路由匹配 748/751（99.6%，剩 3），重构后的 Docker 验收 0/2（0.0%，剩 2）。[清理场景](../src/accounts/oauth_expiry.rs) · [服务启动入口](../src/main.rs) · [Grok 回调场景](../tests/auth_http/grok_oauth.rs)

已通过 `cargo fmt --all -- --check`，以及默认和全特性配置的 `cargo check --workspace --all-targets --locked --offline -j 1`。已在内存空表上编译三类会话的扫描与删除 SQL，SQLite 查询计划均使用原到期索引。

| 模块与场景 | 预期 | 实际 | 状态 |
| --- | --- | --- | --- |
| Grok / 遗留多批过期会话 | 容器启动后无需再次申请授权，过期会话及过期的一次性兑换标记均被清除；有效会话及有效期内的已用标记保留 | 待 Docker | 未测 |
| Gemini、Antigravity / 会话到期时正在兑换 | 拒绝新的回调，保留有效交换租约；租约到期后可清理遗留记录 | 待 Docker | 未测 |
| 后台任务 / 定时重扫与重启 | 扫描仅处理到期记录，重扫结果稳定；已过期回调仍按原接口报错 | 待 Docker | 未测 |

**待 Docker 验收 · Live 历史用量和终态回执。** 本轮准备 3 组场景，通过 0，待测 3（0.0%）。项目交付 3/8（37.5%，剩 5），HTTP 路由匹配 748/751（99.6%，剩 3），重构后的 Docker 验收 0/2（0.0%，剩 2）。[补关及试算场景](../src/bin/easyapi-users/live_cache/identities.rs) · [0452 升级场景](../tests/session_upgrade.rs)

已通过 `cargo fmt --all -- --check` 及默认、全特性两种配置的 `cargo check --workspace --all-targets --locked --offline -j 1`。在空的内存 SQLite 表结构上编译补关及试算查询，`EXPLAIN QUERY PLAN` 显示两者均按请求标识查 `legacy_live_usage_request_lookup`。

| 模块与场景 | 预期 | 实际 | 状态 |
| --- | --- | --- | --- |
| Live 已扣费通话 / 候选库有第二条用量 | 同 Key 重复 Live、同 Key 普通用量、其他 Key 的 Live 用量均使整批回滚。清除冲突后可重跑；其他 Key 的普通用量可以保留 | 待 Docker | 未测 |
| Live 未决通话 / 仅有用量的费用试算 | 前述三种冲突各只计一次待核对，不累计预计费用；仅其他 Key 的普通用量保留原报价 | 待 Docker | 未测 |
| 迁移恢复 / 从 0452 升级 | 原有同请求的两条历史行均可查，短标识保留在历史表，行数及归属一致 | 待 Docker | 未测 |

**待 Docker 验收 · 备份包头、空行与旧回执。** 格式检查及默认、全特性的全目标离线锁定依赖编译通过。本轮准备 3 组场景，通过 0，待测 3（0.0%）。项目交付共 8 项，完成 3，剩余 5（37.5%）。范围内 HTTP 方法与路径共 751 项，匹配 748，剩余 3（99.6%）。重构后的 Docker 验收共 2 项，完成 0，剩余 2（0.0%）。[账号与代理入口用例](../tests/auth_http/proxies.rs) · [Go 回执预检与重试](../tests/auth_http/accounts.rs)

| 模块与场景 | 预期 | 实际 | 状态 |
| --- | --- | --- | --- |
| 账号及代理管理 / 混合包头、有效记录与 null 行 | 有效代理创建一次，空代理按原序号提示缺少协议；账号页同时接收独立有效账号、按原序号报告空账号 | 待 Docker | 未测 |
| 两个导入入口 / 列表为空值、重复声明、未知类型和版本、元数据类型错误 | HTTP 400，整包拒绝 | 待 Docker | 未测 |
| 账号管理 / 原 Go 回执重放 | 大小写混合包头及非空导出元数据命中原指纹，预检成功回执与可重试回执；正式提交后重试可读取原结果 | 待 Docker | 未测 |

**待 Docker 验收 · Live 压缩建会请求。** 已通过 `cargo fmt --all -- --check` 和默认、全特性两种配置的 `cargo check --workspace --all-targets --locked --offline -j 1`。按固定上游准备以下 4 组场景，通过 0，待测 4（0.0%）。项目交付共 8 项，完成 3，剩余 5（37.5%）。HTTP 方法与路径共 751 项，匹配 748，剩余 3（99.6%）。Docker 验收共 2 项，完成 0，剩余 2（0.0%）。[双入口 HTTP 场景](../tests/auth_http/embeddings.rs) · 解压边界用例（旧路径 `src/personal_keys/gateway/live/encoded_offer.rs`）

| 模块与场景 | 预期 | 实际 | 状态 |
| --- | --- | --- | --- |
| Live / 普通 Key 与模型转发 Key | 两个入口收到同一 gzip 请求。普通 Key 返回 JSON 格式错误；配置模型转发的 Key 解压后返回对应的模型校验结果 | 待 Docker | 未测 |
| Live / JSON 与 multipart | 四种编码均能还原请求；已停用的模型被拦截，合法请求到达设备能力检查。Docker 中无设备能力时返回 503，通话和扣费记录均为零 | 待 Docker | 未测 |
| Live / 损坏的压缩流、未知编码、传输超限 | 读取失败返回 400，分块上传超过网关限制返回 413 | 待 Docker | 未测 |
| Live / 解压后大小限制 | 单个数据流与串接的 gzip、zstd 帧累计计算大小，等于上限时成功，多一字节时返回 413 | 待 Docker | 未测 |

**待 Docker 验收 · Live 跨 Key 回执。** 在隔离的旧站 PostgreSQL、Redis 与候选 SQLite 上复用现有迁移场景。开发检查已通过 Rust 格式检查、默认与全特性的离线全目标编译，以及 Docker 场景脚本的 Python 语法检查。计划 4 项，通过 0，待测 4（0.0%）。[成对源库场景](../scripts/legacy_candidate_fixture.py) · [安装与重试用例](../src/bin/easyapi-users/live_cache/identities.rs) · [升级用例](../tests/session_upgrade.rs)

| 模块与场景 | 预期 | 实际 | 状态 |
| --- | --- | --- | --- |
| Live 迁移 / 仅其他 Key 有归档回执 | 即使该 Key 没有用量行，也将原通话从可报价项移到待核对项 | 待 Docker | 未测 |
| Live 迁移 / 本 Key 已入账，另一把 Key 有热表回执 | 报告一笔跨 Key 通话，保留未决资料和租约。清除合成冲突后重跑可补关 | 待 Docker | 未测 |
| 候选库 / 安装与试算 | 安装时新增异 Key 回执使整批补关回滚。重跑复核。旧未决资料在同 Key 或异 Key 出现回执时均跳过报价 | 待 Docker | 未测 |
| 数据库 / 0451 至 0452 | 两把 Key 使用相同请求标识的既有回执均保留，可经新索引查到 | 待 Docker | 未测 |

**待 Docker 验收 · Grok 独立搜索。** 计划核对四组场景。① 两类搜索及四个入口在零余额下按次计量，分别比对开启、关闭 Key 窗口时的用量、钱包与 Key 总额度。② 模拟首个上游限流后换账号，检查初始价格及标准模式 RPM；用同一条命中规则的查询验证审核拦截与窗口已满的返回顺序。③ 在写入费用事件时中断后，以标准模式重开并恢复两次，核对是否只写一次窗口用量。④ 从 0450 升级，核对两类旧请求的钱包预留。已通过 `cargo fmt --all -- --check`，以及默认和全特性两种配置的 `cargo check --workspace --all-targets --locked --offline -j 1`。功能场景共 4 组，通过 0，待运行 4（0.0%）。[HTTP 场景](../tests/auth_http/grok_search.rs) · [升级场景](../tests/session_upgrade.rs)

**待 Docker 验收 · Grok 语音简易模式。** 计划核对四项。① TTS、STT 在零余额下完成、同一提供方请求 ID 重试只计一次。② Realtime 只计有音频且正常结束的会话。上述两项各覆盖启用和关闭 Key 窗口两种配置，并核对钱包余额。③ 在 TTS 计量后中断入账，以标准模式重启并运行两次恢复，预期沿用原窗口策略且无钱包扣款。④ 从 0449 升级，旧语音回执应继续占用标准模式的钱包预留。已通过 Rust 格式检查及锁定依赖的离线工作区编译，涵盖全部目标、默认和全特性两种配置。当前 4 项均未测，通过 0，待运行 4（0.0%）。[HTTP 与恢复用例](../tests/auth_http/grok_speech.rs) · [WebSocket 用例](../tests/auth_http/grok_realtime.rs) · [升级用例](../tests/session_upgrade.rs)

**待 Docker 验收 · 普通账号备份预检。** 计划复用账号 HTTP 用例核对三组场景。① OpenAI、Gemini 与无效代理引用混合导入，预期逐行计数与正式提交一致，同键重放、异载冲突及普通用户权限符合原接口。② 迁入 Go 成功和可重试回执，预期预检回滚回执与账号变更，写入中断后可重试。③ 严格模式无幂等键可预检，正式提交仍需幂等键。已通过 Rust 格式检查及锁定依赖的离线全工作区、全目标编译（默认与全特性两种配置）。这三组功能场景总数 3，通过 0，待运行 3（0.0%）；Docker 验收总数 2，完成 0，剩余 2（0.0%）。[HTTP 用例](../tests/auth_http/accounts.rs)

**待 Docker 验收 · 已入账 Live 通话缺少原入口组。** 复用迁移器的 `interleaved_calls_survive_rewind_and_rollback`，并增加 0448 升级场景。开发检查已通过 `cargo fmt --all -- --check` 和默认、全特性的 `cargo check --workspace --all-targets --offline --locked -j 1`。项目交付完成 3/8、余 5（37.5%），HTTP 路由匹配 748/751、余 3（99.6%），Docker 验收完成 0/2、余 2（0.0%）。[迁移用例](../src/bin/easyapi-users/live_cache/identities.rs) · [升级用例](../tests/session_upgrade.rs)

| 模块与场景 | 预期 | 实际 | 状态 |
| --- | --- | --- | --- |
| Live 迁移 / 原入口组未导入或源映射缺组 | 5 笔已入账通话完成补关，其中 3 笔写独立关闭记录。分别覆盖目标缺组、源缺组及安装时已超过 24 小时保留期。无控制入口时保留原用量 ID，源缺组的保留 NULL | 待 Docker | 未测 |
| Live 迁移 / 已收款通话的租约 | 缺少目标组的通话释放账号和用户各 1 个名额，与其他通话共享的 Key 名额仍在。全部已入账通话共释放 5 个名额 | 待 Docker | 未测 |
| Live 迁移 / 计费分组不符或关闭记录写入中断 | 更换候选用量的计费分组，或改写刚入库的关闭时间，本批回滚。恢复证据后重跑只写一份关闭记录 | 待 Docker | 未测 |
| 数据库升级 / 0448 遗留未决收款证据 | 升级后原加密资料一致，控制映射和独立关闭记录均为零 | 待 Docker | 未测 |

**待 Docker 验收 · 迁入待付充值单。** 本轮已通过 `cargo fmt --all -- --check`，以及默认和全特性的 `cargo check --workspace --all-targets --locked --offline -j 1`。以下场景已编译，待后端完整重构后在本地 Docker 执行。项目交付 8 项，完成 3、剩余 5（37.5%）。范围内 HTTP 路由 751 项，匹配 748、剩余 3（99.6%）。Docker 验收 2 项，完成 0、剩余 2（0.0%）。[五渠道订单用例](../tests/auth_http/payment_config.rs) · [Stripe 签名回调用例](../tests/auth_http/stripe_webhook.rs)

| 模块与场景 | 预期 | 实际结果 | 状态 |
| --- | --- | --- | --- |
| Stripe / 日元充值 | 对 3 日元订单拒收不符的 300 日元回执。两次并发通知只记一笔，之后改用另一渠道交易号应被拒绝 | 待执行 | 未测 |
| 支付宝 / 空快照 | 唯一渠道确认收款后写回真实交易号。重送时只有一笔付款审计和一笔充值 | 待执行 | 未测 |
| 微信支付 / 历史快照缺币种 | 依订单人民币币种及受信商户确认付款，并发回调只入账一次 | 待执行 | 未测 |
| Airwallex / 科威特第纳尔 | 对 3.00 订单拒收 3.00050001，接受 3.0005，保留实际金额。重复送达只入账一次 | 待执行 | 未测 |
| 易支付 / 会员取消旧支付宝方式订单 | 按历史实例查到已付，取消返回 already_paid，记录实际交易号并完成充值 | 待执行 | 未测 |
| 后台到期 / 未付款充值单 | 原实例查单确认未付，订单转 EXPIRED，只写一次到期审计，充值流水和钱包释放均为零 | 待执行 | 未测 |

**未测 · 订单管理 / 迁入充值单重试。** 在本地 Docker 使用合成已付款订单，从管理员的重试入口执行 `imported_recharge_resumes_after_source_principal_and_skips_redeemed_vouchers`。[HTTP 用例](../tests/auth_http/payment_config.rs)

| 场景 | 预期 | 实际结果 | 状态 |
| --- | --- | --- | --- |
| 旧本金流水为 10，但幂等键与订单不符 | 返回 409，订单和钱包保留待核状态 | 待 Docker 执行 | 未测 |
| 修正幂等键，在写入完成状态前中断 | 新增赠金流水和批次一起回滚，可再次重试 | 待 Docker 执行 | 未测 |
| 两次并发重试同一笔，本金 10 已入账，赠金 2 尚未发放 | 一次成功、一次已完成；本金仍为 10，赠金为 2，累计充值为 12，仅新增一条流水和一个批次 | 待 Docker 执行 | 未测 |
| 旧订单使用未拆分的积分字段，充值码已由订单用户核销，原站已有返利与成功审计 | 只完成订单并记录本次重试，钱包金额不变，返利仍为一笔 | 待 Docker 执行 | 未测 |

本次开发检查已通过 Rust 格式检查及默认、全特性的全工作区全目标锁定依赖离线编译。以上四项仍待 Docker 执行。

**未测 · Live 迁移恢复 / 未决通话的费用试算。** 在本地 Docker 的迁移恢复轮次复用 `interleaved_calls_survive_rewind_and_rollback`，按同一笔两分钟的合成通话核对下列预期。[已有场景](../src/bin/easyapi-users/live_cache/identities.rs)

| 场景 | 预期 | 实际结果 | 状态 |
| --- | --- | --- | --- |
| 可用余额分别为 0.10、0.01，连续读取两次 | 钱包与 Key 各计 0.4375、0.49；账号额度均为 0.125；简单模式开启窗口时均为 0.375。余额与个人已用额度维持原值 | 待 Docker 执行 | 未测 |
| 标准组带有效订阅 ID，比较选中动态规则与固定价 | 动态规则下钱包及订阅各计 0.49，固定价下仅钱包计 0.375 | 待 Docker 执行 | 未测 |
| 订阅到期，初始费为零，动态费用为 0.5 | 普通模式整笔无法入账，钱包、订阅、Key 与账号增量均为零；简单模式窗口为零 | 待 Docker 执行 | 未测 |
| 订阅到期，初始费为 0.25，动态费用舍入为零 | 普通模式订阅增量为零、账号额度为 0.125；简单模式窗口为 0.25 | 待 Docker 执行 | 未测 |

**未测 · Live 切换时逐笔核对已结算通话。** Docker 迁移恢复轮次使用两笔已结算、尚未关闭的合成通话，一笔实收为零，一笔实收 0.14。先修改候选用量行实收，再单独替换另一笔的去重指纹；两次均应中止并回滚本批补关。恢复原数据后应补关两笔，其中一笔实收为零，且仅释放确属原通话的名额。源端带有 Token 或图片计数的记录应保留待核对。实际结果待 Docker。[中断与重跑用例](../src/bin/easyapi-users/live_cache/identities.rs) · [源端判定](../src/bin/easyapi-users/live_cache.rs)

**未测 · 微信退款查单与补提。** 使用独立的历史回执号和原请求号，分别核对查询路径、补提退款号和回执匹配。省略原请求号且金额为 0.05 元时，补提编号后缀应为 refund-005。实际结果待 Docker。[编号及回执用例](../src/user_directory/payment_orders/wxpay/tests.rs)

**未测 · 本地工单在审批与派发之间更换支付商户。** 在 Docker 从管理员退款审批入口使用合成支付宝配置。① 审批时商户一致，插入退款预留后立即替换商户，预期退款 FAILED、工单 PENDING_ADMIN、订单 REFUND_FAILED 并释放一次积分。② 首次派发未取得回执，再更换商户，连续两次查单应返回 503、订单维持 REFUND_PENDING、释放次数为零。③ 恢复用例模拟查询失败、过期回执及终态结算中断，重启重试后只核销一次并记一次完成事件。实际结果待执行。[HTTP 审批场景](../tests/auth_http/stripe_webhook.rs) · [恢复场景](../src/user_directory/payment_orders/ticket_refund/dispatch.rs)

**未测 · 关闭旧退款工单时核对实际渠道。** 在 Docker 用三份合成配置分别重现支付宝应用不符、微信支付缺少必填项、Airwallex 币种不符。每种各准备一笔 RESERVED 和一笔 PENDING 退款，每笔冻结 2 积分。预期前三笔首次提交前失败并各释放一次，后三笔关单返回 503、工单仍在处理中，最终可用和冻结积分各为 6。实际结果待执行。[工单 HTTP 用例](../tests/auth_http/support_tickets.rs)

**验收范围调整。** Docker 功能回归移出 Anthropic 专属上游场景。混合场景保留其他平台和共享接口的预期与断言，旧快照的迁移对账继续执行。此次范围变更未执行功能测试。[当前交付范围](rewrite-plan.md#项目交付进度)

**未测 · 迁入退款并发恢复。** Docker 计划包括三项场景。① 延迟渠道响应，同时从后台、管理订单和退款工单查同一笔退款，认领有效期间只应看到一次出站操作。模拟进程中断、到期接手及前一请求迟到，应保留新认领的结果。② 首次提交丢失回执后，核对退款 PENDING、订单 REFUND_PENDING 和仍冻结的 2 积分。后续查询失败可手动再查，最终确认时资金结算一次。③ 对已提交的易支付退款，从订单查单及工单关闭入口均应收到 400 REFUND_QUERY_UNSUPPORTED，订单和工单状态保持原值。实际结果待 Docker。[恢复及账务用例](../src/user_directory/payment_orders/imported_refund.rs) · [订单与工单 HTTP 用例](../tests/auth_http/support_tickets.rs)

**未测 · 旧充值订单的退款渠道。** Docker 功能回归从管理员退款工单审批进入：仅保存易支付实例 ID、旧渠道列为微信时，用原实例核对商户，确认不支持退款查询时应记录 REFUND_RECOVERY_UNSUPPORTED，冻结积分只释放一次。会员报价遇实例缺失、两处实例冲突或快照渠道不符应返回 403。迁移演练另核对已提交退款首次查询后重启，变更渠道或币种应中止，恢复原绑定后可继续结算且保留首次提交时间。实际结果待执行。[HTTP 用例](../tests/auth_http/stripe_webhook.rs) · [恢复及中断用例](../src/user_directory/payment_orders/imported_refund.rs)

**未测 · Live 关闭恢复与已归档身份。** Docker 迁移恢复轮次使用配对源副本，构造已扣费后换组、原组归档，以及扣费后删除 Key 两种通话。预期各补关一次，关闭记录保留原组及 Key，只有同一身份、同一租约的名额可释放。另以删除早于用量、冻结归属不匹配和同一归档身份下尚未扣费的开放通话核对拒绝路径；重跑后对账余额和回执数。实际结果待执行。[回执判定](../src/bin/easyapi-users/live_cache.rs) · [候选库回滚与名额用例](../src/bin/easyapi-users/live_cache/identities.rs)

**未测 · 迁入订阅到期、迟到付款及 0448 升级。** 本轮已通过 `cargo fmt --all -- --check` 及默认和全特性的 `cargo check --workspace --all-targets --locked --offline`。三个场景均已编译，执行结果待 Docker。

| 模块与场景 | 预期 | 实际 | 状态 |
| --- | --- | --- | --- |
| 订单到期 / 全钱包冻结 | 模拟系统审计写入失败，保持 PENDING、库存冻结 1、钱包可用 1 与冻结 5。恢复后并发重跑，两次调用仅一次改变状态，库存冻结归零、钱包可用 6、释放流水和审计各一笔 | 待执行 | 未测 |
| 易支付 / 混合付款的迁入订阅 | 启动后台工作线程，模拟已绑定渠道的首次查单返回 503，按固定版完成本地到期后可用充值从 2 变为 7、库存冻结 1 变为 0。宽限期内并发两次会员查单确认已付，最终可用充值 2、套餐余量 1，释放、补扣、发卡各一次，操作人显示 system 的过期审计仅一笔 | 待执行 | 未测 |
| 数据升级 / 0447 已有取消释放 | 旧流水逐字段对账，保留原取消关联。待付单不能直接记到期释放；到期后可记一次，持有状态为 released | 待执行 | 未测 |

[到期与回滚用例](../src/user_directory/payment_orders/expiry/tests.rs) · [会员查单用例](../tests/auth_http/payment_config.rs) · [0447 升级用例](../tests/session_upgrade.rs)

**未测 · Stripe、Airwallex 旧订阅与取消。** Docker 计划包含以下场景，当前只有用例源码和编译检查。

| 模块与场景 | 预期 | 实际结果 | 状态 |
| --- | --- | --- | --- |
| Stripe 日元归档订阅 | 错签、300 日元对 3 日元订单均不发放。3 日元到账后模拟发放中断，会员核验可恢复，重送只发一张卡 | 待 Docker | 未测 |
| Airwallex 科威特第纳尔订阅 | 错商户、错币种及 3.011 对 3.00 均不发放。并发回执 3.005 只发一份权益，审计记录 3.005 | 待 Docker | 未测 |
| 易支付旧订阅取消 | 会员取消已付单返回 `already_paid` 并可核对权益；管理员取消未付单只写一次取消记录。没有渠道可查但有付款证据的旧单保留待付 | 待 Docker | 未测 |
| 未到期订单后台核验 | 按创建时间处理最多 20 笔支付宝或微信方式订单；到期、已取消及其他方式应跳过。核验不会主动关单 | 待 Docker | 未测 |

复现入口见 [Stripe HTTP 场景](../tests/auth_http/stripe_webhook.rs)、[Airwallex 与易支付 HTTP 场景](../tests/auth_http/payment_config.rs)、[取消证据冲突](../tests/auth_http/payment_orders.rs) 和 [后台筛选](../src/user_directory/payment_orders/expiry/tests.rs)。各渠道直接查询、并发取消与回调、20 笔上限和后台超时还需在 Docker 验收。

**未测 · 官方支付宝、微信支付与归档恢复。** 计划用合成商户密钥从真实 HTTP 入口执行两组场景。支付宝从源站已归档订单开始，只凭唯一渠道匹配：错误签名应返回 400，付款落库中断应保留原删除时间。到账后注入发放中断，预期重新可见且状态 PAID；会员核验完成发放，重送签名回调时只保留一笔到账和一张卡。微信支付使用仅在快照中指定实例的订单，由管理员归档；无效签名后仍隐藏，两次并发有效回执均成功，只恢复一笔归档审计和一份权益。两组均核对账户没有充值入账。另以 0446 旧库核对升级后只在渠道查询中找到源端及本地归档的取消订单。实际结果未测。直接向两家渠道主动查单、冲突渠道目录和恢复后重跑待 Docker 验收。[HTTP 场景](../tests/auth_http/payment_config.rs) · [数据库升级场景](../tests/session_upgrade.rs)

**未测 · 易支付回调及会员查单。** Docker 计划使用模拟渠道确认 3 元已付。① EUR 或 USD 来源与人民币渠道冲突，预期保留待付；现有 HTTP 夹具使用 USD。② 已超宽限期的 EXPIRED 单重送回执两次，预期两次迟到审计、零发放。③ 已取消且原币种为空的订单预期恢复并直接开通，重复回调只产生一次到账和一次发放。④ 会员查单确认另一笔 CNY 订单时预期排队，显示币种仍为空，自动路径的管理员重试审计为零。迁入旧候选仅有快照、二者均缺失、令牌返回页和中断恢复仍待 Docker 验收。实际结果未测。[HTTP 场景](../tests/auth_http/payment_config.rs) · [投影场景](../src/bin/easyapi-users/payment_orders/projection.rs)

**未测 · 迁入订阅失败处置。** 管理员在分组停用时重试已付款全钱包订单，注入失败状态写入中断，预期仍为 PAID、库存冻结 1、钱包冻结 5。撤掉中断后，预期返回 500，详情标记 FAILED 并有失败原因和两项审计；可用充值 2 → 5、赠金 0 → 2，库存总量保持 2、冻结 1 → 0。恢复分组重试后仍为一笔释放流水，无新权益。混合付款排队冲突返回 409，预期钱包不变、库存释放；解除冲突且重试成功后库存总量 2 → 1。另核对 0445 捕获与补扣流水升级后的订单、冻结、用户和金额。实际结果待 Docker 验收。[HTTP 场景](../tests/auth_http/payment_config.rs) · [升级场景](../tests/session_upgrade.rs)

**未测 · 迁入订阅首次开通、排队及钱包流水。** Docker 计划通过管理员重试和会员激活入口执行三条路径。① 冻结充值 3、赠金 2 时，预期只扣冻结、直接开通、发卡 2 张。② 原冻结已释放，可用充值 2、赠金 1，混合付款需补扣 5 时，预期平台排队冲突返回 409 并回滚；解除冲突后扣赠金 1、充值 4，充值余额为 −2。③ 已有同键历史扣款时，预期修复旧待激活记录的卡数与期限，保持余额，摘要冲突返回 503。后两条受理时卡数为零，会员确认激活后发 2 张、有效期 7 天。每条注入完成写入失败、并发重试，核对订阅期限、钱包、库存及成功审计。另验 0444 的在途冻结原样升级和备份恢复。实际结果待本地 Docker。[履约用例](../tests/auth_http/payment_config.rs) · [升级用例](../tests/session_upgrade.rs)

**未测 · 管理员重试迁入订阅订单。** Docker 计划覆盖库存仍冻结和库存已释放两类订单。预期普通用户返回 403，迁入清单来源冲突时返回 503，已释放且售罄时返回 409。注入订单完成写入失败后，预期库存、补卡、分配审计一起回滚，人工重试审计保留。恢复后并发两次重试应返回 200 和 400，库存从 2 减为 1、冻结归零、原订阅到期时间不变，两张卡的有效期从原订阅开始计算。另核对已扣钱包的金额及用户、待激活权益延迟发卡、已有成功审计的通知去重、无限库存、0443 带冻结升级与恢复。实际结果待本地 Docker。[管理员接口用例](../tests/auth_http/payment_config.rs) · [库存升级用例](../tests/session_upgrade.rs)

**未测 · 下单后通知语言与履约回滚。** 使用已有订阅购买夹具，从旧英文偏好开始提交带 `fr,zh-Hant;q=0.4,en;q=0.9` 的订单。预期首次履约失败时订单写入回滚，用户和邮箱两项偏好均为 `zh`。随后模拟语言写入失败，两笔并发购买争抢一份库存，预期一笔成功、一笔售罄。充值邮件夹具核对中文主题、用户偏好缺失时的邮箱回退和已送达记录的去重。实际结果待本地 Docker 验收。[订阅下单场景](../tests/auth_http/payment_config.rs) · [充值邮件场景](../src/user_directory/payment_orders/notice/tests.rs)

**未测 · 微信充值授权、限额和 H5 拒付。** 计划在本地 Docker 用合成商户及 1 笔待支付订单，从微信内浏览器申请 6 元充值。预期待支付上限为 1 或当日额度为 5 元时，首次均返回公众号授权入口。带签名续接令牌重试分别返回 429 和 `TOO_MANY_PENDING`、`DAILY_LIMIT_EXCEEDED`，订单数维持 1。旧退款订单的日期索引设为待回填后，预期剩余额度仍为 1.20。H5 商户未获授权时预期返回 503、`WECHAT_H5_NOT_AUTHORIZED` 和原页面提示动作，其他支付错误沿用通用提示。实际结果待 Docker 功能回归。[下单及旧记录场景](../tests/auth_http/payment_config.rs) · [H5 场景](../src/user_directory/payment_orders/wxpay/tests.rs)

**未测 · Live 控制状态导入与 0442 升级。** 计划核对合成候选库的四类源状态、按回执补关后的原状态和未安装记录的排除。升级场景含缺少归档、用户不符、通话摘要未经验证、来源不符和归档认证失败。预期可核实的旧代理记录在分批恢复和二次启动后仍为 `proxy`，其余资料不足的映射保留 NULL。实际结果待 Docker 迁移恢复轮次记录。[导入回读](../src/bin/easyapi-users/live_cache/identities.rs) · [重启场景](../src/personal_keys/gateway/live/source_controller.rs) · [旧库夹具](../tests/session_upgrade.rs)

**未测 · 旧 Live 通话的动态价格。** 同一通话基础费用 0.25、账号用量 0.20、初始报价 0.375。冻结方案的回退倍率为 2，选中的规则打五折，个人剩余额度为 0.05。钱包可用 0.10 时，预期客户价格 0.43750000、使用个人额度 0.05000000；钱包可用 0.01 时，预期分别为 0.49000000 和 0.00800000。各重复预检两次并核对钱包与规则计数。订阅通话预期价格 0.50000000，未选中动态规则预期价格 0.37500000，两项个人额度消耗均为零。实际结果待本地 Docker 迁移演练。开发阶段已通过 Rust 格式检查、默认及全部特性的全目标离线编译检查和 Python 夹具语法检查。[候选库场景](../src/bin/easyapi-users/live_cache/identities.rs) · [配对快照入口](../scripts/legacy_candidate_fixture.py)

**未测 · OpenAI 高级调度的抢槽预算和等待账号。** 66 个账号按优先级和成本排序，Top-K 设为 1。快照显示全部有空位，实际前 64 个槽已占。预期第 65 个账号成为等待目标且没有预占。将首个账号标为已知满载后，预期跳过该账号，对后续 63 个账号取槽失败，第 65 个账号取槽成功；释放后在途数归零。将 Top-K 改为 66，按加权抽样顺序占住前 65 个账号，预期可取得最后一个槽。另用 31 个订阅账号和 5 个普通账号，在订阅池连续两次各花费 31 次尝试，再由普通池花费最后 2 次，预期等待第 3 个普通账号。Docker 回归同时复用 Embeddings 成本排序、Alpha Search 单账号等待和 Responses WebSocket 首帧复核用例，检查接手名额后的扣费、等待数及取消释放。功能未测；已通过 Rust 格式检查及默认、全部特性的锁定离线全目标编译检查。[抢槽场景](https://github.com/AsukaCC/EasyApi/blob/171bb0b5bf23b28e8f85991cce2bef42f3a60e94/src/accounts/openai_ws/advanced.rs) · [Embeddings 成本排序](../tests/auth_http/embeddings.rs) · [HTTP 等待](../tests/auth_http/alpha_search.rs) · [WS 复核](../tests/auth_http/responses_ws.rs)

**未测 · Grok 免费 OAuth 新选号与旧账号用量。** 用映射至免费账号的旧记录合计 475,000 Token，首次选号预期可用，后台读取后预期改选 API Key。将旧记录移出 24 小时窗口并令缓存过期，预期恢复选择免费账号。再令两份用量清单的来源不一致，预期统计读取失败且账号仍可参与新选号。实际结果待本地 Docker 功能回归。开发阶段已通过 Rust 格式检查，以及默认特性和全部特性的全目标离线编译检查。[可复现的选号场景](../src/accounts/grok_quota/free.rs) · [配置场景](../src/gemini_config/grok_free_quota.rs)

**未测 · Live 每分钟客户价与每通账号价。** 两分钟的旧通话按转发模型每分钟 0.125、客户倍率 1.5 试算，预期客户金额 0.37500000。原模型的账号统计每通 0.4、账号倍率 0.5，预期账号金额 0.20000000。追加一通无匹配规则且账号倍率为负的旧通话，账号侧合计应为 0.32500000。配对快照另核对影子账号的每分钟基础价及倍率。实际结果待 Docker 演练。[候选库场景](../src/bin/easyapi-users/live_cache/identities.rs) · [配对快照夹具](../scripts/legacy_candidate_fixture.py)

**未测 · OpenAI 高级调度的订阅账号释放与普通账号占用。** 两个账号的物理并发均为 1，负载因子均为 4。初选时订阅账号已满，两次采样之间释放该槽并占用普通账号。预期最终选中订阅账号，普通账号负载为 25% 且物理槽已满。同一用例核对本人持槽、持久占用和 Live 名额在负载计算中的关系。实际行为待 Docker 功能回归。[确定性调度场景](https://github.com/AsukaCC/EasyApi/blob/171bb0b5bf23b28e8f85991cce2bef42f3a60e94/src/accounts/openai_ws/advanced.rs)

**未测 · OpenAI 利润控制下的会话换号与恢复。** 在已有计数、Messages、Chat 和 Responses 共用会话的场景中，追加四次 Chat，依次触发原账号超限、费率恢复、绑定到期、当前账号停用。预期实际选号为替代、原有、替代、原有账号，每次一笔相符的扣款。超限时两个绑定期限保留，原账号再次接单时续期；加上原六次付费调用，共十笔用量、四条绑定。原生 WS 的分组切换场景另核对复用空闲连接时，替代账号产生用量且保留已超限账号的绑定和原期限。实际选号、账务和连接行为待本地 Docker 验收。本轮已通过 Rust 格式检查，以及默认和全特性的离线全目标编译检查。[HTTP 场景](../tests/auth_http/chat_completions.rs) · [WS 场景](../tests/auth_http/responses_ws.rs)

**未测 · Live 迁移的通话编号与零价订阅报价。** 配对快照中移除一通已入账、待补关通话的编号，预期待核对数增加 1、补关 0 通、释放 0 项。候选库用例另提供与摘要不符的编号，核对账务归档与控制映射，并覆盖事务回滚。用同一份已到期订阅试算四通一分钟的通话，均省略语音单价。客户倍率缺失和 null 时预期两笔零价，倍率 2 时预期一笔 0.10000000 归入失效订阅，格式错误时预期一笔资料不足。实际结果待本地 Docker 验收。[配对快照](../scripts/legacy_candidate_fixture.py) · [候选库用例](../src/bin/easyapi-users/live_cache/identities.rs)

**未测 · Alpha Search 在两种传统调度配置下的选号与扣款。** 两个同优先级账号 A、B 中，A 的并发上限为 2，负载因子为 1。用主 Key 持续占用 A 的一个槽，再发起三个新会话。关闭批量负载时，预期主 Key 选 A，另一把 Key 选 B；开启批量负载时，预期主 Key 选 B。释放首个槽后，主 Key 应新增三笔扣款，另一把 Key 一笔。实际选号与扣款待本地 Docker 验收。开发阶段已通过 Rust 格式检查、默认及全特性的全目标离线编译检查。[HTTP 场景](../tests/auth_http/alpha_search.rs) · [排序边界用例](https://github.com/AsukaCC/EasyApi/blob/171bb0b5bf23b28e8f85991cce2bef42f3a60e94/src/accounts/openai_ws/legacy.rs)

**未测 · Live 旧通话扣费回执与补关。** 本地 Docker 将使用普通分组、有效订阅编号、快照标志为订阅的一通已到期通话。冷热扣费指纹仅有首尾空白差异。将用量行标为订阅时，预期补关 0 通、释放 0 项；改为钱包并保留订阅编号后，预期补关 1 通，释放账号、用户和 Key 共 3 项。另核对快照省略账号倍率时对零与非零日志值的处理，以及订阅组缺少订阅编号、指纹内部字符冲突的分支。实际结果待验收。[配对快照夹具](../scripts/legacy_candidate_fixture.py) · [回执判定用例](../src/bin/easyapi-users/live_cache.rs)

**未测 · OpenAI HTTP 满载与会话队列。** Docker 将复用 Alpha Search 的双账号溢出场景，再将可用账号限制为一个、并发设为 1。配置会话等待 30 秒且上限 1 人，普通等待 250 毫秒且上限 4 人。占用账号后，新会话预期超时返回 429。已绑定会话的首位等待者应出现在运维并发视图；同会话的下一位等待者预期走普通超时并返回 429。核对超时期间上游请求数与扣款数，释放占用后预期首位等待者成功、队列归零，两笔成功调用对应两笔扣款。配置夹具另核对默认值、环境覆盖和零值拒绝。实际结果待 Docker 执行。开发阶段已通过 Rust 格式检查，以及默认和全部特性的离线锁定全目标编译检查。[HTTP 场景](../tests/auth_http/alpha_search.rs) · [配置场景](../src/gemini_config/slot_wait.rs)

**未测 · Responses WS 首帧跨组续接与工具上下文。** 保持较贵分组的已结算连接在线，重新开放便宜分组，再携旧响应编号、配对的工具调用和结果重连。预期新组的上游只收到本帧输入，旧编号被移除，新组有一笔扣款。合成桥接上游分别通过自动和显式桥接接收独立历史，预期成功；部分工具结果无对应调用、仅远端 item 引用，以及另一把 Key 尝试引用原工具调用时预期以 1008 关闭。调度器用例覆盖历史账号和会话账号权重互换。实际结果待本地 Docker 执行。本轮已通过 Rust 格式检查，以及默认和全特性的离线锁定全目标编译检查。[原生和桥接场景](../tests/auth_http/responses_ws.rs) · [不同 Key 的续接](../tests/auth_http/composite_ws.rs) · [权重用例](https://github.com/AsukaCC/EasyApi/blob/171bb0b5bf23b28e8f85991cce2bef42f3a60e94/src/accounts/openai_ws/advanced.rs)

**未测 · Responses 压缩及 WS 首帧选号。** Docker 回归将从管理设置开启高级调度并设 Top-K 为 1，用同组强制开启、未知和关闭的账号请求 compact，核对用量归属；全部关闭时预期返回 HTTP 503 和 `compact_not_supported`，上游请求数及扣款数均不增加。调度器场景覆盖两档繁忙、不同订阅池和首帧抽样种子。WS 用例在拨号期间调高原账号成本，换组后在新握手期间加入一个优先级更高的同组账号，预期第一条连接没有模型帧，替换连接收到首帧且只扣款一次。实际结果待本地 Docker 执行。开发阶段已通过 Rust 格式检查、默认及全特性的离线锁定全目标编译检查。[HTTP 流程](../tests/auth_http/responses_http.rs) · [WS 流程](../tests/auth_http/responses_ws.rs) · [调度器场景](https://github.com/AsukaCC/EasyApi/blob/171bb0b5bf23b28e8f85991cce2bef42f3a60e94/src/accounts/openai_ws/advanced.rs)

**未测 · Live 迁移报价的订阅归属。** Docker 演练将用冻结订阅组的渠道报价 0.37500000 和旧普通组补全的报价 0.12500000 核对订阅与钱包分项。在源采样时刻使订阅到期，预期仅订阅报价转入失效类。将两笔共同引用的订阅改属其他用户、软删除并重复预检，预期分别列入归属冲突与缺失类，每次合计仍为 0.50000000。源库入口夹具另核对普通钱包报价、有回执和价格资料不足时的汇总。实际结果待 Docker 执行。开发阶段已通过 Rust 格式检查、默认与全特性的离线锁定全目标编译检查，以及 Python 夹具语法检查。[候选库场景](../src/bin/easyapi-users/live_cache/identities.rs) · [源库入口夹具](../scripts/legacy_candidate_fixture.py)

**未测 · Responses WebSocket 逐轮准入与结算。** 普通模式用 WebSocket 实际拨号，在发帧前调高账号成本，预期换至另一组、使用该组倍率并仅扣款一次。简易模式通过 WS 客户端和合成 HTTP 上游发起两轮，钱包余额为零。选定组后调低另一组价格并填满 Key 窗口，开启限额时预期下一轮收到 1008，关闭限额时预期继续沿用原组；中断后重复恢复预期保留两笔用量、零笔钱包扣款。迁移场景核对 0441 的在途原生 WS 回执继续预留原金额。实际结果待 Docker 执行。本轮已通过 Rust 格式检查、默认及全部特性的离线锁定全目标编译检查，并静态核对回执写入和替换 SQL 的参数个数。[真实连接场景](../tests/auth_http/responses_ws.rs) · [升级场景](../tests/session_upgrade.rs)

**未测 · HTTP Responses 的会话、计费与恢复。** Docker 功能回归将先计数，再通过 Responses 别名追加历史，预期沿用计数账号；新会话预期选低成本账号。合并已有的 Messages 和 Chat 场景后，预期六笔同金额回执、四条分组会话绑定、三次计数免费。多分组用例核对旧 Key 单绑定、订阅优先、跨组重试、订阅过期和幂等重放。另用零余额 Key 调用合成 Responses 上游的普通及 compact 入口，在写入用量事件时中断后恢复两次，核对预留为零、用量事件一笔、钱包扣款零笔，以及 Key 窗口开关的两种结果。迁移演练将核对 0440 普通回执的原预留。实际结果待 Docker 执行。开发阶段已通过 Rust 格式检查及默认和全部特性的离线锁定全目标编译检查。[跨入口选号](../tests/auth_http/chat_completions.rs) · [恢复场景](../tests/auth_http/messages.rs) · [旧回执升级](../tests/session_upgrade.rs)

**未测 · Chat 多分组与简易模式恢复。** 功能回归将核对旧 Key 的单绑定、多组费率排序、跨平台选组、503 后转向钱包组、订阅到期及幂等重放。预期每次成功调用对应实际账号、分组及一笔扣费。简易模式演练在写用量事件时中断，重开库并恢复两次，预期留一笔用量、零钱包扣款，Key 五小时窗口按准入时配置更新。升级场景将核对 0439 的普通 Chat 回执仍保留原预留金额。实际结果待 Docker 执行。[付费入口](../tests/auth_http/chat_completions.rs) · [中断恢复](../tests/auth_http/messages.rs) · [升级场景](../tests/session_upgrade.rs)

**未测 · Live 已关闭通话 / 原入口分组丢失。** Docker 演练将复用一通已关闭且只剩账号、用户两项占用的合成通话，分别移除原分组字段、改为目标库不存在的分组。预期两次都少安装一条关闭记录，释放两项占用，补关数为零，源 Redis 的占用分数保持原值。共享租约对照场景预期释放零项。实际结果待运行配对快照演练。[验收场景](../scripts/legacy_candidate_fixture.py)

**未测 · OpenAI Messages、Chat 和计数跨入口选号。** 以下更新取代下一条中跨入口场景的次数预期。Docker 将使用两个合成账号，计数后分别用 Messages 和 Chat 追加消息，预期两次复用计数账号；分别更换会话，预期两次选中低成本账号。预计四笔同金额回执和三个分组会话绑定，三次计数免费。另用主组与唯一绑定组不同的旧 Key 请求 Messages，核对绑定组的订阅、倍率、单笔扣款和重放时的 409。实际结果待执行。[跨入口与旧 Key 场景](../tests/auth_http/chat_completions.rs)

**未测 · OpenAI Chat 与 token 计数 / 账号选择和费用。** Docker 计划设置两个合成账号，分别优先于调度顺序和上游成本，Top-K 设为 1。先计数，再以相同首条消息追加一轮 Chat，预期都选顺序优先账号。换显式会话调用另一个 Chat 别名，预期选成本较低账号，用同名 `prompt_cache_key` 计数应复用该账号。最后启用隐私要求，原会话重新计数应选已关闭训练的账号。预计两笔 Chat 已结算记录、金额相同，三次计数均无用量回执。实际结果待本地 Docker 执行。[跨入口 HTTP 场景](../tests/auth_http/chat_completions.rs) · [会话内容边界](../src/personal_keys/gateway/openai_session.rs)

**未测 · Live 迁移恢复 / 已有回执但缺少入口分组。** Docker 演练将先核对一通可补关的已扣费通话，再从相同合成记录删除 Redis 入口分组。预期补关数与释放租约数均为零，已有回执的待对账数增加一，`source_billed_awaiting_close` 从 0 变为 1，费用试算跳过该笔。另覆盖入口分组存在于快照但缺少目标绑定、事务失败后从头重跑，以及成功补关后只保留一次回执。实际结果待本地 Docker 验证。[配对快照场景](../scripts/legacy_candidate_fixture.py) · [候选库回滚与重跑](../src/bin/easyapi-users/live_cache/identities.rs)

**未测 · OpenAI Responses / 私有 WebSocket 语音输出。** Docker 计划在同一付费连接中发起两轮请求，第一轮设置输出声音、编码和语速，第二轮用二进制帧选择音频。预期收到音频增量、结束和转录事件。第二轮返回两种拼法的用量明细，预期账本仅有两笔，第二笔非缓存输入 2、缓存 1、输出 1。按消息 ID 回查时先模拟音频被替换，再返回匹配消息，预期客户端只收到匹配结果。单数用量字段另覆盖独立回读、负数、分项超额和未知缓存分类。实际结果待 Docker 执行。[端到端场景](../tests/auth_http/responses_ws.rs) · [用量边界](../src/personal_keys/gateway/responses_ws/passthrough/audio.rs)

**待测 · OpenAI Live / 影子账号的未决费用。** 配对的旧 Redis 和 PostgreSQL 使用一通恰好 60 秒的合成通话，分钟价 0.125、倍率 1.5。预期有效主账号时分组报价计数增加 1，折扣前总额为 `0.18750000`；将合成主账号改为 API Key 类型后，该通计入资料不足，总额为零。另核对无原快照时的分组报价、混合类型转发规则中的有效型号，以及已有回执防重。实际结果待本地 Docker 执行。已通过 Rust 格式检查、默认及全特性的离线锁定全目标编译检查，两个演练脚本已通过 Python 语法检查。[配对源库验收](../scripts/legacy_candidate_fixture.py) · [归档及试算断言](../src/bin/easyapi-users/live_cache/identities.rs)

**待测 · Grok 账号导入、重放和用量。** 用同一份六账号合成旧包导入两次。预期两次均回读创建六个账号的回执，数据库共六行。逐一查询用量并批量读取，预期有效普通提示优先、过期提示按新窗口判定 Heavy、缺提示时间和过期窗口均回退普通套餐，数字字符串及 JSON 数字标签均显示原数字。实际结果待 Docker 执行。同期复核其他型号观测保留原提示时间。[导入及两个用量接口](../tests/auth_http/grok_usage.rs) · [跨型号观测](../src/accounts/grok_quota.rs)

**Grok 用量开发检查。** 已通过 `cargo fmt --all -- --check`、`cargo check --workspace --all-targets --locked --offline` 及加 `--all-features` 的同项编译检查。合成旧包和 24 小时、未来 5 分钟边界场景已参与编译。Docker 功能回归与迁移恢复总计 2 项，完成 0 项，剩余 2 项（0.0%）。[时间边界用例](../src/accounts/grok_quota/usage.rs)

**待测 · 图片生成与编辑 / 非流式保活。** Docker 验收使用 5 秒间隔，在首次上游请求发出后等到空白心跳，再令该账号返回 401、第二个账号返回成图。预期 HTTP 200，空白加最终正文可解码为单个 JSON，分钟计数为 1，重放返回 409，仅一条已结算记录。另核对首个账号槽之前零心跳、快速 4xx、迟到的结构化错误、客户端断开、Codex 图片回合标识与关闭配置。实际结果待执行，状态为未测。[端到端场景](../tests/auth_http/images.rs) · [计时与错误场景](../src/personal_keys/gateway/images/keepalive.rs) · [配置边界](../src/gemini_config.rs)

**非流式图片保活开发检查。** 已通过 `cargo fmt --all -- --check`、`cargo check --workspace --all-targets --locked --offline` 及加 `--all-features` 的同项检查。上述回归场景已编译。Docker 验收总计 2 项，完成 0 项，剩余 2 项（0.0%）。

**待测 · OpenAI Images / 生成、编辑与账号选择。** Docker 将用两个合成账号运行六次请求，覆盖指定 2K、自动尺寸、跨生成与编辑复用会话、头优先于正文、指定 4K 排除 2K 账号，以及重置窗口权重改为 4 后重新选号。预期依次选中 2K、全尺寸、2K、全尺寸、全尺寸、全尺寸账号，六笔回执实际费用均为 `0.25000000`，最终保留两条会话绑定。另验证绑定账号满载时跨档溢出、全忙等待首档，以及容量信号出现在错误类型、代码或消息时的分类。状态均为未测，实际结果待 Docker 执行。[六次 HTTP 请求](../tests/auth_http/images.rs) · [满载场景](https://github.com/AsukaCC/EasyApi/blob/171bb0b5bf23b28e8f85991cce2bef42f3a60e94/src/accounts/openai_ws/advanced.rs) · [错误分类](../src/personal_keys/gateway/images/bridge/failure.rs)

**待测 · 图片流 / 部分输出结算。** 模拟 OAuth 图片流先给出一张成图，再给出明确的 5xx 错误。预期该次尝试不写已结算用量、不扣余额，普通传输中断或 4xx 且已有可计费成图时按实际数量结算。Docker 将核对错误帧、用量记录和钱包流水。实际结果待执行，状态为未测。[计量分支及合成用例](../src/personal_keys/gateway/images/stream.rs) · [固定版结算条件](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/handler/openai_usage_error.go#L27)

**图片调度开发检查。** 已通过 `cargo fmt --all -- --check`、离线锁定依赖的全工作区全目标编译检查，以及加 `--all-features` 的同项编译检查。修正 macOS 临时目录路径和访问日志干扰后，运行 `python3 scripts/check-http-scope.py --missing ../EasySub2api`，按单段和多段路由复核得到 748/751。合成回归场景已参与编译，Docker 功能和迁移恢复验收仍为 0/2。

**待测 · Live 建会 / RPM 计数后调低上限。** 在已有两个用户槽的合成场景中，令写入 RPM 计数时的并发上限从 3 调为 2。预期建会返回 429、用户分钟计数为 1，后续用户并发统计仍为 2。两个建会路径继续验原有满载与空闲行为。仅修改请求准入，无 SQLite 结构升级。Docker 实际结果待执行，状态为未测。[HTTP 场景](../tests/auth_http/embeddings.rs)

**待测 · Live 终态回执 / 账号倍率。** 在配对迁移场景中使用快照倍率 `0.43215`、源账面倍率 1。先纠正模型并保留倍率冲突，预期补关 0、释放租约 0，已有回执继续归档。再将用量行的账号倍率修正为 `0.4322`，预期补关 1、释放 3 个并发槽成员。另覆盖负倍率、零、缺字段、null、非数值及精度边界。Docker 实际结果待执行，状态为未测。[配对演练](../scripts/legacy_candidate_fixture.py) · [回执条件](../src/bin/easyapi-users/live_cache.rs)

**0438–0439 开发检查。** 已运行 `cargo fmt --all -- --check`、`cargo check --workspace --all-targets --locked --offline` 及带 `--all-features` 的同项检查，三项均通过。配对演练脚本通过 Python 语法解析。Docker 功能回归与迁移恢复均未执行，验收完成 0/2。

**待测 · 向量选号与账号并发。** Docker 功能计划覆盖两个向量入口、成本权重 0 和 8、两个 Key 同时发起请求，以及 Top-K 满载回退。预期合成主组在两种权重下分别选择高优先级账号和低成本账号，两张回执的费用都为 `0.00014420`。同优先级下，同一 Key 的请求在仍有容量时复用账号；另一 Key 可选空闲账号。实际结果待执行。[HTTP 回执场景](../tests/auth_http/embeddings.rs) · [排序用例](https://github.com/AsukaCC/EasyApi/blob/171bb0b5bf23b28e8f85991cce2bef42f3a60e94/src/accounts/openai_ws/advanced.rs)

**待测 · 调度状态迁移。** Docker 迁移恢复计划覆盖从 SQLite 0437、0438 升级，核对原设置保留、本地选择重启可读、源绑定匹配及缓存过期。在配对演练中，预期只归档属于源库 OpenAI 账号的一条选号记录，按 Redis 采样时刻统计最近 90 秒内的请求数；报告仅展示时间及汇总数。实际结果待执行。[升级场景](../tests/session_upgrade.rs) · [配对演练](../scripts/legacy_candidate_fixture.py)

**待测 · 网关设置与搜索调度权重。** 功能回归计划覆盖原页保存与回读、空值继承、非法部分更新回滚、Top-K=1 时未来重置窗口改变选号、清空后还原；另核对错误率和首字延迟平滑、额度快照过期、粘性加权与健康阈值。预期合成账号在重置权重由空值调至 4 再清空时依次选 B、A、B，非法请求保留原权重、Top-K 和开关。迁移恢复计划覆盖 0436 升级及旧配置原文读回。实际结果待执行，状态为未测。[HTTP 场景](../tests/auth_http/alpha_search.rs) · [反馈用例](../src/accounts/openai_health/transient.rs) · [评分用例](https://github.com/AsukaCC/EasyApi/blob/171bb0b5bf23b28e8f85991cce2bef42f3a60e94/src/accounts/openai_ws/advanced.rs)

**待测 · 高级调度 / 搜索 Top-K。** Docker 功能回归将运行搜索 HTTP 场景和选号用例。预期 Top-K 为 1 时，新会话选最高分账号，已有近期会话可保留另一账号。指定会话种子复现固定抽取顺序；订阅池无可用账号时尝试普通池，两池均忙时按候选顺序排队。配置覆盖应支持十进制归一化、null 保留、清空继承及非法输入报错。实际结果待执行，状态为未测。[搜索 HTTP 场景](../tests/auth_http/alpha_search.rs) · [排序用例](https://github.com/AsukaCC/EasyApi/blob/171bb0b5bf23b28e8f85991cce2bef42f3a60e94/src/accounts/openai_ws/advanced.rs)

**待测 · 网关设置 / 订阅优先。** 在本地 Docker 运行原设置页网关保存场景、`oauth_reference_rate_changes_selection_without_charging` 与 `v434_preserves_scheduler_mode_without_enabling_subscription_priority`。检查普通用户无写权限、管理员保存并回读两个开关、子开关单开、订阅账号空闲与满载、负载因子达到 100% 但仍有实际并发槽、关闭总开关后的选号，以及升级与原设置文本导入。预期两个开关同开时优先选择有容量的订阅账号，满载时选普通账号。通过本地合成策略识别选中账号，回执数应为零。按页面规范在 Docker 验收时执行 `check-ui-scope.sh` 并核对原控件操作。实际结果待执行，状态为未测。[网关用例](../tests/auth_http/responses_http.rs) · [表单用例](https://github.com/AsukaCC/EasySub2api/blob/895bbb145330b837e5bee817749dda7a13326dac/frontend/src/views/admin/__tests__/SettingsView.spec.ts) · [升级用例](../tests/session_upgrade.rs)

**待测 · 迁移恢复 / Live 动态费率。** Docker 配对快照演练覆盖静态费率胜出、已选折扣但缺回执、回执与模型冲突，以及模型修正后金额与倍率相符。55 秒 × 每分钟 1.2 得标准费用 1.10，实际费用 0.825 对应倍率 0.7500。另有合成用例覆盖倍率不符、四位小数舍入和源账面精度允许两个标准金额的情况。实际结果待执行，状态为未测。[配对演练](../scripts/legacy_candidate_fixture.py) · [费率用例](../src/bin/easyapi-users/live_cache/tariff.rs)

**待测 · 迁移恢复 / 已入账 Live 用量明细冲突。** 本地 Docker 演练先提供同一通话、同一 Key、已有去重回执但模型不同的用量，预期明细冲突 1、补关 0、释放 0。仅纠正模型并刷新合成并发槽后重跑，预期冲突 0、补关 1、释放 3。另验入口去空白、缺失入口、无效编码及错误上游端点。实际结果待执行，状态为未测。[配对演练](../scripts/legacy_candidate_fixture.py) · [明细比对用例](../src/bin/easyapi-users/live_cache.rs)

**待测 · 迁移恢复 / 缺失 Live 计费快照。** 在 Docker 运行 `interleaved_calls_survive_rewind_and_rollback`，覆盖同一候选库的原始快照与补全快照。预期早期通话按 60 秒 × 每分钟 0.125 × 倍率 1 计入分组试算，与渠道试算 0.375 合计 0.50000000，补全计数为 1。已有回执的通话继续排除。实际结果待执行，状态为未测。[恢复用例](../src/bin/easyapi-users/live_cache/identities.rs)

**待测 · 迁移恢复 / Live 计费模型。** 计划在 Docker 执行 `interleaved_calls_survive_rewind_and_rollback`。合成通话同时匹配两条账号转发规则，预期按较长前缀对应的渠道价计入 1 笔，60 秒 × 每分钟 0.25 × 倍率 1.5 的试算为 0.37500000。旧归档沿用原分钟价；已有回执的通话从试算排除。实际结果待执行，状态为未测。[验收场景](../src/bin/easyapi-users/live_cache/identities.rs)

**待测 · 个人 Key / Codex 网页搜索。** 全量重构后在 Docker 分别执行以下场景。简易计费使用独立用例 `messages::simple_openai_messages_embeddings_and_search_recovery`，可单独验证 OpenAI 搜索、向量与 Messages 兼容入口。当前仅完成格式与编译检查。

| 场景 | 预期 | 实际结果 | 状态 |
| --- | --- | --- | --- |
| 搜索会话、账号占满与停用 | 原账号优先级下调后，同一正文 ID 仍选原账号。显式会话头优先。30 分钟优先期结束后重新比较账号。同优先级、费率及负载时，有效的长期绑定优先；绑定过期后恢复按最近使用时间排序。原账号满载时临时切换，释放后回到原账号。停用后另选合格账号 | 尚未执行 | 未测 |
| SQLite 0433 升级与重启 | 升级后搜索绑定表为空。新建绑定后重新打开数据库，仍能读取分组、账号和有效期限 | 尚未执行 | 未测 |
| 多绑定 Key 从次组切到主组 | 次组缺少搜索端点时直接切组。一次搜索按主组报价扣 0.00600000，之后命中 Grok 平台日限额返回 429 | 尚未执行 | 未测 |
| 服务集中收到 OpenAI OAuth 429 | 同一实例十秒窗口内第 20 次观测触发限制，搜索在准备切号时返回上游错误。窗口到期后重新累计 | 尚未执行 | 未测 |
| 旧 Key 只显式绑定次组 | 从次组选 OpenAI 账号，按 0.02 × 0.5 扣 0.01000000，回执额度平台为 OpenAI | 尚未执行 | 未测 |
| 简易模式中断后恢复两次 | 每次搜索产生一条用量事件、零笔钱包扣款。只有准入时开启 Key 窗口计量才累计 | 尚未执行 | 未测 |
| 升级 0432 的两种在途搜索回执 | 两笔预留都保留，旧回执继续使用原计费方式，禁止事后改写额度归属 | 尚未执行 | 未测 |

[三个 HTTP 入口及切组场景](../tests/auth_http/alpha_search.rs) · [简易恢复场景](../tests/auth_http/messages.rs) · [旧回执升级场景](../tests/session_upgrade.rs)

**待测 · 向量请求拒绝与跨组扣款。** 低倍率组先返回普通模型 404，预期原样返回且该组仍可调度。下一请求在同组遇到普通 503，预期直接改用主组成功，明细归主组，费用 0.00014420，只有一笔扣款。两次客户端请求预期共三次上游调用。实际未执行。[合成上游及账务断言](../tests/auth_http/embeddings.rs)

**待测 · 个人 Key / 向量调用。** 在 Docker 复用两个现有 HTTP 用例。标准模式分别请求两个别名，覆盖跨平台多绑定和单一显式绑定与主组不同的旧 Key。两笔预期各按次组 0.5 倍结算，金额 0.00007210，记录归属次组。简易模式用零余额调用，模拟用量写入中断后恢复两次，预期一条用量事件、零钱包扣款，Key 窗口只在准入时开启该开关的场景累计。实际均未执行。[标准模式](../tests/auth_http/embeddings.rs) · [简易模式恢复](../tests/auth_http/messages.rs)

**待测 · Live 建会外层模型与额度归属。** 复用两个建会入口，JSON 和表单分别提供外层 Grok 型号和内层 OpenAI 型号，预期在 Grok 日限额已用完时返回 429 及 Retry-After。停用的外层型号和无效会话并存时预期返回 model_retired。旧 Key 显式列表只有一个不同于主组的绑定时预期按单组准入。实际均未执行。[Docker 场景](../tests/auth_http/embeddings.rs)

**待测 · 已到期 Live 通话的费用试算。** Docker 验收将复用控制映射过期的候选库场景。70 秒、每分钟 0.05、倍率 1.5，预期折扣前报价为 0.08750000；增加同 Key 的归档扣费键后再预检，预期报价合计为零。覆盖 realtime 渠道档位、零时长及八位小数舍入边界。实际均未执行。[候选库场景](../src/bin/easyapi-users/live_cache/identities.rs) · [计价场景](../src/personal_keys/gateway/live/price_preview.rs)

**待测 · Live 未决结算资料。** 配对旧库场景预期分别归档 2 笔未发现记录、3 笔已发现记录和 1 笔证据不足的通话；其中一笔核实已入账并恢复关闭后，已发现记录的未决数应降至 2。另核对安装期间控制映射过期时仍能按个人 Key 和扣费请求摘要定位密文，以及候选库写入失败时整笔回滚。待检查从空库及 0430 升级到 0431、归档读回、报告脱敏和恢复 0430 备份。实际均未执行。[Docker 场景](../scripts/legacy_candidate_fixture.py) · [候选库事务场景](../src/bin/easyapi-users/live_cache/identities.rs)

**待测 · 无计费快照的早期 Live 通话。** 复用同一笔提前结束且已入账的通话，设置原入口分组与源 Key 分组不同。用量写在入口分组时预期报告一笔差异，保持待处理。用量归属与源 Key 一致时预期恢复一次关闭并释放三个独占名额。再给通话提供旧用户的订阅 ID，预期用量的订阅归属一致，共享租约保留。损坏的快照及无效订阅标识另有解析边界用例。实际未运行。[配对副本场景](../scripts/legacy_candidate_fixture.py) · [回执和解析用例](../src/bin/easyapi-users/live_cache.rs)

**待测 · Live 关闭后中断释放。** 复用配对源副本场景，模拟旧服务已关闭通话并释放 Key 名额。存在另一通话引用相同租约时，预期释放 0 个。移除重复引用后，预期只释放账号、用户两项，源 Redis 集合仍保留原成员。候选库事务场景同时检查原关闭时间与失败回滚。实际未运行。[Docker 演练](../scripts/legacy_candidate_fixture.py) · [事务场景](../src/bin/easyapi-users/live_cache/identities.rs)

**待测 · 停用备用策略后的账号迁移。** 复用配对旧库的导入场景，预期单账号文件省略备用代理名称时仍恢复已配置的备用代理，回退模式保持 `none`。绑定后分别新增与主、备代理相同端点的记录，再修改实际备用代理的预警天数，预期预检只报告该字段有差异，重跑保留管理员修改。实际未运行。[Docker 迁移场景](../scripts/legacy_candidate_fixture.py)

**待测 · WebSocket 早到的控制帧与断开后的用量。** 复用单并发透传场景，在上游握手期间发送二进制会话项。预期首个上游通知送达后才转发该会话项。另在两笔已提交请求中断开客户端，一笔在 80 毫秒后提供终态，另一笔持续发送无用量通知。预期前一笔正常结算，后一笔释放连接且保留发送中回执。整组预期八笔结算、八条费用流水、一笔待对账。实际未运行。[Docker 阶段复用场景](../tests/auth_http/responses_ws.rs)

**待测 · 账号迁移后的代理改动。** Docker 迁移演练将复用账号样本，依次核对首次预检、重复绑定、手动回切后两侧端点差异和备用代理预警天数变更。预期重跑保留管理员编辑及账号更新时间。Spark 场景另核对旧快照中的缺项及备用代理到期变更。实际均未运行。[迁移演练](../scripts/legacy_candidate_fixture.py) · [Spark 场景](../src/accounts/import/linked_shadow/tests.rs)

**待测 · 账号导入与备用代理。** 复用配对 PostgreSQL 候选库场景。单账号文件缺少备用名称时，目标缺少端点应返回 409；同一文件主代理排在备用代理之前应可预检；重复的备用候选应返回 409。目标有同名不同端点时，正式导入应绑定源快照对应的 ID。分别改变备用代理状态、到期时间和预警天数，预期预检及首次导入均回滚；恢复匹配配置后应只新建一个主代理。显式恢复 Spark 子账号另核对备用代理到期冲突。实际均未测，纳入全量重构后的 Docker 验收。[配对候选库场景](../scripts/legacy_candidate_fixture.py) · [子账号恢复场景](../src/accounts/import/linked_shadow/tests.rs)

**待测 · Responses WebSocket 的终态回执。** 复用同一连接的两轮生成，分别从 response_id 和顶层 id 读取上游响应标识，检查客户端收到的二进制帧保留原字段位置。预期两轮分别按各自的模型和用量结算，WebSocket 用量中的上游 HTTP 请求头 ID 为空；另一条在客户端断开后返回的终态若只含 ID 和用量，仍按该轮报价结算，两个观测模型字段均为空。另核对 response.done 携带取消、失败状态和用量时按终态结算。整组预期七笔回执、七条费用流水、零笔未决预留。冲突响应 ID 和非终态顶层 ID 另有边界用例。实际均未测，全量重构后在 Docker 执行。[功能场景](../tests/auth_http/responses_ws.rs) · [身份校验](../src/personal_keys/gateway/responses_ws/passthrough.rs)

**待测 · Live 中断结算的切换恢复。** 在配对副本演练中，先用同 Key 的非 Live 流水核对恢复数为零，再提供匹配的 Live 流水和归档去重记录，预期关闭 1 条、释放 3 个并发成员。让另一通话共用租约后，预期仍关闭 1 条、释放 0 个成员。原 Redis 状态应保持 pending。候选库事务用例核对关闭时间、其他账号的租约及写入失败后的回滚。重连时核对本人 404、不同身份 403 和 24 小时归属保留期。以上场景均未执行，统一纳入重构后的 Docker 验收。[配对副本场景](../scripts/legacy_candidate_fixture.py) · [候选库事务场景](../src/bin/easyapi-users/live_cache/identities.rs)

**待测 · 账号绑定导入与调度、计费设置。** 在候选库演练中逐行比较 PostgreSQL 与 SQLite 的五项配置及未删除账号总数。首次导入时逐字段制造冲突，预期 HTTP 409，一并回滚本次账号、代理和回执。兼容用例覆盖零并发、负优先级、精确倍率、负 Unix 秒和关闭自动暂停；省略优先级及倍率时按配对源库恢复。目标管理员改变倍率并清除到期时间后，再次预检应只报告这两项，重跑应保留修改。另核对从 SQLite 0429 升级的候选库未被标为已采集。实际均未运行。[账号接口场景](../tests/auth_http/accounts.rs) · [候选库演练](../scripts/legacy_candidate_fixture.py) · [数据库升级](../tests/session_upgrade.rs)

**待测 · 手动提交分段音频。** 复用原生透传七笔回执场景。活动轮中设置手动断句、追加并清空；两轮之间发送两段带 Base64 填充的音频，提交并按上游分配的 ID 读取。预期合并结果与两段解码后顺序拼接一致，续轮生成沿用已有总量计费。状态用例覆盖会话容量上界、空提交、重复确认、不同内容的读取以及删除。实际均未运行。[网关场景](../tests/auth_http/responses_ws.rs) · [状态用例](../src/personal_keys/gateway/responses_ws/passthrough/conversation.rs)

**待测 · 音频输入、转录归属与用量。** 复用原生透传的七笔结算场景。首轮直接提交 WAV，再独立追加带文字的音频；轮间追加 MP3，以消息 ID 读取。预期有效转录按原帧交付，未知 ID 和非音频段的通知被忽略；命中关键词的随附文字触发内容策略。续轮预期输入总数 3（普通 2、缓存 1）、输出 1，音频和图片明细保持在原总量内，七笔回执对应七条流水。畸形 Base64、错误格式与超出父级的计数另有用例。实际均未运行。[网关场景](../tests/auth_http/responses_ws.rs) · [边界用例](../src/personal_keys/gateway/responses_ws/passthrough/audio.rs)

**待测 · 引用文件、确认及上游拒绝。** 复用原生透传场景，在收到终态文件注释后用该 ID 追加消息、回传工具结果，核对上游帧、done 确认以及续轮的视觉计量。另由增量注释授予一个随后被上游报告不可用的文件；预期客户端收到脱敏的 400 错误及 1008 关闭，正在生成的轮次仍结算。扩展后的整组预期七笔回执、七条流水、零笔待结算预留。会话状态用例核对无来源与跨连接引用、确认回传了不同文件、URL 与文件同时给出的输入。实际均未测。[网关场景](../tests/auth_http/responses_ws.rs) · [会话状态](../src/personal_keys/gateway/responses_ws/passthrough/conversation.rs)

**待测 · 透传图文消息与工具结果。** 复用单并发透传场景，关闭分组的图片生成开关。首轮期间追加外链图片，续轮之前删除该消息，向已收到的工具调用回传内嵌 PNG，随后省略 input 生成。预期首轮图片输入为 0；续轮回执与客户端终态均记录图片输入 2、其中缓存 1。另在活动生成中向工具结果附图并放入被拦截的文本，预期审核拒绝，已提交轮次继续结算。整组仍预期六笔回执与六条流水。状态用例覆盖嵌套 URL 的等价确认、不同 detail 的拒绝和删除前后输入状态。实际均未测。[透传场景](../tests/auth_http/responses_ws.rs) · [会话项状态](../src/personal_keys/gateway/responses_ws/passthrough/conversation.rs)

**待测 · Live 独立租期、关闭保留与迁移重跑。** 沿用已有 Live 合成场景。用户租约已到期、Key 和账号租约有效时，预期并发分别为 0、1、1；连续两次清理后，过期租约和已关闭满 24 小时的映射应移除，其他映射与有效名额继续保留。候选库场景暂存四条集合成员，预期安装两条、安装前到期一条、目标缺失一条。篡改已写入的截止时间时应回滚全部映射和租约，再次从头安装时应读到下一模块的正确帧。升级场景包含 0428 旧映射。实际均未测，纳入全量重构后的 Docker 回归和恢复演练。[升级与并发](../tests/session_upgrade.rs) · [回滚与重跑](../src/bin/easyapi-users/live_cache/identities.rs) · [配对 Redis 迁移](../scripts/legacy_candidate_fixture.py)

**待测 · 工具结果回传与续轮。** 在已有透传场景中回传并读取函数结果，再省略 input 发起生成。另在生成期间由上游发出仅有 call_id 的函数调用，回传含拦截词的文本数组。预期返回审核错误并关闭下游，已提交生成仍按终态结算。扩展后的整个场景预期六笔已结算回执、六条用量流水、零笔待结算预留。状态用例覆盖自定义工具、上游补发消息 ID、删除和调用歧义。实际均未测，待完整重构后的 Docker 功能回归。[网关场景](../tests/auth_http/responses_ws.rs) · [会话状态](../src/personal_keys/gateway/responses_ws/passthrough/conversation.rs)

**待测 · 生成期间与两轮之间操作助手回答。** 复用单并发透传场景，生成期间以二进制请求读取已完成的文本项，上游以省略注释的纯文本回包；删除后让终态再次列出该项。两轮之间读取只出现在终态的另一项，在其后插入用户消息，并读取、删除终态中的函数调用。同 Key 重连查询旧输出应返回请求错误。会话状态用例核对内容不一致的回包被过滤、终态无法恢复已删除项，以及输出项不增加新用户输入的预留。预期整组合计五笔已结算回执与五条流水。实际均未测。[网关场景](../tests/auth_http/responses_ws.rs) · [消息状态用例](../src/personal_keys/gateway/responses_ws/passthrough/conversation.rs)

**待测 · Live 通话迁移的顺序、事务回滚及计费冲突。** 按活动、已到期、已关闭、活动的顺序采集四条映射，在第三条写入后模拟记录缺失，预期整批回滚。移除故障后重读同一暂存文件，预期四条映射的归属与期限符合来源，随后能读取下一模块的帧。配对数据库场景另以普通同步请求占用一条缺少 Live 流水的请求标识，预期新增冲突计数为 1，该通话仍计为缺少 Live 流水。实际均未测。[混合顺序和回滚用例](../src/bin/easyapi-users/live_cache/identities.rs) · [配对数据库场景](../scripts/legacy_candidate_fixture.py)

**待测 · 透传消息定位、读取、删除及重连。** 同一透传用例现覆盖活动轮次在开头插入、空闲时在已确认项后插入、上游分配 ID、按 ID 读取和删除，以及过滤未请求的读取结果。用同一 Key 重连查询旧项，预期返回请求错误、关闭下游并继续结算已发出的生成。扩展后共五次计费生成，预期五笔回执和五条流水。会话状态用例另检查重复删除、删除前轮输入后保留后加项的预留字节和审核顺序。实际均未测，待完整后端重构后的 Docker 功能验收。[网关场景](../tests/auth_http/responses_ws.rs) · [会话状态场景](../src/personal_keys/gateway/responses_ws/passthrough/conversation.rs)

**待测 · 透传会话项与生成计费。** 复用单并发透传场景。在生成期间追加二进制用户消息，再于两轮之间追加文本消息。预期客户端分别收到会话项确认，第二轮可省略 input，上游只收到一次每条消息，后续生成采用会话更新后的模型。另在已开始的轮次追加命中关键词的消息，预期客户端收到内容审核错误和 1008，源站只收到原生成请求，该轮的终态仍结算。结合已有拒绝、限流场景，预期共四笔已结算回执和四条用量流水，无待结算预留。实际结果均未测。[已有 Docker 场景](../tests/auth_http/responses_ws.rs)

**待测 · Live 换组后的建会并发和重连。** 迁移夹具为一条有源租约的记录指定仍存在的旧入口分组，预期安装两条活动映射，其中一条计入换组统计。复用现有网关场景，预期同一租约按用户去重，换组后的本人 Key 无权访问旧通话；仍属当前分组的本机活动映射和心跳已失效的映射均先返回 101，随后以 1011 关闭。重连前后比对所有映射的关闭时间、心跳和截止时间。实际结果均未测。[网关场景](../tests/auth_http/embeddings.rs) · [迁移场景](../scripts/legacy_candidate_fixture.py)

**待测 · 生成期间切换模型及拒绝控制后的结算。** 复用透传场景，将账号并发设为 1。计划在第一轮终态前以二进制 JSON 切换模型，确认上游收到更新、客户端收到确认、第二轮省略模型时使用新模型，两笔回执分别保留各自的请求和计费路由模型。验证轮次之间仍可更新以及新模型的档位策略能拒绝第三次生成。另开连接，生成中提交空模型，预期客户端收到 1008、上游只收到生成帧；上游随后回传带用量终态，预期新增一笔已结算回执和流水。最后的独立首帧限流仍应返回 429，累计三笔流水，待结算预留为零。实际结果均未测。[已有透传验收场景](../tests/auth_http/responses_ws.rs)

**待测 · Responses WebSocket 握手拒绝与首帧限流。** 已扩展现有透传场景。在同一个本地模拟源上先拒绝两次握手（400、403），预期关闭码均为 1008，原因分别指明握手拒绝和认证失败；随后成功建会，第二轮先发送二进制限流通知再发送计量终态，预期两轮各结算一次。另开连接，让首个文本事件报告限流，预期收到 429、零笔待结算预留、已结算流水仍为两笔。握手 429 的 1013、Retry-After 期限及超时关闭单列于此场景的 Docker 验收步骤。实际结果均未测。[待运行的透传场景](../tests/auth_http/responses_ws.rs)

**待测 · 个人 Key / 原生 WS 透传。** 本地 Docker 复用现有 WebSocket 和用量场景。将自动桥接阈值设为 1，选择透传账号，在同一上游连接上发送文本首帧、会话模型更新和二进制 JSON 续轮。预期请求保留客户端 metadata 及省略的 stream、store 字段，回包保留事件 ID 和二进制帧类型。用更新后的模型拒绝第三轮 priority 请求，预期两个终态回执、两条用量流水，拒绝轮次没有上游生成帧。OAuth 的既有策略场景也加入透传模式。首个有效输出和活动读取超时、断开后的结算另待验证。实际结果均未测。项目交付 3/8，余 5（37.5%），HTTP 方法与路径匹配 754/759，余 5（99.3%），Docker 验收 0/2，余 2（0.0%）。[Docker 待测场景](../tests/auth_http/responses_ws.rs)

**待测 · OpenAI OAuth 原生连接池与 Spark 子账号。** 在本地 Docker 复用 OAuth 桥接场景，分别配置 HTTP 桥接、上下文池、独占连接，预期服务档位策略均按账号映射后的模型在拨号或预留前拒绝请求。对独占连接提交获准轮次，让本地代理拒绝 CONNECT，预期仅请求 `chatgpt.com:443`，隧道头无上游 Authorization，客户端得到 502，业务流水为零。既有 Spark 场景增加原生 WS 选号，核对父账号凭据轮换前后的绑定和父账号停用后的结果。配置场景分别检查两种账号的容量系数和启用开关。上游握手成功、历史重连、终态结算待功能验收。实际结果均未测。交付 3/8，余 5（37.5%），HTTP 方法与路径匹配 754/759，余 5（99.3%），Docker 验收 0/2，余 2（0.0%）。[WS 入口场景](../tests/auth_http/responses_ws.rs) · [Spark 场景](../src/accounts/openai_ws/shadow_tests.rs)

**待测 · OpenAI OAuth 主账号的 Responses WebSocket 桥接。** 在本地 Docker 运行 `oauth_bridge_reselects_after_expiry_and_applies_policy_before_spending`。先选中已过期且无法刷新的合成账号，再按优先级选中有效主账号。预期过期账号标为错误，客户端收到 OAuth 档位策略配置的拒绝消息，消息调用和用量流水各为零，余额与请求前一致。目的地址场景检查 HTTPS 协议、主机、端口和桥接开关。上游成功响应与终态结算另待功能验收。实际结果均未测。项目交付 3/8，余 5（37.5%），HTTP 方法与路径匹配 754/759，余 5（99.3%），Docker 验收 0/2，余 2（0.0%）。[WS 场景](../tests/auth_http/responses_ws.rs) · [地址场景](../src/accounts/openai_ws/destination.rs)

**待测 · Responses WebSocket 文本历史与空增量。** 复用显式和自动 HTTP 桥接的现有功能场景。第二轮分别重发含首轮文本的完整数组或仅发送新文本，预期上游都只收一次首轮文本。预热之后分别省略输入或传入空数组，预期沿用预热内容和压缩触发项。显式桥接重连时发送单个用户消息，预期只转发本次提供的历史；无绑定的远端项引用预期关闭。Grok 场景检查文本转成用户消息。实际结果均未测。交付 3/8，余 5（37.5%），方法与路径匹配 754/759，余 5（99.3%），Docker 验收 0/2，余 2（0.0%）。[OpenAI 场景](../tests/auth_http/responses_ws.rs) · [Grok 场景](../tests/auth_http/grok_ws.rs)

**待测 · 旧 Live 通话控制重连。** 复用现有两个控制入口的 WebSocket 场景。在映射有效时分别用本人 Key 重连有源租约和缺少源租约的通话，预期均先收到 101，再收到 1011 及 `live sideband closed`。跨 Key 或未允许的 Origin 预期为 403，失效映射预期为 404。重连前后核对关闭时间、心跳、映射和租约期限。实际结果未测。交付 3/8，余 5（37.5%），方法与路径匹配 754/759，余 5（99.3%），Docker 验收 0/2，余 2（0.0%）。[现有功能场景](../tests/auth_http/embeddings.rs)

**待测 · 个人 Key / Grok 加密历史重连与失败计量。** 复用现有三轮场景。API Key 分支先返回无用量的 HTTP 400；OAuth 分支先返回无状态字段的流内密文错误，再返回输入 4、输出 1 的失败终态。预期原会话只转发保留的推理摘要和新密文，另一会话与后台 memory 请求仍携带原密文。三轮业务调用各有一笔流水；整个 API Key 分支预期三笔，OAuth 分支包含已计量失败轮次共四笔。实际结果未测。交付 3/8，余 5（37.5%），HTTP 方法与路径 754/759，余 5（99.3%），Docker 验收 0/2，余 2（0.0%）。[Docker 场景](../tests/auth_http/grok_ws.rs)

**待测 · 个人 Key / Grok WebSocket 多轮工具结果。** 复用 API Key 及 OAuth 的三轮场景。第二轮提交文本和图片，预期上游按同一调用 ID 收到一条结果及后续图片消息。第三轮以单个工具角色对象返回 JSON，预期历史各保留一份。核对第二、三轮回包的图片输入为 3 token，数据库各记图片输入 3、其中缓存 1，这三轮各扣费一次。实际结果未测。交付 3/8，余 5（37.5%），HTTP 方法与路径 754/759，余 5（99.3%），Docker 验收 0/2，余 2（0.0%）。[待执行场景](../tests/auth_http/grok_ws.rs)

**待测 · 账号管理 / 已执行的旧版导入。** 复用候选库恢复场景。预期旧回执截断、失败明细缺失或账号总数与原文件矛盾时返回 503，重复请求不会创建账号；合法备用代理告警返回原有计数和脱敏说明，空成功结果返回空对象。实际结果未测。交付 3/8，余 5（37.5%），HTTP 方法与路径 754/759，余 5（99.3%），Docker 验收 0/2，余 2（0.0%）。[恢复场景](../scripts/legacy_candidate_fixture.py)

**待测 · Grok 缓存、追加工具及限流后的搜索扣费。** 复用原三轮 WS 场景，核对重复声明只发送一次、两种别名映射到同一模型时缓存 ID 相同、换模型后 ID 变化。缓存样本覆盖纯空白块、顶层文本和参数 `1` 与 `1.0`。HTTP 复用同一组限流场景，缓冲响应在通知后重复回传同一搜索 ID 应计一次，实时响应在通知前后的两个独立搜索应计两次，并按最终 token 计量结算。实际结果未测。交付 3/8，余 5（37.5%），HTTP 方法与路径 754/759，余 5（99.3%），Docker 验收 0/2，余 2（0.0%）。[WS 场景](../tests/auth_http/grok_ws.rs) · [HTTP 场景](../tests/auth_http/responses_http.rs)

**待测 · Live 迁移后的归属和并发。** 本地 Docker 将复用配对快照与两个控制入口的既有场景。预期有完整三维租约的映射计入并发，共用同一成员的两条映射只占一个名额。刚创建且缺少租约的映射可以校验归属；映射先到期时两个入口均返回 404。账号升级用例还将核对源账号绑定前后的占用和重复租约计数。限额排队、期间到期和从 0427 恢复在同一轮 Docker 验收。实际结果待测。交付 3/8，余 5（37.5%），HTTP 方法与路径 754/759，余 5（99.3%），Docker 验收 0/2，余 2（0.0%）。[候选库场景](../scripts/legacy_candidate_fixture.py) · [网关场景](../tests/auth_http/embeddings.rs) · [升级场景](../tests/session_upgrade.rs)

**待测 · Grok OAuth 的 WS 续接。** 在本地 Docker 复用三轮 WS 场景和本地模拟授权服务。计划先用到期令牌发起首轮，再通过管理员入口刷新同一账号后续接。核对上游两次收到各自的新令牌、第二轮的历史上下文、第三轮失败终态的实际用量，以及钱包的三笔对应扣费。升级场景从 0426 检查旧账号的授权标识，再替换并还原凭据，确认原连接的授权标识持续失效。还需覆盖刷新失败、代理变化和并发刷新。当前未执行功能或恢复验收。交付 3/8，余 5（37.5%），HTTP 匹配 754/759，余 5（99.3%），Docker 验收 0/2，余 2（0.0%）。[WS 场景](../tests/auth_http/grok_ws.rs) · [升级场景](../tests/session_upgrade.rs)

**待测 · Grok 会话压缩。** 本轮处于实现阶段。Docker 功能回归将复用 HTTP 同步、流式与 WS 三轮场景。核对显式路径及别名、普通入口触发提升、工具关闭、缓存标识移除、响应 ID、最后一段密文、多段摘要与实际扣费。继续提交压缩历史时核对缺密文、缺摘要和空项的处理；WS 第二轮及重放触发项的第三轮均应可按原生压缩查询。另检查上游已产生有效用量但没有密文时返回失败且仅结算一次，缺计量时保留待对账记录。实际结果待测。项目交付 3/8，余 5（37.5%），HTTP 路径匹配 754/759，余 5（99.3%），Docker 验收 0/2，余 2（0.0%）。[HTTP 场景](../tests/auth_http/responses_http.rs) · [WS 场景](../tests/auth_http/grok_ws.rs)

**待测 · Grok API Key 的三轮 WebSocket 调用。** 合成场景向同一账号先后提交两个映射到相同模型的别名，再切换到不同模型。前两轮应复用派生缓存标识，第三轮应更换。首轮搜索同时出现在单项事件和终态时应计费一次；第三轮的限额提示后带计量数据的失败应完成一次结算。需核对三条 WS 用量、上游请求 ID、缓存读取和钱包流水。当前尚未运行本场景。项目交付 3/8，余 5（37.5%），HTTP 路径匹配 754/759，余 5（99.3%），Docker 验收 0/2，余 2（0.0%）。[合成场景](../tests/auth_http/grok_ws.rs)

**待测 · Responses WebSocket 用量筛选与升级。** 复用显式及阈值桥接场景，在首轮发送压缩触发项，续接轮只提交增量，预期两行均可用 `ws_v2` 和原生压缩条件查出。核对客户端收到的摘要及密文、上游收到的能力声明、总扣费记录及拒绝后重试。升级场景从 0424 的一条旧 WS 和一条流式 HTTP 压缩记录检查分类与标记。实际运行结果待全量后端完成后在本地 Docker 记录。项目交付总数 8，完成 3，余 5（37.5%）。HTTP 路径总数 759，匹配 754，余 5（99.3%）。Docker 验收总数 2，完成 0，余 2（0.0%）。[功能场景](../tests/auth_http/responses_ws.rs) · [升级场景](../tests/session_upgrade.rs)

**Responses 网关 / 桥接重放与账号调度，未测。** 显式和阈值桥接各复用已有场景，分别模拟 HTTP 400 和 SSE error 事件，观察上游首次拒绝失效密文、同 Key 重连清理旧密文、另一 Key 原样发送三个步骤。重放场景另核对两份输入同步清理后前缀只出现一次。Grok OAuth 的同步与流式转发场景使用已清除重新授权提示的账号，核对上游调用和结算。实际结果待 Docker 验收。[桥接入口](../tests/auth_http/responses_ws.rs) · [前缀重放](../src/personal_keys/gateway/responses_ws/paid/replay.rs) · [Grok 调度](../tests/auth_http/responses_http.rs)

**账号管理 / Grok 重新授权提示，未测。** 在既有手动对账及后台刷新场景中，从原用量入口检查旧标记。预检和被拒绝的刷新应保留提示，成功刷新应清除提示，快照中的请求上限仍为 42。并发场景覆盖刷新期间标记、原因或时间有变化，以及未设置标记的账号。实际结果待全量重构后的 Docker 验收。[对账及用量场景](../tests/auth_http/grok_oauth.rs) · [并发标记场景](../src/accounts/refresh/grok.rs)

**Responses WebSocket / 共享池补充与复用，未测。** 复用账号调度阈值变更的 Docker 场景。实例上限为 2，预期准入复核拒绝时没有备用握手；改选可用账号后产生一个业务连接和一个空闲连接，面板显示 2，账务仅有第一笔。保留业务连接，以相同个人 Key 另发请求，预期从备用连接收到输入并按实际用量新增一笔。另在连接池容量场景核对实例满载时前台请求可收回其他账号的备用名额。实际结果待统一验收。[原生连接场景](../tests/auth_http/responses_ws.rs) · [连接池实现](../src/personal_keys/gateway/responses_ws/pool/connections/prewarm.rs)

**Live · 媒体到期与 Redis 映射到期，未测。** 并入现有迁移恢复和控制接口场景。候选库预期安装一条媒体已到期的原身份，另一条缺少 TTL 的记录计入无效窗口。两条控制地址分别核对原身份握手后收到 1011、其他有效身份收到 403、原映射到期后双方收到 404；核对并发数和已有库升级时的截止时间。实际结果待本地 Docker 验收。[候选库场景](../scripts/legacy_candidate_fixture.py) · [控制连接场景](../tests/auth_http/embeddings.rs) · [升级场景](../tests/session_upgrade.rs)

按维护者最新安排，完成全部后端功能后在本地 Docker 执行功能回归和迁移恢复。全项目正式验收共 2 项，已完成 0 项、剩余 2 项，完成率 0.0%。按功能合并以下历史场景；每轮实际测试后记录计划、结果、剩余问题和下一轮安排。

**Responses WebSocket / 带上下文的预热，未测。** 原生连接提交顶层 input_text、流式选项和客户端元数据，预期收到的空成功终态保留 usage 缺失，计费记录输入与输出均为零。客户端更新元数据、移除流式选项并重发同一文本时，上游应收到原响应 ID。显式及阈值 HTTP 桥接预期转发预热的流式选项、回传实际用量，下一轮将重复前缀与新增消息各发一次。原生预热先报告正用量、终态却报告零时，预期返回 502，保留发送中预留供对账。实际结果待 Docker 验收填写。[原生连接场景](../tests/auth_http/composite_ws.rs) · [桥接场景](../tests/auth_http/responses_ws.rs)

**Responses WebSocket / 桥接空输入预热，未测。** 复用显式及阈值桥接场景。发送省略 input 的预热首帧，阈值模式用 JSON 内部空白达到阈值。预期源站收到流式 POST 且已有一笔发送中预留，收到的请求保留 input 和 store 的省略语义。检查客户端返回的实际输出用量，通过响应 ID 续接一轮，再发送带空数组及显式 store=false 的预热。核对三轮的独立结算和钱包流水。实际结果待本地 Docker 执行。[合并场景](../tests/auth_http/responses_ws.rs)

**Responses WebSocket / 桥接工具调用，未测。** 在现有显式和阈值桥接场景中，第二轮声明自定义工具和命名空间函数，预期上游收到函数声明和指定的函数选择。分片参数应还原为客户端输入事件，终态保留调用身份、命名空间及函数名。下一轮提交工具结果，检查转发历史去重、结果关联及钱包扣款笔数。另发同名自定义工具和函数，预期 400 且无新增预留。实际运行结果待全量重构后填写。[现有 Docker 场景](../tests/auth_http/responses_ws.rs)

**Responses WebSocket / 桥接首轮临时服务故障，未测。** 复用显式及按阈值桥接的本地双账号场景。分别模拟 HTTP 503、空创建事件后的 SSE `error`、零用量 `response.failed`。预期第二个账号接手原预留 ID 和创建时间，首个账号的状态头不转发，每个成功轮次只产生一笔钱包扣款。候选耗尽及达到切换上限预期 1013，释放已拒绝的预留。后续轮次 503 只发送一次；首轮 503 附带用量及只有创建事件就断流时，保留未结算记录。实际结果待 Docker 执行后填写。[合并场景](../tests/auth_http/responses_ws.rs)

**Responses WebSocket / 客户端重连与 SSE 终态，未测。** 复用显式和按阈值桥接两种配置。显式桥接重连提交历史后，上游应仅收到新连接提供的输入并成功结算；仅带外部项目引用时预期关闭码 1008。按阈值配置的重连首帧携带响应 ID、缺少原生绑定时预期关闭码 1008，且拨号次数不增加。核对创建时间填充、沿用上游时间、提前收到 `[DONE]` 后仍识别真实终态，以及只有占位事件后断流时首个下游事件为 502 错误、已结算数保持不变。实际结果待 Docker 验收填写。[合并场景](../tests/auth_http/responses_ws.rs)

**Live 控制归属 / 旧库迁移，未测。** 并入配对快照的 Docker 迁移场景。合成的六条关闭记录预期安装一条、因目标绑定不符跳过一条、因窗口无效跳过三条、因 ID 摘要不符跳过一条。切换后在 Live 控制入口核对原身份 404、其他已准入身份 403，到原截止时间后两者均 404。核对余额、并发和用户用量。实际结果待 Docker 执行后填写。[候选库场景](../scripts/legacy_candidate_fixture.py) · [访问控制](../src/personal_keys/gateway/live/control.rs)

**账号迁移 · 分组对账，未测。** Docker 迁移轮复用绑定账号和关联子账号的场景。源分组已删除但目标状态不符时应冲突；模拟写入后优先级偏离时应回滚账号、绑定及调度通知；已绑定账号在目标移除一组、添加另一组、修改保留组的优先级并软删除原组后，预检应报告缺失、多出、优先级变化、分组状态变化各一条，重复导入保留目标编辑。候选归档演练按同一 PostgreSQL 快照核对分类计数。开发期 Rust 格式、默认与全特性的全部目标离线编译、两个 Python 脚本的语法检查均已通过。实际结果待 Docker 轮次填写。[账号场景](../tests/auth_http/accounts.rs) · [子账号场景](../src/accounts/import/linked_shadow/tests.rs) · [候选演练](../scripts/legacy_candidate_fixture.py)

**Responses 网关 · 轮次状态和账户隔离，未测。** 在显式桥接及阈值桥接的 Docker 场景中，首轮由客户端提供合成状态，上游返回替代值；次轮没有返回新值，第三轮应仍携带替代值。同线程重连预期恢复该值，memory 请求和同组另一把个人 Key 不继承主线程状态，管理员更换账号密钥后回带旧值的请求应使用新凭据且省略旧状态。成功两轮各结算一次，其余模拟拒绝轮次无预留。开发期 Rust 格式、默认与全特性的全部目标离线编译检查通过。实际功能结果待 Docker 验收填写。[网关场景](../tests/auth_http/responses_ws.rs)

**Responses 网关 · 自动桥接阈值，未测。** Docker 复用同一个多轮场景，对照连接池和显式桥接账号。预期连接池账号的首帧比阈值少 1 字节时发起原生 WebSocket 握手，等于阈值时向上游 POST；随后较小的续接帧仍走 HTTP。显式桥接账号在关闭自动切换时也走 HTTP。两种模式均检查最终结算行数与上游 400 后的预留。开发期格式检查、默认与全特性的全部目标离线编译已通过。实际功能结果待 Docker 轮次填写。[多轮场景](../tests/auth_http/responses_ws.rs)

**Responses 网关 · API Key 的 HTTP 桥接，未测。** Docker 回归计划使用合成账号，在同一条 WebSocket 上依次完成首轮请求、携带上一响应 ID 续接、触发上游 HTTP 400。预期上游收到两轮相应输入，无 WebSocket 控制字段或客户端 Cookie，非官方端点收到的请求已去除空推理档位 `none`。两轮成功请求各有一条结算，拒绝轮次无预留。开发期已通过 Rust 格式检查及默认特性、全特性的全部目标离线编译。实际功能结果待 Docker 验收填写。[复现场景](../tests/auth_http/responses_ws.rs)

**迁移 · Live 历史结算身份，未测。** 复用候选库用例：同一 Key、同一有效会话有三条用量时，预期报告一个重复身份、两条额外用量；另一 Key 下的同名会话单独计数。会话 ID 不匹配时计入无效身份。保持冷热计费键状态不变，仅替换一条用量的请求与会话 ID，对账摘要应改变。固定上游唯一索引下的 Docker 样本期望重复数为零。实际结果待 Docker 验收填写。[候选库用例](../src/bin/easyapi-users/billing_dedup/live.rs) · [Docker 演练脚本](../scripts/legacy_candidate_fixture.py)

**Grok 账号管理 · 部分账单快照，未测。** Docker 回归将复用已有的单账号与批量用量场景，通过账号列表和详情同时核对失败窗口、账单起止、产品用量和观测来源。预期两处读取一致，零用量可见，私有扩展字段及原始头不出现在响应中。开发期格式检查、默认与全特性的全部目标离线编译通过；实际功能结果待 Docker 验收填写。[既有场景](../tests/auth_http/grok_usage.rs)

**Live · 到期控制连接，未测。** 两个原入口共用既有场景。计划在 Docker 内用合法来源和原 Key 建立 WebSocket，预期 HTTP 101 后收到 1011 及关闭原因；用另一 Key 核对保留期内的 403 和保留期后的 404，再核对本人访问已关闭记录的 404、拒绝跨域时的 403 和 HTTP/1.0 的 426。已通过 Rust 格式检查，以及默认特性、全部特性下的全部目标离线编译。功能结果待 Docker 回归轮次填写。[网关用例](../tests/auth_http/embeddings.rs)

**Live · 租约释放、普通 HTTP 排队与旧库升级，未测。** 现有网关场景加入了已失去心跳但会话尚未到期的记录。预期有效租约可以续期，过期和关闭的租约不能续期；普通 Embeddings 请求在用户上限用尽时排队，会话关闭后转发一次。升级场景从 0422 重开数据库两次，核对原身份、会话截止时间、初始租约及空心跳。格式检查和默认、全特性两种配置的全部目标离线编译已通过。实际结果待 Docker 功能回归及迁移演练记录。[网关用例](../tests/auth_http/embeddings.rs) · [升级用例](../tests/session_upgrade.rs)

**Live · 两个建会入口共享用户并发，未测。** 复用现有场景中的一个有效会话、一个已关闭会话和一个已到期会话。用同一用户的另一把 Key 分别请求两个入口，上限为 1 时预期返回 429；调到 2 时预期进入设备证明检查，在无提供方的部署返回 503。实际功能结果待全量重构后的 Docker 回归填写。开发期格式检查、默认与全特性下的全部目标离线编译通过。[既有验收场景](../tests/auth_http/embeddings.rs)

**Live · 用户当前并发。** 已将三处读取合并到既有 Live 场景。输入为一个有效、一个过期和一个已关闭的合成会话。预期所属用户的仪表盘并发为 1，另一用户为 0；管理员按并发降序取第一页应显示所属用户和并发 1；运维面板应显示占用 1、排队 0。功能状态为未测，实际结果待 Docker 回归记录。[现有网关场景](../tests/auth_http/embeddings.rs)

**账号迁移 · Spark 子账号代理回退。** 在原有关联子账号恢复场景中加入备用代理。先将目标回退方式从备用代理改为直连，预检与正式导入均应报冲突并保持子账号数为零。修正策略后，预检应回滚，正式导入应创建一个子账号，复提应返回同一 ID。开发阶段的 Rust 格式检查、默认特性及全特性下所有目标的离线编译均通过。功能状态为未测，待全量重构后的 Docker 迁移恢复轮次执行。[合成场景](../src/accounts/import/linked_shadow/tests.rs)

**1195 · 个人 Key / Responses WebSocket 历史分支与工具结果，待 Docker 验收。** 已扩展既有组合网关场景。重连前先在原连接完成中间一轮，重连后指定倒数第二次响应 ID，预期复用该上游连接并按新一轮价格结算。工具调用场景中客户端省略上一响应 ID，预期合成上游收到该 ID，且用量正常入账。两个功能场景均未测；绑定过期、同名歧义、连接关闭和容量回收留待 Docker 功能回归。开发检查已通过：Rust 格式检查，以及默认特性和全特性两种配置下全部目标的离线编译。[组合网关场景](../tests/auth_http/composite_ws.rs)

**1194 · 原生 WS 的跨客户端响应续接，待 Docker 验收。** 复用计费和组合路由场景：首客户端正常结束连接，第二个客户端用相同 Key 和模型续接，合成上游逐连接核对上一响应 ID，并核对本轮实际价格和用量记录。另一把同用户、同分组的个人 Key 使用该 ID 时，应在转发前收到关闭码 1008。Docker 阶段还需验证等待期间撤权、响应绑定过期、并发竞争、物理连接失效和路由映射改变。功能场景均未测。Rust 格式检查、默认特性和全特性的全目标离线编译均已通过。[网关场景](../tests/auth_http/composite_ws.rs) · [取得指定连接](../src/personal_keys/gateway/responses_ws/pool/connections.rs)

**1193 · WS 跨客户端连接复用与等待取消，待 Docker 验收。** 扩展原网关用例，让一个合成上游只接受一次 TCP 握手，两个先后连接的客户端使用同一 Key，共完成三轮预热，再撤销 Key 核对连接回收。池内场景检查账号容量为 1 时的队列满、取消让位、槽位释放通知及 dedicated 满载拒绝。功能轮还需实测代理或凭据变更、不同个人 Key 的隔离、上游断连和排队期间撤权。功能场景均未测。Rust 格式检查及默认特性和全特性的全目标离线编译均已通过。[网络场景](../tests/auth_http/responses_ws.rs) · [队列场景](../src/personal_keys/gateway/responses_ws/pool/connections.rs)

**1192 · 账号管理 / WS 轮次并发，待 Docker 验收。** 已扩展管理端实时监控场景，等待握手时核对账号并发为 1，此时第二个请求应因账号忙收到 1013。首轮完成后核对账号并发为 0、仪表板连接数为 1。池满时另一个已认证客户端可先建立入站连接，发起轮次时应收到连接池忙的 1013。配置场景覆盖 YAML、环境覆盖、按系数向上取整、硬上限及两种路由模式的零并发。Docker 阶段还需验证 HTTP 与 WS 同时抢一个账号、换号和取消后槽位释放。功能场景均未测。Rust 格式检查、默认特性和全特性的全目标离线编译均已通过。[网关场景](../tests/auth_http/responses_ws.rs) · [配置场景](../src/gemini_config/openai_ws.rs)

**1191 · Responses WebSocket 长响应与中断，待 Docker 验收。** 复用原网关场景检查省略类型和模型的续轮、非法 JSON 与 append 的关闭码及原因。计费场景用合成上游发送二进制 created 事件后断线，预期依次得到同一 ID 的失败终态和 1011 关闭，已结算用量条数保持原值。Docker 阶段还需调短读写超时，验证持续输出可超过单次读取时限、只有控制帧时按时终止，以及慢客户端断开后有真实终态用量的结算。功能场景均未测。Rust 格式检查、默认特性和全特性的全目标离线编译均已通过。[入站场景](../tests/auth_http/responses_ws.rs) · [计费断线场景](../tests/auth_http/composite_ws.rs)

**1190 · Responses WebSocket 出站与轮间读取，待 Docker 验收。** 复用原连接池场景，检查合成上游收到账号版本路径、查询参数与合法认证头，后续二进制 JSON 请求可完成。代理场景核对 CONNECT 的已检查地址、握手 Host、101 验证及双向帧。功能轮还需核对修改代理后旧连接不能继续使用、首帧超时关闭码 1008、轮间超时关闭码 1000、轮间超时设零。还需验证原布尔字段与新模式值冲突时的优先级，以及强制 HTTP 后的选号结果。以上场景均未测。Rust 格式检查以及默认和全特性两组全目标离线编译已通过。[网关场景](../tests/auth_http/responses_ws.rs) · [隧道场景](../src/proxies/forward/public_image.rs) · [配置与模式场景](../src/gemini_config/openai_ws.rs)

**1189 · Key 并发排序与 WebSocket 槽位，待 Docker 验收。** 复用合成会话，预期仅未关闭且未过期的记录计入对应 Key，按当前并发正反排序时第一页分别返回低负载与高负载 Key。WebSocket 空闲时详情为 0，阻塞在上游握手时为 1。功能轮另核对 HTTP 排队、取消、重试、WebSocket 单轮结束及连接上限的 429 与 Retry-After。功能场景均未测。本轮 Rust 格式检查、默认及全特性两组全目标离线编译均已通过。[Live 列表场景](../tests/auth_http/embeddings.rs) · [WebSocket 占用场景](../tests/auth_http/responses_ws.rs)

**1188 · 个人 Key 导入及最近使用 IP，Docker 待验收。** 迁移轮核对两次生成的候选库与源 Key 数量，检查空分组、重复组及已删除凭据。功能轮从用户列表、管理员用户 Key 列表、单条详情及用量详情读取地址，覆盖新旧用量同一时刻、后续请求、无地址及清理回退。预期列表选择最新可见且有地址的记录。开发阶段通过 Rust 格式检查、默认和全特性全目标离线编译、候选库脚本 Python 语法检查。上述功能场景均为未测。[混合用量场景](../tests/auth_http/mixed_history.rs) · [导入兼容场景](../src/personal_keys/legacy.rs) · [候选库脚本](../scripts/legacy_candidate_fixture.py)

**1187 · 账号批量编辑与 OAuth Responses 工具，Docker 待验收。** 功能轮计划从原面板按选择与筛选保存地址和模式；核对省略凭据、同地址重提清除旧探测结果、仅改模式保留快照、选中影子时整批回滚。发起普通与 Compact 请求，核对默认保留、启用后摊平、同名冲突、image_gen 保留、历史调用以及 JSON 和 SSE 回执中的工具名称。核对事件原有序号。本轮已通过 Rust 格式检查及默认、全特性两组全目标离线编译。实际功能结果均为未测。[批量编辑场景](../tests/auth_http/account_bulk_update.rs) · [旧快照场景](../tests/auth_http/accounts.rs) · [工具转换场景](../src/personal_keys/gateway/responses_ws/http/response_input.rs)

**1186 · 编辑停调规则、批量策略与上游账号密钥，Docker 待验收。** 本轮合成用例覆盖 OAuth 停调规则顺序、密钥脱敏、批量策略合并、无效错误码回滚、空对象无改动及显式关闭。上游账号场景覆盖仅改地址、显式换钥及凭据校验值更新。Docker 功能轮从原页面补验关闭最后一个开关后的重新打开、Spark 影子拒绝，以及合成上游错误触发所选规则。开发检查已通过 Rust 格式、默认配置与全特性的全目标离线编译，以及前端 vue-tsc 类型检查。实际功能结果均为未测。[HTTP 场景](../tests/auth_http/accounts.rs) · [规则匹配](../src/accounts/temp_rules.rs)

**1185 · 套餐反馈、Spark 继承与旧记录筛选，Docker 待验收。** 复用合成上游的付费 Responses 和 Compact 探测，核对收到 429 后的套餐详情、列表过滤。OAuth 场景核对同名套餐修复旧校验值、Spark 继承、子账号凭据不变和过时响应丢弃。迁移场景核对候选库缺少子账号套餐行时的首次绑定，以及预检和重跑。原列表场景加入 NULL 套餐筛选。实际功能状态均为未测。[网关路径](../tests/auth_http/responses_account_state.rs) · [Compact](../tests/auth_http/account_connection.rs) · [OAuth 与 Spark](../src/accounts/openai_ws/shadow_tests.rs) · [首次绑定与重跑](../src/accounts/import/linked_shadow/tests.rs)

**1184 · 连续 INTERNAL 500 与恢复，Docker 待验收。** 用可控上游分别返回指定 INTERNAL 错误、混合错误及成功回复，核对手动、定时和 Gemini 原生请求是否按整轮计数。检查第二轮沿用首次到期时间、图片模型不增加账号轮数、成功清零，核对第三轮禁用开关及自定义暂停时长。迁移轮用配套快照核对有效计数、过期跳过、重复导入和恢复。已加入固定窗口的合成场景。实际功能结果为未测。计数与图片场景（旧路径 `src/accounts/connection_test/antigravity/tests.rs`） · [迁移采集](../src/bin/easyapi-users/antigravity_internal_errors.rs)

**1183 · 模型限流和额外积分，Docker 待验收。** 场景覆盖短等待后成功、长等待后再次探测、临时容量不足、默认关闭积分、免费额度耗尽后按开关使用积分、已限流模型首发积分及积分耗尽写回。预期核对上游收到的请求次数、积分字段和账号保存的冷却期限。实际仅完成格式、默认配置及全特性编译检查。功能状态为未测。合成上游场景（旧路径 `src/accounts/connection_test/antigravity/tests.rs`）

**1182 · 连接探测的首帧、取消和重试，Docker 待验收。** 复用缺少刷新令牌的账号，先读取开始事件并断开，核对暂停状态和租约。再次探测并读取终止事件，核对失败原因和暂停时间。合成上游按顺序返回 502、成功以及命中临时暂停规则的 502，核对重试发送相同请求、命中规则后结束并保存暂停状态。已编译用例，尚未执行。[首帧与取消](../tests/auth_http/accounts.rs) · 重试与暂停规则（旧路径 `src/accounts/connection_test/antigravity.rs`）

**1181 · 账号探测与迁入项目，Docker 待验收。** 合成上游场景检查默认套餐选择与嵌套项目 ID 提取。旧账号场景需核对项目写回、查找失败后继续使用备用项目、五分钟内重复探测以及回填期间换凭据。复用缺少刷新令牌的 HTTP 场景核对弹窗事件、暂停十分钟及租约释放。本阶段仅编译用例，实际功能结果待记录。[上游场景](../src/accounts/refresh/antigravity.rs) · [账号场景](../tests/auth_http/accounts.rs)

**1180 · 账号连接探测，Docker 待验收。** 计划在同一合成账号执行手动与定时探测，核对请求模型、映射、项目、单条文本回显、定时历史。复用凭据变化、刷新失败和代理异常场景，核对失败时的账号状态。模型映射及合并回执用例仅编译，功能测试未执行。用例（旧路径 `src/accounts/connection_test/antigravity.rs`）

**1179 · Antigravity 账号用量，Docker 待验收。** 合成上游场景覆盖 62.5% 的五小时用量、模型整数百分比、分组窗口顺序与积分精度，套餐服务失败时保留其他额度。普通读取应命中缓存，强制刷新遇到 403 验证要求时应返回验证状态和链接。复用缺少令牌的 HTTP 场景核对单查与批查，以及批量中不存在的账号单独报错。上述场景与原页面均未执行。[合成上游场景](../src/accounts/antigravity_usage/mod.rs) · [HTTP 用例](../tests/auth_http/accounts.rs)

**1178 · 账号管理 / 用量刷新，Docker 待验收。** 单账号刷新后核对窗口重置时间、5 小时统计、Sonnet 及 Fable 周额度。随后批量读取账号，核对百分比和被动快照。复用原 HTTP 场景检查合成账号与专用传输的差异。新增合成回执场景覆盖 Fable 零值、较旧回执重放与换凭据后拒绝写回。真实上游响应、并发缓存和原页面操作均待 Docker 验收。[HTTP 场景](../tests/auth_http/accounts.rs) · [回执场景](../src/accounts/claude_usage/mod.rs)

**1177 · Key 查询与模型目录，Docker 待验收。** 复用混合账本场景，从原 Key 查询入口核对新旧记录累计 2 次、9 个 token、实扣 0.0000000101，检查同一用户另一把 Key 的零用量，并核对从旧个人账本读取 14 位小数的账号成本。按结束日期过滤模型后仍能查看总体用量。复用简易模式零余额且用满窗口的场景，核对模型目录别名和 Antigravity 用量入口。以上场景均未执行。[混合账本用例](../tests/auth_http/mixed_history.rs) · [简易模式用例](../tests/auth_http/messages.rs)

**1176 · Docker 待验收。** 关闭分组 Live 开关，分别用有效 Key 请求建会和两条控制路径。每次从空的最近使用时间开始，预期请求返回 403，随后从用户 Key 详情读到时间戳。本轮未执行功能场景。[HTTP 验收用例](../tests/auth_http/embeddings.rs)

**1175 · Docker 迁移场景待执行。** 为已关闭会话添加其他 Key 的同号高费用记录，预期原 Key 的时长、费用和路由仍匹配。为仅有归档扣费键的观察中会话添加其他 Key 的同号用量，预期原 Key 仍归为有扣费键且缺少用量。两条会话均应计入跨 Key 同号统计。修正既有期限分组断言，并使用非空的合成订阅 ID 检查输出脱敏。本轮未执行场景。[合成迁移用例](../scripts/legacy_candidate_fixture.py)

**1174 · Docker 功能与迁移场景待执行。** 现有混合文件用例覆盖恰好 100 字节的中文混合名称、超长名称、嵌入空字符和重复提交，预期只创建一条有效记录。同源迁移用例增加 100 个汉字的旧名称回显。Bedrock 计数用例改从管理员创建入口建号，再通过编辑接口解绑和绑定分组，预期依次返回 503 和供应方能力错误 404，冷却期间返回 503，计费用量为零。本轮未运行上述场景。[导入与恢复用例](../tests/auth_http/accounts.rs) · [计数用例](../tests/auth_http/count_tokens.rs)

**1173 · Live 扣费关联，待 Docker 迁移验收。** 在同一批历史用量中准备只命中当前表、只命中归档表、同时命中、没有幂等键和会话标识异常的样本。保持汇总笔数，调换两条记录的当前与归档归属，预期候选校验能定位为 Live 关联差异。用相同请求 ID 配不同 Key，预期按各自 Key 查询。省略 Redis 再执行，持久记录对账应可用；提供 Redis 时，另核对已到期和仍有效的未关闭通话中已有扣费键的笔数。本轮功能及恢复场景均未执行。[候选库用例](../src/bin/easyapi-users/billing_dedup/live.rs) · [切换核对](../src/bin/easyapi-users/live_cache.rs)

**1172 · Vertex 消息计数，功能未测。** 在已有 Claude 计数功能轮用同一绑定账号请求两个路径，核对映射型号、地区、Google Bearer、请求体版本和实际返回的 input_tokens。重复请求和上游 429 后核对余额与付费回执数。使用无效签名密钥时预期 502，响应中不包含原凭据；仅允许 OAuth 的分组不应选中服务账号。开发期仅做格式和编译检查。[地区与端点场景](https://github.com/AsukaCC/EasyApi/blob/dfda81d802774b467f03f3d402cc61a3173fa5ae/src/accounts/dispatch/vertex_messages.rs) · [已有计数用例](../tests/auth_http/count_tokens.rs)

**1171 · Bedrock 应用配置，待 Docker 功能回归。** 在既有 Bedrock 同步和流式 Messages 场景中加入不透明 ARN 和短 ID。使用合成 AWS 控制面响应覆盖单地区、多地区同型号、型号冲突、标识不匹配和拒绝读取。成功时核对配置查询的 GET 签名、InvokeModel 的 POST 路径、显式价格与目录回退、模型上限、上游标识和单次扣费。失败时核对无推理请求、无预留。缓存有效期内修改同一代理端点或轮换凭据后，应重新查询。替代 1169 中不透明 ID 一律拒绝的预期。以上场景均未执行。[解析场景](https://github.com/AsukaCC/EasyApi/blob/171bb0b5bf23b28e8f85991cce2bef42f3a60e94/src/personal_keys/gateway/count/bedrock_profile.rs) · [AWS 签名](../src/accounts/connection_test/bedrock.rs)

**1170 · 账号自动探测，待 Docker 功能回归。** 复用创建、编辑普通 OpenAI API Key 的场景，用合成上游分别返回带工具调用的成功响应、404 和无法判定的响应。核对账号能力值和系统日志的级别与字段。在延迟响应期间分别修改备注、同一 ID 的代理端点和强制模式，核对有效结果只更新能力字段，过期结果不写回。上述场景均未执行。[探测与判定](../src/accounts/responses_probe.rs) · [账号场景](../tests/auth_http/accounts.rs)

**1169 · Bedrock ARN 与 Live 旧用量，功能未测。** 功能轮将复用同一账号，分别用基础模型 ARN 和系统推理配置 ARN 发起 Messages，核对签名路径的单段编码、价格优先级、实际模型回执和缓存上限。应用推理配置只有不透明 ID 时，检查准入在上游调用前拒绝。迁移轮在候选库对调两条等额 Live 记录的时间或请求型号，预期逐行对账失败，恢复原值后应通过。开发阶段仅进行 Rust 格式和编译检查。[计量场景](../src/personal_keys/gateway/messages/models.rs) · [目录价格](../src/model_channels/catalog.rs) · [路径场景](../src/accounts/connection_test/bedrock/tests.rs) · [Live 对账场景](../src/bin/easyapi-users/archive/live.rs)

**1168 · Bedrock 消息，功能未测。** Docker 验收计划复用同一组合成账号和 Key，分别用 API Key 与带临时令牌的 SigV4 调用同步和流式入口。核对地区映射、模型回显、缓存及 token 计量、分片 CRC 错误、客户端断开和重复请求的扣费结果。模拟指定 5xx 内容过滤应返回 400，模型级 429 应只影响该型号。实际仅检查 Rust 格式、默认和全特性全目标编译，以及回执 INSERT 的字段与参数个数。尚无功能轮次、AWS 调用或迁移演练结果。[解码用例](https://github.com/AsukaCC/EasyApi/blob/171bb0b5bf23b28e8f85991cce2bef42f3a60e94/src/personal_keys/gateway/messages/bedrock.rs) · [转发与结算](../src/personal_keys/gateway/messages.rs) · [模型冷却](../src/accounts/cooldown.rs)

**1167 · Bedrock 计数，功能未测。** Docker 功能轮从原备份导入 Bedrock 账号，分别在未绑定、绑定可用和冷却状态请求计数。预期未绑定或冷却时返回容量错误；可用时两个计数路径均返回 404、`not_found_error` 和固定 Bedrock 提示，即使模型未命中账号的可选显式映射。核对付费回执为零，混合账号池按实际选中的账号返回结果。开发阶段仅进行 Rust 格式和编译检查。[验收用例](../tests/auth_http/count_tokens.rs) · [计数调度](https://github.com/AsukaCC/EasyApi/blob/171bb0b5bf23b28e8f85991cce2bef42f3a60e94/src/personal_keys/gateway/count/native.rs)

**1166 · Vertex 日期模型，功能未测。** Docker 功能轮复用上阶段的同步和 SSE 场景，分别核对 Sonnet 4.5 日期模型、百万输入上限模型，以及未知日期在派发前被拒绝。预期检查账号模型地区覆盖、目录价和显式渠道价、缓存超过 20 万 token 的有效回执、重复请求和进程恢复后只结算一次。迁移轮核对旧记录和新记录的请求模型、上游版本及管理员筛选。本轮仅做格式与编译检查。[修订版用例](../src/personal_keys/gateway/messages/models.rs) · [历史查询](../migrations/0418_vertex_messages_revision.sql)

**1165 · Anthropic Vertex 付费消息，功能未测。** 后端完整后，在本地 Docker 从原账号页面配置服务账号，通过个人 Key 分别发起同步消息和 SSE。预期选用对应项目和地区的预测方法，请求体携带 Vertex 版本且移除 model，仅保留许可的 beta，正常返回后按实际用量结算一次。再覆盖仅允许 OAuth 的分组、代理、授权失败的预留释放，以及响应头和 SSE 中的凭据回显。当前仅做 Rust 格式与编译检查，尚无功能验收结果。[请求头约束与编译用例](https://github.com/AsukaCC/EasyApi/blob/dfda81d802774b467f03f3d402cc61a3173fa5ae/src/accounts/dispatch/vertex_messages.rs) · [转发和结算](../src/personal_keys/gateway/messages.rs)

**1164 · 账号容量随数据迁移，功能未测。** Docker 迁移轮复用配套数据库与 Redis 场景，核对跨页会话成员、已分组与未分组绑定、当前分钟计数及报告脱敏。账号导入场景先预检并确认回滚，再正式绑定，检查原到期时间、已过期绑定、已有目标绑定及跨分钟行为。清除目标会话后重跑原备份，预期保留首次回执且不恢复已清除状态。开发阶段已通过 Rust 格式检查、默认及全部特性的离线编译检查，以及两个 Python 脚本的语法检查。SQLite 升级、接口行为与页面结果待实际执行。[配套快照](../scripts/legacy_candidate_fixture.py) · [绑定与重跑](../tests/auth_http/accounts.rs)

**1163 · 消息队列，功能未测。** Docker 功能轮用同一合成中继并发发送两条用户消息，在上游响应头与最后一帧之间观察第二条开始时间；核对不同账号、两种账号类型、旧开关和全局模式。随后覆盖工具结果与计数跳过、锁到期、软等待超时、断连释放、换账号重试及分钟负载边界。断连时比对已发送请求的计费与排队期间取消的回执。合成中继场景加入同一会话先成功再失败的操作，预期详情仍计一个活跃会话，新会话仍受上限约束。实际运行了 cargo fmt 的全工作区格式检查，以及默认和全部特性的离线 cargo check，均通过；功能结果待 Docker 执行后登记。[中继场景](../tests/auth_http/messages.rs) · [租约场景](../src/load/message_queue.rs) · [请求分类](https://github.com/AsukaCC/EasyApi/blob/171bb0b5bf23b28e8f85991cce2bef42f3a60e94/src/personal_keys/gateway/count/queue.rs) · [节流边界](../src/gemini_config/user_message_queue.rs)

**1162 · 账号会话容量与窗口费用，功能未测。** Docker 功能轮复用合成中继账号：检查仅计数、付费占位、同会话续用、满额拒绝新会话、恰好到期、未获上游服务的请求释放占位，并比对账号详情与分组容量。费用场景把上限设为页面返回的实际标准费用，分别请求新会话和已绑定会话；补充十进制预留上界场景。并发同会话中的单次失败、部分流中断后的计量和重启恢复纳入验收。实际结果待 Docker 执行后填写。[串联场景](../tests/auth_http/messages.rs) · [费用边界](../src/accounts/dispatch/capacity.rs)

**1161 · 账号容量与 RPM，功能未测。** Docker 功能轮计划复用中继场景，依次执行计数和付费消息，核对计数增量与单次回执。用分层和粘性豁免两种策略比较新会话、已绑定会话在阈值和缓冲边界的选路，同时检查换分钟、SSE 中断、重复请求及原账号和分组容量页。当前仅完成合成场景编写，实际通过数待运行后登记。[阈值场景](../src/accounts/dispatch/capacity.rs) · [网关场景](../tests/auth_http/messages.rs)

**1160 · 账号编辑、计数和付费消息共用中继，功能未测。** Docker 功能轮计划以合成账号导入绑定代理，检查两条路径、中继收到的代理参数、1h 缓存和结算回执，再检查空地址及未获准地址的拒绝行为。编辑场景覆盖两种授权账号的地址回显、修改、移除和 API Key 对照。运行时结果待验收时填写。[网关场景](../tests/auth_http/messages.rs) · [编辑场景](../tests/auth_http/accounts.rs)

**1159 · 普通 Anthropic 网关与缓存归类，功能未测。** Docker 功能轮合并核对 OAuth 与 Setup Token 的计数、同步和 SSE、仅 OAuth 分组、模型映射和 beta 策略。合成选择场景涵盖固定地址、授权头、访问令牌到期与 401 冷却。缓存验收时对比原请求断点、客户端收到的 5m/1h 明细、实际扣款及用量页标记，同时检查 API Key 对照、续签时权限撤销和重试只扣一次。真实上游接受情况和全部金额待实际执行。[选择场景](../src/accounts/dispatch/anthropic_oauth.rs) · [缓存场景](https://github.com/AsukaCC/EasyApi/blob/dfda81d802774b467f03f3d402cc61a3173fa5ae/src/personal_keys/gateway/messages/cache_ttl.rs) · [同步与流式场景](../tests/auth_http/messages.rs)

**1158 · 旧账号备份与当前模型指纹任务，功能未测。** Docker 迁移轮复用账号首次绑定场景。预期源缺键时拒绝备份注入，显式任务 ID、Key 或状态不同均返回 409，预检不落库。省略任务的备份在首次绑定后应能回读源任务；取消后清除幂等收据、重放原备份，预期仍显示已取消。实际功能结果待 Docker 执行。开发阶段仅进行 Rust 格式与编译检查。[合并场景](../tests/auth_http/accounts.rs) · [冲突诊断](../scripts/import-account-backup.py)

**1157 · 模型指纹采样与普通探测，功能未测。** Docker 功能轮按原面板验证两类 Anthropic 账号的选模、提交、队列领取、历史结果及计费。采样在读足答案后仍须采集终态用量，单轮多个事件的累计计数只计一次；403 后应保留失败状态，撤销和重复请求按原回执核对。普通探测复用已有模拟上游场景核对自定义提示词及纯空白输入。新增采样场景使用合成账号和流事件；开发期只检查 Rust 格式与默认、全特性全目标编译。真实上游接入、并发扣费、功能回归及迁移演练均待执行。[请求与账号分流](../src/accounts/fingerprint/jobs/wire.rs) · [流式用量场景](../src/accounts/fingerprint/jobs/wire/stream.rs) · [普通探测场景](../tests/auth_http/account_connection.rs)

**1156 · 账号测试弹窗与定时探测，功能未测。** Docker 功能轮在原弹窗核对两种 Anthropic 账号的选模、默认模型、缺令牌、成功流、403 错误和定时测试记录。合成场景覆盖固定上游地址、Bearer、文本事件内出现凭据时中止、两类管理 Key 的权限及收到响应头后撤销全权限 Key。撤销早于发起探测时预期结束于错误事件，模拟上游调用次数不增加。真实供应方是否接受此客户端尚待授权环境验证。本轮开发检查限 Rust 格式和默认、全特性全目标编译。[请求与选模](../src/accounts/connection_test/claude.rs) · [弹窗及权限场景](../tests/auth_http/account_connection.rs) · [流事件](../src/accounts/connection_test/text.rs)

**1155 · 账号保护管理与备份绑定，功能未测。** Docker 功能轮复用账号保护场景，核对普通用户拒绝、未知账号返回 404、无效模式和不适用的账号返回 400、通过 apply 请求原生基线返回 500，以及失败前后账号版本和密文一致。迁移轮覆盖已核对为空的来源、显式值冲突、缺少还原快照、数值 2 和 2.0、预检回滚、重复应用保留账号修订及关闭后重跑。冲突预期返回 409；首次成功后只产生一个绑定。本轮仅检查 Rust 格式与默认、全特性全目标编译。数据库升级、HTTP 场景及回退演练留到后端重构完成后的 Docker 轮次。[合并场景](../tests/auth_http/accounts.rs) · [导入器](../scripts/import-account-backup.py)

**1154 · Live 两个控制入口，功能未测。** Docker 功能轮复用既有分组、Key 和 Live 建会场景。使用合成通话分别覆盖未鉴权、分组禁用、记录缺失、关闭、过期、同一用户使用另一把 Key、缺少升级头、不同来源和同源请求。预期未鉴权返回 401，分组禁用或越权返回 403，本人无有效通话返回 404，普通 GET 携带升级提示返回 426。活动会话完成握手前置检查后，在没有上游提供方时返回 503。本轮 Rust 格式、默认特性及全特性全目标编译检查通过。Docker 场景和数据库升级尚未执行，上游控制帧、断线重连和实时结算待实现并验收。[合并场景](../tests/auth_http/embeddings.rs) · [控制入口](../src/personal_keys/gateway/live/control.rs)

**1153 · 参考图输入与回执升级，功能未测。** Docker 功能轮复用原生 Responses 用例，覆盖 Responses 同步、SSE、Responses 转 Chat、Chat 转 Responses、Chat 原生转发五种模式。分组关闭生成权限时，预期文本回复成功，原生保留文件 ID，Chat 保留图文顺序。五种模式各自上报 10 个输入（含 4 个图片、3 个缓存，其中 1 个为缓存图片）和 2 个输出时，预期各扣一次 0.00004200，重复请求返回 409，无图片输出记录。迁移轮在既有 Grok 场景增加 0409 已结算 WebSocket 回执。本次开发检查通过 cargo fmt 与默认、全特性两种全目标 cargo check（锁定依赖、离线）。五个 HTTP 场景和迁移场景均未执行，实际结果待全量后端完成后在 Docker 记录。[HTTP 场景](../tests/auth_http/responses_http.rs) · [升级场景](../tests/session_upgrade.rs)

**1152 · Live 建会与迁移预检，功能未测。** 复用两个建会入口的 multipart 场景，编码后的会话指定停用模型，预期均返回 400 并给出停用原因。迁移轮复用九条合成 Redis 记录，预期识别一条映射早于通话截止到期，一条未关闭记录没有有效期，一条未关闭记录截止未知。控制权预期三条状态一致、四条缺字段、两条状态与持有者不一致。报告中不得出现持有者原值。已通过 Rust 格式检查、默认及全特性的全目标离线编译、Python 迁移场景脚本的语法编译。实际请求、迁移和恢复均待执行。[建会场景](../tests/auth_http/embeddings.rs) · [迁移场景](../scripts/legacy_candidate_fixture.py)

**1151 · WebSocket 参考图和历史续轮，功能未测。** 已将参考图、回传图片结果、按响应 ID 继续文本会话合并到原功能场景。预期首轮仅计一张图；次轮返回文本，10 个输入 token 中有 6 个图片输入，3 个缓存命中中有 2 个图片 token，按次收 0.012。关闭生成开关后，只传文本并引用上轮响应，预期继承图片上下文，经渠道 token 报价算得费用 0.00004200；随后显式请求出图应收到 1008。开发期已通过格式检查及默认特性、全特性的全目标离线编译。以上金额、权限和迁移约束均待重构后在 Docker 验证。[合并功能场景](../tests/auth_http/composite_ws.rs) · [旧库场景](../tests/session_upgrade.rs)

**1150 · Responses WebSocket 图片工具，功能未测。** Docker 功能回归复用现有多轮连接场景。首轮预览可见，单项和终态重复报告同一张图时，预期仅收一次 2K 图片费用 0.025。次轮继承型号且没有出图，预期仅收该轮文本费用 0.012。撤权后再请求图片，预期连接以 1008 关闭，上游收帧数和扣款均不增加。迁移轮另核对升级后 HTTP 图片报价仍不可改写。已通过 cargo fmt 格式检查及默认特性、全特性的全目标离线 cargo check；功能和迁移场景均待执行。[功能场景](../tests/auth_http/composite_ws.rs) · [升级场景](../tests/session_upgrade.rs)

**1149 · 普通 Responses HTTP 图片工具，功能未测。** 复用原生 OpenAI 工具回归。① 请求 4K、组内仅有 1K 账号，预期 400 并指出档位。② 声明工具而未出图，预期按 6 个输入、1 个输出 token 结算。③ JSON 终态返回两张不同尺寸的图，预期按 2K 档计两张。④ SSE 单项事件与终态重复报告第一张图，预期仍为两张。⑤ 显式 token 报价与独立图片端点按张开关并存，预期混合请求按 token 计费，重复请求键返回 409，同一回执只扣款一次。本轮已通过 cargo fmt 格式检查，以及默认特性和全特性的全目标离线 cargo check。上述五个场景均待全量重构后的 Docker 回归。[HTTP 场景](../tests/auth_http/responses_http.rs)

**1148 · 网关 / 工具参数修复，功能未测。** Docker 计划沿用 1147 双轮 WebSocket 与 HTTP 工具场景。WebSocket 发送含空类型、空 required 和不兼容 pattern 的函数声明，预期上游只收到修复后的 object 声明并继续返回调用结果。HTTP 同时提交缺少根类型和已补根类型的同名命名空间，预期工具修复后可去重；真正的冲突仍返回 400。检查对象分支推断、删除不支持的 patternProperties 后放开额外属性，以及保留 default 中的原始内容。补充的原始 JSON 用例核对重复键、示例、混合分支、同一请求重选平台。开发检查已通过 `cargo fmt --all -- --check` 和 `cargo check --workspace --all-targets --locked --offline`，后者分别使用默认特性及 `--all-features`。实际功能结果及扣款待 Docker 验收。[HTTP 场景](../tests/auth_http/responses_http.rs) · [WebSocket 场景](../tests/auth_http/composite_ws.rs) · [重复键与平台切换](../src/personal_keys/gateway/responses_ws/tool_schema.rs)

**1147 · 网关 / Responses Lite，功能未测。** Docker 回归沿用原 HTTP 工具场景，分别提交同名冲突定义和完全相同的定义，预期前者返回 400，后者成功转发一份声明，并保持声明 ID 与引用配对。沿用 1146 的 WebSocket 双轮结算场景，首轮主动请求并行调用，同时启用 Lite；预期模拟上游收到串行设置、覆盖全部轮次的推理上下文以及过滤后的客户端工具，第二轮仍可提交结果。开发阶段已通过 `cargo fmt --all -- --check`、默认及全特性的全目标离线 `cargo check`。实际功能与扣款结果待全量重构后在 Docker 验收。[HTTP 场景](../tests/auth_http/responses_http.rs) · [WebSocket 场景](../tests/auth_http/composite_ws.rs)

**1146 · 网关 / WebSocket 工具调用，未测。** 复用复合分组 WebSocket 场景：首轮同时声明客户端图片命名空间和查询时间的函数，模拟上游只应收到账号策略允许的函数，工具选择与禁用并行选项应保留。客户端应收到带同一调用 ID 的参数增量、结束事件与终态输出。次轮省略型号，用上一响应 ID 提交工具结果；原有断言继续核对跨连接引用拒绝、实际选用型号、结算记录数、扣款笔数和余额。开发检查已通过 `cargo fmt --all -- --check` 和 `cargo check --workspace --all-targets --locked --offline`（默认特性及追加 `--all-features` 各一次）。两轮工具调用、扣款与余额的实际结果待本地 Docker 验收。[可复现的两轮场景](../tests/auth_http/composite_ws.rs) · [终态用量](../src/personal_keys/gateway/responses_ws/paid.rs)

**1145 · 渠道设置 / 旧桥接开关与账号图片工具策略，未测。** Docker 功能回归沿用渠道更新与 Responses 实际出站场景。保存活动渠道的 OpenAI 桥接与搜索模拟维度，预期回读一致；通过管理接口将账号策略改为 strip，随后发送携带客户端图片命名空间的 Codex 文本请求，预期模拟上游收到文本且没有该命名空间。另核对继承、其他函数和命名空间、托管工具的权限拒绝、WebSocket 重新选中不同策略账号和完整性拦截。本批次 cargo fmt 检查、默认及全特性的全目标离线 cargo check 均通过。功能结果待全量后端重构后在 Docker 记录。[渠道场景](../tests/auth_http/channels.rs) · [HTTP 场景](../tests/auth_http/responses_http.rs) · [WebSocket 场景](../tests/auth_http/composite_ws.rs) · [过滤边界](../src/personal_keys/gateway/responses_ws/image_intent.rs)

**1144 · 渠道管理 / Bedrock CC 与分组模型转发，未测。** Docker 功能回归将复用原 Messages 模拟上游场景，先发送普通渠道请求，再用管理 API 建立绑定分组并启用兼容开关的活动渠道。预期保存成功，下一次 Messages 调用补齐版本和输出上限、清除不兼容字段、分别过滤请求体和请求头的 beta，并使工具结果引用与修正后的调用 ID 一致。分组规则场景覆盖空串、全空白、精确匹配、重叠前缀和目标同名；另核对关闭开关、CountTokens 及切换账号后实际出站内容。本批 cargo fmt 检查、默认及全特性 cargo check 全目标离线编译已通过。场景结果待全量重构后的本地 Docker 功能回归。[Messages 场景](../tests/auth_http/messages.rs) · [分组规则](../src/groups/mod.rs) · [账号重选](https://github.com/AsukaCC/EasyApi/blob/171bb0b5bf23b28e8f85991cce2bef42f3a60e94/src/personal_keys/gateway/count/switch.rs)

**1143 · 平台用户和账号备份迁移，未测。** Docker 迁移轮复用旧用户夹具：在合成哈希的盐或校验值末位写入不合法的填充位，预期报告两条编码问题、零写入；有效用户沿用原登录及二次认证场景。候选预检、发布及独立重建需比对 verified_totp_bindings 和源绑定数。ZIP 复用两份账号文件，第二份的账号字段类型损坏时，预期目标服务收到零个请求，当时按最后值解码重复账号字段。当前验收按本页 ZIP 预检记录，已知账号字段重复时整包拒绝。Rust 格式、默认及全特性全目标离线编译和四个 Python 文件语法检查通过。功能、重跑与恢复结果待 Docker 执行。[用户场景](../scripts/smoke-legacy-users.py) · [候选库场景](../scripts/legacy_candidate_fixture.py) · [ZIP 场景](../tests/test_account_backup_preflight.py)

**1142 · OpenAI 连接测试与重新授权，未测。** Docker 功能回归复用原探测场景：为同一别名配置冲突的转发与普通映射，核对 Compact、Responses 和 Chat 的开始事件与本地模拟上游收到的型号；普通 Responses 请求文本预期为 hi。图像场景预期精确转发优先于通配转发并请求图片接口。OAuth 图像构造场景同时检查弹窗事件与实际请求使用各自的型号。重新授权提交已停用的目标预期返回 400，错误码 MODEL_RETIRED，原账号凭据保持一致。格式检查、默认及全特性全目标离线编译通过，实际功能结果待 Docker 执行。[HTTP 探测](../tests/auth_http/account_connection.rs) · [OAuth 请求构造](../src/accounts/connection_test/openai.rs) · [写回场景](../tests/auth_http/accounts.rs)

**1141 · 账号管理 / 浏览器 OAuth，未测。** 功能回归复用账号重新授权场景，预期全权限管理 Key 能写回、响应隐藏令牌、能力查询与管理员登录一致，受限 Key 访问七个入口返回 403，停用 Key 再查询返回 401。向五个供应商写入口提交无效正文时，全权限 Key 应进入字段校验并得到 400。部署兼容场景使用合成 YAML，在 Docker 中核对客户端选择、授权范围、环境覆盖以及更新后账号刷新。本轮格式检查、默认及全特性全目标离线编译通过。实际功能结果待 Docker 执行。[账号场景](../tests/auth_http/accounts.rs) · [配置解析](../src/gemini_config.rs) · [令牌刷新](../src/accounts/gemini_oauth/refresh.rs)

**1140 · 国产账号连接测试，未测。** 本地 Docker 功能回归将复用账号测试弹窗场景，使用本地合成上游。四个平台分别检查管理员保存及读回鉴权方式、普通用户拒绝访问、同步发起探测及接收流式结果。预期 401 保留账号状态、403 标记错误，随后成功响应生成完成事件，整个流程无个人调用扣费记录。补充检查无显式地址时使用平台和套餐对应的 Messages 地址，未获允许的地址返回错误。Rust 格式及默认、全特性全目标离线编译通过。实际运行结果待验收。[HTTP 场景](../tests/auth_http/account_connection.rs) · [地址检查](../src/accounts/connection_test/claude.rs)

**1139 · 供应商文本和向量缺价结算，未测。** Docker 功能回归复用两个 HTTP 场景。① Kimi 缺价模型预期保留 20 个未缓存输入、80 个缓存输入和 2 个输出 token，费用为零，余额不变，重复请求键返回 409。给同一模型设置每次 0.015 美元及显式零价后，预期分别按配置结算，只有首次缺价回执产生告警。② 向量模型缺价时预期保留 1000 个输入 token（其中 300 个图像 token），费用为零，可按回执查到告警。迁移恢复轮复用既有 DeepSeek 回执核对 0405 升级前后端点、缓存用量、幂等标识和简易计费标记。Rust 格式检查、默认及全特性全目标离线编译通过。实际功能及恢复结果待本地 Docker 执行。[文本场景](../tests/auth_http/chat_completions.rs) · [向量场景](../tests/auth_http/embeddings.rs) · [升级场景](../tests/session_upgrade.rs)

**1138 · Live 能力查询与旧会话截止时间，未测。** Docker 功能验收复用已开启 Live 的分组，读取管理接口的不可用原因，向两个建会入口提交合法 SDP，预期各返回 503，错误消息包含该原因；分组关闭时仍应返回 403。迁移恢复验收复用配对快照，将未关闭代理会话的创建时间设为无效、到期时间设为未来，预期仍计入未到期，最晚期限等于源值。Linux Docker 覆盖本平台原因；装有宿主依赖的 Apple Silicon 分支需单列为未验证。Rust 格式检查、默认与全特性全目标离线编译、Python 迁移夹具语法检查通过。实际功能结果待验收。[HTTP 场景](../tests/auth_http/embeddings.rs) · [迁移场景](../scripts/legacy_candidate_fixture.py)

**1137 · 账号管理 / OAuth 请求完整性，未测。** Docker 计划复用普通 OAuth 经本地模拟代理的 Responses 用例。合法的账号模型映射和订阅接口省略输出预算时，严格模式应允许发起连接，代理拒绝后记录 502。向同一账号请求出站模型会移除的 verbosity 时，严格模式应返回 400，调用表无新增；观察模式应继续到模拟代理并得到 502。两种失败都应无钱包扣款。本轮 Rust 格式检查、默认及全特性全目标离线编译通过。实际功能结果待 Docker 执行。[HTTP 场景](../tests/auth_http/responses_http.rs)

**1136 · 渠道管理 / TypeSafe 映射与 System One，未测。** Docker 计划用一个原生 HTTP 场景覆盖七种配置。合成上游每次收到 jev-latest 并返回 1000 个输入 token、1 个输出 token。直连组依次核对渠道按次价 0.031 美元、无价别名回落 0.000042 美元、目录别名 0.00040160 美元、响应声明采用较低按次价 0.00002 美元、上游限制按账号映射选号后收 0.000042 美元、按请求型号收 0.000042 美元。复合组使用同一目录别名且未显式定价，预期按 jev-latest 收 0.000042 美元。各项核对原生回包、请求名、渠道名、出站型号、协议版本与用量明细中的端点。实际功能结果均待 Docker 执行。开发阶段 Rust 格式、默认及全特性全目标离线编译通过。[HTTP 场景](../tests/auth_http/gateway_admission.rs)

**1135 · 渠道映射与费用归属，未测。** Docker 验收复用两个 HTTP 用例。① 三个国产平台使用同名公开别名，请求走账号配置的协议。预期转换回复回显各平台渠道目标，历史记录区分公开别名、渠道目标及实际出站型号。Kimi 的 Claude 渠道别名、MiniMax 响应声明的 Claude 型号都没有显式定价，预期费用与同平台同用量的原生 Chat 一致。② OpenCode Go 将公开别名映射至 bridge，账号再映射至 gpt-4.1-mini。预期自适应协议选 Responses，客户端看到 bridge，费用按渠道价每次 0.031 美元计入 OpenCode Go。实际功能结果均待 Docker 执行。开发检查已通过 Rust 格式、默认及全特性全目标离线编译。[原入口夹具](../tests/auth_http/chat_completions.rs)

**1134 · DeepSeek 渠道映射，未测。** Docker 计划复用已有三协议场景。① 原生 Chat 使用带上下文后缀的名称，预期命中映射、余额不足换号，并保留供应商返回的带版本型号。② Chat 转 Anthropic 使用其他平台也定义了的公开别名，预期选中 DeepSeek 账号、回显渠道目标，用量历史保存请求名称、渠道目标、出站型号和渠道 ID。③ 复合分组转 Responses 沿用原场景，核对实际协议、缓存用量及三个调用的平台费用合计。实际功能结果均待验收。开发检查已通过 Rust 格式、默认与全特性全目标离线编译。[现有场景](../tests/auth_http/chat_completions.rs)

**1133 · 分组管理 / 全权限保存与受限管理 Key，未测。** Docker 计划复用分组编辑和受限模型展示两个 HTTP 场景。① 全权限管理员提交描述、区分大小写的模型别名、只读字段及合法旧等级倍率，预期描述及映射保存，ID、排序和历史倍率保持原值。② 提交字符串形式的旧倍率和新描述，预期 400，读回上次保存的描述。③ 受限管理 Key 同时提交 models_list_config 与账号计数，预期 400，配置和调度事件均保持原值。本轮 cargo fmt 格式检查、默认及全特性全目标离线编译通过，三个功能场景的实际结果待 Docker 执行。[编辑与回读](../tests/auth_http/admin_groups.rs) · [受限 Key](../tests/auth_http/group_candidates.rs)

**1132 · Live 建会表单与旧通话切换，未测。** ① 向两个建会入口提交带空文件名的 SDP 和 session，先插入同名上传文件，普通 session 指定已退役模型。预期两个入口读取普通字段后返回模型退役的 400。② 对配对的 PostgreSQL 和 Redis 快照执行旧库用量核对。预期未到期的 proxy 计入用量身份不符，已到期的 pending 和时间字段无效的 observer 分别计入各自的无用量项，六条 closed 记录排除在未关闭通话统计之外。实际行为待本地 Docker 验收。[建会场景](../tests/auth_http/embeddings.rs) · [快照夹具](../scripts/legacy_candidate_fixture.py)

**1131 · OpenAI API Key 完整性设置 / 五类调用，未测。** Docker 功能回归复用四份夹具。① 严格模式下原生 Chat 同步和流式应成功，每个请求键只结算一次。② 同账号的 Responses 转 Chat 应保留已有的流截断和计费行为。③ 观察模式下 Messages 转 Chat 应按调用者分组记账，撤销组权限后仍拒绝。④ 严格模式下 Embeddings 应按能力和利润门槛选择账号，按上游用量结算。⑤ 观察模式下 Alpha Search 应使用搜索账号、回显结果并按次计费。本轮 Rust 格式检查、默认与全特性全目标离线编译均通过，以上五类功能场景待 Docker 执行。[Chat 与 Responses](../tests/auth_http/chat_completions.rs) · [Messages](../tests/auth_http/messages.rs) · [Embeddings](../tests/auth_http/embeddings.rs) · [Alpha Search](../tests/auth_http/alpha_search.rs)

**1130 · 账号备份 / 整包预检和来源绑定重跑，未测。** Docker 计划复用两组场景。① 将错误文件放在 ZIP 末尾，检查重复包头、重复代理字段、错误类型、摘要边界和跳过计数；预期报告该账号且 HTTP 连接数为零，扩展对象重复键仍可预检，提交字节与源摘要匹配。② 将两个回执和账号数据行的序号一并改为 7；预期目标预检和重跑均返回 503 与 MIGRATION_BINDING_INCONSISTENT。脚本收到错误行号应停止处理后续账号。实际行为待执行。[ZIP 场景](../tests/test_account_backup_preflight.py) · [服务端场景](../tests/auth_http/accounts.rs)

**1129 · 用户管理 / 余额通知邮箱，待 Docker。** 计划导入有四个有效历史地址的管理员、含重复大小写标志的归档用户及空列表普通用户。预期管理员显示四个未验证地址，归档地址保留停用和未验证状态，普通用户详情返回 null。非法格式应在预检中报告。已完成 Rust 格式检查、默认及全特性全目标编译、两份 Python 夹具的语法检查。功能场景均未测。[导入夹具](../scripts/smoke-legacy-users.py) · [详情核对](../scripts/legacy_candidate_fixture.py)

**1128 · 账号保护 / Responses 渠道映射与拒绝后重试，待 Docker。** 在现有渠道计费场景核对四项：渠道与账号模型继续发生变化时，严格模式预期在联系上游前返回 400；渠道直接指向出站模型且分组将 low 调为 max 时预期成功；上游明确拒绝 max_output_tokens 时，严格模式预期只发送一次，释放未结算回执；切换为观察模式后用同一请求键再次提交，预期重试成功、有一笔扣款，再次提交返回 409。拒绝消息应为固定版的 Account protection rejected the request。以上行为均待执行，分组转发和复合路由在后续 Docker 回归中一并核对。[功能场景](../tests/auth_http/responses_http.rs)

**1127 · 账号保护 / 严格检查下的 Chat 转 Responses，待 Docker。** 复用已有场景，先通过管理员接口保存严格模式并读回设置，再分别发送带函数工具的同步和流式请求，以及直接使用 Responses 请求体的 Chat 调用。预期正常返回、出站工具保留、普通工具请求用量为 10 个输入及 2 个输出 token，费用为 0.00000720 美元。原生 Chat 上游故障切换后预期仅有一笔扣款，相同请求键再次提交返回 409。本轮功能场景均未执行。[验收场景](../tests/auth_http/chat_completions.rs)

**1126 · 渠道管理 / Antigravity 模型映射，待 Docker。** 扩充已有订阅分组场景。账号对已发布别名配置通配支持，透传消息体预期使用渠道目标。渠道单价 0.04 美元，订阅分组倍率 0.5，预期回执费用 0.02 美元。核对请求名、渠道名、出站名，以及同一幂等键重试返回 409。未列入账号支持范围的原名，以及切换为上游价格限制后无对应价格的调度模型，预期返回 404。原生生成和两种协议的计数在 Docker 功能回归时一并核对。本轮只做格式与编译检查，功能场景均未测。[订阅回归场景](../tests/auth_http/messages.rs) · [原计数场景](../tests/auth_http/count_tokens.rs)

**1125 · 渠道管理 / Gemini 原生映射，待 Docker。** 复用原渠道表单往返场景，增加 Gemini 通配映射；报价场景覆盖首选名有价、回退到出站名、回退到适配器输入名和全部无价。功能验收将用合成账号分别调用计数、同步与流式生成，核对允许名单、实际出站模型、费用和用量记录；切换账号时核对同一请求仍使用首次解析的渠道目标。另核对普通 Gemini 的渠道目标是生图模型、账号出站名为自定义别名且响应没有图片部分时，按一张计。本轮仅做格式和编译检查，以上场景均未执行。[表单场景](../tests/auth_http/channels.rs) · 报价场景（旧路径 `src/personal_keys/gateway/gemini_models/billing.rs`）

**1124 · 渠道管理 / Grok 文本映射，待 Docker。** 在现有 Grok API Key 场景中配置两个平台的同名入口，给 Grok 渠道目标设每次 0.031 美元。同步和流式 Messages 含两次搜索，预期各扣 0.041 美元，响应显示渠道目标，历史可还原请求、渠道及出站模型，重复请求返回 409。同步和流式 Responses 预期各扣 0.031 美元，历史保留供应商返回的模型版本。清空允许的价格后预期返回 503。上述场景均未执行。开发检查通过 Rust 格式、默认及全特性全目标离线编译。[合成功能场景](../tests/auth_http/responses_http.rs)

**1123 · Live / 旧并发槽，待 Docker。** 扩充现有迁移演练。合成 Redis 数据含 15 个槽位，预期 11 个关联已知会话，3 个属于尚无会话的同一租约，另 1 个租约在错误的用户名下且分值异常。预期未匹配槽位涉及 2 个不同租约，报告中不出现租约原值。场景未执行。本轮仅核对固定上游、Rust 格式、全特性全目标离线编译及 Python 样本语法。[演练样本](../scripts/legacy_candidate_fixture.py)

**1122 · Grok API Key / Messages，待 Docker。** 已将同步与流式请求并入现有合成上游场景。两种模式均核对上游账号和模型、原生搜索声明、客户端模型及搜索结果、回执端点和扣费。相同搜索先出现在事件中再出现在终止结果中时只计一次，重复提交同一请求键预期返回 409。另有 0404 简易模式旧回执升级场景，核对入站、出站、缓存计量、请求摘要及计费模式。三项均未执行。本轮开发检查通过 Rust 格式、默认和全特性配置的全目标离线编译。Docker 功能回归时还需验证强制 Chat、跨组重选和授权撤销；迁移恢复时核对升级及从备份还原。[功能场景](../tests/auth_http/responses_http.rs) · [升级场景](../tests/session_upgrade.rs)

**1121 · Antigravity Messages / 多分组调度，待 Docker。** 已准备一个本地合成上游场景，依次检查四次请求。① 通用入口将组合别名转给 0.5 倍订阅组。② 订阅组配置备用组后，普通客户端命中备用账号，订阅扣费仍归原组。③ 相同配置下，专用入口命中订阅组自己的账号。④ 订阅组只允许 OAuth 且仅有自定义上游账号时，改用 1.0 倍钱包组。每次核对上游凭据、模型、用量记录、两类扣费流水以及重复提交返回 409。四项均未执行。Docker 阶段另需核对排队期间撤销订阅、免费 OAuth 返回 5xx 后换组、积分重试时订阅已更换以及积分结果不确定时的恢复。开发检查已通过 Rust 格式和默认、全特性配置的全目标离线编译。[合成场景](../tests/auth_http/messages.rs) · [积分重试](https://github.com/AsukaCC/EasyApi/blob/171bb0b5bf23b28e8f85991cce2bef42f3a60e94/src/personal_keys/gateway/count/switch.rs)

**1120 · 多分组 Key / 原生 token 计数，待 Docker。** 复用计数透传场景。主组将模型别名转为 Claude 模型，另一个绑定组提供唯一可用的 Anthropic 账号。通过原计数入口请求，预期返回原样的 7 个输入 token、请求 ID 和内容类型。场景未执行。1119–1120 的开发检查已通过，包括 Rust 格式检查、默认及全特性配置的全工作区全目标离线编译。[合成场景](../tests/auth_http/count_tokens.rs)

**1119 · 原生 Messages / 多分组计费，待 Docker。** 复用订阅恢复场景，准备五个操作。① 低倍率组可用，预期按 0.5 倍计入订阅。② 主组改为 OpenAI，Claude 请求预期仍命中 Anthropic 订阅组。③ 订阅账号返回 503 后换组，预期只产生一笔 1.0 倍钱包扣款。④ 订阅账号停用，预期直接使用余额组。上述四项分别核对用量回执、两类流水及重复请求返回 409。⑤ 以有效订阅为主组、订阅账号停用且钱包为空，预期返回 403。五项均未执行。另在已有简易模式用例核对单绑定原生订阅组缺少有效订阅时返回 503。排队期间撤销权限并重选账号也留待 Docker 验收。[合成场景](../tests/auth_http/messages.rs) · [分组复核](../src/personal_keys/gateway/usage.rs)

**1118 · 多分组 Key / 兼容 Messages，待 Docker。** 复用 OpenAI 分组的 Messages 回归场景。计划覆盖四次调用：① 正常时优先选择 0.5 倍订阅组，仅写一条订阅扣费；② 入口改为 Kimi，GPT 模型仍命中已绑定的 OpenAI 订阅组；③ 合成上游使订阅组账号返回 503，预期改用 1.0 倍钱包组，只写一条钱包扣费；④ 订阅到期后直接命中钱包组。逐次核对回执中的计费组、订阅 ID、倍率及两种流水的数量，使用同一幂等键重试预期 409。上述四项均未测。Rust 格式检查、默认与全特性配置的全目标离线编译均已通过；静态核对回执插入的 56 个、替换删除的 21 个 SQL 绑定参数。排队时撤权、OAuth 刷新和进程中断继续在后端重构完成后的 Docker 轮次验证。[兼容 Messages 场景](../tests/auth_http/chat_completions.rs)

**1117 · 单绑定 Key / 跨组兼容 Messages，待 Docker。** 在既有简易模式场景中，用零余额 Key 发送兼容 Messages，唯一 OpenAI 账号属于另一组。预期响应 200，用量历史可查到 4 个输入 token、入口分组、实际账号和准入时的窗口开关。将入口分组改为订阅类型且没有有效订阅，预期 503；再关闭 Messages 权限，预期 403。另在 Docker 中核对跨组账号冷却、OAuth 刷新和排队期间撤权。功能场景均未测。Rust 格式检查、默认及全特性全目标离线编译已通过。[回归场景](../tests/auth_http/messages.rs) · [固定版跨组行为用例](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/openai_account_scheduler_test.go#L2031)

**1116 · Messages / 零余额调用、窗口结算及恢复，待 Docker。** 原生场景分别启用和关闭 Key 金额窗口，用零余额调用模型，并通过合成触发器中断用量事件写入。预期待恢复请求保留 token、费率及计费模式，钱包预占为空。以标准配置重开数据库并连续恢复两次，预期用量事件只有一条，钱包与 Key 总额维持原值，窗口按准入设置累计。窗口已满后再次调用，启用时预期 429，关闭时预期 200。升级场景核对 0403 的待结算请求保留钱包预占。Docker 中还需用现有 Antigravity 和兼容 Messages 流程核对额度与用量。以上功能场景均未测。本轮通过 Rust 格式检查、默认及全特性全目标离线编译，静态核对新建回执的 56 个和替换回执的 21 个 SQL 参数绑定。[Messages 场景](../tests/auth_http/messages.rs) · [升级场景](../tests/session_upgrade.rs)

**1115 · token 计数 / 分组与简易模式，待 Docker。** 沿用原生透传场景，将唯一账号放入 Key 的第二个绑定分组，预期返回与上游一致的状态、响应头和计数字节。沿用简易模式图片恢复场景，在同一个零余额 Key 上调用 OpenAI 兼容计数。账号位于另一组，预期返回 17 个输入 token。已有 5 小时用量达到上限时，开启窗口预期返回 429，关闭时预期返回 200。切换为 Grok 本地估算预期返回 1，用户 RPM 表仍无新增记录。随后在兼容计数场景核对管理员撤销分组授权、OAuth 刷新及同价组排序。上述功能场景均未测。SQLite 已静态预编译本次涉及的 8 种账号池查询。Rust 格式检查、默认与全特性配置的全目标离线编译均已通过。[透传场景](../tests/auth_http/count_tokens.rs) · [简易模式场景](../tests/auth_http/images.rs) · [兼容计数场景](../tests/auth_http/chat_completions.rs)

**1114 · Messages / RPM 与扣费回滚，待 Docker。** 复用原生 HTTP 切换账号场景，通过合成 SQLite 触发器拒绝首次写入回执。预期返回 500，用户 RPM 为 1，回执、扣费流水以及上游请求数均为 0。复用 SSE 切换场景核对重试前后的 RPM 相同。Antigravity 计数场景将核对有余额但账号池为空时返回 503 并保留一次 RPM。功能回归同时核对排队期间撤销绑定和账号刷新后再次准入。以上均未测。Rust 格式检查、默认与全特性配置下的全目标离线编译均已通过。[Messages 场景](../tests/auth_http/messages.rs) · [Antigravity 计数场景](../tests/auth_http/count_tokens.rs)

**1113 · Responses HTTP 和 WebSocket 请求限额，待 Docker。** 复用 HTTP 切换账号和请求字段修复场景，预期一次客户端请求只增加一次 RPM。沿用 WebSocket 连接池场景，验证首次有效帧计数、同连接第二帧成功且计数不变、新连接同分钟超限返回 429 并保留计数。跨分钟时新连接从 1 开始计数。拨号期间账号被暂停时预期保留 RPM，余额及用量流水无扣款。上述功能场景均未测。Rust 格式检查、默认与全特性配置的全目标离线编译通过。[HTTP 场景](../tests/auth_http/responses_http.rs) · [WebSocket 场景](../tests/auth_http/responses_ws.rs)

**1112 · 多分组选择与扣费，待 Docker。** 复用图片编辑场景。管理员将同一 Key 绑定到余额组和低倍率订阅组。预期订阅组无账号时由余额组收取 0.50；加入账号且日用量恰等于上限时由订阅组收取 0.30；下次订阅已超限，恢复余额组价格 0.50。逐笔核对用量中的分组、订阅 ID、费用及两类流水。媒体回归还将核对倍率相同时的顺序、动态折扣、撤销授权、Grok 视频的原账号绑定，以及普通图片入口的 400／404／503 区分。功能与恢复场景均未执行。Rust 格式检查、默认及全特性配置的全目标离线编译均通过。[现有图片场景](../tests/auth_http/images.rs) · [视频场景](../tests/auth_http/grok_media.rs)

**1111 · 简易模式的媒体账号池，待 Docker。** 复用零余额图片场景，将唯一支持 1K 的账号放在另一分组。预期标准模式在有余额时返回 503，简易模式的 4K 请求返回 400 并说明档位，1K 请求成功计量，恢复后用量记录同时保留原 Key 分组和实际账号。视频用已有场景核对同 Key 可读、其他 Key 返回 404。功能与迁移场景均未执行。Rust 格式检查、默认与全特性配置下的全目标离线编译通过。[图片场景](../tests/auth_http/images.rs) · [视频场景](../tests/auth_http/grok_media.rs)

**1110 · 简易模式媒体计费，待 Docker。** 按功能合并验证零余额生成图片、窗口开关两种配置、进程恢复后重复结算、视频完片计量及标准模式的零余额任务查询和取消。预期保留用量历史，只在开启 Key 窗口时累计一次实际费用。由 0402 升级的待结算回执继续使用标准模式。上述场景均未执行。Rust 格式检查、默认和全特性配置的全目标离线编译通过。静态核对确认图片与视频回执 INSERT 的列数和值数对应，占位符分别与 28 个、27 个绑定参数对应。[图片场景](../tests/auth_http/images.rs) · [升级场景](../tests/session_upgrade.rs)

**1109 · 图片及视频生成的 RPM，待 Docker。** 复用图片切换账号场景。第一个账号拒绝请求、第二个账号收到同一请求时，预期用户分钟计数为 1。客户端另行提交相同幂等键时，按新请求准入并保留既有 409 与单次结算断言。媒体功能回归同时核对账号池为空时保留准入计数，用户的平台日配额先耗尽时返回 429 和 Retry-After，内部重试期间撤销 Key 权限时停止派发。功能场景均未执行。Rust 格式检查、默认及全特性全目标离线编译，以及本轮文档链接核对均通过。[图片切换场景](../tests/auth_http/images.rs) · [Grok 视频场景](../tests/auth_http/grok_media.rs)

**1108 · 网关 RPM 与未分组 Key 的平台配额，待 Docker。** 合并到网关和管理页回归。计划在同一自然分钟从 Gemini、兼容 token 计数、Grok 视频查询与下载和 Live 入口触发分组与用户限流，检查 HTTP 429、Retry-After 和管理员 RPM 状态。预期分组超限仅增加分组计数，用户超限保留两个已启用的计数，覆盖值为 0 时仅检查用户。Gemini 或兼容计数在通过准入后遇到账号不可用、刷新或重试，应保留一次计数。Grok 视频以同一用户的另一个 Key 查询任务时，预期返回 404 并保留此次 RPM。另核对已开启未分组调度时，Antigravity 日限额为 0 返回 429，正额付费请求的实际费用只累计一次。功能场景均未执行。本轮 Rust 格式检查、默认与全特性配置下的全目标离线编译及本轮文档链接核对均通过。[计数入口](../src/personal_keys/gateway/responses_ws/input_tokens.rs) · [未分组 Key 场景](../tests/auth_http/count_tokens.rs) · [视频查询](../tests/auth_http/grok_media.rs) · [管理页读数场景](../tests/auth_http/admin_user_keys.rs)

**1107 · Live 用量 / 历史通话价格，待 Docker。** 在既有配对快照场景中核对默认分钟价、显式零价、缺少价格、动态折扣、计费归属不符和亚毫秒时长的计数。默认价格样本记录 1200 毫秒，实际时长可为 1200.6 毫秒，按 0.05/分钟及 2.5 倍计算，基础费用 0.0010005、实际费用 0.00250125 均应落入区间。另覆盖八位结算舍入边界，并用 SQLite 高精度账号成本和空倍率核对原页字段。上述场景尚未执行。Rust 格式检查、默认及全特性配置的全目标离线编译、Python 场景脚本语法和本轮文档链接核对均通过。[配对场景](../scripts/legacy_candidate_fixture.py) · [金额边界](../src/bin/easyapi-users/live_cache/tariff.rs) · [候选库投影](../src/bin/easyapi-users/archive/live.rs)

**1106 · 账号复制 / 切换时的回执状态，待 Docker。** 合并至既有迁移恢复和 HTTP 复制场景。计划核对旧、新源账号 URL 的历史名称与 UUID、不同源账号复用同键的 409、截断成功回执的 503、处理中和冷却期的两类 409。冷却结束后首次重试应只生成一个暂停副本，下一次重放同一结果。另验证处理中已有副本时返回恢复标记，旧管理 Key 只有指纹且无副本时返回 503，以及 0401 升级保留原清单。功能场景均未测。Rust 格式检查、默认及全特性配置的全目标离线编译、Python 脚本语法及本轮文档链接核对均通过。[迁移恢复](../scripts/legacy_candidate_fixture.py) · [HTTP 场景](../tests/auth_http/accounts.rs) · [升级场景](../tests/session_upgrade.rs)

**1105 · 账号复制 / 迁移恢复，待 Docker。** 在候选库恢复场景中核对摘要和归档数量，分别在源账号、历史副本尚未绑定时重试，预期 409。提交缺少历史标记的副本文件，预检及写入均应返回 409；使用匹配文件绑定后，经旧 URL 重试应得到原暂停副本，经新 URL 重试应重放同一结果。0400 升级场景核对旧候选保留原清单且历史复制清单为空。上述场景未执行。Rust 格式、默认及全特性配置的全目标离线编译、Python 场景脚本语法和本轮文档链接检查均通过。[迁移恢复场景](../scripts/legacy_candidate_fixture.py) · [升级场景](../tests/session_upgrade.rs)

**1104 · 账号复制 / 管理 Key 与恢复，待 Docker。** 在原复制场景验证同一键经管理员会话和完整权限管理 Key 各生成一个暂停的副本，各自重放。受限 Key 应返回 403，严格模式缺键应返回 400。损坏已完成回执后，以原 Key 重试应返回相同副本并带 `X-Idempotency-Recovered`。注入首次复制的回执写入失败应返回 503，账号数保持原值。以上场景未测。Rust 格式、默认及全特性配置的全目标离线编译、本轮文档链接检查均通过。[复制与严格模式场景](../tests/auth_http/accounts.rs)

**1103 · 完整权限创建 / 隐私结果与回执，待 Docker。** 计划用本地代理阻塞再拒绝供应商连接。预期同键并发提交返回处理中，不同请求体复用同键返回冲突；注入最终回执写入失败时，账号保留、隐私结果回滚。重开数据库后用原键恢复，应得到同一账号与失败状态；随后编辑账号再重放，仍返回首次完成快照。未带键的请求在建号提交后断开客户端，预期服务继续记录隐私结果。另核对从 0399 升级时原回执保留且待处理表为空。上述场景均未测。Rust 格式检查、默认及全特性配置的全目标离线编译、本轮四份文档的相对链接核对均通过。[功能场景](../tests/auth_http/accounts.rs) · [升级场景](../tests/session_upgrade.rs)

**1102 · 受限编辑 / 凭据和计费探测，待 Docker。** 复用既有管理 Key 与手动计费探测用例。预期错误字段类型返回 400，凭据与网络权限不匹配返回 403。重复保存相同密钥和地址应保留观测；替换密钥或地址应清除原观测，显式 null 清除对应凭据标记。受限 OAuth 轮换后通过授权备份导出核对访问令牌已替换、刷新令牌显式为 null、未提交的身份令牌仍在。各功能场景均未测。Rust 格式、默认与全特性全目标离线编译、本轮文档链接检查均已通过。[HTTP 场景](../tests/auth_http/accounts.rs)

**1101 · 受限管理 Key / 单个创建 OAuth 账号，待 Docker。** 合并到既有管理 Key 创建用例。OpenAI 和 Antigravity 分别覆盖缺少凭据写入权限返回 403、非法令牌类型返回 400、合法提交只返回 ID 和状态。用本地拒绝连接的代理模拟外部失败，预期服务记录对应平台的失败状态；OpenAI 表单自报的成功状态须由服务重新核实。管理员详情应显示三项令牌存在标记。另在既有本地代理场景中核对完整权限单建和批建 Antigravity 账号的失败状态写回。以上功能场景均未测。开发阶段的 Rust 格式、默认及全特性全目标离线编译、本轮文档相对链接检查均通过。[HTTP 场景](../tests/auth_http/accounts.rs)

**1100 · 账号导入 / 备用代理，待 Docker。** 迁移恢复场景使用省略备用名称的单账号文件。预期错误的备用端点使预检与提交均返回 409，目标代理保留原设置；管理员改为来源对应端点后，预检与首次绑定成功，重跑返回同一绑定。功能回归复用既有 HTTP 场景，覆盖主代理在前的来源文件预检、重名冲突及事务回滚。上述场景均未测。开发检查已通过 Rust 格式、默认及全特性全目标离线编译、迁移场景脚本 Python 语法与本轮文档链接核对。[迁移恢复场景](../scripts/legacy_candidate_fixture.py) · [HTTP 场景](../tests/auth_http/accounts.rs)

**1099 · 账号日期、额度样本与旧库升级，待 Docker。** 在原流程核对首次绑定、回切代理后重跑、毫秒与微秒混排分页、额度样本缺少独立观测时间，以及 Ollama 来源时间冲突。升级场景覆盖 Unix 纪元前一微秒、纪元零点和本地独立账号，预期只回填已绑定账号的创建时间。功能结果均为未测。已通过 Rust 格式检查、默认及全特性全目标离线编译，并核对两份迁移工具与场景脚本的 Python 语法。[迁移恢复场景](../scripts/legacy_candidate_fixture.py) · [列表排序](../tests/auth_http/accounts.rs) · [旧库升级](../tests/session_upgrade.rs) · [快照冲突](../src/accounts/ollama/legacy/tests.rs)

**1098 · 账号导入 / 普通账号的代理，待 Docker。** 原迁移恢复场景增加普通账号与父账号。预期指定代理被省略、直连被改为代理时，预检与正式提交均返回 409；提交正确的文件后可预检，首次绑定可读回对应代理，再次提交返回相同绑定。候选库创建及恢复后分别核对直连与指定代理的账号 ID。功能结果为未测。本轮开发检查为 Rust 格式、工作区全特性全目标离线编译及两份 Python 脚本语法。[验收场景](../scripts/legacy_candidate_fixture.py)

**1097 · 分组开关与模型调用，待 Docker。** 复用向量接口的结算场景。在管理接口同时启用 Live 并保存实时分钟价，用同组个人 Key 请求向量，预期返回两个维度的结果并按既有用量扣费 0.00014420。接着只关闭 Live，预期建会返回 403，向量请求仍可到达模拟上游。实际功能结果为未测。已通过 Rust 格式及全目标全特性离线编译。[验收场景](../tests/auth_http/embeddings.rs)

**1096 · 账号导入 / 恢复原代理，待 Docker。** 已将场景并入原候选库恢复流程。计划核对缺原代理、原代理匹配多条和当前路由不符均返回 409；补齐代理后可预检、导入、读取原备注和到期值、手工回切并重跑。预期重复导入沿用绑定，回切结果保留。实际功能结果均为未测。本轮开发检查包括 Rust 格式、默认及全特性全目标离线编译、两份 Python 脚本语法。项目交付 3/8，剩 5（37.5%）。HTTP 匹配 751/759，剩 8（98.9%）。Docker 验收 0/2，剩 2（0.0%）。[Docker 场景](../scripts/legacy_candidate_fixture.py) · [导入工具](../scripts/import-account-backup.py)

**1095 · 账号模型同步 / 能力补全，待 Docker。** 在合成公共目录缓存中准备普通 OAuth 账号、实时模型和大小写不同的映射目标。预期补齐映射目标的推理等级并保留实时模型的上下文上限。现有 Docker 脚本中的示例自定义头已换成固定上游允许的名称，避免导入样本在同步前被拒绝。Rust 格式、全特性全目标离线编译、Node 脚本语法检查均通过。功能结果未测。[能力用例](../src/accounts/models/registry.rs) · [Docker 场景](../scripts/check-account-model-discovery.cjs)

**1094 · 账号管理 / 模型同步权限与 OAuth 目录，待 Docker。** 原模型同步脚本已加入完整权限 Key 的预览和保存账号同步、受限 Key 的两项拒绝，以及缺少 OAuth 令牌的草稿和不支持类型的错误响应。预期受限请求不访问模拟上游。已保存的普通 OpenAI OAuth 账号还需核对目录写回、凭据轮换后拒绝旧响应及 401 的归属。上述场景均未测。已通过 Rust 格式检查、全目标全特性离线编译检查及 Node 场景脚本语法检查。[Docker 场景](../scripts/check-account-model-discovery.cjs) · [已有 OAuth 传输场景](../src/accounts/codex_catalog/oauth_state_tests.rs)

**1093 · 账号管理 / 模型同步，待 Docker。** 已在原有模型同步场景中加入五个 OpenAI 兼容平台的预览、Antigravity 兼容网关的预览与保存账号同步、缺失网关及官方 CloudCode 地址拒绝、已保存 Gemini OAuth 账号的 AI Studio 目录和旧 Code Assist 配置拒绝。预期从对应路径取得合成模型，错误时保留原目录。另备协议与模式默认地址的 Rust 用例。Rust 格式检查、全目标全特性离线编译检查和场景脚本语法检查通过。功能结果未测。[Docker 场景](../scripts/check-account-model-discovery.cjs) · [地址选择用例](../src/accounts/models/discovery.rs)

**1092 · OpenAI 账号文件导入，待 Docker。** 在原导入场景中核对同批有效和无效记录，读取有效账号详情，预期缺省长上下文计费开关为 false。显式开关及保留来源缺失字段随导入与迁移流程核对。实际状态为未测。[导入场景](../tests/auth_http/accounts.rs)

**1091 · 旧 Live 会话迁移，待 Docker。** 复用九条合成会话。计划核对入口分组和计费分组不同、身份字符串写法不同、分组字段缺失、租约缺失、部分槽位、分数冲突及过期边界。分数是否新鲜以 Redis 读取时钟为准。实际状态为未测。1091–1092 已通过 Rust 格式、工作区全特性全目标编译及改动的 Python 场景语法检查。[场景脚本](../scripts/legacy_candidate_fixture.py) · [并发租约核对](../src/bin/easyapi-users/live_cache/leases.rs)

**1090 · 账号和分组调度通知，待 Docker。** 功能回归将核对停用及移组后新请求的选路、分组排序与通知一起提交、发布失败时一起回滚。通过代理切换、归档和恢复账号的既有场景分别核对通知是否发布和是否被消费。迁移恢复将核对 0395 升级时旧通知仍在，服务启动后释放去重键，处理每批最多 200 条及中断后继续处理。实际状态均为未测。本阶段通过 Rust 格式检查、工作区全特性全目标编译、默认服务编译及改动的 JavaScript、Python 场景语法检查。[分组排序场景](../tests/auth_http/admin_groups.rs) · [批次与重启场景](../src/accounts/scheduler_outbox.rs) · [0395 升级场景](../tests/session_upgrade.rs) · [账号恢复场景](../scripts/check-account-recovery.cjs)

**1089 · 账号新建与批建的重试，待 Docker。** 已将两把完整权限管理 Key 与同一管理员会话的重试并入已有建号场景；每个来源首次提交应创建独立账号，再次提交应重放自己的结果。严格模式下的单建与批建缺键应返回 400。旧 Rust 回执场景核对可确定来源时的重放、无法确定来源时的 503 和到期释放。以上功能均未测。开发检查已通过 Rust 格式检查、全特性全目标离线编译和前端类型检查。[HTTP 场景](../tests/auth_http/accounts.rs) · [旧回执场景](../src/proxies/create/receipt.rs)

**1088 · 文件导入、分组和后台任务，待 Docker。** 原混合文件场景核对成功行的通知以及重启重放后的条数；默认分组场景核对绑定优先级与通知负载；来源迁移场景核对预检回滚、分组通知写入失败时账号与回执一起回滚、重复绑定保留后续编辑；影子账号场景核对补回时的通知。隐私场景使用拒绝连接隧道的本地代理，预期两个平台分别保留已有成功状态，为未设置账号写入各自的失败状态。以上实际状态均为未测。已通过 Rust 格式检查、全特性全目标与默认服务的离线编译，以及导入重试相关脚本的 JavaScript 语法检查。已把后续调度操作的隔离场景与导入通知区分，并校正通用账号从空并发初始化为 16 的原断言。[账号场景](../tests/auth_http/accounts.rs) · [影子恢复](../src/accounts/import/linked_shadow/tests.rs) · [中断重试场景](../scripts/check-account-delete.cjs)

**1087 · 账号文件导入，待 Docker。** 复用三条既有场景。混合文件检查有效账号、错误代理和非法额度时区的逐行计数，重新导出核对并发快照、当前额度窗口，再用同一请求检查重启重放。批量修改场景检查文件中的旧开关被新账号默认值替换，随后显式关闭部分账号并比较并发行为。来源绑定场景核对负优先级、Grok 零并发、已关闭保护与历史窗口，复用现有回执过期重跑和冲突回滚。上述功能均未测。已修正 CRS 场景读取合成账号时的编译错误，Rust 格式检查、工作区全特性全目标及默认服务的离线编译均通过。[导入与来源绑定场景](../tests/auth_http/accounts.rs) · [批量调度场景](../tests/auth_http/account_bulk_update.rs) CRS 场景另核对远端提交过时的保护快照时，新建用本地快照，再次同步保留首次生成的快照。状态为未测。[CRS 场景](../src/accounts/crs/tests.rs)

**1086 · 迁入钱包调账，待 Docker。** 已把场景并入原候选库及恢复流程。计划核对五条合成回执的分类汇总，确认旧成功请求返回原快照、改参返回 409、截断回执返回 503、处理中和冷却中返回 409；恢复后检查冻结有差异的用户被拒绝，已核对用户的重试请求追加 1.25 赠金，重启后重放仅留一条新增流水。上述场景实际状态均为未测。开发检查中修正了当前 chrono 特性下的取时调用；Rust 格式检查、全特性全目标及默认服务离线编译、两份 Python 场景语法检查均已通过。其余验收仍包括受限管理 Key 的响应字段、并发重试和事务中断恢复。[候选库场景](../scripts/legacy_candidate_fixture.py) · [重启重放场景](../scripts/legacy_mixed_history_fixture.py)

**1085 · 推广设置与管理员充值，待 Docker。** 原充值场景合并检查阶梯赠金、按本金计提、返利流水写入失败时整笔回滚、相同幂等键并发重试只计一次，以及冻结期限和空订单号。原转入余额场景核对设置为 1 天时赠金到期时间仍为空。迁移场景读取原管理员开关和带空白的有效期设置。Rust 格式检查、工作区全特性全目标与默认服务的离线编译、Python 迁移场景语法检查通过。功能结果均为未测，待重构结束后执行。[充值场景](../tests/auth_http/balance_write.rs) · [转入场景](../tests/auth_http/affiliate_code.rs) · [候选库场景](../scripts/legacy_candidate_fixture.py)

**1084 · 新用户默认值，待 Docker。** 安装场景增加组合保存、无效等级导致同一请求中的余额修改回滚、后续建号实际使用余额和等级。迁移场景增加重复订阅分组报错、合法修改落入备份、源默认值与历史账本保留。Rust 格式检查、全特性全目标与默认服务的离线编译、两个验收脚本的 Python 语法检查均通过。功能状态均为未测，后端全量完成后合并执行，并核对从 0393 升级及原访问控制页整节保存。[安装场景](../scripts/smoke-setup.py) · [迁入与备份](../scripts/legacy_candidate_fixture.py)

**1083 · 管理员开启 TOTP，功能未测。** 已通过 Rust 格式、全特性全目标及默认服务的离线编译检查。Docker 验收合并到现有设置与迁移场景：有固定密钥时预期可启用并绑定验证器，无密钥时预期返回 400 并保留站点名称和原开关；迁入已启用的站点预期可重新保存原值，公开设置只暴露功能开关。实际结果待全量重构后填写。[安装场景](../scripts/smoke-setup.py) · [迁移场景](../scripts/legacy_candidate_fixture.py)

**1082 · 双因素验证及迁移恢复，待 Docker。** 计划在已迁入的管理员上检查关闭新绑定时仍需验证器登录、访问账号导出时收到 STEP_UP_REQUIRED。核对另一候选库的两个策略开关、重建对账结果及公开设置字段。HTTP 场景覆盖普通用户用邮箱码绑定及停用、同一码再次使用失败、管理员仍需密码。Rust 格式检查、全特性全目标与默认服务离线编译、Python 场景语法检查通过。实际功能结果均为未测，发件和原弹窗操作待 Docker 验收。[迁移场景](../scripts/legacy_candidate_fixture.py) · [HTTP 场景](../tests/auth_http/mfa.rs)

**1081 · 安全设置 / 会话绑定，待 Docker。** 计划合并验证开关默认值、启用后旧客户端保存、同一浏览器继续使用、IP 或 User-Agent 变化、撤销范围和安全审计。另核对旧会话首次刷新成功，新凭据从其他地址发起请求时收到 401。迁移场景核对源设置仅对管理端可见。Rust 格式、全目标全特性离线编译、默认服务离线编译和 Python 场景语法检查通过。实际功能结果均为未测。[HTTP 场景](../tests/auth_http/session_network.rs) · [迁移场景](../scripts/legacy_candidate_fixture.py)

**1080 · 用户管理 / 最近活跃时间，待 Docker 验收。** 已补入合成 HTTP 场景。预期用户访问需登录的页面，即使功能关闭返回 403，也可刷新已过期的活跃时间；十分钟内再次访问保留时间。公开接口、匿名请求、管理员专用接口及已撤销会话均不写入。另覆盖写失败后资料请求成功及三十秒内跳过重试。本轮已通过 Rust 格式检查、全目标全特性离线编译及默认服务离线编译。所有功能结果均为未测，后续与用户登录、管理列表及迁入记录场景合并运行。[HTTP 场景](../tests/auth_http.rs) · [活跃记录](../src/auth/activity.rs)

**1079 · Live 迁移恢复，待 Docker 验收。** 现有配对 PostgreSQL／Redis 场景扩至九条会话。预期六条唯一匹配用量中三条账号倍率一致（含四位舍入、零倍率、历史默认值），一条不同，一条缺字段，一条损坏。四个带扣款键的会话中两个为两表指纹一致；人为改动其中一个归档指纹后，预期预检拒绝。另已补充分组缺省设置的回归场景。实际功能结果均为未测。已通过 Rust 格式、全特性全目标离线编译、默认服务离线编译和 Python 场景语法检查。[Docker 场景](../scripts/legacy_candidate_fixture.py) · [分组场景](../src/bin/easyapi-users/archive/live.rs)

**1078 · 账号管理 / 管理 Key 建号，待 Docker 验收。** 已编写合成 HTTP 场景，预期有权建号仅回传 ID 和状态，省略分组返回 400，越权分组、平台、类型和字段返回 403，各拒绝项均无写入。分别核对受限重复提交、显式未分组、完整权限的默认绑定及单个／批量回执。实际功能结果均为未测。Rust 格式、全特性全目标离线编译和默认服务离线编译检查通过。[待执行场景](../tests/auth_http/accounts.rs) · [受限账号创建](../src/accounts/create/scoped.rs)

**1077 · 账号管理 / 完整性字段，待 Docker 验收。** 在原账号保护场景中，检查无效新建与编辑返回 400 和 REQUEST_INTEGRITY_INVALID，同次改名回滚；保存 observe 后只改备注保留该值，显式 null 或空 extra 后回到默认值。混合导入场景增加一条布尔值错误，核对失败行号、成功行以及重跑结果。原生 Responses 检查补充仅观察及严格模式对无效出站 JSON 的差别。实际功能结果均为未测。Rust 格式检查、全特性全目标离线编译检查及默认服务离线编译检查通过。[HTTP 场景](../tests/auth_http/accounts.rs) · [出站检查](https://github.com/AsukaCC/EasyApi/blob/f23233d4dd4f2b13b78291207f1238072dcc041a/src/personal_keys/gateway/responses_ws/integrity.rs)

**1076 · 迁移恢复 / Live 计费归属，待 Docker 验收。** 沿用 PostgreSQL／Redis 配对快照场景，六条合成会话的计费归属字段预期四条可解析、一条缺失、一条损坏。三条唯一身份匹配用量预期一条归属一致，两条分别发现计费分组或订阅归属差异。身份不匹配和无用量的会话仍分别计数，且输出只含汇总。实际功能结果未测。Rust 格式、全特性全目标及默认服务离线编译检查通过，Python 合成场景语法检查通过。[Docker 场景](../scripts/legacy_candidate_fixture.py) · [Rust 对账](../src/bin/easyapi-users/live_cache.rs)

**1075 · 账号管理 / 批量操作权限，待 Docker 验收。** 使用三个从合成备份导入的账号。预期仅授予单账号删除和恢复权限的 Key 调用两个批量入口均返回 403。完整权限 Key 清除首项错误后被禁用，下一项应返回 401 且保留错误状态。删除首项后降为受限权限，下一项应返回 403 且保留账号。换用完整权限 Key 重跑，分别核对恢复计数、已归档与新归档 ID。实际功能结果均为未测。Rust 格式、全特性全目标离线编译及默认服务离线编译检查均已通过。[HTTP 场景](../tests/auth_http/account_delete.rs)

**1074 · 账号管理 / 可用模型，待 Docker 验收。** 已扩展既有模型选择器场景：导入带模型映射的 Gemini 账号，对照管理员与有账号读取权限的 Key，普通模式和直接模式分别应返回相同的目录。仅有身份资料权限应返回 403，移出授权分组后应返回 404。另需在 OpenAI 目录刷新期间撤销授权，核对返回阶段是否拒绝读取。实际功能结果均为未测。开发检查已通过 Rust 格式校验、全特性全目标离线编译检查和默认服务离线编译检查。[HTTP 场景](../tests/auth_http/accounts.rs) · [读取与授权](../src/accounts/models.rs)

**1073 · 账号管理 / 删除与清除错误，待 Docker 验收。** 已将受限与完整管理 Key 的对照纳入账号管理场景。预期互换删除与恢复权限返回 403；其他规则可读但无本次操作权限时返回 404。受限操作有子账号的父账号或影子账号返回 403。共享普通账号恢复后状态为 active、限流清除，删除返回原状态，重试返回 404，分组绑定清空。完整权限 Key 可获取恢复后的详情并级联归档。实际功能结果待 Docker 执行，状态均为未测。开发检查已通过 Rust 格式校验、全特性全目标离线编译检查和默认服务离线编译检查。[HTTP 验收场景](../tests/auth_http/account_schedulable.rs)

**1072 · 受限账号代理与资料，待 Docker 验收。** 与原账号权限场景合并。有网络和凭证权限的管理 Key 在有一个可用代理的池中按最少绑定选择并更新套餐。预期数据库中绑定该代理、套餐筛选值为 pro，返回仅含账号 ID 和状态。传 null 后绑定继续有效；同时提交直连与指定代理 ID 预期返回 400，连同新套餐一起回滚。明确选择直连后绑定清空。只有模型写权限的 Key 提交相同字段预期返回 403。功能场景均未测。Rust 格式、全特性全目标及默认服务离线编译检查均已通过。[HTTP 场景](../tests/auth_http/account_schedulable.rs) · [代理池过期和并列场景](../src/accounts/proxy_selection.rs)

**1071 · 受限模型映射与分组修改，待 Docker 验收。** 在既有调度用例中验证批量传入可编辑账号、不存在账号和重复 ID，预期只更新一项并报告一项不存在。夹带未授权的并发变更时预期原映射和并发均保留。受限单账号编辑清空可管理分组后，预期保留共享分组且再次编辑返回 404。场景均未测。Rust 格式、全特性全目标和默认服务离线编译检查均已通过。[复现场景](../tests/auth_http/account_schedulable.rs)

**1070 · 账号管理密钥与调度，待 Docker 验收。** 沿用原管理员批量和调度场景，另覆盖完整权限 Key 批量设置并发 9 并绑定分组，只有状态权限的 Key 调用批量接口返回 403、在目标账号暂停调度后只得到 ID 和状态，解绑后再启用返回 404。最后读库预期并发仍为 9 且调度为关闭。功能场景未测。已通过 Rust 格式、全特性全目标和默认服务离线编译检查。[验收场景](../tests/auth_http/account_schedulable.rs)

**1069 · 新建、复制与保护预览，待 Docker 验收。** 合并到账号管理回归。新建普通 API Key 时提交旧策略标记并省略并发，预期返回通用模式和上限 16。关闭源账号保护后，以同一幂等键复制两次，预期只产生一个启用通用保护且暂停调度的副本。另从原面板查看缺失还原快照的 v2 账号，预期提示修复快照。实际状态均为未测。开发阶段已通过 Rust 格式检查、全特性全目标及默认服务的离线编译检查。[账号 HTTP 场景](../tests/auth_http/accounts.rs) · [预览条件](https://github.com/AsukaCC/EasyApi/blob/f23233d4dd4f2b13b78291207f1238072dcc041a/src/accounts/protection/preview.rs)

**1068 · 分组平台变更和历史 Live 时长，待 Docker 验收。** 分组场景检查未知平台返回 400、现存回退目标不适用时回滚，以及 OpenAI 切至 Gemini 后 Live 与专用模型清单关闭、成员绑定仍在。迁移场景中，身份匹配的会话窗口为 1000 毫秒，用量为 1200 毫秒，预期越界计数为 1，其余未匹配用量不计入时长。两组均未测。[分组 HTTP 场景](../tests/auth_http/group_update.rs) · [迁移场景](../scripts/legacy_candidate_fixture.py)

**1067 · 账号编辑与旧模板引用清点，待 Docker 验收。** 账号场景并入原保护回归。预期旧表单带回关闭标志仍能保存并发 23，保护继续生效，确认回退后并发仍为 23。另验迁入低并发策略的非正值回落到 4，显式关闭优先于旧标记。迁移场景在同一旧库快照准备匹配、不存在、随机、空及错误类型的模板引用，核对五类之和等于含该字段的未删除账号数，缺失引用不改写账号。两组实际结果均为未测。[账号场景](../tests/auth_http/accounts.rs) · [并发规则场景](https://github.com/AsukaCC/EasyApi/blob/f23233d4dd4f2b13b78291207f1238072dcc041a/src/accounts/protection.rs) · [来源清点](../src/bin/easyapi-users/tls_profiles.rs)

**1066 · 面板预览，待 Docker 验收。** 合并到 1065 的账号保护场景。预期普通用户收到 403，未知策略收到 400，缺失账号收到 404；普通 API Key 返回不适用原因，多次读取保持加密记录与修订时间一致，启用通用并发后可预览基线差异及独立的完整性配置。实际结果待 Docker 运行，状态为未测。本次开发检查已通过 Rust 格式检查、全特性全目标离线编译、默认服务离线编译和新增文档链接检查。全量验收仍为 0/2。[复现场景](../tests/auth_http/accounts.rs)

**1065 · 账号保护与原生 Responses 完整性，待 Docker 功能验收。** 计划 2 组，已通过 0，待完成 2，完成率 0.0%。

| 模块与子模块 | 场景与预期 | 实际结果 | 状态 | 复现依据 |
| --- | --- | --- | --- | --- |
| 账号管理 / 策略目录、开关和回退 | 普通用户拒绝；管理员读取八项策略；单账号及批量启用；重复 ID 去重、无效账号单列失败；拒绝未确认的关闭；回退和重跑均保留后来修改的并发及独立的完整性设置 | 待本地 Docker 运行 | 未测 | [HTTP 场景](../tests/auth_http/accounts.rs) · [历史快照场景](https://github.com/AsukaCC/EasyApi/blob/f23233d4dd4f2b13b78291207f1238072dcc041a/src/accounts/protection.rs) |
| 原生 OpenAI Responses / API Key 完整性 | 同一请求分别走 HTTP、WebSocket；保留输入、工具、模型、推理等字段，观察模式记录差异字段，严格模式在发送和扣费前阻止有损转换 | 待本地 Docker 运行 | 未测 | [比较场景](https://github.com/AsukaCC/EasyApi/blob/f23233d4dd4f2b13b78291207f1238072dcc041a/src/personal_keys/gateway/responses_ws/integrity.rs) · [HTTP 发送前检查](../src/personal_keys/gateway/responses_ws/http/dispatch.rs) · [WebSocket 发送前检查](../src/personal_keys/gateway/responses_ws/wire.rs) |

OAuth 专用传输、聊天协议转换、完整保护面板联动及重启恢复另待实现或验收。

1065 开发检查已通过 `cargo fmt --all -- --check`、全特性全目标锁定依赖的离线编译、默认 `easyapi` 服务编译及新增文档链接检查。功能用例未执行，正式 Docker 验收仍为 0/2。

**1064 · 待 Docker 验收的 TLS 模板管理。** 计划 1 组，已通过 0，待完成 1，完成率 0.0%。

| 模块与子模块 | 场景与预期 | 实际结果 | 状态 | 复现依据 |
| --- | --- | --- | --- | --- |
| 管理 / TLS 模板 | 普通用户被拒绝；管理员增删改查保留数组顺序、重复项和空值语义；迁入旧模板后仍可按原 UUID 查询 | 尚未运行 Docker | 未测 | [HTTP 场景](https://github.com/AsukaCC/EasyApi/blob/f23233d4dd4f2b13b78291207f1238072dcc041a/tests/auth_http/tls_profiles.rs) · [迁移样本](../scripts/legacy_candidate_fixture.py) |

1063–1064 开发检查已通过 Rust 格式检查、离线锁定依赖的全特性全目标编译和默认 `easyapi` 编译，Python 脚本语法及新增文档引用已核对。本轮未启动 Docker，正式验收仍为 0/2。

**1063 · 待 Docker 验收的 Spark 父子账号迁移。** 合并到迁移恢复验收，计划 1 组，已通过 0，待完成 1，完成率 0.0%。

| 模块与子模块 | 场景 | 预期 | 实际结果 | 状态 | 复现依据 |
| --- | --- | --- | --- | --- | --- |
| 账号管理 / 父子迁移 | 采集活跃子账号、仅导父、预检补导、正式补导、重复提交及冲突回滚 | 源配置加密，预检无写入，补导保留子账号独立模型与调度，重试复用映射，回执错误时拒绝 | 待全量后端完成后在本地 Docker 运行 | 未测 | [来源样本](../scripts/legacy_candidate_fixture.py) · [目标事务](../src/accounts/import/linked_shadow/tests.rs) · [命令兼容性](../tests/test_account_backup_preflight.py) |

**1062 · 待 Docker 验收的 Live 迁移交接。** 复用候选库预检场景，共 1 组，完成 0，剩余 1，完成率 0.0%。

| 模块与子模块 | 场景与预期 | 实际结果 | 状态 | 复现依据 |
| --- | --- | --- | --- | --- |
| 迁移恢复 / Live 会话与计费 | 无 Redis 时报告 null；配对副本包含四种控制状态，验证匹配、用量缺失及会话标识冲突。当前及归档表均有记录时只计一次，单独的归档幂等键仍可查出；报告不含会话摘要 | 待运行 | 未测 | [候选库演练](../scripts/legacy_candidate_fixture.py) · [迁移工具](../src/bin/easyapi-users/live_cache.rs) |

**1061 · 待 Docker 验收的账号映射。** 复用既有账号绑定与回执过期场景，共 1 组，完成 0，剩余 1，完成率 0.0%。

| 模块与子模块 | 场景与预期 | 实际结果 | 状态 | 复现依据 |
| --- | --- | --- | --- | --- |
| 账号迁移 / 已绑定账号 | 单独改错短期回执的行号，或把两份回执改成相同的错误行号；预检和提交均返回 503。恢复正确记录后仍能重跑至原目标，目标软删除后返回 409 | 待运行 | 未测 | [账号绑定回归](../tests/auth_http/accounts.rs) |

**1060 · 账号导入的严格模式与断线重试。** 以下两组检查并入重构后的本地 Docker 回归，共 2 组，完成 0，剩余 2，完成率 0.0%。

| 模块与子模块 | 场景与预期 | 实际结果 | 状态 | 复现依据 |
| --- | --- | --- | --- | --- |
| 账号管理 / 数据提交 | 严格模式缺键返回 400，合法键允许导入，带首尾空格与规范拼写重跑只产生一个账号和一条回执；自定义到期时间生效；超长键与内部空格返回 400 | 待运行 | 未测 | [HTTP 场景](../tests/auth_http/accounts.rs) |
| 账号管理 / 多文件导入及来源绑定 | 同一选择在严格模式下遇到连接中断，重新提交保持同一键与合并时间；已恢复的候选库使用相同 ZIP 预检并重跑，绑定账号 ID 与数量一致 | 待运行 | 未测 | [原窗口用例](https://github.com/AsukaCC/EasySub2api/blob/895bbb145330b837e5bee817749dda7a13326dac/frontend/src/__tests__/integration/data-import.spec.ts) · [来源绑定演练](../scripts/check-account-origin.cjs) |

**1059 · 待 Docker 验收的迁移恢复场景。** 复用 WAL 备份到新目录的既有用例，共 1 个场景，完成 0，剩余 1，完成率 0.0%。

| 模块与子模块 | 场景与预期 | 实际结果 | 状态 | 复现依据 |
| --- | --- | --- | --- | --- |
| 备份恢复 / 用户验证 | 来源保有待完成会话与验证码；新快照清除临时记录；给旧格式同版本快照补入临时记录后再恢复，恢复库清除记录并保留正式通行密钥 | 待运行 | 未测 | [既有恢复场景](../tests/backup.rs) |

**1058 · 待 Docker 验收的安装诊断。** 全量重构后，在已有安装流程中增加以下两组检查，共 2 组，完成 0，剩余 2，完成率 0.0%。

| 模块与子模块 | 场景与预期 | 实际结果 | 状态 | 复现依据 |
| --- | --- | --- | --- | --- |
| 安装 / PostgreSQL | 可选构建对配置的目标和已有库成功；缺失库、无效凭据或其他目标返回 400，缺失库仍不存在；安装后返回 403 | 待运行 | 未测 | [连接实现](../src/setup/diagnostics.rs) · [安装场景](../tests/setup.rs) |
| 安装 / Redis | 可选构建以原 ACL 身份选择逻辑库，收到 PONG 后成功；错误密码、TLS 验证失败、非法库号或其他目标返回 400；安装后返回 403 | 待运行 | 未测 | [连接实现](../src/setup/diagnostics.rs) · [安装场景](../tests/setup.rs) |

**1056–1057 · 管理看板 / 缓存与条件刷新。** 复用现有图表和用户排行的 HTTP 场景，共 2 个场景，通过 0，未完成 2，完成率 0.0%。

| 模块与子模块 | 场景与预期 | 实际结果 | 状态 | 复现依据 |
| --- | --- | --- | --- | --- |
| 管理看板、管理员用量 / 快照权限 | 相同条件首次读取返回 200 与 ETag，等价查询命中且正文相同；弱标签或通配符匹配应返回 304 和空正文。普通用户或已撤权管理员持原标签访问仍需拒绝。核对数据范围、空图表和共享图表缓存 | 待 Docker 执行 | 未测 | [快照 HTTP 场景](../tests/auth_http/admin_usage_charts.rs) |
| 管理看板 / 用户趋势及消费排行 | 同指标、粒度、范围和上限的用户趋势应复用，按当地时间补零并保留原费用精度。已缓存空排行榜后录入用量，相同条件在缓存期内仍为空，改变上限可读取新排行。验证 30 秒和 5 分钟各自的失效时间 | 待 Docker 执行 | 未测 | [用户排行场景](../tests/auth_http/dashboard_users.rs) · [缓存时间边界](../src/user_directory/usage/snapshot.rs) |

**1055 · 管理用量 / 用户反查。** 沿用已有功能回归及迁移恢复流程，共 2 个场景，通过 0，未完成 2，完成率 0.0%。

| 模块与子模块 | 场景与预期 | 实际结果 | 状态 | 复现依据 |
| --- | --- | --- | --- | --- |
| 管理用量 / 用户选择器 | 输入大小写不同的个人 Key 片段。两把 Key 命中同一归档用户应只列一人；与邮箱匹配同时出现时按邮箱和 ID 排序，最多 30 人。管理员专页仅显示管理员，已删除 Key 的旧片段应无结果 | 待 Docker 执行 | 未测 | [HTTP 场景](../tests/auth_http/admin_usage.rs) |
| 迁移 / 候选库与恢复库 | 在候选库和恢复后的服务上，对同一批迁入的合成 Key 查询所属用户，核对角色、归档标记、顺序及展示字段；已删除 Key 的原片段应无结果 | 待 Docker 执行 | 未测 | [合成恢复流程](../scripts/legacy_candidate_fixture.py) |

**1053–1054 · 管理用量 / 统计与筛选。** 合并到原管理用量回归，共 2 个场景，通过 0，未完成 2，完成率 0.0%。

| 模块与子模块 | 场景与预期 | 实际结果 | 状态 | 复现依据 |
| --- | --- | --- | --- | --- |
| 管理用量 / 汇总和刷新 | 固定日期首次查询为 miss，相同条件翻页为 hit。修改合成用量后手动刷新为 bypass 并显示新值，随后普通读取仍是原值。核对不同角色、模型和到期后读取 | 待 Docker 执行 | 未测 | [管理用量用例](../tests/auth_http/admin_usage.rs) · [统计缓存](../src/usage_history/admin/stats_cache.rs) |
| 管理用量 / 选择器与权限 | 用完整权限管理 Key 按带重音字符和括号的备注查找归档用户；普通用户与受限 Key 应按原权限拒绝访问。核对两页返回的角色范围及字段 | 待 Docker 执行 | 未测 | [管理用量用例](../tests/auth_http/admin_usage.rs) · [权限目录](../src/auth/scoped.rs) |

**1051–1052 · 平台用户 / 暂存预检。** 复用同一迁移恢复流程，共 2 个场景，通过 0，未完成 2，完成率 0.0%。

| 模块与子模块 | 场景与预期 | 实际结果 | 状态 | 复现依据 |
| --- | --- | --- | --- | --- |
| 平台用户 / 初次暂存与重跑 | 首次预检可新增两人且目标仍为空。实际暂存后再查，两人均相同，预测新增为零 | 待 Docker 执行 | 未测 | [合成迁移流程](../scripts/smoke-legacy-users.py) |
| 平台用户 / 恢复与冲突 | 恢复后两人相同。损坏密文应终止。另一批含一个新增、一个相同、一个冲突时预测提交零行，与正式暂存回滚后原记录一致 | 待 Docker 执行 | 未测 | [恢复与冲突场景](../scripts/smoke-legacy-users.py) |

**1049–1050 · 安装向导与旧库启动，待 Docker 验收。** 本批合并为 2 个场景，已通过 0，未完成 2，完成率 0.0%。

| 模块与子模块 | 场景与预期 | 实际结果 | 状态 | 复现依据 |
| --- | --- | --- | --- | --- |
| 安装 / 首次登录与重启 | 空卷启动后打开安装页，注册 API 应返回 404。提交后应在原端口登录，复查管理员数量和并发额度。并发提交只成功一次；重启后向安装接口提交不完整表单应收到 403 | 待执行 | 未测 | [Docker 安装脚本](../scripts/smoke-setup.py) · [并发安装用例](../tests/setup.rs) |
| 迁移 / 已有用户、跳过向导 | 在有普通用户、归档用户或管理员的副本上核对安装前后身份、数量及调度标记。完整候选库直接进入业务服务。另用空卷分别启停 `SKIP_SETUP` 并重启，确认跳过向导未写入用户和标记 | 待执行 | 未测 | [存储用例](../src/store.rs) · [启动分支](../src/setup.rs) |

**1047–1048 · 旧导入恢复，纳入本地 Docker 迁移验收。** 本批合并为 2 个场景，已通过 0，未完成 2，完成率 0.0%。

| 模块与子模块 | 场景与预期 | 实际结果 | 状态 | 复现依据 |
| --- | --- | --- | --- | --- |
| 迁移 / 账号导入结果 | 从合成快照生成候选库并恢复。原操作者重提应返回原数量和重放头，数据库中的账号数应保持原值。核对错误明文已移除、换文件或变更选项返回 409、截断回执返回 503 | 待执行 | 未测 | [候选库恢复用例](../scripts/legacy_candidate_fixture.py) · [旧回执匹配](../src/accounts/import/legacy.rs) |
| 账号管理 / 重试与权限 | 核对处理中和退避中请求的 409、原因及适用的等待时间。退避到期后重试，重复提交应只写一次。分别核对管理员会话、不同完整权限 Key、过期及撤销凭证 | 待执行 | 未测 | [迁移与重试用例](../scripts/legacy_candidate_fixture.py) · [管理 Key 隔离用例](../tests/auth_http/scoped_keys.rs) |

**1045–1046 · 备份权限与账号导入重试，待 Docker 验收。** 本批合并为 2 个功能场景，已通过 0，未完成 2，完成率 0.0%。

| 模块与子模块 | 场景与预期 | 实际结果 | 状态 | 复现依据 |
| --- | --- | --- | --- | --- |
| 账号管理 / 导入重试 | 同一管理 Key 重试应返回原结果及重放头，改文件应返回 409；同一管理员的另一把完整权限 Key 可独立提交。核对最终账号数 | 待执行 | 未测 | [账号导入隔离用例](../tests/auth_http/scoped_keys.rs) |
| 账号与代理管理 / 备份权限及审计 | 受限 Key 的备份与预检请求应被拒绝；开启二次验证后，机器凭证的原文导出被拒绝，已验证管理员会话可导出。核对审计记录的操作者、结果及备份正文保护 | 待执行 | 未测 | [管理 Key 用例](../tests/auth_http/scoped_keys.rs) · [会话二次验证用例](../tests/auth_http/mfa.rs) · [备份审计](../src/audit/key_lifecycle.rs) |

**1043–1044 · 纳入后端重构后的 Docker 验收。** 本批共 3 个场景，已通过 0，待完成 3，完成率 0.0%。

| 模块与子模块 | 场景与预期 | 实际结果 | 状态 | 复现依据 |
| --- | --- | --- | --- | --- |
| 账号管理 / 目标预检与导入 | 对同一账号连续预检两次均应为待新建，普通用户被拒绝；正式导入后再次预检应为已绑定，回执重跑复用原账号 | 待执行 | 未测 | [候选库恢复用例](../scripts/legacy_candidate_fixture.py) |
| 迁移 / 账号来源与回滚 | 核对 SQLite 0388 对每个来源 ID 的平台、类型、父 ID；错误绑定应返回 409。预检和失败后的账号、代理、分组、回执数应与预检前一致；检查旧候选库升级及恢复 | 待执行 | 未测 | 合成 PostgreSQL 快照、账号 ZIP 和升级前备份 |
| 个人 Key / 来源引用 | 对缺所属用户、缺主分组、缺顺序分组分别比较预检和写入结果，核对整批回滚及原目标库内容 | 待执行 | 未测 | [个人 Key 迁移](../src/bin/easyapi-users/key_stage.rs) |

**1041–1042 · 纳入全量重构后的 Docker 验收。** 本批计划 3 个场景，已通过 0，未完成 3，完成率 0.0%。

| 模块与子模块 | 场景与预期 | 实际结果 | 状态 | 复现依据 |
| --- | --- | --- | --- | --- |
| 系统设置 / Codex 版本 | 管理员保存合法预发布版本，检查清单请求及诊断来源。低版本应返回 400，清空后使用同步或内置值。普通用户应拒绝访问 | 待执行 | 未测 | 原设置页与合成清单上游 |
| 后台任务 / 版本同步 | 检查稳定版本筛选、首次启动跳过近期记录、关闭开关与防降级，核对诊断中的实际生效值 | 待执行 | 未测 | 固定上游版本同步场景与合成发布元数据 |
| 迁移恢复 / 网关设置 | 从旧库迁移版本、同步时间、Codex 限制与 Grok 设置，核对缺失和空值，保存后重启并恢复备份 | 待执行 | 未测 | 合成旧库与 SQLite 0387 候选库 |

**1039–1040 · 并入本地 Docker 验收。** 本批 3 个场景，通过 0，待完成 3，完成率 0.0%。

| 模块与子模块 | 场景与预期 | 实际结果 | 状态 | 复现依据 |
| --- | --- | --- | --- | --- |
| Live / 建会请求 | 两个入口交叉提交 JSON 和 multipart。核对缺 SDP、非对象会话、尾随 JSON、分组别名及嵌套停用模型的响应 | 待执行 | 未测 | 固定版 openai_live_test.go 与合成会话 |
| Live / 准入 | 核对错误平台 404、开关关闭 403、普通和简易模式额度、用户槽耗尽 429。Linux 正常准入后应收到明确的设备证明 503，不出现会话和扣款 | 待执行 | 未测 | 使用独立测试 Key 和分组，并查询钱包与用量 |
| 迁移 / Live 分组 | 混合启用、关闭、删除、零价、空价和八位分钟价，比较源库与候选库。交换两个组的价格应检测出差异；重跑和恢复后检查原设置 | 待执行 | 未测 | 同一只读快照与还原的候选库 |

可用证明环境下的成功建会、Sideband 和终止结算仍在后端开发范围。Linux 的预期拒绝仅覆盖对应准入场景。

**1037–1038 · 并入 Docker 的 Messages 计费回归。** 本批按三个端到端场景归并，已通过 0，待完成 3，完成率 0.0%。

| 模块与子模块 | 场景与预期 | 实际结果 | 状态 | 复现依据 |
| --- | --- | --- | --- | --- |
| 账号管理 / 超量开关 | 对导入账号依次使用缺失、关闭和开启的开关。核对已冷却模型首发方式、搜索目标 Flash，以及普通限流与明确免费配额耗尽时的请求次数 | 待执行 | 未测 | 在原账号页配置合成账号，对照上游收到的请求与原请求 ID |
| 调度 / 权限与冷却 | 在免费拒绝和积分请求之间关闭开关、撤销 Key、移出分组或触发停调规则。核对付费请求数为零。明确积分不足时核对五小时标记，容量不足及超时分别检查标记与回执 | 待执行 | 未测 | 合成上游控制响应时序，检查账号状态和回执 |
| 计费 / 成功与结果不明 | 同步及流式成功时核对一次 RPM、一次扣费；客户端断线、上游 5xx 或付费空流时核对已知用量结算或待对账回执。并发成功与拒绝时检查新冷却标记 | 待执行 | 未测 | 对照合成上游派发记录、使用记录及钱包流水 |

**1035–1036 · 本地 Docker 验收计划。** 本批 4 个场景，已通过 0，剩余 4，完成率 0.0%。

| 模块与子模块 | 场景与预期 | 实际结果 | 状态 | 复现依据 |
| --- | --- | --- | --- | --- |
| 个人 Key / 图片响应 | 合成上游交错发送正文、思考、内嵌图片与引用。对照同步及流式内容顺序，另核对非法图片类型及超限事件的错误和回执状态 | 待执行 | 未测 | 通过原 Messages 入口回放同一组帧 |
| 用量 / 价格及预留 | 总输出 10、图片 3、正文单价 2、图片单价 5 时两部分费用应为 14 和 15；同一渠道图片价置零或留空时费用应为 0 和 14 的合计。分别检查目录价格回退、超出预留上限及账号自定义统计 | 待执行 | 未测 | 原价目与钱包流水对照，并复用新增的价格回归用例 |
| 使用记录 / 个人和管理员 | 在相同时间范围查询原生文本、原生 Gemini 图片、Antigravity 图片和旧库归档用量。核对单条详情、汇总的图片 token、总输出与费用 | 待执行 | 未测 | 对照两个角色的用量 API 及原界面 |
| 迁移 / 结算恢复 | 从空库和带零图片用量旧回执的 0385 库升级，在计量后中断服务、重启补结算并重复请求。检查单笔扣费、回执幂等及备份恢复 | 待执行 | 未测 | 核对迁移版本、回执与余额流水 |

本批只运行格式和编译检查。测试结果在后端全量完成后按 Docker 实际执行情况追加。

**1033–1034 · 纳入重构后的 Docker 功能回归。** 本批 4 个场景，已通过 0，剩余 4，完成率 0.0%。

| 模块与子模块 | 场景与预期 | 实际结果 | 状态 | 复现依据 |
| --- | --- | --- | --- | --- |
| 个人 Key / 内置搜索 | 在专用入口发送单个搜索工具，在通用入口混用别名、重复声明和本地函数。检查 Flash 模型、单个搜索声明、混合开关及引用文本 | 待执行 | 未测 | 合成项目上游记录请求，分别回放同步和流式调用 |
| 账号调度 / 搜索限流 | 搜索返回 429 后重试搜索和普通对话。核对 Flash 及共享冷却的生效范围，并对比自定义上游账号的选路 | 待执行 | 未测 | 两个合成账号以及账号状态和回执 |
| 计费 / 模型与预算 | 使用超过 24576 的思考预算，在单次调用中核对 Flash 请求上限、回执预留、客户端模型、响应模型及最终扣费 | 待执行 | 未测 | 对照渠道计费配置、实际发送正文及钱包流水 |
| 个人 Key / 历史会话 | 多轮输入含顶层和消息内系统文本、缓存标记、普通函数及带签名和缺签名的历史思考。核对系统文本顺序、缓存用量和思考预算；分别检查覆盖、派生和无首段文本时的会话标识 | 待执行 | 未测 | 对照合成上游收到的连续两轮请求 |

这些场景复用已有 Messages 回归环境，按功能合并执行。

**1031–1032 · 全量重构后在本地 Docker 执行，当前 0/5 个场景通过，剩余 5 个。**

| 模块与子模块 | 场景与预期 | 实际结果 | 状态 | 复现依据 |
| --- | --- | --- | --- | --- |
| 个人 Key / Messages | 合成上游分帧发送正文、思考、签名、工具及重复引用。检查事件顺序、块索引、来源编号及客户端模型名称 | 待执行 | 未测 | 专用和通用入口各用同一组合响应 |
| 计费 / 流式结束 | 先发结束原因再发最终用量，夹入结束标记。核对缓存和思考计量、扣款与结束事件；模拟结算失败时客户端收到错误 | 待执行 | 未测 | 逐帧控制上游并对照回执与流水 |
| 网关 / 断线与超时 | 首段后断开客户端并延迟发送用量；另模拟半行超时、供应商错误与中断。检查有限读取、明确错误、已知用量结算及模糊回执对账 | 待执行 | 未测 | 核对调用次数、结算和错误事件 |
| 调度 / 空响应 | 注释后直接 EOF，检查同号重试和耗尽后的冷却换号；对比已发 ping、已发正文或已收到用量的流，检查无重复发送和扣款 | 待执行 | 未测 | 记录合成上游各账号的尝试次数 |
| 账号 / 刷新与重选 | 配置复合分组和临期令牌，分别在重试期间变更分组或撤销授权。核对模型映射、权限、RPM 与账号并发位 | 待执行 | 未测 | 对照网关回执和账号实际收到的请求 |

本批属于开发阶段，以上场景计入后续功能回归任务。正式 Docker 验收仍为 0/2。

**1029–1030 · 纳入全量重构后的 Docker 功能验收**

| 模块与子模块 | 场景与预期结果 | 实际 | 状态 |
| --- | --- | --- | --- |
| 网关 / 同步工具调用 | 用专用入口声明两个函数，含嵌套 custom 及 schema 引用。合成上游先返回正文再返回两个调用，其中一个缺 ID。检查块顺序、补齐的 ID、原参数、签名和停止原因。通过通用入口按相反顺序回传结果，检查名称、ID、空成功及空错误文案 | 待 Docker | 未测 |
| 网关 / 图片及工具附件 | 一条用户消息含 base64 图片，另一条含两个工具结果和内嵌图片、PDF。检查普通图片位置、全部结果在前、结果附件在后及媒体类型。对照无附件请求的账号回执 | 待 Docker | 未测 |
| 计费 / 思考与失败 | 对自适应高阶 Opus 和显式思考预算分别核对实际发送上限与回执预留，最终按真实缓存、输入和输出结算。对循环 schema 检查本地错误、无上游发送、无悬挂预留；畸形函数响应进入对账 | 待 Docker | 未测 |
| 账号管理 / OAuth 续签 | 使用合成授权服务，模拟临期成功、并发刷新、失效及超时。核对重复刷新次数、重新选号和持久化的替换凭据；刷新期间撤销 Key 后不得发送生成请求。无刷新凭据、缺项目及已限额账号按配置筛除 | 待 Docker | 未测 |

开发检查已通过 `cargo fmt --all -- --check`、全特性全目标的离线锁定依赖 `cargo check` 和默认服务 `cargo check --bin easyapi`。上述四项均待 Docker 执行。

复现入口见[转换代码](https://github.com/AsukaCC/EasyApi/blob/171bb0b5bf23b28e8f85991cce2bef42f3a60e94/src/personal_keys/gateway/messages/antigravity/request.rs)、[接收及结算](../src/personal_keys/gateway/messages.rs)和[刷新租约](../src/accounts/refresh.rs)。

**1028 · 合并到 Docker 验收的场景**

| 模块与子模块 | 场景与预期 | 实际 | 状态 |
| --- | --- | --- | --- |
| 网关 / Antigravity OAuth Messages | 合成项目与令牌，固定上游返回分帧的正文、思考、缓存和结束用量；从专用和通用入口检查模型别名、内容顺序、实际账号、余额流水和个人用量。检查 OAuth 出站请求仅用 Bearer 授权 | 待 Docker | 未测 |
| 账号管理 / 分组调度 | 在同组配置 OAuth 与自定义上游，分别发送文本、流式和工具请求。核对实际账号、OAuth 专用分组和隐私标记约束；缺少项目、令牌临期或模型额度耗尽时跳过当前 OAuth 同步通道 | 待 Docker | 未测 |
| 网关 / 调用中断 | 模拟错误事件、连接中断、缺失终止或计量数据、凭据回显及 429。检查调用状态、客户端错误和对账记录；模糊结果不能自动按零用量结算 | 待 Docker | 未测 |
| 迁移恢复 / 0385 | 空库及从 0384 升级后复核新旧账号回执、余额和恢复备份后的流水 | 待 Docker | 未测 |

开发检查已通过 `cargo fmt --all -- --check`、离线锁定依赖的全工作区全特性全目标 `cargo check`，以及默认特性的 `cargo check --bin easyapi`。本批未启动 Docker 或执行功能用例。

复现入口见[Messages 转换](https://github.com/AsukaCC/EasyApi/blob/171bb0b5bf23b28e8f85991cce2bef42f3a60e94/src/personal_keys/gateway/messages/antigravity.rs)及[0385 迁移](../migrations/0385_antigravity_oauth_messages.sql)。

**1026–1027 · Docker 待测场景**

| 模块与子模块 | 场景与预期 | 实际结果 | 状态 |
| --- | --- | --- | --- |
| 分组管理 / Live 与复制 | 用管理员及全权限 Key 查询环境，创建启用 Live 的 OpenAI 分组、复制、排序和删除。检查副本初始停用、开关保留、不同 Key 同名重试互相隔离；只读 Key 无法写入 | 待 Docker | 未测 |
| 迁移恢复 / 复制回执 | 从空库及 0383 升级，导入成功、处理中、失败可重试和冲突的合成回执。在副本已删除的情况下重放已保存的成功响应，检查副本与分组绑定数量 | 待 Docker | 未测 |
| 迁移恢复 / Live 用量 | 同一批次含有时长、缺失时长和小数费用的记录，查看候选报告及原页面。交换同金额记录的用户或 Key、修改入口或时长时，对账应发现差异 | 待 Docker | 未测 |

本批通过 `cargo fmt --all -- --check`、`cargo check --offline --locked --workspace --all-features --all-targets` 和 `cargo check --offline --locked --bin easyapi`。合成用例仅完成编译。[分组回归用例](../tests/auth_http/group_duplicate.rs) · [Live 对账用例](../src/bin/easyapi-users/archive/live.rs)

**1025 · Docker 功能回归待测场景**

| 模块与子模块 | 场景与预期 | 实际结果 | 状态 |
| --- | --- | --- | --- |
| 账号管理 / CRS 确认同步 | 用同一组合成来源依次提交仅选一项、省略列表、空列表。核对四类账号的转换、计数、旧账号字段和代理绑定；重复 ID 或字段冲突只回滚对应行 | 待 Docker | 未测 |
| 账号管理 / 权限与恢复 | 读取导出后撤销权限，应无写入。检查响应与日志脱敏、失败行无残留代理、OAuth 刷新失败保留同步回执；从同步前备份恢复，对账账号和代理 | 待 Docker | 未测 |

复现使用[确认同步入口](../src/accounts/crs/sync.rs)和[合成样例](../src/accounts/crs/tests.rs)，与 1024 预览合并为一轮。开发检查已通过 `cargo fmt --all -- --check`、`cargo check --offline --locked --workspace --all-features --all-targets` 和 `cargo check --offline --locked --bin easyapi`。合成用例已编译，待执行。

**1024 · Docker 功能回归待测场景**

| 模块与子模块 | 场景与预期 | 实际结果 | 状态 |
| --- | --- | --- | --- |
| 账号管理 / CRS 预览 | 从原弹窗连接合成 CRS，核对四类账号分类、挂载路径、同名不同 ID、旧备份导入、已删除与影子账号。重复预览不改变本地账号及代理数量 | 待 Docker | 未测 |
| 账号管理 / CRS 预览权限与错误 | 普通用户和只读管理 Key 无权发起远端请求。合法管理员遇到白名单拒绝、登录失败或超限导出时得到错误，响应及审计中不含来源口令和导出内容 | 待 Docker | 未测 |

合成用例使用本地 HTTP 源和加密账号记录，覆盖来源协议与分类。[用例](../src/accounts/crs/tests.rs)

**1023 · Docker 功能回归待测场景**（本阶段仅做开发检查）

| 模块与子模块 | 场景与预期 | 实际结果 | 状态 |
| --- | --- | --- | --- |
| 网关 / Antigravity Messages | 导入合成自定义账号并绑组，通过专用入口同步请求、通用入口流式请求；核对所选账号、上游路径、两种认证头、缓存用量及 Antigravity 平台额度，每次成功仅结算一次 | 待 Docker | 未测 |
| 网关 / 上游拒绝与中断 | 合成上游返回 429，客户端取得脱敏错误，账号页记录模型恢复时间且钱包无扣款；发送后连接中断、用量不明时核对待对账回执 | 待 Docker | 未测 |

**1021–1022 · 完整重构后在 Docker 合并验证以下场景。**

| 模块与子模块 | 场景与预期 | 实际结果 | 状态 |
| --- | --- | --- | --- |
| 账号管理 / Grok 授权表单 | 分别使用默认配置、YAML 开启及环境变量关闭启动容器。管理员读取与实际开关一致的布尔值，页面相应显示或隐藏选项；普通用户与受限 Key 收到 403 | 待 Docker | 未测 |
| 用户管理 / 身份修复 | 对同一绑定请求分别使用完整权限自定义管理 Key 和只读 Key，预期 200 和 403；复用 1020 的归属冲突与回滚场景 | 待 Docker | 未测 |
| 个人 Key / Anthropic 计数 | 用普通、根路径和专用计数入口核对余额不足、无可用账号、直接分组及复合别名；选中 Antigravity 账号时返回协议 404，检查无上游生成、无计费流水 | 待 Docker | 未测 |

依据见 [Grok 表单与权限样例](../tests/auth_http/grok_oauth.rs)、[管理员身份修复样例](../tests/auth_http/user_directory.rs)、[计数样例](../tests/auth_http/count_tokens.rs) 和[固定版计数转发](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/gateway_count_tokens.go)。

**1020 · 管理员用户管理与身份迁移，待全量重构后的 Docker 验收。**

开发检查已通过 `cargo fmt --all -- --check`、`cargo check --offline --locked --workspace --all-features --all-targets` 和 `cargo check --offline --locked --bin easyapi`。下列场景尚未执行。

| 模块与子模块 | 场景与预期 | 实际结果 | 状态 |
| --- | --- | --- | --- |
| 用户管理 / 身份修复 | 普通用户和受限 Key 均不能写入；管理员绑定四类身份。重复提交保留创建时间、发行者和未提供的渠道元数据，显式元数据替换旧值 | 待 Docker | 未测 |
| 用户管理 / 所有权 | 另一用户占用主体或渠道应分别返回 409。渠道冲突时回滚刚创建的主体；微信旧别名修复后复用原记录 | 待 Docker | 未测 |
| 用户登录与资料 | 绑定后的模拟 OAuth 回调解析到原用户，检查个人资料、解绑及最后登录方式。审计只记录操作、用户 ID 和结果 | 待 Docker | 未测 |
| 旧用户导入 / 恢复 | 将含旧微信渠道别名、邮箱自定义元数据及 OIDC 渠道的合成旧库生成候选库并重跑；核对原 ID、行数、解密原文和归属。恢复 0381 备份后核对期间变动 | 待 Docker | 未测 |

复现依据见 [Rust HTTP 场景](../tests/auth_http/user_directory.rs) 和 [固定上游身份绑定用例](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/admin_service_auth_identity_binding_test.go)。

**1019 · 图片工作台，追加至重构后的 Docker 功能回归。**

| 模块与子模块 | 场景与预期 | 实际结果 | 状态 |
| --- | --- | --- | --- |
| 图片任务 / 异步提交 | 提交同时含 `"Stream":true` 和非法图片数量的 JSON，预期优先返回流式请求错误；再按相反顺序提交重复布尔字段，检查最后一个有效值和 multipart 分支 | 待 Docker | 未测 |
| 图片任务 / 所有权和重试 | 关闭存储，换用同用户另一把 Key 重试应得 404。原 Key 无可用正文时应得 503；提交替换正文应得 202、原 ID、queued 和轮询地址。执行前已收回图片权限时应以 403 结束，之后空正文重试应复用缓存 | 待 Docker | 未测 |
| 图片任务 / 异步校验 | 同时提供非法数量和大小写变体的流式标志，优先返回异步任务不支持流式的 400。另核对重复字段、null 和 multipart 表单 | 待 Docker | 未测 |
| 图片任务 / 上传失败 | 模拟对象写入成功但响应丢失，观察限时清理及内存回退；核对任务终态、对象和计费回执 | 待 Docker | 未测 |

复现依据见[所有权与重试用例](../tests/auth_http/images.rs)、[流式标志样例](../src/personal_keys/gateway/images/tasks/streaming.rs)及固定版的 [TestAsyncImageHandlerRetriesExistingTaskAndDeletesTerminalTask](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/handler/image_task_handler_test.go)。

**1017–1018 · 并入重构后的 Docker 功能与恢复验收。**

| 模块与子模块 | 场景与预期 | 实际结果 | 状态 |
| --- | --- | --- | --- |
| 网关 / System One | 直接组和复合别名各发一次合成评分请求，捕获模拟上游收到的字节。只改映射的模型，保留问题次序与扩展。重复顶层键、非标准字段大小写、流式请求及不兼容分组在派发前拒绝 | 待 Docker | 未测 |
| 安全审核 / System One | 在嵌套对象键、重复扩展值及带 system-reminder 的文本中放入命中规则的合成词。检查拦截、模拟上游请求数和余额 | 待 Docker | 未测 |
| 计费与用量 / Jev | 模拟上游返回数值字符串、小数、缺失用量、超大响应、JSON 凭据回显与 422。核对端点、精确金额、重试和账号状态；连接中断按回执对账 | 待 Docker | 未测 |
| 专用网关 / Antigravity 计数 | 分别使用无余额、无可用账号、可选中账号的合成 Key 请求。核对资格错误、调度错误及选中后 404；检查无上游 POST、无扣款 | 待 Docker | 未测 |
| 迁移恢复 / 0381 | 由 0380 快照升级，重跑两类导入，核对历史端点和余额，再验证恢复与新增账务对账 | 待 Docker | 未测 |

场景依据见[请求样例](../src/personal_keys/gateway/responses_ws/http/systemone/request.rs)、[固定版 System One](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/handler/gateway_systemone.go)与[固定版计数处理](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/gateway_count_tokens.go)。

**1016 · TypeSafe 协议选择，待 Docker 合并验证。**

| 模块与子模块 | 场景与预期 | 实际结果 | 状态 |
| --- | --- | --- | --- |
| 个人 Key / 文本协议 | 直接 TypeSafe 分组、组合规则映射别名、多分组模型检测，分别通过 Messages、计数、Chat 和 Responses 调用。预期 404 含原生路径、无计费回执 | 待 Docker | 未测 |
| 账号管理 / 连接测试 | 模拟供应商在 JSON 转义字符串中回显合成密钥，随后给同名字段返回空值。预期前端收到错误事件，正常预览仍支持原文和 UTF-8 截断 | 待 Docker | 未测 |

复现依据见[网关用例](../tests/auth_http/gateway_admission.rs)和[连接测试用例](../tests/auth_http/account_connection.rs)。

**1014–1015 · 并入 Docker 功能与迁移验收。** 下列场景均未执行。

| 模块与子模块 | 场景与预期 | 实际结果 | 状态 |
| --- | --- | --- | --- |
| 账号管理 / 旧库绑定 | 缺失备用代理、已有代理状态冲突时返回 409，并回滚先前插入的代理、账号与回执。修正文件后重跑一次成功，再次提交复用同一绑定 | 待 Docker | 未测 |
| 迁移 / 历史回执 | 含警告的旧绑定在短期回执到期前后都报告冲突。普通账号文件仍可部分成功并返回行号 | 待 Docker | 未测 |
| 通用 HTTP / 客户端遥测 | 安装前提交返回 404，安装后提交空正文和非 JSON 正文均返回空的 200 响应，无令牌要求；检查遥测正文没有进入存储或日志 | 待 Docker | 未测 |

本轮已通过 Rust 格式检查、全特性及全部目标编译检查、默认服务编译检查和 Python 迁移脚本语法检查。功能结果以 Docker 实测为准。复现依据见[账号导入用例](../tests/auth_http/accounts.rs)、[普通导入用例](../tests/auth_http/import_probes.rs)和[通用路由](../src/lib.rs)。

**1012–1013 · 合并进既有 Gemini 和迁移恢复验收。** 以下均为待执行场景。使用本地模拟供应商及合成账号，按请求次数、类型、时间和数据库回执对账。

| 模块与子模块 | 场景与预期 | 实际结果 | 状态 |
| --- | --- | --- | --- |
| SDK / 单账号 503 | 比较真正单账号、两个账号中仅一个匹配模型，以及 503 后选号耗尽。核对短等待、单次 15 秒、累计 30 秒、最多三次、最后响应与中途断开 | 待 Docker | 未测 |
| 账号管理 / 积分开关 | 对照缺失、关闭、显式开启、派发前关闭及并发编辑。普通限频或容量不足不触发从免费配额切换到积分；明确免费配额耗尽时仅允许开启的账号追加积分请求 | 待 Docker | 未测 |
| 用量 / 恢复 | 模拟积分成功、明确积分耗尽、408、5xx、连接中断。核对同步及流式回执、钱包、订阅、五小时标记、并发新标记和从快照恢复后的下一次调用 | 待 Docker | 未测 |

开发阶段已通过 `cargo fmt --all -- --check`、`cargo check --offline --locked --workspace --all-features --all-targets` 和 `cargo check --offline --locked --bin easyapi`。

复现依据见[单账号重试](https://github.com/AsukaCC/EasyApi/blob/dfda81d802774b467f03f3d402cc61a3173fa5ae/src/accounts/dispatch/gemini/quota_limits.rs)、[积分派发](https://github.com/AsukaCC/EasyApi/blob/dfda81d802774b467f03f3d402cc61a3173fa5ae/src/accounts/dispatch/gemini/credits.rs)和[编辑语义](../src/accounts/overages.rs)。

**1010–1011 · 并入 Gemini 网关和账号恢复的 Docker 验收。** 开发阶段通过 `cargo fmt --all -- --check`、`cargo check --offline --locked --workspace --all-features --all-targets` 和 `cargo check --offline --locked --bin easyapi`。以下功能场景待后端全量完成后执行。

| 模块与子模块 | 合成场景与预期 | 实际结果 | 状态 |
| --- | --- | --- | --- |
| 系统设置 / 模型回退 | 全局开关分别打开和关闭；Antigravity 模型 404 均不追加备用模型请求，核对错误和调用次数 | 待 Docker | 未测 |
| 网关 / 模型配额与账号状态 | 短等待跨越 7 秒边界、缺少延迟、无 RPC 详情、并发及凭据轮换；核对精确模型与共享范围、状态控件和较晚的恢复时间 | 待 Docker | 未测 |
| 网关 / 共享容量与取消 | 模拟多次容量不足后恢复、耗尽、十秒内再次拒绝、等待时断连；核对调用次数、无账号级停调、清理已拒绝调用的预留 | 待 Docker | 未测 |
| 迁移恢复 / 调度 | 恢复含有效与过期模型冷却的合成账号，复核共享范围、短期容量状态、最新会话及最终账务 | 待 Docker | 未测 |

复现依据见[模型限流](https://github.com/AsukaCC/EasyApi/blob/dfda81d802774b467f03f3d402cc61a3173fa5ae/src/accounts/dispatch/gemini/quota_limits.rs)、[重试](https://github.com/AsukaCC/EasyApi/blob/dfda81d802774b467f03f3d402cc61a3173fa5ae/src/accounts/dispatch/gemini/retry.rs)及计费回执处理（旧路径 `src/personal_keys/gateway/gemini_models/call.rs`）。

**1008–1009 · 并入 Gemini 功能与迁移恢复两个 Docker 验收任务。** 后端尚在重构，以下场景均未执行。

| 模块与子模块 | 合成场景与预期 | 实际结果 | 状态 |
| --- | --- | --- | --- |
| 账号与模型选择 | 对比静态 Key 和 OAuth、显式模型映射与思考预算边界；核对并发刷新、项目字段回退、缺项目、prod/daily | 待 Docker | 未测 |
| SDK 工具与结构化输出 | 比较两种命名、已有 responseSchema 优先、本地引用、枚举、联合和元组；循环引用返回 400，预留释放 | 待 Docker | 未测 |
| 网关响应与错误 | 同步聚合多帧文本和图片，核对空流重试；流式验证首帧和断流。注入含合成邮箱、项目号和凭据的拒绝响应，核对 SDK、错误规则和运维记录 | 待 Docker | 未测 |
| 用量与恢复 | 在普通和简易模式对比图像别名映射、预留和扣费；重启与恢复后复核钱包、订阅、回执及有效凭据 | 待 Docker | 未测 |

开发检查已通过 `cargo fmt --all -- --check`、`cargo check --offline --locked --workspace --all-features --all-targets` 和 `cargo check --offline --locked --bin easyapi`。全目标检查编译测试目标，功能执行留到 Docker。

复现依据见[派发](https://github.com/AsukaCC/EasyApi/blob/dfda81d802774b467f03f3d402cc61a3173fa5ae/src/accounts/dispatch/gemini/antigravity.rs)、[聚合](https://github.com/AsukaCC/EasyApi/blob/dfda81d802774b467f03f3d402cc61a3173fa5ae/src/accounts/dispatch/gemini/collect.rs)、回执计费（旧路径 `src/personal_keys/gateway/gemini_models/billing.rs`）及[错误处理](https://github.com/AsukaCC/EasyApi/blob/dfda81d802774b467f03f3d402cc61a3173fa5ae/src/accounts/dispatch/gemini/public_error.rs)。

**1007 · 并入 Gemini SDK 的 Docker 功能回归和迁移恢复。** 开发检查已通过 `cargo fmt --all -- --check`、`cargo check --offline --locked --workspace --all-features --all-targets` 及默认 `cargo check --offline --locked --bin easyapi`。 以下场景实际结果均待执行，状态为未测。

| 模块与子模块 | 场景与预期 | 实际结果 | 状态 |
| --- | --- | --- | --- |
| SDK / 原生流式生成 | 使用模拟 AI Studio、Vertex、项目型 OAuth，首帧到达后暂停上游，SDK 应能立即读到内容；核对跨传输块的 SSE 行、OAuth 解包、工具与结束标记 | 待 Docker | 未测 |
| 用量 / 流式计费 | 在连续帧中重复图片并更新模型与用量，核对首帧耗时、流式筛选、单帧最大图数、最后用量、一次扣费及相同幂等键的三种动作 | 待 Docker | 未测 |
| 网关 / 断连与恢复 | 客户端断开后分别让供应商正常结束及中途断流；前者按完整计量对账，后者保留不确定回执；升级和恢复后复核旧同步分类与新流式分类 | 待 Docker | 未测 |

复现依据见原生流处理（旧路径 `src/personal_keys/gateway/gemini_models/stream.rs`）、计量写入（旧路径 `src/personal_keys/gateway/gemini_models/billing.rs`）与[历史视图](../migrations/0380_gemini_stream.sql)。

**1005–1006 · Gemini 同步生成的 Docker 验收计划。** 后端全量完成后将下列检查合入现有 Gemini SDK 与迁移恢复流程。本批实际功能结果均待执行，状态为未测。开发阶段已执行 `cargo fmt --all -- --check`、`cargo check --offline --locked --workspace --all-features --all-targets` 与默认 `cargo check --offline --locked --bin easyapi`，均通过。SQLite 0379 尚待实际升级和恢复验证。

| 模块与子模块 | 合成功能场景与预期 | 实际结果 | 状态 |
| --- | --- | --- | --- |
| SDK / 同步生成 | AI Studio、Vertex 返回原生 JSON；Code Assist 的多帧文本与最终工具、思考部分合并，末帧只有 usage 时仍按实际用量结算 | 待 Docker | 未测 |
| 账号 / 重试与回执 | 普通与强制路由按实际账号调用，明确拒绝按策略处理，确认前发生断流时保留回执；同一客户端幂等键分别计数和生成 | 待 Docker | 未测 |
| 个人与管理员用量 / 图片 | 别名模型返回多候选图片，单个 part 最多计一张，空数据与非图片不计；显式 token 与按张报价分别核对分项、图数、尺寸及总额 | 待 Docker | 未测 |
| 计费 / 区域与恢复 | 对照 Vertex 缓存区域、多区域及全局路径，检查目录与显式报价；恢复已计量回执并重试，核对钱包、订阅、简易模式窗口与统计 | 待 Docker | 未测 |

复现依据见同步入口（旧路径 `src/personal_keys/gateway/gemini_models/call.rs`）、[聚合](https://github.com/AsukaCC/EasyApi/blob/dfda81d802774b467f03f3d402cc61a3173fa5ae/src/accounts/dispatch/gemini/collect.rs)、[图数识别](../src/image_request/gemini.rs)及[冻结报价](../src/personal_keys/gateway/images/price.rs)。

1002–1004 开发检查已通过 `cargo fmt --all -- --check`、`cargo check --offline --locked --workspace --all-features --all-targets` 和默认配置的 `cargo check --offline --locked --bin easyapi`。SQLite 0377、0378 的实际升级、服务启动与功能场景均留到 Docker 验收。

**1004 · 多轮会话并入同一 Docker 功能用例。** 在 1003 的合成场景中追加一轮用户消息，核对完整消息前缀、不同 Key 与模型的隔离、超过五分钟及重启后的选号。预期在有效期内优先使用最长匹配的合格账号，重启后重新建立摘要索引。实际结果待执行，状态为未测。匹配逻辑（旧路径 `src/personal_keys/gateway/gemini_models/digest.rs`）

**1003 · 将 CLI 会话并入 1002 的调度场景。** 使用两个合成账号及相同 CLI 会话连续计数，比较首次、同号重试、绑定后故障切换和超过一小时后的用量。预期仅绑定后的故障切换把普通输入计入缓存读取。同组重试、不同分组隔离、恢复后过期检查一起执行。普通 SDK 增加 metadata、缓存文本和同上下文复用场景，并核对仅改变 User-Agent 产品版本的请求。实际结果待 Docker 验收，状态为未测。会话绑定（旧路径 `src/personal_keys/gateway/gemini_models/session.rs`） · 用量处理（旧路径 `src/personal_keys/gateway/gemini_models/billing.rs`）

**1002 · Gemini 计数验收补充。** 与 1001 合并为同一组 Docker 功能用例，均未执行。项目交付 3/8，剩 5（37.5%）；HTTP 静态匹配 727/759，剩 32（95.8%）；Docker 验收 0/2，剩 2（0.0%）。入口（旧路径 `src/personal_keys/gateway/gemini_models/call.rs`） · 回执（旧路径 `src/personal_keys/gateway/gemini_models/billing.rs`）

| 模块与子模块 | 场景及预期 | 实际结果 | 状态 |
| --- | --- | --- | --- |
| 原生网关 / 计数 | 使用合成 Key 分别调用两个入口。对照供应商用量和本地估算，核对 SDK 数值、历史及分项费用。 | 待 Docker 执行 | 未测 |
| 账号管理 / 调度 | 模拟项目配置错误、凭据失效及池模式。核对同号重试、跨账号切换、冷却和错误消息脱敏。 | 待 Docker 执行 | 未测 |
| 用量 / 窗口与恢复 | 普通及简易模式分别重发同一请求，在计量后、结算前重启。核对单条回执、余额及 Key 窗口，损坏响应留待对账。 | 待 Docker 执行 | 未测 |

后续先补齐同步生成、流式生成、粘性会话和跨账号计费，待全量后端完成后执行上述场景。

**1001 · Gemini SDK / 账号选择与计数回退。** 合并到后端完成后的 Gemini 功能回归，当前均未测。调度（旧路径 `src/personal_keys/gateway/gemini_models/schedule.rs`） · [计数](https://github.com/AsukaCC/EasyApi/blob/dfda81d802774b467f03f3d402cc61a3173fa5ae/src/accounts/dispatch/gemini/count.rs)

开发检查已通过 `cargo fmt --all -- --check`、全工作区全特性全目标 `cargo check` 和默认 `easyapi` 二进制编译检查。编译器仍提示公开 POST 待接入的代码未使用。本批计入实现记录，Docker 验收保持 0/2。

| 模块与子模块 | Docker 场景与预期 | 实际结果 | 状态 |
| --- | --- | --- | --- |
| 网关 / 调度 | 用多分组 Key 调用公开别名，等待账号槽时撤销分组资格。恢复排队后应拒绝，供应商无请求。 | 待公开 POST 接入后执行 | 未测 |
| 账号管理 / 转发 | 选择 API Key、项目 OAuth、Vertex 和 Antigravity OAuth，核对各自代理、地址和凭据类型。只有 Antigravity OAuth 在本地返回零。 | 待执行 | 未测 |
| 计数 / 失败与用量 | 模拟网络中断、503、OAuth 权限范围不足及本地凭据缺失。核对重试预算、估算、错误和用量流水。带缓存、思考及图像的实际用量应从 usageMetadata 读取。 | 待执行 | 未测 |
| 账号管理 / 冷却 | 对同一 429 分别启用自定义状态码、池模式、模型冷却，再轮换凭据；核对供应商重置时间及新账号状态。 | 待执行 | 未测 |

**1000 · Gemini 原生调用准入，Docker 功能验收未开始。** 将以下场景合并到 0999 的 Gemini 调用验收中，正式验收仍为 0/2。

开发检查已通过 Rust 格式、全工作区全特性全目标编译、默认服务编译和 Compose YAML 解析。默认编译报告 4 条未使用代码警告，对应尚待公开 POST 使用的入站调用对象、路径解析、准入方法和 Gemini 风控输入。功能用例留到后端完成后执行。

| 模块与子模块 | Docker 场景与预期 | 实际结果 | 状态 |
| --- | --- | --- | --- |
| 个人 Key / 模型调用 | 同一 Key 用冒号与斜杠写法计数。用户排队期间撤销 Key 或改变转发目标，恢复排队后应在调用供应商前终止。 | 待公开入口接入后执行 | 未测 |
| 风控 / 提示词审计 | 分类只取末条用户内容。用带系统指令、模型回复、内嵌图片和嵌套子请求的合成输入，对照全文及最近一轮审计内容。审计节点拒绝或不可用时核对 Google 错误详情及请求 ID。 | 待执行 | 未测 |
| Key 限额 / 简易模式 | 用同一已达到金额窗口上限的 Key 分别在开关关闭与开启时计数；开启时应被拒绝并且没有上游调用。 | 待执行 | 未测 |

入站代码（旧路径 `src/personal_keys/gateway/gemini_models/inbound.rs`） · [审计场景](https://github.com/AsukaCC/EasyApi/blob/f23233d4dd4f2b13b78291207f1238072dcc041a/src/settings/prompt_audit/transcript.rs) · [分类场景](../src/settings/risk_control/contracts.rs)

**0999 · Gemini 原生请求构造，功能测试留到本地 Docker。** Rust 格式检查、全工作区全特性全目标编译和默认服务编译均通过。动作名称、Code Assist 请求头和 Vertex 缓存资源格式已与固定提交核对。

| 模块与子模块 | 合并到 Docker 的场景与预期 | 实际结果 | 状态 |
| --- | --- | --- | --- |
| 账号连接 / Gemini OAuth | 通过原页面触发连接检查，模拟 Code Assist 核对项目、模型、请求封装、CLI 请求头及 SSE 返回 | 待执行 | 未测 |
| 原生调用 / 项目型 OAuth | 同账号执行 countTokens 与 generateContent，前者发往 AI Studio 并保留请求体，后者使用 Code Assist 的上游流。复用此场景验证计数回退与实际入账用量 | 待公开入口接入后执行 | 未测 |
| 原生调用 / Vertex | 请求引用缓存时按缓存所在区域发往项目端点，Express 账号使用全局端点 | 待执行 | 未测 |
| 内容风控 / 搜索与向量 | 对 Gemini 格式的末轮用户输入提取文本、内嵌图片和文件 URL，同一图片去重且参与哈希 | 待执行 | 未测 |

[OAuth 请求场景](../src/accounts/gemini_request.rs) · [Vertex 场景](../src/accounts/vertex/tests.rs) · [风控场景](../src/settings/risk_control/contracts.rs)

**0998 · 普通网关 / Gemini SDK 模型发现，待 Docker 验收。** 两个读取入口与上游固定版本的方法、路径已核对。Rust 格式检查、全工作区全特性全目标编译和默认服务编译通过。候选库脚本通过 Python 语法检查，18 个备用模型的名称和顺序已对照固定版源码。以下场景并入正式功能回归及迁移恢复。

| 子模块 | 场景与预期 | 实际结果 | 状态 |
| --- | --- | --- | --- |
| 分组与模型展示 | 自定义清单优先，隐藏转发源名；详情支持转发，复合分组拒绝转向其他平台的模型 | 待执行 | 未测 |
| 账号模型声明 | 全部声明时去重、排序并支持通配详情，未覆盖型号返回 404；任一账号未声明时进入上游查询；普通模式按组选号，简易模式按平台全局选号 | 待执行 | 未测 |
| AI Studio 目录 | 用模拟供应商覆盖 API Key 与 OAuth 选择、代理、刷新、无账号、权限范围不足、普通 403 及已知与未知型号 404 | 待执行 | 未测 |
| 目录元数据 | 过滤后保留分页令牌与任意可见元数据，移除失效的 ETag 和 Content-MD5；无变更时保留正文 | 待执行 | 未测 |
| 旧数据恢复 | 原非 Gemini 分组的个人 Key 访问两个普通入口均返回 Google 400，Antigravity 专用目录仍按原转发规则处理 | 待执行 | 未测 |

[候选库场景](../scripts/legacy_candidate_fixture.py) · 目录处理（旧路径 `src/personal_keys/gateway/gemini_models/studio.rs`）

**0997 · Antigravity 专用地址的 Gemini 模型发现，待 Docker 验收。** 固定提交的 20 个 Gemini 模型标识、顺序、展示名和日期已与本地目录数据逐项核对。Rust 格式、全特性全目标编译、默认服务编译和候选库脚本 Python 语法检查通过。以下场景合并到功能回归与候选库恢复。

| 模块 / 子模块 | 场景与预期 | 实际结果 | 状态 |
| --- | --- | --- | --- |
| 专用网关 / Gemini 模型列表 | 正常 Key 可读；按分组转发规则过滤。配置覆盖全部 Gemini 模型时返回空列表 | 待执行 | 未测 |
| 专用网关 / Gemini 模型详情 | 精确和最长通配转发返回目标名；合法未收录名称可读，不合法路径片段返回 400 | 待执行 | 未测 |
| 个人 Key / Google 鉴权 | 验证三种请求头和查询 key 的优先级；弃用参数、过期、余额不足和 IP 限制返回对应 Google 错误；简单模式保留身份与分组限制 | 待执行 | 未测 |
| 候选库 / 旧模型转发 | 导入后使用原分组查询列表和详情，读回映射，确认余额未扣减 | 待执行 | 未测 |

[候选库验收场景](../scripts/legacy_candidate_fixture.py) · [原有模型目录准入用例](../tests/auth_http/gateway_admission.rs)

**0995–0996 · 账号管理 / Anthropic 浏览器授权，Docker 待验收。** 使用合成授权码和模拟供应商，按原弹窗操作。复用已有 OpenAI 短期会话用例检查共用存储。 本轮已通过 Rust 格式检查、全工作区全特性全目标编译和默认服务编译，新增四项 POST 的路径及权限映射已对照固定版源码核对。

| 子模块 | 场景与预期 | 实际结果 | 状态 |
| --- | --- | --- | --- |
| 新建 OAuth / Setup Token | 区分两种授权范围；服务端 PKCE 与链接对应，按回执建号后列表可读 | 待执行 | 未测 |
| 重新授权 | 纯授权码及带 state 的授权码均可提交；使用选中代理，成功后更新原账号凭据 | 待执行 | 未测 |
| 权限与过期 | 受限 Key、非发起人、错误 state、过期及重启前的会话无法换取令牌，错误不回显凭据 | 待执行 | 未测 |
| 并发与失败 | 同一会话只允许一次在途兑换；失败可在有效期内重试，成功后重放失败；现有 OpenAI 兑换流程仍可用 | 待执行 | 未测 |

[页面发起与兑换](../frontend/src/composables/useAccountOAuth.ts) · 回执处理（旧路径 `src/accounts/anthropic_oauth.rs`） · [共用存储的已有用例](../src/accounts/openai_oauth/sessions.rs)

**0994 · Claude Code 版本自动同步，Docker 待验收。** 本轮场景并入设置页功能回归与迁移恢复。 Rust 格式检查、全工作区全特性全目标编译、默认服务编译和候选库样本 Python 语法检查均已通过。开关、实际调度和升级恢复待统一功能测试。

| 模块 / 子模块 | 场景和预期 | 实际结果 | 状态 |
| --- | --- | --- | --- |
| 系统设置 / 自动同步 | 开关缺省、关闭或已在一小时内同步时核对启动阶段请求数为零。启用且已到期时接收稳定版，刷新页面核对版本及手动覆盖值 | 待执行 | 未测 |
| 系统设置 / 发布信息与并发 | 最新发布无效时回退最近 30 条，忽略草稿和预发布，按版本号选择最大值。查询失败、遇到旧版或请求期间关闭开关时保留现值 | 待执行 | 未测 |
| 迁移 / 设置 | 从 0375 升级并从旧站重建候选库，读回显式关闭值及原同步时间；验证旧备份与密钥恢复 | 待执行 | 未测 |

[设置页](https://github.com/AsukaCC/EasySub2api/blob/895bbb145330b837e5bee817749dda7a13326dac/frontend/src/views/admin/SettingsView.vue) · [同步逻辑](https://github.com/AsukaCC/EasyApi/blob/171bb0b5bf23b28e8f85991cce2bef42f3a60e94/src/settings/claude_versions/sync.rs) · [候选库场景](../scripts/legacy_candidate_fixture.py)

**0992–0993 · OpenAI 邀请，功能场景待本地 Docker 验收。** 使用模拟上游和合成邮箱，记录上游收到的请求次数及快照读回值。计划验证以下三组场景。

| 模块与子模块 | 场景与预期 | 实际结果 | 状态 |
| --- | --- | --- | --- |
| 账号管理 / 邀请资格 | 消费者、工作区和影子账号选择对应活动；奖励容量未知时显示未知，受限身份隐藏文本和收件人 | 待执行 | 未测 |
| 账号管理 / 发送邀请 | 无容量、未确认、活动变化和影子账号均不发信；合法提交只发一次；断连或不明确回执不自动重发 | 待执行 | 未测 |
| 账号管理 / 邀请后刷新 | 成功后独立刷新；刷新超时可清除旧快照，缓存失败仍报告已发送；仅可发送的 Key 无法读取资格内容 | 待执行 | 未测 |

开发检查已通过 Rust 格式检查、全工作区全特性全目标编译和默认服务编译。本轮未执行功能测试，也未向上游发送邀请。

[原组件额度缓存用例](https://github.com/AsukaCC/EasySub2api/blob/895bbb145330b837e5bee817749dda7a13326dac/frontend/src/components/account/__tests__/OpenAIReferralCell.spec.ts) · [上游响应处理](../src/accounts/openai_quota/referrals/upstream.rs) · [缓存与权限](../src/accounts/openai_quota/referrals/mod.rs)

**0989–0991 · 管理账号的 Claude 重置额度，Docker 待验收。** 下表并入全量重构后的功能回归与迁移恢复，覆盖原组件中的查询、取消和确认。资格投影与回执恢复用例已写入源码。[原组件用例](https://github.com/AsukaCC/EasySub2api/blob/895bbb145330b837e5bee817749dda7a13326dac/frontend/src/components/account/__tests__/ClaudeResetCreditsCell.spec.ts) · 资格用例（旧路径 `src/accounts/claude_reset/credits.rs`） · 重复确认用例（旧路径 `src/accounts/claude_reset/redeem.rs`） · [候选库样本](../scripts/legacy_candidate_fixture.py)

开发检查已通过 Rust 格式检查、全工作区全特性全目标编译、默认服务编译，以及迁移演练脚本的 Python 语法检查。以下场景均待执行。

| 模块与子模块 | 场景及预期 | 实际结果 | 状态 |
| --- | --- | --- | --- |
| 账号管理／查询 | 用模拟提供方覆盖缺少权限范围、无额度、未生效、冷却、限流要求、非法响应与指定的下一项；核对原页面次数和确认按钮，验证账号代理、版本覆盖与脱敏 | 待 Docker 执行 | 未测 |
| 账号管理／确认兑换 | 取消后零写入；相同确认重试、同组织不同账号并发、发送后断线或重启均核对上游 POST 次数。对未知结果验证 24 小时限制，对明确不可用验证 15 分钟限制 | 待 Docker 执行 | 未测 |
| 迁移／恢复 | 用同一旧库生成两份候选库并对账，再从快照恢复。验证已完成回执可重放、源站已截断的回执继续阻止重发、组织未决状态和过期时间保留 | 待 Docker 执行 | 未测 |

**0987–0988 · 管理 MCP。** 已通过 `cargo fmt --all -- --check`、`cargo check --offline --locked --workspace --all-features --all-targets` 和 `cargo check --offline --locked --bin easyapi`。复用上一批 OAuth 用例，从换码续接至发现工具、读取本人资料、拒绝越权参数及撤销后拒绝访问。以下场景并入现有两项 Docker 验收。[合成用例](../tests/auth_http/mcp_oauth.rs) · [工具目录](../src/auth/mcp/transport/catalog.json)

| 模块与子模块 | 场景及预期 | 实际结果 | 状态 |
| --- | --- | --- | --- |
| MCP／协议及工具 | 使用原客户端初始化，检查 GET、DELETE、来源、批量请求、分页游标、大小限制和版本协商；按普通／管理员与只读／可写四组授权核对目录及实际操作、结果脱敏、写入幂等和审计 | 待 Docker 执行。当前固定目录一页返回，非空游标返回参数错误 | 未测 |
| 迁移／MCP 凭证恢复 | 合成已迁入凭证能读取本人资料；恢复后仍拒绝已撤销、错误资源及过期凭证 | 待 Docker 执行 | 未测 |

**0984–0986 · MCP 授权与迁移，Docker 待验收。** 以下场景合并进既定的功能回归和迁移恢复两项验收。固定上游以每条授权保留凭证消费记录，以检测重复使用。[HTTP 用例](../tests/auth_http/mcp_oauth.rs) · [候选库演练](../scripts/legacy_candidate_fixture.py)

开发检查已通过 `cargo fmt --all -- --check`、`cargo check --offline --locked --workspace --all-features --all-targets`、`cargo check --offline --locked --bin easyapi` 和候选库演练脚本的 Python 语法检查。Docker 尚未启动，以下场景均待执行。

| 模块与子模块 | 场景及预期 | 实际结果 | 状态 |
| --- | --- | --- | --- |
| MCP／注册与授权页 | 公开客户端注册，原页预览与拒绝、只读授权，非管理员申请管理员权限应被拒绝；管理员写授权验证 TOTP；核对 CORS、地址精确匹配、20 项有效授权上限 | 待 Docker 执行 | 未测 |
| MCP／令牌与撤销 | 用 PKCE 换码、刷新及撤销，核对失效用户和角色变化。并发重复兑换至多签发一次，提交重放后新旧令牌均失效 | 待 Docker 执行 | 未测 |
| 迁移／MCP 恢复 | 用原快照重建候选库，逐项核对签名验证、授权归属、摘要、过期及消费状态，恢复后确认已使用的授权码和刷新凭证仍然失效 | 待 Docker 执行 | 未测 |

**0979–0983 · 第三方登录与个人资料，Docker 待验收。** 下表并入已有功能回归及迁移恢复。钉钉服务端 API 的失败响应仅保留可识别的错误类别、数字错误码和固定提示，避免将包含凭据或个人信息的原始错误正文带到浏览器。无需企业邮箱时保留固定上游的合成邮箱待办，首次回跳的页面结果仍需实测。[模拟钉钉回调](../src/auth/dingtalk/tests.rs) · [原绑定卡](https://github.com/AsukaCC/EasySub2api/blob/895bbb145330b837e5bee817749dda7a13326dac/frontend/src/components/user/profile/ProfileIdentityBindingsSection.vue) · [主邮箱 API 客户端](../frontend/src/api/user.ts)

开发检查已通过 `cargo fmt --all -- --check`、`cargo check --offline --locked --workspace --all-features --all-targets` 和 `cargo check --offline --locked --bin easyapi`。钉钉模拟服务用例随全目标编译，尚待执行。调用钉钉 API 失败时向页面返回分类、可识别的数字错误码及固定说明，以免把服务方原始错误正文带入跳转地址。[模拟用例](../src/auth/dingtalk/tests.rs) · [提供方适配](../src/auth/dingtalk/provider.rs)

| 模块与子模块 | 场景及预期 | 实际结果 | 状态 |
| --- | --- | --- | --- |
| 登录／钉钉 | 模拟企业内外成员、错误 state、同邮箱用户、TOTP 和重复提交；只在证明身份后登录或绑定，原待办只能成功消费一次 | 待 Docker 执行 | 未测 |
| 企业资料／同步 | 配置姓名、邮箱与部门，核对首次用户名和去除根企业后的部门路径；解绑或新任务覆盖旧任务后检查属性 | 待 Docker 执行 | 未测 |
| 个人资料／微信 | 切换网页、公众号、仅移动应用、旧模式，核对绑定按钮；多身份核对主身份和头像 | 待 Docker 执行 | 未测 |
| 个人资料／主邮箱 | 从原表单发码、首次绑定及换绑；核对本人别名、他人占用、验证码、原密码、首次权益、旧会话失效及重新登录 | 待 Docker 执行 | 未测 |
| 迁移／恢复 | 用旧身份候选库及匹配密钥恢复，核对绑定数、属性、待办和恢复点后变更 | 待 Docker 执行 | 未测 |

**0978 · 钉钉历史身份与资料页，Docker 待验收。** 开发检查已通过 Rust 格式、全工作区全特性全目标编译、默认服务编译和候选库演练脚本的 Python 语法检查。以下场景并入功能回归与迁移恢复两项验收。[HTTP 用例](../tests/auth_http/dingtalk.rs) · [候选库与恢复演练](../scripts/legacy_candidate_fixture.py)

| 模块与子模块 | 场景及预期 | 实际结果 | 状态 |
| --- | --- | --- | --- |
| 旧用户迁入／钉钉身份 | 同主体不同提供方键、主体大小写差异及归档用户分别保留，重建与恢复后逐人核对。相同来源 ID 改属其他用户时预检报告冲突 | 待 Docker 执行 | 未测 |
| 个人资料／钉钉绑定卡 | 两条身份显示绑定数 2，主要账号按验证时间选出，三个兼容字段返回相同摘要。显式关闭时未绑定账号隐藏入口 | 待 Docker 执行 | 未测 |
| 个人资料／钉钉解绑 | 保护最后一种登录方式。有其他登录方式时删除本人的绑定和索引、撤销会话，保留其他用户的绑定 | 待 Docker 执行 | 未测 |

**0976–0977 · 钉钉管理、导入和授权发起，Docker 待验收。** 已通过 Rust 格式检查、全工作区全特性全目标编译检查、默认服务编译检查和候选库演练脚本的 Python 语法检查。以下场景纳入完整后端交付后的两项 Docker 验收。[原表单与授权 HTTP 用例](../tests/auth_http/dingtalk.rs) · [旧配置对账用例](../src/settings/dingtalk.rs) · [候选库演练](../scripts/legacy_candidate_fixture.py)

| 模块与子模块 | 场景及预期 | 实际结果 | 状态 |
| --- | --- | --- | --- |
| 系统设置／钉钉 | 保存内部企业策略，补建部门属性；切换策略后再切回，绕过注册及同步开关保持关闭，密钥留空继续有效 | 待 Docker 执行 | 未测 |
| 登录／钉钉 | 关闭时返回错误页；启用时 GET 跳转、POST 返回同类授权地址，state 与浏览器匹配。校验验证码和 POST 限流 | 待 Docker 执行 | 未测 |
| 个人资料／发起绑定 | 有效会话取得绑定证明，失效或缺少绑定凭据时拒绝 | 待 Docker 执行 | 未测 |
| 迁移／旧钉钉设置 | 核对空值和缺失项，同值重跑成功，冲突回滚，恢复后读取原配置和属性 | 待 Docker 执行 | 未测 |

**0973–0975 · OIDC 回调及注册绑定，Docker 待验收。** 本轮已通过 Rust 格式检查、全特性全目标编译检查及默认服务编译检查。 下列场景并入原功能验收。[签名提供方与同邮箱绑定用例](../tests/auth_http/oidc.rs) · [回调实现](../src/auth/oidc/callback.rs)

| 模块与场景 | 预期 | 实际与状态 |
| --- | --- | --- |
| 回调授权码与 ID Token | 校验 state、浏览器、PKCE、nonce、签发方、受众、azp、签名、公钥与时间边界；无效输入进入原页面错误分支 | 未测 |
| 已绑定用户登录与 TOTP | 仅当前有效归属可登录；启用二次认证时完成验证后才签发令牌 | 未测 |
| 同邮箱账号选择与密码绑定 | 选择页返回候选邮箱；不能凭邮箱领令牌；拒绝错误提供方和重放，正确凭据完成绑定 | 未测 |
| 首次授权、建号及旧邀请码 | 满足策略的验证邮箱可直接建号；强制补邮箱或要求邀请码时进入相应流程。余额权益及身份原子写入 | 未测 |
| 个人资料绑定与迁移恢复 | 当前用户的绑定证明与浏览器、state 及有效登录会话匹配；旧候选库缺少归属依据时拒绝登录 | 未测 |

**0971–0972 · 旧 OIDC 身份与个人资料解绑，Docker 待验收。** 开发检查已通过 Rust 格式检查、全工作区全特性及全目标编译检查，以及默认服务编译检查。以下场景留到后端完成后执行。 复用迁移恢复演练和个人资料 HTTP 场景。[候选库及恢复检查](../scripts/legacy_candidate_fixture.py) · [解绑场景](../tests/auth_http/oidc.rs)

| 模块与操作 | 预期结果 | 实际结果与状态 |
| --- | --- | --- |
| 旧身份迁入、重建候选库并恢复 | 身份 ID、用户、签发方及总数对应原快照；恢复后绑定卡显示同一主要身份 | 未测 |
| 已登录用户解绑最后一种登录方式 | 返回 409 和 IDENTITY_UNBIND_LAST_METHOD，原会话仍可读资料 | 未测 |
| 有其他登录方式时解绑；未绑定时重复操作 | 真实删除后旧会话失效；使用有效会话解绑空集合可继续登录，其他用户不受影响 | 未测 |

**0969–0970 · OIDC 配置与授权发起，Docker 待验收。** 开发阶段只做格式与编译检查。[HTTP 场景](../tests/auth_http/oidc.rs) · [导入与冲突场景](../src/settings/oidc.rs)

| 场景 | 预期 | 实际结果与状态 |
| --- | --- | --- |
| 管理员保存、修改名称、留空密钥；普通用户尝试修改 | 密钥保留且只显示配置状态；公开名称同步，普通用户被拒绝 | 未测 |
| 读入旧设置并重跑，变更来源密钥或增加字段 | 相同来源重跑保持一致，缺失与显式关闭分别保留，冲突中止 | 未测 |
| 登录 GET、POST 以及绑定 GET | 保留提供方地址的额外参数，state、nonce 和 PKCE 与浏览器会话对应，绑定要求当前用户凭据 | 未测 |
| 指定端点、自动发现、禁用提供方 | 优先使用已配置端点，发现失败返回配置错误；禁用时拒绝发起 | 未测 |

**0968 · 微信旧邀请码，Docker 待验收。** 从原回调页提交，或在合成旧会话中重放同一接口。开发阶段只做格式与编译检查。[HTTP 场景](../src/auth/wechat_oauth/pending.rs) · [入口及权限](../src/auth/wechat_oauth/pending/complete.rs)

| 场景 | 预期 | 实际结果与状态 |
| --- | --- | --- |
| 当前选择页重复提交邀请码 | 返回选择步骤，保留浏览器会话，用户和绑定数量不变 | 未测 |
| 旧版无步骤会话，邮箱验证已开启 | 持久化补邮箱步骤，关闭开关后刷新仍继续选择 | 未测 |
| 旧版无步骤会话，可直接注册 | 原用户名、注册权益和微信渠道归属正确；成功后重复提交提示会话已用 | 未测 |
| 缺邀请码、浏览器错误、已指定绑定对象、身份归属冲突 | 返回相应错误，保留原身份与权益 | 未测 |

**0965–0967 · OAuth 发码、创建与绑定，Docker 待验收。** 下列场景合并到认证模块的功能回归。本阶段只做格式与编译检查。[HTTP 场景](../tests/auth_http/pending_account.rs) · [微信场景](../src/auth/wechat_oauth/pending.rs)

| 模块与场景 | 预期 | 实际结果与状态 |
| --- | --- | --- |
| 新邮箱发码、重发及邮件服务失败 | 成功后显示 60 秒倒计时，冷却期限制重复发送，投递失败可见 | 未测 |
| 账号选择、浏览器与提供方 | 已有邮箱返回选择页，错误浏览器或提供方遭拒，刷新保持选择状态 | 未测 |
| 创建账号及写入失败后重试 | 验证码错误计次，写入失败时用户、身份、验证码和会话一并回滚，成功只能消费一次 | 未测 |
| 绑定已有账号及二次认证 | 验证目标用户的密码；启用 TOTP 时在验证通过后才绑定并登录，重复提交不重复发放权益 | 未测 |

**0964 · 微信授权回调与会话交换，Docker 待验收。**

| 模块与场景 | 预期 | 实际结果与状态 |
| --- | --- | --- |
| 回调被拒绝、参数缺失、state 不符或缺浏览器 Cookie | 回到原前端页面，可区分错误；已进入校验的请求清理短期 Cookie | 未测 |
| 微信双渠道、旧 OpenID 和渠道匹配 | 双渠道缺 UnionID 拒绝；原用户保持 ID，修复后两种标识指向同一用户 | 未测 |
| 登录与账号选择 | 新身份可重复显示选择页；已绑定用户只兑换一次，异浏览器无法兑换，已启用 TOTP 的用户先验证 | 未测 |
| 当前用户绑定及归属冲突 | 验证绑定会话、按选择采用资料；其他用户已占用或待恢复的身份应报冲突 | 未测 |

[回调错误场景](../tests/auth_http/wechat_oauth.rs) · [选择页与单次兑换场景](../src/auth/wechat_oauth/pending.rs)

开发检查已通过 Rust 格式检查、工作区全目标全特性离线编译和默认服务离线编译。以上场景均待 Docker 功能验收。

**0963 · 旧用户迁移 → 微信身份与渠道，Docker 待验收。** 复用既有迁移演练的合成微信记录。[迁移场景](../scripts/legacy_candidate_fixture.py) · [归属冲突场景](../scripts/smoke-legacy-users.py)

| 场景 | 预期 | 实际结果与状态 |
| --- | --- | --- |
| 生成候选库后对账，再次生成 | 两次生成均保留源端身份 ID、用户 ID、渠道 ID 和父身份 ID，身份和渠道条数分别匹配 | 未测 |
| 暂存后只改变来源渠道 App ID | 即使行数和 ID 相同，候选库预检也报告冲突；恢复原值后可继续 | 未测 |
| 新旧微信提供方键指向不同用户 | 对主体及渠道归属分别报告冲突，中止导入 | 未测 |

本轮开发检查已通过 Rust 格式检查、全目标全特性编译、默认服务编译和迁移演练脚本的 Python 语法检查。

待全量重构结束，在本地 Docker 的迁移恢复验收中执行，与微信登录回调场景关联。

**0962 · 微信登录与个人资料绑定 → 发起授权，Docker 待验收。** [HTTP 验收用例](../tests/auth_http/wechat_oauth.rs)使用合成配置，在本地检查服务返回的地址和 Cookie，不提交微信授权码。

| 场景 | 预期 | 实际结果与状态 |
| --- | --- | --- |
| 桌面扫码、微信内授权、显式指定渠道 | GET 跳转或 POST 返回授权地址，渠道、scope、回调地址和浏览器 state 一致 | 未测 |
| 绑定起点传入登录意图；缺失、无效或有效的会话凭证 | 缺失或无效时 401；有效时固定绑定意图、设置短期证明并清除中转令牌 | 未测 |
| 后台模式、渠道关闭、非法模式、连续请求 | 后台模式 403；关闭 404；非法模式 400；同 IP 第 21 次 POST 返回 429，GET 可继续访问 | 未测 |

开发检查已通过：`cargo fmt --all -- --check`、`cargo check --offline --locked --workspace --all-targets --all-features` 和默认特性的 `cargo check --offline --locked --bin easyapi`。待全量后端完成，在 Docker 中连同回调及身份归属一起验证。

**0960–0961 · 系统更新 → 安装与回退，本地 Docker 待验收。** 本轮功能测试执行 0 次。

| 场景 | 预期 | 实际结果与状态 |
| --- | --- | --- |
| 发布构建升级、指定较旧版本回退 | 选择当前平台发布包，校验成功后安装，原页面出现重启按钮；重启后版本与所选一致 | 未测 |
| 无新版、版本不在可回退列表、包损坏 | 分别返回已是最新版、400、安装失败；现有程序继续可用 | 未测 |
| 不带版本的本地回退与同键重放 | 使用上次保存的程序文件，重试返回相同操作编号且不重复消耗备份，更改版本返回 409 | 未测 |
| 旧回执、并发与断连 | 已迁入回执按原请求重放；冲突或退避返回 409，下载中断开客户端后服务继续处理 | 未测 |
| 切换时进程中断、容器重建、备份与还原 | 已提交的切换可继续，原镜像重建保留程序；快照可与匹配版本及独立密钥恢复 | 未测 |

开发检查通过 `cargo fmt --all -- --check`、离线锁定依赖的全工作区全目标全特性编译检查、默认服务编译检查，以及 Compose YAML、启动脚本和迁移场景脚本语法检查。实际发布包、服务重启和恢复仍待 Docker 验收。

[本地回退、重放与中断用例](../tests/auth_http/system_restart.rs) · [包校验与解包用例](../src/settings/system_updates/package.rs) · [旧回执 Docker 场景](../scripts/legacy_candidate_fixture.py)

**0959 · 系统更新 → 升级与回退回执迁入。** 本轮执行功能测试 0 次。Rust 格式、全工作区全目标全特性及默认服务的离线编译检查通过，Python 场景脚本通过语法检查。Docker 迁移恢复验收将复用候选库场景，写入八条合成旧记录，核对五条升级、两条回退入库，一条过期记录被排除。检查四条有效确认受密钥保护，一条截断确认保留成功状态与原键，处理中与可重试失败记录保留锁期限；重建与恢复后复查。以上实际结果均为未测。待升级与回退 HTTP 接入后再验证同键重试及冲突。[合成数据与断言](../scripts/legacy_candidate_fixture.py)

**0958 · 系统更新 → 重启服务，待 Docker 功能验收。** 本轮功能测试执行 0 次。Docker 验收共 2 项，完成 0，剩余 2，完成率 0.0%。

| 场景 | 预期 | 实际结果与状态 |
| --- | --- | --- |
| 普通用户、只读系统 Key 请求重启 | 403，重启代数不变 | 未测 |
| 同一管理员并发提交相同幂等键 | 两次均返回同一操作编号，只有一次带重放头，代数只增加一次 | 未测 |
| 系统操作占用，随后重试 | 首次 409 带持有者与等待时间，同键退避到期且锁释放后可成功 | 未测 |
| 旧回执与来源清单 | 缺清单返回 503，同源成功回执可重放且代数不变 | 未测 |
| 原页面安装成功后重启 | 收到成功响应，服务排空，进程重新启动后可用，回执保留 | 未测 |

开发阶段已通过 `cargo fmt --all -- --check`、全工作区全目标与全特性离线编译检查，以及默认配置的服务二进制离线编译检查。前四项已有[HTTP 场景](../tests/auth_http/system_restart.rs)。页面场景待升级与回退写操作接入后，在同一 Docker 环境验收。

**0957 · 系统更新页，待 Docker 功能验收。** 本轮功能测试执行 0 次。验收时复用原页面，按下表记录预期、实际与复现依据。

开发检查已通过 `cargo fmt --all -- --check`、`cargo check --offline --locked --workspace --all-targets --all-features` 和 `cargo check --offline --locked --bin easyapi`。本轮未启动 Docker，未访问 GitHub 发布 API。

| 模块与场景 | 预期 | 实际结果 | 状态 |
| --- | --- | --- | --- |
| 检查更新与权限 | 管理员和具有 `system.read` 的管理 Key 可读取版本；普通用户被拒。普通刷新命中有效缓存，强制刷新读取新发布，网络失败显示警告 | 已编写管理路由的缓存与权限用例；页面及联网分支待 Docker 验证 | 未测 |
| 回退候选 | 排除当前及较新版本、草稿、预发布和重复项；剩余版本从高到低最多三项。获取失败返回 500 | 已编写乱序及去重用例；页面及失败分支待 Docker 验证 | 未测 |

[管理权限与缓存场景](../tests/auth_http/scoped_keys.rs) · [回退候选场景](../src/settings/system_updates.rs)

**0954–0956 · Codex 与 Vertex 模型指纹。** 本轮功能测试执行 0 次。待全部后端实现后，使用同一个账号管理弹窗验收以下场景。

开发检查已通过 `cargo fmt --all -- --check`、`cargo check --offline --locked --workspace --all-targets --all-features` 和默认配置的 `cargo check --offline --locked --bin easyapi`。本轮未启动 Docker 或调用供应商。

| 模块与场景 | 预期 | 实际结果 | 状态 |
| --- | --- | --- | --- |
| Codex 独立采样、限流与中途取消 | 验证父子账号代理与凭据归属、映射模型和 429 套餐更新。中途取消保留已收到的用量，重复上报缓存不重复扣减 | 已编写流计量与取消用例，待 Docker 执行 | 未测 |
| Vertex 旧单会话与独立采样 | 旧会话持续使用相同 metadata，独立会话各自生成；扣费分别核对输入、缓存和输出。403 后账号显示通用错误并停止调度 | 已编写请求及流解析用例，页面、权限和结算待 Docker 执行 | 未测 |

[流计量用例](../src/accounts/fingerprint/jobs/wire/stream.rs) · [管理入口用例](../tests/auth_http/account_fingerprint.rs)

**0951–0953 · Bedrock 指纹，待本地 Docker 验收。** 本轮功能测试执行 0 次，未请求 AWS。后端完成后的场景如下。

开发检查已通过 `cargo fmt --all -- --check`、`cargo check --offline --locked --workspace --all-targets --all-features` 和默认配置的 `cargo check --offline --locked --bin easyapi`。

| 模块与场景 | 预期 | 实际结果 | 状态 |
| --- | --- | --- | --- |
| 账号管理 / Bedrock 指纹 | 原生协议按账号区域和所选模型发送独立挑战。签名或 Bearer 使用原凭据，三份有效样本生成评分 | 已复用连接测试签名用例，成功采样待 Docker 验证 | 未测 |
| 用量 / 签名失败 | 缺少签名密钥时六次尝试均无有效样本；本地回执保留区域模型、请求类型和实际用量 | 已编写从管理 HTTP 入口触发的无网络用例 | 未测 |
| 导入 / 单会话任务 | 缺少计费 Key 的历史单会话任务显示计费失败；有有效 Key 的 Bedrock 历史任务逐轮携带已有对话 | 已扩展队列恢复样本，等待 Docker | 未测 |

[管理入口用例](../tests/auth_http/account_fingerprint.rs) · [队列恢复用例](../src/accounts/fingerprint/jobs/queue.rs)

**0948–0950 · 模型指纹待验收。** 本轮开发期功能测试执行 0 次。本地 Docker 验收 0/2。现有管理 HTTP 入口新增了一条使用本地模拟供应商的用例。下表为全量重构后的执行计划。[验收用例](../tests/auth_http/account_fingerprint.rs)

已通过格式检查、离线锁定依赖的工作区全目标全特性编译检查，以及默认配置的 easyapi 服务编译检查。新用例已通过类型检查，尚待执行。

| 模块与场景 | 预期 | 实际结果 | 状态 |
| --- | --- | --- | --- |
| 账号管理 / 独立采样 | Chat 返回格式拒绝后通过 Messages 取得三份有效样本，历史显示四次尝试和评分 | 已编写入口用例，等待 Docker | 未测 |
| 用量与钱包 / 错误及成功响应 | 四份回执均归入所选账号、Key 和分组，包含错误响应报告的用量、缓存读数、实际端点，余额按冻结价格扣除 | 已编写回执及余额断言，等待 Docker | 未测 |
| 队列与计费恢复 / 取消及中断 | 旧任务不能覆盖取消状态；已计量回执可重启结算，发送中断可定位待对账请求，租期后释放占用 | 等待 Docker 中断和恢复演练 | 未测 |

**0945–0947 · Messages 搜索模拟，待 Docker 联测。** 本轮未启动 Docker，功能测试执行 0 次。以下为验收计划。

开发检查已通过：`cargo fmt --all -- --check`、`cargo check --offline --locked --workspace --all-targets --all-features` 及默认配置的 `cargo check --offline --locked --bin easyapi`。下表场景均待执行。

| 模块与场景 | 预期 | 实际结果 | 状态 |
| --- | --- | --- | --- |
| 渠道和账号设置 | Anthropic 绑定渠道可以启用；账号覆盖优先，旧布尔 false 跟随渠道；关闭全局时继续原网关流程 | 已更新渠道接口用例 | 未测 |
| Messages 请求和响应 | 单一搜索工具拦截，多工具和计数请求继续原流程；JSON 与 SSE 输出一致的结果块、关联 ID 及按 UTF-8 字节计算的展示用量 | 已编写工具和线协议用例 | 未测 |
| 供应商额度与代理 | 最后一个名额只预留一次，失败或取消释放；重置后旧请求不能增加新窗口计数；订阅按月末日期截断并保留缓冲日；供应商代理失败可切供应商，账号代理失败换账号 | 已编写并发、重置和月底窗口用例，代理切换待联测 | 未测 |
| 钱包与订阅 | 零模型 Token，按次定价照常结算；回执与供应商额度同时记账，重复请求和计量后重启不重复扣费 | 待 Docker 核对回执、供应商计数及余额或订阅流水 | 未测 |

[响应与工具用例](https://github.com/AsukaCC/EasyApi/blob/171bb0b5bf23b28e8f85991cce2bef42f3a60e94/src/personal_keys/gateway/messages/web_search.rs) · [额度用例](https://github.com/AsukaCC/EasyApi/blob/171bb0b5bf23b28e8f85991cce2bef42f3a60e94/src/settings/web_search/runtime.rs) · [渠道用例](../tests/auth_http/channels.rs)

**0942–0944 · 网页搜索模拟管理，Docker 待测。**

| 模块与子模块 | 场景与预期 | 实际结果 | 状态 |
| --- | --- | --- | --- |
| 设置读取与保存 | 普通用户被拒绝；管理员可保存两个供应商、调整顺序、保留既有密钥；重复类型和缺密钥时原配置保留 | 已准备 HTTP 用例 | 未测 |
| 搜索测试与重置 | 用本地模拟服务核对 Brave 请求头与 Tavily 请求体、结果字段；过期供应商跳过，测试不扣额度，重置只清除指定类型 | 已准备两种请求的模拟服务和管理接口用例 | 未测 |
| 迁移与恢复 | 停用的功能保留原开关，密钥加密保存；旧代理在匹配后显示本地 ID，无绑定时跳过；重跑时报告冲突；恢复后再读回设置 | 已准备候选库及 HTTP 样本 | 未测 |

开发检查已通过：`cargo fmt --all -- --check`、`cargo check --offline --locked --workspace --all-targets --all-features` 和默认配置的 `cargo check --offline --locked --bin easyapi`。迁入样本脚本已通过 Python 语法检查。本轮功能测试执行 0 次。Messages 网关搜索流程仍待接入。[HTTP 与迁入用例](../tests/auth_http/web_search.rs) · [供应商请求用例](https://github.com/AsukaCC/EasyApi/blob/171bb0b5bf23b28e8f85991cce2bef42f3a60e94/src/settings/web_search/provider.rs) · [Docker 迁入恢复样本](../scripts/legacy_candidate_fixture.py)

**0939–0941 · 管理员跨来源用量与清理，Docker 待测。**

| 模块与子模块 | 场景与预期 | 实际结果 | 状态 |
| --- | --- | --- | --- |
| 管理员用量与排行 | 同一绑定的本地 ID 和原 ID 均能翻页查看两笔用量，金额合计 0.0000000101，用户排行与模型下钻各显示该用户两次请求 | 已编写合成用例，待运行 | 未测 |
| 账号额度与利润 | 切换前后同一周窗口按账号绑定合并，合成额度样本费用为 4.2469135782；利润按日合并后取整 | 已更新额度样本，待核对实际响应和日汇总 | 未测 |
| 清理与看板 | 同批清理绑定账号的两条明细，保留另一原账号的同号记录和本地结算回执；按站点时区核对小时、日与分组汇总 | 已编写清理用例，后台执行与恢复待核验 | 未测 |

已通过 Rust 格式检查、全工作区全目标全特性离线编译和默认服务离线编译。本轮功能测试执行 0 次。全量完成后在本地 Docker 通过原页面和 API 执行上述场景，并在迁移恢复后重复核对。[混合用量用例](../tests/auth_http/mixed_history.rs) · [周额度用例](../tests/auth_http/dashboard_quotas.rs)

**0936–0938 · 迁入后消费及跨来源用量，Docker 待测。**

| 模块与子模块 | 场景与预期 | 实际结果 | 状态 |
| --- | --- | --- | --- |
| 网关与钱包 | 同源快照用原 Key 走已绑定账号消费；来源不符在上送前拒绝，余额不足沿用额度错误，重试不重复扣款 | 已扩充代理计数、收费和迁入样本；原 Key 从 PG 到 Docker 的完整链路待执行 | 未测 |
| 个人用量与 Key 页 | 同时刻的旧、新回执按模型和 ID 跨页排序；他人详情返回 403，已清理明细返回 404；卡片、每日及批量按原精度累计 | 已编写双来源用例 | 未测 |
| 管理员钱包与账号用量 | 核对余额历史、点数变动、账号窗口与 Key 趋势，确认切换前后的归属与总额；重跑及恢复后复核 | 已接入查询，待采集 Docker 输出 | 未测 |

本轮通过 Rust 格式检查、默认服务离线编译和全工作区全目标全特性离线编译。两个 Python 样本通过语法检查，新文档链接已核对。本轮 Docker 功能测试执行 0 次。

[代理计数与结算用例](../tests/auth_http/messages.rs) · [新旧用量用例](../tests/auth_http/mixed_history.rs) · [钱包重试用例](../tests/wallet_debit.rs) · [PG 迁入样本](../scripts/legacy_candidate_fixture.py)

**0933–0935 · 计费防重、候选库对账及账务归档，Docker 待测。**

| 模块与子模块 | 场景与预期 | 实际结果 | 状态 |
| --- | --- | --- | --- |
| 旧库迁入 / 热表与归档表 | 同 Key、同请求号的两行指纹一致时保留两份时间；不同 Key 各自计数。改变任一指纹应中止构建。两次生成的候选库均可独立对账。 | 合成 PostgreSQL 样本与 SQLite 比对已编写 | 未测 |
| 网关结算 / 冲突与并发恢复 | 冷归档命中时回滚该笔余额、流水和回执状态，其他待结算记录继续处理。并发恢复后每笔成功扣款恰有一个防重键。 | 已扩充旧版本升级与并发恢复用例 | 未测 |
| 看板维护 / 归档截止时间 | 补录旧回执后执行归档，早于截止点的身份仍可查询，等于截止点的身份仍在热表。 | 已扩充游标恢复和截止点用例 | 未测 |

本轮 Rust 格式、默认服务离线编译、全工作区全目标全特性离线编译及 Python 迁入样本语法检查通过。固定上游 98 个视图与 247 个组件静态核对齐全。本轮 Docker 功能执行次数为 0，整套后端完成后按上述场景登记实际结果。[迁入样本](../scripts/legacy_candidate_fixture.py) · [并发恢复](../tests/session_upgrade.rs) · [保留期](../tests/auth_http/usage_cleanup.rs)

**0931–0932 · Docker 待测计划。**

| 模块与子模块 | 场景与预期 | 实际结果 | 状态 |
| --- | --- | --- | --- |
| 用量清理 / 切换后重试 | 迁入已失败任务及其首次成功创建回执。重复提交原请求返回原 pending 快照，任务总数不增加。更改模型返回 409。 | 已准备迁入及 HTTP 样本 | 未测 |
| 用量清理 / 处理与退避 | 重试处理中的请求或仍处于退避期的失败请求，分别返回原冲突原因；过了退避再重试只创建一次。 | 已准备处理、退避及过期接管的迁入样本 | 未测 |
| 看板 / 到期明细 | 从持久游标继续处理截止点前的明细，包含在游标前晚到的数据；截止点本身保留，已发布日累计和钱包结算凭据保持可读。 | 已准备 Rust 契约用例 | 未测 |

旧库迁入对账场景在容器内关闭定时聚合，避免固定日期的样本在前后比对之间到期；到期清理场景独立启用聚合。本轮开发检查已通过 Rust 格式核对、默认服务离线编译、全特性全目标工作区离线编译及 Python 样本语法检查。固定版 98 个视图与 247 个组件静态检查均存在。本轮 Docker 执行次数为 0。[迁入样本](../scripts/legacy_candidate_fixture.py) · [保留期用例](../tests/auth_http/usage_cleanup.rs)

**0928–0930 · 用量清理与报表更新，Docker 待验收。**

| 模块 / 子模块 | 计划与预期 | 实际结果 | 状态 |
| --- | --- | --- | --- |
| 用量记录 / 创建、取消、续跑 | 原页按日期、账号、用户及模型组合筛选。核对请求类型优先级、超限和非法筛选、普通用户与受限 Key 权限。重放相同请求返回初始任务，同键不同载荷返回冲突；中断和取消后核对已清理数。 | 待 Docker 执行 | 未测 |
| 用量与钱包 / 清理后读回 | 同时保留一个匹配和一个不匹配请求。核对明细、消费等级统计和历史钱包流水，重复原调用不重复计费。迁入样本另核对原账号绑定以及旧语音、视频防重。 | 待 Docker 执行 | 未测 |
| 经营报表与分组 / 重算 | 清空整小时，另一小时保留一笔。核对小时及日消费、活跃人数、分组跨日统计和定时聚合水位；重启后续算。 | 待 Docker 执行 | 未测 |

本轮通过 Rust 格式检查、默认服务离线编译和全工作区全特性全目标离线编译。原 98 个视图及 247 个组件静态核对齐全。新增 HTTP 契约场景随全量 Docker 验收执行。[清理用例](../tests/auth_http/usage_cleanup.rs) · [看板重算](../src/usage_history/admin/aggregation/recompute.rs)

**0926–0927 · 用量清理历史与取消，Docker 待验收。**

| 模块 / 子模块 | 计划与预期 | 实际结果 | 状态 |
| --- | --- | --- | --- |
| 用量记录 / 清理任务 | 用普通用户、受限 Key 和完整管理员检查列表及取消权限；核对分页顺序、筛选回显和关闭开关后的只读操作。重复取消，核对首次取消审计、累计行数及终态冲突。 | 待 Docker 执行 | 未测 |
| 平台迁入 / 旧清理任务 | 迁入含筛选和历史错误的任务，核对 ID、纳秒级筛选截止时间和数据库密文；重跑、恢复并核对来源。 | 待 Docker 执行 | 未测 |

本轮 Rust 格式检查、默认服务编译和全特性全目标离线编译通过。原 98 个视图和 247 个组件静态核对齐全，迁入样本通过 Python 语法检查。创建、分批清理和汇总重算接入后再合并验收。[HTTP 契约用例](../tests/auth_http/usage_cleanup.rs) · [迁入样本](../scripts/legacy_candidate_fixture.py)

**0923–0925 · 本地 Docker 待验收，管理看板回填及旧数据。**

| 模块 / 子模块 | 计划与预期 | 实际结果 | 状态 |
| --- | --- | --- | --- |
| 经营报表 / 回填和定时执行 | 用普通用户、只读管理 Key 和管理员提交请求；核对默认关闭、起止时间错误、跨度超限、接受有效区间。按角色核对小时／日总数、定点费用、去重人数、跨日分桶和水位。中断后重启并重复提交，核对同一笔明细只统计一次。 | 待 Docker 执行 | 未测 |
| 平台迁入 / 历史汇总与备份目录 | 迁入一笔已无原始流水的日汇总和两名历史活跃用户，按角色核对笔数和十位小数费用；核对备份记录计数和内容。重跑并恢复升级前快照。 | 待 Docker 执行 | 未测 |

本轮通过 Rust 格式检查、默认服务及全特性全目标离线编译。静态核对原 98 个视图、247 个组件均在，迁入样本 Python 语法通过检查。上述功能场景均待 Docker 执行。[看板用例](../tests/auth_http/dashboard_users.rs) · [迁入样本](../scripts/legacy_candidate_fixture.py)

**0920–0922 · Docker 待验收。**

| 模块与子模块 | 场景与预期 | 实际结果 | 状态 |
| --- | --- | --- | --- |
| 管理看板 / Key 趋势及批量用量 | 按时区跨年查询 ISO 周，核对角色、已删除 Key、未知 ID、重复 ID 和费用窗口。普通用户只能在个人入口读取本人可见 Key。撤销看板权限后重读已缓存的请求应被拒绝。 | 待 Docker 执行 | 未测 |
| 账号管理 / 网关计费倍率 | 分别通过两条路径读取活动折扣及用完折扣额度后的倍率，核对兼容响应头。查询前后对账余额、Key 最近使用时间与个人折扣额度。简易模式应返回 404。 | 待 Docker 执行 | 未测 |

开发检查已通过 Rust 格式检查、默认服务及全工作区全目标全特性离线编译。静态核对上游 98 个视图和 247 个组件，缺失为 0。本轮用例执行留待 Docker。[看板用例](../tests/auth_http/dashboard_users.rs) · [网关用例](../tests/auth_http/gateway_admission.rs)

**0917–0919 · Docker 待验收，返利配置、订单及划转。**

| 模块 | 计划与预期 | 实际结果 | 状态 |
| --- | --- | --- | --- |
| 管理员订单返利 | 迁入归档和普通订单，核对邀请双方收款、已冲正及预留额；按八位应付、两位实付和净额排序分页。普通用户应被拒绝。 | 待 Docker 执行 | 未测 |
| 设置页专属用户 | 搜索、编辑、批量清除和重置。核对比例精度、邀请码冲突和两字段各自的提交顺序；批量中途失败应整体回滚。 | 待 Docker 执行 | 未测 |
| 用户返利划转 | 同时提交两次、注入账本写入失败、重启后重试；核对领取一次、冲正预留、余额和永久赠送批次，以及管理员划转快照。 | 待 Docker 执行 | 未测 |

[合并契约用例](../tests/auth_http/affiliate_code.rs) · [迁入历史与回退](migration-report.md)

0917–0919 实际开发检查通过 Rust 格式检查、全特性全目标及默认服务离线编译。七个新增方法与路径已对照固定上游清单，静态核对原 98 个视图、247 个组件均在。上述用例已编译，Docker 功能测试与迁移恢复均待执行。

**0916 · Docker 待验收，邀请记录。** 将同一受邀人产生的两笔返利分别发给邀请人和受邀人，按邀请码搜索并按累计返利降序分页。预期显示一行，累计为两笔应计毛额之和；点击用户后查看可用额度与去重人数。实际结果待 Docker 执行，状态为未测。[合并契约用例](../tests/auth_http/affiliate_code.rs)

0915–0916 开发检查通过 Rust 格式核对、默认服务离线编译、全特性全目标离线编译。新增三个 GET 与固定上游清单和管理员权限映射相符；原 98 个视图和 247 个组件在静态核对中均存在。契约用例已编译，功能执行留待本地 Docker。

**0915 · Docker 待验收，返利划转与用户概览。** 计划以普通用户和管理员打开原划转页，按用户名、当地日期和高精度金额筛选排序，检查完整快照和缺失快照的呈现；连续打开用户概览，核对已返利人数、成熟冻结额和待冲正额，确认查询后余额及冻结时间一致。实际结果待 Docker 运行，状态为未测。[合并契约用例](../tests/auth_http/affiliate_code.rs)

**0914 · 数据管理代理的 Docker 验收安排。** 用普通用户和管理员访问健康查询；管理员预期得到原停用原因与 socket 路径。16 个非健康方法分别提交有效请求，预期 503 及相同 metadata。再核对无效来源、错误备份类型和二次验证优先级。实际结果待 Docker 执行，状态为未测。[契约用例](../tests/auth_http/data_management.rs)

0914 的格式检查、全特性全目标与默认服务离线编译均通过。新增 18 组方法与路径已按固定上游源码核对，静态清点 98 个页面和 247 个组件均在。正式功能用例留待 Docker 执行。

**0911–0913 · 备份恢复的 Docker 验收补充**

| 模块与子模块 | 场景和预期 | 实际 | 状态 |
| --- | --- | --- | --- |
| 备份管理 / 授权与占用 | 原按钮依次检查二次验证和当前密码。并发提交仅领取一次；恢复期间删除同一条记录应返回冲突。 | 待 Docker 执行 | 未测 |
| 备份管理 / 分卷恢复 | 以倒序目录下载两个分卷；损坏摘要时在旧库记录失败，正确归档校验后恢复快照内容。检查旧会话失效、重新登录、恢复时间和月度归档保护。 | 待 Docker 执行 | 未测 |
| 迁移恢复 / 切换和中断 | 分别在下载中、就绪后、SQLite 安装后重启；从旧版原生快照升级，对比恢复前后数据和账本。候选文件缺失或校验失败时旧库继续可用。 | 待 Docker 执行 | 未测 |

[HTTP 契约样例](../tests/auth_http/object_storage.rs) · [启动切换](../src/backup/cutover.rs)

**0909–0910 · Docker 验收补充**

| 模块与子模块 | 场景和预期 | 实际 | 状态 |
| --- | --- | --- | --- |
| 备份管理 / 重启 | 迁入过期上传、过期恢复、缺少恢复开始时间和月度归档。检查失败时间、恢复宽限期、归档保护、S3 删除顺序。注入状态提交失败时对象保留，S3 删除失败时目录保留。 | 待 Docker 执行 | 未测 |
| 迁移恢复 / gzip | 用原密钥将完整压缩快照恢复到新目录；截断 gzip 尾部或换用其他密钥应失败，目标目录应仍未创建。原始 SQLite 快照继续走既有恢复流程。 | 待 Docker 执行 | 未测 |

开发检查通过 Rust 格式核对、默认服务编译与包含契约用例的全特性全目标编译。Docker 中的运行结果待记录。[中断契约用例](../tests/auth_http/object_storage.rs) · [恢复契约用例](../tests/backup.rs)

**0906–0908 · 简化后的 Docker 验收安排**

| 模块与子模块 | 场景和预期 | 实际 | 状态 |
| --- | --- | --- | --- |
| 备份管理 / 立即备份 | 原页面提交返回 202；并发提交返回 409。验证二次验证、缺失 S3、上传失败与记录保留。解压单文件或按序拼接校验后的分卷，核对 SQLite 内容及临时会话已清除。 | 待 Docker 执行 | 未测 |
| 备份管理 / 定时计划 | 保存计划并读回；非法日期和 Cron 保留上次设置。启用后到点执行，停用后跳过。核对月末归档、永久及有限保留、同分钟去重和重启后的检查点。 | 待 Docker 执行 | 未测 |
| 迁移恢复 / 备份 | 从旧库迁入检查点与备份目录，核对历史类型、对象及归档日期。将新备份在独立目录恢复，核对原密钥、数据和重新登录。 | 待 Docker 执行 | 未测 |

本轮通过 Rust 格式检查、默认服务编译和全特性全目标编译，迁入样本通过 Python 语法检查。静态比对确认两个新增入口属于固定上游，98 个页面和 247 个组件无缺失。契约样例与迁入样本待后端完成后随上述场景执行。[备份契约](../tests/auth_http/object_storage.rs) · [迁入样本](../scripts/legacy_candidate_fixture.py)

**0905 · 删除备份的 Docker 验收计划**

| 子模块 | 场景与预期 | 实际 | 状态 |
| --- | --- | --- | --- |
| 删除与重试 | 对月度归档执行普通删除应返回冲突；显式确认后对主对象及分卷去重发送 DELETE。模拟某一卷失败，核对剩余分卷仍尝试处理、记录保留，重试成功后详情返回 404。 | 待 Docker 执行 | 未测 |
| 互斥与权限 | 核对并发删除、恢复中与备份中记录、无 S3 配置的旧记录、权限撤销及不含签名链接的操作审计。 | 待 Docker 执行 | 未测 |

0903–0905 已通过 Rust 格式检查、默认服务及全工作区全特性全目标离线编译，迁移样本已通过 Python 语法检查。五个方法与路径与固定上游注册清单匹配。Docker 正式验收完成 0/2，剩余 2 项（0.0%）。[原接口契约与模拟存储故障](../tests/auth_http/object_storage.rs)

**0903–0904 · 备份管理的 Docker 验收计划**

| 子模块 | 场景与预期 | 实际 | 状态 |
| --- | --- | --- | --- |
| 打开备份页 | 从空库读取默认计划（停用、14 天、10 份），迁入异时区单文件与月度分卷记录后核对最新顺序、计划、详情与不存在 ID 的 404。 | 待 Docker 执行 | 未测 |
| 下载 | 普通用户、受限管理 Key 和需要二次验证的会话被拒；已授权会话取得单链接或有序分卷链接。核对一小时有效期、附件文件名、不连续卷号、缺少 S3 配置与未完成备份。用本地兼容 S3 对象验证签名实际可用。 | 待 Docker 执行 | 未测 |
| 迁入与恢复 | 从 0339 升级，核对记录读回、零保留数、停用计划、重复 ID 和已有数据冲突回滚；恢复到独立目录后重新读取，检查恢复点之后的差异。 | 待 Docker 执行 | 未测 |

[备份页契约](../tests/auth_http/object_storage.rs) · [旧库迁移样本](../scripts/legacy_candidate_fixture.py)

**0902 · 指纹用量兼容的 Docker 验收计划**

| 子模块 | 场景与预期 | 实际 | 状态 |
| --- | --- | --- | --- |
| 平台用户迁入 / 指纹用量 | 用零实付与实付 `0.0000000002` 的合成记录预检，对照笔数、Token、基础金额与实付金额。重建候选库后按 test 类型查看付费与免费历史，核对第七天的可见性及重复导入后钱包余额。 | 待 Docker 执行 | 未测 |

0901–0902 已通过 Rust 格式检查、默认服务及全工作区全特性全目标离线编译、迁移样本 Python 语法检查。全量重构后的 Docker 验收已完成 0/2，剩余 2 项（0.0%）。[预检与读回](../src/bin/easyapi-users/archive.rs) · [迁移样本](../scripts/legacy_candidate_fixture.py)

**0901 · 模型指纹队列复核的 Docker 验收计划**

| 子模块 | 场景与预期 | 实际 | 状态 |
| --- | --- | --- | --- |
| 排队和取消 | 导入排队、已取消任务；到期与账号停调同时发生时记录排队过期。并发复核仅产生一条历史，已取消或已替换的任务保持原终态。 | 待 Docker 执行 | 未测 |
| 账号和 Key 变更 | 排队后停调、耗尽额度或撤销 Key，分别核对跳过或准备失败、原因、结束时间及原面板历史。繁忙账号继续排队。 | 待 Docker 执行 | 未测 |
| 升级与恢复 | 从 0338 带数据备份升级，等待分批扫描，核对启用和归档账号、已取消任务、账号包中无关字段以及重复处理后的历史条数。 | 待 Docker 执行 | 未测 |

[并发扫描与迁入快照的契约用例](../src/accounts/fingerprint/jobs/queue.rs)

**0899–0900 · 模型指纹评分与账号保留期的 Docker 验收计划**

| 子模块 | 场景与预期 | 实际 | 状态 |
| --- | --- | --- | --- |
| 评分 | 用固定上游的 GPT、Claude、混合三组样本核对每组 18 个候选的排序及概率，绝对误差至多 `1e-10`，两个模型族分别汇总。样本不足、超出范围时拒绝评分。 | 已核对样本与上游文件一致，数值待 Docker 对比 | 未测 |
| 快照与导出 | 从 0337 升级，导入已过期及仍在保留期内的快照。两次清理之间换入新快照，核对七天边界、并发清理、异常时间重试、调度通知及导出中其他字段。 | 待 Docker 执行 | 未测 |

本轮通过 Rust 格式检查、默认服务离线编译及全工作区全特性全目标离线编译。评分库、许可证与参考样本均与固定上游逐字节一致。Docker 功能和迁移验收仍为 0/2。[固定参考样本对照用例](../src/modeltrace/tests.rs) · [账号保留期用例](../src/accounts/fingerprint/retention.rs)

**0897–0898 · 模型指纹提交、取消与到期入队的 Docker 验收计划**

| 模块与子模块 | 场景与预期 | 实际 | 状态 |
| --- | --- | --- | --- |
| 账号管理 / 手动提交 | 在原弹窗提交同一账号两次并发请求，预期一笔排队、一笔 409。核对模型、Key、分组、总样本数和历史。普通用户无权提交，过期 Key 被拒绝，停调或额度耗尽的账号显示相应跳过原因。 | 待 Docker 执行 | 未测 |
| 账号管理 / 取消 | 用旧 ID 取消返回冲突，普通用户无权取消。取消当前任务并重放，预期终态及结束时间相同，历史保留一条。迁入账号上的待处理快照也按同一规则取消。 | 待 Docker 执行 | 未测 |
| 指纹计划 / 到期扫描 | 两个扫描者遇到同一旧计划，验证仅记录一次并推进到下个时段。无效 Key 形成准备失败记录。保存计划后撤销管理员权限或停用计划，再次扫描不领取；备份恢复后核对窗口、历史与最近快照。 | 待 Docker 执行 | 未测 |

本轮通过 Rust 格式检查、默认服务离线编译及全工作区全特性全目标离线编译。静态核对原版的 98 个视图、247 个组件，缺失或空文件为 0。功能场景和迁移恢复待本地 Docker 执行。[提交及取消契约](../tests/auth_http/account_fingerprint.rs) · [到期计划并发契约](../src/accounts/fingerprint/schedule/due.rs)

**0894–0896 · 模型指纹选模与定时计划的 Docker 验收计划**

| 子模块 | 场景与预期 | 实际 | 状态 |
| --- | --- | --- | --- |
| 选模与权限 | 用原弹窗的请求选本人的 Key，核对缓存命中、目录回退、过滤媒体、推理选项及供应商拒绝。切换其他人的 Key 或在查询期间撤销授权，确认被拒绝且不写过期结果。 | 待 Docker 执行 | 未测 |
| 编辑计划 | 管理员保存后重开，核对原生协议、每日次数、时区和下次执行时间。覆盖无计划、半小时时区、夏令时、非法窗口与次数、错误推理档位，以及 Key 失效后停用。普通用户和限权管理 Key 应被拒绝。 | 待 Docker 执行 | 未测 |
| 迁移与恢复 | 对比来源行数与两次候选库结果，同源绑定后核对停用计划、模型、审计归属和微秒时间。另核对旧计划的 UTC 整点、绑定冲突回滚，以及恢复备份后的读回。 | 待 Docker 执行 | 未测 |

本轮已通过 Rust 格式检查、默认服务和全工作区全特性全目标离线编译、迁移样本 Python 语法检查。固定上游的 98 个视图和 247 个组件均有对应文件，路由、侧栏及开关文件通过静态核对。Docker 功能与迁移验收共 2 项，完成 0 项，剩余 2 项，完成率 0.0%。[HTTP 契约](../tests/auth_http/account_fingerprint.rs) · [旧计划迁移样本](../scripts/legacy_candidate_fixture.py)

**0892–0893 · 模型指纹的 Key 选择与迁移验收计划**

| 子模块 | 场景与预期 | 实际 | 状态 |
| --- | --- | --- | --- |
| Key 选择 | 管理员用名称和 Key 片段搜索。普通用户被拒绝，其他人的 Key、过期及已耗尽的 Key 不出现。旧单分组与多分组可选，分组停用或平台不匹配时移出候选。响应只含 ID 和名称。 | 待 Docker 执行 | 未测 |
| 历史迁入 | 对比预检计数，独立构建两次。源账号绑定前记录不可见，绑定并重放后管理员可看到一条原 ID 的近期记录。核对普通用户权限、快照密文和恢复后的分页。 | 待 Docker 执行 | 未测 |

Rust 格式、默认服务编译、全工作区全特性全目标离线编译及迁移样本 Python 语法检查均已通过。按固定上游核对 98 个视图和 247 个组件，缺失或空文件为 0。[Key 选择契约](../tests/auth_http/account_fingerprint.rs) · [迁移恢复样本](../scripts/legacy_candidate_fixture.py)

**0891 · 模型指纹查询的 Docker 验收计划**

| 子模块 | 场景与预期 | 实际 | 状态 |
| --- | --- | --- | --- |
| 最近结果 | 用原格式导入账号快照，以管理员查看中断状态和完成时间；普通用户访问应被拒绝。 | 待执行 | 未测 |
| 历史列表 | 核对分页、同一时间的排序、七天保留边界及缺失账号返回的空分页。 | 待执行 | 未测 |

[查询契约](../tests/auth_http/account_fingerprint.rs) · [历史存储](../src/accounts/fingerprint/repo.rs)

**0890 · 旧库定时测试记录的 Docker 验收计划**

| 模块 | 场景与预期 | 实际 | 状态 |
| --- | --- | --- | --- |
| 迁移预检与重建 | 用固定上游格式写入停用计划及一条失败记录，核对源库数量、两次独立构建的待绑定 UUID 和保留条数；候选库备份与报告均无合成回复明文。 | 待执行 | 未测 |
| 账号绑定与历史 | 用原账号数据包及来源信息导入并重放一次。用管理员查询同一条历史的正文、错误、耗时与微秒时间，保持计划停用、下次执行时间为空；普通用户读取被拒绝。 | 待执行 | 未测 |
| 冲突与恢复 | 制造原计划 ID 冲突，预期 HTTP 409，核对账号数、来源绑定和待绑定计划。清理冲突后重试，核对一次绑定和一条计划。恢复候选库并携带配套密钥复查。 | 待执行 | 未测 |

Rust 格式检查、默认服务离线编译、全工作区全特性全目标离线编译及迁移样本 Python 语法检查均通过。本轮未启动 Docker。复现依据为[迁移 Docker 样本](../scripts/legacy_candidate_fixture.py)和[冲突回滚契约](https://github.com/AsukaCC/EasyApi/blob/f23233d4dd4f2b13b78291207f1238072dcc041a/tests/auth_http/account_scheduled_tests.rs)。

**0887–0889 · 账号管理 / 定时连接测试的 Docker 验收计划**

| 子模块 | 场景与预期 | 实际 | 状态 |
| --- | --- | --- | --- |
| 管理面板 | 比较管理员、全权管理 Key、限权 Key 和普通用户。创建、部分编辑、停用和删除计划；检查空列表、错误 Cron、默认保留 50 条及历史按时间降序。 | 待执行 | 未测 |
| 到期探测 | 用合成账号分别触发成功与失败，核对回复、耗时、最近与下次时间及历史裁剪。切换恢复开关并核对账号状态；跨夏令时检查跳过与重复小时。 | 待执行 | 未测 |
| 调度与恢复 | 两个扫描者领取同一计划只写一条结果。执行中编辑、停用、删除；探测后变更账号状态，确认旧结果不会恢复新状态。中断后重启及备份恢复，核对过期令牌、未完成时段与历史。 | 待执行 | 未测 |

复现依据为[面板契约](https://github.com/AsukaCC/EasyApi/blob/f23233d4dd4f2b13b78291207f1238072dcc041a/tests/auth_http/account_scheduled_tests.rs)、[调度契约](https://github.com/AsukaCC/EasyApi/blob/f23233d4dd4f2b13b78291207f1238072dcc041a/src/accounts/scheduled_tests/worker/tests.rs)及[时区用例](../src/cron.rs)。已通过 Rust 格式检查、默认服务编译和全工作区全特性全目标离线编译。已按固定上游核对 98 个视图、247 个组件文件，缺失或空文件为 0。功能用例留待本地 Docker 统一执行。

**0885–0886 · 兑换与代兑的 Docker 验收计划**

| 模块与子模块 | 场景与预期 | 实际 | 状态 |
| --- | --- | --- | --- |
| 兑换 / 钱包 | 发放奖金，再用负额券扣减。核对钱包两类余额、奖金批次、余额历史和点数变动。余额不足时券仍可用。 | 待执行 | 未测 |
| 兑换 / 并发和订阅 | 同时兑换同一码只生效一次。核对并发下限、订阅立即生效、第二项排队、第三项冲突与缩短至过期。 | 待执行 | 未测 |
| 代兑 / 权限与重试 | 普通用户被拒绝，固定码重试保留最初金额，已用码不能转给另一用户。同一幂等键重放原响应，修改请求参数应冲突。 | 待执行 | 未测 |
| 迁移 / 旧券防重 | 重建、恢复和重启后尝试兑换旧库已用券，核对归属和余额。在独立重建的候选库兑换一张旧未用券，检查奖金仅增加 0.00000001、流水仅一条。篡改面板状态后再次提交仍应拒绝；累计 20 次无效尝试后核对限流及到期恢复。 | 待执行 | 未测 |

已通过 Rust 格式检查、默认服务编译及工作区全特性全目标编译。旧库合成样本通过 Python 语法检查，静态核对原 98 个视图及 247 个组件均存在。Docker 验收完成 0/2。[HTTP 契约](../tests/auth_http/redeem_records.rs) · [旧库样本](../scripts/legacy_candidate_fixture.py)

**0882–0884 · 兑换码功能的 Docker 验收计划**

| 模块与场景 | 计划与预期 | 实际结果 | 状态 |
| --- | --- | --- | --- |
| 管理员列表、详情、统计与 CSV | 按状态、类型和邮箱筛选；核对过期边界、原始导出状态、管理员权限及正数余额发放总额。 | 待执行 | 未测 |
| 生成与后台管理 | 核对三种券、有效期默认值、重复生成的原始回执、不同输入的冲突、删除和批量修改的原子性。 | 待执行 | 未测 |
| 用户兑换历史 | 用两个用户核对本人最近 25 条及分组语言，检查普通券备注隔离和管理员调账说明。 | 待执行 | 未测 |
| 旧库迁入与恢复 | 对比首次迁入、重复构建、恢复和重启后的原券 ID、归档用户、分组、使用时间与八位金额。复核管理员调账未重复入账。 | 待执行 | 未测 |

开发检查已通过 Rust 格式检查、默认服务及全工作区全特性全目标编译、Python 迁移样本语法检查。静态对照固定版本，原 98 个 Vue 视图和 247 个组件均存在且非空。Docker 验收仍为 0/2。实际兑换与代兑尚待实现，届时合并验收并发提交、已消费券状态变更及重复发放保护。[兑换码契约](../tests/auth_http/redeem_records.rs) · [迁移样本](../scripts/legacy_candidate_fixture.py)

**0880–0881 · 支付配置的 Docker 验收**

| 场景 | 计划与预期 | 实际结果 | 状态 |
| --- | --- | --- | --- |
| 原设置页与配置接口 | 轮流以两种写入方式更新费率、档位、渠道来源和支付开关，核对两个接口读回及一次用户结账。仅授权的管理员或对应的全权账户可操作。 | 待执行 | 未测 |
| 写入失败与保留值 | 传入相同档位、越界费率、非 1 的面额倍率，检查错误和整批回滚。区分空字符串、零值、空数组、空字段与缺省字段。 | 待执行 | 未测 |
| 账务及面板回退 | 在迁入库中修改充值档位，检查新订单应用新价，历史订单保留原价。重启、回退及恢复后核对档位与支付记录。 | 待执行 | 未测 |

本轮通过 Rust 格式检查、默认服务及全工作区全特性全目标编译。静态核对固定版输入的 29 个字段及界面“支付”选项卡提交的 26 个字段。原有 98 个视图和 247 个组件均非空，导入样本通过 Python 语法检查。各项功能待 Docker 执行。[支付契约](../tests/auth_http/payment_config.rs) · [旧库样本](../scripts/legacy_payment_config_fixture.py)

**0878–0879 · 待执行的 Docker 支付功能验收**

| 模块与场景 | 计划与预期 | 实际结果 | 状态 |
| --- | --- | --- | --- |
| 支付看板 | 在原页面切换 7、30、90 天。核对归档与退款订单的净收入、分币种均价和排行、无交易日及待支付数。 | 待执行 | 未测 |
| 订单权限 | 管理员和全权限 Key 可访问订单管理。分别使用读取、取消、重试履约、查询退款权限访问对应入口，交叉授权与普通用户应遭拒绝。 | 待执行 | 未测 |
| 付款日期迁移 | 旧库导入时逐笔核对到账微秒及空值，从 0329 升级的库首次打开看板分批回填，重启及恢复后比较笔数和分币种净额。 | 待执行 | 未测 |

开发期已通过 Rust 格式检查、默认服务编译、全工作区全特性全目标编译和两个旧库样本脚本的 Python 语法检查。固定上游的 98 个视图、247 个组件均存在且非空。合成用例已编译，实际结果在 Docker 中填写。[合成订单及权限用例](../tests/auth_http/payment_dashboard.rs) · [旧库样本](../scripts/legacy_payment_order_fixture.py)

**0876–0877 · 待执行的 Docker 实时语音功能验收**

| 模块与场景 | 计划与预期 | 实际结果 | 状态 |
| --- | --- | --- | --- |
| 鉴权与转发 | 普通 HTTP 请求返回 426；用 Grok Key 连接两种地址，通过所选账号向供应商建连。核对默认与指定模型、文本及二进制 JSON、非 Grok 权限、代理和升级失败释放。 | 待执行 | 未测 |
| 用量与钱包 | 分别只在客户端和供应商方向发送音频。预期关闭后各生成一笔消费和独立请求号。仅转写、无效 JSON、策略关闭不扣费。核对分钟单价、订阅及余额。 | 待执行 | 未测 |
| 迁移与恢复 | 从 0328 升级，核对旧实时语音用量、去重记录与新会话消费；重启后重放已计量回执，余额和笔数应一致。 | 待执行 | 未测 |

开发期 Rust 格式检查、默认服务及全工作区全特性全目标编译均通过。对照固定上游，98 个视图和 247 个组件文件均存在且非空。双向会话与钱包的合成场景见 [WebSocket 契约](../tests/auth_http/grok_realtime.rs)。可选压缩协商仍待实现并复核。

**0874–0875 · 待执行的 Docker 语音功能验收**

| 模块与场景 | 计划与预期 | 实际结果 | 状态 |
| --- | --- | --- | --- |
| TTS 与用量 | 用两种入口发送含汉字和 emoji 的相同正文，返回原始音频。相同供应商请求号只扣一次，变换正文返回 409。供应商缺少请求号时，两次独立调用各自记账。 | 待执行 | 未测 |
| STT 与钱包 | 两个入口转发同一 multipart 录音，供应商返回 36 秒时按 36 秒计费。用量和钱包通过同一请求号关联，供应商明确拒绝的请求释放预留。 | 待执行 | 未测 |
| 迁移、重启与对账 | 恢复迁入扣费索引，重放同号后余额保持一致；对照已计量与未完整接收的回执，验证重启后结算及待核对状态。 | 待执行 | 未测 |

开发期已通过 Rust 格式检查、默认服务及全工作区全特性全目标的离线编译。UI 范围检查核对了 98 个视图和 247 个组件，缺失或空文件为 0。前两项的合成供应商和请求样本见 [HTTP 契约](../tests/auth_http/grok_speech.rs)。待全量后端完成后执行并记录实测结果。

**0873 · Grok 语音迁移与分组价格的 Docker 验收计划。**

| 场景 | 预期 | 实际结果 | 状态 |
| --- | --- | --- | --- |
| 迁移、重跑及冲突 | 同一 Key 的同一 HTTP 语音 ID 在三处合并，第二把 Key 的同名 ID 独立。保留仅存于归档的实时会话，两个候选库分别用自己的密钥建立索引。热表与归档指纹冲突时不发布候选库。 | 待执行 | 未测 |
| 金额与重复记账 | 分语音模式核对基础和实付十位小数，保留免费记录。恢复后尝试用相同 Key 和标签创建回执或更新其标签，确认余额与流水。 | 待执行 | 未测 |
| 分组设置与搜索 | 通过原分组更新接口保存三个语音单价，使用该组 Key 搜索，复核搜索响应和千次价格。 | 待执行 | 未测 |

开发期通过 Rust 格式检查、默认服务的锁定依赖离线编译、全工作区全特性全目标离线编译，以及迁移演练脚本的 Python 语法检查。功能与迁移契约均待执行。

[迁移演练场景](../scripts/legacy_candidate_fixture.py) · [回执冲突契约](../tests/auth_http/grok_voices.rs) · [分组价格契约](../tests/auth_http/grok_search.rs)

**0872 · Grok 自定义音色的 Docker 验收计划。**

| 场景 | 预期 | 实际结果 | 状态 |
| --- | --- | --- | --- |
| 音色管理与下载 | 两组路径执行列表、创建、读取、更新、删除和下载。核对名为 `audio` 的音色资料与录音、二进制正文、媒体类型及账号身份。 | 待执行 | 未测 |
| 权限、换号及用量 | 非 Grok 分组返回 404。首选账号 429 时改用备选。余额和消费回执行数保持不变。 | 待执行 | 未测 |
| 恢复后访问 | 还原账号备份及代理，用原上游身份和已知音色 ID 重新读取资料与录音。 | 待执行 | 未测 |

Rust 格式检查、默认服务离线编译、全特性全目标离线编译均已通过。开发期已核对 98 个 Vue 视图和 247 个组件，缺失或空文件为 0。严格 Clippy 首次检查报告库目标 206 条、库测试目标 212 条诊断。将网关错误中的可选供应商诊断改为按需分配后，复查分别剩 24 条和 26 条，两个目标有重叠。遗留项包括枚举大小差异、函数参数过多、未处理读取长度等，仍需修复和复查。上述数字单列为静态诊断。Docker 场景统一待测。

[计划使用的网关契约](../tests/auth_http/grok_voices.rs)

**0870–0871 · Grok 独立搜索的 Docker 验收计划。**

| 模块与场景 | 预期及复现依据 | 实际结果 | 状态 |
| --- | --- | --- | --- |
| 网页／X 搜索 | 四个 POST 入口使用同一 Key；空 query 回落到 input，超大返回数限制为 20。核对默认模型、X 过滤、空结果、来源去重和链接以外的文本。 | 待执行 | 未测 |
| 搜索换号与结算 | 首选 429 并将千次价从 5 提至 10，备选成功仍按 0.005 收费。重复客户端 ID 的新调用按 0.01 收费。核对别名、每次搜索的唯一标识、Token 为零和实际扣费。 | 待执行 | 未测 |
| 搜索失败与权限 | 空查询 400，普通非 Grok 分组 404；复合分组带 Grok 模型时原 handler 拒绝为 400，目标为其他平台时由入口返回 404。不可重试的供应商拒绝返回 502。在数据库核对仅成功调用留下已结算回执。 | 待执行 | 未测 |
| 设置、迁移与恢复 | 比对零价、余额／订阅、渠道模型定价、OAuth 失败换号；从 0325 升级后比较源库与候选库四个对账数，重启复核已计量回执与钱包流水。 | 待执行 | 未测 |

开发期静态检查已通过，包括 Rust 格式检查、默认服务离线编译、全特性全目标离线编译和迁移演练脚本语法检查。核对了 98 个上游视图和 247 个组件，未发现文件缺失或路由、侧栏及开关文件差异。本轮未执行 Docker 功能用例和数据迁移。

[网关契约用例](../tests/auth_http/grok_search.rs) · [迁移演练场景](../scripts/legacy_candidate_fixture.py)

**0868–0869 · 独立搜索的 Docker 计划。** 以下场景状态均为未测，尚无本轮功能结果。

| 模块与场景 | Docker 预期与复现依据 |
| --- | --- |
| 搜索与换号 | API Key 搜索端点 404 后换号。备选收到映射后的模型和重复 query 参数，原未知字段透传，两项缓存字段清除。回查首选账号状态。 |
| 按次结算与原用量页 | 首次分组价 0.005，首选返回错误期间改为 0.5。备选成功仍只扣 0.005，两个 Token 计数均为零。用另一个别名重放显式请求 ID 返回 409。重定向无账单。 |
| OAuth 与 PAT | 普通 OAuth 转发独立路径；PAT 补齐缺失元数据后使用 Responses，返回去重的引用和文本。验证不会串用其他账号的会话或额度。 |
| 额度与恢复 | 分别设置缺省、负值旧价、零价与小数价格。核对余额和订阅、账户成本、并发撤销、在途失败及已计量回执重启后的结算次数。 |

开发期检查已通过：Rust 格式检查、默认服务和全特性全目标离线编译。UI 范围核对覆盖 98 个视图和 247 个组件。合成用例仅编译；Docker 功能测试待全量实现后执行。

[网关合成用例](../tests/auth_http/alpha_search.rs) · [价格用例](../src/personal_keys/gateway/tariff/group_tests.rs) · [PAT 转换](../src/personal_keys/gateway/responses_ws/http/alpha_search.rs)

**0866–0867 · 全量重构后的 Docker 计划，以下均未测。**

| 模块 | 操作与预期 |
| --- | --- |
| 分组与向量调用 | 原管理接口保存搜索单价 0.005 后调用向量，核对向量实付 0.00014420 和对应分组的利润日志。另核对 Messages、Responses、Chat 的原费率。 |
| 调度与系统日志 | 两组并发、排队时调价及上游失败换号，核对每组首次采样和五分钟窗口、阈值与四类累计数。切换日志等级并筛选。重启后比较旧索引与新进程计数。 |
| 面板与工具端点 | HTML 请求头分别访问网关路径和原页面，核对 GET、HEAD 和错误响应。独立搜索 POST 留待转发及结算接入后整组验收。 |
| 旧用量导入 | 使用一笔基础金额 0.0000000001、实付 0.0000000002、实际上游为 Responses 的合成搜索回执，对照预检、候选库报告和历史明细；重复演练并核对钱包。 |

本批 Rust 格式、默认服务及锁定依赖的全工作区全特性全目标离线编译通过，迁移演练脚本语法检查通过。固定上游的 98 个 Vue 视图、247 个组件均存在，路由表、侧栏和开关文件哈希一致。Docker 尚未执行。[向量场景](../tests/auth_http/embeddings.rs) · [网关别名](../tests/auth_http/gateway_admission.rs) · [迁移演练](../scripts/legacy_candidate_fixture.py)

**0864–0865 · Anthropic 回退组、调价重试、WS 改选，Docker 未测。** 已写入以下功能场景。

| 场景 | Docker 预期 | 状态 |
|---|---|---|
| 源组售价倍率 1、回退组售价倍率 2，回退组利润率和缓冲均为 25% | 成本 0.5001 的账号可计数，付费请求返回 503 且无账单。成本改为 0.5000 后接受请求，回执关联源组与回退账号 | 未测 |
| Messages 首次派发后修改用户售价、折扣和模型价格，上游返回 500 | 备选账号按冻结的利润上限准入，原单价 0.07 和五折优惠只结算一次，金额 0.03500000 | 未测 |
| WS 握手期间首选账号成本涨至 2.0001，备选成本 2.0000 | 首选账号收到零条模型请求；备选连接收到一条，产生一笔关联备选账号的回执 | 未测 |

本批 Rust 格式检查、锁定依赖的全工作区全特性全目标离线编译、默认服务离线编译均通过。上述用例仅编译。Docker 轮次还需覆盖等待账号槽时调价、十次终检否决、折扣额度并发用尽与重启恢复。[回退与计数](../tests/auth_http/count_tokens.rs) · [重试扣费](../tests/auth_http/messages.rs) · [WS 换号](../tests/auth_http/responses_ws.rs)

**0863 · 分组利润控制，Docker 未测。** 向量用例设用户倍率为 1、最低利润率为 20%、缓冲为 10%。预期选中成本倍率 0.7000 的账号；提高到 0.7001 后应返回 503，上游收单次数保持原值。WebSocket 用例在握手期间同时提高分组售价和账号成本，预期本轮仍按旧售价拒绝、上游未收到模型请求且无账单。另覆盖动态折扣、免费账号、大倍率容差、独立图片和计数回退组。Docker 时补测等待账号槽期间调价、重试与钱包对账。本批 Rust 格式检查、锁定依赖的全工作区全目标全特性离线编译和默认服务编译通过。上述契约用例仅编译。[向量调用](../tests/auth_http/embeddings.rs) · [WS 竞态](../tests/auth_http/responses_ws.rs) · [图片](../tests/auth_http/images.rs)

**0861–0862 · Embeddings 调用与计费，Docker 未测。** 合成用例用一个仅支持 Chat 的账号与一个向量专用账号转发批量输入。核对模型映射、维数、向量字节对应的数值、两条路径间的重复请求、供应商 422 状态与正文。账单预期为 700 个普通输入 Token 和 300 个图片输入 Token，共 0.00014420。Docker 另需检查同请求并发提交、账号切换、利润终检、分组与渠道定价、预留后进程中断以及恢复后仅入账一次。Rust 格式检查、锁定依赖的全特性全目标编译与默认服务编译通过。UI 范围检查覆盖 98 个视图和 247 个组件。合成用例仅编译。[HTTP 契约](../tests/auth_http/embeddings.rs)

**0859–0860 · Chat 流中断，Docker 未测。** 合成契约覆盖空 HTTP 200 时的默认错误映射、无换行文本、输出后截断、结束标记后的最终用量，以及 Chat 转 Responses 缺少结束标记时对已观察 Token 的单次结算。运维历史契约检查两次尝试的账号、代理、请求号及切换标识。Docker 时补验代理上的 HTTP/2 重置、成功换号、原页面详情与余额对账。本轮 Rust 格式检查、锁定依赖的全工作区全目标全特性离线编译及默认服务入口离线编译通过。合成契约尚未执行。[调用契约](../tests/auth_http/chat_completions.rs) · [运维历史契约](../src/personal_keys/gateway/error_events/history.rs)

**0857–0858 · OpenAI 连接协议与代理回退，Docker 未测。** 用合成 TLS 上游及两组本地代理验证 ALPN 协商、禁用后协商 HTTP/1.1、同代理跨账号共享错误窗口、响应头成功后清零、窗口到期、回退到期及超时排除。检查触发降级的 POST 供应商收单次数，下一次提交应使用新协议。分别覆盖文本、输入 Token、图片、管理页连接测试、模型清单与账单探测。图片读取已收到响应头后的 HTTP/2 stream reset 要核对原错误码。已编写配置覆盖、降级窗口和首个 DATA 帧后收到 RST_STREAM 的合成用例。本批 Rust 格式检查、全目标全特性锁定依赖离线编译及默认服务离线编译均通过。合成用例等待 Docker 执行。[窗口用例](../src/gemini_config/openai_http2.rs) · [图片读取](../src/personal_keys/gateway/images/bridge/failure.rs)

**0855–0856 · 旧图片工作台任务，Docker 未测。** 验收使用配对的 Redis、数据库和对象目录副本，覆盖队列中可恢复的一张图片、供应商可能已接单的 processing、仅存在旧进程内存中的正文、已完成或取消的任务，以及旧对象 ID 与任务 ID 不同的编辑请求。核对原 Key 与另一把 Key 的查询、公开与实际过期时间、原正文重试、缺正文时补传、取消和删除后清理。按任务与供应商收单次数检查切换或重启后的账务。本轮 Rust 格式、全工作区全目标全特性离线编译和默认服务离线编译均通过。合成场景仅编译。[迁移](../src/bin/easyapi-users/image_cache.rs) · [对象键契约](../src/legacy_image_task.rs)

**0853–0854 · 旧 Grok 视频任务迁移，Docker 未测。** 本轮已编写原账号尚未导入、账号映射生效、另一把 Key 查询、重复记录与冲突、创建参数先于绑定过期，以及临时领取和持久扣费去重的契约用例。本批格式检查、全目标全特性与默认服务的锁定依赖离线编译均通过。另有带引号的任务 ID 和嵌套 JSON 暂存格式用例。正式测试将从配对的 PostgreSQL 和 Redis 副本生成候选库，迁入原账号备份，再按状态查询和 Range 下载核对任务归属及账单笔数。热账本、冷归档、领取未落账和缺少 Redis 副本分别核对报告。[迁移契约](../src/personal_keys/gateway/images/video/legacy/tests.rs) · [暂存与对账](../src/bin/easyapi-users/video_cache.rs)

**0851–0852 · Grok 视频轮询、下载、并发扣费与恢复，Docker 未测。** 合成场景覆盖另一把 Key 查询、关闭生成许可、pending、done 缺 URL、分段下载与轮询并发、416、签名域名限制和结算事务中断。Docker 验收时按同一任务核对视频回执和流水，预期两个入口合计一笔费用。恢复用例在计量后中断扣款，重新打开库并运行恢复两次。另需验证代理和下载中断、升级读取已有历史及旧站任务切换。本轮格式检查、工作区全目标全特性离线编译和默认服务离线编译通过。页面文件范围检查覆盖 98 个视图与 247 个组件，缺失或空文件 0 个。功能用例尚未执行。[功能场景](../tests/auth_http/grok_media.rs) · [下载契约](../src/personal_keys/gateway/images/video/contracts.rs)

**0849–0850 · Grok 视频创建，Docker 未测。** 已写合成用例覆盖创建别名、生成、编辑、延长，预期同一幂等键第二次返回 409，任务与原账号绑定，接单后并发释放且钱包余额保持原值。另有 JSON 首帧、multipart 原文、模型与分辨率定价优先级用例。本批 Rust 格式检查、工作区全目标全特性离线编译及默认服务离线编译通过，合成用例仅编译。原页面范围核对覆盖 98 个视图及 247 个组件，缺失或空文件为 0。严格 Clippy 上次未通过。Docker 轮次还需覆盖临时换号、并发余额、创建响应中断后重启，以及状态查询与范围下载同时发现完成时只结算一次。[创建契约](../tests/auth_http/grok_media.rs) · [请求格式](../src/image_request/video.rs) · [预估金额](../src/personal_keys/gateway/images/video.rs)

**0847–0848 · 图片工作台异步任务，Docker 未测。** 已编写同一用户两把 Key 的归属、停用存储后读取、两种路径前缀、取消和终态删除的契约用例。Docker 阶段用本地 S3 兼容存储和模拟供应商，从原工作台提交生成及编辑。核对 202 与查询地址、上传失败后的内存降级、重启接管、并发取消与重试、签名链接和失败任务的原正文替换。按任务的每次显式生成核对一次账务流水；另测上传部分成功和最终状态写入前退出。本批通过 Rust 格式检查、锁定依赖的全工作区全目标全特性离线编译、默认服务入口离线编译。原页面范围静态检查覆盖 98 个视图、247 个组件，缺失或空文件为 0。合成用例仅编译，严格 Clippy 上次未通过。[契约用例](../tests/auth_http/images.rs) · [队列执行](../src/personal_keys/gateway/images/tasks/worker.rs) · [对象存储](../src/settings/object_storage/artifacts.rs)

**0845–0846 · Grok 同步图片，Docker 未测。** 新增合成用例覆盖混合 JSON 引用、三张源图限制、表单中参考图及遮罩优先级、OAuth 媒体地址选择。Docker 阶段从原工作台核验 API Key、OAuth 与复合分组，验证缺少账单观测时的并发首次请求、显式禁用、内容拒绝、无图换号，逐笔比对余额或订阅、Grok 平台额度、输出张数和实际供应商路径。严格 Clippy 上次未通过。本轮通过格式检查、工作区全目标全特性离线编译、默认服务入口离线编译。合成用例仅编译。[请求用例](../src/image_request/grok.rs) · [目标地址用例](../src/accounts/openai_ws/destination.rs) · [费用记录](../src/personal_keys/gateway/images/repo.rs)

**0843–0844 · OAuth 图片失败调度，Docker 未测。** 本轮通过 Rust 格式检查、全工作区全目标全特性离线编译与默认服务离线编译。合成用例覆盖精确驱动名与状态码、上游正文短读、大小上限、非对象 JSON 和冷却到期，仅编译。页面范围检查覆盖 98 个视图与 247 个组件，缺失或空文件为 0。Docker 阶段用同一请求 ID 核对首次输出前换号、预览后断流、文本账号可选性与单次结算。严格 Clippy 上次未通过，本轮未复查。[失败契约](../src/personal_keys/gateway/images/bridge/failure.rs) · [异常 JSON](../src/personal_keys/gateway/images/codex.rs) · [账号冷却](../src/accounts/openai_ws/shadow_tests.rs)

**0841–0842 · OAuth 图片工具与回退，Docker 未测。** 编写同步编辑和流式编辑合成用例，覆盖端点回退条件、遮罩输入、工具用量优先、终态与暂存结果去重，以及预览和完成事件。Docker 阶段用本地模拟供应商验证 404/405 同账号回退、2.6 直调限制、首事件前后拒绝、图片冷却与文本可用性，按请求 ID 对账。另核对空结果、文本策略拒绝、断流及重启恢复。本批通过 Rust 格式检查、全工作区全目标全特性离线编译与默认服务入口离线编译。合成用例仅编译。页面范围检查覆盖 98 个视图及 247 个组件，缺失或空文件为 0。严格 Clippy 上次未通过，本批未复查。[合成契约](../src/personal_keys/gateway/images/bridge.rs) · [调度](../src/personal_keys/gateway/images/dispatch.rs)

**0839–0840 · OAuth 原生图片，Docker 未测。** 功能回归时依次调用原生成与编辑入口，覆盖同步、预览、重复完成、编辑前缀、URL 模式以及流式请求收到普通 JSON。按请求 ID 核对供应商路径、首包耗时、去重后的图片数量、分项 Token 和余额。再分别在仅有预览和已有一张成果后中断，验证幂等及部分结算。本轮 Rust 格式检查、锁定依赖的全工作区全目标全特性离线编译及默认服务入口离线编译通过。页面范围检查核对 98 个视图和 247 个组件，缺失或空文件为 0。合成用例仅编译，严格 Clippy 上次未通过，本轮未复查。[同步用例](../src/personal_keys/gateway/images/codex.rs) · [流式用例](../src/personal_keys/gateway/images/stream/direct.rs)

**0837–0838 · 图片计费，Docker 未测。** 同一组编辑参数分别使用 Token 报价和强制按张，合成场景预期费用为 0.26200000 和 0.50000000。Docker 阶段按请求 ID 核对用量分页、余额和流水，另核对跨事件更新缓存及图片明细、流中断后的部分结算，以及上游媒体类型参数含合成账号凭据时的返回头。本轮通过 cargo fmt 检查、全工作区全目标全特性离线编译和默认服务入口编译。原 98 个视图和 247 个组件均在。功能用例仅完成编译。严格 Clippy 上轮未通过，本轮未复查。[网关用例](../tests/auth_http/images.rs) · [流式计量用例](../src/personal_keys/gateway/images/stream/evidence.rs)

**0835–0836 · 图片流与断开结算，Docker 未测。** 已编写一个本地模拟供应商流程，覆盖原样返回预览、客户端断开后上游完成、重复完成、多行数据、普通 JSON、标为事件流的纯 JSON，以及已有一张或尚无成果时上游中断。预期分别按实际张数结算或保留待核对凭据，重复请求 ID 应返回 409。另有跨事件更新 Token 计数的合成用例。正式验收时一并核对编辑入口、空闲超时、保活、超限错误帧、页面用量和钱包。数据库升级归入迁移恢复轮次。[网关用例](../tests/auth_http/images.rs) · [计量用例](../src/personal_keys/gateway/images/stream/evidence.rs)

本批通过 Rust 格式检查、默认服务入口离线编译及全工作区全目标全特性锁定依赖离线编译，合成场景仅完成编译。页面范围检查核对了 98 个视图和 247 个组件，缺失或空文件为 0。严格 Clippy 上次未通过，本批未复查。Docker 验收仍为 0/2。

**0833–0834 · 同步图片的错误与计费，Docker 未测。** 已编写合成流程：第一账号返回 401，第二账号成功，预期只留一笔结算，第二账号执行中及完成后提交相同请求 ID 均返回 409；终态 422 应保留安全错误字段、记录上游请求号并释放预留；响应中断后重复提交应返回 409，待核对凭据保留。Docker 同轮覆盖 JSON 生成、multipart 编辑、同账号重试、管理员错误规则、正文诊断开关及长度、客户端断开和上游超时，逐项核对运维记录、余额与流水。[合成用例](../tests/auth_http/images.rs) · [调度](../src/personal_keys/gateway/images/dispatch.rs)

本轮 Rust 格式检查、默认服务离线编译、锁定依赖的全工作区全目标全特性离线编译通过。上游范围脚本核对 98 个视图和 247 个组件，均在。默认特性的严格 Clippy 未通过，按主源码位置去重有 177 项诊断（166 项为共享错误类型过大）；本轮引入的一处多余借用已修复。Docker 功能及迁移验收仍为 0/2。

**0831–0832 · 审计历史、队列正文及风控哈希，Docker 未测。** 在迁移恢复轮次中准备一个关联两条事件的任务、旧命名空间正文、已过期正文和风控哈希集合。先核对源与候选的数量、配置版本、列表筛选、详情和脱敏预览，再删除单条事件并验证剩余事件可查；删完后检查孤立任务回收。按旧剩余 TTL 核对两种命名空间、缺失和过期计数，检查在途租约、重试和切换后首次命中；再核对缺少必要 Redis 副本、冲突回滚和备份恢复。已补 0314 升级后事件序号延续、同任务多事件、正文加密和到期处理合成用例，功能结果留待 Docker。[合成用例](https://github.com/AsukaCC/EasyApi/blob/f23233d4dd4f2b13b78291207f1238072dcc041a/src/settings/prompt_audit/import.rs) · [迁移操作说明](migration-report.md)

本轮通过 Rust 格式、默认服务入口和全工作区全目标全特性离线锁定编译，含新增合成用例。固定上游快照和事件的 JSON 字段名已静态核对，Redis 客户端仅出现在启用旧库迁移特性时的依赖树。界面范围检查确认 98 个视图和 247 个组件均在。未执行本轮功能测试，历史严格 Clippy 诊断仍待处理。

**0829–0830 · 旧站风控策略、节点及日志，Docker 未测。** 合并到迁移回归轮次。先导入含旧 OpenAI 单键、多键、加密 TypeSafe 键和节点令牌的合成快照，核对总开关、引擎归属、空模型名单、节点优先级及配置版本。再用一致数据重跑，换错旧密钥、破坏密文或制造候选库额外策略，核对失败时无部分写入。导入历史命中后核对日志数量、脱敏摘要、日期筛选、封禁及邮件标志，并检查用户状态及邮箱发送次数。已编写策略事务、空名单与日志投影的合成用例，运行结果留待 Docker。[策略用例](../src/settings/security_import.rs) · [引擎用例](../src/settings/risk_control/import.rs) · [日志用例](../src/bin/easyapi-users/ops_alert_history/moderation.rs)

本轮静态核对完成。Rust 格式检查、Dockerfile 使用的默认服务入口离线编译、含迁移工具的锁定依赖全工作区全目标全特性离线编译均通过。上游界面范围脚本确认 98 个视图、247 个组件均在。四份文档本轮新增的源码链接已核对。严格 Clippy 既有诊断仍待处理。

**0827–0828 · 异步审核、重试恢复与运行状态，Docker 未测。** 合成流程切换到异步模式，预期原关键词仍返回 422；后台审核完整会话并留存一条事件，临时正文清除，运行页可读队列和故障切换计数。租约用例关闭后重开同一数据库，预期超时任务能重新领取，原领取人不能删掉替代任务的密文，最终一次重试失败后清除密文。Docker 另需核对队列满、过期内容、并发领取、损坏配置、工作线程数变更及服务重启。上述场景仅列入待测计划。[网关合成流程](https://github.com/AsukaCC/EasyApi/blob/f23233d4dd4f2b13b78291207f1238072dcc041a/tests/auth_http/prompt_audit.rs) · [队列与租约用例](https://github.com/AsukaCC/EasyApi/blob/f23233d4dd4f2b13b78291207f1238072dcc041a/src/settings/prompt_audit/queue.rs)

本轮 Rust 格式检查和锁定依赖的离线全工作区、全目标、全特性编译通过。按固定提交逐对比对提示词审计模块的 HTTP 方法与路径，10/10 匹配。界面范围检查通过，98 个视图与 247 个组件均在。本轮没有执行功能用例；既有严格 Clippy 诊断仍待处理。

**0825–0826 · 同步审计的事件查询与删除，Docker 未测。** 本轮扩展已有网关合成流程。Docker 计划按“产生风险事件 → 管理员筛选及查看 → 预览后新增事件 → 确认删除 → 勾选删除”执行。预期列表隐藏正文、普通用户详情拒绝、节点无效答复不生成完成任务、未确认删除返回 400、预览后产生的事件仍在、重复删除返回零。另核对通过事件开关、令牌过期、跨管理员复用、存储失败时的阻断及配对密钥恢复。以上场景尚无本轮运行结果。[合成流程](https://github.com/AsukaCC/EasyApi/blob/f23233d4dd4f2b13b78291207f1238072dcc041a/tests/auth_http/prompt_audit.rs) · [页面清单](page-inventory.md)

本批 Rust 格式检查、锁定依赖的离线全工作区全目标全特性编译通过。上游界面范围检查通过，98 个视图和 247 个组件均在。合成流程仅编译，先前严格 Clippy 的诊断仍待处理。

**0822–0824 · 策略保存、节点探测与网关同步阻断，Docker 未测。** 已编写三条合成流程。第一条核对角色、版本冲突、全站开关、保留与清除令牌、损坏密文后修复及管理日志不记录请求正文。第二条通过回环节点验证模型不在列表时发送 Hello，使用已保存令牌，在同 ID 改变节点地址后验证请求不携带原令牌。第三条在复合审核链上模拟首个节点失败，核对备节点依次扫描当前用户输入和最近一次模型输出，分别返回阻断与无效答复；两个引擎同时拒绝时核对客户端错误与无计费回执。重构后在 Docker 另核对 WebSocket 4403/1013、失效令牌、并发上限、分组与异步观测。任务、事件和运行面板的功能结果留给对应轮次。[HTTP 合成流程](https://github.com/AsukaCC/EasyApi/blob/f23233d4dd4f2b13b78291207f1238072dcc041a/tests/auth_http/prompt_audit.rs) · [文本选择](https://github.com/AsukaCC/EasyApi/blob/f23233d4dd4f2b13b78291207f1238072dcc041a/src/settings/prompt_audit/transcript.rs) · [模型响应处理](https://github.com/AsukaCC/EasyApi/blob/f23233d4dd4f2b13b78291207f1238072dcc041a/src/settings/prompt_audit/scanner.rs)

本轮 Rust 格式检查与锁定依赖的离线全工作区、全目标、全特性编译通过，三条合成流程均仅编译。范围脚本核对 98 个视图、247 个组件及导航文件通过。上一轮全工作区严格 Clippy 的诊断仍待处理。

**0819–0821 · 文本网关风险拦截，Docker 未测。** 合成 HTTP 场景共用同一关键词，预期 Chat、Responses compact 与 Messages 各产生一条日志，无模型回执，余额保持原值。无效 previous_response_id 与 count_tokens 应各自返回原错误。WebSocket 场景在既有复合组连接和新连接分别提交命中词，预期错误事件、1008 关闭码、供应商收到的帧数与账单数均可对账。输入用例覆盖角色、末尾系统事件、逐片段过滤、Unicode 长文本与多图去重哈希。Docker 时另核对未命中请求的转发、路由优先级、后台观察、流式取消与账号重试。[HTTP 场景](../tests/auth_http/images.rs) · [WebSocket 场景](../tests/auth_http/composite_ws.rs) · [输入用例](../src/settings/risk_control/contracts.rs)

本批 Rust 格式、锁定依赖的离线全工作区全目标全特性编译均通过。静态范围核对找到全部 98 个视图与 247 个组件。全工作区严格 Clippy 未通过，库目标报 173 条，库测试目标报 178 条，两组诊断有重叠，主要涉及共享网关错误类型尺寸。功能用例只编译，本地 Docker 正式验收仍为 0/2。

**0816–0818 · 风控运行状态、引擎探测和网关审核，Docker 未测。** 新增合成场景覆盖同一管理表单测两把 Key、401 冻结及错误正文脱敏、首次编辑调用分类器、重复请求按哈希拦截。预期手动探测影响健康状态，网关调用次数只增加一次，模型调用不扣款。日志用例等待后台处理后再检查计数和解封。其他用例覆盖重复删除、清空集合、TypeSafe 十三项分值和跨夏令时的保留期边界。Docker 阶段另验 SMTP 成功与失败、观察队列满与关闭服务、并发代理轮换、超时重试、原表单和重启恢复。邮件模板读取异常时 Rust 回退到随仓库发布的对应语言模板，需在 Docker 对照上游备用邮件文案。Rust 格式检查、锁定依赖的离线全工作区全目标全特性编译已通过。原 98 个视图、247 个组件和导航文件静态核对通过，上述功能用例仅编译。[HTTP 用例](../tests/auth_http/images.rs) · [分类器](../src/settings/risk_control/probe.rs) · [保留期用例](../src/settings/risk_control/maintenance.rs)

**0814–0815 · 风控配置与图片关键词，Docker 未测。** 已编写合成用例覆盖双引擎密钥隔离、按哈希删除、代理清除、分组和模型过滤、零采样率下的关键词命中。HTTP 用例计划核对第二次命中停用用户、管理员解封、下次计数回到一且全程没有模型调用回执。Docker 阶段还需核对越权、表单重开、并发命中、管理角色豁免、编辑上传和恢复后的历史。Rust 格式检查、锁定依赖的离线全工作区全目标全特性编译通过。上游 98 个视图和 247 个组件均在，路由表、侧栏与前端开关文件匹配。功能用例未执行。[配置用例](../src/settings/risk_control/contracts.rs) · [HTTP 用例](../tests/auth_http/images.rs)

**0812–0813 · 图片回填与并发，Docker 未测。** 准备从原账号数据包导入开关、创建与关闭开关后分别生成和编辑、从内联 URL 补齐 b64_json 的用例。代理合成场景核对连接目标、原域名 Host、代理鉴权与正文。并发用例覆盖等待人数上限、超时和取消后名额可再用。Docker 回归还需覆盖明确请求 URL、已有 b64_json、下载失败、20 MiB 上限、私网重定向、HTTP/HTTPS/SOCKS5 代理、生成与 Responses 竞争同一名额，以及无额度时的错误体。本轮通过 Rust 格式检查和锁定依赖的离线全工作区、全目标、全特性编译；以上功能均待执行。[原页面调用用例](../tests/auth_http/images.rs) · [代理合成场景](../src/proxies/forward/public_image.rs) · [并发用例](../src/personal_keys/gateway/images/concurrency.rs)

**0810–0811 · 个人 Key 同步生图与编辑，Docker 未测。** 已准备同一条功能用例，覆盖请求两张 4K、只产出一张 2K、等待时修改 2K 单价、重复幂等键及根路径上传参考图。预期第一笔按旧 2K 价结算，重复请求不转发，第二笔按新 2K 价结算。用量列表须显示实际尺寸和图片数量，并能逐项核对普通输入、图片输入、缓存和输出计数。在 Docker 阶段还需验证客户端断开后仍在期限内产图、期限内始终没有结果、已计量后进程退出、订阅与动态倍率。本轮 Rust 格式检查及锁定依赖的离线全工作区、全目标、全特性编译均通过，功能用例尚未执行。[合成场景](../tests/auth_http/images.rs) · [结算与恢复](../src/personal_keys/gateway/settlement.rs)

**0808–0809 · 同步图片请求和输出计数，Docker 未测。** 本轮只运行 Rust 格式检查和锁定依赖的离线全工作区、全目标、全特性编译，均通过。已准备三组契约场景。文件编辑预期替换全部文本模型字段，保留二进制参考图、同名文件、遮罩、标注和扩展头；JSON 场景核对生成默认值、参考图 URL、能力和错误输入；计量场景核对重复终态、部分图片、实际输出尺寸优先、多图数量以及无可识别输出时的回退。完整转发、扣款和重启恢复待个人 Key 入口接通后在 Docker 验证。[合成场景](../tests/image_request.rs)

**0807 · 分组生图权限，Docker 未测。** Rust 格式检查及离线全工作区、全目标、全特性编译已通过。以下场景只编译，留待全量重构后的功能回归。HTTP 场景覆盖图片模型、原生工具和嵌套工具选择，预期返回 403 与固定错误消息，上游调用数和扣款数不增加。WebSocket 场景以 UTF-8 二进制首帧声明图片工具，预期直接以 1008 和同一消息关闭，无上游连接。分类用例补充被动命名空间、参考图、视频模型和显式函数选择。Docker 回归时还需核对管理员开启或关闭后，同一把 Key 的文本调用、图片调用及账单。[HTTP 场景](../tests/auth_http/responses_http.rs) · [WebSocket 场景](../tests/auth_http/composite_ws.rs) · [分类用例](../src/personal_keys/gateway/responses_ws/image_intent.rs)

**0805–0806 · 管理员备份页 / 对象存储配置，Docker 未测。** 已准备一条合成 HTTP 流程，依次检查普通用户、受限与全权管理 Key 的权限，图片默认值、保存备份密钥后留空重存、备份桶 HEAD、图片复用凭据并指定独立桶、带空格前缀的对象 PUT / GET / DELETE、开启二次验证后的写入拒绝。预期使用同一临时对象读回探测数据，两份配置的读取与保存响应均不含秘密值，S3 配置审计记录移除签名凭据。已通过 Rust 格式检查和锁定依赖的离线全工作区、全目标、全特性编译。连接检查的合成服务和功能场景均未运行。Docker 还需核对虚拟主机寻址、存储端拒绝和错误数据、回退到部署配置以及重启后解密。[HTTP 场景](../tests/auth_http/object_storage.rs) · [签名与对象检查](../src/settings/object_storage/s3.rs)

**0803–0804 · Grok Composer 双图 Chat，Docker 未测。** API Key 和已授权 OAuth 各准备普通成功、流式成功、第二张图片返回空描述三个场景，共六项。两张图分别用字符串和对象传入。预期两个辅助调用不带会话标识，主调用保留自己的标识并收到顺序正确的描述；回执的普通输入为 18、缓存读取为 4、输出为 8，合计费用为 0.00003480。空描述场景预期返回 502，已完成的首图描述不产生独立扣款，原账号无残留预留。Docker 还需核对明确拒绝、上游未报告辅助用量、断线和恢复。已通过 Rust 格式检查和锁定依赖的离线全工作区、全目标、全特性编译。六项功能场景仅编译。[HTTP 契约](../tests/auth_http/responses_http.rs) · [用量转换](../src/personal_keys/gateway/responses_ws/http/grok/composer.rs)

**0801–0802 · 个人 Key / Grok Chat Completions，Docker 未测。** API Key 与已授权 OAuth 各准备四个合成请求，覆盖输出上限 128 的普通与流式调用、上限 2 的原生调用和无有效用量的普通调用。预期前三项返回文本并保留正确的上游路径，图片输入计数为 2、费用为 0.00002750；最后一项返回 502 和 grok_missing_usage。本轮实际通过 Rust 格式检查及锁定依赖的离线全工作区、全目标、全特性编译，八项功能结果均待 Docker 执行。[HTTP 契约](../tests/auth_http/responses_http.rs)

**0799–0800 · 个人 Key / Grok 图片输入与用量明细，Docker 未测。** 已准备普通 JSON、实时 SSE、缓冲 SSE 三条工具图片请求。合成回执报告总输入 10、图片输入 6、总缓存 3、图片缓存 2，预期按 3 个普通输入、4 个未缓存图片和 3 个缓存读取计费。另有分组独立图片报价恢复、连续工具结果与别名配对、空图片占位及普通图文消息场景。Docker 验收时还应验证长上下文回退价、重复请求以及计量后重启。本轮已通过 Rust 格式检查及锁定依赖、离线、全工作区和全目标的全特性编译。功能用例仅编译。[HTTP 契约](../tests/auth_http/responses_http.rs) · [报价契约](../src/personal_keys/gateway/tariff/group_tests.rs) · [输入契约](../src/personal_keys/gateway/responses_ws/http/grok/tools.rs)

**0797–0798 · 个人 Key / Grok Responses 的限流和用量，Docker 未测。** 新增五个合成场景：实时及缓冲请求均覆盖单独限流帧、限流帧后跟计量终态，并覆盖已经输出文本后的实时失败。预期两种单帧请求无扣费或残留预留，有计量终态的三种请求各结算一次，输入 8、输出 1。输出之前的错误返回 429，输出之后保留先前的文本和失败事件。另查账号未因 HTTP 200 内的失败帧新增限流期限。Docker 阶段还需覆盖上游空闲 180 秒、配置的覆盖值、代理轮换与中途断流的预留对账。[HTTP 契约](../tests/auth_http/responses_http.rs) · [实时流](../src/personal_keys/gateway/responses_ws/http/stream.rs)

0797–0798 已通过 Rust 格式检查和锁定依赖的离线全工作区、全目标、全特性编译。以上五个功能场景仅编译，等待全量重构后在 Docker 执行。

**0795–0796 · 个人 Key / Grok OAuth 文本调用，Docker 未测。** 已准备普通 JSON 和实时 SSE 的合成契约，检查使用指定账号的 Bearer 令牌、映射出的上游模型、返回用量与用户扣费。团队限流场景先用一个账号取得 429，再加入同团队账号，预期第二次请求在本地停止，上游调用次数保持一次。端点与令牌状态契约覆盖错误来源、缺少凭据、过期及一小时边界。Docker 阶段另需验证并发续签、代理变更、上游刷新失败和迟到的额度响应。最终源码已通过 `cargo fmt --all -- --check` 和锁定依赖的离线全工作区、全目标、全特性 `cargo check`，功能用例仅编译。[HTTP 契约](../tests/auth_http/responses_http.rs) · [端点契约](../src/accounts/openai_ws/destination.rs) · [令牌状态契约](../src/accounts/refresh/dispatch.rs)

**0793–0794 · Grok 客户端工具调用，Docker 未测。** 在个人 Key HTTP 契约加入 JSON、实时 SSE、缓冲 SSE 及声明冲突四种场景，使用人工工具和上游响应。预期调用方收到原自定义输入、工具名与命名空间，重复追加项不重复发送，搜索次数与该路径的计数位置一致，冲突返回 400 并标注 tools。另有结果在调用之前、别名冲突、生成标识碰撞、发现项和函数参数约束的契约。Docker 阶段还需检查分段参数事件、多个并行工具的归属和中途断流的计费回执。[HTTP 契约](../tests/auth_http/responses_http.rs) · [协议契约](../src/personal_keys/gateway/responses_ws/http/grok/tools.rs)

0793–0794 已通过 Rust 格式检查和锁定依赖的离线全工作区、全目标、全特性编译。契约用例仅编译，重构后 Docker 验收完成 0/2。

**0791–0792 · Grok 文本 Responses 搜索计费，Docker 未测。** 已将网页与 X 搜索的四个场景加入原个人 Key 调用契约。使用同一人工文本用量，预期普通 JSON 两次默认价搜索合计 0.01002750，实时 SSE 两次分组价搜索合计 0.00402750，缓冲 SSE 显式零价合计 0.00002750，成功搜索终态没有 Token 用量时两次分组价搜索合计 0.00400000。各场景检查回执次数、冻结单价和扣款，场景结束后核对平台额度累计值。另有无标识调用和重复终态的计数契约。Docker 阶段需覆盖搜索期间改价、部分输出后断线及从已计量回执重启恢复。[HTTP 契约](../tests/auth_http/responses_http.rs) · [计数契约](../src/personal_keys/gateway/grok_search.rs)

0791–0792 已通过 Rust 格式检查和锁定依赖的离线全工作区、全目标、全特性编译，包含新增契约。功能用例仅编译，SQLite 0305 尚待实际升级，Docker 验收完成 0/2。

**0789–0790 · Grok API Key 错误处理，Docker 未测。** 计划从个人 Key 发起普通、流式和缓冲 SSE 调用，逐项检查内容拒绝直接返回、截断 403 保留通用错误、模型额度耗尽仅影响相应模型（同时收到账号级限额头时另核对账号状态），并从原编辑入口启用临时停调规则。预期未产生用量的拒绝不扣费，池模式规则命中后保留活动状态并暂停七分钟。合成 HTTP 用例及[加密推理输入契约](../src/personal_keys/gateway/responses_ws/http/repair.rs)已就绪。Docker 阶段还将核对明确解码错误才触发一次修复、两次上送使用相同凭据与缓存标识，以及扣款笔数。已开始输出后收到拒绝、错误终态携带用量、跨重启冷却，以及其他 SSE 错误仍待实际核验。[HTTP 契约](../tests/auth_http/responses_http.rs) · [错误分类](../src/accounts/grok_quota/rejection.rs)

0789–0790 的 Rust 格式检查和锁定依赖的离线全工作区、全目标、全特性编译均已通过。契约用例仅编译。正式 Docker 验收完成 0/2。

**0787–0788 · Grok API Key 被动额度，Docker 未测。** 已扩展 HTTP 契约，计划依次检查成功响应带配额头、流式响应无配额头、管理员轮换凭据时旧请求返回 429、池模式收到 429，以及关闭池模式后的再次限流。预期原详情保留上次有效读数，旧响应不修改新凭据的状态，池模式能记录 429，普通模式按合成上游返回的 180 秒冷却。窗口占比并列、调度重置上限和账号阈值覆盖另有契约。Docker 验收时还需检查在途代理更换、长短截止时间并发写入及重启后的调度。[HTTP 契约](../tests/auth_http/responses_http.rs) · [窗口计算](../src/accounts/grok_quota/passive.rs) · [阈值判断](../src/accounts/scheduling_threshold.rs)

0787–0788 已通过 Rust 格式检查及锁定依赖的离线全工作区、全目标、全特性编译，包含新增契约。开发期未执行功能用例，重构后 Docker 验收仍为 0/2。

**0785–0786 · Grok API Key 文本调用，Docker 未测。** 已准备原生 HTTP 契约，覆盖个人 Key 调用、旧别名映射、上游 Bearer、租户缓存标识、JSON 和 SSE 响应及按平台结算。合成上游给出 10 个输入 token（含 3 个缓存读取）及 2 个输出 token，Grok 4.7 基准费用预期为 0.0000275 美元。流式样本含一帧供应商心跳，预期客户端只见 SSE 注释和响应事件。另有请求转换契约核对推理强度与不同个人 Key 的缓存隔离。正式回归补测组合组、出站拒绝、断流和超长上下文计费，并在本人和管理端用量页核对结果。[HTTP 契约](../tests/auth_http/responses_http.rs) · [请求转换契约](../src/personal_keys/gateway/responses_ws/http/grok.rs)

0785–0786 已通过 Rust 格式检查及锁定依赖的离线全工作区、全目标、全特性编译，含新增契约。已静态核对 Rust 与 SQLite 的 25 对模型及价格版本。功能场景和数据库升级均留待 Docker 执行。

**0783–0784 · Grok OAuth 后台续签，Docker 未测。** 已在同一组合成账号的对账契约中加入后台服务启动、每页一行的扫描、与手动对账竞争租约、临时故障冷却、停机等待已发出的换码提交，以及重启跳过已刷新和仍在冷却中的账号。已准备关闭开关和自定义扫描参数的配置用例。正式验收时还需验证多页扫描超时恢复、撤销代理配置、系统日志页面和进程中断。开发阶段只做格式和编译检查。[HTTP 与后台契约](../tests/auth_http/grok_oauth.rs) · [配置契约](../src/gemini_config/token_refresh.rs)

**0781–0782 · 管理员 Grok OAuth 账号对账，Docker 未测。** 已编写 HTTP 契约覆盖权限、参数、默认预检、满页游标、停调和 API Key 账号排除、正常续签、永久拒绝、上游请求期间重新授权以及客户端配置错误后的跳过。预期已重新授权的账号保持有效，重跑只列仍需处理的账号，回执无凭据和上游正文。正式验收时另核对临时故障重试、冷却、部署限流和进程中断后的恢复。本轮只做格式和编译检查。[HTTP 契约](../tests/auth_http/grok_oauth.rs) · [部署配置](../src/gemini_config/token_refresh.rs)

**0779–0780 · Grok 模型同步与预览，Docker 未测。** 验收时从原账号编辑和新建页面调用同步，预期重复手动请求都访问上游，预览前后账号数一致，普通用户访问被拒绝。用合成上游依次返回完整模型、405、403 和空列表，核对模型 ID 优先级、能力字段、配置回退警告及保留的历史模型和时间。能力注册表断网、凭据并发变更及代理变化也留待 Docker 验证。本轮仅编译契约，尚无功能测试结果。[HTTP 契约](../tests/auth_http/grok_usage.rs)

**0777–0778 · Grok 运行配置和账号模型目录诊断，Docker 未测。** 计划从管理员和普通用户访问运行配置接口，核对默认值、无效地址、权限及脱敏；从原账号编辑弹窗验证新鲜目录、过期目录、来源改变和未来时间。已编写用例区分明确文本别名、裸别名、通配、媒体和大小写敏感的自定义模型。正式结果待全量后端完成后记录。[运行配置契约](../tests/auth_http/grok_oauth.rs) · [账号详情契约](../tests/auth_http/grok_usage.rs) · [目录状态用例](../src/accounts/grok_quota/diagnostics.rs)

0777–0778 已通过 Rust 格式检查和锁定依赖的离线全工作区、全目标、全特性编译，包括上述契约用例。本轮未执行功能测试。

**0775–0776 · 授权码建号与建号后探测，Docker 未测。** 计划核对授权复用拒绝、名称回退、分组无效时整笔回滚，以及新建后自动取得周月账单。批建和文件导入按成功行核对请求次数，验证重复提交、候选库迁移、队满、超时和权限撤回。运行结果在 Docker 验收时逐项记录。[授权码契约](../tests/auth_http/grok_oauth.rs) · [账单契约](../tests/auth_http/grok_usage.rs)

0775–0776 已通过 Rust 格式检查与锁定依赖的离线全工作区、全目标、全特性编译。正式功能用例留待 Docker 执行。

**0773–0774 · 手动额度查询与模型目录，Docker 未测。** 用原 GET 入口核对自定义月限额跳过模型探测、缺少额度时只发一次固定模型请求、手工停调账号可查询、无头 200 及带头和无头的 429、403 后保留旧读数，以及本地滚动 24 小时统计。核对首次成功查询后异步读取模型列表，后续查询复用同范围目录；同时覆盖普通用户拒绝访问和回执过滤上游错误正文。并发合并、凭据变化与历史目录恢复留待 Docker 功能及迁移轮核对。[模拟上游 HTTP 契约](../tests/auth_http/grok_usage.rs)

0773–0774 已通过 Rust 格式检查和锁定依赖的离线全工作区、全目标、全特性编译，含新增手动额度契约。开发期未执行功能用例，正式 Docker 验收仍为 0/2。

**0771–0772 · Grok 联网账单，Docker 未测。** 使用本地模拟账单端点，从原用量单查触发周请求 502 后重试及月账单金额换算；再从批查强制刷新制造周失败、月成功，核对旧周窗口和状态码，最后核对两个窗口均被拒绝时的错误。统计命中路径以确认列表读取不会触发模型请求。功能轮同时核对过期授权、代理配置变更、并发刷新与受限 Key 权限撤回。实际结果留待 Docker 记录。[HTTP 契约](../tests/auth_http/grok_usage.rs)

0771–0772 已通过 Rust 格式检查以及锁定依赖的离线全工作区、全目标、全特性编译，含模拟账单端点契约。未启动 Docker 或执行功能用例，正式验收仍为 0/2。

**0769–0770 · Grok 已保存用量及重置，Docker 未测。** 功能轮核对单查和批查的账期、零余量和本地统计；使用同秒主动成功和旧 403 账单核对状态，确认返回值省略原始头及未知嵌套字段。核对无账单、滚动 24 小时、过期账期、权限边界和重置错误。正式结果待后端全量完成后在 Docker 记录。[HTTP 契约](../tests/auth_http/grok_usage.rs)

0769–0770 已通过 Rust 格式检查和锁定依赖的离线全工作区、全目标、全特性编译，含新增 HTTP 契约。功能用例未运行，正式 Docker 验收仍为 0/2。

**0767–0768 · 账号管理 / Grok 浏览器授权，Docker 未测。** 功能轮从原页面核对链接、回调输入、代理选择、权限及保存账号；使用模拟授权方从收到的校验值重新计算 S256 挑战。覆盖错误状态、缺失状态、回调不匹配、代理不存在、并发重复交换及上游失败后再次提交。迁移轮核对新增会话表、快照和恢复副本均清空待交换会话，原库保留未过期会话；使用脱敏账号包复核已有 Grok 凭据。实际结果与复现记录待 Docker 填写。[管理员 HTTP 契约](../tests/auth_http/grok_oauth.rs) · [备份恢复契约](../tests/backup.rs)

0767–0768 已通过 Rust 格式检查及锁定依赖的离线全工作区、全目标、全特性编译，包括浏览器授权和备份恢复契约。未运行功能用例，正式 Docker 验收仍为 0/2。

**0763–0766 · Grok 媒体与实时连接，Docker 未测。** 功能轮从原弹窗验证生成与编辑、源图过小、尺寸上限、返回图片与链接；验证合成语音的 4xx 参数回退、静音 WAV 和上传音频的转写。视频检查创建、首帧、轮询、超时、取消及内容下载；实时连接检查握手、首事件、无首事件和握手失败。权限变更和账号被编辑时检查后继请求是否停止。合成上游的 HTTP 用例覆盖图像、音频、视频与 WebSocket 原路径和预览事件，实际结果及复现记录留待 Docker 填写。[原入口契约](../tests/auth_http/account_connection.rs) · [上传校验](../src/accounts/connection_test/grok/media.rs)

0763–0766 静态检查已完成。首次编译发现探测会话缺少可变绑定，修正后 Rust 格式检查及锁定依赖的离线全工作区、全目标、全特性编译通过。新增用例已编译，尚未运行。正式 Docker 验收仍为 0/2。

**0760–0762 · 账号管理 / Grok 续签与连接测试，Docker 未测。** 使用本地模拟上游从添加表单换取令牌，连续执行指定账号续签、批量续签和临期文本测试，核对每一步收到的令牌、脱敏回执和最终租约。验证普通用户被拒、代理无效、上游拒绝、并发刷新和请求期间修改凭据。搜索轮核对默认及自定义查询、工具和来源数、重复响应信封、空结果和失败回显。实际结果及复现记录留待 Docker 功能轮。[HTTP 契约](../tests/auth_http/account_connection.rs) · [令牌字段契约](../src/accounts/refresh/grok.rs) · [搜索计数契约](../src/accounts/connection_test/grok/search.rs)

0760–0762 静态检查已完成。修正凭据合并时的借用冲突和当前工具链不支持的匹配写法后，格式检查及锁定依赖的离线全工作区、全目标、全特性编译通过，新增用例已编译。本轮未运行用例，正式 Docker 验收仍为 0/2。

**0758–0759 · 账号管理 / Grok 文本，Docker 未测。** 从原弹窗选择文本模型，用模拟上游核对账号映射、API Key 的自定义地址、OAuth 的区域端点及默认模式的媒体分流。返回流式文字后分别正常结束、中断或在传输期间轮换凭据。检查到达时间、两组额度头、重置时间与旧套餐提示；先返回限流，再完成一次文本请求，核对账号列表的套餐筛选、已有快照和限流标记；分别返回 429、402、403 内容拒绝、403 权益不足和 5xx，核对账号限流、临时停调和恢复，关闭弹窗后核查写入归属。断言已准备，实际结果及复现记录待 Docker 轮填写。[原页面接口契约](../tests/auth_http/account_connection.rs) · [请求契约](../src/accounts/connection_test/grok.rs) · [窗口与错误契约](../src/accounts/grok_quota.rs)

0758–0759 已通过 Rust 格式检查及锁定依赖的离线全工作区、全目标、全特性编译，包含原 HTTP 入口和分支契约用例。编译阶段修正了范围表达式及额度类型可见性。未启动 Docker，正式验收仍为 0/2。

**0756–0757 · 账号管理 / OAuth 连接测试，Docker 未测。** 功能轮从原弹窗依次选择文本、直调图像及 Responses 工具模型。对照模拟上游收到的模型、提示词、工作区和大小，检查文本正常结束、失败或提前断流；检查图像 JSON、最终输出为空而完成事件已有图片、重复事件、图像拒绝及空结果。核对普通账号收到的额度头、影子账号归属、断开后的状态、请求期间轮换凭据的迟到结果。用例使用合成数据。本批同时修正两处旧额度用例的请求路径，去掉测试助手已添加的 API 前缀，待统一执行。[请求构造契约](../src/accounts/connection_test/openai.rs) · [图像契约](../src/accounts/connection_test/oauth_image.rs) · [重置契约](../tests/auth_http/accounts.rs)

0756–0757 静态检查通过。首次编译发现当前 chrono 特性未提供 UTC 时钟方法，改用项目已有的标准库时钟转换后，格式检查及锁定依赖的离线全工作区、全目标、全特性编译通过。用例已编译，尚未执行。正式 Docker 验收仍为 0/2。

**0754–0755 · 账号管理，Docker 未测。** 功能轮使用合成账号和可计数的模拟上游，从原页面确认扣券，核对拒绝影子账号、受限权限、同工作区并发、响应中断后重试、成功后缓存刷新失败和手动停调。用量单查与批查分别验证普通账号和 Spark 的额度来源、受限 Key 不发送模型请求、全权限探测在非成功状态也能读取额度头、无读数保留上次更新时间，以及权限变更后的响应。迁移轮验证含未决 UUID 的备份恢复。实际执行及复现结果待填；本轮未消费额度。[重置路由契约](../tests/auth_http/accounts.rs) · [并发与重试契约](../src/accounts/openai_quota/redemption/attempt.rs) · [窗口契约](../src/accounts/openai_quota/usage.rs)

0754–0755 静态检查结果：首次编译发现新用例对错误类型需要 Debug 格式化，调整断言后，Rust 格式检查与锁定依赖的离线全工作区、全目标、全特性编译通过。用例已编译，Docker 两项正式验收仍为 0/2。

**0752–0753 · 账号管理额度（未测）。** Docker 功能轮从原页面刷新、重载普通 OAuth 和影子卡片。核对余额小数精度、有效重置券的数量和到期明细、详情不可用时旧缓存保留、GET 查询与 POST 持久化的差别。合成管理 Key 分别覆盖只有子账号、只有父账号、两者都可查但不能读身份、两者都可读身份，以及出站请求中途撤权。用模拟上游给全局与 Spark 返回不同额度，核对单查、批查、强制刷新、窗口过期、上游失败及迟到响应，只按影子账号统计费用与请求。实际结果与复现记录待 Docker 阶段填写。[展示及窗口契约](../src/accounts/openai_quota/usage.rs) · [账号用量](../src/usage_history/admin/account_usage.rs)

0752–0753 已通过 Rust 格式检查、锁定依赖的离线全工作区全目标全特性编译，含本轮待跑契约。未启动 Docker，正式验收仍为 0/2。

**0750–0751 · 计划在 Docker 验收，当前未测。** 网关功能轮使用分组各异的合成父子账号，核对模型筛选、子账号代理与用量归属、父账号会话标识及长上下文计费。分别使父账号暂停直接调度、触发全局限流、进入凭据冷却或轮换令牌，核对影子选路、429 后独立额度、迟到 401 和刷新写回。账号管理轮从原弹窗执行普通 OAuth Compact，核对固定目标、请求体和返回的压缩结果，对切换父凭据期间返回的旧探测核对状态未被覆盖。Docker 启动后再逐项记录实际结果、状态与复现依据。[影子账号契约](../src/accounts/openai_ws/shadow_tests.rs) · [Compact 请求契约](../src/accounts/connection_test/openai.rs)

0750–0751 静态检查通过：Rust 格式检查，以及锁定依赖的离线全工作区、全目标、全特性编译。新用例已编译，功能结果留待 Docker 验收。

**0748–0749 · OpenAI 兼容账号计数（未测）。** Docker 功能轮从版本化及根路径测试普通 Key 权限、映射选号、实际出站路径和请求头、对话转换与计数。核对上游缺少字段返回 502、明确不支持端点返回 404、429 传回、OAuth 缺权限可本地估算，以及普通 403 或模型 404 保留错误。覆盖 OAuth 刷新、渠道限制、代理及自定义路径。对国产供应商及 OpenCode Go 验证有无可用账号两种情况，检查上游收到的请求数、用量和钱包流水。影子账号及 Agent Identity 等待凭据接入后同轮验收。[网关契约](../tests/auth_http/chat_completions.rs) · [OAuth 分类契约](../src/personal_keys/gateway/responses_ws/input_tokens.rs)

0748–0749 已通过 Rust 格式检查及锁定依赖的离线全工作区、全目标、全特性编译，含上述待运行契约。无新增数据库迁移。本轮未运行 Docker 功能测试。

**0746–0747 · Grok Token 计数与 JSON 请求体（未测）。** Docker 功能轮从两个计数入口发起请求。预期无效 Key 在解析前被拒、零余额返回 403，无上游账号的有效 Grok 请求仍可计数。核对空会话返回 1、简单文本与固定版计数一致、工具调用与图片按原格式计数、换图片数据长度不影响估算、异常结构和退役模型被拒。检查模型转发、复合分组和多组 Key 的实际派发以及计数前后的用量与钱包记录。对原始控制字符、转义后的大小上限、UTF-8 BOM 分别验证成功与拒绝。尚未运行上述场景。[HTTP 契约](../tests/auth_http/gateway_admission.rs) · [请求体边界契约](../src/personal_keys/gateway/json_body.rs)

0746–0747 已通过 Rust 格式检查及离线锁定依赖的全工作区、全目标、全特性编译，含 Grok 准入、派发和请求体边界的待运行契约。本轮功能用例未执行，正式 Docker 验收仍为 0/2。

**0745 · Token 计数根路径（未测）。** 在 Docker 中分别从版本化路径和根路径发送同一 Anthropic 计数请求，检查 Key 权限、上游收到的版本化路径、响应字节和计数请求无扣费记录。[计数契约](../tests/auth_http/count_tokens.rs)

0744–0745 已通过 `cargo fmt --all -- --check` 和 `cargo check --workspace --all-targets --all-features --locked -j 2`，含待运行的计数与网关契约。正式 Docker 验收仍为 0/2。

**0744 · 网关错误详情分阶段耗时（未测）。** Docker 功能轮从运维页打开错误详情，检查 Responses、Compact 和 Chat 请求的详情接口返回，覆盖预处理拒绝、上游拒绝、响应超时与换号成功。核对已观测字段为非负整数、未到达阶段的详情字段为空，普通同步错误没有首 Token 耗时，恢复的流式请求保留实际首 Token 观测值。另核对同一请求的 Key 和 Bearer 同时出现在审计查询参数时均已脱敏。[待运行的网关契约](../tests/auth_http/responses_http.rs) · [审计脱敏契约](../src/audit/redact.rs)

**0742–0743 · 旧全局管理 Key（未测）。** 功能轮从原设置页检查无 Key、遮盖显示、轮换、删除及删除后再轮换；分别用管理员会话、普通用户、权限管理 Key 和旧全局 Key 访问。核对已开启二次验证但尚未验证、验证成功、密钥轮换后立即撤销、首位有效管理员归属、持钥请求无法取得二次验证授权，以及读写审计的身份类型和脱敏字段。迁移轮检查原设置缺失、空值、已有 Key、同源重跑、不同源冲突、旧候选补采与独立恢复。实际状态待 Docker。[契约场景](../tests/auth_http/global_admin_key.rs)

0742–0743 已通过 Rust 格式检查和锁定依赖的全工作区、全目标、全特性编译。固定版前端范围检查核对 98 个视图和 247 个组件，缺失 0 个。

**0740–0741 · 运维实时 WebSocket 与管理面板限流（未测）。** Docker 功能轮使用原管理客户端的子协议完成握手，验证两个基础协议、普通用户拒绝、监控关闭后 4001、总量与单 IP 上限、代理来源和断开释放。带已结算用量、业务限制及已恢复上游错误的流量按最近 60 秒对账；空数据与来源未就绪分别核对。检查两名订阅者共用采样、Ping/Pong、断开后停采。用受限管理 Key 的授权请求和同一管理员的会话核对豁免及共用 RPM 窗口。预期已恢复的上游错误不重复计入请求数，输入、输出、缓存写和缓存读均计入 TPS。实际结果待 Docker。[握手和限流契约](../tests/auth_http/ops_settings.rs) · [代理和名额契约](../src/settings/ops/ws/tests.rs)

0740–0741 已通过 Rust 格式检查和全工作区、全目标、全特性锁定依赖编译，含待运行契约。固定版 98 个视图、247 个组件缺失 0 个。固定上游运维路由表有 48 个方法与路径组合，对应 41 个不同路径，其路径均可在 Rust 源码定位。Docker 握手、指标和权限结果待验收。

**0737–0739 · 待 Docker 验收。** 功能轮计划从原请求明细弹窗核对已结算成功、业务 4xx、已恢复 200、请求 ID、耗时为 0 或缺失、排序、分页及来源未就绪的 503。鉴权健康用缺失 Key、命中封禁及正常查询核对记录数、拒绝数与在途数，验证重启后进程计数重置。用五种受限管理 Key 交叉验证指标、敏感错误、处理状态和告警读写，普通用户不能访问。迁移轮按源快照核对脱敏标签、账号平台、空清单及来源不一致。实际状态均为未测。[请求及权限契约](../tests/auth_http/ops_settings.rs) · [鉴权限流契约](../tests/auth_http/gateway_usage.rs)

0737–0739 已通过 Rust 格式检查和锁定依赖的全工作区、全目标、全特性编译，包含待运行契约。固定版前端范围检查覆盖 98 个视图、247 个组件，缺失 0 个。Docker 验收仍为 0/2。

**0735–0736 · 运维错误列表、详情与关联（未测）。** Docker 功能轮计划从原页面验证管理员与普通用户权限、监控关闭、默认和显式时间窗、筛选与分页、客户端错误与已恢复的上游 503、模型和有效状态码排序。核对三个详情入口的处理状态，测试请求 ID 优先、仅有客户端 ID、无关联 ID 及展开上游详情。迁移轮对账原 ID、操作人、已删除 Key、代理归属、诊断脱敏和可空耗时，覆盖旧候选升级、源库重建、同源重跑、冲突和备份恢复。预期为同一快照内总数与页面一致，已恢复错误只计入对应上游视图，清理与永久删除不残留详情。实际结果待 Docker。[HTTP 契约](../tests/auth_http/ops_settings.rs) · [诊断投影契约](../src/ops_log_redact/detail.rs)

0735–0736 已通过 `cargo fmt --all -- --check` 和全工作区、全目标、全特性 `cargo check --locked`。静态界面范围检查核对固定版 98 个视图和 247 个组件，缺失 0 个，路由表、侧栏及功能开关文件与基线一致。上述检查未执行功能用例，Docker 验收仍为 0/2。

**0734 · 运维错误处理状态（未测）。** Docker 轮从三个入口交替标记与撤销，核对时间、操作人、同一原记录的状态，检查无权限、监控关闭、非法 ID、未知 ID 及清理后重新访问。迁移轮将对账已处理及重新打开记录。实际状态待验收。[HTTP 契约](../tests/auth_http/ops_settings.rs)

**0732–0733 · 运维历史保留、旧探测日报及迁移（未测）。** Docker 功能轮检查部署与表单开关、时区和夏令时、双实例同一分钟竞争、保留期边界、零天清理、八项去重计数、旧探测水位与重启续跑。迁移轮核对四类补充记录、原错误 ID 总数、含日期的型号、不同隐私标识、可空配额、多币种及脱敏诊断，并演练冲突回滚和从备份恢复。预期为边界记录保留、同源错误只计一次、日报样本数与旧库一致；实际结果待验收。[保留边界契约](../src/settings/ops/cleanup/tests.rs) · 调度契约（旧路径 `src/settings/ops/cleanup/schedule.rs`） · [配额迁移](../src/bin/easyapi-users/ops_alert_history/probe_quota.rs)

0732–0734 已通过 `cargo fmt --all -- --check` 与 `cargo check --workspace --all-targets --all-features --locked -j 2`，包含迁移工具和待运行的契约用例。本轮未启动 Docker 或执行功能测试。

**0730–0731 · 日志配置与 HTTP 访问日志（未测）。** Docker 功能轮将使用原表单读取 YAML 与环境覆盖、保存、重启服务并恢复默认值。核对权限、监控开关、非法值、持久化失败后的旧配置、等级与采样、流式取消、WebSocket 关闭后耗时及入口拒绝去重。迁移轮核对旧配置缺失、空串、无效 JSON、敏感扩展字段、回滚与恢复。清理保留期的实际删除安排在作业接入后。[HTTP 契约](../tests/auth_http/ops_settings.rs) · [采样策略](../src/settings/ops/system_logs/output.rs)

**0728–0729 · 系统日志（未测）。** Docker 功能轮计划从原日志表查询、分页并清理匹配项，核对未匹配行、零匹配审计、无条件拒绝、普通用户权限和关闭监控。用已接入的任务产生警告，核对实际写入、关机排空、失败与退避期丢弃计数。迁移轮检查历史身份、时间、脱敏、零行、不完整候选与恢复。[HTTP 契约](../tests/auth_http/ops_settings.rs) · [迁移安排](migration-report.md)

**0726–0727 · 入口拒绝记录（未测）。** Docker 功能回归将用缺失、畸形和停用 Key 核对分钟计数、可选身份、IPv6 /64、管理员筛选及监控关闭。覆盖写失败重试、队列满、优雅退出及永久清除用户时仍有待写记录。迁移轮核对旧记录与候选库、重复和冲突回滚。从普通用户与管理员分别访问固定 API。[HTTP 契约](../tests/auth_http/gateway_usage.rs) · [迁移计划](migration-report.md)

**0724–0725 · 已排入 Docker 验收，尚未执行。**

| 模块 | 场景与预期 | 复现入口 | 状态 |
| --- | --- | --- | --- |
| 运维总览 / 统计与健康分 | 选含两段零散时间、多个稳定小时的窗口；比较 raw、auto、preagg 与配置默认值。缺少小时汇总时验证自动回退及强制模式 409；核对真实首 Token 样本权重、无流量健康分、过期心跳及大窗口查询超时降级 | [窗口用例](../src/settings/ops/dashboard/overview/segments.rs) 与原总览 | 未测 |
| 运维面板 / 快照及缓存 | 同一显式时间范围请求两次，核对 miss、hit、弱 ETag 命中 304、过期重取；更改筛选与模式、撤销管理员权限、关闭监控后重访；核对三项数据与独立接口 | [缓存契约用例](../src/settings/ops/dashboard/tests.rs) 与原面板 | 未测 |
| 运维面板 / GPT 型号 | 打开原卡片，验证前 N 项、翻页、空页仍有总型号数、无有效耗时返回空均值、平台与组筛选、非法或互斥参数；用迁移记录的原始型号与 SQL 统计核对 | [原卡片](https://github.com/AsukaCC/EasySub2api/blob/895bbb145330b837e5bee817749dda7a13326dac/frontend/src/views/admin/ops/components/OpsOpenAITokenStatsCard.vue) 与[服务端](../src/settings/ops/dashboard/token_stats.rs) | 未测 |

**0722–0723 · 已排入 Docker 验收，尚未执行。**

| 模块 | 场景与预期 | 复现入口 | 状态 |
| --- | --- | --- | --- |
| 运维面板 / 四个图表 | 用跨桶、跨平台的成功、限流、错误及恢复记录，核对四图、首尾边界、空桶、六档延迟和前十分组；仅有用量历史时仍可显示延迟 | 原运维页与[图表契约用例](../src/settings/ops/dashboard/tests.rs) | 未测 |
| 后台任务 / 小时与日汇总 | 观察五分钟稳定延迟、跨 UTC 日、重复采样、租约竞争和开关；核对同桶重复运行时 ID、首建时间及两种样本权重 | [汇总作业](../src/settings/ops/aggregation.rs) 与后台作业心跳 | 未测 |
| 旧库迁移 / 汇总历史 | 核对历史 ID、各维度、分位数、样本数、日期和空值，验证冲突回滚及升级前备份恢复 | [迁移记录](migration-report.md) 与候选摘要的两项行数 | 未测 |

**0718–0721 · Docker 待测场景。** 以下场景合并至后端全量实现后的功能或迁移验收。尚未开始测试轮次。

| 模块 | 场景与预期 | 复现入口 | 状态 |
| --- | --- | --- | --- |
| 运维监控 / 并发 | 令同一用户及同一账号分别满载。用户与账号队列显示各自等待数，取消、超时或切换账号后对应名额释放。流式请求发出首个保活后的错误使用原协议 | 原并发卡片、Messages、Chat、Responses；对照 [名额用例](../src/load.rs) 与 [流式用例](../src/personal_keys/gateway/slots/stream.rs) | 未测 |
| 运维监控 / 流量与告警 | 输入成功、业务限制、上游 429、529、500 和恢复成功记录，按平台、分组核对当前、峰值、平均值、三种比例与事件。改变容器负载并对照 CPU、内存和队列快照 | 原流量卡片、告警表单、作业心跳及 [窗口用例](../src/settings/ops/requests.rs) | 未测 |
| 迁移 / 运维历史 | 从固定版合成旧库重建候选，对账快照、计费成功记录、无用户及已恢复错误，核对旧分类缺失的升级窗口，验证冲突、重跑与恢复 | [迁移记录](migration-report.md) 和候选工具的 `ops_system_metric_rows`、`ops_request_error_rows` | 未测 |

**0698 · OpenAI API Key / 无标识多轮会话与长历史重放**

开发静态检查共 5 项，已完成 5 项、未完成 0 项，完成率 100.0%。格式检查、默认及全特性 Clippy（workspace、all-targets、locked、警告视为错误）均通过。UI 范围核对 98 个视图、247 个组件，缺失 0 个；本批文档相对链接已核对。

本批 Docker 验收共 8 项，已完成 0 项、未完成 8 项，完成率 0.0%。已编写以下断言，实际运行安排在全量重构之后。

| 模块与场景 | 预期结果 | 当前复现依据 | 状态 |
| --- | --- | --- | --- |
| 会话 / 固定版摘要 | 指定的原始 JSON 派生 anthropic-digest-194df6721550e6ba，内容块内部空白改变时得到不同值 | digest_preserves_the_raw_json_and_promotes_only_successful_prefixes；期望值使用上游 Go 锁定的 xxhash 和标准库独立生成 | 未测 |
| 会话 / 成功前缀 | 仅成功的历史能供后续轮次匹配；另一把 Key 和已过期的前缀各自重新推导 | 同一摘要规则用例检查发布前后、另一把 Key 及过期边界 | 未测 |
| 缓存 / 容量 | 查询或失败的新会话不会挤出已绑定会话；满额时优先淘汰最久未使用的记录 | only_accepted_sessions_consume_the_lru_budget | 未测 |
| 客户端工具 / 长历史裁剪 | 12 条以内全部保留；跨边界的工具结果找回对应调用，再继续找回嵌套依赖 | window_extends_transitively_for_paired_tools | 未测 |
| 兼容提示 / 开发者消息 | 原开发者消息在前，提示在后，重复处理只保留一份 | todo_instruction_follows_developer_items_and_survives_replay_once | 未测 |
| 网关 / 无标识同步及流式 | 首次发送窗口，下一轮仅发送最新输入和提示；不同个人 Key 重新建立会话 | messages_digest_recovers_long_history_and_keeps_one_debit_per_turn 检查请求 ID、缓存键、首尾消息与客户端终态 | 未测 |
| 网关 / 两类拒绝 | 404 失效后重放 12 条，400 明确不支持后重放全部 21 条。后续同会话发送全部 23 条 | 同一 HTTP 契约，在受控上游记录每次 input 数量与内容 | 未测 |
| 用量 / 重试与扣款 | 6 次入口调用、8 次实际出站、每次用户请求对应一条用量和扣款；既有显式会话契约继续覆盖同一恢复流程 | 同一 HTTP 契约及 messages_session_recovers_once_and_keeps_one_debit_per_turn | 未测 |

[规则契约](../src/personal_keys/gateway/responses_ws/http/messages_session/tests.rs) · [HTTP 契约](../tests/auth_http/chat_completions.rs)。下一批接入 OAuth 路径并补充对应验收场景。

**0697 · OpenAI API Key / Messages 多轮续接与扣费**

开发检查共 5 项，已完成 5 项、未完成 0 项，完成率 100.0%。cargo fmt --all -- --check、默认与全特性 workspace/all-targets Clippy（警告视为错误）均通过。UI 范围检查核对 98 个视图与 247 个组件，缺失 0 个；本批文档相对链接核对通过。

本批验收共 8 项，已完成 0 项、未完成 8 项，完成率 0.0%。已编写 HTTP 入口契约与会话规则用例。以下为全量重构后的 Docker 执行计划。

| 模块与场景 | 预期结果 | 目前证据 | 状态 |
| --- | --- | --- | --- |
| 缓存键 / 信号优先级 | 显式值优先，其次是元数据、临时缓存标记；非自动型号仅使用显式值 | seed_prefers_explicit_then_metadata_then_cache_control | 未测 |
| 函数历史 / 并行调用 | 续接保留本轮结果以及对应调用，保留中间推理项 | latest_turn_keeps_parallel_tool_pairs_and_intervening_items | 未测 |
| 会话 / 并发及租户隔离 | 晚到回复和旧拒绝不能覆盖新绑定；账号、个人 Key 各自隔离 | late_replies_and_rejections_do_not_replace_newer_bindings | 未测 |
| 会话 / 停用与过期 | 停用后发送完整历史，缓存过期后可重新绑定 | expired_or_disabled_binding_does_not_send_an_old_id | 未测 |
| 失败恢复 / 确认拒绝 | 根据 400／404 的具体诊断删除或停用 ID，其他错误沿原路径处理 | rejection_only_matches_explicit_400_or_404_signals | 未测 |
| 失败恢复 / 生成迹象 | 出现用量、输出或不完整诊断时保留扣费预留 | ambiguous_error_keeps_the_receipt_pending | 未测 |
| 网关 / 同步及流式恢复 | 首次请求成功绑定，第二轮使用旧 ID 成功续接。第三轮 404 重放并重新绑定，第四轮 400 重放且停用。后续个人 Key 隔离 | messages_session_recovers_once_and_keeps_one_debit_per_turn 核对 6 次入口、8 次上游、请求头和各次历史长度 | 未测 |
| 用量明细 / 幂等扣费 | 六次用户调用各产生一条有对应扣款的用量，内部两次重发复用原受理 | 同一入口契约按每次请求 ID 关联用量与钱包流水 | 未测 |

[会话契约](../src/personal_keys/gateway/responses_ws/http/messages_session/tests.rs) · [HTTP 契约](../tests/auth_http/chat_completions.rs)。下一阶段补无显式信号的摘要匹配、长历史与工具场景，再按模块顺序纳入 Docker 回归。

**0696 · OpenAI 分组 / Messages 派发与 SQLite 升级**

本批验收共 10 项，已完成 0 项、未完成 10 项，完成率 0.0%。其中 HTTP 场景 8 项、分组型号规则 1 项、数据库升级 1 项。

| 计划（模块与子模块） | 预期 | 本轮实际与复现依据 | 状态 |
| --- | --- | --- | --- |
| 分组 / 派发关闭 | 合法请求和畸形 JSON 均先返回 403，开启后可使用同一请求标记 | 已编写开关及后续成功断言。[HTTP 契约](../tests/auth_http/chat_completions.rs) | 未测 |
| 分组 / 型号规则 | 大小写不影响家族识别，精确映射区分大小写；三类家族均有默认目标 | 已编写大小写、无匹配和默认目标用例。[规则契约](../src/groups/admin_config.rs) | 未测 |
| 分组 / 推理强度 | 显式 high 超过该组上限时返回指定的 403 错误，缺省强度沿用协议默认 | 已编写拒绝响应断言，缺省值在 Responses 成功场景核对。[HTTP 契约](../tests/auth_http/chat_completions.rs) | 未测 |
| 网关 / 已退役型号 | 开关启用后，原请求型号属于退役家族时返回 400 和 Messages 错误体 | 已编写退役型号拒绝断言。[HTTP 契约](../tests/auth_http/chat_completions.rs) | 未测 |
| 调度 / 无匹配账号 | 全组在线候选均不支持请求型号时返回 404 | 已编写两账号的拒绝断言。[HTTP 契约](../tests/auth_http/chat_completions.rs) | 未测 |
| 网关 / Chat 出站（同步、流式各 1 项） | 精确映射用于选号；账号对原型号的映射决定出站，客户端收到 Messages 回复，重复请求返回 409 | 已编写合成上游请求、回复和回执断言。[HTTP 契约](../tests/auth_http/chat_completions.rs) | 未测 |
| 网关 / Responses 出站（同步、流式各 1 项） | 家族配置决定选号；无账号匹配时用分组目标发起流式请求，客户端可得到完整 JSON 或 Messages 增量并看到真实出站端点 | 已编写合成上游及回执断言。[HTTP 契约](../tests/auth_http/chat_completions.rs) | 未测 |
| SQLite / 0276 升级 | 旧第三方回执的端点、缓存和幂等标记保留 | 升级契约已编写，历史用量视图静态比对一致。[升级契约](../tests/session_upgrade.rs) | 行为未测 |

本轮静态检查共 5 项，已完成 5 项、未完成 0 项，完成率 100.0%。运行 `cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets --locked -j 4 -- -D warnings` 及加 `--all-features` 的配置，均通过。运行 `bash scripts/check-ui-scope.sh ../EasySub2api`，98 个视图和 247 个组件缺失或空文件为 0。比对 SQLite 0276、0277 的 native_usage_history 视图定义，两者一致。功能用例及升级行为留待本地 Docker 执行。

下一轮继续 OpenAI API Key 的多轮 Responses 会话及关联缓存；OAuth 账号、Grok 和其余模块列在全量验收范围内。

**0695 · 用户 Key / Messages 经 Responses 账号与 SQLite 升级**

本批 Docker 验收共 7 项，已通过 0 项，未完成 7 项，完成率 0.0%。下表前两行分别涵盖 2、4 个 HTTP 场景，第三行另含 1 个升级场景。

| 计划（模块与子模块） | 预期 | 实际与复现依据 | 状态 |
| --- | --- | --- | --- |
| 网关 / 同步及流式转发 | 两种客户端均可向 Responses 账号发送带历史签名和工具调用的请求；回复按原型号、工具 ID 和缓存分项返回 | DeepSeek 合成账号契约已编写，覆盖空 output 重建、顶层 usage、Read 参数清洗、一次扣费及重复请求。[HTTP 契约](../tests/auth_http/chat_completions.rs) | 未测 |
| 网关 / 断流与缺失用量 | 缺终态或终态缺用量时，同步返回错误，已开流的客户端收到 Messages 错误；回执待核，流水为零 | 两种异常在两种客户端模式均已编写断言。[HTTP 契约](../tests/auth_http/chat_completions.rs) | 未测 |
| SQLite / 0275 升级 | 既有 Messages 经 Chat 回执的端点、缓存及幂等标记保留 | 两版用量视图定义静态比对一致，已编写升级前后查询对比。[升级契约](../tests/session_upgrade.rs) | 视图静态核对通过，升级未测 |
| Rust / 工作区静态检查 | 格式、默认与全部特性均通过 | `cargo fmt --all -- --check` 通过。Clippy 增量缓存写入一度失败，关闭增量编译后，`cargo clippy --workspace --all-targets --locked -j 4 -- -D warnings` 与加 `--all-features` 的配置均通过 | 通过（静态） |
| HTTP / 注册清单 | 比对固定上游的 759 个方法与路径模板 | 复用阶段 0089 的固定版 Go 注册清单，调用当前 Rust 路由元数据示例；默认匹配 429 项，合并配置后匹配 433 项、未匹配 326 项，覆盖率 57.0%。[复现脚本](../scripts/check-http-scope.py) | 注册清点完成，行为待验 |
| 前端 / 文件范围 | 固定版本全部视图及组件仍在 | `bash scripts/check-ui-scope.sh ../EasySub2api` 检查 98 个视图、247 个组件，缺失或空文件为 0 | 通过（静态） |

下一轮实施 OpenAI 分组的 Messages 派发。全量重构后在本地 Docker 执行上述用例，逐轮记录结果与复现依据。

**0694 · 用户 Key / Messages 经 Chat 账号，数据库 / 回执升级**

| 模块与场景 | 预期 | 实际与复现依据 | 状态 |
| --- | --- | --- | --- |
| 用户 Key / 智谱 Chat 协议同步回复 | 按用户别名回包，推理与函数分块，工具历史 ID 配对，缓存与实付归属正确 | 已编写本地合成账号的 HTTP 请求、回复与回执断言。[入口契约](../tests/auth_http/chat_completions.rs) | 未测 |
| 用户 Key / 流式并行函数调用 | 工具名晚于参数时保留片段，每个调用各自收尾；最终用量拆出缓存，发送 Messages 终止事件 | 已编写分片及回执断言，待 Docker 执行。[入口契约](../tests/auth_http/chat_completions.rs) | 未测 |
| 数据库 / 0274 → 0275 | 既有原生 Messages 回执保留真实端点、原幂等标记和两类缓存写入数 | 已静态比对两个版本用量视图的定义，完全一致。升级和标记不可变断言已编写。[升级契约](../tests/session_upgrade.rs) | 视图静态核对通过；升级未测 |
| 网关 / 幂等和末尾用量 | 重复请求返回 409，同一回执只扣一次；最后一段输出缺少对应计量时保留待核回执 | 合成上游覆盖先报用量后继续输出的流，断言错误事件、回执状态与费用。[HTTP 契约](../tests/auth_http/chat_completions.rs) | 未测 |
| Rust / 格式与静态检查 | 工作区与契约代码编译通过 | `cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets --locked -j 4 -- -D warnings` 及加 `--all-features` 的检查均通过 | 通过（静态） |
| 前端 / 文件范围 | 原固定版本页面和组件均存在 | `bash scripts/check-ui-scope.sh ../EasySub2api` 核对 98 个视图及 247 个组件，缺失或空文件为 0 | 通过（静态） |

下一轮实施覆盖 Messages 到 Responses 的分流、计量和回包。全量重构完成后，还须在本地 Docker 验证不同账号协议、出错重试、已输出后断流与钱包对账。

**0693 · 用户 Key / 第三方原生 Messages，数据库 / 回执端点**

| 模块及场景 | 预期 | 本轮实际结果及复现依据 | 状态 |
| --- | --- | --- | --- |
| 存储 / 回执插入与视图 | SQL 参数逐项绑定，旧入站、出站和缓存列保留 | 静态核对 48 列、48 个值，其中 47 个绑定参数。移除新增的入站判断后，视图定义与 0273 一致。[受理](../src/personal_keys/gateway/messages.rs) · [DDL](../migrations/0274_provider_messages.sql) | 通过（静态） |
| Rust / 工作区与契约编译 | 格式检查通过，默认与全部特性无 Clippy 告警 | `cargo fmt --all -- --check` 和 `cargo clippy --workspace --all-targets --locked -j 4 -- -D warnings` 通过，增加 `--all-features` 后通过。契约已编译，未执行 | 通过（静态） |
| 界面 / 页面文件范围 | 固定上游页面和组件均存在 | `bash scripts/check-ui-scope.sh ../EasySub2api` 核对 98 个视图、247 个组件，缺失或空文件为 0 | 通过（静态） |
| 用户 Key / 智谱同步、流式与复合分组权限 | 同步保留上游型号；流中保留自定义字段；保留历史签名、修复工具 schema、正确归集缓存、重复幂等键返回 409；未获授权的复合组返回 403；上游输出中断时返回 SSE 错误并保留待核回执 | 已编写合成上游与回执断言，待执行。[HTTP 契约](../tests/auth_http/chat_completions.rs) | 未测 |
| 数据库 / 0273 升级 | 既有 Responses 调用的入站、Messages 出站与缓存桶保留，历史行拒绝修改入口标记 | 已编写升级契约，待执行。[数据库契约](../tests/session_upgrade.rs) | 未测 |

下一轮实施覆盖 Messages 到 Chat 的协议转换。全量实现后在本地 Docker 逐项记录实际响应、回执、实付与复现依据，并覆盖上游断流和客户端取消。

**0692 · 用户 Key / 原生 Messages 模型与用量，数据库 / 回执升级**

| 模块及场景 | 预期 | 本轮实际结果及复现依据 | 状态 |
| --- | --- | --- | --- |
| 模型与用量 / 核对固定版价格文件 | Rust 输入及输出上限逐项一致，SQLite 允许对应缓存数 | 已比对全部 26 个 Claude ID，12 个百万输入 ID 与 0273 约束一致；用量视图定义与 0272 相同。[上游数据](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/resources/model-pricing/model_prices_and_context_window.json) · [Rust 型号表](../src/personal_keys/gateway/messages/models.rs) | 通过（静态） |
| Rust 工程 / 格式与全部目标 | 两种特性配置均能编译，含新契约用例 | `cargo fmt --all -- --check`、`CARGO_TARGET_DIR=.cache/rust-check cargo clippy --workspace --all-targets --locked -j 4 -- -D warnings` 及其 `--all-features` 版本均退出 0 | 通过（静态） |
| 前端 / 固定版文件范围 | 既有视图与组件保留 | `bash scripts/check-ui-scope.sh ../EasySub2api` 报告 98 个视图、247 个组件，缺失或空文件 0 | 通过（静态） |
| 用户 Key / 同步与流式 Messages | 超出输出上限返回 400；Haiku 5.5 在 100,000 和 100,001 输入 Token 处分别按原价及五倍价结算；Sonnet 4.6 保存 900,000 缓存读取；原客户端 Beta 头到达账号 | 合成上游及回执断言已编写。[HTTP 契约](../tests/auth_http/messages.rs) | 未测 |
| 钱包 / 中断后恢复；数据库 / 0272 升级 | 日期名回包按冻结价格只扣费一次；已有缓存桶逐项保留，超额计数写入失败 | 已编写中断恢复与升级契约。[钱包契约](../tests/auth_http/messages.rs) · [数据库契约](../tests/session_upgrade.rs) | 未测 |

下一批接入其他平台 Messages 原生出站。全量实现后在 Docker 分别核对实际传输、计费、权限、升级和备份恢复，并逐轮追加复现结果。

**0691 · 原生 Responses / OpenAI API Key 客户端工具（开发阶段）**

| 模块及场景 | 计划与预期 | 本轮结果与复现依据 | 状态 |
| --- | --- | --- | --- |
| 网关 / Rust 静态检查 | 格式符合规范，默认和全特性编译全部目标 | `cargo fmt --all -- --check`、`CARGO_TARGET_DIR=.cache/rust-check cargo clippy --workspace --all-targets --locked -j 4 -- -D warnings` 及其 `--all-features` 版本均退出 0 | 通过 |
| 页面 / 文件范围 | 对齐固定上游视图和组件 | 98 个视图、247 个组件，缺失或空文件 0。运行 `bash scripts/check-ui-scope.sh ../EasySub2api` | 通过 |
| 账号管理 / 透传，用户 Key / 同步 Responses | 开关决定是否转换；JSON 与上游 SSE 聚合回复恢复客户端名称、ID 和参数 | 已编写使用原账号 API 的契约，含结构化工具结果、仅命名空间及关闭开关的请求。[HTTP 契约](../tests/auth_http/responses_http.rs) | 未测 |
| 用户 Key / 流式工具，管理员 / 用量回执 | 交错调用保持正确归属，事件名和序号连续；完成时按实际用量结算，断流后保持原 ID 并留待对账 | 已编写合成上游交错发出三种调用及缺少终态的入口用例。[HTTP 契约](../tests/auth_http/responses_http.rs) | 未测 |

下一轮开发继续 Messages 入站和其余功能。全量实现后在 Docker 按账号设置、同步调用、流式调用、断流与用量回执逐项记录实际结果。

**0690 · 用户 Key / 流式 Responses 经 Messages 账号（开发阶段）**

| 本轮计划与预期 | 实际结果 | 状态与复现依据 |
| --- | --- | --- |
| Rust 格式、默认及全特性 Clippy，编译全部目标 | 格式、默认及全特性 Clippy 均退出 0 | 通过。 `cargo fmt --all -- --check`、`CARGO_TARGET_DIR=.cache/rust-check cargo clippy --workspace --all-targets --locked -j 4 -- -D warnings` 及其 `--all-features` 版本 |
| 核对上游界面文件范围 | 98 个视图、247 个组件，缺失或空文件 0 | 通过。 `bash scripts/check-ui-scope.sh ../EasySub2api` |
| 用户 Key / 两条流式入口，输出项、内容增量、工具与截断收尾可由原客户端消费 | 已编写 OpenCode 合成账号契约，检查事件顺序、连续序号、稳定 ID、最终输出、用量及出站端点，同时覆盖带停止原因及用量的自然 EOF | 未测。[HTTP 契约](../tests/auth_http/chat_completions.rs) |
| 用户 Key / 文本分块、推理、命名空间和搜索工具，仅向相应工具发参数事件 | 已编写多个文本 part、不同输出类型切换、命名空间名还原、搜索参数、已发部分数据后的大小超限用例 | 未测。[事件契约](../src/personal_keys/gateway/responses_ws/http/chat/responses/messages_stream/tests.rs) |
| 计费 / 客户端断开后按末次计量结算，重放返回 409；上游断流产生带原 ID 的失败事件并保留待核回执 | 已编写用信号控制上游收尾、查询回执和扣款次数的入口用例 | 未测。[断开与重放](../tests/auth_http/chat_completions.rs) |

下一轮开发覆盖 OpenAI API Key 原生 Responses 上游的客户端工具适配。各功能的执行结果、迁移演练及最终报告在全量重构后补录。

**0689 · 用户 Key / 同步 Responses 经 Messages 账号（开发阶段）**

| 本轮计划与预期 | 实际结果 | 状态与复现依据 |
| --- | --- | --- |
| Rust 格式与默认、全特性 Clippy，包含所有契约目标 | 格式检查、默认及全特性 Clippy 均退出 0 | 通过。 `cargo fmt --all -- --check`、`CARGO_TARGET_DIR=.cache/rust-check cargo clippy --workspace --all-targets --locked -j 4 -- -D warnings` 及其 `--all-features` 版本 |
| 界面范围核对，保留固定上游视图与组件 | 98 个视图、247 个组件，缺失或空文件 0 | 通过。 `bash scripts/check-ui-scope.sh ../EasySub2api` |
| 用户 Key / 两条同步入口，恢复模型别名、文本、工具和截断原因；用量详情区分端点与缓存 | 已编写合成 OpenCode 账号的原入口用例，同时断言未覆盖末次输出的计量保留待核记录 | 未测。[HTTP 契约](../tests/auth_http/chat_completions.rs) |
| 用户 Key / 搜索发现和历史工具结果，转换成按调用 ID 配对的 Messages 内容块 | 已编写历史搜索、发现自定义工具及后续选择的契约 | 未测。[工具历史](../src/personal_keys/gateway/responses_ws/http/response_input/native.rs) |
| 数据库 / 0271 升级，保留旧出站协议及实际缓存时长并拒绝修改已计量回执 | 已编写旧 Responses 转 Chat、旧 Chat 转 Messages 回执升级契约 | 未测。[升级用例](../tests/session_upgrade.rs) |

下一轮开发覆盖流式 Responses 经 Messages 账号。全量功能测试、各供应商入口和旧数据迁移演练待全部模块实现后进行。

**0688 · 用户 API Key / Responses 客户端工具搜索（开发阶段）**

| 本轮计划与预期 | 实际结果 | 状态与复现依据 |
| --- | --- | --- |
| Rust 格式与契约编译，默认及全特性零警告 | 格式检查、默认及全特性 Clippy 均退出 0 | 通过。 `cargo fmt --all -- --check`、`CARGO_TARGET_DIR=.cache/rust-check cargo clippy --workspace --all-targets --locked -j 4 -- -D warnings` 及其 `--all-features` 版本 |
| 页面范围，保留上游视图与组件 | 已核对 98 个视图、247 个组件，缺失或空文件 0 | 通过。 `bash scripts/check-ui-scope.sh ../EasySub2api` |
| 用户 Key / 同步及流式工具搜索，返回 client 执行项并接受下一轮结果 | 已编写两条入口的合成账号用例，覆盖指定工具、工具名晚到、同步后续请求、重复发现及冲突 | 未测。[HTTP 契约](../tests/auth_http/responses_http.rs) |
| 用户 Key / 发现范围和历史参数，跳过无效状态、识别同名异义并保留有效输入 | 已编写缺省状态、失败与 null、命名空间部分重复、简写、参数与输出优先级用例 | 未测。[发现规则](../src/personal_keys/gateway/responses_ws/http/response_input/discoveries.rs) · [历史参数](../src/personal_keys/gateway/responses_ws/http/response_input.rs) |

下一轮开发覆盖 Responses 经 Messages 账号。逐功能测试、迁移演练和正式验收报告均待全量实现后执行。

**0687 · 用户 Key / 流式 Responses 经 Chat 账号与命名空间工具（开发阶段）**

| 模块与子模块 | 场景与预期 | 实际结果 | 状态与复现依据 |
| --- | --- | --- | --- |
| Rust / 格式与静态分析 | 默认及全特性编译所有目标，契约可编译，Clippy 零警告 | 最终格式、默认及全特性 Clippy 均退出 0 | 通过。cargo fmt --all -- --check；CARGO_TARGET_DIR=.cache/rust-check cargo clippy --workspace --all-targets --locked -j 4 -- -D warnings 及其 --all-features 版本 |
| 用户 Key / 流式文本与工具 | 原客户端收到顺序事件、稳定的输出项 ID、纯推理回退文本、交错工具参数、截断原因和用量 | 已编写合成智谱 Chat 账号的 Responses HTTP 用例，包含有结束标记及自然 EOF 的回复 | 未测。[HTTP 契约](../tests/auth_http/responses_http.rs) |
| 计费 / 客户端断开、上游断流与重放 | 客户端断开仍按最终计量结算，重放同一幂等键返回 409；缺失或过早的用量、响应 ID 冲突或非正常收尾保留待核 | 契约用信号控制客户端断开与供应商收尾的先后，查询回执及对应钱包扣款。已编写另外四种失败场景 | 未测。[断开与账务用例](../tests/auth_http/responses_http.rs) |
| 客户端工具 / 附加声明及命名空间 | 顶层及 additional_tools 声明进入 Chat 请求，返回调用还原 namespace；长名与历史调用一致，撞名返回 400 | 已编写原 HTTP 入口与转换用例，覆盖重复声明、UTF-8 长名及两种撞名声明顺序 | 未测。[工具契约](../src/personal_keys/gateway/responses_ws/http/response_input.rs) |
| UI / 页面文件范围 | 固定上游视图和组件齐全 | 98 个视图、247 个组件，缺失或空文件 0 | 通过。bash scripts/check-ui-scope.sh ../EasySub2api |

下一轮开发对照固定上游处理客户端工具搜索及发现结果，再接入 Messages 出站。完整重构后在本地 Docker 通过用户入口运行上述场景，并对路由、实际金额和两类迁移逐项留证。

**0686 · 用户 Key / 同步 Responses 经 Chat 账号转发（开发阶段）**

| 模块与子模块 | 计划与预期 | 实际结果 | 状态与复现依据 |
| --- | --- | --- | --- |
| Rust / 格式、默认与全特性编译 | 编译所有目标、包括新增入口和迁移用例，Clippy 零警告 | 三项最终退出 0 | 通过。cargo fmt --all -- --check、cargo clippy --workspace --all-targets --locked -j 4 -- -D warnings 及其 --all-features 版本 |
| 用户 Key / 同步协议转换 | 智谱 Chat 账号收到 messages、已映射型号和输出上限；原 Responses 客户端得到自己的模型名、推理、文本和自定义工具输入 | 已编写带 length 截断、零 total_tokens 回退和缓存读取的 HTTP 用例 | 未测。[入口契约](../tests/auth_http/responses_http.rs) |
| 计费 / 缺少用量 | 缺少 usage 时返回服务端错误，保留待核回执；有效用量写入实际端点、平台与金额 | 已编写两种上游回复和数据库断言 | 未测。[回执契约](../tests/auth_http/responses_http.rs) |
| 迁移 / 0270 升级 | 旧 Chat 回执保持入口与出站，新字段为空；新回执禁止改写出站 | 已增加源库版本和不可变检查；静态核对 INSERT 的 46 个参数与绑定数一致 | 未测。[升级契约](../tests/session_upgrade.rs) · [迁移](../migrations/0271_responses_chat.sql) |
| UI / 页面范围 | 原 Vue 视图与组件齐全 | 98 个视图、247 个组件，缺失或空文件 0 | 通过。bash scripts/check-ui-scope.sh ../EasySub2api |

下轮开发覆盖 Chat 流式回复转换、终止和断线计费。全量实现后，Docker 验收按模块记录成功、失败、未测及复测依据，另行实测两类旧数据迁移。

**0685 · 用户 Key / 第三方原生 Responses HTTP（开发阶段）**

| 模块与子模块 | 计划与预期 | 实际结果 | 状态与复现依据 |
| --- | --- | --- | --- |
| Rust / 格式及全目标编译 | 编译同步、流式、迁移契约并检查警告 | 首次扩展流式计价时发现函数路径错误，修正后默认和全特性 Clippy 及格式检查均退出 0 | 通过。cargo fmt --all -- --check；cargo clippy --workspace --all-targets --locked -j 4 -- -D warnings 及其 --all-features 版本 |
| 用户 Key / 两条 Responses 路径 | 客户端同步或流式请求命中原生协议，保留别名，按实际账号、缓存及费用更新用量 | 已编写四平台合成上游的同步和流式 HTTP 契约，含第三方响应 ID、不同回报型号及 store=false | 未测。[入口用例](../tests/auth_http/responses_http.rs) |
| 流式计费 / 事件归属 | 同一响应可含多种 item_id，响应 ID 改变则拒绝合并计费 | 已编写事件跨帧和同帧身份冲突用例 | 未测。[身份用例](../src/personal_keys/gateway/responses_ws/http/buffered.rs) |
| 迁移 / 0269 升级 | 旧 Chat 回执保留，新增原生 Responses 回执允许绑定真实平台，阻止错误平台 | 已编写迁移前后插入和不可变约束契约 | 未测。[升级用例](../tests/session_upgrade.rs) |
| UI / 页面文件范围 | 对照固定上游清点视图和组件 | 98 个视图、247 个组件，缺失或空文件 0 | 通过。bash scripts/check-ui-scope.sh ../EasySub2api |

后续 Docker 验收将检查直连与复合规则、同步与流式失败回执、断线后扣款次数、导入和降级恢复。逐项保留可复现命令、实际结果和失败后的复测记录。

**0684 · 用户 Key / 国产供应商文本调用与调度（开发阶段）**

| 模块与子模块 | 计划与预期 | 实际 | 状态与复现依据 |
| --- | --- | --- | --- |
| Rust / 全目标静态检查 | 默认、全特性编译所有目标和契约，格式一致、零警告 | 修正契约中的数值类型和时钟 API 后，最终三项均退出 0 | 通过。执行 `cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets --locked -j 4 -- -D warnings` 及其 `--all-features` 版本 |
| 用户 Key / Chat 调用 | 通过别名发起请求，记录映射后型号、实际平台、出站协议、缓存计数和实付金额 | 已编写 Kimi、智谱、MiniMax 原生 Chat 与切换 Messages/Responses 的 HTTP 用例 | 未测。[入口契约](../tests/auth_http/chat_completions.rs) |
| 账号 / 限流与停调 | Kimi 套餐 403 按有效快照停至最早重置，账号保持 active；频控按已知用量区分长短冷却 | 已编写合成上游换号契约、窗口判断用例 | 未测。[窗口用例](../src/accounts/openai_health/cn.rs) |
| 计费 / 套餐与型号 | Kimi 不同窗口有独立上限，MiniMax 官方拼写保留，GLM 免费档与付费档可恢复原费率 | 已编写回执费率、上限用例 | 未测。[计价用例](../src/personal_keys/gateway/tariff.rs) |
| 迁移 / 0268 升级 | 旧 Chat 回执的入口、平台身份及不可变约束保留 | 已将 0268 源库加入升级契约 | 未测。[升级用例](../tests/session_upgrade.rs) |
| UI / 页面范围 | 对照固定上游清点 Vue 视图与组件 | 98 个视图、247 个组件，缺失或空文件 0 | 通过。bash scripts/check-ui-scope.sh ../EasySub2api |

全量实现后在 Docker 中核验账户模式和协议切换、复合分组、同步与流式取消、重试的单次扣款、旧包导入与运行中的窗口恢复。每轮按项记录实际结果和复现依据。

**0683 · 账号管理 / Coding Plan 滚动用量（开发阶段）**

| 模块与子模块 | 计划与预期 | 实际 | 状态与复现依据 |
| --- | --- | --- | --- |
| Rust / 格式与静态分析 | 全部目标默认、全特性编译与 Clippy 均无警告 | 三项退出 0，新增 HTTP 和解析用例已编译 | 通过。执行 `cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets --locked -j 4 -- -D warnings` 及其 `--all-features` 版本 |
| 账号 / 配额刷新 | 管理员可以刷新，普通用户被拒；两个窗口换为月窗，之后的错误保留月窗 | 已编写合成 OpenCode HTTP 契约，包含账号创建、刷新、读取详情 | 未测。[入口用例](../tests/auth_http/account_connection.rs) |
| 账号 / 供应商窗口 | Kimi 同时保留最高月使用率与最晚重置时间，智谱按 unit 区分窗口，MiniMax 跳过未启用周限额 | 已编写窗口和智谱项目请求头用例 | 未测。解析用例（旧路径 `src/accounts/cn_balance/quota/tests.rs`） |
| 后台 / 巡检 | 原开关控制刷新，每轮最多四个并发，活动套餐账号暂停调度后仍可更新快照 | 已接入任务和预算计算，尚无运行数据 | 未测。任务（旧路径 `src/accounts/cn_balance/scheduler.rs`） |
| 迁移 / 旧窗口 | 导入后按原字段显示，失败保留有效值 | 尚未运行旧库或旧账号包演练 | 未测。[迁移记录](migration-report.md) |
| UI / 页面文件 | 核对固定提交 | 98 个视图、247 个组件，缺失或空文件 0 | 通过。bash scripts/check-ui-scope.sh ../EasySub2api |

后续在全量 Docker 验收时覆盖原页面首次自动刷新、四家成功与失败、并发刷新与账号编辑、受限管理 Key、重启后快照及真实调度。

**0682 · 账号管理 / 按量余额与后台巡检（开发阶段）**

| 模块与子模块 | 计划与预期 | 实际 | 状态与依据 |
| --- | --- | --- | --- |
| Rust / 全目标 | 格式及默认、全特性静态检查通过 | 三项退出 0 | 通过。cargo fmt --all -- --check，cargo clippy --workspace --all-targets --locked -j 4 -- -D warnings 及其 --all-features 版本 |
| UI / 范围 | 固定上游页面、组件齐全 | 98 个视图、247 个组件，缺失或空文件 0 | 通过。bash scripts/check-ui-scope.sh ../EasySub2api |
| 账号 / 手动刷新与权限 | 普通用户被拒，管理员读取多币种，失败保留快照，编辑时旧值不能覆盖 | 已编译合成 HTTP 契约 | 未测。[入口用例](../tests/auth_http/account_connection.rs) |
| 账号 / 周期巡检 | 所有币种均低或上游不可用触发停调，任一币种达到阈值后恢复本任务的停调 | 已编译周期和精度契约 | 未测。周期实现（旧路径 `src/accounts/cn_balance/scheduler.rs`） · 阈值契约（旧路径 `src/accounts/cn_balance/snapshot.rs`） |
| 迁移 / 账号旧快照 | 可读旧币种，剔除混入其中的账号凭据 | 已编译脱敏投影用例，未导入旧包 | 未测。快照契约（旧路径 `src/accounts/cn_balance/snapshot.rs`） |

下一步接入套餐账号的配额窗口。完整重构后在 Docker 复核真实页面、受限管理 Key、凭据轮换及其他原因停调时的竞态，分别演练旧库和账号包。

**0681 · Chat 转发到 Messages、MiniMax 文本与缓存计费（开发阶段）**

| 模块与子模块 | 本轮计划与预期 | 实际结果 | 状态与复现依据 |
| --- | --- | --- | --- |
| Rust / 编译与静态检查 | 默认特性及全特性涵盖所有目标、零警告 | 格式与两组 Clippy 最终均退出 0，新增契约已编译 | 通过。执行 `cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets --locked -j 4 -- -D warnings` 及加 `--all-features` 的同一命令 |
| 前端 / 页面与导航范围 | 对照固定上游检查 Vue 文件 | 98 个视图、247 个组件，缺失或空文件为 0 | 通过。`bash scripts/check-ui-scope.sh ../EasySub2api` |
| 用户 Key / OpenCode 同步与流式 | M3 输入 4、缓存读取 2、写入 3、输出 1；预期 Chat 总输入 9、基础费 0.00000504，钱包及 OpenCode 额度归属一致 | 已写请求头、会话、端点、用量详情及流终止断言 | 未测。[入口契约](../tests/auth_http/chat_completions.rs) |
| 用户 Key / 工具历史与推理 | 保留顺序和成对结果，根联合工具 schema 保留公共必填字段，回包拼接工具参数 | 已按固定 Go 转换器调整 required 顺序，已写请求和事件断言 | 未测。[请求](../src/personal_keys/gateway/responses_ws/http/anthropic_chat/request.rs) · [工具 schema](../src/personal_keys/gateway/responses_ws/http/anthropic_chat/schema.rs) |
| 计费 / 客户与账号成本 | 缓存写入总量 4、原始 5m/1h 为 2/6 时应按 1/3 计费；恢复报价后单价 3/7 对应写入费 24 | 已补两档原始计数、报价和恢复断言，写入与最终计量在同一事务 | 未测。[分组价格](../src/personal_keys/gateway/tariff/group_tests.rs) · [账号统计价格](../src/personal_keys/gateway/tariff/account_stats.rs) |
| 用户 Key / 中断与重试 | 客户端先关闭时在上游结束后仅扣一次；上游缺少终止事件时回执待核、无成功结束帧 | 已写阻塞合成上游、断开响应、唤醒上游、查账和重复幂等请求的断言 | 未测。[中断契约](../tests/auth_http/chat_completions.rs) |
| 管理员账号 / DeepSeek 自定义地址及 Bearer | 实际请求进入配置的 Messages 路径，只注入上游凭据；带 stop_reason 的末帧允许 EOF | 已写原账号创建入口及余额归属断言 | 未测。[DeepSeek 契约](../tests/auth_http/chat_completions.rs) |
| SQLite / 0266、0267 升级至 0268 | 保留旧 Chat 平台和端点并拒绝修改；新字段默认零 | 已编译升级用例，本轮未执行数据库迁移 | 未测。[升级契约](../tests/session_upgrade.rs) |

下一项为账号列表的供应商余额探测与恢复。Docker 逐模块验收、真实前端操作、两类旧格式导入及恢复对账均待全量重构后执行。

**0680 · OpenCode Chat 文本出站（开发阶段）**

| 模块与子模块 | 本轮计划及预期 | 实际结果 | 状态与复现依据 |
| --- | --- | --- | --- |
| 工程 / Rust 格式与静态检查 | 默认及全特性编译所有目标，含新增契约 | 首次新增工具历史断言使用 unwrap，网关错误类型缺少 Debug。调整断言后，最终格式检查和两组 Clippy 均退出 0 | 通过。执行 `cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets --locked -j 4 -- -D warnings` 和追加 `--all-features` 的版本 |
| 前端 / 原页面范围 | 原视图和组件齐全 | 核对 98 个视图、247 个组件，缺失或空文件为 0 | 通过。[范围检查](../scripts/check-ui-scope.sh) |
| 用户 Key / 协议、会话与额度 | 同一账号按模型选出站地址；原生 Chat 与 Responses 输入得到 Chat 回复。4 个输入、1 个输出时，GLM-5.3 预期实付 0.00000720，GPT-4.1-mini 为 0.00000320，DeepSeek Flash 为 0.00000154 或峰时 0.00000308。累计值记入 OpenCode | 已编译合成上游、端点、消息角色、会话头、回执和平台额度断言。尚无服务运行结果 | 未测。[入口及账务契约](../tests/auth_http/chat_completions.rs) |
| 输入转换 / 工具历史 | 并行调用按原顺序配对结果；顺序调用保留独立助理轮次；重复回复取最后一条，孤立调用与回复移除 | 源码核对时发现两次连续执行的工具可能被合为一轮，已修正并编译回归用例 | 未测。[工具历史契约](../src/personal_keys/gateway/responses_ws/http/response_input.rs) |
| 调度 / 窗口与临时停调 | 达阈值选最晚有效重置点；429 按最早有效快照恢复；402 临时停调 | 已编译阈值选择断言。429、402 的持久状态及换号仍待端到端验收 | 未测。[主动阈值](../src/accounts/scheduling_threshold.rs) · [429 处理](../src/accounts/openai_health/quota.rs) |
| SQLite / 0266 → 0267 | 保留已有 DeepSeek 待决回执的状态、平台及端点，拒绝修改其平台 | 已编译升级契约，尚未启动数据库演练 | 未测。[升级契约](../tests/session_upgrade.rs) |

下一阶段接入 Anthropic 出站。全量实现后按原功能分别执行本地 Docker 测试，覆盖 Go 与 Zen、直连与复合分组、401/402/429、SSE 取消、换号后只扣一次及两类旧格式导入对账。

**0679 · DeepSeek Chat 接入（开发阶段）**

| 模块与子模块 | 本轮计划与预期 | 实际结果 | 状态与复现依据 |
| --- | --- | --- | --- |
| 工程 / Rust 静态检查 | 默认及全特性目标零警告，格式一致 | 初次全特性 Clippy 报告策略字段判断可简化，修改后默认及全特性 Clippy 均成功，格式检查通过 | 通过。执行 `cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets --locked -j 4 -- -D warnings` 及加 `--all-features` 的版本 |
| 前端 / 页面范围 | 上游视图、组件文件齐全 | 98 个视图、247 个组件，缺失或空文件 0 | 通过。`bash scripts/check-ui-scope.sh ../EasySub2api` |
| 用户 Key / DeepSeek Chat | 直连 Chat 使用规范型号；余额不足临时停调后换号；复合分组使用 Responses 出站并选中正确平台 | 已编写并编译入口断言，尚无服务运行结果 | 未测。[入口契约](../tests/auth_http/chat_completions.rs) |
| 用量 / 平台额度与缓存 | 100 个输入中 80 个缓存命中、2 个输出，Pro 账单按固定上游费率为 0.00001892 或峰时 0.00003784；只累计 DeepSeek 平台额度 | 已编译费用、账号和用量断言 | 未测。[账务契约](../tests/auth_http/chat_completions.rs) |
| 迁移 / 旧回执恢复 | 0265 中的待结算记录升级后维持原归属，重复恢复仅扣一次 | 已编译升级契约，已静态核对新回执 INSERT 的列数和绑定数 | 未测。[升级契约](../tests/session_upgrade.rs) |

后续计划先接入 OpenCode 及其余上游协议。完整重构结束后，首轮 Docker 测试应分别记录同步、流式、跨账号重选、额度及迁移恢复的实际响应与账务差额。

**0678 · Chat → Responses（开发阶段）**

| 模块与子模块 | 场景及预期 | 实际结果 | 状态与复现依据 |
| --- | --- | --- | --- |
| 工程 / 静态检查 | 默认和全特性目标可编译，原 Vue 文件齐全 | Rust 格式、两套 Clippy 及 UI 范围检查通过，98 个视图、247 个组件，空文件或缺失 0 | 通过。执行 `cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets --locked -j 4 -- -D warnings` 及加 `--all-features` 的版本、`bash scripts/check-ui-scope.sh ../EasySub2api` |
| 用户 Key / 同步与 SSE | 未探测账号走 Responses；返回 Chat JSON 或数据块，按需附用量，输入 10、输出 2 时每笔实付 0.00000720 | 已编译账号、上游请求及账务断言；尚无运行结果 | 未测。[HTTP 契约](../tests/auth_http/chat_completions.rs) |
| 账号管理 / 混合协议换号 | 优先账号原生 Chat 返回 502，下一账号走 Responses；同一 ID 扣一次，再次提交返回 409 | 已编译双端点、回执及钱包流水断言 | 未测。[换号契约](../tests/auth_http/chat_completions.rs) |
| 转换 / 会话与工具 | 旧函数名按顺序与结果配对；后续用户消息不改变自动缓存会话；不同 Key 的会话隔离；Codex 提升 system 文本时保留 JSON 模式所需的输入 | 已编写并编译合成契约 | 未测。[函数历史](../src/personal_keys/gateway/responses_ws/http/chat_bridge/request.rs) · [会话](../src/personal_keys/gateway/responses_ws/http/chat_bridge/cache.rs) · [OAuth](../src/personal_keys/gateway/responses_ws/http/oauth.rs) |

下一轮功能验收将在全量实现后执行。除以上场景外，还需覆盖上游终止事件缺失、部分输出后失败、取消后的计量与恢复、OAuth 刷新和复合分组选路。

**0677 · 原生 Chat Completions（开发阶段）**

| 模块与子模块 | 本轮计划及预期 | 实际结果 | 状态与复现依据 |
| --- | --- | --- | --- |
| 工程 / 编译及静态检查 | 默认及全特性目标可编译，原 Vue 文件齐全 | Rust 格式、两套 Clippy 和 UI 范围检查通过。98 个视图、247 个组件，缺失或空文件 0。回执 INSERT 共 45 列，44 个参数与一个固定状态 | 通过。运行 `cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets --locked -j 4 -- -D warnings`、同命令加 `--all-features`、`bash scripts/check-ui-scope.sh ../EasySub2api` |
| 用户 Key / 同步与流式 Chat | 两个原端点、版本化上游地址、流选项保留、请求头隔离、重复 ID 拒绝 | 已编写并编译合成账号契约，等待 Docker 执行 | 未测。[HTTP 契约](../tests/auth_http/chat_completions.rs) |
| 计费及用量 / 缓存与最终用量 | 两份流式用量取最后一份；普通输入 8、缓存读取 2、输出 2，预计每笔实付 0.00000660；详情显示 Chat 端点 | 已编译金额、Token 数、端点断言 | 未测。[用量断言](../tests/auth_http/chat_completions.rs) |
| 数据库 / 升级回执 | 从 0264 恢复旧回执，两次恢复只扣一次，旧端点仍为 Messages | 已编译升级契约 | 未测。[升级用例](../tests/session_upgrade.rs) |

后续开发接入默认 Responses 桥接。Docker 首轮应覆盖强制 Chat 与自动探测两种选号、同步、SSE 和费用，再验证断连后的结算、空流换号、大请求静默拒绝、服务重启恢复以及两类旧数据导入。

**0676 · 分组动态优惠（开发阶段）**

| 模块与子模块 | 本轮计划及预期 | 实际结果 | 状态和复现依据 |
| --- | --- | --- | --- |
| 工程 / 静态检查 | Rust 格式和默认、全特性目标可编译，Vue 文件齐全 | fmt、默认和全特性 Clippy 均退出 0；98 个视图、247 个组件，缺失或空文件 0；回执 INSERT 有 44 列、43 个绑定和一个固定状态 | 通过。运行 `cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets --locked -j 4 -- -D warnings` 及其 `--all-features` 版本、`bash scripts/check-ui-scope.sh ../EasySub2api`。[回执写入](../src/personal_keys/gateway/messages.rs) |
| 分组管理 / 保存规则 | 创建、更新、清空、空值保留、旧字段归一、权限及整笔回滚 | 已写 HTTP 契约，包含替换后导入等级引用的范围 | 未测。[分组契约](../tests/auth_http/admin_groups.rs) |
| 用户 Key / Messages | 旧额度按用户独立；同系数按 ID 排序；事务中断后修改配置；并发恢复只扣一次 | 样本基价 0.000006，剩余个人额度 0.000003，五折，预期从赠金扣 0.00000450，最终倍率 0.75 | 未测。[Messages 契约](../tests/auth_http/messages.rs) |
| 原生网关 / HTTP 与 WebSocket | HTTP 换号复用规则，WS 新回合重选，订阅不占个人优惠额；免费 Priority 按 Standard 计算客户折扣 | 已编写回执、流水、账号费用与用量明细断言 | 未测。[Responses HTTP](../tests/auth_http/responses_http.rs) · [WebSocket](../tests/auth_http/composite_ws.rs) |
| 迁移 / 0263 → 0264 | 旧回执无折扣快照，恢复沿用原价，重复恢复不重复扣款 | 已编写升级契约 | 未测。[升级契约](../tests/session_upgrade.rs) |

功能测试和 Docker 验收按全量实现后执行。届时每轮追加计划、预期、实际、逐项状态、复现依据及下一轮计划；失败复测关联原记录。

**0675 · 订阅 Key / 原生付费文本（开发阶段）**

| 模块与子模块 | 场景及预期 | 实际结果 | 状态与复现依据 |
| --- | --- | --- | --- |
| 工程 / 静态检查 | 所有 Rust 目标及新增契约可编译，原页面范围完整 | fmt、默认与全特性 Clippy 均退出 0，含新增契约用例。页面范围脚本核对 98 个视图、247 个组件，缺失或空文件为 0 | 通过。执行 `cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets --locked -j 4 -- -D warnings`，全特性追加 `--all-features`。[范围脚本](../scripts/check-ui-scope.sh) |
| SQLite / 0263 | 新回执写入列和绑定参数对应，历史视图保留现有字段 | 静态核对 43 列、42 个绑定参数及固定状态值，已对比 0262 的视图定义 | 通过（源码核对）。[迁移](../migrations/0263_subscription_usage.sql) |
| 订阅 / Messages 和钱包隔离 | 钱包为零时从有效订阅消费，重复请求仅结算一次。到期拒绝，替换后用新订阅受理新请求 | 已编写 HTTP 契约 | 未测。[Messages](../tests/auth_http/messages.rs) |
| 订阅 / 中断与并发恢复 | 在事务末尾中断，原订阅失效时保留回执。恢复同一订阅并发重跑，两笔独立回执各入账一次 | 已编写回滚、重新打开数据库、并发恢复及三项周期计数断言 | 未测。[恢复用例](../tests/auth_http/messages.rs) |
| 计费 / 舍入、用量页和对账 | 0.0000000006 应记零，0.000000015 应记 0.00000002，原累计值末两位保留。两种角色可筛选订阅记录 | 已编写费用、费用明细、筛选和账务流水断言 | 未测。[小额费用契约](../tests/auth_http/messages.rs) |
| 订阅 / Responses HTTP 与 WS | 同步和 SSE 回执归入订阅。同一 WS 连接更换订阅后，每回合按当时有效的订阅结算 | 已编写模拟上游及账单断言 | 未测。[HTTP](../tests/auth_http/responses_http.rs) · [WS](../tests/auth_http/composite_ws.rs) |
| 迁移 / 历史钱包回执 | 从 0262 升级后，原分组类型即使变为订阅，旧回执仍按钱包恢复一次 | 已编写上一版本升级契约 | 未测。[升级用例](../tests/session_upgrade.rs) |

下一轮开发继续对齐动态费率。完整实现后在本地 Docker 执行上述用例，并记录实际结果、遗留问题及复测轮次。

**0674 · 原生 Messages / 两款 5.2 型号（开发阶段）**

| 模块与子模块 | 场景及预期 | 实际结果 | 状态与复现依据 |
| --- | --- | --- | --- |
| Rust / 格式与编译 | 所有目标及契约用例通过严格静态检查 | fmt、默认与全特性 Clippy 均退出 0 | 通过。执行 `cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets --locked -j 4 -- -D warnings`，全特性追加 `--all-features` |
| SQLite / 0262 | 四个历史计数原值复制，用量视图定义与 0261 一致 | 已比对两版 SQL 正文 | 通过（源码核对）。[迁移脚本](../migrations/0262_signed_messages_cache_limits.sql) |
| 用户 Key / 同步、流式及历史块 | 越过输出上限返回 400，合法请求携带签名与有数据的历史块。账号透传保留未签名块；供应商拒绝采样组合时只收到一次请求 | 已编译 HTTP 用例，待执行 | 未测。[接口契约](../tests/auth_http/messages.rs) |
| 用量 / 计费 | 两款 5.2 模型各实报输入 3、缓存读 1,048,572、输出 1 时，按样本报价各扣 0.10486020，用量区分同步和流式 | 已编译账单断言，待执行 | 未测。[接口契约](../tests/auth_http/messages.rs) |
| 迁移 / 钱包恢复 | 从 0261 升级保留四项缓存及冻结报价。重复恢复旧 Fable 5.1 回执仅扣一次，样本余额 0.79000000 | 已编译升级用例，待执行 | 未测。[升级契约](../tests/session_upgrade.rs) |

下一轮开发接入订阅付费路径。全量实现后在本地 Docker 执行上述场景，按轮记录实际结果及失败复测。

**0673 · Fable 5 和 5.1 原生 Messages 与 SQLite 缓存计量（开发阶段）**

| 模块与子模块 | 本轮场景与预期 | 实际结果 | 状态与复现依据 |
| --- | --- | --- | --- |
| Rust / 编译与格式 | 默认与全特性均编译所有目标，严格检查警告 | fmt 与两次 Clippy 均退出 0，包含本轮的接口及升级用例 | 通过。cargo fmt --all -- --check；cargo clippy --workspace --all-targets --locked -j 4 -- -D warnings；全特性另加 --all-features |
| 用户 Key / 型号限制 | 两款出站型号的上下文与输出限额对应原 Key 使用说明 | 静态对照固定提交，均为 1,048,576 和 128,000 | 通过（源码核对）。[原控件](https://github.com/AsukaCC/EasySub2api/blob/895bbb145330b837e5bee817749dda7a13326dac/frontend/src/components/keys/UseKeyModal.vue) |
| 数据库 / 0261 | 保留四项历史缓存值及 0260 用量视图 | 已静态核对四项复制表达式，视图定义与 0260 一致 | 通过（源码核对）。[迁移](../migrations/0261_native_messages_cache_limits.sql) |
| 用户 Key / PDF 与同步、流式转发 | 128,001 输出拒绝；128,000 输出受理。实报 210,000 缓存读，按样本价 Fable 5.1 max 扣 0.063009，Fable 5 扣 0.021003 | 已加入接口契约，等待本地 Docker 执行 | 未测。[HTTP](../tests/auth_http/messages.rs) |
| 网关 / 上下文边界 | 输入、输出及缓存合计等于上限时可计费，超一 Token 时拒绝；与回包型号选价共用相同计量上限 | 已加入普通回包及流式计量断言 | 未测。[计量契约](../src/personal_keys/gateway/messages.rs) |
| 钱包 / Fable 中断恢复 | 大额缓存读已计量时中断扣款，调整渠道报价，重复恢复后两次独立请求各扣 0.063009 | 已编译模拟中断、重复恢复和核对每笔扣款的用例 | 未测。[恢复场景](../tests/auth_http/messages.rs) |
| 钱包 / 0260 历史回执 | 两次恢复后四项缓存分别为 1、2、1、1，扣款一笔，余额 0.99999065 | 已加入上一版本升级契约 | 未测。[升级](../tests/session_upgrade.rs) |

下一轮继续对齐 Claude 原生型号的请求参数与历史消息处理。完整功能和迁移报告在全量重构后的 Docker 验收中生成。

**0672 · Fable 5.1 推理等级计费（开发阶段）**

| 模块与场景 | 计划与预期 | 实际结果 | 状态与复现依据 |
| --- | --- | --- | --- |
| Rust / 编译与格式 | 默认及全特性均编译全部目标，严格检查警告 | 两次 Clippy 及 fmt 均退出 0 | 通过。cargo fmt --all -- --check，cargo clippy --workspace --all-targets --locked -j 4 -- -D warnings，全特性另加 --all-features |
| 定价 / 型号拼写 | 与固定 Go 版本的四种拼写及 max 默认倍率一致 | 静态提取并比对，四种拼写及三倍默认值一致 | 通过（源码比对）。[倍率解析](../src/personal_keys/gateway/tariff/group.rs) |
| 渠道 / Messages 回包报价与用户明细 | 相同用量下继承、清空、自定义二倍分别扣 0.00090000、0.00030000、0.00060000，输入分项一致，重放返回 409 | HTTP 与明细契约已编译，未执行 | 未测。[Messages 用例](../tests/auth_http/messages.rs) |
| 渠道 / Responses 请求型号计价 | Fable 5.1 映射到 Mini，显式 max 最终为 xhigh，10 个输入和 2 个输出按常规费率扣 0.00020000 | 请求、出站型号和实际费用断言已编译 | 未测。[Responses 用例](../tests/auth_http/responses_http.rs) |
| 报价 / 分段、按次、恢复 | 命中档、空隙及关闭分段分别按对应费率；按次无默认三倍；序列化后的目录价保留倍率 | 固定用量及名称边界契约已编译 | 未测。[定价契约](../src/personal_keys/gateway/tariff/group_tests.rs) |

下一轮对齐 Fable 5.1 原生出站、模型额度及持久化边界。功能与迁移演练依约排在全量实现后的本地 Docker 验收。

**0671 · 渠道 / DeepSeek 目录价与覆盖（开发阶段）**

| 模块与场景 | 计划及预期 | 实际结果 | 状态及依据 |
| --- | --- | --- | --- |
| 价格目录 / 静态单价 | Flash 与 Pro 的输入、输出、读缓存单价分别比对基础价与两倍高峰价 | 与固定 Git 对象的 12 个数值逐项一致 | 通过（十进制静态比对）。[费率](../src/model_channels/catalog/fallback.rs) |
| Rust / 全目标编译 | 格式及默认、全特性配置的严格 Clippy | 首次编译发现测试中的 JSON Number 与整数类型不匹配，改用显式类型后，fmt 与两种配置的 Clippy 均退出 0，以下用例已编译 | 通过。cargo fmt --all -- --check，cargo clippy --workspace --all-targets --locked -j 4 -- -D warnings，全特性另加 --all-features |
| 价格目录 / 时段边界与实例覆盖 | 核对工作日的开始及结束秒、周末、零价、缓存读与写缓存 | 已编写固定时刻用例 | 未测。[目录契约](../src/model_channels/catalog.rs) |
| Messages 与 Responses / 报价恢复 | 相同用量的 Flash 高峰价为 0.00005748，非高峰价为 0.00002874；读取已序列化的报价仍按原费率计算 | 已覆盖两个协议的报价，以及显式分组与渠道价 | 未测。[报价用例](../src/personal_keys/gateway/tariff/group_tests.rs) |
| 渠道 / Responses HTTP | 对照受理的请求型号、已知回包型号、未知回包及配置后的私有别名。配置别名的预期费为 0.00000420 | 已补充请求与回执断言 | 未测。[HTTP 契约](../tests/auth_http/responses_http.rs) |

下一阶段对齐 Fable 5.1 推理等级的模型专属费率。全量实现后在本地 Docker 执行用例和迁移演练。

**0670 · 渠道回包报价、钱包及用量明细（开发阶段）**

| 模块与子模块 | 本轮计划及预期 | 实际结果 | 状态及复现依据 |
| --- | --- | --- | --- |
| Rust / 全目标编译 | 严格检查默认及全特性配置 | 首轮 Clippy 报 large_enum_variant。将只在回包选价时使用的上下文装箱，重新检查 | 初检失败，复查结果见下文。[受理上下文](../src/personal_keys/gateway/messages.rs) |
| 定价 / 型号识别 | 内置精确键与固定上游初始化的完整映射一致，包括循环注册的型号 | 从固定 Git 对象提取键，80 个互相匹配。价格取值另列功能验收 | 通过（静态）。[精确键](../src/model_channels/catalog/fallback.rs) |
| SQLite / 计量写入 | 两条 UPDATE 的参数数目匹配 | Messages 18 对，Responses 28 对 | 通过（静态）。[Messages](../src/personal_keys/gateway/messages.rs) · [Responses](../src/personal_keys/gateway/responses_ws/paid.rs) |
| 前端 / 页面范围 | 对照上游视图和组件 | 98 个视图、247 个组件，缺失或空文件 0 | 通过（静态）。bash scripts/check-ui-scope.sh ../EasySub2api |
| Messages / 渠道回包报价 | 低价回包扣 0.001，拒绝较高、零价及跨配置来源的回包价，改价后重复恢复仍采用冻结价 | 用例已编译，尚未运行 | 未测。[接口契约](../tests/auth_http/messages.rs) |
| Responses HTTP / 目录价 | 相同用量的 Nano 回包取价 0.00000180，未知型号回退到 Mini 的 0.00000720 | 用例已编译，尚未运行 | 未测。[HTTP 契约](../tests/auth_http/responses_http.rs) |
| Responses WebSocket / 连续回合 | 首回合采用 0.001，下一回合声明冲突则扣基线 0.004 | 用例已编译，尚未运行 | 未测。[WS 契约](../tests/auth_http/composite_ws.rs) |
| 钱包 / 精度与迁移 | 复核比较容差、八位舍入和 0259 旧回执。两次恢复后旧回执只扣 0.1 | 用例已编译，尚未运行 | 未测。[费用边界](../src/personal_keys/gateway/tariff/group_tests.rs) · [升级契约](../tests/session_upgrade.rs) |

下一轮继续处理型号专属费率与其他协议。上述功能及升级后对账安排在全量实现后的本地 Docker 测试。

**0669 · 管理员用量 / 回包型号审计与旧回执恢复**

| 模块与场景 | 计划及预期 | 实际结果 | 状态及复现依据 |
| --- | --- | --- | --- |
| Rust 工程 | 默认和全特性编译全部目标、严格检查警告 | 初次检查发现文档注释位置、闭包生命周期及布尔表达式问题。修正后两次 Clippy 和格式检查退出码均为 0 | 通过。cargo fmt --all -- --check，cargo clippy --workspace --all-targets --locked -j 4 -- -D warnings，全特性另加 --all-features |
| SQLite 计量更新 | 查询占位符与绑定数量一致 | Messages 为 17 对，Responses 为 27 对 | 通过（源码核对）。[Messages](../src/personal_keys/gateway/messages.rs) · [Responses](../src/personal_keys/gateway/responses_ws/paid.rs) |
| 管理员用量 / 中断的 Messages 流 | 两个声明保留首个，按请求 ID 筛选型号差异时返回该记录 | 编译了 SQL 回执及管理员接口断言，待运行 | 未测。[接口契约](../tests/auth_http/messages.rs) |
| Responses / 流式文本 | 终止事件覆盖早期声明，冲突与最终型号匹配分别记录 | 编译了回执字段断言，待运行 | 未测。[流式契约](../tests/auth_http/responses_http.rs) |
| SQLite / 0258 升级及恢复 | 新旧回执按各自的计量型号和价格版本恢复，两次恢复合计两笔扣款，余额为 0.99999600 | 升级契约已编译，尚未执行迁移或扣款 | 未测。[升级契约](../tests/session_upgrade.rs) |

下轮实施按回包型号取价。以上行为用例随全量重构后的 Docker 测试执行，再按轮次记录实测结果。

0669 · 管理员用量与网关型号审计（开发阶段）

| 模块 / 场景 | 计划与预期 | 实际结果 | 状态 |
| --- | --- | --- | --- |
| Rust / 静态检查 | 默认与全特性编译所有目标并检查警告 | 修正模块注释位置、闭包参数类型及布尔表达式后，cargo fmt 检查及两次 Clippy 均退出 0 | 通过 |
| SQLite / 计量写入 | Messages 与 Responses 的占位符和绑定数分别一致 | 静态计数分别为 17 对 17、27 对 27 | 通过 |
| 管理员用量 / 中断流 | 稀疏流保留首次非空声明，按请求及型号不一致筛选 | 用例已编译 | 未测 |
| Responses / 流式回包 | 早期和终止声明冲突时，记录终止型号并保留冲突标志 | 用例已编译 | 未测 |
| 数据库 / 0258 升级 | 新旧回执分别校验带版本的计量型号，两次恢复只生成两笔扣款 | 用例已编译 | 未测 |

复现依据见 [Messages](../tests/auth_http/messages.rs)、[Responses](../tests/auth_http/responses_http.rs) 及 [升级恢复](../tests/session_upgrade.rs)。下一步接入回包选价，正式 Docker 验收在全量实现后执行。

**0668 · 渠道管理 / upstream 逐账号筛选及文本计费（开发阶段）**

本轮计划为逐路径核对固定上游的调度、转发结果与计价来源，并编译以下功能契约。

| 模块与子模块 | 场景与预期 | 实际结果 | 状态 | 复现依据 |
| --- | --- | --- | --- | --- |
| Rust / 格式与静态检查 | 所有目标在默认配置和全特性下通过严格警告检查 | fmt 与两种 Clippy 检查均退出 0，包含下列测试目标的编译 | 通过 | cargo fmt --all -- --check；cargo clippy --workspace --all-targets --locked -j 4 -- -D warnings；全特性另加 --all-features |
| 前端 / 页面与组件范围 | 核对固定版本的 Vue 视图和组件均在 | 98 个视图文件、247 个组件文件，缺失或空文件 0 | 通过 | bash scripts/check-ui-scope.sh ../EasySub2api |
| 渠道管理 / 上游来源 | 原编辑器保存 upstream，活动渠道向调度器提供所选来源 | 静态核对原控件值、配置校验与 SQLite 读取，页面尚未运行 | 未测 | [原渠道表单](https://github.com/AsukaCC/EasySub2api/blob/895bbb145330b837e5bee817749dda7a13326dac/frontend/src/views/admin/ChannelsView.vue) · [渠道读取](../src/model_channels/repo.rs) |
| 用户 Key / Token 计数 | 账号映射目标不在允许列表时零转发；有两个候选时跳过被限制的高优先级账号 | 契约已编译，尚未执行 | 未测 | [计数契约](../tests/auth_http/count_tokens.rs) |
| 用户 Key / Messages | 只配置请求别名时拒绝；允许实际出站型号后成功，按转发前请求价 0.003 扣款 | 契约已编译，尚未执行 | 未测 | [Messages 契约](../tests/auth_http/messages.rs) |
| 用户 Key / Responses HTTP 压缩 | 只放行 Mini 时拒绝且上游调用数不变；放行压缩映射后按原计费型号 Mini 的 0.001 扣款 | 契约已编译，尚未执行 | 未测 | [HTTP 压缩契约](../tests/auth_http/responses_http.rs) |
| 用户 Key / Responses WebSocket | 新连接用实际账号目标选号，回执区分 DATED 出站型号、MINI 计费型号，费用为 0.004 | 契约已编译，尚未执行 | 未测 | [WebSocket 契约](../tests/auth_http/composite_ws.rs) |

下轮实施 response_model 回包计费，覆盖声明冲突、价格来源、仅采纳符合上游规则的费用以及中断结算恢复。全量实现后再开始 Docker 功能测试及迁移演练。

**0667 · 原生 Responses 文本实例报价与回执恢复（开发阶段）**

本轮计划为核对价格来源、收据写入与兼容恢复，并编译 HTTP 换号、WebSocket 连续回合和数据库升级契约。

| 模块与子模块 | 场景与预期 | 实际结果 | 状态 | 复现依据 |
| --- | --- | --- | --- | --- |
| Rust / 初次编译 | 选号后保留账号长上下文开关 | 首次 Clippy 报 E0382，读取了已经移动的账号字段；已将开关计算提前 | 失败 | [Responses 准入](../src/personal_keys/gateway/responses_ws.rs) |
| Rust / 修正后复查 | 默认及全特性编译所有目标、严格警告与格式检查 | 三项退出码均为 0 | 通过 | cargo fmt --all -- --check，cargo clippy --workspace --all-targets --locked -j 4 -- -D warnings，另一次加 --all-features |
| 渠道定价 / 离线目录 | 型号、提供商与 21 个数值字段对应固定上游 | 174 个型号的 3654 个数值单元格以 Decimal 对照原 JSON，含缺失值，全部一致 | 通过 | [TSV](../src/model_channels/catalog.tsv) 与固定提交 backend/resources/model-pricing/model_prices_and_context_window.json |
| 钱包 / 受理回执 | 列数、值数、绑定数匹配 | 42 列与 42 个值，含固定 state 和 41 个绑定 | 通过 | [写入语句](../src/personal_keys/gateway/messages.rs) |
| 渠道与账号定价 / 服务等级及缓存 | 稀疏 Priority、显式免费、长上下文回退、Ultrafast 优惠截止点分别按上游计算 | 用例已编译，尚未执行 | 未测 | [报价用例](../src/personal_keys/gateway/tariff/group_tests.rs) |
| 用户及管理员用量 / 调价和恢复 | HTTP 中断后按原费率恢复；新请求和已连接 WS 的下一回合使用新价 | 用例已编译，尚未执行 | 未测 | [HTTP](../tests/auth_http/responses_http.rs) · [WebSocket](../tests/auth_http/composite_ws.rs) |
| SQLite / 0257 升级 | 旧回执、独立客户与账号报价以及无分组新回执可恢复，重复恢复只扣一次 | 用例已编译，尚未执行 | 未测 | [升级契约](../tests/session_upgrade.rs) |

下一步接入渠道 upstream 与 response_model 来源。全量模块落地后，在本地 Docker 逐项执行功能验收、数据迁移与对账。

**0666 · 原生 Haiku 4.5 Messages 的实例价格**

本轮计划为核对固定上游价格字段与长上下文规则，编译覆盖目录热更新、客户与账号分别计价、无分组回执和进程恢复的契约。功能轮次仍安排在全部模块实现后。

| 模块与子模块 | 场景与预期 | 实际结果 | 状态 | 复现依据 |
| --- | --- | --- | --- | --- |
| Rust / 初次检查 | 全目标按严格警告编译 | Clippy 先标出三处多余引用，随后标出账号报价变量重复定义；已清理并复查指纹只追加一次 | 失败 | cargo clippy --workspace --all-targets --locked -- -D warnings |
| Rust / 修正后复查 | 格式、默认和全部特性严格 Clippy 通过 | 格式与两组 Clippy 均退出 0，含契约用例编译 | 通过 | cargo fmt --all -- --check；CARGO_TARGET_DIR=.cache/rust-check cargo clippy --workspace --all-targets --locked -j 4 -- -D warnings，另加 --all-features |
| 价格目录 / 离线投影 | 型号逐项保留上游十进制与缺失值 | 174 个型号、17 个数值字段，2958 个单元格均与固定提交一致 | 通过 | 对比 [价格目录](../src/model_channels/catalog.tsv) 与固定上游 backend/resources/model-pricing/model_prices_and_context_window.json |
| 网关 / 收据持久化 | INSERT 的列、值与绑定逐一对应 | 静态核对 40 列、40 个值、39 个绑定，state 为固定值 | 通过 | [准入写入](../src/personal_keys/gateway/messages.rs) |
| 账号管理与用量 / 目录刷新及两种成本 | 账号出站价与客户渠道价不同，计量后改价并重启，重复恢复只产生一笔扣款；随后新请求应使用新价格 | HTTP 与 SQLite 契约已编译，尚未执行 | 未测 | [中断、改价及历史明细用例](../tests/auth_http/messages.rs) |
| 模型定价 / 缓存与长上下文 | 核对分组关闭、显式零、缓存期限、区间空隙、阈值边界及单侧折价下的最高预留 | 契约已编译，尚未执行 | 未测 | [报价用例](../src/personal_keys/gateway/tariff/group_tests.rs) |
| 数据库 / 0256 升级与恢复 | 保留旧报价字节，新版可保存无分组报价，重复恢复账目一致 | 升级与恢复契约已编译，尚未在空库或升级库执行 | 未测 | [升级用例](../tests/session_upgrade.rs) |

下一轮开发接入原生 Responses 文本的实例价格。全量实现后的 Docker 验收需对照用户明细、账号成本、钱包及配额，覆盖并发请求、HTTP 换号时目录刷新、重启恢复和旧库升级回退。

**0665 · 实例价格目录、缓存与热重载**

本轮计划为核对固定上游价格配置与合并顺序，编译本地层、远端缓存和回退契约，检查 Compose 配置。

| 模块与子模块 | 场景与预期 | 实际结果 | 状态 | 复现依据 |
| --- | --- | --- | --- | --- |
| Rust / 初次及中间检查 | 目录加载器、客户端与测试模块编译 | 重复 load_local 导致 E0034/E0592，修复中发现缺 Url 导入和旧测试模块路径；均已修正 | 失败 | [运行时模块](../src/model_channels/catalog/runtime.rs) |
| Rust / 修正后复查 | 格式、默认特性及全特性严格 Clippy 编译全部目标 | 格式检查和两种特性的 Clippy 退出 0 | 通过 | cargo fmt --all -- --check，CARGO_TARGET_DIR=.cache/rust-check cargo clippy --workspace --all-targets --locked -j 4 -- -D warnings，另加 --all-features 复查 |
| 部署与 UI / 配置检查 | Compose 可解析，基线文件齐全 | Compose 静态校验成功；98 个视图和 247 个组件均存在且非空 | 通过 | docker compose config --quiet，bash scripts/check-ui-scope.sh ../EasySub2api |
| 渠道 / 本地价格层 | 按字段覆盖及删除，损坏层保留旧快照；修复或删除后读回新值；已持有的快照继续可读 | 契约已编译，未执行 | 未测 | [本地文件与镜像契约](../src/model_channels/catalog/runtime/tests.rs) |
| 渠道 / 镜像与离线恢复 | 正文哈希一致时跳过下载，下载不合法 JSON 后旧内存和缓存内容保留 | 本地 HTTP 镜像契约已编译，未运行服务 | 未测 | 同上 |
| 渠道 / 自定义型号、图片与模糊匹配 | 按张定价型号可列出；模糊匹配读取实例费率；不合法的数字字段应排除 | 契约已编译，未执行浏览器或 API 功能验收 | 未测 | [字段解析](../src/model_channels/catalog/layers.rs) |

遗留包括运行时目录与网关实际扣费的对账。下轮开发接入网关基础报价快照；全量实现后的 Docker 轮次将覆盖缓存冷热启动、远端不可达、代理、并发读取和 UI 价格保存。

**0664 · 渠道编辑器默认价格**

本轮计划为核对固定上游字段、编译管理员 HTTP 契约及检查页面范围。功能验收留到全量实现后在 Docker 执行。

| 模块与子模块 | 场景与预期 | 实际结果 | 状态 | 复现依据 |
| --- | --- | --- | --- | --- |
| 价格目录 / 上游数据 | 每个型号的 provider、八个单价及缺失值等于固定 Git 文件 | 174 个型号、1392 个价格字段逐项一致 | 通过 | 将 [TSV](../src/model_channels/catalog.tsv) 与提交 385a740 的 backend/resources/model-pricing/model_prices_and_context_window.json 按型号和列名对照，使用 Decimal 比较 |
| Rust / 静态检查初次及修改后 | 严格 Clippy 无告警 | 首次发现 cmp_owned，扩展内置报价后另发现 collapsible_if，均已修正 | 失败 | src/model_channels/catalog.rs 和 mod.rs |
| Rust / 修正后复查 | 格式、默认及全特性严格 Clippy 编译全部目标 | 三项退出 0，包含新增契约的编译 | 通过 | cargo fmt --all -- --check；CARGO_TARGET_DIR=.cache/rust-check cargo clippy --workspace --all-targets --locked -j 4 -- -D warnings，另加 --all-features 复查 |
| UI / 文件范围 | 视图与组件完整 | 98 个视图、247 个组件，缺失或空文件 0 | 通过 | bash scripts/check-ui-scope.sh ../EasySub2api |
| 渠道 / 价格卡权限、默认价 | 普通用户 403，缺参 400，未知及退役型号 found=false；图片输入输出和缓存字段按原接口返回 | 已编译契约，未执行 HTTP 或浏览器操作 | 未测 | [契约场景](../tests/auth_http/channels.rs) |
| 渠道 / 内置系列与别名 | 免费 GLM 可找到；Qwen 仅输入计价；DeepSeek 原生名与提供商前缀遵循各自策略 | 已编译契约，未启动 Docker | 未测 | [内置价格](../src/model_channels/catalog/fallback.rs) |

遗留包括多候选异价型号、远端价格源与本地覆盖。下一轮继续接入实例目录，再在全量实现后的验收轮次对照原编辑器显示、保存后的价格及实际账单。

**0663 · 自定义别名 Token 计价与渠道离线型号列表**

本轮计划为核对固定目录、编译报价和权限契约、检查 UI 文件范围。表内金额为功能验收时的预期值。

| 模块与子模块 | 场景与预期 | 实际结果 | 状态 | 复现依据 |
| --- | --- | --- | --- | --- |
| Rust / 初次静态检查 | 默认特性 Clippy 编译全部目标 | 目录模块声明重复，编译器返回 E0428 | 失败 | [模块声明](../src/model_channels/mod.rs) |
| Rust / 修正后复查 | 格式、默认特性和全特性严格 Clippy 成功 | 删除重复声明，最终三项退出 0，含测试目标编译 | 通过 | `cargo fmt --all -- --check`、`CARGO_TARGET_DIR=.cache/rust-check cargo clippy --workspace --all-targets --locked -j 4 -- -D warnings`，同命令加 `--all-features` |
| 渠道 / 离线目录来源 | 型号与 provider 匹配固定提交的有效价格条目 | 174 对逐项一致，已核对上游 Git 对象 61953c099745d5fdf9da79d67a9c1579b34f67f5 | 通过 | [目录投影](../src/model_channels/catalog.tsv) |
| 原 UI / 文件范围 | 固定版视图和组件齐全 | 检查 98 个视图、247 个组件，缺失或空文件 0 | 通过 | `bash scripts/check-ui-scope.sh ../EasySub2api` |
| 原渠道表单 / 同步模型 | 管理员读取所属平台的排序型号，过滤退役项；普通用户 403，缺失或不支持的平台 400 | 契约已编译 | 未测 | [渠道契约](../tests/auth_http/channels.rs) |
| 分组与渠道 / Token 卡 | 无基础价的别名，输入价与推理倍率产生 0.000024；区间内输出价产生 0.000009，两侧空隙为零。序列化恢复与预留使用同一报价 | 契约已编译 | 未测 | [计价契约](../src/personal_keys/gateway/tariff/group_tests.rs) |
| Responses HTTP / 按请求名计费 | 普通账号映射到 Codex，分组仅给别名配置输出价；100000 个输出 token 预期收 0.10000000 | 契约已编译 | 未测 | [HTTP 契约](../tests/auth_http/responses_http.rs) |

下一轮补已有基础费率型号的覆盖查询及运行时目录来源。随后接通 upstream 与 response_model。恢复、钱包对账、角色和页面操作留待全量重构后的本地 Docker 验收。

**0662 · 渠道按请求型号计费**

本轮计划是编译受理限制、换号报价、WS 逐回合报价和回退组扣款的契约，用两种不同金额区分实际采用的报价来源。

| 模块与子模块 | 场景与预期 | 实际结果 | 状态 | 复现依据 |
| --- | --- | --- | --- | --- |
| Rust / 工作区 | 格式、默认特性和全特性严格 Clippy 均成功 | 三项退出 0，含测试目标编译 | 通过 | `cargo fmt --all -- --check`、`CARGO_TARGET_DIR=.cache/rust-check cargo clippy --workspace --all-targets --locked -j 4 -- -D warnings`，同命令加 `--all-features` |
| 原 UI / 文件范围 | 固定版视图和组件齐全 | 检查 98 个视图和 247 个组件，缺失或空文件 0 | 通过 | `bash scripts/check-ui-scope.sh ../EasySub2api` |
| Responses HTTP / 换号 | 请求别名按次 0.00007，渠道目标 0.002；首发后删除渠道，备用账号仍收 0.00007，账号统计成本 0.125 | 契约已编译 | 未测 | [HTTP 契约](../tests/auth_http/responses_http.rs) |
| Responses HTTP / 选号与账务 | requested 允许列表不含请求名时拒绝；关闭限制、请求别名无价时取普通账号映射价 0.027；账号转发命中时取出站价 0.027，优先于别名价 0.199 | 契约已编译 | 未测 | [HTTP 契约](../tests/auth_http/responses_http.rs) |
| Responses WS / 回合 | 连接中切到 requested 后以 Mini 计价；复合连接首回合按路由目标收 0.003，后续回合按公开名收 0.012 | 契约已编译 | 未测 | [WS 契约](../tests/auth_http/composite_ws.rs) |
| Anthropic / 计数及 Messages | 切换来源后原允许列表返回 503，放行请求名后计数 17 且无回执；Messages 使用回退账号，两次调用分别按来源组收 0.037 和 0.051，余额预期 0.912 | 契约已编译 | 未测 | [Anthropic 契约](../tests/auth_http/count_tokens.rs) |
| 模型价格 / 目录外 Token 卡 | 计费别名缺少已接入的目录基础价时，平坦价和区间价均不能继承出站型号的费率 | 契约已编译 | 未测 | [报价契约](../src/personal_keys/gateway/tariff/group_tests.rs) |

下一轮补目录外 Token 卡的费率查询及回退，继续接入其他计费来源。以上接口、扣款、恢复和页面场景留待全量重构后的本地 Docker 验收。

**0661 · Haiku 分组模型定价、回退组、换号与 SQLite 0256**

本轮计划为编译来源分组及渠道同名定价、无渠道扣款恢复、媒体计费模式筛选和 0255 升级契约。以下金额为待实测的预期结果。

| 模块与子模块 | 场景与预期 | 实际结果 | 状态 | 复现依据 |
| --- | --- | --- | --- | --- |
| Rust / 全部目标 | 格式、默认及全特性严格 Clippy 通过 | 三项退出 0，包含测试目标编译 | 通过 | `cargo fmt --all -- --check`、`CARGO_TARGET_DIR=.cache/rust-check cargo clippy --workspace --all-targets --locked -j 4 -- -D warnings`，同命令加 `--all-features` |
| 原 UI / 文件范围 | 固定版视图和组件齐全 | 98 个视图、247 个组件，缺失或空文件 0 | 通过 | `bash scripts/check-ui-scope.sh ../EasySub2api` |
| 用户 Key / 回退分组计费 | 来源组 0.037、渠道 0.083、回退组 0.491；由回退账号服务，只按来源组收 0.037 | 已编译 | 未测 | [回退契约](../tests/auth_http/count_tokens.rs) |
| Messages / 换号及恢复 | 首账号出站时删除分组价，备用账号结算 0.07。无渠道时中断扣款后改价，重复恢复仍按受理时报价收 0.00005840，新请求按次收 0.04 | 已编译 | 未测 | [Messages 契约](../tests/auth_http/messages.rs) |
| 用量明细 / 计费模式 | 图片与视频模式用于 Haiku 文本调用时分别显示各自模式，各收 0.03，图片数为 0 | 已编译 | 未测 | [模式筛选契约](../tests/auth_http/messages.rs) |
| 数据库 / 从 0255 升级 | 保留旧报价的原始文本及按次模式，连续两次开库和恢复只扣一笔 0.017 | 已编译 | 未测 | [升级契约](../tests/session_upgrade.rs) |

下一轮接入渠道按请求型号计费，覆盖调度、账号转发和用量回执。全量实现后在本地 Docker 执行上述场景并逐项补录结果。

**0660 · Haiku 渠道客户价、扣款恢复与 SQLite 0255**

本轮计划为编译报价、额度预留、用量明细和旧库升级契约，并检查原 UI 文件范围。下表金额为待实测的预期值。

| 模块与子模块 | 场景与预期 | 实际结果 | 状态 | 复现依据 |
| --- | --- | --- | --- | --- |
| Rust / 计价型号选择 | 严格 Clippy 可编译所有目标 | 默认特性检查发现网关无法访问渠道分组平台字段，报 E0616 | 失败 | [报价准入](../src/personal_keys/gateway/messages.rs) |
| Rust / 修正后复查 | 格式、默认及全特性严格 Clippy 通过 | 修正 crate 内字段可见性，最终三项退出 0 | 通过 | `cargo fmt --all -- --check`、`CARGO_TARGET_DIR=.cache/rust-check cargo clippy --workspace --all-targets --locked -j 4 -- -D warnings`，同命令加 `--all-features` |
| 原 UI / 文件范围 | 固定上游文件齐全 | 98 个视图、247 个组件，缺失或空文件 0 | 通过 | `bash scripts/check-ui-scope.sh ../EasySub2api` |
| 渠道 / Haiku 区间 | 归一后的缓存量命中区间收 0.00002000，进入空隙收 0.00001360，关闭长上下文后用首档收 0.00002000 | 契约已编译 | 未测 | [报价契约](../src/personal_keys/gateway/tariff/group_tests.rs) |
| 用户 Key / 并发预留、用量和恢复 | 旧回执占用余额时新按次请求返回 403。调价后恢复旧请求，客户实收 0.00004000，账号目录成本 0.00001870；再次恢复后用原幂等键重试新请求，按 11 个上下文 Token 收 0.02，两笔流水 | 契约已编译 | 未测 | [Messages 契约](../tests/auth_http/messages.rs) |
| 数据库 / 从 0254 升级 | 旧 Haiku 目录回执报价为空，重复开库和恢复后只扣 0.00001125，事后改写报价失败 | 契约已编译 | 未测 | [升级契约](../tests/session_upgrade.rs) |

下一轮核对分组价格与渠道价格的优先次序，接入 Haiku 分组客户价。完成全部模块后在本地 Docker 执行上述场景。

**0659 · Anthropic 渠道映射、计数与付费请求**

本轮计划为核对固定上游内的计数、Messages、回退分组和渠道限制，编译两条入口的契约。

| 模块与子模块 | 场景及预期 | 实际结果 | 状态 | 复现依据 |
| --- | --- | --- | --- | --- |
| Rust / 静态检查 | 格式及默认、全特性的严格 Clippy 通过 | 三项退出 0，含测试目标编译 | 通过 | `cargo fmt --all -- --check`、`CARGO_TARGET_DIR=.cache/rust-check cargo clippy --workspace --all-targets --locked -j 4 -- -D warnings`，同命令加 `--all-features` |
| 原 UI / 文件范围 | 保留固定版页面和组件 | 98 个视图、247 个组件，缺失或空文件 0 | 通过 | `bash scripts/check-ui-scope.sh ../EasySub2api` |
| Token 计数 / 映射与允许列表 | 通配映射目标满足允许列表，出站仍用账号给原请求配置的型号，返回 17 个 Token，计费回执数为 0 | 契约已编译 | 未测 | [计数契约](../tests/auth_http/count_tokens.rs) |
| Messages / 来源与回退分组 | 计数正文用带日期的 Haiku，付费正文用来源渠道的 Haiku 短名。回执关联来源分组、回退账号、原请求与渠道目标；3 个输入和 1 个输出应扣 0.00000800 | 契约已编译 | 未测 | [回退契约](../tests/auth_http/count_tokens.rs) |

下一轮补充 Haiku 渠道客户价、缓存分项和中断恢复的契约。以上行为与旧库升级留待全量重构后的本地 Docker 验收。

**0658 · OpenAI 渠道型号映射与管理员用量明细**

本轮计划为编译已覆盖的 Responses HTTP、WebSocket、扣款恢复及 SQLite 升级契约，并核对原 UI 范围。

| 模块与子模块 | 场景及预期 | 实际结果 | 状态 | 复现依据 |
| --- | --- | --- | --- | --- |
| Rust / 首次严格 Clippy | 全部目标可编译 | Ollama 调度契约使用旧字段 exact_owner，编译报 E0560 | 失败 | 调度契约（旧路径 `src/accounts/ollama/scheduler/tests.rs`） |
| Rust / 修正后复查 | 格式、默认及全特性严格 Clippy 通过 | 更新契约调用，三项退出 0 | 通过 | `cargo fmt --all -- --check`、`CARGO_TARGET_DIR=.cache/rust-check cargo clippy --workspace --all-targets --locked -j 4 -- -D warnings`，同命令加 `--all-features` |
| 原 UI / 文件范围 | 固定版文件齐全 | 98 个视图、247 个组件，缺失或空文件 0 | 通过 | `bash scripts/check-ui-scope.sh ../EasySub2api` |
| Responses HTTP / 选号、换号 | 原请求型号无人支持时返回 404，首个账号等待期间删除渠道后换号仍使用受理时的目标 | 已编译 | 未测 | [HTTP 契约](../tests/auth_http/responses_http.rs) |
| Responses HTTP / 结算、恢复及用量 | 暂停扣款后修改映射，恢复旧请求仍收 0.031，管理员明细保留三段型号；新请求命中账号转发后收 0.027 | 已编译 | 未测 | [恢复契约](../tests/auth_http/responses_http.rs) |
| Responses WebSocket / 多回合 | 同一连接重新读取渠道映射，各回合保留各自的中间型号 | 已编译 | 未测 | [WS 契约](../tests/auth_http/composite_ws.rs) |
| 数据库 / SQLite 0254 | 从 0253 升级后旧回执中间型号为空，写入后不可改，重复开库可读 | 已编译 | 未测 | [升级契约](../tests/session_upgrade.rs) |

下一轮接入 Anthropic 入口。目录之外的别名报价、其他计费来源以及本地 Docker 行为验收仍待完成。

**0657 · 渠道限制模型、回退分组和协议错误**

本轮计划为编译原管理接口启停限制、修改允许列表和各网关拒绝路径的契约，并核对固定上游的页面范围。

| 模块与子模块 | 场景与预期 | 实际结果 | 状态 | 复现依据 |
| --- | --- | --- | --- | --- |
| Rust / 首次格式化 | 能解析修改后的调度代码 | count.rs 多余一个关闭括号，格式化报错 | 失败 | 本轮首次 `cargo fmt --all` |
| Rust / 修正后复查 | 格式和全部目标的默认、全特性严格 Clippy 通过 | 移除多余括号，三项退出 0 | 通过 | `cargo fmt --all -- --check`、`CARGO_TARGET_DIR=.cache/rust-check cargo clippy --workspace --all-targets --locked -j 4 -- -D warnings`，同命令加 `--all-features` |
| 原 UI / 固定范围 | 视图和组件文件齐全 | 98 个视图、247 个组件，缺失或空文件 0 | 通过 | `bash scripts/check-ui-scope.sh ../EasySub2api` |
| Responses HTTP / 账号转发 | 仅配置出站型号时拒绝调度别名，503；无出站和计费回执。添加匹配别名的通配后，同一幂等键成功 | 契约已编译，待执行 | 未测 | [HTTP 契约](../tests/auth_http/responses_http.rs) |
| Anthropic / 计数与付费 Messages | 其他平台的通配条目不能放行。同组账号支持时 503、均不支持时 404。回退组限制时计数与付费均拒绝，将限制移到来源组后回退计数成功 | 契约已编译，待执行 | 未测 | [计数与回退契约](../tests/auth_http/count_tokens.rs) |
| 复合分组 / WS 首次选号 | 仅有 Anthropic 价格条目时，OpenAI 请求以 1013 和 no available account 关闭，上游连接与帧数均不增加 | 契约已编译，待执行 | 未测 | [WS 契约](../tests/auth_http/composite_ws.rs) |

遗留范围含渠道映射以及 requested、upstream、response_model 计费来源。下一轮对照映射前后型号和账号覆盖顺序，随后在全量 Docker 验收中实测原表单及上述协议行为。

**0656 · 渠道账号统计规则与 SQLite 0253**

本轮计划为核对原管理接口发布规则、备用账号重新匹配、恢复与零价回退，并编译缓存拆分、金额上限及升级契约。金额仅表示待验收场景的预期。

| 模块与子模块 | 场景与预期 | 实际结果 | 状态 | 复现依据 |
| --- | --- | --- | --- | --- |
| Rust / 静态检查 | 格式、默认和全特性严格 Clippy 通过 | 三项均退出 0，含测试目标编译 | 通过 | `cargo fmt --all -- --check`、`CARGO_TARGET_DIR=.cache/rust-check cargo clippy --workspace --all-targets --locked -j 4 -- -D warnings`，同命令加 `--all-features` |
| 前端 / 固定范围 | 原视图、组件文件齐全 | 98 个视图、247 个组件，缺失或空文件 0 | 通过 | `bash scripts/check-ui-scope.sh ../EasySub2api` |
| 原生 Responses / 换号 | 首次上游等待时删除渠道，备用账号使用首次配置中自己的规则；用户实收 0.00007000，账号成本基数 0.125 | HTTP 契约已编译 | 未测 | [换号契约](../tests/auth_http/responses_http.rs) |
| 渠道 / 统计档位、恢复及零价回退 | 272000 输入加 100000 输出命中统计档位，改价后恢复，用户实收 0.027，账号基数 0.4；下一请求首条规则零价时回到目录基数 3.7457 | HTTP 契约已编译 | 未测 | [恢复契约](../tests/auth_http/responses_http.rs) |
| 模型价格 / 缓存与范围 | Responses 的期限桶完整时算 38，桶不完整时算 14；Haiku 的重报桶按比例归一后算 26。仅可达价格超出账号精度时拒绝准入 | 价格契约已编译 | 未测 | [缓存与精度契约](../src/personal_keys/gateway/tariff/account_stats.rs) |
| 数据库 / 0252 升级 | 旧渠道回执保留客户价来源，新增字段为空，禁止事后改写；重复开库可读 | 升级契约已编译 | 未测 | [升级契约](../tests/session_upgrade.rs) |

下一轮接入调度时的渠道模型限制和映射。全量实现后在本地 Docker 验证以上场景并按轮次补录实际结果。

**0655 · 渠道 Token 区间价和在途回执**

本轮计划为编译价格、HTTP 和恢复契约，核对固定版页面范围。以下金额为行为用例的预期值。

| 模块与子模块 | 场景与预期 | 实际结果 | 状态 | 复现依据 |
| --- | --- | --- | --- | --- |
| Rust / 格式与静态检查 | 格式和默认、全特性严格 Clippy 均通过 | 三项均退出 0，含全部测试目标的编译 | 通过 | `cargo fmt --all -- --check`、`CARGO_TARGET_DIR=.cache/rust-check cargo clippy --workspace --all-targets --locked -j 4 -- -D warnings`，同命令加 `--all-features` |
| 前端 / 页面范围 | 固定版视图和组件文件齐全 | 98 个视图、247 个组件，缺失或空文件 0 | 通过 | `bash scripts/check-ui-scope.sh ../EasySub2api` |
| 渠道 / 区间与间隙 | 普通输入与缓存合计 10 时用目录价和父卡推理倍率，费用 0.00001140；总输入 20 时取第二档，23 的预留覆盖更贵的第二档 | 契约已编译，待执行 | 未测 | [价格契约](../src/personal_keys/gateway/tariff/group_tests.rs) |
| 渠道 / 缓存及分时 | priority 在 1.25 倍时段的两次分桶写入合计 16.25，缺少分桶时两次写入合计 7.5 | 契约已编译，待执行 | 未测 | [缓存契约](../src/personal_keys/gateway/tariff/group_tests.rs) |
| 分组 / 长上下文、用户用量 / 请求恢复 | 报告 270000 普通输入和 2000 读缓存后中断入账。关闭分组开关再恢复时，总费用和账号统计基数仍为 0.27；新请求固定首档为 0.027 | HTTP 契约已编译，待实际入账及历史核对 | 未测 | [HTTP 契约](../tests/auth_http/responses_http.rs) |

下一轮接入自定义账号统计规则。全量实现后执行本地 Docker 功能测试，逐场景记录实测值、遗留问题和复测结果。

**0654 · 渠道计费、账号成本及回执升级**

本轮计划为编译原表单发布价格、换号、分时边界和恢复契约，核对客户与账号的两套金额。行为用例安排在全量重构后的本地 Docker 验收。

| 模块与子模块 | 场景与预期 | 实际结果 | 状态 | 复现依据 |
| --- | --- | --- | --- | --- |
| Rust / 首次静态检查 | 默认特性编译全部目标 | 默认依赖未提供 SQLx JSON 类型，编译器报 E0412 | 失败 | 0654 首次默认 Clippy |
| Rust / 修正后复查 | 格式、默认及全特性严格 Clippy 通过 | 改用现有 serde_json 读取价格，格式、默认及全特性 Clippy 均退出 0 | 通过 | `cargo fmt --all -- --check`、`CARGO_TARGET_DIR=.cache/rust-check cargo clippy --workspace --all-targets --locked -j 4 -- -D warnings`，同命令加 `--all-features` |
| 前端 / 固定范围 | 上游视图、组件文件齐全 | 98 个视图、247 个组件，缺失或空文件 0 | 通过 | `bash scripts/check-ui-scope.sh ../EasySub2api` |
| 渠道 / 分组价与按次价 | 分组价覆盖渠道价；改价开关前的两次账号成本取目录价 3.7457，开关开启后取客户基数 0.1250000001 | 已编译 HTTP 及重启恢复契约，金额为预期值 | 未测 | [HTTP 契约](../tests/auth_http/responses_http.rs) |
| 渠道 / HTTP 换号 | 首个上游等待时删除渠道，备用账号成功后仍按原请求价 0.00007000 结算 | 已编译并发换号契约 | 未测 | [HTTP 契约](../tests/auth_http/responses_http.rs) |
| 渠道 / Token 分时价 | 上海时间 23:30 起生效 1.25 倍，午夜回到原价，价格快照可还原 | 已编译价格契约 | 未测 | [价格契约](../src/personal_keys/gateway/tariff/group_tests.rs) |
| 数据库 / 0251 升级 | 在途回执没有补关联渠道，重复开库保持一致 | 已编译升级契约 | 未测 | [升级契约](../tests/session_upgrade.rs) |

当前命中尚未接入的渠道 Token 区间价时会在计费准入返回错误。下一轮补齐 Token 区间与自定义账号统计规则，核对用户金额和账号金额的不同区间边界。

**0653 · 渠道管理、分组绑定与数据库升级**

本轮计划为核对固定上游的管理页面、服务和存储格式，编译下列契约。功能执行安排在全量重构后的本地 Docker 轮次。

| 模块与子模块 | 场景与预期 | 实际结果 | 状态 | 复现依据 |
| --- | --- | --- | --- | --- |
| 渠道管理 / 列表、编辑与删除 | 字面搜索可查特殊字符；编辑保留旧客户端未提交的搜索开关；删除释放分组 | 已编译 HTTP 契约 | 未测 | [渠道契约](../tests/auth_http/channels.rs) |
| 渠道管理 / 并发与权限 | 两次争抢同一分组仅一次成功；禁用仍占用分组；冲突回滚描述和绑定；普通用户和受限密钥无管理权限 | 已编译 HTTP 契约 | 未测 | [渠道契约](../tests/auth_http/channels.rs) |
| 渠道管理 / 模型与统计价格 | 定点舍入、午夜结束、通配冲突、统计价禁止分时；发布暂未接入的策略时保留原状态 | 已编译 HTTP 契约 | 未测 | [价格处理](../src/groups/admin_config/channel.rs)、[配置契约](../tests/auth_http/channels.rs) |
| 数据库 / 0250 升级 | 旧分组保留，初始渠道与绑定数量为零，重复启动结果一致 | 已编译升级契约 | 未测 | [升级契约](../tests/session_upgrade.rs) |
| Rust / 全部目标 | 格式与默认、全特性严格静态检查通过 | 三项命令退出 0，含测试目标编译 | 通过 | `cargo fmt --all -- --check`，`CARGO_TARGET_DIR=.cache/rust-check cargo clippy --workspace --all-targets --locked -j 4 -- -D warnings` 及添加 `--all-features` 的版本 |
| 前端 / 文件范围 | 固定上游视图与组件齐全 | 98 个视图、247 个组件，缺失或空文件 0 | 通过 | `bash scripts/check-ui-scope.sh ../EasySub2api` |

下轮接入活动渠道的计费与调度。后续 Docker 验收需覆盖权限、并发写入、重启后的价格回读、按价扣费和升级回退。

**0652 · Responses 分组推理倍率、按次计费与升级**

本轮计划为核对原分组编辑器与计费契约，编译推理改写、按次区间、改价恢复和升级用例。功能执行安排在全量重构后的 Docker 轮次。

| 模块与子模块 | 场景与预期 | 实际结果 | 状态 | 复现依据 |
| --- | --- | --- | --- | --- |
| Rust / 全部目标 | 格式、默认及全特性静态检查通过 | 三项检查退出 0 | 通过 | `cargo fmt --all -- --check`，`CARGO_TARGET_DIR=.cache/rust-check cargo clippy --workspace --all-targets --locked -j 4 -- -D warnings` 及增加 `--all-features` 的版本 |
| 前端 / 页面与组件范围 | 上游文件齐全 | 核对 98 个视图与 247 个组件，缺失或空文件 0 | 通过 | `bash scripts/check-ui-scope.sh ../EasySub2api` |
| 分组管理 / 推理倍率，WS / 回合计费 | max 降至 high 后按 2.5 倍收费，使用普通费率的该回合应扣 0.00001800 | 已编译 WS 契约，同时对照固定目录修正旧契约中 GPT-4.1 日期版费率版本和 mini 日期版 priority 金额 | 未测 | [WS 契约](../tests/auth_http/composite_ws.rs)、[价格契约](../src/personal_keys/gateway/tariff/group_tests.rs) |
| 用户 Key / OAuth 模型改写 | Astra 普通 OAuth 把 minimal 改为 low，计费强度与实际正文一致 | 已编译转换契约 | 未测 | [OAuth 正文契约](../src/personal_keys/gateway/responses_ws/http/oauth.rs)、[强度解析](../src/personal_keys/gateway/responses_ws/effort.rs) |
| 钱包及历史 / 按次价 | 实报上下文 272000 命中单价 0.25，实际 xhigh 倍率 1.5，改价后并发恢复应扣一次 0.375，新请求应按 0.02 × 2 计费，用户及管理员均能筛选按次记录 | 已编译管理员保存、供应商回包、恢复及列表契约 | 未测 | [HTTP 契约](../tests/auth_http/responses_http.rs) |
| 迁移 / 0249 升级 | 旧回执保留 max、xhigh、旧价格快照与 token 模式，重复开库恢复只扣一次 0.10000000 | 已编译升级契约 | 未测 | [reasoning_upgrade_keeps_the_0249_group_snapshot_and_charge](../tests/session_upgrade.rs) |

遗留项包括模型渠道、分时价格、账号统计价及非文本网关。下一阶段先接入模型渠道管理和分组绑定，再验证其对映射与计价的影响。Docker 页面操作、并发扣费和升级回退均待全量实现后执行。

**0651 · 分组模型单价、Responses 结算与历史恢复**

本轮计划为静态检查 Rust 全部目标和上游 UI 范围，并编写原分组编辑、请求计费、改价和恢复的功能契约。运行期验收安排在全量重构完成后。

| 模块与子模块 | 场景与预期 | 实际结果 | 状态 | 复现依据 |
| --- | --- | --- | --- | --- |
| Rust / 格式及全部编译目标 | 默认及全特性均通过严格检查 | 修正契约错误类型的处理、缩小 Claim 中价格快照的占用后，格式检查与两组严格 Clippy 均退出 0 | 通过 | `cargo fmt --all -- --check`，`CARGO_TARGET_DIR=.cache/rust-check cargo clippy --workspace --all-targets --locked -j 4 -- -D warnings` 及增加 `--all-features` 的版本 |
| 前端 / 上游页面与组件范围 | 固定版文件完整 | 98 个视图、247 个组件，缺失或空文件 0 | 通过 | `bash scripts/check-ui-scope.sh ../EasySub2api` |
| 分组管理 / 模型价格 | 精确优先，通配按顺序，保留显式零价、小于钱包精度的单价、独立 12h 价、免费 Fast、长上下文与缺失期限回退 | 已编译单元契约，待运行 | 未测 | [价格契约](../src/personal_keys/gateway/tariff/group_tests.rs) |
| 用户 Key / Responses，钱包及用量 / 账单 | 原接口保存分组价，计量后改价，再并发恢复。旧请求应扣 0.00135333，新零价请求应扣 0，未命中分组价的请求应按目录扣 3.74570000 | 已编译 HTTP 契约，未启动供应商夹具或 Docker | 未测 | [codex_text_limit_retry_and_concurrent_recovery_use_one_versioned_debit](../tests/auth_http/responses_http.rs) |
| 迁移 / 0248 升级 | 原回执快照为空，重复开库只产生一笔原价流水 | 已编译升级契约，待与空库初始化及回退演练一并运行 | 未测 | [group_quote_upgrade_keeps_catalog_receipts_and_recovers_them_once](../tests/session_upgrade.rs) |

遗留项包括分组推理倍率、按次价格及渠道价。后续功能轮需从原页面按用户角色复核同步、流式、压缩、WebSocket 及跨账号重试的扣款和历史明细，记录实测差异及复测结果。

**0650 · Responses 缓存写入计费、用量明细与恢复**

本轮计划为核对写入总量优先顺序、30 分钟与 12 小时明细、定点计费、历史回执升级和中断恢复。

| 模块与子模块 | 场景与预期 | 实际结果 | 状态 | 复现依据 |
| --- | --- | --- | --- | --- |
| Rust / 格式与全部目标 | 默认及全特性通过严格检查 | 首次 Clippy 指出多余的单元表达式及仅测试使用的方法；修正后格式、两次严格 Clippy 均退出 0 | 通过 | `cargo fmt --all -- --check`、`CARGO_TARGET_DIR=.cache/rust-check cargo clippy --workspace --all-targets --locked -j 4 -- -D warnings` 及增加 `--all-features` 的版本 |
| 页面 / 文件范围 | 固定版视图及组件齐全 | 98 个视图、247 个组件，缺失或空文件 0 | 通过 | `bash scripts/check-ui-scope.sh ../EasySub2api` |
| 计费 / 固定目录 | 核对写价与混合写入算例 | 静态比对 34 个 ID 的普通写价，11 个匹配加价规则；独立十进制计算得到预期扣费 0.05483247 | 通过 | 固定上游 385a740 的价格 JSON、billing_service.go，以及本仓库 tariff.rs |
| 协议 / 终帧与明细 | 显式零优先、错误或部分期限回退，普通与压缩回包分桶一致；WS 只输出已知计数 | 合成契约已编译 | 未测 | `cache_writes_use_reported_ttl_and_preserve_explicit_zero` |
| 计费 / 等级与阈值 | 普通输入、读、写合计超过阈值时按整次升档；免费 priority、活动 ultrafast 和 flex 的写价分别核算 | 定点金额契约已编译 | 未测 | `ttl_writes_follow_the_billed_tier_and_separate_customer_price` |
| 钱包与用量 / 并发恢复 | 总输入 272001，读 2001，写 2399（30 分钟 9、12 小时 2390），普通输入应为 267601；恢复后仅扣一次并返回用户及管理员明细 | 扣费 0.05483247、写费 0.00119725 和三个请求后的余额 0.86398250 均为用例预期 | 未测 | `responses_long_context_recovers_admitted_group_price_and_usage_breakdown` |
| 存储 / 0247 升级 | 旧活动价回执默认零写入，按原价恢复；重复打开后余额一致，修改已计量写入量失败 | 升级与恢复契约已编译 | 未测 | `cache_write_upgrade_recovers_old_receipts_with_zero_write_counters` |

后续 Docker 验收还需执行 SSE、WebSocket、重试预留、分角色页面及迁移回退，逐次记录实际金额和流水。下一开发项为分组与渠道费率覆盖。

**0649 · GPT-6 系列的 ultrafast 与 OAuth 计费豁免**

本轮计划为核对固定上游费率、活动截止点、长上下文豁免和回执兼容，编译跨截止点的恢复契约。

| 模块与子模块 | 场景与预期 | 实际结果 | 状态 | 复现依据 |
| --- | --- | --- | --- | --- |
| 工程 / 格式与编译 | 默认及全特性全部目标通过严格检查 | 格式、两次 Clippy 退出 0 | 通过 | `cargo fmt --all -- --check`、`CARGO_TARGET_DIR=.cache/rust-check cargo clippy --workspace --all-targets --locked -j 4 -- -D warnings` 及增加 `--all-features` 的版本 |
| 前端 / 文件范围 | 固定版视图与组件齐全 | 98 个视图、247 个组件，缺失或空文件 0 | 通过 | `bash scripts/check-ui-scope.sh ../EasySub2api` |
| 网关 / 目录与截止点 | 当前标准及 priority 系数、ultrafast 规则、持久化版本一致 | 静态比对固定上游 JSON 及 Go 后备费率与 34 个模型 ID，核对 51 对 Rust 与 SQL 模型及版本，截止时间与两个示例金额相符 | 通过 | 上游 385a740 的 billing_service.go、openai_gpt62_pricing.go、model_prices_and_context_window.json，本仓库 tariff.rs、迁移 0245–0247 |
| 计费 / 服务等级 | 截止前一秒及截止时刻分别按三倍、六倍；6 Astra 与 6.1 Sol 始终六倍，各等级叠加已启用的长上下文规则 | 合成契约已编译 | 未测 | `ultrafast_cutoff_preserves_model_and_long_context_price_on_recovery` |
| 账号 / OAuth 母账号 | 均开启组与账号长上下文开关，6.1 Sol 与 6.2 Sol 在代理拒绝后分别保留普通及长上下文费率版本 | 扩展 HTTP 与代理契约已编译 | 未测 | `ordinary_oauth_reserves_for_mapped_text_and_never_sends_a_bearer_to_the_proxy` |
| 存储与钱包 / 0246 升级、并发恢复 | 旧库拒绝新版本；0247 拒绝错误服务等级。截止前一微秒与截止时刻的回执跨停机恢复分别扣 0.00121200 与 0.00242400，从余额 1 得到 0.99636400 | 合成升级与恢复契约已编译。金额为预期值 | 未测 | `ultrafast_upgrade_recovers_both_sides_of_the_price_cutoff_once` |

后续按原功能实测 HTTP 重试换号、WS 连续回合、组强制等级、账户豁免及迁移回退。下一开发项核对缓存写入计费以及历史明细。

**0648 · Responses 长上下文计价与用量明细**

本轮计划为核对五款模型的上下限、定点费率和跨阈值规则，并编译分组开关变化、余额恢复和数据库升级契约。

| 模块与子模块 | 场景与预期 | 实际结果 | 状态 | 复现依据 |
| --- | --- | --- | --- | --- |
| 工程 / Rust 格式与编译 | 默认和全特性的全部目标通过严格检查 | 格式与两次 Clippy 退出 0 | 通过 | `cargo fmt --all -- --check`、`CARGO_TARGET_DIR=.cache/rust-check cargo clippy --workspace --all-targets --locked -j 4 -- -D warnings` 及增加 `--all-features` 的版本 |
| 页面 / 文件范围 | 固定版页面与组件文件齐全 | 98 个视图、247 个组件，缺失或空文件 0 | 通过 | `bash scripts/check-ui-scope.sh ../EasySub2api` |
| 网关 / 固定费率目录 | 精确比对各模型费率与限额，SQL 接受付费版本 | 28 个 ID 的标准及 priority 分项、上限，5 组长上下文参数，以及 35 个模型与版本配对相符 | 通过 | 上游 385a740 的 model_prices_and_context_window.json，Rust tariff.rs，迁移 0245 与 0246 |
| 钱包 / 长上下文与服务等级 | 阈值相等时普通价，超过一个 token 时整次升档，缓存读取和免费 priority 单独核算 | 契约已编译 | 未测 | `long_context_uses_whole_request_and_restores_the_admitted_policy` |
| 用户用量 / 开关变化与扣费恢复 | 分组开关关闭前中断的 GPT-6 Luna 请求按旧开关扣 0.05411502，新请求按普通价扣 0.02707001，两个明细分别显示对应标记 | HTTP 与重启恢复契约已编译，金额为用例预期 | 未测 | `responses_long_context_recovers_admitted_group_price_and_usage_breakdown` |
| 存储 / 0245 升级 | 两次打开升级库均保留原目录及十个新增版本 | 契约已编译 | 未测 | `long_context_upgrade_adds_policy_versions_and_keeps_prior_catalog` |

下一开发项为带专属 ultrafast 价格的文本模型。完整验收还须实测账号与分组的开关组合、阈值两侧、各传输入口、重启与回退，并核对用户和管理员实际看到的明细。

**0647 · Responses 文本计价、重试和扣费恢复**

本轮计划为核对固定目录中的费率和模型上限，编译普通、SSE、压缩、升级与并发恢复契约。

| 模块与子模块 | 场景与预期 | 实际结果 | 状态 | 复现依据 |
| --- | --- | --- | --- | --- |
| Rust / 格式及全部目标 | 默认与全特性构建均无告警 | 格式及两次 Clippy 退出 0 | 通过 | `cargo fmt --all -- --check`、`CARGO_TARGET_DIR=.cache/rust-check cargo clippy --workspace --all-targets --locked -j 4 -- -D warnings` 及增加 `--all-features` 的版本 |
| 前端 / 原页面范围 | 固定版视图与组件齐全 | 核对 98 个视图、247 个组件，缺失或空文件 0 | 通过 | `bash scripts/check-ui-scope.sh ../EasySub2api` |
| 计费 / 源码目录比对 | 新请求的标准价、priority 分项与上下限匹配上游，SQL 接受历史配对 | 用十进制数逐项比对了 23 个当前 ID，核对了 Rust 与 SQL 的 25 个模型及版本组合 | 通过 | 固定上游 model_prices_and_context_window.json、billing_service.go，本仓库 tariff.rs 和迁移 0245 |
| 协议 / 模型限额与历史费率 | 普通、SSE、compact 均按出站模型限额，旧日期版回执可重算 | 合成契约已编译 | 未测 | `text_terminal_bounds_follow_the_wire_model_for_sync_stream_and_compact`、`exact_date_prices_and_legacy_fingerprints_can_coexist`、`codex_cards_keep_distinct_models_and_catalog_limits` |
| 存储 / 0244 升级 | 保留独立计费模型与旧版本，拒绝不匹配的新回执 | 升级契约已编译 | 未测 | `responses_catalog_upgrade_preserves_prior_prices_and_accepts_normalized_oauth_models` |
| 钱包 / 重试与恢复 | 因输出上限拒绝后扩大预留，扣费中断并发恢复后仅扣 3.74570000，余额 6.25430000 | HTTP 合成契约已编译，金额为预期值 | 未测 | `codex_text_limit_retry_and_concurrent_recovery_use_one_versioned_debit` |

后续 Docker 验收需记录同步、流式及压缩调用结果、并发恢复流水和升级回退对账。下一开发项继续核对其余文本模型及长上下文规则。

**0646 · 用户 API Key / 普通非透传 OAuth 的 Responses HTTP**

计划为接入普通 OAuth 的模型选择与文本转换，按最终出站上限预留，编译代理拒绝场景和格式契约。

| 模块与子模块 | 场景与预期 | 实际结果 | 状态 | 复现依据 |
| --- | --- | --- | --- | --- |
| 工程 / 格式与编译 | 默认及全部特性的所有目标通过严格静态检查 | 格式及两次 Clippy 退出 0 | 通过 | `cargo fmt --all -- --check`、`CARGO_TARGET_DIR=.cache/rust-check cargo clippy --workspace --all-targets --locked -j 4 -- -D warnings` 及增加 `--all-features` 的版本 |
| 前端 / 页面范围 | 固定版视图和组件文件齐全 | 98 个视图、247 个组件，缺失或空文件 0 | 通过 | `bash scripts/check-ui-scope.sh ../EasySub2api` |
| 账号管理 / 模型与请求格式 | 识别已知别名，保留系统消息、工具调用配对，兼容旧函数声明和 推理内容的 include 追加 | 合成用例已编译 | 未测 | `aliases_only_apply_to_known_codex_names`、`native_oauth_promotes_system_text_and_preserves_tool_pairs`、`legacy_functions_and_reasoning_include_share_the_native_shape` |
| 协议 / 普通与压缩请求 | 压缩请求声明接受 JSON，普通 OAuth 请求 SSE。原生和旧版输出上限按实际出站字段计算 | 已编译普通与 compact 正文契约及 compact 请求头断言 | 未测 | `compact_and_legacy_output_limits_follow_the_outgoing_body`、`legacy_compact_routes_accounts_normalizes_body_and_preserves_usage_endpoints` |
| 钱包 / 余额估算与代理拒绝 | 自定义模型映射到 nano，代理拒绝 CONNECT 后可对账对应回执和预留，无已扣流水 | 本地代理拒绝契约已编译 | 未测 | `ordinary_oauth_reserves_for_mapped_text_and_never_sends_a_bearer_to_the_proxy` |

下一阶段扩展 Codex 文本模型费率、模型上限及回执恢复。Docker 功能验收仍须覆盖成功的同步和 SSE 结算、余额并发、客户端断开、模型映射切换、代理拒绝和迁移恢复。


**0644–0645 · OAuth 的 Responses HTTP 透传与调度参考倍率**

本轮计划为核对普通与 compact 出站请求、凭据过期与拒绝的处理顺序，再接入原网关表单的 OAuth 调度参考倍率，检查升级与旧库候选数据的映射。

| 模块与子模块 | 场景与预期 | 实际结果 | 状态 | 复现依据 |
| --- | --- | --- | --- | --- |
| Rust 工程 | 默认及全特性的全部目标均编译，无格式或 Clippy 告警 | 格式和两次 Clippy 均退出 0，包含新增契约 | 通过 | `cargo fmt --all -- --check`、`CARGO_TARGET_DIR=.cache/rust-check cargo clippy --workspace --all-targets --locked -j 4 -- -D warnings` 及增加 `--all-features` 的版本 |
| 前端 / 页面范围 | 固定版页面与组件文件齐全 | 98 个视图、247 个组件，缺失或空文件 0 | 通过 | `bash scripts/check-ui-scope.sh ../EasySub2api` |
| OAuth / 请求与凭据 | 仅向官方 HTTP 地址发送令牌，compact 与普通请求使用不同的流参数；临期与缺少刷新令牌分别处理 | 合成契约已编译 | 未测 | `oauth_responses_only_targets_the_official_http_origin`、`oauth_wire_input_and_stream_options_preserve_client_payload`、`selects_refresh_only_for_renewable_tokens_and_handles_legacy_expiries` |
| 用户 Key / 权限及余额 | 过期账号停调，其他账号应用 OAuth 专属策略，拒绝时无计费回执；响应头不可回显上游凭据 | HTTP 契约已编译 | 未测 | `responses_oauth_expiry_and_fast_policy_precede_forwarding_and_billing`、`responses_http_uses_the_saved_proxy_after_password_rotation` |
| 系统设置 / OAuth 参考倍率 | 普通用户拒绝，设置 0、正数与 null 产生对应的选号结果，负数返回 400 | 混合账号拒绝分支契约已编译 | 未测 | `oauth_reference_rate_changes_selection_without_charging` |
| 数据迁移 / 网关倍率 | 0243 升级后沿用原排序开关；重新打开数据库保留清空值；从旧库导入保留源设置文本 | Rust 升级契约已编译，候选库夹具已核对 Python 语法 | 未测 | `oauth_reference_rate_upgrade_preserves_absence_and_explicit_clear`、`scripts/legacy_candidate_fixture.py` |

待补齐普通非透传 OAuth、其他账号类型和协议、完整计价与高级调度。全量实现后在 Docker 覆盖临期刷新竞争、客户端断开、同步与 SSE 成功结算、压缩回包、升级重跑及恢复对账。以上功能用例尚无运行结果。


**0643 · 账号管理 / Codex 会话导入，管理密钥 / 受限写入**

本轮计划为对齐原创建弹窗的多种会话输入、分组权限及逐条回执，编译合成契约，检查 Rust 和原 UI 范围。

| 模块与子模块 | 场景与预期 | 实际结果 | 状态 | 复现依据 |
| --- | --- | --- | --- | --- |
| 工程 / 格式与编译 | 默认及全特性全部目标通过严格静态检查 | 格式和两次 Clippy 均退出 0 | 通过 | `cargo fmt --all -- --check`、`CARGO_TARGET_DIR=.cache/rust-check cargo clippy --workspace --all-targets --locked -j 4 -- -D warnings` 及加 `--all-features` 的版本 |
| 前端 / 页面范围 | 固定版视图和组件文件齐全 | 检查 98 个视图、247 个组件，缺失或空文件数为 0 | 通过 | `bash scripts/check-ui-scope.sh ../EasySub2api` |
| 账号管理 / 会话格式与有效期 | 兼容嵌套数组、多文件、混合行、JWT 字段别名及 agentIdentity；仅有 access token 时执行到期策略 | 合成契约已编译，运行结果待验收 | 未测 | `streams_flatten_across_files_and_retry_mixed_lines_without_duplicate_prefix`、`session_cookie_is_discarded_and_only_access_tokens_take_the_earliest_expiry`、`imported_agent_identity_requires_a_well_formed_ed25519_private_key` |
| 账号管理 / 匹配与逐条回滚 | 同一工作区的不同成员独立，保留已有刷新凭据，单项失败恢复原账号；同请求重放不重复创建 | 两项 HTTP 契约已编译 | 未测 | `codex_session_import_preserves_refresh_and_separates_workspace_members`、`codex_import_replay_and_failed_update_leave_original_account_intact` |
| 管理密钥 / 导入 | 路由权限及逐账号权限分别生效，受限调用方无法借导入改价；不同密钥的幂等结果独立 | HTTP 契约已编译，密钥撤销和修改策略后的重放待联测 | 未测 | `scoped_codex_import_checks_each_write_and_isolates_receipts` |
| 管理密钥 / 改组与代理 | 保留不可操作的组，只匹配有凭据权限的候选；自动选择剔除停用及到期代理，最少绑定模式使用有效账号计数 | 分组 HTTP 契约和代理选择契约已编译 | 未测 | `scoped_codex_groups_preserve_hidden_memberships_and_filter_candidates`、`automatic_proxy_selection_observes_active_bindings_and_ignores_expired_proxies` |

后续开发继续核对 OAuth 账号进入原生 Responses HTTP 网关的条件。全量实现后，在本地 Docker 通过原弹窗导入，复测不同权限、并发重放、进程中断、备份恢复及大库写锁等待；实际供应商调用和扣费须单独验收。

**0642 · 账号管理 / OpenAI 浏览器授权码**

本轮计划为核对授权链接、回调交换、直接建号和权限，补充合成契约并执行静态检查。

| 模块与子模块 | 场景与预期 | 实际结果 | 状态 | 复现依据 |
| --- | --- | --- | --- | --- |
| 工程 / 编译初查 | 全目标编译通过 | 会话清理器使用 Once 派生 Default，首次默认 Clippy 退出 101，报 E0277。已改为 OnceLock | 失败 | src/accounts/openai_oauth/sessions.rs，修复前的默认全目标 Clippy |
| 工程 / 编译复查 | 复查本轮首次 E0277，编译默认和全特性全部目标 | 最终代码两项严格 Clippy 均退出 0 | 通过 | `cargo clippy --workspace --all-targets --locked -j 4 -- -D warnings` 及增加 `--all-features` 的版本 |
| 工程 / 格式及范围 | Rust 格式正确，原视图及组件齐全 | 格式检查退出 0。98 个视图、247 个组件，缺失或为空的文件数为 0 | 通过 | `cargo fmt --all -- --check`、`bash scripts/check-ui-scope.sh ../EasySub2api` |
| 账号管理 / 生成链接与回调校验 | 校验默认及自定义回调、state、代理、普通用户和受限密钥权限 | HTTP 契约已编译，待执行 | 未测 | `openai_browser_authorization_checks_state_and_session_before_exchange` |
| 账号管理 / 一次性交换 | 同一有效会话最多一个在途请求，失败可重试，成功消费后拒绝重放；S256 校验串与授权链接匹配 | 会话和回环供应商表单契约已编译，待执行 | 未测 | `failed_exchange_releases_claim_and_success_consumes_only_one_session`、`authorization_code_form_uses_pkce_verifier_and_callback_not_refresh_scope` |
| 账号管理 / 直接建号与重新授权 | 指定名、邮箱或缺省名，绑定组并加密写入，页面读回脱敏账号；重新授权可从原弹窗替换已有凭据 | 建号入库契约已编译，原弹窗流程待 Docker 联测 | 未测 | `code_creation_stores_credential_format_and_returns_redacted_group_binding`、ReAuthAccountModal.vue |

全量重构后需在 Docker 从原页面走完授权和重新授权，覆盖供应商拒绝、重复回调、服务重启、远端已消费但本地未完成的恢复与权限撤销。下一阶段核对旧站 Codex 会话导入格式、去重与授权。

**0641 · 账号管理 / 创建弹窗的令牌交换与 PAT 建号**

本轮计划为核对页面请求、两条路由的权限及回显格式，编译合成的 HTTP、字段与数据库契约。功能执行安排在全量重构后。

| 模块与子模块 | 场景与预期 | 实际结果 | 状态 | 复现依据 |
| --- | --- | --- | --- | --- |
| 工程 / Rust | 格式正确，默认与全特性的全目标均可编译，无 Clippy 警告 | 三项均退出 0 | 通过 | `cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets --locked -j 4 -- -D warnings` 及增加 `--all-features` 的版本 |
| 原前端 / 范围 | 保留原创建弹窗、视图与组件 | 98 个视图、247 个组件，缺失或为空的文件数为 0 | 通过 | `bash scripts/check-ui-scope.sh ../EasySub2api` |
| 管理密钥 / 权限与代理 | 普通用户无权访问，刷新权限无法建号；无效代理在发出受限刷新请求前拒绝 | 拒绝路径 HTTP 契约已编译，实际状态码、失效代理及执行中撤权待验证 | 未测 | `openai_creation_routes_check_tokens_proxy_and_independent_permissions` |
| 账号管理 / 独立交换 | 兼容 rt 别名，可指定 client_id。返回数值类型到期时间，未轮换时返回空字符串 | 字段和输入优先级契约已编译，页面验证及供应商兼容待测 | 未测 | `caller_exchange_returns_numeric_expiry_and_empty_unrotated_token`、`caller_token_prefers_nonblank_primary_and_trims_alias` |
| 账号管理 / PAT 创建 | 按已验证邮箱命名，凭据加密，回显脱敏；默认分组、显式跳过和手动选组分别生效。扩展字段不能覆盖验证身份 | 入库契约已编译，事务执行、页面刷新及后台隐私确认待测 | 未测 | `verified_pat_creation_preserves_local_settings_and_default_group_choice` |

下一阶段接入浏览器授权码流程。Docker 验收需要覆盖供应商拒绝、代理过期或改变、交换后建号失败的恢复、授权撤销、隐私确认和 UI 提示。上一轮的供应商动态身份头兼容差异继续保留在计划内。

**0640 · 账号管理 / 已保存 OpenAI 账号刷新**

本轮计划为核对三个刷新入口、凭据轮换顺序及异常回包，并编译对应契约。供应商交互用例使用回环地址与合成值。

| 模块与子模块 | 场景与预期 | 实际结果 | 状态 | 复现依据 |
| --- | --- | --- | --- | --- |
| 工程 / Rust | 格式、默认与全特性的全目标编译无警告 | 三项均退出 0 | 通过 | `cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets --locked -j 4 -- -D warnings` 及增加 `--all-features` 的版本 |
| 原前端 / 页面范围 | 固定上游视图与组件文件齐全 | 检查 98 个视图、247 个组件，缺失或为空的文件数为 0 | 通过 | `bash scripts/check-ui-scope.sh ../EasySub2api` |
| 账号管理 / 单个及批量刷新 | 管理员可刷新，普通用户拒绝。缺少凭据、PAT 前缀错误或类型不符时返回对应错误，批量计入失败 | HTTP 契约已编译，待执行 | 未测 | `openai_refresh_validates_account_and_pat_before_rotating_or_writing` |
| 账号管理 / OAuth、PAT 与订阅 | 表单交换保留未轮换的令牌。PAT 回包校验完整身份并脱敏错误。个人套餐与工作区到期时间匹配 | 回环供应商、字段及工作区契约已编译，待执行 | 未测 | src/accounts/refresh/openai/tests.rs |
| 存储 / 刷新与并发编辑 | 先保存轮换密文，后续请求无法再次取得租约；管理员中途编辑后，订阅查询无法覆盖新凭据 | SQLite 契约已编译，待执行。进程退出与恢复另需 Docker 演练 | 未测 | `rotation_is_durable_while_optional_lookup_holds_the_lease` |
| 账号管理 / 原页面与供应商 | 按原页面执行单个和批量操作，对照授权、成功回显、隐私状态与代理行为 | 未启动 Docker 或联系供应商，凭据请求的动态客户端身份头有待对齐 | 未测 | 固定版 openai_oauth_service.go、openai_codex_pat_service.go 及原账号管理页 |

后续开发接入创建弹窗的令牌交换和 PAT 创建。全量实现后在 Docker 执行上述场景，单列权限、冲突、轮换后中断和回退演练的实际结果。

**0639 · 网关客户端限制设置及账号编辑**

本轮计划为核对固定上游默认值、设置接口和账号开关的契约，编译迁移与回归用例。功能执行安排在全部模块接入之后。

| 模块与子模块 | 场景与预期 | 实际结果与状态 | 复现依据 |
| --- | --- | --- | --- |
| 工程 / Rust | 格式、默认和全特性全目标严格检查通过 | 通过，两个 Clippy 进程均返回 0 | `cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets --locked -j 4 -- -D warnings` 及 `--all-features` 版本 |
| 工程 / 原页面、默认设置及样本 | 文件齐全，六个迁移键名与 Rust 一致，四条默认规则和固定 Go 版本一致 | 通过，98 个视图和 247 个组件缺失或为空的数量为 0。逐字核对默认规则 JSON，合成 PG 样本通过 Python 语法解析 | `bash scripts/check-ui-scope.sh ../EasySub2api`，SQLite 0243，src/settings/codex_restrictions.rs，固定版 internal/pkg/openai/engine_fingerprint_signal.go，ast.parse |
| 系统设置 / 客户端限制 | 管理员保存六字段，普通用户被拒。核对版本、名单、无效规则整次回滚、缺省与显式 null、公共接口隔离 | 未测，HTTP 契约已编译 | gateway_client_restrictions_validate_and_round_trip_through_admin_settings |
| 账号管理 / 编辑与批量保存 | 新建 OAuth 与 setup-token 账号后读回标志，关闭后清除子项，批量写入后重新读取 | 未测，HTTP 契约已编译；原页面整套提交待 Docker 复核 | oauth_and_setup_token_editor_switches_survive_view_edit_and_bulk_save |
| 迁移 / 配置与升级 | 旧站设置逐字对账，0242 升级保留原探测配置，显式空数组在重新打开后仍存在 | 未测，升级用例已编译，PG 样本已更新 | client_restrictions_upgrade_preserves_probe_configuration_and_saved_empty_signals，scripts/legacy_candidate_fixture.py |

后续补齐 OpenAI 凭据刷新、OAuth 实际调用、运行时允许与拒绝分支以及网关页其余设置。在 Docker 中逐项核对 403、是否联系供应商、钱包与用量，再评定该功能。

**0638 · 旧账号计费探测迁移与后续刷新**

本轮计划为编译迁移、升级、绑定、到期排序及并发回写契约，并核对原页面文件。以下运行时用例安排在全量实现后的本地 Docker。

| 模块与子模块 | 场景与预期 | 实际结果与状态 | 复现依据 |
| --- | --- | --- | --- |
| 工程 / Rust | 格式及所有目标通过默认和全特性严格检查 | 通过。首次编译发现排序用例对缺少 Debug 的错误类型调用 unwrap，调整查询返回类型后复查通过 | `cargo fmt --all -- --check`，`cargo clippy --workspace --all-targets --locked -j 4 -- -D warnings` 及 `--all-features` 版本 |
| 工程 / 原页面及脚本 | 固定上游的视图组件齐全，候选库及备份脚本可解析 | 通过。核对 98 个视图、247 个组件，缺失或空文件 0；两个 Python 脚本通过语法解析 | `bash scripts/check-ui-scope.sh ../EasySub2api`，对 scripts/legacy_candidate_fixture.py 与 scripts/import-account-backup.py 调用 ast.parse |
| 迁移 / 源库与候选库 | 对账未删除账号的探测归档，保留旧全局开关、间隔；校验缺省、越界、无效值及目标冲突 | 未测，已编译设置契约，已扩充合成 PG 样本 | scripts/legacy_candidate_fixture.py，candidate_runner_matches_source_defaults_bounds_and_invalid_values |
| 账号管理 / 绑定、冲突、重跑 | 凭据、目标地址、有效头、代理或倍率冲突时整批回滚；正确绑定读回源快照；重跑保留管理员之后的编辑 | 未测，HTTP 契约已编译 | billing_probe_binding_checks_identity_and_restores_only_source_observations |
| 账号管理 / 后台探测与网关选路 | 未到期账号跳过，同期候选含新旧账号时按来源顺序截取 20 个；旧成功快照首次刷新失败仍保留有效期；在途改开关后拒绝旧结果，重新探测后选号反映新倍率 | 未测，排序、快照和回环供应商契约已编译。实测时还须覆盖同一代理 ID 下更改端点、口令及状态后的并发回写 | due_batch_uses_original_account_order_across_migrated_and_native_accounts，first_failure_after_import_sets_expiry_from_original_receipt_and_current_interval，legacy_cost_priority_uses_eligible_accounts_and_keeps_wallet_tariff |
| 数据库 / 0241 升级与恢复 | 原绑定及运行中的探测设置保留，新归档为空；恢复升级前数据库与密钥后核对绑定及后续变更 | 未测，升级契约已编译，回退演练待执行 | probe_archive_upgrade_preserves_live_runner_settings_and_prior_bindings，[迁移记录](migration-report.md) |

下一项实施原网关设置中的客户端限制。固定上游的 Codex 版本门控适用于开启相关选项的 OpenAI OAuth 账号，须随 OAuth 账号转发接入。全量重构后的首轮迁移验收将核对候选库、绑定后的原账号详情、后台刷新与重启。

**0637 · OpenAI API Key 账号的低倍率优先调度**

| 模块与子模块 | 场景及预期 | 实际结果与状态 | 复现依据 |
| --- | --- | --- | --- |
| 工程检查 | Rust 格式、默认及全特性严格 Clippy 通过，固定版页面文件齐全，迁移样本语法有效 | 通过。契约编译中发现测试使用了当前 chrono 特性未提供的取时函数，改用 SystemTime 后两种 Clippy 均返回 0。98 个视图和 247 个组件缺失或为空的数量为 0 | cargo fmt --all -- --check，cargo clippy --workspace --all-targets --locked -j 4 -- -D warnings 及 --all-features 版本，bash scripts/check-ui-scope.sh ../EasySub2api，ast.parse 检查 scripts/legacy_candidate_fixture.py |
| 数据访问 / 选号 | 在途回执按账号使用索引 | 通过静态查询计划检查。使用内存中的空表结构编译 EXPLAIN QUERY PLAN，返回 SEARCH m USING INDEX message_inflight_account (account_id=?)；运行时性能待测 | src/accounts/openai_ws.rs 中的 candidates 查询，migrations/0020_metered_messages.sql 中的部分索引 |
| 设置与用户 Key / 开关、可用性及计费 | 管理员可保存，普通用户收到 403；低价账号占满并发或处于冷却时改选可用账号，实扣仍按用户费率。手动探测产生有效声明后改变下一次选号，保留本地账号计费倍率 | 未测，使用本地合成供应商的 HTTP 契约已编译 | legacy_cost_priority_uses_eligible_accounts_and_keeps_wallet_tariff |
| 账号管理 / 探测快照 | 检查高峰开始、结束、失败时沿用有效快照、旧快照推算期限、零倍率及失效后回退 | 未测，边界用例已编译 | scheduling_uses_live_peak_and_only_fresh_success_data |
| 用户 Key / 压缩与 WebSocket | 已确认支持压缩的账号优先于较便宜的未知账号。已建立的 WebSocket 保持原账号并继续鉴权，新连接可选更便宜的账号 | 未测，HTTP 与 WebSocket 契约已编译 | legacy_compact_routes_accounts_normalizes_body_and_preserves_usage_endpoints，composite_ws_binds_the_effective_route_and_settles_only_verified_turns |
| 迁移 / 0240 升级及旧配置 | 升级默认关闭，新候选库保留原文字和高级调度标志，重复打开保留原 Fast 规则 | 未测。升级契约已编译，迁移样本通过 Python 语法检查 | cost_order_upgrade_defaults_off_without_touching_existing_fast_policy，scripts/legacy_candidate_fixture.py |

下一轮开发核对源库绑定账号的探测快照恢复。全量重构后在本地 Docker 逐项执行上述行为测试，并补录实际账号、费用、升级与回退结果。

**0636 · Responses WebSocket 规则、分组快速模式与计费恢复**

| 模块与子模块 | 场景及预期 | 实际结果与状态 | 复现依据 |
| --- | --- | --- | --- |
| 工程检查 | 格式及默认、全特性严格 Clippy 均通过，固定上游页面文件齐全 | 通过。三项 Rust 检查退出码均为 0。98 个视图和 247 个组件中缺失或为空的文件数为 0。另静态核对了回执插入的 30 列与绑定数量 | cargo fmt --all -- --check，cargo clippy --workspace --all-targets --locked -j 4 -- -D warnings 及其 --all-features 版本，bash scripts/check-ui-scope.sh ../EasySub2api |
| 用户 API Key / WebSocket | 修改策略后旧连接继续按握手规则处理，新连接的预热和付费首帧被拒时收到错误事件和关闭码 1008，拒绝的请求无出站帧及回执 | 未测。契约用例已编译 | composite_ws_binds_the_effective_route_and_settles_only_verified_turns |
| 分组 / 强制与免费快速 | HTTP 无等级请求被强制为 priority。WebSocket 对指定 GPT-6 模型优先强制 ultrafast。GPT-4.1 mini 可按 priority 出站、标准价扣款；分组强制的等级仍可被会话策略过滤 | 未测。契约用例已编译 | forced_ultrafast_depends_on_transport_and_resolved_model，composite_ws_binds_the_effective_route_and_settles_only_verified_turns |
| 钱包与用量 / 结算恢复 | 以 mini 的 10 个输入、5 个输出 token 为例，优先级成本为 0.00002100，免费快速的用户实扣为 0.00001200。中断后关闭分组开关，并行恢复只应追加一条对应扣款流水 | 未测。HTTP、钱包及用量明细断言已编译 | rejected_fields_retry_one_receipt_and_charge_the_actual_output |
| 数据库 / 0239 升级 | 已有 priority 回执保留原收费方式，重复打开不改写。新优惠回执只能选择 priority，创建后不能切换收费方式 | 未测。升级用例已编译 | priority_pricing_upgrade_keeps_pre_discount_receipts_at_priority |

后续开发继续处理网关设置与账号调度等未接入项。待全量重构后，在本地 Docker 执行上述用例，并补录实际出站等级、扣款流水、迁移升级与回退结果。

**0635 管理员网关策略、Responses HTTP 服务等级及迁移**

| 模块与子模块 | 本轮计划及预期 | 实际结果及状态 | 复现依据 |
| --- | --- | --- | --- |
| 工程 / 静态检查 | Rust 格式、默认及全特性严格 Clippy，通过固定版页面文件核对和迁移样本 Python 语法检查 | 通过。格式、两种 Clippy 与 Python 语法检查均返回 0。固定上游 98 个视图、247 个组件缺失或为空的数量为 0 | cargo fmt --all -- --check、cargo clippy --workspace --all-targets --locked（默认及 --all-features，均加 -- -D warnings）、bash scripts/check-ui-scope.sh ../EasySub2api、ast.parse 核对 scripts/legacy_candidate_fixture.py |
| 系统设置 / 规则读写 | 管理员能读写规则，普通用户写入返回 403，公开设置不显示规则。省略或 null 保留原规则，空数组清除，空模型模式返回 400 | 未测，HTTP 契约已编译 | fast_policy_settings_preserve_imported_rules_until_explicitly_replaced |
| 用户 API Key / 拦截、过滤和重试 | 全局阻断 fast 后无上游请求及付费回执；同一 Key 所有者的专属过滤规则优先，重试各次都移除 service_tier，仅扣一次 | 未测，HTTP 契约已编译 | rejected_fields_retry_one_receipt_and_charge_the_actual_output、imported_rules_apply_to_the_matching_owner_scope_and_model_in_order |
| 钱包及用量 / 出站等级与重启恢复 | 将 flex 强制改为 priority 后，mini 的 10 个输入、5 个输出 token 合计 0.00002100。人为中断扣款、清空策略后，用原等级恢复，读回用量分项；禁止改写既有回执的等级 | 未测，恢复及定点计价契约已编译 | rejected_fields_retry_one_receipt_and_charge_the_actual_output、service_tier_costs_keep_catalog_cache_precision |
| 数据迁移 / 旧设置及升级 | 旧 PostgreSQL 的规则原样迁入候选；0237、0238 升级及重新打开保留面板设置，既有回执无虚构等级 | 未测，Rust 升级契约已编译，Python 候选样本仅核对语法 | scripts/legacy_candidate_fixture.py、service_tier_upgrade_keeps_admin_rules_and_receipt_tiers_independent、versioned_price_upgrade_preserves_236_receipts_and_their_transports |

整页保存、WebSocket 逐帧处理、分组收费开关、并发扣款与实际旧库切换仍待覆盖。全量重构后在本地 Docker 执行场景，按轮次追加实测结果。

**0634 用户 API Key / 费率版本、结算恢复与使用记录**

| 模块与子模块 | 本轮计划及预期 | 实际结果及状态 | 复现依据 |
| --- | --- | --- | --- |
| Rust 与原前端 | 格式检查、默认和全特性严格 Clippy 通过，固定版页面文件齐全 | 通过。三个 Cargo 检查均返回 0，98 个视图与 247 个组件缺失或为空的数量为 0 | cargo fmt --all -- --check、cargo clippy --workspace --all-targets --locked（默认及 --all-features，均加 -- -D warnings）、bash scripts/check-ui-scope.sh ../EasySub2api |
| 原生定价 / 小额缓存与倍率 | nano 的单个缓存 token 按 0.000000025 计费，半倍率下基价和实扣分别舍入至 0.00000003、0.00000001 | 未测，单元契约已编译 | frozen_responses_rates_round_once_at_wallet_precision |
| HTTP、钱包与用量 / 中断恢复 | 人工阻断扣款，核对原回执状态、重复请求冲突、禁止修改费率、并行恢复与再次恢复；21 个 nano 缓存 token 的明细为 0.000000525 | 未测，HTTP 和 SQLite 联合契约已编译 | responses_http_accounts_for_unary_and_stream_without_enabling_ws |
| WS / 账号模型映射 | 复合分组别名映射到 GPT-4.1，按 10 个输入和 2 个输出 token 扣 0.00003600；上游报告越出本次费率家族时拒绝结算 | 未测，本地 WS 模拟供应商与钱包契约已编译 | composite_ws_binds_the_effective_route_and_settles_only_verified_turns |
| 压缩 / 计费模型与实际出站模型 | mini 的压缩映射发往 GPT-4.1，按原 mini 标准价结算 0.00001040，并保留实际请求端点 | 未测，显式压缩与自动转入压缩的契约已编译 | legacy_compact_routes_accounts_normalizes_body_and_preserves_usage_endpoints |
| SQLite / 0236 升级与重新打开 | 四种旧回执保留协议和原费率解释，已结算项不重复扣款 | 未测，从 0236 生成旧库的升级契约已编译 | versioned_price_upgrade_preserves_236_receipts_and_their_transports |

全量重构后在 Docker 实跑上述场景，另行核对跨账号切换的费率、并发请求、进程强制中断及备份回退。下一开发项为服务等级选价。

**0633 用户 API Key / OpenAI Responses HTTP 参数与输入兼容**

| 模块与子模块 | 本轮计划及预期 | 实际结果及状态 | 复现依据 |
| --- | --- | --- | --- |
| Rust 与原前端文件 | 格式和两种特性的严格 Clippy 通过，视图与组件齐全 | 通过。三个 Cargo 检查均返回 0，98 个视图与 247 个组件缺失或为空的数量为 0 | cargo fmt --all -- --check、cargo clippy --workspace --all-targets --locked（默认和 --all-features，均使用 -- -D warnings）、bash scripts/check-ui-scope.sh ../EasySub2api |
| 普通客户端 / 输出上限与重试 | 旧 max_tokens 传为原生上限；两者共存时原生值优先；上游明确拒绝后先提高预留，再重试；余额不足时停止；成功时按实际用量扣一次 | 未测。单元和经 HTTP、模拟供应商、SQLite 的联合用例均已编译 | native_limit_wins_and_normalization_leaves_client_fields_intact、rejected_fields_retry_one_receipt_and_charge_the_actual_output |
| Codex 客户端 / 请求体与预留 | 保留旧字段；只有旧字段时按模型路径的默认上限预留；两种客户端按目标模型过滤 verbosity，保留其余文本设置 | 未测。默认与全特性均已编译用例 | client_dialect_follows_headers_for_body_formatting、codex_legacy_limit_is_not_a_guaranteed_output_cap、verbosity_uses_the_mapped_model_and_preserves_text_format、上述 HTTP 用例的最后一次请求 |
| 文本消息 / 空图片占位 | 删除空 base64 占位和因此清空的消息，保留剩余文本；非空媒体继续接受计费准入校验 | 未测。结构用例和夹带占位的 HTTP 重试用例已编译 | empty_image_placeholders_preserve_real_media_and_tool_arguments、上述 HTTP 用例 |

遗留测试包括部署级 force_codex_cli 开关、其他模型的协议和价格、实际 Docker 账务及回退。全量实现后按普通客户端、Codex 请求、余额不足和并发重试逐项核对请求正文、回执、流水和使用历史。

**0632 账号管理、代理管理与用户 API Key / Anthropic 出站。**

| 模块与子模块 | 本轮计划及预期 | 实际结果及状态 | 复现依据 |
| --- | --- | --- | --- |
| Rust、前端文件 | 格式、全目标编译、固定版页面文件完整 | 通过，格式、默认与全特性严格 Clippy 均返回 0；98 个视图、247 个组件缺失或空文件为 0 | cargo fmt --all -- --check、cargo clippy --workspace --all-targets --locked（默认及 --all-features，均加 -- -D warnings）、bash scripts/check-ui-scope.sh ../EasySub2api |
| 原账号包导入 / 代理及扣费 | 导入后计数与付费 Messages 均经过指定代理；轮换口令后重建客户端，只为成功模型请求扣费 | 未测，合成本地代理契约已编译 | imported_anthropic_proxy_serves_count_and_messages_after_password_rotation |
| 用量与错误 / 凭据隔离 | 上游回显的代理口令不写入用量追踪 ID、不返回错误正文或响应头；损坏代理凭据在发送前报错 | 未测，同一用例已编译 | imported_anthropic_proxy_serves_count_and_messages_after_password_rotation |
| 自定义上游 / 地址与协议 | 同一固定源可带租户路径，拒绝其他源；验证编码斜杠、显式版本路径、Cloudflare 账号 REST 与原生网关、计数与 Messages 查询差异 | 未测，URL 契约已编译 | nonempty_malformed_origin_never_falls_back_to_official、messages_and_count_use_the_pinned_provider_paths、cloudflare_account_api_and_native_gateway_use_distinct_query_strings |

全量实现后用 Docker 按普通用户和管理员操作验证导入、轮换、计数、流式调用、拒绝、用量追踪及余额。真实代理协议、并发切换和运行期 DNS 处理仍待验收。

**0631 账号管理 / 绑定旧备份与源账号删除记录。**

| 模块与子模块 | 本轮计划及预期 | 实际结果及状态 | 复现依据 |
| --- | --- | --- | --- |
| 工程 / Rust、Python 与原前端 | 格式正确，默认及全特性全目标编译，原文件齐全 | 通过，两次严格 Clippy 零警告，三个改动的 Python 文件通过语法解析。98 个视图、247 个组件，缺失或为空 0 | cargo fmt --all -- --check、cargo clippy --workspace --all-targets --locked（默认及 --all-features，均加 -- -D warnings）、ast.parse、bash scripts/check-ui-scope.sh ../EasySub2api |
| 数据迁移 / 源库预检和候选库发布 | 核对软删除数量及微秒时间、用量归档数量和数据源摘要 | 未测，已更新 Docker 合成数据和逐项对账断言 | scripts/legacy_candidate_fixture.py 中的 verify_candidate、verify_profit |
| 账号导入 / 来源核验 | 已删除的源账号拒绝绑定，无账号和回执写入，返回与目标删除不同的原因 | 未测，HTTP 契约已编译 | bound_account_import_reconciles_sources_after_receipt_expiry |
| ZIP / 旧格式 | 可选包头显式 null 与省略均能通过预检，布尔、错误类型仍报错 | 未测，Python 用例已做语法检查 | test_explicit_null_headers_use_the_server_defaults、test_late_invalid_bundle_fails_before_first_post |
| 升级 / 0235 到 0236 | 保留旧候选库账号和停调状态，删除归档初始为空 | 未测，升级用例已编译 | deletion_archive_upgrade_preserves_known_source_ids_without_guessing_deletions |

全量实现后，在同一冻结快照上完成预检、发布、导入删除前的备份及正常停调账号，核对回执和实际新增行数，最后执行恢复演练。

**0630 账号管理 / 旧库绑定导入 Ollama 用量状态。**

| 模块与子模块 | 本轮计划及预期 | 实际结果及状态 | 复现依据 |
| --- | --- | --- | --- |
| Rust 与前端文件 | 格式正确、全目标全特性编译、原页面文件齐全 | 通过，Clippy 零警告。98 个视图、247 个组件，缺失或为空 0 | `cargo fmt --all -- --check`、`CARGO_TARGET_DIR=.cache/rust-check cargo clippy --workspace --all-targets --all-features --locked -j 4 -- -D warnings`、`bash scripts/check-ui-scope.sh ../EasySub2api` |
| 旧库 / 候选库预检 | 会话可解密、归档加密并回读，密钥缺失时报错 | 未测，合成归档用例已编译；PG 提取及完整发布链路待 Docker | bound_import_restores_the_source_session_only_for_the_original_identity、easyapi-users check-history |
| 账号绑定 / 数据与幂等 | 上传包中的受管值无效，恢复原开关、快照、更新时间、停调状态，重跑复用回执 | 未测，合成绑定用例已编译 | bound_import_restores_the_source_session_only_for_the_original_identity |
| 账号绑定 / 冲突 | 换 Key 或改代理拒绝绑定，同批代理回滚；已绑定同组被编辑时检测到冲突 | 未测，合成冲突用例已编译 | 同上 |
| 数据库 / 0234 升级和重开 | 旧绑定保留，归档表初始为空 | 未测，升级用例已编译 | ollama_archive_upgrade_keeps_old_bindings_and_starts_without_archived_sessions |

全量实现后用旧格式合成包演练只读预检、候选库发布、原页面读取、冲突回滚及恢复备份，逐项记录实际数量和结果。

**0629 账号管理 / Ollama Cloud 后台刷新。**

| 模块与子模块 | 本轮计划及预期 | 实际结果及状态 | 复现依据 |
| --- | --- | --- | --- |
| 工程与前端文件 | 格式、全目标全特性编译、上游文件范围 | 通过，Clippy 零警告。98 个视图、247 个组件，缺失或为空 0 | `cargo fmt --all -- --check`、`CARGO_TARGET_DIR=.cache/rust-check cargo clippy --workspace --all-targets --all-features --locked -j 4 -- -D warnings`、`bash scripts/check-ui-scope.sh ../EasySub2api` |
| 后台 / 到期与活动 | 同组活动参与选组，须配置会话和开关。成功后至少等待 15 分钟，失败遵守退避 | 未测，用例已编译 | ollama_activity_waits_fifteen_minutes_after_success_and_honors_failure_backoff、due_selection_uses_group_activity_and_requires_a_session_and_opt_in |
| 后台 / 请求失败 | 同组共享失败快照，再次自动查询须满足活动条件 | 未测，用例已编译 | scheduled_failure_updates_siblings_then_waits_for_new_model_traffic |
| 网关 / 账号准入 | 已配置用量的账号仍参与已支持的付费 HTTP 调度 | 未测，用例已编译 | usage_configuration_does_not_exclude_accounts_from_paid_http_selection |
| 迁移 / 0233 升级 | 保留索引与使用记录，默认全局关闭 | 未测，用例已编译 | ollama_scheduler_upgrade_preserves_the_group_and_leaves_global_refresh_disabled |

全量实现后在本地 Docker 验证上述场景，并补验多进程租约、进程退出、原页面操作与其他付费协议。

**0628 账号管理 / Ollama Cloud 手动刷新。**

| 模块与子模块 | 本轮计划及预期 | 实际结果及状态 | 复现依据 |
| --- | --- | --- | --- |
| Rust 与 UI 文件 | 格式、全目标全特性编译、上游页面文件完整 | 通过，Clippy 零警告。98 个视图、247 个组件，缺失或为空 0 个 | cargo fmt --all -- --check，CARGO_TARGET_DIR=.cache/rust-check cargo clippy --workspace --all-targets --all-features --locked -j 4 -- -D warnings，bash scripts/check-ui-scope.sh ../EasySub2api |
| 手动刷新 / 权限与前置条件 | 未登录、普通用户、非官方挂载、未配置会话分别返回对应错误 | 未测，HTTP 契约已编译 | ollama_manual_refresh_checks_access_mount_and_session_before_sending |
| 用量面板 / 设置页解析 | 读取套餐、时间和余额，合计分段宽度，按窗口去重模型请求数；识别登录页与缺少可识别用量的页面 | 未测，合成 HTML 契约已编译 | segment_totals_window_scoped_counts_and_reset_times_follow_the_settings_page，login_pages_take_precedence_and_optional_sections_can_be_absent |
| 刷新失败 / 保留上次数据 | 遇到跳转、拒绝、限流、超大响应、无效页或会话值回显时，仅保存允许的原因；遵守 Retry-After | 未测，合成响应契约已编译 | failure_snapshots_keep_last_success_and_only_expose_known_reasons |
| 组写入 / 冷却及并发变更 | 同组另一行刷新受 30 秒冷却约束；经本地代理等待上游时在同组替换会话，旧请求应返回 409，不覆盖新会话 | 未测，本地代理并发契约已编译 | group_edits_roll_back_together_and_rotation_detaches_the_changed_account，race_session_replacement |

后台自动刷新、源库迁移及原页面 Docker 行为测试仍待完成。

**0627 账号管理 / Ollama Cloud 会话与用量状态。**

| 模块与子模块 | 本轮计划及预期 | 实际结果及状态 | 复现依据 |
| --- | --- | --- | --- |
| Rust 与前端范围 | 核对格式、全特性全目标编译和上游页面文件 | 通过，Clippy 零警告。98 个视图、247 个组件，缺失或为空 0 个 | cargo fmt --all -- --check，CARGO_TARGET_DIR=.cache/rust-check cargo clippy --workspace --all-targets --all-features --locked -j 4 -- -D warnings，bash scripts/check-ui-scope.sh ../EasySub2api |
| 账号管理 / 权限、列表和详情 | 普通账号被拒；只有指定平台、类型与官方地址显示用量。缺会话时切换开关返回专属原因 | 未测，HTTP 契约已编译 | ollama_usage_editor_requires_admin_and_exposes_only_eligible_official_mounts |
| 会话与快照 / 保存、删除及组隔离 | 过滤无关 Cookie，格式可由 Go 兼容算法解密；跨平台组共享开关，按密文选择快照，换 Key 后分离，写入失败整组回滚 | 未测，合成契约已编译 | session_accepts_only_supported_cookie_names_and_uses_the_legacy_ciphertext_format，newest_configured_sibling_owns_switch_and_only_same_session_can_supply_snapshot，group_edits_roll_back_together_and_rotation_detaches_the_changed_account |
| 数据迁移 / 0232 升级及重开 | 保留原配置与不可解密账号，保留回填标记，重复打开可重试 | 未测，升级契约已编译 | ollama_group_upgrade_preserves_unreadable_rows_and_prior_settings_on_reopen |

手动刷新、后台执行和源库会话迁移仍待实施或核对。全量实现后在本地 Docker 按原页面验收，逐项追加实际结果。

**0626 系统设置 / Ollama Cloud 用量。**

| 模块与子模块 | 本轮计划及预期 | 实际结果及状态 | 复现依据 |
| --- | --- | --- | --- |
| 开发检查 / Rust 与页面文件 | 核对格式、全目标及全特性编译和上游文件 | 通过，Clippy 零警告。98 个视图、247 个组件，缺失或为空 0 个 | cargo fmt --all -- --check，CARGO_TARGET_DIR=.cache/rust-check cargo clippy --workspace --all-targets --all-features --locked -j 4 -- -D warnings，bash scripts/check-ui-scope.sh ../EasySub2api |
| 系统设置 / 权限、输入与隔离 | 普通用户被拒，管理员可单独保存 Ollama 配置，非法值保留上次有效配置，读取损坏记录返回通用 500 | 未测，HTTP 契约已编译 | ollama_refresh_settings_keep_their_own_bounds_storage_and_admin_permissions |
| 旧设置 / JSON 格式 | 可读取大小写混合、重复键和 null，错误的顶层结构或字段类型报错 | 未测，契约已编译 | legacy_settings_decode_scalars_in_wire_order |
| 迁移 / 配置原文、冲突与升级 | 区分缺失、空值和原文，重跑遇到已有行保留原值，0231 升级及重开保留两种设置 | 未测，迁移契约已编译 | ollama_usage_setting_preserves_absence_empty_and_original_bytes，ollama_settings_upgrade_from_231_preserves_existing_opencode_settings |

下一轮开发为 Ollama 账号用量与会话管理。真实数据迁移、恢复和本地 Docker 功能验收尚未执行。

**0625 账号管理 / OpenCode Go 后台刷新。**

| 模块与子模块 | 本轮计划及预期 | 实际结果及状态 | 复现依据 |
| --- | --- | --- | --- |
| 开发检查 / Rust、页面范围 | 核对格式、全目标及特性编译和固定上游文件 | 通过，Clippy 零警告；98 个视图、247 个组件，缺失或为空 0 个 | cargo fmt --all -- --check，CARGO_TARGET_DIR=.cache/rust-check cargo clippy --workspace --all-targets --all-features --locked -j 4 -- -D warnings，bash scripts/check-ui-scope.sh ../EasySub2api |
| 订阅组 / 到期时间 | 首次观测、成功后最短间隔、防抖、最长等待和失败退避符合原规则 | 未测，契约已编译 | activity_uses_success_floor_max_wait_and_failure_retry_time |
| 订阅组 / 选取与并发 | 禁用时不扫描，非租约持有者不能索引，组内包含非活动成员的最近使用时间，到期分组后再取 20 项 | 未测，SQLite 契约已编译 | scheduler_filters_before_limit_and_includes_activity_from_inactive_siblings |
| 后台 / 出站与持久化 | 同一组经合成回环代理进行一次尝试，失败快照同步给两个账号；无新活动时不重试，用户账单不变 | 未测，合成代理契约已编译 | due_worker_writes_one_group_failure_via_its_proxy_and_waits_for_new_activity |
| 迁移 / 0230 升级与重开 | 保存原账号密文与分组，标记待索引，全局默认关闭 | 未测，升级契约已编译 | opencode_scheduler_upgrade_preserves_the_group_and_only_marks_it_for_indexing |

下一项开发为 Ollama Cloud 用量管理。Docker 功能回归、实际调度及恢复对账仍待执行。

**0624 账号管理 / OpenCode Go 手动刷新。**

| 模块与子模块 | 计划及预期 | 实际结果及状态 | 复现依据 |
| --- | --- | --- | --- |
| 开发检查 / Rust | 核对格式、全目标与全特性编译 | 首次 Clippy 失败，随机抖动引用了仅在开发依赖中声明的 rand。改用现有运行时依赖 getrandom 后复查通过，零警告 | cargo fmt --all -- --check，CARGO_TARGET_DIR=.cache/rust-check cargo clippy --workspace --all-targets --all-features --locked -j 4 -- -D warnings |
| 页面范围 | 保留固定上游的页面与组件 | 通过，98 个视图、247 个组件，缺失或为空 0 个 | bash scripts/check-ui-scope.sh ../EasySub2api |
| 管理员账号 / 手动刷新准入 | 普通用户被拒；Zen 账号不符合条件；同组最近已有观测时返回 429 及剩余秒数 | 未测，HTTP 契约已编译 | manual_opencode_refresh_checks_group_cooldown_and_eligibility_before_network |
| 用量快照 / 三个窗口与退避 | 裸对象与 usage 包装均可读取，缺失窗口补零，401 保留上次成功的窗口与抓取时间，退避不早于有效重试提示 | 未测，契约已编译 | usage_response_and_backoff_preserve_last_success |
| 用量快照 / 响应边界 | 重定向、来源不符、鉴权失败、超限及非法 JSON 均转为固定失败原因 | 未测，合成响应契约已编译 | upstream_http_status_and_body_limits_are_sanitized |

下一轮开发接入后台调度与模型请求活动信号。真实代理、官方端点、进程重启、多请求争用和 Docker 操作测试留待全量验收。

**0623 账号管理 / OpenCode Go 用量列与订阅组开关。**

| 模块与子模块 | 计划及预期 | 实际结果及状态 | 复现依据 |
| --- | --- | --- | --- |
| 开发检查 / Rust | 核对格式及全目标、全特性编译 | 通过，Clippy 零警告 | cargo fmt --all -- --check，CARGO_TARGET_DIR=.cache/rust-check cargo clippy --workspace --all-targets --all-features --locked -j 4 -- -D warnings |
| 页面范围 | 核对固定上游页面与组件文件 | 通过，98 个视图、247 个组件，缺失或为空 0 个 | bash scripts/check-ui-scope.sh ../EasySub2api |
| 账号管理 / 管理员用量列与开关 | 同 Key 跨平台共享开关和快照，搜索列表可读取页外同组成员的快照，换 Key 后与原组分离，Zen 和带查询串的挂载地址不参与 | 未测，HTTP 契约已编译 | opencode_group_switch_and_snapshot_follow_exact_key_across_platforms |
| 迁移 / 分组索引 | 旧加密记录重新打开可补齐索引并保持原文和时间，从 0229 升级时损坏的独立记录保留待处理状态 | 未测，升级和重开契约已编译 | 同一 HTTP 契约的重开断言，opencode_group_upgrade_keeps_unreadable_legacy_rows_pending |

下一项开发为手动刷新、上游错误与争用处理，再接入按订阅组执行的后台任务。Docker 页面验收、供应商链路、迁移与恢复未测。

**0622 系统设置 / OpenCode Go 用量。**

| 模块与子模块 | 计划及预期 | 实际结果及状态 | 复现依据 |
| --- | --- | --- | --- |
| 开发检查 / Rust 与 UI 范围 | 核对格式、全目标编译及原页面文件 | 通过，Clippy 零警告。98 个视图、247 个组件，缺失或为空 0 个 | cargo fmt --all -- --check，CARGO_TARGET_DIR=.cache/rust-check cargo clippy --workspace --all-targets --all-features --locked -j 4 -- -D warnings，bash scripts/check-ui-scope.sh ../EasySub2api |
| 系统设置 / 权限与校验 | 普通用户被拒，管理员可保存。无效请求保留上次有效设置 | 未测，HTTP 契约已编译 | opencode_usage_settings_require_admin_and_keep_last_valid_configuration |
| 系统设置 / 旧配置 | 缺失与零值恢复默认，越界值按固定版截断，损坏的 JSON 返回通用 500 | 未测，契约已编译 | stored_settings_follow_legacy_read_rules |
| 迁移 / 升级与重跑 | 从 0228 升级后默认关闭。重新打开保留设置，导入区分缺失、空串和原文，目标冲突保留已有值 | 未测，契约已编译 | opencode_usage_upgrade_starts_disabled_and_keeps_saved_values_on_reopen，opencode_usage_setting_preserves_absence_empty_and_original_bytes |

账号级功能仍待接入。全量重构后在 Docker 核对设置页面、导入与备份恢复。

**0621 账号管理 / OpenCode Go 和 Zen 连接测试。**

| 模块与子模块 | 本轮计划与预期 | 实际结果及状态 | 复现依据 |
| --- | --- | --- | --- |
| 开发检查 / Rust | 格式和全目标、全特性检查通过 | 通过，Clippy 零警告 | cargo fmt --all -- --check，CARGO_TARGET_DIR=.cache/rust-check cargo clippy --workspace --all-targets --all-features --locked -j 4 -- -D warnings |
| 页面范围 | 核对固定上游文件数 | 通过，98 个视图、247 个组件，缺失或为空 0 个 | bash scripts/check-ui-scope.sh ../EasySub2api |
| 账号管理 / 模型与协议 | 固定协议覆盖自适应，首个自定义规则优先，显式空表回退 Chat，Go 和 Zen 分别选择 Qwen 的协议 | 未测，契约已编译 | overrides_and_ordered_rules_precede_mode_defaults |
| 账号管理 / 三类请求 | 管理员可按映射切换协议并使用专用地址，普通用户被拒；已完成文本按原顺序展示，中断返回错误，账单保持原值 | 未测，HTTP 契约已编译 | opencode_modal_routes_mapped_models_and_buffers_output_before_completion |
| 账号管理 / 响应恢复 | 原生 Responses 从终帧还原增量文本，Anthropic 根据块下标合并，未结束时无部分预览 | 未测，契约已编译 | buffered_text_and_terminal_errors_follow_wire_protocol |

下一项开发为 OpenCode Go 用量，官方供应商、完整 Docker 测试、迁移和对账仍待执行。

**0620 账号管理 / Antigravity API Key 连接测试。**

| 模块与子模块 | 本轮计划与预期 | 实际结果与状态 | 复现依据 |
| --- | --- | --- | --- |
| Rust 开发检查 | 格式、全部目标及特性通过检查 | 首次 Clippy 因可简化的布尔匹配失败。改用 matches! 后复查通过，零警告 | cargo fmt --all -- --check；CARGO_TARGET_DIR=.cache/rust-check cargo clippy --workspace --all-targets --all-features --locked -j 4 -- -D warnings |
| 前端页面范围 | 原视图与组件齐全 | 通过，98 个视图、247 个组件，缺失或为空 0 个 | bash scripts/check-ui-scope.sh ../EasySub2api |
| 连接测试 / Claude 模型与授权 | 普通用户被拒，管理员可用自定义前缀调用 /antigravity/v1/messages，空模型选择使用默认型号 | 未测，合成 HTTP 契约已编译 | tests/auth_http/account_connection.rs 的 claude_key_modal_maps_models_and_only_marks_forbidden_accounts |
| 连接测试 / 账号状态及用量 | 401 报错，403 停调，成功后恢复状态，用户消费计数保持原值 | 未测，同一契约已编译 | 同用例的账号详情及 message_calls 断言 |

后续开发继续 OpenCode。真实供应商、旧包导入和 Docker 页面行为留待全量功能测试。

**0619 账号管理 / Bedrock 编辑与连接测试，Vertex 共用接口复核。**

| 模块与子模块 | 计划与预期 | 实际结果与状态 | 复现依据 |
| --- | --- | --- | --- |
| Rust 开发检查 | 全目标及全特性通过编译检查 | 初查失败，Vertex 模块重复定义，两个发布商调用缺少接口 | Clippy E0428、E0425 |
| Rust 开发检查复查 | 恢复原调用接口、两个 Store 构造器与既有契约后重新检查 | 通过，格式通过，Clippy 零警告 | cargo fmt --all -- --check；CARGO_TARGET_DIR=.cache/rust-check cargo clippy --workspace --all-targets --all-features --locked -j 4 -- -D warnings |
| 原页面范围 | 核对固定版视图和组件 | 通过，98 个视图、247 个组件，缺失或为空 0 个 | bash scripts/check-ui-scope.sh ../EasySub2api |
| 账号管理 / Bedrock 签名及区域 | 模型按映射及区域解析；签名绑定实际正文，临时凭据带会话令牌 | 未测，契约已编译 | src/accounts/connection_test/bedrock/tests.rs |
| 账号管理 / 编辑与连接测试 | 编辑时保留已有密钥，缺凭据时按顺序展示开始、错误，成功响应显示首段文字 | 未测，契约已编译 | bedrock_editor_preserves_credentials_and_probe_errors_follow_start、invoke_reads_only_first_text_but_validates_the_entire_content_array |

下一项开发为 OpenCode。真实 AWS 签名验收、代理链路、Docker 页面行为及旧包迁移均待执行。

**0618 账号管理 / Anthropic API Key 和 Vertex 连接测试。**

| 模块与子模块 | 本轮计划与预期 | 实际结果与状态 | 复现依据 |
| --- | --- | --- | --- |
| 开发检查 / Rust | 格式及全目标、全特性 Clippy 通过 | 通过，零警告 | cargo fmt --all -- --check；CARGO_TARGET_DIR=.cache/rust-check cargo clippy --workspace --all-targets --all-features --locked -j 4 -- -D warnings |
| 开发检查 / 页面范围 | 固定版视图和组件齐全 | 通过，98 个视图、247 个组件，缺失或为空 0 个 | bash scripts/check-ui-scope.sh ../EasySub2api |
| 账号管理 / Vertex 模型及认证 | 映射目标保留原名，未映射的日期型号转为 @ 后缀，区域、项目和发布商形成固定 Google 地址，单有 API Key 无法代替服务账号凭据 | 未测，构造和 HTTP 契约已编译 | vertex_mapping_precedes_date_normalization、anthropic_uses_project_endpoint_with_region_and_dated_model、vertex_connection_rejects_invalid_credentials_before_test_start |
| 账号管理 / 流式显示 | 向弹窗发送 Claude 文本增量，message_stop、[DONE] 和正常 EOF 可完成，流内错误返回脱敏消息 | 未测，解析契约已编译 | connection_test/text.rs 的 text_deltas_stop_and_error_follow_the_modal_contract |
| 账号管理 / 直连 API Key | 普通用户返回 403；管理员可选 Bearer 或 x-api-key、覆写 beta 头，按通配映射调用。供应商 401 保留原状态，403 停调，成功恢复后继续保留调度开关 | 未测，本地 HTTP 合成契约已编译 | tests/auth_http/account_connection.rs 的 claude_key_modal_maps_models_and_only_marks_forbidden_accounts |
| 账号管理 / Cloudflare 路径和用户账单 | 账号 REST 端点省略 beta 参数，原生网关保留该参数；管理员测试不新增用户消费 | 未测，契约已编译 | cloudflare_account_api_and_native_gateway_use_distinct_query_strings 及上述 HTTP 契约的 message_calls 断言 |

真实供应商、旧账号包、代理转发、账务对账和本地 Docker 页面操作仍待全量验收。下轮开发为 Bedrock。

**0617 账号管理 / Vertex AI 编辑和 Gemini 连接测试。**

| 模块与子模块 | 计划与预期 | 实际结果与状态 | 复现依据 |
| --- | --- | --- | --- |
| 开发检查 / Rust | 格式一致，全目标全特性 Clippy 无警告 | 通过 | cargo fmt --all -- --check；CARGO_TARGET_DIR=.cache/rust-check cargo clippy --workspace --all-targets --all-features --locked -j 4 -- -D warnings |
| 开发检查 / 前端范围 | 保留固定上游全部视图与组件 | 通过，98 个视图，247 个组件，缺失或为空 0 个 | bash scripts/check-ui-scope.sh ../EasySub2api |
| 账号管理 / 编辑 | 可读写项目、区域、模型映射和临时停调规则，改普通字段时保留加密凭据，换钥后仅展示存在性 | 未测，HTTP 契约已编译 | tests/auth_http/account_connection.rs 的 vertex_editor_round_trips_public_fields_and_preserves_sealed_credentials |
| 账号管理 / API Key | 无项目走 Express，多区域按模型选址，映射后图像模型设置图像请求，忽略自定义 base_url | 未测，构造契约已编译 | vertex/tests.rs 的 express_and_project_urls_follow_mapped_model_and_region 和 connection_test/gemini.rs 的 vertex_api_key_maps_image_model_and_ignores_custom_base |
| 账号管理 / 服务账号 | 运行时生成 RSA 密钥，验证两种 PEM 格式的签名、有效期、受众、权限范围和 kid | 未测，签名契约已编译 | src/accounts/vertex/tests.rs 的 key_formats_and_claims_use_the_fixed_google_audience |
| 账号管理 / 错误处理 | 缺 Key、非法区域、错误 JSON 在模型请求前返回 SSE 错误，用户账单维持原值 | 未测，HTTP 契约已编译 | tests/auth_http/account_connection.rs 的 vertex_connection_rejects_invalid_credentials_before_test_start |

真实令牌交换、缓存并发与代理轮换、原页面操作、迁移恢复和账务对账均未测。下一项开发为 Anthropic Vertex 连接测试。

**0616 账号管理 / Gemini OAuth 连接测试。**

| 计划与场景 | 预期 | 实际结果与状态 | 复现依据 |
| --- | --- | --- | --- |
| Rust 格式、全部目标与特性 | 格式通过，Clippy 无警告 | 通过 | cargo fmt --all -- --check；CARGO_TARGET_DIR=.cache/rust-check cargo clippy --workspace --all-targets --all-features --locked -j 4 -- -D warnings |
| 上游页面范围 | 原视图和组件齐全 | 通过，98 个视图、247 个组件，缺失或为空 0 个 | bash scripts/check-ui-scope.sh ../EasySub2api |
| 账号管理 / AI Studio OAuth | 已有令牌、缺失到期、刷新失败与租约占用按相应分支处理 | 未测，合成 HTTP 契约已编译 | tests/auth_http/account_connection.rs 的 gemini_oauth_tests_use_current_tokens_without_api_key_mapping |
| 账号管理 / Code Assist | 带项目使用固定目的地和嵌套请求，OAuth 不套用静态模型映射 | 未测，构造契约已编译 | connection_test/gemini.rs 的 project_oauth_uses_code_assist_and_keeps_the_requested_model |
| 账号管理 / 图像响应超限 | 有效 JSON 超过配置上限时报告响应过大 | 未测，纠正了旧用例的无效 JSON 和未加载的大小配置，已编译 | tests/auth_http/account_connection.rs 的 Upstream response too large 断言 |

后续验收包括成功刷新、项目发现、并发编辑与取消、旧凭据导入。下一项开发为 Vertex AI 连接测试。

**0615 账号管理 / TypeSafe System One 连接测试。**

| 模块与子模块 | 场景与预期 | 实际结果与状态 | 复现依据 |
| --- | --- | --- | --- |
| 开发检查 / Rust | 全工作区格式、全部目标及特性编译 | 通过，Clippy 零警告 | `cargo fmt --all -- --check`，`CARGO_TARGET_DIR=.cache/rust-check cargo clippy --workspace --all-targets --all-features --locked -j 4 -- -D warnings` |
| 开发检查 / 前端范围 | 固定版视图及组件完整 | 通过，98 个视图、247 个组件，缺失或为空 0 个 | `bash scripts/check-ui-scope.sh ../EasySub2api` |
| 账号管理 / TypeSafe 请求与预览 | 模型固定 jev-latest，真实请求带 connection_test 问题；自定义基础路径末尾的 /V1/ 正确归一，预览保留原始空白和 UTF-8 字符边界 | 未测，HTTP 契约已编译 | tests/auth_http/account_connection.rs 的 typesafe_native_test_previews_json_and_recovers_after_key_denials |
| 账号管理 / 错误状态 | 401、403 标记错误，成功可恢复；非对象 JSON、超过 4 MiB 或敏感回显时返回错误，保留之前的错误状态 | 未测，契约已编译 | 同一用例的 auth、deny、invalid、oversize、echo |
| 用户用量 / 管理员操作隔离 | TypeSafe 测试不记用户消费 | 未测，契约已编译 | 同一用例的 message_calls 断言 |

下一项开发为 Gemini OAuth 连接测试。Docker 原页面操作、付费调用、旧包导入与最终对账尚待执行。

**0614 账号管理 / Gemini 原生连接测试及合成账号。**

| 模块与子模块 | 场景与预期 | 实际结果与状态 | 复现依据 |
| --- | --- | --- | --- |
| 开发检查 / Rust | 全工作区格式、全部目标和特性编译 | 通过，Clippy 零警告 | `cargo fmt --all -- --check`，`CARGO_TARGET_DIR=.cache/rust-check cargo clippy --workspace --all-targets --all-features --locked -j 4 -- -D warnings` |
| 开发检查 / 前端范围 | 保留固定版视图及组件 | 通过，98 个视图、247 个组件，缺失或为空 0 个 | `bash scripts/check-ui-scope.sh ../EasySub2api` |
| 账号管理 / Gemini 文本和图像 | 默认模型走原生流端点，别名精确命中图像模型，文本和图片在完成事件前送达，正常 EOF 可完成 | 未测，契约已编译 | tests/auth_http/account_connection.rs 的 gemini_key_tests_stream_native_text_and_images_with_exact_mapping |
| 账号管理 / 错误与调用边界 | 非法模型片段在出站前报错，HTTP 401 与流内错误使用安全提示，用户账单保持原值 | 未测，契约已编译 | 同一用例的 bad/name、reject、stream-error 和调用计数 |
| 账号管理 / 合成账号 | 布尔标记本地返回三个规定事件并恢复状态，字符串标记按普通账号处理 | 未测，契约已编译 | 同文件的 synthetic_ui_test_marker_precedes_platform_and_credentials |
| 账号管理 / Antigravity 原生分支 | gemini- 模型在原页面走 Gemini，其他协议按各自流程验收 | 未测 | 固定版 routeAntigravityTest，后续 Docker 检查 |

下一项开发为 TypeSafe 原生连接测试。全量 Docker 测试与迁移对账尚待执行。

**0613 账号管理 / API Key 图像连接测试。**

| 模块与子模块 | 场景与预期 | 实际结果与状态 | 复现依据 |
| --- | --- | --- | --- |
| 开发检查 / Rust | 格式、全目标及特性编译 | 通过，Clippy 零警告 | `cargo fmt --all -- --check`，`CARGO_TARGET_DIR=.cache/rust-check cargo clippy --workspace --all-targets --all-features --locked -j 4 -- -D warnings` |
| 开发检查 / 页面范围 | 固定版页面和组件完整 | 通过，98 个视图、247 个组件，缺失或为空 0 个 | `bash scripts/check-ui-scope.sh ../EasySub2api` |
| 账号管理 / 图像模型与档位 | 别名映射到图像模型；从建号、单账号修改和批量清空获得对应请求尺寸；旧包乱序和大小写按最低档解析 | 未测，契约已编译 | tests/auth_http/account_connection.rs 的 image_probe_uses_edited_tiers_and_returns_original_preview_events，src/accounts/openai_image_sizes.rs |
| 账号管理 / 预览 | 弹窗依次收到开始、修订提示词、PNG data URL、完成；空列表、格式错误、超限均报错 | 未测，契约已编译 | 同一 HTTP 契约的 custom、empty、invalid、oversize |
| 账号管理 / 图像测试失败与用量 | 上游 401、429 不写入鉴权停调、套餐和限流时间，管理员测试不产生用户账单 | 未测，契约已编译 | 同一 HTTP 契约的 denied、limited、账号详情与 message_calls |

下一项开发为 Gemini API Key 连接测试。原页面操作、Docker 验收和迁移对账待全量实现。

**0612 账号管理 / 普通文本连接测试。**

| 模块与子模块 | 场景与预期 | 实际结果与状态 | 复现依据 |
| --- | --- | --- | --- |
| 开发检查 / Rust | 全工作区格式、全部目标和特性编译 | 通过，Clippy 零警告 | `cargo fmt --all -- --check`，`CARGO_TARGET_DIR=.cache/rust-check cargo clippy --workspace --all-targets --all-features --locked -j 4 -- -D warnings` |
| 开发检查 / 前端范围 | 固定版页面和组件存在 | 通过，98 个视图、247 个组件，缺失或为空 0 个 | `bash scripts/check-ui-scope.sh ../EasySub2api` |
| 账号管理 / Responses 普通文本 | 原端点携带映射后模型和提示词；模拟上游等待客户端收到首段文字后才发完成帧 | 未测，受控 HTTP 契约已编译 | tests/auth_http/account_connection.rs 的 force_responses 与 release |
| 账号管理 / Chat Completions 普通文本 | 原弹窗收到协议状态、内容与完成；有 finish_reason 时 EOF 成功，缺少结束标记时 EOF 报错 | 未测，契约已编译 | 同一 HTTP 契约的 force_chat_completions、plain、truncated |
| 账号管理 / 流内错误与终帧 | Responses 单独收到 [DONE] 或失败事件应报错，Chat 可用 [DONE] 正常结束，非法 Chat JSON 报错 | 未测，契约已编译 | src/accounts/connection_test/text.rs 的 done_marker_requires_a_completed_response_only_for_responses |
| 账号管理 / 状态隔离与用量 | 普通文本测试保留压缩探测时间，无用户消费回执 | 未测，契约已编译 | 同一 HTTP 契约的账号详情及 message_calls 断言 |

下一项开发为 API Key 图像模型的尺寸选择与预览。原页面操作、Docker 回归和迁移对账待全量实施完成后执行。

**0611 账号管理 / OpenAI API Key 压缩能力探测。** 本轮计划和开发检查如下。功能契约已编译，执行安排在全量重构之后。

| 模块与子模块 | 场景与预期 | 实际结果与状态 | 复现依据 |
| --- | --- | --- | --- |
| 开发检查 / Rust | 全工作区格式、全部目标与特性编译 | 通过，Clippy 零警告 | `cargo fmt --all -- --check`，`CARGO_TARGET_DIR=.cache/rust-check cargo clippy --workspace --all-targets --all-features --locked -j 4 -- -D warnings` |
| 开发检查 / 前端范围 | 固定版页面和组件存在 | 通过，98 个视图、247 个组件，缺失或为空 0 个 | `bash scripts/check-ui-scope.sh ../EasySub2api` |
| 账号管理 / 压缩探测权限与请求 | 普通用户 403，管理员按普通模型映射发送原生触发项，成功收到结束事件且无用户消费 | 未测 | tests/auth_http/account_connection.rs |
| 账号管理 / 压缩探测状态 | 区分完整无压缩项、截断、401、429、恢复和非 200 的 2xx；上游回显的凭据不得成为套餐字段 | 未测 | 同一 HTTP 契约及 src/accounts/connection_test/compact.rs 单元契约 |
| 账号管理 / 并发修改 | 探测在途换密钥后旧结果不得覆盖新账号状态 | 未测 | 同一 HTTP 契约的 race 请求 |
| 账号管理 / 原页面操作 | 管理员从弹窗选压缩模式，查看逐项输出、重新打开编辑器核对结果 | 未测 | AccountTestModal.vue 及账号编辑器，全量后在 Docker 验收 |

下一项开发为普通文本连接测试。全量本地 Docker 验收、旧用户与账号包迁移以及恢复对账尚待执行。

**0610 旧式 Responses 压缩。** 本轮计划覆盖原账号批量编辑、出站模型和路径、同步计量、客户端 SSE 兼容与旧库升级。

| 模块与子模块 | 场景与预期 | 实际结果与状态 | 复现依据 |
| --- | --- | --- | --- |
| 开发检查 / Rust | 全工作区格式、全部目标和特性编译 | 通过，Clippy 零警告。初检发现当前 chrono 特性未启用 Utc::now，改用项目现有的系统时钟取值后复查通过 | `cargo fmt --all -- --check`，`CARGO_TARGET_DIR=.cache/rust-check cargo clippy --workspace --all-targets --all-features --locked -j 4 -- -D warnings` |
| 开发检查 / UI 范围 | 核对固定上游页面与组件 | 通过，98 个视图、247 个组件，缺失或为空 0 个 | `bash scripts/check-ui-scope.sh ../EasySub2api` |
| 账号管理 / 压缩设置 | force_on 优先于未探测候选，覆盖已有否定探测；批量关闭及清空专用映射后返回 compact_not_supported | 未测，契约已编译 | tests/auth_http/responses_http.rs 的 legacy_compact_routes_accounts_normalizes_body_and_preserves_usage_endpoints |
| API Key / 网关转发 | 显式 compact、嵌套 detail 和裸入口提升按实际后缀转发，保留租户查询参数，剪裁 store、stream、prompt_cache_key 和 max_output_tokens；非法后缀返回 404 | 未测，契约已编译 | 同一用例的 explicit、nested、promoted、bad-path |
| 用户用量及管理员统计 / 端点和扣款 | 用户明细按实际入口，管理员展示实际出站后缀和路径分布；旧式请求保持同步分类，缺少用量时返回 502，重放返回 409 | 未测，契约已编译 | 同一用例的 usage、admin/usage/stats、incomplete-meter 和扣款断言 |
| API Key / 旧客户端 SSE 兼容 | 字符串 TRUE 触发同步压缩；上游等待期间应先传心跳，再传压缩项和完成事件。缺少 total_tokens 的用量从兼容事件移除，钱包仍按已核算计数入账 | 未测，契约已编译 | 同一用例的 bridge 请求及受控上游等待 |
| 数据迁移 / 从 0227 升级 | 保留原生流式压缩标记、金额和钱包扣款，两次启动后结果一致 | 未测，契约已编译 | tests/session_upgrade.rs 的 legacy_compact_upgrade_preserves_native_v2_history |

后续 Docker 验收还需覆盖账号切换与在途对账、准入等待和慢客户端中断。下一轮开发接入账号连接测试的压缩能力探测。

**0609 原生流式压缩。** 本轮计划检查客户端触发条件、上游协商头、模型及账单归属，并覆盖升级前的普通流。

| 模块与子模块 | 场景与预期 | 实际结果与状态 | 复现依据 |
| --- | --- | --- | --- |
| 开发检查 / Rust | 格式及工作区全部目标、特性编译 | 通过，Clippy 零警告 | `cargo fmt --all -- --check`，`CARGO_TARGET_DIR=.cache/rust-check cargo clippy --workspace --all-targets --all-features --locked -j 4 -- -D warnings` |
| 开发检查 / UI 范围 | 对照固定上游文件 | 通过，98 个视图、247 个组件，缺失或为空 0 个 | `bash scripts/check-ui-scope.sh ../EasySub2api` |
| API Key / 原生压缩 | 旧式压缩关闭时继续走 Responses；协商头缺失时添加，已有其他值时追加，已声明时保留多行。历史压缩项和普通文本保留普通调用语义 | 未测，契约已编译 | tests/auth_http/responses_http.rs 的 streaming_compaction_uses_responses_and_marks_only_triggered_calls |
| 用户及管理员用量 / 压缩筛选 | 三次触发和两次普通流分别出现在两类筛选中；用户详情显示原入口，重复请求只产生原扣款 | 未测，契约已编译 | 同一用例的明细、列表和钱包断言 |
| 迁移 / 0226 升级 | 已有 HTTP 流仍归普通流，金额和扣款笔数在升级后两次启动保持一致 | 未测，契约已编译 | tests/session_upgrade.rs 的 native_compaction_upgrade_keeps_prior_http_calls_and_debits |

下一轮开发接入旧式 compact。功能测试与 Docker 验收在全量实现后执行。

**0608 旧账号自定义上游端点。** 本轮计划核对从原导入入口到实际出站 URI 的路径、查询参数、目标限制、代理及用量归属。

| 模块与子模块 | 场景与预期 | 实际结果与状态 | 复现依据 |
| --- | --- | --- | --- |
| 开发检查 / Rust | 格式、全目标及全部特性编译，Clippy 零警告 | 通过。开发中发现能力探测的共享 HTTP 构建函数缺少模块导出，补齐后重新检查 | `cargo fmt --all -- --check`，`CARGO_TARGET_DIR=.cache/rust-check cargo clippy --workspace --all-targets --all-features --locked -j 4 -- -D warnings` |
| 开发检查 / UI 范围 | 固定版页面和组件文件齐全 | 通过，98 个视图、247 个组件，缺失或为空 0 个 | `bash scripts/check-ui-scope.sh ../EasySub2api` |
| 账号管理 / 数据导入及代理 | 重复导入一个合成账号包后绑定分组，向保存的版本路径发出同步及流式请求，保留同名查询参数，去除 URL 片段，代理轮换后用量仍归原账号 | 未测，契约已编译 | tests/auth_http/responses_http.rs 的 responses_http_uses_the_saved_proxy_after_password_rotation，pinned、allowlisted |
| 部署 / 目标源和白名单 | 旧 YAML 允许本地模拟目标，环境覆盖可拒绝主机或私网，显式固定到其他端口也应拒绝。三个拒绝场景均无代理模型请求、回执和扣款 | 未测，契约已编译 | 同一用例的 private-denied、host-denied、pin-mismatch |
| 网关 / URL 兼容与诊断 | 根路径、已带端点、编码路径、不同版本段及查询尾斜线得到预期 URL。已识别的查询密钥以编码或解码值回显时被过滤 | 未测，契约已编译 | src/accounts/openai_ws/destination.rs 的路径用例及上述 HTTP 集成契约 |
| 部署 / 主机匹配 | YAML 的通配根域、子域、带端口项、IPv6 及私网限制按固定版规则匹配 | 未测，契约已编译 | src/gemini_config/upstream.rs 的 legacy_yaml_matches_host_port_and_wildcard_rules |

下一轮开发核对 Responses 压缩端点与用量标记。后续 Docker 验收还需覆盖真实 TLS、DNS 地址发生变化、SOCKS 转发、能力探测与计费探测。

**0607 账号代理与同步 Responses 终帧校验。** 本轮计划覆盖旧包代理绑定、口令轮换、同步与流式计费归属、损坏的代理设置及矛盾终帧。

| 模块与子模块 | 场景与预期 | 实际结果与状态 | 复现依据 |
| --- | --- | --- | --- |
| 开发检查 / Rust | 格式正确，全目标与全部特性编译，Clippy 零警告 | 通过 | `cargo fmt --all -- --check`，`CARGO_TARGET_DIR=.cache/rust-check cargo clippy --workspace --all-targets --all-features --locked -j 4 -- -D warnings` |
| 开发检查 / UI 范围 | 固定版视图及组件文件齐全 | 通过，98 个视图、247 个组件，缺失或为空 0 个 | `bash scripts/check-ui-scope.sh ../EasySub2api` |
| 用量 / 同步 Responses | 完成事件携带 incomplete 状态，返回 502；原回执保持 sending，没有用量历史和扣款，重复提交返回 409 | 未测，契约已编译 | tests/auth_http/responses_http.rs 的 buffered-mismatch |
| 用量 / 正常取消 | cancelled 事件携带 canceled 状态，保留响应状态并按同步输入 10、输出 2 入账 | 未测，契约已编译 | 同一文件的 buffered-canceled |
| 账号管理 / 旧账号包与代理 | 同一含代理的包导入两次，列表只有一条账号；原编辑入口绑定分组后同步请求到达带认证的本地模拟 HTTP 代理 | 未测，契约已编译 | 同一文件的 responses_http_uses_the_saved_proxy_after_password_rotation |
| 代理管理 / 凭据轮换 | 修改密码后流式请求使用新口令；同步及流式账单归该账号，回显口令的请求编号不入库，不转发相应响应头 | 未测，契约已编译 | 同一用例的代理 PUT、代理鉴权和 native_usage_history 断言 |
| 代理管理 / 配置损坏 | 代理密文损坏时在准入前返回 500，不发起额外代理请求，不增加回执或扣款 | 未测，契约已编译 | 同一用例末尾的损坏注入及计数断言 |

HTTPS 和 SOCKS 代理的握手与端到端行为尚待单独验收。下一轮开发核对自定义目标 URL 的解析及转发；本地 Docker 功能测试和迁移演练安排在全量重构后。

**0606 原生 Responses 流的创建时间、终帧输出与 SSE 分帧。** 本轮计划核对缺失字段、连续事件、终帧计量以及重建上限。

| 模块与子模块 | 场景与预期 | 实际结果与状态 | 复现依据 |
| --- | --- | --- | --- |
| 开发检查 / Rust | 格式、全目标与全部特性编译、Clippy 零警告 | 通过。首次编译发现测试断言依赖 Debug，连续事件处理的借用跨异步发送也曾编译失败；修正后全部通过 | `cargo fmt --all -- --check`；`CARGO_TARGET_DIR=.cache/rust-check cargo clippy --workspace --all-targets --all-features --locked -j 4 -- -D warnings` |
| 开发检查 / UI 范围 | 固定版视图与组件文件存在 | 通过，98 个视图、247 个组件，缺失或为空 0 个 | `bash scripts/check-ui-scope.sh ../EasySub2api` |
| 网关 / 文本流终帧 | 无空行的创建、增量、完成和 [DONE] 分帧；完成帧沿用给定时间，保留事件 ID，补回文本 | 未测，契约已编译 | tests/auth_http/responses_http.rs 的 stream-output |
| 用量 / 流式计费 | 正常终帧按上游输入 4、输出 1 登记为流式 | 未测，契约已编译 | 同一用例的 native_usage_history 断言 |
| 网关 / 创建时间 | 无时间的完成帧生成正时间戳；已输出后断流，合成失败帧沿用创建帧时间 | 未测，契约已编译 | 同一用例的 hello、interrupted |
| 网关 / SSE 重写与上限 | 多行 JSON 重写时保留 SSE 外层字段；预算耗尽时可接受上游提供的完整输出，缺少输出时报错 | 未测，契约已编译 | src/personal_keys/gateway/responses_ws/http/stream/terminal.rs 的两个单元用例 |

下一轮核对同步终帧类型与内层状态不一致的处理。全量重构后再执行以上用例、Docker 验收及迁移演练。

**0605 同步 Responses 收到上游 SSE。** 本轮计划核对同步输出、失败结果、用量归属和截断行为。

| 模块与子模块 | 场景与预期 | 实际结果与状态 | 复现依据 |
| --- | --- | --- | --- |
| 开发检查 / Rust | 格式、全目标与全部特性编译、Clippy 零警告 | 通过 | `cargo fmt --all -- --check`；`CARGO_TARGET_DIR=.cache/rust-check cargo clippy --workspace --all-targets --all-features --locked -j 4 -- -D warnings` |
| 开发检查 / UI 范围 | 固定版视图与组件存在 | 通过，98 个视图、247 个组件，缺失或为空 0 个 | `bash scripts/check-ui-scope.sh ../EasySub2api` |
| 网关 / 同步输出 | CRLF、连续帧、多行 JSON、原始完成项、分散的工具参数和推理可恢复；转换后移除旧 ETag | 未测，契约已编译 | tests/auth_http/responses_http.rs 的 buffered；http/buffered.rs 的三个单元用例 |
| 用量 / 同步计费 | 临时失败后成功归最终账号；确定性失败返回 502；已有有效用量的失败仍结算，重复请求返回 409 | 未测，契约已编译 | 同一 HTTP 用例的 buffered-switch、buffered-invalid、buffered-billed |
| 对账 / 截断响应 | 无终帧返回上游正文及媒体类型，回执保持 sending | 未测，契约已编译 | 同一 HTTP 用例的 buffered-cut |

下一轮开发核对真正流式响应的创建时间及终帧字段。上述行为待全量实现后在本地 Docker 验收。

**0604 原生 Responses / 流式换号、心跳与失败用量。** 本轮计划覆盖首个有效输出前后的换号边界、计费归属、部署超时配置和暂存上限。

| 模块与子模块 | 场景与预期 | 实际结果与状态 | 复现依据 |
| --- | --- | --- | --- |
| 开发检查 / Rust | 格式正确，全目标与全部特性编译，Clippy 无警告 | 通过 | cargo fmt --all -- --check；CARGO_TARGET_DIR=.cache/rust-check cargo clippy --workspace --all-targets --all-features --locked -j 4 -- -D warnings |
| 开发检查 / UI 范围 | 固定版页面、组件齐全 | 通过，98 个视图、247 个组件，缺失或为空 0 个 | bash scripts/check-ui-scope.sh ../EasySub2api |
| 网关 / 首输出前换号 | 创建帧与空占位后收到暂时失败或无用量、无输出的完成事件；备选账号成功，前一账号的头和数据不对外发送，最终账号仅有一笔扣款 | 未测，契约已编译 | tests/auth_http/responses_http.rs，stream-switch、stream-empty |
| 网关 / 心跳后换号 | 等待上游时客户端先收到 SSE 注释，随后从同一响应读取备选账号完成帧 | 未测，契约已编译 | 同一用例，heartbeat-switch |
| 系统设置 / 错误规则与用户用量 | 规则命中返回 422；已经有可信用量的失败帧仍保存相应账单 | 未测，契约已编译 | 同一用例，stream-policy、stream-billed-policy |
| 网关 / 输出后中断 | 已输出后的降载发送流内错误，隐藏失败响应的指令和元数据，结算有效的 10 个输入和 1 个输出 token；缺少终帧时保留待对账回执 | 未测，契约已编译 | 同一用例，stream-late、interrupted |
| 部署 / 超时与内存 | 校验两种首输出期限、高推理强度覆盖、默认关闭及上下限；暂存超过 64 KiB 后转入临时文件，8 MiB 上限拒绝追加且保留原内容 | 未测，契约已编译；等待响应头或首输出超时触发换号及账号停调须在 Docker 联调 | src/gemini_config.rs，first_output_timeout_respects_effort_and_requires_a_base_deadline；src/personal_keys/gateway/responses_ws/http/stream/stage.rs，spill_is_bounded_and_preserves_the_first_and_last_bytes |

下一阶段处理同步请求收到 SSE 的终止事件和输出重建，并补充恢复契约。以上功能、迁移和 Docker 演练均待全量重构后执行。

**0602–0603 原生 Responses HTTP 字段修正、会话历史与首 Token 统计。** 计划核对同账号重试的次数、余额、最终用量、历史重放及两种统计口径。

| 模块与子模块 | 场景与预期 | 实际结果与状态 | 复现依据 |
| --- | --- | --- | --- |
| 开发检查 / 代码 | 格式正确，全目标和全部特性通过静态检查 | 通过。首次编译发现契约断言要求错误类型实现 Debug，已收窄 JSON 辅助函数的错误类型并重新检查 | cargo fmt --all -- --check；CARGO_TARGET_DIR=.cache/rust-check cargo clippy --workspace --all-targets --all-features --locked -j 4 -- -D warnings |
| 开发检查 / 页面范围 | 与固定上游核对页面和组件 | 通过，98 个视图、247 个组件，缺失或为空 0 个 | bash scripts/check-ui-scope.sh ../EasySub2api |
| 网关 / 字段修正与计费 | 拒绝输出上限及单项 namespace 后成功；一次 RPM、一次扣款；余额不足时返回拒绝并释放回执 | 未测，已编译契约 | tests/auth_http/responses_http.rs，rejected_fields_retry_one_receipt_and_charge_the_actual_output |
| 网关 / 会话历史 | 首次失效重试；原会话重放时保留新密文；不同会话重新尝试；分组隔离且过期后可重新发送 | 未测，已编译契约 | 同一入口用例 encrypted-first、encrypted-replay、encrypted-separate；http/encrypted.rs 单元用例 |
| 设置与用量 / 首 Token | 只有完成事件返回文本时记录耗时；完成事件含用量但输出为空时，可见模式为空、语义模式有值；同步调用沿用空值 | 未测，已编译契约 | tests/auth_http/responses_http.rs，responses_http_accounts_for_unary_and_stream_without_enabling_ws；responses_ws/paid.rs 首 Token 事件矩阵 |

下一轮处理原生 SSE 的首次输出前拒绝、候选号及发送后的错误边界。功能测试、迁移对账和 Docker 回归均待全量重构后执行。

**0601 账号管理 / 连续失败后的模型冷却。** 本轮计划覆盖原生 Responses 请求、同账号其他模型、WebSocket 状态优先级，以及编辑账号时保留最新用量快照。

| 模块与子模块 | 场景与预期 | 实际结果与状态 | 复现依据 |
| --- | --- | --- | --- |
| 开发检查 / Rust | 格式一致，全部目标和特性编译，Clippy 无警告 | 通过 | cargo fmt --all -- --check；CARGO_TARGET_DIR=.cache/rust-check cargo clippy --workspace --all-targets --all-features --locked -j 4 -- -D warnings |
| 开发检查 / UI 范围 | 固定版本视图与组件文件齐全 | 通过，98 个视图、247 个组件，缺失或为空 0 个 | bash scripts/check-ui-scope.sh ../EasySub2api |
| 网关 / 原生 Responses HTTP | 一次 502 后的成功清零；随后连续两次 502 导致本模型短时不可用，日期型号仍能调用，账号仍为 active | 未测 | tests/auth_http/responses_account_state.rs，unavailable |
| 调度 / 冷却边界 | 第二次 10 秒、第三次 45 秒，30 分钟过期；模型及不同凭据版本相互隔离 | 未测 | src/accounts/openai_health/transient.rs，transient_streak_is_scoped_and_expires_independently_of_cooldown |
| 网关 / WebSocket | 服务端错误事件能识别 502 与错误类型；显式 529 或确定性 400 跳过短时失败计数 | 未测 | src/personal_keys/gateway/responses_ws/signals.rs，websocket_explicit_status_precedes_error_type；握手与流内行为待 Docker 联调 |
| 账号管理 / 429 窗口与编辑 | 详情返回归一化的 5 小时和 7 天窗口；编辑回送旧快照后仍能读到新值；含原账号凭据的套餐字段不公开 | 未测 | tests/auth_http/responses_account_state.rs，quota、echo-plan、stale |
| 账号管理 / 403 固定窗口 | 窗口过期后从 1 开始，新窗口中的后续命中保留首次截止时间 | 未测 | 同一用例，fixed_expiry |

当前没有执行功能测试或恢复演练。下一轮核对上游明确拒绝单个字段时可重试的请求形态、计费预留与最终失败行为，随后验证流式首个语义输出的边界。

**0600 账号管理 / Responses HTTP 拒绝状态与原管理控件。** 计划覆盖模型隔离、账号错误、403 计数清理、429 恢复时间和历史库升级。开发检查已执行 cargo fmt --all -- --check、全目标全特性 locked Clippy（拒绝警告）和固定上游 UI 范围脚本，三项通过。脚本核对 98 个视图、247 个组件，缺失或为空 0 个。

| 模块与子模块 | 场景与预期 | 实际结果与状态 | 复现依据 |
| --- | --- | --- | --- |
| 账号管理 / 模型调度 | 401 模型不存在只暂停当前模型，详情有截止时间，日期型号仍可成功调用 | 未测 | tests/auth_http/responses_account_state.rs，missing |
| 账号管理 / 403 恢复 | HTML 和 1010 跳过计数；解除临时停调后成功计量清计数；三次普通拒绝后错误并停调 | 未测 | 同一用例，html、blocked、forbidden |
| 账号管理 / 人工恢复 | 普通 401 和 402 停调；清错后手动打开调度才能继续使用 | 未测 | 同一用例，invalid、billing、schedulable |
| 账号管理 / 用量窗口与钱包 | 两个窗口均耗尽时按七天窗口恢复；GoUsageLimitError 支持天和小时组合；成功调用恰好三笔扣款 | 未测 | 同一用例，quota、go-quota、wallet_usage_debits |
| 数据升级 / 历史账号 | 连续打开升级后的库，旧状态、密文和截止时间逐项相同，403 计数为空 | 未测 | tests/session_upgrade.rs，forbidden_counter_upgrade_preserves_v225_runtime_and_starts_empty |

下一轮补模型连续失败的隔离、成功重置与窗口过期。以上契约待全量重构后在本地 Docker 执行。

**0599 原生 Responses / HTTP 拒绝、换号与错误规则。** 计划核对两个直连账号的请求次数、换号期间的幂等和 RPM，以及可诊断的客户端错误。以下均为已编写的契约，功能执行安排在全量重构后的本地 Docker 验收。

已运行 `cargo fmt --all -- --check`、`CARGO_TARGET_DIR=.cache/rust-check cargo clippy --workspace --all-targets --all-features --locked -j 4 -- -D warnings`、`bash scripts/check-ui-scope.sh ../EasySub2api`。Clippy 初次指出选择器函数指针类型过于复杂和账号字段判断可简化，已修正。最终三项通过，固定上游 98 个视图、247 个组件，缺失或为空的文件数为 0。

| 模块与子模块 | 场景与预期 | 实际结果与状态 | 复现依据 |
| --- | --- | --- | --- |
| 账号管理 / 过载冷却 | 单账号普通 529 最终返回 503、保留 Retry-After，账号进入冷却；通过管理员清除限流后可再次调度 | 未测 | `tests/auth_http/responses_http.rs` 的 overloaded |
| 钱包、消费记录 / 跨账号流式请求 | 首账号 502 后转备用，在备用账号等待时跨入口重复提交返回 409。客户端收到同一编号和完成帧，RPM 为 1，新增一笔扣款 0.00005000 | 未测 | 同一 HTTP 用例的 switch、backup_started 和 wallet_usage_debits 断言 |
| 钱包 / 换号失败回滚 | 注入备用回执写入失败，向客户端返回 500，备用未收到请求，无遗留占位或新增扣款 | 未测 | transfer-fault |
| 请求校验 / 最终错误 | 413 含上下文超限时仅请求一次；400 的 type、code、param 和脱敏后的消息返回前端，其他字段中回显过载词不触发换号 | 未测 | context、bad-param |
| 运维监控 / 错误规则 | OpenAI 规则将 400 改为 422，返回配置消息，开启跳过监控后不增加该状态的错误记录 | 未测 | mapped |
| 调度 / 请求级过载 | 仅一个可用账号且返回 slow_down 时，额外尝试一次，最终返回 503 server_error，账号无过载截止时间 | 未测 | capacity |
| 网关 / 重试响应头 | 保留合规秒数与过去或七天以内的 HTTP 日期，忽略非法值和超出七天的重试时间 | 未测 | `retry_after_preserves_accepted_dates_and_seconds` |

下一轮继续核对其他账号状态、模型冷却和 SSE 首次输出前的出错路径。

**0598 原生 Responses / HTTP 文本、消费记录与升级。** 本轮计划核对三个 POST 别名、独立 HTTP 选号、同步和 SSE 的公开输出、按实际用量计费及 0224 历史兼容。以下为开发期契约，等待全量重构后的本地 Docker 执行。

开发检查已运行 `cargo fmt --all -- --check`、`CARGO_TARGET_DIR=.cache/rust-check cargo clippy --workspace --all-targets --all-features --locked -j 4 -- -D warnings` 和 `bash scripts/check-ui-scope.sh ../EasySub2api`。已修正重复的端点分支、异步错误处理的借用和时钟特性依赖，最终三项通过。固定上游 98 个视图、247 个组件，缺失或为空的文件数为 0。

| 模块与子模块 | 场景与预期 | 实际结果与状态 | 复现依据 |
| --- | --- | --- | --- |
| 网关 / HTTP 入口 | 关闭 WS，凭个人 Key 调用两个别名得到原文本或终止事件，通过第三个别名重复提交返回 409。非法 stream、消息 ID 和对话续接 ID 返回对应的 400 | 未测 | `tests/auth_http/responses_http.rs` 的三个路径与参数校验用例 |
| 用户用量 / 同步、流式 | 每次 80 个未缓存输入、20 个缓存输入、10 个输出，各扣 0.00005000；按同步或流式筛选，WS 标志为假，使用配置的上游编号 | 未测 | 同一契约的 `native_usage_history` 及本人、管理员用量 API 断言 |
| 网关 / 拒绝与断流 | 明确 529 返回 503 和重试秒数并释放占位。已输出后缺少终止事件，发送失败帧，保留 sending；重复提交返回 409 | 未测 | 同一契约的 overloaded、interrupted |
| 钱包 / 中断恢复 | 注入扣款写失败，回执停在 metered；重开、两次恢复后新增一笔，三笔余额合计剩余 0.99985000 | 未测 | 同一契约的 recover |
| 存储 / 0224 升级 | 旧 Messages 同步、流式和原 WS 的类型、端点与费用保留，两次打开后三笔原流水无增减 | 未测 | `tests/session_upgrade.rs` 的 `responses_http_upgrade_preserves_old_transports_and_debits` |

下一轮核对明确拒绝后的可调度账号切换和计费幂等、账号冷却、确定性 400 的错误字段及 Retry-After 日期格式。所有 Docker 场景与真实迁移对账仍待执行。

**0597 原生 Messages / HTTP 换号、账号池及候选耗尽。** 本轮计划核对两种 API Key 转发模式、兼容性 400 部署开关、池模式重试和明确拒绝后的账务处理。已运行 `cargo fmt --all -- --check`、`CARGO_TARGET_DIR=.cache/rust-check cargo clippy --workspace --all-targets --all-features --locked -j 4 -- -D warnings`、`bash scripts/check-ui-scope.sh ../EasySub2api`。初次调整选号接口后全目标编译发现旧调用多传一个参数，已修正。最终三项检查通过，固定上游 98 个视图和 247 个组件缺失或为空的文件数为 0。下表功能均待全量重构后的本地 Docker 运行。

| 模块与子模块 | 场景与预期 | 实际与状态 | 复现依据 |
| --- | --- | --- | --- |
| 调度 / 普通 HTTP 错误 | 500 后备用账号成功只结算一次，备用账号也拒绝时返回最后的 429 并释放占位 | 未测 | `messages_http_failover_preserves_one_debit_and_reenters_after_503` 的 switch、exhausted |
| 部署 / 兼容性 400 | 默认返回原 400。隔离进程开启环境覆盖后，指定 beta 兼容性消息可换号，全部拒绝返回 502。其他字段提及关键字不触发 | 未测 | 同一 HTTP 契约的 bad-request、both-400，及 `compatibility_rejection_uses_only_the_reported_400_message` |
| 账号管理 / 池模式 | 次数、空状态码列表与默认规则生效。401 可在原账号恢复；耗尽后选备用。按配置重试的 502 耗尽后原账号暂停一分钟 | 未测 | `pool_defaults_overrides_and_empty_lists`、pool-recovers、pool-spent、pool-cooldown |
| 调度 / 单账号 503 | 无剩余账号时退避重选，RPM 限额 1 仍可成功，配置上限 1 时持续失败最多尝试两次 | 未测 | reenter、persistent-503 |
| 非流式 Messages / 计费 | 完整 200 正文损坏或普通用量字段类型不兼容时按 502 重选。传输中断或无法按当前费率核算时，仅发送一次并保留待对账回执 | 未测 | invalid-json、invalid-usage、interrupted-body、unverified-usage，及 `ordinary_response_rejects_only_incompatible_wire_types_before_accounting` |

明确上游 503、529 最终拒绝时的旧契约已改为检查释放占位。下一阶段记录 Responses HTTP 的契约，Docker 逐功能回归及迁移恢复演练仍待执行。

**0596 原生 Messages / SSE 传输限制与首帧前跨账号切换。** 本轮计划核对固定上游 sse_transport_limits.go、gateway_forward.go 和 failover_loop.go 的对应行为。开发阶段已运行 `cargo fmt --all -- --check`、`CARGO_TARGET_DIR=.cache/rust-check cargo clippy --workspace --all-targets --all-features --locked -j 4 -- -D warnings`、`bash scripts/check-ui-scope.sh ../EasySub2api`。静态检查最终均通过，98 个上游视图和 247 个组件缺失或为空的文件数为 0。期间修正了请求头生命周期、切换结果枚举大小和契约轮询写法。功能契约已编译，留待全量实现后在本地 Docker 执行。

| 模块与子模块 | 场景与预期 | 实际与状态 | 复现依据 |
| --- | --- | --- | --- |
| 部署 / SSE 配置 | YAML、环境覆盖和零值采用上游默认，非法上限应拒绝启动 | 未测 | `sse_limits_follow_yaml_environment_and_zero_fallbacks` |
| Messages / 事件分帧 | 跨块 CRLF、未结束行、EOF 均受限；默认允许大于 1 MiB 的合法事件，单事件 4097 行应中断并保留已报告的 17 个输入 token | 未测 | `events_enforce_wire_bytes_lines_and_unterminated_fragments`、`assert_interrupted_streams` |
| Messages / 慢客户端 | 超预算合法帧独占队列，消费帧或退出可唤醒生产者 | 未测 | `queued_bytes_apply_backpressure_until_read_or_disconnect` |
| 调度 / 首帧前换号 | 带幂等键的请求在换号前重发、未带幂等键的请求在换号后仍在途时重发，均应返回 409。切换后沿用原编号，内部换号不增加 RPM，第二个账号按请求各结算一次；已发送心跳后保留流内错误 | 未测 | `first_sse_rejection_switches_account_with_one_receipt_and_one_rpm` |
| 调度 / 终止与回滚 | 换号前撤销 Key 应返回 401，客户端离开或人为触发新回执写入失败时不向第二账号发送，拒绝占位应释放 | 未测 | 同一用例中的 revoke、cancel、rollback |

下一轮按原生 Messages 的 HTTP 拒绝状态核对换号；其他协议、运维后台任务、全量迁移演练和 Docker 功能回归继续在范围内。

**0595 原生 Messages / SSE 中断、运维记录及部分计费。** 本轮计划对照固定上游网关和 gateway_forward_partial_usage_test.go，核对首次输出、终止帧、已观测用量、幂等与恢复。以下契约安排在全量重构后的本地 Docker 执行。HTTP 复现入口为 `passthrough_text_returns_upstream_body_after_single_settlement`，其中 `assert_interrupted_streams` 核对普通模式的中断场景。

开发检查已运行 `cargo fmt --all -- --check`、`CARGO_TARGET_DIR=.cache/rust-check cargo clippy --workspace --all-targets --all-features --locked -j 4 -- -D warnings` 和 `bash scripts/check-ui-scope.sh ../EasySub2api`。首次全目标编译发现，暂存完整 Axum 响应会使任务无法跨线程。现已改为暂存响应头与接收端，发送首帧时构造响应。最终三项检查均通过，上游 98 个视图、247 个组件，缺失或为空的文件数为 0。

| 模块与子模块 | 场景与预期 | 实际与状态 | 复现依据 |
| --- | --- | --- | --- |
| Messages / 普通流错误 | 首帧过载返回 HTTP 503，已有输出时保留 HTTP 200 并发送错误帧。两次尝试均无扣费，运维分别保留 529、403 语义状态 | 未测 | first-overload、post-output-error |
| Messages / 透传 | 缺少结束帧时返回流内错误并结算已观测计数；含错误事件且有上游结束标志时保持原始帧。只有 DONE 的正常流按零用量结束 | 未测 | missing、error、late-error、no-start |
| 用户用量 / 部分计费 | 仅报告 9 个输入与 4 个缓存写入 token 时，用量、钱包及流水记一次 0.00001400，缺失的响应模型保留 NULL | 未测 | sparse-partial |
| 钱包 / 幂等与恢复 | 结算末端注入故障时钱包写入应回滚；重开库、执行两次启动恢复只扣一次。同一显式请求标识并发提交一次成功、一次 409 | 未测 | recover-partial、concurrent-partial；另有进程退出契约 `process_exit_on_either_side_of_commit_recovers_the_correct_receipt` |
| Messages / 超时及读取中断 | 普通模式输出后空闲超时、读取中断均保留 11 个已观测输入 token 并传回相应错误帧；终止帧之后连接重置仍能正常结束 | 未测 | idle、read-reset、reset |

剩余验证包括上游多账号切换、部署 SSE 限制、容器内真实 SDK 对流终止的处理及迁移恢复演练。

**0594 运维监控 / 网关错误记录。** 本轮计划对照固定上游的错误响应采集、过滤和用户历史查询契约。本轮实际运行 `cargo fmt --all -- --check`、`CARGO_TARGET_DIR=.cache/rust-check cargo clippy --workspace --all-targets --all-features --locked -j 4 -- -D warnings` 和 `bash scripts/check-ui-scope.sh ../EasySub2api`，均通过。固定上游 98 个视图、247 个组件，缺失或为空的文件数为 0。下表功能用例仅编译，待全量重构后在本地 Docker 逐项执行。

| 模块与子模块 | 场景与预期 | 实际与状态 | 复现依据 |
| --- | --- | --- | --- |
| 计数 / 用户错误历史 | 默认忽略计数，按配置忽略余额不足；开放记录后本人列表仍排除计数，他人详情 404；停用监控保留历史，恢复后继续记录 | 未测 | `ops_filters_count_errors_without_changing_history_or_billing` |
| 计数 / 上游拒绝 | 上游端点缺失和其他 404 的客户端文案各自保留，记录真实上游状态，不产生账单 | 未测 | `passthrough_count_uses_account_auth_and_preserves_beta_and_response_bytes` |
| Messages、计数 / 空池 | 过滤 Messages 的无账号响应，同时保留计数通用 503；诊断写入失败时仍返回原错误 | 未测 | `ops_empty_pool_filter_respects_the_response_of_each_endpoint` |
| Messages / 400 透传 | 客户端收到的取消标记应过滤；只有被隐藏的上游原文包含标记时应记录脱敏错误 | 未测 | `provider_rejections_report_client_and_provider_status_separately` |
| 运维 / 文本过滤 | 按前 8192 字节及解码后的消息匹配，兼容大小写、JSON 转义和强制忽略无效 Key | 未测 | `error_filters_use_only_captured_client_bytes_and_their_decoded_message` |
| Messages / 成功重试 | 400 修复、429 重试恢复后均应保留一个最终成功状态和一次上游拒绝；关闭监控时成功重试只结算；同一幂等键不能再次收费 | 未测 | `passthrough_text_returns_upstream_body_after_single_settlement` |

下轮补齐流已开始后的错误记录。运维后台任务、Docker 全量回归和迁移恢复演练均待执行。

**0593 运维设置和 OpenAI 用量比例暂停。** 本轮计划核对原页面表单、机器凭据权限、默认值与账号覆盖、旧库迁入及升级。开发检查运行 Rust 格式检查、Clippy 全工作区全目标及全部特性编译、UI 范围核查。首次 Clippy 提示浮点数否定比较可读性问题，已改为显式处理无效用量。最终 `cargo fmt --all -- --check`、`CARGO_TARGET_DIR=.cache/rust-check cargo clippy --workspace --all-targets --all-features --locked -j 4 -- -D warnings` 和 `bash scripts/check-ui-scope.sh ../EasySub2api` 均通过，固定上游 98 个视图、247 个组件中缺失或为空的文件数为 0。下表记录已编译、留待全量重构后运行的契约。

| 模块与子模块 | 场景与预期 | 实际与状态 | 复现依据 |
| --- | --- | --- | --- |
| 运维 / 高级设置弹窗 | 并发读写四组默认值，校验失败保留旧值，部分更新邮件时保留收件人，关闭监控后读写返回 404 | 已编译，未测 | `ops_dialog_round_trips_all_four_sections_and_enforces_monitoring` |
| 运维 / 管理 Key 权限 | 仅 ops.read 权限的 Key 不能管理设置，全权限 Key 可读写 | 已编译，未测 | `ops_settings_require_full_access_for_machine_credentials` |
| 运维 / 页面设置 | 查询模式规范化，采集间隔限于 60～3600 秒，旧库非法间隔回到 60 秒 | 已编译，未测 | `ops_settings_page_normalizes_query_mode_and_collection_interval` |
| 账号 / 普通 Codex 清单 | 设置全局比例、单窗口豁免和另一窗口覆盖后重新选号，清除覆盖恢复继承；比例暂停不产生持久冷却 | 已编译，未测 | `ops_quota_defaults_and_window_exemptions_change_ordinary_codex_selection` |
| 网关 / Responses WS | 达到运维比例时不拨号，恢复默认后可以拨号，握手期间还会重检独立的百分比停调规则 | 已编译，未测 | `paid_ws_rechecks_threshold_after_dial_without_charging_or_sending` |
| 迁移 / 候选安装及升级 | 八个原始键区分缺失、空值，末项冲突应回滚前项；从 0223 升级保留已有百分比阈值 | 已编译，未测 | `ops_candidate_settings_reconcile_raw_text_and_rollback_on_last_conflict`、`ops_settings_upgrade_preserves_percent_threshold_and_starts_without_overrides` |

复核 0592 的 Messages 契约时发现夹具创建的路由关闭了付费入口，现已改用启用付费入口的路由。该契约仍待执行。验收阶段还需从原页面操作、用实际客户端核对阈值变化、运行后台任务并演练迁移恢复。

**0592 账号管理 / Messages、count_tokens 和 Responses WebSocket 自动停调。** 本轮计划核对调度组的边界、窗口选择、上游握手后的二次准入及费用。以下契约已编译，等待全量实现后的本地 Docker 验收。

| 模块与子模块 | 场景和预期 | 实际与状态 | 复现依据 |
| --- | --- | --- | --- |
| 账号管理 / Anthropic 窗口 | 数字 1 和字符串 `"1.0"` 表示 100%，字符串 `"1"` 表示 1%；选择仍有效且较晚的重置时间 | 已编译，未测 | `anthropic_windows_use_database_number_types_and_latest_valid_reset` |
| Anthropic / Messages 与 token 计数 | 回退到健康候选，审查原组、目标组及无组冷却；全组超限返回 503，账单条数和余额符合预期，5 小时窗口亚秒截止向上取整 | 已编译，未测 | `anthropic_threshold_checks_only_the_scheduling_group_and_preserves_billing` |
| Responses WS / 付费文本 | 拨号期间下调阈值，握手后拒绝发送并保存冷却；再次请求不拨号，无用量账单或 RPM 记录 | 已编译，未测 | `paid_ws_rechecks_threshold_after_dial_without_charging_or_sending` |

静态检查已通过 Rust 格式、Clippy 全目标编译（含契约用例）和 UI 范围核查。固定上游的 98 个视图、247 个组件中缺失或为空的文件数为 0。全量实现后还须验收组合分组、并发调整、重启恢复、真实客户端握手和实际账务对账。下一项开发为运维全局和账号级用量比例暂停。

**0591 系统设置 / 平台停调与账号级覆盖。** 本轮计划核对设置读写语义、候选库迁入、普通清单冷却落库和回退影响。已运行 `cargo fmt --all -- --check`、`CARGO_TARGET_DIR=.cache/rust-check cargo clippy --workspace --all-targets --all-features --locked -j 4 -- -D warnings`、`bash scripts/check-ui-scope.sh ../EasySub2api`，均通过。上游 98 个视图和 247 个组件缺失或为空的文件数为 0。以下行为契约留待完整重构后运行。

| 模块与子模块 | 场景和预期 | 实际与状态 | 复现依据 |
| --- | --- | --- | --- |
| 系统设置 / 平台阈值 | 默认三项为 100；迁入越界值读取为 100；对象替换、null 保留，非法平台和越界写入返回 400 且旧值可回读 | 已编译，未测 | `account_scheduling_threshold_settings_replace_validate_and_read_legacy_rows` |
| 账号管理 / 账号覆盖与普通清单 | 固定账号可越过调度阈值，普通账号覆盖 100 暂免；清除覆盖后全组超限返回 503，账号详情显示 7d 窗口与实际期限 | 已编译，未测 | `ordinary_codex_selection_persists_threshold_reason_even_when_pool_is_empty` |
| 普通选号 / 快照适用性 | 账号值 75.5 按 76 评估，忽略失配 OAuth 身份或陈旧快照，同期限选较高使用率 | 已编译，未测 | `account_override_rounding_snapshot_age_and_oauth_identity_match_upstream` |
| SQLite / 0222 升级 | 通过服务启动入口升级，保留旧账号且不生成显式停调设置 | 已编译，未测 | `scheduling_threshold_upgrade_preserves_v222_accounts_and_starts_without_policy_rows`；空库由 HTTP 契约的 fixture 覆盖 |
| 旧库设置 / 候选安装与冲突 | 原文本逐字对账，目标已有记录时拒绝覆盖 | 已编译，未测 | `threshold_setting_migrates_original_text_and_rejects_overwrite` |

Docker 阶段还需执行完整旧库迁入、设置整节提交、并发更改阈值、窗口重置、重启及备份恢复。

**0590 账号管理 / OAuth 与 Spark 影子的远程模型清单。** 本轮核对固定上游的请求构造、清单筛选、凭据归属和 401 状态处理。已运行 `cargo fmt --all -- --check`、`CARGO_TARGET_DIR=.cache/rust-check cargo clippy --workspace --all-targets --all-features --locked -j 4 -- -D warnings` 和 `bash scripts/check-ui-scope.sh ../EasySub2api`，均通过。98 个视图、247 个组件中缺失或为空的文件数为 0。下列契约已编译，功能验收待全量重构完成后执行。

| 模块与子模块 | 场景和预期 | 实际与状态 | 复现依据 |
| --- | --- | --- | --- |
| 固定名单及普通调度 / OAuth 缺少访问令牌 | 两种入口均返回 502 和相同错误 | 已编写，未测 | `oauth_manifest_without_access_token_reports_same_error_for_pinned_and_scheduler` |
| OAuth 清单 / 请求目的地与凭据 | 忽略自定义 API Key 端点和认证覆写，携带授权账号与 FedRAMP 标记 | 未测 | `bearer_uses_official_destination_and_ignores_custom_provider_overrides` |
| 模型选择器 / 原生数据 | 无可见性变更时保留原字节，筛选后保留扩展字段；拒绝仅含 data 的响应 | 未测 | `native_oauth_catalog_preserves_response_bytes_until_group_filter_changes_it` |
| 普通 OAuth / 实时读取与鉴权失败 | 连续读取看到不同模型，第三次 401 且账号无刷新凭据时持久标记错误 | 未测 | `oauth_transport_reads_live_results_and_disables_at_only_account_on_401`，独立进程与环回模拟服务 |
| Spark 影子 / 母账号状态与并发轮换 | 母账号单独关闭调度仍可供健康影子使用；401 使母账号进入冷却，换证后旧请求不能禁用新凭据 | 未测 | `shadow_manifest_rejections_follow_credential_owner_and_ignore_rotated_credentials` |
| 调度 / OAuth 与 API Key 的错误分类 | OAuth 401 和自定义端点 404、405 分别可换号，403 均终止，429、503 可换号 | 未测 | `oauth_and_custom_api_statuses_keep_their_distinct_retry_rules` |

全量验收时还需覆盖迁入账号的实际面板操作、混合凭据固定组、真实客户端协商及重启后冷却状态。

**0589 API Key / 普通 Codex 模型清单与固定失败回退。** 已运行 `cargo fmt --all -- --check`、`CARGO_TARGET_DIR=.cache/rust-check cargo clippy --workspace --all-targets --all-features --locked -j 4 -- -D warnings`，均通过。首次编译发现当前 chrono 配置没有启用系统时钟接口，已改用仓库既有的系统时间转换方式并通过复查。UI 范围脚本核对了 98 个视图和 247 个组件，缺失或为空的文件数为 0。以下契约已编译，功能测试安排在全量重构完成后的本地 Docker 验收。

| 模块与子模块 | 场景和预期 | 实际结果与状态 | 复现依据 |
| --- | --- | --- | --- |
| 分组管理 / 固定失败回退 | 允许回退时重新尝试首选账号；换号前解绑下一候选后直接跳过，余下同优先级先选从未使用者 | 契约已编写，未测 | `scheduled_manifest_reselects_live_members_after_pinned_failure` |
| API Key / 普通模型清单 | 保留上游同 slug 的两条描述；API Key 端点的 401 立即结束；404 后池耗尽时保留 502 及 404 错误信息 | 未测 | 同一 HTTP 契约，环回模拟服务记录访问次序 |
| 账号管理 / 调度次数 | 默认 12 个候选均失败时最多尝试 11 个；配置 0 或负数时最多换 3 次 | 未测 | 同一 HTTP 契约及 `manifest_switch_budget_follows_deployment_and_handler_defaults` |
| 账号管理 / Codex 额度暂停 | 账号阈值触发暂停；显式禁用、窗口重置、快照达到两小时后解除；绝对重置时间优先 | 未测 | `codex_quota_pause_obeys_reset_and_snapshot_age` |

下一轮开发补高级调度资格和 OAuth 清单；验收时还需覆盖导入账号、并发变更和服务重启。

**0588 API Key / 固定自定义上游的 Codex 清单。** 计划核对读取事务边界、固定顺序合并、上游格式、条件请求、缓存边界与错误。编译期间修正了契约模块路径和同一 SQLite 连接的再借用。实际运行 `cargo fmt --all -- --check`、全工作区全目标全特性严格 Clippy（锁定依赖，独立缓存 .cache/rust-check）及 UI 范围脚本，均通过。98 个视图、247 个组件中缺失或为空的文件数量为 0。以下行为契约已编译。

| 模块与场景 | 预期 | 实际与状态 | 复现依据 |
| --- | --- | --- | --- |
| 固定账号 / 首个账号较慢、第二个失败、第三个返回标准列表 | 仍选第一个成功账号的描述，保留扩展字段和嵌套字段，合并第二个可用模型 | 已写入契约，未执行 | HTTP 契约 `pinned_manifest_fetches_in_config_order_and_negotiates_client_etag`，使用独立进程与环回模拟服务 |
| 条件请求 / 相同最终 ETag | 第二次返回 304；成功账号使用新鲜缓存，失败账号重试，两轮共发出四次上游请求 | 未测 | 同一 HTTP 契约 |
| 固定账号 / 官方 API Key 端点 | 返回 502 及上游错误分类 | 未测 | HTTP 契约 `pinned_manifest_rejects_official_api_key_endpoint_before_network` |
| 分组清单 / 同名、无 slug、隐藏及自动模型 | 按配置顺序去重，按选择显式显示自动模型，两种响应数组都移除退役 ID | 未测 | `pinned_merge_preserves_first_envelope_and_filters_after_deduplication` 和 `retired_ids_are_removed_from_both_remote_arrays` |
| 缓存 / 新鲜、旧值、过期和容量 | 30 秒后可复用旧值并刷新，5 分钟后过期，第 65 条淘汰最旧条目 | 未测 | `shared_cache_ages_from_last_success_and_evicts_oldest` |

Docker 阶段还需验收上游 304 重验证、密钥与代理轮换、取消请求后的共享刷新、全部失败回退，以及迁入账号重启后从原客户端读取。

**0587 API Key / GPT 公开别名与自定义型号。** 计划核对模型清单兼容性及新增模板来源。已运行 Rust 格式检查、全工作区全目标全特性 Clippy（锁定依赖、禁止警告），均通过。GPT‑5.1 模板与固定上游文件逐字节一致。UI 范围检查通过，98 个视图、247 个组件，缺失或为空的文件数为 0。

| 模块与场景 | 预期 | 实际与状态 | 复现依据 |
| --- | --- | --- | --- |
| API Key / 已发布型号、未知型号和日期别名同组 | 同一请求按公开名返回三项，原 Sol 窗口 500000，自定义 GPT‑6-preview 默认 none，GPT‑5.6 日期目标最大窗口 872000 | 已编译，未测 | HTTP 契约 `configured_codex_list_keeps_known_and_custom_gpt_aliases_together` |
| 模型清单 / 提供商前缀、原始拼写与未识别后缀 | Spark 显示目录展示名；区分日期与 preview 的最大窗口及服务层级；GPT‑5.1 返回对应指令 | 已编译，未测 | 单元契约 `non_default_gpt_names_keep_public_ids_and_family_specific_capabilities` |
| 模型清单 / 无效 Sol 日期及 Terra 后缀 | 生成普通 GPT 描述，使用 272000 窗口 | 已编译，未测 | 单元契约 `qualified_models_use_official_profiles_and_original_metadata_keys` |

下一步开发远程清单。全量实现后的 Docker 验收需覆盖实际客户端读取、条件请求及重启后读取已导入的账号映射。

**0586 API Key / 单组合分组 Codex 模型清单。** 格式检查通过。UI 范围检查通过，98 个视图、247 个组件的缺失或空文件数为 0。使用独立构建缓存运行 `cargo clippy --workspace --all-targets --all-features --locked -j 4 -- -D warnings` 通过，契约已编译。

| 场景 | 预期结果 | 实际结果与状态 | 复现依据 |
| --- | --- | --- | --- |
| 两个平台声明同一公开名 | 跨平台冲突限制为文本输入及空推理档位 | 未执行，未测 | HTTP 契约 `composite_codex_routes_precede_claims_and_respect_endpoints` 的 shared-model |
| 同名有 Responses 规则 | 规则优先于冲突归属，展示目标 Sol 的 500000 上下文 | 未执行，未测 | 同一契约的 picked-model |
| 仅有 Messages 规则 | 保留公开描述的 272000 上下文 | 未执行，未测 | 同一契约的 messages-model |
| 通用路由指向图像生成模型 | 文本选择器中省略该别名 | 未执行，未测 | 同一契约的 media-model |

Docker 阶段还需覆盖禁用、删除及优先级相同的规则、原库迁入后的路由清单与重启回读。

**0585 API Key / 单具体平台 Codex 模型清单。** Rust 格式检查通过。UI 范围脚本按固定上游核对 98 个视图、247 个组件，缺失或空文件为 0。本轮契约随 0586 在全工作区、全目标、全特性严格 Clippy 中编译通过。

| 模块与场景 | 预期结果 | 实际结果与状态 | 复现依据 |
| --- | --- | --- | --- |
| 模型目录 / DeepSeek、MiniMax 空组 | Codex 依固定顺序返回 2 个和 3 个专用型号，普通目录继续返回 Claude 默认清单 | 未执行，未测 | HTTP 契约 `concrete_codex_catalogs_use_platform_defaults_and_public_opencode_names` |
| 模型目录 / OpenCode Go 账号映射 | 清单显示 local-model；映射目标及其快照不覆盖公开描述的 272000 窗口 | 未执行，未测 | 同一 HTTP 契约的 opencode_go 分支 |
| 账号管理 / Gemini 与 Antigravity 映射 | 优先按原名精确、通配匹配，未命中时按归一化名查目标及上下文窗口 | 未执行，未测 | 单元契约 `concrete_accounts_resolve_original_model_before_normalized_alias` |
| 账号管理 / DeepSeek 空映射 | 识别重复的大小写混合 [1m] 后缀，拒绝未知名称，显式映射允许公开别名 | 未执行，未测 | 同一单元契约的 deepseek 分支 |

下一轮开发覆盖单组合组路由及跨平台冲突；功能验收在全量实现后的本地 Docker 环境进行。

**0584 API Key / 多组 Codex 清单。** 静态检查计划涵盖 Rust 格式、全工作区全目标全特性 Clippy、UI 范围和 GPT‑5.2 资源一致性。实际运行 `cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets --all-features --locked -- -D warnings`、`bash scripts/check-ui-scope.sh ../EasySub2api` 与模板文件 cmp，均通过。98 个视图和 247 个组件缺失或为空的数量为零。

行为用例状态为未测。HTTP 契约 `multi_group_codex_catalog_preserves_order_and_primary_visibility` 使用重复绑定、两个不同目标的同名映射及主组隐藏规则，预期公开模型依次为 first、shared、gpt-5.6-sol，shared 使用公开描述。单元契约 `published_text_catalog_builds_without_account_metadata` 遍历上游默认 OpenAI 文本目录，检查 GPT‑6 Sol 和 Astra 的推理及服务层级差异。两项已编译。实际功能结果待全量重构后的本地 Docker 验收，并需补验次组删除、组合组及重启后的回读。

**0583 API Key / Anthropic 与 Grok 单组 Codex 选择器。** 计划检查展示名、推理档位、窗口、自定义选择顺序、隐藏规则与图片输入。已运行 Rust 格式检查及全工作区全目标全特性 Clippy（锁定依赖、禁止警告），均通过。UI 范围脚本核对固定上游 98 个视图和 247 个组件，缺失或为空的文件数为 0。

行为场景均为未测。单元契约 `claude_and_grok_descriptors_keep_provider_specific_names_and_efforts` 覆盖 Claude 短名、日期和 thinking 后缀、Grok Build 两种别名及 4.6 的 xhigh。HTTP 契约 `anthropic_codex_picker_filters_default_and_account_models` 预期返回已选 Haiku 别名和 Opus 默认模型，并隐藏转发源。HTTP 契约 `grok_codex_picker_distinguishes_image_input_and_media_generation` 预期官方账号支持图片输入，加入自定义端点后共同能力只剩文本，两次均过滤媒体生成模型。这些契约已编译，实际运行结果待本地 Docker 验收。后续计划覆盖更多平台、跨组选择和远程失败回退。

**0582 分组管理 / Codex 共享别名与模型描述。** 计划检查冲突别名的完整／缺失快照、GPT‑6.2 固定能力、DeepSeek 默认描述、HTTP 合并列表及 ETag。首次 Clippy 在编译大型 JSON 宏时超过递归上限。将固定字段改为内置 JSON 模板后，`cargo fmt --all -- --check` 及 `cargo clippy --workspace --all-targets --all-features --locked -- -D warnings` 均通过。静态对照固定上游结构确认 42 个描述字段和 9 个消息字段，默认缺省项为可选字段 multi_agent_reasoning_effort，两份指令模板与来源字节一致。

行为场景均为未测。单元契约 `conflicting_aliases_use_public_descriptor_and_each_accounts_snapshot` 预期缺失快照时收起普通别名推理档位、输入限文本，快照齐全时取交集及较小窗口；`gpt62_targets_keep_fixed_agent_capabilities_after_sync` 预期窗口保持 1050000；`deepseek_defaults_apply_to_the_routed_target` 预期窗口 1000000。HTTP 契约 `configured_codex_alias_returns_official_model_fields_and_local_etag` 通过管理员接口创建两个组内账号，预期返回四个公开名并支持跨入口 304。实际运行结果待全量重构后的本地 Docker 验收。下一轮补其他模型族与远程清单。

**0581 分组管理 / Codex 清单名称变体与通配候选。** 计划核对名称识别边界、原始快照键、候选资格和条件请求。已运行 `cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets --all-features --locked -- -D warnings`，均通过。单元契约覆盖有效闰日、无效日期、Terra 后缀限制、转发与透传优先级，以及账号按各自查找键合并窗口。HTTP 契约 `configured_codex_alias_returns_official_model_fields_and_local_etag` 使用带前缀的映射值，预期两个公开别名分别返回 Sol 和 Terra 描述、按原键读取的 96000 窗口，以及跨入口 304。上述功能场景状态均为未测，实际结果待全量重构后在本地 Docker 获取。后续补验多账号目标冲突和远程清单回退。

**0580 账号同步元数据参与 Codex 清单。** 本轮计划核对多账号交集和正常 HTTP 入口。Rust 格式检查与全工作区全目标全特性 Clippy（锁定依赖且禁止警告）通过。单元契约涵盖冷却成员、推理与模态交集、工具冲突及缺少快照；HTTP 契约通过管理员入口构造带 Terra 元数据的账号并断言公开别名、窗口、输入类型与 ETag。契约仅完成编译。完整重构后须在 Docker 执行以上断言，并用旧账号导入数据复核同步前后、重启及回退行为。

**0579 Sol、Terra 可见清单。** 已执行格式检查及锁定依赖的全工作区全目标全特性 Clippy，两项通过。两个描述 JSON 已逐个核对 SHA-256，与固定上游文件一致。HTTP 契约 `configured_codex_alias_returns_official_model_fields_and_local_etag` 已编译，覆盖公开别名、返回顺序、媒体别名排除、上下文窗口、API Key 模式和跨入口 304。完整重构后在本地 Docker 执行行为验证，并补验同组 OAuth 与 API Key 混用、冷却与过期成员，以及切换版本后的 ETag。尚未启动 Docker 功能验收。

**0578 OpenAI 清单优先级与空池。** 计划检查显式及通配映射、冷却状态、转发隐藏和空固定名单回退语义。格式检查和全目标全特性 Clippy（锁定依赖、禁止警告）通过。HTTP 契约 `openai_codex_empty_pool_honors_pin_fallback`、`openai_configured_hidden_mapping_precedes_unavailable_pins` 及模型名筛选单元契约已编译，行为断言待执行。完整重构后需在 Docker 中分别验证冷却但仍可用于固定清单的账号、迁入的旧 UUID、多账号顺序、部分失败和真实上游响应。

0577 UI 范围检查已执行 `bash scripts/check-ui-scope.sh ../EasySub2api`，固定上游的 98 个视图和 247 个组件缺失或为空的数量均为零。

**0577 普通模型目录与 TypeSafe Codex 清单。** 静态检查计划为格式校验、锁定依赖的全工作区全目标全特性 Clippy，实际均通过。单元契约覆盖通配映射、自定义顺序、返回字段、client_version 与 ETag 匹配。HTTP 契约 `model_list_aliases_use_group_policy_and_codex_validators` 覆盖余额、缺失路由、两个普通入口和三个 Codex 入口的 200/304。以上契约已编译，尚未执行。完整重构后在本地 Docker 分别配置单组、多组、组合组、不可调度账号和 OpenAI 透传账号，对照上游响应字段、顺序及可见性，再独立验证固定账号及调度回退。

**0576 Codex 模型清单的旧账号引用。** Rust 格式与全工作区全目标全特性 Clippy（锁定依赖并禁止警告）通过。契约增加清单独立存在、两种规则并存、清单关闭、选项和顺序保留的断言。完整重构后须在 Docker 中迁入带清单的 OpenAI 分组，核对详情与列表回读、编辑保存、未绑定项、重跑导入、重启，再单独验证清单端点实际选取的账号和回退行为。本轮未执行功能断言。

**0575 迁移后的分组路由账号引用。** 已通过 Rust 格式检查及全工作区全目标全特性 Clippy（锁定依赖并禁止警告）。新增契约覆盖匹配来源、来源不符、缺少成员关系、账号已删除、本地 ID 及原始引用顺序。全量重构后执行契约和 Docker 迁移验收：对照旧库规则，分别用无来源和带来源的账号备份导入，核对后台详情、列表及实际选号，再重跑导入并重启服务检查结果。上述行为检查待执行。

**0574 计数请求按最近使用时间选号。** Rust 格式、全工作区全目标全特性 Clippy（锁定依赖并禁止警告）、Node 与 Python 脚本语法检查通过。全量重构后运行 `python3 scripts/smoke-messages.py --claude-fallback`。两个同优先级账号先使用 20 和 NULL 的时间值，再更新为 20 和 30。模拟上游分别核对两次计数请求收到的凭据和模型，最终检查账本及钱包笔数。行为断言待执行。

**0573 优先最早重置窗口。** Rust 格式、全工作区全目标全特性 Clippy（锁定依赖并禁止警告）、Node 与 Python 脚本语法检查通过。UI 范围检查核对 98 个视图和 247 个组件，缺失或空文件为零。全量重构后执行 `python3 scripts/smoke-messages.py --claude-fallback`，同优先级双账号先验证未来窗口早于另一账号时优先于负载率，再将该窗口改为已过期并核对下一次选号。待补验 YAML 与环境变量优先级、名单内账号及相同重置时间。Docker 行为断言未执行。

**0572 同优先级账号负载分配。** Rust 格式检查、全工作区全目标全特性 Clippy（锁定依赖并禁止警告）、Node 与 Python 验收脚本语法检查通过。全量重构后运行 `python3 scripts/smoke-messages.py --claude-fallback`。在停机的合成数据库中设置两个账号同优先级、并发上限均为 5、负载因子分别为 5 和 2。第一个账号保留一笔未结算请求；第二个账号负载从 0% 升至 50% 时，脚本核对下一笔调用是否由负载 20% 的第一个账号接收。实际凭据、发送模型、回执和钱包流水的断言待 Docker 验收。

**0571 优先账号满载时的选号。** Rust 格式、全工作区全目标全特性 Clippy（锁定依赖并禁止警告）、Node 与 Python 脚本语法检查均通过。全量重构后运行 `python3 scripts/smoke-messages.py --claude-fallback`。并发场景将首笔 Messages 保持在单槽优先账号上，检查 count_tokens 仍使用该账号、下一笔 Messages 使用普通账号，分别核对供应商收到的凭据和模型。两个合成 400 响应结束后核对账本笔数和钱包流水。Docker 行为断言本轮未执行。

0570 静态检查结果：首次 Clippy 检查发现当前 SQLite 驱动缺少 Json<Value> 解码实现，已改为读取 TEXT 后通过 serde_json 解析。随后 Rust 格式、全工作区全目标全特性 Clippy（锁定依赖并禁止警告）、Node 和 Python 验收脚本语法检查均通过。UI 范围检查显示 98 个视图和 247 个组件均存在且非空。

**0570 模型路由优先账号。** 全量重构后运行 Rust 匹配契约及 `python3 scripts/smoke-messages.py --claude-fallback`。回退目标组含两个合成账号，count_tokens 请求命中前缀规则时模拟上游检查第二个账号的鉴权与映射模型。其他请求仍使用常规账号。待另验优先账号冷却、已移出分组及候选并发饱和时的行为。上述功能断言本轮未运行。

0569 静态检查结果：`cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets --all-features --locked -- -D warnings`、`node --check scripts/check-messages.cjs` 均通过。UI 范围检查核对 98 个视图和 247 个组件，缺失或空文件为零。

**0569 无效请求回退配置与 Messages 准入。** 全量重构后运行 `python3 scripts/smoke-messages.py --claude-fallback`。源组同时设置普通回退和不同的无效请求回退组，模拟供应商对一笔请求返回 400。脚本核对该响应、发送次数、错误历史、正常请求的结算笔数及重启后钱包。行为断言待执行。

**0568 回退组账号精确别名计费。** Rust 格式检查、全工作区全目标全特性 Clippy（锁定依赖并禁止警告）、Node 与 Python 脚本语法检查全部通过。

全量重构后运行 `python3 scripts/smoke-messages.py --fallback-composite-target`。第二笔请求使用合成账号别名，模拟供应商检查实际发包模型；重启后核对该笔已结算行的别名、发送模型、回执模型和费用 0.00040000，并核对个人明细和仪表板。另一个精确别名指向未定价模型，预期返回 503 且上游命中数不增加。Docker 行为断言本轮未执行。

**0567 Anthropic 原组回退至组合组。** 实际通过 Rust 格式、全工作区全目标全特性 Clippy（锁定依赖并禁止警告）、Node 和 Python 脚本语法检查。UI 范围检查覆盖 98 个视图和 247 个组件，均存在且非空。

全量重构后执行 `python3 scripts/smoke-messages.py --fallback-composite-target`。目标组配置指向不同平台的 any 与 messages 规则，合成账号仅声明选号模型的映射。模拟供应商断言最终收到原请求模型，同时核对 count_tokens、原组倍率与重启后的账单。功能断言本轮未执行。

**0566 组合组普通回退。** 已执行 Rust 格式、全工作区全目标全特性 Clippy（锁定依赖且禁止警告）、Node 及 Python 验收脚本语法检查，均通过。UI 范围检查核对 98 个视图和 247 个组件，缺失或空文件为零。

全量重构后执行 `python3 scripts/smoke-messages.py --composite --claude-fallback` 和 `python3 scripts/smoke-messages.py --forwarded --claude-fallback`。前者从组合组进入 Anthropic 组；后者在组合回退组为两个可能的模型名配置冲突路由，断言实际发送模型仍由原组确定。均须核对 count_tokens、原组无绑定账号时 CLI 的调度拒绝、原组倍率与账单、重启后用量。上述功能用例尚未执行。

**0565 Claude Code 分组与普通回退。** 本轮计划和结果：Rust 格式检查、全工作区全目标全特性 Clippy、Node 和 Python 验收脚本语法检查均通过。UI 范围检查通过，98 个视图、247 个组件均存在且非空。

待完整重构后执行 `python3 scripts/smoke-messages.py --claude-fallback`。原组倍率 1 且无绑定账号，回退组倍率 3 且绑定合成账号；分别核对普通客户端转发、CLI 留在原组时的拒绝、count_tokens、已结算回执的原组倍率、钱包及重启后的用量。另有 Rust 契约覆盖缺失目标与循环。上述行为断言本轮尚未执行。

**0564 账号预热拦截。** 本轮 Rust 格式检查和验收脚本语法检查通过。首次 Clippy 检查发现运行时代码引用了测试依赖 rand，改用已有 getrandom 后，全工作区、全目标、全特性 Clippy 在锁定依赖及禁止警告模式下通过。UI 范围检查核对 98 个视图和 247 个组件，缺失或空文件为零。

全量重构后的 Docker 计划：导入开启开关的合成账号，执行普通和流式 Warmup、建议模式与 CLI 单 token 探测，核对响应内容、SSE 事件、模拟上游调用次数及重启后账本。另须验证关闭开关、相似但未命中的文本、流式单 token 探测、失败鉴权与余额不足。上述功能用例本轮均未执行。

**0563 原生 Messages 请求与有效强度。** 本轮静态检查计划和结果：Rust 格式检查、全工作区全目标全特性 Clippy（锁定依赖，警告视为错误）、`node --check scripts/check-messages.cjs` 均通过。普通请求验收脚本已增加 MAX 原样转发、重启后两种强度均为 max、仅开启 adaptive thinking 时省略字段的断言。功能验收待全量重构后执行，另须验证 SSE、透传、签名和预算重试、空库安装、从 0221 带历史行升级及备份恢复。

**0562 WebSocket 用量中的推理强度。** 已执行 `cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets --all-features --locked -- -D warnings`、`node --check scripts/check-ws-turns.cjs` 和 `python3 -m py_compile scripts/smoke-realtime.py`，均通过。全量重构后运行账号转发 Docker 场景，核对个人用量与重启后 SQLite 已结算行的请求强度、有效强度，包含 low → high、缺省补记及模型切换。空库和 0220 升级、旧行省略字段、管理员及受限视图与备份恢复均待验收。

**0561 账号推理强度覆盖。** 已执行 `cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets --all-features --locked -- -D warnings`、`node --check scripts/check-ws-turns.cjs` 和 `python3 -m py_compile scripts/smoke-realtime.py`，均通过。全量重构后运行 `python3 scripts/smoke-realtime.py --turns --account-forwarding`。模拟上游将检查首轮 low 被账号规则改为 xhigh 后受分组上限降为 high、summary 保留、续接时补入强度及切换模型后按最长前缀得到 medium，并对账结算笔数。功能断言待执行。

**0560 WebSocket 推理强度。** 实际执行 `cargo fmt --all -- --check` 和 `cargo clippy --workspace --all-targets --all-features --locked -- -D warnings`，均通过。新增策略契约覆盖单次匹配、降级、拒绝、空值和未知值，尚未运行。全量重构后在本地 Docker 核对两种字段的实际出站值、不同模型范围优先级、客户端收到 1008、拒绝时零回执和零扣款，以及分组策略改变后的幂等重交。

**0559 推理策略校验提示。** 已执行 `cargo fmt --all -- --check` 和 `cargo clippy --workspace --all-targets --all-features --locked -- -D warnings`，均通过。HTTP 契约新增对错误码和消息的同时断言，覆盖强度上限、动作、65 条规则、第二条为空、重复模型范围、非法匹配类型与超长模型名。功能用例及原页面提示待全量重构后在本地 Docker 验收。

**0558 分组推理强度策略。** 已执行 `cargo fmt --all -- --check` 和 `cargo clippy --workspace --all-targets --all-features --locked -- -D warnings`，均通过。新增 HTTP 契约覆盖创建时规范化、平台限制、重复来源、65 条规则、清除上限、null 保留映射、空数组清除以及失败回滚。契约尚未运行。全量重构后在 Docker 验证原页面保存与重启回读，再分别核对实际请求的映射、降级或拒绝。

**0557 分组回退配置。** 已执行 `cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets --all-features --locked -- -D warnings`，均通过。已编写 HTTP 契约，覆盖创建时设置两类回退、普通链成环、一跳限制、改为订阅时重检、null 保留、空字符串清除、目标不存在及 Claude Code 专属目标。契约待执行。全量完成后需在本地 Docker 核对原页面提交值、重启回读、网关实际切换、授权与计费。

**0556 分组视频模型价格。** 已执行 `cargo fmt --all -- --check` 和 `cargo clippy --workspace --all-targets --all-features --locked -- -D warnings`，均通过。新增 HTTP 契约覆盖旧价格原值保留、模型与分辨率别名冲突、免费档位、未知分辨率与负值、空表清除、错误类型与同批字段回滚。契约尚未执行。全量重构后从原页面修改分辨率价格，重启后回读，并独立核对一次视频请求的计费时长、价格及扣费流水。

**0555 分组翻译编辑。** 已执行 `cargo fmt --all -- --check` 和 `cargo clippy --workspace --all-targets --all-features --locked -- -D warnings`，均通过。新增 HTTP 契约覆盖旧译文原值保留、整表替换、重复语言、非法标签、100 与 101 字符边界、非法批次回滚及清空。契约待全量重构后运行。Docker 验收还需从管理员页面编辑翻译，在用户页面切换语言并核对重启后的显示和回退文本。

**0554 分组调度配置编辑。** 已执行 `cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets --all-features --locked -- -D warnings`，均通过。`bash scripts/check-ui-scope.sh ../EasySub2api` 发现 98 个视图及 247 个组件，缺失或空文件数为零。

新增 HTTP 契约覆盖 OpenAI、组合及 Anthropic 分组的开关保存、模型配置规范化、null 保留、空对象清空和非法批次回滚。全量重构后运行契约，并在本地 Docker 从原页面保存后重启回读。Live、Messages、Codex WebSocket 以及 Fast 请求的实际转发和计费需要独立验证。

**0553 账号转发规则管理。** 已执行 `cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets --all-features --locked -- -D warnings`，均通过。新增 HTTP 契约覆盖批量平台不匹配、规则规范化、独立保留白名单、单账号非法编辑回滚、退役来源、空对象清空，以及备份部分成功、原包重跑和规范化后查重。契约和本地 Docker 功能验收均待全量重构后运行。

**0552 OpenAI 账号级模型转发。** 本轮执行 `cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets --all-features --locked -- -D warnings`、`node --check scripts/check-ws-turns.cjs` 和 `python3 -m py_compile scripts/smoke-realtime.py`，全部通过。

全量完成后运行 `python3 scripts/smoke-realtime.py --turns --account-forwarding`。合成备份包含账号级精确规则、通配规则、冲突的旧映射和可形成二次匹配的目标名。检查首次转发优先级、独立新请求的通配匹配、上游实际模型、客户端回显，以及重启后按来源模型核对的账单笔数和金额。功能结果待执行后填写。

**0551 Responses WebSocket 分组模型转发。** 已执行 `cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets --all-features --locked -- -D warnings`、`node --check scripts/check-ws-turns.cjs` 及 `python3 -m py_compile scripts/smoke-realtime.py`，均通过。

全量完成后运行 `python3 scripts/smoke-realtime.py --turns --forwarded`。精确规则把退役来源模型转到组合路由，同一连接续接后，独立请求通过通配规则转到另一个明确版本。验收脚本核对上游实际收到的模型、回显别名、禁用路由、重启后各来源的请求笔数、发送模型与回执模型，以及总扣费。运行结果待填写。

**0550 Anthropic 分组转发。** 本轮计划检查 Rust 格式、全目标全特性 Clippy 和两个验收脚本语法。已执行 `cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets --all-features --locked -- -D warnings`、`node --check scripts/check-messages.cjs`、`python3 -m py_compile scripts/smoke-messages.py`，全部通过。

全量完成后运行 `python3 scripts/smoke-messages.py --forwarded --browser`。新增场景使用退役来源别名进行 Token 计数，再使用通配别名发送消息。分别核对上游载荷、组合路由响应名、个人与管理员用量、幂等和重启结算。原有无分组及仅组合路由场景仍需回归。上述功能用例尚未执行。

**0549 分组模型转发规则保存。** 本轮执行 `cargo fmt --all -- --check` 和 `cargo clippy --workspace --all-targets --all-features --locked -- -D warnings`，均通过。已编写 HTTP 契约，覆盖创建时去除两端空白、精确及通配规则、重复来源、非法目标、退役目标、空对象清空、null 与省略字段保留，以及非法批次回滚。全量完成后运行契约，并在本地 Docker 从原分组编辑页核对迁入规则的修改、清空及重启回读。功能结果待执行后填写。

**0548 付费 Responses WebSocket 首 token 耗时。** 本轮计划检查 Rust 格式、全目标全特性编译与 lint、两个合成网关验收脚本的语法。已执行 `cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets --all-features --locked -- -D warnings`，以及对 `scripts/check-ws-paid.cjs`、`scripts/check-ws-turns.cjs` 的 `node --check`，全部通过。

全量重构后运行 Rust 事件矩阵和本地 Docker 验收。检查非空增量后完成或客户端断开的记录满足 `0 <= first_token_ms <= duration_ms`，默认模式下输出前取消保留 null。连接中将设置从 visible 改为 semantic，检查原连接后续空输出完成仍为 null，新连接空增量后收到有效失败用量时记录首 token。上述功能用例均待执行。

**0547 OpenAI 首 token 计时设置。** HTTP 契约覆盖默认 visible、大小写归一、空串恢复默认、null 保留、非法批次返回 500 与回读核对。迁移演练使用带空白的 semantic 原值。实际执行的 Rust 格式检查、全工作区全目标全特性 Clippy 和 Python 迁移演练脚本语法检查均通过。HTTP 契约、0220 数据库升级和 Docker 页面流程待验收。

**0546 自定义错误码停调。** HTTP 契约覆盖启用且列表为空时的 418、显式列出 422 时的拒绝，核对原管理接口返回 error、schedulable=false、脱敏原因，以及下一次请求无可用账号时返回 503。实际执行的 Rust 格式检查和全工作区全目标全特性 Clippy 均通过。HTTP 断言、账号恢复和 Docker 页面操作待全量重构后运行。

**0545 同账号通用重试。** HTTP 契约使用指定处理 400、401 的账号，合成上游先返回 429，再返回成功消息。预期发送两次，同键再次提交返回 409，仅结算一笔输入 41、输出 3 的用量。实际执行的格式检查和全工作区全目标全特性 Clippy 均通过。HTTP 断言、连续失败时的次数上限和冷却效果待本地 Docker 验收。

**0544 付费消息预算调整。** HTTP 契约以 max_tokens=8 和预算 3 发送请求，预期关闭预算整流时收到 400，同键在开启设置后可重新提交；上游检查预算 32000、最大输出 64000，返回 19 个输出 token。预期结算一笔，同键再交返回 409。实际执行的 Rust 格式检查和全工作区全目标全特性 Clippy 均通过。HTTP、并发预留及 Docker 运行结果待验收。

**0543 工具签名重试。** 合成 HTTP 契约模拟首次签名错误、保留工具块的首次重试及工具签名错误，检查最后发送的工具调用及错误结果文本。预期成功后同键重交返回 409，仅有一笔输入 43、输出 6 的结算。实际执行的 `cargo fmt --all -- --check` 和 `cargo clippy --workspace --all-targets --all-features --locked -- -D warnings` 均通过。HTTP 及账务断言待本地 Docker 功能验收。

**0542 付费消息签名重试。** HTTP 契约在同一账号上先返回无效签名 400，再要求重试请求移除 thinking、保留转换后的历史文本。预期客户端收到 200，同键重交收到 409，且仅生成一笔输入 37、输出 4 的结算记录。实际执行的 `cargo fmt --all -- --check` 和 `cargo clippy --workspace --all-targets --all-features --locked -- -D warnings` 均通过。HTTP、断流与账务断言待本地 Docker 功能验收。

**0541 付费消息思考历史。** HTTP 契约在普通和透传账号各发送一次相同结构的历史，预期上游分别收到 1 和 3 个思考块，客户端可收到带签名的响应块，同键重交返回 409，累计生成两笔输入 27、输出 9 的结算记录。实际运行的 `cargo fmt --all -- --check` 和 `cargo clippy --workspace --all-targets --all-features --locked -- -D warnings` 均通过。HTTP 发包、响应和结算断言待本地 Docker 验收。

**0540 请求整流器与计数重试。** 设置契约覆盖管理员读写、普通用户读取被拒、关键词清理、数量及字节边界和无效写入后回读。计数契约先验证默认关闭时返回 400，再启用自定义关键词，预期首次发送被拒、第二次发送修整后的历史、返回 17 个输入 token，两次客户端请求共发往上游三次。实际执行的 Rust 格式检查、全目标全特性 Clippy 和 UI 范围检查均通过。运行时契约、SQLite 0218 升级及 Docker 流程待验收。

**0539 计数端点缺失。** HTTP 契约覆盖普通及透传两种账号模式，分别检查计数端点缺失与一般资源缺失的 404 状态及正文。另检查普通账号收到上游 429 后的错误响应，以及测试结束时消息计费回执数为零。实际执行的 `cargo fmt --all -- --check` 和 `cargo clippy --workspace --all-targets --all-features --locked -- -D warnings` 均通过；上述 HTTP 断言待本地 Docker 验收。

**0538 旧规则迁入。** 新增 Docker 迁移契约，使用一条停用规则、负优先级、NULL 关键词和微秒时间戳，在候选库核对同一 UUID 的全部配置。Rust 事务契约覆盖同 ID 配置冲突回滚和重复导入。实际通过的检查为 `cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets --all-features --locked -- -D warnings` 和 `python3 -m py_compile scripts/legacy_candidate_fixture.py`。两个运行时契约均待全量重构后在本地 Docker 执行。

**0537 错误透传规则。** HTTP 契约覆盖普通用户读取被拒、管理员创建与查询规则、上游 404 经平台及关键词匹配返回自定义 422、部分更新忽略 null，以及删除后恢复默认响应。实际运行的格式检查通过。首次 Clippy 暴露 SQLite 未启用 SQLx JSON 类型绑定，改为 JSON 文本后，全工作区全目标全特性 Clippy 通过。UI 范围检查发现固定上游的 98 个视图、247 个组件均存在。运行时契约、迁移升级、备份恢复和 Docker 页面操作仍待验收。

**0536 消息 400 详情。** HTTP 契约要求流式请求在收到首帧前返回 400、application/json 及与上游逐字节相等的正文。使用同一幂等键再发一次，上游回显经 JSON 转义的合成账号凭据时，预期收到通用 400，库中没有发送回执。实际运行的 `cargo fmt --all -- --check` 和 `cargo clippy --workspace --all-targets --all-features --locked -- -D warnings` 均通过。HTTP 运行结果、大小边界、断流和页面详情待 Docker 功能验收。

**0535 消息上游错误。** 六组合成 HTTP 契约分别使用独立数据库，预期上游 401、403、404、429、503、529 对客户端分别返回 502、502、502、429、502、503。各组核对完整 JSON、错误历史中的双状态码和脱敏正文，前四组应释放发送回执，后两组应保留 sending 待对账。实际运行的 `cargo fmt --all -- --check` 和 `cargo clippy --workspace --all-targets --all-features --locked -- -D warnings` 均通过。HTTP 断言待全量重构后的本地 Docker 功能验收。

**0534 延迟加载工具缓存。** 普通消息的两轮工具契约要求上游收到 defer_loading 并移除顶层缓存标记；透传计数契约要求按 custom.defer_loading 的布尔值处理，保留 custom 内部字段和其他工具的缓存配置。实际运行的 `cargo fmt --all -- --check` 和 `cargo clippy --workspace --all-targets --all-features --locked -- -D warnings` 通过，HTTP 断言待 Docker 功能验收。

**0533 空文本块。** HTTP 契约覆盖普通消息中的图片与嵌套工具结果、透传消息的顶层空文本、普通计数的嵌套空文本与空格，以及透传计数保留顶层和嵌套空文本。实际执行的 `cargo fmt --all -- --check` 与 `cargo clippy --workspace --all-targets --all-features --locked -- -D warnings` 均通过。运行时断言待全量重构后在本地 Docker 执行。

**0532 Haiku 图片与工具结果。** HTTP 契约在同一请求中提交用户消息中的 PNG 和工具结果中的图片 URL，要求合成上游收到原始内容、顺序和调用 ID。预期首次成功、同键重试 409、缺少 URL 返回 400，最终仅一笔输入 47、输出 3 的结算记录。实际执行的 `cargo fmt --all -- --check` 和 `cargo clippy --workspace --all-targets --all-features --locked -- -D warnings` 均通过。运行时断言待本地 Docker 验收。

**0531 客户端工具声明与结果回传。** HTTP 契约从第一轮返回值取出 tool_use，第二轮将其与匹配的文本结果提交，预期返回最终文本并恰好生成两笔用量记录。重复第二轮预期 409，提交尚未接入计费的服务端搜索工具预期 503。实际执行的 `cargo fmt --all -- --check`、全目标全特性 Clippy 和 `node --check scripts/check-messages.cjs` 通过。HTTP 断言和 Docker 脚本尚未执行。

**0530 CLI 版本边界放行。** 扩展既有 HTTP 契约，使用 2.1.193 同时作为客户端版本和上下限。透传同步、普通流式请求均要求合成上游收到 CLI Beta 标记和原 metadata.user_id，并沿用响应和结算断言。实际执行的 `cargo fmt --all -- --check` 和 `cargo clippy --workspace --all-targets --all-features --locked -- -D warnings` 均通过。契约已编译，运行时断言待本地 Docker 验收。

**0529 Claude Code 版本限制。** HTTP 契约覆盖管理员设置版本范围后，低于和高于范围的探测请求收到 400 及对应错误正文，调用记录数为零。识别契约覆盖普通 SDK、CLI 探测、带系统提示与元数据的消息和无效元数据。实际执行的 `cargo fmt --all -- --check` 和 `cargo clippy --workspace --all-targets --all-features --locked -- -D warnings` 均通过；断言尚未运行，边界放行、计数例外及页面修改后即时生效待 Docker 验收。

**0528 两个备份入口的代理空值。** 新增 HTTP 契约覆盖包头为 null、可选代理字段为 null、协议／主机／端口分别无效、空的必需数组字段取值为 null 时整包拒绝。混合备份预期创建 1 个代理、3 个代理逐行失败；账号入口另有 1 个独立账号成功和 1 个依赖无效代理的账号失败。实际运行的 `cargo fmt --all -- --check` 和 `cargo clippy --workspace --all-targets --all-features --locked -- -D warnings` 均通过。契约已编译，运行时断言待 Docker 验收。

**0527 账号导入混合批次。** HTTP 契约预期 1 行创建、8 行按顺序返回字段错误；同一批次再次提交后，库中仅有 1 个账号，并发与优先级均为 0。实际执行的 `cargo fmt --all -- --check` 和 `cargo clippy --workspace --all-targets --all-features --locked -- -D warnings` 均通过。运行时断言和原页面回执显示待全量重构后在 Docker 验收。

**0526 候选库设置对账。** 已编写契约，用合成输入分别覆盖普通文本、源键缺失、显式空串，以及最后一行冲突使前序插入回滚。预期成功时返回源行 2、缺失 1、空值 1、核对 2；冲突时保留原行且没有该表成功统计。实际执行的 `cargo fmt --all -- --check` 和 `cargo clippy --workspace --all-targets --all-features --locked -- -D warnings` 均通过。运行时断言和从旧 PostgreSQL 快照到候选库命令 JSON 的对照待 Docker 验收。

**0525 Grok 网关设置。** HTTP 契约覆盖缺省值、旧库带空白的 OFF、模型与地区模式、部分更新、null 保留、空模型名、未知地址模式以及混合请求中的错误字段类型。实际执行的 `cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets --all-features --locked -- -D warnings` 通过；页面范围检查核对 98 个视图和 247 个组件，缺失或空文件为 0。新增契约已编译，运行时断言和 SQLite 0217 迁移演练待全量重构后执行。

**0524 模型兜底设置。** HTTP 契约覆盖默认值、旧库布尔值大小写、模型名空白保留、组合请求字段类型错误及回滚、显式 null 清除与缺失字段保留。实际执行的 `cargo fmt --all -- --check` 和 `cargo clippy --workspace --all-targets --all-features --locked -- -D warnings` 均通过；页面范围检查核对 98 个视图和 247 个组件，缺失或空文件为 0。契约已编译，运行时断言和 SQLite 0216 迁移演练待 Docker 功能验收。

**0523 Claude Code 版本设置。** 新增 HTTP 契约核对默认空串、非法格式的原错误消息、数值比较、前导零、相等边界、清空和 null、部分更新及组合提交失败后 TTL 开关的值。实际执行的 `cargo fmt --all -- --check` 与 `cargo clippy --workspace --all-targets --all-features --locked -- -D warnings` 均通过。契约已编译。整页 gateway 字段提交、网关请求拦截与 SQLite 0215 升级尚未进行 Docker 功能验收。

**0522 Anthropic 全局缓存 TTL 开关。** 契约覆盖管理员读写、会员拒绝、默认关闭、公开接口字段、旧库大小写、部分更新及 null；API Key 计费契约开启该设置后仍要求原始缓存明细与费用。实际执行的 `cargo fmt --all -- --check` 和 `cargo clippy --workspace --all-targets --all-features --locked -- -D warnings` 通过；页面范围检查核对 98 个视图和 247 个组件，缺失或空文件为 0。运行时断言、数据库迁移及实际页面保存流程待 Docker 功能验收。

**0521 扩展事件兼容。** 已为透传及普通账号编写相同响应的 HTTP 契约。预期文本通知和带用量的扩展事件均送达客户端，最终输出量为 5；只有透传请求计入 7 个缓存读取和 2 个一小时缓存创建 token。实际执行的 `cargo fmt --all -- --check` 与 `cargo clippy --workspace --all-targets --all-features --locked -- -D warnings` 均通过。两条契约已编译，实际响应和账务待全量重构后的 Docker 验收。

**0520 结束标记之后的转发和结算。** 既有透传契约增加三个场景：在两个结束标记之间把输出计数从 5 更新到 6，预期客户端收到完整尾部并按 6 结算一次；结束后收到业务错误，预期响应体读取失败且不增加结算；客户端读到结束事件后才让合成上游重置连接，预期重置前没有新增结算，读完响应后恰好增加一笔。实际执行的 `cargo fmt --all -- --check` 与 `cargo clippy --workspace --all-targets --all-features --locked -- -D warnings` 均通过，运行时断言待 Docker 功能验收。

**0519 流结束与结算。** 已编译七种透传 HTTP 契约场景。预期 JSON 结束事件、`[DONE]`、仅事件名和缺少末尾空行的结束帧分别产生一条流式用量和一笔结算；提前 EOF、缺少开始事件和错误后发送结束标记均不能增加结算笔数。实际执行的 `cargo fmt --all -- --check` 与 `cargo clippy --workspace --all-targets --all-features --locked -- -D warnings` 均通过。契约断言待全量重构后的 Docker 功能测试执行，届时也需核对普通模式对无正文事件与无空行尾帧的处理。

**0518 Claude Code 空增量心跳。** 计划编译版本边界、透传例外、文本／思考／工具输入类型、索引切换及恢复 ping 的契约。初次 Clippy 发现入站请求头借用冲突，改为在后台任务启动前取得 User-Agent 后，格式检查和全目标全特性 Clippy 均通过。契约断言尚未执行；Docker 验收需实测心跳间隔、客户端显示及用量不受心跳影响。

**0517 流超时触发账号处置。** 计划编译账号隔离、固定窗口截止时间及到期重新计数契约。初次 Clippy 在契约的错误类型处失败；计数函数改为直接返回数据库错误后，锁定依赖的全目标全特性 Clippy 与格式检查通过。SQLite 从空库顺序升级至 0213，完整性检查返回 ok，外键检查无异常。契约断言尚未执行。Docker 需实测两个处置动作、并发、重启、账号恢复、下游断开和调度排除。

**0516 流式时限和心跳。** 计划编译默认值、YAML 配置、环境变量覆盖、禁用和参数边界的契约。Rust 格式检查及锁定依赖的全目标全特性 Clippy 均通过，断言尚未执行。Docker 轮次需实测长连接保持、普通及透传超时差异、心跳帧位置及终止后的回执状态。

**0515 流式文本消息。** 本轮计划编译 SSE 消息开始、累计用量更新、结束事件、历史类型与结算契约。合成上游从输出 1 更新到 5，预期最终输入 4、输出 5，只写一条流式用量记录。格式检查和锁定依赖的全目标全特性 Clippy 通过；空库升级至 0212 后完整性检查返回 ok，外键检查无异常。断言尚未执行。Docker 需实测首包与结束事件时序、背压、断线及中断恢复。

**0514 流超时处理设置。** 本轮计划编译权限、默认值、边界写入、关闭时拒绝无效参数、写入失败保留原值及旧值修正的 HTTP 契约。格式检查及锁定依赖的全目标全特性 Clippy 通过；空库顺序升级至 0211 后完整性检查返回 ok，外键检查无异常。98 个视图和 247 个组件均存在。契约断言尚未执行；旧库实迁、原页面重启回读和真实 SSE 超时动作待 Docker 验收。

**0513 普通消息成功响应。** 计划编译模型映射、兼容缓存字段、无需改写的上游模型、透传差异，以及客户端别名与已结算回执模型的契约。Rust 格式检查和全目标全特性 Clippy 通过。断言尚未执行；Docker 验收需检查原始响应字节、状态、响应头和使用流水，并验证复合分组与普通分组。

**0512 Anthropic API Key 转发选项。** 本轮计划编译旧格式导入、详情回读、编辑清除、备份对照、重新启用后发送透传计数的契约。格式检查与全目标全特性 Clippy 通过，页面范围检查确认 98 个视图和 247 个组件均存在。契约尚未执行。Docker 需检查原表单与真实出站鉴权头，并确认恢复默认和重启后的结果。

**0511 账号缓存时长覆写。** 计划编译 OAuth、Setup Token、API Key 三类账号的 HTTP 契约，覆盖类型范围、1h 回显、缺省 5m、关闭后详情及备份字段移除。格式检查与全目标全特性 Clippy 通过；98 个视图和 247 个组件均存在。契约尚未执行。Docker 需经旧备份导入和原编辑页操作核对持久性；运行时计费分类及用量标记另行验收。

**0510 Haiku 4.5 缓存计费。** 计划编译混合缓存读写、幂等重放及原始响应透传契约。合成响应包含普通输入 3、输出 2、缓存读取 10、五分钟写入 2、一小时写入 3，预期基础金额 0.00002250。Rust 格式检查和全目标全特性 Clippy 通过。空库按顺序升级到 0209 再应用 0210 后完整性检查为 ok，外键检查无异常。扣费断言尚未执行；有存量回执的升级、页面明细、并发、进程中断和重启对账待 Docker 验收。

**0509 透传文本消息。** 本轮计划编译从备份账号导入到付费调用的 HTTP 契约，覆盖模型映射、端点查询参数、请求头筛选、Beta 相关字段清理、201 状态、正文原样返回、用量结算及幂等键重放。格式检查和锁定依赖的全目标全特性 Clippy 通过；98 个视图和 247 个组件均存在。契约断言尚未执行。Docker 验收需同时检查上游调用次数、用户余额、请求回执、使用流水和重启后的恢复行为。

**0508 透传计数响应头。** 本轮计划编译覆盖 YAML 读取、名单归一化、环境变量覆盖、重复头、删除优先、关闭开关、连接头及正文类型的契约。格式检查和锁定依赖的全目标全特性 Clippy 通过，页面范围脚本核对 98 个视图和 247 个组件，缺失或空文件为零。断言尚未执行。Docker 需经真实 HTTP 响应检查配置生效和重启回读。

**0507 计数错误及响应读取。** 计划编译端点与模型缺失区分、嵌套消息优先级、错误字段以外出现路径、正文刚好达到上限或超出一字节，以及从部署文件读取上限的契约。Rust 格式检查、锁定依赖的全目标全特性 Clippy 均通过，断言尚未执行。全量重构后需在 Docker 通过两个计数入口比对 404 类型、非 404 消息、原样成功正文、断流与超限 502、账号状态及运维记录。

**0506 Anthropic API Key 透传计数。** 计划编译从账号备份导入、绑定分组到计数请求的 HTTP 契约，覆盖 Bearer 出站认证、客户端敏感头隔离、多值头与账号覆写、模型映射、Beta 保留、空文本块、成功响应正文及类型。Rust 格式检查和全目标全特性 Clippy 通过；页面范围检查核对 98 个视图和 247 个组件，缺失或空文件为零。契约断言尚未执行。Docker 轮次需覆盖原页面切换、旧备份、普通与透传的差异、压缩响应、上游故障、账本与使用记录。

**0505 Anthropic Beta 策略。** 本轮计划检查设置接口、迁入字段及直连 API Key 消息与计数入口的策略契约能否编译。格式检查和锁定依赖的全目标、全特性 Clippy 通过。SQLite 从空库升级到 0209，完整性检查返回 ok，外键检查无异常。98 个视图与 247 个组件均存在。HTTP 契约及模型、规则优先级断言已编译，尚未执行。全量重构后的 Docker 轮次需核对旧库迁入、页面保存与重启回读、实际出站头、账号覆写、被阻止请求的上游次数与账务记录。

**0504 图片工具不可用冷却设置。** 计划编译权限、默认值、上下边界、无效写入保留原值及迁入异常值回退的 HTTP 契约。Rust 格式检查及锁定依赖的全目标全特性 Clippy 通过。空库顺序升级至 0208 后完整性检查返回 ok，外键检查无异常；页面范围脚本核对 98 个视图和 247 个组件，缺失或空文件为零。契约断言尚未执行。原页面重启回读、旧库迁入和图片网关实际触发仍待 Docker 验收。

**0503 529 过载冷却。** 计划编译设置权限、旧值边界修正、启用时越界拒绝、关闭时归一化及 429 配置独立性的 HTTP 契约。Rust 格式检查和锁定依赖的全目标全特性 Clippy 通过。空库升级至 0207，完整性检查返回 ok，外键检查无异常；页面范围检查确认 98 个视图和 247 个组件均存在。契约尚未执行。旧库与 YAML 实迁、真实代理过载、调度排除及重启持久性待 Docker 验收。

**0502 429 默认回避设置。** 本轮计划核对固定上游的页面、接口、配置来源及网关优先级。Rust 格式检查及锁定依赖的全目标全特性 Clippy 通过。空库顺序升级至 0206，完整性检查返回 ok，外键检查无异常。范围脚本核对 98 个视图和 247 个组件，缺失或空文件为零。权限、默认值、修改、启用时越界拒绝及关闭时归一化的 HTTP 用例已编译，尚未执行。旧库实迁、重启及实际 429 行为待本地 Docker 验收。

**0501 通用 429 的账号窗口。** 计划编译重置头组合与官方耗尽分支契约。Rust 格式检查及锁定依赖的全目标全特性 Clippy 通过。用例覆盖无头兜底、聚合头、Fable 单独耗尽、多窗口耗尽及两个窗口未明确超阈时调度和页面终点不同。断言尚未执行。真实代理调用后的列表回读、重启和并发次序待本地 Docker 验收。

**0500 Fable 周窗口恢复。** 本轮计划编译恢复条件及代理调用契约并检查 SQLite 升级。Rust 格式检查、锁定依赖的全目标全特性 Clippy 通过；空库升级至 0205 后完整性检查返回 ok，外键检查无异常。契约覆盖 95% 边界、负数和非有限值、拒绝及超阈标记、过期及其他原因、保留其他模型，以及代理响应恢复本机期限。断言尚未执行。非空库升级、并发顺序、迁入记录及调度回归待本地 Docker 验收。

**0499 被动用量采样。** 计划检查迁移与窗口滚动契约。SQLite 从空库升级至 0204，完整性检查返回 ok，外键检查无异常。首次 Clippy 指出结果元组过于复杂，改为具名结构后格式检查及锁定依赖的全目标全特性 Clippy 通过。周窗口单独采样、毫秒重置时间、过期读数清理和有效 Fable 周窗口保留的用例已编译，尚未执行。非空库回填、实际回读、并发及重启待 Docker 验收。

**0498 消息响应的五小时窗口采样。** 本轮计划检查 SQLite 升级及 Rust 契约编译。空库顺序升级至 0203，完整性检查返回 ok，外键检查无异常。查询计划显示实时记录按账号主键查找。Rust 格式检查及锁定依赖的全目标全特性 Clippy 通过。秒与毫秒换算、越界时间和成功响应后回读五小时预测窗口的契约已编译，断言尚未执行。迁入窗口覆盖、非空库升级、时区及重启留待本地 Docker 实测。

**0497 会话窗口回显。** 本轮计划编译缺失窗口、微秒起止时间、过期窗口状态和倍率排序下的列表契约。首次编译发现 SQLx 的 SQLite 驱动未启用 JSON 类型解码，改用文本与 Serde 后，Rust 格式检查及锁定依赖的全目标全特性 Clippy 通过。SQLite EXPLAIN QUERY PLAN 显示按目标账号索引查找绑定，再按旧账号主键查窗口。断言尚未执行，原页面、来源绑定与费用到期回落待 Docker 验收。

**0496 批量容量与队列配置。** 本轮计划编译双账号筛选更新契约，检查部分字段合并及旧模式兼容。Rust 格式检查和锁定依赖的全目标全特性 Clippy 通过。用例覆盖两个不同的粘性缓冲、基础 RPM 截断、旧队列布尔值、显式节流模式和批量关闭。断言尚未执行。全量重构后的 Docker 验收需核对单选、筛选、重启后的配置持久性及运行时请求行为。

**0495 会话与 RPM 容量配置。** 本轮计划编译原弹窗读写对应的 HTTP 用例。首次编译发现 DTO 类型别名可见性问题，修正后 Rust 格式检查和锁定依赖的全目标全特性 Clippy 通过。用例覆盖数值字符串、RPM 截断、默认与显式缓冲、策略及超时变更、清空配置和保留私有扩展的导出。断言尚未执行。原页面编辑、迁入备份回显及运行时限制留待全量重构后的本地 Docker 验收。

**0494 当前窗口费用。** 本轮计划核对容量控件、上游窗口起点与标准费用定义，编译列表和详情契约。结果：Rust 格式检查及锁定依赖的全工作区全目标全特性 Clippy 通过。用例覆盖账号类型、阈值开关、默认预留、零消费、来源 ID 绑定、标准费用与实付及账号费用的区别、窗口起点微秒边界和到期回落。断言尚未执行。全量重构后在本地 Docker 核对旧库对账、原页面金额及自动刷新。

**0493 账号页条件刷新及实时并发。** 本轮计划核对原 Vue 客户端和上游列表 handler，编译条件请求与并发回归用例。结果：Rust 格式检查和锁定依赖的全工作区全目标全特性 Clippy 通过。契约覆盖过期标记、弱标记与多值、通配符、304 空正文、Vary、普通用户权限、筛选条件与数据变更；已有模拟上游用例增加了请求进行中及取消后列表并发数的断言。断言尚未执行。全量重构后在本地 Docker 核对浏览器轮询和实际流量。

**0492 迁入账号的订阅档位。** 本轮计划检查候选库升级与契约编译。结果：Rust 格式检查、锁定依赖的全目标全特性 Clippy 均通过；SQLite 从空库顺序升级至 0202，首次来源绑定的 INSERT 及触发器通过 EXPLAIN，完整性检查返回 ok，外键检查无异常。契约覆盖源档位与文件推断不同、源值 NULL、修改后重导以及批量筛选空格。断言尚未执行。非空库升级、PostgreSQL 到 SQLite 的实际迁入及原页面操作留待全量重构后在本地 Docker 验收。

**0491 账号隐私模式筛选。** 计划核对上游三个入口的目标选取规则并编译相应用例。结果：Rust 格式检查及锁定依赖的全工作区、全目标、全特性 Clippy 通过。契约覆盖缺失、空串、显式 null、文本匹配、组合排序、分页、条件导出、显式 ID 顺序、批量空格筛选与零匹配；另有旧 JSON 值的文本比较用例。断言尚未执行。全量重构后在本地 Docker 执行契约和原页面操作，核对批量更新前后数据、影子账号及大账号池性能，逐轮追加实测结果。

**0490 上游计费倍率排序。** 本轮计划编译排序规则及 HTTP 分页契约。首次检查发现十进制比较类型歧义，复查发现测试模块顺序与多余数值构造，修正后锁定依赖的全目标全特性 Clippy 和 Rust 格式检查均通过。用例覆盖精确十进制比较、旧快照缺失字段与显式 null、高峰时区边界和无快照账号分页。断言尚未执行；真实探测后的混合排序、导出和大账号池性能待 Docker 验收。

**0489 最后使用时间与负载系数。** 本轮计划核对列表排序和详情时间精度，并检查 0201 升级。Rust 格式检查、全目标全特性 Clippy 均通过。SQLite 从空库顺序升级到 0201，完整性检查返回 ok，外键检查无异常。升降序分页、空值和微秒回显契约已编译，尚未执行。非空库回填、旧账号绑定、延迟结算及原页面排序待完整重构后在 Docker 实测。

**0488 账号分组迁移。** 本轮计划核对来源采集与绑定恢复，编译冲突、回滚与重导的 HTTP 契约。Rust 格式检查、全目标全特性 Clippy、ZIP 工具 py_compile 均通过。SQLite 从空库升级到 0200，完整性检查返回 ok，外键检查无异常。新增用例覆盖分组删除导致整笔失败、不同优先级、默认组开关及回执过期后保留解除绑定；断言尚未执行。真实快照迁入、权限及调度行为待全量重构后在 Docker 实测。

**0487 迁入的账号原因。** 本轮计划检查加密归档、首次绑定与回读的 Rust 契约并核对 0199。格式检查和全目标全特性 Clippy 均通过。SQLite 从空库升级到 0199，完整性检查返回 ok，外键检查无异常。契约覆盖来源隔离、密文认证、详情回显、结构化临时原因以及清除后重放，均已编译，尚未执行。真实 PostgreSQL 快照导入、失败回滚及 Docker 原页面操作待全量重构后验收。

**0486 账号调度状态迁移。** 本轮计划检查 Rust 工程、0198 升级及来源绑定触发器。格式检查与全目标全特性 Clippy 通过；SQLite 从空库顺序升级到 0198，EXPLAIN 来源绑定插入通过。HTTP 回归用例覆盖停用、禁止调度、亚秒临时期限定界和回执删除后的重导，已编译，尚未执行。原页面修改、实际调度选取及跨数据库迁入待全量重构后在 Docker 验证。

**0485 迁入的调度期限。** 本轮计划检查 Rust 工程及 0197 迁移的 SQL。格式检查、全工作区全目标全特性 Clippy 均通过；SQLite 从空库顺序应用所有迁移，再以 EXPLAIN 编译来源绑定插入和触发器，退出 0。首次绑定、精度换算、空值及清除后重放的 HTTP 契约已编译，尚未执行。旧库迁入、实际触发器结果及调度行为待全量重构后在 Docker 验证。

**0484 Gemini 配额配置加载。** 本轮计划核对固定上游配置来源并编译目录优先级、显式路径及环境覆盖契约。`cargo fmt --all -- --check`、全工作区全目标全特性 Clippy 和离线锁定的 Cargo metadata 检查均通过。契约尚未执行。全量重构后在 Docker 挂载合成 YAML，核对单行与批量限额、重启前后变化、错误配置退出和迁入数据库规则的最终优先级。

**0483 Gemini 错误恢复。** 核对固定上游服务和仓储的恢复条件，新增契约覆盖错误消息大小写、并发替换密文、普通故障、恢复后保留限流时间及临时禁用原因。本轮运行 `cargo fmt --all -- --check` 和 `cargo clippy --workspace --all-targets --all-features -- -D warnings`，均通过。契约已编译，断言尚未执行。完整重构后在本地 Docker 实测单行与混合批量、受限密钥只读、通知及失败回滚，并记录结果和复测情况。

**0482 Gemini 自定义额度。** 计划核对 V1 与 V2 设置迁移及日池、分钟池的独立选择。本轮 Rust 格式检查、全工作区全目标全特性 Clippy 均通过。新增 HTTP 契约覆盖 V1 的 Pro 日额度和 V2 共享日池搭配独立分钟限额。一次误启动的 cargo test 在编译中终止（退出 130），没有执行断言。完整重构后在 Docker 验证真实迁入、配置优先级、非零流水和升级回退，随后记录结果及复测。

**0481 Gemini 默认配额。** 本轮计划核对固定上游的账号档位、请求模型统计及窗口边界，编译单行刷新与批量读取的 HTTP 契约。`cargo fmt --all -- --check` 和 `cargo clippy --workspace --all-targets --all-features -- -D warnings` 均通过。新增用例涵盖免费 API Key、付费档位、Google One 旧别名及只有项目 ID 的 Code Assist，断言尚未执行。非零流水、时间边界、迁入实付对账与原页面显示待全量重构后在 Docker 实测。

**0480 本地用量刷新。** 计划核对固定上游分支并编译 HTTP 契约。实际运行 `cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets --all-features -- -D warnings`，均通过。用例覆盖主动刷新合成账号、批量回读、字符串测试标记、通用 Setup Token 估算和 Gemini 拒绝显式 passive；断言尚未执行。全量重构后用 Docker 检查原页面刷新、窗口对账和对外请求数，逐项记录结果与复测。

**0479 ZIP 预检与提交边界。** 本轮计划为核对接口限制并编译导入脚本与回归用例，两份 Python 文件的 `py_compile` 均通过。待全量重构后运行 `python3 -m unittest discover -s tests -p test_account_backup_preflight.py`。预期为旧格式别名通过、恰好 8 MiB 可预检、多 1 字节报错、靠后文件的版本、编码或条数错误时发起零次连接。用例尚未执行，真实 HTTP 边界和候选库零写入待 Docker 验收。

**0478 账号备份类型兼容。** 本轮计划为编译两种账号类型的 HTTP 契约并检查 Rust 工程。实际运行 `cargo fmt --all -- --check` 及 `cargo clippy --workspace --all-targets --all-features -- -D warnings`，均退出 0。契约包含普通导入逐项失败、绑定迁入成功、详情隐去凭据和重放回执一致。尚未执行这些断言。完整重构后在 Docker 以合成旧数据执行，记录两种账号各自的原始数量、目标数量、重导结果和失败项复测情况。

**0477 迁入的五小时窗口。** Rust 格式检查及全工作区全目标全特性 Clippy 通过；过期、数值采样优先与状态估算契约已编译。内存 SQLite 从空库顺序执行至 0194，加入合成绑定后升级 0195：初始视图返回零行，加入源窗口后返回正确目标 ID、起止和状态，切换来源后返回零行。外键检查无报错，完整性检查为 ok。尚未执行 HTTP 功能契约及 PostgreSQL 到 Docker 候选库的整链路验收。

**0476 受限管理密钥读取账号用量。** 新增 HTTP 契约覆盖授权账号、混合批次和缺失账号。首次编译发现 SQLite 聚合文本无法直接解码到 SQLx JSON 类型，改用文本解析后，Rust 格式检查及全工作区全目标全特性 Clippy 通过。已核对中间件传递凭据的源码。功能契约已编译，尚未执行；Docker 还需验证单个主动与被动读取、影子母账号权限、整批拒绝及无数据泄露。

**0475 账号被动用量。** 新增批量 HTTP 契约覆盖管理员权限、重复 ID、缺失账号、force 请求使用被动采样及过期七日窗口。Rust 格式检查、全工作区全目标全特性 Clippy 与 UI 范围检查通过（98 个视图、247 个组件均存在）。功能契约尚未执行。Docker 需核对列表与详情、五小时窗口及流水金额、Fable 采样、受限密钥和主动刷新，未接入项继续保留。

**0474 来源备份 ZIP 离线预检。** 已核对导出器的清单格式，`python3 -B scripts/import-account-backup.py --help` 显示新参数，`node --check scripts/check-account-origin.cjs` 通过。Docker 演练新增无登录会话运行预检并核对汇总的断言，本轮未执行。正式验收还需覆盖摘要匹配但内容结构无效、未导出的条目混入文件、最后一个文件损坏时目标库无新增账号。

**0473 已删除目标的来源备份重导。** 在既有迁移契约中增加管理端删除、缓存回执重放、回执过期重放及绑定保留断言。Rust 格式检查和全工作区全目标全特性 Clippy 通过；Python 导入脚本 `--help` 加载通过。功能契约尚未执行。Docker 需验证两次重导均报 409、没有新建账号、保留删除记录，且脚本 stderr 仅显示约定的非敏感信息。

**0472 OpenAI Compact 模式编辑。** 计划核对三种账号的模式回显、强制模式切换、恢复自动及过时观测保护。新增 HTTP 契约已编译；Rust 格式检查、全工作区全目标全特性 Clippy 及 UI 范围检查通过（98 个视图、247 个组件均存在）。尚未执行 HTTP 功能测试。Docker 验收需从原弹窗保存后重新打开，再验证 Compact 端点和专用模型映射实际使用的上游模型。

**0471 OpenAI API Key 路由模式编辑。** 新增 HTTP 契约覆盖迁入旧开关的回显、强制路由切换、自动模式恢复与过时探测值保护。Rust 格式检查、全工作区全目标全特性 Clippy 和 UI 范围检查通过（98 个视图、247 个组件均存在）。契约已编译，尚未执行。Docker 需用原弹窗核对桌面和移动端编辑，再核对实际 HTTP 分流与 WS 连接行为。

**0470 OpenAI API Key Responses 探测。** 计划检查端点缺失、函数调用、仅推理输出及无法判定的回执。新增判定契约已编译；Rust 格式检查、全工作区全目标全特性 Clippy 和 UI 范围检查通过，原 98 个视图与 247 个组件均存在。功能测试尚未执行。Docker 需核对三个入口和幂等重放的调用次数、显式强制模式、模型选择、传输及代理错误、请求头与端点、配置变更期间写回、管理页面回显及网关实际分流。

**0469 国产供应商账号编辑。** 新增 HTTP 契约覆盖四个平台创建、协议切换、详情回读、密钥存在标记、智谱组织与项目。Rust 格式检查、全工作区全目标全特性 Clippy 和 UI 范围检查通过（98 个视图、247 个组件均存在）。契约已编译，尚未执行。Docker 需用原编辑弹窗复验字段回显和清空、批量创建及迁入旧记录，网关按协议转发另行验收。

**0468 批量创建。** 计划核对访问权限、整批开关预检、负倍率与部分成功。新增 HTTP 契约已编译。Rust 格式检查、全工作区全目标全特性 Clippy 和 UI 范围检查通过，98 个视图、247 个组件无缺失或空文件。尚未运行 HTTP 或 Docker 功能测试；需核对并发重放、同键不同输入、保存点回滚、提交后异步操作及进程中断后的实际数据。

**0467 批量更新凭据字段。** 计划覆盖角色、值类型、存在性预检和重复 ID。新增 HTTP 契约已编译。已通过 Rust 格式检查、全工作区全目标全特性 Clippy 和 UI 范围脚本（98 个视图、247 个组件，缺失或空文件为零）。功能契约尚未运行；Docker 验收需逐项核对持久化的实际值、部分失败和重试、调度事件及并发修改后的数据。

**0466 Drive 额度解析。** 计划核对解析失败与零值的边界。新增契约包含十进制字符串、超范围、缺失、null、数字、布尔和数组。已通过 Rust 格式检查及全工作区全目标全特性 Clippy，契约已编译。功能测试待全量重构后执行。Docker 用模拟 Drive 返回 200、其他 2xx、429 后成功和错误类型，核对层级、批量失败计数与刷新前后数据库观测，复测时记录各自结果。

**0465 Antigravity 新建与重新授权。** 计划核对令牌响应、权限、会话缺失、SQLite 空库及旧表升级。格式检查及全工作区全目标全特性 Clippy 通过，新增 HTTP 契约已编译。UI 范围检查为 98 个视图、247 个组件，缺失或空文件为零。SQLite 单表从 0193 升级后合成会话仍存在且未被占用；空库顺序执行所有迁移后 `PRAGMA integrity_check` 返回 `ok`。尚未运行 HTTP 功能测试。Docker 需覆盖授权码并发及过期、失败后重试、代理选择、令牌轮换、邮箱或项目缺失、隐私设置失败、撤权及最终账号保存，逐项记录实际和复测结果。

**0464 账号隐私设置。** 检查计划为核对固定上游的渠道回执条件、编译权限与缺少令牌的契约、检查原页面范围。实际通过 `cargo fmt --all -- --check`、全工作区全目标全特性 Clippy（警告按错误处理）及 UI 范围脚本（98 个视图、247 个组件，缺失或空文件为零）。本轮未执行功能测试。Docker 验收需覆盖普通用户拒绝、代理失败、渠道拒绝、两次回执含遥测字段、项目缺失、并发修改和刷新后页面回显。复测结果待运行后记录。

**0463 Antigravity 单个及批量刷新。** 本轮计划为编译缺少刷新令牌、项目回退、五分钟到期偏移与项目缺失警告的契约，并校验部署配置。已通过 Rust 格式检查、全工作区全目标全特性 Clippy 及 Compose 配置检查。功能契约尚未执行。Docker 演练需核对上游刷新请求、项目初始化轮询、临时和永久错误、批量成功带警告、提交冲突以及写回后的隐私状态；复测结果待运行后填写。

**0462 临时授权的备份恢复。** 计划为核对在线备份和同结构历史快照的清理边界，以及成本设置升级演练对候选版本的校验。Rust 格式检查、全工作区全目标全特性 Clippy、演练脚本 Node 语法检查通过。新增备份契约已编译，尚待执行。Docker 首轮核对源库四类待完成授权仍在、备份与恢复副本均已清除、已登记通行密钥保留；0089 到候选库演练应核对 0090 SQLx 校验和及成本写入、重启、清空结果。

**0461 Antigravity 授权准备。** 计划为编译权限、无效请求、固定回调与 PKCE 契约，核对前端范围及部署配置。Rust 格式检查、全目标全特性 Clippy、Compose 配置校验和 UI 范围检查通过（98 个视图、247 个组件，缺失或空文件 0）。功能契约已编译；Docker 首轮需使用合成配置核对授权弹窗、不同会话的挑战、代理快照和会话过期，再通过授权码交换连通原保存流程。

**0460 Gemini Google One 层级刷新。** 本轮计划为编译管理员权限、筛选、重复和缺失 ID、缺少访问令牌及空结果的契约，并检查 UI 范围。实际通过 Rust 格式检查、全工作区全目标全特性 Clippy 和 UI 范围检查（98 个视图、247 个组件，缺失或空文件 0）。契约尚待执行。Docker 验收还需覆盖 Drive 查询成功后的三项观测、未知层级、账号修改冲突及 storage_info 的兼容性，逐轮登记实际结果与复测。

**0459 Anthropic 账号刷新。** 计划为编译 JSON 请求、轮换与非轮换回执、有效期字段、缺少刷新令牌的单个及批量入口契约。实际通过 Rust 格式检查与全工作区全目标全特性 Clippy，契约尚待执行。全量重构后的 Docker 演练需核对渠道拒绝、代理、刷新期间重新授权、令牌及模型配置的写回。复测结果待首轮功能测试后填写。

**0458 管理员批量刷新。** 本轮计划为编译重复、缺失、非法 ID、部分失败和权限契约，并检查 UI 范围。通过 Rust 格式检查、全工作区全目标全特性 Clippy、UI 范围检查（98 个视图、247 个组件，缺失或空文件 0）。HTTP 契约已编译，功能测试待 Docker 执行。届时需核对同批成功与失败的计数、回执字段、跨入口并发、渠道轮换后中断和管理员权限变更；Antigravity 的警告路径须在对应渠道接入后验收。

**0457 单个 Gemini 账号刷新。** 计划为编译权限、缺失账号、非 OAuth 和不轮换刷新令牌的契约，确认 UI 范围。首次 Clippy 发现 RFC3339 偏移时区与 UTC 类型无法直接相减；统一到 UTC 后全目标全特性 Clippy、Rust 格式检查通过。UI 范围检查通过（98 个视图、247 个组件，缺失或空文件 0）。功能用例已编译；待 Docker 分别验证旧令牌保留与轮换、客户端身份回退、Drive 缓存、网络重试、并发冲突、写回失败和进程中断。功能验收及复测待执行。

**0456 Gemini 授权码交换。** 计划核对三种模式的会话、项目选择与层级处理，编译 HTTP 及数据选择契约并确认 UI 范围。首次 Clippy 因 Chrono 未启用时钟功能失败，改为现有 SystemTime 取时方式后，全目标全特性 Clippy 和格式检查通过。UI 范围检查通过（98 个视图、247 个组件，缺失或空文件 0）。契约已编译。Docker 首轮需从原弹窗完成授权、兑换及保存，核对无效或过期 state、重复提交、代理选择、收回管理员权限、Drive 重试和项目发现失败的结果。功能验收及复测待运行。

**0455 Gemini 授权准备。** 计划核对三种模式的客户端、回调和 scope，编译权限与模式校验契约，校验 UI 范围和 Compose 配置。已通过 `cargo fmt --all -- --check`、全工作区全目标全特性 Clippy、`docker compose config --quiet` 和 UI 范围检查（98 个视图、247 个组件，缺失或空文件 0）。功能用例已编译，待全量重构后在 Docker 执行。届时覆盖空配置、部分配置、自定义与 CLI 身份相同、有效配置、代理快照、PKCE 挑战和会话过期，再经 exchange-code 验收授权闭环。

**0454 重新授权后的凭据保存。** 计划为编译成功与拒绝路径的 HTTP 契约，核对 UI 范围。实际通过 Rust 格式检查、全工作区全目标全特性 Clippy（警告视为错误）和 UI 范围检查（98 个视图、247 个组件，缺失或空文件 0）。新增契约已编译，功能尚待执行。Docker 首轮应从原弹窗验收凭据合并、备份可读、Cookie 清除、错误状态恢复和权限；额外覆盖中断回滚、无效计费值拒绝和影子限制。各渠道令牌交换及刷新单列验收，复测结果待首轮执行后填写。

**0453 账号复制。** 本轮计划为核对原复制入口、编译并发重试与脱敏契约、检查 UI 范围。实际通过 `cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets --all-features -- -D warnings` 和 `bash scripts/check-ui-scope.sh ../EasySub2api`（98 个视图、247 个组件，缺失或空文件 0）。契约已编译，尚未执行。Docker 功能测试期望同键并发和短期回执过期后仍对应一个副本，凭据不出现在 HTTP 正文，副本暂停调度并保留分组优先级。迁移升级、失败回滚和权限场景也待运行；复测结果待首轮功能测试后填写。

后续全量实现完成后，在本地 Docker 按原模块开始功能测试。每轮追加当轮计划与结果，并采用下表逐项记录。轮末列出遗留问题、复测关联和下轮计划。

| 模块 / 子模块 | 计划场景与预期 | 实际结果 | 状态 | 环境与复现依据 |
| --- | --- | --- | --- | --- |
| 账号迁移 / 同一来源账号重新导出 | 仅导出时间变化且新清单摘要正确时复用原 UUID；旧摘要配新文件时拒绝；修改账号内容仍冲突 | 0452 格式与全工作区全目标全特性严格 Clippy 通过，HTTP 重导契约已编译 | 功能未测。Docker 待验旧库绑定与多请求键回执升级、并发重跑、原文件缺失和回退后的对账 | [账号导入](../src/accounts/import.rs) · [HTTP 契约](../tests/auth_http/accounts.rs) |
| Airwallex 退款 / 工单及迁入恢复 | 核对确定性请求 ID、已有回执号、处理中与已结算、零位及三位小数币种 | 0451 格式与全工作区全目标全特性严格 Clippy 通过，请求 ID 与退款回执契约已编译 | 功能未测。Docker 待验自助与审批、迁入退款、超时同号重送、重复查询、冻结资金处置及中断后恢复 | [退款实现](../src/user_directory/payment_orders/airwallex/refund.rs) · [回执契约](../src/user_directory/payment_orders/airwallex/tests.rs) |
| Airwallex 充值 / 异步付款通知 | 错误签名返回 400、错账户返回 500，两者均无充值流水；归档订单首次与重复成功通知均返回空 200，累计一笔流水 | 0450 格式与全目标全特性严格 Clippy 通过，签名、时间边界和归档重送 HTTP 契约已编译。UI 范围检查 98 个视图及 247 个组件均存在且非空 | 功能未测。Docker 待验上述场景、取消事件、通知早于创建回执、并发及恢复审计与钱包对账 | [回调实现](../src/user_directory/payment_orders/airwallex/notification.rs) · [HTTP 契约](../tests/auth_http/payment_config.rs) |
| Airwallex 订单 / 主动查单与取消 | 查单匹配意图与站内订单号、数值或字符串金额、CNY 及付款状态；重复刷新和取消并发时核对钱包 | 0449 格式检查及全工作区全特性严格 Clippy 通过，金额及错单契约已编译 | 功能未测。Docker 待验取消/到期扫描、迟到付款、渠道超时、已付无效金额重查及流水幂等 | [查单实现](../src/user_directory/payment_orders/airwallex/query.rs) · [回执契约](../src/user_directory/payment_orders/airwallex/tests.rs) |
| 会员充值 / Airwallex 支付意图 | 核对确定性请求号、金额为 JSON 数值、可选字段、授权与收银台字段 | 0448 首次编译发现令牌类型推导和 HTTP 客户端 JSON 方法问题，修正后格式与全工作区全特性严格 Clippy 通过，请求体契约已编译 | 功能未测。Docker 待验缓存与凭据轮换、可选账号头、超时与丢失回执、前端收银台及数据库订单对账 | [下单实现](../src/user_directory/payment_orders/airwallex.rs) · [请求体契约](../src/user_directory/payment_orders/airwallex/tests.rs) |
| 支付渠道管理 / Airwallex 实例启停 | 检查无效 API 地址、启停、留空密钥保留与结账限额 | 0447 格式及严格全目标全特性 Clippy 通过；管理 HTTP 契约已编译。UI 范围核对 98 个视图与 247 个组件 | 功能未测。Docker 待验管理员与会员操作、旧实例补录、启停可见性与敏感字段屏蔽 | [管理契约](../tests/auth_http/payment_config.rs) |
| 用户迁移 / 微信连接设置 | 旧版模式回退、独立凭据、显式关闭、重复执行与不同密钥冲突 | 0446 格式与全目标全特性严格 Clippy 通过；模式回退、关闭、重跑及冲突契约已编译 | 功能未测。Docker 待验 PostgreSQL 读取至候选库、回滚、管理页配置状态及公众号支付配置读取 | [导入与契约](../src/settings/wechat_connect/import.rs) · [候选库安装](../src/bin/easyapi-users/oidc_settings.rs) |
| 微信充值 / 公众号支付授权与回调 | 检查授权 URL、支付路径 Cookie、状态不符回跳、续接签发与下单 | 0445 格式及全目标全特性严格 Clippy 通过，缺失浏览器状态的 HTTP 契约已编译。UI 范围检查覆盖 98 个视图和 247 个组件 | 功能未测。Docker 待验反代路径前缀、授权拒绝、错误状态、兑换失败、令牌过期与成功支付到账 | [路由实现](../src/user_directory/payment_orders/wechat_oauth.rs) · [HTTP 契约](../tests/auth_http/payment_config.rs) |
| 会员充值 / 微信内授权报价与 JSAPI 预支付 | 验证 AppID 优先级、同公众号多实例选择、授权前不落单、回跳路径和收银台签名 | 0444 首轮严格 Clippy 指出一处条件可简化，修正后格式与全目标全特性严格 Clippy 通过。AppID 和回跳路径契约已编译 | 功能未测。Docker 待验 OAuth 跳转与回调接通后的端到端流程、报价、预支付失败及付款后到账 | [下单入口](../src/user_directory/payment_orders/create.rs) · [微信契约](../src/user_directory/payment_orders/wxpay/tests.rs) |
| 管理员设置 / 微信连接凭据 | 保存公众号凭据，留空密钥再次保存，拒绝公众号与移动应用同时启用，按权限检查返回字段 | 0443 格式及全目标全特性严格 Clippy 通过，HTTP 契约已编译。UI 范围检查覆盖 98 个视图、247 个组件，无缺失或空文件 | 功能未测。Docker 待验空库与 0187 升级、密钥保留、冲突回滚、权限、审计与备份恢复 | [HTTP 契约](../tests/auth_http/registration_settings.rs) · [数据库迁移](../migrations/0188_wechat_connect_settings.sql) |
| 迁入微信订单 / 独立公众号 AppID | 核对公众号订单的付款、退款身份及同一实例内不同 AppID 的错配 | 0442 格式与全目标全特性严格 Clippy 通过，应用匹配、订单确认及退款绑定契约已编译 | 功能未测。Docker 待验旧库投影、实际回调及退款查询，逐笔核对原订单与流水 | [应用匹配契约](../src/user_directory/payment_orders/wxpay/tests.rs) |
| 会员充值 / 微信授权返回后的下单参数 | 验证旧密钥、类型隔离、有效期边界、支付方式冲突、签名金额优先及无效请求无订单 | 0441 格式和全目标全特性严格 Clippy 通过，密钥轮换、类型与过期边界契约已编译 | 功能未测。Docker 待验固定上游签发到 Rust 消费、登录要求和订单参数。微信 OAuth 与 JSAPI 链路待实施 | [令牌验证](../src/payment_resume.rs) · [下单入口](../src/user_directory/payment_orders/create.rs) |
| 会员和管理员退款工单 / 微信原路退款、迁入未结退款 | 验证原交易总额、退款身份与金额、处理中及终态、查询失败后同号重送 | 0440 格式检查与全目标全特性严格 Clippy 通过。原交易号、退款单号、退款金额与旧单号生成规则的契约已编译 | 功能未测。Docker 待验自助和审批、部分退款、渠道超时、旧记录查询、进程中断恢复及钱包冻结、扣回和释放对账 | [渠道实现](../src/user_directory/payment_orders/wxpay/refund.rs) · [回执契约](../src/user_directory/payment_orders/wxpay/tests.rs) |
| 会员充值 / 微信加密付款通知 | 错误签名返回 400 且无流水；已归档订单收到有效通知后返回成功；再次投递仍只有一条充值流水 | 0439 契约已编译，格式检查和全目标全特性严格 Clippy 通过。UI 范围检查覆盖 98 个视图及 247 个组件，无缺失或空文件 | 功能未测。Docker 待验上述场景、多实例绑定、密文或金额不符、并发重送、恢复审计与余额对账 | [回调实现](../src/user_directory/payment_orders/wxpay/notification.rs) · [HTTP 契约](../tests/auth_http/payment_config.rs) |
| 微信充值 / 取消、到期与归档 | 核对未付交易身份、已付保护、关单 204 空回执及到期扫描的来源条件 | 0438 格式与全目标全特性严格 Clippy 通过，关单与到期筛选契约已编译 | 功能未测。Docker 待验会员与管理员取消、扫描与付款并发、关单超时、归档后迟到付款与钱包对账 | [关单契约](../src/user_directory/payment_orders/wxpay/tests.rs) · [到期筛选](../src/user_directory/payment_orders/expiry/tests.rs) |
| 会员充值 / 微信支付主动查单 | 回执核对 SUCCESS、应用、商户、站内订单号、CNY 和整数分；原占位交易号可换为微信交易号 | 0437 格式与全目标全特性严格 Clippy 通过，回执匹配契约已编译 | 功能未测。Docker 待验 GET 请求及回执签名、无效金额重查、重复与并发入账、原订单和钱包流水对账 | [查单实现](../src/user_directory/payment_orders/wxpay/query.rs) · [回执契约](../src/user_directory/payment_orders/wxpay/tests.rs) |
| 会员充值 / 微信 Native 与 H5 预支付 | H5 回跳替换旧订单号并保留恢复令牌，桌面返回二维码；网关回执核对时间、序列号及原文签名 | 0436 格式与全目标全特性严格 Clippy 通过，H5 回跳契约已编译 | 功能未测。Docker 待验模拟网关请求签名、回执验签失败、客户端 IP、支付详情持久化和桌面及手机页面 | [下单实现](../src/user_directory/payment_orders/wxpay.rs) · [回跳契约](../src/user_directory/payment_orders/wxpay/tests.rs) |
| 支付实例与收银台 / 官方微信支付配置 | 验证缺字段、API v3 密钥字节数、无效 RSA 密钥的错误码及元数据，实例启停后检查公开限额与凭据脱敏 | 0435 格式及全目标全特性严格 Clippy 通过，HTTP 契约已编译 | 功能未测。Docker 待验原 ID 补录、字段保护、启停回滚、官方与 EasyPay 共存及普通会员收银台 | [配置契约](../tests/auth_http/payment_config.rs) · [微信配置校验](../src/user_directory/provider_directory/managed/wxpay.rs) |
| 管理订单与工单 / 迁入支付宝未结退款 | 覆盖首次提交、双号一致、仅存回执号、双号冲突及身份缺失 | 0434 格式与全目标全特性严格 Clippy 通过，退款身份契约已编译 | 功能未测。Docker 待验旧库导入、超时恢复、重复查询、签名回执与钱包预占对账 | [恢复实现](../src/user_directory/payment_orders/imported_refund.rs) · [身份契约](../src/user_directory/payment_orders/alipay/tests.rs) |
| 工单 / 支付宝原路退款 | 核对签名回执的原订单号、退款请求号与本笔退款金额，重试沿用同一请求号 | 0433 格式及全目标全特性严格 Clippy 通过，回执字段匹配用例已编译 | 功能未测。Docker 待验部分退款、提交后断连、原号查询及重提、进程中断、资金预占与累计退款对账 | [渠道实现](../src/user_directory/payment_orders/alipay/refund.rs) · [回执契约](../src/user_directory/payment_orders/alipay/tests.rs) |
| 会员和管理订单 / 支付宝取消、过期及可恢复归档 | 区分未付款、交易不存在、渠道错误、回显订单号冲突与已付款；到期扫描只选有原应用快照的本机充值订单 | 0432 格式与全目标全特性严格 Clippy 通过，关单判定与到期筛选契约已编译 | 功能未测。Docker 待验会员及管理员取消、关单失败、归档后迟到通知恢复与充值流水对账 | [关单契约](../src/user_directory/payment_orders/alipay/tests.rs) · [到期筛选](../src/user_directory/payment_orders/expiry/tests.rs) |
| 会员充值 / 支付宝异步通知 | 会员创建桌面跳转订单后，发送无效签名、商户冲突、有效付款和重复通知，逐次检查文本回执、订单状态与充值流水 | 0431 格式与全目标全特性严格 Clippy 通过，HTTP 契约已编译。UI 范围检查确认 98 个视图、247 个组件均存在且非空 | 功能未测。Docker 待验回调与主动查单并发、进程中断、取消后付款和余额对账 | [HTTP 契约](../tests/auth_http/payment_config.rs) · [通知实现](../src/user_directory/payment_orders/alipay/notification.rs) |
| 会员充值 / 支付宝主动查单 | 用合成 RSA 密钥构造签名查询回执，检查原始字节验签、操作名匹配和金额字段回退 | 0430 格式与全目标全特性严格 Clippy 通过，契约已编译 | 功能未测。Docker 待验网关已付与未付、金额异常重查、重复及并发查单、交易号更新与余额对账 | [查询契约](../src/user_directory/payment_orders/alipay/tests.rs) · [查单实现](../src/user_directory/payment_orders/alipay/query.rs) |
| 会员充值 / 支付宝官方下单 | 用运行时生成的 RSA 密钥验签，核对含特殊字符的商品名、金额、支付方法和回跳字段 | 0429 首轮发现未使用的导入和测试断言编译错误；修正后格式与全目标全特性严格 Clippy 通过。签名契约已编译 | 功能未测。Docker 待验 H5、桌面扫码、签名回执、失败回退、二维码深链和原 EasyPay 订单回执 | [签名契约](../src/user_directory/payment_orders/alipay/tests.rs) · [下单适配](../src/user_directory/payment_orders/alipay.rs) |
| 支付实例与会员收银台 / 支付宝官方渠道 | 缺私钥时创建失败，完整实例可启停，编辑留空保留密钥，管理员回执脱敏，会员可见人民币单笔限额 | 0428 格式及全目标全特性严格 Clippy 通过，HTTP 契约已编译 | 功能未测。Docker 待验迁入实例补录、公钥别名、官方与 EasyPay 共存、桌面与移动端收银台 | [配置契约](../tests/auth_http/payment_config.rs) |
| 会员充值 / 旧订单唯一实例 | 单一停用实例可参与匹配；跨渠道歧义、card 与 EasyPay 不匹配、缺渠道且缺支付方式时均不选实例 | 0427 匹配契约已编译，格式与全目标全特性严格 Clippy 通过 | 功能未测。Docker 待验原库快照读取、多个实例、查单期间配置变动、回调及流水对账 | [实例解析及契约](../src/user_directory/payment_orders/easypay.rs) |
| 迁入订单 / EasyPay 商户与实例 | 旧库无商户号且有绑定时可向原实例确认；身份未采集、商户冲突或实例冲突时不入账 | 0426 投影与绑定契约已编译。首轮 Clippy 指出测试模块位置，移动后格式和全目标全特性严格 Clippy 通过 | 功能未测。Docker 待验 PostgreSQL 采集、停用实例查单、重复通知与会员余额对账 | [订单投影](../src/bin/easyapi-users/payment_orders/projection.rs) · [绑定契约](../src/user_directory/payment_orders/easypay.rs) |
| 会员充值 / EasyPay 异步通知 | 归档后依次发送错误签名、网关未付、网关确认已付及重复通知，检查 GET/POST 文本回执和入账次数 | 0425 契约已编译，格式检查与严格 Clippy 通过。UI 范围检查覆盖 98 个视图、247 个组件，缺失或空文件为 0 | 功能待测。Docker 另验实例停用、多实例归属、并发查单和入账中断恢复 | [回调契约](../tests/auth_http/payment_config.rs) · [回调实现](../src/user_directory/payment_orders/easypay/notification.rs) |
| 会员和管理订单 / EasyPay 取消、过期和归档 | 模拟网关已付时会员取消得到 already_paid，未付时管理员取消得到 cancelled，会员删除后保留归档恢复标志；到期筛选区分本机、迁入及实例不匹配记录 | 0424 格式及全目标全特性严格 Clippy 通过，HTTP 契约与到期筛选契约已编译 | 功能未测。Docker 待验定时扫描、查单失败、并发支付、重复取消及归档后迟到回调 | [HTTP 契约](../tests/auth_http/payment_config.rs) · [到期契约](../src/user_directory/payment_orders/expiry/tests.rs) |
| 会员充值 / EasyPay 主动查单与入账 | 模拟 api.php 接收 URL 与表单两份查询参数，返回嵌套的字符串支付状态、金额和数字交易号；会员重复查单得到 COMPLETED，充值流水仅一笔 | 0423 格式与全目标全特性严格 Clippy 通过，模拟网关 HTTP 契约已编译 | 功能未测。Docker 待验成功与失败码、订单号错配、非法金额重查、并发入账及凭据脱敏 | [会员查单契约](../tests/auth_http/payment_config.rs) |
| 会员充值 / EasyPay 下单 | 用原订单入口生成弹窗地址并独立核对金额、订单号、移动端设备、子渠道和 MD5 签名 | 0422 首轮 Clippy 指出集合断言写法，修正后格式及全目标全特性严格 Clippy 通过，HTTP 契约已编译 | 功能未测。Docker 待验模拟 mapi.php 网关、H5 地址、相对二维码、无效回跳地址、网关超时和重复通知到账 | [订单契约](../tests/auth_http/payment_config.rs) |
| 支付实例与收银台 / EasyPay 启停 | 配置缺项回滚、有效配置启用、空密钥保留、自定义名称和限额可见、停用或删除后方式消失 | 0421 格式及全目标全特性严格 Clippy 通过，HTTP 契约已编译 | 功能未测。Docker 待验 0186 升级、迁入补录、与 Stripe 共存、普通会员及移动端收银台 | [支付配置契约](../tests/auth_http/payment_config.rs) |
| 管理工单 / 结单时主动恢复退款 | 会员提交关闭请求返回 403；管理员关闭带有迁入 RESERVED 退款的工单，在交易号缺失时记录失败原因并完成关单 | 0420 格式及全目标全特性严格 Clippy 通过，HTTP 契约已编译 | 功能未测。Docker 待验渠道待定、查询期间权限撤销或并发关单、本机与迁入退款的优先顺序及累计金额修复 | [状态入口契约](../tests/auth_http/support_tickets.rs) |
| 本机 Stripe 工单退款 / 渠道终态与本地结算中断 | 收到成功回执后强制订单写入失败，检查待结算退款号和资金回滚；重开数据库后重复查询，仅生成一次完成事件 | 0419 格式与全目标全特性严格 Clippy 通过，中断与重开库契约已编译 | 功能未测。Docker 待验成功与失败回执、并发认领、后台扫描、强制终止、钱包与工单事件对账 | [退款调度与契约](../src/user_directory/payment_orders/ticket_refund/dispatch.rs) |
| 迁入退款 / 首次提交前失败 | 缺少交易号时返回 MISSING_TRADE_NO，有提交迹象时保留预占；模拟订单写入失败，重试后两次查询仅释放一次会员冻结 | 0418 格式检查及全目标全特性严格 Clippy 通过，事务中断与重试契约已编译 | 功能未测。Docker 待验会员与邀请人余额、实例及币种冲突、脱敏配置、工单可重试状态和进程中断 | [迁入退款结算](../src/user_directory/payment_orders/imported_refund.rs) |
| 迁入 Stripe 退款 / 渠道已确认、本地结算中断 | 强制订单更新失败，检查退款号、PENDING、REFUND_SETTLEMENT_RETRY 和订单状态；重开库后在无渠道配置时完成结算，重复查询得到同一终态 | 0417 格式检查和全目标全特性严格 Clippy 通过，中断与重开库契约已编译 | 功能未测。Docker 待验资金冻结、进程被终止、迟到的渠道响应、并发查询和迁入字段拒绝 | [恢复实现与契约](../src/user_directory/payment_orders/imported_refund.rs) |
| 管理订单与工单 / 迁入 Stripe 退款后台恢复 | 按状态和两分钟边界分批，跳过终态，相同时间按 ID 续扫；已预占退款认领后中断可按原身份恢复 | 0416 首次 Clippy 发现契约对业务错误使用 unwrap 的编译错误，修正后格式及全目标全特性严格 Clippy 通过，批次契约已编译 | 功能未测。Docker 待验 0185 升级与空库、超过 25 笔、超时续扫、认领后重启、并发手动查询、回执丢失与账务对账 | [旧退款恢复](../src/user_directory/payment_orders/imported_refund.rs) |
| 支付实例管理 / 迁入 Stripe 凭据补录 | 会员编辑返回 403，空密钥拒绝补录，进行中订单返回 409，无效币种整体回滚，重复提交保留一个实例，删除后原条目继续屏蔽 | 0415 格式检查与全目标全特性严格 Clippy 通过，HTTP 契约已编译 | 功能未测。Docker 待验上述流程、会员渠道、退款资格、可发布密钥与旧退款查询 | [支付配置契约](../tests/auth_http/payment_config.rs) |
| 管理订单 / 旧 Stripe 退款恢复 | 已有渠道退款 ID 时查询该退款，首次响应丢失时在允许期限内使用原请求；成功或失败时原子结算，待定保留资金；无冻结单时校验应冻结积分为零 | 0414 格式及全目标全特性严格 Clippy 通过，零冻结金额契约已编译 | 功能未测。Docker 待验模拟渠道、重复查询、事务中断、脱敏实例、工单读回与迁入账务对账 | [旧退款查询](../src/user_directory/payment_orders/imported_refund.rs) |
| 迁入退款 / 返利冲回 | 冲回 1，实际冻结 0.75，冻结返利 0.10，预期钱包补扣 0.15；预占不足应回滚，重复结果仅结算一次，释放时无补扣 | 0413 首轮发现契约变量重名，修正后格式及全目标全特性严格 Clippy 通过，契约已编译 | 功能未测。Docker 待验多笔入账顺序、其他退款已归属份额、中断回滚、0184 升级与恢复 | [迁入冻结契约](../tests/imported_refund_hold.rs) |
| 迁入退款 / 邀请人钱包 | 订单返利 1、邀请人实际冻结 0.75，结算应使用 0.75；同向重试仅一笔邀请人流水，错误邀请人和反向结算应失败 | 0412 格式及全目标全特性严格 Clippy 通过，共用退款 ID 的会员与邀请人契约已编译 | 功能未测。Docker 待验无钱包冻结、批次分配不足、跨用户流水归属与 0183 升级 | [冻结结算契约](../tests/imported_refund_hold.rs) |
| 迁入退款 / 会员冻结积分 | 冻结本金 2、奖励 1，实际奖励批次仅分配 0.5；扣取与释放均应清零本笔冻结，批次仅处理 0.5；重复同向请求只有一笔流水，反向请求失败 | 0411 最终格式及全目标全特性严格 Clippy 通过，契约已编译 | 功能未测。Docker 待验期初差异、并发及重启、历史分页、0182 升级恢复和渠道回执接入 | [迁入冻结契约](../tests/imported_refund_hold.rs) |
| 旧工单 / 退款详情回读 | 同 ID 快照为 PENDING、账务为 SUCCEEDED 时展示已结算状态；缺少恢复记录时仍可读取匹配快照的原因；订单归属冲突应报错 | 0410 格式和全目标全特性严格 Clippy 通过，HTTP 契约已编译 | 功能未测。Docker 待验迁入快照、冲突回滚、旧库升级、密钥不匹配、普通用户与管理员页面读回 | [工单详情契约](../tests/auth_http/support_tickets.rs) |
| 管理订单 / 手动查询退款 | 普通用户返回 403，非法订单 ID 返回 400，只有已失败记录时返回 PENDING_REFUND_NOT_FOUND；手动查询应与后台认领互斥 | 0409 格式和全目标全特性严格 Clippy 通过，新增 HTTP 契约已编译。页面范围检查核对 98 个视图、247 个组件，缺失或空文件为 0 | 功能未测。Docker 待验手动查询与后台并发、渠道超时、成功结算、0181 升级后旧认领过期，以及原页面操作 | [订单 HTTP 契约](../tests/auth_http/stripe_webhook.rs) |
| 会员工单 / 自助退款 | 合格订单缺少交易号时创建工单并显示 SELF_SERVICE 失败退款，保留原留言和失败事件；积分不足时仅记录自动申请失败 | 0408 格式及全目标全特性严格 Clippy 通过，会员 HTTP 契约已编译 | 功能未测。Docker 待验自助开关、重复提交、会员权限、Stripe 结果及重启后详情 | [会员工单契约](../tests/auth_http/stripe_webhook.rs) |
| 管理工单 / Stripe 提交与恢复 | 审批冻结后提交；成功扣取并回写累计目标，失败释放，未知保留；并发认领、响应丢失和重启后按原请求号或渠道退款 ID 恢复 | 0407 最终格式检查与全目标全特性严格 Clippy 通过，累计目标及重放期限契约已编译 | 功能未测。Docker 待验模拟渠道、提交前后中断、重复回执、旧认领过期、工单事件顺序、并发关单、0180 升级与对账 | [派发与恢复](../src/user_directory/payment_orders/ticket_refund/dispatch.rs) |
| 退款 / 资金结算 | 返利记录不完整时回滚会员扣取；修复合成样本后重复扣取仅各产生一笔流水，反向释放及不匹配的用户应失败 | 0406 格式及全目标全特性严格 Clippy 通过，事务契约已编译 | 功能未测。Docker 待验并发回执、进程中断、无冻结金额的退款及 0179 升级恢复 | [资金事务契约](../tests/refund_wallet.rs) |
| Stripe / 退款提交与结果查询 | 同一请求重放的幂等键和表单相同，两笔部分退款的键不同；有退款 ID 时用 GET；按币种校验精度、换算最小单位并映射渠道状态 | 0405 格式及全目标全特性严格 Clippy 通过，请求契约已编译 | 功能未测。Docker 待验模拟渠道超时、重放、回执不符、重复回调、工单结算与重启恢复 | [请求契约](../src/payment_config/stripe_refund/tests.rs) |
| 管理工单 / EasyPay 提交前失败 | 使用有交易号的订单，商户号大小写差异应匹配并返回 REFUND_RECOVERY_UNSUPPORTED，商户号不符应返回 PROVIDER_METADATA_MISMATCH，两种情况各释放一次 | 0404 格式和全目标全特性严格 Clippy 通过，HTTP 契约已编译 | 功能未测。Docker 待验无渠道请求、无重复冻结、配置缺项、详情与退款重试 | [工单 HTTP 契约](../tests/auth_http/stripe_webhook.rs) |
| 管理工单 / 缺少渠道交易号 | 为缺少交易号的完成订单批准 1.25 元，预期返回 FAILED 和 MISSING_TRADE_NO，会员详情与审批结果一致，冻结及释放各一笔 | 0403 格式、全目标全特性严格 Clippy 通过，HTTP 契约已编译 | 功能未测。Docker 待验重试序号、并发、订单及工单状态、重启回读与 0178 升级恢复 | [审批契约](../tests/auth_http/stripe_webhook.rs) |
| 退款 / 两类资金同时预占 | 返利不足时回滚会员冻结；提交后同参重试返回原记录，更换返利或会员金额时拒绝重复预占 | 0402 格式及全目标全特性严格 Clippy 通过，事务契约已编译 | 功能未测。Docker 待验并发、进程中断、0177 升级恢复及与旧独立冻结冲突 | [资金预占契约](../tests/refund_wallet.rs) |
| 管理工单 / 退款批准失败后重试 | 渠道关闭退款时批准 1.25，重试请求另传 3；两次应返回 403，详情仍显示待管理员处理和 1.25，允许重试，工单消息数不变 | 0401 格式及全目标全特性严格 Clippy 通过，HTTP 契约已编译 | 功能未测。Docker 待验管理员与普通用户权限、工单详情与重启后重试 | [工单 HTTP 契约](../tests/auth_http/stripe_webhook.rs) |
| 邀请返利 / 退款成功结算 | 冲回 4 积分，实际已冻结钱包 1.5，结算时从冻结返利取 1、可用返利取 0.75，钱包再补扣 0.75；重复回调仅一笔冲回，反向释放失败，其他预占保留 | 0400 契约已编译，格式和全目标全特性严格 Clippy 通过 | 功能未测。Docker 待验并发、进程中断、0176 升级与恢复、账务对账和页面明细；正额退款入口待接通 | [事务契约](../tests/refund_affiliate.rs) |
| 邀请返利 / 钱包冻结与释放 | 应冻结 2、可用 1.5 时冻结充值 1 与奖励 0.5；重复释放后批次与余额恢复且仅有两条流水 | 0399 格式检查、全目标全特性严格 Clippy 通过，契约已编译 | 功能未测。Docker 待验并发、重启、0175 升级恢复、与订阅共用奖励批次及明细回读 | [事务契约](../tests/refund_affiliate.rs) |
| 邀请返利 / 退款预占与释放 | 依入账时间分配，重复请求复用，超额申请回滚，释放后应保留原先其他退款的预占 | 0398 格式及全目标全特性严格 Clippy 通过，新增事务契约已编译 | 功能未测。Docker 待验并发预占、历史预占、重启释放及 0174 升级。邀请人钱包冻结与成功冲回尚待实现 | [事务契约](../tests/refund_affiliate.rs) |
| 钱包 / 退款冻结扣取与释放 | 扣取降低冻结余额并冲回已分配奖励，释放全额返还本金与奖励；重复结算只生成一条结算流水，反向结算应失败 | 0397 格式及全目标全特性严格 Clippy 通过，钱包事务契约已编译 | 功能未测。Docker 待验并发回调、事务中断回滚、分页及 0173 升级和重启；资金入口与渠道回调待接入 | [事务契约](../tests/refund_wallet.rs) |
| 钱包 / 退款积分预占 | 同一请求复用冻结记录，指纹冲突拒绝；仅分配原奖励批次的剩余积分，外层事务回滚时恢复余额 | 0396 格式及全目标全特性严格 Clippy 通过，事务契约已编译 | 功能未测。Docker 待验并发重试、进程中断、余额与积分历史、0172 升级与恢复；工单发起正额预占待接入 | [事务契约](../tests/refund_wallet.rs) |
| 部分退款 / 金额输入 | 大金额保留最后一分，接受原查询中的前导零、小数和科学计数法，拒绝超出分的精度。批准与重试均按指定本金报价 | 0395 格式、全目标全特性严格 Clippy 通过，新增断言已编译 | 功能未测。Docker 待验部分批准、旧工单重试、订单余额截断与正额资金预占 | [金额契约](../src/user_directory/payment_orders/refund_quote.rs) |
| 双方工单 / 关联变更后读取退款 | 会员和管理员看到当前退款、八位小数积分和渠道回执，响应排除请求幂等键和内部请求号 | 0394 格式与全目标全特性严格 Clippy 通过，含旧库迁移特性的 HTTP 契约已编译 | 功能未测。Docker 待验快照命中、关联变更、恢复记录缺失、重启及他人数据隔离 | [HTTP 契约](../tests/auth_http/support_tickets.rs) |
| 管理工单 / 结单时修复成功退款累计值 | 全额和部分退款状态正确，多次修复不重复累加，积分保留八位小数 | 0393 首轮检查发现断言要求错误类型实现 Debug，修正后 Rust 格式、默认构建和全目标全特性严格 Clippy 通过，金额断言已编译 | 功能未测。Docker 待验多笔成功退款、处理中的退款、缺失恢复记录回滚、工单详情及重启回读 | [金额修复与断言](../src/user_directory/payment_orders/settled_refund.rs) |
| 管理订单 / 代建退款工单；迁入退款恢复记录 | 会员不能代建，活动工单冲突，零余额保留批准金额与管理员留言；核对每笔退款的加密回读与总数 | 0392 默认构建、格式、全目标全特性严格 Clippy、Python 演练脚本语法及 UI 范围检查通过（98 个视图、247 个组件）。新增契约已编译 | Docker 待验管理员代建、并发审核、旧库迁入及重建、密钥恢复；正额退款仍待接入 | [HTTP 契约](../tests/auth_http/stripe_webhook.rs) · [迁移演练](../scripts/legacy_candidate_fixture.py) |
| 既有会员与管理工单 / 本机提前执行的契约 | 检查账号工单创建、管理员状态变更与历史读取 | 0392 本机运行 cargo test --test auth_http support_tickets，3 项通过，0 项失败，424 项过滤。执行发生在代建入口最终修正之前 | 完整重构后在 Docker 复测；本轮未运行新增退款契约 | [HTTP 契约](../tests/auth_http/support_tickets.rs) |
| 退款工单 / 预占前可退额度为零 | 自动退款失败仍返回工单，时间线有失败事件；批准和重试均返回 400 及 NO_REFUNDABLE_AMOUNT，审核金额保留且详情允许重试 | 0391 Rust 格式、全目标全特性严格 Clippy 通过，HTTP 契约已编译 | 功能未测。Docker 待验并发申请、余额变更后的重试、无冻结流水与重启回读 | [HTTP 契约](../tests/auth_http/stripe_webhook.rs) |
| 管理工单 / 驳回退款 | 会员调用审核返回 403，金额精度错误与缺少已批准金额的重试返回 400。驳回后会员能看到审核结果、管理员留言与系统事件 | 0390 首轮严格 Clippy 报告金额条件表达式可简化，修正后格式与全目标全特性 Clippy 通过；HTTP 契约已编译，UI 范围检查 98 个视图、247 个组件均在 | 功能未测。Docker 待验迁入退款工单、无留言驳回、写入失败回滚及重启回读。批准、重试仍待接入资金处理 | [HTTP 契约](../tests/auth_http/stripe_webhook.rs) |
| 会员工单 / 提交人工退款申请 | 他人订单返回 403，关闭自助退款的渠道允许提交人工申请，同一订单重复创建返回 409 | 0389 Rust 格式、全目标全特性严格 Clippy 通过，HTTP 契约已编译。UI 范围检查 98 个视图、247 个组件均在 | 功能未测。Docker 待验并发提交、迁入订单、工单取消后重新申请及重启回读。自动退款待开发 | [HTTP 契约](../tests/auth_http/stripe_webhook.rs) |
| 管理工单 / 修改状态 | 核对管理员权限、状态值、终态冲突、留言与事件排序、会员未读；订单仍在退款却缺少记录应拒绝结单 | 0388 Rust 格式及全目标全特性严格 Clippy 通过，HTTP 契约已编译。UI 范围检查 98 个视图、247 个组件均在 | 功能未测。Docker 待验原页面操作、重复与并发更新、事务回滚、迁入退款按工单或订单查找；退款渠道执行及成功退款账务修复待开发 | [HTTP 契约](../tests/auth_http/support_tickets.rs) |
| 会员工单 / 创建账号工单 | 模块关闭、引用他人 Key、标题过长均应拒绝。带本人 Key 提交应记录名称快照，无 Key 也能提交，初始摘要为管理员未读、提交人已读 | 0387 Rust 格式及全目标全特性严格 Clippy 通过，HTTP 契约已编译。UI 范围检查覆盖 98 个视图、247 个组件，缺失或空文件为 0 | 功能未测。Docker 待验页面提交、迁入 Key 和分组、首条消息写入失败回滚与重启回读 | [HTTP 契约](../tests/auth_http/support_tickets.rs) |
| 会员工单 / 取消、关闭、重开 | 他人工单返回 404，已被处理的工单拒绝取消，关闭生成系统事件，过期及第二次重开返回 409 | 0386 格式、全目标全特性严格 Clippy 通过，HTTP 契约已编译。UI 检查 98 个视图、247 个组件，缺失或空文件为 0 | 功能未测。Docker 待验并发重开、七天边界、重启后状态和消息一致性 | [HTTP 契约](../tests/auth_http/support_tickets.rs) |
| 双方工单 / 详情及回复 | 核对消息排序、会员归属、管理员资料可见性和终态拒绝。重放旧消息并确认 event_data 返回字符串 | 0385 格式检查、全目标全特性严格 Clippy 和演练脚本语法检查通过。UI 范围检查覆盖 98 个视图和 247 个组件，缺失或空文件为 0 | Docker 功能未测。待验并发回复、旧消息与退款回读、0170 升级与回退 | [HTTP 契约](../tests/auth_http/support_tickets.rs) · [迁移演练](../scripts/legacy_candidate_fixture.py) |
| 会员及管理工单 / 历史列表和未读 | 功能关闭仍能查本人记录，会员访问管理摘要应为 403、标记他人工单应为 404。重复标记已读后会员未读列表为空，管理员未读仍按自己的读取时间计算。迁移演练核对原活动时间与读取时间相等 | 0384 Rust 格式及全目标全特性严格 Clippy 通过，HTTP 契约已编译，候选库演练脚本语法检查通过。UI 范围检查 98 个视图、247 个组件均在 | 功能未测。Docker 待验重建、只读源对账、重启恢复、分页搜索、并发标记和新消息到达 | [HTTP 契约](../tests/auth_http/support_tickets.rs) · [迁移演练](../scripts/legacy_candidate_fixture.py) |
| 管理设置 / 工单可见性 | 普通会员写入应返回 403；管理员启用但隐藏后，公开接口应显示关闭。打开用户可见应生效，再关闭模块后账号和退款分类值仍应保留。迁移样本覆盖旧库启用但缺少可见键、账号分类 off | 0383 Rust 格式及全目标全特性严格 Clippy 通过，HTTP 契约已编译；候选库演练脚本语法通过。UI 检查 98 个视图、247 个组件，缺失或空文件为零 | 功能未测。Docker 待验原页面保存、刷新、重启、0168 升级、旧库重跑及备份恢复 | [设置契约](../tests/auth_http/payment_config.rs) · [迁移演练](../scripts/legacy_candidate_fixture.py) |
| 会员订单 / 退款报价 | 本人按本金 4 元报价，3% 手续费应为 0.12 元，样本无原手续费时渠道应退 3.88 元并回收 4 积分；他人查询应返回 403。部分退款的最后一期应回收剩余分和八位积分 | 0382 格式及全目标全特性严格 Clippy 通过，HTTP 契约和尾差用例已编译。UI 范围检查 98 个视图、247 个组件均在 | 功能未测。Docker 待验余额不足、当前费率调整、关闭退款、旧单快照、返利回收、并发余额变化和只读性 | [报价计算](../src/user_directory/payment_orders/refund_quote/amounts.rs) · [HTTP 契约](../tests/auth_http/stripe_webhook.rs) |
| 会员及管理订单 / 取消、归档与迟到收款 | 两种角色分别取消并删除本地 Stripe 充值；他人取消应返回 403，重复取消应返回 400，归档详情应返回 404。错误实例的回调不能恢复；正确回调重复送达应仅入账一次，详情恢复可见且可核对取消和归档人 | 0381 Rust 格式及全目标全特性严格 Clippy 通过，扩展的 HTTP 契约已编译 | 功能未测。Docker 待验已有交易号的渠道查单及取消、与付款回调并发、取消次数限额、0167 升级和恢复 | [HTTP 契约](../tests/auth_http/stripe_webhook.rs) |
| 会员订单 / 充值超时 | 到期边界允许过期，提前一微秒保持待支付；快照变化跳过更新，重复处理只写一次审计。渠道交易号和商户单号均匹配的未付款 Intent 才能发起取消 | 0380 首次编译发现测试断言要求错误类型实现 Debug，改为结果匹配后格式及全目标全特性严格 Clippy 通过，契约已编译 | 功能未测。Docker 待验定时扫描、渠道查单及取消超时、回调与扫描竞争、五分钟恢复、重启和订单页回读 | [过期契约](../src/user_directory/payment_orders/expiry/tests.rs) · [渠道查询](../src/user_directory/payment_orders/reconcile.rs) |
| 支付 / 到账邮件 | 充值自定义模板应显示 12.00 积分、10.25 本金并转义收件人名称；旧版或新版投递键存在时应跳过 SMTP。订阅模板应显示分组和天数，激活后以配置时区显示到期时间 | 0379 Rust 格式、全目标全特性严格 Clippy 通过，充值和订阅契约已编译 | 功能未测。Docker 待用本地 SMTP 收信，核对发送失败时订单仍已完成、回调重投、旧库去重及进程中断窗口 | [通知契约](../src/user_directory/payment_orders/notice/tests.rs) · [发送实现](../src/user_directory/payment_orders/notice.rs) |
| 管理订单 / 充值履约重试 | 模拟赠送流水写入失败，应保留原余额并显示 FAILED；普通会员应返回 403。两个管理员重试请求应一次成功、一次返回 INVALID_STATUS，只产生一组入账流水。另验未付款、退款中、处理未到五分钟及超过五分钟 | 0378 格式及全目标全特性严格 Clippy 通过，HTTP 契约已编译。前端范围检查 98 个视图、247 个组件，缺失或空文件为 0 | 功能未测，无复测记录。Docker 待验原列表按钮、失败审计、重启重试、回调与人工并发、历史订单与钱包对账 | [HTTP 契约](../tests/auth_http/payment_config.rs) · [入账事务](../src/user_directory/payment_orders/fulfillment.rs) |
| 会员充值 / Stripe 异步回调 | 无渠道、无关事件和已签名未知订单应空 200；过期或错误签名应返回 400，实例或金额不符应返回 500。取消后收到成功事件，两个并发投递应只入账一次，保留取消记录并绑定交易号 | 0377 Rust 格式及全目标全特性严格 Clippy 通过，HTTP 契约已编译。UI 范围检查 98 个视图、247 个组件，缺失或空文件为 0 | 功能未测。Docker 待验签名版本、重复回调、过期宽限、回调与查单并发、进程中断、原页面读回和 0166 升级回退 | [HTTP 契约](../tests/auth_http/stripe_webhook.rs) · [验签与结算](../src/user_directory/payment_orders/webhook.rs) |
| 迁入库 / 充值返利来源核对 | 检查源期限 45 天、封顶 7.50、推广资料和流水计数，重复建库核对记录一致；缺记录或来源不符时查单保持 PAID 且无充值流水，来源匹配后应完成、产生两条充值流水及 1.50 返利 | 0376 Rust 格式、全目标全特性严格 Clippy 和迁移演练脚本语法检查通过，HTTP 契约已编译 | 功能未测，无复测记录。Docker 待验只读源建库、0165 升级、重复导入、恢复及真实页面查单 | [迁移演练](../scripts/legacy_candidate_fixture.py) · [查单契约](../tests/auth_http/payment_config.rs) |
| 管理设置 / 充值返利策略 | 设置全局 35%、累计封顶 1.25，专属 12.5% 的订单到账 12 时应发 1.25；冲回 0.50 后下一单仅发 0.50。将邀请资料调至有效期外并移除封顶后，新单应无返利且本金正常入账。另验管理员回读固定收款人、168 小时、3650 天上限 | 0375 Rust 格式及全目标全特性严格 Clippy 通过，更新的 HTTP 契约已编译 | 功能未测，无复测记录。Docker 待验并发、实际到期边界、迁入设置与旧库对账 | [HTTP 契约](../tests/auth_http/payment_config.rs) |
| 会员支付 / 充值邀请人返利 | 本金 10、赠送 2、专属比例 12.5%，两次并发查单应返回返利 1.5，且仅产生一笔 168 小时冻结流水 | 0374 HTTP 契约已编译。首次严格 Clippy 指出查询元组复杂，改用带字段名的查询结构后，格式和全目标全特性严格 Clippy 均通过 | 功能未测，无功能复测记录。Docker 待核对推广明细、解冻、事务回滚和历史库恢复 | [HTTP 契约](../tests/auth_http/payment_config.rs) · [计算与入账](../src/affiliates/rebate.rs) |
| 会员支付 / 已收款充值入账 | 初始本金 1，本金充值 10、赠送 2、渠道实付 10.25。模拟第二笔流水失败应回滚；两次并发查单应只产生两条流水，最终本金 11、赠送 2、累计充值 13，订单已完成 | 0373 Rust 格式及全目标全特性严格 Clippy 通过，回滚和并发 HTTP 契约已编译 | 功能未测，无复测记录。Docker 待验断电重启、流水分页、赠送余额可用性、邀请返利与 0164 升级恢复 | [契约](../tests/auth_http/payment_config.rs) · [入账实现](../src/user_directory/payment_orders/fulfillment.rs) |
| 会员支付 / 主动查单与 Stripe 收款确认 | 未登录返回 401，非所有者返回 403，所有者可读回已完成订单。待验 Stripe 超时、付款金额核对、过期五分钟边界、并发会员与签名查询只产生一条付款审计 | 0372 HTTP 权限契约已编译。首次严格 Clippy 指出过期判断可简化，修正后格式及全目标全特性严格 Clippy 通过；UI 范围检查 98 个视图、247 个组件，缺失或空文件为 0 | 功能未测，无功能复测记录。Docker 待验 PAID 状态、余额和审计；到账须在后续履约功能完成后单独验证 | [HTTP 契约](../tests/auth_http/payment_config.rs) · [主动查询](../src/user_directory/payment_orders/reconcile.rs) |
| 支付结果页 / 旧版商户单号查单 | 匿名读取部分退款订单应只返回公开状态和时间；非法单号返回 400，未知单号返回 404，同 IP 第 21 次查询返回 429 | 0371 Rust 格式及全目标全特性严格 Clippy 通过，HTTP 契约已编译；UI 范围检查 98 个视图、247 个组件，缺失或空文件为 0 | 功能未测，无复测记录。Docker 待验不同 IP、窗口过期、可信代理、重复商户单号和索引升级 | [查询契约](../tests/auth_http/payment_config.rs) |
| 支付结果页 / 签名恢复 | 验证旧密钥令牌、新密钥签发、到期边界与未配置时不签发；Docker 核对原页面匿名查单、字段范围、订单身份不符、重启和 Go 旧令牌 | 0370 Rust 格式检查、全目标全特性严格 Clippy、Compose 配置检查通过，轮换与过期契约已编译。UI 范围检查 98 个视图、247 个组件，缺失或空文件为 0 | 功能未测，无复测记录。主动查单和到账另列验收 | [令牌契约](../src/payment_resume.rs) · [恢复入口](../src/user_directory/payment_orders/resume.rs) |
| 会员支付 / Stripe 返回地址 | 原下单入口提交相对地址应返回 400 及 INVALID_RETURN_URL，并保留一笔失败订单；原页面绝对地址按请求或 Referer 主机和端口校验，清除查询参数和片段 | 0369 Rust 格式及全目标全特性严格 Clippy 通过，HTTP 与地址契约已编译 | 功能未测，无复测记录。Docker 待验独立前端域名、会员订单历史、零外部请求与钱包余额 | [下单契约](../tests/auth_http/payment_config.rs) · [地址契约](../src/user_directory/payment_orders/return_url.rs) |
| 会员支付 / 本地 Stripe 建单 | 核对分单位金额、商户订单号幂等键、子支付方式及微信网页选项；后续以模拟渠道覆盖成功、拒绝、超时与重启 | 0368 格式检查和全目标全特性严格 Clippy 通过，请求契约已编译；未调用真实渠道 | 功能未测，无复测记录。Docker 待验原页面建单、交易号与审计原子保存、超时保留待支付、回执不泄露和账务核对 | [渠道实现与请求契约](../src/user_directory/payment_orders/stripe.rs) |
| 功能管理 / 支付启用与可见性 | 普通用户写入应返回 403，关闭时请求公开应返回 400；管理员可分别启用和公开，关闭后会员直达返回 404。修改迁入开关应保留原快照，来源异常时应拒绝读取支付配置 | 0367 格式及全目标全特性严格 Clippy 通过，HTTP 契约已编译。UI 范围检查 98 个视图、247 个组件，缺失或空文件为 0 | 功能未测，无复测记录。Docker 待核对页面操作、重启保留、来源异常、0162 升级及恢复 | [契约](../tests/auth_http/payment_config.rs) |
| 管理支付 / 本地 Stripe 启停与结账 | 用合成配置创建启用实例，验证缺失密钥与非法币种更新失败、原配置仍有效；停用、重新启用、删除后核对结账公钥与渠道限额 | 0366 格式检查与全目标全特性严格 Clippy 通过，HTTP 契约已编译。UI 范围检查覆盖 98 个视图、247 个组件，缺失或空文件为 0 | 功能未测，无复测记录。Docker 待验普通会员及管理角色、迁入与本地多实例选择、0161 升级和恢复 | [HTTP 契约](../tests/auth_http/payment_config.rs) |
| 管理支付 / 编辑本地停用渠道 | 更名和更改币种时留空密钥，核对创建时间、列表脱敏及关闭退款的级联效果；存在三笔在途订单时，修改币种应返回 409 和计数 3，改名和排序可以成功 | 阶段 0365，Rust 格式和全目标全特性严格 Clippy 通过，更新的 HTTP 契约及密钥合并用例已编译。UI 范围检查 98 个视图、247 个组件，缺失或空文件为 0 | 功能未测，无复测记录。Docker 待验表单重开、移除支付方式、显式停用、并发编辑及旧密文恢复 | [HTTP 契约](../tests/auth_http/payment_config.rs) |
| 管理支付 / 删除渠道 | 同一实例有 PENDING、PAID、RECHARGING 各一笔，删除应返回 409 和计数 3。只剩 COMPLETED 后允许删除，管理员仍可读回历史实例 ID。删除本地渠道后，管理列表及会员退款资格均移除该实例 | 阶段 0364，Rust 格式和全目标全特性严格 Clippy 通过，新增 HTTP 契约已编译。UI 范围检查 98 个视图、247 个组件，缺失或空文件为 0 | 功能未测，无复测记录。Docker 待验并发下单与删除、迁入渠道、Stripe 可发布键、0160 升级及备份恢复 | [HTTP 契约](../tests/auth_http/payment_config.rs) |
| 管理支付 / 创建停用渠道 | 创建启用退款的停用 Stripe 实例，核对 201 回执、列表、会员退款资格与 SQLite 密文。混合大小写的敏感键应从创建响应和列表中移除 | 阶段 0363，Rust 格式与全目标全特性严格 Clippy 通过，新 HTTP 契约已编译。UI 范围检查 98 个视图、247 个组件，缺失或空文件为 0 | 功能未测，无复测记录。Docker 待验自定义方式、权限、密钥和恢复副本、空库与 0159 升级 | [HTTP 契约](../tests/auth_http/payment_config.rs) |
| 管理支付 / 渠道实例列表 | 核对未登录 401、普通用户 403、原生空库空列表、旧候选缺目录 503。迁移包含启用及禁用 Stripe，按排序展示，保留可发布键并省略敏感键 | 阶段 0362，Rust 格式、全目标全特性严格 Clippy 及迁移演练脚本语法检查通过。UI 范围检查 98 个视图、247 个组件，缺失或空文件为 0 | 功能未测，无复测记录。Docker 验证权限、字段脱敏、空库和 0158 升级、密钥与恢复副本 | [HTTP 契约](../tests/auth_http/payment_config.rs) · [迁移演练](../scripts/legacy_payment_config_fixture.py) |
| 会员支付 / 未知提供商建单失败 | 建单前币种或实例预检失败时订单数为零。选中未知提供商后返回 503 和实例 ID，本人列表可读回一笔 FAILED 充值单，本金、实付和预期积分符合定价，支付时间为空 | 阶段 0361，Rust 格式、全目标全特性严格 Clippy 通过，更新的 HTTP 契约已编译。UI 范围检查 98 个视图、247 个组件，缺失或空文件为 0 | 功能未测，无复测记录。Docker 待核对管理员详情、恢复副本、余额与流水，以及真实渠道成功、失败和中断恢复 | [HTTP 契约](../tests/auth_http/payment_config.rs) |
| 管理支付 / 钱包订单来源 | 提交含 Host、Referer、连接地址和未受信转发头的购买请求。管理员详情应回显实际连接地址、主机含端口和来源页面，会员详情及创建回执应省略三个字段 | 阶段 0360，Rust 格式与全目标全特性严格 Clippy 通过，更新的 HTTP 契约已编译。UI 范围检查 98 个视图、247 个组件，缺失或空文件为 0 | 功能未测，无复测。Docker 中需分别核对直连、可信代理转发、缺失 Referer 以及两种角色的订单读回 | [HTTP 契约](../tests/auth_http/payment_config.rs) |
| 会员支付 / 充值渠道调度 | 两个 Stripe 实例按分核对单笔下限和当日剩余额度，选择可容纳订单的实例；均可用时验证轮询，全部超限时验证回到原候选集并选择当日金额最少者 | 阶段 0359，Rust 格式、全目标全特性严格 Clippy 通过，新增策略契约已编译。UI 范围检查 98 个视图、247 个组件，缺失或空文件为 0 | 功能未测，无复测记录。Docker 待核对时区跨日、旧别名、已取消与已付款订单、渠道付款和高订单量延迟 | [调度契约](../src/user_directory/payment_orders/dispatch.rs) |
| 会员支付 / 渠道实例迁移 | 首次构建和重复构建候选库，按固定上游启用实例逐行核对 UUID、排序、支付模式和提供商，覆盖两个排序不同的 Stripe 实例及禁用实例 | 阶段 0358，Rust 格式、全目标全特性严格 Clippy 及两份 Python 演练脚本语法检查通过。UI 范围检查 98 个视图、247 个组件，缺失或空文件为 0 | 功能未测，无复测记录。完整重构后在本地 Docker 执行迁移演练，另验旧快照展示、实例调度及恢复副本 | [演练脚本](../scripts/legacy_payment_config_fixture.py) |
| 会员支付 / 充值定价 | 本金 199.99 元、费率 2.51%、最高适用赠送档 12.34% 时，手续费应为 5.02 元，应付 205.01 元，赠送 24.678766 积分，合计 224.668766 积分。另验零赠送档、小额手续费和钱包存储上限 | 阶段 0357，Rust 格式及全目标全特性严格 Clippy 通过，定价契约已编译。UI 范围检查 98 个视图、247 个组件，缺失或空文件为 0 | 功能未测，无复测记录。完整重构后在 Docker 核对渠道请求金额、订单快照及实际钱包到账 | [定价契约](../src/user_directory/payment_orders/pricing.rs) |
| 会员支付 / 充值方式和币种 | card 别名匹配不到 Stripe 实例时返回 503，link 别名对应 USD 时返回 400，Stripe 混合 USD/CNY 时返回 503。核对各自的 reason、metadata 和零新增订单 | 阶段 0356，格式检查通过。严格 Clippy 首次因新增枚举名称失败，修正后全目标全特性复查通过，新增 HTTP 契约已编译。UI 范围检查 98 个视图、247 个组件，缺失或空文件为 0 | 功能未测，无功能复测记录。Docker 验证别名、混合币种、来源切换、配置缺失及人民币渠道下单 | [HTTP 契约](../tests/auth_http/payment_config.rs) |
| 会员支付 / 余额充值限额 | 迁移样本有一笔待支付充值，提交先触发笔数上限。取消后，当日已退款本金 0.10 元仍占额度。在限额 1.30 元时申请 1.21 元应返回剩余 1.20 元，申请 1.20 元应进入渠道环节。另含前日、订阅及其他用户样本 | 阶段 0355，Rust 格式和全目标全特性严格 Clippy 通过，HTTP 契约已编译。UI 范围检查 98 个视图、247 个组件，缺失或空文件为 0 | 功能未测，无复测。Docker 验证 UTC 午夜边界、迁移副本及历史大户下单延迟，渠道接入后验证额度内实际成交 | [HTTP 契约](../tests/auth_http/payment_config.rs) |
| 会员支付 / 钱包购买订阅 | 注入核销失败并检查回滚，两次并发争用最后一份库存只成交一笔，再次购买排队，第三笔返回 409。读回会员详情、管理员两条审计并核对最终余额 | 阶段 0354 的 HTTP 契约已编译。Rust 格式和全目标全特性严格 Clippy 通过。UI 范围检查覆盖 98 个视图、247 个组件，缺失或空文件为 0 | 功能未测，尚无复测结果。完整重构后在本地 Docker 执行上述契约，并核对取消频率、断电恢复、通知及前端回显 | [HTTP 契约](../tests/auth_http/payment_config.rs) |
| 会员支付 / 订阅订单权益分配 | 两笔同平台钱包订单依次履约，首笔立即生效并发两张卡，第二笔排队且发卡推迟至激活。每单重复履约后仍只有一条分配审计 | Rust 格式和全目标全特性严格 Clippy 通过，新事务契约已编译。UI 范围检查 98 个视图、247 个组件，缺失或空文件为 0 | 阶段 0353，功能未测，无复测。Docker 待核对重复履约、激活后发卡、原卡片有效期、失败回滚和恢复副本；下单及订单完成状态仍待接入 | [事务契约](../tests/wallet_debit.rs) |
| 会员支付 / 积分核销及失败释放 | 分别核对充值与赠送冻结额、批次消耗与恢复、库存扣减与释放，以及同类重放、相反操作冲突和流水插入失败的回滚 | Rust 格式、全目标全特性严格 Clippy 通过，新增事务契约已编译。UI 范围检查 98 个视图、247 个组件，缺失或空文件为 0 | 阶段 0352，功能未测，无复测。Docker 需从实际下单入口验证履约、失败、并发重试、空库与 0157 升级及恢复后的账目 | [事务契约](../tests/wallet_debit.rs) |
| 会员支付 / 冻结积分及预留库存 | 两个订单争用最后一件库存，仅一单成功；三个赠送批次加充值余额共同冻结，模拟余额更新失败须整段回滚；同订单重放只保留一笔，改交易号拒绝 | Rust 格式和全目标全特性严格 Clippy 通过，事务契约已编译。UI 范围核对 98 个视图、247 个组件，缺失或空文件为 0 | 阶段 0351，功能未测，无复测。Docker 须通过实际下单入口检验上述场景、冻结流水及进程中断后的对账。订单写入和履约仍待接入 | [事务契约](../tests/wallet_debit.rs) |
| 会员支付 / 下单请求校验 | 未登录、金额别名冲突、非法订单类型、超出两位小数、范围 metadata、缺少支付方式、订阅外部支付及缺失套餐逐项核对；拒绝请求后核对订单数量 | Rust 格式、全目标全特性严格 Clippy 通过，新增契约已编译。UI 范围检查 98 个视图、247 个组件，缺失或空文件为 0 | 阶段 0350，功能未测，无复测。Docker 另核对权限和开关、余额不足、售罄、冻结与落库并发、重启和恢复副本；有效订单提交尚未实现 | [HTTP 契约](../tests/auth_http/payment_config.rs) |
| 会员支付 / 结账页首次加载 | 核对本人钱包、跨用户查询参数、渠道快照缺失、可售套餐功能说明数组、独立限额与聚合限额一致、订阅关闭和支付宝跳转 | Rust 格式、全目标全特性严格 Clippy、演练脚本语法检查通过。UI 范围核对 98 个视图、247 个组件，缺失或空文件为 0 | 阶段 0349，功能未测，无复测。Docker 验证上述场景、官方与易支付来源切换、透支钱包、原页面桌面与移动端首次加载及恢复副本 | [HTTP 契约](../tests/auth_http/payment_config.rs) · [候选库演练](../scripts/legacy_payment_config_fixture.py) |
| 会员支付 / 渠道限额 | 两条 Stripe 实例合并为单方式，单笔范围为 1 至 100，每日限额 200；无限额支付宝实例使全局范围上下限为零 | Rust 格式、全目标全特性严格 Clippy、合成演练脚本语法检查通过。UI 范围核对 98 个视图、247 个组件，缺失或空文件为 0 | 阶段 0348，功能未测，无复测。Docker 需核对上述样本、混合币种、来源优先级、自定义方式、无权限访问、旧候选升级及恢复副本 | [合成演练](../scripts/legacy_payment_config_fixture.py) · [限额实现](../src/payment_config/limits.rs) |
| 会员支付 / 配置和在售套餐 | 未登录返回 401；普通会员可读取已开放的支付配置；关闭订阅返回空套餐列表，隐藏支付入口返回 404。开启订阅后检查下架过滤、售罄与无限库存、分组译名、峰时倍率、额度空值及会员字段范围 | Rust 格式和全目标全特性严格 Clippy 通过，新增契约已编译。UI 范围核对 98 个视图、247 个组件，缺失或空文件为 0 | 阶段 0347，功能未测，无复测记录。Docker 验证上述场景，以及后台模式、管理员访问、跨恢复副本和原页面读取 | [HTTP 契约](../tests/auth_http/payment_config.rs) |
| 支付管理 / 维护套餐 | 核对创建 201、价格舍入、仅上下架、原价 null、库存切换、冻结下限、进行中订单阻止删除，以及订单取消后降低库存、删除商品和原库存读回 | 首轮 Clippy 发现请求类型可见范围不足。修正后 Rust 格式、全目标全特性严格 Clippy 通过，契约已编译。UI 范围检查 98 个视图、247 个组件，缺失或空文件为 0 | 阶段 0346，功能未测，无功能复测。Docker 按原页面和密钥角色核对创建、编辑及删除，检查并发取消、空库、0154 升级与恢复副本 | [HTTP 契约](../tests/auth_http/payment_orders.rs) · [迁移](../migrations/0155_managed_payment_plans.sql) |
| 支付管理 / 套餐列表与资料迁移 | 对照原库核对 17 项资料、金额精度、有限与无限库存、上下架、排序及密钥权限。模拟详情写入失败，预期整段回滚且可重跑 | Rust 格式、全目标全特性严格 Clippy、合成演练脚本语法检查通过。UI 范围核对 98 个视图和 247 个组件，缺失或空文件为 0 | 阶段 0345，功能未测。Docker 核对空库、0153 升级、候选库及恢复副本，并从原页面验证上述场景。当前无功能复测记录 | [HTTP 契约](../tests/auth_http/payment_orders.rs) · [库存事务契约](../src/bin/easyapi-users/stock_inventory.rs) · [对账脚本](../scripts/legacy_stock_fixture.py) |
| 订阅管理 / 密钥单项及批量分配 | 核对仅写和兼具读取权限的密钥在立即生效、同平台排队与批量部分失败时的返回字段、状态、计数及分配人，检查分配权限不能撤销订阅 | Rust 格式、全目标全特性严格 Clippy 通过，新增 HTTP 契约已编译。UI 范围检查 98 个视图、247 个组件，缺失或空文件为 0 | 阶段 0344，功能未测。Docker 验证上述场景、批次执行中密钥撤销、全权限回执和恢复后的订阅及队列对账 | [HTTP 契约](../tests/auth_http/admin_assign.rs) |
| 订阅管理 / 切换后重放旧密钥续期 | 迁移样本含成功、处理中、旧策略及过期记录。预期纳入 3 条，可重放 1 条；HTTP 核对成功重放、改天数 409、不可验证 503 和到期时间保持原值 | 首次编译定位到暂存读取需要可变借用。修正签名及读写顺序后，Rust 格式、全目标全特性严格 Clippy 和两份 Python 演练脚本语法检查通过 | 阶段 0343，功能未测。Docker 核对源库实际写入后跨服务重试、候选清单、0152 升级、空库、策略切换及恢复副本 | [HTTP 契约](../tests/auth_http/subscription_lifecycle.rs) · [候选库演练](../scripts/legacy_candidate_fixture.py) |
| 订阅管理 / 管理密钥调整有效期 | 同密钥并发重试仅延长一次、同键改天数返回 409，另一密钥可独立缩短；字段投影、策略变更及撤销后重试分别核对 | Rust 格式与全目标全特性严格 Clippy 通过，HTTP 契约已编译。UI 范围核对 98 个视图、247 个组件，缺失或空文件为 0 | 阶段 0342，功能未测。Docker 核对上述场景、跨夏令时、进程中断、待激活时间同步及切换前后的回执对账；旧密钥回执迁入仍待实现 | [HTTP 契约](../tests/auth_http/subscription_lifecycle.rs) |
| 订阅管理 / 密钥撤销、恢复与重置 | 两种撤销入口、恢复和重置分别核对授权；仅写密钥回执应只有订阅 ID，拥有读取权限时可见用量；撤销密钥后重试应返回 401，事件操作人应为密钥所属管理员 | Rust 格式及全目标全特性严格 Clippy 通过，HTTP 契约已编译。UI 范围核对 98 个视图、247 个组件，缺失或空文件为 0 | 阶段 0341，功能未测。Docker 核对上述场景、并发恢复冲突、单项重置、重启恢复后队列及重置卡对账 | [HTTP 契约](../tests/auth_http/subscription_lifecycle.rs) |
| 订阅管理 / 受限密钥读取 | 对照管理员会话核对四种订阅记录响应的字段、分页和撤销时间，检查进度 ID 与分组名、待激活列表和撤销操作权限 | Rust 格式、全目标全特性严格 Clippy 通过。源码核对时修正进度字段断言为 id，契约已重新编译。UI 范围核对 98 个视图、247 个组件，缺失或空文件为 0 | 阶段 0340，功能未测。Docker 验证上述场景、密钥撤销、恢复后窗口与分页读回 | [HTTP 契约](../tests/auth_http/admin_subscription_list.rs) |
| 用量报表 / 管理密钥读取 | 非空结算记录核对明细费用、关联 ID、空值、全站统计及越权接口；单用户用量核对默认周期、空周期、显式周期及无效 ID | 初次编译发现新增契约缺少类型导入，修正后全目标全特性严格 Clippy 通过。格式检查通过，源码比对受限字段名 60 个全部匹配。UI 范围核对 98 个视图、247 个组件，缺失或空文件为 0 | 阶段 0339，功能未测。Docker 验证上述场景、受限与全权限差异、密钥撤销、旧归档与恢复后读回 | [HTTP 契约](../tests/auth_http/admin_usage.rs) |
| 用户管理 / 受限密钥读取资料 | 核对列表与详情的 11 个基础字段、余额及分组附加字段、冻结额度差异、RPM 和属性读取，验证缺少资料权限时拒绝访问及只读密钥无法修改属性 | Rust 格式及全目标全特性严格 Clippy 通过，新增 HTTP 契约已编译。UI 范围核对 98 个视图、247 个组件，缺失或空文件为 0 | 阶段 0338，功能未测。Docker 核对上述场景、删除用户详情、倍率空值、权限撤销及恢复后的数据 | [HTTP 契约](../tests/auth_http/admin_user_keys.rs) |
| 用户管理 / 管理密钥余额调整与流水 | 验证读写权限隔离、首次和重试只返回用户 ID、不同密钥和策略各自记账、撤销后拒绝，并对照管理员会话核对分页流水 | 格式和全目标全特性严格 Clippy 通过，新增 HTTP 契约已编译。UI 范围核对 98 个视图、247 个组件，缺失或空文件为 0 | 阶段 0337，功能未测。Docker 验证上述契约，以及并发重试、进程中断与恢复后的回执和金额对账 | [余额契约](../tests/auth_http/balance_write.rs) |
| 用户管理 / 管理密钥读写平台额度 | 核对独立的额度读写权限和普通用户资料读取权限。写密钥保存后重置日窗口，读密钥读回应与管理员会话一致，周用量保留，撤销的写密钥应返回 401 | Rust 格式、全目标全特性严格 Clippy 通过，新增 HTTP 契约已编译。UI 范围核对 98 个视图、247 个组件，缺失或空文件为 0 | 阶段 0336，功能未测。Docker 核对上述契约、并发撤销和保存、旧库归档和恢复后的三个窗口 | [HTTP 契约](../tests/auth_http/admin_user_keys.rs) |
| 代理管理 / 受限管理密钥候选 | 核对七个公开字段、按主机和端口搜索、过期活跃代理分页可见且抽样排除、停用代理 ID 回显、去重顺序、无效参数及备份权限 | 首次编译发现现有 chrono 特性未提供当前时间函数，改用系统时间后格式和全目标全特性严格 Clippy 通过，HTTP 契约已编译。UI 范围核对 98 个视图、247 个组件，缺失或空文件为 0 | 阶段 0335，功能未测。Docker 验证上述场景、超 50 项候选池、分页响应头、全权限密钥、撤销和恢复后读回 | [HTTP 契约](../tests/auth_http/proxies.rs) |
| 公告管理 / 管理密钥 | 逐项比对管理员会话与只读密钥的列表、详情和阅读记录，验证写入与删除独立授权、操作者归属、撤销后拒绝及删除后 404 | 格式、全目标全特性严格 Clippy 通过，HTTP 契约已编译。UI 范围检查核对 98 个视图、247 个组件，缺失或空文件为 0 | 阶段 0334，功能未测。Docker 验证上述契约、写入时并发撤销、合规确认和恢复后的回执 | [HTTP 契约](../tests/auth_http/announcements.rs) |
| 分组管理 / 管理密钥读取倍率与复合路由 | 对照管理员会话和全局分组读取密钥的非空查询结果，核对模型读取权限拒绝、只读密钥无法删除倍率或新增路由 | Rust 格式及全目标全特性严格 Clippy 通过，权限契约已编译。UI 范围检查 98 个视图、247 个组件，缺失或空文件为 0 | 阶段 0333，功能未测。Docker 验证撤销、只读权限边界、归档清单不完整及恢复后读回 | [HTTP 契约](../tests/auth_http/group_candidates.rs) |
| 分组管理 / 受限密钥保存模型配置 | 对照四字段响应，核对模型顺序、去重、额外费率字段、空白或超长 ID、越界分组及调度事件失败回滚 | Rust 格式及全目标全特性严格 Clippy 通过，HTTP 契约已编译。UI 范围检查 98 个视图、247 个组件，缺失或空文件为 0 | 阶段 0332，功能未测。Docker 核对 64 KiB 请求和 1024 项边界、撤销密钥、并发编辑、实际模型展示及恢复后读回 | [HTTP 契约](../tests/auth_http/group_candidates.rs) |
| 分组管理 / 受限密钥读取列表 | 验证按授权范围分页、名称搜索、逐行模型字段隔离、基础行 status 空串及包含停用时的平台过滤 | 格式与全目标全特性严格 Clippy 通过，HTTP 契约已编译。UI 范围检查 98 个视图、247 个组件，缺失或空文件为 0 | 阶段 0331，功能未测。Docker 验证列表与详情差异、权限撤销及恢复后对账 | [分组契约](../tests/auth_http/group_candidates.rs) |
| 分组管理 / 密钥读取详情 | 核对基础与模型视图的确切字段、重叠权限优先级、另一分组的规则、全局读取字段和越界 404 | 首次编译发现全局权限列表所有权错误，改用借用后格式与全目标全特性严格 Clippy 通过，HTTP 契约已编译。UI 范围检查 98 个视图、247 个组件，缺失或空文件为 0 | 阶段 0330，功能未测。Docker 验证权限修改与撤销、全权限返回、恢复副本的字段和审计 | [HTTP 契约](../tests/auth_http/group_candidates.rs) |
| 分组管理 / 已有分组候选模型授权 | 指定分组和平台、所有分组、全局分组读取、仅默认目录、跨规则不匹配及跨平台覆盖；分别核对 200、403、404 和 400 | Rust 格式及全目标全特性严格 Clippy 通过，权限契约已编译。UI 范围检查 98 个视图、247 个组件，缺失或空文件为 0 | 阶段 0329，功能未测。Docker 验证撤销密钥、范围外分组、绑定账号的候选模型和审计记录 | [HTTP 契约](../tests/auth_http/group_candidates.rs) |
| 模型管理 / 默认模型及映射 | 核对 43 条别名、具有默认模型读取权限的密钥访问两个全局目录、普通用户拒绝以及具体账号和分组访问隔离 | 固定上游常量提取 43 条。Rust 格式及全目标全特性严格 Clippy 通过，HTTP 权限契约已编译。UI 范围检查 98 个视图、247 个组件，缺失或空文件为 0 | 阶段 0328，功能未测。Docker 验证完整映射、撤销后访问、审计和迁入账号的自定义映射 | [权限契约](../tests/auth_http/scoped_keys.rs) |
| 账号管理 / 历史统计弹窗 | 对照旧库核对每日历史、三种金额、四类 token、今日和峰值、模型与端点排行；另测空窗口、并列峰值、缺失耗时、跨时区和 90 天边界 | Rust 格式及全目标全特性严格 Clippy 通过，已编译迁入账号的历史统计契约。UI 范围检查 98 个视图、247 个组件，缺失或空文件为 0 | 阶段 0327，功能未测。Docker 核对原页面加载、趋势图、排行榜和恢复后的金额 | [HTTP 契约](../tests/auth_http/admin_usage.rs) |
| 账号管理 / 今日统计 | 原生和迁入账号逐项比对五项统计，核对单项与批量一致、去重、无用量、归档完整性、缓存权限、弱 ETag 与跨日刷新 | 格式和全目标全特性严格 Clippy 通过。迁入 ID、四类 token、独立金额、条件请求及权限契约已编译。UI 范围检查 98 个视图、247 个组件，缺失或空文件为 0 | 阶段 0326，功能未测。Docker 验证金额、时区边界、缓存到期及恢复后对账 | [HTTP 契约](../tests/auth_http/admin_usage.rs) |
| 账号管理 / Grok 编辑表单与套餐显示 | 按原顺序保存完整表单和媒体资格，核对缓存开关显式关闭、再次开启、观测摘要回传及旧别名读回 | 格式及全目标全特性严格 Clippy 通过，完整表单 HTTP 契约已编译。UI 范围检查 98 个视图、247 个组件，缺失或空文件为 0 | 阶段 0325，功能未测。Docker 核对实际页面、旧值及异常类型、并发探测后的快照、刷新和重启；实际缓存路由另测 | [HTTP 契约](../tests/auth_http/grok_media.rs) |
| 账号管理 / Grok OAuth 媒体资格 | 管理员保存账号资料后切换三种模式；再次编辑应保留覆盖，显式 null 恢复自动。核对普通用户拒绝访问、账单 403、非法输入回滚、旧格式导入及重启读回 | Rust 格式和全目标全特性严格 Clippy 通过，HTTP 契约已编译。UI 范围检查共 98 个视图、247 个组件，缺失或空文件为 0 | 阶段 0324，功能未测。全量重构后在本地 Docker 执行并记录实际结果、失败项和复测；实际媒体转发单列验收 | [HTTP 契约](../tests/auth_http/grok_media.rs) |
| 个人资料 / 低余额邮件投递 | 并发领取、领取后退订、v2 偏好优先、旧键已发、旧字符串邮箱未验证与接受后回写；Docker 核对原模板、回退模板、收信、拒收重试和点击退订 | Rust 格式及全目标全特性严格 Clippy 通过，领取和状态复核契约已编译 | 阶段 0323，功能未测。需在本地 Docker 核对 SMTP 实际接受、重启、0151 升级及恢复副本 | [投递契约](../src/wallet/low_notice/delivery/tests.rs) |
| 个人资料 / 钱包低余额提醒触发 | 验证严格跌破、正好等于阈值、已低于阈值、百分比半个最小单位、无充值时回落为固定值。付费 WS 结算失败时提醒随事务回滚，两次重启后余额应为 0.999745，只有一条有效邮箱提醒 | Rust 格式、全目标全特性严格 Clippy、Python 恢复脚本语法检查通过，阈值契约已编译 | 阶段 0322，功能未测。Docker 验证开关、旧邮箱和阈值、并发、跨日、账务回滚和恢复；实际 SMTP 投递及退订单独验收 | [阈值契约](../src/wallet/low_notice/tests.rs) · [恢复演练](../scripts/smoke-realtime.py) |
| 个人资料 / 额外通知邮箱发码与验证 | 核对鉴权、非法地址、SMTP 未配置时连续重试、无验证码拒绝；合成 SMTP 收信后检查冷却，验证旧邮箱时保留停用状态和原大小写，再次提交应拒绝 | 首次编译发现新增错误类型的所有权问题，修正后 Rust 格式及全目标全特性严格 Clippy 通过。UI 范围覆盖 98 个视图、247 个组件，缺失或空文件为 0 | 阶段 0321，功能未测。Docker 验证原页流程、三地址上限、并发发送与验证、尝试耗尽、过期和重启恢复 | [HTTP 契约](../tests/auth_http.rs) · [SMTP 收信契约](../tests/auth_http/registration_settings.rs) |
| 系统设置 / 邮件模板编辑器 | 普通用户访问受限；管理员读取 26 条模板、编辑中文覆盖并预览，非法占位符应被拒绝，英文模板保留原值，恢复后读回官方内容 | Rust 格式与全目标全特性严格 Clippy 通过，HTTP 契约已编译；目录静态核对 13 类事件及双语条目，UI 范围核对 98 个视图和 247 个组件，缺失或空文件为 0 | 阶段 0320，功能未测。Docker 核对原页操作、草稿预览、重启读回、迁入覆盖和对应邮件收信，记录失败与复测 | [HTTP 契约](../tests/auth_http.rs) |
| 订阅 / 提醒投递与退订链接 | 领取后再次扫描应跳过同一任务，领取后退订应禁止投递；成功写回后核对历史键与队列。Docker 用本地 SMTP 核对模板、语言、基址优先级、退订、重启与失败重试 | Rust 格式与全目标全特性严格 Clippy 通过，领取及复核契约已编译；UI 范围核对 98 个视图、247 个组件，缺失或空文件为 0 | 阶段 0319，功能未测。Docker 实际收信、点击新签名链接、0148 升级及恢复副本均待执行 | [投递契约](../src/subscriptions/expiry/reminders/delivery/tests.rs) |
| 邮件 / 旧签名链接退订 | 候选库加密迁入旧签名密钥，在恢复后的公开入口验证旧令牌、过期、错误签名、不可退订事件和重复点击；核对 HTML 转义与数据库偏好 | 首次编译发现当前 chrono 未开启系统时钟特性，改用项目已有的 SystemTime 取时方式。格式及全目标全特性严格 Clippy 通过，Python 脚本语法检查通过，UI 范围覆盖 98 个视图、247 个组件，缺失或空文件为 0 | 阶段 0318，功能未测。Docker 核对旧链接、恢复副本及退订后的发信抑制，记录失败和复测结果 | [HTTP 契约](../src/settings/unsubscribe/tests.rs) · [候选库演练](../scripts/legacy_candidate_fixture.py) |
| 订阅 / 迁入历史退订及投递状态 | 迁移新旧两种键与空值；旧偏好为退订而 v2 为空时应允许入队；任一版本的投递键存在就应跳过 | 首次严格 Clippy 发现 SQLx JSON 参数被推断为 PostgreSQL 类型，已改为显式序列化并绑定 SQLite 文本；复查全目标全特性严格 Clippy、格式及 Python 语法检查均通过 | 阶段 0317，功能未测。Docker 核对候选库与恢复副本、200 条分页边界、重复运行、冲突回滚与实际投递前复核 | [固定键契约](../src/subscriptions/expiry/reminders/tests.rs) · [迁入演练](../scripts/legacy_candidate_fixture.py) |
| 订阅 / 到期提醒扫描 | 验证 7、3、1 天窗口两侧的微秒边界，关闭开关及缺少 SMTP 时跳过；并发扫描和重启后去重；邮箱、用户、分组或订阅状态变动后清除失效的待发记录，保留已发记录 | Rust 格式检查及全目标全特性严格 Clippy 通过，扫描契约已编译 | 阶段 0316，功能未测。Docker 核对定时触发、0145 升级、设置页启停与恢复副本。收信与退订独立验收 | [扫描契约](../src/subscriptions/expiry/reminders/tests.rs) |
| 系统设置 / 订阅到期提醒开关 | 管理员关闭再开启；部分更新与 null 保持原值；普通用户修改被拒，公共接口不含该字段；迁入旧库缺失值和带空白、混合大小写的关闭值 | Rust 格式与全目标全特性严格 Clippy 通过，候选库演练脚本通过 Python 语法检查。UI 范围检查覆盖 98 个视图、247 个组件，缺失或空文件为 0 | 阶段 0315，功能未测。Docker 核对原页读写、升级与恢复副本。实际 7、3、1 天提醒、去重与退订单独验收 | [HTTP 契约](../tests/auth_http.rs) · [迁移演练](../scripts/legacy_candidate_fixture.py) |
| 系统设置 / 旧库账号限额通知 | 预检拒绝损坏和混合格式；旧字符串列表导入后保留重复且未验证，对象列表保留验证和停用状态；相同配置重跑成功，不同配置冲突时两个字段一起保留 | Rust 格式、全目标全特性严格 Clippy 及 Python 语法检查通过。解析及冲突契约已编译 | 阶段 0314，功能未测。Docker 分别核对预检、候选库、恢复副本、公共与管理员接口、原设置页，并记录失败项和复测结果 | [迁移契约](../src/bin/easyapi-users/quota_notices.rs) · [候选库演练](../scripts/legacy_candidate_fixture.py) |
| 账号管理 / 配额告警投递 | 并发领取两个不同任务，首次 SMTP 拒收后保留待发状态，重启重试后回写成功，旧领取者不能覆盖结果。核对中英文、转义、自定义模板及金额 | Rust 格式检查及全目标全特性严格 Clippy 通过，两个契约已编译 | 阶段 0313，功能未测。Docker 执行本地 SMTP 契约，并从原页面配置到跨阈值入队、实际收信、升级后处理积压逐项记录结果和复测 | [投递契约](../src/settings/smtp/quota/tests.rs) |
| 账号管理 / 配额告警触发 | 检查恰达阈值、已越过阈值、无效阈值和半个最小单位的百分比边界；结算故障恢复两次后，已验证且启用的邮箱应仅有每日、总额度两条通知 | 首次编译发现通知入队与账号加密写回的借用顺序冲突，调整后 Rust 格式及全目标全特性严格 Clippy 通过，Python 脚本语法检查通过 | 阶段 0312，功能未测。Docker 核验事务回滚、重启去重、跨日及月末、实际 SMTP 收信和模板 | [阈值契约](../src/accounts/quota/alerts.rs) · [重启脚本](../scripts/smoke-realtime.py) |
| 设置及账号管理 / 配额通知配置 | 开启全局通知并设置收件人，公共接口仅返回开关；创建带多个维度的账号，清除每日配置并修改总额度阈值；关闭全局通知后仍保留账号配置及管理员收件人 | HTTP 契约已编译；Rust 格式及全目标全特性严格 Clippy 通过。UI 范围检查覆盖 98 个视图和 247 个组件，缺失或空文件为 0 | 阶段 0311，功能未测。Docker 核对原表单显示、逐维度保存、权限、重启读回；实际通知独立验收 | [HTTP 契约](../tests/auth_http/accounts.rs) |
| 账号管理 / 通用配额重置 | 管理员从原接口重置总、日、周用量，保留配置并删除起点及下次重置时间；普通用户拒绝，影子返回专用错误，缺失账号返回 404；注入调度事件失败应保留原用量 | HTTP 契约已编译，Rust 格式及全目标全特性严格 Clippy 通过。UI 范围检查覆盖 98 个视图、247 个组件，缺失或空文件为 0 | 阶段 0310，功能未测。Docker 核对桌面和移动端操作、已超限账号重新入选、重置后首次计量及恢复副本 | [HTTP 契约](../tests/auth_http/accounts.rs) |
| 账号管理 / 付费文本的账号配额计量 | 付费 WS 账号设置两倍倍率，注入结算失败后重启两次，各次读取账号总、日、周用量均应为 0.00051000，用户钱包扣款仍为 0.00025500 | Rust 格式、全目标全特性严格 Clippy 和 Python 脚本语法检查通过 | 阶段 0309，功能未测。Docker 核对 0140 升级、两协议、超限换号、零用户倍率、并发越限、固定窗口边界和进程中断 | [恢复与对账脚本](../scripts/smoke-realtime.py) |
| 账号管理 / 配额与固定重置 | 创建上海时区日、周限额，清理旧窗口用量；错误时区与改名一起回滚；修改限额时保留原总用量；用固定时钟检查纽约夏令时切换、重置点等值及滚动窗口到期 | 新增时间边界契约初次编译因断言要求错误类型支持 Debug 而失败，修正后格式检查和全目标全特性严格 Clippy 通过，HTTP 与时间契约均已编译 | 阶段 0308，功能未测。Docker 核对原表单读写、跨窗口显示、并发扣减及重启后用量 | [HTTP 契约](../tests/auth_http/accounts.rs) · [时间边界契约](../src/accounts/quota.rs) |
| 账号管理 / 创建 OpenCode 账号 | 提交 Zen 表单并检查脱敏响应与调度参数，改名后用原键重试应返回首次结果，复用同键改参数应返回冲突，无效分组应回滚 | HTTP 契约已编译。Rust 格式、全目标全特性严格 Clippy 通过；UI 范围脚本检查 98 个视图、247 个组件，缺失或空文件为 0 | 阶段 0307，功能未测。Docker 核对原弹窗、权限、默认分组、并发重试与重启后重放，同时回归代理创建及两类回执作用域隔离 | [HTTP 契约](../tests/auth_http/accounts.rs) |
| 账号管理 / OpenCode 批量协议配置 | 按筛选为 Go、Zen 两个账号写入同一组有序规则，保留各自模式与映射；分协议基址或规则无效时批量操作回滚；仅改一个账号时分别提交空数组与 null | 格式检查及全目标全特性严格 Clippy 通过，HTTP 契约已编译 | 阶段 0306，功能未测。Docker 检查接口错误、详情读回、历史非法凭据、快照清理与恢复副本；实际转发另行验证 | [HTTP 契约](../tests/auth_http/account_bulk_update.rs) |
| 账号管理 / OpenCode 协议设置 | 混合导入有效与非法规则，读取规范化后的有序列表；非法规则与改名同时提交时应回滚；依次保存空数组与省略字段，分别得到空表与默认配置 | Rust 格式检查和全目标全特性严格 Clippy 通过，新增 HTTP 契约已编译 | 阶段 0305，功能未测。Docker 核对导入逐行结果、原编辑弹窗、备份重导、规则优先级及三种原生端点 | [HTTP 契约](../tests/auth_http/accounts.rs) |
| 账号管理 / 批量模型映射、推理强度及请求头 | 单平台保存模型配置，跨平台修改模型和优先级应整批回滚；只改请求头允许跨平台且保留模型配置；禁止覆写的请求头与改名一起回滚；最后按筛选清空映射 | Rust 格式检查及全目标全特性严格 Clippy 通过，HTTP 契约已编译 | 阶段 0304，功能未测。Docker 核验所选及筛选目标、Spark 影子拒绝、清空后的模型选择、真实请求头及恢复副本 | [HTTP 契约](../tests/auth_http/account_bulk_update.rs) |
| 账号管理 / 批量代理、名称及探测开关 | 为多个账号指定代理，验证未选中影子继承；选中影子清除代理应整批拒绝；按筛选改名并开启探测，混入 OAuth 或缺失目标时回滚，合法批次关闭探测及倍率同步 | 首次严格 Clippy 指出查询元组类型过于复杂，改用具名字段后格式及全目标全特性严格 Clippy 通过。新增 HTTP 契约已编译 | 阶段 0303，功能未测。Docker 中另核对相同代理与不同代理的快照清理、调度事件、跨页筛选及恢复副本 | [HTTP 契约](../tests/auth_http/account_bulk_update.rs) |
| 账号管理 / 长上下文计费开关 | 单选影子修改开关返回指定错误；混选返回继承数量；单选母账号更新未选中的影子；影子单独编辑沿用母值；非法值或批次缺失目标时回滚。文本 WebSocket 在显式关闭与开启开关时分别验证直连与组合路由 | Rust 格式检查、全目标全特性严格 Clippy 和 Python 脚本语法检查通过。HTTP 契约已编译 | 阶段 0302，功能未测。全量重构后在 Docker 核对原弹窗、错误反馈、影子读回、调度及恢复副本；长上下文模型的阈值、扣费及历史明细另行验证 | [HTTP 契约](../tests/auth_http/account_bulk_update.rs) · [WebSocket 脚本](../scripts/smoke-realtime.py) |
| 账号管理 / 批量端点能力与 Responses 模式 | 混合平台与优先级同批提交时整批回滚；有效账号可设置强制模式、切换到仅嵌入并清除模式，拒绝空选择及缺少文本能力时强制路由，随后恢复默认能力 | Rust 格式和全目标全特性严格 Clippy 通过，HTTP 契约已编译 | 阶段 0301，功能未测。Docker 核对原批量弹窗、按筛选更新、缺失目标、计费及新旧模式下的真实调用 | [HTTP 契约](../tests/auth_http/account_bulk_update.rs) |
| 账号管理 / OpenAI API Key 端点能力 | 导入旧布尔映射，改为文本能力数组，再恢复默认并核对密钥存在标志；在文本 WebSocket 脚本中放入优先级更高的仅嵌入账号，验证直连和组合路由实际选择 | Rust 格式、全目标全特性严格 Clippy、Python 和 Node 脚本语法检查通过，HTTP 契约已编译 | 阶段 0300，功能未测。Docker 核验原页面、文本握手、向量嵌入调用及恢复副本 | [HTTP 契约](../tests/auth_http/accounts.rs) · [WS 脚本](../scripts/smoke-realtime.py) |
| 账号管理 / API Key 模型映射 | 分别导入 Anthropic、OpenAI、Gemini 账号，读回并替换映射；OpenAI 同时保存紧凑映射及推理强度；无效映射与改名整单回滚，随后清空映射 | Rust 格式检查及全目标全特性严格 Clippy 通过，HTTP 契约已编译 | 阶段 0299，功能未测。Docker 需核对原页面、OAuth 平台、清空后的模型选择及备份恢复 | [HTTP 契约](../tests/auth_http/accounts.rs) |
| 账号管理 / 定时计费探测 | 启动扫描及每分钟扫描应跳过关闭、停用或未到期账号；未探测者优先，每轮最多 20 个，复用四个探测名额 | 到期判定契约已编译。首次严格 Clippy 指出条件可简化；修正后 Rust 格式及全目标全特性严格 Clippy 通过 | 阶段 0298，功能未测。Docker 检查空库、0139 升级、开关组合、多轮排序、运行中停用、与手动请求重叠及重启后快照和倍率对账 | [定时扫描与判定契约](../src/accounts/billing_probe/scheduler.rs) |
| 账号管理 / 重叠探测合并 | 首个请求在上游返回前断开，第二个请求仍取得首次结果，任务完成后再次刷新取得新结果 | 格式及全目标全特性严格 Clippy 通过，并发契约已编译 | 阶段 0297，功能未测。Docker 中重叠发起单账号与批量请求，计数上游访问及快照写入，复核权限撤销、多账号并发和失败后重试 | [并发契约](../src/accounts/billing_probe/flights.rs) |
| 账号管理 / 批量计费探测 | 空列表、21 个重复 ID、含空 ID 的列表均应返回 400；混合批次应按顺序返回不存在、可探测和不合资格三项，重复账号只更新一次 | 首次编译发现异步任务借用问题。修正后格式检查及全目标全特性严格 Clippy 通过，HTTP 契约已编译 | 阶段 0296，功能未测。Docker 核对原批量操作、逐项错误与快照，以及多个批次与单账号请求共享四个并发名额 | [HTTP 契约](../tests/auth_http/accounts.rs) |
| 账号管理 / 手动计费探测 | 对官方 Grok 域连续手动探测两次，预期不发网络请求并读回累计失败次数。合成计费声明应按基础倍率舍入、剥离未知字段并拒绝不一致的有效倍率 | Rust 格式、全目标全特性严格 Clippy 通过，HTTP 及解析契约已编译 | 阶段 0295，功能未测。Docker 需以模拟上游核对新旧路径、峰时边界、代理、超时、Retry-After、上游身份或开关并发改变及快照恢复 | [手动探测](../src/accounts/billing_probe.rs) · [声明契约](../src/accounts/billing_probe/response.rs) |
| 账号管理 / 全局探测设置与单账号开关 | 读取默认 30 分钟，设置 5 和 1440，拒绝 4 和 1441 并读回旧值；拒绝普通用户，单账号关闭同步，不符合资格的账号关闭也返回 400 | Rust 格式及全目标全特性严格 Clippy 通过，HTTP 契约已编译 | 阶段 0294，功能未测。Docker 核对原弹窗、从空库和 0138 升级、重启及快照恢复、全局与单账号开关组合 | [HTTP 契约](../tests/auth_http/accounts.rs) |
| 账号管理 / 单账号计费探测设置 | 启用同步自动开启探测，手动改倍率返回 409；矛盾设置返回 400。关闭探测后同时保存手动倍率，检查旧名称、两个开关和倍率；不支持的平台开启探测应拒绝 | Rust 格式检查和全目标全特性严格 Clippy 通过，新增 HTTP 契约已编译 | 阶段 0293，功能未测。Docker 核对原表单、失败回滚、批量倍率冲突及后台探测回写 | [HTTP 契约](../tests/auth_http/accounts.rs) |
| 网关 / OpenAI Responses WebSocket 握手覆写 | 模拟上游核对初始头、Bearer 认证及空值省略；管理员在桌面预热连接期间修改覆写，旧连接下一轮预期返回 503 且上游只收到一轮，移动端新连接收到新头与新 beta 并可复用；付费脚本核对握手 | Rust 格式、全目标全特性严格 Clippy、三个 Node 脚本和一个 Python 脚本语法检查通过 | 阶段 0292，功能未测。Docker 分别执行预热、付费及多轮场景，核验直连、组合路由、账单与重启恢复 | [Docker 入口](../scripts/smoke-realtime.py) |
| 网关 / Anthropic 请求头覆写 | Messages 模拟上游核对自定义头和空值占位；CountTokens 模拟上游核对账号配置覆盖客户端 beta 后，上下文管理字段保留、回退与额度字段删除 | Rust 格式和全目标全特性严格 Clippy 通过，两个 Node 脚本语法通过 | 阶段 0291，功能未测。Docker 核验直连和组合路由、计费、旧配置过滤及重启恢复 | [Messages](../scripts/check-messages.cjs) · [CountTokens](../scripts/check-count-tokens.cjs) |
| 账号管理 / 请求头覆写 | 混合包拒绝认证头，正确行读回小写头名及空值占位；大小写重复与改名同批拒绝，随后替换及移除配置并保留 API Key | Rust 格式和全目标全特性严格 Clippy 通过，新增 HTTP 契约已编译 | 阶段 0290，功能未测。Docker 核对原弹窗、64 项边界、非法值及内部头、旧库摘要、模型目录实发与其他转发路径 | [HTTP 契约](../tests/auth_http/accounts.rs) |
| 账号管理 / 旧账号包登录资料 | 四行混合导入，预期成功一行，拒绝非法 TOTP、null 用户名和超长密码；核对行号、错误脱敏、回执重放、规范形式重复识别及管理员读回 | Rust 格式及全目标全特性严格 Clippy 通过，HTTP 契约已编译 | 阶段 0289，功能未测。Docker 另需覆盖升级前两种历史摘要、绑定迁移失败回滚、原弹窗和恢复副本 | [HTTP 契约](../tests/auth_http/accounts.rs) |
| 账号管理 / 登录资料编辑与查看 | 以合成账号保存三个字段，验证重复 URI 参数和无效类型导致整单拒绝、普通用户拒绝查看、管理员读回三项、no-store、审计参数和单独清空 TOTP | 格式检查、全目标全特性严格 Clippy 通过，HTTP 契约已编译 | 阶段 0288，功能未测。Docker 中执行契约并用原页面验证动态码、清空、重新打开及恢复后的读取 | [HTTP 契约](../tests/auth_http/accounts.rs) |
| 普通 OpenAI OAuth 账号 / 凭据编辑 | 修改套餐与模型，省略令牌。用旧格式重复导入验证摘要；提交轮换与越界负载后检查整单回滚，再合法轮换并验证详情脱敏 | Rust 格式检查及全目标全特性严格 Clippy 通过，新增 HTTP 契约已编译 | 阶段 0287，功能未测。Docker 中执行契约，核验原弹窗、影子套餐、模型调用及恢复副本 | [账号 HTTP 契约](../tests/auth_http/accounts.rs) |
| 单账号 PUT / Spark 影子模型配置 | 保存三项映射后读回；带令牌和改名的请求返回 400，名称及映射保留；拒绝改类型；空对象清除映射 | Rust 格式和全目标全特性严格 Clippy 通过，HTTP 契约已编译 | 阶段 0286，功能未测。Docker 需验证原页面读回、普通账号及影子权限、母账号类型保护与实际模型选择 | [影子契约](../tests/auth_http/accounts.rs) |
| 单账号 PUT / 代理及影子继承 | 导入代理、创建母账号和 Spark 影子；设置代理、单改备注、直接提交影子代理、使用不存在的代理及清除母账号绑定；核对两者详情与失败回滚 | Rust 格式及全目标全特性严格 Clippy 通过，HTTP 契约已编译 | 阶段 0285，功能未测。Docker 中执行契约并核对相同代理重新同步、计费探测失效、原页面及恢复副本 | [HTTP 契约](../tests/auth_http/accounts.rs) |
| 单账号 PUT / 调度、到期及分组 | 同时保存并发 0、优先级 0、停用、倍率、到期及一项分组；Grok OAuth 读回并发 1。缺失分组时其他字段保持原值，随后清除到期、负载和分组 | 格式检查、全目标全特性严格 Clippy 通过，HTTP 契约已编译 | 阶段 0284，功能未测。Docker 中执行契约，补验倍率同步冲突、分组顺序、空值语义、并发修改和原弹窗保存 | [单账号契约](../tests/auth_http/accounts.rs) |
| 单账号 PUT / 基础信息与请求标识响应头 | 保存名称、备注和有效头；随后提交非法头与新名称，预期返回 400 并保留旧名称；清空备注和响应头后核对详情及凭据脱敏 | Rust 格式与全目标全特性严格 Clippy 通过，HTTP 契约已编译 | 阶段 0283，功能未测。完整弹窗请求仍待接入；Docker 核验原页面、权限、回滚、并发与备份后读回 | [局部提交契约](../tests/auth_http/accounts.rs) |
| 网关 / 自定义上游请求标识 | HTTP 模拟上游同时返回默认头和自定义头，管理用量仅记录配置的值；个人列表省略，WebSocket 消息即使含响应 ID 也应保留数据库空值 | Rust 格式、全目标全特性严格 Clippy、Node 和 Python 验收脚本语法检查通过 | 阶段 0282，功能未测。Docker 需核对直连与组合路由、128 字节截断、缺失响应头、管理页面、WS 计费故障及重启恢复 | [Messages 脚本](../scripts/check-messages.cjs) · [WS 脚本](../scripts/smoke-realtime.py) |
| 账号文件 / 上游请求标识响应头 | 单包六行，合法值、空白与 null 可导入，非字符串、65 字节或含冒号的字段名逐行拒绝。预期成功 3 行、失败 3 行；详情读回去空白且保留大小写的有效名称 | Rust 格式及全目标全特性严格 Clippy 通过，HTTP 契约已编译 | 阶段 0281，功能未测。Docker 中执行导入契约，核对原编辑框、受保护备份导出及恢复后的读回 | [HTTP 契约](../tests/auth_http/accounts.rs) |
| 账号文件导入 / OpenAI OAuth 资料 | 已过期合成令牌填充套餐、账号及用户标识与默认组织，显式邮箱保留，再次补全无变化 | Rust 格式和全目标全特性严格 Clippy 通过，合成契约已编译 | 阶段 0280，功能未测。Docker 需验证原页面导入、损坏令牌、首组织回退、非 OAuth 行、订阅档位筛选、重新导出、旧摘要重复检测和回滚 | [合成契约](../src/accounts/import/openai.rs) |
| 退出 / 第三方登录状态 | 空请求体及无 Cookie、浏览器错配、匹配、重复退出；核对 18 个清除头，以及数据库只消费匹配的有效会话 | 修正嵌套条件后，Rust 格式和全目标全特性严格 Clippy 通过；前端类型检查及生产构建通过，仍有依赖弃用、浏览器数据和分包提示；98 个视图与 247 个组件在位 | 阶段 0279，功能未测。Docker 需执行 HTTP 契约并验证浏览器路径匹配、仅访问令牌退出、切换账号、刷新撤销及离线退出 | [HTTP 契约](../tests/auth_http/email_oauth.rs) |
| GitHub、Google 待注册 / 邀请码 | 同一待注册会话依次切换推广关闭、入口隐藏、邀请码必填，核对字段；缺码和无效码均返回 400，再提交有效码可建立邀请关系 | Rust 格式检查和全目标全特性严格 Clippy 通过，包含新增 HTTP 契约；上游 98 个视图与 247 个组件均在位 | 阶段 0278，功能未测。Docker 中运行契约并在两个服务商的原页面核对开关、提交期间策略变化、错误重试及邀请关系 | [HTTP 契约](../tests/auth_http/email_oauth.rs) |
| GitHub、Google 登录 / TOTP | 首次匹配只产生短期挑战；原登录弹窗取得临时令牌后清除 URL 片段；正确码完成绑定和登录，错误、过期、重放和归属变化均不得签发会话 | 格式、全目标全特性严格 Clippy、前端类型检查及生产构建通过。UI 范围为 98 个视图、247 个组件。构建有弃用、浏览器数据和分包大小提示 | 阶段 0277，功能未测。Docker 中执行服务商回调、验证重试、权益去重、登录后跳转、取消及恢复，补桌面和移动端前后截图 | [后端契约](../src/auth/email_oauth/callback.rs) · [前端契约](https://github.com/AsukaCC/EasySub2api/blob/895bbb145330b837e5bee817749dda7a13326dac/frontend/src/views/auth/__tests__/OAuthCallbackView.spec.ts) |
| 第三方登录 / 提交注册 | 服务商不匹配返回 400；登录会话写入失败时回滚建号；同一会话并发两次只允许一次成功，另一请求返回 401；核对顶层令牌、清 Cookie 和服务商验证邮箱 | 格式检查与全目标全特性严格 Clippy 通过，包含候选库迁入及新增契约。UI 范围检查 98 个视图、247 个组件完整 | 阶段 0276，功能未测。Docker 核验两种服务商、并发及失败重试、独立限流、注册开关、邀请码、来源权益、原页面登录及恢复 | [HTTP 契约](../tests/auth_http/email_oauth.rs) |
| 第三方登录 / 待注册选择页 | 原浏览器重复读取均返回注册选项；错配与过期各返回 401 并清 Cookie；检查未签发会话及快照清除临时记录 | 修正 SQLite JSON 解码和契约断言后，格式检查、全目标全特性严格 Clippy 通过。上游 98 个视图、247 个组件全部在位 | 阶段 0275，功能未测。Docker 计划覆盖两个服务商、空及非法请求体、浏览器刷新、错配、到期、服务重启、0135 升级和恢复 | [浏览器契约](../tests/auth_http/email_oauth.rs) · [回调契约](../src/auth/email_oauth/callback/pending.rs) · [备份契约](../tests/backup.rs) |
| GitHub 和 Google 登录 / 首次绑定权益 | 注入缺失订阅组，检查余额及记录回滚；补齐组后重试两次，核对一笔赠送流水、一次并发增量、一项订阅和一条发放记录 | Rust 格式及全目标全特性严格 Clippy 通过，事务契约已编译 | 阶段 0274，功能未测。Docker 需验证原页面、同平台订阅排队、迁入记录去重、余额到期、恢复后重试及并发回调 | [事务契约](../src/auth/email_oauth/first_bind/tests.rs) |
| 登录 / 服务商资料和平台用户名 | 验证 GitHub 首次登录补填空用户名，重复登录刷新资料并清除已移除头像，保留手动改名；旧库样本核对迁入字段范围 | Rust 格式、全目标全特性严格 Clippy 与 Python 样本语法检查通过 | 阶段 0273，功能未测。Docker 联测两个服务商的名称回退、资料更新、原页面读回、0133 升级与备份恢复 | [回调契约](../src/auth/email_oauth/callback.rs) · [迁移样本](../scripts/legacy_candidate_fixture.py) |
| 登录 / 已验证邮箱匹配与首次绑定 | 未核对的旧候选库拒绝首次绑定；同邮箱多用户返回冲突；归档主体拒绝转移；会话写入失败时绑定回滚；并发回调最终仅有一个归属 | Rust 格式、全目标全特性严格 Clippy 和 Python 迁移样本语法检查通过 | 阶段 0272，功能未测。Docker 中执行事务契约，并用原页面和模拟服务商核对首次绑定、已有绑定登录及恢复库行为 | [事务契约](../src/auth/email_oauth/callback.rs) · [候选库样本](../scripts/legacy_candidate_fixture.py) |
| 登录 / GitHub 与 Google 已绑定身份回调 | 核对错误片段、缺参数与无效状态、Cookie 清理、邮箱不匹配不签发会话，以及有效主体产生一条可刷新会话 | Rust 格式、全目标全特性严格 Clippy 通过；98 个视图、247 个组件完整 | 阶段 0271，功能未测。Docker 需使用模拟服务商从原页面联测授权、令牌交换、已验证邮箱选择、刷新、拒绝及恢复后的绑定 | [HTTP 契约](../tests/auth_http/email_oauth.rs) · [事务契约](../src/auth/email_oauth/callback.rs) |
| 登录与注册 / 迁入的 GitHub 和 Google 身份 | 构建候选库，按旧身份 ID 检查跨服务商相同主体、不同键、大小写差异与归档用户归属；重建和恢复后逐行比较 | Rust 格式、全目标全特性严格 Clippy 及合成迁移样本 Python 语法检查通过 | 阶段 0270，功能未测。Docker 中执行源库到候选库对账、0131 升级、恢复与后续回调登录 | [迁移样本](../scripts/legacy_candidate_fixture.py) |
| 登录与注册 / GitHub 和 Google 授权启动 | 核对 GET 302 与 POST 授权 URL、随机状态及五个 Cookie；检查 POST 限流与 GET 独立、服务商独立、后端模式及动作验证码错误 | Rust 格式、全目标全特性严格 Clippy、Compose 配置解析通过；原 98 个视图与 247 个组件完整 | 阶段 0269，功能未测。Docker 中执行 HTTP 契约，补验 Google 成功路径、自定义端点、空 Cookie 清理、前端直达和完整回调 | [启动契约](../tests/auth_http/email_oauth.rs) |
| 系统设置 / GitHub 与 Google 登录配置 | 检查仅开开关时公开入口隐藏，补充密钥后显示；保存空密钥保留原值，禁用单一服务商后立即隐藏。迁入后核对密文、缺失字段、空密钥与部署回退 | Rust 格式、全目标全特性严格 Clippy、Compose 静默配置解析及 Python 迁移样本语法通过；98 个视图和 247 个组件完整 | 阶段 0268，功能未测。Docker 中执行管理页保存、普通用户拒绝、公开字段、0130 升级、迁入及恢复；授权流程待接入 | [HTTP 契约](../tests/auth_http/registration_settings.rs) · [迁移样本](../scripts/legacy_candidate_fixture.py) |
| 认证 / 旧客户端邀请码预检 | 关闭开关时空码返回关闭提示，开启后空码返回 400；两次验证同一有效码均成功，大小写或前导空格不同返回找不到，过期、已用及其他类型返回不可用；第十一次限流且与优惠码独立 | Rust 格式、全目标全特性严格 Clippy、迁移样本 Python 语法检查通过；98 个视图与 247 个组件完整 | 阶段 0267，功能未测。Docker 中执行 API 契约、后端模式限制并核对候选库与恢复库 | [HTTP 契约](../tests/auth_http/registration_settings.rs) |
| 认证 / 找回密码编译复查 | 重跑阶段 0266 未完成的全目标全特性严格 Clippy，覆盖扩展后的模拟 SMTP 用例 | 检查完成，退出码 0 | 静态检查通过；邮件投递、冷却与换密仍待 Docker 功能测试 | [邮件契约](../tests/auth_http/registration_settings.rs) |
| 找回密码 / 申请邮件 | 检查缺前端地址、双开关、统一提示和第六次限流；模拟 SMTP 首次拒收后重试，验证并发请求下收到的链接可换密，保留部署子路径及带加号的邮箱 | Rust 格式通过；98 个视图、247 个组件完整。扩展模拟 SMTP 用例前全目标全特性严格 Clippy 通过；扩展后编译 auth_http 时 macOS 动态库加载停滞，重试仍未取得最终结果 | 阶段 0266，功能未测。下轮先补全静态检查；全量重构后在 Docker 执行邮件投递、冷却、前端提交和恢复演练 | [HTTP 与邮件契约](../tests/auth_http/registration_settings.rs) |
| 找回密码 / 提交重置 | 关闭功能时拒绝；重发使旧令牌失效；同一有效令牌并发两次只成功一次；旧会话失效，新密码可登录 | Rust 格式及全目标全特性严格 Clippy 通过；98 个视图和 247 个组件完整 | 阶段 0265，功能未测。Docker 中联测邮件链接、过期、归档或停用、TOTP、刷新令牌及恢复副本 | [重置契约](../tests/auth_http/registration_settings.rs) |
| 认证 / 令牌对签发回退 | 注入刷新写入失败，响应省略刷新令牌与有效期；访问面板成功，撤销后返回 401；注入会话写入失败时不能登录；前端切换账号清除旧刷新信息 | Rust 格式、全目标全特性严格 Clippy、前端 typecheck 与 build 通过；98 个视图和 247 个组件完整。构建有依赖弃用、浏览器数据过期及分包提示 | 阶段 0264，功能未测。Docker 中执行注册、密码和 TOTP 登录、单令牌到期与撤销、刷新失败和切换账号场景 | [HTTP 契约](../tests/auth_http.rs) · [前端契约](../frontend/src/stores/__tests__/auth.spec.ts) |
| 认证 / 发布部署强制人机验证 | 核对默认、发布及调试配置，发布强制验证时无服务商拒绝、腾讯缺配置返回对应错误，通行密钥沿用动作验证范围 | Rust 格式、全目标全特性严格 Clippy 和 Compose 配置解析通过，契约已编译 | 阶段 0263，功能未测。Docker 中核对发码、密码登录、注册、通行密钥和真实服务商响应 | [部署契约](../src/settings/captcha/action/deployment_tests.rs) |
| 注册 / 平台配额快照 | 保存全局和邮箱来源限额，注册后核对 11 行、空值继承及显式零；注入单平台写入失败后整批回滚且注册成功 | Rust 格式、全目标全特性严格 Clippy 和 Python 迁移样本语法检查通过 | 阶段 0262，功能未测。Docker 中需核对原管理页、迁入配置、与并发用量写入的合并及恢复副本 | [注册契约](../tests/auth_http/registration_settings.rs) |
| 注册 / 默认订阅与待激活 | 配置缺失组、有效组、重复组和同平台另一组，从注册接口提交后逐项检查跳过、直接发放、复用、排队及来源备注 | 格式与全目标全特性严格 Clippy 通过，契约已编译 | 阶段 0261，功能未测。Docker 核对用户订阅页、旧管理员建号任务、队列到期激活、进程中断恢复及重复处理 | [注册契约](../tests/auth_http/registration_settings.rs) |
| 注册 / 优惠码奖励 | 两个新账号并发争用最后一个名额，两次注册成功且仅一笔奖励；注入使用记录写入失败，钱包与计数回滚；删除优惠码后历史仍保留 | 格式、全目标全特性严格 Clippy 通过，HTTP 契约已编译 | 阶段 0260，功能未测。Docker 中执行并发、故障注入、迁入记录去重和删除后页面读回 | [注册契约](../tests/auth_http/registration_settings.rs) |
| 注册 / 提交和会话 | 关闭注册拒绝；开启邮箱验证时缺码、错误码和重放均拒绝；正确码建号后用令牌访问面板；注册第六次请求限流且发码独立计数 | 格式及全目标全特性严格 Clippy 通过，98 个视图和 247 个组件均在 | 阶段 0259，功能未测。Docker 中从原页面验证发码、注册、刷新、邀请码、人机票据和配置并发变更 | [HTTP 契约](../tests/auth_http/registration_settings.rs) |
| 注册 / 建号与初始钱包入账 | 核对邮箱身份、并发、RPM、初始赠送及无到期时间；重复邮箱拒绝，注入流水写入失败后用户、身份、赠送批次和流水均回滚 | Rust 格式和全目标全特性严格 Clippy 通过，契约已编译 | 阶段 0258，功能未测。Docker 需从原注册页验证并发与中断、余额历史、积分明细及迁入配置生效 | [事务契约](../tests/signup_creation.rs) |
| 注册 / 默认余额、有效期、并发、RPM 和订阅 | 仅启用首次绑定时沿用全局权益，开启注册发放后采用来源零余额与并发 5；来源订阅为空沿用全局，非空时替换并限制天数 | Rust 格式及全目标全特性严格 Clippy 通过，事务契约已编译 | 阶段 0257，功能未测；Docker 中需对照迁入配置、实际建号结果、钱包流水及订阅 | [事务契约](../tests/signup_defaults.rs) |
| 用户默认设置 / 并发和 RPM | 保存两项，部分保存保留 RPM，并发最低 1，负 RPM 读回 0，字符串输入返回 400；公开设置不返回这两项 | Rust 格式、全目标全特性严格 Clippy、Python 合成迁移样本语法检查通过 | 阶段 0256，功能未测。Docker 中检查管理页读写、迁入读回、恢复副本及新用户实际继承 | [HTTP 契约](../tests/auth_http/registration_settings.rs) |
| 注册 / 收件人语言偏好 | 迁入用户和邮箱维度的语言设置，保留空值；发码不带语言头时按邮箱偏好投递中文自定义模板 | Rust 格式、全目标全特性严格 Clippy 与 Python 迁移样本语法检查通过 | 阶段 0255，功能未测。Docker 中核验迁入、显式语言覆盖、无记录回退及恢复后的收信 | [收信契约](../tests/auth_http/registration_settings.rs) · [迁移样本](../scripts/legacy_candidate_fixture.py) |
| 注册 / 验证码邮件模板 | 迁入自定义、缺失及空模板，核对占位符单次替换、HTML 转义、主题换行、损坏数据回退 | 格式、全目标全特性严格 Clippy、Python 迁移样本语法检查通过 | 阶段 0254，功能未测。Docker 需从候选库及恢复副本投递并核对实际邮件 | [渲染契约](../src/settings/smtp/verification.rs) · [合成迁移样本](../scripts/legacy_candidate_fixture.py) |
| 注册 / 发送邮箱验证码 | 无效邮箱返回 400，关闭注册返回 403，已占用返回 409；入队返回 60 秒，第六次请求返回 429；模拟 SMTP 检查邮件主题及六位码 | 格式和全目标全特性严格 Clippy 通过，原 98 个视图及 247 个组件完整 | 阶段 0253，功能未测。Docker 需分别核对入队、收信、冷却、消费、投递失败及两种语言 | [HTTP 与模拟 SMTP 契约](../tests/auth_http/registration_settings.rs) |
| 密码登录 / 人机验证 | Turnstile 启用但缺密钥返回 503；两个服务同时启用返回冲突，均无新会话；关闭后正常登录 | Rust 格式和全目标全特性严格 Clippy 通过，HTTP 契约已编译 | 阶段 0252，功能未测；Docker 中联测三种服务凭据、代理地址、部署强制开关及注册发码复用 | [登录契约](../tests/auth_http/captcha_settings.rs) |
| 系统设置 / 发送测试邮件 | 无效收件地址返回 400；模拟 SMTP 检查认证、信封地址、主题及 HTML，接受 DATA 后丢弃 QUIT 响应，接口仍应成功 | Rust 格式、全目标全特性严格 Clippy 通过；98 个视图和 247 个组件完整 | 阶段 0251，功能未测。Docker 中核验投递、拒收、超时、特殊字符和恢复副本 | [投递契约](../tests/auth_http/registration_settings.rs) |
| 系统设置 / SMTP 测试连接 | 普通用户拒绝，缺主机返回 400；使用已存配置在模拟 SMTP 服务认证，核对成功响应与 QUIT | Rust 格式、全目标全特性编译和严格 Clippy 均通过；UI 范围检查 98 个视图和 247 个组件完整 | 阶段 0250，功能未测。Docker 中执行模拟服务用例，复核 TLS 信任、STARTTLS 回退、超时和失败响应 | [连接契约](../tests/auth_http/registration_settings.rs) |
| 用户迁移 / SMTP 配置 | 迁入七项设置并核对字段、密码密文、管理员可见标志及公开设置；在恢复副本重复读回 | Rust 格式、全目标全特性严格 Clippy 和 Python 合成迁移脚本语法检查通过 | 阶段 0249，功能未测；本地 Docker 中执行候选库构建、重建、冲突回滚、恢复与邮件投递 | [合成样本](../scripts/legacy_candidate_fixture.py) |
| 系统设置 / SMTP 配置 | 保存主机及密码后仅返回已配置标志；提交空主机、空密码后保留原端口、TLS 和密码密文；公开设置不含 SMTP 主机 | 首轮严格 Clippy 提示布尔条件可简化；修正后格式和全目标全特性严格 Clippy 通过，HTTP 用例已编译检查 | 阶段 0248，功能未测。Docker 中核验管理页面、权限、操作审计、旧库迁入与恢复后的实际邮件投递 | [HTTP 契约](../tests/auth_http/registration_settings.rs) |
| 注册 / 验证码存储与消费 | 同邮箱大小写变体共享冷却；前四次错误后并发提交正确码只成功一次；第五次错误后锁定，到期返回无效，重发后可消费 | Rust 格式、全目标全特性严格 Clippy 通过，用例通过编译检查 | 阶段 0247，功能未测。Docker 中执行消费契约并联测实际投递、重发替换、进程重启及恢复后失效 | [验证码契约](../tests/signup_verification.rs) |
| 注册 / 域名白名单与限额 | 精确域不包含子域；通配规则允许根域与子域；非白名单子域共享可注册主域的一个名额，归档后释放；私有后缀的不同租户独立计数 | 首轮编译发现设置模块私有错误类型跨模块暴露，修正后格式及全目标全特性严格 Clippy 通过 | 阶段 0246，功能未测。Docker 中执行事务契约并复核并发建号、PSL 通配与例外、迁入用户占额和恢复副本 | [域名契约](../tests/signup_email.rs) |
| 注册 / 邮箱占用与黑名单 | 迁入停用用户的 Gmail 别名应拦截，归档后释放；非 Gmail 用户名中的点号保留；黑名单匹配别名，历史 OAuth 保留域拒绝注册 | Rust 格式与全目标全特性严格 Clippy 通过，事务用例已通过编译检查 | 阶段 0245，功能未测。Docker 中核验 0118 升级、归档与恢复、管理员匹配列表及并发建号时的复查 | [事务契约](../tests/signup_email.rs) |
| 注册 / 邀请关系与建号事务 | 必填缺失或错误时用户行回滚；主字段为空时使用旧字段；可选绑定在第二方发奖失败时保留账号，双方奖励和邀请人数不增加 | 格式、全目标全特性严格 Clippy 通过。修正历史推广用例中更新空策略表的初始化步骤 | 阶段 0244，事务用例未执行；完整重构后在 Docker 联测注册页、并发与迁入邀请人 | [事务契约](../tests/signup_invitation.rs) |
| 用户推广 / 绑定邀请人 | 自邀与祖先环分别拒绝；模拟第二方入账失败后检查关系、邀请数和第一方钱包回滚；两个请求同时绑定同一码，应只建立一条关系、各发一笔并返回详情，换绑被拒绝 | 格式、全目标全特性严格 Clippy 通过，HTTP 用例已编译检查；UI 范围检查 98 个视图和 247 个组件完整 | 阶段 0243，功能未测；Docker 中复核实际入账、归档邀请人、请求错误、并发补发及恢复副本 | [绑定契约](../tests/auth_http/affiliate_code.rs) |
| 用户推广 / 详情 | 首次访问生成档案；设置到期返利 5、已冲回 1、预留 0.4，连续查询两次可用均为 3.6；核对个人与全局比例、脱敏邮箱及双方历史返利总数 | 首轮编译发现 SQLx 查询对象无法复制，修正后格式及全目标全特性严格 Clippy 通过；Python 迁移样本语法通过；98 个视图和 247 个组件完整 | 阶段 0242，功能未测。Docker 中验证原页面、100 人边界、解冻失败回滚、恢复副本和时区月界 | [HTTP 契约](../tests/auth_http/affiliate_code.rs) |
| 用户推广 / 更换邀请码 | 匿名、普通用户与管理员按开关访问；迁入上月已用完的档案；并发争用本月最后一次额度，应一条成功、一条 429，邀请关系保留 | 格式检查、全目标全特性严格 Clippy 通过。UI 范围检查 98 个视图和 247 个组件，缺失或空文件为 0 | 阶段 0241，功能未测；Docker 中执行契约并从原页面验证本地时区月界和恢复副本 | [换码契约](../tests/auth_http/affiliate_code.rs) |
| 用户管理 / 补发奖励历史 | 原生库和迁入库各读取一笔奖励，核对两页的总数、交易 ID、来源、余额快照及充值筛选无奖励 | Rust 格式、全目标全特性严格 Clippy 通过，HTTP 契约已编译 | 阶段 0240，待 Docker 执行；与 0239 联测真实发奖、分页及恢复后对账 | [查询契约](../tests/auth_http/balance_history.rs) |
| 邀请返利 / 批量发奖与续跑 | 从 running 任务并发查询两次，邀请人有旧钱包凭据，预期只给受邀人记一笔，处理关系数为 1、任务完成；预置独立活动行验证提交冲突 | Rust 格式和全目标全特性严格 Clippy 通过，HTTP 契约已编译 | 阶段 0239，待 Docker 执行；另需覆盖超过 100 条关系、真实进程中断、批次内失败回滚及各钱包读回 | [恢复契约](../tests/auth_http/registration_settings.rs) |
| 用户管理 / 删除迁入钱包及订单 | 注入删除失败后确认摘要与订单关联仍在；成功删除时清除本人的摘要，其他用户返利流水保留金额，来源用户及订单为空 | Rust 格式、全目标全特性严格 Clippy 通过，回归用例通过类型检查 | 阶段 0238，待 Docker 按用户管理模块执行；复测关联 0231、0233 | [删除契约](../tests/auth_http/user_grants.rs) |
| 邀请返利 / 补发任务进度 | 缺失任务返回指定 404，普通用户返回 403；管理员读取失败任务应得到配置、精确积分、已处理数、失败消息和微秒时间，空开始时间与内部令牌省略 | Rust 格式、全目标全特性严格 Clippy 通过；UI 范围检查 98 个视图、247 个组件完整 | 阶段 0237，HTTP 契约待 Docker 执行；原页面轮询、恢复后活动任务的推进尚待验收 | [详情契约](../tests/auth_http/registration_settings.rs) |
| 邀请返利 / 确认补发 | 缺少确认返回 400；关闭功能、失效令牌和已有活动任务各返回对应 409；成功提交返回 pending 并保存操作者和配置 | Rust 格式及全目标全特性严格 Clippy 通过，HTTP 契约通过类型检查；UI 范围检查 98 个视图、247 个组件完整 | 阶段 0236，待 Docker 执行；真实并发提交、审计读回、恢复续跑待验收 | [HTTP 用例](../tests/auth_http/registration_settings.rs) |
| 系统设置 / 邀请绑定奖励 | 保存双方奖励字段，核对积分舍入、零积分有效期上限、预览令牌变化；同一请求中一方有效期非法应返回 400 并回滚整笔配置 | Rust 格式与全目标全特性严格 Clippy 通过，HTTP 契约通过类型检查 | 阶段 0235，待 Docker 执行，另需核对整页表单、并发保存及恢复后预览 | [HTTP 用例](../tests/auth_http/registration_settings.rs) |
| 邀请返利 / 补发预览 | 普通用户拒绝；管理员预览一条旧关系后将版本置为已处理，再次预览时为零；核对双方发放次数、邀请人积分、确认令牌和任务数 | Rust 格式、全目标全特性编译及严格 Clippy、Python 样本语法通过；UI 范围检查 98 个视图、247 个组件完整 | 阶段 0234，待 Docker 执行；另需核对双方归档、同数换人、独立密钥权限、审计详情及恢复副本 | [HTTP 契约](../tests/auth_http/registration_settings.rs) |
| 用户迁移 / 钱包发奖幂等凭据 | 使用同一受邀人 UUID 的两种奖励键，独立计算摘要并匹配各自流水归属，核对总数与候选库重建快照 | Rust 格式、全目标全特性严格 Clippy 和 Python 合成脚本语法检查通过 | 阶段 0233，待 Docker 执行；另需验证空库及 0114 升级、缺失凭据、断点恢复时单方已发的行为 | [迁移用例](../scripts/legacy_candidate_fixture.py) |
| 用户迁移 / 邀请奖励补发任务 | 导入部分完成与失败任务，核对奖励精度、进度、操作者、空完成时间和失败信息，比较重建快照 | Rust 格式、全目标全特性严格 Clippy 以及 Python 合成脚本语法检查通过 | 阶段 0232，待 Docker 实测；另需验证空库及 0113 升级、活动任务唯一约束和恢复后的发奖幂等 | [迁移用例](../scripts/legacy_candidate_fixture.py) |
| 用户迁移 / 返利流水 | 核对订单返利、归档来源用户、微秒冻结时间、预留及已冲回金额；转入记录保留空订单、空冻结时间、零值及八位小数快照。重建候选库后对比流水 | Rust 格式、全目标全特性严格 Clippy 与 Python 样本脚本语法检查通过 | 阶段 0231，待 Docker 执行；另需验证空库与 0112 升级、冲突回滚及恢复读回 | [合成场景](../scripts/legacy_candidate_fixture.py) |
| 用户迁移 / 推广档案 | 导入邀请人与归档受邀用户，核对关系、8 位小数、个人比例、换码计数和空绑定时间；重复构建候选库比较快照 | Rust 格式和全目标全特性严格 Clippy 通过；Python 合成样本脚本通过语法检查 | 阶段 0230，待 Docker 核对空库及 0111 升级、源库到候选库对账、导入冲突回滚与备份恢复 | [迁移场景](../scripts/legacy_candidate_fixture.py) |
| 功能管理 / 注册页邀请码 | 依次启用并公开、隐藏、重新公开、关闭、重新启用；核对公开字段及必填状态。运行开关关闭且要求公开时应返回 400，原状态保留 | Rust 格式与全目标全特性严格 Clippy 通过；UI 范围脚本核对 98 个视图、247 个组件，缺失或空文件为 0 | 阶段 0229，HTTP 契约已通过类型检查，待 Docker 执行；后续复核原页面及恢复副本 | [开关用例](../tests/auth_http/registration_settings.rs) |
| 注册 / 代理后的优惠码预检 | 同一地址在 60 秒内第 11 次应返回 429，同一可信代理后的另一地址应返回 200；直连且兼容模式关闭时更换转发头仍为 429；打开兼容模式后按自定义头计数 | 格式检查及全目标全特性严格 Clippy 通过，HTTP 契约通过类型检查 | 阶段 0228，待 Docker 执行，另需在真实反代后复核登录等共用限流入口 | [合成地址用例](../tests/auth_http/promo_validation.rs) |
| 系统设置 / 面板限流审计 | 读取配置、普通用户越权、管理员保存、提交超限值、关闭限流。预期 3 条管理员 PUT 事件，状态依次 200、400、200；错误详情保留提交的 heavy_rpm | 格式检查和全目标全特性严格 Clippy 通过，HTTP 契约通过类型检查 | 阶段 0227，待完整重构后由 Docker 执行；原页面与恢复副本待验收 | [限流用例](../tests/auth_http/announcements.rs) |
| 操作审计 / 优惠码管理 | 用管理员 JWT 创建、编辑、提交无效更新、删除及重复删除、再创建，预期 6 条事件；核对状态、动作、路由模板、UUID 与详情脱敏。独立密钥用例中 7 次请求预期各留一条密钥审计 | 格式检查、全目标全特性严格 Clippy 通过，HTTP 用例通过类型检查 | 阶段 0226，待完整重构后在 Docker 执行并记录实测结果；届时核对原页面与恢复副本 | [管理员 JWT](../tests/auth_http/promo_validation.rs) · [独立管理密钥](../tests/auth_http/scoped_keys.rs) |
| 操作审计 / 管理密钥请求正文 | 嵌套账号与支付敏感字段遮蔽，普通名称和渠道保留；列表省略正文，详情读回；超过 256 KiB 的创建请求应仍成功并记录占位 | Rust 格式与全目标全特性严格 Clippy 通过，HTTP 契约已编译 | 阶段 0225，待 Docker 运行；另需核对非 JSON、截断、流错误与恢复副本 | [HTTP 契约](../tests/auth_http/scoped_keys.rs) |
| 操作审计 / 生命周期查询参数 | 向创建接口提交重复普通参数、编码敏感字段名、嵌套值及当前 JWT，读取详情并对比参数顺序和掩码 | Rust 格式检查与全目标全特性严格 Clippy 通过，HTTP 用例已编译 | 阶段 0224，待 Docker 执行；下一轮补正文脱敏 | [HTTP 契约](../tests/auth_http/scoped_keys.rs) |
| 操作审计 / 管理员操作密钥 | 核对创建、升权被拒、确认升权、轮换、撤销、移除六条事件；检查动作顺序、身份、状态、权限标记及列表无新凭据或完整 JWT | Rust 格式检查与全目标全特性严格 Clippy 通过，HTTP 契约已编译 | 阶段 0223，待 Docker 检验实际写入、详情和恢复查询；正文及查询串脱敏待接入 | [生命周期审计用例](../tests/auth_http/scoped_keys.rs) |
| 系统设置 / 创建与编辑管理密钥 | 核对创建响应、空 IP 列表、权限范围错误和全权确认；编辑保留已有过期时间、收回全权、已撤销返回 404 | 格式与全目标全特性严格 Clippy 通过，HTTP 契约已编译 | 阶段 0222，原页面、并发编辑与恢复后权限待 Docker 验收 | [契约用例](../tests/auth_http/scoped_keys.rs) |
| 系统设置 / 管理密钥轮换 | 核对旧凭据失效、新凭据可用、列表不泄露凭据、权限及禁用和过期状态保留；模拟条件更新零行，预期 409 且摘要不变；已撤销时 404 | Rust 格式检查与全目标全特性严格 Clippy 通过，HTTP 用例已编译 | 阶段 0221，功能尚未运行。真实并发、原页面与跨恢复副本待 Docker 验收 | [契约](../tests/auth_http/scoped_keys.rs) |
| 系统设置 / 独立管理密钥撤销与移除 | 普通用户拒绝；启用敏感操作保护时未绑定 TOTP 拒绝；仅已撤销项可移除；并发撤销一条成功、另一条 404；重复移除 404、历史保留 | 格式和严格全目标全特性 Clippy 通过，HTTP 契约已编译 | 阶段 0220，实际请求、原页面与恢复后撤销状态待 Docker 验收 | [状态与权限用例](../tests/auth_http/scoped_keys.rs) |
| 操作审计 / 密钥权限与并发清空 | 核对受限密钥拒绝、全权列表及详情、同时携带 JWT 的全权密钥清空返回专用 403，原事件仍在；同一码并发提交只产生一次清空及一条留痕 | Rust 格式检查、严格全目标全特性 Clippy 通过，两组契约已编译 | 阶段 0219，HTTP、并发与恢复待 Docker 执行；关联 0218 | [权限矩阵](../tests/auth_http/scoped_keys.rs)、[并发场景](../tests/auth_http/mfa.rs) |
| 操作审计 / TOTP 手动清空 | 缺码、未绑定、已有临时授权加错误码时拒绝；模拟留痕写入失败并核对删除和验证码消费一起回滚；成功后只留清空事件，再交同一码拒绝 | Rust 格式检查与全目标全特性严格 Clippy 通过，HTTP 契约已编译 | 阶段 0218，待 Docker 运行；另需覆盖机器凭据、并发认证与恢复副本 | [合成 MFA 场景](../tests/auth_http/mfa.rs) |
| 系统设置 / 操作审计保留期 | 核对默认 180、0 与负数永久保留、部分保存及公开字段隔离；清理 5,001 条过期事件，保留截止微秒及后续事件；候选与恢复副本读回源设置 | Rust 格式、严格全目标全特性 Clippy、迁移样本 Python 语法通过。UI 范围检查覆盖 98 个视图和 247 个组件 | 阶段 0217，契约已编译；调度、升级、清理与恢复均待 Docker 验收 | [清理用例](../src/audit/retention/tests.rs)、[HTTP 用例](../tests/auth_http/audit_retention.rs) |
| 操作审计 / 管理密钥请求 | 对错误摘要、缺少写权限、成功读取与已撤销密钥逐条核对状态、创建者、拒绝原因、总数及敏感字段隔离；复测 0210–0211 的合规前置条件 | 首轮严格 Clippy 编译因中间件跨等待借用请求失败，提前解析路由权限后同命令复查通过；Rust 格式检查通过。修正两条既有用例的合规确认前置步骤 | 阶段 0216，契约已编译，HTTP、并发写入及故障恢复待 Docker 验收 | [管理密钥契约](../tests/auth_http/scoped_keys.rs) |
| 操作审计 / 历史迁移、列表及详情 | 合成旧事件迁入候选库并在恢复副本复查；普通用户被拒，管理员按动作与成功状态筛选；核对列表省略正文、详情读回脱敏正文和微秒时间，以及迁移前后源库摘要 | Rust 格式、全目标全特性严格 Clippy 和 Python 样本语法检查通过 | 阶段 0215，HTTP、空库与升级、候选及恢复场景待 Docker 运行。下一轮补管理密钥请求落库 | [迁移演练样本](../scripts/legacy_candidate_fixture.py) |
| 管理员合规 / 回执来源 IP | 接收正文时关闭转发兼容开关，本次回执仍记录 CDN 地址；下次按可信代理链取址；GET 可读回保存值。覆盖重复头、私网回退及带端口地址 | Rust 格式检查和全目标全特性严格 Clippy 通过。UI 范围检查 98 个视图、247 个组件，无缺失。新增契约已编译 | 阶段 0214，功能未运行；Docker 验收时关联 0212、0213 核对切换与恢复 | [HTTP 用例](../tests/auth_http/admin_compliance.rs)、[地址解析用例](../src/client_ip.rs) |
| 系统设置 / 转发 IP | 核对头名去重与顺序、非法输入回滚、16 项上限、清空、损坏值修复和公开字段隔离；用合成旧库比较候选及恢复副本 | Rust 格式检查、全目标全特性严格 Clippy、Python 样本语法通过；UI 范围清点覆盖 98 个视图、247 个组件，无缺失或空文件 | 阶段 0213，契约已编译，HTTP、升级及恢复待 Docker 执行。后续关联 0212 复测运行时取址 | [HTTP 用例](../tests/auth_http/forwarded_settings.rs)、[迁移样本](../scripts/legacy_candidate_fixture.py) |
| 管理密钥 / 可信代理来源 IP | 多跳链命中白名单并记录客户端地址；未受信对端拒绝；无效 XFF 回退到有效 X-Real-IP，两者无效则用对端；拒绝后保留上次地址 | 格式检查通过。严格 Clippy 首次因测试模块位置失败，移至文件末尾后同命令复查通过。HTTP 和地址族用例已编译，尚未运行 | 阶段 0212，待完整重构后 Docker 验证 | `cargo fmt --all -- --check`，`cargo clippy --locked --workspace --all-targets --all-features -- -D warnings`。[HTTP 用例](../tests/auth_http/scoped_keys.rs)、[地址族用例](../src/client_ip.rs) |
| 受限管理密钥 / 优惠码写权限 | 仅写权限可创建编辑、仅删除权限可删除、读写删除互不隐含；接收正文时撤回权限后没有新增优惠码 | Rust 格式检查、全目标全特性严格 Clippy 通过，契约已编译，待运行 | 阶段 0211，待 Docker 验收 | [权限与撤权用例](../tests/auth_http/scoped_keys.rs) |
| 受限管理密钥 / 优惠码读取 | 按来源 CIDR 放行、受限回执省略用户、拒绝未授权、过期、撤销及非管理员创建者；补验并发与恢复副本 | 默认配置离线编译、格式检查、全目标全特性严格 Clippy 通过；功能用例待运行 | 阶段 0210，待 Docker 验收 | [契约](../tests/auth_http/scoped_keys.rs) |
| 管理密钥 / 迁入与列表 | 核对权限目录、合成撤销记录、IP 限制与微秒时间；验证普通用户拒绝访问、移除记录不可见、摘要未出现在 API 和报告中 | Rust 格式、全目标全特性严格 Clippy 和演练脚本语法检查通过；功能用例待运行 | 阶段 0209，待 Docker 验收 | [接口用例](../tests/auth_http/scoped_keys.rs) · [候选库演练](../scripts/legacy_candidate_fixture.py) |
| 优惠码管理 / 使用记录 | 普通用户拒绝、按记录 ID 分页、在册用户摘要、归档后仍可对账、无记录空页、恢复副本读取 | Rust 格式、全目标全特性严格 Clippy、迁移脚本语法检查通过，功能用例待执行 | 阶段 0208，待 Docker 验收 | [契约](../tests/auth_http/promo_validation.rs) · [演练](../scripts/legacy_candidate_fixture.py) |
| 优惠码管理 / 创建、编辑和删除 | 权限拒绝、自定义和自动码值、继承站点有效期、保留已用次数、清除过期时间、停用阻断公开预检、重复删除 | Rust 格式、全目标全特性严格 Clippy 及迁移脚本语法检查通过，功能用例待执行 | 阶段 0207，待 Docker 验收 | [接口用例](../tests/auth_http/promo_validation.rs) · [迁移用例](../scripts/legacy_candidate_fixture.py) |
| 优惠码管理 / 列表和详情 | 普通用户拒绝、文字搜索和分页、八位小数末位排序、空到期时间排序、微秒时间、404 | 格式及全目标全特性严格 Clippy 通过；契约已编译，待运行 | 阶段 0206，待 Docker 验收 | [接口用例](../tests/auth_http/promo_validation.rs) |
| 注册页 / 优惠码预检 | 验证大小写及空白、重复查询、过期优先级、停用、用尽、功能关闭；核对迁入金额、归档用户回执和恢复副本 | 已编写 HTTP 契约与候选库断言，待运行 | 阶段 0205，待 Docker 验收 | [接口用例](../tests/auth_http/promo_validation.rs) · [迁移演练](../scripts/legacy_candidate_fixture.py) |
| 注册设置 / 站点策略 | 旧库迁入和恢复；管理员修改、白名单规范化与失败回滚、密码重置及邀请码依赖、匿名端读取 | 已编写接口和候选库断言，待运行 | 阶段 0204，待 Docker 验收 | [接口用例](../tests/auth_http/registration_settings.rs) · [候选库演练](../scripts/legacy_candidate_fixture.py) |
| 系统设置 / 验证码保存 | 普通用户拒绝、互斥开关、既有密钥保留、错误输入回滚、公开字段与审计脱敏；验收时另覆盖服务商响应、并发和桌面与移动端 | Rust 格式与严格全目标全特性 Clippy 通过，UI 范围检查 98 个视图和 247 个组件全部存在；功能用例待执行 | 阶段 0203，待 Docker 验收 | [接口用例](../tests/auth_http/captcha_settings.rs) |
| 系统设置 / 默认授权保存 | 管理员修改、普通用户拒绝、配额 null 保留与空对象清空、错误分组或配额导致整次回滚、公开开关同步读取 | 契约用例已编译，未运行 | 待 Docker 验收，阶段 0202 | [接口用例](../tests/auth_http/auth_source_settings.rs) |
| 系统设置 / 认证来源默认授权 | 从合成旧库构建并恢复候选库，核对八位小数余额、空订阅、零配额、LinuxDo 与公开开关的可见性 | 待执行 | 计划，阶段 0201 | [候选库演练](../scripts/legacy_candidate_fixture.py) |

阶段 0205 开发检查中，首次 Clippy 发现当前 Chrono 特性未提供 `Utc::now()`。改用项目已有的系统时间转换方式，并修正正常服务的路由挂载后，全目标全特性严格 Clippy 和格式检查通过；候选库脚本的 Python 语法检查通过。运行时预检、限流和数据恢复留待全量 Docker 验收。

### 旧账号创建时间（阶段 0189 历史记录）

调整测试顺序前已启动的独立 Docker 演练使用合成数据，将 0093 升至 0095，导入 ZIP 并重启重放。在 Chromium 的 1280px 与 390px 视口点击原页面的“全部历史”，均从 2020-01-01 发起请求，详情累计利润显示 `-2.00 points`。最初的浏览器断言遗漏了单位和固定小数位，修正断言后两种视口均通过。[浏览器演练](../scripts/check-account-origin.cjs)

固定上游 332 条 PostgreSQL 迁移生成合成源库。两次独立构建的候选库及恢复副本逐账号核对了微秒级创建时间。恢复后的利润列表保留源时间 `2020-02-28T23:59:59.123456Z`，详情按上海时区从 2 月 29 日取数，当天利润为 -0.0000000001。来源清单缺失账号的 409 契约修复后，最终 Rust 工作区 443 项通过、0 项失败。阶段性演练与最终全量验收分别记录。[迁移演练](../scripts/legacy_candidate_fixture.py)

### 归档利润明细与历史日汇总（阶段 0188）

`cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets -- -D warnings` 通过。`cargo test --workspace` 共 443 项通过、0 项失败，其中 HTTP 集成测试 310 项。

新增 Rust HTTP 契约测试：按旧 ID 读取、排除同名的其他源账号、只剩汇总的日期保留十位小数负利润、重叠日期按明细覆盖、列表与详情累计一致、来源清单不匹配拒绝查询。专项测试通过。[契约测试](../tests/auth_http/accounts.rs)

本地 Docker 用 0093 服务导出合成账号，在 0094 候选镜像导入 ZIP 并构造两天归档数据。旧汇总为 9 次请求的一天按明细重算为 1 次，另一天保留 2 次请求。重启并重放后，详情与列表累计仍为 3 次请求、13 个 token、利润 -2。命令为 `node scripts/check-account-origin.cjs sha256:7aee64696476982ab8f8fe5c880af30c3e74c07fe1481ca73751c3479270c0f9 easyapi-profit188:local --profit-history`。旧账号创建时间由演练直接设置，本轮未运行 PostgreSQL 快照到页面的全程演练或前端全量测试。[Docker 演练](../scripts/check-account-origin.cjs)

### 新绑定账号的归档订阅成本（阶段 0187）

Rust 格式检查、全目标严格 Clippy 及 `cargo test --workspace` 通过，442 项通过、0 项失败。绑定契约核对归档值 `9999999999.9999999999` 的完整整数单位、两个设置时间戳的微秒值，以及清空后跨回执重放的结果。[绑定测试](../tests/auth_http/accounts.rs)

本地 Docker 在合成候选库演练 0093→0094、逐账号导入，利润列表与详情均返回旧值 `12.2500000001`。原管理接口改为 `4.5` 后重放保留修改；清空后删除短期回执、重启并重放，两个接口均保持无成本字段。另用 Chromium 在 1280px、390px 打开原页面的成本编辑框，核对首次导入值和清空后的空输入。设置 Playwright 的 `NODE_PATH` 和浏览器路径 `CHROME_BIN` 后，以 `node scripts/check-account-origin.cjs sha256:7aee64696476982ab8f8fe5c880af30c3e74c07fe1481ca73751c3479270c0f9 easyapi-profit187:local --profit-cost --browser` 复验。未重跑前端全量测试。[Docker 演练](../scripts/check-account-origin.cjs)

### 账号迁移来源绑定（阶段 0186）

`cargo test --workspace` 共 442 项通过，0 项失败，包括 309 项 HTTP 集成测试和 83 项升级测试。`cargo fmt --all -- --check` 和 `cargo clippy --workspace --all-targets -- -D warnings` 均通过。

本地 Docker 用既有 0093 服务导出合成账号 ZIP，在独立目标卷从 0093 升至 0094 后，用目标导入命令读入 ZIP，核对源 UUID、新 UUID 和管理员账号详情。停机清除短期回执后重新启动，同一 ZIP 返回原 UUID，账号总数仍为 1。复验命令为 `node scripts/check-account-origin.cjs sha256:7aee64696476982ab8f8fe5c880af30c3e74c07fe1481ca73751c3479270c0f9 easyapi-origins186:local`。本轮以合成来源清单模拟已构建的候选库，利润页与真实旧库全程迁移仍待验证。[Docker 脚本](../scripts/check-account-origin.cjs)

Rust HTTP 契约测试核验了摘要错误返回 400、来源不符返回 409、无效账号连同同批有效代理一起回滚、同一源账号不同文件返回 409，以及持久重放后同一显式幂等键拒绝不同负载。已通过格式检查、严格 Clippy 和绑定专项测试。本轮前端没有改动，未重跑前端全量套件。[契约测试](../tests/auth_http/accounts.rs)

### 来源账号与原格式导出文件（阶段 0185）

`go test -count=1 scripts/account-export/main.go scripts/account-export/main_test.go` 通过。HTTP 样本覆盖同名账号、重复选择、缺失、跳过影子、十位小数字节保真、既有备份不覆盖和中途 403 后无部分输出。另使用阶段 0183 的 Rust 镜像运行两个本地 Docker 实例，源端启用 TOTP 与 step-up 后首次导出收到 403，完成同会话验证后成功。按清单逐个核对文件 SHA-256 并向目标实例提交原格式 JSON。两个同名账号的优先级 3、17 与各自源 ID 一致，目标 UUID 均为新分配。此次未直接运行完整的上游 Go 服务或使用生产备份，未改 Rust 服务、前端或 SQLite 结构，也未重跑其全量测试。[工具测试](../scripts/account-export/main_test.go)

### 账号导出选择与导入行位置（阶段 0184）

`python3 scripts/smoke-legacy-users.py ../EasySub2api --account-profit-contract` 在 Docker PostgreSQL 16 的固定上游 332 条迁移上通过。账号仓储按五个选择项读取，缺失和归档 ID 被排除，重复 ID 只出现一次；两个同名有效账号按首次出现的次序返回。此处验证的是原导出 handler 使用的仓储方法。

本地 Docker 独立卷使用阶段 0183 镜像运行目标侧脚本。三条同名输入的第二条因凭据为空失败，回执报告两条成功和错误行 #2。只读查询确认两个不同目标 UUID 对应同一批次的原始索引 0 和 2，管理员 API 读回优先级分别为 3 和 17。重启后重放同一包，回执、批次、行号及目标 UUID 均一致，新批次的行号重新从 0 开始。首次脚本以受保护的凭据字段比较失败，改用可见的合成优先级后通过。此次未写入源到目标的绑定，未重跑 Rust 或前端全量测试。[目标侧验收](../scripts/check-account-import-positions.cjs) · [源仓储验收](../scripts/legacy_account_profit_test.go)

### PostgreSQL 利润归档进入候选库（阶段 0183）

完整 Docker 迁移演练退出码为 0。Rust 格式检查、默认工作区严格 Clippy、启用 `legacy-postgres` 的迁移 CLI 严格 Clippy 均通过，`cargo test --workspace` 共 441 项通过。本阶段未改前端，未重跑前端套件。

在本地 Docker PostgreSQL 16 加载固定上游 332 条迁移，运行 `python3 scripts/smoke-legacy-users.py ../EasySub2api` 的候选构建及恢复对账。两条同名、同日记录分别属于 UUID 账号和数字 ID `42`，源收入 9999999999.0000000001、成本 9999999999.0000000002、利润 −0.0000000001。两次独立构建和一次备份恢复后读回原标识、名称快照、日期、请求数、token 数、三个金额与三个微秒时间。另逐字段核对数字 ID 的零成本设置、两个设置时间及源库标识和计数。源库摘要覆盖两个利润表。此次验收为迁移归档，原页面与目标账号绑定仍待实施。[演练断言](../scripts/legacy_candidate_fixture.py)

### 利润历史的账号归属预检（阶段 0182）

`python3 scripts/smoke-legacy-users.py ../EasySub2api --account-profit-contract` 在本地 Docker PostgreSQL 16 通过，加载 332 条固定上游迁移。源库设有同平台同名的归档账号和新账号、已改名账号、已不存在的 UUID 账号，以及使用旧数字文本 ID 的汇总和零成本设置。预检逐项核对 9 个已存账号日，其中 6 个快照名称匹配多个源账号，2 个非空快照名称与按原 ID 查得的当前名称不同，1 个账号日和 1 个成本设置使用数字 ID。多个条件可以同时命中同一行。查询仅输出聚合计数。本轮验证源库只读预检，未运行 SQLite 导入及前后端全量套件。[预检 SQL](../scripts/check-legacy-account-profit.sql) · [合成样本](../scripts/legacy_account_profit_test.go)

### 1001 个账号的利润分页与并发读取（阶段 0181）

`node scripts/check-account-profit-pool.cjs easyapi-profit180:local` 在本地 Docker 独立卷通过。原格式导入 1001 个账号，每个账号有一笔已结算的原生用量，以及八天前仅存汇总的一天。按 30 日利润降序遍历 11 页（每页上限 100），逐行核对账号、7 日利润、30 日及累计的收入、成本、利润、请求数和 token 总量，1001 个 ID 唯一。Team 筛选结果 501 个，末页只有预期账号。

一次完整运行的客户端测量为首请求 299 ms，后续十页 137 至 278 ms，Team 末页 70 ms。四个并发读取和一次成本写入合计约 605 ms，各读取耗时 136、268、410、605 ms。每个响应均与其返回的订阅成本一致；最终目标账号近 30 日利润从 1001 点变为 999 点，与另一账号同分并依名称移到第三位。这里覆盖合成数据和本机并发请求，尚未测生产数据分布、长期负载或容量上限。本阶段只新增验收脚本及文档，未重跑 Rust 和前端套件。[验收脚本](../scripts/check-account-profit-pool.cjs)

### 账号利润列表与原页面（阶段 0180）

最终代码通过 `cargo fmt --all -- --check`、严格 Clippy 和 `cargo test --workspace`，共 441 项通过。首次全量运行的代理探测测试超时，单项复测通过。随后全量测试发现临时版 0092 会清空不可解密历史账号的已有配额投影；改为成功解密后替换，v71 升级用例、完整工作区及两种视口的 Docker 演练均重新通过。

Rust 已实现管理员账号利润列表，HTTP 契约覆盖权限、无匹配结果、非法排序和页大小、精确收入跨页以及配额原始排序值和显示值。Docker 执行 `node scripts/check-account-profit-page.cjs easyapi-profit178:local easyapi-profit180:local`，从 0091 升级到 0092，已有账号的配额仍显示 38%。在 1280px 和 390px 两个视口从原列表设置成本并打开详情。合成收入为 13 点，用量成本为 4 美元；两次设置成本后，列表与弹窗的近 30 日利润分别为 4.5 点和 −2.5 点，累计利润均为 9 点。[HTTP 测试](../tests/auth_http/accounts.rs) · [浏览器验收](../scripts/check-account-profit-page.cjs)

首次 390px 验收中，表格滚到最右端后固定的平台、档位列仍遮挡操作按钮。在原页面 560px 以下断点取消列的横向固定后重新通过真实点击。已运行 `bash scripts/check-ui-scope.sh ../EasySub2api`、`pnpm typecheck` 和 `pnpm build`，均通过。前端 `pnpm test:run` 为 2191 项通过、76 项失败（319 个测试文件中 38 个失败）；利润页自身 3 项通过。整套前端仍有待修复的回归。[修改前](screenshots/account-profit-mobile-before.png) · [修改后](screenshots/account-profit-mobile-after.png)

### 账号利润列表排序和运行状态（阶段 0179）

本地运行 `python3 scripts/smoke-legacy-users.py ../EasySub2api --account-profit-contract` 通过。Docker PostgreSQL 16 加载固定上游 332 条迁移。以四个合成账号验证了 active、限流、临时禁调和停调筛选，其中同时限流和临时禁调的账号只出现在临时禁调结果；这四种结果行的 status 字段均为 active。平台、订阅档位和到期筛选可叠加。旧快照用量 98%、新鲜回退值 12% 的账号，在配额降序下排在 65% 的账号之前，接口分别显示 12% 和 65%。无原始配额的行位于最后，按名称稳定翻页。订阅成本为零的账号在升序和降序下均排在未设成本的账号前面。

另用 999999999.0000000001 和 999999999.0000000002 两笔已存汇总验证每页一条时的收入和利润排序，Go 返回的浮点值相同，PostgreSQL 仍将较低金额排在第一位。旧库迁移预检的全部计数也通过。本轮仅改契约和文档，未重跑 Rust 或前端套件。[上游数据库契约](../scripts/legacy_account_profit_test.go)

### 账号利润详情（阶段 0178）

最终代码通过 `cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets -- -D warnings` 和 `cargo test --workspace`（440 项通过）。本阶段未改前端，未重跑前端全量套件。

新增管理员利润详情 GET 契约，验证普通用户 403、归档账号 404、历史日期分页、空日补零、六个统计窗口读取实际金额，以及订阅成本只覆盖近 30 日利润。Docker 运行 `node scripts/check-account-profit-detail.cjs easyapi-profit176:local easyapi-profit178:local` 通过。从 0090 升级后核对两笔合成用量，负利润按日舍入为 −1.0000000001；删除部分明细后重算，删除全部明细并重启后与上次累计值相同。本地预览升级后健康检查通过。旧库日汇总导入、利润列表、浏览器弹窗尚待验收。[HTTP 测试](../tests/auth_http/accounts.rs) · [Docker 验证](../scripts/check-account-profit-detail.cjs)

### 历史利润在明细清理后的表现（阶段 0177）

`python3 scripts/smoke-legacy-users.py ../EasySub2api --account-profit-contract` 退出码 0。本地 Docker PostgreSQL 16 加载固定上游 332 条迁移。上海时区同一账号日删除部分请求后，重新读取详情用剩余明细覆盖旧汇总；全部删除后，列表和详情仍返回最后一次保存的汇总。另一个账号日收入为 0.0000000001，未舍入成本为 0.00000000005，两个金额与利润分别入库后均为 0.0000000001。用已舍入的收入减成本会丢失该日利润。[Go 契约](../scripts/legacy_account_profit_test.go)

在同一合成源库中运行只读预检并核对全部返回字段。8 个已存账号日里有 2 个仅存汇总、6 个同时有明细，其中 1 个请求数不同。另有 1 个账号日仅有明细。归档账号对应 5 个已存账号日，找不到所属账号的日汇总和成本设置各 1 条。本阶段未改 Rust、SQLite 或前端，未重跑其全量套件。[预检 SQL](../scripts/check-legacy-account-profit.sql)

### 账号利润设置（阶段 0176）

最终代码通过 `cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets -- -D warnings` 和 `cargo test --workspace`（439 项通过）。最终镜像 `easyapi-profit176:local` 的独立卷升级及重启演练通过。本轮未改前端，未重跑前端套件。

管理员通过原 `PUT /api/v1/admin/accounts/{id}/profit-settings` 保存或清空订阅成本。HTTP 契约覆盖非管理员 403、零值、十位小数舍入、负值、错误类型、越界失败保留旧值、三种清空输入，以及软删除后先返回 404 并保留此前成本。Docker 使用 0089 镜像创建合成账号和独立卷，新镜像启动并迁移到 0090，保存 25.5 后重启，直接用只读 SQLite 连接对账为 255000000000 个最小单位，清空后表内无记录。两个利润读取接口、页面操作、源库历史成本迁入仍待验收。[HTTP 契约](../tests/auth_http/accounts.rs) · [Docker 演练](../scripts/check-account-profit-settings.cjs)

### 账号利润的上游契约（阶段 0175）

本地运行 `python3 scripts/smoke-legacy-users.py ../EasySub2api --account-profit-contract`，退出码 0。独立 Docker PostgreSQL 16 应用固定上游 332 条迁移。Go 仓储读取按上海时区午夜写入的合成用量，覆盖今天及往前第 6、7、29、30 日。验证今日、本周、本月、近 7 日、近 30 日、累计金额和四种 token 合计，以及空白日期补零、日期倒序和跨页结束。成本覆盖和回退均有非零输入。30 日收入 22、用量成本 10.5；设置订阅成本 25.5 后列表与详情利润均为 −3.5；清除后恢复 11.5。验证大小写无关搜索、按利润排序后分页、归档后的列表排除和账号查找失败。底层利润仓储仍能读取归档历史。此处验证上游数据库行为，Rust 三个 HTTP 接口及桌面和手机页面仍待验收。[合成契约](../scripts/legacy_account_profit_test.go)

### 订阅档位的跨页批量操作和导出（阶段 0174）

本地 Docker 使用 `easyapi-tiers173:local` 运行 `node scripts/check-account-tier-actions.cjs easyapi-tiers173:local`，退出码 0。独立卷中导入 1001 个 Team Plus 账号及一个 Pro 对照账号。1280px 视口从档位下拉框筛选并跨页全选，禁用调度请求的 ID 和成功 ID 集合均与预期 1001 项相同。390px 视口通过“更新账号”按同一档位将优先级设为 19，核对请求使用筛选条件、全部目标成功。随后在无勾选状态从原菜单下载 JSON，核对档位查询参数、文件中所有名称及优先级。重启后分页核对这 1001 个账号的调度和优先级，对照账号仍启用调度且优先级为 3。[浏览器验收](../scripts/check-account-tier-actions.cjs)

本阶段仅增加验收脚本及文档，未重跑 Rust 或前端全量套件，未运行生产数据迁移。

### 账号订阅档位汇总及筛选（阶段 0173）

最终代码执行 `cargo test --workspace` 退出码 0，438 项通过，含 305 项 HTTP 集成测试。固定上游方法与路径清点为默认 227/759，各配置合计 231/759，剩余 528 项。

新 HTTP 用例在接入前未取得档位汇总。接入后验证普通用户 403、按平台计数、未知档位、跨平台合并以及筛选后分页。升级用例将含加密账号和影子账号的临时库恢复为 0088 表结构，启动 0089 后两者回填为 team_plus；重开数据库保留各自已保存的不同档位。[HTTP 与升级用例](../tests/auth_http/accounts.rs)

使用最终 Docker 镜像 `easyapi-tiers173:local` 执行固定 Go 文件往返浏览器演练，390px 和 1280px 均验证筛选后的请求总数和实际可见账号。预览升级及重启后的健康检查通过。已运行 Rust 格式检查及严格 Clippy。本轮未改前端，未重跑前端全量套件；按档位批量修改与导出的细分场景及利润页数据仍待测试。[浏览器断言](../scripts/check-proxy-export.cjs)

### 含订阅档位的原账号管理文件（阶段 0172）

运行 `python3 scripts/check-proxy-wire.py ../EasySub2api easyapi-orders170:local`，本地 Docker 与 Chromium 演练退出码 0。固定 Go 导出器接收一条绑定代理的 API Key 账号、一条 OAuth 父账号及一条 Spark 影子，输出两条账号和 `skipped_shadows=1`。父账号保留原始 `credentials.plan_type` 和 `extra.subscription_tier`，文件无顶层 `subscription_tier`。在独立卷的 390px 原账号管理页面导入，实测新增两条、复用一个代理。重启后通过管理员接口复导，逐字段比较两条账号，缺省倍率按上游默认值 1 对账。断言仅报告字段名。此次未修改服务和前端，未重跑全量套件。[Go 导出样本](../scripts/legacy_proxy_wire_test.go) · [浏览器验收](../scripts/check-proxy-export.cjs)

### 账号管理的订阅档位筛选（阶段 0171，上游契约）

本地 Docker 分别执行 `python3 scripts/smoke-legacy-users.py ../EasySub2api --account-tier-contract` 和 `--user-purge-contract`，两个独立的 PostgreSQL 16 库均应用固定上游 332 条迁移，两个 Go 仓储测试退出码均为 0。档位用例以六条合成账号核对空列表、未知档位在前、跨平台合并、按平台计数、归档排除、Grok 新旧观察、影子继承以及标签和字段。父账号仅更新 credentials 时，父子档位分别为 pro 和 team_plus；同时更新 credentials 与 subscription_tier 时，两者变为 enterprise。该行为在固定上游实际执行。此次仅改演练脚本与报告，未重跑 Rust 和前端套件。[Go 契约](../scripts/legacy_account_tier_test.go)

### 订单历史操作人与永久删除（阶段 0170）

Rust 格式检查和严格 Clippy 通过，默认工作区 435 项测试通过，含 303 项 HTTP 集成和 83 项升级测试。另行启用 `legacy-postgres` 执行新增的跨用户订单 HTTP 用例，通过。

0087 升级用例先清理用户自己的等级分配，确认其在他人订单上的事件仍阻止删除；执行 0088 后可以删除，归档与取消保留相同操作人，钱包释放金额为 4，库存冻结数为 0，外键检查无异常。带 `legacy-postgres` 的 HTTP 用例使用另一名管理员执行降级和删除，重开服务存储后原所有者查询已归档订单返回 404，两个操作人 ID 和释放后的库存均正确。[升级测试](../tests/session_upgrade.rs) · [HTTP 测试](../tests/auth_http/payment_orders.rs)

本地 Docker 镜像 `easyapi-orders170:local` 已升级预览库，启动和容器重启后 `/health` 均返回 `{"status":"ok"}`。本阶段未改前端，未重跑浏览器或 PostgreSQL 全量迁移演练。

### 退款申请人历史归属（阶段 0169）

本地 Docker 运行 `python3 scripts/smoke-legacy-users.py ../EasySub2api --candidate-image easyapi-refund169:local`，退出码 0。固定上游 PostgreSQL 中两笔退款只有一笔有申请人。SQLite 候选库与恢复副本按 ID 逐字段对账；永久删除该申请人并重启后，他人退款仍保留原 UUID 和金额，旧会话失效。首次镜像构建遇到内存不足，分阶段构建成功；首次版本预检拦下旧迁移工具，启用 `legacy-postgres` 重建后通过。导入工具专项严格 Clippy 通过。本阶段未修改前端，未重跑前端套件。[字段对账](../scripts/legacy_hold_fixture.py) · [删除后核对](../scripts/legacy_candidate_fixture.py)

在 0086 库写入 1.23 的退款后，新用例首先复现缺少 `requested_by` 列。增加 0087 后，该行保留金额，申请人为 NULL。`cargo fmt --all -- --check`、严格 Clippy 和 Rust 工作区 434 项测试通过，含 82 项数据库升级、303 项 HTTP 集成测试。[升级测试](../tests/session_upgrade.rs)

### 迁入用户永久删除与账务隔离（阶段 0168）

本地 Docker 执行 `python3 scripts/smoke-legacy-users.py ../EasySub2api --user-purge-contract`，退出码 0。固定上游 PostgreSQL 16 应用 332 条迁移。两名合成用户各有一笔金额 4.12 的订阅订单、两条订单审计和一笔金额 1.23 的退款，两笔退款的申请人均指向目标用户。外键阻止删除时，目标记录逐项保留；解除测试约束后目标订单及关联记录消失，另一用户的订单、两条审计、退款金额和原申请人 ID 保留。[Go 测试](../scripts/legacy_user_purge_test.go)

另跑 `python3 scripts/smoke-legacy-users.py ../EasySub2api --candidate-image easyapi-local-preview-easyapi:latest`，退出码 0。在迁入库的恢复副本上，通过管理员 API 永久删除拥有历史用量、17 笔钱包流水、冻结记录和已归档订单的普通用户。服务重启后旧会话返回 401，管理员按 ID 查询返回 404。对比删除前后的备份，钱包、冻结款、流水、个人 Key、历史用量和订单表仅移除了目标用户及其订单审计，其他用户的退款行完整保留，外键检查通过。测试数据均为合成数据。本次仅修改验收脚本及文档，未重跑 Rust 和前端全量套件。[SQLite 对账](../scripts/legacy_candidate_fixture.py)

### 批量永久删除的二次认证（阶段 0167）

修复前，原用户管理页收到 403 后无法打开验证码弹窗。修复后，在新建的本地 Docker 库勾选普通用户和当前管理员，1280px 视口取消验证后两项仍被选中，普通用户原会话可用。390px 视口完成验证后，普通用户的三次删除响应依次为 403、403、200；管理员为 403、403、400，仍保留勾选。重启后已删用户的旧会话失效。普通单删、批删及单删二次认证的 Docker 回归均通过。[修复前](screenshots/bulk-purge-step-up-before.png) · [修复后](screenshots/bulk-purge-step-up-after.png) · [浏览器断言](../scripts/check-user-purge-step-up.cjs)

类型检查、生产构建及 UI 范围检查通过。全量 Vitest 在增加两个混合结果用例前运行，2189/2265 通过，76 项失败，分布在 38 个文件。随后定向执行用户管理页全部六个用例，6/6 通过，覆盖同批出现已成功、普通失败和需验证结果时的取消和选择性重试。本阶段未修改 Rust，未重跑 Rust 工作区测试。[页面用例](https://github.com/AsukaCC/EasySub2api/blob/895bbb145330b837e5bee817749dda7a13326dac/frontend/src/views/admin/__tests__/UsersView.spec.ts)

### 单条永久删除的 TOTP 挑战（阶段 0166）

Docker 的 `--user-purge-step-up` 首次在后端返回 403 后等不到验证码弹窗。用户管理页接入现有 TOTP 控件后，1280px 视口取消挑战，目标用户的原会话仍能访问个人资料；390px 视口再次提交并输入合成验证器生成的六位码，验证和重试均返回 200。该用户的删除响应依次为 403、403、200；重启后旧会话返回 401。另跑 `--user-purge`，两种宽度下的普通单删及批量失败重试通过。[修改前](screenshots/user-purge-step-up-before.png) · [修改后](screenshots/user-purge-step-up-after.png) · [验收脚本](../scripts/check-user-purge-step-up.cjs)

前端类型检查、生产构建和 UI 范围检查通过。全量 Vitest 共 2265 项，2189 项通过、76 项失败，涉及 38 个文件。本轮未修改 Rust，也未重跑 Rust 工作区测试。

### 批量删除部分失败后重试（阶段 0165）

本地 Docker 执行 `python3 scripts/smoke-setup.py --user-purge`，退出码 0。1280px 和 390px 视口各选四名用户。实测每名用户首次各收到一个 DELETE 请求，三名普通用户从列表移除，管理员返回 400 和 ADMIN_DELETE_FORBIDDEN，刷新后仍被勾选。通过管理员接口将其角色改为普通用户，再次点击批量删除只发出一个针对该用户的 DELETE 请求，成功后选择栏消失。重启服务并按 ID 查询（含归档），八名批量测试用户均返回 404。原单用户删除同时通过回归。[浏览器断言](../scripts/check-user-purge.cjs) · [重启后核对](../scripts/smoke-setup.py)

本轮仅修改验收脚本和报告，未重跑 Rust 或前端全量测试。最近结果分别为 Rust 433 项通过，前端 2189/2265。

### 管理员永久删除新建用户（阶段 0164）

最终版本的 Rust 格式检查、严格 Clippy 和工作区 433 项测试全部通过，其中包含 303 项 HTTP 集成测试和 81 项数据库升级测试。

本地执行 `python3 scripts/smoke-setup.py --user-purge`。桌面 1280px、手机 390px 均通过原操作菜单和危险操作确认弹窗删除创建过 Key 的合成用户。普通用户调用返回 403，删除返回 permanently_deleted；重启后两名用户原会话均返回 401，归档恢复均返回 404，管理员仍可访问。首次只读容器在最终 DELETE 上出现 SQLite 磁盘 I/O 错误；镜像设置 `SQLITE_TMPDIR=/data` 后用新卷复测通过。[浏览器回归](../scripts/check-user-purge.cjs) · [Docker 演练](../scripts/smoke-setup.py)

HTTP 契约覆盖二次验证未绑定时拒绝、保护管理员、最后一步失败后的回滚、旧会话和其他用户用量隔离。尚待验证已绑定二次认证的实际挑战、批量删除混合结果、迁入用户复杂账务和跨用户操作人引用。Vue 沿用原版；最近前端全量为 2189/2265。[契约测试](../tests/auth_http/user_grants.rs)

### 用户永久删除的固定上游存储契约（阶段 0163）

运行 `python3 scripts/smoke-legacy-users.py ../EasySub2api --user-purge-contract`，本地 Docker 用 332 条固定上游迁移初始化 PostgreSQL 16，Go 测试调用上游 `PermanentlyDeleteUser`。两个合成用户各有余额、一个 Key、一次 1.25 的用量、一条订阅、一个等级分配和一条分组审计记录。在目标用户上添加阻止删除的外键，实际收到 PostgreSQL 23503，核对该用户及其关联记录均在。移除测试外键后删除成功，仅返回目标用户 ID 和一把待失效 Key；二次查询逐表确认目标记录消失，另一名用户记录完整。再次删除目标得到 `ErrUserNotFound`。[Go 契约测试](../scripts/legacy_user_purge_test.go)

本轮验证固定上游数据库语义。Rust 永久删除、管理员二次验证、已登录会话失效、账务记录清理和浏览器批量删除仍待验证。阶段 0162 的 Rust 工作区结果为 432 项通过，前端最近一次全量为 2189/2265。

### 管理员查询用户当前分钟 RPM（阶段 0162）

Rust 格式、严格 Clippy、302 项 HTTP 集成测试和 81 项数据库升级测试通过。新增契约验证匿名、普通用户及合规确认权限、非法 ID、归档用户、无主分组返回 null、前 1000 把未删除 Key 中的主分组去重与排序、当前分钟计数及过期计数归零。个人显式零限额保留 override 来源。[HTTP 测试](../tests/auth_http/admin_user_keys.rs)

本地 Docker 执行 `python3 scripts/smoke-setup.py --group-rpm`。1280px 和 390px 视口均通过原 RPM 覆盖弹窗修改、保存和重开回归。状态接口分别读到覆盖 8、重启后的覆盖 0、清除覆盖并再次重启后的分组默认 0。非零分钟用量通过 HTTP 集成测试中的计数记录验证。未重跑旧 PostgreSQL 迁移或前端全量测试；最近一次前端结果为 2189/2265。旧 Redis 分钟计数交接和受限管理员密钥权限未验证。[Docker 断言](../scripts/smoke-setup.py)

### 旧库用户等级资料与备份恢复（阶段 0161）

Python 语法检查通过。本地执行 `python3 scripts/smoke-legacy-users.py ../EasySub2api --candidate-image easyapi-local-preview-easyapi:latest`，退出码 0。使用固定上游的 332 条迁移建立合成 PostgreSQL 库，按 API 的计算时间从源库独立求和并读取规则与档位。首次候选库和恢复副本均返回两名用户的有序资料；逐项核对规则 ID、档位顺序、门槛、倍率、档位创建与更新时间、七天及规则窗口起点、消费与当前档位。普通用户请求均返回 403。[对账逻辑](../scripts/legacy_access_fixture.py) · [候选与恢复流程](../scripts/legacy_candidate_fixture.py)

本轮仅修改演练脚本和记录。Rust 工作区最近一次全量为阶段 0160 的 431 项通过，前端最近一次全量为阶段 0159 的 2189/2265。受限管理员密钥权限尚待验收。

### 批量查询用户等级资料（阶段 0160）

Rust 格式和严格 Clippy 通过。301 项 HTTP 集成测试与 81 项数据库升级测试通过。新增用例覆盖普通用户拒绝、输入数量与 UUID 校验、去重顺序、缺失用户整批失败、七天与十四天窗口、先累加再舍入、档位与倍率以及共同计算时刻。[HTTP 测试](../tests/auth_http/user_levels.rs)

本地 Docker 执行 `python3 scripts/smoke-setup.py --user-levels`。原等级规则页面完成桌面与手机回归，重启后批量接口返回的用户分配和规则档位与管理员规则查询一致。批量请求本身通过 HTTP 验证。固定上游的 Vue 组件中未找到对该批量方法的调用；本轮没有改动 Vue，最近全量前端测试仍为 2189/2265。受限管理员密钥权限和旧 PostgreSQL 导入后的等级资料尚待验证。[Docker 断言](../scripts/smoke-setup.py)

### 用户管理页替换专属分组（阶段 0159）

Rust 格式、严格 Clippy、工作区 430 项测试通过，其中包含 300 项 HTTP 集成测试和 81 项数据库升级测试。新增契约验证普通用户拒绝访问、目标分组校验、主次分组替换、顺序与重复项保留、其他用户隔离、重试计数归零及最后一步失败后的事务回滚。[契约测试](../tests/auth_http/user_grants.rs)

本地运行 `python3 scripts/smoke-setup.py --replace-user-group`。首次桌面实测发现下一行表格单元格遮挡展开的菜单。仅调整用户分组单元格的展开样式后，1280px 与 390px 视口均可点击原菜单、选择新分组、确认并刷新列表。两次操作各迁移一把 Key，容器重启后核对用户授权、Key 主分组和有序列表均通过。[修改前](screenshots/user-replacement-before.png) · [修改后](screenshots/user-replacement-after.png) · [浏览器测试](../scripts/check-user-group-replacement.cjs)

前端类型检查、生产构建和用户管理页 4 项单元测试通过。全量 Vitest 共 2265 项，2189 项通过、76 项失败，涉及 38 个文件；通过和失败总数与阶段 0147 一致。UI 范围检查确认 98 个上游视图和 247 个组件文件全部存在。受限管理员密钥权限仍待验收，本轮未复跑旧库迁移。

### 管理员按用户查询订阅（阶段 0158）

Rust 格式检查、严格 Clippy 和默认工作区测试均通过。429 项中包含 299 项 HTTP 集成及 81 项数据库升级测试。新增契约覆盖非法 UUID、空数组、权限和合规确认、忽略分页与状态筛选、排除撤销记录及嵌套资料范围。UI 范围检查确认 98 个视图与 247 个组件均在；未复跑前端全量，最近一次为 2189/2265。[测试用例](../tests/auth_http/admin_subscription_list.rs)

本地 Docker 运行 `python3 scripts/smoke-setup.py --admin-subscriptions-browser`，退出码 0。强停重启后，普通用户访问用户订阅管理接口返回 403。管理员传入 `page_size=1` 仍依次读到有效、过期两条记录，逐项与分组查询核对，用户查询省略嵌套用户资料。原订阅管理总表另在桌面与手机视口完成撤销和恢复等操作回归。此轮未修改 Vue，受限管理员密钥的字段裁剪仍待验收。[Docker 断言](../scripts/smoke-setup.py)

### 按分组查询订阅（阶段 0157）

Rust 格式检查、严格 Clippy 及默认工作区测试通过。428 项中含 298 项 HTTP 集成和 81 项数据库升级测试。分组查询契约另验证普通用户拒绝、管理员合规确认、非法 UUID、空组零页、撤销记录排除、分页顺序和分配人字段。UI 范围检查确认上游 98 个视图和 247 个组件均存在。[HTTP 契约](../tests/auth_http/admin_subscription_list.rs)

运行 `python3 scripts/smoke-setup.py --admin-subscriptions-browser` 退出码 0。服务强停重启后，用普通用户访问两个分组订阅列表均返回 403；管理员分页读取一条过期和一条有效订阅，返回字段与管理总表相符，分组端点省略分配人资料。另在原订阅管理页用 1280px 桌面和 390px 手机视口验收撤销、恢复和批量操作。分组端点通过 HTTP 直接验收。没有修改 Vue 或复跑前端全量，最近一次为 2189/2265 项通过。受限管理员密钥的字段裁剪尚待验证。[Docker 演练](../scripts/smoke-setup.py)

### 管理员查询分组中的个人 API Key（阶段 0156）

格式检查、严格 Clippy 和默认工作区测试通过。427 项中含 297 项 HTTP 集成及 81 项数据库升级测试。本地 Docker 运行 `python3 scripts/smoke-legacy-users.py ../EasySub2api --candidate-image easyapi-group-keys156:local --admin-user-keys --ordered-key-groups` 退出码 0。首次候选与恢复后的管理员会话均在主分组、次要分组读到原 Key，普通用户访问均收到 403。

新增 HTTP 契约测试覆盖未登录、普通用户、无效组 ID、无匹配记录、两名所有者、次要分组匹配、ID 降序分页、已归档 Key 排除以及嵌套用户字段。测试通过原删除接口归档 Key，再核对分页总数和条目。固定 Vue 客户端只找到此方法的定义和导出，此轮未做浏览器操作或前端全量测试。管理员读取所用的密钥明文仅在授权响应与合成夹具的内存断言中使用。[权限和分页测试](../tests/auth_http/admin_groups.rs) · [迁入数据断言](../scripts/legacy_key_fixture.py)

### 分组管理页容量（阶段 0155）

Rust 格式检查、严格 Clippy 和默认工作区测试全部通过。工作区 426 项，其中 HTTP 集成 296 项、数据库升级 81 项。已付费消息请求在模拟供应商处等待时，容量查询读回并发 1/2，与同时读取的账号当前并发一致。[网关在途请求断言](../tests/auth_http/messages.rs)

`python3 scripts/smoke-setup.py --group-usage` 退出码 0。原桌面和手机页面均从 Rust 接口读取已导入账号的容量，三行分别显示 0/7、0/3、0/23，同时复验了今日、昨日与累计扣费。服务端定向测试通过共享账号、空组、关闭分组、暂停调度、三种冷却及到期后的自动暂停策略。源服务的会话和 RPM 缓存可选，此轮验收了缺席时的零值；真实 OAuth 负载的非零用量仍待验收。UI 范围检查通过，上游 98 个视图与 247 个组件均在。未改 Vue，前端全量最近为 2189/2265。[契约测试](../tests/auth_http/admin_groups.rs) · [页面脚本](../scripts/check-group-usage.cjs)

### 创建分组时查询 Live 能力（阶段 0154）

`cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets -- -D warnings` 和 `cargo test --workspace` 均通过。默认工作区 425 项，其中 HTTP 集成 295 项、升级 81 项。宿主机执行了管理员查询与权限测试；Linux Docker 对照精确的未支持响应。macOS 正反两类安装环境及 Intel 分支尚未逐一演练。

运行 `python3 scripts/smoke-setup.py --group-live`，本地临时 Compose 项目退出码 0。原分组页在 1280px 和 390px 均发出 GET 并取得 HTTP 200、`supported:false` 及上游 Linux 原因文本。新建 OpenAI 分组时，分别验证取消后开关关闭、确认后草稿开启，两个视口均未发出分组写请求。UI 范围检查通过，98 个视图和 247 个组件均存在。未改 Vue，前端全量最近结果为 2189/2265；实际 Live 会话和平台证明生成仍待独立验收。[浏览器断言](../scripts/check-group-live.cjs) · [权限与响应契约](../tests/auth_http/admin_groups.rs)

### 分组动态倍率摘要（阶段 0153）

`cargo test --workspace` 退出码 0，424 项通过，其中 HTTP 集成 294 项、数据库升级 81 项。格式检查与全特性严格 Clippy 通过。新契约测试先复现缺失路由，再验证未登录、普通用户、非法 UUID、归档分组、空数组、规则顺序和五种状态，以及 UTC 输出、旧倍率别名、个人额度优先级和八位小数舍入。旧候选缺少等级信息时返回 503。[契约测试](../tests/auth_http/admin_groups.rs)

本地 `python3 scripts/smoke-legacy-users.py ../EasySub2api --candidate-image easyapi-rates153:local` 退出码 0。在候选库和备份恢复副本分别核对两条规则，结果为 active 和 legacy，两条个人额度均为 10，折扣为 0.75。此轮没有浏览器操作或 Vue 改动，前端全量沿用阶段 0147 的 2189/2265。请求恰好到达起止纳秒的边界仍待独立定时测试。[迁移断言](../scripts/legacy_candidate_fixture.py)

### 旧分组倍率写入及清空（阶段 0152）

Rust 格式检查和严格 Clippy 均通过。`cargo test --workspace` 退出码 0，423 项全部通过，其中库测试 40 项、HTTP 集成 293 项、备份 1 项、升级 81 项、安装 2 项、钱包扣款 6 项。Docker RPM 演练退出码 0。此次未修改 Vue，前端全量最近一次为阶段 0147 的 2189/2265 项通过；旧 PostgreSQL 迁移演练最近一次为阶段 0149。重复 JSON 字段及畸形 JSON 的逐字错误消息仍待核对。

先用契约测试复现旧写入口缺失。Rust 实现覆盖未登录、普通用户、非法分组 UUID、缺失或错误类型的 entries、空数组以及有效请求的停用响应。Docker 运行 `python3 scripts/smoke-setup.py --group-rpm`，有效 PUT 和 DELETE 均返回 HTTP 400 和 `USER_GROUP_RATE_DEPRECATED`，每次请求后均读回倍率 0.1234 和 RPM 8。原 RPM 弹窗在两个视口继续通过保存、搜索、撤销和清空演练。[契约测试](../tests/auth_http/admin_groups.rs) · [Docker 验收](../scripts/smoke-setup.py)

### RPM 弹窗用户搜索、新增与清空（阶段 0151）

运行 `python3 scripts/smoke-setup.py --group-rpm`，退出码 0。1280px 桌面点击和 390px 手机触摸均按邮箱搜索同一个合成用户，断言搜索结果 UUID 唯一匹配；添加 23 后撤销，未发出 RPM 写请求。再次添加并保存后重开显示 23，点击「清空全部」立即清空。每个视口精确观察到一次 PUT 和一次 DELETE。第二次重启后通过只读 SQLite 核查该组仅余原管理员的历史倍率 0.1234，RPM 为 NULL，新增行对应的用户仍存在。此次仅修改验收脚本与文档。Rust、前端全量及旧 PostgreSQL 演练分别沿用阶段 0150、0147、0149 的结果。[页面断言](../scripts/check-group-rpm.cjs) · [重启及数据库断言](../scripts/smoke-setup.py)

### 分组 RPM 覆盖（阶段 0150）

最终运行 `cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace` 均通过。默认工作区共 422 项，其中 HTTP 集成测试 292 项。保留本地镜像 `easyapi-rpm150:local`。本轮未修改 Vue 或 SQLite 架构，未复跑前端全量（最近 2189/2265 项通过）或旧 PostgreSQL 迁移演练（最近一次为阶段 0149）。

运行 `python3 scripts/smoke-setup.py --group-rpm`，在两个视口分别使用鼠标及触摸操作原分组行按钮、修改、保存和重开。桌面显示 17，手机显示 0；容器重启后 0 和倍率 0.1234 均保留，DELETE 后该行仍有倍率且省略 RPM。HTTP 契约测试验证普通用户拒绝、缺少迁移状态、重复用户末项生效、负数拒绝、外键错误后整批回滚。token 计数请求验证专属上限返回分组 429，设为 0 后用户上限仍返回用户 429。[浏览器操作](../scripts/check-group-rpm.cjs) · [管理端契约](../tests/auth_http/admin_groups.rs) · [网关回归](../tests/auth_http/count_tokens.rs)

### 原分组页今日、昨日和累计实际扣费（阶段 0149）

Rust 格式检查、严格 Clippy 和默认工作区测试 421/421 项通过，其中 HTTP 集成 291 项、升级测试 81 项。用 `python3 scripts/smoke-setup.py --group-usage` 运行原页面，桌面 1280px、手机 390px 分别显示 1.25、2.50、7.75 积分。历史夹具将原始费用设为 99，页面仅累计实际扣费。迁入用例覆盖十位小数、发布边界两侧、时区不一致、旧候选库未记录汇总状态和普通用户权限。未重跑前端全量，最近为 2189/2265 项通过。[接口测试](../tests/auth_http/admin_groups.rs) · [浏览器验收](../scripts/check-group-usage.cjs)

### 管理端单分组统计（阶段 0148）

Docker 旧用户演练通过候选库对 PostgreSQL、恢复副本对备份前快照的两次逐组核对。首次把演练中新建个人 Key 后的统计直接与原库比较，现存数量产生差异。调整对账时间后完整复跑退出码为 0。[迁移记录](migration-report.md)

新增 `GET /api/v1/admin/groups/{id}/stats`。测试先复现路由缺失，接入后覆盖未登录、非管理员、非法 ID、已删除分组及缺少可信用量来源。三条原生已结算请求的原始费用合计 3.75，其中一个 Key 删除后，现存 Key 数为 2，活跃数为 1，历史请求仍为 3。迁入记录按十位小数核对原始费用。[契约测试](../tests/auth_http/admin_groups.rs)

`cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace` 通过。默认工作区 419 项通过，其中 290 项为 HTTP 集成测试。构建本地镜像 `easyapi-stats148:local`，运行 `python3 scripts/smoke-setup.py` 通过。Docker 新装验证统计请求从匿名 401、管理员确认前 423 到确认后返回四个零值。本轮未改前端或数据库，未跑浏览器，最近前端全量 2189/2265 项通过。[Docker 演练](../scripts/smoke-setup.py)

### UUID 复制请求与跨实例账号导入（阶段 0147）

固定上游使用 UUID。渠道监控客户端把管理员、资源及请求三个 UUID 拼入请求头，生成 136 字节的键，超过 Go 服务的 128 字节上限。现在新键包含操作名和请求随机数，浏览器仍按管理员、资源隔离缓存，可替换此前保存的超长键。分组复制键符合上限。两组测试覆盖超时重试、刷新恢复、跨管理员隔离和无法解析当前用户。分组筛选断言覆盖 UUID 与四种禁用标题的唯一性。原三文件先复现 8 项失败，修改后 17/17 通过。

前端运行 `pnpm typecheck`、`pnpm build` 通过。`pnpm test:run --minWorkers=1 --maxWorkers=3` 共 2265 项，2189 项通过，38 个文件中仍有 76 项失败。渠道监控旧页面用例仍待核对，本阶段只验证了客户端请求，Rust 渠道监控复制接口尚未接入。

构建本地镜像 `easyapi-uuid147:local`。运行 `python3 scripts/smoke-setup.py` 初次在新实例导入收到 423，补上对目标实例确认流程的断言后，完整脚本退出 0，覆盖安装、登录、账号和代理导入重放、快照恢复、重启、TOTP 和跨实例导出对账。本阶段未改 Rust 或数据库，未重跑 Rust 全量、旧 PostgreSQL 或桌面与手机浏览器验收。[Docker 演练](../scripts/smoke-setup.py)

### 旧用户迁移和原账号文件复验（阶段 0146）

用 `cargo build --locked --features legacy-postgres --bin easyapi --bin easyapi-users` 构建本机演练工具。以下两条命令在本机 Docker 上均返回 0，使用隔离卷和合成用户。第一条核对候选库与恢复库的密码、二次认证、个人 Key、逐日用量、支付及钱包历史，并检查迁移冲突和回滚。第二条用固定 Go 导出器与原页面验证代理包和上游账号包的再导入、重跑和重启后读取。

```sh
python3 scripts/smoke-legacy-users.py ../EasySub2api --candidate-image easyapi-gemini145:local --admin-user-keys --ordered-key-groups
python3 scripts/check-proxy-wire.py ../EasySub2api easyapi-gemini145:local
```

本轮运行账号文件验收所需的 Chrome 和 Playwright，旧用户演练通过 HTTP 和数据库对账。未重跑前端全量或默认配置 Rust 全量，最近结果分别为 2180/2264 和 418/418 项通过。[候选库断言](../scripts/legacy_candidate_fixture.py) · [原页面文件验收](../scripts/check-proxy-export.cjs)

### Gemini API Key 模型目录（阶段 0145）

Rust 格式检查和 Clippy 严格检查通过。默认配置的全工作区测试共 418 项通过、0 项失败，其中 HTTP 集成测试 289 项。

旧镜像已有账号手动同步返回 501。使用镜像 `easyapi-gemini145:local`，1280px 桌面和 390px 手机均从原新建及编辑表单完成同步，显示 `gemini-fixture`。模拟供应商核对 `x-goog-api-key`、路径 `/google/v1beta/models`，同时拒绝 Bearer 及不适用于 Gemini 的覆写头。六次有效请求覆盖基础地址、带尾斜杠的版本路径和完整目录路径。非法地址返回 Gemini 专用 400 提示；供应商仅返回模型名时，预览返回能力不完整警告。既有 OpenAI 预览和手动同步回归通过。未使用真实供应商，未重跑旧 PostgreSQL 迁移及前端全量，最近前端全量为 2180/2264 项通过。[Docker 验收](../scripts/check-account-model-discovery.cjs)

### 在原编辑弹窗刷新 OpenAI 模型目录（阶段 0144）

默认配置的 Rust 全工作区测试 418 项通过、0 项失败，其中 HTTP 集成测试 289 项。格式检查及 Clippy 严格检查通过。Docker 中普通用户直调已有账号的同步接口返回 403；供应商没有收到这次请求。

旧镜像点击同步返回 404。新镜像 `easyapi-sync144:local` 在 1280px 桌面和 390px 手机分别从编辑弹窗同步同一已导入账号。第二次供应商响应缺少上下文长度，保留了先前的 12345；同时发现新模型并返回部分能力警告。第三次供应商返回 503 时接口返回 502，随后普通查询仍返回上一次的两个模型。第四次 404 时采用配置目标，恢复后的第五次同步仍继承原上下文长度。两次页面同步及三次接口同步合计五次供应商请求。此次使用本地合成数据；前端全量沿用最近的 2180/2264 项通过，未重跑旧 PostgreSQL 演练。[浏览器与供应商验收](../scripts/check-account-model-discovery.cjs)

### 新建 OpenAI 账号时预览模型（阶段 0143）

Rust 格式检查和 Clippy 严格检查通过，默认配置的工作区测试共 418 项通过、0 项失败，其中 HTTP 集成测试 289 项。

本地镜像 `easyapi-preview143:local` 在 1280px 桌面和 390px 手机均通过原新建表单的模型同步。每次以合成 API Key 查询模拟供应商一次，核对模型 ID、名称、上下文 32000、最大输出 2048、文本和图像输入及显式关闭推理。两次均看到草稿模型，关闭后账号数相同。另验 HTTP 503 转为 502，HTTP 404 与草稿映射并存时返回目标模型和能力不完整警告。普通用户、非法地址及错误脱敏由 Rust 契约测试覆盖。第三方能力补全及真实供应商未验收。本轮未重跑前端全量与旧 PostgreSQL 迁移；最近前端全量为 2180/2264 项通过。[浏览器验收](../scripts/check-account-model-discovery.cjs) · [接口测试](../tests/auth_http/accounts.rs)

### 并发模型目录失败和客户端中断（阶段 0142）

默认配置 `cargo test --workspace` 共 417 项通过、0 项失败。Rust 格式检查、全工作区 Clippy 严格检查及启用 `legacy-postgres` 的迁移工具编译检查通过。Docker 中，删除一个正在加载目录的账号后，原请求返回 404，管理员列表仍排除该账号。前端全量沿用最近的 2180/2264 项通过；本轮未重跑旧 PostgreSQL 迁移演练。

旧镜像 `easyapi-models141:local` 的四个并发普通查询触发四次上游 503。新镜像 `easyapi-catalog142:local` 在三次普通查询与一次直连查询重叠时仅触发一次上游 503。三个普通查询得到账号别名，直连查询包含默认 Spark 模型并排除账号别名。随后独立查询立即重试，总计两次供应商请求。另一个账号在首个 HTTP 请求取消后仍返回供应商模型，该账号的供应商请求总数为一。原桌面、手机弹窗和服务重启、HTTP 代理、404/405 回退回归通过。[本地 Docker 脚本](../scripts/check-account-model-discovery.cjs)

截至 2026-11-23，本地 macOS/arm64、Docker Desktop Linux/arm64；使用临时数据库、合成账户与隔离卷。收费演练只访问回环模拟上游，未使用真实供应商账户，未产生实际费用或线上流量。

### OpenAI API Key 账号的上游模型发现（阶段 0141）

Rust 格式检查与 Clippy 严格检查通过，默认配置的全工作区测试共 417 项通过、0 项失败。新镜像在桌面和手机上也通过了已导入目录及 Spark 影子账号的回归。[旧流程回归](../scripts/check-account-homepage.cjs)

在本机 Docker 的隔离网络运行模拟供应商及 HTTP 代理。旧镜像返回本地别名，新镜像 `easyapi-models141:local` 对同一账号的四个并发查询只请求供应商一次。已核对 Bearer 认证、自定义请求头、带查询参数的版本路径，以及合并去重和退役过滤后的模型 ID。重启后，1280px 桌面和 390px 手机均在原测试弹窗选到缓存模型，供应商请求计数保持为一。[浏览器和供应商请求计数](../scripts/check-account-model-discovery.cjs)

API Key 账号收到 404、upstream 类型账号收到 405 时，两次查询均得到配置的目标模型，各自只请求供应商一次。模拟供应商同时核对 upstream 类型账号使用 Bearer 凭据且没有 API Key 类型的自定义头。503 时，两次查询均得到本地别名，并触发两次请求。绑定 HTTP 代理的账号两次查询均得到代理独有模型，代理只收到一次请求。其他代理类型、TLS 指纹和真实供应商账号未在本轮实测。前端全量沿用最近的 2180/2264 项通过；未重跑旧 PostgreSQL 迁移演练。

### 导入账号的 OpenAI 模型目录（阶段 0140）

Rust 格式检查、全工作区 Clippy 严格检查通过；默认配置 `cargo test --workspace` 共 417 项通过、0 项失败，其中 288 项为 HTTP 集成测试。

Docker 镜像 `easyapi-catalog140:local` 中，用原数据格式导入含有效目录的合成 API Key 账号。1280px 桌面点击和 390px 手机触摸均在原「测试连接」弹窗看到 `relay-custom-model`，同一轮还验证了 Spark 影子账号的模型选择。预览容器的健康检查返回 200。[浏览器验收](../scripts/check-account-homepage.cjs)

HTTP 契约覆盖凭据 JSON 中的数字和 HTML 转义、有效与失效的指纹、供应商目录与配置目录、直连读取、排序去重、退役与通配符过滤。修复前原查询仅返回一个映射名称，修复后有效目录返回两个自定义模型。固定上游的 `TestUpstreamModelCatalogInvalidatesConnectionChanges` 通过。本轮未重跑旧 PostgreSQL 迁移和前端全量；最近前端结果仍为 2180/2264 项通过。[HTTP 测试](../tests/auth_http/accounts.rs)

### 账号测试弹窗的本地模型目录（阶段 0139）

Docker 镜像 `easyapi-models139:local` 中，1280px 桌面和 390px 手机分别从影子账号行打开「测试连接」，核对模型请求返回 200、列表仅含 `gpt-5.3-codex-spark`，并在原弹窗核对可见名称。HTTP 契约测试另验证普通用户返回 403、Gemini 映射过滤退役模型，以及直连模式显示 18 个默认模型并保留原映射。[浏览器验收](../scripts/check-account-homepage.cjs) · [接口测试](../tests/auth_http/accounts.rs)

Rust 格式检查和 Clippy 通过，默认配置 `cargo test --workspace` 共 416 项通过、0 项失败。前端全量沿用阶段 0136 的 2180/2264 项通过、84 项失败。本轮未重跑旧库迁移演练。供应商实时目录、Grok 运行时目录、实际模型调用与扣费仍待验收。

### 从原菜单创建 Spark 影子账号（阶段 0138）

本地 Docker 镜像 `easyapi-shadow138:local` 使用合成 OpenAI OAuth 父账号。1280px 桌面点击、390px 触摸点按原行菜单并确认后，创建请求返回 200，刷新后子行显示父邮箱、账号 ID 提示和订阅到期日。两次创建之间删除旧影子。另核对默认并发保护上限 16。390px 下使用鼠标模拟的菜单项曾在点击前因滚动消失，该输入方式未验收通过。[浏览器脚本](../scripts/check-account-homepage.cjs)

Rust 格式检查、全目标 Clippy、默认工作区 415 项测试通过。契约测试覆盖普通用户拒绝、无效分组、继承并发和优先级、并发创建只成功一次、重复创建 409、嵌套创建 400；创建响应只携带模型映射。路由盘点默认匹配 206/759，各配置合计 210/759。本轮未重跑前端全量、旧库迁移或 Spark 模型计费。上次前端全量仍有 84 项失败。[接口测试](../tests/auth_http/accounts.rs)

### Spark 影子账号的父级信息（阶段 0137）

Rust 契约用例在修改前复现订阅到期日缺失。修改后，列表按名称仅命中影子行时仍返回父账号的五个展示字段；详情保持同一取值，父账号归档后省略展示信息。测试覆盖历史数字 ID 的字符串形式及父账号密钥的隔离。默认工作区 414 项测试通过，Rust 格式检查和 Clippy 通过。[契约测试](../tests/auth_http/accounts.rs)

Docker 镜像 `easyapi-shadow137:local` 使用原格式导入合成账号，在独立卷中设置既有父子关联。原页面在 1280px 和 390px 均显示父邮箱、带父账号 ID 的提示及订阅到期日，原 API Key 账号的主页链接也通过回归。创建影子账号入口、真实账号迁移另列验收。本轮未重跑前端全量，上次仍有 84 项失败。[浏览器验收](../scripts/check-account-homepage.cjs)

### 账号管理的主页链接与账号行展示（阶段 0136）

新契约用例在修改前因管理详情缺少 `base_url` 失败。修改后，本地 Docker 镜像 `easyapi-account136:local` 导入一个带自定义上游路径的合成账号。普通用户读取账号列表返回 403；管理员列表返回完整地址且未回显 API Key。1280px 和 390px 的原页面都将账号名称链接到站点首页，并带有 `noopener noreferrer`。[Docker 浏览器脚本](../scripts/check-account-homepage.cjs) · [详情契约](../tests/auth_http/accounts.rs)

Rust 格式检查、Clippy 和默认工作区 413 项测试通过。前端类型检查、生产构建通过。账号行用例由 5/10 提升到 10/10，已覆盖平台与类型分列、影子账号的父级信息、Grok 方案和自动刷新。首次全量命令的 Vitest 并发参数冲突，改用 `pnpm test:run --minWorkers=1 --maxWorkers=3` 后执行完 2264 项，2180 项通过、84 项失败。本阶段没有重跑旧 PostgreSQL 迁移演练。[账号行测试](https://github.com/AsukaCC/EasySub2api/blob/895bbb145330b837e5bee817749dda7a13326dac/frontend/src/views/admin/__tests__/AccountsView.sparkShadow.spec.ts)

### 个人 Key 历史逐日用量对账（阶段 0135）

本地 Docker 使用固定上游的 332 条 PostgreSQL 迁移、合成历史数据和镜像 `easyapi-daily134:local`。候选服务及新目录恢复后的服务均以旧用户登录，查询同一把 Key。按 UTC 取最近 30 个自然日，再按上海日期分桶，与源库逐行核对日期、顺序、请求数、输入输出、缓存读写、总 token、原始成本和实际扣费。范围内 4 笔，成本合计 `0.0000000001`，实际扣费合计 `5`；31 天前的记录在窗口之外。两次管理员跨用户查询均返回 403。[源库对账脚本](../scripts/legacy_candidate_fixture.py)

Python 语法检查和 `cargo build --locked --features legacy-postgres --bins` 通过。运行 `python3 scripts/smoke-legacy-users.py ../EasySub2api --candidate-image easyapi-daily134:local` 退出码为 0。此次验收覆盖迁移与恢复后的 HTTP，未重跑浏览器、前端全量或 Rust 工作区测试。

### 个人 Key 逐日用量（阶段 0134）

Docker 镜像 `easyapi-daily134:local` 使用合成用户和独立空卷。逐日接口验证未使用 Key 返回空列表、管理员读取他人的 Key 返回 403、91 天返回 400。原仪表盘筛选和 Key 列表批量用量在 1280px、390px 均通过。原客户端的逐日方法仅找到声明和导出，未验收到单独的页面操作。[Docker 脚本](../scripts/check-user-usage-dashboard.cjs)

Rust 格式检查、默认全目标 Clippy 和默认工作区 413 项测试通过。用 13 个输入、7 个输出 token 的合成上游结算记录核对逐日字段、成本和实际扣费；另测越权、未登录、软删除、空窗口、未建立用量来源及日期参数。默认路由匹配 205/759，各配置合计 209/759。本轮未重跑旧库迁移、Rust 全特性或前端全量；最近前端全量仍有 89 项失败。[HTTP 契约测试](../tests/auth_http/messages.rs)

### 个人 Key 列表批量用量（阶段 0133）

本地 Docker 镜像 `easyapi-keyusage133:local` 在 1280px 和 390px 使用原列表一次加载两把未使用的 Key，核对请求 ID 集合、每把 Key 的零费用、零请求、零 token 以及列表显示。HTTP 测试另以合成上游完成的非零请求核对实际费用及 20 个 token，并覆盖重复 ID、跨用户、归档、空数组、缺字段、超限、默认 30 天和显式天数。未来时间戳计入今日费用，排除在截至当前时刻的范围总量之外。[页面脚本](../scripts/check-user-usage-dashboard.cjs) · [接口测试](../tests/auth_http/messages.rs)

Rust 格式检查、默认全目标 Clippy 和默认工作区 412 项测试通过；补充的日期窗口与删除后过滤断言另行运行通过。路由盘点默认匹配 204/759，各配置合计 208/759。原 98 个视图、247 个组件均在。本轮未重跑前端全量、Rust 全特性和旧库迁移演练。[页面清单](page-inventory.md)

### 用户仪表盘用量统计与趋势（阶段 0132）

本地 Docker 镜像 `easyapi-dashboard132:local` 使用合成普通用户和一个未使用的 Key。1280px 和 390px 的原仪表盘均显示一个 Key，在筛选控件选择该 Key 后，趋势请求携带原 ID 并返回 200 和空趋势。带非零用量的 HTTP 测试核对用户隔离、累计和今日 token、五分钟 TPM、平台费用及实时并发。独立趋势还覆盖小时、ISO 周、月、未知和空粒度，使用纽约夏令时边界筛选、上海时区分桶。[浏览器验收](../scripts/check-user-usage-dashboard.cjs) · [接口用例](../tests/auth_http/messages.rs)

Rust 格式检查、默认全目标 Clippy 和默认工作区 412 项测试通过。固定上游 98 个视图、247 个组件均在。路由默认匹配 203/759，各配置合计 207/759。本阶段未重跑前端全量、Rust 全特性或旧库迁移；最近前端全量仍有 89 项失败。

### 用量日期范围筛选（阶段 0131）

修复两组日期组件测试对旧按钮和原生日期输入框的定位。日期组件的 10 个用例全部通过，覆盖三种取消操作、应用后父组件回填、跨午夜重开时的三个快捷范围和最大日期。Docker 使用 `easyapi-panel130:local`，在真实 `/usage` 页面以 1280px 和 390px 分别选择最近七天，Escape 后重开读回原值，应用后请求的起止日期与表单一致且返回 200。[Docker 验收](../scripts/check-usage-date-range.cjs)

前端类型检查、生产构建通过。全量 Vitest 共 319 个文件，277 个通过，42 个失败；2264 项用例中 2175 项通过、89 项失败。此次只修改测试，没有重跑 Rust 或旧库迁移。[取消用例](https://github.com/AsukaCC/EasySub2api/blob/895bbb145330b837e5bee817749dda7a13326dac/frontend/src/components/common/__tests__/DateRangePicker.dismiss.spec.ts) · [跨午夜用例](https://github.com/AsukaCC/EasySub2api/blob/895bbb145330b837e5bee817749dda7a13326dac/frontend/src/components/common/__tests__/DateRangePicker.midnight.spec.ts)

### 用户与重查询配额（阶段 0130）

Docker 镜像 `easyapi-panel130:local` 在原 1280px、390px 设置表单保存普通配额 3、重查询配额 1。每次用两个会话登录同一普通用户：首个用量请求成功，第二个用量查询返回 429，随后普通资料读取成功，下一次身份查询返回 429。重启后已保存阈值可读回。HTTP 用例还覆盖无效身份、普通用户管理权限、公共公告隔离、管理员关闭豁免后跨接口计数，以及固定上游独立注册的管理员支付接口。[浏览器验收](../scripts/check-panel-rate-settings.cjs) · [HTTP 用例](../tests/auth_http/announcements.rs)

Rust 格式检查、默认全目标 Clippy 和默认工作区 412 项测试通过，其中 HTTP 283 项、数据库升级 80 项。固定版 98 个视图、247 个组件均在。759 项路由中默认匹配 201 项，各配置合计 205 项。此轮未重跑旧库演练、Rust 全特性或前端全量测试。[页面清单](page-inventory.md)

### 迁入旧面板限流配置（阶段 0129）

本地 Docker 用固定上游的 332 条迁移建立合成 PostgreSQL 库。两个独立候选库逐字核对旧配置；缺失源项在候选中为 NULL，超过 1 MiB 时构建失败且目标未发布。管理员在 1280px 候选库和 390px 备份恢复库分别打开原访问设置页，确认总开关关闭、用户/重查询/公共 IP 配额分别为 73、9、17，管理员豁免关闭。展开表单核验后未提交保存，演练最终通过源库及目标库摘要检查。[演练入口](../scripts/smoke-legacy-users.py) · [页面断言](../scripts/check-panel-rate-settings.cjs)

格式检查、全目标全特性 Clippy、全特性工作区 439 项测试通过。固定上游设置服务单测以 `-tags unit` 运行通过。Rust HTTP 用例覆盖空串、无效 JSON、JSON null、重复字段和越界值。本轮未重跑前端全量用例。[接口用例](../tests/auth_http/announcements.rs) · [迁移记录](migration-report.md)

### 面板限流设置与公开接口（阶段 0128）

Docker 镜像 `easyapi-panel128:local` 上，原访问设置页面先在 1280px 将公共 IP 阈值从 300 改为 11，再在 390px 读回 11 并改为 7。容器重启后使用原管理员会话读回 7。HTTP 契约测试注入 TCP 对端，验证公开设置和公告共用额度、429 响应及重试头、地址隔离、回环及链路本地地址豁免、关闭后立即放行、普通用户拒绝和阈值校验。公网直连计数由 HTTP 契约测试覆盖。可信代理链、旧 PostgreSQL 限流配置迁入和认证接口的额度执行仍待验证。[页面操作](../scripts/check-panel-rate-settings.cjs) · [HTTP 用例](../tests/auth_http/announcements.rs)

Rust 格式检查、默认全目标 Clippy、默认工作区 410 项测试通过，其中 HTTP 281 项、数据库升级 80 项。路由盘点默认匹配 201/759，各配置合计 205/759。固定上游 98 个视图、247 个组件均在。本轮没有重跑 Rust 全特性、旧库迁移演练和前端全量用例。[页面清单](page-inventory.md)

### 旧公告和阅读记录迁入（阶段 0127）

本地 Docker 镜像 `easyapi-migrate127:local` 使用按固定上游 332 条迁移建立的 PostgreSQL 合成源。候选 SQLite 核对了旧阅读 ID、微秒级首次阅读时间及创建时间。管理员分别在首次候选库的 1280px 桌面和恢复库的 390px 手机布局打开原公告阅读弹窗，按邮箱查到该用户及阅读日期，两次页面请求均返回 `2025-01-01T00:00:00.123456Z`。用户端 API 另验普通用户已读、管理员未读。[演练入口](../scripts/smoke-legacy-users.py) · [浏览器断言](../scripts/check-announcement-inbox.cjs)

Rust 格式检查、全特性全目标 Clippy 和全特性工作区 436 项测试通过，其中 HTTP 291 项、数据库升级 79 项。本轮没有重跑前端全量用例；上次记录为 2167/2264 通过。[升级用例](../tests/session_upgrade.rs)

### 公告管理阅读状态（阶段 0126）

HTTP 用例覆盖匿名及普通用户访问限制、未读字段省略、按可用余额排序分页、备注搜索、归档后资格变化及首次阅读时间保留。静默公告按固定上游的管理列表语义展示资格。Rust 格式检查、默认全目标 Clippy 与默认工作区 407 项测试通过，其中 HTTP 套件 280 项、升级套件 78 项。[接口用例](../tests/auth_http/announcements.rs)

本地镜像 `easyapi-read126:local` 在 1280px 和 390px 的原管理弹窗按邮箱搜索普通用户，并核对已读时间及展示资格。普通用户请求同一管理接口返回 403。固定版的 98 个视图和 247 个组件均在；759 项路由中默认匹配 199 项，各配置合计 203 项，剩余 556 项。使用管理员登录会话验收，受限管理密钥的最小字段响应仍待接入。本轮未重跑 Rust 全特性、前端全量或 PostgreSQL 迁移恢复；最近一次前端全量仍有 97 项失败。[页面验收](../scripts/check-announcement-inbox.cjs) · [迁移记录](migration-report.md)

### 登录用户公告与已读记录（阶段 0125）

HTTP 测试覆盖未登录拒绝、用户和余额联合定向、不可见或已归档公告返回 404、未读优先、仅未读筛选、重复标记保留首次时间及阅读状态按用户隔离。默认工作区 405 项测试通过，其中 HTTP 套件 278 项，数据库升级套件 78 项。随后单独执行的订阅与等级联合定向用例也通过，验证有效订阅、订阅到期、等级分配撤销对可见性的影响。格式检查和默认全目标 Clippy 通过。[接口用例](../tests/auth_http/announcements.rs) · [升级用例](../tests/session_upgrade.rs)

本地镜像 `easyapi-inbox125:local` 使用两个独立会话，在 1280px 管理员及 390px 普通用户的原弹窗上完成标记已读，核对各自未读列表清空和首次阅读时间。固定上游 98 个视图和 247 个组件均在。759 项路由中默认匹配 198 项，各配置合计 202 项，剩余 557 项。本轮未重跑全特性 Rust、前端全量或 PostgreSQL 迁移恢复；最近一次前端全量仍有 97 项失败。[浏览器验收](../scripts/check-announcement-inbox.cjs) · [迁移记录](migration-report.md)

### 原管理表单编辑公告（阶段 0124）

新增契约用例覆盖普通用户被拒绝、并发分别修改标题和正文、保留定向条件与创建信息、时间参数 null 和 0 的区别、负 Unix 时间、无效时间窗口回滚及静默模式清除展示条件。格式检查、默认全目标 Clippy 和默认工作区 403 项测试全部通过，其中 HTTP 套件 277 项。[接口测试](../tests/auth_http/announcements.rs)

本地镜像 `easyapi-edit124:local` 在 1280px 桌面表格及 390px 手机卡片均完成发布和编辑。浏览器核对仅修改正文时 PUT 请求只含 `content`，公开接口按相同 ID 读回修改后的正文。98 个视图及 247 个组件均在。固定版 759 项路由中，默认匹配 196 项，各配置合计 200 项，剩余 559 项。本轮未重跑 Rust 全特性、全量前端或 PostgreSQL 迁移恢复；最近前端全量仍有 97 项失败。[Docker 验收](../scripts/check-announcement-publish.cjs) · [迁移记录](migration-report.md)

### 原管理表单发布公告（阶段 0123）

契约用例覆盖普通用户提交被拒绝、默认静默草稿清除定向及时间窗口、标题和正文去除首尾空白，以及按用户定向的横幅不会公开。无效定向、倒置或相等的时间窗口及空白标题在保存前校验，其中时间窗口用例直接验证起止相等。默认工作区 402 项测试通过，其中 HTTP 套件 276 项。格式检查及默认全目标 Clippy 通过。[契约用例](../tests/auth_http/announcements.rs)

本地镜像 `easyapi-publish123:local` 在 1280px 和 390px 下均通过原管理页创建生效横幅，并由匿名接口按返回 ID 读回正文。原 98 个视图及 247 个组件均在。固定上游 759 项路由，默认匹配 195 项，各配置合计 199 项，剩余 560 项。本轮未重跑全特性 Rust、全量前端或 PostgreSQL 迁移恢复；最近前端全量为 2167/2264 通过。[浏览器验收](../scripts/check-announcement-publish.cjs) · [迁移记录](migration-report.md)

### 公告弹窗与订阅进度测试收集（阶段 0122）

修复前，公告弹窗测试因引用已迁移的 CSS 文件而加载失败，订阅进度测试因模拟模块缺少 `createI18n` 而加载失败，两个文件共执行 0 项。公告测试现在从生产样式入口编译 Sass，检查 Markdown 选择器，并覆盖混合正文、预览关闭及用户已读动作调用。订阅测试保留 i18n 初始化，点击进度按钮后在实际挂载到 body 的弹层内核对到期标签。两个文件共 16 项通过。[公告测试](https://github.com/AsukaCC/EasySub2api/blob/895bbb145330b837e5bee817749dda7a13326dac/frontend/src/components/common/__tests__/AnnouncementPopup.spec.ts) · [订阅测试](https://github.com/AsukaCC/EasySub2api/blob/895bbb145330b837e5bee817749dda7a13326dac/frontend/src/components/common/__tests__/SubscriptionProgressMini.spec.ts)

前端类型检查及生产构建通过。全量 Vitest 共 319 个文件，275 个通过、44 个失败；2264 项用例中 2167 项通过、97 项失败。本阶段仅调整测试及报告，未重跑 Docker、Rust 或数据库迁移。

### 公告详情与删除（阶段 0121）

新增用例先复现未注册删除路由的 404，再验证未登录返回 401、普通用户返回 403、无效 ID 返回 400、有效 UUID 的紧凑大写形式可查详情。两次删除同一 UUID 均返回成功；删除后查询返回 404 和 `ANNOUNCEMENT_NOT_FOUND`，另一条公开横幅保留。Rust 格式检查、默认全目标 Clippy 及默认工作区 401 项测试通过，其中 HTTP 套件 275 项。[HTTP 用例](../tests/auth_http/announcements.rs)

本地镜像 `easyapi-announcements121:local` 在 1280px 桌面和 390px 手机均通过搜索和预览回归。两种视口各对一条合成公开横幅先取消再确认删除，核对管理页移除该条及公开列表的剩余内容。固定上游 98 个视图及 247 个组件均在；759 项路由中默认匹配 194 项，各配置合计 198 项，剩余 561 项。未重跑全特性 Rust、前端全量或 PostgreSQL 迁移恢复；最近前端全量仍有 97 项失败。[Docker 页面验收](../scripts/check-admin-announcements.cjs) · [迁移记录](migration-report.md)

### 公告管理列表与预览（阶段 0120）

先复现管理列表返回 404，再验证匿名请求返回 401、普通用户返回 403、空列表页数为 1。管理员用例覆盖状态与正文联合搜索、搜索词中的百分号、定向和操作人字段、可空时间的排序和分页、非法排序字段回退及同值时按 ID 排序。格式检查、默认全目标 Clippy 及默认工作区 400 项测试全部通过，其中 HTTP 套件 274 项。[契约测试](../tests/auth_http/announcements.rs)

本地镜像 `easyapi-announcements120:local` 使用合成草稿和归档公告。在原管理页，1280px 桌面表格及 390px 手机卡片均能搜索正文、打开预览并显示加粗文本。手机脚本首次因定位桌面表格而超时，修正定位后两个视口通过，普通用户请求同一接口返回 403。原 98 个视图和 247 个组件均在。固定版 759 项路由中，默认匹配 192 项，各配置合计 196 项，剩余 563 项。未重跑全特性 Rust、全量前端或 PostgreSQL 迁移恢复；最近前端全量仍有 97 项失败。[浏览器验收](../scripts/check-admin-announcements.cjs) · [迁移记录](migration-report.md)

### 访客公开公告（阶段 0119）

先复现公开 GET 返回 404，再核对匿名成功、无公告返回空列表、起止窗口、草稿与定向过滤、ID 降序、限定字段及可空时间的省略。加入 200 条静默公告后验证先截取活动候选，再筛选公开横幅。格式检查、默认全目标 Clippy 和工作区 399 项测试通过，其中 273 项为 HTTP 套件；覆盖 SQLite 从 0081 升级和从空库安装。[HTTP 用例](../tests/auth_http/announcements.rs) · [升级用例](../tests/session_upgrade.rs)

Docker 同时编译前后端时 Vite 因内存不足终止。先构建 Rust 阶段再组装同一 Dockerfile 后，本地镜像 `easyapi-banners119:local` 验收通过。在 1280px 和 390px 的原登录页，匿名请求只返回公开测试公告，显示 Markdown 正文摘要，关闭后刷新仍隐藏。合成数据由测试直接写入 SQLite；管理端发布、登录后已读、历史公告迁入及公共 IP 限流待验收。原 98 个视图和 247 个组件均在。路由共 759 项，默认匹配 191 项，各配置合计 195 项，剩余 564 项。未重跑 Rust 全特性、PostgreSQL 恢复或全量前端；最近前端全量仍有 97 项失败。[浏览器验收](../scripts/check-public-banners.cjs)

### 仪表盘分时优惠（阶段 0118）

新增契约用例先复现路由缺失。接入后验证未登录返回 401、没有活动时返回空列表、每组优先展示本人可参加的规则，再按折扣和规则 ID 排序。用例还覆盖达到消费门槛后切换活动、额度用尽后回退到其他活动，以及缺少等级、分组权限或订阅时的状态。Rust 格式检查和默认全目标 Clippy 通过，默认工作区 397 项测试全部通过，其中 272 项为 HTTP 套件测试。[接口用例](../tests/auth_http/groups.rs)

在本地镜像 `easyapi-offers118:local` 中，原仪表盘使用合成数据展示同一条优惠。1280px 管理员看到 `participating`，390px 普通用户看到 `below_threshold`，两端均显示 20% 优惠。页面结构检查确认 98 个视图和 247 个组件均存在。固定上游 759 项方法与路径组合中，默认配置匹配 190 项，各配置合计匹配 194 项，剩余 565 项。本轮未重跑 Rust 全特性、全量前端或 PostgreSQL 迁移恢复；最近的前端全量结果为 2151/2248 通过、97 项失败。[Docker 页面验收](../scripts/check-dynamic-offers.cjs) · [迁移记录](migration-report.md)

### 仪表盘本人消费等级（阶段 0117）

先复现等级接口返回 404。接入后以合成消费记录核对 14 天窗口达到 10、最近 7 天消费为 0.1 的情形；当前 VIP 档位和分组折扣产生的有效倍率为 0.57712875。还核对未登录、后台模式限制、其他用户的基础档位以及没有可用分组时省略有效倍率。Rust 格式检查、默认全目标 Clippy 及默认工作区 396 项测试通过。[接口测试](../tests/auth_http/groups.rs)

本地镜像 `easyapi-level117:local` 在 1280px 管理员和 390px 普通用户视口均通过原仪表盘读取本人等级，打开完整进度弹窗并核对档位名称和列表数量。固定上游共 759 项路由，默认匹配 189 项，各配置合计 193 项，尚有 566 项未匹配。本次未重跑全特性 Rust、全量前端或旧库恢复演练。最近前端全量仍有 97 项失败。[Docker 页面验收](../scripts/check-level-dashboard.cjs)

### 风控页面与用户属性表单的测试环境（阶段 0116）

前次全量的 7 个未处理异常分别来自风控页测试（5 个）和用户属性表单测试（2 个）。在测试中安装 Pinia 和 i18n，模拟管理设置及审核引擎的配置读取，并在卸载时清理页面轮询。风控运行指标断言现在读取当前组件样式，验证手机单列、桌面双列及列表滚动高度。用户属性用例继续验证切换用户后不会写入前一次请求的值。两个专项合计 7/7 通过。[风控专项](https://github.com/AsukaCC/EasySub2api/blob/895bbb145330b837e5bee817749dda7a13326dac/frontend/src/views/admin/__tests__/RiskControlView.spec.ts) · [用户属性专项](https://github.com/AsukaCC/EasySub2api/blob/895bbb145330b837e5bee817749dda7a13326dac/frontend/src/components/user/__tests__/UserAttributeForm.race.spec.ts)

前端类型检查与构建通过。全量 Vitest 共 319 个文件，273 个通过、46 个失败；2248 项用例中 2151 项通过、97 项失败，未处理异常 0 个。本轮使用模拟 API 验证前端行为，未重新进行 Docker 或数据库迁移演练。

### 可用分组弹窗（阶段 0115）

本地镜像 `easyapi-oidc114:local` 在目录加载中和加载失败后均显示可用的保存按钮。修正后，`easyapi-group115:local` 在 1280px 和 390px 均禁用保存；重新打开并成功加载后，原按钮只提交 `allowed_groups`，实际管理接口返回 200。普通用户向同一接口提交返回 403。测试中仅暂停目录读取并模拟一次 503。原页面布局和菜单沿用固定版，98 个视图和 247 个组件均存在。[桌面修改前](evidence/group-load-before-1280.png) · [桌面修改后](evidence/group-load-after-1280.png) · [手机修改前](evidence/group-load-before-390.png) · [手机修改后](evidence/group-load-after-390.png)

组件专项 5/5 通过，包含上一次查询迟到且本次打开加载失败的情况。Rust 分组授权读回专项通过，确认旧个人倍率保留。前端类型检查和构建通过。全量 Vitest 共 319 个文件，271 个通过、48 个失败；2248 项中 2146 项通过、102 项失败，另有 7 个运行错误。[页面验收](../scripts/check-group-dialog-readiness.cjs) · [前端用例](https://github.com/AsukaCC/EasySub2api/blob/895bbb145330b837e5bee817749dda7a13326dac/frontend/src/components/admin/user/__tests__/UserAllowedGroupsModal.spec.ts) · [后端用例](../tests/auth_http/user_grants.rs)

### OIDC 公开开关和名称（阶段 0114）

新增 HTTP 用例先复现公开接口缺少开关，再验证数据库显式启停、提供方名称及公开字段。SQLite 从 `0080` 升级后两项覆盖值均为 NULL。Rust 格式检查、默认和全特性全目标 Clippy 通过；默认工作区 396 项、全特性工作区 424 项全部通过。[接口用例](../tests/auth_http.rs) · [升级用例](../tests/session_upgrade.rs)

使用镜像 `easyapi-oidc114:local`，桌面管理员和手机普通用户从真实公开配置读取提供方名称，通过原按钮请求绑定 Cookie 并发出下一跳 GET。重启后数据库显式关闭覆盖部署启用，空白名称沿用部署名称。固定上游 332 条 PostgreSQL 迁移的合成候选及恢复演练退出码为 0；大写 TRUE 的独立候选保持关闭，小写 true 和自定义名称在候选和恢复目录均可读回。未访问真实身份提供方。原绑定组件专项 16/16 通过，98 个视图和 247 个组件存在。本轮未重跑全量前端测试，上次仍有 106 项失败、7 个运行错误。[页面验收](../scripts/check-binding-start.cjs) · [迁移演练](../scripts/legacy_candidate_fixture.py)

### 发起第三方账号绑定（阶段 0113）

先以两个 HTTP 测试复现缺少绑定准备接口的 404。接入后覆盖未登录、撤销后拒绝、三种提供方、默认返回地址、地址编码与长度校验、Cookie 的作用路径、十分钟有效期、HttpOnly、SameSite、HTTPS 标记及退出清理。Rust 格式检查、默认全目标 Clippy 和默认工作区 394 项测试通过。本轮未重跑全特性套件。[HTTP 测试](../tests/auth_http.rs)

本地镜像 `easyapi-binding113:local` 中，桌面管理员和手机普通用户从原 OIDC 按钮触发请求。首次用例等待绑定请求超时；改用前端启动配置注入合成 OIDC 开关后，两种视口均验证绑定准备返回 204、浏览器保存限定路径的 Cookie，并向提供方入口发送含原资料页返回地址的 GET。退出后浏览器清除 Cookie。提供方入口在测试中截获，授权回调、身份写入和解绑仍待接入。本轮没有修改 Vue，最近一次全量 Vitest 仍有 106 项失败及 7 个运行错误。[页面测试](../scripts/check-binding-start.cjs)

固定上游路由 759 项，默认配置匹配 188 项，各配置合计 192 项，尚有 567 项未匹配。原 98 个视图、247 个组件均存在。[路由盘点](../scripts/check-http-scope.py) · [页面结构核对](../scripts/check-ui-scope.sh)

### 本人资料的头像与昵称来源（阶段 0112）

首先复现本人资料缺少微信头像来源。修复后，HTTP 测试核对同一提供方的主记录、时间相同时按提供方键选择、不同提供方的优先级、头像与昵称独立匹配、三个昵称响应别名、他人记录隔离及手动修改后省略来源。Rust 格式检查、默认及全特性全目标 Clippy 通过。工作区默认特性 392 项、全特性 420 项均通过，包含从 `0079` 升级。[接口用例](../tests/auth_http.rs) · [升级用例](../tests/session_upgrade.rs)

在本地镜像 `easyapi-sources112:local` 的原页面，1280px 管理员与 390px 普通用户均看到微信昵称来源，保存新昵称并刷新后，读回新值且提示消失。固定上游 PostgreSQL 的 332 条迁移及合成数据候选构建、恢复演练退出码为 0；候选与恢复副本的管理员 OIDC 头像来源均与旧库一致，普通用户资料不含该标记。未改 Vue，本轮没有重跑前端全量测试；最近结果为 106 项失败和 7 个运行错误。第三方身份绑定和解绑另列验收。[原页面验收](../scripts/check-profile-sources.cjs) · [迁移对账](../scripts/legacy_candidate_fixture.py)

### 普通用户登录回归（阶段 0111）

固定上游的登录 store 从 `@/api/auth` 导入登录接口。修正测试模拟路径并复用真实二次验证响应判定后，登录专项 5/5 通过，覆盖成功跳转、凭据错误、空表单、二次验证分支和提交中禁用。前端类型检查和构建通过。全量 Vitest 共 319 个文件，270 个通过、49 个失败。2247 项测试中 2141 项通过、106 项失败，另有 7 个运行错误。相比阶段 0107，本次修复了 4 项失败。[登录用例](https://github.com/AsukaCC/EasySub2api/blob/895bbb145330b837e5bee817749dda7a13326dac/frontend/src/components/__tests__/LoginForm.spec.ts)

复用本地镜像 `easyapi-identity110:local`，在独立容器创建合成普通用户。Chromium 在原登录页提交凭据，核对登录响应中的用户 ID、仪表盘跳转，以及刷新后本人资料的 ID 和角色。此次浏览器演练只覆盖普通用户成功登录。二次验证分支本轮仅在组件专项中验证。[浏览器验收](../scripts/check-legacy-login.cjs)

### 个人资料邮箱身份摘要（阶段 0110）

首次契约测试复现普通邮箱缺少绑定状态。修复后覆盖普通地址回退、占位地址、多个身份的主记录选择、Unicode 脱敏提示、验证时间、三个响应别名及用户隔离。从 0078 升级到 0079 仅创建资料表。Rust 格式、全目标全特性 Clippy 和全特性工作区 418 项测试通过。[HTTP 契约](../tests/auth_http.rs) · [升级验收](../tests/session_upgrade.rs)

本地镜像 `easyapi-identity110:local` 在 1280px 管理员和 390px 普通用户的原页面分别显示普通邮箱已绑定、OIDC 占位邮箱未绑定。固定上游 PostgreSQL 的完整 Docker 迁移演练退出码为 0：当源元数据的展示邮箱与登录标识不同时，候选服务及新目录恢复后的三个响应别名均保留展示邮箱及正确的脱敏提示。本轮未更改 Vue，未重跑其全量套件；最近记录为 110 项失败及 7 个运行错误。第三方身份摘要与发码绑定操作另列验收。[页面验收](../scripts/check-email-binding.cjs) · [迁移演练](../scripts/legacy_candidate_fixture.py)

### 历史头像迁移和恢复（阶段 0109）

在固定上游的合成 PostgreSQL 旧库中，普通用户、管理员、与管理员同邮箱的已归档用户各有一条头像。预检与构建均报告 3 条，两次独立构建及新目录恢复后逐项核对全部十个字段。普通用户资料接口读到本人的内联头像，管理员会话读到本人的远程地址。源表纳入迁移前后摘要核对。完整本地 Docker 演练使用 `easyapi-avatar109:local`，退出码 0。[迁移验收](../scripts/legacy_candidate_fixture.py)

Rust 格式、全目标全特性 Clippy、全特性工作区 416 项测试及 Python 语法检查通过。从 0077 升级到 0078 后，本地头像 URL 保留，来源 ID 为 null。本阶段通过 HTTP 验证头像读取，未重跑浏览器或 Vue 全量测试；浏览器显示验收见阶段 0108，最近 Vue 全量测试记录有 110 项失败和 7 个运行错误。[升级验收](../tests/session_upgrade.rs)

### 个人头像上传、替换和清除（阶段 0108）

原接口在接入前拒绝内联头像。新增契约覆盖图片保存、本人读回、用户隔离、HTTP(S) 地址替换、null 保留、空串清除、无效头像与用户名组合更新回滚。超过 20 KiB 的合成 PNG 压缩成可解码且不超过 20 KiB 的 JPEG，超过 100 KiB 的内联输入返回原错误原因。Rust 格式、全目标全特性 Clippy 和 415 项全特性工作区测试通过，含从 0076 升级至 0077。[契约](../tests/auth_http.rs) · [升级验收](../tests/session_upgrade.rs)

本地 Docker 镜像 `easyapi-avatar108:local` 复用前次 Vue 生产构建。390px 普通用户及 1280px 管理员均在原控件上传两张不同的合成图片，刷新后浏览器能解码服务端返回的头像，清除后再次刷新无预览图。本轮未重跑 Vue 全量套件，最近记录为 110 项失败及 7 个运行错误。旧站头像迁入另行验收。Rust JPEG 编码输出未与 Go 逐字节对照；需重新压缩的图片限制为 16,777,216 个解码像素，每进程最多同时处理两个头像任务。[浏览器验收](../scripts/check-profile-avatar.cjs)

### 已保存的通知邮箱（阶段 0107）

Rust 全特性工作区 413 项测试、格式检查、全目标全特性 Clippy 通过。HTTP 契约覆盖大小写、重复地址、未登录、其他用户名下无匹配地址、更新后的本人资料读回，以及最后一项移除后显式 null。Vue 类型检查和生产构建通过；全量 Vitest 有 2137 项通过、110 项失败及 7 个运行错误。[契约](../tests/auth_http.rs)

本地 Docker 镜像 `easyapi-notify107:local` 使用本机生产构建的 Vue 产物和 Linux Rust 服务串行打包。390px 普通用户与 1280px 管理员均完成启停、刷新、删除最后一项和再次刷新。唯一的控件改动是在删除后将上游返回的 null 当作空列表显示。合成样本未触发发码或投递。[手机删除前](evidence/notify-email-390-before.png) · [手机删除后](evidence/notify-email-390-after.png) · [桌面删除前](evidence/notify-email-1280-before.png) · [桌面删除后](evidence/notify-email-1280-after.png)

### 个人余额提醒保存（阶段 0106）

接入前契约复现缺少写入路由。修复后，在同一会话并发提交开关和阈值，两项都保留；提交 null 保留阈值，提交零清除阈值，另一用户的偏好保持独立。后台模式拒绝普通用户写入。格式、全目标全特性 Clippy 和全特性工作区 412 项测试通过。[契约](../tests/auth_http.rs)

Docker 镜像 `easyapi-profile106:local` 中，390px 普通用户和 1280px 管理员分别使用原表单保存 23.45、刷新核对、清空阈值、关闭并重新启用个人提醒。站点开关关闭时卡片隐藏。本阶段未改 Vue，也未重跑其全量测试，最近记录为 110 项失败和 7 个运行错误。资料头像、第三方身份摘要及通知邮件投递仍待验收。[浏览器检查](../scripts/check-balance-notice-settings.cjs)

### 旧站余额提醒设置迁入（阶段 0105）

在固定上游 332 条 PostgreSQL 迁移建立的合成旧库上，使用本轮 CLI 和本地面板镜像 `easyapi-notices104:local` 运行完整 Docker 迁移演练，退出码 0。两次独立构建均核对启用开关、阈值原文 `17.0000000100` 和带百分号编码的充值链接，备份恢复到新目录后再次核对公开接口及 SQLite 读回值。另一份候选库中，大写 `TRUE` 仍为关闭，负阈值原文保留，公开接口返回零和空链接；超出 1 MiB 的链接导致构建中止且无输出目录。[验收脚本](../scripts/legacy_candidate_fixture.py)

Rust 格式、全目标全特性 Clippy、全特性工作区 411 项测试以及 Python 语法检查均通过。沿用 SQLite 0076。本阶段未重新运行浏览器或 Vue 全量测试，原页面开关与阈值显示的浏览器证据见阶段 0104。

### 站点余额提醒与个人资料卡片（阶段 0104）

新增 HTTP 契约在接入前复现公开开关缺失。接入后验证了默认值、普通用户写入返回 403、管理员更新、阈值保留八位小数，以及省略和 null 保留原设置。SQLite 从 0075 升级到 0076 的专项测试通过。Rust 格式、全目标全特性 Clippy 和全特性工作区 411 项测试通过。[HTTP 契约](../tests/auth_http.rs) · [升级测试](../tests/session_upgrade.rs)

本地镜像 `easyapi-notices104:local` 使用管理接口设置系统阈值为 17。在原个人资料页，390px 普通用户及 1280px 管理员均在启用后看到卡片与系统默认阈值，在关闭后看不到卡片。范围检查核对上游 98 个视图文件及 247 个组件文件，缺失或空文件为 0。本轮未重跑 Vue 全量套件；最近记录为 110 项失败及 7 个运行错误。运营设置页整组提交、个人偏好写入与邮件投递尚待验收。[浏览器脚本](../scripts/check-balance-notice-settings.cjs)

### 个人资料读取余额提醒偏好（阶段 0103）

新增 HTTP 契约先复现关闭提醒的用户缺少开关字段。修正后，普通会话能读回关闭状态、自定义类型、八位小数阈值和旧格式邮箱，现代格式保留停用及验证状态；另一个管理员会话收到自己的默认值和显式 null。格式、全目标全特性 Clippy 及全特性工作区 409 项测试通过。[HTTP 契约](../tests/auth_http.rs)

Docker 镜像 `easyapi-notices103:local` 在 390px 普通用户和 1280px 管理员的原个人资料页实测。首次构建仅在登录响应中返回偏好，浏览器检查失败。修正后重新构建，两个视口的页面刷新响应均含本人四项默认偏好，改密回归通过。站点开关启用后的卡片交互、写入和投递仍待验收。本阶段未更改 Vue 或重跑其全量套件，最近记录有 110 项失败和 7 个运行错误。[浏览器检查](../scripts/check-profile-password.cjs)

### 迁入双因素管理员改密与恢复（阶段 0102）

Python 语法检查通过。运行 `python3 scripts/smoke-legacy-users.py ../EasySub2api --candidate-image easyapi-password100:local`，完整 Docker 迁移演练退出码为 0。改密后，原访问令牌与旧密码均返回 401。对旧挑战和新挑战提交同一个有效动态码，旧挑战返回 400，新挑战登录成功。恢复到新目录后，备份前的访问和刷新令牌均返回 401，未完成的挑战再次返回 400，新密码及原验证器登录所得 ID 与角色符合预期。[验收脚本](../scripts/legacy_candidate_fixture.py)

本阶段只修改迁移演练和文档，未重跑浏览器、Rust 或 Vue 全量套件。桌面与移动端原表单见阶段 0100。最近一次 Rust 全特性工作区测试通过 408 项，Vue 全量测试记录有 110 项失败和 7 个运行错误。

### 迁入普通用户改密与恢复（阶段 0101）

使用本地镜像 `easyapi-password100:local` 对固定上游 PostgreSQL 合成用户运行完整迁移演练，退出码 0。该用户在第二份独立候选库中用原 bcrypt 密码登录两次并改密，两份访问和刷新凭据随后均收到 401。备份恢复到新目录后，改密后签发的会话也收到 401；新密码可重新登录，ID、邮箱、角色、状态、充值余额和奖励余额与改密前相符。另一份候选库恢复后仍能使用原密码登录。[迁移演练](../scripts/legacy_candidate_fixture.py)

本阶段修改了 Python 验收脚本并通过语法检查。Rust 与 Vue 全量套件本轮未重跑，最近记录分别为 Rust 408 项通过、Vue 110 项失败及 7 个运行错误。

### 个人资料修改密码（阶段 0100）

未接入前实测缺少身份时返回 404。新契约覆盖 401、密码过短、旧密码错误、后台模式拦截、两个旧会话并发提交仅成功一次、旧访问及刷新凭据失效，以及其他用户会话仍有效。格式检查、全目标全特性 Clippy 及全特性工作区测试 408 项通过。[Rust 契约](../tests/auth_http/password.rs)

Docker 镜像 `easyapi-password100:local` 中，390px 普通用户与 1280px 管理员均用原表单提交错误旧密码后重新提交成功，表单清空，旧密码和旧会话失效，新密码登录成功。该测试使用临时新建账号，历史迁入账号改密与统一审计事件尚待验收。本轮未重跑 Vue 全量套件，上次有 110 项失败和 7 个运行错误。[浏览器测试](../scripts/check-profile-password.cjs)

### 迁移使用说明与原页面发布（阶段 0099）

旧 CLI 在源正文超限时仍发布候选库，新增断言复现了缺口。修复后，合成 PostgreSQL 的关闭开关和显式空正文、1 MiB 边界、超限时无输出目录、两次独立构建、另目录恢复和普通用户读取均通过。本阶段 CLI 配合既有面板镜像 `easyapi-panel98:local` 运行迁移演练，退出码 0。[迁移演练](../scripts/legacy_candidate_fixture.py)

Docker 中分别以 1280px、390px 验证管理员原编辑器预览与发布、独立普通用户读取渲染标题及更新时间。Rust 格式检查、全目标全特性 Clippy、全特性工作区 407 项测试通过。此阶段未重跑 Vue 全量套件，上次有 110 项失败和 7 个运行错误。[浏览器验收](https://github.com/AsukaCC/EasyApi/blob/f23233d4dd4f2b13b78291207f1238072dcc041a/scripts/check-usage-guide.cjs)

### 管理员设置前端地址（阶段 0098）

初始契约测试复现管理员单独提交有效地址返回 400。接入后覆盖管理员读写、普通用户拒绝、去除首尾空白、遗漏保留、显式 null 和空串清除、非法输入整次拒绝，以及审计仅记录字段名。格式检查、全目标全特性 Clippy、全特性工作区 407 项测试通过。[HTTP 契约](../tests/auth_http/mcp_grants.rs)

在本地镜像 `easyapi-panel98:local` 中通过管理员接口保存，1280px 和 390px 的原访问控制页面显示保存的值，授权发现接口立即使用新地址；清空后恢复部署值。原页面底部整组保存及密码重置邮件未验收。Vue 全量套件本轮未重跑，上次有 110 项失败和 7 个运行错误。[Docker 浏览器验收](../scripts/check-mcp-config.cjs)

### MCP 授权服务器发现（阶段 0097）

固定上游契约测试初始得到 404。接入后实测未配置 MCP 时收到 503，已配置时收到 200；前端地址为空时使用 issuer，数据库值携带显式端口和编码子路径时能生成授权页地址，非法前端 HTTP 地址返回协议错误。Docker 镜像 `easyapi-mcp97:local` 用独立部署的前端地址核对全部元数据字段，原页面的 1280px、390px 复制与重试均通过。预览服务升级后健康检查通过。[HTTP 契约](../tests/auth_http/mcp_grants.rs) · [Docker 检查](../scripts/check-mcp-config.cjs)

Rust 格式检查、全目标全特性 Clippy 和全特性工作区测试 406 项通过，包含空库和 `0074` 升级。`smoke-legacy-users.py` 使用本阶段镜像和固定上游 PostgreSQL 演练完整返回 0。本轮未重跑 Vue 全量套件，上次有 110 项失败和 7 个运行错误。管理员系统设置整页保存、客户端注册及令牌端点的实际行为仍待验收。[迁移报告](migration-report.md)

### MCP 受保护资源发现（阶段 0096）

首次契约测试复现未配置返回 404。接入后两个公开入口均返回 503 协议错误和禁止缓存头。显式配置下返回完整的五个资源元数据字段，授权服务器保留部署地址中的显式端口。GET 跨域预检返回 204，POST 预检返回 403。固定上游中间件临时 Go 对照验证了两条公开路径与面板连接配置路径的预检边界。[Rust 契约](../tests/auth_http/mcp_grants.rs)

格式检查、全目标全特性 Clippy 和全特性工作区 404 项测试通过。本地镜像 `easyapi-mcp96:local` 在两种部署配置下通过协议检查，1280px 与 390px 复测了复制和重试。UI 范围检查覆盖 98 个视图和 247 个组件，缺失或空文件为 0。本轮未重跑 Vue 全量套件，上次有 110 个失败和 7 个运行错误。[Docker 验收](../scripts/check-mcp-config.cjs)

### MCP 连接地址（阶段 0095）

连接配置接口的首轮契约测试实测返回 404。接入后，未登录返回 401，已登录且未配置返回 503。固定上游 Go 配置测试通过，Rust 格式检查、全目标全特性 Clippy 及全特性工作区 403 项测试通过。使用非回环 HTTP 地址启动 Docker 容器时进程退出码为 1。[Rust 契约测试](../tests/auth_http/mcp_grants.rs)

镜像 `easyapi-mcp95:local` 分别以缺省配置和显式 HTTPS 地址启动。1280px、390px 均通过未配置后的重试及已配置后的剪贴板读取，检查了缓存头和显式端口。预览服务健康检查通过。页面范围检查找到固定上游的 98 个视图及 247 个组件，缺失或空文件为 0。此次未重跑 Vue 全量测试，上次记录为 2,137 通过、110 失败及 7 个运行错误。[Docker 验收脚本](../scripts/check-mcp-config.cjs)

### 用户 MCP 授权列表和撤销（阶段 0094）

Rust 格式检查和全目标全特性 Clippy 通过，工作区全特性测试 401 项通过。测得未登录 401、跨用户撤销 404、重复撤销保留首次时间、用户指纹及管理员角色失效、过期与撤销分别展示。原页面在 `easyapi-mcp94:local` 的 1280px 和 390px 完成列表、取消、确认与刷新。首次脚本跨宿主机与运行中容器写 SQLite 后读取返回 503；改为停库准备合成数据、启动后重新登录，两种尺寸均通过。Vue 完整套件上次为 110 项失败、7 个运行错误。[Rust 契约](../tests/auth_http/mcp_grants.rs) · [Docker 页面验收](../scripts/check-mcp-grants.cjs)

离线迁移使用本阶段宿主 CLI 和上一阶段镜像 `easyapi-blacklist93:local` 运行 SQLite `0074` 的候选库与恢复演练，退出码 0。两次候选构建及另目录恢复备份均核对了 PostgreSQL 中三条合成授权的 12 个字段。当前各配置合计匹配上游 181/759 个方法与路径。[迁移报告](migration-report.md)

### 系统设置中的注册邮箱黑名单（阶段 0093）

Rust 格式检查、全目标全特性 Clippy 和工作区全特性测试通过，共 400 项。沿用原 Vue 页面，本阶段运行上述实际浏览器流程；完整前端套件最近结果仍为 2,137 通过、110 失败和 7 个运行错误。已注册路由在各配置下合计匹配 179/759 个上游方法与路径。

原页面 `/admin/settings/access` 在 Docker 镜像 `easyapi-blacklist93:local` 上完成桌面与手机操作。管理员可保存、暂缓、重新检查并确认禁用；保存后原用户仍可访问面板，确认后同一会话被拒绝。20,000 个地址可保存，20,001 个有效地址会拒绝整次替换。批量禁用按原始数组长度检查上限，重复提交只计算首次状态变化。固定版 Go/PG 对照验证普通邮箱的点号、Gmail 别名、非法 UUID 造成整批失败、管理员豁免与 MCP 授权撤销。[浏览器及边界测试](../scripts/check-email-blacklist.cjs) · [固定版数据库对照](../scripts/legacy_proxy_edit_test.go) · [Rust 契约](../tests/auth_http/email_blacklist.rs)

### 管理员保存 Key 分组（阶段 0092）

最终源码通过 `cargo fmt --all -- --check`、全目标全特性 Clippy 和工作区全特性测试，共 399 项通过。固定上游 759 个方法与路径中默认匹配 171 个，各配置合计 175 个，584 个待接入。

固定上游 Go 服务在 Docker PostgreSQL 16 实测：有序绑定 A、B 后，旧接口单改主组 B，读回主组 B、列表 A、B。清空绑定后原专属组授权仍存在。Rust 契约覆盖普通会话拒绝、重复组、订阅资格、重置限速后分组失败和目标组授权回滚。原 Vue 弹窗在最终镜像 `easyapi-key-groups92:verified` 的 1280px、390px 都完成选择两组、保存、持有人读回及清空。[固定版对照](../scripts/legacy_proxy_edit_test.go) · [HTTP 测试](../tests/auth_http/admin_user_keys.rs) · [浏览器复验](../scripts/check-admin-key-groups.cjs)

本地 Compose `http://127.0.0.1:56758/health` 返回 200。`0072` 升级和从旧快照退回原镜像后，使用原个人 Key 和主分组的断言通过。本阶段沿用上一阶段的前端构建；Vue 全量套件上次运行有 110 项失败和 7 个运行错误。[升级与回退](../scripts/check-key-group-upgrade.cjs)

### 管理员查看指定用户的个人 API Key（阶段 0091）

本地 Compose 镜像 `easyapi-keys91:local` 已启动，`http://127.0.0.1:56758/health` 返回 200。授权测试覆盖未登录 401、普通用户 403、待合规确认 423、跨用户隔离、软删除、分页和排序。合法但不存在的用户 UUID 返回空页，非法 UUID 返回 400。旧镜像 `easyapi-rate90:local` 的原菜单在桌面和手机上均返回 404，新镜像均返回 200，显示指定用户的合成 Key。截图已遮盖凭据缩略值。[浏览器复现](../scripts/check-admin-user-keys.cjs) · 桌面前（历史截图未归档） · 桌面后（历史截图未归档） · 手机前（历史截图未归档） · 手机后（历史截图未归档）

Rust 全特性工作区测试 398 项通过，Clippy 通过。前端类型检查与生产构建通过，原弹窗专项 4 项通过。完整 Vue 测试为 2,137 通过、110 失败，另有 7 个运行错误。上一阶段为 2,133 通过、114 失败、7 个运行错误。固定版 98 个视图和 247 个组件文件均在。路由核对为默认 170、各配置合计 174、上游 759。管理员修改 Key 分组、含多分组的旧 Key、最近使用 IP 与实际并发尚待验收。[Vue 专项](https://github.com/AsukaCC/EasySub2api/blob/895bbb145330b837e5bee817749dda7a13326dac/frontend/src/components/admin/user/__tests__/UserApiKeysModal.spec.ts) · [HTTP 契约](../tests/auth_http/admin_user_keys.rs)

### 批量编辑账号计费倍率（阶段 0090）

0091 镜像另以同一合成 PostgreSQL 源联合复验管理员 Key 目录与账号倍率。候选库和另目录恢复副本的专项断言均通过，包含旧密码与二次认证、旧个人 Key 和原 Go 账号文件、恢复后倍率 `0.3756` 及按筛选改零。[数据核对与回退](migration-report.md)

在仓库 Dockerfile 构建的 `easyapi-rate90:local` 上，1280px 桌面按勾选、按筛选分别提交 1.25 和 0.37，390px 手机分别提交 2.75 和 0。四次均检查取消、请求范围、响应、列表刷新、详情及原导出文件；筛选外的账号配置保持原值。强停重启后零倍率仍在，独立卷恢复后读回备份时的倍率。普通用户的写入请求返回 403。复现命令为 `node scripts/check-account-bulk-rate.cjs easyapi-rate90:local`。[Docker 演练](../scripts/check-account-bulk-rate.cjs)

固定版 Go 与 PostgreSQL 16 对照通过，包含 `NUMERIC(10,4)` 的舍入边界、上限溢出及同步冲突。原请求数字先按 Go 的 `float64` 输入表示解码，随后进入 PostgreSQL 十进制定点列。`1.234549999999999999999` 实际落库为 `1.2346`，`-1e-999` 实际落库为零。批改受保护账号时按唯一账号数报告冲突。[上游对照](../scripts/legacy_proxy_edit_test.go) · [Rust 契约](../tests/auth_http/account_bulk_rates.rs)

### 批量编辑账号调度字段（阶段 0089）

在原批量接口上，新契约用例首次收到 400。接入四个字段后，同一测试通过。Rust 检查普通账号负并发、布尔或字符串 `true` 的防降级规则、负优先级、非正负载因子、超过上限、非法状态、输入类型与整批回滚。SQLite `0071` 升 `0072` 后读回全部旧字段及周用量观测，外键检查通过。固定版 Go + PostgreSQL 16 的对照用例验证了普通和受保护账号的写入、超限失败以及 0 保留原负载因子。[Rust 契约](../tests/auth_http/account_bulk_update.rs) · [Go 对照](../scripts/legacy_proxy_edit_test.go)

仓库 Dockerfile 构建的 `easyapi-scalar89:compose` 在独立卷上完成升级、原 Vue 桌面勾选两行、手机按筛选编辑、取消、越权拒绝及详情核对。桌面提交并发 7、优先级 11、负载因子 18、停用；手机改为 3、5、负载因子留空和启用。重启后负载因子仍为 18，筛选外账号的配置未变。另目录恢复读回桌面提交的四个值，旧版镜像从操作前快照恢复为原值。可用 `node scripts/check-account-bulk-fields.cjs easyapi-scalar89:compose easyapi-groups88:compose` 复验。[桌面、手机及恢复脚本](../scripts/check-account-bulk-fields.cjs)

在 SQLite 3.51.1 上用 10,000 行账号数据和 10,000 条子表观测，在 `DROP TABLE` 之后、重命名前终止迁移进程。重开验证旧表结构和逐行数据，再运行相同 SQL 的单次耗时为 0.132 秒。升级后所有旧字段、周观测、外键与 `integrity_check` 均通过。范围检查确认固定上游的 98 个视图和 247 个组件均在。[中断脚本](../scripts/check-account-settings-upgrade.py)

前端 `pnpm typecheck`、`pnpm build` 以及原批量弹窗、工具栏、列表的 51 项专项测试通过。最近一次同一版 Vue 源码的全站 Vitest 实测 2,133 项通过、114 项失败，另有 7 个运行错误。逐名比对，所有失败均可在固定上游输出中找到。仓库 Compose 的独立测试卷已启动，回环健康检查、前端首页、安装页面及安装状态均返回 200。Rust 路由注册情况可用空库复验，未登录即可运行这个进程内清单工具。[HTTP 注册清单入口](../scripts/check-http-scope.py)

Rust `cargo fmt --all -- --check`、全特性 Clippy（警告视为错误）及 `cargo test --workspace --locked --all-features` 通过，阶段 0089 共通过 393 项。在本机用 Go 的 `Routes()` 与 Rust 的匹配模板、`Allow` 方法集核对，安装前后共有 759 项上游 HTTP 契约。Rust 默认匹配 169 项，开启两条可选网关后合计匹配 173 项。工具只向进程内的空库路由器读取元数据，不需要登录，也不发起供应商请求。[Go 注册采集](../scripts/legacy_route_inventory_test.go) · [Rust 注册采集](../examples/http_route_inventory.rs)

### 批量替换或清空分组（阶段 0088）

固定版 Go 服务在临时 PostgreSQL 16 上使用真实账号和组 UUID 运行。重复组使该账号重绑失败，原绑定和原优先级仍在。某个账号不存在时，不影响同批其他账号；空组数组可清空绑定，不增加分组调度通知。验证不存在的组先于修改账号字段报错。SQLite 的通知写入和该账号的绑定替换共同提交，存储错误文本统一使用 `internal error`。Rust 旧处理器在新契约下返回 400；接入分组字段后分别检查返回 ID、绑定条数和优先级。[上游对照](../scripts/legacy_proxy_edit_test.go) · [Rust 契约](../tests/auth_http/account_bulk_update.rs)

本地 Docker 从阶段 0087 的卷升级后，以 1280px 桌面勾选两条账号，用原弹窗依次选择两个组，详情与写入顺序相同。390px 手机用搜索条件直接打开「更新账号」，只启用分组字段并留空，筛选命中的两条账号被清空，筛选外账号不受影响。两种尺寸均检查取消弹窗的零次写请求以及普通用户直达页的限制。强停重启读回空绑定，另目录恢复后以原管理员重新登录，读回原先两个绑定及优先级。另用阶段 0087 镜像还原操作前快照，三个账号及其空绑定与原值一致。原 Vue 弹窗、工具栏和页面批改的 3 个测试文件共 51 项通过。[本地浏览器与恢复演练](../scripts/check-account-bulk-groups.cjs)

仓库 Dockerfile 和 Compose 在随机回环端口、独立卷完成安装、管理员合规确认、旧账号文件导入、批量启停、批量绑组、详情读回及删除。原 Dockerfile 构建出的镜像 `easyapi-groups88:compose` ID 为 `sha256:155556ee9b16a3b35c9ab73780871bae5c0437a9f0435c4277857f19ca012dec`。复用宿主 Vue 产物的演练镜像 `easyapi-groups88:local` ID 为 `sha256:d96afa13c9d475f080b3600526013e651e8bbd41901cfc845ec1e0dd290d9894`。两个镜像均独立通过同一桌面及手机批量分组、备份恢复和回退脚本。

另在同一 Compose 镜像为 2,001 个新账号绑定旧组，再对其中 2,000 个筛选结果换成两个新组。批改过程中读取管理列表，随后发出 SIGKILL。重启后逐 UUID 核对，21 个账号有完整的新组和顺序，1,979 个仍有完整旧组。重发同一筛选请求用时 3.270 秒，2,000 个账号全部成功，筛选外账号保留旧组。中断前同时进行了 3 次列表读取，最慢 9.1 毫秒。数值来自本机一次性 SQLite 卷上的单次演练。[可复现的中断测试](../scripts/check-account-group-interruption.cjs)

### 批量启停调度与影子备份（阶段 0087）

固定 Go 服务和 PostgreSQL 16 实测了显式重复 UUID、紧凑大写 UUID、已归档与不存在 UUID、非法 UUID、按分组和平台筛选。未命中活跃账号时，服务仍按原始输入返回成功列表，调度通知表没有新增行。存在有效更新时，通知保留整个输入数组。测试首次共用临时 PG 库时，新增的批量通知影响了原代理测试的全表计数；按本用例账号清理通知后，整组测试通过。[Go 与 PG 对照](../scripts/legacy_proxy_edit_test.go)

Rust 的首个契约测试在未接入接口时收到 405。接入后验证管理员合规确认、普通用户拒绝、重复与别名、状态筛选、归档隔离、显式 ID 优先、临时禁调保留。用 SQLite 触发器拒绝调度通知写入时，整批开关回滚。原工具栏、批量编辑入口、跨页选择的 3 个 Vue 测试文件合计 15 项通过；范围脚本核对上游 98 个视图、247 个组件，缺失或空文件零个。[Rust 契约](../tests/auth_http/account_bulk_update.rs) · [Docker 页面演练](../scripts/check-account-bulk-scheduling.cjs)

固定上游的影子导出测试通过。Rust HTTP 契约分别按 UUID 和搜索导出，覆盖影子独有代理、不可解封的影子凭据及母子归档后的结果。阶段 0086 的早期镜像在 Docker 实测仍导出了一条影子，该镜像不计为这项修复的证据。[导出契约](../tests/auth_http/account_export.rs) · [删除前后备份演练](../scripts/check-account-delete.cjs)

本地 `linux/arm64` 镜像 `easyapi-bulk87:local` 的 ID 为 `sha256:8e3913aca15964e442e207f3bb5021196bdf23374bc458d3d2e56e731dd21676`。1280px 原页面勾选两行停调，390px 手机搜索后跨页选中 1,001 个账号全部停调，再在桌面恢复两行。强停、重启及另目录恢复后，按 UUID 读回 999 个停调账号，筛选外的账号保持启用。两种宽度的普通用户直达管理页都被拦截。首次浏览器脚本在搜索刷新前勾选，遇到选中状态被清空，现等待实际筛选响应。恢复演练首次复用了快照前的会话，收到 401，改用原管理员重新登录后通过。[批量启停演练](../scripts/check-account-bulk-scheduling.cjs)

同一镜像的桌面和手机从原页面下载影子备份，文件内的账号和代理均为空，跳过数量为 1，页面显示原提示。另在手机选中 2,000 条筛选结果后批删，已有 18 条提交时强停进程。重启后重发相同 UUID 集合，1,982 条归档成功，18 条返回原“账号不存在”错误。所有 2,000 条计划和结果均已清理，已结算的两笔用量和钱包余额均经恢复核对。[中断与恢复演练](../scripts/check-account-delete.cjs)

使用仓库 Dockerfile 分别构建 Rust 与 Vue 阶段，再通过原 Compose 配置在新卷启动。健康检查、浏览器 HTML 入口、安装、管理员登录、账号文件导入、批量停调和删除通过。首次并行编译使本地 Docker 响应变慢，已中止该构建；冒烟脚本随后改用回环直连，并为页面请求发送 `Accept: text/html`。Compose 镜像为 `easyapi-bulk87:compose`（`sha256:8a5f77ae1674754252d277efea1c029916bd1a1e391fd36c268ac2604ffaa062`）。其前端文件数与宿主产物均为 280，文件哈希存在差异；已在 Compose 构建出的镜像上单独复跑上述桌面、手机和快照启停流程。

### 单条和批量删除上游账号（阶段 0086，SQLite `0071`）

实现前，批删收到 405，单删未返回原成功消息。Rust 契约覆盖匿名 401、普通用户 403、未确认合规 423、非法路径 400、批量含非法 UUID 时的整体 500，以及单删不存在 UUID 的成功响应。已验证别名、去重排序、母账号和影子同时勾选、单删影子、真实 SQLite 故障下的母子回滚、未选账号隔离、并发重复删除和批次中途撤销权限。数据库错误文案使用 `internal error`。带原分组的通知与已有普通变更通知可同时保留。[HTTP 契约](../tests/auth_http/account_delete.rs) · [固定版 Go 与 PG16 对照](../scripts/legacy_proxy_edit_test.go)

本地 Docker 的 1280px 桌面和 390px 手机均通过原页面完成单删与批删。取消不发出写请求；两项中一项失败时，账号列表刷新，只剩失败账号被勾选，消除故障后再次确认即可成功。普通用户的两种入口均被拒绝。使用一个真实本地 HTTP 上游和普通用户个人 Key，先完成一次收费调用，再在第二次调用等待响应时从原页面删除账号。第二笔完成后产生单独一条用量和扣款，新请求返回 503，原有流水和未选账号的代理绑定、凭据、计划及结果均经过核对。[Docker 验收脚本](../scripts/check-account-delete.cjs)

范围脚本核对了上游 98 个视图和 247 个组件，缺失或空文件为零。本次沿用现有 Vue 产物。选中筛选结果和批量编辑两份 Vue 测试合计 13 项通过。账号行展示套件 10 项中 5 项通过，5 项失败，与阶段 0085 全站记录的失败名称逐项相符。另从固定提交解出原前端，在相同锁文件及依赖下直接运行原展示套件，得到相同的 5 个失败名称。它们涉及影子账号父级字段、账号名称链接和 Grok 方案展示，继续留在前端验收范围。[原展示用例](https://github.com/AsukaCC/EasySub2api/blob/895bbb145330b837e5bee817749dda7a13326dac/frontend/src/views/admin/__tests__/AccountsView.sparkShadow.spec.ts) · [迁移报告](migration-report.md)

前端类型检查通过。全站 Vitest 实测 2,247 项中 2,133 项通过、114 项失败，另有 7 个运行错误，失败名称与阶段 0085 一致。将固定提交的完整源码解到临时目录，使用相同依赖和同一组 worker 参数运行原项目全站套件，2,243 项中 2,121 项通过、122 项失败，另有 7 个运行错误。按文件与用例名比较，EasyApi 本轮的全部失败条目都能在固定上游输出中找到。专项测试首次只限制了最大 worker 数，Vitest 因并发参数冲突未收集用例；改为同时指定 `--minWorkers=1 --maxWorkers=1` 后得到上述实际计数。

### 批量重置账号状态（阶段 0085，SQLite `0070`）

固定 Gin 批量处理器覆盖 11 组输入，包括空数组、类型错误、忽略字段名大小写、重复字段、整体 null、元素 null 与部分失败。固定 Go 仓储另在临时 PG16 验证永久鉴权错误同时写错误和停调状态，紧凑大写 UUID 能清错，清理后仍停调；无对应记录和无效 UUID 会产生不同错误。Rust 对无效 UUID 和存储故障只给出通用错误文字，原标识保留在 `account_id`。部分无效 JSON 的语法错误文案统一为 `Invalid request`。[Go 处理器对照](../scripts/legacy_proxy_wire_test.go) · [Go 仓储对照](../scripts/legacy_proxy_edit_test.go)

实现前两个 Rust HTTP 契约测试在管理员会话下均收到 405。实现后验证 401、403、423、输入校验、重复提交、部分成功、单账号故障回滚、并发重试和事件去重。撤销合规确认后，即使请求只含非法标识也不能继续；若在某个账号状态提交时撤销，下一账号保持原状。另在回环上游复现永久 401 后开关仍为真的旧行为，现已修正。401 和三类永久 400 均验证批量清错后仍不能调用、管理员显式启用后可重新选路；普通参数 400 不会关闭账号。[HTTP 契约](../tests/auth_http/account_batch_reset.rs) · [网关回归](../tests/auth_http/account_recovery.rs)

本地 `linux/arm64` 镜像 `easyapi-batch85:verified`，ID 为 `sha256:8d36b3a4d4c53da2e475d1c2928488d79679e92420e3d5df8570cc3b3469c7dc`。本次沿用上阶段构建的 Vue 静态产物，镜像内 280 个文件与产物逐文件 SHA-256 相符。范围检查保留上游 98 个视图、247 个组件，缺失或空文件为零。三个相关 Vue 测试文件 16/16 通过。

Docker 中以普通用户的个人 Key 触发真实回环 401。1280px 桌面勾选两个账号，取消确认未发出写请求。数据库拒绝其中一个账号的更新时，另一项成功提交，原页面保留两个勾选并显示部分失败数量；解除故障后重试成功。永久错误留下的调度开关需单独启用，随后回环返回正常。390px 手机通过卡片和「选中全部结果」读取两个分页，提交的 UUID 集合与筛选所得 1,001 条完全相符，未选中账号保持原状态。此次从浏览器确认到收到批量响应为 0.891 秒，使用本机 Docker 和一次性卷。两个尺寸均验证普通用户直达管理页被拦截。[本地 Docker 验收脚本](../scripts/check-account-batch-reset.cjs)

Rust 默认配置通过 355 项，启用全部特性通过 383 项。已运行 `cargo fmt --all -- --check`、默认及全特性的全目标 Clippy（警告视作错误），以及 `cargo test --workspace` 和 `cargo test --workspace --all-features`。扩展的 Docker 演练通过个人 Key 发送一次付费 Messages 到回环上游，确认只有一条用量和一次扣款。再分别触发 401、402、403，批量清错并手动启用。加入全字段账本对账后复跑，手机端重置 1,001 条用时 0.625 秒。清错、强停重启以及新旧镜像分别恢复操作后快照后，用量、钱包余额表和扣款流水均与扣款后的记录相符。操作前快照单独恢复后，用量和扣款均为零，余额等于开户金额。[浏览器和计费演练](../scripts/check-account-batch-reset.cjs)

固定 Go 服务与 PG16 仓储的 10 个顶层对照用例通过。其中清错用例经原 `ClearAccountError` 服务入口验证 UUID 别名、恢复状态及保留停调。下一流程的原删除服务用例验证母账号和 Spark 影子均软删除，两者的分组关系、定时测试计划及关联的测试结果均清除，调度通知带各自原分组。按原结果 ID 复查，未选账号的测试结果仍在。对同一缺失 UUID 连续单删两次，只有一条空载荷的待处理通知。批量预查用紧凑大写别名不能匹配返回的标准 ID，传非法 UUID 则整次查询报错。原 Go 的三个批量删除处理器用例也通过。Rust 删除接口仍待接入。[固定 Go 服务与数据库对照](../scripts/legacy_proxy_edit_test.go) · [本地 PG16 复测脚本](../scripts/check-upstream-proxy-edit.py)

前端类型检查通过。全站 Vitest 共 2,247 项，2,133 项通过、114 项失败，另有 7 个运行错误；失败用例名称与阶段 0084 一致。可用 `node scripts/check-account-batch-reset.cjs easyapi-batch85:verified easyapi-recovery84:verified` 复测 Docker 页面和还原，需本地 Playwright 及 Chrome。联合迁移命令为 `python3 scripts/check-proxy-wire.py <固定上游目录> --migrated-candidate easyapi-batch85:verified`。[迁移报告](migration-report.md)

### 单账号异常状态恢复（阶段 0084，SQLite `0070`）

固定 Go 处理器与服务对照了无截止、已到期、空原因、纯文本、JSON 和 JSON 中截止时间已过六种状态，以及重复恢复、清限流和清临时禁调。Rust 契约从路由缺失的 404 开始，验证了匿名 401、普通用户 403、合规确认前 423、无效标识 400、缺少账号 404，以及 DELETE 对有效但缺失的标识返回 200。并发恢复、事务内写事件失败、模型时间清理及另一个账号隔离均有回归测试。阶段 0083 的待处理通知缺少去重，本次补测同一账号去重和释放去重键后再次入列。[固定版对照](../scripts/legacy_proxy_wire_test.go) · [恢复契约](../tests/auth_http/account_recovery.rs) · [通知去重](../tests/auth_http/account_schedulable.rs)

另在固定源码直接运行五项 Go 服务单测。规则作用范围、模型缺失和 OAuth 错误恢复相关的四项通过。`TestAdminService_ClearAccountError_AlsoClearsRecoverableRuntimeState` 期望额外调用一次 `ClearAntigravityQuotaScopes`，实测零次。该版本的服务实现只调用清错误、清账号限流、清模型限流、清临时禁调。Rust 按这个版本实际执行的调用实现；Antigravity 专属配额仍需在对应平台流程核对。[固定版原测试](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/admin_service_clear_error_test.go#L81) · [固定版清理实现](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/admin_account.go#L1340)

本地 `linux/arm64` 镜像 `easyapi-recovery84:verified` 的 ID 为 `sha256:36729d103409ef42aa2c91bdd53174afd0e105928f1971e3705de525ecdc7785`，镜像内 280 个静态文件与前端构建产物逐文件 SHA-256 相符。通过普通用户个人 Key 调用计数接口触发账号禁调，原页面在 1280px、390px 均能打开详情、关闭后重看、恢复后刷新，并保持手动停调设置。桌面写入故障返回真实 503，解除故障可重试；请求在途按钮禁用。两个尺寸均验证普通用户直达管理页被拦截。[本地浏览器和网关演练](../scripts/check-account-recovery.cjs)

回环上游另覆盖同一模型的两个别名共同冷却、其他模型仍可调用、明确模型缺失的 404、官方 429 窗口优先于自定义规则、529 过载和 401/402/403 凭据或账单错误。验证从行菜单解除官方限流、单独清限流保留错误状态、阶段 0084 的清错误测试当时可直接再调用。阶段 0085 按固定 Go 仓储修正永久错误的停调写入，清错后需重新启用。规则匹配最多读取 64 KiB 上游错误体、最多等待 250 毫秒；官方响应头足以确认的限流会先落库。管理员可以看见规则关键词、序号及 HTTP 状态，测试使用了上游私密标记，检查网关响应、账号详情、模型规则导出和服务日志均未回显该标记。范围检查保留上游 98 个视图、247 个组件，缺失或空文件零项。三个相关 Vue 测试文件共 16/16 通过。临时禁调弹窗原测试曾因检查旧 CSS 类失败，现检查原页面实际使用的加载组件，并验证过期请求不会结束当前加载。[弹窗测试](https://github.com/AsukaCC/EasySub2api/blob/895bbb145330b837e5bee817749dda7a13326dac/frontend/src/components/account/__tests__/TempUnschedStatusModal.spec.ts) · [范围检查](../scripts/check-ui-scope.sh)

在同一独立卷开启非流式 Messages，使用相同账号和普通用户的个人 Key 调用已配置价格的 Haiku 模型。上游拒绝的 429 触发了同一条账号规则，钱包扣款行数为零。恢复后，一次成功响应返回 70 个输出 token，重复使用同一幂等键返回 409，扣款行数保持为一。另核对明确模型 404 的两个时间戳相差 1,800 秒，并检查应用标准输出、标准错误和备份文件均无上游私密标记。[Docker 演练脚本](../scripts/check-account-recovery.cjs)

前端类型检查和生产构建通过。全站 Vitest 共 2,247 项，2,133 项通过、114 项失败，另有 7 个运行错误。与阶段 0083 对比失败用例名称，少了上述弹窗加载态用例，没有新增失败名称。全站失败仍需随对应模块修复。

Rust 默认工作区 352/352，全特性工作区 380/380。`cargo fmt --all -- --check`、默认和全特性两次全目标 Clippy（`-D warnings`）通过。重复本阶段浏览器与网关演练可运行 `node scripts/check-account-recovery.cjs easyapi-recovery84:verified easyapi-schedule83:verified`，需本地 Docker、Playwright 和 Chrome。用户与账号文件联合演练使用 `python3 scripts/check-proxy-wire.py <固定上游目录> --migrated-candidate easyapi-recovery84:verified`。[迁移记录](migration-report.md)

### 账号行内调度开关（阶段 0083，SQLite `0069`）

固定版 Gin 处理器的 12 组输入均通过。缺失字段、整体 null、首次字段为 null 都关闭。字段名忽略大小写。重复字段中的 null 保留前值，第二个 JSON 值或尾随文本不参与解码，字符串布尔值和空请求体返回 400。Rust 在接入前的两个 HTTP 契约测试均因缺少路由收到 404。接入后验证匿名 401、普通用户 403、管理员未确认合规 423、无效 UUID 400、已归档或不存在的账号 404，读取请求体期间撤销合规确认也会阻止写入。部分畸形 JSON 的 400 文案统一为 `Invalid request`。返回字段与本版本账号详情对照。上游特有的 Grok 模型诊断、Anthropic OAuth 窗口费用、活跃会话和 RPM 尚待各自实现。[Go 处理器对照](../scripts/legacy_proxy_wire_test.go) · [Rust 接口用例](../tests/auth_http/account_schedulable.rs)

注入调度事件写入错误后，账号详情、开关与更新时间都回滚。阶段 0083 的重复提交和并发同值测试曾要求每次插入通知。阶段 0084 按固定 Go 仓储修正为待处理通知去重。状态筛选覆盖仍在临时禁调、仍在限流、禁调到期、手动停调和已停用账号，并检查列表上的到期字段。回环验证曾复现手动启用后仍在临时禁调期的账号收到 Anthropic 请求，修正条件后在截止前返回 503，到期时恢复调用。开关变化期间已经开始的请求可以正常结束。[选路](../src/accounts/dispatch.rs) · [在途请求用例](../tests/auth_http/count_tokens.rs)

本地 Docker 镜像 `easyapi-schedule83:verified`，ID 为 `sha256:efb35810dd8b94107cc5ccecf072f0c323a7b1d1d33ebdda824d588b29e914e8`。镜像内 280 个静态文件均与本次 `pnpm build` 产物逐文件 SHA-256 相符。1280px 桌面行和 390px 手机卡片使用原按钮，验证请求在途时锁定、服务端真实回滚后的错误提示、成功后刷新，以及普通用户直达管理员页面的权限限制。用普通用户个人 Key 实际调用 `/v1/messages/count_tokens`，本地模拟上游只收到 A、B、A 三次请求，两者都关闭时返回 503。[Docker 浏览器与网关演练](../scripts/check-account-schedulable.cjs)

账号页面专项 3 个文件共 18 项通过。原调度评分测试将旧列版本当作已迁移配置，曾错误地期望请求启用评分。夹具改为原页面当前的 `platform-type-split-v1` 后通过。Vue 类型检查、构建通过，范围检查为上游 98 个视图、247 个组件，缺失或空文件为 0。此次全站 Vitest 运行 2,247 项，其中 2,132 项通过、115 项失败，另有 7 个运行错误。与阶段 0082 日志逐条对比失败的文件和用例名称，本次少了上述一个列设置用例，没有新增失败名称。调度评分计算和批量启停仍在验收范围内。[列设置测试](https://github.com/AsukaCC/EasySub2api/blob/895bbb145330b837e5bee817749dda7a13326dac/frontend/src/views/admin/__tests__/AccountsView.schedulerScore.spec.ts) · [页面范围检查](../scripts/check-ui-scope.sh)

Rust 默认工作区 348/348，全特性工作区 376/376。`cargo fmt --all -- --check` 和默认／全特性两次全目标 Clippy（`-D warnings`）通过。新接口在用户与账号管理文件的联合迁移中还分别核对了首次导入和恢复前后的开关值，详见[迁移记录](migration-report.md)。复测浏览器和网关可运行 `node scripts/check-account-schedulable.cjs easyapi-schedule83:verified easyapi-proxy82:local`，需本机 Playwright 和 Chrome。联合演练入口为 `python3 scripts/check-proxy-wire.py <固定上游目录> --migrated-candidate easyapi-schedule83:verified`。

### 代理到期与账号恢复（阶段 0082，SQLite `0069`）

先在原 Rust 路由上运行新增 HTTP 契约，未登录调用恢复接口得到 404。接入后，未登录、普通用户、未确认合规说明的管理员分别收到 401、403、423。无效 UUID 收到 400。有效 UUID 缺少回退来源时，原错误原因为 `ACCOUNT_NOT_IN_FALLBACK`。固定上游 Go 的 PG16 扫描与连续改投套件通过；其独立解析器夹具涉及健康备用的两个断言需要显式设置 active 才能复现仓储行为，对照细节见阶段 0081 末尾。[Rust HTTP 用例](../tests/auth_http/proxy_expiry.rs) · [固定版 PG16 对照入口](../scripts/check-upstream-proxy-edit.py)

另有一项故障回归专门覆盖连续两次无法发布调度通知。第一版遇到未发布事件会提前结束下一轮扫描，第二条新到期的代理保持旧绑定。修正后，即使通知表继续拒绝写入，第二条也能改投；移除故障后两次实际变更合并为一个按账号 ID 排序的通知。[回归用例](../src/accounts/proxy_fallback/tests.rs)

原 Vue 的代理到期倒计时对剩余七天以上使用中性色样式。专项 Vitest 初次运行 41 项通过、1 项失败，失败用例仍期望旧类名 `text-gray-500`。核对原工具函数和 SCSS 后，将断言改为 `status-text--neutral`；五个相关测试文件重跑 42/42 通过。[前端断言](../frontend/src/utils/__tests__/proxyExpiry.spec.ts) · [原样式](../frontend/src/styles/_components.scss) · [到期展示](../frontend/src/utils/proxyExpiry.ts)

固定版 Gin 处理器独立验证了紧凑 UUID、无效 UUID 和恢复后再次调用。合法调用带损坏的 JSON 请求体仍返回 `reverted`，处理器按路径标识账号。Rust 的权限、未归档影子联动和并发恢复在 HTTP 层测试，源账号与影子写入中途的故障会回滚两者和单账号事件。[Go 请求对照](../scripts/legacy_proxy_wire_test.go) · [Rust 请求用例](../tests/auth_http/proxy_expiry.rs)

查询计划检查发现，新库在收集统计信息前可能优先使用状态索引，每分钟都遍历启用代理并另行排序。候选查询已显式使用 `active_proxy_expiry`；检查索引范围查询、空闲扫描遇到其他写者、后台改投保留首次来源、环路、归档节点、并发改配置和加密信封损坏时的单代理事务回滚。[扫描实现](../src/accounts/proxy_fallback.rs) · [仓储测试](../src/accounts/proxy_fallback/tests.rs)

最终本地 Docker 镜像为 `easyapi-proxy82:local`，实际 ID 为 `sha256:db54813d17560e6cb29edf170faa349f35b74c26de3986d2de2a0fe3d596d6c5`。在 1280px 桌面和 390px 手机上，从原代理列表核对过期状态和备用代理的关联账号弹窗，再从账号页显示代理列并点击「切回原代理」。两端都验证了来源提示、恢复后刷新及普通用户直达管理页被拒。另等到真实的下一次分钟扫描，验证连续改投；在汇总事件写入失败时强停，重启后补发，再次启动没有重复。用升级前后快照分别还原到新目录验证了旧绑定、回退来源与恢复按钮调用。注册的调度事件仍须对接后续消费流程，实际经备用代理转发模型请求仍待网关验收。[浏览器与 Docker 演练](../scripts/check-proxy-expiry.cjs) · [当前网关选路](../src/accounts/dispatch.rs)

另在本地 macOS 的 Rust 调试构建和临时 SQLite/WAL 库，用原文件接口导入 1,000 个各自加密的 API Key 账号，绑定同一条代理，账号未填计费探测快照。停服后在夹具中令它到期，重新启动，从创建进程到观察到已提交的汇总事件为 0.182 秒（每 20 毫秒采样）。对照 1,000 个首次来源、直连绑定和排序后的事件账号，逐项相符。该数值是一次本地样本；生产账号规模、长备用链及并发请求下的延迟分布仍待压测。

在 4 GB 的 Docker Desktop 虚拟机内，前后端同时编译期间出现 OOM，首次 PG16 迁移演练在建候选库时因源连接 EOF 中止。Docker 事件还记录了两个旧预览容器的 OOM。取消并行构建后，使用原容器和原卷恢复实例，回环端口 18093、18094 的健康检查均返回 200。两份预览库通过只读挂载的 SQLite `quick_check`，`foreign_key_check` 均为零行。后续使用 `pnpm build` 的产物作为镜像静态目录，在 Docker 内单作业编译 Rust；浏览器演练和 PG16 联合演练依次运行。迁移脚本可显式选择本地镜像，测试开始时记录实际镜像 ID。[联合演练入口](../scripts/check-proxy-wire.py)

整站运行 `pnpm test:run --maxWorkers=2 --minWorkers=1 --reporter=dot` 共 2,247 项，2,131 通过、116 失败，另有 7 个运行错误。与阶段 0080 的逐条失败标题相比，只消除了上述代理样式断言。前端类型检查和生产构建通过。原 98 个视图及 247 个组件均在，路由表、侧栏和功能开关文件匹配固定提交。[页面范围检查](../scripts/check-ui-scope.sh)

最终构建的 Rust 默认配置 `cargo test --workspace` 通过 345/345，全特性配置通过 373/373；`cargo fmt --all -- --check` 及两种配置的全目标 Clippy（警告视为错误）通过。联合演练指定上述镜像，临时 PG16 用户迁入、原 Go 文件互读、候选实例和新目录恢复实例的代理改投与切回均通过。验证还覆盖原密码、TOTP、个人 Key 权限和精确钱包对账。[迁移报告](migration-report.md) · [联合演练脚本](../scripts/check-proxy-wire.py)

### 代理质量检测（阶段 0081，SQLite `0068`）

Rust HTTP 契约先在缺少路由的版本复现 404。固定版 Go 服务包的 6 个质量评分与目标处理用例使用 `-tags unit` 运行通过。基础连接失败时只返回失败的基础项，原规则计算为 78 分、B 级。验证了 401、403、423、无效 UUID 的 400、记录缺失或已归档的 404，以及停用代理正常获得报告。[Rust HTTP 用例](../tests/auth_http/proxy_test.rs) · [固定 Go 测试](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/admin_service_proxy_quality_test.go)

固定 Go 服务另接入临时 PG16、可控探测器与观测缓存，验证停用代理可检测、单次质量报告会清除旧诊断编号、空时区保留最近已知值、缓存写入失败仍返回当次实测报告，归档后返回代理缺失。[PG16 对照用例](../scripts/legacy_proxy_edit_test.go)

本地镜像 `easyapi-proxy81:local` 的 ID 为 `sha256:a1e568a576b070744406d0023919a2e7304824f8edf1e42b598beb8d4fdd070d`。在 1280px 和 390px 原 Vue 页面验证了健康、混合结果和基础连接失败的报告、关闭后的行内评分，以及勾选、按筛选批量操作和空结果提示。桌面跨两页实际发起 201 个不同 UUID 的请求。TLS 测试使用短期本地 CA 和三个固定目标的回环应答，未访问真实供应商。证书验证保持启用，质量检测客户端可从部署环境的 `SSL_CERT_FILE` 加载额外可信证书。[页面与网络演练](../scripts/check-proxy-quality.cjs)

固定目标对预期的无凭据响应返回“通过”。单目标 429 告警得到 90 分、A 级，告警与挑战同时出现得到 60 分、C 级，告警、失败、挑战各一项得到 38 分、F 级。测试还覆盖 4 KiB 预览之后的提示词、8 KiB 正文之外的诊断编号、普通测试保留最近诊断编号、下一次质量报告将其清空。列表仅向前端返回摘要字段。[Docker 边界与缓存用例](../scripts/check-proxy-quality.cjs)

使用测试 CA 签发但名称不匹配的证书时，对应目标连接失败，其他目标仍通过。分别注入 SQLite 观测更新失败和 Go 缓存写入失败，两个服务均返回本次评分，原缓存保留旧值。延迟返回响应头、只发送部分响应体、途中修改端口、撤销会话及取消请求均已演练。超时只影响对应项，后续目标仍可测量。端点变化后旧结果未写入，撤销后返回 403，取消后测试服务观察到连接关闭。Rust 等待响应头的 10 秒预算包含建连与重定向，整个目标请求有 15 秒预算；与 Go 分别对传输阶段计时在慢建连场景可能存在差异。底层错误输出脱敏。真实供应商和生产批量负载仍待验收。[传输实现](../src/proxies/quality.rs) · [迁移记录](migration-report.md)

Rust 默认配置 337/337、全特性配置 365/365 通过，两种配置的全目标 Clippy 和 `cargo fmt --all -- --check` 通过。代理前端客户端 26/26 通过，原 98 个视图、247 个组件全部存在，路由表、侧栏、开关文件与固定提交一致。本轮沿用原前端。最近一次整站 Vitest 为阶段 0080 的 2,130 项通过、117 项失败，另有 7 个运行错误。阶段 0081 镜像已复测原连接测试、两个文件导入、PG16 用户迁入与独立目录恢复。[连接测试](../scripts/check-proxy-test.cjs) · [文件导入](../scripts/check-import-probes.cjs) · [联合迁移](../scripts/check-proxy-wire.py)

下一阶段的到期切换已取得上游对照结果。固定 Go 的纯函数用例 4 项通过，另 2 项预期选择健康备用但失败，样本构造时未设置启用状态。只在临时测试夹具中将状态显式设为启用后，原 6 项全部通过。使用真实 PG16 和显式启用的代理运行原到期集成套件后，直接回退、健康备用、保留绑定、仅通知变更账号、再次过期后的切换和恢复首次来源均通过。测试适配仅将旧夹具中的整数 ID 声明改为当前 UUID 字符串。此处记录阶段 0081 的 Go 基线，Rust 结果见阶段 0082。[PG16 测试入口](../scripts/check-upstream-proxy-edit.py) · [固定版解析器用例](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/proxy_fallback_test.go)

### 文件导入后的代理探测（阶段 0080，SQLite `0068`）

新增 Rust 用例先在旧实现复现两处差异：导入成功后未记录探测结果，读取请求体期间撤销管理员合规确认仍可写入。修正后两个入口均返回 423，数据库无新增记录。已验证新建、重复复用、复用状态写入失败、实际存储字段超长或含空字符、部分行失败、账号绑定和幂等回执。固定 Go 的两个 Gin 处理器对同一组合各返回新增 2、复用 3、失败 1。代理处理器按 B、A、B 复测，账号处理器复用时未调用复测。[Rust HTTP 回归](../tests/auth_http/import_probes.rs) · [固定 Go 对照](../scripts/legacy_proxy_wire_test.go)

在本地 Docker 的 1280px 和 390px 原页面，分别上传代理文件和账号文件并读取逐行错误。回环测试代理暂缓应答时，页面已取得导入结果，新增项可以与复用项并行探测。复用项按序读取各自的当前地址，等待期间编辑端口后，下一项使用新端口。代理引用写入失败和账号写事务提交失败时，数据库无半成品，回环服务的请求数也未增加。两次解除故障后都能重提。账号文件重放回执、普通用户访问两个管理入口、强停后重启和三次独立目录恢复均已演练。镜像为 `easyapi-proxy80:local`，本地 ID 为 `sha256:5382ee3c00e27a173b286b3ceda015caafb760875f2483e401e71e9f33f1c54d`。[浏览器验收](../scripts/check-import-probes.cjs) · [迁移记录](migration-report.md)

原前端的类型检查和生产构建通过。代理及账号客户端的 4 个测试文件共 33 项通过。页面范围检查核对 98 个视图、247 个组件，缺失或空文件为零，路由表、侧栏、开关文件与固定版本一致。整站 Vitest 第一次运行共 2,247 项，2,129 通过、118 失败，另有 7 个运行错误。与 0078 对照，多出设置页配额空值测试的 10 秒超时。该测试文件与上游 Git 对象一致，原配置下单独重跑该文件 43/43 通过。第二次整站运行 2,130 通过、117 失败，另有 7 个运行错误。逐条对照，第二次的失败标题与阶段 0078 一致，整站前端验收仍有待修复项。[设置页测试](https://github.com/AsukaCC/EasySub2api/blob/895bbb145330b837e5bee817749dda7a13326dac/frontend/src/views/admin/__tests__/SettingsView.spec.ts) · [页面范围检查](../scripts/check-ui-scope.sh)

Rust 默认配置通过 336/336，全特性配置通过 364/364。两套 `cargo test --workspace`、两套全目标 Clippy（警告视为错误）及 `cargo fmt --all -- --check` 均通过。最终镜像另复测了快捷添加和手动测试的桌面、手机流程。固定版 PG16 用户迁移、原 Go 文件互读和恢复实例的联合演练已通过。生产规模批次与真实网络的性能仍待验证。[快捷添加演练](../scripts/check-proxy-batch.cjs) · [手动测试演练](../scripts/check-proxy-test.cjs) · [迁移对账结果](migration-report.md)

### 手动测试代理（阶段 0079，SQLite `0068`）

新增 HTTP 用例先复现缺少路由时的 404。固定版 Go 服务连接临时 PG16，以可控探测器和缓存运行 `TestProxy`，验证了停用代理可以测试，成功耗时为零时单条响应省略 `latency_ms`、缓存保留零值，连接失败仍是正常业务响应，缓存写入失败仍返回实测结果。归档后查询代理报不存在。 [Go 对照](../scripts/legacy_proxy_edit_test.go) · [Rust 契约](../tests/auth_http/proxy_test.rs)

Rust 单条响应按固定版输出 `success`、`message` 和可选观测字段。失败消息保留协议状态码和固定格式的诊断说明，不回显代理凭据、响应体或底层连接 URL。列表显式按上游 DTO 选择字段；回归用例验证写入内部缓存的 `quality_cf_ray` 不会进入列表响应。 [探测实现](../src/proxies/probe.rs) · [列表 DTO](../src/proxies/repo.rs)

最终本地镜像为 `easyapi-proxy79:local`，摘要为 `sha256:b63380baf06ae85ca0dcdc96cd9017bf734e72e54adce300587bba99d544e645`。原 Vue 在 1280px 和 390px 验证了行内成功与失败、行上的延迟和失败提示、勾选测试、无勾选时按搜索测试以及空结果。桌面实际读取两页并分别测试 201 个不同 UUID。普通用户的页面直达与接口调用均被拒绝。仅容器回环代理应答固定探测地址。固定 Gin 实际路由还验证了紧凑 UUID、忽略请求体、失败结果的 200、非法 ID 的 400 和缺失代理的 404。 [页面和接口演练](../scripts/check-proxy-test.cjs) · [Gin 对照](../scripts/legacy_proxy_wire_test.go)

在回环代理延迟返回时，依次演练编辑凭据、撤销会话和客户端取消。用户名从带首尾空格改成同名的无空格值，旧探测结果未写入编辑后的代理。撤销已提交的会话后，返回 403，缓存无新增；取消请求后，假代理检测到连接关闭。另用独立 SQLite 写事务持锁超过 5 秒，复现缓存竞争导致 HTTP 503，修正后用 WAL 读事务复核会话与合规确认，仍可返回实测结果。锁释放后再次操作，列表恢复正常写入。 [HTTP 回归](../tests/auth_http/proxy_test.rs) · [锁争用与取消](../scripts/check-proxy-test.cjs)

最终镜像已复测标准创建和快捷添加的两个 Docker 浏览器流程。代理客户端 Vitest 26/26 通过。UI 范围检查核对原视图 98 个、组件 247 个，缺失或空文件为零；路由表、侧栏及功能开关文件匹配固定提交。本阶段前端源码无改动。上一次整站前端运行在阶段 0078，2,130 通过、117 失败，另有 7 个运行错误。 [代理客户端用例](../frontend/src/api/__tests__/admin.proxies.spec.ts) · [范围检查](../scripts/check-ui-scope.sh)

最终 Rust 默认配置 334/334，全特性 362/362。已执行 `cargo fmt --all -- --check`、默认和全特性的全目标 Clippy（警告视为错误）及两套 workspace 测试。PG16（固定版 332 个迁移脚本）、原 Go 文件、迁入管理员和恢复实例的联合验证也已通过。真实供应商网络和生产规模吞吐仍待验收。 [联合迁移结果](migration-report.md)

### 代理快捷添加（阶段 0078，SQLite `0068`）

新增契约用例先在缺少该路由的版本上复现 HTTP 405。固定提交的 Gin 实际处理器验证了省略媒体类型、字段名大小写、未知字段、标量 null 及整批类型错误。固定 Go 服务和 PG16 实测未知协议与零端口可以入库，过长协议或含空字符的协议在创建时失败。端口超出 int4 或主机、用户名、口令含空字符在判重查询时即失败。返回错误信息继续脱敏。 [Gin 对照](../scripts/legacy_proxy_wire_test.go) · [PG16 对照](../scripts/legacy_proxy_edit_test.go)

Rust HTTP 用例验证 401、403、423、并发批次同端点只建一条、停用代理参与判重、归档后可重建，以及凭据编辑后按新值匹配。注入导入引用写入失败时，该行整体回滚，后续行可创建；在两行之间撤销管理员确认，后续行收到 423。旧格式文件中的用户名保留首尾空格，补摘要时按原始凭据比较。使用 `EXPLAIN QUERY PLAN` 分别检查已有摘要和待补摘要的查询，两者都使用 `current_proxy_batch_match` 索引。生产并发量和大批量吞吐仍待实测。 [HTTP 回归](../tests/auth_http/proxy_batch_create.rs)

本地 Docker 镜像 `easyapi-proxy78:local` 的摘要为 `sha256:b2635d7c4441ba9af6f2f1b478bebae2355376ef2c1903b2920f074df5c92c82`。在 1280px 桌面和 390px 手机上，已实测取消、重新打开、无效输入禁用提交、文本内跨协议判重、部分新增和全部跳过的提示、列表刷新、回环代理探测、普通用户直达及 API 拒绝。强停重启后 UUID 保持一致。标准创建、幂等回执和旧新两版快照恢复也已复测。 [快捷添加](../scripts/check-proxy-batch.cjs) · [标准创建](../scripts/check-proxy-create.cjs)

前端类型检查与生产构建通过，代理 API 客户端 26/26 通过。整站 Vitest 共 2,247 项，2,130 通过，117 失败，另有 7 个运行错误。与阶段 0063 的失败标题集合逐项比较，没有新增或消失的条目。原视图 98 个、组件 247 个均存在；路由表、侧栏和功能开关文件与固定提交一致。 [范围检查](../scripts/check-ui-scope.sh) · [代理客户端测试](../frontend/src/api/__tests__/admin.proxies.spec.ts)

Rust 默认配置通过 332/332 项，全特性通过 360/360 项。已运行 `cargo fmt --all -- --check`、默认与全特性的全目标 Clippy（警告视为错误）、两套 workspace 测试。旧用户、钱包、个人 Key、固定 Go 账号和代理文件、批量创建及备份恢复的联合演练通过。手动连通性测试、质量检测以及其他未验收模块继续在完整范围内。 [迁移对账](migration-report.md) · [重构计划](rewrite-plan.md)

### 标准创建代理（阶段 0077，SQLite `0067`）

Rust 默认 workspace **328/328**、全特性 **356/356**（含默认用例），无忽略项。格式检查、默认和全特性全目标 Clippy（`-D warnings`）通过。空库创建和 `0066 → 0067` 升级均已覆盖，原归档标记、循环备用引用及历史账号外键保留，旧库升级后的创建回执与延迟缓存起初为空。[升级用例](../tests/session_upgrade.rs)

原接口的两项 HTTP 契约先在 Rust 上复现 405。新实现覆盖管理员会话及合规确认、大小写不同的 JSON 字段、空值、字段边界、备用引用、相同端点两次显式创建和带键并发重试。未指定预警天数时直接 API 保存 0。原表单发送 7。桌面表单选择 30 天并核对提交的时间戳，手机留空则提交 null。首次成功按管理员 DTO 返回，重试返回原始创建状态、原 UUID 和已掩码的密码。另验同键异参拒绝、失败退避、回执过期后再次创建，以及写回执失败时返回 503 和原版原因码 `IDEMPOTENCY_STORE_UNAVAILABLE`，端点和引用一起回滚。在中间件准入后、请求体收完前撤销合规确认，旧实现仍返回 200。创建事务复核确认后返回 423，代理和回执均无新增。检查合成口令和请求键在数据库文件和 WAL 中均无明文。[HTTP 契约](../tests/auth_http/proxy_create.rs)

固定版 Go 服务及 PG16 验证独立创建同端点、引用已归档备用代理，以及非标准 UUID 拼写在创建响应和随后读取时的差别。原 Gin 处理器和幂等协调器实际验证了首次返回凭据、第二次掩码、重放响应头，以及仅改名称首尾空格便触发冲突。[原创建回执夹具](../scripts/legacy_proxy_wire_test.go)

固定版对仍在处理的同键请求可返回冲突。Rust 通过 SQLite 写事务串行处理本地创建，提交后到达的同键同参请求读取回执。本阶段按固定版默认配置验证 24 小时回执和 5 秒退避。部署级强制幂等键和自定义 TTL 仍待验收。固定版对无效输入可能返回绑定或数据库错误详情，Rust 返回脱敏错误。连接失败仅展示通用失败原因，避免响应或代理认证信息进入错误文案。[上游对照](../scripts/legacy_proxy_edit_test.go)

原 Vue 在 1280px 和 390px 完成取消、标准添加、选择备用代理、刷新显示延迟，普通用户直达管理页及 POST 均被拒绝。HTTP 假代理只在容器回环地址应答，验证带保留字符的凭据、地理字段、首个响应超出 1 MiB 时退回第二个地址，以及不可达代理的失败状态。SOCKS5 和 SOCKS5H 都实际发送目标域名。手工控制慢响应，编辑已开始探测的端点后才放行结果，核对旧结果不会写回。HTTPS 代理的真实证书链、生产网络条件以及创建后进程在探测结束前退出的重调度均留待专项验收。[本地浏览器及网络演练](../scripts/check-proxy-create.cjs)

同轮全量测试再次复现并发安装返回 200 和 503。Rust 的第二个请求等待超过 5 秒就提前返回。固定版在安装锁上等待，取得锁后重新判断是否已安装。现已按原处理器的顺序修正。原断言保留，另用可控时钟验证等待 6 秒后仍会读取第一个请求的提交结果。[修正与回归用例](../src/setup.rs) · [固定上游安装锁](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/setup/handler.go#L253-L259)

本地 Docker 最终镜像 `easyapi-proxy77:local` 的摘要为 `sha256:d8ef61f42386c302f4cb9151608137b8f79140722ab932c274435e230e677905`。镜像通过并发安装、重启后原管理员登录及重复安装拒绝、创建、回执重放及两版快照恢复演练。

固定 PG16、原 Gin 导出的账号文件和代理文件、最终 Rust 候选库及恢复实例已联合跑通。恢复后重放原创建请求并核对凭据、主备代理 UUID、上游账号绑定、用户钱包与个人 Key。[联合迁移结果](migration-report.md)

范围检查核对 98 个原视图和 247 个组件，缺失或空文件为零。前端类型检查和构建通过，代理 API 客户端专项 26/26。整站前端重跑 `pnpm test:run --maxWorkers=2 --minWorkers=1 --reporter=dot` 得到 2,130 通过、117 失败，另有 7 个运行错误，失败名称与阶段 0063 的记录一致。代理到期徽章的其中一项断言期望 `text-gray-500`，固定提交的函数实际返回 `status-text--neutral`。两份文件都与上游一致。全站前端验收仍未通过。[徽章实现](../frontend/src/utils/proxyExpiry.ts) · [对应测试](../frontend/src/utils/__tests__/proxyExpiry.spec.ts)

### 代理管理的单条及批量删除（阶段 0076，SQLite `0066`）

最终 Rust workspace 默认 **322/322**、全特性 **350/350**（包含默认用例），无忽略项。格式检查与默认／全特性全目标 Clippy（`-D warnings`）均通过。本地 Docker 镜像 `easyapi-proxy76:local` 的摘要为 `sha256:d90f389c444d6efed0cc579fb1c9e30d40bc798c261951093a9225ee0a3292c1`。

[HTTP 契约](../tests/auth_http/proxy_delete.rs)先复现两个删除入口返回 405。七项专项覆盖管理员身份、合规确认、非法输入、占用冲突、重复删除、批量顺序与空切片序列化为 `null`。额外验证单项写失败后其他项继续、批量进行中撤去管理员合规确认后停止写入，以及文件导入与删除并发时不会把在用账号留在归档代理上。已归档账号和备用代理引用仍可通过原 UUID 对账，重新导入相同端点会获得不同 UUID，原账号包的回执重放也不会重建归档记录。相同端点有两个 UUID 时，归档其中一个后，公共端点键重新唯一，归档行私有别名失效。

直接调用原 Gin 处理器确认其按 JSON 读取不带媒体类型或标为 `text/plain` 的请求，也识别 Go 客户端产生的 `IDs` 及大小写变体。Rust 首次对这些请求返回 400；调整请求解码后继续沿用 8 MiB 请求上限、身份校验和同一事务处理。普通 Vue 客户端仍发送 `application/json`。[原处理器对照](../scripts/legacy_proxy_wire_test.go)

固定版 PG16 原服务与仓库实测同样会拒绝删除有直接账号的代理，重复删除和不存在的合法 UUID 均报告成功。批量按输入次序保留重复项，两边都接受 PostgreSQL 紧凑或分组 UUID；无效项逐条跳过。占用项的 reason 与原版一致，非法 UUID 的 reason 使用简短的类型错误，存储失败使用通用文案，避免把原始数据库错误复制到响应中。固定版新增对照及前期的三个关联用例均通过。[上游测试夹具](../scripts/legacy_proxy_edit_test.go) · [运行入口](../scripts/check-upstream-proxy-edit.py)

[浏览器与恢复演练](../scripts/check-proxy-delete.cjs)用 `easyapi-proxy75:local` 建立一个含五个代理及一个关联账号的合成实例，停机后由 `easyapi-proxy76:local` 升级同一卷。在原页面 1280px 和 390px 上，取消单条或批量确认均无删除请求，点击占用行显示提示。混合批次各删除一个、跳过一个，页面刷新并清空勾选。普通用户直达页面和两个写接口均受限。核对强停重启后的单条剩余代理、直接账号和备用 ID，新旧快照分别在新目录按版本恢复。旧镜像恢复新快照被版本校验拦截，目标数据库未发布。[数据库升级专项](../tests/session_upgrade.rs)

另在恢复副本从原 API 建立 2,000 个代理，提交整批删除。在 HTTP 回包之前强停容器，最终一轮重启后确认其中 **18 个**已归档、**1,982 个**仍可见。重新登录并按原顺序提交全部 ID，返回全部 2,000 个，跳过项为 `null`，列表清零。其他三轮分别在 25、15 和 20 个已提交处中断，均通过恢复。断点数量随运行时序变化。

最终镜像与固定 Go 代理和账号文件完成原页面导出、导入、重放及独立卷重启对账。固定版 UI 范围检查为 98 个视图、247 个组件，缺失或空文件为零。前端代理客户端专项 **26/26**；本轮未修改 Vue，整站上次有 117 项失败和 7 个运行错误。[互读演练](../scripts/check-proxy-wire.py)

平台用户迁移另以 Docker PG16 的 332 条上游迁移搭建旧库，执行 `smoke-legacy-users.py --creation-browser` 完整演练，退出 0。旧密码与 MFA、两名归档用户的独立身份、钱包余额和个人 Key 归属均已核对；桌面及手机新建用户的两笔开户流水在新目录恢复后仍各有一笔。该演练覆盖平台用户来源，代理文件的互读对账见上段。[旧用户迁移脚本](../scripts/smoke-legacy-users.py)

**联合演练也已通过。** `python3 scripts/check-proxy-wire.py "$UPSTREAM" --migrated-candidate` 在同一个 `0066` Docker 候选库核对两条迁移来源，整轮退出 0。迁入的普通用户直调账号导入得到 403。旧管理员通过原密码和 MFA 后先导入 Go 代理包，再导入绑定主代理的 Go 账号包，重复导入没有多建账号。归档备用代理后，以对应密钥恢复到新目录，原会话被拒；重新登录后核对平台用户数、一个旧用户的充值／赠送／冻结充值／冻结赠送／累计充值、该用户的个人 Key、主备代理及上游账号 UUID。授权导出的账号字段和凭据逐项与 Go 文件比较。只传递合成文件，报告中没有原始凭据。运行前先构建 `cargo build --locked --features legacy-postgres --bin easyapi --bin easyapi-users`，并准备固定上游检出、Docker、Chrome 和 Playwright。[原 Go 文件及候选库对账](../scripts/legacy_proxy_candidate_fixture.py)

复现升级和回退需保留本机的 `0065` 镜像与 Chrome、Playwright，运行 `node scripts/check-proxy-delete.cjs easyapi-proxy76:local easyapi-proxy75:local`。测试容器只发布到回环地址，临时容器和卷由脚本清理。

### 代理单条统计（阶段 0075，数据库 `0065`）

最终 Rust workspace 默认配置 **314/314**，全特性配置 **342/342**（包含默认用例），两组均无忽略项。`cargo fmt --all -- --check`、默认与全特性两次全目标 Clippy（`-D warnings`）通过。Docker 镜像 `easyapi-proxy75:local` 的本地摘要为 `sha256:b1204060c30114e11a91e29ff898e90251637a8b306188e58a16931ef38e116d`。

本轮复现命令（仓库根目录，`UPSTREAM` 指向固定提交的干净检出，Chrome 和 Playwright 供浏览器脚本使用）。

```sh
docker build -t easyapi-proxy75:local .
node scripts/check-proxy-edit.cjs easyapi-proxy75:local easyapi-proxy73:local
python3 scripts/check-proxy-wire.py "$UPSTREAM" easyapi-proxy75:local
python3 scripts/check-upstream-proxy-edit.py "$UPSTREAM"
cargo build --locked --bin easyapi --bin easyapi-users --features legacy-postgres
python3 scripts/smoke-legacy-users.py "$UPSTREAM" --creation-browser
```

其中 `easyapi-proxy73:local` 来自数据库版本 `0064` 的构建，用于从旧卷升级和在旧版恢复旧备份。

[统计 HTTP 契约](../tests/auth_http/proxies.rs)先复现未登录访问返回 404。该路径沿用原管理员权限与合规确认，非法 UUID 返回 400，合法但不存在的 UUID 返回带 `PROXY_NOT_FOUND` 的 404。样本包含同名代理、零绑定、已归档账号、异常状态和已暂停调度的启用账号。只有当前直接关联且未归档的账号计入总数；启用数按持久状态计算。账号状态记录缺失时返回 503。响应包含固定五个字段，历史请求数、成功率和平均延迟均为 `null`。[上游服务契约](https://github.com/AsukaCC/EasySub2api/blob/385a7400af04b522122bcf9343009d8519955719/backend/internal/service/admin_stats_test.go#L51-L74)

固定 Go 的 `TestAdminStatsProxyDoesNotInventHistoricalMetrics` 已通过。首次未传 `unit` 标签，上游包因缺少测试夹具未编译；最终使用 `-tags=unit` 和临时 overlay，仅编译原统计测试及其原始 SQLite 夹具函数，测试断言和服务源码均未修改。

最终本地镜像 `easyapi-proxy75:local` 已在原桌面和手机编辑演练上回归，并与 `easyapi-proxy73:local` 对测升级和回退。强停和恢复后按两个不同代理 UUID 核对总数与启用数分别为 2/2 和 0/0，三个历史指标均为 `null`；普通用户直调统计返回 403。[复现脚本](../scripts/check-proxy-edit.cjs)

同一镜像的 Go ↔ Rust 原格式演练通过。Rust 管理页面下载的代理包由固定 Go 处理器读写，再到另一 Rust 卷通过原页面导入并重跑；Go 账号包恢复后凭据与代理引用相符。[互读脚本](../scripts/check-proxy-wire.py)

平台用户独立执行 `python3 scripts/smoke-legacy-users.py <固定上游目录> --creation-browser`，退出 0。临时 PG16 使用固定版 332 条迁移，生成 `0065` 候选。登录与验证码重放、旧钱包与个人 Key、归档身份恢复，以及旧用户和新建用户重启后的余额对账均通过。所有演练只用合成数据。[用户迁移脚本](../scripts/smoke-legacy-users.py)

在一次性 `0065` 数据库中写入 50,000 条合成账号，用源码中的同一条聚合 SQL 核对目标代理的 1,000 个直接绑定和 500 个启用账号。本机 SQLite 3.51.1、WAL 的查询计划按代理主键、`upstream_accounts_by_proxy`、账号数据主键索引查找。预热一次后再读十次，中位数 15.97 ms。该测量仅覆盖本机 SQL 查询，未计 HTTP、鉴权或并发写入延迟。

本阶段保留原页面，统计只通过原有 API 客户端调用。前端代理客户端专项 26/26 通过。范围脚本核对固定版 98 个视图及 247 个组件，缺失或空文件为零，路由、侧栏和功能开关文件无差异。本轮未重跑整站前端套件；最近一次全量结果仍为 117 项失败、7 个运行错误。

### 代理编辑、绑定与回退（阶段 0074，数据库 `0065`）

- [原编辑窗的 HTTP 契约](../tests/auth_http/proxy_edit.rs)先复现详情和编辑路由缺失、重复端点返回 409。现覆盖身份与权限、到期日与备用字段省略和清空、无效字段、密码保留与轮换、并发部分更新、重复端点的独立 UUID 和唯一别名。两个旧文件导入口在改变代理状态时同样需要检查快照；契约先复现损坏账号密文时仍返回 200，修复后两个入口均返回 503 并回滚，修复记录后可以重试。绑定的 API Key 账号缺失加密记录时，编辑同样回滚。
- [事务测试](../src/accounts/proxy_change.rs)用 506 行合成账号检查直接绑定、未归档、账号类型和快照内容。501 行需刷新，两条持久通知分别含 500 个和 1 个 ID。第二条通知写入失败时全部回滚，重跑成功，再次执行不会多发通知；未变更的字段与凭据保留。Rust 侧的调度消费者与进行中探测结果的条件写回仍需单独验收。
- [固定 Go 与 PostgreSQL 16 的对照](../scripts/check-upstream-proxy-edit.py)验证修改后两个 UUID 可共享一个端点，账单与 Ollama 快照失效，旧身份发起的进行中写回被拒绝。原集成测试包仍含数值 ID 的夹具，直接编译失败。演练以临时 overlay 选择相关测试及夹具，将账单通知断言的两处 ID 切片类型适配为字符串，产品代码未改。三个顶层用例通过。另有两项固定 Go sqlmock 测试失败，其表达式只接受两个平台，固定版实际 SQL 包含六个平台。保留该差异。
- [Docker 原页面演练](../scripts/check-proxy-edit.cjs)使用 1280px 和 390px。桌面取消后重新打开仍是原值，保存改名、设置备用、清空到期日时请求省略口令。手机变更地址和口令并移除备用。普通用户直达管理页被拦截，直接写接口返回 403。强停、恢复新备份以及用旧镜像恢复升级前快照后，分别按原 UUID 核对账号关系与凭据。两个端点相同的 UUID 在新快照中均可还原。[迁移边界](migration-report.md)

### 代理管理页独立备份（阶段 0073，数据库 `0064`）

Rust workspace 默认 **306/306**、全特性 **334/334**（含默认）通过，无忽略项。`cargo fmt --all -- --check` 和默认／全特性两组全目标 Clippy（`-D warnings`）通过。

[HTTP 契约](../tests/auth_http/proxy_export.rs)先复现 GET 返回 405。实现后，按 ID 导出覆盖重复参数、逗号分隔、大小写、缺失目标与非法 UUID；按筛选导出覆盖跨页、协议、状态、名称、Unicode 大小写及排序。勾选主备两条时，导出范围内的备用名称；单独勾选主代理时省略该名称。空 ID 按原版回到筛选分支，混入非法 UUID 的请求整次拒绝。一次请求超过 10,000 条，或包含导入外壳的 JSON 超过 8 MiB，返回 413。损坏密文返回 503，均无部分备份正文。[会话测试](../tests/auth_http/mfa.rs)覆盖绑定状态、当前会话授权、另一个会话及授权过期。

[浏览器演练脚本](../scripts/check-proxy-export.cjs)使用本机 Docker 的临时源卷和目标卷。桌面 1280px、手机 390px 上，管理员取消验证码弹窗后均无下载。手机验证后重试相同选中 ID，文件仅含一条；桌面改为按名称筛选并排序，下载含主备的两条。目标端从原导入弹窗读取下载内容，首次创建 2 条，重跑复用 2 条，重启后按旧格式比较代理字段及备用关系。源库另有一个直接关联的上游账号，按关联数降序时主代理排第一，文件内账号数组为空。普通用户在两种宽度直达均离开管理页，调用接口返回 403。初次自动化用包含调整列宽按钮的表头做全名匹配而超时，改为点击表头文本后完成恢复演练。

**固定 Go 版本的互读。** `python3 scripts/check-proxy-wire.py <固定上游目录> easyapi-proxy73:local` 通过。将浏览器下载内容交给上游原版 Gin 导入处理器，使用空的内存测试存储隔离数据库和测速；处理器创建两条记录并解析出备用代理 ID。上游重新导出后，逐项与 Rust 文件比较，并在第二个 Docker 实例通过原代理弹窗导入和重跑。另由上游原「账号管理」处理器导出一条 OpenAI API Key 类型的合成账号，在目标端的原账号弹窗导入，回执为创建一个账号、复用一个代理。容器重启后，账号名称、并发、优先级、凭据和代理引用均与 Go 文件一致。Go 读写数据通过内存管道传递。固定上游自带的 5 个代理导入导出 handler 测试也通过。[跨版本演练](../scripts/check-proxy-wire.py) · [上游测试适配](../scripts/legacy_proxy_wire_test.go)

**平台用户迁移回归。** 在本地 Docker 的 PostgreSQL 16 临时源库应用固定版 332 条迁移，运行 `python3 scripts/smoke-legacy-users.py <固定上游目录> --creation-browser`，整轮退出 0。核对四种合成身份的旧 bcrypt 密码、MFA、验证码重放拒绝、精确钱包余额和个人 Key 归属；在恢复副本的原桌面／手机表单创建用户后，核对两笔开户入账，已迁用户的钱包保持一致。再次构建候选库、强停重启和新目录快照恢复均通过。两个已归档用户恢复后的原身份、独立 MFA 和审计逐项对账。[用户迁移演练](../scripts/smoke-legacy-users.py)

界面变化仅涉及导出确认后的二次验证。相同策略下，原页面显示授权不足的提示，适配后出现可操作的空验证码框。[桌面修改前](evidence/proxy-export/before-1280.png) · [桌面修改后](evidence/proxy-export/after-1280.png) · [手机修改前](evidence/proxy-export/before-390.png) · [手机修改后](evidence/proxy-export/after-390.png)

前端 `pnpm typecheck`、`pnpm build` 通过，固定版 98 个视图和 247 个组件均存在。整站 `pnpm test:run` 首轮 122 项失败、11 个运行错误；按历史相同的 2 worker 上限复跑，2,130 项通过、117 项失败、7 个运行错误。逐项比较失败测试名称，与历史记录一致。另单独复跑首轮额外失败所在的路由、设置以及代理导入测试文件，63/63 通过。全站前端验收仍未通过。

复现 Docker 演练可在仓库根目录构建本地镜像，随后运行 `node scripts/check-proxy-export.cjs <镜像标签>`。Node 需能加载 Playwright，`CHROME_BIN` 可指定 Chrome。截图来自只含合成数据的临时容器。数据库迁移和备份关系的顺序限制见[迁移报告](migration-report.md)。

### 账号与备用代理选择器（阶段 0072，数据库仍为 `0064`）

- 最终 Rust workspace 默认 **302/302**、全特性 **330/330**（含默认），均无忽略项；格式检查和两种配置的全目标 Clippy（`-D warnings`）通过。日志：`.cache/0072-verified-{default,all,clippy,all-clippy}.log`。

- [HTTP 契约](../tests/auth_http/proxies.rs)：补接口前匿名 GET 返回 404 而非 401。使用 24 个合成代理，验证 23 个启用项全部返回，不受分页参数影响，没有把已过期但状态启用的项筛掉；只对首个 `with_count` 参数的值恰为 `true` 时输出计数。计数排除归档账号，结果按创建时间降序；普通模式不输出计数字段。已确认合规的管理员可读既有管理 DTO，匿名、普通用户、未确认合规、无效管理 Key 加有效 JWT 均被拒绝。
- 首轮损坏密文的样本先被 SQLite 长度约束拦住，未真正触发接口。改为长度不变但认证无效的密文后，直接读取返回 503 而非部分列表；没有放宽完整性校验。无口令省略字段，有口令仅在授权管理 DTO 中保留，不输出存储密文和导入引用键。专项见 `.cache/0072-{red,final-contract}.log`。
- [Docker 原页面](../scripts/check-proxy-accounts.cjs)：在新卷从账号 JSON 导入一条启用、一条停用代理及三个账号。1280px 和 390px 均在「创建账号」选中启用代理，又在「创建代理 → 备用代理」选中同一代理，并取消。分别检验未带计数与带计数的原请求、无保存请求；重启后两个接口与重启前一致。原关联账号弹窗也通过。复现：`python3 scripts/smoke-setup.py --proxy-accounts`（需 Playwright 和 Chrome）；日志 `.cache/0072-docker-final.log`。
- 未改前端。固定上游的 98 个视图、247 个组件无缺失，路由、侧栏及功能开关文件未变。本阶段不验证保存表单、受限管理 Key、测速、质量结果缓存或上游调用；未重跑整站前端测试及 PG 候选迁移。

### 代理管理：导入后查看关联账号（阶段 0071，数据库仍为 `0064`）

- 最终代码的 Rust workspace 默认 **301/301**、全特性 **329/329**（含默认），均无忽略项；格式和两种配置的全目标 Clippy（`-D warnings`）通过。最终 Docker 另跑 `--admin-subscriptions-browser`：桌面及手机的批量订阅弹窗、响应丢失后同键重试和强停重启后的回执核对通过。见 `.cache/0071-candidate-{all,default,clippy,clippy-all,batch-docker}.log`。独立预览 [127.0.0.1:18096/setup](http://127.0.0.1:18096/setup) 已返回安装页 HTML，健康正常，未创建管理员。

- [HTTP 契约](../tests/auth_http/proxies.rs)先复现路由未注册：匿名请求为 404 而非 401。实现后，同名代理仍按 UUID 隔离，结果排除已归档账号、按账号 ID 降序且不受名字顺序影响。无备注时省略字段；逐项比对完整字段集合，不会附带凭据或代理信息。未登录、普通用户、未确认合规分别被拒；非法 UUID 为 400，合法但无关联项为 200 空列表，不完整的账号密文记录返回 503。见 `.cache/0071-{red,focused}.log`。
- [Docker 原页面](../scripts/check-proxy-accounts.cjs)：`python3 scripts/smoke-setup.py --proxy-accounts` 在新卷以原格式导入 3 个合成账号，其中 2 个引用同一代理。1280px、390px 均从原代理页点击非零账号数，弹窗显示两条记录及有／无备注的两种样式，不展示未关联账号；打开和关闭均未发送代理写请求。重启后直接查询与之前完全一致；临时容器及卷已清理（`.cache/0071-docker.log`）。
- 未修改前端。固定版 98 个视图及 247 个组件均存在且非空，路由、侧栏与功能开关文件未变。这个只读接口并不验证代理配置写入、质量检测、账号调度或受限管理 Key。
- 全特性回归发现批量订阅的确认请求有时排在 SQLite 写锁之后，直到前一批完成才重放 200。全套和原专项均复现（`.cache/0071-{all,overlap}.log`）。修复将本进程进行中请求的标记放在获取写锁之前；先在读事务核对管理员、合规、策略和已有回执，真正执行时在写事务再次授权。标记只用于拒绝重复工作，不能授权、重放或代替持久化回执。
- 第一版测试试图在前两项之间抢锁，重复运行发现测试本身也可能晚于整批完成。最终[并发契约](../tests/auth_http/admin_bulk_action.rs)先持有写锁，再同时发起两个相同请求。验证一方在锁释放前收到 409、不同参数得到键冲突、释放锁后另一方完成且可按原键重放。此专项连续通过 12 轮（`.cache/0071-overlap-barrier-repeat.log`），没有延长超时或放宽状态码。

### 订阅进度与摘要（阶段 0070，数据库仍为 `0064`）

- [HTTP 契约](../tests/auth_http/subscription_progress.rs)：补路由前 7 项因缺少接口失败，未发布的普通用户单条路由按预期返回 404。最终 10 项进度专项及[订阅功能开关测试](../tests/auth_http/subscriptions.rs)均通过。覆盖本人范围、排序、合规与权限拒绝、缺失与零值区别、归档组、未初始化窗口、展示归零但原始用量不变、定点余额与月累计、纽约夏令时的一次性日卡和多日窗口。法语请求的面板和摘要显示译名，原始进度保留组原名。
- Rust 默认 **300/300**，全特性 **328/328**（含默认），均无忽略项；格式、两种配置的全目标 Clippy（拒绝警告）及旧库迁移工具构建通过。中断前未完成的全套运行不计为通过；完整复测见 `.cache/0070-{workspace-retest,all-retest,clippy-all-retest}.log`。
- [本地 Docker](../scripts/smoke-setup.py) 用隔离卷安装，执行 `--consume-reset-card`。首次因 Node 找不到 Playwright 未完成；指定本机 Playwright 与 Chrome 后从空卷重跑通过。用卡前后直接核对两个用户端接口及管理员单条详情；原 Vue 在 1280px 和 390px 均取消后重新确认，强停重启后订阅、卡摘要、额度和周窗口截止时刻保持一致。运行日志：`.cache/0070-docker-retest.log`。容器与卷已清理。
- 本阶段未改 Vue。范围脚本核对固定版本 98 个视图和 247 个组件，无缺失或空文件。此结论不是全站 UI 验收，历史全站前端测试失败仍未关闭。真实支付渠道、邮件、受限管理 Key 和生产迁移不在本阶段验证结论内。
- [PG16 订阅对账](../scripts/legacy_admin_subscription_fixture.py)直接比较候选 HTTP 与旧库查询，不从被测 HTTP 反推预期额度。已验证有效／过期／已撤销项、两个用户的隔离、日用量 `9999999999.9999999999` 的精度、到期时刻、两次用卡后新目录的卡数与日用量；待项与已有待项接口交叉核对。该轮迁移走 API，不重复将原生 Docker 的页面结果计作旧库浏览器测试。日志：`.cache/0070-pg.log`。

### 管理员对已有订阅执行批量操作（阶段 0069，数据库 `0064`）

- [HTTP 契约](../tests/auth_http/admin_bulk_action.rs)：新增路由前 3 项测试均因 405 失败；并发测试单独复现重复请求错误返回 200。最终定向 5/5 通过：先校验整批、权限和来源，覆盖 1/100/101 项、四种操作、混合结果和幂等冲突。注入第二项回执写入故障，只回滚该项，重试补完且不重复撤销第一项。无键请求在第一项提交后取消等待，最后一项仍提交；有键批次进行中返回 409，完成后重放。日志 `.cache/0069-{red,concurrent-red,focused-final}.log`。
- [原弹窗浏览器测试](../scripts/check-admin-bulk-action.cjs)：1280px 和 390px 均实际提交调整期限、只重置周窗口、撤销、恢复，验证取消零写入、输入无效不能提交、已过期项缩短失败、成功行移出勾选和两个列表刷新。桌面在服务端完成后模拟丢失响应，参数被锁定，再次提交使用原键并返回重放标志。容器强停重启后逐一重放 8 份回执，核对两条订阅都仅缩短一天、卡摘要及未选窗口不变。未改 Vue；订阅相关 Vitest 12/12，98 个上游视图和 247 个组件无缺失。全站前端上次的 117 项失败、7 个运行错误未关闭，本阶段未重跑全站 Vitest。
- [PG16 迁移与恢复夹具](../scripts/legacy_admin_assign_fixture.py)：固定上游 332 条迁移、合成数据，未过期 3 条、可重放 1 条。核对导入错误被脱敏、处理中及不可用回执不会改变订阅、不同参数 409、新请求成功与失败各一项；强停后及恢复到新目录并重新双因素登录后，旧期限、卡与窗口不变、新期限及待项阻塞关系一致。PG 演练覆盖持久化回执；正在执行时的 409 和无键请求取消通过上述 Rust 契约单独验证。
- 范围限制：本阶段覆盖单进程、合规管理员 JWT 和默认可省略请求键模式，未验收受限管理 Key、强制请求键配置、多进程共写或长时间锁争用下的总响应期限。期限约束用于逐项业务写入，保存失败结果还需数据库可用。针对本地执行中的请求，`Retry-After` 提示为 1 秒，不模拟 Go 后台租约的精确剩余秒数；迁入的未知结果返回 503，不自动重做。

### 管理员批量分配订阅（阶段 0068，无新增迁移）

- [HTTP 契约](../tests/auth_http/admin_bulk_assign.rs)：接入前 4 项测试均因无 POST 路由返回 405；接入后 4/4 通过。覆盖 1/100/101 个输入、非法请求整体拒绝且零写入、普通用户／未确认合规／来源未核实、大小写 UUID 原键与重复出现、到期旧项重开和默认天数、逐项结果顺序及来源。注入写后投影故障只回滚对应项，前后其他项均可提交；第一项提交时撤回合规确认，后续项被拒。日志 `.cache/0068-{red,focused}.log`。
- 不复制底层数据库异常或驱动消息；已知业务冲突保留原错误码、原因及消息。单条订阅读取 `subscription.ID` 的契约不变；批量返回 `subscriptions[].id`，并包含非空或空的结果／错误数组。受限管理 Key、现有订阅的批量变更不是本项验收范围。
- 未改前端文件。订阅相关三份 Vitest 12/12 通过（`.cache/0068-vue.log`），固定上游 98 个视图、247 个组件无缺失。本轮未重跑全站前端，上次报告的 117 项失败和 7 个运行错误仍未关闭。
- [原生 Docker 冒烟](../scripts/smoke-setup.py)退出 0（`.cache/0068-docker.log`）：[原弹窗](../scripts/check-admin-assign.cjs)在 1280px 和 390px 各验证取消零写入，三人一批分别开通、排队、失败，两个列表刷新，弹窗显示错误且只留下失败用户；再次提交的请求体只含这一人。强停重启后直接开通者没有待项，排队者仍仅一条批量来源待项，失败者原待项原封不动。独立预览位于 `127.0.0.1:18095`，健康状态正常，安装页为 HTML 200，`needs_setup=true`，未初始化。
- Rust 默认 **284/284**、全特性 **312/312**（含默认），两次均无失败或忽略。格式、默认与全特性 Clippy（全目标、`-D warnings`）、`legacy-postgres` 构建均通过。日志：`.cache/0068-{tests,all,clippy,all-clippy,build}.log`。
- [PG16 合成旧库](../scripts/legacy_admin_assign_fixture.py)：在固定上游 332 条迁移构造的候选副本中，对同一禁用用户另选一个平台连续分配三次。响应计 2 次成功、1 次创建、1 次失败、0 次复用；最后状态为失败。强停后以及新目录恢复、重新双因素登录后，以相同 ID 复核两个平台的实际订阅及待项、旧期限、窗口、卡数和禁用状态。日志 `.cache/0068-pg.log`。

### 管理员单条分配订阅（阶段 0067，无新增迁移）

- [HTTP 契约](../tests/auth_http/admin_assign.rs)：接入前实际返回 405（`.cache/assign67-red.log`）。覆盖未登录、普通用户、未确认合规、来源未证明、无效请求及组状态，验证默认 30 天、同平台最晚到期的暂停项阻塞、异平台独立、并发抢同一待项仅一笔成功。注入写后响应生成故障，确认整次直接开通回滚。另校验旧项到期重开保留原分配人和卡，已有待项不阻挡无阻塞时直接开通。未新增数据库迁移、前端控件或功能开关。
- 原生 Docker 首轮在重新启动容器后的端口映射检查失败，尚未执行到分配弹窗（`.cache/assign67-native.log`）。脚本仅对空映射作有界等待，非回环映射仍立即拒绝。新卷重跑整轮退出 0（`.cache/assign67-native-retry.log`）：[原弹窗](../scripts/check-admin-assign.cjs)在 1280px 直接开通 13 天、390px 排队 7 天；每次先取消（无写入），再确认（一次 POST，两个列表刷新）。第三次分配返回 409；普通用户返回 403。强停重启后仍只有原先的一条订阅与一条待项，卡数为零。
- 独立预览只发布在 `127.0.0.1:18094`，健康检查、安装状态、HTML 安装页均返回 200；`needs_setup=true`，不创建预览管理员。范围检查 98 个视图、247 个组件无缺失，路由、侧栏及开关未变。订阅相关前端 Vitest **12/12** 通过（`.cache/assign67-vue.log`）；未重跑全站，上次的 117 项失败和 7 个运行错误未关闭。
- [PG16 恢复对账](../scripts/legacy_admin_assign_fixture.py)在固定上游 332 条迁移生成的旧库的 SQLite 副本执行。禁用用户先获一条新订阅，再获一条待项；第三次返回冲突。核对分配人、期限、零发卡、待项来源和阻塞关系，原订阅的窗口、卡与期限不变；强停与新目录恢复后再次核对，恢复库拒绝旧令牌，原管理员重新通过双因素登录。整轮退出 0，日志：`.cache/assign67-pg.log`。
- Rust 默认 **280/280**、全特性 **308/308**（含默认），无忽略项。格式检查、两套全目标 Clippy `-D warnings`、`legacy-postgres` 二进制构建通过。日志：`.cache/assign67-{tests,verified-all-tests,final-clippy,verified-all-clippy,build}.log`。首次全特性运行在旧卡导入测试打开副本时遇到 SQLite 锁，单跑通过；三份同类测试改用迁移器生成的独立 SQLite 快照。转换后首次复测暴露合成密钥文件命名不匹配，按迁移器约定修正后完整重跑通过。仅调整测试夹具，生产锁策略和密钥检查未放宽。

### 管理员单条通用额度重置（阶段 0066，无新增迁移）

- [HTTP 契约](../tests/auth_http/admin_reset_quota.rs)：默认及全特性配置各 **3/3** 通过。验证管理员权限、未确认合规 423、迁入库缺少来源证明 503、布尔字段缺省/大小写/重复/`null`、全选与单选、按站点零点重开日窗口、按操作时刻重开周/月窗口。并发重置不同周期都生效，未选的周用量保留；暂停和过期项可重置，撤销项返回 404，卡数与期限不变。SQL 写失败或更新后生成响应失败均回滚。同一请求键重复提交仍会清掉两次提交之间的新增用量，不能据此自动重试。错误类型沿用 400 和 `Invalid request:` 前缀，不逐字复制 Go 解析器的错误详情。受限管理 Key 不在本次已验证范围。
- Rust 默认 **277/277**、全特性 **305/305**（含默认），无忽略项。补强同键重试断言后，两种配置的专项和全套测试均重新运行并通过。`cargo fmt --all -- --check`、两套全目标 Clippy `-D warnings`、`legacy-postgres` 二进制构建通过。日志：`.cache/quota66-{final-tests,final-all-tests,contract,all-contract,final-clippy,final-all-clippy,build}.log`。
- [原生 Docker 冒烟](../scripts/smoke-setup.py)整轮退出 0。1280px 和 390px 原页面仍走直接重置周限额接口；通用 API 单独重置日/月，普通用户返回 403。GET 详情的周窗口、期限和 5 张可用卡不变；强停重启再读取，三个窗口、用量和卡摘要均相同。写入响应本身不查询卡账本。日志：`.cache/quota66-native.log`。
- 独立预览仅监听 `127.0.0.1:18093`；`/health`、`/setup/status` 和 HTML `/setup` 均返回 200，`needs_setup=true`。没有初始化预览管理员。本阶段未改前端；固定版 98 个视图、247 个组件无缺失，路由、侧栏和开关文件未变。订阅 API、批量操作及管理员订阅页的三份 Vitest 共 **12/12** 通过（`.cache/quota66-vue.log`）。未重跑前端全站 Vitest，上次报告的 117 项失败和 7 个运行错误仍未关闭。
- [合成 PG16 恢复演练](../scripts/legacy_admin_quota_fixture.py)：第一次在用宿主机时钟夹取容器月窗口起点的断言处失败（`.cache/quota66-pg.log`），未验证后续恢复。复测改由同一服务容器取微秒级 UTC 上下界，确认月窗口起点位于其间且与订阅更新时间完全一致。固定版 332 条源迁移生成的候选数据中，只有所选日/月用量清零，周用量、周窗口、期限和卡摘要不变；`SIGKILL` 后读取一致，新目录拒绝旧会话，重新通过双因素登录后仍一致。`smoke-legacy-users.py --subscriptions-browser` 整轮退出 0（`.cache/quota66-pg-clock.log`）。

### 管理员单条调整期限（阶段 0065，数据库 `0063`）

- [HTTP 契约](../tests/auth_http/admin_extend.rs)：覆盖真实延期路由的权限、合规、规范化 UUID、有效／过期／暂停／撤销项、非零整数范围和截止上限、有效期重算后待项的阻塞订阅与预计开通时间。[升级测试](../tests/session_upgrade.rs)从 `0062` 升级保留旧期限、软删除时间，不生成历史调整回执。
- Rust 默认 **274/274**、全特性 **302/302**（含默认），无忽略项。写回执时注入故障，期限和待项均回滚；移除故障后同时用同一键重试两次，只缩短一次、写一份回执，暂停状态保留。`cargo fmt --all -- --check`、两套全目标 Clippy `-D warnings` 及 `legacy-postgres` 二进制构建通过。日志：`.cache/extend65-final-{tests,all-tests,clippy,all-clippy}.log`。
- 原生 Docker 在 1280px 和 390px 提交[原调整弹窗](../scripts/check-admin-extend.cjs)，核对取消零写入、确认恰好一次 POST、刷新后卡数不变和截止时间变化。原页面无请求键；另用显式请求键验证强停重启后重放不再次调整。日志：`.cache/extend65-native-final.log`。
- 本机独立预览使用新卷，只监听 `127.0.0.1:18092`。`GET /health` 返回 200；`GET /setup/status` 为 200 且 `needs_setup=true`；以 `Accept: text/html` 读取 `/setup` 返回 200 和原 Vue 入口。未初始化管理员。
- [旧库恢复测试](../scripts/legacy_admin_extend_fixture.py)使用合成 PG16 和固定版 332 条源迁移。首次演练在只余一天的订阅上试图缩短三天，原页面拒绝，脚本误等 POST 而超时（`.cache/extend65-pg.log`）。修正后在 1280px 明确验证拒绝提示及零写入，再延长四天，在 390px 缩短两天。旧回执、过期订阅从当前时间续期、撤销项拒绝、带键重试、强停重启和新目录恢复后重新登录均通过。`smoke-legacy-users.py --subscriptions-browser` 整轮退出 0，日志：`.cache/extend65-pg-final.log`。
- 范围检查保留全部 98 个视图、247 个组件；本阶段未改动前端。三份订阅相关 Vitest 共 12/12 通过，见 `.cache/extend65-vue.log`。本阶段未重跑全站 Vitest；上一轮的 117 项失败与 7 个运行错误未关闭。

### 管理员发放重置卡（阶段 0064，数据库 `0062`）

- [契约与事务测试](../tests/auth_http/admin_issue.rs)：先确认缺失路由返回 404，再验证未登录、普通用户、未确认合规的管理员各自被拒；合规管理员可向已到期／暂停项发卡，找不到或已撤销项返回逐项失败。并发相同请求只发一套卡，改变有效期参数则冲突。在第二条回执写入处注入失败，只回滚第二条；重试后第一条卡 ID、批次、序号不变。省略请求键时两次调用是两次独立发放，不能将这种调用用于自动重试。
- [从 0061 升级](../tests/session_upgrade.rs)：保留原卡消费状态和时间，不补造历史确认和来源清单。原生 Docker 空卷由[原页面浏览器脚本](../scripts/check-admin-issue.cjs)分别以 1280px、390px 操作。取消零写入；桌面给单条发 2 张，手机给有效／已撤销项各请求 3 张，实发 3 张。普通用户调用被拒；强停重启后重试两个确认，卡数仍为 5。整轮退出 0（`.cache/issue64-native.log`）。
- 本次未修改前端；固定基线 98 个视图、247 个组件无缺失，路由、侧栏和功能开关文件无差异。没有重跑全站 Vitest；上一轮 117 项失败、7 个运行错误仍未关闭。预览端口 18091 仅监听回环地址，未初始化管理员。
- Rust 默认 **270/270**、全特性 **298/298**（含默认），无忽略项；`cargo fmt --all -- --check`、两套全目标 Clippy `-D warnings` 和 `legacy-postgres` 二进制构建通过。额外验证账本已有第 0、2 张、原状态为已消费／撤销时，以同一来源请求 1000 张只补缺失的 998 张，不改变原卡。日志 `.cache/issue64-final-{tests,all-tests,clippy,all-clippy}.log`、`.cache/issue64-build.log`。
- PG16 演练在固定版 332 条迁移基础上，经原页面发卡、强停重启、新目录恢复和重新登录，核对旧卡全部字段、5 张新卡的来源序号和到期微秒，用户端和管理员端卡摘要一致。[测试脚本](../scripts/legacy_admin_issue_fixture.py)，日志 `.cache/issue64-pg.log`。另运行原前端的订阅批量 API、批量操作和管理员订阅页三份 Vitest，**12/12** 通过（`.cache/issue64-targeted-vue.log`）。

### 管理员直接重置周限额（阶段 0063，数据库 `0061`）

- [HTTP 与事务测试](../tests/auth_http/admin_weekly.rs)先复现缺失路由 405，接入后覆盖权限、无效载荷、按首次出现顺序去重、已过期／无周限额／分组归档逐项失败、并发重试和原始列表变更冲突。在第二条回执插入时人为触发存储失败，第二条窗口一同回滚；同键重试只处理未提交项，第一条新增的精确用量不变。另验证 24 小时到期语义和[从 0060 升级](../tests/session_upgrade.rs)不补造确认。
- Rust 默认 **266/266**，全特性 **294/294**（含默认），无忽略项。两套全目标 Clippy `-D warnings`、格式及 `legacy-postgres` 二进制构建通过。范围检查：固定上游 98 个 Vue 视图、247 个组件无缺失。
- 390px 原生空卷演练先复现邮箱挡住复选框，见[修复前](evidence/weekly63-before.png)与[修复后](evidence/weekly63-after.png)的同一条合成订阅。含待激活记录的 PG 候选另外复现待激活区盖住第三条订阅：`.cache/weekly63-pg-final6.log` 的普通点击明确报告 `.admin-pending-list` 拦截。最终改动只给第一行留出复选框空间，并让此页手机表格按内容撑高。共享表格、菜单、API 客户端和开关未改；浏览器脚本使用普通点击，不使用强制点击。
- 原生 Docker：`python3 scripts/smoke-setup.py --admin-subscriptions-browser` 从全新安装验证 1280px 单条、390px 勾选有效与过期两条，取消时零写入。确认只发一次请求，列表刷新后日／月用量不变。普通用户两种宽度直达时均被重定向；强停重启仍可重放已确认的结果。见 `.cache/weekly63-native-layout.log`。独立预览只监听本机 18090，健康检查正常，未创建预览管理员。
- PG16 旧库演练：`python3 scripts/smoke-legacy-users.py <固定上游目录> --subscriptions-browser` 在合成旧库应用 332 条迁移，整轮退出 0。原页面完成桌面单条、手机有效与过期混选；[逐项对账](../scripts/legacy_admin_weekly_fixture.py)确认强停重启和新目录恢复、重新登录后，原回执仍一致，原有两张卡、日／月窗口和用量、订阅期限不变。见 `.cache/weekly63-pg-layout.log`。
- 前端 `pnpm --dir frontend typecheck` 与 `pnpm --dir frontend build` 通过；日志分别为 `.cache/weekly63-type-layout.log` 和 `.cache/weekly63-build-layout.log`。修复后截图取自真实勾选后的卡片，补拍的原生 Docker 演练也退出 0（`.cache/weekly63-native-evidence.log`）。
- 全站 Vitest **未通过**。最终 `pnpm --dir frontend test:run --maxWorkers=2 --minWorkers=1 --reporter=dot`：319 个文件中 265 通过、54 失败；2247 项中 **2130 通过、117 失败**，另有 7 个运行错误。本页 `SubscriptionsView.userUsageLink.spec.ts` 7 项通过。见 `.cache/weekly63-ui-layout.log`。首次不限并行度时还报告 worker 超时（`.cache/weekly63-vitest.log`）；不把其他页面的失败一律归因为上游或这次 CSS 修改。

### 管理员撤销与恢复单条订阅（阶段 0062，数据库 `0060`）

- **契约及升级：** 最初三个用例因新路由、旧 `DELETE` 和事件表未接入而失败。最终[四个 HTTP／事务用例](../tests/auth_http/subscription_lifecycle.rs)覆盖权限（401、403、423）、同源清单缺失（503）、并发重复撤销（200／404）、重复恢复（200／409）、四类恢复冲突、不同用户／平台的待项不变，以及事件写入失败时回滚。最后一个阻塞项撤销后，恢复与后台扫描竞争时只开出一份有效权益；未补卡或重算历史用量。[从 0059 升级](../tests/session_upgrade.rs)保留旧软删除时间、新事件表为空，原会话仍在。
- **原生 Docker：** `python3 scripts/smoke-setup.py --admin-subscriptions-browser` 从空卷安装。1280px 和 390px 的[原页面操作](../scripts/check-subscription-lifecycle.cjs)均验证取消零写入、确认只发一个 POST、刷新后原期限和卡数不变。普通用户走旧 DELETE 被拒；管理员撤销并强杀重启后，查询和重复撤销均为 404，恢复后原组重新可用。日志：`.cache/lifecycle62-native-final.log`。
- **旧库对账：** `python3 scripts/smoke-legacy-users.py <固定上游目录> --subscriptions-browser` 用 PG16 运行固定版 332 条迁移。只在可丢弃的恢复副本上，管理员通过原页面分别撤销、恢复两位用户的订阅，再处理来自 PG 的旧撤销记录。先验证同平台有效项阻止恢复，再验证同组已过期但未撤销的记录也阻止恢复。移除冲突后，恢复的旧记录为 `expired`，其 ID、归属、指派、备注、期限及本地事件中的原撤销微秒与 PG 相符。按顺序核对七条本地成功事件；操作前后十二张卡的完整记录逐行相同。强杀重启、备份到新目录并重新登录后复核；恢复副本拒绝原会话。见[对账脚本](../scripts/legacy_subscription_lifecycle_fixture.py)和 `.cache/lifecycle62-pg.log`。
- **回归及边界：** 最终源码默认 **262/262**、全特性 **290/290**（含默认），无忽略项。格式、两套全目标 Clippy（`-D warnings`）和 `legacy-postgres` 二进制构建通过。98 个上游视图、247 个组件无缺失，管理订阅页及 API 客户端与固定版逐字节相同；未重跑前端全量 Vitest。此阶段不验收管理 Key、通用审计、批量操作、计费、负载容量或生产切换。

### 管理员订阅列表和详情（阶段 0061，数据库 `0059`）

- **HTTP 契约：** [3 个用例](../tests/auth_http/admin_subscription_list.rs)。开始时两个新路由均为 404；实现后验证匿名 401、普通用户 403、管理员未确认合规 423、来源证据缺失 503、无效路径 ID 400、撤销记录详情 404。覆盖四种状态、UUID 筛选、平台大小写、排序、分页与空结果；列表对过期窗口显示零，详情仍可读原十位小数，归档用户／指派人／分组不被重新嵌入，错绑卡不计数。
- **原生 Docker：** `python3 scripts/smoke-setup.py --admin-subscriptions-browser` 从空卷安装，验证空列表 `pages=0`、权限、后台到期和强杀重启后的有效／过期详情。在隔离卷追加一条合成撤销记录，[原版页面测试](../scripts/check-admin-subscriptions.cjs)在 1280px、390px 验证默认「生效中」、切到全部／已撤销／已过期及每行卡数；没有订阅写请求。首次测试把首页默认误当「全部」，测试用的简化分组也缺少完整管理配置；分别按原页面默认值和原生安装生成的配置修正，未改服务校验或前端。日志：`.cache/subscriptions61-native-final.log`。
- **迁入 Docker：** PG16 应用固定上游的 332 条迁移，在合成源库[独立查询](../scripts/legacy_admin_subscription_fixture.py)三条订阅和九张卡。在独立候选中，真实管理 API 与来源的身份、期限、指派、备注、撤销时间及各状态卡数相符；原页面在 1280px、390px 通过上述筛选。本人用卡后备份到新目录，旧会话 401，重新登录后再次核对身份、期限和撤销历史；已用卡按运行后余量核对，不强求等于导入时的数值。复现：`python3 scripts/smoke-legacy-users.py <固定上游目录> --subscriptions-browser`；日志 `.cache/subscriptions61-pg-retest.log`。
- **回归：** Rust 默认 257/257、全特性 285/285（含默认），无忽略项。格式检查、两套全目标 Clippy（`-D warnings`）和 `legacy-postgres` 二进制构建均通过。固定上游 98 个视图、247 个组件无缺失，管理订阅页及其 API 客户端逐字节一致。本轮未跑完整前端 Vitest，未验收管理 Key、进度或写操作、性能容量或生产切流。

### 我的订阅：后台自然到期（阶段 0060，数据库 `0059`）

- **事务和时间边界：** [6 个扫描用例](../tests/auth_http/subscription_scheduled.rs)验证有期限的到期项先于空预计时间、首批 100 条和下批续办、未来项不动、暂停阻塞改约、订阅及卡的原子写入、失败退避不影响同批其他用户、手动确认与后台竞争不重复发放。另有[微秒边界测试](../src/subscriptions/expiry.rs)：截止时间等于扫描时刻的活跃订阅变为 `expired`，迟一微秒的不变，原截止时间均未改。来源不匹配不启动全局写入；已验证候选关闭订阅入口时，后台仍运行。[0058 升级测试](../tests/session_upgrade.rs)验证建索引、保留原状态、未颁发卡或新增来源证据。
- **真实定时器，不靠打开页面触发：** 从固定版 PG16 的 332 条迁移和合成数据构建候选，保留原件。使用 SQLite Backup API 复制已有候选，仅在副本改变测试时钟字段及一份旧订阅的暂停状态。首次启动仅做健康检查和备份：已过期的普通用户获得 7 天、0 张卡；管理员的支付待项原预计时间为空，改约到真实暂停项的期限。保持进程运行，下一次分钟扫描发放 5 天订阅和同一批次 3 张 12 天卡；旧暂停项未被提前终止。检查实际受益人、来源、激活时间、期限、放弃名单和卡序号。见[隔离卷演练脚本](../scripts/legacy_scheduled_fixture.py)。
- **原页与恢复：** 实际普通用户桌面 1280px 和管理员本人手机 390px 均验证了新订阅、卡数和待项消失，读页没有发送订阅写请求，可用组包含已开通的目标组。SIGKILL 后重启，以及用签名密钥在新目录恢复并重新登录后，订阅、回执、卡的 ID 与时间未变；恢复副本拒绝旧会话。[浏览器用例](../scripts/check-my-subscriptions.cjs)只使用回环地址和真实 HTTP。原生 `--default-grant-recovery` 冷启动／强杀回归通过。
- **复现：** 默认 Rust **254/254**、全特性 **282/282**（含默认）；`cargo fmt --all -- --check`、两套全目标 Clippy `-D warnings`、`legacy-postgres` 二进制构建通过。运行 `python3 scripts/smoke-legacy-users.py <固定上游目录> --subscriptions-browser`；原始记录位于 `.cache/scheduled60-{default,all,lint,lint-all,build,native,pg,scope}.log`。原 98 个视图、247 个组件无缺失，`SubscriptionsView.vue` 与固定上游逐字节一致；未改前端，未重跑全量 Vitest。**不包括**真实支付履约、管理员发卡／撤销、SMTP 或生产规模的锁等待与吞吐验收。

### 我的订阅：本人立即激活（阶段 0059，无新 SQL 迁移）

- **HTTP 与事务：** [五个契约测试](../tests/auth_http/subscription_activation.rs)覆盖明确布尔确认、越权、缺行、已取消／已激活、同平台暂停项、异平台／他人／已归档／过期项、组不可用及延后五分钟。并发确认只有一个 200，另一个 409。目标为原订阅时复用其 ID、从确认时重开期限；历史序号 1 已消耗时只新增 0 和 2。约定 1,000 张且最后一个序号已撤销时只补 999 张；旧卡归属异常则拒绝整笔操作。模拟最后一笔待项更新失败验证期限、用量、卡和待项一起回滚。旧站开关、仅后台模式、不同源的卡或待项清单均不能绕过；缺用卡回执清单不阻止激活。另验指派人、备注、有效期上限、超长 UTF-8 来源、空来源回退；日历单测区分春秋夏令时下的新建／重开期限。
- **真实页面及迁移：** PG16 从空库执行固定版本 332 条迁移。只在已启用订阅的独立恢复副本中执行[原页浏览器用例](../scripts/check-activate-pending.cjs)，不修改生产或来源数据库。普通用户 1280px、管理员本人 390px 都取消零写入、明确确认一次、刷新三份真实列表。普通用户的过期旧订阅不在放弃名单，得到 7 天、0 张卡及原指派人／备注；管理员的历史 blocker 指向已归档订阅，实际结束的却是当前有效项，新订阅为 5 天、3 张卡、卡有效期 12 天。重复确认 409；服务重启、备份恢复并重新登录后，两人都仍只有各自原来的激活结果。见[对账用例](../scripts/legacy_order_archive_fixture.py)。
- **兼容边界：** 成功响应保留原动作使用的 `ID/UserID/GroupID` 等字段，同时提供前端类型使用的 `id/user_id/group_id` 和实际发卡摘要；不返回嵌套的用户档案，分组仅用用户可见投影，不承诺整个 Go 服务对象逐字节等价。只验收此按钮，不据此验收支付履约、管理员发卡／撤销或全来源到期任务。
- **回归与复现：** 默认 **246/246**、全特性 **274/274**（含默认）；`cargo fmt --all -- --check`、两套全目标 Clippy（`-D warnings`）、带 `legacy-postgres` 的二进制构建通过。见 `.cache/activation59-{default,all,clippy,all-clippy}-boundary.log` 和 `.cache/activation59-build-final.log`。原生 `smoke-setup.py --default-grant-recovery` 回归通过，含中止进程后重启（`.cache/activation59-native-final.log`）。旧库演练命令为 `smoke-legacy-users.py <固定上游目录> --subscriptions-browser`。原 98 个视图、247 个组件无缺失；本次订阅 Vue 页面及 API 客户端逐字节与上游相同，未改前端、未重跑全量 Vitest。

最终 PostgreSQL/Docker 演练日志：`.cache/activation59-pg-final.log`，退出码 0。此轮在夏令时修正后从空 PG 重跑，除本段激活验证外，旧用户、钱包、订单及恢复回归也正常结束。保留的 `127.0.0.1:18086` 预览为独立待安装空站，不含上述测试数据。

### 我的订阅：确认使用一张重置卡（`0058`）

- **Rust 契约：** [HTTP 用例](../tests/auth_http/reset_card.rs)通过真实路由测试同键并发、两个独立键竞争最后一张、按到期时间／发卡时间／ID 取卡、选中卡归属异常、无周限、失效订阅、过期卡和末尾写回执失败后回滚。同键重放原结果；更换目标或用户返回 409。旧站禁用、仅后台模式和不同来源的回执清单不能绕过；确认键到期后可重新使用。成功只改周窗口，日／月的原定点值及锚点不变。`0057` 升级用例证明不会凭空补出旧回执。
- **原生 Docker：** `smoke-setup.py --consume-reset-card` 使用全新隔离卷，仅在停止服务时写入合成订阅与两张卡。普通用户在原 Vue 页的 1280px、390px 两次取消未发 POST，独立确认各扣一张，列表、待项与生效列表实际刷新；相同键返回相同回执及回放头。跨用户操作被拒。SIGKILL 后重新启动仍可回放，第三个新键因已无卡返回 409。没有使用虚构的 API 响应。[浏览器用例](../scripts/check-consume-card.cjs)，日志 `.cache/consume58-native.log`。
- **工程：** 默认 **240/240**、全特性 **268/268**（含默认项）；格式检查、两种配置的全目标 Clippy（`-D warnings`）及带 `legacy-postgres` 的二进制构建通过。原 98 个 Vue 视图、247 个组件均保留，本次未改前端，未重跑全量 Vitest。工程日志为 `.cache/consume58-{default,all,clippy,all-clippy,build}-final.log`。
- **旧站 Docker：** PG16 固定版 332 条迁移。独立构建两次的候选包含相同 4 条有效确认（1 条能回放），无过期或其他接口的键。启用订阅的隔离候选通过管理员本人的原 1280px／390px 确认，两张卡归零，其他用户不能操作；普通用户的订阅与待项双端读取也通过。重启后结果不变；备份恢复后旧会话 401，重新登录回放两条新回执和一条旧成功回执，最终周窗口与余量不动。前两轮分别发现浏览器测试未完成管理员引导初始化和恢复断言使用了被订单循环覆盖的路径变量，修正测试脚本后复验。证据：`.cache/consume58-pg-final.log`。
- **边界：** 不含购买、主动激活、管理员发卡或整站切换验收。新写按默认 24 小时成功回执实现；原页每次独立确认都会产生新键，不能把两次独立操作当作重复请求。无键请求不提供重复保护；第三方客户端须自行保存并复用本次确认键。新回执不含可选的嵌套用户档案；旧回执不返回可选嵌套用户／组资料，未承诺第三方客户端逐字节重放。旧站自定义的强制键、锁时长、失败退避及非本接口的幂等迁移未验收。

### 已发卡迁入与「我的订阅」读取（`0057`）

- **数据对账：** 从空 PG16 应用固定上游 332 条迁移。[独立合成样本](../scripts/legacy_reset_card_fixture.py)有两个持卡人、四个批次、八张卡（账本标记 available 5、consumed 1、expired 1、revoked 1），另有待项约定卡数 5。含已归档订阅、同来源多批、稀疏序号、可空使用人、相差一微秒的到期时间。预检、两次独立构建及恢复后核对八张卡全部 16 字段，原始输入不变。错误所有人、错误组、同批来源冲突及 PG 类型漂移均拒绝；[事务测试](../src/bin/easyapi-users/reset_cards.rs)核对后到的重复序号导致整批回滚，并允许更正后在同一目标重试。[0056 升级用例](../tests/session_upgrade.rs)核对不把约定数补为实卡。
- **原界面：** [浏览器检查](../scripts/check-my-subscriptions.cjs)在 1280px、390px 访问原 `/subscriptions`。两条真实 GET 均为 200，用户只看自己；页面显示 3 张可用卡、2 个到期批次和 1 条待项，原弹窗取消后没有订阅写请求。另一候选保留订阅禁用开关，普通用户返回 404，管理员走用户端也只读本人；管理员待项筛选经恢复后复验。待项的 `group` 只提供原页面所需的 `id/name`，不序列化旧服务的内部路由配置。这里只验证订阅／待项和卡摘要，不验证嵌入的支付流程或整个管理页。
- **契约与工程：** [HTTP 测试](../tests/auth_http/subscriptions.rs)覆盖 401、403、404、423、503，管理员与普通用户的范围，待项排序及缺字段／空值，精确十进制金额、微秒到期分桶和读取不回写。时间边界另测夏令时跨日、手动锚点，以及周窗口恰好到期不清零。默认 Rust **236/236**，全特性 **264/264**（含默认）；格式、两套全目标 Clippy 和导入器构建通过。原 98 个 Vue 视图、247 个组件无缺失，未改 Vue，未重跑全量 Vitest。
- **复现：** `smoke-legacy-users.py <固定上游目录> --subscriptions-browser`、`smoke-setup.py --default-grant-recovery` 均退出 0。日志：`.cache/cards57-pg.log`、`.cache/cards57-native.log`、`.cache/cards57-default.log`、`.cache/cards57-all-verified.log`、`.cache/cards57-clippy.log`、`.cache/cards57-clippy-all-verified.log`。另建仅绑定本机 `18084` 的空白 Docker 预览，`/health` 正常，`/setup` 返回 HTML，匿名订阅返回 401；未初始化管理员，也未触碰 `18080` 至 `18083` 的原预览。
- **未验收：** 用卡及周窗口重置、主动激活与放弃、管理员发卡、购买和支付履约。没有读生产库或执行生产迁移。

### 旧站待激活记录（`0056`）

- **SQLite 升级与失败回滚：** [从 0055 升级](../tests/session_upgrade.rs)的用例在改动前因没有迁移清单表而失败，改动后原队列和时间戳保留，审计表仍为空，未生成任务。[事务用例](../src/bin/easyapi-users/pending_subscriptions.rs)依次提供不同来源、后到的重复业务来源、错误的卡数合计；每次整批回滚，同一目标随后成功接收正确批次。四次都没有新建生效订阅。
- **工程回归：** 默认 Rust 测试 **232/232**、全特性 **259/259**（含默认项），格式、默认及全特性全目标 Clippy（`-D warnings`）、带 `legacy-postgres` 的二进制构建通过。原 98 个 Vue 视图、247 个组件无缺失，未改前端，未重跑全量前端 Vitest。日志：`.cache/pending56-default.log`、`.cache/pending56-all-final.log`、`.cache/pending56-clippy.log`、`.cache/pending56-clippy-all-final.log`、`.cache/pending56-build.log`。
- **演练样本：** [PG 夹具](../scripts/legacy_pending_fixture.py)覆盖两个用户、2 条待激活、1 条已激活、1 条已取消，约定卡数合计 5。历史订阅归属、微秒、SQL NULL、空数组与非空数组均有独立断言。首次 Docker 演练发现订阅测试备注误用了钱包隐私断言的专用标记；仅更换了合成订阅样本的标记，保留钱包原断言。
- **Docker 实测：** 修正样本后从空 PG16 应用固定版 332 条迁移。`check-history`、两次独立构建和备份恢复后 4 行的 22 个字段均与源一致，已归档的阻塞订阅得以保留。类型变化、跨用户或跨组关联、非法放弃列表均拒绝；失败不发布目录，不改输入。原创建用户弹窗在 1280／390 宽度回归通过。`smoke-legacy-users.py … --creation-browser` 退出 0（`.cache/pending56-pg-final.log`）。独立原生卷运行 `smoke-setup.py --default-grant-recovery` 也退出 0：冷启动仍接续本地任务，SIGKILL 后不重发（`.cache/pending56-native.log`）。
- **边界：** 本阶段不验证用户或管理员的订阅页、不迁移已发重置卡、不对迁入的历史待项做主动或到期激活。

### 新用户默认订阅（`0055`）

- [HTTP 契约及恢复用例](../tests/auth_http/user_create.rs)：改造前同源非空配置返回 503。改造后按配置的六项得到立即开通、复用、排队、已有待项而拒绝、组停用而跳过、另一平台立即开通。核对精确天数、2099 年上限、阻塞项、预计激活时间和唯一的期初流水。另验写入来源凭证时发生约束错误，只回滚本项权益；两个用户互不阻塞，暂停项仍阻止提前激活，组不可用延后重试，并发扫描不会重发。
- **原生与迁入站点：** 原生安装用 1280px／390px 原弹窗验证。独立 PG16 候选的设置包含 `5` 天订阅、一项普通组、同来源重复订阅和同平台另一组 `9` 天订阅。两种宽度都使用真实 POST；用户可以登录，原目录只返回生效项。重启后核对每人一笔期初流水、`5` 天实际期限、待激活项的 blocker 和到期时间；全部旧用户五个钱包字段与 PG 源一致。未修改 Vue 源码，未重跑全量前端 Vitest。
- **进程恢复：** `python3 scripts/smoke-setup.py --default-grant-recovery` 在独立卷构造“已建人、任务未处理”的停机快照，冷启动后第一项可用、第二项排队；在停机夹具中将阻塞期限推到过去，再启动后无需访问订阅页就能取得第二组。随后 SIGKILL 并重启，核对一条 `direct`、一条 `scheduled`、五天有效期和唯一的期初流水。日志：`.cache/sub-grants-recovery.log`。此测试人为推进合成时间，不是等实际五天到期。
- **工程回归：** Rust 默认 **231/231**、全特性 **257/257**（含默认项）；覆盖从 `0054` 升级不生成历史权益。首次并发回归中，独立测试站点共用进程级密码哈希额度导致建人偶发 503，已改为同站共享四槽、不同站点隔离，新增槽位单测并重跑全量。两套全目标 Clippy（`-D warnings`）、格式和 `legacy-postgres` 构建通过。原 98 个视图、247 个组件无缺失；没有把源码保留计作功能验收。日志：`.cache/sub-grants-{default,all,clippy,clippy-all,build,native}-final.log`。
- **PG 演练最终结果：** `smoke-legacy-users.py <固定上游目录> --creation-browser` 从空 PostgreSQL 16 应用 332 条迁移，预检、独立构建、两种宽度建人、重启、备份恢复和原有回归全部退出 0。首轮后段因测试脚本中的路径变量遮蔽恢复校验函数而中断；修复后从空库重跑，最终日志 `.cache/sub-grants-pg-final.log`。
- **范围边界：** 验证的是新用户的默认订阅，不是迁入历史待激活权益、支付履约、重置卡、主动放弃当前订阅或普通用户注册。

### 迁入站点创建策略（`0054`）

- [HTTP 契约](../tests/auth_http/user_create.rs)核对来自另一个旧站的策略不能解锁写入，有默认订阅也不能只建人而漏发订阅。同来源、空订阅时，余额留空的新用户获得 `2.12345678` 赠金，之前失败的请求均不留下创建审计。
- [升级测试](../tests/session_upgrade.rs)从已有 `0053` 的候选库升级，保留原充值余额 `2.12345678`，不新增创建策略、审计或流水。迁移器单测另验小额下溢、大额数字不能无损表示、有效配置的顺序与重复项、有效期上限和非法输入。
- **Docker 对照：** 原生安装与迁入的空默认订阅站点都走原 Vue 桌面 1280px、手机 390px。桌面留空余额，原生为零、迁入站点读取部署回退值 `2.12345678`；手机显式 `4.25` 并重试失败的等级绑定，两边均未重复建人或入账。重启后按表单密码登录，核对流水和累计充值。具有三条默认订阅的独立候选及其快照恢复实例都以 503 拒绝创建，按邮箱查无残留。两项脚本退出 0（`.cache/creation-defaults-native.log`、`.cache/creation-defaults-pg.log`）。
- **迁后新增用户恢复：** [同一 Docker 演练](../scripts/legacy_candidate_fixture.py)另验了数据库有效值优先于不匹配的备用文件；需要回退且文件来源不匹配时则拒绝发布。将两名新用户所在库备份、恢复到独立目录后，旧会话失效，新用户仍可用各自的表单凭据登录。备份中核对两笔新增期初流水、全部旧钱包和创建策略的来源。日志：`.cache/creation-defaults-restore.log`。
- **工程回归：** Rust 默认 **227/227**、全特性 **253/253**（含默认项）；格式检查、两组全目标 Clippy（`-D warnings`）和离线迁移工具构建通过。原 98 个 Vue 视图、247 个组件无缺失，路由、侧栏和功能开关文件与基线一致。没有修改 Vue 或重跑全量前端 Vitest。日志：`.cache/creation-defaults-{default,all-final,clippy,clippy-all-final,build-final}.log`。

### 管理员创建用户（`0053`）

- [HTTP 契约](../tests/auth_http/user_create.rs)：接入前管理员得到 `405`；接入后核对 UUIDv7、密码登录、规范化邮箱归属、大小写重复邮箱 `409`、匿名 `401` 和普通用户 `403`。期初充值／赠金、策略默认金额、显式零和分组授权均有断言；钱包写入或分组引用失败时不残留用户、赠金或流水。另在[会话二次验证测试](../tests/auth_http/mfa.rs)中，用真实 TOTP 完成一次 step-up，确认新建管理员的权限仅对已验证的会话有效，审计保留操作者。
- [本地 Docker](../scripts/check-user-create.cjs)：原 Vue 的桌面 1280px 和手机 390px 各建立一个用户。在手机第一次绑定等级时，代理仅将规则 ID 改成不存在的值，由真实服务端拒绝；原弹窗重试后只多一次 PUT，没有第二次 POST。容器重启后按原密码登录，用户数为 3（含安装管理员），两人分别有零笔和一笔期初入账，普通用户不能创建用户。首次演练因测试选择器同时匹配了归档按钮而未执行表单，改用准确的按钮名称后退出 0（`.cache/user-create-browser-retry.log`）。未改 Vue，未重跑全量前端 Vitest。
- **旧库迁移／恢复：** [迁移演练](../scripts/smoke-legacy-users.py)在 PostgreSQL 16 应用固定上游的 332 条迁移，用合成数据生成 SQLite 候选库，再从其备份启动独立实例。在两个实例中，管理员显式指定正额余额创建用户都返回 `503 USER_CREATION_POLICY_UNAVAILABLE`，随后按邮箱查询均为零条。两个拒绝断言和整套对账通过，脚本退出 0（`.cache/user-create-migration.log`）。这验证的是未取得旧站策略时不写入，不是迁入后已可建人。
- **工程回归：** Rust 工作区默认 **225/225**，开启全部特性 **249/249**（含默认项）；格式检查、默认和全特性全目标 Clippy（`-D warnings`）、`legacy-postgres` 构建通过。范围检查：固定版的 98 个视图、247 个组件无缺失或空文件；路由表、侧栏和功能开关文件与基线一致。日志：`.cache/user-create-{default-final,all-final,clippy-final,clippy-all-final,legacy-build}.log`。
- **边界：** 本轮不验收非空默认订阅的发放／排队、旧站创建策略迁移、全部输入错误文案或受限管理 Key 的创建权限。页面与 API 通过不等于能生产切换。

### 用户目录：消费列与平台分项（`0052`）

- [管理员 HTTP 契约](../tests/auth_http/user_directory.rs)：六种今日／近 30 天消费排序先筛选再全局排序，分页可读回相应 ID；同额按 ID 同向排序。原生用量只计已结算正额实付，普通组取组平台，复合组回退到账号平台。批量接口验证匿名 401、普通用户 403、缺字段／错误类型 400、空及重复 ID、无消费时不带 `by_platform`。
- [窗口单测](../src/user_directory/usage.rs)：以跨夏令时的站点时区回退 30 个日历日，按微秒验证起点、今日零时、当前时刻。固定版列表排序只有下界；批量接口的近 30 天排除当前时刻及未来记录，「今日」没有上界。
- [升级测试](../tests/session_upgrade.rs)：`0051` 历史行升级后十位小数金额保留、账号平台为 NULL。另以 `9000000000.0000000001` 与 `9000000000.0000000002` 验证定点排序不打平；独立 JSON 账号不覆盖来源平台。旧库缺平台证据时只有受影响查询返回 503，已确认无平台则保留总额、不生成平台分项。
- [隔离迁移对账](../scripts/legacy_candidate_fixture.py)：在固定版合成 PG 上按用户和有效平台独立求和，与新建候选库、备份恢复实例的批量接口逐项比对。普通用户近 30 天为 `1 + 3.9999999999 + 0.0000000001 = 5`，管理员为 `1`，31 天前的 `99` 不计入；全平台和 Anthropic 倒序跨页均正确。重建候选库及后续恢复快照时，比较范围包含逐行账号平台。
- 工程回归：`cargo fmt --all -- --check`、默认与全特性全目标 Clippy（`-D warnings`）、`legacy-postgres` 二进制构建通过。Rust 工作区默认 **220/220**，全特性 **244/244**。原 Vue 范围校验仍为 98 个视图、247 个组件，指定路由、菜单、开关文件无差异。日志 `.cache/directory-usage-{default,all,clippy,clippy-all,migration}.log`。
- **缓存补验（沿用 `0052`）：** 加入[管理员请求测试](../tests/auth_http/user_directory.rs)后先观察到同一组 ID 第二次仍为 `miss`；修复后乱序、重复和空 ID 不改变命中键，另一个集合为 `miss`，空集合没有命中头。管理员降级后即使有热缓存也拿不到统计。[缓存单测](../src/user_directory/usage/snapshot.rs)验证站点日期变化、30 秒边界与容量淘汰；超预算的单个响应返回但不驻留。
- **原 Vue / Docker：** [浏览器演练](../scripts/check-directory-usage.cjs)，`python3 scripts/smoke-setup.py --directory-usage`。24 个合成用户、两个平台、今日与前一天的已结算记录，默认无消费列请求。1280px 和 390px 都从列设置打开三列、按行比对总额和分项、翻页；1280px 实际点击列头切换排序，按 OpenAI 今日降序翻页，再切为升序。同一浏览器改为 390px 后刷新仍为该升序。手机卡片原本没有列头排序，未改 Vue。临时 Compose 项目已清理。
- **缓存补验后回归：** Rust 默认 **222/222**、全特性 **246/246**，`cargo fmt --all -- --check`、两套全目标 Clippy（`-D warnings`）均通过；范围脚本原版 98 个视图、247 个组件无缺失。Docker 双宽度演练退出 0。日志 `.cache/directory-snapshot-{default,all,clippy,clippy-all,browser}.log`。
- **批量 UUID 契约回归（沿用 `0052`）：** 修复前，有效 ID 混入非法 ID 会返回 `200` 并缓存假零值（`.cache/usage-uuid-red.log`）；修复后整批返回 `500 {"code":500,"message":"Failed to get user usage stats"}`，没有 `data` 或 `X-Snapshot-Cache`。匿名和普通用户提交同样的输入仍分别返回 401、403。合法未知 ID 返回零；大小写、花括号、无连字符和每四位分隔等同义写法不合并响应键，只有规范键返回实付金额。
- **Docker 复验：** `smoke-legacy-users.py` 在 PostgreSQL 16 应用固定版 332 条迁移，以真实 `uuid[]` 查询核对别名及坏元素，再在候选实例、快照恢复实例分别校验 Rust HTTP 金额和错误，两次对账通过，脚本退出 0（`.cache/usage-uuid-migration.log`）。`smoke-setup.py --directory-usage` 首次因本机 Node 找不到 Playwright 未执行页面断言；指定已有 Playwright 及 Chrome 后，在新的临时卷用 1280px、390px 分别通过原 Vue 的消费列和翻页验证，退出 0（`.cache/usage-uuid-browser-final.log`）。两项演练均未使用原预览卷。
- 本次 Rust 默认 **222/222**、全特性 **246/246**（含默认项），格式检查、两套全目标 Clippy（`-D warnings`）和离线迁移工具构建通过。未改 Vue；范围检查仍为原 98 个视图及 247 个组件均在。日志 `.cache/usage-uuid-{default,all,clippy,clippy-all,build}.log`。
- **剩余边界：** 本项验证字符串 UUID 的输入和响应键，不是对全部 JSON 绑定错误的逐字比对。未直接运行旧 Go HTTP 服务；受限管理 Key、生产规模性能及全量前端既有失败仍未验收。

### 用户管理：属性定义配置（沿用 `0051`）

- [HTTP 契约](../tests/auth_http/attribute_definitions.rs)先复现已登录管理员 POST 收到 405。接入后验证四种写操作对匿名／普通用户拒绝、无来源清单不写；并发同标识创建仅成功一次，另一次返回 `409 ATTRIBUTE_KEY_EXISTS`。新增遗漏 `enabled` 为 false，遗漏 `options` 时创建响应为 null，但列表读回 `[]`。修改忽略 `key` 和 `display_order`，缺省或 null 不清空已有规则和选项，显式 `{}`／`[]` 替换。无效类型和已覆盖的无效正则被拒绝。
- 排序 API 按位置从 0 编号，重复 ID 取末次位置，空列表不改动，含未知目标整批回滚。删除故障测试：触发器拒绝最后的定义归档，之前删除的两条用户值均恢复；正常删除只移除指定定义的值，不改另一属性的两条记录。已删除定义不可再编辑，同标识可重新创建。排序是接口验收，固定上游的 Vue 配置弹窗未实现拖动提交。
- **原生 Docker**（[浏览器脚本](../scripts/check-attribute-definitions.cjs)，`smoke-setup.py --attribute-definitions`，退出 0）：桌面 1280px 和手机 390px 均从用户管理打开属性配置，新增、编辑、重开、取消删除、确认删除；取消保留用户值，确认只移除目标值。重启后新备份内两个原定义 UUID 均为归档状态，值表为空。未修改 Vue。
- **迁入恢复副本**（`.cache/attribute-def-migrated.log`，退出 0）：1280px、390px 的原表单均走通。迁入定义删除后重启仍为删除状态，无关行和来源清单不变；将删除前备份恢复到独立目录后，取回原定义与属性值的 UUID。
- 本轮格式检查、默认和全特性全目标 Clippy（`-D warnings`）、`legacy-postgres` 二进制构建通过；默认 Rust 工作区 **215/215**，全特性 **239/239**。UI 范围检查仍为 98 个视图、247 个组件均在，未重跑全量前端 Vitest。日志 `.cache/attribute-def-{default,all,clippy,clippy-all,build,native}.log`。

### 用户编辑弹窗：保存自定义属性值（沿用 `0051`）

- [管理员 HTTP 契约](../tests/auth_http/user_attributes.rs)：匿名 401、普通用户 403；来源不可证时读写均 503。只校验提交的启用定义，未提交项不变，更新保留原行 UUID 和创建时间。覆盖必填、可选空值、UTF-8 字节长度、整数字符串原样保存、单选、多选 JSON／逗号格式、自定义提示和校验失败整批不写。
- **数据库中途失败：** SQLite 测试触发器仅在本事务已写入第一行的新值时拒绝第二行，HTTP 返回 500。用独立查询逐行比较，原值和微秒级 `updated_us` 均未变化。这个保证仅限属性 PUT，不涵盖原表单另发的资料和等级请求。
- [正则专项](../src/user_directory/attributes/pattern.rs)：按节点处理 ASCII 单词、数字、空白及取反类和单词边界；验证字符组、Unicode 汉字属性和字面反斜杠。未宣称 Go 正则全语法等价，例如旧定义使用 `\Q...\E` 引用的模式仍需适配和回归。
- **原生 Docker**（[脚本](../scripts/smoke-setup.py)，`--user-attributes`，退出 0）：1280px 和 390px 原 Vue 弹窗读取、修改、保存、重新打开；重启后最终值和原创建时间均正确。
- **迁入恢复副本**（[脚本](../scripts/smoke-legacy-users.py)，`--attributes-browser`，退出 0）：固定上游 332 份迁移创建合成 PG，候选库经备份、恢复到独立目录。在恢复实例两种宽度的原弹窗修改已有值；重启后核对 HTTP，再从新备份逐行核对原记录 UUID、用户、定义、微秒创建时间和最终值。迁移来源摘要及原目标库摘要不变。
- 本轮 Rust 工作区回归：默认 **214/214**，全特性 **238/238**；格式检查、两套全目标 Clippy（`-D warnings`）和 `legacy-postgres` 二进制构建通过。日志：`.cache/attribute-edit-{default,all,clippy,clippy-all,build,native-final,migrated}.log`。
- 本轮没有改 Vue。范围检查：上游 98 个视图、247 个组件均在。没有重跑全量前端 Vitest；属性定义的新增、修改、排序、删除和受限管理 Key 不计入此项。

### 用户目录：属性读取、筛选与迁移（`0051`）

- [HTTP 契约](../tests/auth_http/user_directory.rs)：当前目录的多属性条件取交集后再计数和分页，重复参数取首值，归档目录忽略属性条件。`last_used_at` 升序时从未使用的用户在前，降序时在后。用户目录专项 10/10。
- [升级检查](../tests/session_upgrade.rs)：从 `0050` 升级后，属性定义、属性值和来源清单均为空。另测旧候选库缺少来源清单或清单不同源时，属性查询返回 503，无属性条件的列表仍然可用。
- [Docker 迁移演练](../scripts/legacy_candidate_fixture.py)：用固定上游 332 个迁移创建临时 PostgreSQL 库，写入合成属性。预检候选与正式构建的属性行数均与来源相符；管理员按原 UUID 读取定义、批量读取属性值并筛出对应用户，普通用户读取定义被拒绝。来源摘要和原目标库保持不变。
- Rust 默认 211/211、全特性 235/235；格式检查、全特性全目标 Clippy 和 `legacy-postgres` 二进制构建通过。本次没有修改 Vue，也未运行属性操作的浏览器验收。以上结果不覆盖属性新增或编辑、受限管理 Key 或生产切换。

### 订单取消的库存迁移与对账（`0049`）


- [升级契约](../tests/session_upgrade.rs)先复现 `0048` 缺少库存表；新增迁移后，已有订单的密文字节和可见性不变，套餐、订单库存和来源清单都为空。真实来源没有库存的已核对空表与无清单的旧候选是两种状态。
- [迁移事务专项](../src/bin/easyapi-users/stock_inventory.rs)：套餐已写入后注入无原订单的引用，以及在全部行写入后传入错误的孤立预留计数，两种失败均未留下套餐、订单库存或清单。向同一目标重新提交正确记录成功，原订单密文没有变化。
- Rust 默认 **206/206**、全特性 **224/224**。格式、两套全目标 Clippy（`-D warnings`）、`legacy-postgres` 二进制构建和演练脚本语法检查通过。日志 `.cache/stock-{upgrade-red,upgrade,build,clippy,clippy-all-final,test-default,test-all-final}.log`。未修改前端，原 98 个视图、247 个组件无缺失；未重跑全量 Vitest，先前记录的问题仍在。
- SQLite 3.54.0 本机内存库查询计划抽查：1,000 个套餐、100,000 笔订单，其中 10,000 笔预留。预留统计和按套餐聚合使用 `legacy_stock_reservations` 部分索引；孤立预留检查按套餐主键查找。两类差异均为 0。这是执行计划验证，不是生产延迟或迁移吞吐承诺。
- **本地 Docker 演练退出 0**（`.cache/stock-docker.log`，`smoke-legacy-users.py --orders-browser`）。从固定版 332 份迁移创建 PG，空源预检返回全零清单；将 `stock_quantity` 从 `integer` 改成 `bigint` 后，构建拒绝且没有发布目录。独立候选中的 4 个套餐、12 笔订单逐行匹配 PG；另卷恢复并再次备份读回，`NULL`、零、状态、微秒时间戳及引用全部相同。3 笔预留中 2 笔属于已隐藏订单，分别为套餐引用为空和引用不存在；另有 1 个套餐冻结数多于预留数。均未被自动修复。原桌面／手机归档操作、拒绝对仍有库存预留的订单归档、重启恢复和原输入摘要检查通过。该 Docker 演练不包含 `0050` 取消操作。

### 离线待支付订单取消与钱包释放（`0050`）

- [HTTP 契约](../tests/auth_http/payment_orders.rs)在 `--features legacy-postgres` 下通过 7 项：匿名与普通用户不能进入管理员取消入口；本人入口可取消已核对的离线 `PENDING` 订单；库存只释放该订单的 `RESERVED` 份额；详情保留 `CANCELLED` 和 `ORDER_CANCELLED` 审计；顺序重复取消返回 `INVALID_STATUS`；管理员列表状态筛选可见。
- 钱包专项使用合成八位定点余额、冻结单和赠金分摊。人为拒绝释放流水 INSERT 时，取消事件、钱包余额、冻结额和赠金批次均未留下部分写入；移除故障后重试一次性恢复可用余额、赠金批次、冻结单有效状态和释放凭证。
- 含 `paid_at` 的 `PENDING` 订单返回 `503 PAYMENT_PROVIDER_QUERY_UNAVAILABLE`，没有写入取消事件。渠道字段非空也走同一保护分支；当前没有 provider adapter、查单或付款通知实现，不能把该 503 解释为已完成支付状态判断。
- 兼容性保护覆盖缺失 `payment_type`、钱包金额非零但冻结单缺失、以及已有旧退款记录三种不完整证据；这些订单均保持 `PENDING`，不写入取消事件。该专项在 `--features legacy-postgres` 下最终通过 **10/10**。
- [升级契约](../tests/session_upgrade.rs)的 `0049 -> 0050` 用例通过：原订单密文、`PENDING` 状态、库存预留和冻结库存保持不变，`order_cancellations` 与 `order_wallet_releases` 均为空。
- 本轮最终 Rust 工作区测试：默认特性 **207/207**，全特性 **231/231**；`cargo fmt --all -- --check`、两套全目标 Clippy（`-D warnings`）、`legacy-postgres` 二进制构建和上游 UI 范围检查均通过。全量 Docker 浏览器演练及前端全量 Vitest 仍未因本项重新执行。
- 本轮尚未运行包含这些新增取消样本的 Docker 浏览器演练，也未改 Vue；前端全量 Vitest 的既有失败和运行错误仍按前文记录，不因本项通过而消失。

### 我的订单（`0048`）

- [HTTP 契约](../tests/auth_http/my_orders.rs)先复现匿名应为 401 但未注册路由返回 404。检查登录、后台模式、支付显示开关及按原用户 UUID 隔离；管理员从用户端也不能查别人的单。验证用户侧忽略伪造的 `user_id` 和管理员专用关键词，列表和详情共用字段白名单，充值单不显示订阅专用字段，二维码、备注、未知内部字段不对外返回。
- 同一单由用户与管理员并发归档，恰一成功，审计记录实际成功者；用户归档后管理详情不可见。渠道目录区分完整空集合、缺失、来源不符和数量不符。[升级测试](../tests/session_upgrade.rs)从带管理员归档记录的 `0047` 升级，不改原订单密文字节，不生成退款渠道清单。
- 首次完整 Docker 演练（`.cache/my-orders-docker.log`）通过原 `/orders` 1280px、390px 浏览器交互：真实筛选、工单按钮、关闭弹窗零删除、确认仅一次；退出 0。这一轮不包含后来补入的旧站「仅管理员」限制。未改 Vue，98 个视图和 247 个组件无缺失；未重跑全量 Vitest，上一阶段的 117 项失败和 7 个运行错误仍未关闭。
- 将固定版 `PaymentOrderResult` 的 JSON 字段与 Rust 用户订单字段白名单逐项比对，两边均为 46 个字段，集合相同。这是字段范围核对，不能代替页面及响应行为测试。
- 中间一次默认 Rust 全量测试中，并发安装返回 `[200,503]`，未得到预期的 `[200,403]`（`.cache/my-orders-default.log`）。原断言单独连续重跑 3 次均通过（`.cache/my-orders-setup-rerun.log`）；未修改安装逻辑，原因未定。
- 加入来源后台模式后的一次 Docker 重跑在构建候选库时失败（`.cache/my-orders-final-docker.log`）：显示设置白名单拒绝意外字段。已把后台模式移至独立的访问策略表并校验来源；没有放宽原显示设置校验。HTTP 用例同时检查缺少策略和策略来源不符时不开放已启用的用户支付接口。
- 修正后 Rust 默认 **205/205**、全特性 **222/222**；`cargo fmt --all -- --check`、默认及全特性全目标 Clippy（`-D warnings`）和带 `legacy-postgres` 的二进制构建均通过。日志 `.cache/my-orders-policy-{default,all,clippy,clippy-all,build}.log`。Python 和 Node 演练脚本语法检查通过。
- **修正后完整 Docker 演练退出 0**（`.cache/my-orders-policy-docker.log`）。由固定版 332 份 PG 迁移建库。来源设置仅管理员、本地允许普通用户登录时，该用户访问订单返回 403；用户支付可见的另一候选中，1280px、390px 两端均在原页面完成筛选、关闭确认框零写入、确认一次归档和列表刷新；仅可走审核的充值订单显示工单入口。未提交工单或退款。
- [恢复对账](../scripts/legacy_order_archive_fixture.py)：9 笔合成订单，允许处理历史退款的渠道 2 个，其中 1 个允许直接申请（该渠道已停用）。两端归档共 4 笔，逐条核对操作者和审计时间；库存仍被预留的订单继续可见。备份与归档前候选双向核对原订单、历史审计、钱包、冻结和退款行，无差异。另卷恢复拒绝旧管理员和用户会话，重新登录后保留归档结果及退款渠道；演练核对原 PG 和 SQLite 暂存输入摘要未变。

### 管理员归档已取消订单（`0047`）

- [HTTP 契约](../tests/auth_http/payment_orders.rs)：先复现路由缺失（合规后 DELETE 得到 405，而非非法 ID 应得的 400）。现已验证匿名 401、非管理员 403、未确认合规 423、非取消状态 400、不可见订单 404；库存预留、冻结不存在／未释放／归属不符返回 409，迁入依据缺失或不可信时不放行。拒绝后原单仍可读。注入归档审计写失败后，订单没有隐藏；两个真实会话并发时恰一成功且只有一条事件，后续重试 404。搜索、分页与详情一致。[升级用例](../tests/session_upgrade.rs)从 v46 验证旧密文字节不变、无自动归档。
- 原页面分页专项（旧路径 `frontend/src/views/admin/orders/__tests__/AdminOrdersArchive.spec.ts`） **1/1 通过**：末页仅一单时，归档拒绝后留在本页并保留弹窗；成功才回上一页。此用例使用模拟 HTTP，不代替真实浏览器验证。未修改产品 Vue 源码。
- SQLite 查询计划抽查（本机 `sqlite3` 3.54.0，2000 条合成订单，运行 `ANALYZE`）：详情按 `(kind,id)` 查找，状态分页使用 `payment_history_status`；两者均用归档表的唯一索引排除隐藏订单。无筛选的时间倒序分页在该数据分布下需要临时排序；对照 `0044` 原查询亦如此。这不是生产负载基准，分页 p95／p99 尚待独立验收。
- Rust 默认 **201/201**、全特性 **217/217**；格式、两套 Clippy（所有目标、警告视为错误）、带 `legacy-postgres` 的二进制构建均通过。前端类型检查、构建通过，范围检查原 98 个视图和 247 个组件缺失 0。
- **前端全量未通过**：`pnpm test:run --minWorkers=1 --maxWorkers=4` 共 319 个文件，265 通过、54 失败；2247 个用例中 2130 通过、117 失败，另有 7 个运行错误。失败涉及重复操作的幂等键、设置默认值、组件装载及登录等。与先前 `.cache/bulk-limits-vue-all-final.log` 逐项比较，Vitest 列出的 `FAIL` 名称相同；新增归档用例通过。这不代表既有故障已解决。见 `.cache/order-archive-vitest-final.log`。第一次仅指定最大 worker 数的运行因参数冲突没有执行测试，不计入这些数字。
- 首次 Docker 演练停在合成 PG 样本准备：未指定订单类型导致旧库按充值单校验并拒绝插入，尚未执行归档页面验证。已按固定版现有订阅订单夹具补上类型，没有放宽任何生产约束。演练入口为 `scripts/smoke-legacy-users.py <固定上游目录> --orders-browser`。
- 修正样本后候选库构建成功，随后 Docker 并行构建镜像时 Vite 进程被终止（`Killed`，`.cache/order-archive-final-docker.log`），这一轮也不计为浏览器通过。用同一 Dockerfile 单独运行 `docker build --target web .` 成功（`.cache/order-archive-docker-web-stage.log`），让完整演练复用该阶段，无需停止其他预览服务。
- [浏览器演练](../scripts/check-order-archive.cjs)与[恢复对账](../scripts/legacy_order_archive_fixture.py)：在单独构建的 6 笔订单候选库中，1280px 对无冻结订单、390px 对同一用户冻结已释放的订单，分别搜索、取消（无 DELETE）、再确认（一次 DELETE），筛选计数归零。库存预留订单返回 409，恢复后仍可查看。重启和从 SQLite 备份恢复后，两笔归档单详情均为 404；恢复拒绝旧会话，重新通过原 TOTP 登录后仍未重新出现。双向比对候选及备份的原订单与审计密文、来源清单、余额、钱包流水、赠金、冻结及分摊和退款行，全部相同；本地只有两条归档记录，操作者和 UTC 时间与审计详情一致。日志 `.cache/order-archive-serial-docker.log`。

- **本次完整 Docker 演练退出 0**（`.cache/order-archive-serial-docker.log`）：从固定版 332 份 PG 迁移建库，归档专项完成后继续跑原有用户、个人 Key、支付开关、订单历史、冻结和钱包的重建、重启与恢复回归；最终输入摘要不变。此结果限于该脚本覆盖的流程，不是全站放行结论。

### 管理员合规确认（`0046`）

- [HTTP 契约测试](../tests/auth_http/admin_compliance.rs)先复现缺失的状态接口（返回 404），再验证未登录 401、普通用户 403、未确认管理员访问用户管理／订单／账号导出／设置写入 423。对设置的拒绝不产生写入。错误语言或短语不能生成、更新记录；客户端指定他人 ID 不生效。测试覆盖两位管理员、已撤销会话、旧版本、文档路径不匹配、两次会话共享本人记录以及可信连接 IP 而非转发头。升级夹具从 v45 原生管理员和已有会话起步，升级不代签，也不撤销该会话。
- [浏览器演练](../scripts/check-admin-compliance.cjs)：两个独立 Docker 候选库分别使用 390px 英文、1280px 中文。原弹窗显示正文，Esc 不能关闭，短语错误时提交按钮禁用。通过原按钮提交后，刷新 `/admin/users` 能读到同一条确认和用户列表。新安装的原生面板也使用原登录表单完成确认；均仅使用隔离的合成测试账号。
- **Docker 演练退出 0**（`.cache/compliance-docker.log`）。PG 从 332 份迁移建库，独立重建的候选需要重新确认；SQLite 备份恢复拒绝旧会话，重新登录后读回相同确认时间、操作者和元数据。订单开关、两端宽度的菜单、搜索与审计回归通过；重启后保持，演练末尾原数据摘要未变。此次没有修改、取消或删除任何订单。
- Rust 默认 **199/199**、全特性 **214/214**；格式、两套全目标 Clippy（`-D warnings`）、`legacy-postgres` 二进制构建、测试脚本语法检查通过。最终日志 `.cache/compliance-rust-{final,all-final}.log`、`.cache/compliance-clippy-{final,all-final}.log`。首次升级测试的失败来自夹具在创建会话后改角色触发了既有撤销规则；已改为直接创建旧版管理员，未放宽生产规则。页面范围检查为 98 个视图、247 个组件，缺失 0。没有修改 Vue；未重跑全量 Vitest，此前的 117 项失败与 7 个运行错误仍未关闭。

### 支付配置与首次订单入口（`0045`）

- 原来 `settings/public` 在原生已安装库未返回 `payment_enabled: false`；先写失败契约（`.cache/payment-config-red.log`），再接入真实配置读取。[HTTP 测试](../tests/auth_http/payment_config.rs)验证匿名 401、普通用户 403、无证据或来源不一致 503，用户可见性与源配置冲突时不返回开启标志。充值档位 `null` 不会被改写成 `[]`。v44 已安装旧库升级后订单和冻结余额保留，配置凭据仍为空。
- `cargo fmt --all -- --check`、默认和全特性的全目标 Clippy（`-D warnings`）、`cargo build --locked --features legacy-postgres --bins` 通过。Rust 默认 **196/196**、全特性 **211/211**。日志 `.cache/payment-config-{rust,final-rust-all,clippy,clippy-all,final-build}.log`。Python 与 Node 脚本语法检查通过。原 98 个视图、247 个组件无缺失，没有修改 Vue；未重跑全量 Vitest，既有的 117 项失败和 7 个运行错误没有关闭。
- 首次 Docker 演练的关闭分支两种宽度均通过，开启分支在桌面通过。手机端脚本在应用挂载完成前跳过了打开菜单按钮，点击屏外侧栏超时（`.cache/payment-config-docker.log`）；脚本改为等待按钮并实际展开抽屉，未改 UI 或预填支付缓存。完整重跑使用[开关及渠道夹具](../scripts/legacy_payment_config_fixture.py)与[浏览器用例](../scripts/check-order-history.cjs)，结果见 `.cache/payment-config-final-docker.log`。
- **最终 Docker 演练退出 0。** 以 332 个固定版 PG 迁移建库。关闭候选库：1280px 与 390px 冷启动直达订单页均跳转功能设置，展开原侧栏仍有支付设置而无订单子项。开启但对用户隐藏的候选库：相同两种宽度均可由管理员冷启动直达、再从侧栏进入，搜索并查看两条审计；普通用户直达 `/orders` 均进入支付不可用页。两项后台配置请求均真实返回 200，无支付写请求。配置从两份独立候选、备份恢复与重启后读回一致；旧库调账未打开。PG 和 SQLite 暂存摘要在清理前未改变。
- 两条启用 Stripe 配置分别使用明文和 Go 生成的旧密文，同公钥允许迁移；停用 Stripe 与其他渠道不参与取值。26 项设置与钱包档位核对通过，公私钥误填、损坏密文、不同有效公钥、非法私有字段类型均拒绝发布候选库。报告不含公钥或测试私钥标记，暂存、候选、备份不含测试私钥标记。没有发起支付或退款。

### 管理员订单查询与审计（`0044`）

- **重复构建：** 同一来源和暂存资料另建两份候选库，分别生成密钥，用各自的管理员会话从真实接口读取两笔可见订单及关联审计；两次返回的完整 JSON 字段相同，不比较随机密文。演练日志 `.cache/orders-final-docker.log`。

- **本地迁移与恢复：** `python3 scripts/smoke-legacy-users.py <固定上游目录> --orders-browser` 完整退出 0（`.cache/orders-docker.log`）。固定版 332 份 PG 迁移生成空库，再用[合成订单夹具](../scripts/legacy_payment_order_fixture.py)造 3 笔订单（1 笔软删）、4 条审计（1 条指向软删订单、1 条无父订单）。两笔可见订单在备份恢复和重启后返回相同的列表及详情；同邮箱归档用户的订单仍按原 UUID 归属。含特殊字符的模糊搜索、精确筛选、分页、大额金额、微秒时序、订阅重置卡数量为零及空字符串均有断言。字段精度变化或引用不存在的用户时，拒绝迁移；候选库和备份中均没有明文二维码或审计正文测试标记。旧 PG 和暂存输入的摘要在演练清理前保持不变。
- **当时的界面与开关结果：** `0044` 阶段在 1280px、390px 均验证：无缓存时原路由因恢复库的支付配置不可用跳到功能设置；在测试浏览器预置原先“开启”的缓存后，原订单页可用真实 HTTP 搜索、点「查看」、显示两条审计并关闭弹窗。没有模拟 API 响应，没有支付写请求。这是当时的条件性验收，不是对首次进入订单页或旧站支付设置迁移的验收。当前脚本与证据见 `0045`。
- **工程回归：** 接入前未登录请求预期 401、实际 404（`.cache/orders-red.log`）；接入后[HTTP 契约](../tests/auth_http/payment_orders.rs)覆盖 401/403、无来源 503、原生空库、详情 404、密文或索引损坏返回 503。v43 原地升级不生成订单清单，不改变冻结余额。`cargo fmt --all -- --check`、默认与全功能的全目标 Clippy 均通过；`cargo test --locked --workspace` **191/191**，加 `--all-features` **205/205**；含 `legacy-postgres` 的二进制构建通过。
- **范围：** 未改 Vue。与固定提交比较，98 个视图和 247 个组件无缺失，路由、侧栏和开关文件无差异。没有重跑前端全量 Vitest；此前记录的 117 项失败和 7 个运行错误未关闭。本轮没有验证取消订单、履约重试、退款或向支付渠道查单。

### 恢复库同时读取旧流水和本地调账（`0043`）

- **Docker 与原页面：** `python3 scripts/smoke-legacy-users.py <固定上游目录> --mixed-browser` 从空 PG 应用 332 份迁移，完整退出 **0**。在已验收的恢复库备份的独立副本中放入一笔合成调账，与一笔旧流水的微秒时间相同；原 PG、候选库和余额不动。目标用户的 17 笔旧交易加上这一笔，三页合计 **18** 笔且 UUID 顺序一致。净额为零的调账分为赠金 `+0.00000001` 和充值 `-0.00000001`；该用户的积分明细由 33 条变为 **35** 条，全体用户由 35 条变为 **37** 条。重启前后对账一致，写接口仍拒绝。Chromium 在 1280px 和 390px 分别从原用量行打开余额弹窗、从原用户行点击余额进入积分变动页，确认同页显示新旧记录并实际翻页。见[恢复演练](../scripts/legacy_mixed_history_fixture.py)和[浏览器操作](../scripts/check-mixed-history.cjs)。这不等于通过了迁入后的真实调账提交。
- **演练修正：** 首次运行在装载独立副本时尝试 `chown`，被容器的 `--cap-drop=ALL` 拒绝，退出 1；没有在此次运行宣称浏览器通过。改由容器应用用户以 `0600` 创建临时输入，保留全部权限限制；完整重跑结果见 `.cache/mixed-history-final-docker.log`（首次为 `.cache/mixed-history-docker.log`）。
- [HTTP 契约测试](../tests/auth_http/mixed_history.rs)在接入前复现 3 个失败：余额历史只见 2/3 笔、积分页只见 2/6 条，跨表可以复用交易 ID。接入后，验证微秒时间相同时两种来源统一排序、分桶跨页、净额为零的双桶调账、复用来源编号不丢交易、同邮箱的归档用户不串账，以及清单不一致时仍返回 503。
- [升级测试](../tests/session_upgrade.rs)：在 v42 同一 ID 下预置不同金额的两笔记录。升级被拒，两条原值与迁移版本号均未变化；将夹具设置成两个不同交易 ID 后，升级能读到两笔，未生成历史清单或开启网关。跨来源插入和修改 ID 的四种冲突操作均被拒。
- Rust 默认 **189/189**、全功能 **200/200**，格式检查、两配置全目标 Clippy、启用 `legacy-postgres` 的锁定构建通过。原余额历史弹窗的 Vitest **5/5**，98 个视图与 247 个组件的范围检查通过。日志 `.cache/mixed-history-{red,rust,all,clippy,clippy-all,build,vue}.log`。本轮未改 Vue，未重跑全量 Vitest；此前 117 项失败和 7 个运行错误未关闭。

### 旧钱包冻结、赠金分摊和支付退款（`0042`）

- **Docker 恢复与对账：** `python3 scripts/smoke-legacy-users.py <固定上游目录>` 从空 PG 应用 332 份迁移。两次构建结果一致；备份恢复并重启后，6 笔冻结、4 条分摊、2 笔退款的迁入字段与 PG 逐项相同。识别出预置的 1 名用户冻结余额差异、2 个批次冻结额差异，以及 1 笔赠金未被批次完全覆盖的支付退款。只记录差异，不改余额。原有 18 笔余额流水、35 条积分明细仍可查询。校验结束、清理合成数据之前，源表与暂存库摘要和演练前一致。
- **样本与拒绝条件：** [合成夹具](../scripts/legacy_hold_fixture.py)含 6 笔冻结（5 种状态）、4 条赠金分摊和 2 笔退款。覆盖大额 CNY、手续费、微秒时间和无冻结单的失败退款。金额列精度变化、跨用户分摊、退款订单归属不符、错连冻结单、本金或过期赠金抵扣不符、已退款拆分失衡均有拒绝断言。只投影用于核账的字段，不把历史退款当成支付指令重放。
- **复现记录：** 首次运行在逐字段对账完成后退出 1：测试收尾先删归档用户，但分摊仍引用其赠金批次。只修正了合成数据的清理顺序，没有修改迁移逻辑、放宽外键或删除非夹具数据。随后从空库完整重跑，末项 schema guards 通过，退出 **0**。首次和最终日志分别为 `.cache/hold-pg.log` 与 `.cache/hold-final-pg.log`。
- **升级与工程回归：** v41 就地升级保留原余额，不生成历史记录。Rust 默认 **185/185**、全功能 **196/196**；格式、两种配置的全目标 Clippy、带 `legacy-postgres` 的锁定依赖构建通过。日志 `.cache/hold-final-{rust,rust-all,clippy,clippy-all,build}.log`。
- **前端范围：** 对固定提交执行结构检查：98 个视图、247 个组件无缺失，路由、侧栏与开关文件无差异。本轮没有修改 Vue，也没有操作浏览器退款按钮或重跑全量 Vitest；此前的 117 项失败、7 个运行错误未关闭。

### 旧站赠金与充值设置（`0041`）

- **旧库、重建与恢复：** 运行 `python3 scripts/smoke-legacy-users.py <固定上游目录>`，退出 0。固定版本 332 份 PG 迁移，6 名合成用户，6 个赠金批次。两次候选构建的批次、逐用户清单和充值设置一致；从隔离卷备份恢复，重启后再次备份，全部批次按原始 ID、六个金额、来源、状态与三个时间字段和 PG 逐项一致。三项源设置规范成两个阶梯（0 对应 1%、12.30 对应 4.56%），两个返佣开关均保留为开启。输入源和暂存 SQLite 摘要前后相同。日志 `.cache/grant-audit-pg.log`；[合成样本与断言](../scripts/legacy_grant_fixture.py)。
- **源内差异：** 两名归档用户的期初赠金都是 `1.00000003`，其批次剩余分别为 `1.00000002` 和 `1.00000004`。虽合计相符，两人均独立报差；另一归档用户的负赠金无剩余批次，也记为差异。共 3 人，未改动余额，没有重放流水。恢复实例中，即使目标用户金额对得上，管理员三个调账操作仍返回 503；普通用户 403。原 18 笔流水、35 条积分明细仍可查。
- **拒绝发布：** 把冻结列变成 `numeric(21,8)`、提供重复档位、非布尔返佣值、或插入 PG 可存但 Rust 不接受的 `NaN` 金额，分别验证拒绝构建或预检；失败构建不留发布目录。v40 原地升级先复现缺表，再验证已有余额不变，两张对账表都为空，不补策略。
- **回归：** 格式、默认和全功能全目标 Clippy 均通过；Rust 默认 **184/184**、全功能 **195/195**。原充值弹窗和奖励计算的两份 Vitest 共 **6/6**；98 个视图、247 个组件仍在，路由、侧栏与前端开关未改。未重跑全量 Vitest，上次的 117 项失败和 7 个运行错误仍未关闭。日志 `.cache/grant-audit-{default,all,clippy,clippy-all,vue}.log`。
- **原生 Docker 回归：** `python3 scripts/smoke-setup.py --admin-wallet` 退出 0。1280px 原充值弹窗存入 `3.125`，390px 原退款弹窗扣减 `1.25`；强制终止进程并重启后，重放首笔请求未重复入账，实际余额仍为 `1.875`，两种历史各有两条记录。见 `.cache/grant-audit-native.log`。旧库验证用 HTTP，本轮未对旧库做浏览器提交。

### 管理员调账写入（`0040`，原生管理员会话）

- [HTTP 契约测试](../tests/auth_http/balance_write.rs)：新增路由前，成功和普通用户权限用例都返回 404。接入后，两个同键并发请求只入账一次，重放返回首次快照，改 payload 得 409。验证退款优先消耗赠金、`set` 调整两桶但保留冻结额、无净变化时不生成净变动凭证；旧期初余额不生成赠金，普通用户不能写。分别令四张表的 INSERT 被触发器忽略，并令回执 INSERT 抛错，验证所有余额、批次、凭证和流水整批回滚。
- 充值档位：合成本金 `9.99500001`，选档时按 `10.00` 命中 `12.34%`，本金按原精度入账，另有赠金 `1.23400000`。两笔流水、一笔净变动凭证，累计充值不增加。启用需要返佣的策略时，服务返回 503，不产生部分充值。
- [原页面与 Docker](../scripts/check-admin-wallet.cjs)：运行 `python3 scripts/smoke-setup.py --admin-wallet`，在 1280px 通过充值弹窗存入 `3.125`、在 390px 通过退款弹窗扣减 `1.25`。强制终止（SIGKILL）后用同一卷重启，使用原键和请求重放得到最初 `3.125` 的回执，实际余额为 `1.875`，两种历史查询均只有两条。此项覆盖提交后重启，不是声称已在每个数据库指令边界杀进程。本轮未改 Vue，未重跑前端全量套件。
- **旧库恢复：** `python3 scripts/smoke-legacy-users.py <固定上游目录>` 退出 0。对应用 332 份原版迁移的隔离 PostgreSQL 构建并恢复 SQLite 候选库后，按 `add`、`set`、`subtract` 三种操作调用调账：普通用户均为 403，管理员均为 `503 WALLET_POLICY_UNAVAILABLE`，前后读取的目标用户详情一致。余额历史仍与源库 18 笔记录相符，积分变动仍为 35 条。本轮验证旧库 HTTP，未启用浏览器参数；日志 `.cache/admin-wallet-legacy.log`。
- **最终回归：** 补全四项忽略写入的回滚断言后，Rust 默认配置 **181/181**、全功能配置 **192/192**，两种配置全目标 Clippy 和格式检查通过（`.cache/admin-wallet-final-{rust,all,clippy,clippy-all}.log`）。在同一最终版本重跑上述原生 Docker 浏览器流程，退出 0（`.cache/admin-wallet-final-docker.log`）。这些结果不关闭此前全量 Vitest 的 117 项失败和 7 个运行错误。

### 保留原功能范围：结构检查与调账弹窗基线

- 对固定提交运行 `bash scripts/check-ui-scope.sh <上游 Git 仓库目录>`：`views` 中 98 个 `.vue`、`components` 中 247 个 `.vue` 在本项目均存在且非空；路由表、侧栏和前端功能开关三个文件与基线 Git 对象一致。脚本另通过 `bash -n`。这不是全站行为验收。
- 在 `frontend` 中运行 `pnpm exec vitest run src/components/admin/user/__tests__/UserBalanceModal.spec.ts src/components/payment/__tests__/rechargeBonus.spec.ts`：2 个文件、6 项通过。这些是弹窗与档位计算测试，不是 Rust 写账、Docker 端到端或旧库迁移测试；本次未重跑后者。

### 2026-11-21：用户列表点击余额查看积分变动（`0039`）

| 验证项 | 本轮结果 |
| --- | --- |
| 旧库与恢复 | 在应用固定上游 332 份迁移的 PostgreSQL 上，用 18 笔流水产生 35 条非零分桶明细。两次候选构建结果一致；在备份恢复后的实例，将 HTTP 全部 35 行的 15 个字段（包括归档用户、来源、冻结额和可空快照）与源查询逐行比对。原始充值桶合计 `9.99999999`、赠送桶 `3.87654322`，没有重放流水。两类列精度被修改时均拒绝构建。 |
| 原 Vue 页面 | [浏览器用例](../scripts/check-point-changes.cjs)在 1280px 和 390px 从真实用户行点击余额。目标用户 33 条，第二页 13 条；邮箱、赠送和增加组合筛选返回 15 条；切回全部用户恢复为 35 条。搜索备注无匹配，重置后重新显示。两种宽度均通过，未修改 Vue。 |
| 原生扣费 | `python3 scripts/smoke-messages.py`：回环模拟两笔已结算扣费，各 `-0.00040000`，余额从 `1.00000000` 到 `0.99960000` 再到 `0.99920000`。重试、进程终止、两次重启后，公开交易 UUID 和来源请求编号仍与余额历史、用量记录对应；没有多扣一次。 |
| HTTP、升级、工程回归 | [HTTP 契约](../tests/auth_http/point_changes.rs)先红后绿。覆盖管理员校验顺序、日期边界、字面搜索、同邮箱不同用户、并列分页、冻结额、精确大数和不可用快照。v38 升级保留旧流水但不签发分桶清单；来源缺失或不一致返回 503。`cargo fmt`、两配置全目标 Clippy 均通过，Rust 默认 **174/174**、全功能 **185/185**。 |

复现旧库浏览器演练：`python3 scripts/smoke-legacy-users.py <固定上游目录> --browser`；本轮日志 `.cache/point-changes-{legacy,native,rust-default,rust-all}.log`。日期范围在 HTTP 层验证，本轮没有自动操作浏览器日期选择器。未测试受限管理 Key、管理员手动调账、生产规模吞吐；未重跑全量 Vitest，上一轮失败仍未关闭。此表不能代替全站验收。

### 2026-11-21：管理员查看用户余额历史（`0038`）

- **旧库 Docker：** 固定版 332 份 PG 迁移，包含 18 笔合成流水（活动用户 17 笔、归档用户 1 笔）。原始带符号金额合计 `13.87654321`，两次独立构建的只读明细一致；字段从 `numeric(20,8)` 变成 `numeric(21,8)` 时拒绝发布。快照恢复后，目标用户 `capture` 在接口中为 0，库里保留 `-2.12345678`；归档用户返回 404、普通会话 403。服务重启后再次比对整个活动用户历史响应不变。命令：`python3 scripts/smoke-legacy-users.py <固定上游目录> --browser`，本轮日志 `.cache/balance-history-legacy-usage.log`。
- **原页面：** [浏览器用例](../scripts/check-balance-history.cjs)从 `/admin/usage` 点击用量行邮箱，在 1280px 和 390px 验证真实流水分为 15 和 2 条，累计充值不随页码改变。失败画面单独在浏览器模拟 503，对比改动前后，不把模拟响应当成迁移证据。截图：桌面 [之前](evidence/wallet-history/before-1280.png)／[之后](evidence/wallet-history/after-1280.png)，手机 [之前](evidence/wallet-history/before-390.png)／[之后](evidence/wallet-history/after-390.png)。初稿从用户列表点余额的用例超时；复核确认该按钮应导航到独立的积分变更页，已更正测试和清单，产品导航未改。

- **原生 Docker：** [模拟上游演练](../scripts/smoke-messages.py)验证同一请求重试、进程终止、校验错误拦截和两次重启。最终只有两笔 `-0.00040000` 的钱包扣费，两个公开 UUID 不同，弹窗返回的 `code` 匹配用量记录的 `request_id`。首次并发构建超时发生在测试前；改为先构建 Rust 阶段，再构建完整镜像，重跑成功，见 `.cache/balance-history-native-final.log`。构建期间 Docker Desktop（约 4 GB 内存）曾令上一阶段预览容器 OOM；已重新启动同一容器并确认 `/health` 正常，未重建其数据卷。

- [HTTP 契约](../tests/auth_http/balance_history.rs)先出现 404 而非期望的 401，接入后通过。覆盖普通用户 403、无效 UUID 400、缺失／归档用户 404、来源缺失或不匹配 503、空页、按 UUID 隔离同邮箱用户、并列时间顺序、八位金额、`capture` 仅展示为零，以及累计充值不取流水和。请求每页 150 条时按旧站回显 150，底层只取 100 条；旧版 `type` 参数不实际筛选。
- 原生钱包的同一扣费重试后只存在一个公开 UUID 和一条负金额，读接口不改余额。[升级测试](../tests/session_upgrade.rs)用 v37 扣费行升到 v38，两次打开 SQLite 后 UUID 相同；不填造旧库清单、会话或新扣费。默认 Rust **171/171**、全功能 **182/182**，两套全目标 Clippy、格式检查和离线迁移 CLI 构建通过（日志 `.cache/balance-history-*.log`）。
- [弹窗专项](https://github.com/AsukaCC/EasySub2api/blob/895bbb145330b837e5bee817749dda7a13326dac/frontend/src/components/admin/user/__tests__/UserBalanceHistoryModal.spec.ts) **5/5**；`pnpm typecheck` 和 `pnpm build` 均通过。前端全量 Vitest **未通过**：318 个文件，264 个通过、54 个失败；2246 项中 2129 通过、117 失败，另报 7 个运行错误。未逐项归因，不将这些失败豁免或计入本项通过。充值、手动扣款和旧站收费切换均不在此项验收内。

### 2026-11-21：管理员用户等级规则（`0037`）

- [HTTP 契约](../tests/auth_http/user_levels.rs)：初稿的两个失败分别是创建时间缺失、普通用户的无效表单先返回 400。现已覆盖管理员鉴权优先级、默认规则保护、成员与引用保护、基础 UUID 保留、精确阈值和倍率舍入、旧候选库缺证据拒绝删除，以及事务中途失败后元数据和层级均不变。`add/remove/replace` 对活动用户整批校验，重复提交只统计实际变更。原生新增用户选用当时的默认规则；现有分配不跟随默认切换。
- **原生 Docker 通过。** `python3 scripts/smoke-setup.py --user-levels` 使用[原页面浏览器脚本](../scripts/check-user-levels.cjs)，在 1280px、390px 上操作创建（POST 后 PUT）、增加层级、编辑倍率、添加成员、转回默认和切换默认，核对受保护按钮，手机删除规则。容器重启后核对完整规则列表、层级 UUID 及实际成员归属。未修改 Vue，未重跑全量 Vitest。
- **数据库升级：** `tests/session_upgrade.rs` 从 `0036` 升级并保留会话，证明原有默认规则和基础层级的未知时间仍为 `NULL`，引用及来源清单为空。新结构不等于从旧站补全历史。
- **旧站 Docker 通过。** 固定版本 332 份 PostgreSQL 迁移、只读源、构建候选库和快照恢复。合成公告含重复 UUID，停用的动态折扣也引用同一层级；SQLite 对账得到两个不同来源、源 ID 与层级创建时间一致。恢复实例返回成员数加两条引用，移除该层级得到 409，整个规则不变。桌面与手机的原页面操作、重启后的完整列表、钱包和身份以及迁移输入不变性均通过。首次演练中，修改已暂存的源分组导致预检拒绝；把合成政策放在暂存前，从空库重跑，未绕过校验。完整命令 `python3 scripts/smoke-legacy-users.py <固定上游目录> --browser` 退出码 0，日志 `.cache/levels-legacy-rerun.log`。
- **Rust 回归通过：** 默认配置 168 项，`--all-features` 179 项；`cargo fmt --all -- --check` 与两种配置的全目标 Clippy（`-D warnings`）通过。日志 `.cache/levels-{default,all}-final.log`。本节验收管理员会话的规则管理；批量等级画像、完整计费、受限管理 Key 和全站生产切换不在该项结论中。

### 2026-11-21：管理员编辑用户资料（`0036`）

- [编辑与授权契约](../tests/auth_http/user_grants.rs)：实装前正常表单和角色提升均返回 400；实装后检查管理员与普通用户权限、邮箱冲突整笔回滚、改密使原会话失效、旧密码不可登录、无关邮箱别名保留、重复提交不新增并发调整、单独提交 `balance` 不变更钱包。归档用户拒绝编辑；现任管理员不能被直接停用，也不能自降级。
- 原生 Docker：`python3 scripts/smoke-setup.py --user-edit`。使用合成管理员，在原 `/admin/users` 的 1280px 和 390px 视口修改用户名、备注、并发和 RPM，提交后列表刷新并重开核值。重启后旧会话仍可读取这些非身份字段。未改 Vue；本轮未运行全量 Vitest，既有失败仍未关闭。
- 旧站 Docker：`python3 scripts/smoke-legacy-users.py <固定上游目录> --browser` 退出码 0。隔离 PostgreSQL 应用 332 份源迁移；构建 SQLite 候选库、从快照恢复后，用原 Vue 恢复两名归档用户，分别以原密码和各自的验证器登录。管理员在 1280px、390px 依次编辑其中同一人；重启后两人的会话仍可读取本人资料。新快照内目标用户名为 `reader-390`，并发从 5 调到 7 再到 8，累计差额为 +3；两个旧邮箱身份 UUID、未验证状态及验证器最后使用步数与预期一致。原历史与钱包对账通过，迁移输入未变。日志：`.cache/user-edit-{docker,legacy}.log`。
- Rust 回归（本轮加入等级规则契约后）：默认 **164/164**、全功能 **175/175**；两种配置的全目标 Clippy（`-D warnings`）和 `cargo fmt --all -- --check` 通过。另用真实 TOTP 流程验证近期二次验证仅授权当前管理员会话，不会连带授权另一会话。日志：`.cache/level-rules-*.log`。
- `0035` 升级测试检查旧会话保留、新调整表为空；新安装测试另验实际的并发差额与角色审计。本项不验收余额加减、旧调账历史、自定义属性、管理 Key、MCP 或生产数据。

### 2026-11-21：用户管理批量编辑限额

- **HTTP 契约：** `tests/auth_http/bulk_limits.rs` 通过 2 项，覆盖管理员鉴权、必填字段、负值、500 个上限、重复／空／`null`／不存在用户、归档排除、`all=true`、显式 0、旧 set/add/clamp、int4 溢出和触发器故障整批回滚。`count_tokens` 回环用例改由管理员调用 `batch-limits` 热更新 RPM；并行请求只有一笔到达模拟上游，另一笔返回 429，钱包与用量事件不变。日志：`.cache/bulk-limits-http.log`、`.cache/bulk-limits-gateway.log`。
- **原生 Docker 与原页面：** `python3 scripts/smoke-setup.py --bulk-limits` 通过。原 Vue 在 1280px、390px 选择目标用户，只改 RPM 或同时显式提交并发 `13`／RPM `0`，取消确认时不发 POST；确认后列表刷新、选中状态清空、钱包字段不变，重启后管理员原会话和等级默认分配仍可读。手机卡片的选择框与邮箱字段发生遮挡，已在用户表局部增加右侧间距；前后截图为 [before](evidence/user-bulk-limits/before-390.png) / [after](evidence/user-bulk-limits/after-390.png)。日志：`.cache/bulk-limits-native-final.log`。
- **旧库：** `NODE_PATH=... CHROME_BIN=... python3 scripts/smoke-legacy-users.py <固定上游检出> --browser` 退出码 0。固定上游 332 条 PostgreSQL 迁移、独立候选库与快照恢复演练接入相同的原页面脚本；管理员修改选中用户的并发／RPM，普通会话 POST 仍拒绝，重启后管理员与普通用户会话读取新值，未选用户、钱包、积分和迁移源保持不变。日志：`.cache/bulk-limits-legacy-final.log`。
- **工程检查：** `cargo fmt --all -- --check`、默认与 `--all-features` 全目标 Clippy、离线迁移 CLI 构建和 Rust workspace 测试通过，分别为默认 `176`、全功能 `187` 项。批量限额相关 Vue 专项为 2 个文件、10 个测试通过；`vue-tsc --noEmit` 和 Docker 前端构建通过。前端全量 Vitest 仍失败（54 个文件、117 个测试失败及 7 个运行错误），主要是既有设置页 API mock 和 i18n 测试环境问题，不作为本项通过依据。

### 2026-11-21：用户编辑弹窗的等级规则分配

- [HTTP 契约](../tests/auth_http/user_grants.rs)：管理员可读取规则列表和目标用户的当前分配；启用规则可替换，空数组回到默认规则；禁用规则返回 `409 USER_LEVEL_RULE_DISABLED`，多规则、非 UUID 和不存在规则拒绝，普通用户不能调用。层级的 `min_spend` 和 `default_multiplier` 以精确 JSON 数字返回。
- 原 Vue Docker：`python3 scripts/smoke-setup.py --user-edit`（本机需设置 `NODE_PATH` 和 `CHROME_BIN`）。桌面 `1280px` 与手机 `390px` 均实际等待规则列表、用户分配，并在保存主表单后收到独立的等级规则 `PUT`；刷新、重开和重启通过，未修改 Vue。
- 固定上游旧库：`python3 scripts/smoke-legacy-users.py <固定上游目录> --browser` 退出码 0。332 份 PostgreSQL 迁移、SQLite 候选库、快照恢复和两名归档用户恢复后，原页面在两种宽度读取并提交规则分配；旧 UUID 和钱包／身份对账保持通过。日志：`.cache/user-edit-legacy.log`。
- Rust 回归：默认 **164/164**、`legacy-postgres` **175/175**；两种配置的全目标 Clippy 和 `cargo fmt --all -- --check` 通过。日志：`.cache/level-rules-{default,all,clippy-default,clippy-all}.log`。
- 范围边界：没有新增迁移；等级规则创建、编辑、停用、删除、成员查询、批量分配、动态折扣和完整等级管理页仍未验收。

### 2026-11-21：复合组 OpenAI Responses WebSocket 直连文本

| 检查 | 结果 |
| --- | --- |
| [套接字与账本契约](../tests/auth_http/composite_ws.rs) | 实装前别名首帧返回 400。实装后覆盖 `responses` 优先于 `any`、实际使用精确声明账号、相同物理连接续接、拒绝跨连接引用、同一账号与最终模型但复合目标改变时拒绝续接。未知价格、跨平台歧义和 Grok 目标均未拨号。四笔成功合计 `0.00002880`；一笔已发送但供应商回报模型未知，未扣费。 |
| `python3 scripts/smoke-realtime.py --turns --composite` | 通过管理 API 创建复合组、设定响应规则并创建组 Key；停机为临时库绑定导入账号。禁用规则后旧连接不能再派发。重启后 4 笔已结算、3 笔结果未确认，余额 `0.99992700`；原 Vue 桌面与手机版验证错误详情和脱敏。 |
| `python3 scripts/smoke-realtime.py --paid --composite` | 并发重复请求、取消、断线、回执故障及强制中断；两次启动对账均为 6 笔已结算、2 笔结果未确认、6 条钱包扣款，余额 `0.99974500`。原 Vue `/usage` 在 1280px 和 390px 均展示公开别名与 WS 用量。 |
| 原无分组 Key 对照 | 不加 `--composite` 分别重跑 `--turns` 和 `--paid`，原续接、撤权、钱包恢复、用量与错误页面检查均通过。四次 Docker 演练各用独立临时库和随机命名容器，结束后已清理。 |
| Rust 回归 | 默认 **160/160**，全功能 **171/171**；格式检查及两种配置的全目标 Clippy（`-D warnings`）通过。日志 `.cache/composite-ws-*.log`。本轮未改 Vue 源码，未重跑全量 Vitest；既有失败未关闭。 |

范围仅限原生安装、显式指定模型、已支持价格的 OpenAI 文本轮次和本地模拟上游。不能证明真实供应商、Grok、组级转发、工具、订阅或生产迁移已验收。首帧与后续轮次的可见模型语义和回退条件见[迁移记录](migration-report.md)。

### 2026-11-21：复合组 Anthropic 直连网关（无新迁移）

- [HTTP 契约](../tests/auth_http/composite_gateway.rs)：实装前同一公开别名请求返回 503；实装后，`messages` 采用专用规则，`count_tokens` 采用 `any` 规则且不扣费。回环上游核对实际账号和模型；仅由账号映射识别的别名不会落到优先级更高的通配账号。未命中、跨平台歧义、停用规则且无其他匹配、退休模型、非 Anthropic 目标及未验证价格均未产生额外派发。三笔成功请求各扣 `0.00001700`；第四笔上游回报未定价模型，保持 `sending` 待核对，相同请求号重试未形成新账。
- `python3 scripts/smoke-messages.py --composite --browser`：独立新安装、实例运行时不访问外网，仅以回环服务模拟供应商。通过管理 API 建组、设定显式规则和创建个人 Key，停机时给临时库加入账号绑定。首轮夹具省略分组倍率，实际按 0 结算，和预期不符；显式设为 1 后重跑通过，未修改产品默认值。两笔已结算合计 `0.00080000`，钱包余 `0.99920000`；进程被强制终止的一笔保留未确认，重启两次没有再次上送或扣费。原 Vue 在 1280px 与 390px 均验证 Key 余量、本人用量中的公开别名、错误详情和用户隔离。
- 默认 Rust **159/159**，全功能 **170/170**；`cargo fmt --all -- --check` 和两种配置的全目标 Clippy（`-D warnings`）通过。日志：`.cache/composite-gateway-{red,default,all,clippy,clippy-all,docker-final}.log`。未改 Vue 或运行全量 Vitest；本轮不覆盖旧站实际派发、复合 Responses WS、Anthropic 流式回复、其他供应商或可配置费率。

### 2026-11-21：复合路由管理与预览（沿用 `0035`）

- [四项 HTTP 契约](../tests/auth_http/composite_routes.rs)先复现接口未注册，随后验证五个管理操作：匿名与普通用户拒绝、跨组操作不泄露记录、重复规则冲突、PUT 完整替换、软删除后可新建、坏枚举与缺迁移清单拒绝。创建返回 `201`，其余成功操作返回 `200`。无效请求使用固定错误消息，不回显请求内容；不逐字复刻上游绑定库错误。
- 预览区分精确、前缀、端点专用和通用规则；空的前缀上游透传具体请求模型。仅本组有效绑定的、配置为活动且可调度的账号能声明精确别名，临时限流或到期不改变配置归属。归属跨平台时返回未匹配原因；如有 OpenAI 网关族 OAuth／setup-token 声明方，不从模型名猜平台。账号目录损坏时，可识别的名称使用内置识别，未知别名返回错误。损坏密文用例首次被数据库长度约束拦截，改用等长损坏数据后通过。
- [原 Vue 弹窗验收](../scripts/check-composite-routes.cjs)：原生 Docker 的管理员在 1280px 和 390px 创建、编辑和预览，取消再确认删除，重开仍能区分保留的 UUID 和已归档的 UUID。重启后 HTTP 读回，再从已恢复的 SQLite 快照按 UUID 核对。未改前端，未重跑全量 Vitest，其既有 126 项失败及 7 个运行错误仍未关闭。
- Rust 默认 **158/158**、全功能 **169/169**；格式检查、两种配置的全目标 Clippy（`-D warnings`）以及带 `legacy-postgres` 的二进制构建通过。日志：`.cache/composite-admin-{rust,rust-all,clippy,clippy-all,build}.log`。不覆盖实际网关选路或计费，也不代表全站验收完成。

### 2026-11-21：管理员删除分组（`0035`）

- [HTTP 契约](../tests/auth_http/group_delete.rs)：实装前 3 项因路由 `405` 失败，最终 4 项通过。覆盖匿名和普通用户拒绝、坏 ID、并发删除一成一败、删除后 GET 不可见、标准组不归档订阅、订阅组清授权与绑定并归档订阅和复合路由、不改其他组或先前归档时间；在归档组前注入 SQLite 错误，前面的级联操作全部回滚。有效个人 Key 删除前可查额度，删除后保留组 ID、返回 `GROUP_DELETED`。带键复制后删除：短期回执仍重放历史响应但不会复活旧 UUID；回执过期后重试会产生新的副本。
- [迁移升级测试](../tests/session_upgrade.rs)：`0034` 候选库升级不会凭空得到复合路由来源清单；对缺乏清单的候选库执行删除会拒绝且组保持原状。升级不会自动开放调度或生成历史路由。
- [原 Vue 验收](../scripts/check-group-delete.cjs)：隔离原生 Docker，在 1280px 删除标准组、390px 删除订阅组。验证两种确认信息、取消不发 DELETE、确认只发一次、真实响应、列表移除和 GET `404`。容器重启后两个 UUID 仍不可见。未改 Vue。
- 固定 PG 16 的 332 份迁移生成合成源库，迁入 SQLite 并从快照恢复到独立容器。原桌面删除 `migration-catalog`、手机删除 `migration-plan`，再重启，两个 UUID 均为 `404`。删除前后快照逐项比较：目标授权和绑定已移除；先前归档的路由和订阅保留归档时间，未物理删行；个人 Key 的组 ID、计量窗口、钱包、归档用量及成本一致。来源表和暂存输入摘要未变。首次脚本传入完整用户对象，因 `Decimal` 不能序列化，在发出 DELETE 前退出；改传所需的 ID、邮箱和角色后完整重跑通过。两套 Docker 均退出 `0`，未操作演示实例。旧库证据：`.cache/group-delete-legacy-{1,2}.log`。
- 格式检查、默认和全功能全目标 Clippy（`-D warnings`）、带 `legacy-postgres` 的二进制构建通过。Rust 默认 **154/154**、全功能 **165/165**，两者不相加。日志：`.cache/group-delete-red.log`、`.cache/group-delete-final-{rust,rust-all,clippy,clippy-all}.log`、`.cache/group-delete-build.log`、`.cache/group-delete-native-1.log`。未重跑全量 Vitest，既有 126 个失败和 7 个运行错误仍未关闭。复合路由配置界面、实际选路、受限管理 Key 和通知的后台消费另验。

### 2026-11-21：从原页面整组复制（`0034`）

- [HTTP 契约](../tests/auth_http/group_duplicate.rs)：入口实装前 3 项因 `404` 失败；追加测试先复现回执未遮盖嵌套字段，修正后共 **5/5**。验证匿名／普通用户拒绝、管理员降权后旧会话不可重放、不同管理员或来源复用同一键冲突、同键并发只有一个 UUID、过期后按业务记录恢复、超 64 KiB 回执按 UUID 读取。初次返回真实 DTO，仅缓存快照按固定版敏感字段名脱敏；未把大响应截断为无效 JSON。
- 副本停用、保留排序及默认有效期。覆盖名称后缀与超字节长名、翻译说明、配置重置、OAuth 和归档账号过滤、绑定优先级与源数据不变。向通知表注入失败，验证无副本和额外绑定、同键立即重试收到退避错误。[升级测试](../tests/session_upgrade.rs)另验 `0033` 候选库已有绑定升级为 `50`，缺乏来源证明的有效期不回填。
- [原 Vue 浏览器脚本](../scripts/check-group-duplicate.cjs)：原生 Docker 的 1280px 页面模拟服务端成功但客户端未收到响应，刷新再点，核对同一请求键、回放响应头及同一 UUID；390px 第二次独立操作得到 ` (Copy 2)`。两端核对表格、编辑回显、成员 UUID；重启后通过 HTTP 和恢复快照核对成员，快照中的源与副本优先级均为 `[10,11]`。日志：`.cache/group-duplicate-native-2.log`。
- 固定 PG 16 的 332 份上游迁移建库后，迁入 SQLite 并恢复到另一容器。原组的 91 天有效期读回一致，使用旧操作键重试取得原 UUID。此后用同一浏览器脚本复制两次，重启后仅新增两个普通新建组和两个停用副本；原组顺序不变，成员和组内优先级经写后快照核对。旧用量、成本、钱包扣款和源库及暂存输入摘要保持一致。两套 Docker 演练均退出 `0`，未触碰独立演示实例。日志：`.cache/group-duplicate-legacy-2.log`。
- `cargo fmt --all -- --check`、默认及全功能的全目标 Clippy（`-D warnings`）、`legacy-postgres` 二进制构建通过。Rust 默认 **149/149**、全功能 **160/160**，两者不相加。日志：`.cache/group-duplicate-{red,edge-red,final-contract,final-rust,final-rust-all,build,clippy,clippy-all}.log`。本次未改 Vue 源码，未重跑全量 Vitest；历史记录的 126 个失败、7 个运行错误未关闭。分组删除、受限管理 Key 和实际调度不计入本项。

### 2026-11-21：新建普通分组，可选复制来源成员（沿用 `0033`）

- [创建接口契约](../tests/auth_http/group_create.rs) 5 项通过。前三项先复现路由 `405`；后两项先复现自定义消息模型映射 `501` 和来源不存在被重名 `409` 掩盖。覆盖管理员／未登录／普通用户、服务端 UUID、归档名复用、并发重名、缺省与显式 `null`、价格精度、译文、模型映射别名、来源平台和 OAuth 过滤，以及故障注入后无空组或残留绑定。日志：`.cache/group-create-red.log`、`.cache/group-create-edge-red.log`、`.cache/group-create-final-contract.log`。
- [原 Vue 浏览器验收](../scripts/check-group-create.cjs)：原生 Docker 隔离恢复实例上，1280px 从两个来源创建含 3 个不同成员的组，390px 不选来源创建空组。核对实际 POST、响应 UUID、刷新后的表格、独立 GET、按组过滤的成员 UUID 及重开表单。重启后按 UUID 查组，再将快照恢复到另一目录，验证新组存在且成员集合准确（空集也检查组存在）。日志：`.cache/group-create-native-1.log`。
- 固定 PG 16 的 332 份上游迁移生成源库；迁入 SQLite 并恢复到独立容器后，使用同一浏览器脚本在 1280px／390px 创建组。重启后检查原组排序序列不变、仅两个新 UUID 增加且排序为 `0`；HTTP 和写后快照逐组核对成员。历史用量、成本、钱包扣款及源库与暂存输入对账通过。两套 Docker 脚本均退出 `0`，未操作演示实例。旧库日志：`.cache/group-create-legacy-1.log`。
- `cargo fmt --all -- --check`、两种配置的全目标 Clippy（`-D warnings`）、`legacy-postgres` 二进制构建通过；Rust 默认 **143/143**，全功能 **154/154**，两者不相加。日志：`.cache/group-create-{build,clippy,clippy-all,rust,rust-all}.log`。Vue 源码未改，本次未重跑全量 Vitest；先前的 126 个失败、7 个运行错误仍未关闭。
- 本项只验证普通创建入口，不验整组复制、删除、所有平台的完整表单、实际调度或按自定义模型价扣费。创建接口接受部分配置的契约用例，不等于这些配置已通过网关执行验收。

### 2026-11-21：编辑已有组时复制账号绑定（沿用 `0033`）

- [HTTP 契约测试](../tests/auth_http/group_copy.rs)在实现前 3 项均因非空复制返回 `501` 而失败，接入后均通过。覆盖多来源重叠、替换旧成员、不改来源、停用或归档、空字段与空来源的区别、复合平台、OAuth 限制、权限、自复制、缺失来源、跨平台和非法输入。注入删除之后的插入故障，按成员 ID 与完整分组详情验证原状。日志：`.cache/group-copy-contract-{red,green}.log`。
- 两条 Docker 脚本退出 0。用原生库和固定 PG 16（332 份迁移）的隔离恢复副本，在原 Vue 编辑器中执行相同操作：桌面 1280px 从两个来源选中去重后的 3 名成员，手机 390px 改选一个来源后剩 2 名。每次核对 PUT 的来源 ID、列表刷新和重开的空选择；分别查询三个组的成员 UUID，不以总数代替。原生卷另验写后重启、快照另目录恢复；旧库恢复副本写后重启核对成员，并与写后快照交叉比对。源 PG、暂存输入、历史用量、消费和钱包扣款未因该操作改变。日志：`.cache/group-copy-native-1.log`、`.cache/group-copy-legacy-1.log`。
- Rust 默认 **138/138**、全功能 **149/149**（非相加），格式、两套全目标 Clippy、`legacy-postgres` 二进制构建通过。未改 Vue 源码，未重跑全量 Vitest；上轮 126 个失败、7 个运行错误仍未关闭。此次不验创建分组、旧库原账号绑定回填或实际网关选路。

### 分组管理：逐模型定价编辑（沿用 `0033`）

- 先复现非空价格提交一律 `501`。接入后，`tests/auth_http/group_pricing.rs` 核对合法写入、精度、重读、普通用户的可见分组不暴露运营字段，以及非法请求不连带更新组名。模型冲突按平台隔离；尾部 `*`、大小写及 Claude 名称中的点号都纳入判断。token 区间允许首尾相接，按次、图片和视频的档位不按 token 范围互斥。
- 绑定阶段的错误和服务层错误不同。固定 `ChannelModelPricing.UnmarshalJSON` 先拒绝已废弃的单值推理倍率字段或不合法的倍率，而模型列表、区间、负价、空档位、非空分时配置才返回对应的业务 reason。原始红色证据为 `.cache/group-prices-red.log` 和 `.cache/group-prices-wire-red.log`。
- 原生 Docker 中在 1280px 从空价目新增 `fixture-model`，输入 `0.025`/百万 token；390px 改为 `0.00125`。核对完整 PUT、返回的 `2.5e-8` 和 `1.25e-9`、列表刷新、重开及另库恢复。回环付费 Messages 另验：配置非空价格时不访问模拟上游；清空后重复幂等请求只结算一次。本项不是自定义价格结算验收。
- 已定位原表单的一处兼容差异：利润比例 `0.1234` 回显为 `12.34%`，原步长 `0.1` 导致 Chromium `stepMismatch`，连单独改模型价也发不出 PUT。修复限于创建、编辑表单的最低利润及安全缓冲输入框步长 `0.01`，不舍入旧值、不改布局。第一轮旧库浏览器停在登录回归，未确认原因；第二轮走到分组表单，复现提交超时。原生同值夹具单独确认原控件不通过原生校验。日志：`.cache/group-prices-{pg,final-pg,step-red}.log`。
- 默认 Rust **135/135**、全功能 **146/146**（非相加）；格式、默认及全功能全目标 Clippy、PG 工具构建通过。前端价格卡、图片价、视频价与推理策略四个文件 **22/22** 通过。日志：`.cache/group-prices-final-{rust,rust-all,clippy,clippy-all,build}.log`、`.cache/group-prices-vue-focused.log`。
- 最终 `smoke-setup.py --browser` 和 `smoke-legacy-users.py <固定检出> --browser` 均退出 0。原生 `12.34% / 0.01%` 及 PG 恢复副本 `migration-catalog` 的利润参数在改模型价后保持不变；原 PG 单价在表单中显示 `0.0123`/百万 token，手机改价后重启读回 `0.00000000125`/token，推理倍率 `high: 1.125` 保留。`snapshot` 对照原快照的历史明细、消费事件和钱包扣款一致，源库、暂存输入摘要不变。桌面控件截图[前](evidence/group-prices/before-1280.png)／[后](evidence/group-prices/after-1280.png)，手机[前](evidence/group-prices/before-390.png)／[后](evidence/group-prices/after-390.png)，同宽图像摘要相同；功能差异见实际浏览器校验和 PUT。日志：`.cache/group-prices-ui-{native,pg}.log`。
- Vue 类型检查、生产构建通过。全量 Vitest 此次 **318 个文件中 56 个失败；2246 项中 2120 项通过、126 项失败，另有 7 个运行错误**。本次全跑中的利润控制 13 项及上述 22 项均通过；全量失败没有豁免，不能宣布整站验收。日志：`.cache/group-prices-ui-{typecheck,build,vitest}.log`。

### 分组管理：订阅额度编辑保存（沿用 `0033`）

- 未实现 `PUT /api/v1/admin/groups/:id` 时，匿名请求实收 405 而非 401。接入后分别验证匿名、普通用户、管理员会话；正额度、数值字符串、缺省、显式空值、负值、媒体零价和清价；别名冲突、非法类型、写入失败均不改其他字段。两个同时发出的不同字段更新均保留。写前、写后均读取实际分组，未改动的未知存储字段仍在。
- 原生 Docker 和 Chromium：使用真实订阅组，1280px 管理员在原弹窗输入 `12.34` 和新说明，390px 清空日额度并再次保存。两次都检查 PUT 含完整表单中的模型定价、固定账号配置，读取实际额度及单价哨兵；核对响应、刷新列表、重开输入框。容器重启和快照另库恢复后再次按 UUID 核对整条详情。
- 付费非流式 Messages 回环用例：启用尚不能执行的模型路由时没有访问模拟供应商；关闭后，同一幂等请求仍只结算一次。全表单提交的默认开关、空价和标准组额度不应单独阻断原已支持的文本路径。此处不证明自定义定价或调度已经生效。
- HTTP 另验：合并后的高峰窗口不可倒置、利润比例之和必须小于 1。失效固定账号不阻止只改说明，显式启用名单则逐个校验；有效成员不要求当前可调度，停用成员被拒。关闭时可保留原名单。冲突或未支持的复制绑定请求不提交其他字段。此处未浏览器验收所有平台策略。
- 固定 PG 16 源库（332 份迁移）：在 `migration-plan` 的快照恢复副本用原桌面和手机表单重复上述保存，重启后整条详情与已保存响应一致。两名归档用户原密码／MFA、钱包及审计对账通过，源库及暂存输入摘要不变。两条本地 Docker 脚本均退出 0。
- Rust 工作区默认 **132 项**、全功能 **142 项**通过（两套重叠）；格式、两套全目标 Clippy、`legacy-postgres` 二进制构建通过。本轮未改 Vue 源码，未重跑全量 Vitest；先前 125 个失败、7 个运行错误仍未关闭。日志：`.cache/group-update-native-final.log`、`.cache/group-update-pg.log`、`.cache/group-update-final-rust*.log`、`.cache/group-update-clippy*.log`。

### 分组编辑：引用账号的名称（沿用 `0033`）

- 未注册详情路由时复现匿名 404。接入 `GET /api/v1/admin/accounts/:id` 后，合成账号测试验证管理员能读取停用且不可调度的账号、匿名 401、普通用户 403、管理员降权后旧会话 401、非法 ID 400、删除或不存在的 UUID 为 `404 ACCOUNT_NOT_FOUND`。只有身份记录而缺少账号资料时为 503。响应沿用目录的脱敏字段、凭据存在标记和精确倍率，并返回已存的冷却期限；不透传账号原始凭据或未知扩展。
- `current_concurrency` 取本进程对该账号实际占用的计费请求或连接数，不按用户数、配置上限或未结算行估算。回环模拟上游阻塞非流式消息时实测为 1；已预订但尚未握手的 WebSocket 占 1，连接关闭后回到 0。非计费 `count_tokens` 校验资格但不占账号槽：在模拟上游收到请求后暂停返回，读取账号详情先复现错误值 1，再去除误计，实测为 0；原 RPM 限制仍生效，未扣费、未写用量。这不代表所有供应商的诊断、档位或配额扩展已接入。
- 原生 Docker：1280px、390px 下，在原分组编辑弹窗核对 Anthropic 模型路由；另库恢复副本中核对 OpenAI 固定账号。两处均对照真实详情 GET、有效名称及失效 `#UUID`，取消不发送写请求，读回原配置未变。修正非计费计数后重跑 `smoke-setup.py --browser`，含重启、快照恢复，全程退出 0。
- PostgreSQL 16 演练（非计费计数修正前）：应用固定上游 332 份迁移。候选库恢复后按原格式导入同名账号，新 UUID 能读到名称，但旧分组中的原 UUID 仍为 404；桌面、手机均保留原 UUID 标签。归档用户用原密码与各自 MFA 恢复、拒绝验证码重放，重启后身份／钱包／审计对账、源数据及暂存输入摘要不变，`smoke-legacy-users.py --browser` 全程退出 0。计数修正不涉及迁移或 DDL。
- 最终 Rust 默认 **130 项**、全功能 **140 项**通过（两套重叠），格式、两套全目标 Clippy 及 PG 迁移 CLI 构建通过。没有修改 Vue 源码，未重跑全量 Vitest；已有 125 个失败及 7 个运行错误仍待处理。本地证据：`.cache/account-detail-{native-final,pg}.log`、`.cache/count-tokens-load-{red,rust,rust-all,clippy,clippy-all,build}.log`。

### 分组管理：创建／编辑表单的模型候选（沿用 `0033`）

- 两条 HTTP 契约先在候选未实现时复现管理员请求 404。接入后覆盖创建与编辑两种 GET、匿名和普通用户拒绝、管理员降权、错误 UUID、软删除及停用组、平台覆盖、空平台回退与复合目录去重。四份目录按位置逐个对照固定上游 Git 对象，Anthropic 15 项、OpenAI 22 项、Grok 16 项、OpenCode 28 项；TypeSafe 独立为 `jev-latest`。
- 使用原账号 JSON 接口导入 12 个合成账号，核对绑定、平台、软删、状态、可调度、三种冷却、自动暂停到期与不自动暂停。只返回有效映射的名称，不返回映射目标或凭据，不重复加入默认项或跨账号重名项。候选查询不读取已保存勾选；损坏的合格账号密文返回脱敏 503，创建仍可读取默认目录。
- 原生隔离 Docker：在原 Vue 的 1280px、390px 创建弹窗切换 TypeSafe，核对实际请求与唯一勾选项；打开停用组编辑，看到了通过旧格式导入、绑定到该组的合成账号别名，未返回映射目标。两个弹窗均操作勾选后取消，没有发出分组写请求，详情读回未改变。`smoke-setup.py --browser` 含重启及备份恢复全程退出 0。
- 固定 PostgreSQL 16 快照迁移后，在另库恢复实例重复两种宽度与两种弹窗检查。`migration-catalog` 组的旧配置保留 `fixture-model`：候选 GET 不返回这项，但编辑列表把它排在前面并保持勾选；其余候选未被自动选中。取消后详情与操作前一致。`smoke-legacy-users.py --browser` 全程退出 0：两名归档用户的原密码及 MFA、重启后的身份／钱包／恢复审计对账、输入摘要不变均通过。
- Rust 默认 **129 项**、全功能 **139 项**通过（两套重叠）。格式、默认及全功能全目标 Clippy、含 `legacy-postgres` 的二进制构建通过。未更改 Vue，未重跑全量 Vitest；此前 125 个失败及 7 个运行错误仍未关闭。该轮日志：本地 `.cache/group-candidates-{native-mapping,pg,rust,rust-all}.log`。

### 分组管理：详情与基本表单回显（沿用 `0033`）

- 上一阶段验证管理员详情与分页列表对同一 UUID 的响应字段一致，含停用组及可选账号计数。验证匿名 401、普通用户 403、坏 ID 400、软删或缺失 404，以及管理配置缺失和附属计数不可用的不同处理。原生及固定 PG 快照恢复实例均在 1280px、390px 打开编辑再取消：原表单从列表行取名称、描述、倍率和平台，不会为了打开弹窗另取详情。此项不含保存。
- 该轮 Rust 默认 127 项、全功能 137 项通过，两套重叠；格式和两套全目标 Clippy 通过。证据为本地 `.cache/group-detail-{native,pg,rust,rust-all}.log`。全站前端基线见下方排序记录，不是全绿。

### 分组管理：拖动排序（沿用 `0033`）

- 首次契约测试复现路由未注册：匿名 PUT 实收 404。实现后验证匿名 401、普通用户 403、降权后的旧会话 401、空更新数组 400、重复 ID 采用最后一次、负值和零均保留；未删除的停用组可由 API 更新，软删除或缺失 UUID 返回 `404 GROUP_NOT_FOUND`。检查旧 `INT` 范围、管理员会话权限与数据库写入失败时的原子性；非排序字段和未提交的组不变。两套离线只读演练均不注册此写入口。
- 在原生 Docker 实例拖动排序，发现表格刷新正确但立即重开弹窗仍是旧顺序（列表有 60 秒缓存）。原页面交互和布局未修改；仅在 PUT 成功后清理活跃组及含停用组的两份缓存。1280px 鼠标、390px 触摸事件分别拖动、保存、核对实际 `updates`、刷新列表并重开。关闭并重启容器、另库恢复后，按 UUID 核对排序值仍为 `0、10、20`，未在弹窗出现的停用组仍为 `93`。`smoke-setup.py --browser` 退出 0。
- 桌面弹窗：[修复前](evidence/group-sort/before-1280.png)、[修复后](evidence/group-sort/after-1280.png)；手机弹窗：[修复前](evidence/group-sort/before-390.png)、[修复后](evidence/group-sort/after-390.png)。图片仅含合成分组。
- 固定 PG 候选库演练的前两次运行均以非零退出：第一次在旧登录浏览器检查超过 80 秒，未到排序；第二次已对照 PG 原排序，并在恢复副本通过两种宽度的排序及保存回读，随后在首名归档用户完成 MFA 后的资料检查失败。第二次没有执行接下来的重启和输入摘要对账。原错误只记录 `profile (Error)`，不能据此确定根因。
- 拆开资料检查后，第三次定位到新测试监听器漏掉携带 `timezone` 的 GET；不涉及服务端登录失败。现在等首页请求结束，以重载后新文档发起的同源 GET 路径识别 `/api/v1/auth/me`，仍校验 200、原 UUID 和普通用户角色；超时上限不变。第四次从 332 份固定 PG 迁移开始，`smoke-legacy-users.py --browser` 全程退出 0：桌面及手机排序、新顺序回读、两名归档用户分别用原密码和原 MFA 登录并拒绝重放均通过。再重启恢复副本，按 UUID 核对已保存的全部排序值、两人的钱包与身份、两条恢复审计；源表和 SQLite 暂存输入摘要不变。
- Rust 默认 **126 项**、全功能 **136 项**全部通过（两套重叠）；格式、默认及全功能全目标 Clippy、迁移 CLI 构建通过。Vue 类型检查、生产打包通过。排序缓存专项先红后绿；全量 Vitest **未通过**：318 个文件中 56 个失败，2246 个测试中 2121 通过、125 个失败，另有 7 个运行错误；未逐项归因，也未豁免。

### 用户管理 → 更多 → 分组（沿用 `0033`）

- 新契约先复现 PUT 返回 405。接入后测试匿名 401、普通用户 403、归档用户 404；缺省或 `null` 保持原授权，`[]` 清空。重复 UUID 只持久化一份。旧 `group_rates` 字段被拒绝；混入尚不支持的资料编辑、邮箱异主冲突或响应组装失败，均不会留下部分授权。
- 用普通用户同一把已绑定的个人 Key 调用只读 `/v1/usage`：有授权时 200，撤销后为 `403 GROUP_NOT_ALLOWED`，重新授权后 200。没有重新绑定 Key，也没有调用收费模型。
- 原生临时库复现了手机宽度下的测试超时：目标卡在列表下方时，自动滚动会触发原页面的滚动关菜单行为。测试先滚到“更多”按钮并等待可点击，再点“分组”；不强制点击，不用接口代替 UI 保存。`node scripts/check-setup-ui.cjs --user-grants` 在 1280px 和 390px 均通过：核对原始勾选和公开组默认倍率、撤销、重新授权、重开弹窗，另以普通用户会话查实际可见组。
- `smoke-legacy-users.py <固定上游检出> --browser` 全程退出 0：从应用了 332 项上游迁移的合成 PostgreSQL 16 构建 SQLite 候选库，重启、备份后另库恢复。在该副本用原 Vue 的 1280px、390px 视口分别完成同一流程，核对页面 PUT 只提交完整的 `allowed_groups`、目录重新加载及专属倍率不变。随后两名归档用户分别以原密码和不同的原验证器登录，重放被拒，重启后身份、钱包与审计对账通过；源和暂存输入摘要未变。
- Rust 默认 125 项、全功能 135 项通过（两套重叠）；格式、两套全目标 Clippy、迁移 CLI 构建通过。原生 Docker 的 `smoke-setup.py --browser` 通过。未更改 Vue，未重跑全量 Vitest；此前已记录的失败仍开放。

### 管理员分组目录与用户页筛选（`0033`）

- HTTP 契约核对管理员分页及全量列表，匿名 401、普通用户 403。默认只读活跃组；`include_inactive=true` 包含停用组，不含软删组。分页按账号数排序时，合成组的总数、可用数、暂时不可调度数分别为 2、1、1。核对原生默认组响应的顶层字段集合：零计数省略，未配置的模型定价为 `null`，列表不展开账号绑定明细。缺失管理配置返回 503；从 `0032` 升级不伪造旧候选库配置。
- 固定 PG 16 合成快照构建及恢复演练通过。原 Vue 在宽度 1280 和 390 下分别操作授权组与 Key 绑定组筛选，按实际请求的组名／UUID 和返回用户 UUID 断言；停用组只在第二个候选框可见。普通用户可见组不含管理员定价和路由。原生 Docker 安装、备份恢复、MFA、账号及代理 JSON 回归通过。未修改 Vue、未重跑前端全量 Vitest。
- 后续核查发现离线演练误挂管理目录，匿名请求返回 401 而不是未注册路由的 404。分离路由后，`rehearse-access` 和 `rehearse-keys` 的进程内 HTTP 回归通过：两个管理目录均为 404，个人分组入口仍需身份。此次隔离修正后 Rust 默认 123 项、全功能 133 项全部通过（两套重叠）；格式检查、两套全目标 Clippy 和 PG 迁移 CLI 构建通过。前一项浏览器演练在此修正前运行。
- 本轮不证明授权分组弹窗已能保存，不覆盖分组增删改、受限管理 Key 的分组或字段权限，也不证明列出的定价或 RPM 已在网关生效。

### 当前和归档目录的专属分组倍率（沿用 `0032`）

- 契约测试先复现两处差异：列表缺少 `group_rates`；缺倍率来源的旧库实收 200 而非 503。实现后验证按页和用户 ID 批量读取、`include_subscriptions=false` 不影响倍率、同邮箱不同用户、停用用户、已归档组、零与四位小数、无配置或只有 RPM 时不返回字段。归档恢复响应不带倍率，恢复后的当前列表仍有该用户原值。缺失、不同源或混入原生库的来源记录均明确报错。
- 启用全部 features 的 Rust 测试 130 项通过，默认 121 项通过（两套有重叠）；格式检查、两套全目标 Clippy、迁移 CLI 构建通过。`smoke-setup.py --browser` 的原生 Docker 安装、归档恢复、账号与代理导入、备份及 MFA 回归通过。未更改 Vue；没有重跑全量 Vitest，其已知失败仍开放。
- 在 PG 16 合成数据的独立恢复实例，用桌面 1280px、手机 390px 打开原用户页及归档弹窗，按 UUID 核对两份**页面发出的列表请求的响应**。当前管理员的倍率为 `0`，同邮箱归档用户为 `1.2345`，普通用户为 `0.1234`，该用户另一分组只有 RPM，未返回倍率。两次均核对无覆盖的其他用户不带此字段。此项不是页面新增或显示专属倍率列，也不证明计费或 RPM 执行了该配置。

### 管理员按 UUID 读取用户详情（`0032`）

- 新测试首先收到 404 而不是预期的匿名 401。实现后验证：普通用户 403、非法 ID 400、不存在或默认隐藏的归档 ID 404；管理员降权后的会话不能继续读取。仅第一项 `include_deleted` 查询值严格等于 `true` 才包含归档。以同邮箱的不同 UUID 核对各自角色和钱包，损坏的可见资料返回 503，不伪装为“没有用户”。
- 默认读可返回专属倍率（包括零）；含归档的读不加载此字段或最近使用时间，不附加列表并发数、订阅、Key 或验证器资料。`0031` 升级测试验证新表为空且不会给旧候选库补来源标记。
- Rust 默认 119 项、全功能 128 项均通过（两套有重叠）；`cargo fmt`、默认及全功能全目标 Clippy、含迁移 CLI 的构建通过。隔离原生 Docker 安装、账号／代理导入、快照、会话及 MFA 回归退出 0。未修改 Vue 或重跑全量 Vitest，已有前端测试失败仍开放。
- `smoke-legacy-users.py <固定上游检出> --browser` 整体退出 0。三条专属配置逐行对账：倍率 `0.1234`、倍率 `0`、仅 RPM `0`；默认详情不把 RPM 行当倍率。源倍率改为 `numeric(11,4)` 时预检拒绝。重启与独立恢复后，最近使用时间与 PG `max(created_at)` 一致；桌面 1280px、手机 390px 各打开同邮箱的当前与归档用户的用量链接，核对筛选框回显邮箱、请求 UUID 和归档标记。原输入摘要不变，演练容器与卷已清理。

### 旧库归档用户恢复后用原凭据登录（`0031`，扩展演练）

- `smoke-legacy-users.py <固定版源码目录> --browser` 完整退出 0。候选阶段有 6 名合成 PG 用户：3 名当前、3 名归档。桌面 1280px、手机 390px 各从原管理弹窗成功恢复一名无冲突用户；每次两个列表按 UUID 一增一减。第 3 名归档用户与当前管理员共用邮箱，两端均返回 `409 EMAIL_EXISTS`，未合并记录。
- 每名被恢复用户在操作前持原密码登录均为 401。恢复后，独立的普通用户浏览器从原表单输入原密码只收到二次验证挑战；错误验证码返回 400，输入框清空，用原验证器正确码登录并刷新后读到本人 UUID。将用过的码提交给新挑战仍为 400；普通会话访问管理目录为 403，管理员重复恢复同一用户为 409。
- 五项钱包金额逐项核对。再次重启恢复实例后，两名用户的会话和赠送余额可读；从新快照逐人核对原邮箱身份 ID、未验证状态、来源、已用 TOTP 时间步及唯一恢复审计的管理员归属。演练结束时源 PG 和暂存 SQLite 摘要与建候选库前一致。
- 本次只改测试夹具、浏览器脚本和文档，未更改 Vue、Rust 服务或数据库结构。Node/Python 语法及 Go 夹具格式检查通过；未重跑 Rust 全套或前端全量 Vitest，历史失败仍开放。

### 原弹窗恢复归档用户（`0031`）

- `tests/auth_http/user_directory.rs` 新契约先失败（匿名实收 404，期望 401），实现后验证管理员权限、非法和不存在的 ID、当前邮箱占用、另一用户的邮箱身份占用、并发一次成功一次 409。停用状态与八位小数余额不变，成功只记一次审计。构造响应时发现损坏资料也会回滚；已删除的 Key、旧访问令牌和刷新令牌都不会复活。同所有者的未验证身份不被改写；四类第三方占位邮箱不会新建邮箱登录身份。
- `smoke-setup.py --browser` 在隔离 Docker 的原 Vue 桌面（1280px）和手机（390px）各恢复一名停用用户，核对两个列表随成功响应刷新。`smoke-legacy-users.py <固定版源码目录> --browser` 从 332 项上游迁移构建 PG 16，迁入并核对一条未验证邮箱身份；身份未暂存时拒绝构建。重启及恢复后复用邮箱的写请求返回 `409 EMAIL_EXISTS`；两种屏宽都实点按钮并核对归档行仍在，源和暂存输入摘要不变。
- 默认 Rust 测试 **117** 项，全功能 **126** 项，均通过（两套有重叠）；格式、默认及全功能全目标 Clippy、含迁移 CLI 的构建通过。两套 Docker 演练均退出 0，未改 Vue 或使用生产数据。前端全量 Vitest 本轮未重跑，既有失败仍开放。

### 管理员用户目录（`0030`）

- **契约先红后绿：** 新测试先复现当前列表匿名 404。注册两个 GET 后，匿名均 401、普通用户均 403，管理员能区分同邮箱的不同 ID、停用用户和归档用户；降级后旧会话不能再读。验证分页总数、空态 `pages=1`、归档响应省略订阅和实时并发、分桶钱包精度、100 个汉字的搜索截断，以及档案缺失时报 503。
- **排序：** 两笔 12 位整数余额仅差 `0.00000001`，分页首项和时区偏移不同、只差 1 微秒的创建时间排序均通过。真实回环请求被挂起时，按并发倒序取一行，首项为请求所属用户、实时并发为 1，而非配置上限。
- **原生 Docker 与工程检查：** 新安装的管理员只看到自己，归档列表为空。原账号／代理 JSON 导入、备份、异目录恢复和 2FA 回归通过。Rust 默认 **114** 项、全功能 **123** 项通过（有重叠）；格式、默认及全功能全目标 Clippy（`-D warnings`）、迁移工具构建通过。未改 Vue，未重跑全量 Vitest；历史失败仍开放。
- **两套原页面：** `smoke-setup.py --browser` 在桌面和手机验证新安装的空归档弹窗；`smoke-legacy-users.py <固定版源码目录> --browser` 在恢复后的候选库验证同一弹窗能看到归档用户，当前目录仍显示另一位同邮箱的用户。候选库 API 在重启和独立恢复后均返回 3 位当前用户（含 1 位停用），按复用邮箱检索得到 1 位归档用户。管理用量明细仍是全站 6 条、普通用户 5 条、管理员 1 条；这三项是用量记录数，不是用户数。
- **失败与复验：** 首次旧库演练在恢复暂存库时失败。测试夹具用未启用外键的 SQLite 连接删除临时用户，留下孤立的目录资料；修正夹具的删除事务并检查 `foreign_key_check` 后，原演练退出码为 0。没有放宽正式恢复程序的校验。
- **尚未验收：** 受限管理 Key 的字段白名单、历史专属分组倍率、Unicode 全字母大小写折叠、按用量排序、自定义属性、表格二级统计、用户详情及恢复写操作。模糊匹配个人 Key 只在内存里解封；大数据量上的查询成本未测。目录不代表完整的用户管理页已通过。

### WS 同连接续接和错误请求（沿用 `0029`）

`python3 scripts/smoke-realtime.py --turns` 在修改前的 Rust 后端先失败：客户端期望得到续接响应 `resp_follow`，实收响应号缺失。修改后，同一 Docker 演练通过。以下是此次 `--turns` 的独立账本，与下节 `--paid` 的 8 笔不是同一批数据。

| 验收对象 | 实际结果 |
|---|---|
| 续接和撤权 | 同一物理连接可引用最近一次已结算的完成响应；换连接引用返回 400。管理员撤销无组调度权限后，在原连接再请求返回 403。均未增加上游调用。 |
| 7 次实际派发 | 3 次完成、1 次带有效计量的 `response.failed` 已结算；顶层 429、缺少计量的失败、缓存数超过总输入的失败共 3 笔保持 `sending`。拒绝重复请求（409），不再次上送。重启后离线核对：4 笔消费合计 `0.00007300`，钱包为 `0.99992700`，Key 累计和 5 小时窗口各为 `0.00007300`。 |
| 本人错误详情 | 关闭展示时 403；启用后本人按 `category=upstream` 查到 4 条，其他用户列表为空、读该详情为 404。在原 `/usage` 的 1280 和 390 像素视口均打开 429 详情，正文只有 `{"error":{"type":"rate_limit_error"}}`。响应及持久化错误记录均未出现合成的私密标记。 |

格式、默认及全功能全目标 Clippy（`-D warnings`）、带 `legacy-postgres` 的二进制构建通过。默认 Rust 测试 **111** 项、全功能 **120** 项通过（重叠，不相加）。复跑 `smoke-realtime.py --paid`、零费预热、`smoke-messages.py --browser`、`smoke-setup.py`、固定 PG16 的 `smoke-legacy-users.py --browser` 均通过。PG 候选库的原 ID、登录、Key 归属、用量和恢复结果见[迁移记录](migration-report.md)。本轮未改 Vue、未重跑全量 Vitest，既有失败仍开放。

**尚未验收：** 跨会话或进程续接、供应商账单核销、真实上游互操作。顶层 `error` 会关闭连接，不能据此断定零费用，不会自动重试；诊断仅覆盖已选定上游的收费回合，不代表已记录所有握手或协议错误。

### Responses WS v2 纯文本（`0029`）

`python3 scripts/smoke-realtime.py --paid` 只打开 WS 文本收费，关闭预热。真实 Rust 容器连接回环模拟服务，使用从原格式 JSON 导入的合成直连账号。最终 8 次生成实际到达夹具（重复提交不算），结果如下：

| 情形 | 断言 |
|---|---|
| 同号并发及结束后重试 | 两个并发客户端只有一个上送，另一客户端得 409；完成后同号仍为 409。相反，不带显式号、相同文本的两次顺序调用均被确认并分别计费。 |
| 客户端断开 | 用户收到文本增量后断开，服务继续接收有效终止计量。100 个输入含 20 个缓存，输出 10 个；分别按 80/20/10 计价，共 `0.00005000` 点，只扣一笔。 |
| 显式取消 | 两个相同的取消帧只向上游转发一次。带可靠计量的取消按 10 个普通输入和 10 个缓存读取计 `0.00000500` 点；另一请求收到无用量的取消终止，返回 502、保留待核对，未写消费事件。 |
| 已计量但记账失败 | 通过临时 SQLite 触发器使指定消费写入失败；客户端收到 500。终止计量已持久化，钱包事务回滚。解除故障并重启后在本地补账，不重发上游。 |
| 上游未报计量即强制停机 | 另一请求仅有文本增量时 `SIGKILL` 网关，保持 `sending`。两次重启后合计 6 笔已结算、2 笔结果未确认、6 笔消费事件及钱包扣款；钱包由 `1.00000000` 到 `0.99974500`，Key 累计及 5 小时窗口均为 `0.00025500`。 |

浏览器在 1280 与 390 像素视口登录原 `/usage`，验证 WS 类型与模型标记、列表 API 共六笔，并检查不同金额的行数；未改 Vue。Rust 契约另验本人及管理员的筛选、费用分项、错误计数/非零未知收费维度、响应号不一致，及 `0028` 同步历史升级后保留原金额。初次故障演练在容器运行时从 macOS 直接读挂载的 WAL 得到空表；改为确认客户端完整结束、停容器后离线读账，再对比重启结果。取消演练先复现超时，修正后通过。

`cargo fmt --all -- --check`、默认与全功能全目标 Clippy（`-D warnings`）、带 `legacy-postgres` 的二进制构建通过；默认 Rust 测试 **109** 项、全功能 **118** 项通过（两组重叠，不相加）。另复跑独立 Docker 安装与备份恢复、账号/代理 JSON 导入、`smoke-messages.py --browser` 及无收费的 `smoke-realtime.py`，原预热首页仍为 `0/1 → 1/1 → 0/1`，四次预热零扣费。前端全量 Vitest 此次未重跑，既有失败仍未解决。

本轮不覆盖真实供应商互操作、首 token 延迟、失败账单的外部对账、跨会话续接、订阅或其他模型。没有用模拟通过替代生产切换测试。

### 管理首页实时连接数（`0028`，预热链路）

- **权限与边界：** 新契约测试先复现匿名 404，接入后匿名 401、普通用户 403、管理员 200，降级后的旧 JWT 401。无调度授权时，持有效个人 Key 仍不能握手；允许调度后，无 Upgrade 返回 426，外站 Origin 被拒。三个 WS 路径使用同一入口。缺 `generate:false`、携带非空输入或工具等生成请求不允许出站；错误事件不透传供应商原文。
- **连接生命周期：** 隔离 Rust 测试挂起真实回环握手，此时读数 `0/1` 且第二个请求不能再拨号。放行握手才变为 `1/1`，同会话第二次预热复用同一条物理连接。通过用户 API 删除 Key 后下一帧被拒，读数回到 `0/1`。初版测试直接改 `deleted_at` 违反 Key 墓碑约束，已改为调用实际删除接口。无账单或钱包变化。
- **原页面：** `scripts/smoke-realtime.py` 在随机回环端口启动真实 Docker 服务；供应商夹具只监听同一容器网络命名空间的回环地址。1280 和 390 像素视口分别登录，原页面定时器在上游握手、关闭后各刷新一次，均实测 `0/1 → 1/1 → 0/1`。两条独立连接共四次预热，钱包保持 `1.00000000`，扣款、消费事件及消息表均为 0 行。首次浏览器测试因 GET 自动附加 `timezone` 而超时；改为按路径监听后通过，未改 Vue。
- **工程检查：** 格式、默认及全功能全目标 Clippy（`-D warnings`）、带旧库迁移功能的二进制构建通过。默认 Rust 测试 **105** 项，全功能 **114** 项，均通过（两组含重叠）。隔离 Docker 安装、账号/代理导入、备份恢复和原生消息中断重启对账回归通过。前端全量 Vitest 本轮未重跑，历史失败仍需处理。
- **尚未验收：** 真实供应商互操作和负载、TLS 生产环境、Responses 文本生成及计费、跨会话复用与续接、代理及 OAuth 路径。此项可验收首页读数，不可据此认证完整网关或生产切流。
- **迁移回归：** `smoke-legacy-users.py … --browser` 在固定 332 份迁移的 PG16 合成源上通过，覆盖旧登录、验证器、Key 归属、候选库重启、恢复后原页面以及源数据未改写。长期验收实例与本次计数实验使用不同的卷；前者没有导入合成账号。

### 管理首页账号周配额（`0028`）

- **契约先行：** 新测试先复现匿名访问 404；接入两个 GET 后验证匿名 401、普通用户 403、管理会话可查看摘要与分页。未匹配组返回空页，越界保留真实总数，非法分页恢复默认范围。关闭所有组时显示空态；启用空组保留卡片。组平台与账号平台不同时仍按组汇总，同平台多组绑定不重复。
- **点数与状态：** 两个账号按不同窗口、包含起止微秒边界，排除各自窗口外的账单。四个合成账号已知/未知各两个，账号成本共 6 点，估算总额 16 点，已用率 37.5%，可用 6 点、限流剩余 4 点。无正成本和零使用率的账号不产生虚假容量。归档样例的账号成本 `0.1234567891 × 2 = 0.2469135782`，没有拿 `total_cost=1` 或 `actual_cost=0` 替代；来源清单失配时返回 503。
- **升级与数据隔离：** 读回原密钥重建的投影与导入时一致。破坏夹具密文后，已投影的首页仍可读；不可恢复的未投影记录不会阻塞整个安装，但需要该账号的查询返回 503。检查响应和投影不含合成敏感标记。`0027` 升级样例的不可解密旧密文仍原样保留，不虚构采样或开启调度。
- **旧站 Docker 演练：** PostgreSQL 16 合成源应用固定版本 332 份迁移；迁移候选和异目录恢复后按角色核对仍为 6/5/1 笔，来源及暂存输入未改变。恢复库的原 Vue 桌面和手机首页均实际点刷新，活跃组保留，未导入上游账号的组计数仍为零。旧登录、双因素、个人 Key 归属、余额、回滚和恢复复验均通过。
- **原生 Docker 与 UI：** 仅回环模拟供应商。第一笔成功消息返回七日利用率 0.25 和毫秒重置时间，故障重启恢复的第二笔不在第一次采样的窗口内。两笔实付合计 0.0008 点，配额窗口内账号成本仅 0.0004 点，估算总额 0.0016 点。停止网关夹具并绑定真实组后，在桌面/手机浏览器验证原页面显示观察时间、点击刷新维持同一汇总；另验分组明细，原生页面没有点击组行操作。
- **质量检查：** `cargo fmt --all -- --check`、默认及全功能全目标 Clippy、带迁移功能的二进制构建均通过。默认 Rust 测试 **102** 项、全功能 **111** 项均通过（含重叠）；隔离 Docker 的安装/恢复、`count_tokens`、`messages --browser` 通过。本轮无 Vue 源码改动，没有重跑全量 Vitest；此前的 122 项失败、7 项运行错误仍待处理。未在真实凭据或生产规模数据库上测试，不据此认证整站。

### 管理首页统计卡与网关冷却（`0027`）

- **HTTP 契约：** 先用新测试复现独立 `stats` 返回 404。实现后匿名 401、普通用户 403、无已认证用量来源 503。独立统计忽略请求中的范围；快照按角色算消费，与图表日期及模型无关。覆盖实体总数、有效 Key、启用且可调度的账号、过期与未过期的限流及过载、活跃用户去重和账号成本仅出现在快照。6 笔合成普通用量中 5 笔在当前窗口，分别 66/55 token；1 笔没有耗时，整体平均仍为 10ms；RPM/TPM 为 1/11。
- **隔离 Docker：** 原生收费演练只访问回环模拟上游，两笔结算与一笔未确认的请求在中断及两次重启后仍可核对；已拒绝的 429 没有扣款。独立 `count_tokens` 演练实测无重置头的 429 不再转发、冷却到期后可用，529 阻止再选同一账号、状态跨重启；这些请求不改变钱包及用量。新库安装、`0026` 升级保留停用状态及空冷却字段、账号/代理导入、快照恢复均通过。
- **原生首页：** 1280 与 390 像素两种宽度实际加载快照，切换 token 与实付，打开普通用户消费榜看到空态（该样本仅管理员有已结算请求）。未修改 Vue。
- **旧库首页：** `smoke-legacy-users.py … --browser` 使用 332 份固定迁移的 PostgreSQL 16 合成源，按角色分别对账笔数、实付、非图像 token、标准与账号成本，候选库重启与异目录恢复后均一致；全部/普通/管理员分别 6/5/1 笔，实付 105/104/1。恢复后的原 Vue 在两种宽度均切换指标、点击消费榜首行，实际跳到 `/admin/usage/users` 并保留原 UUID 与起止日期。源及暂存库摘要不变。
- **质量检查：** 默认 Rust 测试 **98** 项，全功能 **107** 项，全部通过；两组包含重叠。格式、两组全目标 Clippy、带旧库迁移功能的构建通过。没有重跑 Vue 全量 Vitest，上次 122 项失败及 7 项运行错误仍未关闭。此阶段未验收周配额、实时连接数、大库性能、预聚合及生产切换。

### 管理首页用户趋势与消费排行（`0026`，数据接口）

- **契约与时间：** 改动前新契约测得 404。接入后，匿名 401、普通用户 403、管理员降级时旧会话 401、无可信来源 503。按参与人的完整期间合计排名；测试实付相同但 token 和 ID 不同、榜外仍计总额、空库、请求时区与站点不同时的日期边界。纽约春季跳时仍输出空的 02:00；秋季回拨的两个 01:00 合为一个桶，逐桶逐用户核对。
- **分页上限与快照：** 55 人夹具中，`limit=51` 对消费榜返回 50 人，对独立趋势返回 51 人；快照的 `users_trend_limit=51` 回到 12。快照趋势固定按 token，忽略同一快照的明细筛选；空列表在快照省略，在独立接口返回 `[]`。管理员专用路径只有原版注册的快照，没有额外添加趋势或消费榜的别名。
- **原生 Docker：** 两笔已结算记录共 240 token、实付 0.0008；全部/普通/管理员三个范围分别为 2/0/2 笔，未确认请求未混入。原桌面与移动端首页实际请求了两个接口。含 `stats` 的初始快照仍返回 `503 DASHBOARD_SECTION_UNAVAILABLE`；Vue 因此未显示图表，本轮不宣称已点击首页榜单或已完成首页。未改 Vue，未重跑前端全量 Vitest。
- **旧库及恢复：** 在固定 PostgreSQL 16 合成源分别查询消费总额、Top 1 用户及逐日的请求、token、标准成本、实付，与重启和异目录恢复后的 SQLite 响应对照。全部/普通/管理员分别 6/5/1 笔，实付 105/104/1；全体榜首实付 104，返回的总额仍为 105。免费缓存样本的四类文本及缓存 token 合计 20，加 11 个图像输入、13 个图像输出，趋势为 44。恢复后的桌面 1280 和手机 390 像素原首页均实际发出两项查询。源库与暂存库摘要未改变。
- **质量检查：** Rust 格式、默认和全功能的全目标 Clippy（`-D warnings`）、迁移工具构建通过；默认 **95** 项、全功能 **104** 项测试通过，两组包含重叠。`smoke-setup.py` 的账号/代理导入、重启和恢复也通过。上次前端全量 Vitest 的 122 项失败及 7 项运行错误仍待处理。未验收查询缓存、ETag/304、满负载性能或生产迁移。

### 管理用量页按用户展开与排行（仍为 `0026`）

- **旧库与恢复：** `smoke-legacy-users.py … --browser` 使用应用 332 份固定版迁移的 PostgreSQL 16 合成库。候选库重启和异目录恢复后，按用户拆分汇总的全部/普通/管理员仍为 6/5/1 笔，实付 105/104/1。单笔免费请求按三种模型来源 × 三种端点来源组合及原始 UUID 筛选：10 个缓存 token、共 20 个 token、标准成本 `0.0000000001`、实付 0、账号成本 `0.1234567891 × 0.4321`。切换至不匹配的流式标志、响应模型或角色则为空。真实桌面和手机在恢复实例上点击原版分组行核对邮箱和 token。源库及暂存库摘要不变。

- **HTTP 与权限：** 在旧实现上先复现 `user-breakdown` 404；接入后，匿名 401、普通用户 403、管理员降级后的旧会话 401、无可信历史 503。纽约夏令时边界内的两名用户按 ID 独立累计；核对请求/上游/映射三种模型、入站/上游/完整端点、请求类型与流式叠加、默认角色、非法参数及空集合。缺请求别名时，仅查询需该别名且其他条件仍可能匹配的范围才报历史不完整。
- **排行：** 输入、输出、总 token、请求量、标准成本及实付的排序使用具有不同次序的合成消费核对。205 名用户夹具中分别验证前 1、前 200 以及越界、零、非法和缺省上限均回到 50，逐行比对所选用户；这是正确性测试，不是生产性能基准。
- **原 Vue 与账务隔离：** `smoke-messages.py --browser` 在桌面 1280 和手机 390 像素验证三个用量页。展开模型映射及入站端点，表内邮箱、笔数与实际响应相符；切换排行列，点击榜单用户，原明细按所选 ID 查询。有两笔消费的两页及无消费的普通用户页均验证。浏览器访问前后五张账务与用量表逐行一致。
- **质量与环境：** Rust 格式、默认及全功能全目标 Clippy（`-D warnings`）、离线迁移工具构建通过；Rust 默认 **93** 项、全功能 **102** 项通过（含重叠）。`smoke-setup.py` 的安装、账号/代理数据、重启与恢复通过。独立 `easyapi-acceptance` 仅绑定 `127.0.0.1:55239`，更新后健康、安装页正常，仍要求安装、收费关闭、匿名访问下钻为 401。未改 Vue，未重跑全量 Vitest；既有的 122 个失败和 7 个运行时错误没有计作通过。未验证管理首页消费排行、受限管理 Key 或生产数据量。

### 管理用量页图表（数据结构保持 `0026`）

| 检查 | 本轮证据 |
|---|---|
| 旧源迁移对账 | `smoke-legacy-users.py … --browser` 对固定版 332 份迁移构建的 PostgreSQL 16 合成库执行预检、构建、重启及异目录恢复。全部/普通用户/管理员记录数 **6/5/1**，实付 **105/104/1**；快照三维与各自独立接口逐行相同，token 和成本之和与管理汇总一致。免费样本的实付为 0、token 为 20，账号成本按 `0.1234567891 × 0.4321` 独立核对；请求模型、实际发送模型、响应模型故意取不同值，分布没有串用。源库与暂存库摘要不变。 |
| Rust HTTP 契约 | 先在旧实现复现图表端点 404，再覆盖 8 个原路径的匿名、普通用户及历史不完整状态；核对默认普通用户范围、管理员专用路径、合法/无效参数、空集合与省略字段。纽约短日按显式结束日午夜加 24 小时取样，上海站点落入 `03-08 13:00`、`03-08 14:00`、`03-09 12:00` 三桶；日桶为 2 和 1。旧原生记录缺请求模型时，请求/映射分布明确报错，已知的上游、趋势和分组仍可取得。 |
| 原 Vue 与本地 Docker | `smoke-messages.py --browser` 在 1280 和 390 像素分别打开三个用量页，全部/普通/管理员为 2/0/2 笔。切换请求模型、上游模型和映射，表格标签与真实 HTTP 响应一致；按趋势、模型、组核对笔数、token 和实付，另核对模型及组的账号成本。读取前后五张账务/用量表逐行不变。 |
| 工程与安装 | Rust 格式、默认和全功能全目标 Clippy（警告视为错误）通过；`cargo test --workspace` 默认 **91** 项、全功能 **100** 项通过，含重叠项。离线迁移工具构建、隔离 Docker 安装及备份恢复回归通过。本轮未改 Vue、未重跑 Vitest；此前 122 个失败和 7 个运行时错误仍未关闭。 |
| 范围边界 | 用量页请求的趋势、模型、分组快照已验收。若同时请求管理首页的全站 `stats` 或 `users_trend`，返回 `503 DASHBOARD_SECTION_UNAVAILABLE`，不能视作空数据。统计实时读取，未实现缓存命中、ETag/304；未验证大库性能、完整首页或按用户下钻。 |

本机 `easyapi-acceptance` 仍只监听 `127.0.0.1:55239`，未初始化且收费关闭。图表版部署后复核 `/health`、安装状态与 HTML，8 个图表接口未登录均返回 401。同版本更新前保留的镜像和一致快照见[迁移记录](migration-report.md)。

账号导出阶段的最终构建已通过前端类型检查、生产构建、真实浏览器流程和隔离 Docker 冒烟。另行重建 `easyapi-preview` 后，`GET /health` 返回 `ok`，`/setup/status` 返回 `needs_setup=true`，以 `Accept: text/html` 请求 `/setup` 返回 200，匿名访问账号导出接口返回 401。预览仅绑定本机，端口可用 `docker compose -p easyapi-preview port easyapi 8080` 查询。未在预览中导入数据或初始化管理员。

独立验收实例 `easyapi-acceptance` 在 `0023` 建立，现已从 `0025` 升级到 `0026`，仍是未初始化的专用卷，收费关闭。升级前生成一致快照 `/data/acceptance-before-0026.sqlite`，保留旧镜像 `easyapi-acceptance:prior-0025`。升级后复核 `http://127.0.0.1:55239/setup`：健康检查正常、`/setup/status` 要求安装、HTML 安装页 200，两组管理员列表及统计接口匿名访问均为 401。端口可用 `docker compose -p easyapi-acceptance port easyapi 8080` 复核。停止并保留卷用 `docker compose -p easyapi-acceptance down`，不要加 `-v`。有业务数据的用例均在临时容器运行。

| 检查 | 结果及边界 |
|---|---|
| `0026` 迁移预检 | 在迁移记录不变的合成旧库上，把账号倍率列从 `numeric(10,4)` 改成 `numeric(11,4)`，`check-history` 拒绝该库；恢复原类型后从只读源重建、重启和异目录恢复均通过。 |
| `0026` 管理员 API 与数据隔离 | 先复现列表和候选接口 404，再验证匿名 401、普通会话 403、无可信历史 503。四条同一模型的合成记录逐页核对 ID 排序；快速计数只读到下一页，精确计数返回完整总数。两笔模型不一致、一笔一致、一笔未知，不将未知记作一致；端点分布按原版不套差异筛选。变更日志所属用户角色后，两个范围随之变化。管理员清单缺失、来源或记录数不符、仍有旧行没有管理字段时拒读，原用户历史仍可用；归档用户保留删除标记，嵌套账号仅返回 ID 和名称。 |
| `0026` 迁移与对账 | 真实 PG 16 容器应用固定上游 332 份迁移，使用合成测试数据。新候选库共 6 笔、普通用户 5 笔、管理员 1 笔，实付分别为 105、104、1。单笔账号成本独立核对 `0.1234567891 × 0.4321`，列表、汇总及端点分布一致；普通用户响应不携带上游模型、请求号或账号定价字段。重复构建比对管理字段与清单，重启和异目录恢复后再查相同结果，源库及暂存库摘要不变。`0025` 原地升级不填旧回执响应模型、不将旧用户历史认定为已迁移的管理员历史。 |
| `0026` 原界面与 Docker | `smoke-messages.py --browser` 在 1280/390 像素原 Vue 打开三个用量入口。两笔管理员原生消费，全部/普通用户/管理员页分别为 2/0/2，表格显示实际归属，统计卡对应接口返回 0.0008/0/0.0008；另有一笔结果未知，不进入成功用量。展示字段只接受格式有效的模拟上游请求号。只读访问前后五张账务和用量表相同。`smoke-setup.py` 安装、账号与代理 JSON、重启、快照和恢复回归通过，校验 26 份 SQLite 迁移。 |
| `0026` 工程检查与边界 | Rust 格式、默认及全功能的全目标 Clippy（警告视为错误）、离线迁移工具构建通过；默认 **90** 项、全功能 **99** 项通过，两组有重复。原路由表、侧栏与固定上游逐字节一致。本次未改 Vue，也未重跑全量 Vitest；`0025` 的 122 个失败及 7 个运行时错误仍未解决。统计实时计算，本阶段没有缓存命中或大库性能证据；用户候选支持邮箱和用户名，尚未支持备注检索或按原始密钥片段反查。受限管理 Key、其他图表和清理任务未验收。 |
| `0025` 管理员回执与数据库升级 | 匿名 401、普通用户 403、有效管理员可查、降级后拒绝；未知或重复筛选 400。等时间戳的请求号游标无重复，精确查询可跨状态；零元有事件而无扣款可一致，缺事件、缺扣款、非零金额或归属不匹配、事件时间有误、未知请求却有事件均报异常。`0024` 升级后两项索引存在，旧回执、事件与归档清单保留。读接口不输出密钥、正文或账务指纹。 |
| `0025` Docker 收费故障与浏览器 | `smoke-messages.py --browser` 退出 0。模拟上游正常返回后令本地记账失败：待结算行显示 `0.00040000`，但没有事件或钱包流水，重复查询不增加上游调用。另一个请求在上游收到后被中断，两次重启均不重发；最终两笔已结算、各扣 `-0.00040000`，一笔结果未知。1280/390 像素实点默认列表、筛选、按请求号查询和关闭；普通用户不能访问。浏览器检查前后逐表比对回执、用量事件、钱包流水、余额和 Key，内容相同。本阶段不是整个管理员统计页验收。 |
| `0025` 迁移与回归 | 旧 PG 332 条固定迁移、普通用户和管理员登录、两类导入、候选库重启与异目录恢复、安装/备份的隔离 Docker 演练通过。候选库管理员查原生回执为 503，普通用户仍为 403。Rust 格式、两套全目标 Clippy、离线迁移 CLI 构建通过；默认 **86** 项、全功能 **95** 项通过，含重复覆盖。 |
| `0025` 前端检查 | 类型检查、生产构建、对账组件 2 项、原管理端用量视图 14 项均通过。最终全量 Vitest：317 个文件中 55 个失败；2245 项中 **2123 通过、122 失败**，另有 **7 个运行时错误**。不是全绿，不以此前相近的数字断言所有失败都来自上游。 |
| `0025` 界面对照 | 专用合成安装；旧截图来自真实 `0024` 镜像，新截图来自此次 release 容器。原工具栏：[桌面改前](evidence/receipt-review/before-desktop.png)／[改后](evidence/receipt-review/after-desktop.png)，[手机改前](evidence/receipt-review/before-mobile.png)／[改后](evidence/receipt-review/after-mobile.png)。按请求号查询：[桌面详情](evidence/receipt-review/detail-desktop.png)／[手机详情](evidence/receipt-review/detail-mobile.png)。原路由表和侧栏与固定上游逐字节一致。 |
| `0024` 固定版旧库迁移 | `smoke-legacy-users.py <固定上游检出> --browser` 退出 0。合成 PG 运行 332 条迁移。先在无错误记录的源完成预检；再加入 7 条，其中 1 条无直接归属（虽有关联 Key）、6 条有归属；4 条可列出、1 条计数、1 条已恢复。让有效 Key 指向另一个用户，预检和发布均拒绝，未留下候选目录；修正后预检与发布清单相同。同源重建两次，归档、金额、Key 用量与清单一致，旧 PG 及待迁 SQLite 摘要未变。 |
| `0024` 重启、恢复与原界面 | Docker 重启以及快照恢复到另一目录后，普通用户看到 3 条（含 40 天前的额度错误和状态 200 的策略事件），管理员在本人视图只看到 1 条；跨人和无主详情为 404。按 ID 可看本人计数和已恢复记录，但不会出现在本人列表。候选 SQLite 中未检出注入原文、UA、内部模型和路径参数的合成标记。原 Vue 在 1280/390 像素均点开恢复后的 429 详情，显示 `rate_limit_error`。旧站计数与收费 POST 依旧 503，未新增账务或上游请求。 |
| `0024` 升级与权限 | 升级用例首先在 `0023` 实现上报 `no such table: legacy_error_manifest`。新增迁移后，从 `0023` 升级保留已启用的查看开关，不自动生成旧站历史清单。HTTP 契约测试验证：清单不同源时 503；同源、已核对的空清单返回 200 和空列表；同一已登录用户在开关关闭后仍为 403。 |
| `0024` Rust 与原生 Docker 回归 | `cargo fmt --all -- --check`、默认及全功能全目标 Clippy（`-D warnings`）、离线迁移 CLI 构建均通过。默认 Rust **83** 项、全功能 **92** 项通过（包含默认覆盖，不相加）。`smoke-messages.py --browser` 的模拟收费、两次重启、按用户隔离的错误详情及关闭页签通过；独立 `smoke-setup.py` 按工作区逐项核对 24 条 SQLite 迁移、验证账号/代理导入、登录、二次验证和快照恢复。本次未改 Vue，未重跑全量 Vitest，上次 **124 项失败**未关闭。 |
| `0023` 开关与用户隔离 | 原管理 API 起初拒绝新增字段（400）；现支持管理员单独修改查看开关，公开设置返回布尔值。匿名查记录 401，关闭后已登录用户 403。开启后检查本人/空集、跨用户详情与不存在记录统一 404、Key/日期/模型/分类筛选、分页排序、上游状态码优先，以及列表排除计数请求和已恢复错误（保留原策略事件例外）。`0022` 升级后开关默认关，零条补造记录。 |
| `0023` Docker 原生请求与 Vue | `smoke-messages.py --browser` 的隔离模拟上游在 429 正文内嵌入合成凭据及敏感消息。用户详情保留 `rate_limit_error`，不暴露原文或凭据；不为 429 扣款。浏览器直接访问同一 release 镜像的回环端口，在 1280/390 像素以两个身份查看原 `/usage`：有记录者能点开 429 行，无记录者看到空列表。原成功用量、断电式终止及重启不重复扣款的回归通过。 |
| `0023` 旧站迁移与恢复 | `smoke-legacy-users.py <固定上游检出> --browser` 退出 0。在应用了上游 332 条迁移的合成 PG 上开启源查看开关，候选库重启与独立恢复后，普通用户与管理员读到的公开开关均为 true；错误列表返回 `503 ERROR_HISTORY_INCOMPLETE`，成功用量仍分别为 5 条和 1 条。未把未迁入的旧错误表当成零记录。 |
| `0023` 关闭页签与 Key 筛选补测 | 在临时 Docker 的真实管理员会话关闭查看开关后，手机端普通用户刷新 `/usage`：公开设置为 false，成功用量仍返回 200，错误页签消失，直接查错误列表返回 403。Rust 另用确实关联他人错误行的 Key 做正反例：所有者能筛到该行，另一用户用相同 ID 筛选得到 200 和零条；模型筛选中的 `%` 和 `_` 不扩大匹配范围。 |
| `0023` 质量与放行 | Rust 默认 **81** 项、全功能 **90** 项通过（全功能包含默认，不相加）；格式、默认和全功能全目标 Clippy `-D warnings`、离线迁移 CLI 构建通过。未改 Vue 或重跑全量前端 Vitest，前次 **124 项失败**仍未关闭。本项不验收整页平台设置保存、生产负载、真实供应商或生产切换。 |
| `0022` 预检和同源重建 | `smoke-legacy-users.py <固定上游检出> --browser` 最终通过。`check-history` 拒绝跨用户 Key；修复夹具后预检返回 `published: false`，与 `build-candidate` 的 `usage_audit` 一致。原目标目录拒绝覆盖；同源建到第二个新目录，逐条对比 6 条归档的 ID 与 JSON、对账清单、4 条近 30 天等级事件、钱包余额、零条扣款及 Key 累计/窗口计量，全部一致。PG 源表和待迁库摘要不变；畸形图像尺寸 JSON 没有透传到用户详情。 |
| `0022` 用量迁移与拒绝发布 | 先用未实现完整历史的版本运行新增断言，因候选库无 `usage_records=6` 而失败。实现后，在运行固定版 332 条迁移的 PostgreSQL 16 上导入 4 名合成用户、7 条个人 Key、6 条跨时段用量。把一条记录改指向另一个用户的有效 Key 会阻止发布，没有留下可启动目录。恢复正确关联后，归档中的标准费用合计为 `0.0000000001`、实际费用为 `105`，共 20 token；没有新增网关回执或钱包扣款。 |
| `0022` 原页面与权限 | 重启候选容器及从快照恢复到新目录后分别核对：普通用户 5 条、实收 `104`；管理员在本人页面 1 条、实收 `1`，不能读取普通用户详情。包括 31 天以前的记录及一笔实收为零的流式请求；按模型、趋势及组的合计与本人统计一致。原 Vue 直接连恢复的 Docker 服务，桌面与手机均显示客户端请求别名。候选库即使打开收费配置，收费及计数 POST 仍返回 503。 |
| `0022` 原生回归与质量 | 默认 Rust **79** 项、全功能 **88** 项通过（含默认项，不相加）；格式、两套全目标 Clippy `-D warnings`、离线迁移二进制构建通过。含 `0021 → 0022` 只升级不生成历史证明、原生八位与旧站十位金额边界。独立 `smoke-messages.py --browser` 验证原生钱包/Key、终止重启不重复计费、原 `/key-usage` 与 `/usage` 页面。未改 Vue，也未重跑前端全量 Vitest；前次 **124 项失败**仍未关闭。本次没有生产流量、容量基准或全模块验收。 |
| `0021` 旧用户与旧用量区分 | `smoke-legacy-users.py <固定上游检出> --browser` 通过，PostgreSQL 合成库执行 332 条上游迁移。独立候选库重启后及快照恢复到新目录后，普通用户和管理员登录成功，但本人用量列表、总计、模型分布和趋势快照均返回 `503 USAGE_HISTORY_INCOMPLETE`。原 Vue 仍可登录、选择获授权的组、查看本人的旧 Key；验证了未伪造历史，不等于已迁入旧明细。 |
| `0021` 本人用量与权限 | 从匿名请求错误地得到 404、模型图表路由不存在的失败测试开始；现已验证 JWT、个人 Key 不能代替面板登录、跨用户详情和 Key 筛选拒绝、分页排序、已撤销 Key 的历史保留。模拟账号将请求别名映射到另一个名称，实际发送上游名；用户明细与模型分布显示请求名，不含凭据或上游名称。错误日志只验证关闭状态，未实现开启状态。 |
| `0021` 日期与图表 | 对同一批已结算数据核对列表、详情、总计、模型分布、分组和按时/日趋势。在途不入统计，当前筛选范围缺请求模型时跨页和模型筛选也不会绕过 503。短日/长日分别为 23/25 小时；HTTP 测试确认纽约短日的开始时刻被包含、下日零点被排除，而且小时趋势按上海站点时区分桶。图表选项为 false 时不输出对应字段。 |
| `0021` 原 Vue 与隔离 Docker | `smoke-messages.py --browser`：release 容器的两笔已结算消费共 240 token、扣 `0.00080000`，余额 `1.00000000 → 0.99920000`；一笔 `sending` 未计入，三次恢复未重复扣款。停容器后用本机 debug 服务读取同一临时库，原 `/usage` 在 1280/390 宽度分别以两种身份登录：有消费的管理员看见两条，普通用户看到零条，模型、趋势和分组响应的笔数、token、金额均与本人明细和总计一致。未改 Vue，未覆盖大批量导出。 |
| `0021` 升级与质量 | 从 `0020` 升级保留原有结算行及金额，新字段为 NULL，不生成新钱包流水。`cargo fmt --all -- --check`、默认和全功能的全目标 Clippy (`-D warnings`)、离线 `legacy-postgres` 二进制构建通过；Rust 默认 **77** 项、全功能 **86** 项均通过（不相加）。另通过独立 Docker 的 `smoke-count-tokens.py` 及启用浏览器检查的 `smoke-setup.py`。本轮未重跑前端全量 Vitest，上次 **124 项失败**仍未关闭；生产负载与切换不在此次验收内。 |
| `0020` 旧库的收费隔离 | `smoke-legacy-users.py … --browser` 通过：固定版 PostgreSQL 16 合成库运行 332 条迁移。候选库重启、在新目录恢复后，均以 `EASYAPI_PAID_MESSAGES=1` 验证：登录、本人 Key、专用目录与额度可查，但同一把 Key 的计数和收费 POST 均返回 503 `billing_service_error`。原 Vue 登录、组选择与 Key 列表通过；未开放旧库收费。 |
| `0020` 网关、撤销和计量 | 默认付费路由 404，启用后仍检查安装来源。并发两次相同显式请求一笔 200、一笔 409，仅上送一次；13 输入、7 输出实扣 `0.00004800`。另一笔上游确认收到后取消客户端请求，新的独立调用因在途预估超余额返回 403；原 Key 随后软删，已交付消费仍扣钱包，已删 Key 计数不再修改。另测最终金额八位舍入、未知计费维度、非零缓存、越界 token、窗口初值及夏令时。 |
| `0020` Docker 中断与恢复 | `python3 scripts/smoke-messages.py --browser` 通过。临时 release 容器仅回环通信；明确上游 429 不记账，已接纳请求的 200、上游 429 及结算失败 500 有服务端核对号。模拟服务确认收到请求后强制终止网关，重启后该笔留 `sending`，无计量、无扣款、无重发。另一笔已测量消费在写流水时注入失败，未遗留半笔扣费；将待扣金额改动 `0.00000001` 的离线故障夹具启动失败、钱包不变。还原夹具并关闭收费开关仍补账一次，此后两次重启无重复扣款。 |
| `0020` 对账、原界面和回归 | 两笔消费各 `0.00040000`，钱包由 `1.00000000` 降至 `0.99920000`；Key 总用量和三个窗口均为 `0.00080000`。停下容器后本机 debug 服务读取同一临时库，原 `/key-usage` 在 1280/390 像素都显示 `3.25`。另跑 `smoke-count-tokens.py` 验证免费计数不扣费；`EASYAPI_SMOKE_USAGE_BROWSER=1` 的 `smoke-setup.py` 验证空库、原页面和快照恢复。 |
| `0020` 质量检查与局限 | 格式检查、默认与全功能全目标 Clippy（`-D warnings`）、离线 `legacy-postgres` 二进制构建通过。Rust 默认 **75** 项、全功能 **84** 项通过（包含默认项，不相加），含 `0019` 升级。未改 Vue，未重跑全量 Vitest；前次 124 项失败仍未解决。尚未验收生产负载、流式、完整协议/价格、订阅扣费和 `/usage` 请求历史，亦未证明跨供应商端到端恰好执行一次。 |
| `0019` 钱包结算子事务 | 6 项钱包集成测试通过。8 个同 Key、同请求的并发重试只扣一次；更改费用或指纹时拒绝，同请求号换 Key 或同 Key 换请求号独立记账。按发放时间、ID 消耗赠金，覆盖跨 65 批、已冻结、无批次支持的赠金余额、充值余额透支 `0.00000001`。验证其他用户、冻结与累计充值不变，Key 在途软删不免除已交付消费。 |
| `0019` 中断及升级 | 在独立子进程里实际退出：保存钱包流水但外层事务未提交时退出，重开 WAL 后余额、批次与原值一致且零流水；提交后退出，同请求重试只返回已处理。写流水失败、金额越界即使外层捕获错误后提交，也不遗留部分扣款。`0018` 升级保留 `1.25000000` 期初赠金，不虚构批次或流水。仅覆盖本地数据库，不证明上游请求只执行一次。 |
| `0019` 回归 | `cargo fmt --all -- --check`、默认及全功能全目标 Clippy (`-D warnings`)、默认 Rust **70** 项及全功能 **79** 项（含默认项）通过。隔离 Docker release 运行 `smoke-count-tokens.py`，上送、撤销及重启通过；停机查库，钱包不变，消费事件、赠金批次和钱包扣款流水均为零。未增加收费 HTTP 接口，未验证真实计费请求或生产负载；本轮未重跑 PostgreSQL 全量演练或前端 Vitest。 |
| `0018` 第一条网关 POST | 契约测试先复现 `POST /v1/messages/count_tokens` 对未知 Key 返回 404，修复后在解析正文前返回 401。已验证默认最低余额门槛 `0.00000100`（少一最小单位拒绝）；订阅用量恰等上限时专用 GET 仍可查但 POST 拒绝；有效期内的 Key 5 小时限额和订阅额度分别核算。新安装、无来源标记的旧安装分别验证。 |
| 账号选择、并发与账务 | 用账号管理导入合成 Anthropic API Key，对应组绑定前不可用、绑定后按模型选择；精确映射优先于尾星映射。两个并发计数请求争用用户 RPM=1，只有一个到达回环模拟服务，另一个 429。上游确认使用账号而非个人凭据、未收到 Cookie 或调用方的 Authorization，生成参数已去除。上游处理期间另一 SQLite 连接能提交写事务。此次计数未新增消费事件，原钱包和 Key 金额用量不变。 |
| `0018` 本地 Docker | `python3 scripts/smoke-count-tokens.py` 从当前源码构建 release 镜像，以 `--network none` 启动；模拟上游和调用方只共享回环。经面板登录、导入未分组账号、启用未分组开关并创建个人 Key 后，成功响应返回上游给出的 `input_tokens: 97`。上游 429、529 保留状态码并隐藏内部正文；302 返回 502，未跟随跳转；撤销后返回 401。四次上送，停止临时实例后核对钱包和零消费事件。`smoke-setup.py` 的浏览器模式也通过：空钱包拒绝 POST，原 `/key-usage` 桌面及移动端查询、快照恢复均未回归。 |
| `0018` 旧库及质量检查 | 固定上游 332 条迁移的 PostgreSQL 隔离演练 `smoke-legacy-users.py … --browser` 通过。候选库重启、另库恢复两次验证：同一把 Key 可查本人额度，但新 POST 因消费策略不全返回 503。`cargo fmt` 检查、默认及全功能全目标 Clippy、离线迁移 CLI 构建通过；Rust 默认 **63** 项、全功能 **72** 项全绿（包含默认项，不相加）。未改 Vue，未重跑全量 Vitest；前次 124 项失败未解决。未试用真实供应商凭据，未验证流式、收费结算、完整调度或生产负载。 |
| `0017` 专用网关查询 | 新增契约测试先复现专用路由返回 404，接入后通过。同一把过期或额度耗尽的 Key 可以通过 `/v1/usage` 自查，但访问 `/antigravity/v1/usage` 分别返回 403 或 429。专用目录的两个路径返回相同数据；已知的空规则返回固定 30 项，无法确认的旧组规则返回 503。未知 API 路径不会返回 Vue 首页。以上均未发起模型请求或扣费。 |
| 本人订阅与窗口 | 实测并发查询只维护当前用户到期的窗口，回读能看到新的日用量，另一用户记录不变。周用量恰等于上限允许预检，高出最小测试精度则拒绝；短期一次性订阅不因跨日获得第二份日额度。日窗口覆盖夏令时切换的 23 和 25 小时，周窗口按 7 个实际日计。 |
| `0017` 空库、候选库和恢复 | `EASYAPI_SMOKE_USAGE_BROWSER=1` 的隔离 Docker 演练通过：空钱包被三个专用接口拒绝，原 `/key-usage` 在 1280 和 390 像素宽度仍能查额度。`smoke-legacy-users.py … --browser` 退出 0：用固定版 PostgreSQL 16 测试库生成候选库，容器重启和另库恢复后均复核两个目录别名只显示该组应见的 10 项、不泄露改写目标，专用查询返回本人余额 `0.00000001`；过期 Key 仍只能在公开入口自查。未接触生产库。 |
| `0017` Rust 回归与前端边界 | 格式检查、默认及全功能全目标 Clippy、离线迁移 CLI 构建均通过。Rust 默认 **58** 项、全功能 **67** 项全部通过（包含默认覆盖，不相加），含 `0016` → `0017` 升级。未修改 Vue，未重跑全量 Vitest；前次 124 项失败仍未解决。两轮 Docker 结果不是生产切换或计费验收。 |
| `0016` 基础用量查询 | `/v1/usage` 在真实 Rust 接口验证总额度、5 小时及日窗口、精确钱包余额和当前用户的有效订阅（含十位小数）。已过期或耗尽的 Key 可查；停用、撤销、禁用用户、IP 或组权限不符时拒绝。测试同时覆盖无组默认拒绝、管理开关、按直接来源区分失败限流，不计入合法查询。无历史明细时不返回伪造统计。 |
| IP 地址族和 SQLite 写锁 | 固定 Go 版只把映射网段与 IPv4 地址按 IPv4 比较；修复前普通 IPv6 通配网段错误匹配 IPv4 的单元测试失败，修复后通过。另一个红色测试复现重复查询等待写锁；现在首次查询记最近使用时间，30 秒内的再次查询在另一个连接占有写锁时仍成功，其他 Key 不被更新。不是吞吐压测。 |
| 原 UI 和回归（`0016`） | `EASYAPI_SMOKE_USAGE_BROWSER=1` 的隔离 Compose 冒烟通过。Chromium 在 1280、390 像素宽度用未修改的 `/key-usage` 直连随机本机端口，两次都验证接口返回和页面显示 `3.25`。`cargo fmt --all -- --check`、两套全目标 Clippy、默认 Rust **53** 项及 `--all-features` **62** 项（含默认，不相加）、离线 CLI 构建通过。未重跑全量前端 Vitest，前次 124 项失败未解决；未测试模型消费或真实扣费。 |
| 候选库查询与恢复（`0016`） | `smoke-legacy-users.py … --browser` 退出 0。固定版 332 条 PG 迁移、4 名用户及 7 条个人 Key 的隔离样本：明确开启未分组开关后生成候选库，重启并另库恢复，两次均核对受 IP 限制返回 403、停用及软删返回 401、可查询的过期未分组 Key 只得到本人余额 `0.00000001`。未使用生产凭据或改变待迁库。 |
| 持久候选库：发布与拒绝条件（无新增 SQL 迁移） | 在固定版 332 条迁移的隔离 PostgreSQL 上，以 4 名用户、7 条个人 Key 构建新库。逐户比对原 UUID 和五项定点金额；新库只含 1 名源管理员，登录会话与待验证登录均为 0；发布前后待迁 SQLite 的序列化摘要和源库相关表（含钱包流水）摘要不变。缺少管理员确认、缺少暂存行、暂存密文损坏、密钥不符均未发布；单元测试另覆盖无可用管理员、空目标、非空目标以及并发创建空目录。目录权限 `0700`、库和密钥 `0600`；候选密钥不同于待迁库。 |
| 候选库：重启、备份恢复与原 Vue 页面 | 候选面板在临时 Docker 卷和随机回环端口启动。重启保留本实例有效会话；安装状态为完成，重复安装返回 403。归档/禁用、管理员旧密码加原 TOTP、本人余额、可用分组、倍率和 Key 详情均符合夹具。备份恢复至另一目录，用新容器启动后旧令牌返回 401；重新登录后再次核对数据。Chromium 直连该恢复实例的原登录页和 `/keys`，未模拟 API，验证列表隔离和分组选择。测试容器及专用卷已清理，未接触开发卷。未测试真实转发或扣费。 |
| 候选库：修复及最终回归 | 首轮端到端测试因导出文件未通过完整性检查而拒绝发布；最小回归复现 `SQLITE_OPEN_MEMORY` 使 `VACUUM INTO` 也不落盘。修复后主库仍为私有 `:memory:`，只有候选连接可导出；原 `rehearse-*` 保留强制内存标志。最终 `cargo fmt`、默认/全功能全目标 Clippy（`-D warnings`）、两套全工作区测试（默认 **46**、全功能 **55**，不相加）和离线 CLI 构建通过。`smoke-setup.py` 及 `smoke-legacy-users.py … --browser` 最终均退出 0。未改 Vue 或重跑全量 Vitest；前次 124 项失败仍未解决。 |
| 旧个人 Key 预检、暂存及恢复（`0015`） | PostgreSQL 16 隔离库运行固定版 332 条迁移，以只读角色处理 7 条合成 Key。`check-keys` 正常预检后待迁库摘要不变；`stage-keys` 首次新增 7，重跑新增 0。独立计算的原生凭据 HMAC 命中另一所有者时不写；混入新增行后更改旧 Key 所属用户、已用量最低位、多组/矛盾组或非法 IP 时整批回滚。恢复到新目录后 7 条均可重核。软删 Key 没有查找索引；CLI 输出及暂存库序列化内容未发现测试标记中的明文凭据。 |
| 旧 Key 面板与回归 | 私有演练通过原 Vue `/keys` 展示本人的历史记录；真实 HTTP 详情与列表核对他人/软删不可读、同邮箱归档用户不串用、暂停及到期状态、分组、IP 限制、微秒级最近使用时间、总额及已用量 `999999999999.99999999`、5 小时最小用量和过期日窗口的显示。创建请求返回 405；未尝试计费。`0014` 升级保留既有停用 Key 及其用量，初版升级测试在添加新表前失败。默认 Rust 46 项、全功能 51 项通过；格式检查、两套全目标 Clippy、离线二进制构建及独立 Compose 面板安装/重启/恢复（15 条 SQLite 迁移）通过。未改 Vue，也未重跑全量 Vitest；前次 124 项失败仍未解决。 |
| 分组演练的磁盘库保护与最终回归（`0014`） | `remove_install_defaults` 对文件库返回错误；随后核对默认组和等级规则仍各有 1 条。用服务实际创建的独立内存库作正例，同一操作能清除默认组和规则。最终 `cargo fmt --all -- --check`、默认及全功能全目标 Clippy（锁文件、`-D warnings`）和迁移工具构建通过。默认 Rust 45 项、全功能 49 项通过（含默认配置，不相加）。在最终构建上复跑 `smoke-legacy-users.py … --browser`，两项演练均通过，待迁库摘要不变；`smoke-setup.py` 在独立 Compose 卷完成 14 条 SQLite 迁移、重启、恢复和账号/代理备份往返，未使用开发卷。未修改 Vue 或重跑全量 Vitest，此前的 124 项失败仍未解决。 |
| 登录后的分组与倍率演练 | 先确认旧 CLI 不识别 `rehearse-access`。固定 332 条迁移的隔离 PG，比较两名登录用户的可选组 UUID **全集**与源库独立查询；订阅过期即使有显式授权也不可选。活跃管理员不继承同邮箱归档人的专属组；已停用与软删除的组均未出现。倍率表覆盖全部活跃组而非仅可选组。基础倍率 2.5，普通用户近 14 日消费达档、个人折扣额度耗尽，实际倍率 2；管理员达到近 7 日折扣门槛且额度独立，实际倍率 1.875。新增授权尚未暂存时整批拒绝。私有内存副本完成后待迁库摘要不变。Chromium 的原 `/keys` 创建弹窗中可以选择 `reader-only`，显示对应价格，也没有已过期订阅或他人专属组；未创建 Key 或模拟上游调用。本轮未修改 Vue，未重跑全量 Vitest。 |
| 旧密码与验证器真实登录（无新增 SQL 迁移） | 先以新用例确认旧二进制不识别 `rehearse-login`。固定版本 332 条 PG 迁移、只读角色和 4 个合成用户：普通用户用原 bcrypt 密码登录；同邮箱归档账号的旧密码被拒；独立禁用用户持正确密码仍被拒。管理员密码只换得临时凭据，使用原 Go 格式因子对应的新验证码才获得会话；旧时间步、已消费的临时凭据、换挑战后重用同一验证码均被拒。`/auth/me` 的 UUID、角色及五项金额用十进制核对，包括 `999999999999.99999999`。缺少管理员确认、缺待迁钱包、已准备余额偏差 `0.00000001` 均未开放演练入口。演练后待迁库的序列化内容摘要一致，私有套接字已清理。 |
| 原 Vue 登录与回归 | `smoke-legacy-users.py … --browser` 在 Chromium 提交原 Vue 普通用户登录表单，刷新后从真实演练接口读取相同 UUID 和角色；仅启动状态和公开设置使用测试值，没有模拟登录响应或验证仪表板业务数据。管理员的双因素本轮在 HTTP 层验证。未改 Vue。`cargo fmt`、默认及全功能全目标 Clippy 通过；默认 Rust 45 项、全功能 47 项通过（含前者），含内存库无磁盘路径、不同演练不共享用户和签名密钥。隔离 Compose 面板完成安装、重启、恢复、账号/代理和双因素回归；不包含生产切流。未重跑前端全量 Vitest，先前的 124 项失败尚未解决。 |
| `0014` 平台登录身份与渠道 | 先复现 `0013` 无新表，以及旧 CLI 不识别 `stage-identities`。新版本在固定 332 份迁移的隔离 PG 库中以只读角色运行：同邮箱的活跃管理员和已归档普通用户分别拥有不同提供方、相同 subject 的两条身份，另有一条渠道。首次新增 3 条、原样重跑零新增，未创建可登录用户。缺少管理员确认、渠道提供方不符、微信身份或渠道兼容键跨用户时拒绝。新增身份伴随既有身份改属、或渠道换 ID 但总数未变时，整批回滚。快照恢复后原样重跑 3 条不变；改动目标渠道摘要时检测到冲突。快照、CLI 输出未检出随机合成 subject 明文。 |
| `0014` 回归 | 从 `0013` 升级没创建身份、渠道或新用户；原会话与旧暂存记录保留。格式、两套全目标 Clippy（`-D warnings`）、默认 45 项和全功能 46 项 Rust 测试均通过。隔离 Compose 面板冒烟验证 14 条迁移、重启、快照恢复、独立安装导入账号 JSON 与二次验证仍通过。未改 Vue，未重跑前端全量测试；前一次 124 项失败仍未解决。此轮没有验证旧用户登录或浏览器 OAuth 回调。 |
| 本轮后端回归（`0013`，无新增迁移） | 格式及默认、全功能的全目标 Clippy（`-D warnings`）通过。`cargo test --locked --workspace` 44 项通过，加 `--all-features` 为 45 项通过（含前者，不相加）。固定上游 332 份迁移的只读 PG 副本回归通过：暂存、期初余额、用户隔离、冲突回滚、旧验证器材料、快照恢复与结构保护；没有激活用户。 |
| `0013` 账号管理导出 | 初测 GET 返回 405。实现后，契约测试验证匿名 401、普通用户 403、按 ID 去重并保持选择顺序、按静态筛选导出跨页的 1001 条、不含代理时不泄露口令、同一会话的有效二次授权，以及损坏密文、设置缺失和超限时不提供半包。无头 JSON 可导入使用不同密钥的独立库，合成凭据及扩展字段往返一致。 |
| 备用代理恢复顺序 | 先用 3 个账号直接引用的 3 个代理构造与 UUID 顺序相反的备用链，原导出顺序断言失败；改为在已选集合内按依赖排序后，空库一次导入 3 个代理、3 个账号，无行错误，再导出的代理字段一致。不证明环、重名或未选中的备用关系可无损恢复。 |
| 导出对话框与 Docker | 原 Vue 确认窗的底部遮住二次验证的“取消”。局部修改后，Playwright 用真实服务验证取消不下载、重新输入验证码后仅下载一次；另测桌面选中且排除代理、移动端按筛选含代理。见[桌面前](evidence/account-export/before-desktop.png) / [后](evidence/account-export/after-desktop.png)、[移动前](evidence/account-export/before-mobile.png) / [后](evidence/account-export/after-mobile.png)。隔离 Docker 冒烟在重启后检查未二次授权拒绝、授权后导出，再用独立卷外的临时文件系统和目标密钥导入、再导出；源令牌在目标返回 401。首次脚本失败因重启后复用旧的随机宿主端口；改为重新查询实际端口后通过。 |
| `0013` 账号管理混合包 | 红色用例最初返回 404；实现后覆盖管理员权限、无头和三种包头、未知版本、同名异凭据、默认组开关、代理冲突与缺失、分页、精确倍率、并发重提、显式键冲突、跨批重复确认及注入数据库故障后的整批回滚。`0012` 升级保留原代理关联，不补造凭据。Rust 默认 40 项通过，启用全部 features 时 41 项通过；格式和两套全目标 Clippy（`-D warnings`）通过。 |
| 原账号导入弹窗及恢复 | `scripts/check-setup-ui.cjs --accounts` 分别在 1280×900、390×844 提交两份 JSON：1 个代理、1 个成功账号、1 个缺代理的失败行。移动端重新生成 `exported_at`，仍得到首次回执和唯一的列表行。首次测试因新手引导遮挡点击超时，按已完成引导的管理员重测通过；未修改 Vue。`smoke-setup.py` 在临时 Compose 项目核验 13 份迁移、重启重放、无明文合成凭据的快照、独立恢复容器重新登录后继续读账号和重放。`smoke-legacy-users.py` 在固定上游 332 份 PostgreSQL schema 迁移上独立回归通过，未激活暂存用户。 |
| `0012` 代理 JSON 导入及列表 | 两个契约测试先复现新路由返回 404。实现后，Rust 覆盖无头包和三种历史包头、未知版本拒绝、过期状态转换、前向备用名提示、重名与别名冲突、并发重试只新增一条、库故障回滚、账号数排除归档行、凭据密文调包拒读。管理员降级后旧会话撤销返回 401，重新登录的普通用户返回 403。`cargo fmt --all -- --check`、Clippy（默认和全功能、所有目标、`-D warnings`）通过；默认测试 35 项通过，全功能测试 36 项通过。 |
| 原 Vue 与隔离 Docker | `node scripts/check-setup-ui.cjs --proxies` 在桌面管理员导入弹窗验证一行成功一行失败、关闭后刷新回显；移动端重复导入有效行没有新增记录。`python3 scripts/smoke-setup.py` 验证重启后仍能复用，SQLite 快照不含合成口令明文，使用匹配密钥在独立容器恢复后重新登录仍能读回原口令。核对了 12 份 SQLite 迁移；`smoke-legacy-users.py` 在新目标结构和固定上游 332 份迁移的 PG 副本上通过。未发起真实代理连接，未改 Vue 或重新执行全量 Vitest。 |
| 原页面入口与菜单 | 核对固定提交 `385a740` 和本地 Vue 源码：路由表 `frontend/src/router/index.ts` 与侧栏 `frontend/src/components/layout/AppSidebar.vue` 逐字节一致。路由表含 97 条路径声明（其中 16 条重定向），另有 1 个别名。这是入口保留的证据，不表示页面依赖的后端功能已通过验收。 |
| `0011` 后的旧库回归与预览 | `smoke-legacy-users.py` 在应用固定上游 332 份迁移的隔离 PostgreSQL 库上退出 0，核对暂存、期初余额、归属隔离、旧验证器材料、冲突回滚及恢复；没有激活旧用户。另行重建 `easyapi-preview` 后，实测 `GET /health` 返回 200、`GET /setup/status` 返回 200 且 `needs_setup=true`、匿名 `GET /api/v1/keys` 返回 401。未初始化预览，也未操作旧开发实例。 |
| Rust 格式、Clippy、测试 | `cargo fmt --all -- --check` 和 Clippy（默认与全功能、所有目标、警告视为错误）通过。`cargo test --locked --workspace` 31 个通过；加 `--all-features` 后 32 个通过（两者不相加）。覆盖从 `0010` 升级后已有 Key 与创建回执保留、窗口起点为空，旧计数初始化不影响钱包或权限。 |
| 个人 Key 编辑与批改 | 上线前的红色契约测试复现 PUT 返回 405。接入后验证授权、清除与缺省、到期转换、条件恢复、仅重置指定计数、相邻第八位小数的额度比较、并发改名与计数写入互不覆盖、变更后的创建重试不重复签发。Playwright `--keys` 使用未改动的原 Vue：桌面用户改名、停用再启用、两行批改、选中后另行删除一行得到 200/404 并刷新核对、两个确认框分别重置非零合成用量、最终删除。隔离 Compose 重启后仍返回修改的停用状态和额度，并逐份验证 11 条迁移。没有产生真实网关流量，未重新运行前端全量 Vitest。 |
| 个人 Key 管理 | `tests/auth_http/personal_keys.rs`：当前主体和分组授权、随机和自定义值、同一请求并发重试仅创建一次、载荷冲突、小时上限、冲突次数限制、筛选排序分页、详情/删除越权、软删及自定义值复用。合成完整值在数据库、WAL（存在时）及快照中未出现；恢复后旧会话失效，新登录仍可读取同一值。原 Vue `--keys` 浏览器流程跑通创建、刷新看到专属组、确认删除、再刷新空态；脚本先等页面自动更新结束再隔离验证刷新。Docker 独立卷冒烟覆盖创建、查询、删除及 10 份迁移校验；旧 PG 16 的 332 份迁移与离线暂存回归通过。本轮没有改 Vue 或重跑全量 Vitest，既有失败仍未解决。 |
| 原 Key 页分组选择 | `tests/auth_http/groups.rs` 验证匿名、仅后台模式、本人专属授权、管理员无旁路、订阅到期/归档/暂停、排序、翻译、敏感字段隔离、订阅超额仍可见但不返回有效倍率。独立倍率接口覆盖 14 天等级与 7 天折扣阈值、忽略非正与未来用量、叠加折扣、个人额度按 UTC 生效窗口隔离、失去配置报 503。`node scripts/check-setup-ui.cjs --groups` 用未改动的 Vue 页面和实际 Rust 接口，在移动端管理员与桌面普通用户的创建弹窗分别验证选项、单选及普通用户的 `1.75` 显示值；未提交创建 Key。隔离 Compose 验证默认组、倍率和第 9 份迁移，旧 PG 迁移演练在新目标结构上通过。 |
| 分组、授权和订阅的离线演练 | 固定 332 份迁移的隔离 PG 16、真实 Rust CLI 与新的 SQLite 目标。包含旧分组、2 条显式授权和 2 条订阅（同一用户同一组的归档和现存记录、不同分配人、10 位小数用量）。首次写入数与源表计数一致，重跑新增 0，匹配密钥恢复副本后逐行相符。换来源 UUID、未确认管理员、修改第十位小数、用另一条授权替换原授权而总数不变、在目标端抹除分配人均未通过；同批次的合法新增也未生效。此项不证明在线列表、等级倍率、Key 绑定或扣费。 |
| 增量构建与镜像 | 首次升级测试发现稳定版 Rust 增量构建可能未把新增迁移编入面板，CLI 因目标迁移链不匹配而拒绝。为迁移目录增加 Cargo 构建依赖；Docker 测试从运行中的面板生成快照，独立比对仓库所有 8 份 SQL 的版本和 SHA-384 后通过，并验证原有安装、会话、双因素及恢复流程。 |
| 期初余额 | 合成源已核对五项金额（八位小数、负值、冻结值、最高 `999999999999.99999999`）。首次准备 2 个钱包，再次执行新增 0 个。跳过 `stage`、未确认管理员、来源内容变动、待迁余额被改均不通过；一个钱包需新增、另一个有冲突时整批回滚。恢复副本重新读取两条期初记录；模拟本地用户与待迁用户 UUID 冲突，没有将旧余额暴露给本地用户。 |
| 登录与 Vue 钱包展示 | `tests/auth_http.rs` 覆盖登录、`/auth/me`、用户隔离、精确数字类型、缺失钱包不返回默认零。MFA 用例曾复现钱包损坏导致响应 503 但会话已提交；改为事务内读取后，会话不保留、验证码和临时凭据可在修复数据后重试。`node scripts/check-setup-ui.cjs --wallet` 用本地合成原生钱包验证原 `/profile`：移动管理员显示 −12.25，桌面普通用户显示 42.75。未变动 Vue；这不是旧用户激活或支付测试。 |
| 平台用户迁移演练 | 本机 Rust CLI 连接 Docker `postgres:16-alpine`，从固定 Git 对象取出并应用 332 个上游 SQL 迁移。合成 2 个用户（含管理员、软删邮箱复用、正负余额和旧 MFA）；重复 `check` 报告相同且未改变 SQLite 主文件。暂存首次新增 2、重跑新增 0；活动用户表与安装标记均为 0。新增行与已有行内容冲突同批处理，回滚后暂存数据逐项不变。 |
| 预检与完整性反例 | 增加反例后曾复现数字数组被当作通知邮箱接受，修复后针对新旧邮箱数组、非法数组、源端大小写邮箱冲突、目标 ID/邮箱冲突、未确认管理员、特权读取角色、源链校验和变动、目标库不存在均按预期处理。Go 标准库独立生成一次性 AES-GCM 样本，实测正确密钥可转换，错误密钥、无旧密钥或缺因子材料拒绝。目标密钥错配及恢复副本暂存密文被改动亦拒绝。未测远程 TLS 部署、大库耗时或旧用户在线登录。 |
| 暂存恢复与面板回归 | 对真实暂存结果执行 `easyapi backup/restore`，逐行比较恢复库并用原密钥再次 `stage`，2 条完全相同。面板隔离 Compose 冒烟另行通过安装、重启、原生密码/MFA 登录、快照恢复、二次授权和解绑。临时容器与测试卷已清理，未变动开发卷。 |
| `python3 scripts/smoke-setup.py` | 隔离 Compose 验证 Rust 健康、安装前后状态、重复安装被拒、容器重启持久化。首轮宿主代理导致回环请求超时，随后发现重启会重分配动态端口；脚本改为本地直连并在重启后重新取端口，复跑通过。 |
| 前后端一体镜像 | 从锁文件在 Linux 容器构建 Vue 静态资源和 Rust release 二进制；重新运行同一冒烟脚本通过，包括 `GET /setup` 返回 Vue HTML 和 `GET /setup/status` 返回 JSON。测试卷已清理。另以 `docker compose up -d --build` 启动开发实例，实测回环端口 18080 返回 `{"status":"ok"}`、`needs_setup:true`。 |
| 前端类型检查与生产构建 | `pnpm --dir frontend typecheck`、`pnpm --dir frontend build` 通过。保留上游锁文件。 |
| 浏览器检查 | `scripts/check-setup-ui.cjs --baseline` 用未改动的 Vue 页面及 Rust 安装状态接口取对照图（不是 Go 服务运行证据）。适配版用桌面 1280×900、移动 390×844 验证安装页无横向溢出。`--login` 用原 Vue 表单登录合成管理员，验证路由跳转，刷新后实测 `/api/v1/auth/me` 返回该管理员。首次测试漏匹配客户端附加的 `timezone` 查询参数，修正路径匹配后通过。没有验证仪表板数据加载成功。 |
| Docker 会话冒烟 | 扩展同一隔离 Compose 脚本，实测登录、读取本人资料、重启后会话仍有效、刷新一次可用、旧刷新令牌被拒、登出后访问返回 401。没有操作开发卷或真实数据。 |
| 管理设置、读者指南 | 契约测试先在原实现返回 404，之后验证匿名/普通用户/管理员、角色降级、关闭与仅后台模式、并发更新不同字段、未知字段及超出 1 MiB 回滚、显式空正文、重启留存。原 Vue `--guide` 测试在编辑器保存，通过读者页渲染并重载编辑器，未修改前端。容器冒烟另验证匿名公开配置不含正文。 |
| SQLite 备份恢复 | `tests/backup.rs` 从使用 WAL 的运行库取快照，之后改动原库；恢复到新目录仍是快照时刻的数据，用户与安装标记在，面板会话为零，原库的修改与会话仍在。拒绝既有目标、错配密钥及损坏输入。不是原 Go 系统的迁移或生产灾备验收。 |
| 独立容器恢复演练 | `python3 scripts/smoke-setup.py` 在运行容器中执行 `easyapi backup` 与 `easyapi restore`，另起回环端口容器加载恢复目录和原密钥。实测无需重装、旧令牌返回 401、原管理员用原密码重新登录可读取发布的正文，随后返回原容器仍可刷新原会话。测试容器及卷已清理。 |
| 验证器及敏感操作 | `tests/auth_http/mfa.rs` 验证跨用户、同用户不同会话、过期、并发提交只签发一次、跨临时凭据的验证码重放、连续五次错误后跨重启限流、身份变化使挑战失效。验证已绑定用户不会因关闭站点绑定入口而退回纯密码；关闭敏感操作保护时校验当前管理员会话的授权及到期时间。 |
| 绑定恢复与容器重启 | 用新密钥绑定的合成账号做本地快照并恢复；确认正式因子仍能登录，旧临时登录凭据、待绑定记录及会话均不恢复。Docker 中用 Python 独立计算验证码，验证绑定前后的会话失效、服务重启后完成二次登录、同会话授权后关闭开关、解绑。邮件验证码、旧库因子转换和账号导出不在本项证据内。 |
| 验证器页面 | 修正测试定位并排除首次引导后，在移动端复现通行密钥卡片遮住绑定弹窗的“下一步”。仅将原绑定与解绑弹窗挂载至 `body`，不改样式或步骤。`scripts/check-setup-ui.cjs --mfa`（移动端管理员）及 `--mfa-user`（桌面普通用户）均实测通过：原页面绑定、二次登录、查看启用状态、解绑及退回登录页。设置开关使用 API 预置，未声称整页系统设置保存已可用。[桌面修复前](evidence/totp/before-desktop.png)、[修复后](evidence/totp/after-desktop.png)；[移动修复前](evidence/totp/before-mobile.png)、[修复后](evidence/totp/after-mobile.png)。均为空密码提示截图。 |
| 前端全量 Vitest | **未通过**。账号导出本轮最终运行 `pnpm --dir frontend test:run --maxWorkers=3 --minWorkers=1 --reporter=dot`：316 个文件中 56 个失败；2243 个测试中 2119 个通过、124 个失败，另报 7 个运行错误。先前一次为 55 个失败文件、122 个失败测试及 7 个运行错误，差异原因未确认。`useStepUp.spec.ts` 的 9 个测试通过。在固定上游未修改的前端对 `AccountsView.schedulerScore.spec.ts` 和 `AccountsView.sparkShadow.spec.ts` 单跑，共 15 项中 6 个同名用例也失败；此前另复现 `AffiliateView.spec.ts` 的一个断言，不把其余失败归咎于上游或豁免。 |

安装页截图：[原桌面](evidence/setup/before-desktop.png)、[现桌面](evidence/setup/after-desktop.png)、[原移动端](evidence/setup/before-mobile.png)、[现移动端](evidence/setup/after-mobile.png)。

此前验证器绑定弹窗修复后，前端类型检查和生产构建通过；其中验证器弹窗的定时器清理和登录弹窗专项共 7 个断言用例通过。全量 Vitest 的失败数相同不能证明各次失败原因相同。

**复现迁移测试：** 本机需有 Git、Go（仅用于独立生成合成旧验证器）、Docker、Python 3 和 Rust。先执行 `cargo build --locked --features legacy-postgres --bins`，再执行 `python3 scripts/smoke-legacy-users.py /path/to/EasySub2api`；检出必须含计划固定的 Git 对象。面板容器单独执行 `python3 scripts/smoke-setup.py`。构建 Vue 后，使用本机 Chrome 和 Playwright 运行 `node scripts/check-setup-ui.cjs --accounts`，在临时安装验证桌面、移动端及受保护导出。

全量 API 契约、旧用户激活及关联对账、各平台专用账号校验、影子账号、独立代理页导出、管理 Key 授权、邮件验证与第三方身份绑定、支付和计费一致性、SSE、压力测试、管理端远程备份及生产切流回退未验收。最终报告须在这些项目获得实测证据后出具。

## 2026-12-04 表格重新排序时的闪烁

本轮在独立 Docker 数据卷内使用合成数据。计划验证管理员渠道升降序、用户用量排序、普通用户个人 Key 排序，以及桌面和手机分组拖动保存。浏览器场景共 6 项，通过 6 项，待完成 0 项，完成率 100.0%。

| 模块与操作 | 预期 | 实测 | 状态 |
| --- | --- | --- | --- |
| 渠道定价，名称升序 | 请求等待时保留旧行与滚动位置，响应后按名称升序 | 18 行旧版出现 126 个骨架和顶部进度条，新版均消失。行节点仍连接，纵向位置一致，升序正确 | 通过 |
| 渠道定价，名称降序 | 同上，响应后反向排列 | 骨架数为 0，顶部进度条未出现，路由、行节点和滚动位置稳定，降序正确 | 通过 |
| 用户管理，用量列按今日排序 | 等待期间继续显示用户 | 启用用量列后触发排序，两行用户持续可用作展示，无骨架和顶部进度条。首次检查因测试账号默认隐藏用量列未运行到排序，启用后复测通过 | 通过 |
| 普通用户，个人 Key 表头排序 | 已有列表保留到请求结束 | 两行记录，排序等待期间无骨架及顶部进度条，响应后退出忙碌状态 | 通过 |
| 分组，1280 px 鼠标拖动 | 保存后列表与再次打开的弹窗采用新顺序 | 保存、回读与重开顺序一致 | 通过 |
| 分组，390 px 触摸拖动 | 手指拖动并保存后回读一致 | 保存、回读与重开顺序一致 | 通过 |

复现脚本见 [渠道排序检查](../scripts/check-table-sort-refresh.cjs) 和 [分组拖动检查](../scripts/check-group-sort.cjs)。[修正前](evidence/table-sort/before.png) · [修正后](evidence/table-sort/after.png)

DataTable 的 17 项和 UsersView 的 6 项组件测试均通过，前端类型检查通过。上游范围检查核对 98 个视图与 247 个组件，缺失或空文件 0 个，脚本因原有路由表和侧栏差异返回 1。本轮未逐页执行所有共享表格入口。下一轮全量回归继续覆盖其他页面及权限组合。

本地 18080 容器镜像为 117b66893034，健康检查通过。未新增数据库迁移，原数据卷和运行时卷继续挂载，上一镜像保留为 easyapi-local-launch-easyapi:before-table-sort-508b5f1c。项目交付 3/8，余 5，37.5%。Rust HTTP 注册 731/731，余 0，100.0%。全量 Docker 验收 0/2，余 2，0.0%。

## 2026-12-13 · v0.0.99 增量开发检查（本机）

本轮计划核对搜索、模型目录、模型归因和结算升级的编译与局部行为。仅用合成数据，未连接真实账号。以下 6 组检查已通过 5 组，余 1 组，83.3%。

| 范围和复现依据 | 预期 | 实际 | 状态 |
| --- | --- | --- | --- |
| Rust `cargo check --locked --lib`，首次与复测 | 编译成功 | 首次时钟 API 错误，第二次缺失 retry_after_cap，修正后第三次通过，142 个警告。此时尚未接入档位结算 | 通过 |
| 前端 `pnpm exec vitest run src/components/keys/__tests__/UseKeyModal.spec.ts src/composables/__tests__/useModelWhitelist.spec.ts` | 密钥示例及白名单识别模型 | 24/24 | 通过 |
| 前端 `pnpm exec vitest run src/components/admin/account/__tests__/*Fingerprint*` | 归因结果和批量时段表单符合预期 | 38/38 | 通过 |
| `src/modeltrace/tests.rs` 独立 Rust 测试包引用同一模块 | 上游 4 组样本结论一致，拒绝异常输入 | 2/2，三组接受、一组拒绝 | 通过 |
| `python3 scripts/check-astra-upgrade.py` | 新建及重开 0456 后升级，保留原价，4 项增量价格、外键和完整性正确 | 0457 首测与扩展至 0458 复测均 2/2，历史查询视图可读取新字段 | 通过 |
| `bash scripts/check-ui-scope.sh ../EasySub2api` | 视图组件齐全且入口无未审差异 | 98 个视图及 247 个组件无缺失，原有路由表和侧栏差异返回 1，需人工审查 | 失败 |

项目交付 3/8，余 5，37.5%。原基线 Rust HTTP 注册 731/731，余 0，100.0%。增量验收 0/10，余 10，0.0%。Docker 全量验收 0/2，余 2，0.0%。下一轮复核档位结算、归因暂停、重置券和协议差异，后续需做 Docker 功能回归与迁移恢复。0457 和 0458 只在临时库验证，实际部署前备份，回退需同步恢复旧库与镜像。

### v0.0.99 · 归因、模型及网关复测，0459 升级

本轮本机场景 12/12 通过，余 0，100.0%。Rust 测试首次编译出现 E0502，修正 Retry-After 测试闭包引用类型后复测。命令为 `cargo test --locked --lib -- astra63 responses_ws::astra retry_after_only provider_requests_translate decoded_limit_counts modeltrace::tests observed_tier_can_only tier_endpoint_must`。未包含后续重置券代码。

| 模块及计划 | 预期 | 实际 | 状态 |
| --- | --- | --- | --- |
| Astra 目录与请求 | 正确声明能力，保留输入，仅过滤目标模型 | 3/3 | 通过 |
| 档位及账户 | 自定义端点校验，观测档位只能降低计费 | 2/2 | 通过 |
| 限流和解压 | 429 取整与上限，跨帧累计体积 | 2/2 | 通过 |
| 搜索 | 服务商请求和结果映射 | 1/1 | 通过 |
| 归因 | 异常输入、四组上游评分对齐 | 2/2 | 通过 |
| `python3 scripts/check-astra-upgrade.py` | 空库和关闭重开 0456 升至 0459，历史价、视图字段、外键和完整性有效 | 2/2 | 通过 |

项目交付 3/8，余 5，37.5%。原基线 Rust HTTP 注册 731/731，余 0，100.0%。增量验收 0/10，余 10，0.0%。Docker 全量验收 0/2，余 2，0.0%。后续验证手动和自动重置、额度调度、协议兼容与前端。真实上游未测。0459 新增加密选券和冷却记录，回退需恢复升级前库及镜像。

### v0.0.99 · 账号配置组件复测

本轮在 `frontend` 目录验证档位端点判定、编辑弹窗的开关及表单提交。`pnpm exec vitest run src/components/account/__tests__/{openaiServiceTierBilling,EditAccountModal}.spec.ts` 首测 51/56，余 5，91.1%。5 项上游账单探测与费率同步开关在 jsdom 因 PointerEvent 构造器缺失失败。测试环境补充缺失的构造器，复测在原命令中加入 `openaiResetCredit` 文件，新增旧账号默认关闭及百分比往返 2 项，分母从 56 增至 58。编辑账号 38 项、档位工具 18 项、重置券 2 项全部通过，58/58，余 0，100.0%。`pnpm typecheck` 通过。尚需在 Docker 验证管理员新增、编辑、批量修改及普通用户权限，补桌面和移动版截图。

项目交付 3/8，余 5，37.5%。原基线 HTTP 注册 731/731，余 0，100.0%。增量验收 0/10，余 10，0.0%。Docker 验收 0/2，余 2，0.0%。

### v0.0.99 · 额度、重置券与调度复测

首次编译因 `tracing` 宏未引入而失败，改用本项目无敏感信息的诊断输出。执行 `cargo test --locked --lib -- openai_quota:: openai_quota_pause tier_endpoint_must scheduling_threshold::` 复测 14/14，余 0，100.0%。

| 计划与预期 | 实际 | 状态 |
| --- | --- | --- |
| 额度卡、用量窗口、最早选券与详情脱敏 | 正确处理缺失、部分详情、非目标券及主副窗口，4/4 | 通过 |
| 重置设置、兑换幂等与回执 | 旧账号关闭、父账号限制、过期窗口、选券及请求 ID 重试一致，3/3 | 通过 |
| 额度暂停及平台阈值 | 过期与缓存边界、显式阈值优先、历史窗口和身份冲突，6/6 | 通过 |
| 自定义档位端点 | 官方地址及无效协议无法启用，1/1 | 通过 |

项目交付 3/8，余 5，37.5%。原基线 HTTP 注册 731/731，余 0，100.0%。增量验收 0/10，余 10，0.0%。Docker 验收 0/2，余 2，0.0%。未实际消耗上游重置券。后续需模拟并发、冷却与上游超时，并验证 Antigravity 和 Chat / Responses 转换。

### v0.0.99 · Antigravity 与工具转换

本机执行 `cargo test --locked --lib -- antigravity_ bridge_ response_input:: chat::responses:: gemini::`。计划验证会话中途提示保持位置且工具结果在前，空计量帧保留前值且显式零生效，Chat 工具按 ID 分槽，截断时输出 incomplete，工具参数对象和相邻助手文本正确传递。对应新增 4 项全部通过，原有 20 项相关回归通过，合计 24/24，余 0，100.0%。仍需验证额度耗尽时的换号、渠道模型同步及真实传输路径。下一轮覆盖 Astra 分组上限和用量页面。

项目交付 3/8，余 5，37.5%。原基线 HTTP 注册 731/731，余 0，100.0%。增量验收 0/10，余 10，0.0%。Docker 验收 0/2，余 2，0.0%。

### v0.0.99 · 用量界面及导出

`cd frontend && pnpm exec vitest run src/views/{user,admin}/__tests__/UsageView.spec.ts` 首测 25/26，余 1，96.2%。新增用户名后原测试按旧列号读取模型列，断言失败。参照上游改为按表头定位，增加用户名与两项具体图片费用断言。复测管理员 14/14、用户 12/12，合计 26/26，余 0，100.0%。前端类型检查通过。还需浏览器检查弱网下的请求顺序和导出下载。

项目交付 3/8，余 5，37.5%。原基线 HTTP 注册 731/731，余 0，100.0%。增量验收 0/10，余 10，0.0%。Docker 验收 0/2，余 2，0.0%。下一轮检查 Astra 上限、流式错误和会话转发。

### 2026-12-14 · Astra 强度和计量

本机 `cargo test --locked --lib -- responses_ws::astra responses_ws::effort groups::reasoning responses_ws::paid::` 通过 14/14，余 0，100.0%。验证旧型号 max 到 xhigh 的精确匹配、未知后缀不误判、配置历史只处理当前有效项、persistent 按上限降级或拒绝、抽样参数过滤和原有计量及重放。尚需验证别名端到端分组转发和账务恢复。

项目交付 3/8，余 5，37.5%。原基线 HTTP 注册 731/731，余 0，100.0%。增量验收 0/10，余 10，0.0%。Docker 验收 0/2，余 2，0.0%。下一轮验证失败响应脱敏、工具历史及传输适配。

### 2026-12-14 · 会话隐私与错误透传

首测因 Chat 会话头引用 `Protocol` 的路径错误没有编译通过。修正模块路径后执行 `cargo test --locked --lib -- failed_response_scrubs chat_replay_preserves http::buffered http::stream::terminal chat_bridge::cache`，9/9 通过，余 0，100.0%。失败事件仅移除私有审核详情，原有签名和工具 ID 保留，跨密钥缓存隔离，缓冲及流终态按顺序保留。仍需真实传输回归。下一轮检查多模态、思考计量和额度自动恢复。

项目交付 3/8，余 5，37.5%。原基线 HTTP 注册 731/731，余 0，100.0%。增量验收 0/10，余 10，0.0%。Docker 验收 0/2，余 2，0.0%。

### 2026-12-14 · 前端范围核查与首次隔离构建

- `bash scripts/check-ui-scope.sh ../EasySub2api` 退出 1，98 个上游视图和 247 个组件全部存在，文件覆盖 345/345，余 0，100.0%。人工复核 2/2，余 0，100.0%。与 v0.0.89 的 `router/index.ts` 差异是已有模型广场设置使用独立视图，路径延续。`AppSidebar.vue` 两处按钮改用 LiquidButton，功能开关文件无差异。仍须浏览器验证。
- 测试使用临时 Dockerfile，仅给 Rust 构建设置 `CARGO_BUILD_JOBS=1 CARGO_PROFILE_RELEASE_OPT_LEVEL=0 CARGO_PROFILE_RELEASE_CODEGEN_UNITS=256`。`docker build --target build` 编译应用库时内存不足，`docker build --target web` 成功，首轮 1/2，余 1，50.0%。下一轮错开前后端构建，重试完整镜像。未改变 Docker 资源设置或项目生产 Dockerfile。

项目交付 3/8，余 5，37.5%。原基线 HTTP 注册 731/731，余 0，100.0%。增量验收 0/10，余 10，0.0%。Docker 验收 0/2，余 2，0.0%。

### 2026-12-14 · 调度和兑换锁复测

`cargo test --locked --lib -- openai_quota:: openai_quota_pause scheduling_threshold::` 首次因新辅助函数的数据库错误类型不匹配编译失败。统一返回 `sqlx::Result` 后复测 14/14 通过，余 0，100.0%。相较前轮移除无关的档位端点检查，加入仅含绝对重置时间的窗口。验证全局阈值触发但余额未知时只拒绝本次调度、有余额时放行、过期窗口、兑换互斥及重试幂等。确认消费后即使恢复失败也执行释放，结果不明仍沿用原请求 ID。恢复失败的模拟上游联测待做。

项目交付 3/8，余 5，37.5%。原基线 HTTP 注册 731/731，余 0，100.0%。增量验收 0/10，余 10，0.0%。Docker 验收 0/2，余 2，0.0%。下一轮验证协议和计费并发恢复。

### 2026-12-14 · 多模态和推理复测

`cargo test --locked --lib -- image_sources_survive thinking_budget_only thinking_counts_are anthropic_chat:: provider_messages::` 通过 7/7，余 0，100.0%。用户与工具结果内 URL、Base64 图片均保留，推理预算不足时输出上限补 1000，思考量限制在输出总数以内，稀疏事件、工具配对、严格计量正常。范围只涉及兼容协议。

错开前端构建后完整本地 Docker 镜像重试 0/1，余 1，0.0%。4 GB 引擎上编译主库仍被 SIGKILL。下一轮在主机使用同版本 Rust 1.91.1 交叉编译 Linux arm64 程序，镜像沿用项目运行阶段和已构建的前端。

项目交付 3/8，余 5，37.5%。原基线 HTTP 注册 731/731，余 0，100.0%。增量验收 0/10，余 10，0.0%。Docker 验收 0/2，余 2，0.0%。

### 2026-12-14 · Linux 打包与 Docker 账号权限复测

计划使用匿名卷、随机合成账号和回环端口验证增量。沿用上轮的 Linux arm64 目标。主机 Homebrew 编译器与官方目标标准库不匹配，首次构建 E0514，0/1，余 1，0.0%。改用同一官方 Rust 1.91.1 编译器和标准库后链接缺 `_Unwind_*`，0/1，余 1，0.0%。使用固定构建镜像的 libgcc_s、OpenSSL 与 Zig 链接，`cargo build --locked --release --bin easyapi --target aarch64-unknown-linux-gnu` 通过。为降低内存使用设置 3 个作业、opt-level 0、256 个代码生成单元。沿用项目 web 和 Debian 运行阶段打包通过，合计 2/2，余 0，100.0%。生产 Dockerfile 与引擎配置未变。测试镜像不用于性能比较。

`node scripts/check-v99-accounts.cjs easyapi-99-check:local` 首轮健康等待 15 秒不足，0/6，余 6，0.0%。仅将检查最长等待延长至约 60 秒后，第二轮 2/6，余 4，33.3%。跨组账号按既有隐私约定隐藏存在性，实际 404。修正该项预期，其他缺权限仍要求 403。第三轮 6/6，余 0，100.0%。加入额度共享、Astra 入口与脱敏修改后重新编译、打包，第四轮相同 6/6 通过，余 0，100.0%。复测不累计。

| 操作及预期 | 实际 | 状态 |
| --- | --- | --- |
| 搜索测试区分权限和缺少引擎 | 会员 403，管理员 400 并显示安全摘要 | 通过 |
| 账号配置受端点和类型限制 | 自定义端点保存成功，官方 API Key 设置降档例外和非 OAuth 自动用券均拒绝 | 通过 |
| 登录资料只写且隔离 | 写入后响应不含值，越组 404，越权 403，4097 字节 400 | 通过 |
| 模型归因读取授权 | 现状、历史与计划均 no-store，跨组和普通用户不可读 | 通过 |
| 计划写入不授予手动执行 | 时区、起止小时和每日次数一致，手动启动 403 | 通过 |
| 端点变更清理无效开关 | 切回官方端点后例外消失 | 通过 |

项目交付 3/8，余 5，37.5%。原基线 HTTP 注册 731/731，余 0，100.0%。增量整组验收 2/10，余 8，20.0%。Docker 全量验收 0/2，余 2，0.0%。下一轮检查界面与计费链路。

### 2026-12-14 · 浏览器页面和余额结算

- `node scripts/check-v99-pages.cjs easyapi-99-check:local <旧版前端产物目录>` 在相同新后端和隔离空库中依次测试 12 月 4 日的本地前端产物与新页面。旧版桌面通过，移动卡片没有表格行，首次 1/4，余 3，25.0%。改用移动端全选后 4/4 通过，余 0，100.0%。管理员批量编辑、归因弹窗、管理员及会员用量入口在 1280 与 390 像素上均可操作。[旧批量编辑](evidence/v99/billing-before-1280.png) · [新批量编辑](evidence/v99/billing-after-1280.png) · [移动归因](evidence/v99/attribution-after-390.png) · [用量页](evidence/v99/admin-usage-after-390.png)。未实测外部下载。
- `RUST_MIN_STACK=33554432 cargo test --locked --test auth_http -- --test-threads=1 rejected_fields_retry_one_receipt web_search::provider_settings` 验证搜索配置安全返回与档位降价。首轮未加大栈，栈溢出且缓存头断言失败，0/2，余 2，0.0%。加大栈后 0/2，余 2，0.0%，预建用户的合成库按旧库拒绝原生调度。按实际响应验证 200 及 Cache-Control 中的 no-store 后 1/2，余 1，50.0%。测试库显式声明已启用原生调度后，非定点余额触发 500，1/2，余 1，50.0%。将合成余额改为八位定点后 2/2 通过，余 0，100.0%。请求 priority 经 default 降档，实际费用 0.00001200。多次修复后仅一笔扣费，验证原请求、上游报告、结算档位和防篡改，并发恢复不重复入账。生产安装校验和账务校验保持原样。

项目交付 3/8，余 5，37.5%。原基线 HTTP 注册 731/731，余 0，100.0%。增量整组验收 2/10，余 8，20.0%。Docker 全量验收 0/2，余 2，0.0%。下一轮核实额度探测和错误契约。

### 2026-12-14 · 并发探测与协议复测

- `cargo test --locked --lib -- credit_probes_share scoped_snapshot gemini_sdk_comment provider_quota_combines openai_quota:: scheduling_threshold::` 首次共享探测器缺少 Clone，未编译，0/16，余 16，0.0%。改用 Arc 共享后 16/16 通过，余 0，100.0%。相同凭证复用请求，凭证变化不复用。检查选券过期顺序、旧余额格式、冷却重试、所有者脱敏、Antigravity 使用率 62.5% 和 SDK 注释版本边界。
- `cargo test --locked --lib -- astra_ recovery_forwards opencode_agent retry_after failed_response_scrubs http::repair::` 通过 11/11，余 0，100.0%。HTTP 接纳有效 configuration_update，拒绝夹带未计量内容。匹配最终模型过滤采样参数，限制最后有效推理选项，错误仅公开安全参数路径。OpenCode 版本号无效时回退，429 向上取整并封顶。
- `cd frontend && pnpm exec vitest run src/views/admin/__tests__/SettingsView.spec.ts -t 'persists separate reward'` 通过 1/1，余 0，100.0%。邀请人、受邀人独立加载并保存积分和有效期，含零值和小数。其余 43 项不计入该轮。

项目交付 3/8，余 5，37.5%。原基线 HTTP 注册 731/731，余 0，100.0%。增量整组验收 2/10，余 8，20.0%。Docker 全量验收 0/2，余 2，0.0%。下一轮核实冷却返回、Chat 推理别名和设置页。

### 2026-12-14 · 冷却、批量归因及移动设置边界

- 扩展前一轮 `rejected_fields_retry_one_receipt`，将合成账号置于 900 秒冷却。首次 1/2，余 1，50.0%。网关正确返回 503、`Retry-After: 300` 且未接触上游。紧接的计费请求触发测试用户每分钟 1 次限制，得到 429。将限额设置移到冷却检查之后，保留每次计费的 RPM 断言。复测加上旧归因快照导入，分母增至 3。
- `docker build --target web -t easyapi-99-check:web .` 通过 1/1，余 0，100.0%。`scripts/check-v99-pages.cjs` 增加双方邀请奖励编辑与批量启用计划。模拟两个账号的模型目录与保存接口，一条成功一条失败，成功项清除，桌面失败项仍选中。旧、新两种前端各测 1280/390 像素，操作通过 4/4，余 0，100.0%。截图检查新页面 1/2，余 1，50.0%。390 像素时内容区宽 366，面板宽 458，奖励输入框右侧被裁切。下一轮限制面板宽度和网格最小值，加入四个输入框边界断言。[桌面](evidence/v99/rewards-after-1280.png) · [移动旧版](evidence/v99/rewards-before-390.png)。
- `RUST_MIN_STACK=33554432 cargo test --locked --lib -- --test-threads=2` 首次构建缺少增量缓存依赖图目录，构建 0/1，余 1，0.0%，测试未运行。继续按原命令重试。

项目交付 3/8，余 5，37.5%。原基线 HTTP 注册 731/731，余 0，100.0%。增量整组验收 2/10，余 8，20.0%。Docker 全量验收 0/2，余 2，0.0%。

### 2026-12-14 · v0.0.99 定向复测与扩展回归

- 复测邀请设置。修复面板最小宽度和移动端网格后，使用 `node scripts/check-v99-pages.cjs easyapi-99-check:local` 仅测新版两个视口。4 个奖励控件均未越界，批量归因成功与失败分开显示，管理员和会员使用记录可访问。通过 2/2，余 0，100.0%。新后端打包后相同 2/2 通过，不重复累计。[手机修复后](evidence/v99/rewards-after-390.png) · [桌面](evidence/v99/rewards-after-1280.png)。`pnpm typecheck` 通过 1/1，余 0，100.0%。重新构建前端和 Linux arm64 服务，Docker 账号权限 6/6 通过，余 0，100.0%。
- 前端范围脚本保留原默认值，增加显式 `v0.0.99` 参数。`bash scripts/check-ui-scope.sh ../EasySub2api` 原版 345/345，余 0，100.0%。追加 `v0.0.99` 检查 98 个视图和 249 个组件，347/347，余 0，100.0%。两次因路由和侧栏人工核查标记退出 1。这两个文件在上游两版间无差异，前轮确认的本地调整继续保留，人工复核 2/2，余 0，100.0%。
- `python3 scripts/check-astra-upgrade.py` 复测 2/2，余 0，100.0%，检查全新库、0456 重开升级、历史价格与完整性。
- Rust 增量专项 53/53 通过，余 0，100.0%。同一 lib 测试产物按下列过滤条件执行，覆盖归因评分参考值与调度、Astra、档位与余额、限流、兼容 Chat 的双向推理别名、Antigravity 提示和使用率等。复现命令如下。

```sh
RUST_MIN_STACK=33554432 cargo test --locked --lib -- --test-threads=2 astra retry_after raw_chat_aliases modeltrace:: openai_quota:: scheduling_threshold:: fingerprint::schedule:: scoped_snapshot service_tier fast_policy:: credit_probes_share gemini_sdk_comment provider_quota_combines decoded_limit recovery_forwards opencode_agent failed_response_scrubs image_sources_survive thinking_budget_only thinking_counts_are openai_quota_pause antigravity::request:: gemini_models::stream:: chat::responses::stream:: response_input::
```

- `RUST_MIN_STACK=33554432 cargo test --locked --test auth_http -- --test-threads=1 rejected_fields_retry_one_receipt web_search::provider_settings original_account_modal_reads_imported_snapshot` 通过 3/3，余 0，100.0%。首次 429 的场景拆分后，冷却 503 仍返回 300 秒，无上游调用，后续档位降价和中断恢复通过。导入过期的归因记录后状态归为中断，隐藏私有字段并拒绝普通会员查看。搜索配置编辑保留原凭据、顺序与额度。
- 原命令重跑 Rust 全库 614/639 通过，余 25，96.1%。以下记录 25 项首次失败，均未作跳过处理。包含当前管理视图排除的平台、代理测试建表、登录会话、邮件模板字段、分组汇总默认数据和退款样本缺少用户角色。下一轮复测可独立修正的模板及合成样本，并核实身份回调。

<details><summary>完整失败项和首次失败位置</summary>

- `accounts::claude_reset::credits::tests::only_the_active_next_grant_contributes_to_available_count` · `src/accounts/claude_reset/credits.rs:125:9`
- `accounts::claude_usage::tests::active_sample_updates_passive_windows_only_for_its_observation_and_binding` · `src/accounts/claude_usage/mod.rs:235:67`
- `accounts::dispatch::anthropic_oauth::tests::native_selection_uses_grant_and_account_cache_policy_for_both_endpoints` · `src/accounts/dispatch/anthropic_oauth.rs:241:75`
- `accounts::fingerprint::jobs::wire::tests::oauth_accounts_prepare_native_samples_from_the_saved_catalog_id` · `src/accounts/fingerprint/jobs/wire.rs:505:18`
- `accounts::gemini_oauth::tier_refresh::tests::quota_writeback_rechecks_the_original_proxy_and_operator` · `src/accounts/gemini_oauth/tier_refresh.rs:266:18`
- `accounts::grok_quota::free::tests::search_selection_reads_imported_usage_and_recovers_after_it_leaves_the_window` · `src/accounts/grok_quota/free.rs:224:10`
- `accounts::ollama::scheduler::tests::due_selection_uses_group_activity_and_requires_a_session_and_opt_in` · `src/accounts/ollama/scheduler/tests.rs:111:5`
- `accounts::ollama::scheduler::tests::usage_configuration_does_not_exclude_accounts_from_paid_http_selection` · `src/accounts/ollama/scheduler/tests.rs:286:6`
- `accounts::ollama::tests::group_edits_roll_back_together_and_rotation_detaches_the_changed_account` · `src/accounts/ollama/tests.rs:151:5`
- `accounts::ollama::scheduler::tests::scheduled_failure_updates_siblings_then_waits_for_new_model_traffic` · `src/accounts/ollama/scheduler/tests.rs:219:6`
- `accounts::opencode::usage::scheduler::tests::scheduler_filters_before_limit_and_includes_activity_from_inactive_siblings` · `src/accounts/opencode/usage/scheduler/tests.rs:141:5`
- `accounts::proxy_change::tests::invalidation_is_scoped_to_populated_snapshots_and_queues_sorted_chunks_atomically` · `src/accounts/proxy_change.rs:131:9`
- `accounts::opencode::usage::scheduler::tests::due_worker_writes_one_group_failure_via_its_proxy_and_waits_for_new_activity` · `src/accounts/opencode/usage/scheduler/tests.rs:235:6`
- `accounts::proxy_selection::tests::automatic_proxy_selection_observes_active_bindings_and_ignores_expired_proxies` · `src/accounts/proxy_selection.rs:111:9`
- `accounts::recovery::tests::usage_recovery_preserves_limits_and_skips_a_replaced_envelope` · `src/accounts/recovery.rs:305:9`
- `auth::email_oauth::callback::tests::verified_email_first_bind_is_atomic_and_owner_specific` · `src/auth/email_oauth/callback.rs:650:9`
- `auth::wechat_oauth::pending::tests::choice_is_repeatable_and_bound_login_requires_original_owner_and_browser` · `src/auth/wechat_oauth/pending.rs:905:9`
- `settings::unsubscribe::tests::legacy_links_verify_after_reopen_and_only_disable_the_signed_event` · `src/settings/mail_templates.rs:46:10`
- `usage_history::admin::group_summary::rollup::tests::group_days_follow_receipt_dates_across_missing_and_repeated_midnights` · `src/usage_history/admin/group_summary/rollup.rs:367:13`
- `user_directory::payment_orders::imported_refund::tests::lost_first_reply_retains_points_and_retries_the_original_request` · `src/user_directory/payment_orders/imported_refund.rs:768:10`
- `user_directory::payment_orders::imported_refund::tests::reserved_refund_without_trade_number_releases_hold_once` · `src/user_directory/payment_orders/imported_refund.rs:768:10`
- `user_directory::payment_orders::imported_refund::tests::saved_terminal_receipt_survives_order_update_failure_and_restart` · `src/user_directory/payment_orders/imported_refund.rs:982:10`
- `user_directory::payment_orders::notice::tests::recharge_uses_saved_template_and_skips_imported_delivery` · `library/std/src/sync/lazy_lock.rs:407:5`
- `user_directory::payment_orders::notice::tests::subscription_template_uses_active_term_and_local_time` · `library/std/src/sync/lazy_lock.rs:407:5`
- `user_directory::payment_orders::ticket_refund::dispatch::tests::terminal_receipt_survives_interrupted_local_settlement` · `src/user_directory/payment_orders/ticket_refund/dispatch.rs:443:10`

</details>

项目交付 3/8，余 5，37.5%。原基线 HTTP 注册 731/731，余 0，100.0%。增量验收 9/10，余 1，90.0%，待发布核对。Docker 全量验收 0/2，余 2，0.0%。

### 2026-12-14 · 扩展失败复测和增量发布核对

复测上轮失败中的 12 项，并保留 2 个同模块对照场景，合计 14 项。命令如下。

```sh
RUST_MIN_STACK=33554432 cargo test --locked --lib -- --test-threads=2 legacy_links_verify recharge_uses_saved_template subscription_template_uses imported_refund::tests:: terminal_receipt_survives_interrupted automatic_proxy_selection_observes invalidation_is_scoped_to_populated_snapshots group_days_follow verified_email_first_bind choice_is_repeatable_and_bound_login
```

- 首轮 8/14 通过，余 6，57.1%。修正内置模板 `HTML` 字段映射并接受 `Html`，退订、充值及订阅通知恢复。代理测试补齐管理视图，在保留平台上验证 501 个账号分批和事务回滚。退款样本补齐用户角色，工单退款中断恢复通过。仍有 3 项导入退款、默认组、微信和邮箱回调失败。分组测试最初使用文本删除时间，被 STRICT 整型列拒绝。
- 二轮 13/14 通过，余 1，92.9%。导入退款样本按实际存储使用八位定点，覆盖无交易号释放、响应丢失重试和终态恢复。汇总断言保留安装默认组并验证零消费，两个夏令时边界通过。按迁移 0002 核对启用 TOTP 后旧会话撤销，挑战阶段没有新会话。业务端没有放宽登录及账务约束。邮箱 OAuth 归属冲突消除后的两个并发首次绑定未能同时成功，仍失败。
- 全库按测试名去重，本轮使首次失败中的 11 项通过，累计 625/639，余 14，97.8%。这是首次全量与定向复测合计。其余 13 项涉及旧平台账号、Ollama 兼容端点和历史调度样本，仍需分别核实。未重新开启退休平台。完整剩余项如下。

- `accounts::claude_reset::credits::tests::only_the_active_next_grant_contributes_to_available_count`
- `accounts::claude_usage::tests::active_sample_updates_passive_windows_only_for_its_observation_and_binding`
- `accounts::dispatch::anthropic_oauth::tests::native_selection_uses_grant_and_account_cache_policy_for_both_endpoints`
- `accounts::fingerprint::jobs::wire::tests::oauth_accounts_prepare_native_samples_from_the_saved_catalog_id`
- `accounts::gemini_oauth::tier_refresh::tests::quota_writeback_rechecks_the_original_proxy_and_operator`
- `accounts::grok_quota::free::tests::search_selection_reads_imported_usage_and_recovers_after_it_leaves_the_window`
- `accounts::ollama::scheduler::tests::due_selection_uses_group_activity_and_requires_a_session_and_opt_in`
- `accounts::ollama::scheduler::tests::scheduled_failure_updates_siblings_then_waits_for_new_model_traffic`
- `accounts::ollama::scheduler::tests::usage_configuration_does_not_exclude_accounts_from_paid_http_selection`
- `accounts::ollama::tests::group_edits_roll_back_together_and_rotation_detaches_the_changed_account`
- `accounts::opencode::usage::scheduler::tests::due_worker_writes_one_group_failure_via_its_proxy_and_waits_for_new_activity`
- `accounts::opencode::usage::scheduler::tests::scheduler_filters_before_limit_and_includes_activity_from_inactive_siblings`
- `accounts::recovery::tests::usage_recovery_preserves_limits_and_skips_a_replaced_envelope`
- `auth::email_oauth::callback::tests::verified_email_first_bind_is_atomic_and_owner_specific`

最终 Linux arm64 镜像 `easyapi-99-check:local`（摘要前缀 `327de219ec2e`）使用相同交叉编译与 Docker 打包流程。`node scripts/check-v99-accounts.cjs easyapi-99-check:local` 在原 6 项上增加管理员双语邮件模板目录与会员拒绝，7/7 通过，余 0，100.0%。`node --check`、`bash -n` 与本轮变更文件 `rustfmt --check` 均通过。匿名测试容器已清理，未替换现有部署。发布核对只覆盖本地测试镜像、页面、固定版本和升级路径。

本次增量十组的代码落点及定向检查 10/10，余 0，100.0%。外部真实模型调用、Live 设备、真实余额扣款、重置券兑换、供应商限流切换与生产库恢复未测。批量计划部分失败用浏览器模拟，权限与计划读写用 Docker 实际接口。剩余 14 项继续按未通过记录，当前结果不支持全量上线结论。下一轮优先隔离邮箱首次绑定和 OpenAI 兼容端点回归，再做全功能及迁移恢复验收。

项目交付 3/8，余 5，37.5%。原基线 HTTP 注册 731/731，余 0，100.0%。Docker 全量验收 0/2，余 2，0.0%。

## 2026-12-15 v0.0.101 增量核对

固定 `773983343..37d52a216`。本轮分五组，以实现与对应定向验证均完成计数。分母独立于上轮 v0.0.99 的十组。项目交付 3/8，余 5，37.5%。后端 HTTP 注册 731/731，余 0，100.0%，本轮无新路径。Docker 全量验收 0/2，余 2，0.0%。剩余为完整重构收尾、功能回归、迁移恢复及两份最终报告。

|轮次和范围|计划与预期|实际结果和复现|
|---|---|---|
|前端类型|检查新字段、开关和组件类型|`cd frontend && pnpm typecheck` 通过，1/1，余 0，100.0%|
|前端首测|检查账号新建、编辑、批量设置，权限选择、分组倍率、首页优惠|首次仅指定 maxWorkers 与默认最小线程数冲突，未执行。指定 `--minWorkers=1 --maxWorkers=2` 后 113/139 通过，余 26，81.3%。账号测试未匹配本地平台文案及开关，首页选择器沿用了上游样式名|
|前端复测|按本地翻译键选择平台，非 OpenAI 样本换为受支持的 DeepSeek，挂载 Vue 开关桩并按本地类名核对公式|`cd frontend && pnpm exec vitest run --minWorkers=1 --maxWorkers=2 CreateAccountModal.spec.ts EditAccountModal.spec.ts BulkEditAccountModal.spec.ts GroupLevelRatesModal.spec.ts AdminAccessKeysSettings.spec.ts UserDashboardDynamicRateOffer.spec.ts`，6 文件 139/139 通过，余 0，100.0%。替代上次结果|
|界面范围|核对视图和组件是否保留，检查菜单和开关|`bash scripts/check-ui-scope.sh ../EasySub2api v0.0.101` 返回 1，文件存在 347/347，余 0，100.0%。人工核对两处原有差异为模型广场独立设置页和侧栏 LiquidButton，未改导航|
|编译首轮|构建并运行 Rust 定向测试和前端 Docker 阶段|本机交换空间压力大，中止主机 `cargo test --locked --lib` 编译及 Docker web 构建，均未计通过。改用串行 Rust Linux 构建及主机 Vite 构建后装入隔离镜像|
|Rust 编译与复测|完整服务在 ARM64 Linux 下可启动|首轮工具名派生有 E0502 借用冲突，改为延迟求值后，Rust 1.91.1 执行 `CARGO_PROFILE_RELEASE_OPT_LEVEL=0 cargo build --locked --release --bin easyapi --target aarch64-unknown-linux-gnu` 通过。142 条警告，未按零警告验收。主机第二次测试编译持续停滞，停止该进程，转用 Linux 测试二进制|
|Rust 隔离检查|验证 Codex 混合结果、等价转换、脱敏及分段计费|抽取源函数、替代无关依赖后 6/6 通过，余 0，100.0%。仅为辅助检查，正式工程测试见后续轮次|
|Docker 首测|批量严格模式、登录资料权限及首页可见性|3/3 通过，余 0，100.0%。检查默认关闭、enforce/off、非法值不改状态。独立读取权限允许同组读取且 no-store，越组 404，普通用户及未授予读取权限的密钥 403，只读密钥无法写入。首页仅列可访问分组|
|Docker 增加 Key 计费|对比两条重叠优惠，预期实际倍率 0.65|3/4 通过，余 1，75.0%。测试组未指定分组倍率，实际为零。显式设置基础倍率 1 后复测 4/4 通过，余 0，100.0%。用户倍率 0.8 时选 0.5 × 0.8，用户倍率 1.5 时选不叠加的 0.65。Key 显示等级倍率 1.5、实际用户倍率 1、最终倍率 0.65|
|Docker 浏览器|1280 与 390 像素，管理员批量编辑及普通用户首页|旧界面 2/2 通过。新界面首轮点击紧贴的复选框超时，改用标签复测 2/2 通过。与 API 合计 6/6，余 0，100.0%。检查手机截图后改用分行的两个 LiquidSwitch，最终复测见下轮|

## 2026-12-15 v0.0.102 增量复测

远端新增模型专属优惠，累计范围从 5 组增加至 6 组。对比 `773983343..9b2d6c796`，前端用例增加模型候选、候选加载失败及同组多条展示，Docker 增加一组模型规则接口验证。重复场景只取最后一次结果。

|轮次和范围|计划与预期|实际结果和复现|
|---|---|---|
|Rust 服务|请求模型参与分组排序、利润限制、价格冻结和结算|沿用上轮交叉编译命令，1/1 通过，余 0，100.0%。保留 142 条警告|
|前端组件和类型|用上轮六个文件复测，并覆盖模型选择与分行开关|首测 Vitest 142/142 通过，类型检查 0/1，Vue 模板内的事件参数类型导致 TS1005。将回调移入 script 后 `pnpm typecheck` 1/1 和 Vitest 142/142 均通过，余 0，100.0%|
|页面范围|`bash scripts/check-ui-scope.sh ../EasySub2api v0.0.102`|98 个视图及 249 个组件齐全，347/347，余 0，100.0%。脚本退出码 1，仍为路由和侧栏两处既有差异，需保留原有本地设计|
|Rust 工程定向测试|验证模型精确匹配、个人额度耗尽、冻结价格、跨窗口规则、Codex 变换和分段结算|`cargo test --release --locked --target aarch64-unknown-linux-gnu --lib --no-run -j 2`，将测试程序挂入本轮镜像，用 `--network none`、`RUST_MIN_STACK=33554432` 和 `--test-threads=1 integrity dynamic http::oauth groups::rates` 执行，15/15 通过，余 0，100.0%。另有 628 项被筛掉。专属系数 0.7 优先于默认 0.2，额度耗尽后回退默认，之前的价格快照未变|
|Docker 构建与接口|Vite 静态文件和 Linux 服务打入 Dockerfile 的 Debian 运行阶段，以临时数据卷启动|`pnpm exec vite build` 有组件库 use client 警告，构建成功。`node scripts/check-v101.cjs easyapi-102-check:local` 的 5/5 接口场景通过，余 0，100.0%。复验上轮四组，另验证模型别名去空白、同范围去重、默认分组倍率不受影响。包含通配符、内嵌换行、超长的模型 ID 均被拒，旧规则保留。非法配置沿用当前分组更新的 HTTP 500 错误映射|
|Docker 浏览器首测及复测|管理员操作两个独立开关，普通用户查看优惠范围及无横向溢出|首轮选择器命中隐藏的 checkbox，点击超时，含接口 5/7，余 2，71.4%。按无障碍角色和标题定位实际开关后 7/7 通过，余 0，100.0%。首次手机截图受图表后加载影响，增加等待与可见位置断言后再次 7/7 通过。设置 `CHROME_BIN` 和 Playwright 模块路径，执行 `node scripts/check-v101.cjs easyapi-102-check:local <旧版静态目录绝对路径>`。对照用 v0.0.99 前端与合成样本，新界面额外提供模型专属规则。[桌面与手机对照](page-inventory.md)不重复计数|
|格式与脚本|核对改动范围|`rustfmt --edition 2024 --config skip_children=true --check` 检查改动的 Rust 文件，`node --check scripts/check-v101.cjs` 检查脚本，均通过，2/2，余 0，100.0%|

本轮增量 6/6，余 0，100.0%。项目交付 3/8，余 5，37.5%。HTTP 注册沿用 731/731，余 0，100.0%。Docker 全量验收 0/2，余 2，0.0%。本轮使用本地隔离镜像 `easyapi-102-check:local`，未替换常驻实例，无数据库升级。下一轮待验证真实 OpenAI HTTP 及 WS 切换模型、影子父账号跨组、并发和中断扣费，补跑 `auth_http`、`legacy-postgres` 迁移工具及全量回归和恢复演练，汇总迁移和测试报告。OpenAI Live 真实联测未测（跳过），缺少外部账号与设备证明条件。

## 2026-12-15 v0.0.103 目标模型优惠

比较 `9b2d6c796..895bbb145`。隔离镜像 `easyapi-103-check:local`，Linux ARM64，调试用 release 配置关闭优化，前端以本轮 Vite 输出构建，Docker 临时卷和合成数据。项目交付 3/8，余 5，37.5%。HTTP 注册历史统计 731/731，余 0，100.0%。Docker 全量验收 0/2，余 2，0.0%。以下统计只覆盖本轮范围，同项复测只计一次。

|模块和场景|计划与预期|实际结果与复现依据|
|---|---|---|
|Rust 构建和模型选择|冻结各范围可用规则，验证一次映射、规则变更、额度、非叠加倍率、未命中及历史价格|首测 10/10，余 0，100.0%。补未分组原价路径、最终范围查询及 Live 选择函数后重新构建。最终 11/11，余 0，100.0%，新增一项 Live 单测，另有 634 项被过滤。`cargo test --release --locked --target aarch64-unknown-linux-gnu --lib --no-run -j 2`，测试程序挂入镜像，`--network none`、`RUST_MIN_STACK=33554432`、`--test-threads=1 dynamic groups::rates group_forwarding gateway::live::request gateway::profit`。服务编译成功，有 143 条警告，其中新增 Live 费率函数缺少生产调用。|
|分组弹窗和用户首页|旧值保护、候选加载失败、优惠展示、类型和构建|`cd frontend` 后执行 `pnpm exec vitest run --minWorkers=1 --maxWorkers=2 GroupLevelRatesModal.spec.ts UserDashboardDynamicRateOffer.spec.ts`，20/20 通过，余 0，100.0%。`pnpm typecheck` 与 `pnpm exec vite build` 2/2 通过，余 0，100.0%，保留依赖的 use client 警告。|
|页面范围|核对视图、组件、路由与侧栏|`bash scripts/check-ui-scope.sh ../EasySub2api v0.0.103` 退出 1。98 个视图和 249 个组件均存在，347/347，余 0，100.0%。已人工核对既有的模型广场独立设置路由、LiquidButton 侧栏两处差异，2/2，余 0，100.0%。|
|Docker 分组候选和权限|分组转发、渠道映射、账号映射、compact、复合前缀、默认查询保留别名、普通用户和限定管理 Key|`node scripts/check-v103.cjs easyapi-103-check:local` 3/3 通过，余 0，100.0%。动态查询忽略伪造平台，默认查询仍含别名。普通用户 403，越组 404。|
|Docker 桌面和手机|管理员旧别名重选、保存并读回，验证普通用户不能直达|首轮对照桌面通过，手机脚本按表格定位超时，1/2，余 1，50.0%。增加移动卡片定位后，旧版和新版两个宽度均通过，2/2，余 0，100.0%。设置 `CHROME_BIN` 和 Playwright 模块路径后执行 `node scripts/check-v103.cjs easyapi-103-check:local easyapi-102-check:local`。最终镜像再跑新界面及上述接口 5/5 通过，余 0，100.0%。[前后截图](page-inventory.md)。|
|Docker 旧功能回归|批量严格模式、登录资料读权限、优惠可见性、叠加倍率与 Key 账单、规则更新|`node scripts/check-v101.cjs easyapi-103-check:local` 5/5 通过，余 0，100.0%。|
|Docker HTTP 和 WS 计费|合成上游检查线上的目标名，客户端仍看见请求名。三轮同连接 WS 与一笔 HTTP，逐笔核对规则、实际倍率、钱包与 Key|首轮临时用户无运行目录写入权限，后续启动等待不足。改用临时运行目录和较长健康检查。未优化二进制 HTTP 请求中断，在测试容器增加线程栈后完成请求，合成上游仍等待池化连接退出，以上均计 0/1，余 1，0.0%。关闭夹具的保留连接后 `python3 scripts/smoke-realtime.py --turns --mapped-rates --image easyapi-103-check:local --node-image node:24-bookworm-slim` 1/1 通过，余 0，100.0%。4/4 笔结算通过，余 0，100.0%。实际倍率三笔 0.5 和一笔 0.75，避开别名 0.1 和默认 0.2。四条扣款总和等于钱包减少额、Key 额度用量及 5 小时用量。|
|Docker 扩展 WS 异常回归|检查连接占用、续接、撤销路由、失败帧、无用量和重复请求|将上行 `--mapped-rates` 换成 `--account-forwarding`。首测跨连接 4 秒超时，旧版同样超时。按固定上游 `openai_ws_forwarder_ingress.go` 检查连接忙的 1013 关闭码，延长夹具等待时间，核对参数变化重放的输入数组。复测跨连接及续接通过，429 移至最后后，`unknown` 场景仍收到 400 `invalid_request_error`，预期 `response.failed`。v0.0.102 同样复现。临时对照使用额外合成账号，首次重复凭据导致导入失败，改用独立合成值后无用量场景通过，429 重试却收到 502，预期 409。多账号只作诊断。整项 0/1，余 1，0.0%，后续需隔离账号可调度性、重试身份及上游关闭时序。|
|OpenAI Live 建会|创建成功后按会话实际模型冻结费率|映射及空值回退 `gpt-live` 已计入 Rust 单测。服务无 DeviceCheck 提供方，入场检查后仍返回 503，未接入成功建会，真实联测未测（跳过），0/1，余 1，0.0%。未修改已导入的历史账单。|

本次代码按五组计，完成 4/5，余 1，80.0%。Docker 定向场景按候选 3、界面 2、旧接口 5、映射计费 1、扩展 WS 1 以及 Live 1 计，11/13 通过，余 2，84.6%，含失败 1 和未测 1。格式及脚本检查覆盖 15 个 Rust 文件、3 个 Node 脚本、Python 和 Bash 各一个。未变更数据库或常驻实例。下一轮需接入 Live 成功路径并处理扩展 WS 失败，继续验证图片、其他平台转发、真实外联与并发中断扣费，完成全量功能回归、迁移恢复和两份最终报告。

### 2026-12-15 本地 Docker 启动检查

`easyapi-local-launch` 使用 `easyapi-103-check:local`。`docker inspect` 确认运行并复用 data、runtime 卷。对 127.0.0.1:18080 发起 GET，健康 `/health` 与初始化 `/setup/status` 均按预期返回 200 JSON，`needs_setup=false`。首页 `/` 和登录 `/login` 默认 curl 请求返回 404，使用 `-H 'Accept: text/html'` 复查均按预期返回 200 HTML。四项通过 4/4，余 0，100.0%。未执行登录操作。后续继续 Live 与 WS 验证及全量验收。

### 2026-12-15 OpenAI 分组真实账号定向检查

固定上游 `895bbb145`，参照 `KeysView.vue`、`api/keys.ts`、`routes/gateway.go`、`openai_gateway_handler.go` 和 `openai_gateway_handler_test.go`。本地常驻实例无个人 Key，钱包无可用余额。只读挂载其数据卷，用 `easyapi-103-check:local` 在不发布端口的 Docker 容器内建立临时库。沿用原 OpenAI 分组、关联和加密账号记录。原密钥文件由服务只读使用。临时用户、测试钱包、个人 Key 和账务仅在内存文件系统中，关闭定时刷新，限制授权刷新外联。真实生成可能消耗上游订阅额度。

|模块与场景|预期|实际与复现依据|状态|
|---|---|---|---|
|OpenAI 分组与个人 Key|分组关联有效，绑定该组的 Key 可以看到目标模型|分组内 1 个活跃且允许调度的 OAuth 账号。`POST /api/v1/keys` 成功，`GET /v1/models` 返回 200 并含 `gpt-6.2-sol`|通过|
|Responses HTTP 原配置|`reasoning.effort=low`，`stream=true`，`store=false`，输入 `Reply with exactly OK.`，收到文本和 `response.completed`|`POST /v1/responses` 首测 503 `api_error`。重启隔离服务后复测仍为 503。`user_error_events` 为 routing，上游尝试 0 次。独立诊断构建只记录分支行号，复现于 [OAuth 选号](../src/accounts/openai_ws.rs#L1063)。管理预览显示 `session` 和 `enforce`，命中[不支持的配置判断](../src/accounts/openai_ws.rs#L2052)|失败|
|用量与结算原配置|核对账号、模型、强度、Token、钱包和 Key 用量|无成功生成可对账。`message_calls`、`wallet_usage_debits` 均 0 条，临时钱包和 Key 用量未变|未测|

原配置定向 3 项，通过 1，剩余 2（失败 1、未测 1），33.3%。同场景重试只计一次。另发现临时实例 `POST /api/v1/admin/accounts/bulk-update` 提交单个账号的 `extra.codex_fingerprint_mode=off` 返回 400，读回仍为 `session`。此项作为排查记录，未计入三项。

**原配置失败后的隔离对照。** 增加 2 项以区分选号失败与真实流式转发问题。仅在临时构建的 `src/accounts/bulk_update.rs` 里允许将 `codex_fingerprint_mode` 设为 `off`，通过临时管理员的批量编辑接口更新隔离副本。随后换回原镜像自带二进制，复查预览显示 `off` 和 `enforce`，再发送同一请求。没有更改常驻账号或仓库业务代码。

|模块与场景|预期|实际与复现依据|状态|
|---|---|---|---|
|Responses HTTP 对照|原组选号，返回 `OK` 和成功终态|`message_calls` 的账号和分组与关联表一致，请求及记录强度均为 `low`。HTTP 200 SSE，约 3.69 秒收到完整流，文本为 `OK`，随后 `response.failed` 携带 `upstream_error`，成功终态 0 个。`user_error_events` 记录上游尝试 1 次、错误状态 502。该字段不能确认提供方直接返回了 HTTP 502|失败|
|用量与结算对照|落一条已结算调用，Token、钱包和 Key 一致|调用保持 `sending`，输入、输出 Token、响应模型及费用均为空。重启隔离服务后复查状态相同。扣款 0 条，临时钱包仍为 1.00000000，Key 额度及 5 小时用量均为 0。无法据此判断上游实际消耗|失败|

对照通过 0/2，余 2（0.0%）。原配置及对照共 5 项，通过 1，余 4（失败 3、未测 1），20.0%。已删除两个隔离容器，常驻 `/health` 返回 200。无数据库升级或回退操作。下一轮先用合成数据复现会话指纹的保存和选号，再分段核对 [SSE 终态、用量解析和写入](../src/personal_keys/gateway/responses_ws/http/stream.rs#L270)，确认失败时的预留处理后再复测。未保存原始上游流。

项目交付 3/8，余 5（37.5%）。沿用 HTTP 方法与路径匹配 731/731，余 0（100.0%）。全量 Docker 验收 0/2，余 2（0.0%）。仍需完成后端兼容和 Live、WS 异常处理，执行功能回归与迁移恢复，汇总最终迁移和测试报告。

## 2026-12-15 OpenAI 单平台定向回归

计划覆盖添加账号、分组及渠道的写入限制、历史备份、旧库升级、旧 Key 拒绝、专属入口移除和 OpenAI 模型映射。以 v0.0.103 的 `895bbb145` 为对照。使用 Linux arm64 隔离镜像、临时数据卷和合成数据，未部署到已有实例，未使用真实账号。按下列 A、B 两组顺序复现。

- A　[平台测试脚本](../scripts/check-account-platforms.cjs)　`node scripts/check-account-platforms.cjs easyapi-openai-check:local after easyapi-103-check:local`。改前截图使用 `node scripts/check-account-platforms.cjs easyapi-103-check:local before`。
- B　[模型与权限脚本](../scripts/check-v103.cjs)　`node scripts/check-v103.cjs easyapi-openai-check:local`。此处只执行接口场景。

| 编号 | 模块与场景 | 预期 | 实际 | 状态 |
|---|---|---|---|---|
| A1 | 账号管理 · 桌面 1280 px 新建 | 仅 OpenAI 可选 | 唯一按钮为 OpenAI，选中状态正确 | 通过 |
| A2 | 账号管理 · 手机 390 px 新建 | 同桌面 | 唯一按钮为 OpenAI，选中状态正确 | 通过 |
| A3 | 账号管理 · 创建 OpenAI API Key 账号 | 允许写入 | 返回的账号平台为 openai | 通过 |
| A4 | 账号管理 · 非 OpenAI 与未知平台 | 全部拒绝 | 十个旧平台及 unknown 均为 400 | 通过 |
| A5 | 账号导入 · 混合备份和运行分页 | 历史可导入，运行列表隔离 | 导入十条历史账号，运行总数为 1，第二页和旧平台筛选为空 | 通过 |
| A6 | 账号导出 · 历史记录 | 备份保留全部平台 | 导出集合与导入加新建的 11 个平台一致 | 通过 |
| A7 | 分组与渠道 · 默认值、目标、模型 | 默认 OpenAI，拒绝旧目标和映射 | 分组默认 openai，非法写入均为 400，候选含 gpt-6.2-sol 且无旧平台默认前缀 | 通过 |
| A8 | 网关及授权 · 已移除专属接口 | 不再接受旧操作 | 六个代表性 POST 返回 404 或 405 | 通过 |
| A9 | 升级 · 0459 到 0460 | 隔离旧账号和分组，拒绝旧 Key，保留备份 | 仅显示原 OpenAI 账号和分组，旧 Key 请求 /v1/models 得 403，备份含 OpenAI 与 DeepSeek | 通过 |
| B1 | 分时计费 · 分组、渠道、账号、Compact 映射 | 只展示最终目标，通配符不泄露 | 目标去重排序，公开别名和中间名均被排除 | 通过 |
| B2 | 分组权限 · 普通用户与受限管理 Key | 拒绝越权，只允许授权组 | 普通用户被拒绝，受限 Key 仅能读取授权组 | 通过 |
| B3 | 复合分组 · 前缀替换 | 目标为 OpenAI 映射后的名称 | 候选含 resolved，排除 public/sample | 通过 |

**复测与附加检查**

- 前端初次移除旧授权代码后出现未使用符号和模板闭合错误。修复后 `pnpm typecheck` 与 `pnpm exec vite build --outDir /tmp/oa-web --emptyOutDir` 通过。首次定向组件检查 38 项通过 26 项，12 项失败，原因是授权控件未提供授权码时调用了 trim。加空值保护后通过 37 项，剩余 1 项缺少显式手动授权选项。恢复手动输入和默认值后 38 项全通过。以仅显示 OpenAI 和不探测归档账号两个场景替代旧平台正向测试后，当前三个文件全量通过 40/40，余 0，100.0%。创建 20 项、用量 17 项、重新授权 3 项。授权使用模拟 API，验证授权码、刷新令牌和切换账号时丢弃旧结果。
- 在 `frontend` 下执行 `pnpm exec vitest run src/components/account/__tests__/AccountUsageCell.spec.ts src/components/account/__tests__/CreateAccountModal.spec.ts src/components/admin/account/__tests__/ReAuthAccountModal.openai.spec.ts`。页面截图见[页面清单](page-inventory.md#2026-12-15-openai-单平台)。`bash scripts/check-ui-scope.sh ../EasySub2api v0.0.103` 退出 1，路由表和侧栏仍有既有 Liquid 适配差异。单列已删除的 Grok 探测组件后，范围内 98 个视图及 248 个组件缺失 0 个。
- Rust 默认与 `setup-diagnostics` 构建通过。清理旧探测代码时曾误删历史导入所需的加密错误常量，恢复后 `cargo check --locked --release --features legacy-postgres --bin easyapi-users --lib --target aarch64-unknown-linux-gnu` 通过。同目标的 `cargo check --locked --release --features legacy-postgres --tests` 也通过，未执行 Rust 全套测试。默认构建仍有 267 条警告，含未使用的旧平台代码。
- [HTTP 盘点](../scripts/check-http-scope.py)采用固定上游 Go 路由清单，Rust 侧将 [http_route_inventory](../examples/http_route_inventory.rs) 分别链接到默认和诊断构建，在禁网 Docker 内执行。上游 752 项，排除历史 28 项和新增 74 项。默认 644 项、启用可选项 648 项、合并诊断后 650/650，余 0，100.0%。排除的 102 项注册数为 0。路由注册覆盖不衡量业务正确性。

本轮范围核对、后端、前端和验证完成 4/4，余 0，100.0%。Docker 定向 12/12，余 0，100.0%。项目交付 3/8，余 5，37.5%。全量 Docker 验收 0/2，余 2，0.0%。下一阶段继续核对共用模块内残留的旧平台分支、完整重构与两类旧数据导入，再做功能回归和迁移恢复，汇总测试及迁移报告。真实上游请求和完整测试套件本轮未测。

## 2026-12-16 OpenAI 分组定向回归

计划验证新建、编辑、权限、旧分组隔离、账号备份及模型候选。独立 Docker 使用合成数据，未改动实际实例或调用真实账号。分组 6 项、账号回归 9 项、模型与权限回归 3 项，共 18 项，复测后通过 18，余 0（100.0%）。同一场景的截图重跑不重复计数。

复现使用 `node scripts/check-openai-groups.cjs easyapi-openai-check:local easyapi-0460-check:local`（G）、`node scripts/check-account-platforms.cjs easyapi-openai-check:local after easyapi-103-check:local`（A）和 `node scripts/check-v103.cjs easyapi-openai-check:local`（B）。[前后截图](page-inventory.md#2026-12-16-openai-分组)

| 编号及模块 | 场景与预期 | 实际结果 | 状态 |
| --- | --- | --- | --- |
| G1 分组升级 | 0460 含复合规则和旧 Key，升级后禁止管理及调用 | 列表仅原 OpenAI 组，旧组 GET、PUT、DELETE 均 404，Key 请求模型列表 403 | 通过 |
| G2 桌面管理 | 1280 px 直接创建、改名 | 无平台选择，返回 openai，读回新名称 | 通过 |
| G3 桌面鉴权 | 普通用户直达管理页被拒 | 跳离管理页 | 通过 |
| G4 手机管理 | 390 px 直接创建、改名 | 首次创建后测试脚本等候桌面表格行超时 | 失败 |
| G4 复测 | 兼容移动端卡片选择器后重跑 | 创建和编辑均返回 openai，读回新名称 | 通过 |
| G5 手机鉴权 | 普通用户直达管理页被拒 | 跳离管理页 | 通过 |
| G6 写入 | 省略平台默认 OpenAI，拒绝复合组 | 默认 openai，显式复合创建和更新均 400 | 通过 |
| A1、A2 账号界面 | 1280 和 390 px 只列 OpenAI | 两尺寸均仅 OpenAI | 通过 |
| A3、A4 账号写入 | 仅接受 OpenAI | 创建成功，已移除及未知平台均 400 | 通过 |
| A5、A6 账号导入备份 | 混合数据保留，运行分页仅 OpenAI | 分页仅 1 个账号，备份含所有导入平台 | 通过 |
| A7 组和渠道 | 仅 OpenAI 模型候选和渠道写入 | 含 gpt-6.2-sol，非 OpenAI 写入被拒 | 通过 |
| A8 网关 | 旧平台专用接口不可用 | 抽查均 404 或 405 | 通过 |
| A9 旧库 | 从 0459 升级保留混合备份 | 旧组隔离、旧 Key 403，备份两平台均在 | 通过 |
| B1 模型映射 | 分组、渠道、账号和 compact 按最终目标提供候选 | 目标均存在，无来源或通配符泄漏 | 通过 |
| B2 权限 | 普通用户及受限管理 Key 不能越权 | 普通用户 403，越组 404，授权组候选一致 | 通过 |
| B3 复合路由 | 禁止复合分组，移除专用接口 | 创建 400，旧路由 POST 不可用 | 通过 |

前端 `pnpm typecheck`、Vite 构建通过。Vitest 首次工作线程配置冲突未启动，指定 `--minWorkers=1 --maxWorkers=2` 后 69 项通过 68，余 1（98.6%）。`groupsModelsListLayout.spec.ts` 查找已被 Liquid 样式替换的类名失败。改为验证两套表单中工具栏与滚动区为同级、滚动区限高及纵向溢出。复测 `pnpm exec vitest run src/views/admin/__tests__/groups*.spec.ts src/api/__tests__/imageWorkbench.spec.ts src/views/admin/orders/__tests__/PlanEditDialog.spec.ts --minWorkers=1 --maxWorkers=2`，通过 69/69，余 0（100.0%）。`bash scripts/check-ui-scope.sh ../EasySub2api v0.0.103` 仍退出 1，98 个视图和 248 个组件缺失 0，路由表与侧栏存在既有差异。

Rust 格式、Linux arm64 默认及安装诊断构建通过，默认构建仍有 272 条警告。`legacy-postgres --tests` 做过编译检查，未运行全量套件。固定 v0.0.103 HTTP 注册分母移出复合路由 5 项，650 减至 645。默认 639，可选 643，合并诊断 645/645，余 0（100.0%），排除 107 项均未注册。项目交付 3/8，余 5（37.5%）。全量 Docker 验收 0/2，余 2（0.0%）。后续仍需完成重构与导入，执行功能回归及迁移恢复，汇总两份最终报告。

### 2026-12-16 本地 Docker 更新至 OpenAI 分组版本

在 `easyapi-local-launch` 复用上轮编译的 Linux arm64 二进制和前端资源，按 Dockerfile 运行阶段重建镜像。先停写并做 SQLite 一致备份，完整性检查通过。沿用原 Compose 配置和 `RUST_MIN_STACK=33554432`，执行 `up -d --no-build --force-recreate --no-deps easyapi`。回退需使用 `easyapi-local-launch-easyapi:pre-openai-groups-774e23bcedea`、对应密钥及升级前 0460 备份恢复至新目录，先核对新增写入。

| 模块与复现方式 | 预期 | 实际 | 状态 |
|---|---|---|---|
| Docker 部署，`docker inspect` | 新镜像、原配置和挂载 | 镜像 493ae21fbe9c，Compose 配置哈希一致，原 data、runtime 卷均在 | 通过 |
| 服务健康，Python 默认连接 `/health` | 返回 ok | 首次探测未通过 | 失败 |
| 服务健康复测，`curl --noproxy '*'` 及 Python 直连 127.0.0.1:18080 | 返回 ok | 均返回 ok | 通过 |
| 安装状态，GET `/setup/status` | 沿用现有安装 | `needs_setup=false` | 通过 |
| 管理分组，GET `/admin/groups` 并取分组脚本 | 页面入口与本轮资源可用 | HTML 含挂载点，GroupsView 脚本逐字节一致 | 通过 |
| 数据迁移，在本地副本查迁移表、视图和 ID | 0461 仅开放 OpenAI 分组并保留原记录 | SQLite 快检通过，迁移 0461 成功，管理视图无其他平台，账号和分组 ID 与备份一致 | 通过 |

本轮定向检查 5/5，余 0（100.0%）。未在实际账号上执行写入或模型调用。项目交付 3/8，余 5（37.5%）。沿用上轮 Rust HTTP 注册覆盖 645/645，余 0（100.0%）。全量 Docker 验收 0/2，余 2（0.0%）。后续完成重构与导入、功能回归、迁移恢复和两份最终报告。

### 2026-12-16 交付前回归与恢复演练

固定上游 `v0.0.103`，本轮服务镜像 `8ae92c1db0f1`，SQLite 0461。使用独立容器、临时卷和合成数据。安装与 WebSocket 分别按端到端流程计一项，账号保护按脚本的 6 个检查点计，页面按路由与视口组合计。复测覆盖首次结果，保留首次失败记录。

| 复现脚本与模块 | 预期 | 实际 | 状态 |
| --- | --- | --- | --- |
| `scripts/smoke-setup.py` 首次启动 | 自动安装前可用 | 首次等待 15 秒超时，延长至 60 秒后到达安装页 | 失败后复测通过 |
| 同一脚本，新安装分组 | 有一个公开 OpenAI 组 | 旧种子为已移除平台，可用分组数量不符。首次原生安装事务初始化默认组后通过 | 失败后复测通过 |
| 同一脚本，跨实例迁移 | 账号与代理内容一致，各自生成本机保护记录 | 逐字段比较包含生成时间和回退值，首次失败。复测独立核对两套保护记录并比较其他字段，通过 | 失败后复测通过 |
| 同一脚本，完整流程 | 安装、权限、部分导入、重放、备份恢复、重新登录、TOTP 和敏感导出符合约束 | SQLite 迁移校验和匹配，快照未发现合成明文，旧会话失效，独立目标重新导入成功，流程 1/1 | 通过 |
| `scripts/smoke-protection.py` | 健康、安装、导入、策略预览、未确认变更与审计、确认撤销 | 6/6，未确认时拒绝且审计未留请求正文 | 通过 |
| `scripts/smoke-realtime.py --paid` | 计费并发、无 ID、取消、断连、故障和重启恢复 | 模拟服务的完整帧断言遗漏传入的 `event_id`，首次失败。复测精确校验有和无 ID 两种帧、两次重启及 6 条用量，流程 1/1 | 失败后复测通过 |
| `scripts/check-page-layouts.cjs` | 81 个路由在 1280、390 px 均可渲染，无意外跳转、溢出或页面异常 | 首轮 161/162，余 1（99.4%）。手机端运维设置的沙箱预览触发 Playwright 注入的 serviceWorker 访问错误。管理员测试上下文使用浏览器默认策略，保留原页面沙箱和同源请求限制，复测 162/162，余 0（100.0%） | 失败后复测通过 |
| `bash scripts/check-ui-scope.sh ../EasySub2api v0.0.103` | 结构完整并标记差异 | 98 个视图、248 个组件无缺失。路由和侧栏差异仍返回 1，待人工核对 | 未完成 |
| `tests/backup.rs`、`candidate_cli.rs`、`setup.rs`、`wallet_debit.rs` | 快照、候选目录、并发安装、钱包和订单幂等 | 首轮 15/16，余 1（93.8%）。订单样本沿用已下线的默认平台，改为显式 OpenAI 后单独复测，第二单排队且重复履约只发放一次。合计 16/16，余 0（100.0%） | 失败后复测通过 |
| `tests/test_account_backup_preflight.py` | 格式、错误包、文件变动、重试、回执和提交上限 | 9/9，余 0（100.0%） | 通过 |

Docker 定向功能检查 170/170，余 0（100.0%）。页面巡检只验证入口渲染。UI 结构检查、旧库演练和宿主机测试分别统计。宿主机使用 `cargo test --locked --features legacy-postgres --test setup --test backup --test candidate_cli --test wallet_debit --no-fail-fast` 和 `python3 -m unittest discover -s tests -p 'test_account_backup_preflight.py'`。Docker 脚本的安装入口使用 `EASYAPI_SMOKE_IMAGE=easyapi-openai-check:local`，保护和页面脚本传入同一镜像作为首个参数，实时脚本用 `--image` 指定镜像。

本地 `easyapi-local-launch` 已重建，原配置和两个挂载卷保持一致，服务健康、已安装状态与管理分组入口均通过。回退标签 `easyapi-local-launch-easyapi:before-native-openai-493ae21fbe9c`。本轮未调用真实账号。项目交付 3/8，余 5（37.5%）。Rust HTTP 注册沿用 645/645，余 0（100.0%）。全量 Docker 验收 0/2，余 2（0.0%）。后续补齐完整重构与导入、逐功能回归、旧库迁移与恢复，再汇总两份最终报告。

### 2026-12-16 管理端交互与迁移复测

固定版 `895bbb145`，镜像 `8ae92c1db0f1`。逐行复现用 `EASYAPI_SMOKE_IMAGE=easyapi-openai-check:local python3 scripts/smoke-setup.py --<选项>`，每个流程独立创建和清理 Compose 实例。浏览器操作使用 1280 和 390 px。首轮 6/10，余 4（60.0%），以下保留首错和复测依据。

| 模块和选项 | 预期 | 实际 | 状态 |
| --- | --- | --- | --- |
| 用户钱包 `admin-wallet` | 充值退款后重放不重复入账 | 充值 3.125，退款 1.25，强制终止后重放原请求，余额 1.875，流水两条 | 通过 |
| 用户创建 `user-create` | 错误后重试只创建一次，限制普通用户 | 两用户重启后均可登录，赠送 0 和 4.25，越权 403 | 通过 |
| 批量限制 `bulk-limits` | RPM、并发和默认规则持久化 | 首次误读个人分配接口的默认标记。上游 `GetAssignedLevelRulesBatch` 未查询全局标记。改与规则列表的默认 ID 比对，重启后并发 13、RPM 0，钱包不变 | 失败后复测通过 |
| 等级 `user-levels` | 规则、档位、默认保护和成员转移生效 | 首次等待旧工具栏超时。按按钮名称定位并核对全局默认 ID 后，两种视口与重启后档位、分配均通过 | 失败后复测通过 |
| 分组 `group-live` | 无平台页签，不支持设备证明时有警告 | 首次查找旧页签超时。复测确认无页签，取消和确认切换均不保存草稿 | 失败后复测通过 |
| 分组 `group-rpm` | 覆盖值可设 17、0、清空，倍率不变 | 两视口回显正确，旧组请求未改值，重启后清空仅移除 RPM | 通过 |
| 分组 `group-usage` | 汇总包括历史费用及容量 | 直接补录未打开已汇总日期，首次仅有 1.25。合成数据在同一事务重置汇总边界后，今日 1.25、昨日 2.50、总额 7.75，并发、会话和 RPM 上限 7、3、23 | 失败后复测通过 |
| 用户属性 `user-attributes` | 编辑保留创建时间 | 重开和重启均保留值与时间 | 通过 |
| 属性定义 `attribute-definitions` | 新增、编辑、取消和确认删除 | 两条定义归档，重启备份核对关联属性值已清理 | 通过 |
| 用户编辑 `user-edit` | 列表、重开及重启保留资料 | 两视口刷新正确，管理员原会话仍有效 | 通过 |

复测后本组 10/10，余 0（100.0%）。加上前轮 170 个定向检查共 180/180，余 0（100.0%）。`check-ui-scope.sh` 仍返回 1。人工比对发现侧栏仅主题与折叠按钮替换为 LiquidButton，模型广场设置使用独立视图，移除原设置页描述、分栏和节定位元信息。97 个路径、路由与权限开关标记及侧栏入口未增删。结构比对不覆盖操作权限。

旧库使用 `cargo build --locked --features legacy-postgres --bins`，运行 `python3 scripts/smoke-legacy-users.py ../EasySub2api --candidate-image easyapi-openai-check:local`。PostgreSQL 在 Docker 临时内存卷，迁移器在宿主机。以下各轮按同一完整流程计一次。

| 阶段 | 预期 | 实际 | 状态 |
| --- | --- | --- | --- |
| 第 1 次，身份渠道 | 识别错误提供方 | 原样本仅微信渠道键不同，固定版允许。换为跨提供方绑定后触发拒绝 | 失败后复测通过 |
| 第 2 次，分组权限 | OpenAI 可见，退役组保留历史 | 原样本依赖旧平台默认值。显式 OpenAI 后通过，历史绑定保留 | 失败后复测通过 |
| 第 3 次，告警历史 | 全新上游库可读 | 固定版迁移 037 结束时删除静默表。按物理存在性读取后可继续 | 失败后复测通过 |
| 第 4、5 次，账号复制归档 | 非空记录加密往返一致 | 认证失败定位到先读数量却先写明细。修正写入顺序，未放宽认证。第 6 次通过该处 | 失败后复测通过 |
| 第 6 次，Live 历史预览 | 校验完整费用预览 | 字典断言缺少 `candidate_usage_without_receipt`，已补预期 0 | 失败，待复测 |
| 独立专项 `--candidate-core` | 缺表和无权分开，重建及恢复一致 | 缺表报告 0，无权中止，授权后保留 1 条静默。4 条账号样本仅纳入 2 条有效复制记录。空归档、非空和独立重建均用 CLI 恢复，完整性、外键与记录逐项通过 | 通过 |

候选库专项 1/1，余 0（100.0%），完整旧库流程 0/1，余 1（0.0%）。项目 3/8，余 5（37.5%），Rust HTTP 注册 645/645，余 0（100.0%），Docker 全量验收 0/2，余 2（0.0%）。待完成 Live、两类导入、全功能回归、迁移恢复和两份报告定稿。

#### 后续 7 个管理和用户流程

沿用上表的 `smoke-setup.py` 参数和独立实例。新增多用户、订阅与权限操作 7/7，余 0（100.0%），定向总计 187/187，余 0（100.0%）。

| 选项 | 预期 | 实际 | 状态 |
| --- | --- | --- | --- |
| `replace-user-group` | 仅管理员能转组并同步 Key | 会员越权 403，两种视口分别转出和转回，重启后归属正确 | 通过 |
| `proxy-accounts` | 关联账号与代理选择正确 | 两条绑定、可选备注、主备选择及重启后查询一致 | 通过 |
| `consume-reset-card` | 本人核销且重试不重复 | 管理员跨用户被拒，两张卡分别验证取消和确认，强制重启后进度和核销快照一致 | 通过 |
| `default-grant-recovery` | 冷启动继续未结束的发放 | 到期后队列自动激活，强制重启后开账一次、订阅和卡数正确 | 通过 |
| `user-purge` | 删除后身份和数据不可再用 | 删除的合成用户重启后仍不存在，原管理员可用 | 通过 |
| `user-purge-step-up` | 取消不删除，二次认证后只执行一次 | 桌面取消、手机 TOTP 确认成功，旧会话重启后无效 | 通过 |
| `bulk-purge-step-up` | 批量删除保留受保护管理员 | 取消保留选择，确认后仅删除成员，重启后旧会话无效 | 通过 |

旧库第 7 次复测已通过第 6 次失败的 Live 费用预览和后续 Redis 对账。历史语音去重归档的合成 INSERT 缺少固定上游 073 要求的 `created_at`，已补固定 UTC 时间。仍待整体验收。项目交付 3/8，余 5（37.5%），Rust HTTP 注册 645/645，余 0（100.0%），Docker 全量验收 0/2，余 2（0.0%）。

### 2026-12-16 全仓基线与候选归档复测

固定上游 v0.0.103，数据库 0461。工程检查用 `RUST_MIN_STACK=33554432 cargo test --workspace --locked --features legacy-postgres -j 2 --no-fail-fast -- --test-threads=3`。中止了最初的 HTTP 子进程，其他套件继续。下表 HTTP 数字取独立完整重跑的最终结果，排除内部创建的测试子进程。复测在同一测试名下替换原结果，不增加分母。

| 模块与复现 | 预期 | 实测与状态 |
| --- | --- | --- |
| 主库 `--lib` | 631 项均通过 | 首次 618/631，余 13（97.9%）。代理变更、用量恢复、定时探测、首次绑定订阅、并发身份绑定复测 4/5，余 1（80.0%）。累计 622/631，余 9（98.6%）。待验证身份绑定修复并复核其余 8 项涉及退役平台、回退和模型描述的断言。 |
| CLI `--bin easyapi-users` | 身份清单、重置卡、待生效订阅和 Live 租约按源逐项核验 | 38/41，余 3（92.7%）。补齐合成身份清单和归档时间后复测 2/3，余 1（66.7%）。独立校验两个不同租约的摘要及到期时间后 3/3，余 0（100.0%），累计 41/41，余 0（100.0%）。 |
| HTTP `--test auth_http` | 隔离复制空库，验证每份迁移链，按原接口逐项测试 | 内存库导出失败 0/6，余 6（0.0%）。改为关闭临时磁盘库后复制仅含迁移及种子的数据，独立开户、密钥和 WAL，复测 6/6，余 0（100.0%）。全套首轮 449/774，余 325（58.0%），失败含旧平台正例、未初始化的默认组和其他待分类场景。 |
| `--test imported_refund_hold --test refund_affiliate --test refund_wallet` | 验证冻结余额、返佣冲正、退款原子性及幂等 | 首次用户记录缺必填角色，0/4，余 4（0.0%）。仅在测试数据显式写入普通用户角色，复测 4/4，余 0（100.0%）。 |
| `--test session_upgrade` 的 `cache_write_upgrade` 和 `group_quote_upgrade` | 旧回执按原价格恢复一次 | 首次及定位复测均为 0/2，余 2（0.0%）。测试库没有安装来源，钱包按设计拒绝。给原生付费旧库补安装记录，未修改钱包准入规则。 |
| 旧库全程第 8 次，沿用 `smoke-legacy-users.py ../EasySub2api --candidate-image easyapi-openai-check:local` | 冲突的旧语音扣款指纹不得发布 | 归档已写入，预检先执行历史扣费统一冲突检查，脚本期待的语音专项报错未出现。失败。按执行顺序改为精确检查统一冲突。 |
| 旧库全程第 9 次 | 拒绝冲突后恢复有效数据并建库 | 已通过第 8 次的冲突断言。非空历史重置归档的首帧认证失败。失败，完整演练 0/1，余 1（0.0%）。 |
| `smoke-legacy-users.py ../EasySub2api --candidate-core` | 非空、空和过期重置回执应在候选库、重建和恢复中一致 | 调整 CLI 帧顺序，增加一条未过期和一条过期记录，核验清单及实际行。复测 1/1，余 0（100.0%）。 |
| `smoke-setup.py --directory-usage` | 分页与费用排序准确，缓存可重复读取 | 24 个合成用户的今日与历史费用、升降序、跨页和缓存命中均符合断言。通过。 |
| `smoke-setup.py --admin-subscriptions-browser` | 两个视口分配、变更和撤销订阅，重启核验 | 已通过单项撤销恢复、周期清零、发卡、调整和分配。批量操作的首行被固定表头遮挡，点选超时。失败，改为将行滚动到中间后正常勾选。 |

本轮新加两个 Docker 流程，首次 1/2，余 1（50.0%），累计 188/189，余 1（99.5%）。项目 3/8，余 5（37.5%），Rust HTTP 注册 645/645，余 0（100.0%），Docker 全量验收 0/2，余 2（0.0%）。待完成后端与导入、功能回归、迁移恢复和两份报告。服务已在镜像 `033d7a08f67d` 核验健康、安装状态、分组页面、配置与原挂载卷。此前 187 项仍标记原测试版本。

### 2026-12-16 订阅布局和付费回执复测

项目交付 3/8，余 5（37.5%）。Rust HTTP 注册 645/645，余 0（100.0%）。Docker 全量验收 0/2，余 2（0.0%）。原 187 项新增目录用量、订阅管理和 WS 多轮共 3 项。订阅修复后定向累计 189/190，余 1（99.5%）。

| 模块和复现 | 预期 | 实际与状态 |
| --- | --- | --- |
| OAuth 首次绑定和并发登录，`cargo test --locked --features legacy-postgres --lib auth::email_oauth::callback`，另跑代理变更、用量恢复、定时探测、首次绑定订阅 | 绑定到正确账户，失败回滚，同一身份只归一个用户 | 首次并发绑定失败。四处 SQLite 语句混用编号和匿名占位符，改为显式编号后绑定、登录、二次验证及相关复测 8/8，余 0（100.0%）。主库累计 623/631，余 8（98.7%）。 |
| 自定义模型描述与 Messages 回退，`--lib -- gateway::count::fallback gateway::model_list::openai::profiles` | 仅回退到 OpenAI，旧厂商名称可作别名，显式元数据可覆盖通用能力 | 测试库加载 0461 视图，加入旧平台拒绝断言。初测 13/14，余 1（92.9%），通用模型实际带共享指令。与通用模型直接比较后 14/14，余 0（100.0%）。主库累计 626/631，余 5（99.2%）。余项为旧平台探测、授权调度、指纹采样和搜索额度。 |
| HTTP 测试 `--test auth_http` 相关子集 | 原生空库默认 OpenAI，管理与鉴权按原契约 | 93/192，余 99（48.4%），恢复 36 个首次失败。按名称累计 485/774，余 289（62.7%）。 |
| 升级 `--test session_upgrade` | 历史计费、缓存及回执升级不重复入账 | 首轮 156/172，余 16（90.7%）。按安装来源修正付费样本后复测 17/17 和 1/1，均余 0（100.0%）。覆盖原 16 项失败，按名称去重累计 172/172，余 0（100.0%）。 |
| `--test backup`、`candidate_cli`、`image_request` | 备份恢复、候选命令、图片参数正确 | 分别 2/2、1/1、3/3，均余 0（100.0%），通过。 |
| 安装与注册 `setup`、`signup_creation`、`signup_defaults`、`signup_email`、`signup_invitation`、`signup_verification` | 安装、默认值、邀请及邮件验证保持原行为 | 分别 2、1、1、2、1、1 项通过，共 8/8，余 0（100.0%）。 |
| `--test wallet_debit` | 并发、幂等、部分失败回滚和迁移后扣款 | 11/11，余 0（100.0%），通过。全仓原始运行非零，单项复测不改变原始退出状态。 |
| 订阅管理 `smoke-setup.py --admin-subscriptions-browser` | 1280 和 390 宽度都能点选、取消、批量操作和重试 | 桌面固定表头遮住勾选框，移动端待生效列表与筛选器重叠。原有布局不再提供 mobile-mode 类，改用不收缩的列表和响应式高度。测试滚动行到视口中央后真实点选。打包时修复静态资源权限导致的安装页 404。旧镜像重现，镜像 `0093bcf82d58` 两个宽度均通过四种批量操作、混合结果、丢响应重试、强制重启和普通用户拦截，复测 1/1，余 0（100.0%）。[修改前桌面](evidence/subscriptions/sub-before-1280.png) · [修改后桌面](evidence/subscriptions/sub-after-1280.png) · [修改后手机](evidence/subscriptions/sub-after-390.png)。旧版桌面失败后停止，未留手机前图。 |
| UI 范围 `bash scripts/check-ui-scope.sh ../EasySub2api v0.0.103` | 检查原文件与导航差异 | 范围内视图 98/98，组件 248/248，均余 0（100.0%）。脚本退出 1。人工核对为侧栏 LiquidButton 及模型广场独立设置页和路由元数据差异。开关文件相同。`pnpm typecheck` 和 Vite 构建通过。 |
| WS 付费 `smoke-realtime.py --paid` | 断开后恢复已计量用量，未知发送不重复扣费 | 两次重启及原页面通过，复测 1/1，余 0（100.0%），沿用原定向计数。 |
| WS 多轮 `smoke-realtime.py --turns` | 上下文、撤权、503、异常计量、429、重放、错误隔离和精确账务 | 初测误判不同 event_id 的前缀重放。修正后安装重启竞态及连续 503 导致脚本提前失败。等公开设置可用、按真实调度等待 10 和 45 秒冷却后到达重试。模拟端等待池中连接退出超时，立即关闭连接又令重放收到 502。失败，0/1，余 1（0.0%）。 |
| 旧库完整演练第 10、11 次 `smoke-legacy-users.py ../EasySub2api --candidate-image easyapi-openai-check:local` | 工单可见性、两次独立建库及逐表对账 | 第 10 次不符合源库工单默认隐藏。第 11 次显式设置可见后通过，两个候选库均核验 MCP 授权 12 个字段。脚本错误地将优惠码与使用记录按 4 行和 0 行校验，失败。完整演练 0/1，余 1（0.0%）。 |

持久实例先更新到 `439795845420`，再更新到 `0093bcf82d58`。复核 `/health`、已安装状态、管理分组入口、Compose 配置和两个卷。无新增迁移。上一镜像保留为 `easyapi-local-launch-easyapi:before-subscriptions-439795845420`。回退订阅界面时使用原项目、原卷及相同配置重建服务。下一轮核对 WS、旧库全程、HTTP 全套及未完成的 Live 正向流程。

## 2026-12-16 OpenAI 候选和多轮结算复测

本轮使用本地隔离合成数据。项目交付 3/8，余 5（37.5%），Rust HTTP 注册 645/645，余 0（100.0%），Docker 全量 0/2，余 2（0.0%）。定向从 190 增至 193，新增分组目标优惠、账号转发和省略平台候选。累计 193/193，余 0（100.0%）。旧库完整演练单列。

| 模块与复现依据 | 预期 | 实际与状态 |
| --- | --- | --- |
| `smoke-realtime.py --turns`、`check-ws-turns.cjs`，镜像 `0093bcf82d58` | 第 9 次 502 后，按真实冷却时间复测，禁止相同回执二次发送 | 第 10、11 次均通过。连续 503 后分别等待 10 秒和 45 秒。最后一次 429 后监听 5 秒，允许建连，核验没有重复发送。重放 409，4 条 settled、3 条 sending、4 笔扣款，钱包 0.99992700，Key 用量 0.00007300。桌面和手机的用户错误脱敏及权限通过。去重 1/1，余 0（100.0%）。 |
| 同脚本 `--turns --mapped-rates` | OpenAI 直接映射按最终模型应用不同折扣 | 三轮 WS 和一次 HTTP 的四张回执、两种优惠与钱包用量一致，通过 1/1，余 0（100.0%）。原复合分组模式已取消。 |
| 同脚本 `--turns --account-forwarding` | 账号转发后正确计费，错误记录不暴露未定价别名 | 初测失败，断言误把退役别名当作计费名。按 `Attempt::responses` 核对未定价名为空，复测推理强度、禁组 403 和重启通过 1/1，余 0（100.0%）。 |
| `node scripts/check-openai-groups.cjs easyapi-candidates-check:local` | 新建分组不传平台也可选择模型，显式退役平台无候选 | 省略、空白和显式 OpenAI 均返回相同的 23 项，旧平台为空。管理员 1280 和 390 宽度创建与编辑、普通用户拦截一并复测通过。新增 1/1，余 0（100.0%）。 |
| 本地 Docker 更新 `9432b63d49c6` | 保留配置与数据，服务可用 | 检查 Compose 配置、环境及两个挂载卷后替换应用，健康、安装状态和分组入口通过。保留 `0093bcf82d58` 供回退。无新增迁移，沿用 0461。 |
| `smoke-legacy-users.py ../EasySub2api --candidate-image easyapi-openai-check:local` 第 12 次 | 第 11 次修复后两次独立构建和订阅分配均应成功 | 对账、定时发放、强杀恢复、MFA、卡数、周额度、发卡与期限调整通过。旧脚本尝试创建 Grok 分组，收到 400，完整演练失败 0/1，余 1（0.0%）。改为第二名合成普通用户与 OpenAI 组，保留已导入用户的有效和排队权益，重跑第 13 次。 |
| `cargo test --locked --features legacy-postgres --test auth_http` 第 4、5 次 | 分组操作和授权符合仅 OpenAI 范围 | 第 4 次全套 518/774，余 256（66.9%）。第 5 次分组、候选、权限子集 20/20，余 0（100.0%）。同一权限用例改名去重，累计 527/774，余 247（68.1%）。 |
| 同测试筛选 `gateway_admission:: email_oauth:: responses_http:: responses_ws:: chat_completions:: payment_config:: stripe_webhook:: embeddings:: images::` | 空库经安装器启用原生派发，已有用户时继续保护旧库。支付先写父订单。登出清理临时 cookie | 第 6、7、8 次逐步修正夹具，分别通过 48/118、53/118、61/118，余 70、65、57（40.7%、44.9%、51.7%）。第 8 次累计 544/774，余 230（70.3%），失败。登出在上游 18 个之外另清 4 个钉钉 cookie，已核对名称、路径、过期及安全属性。下一步定位 OpenAI 鉴权 500、支付约束及退役平台正例。 |

仍需完成后端与两类导入、全量功能回归、迁移恢复及最终两份报告。未获得外部设备证明的 Live 正向联调未测（跳过），本轮无真实账户请求。

## 2026-12-16 支付与归档隔离回归

项目交付 3/8，余 5（37.5%），Rust HTTP 注册 645/645，余 0（100.0%），Docker 全量 0/2，余 2（0.0%）。本轮新增支付配置的错误输入、正常保存与重启复用三个场景。Docker 定向从 193 增至 196，去重复测后 196/196，余 0（100.0%）。没有真实支付、真实上游账户请求或新增数据库迁移。

| 模块与子模块 | 场景与预期 | 实际、状态与复现依据 |
| --- | --- | --- |
| 支付管理，微信支付 | 拒绝非法输入和公私钥混用 | `node scripts/check-wxpay-keys.cjs easyapi-wxpay-check:local` 用临时内存 RSA 密钥测试。旧镜像和新镜像均拒绝五种非法输入，通过 1/1，余 0（100.0%）。 |
| 支付管理，参数格式 | 支持未换行的 Base64 DER 和带标签的 PEM，不泄漏配置 | `9432b63d49c6` 失败。按固定上游 `backend/internal/payment/provider/wxpay.go` 的 `formatPEM` 核对兼容范围。去除正文空白并校验标签，以 PKCS#8 和 SPKI 分别解析。`22b9853b9b06` 创建、更新及回执脱敏通过 1/1，余 0（100.0%）。 |
| 支付管理，凭据恢复 | 容器重启后留空保留原值，关闭和开启正确 | 初测按编辑回执读取 false 失败。`managed::receipt` 对 false 省略字段。修正后同时校验回执和渠道目录显式布尔值，重新登录后复用密钥通过 1/1，余 0（100.0%）。同一脚本验证。 |
| Docker 更新与分组 | 保留配置与卷，重建后组创建及权限仍正常 | Linux arm64 镜像 `22b9853b9b06`，`node scripts/check-openai-groups.cjs easyapi-wxpay-check:local` 六项输出通过。重建本地应用后验证镜像、挂载、环境、健康、安装状态和管理页面。保留回退镜像 `easyapi-local-launch-easyapi:before-update-9432b63d49c6` 和 0461 数据。 |
| HTTP 第 9 次，鉴权和支付 | 复测之前的网关 500、支付、授予及用户目录 | `cargo test --locked --features legacy-postgres --test auth_http -- gateway_admission:: responses_http:: chat_completions:: images:: embeddings:: payment_config:: admin_assign:: admin_bulk_assign:: user_create:: user_grants:: admin_user_keys:: user_directory::`。定位子集初测 0/4，余 4（0.0%）。测试钱包改为八位定点，订单补齐库存外键，显式设置 OpenAI 测试组。空账号池回退、模型别名及微信支付回调恢复。99/138，余 39（71.7%），累计 571/774，余 203（73.8%），失败。 |
| HTTP 第 10 次，分组、用户、订阅和支付 | 退役路由均 404，保留历史记录和 Key 绑定，拒绝新授权。分组统计包括历史和新流水 | 同命令改筛选 `composite_routes:: group_copy:: admin_groups:: admin_user_keys:: user_create:: user_directory:: payment_config::`。四项复合路由旧正例改验五个接口、三种角色、管理端归档、旧 Key 拦截及禁止写入。复制用例改验归档源和目标无副作用。按对应场景替换去重。79/80，余 1（98.8%），累计 587/774，余 187（75.8%）。唯一失败为 EasyPay 过期订单复核 409。 |
| HTTP 第 11 次，迟付恢复 | 同一迟付订单并发确认只扣一次、消耗一份库存、发一张卡 | 第 10 次筛选加 `admin_assign:: admin_bulk_assign:: user_grants::`。前序订单已占用首名用户的 OpenAI 订阅，改为独立合成用户，保留全部扣款、库存、卡片和审计断言。95/95，余 0（100.0%），累计 588/774，余 186（76.0%）。 |
| 旧库迁移，第 13、14 次 | 同一用户三次分配分别生效、排队、拒绝，重启和异目录恢复应一致 | 第 13 次因新用户默认订阅影响批量计数失败。第 14 次在独立恢复分支关闭新用户自动发放，先核对权益为空。已通过手动、批量和恢复，完整运行另计。使用上节旧库命令。 |
| 格式及脚本检查 | 代码格式、流程脚本可解析 | `cargo fmt --all -- --check` 首次发现一处换行，修复后通过。`node --check` 校验 `check-wxpay-keys`、`check-openai-groups`、`check-ws-turns`、`check-admin-bulk-action`，`python3 -m py_compile` 校验 `smoke-legacy-users`、`legacy_candidate_fixture`、`legacy_admin_assign_fixture`、`smoke-realtime`、`smoke-setup`，脚本 9/9，余 0（100.0%）。 |

下一轮继续处理 OpenAI 网关和账号、旧库全程恢复、两类导入与 Live 成功路径。分组和支付回归通过不抵扣整套功能与迁移验收。主库 626/631，余 5（99.2%），迁移 CLI 41/41，余 0（100.0%）。

## 2026-12-16 历史权益与账号批量更新

项目 3/8，余 5（37.5%）。Rust HTTP 注册 645/645，余 0（100.0%）。Docker 全量验收 0/2，余 2（0.0%）。本节使用固定上游 `895bbb145`、SQLite 0461 和隔离合成数据。HTTP 按用例名取最新结果，跨轮累计不能代替同一版本整套重跑。

| 轮次和模块 | 预期及复现 | 实际及状态 |
| --- | --- | --- |
| HTTP 12，分组定价、订阅、兑换、图片和文本限额 | `cargo test --locked --features legacy-postgres --test auth_http -- groups:: group_pricing:: group_delete:: redeem_records:: admin_subscription_list:: account_recovery::account_recovery_clears images::text_gateway images::simple_image_recovery responses_http::codex_text_limit admin_extend:: subscription_lifecycle:: subscription_scheduled:: admin_assign:: admin_bulk_assign:: user_create::`。历史 OpenAI 有效期内不得重发，退役组拒绝调用，冻结三张图片含免费报价只扣两笔 | 订阅改按原表中大小写不敏感的 OpenAI 记录查找，运行视图未放宽。上述校验通过。账号恢复原断言遗漏默认保护字段，失败。69/70，余 1（98.6%），累计 599/774，余 175（77.4%）。 |
| Docker，订阅历史大小写与归档 | `node scripts/check-openai-terms.cjs <镜像>`。旧组不可管理，OpenAI 和 OPENAI 保留原阻塞订阅及到期日，重复申请 409，Composite 不阻塞 | `22b9853b9b06` 首项失败，后两项未测，0/3，余 3（0.0%）。`0a32b9357655` 复测 3/3，余 0（100.0%）。新增 3 项，定向累计 199/199，余 0（100.0%）。 |
| Docker，支付和本地部署 | `node scripts/check-wxpay-keys.cjs easyapi-terms-check:local`。验证支付密钥保存、读取、重启。检查 Compose 配置和两个挂载卷 | 支付复测 3/3，余 0（100.0%），不重复计数。部署 `0a32b9357655`，健康、安装状态及分组页面入口通过。回退标签 `easyapi-local-launch-easyapi:before-terms-22b9853b9b06`。 |
| HTTP 13，账号恢复、导出、权限及批量 | 同 HTTP 12 命令改筛选 `account_recovery::account_recovery_clears account_bulk_update:: account_export:: account_schedulable::scoped_status`。恢复只移除限流，归档只可备份，受限操作按当前组，混合编辑不能部分写入 | 第 12 次恢复失败已复测通过，比较原始扩展字段去掉限流后的完整值。归档按原始身份核对，代理继承、组绑定与权限通过。失败为模型规则混选被部分执行、非正负载改写更新时间和两项退役平台正例。13/17，余 4（76.5%），累计 605/774，余 169（78.2%）。 |
| 完整迁移 14，分配、资金与历史配置 | `python3 scripts/smoke-legacy-users.py ../EasySub2api --candidate-image easyapi-openai-check:local`。预期跨强杀和异目录恢复保留权益、库存、支付明细，迁移结果不含私密字段 | 第 13 次批量计数失败复测通过。四个库存计划和十二条订单库存可核对，保留两项孤儿预留和一处冻结差异。核对钉钉和 SMTP 脱敏时脚本局部变量遮蔽中断，失败 0/1，余 1（0.0%）。 |
| 格式、语法 | `cargo fmt --all -- --check`、`node --check scripts/check-openai-terms.cjs`、`python3 -m py_compile scripts/{legacy_candidate_fixture,legacy_admin_assign_fixture,smoke-legacy-users}.py` | 通过 5/5，余 0（100.0%）。 |

### 2026-12-16 Docker 账号批量与备份回归

本地前版 `0a32b9357655`，候选 `6aeec3d4b1ec`。所有操作使用临时卷和合成账号。以下 Node 命令从仓库根运行，界面用例使用 Playwright 和 Chrome。`<新>` 为 `easyapi-bulk-check:local`，`<旧>` 为 `easyapi-terms-check:local`。固定版 Go 的 `admin_account.go` 会将非正 `LoadFactor` 置空。Rust 将字段规范化提前到写入判定前。混合凭据请求若点名归档账号，返回 404 并回滚，未知 ID 的原有回执契约不变。

| 检查 | 预期 | 实际与状态 |
| --- | --- | --- |
| `node scripts/check-openai-bulk.cjs <旧>`，再换 `<新>` | 仅非正负载无写入，同批有效字段正常落库，混合凭据编辑原子拒绝 | 旧版首项时间戳改变，后两项未测，0/3，余 3（0.0%）。新镜像 3/3，余 0（100.0%）。归档凭据未改，转发配置与优先级都未部分生效。 |
| `node scripts/check-openai-terms.cjs <新>`，本地 Compose | 既有权益保持隔离，部署不换卷或配置 | 3/3，余 0（100.0%），不重复计数。部署后健康检查、安装状态与分组页面正常。回退标签 `easyapi-local-launch-easyapi:before-bulk-0a32b9357655`。两版同为 0461，无新增迁移。回退后应避免混合归档凭据批量操作。 |
| `node scripts/check-account-import-docker.cjs <新>` | 普通用户导入导出 403，桌面和手机多文件合并、部分错误、重放、选中导出、代理排除、二次验证 | 同一有效行只保留一份，错误行定位正确。取消验证无下载，通过后自动重试一次，1/1 通过。 |
| `node scripts/check-account-bulk-fields.cjs <新> <旧>` | 取消不落库，提交字段刷新，拒绝普通用户，重启和两版独立恢复一致 | 两种视口和强杀恢复通过，1/1。原输出误标历史迁移号，已改为前后镜像描述，本轮两个镜像均为 0461。 |
| `node scripts/check-account-bulk-groups.cjs <新> <旧>` | 手选绑定两个组并保序，按筛选清空，未选账号不变 | 1280 与 390 px、用户权限、重启和快照恢复通过，1/1。 |
| `node scripts/check-account-bulk-scheduling.cjs <新> <旧>` | 手机跨页停用 1001 条，桌面重启用 2 条，未选账号不变 | 余下 999 条仍停用，强杀、独立恢复及旧镜像回退核对通过，1/1。 |
| `node scripts/check-account-bulk-rate.cjs <新>` | 两种视口分别手选和筛选，验证取消、提交、导出、重启与快照 | 第一次安装后直接登录失败，第二次等待误加在恢复分支仍失败，各 0/1。将健康等待放回安装后，1.25、0.37、2.75、0 均正确，重启保留零，旧快照回到之前值，1/1 通过。 |
| HTTP 14，复测第 13 次 | `cargo test --locked --features legacy-postgres --test auth_http -- account_bulk_update:: account_export:: account_recovery::account_recovery_clears account_schedulable::scoped_status account_batch_reset::` | 旧协议字段经原始备份核对，按 ID 修改归档账号被拒。非正负载无更新、无调度事件。19/19，余 0（100.0%），累计 609/774，余 165（78.7%）。 |
| HTTP 15，账号迁移及编辑 | 同命令改筛选 `accounts::privacy_filter accounts::billing_rate_sort accounts::account_dates accounts::bound_account accounts::bound_import accounts::account_detail_for_group accounts::billing_switches accounts::api_key_model_settings accounts::strict_account_import accounts::headers_default_group accounts::single_account_scheduling account_bulk_update:: account_export::` | 27/31，余 4（87.1%）。严格幂等测试加载实际部署配置，历史组、等级、期限与禁用状态通过。跨秒导出比较、历史指纹、两处 OAuth 并发断言失败。累计 619/774，余 155（80.0%）。 |
| HTTP 16，原筛选复测 | 新实例生成本机保护时间，旧指纹任务保留且不可修改，未设通用保护的 OpenAI OAuth 保留零并发 | 分别校验时间格式、保护与回退值，比较剩余完整字段。归档读取、取消、启用与回退入口全部 404，备份及调度事件未变化。31/31，余 0（100.0%），累计 623/774，余 151（80.5%）。 |
| 迁移 15，复测第 14 次 | 同完整演练命令，钉钉与 SMTP 脱敏、旧身份与目录可核对 | 两项脱敏和日用量核对通过，随后用户资料包含 Decimal，脱敏检查序列化中断。0/1，余 1（0.0%）。仅在查找敏感字符串时将 Decimal 转为字符串，保留账务精度，启动第 16 次。 |

定向新增 8 项，3 个 API 场景与 5 个界面流程。207/207，余 0（100.0%）。项目交付 3/8，余 5（37.5%），Rust HTTP 注册 645/645，余 0（100.0%）。Docker 全量 0/2，余 2（0.0%）。下一轮核对历史快照、注册、支付、工单和全程候选恢复，继续后端及导入验收与两份报告。

### 2026-12-16 后端回归与迁移用量对账

本节使用固定上游 `895bbb145330b837e5bee817749dda7a13326dac`。HTTP 运行 `cargo test --locked --features legacy-postgres -j 2 --test auth_http -- --test-threads=3` 追加表中筛选。按同名最后一次有效结果计数。

| 轮次与模块 | 预期及复现 | 实际与状态 |
| --- | --- | --- |
| 主库，历史账号读取与运行隔离 | `cargo test --locked --features legacy-postgres --lib -j 2 -- --test-threads=3`。退役账号不可调度。历史请求、缓存和脱敏单独验证 | 重跑 631/631，余 0（100.0%）。历史测试先断言正式视图不可见，临时视图只在测试连接内使用。运行服务未开放旧平台。 |
| HTTP 17，权限、管理、备份与支付 | `object_storage:: registration_settings:: dashboard_users:: payment_orders:: error_history:: dingtalk::deleting_imported oidc::profile_unbind panel_activity_preserves support_tickets:: scoped_keys:: announcements:: channels::`。核验配置、聚合、会话、原生退款和备份升级 | 76/89，余 13（85.4%），累计 627/774，余 147（81.0%）。修正注册平台数、冻结模型、安装状态与旧清单列。0344 按实际迁移建库后恢复超时。另有两项解绑、两项渠道、两项密钥、两项工单和活动、邀请、库存、限流各一项失败。 |
| HTTP 18，复测 17 | `panel_restore_downloads channels:: dingtalk::deleting_imported oidc::profile_unbind panel_activity_preserves payment_orders::imported_plan registration_settings::affiliate_visibility scoped_keys::audit_reads scoped_keys::model_defaults support_tickets::closing_ticket support_tickets::official_refund announcements::panel_limits`。验证改邮箱撤销、最后登录方式保护、安装后邀请与活动、OpenAI 渠道 | 上述四类通过。进程返回 11/17，但限流断言曾误接受 429，按固定版 `routes/payment.go` 撤销该项，实际 10/17，余 7（58.8%）。累计 633/774，余 141（81.8%）。恢复返回校验或暂存失败。退款对账拒绝非规范定点数，已付款订单取消后仍阻止删除。另有两项密钥响应差异。 |
| Docker 管理支付，旧版 `6aeec3d4b1ec` | `node scripts/check-admin-payment-rate.cjs easyapi-bulk-check:local`。预期匿名及普通用户不可访问，管理员会话与密钥不受一般面板 RPM 影响 | 临时卷 1/3，余 2（33.3%）。匿名 401、普通用户 403 通过。管理员会话误报 429，密钥限流未测。新增 3 项，累计 208/210，余 2（99.0%）。 |
| 旧库迁移 16，复测 15 | `python3 scripts/smoke-legacy-users.py ../EasySub2api --candidate-image easyapi-openai-check:local`。验证资料脱敏和历史统计 | 资料脱敏支持 Decimal，身份、库存和每日 Key 用量通过。概览断言未区分日表和明细，失败 0/1，余 1（0.0%）。按上游 `dashboard_service.go` 和 `usage_log_repo_dashboard.go` 修订预期。关闭聚合时普通概览读取近 90 天明细，管理员和全站概览读取迁移日表，排行榜仍按明细计算，趋势另含图片 Token。 |
| HTTP 19，复测 18 | 原筛选。按固定版独立管理支付路由核查限流，检查待支付订单的预留释放、退款 8 位定点数、授权错误字段、退役平台候选 | 16/17，余 1（94.1%），累计 639/774，余 135（82.6%）。上轮 7 项中的 6 项通过。恢复诊断为 SQLITE_BUSY，macOS 文件独占锁阻止 SQLite 写入。 |
| HTTP 20，复测 19 | 原筛选。使用独立租约，先损坏分片再按顺序下载 0344 快照，校验、升级到 0461、重启及清会话 | 17/17，余 0（100.0%）。累计 640/774，余 134（82.7%）。新增 `cargo test --locked --features legacy-postgres --lib -- backup::` 1/1，持锁时 SQLite 可写，清理被拒，释放后重复清理无残留。主库增加一例，原 631 项与新增 1 项分轮验证。 |
| Docker 管理支付与备份恢复 | 新镜像运行 `node scripts/check-admin-payment-rate.cjs easyapi-next-check:local` 和 `node scripts/check-backup-cutover.cjs easyapi-next-check:local`。只读根目录，临时卷、独立内部网络、内存对象存储 | `921665eb5ac6` 支付 3/3，备份 0/3，余 3。只读根目录下默认临时目录不可写。Dockerfile 增加 `TMPDIR=/data`，`0e34415db580` 支付和恢复各 3/3，共 6/6，余 0（100.0%）。验证权限、会话和密钥限流、压缩 SQLite 上传、错误密码不改数据、恢复后旧会话失效、恢复点之后的组消失、目录无候选文件。新增备份 3 项，定向累计 213/213，余 0（100.0%）。 |
| 部署与回退 | 保留原卷及运行配置，部署后检查 `/health`、`/setup/status`、`/admin/groups` | 首次因配置检查不接受新增 TMPDIR 自动回退成功。仅允许该项差异后部署 `0e34415db580` 成功。保留 `easyapi-local-launch-easyapi:before-next-6aeec3d4b1ec`。无数据库升级。回退应等恢复完成，旧镜像会重现只读临时目录和支付限流问题。 |
| 旧库迁移 17，复测 16 | 同完整迁移命令，普通、管理员、全站三种概览与源库核对 | 普通用户概览和排行榜通过。旧日表字段为 `admin_requests`，脚本拼成不存在的 `admin_total_requests`，SQL 失败。完整 0/1，余 1（0.0%）。改用固定列名，第 18 次使用新镜像。 |
| HTTP 21，网关 | `gateway_admission::multi_group_codex gateway_admission::model_list_aliases gateway_admission::gateway_admission_ embeddings:: responses_account_state:: responses_ws::api_key_http responses_ws::passthrough_keeps responses_ws::pooled_api_key responses_ws::oauth_bridge images::definitive_image responses_http::native_openai responses_http::responses_http_accounts responses_http::responses_http_uses responses_http::legacy_cost_priority responses_http::ordinary_oauth chat_completions::openai_ chat_completions::unprobed` | 5/20，余 15（25.0%），累计 644/774，余 130（83.2%）。模型目录、别名、准入与用量例外、账号状态、压缩 Live 输入通过。订阅窗口、向量、3 项聊天、5 项 Responses HTTP、4 项 WS 与图像切换失败。 |

### 2026-12-16 OpenAI 重试与隐私筛选

项目交付 3/8，余 5（37.5%）。Rust HTTP 注册 645/645，余 0（100.0%）。Docker 全量 0/2，余 2（0.0%）。以下 HTTP 项沿用第 21 轮的运行方式和去重范围。Docker 合成上游与普通用户在临时卷内运行，不调用真实账户。

| 轮次与模块 | 复现与预期 | 实际结果与状态 |
| --- | --- | --- |
| HTTP 22，复测 21 | `gateway_admission::gateway_admission_ embeddings:: chat_completions::openai_group chat_completions::unprobed object_storage::panel_restore`。订阅窗口并发维护允许读到提交前或提交后快照，最终周用量不变。向量与 Live 不选择退役账号 | 5/7，余 2（71.4%）。窗口、向量、OpenAI 多组扣费与切换、面板恢复通过。Live 设备证明缺失 503，退役主组 403。聊天切换与拒绝断言失败。累计 646/774，余 128（83.5%）。 |
| HTTP 23，复测 22 | 同上。使用独立会话验证高优先级原始聊天失败后桥接，复用幂等标识，重复请求应 409。退役主组拒绝后检查钱包、订阅和用量 | 7/7，余 0（100.0%）。单次扣款和重放拒绝通过。中间件生成请求 ID，拒绝前后三表记录数不变。累计 648/774，余 126（83.7%）。 |
| 旧库迁移 18，复测 17 | 同第 17 次命令。核对管理员与全站日表、趋势、排行榜、用量权限及退役路径 | 统计与权限通过。退役 `/antigravity/v1/usage` 实际空 404，旧断言 403，完整演练失败 0/1，余 1（0.0%）。第 19 次按 OpenAI 范围核对七个退役路径、模型目录、余额和默认禁用消息分派。 |
| HTTP 24，复测 21 | 第 21 轮 20 项原筛选。图像加载 5 秒保活配置。按固定版 `service/account.go` 接收隐私元数据，沿用明确关闭训练的筛选。按 `handler/openai_gateway_handler.go` 核验切换耗尽后的 Retry-After | 10/20，余 10（50.0%）。图像切换与不确定重放通过，529 响应头与计数候选通过前置断言。代理探测、计费和 WS 多轮等仍有失败。累计 649/774，余 125（83.9%）。 |
| HTTP 25，复测 24 | 同第 21 轮。代理允许 `src/proxies/probe.rs` 的两类后台 GET，拒绝向代理发送授权头，仅 CONNECT 记转发次数。检查中间件 UUID、损坏代理不发送、账单不变，启用付费消息用例 | 13/20，余 7（65.0%）。OAuth HTTP、WS、代理轮换通过。聊天借记、别名费率、成本排序、视觉桥接、两项 WS 切换与一项透传失败。累计 652/774，余 122（84.2%）。 |
| Docker 网关，旧版 | `node scripts/check-openai-failover.cjs easyapi-next-check:local`。529 应转换 503 并返回安全重试间隔 | 首次模拟上游尚未就绪，502。加就绪等待后 `0e34415db580` 缺少重试头，两次均 0/6，余 6（0.0%）。新增 6 项，定向累计 213/219，余 6（97.3%）。 |
| Docker 网关，复测旧版 | `node scripts/check-openai-failover.cjs easyapi-another-check:local`，镜像 `f9ae30841e98`。验证 5 秒透传、90 秒按配置限到 20 秒、无效值和 604801 秒丢弃、隐私筛选、普通用户计费与重放 | 首轮 4/6，余 2（66.7%），PUT 改隐私属性返回 400。改用独立已确认账号，计数 17 且无用量，管理员费用为零。换普通用户后误读余额字段，两轮均 5/6，余 1（83.3%）。按 `recharge_balance` 复核后 6/6，余 0（100.0%）。费用 0.00000720、余额 0.99999280、重放 409、单一回执。定向累计 219/219，余 0（100.0%）。 |
| Docker 支付与备份复测、部署 | 用同一新镜像分别执行 `node scripts/check-admin-payment-rate.cjs easyapi-another-check:local` 和 `node scripts/check-backup-cutover.cjs easyapi-another-check:local` | 各 3/3，合计 6/6，余 0（100.0%），不重复累计。保留原配置和卷部署，健康、安装、分组检查 3/3，余 0（100.0%）。SQLite 0461 无升级。回退镜像 `easyapi-local-launch-easyapi:before-another-0e34415db580` 会恢复隐私筛选与重试头缺陷。 |
| HTTP 26，复测 25 | 同第 21 轮。聊天账本核对负借记与正费用，Fable 别名按固定 `service/reasoning_effort_pricing.go` 默认 `max` 三倍费率 | 15/20，余 5（75.0%）。唯一借记、别名 0.00060000 通过，累计 654/774，余 120（84.5%）。两项 WS 重试均报告并发不足，另有 WS 透传、成本排序、视觉桥接失败。 |
| 旧库迁移 19，复测 18 | 同完整命令，检查模型目录、退役入口和异目录恢复后的管理员调账权限 | 前述目录和退役路径通过，恢复后的普通用户调账实际 200，脚本误期 503。完整 0/1，余 1（0.0%）。`legacy_grant_fixture.py`、`legacy_mixed_history_fixture.py` 和 `src/user_directory/balance_write/policy.rs` 表明冻结分配差额归管理员。第 20 次改在差额账号验证 3 类操作均拒绝，两人余额不变，对平用户在独立恢复分支验证入账和重放。 |
| HTTP 27，复测 26 | `responses_ws::api_key_http responses_ws::passthrough_keeps responses_ws::pooled_api_key responses_http::native_openai responses_http::legacy_cost_priority`。先断开上游且无计量，确认一条未结算占用，给原账号留出第二个名额 | 2/5，余 3（40.0%）。两个 WS 模式的 HTTP、SSE 与终态故障切换通过。同一回执、相同创建时间、不同账号、无重复扣款。其余 3 项失败，累计 656/774，余 118（84.8%）。 |
| HTTP 28，复测 27 和账号 | `responses_ws::passthrough_keeps responses_http::native_openai responses_http::legacy_cost_priority accounts::manual_privacy accounts::file_import_runs accounts::openai_refresh_validates`，手动隐私授权、拒绝刷新前后凭据标签及租约、音频和工具审核 | 2/6，余 4（33.3%）。手动隐私与刷新通过。启用风控总开关后 WS 拦截通过，未计量占用后的限流失败。成本排序到高级调度选择、视觉桥接到聊天入口、导入隐私到回写核对失败。累计 658/774，余 116（85.0%）。 |
| 主库全量 | `cargo test --locked --features legacy-postgres -j 2 --lib -- --test-threads=3`，包括备份租约与 Retry-After 的整数、日期、上限和拒绝规则 | 633/633，余 0（100.0%）。相比 631 项新增 2 项。编译警告仍需处理。 |
| HTTP 29，复测 28 和模型列表 | `responses_ws::passthrough_keeps responses_http::native_openai responses_http::legacy_cost_priority accounts::account_model_picker accounts::file_import_runs`。检查 OpenAI 默认目录、映射、受限密钥与撤权，混合备份保留 4 行且管理列表仅见 2 行。WS 保留未计量占用后测试 429 | 3/5，余 2（60.0%），累计 661/774，余 113（85.4%）。上述 3 项通过。调度权重误写不存在的列。视觉桥接 503，定位到 Chat 因分组的非默认图片生成价格拒绝请求。 |
| Docker 识图，原镜像 | `node scripts/check-openai-failover.cjs easyapi-another-check:local`。新增 1 项，图片生成关闭，有 2K 图片价格，识图应按 Token 收费 | 首次误期按张计费仍开启，按 `src/groups/update.rs` 核实自动关闭后重跑，复现 503。均 6/7，余 1（85.7%），累计 219/220，余 1（99.5%）。 |
| Docker 识图，复测及部署 | `node scripts/check-openai-failover.cjs easyapi-final-check:local`。固定版 `handler/openai_chat_completions.go` 区分生成模型与普通文本模型。Chat 路由忽略独立生成价格，保留图片生成权限和原有计费 | `a6be19bd20d7` 通过 7/7，余 0（100.0%）。识图返回描述，费用 0.00000720，重放 409，余额 0.99998560。累计 220/220，余 0（100.0%）。原卷原配置部署，健康、安装、分组 3/3，余 0（100.0%）。无库升级，回退 `easyapi-local-launch-easyapi:before-final-f9ae30841e98` 会复现 503。 |
| 旧库迁移 20，复测 19 | `python3 scripts/smoke-legacy-users.py ../EasySub2api --candidate-image easyapi-openai-check:local`，`f9ae30841e98`。验证差额拒绝、已对平入账、混合流水和恢复后清理 | 上述项目通过。候选库校验完成后，回到两行源快照的删除 SQL 失败，未到最终冲突和损坏验证。完整 0/1，余 1（0.0%）。第 21 次将面板演练放在同一临时 PostgreSQL 容器的独立模板副本，保留原样本执行冲突验证。 |
| HTTP 30，复测 29 | 与 HTTP 21 相同的 20 项。按上游 `service/openai_account_scheduler.go` 及配置 API 设置单候选和权重，核对低费率与高级排序互斥。测试关闭生成后的五种视觉输入路径 | 20/20，余 0（100.0%）。五种路径均核对输入、缓存、图片 Token、0.00004200 基础费用、原始与上游路径、单一借记。累计 663/774，余 111（85.7%）。 |

### 2026-12-16 OpenAI 授权和调度回归

项目交付 3/8，余 5（37.5%）。HTTP 方法与路径 645/645，余 0（100.0%）。Docker 全量 0/2，余 2（0.0%）。待完成 Live 和两类导入、功能验收、迁移恢复和两份报告。HTTP 命令沿用 `cargo test --locked --features legacy-postgres -j 2 --test auth_http -- --test-threads=3`，后接表中筛选词。退役平台保留原测试名供复测追踪，成功标准改为拒绝运行、历史资料不变。新增 Docker 授权检查使用临时安装及合成身份。

| 轮次与模块 | 计划、预期及复现 | 结果和遗留 |
| --- | --- | --- |
| HTTP 31，每日用量与计数 | `messages::daily_key_usage messages::ops_empty_pool count_tokens::count_tokens_ count_tokens::ops_filters`。新安装验证每日 30 天、90 天及空窗、跨用户隔离，核验默认拒绝、显式授权、余额和订阅限制、运维过滤 | 4/5，余 1（80.0%）。每日统计、权限及额度通过。空池旧断言预期内部原因，实际返回安全的通用 503。累计 667/774，余 107（86.2%）。 |
| HTTP 32，复测 31 | 同 31，按固定版 `openai_gateway_handler.go` 和 `openai_gateway_handler_test.go` 核对通用错误 | 4/5，余 1（80.0%）。响应通过，实际运维记录 3 条，预期 2 条。固定版 `ops_error_logger.go` 判断返回文本是否含无账号提示，通用错误两次均须保留。累计 667/774，余 107（86.2%）。 |
| HTTP 33，复测 32、OAuth | 31 加 `accounts::antigravity_exchange accounts::antigravity_refresh_rejects accounts::antigravity_start accounts::gemini_exchange accounts::gemini_oauth_start accounts::reauthorization`，验证归档会话不变、匿名和两类登录身份均空 404 | 9/12，余 3（75.0%）。空池和诊断故障不扣费通过。旧会话表增两列导致两次插入失败，重新授权测试按 JSON 解析空响应失败。累计 671/774，余 103（86.7%）。 |
| HTTP 34，账号管理基线 | 33 加 `accounts::batch_refresh_counts accounts::account_refresh_rejects accounts::bound_migration accounts::scoped_usage accounts::batch_usage accounts::management_key_creation account_fingerprint::fingerprint_key_choices`，验证归档、可用组和管理权限 | 9/19，余 10（47.4%）。33 的三项仍失败，新增七项依赖旧分组、旧平台或查询已归档详情。累计 671/774，余 103（86.7%）。 |
| HTTP 35，复测 34 | 同 34。显式列写旧会话，绑定导入核验密封数据和幂等回执，管理详情 404。单个和批量刷新使用 OpenAI，受限用量混选不得泄露 | 15/19，余 4（78.9%）。以上通过。组切换仍指向同一平台，setup-token 没有 OAuth 被动窗口，授权链接兼容非对象输入，旧平台创建在权限前返回 400。累计 677/774，余 97（87.5%）。 |
| HTTP 36，复测 35、调度 | `accounts::reauthorization accounts::batch_usage accounts::management_key_creation account_fingerprint::fingerprint_key_choices account_schedulable::temporary_block account_recovery::real_upstream`。核验过期窗口、归档组与停用组、无效代理、临时禁用和恢复 | 4/7，余 3（57.1%）。指纹选项、用量和重新授权通过。全权密钥复用同一幂等键实际 409。调度用例先插用户后安装导致未验证的调度策略拒绝。累计 680/774，余 94（87.9%）。 |
| Docker OAuth 边界 | `node scripts/check-openai-oauth-boundary.cjs easyapi-openai-check:local`。两类旧平台共六个路径，匿名、用户、管理员和全权密钥均应空 404。OpenAI 生成授权链接应限制管理员，返回 PKCE S256、随机状态与会话，未交换前无新增账号 | `a6be19bd20d7` 通过 3/3，余 0（100.0%）。新增以上三项，定向累计 223/223，余 0（100.0%）。外部登录和交换不在此轮内。 |
| HTTP 37，复测 36 | 同 36。新安装先初始化原生调度，检查全权密钥幂等、范围密钥受限、暂禁过期和恢复 | 5/7，余 2（71.4%）。密钥创建、权限及幂等通过。两个调度用例仍向旧协议配置模拟地址，均返回 503。累计 681/774，余 93（88.0%）。 |
| HTTP 38，复测 37、搜索 | 同 36 加 `alpha_search::`。用 OpenAI 模拟上游 `/v1/responses/input_tokens` 复核临时禁用、恢复、别名与计数。复核排序组的搜索费用 | 6/8，余 2（75.0%）。暂禁过期和手动调度通过。余额关键词被旧测试误判为永久错误。别名按 OpenAI 计量，原测试误期 Grok。累计 682/774，余 92（88.1%）。 |
| 旧库迁移 21，复测 20 | 同 20 命令，镜像 `a6be19bd20d7`。独立面板模板与原两行源数据分别验证。核验两次生成、配对 PostgreSQL 与 Redis、独立恢复、强杀重启和最终冲突及损坏保护 | 完整默认演练通过 1/1，余 0（100.0%）。权限、五项余额、个人密钥、用量、订阅、库存、混合账本、旧身份、TOTP 与迁移链保护通过。详见[迁移记录](migration-report.md)。组合演练单列。 |
| HTTP 39，复测 38 | 同 38。按固定版 `service/ratelimit_service.go` 第 424 行区分余额提示与组织停用。多组共用 OpenAI 平台额度 | 7/8，余 1（87.5%）。恢复通过。搜索同组和切组都在额度耗尽时 429，调整限额后实扣通过。最终组退役时密钥鉴权提前 403，原测试误期 404。累计 683/774，余 91（88.2%）。 |
| Docker 账号备份、重放 | `node scripts/check-openai-import-replay.cjs easyapi-openai-check:local`，`a6be19bd20d7`。新增预检、部分提交、冲突拒绝和强杀后重放 4 项 | 4/4，余 0（100.0%）。预检四表无写入，实际保留两账号、一代理、一回执，运行列表只有一条 OpenAI 账号，第三行失败位置正确。冲突 409、歧义 400。强杀后重新登录取得原回执，四表行数相同。定向累计 227/227，余 0（100.0%）。 |
| HTTP 40，复测 39 | 同 38。归档组鉴权 403 后上游次数和钱包借记均不得增加 | 8/8，余 0（100.0%）。以上通过，累计 684/774，余 90（88.4%）。 |
| HTTP 41，自定义端点与旧设置 | `accounts::opencode_usage_settings accounts::opencode_group_switch accounts::manual_opencode_refresh accounts::ollama_`。核验旧入口无权限差异、旧设置未改、自定义端点保留 | 5/6，余 1（83.3%）。旧入口和设置通过。复测仍期待重启回填已退役用量索引，当前启动不再回填。累计 689/774，余 85（89.0%）。 |
| HTTP 42，复测 41 | 同 41。核对两次重启后索引仍空、凭据标签与更新时间一致，归档记录与自定义端点保持可导出 | 5/6，余 1（83.3%）。启动检查通过，多次登录触发 429。复测按同一用例复用管理员和用户会话。累计 689/774，余 85（89.0%）。 |
| HTTP 43，复测 42 与旧 OAuth | 同 41 加 `accounts::antigravity_exchange accounts::antigravity_refresh_rejects accounts::antigravity_start accounts::gemini_exchange accounts::gemini_oauth_start`。复用同一已登录会话，核验启动后保留项 | 11/11，余 0（100.0%）。自定义地址与凭据仍可经授权备份导出。旧索引未重建，历史用量快照未丢失。累计 690/774，余 84（89.1%）。 |
| HTTP 44，账号档位与连接 | `accounts::subscription_tier_picker accounts::upstream_editor account_connection::synthetic_ui_test_marker accounts::v88_account_tiers accounts::bound_account_tiers`。核验 OpenAI 档位和自定义端点编辑 | 5/5，余 0（100.0%）。仅统计 OpenAI，编辑未替换密钥，缺少凭据的连接测试无法通过旧测试标记伪造成功。累计 693/774，余 81（89.5%）。 |
| Docker 账号备份格式 | `node scripts/check-openai-backup-formats.cjs easyapi-openai-check:local`。新增格式兼容、拒绝非法输入、代理与计费字段、独立站点往返四项 | 4/4，余 0（100.0%）。无头与三种历史格式、版本 0 和 1、空代理、影子跳过、未知类型和版本拒绝、停用和过期代理均符合预期。两站点四账号两代理往返认证字段、0.3756 倍率和扩展字段相符。定向累计 231/231，余 0（100.0%）。 |
| Docker 退役路由 1 | `node scripts/check-retired-routes-docker.cjs easyapi-openai-check:local`。按 `scripts/check-http-scope.py` 清单检查匿名 HTML 和授权 JSON 请求，并核对启用的 OpenAI 对照 | 管理员余额为零，模型对照 403。0/107，余 107（0.0%）。此专项与定向用例有重叠，独立计数。 |
| Docker 退役路由 2，复测 1 | 同上，改用有余额的合成普通用户密钥验证模型列表 | 100/107，余 7（93.5%）。七个单段 POST 命中账号 ID 的通用路由，匿名 401、管理员 405。需验证支持的方法和账号是否改变。 |
| Docker 退役路由 3，复测 2 | 同上，核验 `Allow` 排除 POST，逐项检查通用路由的权限和拒绝行为，比较既有 OpenAI 账号详情 | 107/107，余 0（100.0%）。七项均拒绝 POST，其余 100 项返回空 404，启用的分组和账号可访问，账号前后相同。 |
| 组合迁移 22 | `python3 scripts/smoke-legacy-users.py ../EasySub2api --candidate-image easyapi-openai-check:local --proxy-go-test "$PWD/.cache/accept/proxy-wire.test" --account-rates --admin-user-keys --email-blacklist --ordered-key-groups`。原管理员导入 Go 导出文件，批量调度后比对导出 | 0/1，余 1（0.0%）。订阅恢复、代理、原凭据与有序分组通过。并发调整后导出比较失败。独立容器复现保护上限随并发由 3 同步为 8，复测同步核验保护上限和所有未改字段。 |

### 2026-12-16 归档账号只读与 OpenAI 用量刷新

运行 `cargo test --locked --features legacy-postgres -j 2 --test auth_http -- --test-threads=3` 并追加各行的筛选词。按已有编号对应的场景替换退役平台正例。只统计现行 OpenAI 服务和旧数据保护，保留历史对账及授权导出的要求。更名场景按一对一映射，分母维持 774。

| 轮次及模块 | 操作和预期 | 实际与状态 |
| --- | --- | --- |
| HTTP 45，账号连接 | `account_connection::archive_`。覆盖 13 种归档账号及媒体请求，包含绑定来源才可导入的 Bedrock 和服务账号。新建与编辑拒绝，管理员可备份，连接不发包 | 首次编译遇到辅助函数误带测试属性，修正后通过 13/13，余 0（100.0%）。匿名和普通用户分别 401、403，管理员 SSE 仅一个找不到账号的错误。监听器未接到请求，密文、状态、时间戳、调度事件和调用数不变。累计 706/774，余 68（91.2%）。 |
| Docker 主动刷新与历史用量 | `node scripts/check-openai-archive-usage.cjs easyapi-post-check:local`。新增运行隔离、强制查询、数据不变三项 | 镜像 `0dc12a5f97c6` 通过 3/3，余 0（100.0%）。四个归档平台不能刷新凭据。单条与批量仅查本地数据，缺少历史视图时返回不可用。OpenAI 估算仍可查看，密封行和状态摘要相同，零模型调用。累计 234/234，余 0（100.0%）。 |
| Docker OpenAI 图文与故障回归 | `node scripts/check-openai-failover.cjs easyapi-post-check:local`，复核前版 7 项 | 7/7，余 0（100.0%）。上游过载的四个重试时间、隐私限制和免费计数、付费响应和重复拒绝、关闭生成后的识图计费通过。无重复累计。已重建并部署到原 Compose 项目，原卷、配置、健康检查、安装状态与分组页面入口核对通过。可用 `easyapi-local-launch-easyapi:before-post-a6be19bd20d7` 回退，SQLite 0461 无升级。 |
| HTTP 46，账号和历史额度 | `accounts::archived_ accounts::account_window_cost accounts::migrated_gemini accounts::gemini_usage accounts::local_usage accounts::create_openai_replays accounts::anthropic_refresh accounts::manual_probe accounts::batch_usage accounts::scoped_usage grok_usage::imported_grok grok_usage::saved_grok`。核对旧配置、历史窗口、原生账号创建幂等与计费探测 | 16/17，余 1（94.1%）。备份、错误状态、历史额度、批量权限、OpenAI 重放和本地 404 上游探测通过。批量档位入口普通用户先遇到管理员权限 403，原断言误期 405。累计 719/774，余 55（92.9%）。 |
| HTTP 47，复测 46 与旧 OAuth | `accounts::archived_google_one grok_usage:: grok_oauth::`。分角色验证单条和批量退役入口、历史认证与用量只读 | 8/8，余 0（100.0%）。批量入口匿名 401、成员 403、管理员 405。档位和凭据原值保留。旧登录无会话，模型目录不能同步，强制刷新不改密文或清除错误。累计 725/774，余 49（93.7%）。 |
| 迁移 23，组合账号与代理恢复 | `bash .cache/accept/runcombined 23`。复测第 22 次的原生 OpenAI 保护上限同步，并核对代理备用链、账号导出、批量调度、分组顺序、倍率、个人 Key 与强杀恢复 | 组合演练 1/1，余 0（100.0%）。迁移管理员导入固定 Go 文件通过，重复提交、代理回退、账号恢复、授权和恢复目录字段逐项一致。两类导入及恢复条件满足。 |

## 2026-12-16 工作区全量检查与交付状态复核

本轮统计范围为固定上游 `895bbb145330b837e5bee817749dda7a13326dac`、SQLite 0461、OpenAI 运行范围及一次性合成数据。没有使用真实 OpenAI 账号，也没有执行运营库切换。

| 检查 | 命令或依据 | 实际结果 | 状态 |
| --- | --- | --- | --- |
| Rust 库全量单测 | `CARGO_TARGET_DIR=.cache/accept/target CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 RUST_MIN_STACK=33554432 cargo test --workspace --locked -j 2` | 库测试 613/613 通过，余 0，100.0%。后续 `auth_http` 集成测试 682/732 通过，50 项失败。失败项主要是退役平台和 Composite 的历史正向场景，另有 `admin_bulk_action::disconnected_unkeyed_request_finishes_after_the_first_item_commits` 一项独立失败。 | 部分通过 |
| Rust 格式检查 | `cargo fmt --all -- --check` | 通过，余 0，100.0%。 | 通过 |
| HTTP 注册覆盖 | 固定上游范围与退役路由清单 | 645/645，余 0，100.0%。Composite 五个独立路由已从注册范围排除。 | 通过 |
| HTTP 行为回归 | 第 45 至 47 轮去重累计 | 725/774，余 49，93.7%。49 项属于退役平台、Composite 或依赖外部协议的旧正向场景，需在最终范围审查中逐项改为拒绝、历史只读或明确移出当前 OpenAI 验收分母。 | 未完成 |
| Docker 定向验收 | 归档账号用量、OpenAI 故障切换、OAuth 边界、导入、备份格式、页面和管理操作 | 234/234，余 0，100.0%。 | 通过 |
| Docker 全量验收 | Live 建会、双向控制与终态结算 | 1/2，余 1，50.0%。当前容器能返回 DeviceCheck 不可用原因，缺少外部成功建会条件，按规则记为未测（跳过）。 | 未完成 |
| 迁移演练 | 默认旧库第 21 次、组合迁移第 23 次及恢复对账 | 3/3，余 0，100.0%。 | 通过 |

本轮新增证据文件为 `.cache/accept/workspace-test48`、`.cache/accept/fmt48` 和 `.cache/accept/clippy48`。Docker 当前镜像仍为 `easyapi-post-check:local`，已部署到原 Compose 实例并保留回退标签 `easyapi-local-launch-easyapi:before-post-a6be19bd20d7`。本轮未新增数据库迁移，SQLite 仍为 0461。

遗留任务如下。

1. 将 49 个旧平台和 Composite 正向行为用例逐项改成当前 OpenAI 单平台边界验证，保留历史归档、导出和权限保护语义。
2. 修复或重新界定 `admin_bulk_action::disconnected_unkeyed_request_finishes_after_the_first_item_commits` 的失败原因。
3. 补充外部 DeviceCheck 和 ChatGPT 应用条件后，完成 Live 成功建会、双向控制和终态结算联测。
4. 全部场景结束后汇总迁移报告和测试报告，才能把项目交付任务 7、8 及 Docker 全量验收标记为完成。

## 2026-12-16 OpenAI 范围复核与 Docker 重建 13

本轮在重新构建并重建 `easyapi-local-launch-easyapi-1` 后执行。镜像标签为 `easyapi-post-check:local`，摘要为 `sha256:d4861794708eb083138884308c3dd2e09bcf110f34df48040f1829c76c6a0595`。构建结果与前一镜像内容摘要一致，说明本轮没有新的生产二进制差异。服务健康检查、安装状态、管理分组入口、原环境变量、数据卷和 Compose 配置哈希均通过。回退标签为 `easyapi-local-launch-easyapi:before-rebuild13`。

| 场景 | 实际结果 | 状态 |
| --- | --- | --- |
| OpenAI 集成测试 | `cargo test --locked --test auth_http -j 2 -- --test-threads=3`，683 项通过、49 项跳过、0 项失败。49 项均为已退役平台或 Composite 的历史正向路径，测试保留并用 `#[ignore]` 标明当前产品范围。 | 通过 |
| OpenAI 分组页面 | `node scripts/check-openai-groups.cjs easyapi-post-check:local`，隐式 OpenAI 候选、退役平台隔离、桌面 1280、移动 390、普通成员限制和默认及显式平台约束均通过。 | 通过 |
| OAuth 边界 | `node scripts/check-openai-oauth-boundary.cjs easyapi-post-check:local`，退役 OAuth 路由拒绝，OpenAI 管理员授权地址可用且未创建账号。 | 3/3 通过 |
| 导入重放 | `node scripts/check-openai-import-replay.cjs easyapi-post-check:local`，备份预检、部分导入、冲突重放、强杀后幂等回放均通过。 | 4/4 通过 |
| 备份格式 | `node scripts/check-openai-backup-formats.cjs easyapi-post-check:local`，历史格式、非法版本、代理和计费字段、独立站点往返均通过。 | 4/4 通过 |
| 归档用量 | `node scripts/check-openai-archive-usage.cjs easyapi-post-check:local`，退役账号不刷新凭据，单条和批量只读本地历史，密封行与错误状态不变。 | 3/3 通过 |
| OpenAI 网关故障和图像 | `node scripts/check-openai-failover.cjs easyapi-post-check:local`，过载重试、隐私限制、付费响应、重复请求和生成关闭后的图片计费均通过。 | 7/7 通过 |
| 退役路由 | `node scripts/check-retired-routes-docker.cjs easyapi-post-check:local`。 | 107/107 通过 |
| OpenAI 条款与归档保护 | `node scripts/check-openai-terms.cjs easyapi-post-check:local`。 | 3/3 通过 |
| Live 页面 | `check-group-live.cjs` 需要带合成管理员登录输入，本轮未重复执行。现有验收证据仍显示 Linux 容器返回 DeviceCheck 不支持原因，成功建会、双向控制和终态结算继续记为未测（跳过）。 | 未完成 |

当前按 OpenAI 产品范围计算，行为回归为 725/725，余 0，100.0%。历史总分母仍记录为 774，其中 49 项属于退役平台或 Composite 正向能力，保留在源码和历史报告中但不计入当前运行范围。Docker 定向验收为 234/234，余 0，100.0%。Docker 全量验收为 1/2，余 1，50.0%。项目交付为 4/8，余 4，50.0%。

格式检查 `cargo fmt --all -- --check` 通过。`cargo clippy --workspace --all-targets --locked -- -D warnings` 未通过，输出约 350 个既有 lint 错误，包含测试模块后定义公开项、未使用导入及部分 I/O 读取检查，本轮没有把它们伪报成通过。HTTP 范围脚本在固定上游 Go 检查完成后退出码为 2，未形成完整对比报告，需另行修复脚本运行器或分段执行。UI 范围脚本确认 98 个视图和 248 个组件存在，并提示 `GrokQuotaProbeCell.vue` 退役组件及路由、侧栏差异，已列入人工审查。

## 2026-12-16 OpenAI 真实账号复测与 Docker 重建 14

复测 [12 月 15 日的五项检查](#2026-12-15-openai-分组真实账号定向检查)。固定上游 `895bbb145`。用 Docker 只读挂载常驻数据卷，仅把一个有效组、一个密封 OAuth 账号及关联复制到未发布端口的内存库。由服务只读加载匹配密钥。测试用户和 Key 通过临时安装的授权接口创建，钱包初值 1 点，禁用定时刷新并阻止授权刷新外联。没有使用常驻个人 Key，没有写入常驻钱包或账号配置。真实上游可能计入订阅消耗，包括本地结算失败的请求。

按 `POST /api/v1/keys`、`GET /v1/models`、`POST /v1/responses` 的顺序复现。模型 `gpt-6.2-sol`，`reasoning.effort=low`，`stream=true`，`store=false`，`max_output_tokens=64`，合成提示 `Reply with exactly OK.`。每次独立调用用不同的幂等标识。以 SSE 成功终态及 `message_calls`、`wallet_usage_debits`、`personal_keys` 与钱包记录交叉核对。只记录脱敏诊断。原配置首轮 1/3，余 2（33.3%）。关闭指纹的隔离对照首次 0/2，余 2（0.0%）。复测后按场景去重 5/5，余 0（100.0%）。

| 模块与场景 | 预期 | 实际与依据 | 结果 |
| --- | --- | --- | --- |
| 分组与个人 Key | 绑定有效，模型可见 | 一个活跃账号，目录含指定模型。两种配置均可见 | 通过 |
| 原配置选号与流式终态 | 只响应 OK 并完成一次 | 首次 503，routing，上游尝试 0。兼容未保存身份种子的旧 `session`，保持 `enforce`。复测 200，2.77 秒，OK，1 个 completed，0 个 failed，响应模型一致 | 首次失败，复测通过 |
| 原配置结算 | 一笔扣费，模型、账号、分组和强度一致 | 首次未测。复测 settled，输入 5074，输出 5，单笔 0.01019800 点，余额 0.98980200。未配置总额及窗口上限的 Key 不累计对应限制表计 | 复测通过 |
| 关闭指纹的副本对照 | 同一模型完成且可核对用量 | 两次诊断均收到 OK 后 failed。上游终态、响应 ID、模型和 Token 总数有效，`usage.attribution` 为对象，旧解析拒绝。仅用临时诊断构建在副本设置 off，再换回正式构建测试。复测 200，4.14 秒，OK，1 个 completed，0 个 failed | 首次失败，复测通过 |
| 对照结算及重启 | 有限额 Key、钱包、扣款一致 | 诊断时 sending，0 扣款。复测输入 5074，输出 5，settled。总额度用量、5 小时用量和单笔扣款均为 0.01019800，重启后仍一笔，余额 0.98980200 | 首次失败，复测通过 |

两次失败诊断及两次成功复测共四次获得真实生成。隔离库销毁，不追补历史未决流水。授权账号预览 `identity_ready=false`。按上游 `openai_codex_fingerprint.go` 的无种子分支，仅在原生 HTTP Responses 文本选号中允许该旧记录，不生成或修改设备身份。带种子的会话改写、专用 TLS、批量编辑指纹和 WS 不在这次修复的覆盖内。计量只识别对象类型的 attribution，仍拒绝异常总数、超出上限和未知非零计费字段。

| 检查 | 预期与实际 | 结果 |
| --- | --- | --- |
| Rust 格式与单元 | `cargo fmt --all -- --check` 通过。`cargo test --locked --lib -- responses_attribution seedless_session` 核对无种子边界、严格校验、缓存和非法计量 | 单元 2/2，余 0（100.0%） |
| Rust HTTP | `cargo test --locked --test auth_http -- ordinary_oauth_reserves codex_text_limit_retry_and_concurrent_recovery responses_long_context_recovers_admitted_group_price_and_usage_breakdown`。代理未得到授权头，重试、重开数据库和并发恢复只记一笔，长上下文价格保留 | 3/3，余 0（100.0%） |
| Docker 网关 | `node scripts/check-openai-failover.cjs easyapi-real-check:local`。四种过载重试、隐私与计数、一次扣款与拒绝重放、禁生成时识图计费符合预期 | 7/7，余 0（100.0%） |
| 分组 Live | `scripts/local-proxy-site.cjs` 的一次性安装以 stdin 传给 `scripts/check-group-live.cjs`。1280 和 390 px 均无平台选择，看到不支持提示，取消和确认均无写入 | 2/2，余 0（100.0%） |
| Live 成功链路 | 需建会、双向控制、终态扣款。Linux 无 DeviceCheck，`src/personal_keys/gateway/live.rs` 准入后直接返回 503，仍缺生产接入 | 未测（跳过），0/1，余 1（0.0%） |
| HTTP 注册 | `python3 scripts/check-http-scope.py ../EasySub2api` 退出 0。752 个方法路径组合减 107 个退役项，默认 639，合并安装诊断 645，无缺项 | 645/645，余 0（100.0%） |

重新交叉编译 Linux arm64 后用 Dockerfile 运行阶段打包，复用前端产物。`easyapi-real-check:local` 镜像 `a510e8ebd003`，联测、镜像及部署进程二进制 SHA-256 前缀均为 `a1d6725dde3d`。重建 `easyapi-local-launch` 后，健康、安装、分组入口、环境、Compose 哈希和原卷均通过。SQLite 0461，无新增迁移。回退时排空请求，保留当前账务与密钥，恢复 `easyapi-local-launch-easyapi:before-real14-d4861794708e`。旧版会重现上述问题。

更正重建 13 的统计。HTTP 脚本的退出码 2 来自参数错误，随后中断编译没有对比结论。本轮已完整复跑。跳过的 49 项仍计入行为分母，累计 725/774，余 49（93.7%）。项目交付 4/8，余 4（50.0%）。Docker 定向 234/234，余 0（100.0%），退役入口 107/107，余 0（100.0%），本次复测与真实联测单列。全量 1/2，余 1（50.0%）。后续补归档行为检查、Live、严格 lint 和两份交付报告。

## 2026-12-16 HTTP 归档边界与全量回归

复测[第 48 轮](#2026-12-16-工作区全量检查与交付状态复核)和[重建 13](#2026-12-16-openai-范围复核与-docker-重建-13)的历史失败与忽略项。按当前运行范围替换 49 项退役平台成功派发测试，保留 774 项测试总数。新断言覆盖拒绝派发与历史保留，旧平台成功派发的能力已退出范围。OpenAI 的共用协议、模型映射、流式传输、计量和恢复正例仍独立运行。默认特性有 732 项，启用 `legacy-postgres` 额外包含 42 项。

| 轮次 | 计划与复现 | 实际结果 |
| --- | --- | --- |
| 50 | `cargo test --locked --test auth_http -- archived_composite_blocks archived_composite_rejects`，复测 Composite 的 Messages、计数和 WS | 2/2 通过，余 0，100.0%。HTTP 与真实 WS 握手均拒绝，既有路由未变。分批累计 727/774，余 47，93.9%。 |
| 51 | `cargo test --locked --test auth_http -- archived_ --test-threads=3`，复核归档账号、分组、代理、账务与网关 | 76/76 通过，余 0，100.0%。含前轮 2 项、另 47 项替换和原 27 项，累计 774/774，余 0，100.0%。 |
| 52 | `cargo test --locked -j 2 --features legacy-postgres --test auth_http -- --test-threads=4`，复跑全套 HTTP 用例 | 774/774 通过，余 0，100.0%。主进程 239.18 秒，失败、忽略、筛除均为 0。第 48 轮断连后批处理完成用例也通过，未单独定位首次偶发失败的原因。子进程不重复计数。 |
| 54 | `cargo test --locked -j 2 --features legacy-postgres --test auth_http -- archived_ account_connection::archive_ --test-threads=4`，改用合成历史账号导入验证指纹接口，复核网关存储断言 | 95/95 通过，余 0，100.0%。包括第 51 轮的 76 项、13 项归档连接和启用迁移特性后的 6 项归档订单、返利与存储检查。`cargo fmt --all -- --check` 通过。 |

### 49 项替换的预期与实测

[网关夹具](../tests/auth_http/archived_gateway.rs)先验证有效 Key 的模型目录返回 200，再将关联组改为历史平台，保留可用 OpenAI 账号绑定。请求后核实监听器无连接、无调用与扣款，Key 总额与五小时用量为零，钱包、密文与关联未变。原 Composite 规则用[归档夹具](../tests/auth_http/composite_routes.rs)核对。各行均通过，余 0，100.0%。

| 模块 | 预期与实际 | 通过数 / 总数 |
| --- | --- | ---: |
| 账号指纹 | 历史 API Key 和 Bedrock 经导入后，匿名 401、成员 403、管理员 404，密文不变且未产生调用 | 2/2 |
| Chat 与 Messages | 历史分组的工具、映射、流式、思考和普通文本均拒绝，重放仍拒绝 | 6/6、13/13 |
| Composite 与计数 | 复合组两个入口和五类历史计数均拒绝，无 OpenAI 回退 | 1/1、5/5 |
| 网关准入 | 模型目录、计数、Chat 和旧端点的访问边界符合当前路由 | 7/7 |
| 退役媒体 | 视频创建、编辑、内容，实时，搜索，转写与合成、声音库按路由拒绝 | 3/3、1/1、2/2、2/2、1/1 |
| Responses | 历史组 HTTP 请求和 WS 握手均返回 403，未建立上游连接 | 3/3、3/3 |

## 2026-12-16 Docker 重建 15 和 16

重建 15 的镜像为 `7b2eb46e1491`，重建 16 为 `013337c7522f`。两轮均复用重建 14 的 Linux arm64 二进制与前端构建产物，重新运行 Dockerfile 运行阶段。部署进程 SHA-256 前缀 `a1d6725dde3d` 与真实联测一致。健康检查、已安装状态、分组页面入口、原环境、Compose 配置哈希和两份原卷均核对通过。DB 沿用 SQLite 0461。两轮保留的回退标签分别为 `easyapi-local-launch-easyapi:before-real15-a510e8ebd003` 和 `easyapi-local-launch-easyapi:before-real16-7b2eb46e1491`。

重建 15 逐个运行下表的脚本，重建 16 用 [Docker 回归入口](../scripts/check-openai-docker.cjs) 串行重跑。每轮各 39/39 通过，余 0（100.0%），另计退役操作 107/107，余 0（100.0%）。七项账号、授权、订阅和备份脚本共 23 项，纠正此前误报的 25 项。两种宽度的 Live 提示只计一次。均已纳入此前定向范围或作为专项复核，不累加至 234。

| 模块及 `scripts/check-*.cjs` 脚本 | 预期与实测 | 每轮通过数 / 总数 |
| --- | --- | ---: |
| `retired-routes-docker` | 100 个空 404，7 个通用详情路由匿名 401、管理员 405 且不允许 POST。OpenAI 对照组及账号仍可用 | 107/107 |
| `openai-groups` | 0460 升级保留旧 Key 但拒绝访问，候选隐式 OpenAI，桌面与手机新建编辑无平台选择，成员直达受限，拒绝显式 Composite | 7/7 |
| `openai-failover` | 四种过载重试时间、隐私限制和免扣费计数、付费响应与幂等、关闭生成后图文计费与预期一致 | 7/7 |
| `openai-archive-usage` | 历史账号隐藏、拒绝强刷、只读历史，密文与调用数不变 | 3/3 |
| `openai-backup-formats` | 无头及旧版格式、非法版本拒绝、代理和计费字段、独立安装往返均符合预期 | 4/4 |
| `openai-bulk` | 非正负载无副作用、有效字段写入、混合凭据编辑原子拒绝 | 3/3 |
| `openai-import-replay` | 预检无写、部分导入、冲突无写、强杀后重放不重复入库 | 4/4 |
| `openai-oauth-boundary` | 两个旧平台路由不可用，管理员可生成 OpenAI 授权地址，无账号写入 | 3/3 |
| `openai-terms` | 两种旧大小写记录保留权益期限，Composite 不阻塞 OpenAI | 3/3 |
| `backup-cutover` | 只读容器向隔离对象存储上传压缩备份，错误密码拒绝，恢复成功后旧会话失效且临时文件清除 | 3/3 |
| `group-live` | 1280、390 px 均显示能力不足，取消或确认只改未提交表单 | 2/2 |

`bash scripts/check-ui-scope.sh ../EasySub2api v0.0.103` 返回 1。98 个视图与 248 个范围内组件无缺失，另列退役组件 `GrokQuotaProbeCell.vue`。逐项与固定 Git 对象对比，路由差异为广场设置专页替代设置页内嵌分区，侧栏差异为两个按钮使用 LiquidButton，功能开关文件一致。保留脚本差异提示。[广场设置操作证据](#2026-12-04-模型广场设置)及[全页渲染证据](#2026-12-16-交付前回归与恢复演练)沿用前轮。

### Live 准入专项

`node scripts/check-openai-live-admission.cjs easyapi-real-check:local` 在重建 16 的独立临时站点通过 5/5，余 0（100.0%）。禁用分组的两个建会与两个控制入口均 403。启用后 `/v1/live` 和 `/backend-api/codex/realtime/calls` 分别提交 JSON、multipart 表单，均 503，原因与能力查询一致。两种控制入口查询不存在的通话均 404。总额度用量、五小时用量、消费记录均为零，钱包仍为 1 点。

更正环境说明。macOS 宿主机可见 ChatGPT 应用、内置 Node 和 DeviceCheck 组件。仅核对文件存在性。Linux Docker 未提供可用设备证明，[能力查询](../src/groups/live_capability.rs)固定返回不支持，[建会](../src/personal_keys/gateway/live.rs)在准入后返回 503，[控制连接](../src/personal_keys/gateway/live/control.rs)对已有归属的连接升级后关闭。生产通话仍缺接口接入。建会、双向控制与终态结算联合场景 0/1，余 1（0.0%），未测（跳过）。

项目交付 5/8，余 3（62.5%）。后端 HTTP 注册 645/645、HTTP 行为 774/774、Docker 定向 234/234、迁移演练 3/3 均余 0（100.0%）。Docker 全量 1/2，余 1（50.0%）。待补 Live 生产链路、指纹配置兼容、严格 Clippy、功能验收与最终测试汇总。


## 2026-12-16 Docker 17 与工作区复测

| 轮次及计划 | 预期与实测 | 结果 |
| --- | --- | --- |
| 53，非 HTTP 的 Rust 单元和集成测试 | 以 `cargo test --locked -j 2 --workspace --features legacy-postgres --lib --bins` 加 `tests/` 下除 `auth_http` 外各顶层文件的 `--test <文件名去扩展名>`，末尾 `--no-fail-fast -- --test-threads=3`。库 635、CLI 41、备份 2、候选 1、图片 3、导入退款占用 1、返利退款 1、钱包退款 2、会话升级 172、安装 2、注册 6、钱包扣款 11，均按断言通过，无忽略 | 877/877，余 0（100.0%）。加第 52 轮共 1651/1651，余 0（100.0%）。不含严格 Clippy |
| Docker 17，重复重建 16 套件及 Live 准入 | `node scripts/check-openai-docker.cjs easyapi-real-check:local easyapi-0460-check:local`。上一节逐行实测一致，增加禁用、无证明、未知通话和计费保护 5 项 | 44/44，退役入口另计 107/107，均余 0（100.0%） |
| 第 24 次联合迁移，复核第 22 次失败及第 23 次恢复 | 沿用[组合演练命令](migration-report.md)，候选改用 Docker 17。隔离源账号与代理、分组顺序、倍率、个人 Key、订阅、钱包、归档、密码与 MFA、回滚、恢复及异常模式检查通过，脚本退出 0 | 1/1，累计 3/3，均余 0（100.0%） |
| 55，前端与账号备份 | `python3 -m unittest discover -s tests -p 'test_account_backup_preflight.py'` 通过 9/9。前端 `pnpm typecheck` 通过。Vitest 定向 `groups*.spec.ts`、imageWorkbench、PlanEditDialog、AccountUsageCell、CreateAccountModal 与 ReAuthAccountModal.openai 共 12 文件，分组、图片、计划与账号流程符合断言 | 109/109，余 0（100.0%） |
| 56，前端全量 | `cd frontend && pnpm test:run --minWorkers=1 --maxWorkers=2`。预期所有文件通过，实测 270/318 文件通过，失败明细见后表 | 2148/2271，余 123（94.6%），失败 |
| 57，分组列与复制 | `pnpm exec vitest run src/views/admin/__tests__/GroupsView.*.spec.ts`。补齐页头插槽和按钮桩，按无平台列及 OpenAI 复制验证。第 56 轮对应 7 项均修复 | 13/13，余 0（100.0%） |

Docker 17 镜像 `95dddf5fc2df`，进程 SHA-256 前缀 `a1d6725dde3d`，健康、安装、管理入口、原配置和卷通过。上版标签 `easyapi-local-launch-easyapi:before-real17-013337c7522f`。项目 5/8，余 3（62.5%）。HTTP 注册 645/645、行为 774/774，均余 0（100.0%）。Docker 全量 1/2，余 1（50.0%）。剩余后端兼容、全量功能和报告。

## 2026-12-16 个人 Key 导出与 Docker 18

个人 Key 仅为已识别的 OpenAI 组提供导出。无组或历史组保留查看入口，显示分组提示，不生成配置，不改绑定。保留配置确认、主模型与子模型别名、WS、目录、OpenCode 和显式允许的 Messages 客户端。[界面证据](page-inventory.md#2026-12-16-个人-key-导出)

| 轮次与场景 | 预期、实际与复现依据 | 结果 |
| --- | --- | --- |
| 58，导出类型及行为 | `pnpm typecheck` 首次发现 `joinConfigPath` 未使用，删除后两次通过。Vitest 跑 KeysView、UseKeyModal*、ccswitchImport*，拒绝历史平台和旧客户端，确认后才输出，模型、地址和 WS 配置与表单一致 | 行为 72/72，余 0（100.0%） |
| 59，监控表单和分组描述 | `pnpm exec vitest run src/views/admin/__tests__/{ChannelMonitorView.openai,MonitorFormDialog.accountSelector}.spec.ts src/components/common/__tests__/GroupOptionItem.spec.ts`。仅 OpenAI 可选，重选保留地址和别名。选择账号后搜索应保留标签，数字夹具不匹配字符串 ID。换行样式读取为空 | 8/10，余 2（80.0%），失败 |
| 60，复测 59 | 修正账号夹具后搜索通过，监控保存仍断言数字 ID，样式仍未取到 | 8/10，余 2（80.0%），失败 |
| 61，再测 59、60 | 监控 ID 也按字符串比较。读取生成的 SCSS，验证真实类名对应保留换行、任意断行和三行截断 | 10/10，余 0（100.0%） |
| 62，复测 56 | 相同全量命令。276/317 文件通过。历史 TypeSafe 测试合并到 UseKeyModal，旧平台成功导出替换为隔离和地址断言。新增无组及两种历史组共 3 项 | 2179/2274，余 95（95.8%），失败 |
| Docker 18 首测 | `pnpm exec vite build --config vite.config.ts --outDir /tmp/oa-web18` 通过，使用 Dockerfile 运行段与已验证二进制打包。镜像 `8908357f9866` 的 `index.html` 为 0600，UID 10001 无法读取。分组独立复现时升级及默认候选通过，打开 `/login` 失败。未部署 | 套件 0/44 确认通过，余 44（0.0%），另计退役 107/107，余 0（100.0%） |
| Docker 18 复测 | 仅调整公开静态构建目录读取权限并重新打包，验证 UID 10001 可读。两次运行重叠，一次分组脚本退出 1，另一次完整退出 0。`node scripts/check-openai-docker.cjs easyapi-next-check:local easyapi-0460-check:local` 逐项同上，分组 7、重试 7、历史 3、备份格式 4、批量 3、重放 4、OAuth 3、订阅 3、恢复 3、Live 准入 5、提示 2 | 44/44、退役 107/107，均余 0（100.0%）。另做串行复核 |
| 个人 Key 浏览器专项 | [脚本](../scripts/check-openai-key-export.cjs)首测直接搜索 JSON 转义字符串失败，改为解码并解析后检查 TOML。改前镜像 4/4，首个候选登录页不可读。修复后用 `node scripts/check-openai-key-export.cjs easyapi-next-check:local` 验证普通用户和管理员各 1280 与 390 px。默认模型正确，确认前未打开链接，确认后 Codex、别名、凭据存在性、Responses 和 `/v1` 均符合预期。浏览器拦截导出，未启动外部客户端 | 4/4，余 0（100.0%），专项单列 |

`bash scripts/check-ui-scope.sh ../EasySub2api v0.0.103` 仍退出 1。98 个视图、248 个组件齐全，退役探测组件和路由、侧栏差异与重建 16 一致。重建 18 镜像 `77e82005f11f` 已部署，SHA-256 前缀仍为 `a1d6725dde3d`。核验健康、安装、分组入口、环境、Compose 哈希、原数据与运行卷。无新增迁移，保持 SQLite 0461。回退先排空请求并备份库及独立密钥，再用 `easyapi-local-launch-easyapi:before-real18-95dddf5fc2df` 恢复原服务，旧导出行为会恢复。

### 第 56 和 62 轮失败清单

前端目录以 `pnpm exec vitest run <文件>` 重现。每行预期该文件断言均通过，表内数字为未通过数。0 表示已复测通过或由上表注明的等量替代测试验证。保留失败项，后续按固定版核对支付、权限、配额与展示，再处理历史平台和样式断言。

| 文件 | 第 56 轮 | 第 62 轮 |
| --- | ---: | ---: |
| `src/api/__tests__/settings.authSourceDefaults.spec.ts` | 3 | 3 |
| `src/components/account/__tests__/EditAccountModal.grokMediaEligibility.spec.ts` | 2 | 2 |
| `src/components/account/__tests__/OllamaCloudUsageCell.spec.ts` | 1 | 1 |
| `src/components/account/__tests__/UpstreamBillingRateCell.spec.ts` | 4 | 4 |
| `src/components/account/__tests__/UsageProgressBar.spec.ts` | 3 | 3 |
| `src/components/admin/account/__tests__/AccountActionMenu.position.spec.ts` | 1 | 1 |
| `src/components/admin/usage/__tests__/ReceiptReview.spec.ts` | 1 | 1 |
| `src/components/admin/usage/__tests__/UsageFilters.spec.ts` | 1 | 1 |
| `src/components/admin/usage/__tests__/UsageStatsCards.spec.ts` | 1 | 1 |
| `src/components/admin/user/__tests__/LevelRuleMembersDialog.spec.ts` | 1 | 1 |
| `src/components/admin/user/__tests__/UserPlatformQuotaModal.spec.ts` | 5 | 5 |
| `src/components/auth/__tests__/EmailOAuthButtons.spec.ts` | 2 | 2 |
| `src/components/channels/__tests__/AvailableChannelsTable.spec.ts` | 2 | 2 |
| `src/components/common/__tests__/DateRangePicker.midnight.spec.ts` | 3 | 3 |
| `src/components/common/__tests__/GroupOptionItem.spec.ts` | 1 | 0 |
| `src/components/common/__tests__/MonitorQuotaView.spec.ts` | 2 | 2 |
| `src/components/common/__tests__/PlatformTypeBadge.grok.spec.ts` | 3 | 3 |
| `src/components/user/__tests__/UserErrorDetailModal.spec.ts` | 1 | 1 |
| `src/composables/__tests__/antigravityMappings.retry.spec.ts` | 4 | 4 |
| `src/features/channel-monitor-v2/__tests__/MetricCell.spec.ts` | 3 | 3 |
| `src/features/channel-monitor-v2/__tests__/designSystem.structure.spec.ts` | 7 | 7 |
| `src/features/prompt-audit/__tests__/PromptAuditView.spec.ts` | 1 | 1 |
| `src/features/prompt-audit/__tests__/components.spec.ts` | 3 | 3 |
| `src/features/prompt-audit/__tests__/integrationSurface.spec.ts` | 2 | 2 |
| `src/features/prompt-audit/__tests__/viewModel.spec.ts` | 1 | 1 |
| `src/utils/__tests__/ccswitchImport.antigravityUrl.spec.ts` | 4 | 0 |
| `src/utils/__tests__/formatMoneyUnits.spec.ts` | 2 | 2 |
| `src/utils/__tests__/ipGeoLookup.spec.ts` | 1 | 1 |
| `src/utils/__tests__/pointsDisplayBoundaries.spec.ts` | 1 | 1 |
| `src/views/__tests__/KeyUsageView.spec.ts` | 2 | 2 |
| `src/views/admin/__tests__/AccountsView.sparkShadow.spec.ts` | 3 | 3 |
| `src/views/admin/__tests__/ChannelMonitorView.duplicate.spec.ts` | 5 | 5 |
| `src/views/admin/__tests__/ChannelMonitorView.grok.spec.ts` | 2 | 0 |
| `src/views/admin/__tests__/ChannelsView.webSearchEmulation.spec.ts` | 1 | 1 |
| `src/views/admin/__tests__/GroupsView.columnSettings.spec.ts` | 6 | 0 |
| `src/views/admin/__tests__/GroupsView.duplicate.spec.ts` | 1 | 0 |
| `src/views/admin/__tests__/MonitorFormDialog.accountSelector.spec.ts` | 5 | 0 |
| `src/views/admin/__tests__/RiskControlView.spec.ts` | 2 | 2 |
| `src/views/admin/__tests__/SettingsView.spec.ts` | 3 | 3 |
| `src/views/admin/__tests__/SubscriptionsView.userUsageLink.spec.ts` | 4 | 4 |
| `src/views/admin/ops/components/__tests__/OpsOpenAITokenStatsCard.spec.ts` | 1 | 1 |
| `src/views/admin/orders/__tests__/AdminOrdersArchive.spec.ts` | 1 | 1 |
| `src/views/auth/__tests__/WechatCallbackView.spec.ts` | 1 | 1 |
| `src/views/user/__tests__/AffiliateView.spec.ts` | 1 | 1 |
| `src/views/user/__tests__/ChannelStatusView.mode.spec.ts` | 2 | 2 |
| `src/views/user/__tests__/KeysView.spec.ts` | 9 | 0 |
| `src/views/user/__tests__/PaymentView.spec.ts` | 7 | 7 |
| `src/views/user/__tests__/paymentWechatResume.spec.ts` | 1 | 1 |

项目 5/8，余 3（62.5%）。HTTP 注册 645/645、行为 774/774，Docker 定向历史范围 234/234，均余 0（100.0%）。Docker 全量 1/2，余 1（50.0%）。Live 正向联合场景 0/1，余 1（0.0%），未测（跳过）。仍需设备证明及生产接入、指纹与批量兼容、严格 Clippy、前端失败项、全量功能与最终报告。


## 2026-12-16 设置保存与 Docker 19

重建 18 的后续串行复核退出 0，44/44、退役 107/107，均余 0（100.0%）。之前重叠执行时的单次失败未单独定位。重建 19 用 `pnpm typecheck`、`pnpm exec vite build --logLevel error --outDir /tmp/oa-web19`，只在公开网页构建步骤使用 022 权限掩码。沿用 Dockerfile 运行段和经校验的 Linux 服务二进制。检查非 root 用户可读主页。

| 轮次与场景 | 预期和实际结果 | 状态 |
| --- | --- | --- |
| 63，前端定向复测 62 | Vitest 的 UserPlatformQuotaModal、DateRangePicker.midnight、UsageProgressBar、formatMoneyUnits、paymentWechatResume、prompt-audit/viewModel、MetricCell。只提交 OpenAI 日周月积分限额，确认和取消按原语义。验证跨午夜日期、剩余额度、状态、字符串 ID、默认两位及显式八位精度。未改账务计算 | 40/40，余 0（100.0%） |
| 64，网关、访问设置、注册额度、渠道与支付 | SettingsView、settings.authSourceDefaults、ChannelsView.webSearchEmulation、PaymentView。验证配置按区提交、仅 OpenAI、清空值及零值、支付方式与钱包确认。jsdom 输出网络错误警告，浏览器端另核验真实保存 | 84/84，余 0（100.0%） |
| 65，前端全量复测 62 | 移除 PaymentView 重复的全局按钮桩，仅保留组件桩。`pnpm test:run --minWorkers=1 --maxWorkers=2`，286/317 文件通过。退役的全局用量设置接口已删除，旧 API 正例新增 1 项失败 | 2210/2274，余 64（97.2%），失败 |
| 66，复测 65 | admin.accounts.ollamaCloudUsage、UpstreamBillingRateCell、RiskControlView、SubscriptionsView.userUsageLink。改为验证退役接口未导出，按固定版使用已解析倍率且不额外乘高峰倍率，历史快照保留原倍率。补齐页头和按钮测试桩后验证风控与订阅操作 | 20/20，余 0（100.0%） |
| Docker 19，升级、账号、网关、订阅、恢复、Live 准入 | `node scripts/check-openai-docker.cjs easyapi-settings-check:local easyapi-0460-check:local`，与重建 18 的 11 组逐项一致，进程退出 0 | 44/44，另计退役 107/107，均余 0（100.0%） |
| 网关设置，管理员 1280 和 390 px | [设置脚本](../scripts/check-openai-settings.cjs)传 `easyapi-settings-check:local`。不加载退役用量设置，唯一 OpenAI 阈值分别保存为 81 和 74，重载一致 | 2/2，余 0（100.0%） |
| 访问设置，管理员两种宽度 | 默认日额度分别保存为 15 和 25，重载一致。所有额度对象只含 OpenAI，未提交调度阈值，后台读取阈值保持原值 | 2/2，余 0（100.0%） |
| 权限，两种宽度 | 普通用户直达网关与访问设置均跳转仪表盘，PUT 返回 403 | 2/2，余 0（100.0%） |
| 个人 Key 两角色两宽度 | `node scripts/check-openai-key-export.cjs easyapi-settings-check:local`，确认、模型别名、地址、配置结果同上 | 4/4，余 0（100.0%） |

[截图](page-inventory.md#2026-12-16-设置保存)。`bash scripts/check-ui-scope.sh ../EasySub2api v0.0.103` 退出 1，范围文件 98 和 248 齐全，差异同重建 18。`easyapi-settings-check:local` 镜像 `9bf68e47e48b` 已部署，进程校验前缀 `a1d6725dde3d`，原配置、环境、挂载卷、健康、安装状态及分组入口通过。沿用 SQLite 0461。需要回退时排空请求，备份数据库和分离密钥，恢复 `easyapi-local-launch-easyapi:before-real19-77e82005f11f`。该版本保留设置分区提交问题。未在常驻库写入测试阈值或额度。


第 67 轮前端全量复测第 65 轮。`cd frontend && pnpm test:run --minWorkers=1 --maxWorkers=2` 运行 317 个文件，2221/2274，余 53（97.7%），失败。下表按测试文件列出两轮失败数。第 66 轮复测解决了 11 项。后续复测按调整后的 OpenAI 范围执行，旧平台正向联测已退出范围。

| 前端测试文件 | 65 失败 | 67 失败 |
| --- | ---: | ---: |
| `src/api/__tests__/admin.accounts.ollamaCloudUsage.spec.ts` | 1 | 0 |
| `src/components/account/__tests__/EditAccountModal.grokMediaEligibility.spec.ts` | 2 | 2 |
| `src/components/account/__tests__/OllamaCloudUsageCell.spec.ts` | 1 | 1 |
| `src/components/account/__tests__/UpstreamBillingRateCell.spec.ts` | 4 | 0 |
| `src/components/admin/account/__tests__/AccountActionMenu.position.spec.ts` | 1 | 1 |
| `src/components/admin/usage/__tests__/ReceiptReview.spec.ts` | 1 | 1 |
| `src/components/admin/usage/__tests__/UsageFilters.spec.ts` | 1 | 1 |
| `src/components/admin/usage/__tests__/UsageStatsCards.spec.ts` | 1 | 1 |
| `src/components/admin/user/__tests__/LevelRuleMembersDialog.spec.ts` | 1 | 1 |
| `src/components/auth/__tests__/EmailOAuthButtons.spec.ts` | 2 | 2 |
| `src/components/channels/__tests__/AvailableChannelsTable.spec.ts` | 2 | 2 |
| `src/components/common/__tests__/MonitorQuotaView.spec.ts` | 2 | 2 |
| `src/components/common/__tests__/PlatformTypeBadge.grok.spec.ts` | 3 | 3 |
| `src/components/user/__tests__/UserErrorDetailModal.spec.ts` | 1 | 1 |
| `src/composables/__tests__/antigravityMappings.retry.spec.ts` | 4 | 4 |
| `src/features/channel-monitor-v2/__tests__/designSystem.structure.spec.ts` | 7 | 7 |
| `src/features/prompt-audit/__tests__/PromptAuditView.spec.ts` | 1 | 1 |
| `src/features/prompt-audit/__tests__/components.spec.ts` | 3 | 3 |
| `src/features/prompt-audit/__tests__/integrationSurface.spec.ts` | 2 | 2 |
| `src/utils/__tests__/ipGeoLookup.spec.ts` | 1 | 1 |
| `src/utils/__tests__/pointsDisplayBoundaries.spec.ts` | 1 | 1 |
| `src/views/__tests__/KeyUsageView.spec.ts` | 2 | 2 |
| `src/views/admin/__tests__/AccountsView.sparkShadow.spec.ts` | 3 | 3 |
| `src/views/admin/__tests__/ChannelMonitorView.duplicate.spec.ts` | 5 | 5 |
| `src/views/admin/__tests__/RiskControlView.spec.ts` | 2 | 0 |
| `src/views/admin/__tests__/SubscriptionsView.userUsageLink.spec.ts` | 4 | 0 |
| `src/views/admin/ops/components/__tests__/OpsOpenAITokenStatsCard.spec.ts` | 1 | 1 |
| `src/views/admin/orders/__tests__/AdminOrdersArchive.spec.ts` | 1 | 1 |
| `src/views/auth/__tests__/WechatCallbackView.spec.ts` | 1 | 1 |
| `src/views/user/__tests__/AffiliateView.spec.ts` | 1 | 1 |
| `src/views/user/__tests__/ChannelStatusView.mode.spec.ts` | 2 | 2 |

项目 5/8，余 3（62.5%）。HTTP 注册 645/645、HTTP 行为 774/774、非 HTTP 877/877，均余 0（100.0%）。Docker 全量 1/2，余 1（50.0%）。待完成后端兼容、Docker 功能回归和最终测试报告。

## 2026-12-16 OpenAI 账号编辑与 Docker 21

固定版 `v0.0.103` 的用户监控入口为 Compact，管理入口为 V2。复制操作的组件和客户端仍可独立验证。旧页面刷新和成功提示的断言改为验证行事件、禁用状态、错误上抛、分用户及监控的幂等重试。没有验证 V2 页面存在复制按钮。历史账号的成功派发、改密和媒体授权改为检查只读、无请求和不覆盖。保留自定义模型名、Messages 别名和地址。`hasPeakRate` 依固定版返回 false。CSS 检查读取实际生成声明，不能覆盖全部可见布局。

前端定向复现用 `cd frontend && pnpm exec vitest run <表内文件名或前缀> --minWorkers=1 --maxWorkers=2`，全量同第 67 轮。第 68 轮新增 ModelWhitelistSelector 阻止历史上游同步及 MonitorFormDialog 拒绝历史绑定两项，总数由 2274 增至 2276。原 Antigravity 缓存 4 项换成 modelCatalog.isolation 4 项，其他替换不改变总数。定向结果不叠加。

| 轮次与模块 | 场景、预期和实际 | 状态 |
| --- | --- | --- |
| 68，模型与账号 | useModelWhitelist、modelCatalog.isolation、ModelWhitelistSelector、MonitorFormDialog.accountSelector、BulkEditAccountModal、EditAccountModal.spec、CreateAccountModal.spec 验证目录、别名、同步与编辑。旧 Grok OAuth 用例仍要求预设 | 失败 135/136，余 1（99.3%） |
| 69，复测 68 | 扩到全部 EditAccountModal 与 OllamaCloudUsage 组件及 API，历史用量只读，无会话操作。OpenAI 保存用例未收到请求。`pnpm typecheck` 另报 6 处不可达的旧平台条件 | 失败 161/162，余 1（99.4%） |
| 70，复测 69 | 移除不可达写入分支，隔离账号保护子组件，OpenAI 保存通过。另测 PlatformTypeBadge 和 AccountsView.sparkShadow，历史快照不参与 OpenAI 套餐推断。类型复测通过 | 通过 178/178，余 0（100.0%） |
| 71，复测 67 | ipGeoLookup 新缓存键、EmailOAuthButtons、UserErrorDetailModal、ReceiptReview、UsageStatsCards、KeyUsageView、OpsOpenAITokenStatsCard、PromptAuditView、ChannelStatusView.mode、ChannelMonitorView.duplicate 通过。AvailableChannelsTable 旧高峰断言、MonitorQuotaView 旧选择器、AffiliateView flex 值及 AccountActionMenu.position 作用域样式失败 | 失败 77/81，余 4（95.1%） |
| 72，复测 71 | 上述 4 文件通过。channel-monitor-v2/designSystem.structure 的表格滚动、图表、筛选和入口通过。prompt-audit 的 components 与 integrationSurface 有 3 项未适配 Select、日期和滚动方向 | 失败 41/44，余 3（93.2%） |
| 73，复测 72 | AdminOrdersArchive 冲突后重试、UsageFilters 已删用户排序、LevelRuleMembersDialog 原子改派、WechatCallbackView 邀请码、pointsDisplayBoundaries 区分 USD 和积分通过。审计仍需检查选择器值及横向滚动 | 失败 51/53，余 2（96.2%） |
| 74，复测 73 | features/prompt-audit 下 components、integrationSurface。确认按模型值回填、时间区间提交、菜单保护和表格横向滚动 | 通过 13/13，余 0（100.0%） |
| 75，全量复测 67 | `pnpm test:run --minWorkers=1 --maxWorkers=2`，317/317 文件，107.90 秒，退出 0。存在 Sass 和 Node 环境警告 | 通过 2276/2276，余 0（100.0%） |

### Docker 构建与复测

20 与 21 均运行 `pnpm typecheck`、`pnpm exec vite build --logLevel error`，按 Dockerfile 运行段打包公开资产及已校验 Linux 服务，可由容器非 root 用户读取。执行 `node scripts/check-openai-docker.cjs <镜像> easyapi-0460-check:local`。各场景范围与第 18 次重建相同。两次结果独立，未重复计入累计场景。

| 模块和预期 | Docker 20 | Docker 21 |
| --- | --- | --- |
| 退役路径不可用，OpenAI 对照可用 | 通过 107/107 | 通过 107/107 |
| OpenAI 分组及故障切换 | 通过 7/7、7/7 | 通过 7/7、7/7 |
| 历史用量及备份格式 | 通过 3/3、4/4 | 通过 3/3、4/4 |
| 批量操作、导入重放及 OAuth 边界 | 通过 3/3、4/4、3/3 | 通过 3/3、4/4、3/3 |
| 条款和备份切换 | 通过 3/3、3/3 | 通过 3/3、3/3 |
| Live 准入及分组配置 | 通过 5/5、2/2 | 通过 5/5、2/2 |
| 基础回归合计 | 通过 44/44，余 0（100.0%） | 通过 44/44，余 0（100.0%） |

[账号编辑脚本](../scripts/check-openai-account-editor.cjs)仅使用隔离站点及合成账号。首次在 19 上读取整个按钮，图标文字影响匹配，改读模型名。随后 19 和 20 的桌面保存等待超时。20 的 1280 px、390 px 均重现浏览器拒绝导入优先级 0，`input.validity.rangeUnderflow` 为真。初次编辑和角色验证 0/4，余 4（0.0%）。复现用 `node scripts/check-openai-account-editor.cjs easyapi-next20-check:local docs/evidence/openai-account/before before`。21 允许优先级 0，与现有导入取值一致。

| 21 复测入口 | 预期和实测 | 状态 |
| --- | --- | --- |
| `node scripts/check-openai-account-editor.cjs easyapi-next21-check:local docs/evidence/openai-account/after` | 两种宽度均只展示 OpenAI 预设和现有别名，保存后读取名称、优先级 0、地址和别名一致，无明文 Key 回传或退役请求。普通用户进入仪表盘，PUT 403 | 通过 4/4，余 0（100.0%） |
| `node scripts/check-openai-key-export.cjs easyapi-next21-check:local` | 两种角色、两种宽度的 Codex 确认、地址与别名检查通过 | 通过 4/4，余 0（100.0%） |
| `node scripts/check-openai-settings.cjs easyapi-next21-check:local` | 两种宽度网关和注册额度分别保存重载，普通用户无越权 | 通过 6/6，余 0（100.0%） |
| `bash scripts/check-ui-scope.sh ../EasySub2api v0.0.103` | 98 个视图、248 个组件无空缺，列出 GrokQuotaProbeCell 退役。路由和侧栏差异同 19，功能开关无新增差异 | 退出 1，差异已复核，未计为脚本通过 |

[页面与截图](page-inventory.md#2026-12-16-openai-账号编辑)。Docker 20 `137a4634423a` 仅用于测试。21 `easyapi-next21-check:local` 的 `890553471fc8` 已部署到 18080，健康、安装状态、分组主页、配置、环境和两卷校验通过。进程 SHA-256 与真实联测相同，未重复消耗真实额度。SQLite 0461 无新迁移。回退前排空请求并分别备份数据库与密钥，可使用 `easyapi-local-launch-easyapi:before-real21-9bf68e47e48b`，会恢复旧目录和优先级问题。

项目 5/8，余 3（62.5%）。后端 HTTP 注册 645/645、行为 774/774、非 HTTP 877/877、历史 Docker 定向 234/234、真实文本 5/5、迁移演练 3/3，均余 0（100.0%）。Docker 全量 1/2，余 1（50.0%）。本次新编辑检查单列。Live 成功建会、双向控制及终态联合场景 0/1，余 1（0.0%），未测（跳过），Linux 容器无可用设备证明，生产通路仍需接入。剩余工作包括指纹配置与批量兼容、严格 Clippy、完整功能验收和最终测试报告。

## 2026-12-16 OpenAI 调度阈值与 Docker 22

固定上游 `v0.0.103` 的 `setting_handler_update.go` 允许按平台提交设置。本项目按单平台契约只接受 OpenAI 阈值。`account_scheduling_thresholds` 整体省略或为 null 时沿用原值，空对象重置为 100，条目值只接受 1 至 100 的整数。保留已存其他平台的原始 JSON 值。历史配置无法解析为对象时读取默认值，拒绝覆盖。旧平台不再触发暂停、额度探测或编辑。调度器的三个旧正例等量改为归档保护、退役字段隔离和 OpenAI 双窗口检查。

第 76 轮运行 `cargo fmt --all -- --check` 通过，另运行 `cargo test --locked --features legacy-postgres -j 2 --lib --test auth_http --bin easyapi-users --test session_upgrade -- --test-threads=3 scheduling_threshold ordinary_codex_selection_persists_threshold threshold_setting_migrates_original_text ops_settings_upgrade_preserves_percent_threshold`。Rust 定向 10/10，余 0（100.0%）。

| 模块及复现依据 | 预期和实际 | 状态 |
| --- | --- | --- |
| `accounts::scheduling_threshold` | 拒绝旧账号，不解析旧用量，5h/7d 选最晚有效重置时间，核对账号覆盖、身份、快照时效和余额探测去重 | 通过 5/5，余 0（100.0%） |
| `auth_http` 设置和网关选号 | 旧值可读，非法和混合提交 400 后原记录不变，合法保存及重置保留历史项，损坏时写入失败。无可用候选时保留暂停原因 | 通过 2/2，余 0（100.0%） |
| `easyapi-users` 和 `session_upgrade` | 保留旧配置原文、拒绝冲突，升级保留账号和已有阈值 | 通过 3/3，余 0（100.0%） |

Docker 22 使用 Linux arm64 交叉编译的 release 二进制（本地优化等级 0），复用 21 的静态资源，按 Dockerfile 运行阶段封装。`easyapi-next22-check:local` 镜像 `e4fe85626950` 仅作验证。`node scripts/check-openai-docker.cjs easyapi-next22-check:local easyapi-0460-check:local` 退出 0。原 44 项合并已有设置 6、账号编辑 4 和 Key 导出 4 项，共 58/58，余 0（100.0%），退役路由另计 107/107，余 0（100.0%）。下列脚本名省略 `scripts/check-` 和 `.cjs`，两轮复测按相同场景去重。

| 脚本及模块 | 预期和实际 | Docker 22 |
| --- | --- | --- |
| retired-routes-docker | 退役操作不可用，OpenAI 对照可用 | 通过 107/107 |
| openai-groups | 0460 升级、历史隔离、默认候选、显式约束及桌面和手机的两种角色 | 通过 7/7 |
| openai-settings | 两种宽度网关保存、混合提交拒绝且无部分更改，访问额度独立保存，普通用户不能查看或写入 | 通过 6/6 |
| openai-account-editor | 两种宽度下保存优先级 0、别名和自定义地址，普通用户禁止编辑 | 通过 4/4 |
| openai-key-export | 两种角色与两种宽度的 Codex 导出确认、别名和地址 | 通过 4/4 |
| openai-failover | 模拟过载、隐私条件、计费、重放拒绝和识图单笔扣款 | 通过 7/7 |
| openai-archive-usage | 归档不可刷新，只读历史，密封记录和调用数不变 | 通过 3/3 |
| openai-backup-formats | 旧格式、无效版本拒绝、代理与账务字段和独立站点恢复 | 通过 4/4 |
| openai-bulk | 非正负载无副作用，其他合法值可存，混合账号拒绝整批修改 | 通过 3/3 |
| openai-import-replay | 预检、部分导入、冲突与强杀重启后回执 | 通过 4/4 |
| openai-oauth-boundary | 旧 OAuth 入口退役，OpenAI 管理授权链接不直接建号 | 通过 3/3 |
| openai-terms | 旧权益保持原状态及过期时间，Composite 不阻塞 OpenAI | 通过 3/3 |
| backup-cutover | 备份上传、拒绝错误恢复、有效恢复使旧会话失效 | 通过 3/3 |
| openai-live-admission、group-live | 禁用、缺证明、控制连接拒绝、无扣款与分组界面操作 | 通过 7/7 |

项目 5/8，余 3（62.5%）。HTTP 注册 645/645、此前行为 774/774、非 HTTP 877/877，均余 0（100.0%）。Docker 全量 1/2，余 1（50.0%）。待完成后端兼容、功能回归和最终报告。下一轮验证移除 Grok 设置读写、注册额度历史保护和真实账号文本。

## 2026-12-16 OpenAI 注册额度与 Docker 23

### 设置与迁移

固定版 `v0.0.103` 的 `setting_handler_update.go`、`frontend/src/api/admin/settings.ts` 包含多平台字段。按当前范围取消管理设置下的 Grok 默认文本模型、跨客户端映射和基础地址模式读写。旧表和迁移字段保留。全局及六个登录来源的注册额度仅向页面提供 OpenAI，新用户只按 OpenAI 设置初始化。保存和清空在原事务内合并历史项。无新表、路由或界面改动。

第 77 轮 `cargo fmt --all -- --check` 通过。`cargo test --locked --features legacy-postgres -j 1 --test auth_http --bin easyapi-users -- --test-threads=3 scheduling_threshold ordinary_codex_selection_persists_threshold threshold_setting_migrates_original_text setting_reconciliation_distinguishes_absence grok_gateway_settings_are_archive_only signup_platform_limits_merge auth_source_admin_update_replaces_quota` 定向 7/7，余 0（100.0%）。Grok 设置正例改为保护旧记录，总数不变。

| 模块与子模块 | 预期及实际结果 | 状态 |
| --- | --- | --- |
| HTTP 管理设置 | 三个 Grok 字段不可见，混合提交 400，调度阈值及三条旧配置原值不变 | 通过 1/1 |
| HTTP 全局注册、登录来源 | 仅 OpenAI 参与额度合并及快照，旧字段类型不干扰，保存和清空后历史值仍在，非法修改回滚 | 通过 2/2 |
| HTTP 调度设置、网关选号 | 复测第 76 轮的读写保护及无候选时暂停 | 通过 2/2 |
| 迁移 CLI 设置 | 区分缺失与空值，保留原文，冲突不覆盖 | 通过 2/2 |

### Docker 与真实账号

构建方式同 22。`node scripts/check-openai-docker.cjs easyapi-next23-check:local easyapi-0460-check:local` 逐项复测上一节表格，全部达到原预期，58/58，余 0（100.0%），另有退役路由 107/107，余 0（100.0%）。设置的 6 项新增断言覆盖拒绝 Grok 字段、拒绝混合默认额度、拒绝后原值不变，管理员响应只有 OpenAI 额度。由脚本从镜像 ID 固定 0460 及当前版本。

| 模块与复现 | 预期及实际结果 | 状态 |
| --- | --- | --- |
| `node scripts/check-page-layouts.cjs easyapi-next23-check:local openai23` | 81 个入口分别用 1280 和 390 px 访问。各 81 个原路径有正文，无脚本异常、重定向或横向溢出。单独统计渲染 | 通过 162/162，余 0（100.0%） |
| `EASYAPI_SMOKE_IMAGE=easyapi-next23-check:local python3 scripts/smoke-setup.py` | 空库安装、设置、混合账号和代理、重放、数据库恢复、登录会话、重启、TOTP 和二次验证均符合断言 | 通过 1/1，余 0（100.0%） |
| `python3 scripts/smoke-realtime.py --image easyapi-next23-check:local --turns --mapped-rates` | 回环模拟上游，HTTP 和 WS 账号映射后优惠、四笔收据与钱包和 Key 总数一致 | 通过 1/1，余 0（100.0%） |

真实联测采用[第 14 版隔离方法](#2026-12-16-openai-真实账号复测与-docker-重建-14)，只读挂载常驻数据。使用与候选镜像哈希相同的二进制，在临时内存库使用原账号配置及总额与 5h 上限各 1 点的临时 Key。首次隔离站点安装后立即登录遇到 `URLError`，当时还未连接源库，准备 0/1，余 1（0.0%），模型场景未测。改为等待安装状态就绪再登录后准备 1/1，余 0（100.0%）。本次只请求一次真实生成，有上游订阅消耗。以下 5 个检查点针对原配置，未重跑关闭指纹的副本对照。

| 检查点 | 预期及实际结果 | 状态 |
| --- | --- | --- |
| 分组与目录 | 单个可调度 OAuth 账号，临时 Key 能列出 `gpt-6.2-sol` | 通过 |
| Responses 流 | `low`、`store=false`，HTTP 200，4.0 秒，文本 OK，成功终态 1 个，无失败，模型一致 | 通过 |
| 请求归属 | 账号、组、请求及响应模型与强度相符，输入 5074、输出 5，settled 1 条，无用户错误事件 | 通过 |
| 重启后钱包 | 只扣 0.01019800 点，余额 0.98980200 | 通过 |
| 重启后 Key | 总额度及 5 小时用量均为 0.01019800 点 | 通过 |

真实文本 5/5，余 0（100.0%）。镜像 `easyapi-next23-check:local`（`a8a8808af9db`）已部署到本地 18080。核对健康、已安装状态、分组入口、Compose 配置哈希、环境和两个原卷。进程与联测二进制 SHA-256 均为 `938544c2ac6b21d4663efe7bd2d2e18d285cc242718502b57e191fef37abe2f1`。SQLite 仍为 0461。回退前排空请求，分开备份数据库及密钥，切回 `easyapi-local-launch-easyapi:before-real23-890553471fc8` 并保留原卷。旧版将恢复多平台设置写入行为，回退期间避免修改历史配置。

### Docker 23 管理操作与整合验收

在 `easyapi-next23-check:local` 上执行 `EASYAPI_SMOKE_IMAGE=easyapi-next23-check:local python3 scripts/smoke-setup.py --<选项>`。每行独立启动临时 Compose 项目。管理操作 18/18，余 0（100.0%）。分组 Live 开关已在 58 项中计过。下表按命令计组，覆盖同一后台任务的多个入口不重复计为新增功能。

| 模块与选项 | 预期 | 实际 | 状态 |
| --- | --- | --- | --- |
| 钱包 `admin-wallet` | 充值与退款不能重复记账 | 桌面充值、手机退款，强杀重启重放后余额与两条流水相符 | 通过 |
| 用户 `user-create` | 创建失败可重试且只发一次余额 | 两个宽度均操作，规则拒绝后重试仅建一人、入账一次，重启后可登录且权限正确 | 通过 |
| 用户 `bulk-limits` | 只改勾选用户的限额 | 两端列表刷新，余额不变，重启后限额、默认成员关系和管理员会话保持 | 通过 |
| 等级 `user-levels` | 保护默认等级并迁移成员 | 两端修改规则与转移，重启后规则 ID、默认项及成员归属正确 | 通过 |
| 分组 `group-rpm` | 区分零值与清空，倍率独立 | 保存 17、0、取消草稿及清空后重开，重启保留倍率，退役倍率写入无效 | 通过 |
| 分组 `group-usage` | 展示容量及费用 | 两端并发、会话、RPM 及今日、昨日和累计付费成本符合样本 | 通过 |
| 用户 `user-attributes` | 属性保存后可重读 | 两端编辑重开，重启后值和原创建时间正确 | 通过 |
| 属性 `attribute-definitions` | 删除需确认，归档保留定义 | 两端取消、确认，重启与备份中两条定义均归档，关联值已清除 | 通过 |
| 用户 `user-edit` | 资料更新不干扰管理员登录 | 两端提交、刷新和重开成功，重启后管理员会话有效 | 通过 |
| 分组 `replace-user-group` | 变更带动 Key 归属 | 两端各转移一个 Key，往返重启后分组和 Key 关系正确 | 通过 |
| 代理 `proxy-accounts` | 仅选择有效项，查看不写入 | 两端账号、备用代理选择、关联与备注在重启前后一致 | 通过 |
| 重置卡 `consume-reset-card` | 只允许本人消费且重放幂等 | 两端取消、确认共消费两张，越权拒绝，强杀后重放未再消费 | 通过 |
| 默认权益 `default-grant-recovery` | 冷启动恢复未完成发放 | 无需打开页面即可激活队列，强杀后源回执、一次赠额、期限及卡数一致 | 通过 |
| 删除用户 `user-purge` | 批量失败只重试拒绝项 | 两端单删及四人批量删除，重启后已删用户消失，管理员仍可用 | 通过 |
| 单删验证 `user-purge-step-up` | 取消保留用户，通过验证仅删一次 | 桌面取消，手机 TOTP 后重试一次，重启后被删用户会话无效 | 通过 |
| 批删验证 `bulk-purge-step-up` | 保留选中项且不能删除受保护管理员 | 取消保留两人，手机验证只删除成员，重启后该会话失效 | 通过 |
| 用量 `directory-usage` | 用量列与分页正确 | 桌面、手机目录的列、金额、分页均与样本相符 | 通过 |
| 订阅 `admin-subscriptions-browser` | 权限、取消、分配排队、逐项重试、重放和窗口独立 | 普通用户被拒，两端覆盖撤销恢复、期限、周与日月额度、发卡、单人和批量分配，强杀后重试未重复发放或延长 | 通过 |

`python3 scripts/smoke-protection.py easyapi-next23-check:local` 6/6，余 0（100.0%）。`python3 scripts/smoke-realtime.py --image easyapi-next23-check:local` 按表中选项运行，含上节的 `--turns --mapped-rates` 共 4/4，余 0（100.0%）。WS 上游为回环服务。

| 模块与子场景 | 预期与实测 | 状态 |
| --- | --- | --- |
| 保护 1，安装页 | 健康与安装页均能打开 | 通过 |
| 保护 2，管理员 | 完成安装、管理员登录和合规确认 | 通过 |
| 保护 3，导入 | 合成 OpenAI 账号导入一条并读回 | 通过 |
| 保护 4，预览 | 启用保护并设为严格模式，预览读到原设置 | 通过 |
| 保护 5，拒绝与审计 | 未确认关闭返回 400，保护保持，审计无原始请求体 | 通过 |
| 保护 6，还原 | 显式确认后还原，读回为关闭 | 通过 |
| WS 仪表盘，无附加选项 | 两端占用从 0 到 1 再归零，两条独立连接、四次预热无扣款 | 通过 |
| WS 付费 `--paid` | 有无用量取消、断线、恢复计费、派发未知及两次重启后的用量均符合断言 | 通过 |
| WS 续轮 `--turns` | 同一连接续轮、派发前拒绝、失败与计量、诊断隐私及两端详情均符合断言 | 通过 |

[整合入口](../scripts/check-openai-acceptance.py)新增独立统计口径。执行 `python3 scripts/check-openai-acceptance.py easyapi-next23-check:local easyapi-0460-check:local`。锁定本地镜像 ID，检查 OpenAI 套件、双宽度路由全集、安装恢复、HTTP 与 WS 映射优惠四组，再逐项复测上表 18 个管理命令。22/22，余 0（100.0%）。保护和另外三组 WS 独立运行。整合数、页面渲染数和历史定向 234 项存在交叉，均单列。

项目交付 5/8，余 3（62.5%）。后端 HTTP 注册 645/645，余 0（100.0%）。Docker 总验收 1/2，余 1（50.0%）。下一轮检查 OpenAI 账号目录是否受停用平台历史索引干扰。仍待完整后端兼容、Docker 功能回归和最终报告。

## 2026-12-16 OpenAI 账号目录与 Docker 24

固定 `v0.0.103` 的 `AccountsView.vue`、`api/admin/accounts.ts`、`server/routes/admin.go`、`account_handler.go` 的 List 与 GetByID 及 `account_handler_list_test.go`。运行目录使用 0460 的 OpenAI 视图。原实现仍读取其他平台的用量索引并可能因旧索引不匹配中断整页。改为列表与详情共用 OpenAI 字段投影，去掉仅用于退役平台的目录查询、诊断与编辑字段。授权导出仍用原表。无新迁移、前端、路由或计费算法修改。

第 78 轮 `cargo fmt --all -- --check` 通过。执行 `cargo test --locked --features legacy-postgres -j 1 --test auth_http -- --test-threads=3 accounts:: account_export:: account_delete:: account_duplicate::`。主进程 118/118，余 0（100.0%）。`strict_account_import_requires_a_key_and_uses_the_configured_expiry` 的子进程重复输出 1 项，已去重。复制测试属于 `accounts::`。复用原用例增加断言，分母不变。

| 模块及复现依据 | 预期与实际 | 状态 |
| --- | --- | --- |
| `accounts::` | 目录、详情、权限、编辑、轮询、复制、影子账号、导入和刷新通过。两个失效的旧用量索引不再阻断列表和详情，敏感字段和退役用量未返回，地址与索引保留 | 通过 109/109 |
| `account_export::` | 授权备份、分页、体积边界、影子过滤和恢复仍符合原断言 | 通过 5/5 |
| `account_delete::` | 权限、关联删除、批量异常隔离和影子独立删除仍符合原断言 | 通过 4/4 |

交叉构建 Linux ARM64，复用本轮未改动的前端静态包与 Dockerfile 运行阶段。镜像 `easyapi-next24-check:local`（`8eef416d457a`）已在本地 18080 重建容器。在整合验收结束前已切换本地实例。部署时验证健康、安装状态、分组入口、配置哈希、环境和原数据及运行时卷。运行进程和隔离核验二进制的 SHA-256 均为 `654233bf3dca3e104fadd5b9d1624d1050cec6ad253596c4dee1dd5279b913a2`。SQLite 0461，回退先排空请求并分开备份数据库和密钥，使用 `easyapi-local-launch-easyapi:before-real24-a8a8808af9db` 重建服务，沿用原卷。旧镜像会恢复对历史用量索引的查询。

### 真实账号离线复测

沿用 Docker 23 的隔离方法，关闭容器外网，源卷只读，临时站点使用内存盘。合计 3/3，余 0（100.0%）。未重复调用上游。真实生成与扣款依据仍是 Docker 23 的 5 个检查点。

| 模块 | 预期与实际 | 状态 |
| --- | --- | --- |
| 管理员账号列表和详情 | 仅有目标 OpenAI OAuth 账号，两处 ID 一致 | 通过 |
| 字段投影 | 凭据中无 API Key、访问、刷新、身份和会话令牌，未返回退役诊断与用量 | 通过 |
| 用户模型目录 | 临时 Key 可见 `gpt-6.2-sol`，模型调用记录与钱包扣款记录均为 0 | 通过 |

### 第 79 轮 HTTP 全量回归

`cargo test --locked --features legacy-postgres -j 1 --test auth_http -- --test-threads=3` 复测账号目录改动后的全部 HTTP 用例。预期沿用[第 52 轮的归档与派发边界](#2026-12-16-http-归档边界与全量回归)，并覆盖第 78 轮新增的目录断言。主进程 269.63 秒，通过 774/774，余 0（100.0%），失败、忽略、筛除均为 0。子进程重复回报不累加。非 HTTP 877/877、前端 2276/2276 均为前轮记录，余 0（100.0%）。严格 Clippy 尚未通过。

### Docker 24 安装恢复与补充检查

以下 `CURRENT` 为 `easyapi-next24-check:local`，`OLD` 为 `easyapi-0460-check:local`。初版 22 组执行 `python3 scripts/check-openai-acceptance.py CURRENT OLD`，首跑 21/22，余 1（95.5%）。

| 模块与复现 | 预期 | 首跑实际与状态 |
| --- | --- | --- |
| `check-openai-docker.cjs CURRENT OLD` | 延续[分组、权限、映射、备份、准入等用例](#2026-12-16-openai-调度阈值与-docker-22) | 通过 58/58，退役路由 107/107，均余 0（100.0%） |
| `check-page-layouts.cjs` | 81 个入口分别在桌面和手机宽度渲染 | 通过 162/162，余 0（100.0%），未据此推断页面所有操作可用 |
| `smoke-setup.py` | 安装、混合导入与重放、快照恢复、会话与 TOTP、重启和二次验证 | 失败 0/1，余 1（0.0%）。首版汇总只记录失败，无法定位具体断言 |
| `smoke-realtime.py --image CURRENT --turns --mapped-rates` | HTTP 与 WS 映射后计费一致，收据、钱包和 Key 对账 | 通过 1/1，余 0（100.0%） |
| `smoke-setup.py --<选项>` | 逐组复用[管理操作的 18 项预期](#docker-23-管理操作与整合验收) | 同表每项实际结果，18/18 通过，余 0（100.0%） |

安装失败复测使用同一镜像。`EASYAPI_SMOKE_IMAGE=easyapi-next24-check:local python3 scripts/smoke-setup.py` 通过 1/1，`python3 scripts/check-openai-acceptance.py CURRENT OLD --only setup` 通过 1/1，各余 0（100.0%）。去重后 22/22，余 0（100.0%）。脚本现在安装后轮询 `/setup/status`，汇总失败时仅提供退出码、通过行数与可用的脚本行号。首跑根因未确认。

| 补充模块与复现 | 预期与实际 | 状态 |
| --- | --- | --- |
| `node scripts/check-openai-directory.cjs easyapi-next23-check:local` | 列表与详情只投影 OpenAI 字段。旧镜像首项失败，重启与归档两项未执行 | 失败 1，未测 2，完成 0/3，余 3（0.0%） |
| 同一脚本换用 `CURRENT`，关联上项 | 地址和别名保留，退役字段不返回。旧索引失效后重启仍可读取列表和详情。归档索引与密封凭据未改，无模型调用 | 通过 3/3，余 0（100.0%） |
| `python3 scripts/smoke-protection.py CURRENT` | 安装、登录、合成账号导入、保护预览、未确认关闭与审计、确认还原逐项符合[前轮记录](#docker-23-管理操作与整合验收) | 通过 6/6，余 0（100.0%） |
| `python3 scripts/smoke-realtime.py --image CURRENT` | 并发占用回零，独立连接和预热无扣费 | 通过 |
| 同上加 `--paid` | 取消、断线与重启后用量及扣费符合断言 | 通过 |
| 同上加 `--turns` | 续轮、拒绝、失败计量及诊断隐私符合断言 | 通过 |

含映射优惠共 4 种 WS 运行方式，通过 4/4，余 0（100.0%）。为便于重跑，将已有的目录、保护及其余三种 WS 运行方式并入整合入口，22 组增至 27 组。`--only supplemental` 通过 5/5，余 0（100.0%）。首次 27 组执行中断，只有镜像身份记录，完成 0/27，余 27（0.0%），未测项留待整轮重跑。

## 2026-12-17 Docker 24 支付与原页面操作

在一次性站点执行 `node scripts/check-<脚本名>.cjs easyapi-next24-check:local`，每行独立退出码为 0。支付检查使用合成密钥材料，未发生真实支付。支付 6/6，原页面 14/14，均余 0（100.0%）。与 27 组分列，历史复测不累计。

| 模块与脚本名 | 预期与实际结果 | 状态 |
| --- | --- | --- |
| 支付 `admin-payment-rate` | 匿名与普通用户被拒，面板限流后管理员可访问支付，管理 Key 按权限范围访问独立支付路由 | 通过 3/3 |
| 微信支付 `wxpay-keys` | 错误材料被拒，DER 创建及 PEM 更新均脱敏，重启与切换开关后密钥可复用 | 通过 3/3 |
| 个人资料 `profile-password` | 普通用户手机、管理员桌面均拒绝错误旧密码，修改后清空表单、撤销旧会话，新密码可登录 | 通过 2/2 |
| 使用指南 `usage-guide` | 管理员编辑、预览与发布，另一用户在两种宽度读到 Markdown 与时间戳 | 通过 2/2 |
| MCP `mcp-config` | 开关两态发现和预检，桌面与手机复制或重试，管理设置写入、覆盖与清空均符合断言 | 通过 8/8 |
| MCP `mcp-grants` | 桌面与手机均可查看、取消撤销、确认撤销，刷新后授权状态一致 | 通过 2/2 |

项目 5/8，余 3（62.5%）。后端 HTTP 注册 645/645、行为 774/774，均余 0（100.0%）。Docker 总验收 1/2，余 1（50.0%）。下一轮复跑 27 组，并核对开发缺口。Live 正向建会、控制和终态结算 0/1，余 1（0.0%），未测（跳过）。当前 Linux 容器缺少设备证明提供者，生产链路也尚未接入。仍需处理带种子的会话指纹、批量编辑和严格 lint，完成全量功能回归与最终报告。

### Docker 24 真实文本复测

按[前轮隔离步骤](#docker-与真实账号)，核对常驻镜像 ID 及程序 SHA-256 后，真实订阅账号仅从只读源读取，临时站点数据库放在内存盘，使用临时用户、1 点钱包及总额和 5 小时上限各 1 点的 Key。测试后销毁容器。只发起一次上游生成，消耗真实订阅额度。以下 5/5 通过，余 0（100.0%），与前轮同场景去重。

| 模块 | 预期与实际 | 状态 |
| --- | --- | --- |
| 分组及目录 | 单一可调度账号，Key 可见目标模型，原账号为 session、无种子、enforce | 通过 |
| 流式文本 | `POST /v1/responses`，`gpt-6.2-sol`、`low`、`store=false`，3.52 秒收到 HTTP 200 和 OK，成功终态 1，失败 0 | 通过 |
| 归属与计量 | 账号、分组、请求和响应模型、强度一致，输入 5074，输出 5，结算一条，无用户错误 | 通过 |
| 重启后钱包 | 临时库只扣一笔 0.01019800 点，剩余 0.98980200 点 | 通过 |
| 重启后限额 | 总用量与 5 小时用量均为 0.01019800 点 | 通过 |

### Docker 24 页面补测与公告复测

按命令计 13 组，和前述 14 项不同。运行 `node scripts/check-<脚本名>.cjs easyapi-next24-check:local`。使用 1280 和 390 两种宽度。首轮通过 11/13，余 2（84.6%）。

| 模块与脚本名 | 预期与实际结果 | 首次状态 |
| --- | --- | --- |
| 头像 `profile-avatar` | 上传、替换、刷新显示、移除与刷新清空 | 通过 |
| 昵称 `profile-sources` | 来源提示可见，修改后提示消失，刷新保留 | 通过 |
| 通知 `notify-emails` | 切换、重载、删除最后一个地址、重新加载 | 通过 |
| 余额 `balance-notice-settings` | 个人阈值与系统默认值启停符合断言 | 通过 |
| 模型广场 `plaza-settings` | 旧链接、开关、预览、保存失败后重试、发布和访问权限 | 通过 |
| 匿名公告 `public-banners` | 展示公开横幅，关闭后重载不再显示 | 通过 |
| 公告管理 `admin-announcements` | 预期搜索、预览、取消和确认删除。桌面通过，手机预览通过，点击删除超时，原第 52 行 | 失败 |
| 公告发布 `announcement-publish` | 预期发布和编辑公开公告。原第 15 行查找旧工具栏选择器超时 | 失败 |
| 公告收件箱 `announcement-inbox` | 弹窗确认、个人已读、管理员查阅状态 | 通过 |
| 用量 `usage-date-range` | 撤销和应用日期范围，请求参数与选择一致 | 通过 |
| 用量 `user-usage-dashboard` | 用户看板、指定 Key 和批量统计，越权 403，非法日期范围 400 | 通过 |
| 限流 `panel-rate-settings` | 保存 IP 阈值，两会话共享限制，重启读回一致 | 通过 |
| 黑名单 `email-blacklist` | 延迟处置、再次核验、确认后拒绝旧会话，2 万条上限和越界原子拒绝 | 通过 |

公告首轮复测 0/2，余 2（0.0%）。按角色查找创建按钮仍在第 15 行失败，Escape 未能关闭预览。第二次改用可见的创建按钮和原弹窗关闭按钮后，通过 1/2，余 1（50.0%）。发布与编辑两种宽度及公开读回全部通过，管理手机端点击删除仍在第 54 行超时。累计 12/13，余 1（92.3%）。

第三次复测按标题筛选目标横幅，通过原按钮取消、确认删除并查看公开列表，普通用户直调管理接口返回 403。`admin-announcements` 通过 1/1，余 0（100.0%）。13 组去重后 13/13，余 0（100.0%）。原来不筛选时的手机点击超时未定位。仅更改脚本，未调整应用页面。

### Docker 24 整合重跑

`python3 scripts/check-openai-acceptance.py easyapi-next24-check:local easyapi-0460-check:local`。首次完整跑完 26/27，余 1（96.3%）。[安装恢复与补充检查](#docker-24-安装恢复与补充检查)中的 OpenAI 套件、布局、安装恢复、目录、保护和四种 WS 共 9/9，余 0（100.0%）。[18 组管理操作](#docker-23-管理操作与整合验收)通过 17/18，余 1（94.4%），除 `user-levels` 外每项结果与表中预期一致。该组在 `smoke-setup.py` 第 602 行调用浏览器脚本时失败，仅回报一行通过，未确定原因。独立执行 `EASYAPI_SMOKE_IMAGE=easyapi-next24-check:local python3 scripts/smoke-setup.py --user-levels`，桌面、手机规则编辑与成员转移和重启读回均通过，复测 1/1，余 0（100.0%）。去重后 27/27，余 0（100.0%）。

## 2026-12-17 OpenAI 账号编辑与 Docker 25

核对 `v0.0.103` 的 `BulkEditAccountModal.vue`、`api/admin/accounts.ts` 的 update 和 bulkUpdate、`routes/admin.go`、`account_handler.go`、`account_repo.go`。原服务会在网络身份变更后处理不同平台的探测快照。按 OpenAI 范围，仅清理当前上游计费探测。单条、批量编辑不再写入旧用量分组索引。旧协议字段批量写入运行账号时整批返回 400，归档账号仍返回 404，空筛选无写入。导入器继续剔除不可信的探测状态，未改变备份格式或放开普通编辑写入这些字段。

| 模块与复现 | 预期与实际结果 | 状态 |
| --- | --- | --- |
| `node scripts/check-openai-edit-archive.cjs easyapi-next24-check:local` 初版夹具 | 预检时发现普通导入已按约定过滤 Ollama 与计费探测状态，夹具不适用，未进入编辑测试 | 准备失败 0/1，余 1（0.0%） |
| 同命令改用导入可保留的历史记录 | 编辑前授权备份可读，单账号变更代理后历史快照丢失，后续三项未执行 | 失败 1，未测 3，完成 0/4，余 4（0.0%） |
| 第 80 轮 `cargo fmt --all -- --check` 和 `cargo test --locked --features legacy-postgres -j 1 --lib proxy_change::` | 格式通过。501 个有效探测分两批通知，第二批失败可整笔回滚，重复失效无额外通知，历史快照保留 | 单测通过 1/1，余 0（100.0%），未改变库测试分母 |

构建首轮因临时目录缺 OpenSSL 头文件中止。恢复命令初次重复指定 Dockerfile 来源被拒，随后仅从标准输入读固定 `rust:1.91-bookworm` 构建文件，恢复 Linux ARM64 依赖。下一次构建发现 SQLite 生成绑定文件缺失。仅清理交叉构建中 `libsqlite3-sys` 的主机与目标缓存后重编成功，307 条构建警告仍存在。使用相同静态资源和 Dockerfile 运行阶段封装。构建结果 1/1，余 0（100.0%）。

### Docker 25 定向检查

执行 `node scripts/check-<脚本名>.cjs easyapi-next25-check:local`。各脚本使用隔离站点。离线检查另用只读源卷、内存盘与禁网容器。首次离线启动脚本遗漏模式参数，启动前退出，准备 0/1，余 1（0.0%）。补上原配置参数后准备 1/1，余 0（100.0%）。合计通过 21/21，余 0（100.0%）。

| 脚本及场景 | 预期与实际 | 状态 |
| --- | --- | --- |
| `openai-edit-archive`，关联 Docker 24 失败 | 更换代理、批量更换代理同时更新模型映射、修改关联代理均保留历史快照和原凭据，三种退役字段写入均 400 且优先级未改 | 通过 4/4 |
| `openai-directory` | 自定义地址、别名、重启、旧索引与密封行保持，模型调用 0 次 | 通过 3/3 |
| `openai-bulk` | 非正负载无副作用，混合有效字段可保存，归档和活动账号混合请求整体拒绝 | 通过 3/3 |
| `openai-account-editor` | 两种宽度管理员可保存并读回别名和自定义端点，成员直达和写入被拒 | 通过 4/4 |
| `openai-backup-formats` | 无头和三类旧格式、错误版本与类型、停用过期代理绑定、独立站点还原均符合预期 | 通过 4/4 |
| [真实账号离线读回](#真实账号离线复测) | 列表详情相符，敏感字段和退役用量未显示，模型可见，调用与扣款均为 0 | 通过 3/3 |

本地 `easyapi-local-launch` 的应用容器已在定向通过后、整合回归前重建。镜像 `easyapi-next25-check:local`（`0840a2dfe1d8`），容器运行进程 SHA-256 `a271d8125688c095a1cdf5d2806ae1d16c71005910731a1eaded5cd482eeeb0f`，与隔离测试二进制相同。`127.0.0.1:18080` 健康、已安装、分组入口、环境和 Compose 哈希、数据及运行时卷均核对通过。沿用 0461，无新迁移，无密钥变更。回退前排空请求并备份，使用 `easyapi-local-launch-easyapi:before-real25-8eef416d457a` 重建应用并保留原卷。回退会恢复编辑时丢弃部分历史快照的行为。

项目 5/8，余 3（62.5%）。后端 HTTP 注册 645/645，余 0（100.0%）。Docker 总验收 1/2，余 1（50.0%）。下一轮重跑 Rust 和 Docker 整合入口，原 27 组增加账号编辑归档保护 1 组，共 28 组。后端完整兼容、功能回归与最终报告仍待交付。

### Docker 25 Rust 与整合回归

#### Rust 第 81 至 83 轮

均使用 `--locked --features legacy-postgres -j 1`。第 81、82 轮按主进程结果统计，子进程和定向复测不另加到分母。

| 模块与复现 | 预期 | 实际与状态 |
| --- | --- | --- |
| 第 81 轮 `cargo test --locked --features legacy-postgres -j 1 --test auth_http -- --test-threads=3` | 验证 HTTP 权限、旧协议拒绝、归档隔离及现有网关、计费等行为 | 247.08 秒，774/774 通过，余 0（100.0%），无忽略和筛除 |
| 第 82 轮库，`accounts::proxy_fallback::tests` | 代理切换后仅清当前计费探测，保留历史快照 | `moves_only_live_accounts_and_invalidates_the_correct_encrypted_fields` 和 `unchanged_api_key_identity_and_spark_settings_follow_distinct_revert_rules` 在原测试第 158、259 行失败。旧断言仍要求移除历史快照。库首跑通过 633/635，余 2（99.7%） |
| 第 83 轮 `cargo test --locked --features legacy-postgres -j 1 --lib -- --test-threads=2 proxy_fallback::tests:: proxy_change::tests::` | 复测上两项，同时验证过期代理链、损坏数据回滚、通知失败与分批提交 | 补入仅有历史记录和同时含当前探测的两类账号。仅前者不改写、不通知，后者只清当前探测。影子账号保留历史并清理不适用的计费开关。41.44 秒，6/6 通过，余 0（100.0%），筛除 629 项。库去重 635/635，余 0（100.0%） |

第 82 轮命令在仓库根目录执行。`--no-fail-fast` 允许库测试失败后继续验证其余目标。

```bash
python3 - <<'PY'
from pathlib import Path
import subprocess
args = ['cargo', 'test', '--locked', '-j', '1', '--workspace', '--features', 'legacy-postgres', '--lib', '--bins']
for target in sorted(Path('tests').glob('*.rs')):
    if target.stem != 'auth_http':
        args.extend(['--test', target.stem])
raise SystemExit(subprocess.call(args + ['--no-fail-fast', '--', '--test-threads=3']))
PY
```

第 82 轮首跑 875/877，余 2（99.8%），退出码 101，仅库目标失败。除上表库 633/635 外，CLI 41/41、备份 2/2、候选库 1/1、图片请求 3/3、导入退款占用 1/1、返利退款 1/1、钱包退款 2/2、会话与各版本升级 172/172、安装 2/2、注册 6/6、钱包扣款 11/11，均通过，余 0（100.0%）。与第 83 轮复测去重，非 HTTP 共 877/877，余 0（100.0%）。

#### 代理原页面复测

`node scripts/check-proxy-edit.cjs easyapi-next25-check:local easyapi-next24-check:local`。首轮只用当前版本失败，加入上一版对照后在原第 91 行失败，诊断重跑在第 98 行发现差异只涉及异步延迟探测与地理位置字段。各次 0/1，余 1（0.0%）。改为等待两条探测均结束再采集基线，保留全部字段比对，避免将敏感快照写入失败输出。复测通过 1/1，余 0（100.0%）。管理员在 1280 和 390 像素宽度取消、保存、重开，普通用户权限、同网络不同 UUID、唯一及歧义引用、统计、强杀重启、两版快照恢复和回退均符合断言。

#### Docker 25 整合入口

`python3 scripts/check-openai-acceptance.py easyapi-next25-check:local easyapi-0460-check:local` 固定本地镜像 ID，临时站点使用合成数据。首跑退出 1，通过 27/28，余 1（96.4%）。与上一轮相比，增加 1 组账号编辑归档保护。单独复测后去重通过 28/28，余 0（100.0%）。

| 模块与场景 | 预期及实测 | 首跑状态 |
| --- | --- | --- |
| OpenAI 回归 | [分组与管理入口、权限、备份与网关](#docker-24-安装恢复与补充检查) 58/58，退役路由 107/107。Live 只覆盖准入、拒绝与未扣款 | 通过 1/1 |
| 页面渲染 | 81 个路由在 1280 和 390 像素下均渲染成功，162/162 | 通过 1/1 |
| 安装和恢复 | 完成安装、混合导入与重放、备份恢复、会话、重启和二次验证 | 通过 1/1 |
| 自定义端点 | [账号目录断言](#docker-25-定向检查)均通过，3/3 | 通过 1/1 |
| 编辑归档保护 | [账号及代理编辑断言](#docker-25-定向检查)均通过，4/4 | 通过 1/1 |
| 账号保护 | 预期安装、登录、导入、严格模式、拒绝与审计及恢复均成功。仅首项健康与安装页通过，随后在 `smoke-protection.py` 第 34 行状态码检查失败。具体请求与状态码未记录，原因未确认 | 失败 0/1 |
| WS 仪表盘、付费和多轮 | 按[原回环断言](#docker-23-管理操作与整合验收)分别核对占用、预热、取消与断线重启、多轮结算 | 各通过 1/1，共 3/3 |
| 映射后 HTTP 和 WS | 两种协议按转发目标计费，收据、钱包和 Key 相符 | 通过 1/1 |
| 管理端原页面操作 | 按[18 组原选项与逐项预期](#docker-23-管理操作与整合验收)运行。钱包、用户创建、批量限额、等级、分组 RPM、组用量、用户属性、属性定义、用户编辑、转组、代理账号、重置卡、默认权益恢复、删除、单删验证、批删验证、目录用量和订阅管理均与表中实际结果一致 | 各通过 1/1，共 18/18 |

保护失败复测执行 `python3 scripts/smoke-protection.py easyapi-next25-check:local`。原脚本同镜像 6/6 通过，余 0（100.0%）。为避免安装后监听器切换影响后一步，脚本增加轮询只读 `/setup/status`，不重试安装、登录和修改请求。修改后同命令再测 6/6 通过，余 0（100.0%），仅计入原保护组一次。

#### Docker 25 代理与公告补测

使用 `node scripts/check-<名称>.cjs easyapi-next25-check:local`，前三项追加参数 `easyapi-next24-check:local`。仅创建临时卷，代理测试使用本地模拟服务。首跑通过 3/6，余 3（50.0%）。复测通过 3/3，余 0（100.0%），本组去重通过 6/6，余 0（100.0%）。

| 模块与脚本 | 预期、首跑与复测 | 状态 |
| --- | --- | --- |
| 快速添加 `proxy-batch` | 两端添加、部分或全部跳过、权限、探测与重启后核对两版备份。原第 108 行恢复旧快照比对失败。待导入探测落库后取基线，全字段一致 | 失败后通过 |
| 标准创建 `proxy-create` | 两端取消与创建、备用代理、异步位置、过期结果、强杀后重放、两版恢复、并发安装。首跑仅有断言失败，未确定具体行。改用已完成探测的基线后全部通过 | 失败后通过 |
| 连通测试 `proxy-test` | 成功、失败、选中项、筛选、空列表、跨页 201 项、撤销、取消、写锁、重启和恢复。旧第 234 行错误假定导入无探测。新断言先确认两条回环端口均探测失败，再将恢复结果与完整基线逐字段比对，通过 | 失败后通过 |
| 导出 `proxy-export` | 权限、二次验证、两端取消、筛选下载、独立卷 UI 导入、重放与重启。此次未设置额外 Go 联测程序 | 通过 |
| 公告管理 `admin-announcements` | 两端筛选、Markdown 预览、取消及确认删除，核对公开列表 | 通过 |
| 公告发布 `announcement-publish` | 两端发布、只提交变更正文、二次读取公开内容 | 通过 |

代理编辑、创建、快速添加、手动测试统一使用 `local-proxy-site.cjs` 的探测完成检查后，四个脚本分别复测通过 1/1，合计 4/4，余 0（100.0%），不重复计数。统一入口 `--only supplemental` 复测自定义端点、编辑归档、保护及三种 WS 场景，6/6 通过，余 0（100.0%）。

#### Docker 25 真实账号与个人 Key

核对 Docker 25 的同一程序 SHA-256，在禁网容器中按[离线步骤](#真实账号离线复测)使用只读源、内存盘、临时用户和临时 Key。仅向容器自身的本地接口发请求。账号记录按加密内容和优先级比较，仅记录是否一致。5/5 通过，余 0（100.0%）。

| 场景 | 预期及实测 | 状态 |
| --- | --- | --- |
| 普通用户 | 管理账号详情和批量写入均返回 403，记录未变 | 通过 |
| 管理员混合更新 | 将优先级与三个退役协议字段各混合提交一次，均返回 400，原记录不变 | 通过 |
| 停用个人 Key | `PUT /api/v1/keys/{id}` 设为 `inactive`，模型列表和 `gpt-6.2-sol`、`low` 的 Responses 请求均为 401 | 通过 |
| 重启与恢复 | 重启后两请求仍为 401，重新启用临时 Key 后模型重新可见 | 通过 |
| 用量及数据 | 调用与钱包扣款记录均为 0，余额仍为 1 点，总限额与 5 小时用量均为 0，账号加密内容及优先级保持 | 通过 |

合成数据复现 `node scripts/check-openai-key-lifecycle.cjs easyapi-next25-check:local` 另通过 5/5，余 0（100.0%）。使用回环端点和合成账号，核验对外字段、账单及额度。真实订阅生成仅引用 [Docker 24](#docker-24-真实文本复测) 的在线结果。Docker 25 本次未再发上游生成请求。

#### Docker 25 批量操作

`node scripts/check-account-bulk-<名称>.cjs easyapi-next25-check:local`，前三项另传 `easyapi-next24-check:local`。浏览器采用 1280 与 390 像素，复核成员拒绝、管理员操作、重启及恢复。按脚本计组，4/4 通过，余 0（100.0%）。

| 模块 | 预期与实测 | 状态 |
| --- | --- | --- |
| 字段 `fields` | 桌面勾选和手机筛选，取消时无写入。并发、优先级及状态生效，手机提交零负载保留原值 18，未选账号不变 | 通过 |
| 分组 `groups` | 取消无写入，筛选清空关系，勾选后保持分组顺序、账号 ID 及范围外数据，恢复快照一致 | 通过 |
| 调度 `scheduling` | 桌面停用 2 人、手机全选停用 1001 个账号、桌面重新启用 2 个，剩余 999 个停用，筛选外账号保持开启 | 通过 |
| 倍率 `rate` | 桌面与手机分别操作勾选和筛选，倍率依次为 1.25、0.37、2.75、0。重启保留零值，独立卷恢复先前快照及导出一致 | 通过 |

统一复测命令 `python3 scripts/check-openai-acceptance.py easyapi-next25-check:local easyapi-next24-check:local --only operations`。个人 Key 1 组、批量编辑 4 组、代理 5 组、公告 2 组，逐项与前表结果一致。检查通过 12/12，余 0（100.0%）。按相同 SQLite 0461 版本的两次构建验证恢复，不加入原 28 组分母。

## 2026-12-17 OpenAI 管理员连接测试与 Docker 26

### Docker 26 真实订阅连接测试

核对固定版 `AccountTestModal.vue`、`api/admin/accounts.ts`、`routes/admin.go`、`account_handler.go` 的 `Test` 及 `account_test_service.go` 与 OpenAI OAuth 测试。普通订阅测试使用 Responses 流，账号端点必须返回原页面可消费的 SSE。管理员才可触发。新增可选 `reasoning_effort` 用于手动订阅文本请求，缺省不增加字段。未修改前端。选取原生 HTTP 支持的身份配置，对受保护请求按所选模型、映射、输入和强度重建预期内容，发送前比较整个 JSON。未更改定时任务和模型指纹任务的准入。

| 模块与复现 | 预期与实测 | 状态 |
| --- | --- | --- |
| Docker 25 真实订阅禁网副本，原页面 `default` 模式 | 预期管理员可开始普通订阅文本测试。旧版本对 `session`、无种子、`enforce` 直接返回保护不支持的错误，`test_start` 0 次 | 失败 0/1，余 1（0.0%） |
| Docker 26 同副本，关联上项 | 收到一次 `test_start`，随后上游不可达，出现终态错误，无成功终态 | 通过 1/1，余 0（100.0%） |
| Docker 26 [权限及临时 Key 停用](#docker-25-真实账号与个人-key) | 仍按前表逐项通过，未产生上游调用或成员扣款 | 通过 5/5，余 0（100.0%） |
| Docker 26 真实订阅联网，`POST /api/v1/admin/accounts/{id}/test` | 只读源、内存盘及临时站点，保留账号原保护设置。`model_id=gpt-6.2-sol`、`mode=default`、`reasoning_effort=low`。HTTP 200，3.23 秒，收到一次开始和一次成功完成，错误 0 次，回复 `OK`。成员钱包仍 1 点，扣款 0 笔 | 通过 1/1，余 0（100.0%） |
| Rust 第 84 轮 `cargo test --locked --features legacy-postgres -j 1 --lib -- --test-threads=2 connection_test:: openai_ws::tests::` | 新增两项，覆盖篡改丢失模型、输入、指令、强度、存储或流标志，以及拒绝未支持的身份、代理和传输。5.38 秒，筛除 613 项。格式检查通过 | 通过 24/24，余 0（100.0%） |
| Rust 第 85 轮，重跑[第 81 轮 HTTP 命令](#rust-第-81-至-83-轮) | 270.44 秒，0 失败、0 忽略、0 筛除 | 通过 774/774，余 0（100.0%） |

真实管理接口另消耗一次订阅调用，未用个人 Key 计价，个人 Key 计费仍以 [Docker 24](#docker-24-真实文本复测) 为准。真实账号没有进入浏览器夹具、日志、Git 或迁移样本。

### Docker 26 保护与原页面

`node scripts/check-openai-protected-probe.cjs easyapi-next26-check:local` 使用合成 OAuth 账号，域名指向容器回环。首轮通过 3/5，余 2（60.0%），桌面脚本第 83 行再次读取浏览器已消费的 SSE 响应时出错，手机未测。改为直接检查页面显示，独立 HTTP 检查仍校验 SSE。第二轮通过 4/5，余 1（80.0%），手机菜单第 75 行超时。使用原触屏操作并在菜单出现前完成滚动，第三轮通过 5/5，余 0（100.0%）。

| 模块与场景 | 预期与实测 | 复测状态 |
| --- | --- | --- |
| 普通用户 | 直调测试接口 403 | 通过 |
| 保护边界 | Compact、图片、未知模式均拒绝，非法强度不发送 | 通过 |
| 默认文本 | `low` 开始事件的目标模型正确，上游不可达后只有错误，无成功完成事件 | 通过 |
| 桌面 1280 | 原菜单打开测试弹窗，点击后显示已连接本地 API、上游错误和重试按钮，保护读回一致 | 通过 |
| 手机 390 | 触屏打开相同菜单，错误与重试可见，无凭据回显，保护设置未改变 | 通过 |

部署镜像 `easyapi-next26-check:local`（`098eed8c7e18`），运行进程 SHA-256 `661515037c0d0e7e71aceb1fce155ddec90fa3f47243e49b559315feca870bde` 与联测程序一致。`easyapi-local-launch` 原应用容器已重建，`127.0.0.1:18080` 返回健康，安装状态、分组入口、环境、Compose 配置哈希、data 与 runtime 卷均已验证。SQLite 仍为 0461。无新增迁移，未更换密钥。回退前排空请求并备份，保留两个卷，使用 `easyapi-local-launch-easyapi:before-real26-0840a2dfe1d8` 重建应用，受保护的管理测试将重新被拒绝。交叉构建仍有 307 条警告，严格 Clippy 先前失败，未宣称通过。

### Docker 26 整合与回归

#### 连接测试重试与管理操作

再次执行 `node scripts/check-openai-protected-probe.cjs easyapi-next26-check:local`。在[原 5 项](#docker-26-保护与原页面)基础上，加桌面与手机各 1 项成功重试。通过 7/7，余 0（100.0%）。初次点击继续向容器发请求，确认错误可见后，仅在浏览器拦截下一次重试。两端重新提交的参数与首次相同，开始提示均只显示 1 次，旧错误已清除，两个内容片段正确拼接，出现成功完成提示，保护配置未改变。该回放只验证界面，真实上游的成功响应见[管理员联网实测](#docker-26-真实订阅连接测试)。

`python3 scripts/check-openai-acceptance.py easyapi-next26-check:local easyapi-next25-check:local --only operations` 使用同为 SQLite 0461 的两版镜像。原 12 组首轮通过 11/12，余 1（91.7%），进程退出 1。独立复测后去重通过 12/12，余 0（100.0%）。

| 模块与复现依据 | 预期与实际 | 首轮状态 |
| --- | --- | --- |
| [个人 Key](#docker-25-真实账号与个人-key) | 合成成员无管理权限，停用与重启后模型及生成仍被拒绝，重新启用后模型可见，钱包与限额未扣 | 通过 1/1 |
| [批量字段、分组、倍率](#docker-25-批量操作) | 两端选中范围、取消、分组顺序、零值及重启后数据与前表一致 | 通过 3/3 |
| 批量调度 `account-bulk-scheduling` | 桌面停用 2 人和手机筛选停用 1001 人均通过。预期桌面重新启用 2 人并完成恢复核对，脚本仅输出前两项通过，退出 1。原入口无失败行号，未确认根因 | 失败 0/1 |
| [代理操作](#docker-25-代理与公告补测)与[编辑](#代理原页面复测) | 标准创建、快速添加、编辑、连通性、二次验证导出分别通过。导入探测落库后按完整字段核对恢复结果 | 通过 5/5 |
| [公告管理与发布](#docker-25-代理与公告补测) | 两端筛选、预览、取消、删除和发布后公开内容均符合预期 | 通过 2/2 |

批量调度首次复测 `node scripts/check-account-bulk-scheduling.cjs easyapi-next26-check:local easyapi-next25-check:local` 通过 4/4，余 0（100.0%）。重新启用后恰好 999 人停用，范围外账号保持启用，成员拒绝、强杀重启、快照恢复和旧版回退均通过。为便于排查再次失败的情况，脚本只输出已知脚本名与数字行号，统一入口按相同格式提取，不回显异常正文。按统一入口固定镜像 ID 和要求 4 条通过记录再次独立复测，通过 1/1，余 0（100.0%）。未修改调度逻辑或降低通过门槛。

固定基线核对 `bash scripts/check-ui-scope.sh ../EasySub2api v0.0.103`。98 个视图与 248 个保留组件均在，共 346/346，余 0（100.0%），排除已退役的 `GrokQuotaProbeCell.vue`。脚本退出 1 提示人工复核，逐项比较后确认原模型广场设置路由切换为独立页面、侧栏两处按钮使用 `LiquidButton`，开关文件无差异。该结构核对不计入页面交互测试。

#### Docker 26 真实个人 Key 计费复测

按 [Docker 24 步骤](#docker-24-真实文本复测)单独核验部署后的程序。对比常驻进程、隔离容器内程序的 SHA-256，均为 `661515037c0d0e7e71aceb1fce155ddec90fa3f47243e49b559315feca870bde`。源卷只读，临时库在内存盘，关闭刷新，容器禁止日志并在退出后删除。实际再次使用 1 次订阅生成额度。通过 5/5，余 0（100.0%），与历史同项去重。

| 模块 | 预期及实际 | 状态 |
| --- | --- | --- |
| 分组与模型 | 仅有一个符合条件的 OpenAI 账号，保留 `session` 无种子及 `enforce`，临时 Key 可见 `gpt-6.2-sol` | 通过 |
| 响应流 | `POST /v1/responses`，`low`、`store=false`、输出上限 64。HTTP 200，4.25 秒，内容 `OK`，完成事件 1 次，错误 0 次 | 通过 |
| 归属与用量 | 请求及响应模型、强度、分组和账号一致，输入 5074，输出 5，结算一条，用户错误为零 | 通过 |
| 重启后钱包 | 从临时钱包的 1 点扣款 1 次，金额 `0.01019800` 点，余额 `0.98980200` 点 | 通过 |
| 重启后额度 | 总额和 5 小时窗口各计 `0.01019800` 点，与扣款一致 | 通过 |

上述扣款仅在临时钱包。[管理员测试](#docker-26-真实订阅连接测试)另一次请求未从成员钱包扣款。两条链路均使用真实订阅，未触发 Live 建会。

#### Rust 第 86 轮

`cargo test --locked --features legacy-postgres -j 1 --lib -- --test-threads=3` 重跑整个库，1061.13 秒通过 637/637，余 0（100.0%），无忽略、筛除或失败。相对[第 82、83 轮](#rust-第-81-至-83-轮)增加 2 项[手动连接保护](#docker-26-真实订阅连接测试)，历史快照保留和影子账号的旧失败均再次通过。

#### Rust 第 87 轮及迁移复测

按[第 82 轮命令](#rust-第-81-至-83-轮)去掉 `--lib` 后复跑全部 CLI 和非 HTTP 集成目标。预期覆盖候选校验、升级、退款、并发钱包扣款及中断恢复等。主进程实际通过 242/242，余 0（100.0%），含 CLI 41、备份 2、候选 1、图片请求 3、导入退款占用 1、返利退款 1、钱包退款 2、会话与版本升级 172、安装 2、注册 6、钱包扣款 11，无失败、忽略或筛除。与第 86 轮库合计通过 879/879，余 0（100.0%）。`cargo fmt --all -- --check` 通过。严格 Clippy 前次未通过。

按[迁移报告](migration-report.md)的联合命令改用 `easyapi-next26-check:local`。第 25 次复测载入 333 条源迁移，核对合成身份与二次验证、Key 所属和顺序、钱包、订阅、账号代理及倍率、归档冲突、重跑与恢复，进程退出 0。联合场景 1/1，迁移累计仍为 3/3，均余 0（100.0%）。未切换运营库。

#### Docker 26 统一入口

`python3 scripts/check-openai-acceptance.py easyapi-next26-check:local easyapi-0460-check:local` 首轮退出 1，27/28，余 1（96.4%）。[前十组](#docker-25-整合入口)全部符合表中预期，包括 OpenAI 58 项、退役操作 107 项、渲染 162 项、安装与恢复、目录、编辑保护、账号保护及四种实时与映射场景。[18 组管理操作](#docker-23-管理操作与整合验收)除用户属性外均与原逐项结果一致。用户属性在 `smoke-setup.py` 第 54 行等待健康检查超时，无法区分首次启动或重启。运行 `EASYAPI_SMOKE_IMAGE=easyapi-next26-check:local python3 scripts/smoke-setup.py --user-attributes` 独立复测，桌面、手机编辑及重开成功，重启后保留 `region-390` 和原始创建时间。通过 1/1，余 0（100.0%），统一入口复测去重 28/28，余 0（100.0%）。

[操作复测](#连接测试重试与管理操作)用同一命令加入受保护连接测试，分母从 12 增为 13，整轮 13/13，余 0（100.0%），含之前中断的调度。错误诊断以 4 个合成异常验证只提取已知脚本数字行号，忽略零值、其他脚本和附带文本，4/4 通过，余 0（100.0%）。10 个 Node 脚本的 `node --check` 和两项 Python `ast.parse` 通过。

## 2026-12-17 OpenAI 连接弹窗与 Docker 27 至 29

清理 `AccountTestModal.vue` 中的 Grok 测试模式、专属上传和 Sonnet 优先选项。固定上游的模型目录、共享提示词、图片预览、Compact、异常终态和取消语义继续覆盖，保留通用媒体响应。只允许 OpenAI 账号加载模型和发起测试，默认使用目录第一项，不过滤自定义别名。切换账号时清空旧选择，晚到的响应丢弃。目录出错显示中英文提示。仅使用合成浏览器夹具。

| 模块与复现依据 | 预期与实际 | 状态 |
| --- | --- | --- |
| 弹窗单测，前端目录 `pnpm test:run AccountTestModal.spec.ts --minWorkers=1 --maxWorkers=1` | 首次只指定最大线程，线程上下限冲突，0/12 执行，余 12（0.0%）。修正命令后，默认目录、别名、跨账号提示词、请求与流超时、中断、图片、Compact 和状态显示均符合预期。新增归档拒绝、旧响应迟到、目录失败三个用例 | 复测通过 12/12，余 0（100.0%） |
| 前端全量第 88、89 轮 `pnpm test:run --minWorkers=1 --maxWorkers=2` | 27 及 28 分别运行 115.05 和 129.05 秒，均 317 个文件，分母较第 75 轮增加上述三项。保留环境与 Sass 警告 | 各通过 2279/2279，余 0（100.0%） |
| Docker 27 静态资源 | 首次打包时公开产物为 0600，容器用户 10001 无法读取首页，预检 0/1，余 1（0.0%），未部署。只对公开产物设目录 0755、文件 0644 后重新构建，288 个文件全可读 | 复测通过 1/1，余 0（100.0%） |
| Docker 27 整合与操作 | [统一入口](#docker-26-统一入口)将当前镜像换为 `easyapi-next27-check:local`，升级基线 0460，操作基线 `easyapi-next26-check:local`。各组逐项达到前表预期，含用户属性和批量调度，页面 162/162 | 首轮 28/28、13/13，均余 0（100.0%） |
| Docker 27、28 原页面 | `node scripts/check-openai-protected-probe.cjs easyapi-next27-check:local after`，28 替换镜像标签。按[重试场景](#连接测试重试与管理操作)均通过。初始截图处于转场中，等待字体与动画完成后重拍。手机按钮浅底白字，28 改默认样式后仍然存在 | 交互各 7/7，余 0（100.0%）。可读性各 0/1，余 1（0.0%） |
| Docker 29 按钮对比度与原页面 | 同脚本改为 `easyapi-next29-check:local after`。首次与诊断复测发现白色文字和透明度 0.12 的白色背景，桌面检查中止，手机未测，各 3/7，余 4（42.9%）。限定该按钮使用实底反色主题变量，重建后 1280 和 390 两端均为 19.90:1，超过 4.5 阈值，错误及重试仍符合预期 | 复测 7/7，余 0（100.0%），对比度 2/2，余 0（100.0%） |

[桌面改前](evidence/openai-probe/before-1280.png) · [桌面改后](evidence/openai-probe/after-1280.png) · [手机改前](evidence/openai-probe/before-390.png) · [手机改后](evidence/openai-probe/after-390.png)。截图使用合成账号默认目录，不代表真实联测的模型选择。27、28、29 的 `pnpm typecheck` 与 Vite 生产构建均通过。29 再次执行弹窗测试 12/12，余 0（100.0%）。固定版范围脚本仍提示已复核的两处差异，346/346 个保留文件可用，余 0（100.0%），退出 1。

27（`399fd129e318`）、28（`56b3880203c7`）、29（`0a23a22803ed`）分别重建本地镜像与应用容器。27 完成回归后 Docker Desktop 停止，重新启动 Docker 和原容器，核实服务恢复。29 运行于 `127.0.0.1:18080`，检查健康、安装、分组、环境、配置哈希、数据卷和运行时卷通过。三版使用与 26 真实联测相同的 Rust 程序，未重复请求上游。29 只定向验证受影响的弹窗。无数据库升级或换密钥。保留两卷，回退时可将 `easyapi-local-launch-easyapi:before-probe29-56b3880203c7` 恢复为应用镜像并重建，按钮将回到低对比度样式。

项目交付 5/8，余 3（62.5%）。HTTP 注册 645/645、HTTP 行为 774/774、非 HTTP 879/879，均余 0（100.0%）。Docker 总验收 1/2，余 1（50.0%）。Live 成功路径 0/1，余 1（0.0%），未测（跳过）。Linux Docker 无设备证明提供方，原生路径也尚未接通，准入后仍返回 503。后续需完成 Live 建会、双向控制、费率冻结与终态结算、持久种子账号及批量兼容，处理严格 lint，继续全量功能回归和最终报告。
