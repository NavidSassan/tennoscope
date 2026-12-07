//! Live checks against the real sources. Ignored: they need the network. Run with
//! `cargo test -p planner-resets --test live -- --ignored --nocapture`.

use planner_resets::sources::{
    ARBITRATION_SHOP, GLAST_SHOP, TESHIN_SHOP, http_get, parse_circuit, parse_glast_timer,
    parse_syndicates, parse_vendor, wiki_wikitext_url, wikitext,
};
use planner_resets::vendors::norm;
use warframe_domain::peplus_url;

#[test]
#[ignore = "network"]
fn the_pinned_exports_parse() {
    let syn = parse_syndicates(&http_get(&peplus_url("ExportSyndicates.json")).unwrap()).unwrap();
    let sm = &syn["SteelMeridianSyndicate"];
    assert_eq!(sm.daily_key.as_deref(), Some("DailyAffiliation"));
    assert_eq!(sm.rank_max(5), Some(372_000));
    assert!(
        sm.favours
            .iter()
            .any(|f| f.path.ends_with("RandomSyndicateProjectionPack"))
    );
    let vendors = http_get(&peplus_url("ExportVendors.json")).unwrap();
    let teshin = parse_vendor(&vendors, TESHIN_SHOP, true).unwrap();
    let glast = parse_vendor(&vendors, GLAST_SHOP, false).unwrap();
    println!(
        "syndicates {}, teshin permanent {}, glast {}",
        syn.len(),
        teshin.len(),
        glast.len()
    );
    assert!(teshin.len() > 10);
    assert_eq!(glast.len(), 5);
    assert!(glast.iter().all(|g| g.cost == 40));
    let arbi = parse_vendor(&vendors, ARBITRATION_SHOP, false).unwrap();
    assert!(arbi.len() > 40, "Arbitration Honors: {}", arbi.len());
}

#[test]
#[ignore = "network"]
fn the_wiki_tables_agree_with_the_live_feed() {
    let circuit =
        parse_circuit(&wikitext(&http_get(&wiki_wikitext_url("The_Circuit")).unwrap()).unwrap())
            .unwrap();
    assert_eq!(circuit.normal.weeks.len(), 11);
    assert_eq!(circuit.steel_path.weeks.len(), 9);
    let timer = parse_glast_timer(
        &wikitext(&http_get(&wiki_wikitext_url("Tenet_Weapons")).unwrap()).unwrap(),
    )
    .unwrap();
    println!("glast {timer:?}");

    let ws: serde_json::Value =
        serde_json::from_slice(&http_get("https://api.warframestat.us/pc/?language=en").unwrap())
            .unwrap();
    let now = planner_resets::sources::now_unix();
    let f = planner_resets::vendors::circuit_forecast(
        &planner_resets::World::default(),
        Some(&circuit),
        &|_, _| false,
        now,
    );
    for c in ws["duviriCycle"]["choices"].as_array().unwrap() {
        let mut live: Vec<String> = c["choices"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| norm(s.as_str().unwrap()))
            .collect();
        let week = if c["category"] == "normal" {
            &f[0].normal
        } else {
            &f[0].steel_path
        };
        let mut derived: Vec<String> = week.iter().map(|c| norm(&c.name)).collect();
        live.sort();
        derived.sort();
        assert_eq!(
            derived, live,
            "{} from the wiki anchor alone",
            c["category"]
        );
    }
}
