//! The wiki fallback, ported from the Python reference's `wiki_acq.py`. Every page here is
//! synthetic wikitext written for these tests: the shapes (Acquisition wrappers, data templates,
//! one-level Transclude) are the wiki's, the prose is not, because wiki content is CC BY-NC-SA and
//! never committed.

use std::cell::RefCell;
use std::collections::BTreeMap;

use serde_json::{Value, json};
use source_planner::wiki::{
    self, CACHE_FILE, CLEAN_VERSION, MAX_AGE_SECS, WikiApi, WikiCache, WikiEntry, WikiError,
};

const DOJO: &str = "==Acquisition==\nThe Gizmo's blueprint can be [[research]]ed from the [[Research/Chem Lab|Chem Lab]] in the [[dojo]].\n\n{{BuildAutomatic|type=Weapon}}\n";

const VENDOR: &str = "==Acquisition==\nThe Widget's blueprint is sold by [[Some Vendor]] in [[Some Town]] for {{sc|10,000}}, requiring '''Rank 5 - Top Rank''' with [[Some Syndicate]].\n\n{{BuildRequire\n|buildcredits = 50,000\n|build1 = Some Ore\n|buildtime = 24\n}}\n";

const WRAPPED: &str =
    "{{Acquisition|header=no|Dropped by [[Some Boss|the boss]] on [[Some Planet]].|name=X}}";

const TRANSCLUDING: &str = "==Acquisition==\n{{Transclude|Shared Page#Vendor Acquisition}}\n\n{{StanceTable|ComboType=Slam}}\n";

const SHARED: &str = "===Vendor Acquisition===\n{{PAGENAME}} is sold by [[Some Vendor]] for 40 {{Resource|Some Key}}.\n{{Transclude|Deeper/Page#Deeper}}\n\n{{#lst:Other|label}}\n";

#[test]
fn clean_keeps_prose_and_drops_data_templates() {
    assert_eq!(
        wiki::clean(DOJO, None, ""),
        "The Gizmo's blueprint can be researched from the Chem Lab in the dojo."
    );
    let vendor = wiki::clean(VENDOR, None, "");
    assert_eq!(
        vendor,
        "The Widget's blueprint is sold by Some Vendor in Some Town for 10,000, requiring Rank 5 - Top Rank with Some Syndicate."
    );
    assert_eq!(
        wiki::clean(WRAPPED, None, ""),
        "Dropped by the boss on Some Planet."
    );
    assert_eq!(
        wiki::clean("A {{#lst:P|l}} B {{#if:x|y|z}}", None, ""),
        "A  B"
    );
    // `{{Acquisition|name=X|header=n}}` renders a drop table: nothing to keep.
    assert_eq!(
        wiki::clean("Sold.\n{{Acquisition|name=X|header=n}}", None, ""),
        "Sold."
    );
}

#[test]
fn transclude_is_resolved_one_level_deep() {
    let seen = RefCell::new(Vec::new());
    let resolve = |target: &str| {
        seen.borrow_mut().push(target.to_owned());
        Some(SHARED.to_owned())
    };
    let text = wiki::clean(TRANSCLUDING, Some(&resolve), "Some Item");
    assert_eq!(
        *seen.borrow(),
        vec!["Shared Page#Vendor Acquisition".to_owned()]
    );
    assert_eq!(text, "Some Item is sold by Some Vendor for 40 Some Key.");
    assert_eq!(wiki::clean(TRANSCLUDING, None, "Some Item"), "");
}

#[test]
fn hint_is_the_first_prose_capped_at_a_word() {
    let entry = WikiEntry {
        text: format!(
            "{}\nManufacturing Requirements\nignored",
            "word ".repeat(60).trim()
        ),
        url: "u".to_owned(),
        fetched: 0,
        version: CLEAN_VERSION,
    };
    let hint = wiki::hint(&entry);
    assert!(hint.ends_with('…'), "{hint}");
    assert!(hint.chars().count() <= 221);
    assert!(!hint.contains("ignored"));
    assert!(!hint.contains("Manufacturing"));
}

