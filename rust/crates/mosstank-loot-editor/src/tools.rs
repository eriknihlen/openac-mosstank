//! The bulk edits of the Tools menu, the same kinds of edit as VTClassic's
//! editor's: sort the rules (in that editor's order), give rules a
//! free-pack-slot requirement, add or update a salvage rule per material of
//! a group (MossTank's own groups, not that editor's), and move salvage
//! workmanship requirements up or down.

use std::sync::OnceLock;

use mosstank_data::material::Material;
use mosstank_data::tinker;
use mosstank_formats::utl::{LootAction, LootRule, VtankLootRequirement};

use crate::document;
use crate::keys;
use crate::schema;

const MATERIAL_KEY: &str = "131";
const SALVAGE_WORKMANSHIP_KEY: &str = "167772169";
const FREE_PACK_SLOTS: i32 = 1001;

/// The materials grouped for "Add/update salvage rules": one group per
/// tinkering skill, the ordinary tinkers and the imbues of each apart, the
/// materials no tinkering skill uses (Ivory, Leather and the like, still
/// salvage), and every imbue together, so every material is in a group.
/// Built from the plugin's own data (`mosstank_data`); a group comes out
/// sorted by material name.
#[must_use]
pub fn material_groups() -> &'static [(String, Vec<i32>)] {
    static GROUPS: OnceLock<Vec<(String, Vec<i32>)>> = OnceLock::new();
    GROUPS.get_or_init(|| {
        let salvage: Vec<(i32, &str)> = Material::ALL
            .iter()
            .filter_map(|material| Some((material.id(), material.name()?)))
            .collect();
        let group = |name: &str, keep: &dyn Fn(i32) -> bool| {
            let mut members: Vec<(i32, &str)> = salvage
                .iter()
                .copied()
                .filter(|&(id, _)| keep(id))
                .collect();
            members.sort_by_key(|&(_, name)| name);
            (
                name.to_owned(),
                members.into_iter().map(|(id, _)| id).collect::<Vec<i32>>(),
            )
        };
        let imbue = |id: i32| tinker::salvage_kind(id) == tinker::IMBUE_SALVAGE;
        let mut groups = Vec::new();
        for (name, skill) in [
            ("Armor Tinkering", tinker::ARMOR_TINKERING_SKILL),
            ("Weapon Tinkering", tinker::WEAPON_TINKERING_SKILL),
            ("Item Tinkering", tinker::ITEM_TINKERING_SKILL),
            ("Magic Item Tinkering", tinker::MAGIC_ITEM_TINKERING_SKILL),
        ] {
            groups.push(group(name, &|id| {
                tinker::skill_id(id) == skill && !imbue(id)
            }));
            let imbues = group(&format!("{name} imbues"), &|id| {
                tinker::skill_id(id) == skill && imbue(id)
            });
            if !imbues.1.is_empty() {
                groups.push(imbues);
            }
        }
        groups.push(group("No tinkering skill", &|id| tinker::skill_id(id) == 0));
        groups.push(group("Every imbue", &imbue));
        groups
    })
}

fn requirement(kind: i32, lines: &[String]) -> VtankLootRequirement {
    VtankLootRequirement {
        kind,
        payload: schema::payload(lines),
    }
}

/// Any of the rule's requirements waits on an appraisal.
#[must_use]
pub fn any_needs_id(rule: &LootRule) -> bool {
    rule.vtank_requirements.iter().any(schema::needs_id)
}

/// Every one of the rule's requirements waits on an appraisal: nothing
/// decides the rule before the ID (VTClassic's editor marks these too).
#[must_use]
pub fn all_need_id(rule: &LootRule) -> bool {
    !rule.vtank_requirements.is_empty() && rule.vtank_requirements.iter().all(schema::needs_id)
}

/// VTClassic's "Auto-Sort Rules": by action (keep-up-to sorting as keep),
/// then the rules decided without an appraisal ahead of those needing one,
/// then by name. Whether the order changed.
pub fn auto_sort(rules: &mut [LootRule]) -> bool {
    let rank = |rule: &LootRule| match rule.action {
        LootAction::KeepUpTo => LootAction::Keep as i32,
        action => action as i32,
    };
    let unsorted = rules.to_vec();
    rules.sort_by(|a, b| {
        rank(a)
            .cmp(&rank(b))
            .then(any_needs_id(a).cmp(&any_needs_id(b)))
            .then_with(|| culture_compare(&a.name, &b.name))
    });
    unsorted.as_slice() != &*rules
}

