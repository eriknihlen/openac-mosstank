//! The Monsters page: VTank's twenty-three-column rule grid, the add box
//! and the add-selected button.

use ac_plugin_abi::ui::UiValue;
use ac_plugin_abi::world::ObjectClass;
use mosstank_combat::controller::is_profiled;
use mosstank_combat::pets::is_pet_device;
use mosstank_data::damage::MonsterDamageType;
use mosstank_settings::monster::{
    MonsterActionFlags, MonsterRule, MonsterRuleActions, secondary_equip, weapon_to_use,
};

use super::meta_tab::{MOVE_DOWN_ICON, MOVE_UP_ICON};
use super::{Arg, i, t, tl};
use crate::tank::TankCx;

/// The damage cell's cycle (`MonsterDamageCycle`).
pub(super) const MONSTER_DAMAGE_CYCLE: [MonsterDamageType; 14] = [
    MonsterDamageType::Pierce,
    MonsterDamageType::Bludgeon,
    MonsterDamageType::Slash,
    MonsterDamageType::Acid,
    MonsterDamageType::Electric,
    MonsterDamageType::Cold,
    MonsterDamageType::Fire,
    MonsterDamageType::Harm,
    MonsterDamageType::Auto,
    MonsterDamageType::VoidBasic,
    MonsterDamageType::DrainAuto,
    MonsterDamageType::Prismatic,
    MonsterDamageType::Random,
    MonsterDamageType::Fists,
];

/// The extra vulnerability's cycle.
pub(super) const MONSTER_EXTRA_VULNERABILITY_CYCLE: [MonsterDamageType; 9] = [
    MonsterDamageType::Pierce,
    MonsterDamageType::Bludgeon,
    MonsterDamageType::Slash,
    MonsterDamageType::Acid,
    MonsterDamageType::Electric,
    MonsterDamageType::Cold,
    MonsterDamageType::Fire,
    MonsterDamageType::Auto,
    MonsterDamageType::None,
];

/// The pet element's cycle.
pub(super) const MONSTER_PET_DAMAGE_CYCLE: [MonsterDamageType; 10] = [
    MonsterDamageType::Pierce,
    MonsterDamageType::Bludgeon,
    MonsterDamageType::Slash,
    MonsterDamageType::Acid,
    MonsterDamageType::Electric,
    MonsterDamageType::Cold,
    MonsterDamageType::Fire,
    MonsterDamageType::PlayerAuto,
    MonsterDamageType::Auto,
    MonsterDamageType::None,
];

/// The fourteen check columns, in the grid's order, by binding name.
const FLAG_COLUMNS: [(&str, &str, MonsterActionFlags); 14] = [
    (
        "MonsterFesterColumn",
        "ToggleMonsterFesterAt",
        MonsterActionFlags::FESTER,
    ),
    (
        "MonsterBroadsideColumn",
        "ToggleMonsterBroadsideAt",
        MonsterActionFlags::BROADSIDE,
    ),
    (
        "MonsterGravityWellColumn",
        "ToggleMonsterGravityWellAt",
        MonsterActionFlags::GRAVITY_WELL,
    ),
    (
        "MonsterImperilColumn",
        "ToggleMonsterImperilAt",
        MonsterActionFlags::IMPERIL,
    ),
    (
        "MonsterYieldColumn",
        "ToggleMonsterYieldAt",
        MonsterActionFlags::YIELD,
    ),
    (
        "MonsterVulnerabilityColumn",
        "ToggleMonsterVulnerabilityAt",
        MonsterActionFlags::VULNERABILITY,
    ),
    (
        "MonsterAttackColumn",
        "ToggleMonsterAttackAt",
        MonsterActionFlags::ATTACK,
    ),
    (
        "MonsterRingColumn",
        "ToggleMonsterRingAt",
        MonsterActionFlags::RING,
    ),
    (
        "MonsterStreakColumn",
        "ToggleMonsterStreakAt",
        MonsterActionFlags::STREAK,
    ),
    (
        "MonsterWeakeningColumn",
        "ToggleMonsterWeakeningAt",
        MonsterActionFlags::WEAKENING_CURSE,
    ),
    (
        "MonsterFesteringColumn",
        "ToggleMonsterFesteringAt",
        MonsterActionFlags::FESTERING_CURSE,
    ),
    (
        "MonsterCorruptionColumn",
        "ToggleMonsterCorruptionAt",
        MonsterActionFlags::CORRUPTION,
    ),
    (
        "MonsterDestructiveColumn",
        "ToggleMonsterDestructiveAt",
        MonsterActionFlags::DESTRUCTIVE_CURSE,
    ),
    (
        "MonsterCorrosionColumn",
        "ToggleMonsterCorrosionAt",
        MonsterActionFlags::CORROSION,
    ),
];

