mod common;

use common::*;
use now_feed::{
    Catalog, Entry, Feed, Freshness, FreshnessState, Holdings, Kind, Needs, RelicValue, WorldState,
    build_feed, mission_minutes, next_weekly_reset, parse_timestamp,
};
use serde_json::{Value, json};

fn parse(world: &Value) -> WorldState {
    WorldState::parse(world.to_string().as_bytes()).expect("fixture parses")
}

fn holdings() -> Holdings {
    Holdings {
        aya: Some(3),
        regal_aya: Some(0),
        ducats: Some(210),
        relics: [(format!("{P}T1VoidProjectionTestVaultA"), 2)]
            .into_iter()
            .collect(),
    }
}

fn feed_with(world: &Value, freshness: &Freshness, needs: &Needs, relics: &[RelicValue]) -> Feed {
    build_feed(
        &parse(world),
        freshness,
        needs,
        relics,
        &holdings(),
        &catalog(),
        NOW,
    )
}

fn feed(world: &Value) -> Feed {
    feed_with(world, &fresh(), &needs(), &relic_values())
}

fn kind(feed: &Feed, kind: Kind) -> Vec<&Entry> {
    feed.entries
        .iter()
        .filter(|entry| entry.kind == kind)
        .collect()
}

fn texts(entries: &[&Entry]) -> String {
    entries
        .iter()
        .map(|e| e.text.as_str())
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn iso_helper_round_trips() {
    assert_eq!(parse_timestamp(&iso(NOW)), Some(NOW));
    assert_eq!(iso(1_796_601_600), "2026-12-07T00:00:00.000Z");
}

// ---- invasions -------------------------------------------------------------------------------

#[test]
fn invasion_part_matched_by_path_named_from_the_need() {
    let feed = feed(&world());
    let invasions = kind(&feed, Kind::Invasion);
    let text = texts(&invasions);
    assert!(
        text.contains("Twin Vipers Wraith Barrels (completes Twin Vipers Wraith)"),
        "{text}"
    );
    assert!(text.contains("side with the Grineer"), "{text}");
    assert!(text.contains("40% done"), "{text}");
    assert!(
        text.contains("Dera Vandal Receiver") && text.contains("War (Mars)"),
        "{text}"
    );
    assert_eq!(invasions.len(), 2);
    assert!(invasions.iter().all(|entry| entry.expires_at.is_none()));
}

#[test]
fn finished_invasions_are_dropped() {
    let text = texts(&kind(&feed(&world()), Kind::Invasion));
    assert!(
        !text.contains("Done (Sedna)") && !text.contains("Over (Sedna)"),
        "{text}"
    );
}

#[test]
fn a_needed_resource_from_an_invasion_is_shown_whatever_its_reward_type() {
    // The captured Adaro invasion: 3 Fieldron, reward types fieldron and detonite. Python's type
    // gate dropped it even when the goal needs Fieldron.
    let fieldron = "/Lotus/Types/Items/Research/EnergyComponent";
    let mut list = need_list();
    list.push(whole(fieldron, "Fieldron", 1.0));
    let mut w = world();
    w["invasions"] = json!([{"node": "Adaro (Sedna)", "completed": false, "completion": 56.97,
        "rewardTypes": ["fieldron", "detonite"],
        "attacker": {"faction": "Corpus", "reward": {"countedItems": [
            {"uniqueName": fieldron, "type": "Fieldron", "count": 3}]}},
        "defender": {"faction": "Grineer", "reward": {"countedItems": [
            {"uniqueName": "/Lotus/Types/Items/Research/ChemComponent", "type": "Detonite Injector", "count": 3}]}}}]);
    let feed = feed_with(&w, &fresh(), &Needs::new(list), &relic_values());
    let invasions = kind(&feed, Kind::Invasion);
    assert_eq!(invasions.len(), 1, "{invasions:?}");
    let text = &invasions[0].text;
    assert!(text.contains("3 Fieldron"), "{text}");
    assert!(text.contains("side with the Corpus"), "{text}");
    // No game expiry: progress, never an invented end time.
    assert!(text.contains("57% done, end unknown"), "{text}");
    assert_eq!(invasions[0].expires_at, None);
}

#[test]
fn a_part_the_goal_does_not_need_is_not_suggested() {
    let needs = Needs::new(
        need_list()
            .into_iter()
            .filter(|need| !need.path.ends_with("TwinVipersWraithBarrel")),
    );
    let feed = feed_with(&world(), &fresh(), &needs, &relic_values());
    assert!(!texts(&kind(&feed, Kind::Invasion)).contains("Twin Vipers"));
}

#[test]
fn stale_data_hides_invasions_but_keeps_what_has_an_expiry() {
    let stale = Freshness {
        fetched_at: Some(NOW - 3 * 3600),
        data_at: Some(NOW - 3 * 3600),
        offline: true,
    };
    let feed = feed_with(&world(), &stale, &needs(), &relic_values());
    assert_eq!(feed.state, FreshnessState::Offline);
    assert!(kind(&feed, Kind::Invasion).is_empty());
    assert!(!kind(&feed, Kind::VarziaRelics).is_empty());
    assert!(!kind(&feed, Kind::Baro).is_empty());
}

// ---- traders ---------------------------------------------------------------------------------

#[test]
fn varzia_relics_ranked_by_value_for_the_goal_not_by_part_count() {
    let feed = feed(&world());
    let varzia = kind(&feed, Kind::VarziaRelics);
    assert_eq!(varzia.len(), 1);
    let entry = varzia[0];
    // Meso E8 drops one part worth 100 at 2% (value 2); Lith S20 two parts worth 1 (0.13).
    // Python ranks Lith S20 first because it has more needed parts.
    let meso = entry.text.find("Meso E8").expect("Meso E8 listed");
    let lith = entry.text.find("Lith S20").expect("Lith S20 listed");
    assert!(meso < lith, "{}", entry.text);
    assert!(!entry.text.contains("Neo Z9"), "only Forma: nothing needed");
    assert!(
        entry.text.contains("1 Aya each; you have 3 Aya"),
        "{}",
        entry.text
    );
    assert!(
        entry.text.contains("Lith S20 (you hold 2;"),
        "{}",
        entry.text
    );
    assert!(
        entry.text.contains("Sevagoth Prime Chassis 2%"),
        "{}",
        entry.text
    );
    assert!(
        entry.short.starts_with("Varzia relics: Meso E8"),
        "{}",
        entry.short
    );
    assert_eq!(entry.expires_at, Some(NOW + 30 * 86_400));
}

#[test]
fn varzia_outright_sales_match_items_whose_parts_are_needed_and_skip_bundles() {
    let feed = feed(&world());
    let items = kind(&feed, Kind::VarziaItems);
    assert_eq!(items.len(), 1);
    let text = &items[0].text;
    assert!(text.contains("Epitaph Prime (2 Regal Aya)"), "{text}");
    assert!(text.contains("Nautilus Prime (2 Regal Aya)"), "{text}");
    assert!(text.contains("you have 0 Regal Aya"), "{text}");
    assert!(
        !text.contains("platinum"),
        "Regal Aya is its own currency: {text}"
    );
    assert!(
        feed.entries
            .iter()
            .all(|entry| !entry.text.contains("Pack"))
    );
}

#[test]
fn varzia_gone_offers_nothing() {
    let mut w = world();
    w["vaultTrader"]["expiry"] = json!(iso(NOW - 1));
    let feed = feed(&w);
    assert!(
        kind(&feed, Kind::VarziaRelics).is_empty() && kind(&feed, Kind::VarziaItems).is_empty()
    );
}

#[test]
fn baro_lists_needed_stock_with_prices_and_ducats_held() {
    let feed = feed(&world());
    let baro = kind(&feed, Kind::Baro);
    assert_eq!(baro.len(), 1);
    let text = &baro[0].text;
    // the need's name, not the store's
    assert!(
        text.contains("Prisma Rifle (500 ducats + 100,000 cr)"),
        "{text}"
    );
    assert!(!text.contains("Primed Chamber"), "not needed");
    assert!(text.contains("You have 210 ducats"), "{text}");
    assert_eq!(baro[0].short, "Baro: Prisma Rifle");
    assert_eq!(baro[0].expires_at, Some(NOW + 86_400));
}

#[test]
fn baro_not_yet_arrived_is_not_an_entry() {
    let mut w = world();
    w["voidTrader"]["activation"] = json!(iso(NOW + 3600));
    w["voidTrader"]["expiry"] = json!(iso(NOW + 49 * 3600));
    assert!(kind(&feed(&w), Kind::Baro).is_empty());
}

#[test]
fn darvo_deal_on_a_needed_item_and_not_when_sold_out() {
    let feed = feed(&world());
    let darvo = kind(&feed, Kind::Darvo);
    assert_eq!(darvo.len(), 1);
    assert!(
        darvo[0]
            .text
            .contains("Darvo Rifle for 70 platinum (30% off)"),
        "{}",
        darvo[0].text
    );
    assert_eq!(darvo[0].expires_at, Some(NOW + 7200));
    let mut w = world();
    w["dailyDeals"][0]["salePrice"] = json!(null);
    let unpriced = self::feed(&w);
    let darvo = kind(&unpriced, Kind::Darvo);
    assert_eq!(darvo.len(), 1);
    assert!(!darvo[0].text.contains("0 platinum"), "{}", darvo[0].text);
    assert!(
        darvo[0].text.contains("Darvo Rifle (30% off)"),
        "{}",
        darvo[0].text
    );
    let mut w = world();
    w["dailyDeals"][0]["sold"] = json!(100);
    assert!(kind(&self::feed(&w), Kind::Darvo).is_empty());
}

// ---- Circuit ---------------------------------------------------------------------------------

#[test]
fn circuit_matches_warframes_and_incarnons_the_goal_lacks_until_the_weekly_reset() {
    let feed = feed(&world());
    let circuit = kind(&feed, Kind::Circuit);
    assert_eq!(circuit.len(), 2, "{circuit:?}");
    let text = texts(&circuit);
    assert!(text.contains("Sevagoth Prime, Excalibur"), "{text}");
    assert!(!text.contains("Ember"), "not needed");
    assert!(
        text.contains("Dual Toxocyst"),
        "unspaced name resolved: {text}"
    );
    assert!(!text.contains("Torid"), "not needed");
    for entry in circuit {
        assert_eq!(entry.expires_at, Some(next_weekly_reset(NOW - 60)));
    }
}

// ---- bounties --------------------------------------------------------------------------------

#[test]
fn bounty_gives_the_best_chance_of_a_needed_part_per_syndicate() {
    let feed = feed(&world());
    let bounties = kind(&feed, Kind::Bounty);
    assert_eq!(bounties.len(), 1, "{bounties:?}");
    let entry = bounties[0];
    assert!(entry.text.contains("Ostrons"), "{}", entry.text);
    assert!(
        entry.text.contains("Sabotage the Enemy Supply Lines"),
        "{}",
        entry.text
    );
    assert!(
        entry.text.contains("Gara Chassis Blueprint (30.56%)"),
        "{}",
        entry.text
    );
    assert!(
        !entry.text.contains("Old Job"),
        "expired job: {}",
        entry.text
    );
    assert_eq!(entry.expires_at, Some(NOW + 4000));
}

#[test]
fn a_name_with_several_catalog_paths_is_never_matched() {
    // The player needs only the Beginner Intensify; the bounty's "Intensify" could be any of
    // three items, so it must not be recommended. Gara's chassis, unique, still is.
    let mut list = need_list();
    list.push(whole(INTENSIFY_BEGINNER, "Intensify (Beginner)", 50.0));
    let mut w = world();
    w["syndicateMissions"][0]["jobs"][0]["rewardPoolDrops"]
        .as_array_mut()
        .unwrap()
        .push(json!({"item": "Intensify", "chance": 60.0}));
    w["duviriCycle"]["choices"][0]["choices"] = json!(["Trinity"]);
    w["duviriCycle"]["choices"][1]["choices"] = json!([]);
    let mut needs_list = list;
    // Every variant is needed too, so picking any single one of them would show up below.
    needs_list.push(whole(INTENSIFY_EXPERT, "Intensify (Expert)", 1.0));
    needs_list.push(whole(TRINITY, "Trinity", 5.0));
    needs_list.push(whole(TRINITY_DUPLICATE, "Trinity (duplicate)", 5.0));
    assert_eq!(catalog().paths_named("Intensify").len(), 3);
    let feed = feed_with(&w, &fresh(), &Needs::new(needs_list), &relic_values());
    let text = texts(&kind(&feed, Kind::Bounty));
    assert!(!text.contains("Intensify"), "{text}");
    assert!(text.contains("Gara Chassis Blueprint"), "{text}");
    assert!(
        kind(&feed, Kind::Circuit).is_empty(),
        "Trinity is ambiguous"
    );
}

// ---- weekly and rotating ---------------------------------------------------------------------

#[test]
fn weekly_entries_appear_only_when_they_serve_the_goal() {
    let feed = feed(&world());
    let sortie = kind(&feed, Kind::Sortie);
    assert_eq!(sortie.len(), 1);
    assert!(
        sortie[0]
            .text
            .contains("Exilus Weapon Adapter Blueprint (4%)"),
        "{}",
        sortie[0].text
    );
    assert_eq!(sortie[0].expires_at, Some(NOW + 5 * 3600));
    let archon = kind(&feed, Kind::ArchonHunt);
    assert_eq!(archon.len(), 1);
    assert!(archon[0].text.contains("Archon Amar"), "{}", archon[0].text);
    let arbitration = kind(&feed, Kind::Arbitration);
    assert_eq!(arbitration.len(), 1);
    assert!(
        arbitration[0].text.contains("Casta (Ceres)"),
        "{}",
        arbitration[0].text
    );
    let teshin = kind(&feed, Kind::Teshin);
    assert_eq!(teshin.len(), 1);
    assert!(
        teshin[0]
            .text
            .contains("Umbra Forma Blueprint for 150 Steel Essence"),
        "{}",
        teshin[0].text
    );

    // The same worldstate with no needs from these sources: Python would still list the Steel
    // Path reward and the Archon Hunt; here nothing serves the goal, so nothing shows.
    let needs = Needs::new(
        need_list()
            .into_iter()
            .filter(|need| need.activities.is_empty() && need.path != UMBRA_FORMA_BP),
    );
    let feed = feed_with(&world(), &fresh(), &needs, &relic_values());
    for weekly in [
        Kind::Sortie,
        Kind::ArchonHunt,
        Kind::Arbitration,
        Kind::Teshin,
    ] {
        assert!(kind(&feed, weekly).is_empty(), "{weekly:?}");
    }
}

#[test]
fn expired_or_placeholder_weekly_sources_are_dropped() {
    let mut w = world();
    w["sortie"]["expiry"] = json!(iso(NOW - 1));
    w["archonHunt"]["expiry"] = json!(iso(NOW - 1));
    w["steelPath"]["expiry"] = json!(iso(NOW - 1));
    w["nightwave"]["expiry"] = json!(iso(NOW - 1));
    // warframestat's usual arbitration placeholder
    w["arbitration"] = json!({"node": "SolNode000", "type": "Unknown", "activation": "1970-01-01T00:00:00.000Z",
                              "expiry": "+275760-09-13T00:00:00.000Z", "expired": true});
    let feed = feed(&w);
    for weekly in [
        Kind::Sortie,
        Kind::ArchonHunt,
        Kind::Arbitration,
        Kind::Teshin,
    ] {
        assert!(kind(&feed, weekly).is_empty(), "{weekly:?}");
    }
}

// ---- fissures --------------------------------------------------------------------------------

fn fissure_world(fissures: Vec<Value>) -> Value {
    let mut w = world();
    w["fissures"] = Value::Array(fissures);
    w
}

#[test]
fn fissures_rank_by_relic_value_times_speed_and_omnia_wins_ties() {
    let w = fissure_world(vec![
        fissure("Axi", "Survival", "Axi Surv (Pluto)", 3600),
        fissure("Meso", "Capture", "Meso Cap (Mars)", 3600),
        fissure("Neo", "Extermination", "Neo Ext (Sedna)", 3600),
        fissure("Omnia", "Capture", "Omni Cap (Void)", 3600),
        fissure("Lith", "Capture", "Lith Cap (Earth)", 3600),
        fissure("Meso", "Capture", "Ending (Mars)", 100),
        fissure("Requiem", "Capture", "Req (Kuva Fortress)", 3600),
    ]);
    let feed = feed(&w);
    let fissures = kind(&feed, Kind::Fissure);
    let nodes: Vec<&str> = fissures
        .iter()
        .map(|e| e.short.rsplit(" · ").next().unwrap())
        .collect();
    // Omnia Capture and Meso Capture both score 0.75/1 min; Omnia wins the tie. Neo
    // Extermination (0.27/1.5 = 0.18) beats Axi Survival (0.64/5 = 0.128), which Python would
    // have picked first because Axi C5 heads its crack list. Lith and Requiem: no relic held.
    assert_eq!(nodes, ["Omni Cap", "Meso Cap", "Neo Ext"], "{fissures:?}");
    assert_eq!(fissures[0].short, "Omnia Capture · Omni Cap");
    assert!(
        fissures[0].text.contains("Omnia takes Lith to Axi"),
        "{}",
        fissures[0].text
    );
    assert!(
        fissures[0]
            .text
            .contains("Meso G5 (Intact, 75% for a part you need)"),
        "{}",
        fissures[0].text
    );
    assert_eq!(fissures[0].expires_at, Some(NOW + 3600));
    assert!(fissures[0].score > fissures[2].score);
}

#[test]
fn void_storms_and_steel_path_fissures_are_included() {
    let mut storm = fissure("Axi", "Skirmish", "Storm Node (Earth Proxima)", 3600);
    storm["isStorm"] = json!(true);
    let mut steel = fissure("Axi", "Capture", "Steel (Mars)", 3600);
    steel["isHard"] = json!(true);
    let normal = fissure("Axi", "Capture", "Normal (Mars)", 3600);
    let feed = feed(&fissure_world(vec![storm, steel, normal]));
    let fissures = kind(&feed, Kind::Fissure);
    let shorts: Vec<&str> = fissures.iter().map(|e| e.short.as_str()).collect();
    // A tie between the Steel Path and the normal Capture goes to the normal one.
    assert_eq!(
        shorts,
        [
            "Axi Capture · Normal",
            "Axi SP Capture · Steel",
            "Axi Storm Skirmish · Storm Node"
        ]
    );
    assert!(
        fissures[2].text.contains("Void Storm"),
        "{}",
        fissures[2].text
    );
    assert!(
        fissures[1].text.contains("Steel Path"),
        "{}",
        fissures[1].text
    );
}

#[test]
fn requiem_fissures_take_only_requiem_relics_and_omnia_never_does() {
    // DE: Omnia fissures accept Lith, Meso, Neo and Axi relics, not Requiem.
    let mut relics = relic_values();
    relics.push(RelicValue {
        name: "Requiem IV".to_owned(),
        refinement: "Intact".to_owned(),
        chance: 0.9,
        value: 0.9,
        parts: vec![format!("{R}TwinVipersWraithReceiver")],
    });
    let w = fissure_world(vec![
        fissure("Requiem", "Capture", "Req (Kuva Fortress)", 3600),
        fissure("Omnia", "Survival", "Omni Surv (Void)", 3600),
        fissure("Axi", "Survival", "Axi Surv (Pluto)", 3600),
    ]);
    let feed = feed_with(&w, &fresh(), &needs(), &relics);
    let fissures = kind(&feed, Kind::Fissure);
    assert_eq!(fissures.len(), 3);
    assert!(
        fissures[0].text.contains("Requiem IV"),
        "{}",
        fissures[0].text
    );
    // Omnia Survival is valued at the best Lith–Axi relic, Meso G5 (0.75), never Requiem IV.
    assert!(
        fissures[1].short.starts_with("Omnia"),
        "{}",
        fissures[1].short
    );
    assert!(fissures[1].text.contains("Meso G5"), "{}", fissures[1].text);
    assert!(
        fissures
            .iter()
            .filter(|f| f.short.starts_with("Omnia"))
            .all(|f| !f.text.contains("Requiem IV"))
    );

    // Holding only a Requiem relic: no Omnia fissure is recommended at all.
    let only_requiem = vec![relics.pop().unwrap()];
    let feed = feed_with(&w, &fresh(), &needs(), &only_requiem);
    let shorts: Vec<&str> = kind(&feed, Kind::Fissure)
        .iter()
        .map(|e| e.short.as_str())
        .collect();
    assert_eq!(shorts, ["Requiem Capture · Req"]);
}

#[test]
fn a_fissure_not_yet_open_is_not_recommended() {
    let mut upcoming = fissure("Meso", "Capture", "Later (Mars)", 3600);
    upcoming["activation"] = json!(iso(NOW + 600));
    let feed = feed(&fissure_world(vec![upcoming]));
    assert!(kind(&feed, Kind::Fissure).is_empty());
}

#[test]
fn no_relic_value_no_fissure() {
    let w = fissure_world(vec![fissure("Axi", "Capture", "X (Mars)", 3600)]);
    assert!(kind(&feed_with(&w, &fresh(), &needs(), &[]), Kind::Fissure).is_empty());
}

#[test]
fn speed_table() {
    assert_eq!(mission_minutes("Capture", false), 1.0);
    assert_eq!(mission_minutes("Survival", false), 5.0);
    assert_eq!(mission_minutes("Something New", false), 6.0);
    assert!(mission_minutes("Skirmish", true) > mission_minutes("Capture", false));
    assert!(mission_minutes("Something New", true) >= mission_minutes("Skirmish", true));
}

// ---- the whole feed --------------------------------------------------------------------------

#[test]
fn entries_are_ordered_by_kind_then_score_and_all_serve_the_goal() {
    let w = fissure_world(vec![fissure("Meso", "Capture", "Meso Cap (Mars)", 3600)]);
    let feed = feed(&w);
    let kinds: Vec<Kind> = feed.entries.iter().map(|e| e.kind).collect();
    assert_eq!(
        kinds,
        [
            Kind::Baro,
            Kind::Invasion,
            Kind::Invasion,
            Kind::Fissure,
            Kind::VarziaRelics,
            Kind::Circuit,
            Kind::Circuit,
            Kind::Darvo,
            Kind::VarziaItems,
            Kind::Bounty,
            Kind::Sortie,
            Kind::ArchonHunt,
            Kind::Arbitration,
            Kind::Teshin,
        ]
    );
    for entry in &feed.entries {
        assert!(!entry.paths.is_empty(), "{entry:?}");
        assert!(
            entry.paths.iter().all(|path| needs().get(path).is_some()),
            "{entry:?}"
        );
        assert!(entry.short.chars().count() <= 48, "{}", entry.short);
    }
}

/// With build resources among the needs, some invasion pays one almost every day. That is
/// worth a line and never the headline: an offer of nothing but resources comes after every
/// offer of a part or an item, whatever its kind.
#[test]
fn an_offer_of_only_a_resource_comes_after_every_offer_of_a_part() {
    let fieldron = "/Lotus/Types/Items/Research/EnergyComponent";
    let adaro = json!({"node": "Adaro (Sedna)", "completed": false, "completion": 56.97,
        "rewardTypes": ["fieldron"],
        "attacker": {"faction": "Corpus", "reward": {"countedItems": [
            {"uniqueName": fieldron, "type": "Fieldron", "count": 3}]}},
        "defender": {"faction": "Grineer", "reward": {"countedItems": []}}});
    let mut w = world();
    w["invasions"].as_array_mut().unwrap().insert(0, adaro);
    let fieldron_lines = |need: now_feed::Need| {
        let mut list = need_list();
        list.push(need);
        let feed = feed_with(&w, &fresh(), &Needs::new(list), &relic_values());
        let at: Vec<usize> = (0..feed.entries.len())
            .filter(|index| feed.entries[*index].text.contains("3 Fieldron"))
            .collect();
        (at, feed.entries.len())
    };
    // Adaro's and the fixture's own Fieldron invasion: the last two lines.
    let (at, len) = fieldron_lines(resource(fieldron, "Fieldron", 1.0));
    assert_eq!(at, [len - 2, len - 1]);
    // The same reward wanted as an item keeps its kind's place among the invasions.
    let (at, len) = fieldron_lines(whole(fieldron, "Fieldron", 1.0));
    assert!(
        at.iter().all(|index| *index < 5) && len > 6,
        "{at:?} of {len}"
    );
}

#[test]
fn nothing_needed_means_an_empty_feed() {
    let feed = feed_with(&world(), &fresh(), &Needs::default(), &[]);
    assert!(feed.entries.is_empty(), "{:?}", feed.entries);
    assert_eq!(feed.state, FreshnessState::Live);
}

#[test]
fn no_worldstate_is_unavailable_and_empty() {
    let feed = build_feed(
        &WorldState::default(),
        &Freshness::default(),
        &needs(),
        &relic_values(),
        &holdings(),
        &catalog(),
        NOW,
    );
    assert!(feed.entries.is_empty());
    assert_eq!(feed.state, FreshnessState::Unavailable);
}

#[test]
fn orbiter_line_counts_down_and_skips_what_has_ended() {
    let w = fissure_world(vec![fissure("Meso", "Capture", "Meso Cap (Mars)", 41 * 60)]);
    let feed = feed(&w);
    assert_eq!(
        feed.orbiter_line(NOW, 2),
        "Baro: Prisma Rifle (1d 0h) · Invasion Tamu: Twin Vipers Wraith Barrels"
    );
    // A day later Baro has left; the invasion has no end time and stays.
    let line = feed.orbiter_line(NOW + 86_400, 2);
    assert!(line.starts_with("Invasion Tamu"), "{line}");
    assert!(!line.contains("Baro"), "{line}");
    assert!(
        !line.contains("Meso Capture"),
        "the fissure has ended: {line}"
    );
}

#[test]
fn serialises_in_the_shape_the_frontend_reads() {
    let feed = feed(&world());
    let json = serde_json::to_value(&feed).unwrap();
    assert_eq!(json["state"], "live");
    assert_eq!(json["freshness"]["dataAt"], NOW - 60);
    let varzia = json["entries"]
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["kind"] == "varzia_relics")
        .expect("varzia entry");
    assert_eq!(varzia["expiresAt"], NOW + 30 * 86_400);
    assert!(varzia["paths"].is_array());
}

