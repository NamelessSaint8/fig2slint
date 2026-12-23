use super::*;

pub(super) fn native(mapping: &Mapping) -> bool {
    use Control::*;
    matches!(
        mapping.control,
        TextInput | PasswordInput | Dropdown | Slider | Progress | List | Table | Tabs
    ) || (mapping.style == WidgetStyle::Native
        && matches!(
            mapping.control,
            Button | Navigation | Checkbox | Switch | Label
        ))
}

pub(super) fn emit(
    generator: &mut Generator<'_>,
    node: &Node,
    out: &mut Source,
    depth: usize,
    scope: &RenderScope<'_>,
    definition: bool,
) {
    use Control::*;
    let mapping = node.mapping.as_ref().unwrap();
    let id = if definition {
        "root.source-layer-id".into()
    } else {
        format!(
            "root.source-layer-id + {}",
            string(&format!("/{}", node.id))
        )
    };
    let label = mapping.label.clone().unwrap_or_else(|| {
        find_text(generator.design, node, 0)
            .map_or_else(|| node.name.clone(), |label| label.value.clone())
    });
    let label_expr = bound_label(generator.design, node, scope).unwrap_or_else(|| string(&label));
    let widget = format!("control-{}", short_hash(&node.id));
    let widget_type = match mapping.control {
        Button | Navigation if mapping.style == WidgetStyle::Native => "Button",
        Checkbox if mapping.style == WidgetStyle::Native => "CheckBox",
        Switch if mapping.style == WidgetStyle::Native => "Switch",
        TextInput | PasswordInput => "LineEdit",
        Dropdown => "ComboBox",
        Slider => "Slider",
        Progress => "ProgressIndicator",
        Label if native(mapping) => "Text",
        List => "StandardListView",
        Table => "StandardTableView",
        Tabs => "TabWidget",
        _ => "",
    };
    if mapping.style == WidgetStyle::Custom && native(mapping) {
        generator.warn(
            "control-style",
            Some(&node.id),
            "This control currently uses the standard Slint widget",
        );
    }
    if widget_type.is_empty() {
        match mapping.control {
            Button | Navigation | Checkbox | Radio | Switch => {
                custom(node, out, depth, definition, &id, &widget, &label_expr)
            }
            Dialog | Tooltip => {
                generator.warn("control-integration", Some(&node.id), "The designed overlay is exported as presentation; the application controls its placement and visibility");
            }
            _ => {}
        }
        return;
    }
    if widget_type != "Text" {
        out.import("std-widgets.slint", widget_type);
    }
    let interactive = !matches!(mapping.control, Label | Progress | List | Tabs);
    if definition {
        if interactive {
            out.line(depth, "in property <bool> control-enabled: true;");
        }
        if matches!(
            mapping.control,
            Button | Navigation | Checkbox | Switch | Label
        ) {
            out.line(
                depth,
                format!("in property <string> control-label: {label_expr};"),
            );
        }
        match mapping.control {
            Checkbox | Switch => out.line(
                depth,
                format!("in-out property <bool> control-checked <=> {widget}.checked;"),
            ),
            TextInput | PasswordInput => {
                out.line(
                    depth,
                    format!("in property <string> control-placeholder: {label_expr};"),
                );
                out.line(
                    depth,
                    format!("in-out property <string> control-text <=> {widget}.text;"),
                );
                out.line(depth, "callback accepted(string);");
            }
            Dropdown => {
                out.line(depth, "in property <[string]> control-options;");
                out.line(
                    depth,
                    format!("in-out property <int> control-index <=> {widget}.current-index;"),
                );
            }
            Slider => {
                out.line(depth, "in property <float> control-minimum: 0;");
                out.line(depth, "in property <float> control-maximum: 100;");
                out.line(
                    depth,
                    format!("in-out property <float> control-value <=> {widget}.value;"),
                );
            }
            Progress => out.line(depth, "in property <float> control-progress: 0;"),
            List => {
                out.line(depth, "in property <[StandardListViewItem]> control-items;");
                out.line(
                    depth,
                    format!("in-out property <int> control-index <=> {widget}.current-item;"),
                );
            }
            Table => {
                out.line(
                    depth,
                    "in property <[[StandardListViewItem]]> control-rows;",
                );
                out.line(depth, "in property <[TableColumn]> control-columns;");
                out.line(
                    depth,
                    format!("in-out property <int> control-index <=> {widget}.current-row;"),
                );
            }
            _ => {}
        }
    } else if matches!(mapping.control, Dropdown | List | Table) {
        generator.warn(
            "control-data",
            Some(&node.id),
            "Use a component definition to expose a model for this control",
        );
    }
    out.line(depth, format!("{widget} := {widget_type} {{"));
    let d = depth + 1;
    out.line(d, "width: 100%; height: 100%;");
    if interactive && definition {
        out.line(d, "enabled: root.control-enabled;");
    }
    let text = if definition {
        "root.control-label"
    } else {
        &label_expr
    };
    match mapping.control {
        Button | Navigation => {
            out.line(d, format!("text: {text};"));
            out.line(d, format!("clicked => {{ root.activated({id}); }}"));
        }
        Checkbox | Switch => {
            out.line(d, format!("text: {text};"));
            out.line(
                d,
                format!("toggled => {{ root.edited({id}, self.checked ? \"true\" : \"false\"); }}"),
            );
        }
        Label => {
            out.line(d, format!("text: {text};"));
            if let Some(t) = find_text(generator.design, node, 0) {
                out.line(
                    d,
                    format!(
                        "font-family: {}; font-size: {}; font-weight: {};",
                        string(&t.family),
                        px(t.size),
                        t.weight
                    ),
                );
            }
        }
        TextInput | PasswordInput => {
            let placeholder = if definition {
                "root.control-placeholder"
            } else {
                &label_expr
            };
            out.line(d, format!("placeholder-text: {placeholder};"));
            if mapping.control == PasswordInput {
                out.line(d, "input-type: password;");
            }
            out.line(
                d,
                format!("edited(value) => {{ root.edited({id}, value); }}"),
            );
            if definition {
                out.line(d, "accepted(value) => { root.accepted(value); }");
            }
        }
        Dropdown => {
            if definition {
                out.line(d, "model: root.control-options;");
            }
            out.line(
                d,
                format!("selected(value) => {{ root.edited({id}, value); }}"),
            );
        }
        Slider => {
            if definition {
                out.line(
                    d,
                    "minimum: root.control-minimum; maximum: root.control-maximum;",
                );
            }
            out.line(
                d,
                format!(r#"changed(value) => {{ root.edited({id}, "\{{value}}"); }}"#),
            );
        }
        Progress if definition => {
            out.line(d, "progress: root.control-progress;");
        }
        List => {
            if definition {
                out.line(d, "model: root.control-items;");
            }
            out.line(
                d,
                format!(r#"current-item-changed(index) => {{ root.edited({id}, "\{{index}}"); }}"#),
            );
        }
        Table => {
            if definition {
                out.line(d, "rows: root.control-rows; columns: root.control-columns;");
            }
            out.line(
                d,
                format!(r#"current-row-changed(index) => {{ root.edited({id}, "\{{index}}"); }}"#),
            );
        }
        Tabs => {
            let tabs: Vec<_> = node
                .children
                .iter()
                .map(|id| &generator.design.nodes[id])
                .filter(|n| n.visible && matches!(n.kind, Kind::Frame | Kind::Group))
                .collect();
            if tabs.is_empty() {
                generator.warn(
                    "tabs",
                    Some(&node.id),
                    "Add a named frame or group for each tab",
                );
            }
            for child in tabs {
                out.line(d, format!("Tab {{ title: {};", string(&child.name)));
                generator.element(child, out, d + 1, Placement::Root, scope);
                out.line(d, "}");
            }
        }
        _ => {}
    }
    out.line(depth, "}");
}

fn custom(
    node: &Node,
    out: &mut Source,
    depth: usize,
    definition: bool,
    id: &str,
    widget: &str,
    label: &str,
) {
    let control = node.mapping.as_ref().unwrap().control;
    let select = matches!(
        control,
        Control::Checkbox | Control::Switch | Control::Radio
    );
    let focus = format!("{widget}-focus");
    let enabled = if definition {
        "root.control-enabled"
    } else {
        "true"
    };
    let checked = if definition {
        "root.control-checked".into()
    } else {
        format!("{focus}.checked")
    };
    let role = match control {
        Control::Radio => "radio-button",
        Control::Checkbox | Control::Switch => "checkbox",
        _ => "button",
    };
    if definition {
        out.line(depth, "in property <bool> control-enabled: true;");
        out.line(depth, format!("forward-focus: {focus};"));
        if select {
            out.line(depth, "in-out property <bool> control-checked: false;");
        }
    }
    let action = if select {
        let next = if control == Control::Radio {
            "true".into()
        } else {
            format!("!{checked}")
        };
        format!("{checked} = {next}; root.edited({id}, {checked} ? \"true\" : \"false\");")
    } else {
        format!("root.activated({id});")
    };
    out.line(depth, format!("{focus} := FocusScope {{"));
    if select && !definition {
        out.line(depth + 1, "property <bool> checked: false;");
    }
    out.line(depth + 1, "width: 100%; height: 100%;");
    out.line(depth + 1, format!("enabled: {enabled}; accessible-role: {role}; accessible-label: {label}; accessible-enabled: {enabled};"));
    out.line(
        depth + 1,
        format!("accessible-action-default => {{ {action} }}"),
    );
    out.line(depth + 1, format!("key-pressed(event) => {{ if (event.text == Key.Return || event.text == \" \") {{ {action} return accept; }} return reject; }}"));
    out.line(depth + 1, format!("{widget} := TouchArea {{"));
    out.line(
        depth + 2,
        format!("enabled: {enabled}; width: 100%; height: 100%; mouse-cursor: pointer;"),
    );
    out.line(
        depth + 2,
        format!("clicked => {{ {focus}.focus(); {action} }}"),
    );
    out.line(depth + 1, "}");
    out.line(depth + 1, "Rectangle {");
    let selected = if select {
        format!("{checked} ? #285fe1 : ")
    } else {
        String::new()
    };
    out.line(depth + 2, "width: 100%; height: 100%;");
    out.line(depth + 2, format!("background: !{enabled} ? #88888833 : {widget}.pressed ? #00000033 : {widget}.has-hover ? #0000001a : #00000000;"));
    out.line(
        depth + 2,
        format!(
            "border-color: {focus}.has-focus ? #285fe1 : {selected}#00000000; border-width: 2px;"
        ),
    );
    out.line(depth + 1, "}");
    out.line(depth, "}");
}

fn find_text<'a>(design: &'a Design, node: &'a Node, depth: usize) -> Option<&'a Text> {
    if depth > MAX_DEPTH {
        return None;
    }
    node.text.as_ref().or_else(|| {
        node.children
            .iter()
            .find_map(|id| find_text(design, &design.nodes[id], depth + 1))
    })
}

fn bound_label(design: &Design, node: &Node, scope: &RenderScope<'_>) -> Option<String> {
    let key = node.text_property.as_ref().or_else(|| {
        node.children
            .iter()
            .find_map(|id| design.nodes[id].text_property.as_ref())
    })?;
    scope
        .properties
        .contains_key(key)
        .then(|| format!("root.{}", property(key)))
}