/// A damage type as the grid names it (`DamageTypeDisplay`).
pub(crate) fn damage_type_display(value: MonsterDamageType) -> String {
    match value {
        MonsterDamageType::Electric => "Lightning".to_owned(),
        MonsterDamageType::VoidBasic | MonsterDamageType::Nether => "Void Basic".to_owned(),
        MonsterDamageType::DrainAuto => "Drain Auto".to_owned(),
        MonsterDamageType::PlayerAuto => "PAuto".to_owned(),
        other => format!("{other:?}"),
    }
}

/// `CycleDamage`: the next value of a cycle, the first for one outside it.
fn cycle_damage(current: MonsterDamageType, cycle: &[MonsterDamageType]) -> MonsterDamageType {
    let next = cycle
        .iter()
        .position(|value| *value == current)
        .map_or(0, |index| (index + 1) % cycle.len());
    cycle[next]
}

/// The Items page's item a rule's weapon (or off hand) is: its place in
/// `choices`, by the object, else by the name.
pub(super) fn equipment_choice(
    actions: &MonsterRuleActions,
    offhand: bool,
    choices: &[(u32, String)],
) -> Option<usize> {
    let (object_id, name) = if offhand {
        (actions.offhand_object_id, &actions.offhand_name)
    } else {
        (actions.weapon_object_id, &actions.weapon_name)
    };
    (object_id != 0)
        .then(|| choices.iter().position(|(id, _)| *id == object_id))
        .flatten()
        .or_else(|| {
            (!name.is_empty())
                .then(|| choices.iter().position(|(_, listed)| listed == name))
                .flatten()
        })
}

/// The mode a rule's weapon (or off hand) is in, as the grid's narrow cells
/// say it; `None` when the rule names an item.
fn equipment_mode(actions: &MonsterRuleActions, offhand: bool) -> Option<&'static str> {
    let (object_id, name) = if offhand {
        (actions.offhand_object_id, &actions.offhand_name)
    } else {
        (actions.weapon_object_id, &actions.weapon_name)
    };
    if object_id != 0 || !mosstank_dotnet::text::casing::is_white_space_only(name) {
        return None;
    }
    Some(if offhand {
        match actions.secondary_equip_raw {
            secondary_equip::AUTO_SHIELD => "<SHIELD>",
            secondary_equip::AUTO_WEAPON => "<WEAPON>",
            secondary_equip::NONE => "<NONE>",
            _ => "<AUTO>",
        }
    } else if actions.weapon_to_use_raw == weapon_to_use::NONE {
        "<WAND>"
    } else {
        "<AUTO>"
    })
}

/// Puts an item (0 and no name: automatic) in a rule's weapon or off hand.
pub(super) fn set_equipment(
    actions: &mut MonsterRuleActions,
    offhand: bool,
    (object_id, name): (u32, String),
) {
    if offhand {
        actions.set_offhand(object_id, name);
    } else {
        actions.set_weapon(object_id, name);
    }
}

/// The rule that lists `wanted` already: the same spec, trimmed and without
/// regard to case, or the DEFAULT row by either of its names.
pub(super) fn listed_rule(rules: &[MonsterRule], wanted: &str) -> Option<usize> {
    let wanted = wanted.trim();
    rules.iter().position(|rule| {
        mosstank_dotnet::text::ordinal::equals_ignore_case(rule.expression().trim(), wanted)
            || (rule.is_default() && mosstank_settings::monster::is_default_name(wanted))
    })
}

