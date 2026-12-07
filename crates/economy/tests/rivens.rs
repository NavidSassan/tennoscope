use economy::{OwnedRiven, RivenAuction, RivenCatalog, RivenQuote, price_riven};
use warframe_market::MarketError;

const WEAPONS: &str = r#"{"apiVersion":"0.25.0","error":null,"data":[
 {"id":"5c5ca81696e8d2003834fd95","slug":"soma","gameRef":"/Lotus/Weapons/Tenno/Rifle/TennoAR",
  "group":"primary","rivenType":"rifle","disposition":1.15,"reqMasteryRank":6,"i18n":{"en":{"name":"Soma"}}},
 {"id":"5c5ca81696e8d2003834fd99","slug":"braton","gameRef":"/Lotus/Weapons/Tenno/Rifle/Rifle",
  "disposition":1.3,"i18n":{"en":{"name":"Braton"}}}
]}"#;

const ATTRIBUTES: &str = r#"{"data":[
 {"slug":"critical_chance","gameRef":"WeaponCritChanceMod"},
 {"slug":"critical_damage","gameRef":"WeaponCritDamageMod"},
 {"slug":"multishot","gameRef":"WeaponFireIterationsMod"},
 {"slug":"puncture_damage","gameRef":"WeaponPunctureDepthMod"}
]}"#;

/// The shape of a real v1 search result, owners replaced by placeholders.
const SEARCH: &str = r#"{"payload":{"auctions":[
 {"buyout_price":80,"starting_price":80,"visible":true,"closed":false,"is_direct_sell":true,
  "id":"6b0e754ed808ec05d3e1d020","owner":{"ingame_name":"SquadmateB","slug":"squadmateb","id":"aaaaaaaaaaaaaaaaaaaa0002","status":"ingame"},
  "item":{"type":"riven","weapon_url_name":"soma","re_rolls":4,"mod_rank":0,
   "attributes":[{"url_name":"critical_chance","positive":true,"value":120.1},
                 {"url_name":"critical_damage","positive":true,"value":90.0},
                 {"url_name":"puncture_damage","positive":false,"value":-50.0}]}},
 {"buyout_price":200,"visible":true,"closed":false,"is_direct_sell":true,
  "owner":{"ingame_name":"SquadmateC","status":"offline"},
  "item":{"weapon_url_name":"soma","re_rolls":0,
   "attributes":[{"url_name":"critical_damage","positive":true},{"url_name":"critical_chance","positive":true}]}},
 {"buyout_price":150,"visible":true,"closed":false,"is_direct_sell":true,
  "owner":{"ingame_name":"SquadmateD"},
  "item":{"weapon_url_name":"soma","attributes":[{"url_name":"multishot","positive":true}]}},
 {"buyout_price":20,"visible":true,"closed":false,"is_direct_sell":true,
  "item":{"weapon_url_name":"soma","attributes":[{"url_name":"puncture_damage","positive":true}]}},
 {"buyout_price":10,"visible":true,"closed":false,"is_direct_sell":false,
  "item":{"weapon_url_name":"soma","attributes":[]}},
 {"buyout_price":15,"visible":true,"closed":true,"is_direct_sell":true,
  "item":{"weapon_url_name":"soma","attributes":[]}},
 {"buyout_price":null,"visible":true,"closed":false,"is_direct_sell":true,
  "item":{"weapon_url_name":"soma","attributes":[]}},
 {"buyout_price":30,"visible":true,"closed":false,"is_direct_sell":true,
  "item":{"weapon_url_name":"braton","attributes":[]}}
]}}"#;

fn catalog() -> RivenCatalog {
    RivenCatalog::from_responses(WEAPONS.as_bytes(), ATTRIBUTES.as_bytes()).unwrap()
}

fn soma_crit() -> OwnedRiven {
    OwnedRiven {
        path: "/Lotus/Upgrades/Mods/Randomized/LotusRifleRandomModRare".to_owned(),
        compat: Some("/Lotus/Weapons/Tenno/Rifle/TennoAR".to_owned()),
        level: Some(8),
        rerolls: Some(3),
        buffs: vec![
            ("WeaponCritDamageMod".to_owned(), 412_000_000),
            ("WeaponCritChanceMod".to_owned(), 655_000_000),
        ],
        curses: vec![("WeaponPunctureDepthMod".to_owned(), 300_000_000)],
    }
}

#[test]
fn only_open_direct_sales_with_a_buyout_are_read() {
    let auctions = RivenAuction::parse_search(SEARCH.as_bytes()).unwrap();
    let prices: Vec<u32> = auctions.iter().map(|auction| auction.buyout).collect();
    assert_eq!(prices, [80, 200, 150, 20, 30]);
}

#[test]
fn a_riven_is_priced_against_its_weapon_and_against_the_same_rolls() {
    let auctions = RivenAuction::parse_search(SEARCH.as_bytes()).unwrap();
    let price = price_riven(&soma_crit(), &catalog(), Some(&auctions), None);
    assert_eq!(price.weapon_name.as_deref(), Some("Soma"));
    assert!(!price.veiled);
    // Four soma sales; the braton one is another weapon's market.
    assert_eq!(
        price.weapon,
        Some(RivenQuote {
            sample: 4,
            lowest: 20,
            median: 80
        })
    );
    // CC + CD in either order, whatever the curse: the 80p and 200p listings.
    assert_eq!(
        price.similar,
        Some(RivenQuote {
            sample: 2,
            lowest: 80,
            median: 80
        })
    );
}

#[test]
fn a_roll_the_market_cannot_name_has_no_peers_but_keeps_the_weapon_quote() {
    let mut riven = soma_crit();
    riven.buffs.push(("WeaponSomethingNewMod".to_owned(), 1));
    let auctions = RivenAuction::parse_search(SEARCH.as_bytes()).unwrap();
    let price = price_riven(&riven, &catalog(), Some(&auctions), None);
    assert_eq!(price.similar, None);
    assert_eq!(price.weapon.map(|quote| quote.sample), Some(4));
}

#[test]
fn a_veiled_riven_keeps_the_daily_price_and_needs_no_auction() {
    let veiled = OwnedRiven {
        path: "/Lotus/Upgrades/Mods/Randomized/RawRifleRandomMod".to_owned(),
        ..OwnedRiven::default()
    };
    let price = price_riven(&veiled, &catalog(), None, Some(55));
    assert!(price.veiled);
    assert_eq!(
        (price.weapon, price.similar, price.daily),
        (None, None, Some(55))
    );
}

#[test]
fn a_failed_or_missing_search_lists_the_riven_without_an_auction_price() {
    let price = price_riven(&soma_crit(), &catalog(), None, None);
    assert_eq!(price.weapon_name.as_deref(), Some("Soma"));
    assert_eq!((price.weapon, price.similar), (None, None));
    assert_eq!(
        RivenAuction::parse_search(b"{\"error\":\"gone\"}"),
        Err(MarketError::Malformed)
    );
}

/// Nothing about the sellers survives the parse.
#[test]
fn no_seller_name_or_id_survives_the_parse() {
    let auctions = RivenAuction::parse_search(SEARCH.as_bytes()).unwrap();
    let rendered = format!("{auctions:?}");
    for leaked in [
        "Squadmate",
        "aaaaaaaaaaaaaaaaaaaa",
        "6b0e754ed808ec05d3e1d020",
    ] {
        assert!(!rendered.contains(leaked), "{leaked} leaked: {rendered}");
    }
}