/// Where symbols sort among themselves in the auto-sort's name order: all
/// of them ahead of the digits, the digits ahead of the letters.
const SYMBOL_ORDER: &str = "_,;:!?.\"()[]{}@*/\\&#%`^+<=>|~$";

/// A character's place at the first level of the comparison: its class
/// (white space, symbol, digit, letter, anything else), then its place in
/// the class. `None` for the characters word sort leaves out (hyphens and
/// apostrophes), which count only to break a tie.
fn primary(ch: char) -> Option<(u8, u32)> {
    if ch == '-' || ch == '\'' || ch == '\u{AD}' {
        return None;
    }
    if ch.is_whitespace() {
        return Some((0, 0));
    }
    if let Some(index) = SYMBOL_ORDER.find(ch) {
        return Some((1, u32::try_from(index).unwrap_or(0)));
    }
    if ch.is_ascii_digit() {
        return Some((2, u32::from(ch)));
    }
    if ch.is_alphabetic() {
        let base = ch.to_lowercase().next().unwrap_or(ch);
        return Some((3, u32::from(base)));
    }
    Some((4, u32::from(ch)))
}

/// Two names in the order VTClassic's editor sorts them (a culture-aware
/// word sort, as Windows sorts words): letters by letter regardless of
/// case, symbols before digits before letters, hyphens and apostrophes
/// skipped; then, for names equal so far, lowercase ahead of uppercase,
/// then the skipped characters, then the text itself.
#[must_use]
pub fn culture_compare(a: &str, b: &str) -> std::cmp::Ordering {
    let weights = |text: &str| text.chars().filter_map(primary).collect::<Vec<_>>();
    let case = |text: &str| {
        text.chars()
            .filter(|ch| primary(*ch).is_some())
            .map(char::is_uppercase)
            .collect::<Vec<_>>()
    };
    weights(a)
        .cmp(&weights(b))
        .then_with(|| case(a).cmp(&case(b)))
        .then_with(|| a.chars().count().cmp(&b.chars().count()))
        .then_with(|| a.cmp(b))
}

/// VTClassic's "Add Packslot Requirements": every rule with `action`
/// without a free-main-pack-slots requirement gets one for `slots`; with
/// `update`, the ones that have one are set to `slots` too. A MossTank
/// expression rule is left alone: a requirement would decide it in place of
/// its expression. (changed, expression rules skipped).
pub fn add_pack_slot_requirements(
    rules: &mut [LootRule],
    action: LootAction,
    slots: i32,
    update: bool,
) -> (usize, usize) {
    let value = vec![slots.to_string()];
    let (mut changed, mut skipped) = (0, 0);
    for rule in rules.iter_mut().filter(|rule| rule.action == action) {
        if document::uses_expression(rule) {
            skipped += 1;
            continue;
        }
        match rule
            .vtank_requirements
            .iter_mut()
            .find(|requirement| requirement.kind == FREE_PACK_SLOTS)
        {
            Some(existing) => {
                let new = requirement(FREE_PACK_SLOTS, &value);
                if update && *existing != new {
                    *existing = new;
                    changed += 1;
                }
            }
            None => {
                insert_before_disabled(rule, requirement(FREE_PACK_SLOTS, &value));
                changed += 1;
            }
        }
    }
    (changed, skipped)
}

fn insert_before_disabled(rule: &mut LootRule, new: VtankLootRequirement) {
    let at = rule
        .vtank_requirements
        .iter()
        .position(|requirement| requirement.kind == 9999)
        .unwrap_or(rule.vtank_requirements.len());
    rule.vtank_requirements.insert(at, new);
    rule.has_imported_requirements = true;
}

/// The name VTClassic gives the salvage rule for a material.
fn salvage_rule_name(material: i32) -> String {
    let name = keys::name_in(keys::materials(), i64::from(material)).unwrap_or("?");
    format!("S: {name}")
}

/// The requirements of a salvage rule: this material, at least this
/// salvage workmanship.
fn salvage_requirements(material: i32, workmanship: i32) -> Vec<VtankLootRequirement> {
    let material_lines = vec![material.to_string(), MATERIAL_KEY.to_owned()];
    vec![
        requirement(2, &material_lines),
        requirement(3, &material_lines),
        requirement(
            5,
            &[workmanship.to_string(), SALVAGE_WORKMANSHIP_KEY.to_owned()],
        ),
    ]
}

