//! Parity with `wf-overlay.py`'s `Director` (`tests/test_overlay.py`, `test_triggers.py`,
//! `test_review_fixes.DirectorFixes`) on the same fixtures and synthetic summary, plus the new O2
//! (best reward card) and O3 (next relic) cards.

use overlay_contexts::cards::{
    CardKind, Director, EQUIP_VIEW, FOUNDRY_SHOW, MISSION_SHOW, ORBITER_SHOW, ORBITER_WAIT,
    PartInfo, Plan, RewardCard, Surface, best_reward,
};
use overlay_contexts::eelog::{
    Era, Event, EventKind, Location, LogContext, Mission, MissionKind, PendingMission, Picker,
    ProjectedRelic, Refinement, State,
};

const CLIENT: &str = include_str!("fixtures/eelog_client_fissure.log");
const HOST_SYN: &str = include_str!("fixtures/eelog_host_fissure_synthetic.log");
const PICKER: &str = include_str!("fixtures/ee_picker.txt");

fn summary() -> Plan {
    serde_json::from_str(include_str!("fixtures/summary_overlay.json")).unwrap()
}

fn replay_with(text: &str, upto: f64, mut d: Director) -> (Director, State) {
    let mut ctx = LogContext::new();
    for line in text.split('\n') {
        if let Some(t) = line.split(' ').next().and_then(|h| h.parse::<f64>().ok())
            && t > upto
        {
            break;
        }
        for e in ctx.feed(line) {
            d.on_event(&e, ctx.state(), e.t);
        }
    }
    (d, ctx.state().clone())
}

fn replay(text: &str, upto: f64) -> (Director, State) {
    replay_with(text, upto, Director::new(summary(), None))
}

fn ev(kind: EventKind) -> Event {
    Event {
        kind,
        t: 0.0,
        wall: None,
        verified: true,
    }
}

fn picker_state(tier: Era) -> State {
    let mut mission = Mission::blank(MissionKind::Mission);
    mission.tier = Some(tier);
    mission.fissure = true;
    State {
        location: Location::Mission,
        picker: Some(Picker {
            since: 0.0,
            at: Location::Mission,
            timer: None,
            chosen: None,
        }),
        mission: Some(mission),
        ..State::default()
    }
}

fn equip(name: &str, refinement: Refinement) -> Event {
    ev(EventKind::RelicEquipped {
        name: name.to_owned(),
        era: Era::of_relic_name(name),
        refinement: Some(refinement),
        refined_now: false,
        cost: None,
        at: Location::Mission,
    })
}

fn picker_open() -> Event {
    ev(EventKind::PickerOpen {
        at: Location::Mission,
        trigger: "test",
    })
}

fn picker_close() -> Event {
    ev(EventKind::PickerClose {
        why: "test",
        chosen: None,
        open_s: 0.0,
    })
}

#[test]
fn omnia_mission_picker_offers_any_era_and_squad_line() {
    let (mut d, st) = replay(CLIENT, 2117.5);
    let c = d.card(&st, 2117.5).unwrap();
    assert_eq!((c.kind, c.surface), (CardKind::Picker, Surface::Right));
    assert!(c.title.contains("OMNIA"), "{}", c.title);
    let crack = c
        .rows
        .iter()
        .filter(|r| r.label == "CRACK" || r.label.is_empty())
        .count();
    assert_eq!(crack, 3);
    let t = c.text();
    assert!(t.contains("Axi C5"));
    assert!(t.contains("Neo N2")); // other eras allowed in Omnia
    assert!(!t.contains("Axi Z9"));
    let squad = c.row("SQUAD").unwrap().text();
    assert!(squad.contains("Lith C15"), "{squad}");
    assert!(squad.contains('★')); // Lith C15 drops a part we need
    assert!(squad.contains("4p client"), "{squad}");
}

#[test]
fn era_from_pending_mission_in_orbiter() {
    let (mut d, st) = replay(HOST_SYN, 151.5); // the host picks for \"Mot (Void) - Axi Fissure\"
    let c = d.card(&st, 151.5).unwrap();
    assert_eq!(c.kind, CardKind::Picker);
    assert!(c.title.contains("AXI FISSURE"));
    let t = c.text();
    assert!(!t.contains("Neo N2"));
    assert!(!t.contains("Meso G5"));
    assert!(t.contains("Axi C5"));
}

