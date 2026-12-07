//! Parity with Dominik's `eelog.py` (`tests/test_eelog.py`, `test_review_fixes.EELogFixes`) on
//! the same sanitized fixtures. Deliberate differences: names, ids and own rewards (F15) are never
//! read, so the Python assertions about them become "absent" assertions here.

use overlay_contexts::eelog::{
    Context, Era, Event, EventKind, LoadRole, Location, LogContext, MissionKind, ProjectedRelic,
    Refinement, replay,
};

const HOST_DOJO: &str = include_str!("fixtures/eelog_host_orbiter_dojo.log");
const CLIENT: &str = include_str!("fixtures/eelog_client_fissure.log");
const HOST_SYN: &str = include_str!("fixtures/eelog_host_fissure_synthetic.log");
const PRIVATE: [&str; 6] = [
    "TestTenno",
    "Squadmate",
    "aaaaaaaaaaaaaaaaaaaa",
    "FFFFFFFFFFFFFFFFFFFF",
    "10.0.0.",
    "Logged in",
];

fn feed_until(text: &str, t_max: f64) -> LogContext {
    let mut ctx = LogContext::new();
    for line in text.split('\n') {
        if let Some(t) = line.split(' ').next().and_then(|h| h.parse::<f64>().ok())
            && t > t_max
        {
            break;
        }
        ctx.feed(line);
    }
    ctx
}

fn contexts(events: &[Event]) -> Vec<Context> {
    events
        .iter()
        .filter_map(|e| match e.kind {
            EventKind::Context { to, .. } => Some(to),
            _ => None,
        })
        .collect()
}

fn assert_private(events: &[Event], ctx: &LogContext) {
    let dump =
        serde_json::to_string(events).unwrap() + &serde_json::to_string(ctx.state()).unwrap();
    for p in PRIVATE {
        assert!(!dump.contains(p), "{p} leaked");
    }
}

#[test]
fn host_dojo_clock_build_and_sync_wall_time() {
    let (events, ctx) = replay(HOST_DOJO);
    assert_eq!(ctx.state().build.as_deref(), Some("2026.10.28.09.54"));
    let utc = events.iter().find_map(|e| match e.kind {
        EventKind::Clock { utc } => Some(utc),
        _ => None,
    });
    assert_eq!(utc, Some(1_796_582_749)); // Sun Dec 6 18:45:49 2026 UTC
    let sync = events
        .iter()
        .find(|e| e.kind == EventKind::InventorySync)
        .unwrap();
    let expected = 1_796_582_749.0 - 0.044 + 13.102;
    assert!((sync.wall.unwrap() - expected).abs() < 0.01);
}

#[test]
fn host_dojo_locations_and_contexts() {
    let (events, ctx) = replay(HOST_DOJO);
    let locs: Vec<_> = events
        .iter()
        .filter_map(|e| match e.kind {
            EventKind::Location { location, .. } => Some(location),
            _ => None,
        })
        .collect();
    assert_eq!(locs, [Location::Orbiter, Location::Dojo, Location::Orbiter]);
    // The Python sequence plus the Foundry screen opened in the orbiter (338.028), which ends
    // when the top menu takes focus (395.184).
    assert_eq!(
        contexts(&events),
        [
            Context::Loading,
            Context::Orbiter,
            Context::Foundry,
            Context::Orbiter,
            Context::Loading,
            Context::Dojo,
            Context::Loading,
            Context::Orbiter,
        ]
    );
    assert_eq!(
        events
            .iter()
            .filter(|e| e.kind == EventKind::InventorySync)
            .count(),
        2
    );
    assert_private(&events, &ctx);
}

#[test]
fn a_dojo_level_named_by_an_id_is_still_the_dojo() {
    // The fixture's scrubbed LEVELHASH stands for a real hash: 32 hex characters.
    let real = HOST_DOJO.replace("LEVELHASH", "0123456789abcdef0123456789abcdef");
    let (events, ctx) = replay(&real);
    let (expected, _) = replay(HOST_DOJO);
    assert_eq!(contexts(&events), contexts(&expected));
    let dump =
        serde_json::to_string(&events).unwrap() + &serde_json::to_string(ctx.state()).unwrap();
    assert!(!dump.contains("0123456789abcdef"), "{dump}");
}

