//! The planner's real outputs as the overlay's plan: F5's relic plan and wants (from F7's
//! `plan_inputs`).
//! Expected values are written out from the inputs below, not taken from the adapter.

use std::collections::HashMap;

use completion::{SetProgress, State as SetState};
use overlay_contexts::adapt::{PlannerInput, plan_from};
use overlay_contexts::cards::{
    CardKind, Director, REWARD_ON_SCREEN, REWARD_UNREAD_ON_SCREEN, RewardCard, Surface,
};
use overlay_contexts::eelog::{
    Era, EventKind, Location, Mission, MissionKind, Picker, Refinement, RewardPhase, RewardScreen,
    State,
};
use relic_planner::{Goal, NeededItem, NeededPart, Relic, Reward, Scoring, Wants};

const PROJ: &str = "/Lotus/Types/Game/Projections";
const PARTS: &str = "/Lotus/Types/Recipes/Weapons/WeaponParts";

fn reward(name: &str, path: Option<&str>, chances: [f64; 4]) -> Reward {
    Reward {
        path: path.map(|p| format!("{PARTS}/{p}")),
        name: name.to_owned(),
        chances,
    }
}

/// Axi K1 drops the Kronen blade (the last part of Kronen Prime) and Forma; Neo N2, not held,
/// drops the Akstiletto barrel (one of two missing parts).
fn relics() -> Vec<Relic> {
    vec![
        Relic {
            path: format!("{PROJ}/T4VoidProjectionKronenPrimeABronze"),
            name: "Axi K1".to_owned(),
            vaulted: false,
            rewards: vec![
                reward(
                    "Kronen Prime Blade",
                    Some("KronenPrimeBlade"),
                    [2.0, 4.0, 6.0, 10.0],
                ),
                reward("Forma Blueprint", None, [25.33, 23.33, 20.0, 16.67]),
                reward(
                    "Lex Prime Barrel",
                    Some("LexPrimeBarrel"),
                    [25.33, 23.33, 20.0, 16.67],
                ),
            ],
            locations: Vec::new(),
        },
        Relic {
            path: format!("{PROJ}/T3VoidProjectionAkstilettoPrimeBBronze"),
            name: "Neo N2".to_owned(),
            vaulted: false,
            rewards: vec![reward(
                "Akstiletto Prime Barrel",
                Some("AkstilettoPrimeBarrel"),
                [11.0, 13.0, 17.0, 20.0],
            )],
            locations: Vec::new(),
        },
    ]
}

fn part(path: &str) -> NeededPart {
    NeededPart {
        path: format!("{PARTS}/{path}"),
        held_as: vec![format!("{PARTS}/{path}")],
        copies: 1,
    }
}

fn wants(relics: &[Relic]) -> Wants {
    let needs = vec![
        NeededItem {
            path: "/Lotus/Weapons/Tenno/Melee/KronenPrime".to_owned(),
            kind: "Melee".to_owned(),
            started: true,
            missing: vec![part("KronenPrimeBlade")],
        },
        NeededItem {
            path: "/Lotus/Weapons/Tenno/Pistols/AkstilettoPrime".to_owned(),
            kind: "Secondary".to_owned(),
            started: false,
            missing: vec![part("AkstilettoPrimeBarrel"), part("AkstilettoPrimeLink")],
        },
    ];
    Wants::new(
        &needs,
        &Goal::Completion,
        Scoring::Chance,
        &HashMap::new(),
        relics,
    )
}

fn prices() -> HashMap<String, f64> {
    HashMap::from([
        (format!("{PARTS}/KronenPrimeBlade"), 12.0),
        (format!("{PARTS}/LexPrimeBarrel"), 30.0),
    ])
}

fn plan() -> overlay_contexts::cards::Plan {
    let relics = relics();
    let wants = wants(&relics);
    let held = HashMap::from([(relics[0].path.clone(), [2, 0, 0, 1])]);
    let relic_plan = relic_planner::plan(&relics, &wants, &held, Some(150), &prices());
    plan_from(&PlannerInput {
        relics: &relics,
        plan: &relic_plan,
        wants: &wants,
        prices: &prices(),
        synced: Some(500.0),
        sets: &[],
    })
}

