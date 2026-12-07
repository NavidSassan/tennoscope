use relic_planner::{Held, Relic, RelicValue, Wants, relic_value};
use serde::Serialize;

/// Scores and chances are compared on a fixed 1e-9 grid. Summed chances (25.33 + 11 + 2 ...)
/// differ by float noise far below that, so noise lands in one bucket. Unlike a pairwise
/// tolerance (`|a - b| < eps` is a tie), equal buckets are transitive, so the sort is a total
/// order and the result doesn't depend on the input order.
fn key(value: f64) -> i64 {
    (value * 1e9).round() as i64
}

#[derive(Debug, Clone, PartialEq)]
pub struct HeldRelic {
    pub path: String,
    pub name: String,
    pub held: [u32; 4],
    pub mine: RelicValue,
    pub partner: RelicValue,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DuoRelic {
    pub path: String,
    pub name: String,
    pub held: [u32; 4],
    /// Index into Intact, Exceptional, Flawless, Radiant.
    pub refinement: usize,
    pub score: f64,
    pub mine: f64,
    pub partner: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CardValue {
    pub mine: Option<f64>,
    pub partner: Option<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Picks {
    pub mine: Option<usize>,
    pub partner: Option<usize>,
}

/// Ranks my held relics for a duo run. Each player picks a card from either roll and gets their
/// own copy, so a relic is worth my value plus my partner's. The rule is F5's, applied to that
/// sum: run the held refinement with the best score (the cheaper one on a tie), drop relics
/// neither of us needs, and sort by score, chance, then name. With nothing from a
/// partner this is F5's own order.
pub fn rank(relics: impl IntoIterator<Item = HeldRelic>) -> Vec<DuoRelic> {
    let mut ranked: Vec<DuoRelic> = relics
        .into_iter()
        .filter_map(|relic| {
            let combined = |i: usize| relic.mine.score[i] + relic.partner.score[i];
            let refinement = (0..4).filter(|&i| relic.held[i] > 0).reduce(|best, i| {
                if key(combined(i)) > key(combined(best)) {
                    i
                } else {
                    best
                }
            })?;
            let (mine, partner) = (
                relic.mine.chance[refinement],
                relic.partner.chance[refinement],
            );
            (mine + partner > 0.0).then(|| DuoRelic {
                score: combined(refinement),
                mine,
                partner,
                refinement,
                path: relic.path,
                name: relic.name,
                held: relic.held,
            })
        })
        .collect();
    ranked.sort_by(|a, b| {
        key(b.score)
            .cmp(&key(a.score))
            .then(key(b.mine + b.partner).cmp(&key(a.mine + a.partner)))
            .then_with(|| a.name.cmp(&b.name))
    });
    ranked
}

/// [`rank`] over the relics I hold, valued with F5's [`relic_value`] for my wants and for my
/// partner's (`Wants::from_paths` over their imported list).
pub fn rank_held(relics: &[Relic], mine: &Wants, partner: &Wants, held: &Held) -> Vec<DuoRelic> {
    rank(relics.iter().filter_map(|relic| {
        let counts = held.get(&relic.path).copied()?;
        Some(HeldRelic {
            path: relic.path.clone(),
            name: relic.name.clone(),
            held: counts,
            mine: relic_value(relic, mine),
            partner: relic_value(relic, partner),
        })
    }))
}

/// Proposes a card for each player: the one worth most to them, the first on a tie, or none
/// when nothing on screen is needed. Both players may take the same card; each gets a copy.
pub fn propose_picks(cards: &[CardValue]) -> Picks {
    let best = |value: fn(&CardValue) -> Option<f64>| {
        cards
            .iter()
            .enumerate()
            .filter_map(|(i, card)| value(card).map(|v| (i, v)))
            .reduce(|best, next| if next.1 > best.1 { next } else { best })
            .map(|(i, _)| i)
    };
    Picks {
        mine: best(|card| card.mine),
        partner: best(|card| card.partner),
    }
}
