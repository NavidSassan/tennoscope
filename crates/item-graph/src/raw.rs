//! The exports' own shapes, read leniently: a field the graph does not use is never required.

use serde::Deserialize;

use crate::GraphError;

/// TennoScope caches the WFCD catalogs as `{"fetched_unix", "catalog": [...], "content_hash"}`;
/// the upstream files are the bare array. Both are accepted.
#[derive(Deserialize)]
#[serde(untagged)]
enum CatalogDoc<T> {
    Cached { catalog: Vec<T> },
    Bare(Vec<T>),
}

/// When TennoScope fetched a cached catalog; None for a bare upstream file.
pub(crate) fn fetched_unix(bytes: &[u8]) -> Option<u64> {
    #[derive(Deserialize)]
    struct Fetched {
        fetched_unix: u64,
    }
    serde_json::from_slice::<Fetched>(bytes)
        .ok()
        .map(|doc| doc.fetched_unix)
}

pub(crate) fn catalog<T: for<'de> Deserialize<'de>>(bytes: &[u8]) -> Result<Vec<T>, GraphError> {
    match serde_json::from_slice::<CatalogDoc<T>>(bytes) {
        Ok(CatalogDoc::Cached { catalog } | CatalogDoc::Bare(catalog)) => Ok(catalog),
        Err(_) => Err(GraphError::InvalidJson),
    }
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(crate) struct WfcdItem {
    pub unique_name: String,
    pub name: String,
    pub category: String,
    #[serde(rename = "type")]
    pub item_type: String,
    pub masterable: bool,
    pub tradable: Option<bool>,
    pub is_prime: bool,
    pub vaulted: Option<bool>,
    pub market_cost: Option<u32>,
    pub bp_cost: Option<u32>,
    pub build_price: Option<u32>,
    pub build_time: Option<u32>,
    pub build_quantity: Option<u32>,
    pub max_level_cap: Option<u32>,
    pub mastery_req: Option<u32>,
    pub rarity: Option<String>,
    pub exclude_from_codex: Option<bool>,
    /// Read only for a resource's "Location:" line; never kept whole.
    pub description: Option<String>,
    pub fusion_limit: Option<u32>,
    /// One entry per rank; only its length is read (an arcane's rank count).
    pub level_stats: Option<Vec<serde::de::IgnoredAny>>,
    pub components: Vec<WfcdComponent>,
    pub drops: Vec<WfcdDrop>,
    pub rewards: Vec<WfcdReward>,
    pub locations: Vec<WfcdDrop>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(crate) struct WfcdComponent {
    pub unique_name: String,
    pub name: String,
    pub item_count: Option<u32>,
    pub ducats: Option<u32>,
    pub tradable: Option<bool>,
    pub drops: Vec<WfcdDrop>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub(crate) struct WfcdDrop {
    pub location: String,
    pub chance: Option<f64>,
    /// What drops, with its stack: "500X Nano Spores".
    #[serde(rename = "type")]
    pub drop_type: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub(crate) struct WfcdReward {
    pub item: WfcdRewardItem,
    pub rarity: Option<String>,
    pub chance: Option<f64>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(crate) struct WfcdRewardItem {
    pub name: String,
    pub unique_name: Option<String>,
}

#[derive(Deserialize)]
pub(crate) struct DeRecipesDoc {
    #[serde(rename = "ExportRecipes")]
    pub recipes: Vec<DeRecipe>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct DeRecipe {
    pub unique_name: String,
    pub result_type: String,
    #[serde(default)]
    pub build_price: Option<u32>,
    #[serde(default)]
    pub build_time: Option<u32>,
    #[serde(default)]
    pub num: Option<u32>,
    #[serde(default)]
    pub consume_on_use: Option<bool>,
    #[serde(default)]
    pub ingredients: Vec<DeIngredient>,
}

#[derive(Deserialize)]
pub(crate) struct DeIngredient {
    #[serde(rename = "ItemType")]
    pub item_type: String,
    #[serde(rename = "ItemCount", default)]
    pub item_count: Option<u32>,
}