fn set(name: &str, state: SetState, missing: &[&str]) -> SetProgress {
    SetProgress {
        path: format!("/Lotus/Weapons/{}", name.replace(' ', "")),
        name: name.to_owned(),
        category: "Primary".to_owned(),
        gear: completion::Gear::Primary,
        prime: true,
        vaulted: false,
        relic_status: None,
        mastery_rank: None,
        state,
        started: state == SetState::SomeParts,
        progress: if state == SetState::NotStarted {
            0.0
        } else {
            1.0
        },
        parts_held: 1,
        parts_needed: 1 + missing.len() as u32,
        missing_parts: Vec::new(),
        missing_leaves: missing
            .iter()
            .map(|part| completion::MissingPart {
                path: format!("{PARTS}/{}", part.replace(' ', "")),
                name: (*part).to_owned(),
                held_as: Vec::new(),
                held: 0,
                needed: 1,
                sub_of: None,
            })
            .collect(),
        missing_resources: Vec::new(),
        build_resources: Vec::new(),
        credits_needed: 15_000,
        credits_short: Some(0),
        blueprint: None,
        to_build: Vec::new(),
        awaiting: Vec::new(),
    }
}

fn plan_with(sets: &[SetProgress]) -> overlay_contexts::cards::Plan {
    let relics = relics();
    let wants = wants(&relics);
    let held = HashMap::from([(relics[0].path.clone(), [2, 0, 0, 1])]);
    let relic_plan = relic_planner::plan(&relics, &wants, &held, Some(150), &prices());
    plan_from(&PlannerInput {
        relics: &relics,
        plan: &relic_plan,
        wants: &wants,
        prices: &prices(),
        synced: Some(500.0),
        sets,
    })
}

#[test]
fn sets_with_every_part_held_split_by_whether_they_can_be_built_now() {
    let mut cells_short = set("Paris Prime", SetState::AllParts, &[]);
    cells_short.build_resources = vec![completion::ResourceCount {
        path: "/Lotus/Types/Items/MiscItems/OrokinCell".to_owned(),
        name: "Orokin Cell".to_owned(),
        held: 2,
        needed: 5,
    }];
    let mut cells_held = set("Lex Prime", SetState::AllParts, &[]);
    cells_held.build_resources = vec![completion::ResourceCount {
        path: "/Lotus/Types/Items/MiscItems/OrokinCell".to_owned(),
        name: "Orokin Cell".to_owned(),
        held: 5,
        needed: 5,
    }];
    let mut credits_short = set("Braton Prime", SetState::AllParts, &[]);
    credits_short.credits_short = Some(9_000);
    let plan = plan_with(&[
        cells_short,
        cells_held,
        credits_short,
        set("Burston Prime", SetState::AllParts, &[]),
        set("Fang Prime", SetState::Building, &[]),
        set("Bronco Prime", SetState::Built, &[]),
        set("Akbronco Prime", SetState::Mastered, &[]),
        set("Kronen Prime", SetState::SomeParts, &["Kronen Prime Blade"]),
    ]);
    assert_eq!(plan.ready_now, ["Burston Prime", "Lex Prime"]);
    assert_eq!(plan.ready_blocked, ["Braton Prime", "Paris Prime"]);
    // Built and not mastered: bring it along to level.
    assert_eq!(plan.level, ["Bronco Prime"]);
}

#[test]
fn the_closest_started_sets_name_each_missing_part_and_where_it_comes_from() {
    let plan = plan_with(&[
        set("Kronen Prime", SetState::SomeParts, &["Kronen Prime Blade"]),
        set(
            "Akstiletto Prime",
            SetState::SomeParts,
            &["Akstiletto Prime Barrel", "Akstiletto Prime Link"],
        ),
        set("Lex Prime", SetState::NotStarted, &["Lex Prime Barrel"]),
        set("Soma Prime", SetState::SomeParts, &["Soma Prime Stock"]),
        set("Tigris Prime", SetState::SomeParts, &["Tigris Prime Stock"]),
    ]);
    let names: Vec<&str> = plan.closest.iter().map(|c| c.name.as_str()).collect();
    // The report's order, started sets only, three at most.
    assert_eq!(names, ["Kronen Prime", "Akstiletto Prime", "Soma Prime"]);
    // The set's own name is left off its parts.
    assert_eq!(plan.closest[0].missing, ["Blade"]);
    // Axi K1 is held; Neo N2 is not held but still drops; nothing drops the link.
    assert_eq!(plan.closest[0].via, [Some("Axi K1".to_owned())]);
    assert_eq!(plan.closest[1].missing, ["Barrel", "Link"]);
    assert_eq!(
        plan.closest[1].via,
        [Some("Neo N2".to_owned()), Some("trade".to_owned())]
    );
}

