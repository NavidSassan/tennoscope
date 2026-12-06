use serde::{Deserialize, Serialize};

/// A mod's rarity, which sets what each rank costs to fuse.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub enum Rarity {
    Common,
    Uncommon,
    Rare,
    Legendary,
}

impl Rarity {
    /// WFCD's spelling. Anything else, including a missing rarity, is unknown, and so is the cost
    /// of fusing that card.
    pub fn from_wfcd(rarity: &str) -> Option<Self> {
        match rarity {
            "Common" => Some(Self::Common),
            "Uncommon" => Some(Self::Uncommon),
            "Rare" => Some(Self::Rare),
            "Legendary" => Some(Self::Legendary),
            _ => None,
        }
    }

    /// Endo and credits for the first rank. Every later rank costs twice the one before it, for
    /// Endo and credits alike, so these two numbers fix the whole table.
    const fn base(self) -> (u64, u64) {
        match self {
            Self::Common => (10, 483),
            Self::Uncommon => (20, 966),
            Self::Rare => (30, 1_449),
            Self::Legendary => (40, 1_932),
        }
    }
}

/// What fusing costs, in the two currencies the game charges.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize)]
pub struct FusionCost {
    pub endo: u64,
    pub credits: u64,
}

impl FusionCost {
    /// Fusing one copy from rank `from` to rank `to`. Rank r costs base × 2^(r-1), so the ranks
    /// from `from` up to `to` sum to base × (2^to − 2^from). Nothing to do costs nothing.
    pub fn rank_up(rarity: Rarity, from: u32, to: u32) -> Self {
        if from >= to {
            return Self::default();
        }
        let (endo, credits) = rarity.base();
        let doublings = (1u64 << to) - (1u64 << from);
        Self {
            endo: endo * doublings,
            credits: credits * doublings,
        }
    }

    pub fn times(self, copies: u32) -> Self {
        Self {
            endo: self.endo * u64::from(copies),
            credits: self.credits * u64::from(copies),
        }
    }

    pub fn plus(self, other: Self) -> Self {
        Self {
            endo: self.endo + other.endo,
            credits: self.credits + other.credits,
        }
    }
}

/// Unranked copies one arcane at `rank` is made of. An arcane ranks by absorbing copies, rank r
/// taking r + 1 more than rank r − 1 did: 1, 3, 6, 10, 15, 21.
pub const fn arcane_copies(rank: u32) -> u32 {
    (rank + 1) * (rank + 2) / 2
}

/// The highest rank `copies` unranked copies fuse into.
pub fn arcane_rank_from(copies: u32) -> u32 {
    let mut rank = 0;
    while arcane_copies(rank + 1) <= copies {
        rank += 1;
    }
    rank
}