#[test]
fn host_dojo_role_and_squad_counts() {
    let (events, ctx) = replay(HOST_DOJO);
    let first_role = events.iter().find_map(|e| match e.kind {
        EventKind::HostRole { is_host, .. } => Some((e.t, is_host)),
        _ => None,
    });
    assert_eq!(first_role, Some((132.294, true))); // MatchingService::HostSquadSession
    let squad: Vec<_> = events
        .iter()
        .filter_map(|e| match e.kind {
            EventKind::Squad { count, .. } => Some((e.t, count)),
            _ => None,
        })
        .collect();
    assert_eq!(&squad[..2], &[(13.1, 1), (193.516, 2)]);
    assert_eq!(squad.last().unwrap().1, 1); // session deleted on leaving the dojo
    assert_eq!(ctx.state().is_host, Some(true));
}

#[test]
fn host_lua_block_is_a_hub_and_drops_the_clan_id() {
    let (events, _) = replay(HOST_DOJO);
    let loads: Vec<_> = events
        .iter()
        .filter_map(|e| match &e.kind {
            EventKind::MissionLoading { mission } => Some((mission, e.verified)),
            _ => None,
        })
        .collect();
    assert_eq!(loads.len(), 1);
    let (m, verified) = &loads[0];
    assert_eq!(m.role, Some(LoadRole::HostLoading));
    assert_eq!(m.mission_type.as_deref(), Some("MT_PVP"));
    assert_eq!(m.kind, MissionKind::Hub);
    assert_eq!(m.display.as_deref(), Some("Dojo"));
    assert_eq!(m.node.as_deref(), Some("DojoHUB")); // not the clan's 24-hex location
    assert!(verified);
    assert!(!events.iter().any(|e| matches!(
        e.kind,
        EventKind::MissionStarted { .. } | EventKind::MissionEnd { .. }
    )));
}

#[test]
fn host_dojo_foundry_and_countdown() {
    let (events, _) = replay(HOST_DOJO);
    let foundry: Vec<_> = events
        .iter()
        .filter(|e| e.kind == EventKind::FoundryOpen)
        .map(|e| e.t)
        .collect();
    assert_eq!(foundry, [338.028]);
    let digits: Vec<_> = events
        .iter()
        .filter_map(|e| match e.kind {
            EventKind::Countdown { n } => Some(n),
            _ => None,
        })
        .collect();
    assert_eq!(digits, [5, 4, 3, 2, 1]);
}

#[test]
fn client_role_and_squad() {
    let (events, ctx) = replay(CLIENT);
    assert_eq!(ctx.state().is_host, Some(false));
    let first = events.iter().find_map(|e| match e.kind {
        EventKind::HostRole { why, .. } => Some((e.t, why)),
        _ => None,
    });
    assert_eq!(first, Some((816.385, "JoinSquadSession")));
    let counts: Vec<_> = events
        .iter()
        .filter_map(|e| match e.kind {
            EventKind::Squad { count, why, .. } => Some((e.t, count, why)),
            _ => None,
        })
        .collect();
    for want in [
        (892.712, 3, "join"),
        (893.609, 4, "join"),
        (2274.501, 3, "leave"),
        (2491.567, 2, "leave"),
    ] {
        assert!(counts.contains(&want), "{want:?}");
    }
    assert_eq!(ctx.state().squad_count, 2);
    assert_private(&events, &ctx);
}

