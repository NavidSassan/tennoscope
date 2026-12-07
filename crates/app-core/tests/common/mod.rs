#![allow(dead_code)]

use serde_json::Value;

/// The payload the Planner tab is built and tested against.
pub const FIXTURE: &str = include_str!("../../../../app/src/planner.fixture.json");

/// Every object the backend emits has exactly the keys the fixture's object at the same place
/// has. Arrays are checked element by element against the fixture's first element, and tagged
/// unions against the fixture element with the same `kind`.
pub fn assert_same_shape(actual: &Value, expected: &Value, at: &str) {
    match (actual, expected) {
        (Value::Object(a), Value::Object(e)) => {
            let mut ak: Vec<_> = a.keys().collect();
            let mut ek: Vec<_> = e.keys().collect();
            ak.sort();
            ek.sort();
            assert_eq!(ak, ek, "keys at {at}");
            for (key, value) in a {
                let expected = &e[key];
                if !value.is_null() && !expected.is_null() {
                    assert_same_shape(value, expected, &format!("{at}.{key}"));
                }
            }
        }
        (Value::Array(a), Value::Array(e)) => {
            for (index, item) in a.iter().enumerate() {
                let same_kind = |candidate: &&Value| candidate.get("kind") == item.get("kind");
                // Prefer a fixture element that fills every list this one fills, so nested rows
                // are compared too instead of meeting an empty list.
                let covers = |candidate: &&Value| match (item, *candidate) {
                    (Value::Object(a), Value::Object(c)) => a.iter().all(|(key, value)| {
                        !value.as_array().is_some_and(|list| !list.is_empty())
                            || c.get(key)
                                .and_then(Value::as_array)
                                .is_some_and(|list| !list.is_empty())
                    }),
                    _ => true,
                };
                let model = e
                    .iter()
                    .find(|candidate| same_kind(candidate) && covers(candidate))
                    .or_else(|| e.iter().find(same_kind))
                    .or_else(|| e.first())
                    .unwrap_or_else(|| panic!("fixture has no element at {at}"));
                assert_same_shape(item, model, &format!("{at}[{index}]"));
            }
        }
        (a, e) => assert_eq!(
            std::mem::discriminant(a),
            std::mem::discriminant(e),
            "type at {at}"
        ),
    }
}
