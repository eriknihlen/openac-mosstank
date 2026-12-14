//! What a profile is for. Every `.utl` is a loot profile, but the loot
//! profile is also how MossTank tells autovendor what to buy and sell,
//! autopack where things go, and the item giver, equipment and count tools
//! which items they mean. Each reads only some of the actions, and some
//! read the keep-up-to count their own way; the mode shows a profile in
//! the words of the tool that reads it.
//!
//! The file has nowhere to keep the mode: it is guessed from where the file
//! is, and changing it changes only what the editor shows, never a rule.
//!
//! Every tool takes the first rule that matches an item, so a rule whose
//! action the tool does not act on still decides that item: the tool
//! leaves it alone, and no rule below it gets a say.

use std::path::Path;

use mosstank_formats::utl::{LootAction, LootRule};

/// A profile's purpose.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Mode {
    /// The looter's profile: every action.
    #[default]
    Loot,
    /// `/ub autovendor`: buys what Keep rules match, sells what Sell rules do.
    Vendor,
    /// `/ub autopack`: a keep-up-to rule's count lists its packs.
    Pack,
    /// `/ub ig`, `/ub equip` and `/ub count`: an item a Keep rule matches.
    Match,
}

/// The modes, in the order the editor offers them.
pub const MODES: [Mode; 4] = [Mode::Loot, Mode::Vendor, Mode::Pack, Mode::Match];

/// The most packs one autopack rule can list: the count is a whole number
/// of at most nine digits.
pub const MAXIMUM_PACKS: usize = 9;

impl Mode {
    /// The mode a file is for, by its folder or its name: `autovendor/`,
    /// `itemgiver/` and `equip/` (at any tier of the UB tree), or a name
    /// ending in `.AutoPack.utl`. Anything else is a loot profile.
    #[must_use]
    pub fn detect(path: &Path) -> Self {
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        if name.ends_with(".autopack.utl") {
            return Self::Pack;
        }
        let folder = path
            .parent()
            .and_then(Path::file_name)
            .map(|name| name.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        match folder.as_str() {
            "autovendor" => Self::Vendor,
            "itemgiver" | "equip" => Self::Match,
            _ => Self::Loot,
        }
    }

    /// Its name in the editor.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Loot => "Loot",
            Self::Vendor => "Autovendor",
            Self::Pack => "Autopack",
            Self::Match => "Item giver / equip / count",
        }
    }

    /// What reads a profile of this mode, and how.
    #[must_use]
    pub const fn description(self) -> &'static str {
        match self {
            Self::Loot => "The looter's profile: every action, and the salvage-combining settings.",
            Self::Vendor => {
                "/ub autovendor: buys what Buy rules match from the vendor, sells what Sell \
                 rules match from your inventory. Profiles in the autovendor folder."
            }
            Self::Pack => {
                "/ub autopack: moves what Pack-into rules match to their packs. \
                 <character>.AutoPack.utl or Default.AutoPack.utl, or any profile named on \
                 the command line."
            }
            Self::Match => {
                "/ub ig gives, /ub equip wears and /ub count counts the items Match rules \
                 match. Profiles in the itemgiver and equip folders, or any named on the \
                 command line."
            }
        }
    }

    /// Whether the salvage-combining settings mean anything here.
    #[must_use]
    pub const fn has_salvage(self) -> bool {
        matches!(self, Self::Loot)
    }

    /// The actions offered for a rule.
    #[must_use]
    pub const fn actions(self) -> &'static [LootAction] {
        match self {
            Self::Loot => &[
                LootAction::Keep,
                LootAction::KeepUpTo,
                LootAction::Salvage,
                LootAction::Sell,
                LootAction::Read,
                LootAction::NoLoot,
                LootAction::User1,
                LootAction::User2,
                LootAction::User3,
                LootAction::User4,
                LootAction::User5,
            ],
            Self::Vendor => &[
                LootAction::Keep,
                LootAction::KeepUpTo,
                LootAction::Sell,
                LootAction::NoLoot,
            ],
            Self::Pack => &[LootAction::KeepUpTo, LootAction::NoLoot],
            Self::Match => &[LootAction::Keep, LootAction::NoLoot],
        }
    }

    /// Whether the tool acts on `action` (Don't loot, the plain way to skip
    /// an item, counts as acted on everywhere).
    #[must_use]
    pub fn reads(self, action: LootAction) -> bool {
        match self {
            Self::Loot => true,
            // A Match tool takes keep-up-to as Keep and ignores its count.
            Self::Match => matches!(
                action,
                LootAction::Keep | LootAction::KeepUpTo | LootAction::NoLoot
            ),
            _ => self.actions().contains(&action),
        }
    }

    /// An action's name in this mode.
    #[must_use]
    pub const fn action_label(self, action: LootAction) -> &'static str {
        match (self, action) {
            (Self::Vendor, LootAction::Keep) => "Buy all",
            (Self::Vendor, LootAction::KeepUpTo) => "Buy up to",
            (Self::Vendor | Self::Match, LootAction::NoLoot) => "Skip",
            (Self::Pack, LootAction::KeepUpTo) => "Pack into",
            (Self::Pack, LootAction::NoLoot) => "Leave in place",
            (Self::Match, LootAction::Keep | LootAction::KeepUpTo) => "Match",
            (_, action) => loot_label(action),
        }
    }

    /// What an action does in this mode, for its tooltip.
    #[must_use]
    pub const fn action_hint(self, action: LootAction) -> Option<&'static str> {
        Some(match (self, action) {
            (Self::Vendor, LootAction::Keep) => {
                "Buys every one the vendor sells. An item you own that this rule matches is \
                 never sold."
            }
            (Self::Vendor, LootAction::KeepUpTo) => {
                "Buys until you carry this many (for a pack: until you own this many packs). \
                 An item you own that this rule matches is never sold."
            }
            (Self::Vendor, LootAction::Sell) => {
                "Sells it to the vendor, when the vendor buys that kind of item."
            }
            (Self::Vendor | Self::Match, LootAction::NoLoot) => {
                "Leaves the item alone, and the rules below never see it: put it above a \
                 wider rule to make an exception."
            }
            (Self::Pack, LootAction::KeepUpTo) => {
                "Moves the item to the first of these packs that has room."
            }
            (Self::Pack, LootAction::NoLoot) => {
                "Leaves the item where it is, and the rules below never see it."
            }
            (Self::Match, LootAction::Keep | LootAction::KeepUpTo) => {
                "The item is given, worn or counted."
            }
            _ => return None,
        })
    }

    /// Why the tool skips a rule's action; `None` when it acts on it.
    #[must_use]
    pub fn ignored(self, action: LootAction) -> Option<String> {
        if self.reads(action) {
            return None;
        }
        let what = match self {
            Self::Loot => return None,
            Self::Vendor => "Autovendor neither buys nor sells on",
            Self::Pack => "Autopack moves nothing on",
            Self::Match => "Item giver, equip and count only take Match, not",
        };
        Some(format!(
            "{what} {}: an item this rule matches is left alone, and the rules below it \
             never see that item.",
            loot_label(action)
        ))
    }

    /// The short form of a rule's action in the rule list.
    #[must_use]
    pub fn badge(self, rule: &LootRule) -> String {
        match (self, rule.action) {
            (Self::Loot, LootAction::KeepUpTo) => format!("Keep {}", rule.keep_count),
            (Self::Vendor, LootAction::KeepUpTo) => format!("Buy {}", rule.keep_count),
            (Self::Pack, LootAction::KeepUpTo) => pack_order(rule.keep_count).map_or_else(
                || "No pack".to_owned(),
                |packs| {
                    let digits: Vec<String> = packs.iter().map(ToString::to_string).collect();
                    format!("Pack {}", digits.join(","))
                },
            ),
            (mode, action) => mode.action_label(action).to_owned(),
        }
    }
}

