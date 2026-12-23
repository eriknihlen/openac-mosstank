//! The windows' markup, read as the C# tests read it: the same files the
//! plugin registers, checked for the layout and binding rules the C#
//! markup contract holds them to.

use mosstank::panel::{WINDOWS, schema};
use roxmltree::{Document, Node};

use ac_plugin_abi::ui::TypedBindingKind;

fn markup(file: &str) -> &'static str {
    let id = match file {
        "mosstank.xml" => "main",
        "mosstank-remote.xml" => "remote",
        "mosstank-action-history.xml" => "action-history",
        "mosstank-advanced.xml" => "advanced-options",
        "mosstank-loot-editor.xml" => "loot-editor",
        "mosstank-buffpicker.xml" => "buff-picker",
        "mosstank-metaeditor.xml" => "meta-editor",
        "mosstank-ub-color.xml" => "ub-color",
        "mosstank-ub-list.xml" => "ub-list",
        "mosstank-ub-map.xml" => "ub-map",
        "mosstank-ub-clients.xml" => "ub-clients",
        "mosstank-ub-dungeon.xml" => "ub-dungeon",
        "mosstank-comps-hud.xml" => "comps-hud",
        "mosstank-inventory.xml" => "inventory",
        "mosstank-inventory-filters.xml" => "inventory-filters",
        "mosstank-monster-rules.xml" => "monster-rules",
        other => panic!("no window reads {other}"),
    };
    WINDOWS
        .iter()
        .find(|window| window.id == id)
        .unwrap()
        .markup
}

/// Every markup file, by its file name.
const FILES: [&str; 16] = [
    "mosstank-action-history.xml",
    "mosstank-advanced.xml",
    "mosstank-buffpicker.xml",
    "mosstank-comps-hud.xml",
    "mosstank-inventory.xml",
    "mosstank-inventory-filters.xml",
    "mosstank-loot-editor.xml",
    "mosstank-metaeditor.xml",
    "mosstank-monster-rules.xml",
    "mosstank-remote.xml",
    "mosstank-ub-clients.xml",
    "mosstank-ub-color.xml",
    "mosstank-ub-dungeon.xml",
    "mosstank-ub-list.xml",
    "mosstank-ub-map.xml",
    "mosstank.xml",
];

fn document(file: &str) -> Document<'static> {
    Document::parse(markup(file)).unwrap()
}

const INTERACTIVE_ELEMENT_NAMES: [&str; 8] = [
    "tab", "button", "toggle", "slider", "field", "menu", "list", "column",
];

fn name<'a>(node: Node<'a, '_>) -> &'a str {
    node.tag_name().name()
}

fn attr<'a>(node: Node<'a, '_>, attribute: &str) -> Option<&'a str> {
    node.attribute(attribute)
}

fn number(node: Node<'_, '_>, attribute: &str) -> f32 {
    attr(node, attribute)
        .and_then(|text| text.trim().parse::<f32>().ok())
        .unwrap_or(0.0)
}

fn elements<'a, 'i>(node: Node<'a, 'i>) -> impl Iterator<Item = Node<'a, 'i>> {
    node.children().filter(Node::is_element)
}

fn named<'a, 'i>(node: Node<'a, 'i>, tag: &'static str) -> impl Iterator<Item = Node<'a, 'i>> {
    elements(node).filter(move |child| name(*child) == tag)
}

fn descendants_named<'a, 'i>(
    node: Node<'a, 'i>,
    tag: &'static str,
) -> impl Iterator<Item = Node<'a, 'i>> {
    node.descendants()
        .filter(move |child| child.is_element() && name(*child) == tag)
}

fn page<'a, 'i>(root: Node<'a, 'i>, visible: &str) -> Node<'a, 'i> {
    let binding = format!("{{{visible}}}");
    let pages: Vec<_> = named(root, "group")
        .filter(|group| attr(*group, "visible") == Some(binding.as_str()))
        .collect();
    assert_eq!(pages.len(), 1, "{visible}");
    pages[0]
}

fn text<'a>(node: Node<'a, '_>) -> &'a str {
    attr(node, "text").unwrap_or("")
}

/// The kind the plugin registers for a binding of this window.
fn kinds(file: &str) -> Vec<(String, TypedBindingKind)> {
    schema::bindings(markup(file)).unwrap()
}

fn kind(kinds: &[(String, TypedBindingKind)], binding: &str) -> TypedBindingKind {
    kinds
        .iter()
        .find(|(name, _)| name == binding)
        .map(|(_, kind)| *kind)
        .unwrap_or_else(|| panic!("{binding} is not registered"))
}

fn binding_name(expression: &str) -> &str {
    assert!(
        expression.starts_with('{') && expression.ends_with('}'),
        "{expression}"
    );
    &expression[1..expression.len() - 1]
}

fn effective_height(node: Node<'_, '_>) -> f32 {
    let declared = number(node, "h");
    if declared > 0.0 {
        return declared;
    }
    match name(node) {
        "label" | "field" | "button" => 16.0,
        "toggle" => 20.0,
        _ => 0.0,
    }
}

/// The children that cross their parent's right or bottom edge.
fn outside_parent(parent: Node<'_, '_>) -> Vec<String> {
    let mut problems = Vec::new();
    let parent_width = number(parent, "w");
    let parent_height = number(parent, "h");
    for child in elements(parent) {
        let width = number(child, "w");
        let height = effective_height(child);
        if width > 0.0 && number(child, "x") + width > parent_width {
            problems.push(format!(
                "<{}> crosses the right edge of <{}>.",
                name(child),
                name(parent)
            ));
        }
        if height > 0.0 && number(child, "y") + height > parent_height {
            problems.push(format!(
                "<{}> crosses the bottom edge of <{}>.",
                name(child),
                name(parent)
            ));
        }
        problems.extend(outside_parent(child));
    }
    problems
}

fn rectangles_overlap(a: Node<'_, '_>, b: Node<'_, '_>) -> bool {
    let (aw, ah) = (number(a, "w"), number(a, "h"));
    let (bw, bh) = (number(b, "w"), number(b, "h"));
    if aw <= 0.0 || ah <= 0.0 || bw <= 0.0 || bh <= 0.0 {
        return false;
    }
    let (ax, ay) = (number(a, "x"), number(a, "y"));
    let (bx, by) = (number(b, "x"), number(b, "y"));
    ax < bx + bw && bx < ax + aw && ay < by + bh && by < ay + ah
}

/// The sibling pairs that overlap (two group pages excepted).
fn sibling_overlaps(container: Node<'_, '_>) -> Vec<String> {
    let children: Vec<_> = elements(container)
        .filter(|child| name(*child) != "column")
        .collect();
    let mut problems = Vec::new();
    for (i, a) in children.iter().enumerate() {
        for b in &children[i + 1..] {
            if name(*a) == "group" && name(*b) == "group" {
                continue;
            }
            if rectangles_overlap(*a, *b) {
                problems.push(format!(
                    "<{}> text='{}' overlaps sibling <{}> text='{}'",
                    name(*a),
                    text(*a),
                    name(*b),
                    text(*b)
                ));
            }
        }
    }
    for child in children {
        problems.extend(sibling_overlaps(child));
    }
    problems
}

/// The handler kinds the client's retained UI calls an element's handler
/// attributes with (`Action`, `Action<int>`, `Action<float>`,
/// `Action<string>`); mismatches named.
fn delegate_shape_mismatches(
    node: Node<'_, '_>,
    kinds: &[(String, TypedBindingKind)],
) -> Vec<String> {
    let mut expected: Vec<(&str, TypedBindingKind)> = Vec::new();
    if name(node) == "column" {
        expected.push(("onchange", TypedBindingKind::IntAction));
        expected.push(("onclick", TypedBindingKind::IntAction));
    } else {
        expected.push(("onclick", TypedBindingKind::Action));
        expected.push(("onsubmit", TypedBindingKind::TextAction));
        match name(node) {
            "field" | "menu" => expected.push(("onchange", TypedBindingKind::TextAction)),
            "slider" => expected.push(("onchange", TypedBindingKind::FloatAction)),
            "list" => {
                expected.push(("onchange", TypedBindingKind::IntAction));
                expected.push(("onrightclick", TypedBindingKind::IntAction));
            }
            "radio" | "number" => expected.push(("onchange", TypedBindingKind::IntAction)),
            "checkbox" => expected.push(("onchange", TypedBindingKind::BoolAction)),
            _ => {}
        }
    }
    let mut problems = Vec::new();
    for (attribute, wanted) in expected {
        let Some(expression) = attr(node, attribute) else {
            continue;
        };
        let binding = binding_name(expression);
        let actual = kind(kinds, binding);
        if actual != wanted {
            problems.push(format!(
                "<{}> {attribute}={expression}: {actual:?}, not {wanted:?}",
                name(node)
            ));
        }
    }
    problems
}

fn horizontal_anchor(node: Node<'_, '_>) -> (bool, bool) {
    let anchor = attr(node, "anchor").unwrap_or("");
    let parts: Vec<String> = anchor
        .split(' ')
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .map(str::to_ascii_lowercase)
        .collect();
    let left = parts.iter().any(|part| part == "left");
    let right = parts.iter().any(|part| part == "right");
    if !left && !right {
        (true, false)
    } else {
        (left, right)
    }
}

// Source: tests/AcDream.Plugins.MossTank.Tests/MossTankMarkupContractTests.cs :: InteractiveElementNames_IncludesColumn
#[test]
fn interactive_element_names_include_column() {
    assert!(INTERACTIVE_ELEMENT_NAMES.contains(&"column"));
}

// Source: tests/AcDream.Plugins.MossTank.Tests/MossTankMarkupContractTests.cs :: TheExtraVulnerabilityHeadingExplainsThatItCastsWithoutTheVulnCheck
#[test]
fn the_extra_vulnerability_heading_explains_that_it_casts_without_the_vuln_check() {
    let document = document("mosstank.xml");
    let headings: Vec<_> = descendants_named(document.root_element(), "label")
        .filter(|label| text(*label) == "Ex. Vuln")
        .collect();
    assert_eq!(headings.len(), 1);
    let tooltip = attr(headings[0], "tooltip").unwrap_or("");
    assert!(tooltip.contains("None"));
    assert!(tooltip.contains("Auto"));
    assert!(tooltip.contains("does NOT need V ticked"));
}

