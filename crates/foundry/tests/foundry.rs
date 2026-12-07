use std::collections::BTreeMap;

use foundry::{
    ActiveBuild, Catalog, Farm, FarmOption, FoundryInput, FoundryView, MissingPart, ResourceNeed,
    SetProgress, SetState, card, orbiter_line, view,
};

const HOUR: i64 = 3_600_000;
const NOW: i64 = 1_765_000_000_000;

struct TestCatalog;

impl Catalog for TestCatalog {
    fn name(&self, path: &str) -> Option<String> {
        let name = match path {
            "/Lotus/Powersuits/Gauss/GaussPrime" => "Gauss Prime",
            "/Lotus/Powersuits/Garuda/Garuda" => "Garuda",
            "/Lotus/Weapons/BroncoPrime" => "Bronco Prime",
            "/Lotus/Powersuits/Garuda/GarudaSystemsComponent" => "Garuda Systems",
            "/Lotus/Types/Recipes/Garuda/GarudaBlueprint" => "Garuda Blueprint",
            "/Lotus/Types/Recipes/Garuda/GarudaChassisBlueprint" => "Garuda Chassis Blueprint",
            "/Lotus/Types/Recipes/Garuda/GarudaSystemsBlueprint" => "Garuda Systems Blueprint",
            "/Lotus/Types/Recipes/Mios/MiosBlueprint" => "Mios Blueprint",
            "/Lotus/Types/Items/Forma" => "Forma",
            _ => return None,
        };
        Some(name.to_owned())
    }

    fn result(&self, recipe: &str) -> Option<String> {
        let result = match recipe {
            "/Lotus/Types/Recipes/GaussPrimeBlueprint" => "/Lotus/Powersuits/Gauss/GaussPrime",
            "/Lotus/Types/Recipes/FormaBlueprint" => "/Lotus/Types/Items/Forma",
            // Known recipe whose result the catalog can't name.
            "/Lotus/Types/Recipes/OddThingBlueprint" => "/Lotus/Types/Items/OddThing",
            "/Lotus/Types/Recipes/Weapons/BroncoPrimeBlueprint" => "/Lotus/Weapons/BroncoPrime",
            "/Lotus/Types/Recipes/Garuda/GarudaSystemsBlueprint" => {
                "/Lotus/Powersuits/Garuda/GarudaSystemsComponent"
            }
            _ => return None,
        };
        Some(result.to_owned())
    }
}

fn build(recipe: &str, completes_at_ms: Option<i64>) -> ActiveBuild {
    ActiveBuild {
        recipe: recipe.to_owned(),
        completes_at_ms,
    }
}

fn res(path: &str, held: u64, needed: u64) -> ResourceNeed {
    ResourceNeed {
        path: format!("/Lotus/Types/Items/MiscItems/{path}"),
        name: path.to_owned(),
        held,
        needed,
    }
}

fn set(name: &str, state: SetState) -> SetProgress {
    SetProgress {
        path: format!("/Lotus/Test/{}", name.replace(' ', "")),
        name: name.to_owned(),
        state,
        parts_held: 4.0,
        parts_needed: 4.0,
        missing_parts: Vec::new(),
        build_resources: Vec::new(),
        credits_needed: 0,
        to_build: Vec::new(),
        awaiting: Vec::new(),
        blueprint: Some(format!(
            "/Lotus/Types/Recipes/{}Blueprint",
            name.replace(' ', "")
        )),
    }
}

fn missing(n: usize) -> Vec<MissingPart> {
    (0..n)
        .map(|i| MissingPart {
            path: format!("/Lotus/Test/Part{i}"),
            name: format!("Part {i}"),
            held: 0,
            needed: 1,
        })
        .collect()
}

struct Case {
    now_ms: i64,
    builds: Option<Vec<ActiveBuild>>,
    sets: Vec<SetProgress>,
    credits: Option<u64>,
    farm: BTreeMap<String, Farm>,
}

impl Case {
    fn new() -> Self {
        Self {
            now_ms: NOW,
            builds: Some(Vec::new()),
            sets: Vec::new(),
            credits: Some(1_000_000),
            farm: BTreeMap::new(),
        }
    }

    fn view(&self) -> FoundryView {
        view(&FoundryInput {
            now_ms: self.now_ms,
            builds: self.builds.as_deref(),
            sets: &self.sets,
            credits: self.credits,
            farm: &self.farm,
            catalog: &TestCatalog,
        })
    }
}

fn names<'a>(list: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    list.into_iter().map(str::to_owned).collect()
}

fn farm(summary: &str, options: &[(&str, f64)]) -> Farm {
    Farm {
        summary: Some(summary.to_owned()),
        options: options
            .iter()
            .map(|(place, per_run)| FarmOption {
                place: (*place).to_owned(),
                label: format!("{place} label"),
                per_run: *per_run,
            })
            .collect(),
    }
}