/// VTClassic's "Add/Update Salvage Rules": a salvage rule ("S: Iron") per
/// material, matching that material at `workmanship` or better. A material
/// that already has its rule keeps it, or with `update` has it set to these
/// requirements, unless it is a MossTank expression rule, which the
/// requirements would replace. (added, updated, expression rules skipped).
pub fn add_salvage_rules(
    rules: &mut Vec<LootRule>,
    materials: &[i32],
    workmanship: i32,
    update: bool,
) -> (usize, usize, usize) {
    let (mut added, mut updated, mut skipped) = (0, 0, 0);
    for &material in materials {
        let name = salvage_rule_name(material);
        let wanted = salvage_requirements(material, workmanship);
        match rules
            .iter_mut()
            .find(|rule| rule.action == LootAction::Salvage && rule.name == name)
        {
            Some(rule) if update && document::uses_expression(rule) => skipped += 1,
            Some(rule) => {
                if update && rule.vtank_requirements != wanted {
                    rule.vtank_requirements = wanted;
                    rule.has_imported_requirements = true;
                    updated += 1;
                }
            }
            None => {
                let mut rule = document::new_rule(&name);
                rule.action = LootAction::Salvage;
                rule.vtank_requirements = wanted;
                rules.push(rule);
                added += 1;
            }
        }
    }
    (added, updated, skipped)
}

/// The amount typed in the "Update workmanship requirements" dialog, read
/// with a comma or a point; `None` unless it is a number from -9 to 9, as
/// far as a workmanship (1 to 10) can move. "NaN" and infinities parse as
/// numbers but are not amounts.
#[must_use]
pub fn workmanship_shift(text: &str) -> Option<f64> {
    text.trim()
        .replace(',', ".")
        .parse::<f64>()
        .ok()
        .filter(|by| by.is_finite() && by.abs() <= 9.0)
}

