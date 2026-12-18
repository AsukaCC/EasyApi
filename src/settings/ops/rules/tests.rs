use super::input::Rule;
use serde_json::json;

#[test]
fn edit_replaces_omitted_options_and_accepts_explicit_zero_values() {
    let base =
        json!({"name":"  CPU  ","metric_type":"cpu_usage_percent","operator":">","threshold":100});
    let defaults = Rule::parse(base.clone()).unwrap();
    assert_eq!(defaults.name, "CPU");
    assert!(defaults.enabled && defaults.notify_email);
    assert_eq!(
        (
            defaults.window_minutes,
            defaults.sustained_minutes,
            defaults.cooldown_minutes
        ),
        (1, 1, 0)
    );
    let mut input = base;
    input["threshold"] = json!(null);
    input["enabled"] = json!(null);
    input["severity"] = json!(" p0 ");
    let parsed = Rule::parse(input.clone()).unwrap();
    assert_eq!(parsed.threshold, 0.0);
    assert!(!parsed.enabled);
    assert_eq!(parsed.severity, "P0");
    input["threshold"] = json!(101);
    assert!(Rule::parse(input).is_err());
}