// Source: tests/AcDream.Plugins.MossTank.Tests/MossTankMarkupContractTests.cs :: VtankTabOrderAndEveryBindingResolveAgainstTheLivePanel
#[test]
fn vtank_tab_order_and_every_binding_resolves() {
    let document = document("mosstank.xml");
    let root = document.root_element();
    let tabs: Vec<&str> = named(root, "tab").map(text).collect();
    assert_eq!(
        tabs,
        [
            "Options",
            "Profiles",
            "Vitals",
            "Monsters",
            "Items",
            "Consumables",
            "Buffs",
            "Route",
            "Meta",
            "UB",
            "UB settings",
            "Tinker",
            "Mag",
        ]
    );
    // Each binding is one whole `{Name}` and is registered; that the shell
    // answers every one is `windows.rs`.
    let kinds = kinds("mosstank.xml");
    for node in root.descendants().filter(Node::is_element) {
        for attribute in node.attributes() {
            if !attribute.value().contains('{') {
                continue;
            }
            let binding = binding_name(attribute.value());
            assert!(!binding.contains(['{', '}']), "{}", attribute.value());
            kind(&kinds, binding);
        }
    }
}

// Source: tests/AcDream.Plugins.MossTank.Tests/MossTankMarkupContractTests.cs :: EveryInteractiveBindingMatchesTheRetainedUiDelegateShape
#[test]
fn every_interactive_binding_matches_the_retained_ui_delegate_shape() {
    let document = document("mosstank.xml");
    let kinds = kinds("mosstank.xml");
    let problems: Vec<String> = document
        .root_element()
        .descendants()
        .filter(Node::is_element)
        .flat_map(|node| delegate_shape_mismatches(node, &kinds))
        .collect();
    assert!(problems.is_empty(), "{problems:#?}");
}

// Source: tests/AcDream.Plugins.MossTank.Tests/MossTankMarkupContractTests.cs :: Column_OnchangeAndOnclick_MustBeActionOfInt
#[test]
fn a_columns_onchange_and_onclick_are_row_actions() {
    let good = r#"<panel w="100" h="100"><list x="0" y="0" w="100" h="100" items="{Rows}"><column type="check" onchange="{RowAction}" /></list></panel>"#;
    let kinds = schema::bindings(good).unwrap();
    assert_eq!(kind(&kinds, "RowAction"), TypedBindingKind::IntAction);
    let document = Document::parse(good).unwrap();
    let column = descendants_named(document.root_element(), "column")
        .next()
        .unwrap();
    assert!(delegate_shape_mismatches(column, &kinds).is_empty());

    // A plain action on a column is the mismatch the check names.
    let bad = r#"<panel w="100" h="100"><list x="0" y="0" w="100" h="100" items="{Rows}"><column type="icon" onclick="{PlainAction}" /></list></panel>"#;
    let document = Document::parse(bad).unwrap();
    let column = descendants_named(document.root_element(), "column")
        .next()
        .unwrap();
    let kinds = vec![("PlainAction".to_owned(), TypedBindingKind::Action)];
    assert_eq!(delegate_shape_mismatches(column, &kinds).len(), 1);
}

// Source: tests/AcDream.Plugins.MossTank.Tests/MossTankMarkupContractTests.cs :: EveryInteractiveControlDeclaresARealHandlerBinding
#[test]
fn every_interactive_control_declares_a_real_handler_binding() {
    let document = document("mosstank.xml");
    let controls: Vec<_> = document
        .root_element()
        .descendants()
        .filter(|node| node.is_element() && INTERACTIVE_ELEMENT_NAMES.contains(&name(*node)))
        .filter(|node| name(*node) != "field" || attr(*node, "editable") != Some("false"))
        .collect();
    assert!(!controls.is_empty());
    for control in controls {
        let handler = attr(control, "onclick")
            .or_else(|| attr(control, "onchange"))
            .or_else(|| attr(control, "onsubmit"));
        assert!(
            handler.is_some(),
            "<{}> text='{}'",
            name(control),
            text(control)
        );
        assert_ne!(attr(control, "enabled"), Some("false"));
    }
}

// Source: tests/AcDream.Plugins.MossTank.Tests/MossTankMarkupContractTests.cs :: MonstersGridHasVtanksTwentyThreeColumnsInOrderWithAuthenticHeaderTooltips
#[test]
fn the_monsters_grid_has_vtanks_columns_in_order_with_authentic_heading_tooltips() {
    let document = document("mosstank.xml");
    let group = page(document.root_element(), "MonstersVisible");
    let lists: Vec<_> = named(group, "list").collect();
    assert_eq!(lists.len(), 1);
    let types: Vec<&str> = named(lists[0], "column")
        .map(|column| attr(column, "type").unwrap_or(""))
        .collect();
    let mut expected = vec!["check"; 14];
    expected.extend(["text"; 7]);
    expected.extend(["icon", "icon", "text"]);
    assert_eq!(types, expected);

    let tooltip = |caption: &str| {
        named(group, "label")
            .filter(|label| text(*label) == caption)
            .last()
            .and_then(|label| attr(label, "tooltip"))
    };
    for (caption, expected) in [
        ("F", "Fester"),
        ("B", "Broadside of a Barn"),
        ("G", "Gravity Well"),
        ("I", "Imperil"),
        ("Y", "Yield"),
        ("V", "Vuln (Element)"),
        ("A", "Attack"),
        ("R", "Ring Spell"),
        ("S", "Streak"),
        ("WC", "Weakening Curse"),
        ("FC", "Festering Curse"),
        ("Cp", "Corruption"),
        ("DC", "Destructive Curse"),
        ("Cs", "Corrosion"),
        ("P", "Priority"),
    ] {
        assert_eq!(tooltip(caption), Some(expected), "{caption}");
    }
}

// Source: tests/AcDream.Plugins.MossTank.Tests/MossTankMarkupContractTests.cs :: ItemsTabIsVtankOnlyPlusTheAcceptedSliceOneRemoveButton
#[test]
fn the_items_tab_is_vtanks_plus_the_remove_button_and_the_weapon_switch() {
    let document = document("mosstank.xml");
    let group = page(document.root_element(), "ItemsVisible");
    assert_eq!(named(group, "list").count(), 1);
    let buttons: Vec<&str> = named(group, "button").map(text).collect();
    // MossTank's own "Add my summons" (register COMBAT-11).
    assert_eq!(
        buttons,
        ["Add", "Add (no buffs)", "Add my summons", "Remove"]
    );
    // MossTank's own switch (register COMBAT-10).
    let toggles: Vec<&str> = named(group, "toggle").map(text).collect();
    assert_eq!(toggles, ["Prefer the stronger of equal weapons"]);
    assert_eq!(named(group, "slider").count(), 0);
    let labels: Vec<&str> = named(group, "label").map(text).collect();
    for absent in [
        "{MonsterEquipmentText}",
        "{RefillWornManaText}",
        "{ItemManaRechargeStatus}",
        "{ProfileNotice}",
    ] {
        assert!(!labels.contains(&absent), "{absent}");
    }
}

/// A left click on a row selects it, and on Hands changes the hand too; no
/// column removes it, which a right click does (register UI-6). The list draws
/// the headings itself, so each stands over its column in every theme's font,
/// the numbers' to the right as they are.
#[test]
fn the_items_list_says_what_each_column_is_and_only_hands_acts() {
    let document = document("mosstank.xml");
    let group = page(document.root_element(), "ItemsVisible");
    let list = named(group, "list").next().unwrap();
    assert_eq!(attr(list, "header"), Some("true"));
    assert_eq!(attr(list, "onrightclick"), Some("{DeleteItemRowAt}"));
    let columns: Vec<_> = named(list, "column")
        .map(|column| {
            (
                attr(column, "header").unwrap(),
                attr(column, "items").unwrap(),
                attr(column, "onclick").unwrap(),
                attr(column, "align"),
            )
        })
        .collect();
    assert_eq!(
        columns,
        [
            (
                "Weapons / Wands / Shields / Pets",
                "{ItemNameColumn}",
                "{SelectItemRow}",
                None
            ),
            ("Hands", "{ItemHandsColumn}", "{CycleItemHandsAt}", None),
            ("Element", "{ItemElementColumn}", "{SelectItemRow}", None),
            (
                "Strength",
                "{ItemStrengthColumn}",
                "{SelectItemRow}",
                Some("right")
            ),
            ("Special", "{ItemSpecialColumn}", "{SelectItemRow}", None),
        ]
    );
    // It takes the page's width, at every size of the window.
    assert_eq!(number(list, "x"), 4.0);
    assert_eq!(
        number(list, "x") + number(list, "w"),
        number(group, "w") - 4.0
    );
    assert_eq!(attr(list, "anchor"), Some("left top right bottom"));
    // What the number is, and is not, in words.
    let tooltip = attr(list, "tooltip").unwrap();
    for words in ["average", "missile", "caster", "without your buffs", "?"] {
        assert!(tooltip.contains(words), "{words}: {tooltip}");
    }
}

/// The Items, Consumables, Buffs and Route pages say in one line what the two mouse
/// buttons do to a row (register UI-6), and draw the selected one with a band
/// in every theme.
#[test]
fn the_pages_a_right_click_removes_rows_from_say_so() {
    // As the client draws it: 194 px in the classic look's font, 204 in the
    // one of the other themes.
    const TIP: &str = "Left click selects, right click removes.";
    const WIDEST: f32 = 204.0;
    let document = document("mosstank.xml");
    for visible in [
        "ItemsVisible",
        "ConsumablesVisible",
        "BuffsVisible",
        "RouteVisible",
    ] {
        let group = page(document.root_element(), visible);
        let tip = only(group, "label", "text", TIP);
        assert!(number(tip, "w") >= WIDEST, "{visible}");
        for list in named(group, "list") {
            assert_eq!(attr(list, "selectionband"), Some("true"), "{visible}");
            let tooltip = attr(list, "tooltip").unwrap();
            assert!(tooltip.starts_with("Left click a "), "{tooltip}");
            assert!(tooltip.contains("right click to remove"), "{tooltip}");
        }
    }
}

