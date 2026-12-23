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

pub(super) struct Writer<'a, 'design, 'scope> {
    generator: &'a mut Generator<'design>,
    out: &'a mut Source,
    depth: usize,
    scope: &'a RenderScope<'scope>,
}

impl<'a, 'design, 'scope> Writer<'a, 'design, 'scope> {
    pub(super) fn new(
        generator: &'a mut Generator<'design>,
        out: &'a mut Source,
        depth: usize,
        scope: &'a RenderScope<'scope>,
    ) -> Self {
        Self {
            generator,
            out,
            depth,
            scope,
        }
    }

    pub(super) fn emit(&mut self, node: &Node, definition: bool) {
        let mapping = node.mapping.as_ref().unwrap();
        let state = Widget::new(self.generator.design, node, self.scope, definition);
        if !native(mapping) {
            self.custom(node, &state);
            return;
        }
        if mapping.style == WidgetStyle::Custom {
            self.generator.warn(
                "control-style",
                Some(&node.id),
                "This control currently uses the standard Slint widget",
            );
        }
        self.standard(node, &state, widget_type(mapping));
    }

    fn custom(&mut self, node: &Node, state: &Widget) {
        use Control::*;
        match state.control {
            Button | Navigation | Checkbox | Radio | Switch => custom(self.out, self.depth, state),
            Dialog | Tooltip => self.generator.warn("control-integration", Some(&node.id),
                "The designed overlay is exported as presentation; the application controls its placement and visibility"),
            _ => {}
        }
    }

    fn standard(&mut self, node: &Node, state: &Widget, widget_type: &str) {
        let out = &mut *self.out;
        let depth = self.depth;
        let widget = &state.name;
        if widget_type != "Text" {
            out.import("std-widgets.slint", widget_type);
        }
        if state.definition {
            declare_properties(out, depth, state);
        } else if matches!(
            state.control,
            Control::Dropdown | Control::List | Control::Table
        ) {
            self.generator.warn(
                "control-data",
                Some(&node.id),
                "Use a component definition to expose a model for this control",
            );
        }
        out.line(depth, format!("{widget} := {widget_type} {{"));
        out.line(depth + 1, "width: 100%; height: 100%;");
        if state.interactive() && state.definition {
            out.line(depth + 1, "enabled: root.control-enabled;");
        }
        self.configure(node, state);
        self.out.line(depth, "}");
    }

    fn configure(&mut self, node: &Node, state: &Widget) {
        use Control::*;
        match state.control {
            Button | Navigation | Checkbox | Switch | Label => self.configure_label(node, state),
            TextInput | PasswordInput => self.configure_input(state),
            Tabs => self.configure_tabs(node),
            _ => self.configure_value(state),
        }
    }

    fn configure_label(&mut self, node: &Node, state: &Widget) {
        use Control::*;
        let id = &state.id;
        let depth = self.depth + 1;
        let text = if state.definition {
            "root.control-label"
        } else {
            &state.label
        };
        self.out.line(depth, format!("text: {text};"));
        match state.control {
            Button | Navigation => self
                .out
                .line(depth, format!("clicked => {{ root.activated({id}); }}")),
            Checkbox | Switch => self.out.line(
                depth,
                format!("toggled => {{ root.edited({id}, self.checked ? \"true\" : \"false\"); }}"),
            ),
            Label => self.label_font(node),
            _ => unreachable!(),
        }
    }

    fn label_font(&mut self, node: &Node) {
        if let Some(t) = find_text(self.generator.design, node, 0) {
            self.out.line(
                self.depth + 1,
                format!(
                    "font-family: {}; font-size: {}; font-weight: {};",
                    string(&t.family),
                    px(t.size),
                    t.weight
                ),
            );
        }
    }

    fn configure_input(&mut self, state: &Widget) {
        let id = &state.id;
        let depth = self.depth + 1;
        let placeholder = if state.definition {
            "root.control-placeholder"
        } else {
            &state.label
        };
        self.out
            .line(depth, format!("placeholder-text: {placeholder};"));
        if state.control == Control::PasswordInput {
            self.out.line(depth, "input-type: password;");
        }
        self.out.line(
            depth,
            format!("edited(value) => {{ root.edited({id}, value); }}"),
        );
        if state.definition {
            self.out
                .line(depth, "accepted(value) => { root.accepted(value); }");
        }
    }

