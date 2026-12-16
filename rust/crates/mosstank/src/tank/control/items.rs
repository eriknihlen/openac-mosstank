//! The profile's items for the control service: what the Items and
//! Consumables pages list, what a hunt lacks without more of them, and the
//! pages' own Add and Remove for items the character carries.
//!
//! An add waits for the item's appraisal as the Add button does, so a list
//! of them is worked off over the ticks ([`Adding`]), and the steps queued
//! after it wait for it.

use std::collections::VecDeque;

use ac_plugin_abi::items::InventoryItem;
use ac_plugin_abi::world::ObjectClass;
use mosstank_automation::Automation;
use mosstank_combat::{gate, pets};
use openac_plugin_compat::json::JsonValue;

use super::super::{Core, TankCx};
use super::Step;
use super::wire::{self, Reply, clip, count, text, text_or_null};

/// The skills that attack with magic: life, war and void.
const ATTACK_MAGIC_SKILLS: [u32; 3] = [33, 34, 43];

/// The most items an answer lists, and the most characters of each name.
const LISTED_ITEMS: usize = 300;
const ITEM_NAME_CHARS: usize = 64;

/// A list of items being added, one after the other.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Adding {
    left: VecDeque<u32>,
    /// The one waiting for its appraisal.
    current: Option<u32>,
}

impl Adding {
    pub(super) fn of(ids: &[u32]) -> Self {
        Self {
            left: ids.iter().copied().collect(),
            current: None,
        }
    }

    /// Whether the next of them waits to be begun.
    pub(super) fn is_ready(&self) -> bool {
        self.current.is_none()
    }
}

fn is_trained(automation: &mut dyn Automation, skill_id: u32) -> Option<bool> {
    use ac_plugin_abi::character::Training;
    automation
        .try_get_skill(skill_id)
        .map(|skill| matches!(skill.training, Training::Trained | Training::Specialized))
}

impl Core {
    /// Forgets the add the service waits on; the player's own goes on.
    pub(super) fn give_up_item_addition(&mut self) {
        if let Some(id) = self
            .control
            .adding
            .as_ref()
            .and_then(|adding| adding.current)
        {
            self.panel.admission.give_up(id);
        }
    }
}