/// Selecting a waypoint leaves the walk alone, but for the button of the
/// nearest one, which says so.
#[test]
fn the_nearest_waypoints_button_says_the_route_goes_on_from_it() {
    let document = document("mosstank.xml");
    let group = page(document.root_element(), "RouteVisible");
    let nearest = only(group, "button", "onclick", "{SelectNearestRouteWaypoint}");
    let tooltip = attr(nearest, "tooltip").unwrap();
    assert!(tooltip.contains("the route goes on from it"), "{tooltip}");
}

/// The line about the elements nothing covers stands beside the buttons.
#[test]
fn the_items_page_names_the_elements_nothing_covers() {
    let document = document("mosstank.xml");
    let group = page(document.root_element(), "ItemsVisible");
    // Two rows of it, for all but one of the seven elements.
    let rows: Vec<_> = named(group, "label")
        .filter(|row| text(*row).starts_with("{ItemElementGap"))
        .collect();
    let texts: Vec<&str> = rows.iter().map(|row| text(*row)).collect();
    assert_eq!(texts, ["{ItemElementGap1}", "{ItemElementGap2}"]);
    // The summoning line stands under the buttons.
    let summoning: Vec<&str> = named(group, "label")
        .map(text)
        .filter(|label| *label == "{ItemSummonLine}")
        .collect();
    assert_eq!(summoning.len(), 1);
    for row in rows {
        assert!(attr(row, "tooltip").is_some_and(|tooltip| tooltip.contains("ammunition")));
    }
}

// Source: tests/AcDream.Plugins.MossTank.Tests/MossTankMarkupContractTests.cs :: BuffsTabIsVtankOnlySixControls
/// Beside them stands only the line on the mouse buttons (register UI-6).
#[test]
fn the_buffs_tab_is_vtanks_six_controls() {
    let document = document("mosstank.xml");
    let group = page(document.root_element(), "BuffsVisible");
    assert_eq!(named(group, "list").count(), 2);
    let buttons: Vec<&str> = named(group, "button").map(text).collect();
    assert_eq!(buttons, ["Add...", "Add..."]);
    let labels: Vec<&str> = named(group, "label").map(text).collect();
    assert_eq!(
        labels,
        [
            "Extra Buff Spells",
            "Left click selects, right click removes.",
            "Blacklisted Buff Families"
        ]
    );
    assert_eq!(named(group, "toggle").count(), 0);
    assert_eq!(named(group, "slider").count(), 0);
}

// Source: tests/AcDream.Plugins.MossTank.Tests/MossTankMarkupContractTests.cs :: LootEditorHasNoLeftoverBackButton
#[test]
fn the_loot_editor_has_no_leftover_back_button() {
    let document = document("mosstank-loot-editor.xml");
    assert!(!named(document.root_element(), "button").any(|button| text(button) == "Back"));
    // The panel still closes it (`CloseLootEditor`): `windows.rs`.
}

// Source: tests/AcDream.Plugins.MossTank.Tests/MossTankMarkupContractTests.cs :: AuthoredShellFitsTheMinimumCanvasAndEverySizedChildFitsItsParent
#[test]
fn the_authored_shell_fits_and_every_sized_child_fits_its_parent() {
    let document = document("mosstank.xml");
    let root = document.root_element();
    assert_eq!(number(root, "w"), 984.0);
    assert_eq!(number(root, "h"), 271.0);
    let problems = outside_parent(root);
    assert!(problems.is_empty(), "{problems:#?}");
}

// Source: tests/AcDream.Plugins.MossTank.Tests/MossTankMarkupContractTests.cs :: TheWindowResizesUpwardsFromItsAuthoredSizeAndNoSmaller
#[test]
fn the_window_resizes_upwards_from_its_authored_size_and_no_smaller() {
    let document = document("mosstank.xml");
    let root = document.root_element();
    assert_eq!(attr(root, "resizable"), Some("true"));
    assert_eq!(number(root, "w"), number(root, "minw"));
    assert_eq!(number(root, "h"), number(root, "minh"));
    assert_eq!(attr(root, "resize"), Some("both"));
}

// Source: tests/AcDream.Plugins.MossTank.Tests/MossTankMarkupContractTests.cs :: EveryPageOfTheWindowHoldsAllFourEdges
#[test]
fn every_page_of_the_window_holds_all_four_edges() {
    let document = document("mosstank.xml");
    let pages: Vec<_> = named(document.root_element(), "group")
        .filter(|group| attr(*group, "visible").is_some_and(|v| v.ends_with("Visible}")))
        .collect();
    assert_eq!(pages.len(), 13);
    for page in pages {
        let anchor = attr(page, "anchor").unwrap_or("").to_ascii_lowercase();
        for edge in ["left", "top", "right", "bottom"] {
            assert!(
                anchor.contains(edge),
                "{:?} does not hold its {edge} edge",
                attr(page, "visible")
            );
        }
    }
}

// Source: tests/AcDream.Plugins.MossTank.Tests/MossTankMarkupContractTests.cs :: EveryRowOnAPagesBottomEdgeIsAnchoredToThatEdge
#[test]
fn every_row_on_a_pages_bottom_edge_is_anchored_to_that_edge() {
    let document = document("mosstank.xml");
    let mut stranded = Vec::new();
    for page in named(document.root_element(), "group") {
        let page_height = number(page, "h");
        for child in elements(page) {
            if attr(child, "h").is_none() || attr(child, "y").is_none() {
                continue;
            }
            let bottom = number(child, "y") + number(child, "h");
            if bottom < page_height - 24.0 {
                continue;
            }
            let anchor = attr(child, "anchor").unwrap_or("").to_ascii_lowercase();
            if !anchor.contains("bottom") {
                stranded.push(format!(
                    "{:?} <{} text=\"{}\"> at y={}",
                    attr(page, "visible"),
                    name(child),
                    text(child),
                    number(child, "y")
                ));
            }
        }
    }
    assert!(stranded.is_empty(), "{stranded:#?}");
}

// Source: tests/AcDream.Plugins.MossTank.Tests/MossTankMarkupContractTests.cs :: EveryStretchingListDeclaresARealAnchor
#[test]
fn every_stretching_list_declares_a_real_anchor() {
    let document = document("mosstank.xml");
    for (visible, expected) in [
        ("MonstersVisible", 1),
        ("ItemsVisible", 1),
        ("ConsumablesVisible", 2),
        ("BuffsVisible", 2),
        ("RouteVisible", 1),
        ("MetaVisible", 1),
        ("UbSettingsVisible", 2),
    ] {
        let group = page(document.root_element(), visible);
        let lists: Vec<_> = named(group, "list").collect();
        assert_eq!(lists.len(), expected, "{visible}");
        for list in lists {
            assert!(
                attr(list, "anchor").is_some_and(|anchor| !anchor.is_empty()),
                "A <list> in the {visible} tab has no anchor"
            );
        }
    }
}

// Source: tests/AcDream.Plugins.MossTank.Tests/MossTankMarkupContractTests.cs :: TheColourPageHasASwatchBoundToAColourShapedProperty
#[test]
fn the_colour_page_has_a_swatch_bound_to_a_colour_shaped_value() {
    let document = document("mosstank-ub-color.xml");
    let swatches: Vec<_> = descendants_named(document.root_element(), "group")
        .filter(|group| attr(*group, "background").is_some_and(|b| b.starts_with('{')))
        .collect();
    assert_eq!(swatches.len(), 1);
    let binding = binding_name(attr(swatches[0], "background").unwrap());
    let kind = kind(&kinds("mosstank-ub-color.xml"), binding);
    assert!(
        matches!(
            kind,
            TypedBindingKind::Uint | TypedBindingKind::Int | TypedBindingKind::Text
        ),
        "{kind:?}"
    );
    assert!(attr(swatches[0], "border").is_some_and(|border| !border.trim().is_empty()));
}

// Source: tests/AcDream.Plugins.MossTank.Tests/MossTankMarkupContractTests.cs :: TheUbProfilePickerOffersANameAndBothWaysOfMakingOne
#[test]
fn the_ub_profile_picker_offers_a_name_and_both_ways_of_making_one() {
    let document = document("mosstank.xml");
    let group = page(document.root_element(), "UbSettingsVisible");
    let count = |tag: &'static str, test: &dyn Fn(Node<'_, '_>) -> bool| {
        descendants_named(group, tag)
            .filter(|node| test(*node))
            .count()
    };
    assert_eq!(
        count("field", &|field| attr(field, "onsubmit")
            == Some("{CreateNamedUbProfile}")
            && attr(field, "text") == Some("{UbProfileNameDraft}")),
        1
    );
    assert_eq!(
        count("button", &|button| attr(button, "onclick")
            == Some("{CreateUbProfile}")),
        1
    );
    assert_eq!(
        count("button", &|button| attr(button, "onclick")
            == Some("{CopyUbProfile}")),
        1
    );
    assert_eq!(
        count("menu", &|menu| attr(menu, "onchange")
            == Some("{SelectUbProfile}")),
        1
    );
}

