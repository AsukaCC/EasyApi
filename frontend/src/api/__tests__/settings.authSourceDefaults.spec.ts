import { describe, expect, it } from "vitest";

import {
  AUTH_SOURCE_DEFAULT_FIELDS,
  appendAuthSourceDefaultsToUpdateRequest,
  buildAuthSourceDefaultsState,
  normalizePlatformQuotasMap,
  sanitizePlatformQuotasMap,
  type UpdateSettingsRequest,
  type DefaultPlatformQuotasMap,
} from "@/api/admin/settings";

/** 全 null 的平台 map，用于断言归一化默认值 */
const allNullQuotas: DefaultPlatformQuotasMap = {
  openai:    { daily: null, weekly: null, monthly: null },

}

describe("admin settings auth source defaults helpers", () => {
  it("builds auth source defaults state from flat settings fields", () => {
    const previous = {
      auth_source_default_email_balance: 9.5,
      auth_source_default_email_concurrency: 3,
      auth_source_default_email_subscriptions: [
        { group_id: 1, validity_days: 30 },
      ],
      auth_source_default_email_grant_on_signup: false,
      auth_source_default_email_grant_on_first_bind: true,
    };
    const state = buildAuthSourceDefaultsState(previous);
    expect(state.email).not.toHaveProperty("subscriptions");
    expect(state.email).toEqual({
      balance: 9.5,
      concurrency: 3,
      grant_on_signup: false,
      grant_on_first_bind: true,
      bonus_validity_days: 0,
      platform_quotas: allNullQuotas,
    });
    expect(state.google).toEqual({
      balance: 0,
      concurrency: 5,
      grant_on_signup: false,
      grant_on_first_bind: false,
      bonus_validity_days: 0,
      platform_quotas: allNullQuotas,
    });
    expect(state.github).toEqual({
      balance: 0,
      concurrency: 5,
      grant_on_signup: false,
      grant_on_first_bind: false,
      bonus_validity_days: 0,
      platform_quotas: allNullQuotas,
    });
  });

  it("defaults grant-on-signup to disabled when settings are missing", () => {
    const state = buildAuthSourceDefaultsState({});

    expect(state.email.grant_on_signup).toBe(false);
    expect(state.google.grant_on_signup).toBe(false);
    expect(state.github.grant_on_signup).toBe(false);
  });

  it("reads nested platform_quotas from settings into auth source state", () => {
    const state = buildAuthSourceDefaultsState({
      auth_source_default_email_platform_quotas: {
        anthropic: { daily: 10, weekly: 50, monthly: 200 },
        openai:    { daily: null, weekly: null, monthly: null },
      } as DefaultPlatformQuotasMap,
    });

    expect(state.email.platform_quotas).toEqual(allNullQuotas);
  });

  it("appends auth source defaults back onto update payload", () => {
    const payload: UpdateSettingsRequest = {
      site_name: "EasyApi",
    };

    const state = buildAuthSourceDefaultsState({});
    state.email = { ...state.email, balance: 1.25, concurrency: 2, grant_on_signup: true, bonus_validity_days: 7 };
    state.google = { ...state.google, balance: 4, concurrency: 9, grant_on_signup: true, grant_on_first_bind: true };
    state.github.balance = 2;
    appendAuthSourceDefaultsToUpdateRequest(payload, state);
    const submitted = Object.keys(payload).filter(key => key.startsWith("auth_source_default_"));
    expect(submitted.sort()).toEqual([...AUTH_SOURCE_DEFAULT_FIELDS].sort());
    expect(submitted.some(key => key.endsWith("_subscriptions"))).toBe(false);

    expect(payload).toMatchObject({
      site_name: "EasyApi",
      auth_source_default_email_balance: 1.25,
      auth_source_default_email_bonus_validity_days: 7,
      auth_source_default_email_concurrency: 2,
      auth_source_default_email_grant_on_signup: true,
      auth_source_default_email_grant_on_first_bind: false,
      auth_source_default_google_balance: 4,
      auth_source_default_google_concurrency: 9,
      auth_source_default_google_grant_on_signup: true,
      auth_source_default_google_grant_on_first_bind: true,
      auth_source_default_github_balance: 2,
      auth_source_default_github_concurrency: 5,
      auth_source_default_github_grant_on_signup: false,
      auth_source_default_github_grant_on_first_bind: false,
      // 嵌套 platform_quotas 字段
      auth_source_default_email_platform_quotas: allNullQuotas,
      auth_source_default_google_platform_quotas: allNullQuotas,
      auth_source_default_github_platform_quotas: allNullQuotas,
    });
  });

  it("appends sanitized nested platform_quotas with non-null values in update payload", () => {
    const payload: UpdateSettingsRequest = {};
    const state = buildAuthSourceDefaultsState({});
    const legacyQuotas = {
      anthropic: { daily: 10, weekly: 50, monthly: 200 },
      openai: { daily: 0, weekly: null, monthly: null },
    };
    state.email.platform_quotas = legacyQuotas;
    appendAuthSourceDefaultsToUpdateRequest(payload, state);

    const emailQuotas = (payload as Record<string, unknown>)["auth_source_default_email_platform_quotas"] as DefaultPlatformQuotasMap;
    expect(emailQuotas).toEqual({ openai: { daily: 0, weekly: null, monthly: null } });
  });
});

describe("normalizePlatformQuotasMap", () => {
  it("填充缺失的平台为全 null 三档", () => {
    const result = normalizePlatformQuotasMap({ anthropic: { daily: 5, weekly: null, monthly: null } });
    expect(result).toEqual(allNullQuotas);
  });

  it("无参数时返回全部平台的空限额", () => {
    const result = normalizePlatformQuotasMap();
    expect(Object.keys(result)).toHaveLength(1);
    for (const v of Object.values(result)) {
      expect(v).toEqual({ daily: null, weekly: null, monthly: null });
    }
  });

  it("非 number 类型的值归一化为 null", () => {
    const result = normalizePlatformQuotasMap({
      openai: { daily: "50" as unknown as number, weekly: undefined as unknown as number, monthly: null },
    });
    expect(result.openai).toEqual({ daily: null, weekly: null, monthly: null });
  });
});

describe("sanitizePlatformQuotasMap", () => {
  it("保留合法的正数和零值", () => {
    const result = sanitizePlatformQuotasMap({
      openai: { daily: 10.5, weekly: 0, monthly: null },
    });
    expect(result.openai?.daily).toBe(10.5);
    expect(result.openai?.weekly).toBe(0);
    expect(result.openai?.monthly).toBe(null);
  });

  it("空字符串（v-model.number 空输入）清洗为 null", () => {
    const result = sanitizePlatformQuotasMap({
      openai: { daily: "" as unknown as number, weekly: null, monthly: null },
    });
    expect(result.openai?.daily).toBe(null);
  });

  it("负数清洗为 null", () => {
    const result = sanitizePlatformQuotasMap({
      openai: { daily: -1, weekly: null, monthly: null },
    });
    expect(result.openai?.daily).toBe(null);
  });

  it("NaN/Infinity 清洗为 null", () => {
    const result = sanitizePlatformQuotasMap({
      openai: { daily: NaN, weekly: Infinity, monthly: null },
    });
    expect(result.openai?.daily).toBe(null);
    expect(result.openai?.weekly).toBe(null);
  });

  it("缺失平台填充为全 null", () => {
    const result = sanitizePlatformQuotasMap({});
    expect(Object.keys(result)).toHaveLength(1);
    for (const v of Object.values(result)) {
      expect(v).toEqual({ daily: null, weekly: null, monthly: null });
    }
  });
});