// ---- what is in the Foundry -----------------------------------------------------------------

#[test]
fn builds_are_named_by_result_and_ordered_ready_first_then_by_time() {
    let mut case = Case::new();
    case.builds = Some(vec![
        build("/Lotus/Types/Recipes/FormaBlueprint", Some(NOW + 2 * HOUR)),
        build("/Lotus/Types/Recipes/Garuda/GarudaChassisBlueprint", None),
        build("/Lotus/Types/Recipes/GaussPrimeBlueprint", Some(NOW - HOUR)),
        build("/Lotus/Types/Recipes/FormaBlueprint", Some(NOW + HOUR)),
        // Exactly now counts as finished.
        build("/Lotus/Types/Recipes/Mios/MiosBlueprint", Some(NOW)),
    ]);
    let v = case.view();
    assert!(v.available && v.builds_known);
    let got: Vec<_> = v
        .builds
        .iter()
        .map(|b| (b.name.as_str(), b.ready, b.completes_at_ms))
        .collect();
    assert_eq!(
        got,
        vec![
            ("Gauss Prime", true, Some(NOW - HOUR)),
            ("Mios Blueprint", true, Some(NOW)),
            ("Forma", false, Some(NOW + HOUR)),
            ("Forma", false, Some(NOW + 2 * HOUR)),
            // No result known: the blueprint's own name. Unknown time: last, never ready.
            ("Garuda Chassis Blueprint", false, None),
        ]
    );
    assert_eq!(
        v.builds[0].result.as_deref(),
        Some("/Lotus/Powersuits/Gauss/GaussPrime")
    );
}

#[test]
fn unnamed_builds_fall_back_to_the_path_stem() {
    let mut case = Case::new();
    case.builds = Some(vec![
        build("/Lotus/Types/Recipes/OddThingBlueprint", Some(NOW + HOUR)),
        build(
            "/Lotus/Types/Recipes/Weapons/LexPrimeBarrelBlueprint",
            Some(NOW + 2 * HOUR),
        ),
    ]);
    let v = case.view();
    let got: Vec<_> = v.builds.iter().map(|b| b.name.as_str()).collect();
    assert_eq!(got, vec!["Odd Thing", "Lex Prime Barrel Blueprint"]);
}

#[test]
fn unknown_builds_are_not_reported_as_empty() {
    let mut case = Case::new();
    case.builds = None;
    let v = case.view();
    assert!(!v.builds_known);
    assert!(v.builds.is_empty());
}

// ---- next builds: ready or short --------------------------------------------------------------

#[test]
fn a_set_with_every_part_resource_and_credit_is_ready() {
    let mut case = Case::new();
    let mut garuda = set("Garuda", SetState::AllParts);
    garuda.build_resources = vec![res("Morphics", 5, 5)];
    garuda.credits_needed = 50_000;
    case.credits = Some(50_000);
    case.sets = vec![garuda];
    let v = case.view();
    assert_eq!(v.ready.len(), 1);
    assert!(v.blocked.is_empty());
    assert_eq!(v.ready[0].credits_short, Some(0));
    assert!(v.ready[0].short.is_empty());
}

#[test]
fn start_names_unbuilt_components_before_the_main_blueprint() {
    let mut case = Case::new();
    let mut garuda = set("Garuda", SetState::AllParts);
    garuda.to_build = names([
        "/Lotus/Types/Recipes/Garuda/GarudaSystemsBlueprint",
        "/Lotus/Types/Recipes/Garuda/GarudaChassisBlueprint",
    ]);
    garuda.blueprint = Some("/Lotus/Types/Recipes/Garuda/GarudaBlueprint".to_owned());
    let mut mios = set("Mios", SetState::AllParts);
    mios.blueprint = Some("/Lotus/Types/Recipes/Mios/MiosBlueprint".to_owned());
    case.sets = vec![garuda, mios];
    let v = case.view();
    let start: Vec<Vec<&str>> = v
        .ready
        .iter()
        .map(|b| b.start.iter().map(|s| s.name.as_str()).collect())
        .collect();
    assert_eq!(
        start,
        vec![
            // By result when the catalog knows it, else the blueprint's name without "Blueprint";
            // the main blueprint is the set itself.
            vec!["Garuda Systems", "Garuda Chassis"],
            vec!["Mios"],
        ]
    );
}

#[test]
fn credits_count_toward_readiness() {
    let mut case = Case::new();
    let mut garuda = set("Garuda", SetState::AllParts);
    // Main recipe plus three components still to build.
    garuda.credits_needed = 25_000 + 3 * 15_000;
    case.sets = vec![garuda];
    case.credits = Some(60_000);
    let v = case.view();
    assert!(v.ready.is_empty());
    assert_eq!(v.blocked.len(), 1);
    assert_eq!(v.blocked[0].credits_short, Some(10_000));
    assert!(v.blocked[0].short.is_empty());
}

