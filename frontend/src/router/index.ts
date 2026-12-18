import { inGatewayScope } from './scope'
/**
 * React Router configuration for EasySub2api frontend
 * Defines all application routes with lazy loading and navigation guards
 */

import { createNavigation, type RouteRecordRaw, type RouteLocationNormalized } from '@/router/navigation'
import { useAuthStore } from '@/stores/auth'
import { useAppStore } from '@/stores/app'
import { useAdminSettingsStore } from '@/stores/adminSettings'
import { useAdminComplianceStore } from '@/stores/adminCompliance'
import { useNavigationLoadingState } from '@/composables/useNavigationLoading'
import { useRoutePrefetch } from '@/composables/useRoutePrefetch'
import { getSetupStatus } from '@/api/setup'
import { ensureRouteMessages } from '@/i18n'
import { resolveCompletedSetupRedirectPath } from './setupRedirect'
import { resolveRouteDocumentTitle } from './title'
import { resolveSiteBillingMode } from '@/utils/siteBillingMode'

/**
 * Route definitions with lazy loading
 */
const routes: RouteRecordRaw[] = [
  // ==================== Setup Routes ====================
  {
    path: '/setup',
    name: 'Setup',
    component: () => import('@/views/setup/SetupWizardView'),
    meta: {
      requiresAuth: false,
      title: 'Setup'
    }
  },

  // ==================== Public Routes ====================
  {
    path: '/home',
    name: 'Home',
    component: () => import('@/views/HomeView'),
    meta: {
      requiresAuth: false,
      title: 'Home'
    }
  },
  {
    path: '/login',
    name: 'Login',
    component: () => import('@/views/auth/LoginView'),
    meta: {
      requiresAuth: false,
      title: 'Login',
      titleKey: 'home.login'
    }
  },
  {
    path: '/register',
    name: 'Register',
    component: () => import('@/views/auth/RegisterView'),
    meta: {
      requiresAuth: false,
      title: 'Register',
      titleKey: 'auth.createAccount'
    }
  },
  {
    path: '/email-verify',
    name: 'EmailVerify',
    component: () => import('@/views/auth/EmailVerifyView'),
    meta: {
      requiresAuth: false,
      title: 'Verify Email'
    }
  },
  {
    path: '/auth/callback',
    name: 'OAuthCallback',
    alias: '/auth/oauth/callback',
    component: () => import('@/views/auth/OAuthCallbackView'),
    meta: {
      requiresAuth: false,
      title: 'OAuth Callback',
      titleKey: 'auth.oauthCallbackPageTitle'
    }
  },
  {
    path: '/auth/wechat/callback',
    name: 'WeChatOAuthCallback',
    component: () => import('@/views/auth/WechatCallbackView'),
    meta: {
      requiresAuth: false,
      title: 'WeChat OAuth Callback',
      titleKey: 'auth.wechatCallbackPageTitle'
    }
  },
  {
    path: '/auth/wechat/payment/callback',
    name: 'WeChatPaymentOAuthCallback',
    component: () => import('@/views/auth/WechatPaymentCallbackView'),
    meta: {
      requiresAuth: false,
      title: 'WeChat Payment Callback',
      titleKey: 'auth.wechatPaymentCallbackPageTitle'
    }
  },
  {
    path: '/auth/dingtalk/callback',
    name: 'DingTalkOAuthCallback',
    component: () => import('@/views/auth/DingTalkCallbackView'),
    meta: {
      requiresAuth: false,
      title: 'DingTalk OAuth Callback',
      titleKey: 'auth.dingtalkCallbackPageTitle'
    }
  },
  {
    path: '/auth/dingtalk/email-completion',
    name: 'dingtalk-email-completion',
    component: () => import('@/views/auth/DingTalkEmailCompletionView'),
    meta: {
      requiresAuth: false,
      title: 'DingTalk Email Completion'
    }
  },
  {
    path: '/auth/oidc/callback',
    name: 'OIDCOAuthCallback',
    component: () => import('@/views/auth/OidcCallbackView'),
    meta: {
      requiresAuth: false,
      title: 'OIDC OAuth Callback',
      titleKey: 'auth.oidcCallbackPageTitle'
    }
  },
  {
    path: '/forgot-password',
    name: 'ForgotPassword',
    component: () => import('@/views/auth/ForgotPasswordView'),
    meta: {
      requiresAuth: false,
      title: 'Forgot Password',
      titleKey: 'auth.forgotPasswordTitle'
    }
  },
  {
    path: '/reset-password',
    name: 'ResetPassword',
    component: () => import('@/views/auth/ResetPasswordView'),
    meta: {
      requiresAuth: false,
      title: 'Reset Password'
    }
  },
  {
    path: '/key-usage',
    name: 'KeyUsage',
    component: () => import('@/views/KeyUsageView'),
    meta: {
      requiresAuth: false,
      title: 'Key Usage',
    }
  },
  {
    path: '/legal/:documentId',
    name: 'LegalDocument',
    component: () => import('@/views/public/LegalDocumentView'),
    meta: {
      requiresAuth: false,
      title: 'Legal Document'
    }
  },
  {
    path: '/model-plaza',
    name: 'ModelPlaza',
    component: () => import('@/views/ModelPlazaView'),
    meta: {
      requiresAuth: false,
      title: 'Model Plaza',
      titleKey: 'modelPlaza.title'
    }
  },
  {
    path: '/admin/model-plaza/settings',
    name: 'AdminModelPlazaSettings',
    component: () => import('@/views/admin/ModelPlazaSettingsView'),
    meta: {
      requiresAuth: true,
      requiresAdmin: true,
      title: 'Model Plaza Settings',
      titleKey: 'admin.settings.sections.feature-model-plaza',
    },
  },
  {
    path: '/admin/usage-guide/settings',
    name: 'AdminUsageGuideSettings',
    component: () => import('@/views/admin/UsageGuideSettingsView'),
    meta: {
      requiresAuth: true,
      requiresAdmin: true,
      title: 'Usage Guide Settings',
      titleKey: 'admin.settings.sections.feature-usage-guide',
      descriptionKey: 'admin.settings.sectionDescriptions.feature-usage-guide',
    },
  },

  // ==================== User Routes ====================
  {
    path: '/',
    redirect: '/home'
  },
  {
    path: '/dashboard',
    name: 'Dashboard',
    component: () => import('@/views/user/DashboardView'),
    meta: {
      requiresAuth: true,
      requiresAdmin: false,
      title: 'Dashboard',
      titleKey: 'dashboard.title',
      descriptionKey: 'dashboard.welcomeMessage'
    }
  },
  {
    path: '/usage-guide',
    name: 'UsageGuide',
    component: () => import('@/views/user/UsageGuideView'),
    meta: {
      requiresAuth: true,
      requiresAdmin: false,
      title: 'Usage Guide',
      titleKey: 'usageGuide.title',
      descriptionKey: 'usageGuide.description',
      userFeature: 'usage-guide',
    },
  },
  {
    path: '/keys',
    name: 'Keys',
    component: () => import('@/views/user/KeysView'),
    meta: {
      requiresAuth: true,
      requiresAdmin: false,
      title: 'API Keys',
      titleKey: 'keys.title',
      descriptionKey: 'keys.description'
    }
  },
  {
    path: '/usage',
    name: 'Usage',
    component: () => import('@/views/user/UsageView'),
    meta: {
      requiresAuth: true,
      requiresAdmin: false,
      title: 'Usage Records',
      titleKey: 'usage.title',
      descriptionKey: 'usage.description'
    }
  },
  {
    path: '/image-workbench',
    name: 'ImageWorkbench',
    component: () => import('@/views/user/ImageWorkbenchView'),
    meta: {
      requiresAuth: true,
      requiresAdmin: false,
      title: 'Image Workbench',
      titleKey: 'imageWorkbench.title',
      descriptionKey: 'imageWorkbench.description',
      userFeature: 'image-workbench',
    },
  },
  {
    path: '/redeem',
    name: 'Redeem',
    component: () => import('@/views/user/RedeemView'),
    meta: {
      requiresAuth: true,
      requiresAdmin: false,
      title: 'Redeem Code',
      titleKey: 'redeem.title',
      descriptionKey: 'redeem.description'
    }
  },
  {
    path: '/affiliate',
    name: 'Affiliate',
    component: () => import('@/views/user/AffiliateView'),
    meta: {
      requiresAuth: true,
      requiresAdmin: false,
      title: 'Affiliate',
      titleKey: 'affiliate.title',
      descriptionKey: 'affiliate.description',
      userFeature: 'affiliate'
    }
  },
  {
    path: '/available-channels',
    name: 'UserAvailableChannels',
    component: () => import('@/views/user/AvailableChannelsView'),
    meta: {
      requiresAuth: true,
      requiresAdmin: false,
      title: 'Available Channels',
      titleKey: 'availableChannels.title',
      descriptionKey: 'availableChannels.description',
      userFeature: 'available-channels'
    }
  },
  {
    path: '/settings/mcp',
    name: 'MCP',
    component: () => import('@/views/user/MCPView'),
    meta: {
      requiresAuth: true,
      requiresAdmin: false,
      title: 'MCP Connection',
      titleKey: 'mcp.title',
      descriptionKey: 'mcp.description'
    }
  },
  {
    path: '/oauth/mcp/authorize',
    name: 'MCPOAuthAuthorize',
    component: () => import('@/views/auth/MCPOAuthAuthorizeView'),
    meta: {
      requiresAuth: true,
      requiresAdmin: false,
      title: 'Authorize MCP Application',
      titleKey: 'mcp.consentTitle'
    }
  },
  {
    path: '/profile',
    name: 'Profile',
    component: () => import('@/views/user/ProfileView'),
    meta: {
      requiresAuth: true,
      requiresAdmin: false,
      title: 'Profile',
      titleKey: 'profile.title',
      descriptionKey: 'profile.description'
    }
  },
  {
    path: '/subscriptions',
    name: 'Subscriptions',
    component: () => import('@/views/user/SubscriptionsView'),
    meta: {
      requiresAuth: true,
      requiresAdmin: false,
      title: 'My Subscriptions',
      titleKey: 'userSubscriptions.title',
      descriptionKey: 'userSubscriptions.description',
      requiresSubscription: true
    }
  },
  {
    path: '/purchase',
    name: 'PurchaseSubscription',
    component: () => import('@/views/user/PaymentView'),
    props: { checkoutMode: 'recharge' },
    meta: {
      requiresAuth: true,
      requiresAdmin: false,
      title: 'Purchase Subscription',
      titleKey: 'nav.buySubscription',
      descriptionKey: 'purchase.description',
      requiresPayment: true,
      userFeature: 'payment'
    }
  },
  {
    path: '/orders',
    name: 'OrderList',
    component: () => import('@/views/user/UserOrdersView'),
    meta: {
      requiresAuth: true,
      requiresAdmin: false,
      title: 'My Orders',
      titleKey: 'nav.myOrders',
      requiresPayment: true,
      userFeature: 'payment'
    }
  },
  {
    path: '/tickets',
    name: 'SupportTickets',
    component: () => import('@/views/user/SupportTicketsView'),
    meta: {
      requiresAuth: true,
      requiresAdmin: false,
      title: 'Support Tickets',
      titleKey: 'nav.supportTickets'
    }
  },
  {
    path: '/payment/qrcode',
    name: 'PaymentQRCode',
    component: () => import('@/views/user/PaymentQRCodeView'),
    meta: {
      requiresAuth: true,
      requiresAdmin: false,
      title: 'Payment',
      titleKey: 'payment.qr.scanToPay',
      requiresPayment: true,
      userFeature: 'payment'
    }
  },
  {
    path: '/payment/result',
    name: 'PaymentResult',
    component: () => import('@/views/user/PaymentResultView'),
    meta: {
      requiresAuth: false,
      requiresAdmin: false,
      title: 'Payment Result',
      titleKey: 'payment.result.success',
      requiresPayment: false
    }
  },
  {
    path: '/payment/stripe',
    name: 'StripePayment',
    component: () => import('@/views/user/StripePaymentView'),
    meta: {
      requiresAuth: false,
      requiresAdmin: false,
      title: 'Stripe Payment',
      titleKey: 'payment.stripePay',
      requiresPayment: false
    }
  },
  {
    path: '/payment/airwallex',
    name: 'AirwallexPayment',
    component: () => import('@/views/user/AirwallexPaymentView'),
    meta: {
      requiresAuth: false,
      requiresAdmin: false,
      title: 'Airwallex Payment',
      titleKey: 'payment.airwallexPay',
      requiresPayment: false
    }
  },
  {
    path: '/payment/stripe-popup',
    name: 'StripePopup',
    component: () => import('@/views/user/StripePopupView'),
    meta: {
      requiresAuth: false,
      requiresAdmin: false,
      title: 'Payment',
      requiresPayment: false
    }
  },
  {
    path: '/custom/:id',
    name: 'CustomPage',
    component: () => import('@/views/user/CustomPageView'),
    meta: {
      requiresAuth: true,
      requiresAdmin: false,
      title: 'Custom Page',
      titleKey: 'customPage.title',
    }
  },

  // ==================== Admin Routes ====================
  {
    path: '/admin',
    redirect: '/admin/dashboard'
  },
  {
    path: '/admin/dashboard',
    name: 'AdminDashboard',
    component: () => import('@/views/admin/DashboardView'),
    meta: {
      requiresAuth: true,
      requiresAdmin: true,
      title: 'Admin Dashboard',
      titleKey: 'admin.dashboard.title',
      descriptionKey: 'admin.dashboard.description'
    }
  },
  {
    path: '/admin/ops',
    name: 'AdminOps',
    component: () => import('@/views/admin/ops/OpsDashboard'),
    meta: {
      requiresAuth: true,
      requiresAdmin: true,
      title: 'Ops Monitoring',
      titleKey: 'admin.ops.title',
      descriptionKey: 'admin.ops.description'
    }
  },
  {
    path: '/admin/ops/settings',
    name: 'AdminOpsSettings',
    component: () => import('@/views/admin/OpsFeatureSettingsView'),
    meta: {
      requiresAuth: true,
      requiresAdmin: true,
      title: 'Operations Monitoring Settings',
      titleKey: 'admin.settings.featureManagement.modules.opsMonitoring',
      descriptionKey: 'admin.settings.featureManagement.moduleDescriptions.opsMonitoring',
    },
  },
  {
    path: '/admin/audit-logs',
    name: 'AdminAuditLogs',
    component: () => import('@/views/admin/AuditLogView'),
    meta: {
      requiresAuth: true,
      requiresAdmin: true,
      title: 'Audit Logs',
      titleKey: 'admin.audit.title',
      descriptionKey: 'admin.audit.description'
    }
  },
  {
    path: '/admin/users',
    name: 'AdminUsers',
    component: () => import('@/views/admin/UsersView'),
    meta: {
      requiresAuth: true,
      requiresAdmin: true,
      title: 'User Management',
      titleKey: 'admin.users.title',
      descriptionKey: 'admin.users.description'
    }
  },
  {
    path: '/admin/users/levels',
    name: 'AdminUserLevels',
    component: () => import('@/views/admin/UserLevelsView'),
    meta: {
      requiresAuth: true,
      requiresAdmin: true,
      title: 'User Levels',
      titleKey: 'admin.users.levels.title',
      descriptionKey: 'admin.users.levels.description'
    }
  },
  {
    path: '/admin/users/point-changes',
    name: 'AdminPointChanges',
    component: () => import('@/views/admin/PointChangesView'),
    meta: { requiresAuth: true, requiresAdmin: true, title: 'Point Changes', titleKey: 'admin.users.pointChanges.title' }
  },
  {
    path: '/admin/groups',
    name: 'AdminGroups',
    component: () => import('@/views/admin/GroupsView'),
    meta: {
      requiresAuth: true,
      requiresAdmin: true,
      title: 'Group Management',
      titleKey: 'admin.groups.title',
      descriptionKey: 'admin.groups.description'
    }
  },
  {
    path: '/admin/channels',
    redirect: '/admin/channels/pricing'
  },
  {
    path: '/admin/channels/pricing',
    name: 'AdminChannels',
    component: () => import('@/views/admin/ChannelsView'),
    meta: {
      requiresAuth: true,
      requiresAdmin: true,
      title: 'Channel Management',
      titleKey: 'admin.channels.title',
      descriptionKey: 'admin.channels.description'
    }
  },
  {
    path: '/admin/channels/monitor',
    name: 'AdminChannelMonitor',
    component: () => import('@/views/admin/ChannelMonitorView'),
    meta: {
      requiresAuth: true,
      requiresAdmin: true,
      title: 'Channel Monitor',
      titleKey: 'admin.channelMonitor.title',
      descriptionKey: 'admin.channelMonitor.description'
    }
  },
  {
    path: '/admin/channels/monitor/settings',
    name: 'AdminChannelMonitorSettings',
    component: () => import('@/views/admin/ChannelMonitorFeatureSettingsView'),
    meta: {
      requiresAuth: true,
      requiresAdmin: true,
      title: 'Channel Monitor Settings',
      titleKey: 'admin.settings.sections.feature-channel-monitor',
      descriptionKey: 'admin.settings.sectionDescriptions.feature-channel-monitor',
    },
  },
  {
    path: '/monitor',
    name: 'ChannelStatus',
    component: () => import('@/views/user/ChannelStatusView'),
    meta: {
      requiresAuth: false,
      requiresAdmin: false,
      title: 'Channel Status',
      titleKey: 'nav.channelStatus',
      userFeature: 'channel-monitor'
    }
  },
  {
    path: '/admin/subscriptions',
    name: 'AdminSubscriptions',
    component: () => import('@/views/admin/SubscriptionsView'),
    meta: {
      requiresAuth: true,
      requiresAdmin: true,
      title: 'Subscription Management',
      titleKey: 'admin.subscriptions.title',
      descriptionKey: 'admin.subscriptions.description'
    }
  },
  {
    path: '/admin/accounts',
    name: 'AdminAccounts',
    component: () => import('@/views/admin/AccountsView'),
    meta: {
      requiresAuth: true,
      requiresAdmin: true,
      title: 'Account Management',
      titleKey: 'admin.accounts.title',
      descriptionKey: 'admin.accounts.description'
    }
  },
  {
    path: '/admin/accounts/profit',
    name: 'AdminAccountProfit',
    component: () => import('@/views/admin/AccountProfitView'),
    meta: {
      requiresAuth: true,
      requiresAdmin: true,
      title: 'Account Profit',
      titleKey: 'admin.accounts.profit.pageTitle',
    }
  },
  {
    path: '/admin/accounts/admin-usage',
    redirect: '/admin/usage/admin'
  },
  {
    path: '/admin/accounts/usage',
    redirect: '/admin/usage/users'
  },
  {
    path: '/admin/announcements',
    name: 'AdminAnnouncements',
    component: () => import('@/views/admin/AnnouncementsView'),
    meta: {
      requiresAuth: true,
      requiresAdmin: true,
      title: 'Announcements',
      titleKey: 'admin.announcements.title',
      descriptionKey: 'admin.announcements.description'
    }
  },
  {
    path: '/admin/proxies',
    name: 'AdminProxies',
    component: () => import('@/views/admin/ProxiesView'),
    meta: {
      requiresAuth: true,
      requiresAdmin: true,
      title: 'Proxy Management',
      titleKey: 'admin.proxies.title',
      descriptionKey: 'admin.proxies.description'
    }
  },
  {
    path: '/admin/redeem',
    name: 'AdminRedeem',
    component: () => import('@/views/admin/RedeemView'),
    meta: {
      requiresAuth: true,
      requiresAdmin: true,
      title: 'Redeem Code Management',
      titleKey: 'admin.redeem.title',
      descriptionKey: 'admin.redeem.description'
    }
  },
  {
    path: '/admin/promo-codes',
    name: 'AdminPromoCodes',
    component: () => import('@/views/admin/PromoCodesView'),
    meta: {
      requiresAuth: true,
      requiresAdmin: true,
      title: 'Promo Code Management',
      titleKey: 'admin.promo.title',
      descriptionKey: 'admin.promo.description'
    }
  },
  {
    path: '/admin/settings',
    redirect: '/admin/settings/gateway',
  },
  {
    path: '/admin/settings/features',
    name: 'AdminFeatureManagement',
    component: () => import('@/views/admin/FeatureManagementView'),
    meta: {
      requiresAuth: true,
      requiresAdmin: true,
      title: 'Feature Management',
      titleKey: 'admin.settings.featureManagement.title',
      descriptionKey: 'admin.settings.featureManagement.description',
    },
  },
  {
    path: '/admin/settings/updates',
    name: 'AdminSystemUpdates',
    component: () => import('@/views/admin/SystemUpdatesView'),
    meta: {
      requiresAuth: true,
      requiresAdmin: true,
      title: 'System Updates',
      titleKey: 'admin.settings.systemUpdates.title',
      descriptionKey: 'admin.settings.systemUpdates.description',
    },
  },
  {
    path: '/admin/settings/features/channel-monitor',
    redirect: '/admin/channels/monitor/settings',
  },
  {
    path: '/admin/settings/features/available-channels',
    redirect: '/admin/channels/pricing',
  },
  {
    path: '/admin/settings/features/model-plaza',
    redirect: '/admin/model-plaza/settings',
  },
  {
    path: '/admin/settings/features/usage-guide',
    redirect: '/admin/usage-guide/settings',
  },
  {
    path: '/admin/settings/features/payment',
    redirect: '/admin/orders/settings',
  },
  {
    path: '/admin/settings/features/risk-control',
    redirect: '/admin/risk-control',
  },
  {
    path: '/admin/settings/features/affiliate',
    redirect: '/admin/affiliates/settings',
  },
  {
    path: '/admin/settings/features/ops-monitoring',
    redirect: '/admin/ops/settings',
  },
  {
    path: '/admin/settings/platform',
    name: 'AdminSettingsPlatform',
    component: () => import('@/views/admin/SettingsView'),
    meta: {
      requiresAuth: true,
      requiresAdmin: true,
      title: 'Platform Settings',
      titleKey: 'admin.settings.title',
      descriptionKey: 'admin.settings.description',
      settingsTabs: ['general'],
      settingsSection: 'platform',
    },
  },
  {
    path: '/admin/settings/compliance',
    name: 'AdminSettingsCompliance',
    component: () => import('@/views/admin/SettingsView'),
    meta: {
      requiresAuth: true,
      requiresAdmin: true,
      title: 'Login & Compliance Settings',
      titleKey: 'admin.settings.title',
      descriptionKey: 'admin.settings.description',
      settingsTabs: ['agreement'],
      settingsSection: 'compliance',
    },
  },
  {
    path: '/admin/settings/access',
    name: 'AdminSettingsAccess',
    component: () => import('@/views/admin/SettingsView'),
    meta: {
      requiresAuth: true,
      requiresAdmin: true,
      title: 'Access & User Settings',
      titleKey: 'admin.settings.title',
      descriptionKey: 'admin.settings.description',
      settingsTabs: ['security', 'users'],
      settingsSection: 'access',
    },
  },
  {
    path: '/admin/settings/gateway',
    name: 'AdminSettingsGateway',
    component: () => import('@/views/admin/SettingsView'),
    meta: {
      requiresAuth: true,
      requiresAdmin: true,
      title: 'Gateway & Scheduling Settings',
      titleKey: 'admin.settings.title',
      descriptionKey: 'admin.settings.description',
      settingsTabs: ['gateway'],
      settingsSection: 'gateway',
    },
  },
  {
    path: '/admin/settings/payment',
    redirect: '/admin/orders/settings',
  },
  {
    path: '/admin/settings/operations',
    name: 'AdminSettingsOperations',
    component: () => import('@/views/admin/SettingsView'),
    meta: {
      requiresAuth: true,
      requiresAdmin: true,
      title: 'Email & Operations Settings',
      titleKey: 'admin.settings.title',
      descriptionKey: 'admin.settings.description',
      settingsTabs: ['email', 'backup'],
      settingsSection: 'operations',
    },
  },
  {
    path: '/admin/risk-control',
    name: 'AdminRiskControl',
    component: () => import('@/views/admin/RiskControlView'),
    meta: {
      requiresAuth: true,
      requiresAdmin: true,
      title: 'Risk Control',
      titleKey: 'admin.riskControl.title',
      descriptionKey: 'admin.riskControl.description'
    }
  },
  {
    path: '/admin/prompt-audit',
    name: 'AdminPromptAudit',
    component: () => import('@/features/prompt-audit/PromptAuditView'),
    meta: {
      requiresAuth: true,
      requiresAdmin: true,
      title: 'Prompt Audit',
      titleKey: 'admin.promptAudit.title',
      descriptionKey: 'admin.promptAudit.description',
      requiresRiskControl: true
    }
  },
  {
    path: '/admin/usage',
    name: 'AdminUsageCombined',
    component: () => import('@/views/admin/UsageView'),
    meta: {
      requiresAuth: true,
      requiresAdmin: true,
      title: 'Usage Records',
      titleKey: 'nav.usage',
      descriptionKey: 'admin.usage.description'
    }
  },
  {
    path: '/admin/usage/users',
    name: 'AdminUserUsage',
    component: () => import('@/views/admin/UsageView'),
    meta: {
      requiresAuth: true,
      requiresAdmin: true,
      title: 'User Usage Records',
      titleKey: 'nav.userUsage',
      descriptionKey: 'admin.usage.description'
    }
  },
  {
    path: '/admin/usage/admin',
    name: 'AdminUsage',
    component: () => import('@/views/admin/UsageView'),
    meta: {
      requiresAuth: true,
      requiresAdmin: true,
      title: 'Administrator Usage',
      titleKey: 'nav.adminUsage'
    }
  },
  {
    path: '/admin/affiliates',
    redirect: '/admin/affiliates/invites'
  },
  {
    path: '/admin/affiliates/invites',
    name: 'AdminAffiliateInvites',
    component: () => import('@/views/admin/affiliates/AdminAffiliateInvitesView'),
    meta: {
      requiresAuth: true,
      requiresAdmin: true,
      title: 'Affiliate Invite Records',
      titleKey: 'nav.affiliateInviteRecords',
      descriptionKey: 'admin.affiliates.invitesDescription'
    }
  },
  {
    path: '/admin/affiliates/rebates',
    name: 'AdminAffiliateRebates',
    component: () => import('@/views/admin/affiliates/AdminAffiliateRebatesView'),
    meta: {
      requiresAuth: true,
      requiresAdmin: true,
      title: 'Affiliate Rebate Records',
      titleKey: 'nav.affiliateRebateRecords',
      descriptionKey: 'admin.affiliates.rebatesDescription'
    }
  },
  {
    path: '/admin/affiliates/transfers',
    name: 'AdminAffiliateTransfers',
    component: () => import('@/views/admin/affiliates/AdminAffiliateTransfersView'),
    meta: {
      requiresAuth: true,
      requiresAdmin: true,
      title: 'Affiliate Transfer Records',
      titleKey: 'nav.affiliateTransferRecords',
      descriptionKey: 'admin.affiliates.transfersDescription'
    }
  },
  {
    path: '/admin/affiliates/settings',
    name: 'AdminAffiliateSettings',
    component: () => import('@/views/admin/SettingsView'),
    meta: {
      requiresAuth: true,
      requiresAdmin: true,
      title: 'Affiliate Settings',
      titleKey: 'admin.settings.sections.feature-affiliate',
      descriptionKey: 'admin.settings.sectionDescriptions.feature-affiliate',
      settingsTabs: ['features'],
      settingsSection: 'feature-affiliate',
    },
  },


  // ==================== Payment Admin Routes ====================
  {
    path: '/admin/orders/dashboard',
    name: 'AdminPaymentDashboard',
    component: () => import('@/views/admin/orders/AdminPaymentDashboardView'),
    meta: {
      requiresAuth: true,
      requiresAdmin: true,
      title: 'Payment Dashboard',
      titleKey: 'nav.paymentDashboard',
      requiresPayment: true
    }
  },
  {
    path: '/admin/orders',
    name: 'AdminOrders',
    component: () => import('@/views/admin/orders/AdminOrdersView'),
    meta: {
      requiresAuth: true,
      requiresAdmin: true,
      title: 'Order Management',
      titleKey: 'nav.orderManagement',
      requiresPayment: true
    }
  },
  {
    path: '/admin/tickets',
    name: 'AdminSupportTickets',
    component: () => import('@/views/admin/SupportTicketsView'),
    meta: {
      requiresAuth: true,
      requiresAdmin: true,
      title: 'Ticket Management',
      titleKey: 'nav.ticketManagement'
    }
  },
  {
    path: '/admin/orders/plans',
    name: 'AdminPaymentPlans',
    component: () => import('@/views/admin/orders/AdminPaymentPlansView'),
    meta: {
      requiresAuth: true,
      requiresAdmin: true,
      title: 'Subscription Plans',
      titleKey: 'nav.paymentPlans',
      requiresPayment: true
    }
  },
  {
    path: '/admin/orders/settings',
    name: 'AdminPaymentSettings',
    component: () => import('@/views/admin/SettingsView'),
    meta: {
      requiresAuth: true,
      requiresAdmin: true,
      title: 'Payment Settings',
      titleKey: 'admin.settings.title',
      descriptionKey: 'admin.settings.description',
      settingsTabs: ['payment'],
      settingsSection: 'payment',
    },
  },

  // ==================== 404 Not Found ====================
  {
    path: '/feature-unavailable',
    name: 'FeatureUnavailable',
    component: () => import('@/views/FeatureUnavailableView'),
    meta: {
      requiresAuth: false,
      title: 'Feature Unavailable',
      titleKey: 'featureUnavailable.title',
    },
  },
  {
    path: '/:pathMatch(.*)*',
    name: 'NotFound',
    component: () => import('@/views/NotFoundView'),
    meta: {
      title: '404 Not Found'
    }
  }
]

