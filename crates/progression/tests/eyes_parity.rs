//! Parity with Dominik's plan.py on a real account copy. Needs the eyes bundle (a scrubbed DB
//! copy, the catalog and plan.py's summary.json), which holds personal data and is never
//! committed: `PROGRESSION_EYES_DIR=<dir> cargo test -p progression -- --ignored`.

use std::path::PathBuf;

use progression::{Account, Catalog, GearState, HeldRow, Source, progression};

fn eyes_dir() -> PathBuf {
    PathBuf::from(std::env::var_os("PROGRESSION_EYES_DIR").expect("set PROGRESSION_EYES_DIR"))
}

fn rows(dir: &std::path::Path) -> Vec<HeldRow> {
    let db = rusqlite::Connection::open_with_flags(
        dir.join("tennoscope-copy.sqlite3"),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )
    .expect("db copy opens");
    let mut query = db
        .prepare("SELECT item_id, quantity, mastered FROM inventory")
        .expect("inventory table");
    query
        .query_map([], |row| {
            Ok(HeldRow {
                path: row.get(0)?,
                quantity: row.get(1)?,
                mastered: row.get::<_, i64>(2)? != 0,
            })
        })
        .expect("rows")
        .collect::<Result<_, _>>()
        .expect("rows read")
}

#[test]
#[ignore = "needs the eyes bundle"]
fn core_gear_matches_plan_py() {
    let dir = eyes_dir();
    let catalog = Catalog::from_json(
        &std::fs::read(dir.join("catalog-generation.json")).expect("catalog read"),
    )
    .expect("catalog parses");
    let summary: serde_json::Value =
        serde_json::from_slice(&std::fs::read(dir.join("summary.json")).expect("summary read"))
            .expect("summary parses");
    let report = progression(&catalog, &rows(&dir), &Account::default());

    // plan.py's scope: gear without modular parts.
    let core = [
        Source::Warframes,
        Source::Primary,
        Source::Secondary,
        Source::Melee,
        Source::Companions,
        Source::Archwing,
    ];
    // plan.py's scope is WFCD's masterable core gear. That includes the Sirocco, which this
    // counts with the Amps, and leaves out Venari and the Plexus, which WFCD misfiles.
    let sirocco = "/Lotus/Weapons/Operator/Pistols/DrifterPistol/DrifterPistolPlayerWeapon";
    let outside = [
        "/Lotus/Powersuits/Khora/Kavat/KhoraKavatPowerSuit",
        "/Lotus/Powersuits/Khora/Kavat/KhoraPrimeKavatPowerSuit",
        "/Lotus/Types/Game/CrewShip/RailJack/DefaultHarness",
    ];
    let in_scope = |line: &&progression::GearLine| {
        (core.contains(&line.source) || line.path == sirocco)
            && !outside.contains(&line.path.as_str())
    };
    // plan.py counts a mastered item as done and every other one at its full XP.
    let (mut done, mut total, mut xp_left) = (0_u32, 0_u32, 0_u64);
    for line in report.gear.iter().filter(in_scope) {
        total += 1;
        if line.state == GearState::Mastered {
            done += 1;
        } else {
            xp_left += u64::from(line.xp);
        }
    }
    let mastery = &summary["mastery"];
    assert_eq!(u64::from(done), mastery["done"].as_u64().expect("done"));
    assert_eq!(u64::from(total), mastery["total"].as_u64().expect("total"));
    assert_eq!(xp_left, mastery["xp_left"].as_u64().expect("xp_left"));
    assert_eq!((done, total, xp_left), (422, 777, 1_334_000));

    let mut level: Vec<&str> = report
        .level_these()
        .filter(in_scope)
        .map(|line| line.name.as_str())
        .collect();
    level.sort_unstable();
    let expected: Vec<&str> = summary["level"]
        .as_array()
        .expect("level list")
        .iter()
        .map(|name| name.as_str().expect("name"))
        .collect();
    assert_eq!(level, expected);

    // Without affinity, a modular part the row doesn't flag mastered stays unknown, not missing.
    assert!(
        report
            .gear
            .iter()
            .filter(|line| line.source == Source::Amp)
            .all(|line| line.state == GearState::Unknown || line.state == GearState::Mastered)
    );
}