#[test]
fn client_mission_identity() {
    let (events, _) = replay(CLIENT);
    let loads: Vec<_> = events
        .iter()
        .filter_map(|e| match &e.kind {
            EventKind::MissionLoading { mission } => Some((e.t, mission)),
            _ => None,
        })
        .collect();
    assert_eq!(loads.len(), 1);
    let (t, m) = loads[0];
    assert_eq!(t, 905.345);
    assert_eq!(m.role, Some(LoadRole::ClientLoaded));
    assert_eq!(m.node.as_deref(), Some("SolNode309"));
    assert_eq!(m.tier, Some(Era::Omnia));
    assert!(m.fissure);
    assert_eq!(m.mission_type.as_deref(), Some("MT_SURVIVAL"));
    assert_eq!(m.faction.as_deref(), Some("FC_OROKIN"));
    assert_eq!((m.min_enemy_level, m.max_enemy_level), (Some(33), Some(35)));
    assert_eq!(
        m.randomized_items.as_deref(),
        Some("/Lotus/Types/Game/MissionDecks/VoidEclipseRewards/VoidEclipseEasyRewards")
    );
    assert_eq!(m.display.as_deref(), Some("Yuvarium (Lua) - Omnia Fissure"));
    let started: Vec<_> = events
        .iter()
        .filter_map(|e| match &e.kind {
            EventKind::MissionStarted { mission_type, .. } => Some((e.t, mission_type.clone())),
            _ => None,
        })
        .collect();
    assert_eq!(started, [(924.699, Some("MT_SURVIVAL".to_owned()))]);
    let load_level = events.iter().find_map(|e| match &e.kind {
        EventKind::Loading { target, .. } if e.t == 900.543 => Some(target.clone()),
        _ => None,
    });
    assert_eq!(load_level.as_deref(), Some("SolNode309_ActiveMission"));
}

#[test]
fn client_reward_rounds_follow_aabc() {
    let (events, _) = replay(CLIENT);
    let rounds: Vec<_> = events
        .iter()
        .filter_map(|e| match &e.kind {
            EventKind::RewardRound {
                round, rotation, ..
            } => Some((*round, rotation.as_str())),
            _ => None,
        })
        .collect();
    assert_eq!(
        rounds,
        [(1, "A"), (2, "A"), (3, "B"), (4, "C"), (5, "A"), (6, "A")]
    );
}

#[test]
fn interim_mission_succeeded_does_not_end_the_mission() {
    let (events, ctx) = replay(CLIENT);
    let results: Vec<_> = events
        .iter()
        .filter(|e| matches!(e.kind, EventKind::Result { .. }))
        .map(|e| e.t)
        .collect();
    assert_eq!(results, [1067.098, 1477.709]);
    assert!(
        !events
            .iter()
            .any(|e| matches!(e.kind, EventKind::MissionEnd { .. }))
    );
    assert_eq!(ctx.state().location, Location::Mission);
    assert!(contexts(&events).contains(&Context::EndOfMission));
}

#[test]
fn client_reward_screens_open_and_close_without_pick_detection() {
    let (events, ctx) = replay(CLIENT);
    let count = |k: fn(&EventKind) -> bool| events.iter().filter(|e| k(&e.kind)).count();
    assert_eq!(count(|k| *k == EventKind::RewardScreenOpen), 6);
    assert_eq!(
        count(|k| matches!(k, EventKind::RewardScreenClose { .. })),
        6
    );
    let cards: Vec<_> = events
        .iter()
        .filter_map(|e| match e.kind {
            EventKind::RewardCards { cards, .. } => Some(cards),
            _ => None,
        })
        .collect();
    assert_eq!(cards, [4, 4, 4, 4, 3, 2]);
    // F15 is not ported: no reward item is ever read.
    let dump = serde_json::to_string(&events).unwrap();
    assert!(!dump.contains("PrimeCernosGrip"));
    assert!(!dump.contains("TrinityPrimeSystemsBlueprint"));
    assert_eq!(
        contexts(&events)
            .iter()
            .filter(|c| **c == Context::RewardScreen)
            .count(),
        6
    );
    assert_private(&events, &ctx);
}

#[test]
fn picker_windows_open_at_show_and_close_at_the_real_hide() {
    let (events, _) = replay(CLIENT);
    let opens: Vec<_> = events
        .iter()
        .filter(|e| matches!(e.kind, EventKind::PickerOpen { .. }))
        .map(|e| e.t)
        .collect();
    let closes: Vec<_> = events
        .iter()
        .filter(|e| matches!(e.kind, EventKind::PickerClose { .. }))
        .map(|e| e.t)
        .collect();
    for (o, c) in [
        (1590.672, 1599.364),
        (1791.898, 1805.275),
        (2104.939, 2124.379),
    ] {
        assert!(opens.contains(&o), "open {o}");
        assert!(closes.contains(&c), "close {c}");
    }
    for t in [1590.7, 1599.3, 1791.9, 1805.2, 2104.94, 2115.0, 2124.37] {
        assert_eq!(
            feed_until(CLIENT, t).state().context(),
            Context::RelicPicker,
            "{t}"
        );
    }
    // `ThemedProjectionManager.lua: DBG: HudVis 2` arrives ~0.5 s after the close: not a SHOW.
    for t in [1599.364, 1599.9, 1805.3, 1805.8, 2124.379, 2124.9, 2130.0] {
        assert_ne!(
            feed_until(CLIENT, t).state().context(),
            Context::RelicPicker,
            "{t}"
        );
    }
}

