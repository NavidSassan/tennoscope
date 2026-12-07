//! [`ItemFacts`] read out of F1's item graph and the local wiki cache.

use std::collections::BTreeMap;

use item_graph::ItemGraph;

use crate::input::{Ingredient, ItemFacts, Recipe, WikiText};
use crate::wiki::WikiCache;

/// Facts for each path, keyed by the path as given. Pass every needed path and every item a
/// need completes (its `for_items`), so the plan can name them. A path the graph lacks gets its
/// path as its name and nothing else; the wiki text is matched by display name, and an empty
/// answer from the wiki is no text.
pub fn facts_from_graph<'a>(
    graph: &ItemGraph,
    paths: impl IntoIterator<Item = &'a str>,
    wiki: Option<&WikiCache>,
) -> BTreeMap<String, ItemFacts> {
    paths
        .into_iter()
        .map(|path| {
            let name = graph.name_of(path).unwrap_or_else(|| path.to_owned());
            // Recipes come sorted by blueprint path; the first is the one the plan builds.
            let build = graph.recipes_for(path).first().map(|recipe| Recipe {
                blueprint: Some(recipe.path.clone()),
                credits: recipe.credits,
                build_secs: recipe.build_secs,
                ingredients: recipe
                    .ingredients
                    .iter()
                    .map(|ingredient| Ingredient {
                        path: ingredient.path.clone(),
                        name: graph
                            .name_of(&ingredient.path)
                            .unwrap_or_else(|| ingredient.path.clone()),
                        count: u64::from(ingredient.count),
                    })
                    .collect(),
            });
            let wiki = wiki
                .and_then(|cache| cache.get(&name))
                .filter(|entry| !entry.text.trim().is_empty() && !entry.url.is_empty())
                .map(|entry| WikiText {
                    text: entry.text.clone(),
                    url: entry.url.clone(),
                });
            let facts = ItemFacts {
                sources: graph.sources(path),
                build,
                // F1's next commit adds `Item.location` (the catalog's "Location:" line for
                // resources); the snapshot this builds on predates it.
                location: None,
                wiki,
                name,
            };
            (path.to_owned(), facts)
        })
        .collect()
}