#[test]
fn an_unknown_wallet_does_not_block_but_reports_unknown() {
    let mut case = Case::new();
    let mut garuda = set("Garuda", SetState::AllParts);
    garuda.credits_needed = 70_000;
    case.sets = vec![garuda];
    case.credits = None;
    let v = case.view();
    assert_eq!(v.ready.len(), 1);
    assert_eq!(v.ready[0].credits_short, None);
    let c = v.credits.expect("credits needed");
    assert_eq!((c.needed, c.held, c.short), (70_000, None, None));
}

#[test]
fn sub_build_resources_count_toward_readiness() {
    // F4's total includes each component still held as a blueprint: 2 Neurodes for the main
    // recipe plus 1 for the neuroptics makes 3, and only 2 are held.
    let mut case = Case::new();
    let mut gauss = set("Gauss Prime", SetState::AllParts);
    gauss.build_resources = vec![res("Neurodes", 2, 3), res("Morphics", 9, 1)];
    case.sets = vec![gauss];
    let v = case.view();
    assert!(v.ready.is_empty());
    let short: Vec<_> = v.blocked[0]
        .short
        .iter()
        .map(|s| (s.name.as_str(), s.needed, s.held, s.short))
        .collect();
    assert_eq!(short, vec![("Neurodes", 3, 2, 1)]);
}

#[test]
fn only_sets_with_every_part_are_next_builds() {
    let mut case = Case::new();
    let mut some = set("Some", SetState::SomeParts);
    some.missing_parts = missing(1);
    case.sets = vec![
        some,
        set("Building", SetState::Building),
        set("Built", SetState::Built),
        set("Mastered", SetState::Mastered),
        set("NotStarted", SetState::NotStarted),
    ];
    let v = case.view();
    assert!(v.ready.is_empty() && v.blocked.is_empty());
}

#[test]
fn next_builds_sort_by_name_and_blocked_by_fewest_shortages() {
    let mut case = Case::new();
    let mut two = set("Aklex", SetState::AllParts);
    two.build_resources = vec![res("Neurodes", 0, 1), res("Morphics", 0, 1)];
    let mut one = set("Zephyr", SetState::AllParts);
    one.build_resources = vec![res("Neurodes", 0, 1)];
    case.sets = vec![
        set("Mios", SetState::AllParts),
        two,
        one,
        set("Garuda", SetState::AllParts),
    ];
    let v = case.view();
    let ready: Vec<_> = v.ready.iter().map(|b| b.name.as_str()).collect();
    let blocked: Vec<_> = v.blocked.iter().map(|b| b.name.as_str()).collect();
    assert_eq!(ready, vec!["Garuda", "Mios"]);
    assert_eq!(blocked, vec!["Zephyr", "Aklex"]);
}

// ---- parts still in the Foundry (review round 1) -------------------------------------------------

const SYSTEMS: &str = "/Lotus/Types/Recipes/Garuda/GarudaSystemsBlueprint";

#[test]
fn a_set_waiting_on_a_building_part_is_not_started_anywhere() {
    // Every part counts as held, but Garuda Systems is still building and nothing else covers it.
    let mut case = Case::new();
    case.builds = Some(vec![build(SYSTEMS, Some(NOW + 2 * HOUR))]);
    let mut garuda = set("Garuda", SetState::AllParts);
    garuda.awaiting = names([SYSTEMS]);
    case.sets = vec![garuda];
    let v = case.view();
    assert!(v.ready.is_empty() && v.blocked.is_empty());
    assert_eq!(v.waiting.len(), 1);
    assert!(v.waiting[0].start.is_empty());
    let awaited: Vec<_> = v.waiting[0]
        .awaiting
        .iter()
        .map(|a| (a.name.as_str(), a.completes_at_ms))
        .collect();
    assert_eq!(awaited, vec![("Garuda Systems", Some(NOW + 2 * HOUR))]);
    assert_eq!(card(&v, NOW), None, "nothing to build or claim yet");
    assert_eq!(orbiter_line(&v, NOW), None);
    // Once the part finishes, the card says to claim it, never to build Garuda.
    let c = card(&v, NOW + 2 * HOUR).expect("card");
    assert_eq!(
        c.rows,
        vec![("READY".to_owned(), "Garuda Systems".to_owned())]
    );
}

const CHASSIS: &str = "/Lotus/Types/Recipes/Garuda/GarudaChassisBlueprint";