#[test]
fn requiem_only_and_any_era_labels() {
    let mut d = Director::new(summary(), None);
    let mut st = picker_state(Era::Requiem);
    let t = d.card(&st, 1.0).unwrap().text();
    assert!(t.contains("Requiem Eterna"));
    assert!(!t.contains("Axi C5"));
    st.mission = None;
    assert!(d.card(&st, 1.0).unwrap().title.contains("ANY ERA"));
}

#[test]
fn used_counter_until_inventory_sync() {
    let mut d = Director::new(summary(), None);
    let mut st = picker_state(Era::Neo);
    d.on_event(&picker_open(), &st, 0.0);
    assert!(d.card(&st, 1.0).unwrap().text().contains("Neo N2"));
    d.on_event(&equip("Neo N2", Refinement::Intact), &st, 2.0);
    st.picker = None;
    d.on_event(&picker_close(), &st, 3.0);
    st = picker_state(Era::Neo);
    d.on_event(&picker_open(), &st, 10.0);
    // Our only copy was used this mission.
    assert!(!d.card(&st, 11.0).unwrap().text().contains("Neo N2"));
    d.on_event(&ev(EventKind::InventorySync), &st, 12.0);
    assert!(d.card(&st, 13.0).unwrap().text().contains("Neo N2"));
}

#[test]
fn used_counter_kept_until_the_plan_shows_the_sync() {
    let mut plan = summary();
    plan.synced = Some(1000.0);
    let mut d = Director::new(plan.clone(), Some(1000.0));
    let mut st = picker_state(Era::Neo);
    d.on_event(&picker_open(), &st, 2000.0);
    d.on_event(&equip("Neo N2", Refinement::Intact), &st, 2001.0);
    st.picker = None;
    d.on_event(&picker_close(), &st, 2002.0);
    st = picker_state(Era::Neo);
    d.on_event(&ev(EventKind::InventorySync), &st, 2100.0);
    d.on_event(&picker_open(), &st, 2101.0);
    assert!(!d.card(&st, 2102.0).unwrap().text().contains("Neo N2"));
    d.set_plan(plan.clone(), Some(2125.0)); // a periodic run on the old snapshot
    assert!(!d.card(&st, 2126.0).unwrap().text().contains("Neo N2"));
    plan.synced = Some(2140.0); // written after the sync
    d.set_plan(plan, Some(2170.0));
    d.on_event(&picker_open(), &st, 2171.0);
    assert!(d.card(&st, 2172.0).unwrap().text().contains("Neo N2"));
}

#[test]
fn equip_shows_rewards_at_refinement_then_hides() {
    let mut d = Director::new(summary(), None);
    let st = picker_state(Era::Axi);
    d.on_event(&picker_open(), &st, 0.0);
    d.on_event(&equip("Axi K3", Refinement::Radiant), &st, 5.0);
    let c = d.card(&st, 6.0).unwrap();
    assert_eq!(c.kind, CardKind::Equipped);
    let t = c.text();
    for want in ["10%", "16.67%", "★", "12p", "45d"] {
        assert!(t.contains(want), "{want} in {t}");
    }
    assert!(d.card(&st, 5.0 + EQUIP_VIEW + 0.5).is_none());
}

#[test]
fn equipped_card_survives_a_fast_picker_close() {
    let mut d = Director::new(summary(), None);
    let mut st = picker_state(Era::Axi);
    d.on_event(&picker_open(), &st, 0.0);
    d.on_event(&equip("Axi K3", Refinement::Radiant), &st, 5.0);
    st.picker = None;
    d.on_event(&picker_close(), &st, 5.0); // the same poll as the confirm
    let c = d.card(&st, 5.9).unwrap();
    assert_eq!(c.kind, CardKind::Equipped);
    assert!(c.title.contains("RADIANT"));
    assert!(d.card(&st, 5.0 + EQUIP_VIEW + 0.1).is_none());
}

#[test]
fn radshare_and_refine_tips() {
    let mut plan = summary();
    plan.relics.retain(|r| r.base == "Axi K3");
    let mut d = Director::new(plan, None);
    let mut st = picker_state(Era::Axi);
    assert!(
        d.card(&st, 1.0)
            .unwrap()
            .row("TIP")
            .unwrap()
            .text()
            .contains("radshare")
    );
    st = picker_state(Era::Neo);
    d.set_plan(summary(), None);
    let tip = d.card(&st, 1.0).unwrap().row("TIP").unwrap().text();
    assert!(tip.contains("refine Neo N2 to Radiant"), "{tip}");
}

