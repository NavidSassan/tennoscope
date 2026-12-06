use std::collections::BTreeMap;

use crate::{
    Awaited, BuildTimer, CreditShortfall, FoundryCard, FoundryInput, FoundryView, MissionPlan,
    MissionRun, Named, NextBuild, ResourceShort, SetProgress, SetState, Shortfall,
};

/// How many missions "the next missions cover X" plans ahead (requirements.md F10).
pub const MISSIONS: u32 = 3;

/// Longest card or Orbiter text F9 can show readably at TV distance (review-notes.md, Gaps).
pub(crate) const CARD_TEXT_MAX: usize = 60;

/// Expected-value comparisons: runs cover fractions of a unit.
const EPS: f64 = 1e-9;

pub fn view(input: &FoundryInput<'_>) -> FoundryView {
    let builds = input
        .builds
        .map(|builds| timers(builds, input))
        .unwrap_or_default();
    let builds_known = input.builds.is_some();

    let all_parts: Vec<&SetProgress> = input
        .sets
        .iter()
        .filter(|s| s.state == SetState::AllParts)
        .collect();
    let mut ready: Vec<(NextBuild, &SetProgress)> = Vec::new();
    let mut blocked: Vec<(NextBuild, &SetProgress)> = Vec::new();
    let mut waiting: Vec<(NextBuild, &SetProgress)> = Vec::new();
    for set in &all_parts {
        let next = next_build(set, input);
        if !next.awaiting.is_empty() {
            waiting.push((next, set));
        } else if next.short.is_empty() && next.credits_short.unwrap_or(0) == 0 {
            ready.push((next, set));
        } else {
            blocked.push((next, set));
        }
    }
    ready.sort_by(|a, b| a.0.name.cmp(&b.0.name));
    blocked.sort_by(|a, b| {
        let shortages = |n: &NextBuild| n.short.len() + usize::from(n.credits_short > Some(0));
        shortages(&a.0)
            .cmp(&shortages(&b.0))
            .then_with(|| a.0.name.cmp(&b.0.name))
    });
    waiting.sort_by(|a, b| a.0.name.cmp(&b.0.name));
    // Everything the surfaces tell you to start, in their order. A waiting set's components are
    // checked against its whole remaining need, which also reserves what the final build takes.
    let actionable = ready
        .iter()
        .chain(waiting.iter().filter(|(n, _)| startable(n)))
        .map(|(_, s)| *s);
    let ready_together = allocate(actionable, &BTreeMap::new(), input.credits)
        .into_iter()
        .all(|fits| fits);

    // plan.py's scope: builds you could do now or after farming, plus sets one part away that
    // you have started.
    let near = input.sets.iter().filter(|s| {
        s.state == SetState::SomeParts && s.missing_parts.len() == 1 && s.parts_held > 0.0
    });
    let scope: Vec<&SetProgress> = all_parts.iter().copied().chain(near).collect();
    let shortfall = shortfall(&scope, input);
    let credits = credit_shortfall(&scope, input.credits);
    let missions = missions(&shortfall, &blocked, input);

    FoundryView {
        available: true,
        builds_known,
        builds,
        ready: ready.into_iter().map(|(n, _)| n).collect(),
        ready_together,
        blocked: blocked.into_iter().map(|(n, _)| n).collect(),
        waiting: waiting.into_iter().map(|(n, _)| n).collect(),
        shortfall,
        credits,
        missions,
    }
}

fn timers(builds: &[crate::ActiveBuild], input: &FoundryInput<'_>) -> Vec<BuildTimer> {
    let mut timers: Vec<BuildTimer> = builds
        .iter()
        .map(|b| {
            let result = input.catalog.result(&b.recipe);
            let name = result
                .as_deref()
                .and_then(|r| input.catalog.name(r))
                .or_else(|| input.catalog.name(&b.recipe))
                .unwrap_or_else(|| stem_name(result.as_deref().unwrap_or(&b.recipe)));
            BuildTimer {
                recipe: b.recipe.clone(),
                result,
                name,
                completes_at_ms: b.completes_at_ms,
                ready: is_ready(b.completes_at_ms, input.now_ms),
            }
        })
        .collect();
    // Ready first, then soonest; an unknown time last. Name breaks ties so the order is stable.
    timers.sort_by(|a, b| {
        (
            !a.ready,
            a.completes_at_ms.is_none(),
            a.completes_at_ms,
            &a.name,
        )
            .cmp(&(
                !b.ready,
                b.completes_at_ms.is_none(),
                b.completes_at_ms,
                &b.name,
            ))
    });
    timers
}