#[test]
fn a_sibling_component_starts_while_another_part_builds() {
    // Systems is building; Chassis is held only as a blueprint and needs nothing from Systems.
    let mut case = Case::new();
    case.builds = Some(vec![build(SYSTEMS, Some(NOW + 2 * HOUR))]);
    let mut garuda = set("Garuda", SetState::AllParts);
    garuda.awaiting = names([SYSTEMS]);
    garuda.to_build = names([CHASSIS]);
    case.sets = vec![garuda];
    let v = case.view();
    assert!(v.ready.is_empty());
    let start: Vec<_> = v.waiting[0].start.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(start, vec!["Garuda Chassis"], "never the main blueprint");
    assert_eq!(
        card(&v, NOW).expect("card").rows,
        vec![("BUILD NOW".to_owned(), "Garuda Chassis".to_owned())]
    );
    assert_eq!(
        orbiter_line(&v, NOW).as_deref(),
        Some("Build Garuda Chassis")
    );
    // Short on resources: nothing to start yet.
    case.sets[0].build_resources = vec![res("Morphics", 0, 1)];
    assert_eq!(orbiter_line(&case.view(), NOW), None);
}

const BRONCO: &str = "/Lotus/Types/Recipes/Weapons/BroncoPrimeBlueprint";

#[test]
fn a_recipe_in_the_foundry_cannot_start_again_but_a_different_one_can() {
    // Akbronco Prime needs two Bronco Prime: one is building, the second is still a blueprint.
    // Garuda's Chassis is a different recipe and can start next to the building Systems.
    let mut case = Case::new();
    case.builds = Some(vec![
        build(BRONCO, Some(NOW + HOUR)),
        build(SYSTEMS, Some(NOW + HOUR)),
    ]);
    let mut akbronco = set("Akbronco Prime", SetState::AllParts);
    akbronco.awaiting = names([BRONCO]);
    akbronco.to_build = names([BRONCO, BRONCO]);
    let mut garuda = set("Garuda", SetState::AllParts);
    garuda.awaiting = names([SYSTEMS]);
    garuda.to_build = names([CHASSIS]);
    case.sets = vec![akbronco, garuda];
    let v = case.view();
    let starts: Vec<(&str, Vec<&str>)> = v
        .waiting
        .iter()
        .map(|w| {
            (
                w.name.as_str(),
                w.start.iter().map(|s| s.name.as_str()).collect(),
            )
        })
        .collect();
    assert_eq!(
        starts,
        vec![
            ("Akbronco Prime", vec![]),
            ("Garuda", vec!["Garuda Chassis"]),
        ]
    );
    assert_eq!(v.waiting[0].awaiting.len(), 1, "one awaited row per recipe");
    assert_eq!(
        orbiter_line(&v, NOW).as_deref(),
        Some("Build Garuda Chassis")
    );
}

#[test]
fn a_finished_unclaimed_build_still_blocks_its_recipe() {
    // A claimable copy still occupies its recipe, and a set without `awaiting` from F4 learns it
    // from the timer list.
    let mut case = Case::new();
    case.builds = Some(vec![build(BRONCO, Some(NOW - HOUR))]);
    let mut akbronco = set("Akbronco Prime", SetState::AllParts);
    akbronco.to_build = names([BRONCO, BRONCO]);
    case.sets = vec![akbronco];
    let v = case.view();
    assert!(v.ready.is_empty());
    assert!(v.waiting[0].start.is_empty());
    assert_eq!(
        card(&v, NOW).expect("card").rows,
        vec![("READY".to_owned(), "Bronco Prime".to_owned())]
    );
}

#[test]
fn an_unknown_build_list_still_respects_awaiting() {
    let mut case = Case::new();
    case.builds = None;
    let mut akbronco = set("Akbronco Prime", SetState::AllParts);
    akbronco.awaiting = names([BRONCO]);
    akbronco.to_build = names([BRONCO]);
    case.sets = vec![akbronco];
    assert!(case.view().waiting[0].start.is_empty());
}

#[test]
fn repeated_component_blueprints_are_one_start() {
    let mut case = Case::new();
    let mut akbronco = set("Akbronco Prime", SetState::AllParts);
    akbronco.to_build = names([BRONCO, BRONCO]);
    case.sets = vec![akbronco];
    let v = case.view();
    let start: Vec<_> = v.ready[0].start.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(start, vec!["Bronco Prime"]);
}

#[test]
fn surfaces_offer_competing_ready_sets_as_one_choice() {
    // Three Cells held; each set needs three: either one, never both.
    let mut case = Case::new();
    let mut s0 = set("Set0", SetState::AllParts);
    s0.build_resources = vec![res("Cell", 3, 3)];
    let mut s1 = set("Set1", SetState::AllParts);
    s1.build_resources = vec![res("Cell", 3, 3)];
    case.sets = vec![s0, s1];
    let v = case.view();
    assert!(!v.ready_together);
    assert_eq!(
        card(&v, NOW).expect("card").rows,
        vec![("BUILD NOW".to_owned(), "Set0 (or 1 more)".to_owned())]
    );
    assert_eq!(
        orbiter_line(&v, NOW).as_deref(),
        Some("Build Set0 (or 1 more)")
    );
}

