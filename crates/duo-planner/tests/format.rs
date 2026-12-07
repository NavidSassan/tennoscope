//! The needs file is the only thing two players exchange. These tests pin what it may contain
//! (item paths, nothing that identifies a player) and how an import treats untrusted input.

use duo_planner::{FORMAT, MAX_IMPORT_BYTES, MAX_PARTS, MAX_PATH_BYTES, NeedList, NeedsError};
use serde_json::{Value, json};

const BARREL: &str = "/Lotus/Weapons/Tenno/LongGuns/PrimeBraton/PrimeBratonBarrel";
const SYSTEMS: &str = "/Lotus/Types/Recipes/WarframeRecipes/KhoraPrimeSystemsBlueprint";

/// Stands in for the catalog lookup the app passes: only these paths are real items.
fn known(path: &str) -> bool {
    [BARREL, SYSTEMS, "/Lotus/A_1/b"].contains(&path)
        || path.starts_with("/Lotus/0")
        || path
            .strip_prefix("/Lotus/P")
            .is_some_and(|n| n.parse::<usize>().is_ok())
}

fn import(value: Value) -> Result<NeedList, NeedsError> {
    NeedList::import(&value.to_string(), known)
}

fn path_of_len(len: usize, n: usize) -> String {
    let stem = format!("/Lotus/{n:06}_");
    format!("{stem}{}", "A".repeat(len - stem.len()))
}