#[test]
fn held_relics_rank_with_their_needed_chance_in_percent() {
    let plan = plan();
    assert_eq!(plan.synced, Some(500.0));
    assert_eq!(
        plan.relics.len(),
        1,
        "only held relics that drop a needed part"
    );
    let axi = &plan.relics[0];
    assert_eq!(axi.base, "Axi K1");
    assert_eq!(axi.era, "Axi");
    assert_eq!(axi.n, 3);
    assert_eq!(axi.refs.get("Intact"), Some(&2));
    assert_eq!(axi.refs.get("Radiant"), Some(&1));
    assert_eq!(axi.refs.get("Exceptional"), None);
    // Radiant is held and runs best: 10 % for the blade.
    assert_eq!(axi.use_refinement.as_deref(), Some("Radiant"));
    assert!((axi.p - 10.0).abs() < 1e-9, "{}", axi.p);
    assert!((axi.p_rad - 10.0).abs() < 1e-9);
    assert!(axi.last);
    let blade = axi
        .rewards
        .iter()
        .find(|r| r.0 == "Kronen Prime Blade")
        .unwrap();
    assert_eq!(blade.1, "Rare");
    assert!((blade.2 - 2.0).abs() < 1e-9 && (blade.5 - 10.0).abs() < 1e-9);
    assert_eq!(plan.void_traces, Some(150));
    assert_eq!(plan.traces_to_radiant, Some(100));
}