    fn configure_value(&mut self, state: &Widget) {
        let Some(model) = model(state.control) else {
            return;
        };
        let depth = self.depth + 1;
        if state.definition {
            self.out.line(depth, model.binding);
        }
        if let Some((name, param, value)) = model.event {
            let id = &state.id;
            self.out.line(
                depth,
                format!("{name}({param}) => {{ root.edited({id}, {value}); }}"),
            );
        }
    }

    fn configure_tabs(&mut self, node: &Node) {
        let tabs: Vec<_> = node
            .children
            .iter()
            .map(|id| &self.generator.design.nodes[id])
            .filter(|n| n.visible && matches!(n.kind, Kind::Frame | Kind::Group))
            .collect();
        if tabs.is_empty() {
            self.generator.warn(
                "tabs",
                Some(&node.id),
                "Add a named frame or group for each tab",
            );
        }
        let depth = self.depth + 1;
        for child in tabs {
            self.out
                .line(depth, format!("Tab {{ title: {};", string(&child.name)));
            render::Writer::new(self.generator, self.out, depth + 1, self.scope)
                .element(child, Placement::Root);
            self.out.line(depth, "}");
        }
    }
}

struct Widget {
    control: Control,
    definition: bool,
    id: String,
    label: String,
    name: String,
}

impl Widget {
    fn new(design: &Design, node: &Node, scope: &RenderScope<'_>, definition: bool) -> Self {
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
            find_text(design, node, 0)
                .map_or_else(|| node.name.clone(), |label| label.value.clone())
        });
        let label_expr = bound_label(design, node, scope).unwrap_or_else(|| string(&label));
        let widget = format!("control-{}", short_hash(&node.id));
        Self {
            control: mapping.control,
            definition,
            id,
            label: label_expr,
            name: widget,
        }
    }

    fn interactive(&self) -> bool {
        !matches!(
            self.control,
            Control::Label | Control::Progress | Control::List | Control::Tabs
        )
    }
}

fn widget_type(mapping: &Mapping) -> &'static str {
    use Control::*;
    match mapping.control {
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
    }
}

fn declare_properties(out: &mut Source, depth: usize, state: &Widget) {
    use Control::*;
    if state.interactive() {
        out.line(depth, "in property <bool> control-enabled: true;");
    }
    if matches!(
        state.control,
        Button | Navigation | Checkbox | Switch | Label
    ) {
        out.line(
            depth,
            format!("in property <string> control-label: {};", state.label),
        );
    }
    for item in property_templates(state.control) {
        out.line(
            depth,
            item.replace("@widget", &state.name)
                .replace("@label", &state.label),
        );
    }
}

fn property_templates(control: Control) -> &'static [&'static str] {
    use Control::*;
    match control {
        Checkbox | Switch => &["in-out property <bool> control-checked <=> @widget.checked;"],
        TextInput | PasswordInput => &[
            "in property <string> control-placeholder: @label;",
            "in-out property <string> control-text <=> @widget.text;",
            "callback accepted(string);",
        ],
        Dropdown => &[
            "in property <[string]> control-options;",
            "in-out property <int> control-index <=> @widget.current-index;",
        ],
        Slider => &[
            "in property <float> control-minimum: 0;",
            "in property <float> control-maximum: 100;",
            "in-out property <float> control-value <=> @widget.value;",
        ],
        Progress => &["in property <float> control-progress: 0;"],
        List => &[
            "in property <[StandardListViewItem]> control-items;",
            "in-out property <int> control-index <=> @widget.current-item;",
        ],
        Table => &[
            "in property <[[StandardListViewItem]]> control-rows;",
            "in property <[TableColumn]> control-columns;",
            "in-out property <int> control-index <=> @widget.current-row;",
        ],
        _ => &[],
    }
}

