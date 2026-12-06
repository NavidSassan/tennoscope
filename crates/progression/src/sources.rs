//! The mastery facts no export TennoScope already reads carries, bundled as a generated table.
//!
//! DE's ExportRegions has no mastery XP per node; warframe-public-export-plus (MIT) does, along
//! with each Warframe's progenitor element and the part that earns a modular item's mastery.
//! `scripts/gen_mastery_sources.py` regenerates the file from that package.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use serde::Deserialize;

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct BundledNode {
    pub tag: String,
    pub name: String,
    pub system: String,
    pub xp: u32,
    #[serde(skip)]
    pub junction: bool,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ModularKind {
    Zaw,
    Kitgun,
    Amp,
    KDrive,
    Moa,
    Hound,
}

#[derive(Debug, Deserialize)]
pub(crate) struct ModularPart {
    pub path: String,
    pub name: String,
    pub kind: ModularKind,
}

/// An Incarnon Genesis: the base weapon `EvolutionProgress` keys on, and the variants that take
/// the same adapter.
#[derive(Debug, Deserialize)]
pub(crate) struct IncarnonEntry {
    pub genesis: String,
    pub base: String,
    pub variants: Vec<String>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct Bundled {
    pub source: String,
    pub nodes: Vec<BundledNode>,
    /// Frame path → the innate damage tag a Lich or Sister it creates carries.
    pub progenitors: BTreeMap<String, String>,
    pub modular: Vec<ModularPart>,
    pub incarnon: Vec<IncarnonEntry>,
}

pub(crate) fn bundled() -> &'static Bundled {
    static BUNDLED: OnceLock<Bundled> = OnceLock::new();
    BUNDLED.get_or_init(|| {
        let mut doc: Bundled = serde_json::from_str(include_str!("../data/mastery-sources.json"))
            .expect("the bundled mastery table is valid JSON");
        for node in &mut doc.nodes {
            node.junction = node.tag.ends_with("Junction");
        }
        doc
    })
}

/// Every node that pays mastery on its first clear, junctions included.
pub fn bundled_nodes() -> &'static [BundledNode] {
    &bundled().nodes
}

/// The package and version the bundled table was generated from.
pub fn bundled_source() -> &'static str {
    &bundled().source
}