/**
 * Create router instance
 */
const router = createNavigation(routes.filter(({path}) => inGatewayScope(path)))

/**
 * Navigation guard: Authentication check
 */
let authInitialized = false

// 初始化导航加载状态和预加载
const navigationLoading = useNavigationLoadingState()
const navigationIDs = new WeakMap<RouteLocationNormalized, number>()
// 延迟初始化预加载，传入 router 实例
let routePrefetch: ReturnType<typeof useRoutePrefetch> | null = null
const BACKEND_MODE_ALLOWED_PATHS = ['/login', '/key-usage', '/setup', '/monitor', '/payment/result', '/payment/airwallex', '/legal']
const BACKEND_MODE_CALLBACK_PATHS = [
  '/auth/callback',
  '/auth/dingtalk/callback',
  '/auth/dingtalk/email-completion',
  '/auth/oidc/callback',
  '/auth/wechat/callback',
  '/auth/wechat/payment/callback',
]
const BACKEND_MODE_PENDING_AUTH_PATHS = ['/register', '/email-verify']

type UserFeature = NonNullable<import('@/router/navigation').RouteMeta['userFeature']>

function publicUserFeatureEnabled(settings: ReturnType<typeof useAppStore>['cachedPublicSettings'], feature: UserFeature): boolean | undefined {
  if (!settings) return undefined
  const values: Record<UserFeature, boolean | undefined> = {
    'channel-monitor': settings.channel_monitor_enabled,
    'available-channels': settings.available_channels_enabled,
    'model-plaza': settings.model_plaza_enabled,
    'usage-guide': settings.usage_guide_enabled,
    'image-workbench': settings.image_workbench_enabled,
    payment: settings.payment_enabled,
    affiliate: settings.affiliate_enabled,
  }
  return values[feature]
}

