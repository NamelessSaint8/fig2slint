use super::*;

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

    pub(super) fn element(&mut self, node: &Node, placement: Placement<'_>) {
        let depth = self.depth;
        let out = &mut *self.out;
        let generator = &mut *self.generator;
        let mut scope = self.scope.clone();
        scope.modes.extend(node.modes.clone());
        let visible = scope
            .property_reference(&node.visible_property)
            .or_else(|| {
                generator.binding(
                    node,
                    "visible",
                    ValueType::Bool,
                    BoundSource { scope: &scope, out },
                )
            });
        if (node.visible, visible.is_some()) == (false, false) {
            return;
        }
        let reused = node
            .component
            .as_ref()
            .map(|id| (id, generator.symbols[id].clone()));
        let element_type = reused
            .as_ref()
            .map_or("Rectangle", |(_, sym)| sym.name.as_str());
        let prefix = visible.map_or(String::new(), |value| format!("if {value}: "));
        out.line(depth, format!("{prefix}{element_type} {{"));
        layout::Writer::new(generator, out, depth + 1, &scope).place(node, placement);
        if let Some((id, sym)) = reused {
            out.import(format!("../components/{}.slint", sym.stem), &sym.name);
            let suffix = string(&format!("/{}", node.id));
            out.line(
                depth + 1,
                format!("source-layer-id: root.source-layer-id + {suffix};"),
            );
            let properties = &generator.design.nodes[id].properties;
            let compatible = node.overrides.iter().filter(|(key, value)| {
                properties.get(*key).and_then(value_type) == value_type(value)
            });
            for (key, value) in compatible {
                let value = generator.expression(value, &node.id);
                out.line(depth + 1, format!("{}: {value};", property(key)));
            }
            out.line(depth + 1, "activated(layer) => { root.activated(layer); }");
            out.line(
                depth + 1,
                "edited(layer, value) => { root.edited(layer, value); }",
            );
        } else {
            Writer::new(generator, out, depth + 1, &scope).layer(node, false);
        }
        out.line(depth, "}");
    }

    pub(super) fn layer(&mut self, node: &Node, definition: bool) {
        let mapping = node.mapping.as_ref();
        let native = mapping.is_some_and(controls::native);
        if !native {
            self.surface(node);
        }
        self.effects(node, definition);
        if !native {
            self.draw_contents(node);
        }
        if mapping.is_some() {
            controls::Writer::new(self.generator, self.out, self.depth, self.scope)
                .emit(node, definition);
        }
    }

    fn surface(&mut self, node: &Node) {
        if !matches!(node.kind, Kind::Text | Kind::Vector) {
            self.paints(node);
        }
        self.radius(node);
        let clip_image = node.radius.iter().any(|value| *value > 0.0) && node.image.is_some();
        if node.clip || clip_image {
            self.line("clip: true;");
        }
    }

    fn paints(&mut self, node: &Node) {
        if let Some(fill) = self.paint(node, "fill", node.fill.as_deref()) {
            self.line(format!("background: {fill};"));
        }
        if let Some(stroke) = self.paint(node, "stroke", node.stroke.as_deref()) {
            self.line(format!("border-color: {stroke};"));
            let width = self.length(node, "strokeWeight", node.stroke_width);
            self.line(format!("border-width: {width};"));
        }
    }

    fn radius(&mut self, node: &Node) {
        if node.kind == Kind::Ellipse {
            self.line("border-radius: max(self.width, self.height);");
            return;
        }
        if node.radius.iter().all(|value| *value == node.radius[0]) {
            let radius = self.length(node, "cornerRadius", node.radius[0]);
            if node.radius[0] > 0.0 || node.bindings.contains_key("cornerRadius") {
                self.line(format!("border-radius: {radius};"));
            }
            return;
        }
        let corners = ["top-left", "top-right", "bottom-right", "bottom-left"];
        for (corner, radius) in corners.into_iter().zip(node.radius) {
            self.line(format!("border-{corner}-radius: {};", px(radius)));
        }
    }

    fn effects(&mut self, node: &Node, definition: bool) {
        if let Some(opacity) = self.binding(node, "opacity", ValueType::Number) {
            self.line(format!("opacity: clamp({opacity} / 100, 0, 1);"));
        } else if node.opacity != 1.0 {
            self.line(format!("opacity: {};", number(node.opacity)));
        }
        if matches!(
            (definition, node.kind, node.rotation),
            (true, _, _) | (_, Kind::Vector, _) | (_, _, 0.0)
        ) {
            return;
        }
        self.line(format!(
            "transform-rotation: {}deg;",
            number(-node.rotation)
        ));
        self.line("transform-origin-x: 0px;");
        self.line("transform-origin-y: 0px;");
    }

    fn draw_contents(&mut self, node: &Node) {
        if let Some(text) = &node.text {
            self.text(node, text);
        }
        if let Some(image) = node.image.as_ref().filter(|_| self.generator.assets.raster) {
            self.raster_image(node, image);
        }
        if let Some(key) = &node.vector {
            self.vector(node, key);
        } else {
            layout::Writer::new(self.generator, self.out, self.depth, self.scope).children(node);
        }
    }

    fn raster_image(&mut self, node: &Node, image: &ImageRef) {
        let bound = self.scope.property_reference(&node.image_property);
        let source = bound.unwrap_or_else(|| self.generator.image(&image.key, &node.id));
        let fit = match image.fit {
            ImageFit::Contain => "contain",
            ImageFit::Cover => "cover",
            ImageFit::Fill => "fill",
        };
        self.line(format!(
            "Image {{ width: 100%; height: 100%; image-fit: {fit}; source: {source}; }}"
        ));
    }

    fn text(&mut self, node: &Node, text: &Text) {
        let depth = self.depth;
        let value = self
            .scope
            .property_reference(&node.text_property)
            .or_else(|| self.binding(node, "characters", ValueType::String))
            .unwrap_or_else(|| string(&text.value));
        let color = self
            .paint(node, "fill", node.fill.as_deref())
            .unwrap_or_else(|| "#000000".into());
        let size = self.length(node, "fontSize", text.size);
        let weight = self
            .binding(node, "fontWeight", ValueType::Number)
            .unwrap_or_else(|| text.weight.to_string());
        let spacing = self.length(node, "letterSpacing", text.letter_spacing);
        let family = self
            .binding(node, "fontFamily", ValueType::String)
            .unwrap_or_else(|| string(&text.family));
        self.line(format!("label-{} := Text {{", short_hash(&node.id)));
        self.out.line(depth + 1, "width: 100%; height: 100%;");
        self.out.line(
            depth + 1,
            format!("text: {value}; color: {color}; font-size: {size}; font-weight: {weight};"),
        );
        self.out.line(depth + 1, format!("font-family: {family};"));
        if text.italic {
            self.out.line(depth + 1, "font-italic: true;");
        }
        if spacing != "0px" {
            self.out
                .line(depth + 1, format!("letter-spacing: {spacing};"));
        }
        self.text_alignment(text);
        self.line("}");
    }

    fn text_alignment(&mut self, text: &Text) {
        let depth = self.depth + 1;
        let horizontal = match text.align {
            Align::End => Some("right"),
            Align::Center => Some("center"),
            _ => None,
        };
        let vertical = match text.vertical {
            Align::End => Some("bottom"),
            Align::Center => Some("center"),
            _ => None,
        };
        for (axis, value) in [("horizontal", horizontal), ("vertical", vertical)] {
            if let Some(value) = value {
                self.out.line(depth, format!("{axis}-alignment: {value};"));
            }
        }
        if text.wrap {
            self.out.line(depth, "wrap: word-wrap;");
        }
        if text.elide {
            self.out.line(depth, "overflow: elide;");
        }
    }

    fn vector(&mut self, node: &Node, key: &str) {
        let token = self.binding(node, "fill", ValueType::Color);
        let out = &mut self.out;
        let depth = self.depth;
        match self.generator.resource(key, &node.id) {
            Some(Resource::File(path)) => {
                out.line(depth, format!("Image {{ width: 100%; height: 100%; image-fit: fill; source: @image-url({}); }}",
                    string(&format!("../../../{path}"))));
                if token.is_some() {
                    self.generator.warn(
                        "vector-token",
                        Some(&node.id),
                        "The SVG fallback contains a fixed color",
                    );
                }
            }
            Some(Resource::Path {
                commands,
                fill,
                view,
            }) => {
                let fill = token.as_deref().unwrap_or(fill);
                vector_path(out, depth, (commands, fill, *view));
            }
            None => {}
        }
    }

    fn binding(&mut self, node: &Node, key: &str, ty: ValueType) -> Option<String> {
        self.generator.binding(
            node,
            key,
            ty,
            BoundSource {
                scope: self.scope,
                out: self.out,
            },
        )
    }

    fn length(&mut self, node: &Node, key: &str, value: f64) -> String {
        self.generator.length(
            node,
            key,
            value,
            BoundSource {
                scope: self.scope,
                out: self.out,
            },
        )
    }

    fn paint(&mut self, node: &Node, key: &str, value: Option<&str>) -> Option<String> {
        self.binding(node, key, ValueType::Color)
            .or_else(|| value.and_then(color))
    }

    fn line(&mut self, code: impl AsRef<str>) {
        self.out.line(self.depth, code);
    }
}

fn vector_path(out: &mut Source, depth: usize, (commands, fill, view): (&str, &str, [f64; 4])) {
    out.line(depth, "Path {");
    out.line(
        depth + 1,
        format!("commands: {}; fill: {fill};", string(commands)),
    );
    for (axis, value) in ["x", "y", "width", "height"]
        .into_iter()
        .zip(view)
        .filter(|(_, value)| *value != 0.0)
    {
        out.line(depth + 1, format!("viewbox-{axis}: {};", number(value)));
    }
    out.line(depth, "}");
}