#[test]
fn needs_names_and_parts_come_from_paths() {
    let plan = plan();
    // Catalog relics count too: Neo N2 isn't held.
    assert_eq!(
        plan.need_relics.get("Neo N2"),
        Some(&vec!["Akstiletto Prime Barrel".to_owned()])
    );
    assert_eq!(
        plan.need_relics.get("Axi K1"),
        Some(&vec!["Kronen Prime Blade".to_owned()])
    );
    assert_eq!(
        plan.relic_names
            .get("T4VoidProjectionKronenPrimeA")
            .map(String::as_str),
        Some("Axi K1")
    );
    let blade = &plan.parts["Kronen Prime Blade"];
    assert!(blade.need && blade.last);
    assert_eq!(blade.plat, Some(12.0));
    assert_eq!(blade.ids, vec![format!("{PARTS}/KronenPrimeBlade")]);
    // Holdings aren't part of F5's output: unknown, not zero.
    assert_eq!(blade.have, None);
    let barrel = &plan.parts["Akstiletto Prime Barrel"];
    assert!(barrel.need && !barrel.last);
    let lex = &plan.parts["Lex Prime Barrel"];
    assert!(!lex.need);
    assert_eq!(lex.plat, Some(30.0));
    // A reward without a path joins nothing.
    assert!(!plan.parts.contains_key("Forma Blueprint"));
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

/// Meso V1 is vaulted and drops two needed parts, 13 % at Intact and 30 % at Radiant. Meso B1 is
/// not vaulted and drops one, 11 % at Intact. One Intact copy of each is held.
fn refine_plan(traces: u32) -> overlay_contexts::cards::Plan {
    let relic = |name: &str, stem: &str, vaulted: bool, rewards: Vec<Reward>| Relic {
        path: format!("{PROJ}/T2VoidProjection{stem}Bronze"),
        name: name.to_owned(),
        vaulted,
        rewards,
        locations: Vec::new(),
    };
    let relics = vec![
        relic(
            "Meso V1",
            "VaultedA",
            true,
            vec![
                reward(
                    "Kronen Prime Blade",
                    Some("KronenPrimeBlade"),
                    [2.0, 4.0, 6.0, 10.0],
                ),
                reward(
                    "Akstiletto Prime Link",
                    Some("AkstilettoPrimeLink"),
                    [11.0, 13.0, 17.0, 20.0],
                ),
            ],
        ),
        relic(
            "Meso B1",
            "OpenB",
            false,
            vec![reward(
                "Akstiletto Prime Barrel",
                Some("AkstilettoPrimeBarrel"),
                [11.0, 13.0, 17.0, 20.0],
            )],
        ),
    ];
    let wants = wants(&relics);
    let held = HashMap::from([
        (relics[0].path.clone(), [1, 0, 0, 0]),
        (relics[1].path.clone(), [1, 0, 0, 0]),
    ]);
    let relic_plan = relic_planner::plan(&relics, &wants, &held, Some(traces), &HashMap::new());
    plan_from(&PlannerInput {
        relics: &relics,
        plan: &relic_plan,
        wants: &wants,
        prices: &HashMap::new(),
        synced: Some(500.0),
        sets: &[],
    })
}

/// The player's rule: a vaulted relic is not run down unrefined. With the traces for it, the
/// picker says to refine it first and shows what that buys.
///
/// F5 refines each copy by the step with the most chance per trace. For Meso V1 that is
/// Flawless: 6 + 17 = 23 %, ten points for 50 traces (0.20 a trace), against Exceptional's four
/// for 25 (0.16) and Radiant's seventeen for 100 (0.17). Meso B1's best step is Flawless too,
/// 11 % to 17 %.
#[test]
fn the_picker_says_to_refine_a_vaulted_relic_before_running_it() {
    // 60 traces: enough for Meso V1's 50, not for Meso B1's as well.
    let mut d = Director::new(refine_plan(60), None);
    let picker = d.card(&picker_state(Era::Meso), 1.0).unwrap();
    let rows: Vec<String> = picker.rows.iter().map(|row| row.text()).collect();
    assert!(
        rows[0].starts_with("Meso V1 (V) Int ×1  13% → 23%"),
        "{rows:?}"
    );
    // The open relic is not marked vaulted; what refining would buy it is still shown.
    assert!(rows[1].starts_with("Meso B1 Int ×1  11% → 17%"), "{rows:?}");
    assert_eq!(
        picker.row("REFINE").expect("a refine row").text(),
        "Meso V1 to Flawless first: 50 traces (60 held)"
    );
    // F5's advice is the only refining advice on the card: no second, simpler tip beside it.
    assert!(picker.row("TIP").is_none(), "{rows:?}");
}

/// Without the traces, the vaulted relic is held back: the open relic is the one to crack, and
/// the card says why the better-looking vaulted one waits.
#[test]
fn a_vaulted_relic_that_cannot_be_refined_yet_waits_behind_the_open_ones() {
    let mut d = Director::new(refine_plan(20), None);
    let picker = d.card(&picker_state(Era::Meso), 1.0).unwrap();
    let rows: Vec<String> = picker.rows.iter().map(|row| row.text()).collect();
    // By chance as held Meso V1 (13 %) is ahead of Meso B1 (11 %); it waits all the same.
    assert!(rows[0].starts_with("Meso B1 Int ×1  11%"), "{rows:?}");
    assert!(
        rows[1].starts_with("Meso V1 (V) Int ×1  13% → 23%"),
        "{rows:?}"
    );
    assert_eq!(
        picker.row("REFINE").expect("a refine row").text(),
        "Meso V1 is vaulted: keep it for Flawless (50 traces, 20 held)"
    );
}

fn reward_state(tier: Era) -> State {
    let mut screen = picker_state(tier);
    screen.picker = None;
    screen.reward_screen = Some(RewardScreen {
        since: 1.5,
        phase: RewardPhase::Cards,
        cards: 2,
        pick_s: None,
        role: None,
    });
    screen
}

/// Seen live in an endless fissure: EE.log names the relic picker seconds after it opens, so
/// the picker card came up as the player was already choosing. The reward cards are read from
/// the screen as they appear, so the card that says what to take also says what to crack next,
/// and it is still up when the picker opens.
#[test]
fn the_reward_card_also_says_which_relic_to_crack_next() {
    let mut d = Director::new(plan(), None);
    let screen = reward_state(Era::Axi);
    d.set_reward_cards(
        vec![RewardCard::resolved(
            "Lex Prime Barrel",
            vec![format!("{PARTS}/LexPrimeBarrel")],
        )],
        2.0,
    );
    let reward = d.card(&screen, 2.0).unwrap();
    assert_eq!(reward.kind, CardKind::Reward);
    assert!(reward.row("TAKE").is_some());
    let next = reward.row("NEXT").expect("a next row").text();
    assert!(next.starts_with("Axi K1 Rad ×3"), "{next}");
    assert!(next.contains("★ Kronen Prime Blade"), "{next}");
    assert_eq!(reward.surface, Surface::Top);

    // The cards were read off the screen at 2.0 and a reward screen lasts fifteen seconds, so
    // twelve seconds on it is gone, whatever the late log still says. What is up now is the
    // relic picker: the pick moves beside its grid, clear of its tabs and search box.
    let still = d.card(&screen, 2.0 + REWARD_ON_SCREEN - 0.5).unwrap();
    assert_eq!(
        (still.kind, still.surface),
        (CardKind::Reward, Surface::Top)
    );
    let after = d.card(&screen, 2.0 + REWARD_ON_SCREEN + 0.5).unwrap();
    assert_eq!(
        (after.kind, after.surface),
        (CardKind::Next, Surface::Right)
    );
    assert!(
        after
            .row("NEXT")
            .unwrap()
            .text()
            .starts_with("Axi K1 Rad ×3"),
        "{}",
        after.text()
    );

    // In a Meso fissure the Axi relic is no pick: no row rather than a wrong one.
    let mut d = Director::new(plan(), None);
    d.set_reward_cards(
        vec![RewardCard::resolved(
            "Lex Prime Barrel",
            vec![format!("{PARTS}/LexPrimeBarrel")],
        )],
        2.0,
    );
    let meso = d.card(&reward_state(Era::Meso), 2.0).unwrap();
    assert!(meso.row("TAKE").is_some());
    assert!(meso.row("NEXT").is_none(), "{}", meso.text());
}

/// When the reward cards could not be read (the planner was started mid-mission, or the read
/// failed), the reward screen still says which relic to crack next instead of showing nothing.
#[test]
fn a_reward_screen_with_no_cards_read_still_shows_the_next_relic() {
    let mut d = Director::new(plan(), None);
    let card = d.card(&reward_state(Era::Axi), 2.0).expect("a card");
    assert_eq!(card.kind, CardKind::Next);
    let next = card.row("NEXT").expect("a next row").text();
    assert!(next.starts_with("Axi K1 Rad ×3"), "{next}");
    assert_eq!(card.surface, Surface::Top);
    // With no read to time the screen by, the moment its open line was read does, and that
    // line is already late: the card moves beside the picker's grid sooner. The clock is the
    // overlay's own (here 5000), not the log's, which the screen's `since` (1.5) is on.
    let screen = reward_state(Era::Axi);
    let mut d = Director::new(plan(), None);
    d.on_event(
        &overlay_contexts::eelog::Event {
            kind: EventKind::RewardScreenOpen,
            t: 1.5,
            wall: None,
            verified: true,
        },
        &screen,
        5000.0,
    );
    let early = d
        .card(&screen, 5000.0 + REWARD_UNREAD_ON_SCREEN - 0.5)
        .unwrap();
    assert_eq!((early.kind, early.surface), (CardKind::Next, Surface::Top));
    let later = d
        .card(&screen, 5000.0 + REWARD_UNREAD_ON_SCREEN + 0.5)
        .unwrap();
    assert_eq!(
        (later.kind, later.surface),
        (CardKind::Next, Surface::Right)
    );
    // Nothing to say in a fissure none of the held relics fits.
    let mut d = Director::new(plan(), None);
    assert!(d.card(&reward_state(Era::Meso), 2.0).is_none());
}

fn equip(name: &str, t: f64) -> overlay_contexts::eelog::Event {
    overlay_contexts::eelog::Event {
        kind: EventKind::RelicEquipped {
            name: name.to_owned(),
            era: Some(Era::Axi),
            refinement: Some(Refinement::Radiant),
            refined_now: false,
            cost: None,
            at: Location::Mission,
        },
        t,
        wall: None,
        verified: true,
    }
}

/// Seen live: every restart of the app forgot the relics cracked since the last inventory
/// sync, so the picker offered copies that were gone. The uses can be taken out and put back.
#[test]
fn relic_uses_can_be_carried_over_a_restart() {
    // The plan's snapshot is from 500.0 and holds three Axi K1.
    let mission = State {
        location: Location::Mission,
        ..State::default()
    };
    let mut d = Director::new(plan(), None);
    d.on_event(&equip("Axi K1", 10.0), &mission, 600.0);
    assert_eq!(d.uses(), [(600.0, "Axi K1".to_owned())]);
    let crack = |d: &mut Director| {
        d.card(&picker_state(Era::Axi), 700.0)
            .unwrap()
            .row("CRACK")
            .unwrap()
            .text()
    };
    assert!(
        crack(&mut d).starts_with("Axi K1 Rad ×2"),
        "{}",
        crack(&mut d)
    );

    // A new director, as after a restart: without the uses it offers all three again.
    let mut fresh = Director::new(plan(), None);
    assert!(crack(&mut fresh).starts_with("Axi K1 Rad ×3"));
    // With them it offers two. A use from before the plan's snapshot (400.0) is already in
    // the plan's count and is dropped rather than subtracted twice.
    fresh.set_uses(vec![
        (400.0, "Axi K1".to_owned()),
        (600.0, "Axi K1".to_owned()),
    ]);
    assert!(
        crack(&mut fresh).starts_with("Axi K1 Rad ×2"),
        "{}",
        crack(&mut fresh)
    );
    assert_eq!(fresh.uses(), [(600.0, "Axi K1".to_owned())]);

    // Uses loaded before the plan arrives are judged against it when it does.
    let mut early = Director::default();
    early.set_uses(vec![
        (400.0, "Axi K1".to_owned()),
        (600.0, "Axi K1".to_owned()),
    ]);
    early.set_plan(plan(), None);
    assert_eq!(early.uses(), [(600.0, "Axi K1".to_owned())]);
}

#[test]
fn the_cards_read_the_adapted_plan() {
    let mut d = Director::new(plan(), None);
    let st = picker_state(Era::Axi);
    let picker = d.card(&st, 1.0).unwrap();
    assert_eq!(picker.kind, CardKind::Picker);
    let crack = picker.row("CRACK").unwrap().text();
    assert!(crack.starts_with("Axi K1 Rad ×3"), "{crack}");
    assert!(crack.contains("★ Kronen Prime Blade"), "{crack}");
    // O2 joins on the paths F5 resolved: the last part beats 30p.
    d.set_reward_cards(
        vec![
            RewardCard::resolved("Lex Prime Barrel", vec![format!("{PARTS}/LexPrimeBarrel")]),
            RewardCard::resolved(
                "Kronen Prime Blade",
                vec![format!("{PARTS}/KronenPrimeBlade")],
            ),
        ],
        2.0,
    );
    let mut screen = st.clone();
    screen.picker = None;
    screen.reward_screen = Some(RewardScreen {
        since: 1.5,
        phase: RewardPhase::Cards,
        cards: 2,
        pick_s: None,
        role: None,
    });
    let reward = d.card(&screen, 2.0).unwrap();
    assert_eq!(reward.title, "REWARD · CARD 2 OF 2");
    // Unknown holdings print no "have 0".
    d.on_event(
        &overlay_contexts::eelog::Event {
            kind: EventKind::RelicEquipped {
                name: "Axi K1".to_owned(),
                era: Some(Era::Axi),
                refinement: Some(Refinement::Radiant),
                refined_now: false,
                cost: None,
                at: Location::Mission,
            },
            t: 3.0,
            wall: None,
            verified: true,
        },
        &st,
        3.0,
    );
    let equipped = d.card(&st, 3.5).unwrap();
    assert_eq!(equipped.kind, CardKind::Equipped);
    assert!(!equipped.text().contains("have"), "{}", equipped.text());
}