/// An action's name in a loot profile.
#[must_use]
pub const fn loot_label(action: LootAction) -> &'static str {
    match action {
        LootAction::NoLoot => "Don't loot",
        LootAction::Keep => "Keep",
        LootAction::Salvage => "Salvage",
        LootAction::Sell => "Sell",
        LootAction::Read => "Read",
        LootAction::User1 => "User 1",
        LootAction::User2 => "User 2",
        LootAction::User3 => "User 3",
        LootAction::User4 => "User 4",
        LootAction::User5 => "User 5",
        LootAction::KeepUpTo => "Keep up to",
        LootAction::ManaStone => "Mana stone",
        LootAction::ManaTank => "Mana tank",
    }
}

/// The packs an autopack count lists, first choice first (0 is the main
/// pack): its decimal digits, as autopack reads them. `None` for a negative
/// count, which lists none.
#[must_use]
pub fn pack_order(keep_count: i32) -> Option<Vec<u8>> {
    (keep_count >= 0).then(|| keep_count.to_string().bytes().map(|b| b - b'0').collect())
}

/// The count that lists `packs`; `None` when no count can: an empty list,
/// more than [`MAXIMUM_PACKS`], a digit above 9, or the main pack first
/// with more after it (a number does not start with 0).
#[must_use]
pub fn pack_count(packs: &[u8]) -> Option<i32> {
    if packs.is_empty()
        || packs.len() > MAXIMUM_PACKS
        || packs.iter().any(|&pack| pack > 9)
        || (packs.len() > 1 && packs[0] == 0)
    {
        return None;
    }
    packs.iter().try_fold(0_i32, |count, &pack| {
        count.checked_mul(10)?.checked_add(i32::from(pack))
    })
}

/// Why [`pack_count`] cannot hold `packs`, for a greyed-out button. A count
/// read from a file can list ten packs; a change that keeps ten is refused
/// until one is removed.
#[must_use]
pub fn pack_count_refusal(packs: &[u8]) -> &'static str {
    if packs.is_empty() {
        "A rule needs at least one pack."
    } else if packs.len() > MAXIMUM_PACKS {
        "A rule can list at most 9 packs: remove one first."
    } else if packs.iter().any(|&pack| pack > 9) {
        "Packs are numbered 0 to 9."
    } else {
        "The main pack can only come first when it is the only one."
    }
}