fn is_ready(completes_at_ms: Option<i64>, now_ms: i64) -> bool {
    completes_at_ms.is_some_and(|t| t <= now_ms)
}

/// "/Lotus/.../LexPrimeBarrelBlueprint" -> "Lex Prime Barrel Blueprint", for paths the catalog
/// can't name.
fn stem_name(path: &str) -> String {
    let stem = path.rsplit('/').next().unwrap_or(path);
    let mut out = String::with_capacity(stem.len() + 4);
    let mut prev: Option<char> = None;
    for c in stem.chars() {
        if c.is_ascii_uppercase()
            && prev.is_some_and(|p| p.is_ascii_lowercase() || p.is_ascii_digit())
        {
            out.push(' ');
        }
        out.push(c);
        prev = Some(c);
    }
    out
}

/// Names a blueprint by what it builds: "Garuda Systems", not "Garuda Systems Blueprint".
fn product(recipe: &str, input: &FoundryInput<'_>) -> String {
    input
        .catalog
        .result(recipe)
        .and_then(|r| input.catalog.name(&r))
        .unwrap_or_else(|| {
            let name = input
                .catalog
                .name(recipe)
                .unwrap_or_else(|| stem_name(recipe));
            name.strip_suffix(" Blueprint")
                .map(str::to_owned)
                .unwrap_or(name)
        })
}

fn next_build(set: &SetProgress, input: &FoundryInput<'_>) -> NextBuild {
    // The Foundry runs one build per recipe at a time, claimed or not (wiki: Foundry, Forging), so
    // a recipe already in it can't start again. F4's `awaiting` covers it when the timer list is
    // unknown.
    let in_foundry: Vec<&str> = input
        .builds
        .unwrap_or_default()
        .iter()
        .map(|b| b.recipe.as_str())
        .chain(set.awaiting.iter().map(String::as_str))
        .collect();
    let mut awaited: Vec<&str> = set.awaiting.iter().map(String::as_str).collect();
    let mut startable: Vec<&str> = Vec::new();
    for recipe in &set.to_build {
        if in_foundry.contains(&recipe.as_str()) {
            // A later copy: it waits for the one in the Foundry.
            if !awaited.contains(&recipe.as_str()) {
                awaited.push(recipe);
            }
        } else if !startable.contains(&recipe.as_str()) {
            startable.push(recipe);
        }
    }
    let awaiting: Vec<Awaited> = awaited
        .iter()
        .map(|recipe| Awaited {
            recipe: (*recipe).to_owned(),
            name: product(recipe, input),
            completes_at_ms: input
                .builds
                .unwrap_or_default()
                .iter()
                .filter(|b| b.recipe == *recipe)
                .filter_map(|b| b.completes_at_ms)
                .min(),
        })
        .collect();
    // While a part is in the Foundry the main blueprint waits for it, but other components held
    // as blueprints can start.
    let start = if !awaiting.is_empty() || !set.to_build.is_empty() {
        startable
            .iter()
            .map(|p| Named {
                path: (*p).to_owned(),
                name: product(p, input),
            })
            .collect()
    } else {
        // The main blueprint builds the set itself.
        set.blueprint
            .iter()
            .map(|p| Named {
                path: p.clone(),
                name: set.name.clone(),
            })
            .collect()
    };
    let short = set
        .build_resources
        .iter()
        .filter(|r| r.held < r.needed)
        .map(|r| ResourceShort {
            path: r.path.clone(),
            name: r.name.clone(),
            needed: r.needed,
            held: r.held,
            short: r.needed - r.held,
        })
        .collect();
    NextBuild {
        path: set.path.clone(),
        name: set.name.clone(),
        start,
        awaiting,
        credits_needed: set.credits_needed,
        credits_short: input
            .credits
            .map(|held| set.credits_needed.saturating_sub(held)),
        short,
    }
}