/// VTClassic's "Update Workmanship Requirements", kept to the salvage
/// workmanship key: in every rule with `action`, a "workmanship ≥" moves up
/// by `by` and a "workmanship ≤" down, both kept within 1 to 10, the
/// workmanships salvage has. For keep
/// rules the direction is reversed, as VTClassic's is, so one number makes
/// salvage pickier and keeping more generous together. An amount that is
/// not a finite number changes nothing. How many requirements changed.
pub fn shift_workmanship(rules: &mut [LootRule], action: LootAction, by: f64) -> usize {
    let by = if action == LootAction::Keep { -by } else { by };
    if by == 0.0 || !by.is_finite() {
        return 0;
    }
    let mut changed = 0;
    for rule in rules.iter_mut().filter(|rule| rule.action == action) {
        for requirement in &mut rule.vtank_requirements {
            if !matches!(requirement.kind, 4 | 5) {
                continue;
            }
            let mut lines = schema::lines(requirement);
            if lines[1].trim() != SALVAGE_WORKMANSHIP_KEY {
                continue;
            }
            let Ok(value) = lines[0].trim().replace(',', ".").parse::<f64>() else {
                continue;
            };
            let shifted = if requirement.kind == 5 {
                value + by
            } else {
                value - by
            }
            .clamp(1.0, 10.0);
            let text = shifted.to_string();
            if text != lines[0] {
                lines[0] = text;
                requirement.payload = schema::payload(&lines);
                changed += 1;
            }
        }
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(name: &str, action: LootAction, requirements: &[(i32, &str)]) -> LootRule {
        let mut rule = document::new_rule(name);
        rule.action = action;
        rule.vtank_requirements = requirements
            .iter()
            .map(|&(kind, payload)| VtankLootRequirement {
                kind,
                payload: payload.to_owned(),
            })
            .collect();
        rule
    }

    #[test]
    fn auto_sort_orders_by_action_then_id_then_name() {
        let mut rules = vec![
            rule("b sell", LootAction::Sell, &[]),
            rule("z keep id", LootAction::Keep, &[(3, "300\r\n28\r\n")]),
            rule("y keep up to", LootAction::KeepUpTo, &[]),
            rule("a salvage", LootAction::Salvage, &[]),
            rule("x keep", LootAction::Keep, &[]),
            rule("none", LootAction::NoLoot, &[]),
        ];
        assert!(auto_sort(&mut rules));
        let names: Vec<&str> = rules.iter().map(|rule| rule.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "none",
                "x keep",
                "y keep up to",
                "z keep id",
                "a salvage",
                "b sell"
            ]
        );
        assert!(!auto_sort(&mut rules));
    }

    #[test]
    fn names_compare_in_word_sort_order() {
        use std::cmp::Ordering::{Equal, Greater, Less};
        assert_eq!(culture_compare("_trash", "1 thing"), Less);
        assert_eq!(culture_compare("1 thing", "axe"), Less);
        assert_eq!(culture_compare("[x] b", "a"), Less);
        assert_eq!(culture_compare("Axe", "axe"), Greater);
        assert_eq!(culture_compare("axe", "Bow"), Less);
        assert_eq!(culture_compare("co-op", "coop"), Greater);
        assert_eq!(culture_compare("coop", "co-op"), Less);
        assert_eq!(culture_compare("co-op b", "coop a"), Greater);
        assert_eq!(culture_compare("(H) Axe", "(H) Axe"), Equal);
        assert_eq!(culture_compare("(H) Axe", "(L) Axe"), Less);
        assert_eq!(culture_compare("S: Iron", "S: Gold"), Greater);
        assert_eq!(culture_compare("Rule 10", "Rule 9"), Less);
    }

    #[test]
    fn pack_slot_requirements_are_added_and_updated() {
        let mut rules = vec![
            rule("keep", LootAction::Keep, &[(9999, "true\r\n")]),
            rule("has", LootAction::Keep, &[(1001, "2\r\n")]),
            rule("sell", LootAction::Sell, &[]),
        ];
        assert_eq!(
            add_pack_slot_requirements(&mut rules, LootAction::Keep, 5, false),
            (1, 0)
        );
        assert_eq!(rules[0].vtank_requirements[0].payload, "5\r\n");
        assert_eq!(rules[0].vtank_requirements[1].kind, 9999);
        assert_eq!(rules[1].vtank_requirements[0].payload, "2\r\n");
        assert!(rules[2].vtank_requirements.is_empty());
        assert_eq!(
            add_pack_slot_requirements(&mut rules, LootAction::Keep, 5, true),
            (1, 0)
        );
        assert_eq!(rules[1].vtank_requirements[0].payload, "5\r\n");
    }

    /// A MossTank rule decided by its expression (`Name ~ Pea`).
    fn expression_rule(name: &str, action: LootAction) -> LootRule {
        let mut rule = LootRule::named(name, "Name ~ Pea");
        rule.action = action;
        assert!(document::uses_expression(&rule));
        rule
    }

    #[test]
    fn pack_slot_requirements_leave_expression_rules_alone() {
        let mut rules = vec![expression_rule("peas", LootAction::Keep)];
        assert_eq!(
            add_pack_slot_requirements(&mut rules, LootAction::Keep, 5, true),
            (0, 1)
        );
        assert!(rules[0].vtank_requirements.is_empty());
        assert!(document::uses_expression(&rules[0]));
        assert_eq!(rules[0].expression(), "Name ~ Pea");
    }

    #[test]
    fn salvage_rule_updates_leave_expression_rules_alone() {
        let mut rules = vec![expression_rule("S: Iron", LootAction::Salvage)];
        assert_eq!(add_salvage_rules(&mut rules, &[61], 7, true), (0, 0, 1));
        assert_eq!(rules.len(), 1);
        assert!(document::uses_expression(&rules[0]));
        assert_eq!(add_salvage_rules(&mut rules, &[61], 7, false), (0, 0, 0));
        assert!(document::uses_expression(&rules[0]));
    }

    #[test]
    fn salvage_rules_are_named_per_material_like_vtclassics() {
        let mut rules = Vec::new();
        assert_eq!(
            add_salvage_rules(&mut rules, &[61, 57], 7, false),
            (2, 0, 0)
        );
        assert_eq!(rules[0].name, "S: Iron");
        assert_eq!(rules[0].action, LootAction::Salvage);
        let payloads: Vec<(i32, &str)> = rules[0]
            .vtank_requirements
            .iter()
            .map(|r| (r.kind, r.payload.as_str()))
            .collect();
        assert_eq!(
            payloads,
            [
                (2, "61\r\n131\r\n"),
                (3, "61\r\n131\r\n"),
                (5, "7\r\n167772169\r\n")
            ]
        );
        assert_eq!(add_salvage_rules(&mut rules, &[61], 7, true), (0, 0, 0));
        assert_eq!(add_salvage_rules(&mut rules, &[61], 9, false), (0, 0, 0));
        assert_eq!(add_salvage_rules(&mut rules, &[61], 9, true), (0, 1, 0));
        assert_eq!(rules[0].vtank_requirements[2].payload, "9\r\n167772169\r\n");
        for (name, materials) in material_groups() {
            assert!(!materials.is_empty(), "{name}");
            for &material in materials {
                assert!(
                    keys::name_in(keys::materials(), i64::from(material)).is_some(),
                    "{name}: {material}"
                );
            }
        }
    }

    #[test]
    fn workmanship_moves_within_one_and_ten_and_the_other_way_for_keep() {
        let mut rules = vec![
            rule(
                "salvage",
                LootAction::Salvage,
                &[
                    (5, "9\r\n167772169\r\n"),
                    (4, "2\r\n167772169\r\n"),
                    (5, "0.5\r\n144\r\n"),
                ],
            ),
            rule("keep", LootAction::Keep, &[(5, "6\r\n167772169\r\n")]),
        ];
        assert_eq!(shift_workmanship(&mut rules, LootAction::Salvage, 2.0), 2);
        assert_eq!(
            rules[0].vtank_requirements[0].payload,
            "10\r\n167772169\r\n"
        );
        assert_eq!(rules[0].vtank_requirements[1].payload, "1\r\n167772169\r\n");
        assert_eq!(rules[0].vtank_requirements[2].payload, "0.5\r\n144\r\n");
        assert_eq!(shift_workmanship(&mut rules, LootAction::Keep, 1.0), 1);
        assert_eq!(rules[1].vtank_requirements[0].payload, "5\r\n167772169\r\n");
    }

    #[test]
    fn only_a_shift_of_at_most_nine_either_way_is_taken() {
        assert_eq!(workmanship_shift(" 2 "), Some(2.0));
        assert_eq!(workmanship_shift("-1,5"), Some(-1.5));
        assert_eq!(workmanship_shift("9"), Some(9.0));
        assert_eq!(workmanship_shift("-9"), Some(-9.0));
        assert_eq!(workmanship_shift("0"), Some(0.0));
        for text in [
            "NaN", "nan", "inf", "-inf", "infinity", "1e300", "9.5", "-10", "", "x",
        ] {
            assert_eq!(workmanship_shift(text), None, "{text}");
        }
    }

    #[test]
    fn a_shift_that_is_not_a_finite_number_changes_nothing() {
        let mut rules = vec![rule(
            "salvage",
            LootAction::Salvage,
            &[(5, "7\r\n167772169\r\n"), (4, "8\r\n167772169\r\n")],
        )];
        for by in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            assert_eq!(shift_workmanship(&mut rules, LootAction::Salvage, by), 0);
            assert_eq!(rules[0].vtank_requirements[0].payload, "7\r\n167772169\r\n");
            assert_eq!(rules[0].vtank_requirements[1].payload, "8\r\n167772169\r\n");
        }
    }

    #[test]
    fn every_salvage_material_has_a_group() {
        for material in mosstank_data::material::named() {
            assert!(
                material_groups()
                    .iter()
                    .any(|(_, members)| members.contains(&material.id())),
                "{material:?}"
            );
        }
    }

    #[test]
    fn workmanship_stays_within_one_and_ten_either_way() {
        let mut rules = vec![
            rule(
                "salvage",
                LootAction::Salvage,
                &[(5, "2\r\n167772169\r\n"), (4, "9\r\n167772169\r\n")],
            ),
            rule("keep", LootAction::Keep, &[(5, "9\r\n167772169\r\n")]),
        ];
        // A negative amount moves "≥" down and "≤" up: not past 1 or 10.
        assert_eq!(shift_workmanship(&mut rules, LootAction::Salvage, -5.0), 2);
        assert_eq!(rules[0].vtank_requirements[0].payload, "1\r\n167772169\r\n");
        assert_eq!(
            rules[0].vtank_requirements[1].payload,
            "10\r\n167772169\r\n"
        );
        // Keep goes the other way: a negative amount moves its "≥" up.
        assert_eq!(shift_workmanship(&mut rules, LootAction::Keep, -5.0), 1);
        assert_eq!(
            rules[1].vtank_requirements[0].payload,
            "10\r\n167772169\r\n"
        );
        // Nothing to move: an out-of-range value is not touched either.
        assert_eq!(shift_workmanship(&mut rules, LootAction::Salvage, 0.0), 0);
    }
}
