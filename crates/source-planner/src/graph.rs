//! [`ItemFacts`] read out of F1's item graph and the local wiki cache.

use std::collections::BTreeMap;

use item_graph::ItemGraph;

use crate::input::{Ingredient, ItemFacts, Recipe, WikiText};
use crate::wiki::WikiCache;

/// Facts for each path, keyed by the path as given. Pass every needed path and every item a
/// need completes (its `for_items`), so the plan can name them. A path the graph lacks gets its
/// path as its name and nothing else. The blueprint of each recipe is added by name alone.
///
/// The wiki cache is keyed by page title, which is a display name, and names are not unique: two
/// Grimoires, two "Boot Trophy Blueprint"s, two "Pride Blade"s. Text is attached only where the
/// graph's name index, components included, gives this one path for the name. Otherwise the
/// item goes without wiki text rather than show another item's.
pub fn facts_from_graph<'a>(
    graph: &ItemGraph,
    paths: impl IntoIterator<Item = &'a str>,
    wiki: Option<&WikiCache>,
) -> BTreeMap<String, ItemFacts> {
    let mut facts: BTreeMap<String, ItemFacts> = paths
        .into_iter()
        .map(|path| {
            let name = graph.name_of(path).unwrap_or_else(|| path.to_owned());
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
            let own_name = graph.canonical_paths_named(&name) == [graph.canonical_path(path)];
            let wiki = wiki
                .filter(|_| own_name)
                .and_then(|cache| cache.get(&name))
                .filter(|entry| !entry.text.trim().is_empty() && !entry.url.is_empty())
                .map(|entry| WikiText {
                    text: entry.text.clone(),
                    url: entry.url.clone(),
                });
            let facts = ItemFacts {
                name,
                sources: graph.sources(path),
                recipes,
                location: graph.item(path).and_then(|item| item.location.clone()),
                wiki,
            };
            (path.to_owned(), facts)
        })
        .collect();
    // A build names its blueprint, which is rarely one of the needed paths.
    let blueprints: Vec<String> = facts
        .values()
        .flat_map(|item| &item.recipes)
        .filter_map(|recipe| recipe.blueprint.clone())
        .filter(|path| !facts.contains_key(path))
        .collect();
    for path in blueprints {
        if let Some(name) = graph.name_of(&path) {
            facts.insert(
                path,
                ItemFacts {
                    name,
                    ..ItemFacts::default()
                },
            );
        }
    }
    facts
}
