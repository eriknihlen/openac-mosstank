//! The bindings a window's markup names, each with the kind the attribute
//! it appears in takes: the C# panel declared them by its properties'
//! types, and the markup and those types agree, so the kinds can be read
//! back from where each name is used.
//!
//! The kinds are the typed ones: a checkbox's `onchange` hands over a
//! `bool`, a kind the first registration form has no name for.

use ac_plugin_abi::ui::TypedBindingKind;

/// `{Name}` → `Name`.
fn binding(value: &str) -> Option<&str> {
    let inner = value.strip_prefix('{')?.strip_suffix('}')?;
    (!inner.is_empty()).then_some(inner)
}

/// The kind a value attribute's binding takes on an element.
fn value_kind(
    element: &str,
    attribute: &str,
    column_type: Option<&str>,
) -> Option<TypedBindingKind> {
    use TypedBindingKind as K;
    Some(match (element, attribute) {
        (_, "text" | "tooltip" | "title") => K::Text,
        (_, "color" | "background" | "border" | "icon") => K::Uint,
        // A menu's entries, one flag each.
        ("contextmenu", "enabled") => K::BoolList,
        (_, "visible" | "enabled" | "checked") => K::Bool,
        ("tab", "selected") => K::Bool,
        ("list" | "radio", "selected") => K::Int,
        ("menu", "selected") => K::Text,
        ("slider", "value" | "min" | "max") => K::Float,
        ("number", "value") => K::Int,
        ("meter", "fill") => K::Float,
        ("log", "firstindex") => K::Int,
        (_, "items") => K::TextList,
        // Sort keys as text (the client parses them for `sort="number"`).
        ("column", "sortkeys") => K::TextList,
        (_, "colors" | "icons") => K::UintList,
        ("column", "values") => {
            if matches!(column_type, Some("check" | "checkbox")) {
                K::BoolList
            } else {
                K::UintList
            }
        }
        _ => return None,
    })
}

/// The kind a handler attribute's binding takes on an element.
fn handler_kind(element: &str, attribute: &str) -> Option<TypedBindingKind> {
    use TypedBindingKind as K;
    Some(match (element, attribute) {
        ("button" | "tab" | "toggle", "onclick") => K::Action,
        ("field", "onup" | "ondown") => K::Action,
        ("field", "onchange" | "onsubmit" | "onblur") => K::TextAction,
        ("menu", "onchange") => K::TextAction,
        ("slider", "onchange") => K::FloatAction,
        ("checkbox", "onchange") => K::BoolAction,
        ("list" | "radio" | "number", "onchange") => K::IntAction,
        // The row under a right click.
        ("list", "onrightclick") => K::IntAction,
        ("column", "onclick" | "onchange") => K::IntAction,
        // The entry picked, and the list's row the menu opens on.
        ("contextmenu", "onselect" | "onopen") => K::IntAction,
        _ => return None,
    })
}

/// Every binding the markup names, in first-use order, with its kind.
///
/// # Errors
/// The markup is not XML, a binding sits in an attribute that takes none,
/// or one name is used as two kinds.
pub fn bindings(markup: &str) -> Result<Vec<(String, TypedBindingKind)>, String> {
    let document = roxmltree::Document::parse(markup).map_err(|error| error.to_string())?;
    let mut found: Vec<(String, TypedBindingKind)> = Vec::new();
    for node in document.descendants().filter(roxmltree::Node::is_element) {
        let element = node.tag_name().name();
        let column_type = node.attribute("type");
        for attribute in node.attributes() {
            let Some(name) = binding(attribute.value()) else {
                continue;
            };
            let kind = handler_kind(element, attribute.name())
                .or_else(|| value_kind(element, attribute.name(), column_type))
                .ok_or_else(|| {
                    format!(
                        "<{element} {}=\"{}\"> takes no binding",
                        attribute.name(),
                        attribute.value()
                    )
                })?;
            match found.iter().find(|(seen, _)| seen == name) {
                Some((_, seen)) if *seen != kind => {
                    return Err(format!("{{{name}}} is used as {seen:?} and as {kind:?}"));
                }
                Some(_) => {}
                None => found.push((name.to_owned(), kind)),
            }
        }
    }
    Ok(found)
}

/// Every use of a value binding in the markup, with the `visible`
/// bindings of the elements it sits in (its own element's too, unless the
/// use is that `visible` itself): the use is drawn only while all of them
/// are true.
///
/// # Errors
/// The markup is not XML.
pub fn uses_with_visibility(markup: &str) -> Result<Vec<(String, Vec<String>)>, String> {
    let document = roxmltree::Document::parse(markup).map_err(|error| error.to_string())?;
    let mut uses = Vec::new();
    for node in document.descendants().filter(roxmltree::Node::is_element) {
        let element = node.tag_name().name();
        let column_type = node.attribute("type");
        let shown_by = |node: roxmltree::Node<'_, '_>| {
            node.attribute("visible")
                .and_then(binding)
                .map(str::to_owned)
        };
        let ancestors: Vec<String> = node.ancestors().skip(1).filter_map(shown_by).collect();
        for attribute in node.attributes() {
            let Some(name) = binding(attribute.value()) else {
                continue;
            };
            if value_kind(element, attribute.name(), column_type).is_none() {
                continue;
            }
            let mut conditions = ancestors.clone();
            if attribute.name() != "visible"
                && let Some(own) = shown_by(node)
            {
                conditions.push(own);
            }
            uses.push((name.to_owned(), conditions));
        }
    }
    Ok(uses)
}