// Source: tests/AcDream.Plugins.MossTank.Tests/MossTankMarkupContractTests.cs :: AssertWithinParent_CatchesAnUnsizedLabelNearTheBottomEdge
#[test]
fn the_parent_check_catches_an_unsized_label_near_the_bottom_edge() {
    let document =
        Document::parse(r#"<group w="848" h="194"><label x="4" y="190" text="Notice" /></group>"#)
            .unwrap();
    assert!(!outside_parent(document.root_element()).is_empty());
}

// Source: tests/AcDream.Plugins.MossTank.Tests/MossTankMarkupContractTests.cs :: AuthoredControlsInTheSameContainerNeverOverlapASibling
#[test]
fn authored_controls_in_the_same_container_never_overlap_a_sibling() {
    for file in FILES {
        let document = document(file);
        let problems = sibling_overlaps(document.root_element());
        assert!(problems.is_empty(), "{file}: {problems:#?}");
    }
}

// Source: tests/AcDream.Plugins.MossTank.Tests/MossTankMarkupContractTests.cs :: AssertNoSiblingOverlap_CatchesARealOverlapAndIgnoresGroupPagesAndTouchingEdges
#[test]
fn the_overlap_check_catches_a_real_overlap_and_ignores_pages_and_touching_edges() {
    let overlapping = Document::parse(
        r#"<panel w="848" h="194"><button x="336" y="102" w="120" h="16" /><button x="338" y="108" w="26" h="20" /></panel>"#,
    )
    .unwrap();
    assert!(!sibling_overlaps(overlapping.root_element()).is_empty());
    let touching = Document::parse(
        r#"<panel w="848" h="194"><button x="0" y="0" w="100" h="20" /><button x="100" y="0" w="100" h="20" /></panel>"#,
    )
    .unwrap();
    assert!(sibling_overlaps(touching.root_element()).is_empty());
    let pages = Document::parse(
        r#"<panel w="848" h="236"><group x="8" y="42" w="848" h="194" /><group x="8" y="42" w="848" h="194" /></panel>"#,
    )
    .unwrap();
    assert!(sibling_overlaps(pages.root_element()).is_empty());
}

// Source: tests/AcDream.Plugins.MossTank.Tests/MossTankMarkupContractTests.cs :: SecondaryPopupPanelsFitTheirOwnBoundsAndEveryBindingResolves
#[test]
fn secondary_windows_fit_their_own_bounds_and_every_binding_resolves() {
    let bounds = [
        ("mosstank-remote.xml", 154.0, 174.0),
        ("mosstank-action-history.xml", 620.0, 350.0),
        ("mosstank-advanced.xml", 650.0, 560.0),
        ("mosstank-loot-editor.xml", 268.0, 300.0),
        ("mosstank-buffpicker.xml", 268.0, 236.0),
        ("mosstank-metaeditor.xml", 630.0, 174.0),
        ("mosstank-ub-color.xml", 268.0, 182.0),
        ("mosstank-ub-list.xml", 268.0, 300.0),
        ("mosstank-ub-map.xml", 320.0, 76.0),
        ("mosstank-ub-clients.xml", 268.0, 200.0),
        ("mosstank-ub-dungeon.xml", 320.0, 96.0),
        ("mosstank-comps-hud.xml", 540.0, 316.0),
        ("mosstank-inventory.xml", 780.0, 480.0),
        ("mosstank-inventory-filters.xml", 460.0, 400.0),
        ("mosstank-monster-rules.xml", 740.0, 560.0),
    ];
    for file in FILES.iter().filter(|file| **file != "mosstank.xml") {
        let (_, width, height) = bounds
            .iter()
            .find(|(name, _, _)| name == file)
            .unwrap_or_else(|| panic!("{file} has no expected width/height entry"));
        let document = document(file);
        let root = document.root_element();
        assert_eq!(number(root, "w"), *width, "{file}");
        assert_eq!(number(root, "h"), *height, "{file}");
        let problems = outside_parent(root);
        assert!(problems.is_empty(), "{file}: {problems:#?}");
        let kinds = kinds(file);
        for node in root.descendants().filter(Node::is_element) {
            let problems = delegate_shape_mismatches(node, &kinds);
            assert!(problems.is_empty(), "{file}: {problems:#?}");
            for attribute in node.attributes() {
                if attribute.value().contains('{') {
                    kind(&kinds, binding_name(attribute.value()));
                }
            }
        }
    }
}

// Source: tests/AcDream.Plugins.MossTank.Tests/MossTankMarkupContractTests.cs :: NoButtonAnywhereUsesTheUnrenderableArrowGlyphs
#[test]
fn no_button_anywhere_uses_the_unrenderable_arrow_glyphs() {
    for file in FILES {
        let document = document(file);
        for button in descendants_named(document.root_element(), "button") {
            assert!(
                !matches!(attr(button, "text"), Some("\u{2191}" | "\u{2193}")),
                "{file}"
            );
        }
    }
}

// Source: tests/AcDream.Plugins.MossTank.Tests/MossTankMarkupContractTests.cs :: TextlessAndAbbreviatedControlsHaveAccessibleAuthenticTooltips
#[test]
fn textless_and_abbreviated_controls_have_tooltips() {
    const TERSE: [&str; 18] = [
        "+", "-", "\u{2191}", "\u{2193}", "F", "B", "G", "I", "Y", "V", "A", "R", "S", "W", "FC",
        "Cp", "DC", "Cs",
    ];
    let document = document("mosstank.xml");
    for element in document.root_element().descendants().filter(|node| {
        node.is_element()
            && INTERACTIVE_ELEMENT_NAMES.contains(&name(*node))
            && name(*node) != "column"
    }) {
        let caption = attr(element, "text").unwrap_or("");
        if !caption.trim().is_empty() && !TERSE.contains(&caption) {
            continue;
        }
        assert!(
            attr(element, "tooltip").is_some_and(|tooltip| !tooltip.trim().is_empty()),
            "<{}> text='{caption}' needs a tooltip.",
            name(element)
        );
    }
}

// Source: tests/AcDream.Plugins.MossTank.Tests/MossTankMarkupContractTests.cs :: EveryEditableFieldSitsInABorderedWellThatMakesItLookLikeAField
#[test]
fn every_editable_field_sits_in_a_bordered_well() {
    for file in FILES {
        let document = document(file);
        for field in descendants_named(document.root_element(), "field")
            .filter(|field| attr(*field, "editable") != Some("false"))
        {
            let well = field.parent_element().unwrap();
            assert_eq!(name(well), "group", "{file}");
            assert_eq!(attr(field, "background"), Some("#00000000"), "{file}");
            assert!(
                attr(well, "background").is_some_and(|b| !b.trim().is_empty()),
                "A field well in {file} draws no background."
            );
            assert!(
                attr(well, "border").is_some_and(|b| !b.trim().is_empty()),
                "A field well in {file} draws no border."
            );
            assert_eq!(elements(well).count(), 1, "{file}");
            assert_eq!(number(field, "x"), 1.0);
            assert_eq!(number(field, "y"), 1.0);
            assert_eq!(number(field, "w"), number(well, "w") - 2.0);
            assert_eq!(number(field, "h"), number(well, "h") - 2.0);
            let Some(field_anchor) = attr(field, "anchor") else {
                continue;
            };
            let well_anchor = attr(well, "anchor").unwrap_or("").to_ascii_lowercase();
            assert!(
                well_anchor.contains("left") && well_anchor.contains("right"),
                "A field in {file} carries an anchor although its well does not widen"
            );
            assert_eq!(field_anchor, "left top right");
        }
    }
}

// Source: tests/AcDream.Plugins.MossTank.Tests/MossTankMarkupContractTests.cs :: EveryPageFillsTheSameRectangleUnderTheTabRow
#[test]
fn every_page_fills_the_same_rectangle_under_the_tab_row() {
    let document = document("mosstank.xml");
    let root = document.root_element();
    assert_eq!(number(root, "w"), 984.0);
    assert_eq!(number(root, "h"), 271.0);
    for group in named(root, "group") {
        assert_eq!(number(group, "x"), 8.0);
        assert_eq!(number(group, "y"), 42.0);
        assert_eq!(number(group, "w"), 976.0);
        assert_eq!(number(group, "h"), 229.0);
    }
    assert!(outside_parent(root).is_empty());
}

// Source: tests/AcDream.Plugins.MossTank.Tests/MossTankMarkupContractTests.cs :: OnlyWindowChromeSitsInTheTitleRowsOfAnyWindow
#[test]
fn only_window_chrome_sits_in_the_title_rows_of_any_window() {
    const TITLE_ROW_BOTTOM: f32 = 20.0;
    for file in FILES {
        let document = document(file);
        let root = document.root_element();
        // A window with the client's own title bar lays its content out
        // under the bar.
        if attr(root, "titlebar") == Some("true") {
            continue;
        }
        let width = number(root, "w");
        for child in elements(root) {
            if attr(child, "text") == Some("{WindowTitle}") {
                continue;
            }
            let onclick = attr(child, "onclick");
            let closer = name(child) == "button"
                && ((file == "mosstank-advanced.xml" && onclick == Some("{HideAdvancedOptions}"))
                    || (file == "mosstank-action-history.xml"
                        && onclick == Some("{HideActionHistory}")));
            let swapper = name(child) == "button"
                && ((file == "mosstank.xml" && onclick == Some("{ShowRemote}"))
                    || (file == "mosstank-remote.xml" && onclick == Some("{ShowMainWindow}")));
            if closer || swapper {
                let reach = if closer { 24.0 } else { 50.0 };
                let x = number(child, "x");
                assert!(x >= width - reach && x <= width, "{file}");
                assert!(x + number(child, "w") <= width, "{file}");
                assert_eq!(attr(child, "anchor"), Some("right top"), "{file}");
                continue;
            }
            assert!(
                number(child, "y") >= TITLE_ROW_BOTTOM,
                "<{}> at y={} in {file} is drawn under the window title.",
                name(child),
                number(child, "y")
            );
        }
    }
}

// Source: tests/AcDream.Plugins.MossTank.Tests/MossTankMarkupContractTests.cs :: EveryItemsPageButtonSaysWhatItActsOn
#[test]
fn every_items_page_button_says_what_it_acts_on() {
    let document = document("mosstank.xml");
    let group = page(document.root_element(), "ItemsVisible");
    for action in [
        "{AddSelectedItem}",
        "{AddSelectedItemNoBuffs}",
        "{RemoveSelectedItem}",
    ] {
        let buttons: Vec<_> = named(group, "button")
            .filter(|button| attr(*button, "onclick") == Some(action))
            .collect();
        assert_eq!(buttons.len(), 1, "{action}");
        assert!(
            attr(buttons[0], "tooltip").is_some_and(|tooltip| !tooltip.trim().is_empty()),
            "{action}"
        );
    }
}

// Source: tests/AcDream.Plugins.MossTank.Tests/MossTankMarkupContractTests.cs :: TheNavigationPageCanAimAFollowRouteAndSaysWhoIsFollowed
#[test]
fn the_navigation_page_can_aim_a_follow_route_and_says_who_is_followed() {
    let document = document("mosstank.xml");
    let group = page(document.root_element(), "RouteVisible");
    let follow: Vec<_> = named(group, "button")
        .filter(|button| attr(*button, "onclick") == Some("{SetFollowTarget}"))
        .collect();
    assert_eq!(follow.len(), 1);
    assert_eq!(text(follow[0]), "Follow");
    assert_eq!(
        named(group, "label")
            .filter(|label| text(*label) == "{RouteFollowTargetText}")
            .count(),
        1
    );
    let menus: Vec<_> = named(group, "menu")
        .filter(|menu| attr(*menu, "items") == Some("{RouteModeNames}"))
        .collect();
    assert_eq!(menus.len(), 1);
    assert!(attr(menus[0], "tooltip").unwrap().contains("Follow"));
}

/// The heading captions' glyph advances in the client's default interface
/// font (the C# test's measured table).
const CAPTION_WIDTHS: [(&str, f32); 14] = [
    ("F", 6.0),
    ("B", 7.0),
    ("G", 9.0),
    ("I", 3.0),
    ("Y", 7.0),
    ("V", 9.0),
    ("A", 9.0),
    ("R", 7.0),
    ("S", 7.0),
    ("WC", 19.0),
    ("FC", 14.0),
    ("Cp", 14.0),
    ("DC", 17.0),
    ("Cs", 13.0),
];

fn caption_width(caption: &str) -> Option<f32> {
    CAPTION_WIDTHS
        .iter()
        .find(|(name, _)| *name == caption)
        .map(|(_, width)| *width)
}

// Source: tests/AcDream.Plugins.MossTank.Tests/MossTankMarkupContractTests.cs :: EveryCheckColumnHeadingIsCentredOverTheLampItsColumnDraws
#[test]
fn every_check_column_heading_is_centred_over_its_lamp() {
    const LAMP_SIZE: f32 = 11.0;
    let document = document("mosstank.xml");
    let group = page(document.root_element(), "MonstersVisible");
    let table = named(group, "list").next().unwrap();
    let check_columns: Vec<_> = named(table, "column")
        .filter(|column| attr(*column, "type") == Some("check"))
        .collect();
    let captions: Vec<&str> = named(group, "label")
        .map(text)
        .filter(|caption| caption_width(caption).is_some())
        .collect();
    assert_eq!(check_columns.len(), captions.len());
    let mut column_left = 0.0f32;
    for (column, caption) in check_columns.iter().zip(&captions) {
        let column_width = number(*column, "width");
        assert!(column_width > 0.0, "A check column needs a fixed width.");
        let lamp_centre =
            column_left + 1.0 + (column_width - 2.0 - LAMP_SIZE).max(0.0) * 0.5 + LAMP_SIZE * 0.5;
        let headings: Vec<_> = named(group, "label")
            .filter(|label| text(*label) == *caption)
            .collect();
        assert_eq!(headings.len(), 1, "{caption}");
        let heading_centre = number(headings[0], "x") + caption_width(caption).unwrap() * 0.5;
        assert!(
            (heading_centre - lamp_centre).abs() <= 1.0,
            "Heading '{caption}' is centred at {heading_centre} but its lamp at {lamp_centre}."
        );
        column_left += column_width;
    }
}

// Source: tests/AcDream.Plugins.MossTank.Tests/MossTankMarkupContractTests.cs :: EveryTextColumnHeadingStartsWhereItsCellTextDoes
#[test]
fn every_text_column_heading_starts_where_its_cell_text_does() {
    const CELL_PADDING: f32 = 3.0;
    let document = document("mosstank.xml");
    let group = page(document.root_element(), "MonstersVisible");
    let table = named(group, "list").next().unwrap();
    let columns: Vec<_> = named(table, "column").collect();
    for (caption, column) in [
        ("Name", 14),
        ("P", 15),
        ("Dmg type", 16),
        ("Ex. Vuln", 17),
        ("Weapon", 18),
        ("Offhand", 19),
        ("PetDmg", 20),
    ] {
        let column_left: f32 = columns[..column]
            .iter()
            .map(|column| number(*column, "width"))
            .sum();
        let headings: Vec<_> = named(group, "label")
            .filter(|label| text(*label) == caption)
            .collect();
        assert_eq!(headings.len(), 1, "{caption}");
        assert_eq!(
            number(headings[0], "x"),
            column_left + CELL_PADDING,
            "{caption}"
        );
    }
}

// Source: tests/AcDream.Plugins.MossTank.Tests/MossTankMarkupContractTests.cs :: EveryListHeadingIsPinnedToTheSameHorizontalEdgeAsItsList
#[test]
fn every_list_heading_is_pinned_to_the_same_horizontal_edge_as_its_list() {
    let document = document("mosstank.xml");
    for list in descendants_named(document.root_element(), "list") {
        let group = list.parent_element().unwrap();
        let (list_left, list_right) = horizontal_anchor(list);
        let x = number(list, "x");
        let right = x + number(list, "w");
        let top = number(list, "y");
        for label in named(group, "label") {
            let bottom = number(label, "y") + number(label, "h");
            let label_x = number(label, "x");
            if bottom > top || bottom <= top - 24.0 {
                continue;
            }
            if label_x < x || label_x >= right {
                continue;
            }
            let (label_left, label_right) = horizontal_anchor(label);
            assert_eq!(
                label_left,
                list_left,
                "Heading '{}' is not pinned to the same left edge as its list.",
                text(label)
            );
            assert!(
                !label_right || list_right,
                "Heading '{}' is pinned to a right edge its list is not.",
                text(label)
            );
        }
    }
}

// Source: tests/AcDream.Plugins.MossTank.Tests/MossTankMarkupContractTests.cs :: NoSecondaryWindowIsAuthoredOverTheMainWindow
#[test]
fn no_secondary_window_is_authored_over_the_main_window() {
    let main = document("mosstank.xml");
    for file in FILES.iter().filter(|file| file.starts_with("mosstank-")) {
        let document = document(file);
        assert!(
            !rectangles_overlap(main.root_element(), document.root_element()),
            "{file} is authored over the main window"
        );
    }
}

// Source: tests/AcDream.Plugins.MossTank.Tests/MossTankPanelTests.Tinker.cs :: TheTinkerPageIsOneSelfContainedGroupInTheMarkup
#[test]
fn the_tinker_page_is_one_self_contained_group_in_the_markup() {
    let document = document("mosstank.xml");
    let group = page(document.root_element(), "TinkerVisible");
    assert_eq!(attr(group, "anchor"), Some("left top right bottom"));
    assert_eq!(named(group, "list").count(), 2);
    assert_eq!(named(group, "menu").count(), 4);
    assert!(named(group, "button").any(|button| text(button) == "Add Selected Item"));
    assert!(named(group, "button").any(|button| text(button) == "Rend All"));
}

// Source: tests/AcDream.Plugins.MossTank.Tests/MossTankPanelTests.UbMainTab.cs :: TheTinkerTabExistsWithAPageOfItsOwn
#[test]
fn the_tinker_tab_exists_with_a_page_of_its_own() {
    let document = document("mosstank.xml");
    let root = document.root_element();
    assert_eq!(
        named(root, "tab")
            .filter(|tab| text(*tab) == "Tinker")
            .count(),
        1
    );
    page(root, "TinkerVisible");
}

// Source: tests/AcDream.Plugins.MossTank.Tests/MossTankPanelTests.UbMainTab.cs :: EveryToolButtonOnTheUbPageBindsBothItsCaptionAndItsColour
#[test]
fn every_tool_button_on_the_ub_page_binds_its_caption_and_its_colour() {
    let document = document("mosstank.xml");
    let group = page(document.root_element(), "UbVisible");
    let buttons: Vec<_> = named(group, "button").collect();
    // Eleven tool and page buttons (the sharing switch is MossTank's
    // HelpNetworkPeers now, on the Vitals tab), and the key looter's and
    // the item giver's three each.
    assert_eq!(buttons.len(), 17);
    let rows = [
        "{SetUbLooterKey}",
        "{SetUbLooterChest}",
        "{ToggleUbLooter}",
        "{SetUbGiveItem}",
        "{SetUbGiveReceiver}",
        "{ToggleUbGive}",
    ];
    for action in rows {
        assert_eq!(
            buttons
                .iter()
                .filter(|button| attr(**button, "onclick") == Some(action))
                .count(),
            1,
            "{action}"
        );
    }
    let tools: Vec<_> = buttons
        .iter()
        .filter(|button| text(**button).starts_with('{'))
        .filter(|button| !attr(**button, "onclick").is_some_and(|action| rows.contains(&action)))
        .collect();
    assert_eq!(tools.len(), 9);
    for button in tools {
        assert!(attr(*button, "color").is_some_and(|c| c.starts_with('{')));
        assert!(attr(*button, "onclick").is_some_and(|c| c.starts_with("{Toggle")));
        assert!(attr(*button, "tooltip").is_some_and(|t| !t.trim().is_empty()));
    }
    for exit in ["{ShowUbSettings}", "{ShowTinker}"] {
        assert_eq!(
            buttons
                .iter()
                .filter(|button| attr(**button, "onclick") == Some(exit))
                .count(),
            1,
            "{exit}"
        );
    }
}

/// The one descendant of `parent` that is a `tag` whose `attribute` reads
/// `value`.
fn only<'a, 'i>(
    parent: Node<'a, 'i>,
    tag: &'static str,
    attribute: &str,
    value: &str,
) -> Node<'a, 'i> {
    let found: Vec<_> = descendants_named(parent, tag)
        .filter(|node| attr(*node, attribute) == Some(value))
        .collect();
    assert_eq!(found.len(), 1, "<{tag} {attribute}=\"{value}\">");
    found[0]
}

/// The kind the plugin registers for the binding an attribute names.
fn bound(
    kinds: &[(String, TypedBindingKind)],
    node: Node<'_, '_>,
    attribute: &str,
) -> TypedBindingKind {
    let expression =
        attr(node, attribute).unwrap_or_else(|| panic!("<{}> has no {attribute}", name(node)));
    kind(kinds, binding_name(expression))
}

/// The Consumables page carries the Comps HUD's box between its two lists:
/// Show HUD as a checkbox over the shared switch, the layout as a
/// two-button bar (Column, Line) showing the current one, Edit items, and a
/// one-line summary the window cuts to fit; Add to HUD stands beside
/// Remove, on the same row and anchored to the same edge.
#[test]
fn the_consumables_page_has_the_comps_hud_box_and_add_to_hud() {
    let document = document("mosstank.xml");
    let kinds = kinds("mosstank.xml");
    let group = page(document.root_element(), "ConsumablesVisible");

    let show = only(group, "checkbox", "text", "Show HUD");
    assert_eq!(bound(&kinds, show, "checked"), TypedBindingKind::Bool);
    assert_eq!(
        bound(&kinds, show, "onchange"),
        TypedBindingKind::BoolAction
    );
    let box_group = show.parent_element().unwrap();
    assert_eq!(name(box_group), "group");
    assert!(attr(box_group, "border").is_some() && attr(box_group, "background").is_some());

    let layout = only(group, "radio", "items", "Column|Line");
    assert_eq!(attr(layout, "style"), Some("segmented"));
    assert_eq!(attr(layout, "orientation"), Some("horizontal"));
    assert_eq!(bound(&kinds, layout, "selected"), TypedBindingKind::Int);
    assert_eq!(
        bound(&kinds, layout, "onchange"),
        TypedBindingKind::IntAction
    );
    assert_eq!(layout.parent_element(), Some(box_group));

    let edit = only(group, "button", "text", "Edit items...");
    assert_eq!(bound(&kinds, edit, "onclick"), TypedBindingKind::Action);
    assert_eq!(edit.parent_element(), Some(box_group));

    let summary = only(group, "label", "text", "{CompsHudSummary}");
    let line = summary.parent_element().unwrap();
    assert_eq!(
        attr(line, "layout"),
        Some("row"),
        "the summary is cut to fit"
    );
    assert_eq!(line.parent_element(), Some(box_group));
    assert_eq!(attr(summary, "grow"), Some("1"));

    // Between the consumables list and the excluded scarabs.
    let lists: Vec<_> = named(group, "list").collect();
    let (consumables, scarabs) = (lists[0], lists[1]);
    assert!(number(box_group, "x") >= number(consumables, "x") + number(consumables, "w"));
    assert!(number(box_group, "x") + number(box_group, "w") <= number(scarabs, "x"));

    let remove = only(group, "button", "onclick", "{RemoveSelectedConsumable}");
    let add = only(group, "button", "text", "Add to HUD");
    assert_eq!(bound(&kinds, add, "onclick"), TypedBindingKind::Action);
    assert_eq!(number(add, "y"), number(remove, "y"));
    assert_eq!(number(add, "h"), number(remove, "h"));
    assert!(number(add, "x") >= number(remove, "x") + number(remove, "w"));
    assert_eq!(attr(add, "anchor"), attr(remove, "anchor"));
    assert!(attr(add, "tooltip").is_some_and(|tooltip| !tooltip.trim().is_empty()));
}

/// The Edit items window: on the left what the character carries, a
/// search and a kind filter over it, each row a tick box, the icon, the
/// name and the count, and a button for the item selected in the game; on
/// the right the HUD's list (icon, name, warn level), the selected item's
/// warn level as a number, and Move up, Move down, Remove and Close. Its
/// visibility is bound.
#[test]
fn the_edit_items_window_lists_what_is_carried_and_what_the_hud_counts() {
    let file = "mosstank-comps-hud.xml";
    let document = document(file);
    let kinds = kinds(file);
    let root = document.root_element();
    assert_eq!(attr(root, "theme"), Some("plugin"));
    assert_eq!(bound(&kinds, root, "visible"), TypedBindingKind::Bool);

    let lists: Vec<_> = named(root, "list").collect();
    assert_eq!(lists.len(), 2);
    let (carried, hud) = (lists[0], lists[1]);
    assert!(number(carried, "x") + number(carried, "w") <= number(hud, "x"));

    let columns: Vec<_> = named(carried, "column").collect();
    let types: Vec<_> = columns
        .iter()
        .map(|column| attr(*column, "type").unwrap())
        .collect();
    assert_eq!(types, ["checkbox", "icon", "text", "text"]);
    assert_eq!(
        bound(&kinds, columns[0], "values"),
        TypedBindingKind::BoolList
    );
    assert_eq!(
        bound(&kinds, columns[0], "onchange"),
        TypedBindingKind::IntAction
    );
    assert_eq!(
        bound(&kinds, columns[1], "values"),
        TypedBindingKind::UintList
    );
    // An object id: the composed icon, with its underlay and overlay.
    assert_eq!(attr(columns[1], "iconkind"), Some("item"));
    assert_eq!(attr(columns[2], "items"), Some("{CompsHudCarriedNames}"));
    assert_eq!(attr(columns[3], "items"), Some("{CompsHudCarriedCounts}"));

    // Each list's heading is bound: it says when the list is empty.
    for (heading, list) in [
        ("{CompsHudCarriedHeading}", carried),
        ("{CompsHudRowsHeading}", hud),
    ] {
        let label = only(root, "label", "text", heading);
        assert_eq!(bound(&kinds, label, "text"), TypedBindingKind::Text);
        assert_eq!(number(label, "x"), number(list, "x"), "{heading}");
        assert!(number(label, "y") < number(list, "y"), "{heading}");
    }

    let search = only(root, "field", "text", "{CompsHudSearch}");
    assert_eq!(
        bound(&kinds, search, "onchange"),
        TypedBindingKind::TextAction
    );
    let filter = only(root, "menu", "items", "{CompsHudKindNames}");
    assert_eq!(bound(&kinds, filter, "selected"), TypedBindingKind::Text);
    let add = only(root, "button", "text", "Add selected item");
    assert_eq!(bound(&kinds, add, "onclick"), TypedBindingKind::Action);

    let columns: Vec<_> = named(hud, "column").collect();
    let types: Vec<_> = columns
        .iter()
        .map(|column| attr(*column, "type").unwrap())
        .collect();
    assert_eq!(types, ["icon", "text", "text"]);
    assert_eq!(attr(columns[0], "iconkind"), Some("item"));
    assert_eq!(attr(columns[1], "items"), Some("{CompsHudRowNames}"));
    assert_eq!(attr(columns[2], "items"), Some("{CompsHudRowWarns}"));
    assert_eq!(bound(&kinds, hud, "selected"), TypedBindingKind::Int);

    let warn = only(root, "number", "value", "{CompsHudSelectedWarn}");
    assert_eq!(bound(&kinds, warn, "value"), TypedBindingKind::Int);
    assert_eq!(bound(&kinds, warn, "onchange"), TypedBindingKind::IntAction);
    assert_eq!(attr(warn, "min"), Some("0"));
    for caption in ["Move up", "Move down", "Remove", "Close"] {
        let button = only(root, "button", "text", caption);
        assert_eq!(bound(&kinds, button, "onclick"), TypedBindingKind::Action);
        assert!(number(button, "x") >= number(hud, "x"), "{caption}");
        assert!(attr(button, "tooltip").is_some(), "{caption}");
    }
    let overlaps = sibling_overlaps(root);
    assert!(overlaps.is_empty(), "{overlaps:#?}");
}

/// The delegate check knows the newer controls' handlers: a checkbox hands
/// over a bool, a radio bar and a number field an int.
#[test]
fn the_delegate_check_knows_checkboxes_radio_bars_and_numbers() {
    let markup = r#"<panel w="100" h="100"><checkbox x="0" y="0" w="50" h="20" checked="{On}" onchange="{SetOn}" /><radio x="0" y="20" w="50" h="20" items="a|b" selected="{Pick}" onchange="{SetPick}" /><number x="0" y="40" w="50" h="20" value="{Count}" onchange="{SetCount}" /></panel>"#;
    let kinds = schema::bindings(markup).unwrap();
    assert_eq!(kind(&kinds, "SetOn"), TypedBindingKind::BoolAction);
    assert_eq!(kind(&kinds, "SetPick"), TypedBindingKind::IntAction);
    assert_eq!(kind(&kinds, "Count"), TypedBindingKind::Int);
    let document = Document::parse(markup).unwrap();
    let problems: Vec<String> = document
        .root_element()
        .descendants()
        .filter(Node::is_element)
        .flat_map(|node| delegate_shape_mismatches(node, &kinds))
        .collect();
    assert!(problems.is_empty(), "{problems:#?}");

    let wrong = vec![
        ("On".to_owned(), TypedBindingKind::Bool),
        ("SetOn".to_owned(), TypedBindingKind::Action),
    ];
    let checkbox = descendants_named(document.root_element(), "checkbox")
        .next()
        .unwrap();
    assert_eq!(delegate_shape_mismatches(checkbox, &wrong).len(), 1);
}

// The Inventory window's number columns (Count, Wield, OD, Value) are right-aligned
// (plugin API 1.10), the other text columns left.
#[test]
fn the_inventory_windows_number_columns_are_right_aligned() {
    let document = document("mosstank-inventory.xml");
    let columns: Vec<_> = document
        .descendants()
        .filter(|node| node.has_tag_name("column"))
        .map(|node| (attr(node, "items"), attr(node, "align")))
        .collect();
    for (items, align) in columns {
        let wanted = matches!(
            items,
            Some(
                "{MagInventoryRowCounts}"
                    | "{MagInventoryRowWields}"
                    | "{MagInventoryRowOds}"
                    | "{MagInventoryRowValues}"
            )
        )
        .then_some("right");
        assert_eq!(align, wanted, "{items:?}");
    }
}

// The Inventory window's headings are its list's own captions: the client
// draws each over its column and aligns it as the column's cells (Count,
// Wield, OD and Value to the right). Labels above the list sat over a layout the client did not
// draw: it gives the last column the room left as well, so a `*` Name column
// before it shared that room and the Count and Where columns moved left from
// under their labels.
#[test]
fn the_inventory_windows_headings_are_its_lists_own_captions() {
    let document = document("mosstank-inventory.xml");
    let root = document.root_element();
    let list = descendants_named(root, "list").next().unwrap();
    assert_eq!(attr(list, "header"), Some("true"));
    let columns: Vec<_> = named(list, "column").collect();
    let captions: Vec<_> = columns
        .iter()
        .map(|column| attr(*column, "header"))
        .collect();
    assert_eq!(
        captions,
        [
            None,
            Some("Character"),
            Some("Name"),
            Some("Count"),
            Some("Slot"),
            Some("Wield"),
            Some("OD"),
            Some("Value"),
            Some("Where")
        ]
    );
    for label in descendants_named(root, "label") {
        assert!(
            ![
                "Character",
                "Name",
                "Count",
                "Slot",
                "Wield",
                "Value",
                "Where"
            ]
            .contains(&text(label)),
            "a heading label is left: {}",
            text(label)
        );
    }
    // Only the last column takes the room left, and that room is its width.
    let (last, fixed) = columns.split_last().unwrap();
    assert!(
        fixed
            .iter()
            .all(|column| attr(*column, "width").is_some_and(|width| width != "*"))
    );
    let room = number(list, "w") - fixed.iter().map(|c| number(*c, "width")).sum::<f32>();
    assert!(
        (room - number(*last, "width")).abs() < f32::EPSILON,
        "{room}"
    );
}

// The Mag pages' widths are Mag-Tools', made for a font of about 6 px a
// character. The client's list font (the interface font, 0x40000000) is
// wider, and live the Combat page read `Dmg Rcvc`, `Typele:` and `A.Surge`,
// Inv. Items `MMD/h ~5n` and `Platinum S`, Mana `Greater Amuli Shadow (`.
// A cell's text sits 3 px in from both edges of its column (a right-aligned
// one stops 3 px short of the right), so a column needs its widest fixed
// text's advance and 6 px. The advances are the sums of that font's glyph
// advances; the item names are the widest the live run showed (a name can
// always be longer, and is then cut, as Mag-Tools cut it).
#[test]
fn the_mag_pages_columns_fit_their_texts_in_the_clients_font() {
    const CELL_PADDING: f32 = 3.0;
    let document = document("mosstank.xml");
    for (items, text, advance) in [
        // Combat: the received column's heading, the damage kinds, the
        // attack labels.
        ("{MagCombatReceived}", "Dmg Rcvd", 55.0),
        ("{MagCombatDetailNames}", "Typeless", 45.0),
        ("{MagCombatDetailLabels}", "A.Surges", 47.0),
        // Inv. Items: the headings, and the widest tracked name seen.
        ("{MagInvItemsNames}", "Handy Healing Kit", 94.0),
        ("{MagInvItemsCounts}", "Count", 30.0),
        ("{MagInvItemsFiveMinutes}", "MMD/h ~5m", 66.0),
        ("{MagInvItemsHour}", "MMD/h ~1h", 63.0),
        // Mana: the widest worn item seen, and a five-figure mana pair.
        ("{MagManaNames}", "Greater Amuli Shadow Coat", 142.0),
        ("{MagManaAmounts}", "15000 / 15000", 72.0),
    ] {
        let column = descendants_named(document.root_element(), "column")
            .find(|column| attr(*column, "items") == Some(items))
            .unwrap();
        let width = number(column, "width");
        assert!(
            width >= advance + 2.0 * CELL_PADDING,
            "{text}: {width} px holds {} px of text",
            width - 2.0 * CELL_PADDING
        );
    }
}

// A widened list still gives its last column (which takes the room left)
// its authored width, with the scrollbar shown.
#[test]
fn the_mag_pages_lists_leave_their_last_column_its_width() {
    const SCROLLBAR: f32 = 16.0;
    let document = document("mosstank.xml");
    for first in ["{MagManaIcons}", "{MagInvItemsIcons}", "{MagCombatMarks}"] {
        let list = descendants_named(document.root_element(), "list")
            .find(|list| {
                named(*list, "column").any(|column| {
                    attr(column, "values") == Some(first) || attr(column, "items") == Some(first)
                })
            })
            .unwrap();
        let columns: Vec<_> = named(list, "column").collect();
        let (last, fixed) = columns.split_last().unwrap();
        let room =
            number(list, "w") - SCROLLBAR - fixed.iter().map(|c| number(*c, "width")).sum::<f32>();
        assert!(room >= number(*last, "width"), "{first}: {room}");
    }
}

// A click on an Inventory heading sorts by its column (the client's own
// sort: ascending, descending, then none; the rows it reports stay the
// plugin's). Text columns sort as text; Count as numbers, by its cells;
// Wield, OD and Value as numbers, by keys (their cells are blank for none,
// and Value's digits are grouped).
// The icon column does not sort.
#[test]
fn every_inventory_heading_sorts_its_column() {
    let document = document("mosstank-inventory.xml");
    let list = descendants_named(document.root_element(), "list")
        .next()
        .unwrap();
    let sorts: Vec<_> = named(list, "column")
        .map(|column| (attr(column, "sort"), attr(column, "sortkeys")))
        .collect();
    assert_eq!(
        sorts,
        [
            (None, None),
            (Some("text"), None),
            (Some("text"), None),
            (Some("number"), None),
            (Some("text"), None),
            (Some("number"), Some("{MagInventoryRowWieldKeys}")),
            (Some("number"), Some("{MagInventoryRowOdKeys}")),
            (Some("number"), Some("{MagInventoryRowValueKeys}")),
            (Some("text"), None),
        ]
    );
    // The keys are text lists, which the client parses for a number sort.
    let kinds = kinds("mosstank-inventory.xml");
    for keys in [
        "MagInventoryRowWieldKeys",
        "MagInventoryRowOdKeys",
        "MagInventoryRowValueKeys",
    ] {
        assert_eq!(kind(&kinds, keys), TypedBindingKind::TextList, "{keys}");
    }
}

// The Inventory columns fit their texts in the client's list font
// (0x40000000; the sums of its glyph advances, from `actool dat font
// 40000000`): the cell's text and 3 px on both sides; a sortable column's
// heading also leaves 12 px for the sort arrow beside its caption. A name
// can always be longer, and is then cut.
#[test]
fn the_inventory_columns_fit_their_texts_in_the_clients_font() {
    const CELL_PADDING: f32 = 3.0;
    const SORT_ARROW: f32 = 12.0;
    const SCROLLBAR: f32 = 16.0;
    let document = document("mosstank-inventory.xml");
    let width_of = |items: &str| {
        descendants_named(document.root_element(), "column")
            .find(|column| attr(*column, "items") == Some(items))
            .map(|column| number(column, "width"))
            .unwrap()
    };
    for (items, cell, advance, caption) in [
        // A long character name; the caption `Character`.
        ("{MagInventoryRowCharacters}", "Window Tester", 77.0, 47.0),
        // A material and the Mana page's widest worn item; `Name`.
        (
            "{MagInventoryRowNames}",
            "Satin Greater Amuli Shadow Coat",
            170.0,
            29.0,
        ),
        // Sleeves that are not loot armor keep both slots; `Slot`.
        (
            "{MagInventoryRowSlots}",
            "Upper Arms, Lower Arms",
            132.0,
            20.0,
        ),
        // A stack of five figures (not grouped); `Count`.
        ("{MagInventoryRowCounts}", "25000", 30.0, 30.0),
        // A three-digit level; `Wield`.
        ("{MagInventoryRowWields}", "275", 18.0, 29.0),
        // A two-digit OD; `OD` (9 px a letter).
        ("{MagInventoryRowOds}", "10", 12.0, 18.0),
        // A seven-figure value; `Value`.
        ("{MagInventoryRowValues}", "9,999,999", 48.0, 29.0),
    ] {
        let width = width_of(items);
        assert!(
            width >= advance + 2.0 * CELL_PADDING,
            "{cell}: {width} px holds {} px of text",
            width - 2.0 * CELL_PADDING
        );
        assert!(
            width >= caption + 2.0 * CELL_PADDING + SORT_ARROW,
            "{items}: its sorted caption does not fit"
        );
    }
    // Where is the last column, beside the scrollbar: `Side pack 12` (65)
    // and its caption (33) with the arrow.
    let room = width_of("{MagInventoryRowPlaces}") - SCROLLBAR;
    assert!(room >= 65.0 + 2.0 * CELL_PADDING, "{room}");
    assert!(room >= 33.0 + 2.0 * CELL_PADDING + SORT_ARROW, "{room}");
}

// The filters window opens to the right of the Inventory window, not over
// its rows.
#[test]
fn the_filters_window_opens_beside_the_inventory_window() {
    let inventory = document("mosstank-inventory.xml");
    let filters = document("mosstank-inventory-filters.xml");
    let (inventory, filters) = (inventory.root_element(), filters.root_element());
    assert!(!rectangles_overlap(inventory, filters));
    let right = number(inventory, "x") + number(inventory, "w");
    let x = number(filters, "x");
    assert!((right..=right + 8.0).contains(&x), "{x}");
}

// A click on a cantrip's or a character's name checks it as its box does;
// every tab's page has a Reset for that tab, and the Cantrips page counts
// the checked and can list only them.
#[test]
fn the_filters_window_names_check_and_every_page_resets() {
    let document = document("mosstank-inventory-filters.xml");
    let root = document.root_element();
    for (items, toggle) in [
        ("{MagFilterCantripNames}", "{ToggleMagFilterCantrip}"),
        ("{MagFilterCharacterNames}", "{ToggleMagFilterCharacter}"),
    ] {
        let column = descendants_named(root, "column")
            .find(|column| attr(*column, "items") == Some(items))
            .unwrap();
        assert_eq!(attr(column, "onclick"), Some(toggle), "{items}");
    }
    let shown = page(root, "MagFiltersShown");
    for key in ["Item", "Cantrips", "Ratings", "Set", "Reqs", "Characters"] {
        let page = page(shown, &format!("MagFilters{key}Visible"));
        let resets: Vec<_> = named(page, "button")
            .filter(|button| attr(*button, "onclick") == Some("{ResetMagFiltersTab}"))
            .collect();
        assert_eq!(resets.len(), 1, "{key}");
        assert_eq!(text(resets[0]), "Reset", "{key}");
    }
    let cantrips = page(shown, "MagFiltersCantripsVisible");
    assert!(named(cantrips, "label").any(|label| text(label) == "{MagFilterCantripCheckedText}"));
    assert!(named(cantrips, "checkbox").any(|checkbox| {
        attr(checkbox, "checked") == Some("{MagFilterCantripCheckedOnly}")
            && text(checkbox) == "Checked only"
    }));
}

// The filters window: six tabs, a page each under the tab row, every page
// inside the group shown while the client shows the window.
#[test]
fn the_filters_window_has_six_tabs_and_a_page_each() {
    let document = document("mosstank-inventory-filters.xml");
    let shown = page(document.root_element(), "MagFiltersShown");
    let tabs: Vec<&str> = named(shown, "tab").map(text).collect();
    assert_eq!(
        tabs,
        [
            "Item",
            "Cantrips",
            "Ratings",
            "Set",
            "Reqs & value",
            "Characters"
        ]
    );
    for key in ["Item", "Cantrips", "Ratings", "Set", "Reqs", "Characters"] {
        let page = page(shown, &format!("MagFilters{key}Visible"));
        assert_eq!(number(page, "y"), 22.0, "{key}");
        assert_eq!(number(page, "w"), number(shown, "w"), "{key}");
    }
}

// The Cantrips tab's list: a box, the name and the tier; the groups are
// heading rows of their own, not a column. A list cell cannot be a menu
// (its columns are text, check, checkbox, icon and button), so the tier is
// a button that steps it. The name fits the longest (Magic Item Tinkering
// Expertise, 158 px) and the widest heading (— Wards & Banes —, 107), the
// tier Legendary (54) beside the scrollbar.
#[test]
fn the_cantrips_list_has_a_box_a_name_and_a_tier_button() {
    const CELL_PADDING: f32 = 3.0;
    const SCROLLBAR: f32 = 16.0;
    let document = document("mosstank-inventory-filters.xml");
    let list = descendants_named(document.root_element(), "list")
        .find(|list| {
            named(*list, "column")
                .any(|column| attr(column, "items") == Some("{MagFilterCantripNames}"))
        })
        .unwrap();
    let columns: Vec<_> = named(list, "column")
        .map(|column| (attr(column, "type").unwrap(), number(column, "width")))
        .collect();
    assert_eq!(
        columns.iter().map(|(kind, _)| *kind).collect::<Vec<_>>(),
        ["checkbox", "text", "button"]
    );
    assert!(columns[1].1 >= 158.0 + 2.0 * CELL_PADDING);
    assert!(columns[1].1 >= 107.0 + 2.0 * CELL_PADDING);
    assert!(columns[2].1 - SCROLLBAR >= 54.0 + 2.0 * CELL_PADDING);
    let sum: f32 = columns.iter().map(|(_, width)| width).sum();
    assert!((sum - number(list, "w")).abs() < f32::EPSILON, "{sum}");
}

// Every per-item control of the filters window names its item as the shell
// reads it (a slot, a weapon kind, a rating or a requirement by its
// variant, and the Weapon OD field), each once.
#[test]
fn the_filters_windows_per_item_controls_cover_every_item() {
    use mosstank_mag::inventory_filter::window::Req;
    use mosstank_mag::inventory_filter::{Rating, Slot, WeaponKind};
    let document = document("mosstank-inventory-filters.xml");
    let bound: Vec<&str> = document
        .descendants()
        .filter_map(|node| attr(node, "checked").or_else(|| attr(node, "text")))
        .collect();
    let mut wanted: Vec<String> = Vec::new();
    wanted.extend(
        Slot::ALL
            .iter()
            .map(|item| format!("{{MagFilterSlot{item:?}}}")),
    );
    wanted.extend(
        WeaponKind::ALL
            .iter()
            .map(|item| format!("{{MagFilterWeapon{item:?}}}")),
    );
    wanted.extend(
        Rating::ALL
            .iter()
            .map(|item| format!("{{MagFilterRating{item:?}}}")),
    );
    wanted.extend(
        Req::ALL
            .iter()
            .map(|item| format!("{{MagFilterReq{item:?}}}")),
    );
    // The Ratings tab's Weapon OD field.
    wanted.push("{MagFilterOd}".to_owned());
    for name in wanted {
        assert_eq!(
            bound.iter().filter(|used| **used == name).count(),
            1,
            "{name}"
        );
    }
}

// The Inventory window's Filters... button toggles the filters window, and
// its Refresh reads the saved inventories again; the filters window has the
// client's title bar (with its close button) and a Close of its own.
#[test]
fn the_filters_window_opens_and_closes_and_the_inventory_refreshes() {
    let inventory = document("mosstank-inventory.xml");
    let buttons: Vec<_> = descendants_named(inventory.root_element(), "button")
        .map(|button| (text(button), attr(button, "onclick")))
        .collect();
    assert!(buttons.contains(&("Filters...", Some("{ToggleMagInventoryFilters}"))));
    assert!(buttons.contains(&("Refresh", Some("{RefreshMagInventory}"))));
    let filters = document("mosstank-inventory-filters.xml");
    let root = filters.root_element();
    assert_eq!(attr(root, "titlebar"), Some("true"));
    let shown = page(root, "MagFiltersShown");
    let close: Vec<_> = named(shown, "button")
        .filter(|button| attr(*button, "onclick") == Some("{CloseMagInventoryFilters}"))
        .collect();
    assert_eq!(close.len(), 1);
    assert_eq!(text(close[0]), "Close");
}

// The Monsters page keeps its grid and gains one button, in the free space
// beside Add Sel.
#[test]
fn the_monsters_page_has_a_button_for_the_monster_rules_window() {
    let document = document("mosstank.xml");
    let group = page(document.root_element(), "MonstersVisible");
    let button = only(group, "button", "onclick", "{OpenMonsterRules}");
    assert_eq!(text(button), "Open editor");
    let add_selected = only(group, "button", "text", "Add Sel");
    for edge in ["y", "h", "anchor"] {
        assert_eq!(attr(button, edge), attr(add_selected, edge), "{edge}");
    }
    assert!(number(button, "x") >= number(add_selected, "x") + number(add_selected, "w"));
}

// The box of the Monster Rules window: Enter, Up and Down reach the plugin,
// and the grey text lies under the field's transparent background, at the
// field's own place and its 4 px text inset.
#[test]
fn the_monster_rules_box_shows_the_grey_text_under_the_field() {
    let document = document("mosstank-monster-rules.xml");
    let field = descendants_named(document.root_element(), "field")
        .next()
        .unwrap();
    for (attribute, handler) in [
        ("onchange", "{SetMonsterRulesDraft}"),
        ("onsubmit", "{SubmitMonsterRulesDraft}"),
        ("onup", "{PreviousMonsterSuggestion}"),
        ("ondown", "{NextMonsterSuggestion}"),
        ("background", "#00000000"),
    ] {
        assert_eq!(attr(field, attribute), Some(handler));
    }
    let well = field.parent_element().unwrap();
    let box_ = well.parent_element().unwrap();
    let layers: Vec<_> = elements(box_).collect();
    assert_eq!(layers.len(), 2);
    assert_eq!(layers[1], well, "the field is drawn over the grey text");
    let under = layers[0];
    assert_eq!(
        text(elements(under).next().unwrap()),
        "{MonsterRulesGhostText}"
    );
    assert_eq!(attr(under, "padding"), Some("0 4"));
    for edge in ["x", "y"] {
        assert_eq!(
            number(under, edge),
            number(well, edge) + number(field, edge)
        );
    }
    for size in ["w", "h"] {
        assert_eq!(number(under, size), number(field, size));
    }
}

// Every rule control is a switch or a menu with a label, in two columns
// that line up, and everything shown can be named by its tooltip.
#[test]
fn the_monster_rules_controls_line_up_and_have_tooltips() {
    let document = document("mosstank-monster-rules.xml");
    let root = document.root_element();
    let switches: Vec<_> = descendants_named(root, "toggle").collect();
    assert_eq!(switches.len(), 14);
    let mut lefts: Vec<f32> = switches.iter().map(|toggle| number(*toggle, "x")).collect();
    lefts.sort_by(f32::total_cmp);
    lefts.dedup();
    assert_eq!(lefts.len(), 3, "three columns of switches");
    let details = switches[0].parent_element().unwrap();
    let menus: Vec<_> = named(details, "menu")
        .filter(|menu| attr(*menu, "selected") != Some("{MonsterRulePriority}"))
        .collect();
    assert_eq!(menus.len(), 5);
    for menu in &menus {
        assert_eq!(number(*menu, "x"), number(menus[0], "x"));
        assert_eq!(number(*menu, "w"), number(menus[0], "w"));
        let label = named(details, "group").find(|row| {
            number(*row, "y") == number(*menu, "y") && number(*row, "h") == number(*menu, "h")
        });
        assert!(
            label.is_some(),
            "{:?} has no label",
            attr(*menu, "selected")
        );
    }
    for control in root
        .descendants()
        .filter(|node| ["toggle", "menu", "button", "field", "list"].contains(&name(*node)))
    {
        assert!(
            attr(control, "tooltip").is_some_and(|tooltip| !tooltip.trim().is_empty()),
            "<{}> {:?}",
            name(control),
            text(control)
        );
    }
}

// The four buttons fill the width under the list, each off while it cannot
// act. The client shows no tooltip for a control that is off, so behind each
// lies a label of its size with the same tooltip. It never says which rule a
// right click was on, so there is no menu.
#[test]
fn the_monster_rules_list_has_its_buttons_under_it() {
    let document = document("mosstank-monster-rules.xml");
    let root = document.root_element();
    assert_eq!(descendants_named(root, "contextmenu").count(), 0);
    let list = only(root, "list", "onchange", "{SelectMonsterRulesRow}");
    let captions = ["Delete", "Undo delete", "Move up", "Move down"];
    let buttons = captions.map(|caption| only(root, "button", "text", caption));
    let front = buttons[0].parent_element().unwrap();
    let hint = attr(buttons[0], "tooltip").unwrap();
    let back = only(root, "label", "tooltip", hint)
        .parent_element()
        .unwrap();
    assert!(back.next_siblings().any(|row| row == front), "drawn behind");
    for row in [back, front] {
        assert_eq!(number(row, "x"), number(list, "x"));
        assert_eq!(number(row, "w"), number(list, "w"));
        assert_eq!(
            number(row, "y"),
            number(list, "y") + number(list, "h") + 8.0
        );
        assert_eq!(attr(row, "anchor"), Some("left bottom"));
    }
    let gap = number(back, "gap");
    let mut left = 0.0;
    for (button, label) in buttons.into_iter().zip(named(back, "label")) {
        let caption = text(button);
        assert_eq!(number(button, "x"), left, "{caption}");
        left += number(button, "w") + gap;
        // The labels share the width the gaps leave in proportion.
        for (of_label, of_button) in [("grow", "w"), ("h", "h"), ("tooltip", "tooltip")] {
            assert_eq!(attr(label, of_label), attr(button, of_button), "{caption}");
        }
        for bound in ["enabled", "tooltip"] {
            assert!(attr(button, bound).unwrap().starts_with('{'), "{caption}");
        }
    }
    assert_eq!(left - gap, number(list, "w"));
}
