//! F14: resets, standing and vendors. Fork-only planner crate.
//!
//! Everything here is a pure function of three inputs: the account from the planner's own F3
//! file ([`Account`]), the parsed worldstate from F8 ([`World`]) and reference data fetched at
//! runtime ([`sources`]: warframe-public-export-plus for syndicate offerings and vendor stock,
//! the wiki for the Circuit tables and Ergo Glast's reroll timer). Nothing is fetched or stored
//! by the logic itself, so it runs offline from whatever the caches hold.
#![forbid(unsafe_code)]

pub mod buy;
pub mod checklist;
pub mod input;
pub mod report;
pub mod sources;
pub mod standing;
pub mod state;
pub mod time;
pub mod traces;
pub mod vendors;

pub use input::{Account, Needs, World};

/// Where a shown value comes from. The UI must never present a derived value as live.
#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Provenance {
    /// Read from the live worldstate.
    Live,
    /// Computed from a cycle (wiki or export data) and not confirmed by the live feed.
    Derived,
    Unknown,
}

/// A display name for an internal path: the catalog's when given, else the path's last segment
/// split at its capitals. Only for the UI; matching always uses the path.
pub fn display_name(names: &std::collections::BTreeMap<String, String>, path: &str) -> String {
    let key = input::item_key(path);
    if let Some(name) = names.get(&key) {
        return name.clone();
    }
    let tail = key.rsplit('/').next().unwrap_or(&key);
    let mut out = String::with_capacity(tail.len() + 4);
    let mut prev_lower = false;
    for ch in tail.chars() {
        if ch.is_ascii_uppercase() && prev_lower {
            out.push(' ');
        }
        prev_lower = ch.is_ascii_lowercase() || ch.is_ascii_digit();
        out.push(ch);
    }
    out
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    #[test]
    fn display_names_prefer_the_catalog_and_fall_back_to_the_path() {
        let mut names = BTreeMap::new();
        names.insert(
            "/Lotus/Types/Recipes/Forma".to_owned(),
            "Forma Blueprint".to_owned(),
        );
        assert_eq!(
            super::display_name(&names, "/Lotus/StoreItems/Types/Recipes/Forma"),
            "Forma Blueprint"
        );
        assert_eq!(
            super::display_name(
                &names,
                "/Lotus/StoreItems/Types/BoosterPacks/RandomSyndicateProjectionPack"
            ),
            "Random Syndicate Projection Pack"
        );
    }
}
