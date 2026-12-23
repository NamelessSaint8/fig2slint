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
            self.overrides(&main, &instance, &main, &instance, 0);
        }
    }

    fn overrides(&mut self, component: &str, instance: &str, main: &str, copy: &str, depth: usize) {
        if depth > MAX_DEPTH {
            return;
        }
        let a = &self.design.nodes[main];
        let b = &self.design.nodes[copy];
        let mut updates = Vec::new();
        if a.text_property
            .as_ref()
            .is_none_or(|v| v.starts_with("layer-"))
            && let (Some(a), Some(b)) = (&a.text, &b.text)
            && a.value != b.value
        {
            updates.push((
                "text",
                Value::String(a.value.clone()),
                Value::String(b.value.clone()),
            ));
        }
        if a.visible_property
            .as_ref()
            .is_none_or(|v| v.starts_with("layer-"))
            && a.visible != b.visible
            && depth > 0
        {
            updates.push(("visible", Value::Bool(a.visible), Value::Bool(b.visible)));
        }
        if let (Some(a), Some(b)) = (&a.image, &b.image)
            && a.key != b.key
        {
            updates.push((
                "image",
                Value::Image(a.key.clone()),
                Value::Image(b.key.clone()),
            ));
        }
        let children: Vec<_> = a
            .children
            .iter()
            .cloned()
            .zip(b.children.iter().cloned())
            .collect();
        let diverged = a.children.len() != b.children.len()
            || (depth > 0 && (a.kind != b.kind || a.name != b.name))
            || a.fill != b.fill
            || a.stroke != b.stroke
            || a.opacity != b.opacity;
        if diverged {
            self.warn(
                "instance-override",
                Some(instance),
                "A structural or visual override needs manual integration",
            );
        }
        for (field, default, value) in updates {
            let property = format!("layer-{main}-{field}");
            self.design
                .nodes
                .get_mut(component)
                .unwrap()
                .properties
                .insert(property.clone(), default);
            self.design
                .nodes
                .get_mut(instance)
                .unwrap()
                .overrides
                .insert(property.clone(), value);
            let node = self.design.nodes.get_mut(main).unwrap();
            match field {
                "text" => node.text_property = Some(property),
                "visible" => node.visible_property = Some(property),
                _ => node.image_property = Some(property),
            }
        }
        for (a, b) in children {
            if self.design.nodes[&a].kind == self.design.nodes[&b].kind {
                self.overrides(component, instance, &a, &b, depth + 1);
            }
        }
    }
}
