use crate::Store;
use serde::Deserialize;

#[derive(Default)]
pub(super) struct Input<const WITH_DEBOUNCE: bool = true> {
    pub(super) enabled: Option<bool>,
    pub(super) interval_minutes: Option<i64>,
    debounce_minutes: Option<i64>,
}

// Go's struct decoder matches field names case-insensitively in wire order.
// An explicit null leaves a previously decoded scalar at its current value.
impl<'de, const WITH_DEBOUNCE: bool> Deserialize<'de> for Input<WITH_DEBOUNCE> {
    fn deserialize<D: serde::Deserializer<'de>>(decoder: D) -> Result<Self, D::Error> {
        struct Fields<const WITH_DEBOUNCE: bool>;
        impl<'de, const WITH_DEBOUNCE: bool> serde::de::Visitor<'de> for Fields<WITH_DEBOUNCE> {
            type Value = Input<WITH_DEBOUNCE>;
            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("a refresh settings object")
            }
            fn visit_map<M: serde::de::MapAccess<'de>>(
                self,
                mut map: M,
            ) -> Result<Self::Value, M::Error> {
                let mut input = Input::default();
                while let Some(name) = map.next_key::<String>()? {
                    if name.eq_ignore_ascii_case("enabled") {
                        input.enabled = map.next_value::<Option<bool>>()?.or(input.enabled);
                    } else if name.eq_ignore_ascii_case("interval_minutes") {
                        input.interval_minutes =
                            map.next_value::<Option<i64>>()?.or(input.interval_minutes);
                    } else if WITH_DEBOUNCE && name.eq_ignore_ascii_case("debounce_minutes") {
                        input.debounce_minutes =
                            map.next_value::<Option<i64>>()?.or(input.debounce_minutes);
                    } else {
                        map.next_value::<serde::de::IgnoredAny>()?;
                    }
                }
                Ok(input)
            }
        }
        decoder.deserialize_map(Fields::<WITH_DEBOUNCE>)
    }
}

impl Store {
    pub const OLLAMA_CLOUD_USAGE_SETTINGS: &'static str = "ollama_cloud_usage_settings";
    pub const OPENCODE_GO_USAGE_SETTINGS: &'static str = "opencode_go_usage_settings";
}
