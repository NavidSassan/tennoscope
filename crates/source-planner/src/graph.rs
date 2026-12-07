//! [`ItemFacts`] read out of F1's item graph and the local wiki cache.

use std::collections::BTreeMap;

use item_graph::ItemGraph;

use crate::input::{Ingredient, ItemFacts, Recipe, WikiText};
use crate::wiki::WikiCache;

/// Facts for each path, keyed by the path as given. Pass every needed path and every item a
/// need completes (its `for_items`), so the plan can name them. A path the graph lacks gets its
/// path as its name and nothing else.
///
/// The wiki cache is keyed by page title, which is a display name, and names are not unique
/// (two Grimoires). Text is attached only where the name is this path's alone: no other catalog
/// item and no other path asked for here carries it. Otherwise the item goes without wiki text
/// rather than show another item's.
pub fn facts_from_graph<'a>(
    graph: &ItemGraph,
    paths: impl IntoIterator<Item = &'a str>,
    wiki: Option<&WikiCache>,
) -> BTreeMap<String, ItemFacts> {
    let named: Vec<(&str, String)> = paths
        .into_iter()
        .map(|path| (path, graph.name_of(path).unwrap_or_else(|| path.to_owned())))
        .collect();
    named
        .iter()
        .map(|(path, name)| {
            let recipes = graph
                .recipes_for(path)
                .into_iter()
                .map(|recipe| Recipe {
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
                    quantity: recipe.quantity,
                    consumed: recipe.consume_on_use,
                })
                .collect();
            let own_name = graph
                .paths_named(name)
                .iter()
                .all(|other| graph.canonical_path(other) == graph.canonical_path(path))
                && named
                    .iter()
                    .all(|(other, other_name)| other == path || other_name != name);
            let wiki = wiki
                .filter(|_| own_name)
                .and_then(|cache| cache.get(name))
                .filter(|entry| !entry.text.trim().is_empty() && !entry.url.is_empty())
                .map(|entry| WikiText {
                    text: entry.text.clone(),
                    url: entry.url.clone(),
                });
            let facts = ItemFacts {
                name: name.clone(),
                sources: graph.sources(path),
                recipes,
                // F1's next commit adds `Item.location` (the catalog's "Location:" line for
                // resources); the snapshot this builds on predates it.
                location: None,
                wiki,
            };
            ((*path).to_owned(), facts)
        })
        .collect()
}
