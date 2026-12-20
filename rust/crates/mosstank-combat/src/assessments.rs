//! What the weapons' appraisals said of their strength
//! ([`WeaponAssessments`]), kept as each answer arrives.
//!
//! The server counts the wielder's auras in the damage of a weapon in hand,
//! and the client keeps that number after the weapon is put away, without a
//! word on when it was taken. So each answer is read when it comes, with
//! where the weapon was and what ran on the character at that moment; an
//! appraisal nobody heard (the plugin was enabled later) is no source.

use std::collections::{HashMap, HashSet};

use ac_plugin_abi::items::{EquipmentItem, EquipmentObservation};
use ac_plugin_abi::world::{ObjectChange, ObjectChangeKind, WorldObject};
use mosstank_automation::Automation;
use mosstank_data::item_spells::ItemSpells;
use mosstank_data::weapon::strength::{self, Kind, Numbers, Strength};

/// One weapon's numbers: none where there was no such appraisal, or where
/// it could not be rid of a spell.
#[derive(Debug, Clone, Copy, Default)]
struct Known {
    /// The last appraisal taken while nobody wielded it.
    put_away: Option<Numbers>,
    /// The last taken in the character's hand.
    in_hand: Option<Numbers>,
}

/// The strengths of the weapons appraised this session.
#[derive(Debug, Default)]
pub struct WeaponAssessments {
    known: HashMap<u32, Known>,
    /// What the server's placements say the character has on. An appraisal
    /// and the weapon coming off can arrive together, and then the client's
    /// state is already the later one.
    worn: HashSet<u32>,
}

impl WeaponAssessments {
    /// An item went on or came off.
    pub fn on_placement(&mut self, observation: &EquipmentObservation) {
        if observation.is_removal {
            self.worn.remove(&observation.object_id);
        } else {
            self.worn.insert(observation.object_id);
        }
    }

    /// The client says an object changed.
    pub fn on_object_changed(&mut self, automation: &mut dyn Automation, change: &ObjectChange) {
        match (change.kind, &change.current) {
            (ObjectChangeKind::Released, _) => {
                self.known.remove(&change.object_id);
                self.worn.remove(&change.object_id);
            }
            (ObjectChangeKind::IdentReceived, Some(object)) => {
                self.on_appraised(automation, object);
            }
            _ => {}
        }
    }

    /// Reads a weapon's appraisal, wherever the weapon is: one appraised on
    /// a corpse is not appraised again when it is looted.
    fn on_appraised(&mut self, automation: &mut dyn Automation, object: &WorldObject) {
        if !strength::is_weapon(object.object_class) {
            return;
        }
        let in_hand = object.wielder_id != 0 || self.worn.contains(&object.object_id);
        if in_hand && !object.is_owned {
            // In someone else's hand, under auras nobody can tell.
            return;
        }
        let Some(properties) = automation.item_properties(object.object_id) else {
            return;
        };
        let running = if in_hand {
            automation.active_enchantments()
        } else {
            Vec::new()
        };
        let numbers = Numbers::of_assessment(
            object.object_class,
            &properties,
            &ItemSpells::split(&object.spell_ids),
            &running,
            &mut |spell| automation.spells().try_get(spell).map(|info| info.family),
        );
        let known = self.known.entry(object.object_id).or_default();
        if in_hand {
            known.in_hand = numbers;
        } else {
            known.put_away = numbers;
        }
    }

    /// The character left the world.
    pub fn clear(&mut self) {
        self.known.clear();
        self.worn.clear();
    }

    /// How hard a weapon hits: by the last appraisal taken while it was not
    /// wielded, else by the one taken in hand; none when neither says.
    #[must_use]
    pub fn strength(&self, item: &EquipmentItem) -> Option<Strength> {
        let kind = Kind::of(item)?;
        let known = self.known.get(&item.object_id)?;
        let of = |numbers: Option<Numbers>| numbers.and_then(|numbers| numbers.strength(kind));
        of(known.put_away).or_else(|| of(known.in_hand))
    }
}