#[test]
fn a_building_copy_does_not_hold_back_a_set_with_enough_built_copies() {
    // F4 leaves the part out of `awaiting` when built copies already cover it.
    let mut case = Case::new();
    case.builds = Some(vec![build(SYSTEMS, Some(NOW + HOUR))]);
    case.sets = vec![set("Garuda", SetState::AllParts)];
    let v = case.view();
    assert_eq!(v.ready.len(), 1);
    assert!(v.waiting.is_empty());
}

#[test]
fn surfaces_name_the_component_to_start_not_the_set() {
    let mut case = Case::new();
    let mut garuda = set("Garuda", SetState::AllParts);
    garuda.to_build = names([SYSTEMS]);
    case.sets = vec![garuda, set("Mios", SetState::AllParts)];
    let v = case.view();
    assert_eq!(
        card(&v, NOW).expect("card").rows,
        vec![("BUILD NOW".to_owned(), "Garuda Systems, Mios".to_owned())]
    );
    assert_eq!(
        orbiter_line(&v, NOW).as_deref(),
        Some("Build Garuda Systems, Mios")
    );
}

// ---- shared stock (review round 1) ------------------------------------------------------------

#[test]
fn missions_share_their_yield_between_blocked_sets() {
    // Two sets need 3 Cells each, none held; three runs earn three Cells: enough for one.
    let mut case = Case::new();
    let mut s0 = set("Set0", SetState::AllParts);
    s0.build_resources = vec![res("Cell", 0, 3)];
    let mut s1 = set("Set1", SetState::AllParts);
    s1.build_resources = vec![res("Cell", 0, 3)];
    case.sets = vec![s0, s1];
    case.farm.insert(
        "/Lotus/Types/Items/MiscItems/Cell".to_owned(),
        farm("cells", &[("R", 1.0)]),
    );
    let m = case.view().missions.expect("plan");
    assert!(m.covers.is_empty(), "3 of 6 short");
    let unblocks: Vec<_> = m.unblocks.iter().map(|n| n.name.as_str()).collect();
    assert_eq!(unblocks, vec!["Set0"]);
}

#[test]
fn missions_share_the_wallet_between_blocked_sets() {
    let mut case = Case::new();
    let mut s0 = set("Set0", SetState::AllParts);
    s0.build_resources = vec![res("Cell", 0, 1)];
    s0.credits_needed = 30_000;
    let mut s1 = set("Set1", SetState::AllParts);
    s1.build_resources = vec![res("Cell", 0, 1)];
    s1.credits_needed = 30_000;
    case.sets = vec![s0, s1];
    case.credits = Some(50_000);
    case.farm.insert(
        "/Lotus/Types/Items/MiscItems/Cell".to_owned(),
        farm("cells", &[("R", 1.0)]),
    );
    let m = case.view().missions.expect("plan");
    assert_eq!(m.covers.len(), 1, "2 Cells short, 3 runs");
    assert_eq!(m.unblocks.len(), 1, "50,000 credits pay for one");
}

#[test]
fn ready_sets_competing_for_stock_are_flagged_as_alternatives() {
    let mut case = Case::new();
    let mut a = set("A", SetState::AllParts);
    a.build_resources = vec![res("Cell", 3, 3)];
    let mut b = set("B", SetState::AllParts);
    b.build_resources = vec![res("Cell", 3, 2)];
    case.sets = vec![a, b];
    let v = case.view();
    assert_eq!(v.ready.len(), 2);
    assert!(!v.ready_together);
    case.sets[1].build_resources = vec![res("Morphics", 1, 1)];
    assert!(case.view().ready_together);
}

// ---- total shortfall (plan.py ResourceShortfallTest, plus credits and scope) ---------------------

#[test]
fn shortfall_is_total_need_minus_stock_once() {
    let mut case = Case::new();
    let mut mios = set("Mios", SetState::AllParts);
    mios.build_resources = vec![res("Mutagen Mass", 3, 4)];
    let mut dss = set("Dark Split-Sword", SetState::AllParts);
    dss.build_resources = vec![res("Mutagen Mass", 3, 10)];
    case.sets = vec![mios, dss];
    let v = case.view();
    assert_eq!(v.shortfall.len(), 1);
    let s = &v.shortfall[0];
    assert_eq!((s.needed, s.held, s.short), (14, 3, 11));
    let for_items: Vec<_> = s.for_items.iter().map(|n| n.name.as_str()).collect();
    assert_eq!(for_items, vec!["Mios", "Dark Split-Sword"]);
}

