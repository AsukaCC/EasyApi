// Provider diagnostics sometimes contain structured bodies, proxy credentials or
// key material. Suppress the entire remaining message when its shape is unsafe.
use regex::Regex;
use std::sync::LazyLock;

// Also bound as a PostgreSQL ARE pattern by the offline importer.
pub const MONITOR_PRIVATE_SAMPLE: &str = r#"(\{|\}|\[|\]|@|=|://|%[[:xdigit:]]{2}|authorization|basic[[:space:]]|cookie|password|passwd|passphrase|secret|bearer[[:space:]]+["']|proxy[_ -]?key|client[_ -]?secret|access[_ -]?token|refresh[_ -]?token|private[_ -]?key|api[_ -]?key[[:space:]]*[:=]|api[_ -]?key[[:space:]]+is|one.time.(code|password)|credential|[[:digit:]]{6,8}|totp|otpauth|[$](2[aby]|argon2)|-----BEGIN|[A-Za-z0-9_+/.-]{32,})"#;

pub fn monitor_sample(text: &str) -> String {
    static PRIVATE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(&format!("(?i){MONITOR_PRIVATE_SAMPLE}")).unwrap());
    static KEY: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r#"(?i)(bearer\s+|sk-)[^\s,"]+"#).unwrap());
    let compact = text
        .chars()
        .take(600)
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let masked = KEY.replace_all(&compact, "${1}****");
    if PRIVATE.is_match(&masked) {
        return "[redacted]".into();
    }
    if masked.len() <= 240 {
        return masked.into_owned();
    }
    let end = masked.floor_char_boundary(240);
    format!("{}…", &masked[..end])
}

pub(crate) static SQLITE_CLASSIFIER: LazyLock<String> = LazyLock::new(|| {
    let needles = Regex::new(r"diagnostic LIKE '%([^%]+)%'").unwrap();
    needles
        .replace_all(super::aggregate::CATEGORY, "instr(diagnostic,'${1}') > 0")
        .into_owned()
});
