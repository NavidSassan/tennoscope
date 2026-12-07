//! EE.log screen-context state machine, ported from Dominik's `eelog.py` (`LogContext`).
//!
//! Feed lines in order with [`LogContext::feed`]; it returns the events each line produced and
//! keeps a [`State`] whose [`State::context`] says which screen is open. It works as squad host and
//! as client: the two log different lines (a client's mission arrives as `Client loaded {..}` with a
//! JSON block, a host's as `Host loading {..}` with a Lua table), and both are handled.
//!
//! Privacy, stricter than the Python reference: the player's own name, squadmates' names, the host
//! name and every 24-hex account or clan id are never captured at all. Only anonymous counts, the
//! host/client role, relic projection paths and screen events are kept. Pick detection (who got
//! which reward, F15) is not ported.
//!
//! Every pattern carries `verified`: true when the line was seen in the player's own EE.log
//! (build 2026.10.28.09.54), false when it is inferred or synthetic. Consumers should not show
//! unverified events.

use std::sync::LazyLock;

use regex::Regex;
use serde::Serialize;
use serde_json::{Map, Value};

macro_rules! re {
    ($name:ident, $pat:expr) => {
        static $name: LazyLock<Regex> =
            LazyLock::new(|| Regex::new($pat).expect("static regex compiles"));
    };
}