#[test]
fn shortfall_lists_only_short_resources_and_counts_ones_stock_covers_alone() {
    let mut case = Case::new();
    let mut a = set("A", SetState::AllParts);
    a.build_resources = vec![res("X", 3, 2), res("Z", 5, 5)];
    let mut b = set("B", SetState::AllParts);
    b.build_resources = vec![res("X", 3, 10), res("Y", 0, 1)];
    case.sets = vec![a, b];
    let v = case.view();
    let got: Vec<_> = v
        .shortfall
        .iter()
        .map(|s| (s.name.as_str(), s.short))
        .collect();
    // X: 12 needed - 3 held. Y: 1. Z is covered. Sorted by how many sets need it, then name.
    assert_eq!(got, vec![("X", 9), ("Y", 1)]);
}

#[test]
fn shortfall_scope_adds_sets_one_part_away_with_progress() {
    let mut case = Case::new();
    let mut near = set("Near", SetState::SomeParts);
    near.missing_parts = missing(1);
    near.parts_held = 3.0;
    near.build_resources = vec![res("Orokin Cell", 0, 2)];
    let mut far = set("Far", SetState::SomeParts);
    far.missing_parts = missing(2);
    far.parts_held = 2.0;
    far.build_resources = vec![res("Orokin Cell", 0, 5)];
    let mut empty = set("Empty", SetState::SomeParts);
    empty.missing_parts = missing(1);
    empty.parts_held = 0.0;
    empty.build_resources = vec![res("Orokin Cell", 0, 7)];
    let mut building = set("Building", SetState::Building);
    building.build_resources = vec![res("Orokin Cell", 0, 11)];
    case.sets = vec![near, far, empty, building];
    let v = case.view();
    assert_eq!(v.shortfall.len(), 1);
    assert_eq!(v.shortfall[0].needed, 2);
    assert!(v.ready.is_empty() && v.blocked.is_empty());
}

#[test]
fn credit_shortfall_totals_the_scope_against_the_wallet() {
    let mut case = Case::new();
    let mut a = set("A", SetState::AllParts);
    a.credits_needed = 30_000;
    let mut b = set("B", SetState::AllParts);
    b.credits_needed = 40_000;
    let mut near = set("Near", SetState::SomeParts);
    near.missing_parts = missing(1);
    near.credits_needed = 5_000;
    case.sets = vec![a, b, near];
    case.credits = Some(50_000);
    let v = case.view();
    // Each fits alone, so both are ready; together they need more than the wallet.
    assert_eq!(v.ready.len(), 2);
    let c = v.credits.expect("credits");
    assert_eq!(
        (c.needed, c.held, c.short),
        (75_000, Some(50_000), Some(25_000))
    );
    assert_eq!(c.for_items.len(), 3);
}

#[test]
fn no_credit_line_when_nothing_in_scope_needs_credits() {
    let mut case = Case::new();
    case.sets = vec![set("A", SetState::AllParts)];
    assert_eq!(case.view().credits, None);
}

#[test]
fn shortfall_carries_where_to_farm() {
    let mut case = Case::new();
    let mut a = set("A", SetState::AllParts);
    a.build_resources = vec![res("Neurodes", 0, 2), res("Morphics", 0, 1)];
    case.sets = vec![a];
    case.farm.insert(
        "/Lotus/Types/Items/MiscItems/Neurodes".to_owned(),
        farm("~4 runs of Earth/Eurasia", &[("Earth/Eurasia", 0.5)]),
    );
    let v = case.view();
    let got: Vec<_> = v
        .shortfall
        .iter()
        .map(|s| (s.name.as_str(), s.farm.as_deref()))
        .collect();
    assert_eq!(
        got,
        vec![
            ("Morphics", None),
            ("Neurodes", Some("~4 runs of Earth/Eurasia")),
        ]
    );
}

// ---- the next three missions ----------------------------------------------------------------

#[test]
fn missions_pick_the_place_covering_most_and_stop_once_covered() {
    let mut case = Case::new();
    let mut a = set("A", SetState::AllParts);
    a.build_resources = vec![res("Alpha", 0, 4), res("Beta", 0, 1)];
    case.sets = vec![a];
    // P covers half of each per run; Q covers 90% of Beta only.
    case.farm.insert(
        "/Lotus/Types/Items/MiscItems/Alpha".to_owned(),
        farm("alpha", &[("P", 2.0)]),
    );
    case.farm.insert(
        "/Lotus/Types/Items/MiscItems/Beta".to_owned(),
        farm("beta", &[("P", 0.5), ("Q", 0.9)]),
    );
    let m = case.view().missions.expect("plan");
    let runs: Vec<_> = m.runs.iter().map(|r| (r.place.as_str(), r.count)).collect();
    assert_eq!(runs, vec![("P", 2)]);
    let covers: Vec<_> = m.covers.iter().map(|n| n.name.as_str()).collect();
    assert_eq!(covers, vec!["Alpha", "Beta"]);
    let unblocks: Vec<_> = m.unblocks.iter().map(|n| n.name.as_str()).collect();
    assert_eq!(unblocks, vec!["A"]);
    let drops: Vec<_> = m.runs[0]
        .resources
        .iter()
        .map(|n| n.name.as_str())
        .collect();
    assert_eq!(drops, vec!["Alpha", "Beta"]);
    assert_eq!(m.runs[0].label, "P label");
}