#[test]
fn squad_line_host_and_own_relic_excluded() {
    let mut d = Director::new(summary(), None);
    let mut st = picker_state(Era::Axi);
    st.squad_count = 4;
    st.is_host = Some(true);
    let p = "/Lotus/Types/Game/Projections/T4VoidProjectionLimboPrimeAPlatinum";
    st.round_relics = vec![
        ProjectedRelic::from_path(p).unwrap(),
        ProjectedRelic::from_path(&p.replace("LimboPrimeA", "CitrinePrimeA")).unwrap(),
    ];
    let squad = d.card(&st, 1.0).unwrap().row("SQUAD").unwrap().text();
    assert!(
        squad.contains("Axi K3") && squad.contains("Axi C8"),
        "{squad}"
    );
    assert!(squad.contains("4p host"));
    // Once we chose Axi K3 and its projection is ours, it leaves the squad line.
    d.on_event(&equip("Axi K3", Refinement::Radiant), &st, 2.0);
    st.relic = Some(overlay_contexts::eelog::EquippedRelic {
        name: "Axi K3".into(),
        era: Some(Era::Axi),
        refinement: Some(Refinement::Radiant),
        t: 2.0,
        refined_now: false,
        path: Some(p.into()),
        ref_known: true,
    });
    st.round_relics.truncate(1);
    // The equipped card replaces the picker; the squad line itself is empty.
    assert_eq!(d.card(&st, 2.5).unwrap().kind, CardKind::Equipped);
}

#[test]
fn unknown_relic_path_falls_back_to_tier() {
    let d = Director::new(Plan::default(), None);
    assert!(
        d.relic_name_known("/Lotus/Types/Game/Projections/T2VoidProjectionNopeBronze")
            .is_none()
    );
}

#[test]
fn markup_is_escaped() {
    let d = Director::new(summary(), None);
    let c = d.foundry_card(0.0).unwrap();
    let row = c.row("BUILD NOW").unwrap();
    assert!(row.markup().contains("Sun &amp; Moon"));
    assert!(row.text().contains("Sun & Moon"));
}

#[test]
fn loading_card_client() {
    let (mut d, st) = replay(CLIENT, 905.8);
    let c = d.card(&st, 905.8).unwrap();
    assert_eq!(c.kind, CardKind::Loading);
    let mission = c.row("MISSION").unwrap().text();
    assert!(
        mission.contains("Survival") && mission.contains("Orokin"),
        "{mission}"
    );
    assert!(
        c.row("RELIC")
            .unwrap()
            .text()
            .contains("Kronen Prime Blade")
    );
    assert!(c.row("SQUAD").unwrap().text().contains("client"));
    assert!(c.rows.len() <= 4);
}

#[test]
fn loading_card_host_and_home() {
    let (mut d, st) = replay(HOST_SYN, 165.5);
    let c = d.card(&st, 165.5).unwrap();
    assert_eq!(c.kind, CardKind::Loading);
    assert!(c.row("SQUAD").unwrap().text().contains("you host"));
    let (mut d, st) = replay(HOST_SYN, 601.7); // loading back to the orbiter: no card
    assert!(d.card(&st, 601.7).is_none());
}

#[test]
fn countdown_shows_loading_card_in_orbiter() {
    let (mut d, st) = replay(CLIENT, 896.0);
    assert_eq!(d.card(&st, 896.0).unwrap().kind, CardKind::Loading);
}

#[test]
fn mission_panel_left_only_when_actionable() {
    let (mut d, st) = replay(CLIENT, 926.5);
    let c = d.card(&st, 926.5).unwrap();
    assert_eq!((c.surface, c.kind), (Surface::Left, CardKind::Mission));
    assert!(c.text().contains("Kronen Prime Blade"));
    assert_eq!(c.row("").unwrap().text(), "collect reactant to open it");
    assert!(d.card(&st, 926.5 + MISSION_SHOW + 1.0).is_none());
    let mut plan = summary();
    plan.parts.get_mut("Kronen Prime Blade").unwrap().need = false;
    plan.need_relics.remove("Axi K3");
    let (mut d, st) = replay_with(CLIENT, 926.5, Director::new(plan, None));
    assert!(d.card(&st, 926.5).is_none());
}