#[test]
fn picker_focus_guard_ignores_the_input_filter_blip() {
    assert_eq!(
        feed_until(CLIENT, 885.06).state().context(),
        Context::RelicPicker
    );
    assert_eq!(
        feed_until(CLIENT, 2752.95).state().context(),
        Context::RelicPicker
    );
    let (events, _) = replay(CLIENT);
    let orbiter: Vec<_> = events
        .iter()
        .filter_map(|e| match e.kind {
            EventKind::PickerClose { why, .. } if e.t < 900.0 => Some((e.t, why)),
            _ => None,
        })
        .collect();
    assert_eq!(
        orbiter,
        [
            (784.119, "input filter"),
            (870.54, "input filter"),
            (890.444, "vote")
        ]
    );
}

#[test]
fn relic_dialogs_and_own_relic() {
    let (events, ctx) = replay(CLIENT);
    let equipped: Vec<_> = events
        .iter()
        .filter_map(|e| match &e.kind {
            EventKind::RelicEquipped {
                name,
                refinement,
                refined_now,
                ..
            } => Some((e.t, name.as_str(), *refinement, *refined_now)),
            _ => None,
        })
        .collect();
    use Refinement::*;
    assert_eq!(equipped[0], (890.323, "Axi K3", Some(Radiant), false));
    for want in [
        (1242.304, "Axi K3", Some(Radiant), true), // refine and equip
        (2122.581, "Axi A1", Some(Intact), false),
        (2415.066, "Neo K10", Some(Exceptional), false),
        (2770.377, "Axi C5", Some(Flawless), true),
    ] {
        assert!(equipped.contains(&want), "{want:?}");
    }
    let refined: Vec<_> = events
        .iter()
        .filter_map(|e| match &e.kind {
            EventKind::RelicRefined {
                name,
                refinement,
                cost,
            } => Some((name.as_str(), *refinement, *cost)),
            _ => None,
        })
        .collect();
    assert_eq!(refined, [("Axi K3", Some(Radiant), 100)]);
    let own: Vec<_> = events
        .iter()
        .filter_map(|e| match &e.kind {
            EventKind::OwnRelic { path, .. } => {
                Some((e.t, path.rsplit('/').next().unwrap().to_owned()))
            }
            _ => None,
        })
        .collect();
    assert!(own.contains(&(2122.701, "T4VoidProjectionEBronze".to_owned())));
    assert!(own.contains(&(2770.778, "T4VoidProjectionInarosPrimeBGold".to_owned())));
    assert_eq!(ctx.state().relic.as_ref().unwrap().name, "Axi C5");
    assert_eq!(ctx.state().relic_tier(), Some(Era::Axi)); // Omnia: the own relic's era
}

#[test]
fn squad_relics_per_round_and_per_mission() {
    let stems = |relics: &[ProjectedRelic]| -> Vec<String> {
        relics
            .iter()
            .map(|r| r.path.rsplit('/').next().unwrap().to_owned())
            .collect()
    };
    let ctx = feed_until(CLIENT, 2124.5);
    let mut round = stems(&ctx.state().round_relics);
    round.sort();
    assert_eq!(
        round,
        [
            "T1VoidProjectionCitrinePrimeDBronze",
            "T1VoidProjectionGyrePrimeDBronze",
            "T4VoidProjectionEBronze",
        ]
    );
    assert_eq!(
        stems(&feed_until(CLIENT, 921.0).state().mission_relics),
        [
            "T4VoidProjectionLimboPrimeAPlatinum",
            "T4VoidProjectionCitrinePrimeABronze",
            "T3VoidProjectionCitrinePrimeBBronze",
            "T3VoidProjectionGyrePrimeABronze",
        ]
    );
    let r = ProjectedRelic::from_path(
        "/Lotus/Types/Game/Projections/T4VoidProjectionLimboPrimeAPlatinum",
    )
    .unwrap();
    assert_eq!((r.era, r.refinement), (Some(Era::Axi), Refinement::Radiant));
    assert_eq!(r.stem(), "T4VoidProjectionLimboPrimeA");
}

