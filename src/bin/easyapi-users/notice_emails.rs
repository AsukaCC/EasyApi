//! Decode the two stored formats used by the pinned ParseNotifyEmails reader.
use serde::{
    Deserialize, Deserializer, Serialize,
    de::{IgnoredAny, MapAccess, Visitor},
};
#[derive(Default, PartialEq, Serialize)]
pub(super) struct Recipient {
    email: String,
    disabled: bool,
    verified: bool,
}

impl<'de> Deserialize<'de> for Recipient {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Object;
        impl<'de> Visitor<'de> for Object {
            type Value = Recipient;
            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("a notification email object")
            }
            fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<Recipient, M::Error> {
                let mut entry = Recipient::default();
                // Go reads repeated fields in source order, ignores case and skips null scalars.
                while let Some(key) = map.next_key::<String>()? {
                    match key.to_ascii_lowercase().as_str() {
                        "email" => {
                            if let Some(value) = map.next_value()? {
                                entry.email = value
                            }
                        }
                        "disabled" => {
                            if let Some(value) = map.next_value()? {
                                entry.disabled = value
                            }
                        }
                        "verified" => {
                            if let Some(value) = map.next_value()? {
                                entry.verified = value
                            }
                        }
                        _ => {
                            map.next_value::<IgnoredAny>()?;
                        }
                    }
                }
                Ok(entry)
            }
        }
        deserializer.deserialize_map(Object)
    }
}

pub(super) fn recipients(raw: &str) -> Option<Vec<Recipient>> {
    if raw.trim().is_empty() {
        return Some(Vec::new());
    }
    if let Ok(rows) = serde_json::from_str::<Option<Vec<Option<Recipient>>>>(raw) {
        return Some(
            rows.unwrap_or_default()
                .into_iter()
                .map(Option::unwrap_or_default)
                .collect(),
        );
    }
    let strings = serde_json::from_str::<Vec<Option<String>>>(raw).ok()?;
    Some(
        strings
            .into_iter()
            .flatten()
            .filter_map(|s| {
                let email = s.trim();
                (!email.is_empty()).then(|| Recipient {
                    email: email.to_owned(),
                    ..Default::default()
                })
            })
            .collect(),
    )
}

// The three-address limit applies when adding a new address. Preserve existing
// recipients, their order and explicit flags when importing a user profile.
pub(super) fn user_recipients(raw: &str) -> Option<Vec<Recipient>> {
    recipients(raw).filter(|entries| {
        entries.iter().all(|entry| {
            entry.email.len() <= 254 && email_address::EmailAddress::is_valid(&entry.email)
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn old_and_current_formats_follow_source_verification_state() {
        for raw in ["", "  ", "null", "[]"] {
            assert!(recipients(raw).unwrap().is_empty());
        }
        let old = recipients(r#"[" a@example.test ",null,"","a@example.test"]"#).unwrap();
        assert_eq!(old.len(), 2);
        assert!(
            old.iter()
                .all(|e| e.email == "a@example.test" && !e.verified && !e.disabled)
        );
        let new=recipients(r#"[{"email":" a@example.test ","verified":true,"Verified":false,"Disabled":true,"disabled":null}]"#).unwrap();
        assert!(new[0].email == " a@example.test " && !new[0].verified && new[0].disabled);
        for bad in [
            "invalid",
            r#"[{}, "a@example.test"]"#,
            r#"[{"verified":"false"}]"#,
        ] {
            assert!(recipients(bad).is_none());
        }
    }
}