/// `EnsureDefaultMonsterRule`: row 0 is always DEFAULT.
pub(crate) fn ensure_default_monster_rule(cx: &mut TankCx<'_>) {
    if cx.core.settings.combat.rules.is_empty() {
        cx.core
            .settings
            .combat
            .rules
            .push(MonsterRule::fresh_default());
    }
}

/// `EscapeMonsterLiteral`: a name as a literal of the monster spec.
pub(crate) fn escape_monster_literal(value: &str) -> String {
    const OPERATORS: &str = "%/*+-#><=!&|()";
    let mut result = String::with_capacity(value.len() + 8);
    for character in value.chars() {
        if character.is_ascii_digit() || character == '\\' || OPERATORS.contains(character) {
            result.push('\\');
        }
        result.push(character);
    }
    result
}

pub(super) fn value(cx: &mut TankCx<'_>, name: &str) -> Option<UiValue> {
    if let Some((_, _, flag)) = FLAG_COLUMNS.iter().find(|(column, _, _)| *column == name) {
        return Some(UiValue::BoolList(
            cx.core
                .settings
                .combat
                .rules
                .iter()
                .map(|rule| rule.actions().flags.intersects(*flag))
                .collect(),
        ));
    }
    let count = cx.core.settings.combat.rules.len();
    match name {
        "MonsterNameColumn" => tl(cx
            .core
            .settings
            .combat
            .rules
            .iter()
            .map(|rule| rule.expression().to_owned())
            .collect()),
        "MonsterPriorityColumn" => tl(cx
            .core
            .settings
            .combat
            .rules
            .iter()
            .map(|rule| rule.actions().priority.to_string())
            .collect()),
        "MonsterDamageColumn" => tl(column(cx, |actions| {
            damage_type_display(actions.damage_type)
        })),
        "MonsterExtraVulnColumn" => tl(column(cx, |actions| {
            damage_type_display(actions.extra_vulnerability)
        })),
        "MonsterPetDamageColumn" => tl(column(cx, |actions| {
            damage_type_display(actions.pet_damage_type)
        })),
        "MonsterWeaponColumn" => {
            let rules: Vec<MonsterRuleActions> = actions(cx);
            tl(rules
                .iter()
                .map(|actions| cx.rule_weapon_display_name(actions))
                .collect())
        }
        "MonsterOffhandColumn" => {
            let rules: Vec<MonsterRuleActions> = actions(cx);
            tl(rules
                .iter()
                .map(|actions| cx.rule_equipment_display_name(actions, true))
                .collect())
        }
        "MonsterMoveUpIcons" => Some(UiValue::UintList(vec![MOVE_UP_ICON; count])),
        "MonsterMoveDownIcons" => Some(UiValue::UintList(vec![MOVE_DOWN_ICON; count])),
        "MonsterFillerColumn" => tl(Vec::new()),
        "SelectedMonsterListRow" => i(cx.core.panel.monster_list_selected_row),
        "MonsterExpressionDraft" => t(cx.core.panel.monster_expression_draft.clone()),
        "MonsterEditorNotice" => t(cx.core.panel.monster_editor_notice.clone()),
        "MonsterEquipmentText" => {
            let default = cx
                .core
                .settings
                .combat
                .rules
                .iter()
                .find(|rule| rule.is_default())
                .map_or_else(MonsterRuleActions::default, |rule| rule.actions().clone());
            let weapon = cx.rule_equipment_display_name(&default, false);
            let offhand = cx.rule_equipment_display_name(&default, true);
            t(format!("Weapon {weapon}   Offhand {offhand}"))
        }
        _ => None,
    }
}

fn actions(cx: &TankCx<'_>) -> Vec<MonsterRuleActions> {
    cx.core
        .settings
        .combat
        .rules
        .iter()
        .map(|rule| rule.actions().clone())
        .collect()
}

fn column(cx: &TankCx<'_>, cell: impl Fn(&MonsterRuleActions) -> String) -> Vec<String> {
    cx.core
        .settings
        .combat
        .rules
        .iter()
        .map(|rule| cell(rule.actions()))
        .collect()
}