#[test]
fn export_is_sorted_versioned_and_holds_only_paths() {
    let needs = NeedList::from_paths([BARREL, SYSTEMS, BARREL], known).unwrap();
    let text = needs.export();

    // Byte order: `/Lotus/Types/...` before `/Lotus/Weapons/...`, whatever the input order.
    assert_eq!(
        text,
        format!(r#"{{"format":"{FORMAT}","version":1,"parts":["{SYSTEMS}","{BARREL}"]}}"#)
    );
    let value: Value = serde_json::from_str(&text).unwrap();
    let mut keys: Vec<_> = value.as_object().unwrap().keys().cloned().collect();
    keys.sort();
    assert_eq!(keys, ["format", "parts", "version"]);
    assert_eq!(NeedList::import(&text, known).unwrap(), needs);
}

#[test]
fn an_empty_list_round_trips() {
    let empty = NeedList::from_paths(Vec::<String>::new(), known).unwrap();
    assert!(empty.is_empty());
    assert_eq!(NeedList::import(&empty.export(), known).unwrap(), empty);
}

#[test]
fn the_largest_list_export_can_make_is_one_import_accepts() {
    let paths: Vec<String> = (0..MAX_PARTS)
        .map(|n| path_of_len(MAX_PATH_BYTES, n))
        .collect();
    let needs = NeedList::from_paths(&paths, known).unwrap();
    let text = needs.export();
    assert!(text.len() <= MAX_IMPORT_BYTES);
    assert_eq!(NeedList::import(&text, known).unwrap().len(), MAX_PARTS);
}

#[test]
fn only_game_item_paths_are_accepted() {
    let max = path_of_len(MAX_PATH_BYTES, 0);
    assert!(NeedList::from_paths([max.as_str()], known).is_ok());
    assert!(NeedList::from_paths(["/Lotus/A_1/b"], known).is_ok());

    let too_long = path_of_len(MAX_PATH_BYTES + 1, 0);
    for bad in [
        "Braton Prime Barrel",
        "TestTenno",
        "",
        "/Lotus",
        "/Lotus/",
        "/Lotus/A/",
        "/Lotus//A",
        "/lotus/A",
        "/LotusX/A",
        "Lotus/A",
        "/Lotus/../A",
        "/Lotus/A B",
        "/Lotus/A\n",
        "/Lotus/A#3",
        "/Lotus/Ä",
        "/Lotus/A\u{0}",
        too_long.as_str(),
    ] {
        assert_eq!(
            NeedList::from_paths([BARREL, bad], known),
            Err(NeedsError::InvalidPath { index: 1 }),
            "{bad:?}"
        );
    }
}

#[test]
fn errors_never_echo_the_rejected_text() {
    let err = import(json!({"format": FORMAT, "version": 1, "parts": ["SquadmateB"]})).unwrap_err();
    assert_eq!(err, NeedsError::InvalidPath { index: 0 });
    assert!(!err.to_string().contains("SquadmateB"));

    let err = import(json!({"format": FORMAT, "version": 1, "parts": [], "name": "TestTenno"}))
        .unwrap_err();
    assert_eq!(err, NeedsError::Malformed);
    assert!(!err.to_string().contains("name"));
}

#[test]
fn identifying_fields_are_refused_not_ignored() {
    for (key, value) in [
        ("name", json!("TestTenno")),
        ("accountId", json!("aaaaaaaaaaaaaaaaaaaa0001")),
        ("exported_at", json!(1796583274)),
        ("weights", json!({BARREL: 300.0})),
    ] {
        let mut file = json!({"format": FORMAT, "version": 1, "parts": [BARREL]});
        file[key] = value;
        assert_eq!(import(file), Err(NeedsError::Malformed), "{key}");
    }
}

#[test]
fn duplicates_and_oversized_lists_are_refused() {
    assert_eq!(
        import(json!({"format": FORMAT, "version": 1, "parts": [BARREL, SYSTEMS, BARREL]})),
        Err(NeedsError::DuplicatePath { index: 2 })
    );
    let paths: Vec<String> = (0..=MAX_PARTS).map(|n| format!("/Lotus/P{n}")).collect();
    assert_eq!(
        NeedList::from_paths(&paths, known),
        Err(NeedsError::TooManyParts)
    );
    assert_eq!(
        import(json!({"format": FORMAT, "version": 1, "parts": paths})),
        Err(NeedsError::TooManyParts)
    );
}

#[test]
fn the_byte_limit_is_checked_before_parsing() {
    let valid = NeedList::from_paths([BARREL], known).unwrap().export();
    let at_limit = format!("{valid}{}", " ".repeat(MAX_IMPORT_BYTES - valid.len()));
    assert!(NeedList::import(&at_limit, known).is_ok());
    assert_eq!(
        NeedList::import(&format!("{at_limit} "), known),
        Err(NeedsError::TooLarge)
    );
    // Invalid JSON past the limit still reports the size: nothing was parsed.
    assert_eq!(
        NeedList::import(&"[".repeat(MAX_IMPORT_BYTES + 1), known),
        Err(NeedsError::TooLarge)
    );
}

#[test]
fn other_files_and_newer_versions_are_told_apart() {
    assert!(matches!(
        NeedList::import("{\"format\":", known),
        Err(NeedsError::NotJson { line: 1, .. })
    ));
    assert!(matches!(
        NeedList::import("", known),
        Err(NeedsError::NotJson { .. })
    ));
    // Deep nesting inside a field hits serde_json's recursion limit, not the stack; at the top
    // level it is refused as not an object before any nesting is read.
    let deep = format!("{}{}", "[".repeat(10_000), "]".repeat(10_000));
    assert!(matches!(
        NeedList::import(&format!(r#"{{"format":"{FORMAT}","x":{deep}}}"#), known),
        Err(NeedsError::NotJson { .. })
    ));
    assert_eq!(NeedList::import(&deep, known), Err(NeedsError::NotADuoFile));
    for other in [
        json!([BARREL]),
        json!("text"),
        json!({"version": 1, "parts": [BARREL]}),
        json!({"format": "tennoscope-duo", "version": 1, "parts": [BARREL]}),
        json!({"format": 1, "version": 1, "parts": [BARREL]}),
    ] {
        assert_eq!(
            import(other.clone()),
            Err(NeedsError::NotADuoFile),
            "{other}"
        );
    }

    // A newer file may carry fields this build doesn't know: the version wins over them.
    assert_eq!(
        import(json!({"format": FORMAT, "version": 2, "parts": [], "weights": {}})),
        Err(NeedsError::UnsupportedVersion(2))
    );
    let message = NeedsError::UnsupportedVersion(7_777).to_string();
    assert!(!message.contains("7777"), "{message}");
    for version in [json!(0), json!(-1), json!(1.5), json!("1"), json!(null)] {
        assert_eq!(
            import(json!({"format": FORMAT, "version": version, "parts": []})),
            Err(NeedsError::Malformed),
            "{version}"
        );
    }
    assert_eq!(
        import(json!({"format": FORMAT, "parts": []})),
        Err(NeedsError::Malformed)
    );
    for parts in [json!(null), json!(BARREL), json!([1]), json!([[BARREL]])] {
        assert_eq!(
            import(json!({"format": FORMAT, "version": 1, "parts": parts})),
            Err(NeedsError::Malformed),
            "{parts}"
        );
    }
}

#[test]
fn contains_matches_exact_paths_only() {
    let needs = NeedList::from_paths([BARREL], known).unwrap();
    assert!(needs.contains(BARREL));
    assert!(!needs.contains(&BARREL.to_lowercase()));
    assert!(!needs.contains("/Lotus/Weapons"));
    assert_eq!(needs.parts().collect::<Vec<_>>(), [BARREL]);
}

#[test]
fn well_formed_paths_that_are_not_items_are_refused() {
    // A handle dressed up as a path has the right shape; only the catalog can tell.
    let handle = "/Lotus/TestTenno";
    assert_eq!(
        NeedList::from_paths([BARREL, handle], known),
        Err(NeedsError::UnknownPath { index: 1 })
    );
    let err =
        import(json!({"format": FORMAT, "version": 1, "parts": [handle, BARREL]})).unwrap_err();
    assert_eq!(err, NeedsError::UnknownPath { index: 0 });
    assert!(!err.to_string().contains("TestTenno"));
}

#[test]
fn repeated_top_level_fields_are_refused() {
    // Literal text: `json!` and `Value` keep only the last of two equal keys.
    for text in [
        format!(r#"{{"format":"{FORMAT}","version":2,"version":1,"parts":[]}}"#),
        format!(r#"{{"format":"{FORMAT}","version":1,"version":1,"parts":[]}}"#),
        format!(r#"{{"format":"{FORMAT}","version":1,"parts":7,"parts":["{BARREL}"]}}"#),
        format!(r#"{{"format":"{FORMAT}","format":"{FORMAT}","version":1,"parts":[]}}"#),
    ] {
        assert_eq!(
            NeedList::import(&text, known),
            Err(NeedsError::Malformed),
            "{text}"
        );
    }
    let once = format!(r#"{{"format":"{FORMAT}","version":1,"parts":["{BARREL}"]}}"#);
    assert_eq!(NeedList::import(&once, known).unwrap().len(), 1);
}