#[test]
fn client_contexts_over_the_run() {
    let (events, _) = replay(CLIENT);
    let seq = contexts(&events);
    use Context::*;
    // The Python sequence starts orbiter, picker, orbiter, ...; here the Foundry visit at 760.913
    // (before the first picker) shows as its own context.
    assert_eq!(
        &seq[..9],
        &[
            Orbiter,
            Foundry,
            RelicPicker,
            Orbiter,
            RelicPicker,
            Orbiter,
            RelicPicker,
            Orbiter,
            Loading
        ]
    );
}

#[test]
fn foundry_context_survives_its_popups_and_ends_on_another_screen() {
    assert_eq!(
        feed_until(CLIENT, 761.2).state().context(),
        Context::Foundry
    );
    // The item popup (765.317) and the ship filter after it (765.320) stay in the Foundry.
    assert_eq!(
        feed_until(CLIENT, 765.4).state().context(),
        Context::Foundry
    );
    // The relic picker opens over it.
    assert_eq!(
        feed_until(CLIENT, 767.5).state().context(),
        Context::RelicPicker
    );
    let ctx = feed_until(CLIENT, 767.5);
    assert!(ctx.state().foundry.is_none());
}

#[test]
fn host_synthetic_fissure() {
    let (events, ctx) = replay(HOST_SYN);
    let (m, verified) = events
        .iter()
        .find_map(|e| match &e.kind {
            EventKind::MissionLoading { mission } => Some((mission, e.verified)),
            _ => None,
        })
        .unwrap();
    assert!(!verified); // synthetic host form
    assert_eq!(m.tier, Some(Era::Axi));
    assert_eq!(m.node.as_deref(), Some("SolNode409"));
    assert_eq!(m.mission_type.as_deref(), Some("MT_SURVIVAL"));
    assert_eq!(
        m.randomized_items.as_deref(),
        Some("/Lotus/Types/Game/MissionDecks/SyntheticRewards/AxiSurvival")
    );
    assert_eq!(m.display.as_deref(), Some("Mot (Void) - Axi Fissure"));
    assert_eq!(ctx.state().is_host, Some(true));
    let eq = events
        .iter()
        .find_map(|e| match &e.kind {
            EventKind::RelicEquipped {
                name,
                refinement,
                cost,
                ..
            } => Some((name.clone(), *refinement, *cost)),
            _ => None,
        })
        .unwrap();
    assert_eq!(
        eq,
        ("Axi A2".to_owned(), Some(Refinement::Exceptional), Some(25))
    );
    let ends: Vec<_> = events
        .iter()
        .filter_map(|e| match &e.kind {
            EventKind::MissionEnd { result, .. } => Some((e.t, *result)),
            _ => None,
        })
        .collect();
    assert_eq!(
        ends,
        [(
            601.5,
            Some(overlay_contexts::eelog::MissionResult::Succeeded)
        )]
    );
    assert_eq!(ctx.state().context(), Context::Orbiter);
    // Host reward lines carry other players' ids: none survive.
    assert_private(&events, &ctx);
    // Host and client reward screens are both detected.
    assert!(contexts(&events).contains(&Context::RewardScreen));
}

fn feed(ctx: &mut LogContext, lines: &[&str]) -> Vec<Event> {
    lines.iter().flat_map(|l| ctx.feed(l)).collect()
}

const PROJ: &str = "/Lotus/Types/Game/Projections/";

fn equip_dialog(t: f64, name: &str, bracket: Option<&str>) -> String {
    let b = bracket.map(|b| format!(" [{b}]")).unwrap_or_default();
    format!(
        "{t:.3} Script [Info]: Dialog.lua: Dialog::CreateOkCancel(description=Are you sure you want to \
         equip {name} Relic{b} for this mission? It will be consumed if you seal the Void Fissure and \
         extract., title= leftItem=/Menu/Confirm_Item_Yes, rightItem=/Menu/Confirm_Item_No)"
    )
}

fn confirm(t: f64) -> String {
    format!("{t:.3} Script [Info]: Dialog.lua: Dialog::SendResult(4)")
}