pub(super) fn act(cx: &mut TankCx<'_>, name: &str, arg: &Arg) -> bool {
    if let Some((_, _, flag)) = FLAG_COLUMNS.iter().find(|(_, handler, _)| *handler == name) {
        let flag = *flag;
        cx.update_monster_actions_at(arg.int(), |mut actions| {
            actions.flags = MonsterActionFlags(actions.flags.0 ^ flag.0);
            actions
        });
        return true;
    }
    match name {
        "SelectMonsterListRow" => cx.core.panel.monster_list_selected_row = arg.int(),
        "SetMonsterExpressionDraft" => {
            arg.text()
                .clone_into(&mut cx.core.panel.monster_expression_draft);
        }
        // A rule added under a blank caption would match nothing all
        // session: with no expression typed, the selected creature's name
        // is used, and with nothing selected either, nothing is added.
        "AddMonsterRule" => {
            let draft = cx.core.panel.monster_expression_draft.clone();
            if mosstank_dotnet::text::casing::is_white_space_only(&draft) {
                cx.add_selected_monster();
                return true;
            }
            cx.add_monster_rule(&draft);
            cx.core.panel.monster_expression_draft.clear();
        }
        "AddSelectedMonster" => cx.add_selected_monster(),
        "OpenMonsterRules" => {
            cx.client.show_window(super::monster_rules::WINDOW, true);
        }
        "DeleteMonsterRuleAt" => cx.delete_monster_rule_at(arg.int()),
        "CycleMonsterPriorityAt" => cx.update_monster_actions_at(arg.int(), |mut actions| {
            let mut next = actions.bounded_priority() + 1;
            if next == 5 {
                next = -1;
            }
            actions.priority = next;
            actions
        }),
        "CycleMonsterDamageAt" => cx.update_monster_actions_at(arg.int(), |mut actions| {
            actions.damage_type = cycle_damage(actions.damage_type, &MONSTER_DAMAGE_CYCLE);
            actions
        }),
        "CycleMonsterExtraVulnerabilityAt" => {
            cx.update_monster_actions_at(arg.int(), |mut actions| {
                actions.extra_vulnerability = cycle_damage(
                    actions.extra_vulnerability,
                    &MONSTER_EXTRA_VULNERABILITY_CYCLE,
                );
                actions
            });
        }
        "CycleMonsterPetDamageAt" => cx.update_monster_actions_at(arg.int(), |mut actions| {
            actions.pet_damage_type =
                cycle_damage(actions.pet_damage_type, &MONSTER_PET_DAMAGE_CYCLE);
            actions
        }),
        "CycleMonsterWeaponAt" => cx.cycle_monster_equipment_at(arg.int(), false),
        "CycleMonsterOffhandAt" => cx.cycle_monster_equipment_at(arg.int(), true),
        "MoveMonsterRuleUpAt" => cx.move_monster_rule_at(arg.int(), -1),
        "MoveMonsterRuleDownAt" => cx.move_monster_rule_at(arg.int(), 1),
        "MonsterFillerClick" => {}
        _ => return false,
    }
    true
}

