use crate::accounts::canonical_quota_tier;
use serde::Deserialize;
use std::collections::BTreeMap;

// Index 0 is the shared pool, 1 is Pro and 2 is Flash.
pub(super) struct Limits {
    pub daily: [i64; 3],
    pub minute: [i64; 3],
}

#[derive(Default, Deserialize)]
struct Model {
    rpd: Option<i64>,
    rpm: Option<i64>,
}

#[derive(Default, Deserialize)]
struct Rule {
    shared_rpd: Option<i64>,
    rpm: Option<i64>,
    gemini_pro: Option<Model>,
    gemini_flash: Option<Model>,
    #[serde(rename = "desc")]
    _desc: Option<String>,
}

#[derive(Deserialize)]
struct Rules {
    quota_rules: BTreeMap<String, Rule>,
}

#[derive(Deserialize)]
struct Legacy {
    pro_rpd: Option<i64>,
    flash_rpd: Option<i64>,
    #[serde(rename = "cooldown_minutes")]
    _cooldown: Option<i64>,
}

#[derive(Deserialize)]
struct LegacyRules {
    tiers: BTreeMap<String, Legacy>,
}

impl Limits {
    pub(super) fn for_tier(tier: &str) -> Self {
        let (daily, minute) = match tier {
            "aistudio_paid" => ([0, -1, -1], [0, 1000, 2000]),
            "google_one_free" => ([1000, 0, 0], [60, 0, 0]),
            "google_ai_pro" | "gcp_standard" => ([1500, 0, 0], [120, 0, 0]),
            "google_ai_ultra" | "gcp_enterprise" => ([2000, 0, 0], [120, 0, 0]),
            _ => ([0, 50, 1500], [0, 2, 15]),
        };
        Self { daily, minute }
    }

    pub(super) fn apply(&mut self, tier: &str, raw: &str) {
        if let Ok(rules) = serde_json::from_str::<Rules>(raw)
            && !rules.quota_rules.is_empty()
        {
            for (name, r) in rules.quota_rules {
                if canonical_quota_tier(&name) != Some(tier) {
                    continue;
                }
                let pro = r.gemini_pro.unwrap_or_default();
                let flash = r.gemini_flash.unwrap_or_default();
                for (i, (rpd, rpm)) in [
                    (r.shared_rpd, r.rpm),
                    (pro.rpd, pro.rpm),
                    (flash.rpd, flash.rpm),
                ]
                .into_iter()
                .enumerate()
                {
                    if let Some(n) = rpd {
                        self.daily[i] = if n < -1 { 0 } else { n };
                    }
                    if let Some(n) = rpm {
                        self.minute[i] = n.max(0);
                    }
                }
            }
            return;
        }
        if let Ok(rules) = serde_json::from_str::<LegacyRules>(raw) {
            for (name, r) in rules.tiers {
                if canonical_quota_tier(&name) != Some(tier) {
                    continue;
                }
                if let Some(n) = r.pro_rpd {
                    let i = usize::from(self.daily[0] <= 0);
                    self.daily[i] = if n < -1 { 0 } else { n };
                }
                if let Some(n) = r.flash_rpd
                    && self.daily[0] <= 0
                {
                    self.daily[2] = if n < -1 { 0 } else { n };
                }
            }
        }
    }
}
