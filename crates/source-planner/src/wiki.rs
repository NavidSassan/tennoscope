//! The wiki fallback: an item page's "Acquisition" section from wiki.warframe.com, cleaned to
//! plain text, for items no structured source covers. Ported from the Python reference's
//! `wiki_acq.py`.
//!
//! Wiki text is CC BY-NC-SA 3.0. It is fetched on the player's machine at runtime, cached in the
//! app's cache directory and shown with its credit and page link. It is never committed or
//! bundled. The fetcher is polite: one request at a time with a gap between them, a small budget
//! per run, and the run stops at the first rate limit or after three failed pages in a row.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use regex::{Captures, Regex};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The one host this module talks to. Named on the access screen and in the README.
pub const WIKI_API: &str = "https://wiki.warframe.com/api.php";
pub const WIKI_PAGE: &str = "https://wiki.warframe.com/w/";
pub const CACHE_FILE: &str = "wiki-acquisition.json";
/// Bump when `clean` changes in a way that makes old cached text wrong.
pub const CLEAN_VERSION: u32 = 2;
/// A real answer is refetched after two weeks...
pub const MAX_AGE_SECS: u64 = 14 * 86_400;
/// ...minus up to three days per name, so a cache filled in one run does not expire at once.
const MAX_AGE_JITTER_SECS: u64 = 3 * 86_400;
/// An empty answer (no page, no section) is retried after a day.
const EMPTY_AGE_SECS: u64 = 86_400;
/// Consecutive failed pages before the run gives up on the wiki.
const MAX_FAILS: u32 = 3;
const MIN_GAP: Duration = Duration::from_millis(400);
const TIMEOUT: Duration = Duration::from_secs(8);
const MAX_BODY_BYTES: u64 = 4 * 1024 * 1024;
const HINT_LIMIT: usize = 220;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WikiError {
    /// HTTP 429: no more requests this run.
    RateLimited,
    /// Network trouble or an answer that isn't the API's: try again next run.
    Unavailable,
}

/// One MediaWiki API call. The parameters are the query string without `format` and `redirects`,
/// which the transport adds.
pub trait WikiApi {
    fn get(&self, params: &[(&str, &str)]) -> Result<Value, WikiError>;
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
pub struct WikiEntry {
    /// Cleaned acquisition text; empty when the wiki has none.
    pub text: String,
    /// The page it came from; empty when there is no page.
    pub url: String,
    /// Unix seconds.
    pub fetched: u64,
    pub version: u32,
}

/// The local cache, keyed by item name (the wiki is keyed by title, not by game path).
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
pub struct WikiCache {
    entries: BTreeMap<String, WikiEntry>,
}

/// One row of the planner tab's freshness strip, shaped like the app's existing health rows.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SourceHealth {
    pub source: &'static str,
    pub state: &'static str,
    pub message: String,
    /// Unix seconds as a string, as the existing rows carry it.
    pub last_success: Option<String>,
}