fn proj(t: f64, stem: &str) -> String {
    format!(
        "{t:.3} Sys [Info]: ResourceLoader 0x0000000012345678 ({PROJ}{stem}) Found 19 items to load (0ms)"
    )
}

#[test]
fn host_migration_suspends_mission_end() {
    let mut ctx = LogContext::new();
    let out = feed(
        &mut ctx,
        &[
            r#"1.0 Sys [Info]: Client loaded {"name":"SolNode1_ActiveMission","voidTier":"VoidT1"} with MissionInfo:"#,
            "{",
            r#"    "missionType" : "MT_EXTERMINATION","#,
            r#"    "location" : "SolNode1""#,
            "}",
            "2.0 Sys [Info]: ===[ Game successfully connected to: /Lotus/Levels/Proc/X/Y.lp ]===",
            "3.0 Game [Info]: OnStateStarted, mission type=MT_EXTERMINATION",
            "4.0 Game [Info]: HOST MIGRATION: local client trying to join new host: SquadmateB",
            "4.1 Net [Info]: GameRulesImpl - changing state from SS_STARTED to SS_ENDING",
            "4.1 Net [Info]: MatchingService::EndSession",
        ],
    );
    assert!(out.iter().any(|e| e.kind == EventKind::HostMigration));
    assert!(
        !out.iter()
            .any(|e| matches!(e.kind, EventKind::MissionEnd { .. }))
    );
    assert!(!serde_json::to_string(&out).unwrap().contains("SquadmateB"));
    let out = feed(
        &mut ctx,
        &[
            "5.0 Net [Info]: GameRulesImpl - changing state from SS_WAITING_FOR_PLAYERS to SS_STARTED",
            "9.0 Net [Info]: GameRulesImpl - changing state from SS_STARTED to SS_ENDING",
        ],
    );
    assert_eq!(
        out.iter()
            .filter(|e| matches!(e.kind, EventKind::MissionEnd { .. }))
            .count(),
        1
    );
    assert_eq!(ctx.state().mission.as_ref().unwrap().tier, Some(Era::Lith));
}

#[test]
fn host_migration_reload_keeps_progress() {
    let mut ctx = LogContext::new();
    let out = feed(
        &mut ctx,
        &[
            r#"1.0 Sys [Info]: Client loaded {"name":"SolNode1_ActiveMission","voidTier":"VoidT1"} with MissionInfo:"#,
            "{",
            r#"    "location" : "SolNode1""#,
            "}",
            "3.0 Game [Info]: OnStateStarted, mission type=MT_SURVIVAL",
            "300.0 Script [Info]: SurvivalMission.lua: Survival: Gave reward tier 1 at 0",
            "300.0 Script [Info]: SurvivalReward.lua: RewardUtilities: Gave reward tier 0",
            "400.0 Game [Info]: HOST MIGRATION: local client trying to join new host: SquadmateB",
            r#"410.0 Sys [Info]: Client loaded {"name":"SolNode1_ActiveMission","voidTier":"VoidT1"} with MissionInfo:"#,
            "{",
            r#"    "location" : "SolNode1""#,
            "}",
            "420.0 Net [Info]: GameRulesImpl - changing state from SS_WAITING_FOR_PLAYERS to SS_STARTED",
        ],
    );
    let started = out
        .iter()
        .filter(|e| matches!(e.kind, EventKind::MissionStarted { .. }))
        .count();
    assert_eq!(started, 1);
    let last_load = out
        .iter()
        .rev()
        .find_map(|e| match &e.kind {
            EventKind::MissionLoading { mission } => Some(mission.migrated),
            _ => None,
        })
        .unwrap();
    assert!(last_load);
    let m = ctx.state().mission.as_ref().unwrap();
    assert_eq!((m.rounds, m.started_t), (1, Some(3.0)));
    assert!(!ctx.state().host_migration);
}