impl TankCx<'_> {
    /// What keeps a hunt from doing anything, in words: what the macro's
    /// start asks for, the wand the combat gate stops the macro over, and a
    /// weapon to fight with.
    pub(super) fn missing_for_hunt(&mut self) -> Vec<String> {
        let mut missing = Vec::new();
        if !self.core.profiles.has_active_profile() {
            missing.push(
                self.core
                    .profiles
                    .load_failure_notice()
                    .unwrap_or("Cannot start without a complete settings profile.")
                    .to_owned(),
            );
            return missing;
        }
        let automation = self.client.rules();
        let combat = &self.core.settings.combat;
        let owned = automation.owned_items_shared();
        let has_weapon = pets::in_items_page_order(&owned, combat)
            .iter()
            .any(|item| {
                matches!(
                    item.object_class,
                    ObjectClass::MeleeWeapon | ObjectClass::MissileWeapon
                )
            });
        let lacks_wand = gate::lacks_wand(automation, combat);
        let casts_buffs = self.core.settings.buffs.enabled
            && !automation.spells().known_self_buffs_shared().is_empty();
        if lacks_wand && (casts_buffs || !has_weapon) {
            missing.push(
                "a wand: add one the character carries (a wand, staff or orb) with items.add; without one the macro stops as soon as it has to cast"
                    .to_owned(),
            );
        }
        // With a wand it may still attack by magic, unless the character is
        // known to have none of its skills.
        let casts_attacks = ATTACK_MAGIC_SKILLS
            .iter()
            .any(|skill| is_trained(automation, *skill) != Some(false));
        if !has_weapon && (lacks_wand || !casts_attacks) {
            missing.push(
                "a weapon: add the one the character fights with with items.add (a caster of attack spells needs only the wand)"
                    .to_owned(),
            );
        }
        missing
    }

    /// The answer to `items`.
    pub(super) fn items_requested(&mut self) -> Reply {
        if let Some(refusal) = self.refuse_out_of_world() {
            return refusal;
        }
        let missing = self.missing_for_hunt();
        let listed = self.listed_items();
        let total = listed.len();
        let items = listed.into_iter().take(LISTED_ITEMS).map(|item| {
            JsonValue::object([
                (
                    "id",
                    item.object_id
                        .map_or(JsonValue::Null, |id| count(u64::from(id))),
                ),
                ("name", text(clip(&item.name, ITEM_NAME_CHARS))),
                ("for", text(item.purpose)),
                ("carried", JsonValue::Bool(item.carried)),
            ])
        });
        let reply = if total > LISTED_ITEMS {
            Reply::noticed(&format!(
                "only the first {LISTED_ITEMS} of {total} are listed"
            ))
        } else {
            Reply::ok()
        };
        let profile = self.core.profiles.selected();
        reply
            .with("profile", text_or_null(Some(&profile)))
            .with("items", JsonValue::array(items))
            .with("missing", words(missing))
    }

    /// The items of `ids` the character carries, in order, or the refusal
    /// when one is not.
    fn carried_items(&mut self, ids: &[u32]) -> Result<Vec<InventoryItem>, Reply> {
        if let Some(refusal) = self.refuse_out_of_world() {
            return Err(refusal);
        }
        let owned = self.client.rules().owned_items_shared();
        ids.iter()
            .map(|id| {
                owned
                    .iter()
                    .find(|item| item.object_id == *id)
                    .cloned()
                    .ok_or_else(|| {
                        Reply::refused(&format!("the character does not carry an item {id}"))
                    })
            })
            .collect()
    }

    /// Queues an add or a remove, with the profile it changes and the items'
    /// names in the answer.
    pub(super) fn change_items_requested(&mut self, ids: Vec<u32>, add: bool) -> Reply {
        let items = match self.carried_items(&ids) {
            Ok(items) => items,
            Err(refusal) => return refusal,
        };
        let step = if add {
            Step::AddItems(ids)
        } else {
            Step::RemoveItems(ids)
        };
        let reply = self.queue_step(step, Vec::new());
        if !reply.is_ok() {
            return reply;
        }
        let profile = self.core.profiles.selected();
        let items = items.iter().map(|item| {
            JsonValue::object([
                ("id", count(u64::from(item.object_id))),
                ("name", text(clip(&item.name, ITEM_NAME_CHARS))),
            ])
        });
        reply
            .with("profile", wire::text(profile))
            .with("items", JsonValue::array(items))
    }

    /// Takes items off the pages; none when one of them is not listed.
    pub(super) fn remove_items(&mut self, ids: &[u32]) -> Result<(), String> {
        let owned = self.client.rules().owned_items_shared();
        let mut items = Vec::new();
        for id in ids {
            let item = owned
                .iter()
                .find(|item| item.object_id == *id)
                .ok_or_else(|| format!("the character no longer carries item {id}"))?;
            if !self.is_listed(item) {
                return Err(format!("{} is not in the profile", item.name));
            }
            items.push(item.clone());
        }
        for item in &items {
            self.remove_carried_item(item)?;
        }
        Ok(())
    }

    /// Begins the next add of the list under way, when the one before it is
    /// done. Whether it did a tick's worth.
    pub(super) fn begin_next_item(&mut self) -> bool {
        let Some(mut adding) = self.core.control.adding.take() else {
            return false;
        };
        // An add of the player's own comes first.
        if self.item_addition_under_way().is_some() {
            self.core.control.adding = Some(adding);
            return false;
        }
        while let Some(id) = adding.left.pop_front() {
            let owned = self.client.rules().owned_items_shared();
            let Some(item) = owned.iter().find(|item| item.object_id == id) else {
                let why = format!("the character no longer carries item {id}");
                self.core.control.fail("items.add", &why);
                return true;
            };
            // One already there is as asked.
            if self.is_listed(item) {
                continue;
            }
            adding.current = Some(id);
            self.core.control.adding = Some(adding);
            self.begin_item_addition(item, None);
            return true;
        }
        false
    }

    /// Looks whether the add under way is over: the next one's turn, or a
    /// failure, which drops the rest.
    pub(super) fn judge_item_addition(&mut self) {
        let Some(id) = self
            .core
            .control
            .adding
            .as_ref()
            .and_then(|adding| adding.current)
        else {
            return;
        };
        let result = match self.take_item_addition_outcome(id) {
            Some(result) => result,
            None if self.item_addition_under_way() == Some(id) => return,
            // The player's own add took its place.
            None => Err("another item was added at the same time; ask again".to_owned()),
        };
        match result {
            Ok(()) => {
                if let Some(adding) = &mut self.core.control.adding {
                    adding.current = None;
                    if adding.left.is_empty() {
                        self.core.control.adding = None;
                    }
                }
            }
            Err(why) => {
                self.core.control.adding = None;
                self.core.control.fail("items.add", &why);
            }
        }
    }
}

/// Sentences as a JSON list.
pub(super) fn words(lines: Vec<String>) -> JsonValue {
    JsonValue::array(lines.into_iter().map(text))
}