// ---- Nightwave: only Nora's permanent offerings ------------------------------------------

const NITAIN: &str = "/Lotus/Types/Items/MiscItems/Alertium";
const VAUBAN_CHASSIS: &str = "/Lotus/Types/Recipes/WarframeRecipes/TrapperChassisComponent";

#[test]
fn nightwave_matches_a_needed_permanent_offering_while_the_season_runs() {
    let mut list = need_list();
    list.push(whole(NITAIN, "Nitain Extract", 1.0));
    list.push(part(
        VAUBAN_CHASSIS,
        "Vauban Chassis",
        ("/Lotus/Powersuits/Trapper/Trapper", "Vauban"),
        1.0,
    ));
    let feed = feed_with(
        &world(),
        &fresh(),
        &Needs::new(list.clone()),
        &relic_values(),
    );
    let nightwave = kind(&feed, Kind::Nightwave);
    assert_eq!(nightwave.len(), 1, "{nightwave:?}");
    let entry = nightwave[0];
    // Nora's label, not the need's name: the quantity she sells, and a blueprint rather than
    // the built chassis the goal needs.
    assert_eq!(entry.short, "Nightwave: 5 Nitain Extract");
    assert!(
        entry.text.contains("5 Nitain Extract (15 Cred)"),
        "{}",
        entry.text
    );
    assert!(
        entry.text.contains("Vauban Chassis Blueprint (25 Cred)"),
        "{}",
        entry.text
    );
    assert_eq!(entry.expires_at, Some(NOW + 86_400), "the season's end");
    let mut paths = entry.paths.clone();
    paths.sort();
    assert_eq!(paths, [NITAIN, VAUBAN_CHASSIS]);

    // Season over: nothing.
    let mut w = world();
    w["nightwave"]["expiry"] = json!(iso(NOW - 1));
    assert!(
        kind(
            &feed_with(&w, &fresh(), &Needs::new(list), &relic_values()),
            Kind::Nightwave
        )
        .is_empty()
    );
}

#[test]
fn nightwave_ignores_needs_that_are_not_permanent_offerings() {
    // The default needs include a rotating-looking item and resources Nora does not sell.
    let mut list = need_list();
    list.push(whole(
        "/Lotus/Types/Items/MiscItems/Plastids",
        "Plastids",
        1.0,
    ));
    list.push(whole(
        "/Lotus/Upgrades/Mods/Aura/EnemyRadarAura",
        "Enemy Radar",
        1.0,
    ));
    let feed = feed_with(&world(), &fresh(), &Needs::new(list), &relic_values());
    assert!(kind(&feed, Kind::Nightwave).is_empty());
}