fn shortfall(scope: &[&SetProgress], input: &FoundryInput<'_>) -> Vec<Shortfall> {
    let mut total: BTreeMap<&str, Shortfall> = BTreeMap::new();
    for set in scope {
        for r in &set.build_resources {
            let entry = total.entry(r.path.as_str()).or_insert_with(|| Shortfall {
                path: r.path.clone(),
                name: r.name.clone(),
                needed: 0,
                // F4 reports the same stock on every set's entry for a resource.
                held: r.held,
                short: 0,
                for_items: Vec::new(),
                farm: input.farm.get(&r.path).and_then(|f| f.summary.clone()),
            });
            entry.needed += r.needed;
            if !entry.for_items.iter().any(|n| n.path == set.path) {
                entry.for_items.push(Named {
                    path: set.path.clone(),
                    name: set.name.clone(),
                });
            }
        }
    }
    let mut out: Vec<Shortfall> = total
        .into_values()
        .filter_map(|mut s| {
            s.short = s.needed.saturating_sub(s.held);
            (s.short > 0).then_some(s)
        })
        .collect();
    out.sort_by(|a, b| {
        b.for_items
            .len()
            .cmp(&a.for_items.len())
            .then_with(|| a.name.cmp(&b.name))
    });
    out
}

fn credit_shortfall(scope: &[&SetProgress], wallet: Option<u64>) -> Option<CreditShortfall> {
    let paying: Vec<&&SetProgress> = scope.iter().filter(|s| s.credits_needed > 0).collect();
    if paying.is_empty() {
        return None;
    }
    let needed = paying.iter().map(|s| s.credits_needed).sum();
    Some(CreditShortfall {
        needed,
        held: wallet,
        short: wallet.map(|held| needed.saturating_sub(held)),
        for_items: paying
            .iter()
            .map(|s| Named {
                path: s.path.clone(),
                name: s.name.clone(),
            })
            .collect(),
    })
}

/// Plans up to [`MISSIONS`] runs greedily. Each run goes to the place that covers the largest
/// share of what is still short, adding each resource's covered fraction so a common resource
/// short by thousands doesn't drown a rare one short by one.
fn missions(
    shortfall: &[Shortfall],
    blocked: &[(NextBuild, &SetProgress)],
    input: &FoundryInput<'_>,
) -> Option<MissionPlan> {
    struct Place<'a> {
        label: &'a str,
        /// (index into `shortfall`, expected units per run)
        drops: Vec<(usize, f64)>,
    }
    let mut places: BTreeMap<&str, Place<'_>> = BTreeMap::new();
    for (i, s) in shortfall.iter().enumerate() {
        let Some(farm) = input.farm.get(&s.path) else {
            continue;
        };
        for o in farm.options.iter().filter(|o| o.per_run > 0.0) {
            let entry = places.entry(o.place.as_str()).or_insert(Place {
                label: o.label.as_str(),
                drops: Vec::new(),
            });
            entry.drops.push((i, o.per_run));
        }
    }
    if places.is_empty() {
        return None;
    }

    let mut remaining: Vec<f64> = shortfall.iter().map(|s| s.short as f64).collect();
    let mut runs: Vec<MissionRun> = Vec::new();
    for _ in 0..MISSIONS {
        let gain = |drops: &[(usize, f64)]| -> f64 {
            drops
                .iter()
                .map(|&(i, per_run)| remaining[i].min(per_run) / shortfall[i].short as f64)
                .sum()
        };
        // BTreeMap order makes the first of equal gains the alphabetically first place.
        let mut best: Option<(&str, f64)> = None;
        for (place, p) in &places {
            let g = gain(&p.drops);
            if g > EPS && best.is_none_or(|(_, b)| g > b + EPS) {
                best = Some((place, g));
            }
        }
        let Some((place, _)) = best else { break };
        let Place { label, drops } = &places[place];
        for &(i, per_run) in drops {
            remaining[i] = (remaining[i] - per_run).max(0.0);
        }
        match runs.last_mut() {
            Some(last) if last.place == place => last.count += 1,
            _ => {
                let mut resources: Vec<Named> = drops
                    .iter()
                    .map(|&(i, _)| Named {
                        path: shortfall[i].path.clone(),
                        name: shortfall[i].name.clone(),
                    })
                    .collect();
                resources.sort_by(|a, b| a.name.cmp(&b.name));
                runs.push(MissionRun {
                    place: place.to_owned(),
                    label: (*label).to_owned(),
                    count: 1,
                    resources,
                });
            }
        }
    }
    if runs.is_empty() {
        return None;
    }

    let gained: BTreeMap<&str, f64> = shortfall
        .iter()
        .zip(&remaining)
        .map(|(s, rem)| (s.path.as_str(), s.short as f64 - rem))
        .collect();
    let mut covers: Vec<Named> = shortfall
        .iter()
        .zip(&remaining)
        .filter(|(_, rem)| **rem <= EPS)
        .map(|(s, _)| Named {
            path: s.path.clone(),
            name: s.name.clone(),
        })
        .collect();
    covers.sort_by(|a, b| a.name.cmp(&b.name));
    // Stock, yield and wallet are shared: two sets short of three Cells each are not both
    // unblocked by three Cells.
    let fits = allocate(blocked.iter().map(|(_, s)| *s), &gained, input.credits);
    let unblocks = blocked
        .iter()
        .zip(fits)
        .filter(|(_, fits)| *fits)
        .map(|((b, _), _)| Named {
            path: b.path.clone(),
            name: b.name.clone(),
        })
        .collect();
    Some(MissionPlan {
        runs,
        covers,
        unblocks,
    })
}