struct Model {
    binding: &'static str,
    event: Option<(&'static str, &'static str, &'static str)>,
}

fn model(control: Control) -> Option<Model> {
    use Control::*;
    let (binding, event) = match control {
        Dropdown => (
            "model: root.control-options;",
            Some(("selected", "value", "value")),
        ),
        Slider => (
            "minimum: root.control-minimum; maximum: root.control-maximum;",
            Some(("changed", "value", r#""\{value}""#)),
        ),
        Progress => ("progress: root.control-progress;", None),
        List => (
            "model: root.control-items;",
            Some(("current-item-changed", "index", r#""\{index}""#)),
        ),
        Table => (
            "rows: root.control-rows; columns: root.control-columns;",
            Some(("current-row-changed", "index", r#""\{index}""#)),
        ),
        _ => return None,
    };
    Some(Model { binding, event })
}

struct CustomControl<'a> {
    widget: &'a Widget,
    focus: String,
    enabled: &'static str,
    checked: String,
    role: &'static str,
}

impl<'a> CustomControl<'a> {
    fn new(widget: &'a Widget) -> Self {
        let focus = format!("{}-focus", widget.name);
        let (enabled, checked) = if widget.definition {
            ("root.control-enabled", "root.control-checked".into())
        } else {
            ("true", format!("{focus}.checked"))
        };
        let role = match widget.control {
            Control::Radio => "radio-button",
            Control::Checkbox | Control::Switch => "checkbox",
            _ => "button",
        };
        Self {
            widget,
            focus,
            enabled,
            checked,
            role,
        }
    }

    fn selection(&self) -> bool {
        matches!(
            self.widget.control,
            Control::Checkbox | Control::Switch | Control::Radio
        )
    }

    fn action(&self) -> String {
        let id = &self.widget.id;
        let checked = &self.checked;
        let next = match self.widget.control {
            Control::Radio => "true".into(),
            Control::Checkbox | Control::Switch => format!("!{checked}"),
            _ => return format!("root.activated({id});"),
        };
        format!("{checked} = {next}; root.edited({id}, {checked} ? \"true\" : \"false\");")
    }

    fn declare(&self, out: &mut Source, depth: usize) {
        out.line(depth, "in property <bool> control-enabled: true;");
        out.line(depth, format!("forward-focus: {};", self.focus));
        if self.selection() {
            out.line(depth, "in-out property <bool> control-checked: false;");
        }
    }

    fn behavior(&self, out: &mut Source, depth: usize) {
        let Self {
            widget,
            focus,
            enabled,
            role,
            ..
        } = self;
        let Widget { name, label, .. } = widget;
        let action = self.action();
        out.line(depth, "width: 100%; height: 100%;");
        out.line(depth, format!("enabled: {enabled}; accessible-role: {role}; accessible-label: {label}; accessible-enabled: {enabled};"));
        out.line(
            depth,
            format!("accessible-action-default => {{ {action} }}"),
        );
        out.line(depth, format!("key-pressed(event) => {{ if (event.text == Key.Return || event.text == \" \") {{ {action} return accept; }} return reject; }}"));
        out.line(depth, format!("{name} := TouchArea {{"));
        out.line(
            depth + 1,
            format!("enabled: {enabled}; width: 100%; height: 100%; mouse-cursor: pointer;"),
        );
        out.line(
            depth + 1,
            format!("clicked => {{ {focus}.focus(); {action} }}"),
        );
        out.line(depth, "}");
    }

    fn focus_ring(&self, out: &mut Source, depth: usize) {
        let focus = &self.focus;
        let widget = &self.widget.name;
        let enabled = self.enabled;
        let selected = if self.selection() {
            format!("{} ? #285fe1 : ", self.checked)
        } else {
            String::new()
        };
        out.line(depth, "Rectangle {");
        out.line(depth + 1, "width: 100%; height: 100%;");
        out.line(depth + 1, format!("background: !{enabled} ? #88888833 : {widget}.pressed ? #00000033 : {widget}.has-hover ? #0000001a : #00000000;"));
        out.line(depth + 1, format!("border-color: {focus}.has-focus ? #285fe1 : {selected}#00000000; border-width: 2px;"));
        out.line(depth, "}");
    }
}

fn custom(out: &mut Source, depth: usize, state: &Widget) {
    let control = CustomControl::new(state);
    if state.definition {
        control.declare(out, depth);
    }
    out.line(depth, format!("{} := FocusScope {{", control.focus));
    if !state.definition && control.selection() {
        out.line(depth + 1, "property <bool> checked: false;");
    }
    control.behavior(out, depth + 1);
    control.focus_ring(out, depth + 1);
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