#[test]
fn client_return_to_orbiter_ends_mission() {
    let mut ctx = LogContext::new();
    let out = feed(
        &mut ctx,
        &[
            r#"1.0 Sys [Info]: Client loaded {"name":"SolNode1"} with MissionInfo:"#,
            "{",
            r#"    "missionType" : "MT_CAPTURE""#,
            "}",
            "2.0 Game [Info]: OnStateStarted, mission type=MT_CAPTURE",
            "3.0 Sys [Info]: ===[ Game successfully connected to: /Lotus/Levels/Proc/PlayerShip/AeAy.lp ]===",
        ],
    );
    let why = out.iter().find_map(|e| match e.kind {
        EventKind::MissionEnd { why, .. } => Some(why),
        _ => None,
    });
    assert_eq!(why, Some("returned_to_orbiter"));
}

#[test]
fn truncated_json_block_still_parses_scalars() {
    let mut ctx = LogContext::new();
    let out = feed(
        &mut ctx,
        &[
            r#"1.0 Sys [Info]: Client loaded {"name":"SolNode2"} with MissionInfo:"#,
            "{",
            r#"    "missionType" : "MT_DEFENSE","#,
            r#"    "faction" : "FC_GRINEER","#,
            "2.0 Sys [Info]: something else",
        ],
    );
    let m = out
        .iter()
        .find_map(|e| match &e.kind {
            EventKind::MissionLoading { mission } => Some(mission.clone()),
            _ => None,
        })
        .unwrap();
    assert_eq!(m.mission_type.as_deref(), Some("MT_DEFENSE"));
    assert_eq!(m.faction.as_deref(), Some("FC_GRINEER"));
}

#[test]
fn continuation_lines_ignored_outside_blocks() {
    let mut ctx = LogContext::new();
    let out = feed(
        &mut ctx,
        &[
            "OnUploadChallengeProgressResults: Logged in Nobody",
            "",
            "}",
            "\u{fffd}\u{fffd}",
        ],
    );
    assert!(out.is_empty());
    assert!(!ctx.state().logged_in);
}

#[test]
fn cancel_does_not_equip() {
    let mut ctx = LogContext::new();
    let out = feed(
        &mut ctx,
        &[
            "1.0 Script [Info]: Dialog.lua: Dialog::CreateOkCancel(description=Are you sure you want to equip \
             Axi A1 Relic for this mission? It will be consumed if you seal the Void Fissure and extract., title=)",
            "2.0 Script [Info]: Dialog.lua: SendResult_MENU_CANCEL()",
            "2.0 Script [Info]: Dialog.lua: Dialog::SendResult(5)",
        ],
    );
    assert!(
        !out.iter()
            .any(|e| matches!(e.kind, EventKind::RelicEquipped { .. }))
    );
}

#[test]
fn cancelled_countdown_expires() {
    let mut ctx = feed_until(HOST_DOJO, 20.0); // in the orbiter
    let lines: Vec<String> = (0..3)
        .map(|i| {
            format!(
                "{:.3} Script [Info]: ThemedSquadOverlay.lua: OnSquadCountdown: {}",
                100.0 + f64::from(i),
                5 - i
            )
        })
        .collect();
    let refs: Vec<&str> = lines.iter().map(String::as_str).collect();
    let out = feed(&mut ctx, &refs);
    assert_eq!(ctx.state().countdown, Some(3));
    assert!(
        !out.iter()
            .any(|e| matches!(e.kind, EventKind::CountdownCancel { .. }))
    );
    let out = feed(&mut ctx, &["105.500 Sys [Info]: something else"]);
    assert_eq!(ctx.state().countdown, None);
    let cancels: Vec<_> = out
        .iter()
        .filter(|e| matches!(e.kind, EventKind::CountdownCancel { .. }))
        .collect();
    assert_eq!(cancels.len(), 1);
    assert!(!cancels[0].verified); // inferred
}

#[test]
fn member_leave_cancels_countdown_and_real_countdowns_are_not_cancelled() {
    let mut ctx = feed_until(HOST_DOJO, 20.0);
    feed(
        &mut ctx,
        &[
            "100.000 Script [Info]: ThemedSquadOverlay.lua: OnSquadCountdown: 5",
            "100.500 Net [Info]: RemoveSquadMember: Squadmate has been removed from the squad , squadCount=2",
        ],
    );
    assert_eq!(ctx.state().countdown, None);
    let (events, _) = replay(CLIENT);
    assert!(
        !events
            .iter()
            .any(|e| matches!(e.kind, EventKind::CountdownCancel { .. }))
    );
    assert!(
        events
            .iter()
            .any(|e| matches!(e.kind, EventKind::Countdown { .. }))
    );
}

