use serde::Serialize;

/// One player's value of a relic at each refinement (Intact, Exceptional, Flawless, Radiant).
/// Mirrors F5's `relic_planner::RelicValue`; computed once with my wants and once with my
/// partner's.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct RelicValue {
    pub chance: [f64; 4],
    pub score: [f64; 4],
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
                if combined(i) > combined(best) {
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
        b.score
            .total_cmp(&a.score)
            .then((b.mine + b.partner).total_cmp(&(a.mine + a.partner)))
            .then_with(|| a.name.cmp(&b.name))
    });
    ranked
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