re!(TS_RE, r"^\d+\.\d+ ");
re!(CLOCK_RE, r"Current time: .*\[UTC: ([^\]]+)\]");
re!(BUILD_RE, r"Build Label: (\S+)");
re!(
    LEVEL_RE,
    r"===\[ Game successfully connected to: (\S+) \]==="
);
re!(OPENLEVEL_RE, r"OpenLevel - (\S+)");
re!(
    MISSIONINFO_RE,
    r"(Client loaded|Host loading) (\{.*?\}) with MissionInfo:"
);
re!(CACHED_RE, r"Cached mission name=(.+) \((\w+)\)$");
re!(
    LOAD_LEVEL_RE,
    r"received LOAD_LEVEL message mission=(\{.*?\})"
);
re!(COUNTDOWN_RE, r"OnSquadCountdown: (\d)");
re!(PLAYERS_CHANGED_RE, r"_PlayersChanged\. (\d) member");
// Only the count is captured: the name before `, mm=` is never read into memory.
re!(
    ADD_MEMBER_RE,
    r"AddSquadMember: .*?, mm=\w+, squadCount=(\d+)"
);
re!(
    REMOVE_MEMBER_RE,
    r"RemoveSquadMember: .*? has been removed from the squad ?, squadCount=(\d+)"
);
re!(NUM_SESSION_RE, r"Num session players: (\d+)");
re!(
    SQUAD_MSG_RE,
    r"HandleSquadMessage from \S+ \w+ \(host: ([01])\)"
);
re!(HUB_INIT_RE, r"Hub initialize: squad host=(\w+)");
re!(STARTED_RE, r"OnStateStarted, mission type=(MT_\w+)");
re!(SURVIVAL_RE, r"Survival: Gave reward tier (\d+)");
re!(
    REWARD_TIER_RE,
    r"(\w+)\.lua: RewardUtilities: Gave reward tier (\d+)"
);
re!(
    SHOW_RE,
    r"Script \[Info\]: ThemedProjectionManager\.lua: (PopulateInventoryGrid|LoadingCompleteEnd)$"
);
re!(
    TIMER_RE,
    r"ProjectionsCountdown\.lua: Initialize timer (\w+)\t(\d+)"
);
// The refine-and-equip dialog never says ' for this mission':
// 'Are you sure you want to refine and equip Axi K3 Relic? It will cost 100 Void Traces and ...'
re!(
    EQUIP_RE,
    r"Are you sure you want to (refine and )?equip (.+?) Relic(?: \[(\w+)\])?(?: for this mission|\? It will cost \D{0,3}(\d+) Void Traces)"
);
// The cost has a U+E0BE platinum-style glyph in front of it.
re!(
    REFINE_RE,
    r"Refine (.+?) Relic to (\w+)\? It will cost \D{0,3}(\d+)"
);
re!(SEND_RESULT_RE, r"Dialog::SendResult\((\d+)\)");
re!(
    PROJ_RE,
    r"\((/Lotus/Types/Game/Projections/T(\d)VoidProjection(\w+?)(Bronze|Silver|Gold|Platinum)?)\)"
);
re!(
    REWARD_INFO_RE,
    r"VoidProjections: (Host|Client) (?:got reward info from|has reward info for all)"
);
re!(EOM_RE, r"EndOfMatch\.lua: Mission (Succeeded|Failed)");
re!(
    SUBSCRIBE_RE,
    r"Subscribing for (/Lotus/Interface/[\w/]+)\.swf"
);
re!(HUDVIS_RE, r"(\w+)\.lua: DBG: HudVis (\d)");
re!(FILTER_RE, r"and filter (\S+)$");
re!(LUA_KV_RE, r"^\s+(\w+)=(.*?)\s*$");
re!(JSON_KV_RE, r#"^\s*"(\w+)" : (.*?),?\s*$"#);
// Anywhere in a value: a 24-hex account or clan id. Such a value is never kept.
re!(HEX24_RE, r"[0-9a-fA-F]{24}");

/// A squad countdown ticks once a second and the level load follows the last digit within about
/// 1.2 s (verified 899.352 -> LOAD_LEVEL 900.543). No digit for longer than this and no load: it
/// was cancelled (the game logs no cancel line).
pub const COUNTDOWN_STALE: f64 = 3.0;
/// After our equip confirm, the picker loads our relic's projection within 0.1-0.4 s (verified six
/// times); a squadmate's can load inside the same window (verified +0.47 s).
const OWN_RELIC_WINDOW: f64 = 1.5;
const BLOCK_MAX_LINES: usize = 600;

const PICKER_FOCUS: &str = "Subscribing for /Lotus/Interface/ThemedProjectionManager.swf";
const FOUNDRY_SCREEN: &str = "/Lotus/Interface/DiegeticFoundry";
/// Screens that open on top of the Foundry without leaving it.
const FOUNDRY_OVERLAYS: [&str; 2] = ["/Lotus/Interface/Dialog", "/Lotus/Interface/ItemInfoPopup"];
const CHAT_SCREEN: &str = "/Lotus/Interface/ChatRedux";
const SHIP_FILTER: &str = "/Lotus/Types/Player/TennoShipInputFilter";
const TENNO_FILTER: &str = "/Lotus/Types/Player/TennoInputFilter";
const QUICK_MATCH_WAIT: &str =
    "Dialog::CreateOkCancel(description=/Lotus/Language/Menu/NavBar_QuickMatchPleaseWait";
const ROTATION: [&str; 3] = ["A", "B", "C"];

/// Relic era. `Omnia` only describes fissures (any era); a relic is never Omnia.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
pub enum Era {
    Lith,
    Meso,
    Neo,
    Axi,
    Requiem,
    Omnia,
}

impl Era {
    /// `VoidT1`..`VoidT6`, the fissure tier names in MissionInfo.
    pub fn from_void_tier(tag: &str) -> Option<Self> {
        Some(match tag {
            "VoidT1" => Self::Lith,
            "VoidT2" => Self::Meso,
            "VoidT3" => Self::Neo,
            "VoidT4" => Self::Axi,
            "VoidT5" => Self::Requiem,
            "VoidT6" => Self::Omnia,
            _ => return None,
        })
    }

    /// The digit in `T<n>VoidProjection...`.
    pub fn from_projection_digit(digit: &str) -> Option<Self> {
        Some(match digit {
            "1" => Self::Lith,
            "2" => Self::Meso,
            "3" => Self::Neo,
            "4" => Self::Axi,
            "5" => Self::Requiem,
            _ => return None,
        })
    }

    /// The first word of a relic or fissure name: `Axi` in "Axi C5", `Requiem` in "Requiem I".
    pub fn from_word(word: &str) -> Option<Self> {
        Some(match word {
            "Lith" => Self::Lith,
            "Meso" => Self::Meso,
            "Neo" => Self::Neo,
            "Axi" => Self::Axi,
            "Requiem" => Self::Requiem,
            "Omnia" => Self::Omnia,
            _ => return None,
        })
    }

    pub fn of_relic_name(name: &str) -> Option<Self> {
        name.split_whitespace().next().and_then(Self::from_word)
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::Lith => "Lith",
            Self::Meso => "Meso",
            Self::Neo => "Neo",
            Self::Axi => "Axi",
            Self::Requiem => "Requiem",
            Self::Omnia => "Omnia",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
pub enum Refinement {
    Intact,
    Exceptional,
    Flawless,
    Radiant,
}

impl Refinement {
    pub const ALL: [Self; 4] = [
        Self::Intact,
        Self::Exceptional,
        Self::Flawless,
        Self::Radiant,
    ];

    pub const fn index(self) -> usize {
        self as usize
    }

    /// `Bronze`/`Silver`/`Gold`/`Platinum`, the projection path suffix (none means Intact).
    pub fn from_suffix(suffix: Option<&str>) -> Self {
        match suffix {
            Some("Silver") => Self::Exceptional,
            Some("Gold") => Self::Flawless,
            Some("Platinum") => Self::Radiant,
            _ => Self::Intact,
        }
    }

    /// Any case: the dialogs say `[RADIANT]` and `to RADIANT`.
    pub fn from_word(word: &str) -> Option<Self> {
        Some(match word.to_ascii_lowercase().as_str() {
            "intact" => Self::Intact,
            "exceptional" => Self::Exceptional,
            "flawless" => Self::Flawless,
            "radiant" => Self::Radiant,
            _ => return None,
        })
    }

    /// The only refinements a refine-and-equip cost names for sure come from Intact.
    fn from_intact_cost(cost: u32) -> Option<Self> {
        Some(match cost {
            25 => Self::Exceptional,
            50 => Self::Flawless,
            100 => Self::Radiant,
            _ => return None,
        })
    }

    pub const fn abbr(self) -> &'static str {
        match self {
            Self::Intact => "Int",
            Self::Exceptional => "Exc",
            Self::Flawless => "Flaw",
            Self::Radiant => "Rad",
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::Intact => "Intact",
            Self::Exceptional => "Exceptional",
            Self::Flawless => "Flawless",
            Self::Radiant => "Radiant",
        }
    }
}

/// A relic seen loading in the squad: one projection path, anonymous (whose it is isn't known).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ProjectedRelic {
    pub path: String,
    pub era: Option<Era>,
    /// The part between `VoidProjection` and the refinement suffix, such as `LimboPrimeA`.
    pub key: String,
    pub refinement: Refinement,
}

impl ProjectedRelic {
    /// `/Lotus/Types/Game/Projections/T4VoidProjectionLimboPrimeAPlatinum` -> Axi, Radiant.
    pub fn from_path(path: &str) -> Option<Self> {
        let wrapped = format!("({path})");
        let caps = PROJ_RE.captures(&wrapped)?;
        Some(Self {
            path: caps[1].to_owned(),
            era: Era::from_projection_digit(&caps[2]),
            key: caps[3].to_owned(),
            refinement: Refinement::from_suffix(caps.get(4).map(|m| m.as_str())),
        })
    }

    /// The path without the refinement suffix, e.g. `T4VoidProjectionLimboPrimeA`: the key of
    /// `summary.json`'s `relic_names`.
    pub fn stem(&self) -> String {
        format!("T{}VoidProjection{}", self.digit(), self.key)
    }

    fn digit(&self) -> &str {
        let name = self.path.rsplit('/').next().unwrap_or_default();
        name.get(1..2).unwrap_or_default()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Location {
    Menu,
    Loading,
    Orbiter,
    Dojo,
    Relay,
    Mission,
}

/// The screen that is open, which decides the overlay card.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Context {
    Menu,
    Loading,
    Orbiter,
    Dojo,
    Relay,
    Mission,
    RelicPicker,
    RewardScreen,
    EndOfMission,
    Foundry,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MissionKind {
    Mission,
    Hub,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LoadRole {
    ClientLoaded,
    HostLoading,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MissionResult {
    Succeeded,
    Failed,
    Extracting,
    Aborted,
}

/// The current mission, from MissionInfo. Never holds an id: a dojo's `location` is the clan's
/// 24-hex id and is dropped on read.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Mission {
    pub kind: MissionKind,
    pub name: Option<String>,
    pub node: Option<String>,
    pub display: Option<String>,
    pub mission_type: Option<String>,
    pub faction: Option<String>,
    pub min_enemy_level: Option<i64>,
    pub max_enemy_level: Option<i64>,
    pub void_tier: Option<String>,
    pub tier: Option<Era>,
    pub fissure: bool,
    pub randomized_items: Option<String>,
    pub desc_text: Option<String>,
    pub role: Option<LoadRole>,
    pub loaded_t: Option<f64>,
    pub started: bool,
    pub started_t: Option<f64>,
    pub rounds: u32,
    pub survival_round: Option<u32>,
    pub rotation: Option<String>,
    pub result: Option<MissionResult>,
    pub ended: bool,
    pub ended_t: Option<f64>,
    pub migrated: bool,
}

impl Mission {
    pub fn blank(kind: MissionKind) -> Self {
        Self {
            kind,
            name: None,
            node: None,
            display: None,
            mission_type: None,
            faction: None,
            min_enemy_level: None,
            max_enemy_level: None,
            void_tier: None,
            tier: None,
            fissure: false,
            randomized_items: None,
            desc_text: None,
            role: None,
            loaded_t: None,
            started: false,
            started_t: None,
            rounds: 0,
            survival_round: None,
            rotation: None,
            result: None,
            ended: false,
            ended_t: None,
            migrated: false,
        }
    }
}

/// The mission picked in the squad overlay, before it loads.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct PendingMission {
    pub display: Option<String>,
    pub node: Option<String>,
    pub name: Option<String>,
    pub void_tier: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Picker {
    pub since: f64,
    pub at: Location,
    pub timer: Option<u32>,
    pub chosen: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RewardPhase {
    Opening,
    Cards,
    Pick,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    Host,
    Client,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct RewardScreen {
    pub since: f64,
    pub phase: RewardPhase,
    /// Cards on screen (one `Missing icon data!` line each): the squad size at the reward.
    pub cards: u32,
    pub pick_s: Option<u32>,
    pub role: Option<Role>,
}

/// The relic the player equipped for this mission.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct EquippedRelic {
    /// "Axi K3": the dialog's own text, a relic name, never a player name.
    pub name: String,
    pub era: Option<Era>,
    /// None when a refine-and-equip cost is ambiguous and the projection has not loaded yet.
    pub refinement: Option<Refinement>,
    pub t: f64,
    pub refined_now: bool,
    /// The projection path, once it loaded.
    pub path: Option<String>,
    /// The dialog named the refinement for sure.
    pub ref_known: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct FoundryScreen {
    pub since: f64,
}

/// Everything the overlay needs to know about the game right now. Holds no names and no ids, so it
/// can be serialized and written to disk as is.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct State {
    pub t: f64,
    /// Unix seconds at log time 0, from the `[UTC: ...]` clock.
    pub utc0: Option<f64>,
    pub build: Option<String>,
    pub logged_in: bool,
    pub location: Location,
    pub level: Option<String>,
    pub loading_target: Option<String>,
    pub mission: Option<Mission>,
    pub pending_mission: Option<PendingMission>,
    pub countdown: Option<u8>,
    pub countdown_t: Option<f64>,
    pub squad_count: u32,
    pub session_players: Option<u32>,
    /// true: host or solo; false: client; None: not known yet.
    pub is_host: Option<bool>,
    pub picker: Option<Picker>,
    pub reward_screen: Option<RewardScreen>,
    pub foundry: Option<FoundryScreen>,
    pub eom_visible: bool,
    /// Cleared at mission end and on arriving anywhere but a mission.
    pub relic: Option<EquippedRelic>,
    /// Squad relics seen since the mission loaded.
    pub mission_relics: Vec<ProjectedRelic>,
    /// Squad relics seen since the current picker opened.
    pub round_relics: Vec<ProjectedRelic>,
    pub input_filter: Option<String>,
    pub screen: Option<String>,
    pub last_sync_t: Option<f64>,
    pub host_migration: bool,
    /// An `AddSquadMember` line has been seen, so `_PlayersChanged` (which lags) is ignored. Only
    /// this flag is kept, never the names.
    #[serde(skip)]
    pub roster_seen: bool,
}

impl Default for State {
    fn default() -> Self {
        Self {
            t: 0.0,
            utc0: None,
            build: None,
            logged_in: false,
            location: Location::Menu,
            level: None,
            loading_target: None,
            mission: None,
            pending_mission: None,
            countdown: None,
            countdown_t: None,
            squad_count: 1,
            session_players: None,
            is_host: None,
            picker: None,
            reward_screen: None,
            foundry: None,
            eom_visible: false,
            relic: None,
            mission_relics: Vec::new(),
            round_relics: Vec::new(),
            input_filter: None,
            screen: None,
            last_sync_t: None,
            host_migration: false,
            roster_seen: false,
        }
    }
}

impl State {
    pub fn context(&self) -> Context {
        if self.reward_screen.is_some() {
            return Context::RewardScreen;
        }
        if self.picker.is_some() {
            return Context::RelicPicker;
        }
        if self.location == Location::Mission && self.eom_visible {
            return Context::EndOfMission;
        }
        if self.foundry.is_some()
            && matches!(
                self.location,
                Location::Orbiter | Location::Dojo | Location::Relay
            )
        {
            return Context::Foundry;
        }
        match self.location {
            Location::Menu => Context::Menu,
            Location::Loading => Context::Loading,
            Location::Orbiter => Context::Orbiter,
            Location::Dojo => Context::Dojo,
            Location::Relay => Context::Relay,
            Location::Mission => Context::Mission,
        }
    }

    /// The era the squad is running: the fissure's, or for Omnia (or unknown) the own relic's.
    pub fn relic_tier(&self) -> Option<Era> {
        let tier = self.mission.as_ref().and_then(|m| m.tier);
        match tier {
            Some(Era::Omnia) | None => self.relic.as_ref().and_then(|r| r.era).or(tier),
            Some(era) => Some(era),
        }
    }

    pub fn wall(&self, t: f64) -> Option<f64> {
        self.utc0.map(|utc0| ((utc0 + t) * 1000.0).round() / 1000.0)
    }

    /// The squad relics to show: this round's, or the mission's before the first picker.
    pub fn squad_relics(&self) -> &[ProjectedRelic] {
        if self.round_relics.is_empty() {
            &self.mission_relics
        } else {
            &self.round_relics
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum EventKind {
    Clock {
        utc: i64,
    },
    Login,
    InventorySync,
    Loading {
        target: String,
        previous: Location,
    },
    Location {
        location: Location,
        level: String,
    },
    MissionName {
        display: String,
        node: String,
    },
    MissionLoading {
        mission: Box<Mission>,
    },
    Countdown {
        n: u8,
    },
    CountdownCancel {
        why: &'static str,
    },
    Squad {
        count: u32,
        session_players: Option<u32>,
        is_host: Option<bool>,
        why: &'static str,
    },
    HostRole {
        is_host: bool,
        why: &'static str,
    },
    MissionStarted {
        mission_type: Option<String>,
        node: Option<String>,
        tier: Option<Era>,
    },
    MissionEnd {
        why: &'static str,
        result: Option<MissionResult>,
        rounds: u32,
        node: Option<String>,
        duration: f64,
    },
    HostMigration,
    RewardRound {
        round: u32,
        rotation: String,
        script: String,
    },
    Result {
        result: MissionResult,
    },
    PickerOpen {
        at: Location,
        trigger: &'static str,
    },
    PickerClose {
        why: &'static str,
        chosen: Option<String>,
        open_s: f64,
    },
    PickerTimer {
        secs: u32,
    },
    RelicEquipped {
        name: String,
        era: Option<Era>,
        refinement: Option<Refinement>,
        refined_now: bool,
        cost: Option<u32>,
        at: Location,
    },
    RelicRefined {
        name: String,
        refinement: Option<Refinement>,
        cost: u32,
    },
    OwnRelic {
        name: String,
        path: String,
        era: Option<Era>,
        refinement: Refinement,
    },
    SquadRelic {
        relic: ProjectedRelic,
        round_count: usize,
        mission_count: usize,
    },
    RewardScreenOpen,
    RewardCards {
        cards: u32,
        pick_s: u32,
    },
    RewardScreenClose {
        cards: u32,
        forced: bool,
    },
    InputFilter {
        filter: String,
    },
    FoundryOpen,
    FoundryClose {
        why: &'static str,
    },
    Screen {
        screen: String,
    },
    HudVis {
        script: String,
        value: u8,
    },
    GameExit,
    Context {
        from: Context,
        to: Context,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Event {
    #[serde(flatten)]
    pub kind: EventKind,
    pub t: f64,
    pub wall: Option<f64>,
    pub verified: bool,
}

/// A MissionInfo block being read. Only the allowed fields are kept, as each line arrives: the
/// lines themselves are never stored (a dojo's block holds the clan's id).
struct Block {
    role: LoadRole,
    t: f64,
    header_name: Option<String>,
    header_void_tier: Option<String>,
    /// Lua table (host) or JSON (client), decided by the first line.
    lua: Option<bool>,
    /// The nested tables open below the root, outermost first: true for the root's
    /// `missionReward` table. Only that fact is kept, never a key (keys may be ids).
    open: Vec<bool>,
    lines: usize,
    fields: BlockFields,
}

#[derive(Default)]
struct BlockFields {
    name: Option<String>,
    void_tier: Option<String>,
    active_mission_tag: Option<String>,
    mission_type: Option<String>,
    faction: Option<String>,
    location: Option<String>,
    /// The location was there but held an id (a dojo's clan), so it was dropped.
    location_private: bool,
    desc_text: Option<String>,
    randomized_items: Option<String>,
    min_enemy_level: Option<i64>,
    max_enemy_level: Option<i64>,
}

impl Block {
    /// One continuation line. Returns true at the block's closing brace.
    fn line(&mut self, line: &str) -> bool {
        self.lines += 1;
        if line == "}" {
            return true;
        }
        let s = line.trim();
        let Some(lua) = self.lua else {
            // `{` opens a client's JSON block, `info={` a host's Lua table.
            self.lua = Some(s != "{");
            return false;
        };
        if s.starts_with('}') || s.starts_with(']') {
            self.open.pop();
            return false;
        }
        let caps = if lua {
            LUA_KV_RE.captures(line)
        } else {
            JSON_KV_RE.captures(line)
        };
        let Some(caps) = caps else {
            return false; // array items, blanks
        };
        let (key, raw) = (&caps[1], caps[2].trim());
        if raw == "{" || raw == "[" {
            self.open
                .push(self.open.is_empty() && key == "missionReward");
            return false;
        }
        let text = || {
            let text = if lua {
                raw.to_owned()
            } else {
                serde_json::from_str::<String>(raw)
                    .unwrap_or_else(|_| raw.trim_matches('"').to_owned())
            };
            keepable(&text)
        };
        let f = &mut self.fields;
        match (self.open.as_slice(), key) {
            ([], "name") => f.name = text(),
            ([], "voidTier") => f.void_tier = text(),
            ([], "activeMissionTag") => f.active_mission_tag = text(),
            ([], "missionType") => f.mission_type = text(),
            ([], "faction") => f.faction = text(),
            ([], "location") => {
                f.location = text();
                f.location_private = f.location.is_none() && !raw.trim_matches('"').is_empty();
            }
            ([], "descText") => f.desc_text = text(),
            ([], "minEnemyLevel") => f.min_enemy_level = raw.parse().ok(),
            ([], "maxEnemyLevel") => f.max_enemy_level = raw.parse().ok(),
            ([true], "randomizedItems") => {
                f.randomized_items = text();
            }
            _ => {}
        }
        false
    }
}

/// A value from the log that may be kept: never one holding a 24-hex account or clan id.
fn keepable(text: &str) -> Option<String> {
    let text = text.trim();
    (!text.is_empty() && text.len() <= 256 && !HEX24_RE.is_match(text)).then(|| text.to_owned())
}

/// A level path cut before its first segment that may not be kept (a dojo's level file is named
/// by an id): `/Lotus/Levels/ClanDojo/<id>.lp` -> `/Lotus/Levels/ClanDojo/`. `None` when no
/// leading part is keepable.
fn keepable_path(path: &str) -> Option<String> {
    let path = path.trim();
    let mut kept = String::new();
    for segment in path.split_inclusive('/') {
        if HEX24_RE.is_match(segment) || kept.len() + segment.len() > 256 {
            break;
        }
        kept.push_str(segment);
    }
    keepable(&kept)
}

enum DialogKind {
    Equip,
    Refine,
}

struct Dialog {
    kind: DialogKind,
    name: String,
    refinement: Option<Refinement>,
    refine: bool,
    cost: Option<u32>,
    ref_known: bool,
}

/// Resolves a projection path to a relic name ("Axi K3"), to check that the projection after our
/// confirm is really ours.
pub type RelicNameFn = std::sync::Arc<dyn Fn(&str) -> Option<String> + Send + Sync>;

/// The EE.log state machine. Feed it lines (with or without the line ending) in file order.
pub struct LogContext {
    state: State,
    relic_name: Option<RelicNameFn>,
    block: Option<Block>,
    dialog: Option<Dialog>,
    /// A picker close by input filter, held for one line (see [`LogContext::feed`]).
    filter_close: Option<f64>,
    own_relic_wait: Option<(f64, Option<Era>)>,
    events: Vec<Event>,
    t: f64,
    lines: u64,
}

impl Default for LogContext {
    fn default() -> Self {
        Self::new()
    }
}

impl LogContext {
    pub fn new() -> Self {
        Self {
            state: State::default(),
            relic_name: None,
            block: None,
            dialog: None,
            filter_close: None,
            own_relic_wait: None,
            events: Vec::new(),
            t: 0.0,
            lines: 0,
        }
    }

    pub fn with_relic_names(mut self, resolve: RelicNameFn) -> Self {
        self.relic_name = Some(resolve);
        self
    }

    pub fn set_relic_names(&mut self, resolve: Option<RelicNameFn>) {
        self.relic_name = resolve;
    }

    pub fn state(&self) -> &State {
        &self.state
    }

    pub fn lines(&self) -> u64 {
        self.lines
    }

    /// One log line. Returns the events it produced (usually none).
    pub fn feed(&mut self, line: &str) -> Vec<Event> {
        self.lines += 1;
        let line = line.trim_end_matches(['\r', '\n']);
        let before = self.state.context();
        if !line.starts_with(|c: char| c.is_ascii_digit()) || !TS_RE.is_match(line) {
            if let Some(block) = &mut self.block
                && (block.line(line) || block.lines > BLOCK_MAX_LINES)
            {
                self.finish_block();
            }
            return self.flush(before);
        }
        if self.block.is_some() {
            // A timestamped line ends any block (a truncated one keeps its scalar lines).
            self.finish_block();
        }
        let Some(t) = line
            .split(' ')
            .next()
            .and_then(|head| head.parse::<f64>().ok())
        else {
            return self.flush(before);
        };
        if let Some(at) = self.filter_close.take() {
            // Opening the picker logs the previous screen's TennoShip/TennoInputFilter a few ms
            // before the picker subscribes for input (verified 870.447/870.449, 2752.887/2752.889).
            if !line.contains(PICKER_FOCUS) {
                self.picker_hide("input filter", Some(at));
            }
        }
        self.t = t;
        self.state.t = t;
        if self.state.countdown.is_some()
            && t - self.state.countdown_t.unwrap_or(t) > COUNTDOWN_STALE
        {
            self.cancel_countdown("stale");
        }
        self.dispatch(line);
        self.flush(before)
    }

    /// Lines were skipped (a bootstrap's head and tail): drop half-collected multi-line state.
    pub fn gap(&mut self) {
        self.block = None;
        self.dialog = None;
    }

    fn dispatch(&mut self, line: &str) {
        // The order is eelog.py's dispatch table; a line can hit more than one handler.
        if line.contains("Current time:") {
            self.clock(line);
        }
        if line.contains("Build Label:") {
            self.build(line);
        }
        if line.contains("Sys [Info]: Logged in ") {
            // The name after it is never read.
            self.state.logged_in = true;
            self.emit(EventKind::Login, true);
        }
        if line.contains("Inventory sync done") {
            self.state.last_sync_t = Some(self.t);
            self.emit(EventKind::InventorySync, true);
        }
        if line.contains("Game successfully connected to:") {
            self.location(line);
        }
        if line.contains("OpenLevel - ") {
            self.open_level(line);
        }
        if line.contains("with MissionInfo:") {
            self.mission_info(line);
        }
        if line.contains("Cached mission name=") {
            self.cached(line);
        }
        if line.contains("LOAD_LEVEL message mission=") {
            self.load_level(line);
        }
        if line.contains("OnSquadCountdown: ") {
            self.countdown(line);
        }
        if line.contains("_PlayersChanged. ") {
            self.players_changed(line);
        }
        if line.contains("AddSquadMember: ") {
            self.add_member(line);
        }
        if line.contains("RemoveSquadMember: ") {
            self.remove_member(line);
        }
        if line.contains("Num session players: ")
            && let Some(n) = capture_u32(&NUM_SESSION_RE, line)
        {
            self.state.session_players = Some(n);
        }
        if line.contains("HandleSquadMessage from ")
            && let Some(caps) = SQUAD_MSG_RE.captures(line)
        {
            self.set_host(&caps[1] == "1", "squad message", true);
        }
        if line.contains("MatchingService::HostSquadSession") {
            self.set_host(true, "HostSquadSession", true);
        }
        if line.contains("JoinSquadSessionCallback.") {
            // The host's name follows on this line; it is never read.
            self.set_host(false, "JoinSquadSession", true);
        }
        if line.contains("MatchingService::SquadSessionDeleted") {
            self.session_deleted();
        }
        if line.contains("Hub initialize: squad host=")
            && let Some(caps) = HUB_INIT_RE.captures(line)
        {
            self.set_host(&caps[1] == "true", "hub", true);
        }
        if line.contains("Joined squad.") {
            self.set_host(false, "joined squad", true);
        }
        if line.contains("OnStateStarted, mission type=") {
            self.started(line);
        }
        if line.contains("to SS_STARTED") {
            self.ss_started(line);
        }
        if line.contains("from SS_STARTED to SS_ENDING") {
            self.end("SS_ENDING");
        }
        if line.contains("MatchingService::EndSession") {
            self.end("EndSession");
        }
        if line.contains("HOST MIGRATION:") {
            self.state.host_migration = true;
            self.emit(EventKind::HostMigration, false);
        }
        if line.contains("Gave reward tier ") {
            self.reward_tier(line);
        }
        if line.contains("EndOfMatch.lua: ") {
            self.eom(line);
        }
        if line.contains("ExtractionTimer.lua: EOM: All players extracting") {
            self.set_result(MissionResult::Extracting, false);
        }
        if line.contains("TopMenu.lua: Abort") {
            self.set_result(MissionResult::Aborted, true);
        }
        if line.contains("ThemedProjectionManager.lua: ") && SHOW_RE.is_match(line) {
            let trigger = if line.ends_with("PopulateInventoryGrid") {
                "PopulateInventoryGrid"
            } else {
                "LoadingCompleteEnd"
            };
            self.open_picker(trigger);
        }
        if line.contains("ProjectionsCountdown.lua: Initialize timer") {
            self.timer(line);
        }
        if line.contains("Dialog::CreateOk") {
            self.dialog_create(line);
        }
        if line.contains("Dialog::SendResult(") {
            self.dialog_result(line);
        }
        if line.contains("VoidProjection") {
            self.projection(line);
        }
        if line.contains("OpenVoidProjectionRewardScreen") {
            self.reward_open();
        }
        if line.contains("ProjectionRewardChoice.lua: ") {
            self.reward_choice(line);
        }
        if line.contains("reward info") {
            self.reward_info(line);
        }
        if line.contains("Net [Info]: SendSquadVote(") {
            self.picker_hide("vote", None);
        }
        if line.contains("MissionIntro.lua") {
            self.picker_hide("mission intro", None);
        }
        if line.contains("and filter ") {
            self.filter(line);
        }
        if line.contains("DiegeticFoundry.lua: InitializeGrid()") {
            self.foundry_open();
        }
        if line.contains("Subscribing for /Lotus/Interface/") {
            self.subscribe(line);
        }
        if line.contains(".lua: DBG: HudVis ") {
            self.hudvis(line);
        }
        if line.contains("Main Shutdown Complete") {
            self.state.location = Location::Menu;
            self.emit(EventKind::GameExit, false);
        }
    }

    fn emit(&mut self, kind: EventKind, verified: bool) {
        self.emit_at(kind, self.t, verified);
    }

    fn emit_at(&mut self, kind: EventKind, t: f64, verified: bool) {
        self.events.push(Event {
            kind,
            t,
            wall: self.state.wall(t),
            verified,
        });
    }

    fn flush(&mut self, before: Context) -> Vec<Event> {
        let after = self.state.context();
        if after != before {
            self.emit(
                EventKind::Context {
                    from: before,
                    to: after,
                },
                true,
            );
        }
        std::mem::take(&mut self.events)
    }

    // --- session / location ------------------------------------------------------------------

    fn clock(&mut self, line: &str) {
        let Some(caps) = CLOCK_RE.captures(line) else {
            return;
        };
        let Some(utc) = parse_ctime(caps[1].trim()) else {
            return;
        };
        self.state.utc0 = Some(utc as f64 - self.t);
        self.emit(EventKind::Clock { utc }, true);
    }

    fn build(&mut self, line: &str) {
        if let Some(caps) = BUILD_RE.captures(line) {
            self.state.build = Some(caps[1].to_owned());
        }
    }

    fn open_level(&mut self, line: &str) {
        let Some(caps) = OPENLEVEL_RE.captures(line) else {
            return;
        };
        let target = keepable_path(&caps[1]).unwrap_or_else(|| "level".to_owned());
        let target = target.as_str();
        let st = &self.state;
        if st.location == Location::Loading
            && st
                .loading_target
                .as_deref()
                .is_some_and(|loading| target.starts_with(loading))
        {
            return; // FrameworkCmd then ServerFramework for the same level
        }
        self.begin_loading(target.to_owned());
    }

    fn begin_loading(&mut self, target: String) {
        self.state.loading_target = Some(target.clone());
        if self.state.location != Location::Loading {
            let previous = self.state.location;
            self.state.location = Location::Loading;
            self.state.countdown = None;
            self.foundry_close("loading");
            self.emit(EventKind::Loading { target, previous }, true);
        }
    }

    fn location(&mut self, line: &str) {
        let Some(caps) = LEVEL_RE.captures(line) else {
            return;
        };
        // Classified by its prefix; the private file name is cut before anything is kept.
        let path = keepable_path(&caps[1]).unwrap_or_else(|| "/level".to_owned());
        let is_hub = self
            .state
            .mission
            .as_ref()
            .is_some_and(|m| m.kind == MissionKind::Hub);
        let loc = if path.starts_with("/Lotus/Levels/Proc/PlayerShip") {
            Location::Orbiter
        } else if path.starts_with("/Lotus/Levels/ClanDojo/") {
            Location::Dojo
        } else if is_hub {
            Location::Relay
        } else {
            Location::Mission
        };
        let open_mission = self
            .state
            .mission
            .as_ref()
            .is_some_and(|m| m.kind == MissionKind::Mission && !m.ended);
        if matches!(loc, Location::Orbiter | Location::Dojo) && open_mission {
            // A client leaves without SS_ENDING: arriving home ends the mission.
            let why = if loc == Location::Orbiter {
                "returned_to_orbiter"
            } else {
                "returned_to_dojo"
            };
            self.mission_end(why);
        }
        let level = match path.rfind('/') {
            Some(slash) if path.ends_with(".lp") => path[..slash].to_owned(),
            _ => path.trim_end_matches('/').to_owned(),
        };
        self.state.location = loc;
        self.state.level = Some(level.clone());
        self.state.loading_target = None;
        self.state.countdown = None;
        if loc != Location::Mission {
            // Any relic equipped before belongs to an old mission.
            self.state.relic = None;
            self.own_relic_wait = None;
        }
        self.picker_hide("location", None);
        self.close_reward_screen(true);
        self.foundry_close("location");
        self.state.eom_visible = false;
        if loc == Location::Orbiter {
            self.state.pending_mission = None;
        }
        self.emit(
            EventKind::Location {
                location: loc,
                level,
            },
            loc != Location::Relay,
        );
    }

    // --- mission identity --------------------------------------------------------------------

    fn cached(&mut self, line: &str) {
        let Some(caps) = CACHED_RE.captures(line) else {
            return;
        };
        let (Some(display), Some(node)) = (keepable(&caps[1]), keepable(&caps[2])) else {
            return;
        };
        let pending = self
            .state
            .pending_mission
            .get_or_insert_with(Default::default);
        pending.display = Some(display.clone());
        pending.node = Some(node.clone());
        self.emit(EventKind::MissionName { display, node }, true);
    }

    fn load_level(&mut self, line: &str) {
        let Some(caps) = LOAD_LEVEL_RE.captures(line) else {
            return;
        };
        let header = parse_object(&caps[1]);
        let pending = self
            .state
            .pending_mission
            .get_or_insert_with(Default::default);
        let name = non_empty_str(&header, "name").and_then(|n| keepable(&n));
        if let Some(name) = &name {
            pending.name = Some(name.clone());
        }
        if let Some(tier) = non_empty_str(&header, "voidTier").and_then(|t| keepable(&t)) {
            pending.void_tier = Some(tier);
        }
        let target = name.unwrap_or_else(|| "mission".to_owned());
        self.set_host(false, "LOAD_LEVEL", true);
        self.begin_loading(target);
    }

    fn mission_info(&mut self, line: &str) {
        let Some(caps) = MISSIONINFO_RE.captures(line) else {
            return;
        };
        let role = if &caps[1] == "Host loading" {
            LoadRole::HostLoading
        } else {
            LoadRole::ClientLoaded
        };
        let header = parse_object(&caps[2]);
        let header_name = non_empty_str(&header, "name").and_then(|n| keepable(&n));
        let header_void_tier = non_empty_str(&header, "voidTier").and_then(|n| keepable(&n));
        self.set_host(
            role == LoadRole::HostLoading,
            if role == LoadRole::HostLoading {
                "Host loading"
            } else {
                "Client loaded"
            },
            true,
        );
        self.block = Some(Block {
            role,
            t: self.t,
            header_name,
            header_void_tier,
            lua: None,
            open: Vec::new(),
            lines: 0,
            fields: BlockFields::default(),
        });
    }

    fn finish_block(&mut self) {
        let Some(block) = self.block.take() else {
            return;
        };
        let f = block.fields;
        let name = f.name.or(block.header_name);
        let name_text = name.clone().unwrap_or_default();
        let name_head = name_text.split('_').next().unwrap_or_default().to_owned();
        let node = match f.location {
            Some(location) => Some(location),
            // Dojo: the location was the clan's id and was dropped on read.
            None if f.location_private => Some(if name_head.is_empty() {
                "dojo".to_owned()
            } else {
                name_head.clone()
            }),
            None => (!name_head.is_empty()).then(|| name_head.clone()),
        };
        let void_tier = f.void_tier.or(block.header_void_tier);
        let tier = void_tier
            .as_deref()
            .or(f.active_mission_tag.as_deref())
            .and_then(Era::from_void_tier);
        let kind = if name_text.to_ascii_uppercase().ends_with("_HUB") {
            MissionKind::Hub
        } else {
            MissionKind::Mission
        };
        let mut mission = Mission::blank(kind);
        mission.name = name.clone();
        mission.node = node.clone();
        mission.mission_type = f.mission_type;
        mission.faction = f.faction;
        mission.min_enemy_level = f.min_enemy_level;
        mission.max_enemy_level = f.max_enemy_level;
        mission.void_tier = void_tier;
        mission.tier = tier;
        mission.fissure = tier.is_some();
        mission.randomized_items = f.randomized_items;
        mission.desc_text = f.desc_text;
        mission.role = Some(block.role);
        mission.loaded_t = Some(block.t);
        if let Some(pending) = &self.state.pending_mission
            && let Some(pending_node) = pending.node.as_deref()
            && (node.as_deref() == Some(pending_node) || name_text.starts_with(pending_node))
        {
            mission.display = pending.display.clone();
        }
        let old = self.state.mission.take();
        let migrated = self.state.host_migration
            && old
                .as_ref()
                .is_some_and(|o| o.node == mission.node && !o.ended);
        match old {
            Some(old) if migrated => {
                // Same mission under a new host: keep its progress (UNVERIFIED path).
                mission.started = old.started;
                mission.started_t = old.started_t;
                mission.rounds = old.rounds;
                mission.rotation = old.rotation;
                mission.survival_round = old.survival_round;
                mission.result = old.result;
                mission.display = old.display.or(mission.display);
                mission.migrated = true;
            }
            _ => {
                self.state.mission_relics.clear();
                self.state.round_relics.clear();
            }
        }
        let verified = block.role == LoadRole::ClientLoaded || kind == MissionKind::Hub;
        self.state.mission = Some(mission.clone());
        self.state.host_migration = false;
        self.begin_loading(name.unwrap_or_else(|| "mission".to_owned()));
        self.emit(
            EventKind::MissionLoading {
                mission: Box::new(mission),
            },
            verified,
        );
    }

    fn countdown(&mut self, line: &str) {
        let Some(n) = capture_u32(&COUNTDOWN_RE, line) else {
            return;
        };
        let n = n as u8;
        self.state.countdown_t = Some(self.t);
        if self.state.countdown != Some(n) {
            self.state.countdown = Some(n);
            self.emit(EventKind::Countdown { n }, true);
        }
    }

    /// A squad countdown that ended without a level load (no cancel line is logged).
    fn cancel_countdown(&mut self, why: &'static str) {
        if self.state.countdown.is_some() && self.state.location != Location::Loading {
            self.state.countdown = None;
            self.emit(EventKind::CountdownCancel { why }, false);
        }
    }

    // --- squad -------------------------------------------------------------------------------

    fn squad_event(&mut self, why: &'static str) {
        let st = &self.state;
        let kind = EventKind::Squad {
            count: st.squad_count,
            session_players: st.session_players,
            is_host: st.is_host,
            why,
        };
        self.emit(kind, true);
    }

    fn set_host(&mut self, is_host: bool, why: &'static str, verified: bool) {
        if self.state.is_host != Some(is_host) {
            self.state.is_host = Some(is_host);
            self.emit(EventKind::HostRole { is_host, why }, verified);
        }
    }

    fn add_member(&mut self, line: &str) {
        let Some(n) = capture_u32(&ADD_MEMBER_RE, line) else {
            return;
        };
        self.state.roster_seen = true;
        self.state.squad_count = n;
        self.squad_event("join");
    }

    fn remove_member(&mut self, line: &str) {
        let Some(n) = capture_u32(&REMOVE_MEMBER_RE, line) else {
            return;
        };
        self.state.squad_count = n;
        self.state.session_players = Some(n);
        self.cancel_countdown("member left");
        self.squad_event("leave");
    }

    fn players_changed(&mut self, line: &str) {
        // '_PlayersChanged. N member(s) left' lags the real squad (it said 3 eighty seconds after a
        // leave to 3); only use it when nothing better is known.
        if !self.state.roster_seen
            && let Some(n) = capture_u32(&PLAYERS_CHANGED_RE, line)
        {
            self.state.squad_count = n;
        }
    }

    fn session_deleted(&mut self) {
        self.state.squad_count = 1;
        self.cancel_countdown("session deleted");
        self.set_host(true, "solo", true);
        self.squad_event("solo");
    }

    // --- mission progress --------------------------------------------------------------------

    fn started(&mut self, line: &str) {
        let fresh = self
            .state
            .mission
            .as_ref()
            .is_none_or(|m| m.ended || m.kind == MissionKind::Hub);
        if fresh {
            // No MissionInfo seen (the log was picked up mid-mission).
            self.state.mission = Some(Mission::blank(MissionKind::Mission));
        }
        if let (Some(caps), Some(mission)) = (STARTED_RE.captures(line), &mut self.state.mission) {
            mission.mission_type = Some(caps[1].to_owned());
        }
        self.mission_started();
    }

    fn ss_started(&mut self, line: &str) {
        if line.contains("SS_WAITING_FOR_PLAYERS to SS_STARTED") {
            self.state.host_migration = false;
            if self
                .state
                .mission
                .as_ref()
                .is_some_and(|m| m.kind == MissionKind::Mission)
            {
                self.mission_started();
            }
        }
    }

    fn mission_started(&mut self) {
        let t = self.t;
        let Some(mission) = &mut self.state.mission else {
            return;
        };
        if mission.started || mission.kind != MissionKind::Mission {
            return;
        }
        mission.started = true;
        mission.started_t = Some(t);
        let kind = EventKind::MissionStarted {
            mission_type: mission.mission_type.clone(),
            node: mission.node.clone(),
            tier: mission.tier,
        };
        self.emit(kind, true);
    }

    fn end(&mut self, why: &'static str) {
        if self.state.host_migration {
            return; // suspended until the new host's MissionInfo or SS_STARTED
        }
        if self
            .state
            .mission
            .as_ref()
            .is_some_and(|m| m.kind == MissionKind::Mission && !m.ended)
        {
            self.mission_end(why);
        }
    }

    fn mission_end(&mut self, why: &'static str) {
        let t = self.t;
        let Some(mission) = &mut self.state.mission else {
            return;
        };
        mission.ended = true;
        mission.ended_t = Some(t);
        let kind = EventKind::MissionEnd {
            why,
            result: mission.result,
            rounds: mission.rounds,
            node: mission.node.clone(),
            duration: ((t - mission.started_t.unwrap_or(t)) * 10.0).round() / 10.0,
        };
        // Consumed or not, the relic was for this mission.
        self.state.relic = None;
        self.own_relic_wait = None;
        self.picker_hide("mission end", None);
        self.close_reward_screen(true);
        self.emit(kind, why.starts_with("returned_to"));
    }

    fn reward_tier(&mut self, line: &str) {
        if let Some(n) = capture_u32(&SURVIVAL_RE, line) {
            if let Some(mission) = &mut self.state.mission {
                mission.survival_round = Some(n);
            }
            return;
        }
        let Some(caps) = REWARD_TIER_RE.captures(line) else {
            return;
        };
        let script = caps[1].to_owned();
        if script == "EndOfMatch" {
            return; // the interim end-of-mission screen repeats the last tier
        }
        let idx: usize = caps[2].parse().unwrap_or(0);
        let rotation = ROTATION
            .get(idx)
            .map_or_else(|| idx.to_string(), |r| (*r).to_owned());
        let mission = self
            .state
            .mission
            .get_or_insert_with(|| Mission::blank(MissionKind::Mission));
        mission.rounds = mission.survival_round.unwrap_or(mission.rounds + 1);
        mission.rotation = Some(rotation.clone());
        let round = mission.rounds;
        let verified = script == "SurvivalReward";
        self.emit(
            EventKind::RewardRound {
                round,
                rotation,
                script,
            },
            verified,
        );
    }

    fn eom(&mut self, line: &str) {
        if line.contains("EndOfMatch.lua: Initialize") {
            self.state.eom_visible = true;
            return;
        }
        if let Some(caps) = EOM_RE.captures(line) {
            if &caps[1] == "Succeeded" {
                self.set_result(MissionResult::Succeeded, true);
            } else {
                self.set_result(MissionResult::Failed, false);
            }
        }
    }

    fn set_result(&mut self, result: MissionResult, verified: bool) {
        if let Some(mission) = &mut self.state.mission {
            mission.result = Some(result);
        }
        self.emit(EventKind::Result { result }, verified);
    }

    // --- relic picker ------------------------------------------------------------------------

    fn open_picker(&mut self, trigger: &'static str) {
        if self.state.picker.is_some() {
            return;
        }
        let at = self.state.location;
        self.state.picker = Some(Picker {
            since: self.t,
            at,
            timer: None,
            chosen: None,
        });
        self.state.round_relics.clear();
        self.cancel_countdown("picker open");
        self.emit(EventKind::PickerOpen { at, trigger }, true);
    }

    fn picker_hide(&mut self, why: &'static str, at: Option<f64>) {
        let Some(picker) = self.state.picker.take() else {
            return;
        };
        let t = at.unwrap_or(self.t);
        let open_s = ((t - picker.since) * 1000.0).round() / 1000.0;
        self.emit_at(
            EventKind::PickerClose {
                why,
                chosen: picker.chosen,
                open_s,
            },
            t,
            true,
        );
    }

    fn timer(&mut self, line: &str) {
        let Some(caps) = TIMER_RE.captures(line) else {
            return;
        };
        let secs: u32 = caps[2].parse().unwrap_or(0);
        if &caps[1] != "nil" {
            return;
        }
        if secs == 0 {
            self.picker_hide("timer 0", None);
            return;
        }
        if let Some(picker) = &mut self.state.picker {
            picker.timer = Some(secs);
            self.emit(EventKind::PickerTimer { secs }, true);
        } else if let Some(screen) = &mut self.state.reward_screen {
            screen.phase = RewardPhase::Pick;
            screen.pick_s = Some(secs);
            let cards = screen.cards;
            self.emit(
                EventKind::RewardCards {
                    cards,
                    pick_s: secs,
                },
                true,
            );
        }
    }

    fn dialog_create(&mut self, line: &str) {
        if let Some(caps) = EQUIP_RE.captures(line) {
            let refine = caps.get(1).is_some();
            let cost = caps.get(4).and_then(|m| m.as_str().parse().ok());
            // No bracket = Intact (verified six times: Bronze projection); a bracket names it
            // (verified). A refine cost of 100 can only be Intact -> Radiant; 25 and 50 are
            // ambiguous (Flawless -> Radiant also costs 50), so the projection decides those.
            let (refinement, ref_known) = if let Some(bracket) = caps.get(3) {
                (Refinement::from_word(bracket.as_str()), true)
            } else if refine {
                (
                    cost.and_then(Refinement::from_intact_cost),
                    cost == Some(100),
                )
            } else {
                (Some(Refinement::Intact), true)
            };
            self.dialog = Some(Dialog {
                kind: DialogKind::Equip,
                name: caps[2].to_owned(),
                refinement,
                refine,
                cost,
                ref_known,
            });
            return;
        }
        if let Some(caps) = REFINE_RE.captures(line) {
            self.dialog = Some(Dialog {
                kind: DialogKind::Refine,
                name: caps[1].to_owned(),
                refinement: Refinement::from_word(&caps[2]),
                refine: true,
                cost: caps[3].parse().ok(),
                ref_known: true,
            });
            return;
        }
        if !line.contains(QUICK_MATCH_WAIT) {
            self.dialog = None;
        }
    }

    fn dialog_result(&mut self, line: &str) {
        let dialog = self.dialog.take();
        let (Some(caps), Some(dialog)) = (SEND_RESULT_RE.captures(line), dialog) else {
            return;
        };
        if &caps[1] != "4" {
            return; // 4 is Yes; anything else is a cancel
        }
        let era = Era::of_relic_name(&dialog.name);
        if let DialogKind::Refine = dialog.kind {
            self.emit(
                EventKind::RelicRefined {
                    name: dialog.name,
                    refinement: dialog.refinement,
                    cost: dialog.cost.unwrap_or(0),
                },
                true,
            );
            return;
        }
        self.state.relic = Some(EquippedRelic {
            name: dialog.name.clone(),
            era,
            refinement: dialog.refinement,
            t: self.t,
            refined_now: dialog.refine,
            path: None,
            ref_known: dialog.ref_known,
        });
        self.own_relic_wait = Some((self.t, era));
        if let Some(picker) = &mut self.state.picker {
            picker.chosen = Some(dialog.name.clone());
        }
        // The overlay switches to the relic's rewards card on this event. The picker may close
        // 0.1 s later (last confirm in the squad, orbiter vote) or only when its timer ends.
        let at = self.state.location;
        self.emit(
            EventKind::RelicEquipped {
                name: dialog.name,
                era,
                refinement: dialog.refinement,
                refined_now: dialog.refine,
                cost: dialog.cost,
                at,
            },
            true,
        );
    }

    fn projection(&mut self, line: &str) {
        if !line.contains("/Lotus/Types/Game/Projections/") {
            return;
        }
        let Some(caps) = PROJ_RE.captures(line) else {
            return;
        };
        let Some(relic) = ProjectedRelic::from_path(&caps[1]) else {
            return;
        };
        if let Some((since, era)) = self.own_relic_wait {
            if self.t - since > OWN_RELIC_WINDOW {
                self.own_relic_wait = None;
            } else if self.state.relic.is_some() && relic.era == era && self.could_be_own(&relic) {
                self.own_relic_wait = None;
                if let Some(own) = &mut self.state.relic {
                    own.path = Some(relic.path.clone());
                    own.refinement = Some(relic.refinement);
                    let kind = EventKind::OwnRelic {
                        name: own.name.clone(),
                        path: relic.path.clone(),
                        era: relic.era,
                        refinement: relic.refinement,
                    };
                    self.emit(kind, true);
                }
            }
        }
        if !self
            .state
            .mission_relics
            .iter()
            .any(|r| r.path == relic.path)
        {
            self.state.mission_relics.push(relic.clone());
        }
        if !self.state.round_relics.iter().any(|r| r.path == relic.path) {
            self.state.round_relics.push(relic.clone());
            let kind = EventKind::SquadRelic {
                relic,
                round_count: self.state.round_relics.len(),
                mission_count: self.state.mission_relics.len(),
            };
            self.emit(kind, true);
        }
    }

    fn could_be_own(&self, relic: &ProjectedRelic) -> bool {
        let Some(own) = &self.state.relic else {
            return false;
        };
        if own.ref_known && own.refinement.is_some_and(|r| r != relic.refinement) {
            return false;
        }
        if let Some(resolve) = &self.relic_name
            && let Some(name) = resolve(&relic.path)
            && name != own.name
        {
            return false;
        }
        true
    }

    fn filter(&mut self, line: &str) {
        let Some(caps) = FILTER_RE.captures(line) else {
            return;
        };
        let Some(filter) = keepable(&caps[1]) else {
            return;
        };
        let tenno = filter == SHIP_FILTER || filter == TENNO_FILTER;
        if self.state.input_filter.as_deref() != Some(filter.as_str()) {
            self.state.input_filter = Some(filter.clone());
            self.emit(EventKind::InputFilter { filter }, true);
        }
        if tenno && self.state.picker.is_some() {
            self.filter_close = Some(self.t); // committed on the next line unless the picker takes focus
        }
    }

    // --- reward screen -----------------------------------------------------------------------

    fn reward_open(&mut self) {
        self.picker_hide("reward screen", None);
        if self.state.reward_screen.is_none() {
            self.state.reward_screen = Some(RewardScreen {
                since: self.t,
                phase: RewardPhase::Opening,
                cards: 0,
                pick_s: None,
                role: None,
            });
            self.emit(EventKind::RewardScreenOpen, true);
        }
    }

    fn reward_choice(&mut self, line: &str) {
        if line.contains("Relic rewards initialized") {
            self.picker_hide("rewards initialized", None);
            return;
        }
        let Some(screen) = &mut self.state.reward_screen else {
            return;
        };
        if line.contains("Missing icon data!") {
            screen.cards += 1;
        } else if line.contains("Got rewards") {
            screen.phase = RewardPhase::Cards;
        } else if line.contains("Relic reward screen shut down") {
            self.close_reward_screen(false);
        } else if line.contains("Reward choice force closed") {
            self.close_reward_screen(true);
        }
    }

    fn close_reward_screen(&mut self, forced: bool) {
        if let Some(screen) = self.state.reward_screen.take() {
            self.emit(
                EventKind::RewardScreenClose {
                    cards: screen.cards,
                    forced,
                },
                true,
            );
        }
    }

    fn reward_info(&mut self, line: &str) {
        // Only the role: `Sending reward info from <id>` and the id after `got reward info from`
        // are never read (pick detection is F15).
        let Some(caps) = REWARD_INFO_RE.captures(line) else {
            return;
        };
        let role = if &caps[1] == "Host" {
            Role::Host
        } else {
            Role::Client
        };
        if let Some(screen) = &mut self.state.reward_screen {
            screen.role = Some(role);
        }
        // Host lines are from TennoScope's reward_log.rs, not the player's own log yet.
        self.set_host(role == Role::Host, "reward info", role == Role::Client);
    }

    // --- menus and screens -------------------------------------------------------------------

    fn foundry_open(&mut self) {
        if self.state.foundry.is_none() {
            self.state.foundry = Some(FoundryScreen { since: self.t });
        }
        self.emit(EventKind::FoundryOpen, true);
    }

    /// Leaving the Foundry is inferred from another screen taking focus or a level change: the game
    /// logs no close line, so the event is unverified. The ship's input filter is not a close: it
    /// is also logged when the item popup inside the Foundry closes (765.320 in the client log).
    fn foundry_close(&mut self, why: &'static str) {
        if self.state.foundry.take().is_some() {
            self.emit(EventKind::FoundryClose { why }, false);
        }
    }

    fn subscribe(&mut self, line: &str) {
        if line.contains(PICKER_FOCUS) {
            self.open_picker("subscribe");
        }
        let Some(caps) = SUBSCRIBE_RE.captures(line) else {
            return;
        };
        let screen = caps[1].to_owned();
        if screen.starts_with(CHAT_SCREEN) {
            return; // chat focus is noise
        }
        if self.state.foundry.is_some()
            && screen != FOUNDRY_SCREEN
            && !FOUNDRY_OVERLAYS.contains(&screen.as_str())
        {
            self.foundry_close("screen");
        }
        self.state.screen = Some(screen.clone());
        self.emit(EventKind::Screen { screen }, true);
    }

    fn hudvis(&mut self, line: &str) {
        let Some(caps) = HUDVIS_RE.captures(line) else {
            return;
        };
        let script = caps[1].to_owned();
        let value: u8 = caps[2].parse().unwrap_or(0);
        if script == "EndOfMatch" && value == 0 {
            self.state.eom_visible = false;
        }
        self.emit(EventKind::HudVis { script, value }, true);
    }
}

fn capture_u32(re: &Regex, line: &str) -> Option<u32> {
    re.captures(line)?.get(1)?.as_str().parse().ok()
}

fn parse_object(text: &str) -> Map<String, Value> {
    match serde_json::from_str(text) {
        Ok(Value::Object(map)) => map,
        _ => Map::new(),
    }
}

fn non_empty_str(map: &Map<String, Value>, key: &str) -> Option<String> {
    match map.get(key)? {
        Value::String(s) if !s.is_empty() => Some(s.clone()),
        _ => None,
    }
}

/// `Sun Dec  6 18:45:49 2026` (C `asctime`, UTC) -> unix seconds.
pub fn parse_ctime(text: &str) -> Option<i64> {
    let parts: Vec<&str> = text.split_whitespace().collect();
    let [_, month, day, hms, year] = parts.as_slice() else {
        return None;
    };
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let month = MONTHS.iter().position(|m| m == month)? as i64 + 1;
    let day: i64 = day.parse().ok()?;
    let year: i64 = year.parse().ok()?;
    let mut hms = hms.split(':').map(|x| x.parse::<i64>().ok());
    let (h, m, s) = (hms.next()??, hms.next()??, hms.next()??);
    if !(1..=31).contains(&day) || h > 23 || m > 59 || s > 60 {
        return None;
    }
    // Howard Hinnant's days_from_civil.
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    Some(days * 86_400 + h * 3600 + m * 60 + s)
}

/// Feed a whole log through a fresh context; return every event and the context.
pub fn replay(text: &str) -> (Vec<Event>, LogContext) {
    let mut ctx = LogContext::new();
    let mut events = Vec::new();
    for line in text.split('\n') {
        events.extend(ctx.feed(line));
    }
    (events, ctx)
}