#[test]
fn missions_stop_at_three_and_unblock_sets_short_by_less_than_the_total() {
    let mut case = Case::new();
    // Stock 1. Small needs 3 alone (short 2); Big needs 9 alone (short 8). Total short 11.
    let mut small = set("Small", SetState::AllParts);
    small.build_resources = vec![res("Cell", 1, 3)];
    let mut big = set("Big", SetState::AllParts);
    big.build_resources = vec![res("Cell", 1, 9)];
    case.sets = vec![small, big];
    case.farm.insert(
        "/Lotus/Types/Items/MiscItems/Cell".to_owned(),
        farm("cells", &[("R", 1.0)]),
    );
    let m = case.view().missions.expect("plan");
    assert_eq!(m.runs.len(), 1);
    assert_eq!(m.runs[0].count, foundry::MISSIONS);
    assert!(m.covers.is_empty(), "3 of 11 short");
    let unblocks: Vec<_> = m.unblocks.iter().map(|n| n.name.as_str()).collect();
    assert_eq!(unblocks, vec!["Small"]);
}

#[test]
fn missions_alternate_places_when_that_covers_more() {
    let mut case = Case::new();
    let mut a = set("A", SetState::AllParts);
    a.build_resources = vec![res("Alpha", 0, 1), res("Beta", 0, 2)];
    case.sets = vec![a];
    case.farm.insert(
        "/Lotus/Types/Items/MiscItems/Alpha".to_owned(),
        farm("a", &[("P", 1.0)]),
    );
    case.farm.insert(
        "/Lotus/Types/Items/MiscItems/Beta".to_owned(),
        farm("b", &[("Q", 1.0)]),
    );
    // Q covers half of Beta per run, P all of Alpha: P first, then Q twice.
    let m = case.view().missions.expect("plan");
    let runs: Vec<_> = m.runs.iter().map(|r| (r.place.as_str(), r.count)).collect();
    assert_eq!(runs, vec![("P", 1), ("Q", 2)]);
    assert_eq!(m.covers.len(), 2);
}

#[test]
fn missions_weigh_coverage_not_raw_units() {
    // 10 of 1000 Ferrite per run is 1% of that need; the one Neural Sensor is all of its need.
    let mut case = Case::new();
    let mut a = set("A", SetState::AllParts);
    a.build_resources = vec![res("Ferrite", 0, 1000), res("Neural Sensors", 0, 1)];
    case.sets = vec![a];
    case.farm.insert(
        "/Lotus/Types/Items/MiscItems/Ferrite".to_owned(),
        farm("f", &[("P", 10.0)]),
    );
    case.farm.insert(
        "/Lotus/Types/Items/MiscItems/Neural Sensors".to_owned(),
        farm("n", &[("Q", 1.0)]),
    );
    let m = case.view().missions.expect("plan");
    let runs: Vec<_> = m.runs.iter().map(|r| (r.place.as_str(), r.count)).collect();
    assert_eq!(runs, vec![("Q", 1), ("P", 2)]);
    let covers: Vec<_> = m.covers.iter().map(|n| n.name.as_str()).collect();
    assert_eq!(covers, vec!["Neural Sensors"]);
}

#[test]
fn credit_short_sets_are_not_unblocked_by_missions() {
    let mut case = Case::new();
    let mut a = set("A", SetState::AllParts);
    a.build_resources = vec![res("Alpha", 0, 1)];
    a.credits_needed = 100;
    case.credits = Some(0);
    case.sets = vec![a];
    case.farm.insert(
        "/Lotus/Types/Items/MiscItems/Alpha".to_owned(),
        farm("a", &[("P", 1.0)]),
    );
    let m = case.view().missions.expect("plan");
    assert_eq!(m.covers.len(), 1);
    assert!(m.unblocks.is_empty());
}

#[test]
fn no_mission_plan_without_farm_routes() {
    let mut case = Case::new();
    let mut a = set("A", SetState::AllParts);
    a.build_resources = vec![res("Alpha", 0, 1)];
    case.sets = vec![a];
    case.farm.insert(
        "/Lotus/Types/Items/MiscItems/Alpha".to_owned(),
        Farm {
            summary: Some("Location: Ceres".to_owned()),
            options: Vec::new(),
        },
    );
    assert_eq!(case.view().missions, None);
}

// ---- overlay card and Orbiter line (F9) ---------------------------------------------------------