/// Shares stock plus `extra` (expected yield) and the wallet out over `sets` in order. Returns,
/// per set, whether it got everything it needs; a set that doesn't fit takes nothing. An unknown
/// wallet doesn't block, matching readiness.
fn allocate<'a>(
    sets: impl Iterator<Item = &'a SetProgress>,
    extra: &BTreeMap<&str, f64>,
    wallet: Option<u64>,
) -> Vec<bool> {
    let mut pool: BTreeMap<&str, f64> = BTreeMap::new();
    let mut credits = wallet;
    sets.map(|set| {
        for r in &set.build_resources {
            pool.entry(r.path.as_str()).or_insert_with(|| {
                r.held as f64 + extra.get(r.path.as_str()).copied().unwrap_or(0.0)
            });
        }
        let fits = set
            .build_resources
            .iter()
            .all(|r| pool[r.path.as_str()] + EPS >= r.needed as f64)
            && credits.is_none_or(|c| c >= set.credits_needed);
        if fits {
            for r in &set.build_resources {
                *pool.get_mut(r.path.as_str()).expect("seeded above") -= r.needed as f64;
            }
            credits = credits.map(|c| c - set.credits_needed);
        }
        fits
    })
    .collect()
}

/// Builds finished as of `now_ms`, soonest first. Uses the caller's clock, not the view's, so a
/// build that finished after the last sync shows without a new sync.
fn ready_now(view: &FoundryView, now_ms: i64) -> Vec<&str> {
    let mut done: Vec<&BuildTimer> = view
        .builds
        .iter()
        .filter(|b| is_ready(b.completes_at_ms, now_ms))
        .collect();
    done.sort_by_key(|b| b.completes_at_ms);
    done.into_iter().map(|b| b.name.as_str()).collect()
}

/// The Foundry card F9 shows when the Foundry screen opens (plan.py `Director.foundry_card`, plus
/// a READY row for finished builds and a FARM row for the next missions).
pub fn card(view: &FoundryView, now_ms: i64) -> Option<FoundryCard> {
    let mut rows = Vec::new();
    let ready = ready_now(view, now_ms);
    if !ready.is_empty() {
        rows.push(("READY".to_owned(), fit(&ready, 4, CARD_TEXT_MAX)));
    }
    let (start, alternatives) = start_names(view);
    if !start.is_empty() {
        let text = fit_choice(&start, alternatives, 4, CARD_TEXT_MAX);
        rows.push(("BUILD NOW".to_owned(), text));
    }
    if !view.blocked.is_empty() {
        const HELD: &str = " (all parts held)";
        let names: Vec<&str> = view.blocked.iter().map(|b| b.name.as_str()).collect();
        let text = fit(&names, 3, CARD_TEXT_MAX - HELD.len()) + HELD;
        rows.push(("NEED RES.".to_owned(), text));
    }
    if let Some(m) = &view.missions {
        let runs: Vec<String> = m
            .runs
            .iter()
            .map(|r| format!("{}× {}", r.count, r.label))
            .collect();
        let gets = if m.unblocks.is_empty() {
            &m.covers
        } else {
            &m.unblocks
        };
        let mut text = runs.join(", ");
        if !gets.is_empty() {
            let names: Vec<&str> = gets.iter().map(|n| n.name.as_str()).collect();
            text = format!("{text}: {}", names.join(", "));
        }
        rows.push(("FARM".to_owned(), fit(&[&text], 1, CARD_TEXT_MAX)));
    }
    rows.truncate(4);
    (!rows.is_empty()).then(|| FoundryCard {
        title: "FOUNDRY".to_owned(),
        rows,
    })
}