function isBackendModePublicRouteAllowed(path: string, hasPendingAuthSession: boolean): boolean {
  if (BACKEND_MODE_ALLOWED_PATHS.some((allowedPath) => path === allowedPath || path.startsWith(allowedPath))) {
    return true
  }

  if (BACKEND_MODE_CALLBACK_PATHS.some((callbackPath) => path === callbackPath)) {
    return true
  }

  if (hasPendingAuthSession && BACKEND_MODE_PENDING_AUTH_PATHS.some((allowedPath) => path === allowedPath)) {
    return true
  }

  return false
}

router.beforeEach(async (to, _from, next) => {
  // 开始导航加载状态
  navigationIDs.set(to, navigationLoading.startNavigation())

  await ensureRouteMessages(to.path)

  const authStore = useAuthStore()

  // Restore auth state from localStorage on first navigation (page refresh)
  if (!authInitialized) {
    authStore.checkAuth()
    authInitialized = true
  }

  // Set page title
  const appStore = useAppStore()
  const adminSettingsStore = useAdminSettingsStore()
  const customMenuItems = [
    ...(appStore.cachedPublicSettings?.custom_menu_items ?? []),
    ...(authStore.isAdmin ? adminSettingsStore.customMenuItems : []),
  ]
  document.title = resolveRouteDocumentTitle(to, appStore.siteName, customMenuItems)

  // Check if route requires authentication
  const requiresAuth = to.meta.requiresAuth !== false // Default to true
  const requiresAdmin = to.meta.requiresAdmin === true

  if (to.path === '/setup') {
    try {
      const status = await getSetupStatus()
      if (!status.needs_setup) {
        next(resolveCompletedSetupRedirectPath(authStore.isAuthenticated, authStore.isAdmin))
        return
      }
    } catch {
      // If setup status cannot be determined, keep the setup page reachable.
    }
  }

  // If route doesn't require auth, allow access
  if (!requiresAuth) {
    // If already authenticated and trying to access login/register, redirect to appropriate dashboard
    if (authStore.isAuthenticated && (to.path === '/login' || to.path === '/register')) {
      // In backend mode, non-admin users should NOT be redirected away from login
      // (they are blocked from all protected routes, so redirecting would cause a loop)
      if (appStore.backendModeEnabled && !authStore.isAdmin) {
        next()
        return
      }
      // Admin users go to admin dashboard, regular users go to user dashboard
      next(authStore.isAdmin ? '/admin/dashboard' : '/dashboard')
      return
    }
    // Model Plaza:公开路由但受「启用开关 + 可选强制登录」双重控制(后端同口径 fail-closed)
    if (to.path === '/model-plaza') {
      if (!appStore.publicSettingsLoaded) {
        try {
          await appStore.fetchPublicSettings()
        } catch (error) {
          console.warn('Failed to load public settings in route guard', error)
        }
      }
      const plazaSettings = appStore.cachedPublicSettings
      // 仅在设置成功加载且明确为 false 时拦截(瞬时加载失败视为未知,由后端 404 兜底)
      if (appStore.publicSettingsLoaded && plazaSettings?.model_plaza_enabled === false) {
        if (authStore.isAuthenticated && authStore.isAdmin) {
          await adminSettingsStore.fetch()
          if (!adminSettingsStore.modelPlazaEnabled) {
            next({ path: '/feature-unavailable', query: { feature: 'model-plaza' } })
            return
          }
        } else {
          next({ path: '/feature-unavailable', query: { feature: 'model-plaza' } })
          return
        }
      }
      if (plazaSettings?.model_plaza_require_auth === true && !authStore.isAuthenticated) {
        next({ path: '/login', query: { redirect: to.fullPath } })
        return
      }
      // Backend mode:登录的非管理员也不可见(匿名由下方公共拦截处理,广场不在白名单)
      if (appStore.backendModeEnabled && authStore.isAuthenticated && !authStore.isAdmin) {
        next('/login')
        return
      }
    }
    // Public feature pages still follow the published user-visibility switch.
    // This keeps /monitor reachable without JWT while avoiding a public bypass
    // when an administrator has withdrawn the feature from users.
    if (to.meta.userFeature) {
      if (!appStore.publicSettingsLoaded) {
        try {
          await appStore.fetchPublicSettings()
        } catch (error) {
          console.warn('Failed to load public settings in route guard', error)
        }
      }
      const feature = to.meta.userFeature
      if (appStore.publicSettingsLoaded && publicUserFeatureEnabled(appStore.cachedPublicSettings, feature) === false) {
        next({ path: '/feature-unavailable', query: { feature } })
        return
      }
    }
    // Backend mode: block public pages for unauthenticated users (except login, key-usage, setup)
    if (appStore.backendModeEnabled && !authStore.isAuthenticated) {
      const isAllowed = isBackendModePublicRouteAllowed(to.path, authStore.hasPendingAuthSession)
      if (!isAllowed) {
        next('/login')
        return
      }
    }
    next()
    return
  }

  // Route requires authentication
  if (!authStore.isAuthenticated) {
    // Not authenticated, redirect to login
    next({
      path: '/login',
      query: { redirect: to.fullPath } // Save intended destination
    })
    return
  }

  // Check admin requirement
  if (requiresAdmin && !authStore.isAdmin) {
    // User is authenticated but not admin, redirect to user dashboard
    next('/dashboard')
    return
  }

  if (requiresAdmin && authStore.isAdmin) {
    const adminComplianceStore = useAdminComplianceStore()
    if (!adminComplianceStore.initialized) {
      try {
        await adminComplianceStore.fetchStatus()
      } catch (error) {
        const err = error as { status?: number; code?: string; metadata?: Record<string, string> }
        if (err.status === 423 && err.code === 'ADMIN_COMPLIANCE_ACK_REQUIRED') {
          adminComplianceStore.requireAcknowledgement(err.metadata)
        }
      }
    }
  }


  // 公共设置可能尚未加载（App 的 onMounted 异步拉取晚于首次导航，且纯静态部署
  // 无 __APP_CONFIG__ 注入）。此时 cachedPublicSettings 为空会把 payment/risk_control
  // 误判为“未启用”而错误拦截，故这里先确保设置加载完成。
  if ((to.meta.userFeature || (!authStore.isAdmin && to.meta.requiresPayment) || to.meta.requiresRiskControl || to.meta.requiresSubscription) && !appStore.publicSettingsLoaded) {
    try {
      await appStore.fetchPublicSettings()
    } catch (error) {
      console.warn('Failed to load public settings in route guard', error)
    }
  }

  if (to.meta.userFeature && !authStore.isAdmin) {
    const feature = to.meta.userFeature
    if (appStore.publicSettingsLoaded && publicUserFeatureEnabled(appStore.cachedPublicSettings, feature) === false) {
      next({ path: '/feature-unavailable', query: { feature } })
      return
    }
  }

  // Only an explicit value from successfully loaded settings can disable a route.
  // A transient settings failure is unknown state, not a confirmed feature toggle.
  if (
    to.meta.requiresPayment && !authStore.isAdmin &&
    appStore.publicSettingsLoaded &&
    appStore.cachedPublicSettings?.payment_enabled === false
  ) {
    next({ path: '/feature-unavailable', query: { feature: 'payment' } })
    return
  }

  if (to.meta.requiresPayment && authStore.isAdmin) {
    await adminSettingsStore.fetch()
    if (!adminSettingsStore.paymentEnabled) {
      next('/admin/dashboard')
      return
    }
  }

  if (
    to.meta.requiresRiskControl &&
    appStore.publicSettingsLoaded &&
    appStore.cachedPublicSettings?.risk_control_enabled === false
  ) {
    next(authStore.isAdmin ? '/admin/dashboard' : '/dashboard')
    return
  }

  // 仅充值站点不开放用户订阅管理页。统一字段优先，旧布尔字段继续兼容。
  if (
    to.meta.requiresSubscription &&
    appStore.publicSettingsLoaded &&
    resolveSiteBillingMode(appStore.cachedPublicSettings) === 'recharge_only'
  ) {
    next(authStore.isAdmin ? '/admin/dashboard' : '/dashboard')
    return
  }

  // 简易模式下限制访问某些页面
  if (authStore.isSimpleMode) {
    const restrictedPaths = [
      '/admin/groups',
      '/admin/subscriptions',
      '/admin/redeem',
      '/subscriptions',
      '/redeem'
    ]

    if (restrictedPaths.some((path) => to.path.startsWith(path))) {
      // 简易模式下访问受限页面,重定向到仪表板
      next(authStore.isAdmin ? '/admin/dashboard' : '/dashboard')
      return
    }
  }

  // Backend mode: admin gets full access, non-admin blocked
  if (appStore.backendModeEnabled) {
    if (authStore.isAuthenticated && authStore.isAdmin) {
      next()
      return
    }
    const isAllowed = isBackendModePublicRouteAllowed(to.path, authStore.hasPendingAuthSession)
    if (!isAllowed) {
      next('/login')
      return
    }
  }

  // All checks passed, allow navigation
  next()
})