#[test]
fn staleness_follows_the_reference() {
    let entry = |text: &str, version| WikiEntry {
        text: text.to_owned(),
        url: String::new(),
        fetched: 1_000_000,
        version,
    };
    let now = 1_000_000 + MAX_AGE_SECS - 4 * 86_400;
    // A real answer lasts two weeks, minus a fixed per-name jitter of at most three days.
    assert!(!wiki::stale(&entry("text", CLEAN_VERSION), now, "Gizmo"));
    assert!(wiki::stale(
        &entry("text", CLEAN_VERSION),
        1_000_000 + MAX_AGE_SECS + 1,
        "Gizmo"
    ));
    // An empty answer is retried after a day.
    assert!(!wiki::stale(
        &entry("", CLEAN_VERSION),
        1_000_000 + 86_000,
        "Gizmo"
    ));
    assert!(wiki::stale(
        &entry("", CLEAN_VERSION),
        1_000_000 + 86_401,
        "Gizmo"
    ));
    // Text made by an older cleaner that left template parameters behind is refetched now.
    assert!(wiki::stale(
        &entry("type=Weapon", CLEAN_VERSION - 1),
        1_000_001,
        "Gizmo"
    ));
    assert!(!wiki::stale(
        &entry("fine", CLEAN_VERSION - 1),
        1_000_001,
        "Gizmo"
    ));
}

/// (page or search, prop, section).
type PageKey<'a> = (&'a str, &'a str, Option<&'a str>);

/// Answers from a map keyed by (page or search, prop, section), as the reference's FakeWiki.
struct FakeWiki {
    pages: BTreeMap<(String, String, Option<String>), Value>,
    calls: RefCell<Vec<BTreeMap<String, String>>>,
    fail: Option<WikiError>,
    /// Fail only requests for this page.
    fail_page: Option<(String, WikiError)>,
}