impl WikiCache {
    /// The cache in `dir`. A missing or unreadable file is an empty cache: the wiki is a fallback
    /// and must never stop the planner.
    pub fn load(dir: &Path) -> Self {
        std::fs::read(dir.join(CACHE_FILE))
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    /// Atomic: a temp file in the same directory, then a rename.
    pub fn save(&self, dir: &Path) -> std::io::Result<()> {
        let bytes = serde_json::to_vec(self).map_err(std::io::Error::other)?;
        atomicwrites::AtomicFile::new(
            dir.join(CACHE_FILE),
            atomicwrites::OverwriteBehavior::AllowOverwrite,
        )
        .write(|file| std::io::Write::write_all(file, &bytes))
        .map_err(|error| std::io::Error::other(error.to_string()))
    }

    pub fn get(&self, name: &str) -> Option<&WikiEntry> {
        self.entries.get(name)
    }

    pub fn insert(&mut self, name: String, entry: WikiEntry) {
        self.entries.insert(name, entry);
    }

    pub fn freshness(&self) -> SourceHealth {
        let newest = self.entries.values().map(|e| e.fetched).max();
        SourceHealth {
            source: "wiki",
            state: if newest.is_some() { "ready" } else { "idle" },
            message: format!(
                "{} acquisition pages cached from wiki.warframe.com (CC BY-NC-SA 3.0)",
                self.entries.len()
            ),
            last_success: newest.map(|t| t.to_string()),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize)]
pub struct RefreshReport {
    pub fetched: usize,
    /// Due pages not read in this batch, including pages with transient failures.
    pub remaining: usize,
    /// The run stopped early: rate limited or offline. The rest waits for the next run.
    pub stopped: bool,
}

/// Fetches at most `budget` missing or stale pages, missing ones first, then the oldest.
/// `names` pairs an item name with its page title where the catalog knows it.
pub fn refresh(
    api: &dyn WikiApi,
    cache: &mut WikiCache,
    names: &[(String, Option<String>)],
    now: u64,
    budget: usize,
) -> RefreshReport {
    let mut todo: Vec<&(String, Option<String>)> = Vec::new();
    for pair in names {
        let due = cache.get(&pair.0).is_none_or(|e| stale(e, now, &pair.0));
        if due && !todo.iter().any(|t| t.0 == pair.0) {
            todo.push(pair);
        }
    }
    todo.sort_by_key(|(name, _)| cache.get(name).map(|e| e.fetched));
    let mut report = RefreshReport {
        remaining: todo.len(),
        ..RefreshReport::default()
    };
    let mut fails = 0;
    for (name, page) in todo.into_iter().take(budget) {
        match fetch(api, name, page.as_deref(), now) {
            Ok(entry) => {
                fails = 0;
                cache.insert(name.clone(), entry);
                report.fetched += 1;
                report.remaining -= 1;
            }
            Err(WikiError::RateLimited) => {
                report.stopped = true;
                break;
            }
            Err(WikiError::Unavailable) => {
                fails += 1;
                if fails >= MAX_FAILS {
                    report.stopped = true;
                    break;
                }
            }
        }
    }
    report
}

/// Empty answers are retried after a day, real ones after [`MAX_AGE_SECS`] minus a fixed per-name
/// jitter, and text an older cleaner polluted with template parameters right away.
pub fn stale(entry: &WikiEntry, now: u64, name: &str) -> bool {
    if entry.version < CLEAN_VERSION && PARAM_LINE_ANY.is_match(&entry.text) {
        return true;
    }
    let max_age = if entry.text.is_empty() {
        EMPTY_AGE_SECS
    } else {
        let jitter =
            u64::from(crc32fast::hash(name.as_bytes()) % 1000) * MAX_AGE_JITTER_SECS / 1000;
        MAX_AGE_SECS - jitter
    };
    now.saturating_sub(entry.fetched) > max_age
}

/// One item's acquisition text. A page or section the wiki doesn't have is an empty answer, not
/// an error; only network trouble is an error.
pub fn fetch(
    api: &dyn WikiApi,
    name: &str,
    page: Option<&str>,
    now: u64,
) -> Result<WikiEntry, WikiError> {
    let empty = WikiEntry {
        fetched: now,
        version: CLEAN_VERSION,
        ..WikiEntry::default()
    };
    let page = page.map_or_else(|| name.replace(' ', "_"), str::to_owned);
    let mut sections = parse(api, &page, "sections", None)?;
    if missing(&sections)? {
        // Wrong capitalisation and the like: ask the wiki's search for the real title.
        let hits = api.get(&[
            ("action", "opensearch"),
            ("search", name),
            ("limit", "1"),
            ("namespace", "0"),
        ])?;
        let titles = hits[1].as_array().ok_or(WikiError::Unavailable)?;
        let Some(first) = titles.first() else {
            return Ok(empty);
        };
        // A hit that isn't a title is a malformed answer: keep the cache and retry later.
        let title = first.as_str().ok_or(WikiError::Unavailable)?;
        if !title.eq_ignore_ascii_case(name) {
            return Ok(empty);
        }
        sections = parse(api, title, "sections", None)?;
        if missing(&sections)? {
            return Ok(empty);
        }
    }
    let title = sections["parse"]["title"]
        .as_str()
        .ok_or(WikiError::Unavailable)?
        .to_owned();
    let index = sections["parse"]["sections"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|s| {
            let line = s["line"].as_str().unwrap_or("").trim().to_lowercase();
            line == "acquisition" || line == "acquisition & crafting"
        })
        .and_then(|s| s["index"].as_str())
        // A section that comes from a template has no wikitext of its own; the intro below
        // stands in for it.
        .filter(|i| i.chars().all(|c| c.is_ascii_digit()))
        .map(str::to_owned);
    let mut text = String::new();
    if let Some(index) = index {
        let answer = parse(api, &title, "wikitext", Some(&index))?;
        let wikitext = wikitext_of(&answer)?;
        let failure = RefCell::new(None);
        // After one failed transclusion (a 429, a dead network) the page is retried next run,
        // so no further request is sent for it now.
        let resolve = |target: &str| {
            if failure.borrow().is_some() {
                return None;
            }
            match transclude(api, target) {
                Ok(text) => text,
                Err(error) => {
                    *failure.borrow_mut() = Some(error);
                    None
                }
            }
        };
        text = clean(wikitext, Some(&resolve), &title);
        if let Some(error) = failure.into_inner() {
            return Err(error);
        }
    }
    if text.is_empty() {
        // No Acquisition section: keep the intro sentences that say where it comes from.
        let answer = parse(api, &title, "wikitext", Some("0"))?;
        let intro = clean(wikitext_of(&answer)?, None, &title);
        text = sentences(&intro.replace('\n', " "))
            .into_iter()
            .filter(|s| ACQUIRE.is_match(s))
            .take(3)
            .collect::<Vec<_>>()
            .join("\n");
    }
    Ok(WikiEntry {
        text,
        url: format!("{WIKI_PAGE}{}", quote(&title.replace(' ', "_"))),
        ..empty
    })
}

fn parse(
    api: &dyn WikiApi,
    page: &str,
    prop: &str,
    section: Option<&str>,
) -> Result<Value, WikiError> {
    let mut params = vec![("action", "parse"), ("page", page), ("prop", prop)];
    if let Some(section) = section {
        params.push(("section", section));
    }
    api.get(&params)
}

/// The wikitext of one `Page#Section`, by heading text or anchor; `None` when it isn't there.
fn transclude(api: &dyn WikiApi, target: &str) -> Result<Option<String>, WikiError> {
    let Some((page, section)) = target.split_once('#') else {
        return Ok(None);
    };
    let (page, section) = (page.trim(), section.trim());
    if page.is_empty() || section.is_empty() {
        return Ok(None);
    }
    let answer = parse(api, page, "sections", None)?;
    if missing(&answer)? {
        return Ok(None);
    }
    let want = norm_anchor(section);
    let index = answer["parse"]["sections"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|s| {
            [&s["line"], &s["anchor"]]
                .iter()
                .any(|v| v.as_str().is_some_and(|v| norm_anchor(v) == want))
        })
        .and_then(|s| s["index"].as_str())
        .filter(|i| !i.is_empty() && i.chars().all(|c| c.is_ascii_digit()))
        .map(str::to_owned);
    let Some(index) = index else {
        return Ok(None);
    };
    let title = answer["parse"]["title"].as_str().unwrap_or(page).to_owned();
    let text = parse(api, &title, "wikitext", Some(&index))?;
    wikitext_of(&text).map(|t| Some(t.to_owned()))
}

/// Whether the API answered that the page doesn't exist. Any other API error is transient and
/// keeps the last good cache entry, rather than caching an empty answer for a day.
fn missing(answer: &Value) -> Result<bool, WikiError> {
    match answer.get("error") {
        None => Ok(false),
        Some(error) => match error["code"].as_str() {
            Some("missingtitle" | "invalidtitle") => Ok(true),
            _ => Err(WikiError::Unavailable),
        },
    }
}

/// A section's wikitext; an answer without it is not the API's, so the page is retried.
fn wikitext_of(answer: &Value) -> Result<&str, WikiError> {
    answer["parse"]["wikitext"]["*"]
        .as_str()
        .ok_or(WikiError::Unavailable)
}

fn norm_anchor(text: &str) -> String {
    let text = TAG.replace_all(text, "").replace('_', " ");
    text.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

fn re(pattern: &str) -> Regex {
    Regex::new(pattern).expect("a valid pattern")
}

static COMMENT: LazyLock<Regex> = LazyLock::new(|| re(r"(?s)<!--.*?-->"));
static REF: LazyLock<Regex> = LazyLock::new(|| re(r"(?s)<ref[^>]*/>|<ref[^>]*>.*?</ref>"));
static TRANSCLUDE: LazyLock<Regex> =
    LazyLock::new(|| re(r"\{\{\s*[Tt]ransclude\s*\|([^{}|]+)(?:\|[^{}]*)?\}\}"));
static PAGENAME: LazyLock<Regex> = LazyLock::new(|| re(r"\{\{\s*PAGENAME\s*\}\}"));
static TABLE: LazyLock<Regex> = LazyLock::new(|| re(r"(?s)\{\|.*?\|\}"));
static PARSER_FUNCTION: LazyLock<Regex> = LazyLock::new(|| re(r"\{\{\s*#[^{}]*\}\}"));
static NAMED_TEMPLATE: LazyLock<Regex> =
    LazyLock::new(|| re(r"\{\{([^{}|]+)\|([^{}|=]+)(?:\|[^{}]*)?\}\}"));
static ANY_TEMPLATE_INNER: LazyLock<Regex> = LazyLock::new(|| re(r"\{\{([^{}]*)\}\}"));
static ACQUISITION: LazyLock<Regex> = LazyLock::new(|| re(r"(?s)\{\{\s*Acquisition\s*\|(.*?)\}\}"));
static FILE_LINK: LazyLock<Regex> = LazyLock::new(|| re(r"\[\[(?:File|Image):[^\]]*\]\]"));
static PIPED_LINK: LazyLock<Regex> = LazyLock::new(|| re(r"\[\[[^\]|]*\|([^\]]*)\]\]"));
static LINK: LazyLock<Regex> = LazyLock::new(|| re(r"\[\[([^\]]*)\]\]"));
static EXTERNAL_LINK: LazyLock<Regex> = LazyLock::new(|| re(r"\[https?://\S+ ([^\]]*)\]"));
static BOLD: LazyLock<Regex> = LazyLock::new(|| re(r"'''?"));
static TAG: LazyLock<Regex> = LazyLock::new(|| re(r"<[^>]+>"));
static HEADING: LazyLock<Regex> = LazyLock::new(|| re(r"(?m)^=+.*?=+[ \t]*$"));
static EDIT: LazyLock<Regex> = LazyLock::new(|| re(r"\[edit(?: \| edit)?\]"));
static BULLET: LazyLock<Regex> = LazyLock::new(|| re(r"^[*#:;]+\s*"));
/// A leftover template parameter ("type=Weapon", "Box title=..."), at the start of a text.
static PARAM_LINE: LazyLock<Regex> = LazyLock::new(|| re(r"^\s*\w[\w ]*="));
static PARAM_LINE_ANY: LazyLock<Regex> = LazyLock::new(|| re(r"(?m)^\s*\w[\w ]*="));
static ACQUIRE: LazyLock<Regex> = LazyLock::new(|| {
    re(r"(?i)acquir|obtain|purchas|blueprint|drops?\b|reward|bought|sold|offering|research")
});
static STOP: LazyLock<Regex> =
    LazyLock::new(|| re(r"^(Manufacturing Requirements|Blueprints? Requirements)"));
static BOILER: LazyLock<Regex> = LazyLock::new(|| {
    re(r"(?i)^(All drop rates data|See Mission Rewards|For more detailed|visit here|All c)")
});

/// `{{Acquisition ...}}` is kept until its own pass. The reference spells this as a lookahead,
/// which the regex crate has none of.
fn is_acquisition(name: &str) -> bool {
    name.trim_start()
        .strip_prefix("Acquisition")
        .is_some_and(|rest| !rest.starts_with(|c: char| c.is_alphanumeric() || c == '_'))
}

/// Looks up the wikitext of a `Page#Section` for `{{Transclude}}`.
pub type Resolve<'a> = &'a dyn Fn(&str) -> Option<String>;

/// Wikitext to readable plain text, good enough for one-line hints. `resolve` expands
/// `{{Transclude|Page#Section}}` one level deep; without it, or when it returns `None`, the
/// template is dropped. `page` fills in `{{PAGENAME}}`.
pub fn clean(wikitext: &str, resolve: Option<Resolve<'_>>, page: &str) -> String {
    clean_at(wikitext, resolve, page, 0)
}

fn clean_at(wikitext: &str, resolve: Option<Resolve<'_>>, page: &str, depth: u8) -> String {
    let mut t = COMMENT.replace_all(wikitext, "").into_owned();
    t = REF.replace_all(&t, "").into_owned();
    t = TRANSCLUDE
        .replace_all(&t, |c: &Captures| match resolve.filter(|_| depth < 1) {
            Some(resolve) => resolve(c[1].trim())
                .map(|sub| format!("\n{}\n", clean_at(&sub, None, page, depth + 1)))
                .unwrap_or_default(),
            None => String::new(),
        })
        .into_owned();
    if !page.is_empty() {
        t = PAGENAME
            .replace_all(&t, page.replace('_', " ").as_str())
            .into_owned();
    }
    t = TABLE.replace_all(&t, "").into_owned();
    // Templates that carry a name ({{M|Mod}}, {{sc|10,000}}) keep it; one whose first parameter
    // is key=value ({{BuildAutomatic|type=Weapon}}) is data and goes.
    for _ in 0..4 {
        t = PARSER_FUNCTION.replace_all(&t, "").into_owned();
        t = NAMED_TEMPLATE
            .replace_all(&t, |c: &Captures| {
                if is_acquisition(&c[1]) {
                    c[0].to_owned()
                } else {
                    c[2].to_owned()
                }
            })
            .into_owned();
        t = ANY_TEMPLATE_INNER
            .replace_all(&t, |c: &Captures| {
                if is_acquisition(&c[1]) {
                    c[0].to_owned()
                } else {
                    String::new()
                }
            })
            .into_owned();
    }
    // {{Acquisition|header=no|<text>}} wraps the whole section on some pages; one with named
    // parameters only renders a drop table and leaves nothing.
    t = ACQUISITION
        .replace_all(&t, |c: &Captures| {
            split_params(&c[1])
                .into_iter()
                .filter(|p| !PARAM_LINE.is_match(p))
                .collect::<Vec<_>>()
                .join("\n")
        })
        .into_owned();
    t = ANY_TEMPLATE_INNER.replace_all(&t, "").into_owned();
    t = FILE_LINK.replace_all(&t, "").into_owned();
    t = PIPED_LINK.replace_all(&t, "$1").into_owned();
    t = LINK.replace_all(&t, "$1").into_owned();
    t = EXTERNAL_LINK.replace_all(&t, "$1").into_owned();
    t = BOLD.replace_all(&t, "").into_owned();
    t = TAG.replace_all(&t, "").into_owned();
    t = HEADING.replace_all(&t, "").into_owned();
    t = EDIT.replace_all(&t, "").into_owned();
    let t = unescape(&t).replace('\u{a0}', " ");
    t.lines()
        .map(|line| BULLET.replace(line, "").trim().to_owned())
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

/// Splits a template body on the top-level `|`, not inside `[[links]]`.
fn split_params(body: &str) -> Vec<String> {
    let mut parts = Vec::new();
    let mut current = String::new();
    let mut depth = 0usize;
    let mut rest = body;
    while let Some(c) = rest.chars().next() {
        if let Some(after) = rest.strip_prefix("[[") {
            depth += 1;
            current.push_str("[[");
            rest = after;
        } else if let Some(after) = rest.strip_prefix("]]").filter(|_| depth > 0) {
            depth -= 1;
            current.push_str("]]");
            rest = after;
        } else {
            if c == '|' && depth == 0 {
                parts.push(std::mem::take(&mut current));
            } else {
                current.push(c);
            }
            rest = &rest[c.len_utf8()..];
        }
    }
    parts.push(current);
    parts
}

fn unescape(text: &str) -> String {
    static ENTITY: LazyLock<Regex> = LazyLock::new(|| re(r"&(#\d+|#x[0-9a-fA-F]+|[a-z]+);"));
    ENTITY
        .replace_all(text, |c: &Captures| {
            let code = &c[1];
            let ch = match code {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                "nbsp" => Some('\u{a0}'),
                _ => code
                    .strip_prefix("#x")
                    .map(|h| u32::from_str_radix(h, 16))
                    .or_else(|| code.strip_prefix('#').map(str::parse))
                    .and_then(Result::ok)
                    .and_then(char::from_u32),
            };
            ch.map_or_else(|| c[0].to_owned(), String::from)
        })
        .into_owned()
}

fn sentences(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut current = String::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        current.push(c);
        if matches!(c, '.' | '!' | '?') && chars.peek().is_some_and(|n| n.is_whitespace()) {
            out.push(std::mem::take(&mut current).trim().to_owned());
        }
    }
    if !current.trim().is_empty() {
        out.push(current.trim().to_owned());
    }
    out
}

/// `urllib.parse.quote` with its default `safe='/'`.
fn quote(text: &str) -> String {
    let mut out = String::new();
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"_.-~/".contains(&byte) {
            out.push(char::from(byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// The first prose of the cached text, cut at a word near [`HINT_LIMIT`] characters. Stops at the
/// crafting box, which says nothing about where to get the item.
pub fn hint(entry: &WikiEntry) -> String {
    let prose: Vec<&str> = entry
        .text
        .lines()
        .map(str::trim)
        .take_while(|line| !STOP.is_match(line))
        .filter(|line| {
            !line.is_empty()
                && !BOILER.is_match(line)
                && !matches!(*line, "Item" | "Source" | "Item Source")
                && !PARAM_LINE.is_match(line)
        })
        .take(3)
        .collect();
    let joined = EDIT.replace_all(&prose.join(" "), "").into_owned();
    let line = joined.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.chars().count() <= HINT_LIMIT {
        return line;
    }
    let cut: String = line.chars().take(HINT_LIMIT).collect();
    let cut = cut.rsplit_once(' ').map_or(cut.as_str(), |(head, _)| head);
    format!("{cut}…")
}

/// The Dojo's research rooms, as the wiki names them.
const LABS: [&str; 7] = [
    "Bio Lab",
    "Chem Lab",
    "Energy Lab",
    "Tenno Lab",
    "Orokin Lab",
    "Ventkids' Bash Lab",
    "Dagath's Hollow",
];
static RESEARCH: LazyLock<Regex> = LazyLock::new(|| re(r"(?i)\bresearch"));
static DOJO: LazyLock<Regex> = LazyLock::new(|| re(r"(?i)\bdojo\b"));
/// "completing The Second Dream quest", "completion of the Rising Tide quest": the name is the
/// title-cased run before "quest".
static QUEST: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"(?:completing|completion of|reward (?:from|of))\s+(?:the\s+)?([A-Z][\w'’:-]*(?:\s+(?:[A-Z][\w'’:-]*|of|the|and|in|to))*)\s+[Qq]uest\b",
    )
});

/// Sources the cleaned acquisition text states: Dojo research (F1 leaves it to F6) and quest
/// rewards. The facts are typed; the text itself stays the credited source.
pub fn typed_sources(text: &str) -> Vec<crate::Source> {
    let mut out = Vec::new();
    if RESEARCH.is_match(text) {
        let lab = LABS.iter().find(|lab| text.contains(*lab));
        if lab.is_some() || DOJO.is_match(text) {
            out.push(crate::Source::DojoResearch {
                lab: lab.map(|lab| (*lab).to_owned()),
            });
        }
    }
    for captures in QUEST.captures_iter(text) {
        let quest = crate::Source::Quest {
            quest: captures[1].to_owned(),
        };
        if !out.contains(&quest) {
            out.push(quest);
        }
    }
    out
}

/// The real transport: `wiki.warframe.com`, one request at a time with a gap between them.
pub struct WikiHttp {
    client: reqwest::blocking::Client,
    last_call: Mutex<Option<Instant>>,
}

const USER_AGENT: &str = concat!(
    "TennoScope/",
    env!("CARGO_PKG_VERSION"),
    " (+https://github.com/Deftera186/tennoscope)"
);

impl WikiHttp {
    pub fn new() -> Option<Self> {
        reqwest::blocking::Client::builder()
            .user_agent(USER_AGENT)
            // One host only: a redirect elsewhere fails the request instead of being followed.
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(Duration::from_secs(5))
            .timeout(TIMEOUT)
            .build()
            .ok()
            .map(|client| Self {
                client,
                last_call: Mutex::new(None),
            })
    }
}

impl WikiApi for WikiHttp {
    fn get(&self, params: &[(&str, &str)]) -> Result<Value, WikiError> {
        {
            let mut last = self
                .last_call
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if let Some(wait) = last.and_then(|t| MIN_GAP.checked_sub(t.elapsed())) {
                std::thread::sleep(wait);
            }
            *last = Some(Instant::now());
        }
        let response = self
            .client
            .get(WIKI_API)
            .query(params)
            .query(&[("format", "json"), ("redirects", "1")])
            .send()
            .map_err(|_| WikiError::Unavailable)?;
        if response.status() == reqwest::StatusCode::TOO_MANY_REQUESTS {
            return Err(WikiError::RateLimited);
        }
        if !response.status().is_success() {
            return Err(WikiError::Unavailable);
        }
        let mut body = Vec::new();
        std::io::Read::read_to_end(
            &mut std::io::Read::take(response, MAX_BODY_BYTES),
            &mut body,
        )
        .map_err(|_| WikiError::Unavailable)?;
        serde_json::from_slice(&body).map_err(|_| WikiError::Unavailable)
    }
}