/**
 * Navigation guard: End loading and trigger prefetch
 */
router.afterEach((to, _from, failure) => {
  // 结束导航加载状态
  const navigationID = navigationIDs.get(to)
  if (navigationID !== undefined) navigationLoading.endNavigation(navigationID)
  if (failure) return

  // 懒初始化预加载（首次导航时创建，传入 router 实例）
  if (!routePrefetch) {
    routePrefetch = useRoutePrefetch(router)
  }
  // 触发路由预加载（在浏览器空闲时执行）
  routePrefetch.triggerPrefetch(to)
})

/**
 * Navigation guard: Error handling
 * Handles dynamic import failures caused by deployment updates
 */
router.onError((error, to) => {
  const navigationID = navigationIDs.get(to)
  if (navigationID !== undefined) navigationLoading.endNavigation(navigationID)
  console.error('Router error:', error)

  // Check if this is a dynamic import failure (chunk loading error)
  const isChunkLoadError =
    error.message?.includes('Failed to fetch dynamically imported module') ||
    error.message?.includes('Loading chunk') ||
    error.message?.includes('Loading CSS chunk') ||
    error.name === 'ChunkLoadError'

  if (isChunkLoadError) {
    // Avoid infinite reload loop by checking sessionStorage
    const reloadKey = 'chunk_reload_attempted'
    const lastReload = sessionStorage.getItem(reloadKey)
    const now = Date.now()

    // Allow reload if never attempted or more than 10 seconds ago
    if (!lastReload || now - parseInt(lastReload) > 10000) {
      sessionStorage.setItem(reloadKey, now.toString())
      console.warn('Chunk load error detected, reloading page to fetch latest version...')
      window.location.reload()
    } else {
      console.error('Chunk load error persists after reload. Please clear browser cache.')
    }
  }
})

export default router
