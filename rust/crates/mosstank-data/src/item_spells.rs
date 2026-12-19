//! The spells an appraisal lists on an item. The server puts the item's own
//! spells and the enchantments now active on it in one list, the active ones
//! marked with the high bit; Decal showed them as two.

/// The appraisal's mark on a spell active on the item.
pub const ACTIVE_ON_ITEM: u32 = 0x8000_0000;

/// An appraisal's spell list, split as Decal splits it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ItemSpells {
    /// The item's own spells (`wo.Spell(i)`), in the appraisal's order.
    pub own: Vec<u32>,
    /// The enchantments active on it (`wo.ActiveSpell(i)`), unmarked, in
    /// the appraisal's order.
    pub active: Vec<u32>,
}

impl ItemSpells {
    /// Splits the list an appraisal gave.
    #[must_use]
    pub fn split(appraised: &[u32]) -> Self {
        let mut lists = Self::default();
        for &id in appraised {
            if id & ACTIVE_ON_ITEM == 0 {
                lists.own.push(id);
            } else {
                lists.active.push(id & !ACTIVE_ON_ITEM);
            }
        }
        lists
    }

    /// The same for a world object, whose active spells a client may also
    /// list on their own (`active`).
    #[must_use]
    pub fn of_object(appraised: &[u32], active: &[u32]) -> Self {
        let mut lists = Self::split(appraised);
        for &id in active {
            let id = id & !ACTIVE_ON_ITEM;
            if !lists.active.contains(&id) {
                lists.active.push(id);
            }
        }
        lists
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_marked_spells_are_the_active_ones() {
        let lists = ItemSpells::split(&[2592, ACTIVE_ON_ITEM | 1486, 5000]);
        assert_eq!(lists.own, [2592, 5000]);
        assert_eq!(lists.active, [1486]);
    }

    #[test]
    fn an_active_spell_listed_twice_counts_once() {
        let lists = ItemSpells::of_object(&[ACTIVE_ON_ITEM | 1486], &[1486, 7]);
        assert_eq!(lists.own, [0_u32; 0]);
        assert_eq!(lists.active, [1486, 7]);
    }
}
