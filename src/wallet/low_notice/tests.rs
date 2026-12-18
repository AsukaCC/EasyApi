use super::*;

#[test]
fn crossing_uses_exact_threshold_before_rounding_for_display() {
    assert_eq!(
        crossing("1", false, 0, 100_000_000, 99_999_999),
        Some("1.00".into())
    );
    assert_eq!(crossing("1", false, 0, 100_000_001, 100_000_000), None);
    assert_eq!(crossing("1", false, 0, 99_999_999, 0), None);
    assert_eq!(crossing("50", true, 3, 2, 1), Some("0.00000002".into()));
    assert_eq!(
        crossing("50", true, 0, 5_000_000_000, 0),
        Some("50.00".into())
    );
    assert_eq!(crossing("1e-20", false, 0, 1, 0), Some("0.00".into()));
    assert_eq!(
        crossing("1.0000000001", false, 0, 100_000_001, 100_000_000),
        Some("1.00".into())
    );
    for raw in ["0", "-1", "NaN", "invalid", "1e99"] {
        assert_eq!(crossing(raw, false, 0, 100_000_000, 0), None);
    }
}