#[test]
fn relic_cleared_back_home_and_kept_into_the_mission() {
    let mut ctx = LogContext::new();
    for line in CLIENT.split('\n') {
        ctx.feed(line);
        if line.starts_with("905.620 ") {
            assert_eq!(ctx.state().relic.as_ref().unwrap().name, "Axi K3"); // chosen in the orbiter
        }
    }
    feed(
        &mut ctx,
        &[
            "9000.000 Sys [Info]: ===[ Game successfully connected to: /Lotus/Levels/Proc/PlayerShip.lp ]===",
        ],
    );
    assert!(ctx.state().relic.is_none());
}

#[test]
fn squadmate_projection_first_does_not_steal_our_relic() {
    let mut ctx = LogContext::new();
    let lines = [
        equip_dialog(100.0, "Axi K3", Some("RADIANT")),
        confirm(100.5),
        proj(100.7, "T4VoidProjectionCitrinePrimeABronze"),
        proj(100.79, "T4VoidProjectionLimboPrimeAPlatinum"),
    ];
    let refs: Vec<&str> = lines.iter().map(String::as_str).collect();
    let out = feed(&mut ctx, &refs);
    let own: Vec<_> = out
        .iter()
        .filter_map(|e| match &e.kind {
            EventKind::OwnRelic { path, .. } => Some(path.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(own.len(), 1);
    assert!(own[0].ends_with("LimboPrimeAPlatinum"));
    assert_eq!(
        ctx.state().relic.as_ref().unwrap().refinement,
        Some(Refinement::Radiant)
    );
}

#[test]
fn name_resolver_rejects_same_refinement_squadmate() {
    let mut ctx = LogContext::new().with_relic_names(std::sync::Arc::new(|path: &str| {
        let stem = ProjectedRelic::from_path(path)?.stem();
        match stem.as_str() {
            "T4VoidProjectionLimboPrimeA" => Some("Axi K3".to_owned()),
            "T4VoidProjectionCitrinePrimeA" => Some("Axi C8".to_owned()),
            _ => None,
        }
    }));
    let lines = [
        equip_dialog(100.0, "Axi K3", None),
        confirm(100.5),
        proj(100.7, "T4VoidProjectionCitrinePrimeABronze"),
        proj(100.79, "T4VoidProjectionLimboPrimeABronze"),
    ];
    let refs: Vec<&str> = lines.iter().map(String::as_str).collect();
    let own: Vec<_> = feed(&mut ctx, &refs)
        .into_iter()
        .filter_map(|e| match e.kind {
            EventKind::OwnRelic { path, .. } => Some(path),
            _ => None,
        })
        .collect();
    assert_eq!(own.len(), 1);
    assert!(own[0].ends_with("T4VoidProjectionLimboPrimeABronze"));
}

#[test]
fn ambiguous_refine_cost_still_takes_the_projection() {
    let mut ctx = LogContext::new();
    let dlg = "100.000 Script [Info]: Dialog.lua: Dialog::CreateOkCancel(description=Are you sure you want to \
               refine and equip Axi C5 Relic? It will cost 50 Void Traces and the relic will be consumed)";
    let lines = [
        dlg.to_owned(),
        confirm(100.5),
        proj(100.9, "T4VoidProjectionInarosPrimeBPlatinum"),
    ];
    let refs: Vec<&str> = lines.iter().map(String::as_str).collect();
    feed(&mut ctx, &refs);
    // Flawless -> Radiant also costs 50.
    assert_eq!(
        ctx.state().relic.as_ref().unwrap().refinement,
        Some(Refinement::Radiant)
    );
}

#[test]
fn prefilter_is_cheap() {
    let noise = "123.456 Net [Info]: Reusing id=12445, previously had OrokinRocketLauncher, new object: \
                 CreditsMediumItem. Packet=27650 (seq=306530), close xmit id : 10800, open transmit id : 89124";
    let mut ctx = LogContext::new();
    let started = std::time::Instant::now();
    for _ in 0..50_000 {
        ctx.feed(noise);
    }
    // Python takes ~0.1 s; a debug build on a slow machine stays well under this.
    assert!(started.elapsed().as_secs_f64() < 2.0);
}