impl FakeWiki {
    fn new(pages: Vec<(PageKey<'_>, Value)>) -> Self {
        Self {
            pages: pages
                .into_iter()
                .map(|((p, prop, s), v)| ((p.to_owned(), prop.to_owned(), s.map(str::to_owned)), v))
                .collect(),
            calls: RefCell::new(Vec::new()),
            fail: None,
            fail_page: None,
        }
    }
}

impl WikiApi for FakeWiki {
    fn get(&self, params: &[(&str, &str)]) -> Result<Value, WikiError> {
        let params: BTreeMap<String, String> = params
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect();
        self.calls.borrow_mut().push(params.clone());
        if let Some(error) = self.fail {
            return Err(error);
        }
        let page = params
            .get("page")
            .or_else(|| params.get("search"))
            .cloned()
            .unwrap_or_default();
        if let Some((page, error)) = &self.fail_page
            && params.get("page") == Some(page)
        {
            return Err(*error);
        }
        let key = (
            page,
            params
                .get("prop")
                .cloned()
                .unwrap_or_else(|| "search".to_owned()),
            params.get("section").cloned(),
        );
        let searching = key.1 == "search";
        let search = key.0.clone();
        Ok(self.pages.get(&key).cloned().unwrap_or_else(|| {
            // The wiki answers an unknown title with `missingtitle` and a search without hits
            // with an empty list.
            if searching {
                json!([search, []])
            } else {
                json!({"error": {"code": "missingtitle"}})
            }
        }))
    }
}

fn sections(title: &str, lines: &[&str]) -> Value {
    let sections: Vec<Value> = lines
        .iter()
        .enumerate()
        .map(|(i, l)| json!({"index": (i + 1).to_string(), "line": l, "anchor": l.replace(' ', "_")}))
        .collect();
    json!({"parse": {"title": title, "sections": sections}})
}

fn wikitext(title: &str, text: &str) -> Value {
    json!({"parse": {"title": title, "wikitext": {"*": text}}})
}

fn item_wiki() -> FakeWiki {
    FakeWiki::new(vec![
        (
            ("Some_Item", "sections", None),
            sections("Some Item", &["Characteristics", "Acquisition"]),
        ),
        (
            ("Some Item", "wikitext", Some("2")),
            wikitext("Some Item", TRANSCLUDING),
        ),
        (
            ("Shared Page", "sections", None),
            sections("Shared Page", &["Other", "Vendor Acquisition"]),
        ),
        (
            ("Shared Page", "wikitext", Some("2")),
            wikitext("Shared Page", SHARED),
        ),
    ])
}

#[test]
fn fetch_reads_the_acquisition_section_and_its_transclusion() {
    let api = item_wiki();
    let entry = wiki::fetch(&api, "Some Item", None, 42).unwrap();
    assert_eq!(
        entry.text,
        "Some Item is sold by Some Vendor for 40 Some Key."
    );
    assert_eq!(entry.url, "https://wiki.warframe.com/w/Some_Item");
    assert_eq!(entry.fetched, 42);
    assert_eq!(entry.version, CLEAN_VERSION);
}

#[test]
fn a_missing_page_is_an_empty_answer_not_an_error() {
    let api = FakeWiki::new(vec![(("Nope", "search", None), json!(["Nope", []]))]);
    let entry = wiki::fetch(&api, "Nope", None, 7).unwrap();
    assert_eq!(entry.text, "");
}

#[test]
fn a_misspelt_title_is_found_through_search() {
    let api = FakeWiki::new(vec![
        (
            ("Some item", "search", None),
            json!(["Some item", ["Some Item"]]),
        ),
        (
            ("Some Item", "sections", None),
            sections("Some Item", &["Acquisition"]),
        ),
        (
            ("Some Item", "wikitext", Some("1")),
            wikitext("Some Item", DOJO),
        ),
    ]);
    let entry = wiki::fetch(&api, "Some item", None, 1).unwrap();
    assert!(
        entry.text.starts_with("The Gizmo's blueprint"),
        "{}",
        entry.text
    );
}

#[test]
fn refresh_stops_at_a_rate_limit_and_keeps_what_it_has() {
    let dir = tempfile::tempdir().unwrap();
    let mut api = item_wiki();
    let mut cache = WikiCache::default();
    let names = vec![("Some Item".to_owned(), None)];
    let report = wiki::refresh(&api, &mut cache, &names, 100, 10);
    assert_eq!(report.fetched, 1);
    assert!(!report.stopped);
    cache.save(dir.path()).unwrap();

    // A fresh entry is not fetched again.
    let calls = api.calls.borrow().len();
    let report = wiki::refresh(&api, &mut cache, &names, 200, 10);
    assert_eq!(report.fetched, 0);
    assert_eq!(api.calls.borrow().len(), calls);

    // Rate limited: nothing more this run, and the cached answer stays.
    api.fail = Some(WikiError::RateLimited);
    let names = vec![("Other".to_owned(), None), ("Third".to_owned(), None)];
    let report = wiki::refresh(&api, &mut cache, &names, 300, 10);
    assert!(report.stopped);
    assert_eq!(report.fetched, 0);
    assert_eq!(api.calls.borrow().len(), calls + 1);

    let loaded = WikiCache::load(dir.path());
    assert_eq!(
        loaded.get("Some Item").map(|e| e.text.as_str()),
        Some("Some Item is sold by Some Vendor for 40 Some Key.")
    );
    assert!(dir.path().join(CACHE_FILE).exists());
}

#[test]
fn three_failed_pages_in_a_row_end_the_run() {
    let mut api = item_wiki();
    api.fail = Some(WikiError::Unavailable);
    let names: Vec<(String, Option<String>)> =
        (0..6).map(|i| (format!("Page {i}"), None)).collect();
    let report = wiki::refresh(&api, &mut WikiCache::default(), &names, 1, 10);
    assert!(report.stopped);
    assert_eq!(api.calls.borrow().len(), 3);
}

#[test]
fn the_budget_caps_the_pages_fetched() {
    let api = item_wiki();
    let names: Vec<(String, Option<String>)> =
        (0..5).map(|i| (format!("Page {i}"), None)).collect();
    let mut cache = WikiCache::default();
    let report = wiki::refresh(&api, &mut cache, &names, 1, 2);
    assert_eq!(report.fetched, 2);
}

#[test]
fn a_corrupt_cache_file_reads_as_empty() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join(CACHE_FILE), b"{not json").unwrap();
    assert!(WikiCache::load(dir.path()).get("x").is_none());
}

#[test]
fn freshness_reports_the_newest_answer() {
    let mut cache = WikiCache::default();
    assert_eq!(cache.freshness().state, "idle");
    cache.insert(
        "A".to_owned(),
        WikiEntry {
            text: "t".to_owned(),
            url: "u".to_owned(),
            fetched: 1_796_000_000,
            version: CLEAN_VERSION,
        },
    );
    let health = cache.freshness();
    assert_eq!(health.source, "wiki");
    assert_eq!(health.state, "ready");
    assert_eq!(health.last_success.as_deref(), Some("1796000000"));
    assert!(health.message.contains("wiki.warframe.com"));
}

