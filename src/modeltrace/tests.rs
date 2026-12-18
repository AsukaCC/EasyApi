use super::*;

#[test]
fn public_reference_probabilities_match_pinned_javascript_scorer() {
    #[derive(Deserialize)]
    struct Case {
        name: String,
        outputs: Vec<String>,
        expected: Fingerprint,
    }
    let cases: Vec<Case> = serde_json::from_slice(include_bytes!("parity.json")).unwrap();
    for case in cases {
        let samples: Vec<_> = case.outputs.iter().map(|s| parse_numbers(s)).collect();
        let result = analyze(&samples).unwrap();
        assert_eq!(result.revision, REVISION);
        assert_eq!(result.decision, case.expected.decision);
        assert_eq!(result.accepted_model, case.expected.accepted_model);
        assert_eq!(result.reject_reason, case.expected.reject_reason);
        assert!(
            (result.unknown_probability.unwrap() - case.expected.unknown_probability.unwrap())
                .abs()
                < 1e-8
        );
        let models = result.models.unwrap();
        let expected = case.expected.models.unwrap();
        assert_eq!(models.len(), expected.len());
        for (got, want) in models.iter().zip(expected) {
            assert_eq!(got.model, want.model, "{}", case.name);
            assert_eq!(got.family, want.family, "{}", case.name);
            assert!(
                (got.probability - want.probability).abs() <= 1e-8,
                "{} {}",
                case.name,
                got.model
            );
        }
        let families = result.families.unwrap();
        let expected = case.expected.families.unwrap();
        assert_eq!(families.len(), expected.len());
        for (got, want) in families.iter().zip(expected) {
            assert_eq!(got.family, want.family);
            assert!((got.probability - want.probability).abs() < 1e-8);
        }
    }
}
#[test]
fn rejects_partial_runs_and_splits_on_letters() {
    assert_eq!(parse_numbers("12 个数字：4，5，6"), [4, 5, 6]);
    assert_eq!(parse_numbers("1,2,3 abc 4 5 6"), [1, 2, 3]);
    assert!(analyze(&[]).is_err());
    assert!(analyze(&[vec![1; 80], vec![2; 79], vec![3; 80]]).is_err());
    assert!(analyze(&[vec![1; 80], vec![0; 80], vec![3; 80]]).is_err());
    let c = Challenge {
        prompt: String::new(),
        expected: 300,
    };
    assert!(c.sample(&"12 ".repeat(164)).is_none());
    assert_eq!(c.sample(&"12 ".repeat(165)).unwrap().len(), 165);
    let set = challenges().map(|c| c.expected);
    assert!(set.iter().all(|n| (308..=342).contains(n)));
    assert_eq!(
        set.into_iter()
            .collect::<std::collections::BTreeSet<_>>()
            .len(),
        QUERY_COUNT
    );
}