fn startable(n: &NextBuild) -> bool {
    !n.start.is_empty() && n.short.is_empty() && n.credits_short.unwrap_or(0) == 0
}

/// What to put in the Foundry now, named by component, not by the eventual set: the ready sets,
/// then waiting sets' sibling components. When those sets compete for stock or credits
/// (`ready_together` false), only the first set's starts, plus how many alternatives remain.
fn start_names(view: &FoundryView) -> (Vec<&str>, usize) {
    let sets: Vec<&NextBuild> = view
        .ready
        .iter()
        .chain(view.waiting.iter().filter(|w| startable(w)))
        .collect();
    let (shown, alternatives) = if view.ready_together || sets.len() < 2 {
        (&sets[..], 0)
    } else {
        (&sets[..1], sets.len() - 1)
    };
    let names = shown
        .iter()
        .flat_map(|b| b.start.iter().map(|s| s.name.as_str()))
        .collect();
    (names, alternatives)
}

/// `fit` plus \" (or N more)\" when the list is one of several alternatives.
fn fit_choice(names: &[&str], alternatives: usize, max_names: usize, max_chars: usize) -> String {
    if alternatives == 0 {
        return fit(names, max_names, max_chars);
    }
    let tail = format!(" (or {alternatives} more)");
    fit(
        names,
        max_names,
        max_chars.saturating_sub(tail.chars().count()),
    ) + &tail
}

/// The Foundry row of F9's Orbiter card: finished builds first, then what to start.
pub fn orbiter_line(view: &FoundryView, now_ms: i64) -> Option<String> {
    let ready = ready_now(view, now_ms);
    let (build, alternatives) = start_names(view);
    match (ready.is_empty(), build.is_empty()) {
        (true, true) => None,
        (false, true) => Some(format!(
            "Ready: {}",
            fit(&ready, 4, CARD_TEXT_MAX - "Ready: ".len())
        )),
        (true, false) => Some(format!(
            "Build {}",
            fit_choice(&build, alternatives, 4, CARD_TEXT_MAX - "Build ".len())
        )),
        (false, false) => {
            let head = format!("Ready: {} · build ", fit(&ready, 2, 30));
            let budget = CARD_TEXT_MAX.saturating_sub(head.chars().count());
            Some(head + &fit_choice(&build, alternatives, 3, budget))
        }
    }
}

/// Joins up to `max_names` names within `max_chars`, ending with "+N" for the rest (plan.py
/// `names_list`). A single name too long on its own is cut with an ellipsis.
fn fit(names: &[&str], max_names: usize, max_chars: usize) -> String {
    let mut out = String::new();
    let mut shown = 0;
    for (i, name) in names.iter().enumerate().take(max_names) {
        let rest = names.len() - i - 1;
        let candidate = if i == 0 {
            (*name).to_owned()
        } else {
            format!("{out}, {name}")
        };
        let suffix = if rest > 0 {
            format!(" +{rest}").chars().count()
        } else {
            0
        };
        if candidate.chars().count() + suffix > max_chars {
            break;
        }
        out = candidate;
        shown = i + 1;
    }
    if shown == 0 {
        let rest = names.len().saturating_sub(1);
        let suffix = if rest > 0 {
            format!(" +{rest}")
        } else {
            String::new()
        };
        let room = max_chars.saturating_sub(suffix.chars().count() + 1);
        let cut: String = names.first().unwrap_or(&"").chars().take(room).collect();
        return format!("{cut}…{suffix}");
    }
    if shown < names.len() {
        out.push_str(&format!(" +{}", names.len() - shown));
    }
    out
}
