# 固定上游页面差异

更新于 2026-12-26 · [当前功能树](page-tree.md) · [验证记录](test-report.md#2026-12-26-项目清理)

在仓库根目录执行 `bash scripts/check-ui-scope.sh <EasySub2api仓库> v0.0.103`。上游提交为 `895bbb145330b837e5bee817749dda7a13326dac`。检查脚本按上游 98 个视图和 248 个组件的原始路径查找对应的 React 文件。它会报告已合并、改名和下线的路径。保留原始检查规则和非零退出码，以便看见新增差异。

| 阶段 | 缺少的旧路径 | 原因 |
| --- | ---: | --- |
| 清理前 | 34 | 导航、功能开关、模型展示、订阅与使用记录等已调整 |
| 旧实现清理 | 64 | 旧页面或组件没有运行入口，关联的旧客户端和样式同时清理 |
| 统一加载样式 | 1 | 骨架组件已由 [LoadingState](../frontend/src/components/common/LoadingState.tsx) 和 [LoadingSpinner](../frontend/src/components/common/LoadingSpinner.tsx) 替代。见[复测记录](test-report.md#2026-12-26-账号详情与加载状态) |
| 个人资料与登录 | 10 | 移除头像、通行密钥、钉钉、通用 OIDC、微信登录及配套补全账号表单 |
| 当前合计 | 109 | 下列路径的并集。不能据此推断正在使用的页面缺失或所有功能已验收 |

## 当前入口

| 旧功能 | 现在的处理 |
| --- | --- |
| 顶栏、版本、功能开关 | [侧栏](../frontend/src/components/layout/AppSidebar.tsx)含模式切换、版本和个人操作。功能入口按角色与实际配置显示 |
| 各平台账号、配额和分组专属控件 | [账号列表](../frontend/src/views/admin/AccountsView.tsx)、[账号监控](../frontend/src/views/admin/AccountMonitorView.tsx)和[分组](../frontend/src/views/admin/GroupsView.tsx)使用现行 OpenAI 逻辑。旧平台专属操作下线 |
| 渠道监控、状态页、旧用量页 | 旧渠道监控和公开状态页已下线。[流量监控](../frontend/src/views/admin/gateway/TrafficView.tsx)保留管理员请求与用量分析。用户的可用渠道和使用记录仍是独立入口 |
| 旧订单、订阅、支付和用户仪表盘组件 | 充值、订单和个人仪表盘使用现行视图。历史账务与导入所需结构保留 |
| 其他旧控件 | 共享列表使用 [DataTable](../frontend/src/components/common/DataTable.tsx) 和 [Liquid](../frontend/src/components/liquid.tsx)。不再由旧组件提供备用实现 |

## 路径清单

下表相对于 `frontend/src/`，列出文件名，扩展名均为 `.tsx`。表中每一项都对应脚本的一条 `Missing or empty` 输出。

### 统一加载样式

| 目录 | 数量 | 旧文件 |
| --- | ---: | --- |
| `components/common` | 1 | `Skeleton` |

### 旧实现清理

| 目录 | 数量 | 文件 |
| --- | ---: | --- |
| `components/account` | 14 | `AccountCapacityCell`、`AccountGroupsCell`、`CNProviderBalanceCell`、`CNProviderQuotaCell`、`CapacityBadge`、`ClaudeResetCreditsCell`、`CnBaseUrlPresets`、`GrokModelDiagnosticsPanel`、`HeaderOverrideEditor`、`HeaderOverrideJsonTools`、`OllamaCloudUsageCell`、`OllamaCloudUsageSettings`、`OpenCodeGoUsageCell`、`QuotaBadge` |
| `components/admin` | 2 | `AdminComplianceDialog`、`OpenCodeUsageSettings` |
| `components/admin/account` | 1 | `AccountStatsModal` |
| `components/admin/channel` | 4 | `IntervalRow`、`ModelTagInput`、`PricingEntryCard`、`TimePricingSection` |
| `components/admin/group` | 1 | `GroupRateMultipliersModal` |
| `components/admin/monitor` | 9 | `MonitorActionsCell`、`MonitorAdvancedRequestConfig`、`MonitorFiltersBar`、`MonitorFormDialog`、`MonitorKeyPickerDialog`、`MonitorPrimaryModelCell`、`MonitorRunResultDialog`、`MonitorTemplateApplyPickerDialog`、`MonitorTemplateManagerDialog` |
| `components/admin/payment` | 4 | `AdminOrderDetail`、`AdminOrderTable`、`PaymentMethodChart`、`TopUsersLeaderboard` |
| `components/common` | 9 | `AnnouncementBanner`、`AnnouncementBell`、`AutoRefreshButton`、`GrokFreeIcon`、`Input`、`MonitorQuotaView`、`StatCard`、`StatusBadge`、`VersionBadge` |
| `components/layout` | 1 | `PublicMonitorLayout` |
| `components/payment` | 2 | `PaymentQRDialog`、`StripePaymentInline` |
| `components/user` | 1 | `MonitorDetailDialog` |
| `components/user/dashboard` | 3 | `UserDashboardAnnouncements`、`UserDashboardCharts`、`UserDashboardRecentUsage` |
| `components/user/monitor` | 7 | `MonitorAvailabilityRow`、`MonitorCard`、`MonitorCardGrid`、`MonitorHero`、`MonitorMetricPair`、`MonitorTimeline`、`ProviderIcon` |
| `components/user/profile` | 3 | `ProfileAccountBindingsCard`、`ProfileAvatarCard`、 `ProfilePasskeyCard` |
| `views/admin/ops/components` | 1 | `OpsDashboardSkeleton` |
| `views/user` | 4 | `ChannelStatusCompactView`、`ChannelStatusV1View`、`ChannelStatusV2View`、`ChannelStatusView` |

### 清理前已有

| 目录 | 数量 | 文件 |
| --- | ---: | --- |
| `components/admin` | 2 | `ErrorPassthroughRulesModal`、`TLSFingerprintProfilesModal` |
| `components/admin/account` | 1 | `ScheduledTestsPanel` |
| `components/admin/group` | 4 | `CodexManifestAccountsField`、`GroupLevelRatesModal`、`GroupModelForwardingFields`、`ReasoningEffortPolicyFields` |
| `components/admin/subscription` | 1 | `BulkSubscriptionActionDialog` |
| `components/admin/user` | 1 | `LevelRuleMembersDialog` |
| `components/auth` | 5 | `LoginAgreementPrompt`、`DingTalkOAuthSection`、`OidcOAuthSection`、`PendingOAuthCreateAccountForm`、`WechatOAuthSection` |
| `views/auth` | 4 | `DingTalkCallbackView`、`DingTalkEmailCompletionView`、`OidcCallbackView`、`WechatCallbackView` |
| `components/common` | 1 | `SubscriptionProgressMini` |
| `components/layout` | 1 | `AppHeader` |
| `components/modelPlaza` | 5 | `ModelPlazaContent`、`PlazaFilterBar`、`PlazaGroupSection`、`PlazaModelPricingTable`、`PlazaNavBar` |
| `components/payment` | 1 | `SubscriptionPlanCard` |
| `components/user/dashboard` | 1 | `UserDashboardLevel` |
| `views` | 1 | `ModelPlazaView` |
| `views/admin` | 8 | `ChannelMonitorFeatureSettingsView`、`ChannelMonitorView`、`ChannelsView`、`FeatureManagementView`、`SubscriptionsView`、`UsageGuideSettingsView`、`UsageView`、`UserLevelsView` |
| `views/admin/orders` | 2 | `AdminPaymentPlansView`、`PlanEditDialog` |
| `views/public` | 1 | `LegalDocumentView` |
| `views/user` | 3 | `ImageWorkbenchView`、`SubscriptionsView`、`UsageGuideView` |
