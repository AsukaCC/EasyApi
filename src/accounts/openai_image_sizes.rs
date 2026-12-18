use serde_json::Value;

pub(super) const KEY: &str = "openai_image_size_tiers";

const SIZES: [(&str, &str); 3] = [
    ("1K", "1024x1024"),
    ("2K", "1536x1024"),
    ("4K", "3840x2160"),
];

pub(super) fn selected(value: &Value) -> impl Iterator<Item = (&'static str, &'static str)> + '_ {
    SIZES.into_iter().filter(move |(tier, _)| {
        value.as_array().is_some_and(|list| {
            list.iter()
                .filter_map(Value::as_str)
                .any(|s| s.trim().eq_ignore_ascii_case(tier))
        })
    })
}

pub(super) fn test_size(value: &Value) -> Option<&'static str> {
    let mut tiers = selected(value);
    let (_, size) = tiers.next()?;
    (tiers.count() < SIZES.len() - 1).then_some(size)
}

pub(super) fn rank(value: Option<&Value>, size: &str) -> Option<u8> {
    use crate::image_request::output::Tier;
    let tiers: Vec<_> = selected(value.unwrap_or(&Value::Null))
        .filter_map(|(t, _)| Tier::classify(t))
        .collect();
    if tiers.is_empty() || tiers.len() == SIZES.len() {
        return Some(0);
    }
    if let Some(required) = Tier::classify(size) {
        return tiers.contains(&required).then_some(0);
    }
    Some(match tiers.last()? {
        Tier::Four => 1,
        Tier::Two => 2,
        Tier::One => 3,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn old_account_packages_use_the_lowest_restricted_tier() {
        for (raw, size) in [
            (json!(null), None),
            (json!([]), None),
            (json!("4K"), None),
            (json!(["4K", "1K", "2K"]), None),
            (json!(["other", 4]), None),
            (json!([" 2k", "1k", "2K"]), Some("1024x1024")),
            (json!(["4K", "2K"]), Some("1536x1024")),
            (json!(["4k"]), Some("3840x2160")),
        ] {
            assert_eq!(test_size(&raw), size);
        }
    }
}