impl TankCx<'_> {
    /// `RuleWeaponDisplayName`: a pick the Items list no longer carries
    /// reads INVALID, as the Items page says of its own missing rows.
    fn rule_weapon_display_name(&mut self, actions: &MonsterRuleActions) -> String {
        let (object_id, durable_name) = (actions.weapon_object_id, &actions.weapon_name);
        if equipment_mode(actions, false).is_some()
            || is_profiled(&self.core.settings.combat, object_id, durable_name)
        {
            return self.rule_equipment_display_name(actions, false);
        }
        if object_id != 0 {
            format!("<INVALID 0x{object_id:08X}>")
        } else {
            format!("<INVALID {durable_name}>")
        }
    }

    /// A rule's weapon or off hand: its mode, else its item's name.
    fn rule_equipment_display_name(
        &mut self,
        actions: &MonsterRuleActions,
        offhand: bool,
    ) -> String {
        if let Some(mode) = equipment_mode(actions, offhand) {
            return mode.to_owned();
        }
        if offhand {
            self.item_display_name(actions.offhand_object_id, &actions.offhand_name)
        } else {
            self.item_display_name(actions.weapon_object_id, &actions.weapon_name)
        }
    }

    /// `ItemDisplayName`, except that an object the character holds reads
    /// as the Items page names it, with its material in front, so two items
    /// the game names alike can be told apart; the rule keeps the name it
    /// stored.
    pub(crate) fn item_display_name(&mut self, object_id: u32, durable_name: &str) -> String {
        let items = &self.core.panel.items;
        if object_id != 0
            && let Some(shown) = items
                .object_ids
                .iter()
                .position(|listed| *listed == Some(object_id))
                .and_then(|at| items.held_names.get(at).cloned().flatten())
        {
            return shown;
        }
        if !mosstank_dotnet::text::casing::is_white_space_only(durable_name) {
            return durable_name.to_owned();
        }
        if object_id == 0 {
            return "<AUTO>".to_owned();
        }
        self.client
            .rules()
            .owned_items_shared()
            .iter()
            .find(|item| item.object_id == object_id)
            .cloned()
            .map_or_else(|| format!("0x{object_id:08X}"), |item| item.name)
    }

    /// `AddMonsterRuleCore`: a spec already listed is not added again, as
    /// only its first row could ever match. Specs compare as the monster
    /// spec compares names, trimmed and without regard to case.
    fn add_monster_rule(&mut self, expression: &str) {
        self.core.panel.monster_editor_notice = match self.append_monster_rule(expression) {
            Ok(()) => format!("Added {expression}."),
            Err(refusal) => refusal,
        };
    }

    /// Puts a fresh rule with this spec at the end of the list and saves it.
    ///
    /// # Errors
    /// It is listed already, or the spec does not read: why, in words.
    pub(super) fn append_monster_rule(&mut self, expression: &str) -> Result<(), String> {
        let rules = &mut self.core.settings.combat.rules;
        if let Some(at) = listed_rule(rules, expression) {
            return Err(format!("{} is already listed.", rules[at].expression()));
        }
        rules.push(MonsterRule::fresh(expression)?);
        self.core.request_profile_save();
        Ok(())
    }

    /// `AddSelectedMonsterCore`.
    fn add_selected_monster(&mut self) {
        let Some(name) = self.resolve_selected_monster_name() else {
            "Select a monster in the world first."
                .clone_into(&mut self.core.panel.monster_editor_notice);
            return;
        };
        self.add_monster_rule(&escape_monster_literal(&name));
    }

    /// `TryResolveSelectedMonsterName`: a hostile creature's name, else a
    /// monster's from the object table.
    pub(super) fn resolve_selected_monster_name(&mut self) -> Option<String> {
        let selected = self.client.rules().selected_object().unwrap_or(0);
        if selected == 0 {
            return None;
        }
        if let Some(candidate) = self
            .client
            .rules()
            .hostile_targets(f32::MAX)
            .into_iter()
            .find(|candidate| candidate.object_id == selected)
        {
            return (!mosstank_dotnet::text::casing::is_white_space_only(&candidate.name))
                .then_some(candidate.name);
        }
        self.client
            .rules()
            .object(selected)
            .filter(|world| {
                world.object_class == ObjectClass::Monster
                    && !mosstank_dotnet::text::casing::is_white_space_only(&world.name)
            })
            .map(|world| world.name)
    }

    /// `DeleteMonsterRuleAtCore`: DEFAULT stays.
    fn delete_monster_rule_at(&mut self, row: i32) {
        let rules = &mut self.core.settings.combat.rules;
        let Some(at) = super::row(row, rules.len()) else {
            return;
        };
        self.core.panel.monster_editor_notice = match self.remove_monster_rule(at) {
            Some(removed) => format!("Removed {}.", removed.expression()),
            None => "DEFAULT cannot be removed.".to_owned(),
        };
    }

    /// Takes the rule at `at` off the list and saves it; DEFAULT stays.
    pub(super) fn remove_monster_rule(&mut self, at: usize) -> Option<MonsterRule> {
        let rules = &mut self.core.settings.combat.rules;
        if rules.get(at)?.is_default() {
            return None;
        }
        let removed = rules.remove(at);
        ensure_default_monster_rule(self);
        let left = self.core.settings.combat.rules.len();
        self.core.panel.monster_rules.rule_removed(at, left);
        self.core.request_profile_save();
        Some(removed)
    }

    /// `CycleMonsterEquipmentAt`: the next of the Items page's items, then
    /// automatic. A pick is that very object; a cell with no object is
    /// placed by its name.
    fn cycle_monster_equipment_at(&mut self, row: i32, offhand: bool) {
        let choices = self.monster_equipment_choices();
        self.update_monster_actions_at(row, move |mut actions| {
            let next = match equipment_choice(&actions, offhand, &choices) {
                None => choices.first(),
                Some(index) => choices.get(index + 1),
            };
            set_equipment(&mut actions, offhand, next.cloned().unwrap_or_default());
            actions
        });
    }

    /// `MonsterEquipmentChoices`: what a Weapon or Offhand cell cycles
    /// through, the items the Items page lists, by name, but for the
    /// summoning essences it carries, which no hand holds. A profile read
    /// from VTank lists its items by object id alone, so the choices come
    /// from those ids, each the very object the page names, never another
    /// that shares its name. Only a profile that lists its items by name is
    /// cycled by name.
    pub(super) fn monster_equipment_choices(&mut self) -> Vec<(u32, String)> {
        let owned = self.client.rules().owned_items_shared();
        let combat = &self.core.settings.combat;
        if !combat.combat_item_object_ids.is_empty() {
            let character_id = self.client.rules().character().id;
            let mut listed: Vec<u32> = Vec::new();
            let mut choices: Vec<(u32, String)> = Vec::new();
            for &object_id in &combat.combat_item_order_ids {
                if object_id == 0
                    || object_id == u32::MAX
                    || (character_id != 0 && object_id == character_id)
                    || listed.contains(&object_id)
                {
                    continue;
                }
                listed.push(object_id);
                let held = owned.iter().find(|item| item.object_id == object_id);
                if held.is_some_and(is_pet_device) {
                    continue;
                }
                let name = held
                    .map(|item| item.name.clone())
                    .or_else(|| combat.combat_item_names_by_id.get(&object_id).cloned());
                if let Some(name) = name
                    && !mosstank_dotnet::text::casing::is_white_space_only(&name)
                {
                    choices.push((object_id, name));
                }
            }
            // Alphabetical, as the cycle has always run; the sort is
            // stable, so same-named items keep the page's order.
            choices.sort_by(|(_, a), (_, b)| mosstank_dotnet::text::ordinal::compare(a, b));
            return choices;
        }
        let mut names: Vec<String> = combat.combat_item_names.iter().cloned().collect();
        names.sort_by(|a, b| mosstank_dotnet::text::ordinal::compare(a, b));
        names
            .into_iter()
            .filter_map(|name| {
                let held = owned.iter().find(|item| item.name == name);
                if held.is_some_and(is_pet_device) {
                    return None;
                }
                Some((held.map_or(0, |item| item.object_id), name))
            })
            .collect()
    }

    /// `MoveMonsterRuleAtCore`: DEFAULT never moves and is never moved past.
    fn move_monster_rule_at(&mut self, row: i32, direction: i32) {
        let rules = &mut self.core.settings.combat.rules;
        let Some(at) = super::row(row, rules.len()) else {
            return;
        };
        if rules[at].is_default() {
            return;
        }
        let Some(destination) = super::row(row + direction, rules.len()) else {
            return;
        };
        if rules[destination].is_default() {
            return;
        }
        self.core.panel.monster_editor_notice = format!("Moved {}.", rules[at].expression());
        self.swap_monster_rules(at, destination);
    }

    /// Has two rules change places and saves the list.
    pub(super) fn swap_monster_rules(&mut self, a: usize, b: usize) {
        self.core.settings.combat.rules.swap(a, b);
        self.core.panel.monster_rules.rules_swapped(a, b);
        self.core.request_profile_save();
    }

    /// `UpdateMonsterActionsAt`: the row's spec kept, its actions replaced.
    pub(super) fn update_monster_actions_at(
        &mut self,
        row: i32,
        update: impl FnOnce(MonsterRuleActions) -> MonsterRuleActions,
    ) {
        let rules = &mut self.core.settings.combat.rules;
        let Some(at) = super::row(row, rules.len()) else {
            return;
        };
        let actions = update(rules[at].actions().clone());
        rules[at] = rules[at].with_actions(actions);
        self.core.request_profile_save();
    }
}
