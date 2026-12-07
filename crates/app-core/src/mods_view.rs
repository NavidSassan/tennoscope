//! F12's section of the plan: the mods-planner engine fed from the planner's own file (F3).
//!
//! Holdings and the Endo and credits held come from the newest stored sync, never from
//! TennoScope's database, so this section and every other planner section read the same
//! snapshot. Prices for missing cards come from TennoScope's daily table, by the card's name.

use std::collections::BTreeMap;

use mods_planner::{ModCatalog, ModsInput, ModsView, plan};
use planner_state::SyncView;
use warframe_acquisition::PriceTable;
use warframe_domain::{CatalogItem, InventoryEntry, ItemId};

/// The mods section, or one marked not computed (`available: false`) until both a catalogue and
/// a stored sync exist: an empty list then would read as "nothing missing".
pub fn mods_view(
    catalog: Option<&ModCatalog>,
    sync: Option<&SyncView>,
    prices: Option<&PriceTable>,
) -> ModsView {
    let (Some(catalog), Some(sync)) = (catalog, sync) else {
        return ModsView::default();
    };
    let holdings: Vec<InventoryEntry> = sync
        .rows
        .iter()
        .filter_map(|(id, row)| {
            // A row whose id or name would not make a catalogue item was already refused by
            // TennoScope when it was stored; skipping it here costs one card at most.
            let item =
                CatalogItem::new(ItemId::new(id.as_str()).ok()?, &row.name, row.category).ok()?;
            let mut entry = InventoryEntry::new(item, row.quantity)
                .with_mastered(row.mastered)
                .with_equipped(row.equipped)
                .with_pending(row.pending);
            entry.rank = row.rank;
            entry.max_rank = row.max_rank;
            Some(entry)
        })
        .collect();
    let prices: BTreeMap<String, u32> = prices
        .map(|table| {
            catalog
                .cards()
                .filter_map(|card| Some((card.path.clone(), table.price_for(&card.name)?)))
                .collect()
        })
        .unwrap_or_default();
    plan(&ModsInput {
        catalog,
        holdings: &holdings,
        prices: &prices,
        endo: sync.account.currencies.endo,
        credits: sync.account.currencies.credits,
    })
}