/// `packs` with `pack` added: last, or, when the main pack is the only one
/// (and so cannot be followed), first. `None` when `pack` is listed already
/// or no count can hold the list.
#[must_use]
pub fn pack_added(packs: &[u8], pack: u8) -> Option<Vec<u8>> {
    if packs.contains(&pack) {
        return None;
    }
    let mut last = packs.to_vec();
    last.push(pack);
    if pack_count(&last).is_some() {
        return Some(last);
    }
    let mut first = vec![pack];
    first.extend_from_slice(packs);
    pack_count(&first).is_some().then_some(first)
}

/// `packs` with the one at `position` changed to `pack`. `None` when that
/// changes nothing, `pack` is listed elsewhere, or no count can hold it.
#[must_use]
pub fn pack_replaced(packs: &[u8], position: usize, pack: u8) -> Option<Vec<u8>> {
    if packs.get(position) == Some(&pack) || packs.contains(&pack) {
        return None;
    }
    let mut changed = packs.to_vec();
    *changed.get_mut(position)? = pack;
    pack_count(&changed).is_some().then_some(changed)
}

/// A pack's name: the main pack, or a side pack by its number.
#[must_use]
pub fn pack_label(pack: u8) -> String {
    if pack == 0 {
        "Main pack".to_owned()
    } else {
        format!("Pack {pack}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_the_mode_by_folder_and_name() {
        let cases = [
            ("C:/vtank/mosstank/loot/Loot.utl", Mode::Loot),
            ("C:/vtank/mosstank/ub/autovendor/Archmage.utl", Mode::Vendor),
            (
                "C:/vtank/mosstank/ub/Coldeve/Zero/AutoVendor/Archmage.utl",
                Mode::Vendor,
            ),
            ("C:/vtank/mosstank/ub/itemgiver/muled.utl", Mode::Match),
            (
                "C:/vtank/mosstank/ub/Coldeve/Zero/equip/raid.utl",
                Mode::Match,
            ),
            ("C:/vtank/mosstank/loot/Zero Cool.AutoPack.utl", Mode::Pack),
            ("default.autopack.utl", Mode::Pack),
            ("autopack.utl", Mode::Loot),
        ];
        for (path, mode) in cases {
            assert_eq!(Mode::detect(Path::new(path)), mode, "{path}");
        }
    }

    #[test]
    fn pack_counts_round_trip() {
        assert_eq!(pack_order(312), Some(vec![3, 1, 2]));
        assert_eq!(pack_order(0), Some(vec![0]));
        assert_eq!(pack_order(-1), None);
        assert_eq!(pack_count(&[3, 1, 2]), Some(312));
        assert_eq!(pack_count(&[3, 0]), Some(30));
        assert_eq!(pack_count(&[0]), Some(0));
        assert_eq!(pack_count(&[0, 1]), None);
        assert_eq!(pack_count(&[]), None);
        assert_eq!(pack_count(&[9; 9]), Some(999_999_999));
        assert_eq!(pack_count(&[1; 10]), None);
    }

    #[test]
    fn a_refused_pack_list_says_why() {
        assert_eq!(
            pack_count_refusal(&[0, 1]),
            "The main pack can only come first when it is the only one."
        );
        // A count read from a file can list ten packs; reordering keeps ten.
        assert_eq!(
            pack_count_refusal(&[2, 1, 3, 4, 5, 6, 7, 8, 9, 0]),
            "A rule can list at most 9 packs: remove one first."
        );
    }

    #[test]
    fn a_lone_main_pack_can_be_added_to_and_changed() {
        // The main pack cannot be followed, so a pack added to it goes first.
        assert_eq!(pack_added(&[0], 2), Some(vec![2, 0]));
        assert_eq!(pack_added(&[3], 0), Some(vec![3, 0]));
        assert_eq!(pack_added(&[3, 1], 2), Some(vec![3, 1, 2]));
        assert_eq!(pack_added(&[3, 1], 1), None);
        assert_eq!(pack_added(&[1; 9], 2), None);
        assert_eq!(pack_replaced(&[0], 0, 4), Some(vec![4]));
        assert_eq!(pack_replaced(&[4], 0, 0), Some(vec![0]));
        assert_eq!(pack_replaced(&[4, 2], 0, 0), None);
        assert_eq!(pack_replaced(&[4, 2], 1, 0), Some(vec![4, 0]));
        assert_eq!(pack_replaced(&[4, 2], 1, 4), None);
        assert_eq!(pack_replaced(&[4], 3, 1), None);
    }

    #[test]
    fn only_the_tools_actions_are_read() {
        assert!(Mode::Loot.ignored(LootAction::User3).is_none());
        assert!(Mode::Vendor.ignored(LootAction::Sell).is_none());
        assert!(Mode::Vendor.ignored(LootAction::Salvage).is_some());
        assert!(Mode::Pack.ignored(LootAction::Keep).is_some());
        assert!(Mode::Pack.ignored(LootAction::NoLoot).is_none());
        assert!(Mode::Match.ignored(LootAction::KeepUpTo).is_none());
        assert!(Mode::Match.ignored(LootAction::Sell).is_some());
    }
}