fn typed(text: &str) -> Vec<source_planner::Source> {
    wiki::typed_sources(text)
}

#[test]
fn dojo_research_is_typed_with_its_lab() {
    assert_eq!(
        typed("The Gizmo's blueprint can be researched from the Chem Lab in the dojo."),
        vec![source_planner::Source::DojoResearch {
            lab: Some("Chem Lab".to_owned())
        }]
    );
    assert_eq!(
        typed("Its blueprint is researched in the Ventkids' Bash Lab."),
        vec![source_planner::Source::DojoResearch {
            lab: Some("Ventkids' Bash Lab".to_owned())
        }]
    );
    // Research in the dojo without a named lab still says where it comes from.
    assert_eq!(
        typed("The blueprint can be researched in the Clan Dojo."),
        vec![source_planner::Source::DojoResearch { lab: None }]
    );
}

#[test]
fn research_outside_the_dojo_is_not_dojo_research() {
    assert!(typed("Scan targets for Cephalon Simaris to research them.").is_empty());
    assert!(typed("Drops from the boss on Some Planet.").is_empty());
}

#[test]
fn a_quest_reward_names_its_quest() {
    assert_eq!(
        typed("The blueprint is a reward for completing The Second Moon quest."),
        vec![source_planner::Source::Quest {
            quest: "The Second Moon".to_owned()
        }]
    );
    assert_eq!(
        typed("Received upon completion of the Rising Tide quest, and sold by the Market."),
        vec![source_planner::Source::Quest {
            quest: "Rising Tide".to_owned()
        }]
    );
    assert!(typed("A quest-free text about squads.").is_empty());
}

#[test]
fn a_rate_limited_transclusion_stops_the_page_without_more_requests() {
    let page = "==Acquisition==\n{{Transclude|Shared Page#A}}\n{{Transclude|Shared Page#B}}\n{{Transclude|Other Page#C}}\n";
    let mut api = FakeWiki::new(vec![
        (
            ("Some_Item", "sections", None),
            sections("Some Item", &["Acquisition"]),
        ),
        (
            ("Some Item", "wikitext", Some("1")),
            wikitext("Some Item", page),
        ),
    ]);
    api.fail_page = Some(("Shared Page".to_owned(), WikiError::RateLimited));
    assert_eq!(
        wiki::fetch(&api, "Some Item", None, 1),
        Err(WikiError::RateLimited)
    );
    let shared = api
        .calls
        .borrow()
        .iter()
        .filter(|c| {
            c.get("page")
                .is_some_and(|p| p != "Some_Item" && p != "Some Item")
        })
        .count();
    assert_eq!(shared, 1);
}

#[test]
fn a_transient_api_error_keeps_the_last_good_answer() {
    let mut cache = WikiCache::default();
    let good = WikiEntry {
        text: "Old text.".to_owned(),
        url: "https://wiki.warframe.com/w/Some_Item".to_owned(),
        fetched: 0,
        version: CLEAN_VERSION,
    };
    cache.insert("Some Item".to_owned(), good.clone());
    let api = FakeWiki::new(vec![(
        ("Some_Item", "sections", None),
        json!({"error": {"code": "internal_api_error_DBQueryError"}}),
    )]);
    let names = vec![("Some Item".to_owned(), None)];
    let report = wiki::refresh(&api, &mut cache, &names, MAX_AGE_SECS * 2, 10);
    assert_eq!(report.fetched, 0);
    assert_eq!(cache.get("Some Item"), Some(&good));
}

#[test]
fn an_answer_without_wikitext_is_not_cached_as_empty() {
    let api = FakeWiki::new(vec![
        (
            ("Some_Item", "sections", None),
            sections("Some Item", &["Acquisition"]),
        ),
        (
            ("Some Item", "wikitext", Some("1")),
            json!({"parse": {"title": "Some Item"}}),
        ),
    ]);
    assert_eq!(
        wiki::fetch(&api, "Some Item", None, 1),
        Err(WikiError::Unavailable)
    );
}

#[test]
fn a_malformed_search_hit_is_transient() {
    let api = FakeWiki::new(vec![(
        ("Some item", "search", None),
        json!(["Some item", [42]]),
    )]);
    assert_eq!(
        wiki::fetch(&api, "Some item", None, 1),
        Err(WikiError::Unavailable)
    );
}