#[test]
fn card_rows_ready_build_now_need_res_and_farm() {
    let mut case = Case::new();
    case.builds = Some(vec![build(
        "/Lotus/Types/Recipes/GaussPrimeBlueprint",
        Some(NOW + HOUR),
    )]);
    let mut blocked = set("Mios", SetState::AllParts);
    blocked.build_resources = vec![res("Mutagen Mass", 0, 4)];
    case.sets = vec![set("Garuda", SetState::AllParts), blocked];
    case.farm.insert(
        "/Lotus/Types/Items/MiscItems/Mutagen Mass".to_owned(),
        farm("mm", &[("Deimos/Cambion Drift", 2.0)]),
    );
    let v = case.view();
    // Before the build finishes there is no READY row.
    let before = card(&v, NOW).expect("card");
    assert_eq!(before.title, "FOUNDRY");
    let labels: Vec<_> = before.rows.iter().map(|(l, _)| l.as_str()).collect();
    assert_eq!(labels, vec!["BUILD NOW", "NEED RES.", "FARM"]);
    // An hour later the same view (no new sync) shows it ready: the card uses its own clock.
    let after = card(&v, NOW + HOUR).expect("card");
    assert_eq!(
        after.rows,
        vec![
            ("READY".to_owned(), "Gauss Prime".to_owned()),
            ("BUILD NOW".to_owned(), "Garuda".to_owned()),
            ("NEED RES.".to_owned(), "Mios (all parts held)".to_owned()),
            (
                "FARM".to_owned(),
                "2× Deimos/Cambion Drift label: Mios".to_owned()
            ),
        ]
    );
}

#[test]
fn card_text_stays_short_with_a_count_of_the_rest() {
    let mut case = Case::new();
    case.sets = [
        "Catabolyst",
        "Caustacyst",
        "Dark Split-Sword",
        "Exergis",
        "Galvacord",
        "Innodem",
    ]
    .into_iter()
    .map(|n| set(n, SetState::AllParts))
    .collect();
    let c = card(&case.view(), NOW).expect("card");
    assert_eq!(
        c.rows,
        vec![(
            "BUILD NOW".to_owned(),
            "Catabolyst, Caustacyst, Dark Split-Sword, Exergis +2".to_owned()
        )]
    );
    for (_, text) in &c.rows {
        assert!(text.chars().count() <= 60, "{text}");
    }
}

#[test]
fn card_truncates_one_overlong_name() {
    let mut case = Case::new();
    case.sets = vec![set(&"Very Long Name ".repeat(6), SetState::AllParts)];
    let c = card(&case.view(), NOW).expect("card");
    assert_eq!(c.rows[0].1.chars().count(), 60);
    assert!(c.rows[0].1.ends_with('…'));
}

#[test]
fn no_card_when_there_is_nothing_to_say() {
    let mut case = Case::new();
    case.builds = Some(vec![build(
        "/Lotus/Types/Recipes/FormaBlueprint",
        Some(NOW + HOUR),
    )]);
    let v = case.view();
    assert_eq!(card(&v, NOW), None);
    assert_eq!(orbiter_line(&v, NOW), None);
    assert_eq!(card(&FoundryView::default(), NOW), None);
}

#[test]
fn orbiter_line_puts_ready_builds_before_what_to_start() {
    let mut case = Case::new();
    case.builds = Some(vec![
        build("/Lotus/Types/Recipes/GaussPrimeBlueprint", Some(NOW + HOUR)),
        build("/Lotus/Types/Recipes/FormaBlueprint", Some(NOW - HOUR)),
    ]);
    case.sets = vec![
        set("Garuda", SetState::AllParts),
        set("Sarofang Prime", SetState::AllParts),
    ];
    let v = case.view();
    assert_eq!(
        orbiter_line(&v, NOW).as_deref(),
        Some("Ready: Forma · build Garuda, Sarofang Prime")
    );
    assert_eq!(
        orbiter_line(&v, NOW + HOUR).as_deref(),
        Some("Ready: Forma, Gauss Prime · build Garuda, Sarofang Prime")
    );
    case.builds = Some(Vec::new());
    assert_eq!(
        orbiter_line(&case.view(), NOW).as_deref(),
        Some("Build Garuda, Sarofang Prime")
    );
}

// ---- JSON shape for the planner tab (F7) ----------------------------------------------------------

#[test]
fn view_serialises_with_snake_case_keys() {
    let mut case = Case::new();
    case.builds = Some(vec![build(
        "/Lotus/Types/Recipes/GaussPrimeBlueprint",
        Some(NOW),
    )]);
    let json = serde_json::to_value(case.view()).expect("json");
    let keys: Vec<_> = json.as_object().expect("object").keys().cloned().collect();
    assert_eq!(
        keys,
        names([
            "available",
            "blocked",
            "builds",
            "builds_known",
            "credits",
            "missions",
            "ready",
            "ready_together",
            "shortfall",
            "waiting",
        ])
    );
    assert_eq!(json["builds"][0]["completes_at_ms"], NOW);
    assert_eq!(json["builds"][0]["ready"], true);
}