#[test]
fn cinematic_and_reward_screen_hide() {
    let (mut d, st) = replay(CLIENT, 925.7); // LotusCinematicInputFilter at 925.643
    assert!(d.card(&st, 925.7).is_none());
    let (mut d, st) = replay(CLIENT, 1580.0); // reward screen open, cards unknown
    assert_eq!(st.context(), overlay_contexts::eelog::Context::RewardScreen);
    // No reward pick without cards. Unlike the Python overlay, which shows nothing here, the
    // screen may name the relic to crack next: the picker's own line arrives too late.
    assert!(
        d.card(&st, 1580.0)
            .is_none_or(|card| card.kind == CardKind::Next)
    );
}

#[test]
fn orbiter_card_after_sync_waits_for_a_fresh_plan() {
    let mut d = Director::new(summary(), Some(0.0));
    let st = State {
        location: Location::Orbiter,
        ..State::default()
    };
    d.on_event(&ev(EventKind::InventorySync), &st, 2000.0);
    assert!(d.card(&st, 2001.0).is_none()); // the plan is older than the sync
    let mut plan = summary();
    plan.synced = Some(2010.0);
    d.set_plan(plan, Some(2030.0));
    let c = d.card(&st, 2031.0).unwrap();
    assert_eq!(c.kind, CardKind::Orbiter);
    assert!(c.rows.len() <= 4);
    assert!(c.row("SESSION").is_some());
    assert!(d.card(&st, 2031.0 + ORBITER_SHOW + 1.0).is_none());
    assert!(d.card(&st, 2100.0).is_none()); // once per sync
}

#[test]
fn orbiter_card_falls_back_when_the_planner_is_slow() {
    let mut d = Director::new(summary(), Some(0.0));
    let st = State {
        location: Location::Orbiter,
        ..State::default()
    };
    d.on_event(&ev(EventKind::InventorySync), &st, 5000.0);
    assert!(d.card(&st, 5000.0 + ORBITER_WAIT - 1.0).is_none());
    assert_eq!(
        d.card(&st, 5000.0 + ORBITER_WAIT + 1.0).unwrap().kind,
        CardKind::Orbiter
    );
}

