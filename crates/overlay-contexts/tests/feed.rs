//! The overlay feed: versioned, private, written only on change (plus a heartbeat).

use overlay_contexts::cards::{Director, Plan};
use overlay_contexts::eelog::LogContext;
use overlay_contexts::feed::{FEED_VERSION, Feed, FeedWriter};

const CLIENT: &str = include_str!("fixtures/eelog_client_fissure.log");
const HOST_SYN: &str = include_str!("fixtures/eelog_host_fissure_synthetic.log");

fn plan() -> Plan {
    serde_json::from_str(include_str!("fixtures/summary_overlay.json")).unwrap()
}

/// Every feed the run produces, one per log line, as JSON.
fn feeds(log: &str) -> Vec<String> {
    let mut ctx = LogContext::new();
    let mut d = Director::new(plan(), None);
    let mut out = Vec::new();
    for line in log.split('\n') {
        for e in ctx.feed(line) {
            d.on_event(&e, ctx.state(), e.t);
        }
        let now = ctx.state().t;
        let card = d.card(ctx.state(), now);
        out.push(serde_json::to_string(&Feed::new(ctx.state(), card.as_ref(), now)).unwrap());
    }
    out
}

#[test]
fn feeds_never_carry_names_ids_or_log_lines() {
    for log in [CLIENT, HOST_SYN] {
        for json in feeds(log) {
            for private in [
                "TestTenno",
                "Squadmate",
                "aaaaaaaaaaaaaaaaaaaa",
                "FFFFFFFFFFFFFFFFFFFF",
                "10.0.0.",
                "[Info]",
                "/Lotus/StoreItems/",
            ] {
                assert!(!json.contains(private), "{private} in {json}");
            }
        }
    }
}

#[test]
fn feed_shape_is_versioned_and_carries_the_card() {
    let mut ctx = LogContext::new();
    let mut d = Director::new(plan(), None);
    for line in CLIENT.split('\n') {
        if let Some(t) = line.split(' ').next().and_then(|h| h.parse::<f64>().ok())
            && t > 905.8
        {
            break;
        }
        for e in ctx.feed(line) {
            d.on_event(&e, ctx.state(), e.t);
        }
    }
    let card = d.card(ctx.state(), 905.8);
    let v: serde_json::Value =
        serde_json::to_value(Feed::new(ctx.state(), card.as_ref(), 1.0)).unwrap();
    assert_eq!(v["version"], FEED_VERSION);
    assert_eq!(v["context"], "loading");
    assert_eq!(v["squad"]["is_host"], false);
    assert_eq!(v["mission"]["fissure_era"], "Omnia");
    assert_eq!(v["card"]["kind"], "loading");
    assert_eq!(v["card"]["surface"], "top");
    let relic = v["card"]["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["label"] == "RELIC")
        .unwrap();
    assert!(
        relic["text"]
            .as_str()
            .unwrap()
            .contains("★ Kronen Prime Blade")
    );
    assert!(
        relic["markup"]
            .as_str()
            .unwrap()
            .contains("<span foreground=")
    );
}

#[test]
fn writer_writes_on_change_and_on_heartbeat_only() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("sub/overlay-feed.json");
    let mut w = FeedWriter::new(&path, 10.0);
    let st = overlay_contexts::eelog::State::default();
    assert!(w.write(Feed::new(&st, None, 100.0)).unwrap());
    assert!(!w.write(Feed::new(&st, None, 105.0)).unwrap()); // same content
    assert!(w.write(Feed::new(&st, None, 111.0)).unwrap()); // heartbeat
    let st2 = overlay_contexts::eelog::State {
        squad_count: 3,
        ..Default::default()
    };
    assert!(w.write(Feed::new(&st2, None, 112.0)).unwrap()); // changed
    let v: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(v["squad"]["count"], 3);
    assert!(!dir.path().join("sub/overlay-feed.json.tmp").exists());
}
