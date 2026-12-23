use super::*;

impl Adapter {
    pub(super) fn inherit_component_sets(&mut self) {
        let sets: Vec<_> = self
            .design
            .nodes
            .values()
            .filter(|node| node.kind == Kind::ComponentSet)
            .map(|node| {
                (
                    node.children.clone(),
                    node.properties.clone(),
                    node.mapping.clone(),
                )
            })
            .collect();
        for (children, properties, mapping) in sets {
            for id in children {
                let node = self.design.nodes.get_mut(&id).unwrap();
                if node.kind != Kind::Component {
                    continue;
                }
                for (key, value) in &properties {
                    node.properties
                        .entry(key.clone())
                        .or_insert_with(|| value.clone());
                }
                if node.mapping.is_none() {
                    node.mapping = mapping.clone();
                }
            }
        }
    }

    pub(super) fn resolve_components(&mut self) {
        for (instance, source) in std::mem::take(&mut self.source_refs) {
            let Some(main) = self
                .ids
                .get(&source)
                .filter(|id| {
                    self.design
                        .nodes
                        .get(*id)
                        .is_some_and(|node| node.kind == Kind::Component)
                })
                .cloned()
            else {
                self.warn(
                    "missing-component",
                    Some(&instance),
                    "Main component is missing; rendering the stored instance children",
                );
                continue;
            };
            self.design.nodes.get_mut(&instance).unwrap().component = Some(main.clone());
            self.overrides(&main, &instance);
        }
    }

    fn overrides(&mut self, component: &str, instance: &str) {
        let mut pending = vec![(component.to_owned(), instance.to_owned(), false)];
        while let Some((main, copy, nested)) = pending.pop() {
            let a = &self.design.nodes[&main];
            let b = &self.design.nodes[&copy];
            let updates = [
                Override::text(a, b),
                Override::visibility(a, b, nested),
                Override::image(a, b),
            ];
            let layers_differ = diverged(a, b, nested);
            pending.extend(child_pairs(&self.design, a, b));
            if layers_differ {
                self.warn(
                    "instance-override",
                    Some(instance),
                    "A structural or visual override needs manual integration",
                );
            }
            for update in updates.into_iter().flatten() {
                self.apply_override((component, instance), &main, update);
            }
        }
    }

    fn apply_override(&mut self, owners: (&str, &str), layer: &str, update: Override) {
        let (component, instance) = owners;
        let property = format!("layer-{layer}-{}", update.field);
        self.design
            .nodes
            .get_mut(component)
            .unwrap()
            .properties
            .insert(property.clone(), update.default);
        self.design
            .nodes
            .get_mut(instance)
            .unwrap()
            .overrides
            .insert(property.clone(), update.value);
        let node = self.design.nodes.get_mut(layer).unwrap();
        match update.field {
            "text" => node.text_property = Some(property),
            "visible" => node.visible_property = Some(property),
            _ => node.image_property = Some(property),
        }
    }
}

fn child_pairs(design: &Design, main: &Node, copy: &Node) -> Vec<(Id, Id, bool)> {
    main.children
        .iter()
        .zip(&copy.children)
        .rev()
        .filter(|(a, b)| design.nodes[*a].kind == design.nodes[*b].kind)
        .map(|(a, b)| (a.clone(), b.clone(), true))
        .collect()
}

fn diverged(main: &Node, copy: &Node, nested: bool) -> bool {
    let structure = [
        main.children.len() != copy.children.len(),
        nested && main.kind != copy.kind,
        nested && main.name != copy.name,
    ];
    let paint = [
        main.fill != copy.fill,
        main.stroke != copy.stroke,
        main.opacity != copy.opacity,
    ];
    structure.into_iter().chain(paint).any(|change| change)
}

struct Override {
    field: &'static str,
    default: Value,
    value: Value,
}

impl Override {
    fn text(main: &Node, copy: &Node) -> Option<Self> {
        let default = &main.text.as_ref()?.value;
        let value = &copy.text.as_ref()?.value;
        if default == value || is_explicit(&main.text_property) {
            return None;
        }
        Some(Self {
            field: "text",
            default: Value::String(default.clone()),
            value: Value::String(value.clone()),
        })
    }

    fn visibility(main: &Node, copy: &Node, nested: bool) -> Option<Self> {
        if !nested || main.visible == copy.visible {
            return None;
        }
        if is_explicit(&main.visible_property) {
            return None;
        }
        Some(Self {
            field: "visible",
            default: Value::Bool(main.visible),
            value: Value::Bool(copy.visible),
        })
    }

    fn image(main: &Node, copy: &Node) -> Option<Self> {
        let default = &main.image.as_ref()?.key;
        let value = &copy.image.as_ref()?.key;
        (default != value).then(|| Self {
            field: "image",
            default: Value::Image(default.clone()),
            value: Value::Image(value.clone()),
        })
    }
}

fn is_explicit(property: &Option<String>) -> bool {
    property
        .as_ref()
        .is_some_and(|value| !value.starts_with("layer-"))
}