#[test]
fn orbiter_now_line_counts_f8_entries_down_locally() {
    let mut plan = summary();
    plan.now = serde_json::from_str(
        r#"[{"short": "Axi Survival fissure", "expiresAt": 10000, "kind": "fissure"},
            {"short": "Baro: Primed Chamber", "expires": 300000},
            {"short": "", "expires": 300000},
            {"short": "gone", "expires": 100}]"#,
    )
    .unwrap();
    let d = Director::new(plan, None);
    assert_eq!(
        d.now_line(10000.0 - 41.0 * 60.0 - 30.0, 2).as_deref(),
        Some("Axi Survival fissure (41m) · Baro: Primed Chamber (3d 9h)")
    );
    // Expired entries drop out; without F8 entries the planner's `today` lines show.
    assert_eq!(
        d.now_line(20000.0, 2).as_deref(),
        Some("Baro: Primed Chamber (3d 5h)")
    );
    // Every F8 entry expired: no NOW line, not the older `today` text.
    assert_eq!(d.now_line(400_000.0, 2), None);
    // F8 gave no entries at all: still nothing; only a plan without `now` reads `today`.
    let plan: Plan =
        serde_json::from_str(r#"{"now": [], "today": ["expired legacy fissure"]}"#).unwrap();
    assert_eq!(Director::new(plan, None).now_line(0.0, 2), None);
    let plan: Plan = serde_json::from_str(r#"{"today": ["legacy fissure"]}"#).unwrap();
    assert_eq!(
        Director::new(plan, None).now_line(0.0, 2).as_deref(),
        Some("legacy fissure")
    );
    let d = Director::new(summary(), None);
    assert_eq!(
        d.now_line(0.0, 2).as_deref(),
        Some("Varzia relics: Meso E8 · Omnia (any relic) Survival · Circulus")
    );
}

#[test]
fn foundry_card_timed() {
    let (mut d, st) = replay(CLIENT, 760.95);
    assert_eq!(d.card(&st, 761.0).unwrap().kind, CardKind::Foundry);
    assert!(d.card(&st, 760.913 + FOUNDRY_SHOW + 1.0).is_none());
}

#[test]
fn foundry_card_ends_when_the_foundry_closes() {
    // Foundry open, then another screen (TopMenu) takes focus in the Orbiter: the Foundry card
    // goes at once instead of running out FOUNDRY_SHOW.
    let mut d = Director::new(summary(), None);
    let st = State {
        location: Location::Orbiter,
        ..State::default()
    };
    d.on_event(&ev(EventKind::FoundryOpen), &st, 10.0);
    assert_eq!(d.card(&st, 11.0).unwrap().kind, CardKind::Foundry);
    d.on_event(&ev(EventKind::FoundryClose { why: "screen" }), &st, 12.0);
    assert_ne!(d.card(&st, 13.0).map(|c| c.kind), Some(CardKind::Foundry));
}

#[test]
fn without_a_plan_the_cards_claim_nothing() {
    let mut d = Director::default();
    let st = picker_state(Era::Axi);
    let c = d.card(&st, 1.0).unwrap();
    assert_eq!(c.kind, CardKind::Picker);
    let t = c.text();
    assert!(!t.contains("none of your"), "{t}");
    assert!(t.contains("no plan loaded"), "{t}");
    // A loaded plan that holds nothing for the era says so.
    let mut d = Director::new(Plan::default(), None);
    assert!(
        d.card(&st, 1.0)
            .unwrap()
            .text()
            .contains("none of your Axi relics")
    );
    // Unloading the plan makes it unknown again.
    d.clear_plan();
    assert!(d.card(&st, 1.0).unwrap().text().contains("no plan loaded"));
    // The equipped relic's needs are unknown too, not "nothing you need".
    d.on_event(&equip("Axi C5", Refinement::Intact), &st, 2.0);
    let t = d.card(&st, 2.5).unwrap().text();
    assert!(!t.contains("nothing you need"), "{t}");
}

const RECIPES: &str = "/Lotus/Types/Recipes";

fn card(name: &str, paths: &[&str]) -> RewardCard {
    RewardCard::resolved(
        name,
        paths.iter().map(|p| format!("{RECIPES}{p}")).collect(),
    )
}

/// The overlay summary with catalog paths on every part O2 tests use.
fn o2_plan() -> Plan {
    let mut plan = summary();
    plan.parts.get_mut("Akstiletto Prime Barrel").unwrap().ids = vec![format!(
        "{RECIPES}/Weapons/WeaponParts/AkstilettoPrimeBarrel"
    )];
    plan
}

fn o2_cards() -> Vec<RewardCard> {
    vec![
        card("Forma Blueprint", &["/Components/FormaBlueprint"]),
        // 9p, not needed
        card(
            "Trinity Prime Systems Blueprint",
            &["/WarframeRecipes/TrinityPrimeSystemsBlueprint"],
        ),
        // needed, 14p
        card(
            "Akstiletto Prime Barrel",
            &["/Weapons/WeaponParts/AkstilettoPrimeBarrel"],
        ),
        // needed, last part, 12p
        card(
            "Kronen Prime Blade",
            &["/Weapons/WeaponParts/KronenPrimeBlade"],
        ),
    ]
}

#[test]
fn o2_best_reward_card_for_the_goal() {
    let plan = o2_plan();
    let cards = o2_cards();
    assert_eq!(best_reward(&plan, &cards), Some(3)); // the last part beats more platinum
    assert_eq!(best_reward(&plan, &cards[..3]), Some(2)); // needed beats more valuable
    assert_eq!(best_reward(&plan, &cards[..2]), Some(1)); // nothing needed: platinum
    assert_eq!(best_reward(&plan, &cards[..1]), None); // unknown to the plan

    let (mut d, st) = replay_with(CLIENT, 1580.0, Director::new(plan, None));
    d.set_reward_cards(cards, 1580.0);
    let c = d.card(&st, 1580.0).unwrap();
    assert_eq!(c.kind, CardKind::Reward);
    assert_eq!(c.title, "REWARD · CARD 4 OF 4");
    let take = c.row("TAKE").unwrap().text();
    assert!(take.starts_with("★ Kronen Prime Blade"), "{take}");
    assert!(take.contains("last part"));
    assert!(
        c.row("ALSO")
            .unwrap()
            .text()
            .contains("Akstiletto Prime Barrel")
    );
}

/// One publication per reward screen: kept when it comes before the screen's open line is read,
/// dropped at the close, and never shown on the next screen.
#[test]
fn o2_publication_lives_for_its_screen_only() {
    let plan = o2_plan();
    let mission = State {
        location: Location::Mission,
        ..State::default()
    };
    let (_, screen) = replay(CLIENT, 1580.0);
    assert_eq!(
        screen.context(),
        overlay_contexts::eelog::Context::RewardScreen
    );
    let mut d = Director::new(plan, None);
    // Published just before the worker reads the open line.
    d.set_reward_cards(o2_cards(), 100.0);
    d.on_event(&ev(EventKind::RewardScreenOpen), &screen, 101.0);
    assert_eq!(d.card(&screen, 101.5).unwrap().kind, CardKind::Reward);
    d.on_event(
        &ev(EventKind::RewardScreenClose {
            cards: 4,
            forced: false,
        }),
        &mission,
        110.0,
    );
    // The next round's screen, before its own publication: no card from the last round.
    d.on_event(&ev(EventKind::RewardScreenOpen), &screen, 400.0);
    assert!(
        d.card(&screen, 400.5)
            .is_none_or(|card| card.kind == CardKind::Next)
    );
    // A publication whose screen never showed (or whose close was missed) expires.
    let mut d = Director::new(o2_plan(), None);
    d.set_reward_cards(o2_cards(), 100.0);
    d.card(
        &mission,
        100.0 + overlay_contexts::cards::REWARD_CARDS_HOLD + 1.0,
    );
    d.on_event(&ev(EventKind::RewardScreenOpen), &screen, 300.0);
    assert!(
        d.card(&screen, 300.5)
            .is_none_or(|card| card.kind == CardKind::Next)
    );
    // The log read silently ends on the screen: the publication made during it stays.
    let mut d = Director::new(o2_plan(), None);
    d.set_reward_cards(o2_cards(), 100.0);
    d.restored(&screen, 102.0);
    assert_eq!(d.card(&screen, 102.0).unwrap().kind, CardKind::Reward);
    // ... or before it, when the screen opens in lines appended during the restore: kept for
    // the open that arrives live next.
    let mut d = Director::new(o2_plan(), None);
    d.set_reward_cards(o2_cards(), 100.0);
    d.restored(&mission, 103.0);
    d.on_event(&ev(EventKind::RewardScreenOpen), &screen, 104.0);
    assert_eq!(d.card(&screen, 104.0).unwrap().kind, CardKind::Reward);
}

#[test]
fn o2_joins_on_catalog_paths_not_display_names() {
    let mut plan = summary();
    // The plan's name for the part differs from the card's; both of its ids are listed.
    plan.parts.insert(
        "Baruuk Prime Systems Blueprint".to_owned(),
        PartInfo {
            need: true,
            plat: Some(20.0),
            ids: vec![
                format!("{RECIPES}/WarframeRecipes/BaruukPrimeSystemsComponent"),
                format!("{RECIPES}/WarframeRecipes/BaruukPrimeSystemsBlueprint"),
            ],
            ..PartInfo::default()
        },
    );
    // The card's name resolves to the Component path only: the alias still joins.
    let cards = vec![
        card(
            "Trinity Prime Systems Blueprint",
            &["/WarframeRecipes/TrinityPrimeSystemsBlueprint"],
        ),
        card(
            "Baruuk Prime Systems",
            &["/WarframeRecipes/BaruukPrimeSystemsComponent"],
        ),
    ];
    assert_eq!(best_reward(&plan, &cards), Some(1));
    // A display name that equals a plan key but has no catalog path is not joined by name.
    let by_name_only = vec![
        card("Kronen Prime Blade", &[]),
        card(
            "Trinity Prime Systems Blueprint",
            &["/WarframeRecipes/TrinityPrimeSystemsBlueprint"],
        ),
    ];
    assert_eq!(best_reward(&plan, &by_name_only), Some(1));
    // Screen order breaks ties: the first of two equal cards wins.
    let twice = vec![cards[1].clone(), cards[1].clone()];
    assert_eq!(best_reward(&plan, &twice), Some(0));
}

#[test]
fn o2_ambiguous_names_stay_unknown() {
    let plan = o2_plan();
    // One name, two different parts in the catalog: no paths, so not joined.
    let ambiguous = card(
        "Kronen Prime Blade",
        &[
            "/Weapons/WeaponParts/KronenPrimeBlade",
            "/Weapons/WeaponParts/AkstilettoPrimeBarrel",
        ],
    );
    assert!(ambiguous.paths.is_empty());
    assert_eq!(best_reward(&plan, &[ambiguous]), None);
    // A part and its blueprint sibling are one part, not ambiguous.
    let alias = card(
        "Trinity Prime Systems",
        &[
            "/WarframeRecipes/TrinityPrimeSystemsComponent",
            "/WarframeRecipes/TrinityPrimeSystemsBlueprint",
        ],
    );
    assert_eq!(alias.paths.len(), 2);
    assert_eq!(best_reward(&plan, &[alias]), Some(0));
    // Paths matching two plan parts leave the card unknown too.
    let mut plan = plan;
    plan.parts.get_mut("Corinth Prime Barrel").unwrap().ids =
        vec![format!("{RECIPES}/Weapons/WeaponParts/KronenPrimeBlade")];
    let kronen = card(
        "Kronen Prime Blade",
        &["/Weapons/WeaponParts/KronenPrimeBlade"],
    );
    assert_eq!(best_reward(&plan, &[kronen]), None);
}

#[test]
fn o3_next_relic_after_the_reward_screen() {
    // Host fissure: the reward screen closes at 510.404 and no picker follows (extraction).
    let close_t = 510.404;
    let (mut d, st) = replay(HOST_SYN, close_t + 0.5);
    let c = d.card(&st, close_t + 1.0).unwrap();
    assert_eq!(c.kind, CardKind::Next);
    assert_eq!(c.title, "NEXT RELIC · AXI");
    let next = c.row("NEXT").unwrap().text();
    assert!(next.starts_with("Axi C5"), "{next}");
    assert!(!c.text().contains("Neo N2")); // same era only
    let (mut d, st) = replay(HOST_SYN, 602.0);
    assert!(d.card(&st, 602.0).is_none()); // extraction ends the handoff without a picker
    // In endless the picker reopens 0.1 s after the screen (1236.181 -> 1236.281): its card,
    // which ranks the next relic too, takes over at once.
    let (mut d, st) = replay(CLIENT, 1236.5);
    assert_eq!(d.card(&st, 1236.5).unwrap().kind, CardKind::Picker);
}

#[test]
fn endless_next_relic_stays_at_the_picker_edge_until_equip() {
    // Replay one client's real reward, picker and equip lines on the overlay clock. Retiming
    // their arrival (not their embedded timestamps) models buffered EE.log writes. Use the
    // fixture's interim results screen as one possible intermediate context, not as a claim
    // about what happened in the reported live run.
    for (results, picker_at) in [(true, 17), (false, 29)] {
        let mut log = LogContext::new();
        let mut d = Director::new(o2_plan(), None);
        for line in CLIENT.lines().take_while(|l| !l.starts_with("1570.296 ")) {
            for event in log.feed(line) {
                d.on_event(&event, log.state(), 4900.0);
            }
        }
        let mut samples = Vec::new();
        for second in 0..=picker_at + 9 {
            let now = 5000.0 + f64::from(second);
            let lines: &[&str] = match second {
                0 => &["1570.296 "], // reward opens, OCR has not read it yet
                9 if results => &[
                    "1590.621 ",
                    "1477.709 Script [Info]: EndOfMatch.lua: Initialize",
                ],
                9 => &["1590.621 "],
                s if s == picker_at => &["1590.672 "],
                s if s == picker_at + 9 => &["1595.754 ", "1596.571 "],
                _ => &[],
            };
            for line in CLIENT
                .lines()
                .filter(|l| lines.iter().any(|p| l.starts_with(p)))
            {
                for event in log.feed(line) {
                    d.on_event(&event, log.state(), now);
                }
            }
            samples.push(d.card(log.state(), now));
            if second == 8 {
                // The old card changed slots just after eight seconds, before the gap.
                assert_eq!(
                    d.card(log.state(), now + 0.5).unwrap().surface,
                    Surface::Right
                );
            }
        }
        let missing: Vec<_> = samples[..picker_at as usize + 9]
            .iter()
            .enumerate()
            .filter_map(|(second, card)| card.is_none().then_some(second))
            .collect();
        assert!(
            missing.is_empty(),
            "results={results}: missing at seconds {missing:?}"
        );
        for (second, card) in samples[..picker_at as usize + 9].iter().enumerate() {
            let card = card.as_ref().unwrap();
            assert_eq!(card.surface, Surface::Right, "second {second}");
            let label = if second < picker_at as usize {
                "NEXT"
            } else {
                "CRACK"
            };
            assert!(
                card.row(label).unwrap().text().starts_with("Axi C5"),
                "second {second}: {}",
                card.text()
            );
        }
        assert_eq!(
            samples.last().unwrap().as_ref().unwrap().kind,
            CardKind::Equipped
        );
    }
}

#[test]
fn equipped_card_gives_way_to_countdown() {
    let mut d = Director::new(summary(), None);
    let mut st = State {
        location: Location::Orbiter,
        picker: Some(Picker {
            since: 0.0,
            at: Location::Orbiter,
            timer: None,
            chosen: None,
        }),
        pending_mission: Some(PendingMission {
            display: Some("Mot (Void) - Axi Fissure".into()),
            node: Some("SolNode405".into()),
            ..PendingMission::default()
        }),
        ..State::default()
    };
    d.on_event(&equip("Axi K3", Refinement::Radiant), &st, 5.0);
    st.picker = None;
    d.on_event(&picker_close(), &st, 5.1);
    assert_eq!(d.card(&st, 6.0).unwrap().kind, CardKind::Equipped);
    st.countdown = Some(5);
    d.on_event(&ev(EventKind::Countdown { n: 5 }), &st, 7.0);
    assert_eq!(d.card(&st, 7.5).unwrap().kind, CardKind::Loading);
}

// --- test_triggers.py: picker windows replayed one poll per second -----------------------

fn per_poll() -> Vec<(f64, Option<CardKind>)> {
    let plan: Plan = serde_json::from_str(include_str!("fixtures/summary_triggers.json")).unwrap();
    let mut ctx = LogContext::new();
    let mut d = Director::new(plan, None);
    let mut chunks: std::collections::BTreeMap<i64, Vec<&str>> = Default::default();
    for line in PICKER.split('\n') {
        let line = line.trim_end_matches('\r');
        let Some(t) = line.split(' ').next().and_then(|h| h.parse::<f64>().ok()) else {
            continue;
        };
        chunks.entry(t as i64).or_default().push(line);
    }
    let mut out = Vec::new();
    for (sec, lines) in chunks {
        for line in lines {
            for e in ctx.feed(line) {
                d.on_event(&e, ctx.state(), e.t);
            }
        }
        let now = sec as f64 + 0.999;
        out.push((now, d.card(ctx.state(), now).map(|c| c.kind)));
    }
    out
}

fn kind_at(samples: &[(f64, Option<CardKind>)], t: f64) -> Option<CardKind> {
    samples
        .iter()
        .take_while(|(now, _)| *now <= t)
        .last()
        .and_then(|(_, k)| *k)
}

fn assert_hidden(samples: &[(f64, Option<CardKind>)], lo: f64, hi: f64) {
    let bad: Vec<_> = samples
        .iter()
        .filter(|(t, k)| {
            *t >= lo && *t < hi && matches!(k, Some(CardKind::Picker | CardKind::Equipped))
        })
        .collect();
    assert!(
        bad.is_empty(),
        "picker card visible in [{lo}, {hi}): {bad:?}"
    );
}

#[test]
fn picker_windows_per_poll() {
    let s = per_poll();
    // Endless round 2104: open, \"equip Axi A1\" confirmed at 2122.581, closed at 2124.379.
    assert_eq!(kind_at(&s, 2105.5), Some(CardKind::Picker));
    assert_eq!(kind_at(&s, 2121.9), Some(CardKind::Picker));
    assert_eq!(kind_at(&s, 2123.5), Some(CardKind::Equipped));
    assert_hidden(&s, 2122.581 + EQUIP_VIEW, 2752.0);
    // Round 1599: refine-and-equip confirmed at 1596.571.
    assert_eq!(kind_at(&s, 1591.5), Some(CardKind::Picker));
    assert_eq!(kind_at(&s, 1597.5), Some(CardKind::Equipped));
    assert_hidden(&s, 1596.571 + EQUIP_VIEW, 1791.0);
    // Round 1805: refine, then equip [RADIANT] at 1800.591.
    assert_eq!(kind_at(&s, 1792.5), Some(CardKind::Picker));
    assert_eq!(kind_at(&s, 1801.5), Some(CardKind::Equipped));
    assert_hidden(&s, 1800.591 + EQUIP_VIEW, 2104.0);
    // Orbiter: the input filter blip 3 ms before the picker takes focus is not a close.
    for t in [885.5, 886.5, 888.5, 889.5] {
        assert_eq!(kind_at(&s, t), Some(CardKind::Picker), "{t}");
    }
    assert_eq!(kind_at(&s, 890.999), Some(CardKind::Equipped));
    assert_hidden(&s, 890.323 + EQUIP_VIEW, 924.0);
}

#[test]
fn picker_card_never_outlives_the_picker() {
    let mut start = None;
    for (t, k) in per_poll() {
        if matches!(k, Some(CardKind::Picker | CardKind::Equipped)) {
            let s = *start.get_or_insert(t);
            assert!(t - s < 30.0, "{t}");
        } else {
            start = None;
        }
    }
}
