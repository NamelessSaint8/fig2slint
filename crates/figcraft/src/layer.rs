use super::*;

type Properties = BTreeMap<String, Value>;

struct LayerInput<'a> {
    raw: &'a Json,
    explicit: &'a Json,
    derived: &'a Json,
    source: u64,
    id: &'a str,
}

impl Adapter {
    pub(super) fn node(&mut self, raw: &Json, parent: Option<&str>, depth: usize) -> Result<()> {
        ensure!(
            depth <= MAX_DEPTH && self.ids.len() < MAX_NODES,
            "FigCraft snapshot exceeds layer limits"
        );
        let source = numeric_id(&raw["id"])?;
        let p = &raw["explicit"];
        let id = p["guid"]
            .as_str()
            .filter(|guid| !guid.is_empty())
            .map_or_else(|| format!("legacy-{source}"), str::to_owned);
        ensure!(
            self.ids.insert(source, id.clone()).is_none() && !self.design.nodes.contains_key(&id),
            "duplicate FigCraft ID {id}"
        );
        if let Some(main) = p["mainComponent"].as_u64() {
            self.source_refs.insert(id.clone(), main);
        }
        let input = LayerInput {
            raw,
            explicit: p,
            derived: &raw["derived"],
            source,
            id: &id,
        };
        let mut node = self.describe_layer(&input, parent);
        self.attach_children(raw, &mut node, depth)?;
        self.design.nodes.insert(id, node);
        Ok(())
    }

    fn describe_layer(&mut self, layer: &LayerInput<'_>, parent: Option<&str>) -> Node {
        let LayerInput {
            raw: _,
            explicit: p,
            derived: d,
            source,
            id,
        } = *layer;
        let k = kind(s(&layer.raw["type"]));
        let (fill, image, stroke) = self.paints(p, id, k);
        let layout = self.layout(&p["layout"], id);
        self.warn_visual_properties(p, id);
        if k == Kind::Unknown {
            self.warn(
                "layer-type",
                Some(id),
                format!("Unsupported layer type {:?}", layer.raw["type"]),
            );
        }
        let text = (k == Kind::Text).then(|| self.text_layer(p, id));
        let (properties, override_values) = self.layer_properties(p, id);
        let mapping = self.control_mapping(layer);
        let bindings = self.layer_bindings(p);
        Node {
            id: id.to_owned(),
            source: source.to_string(),
            name: s(&layer.raw["name"]).into(),
            kind: k,
            bounds: layer.bounds(),
            parent: parent.map(str::to_owned),
            children: vec![],
            visible: p["visible"] != false,
            opacity: n(&p["opacity"], 1.0).clamp(0.0, 1.0),
            rotation: layer.coordinate("rotation"),
            clip: p["clip"] == true,
            fill,
            stroke,
            stroke_width: nonnegative(&p["strokeWeight"]),
            radius: four(&p["cornerRadius"]),
            image,
            vector: (k == Kind::Vector).then(|| format!("vector:{source}")),
            text,
            layout,
            sizing: [
                size(&p["sizing"]["horizontal"]),
                size(&p["sizing"]["vertical"]),
            ],
            min: limits(&p["minWidth"], &p["minHeight"]),
            max: limits(&p["maxWidth"], &p["maxHeight"]),
            absolute: p["absolute"] == true,
            anchors: [
                anchor(&p["constraints"]["horizontal"]),
                anchor(&p["constraints"]["vertical"]),
            ],
            cell: grid_cell(&d["gridCell"]),
            component: None,
            properties,
            overrides: override_values,
            text_property: p["propertyReferences"]["characters"]
                .as_str()
                .map(str::to_owned),
            visible_property: p["propertyReferences"]["visible"]
                .as_str()
                .map(str::to_owned),
            image_property: None,
            bindings,
            modes: string_fields(&p["variableModes"]),
            mapping,
        }
    }

    fn attach_children(&mut self, raw: &Json, node: &mut Node, depth: usize) -> Result<()> {
        for child in entries(&raw["children"]) {
            let child_source = numeric_id(&child["id"])?;
            self.node(child, Some(&node.id), depth + 1)?;
            let child_id = self.ids[&child_source].clone();
            if node.kind == Kind::Group {
                // FigCraft groups share the containing frame's coordinates.
                // Slint containers establish their own local coordinates.
                let child = self.design.nodes.get_mut(&child_id).unwrap();
                child.bounds.x -= node.bounds.x;
                child.bounds.y -= node.bounds.y;
            }
            node.children.push(child_id);
        }
        Ok(())
    }

    fn paints(
        &mut self,
        p: &Json,
        id: &str,
        k: Kind,
    ) -> (Option<String>, Option<ImageRef>, Option<String>) {
        let fills: Vec<_> = visible_paints(&p["fills"]).collect();
        if !matches!((k, fills.len()), (Kind::Vector, _) | (_, 0..=1)) {
            self.warn(
                "multiple-fills",
                Some(id),
                "Only the top visible paint is translated",
            );
        }
        let (fill, image) = fills
            .last()
            .map_or((None, None), |paint| self.fill(paint, id, k));
        (fill, image, self.stroke(p, id, k))
    }

    fn fill(&mut self, paint: &Json, id: &str, k: Kind) -> (Option<String>, Option<ImageRef>) {
        match s(&paint["type"]) {
            "solid" => (solid_color(paint), None),
            "image" => (None, self.image_fill(paint, id)),
            name if k != Kind::Vector => {
                self.warn("paint", Some(id), format!("Unsupported paint {name:?}"));
                (None, None)
            }
            _ => (None, None),
        }
    }

    fn image_fill(&mut self, paint: &Json, id: &str) -> Option<ImageRef> {
        let mode = s(&paint["scale_mode"]);
        let transforms = [
            matches!(mode, "crop" | "tile"),
            !paint["crop"].is_null(),
            n(&paint["rotation"], 0.0) != 0.0,
            n(&paint["opacity"], 1.0) != 1.0,
            fields(&paint["filters"]).any(|(_, value)| n(value, 0.0) != 0.0),
        ];
        if transforms.contains(&true) {
            self.warn(
                "image-transform",
                Some(id),
                "Image crop, tile or transform is approximated",
            );
        }
        let fit = match mode {
            "fit" => ImageFit::Contain,
            "fill" | "crop" => ImageFit::Cover,
            _ => ImageFit::Fill,
        };
        paint["image"].as_str().map(|v| ImageRef {
            key: format!("image:{v}"),
            fit,
        })
    }

    fn stroke(&mut self, p: &Json, id: &str, k: Kind) -> Option<String> {
        let paints: Vec<_> = visible_paints(&p["strokes"]).collect();
        let stroke = paints.last().and_then(|v| color(&v["color"]));
        if matches!((k, paints.len()), (Kind::Vector, _) | (_, 0)) {
            return stroke;
        }
        let approximated = [
            stroke.is_none(),
            paints.len() > 1,
            matches!(s(&p["strokeAlign"]), "center" | "outside"),
            !p["dashes"].is_null(),
            !p["strokeSides"].is_null(),
        ];
        if approximated.contains(&true) {
            self.warn(
                "stroke",
                Some(id),
                "Stroke style or placement is approximated",
            );
        }
        stroke
    }

    fn layout(&mut self, l: &Json, id: &str) -> Option<Layout> {
        match s(&l["mode"]) {
            "horizontal" | "vertical" | "grid" => {
                let flow = match s(&l["mode"]) {
                    "horizontal" => Flow::Horizontal,
                    "grid" => Flow::Grid,
                    _ => Flow::Vertical,
                };
                let approximated = [
                    l["wrap"] == true,
                    l["reverseZ"] == true,
                    l["crossAlign"] == "baseline",
                    entries(&l["columnTracks"]).next().is_some(),
                    entries(&l["rowTracks"]).next().is_some(),
                ];
                if approximated.contains(&true) {
                    self.warn("layout", Some(id), "Wrap, baseline alignment, reverse stacking or explicit grid tracks are approximated");
                }
                Some(Layout {
                    flow,
                    gap: nonnegative(&l["gap"]),
                    cross_gap: nonnegative(&l["crossGap"]),
                    padding: four(&l["padding"]),
                    main: align(&l["mainAlign"]),
                    cross: align(&l["crossAlign"]),
                    columns: l["gridColumns"].as_u64().unwrap_or(1).clamp(1, 128) as u32,
                })
            }
            "" => None,
            mode => {
                self.warn(
                    "layout",
                    Some(id),
                    format!("Unsupported layout {mode:?}; using stored positions"),
                );
                None
            }
        }
    }

    fn warn_visual_properties(&mut self, p: &Json, id: &str) {
        let properties = [
            "effects",
            "interactions",
            "cornerSmoothing",
            "mask",
            "repeat",
            "paragraphSpacing",
            "paragraphIndent",
            "maxLines",
        ];
        for key in properties
            .into_iter()
            .filter(|key| has_visual_effect(&p[key]))
        {
            self.warn(
                "visual-property",
                Some(id),
                format!("Review FigCraft property {key}; it has no generated equivalent"),
            );
        }
        let compositing = [
            p["isMask"] == true,
            p["overflow"].as_str().is_some_and(|v| v != "none"),
            p["blend"]
                .as_str()
                .is_some_and(|v| !matches!(v, "normal" | "passThrough")),
        ];
        if compositing.contains(&true) {
            self.warn(
                "compositing",
                Some(id),
                "Masking, scroll overflow or layer blending is unsupported",
            );
        }
    }

    fn text_layer(&mut self, p: &Json, id: &str) -> Text {
        let font_size = n(&p["fontSize"], 12.0).clamp(1.0, 1024.0);
        let text = Text {
            value: s(&p["characters"]).into(),
            family: s(&p["fontFamily"]).into(),
            size: font_size,
            weight: n(&p["fontWeight"], 400.0).clamp(100.0, 1000.0) as u16,
            italic: s(&p["fontStyle"]).to_lowercase().contains("italic"),
            align: align(&p["textAlign"]),
            vertical: align(&p["textAlignVertical"]),
            wrap: matches!(s(&p["textAutoResize"]), "height" | "none"),
            elide: p["textAutoResize"] == "truncate",
            letter_spacing: length(&p["letterSpacing"], font_size),
        };
        if entries(&p["textStyleRanges"]).count() > 1 {
            self.warn(
                "text-ranges",
                Some(id),
                "Mixed text styles are approximated with the base style",
            );
        }
        let approximated = [
            !matches!(s(&p["lineHeight"]), "" | "Auto" | "auto"),
            p["textAlign"] == "justified",
            p["textCase"].as_str().is_some_and(|v| v != "original"),
            p["textDecoration"].as_str().is_some_and(|v| v != "none"),
        ];
        if approximated.contains(&true) {
            self.warn(
                "typography",
                Some(id),
                "Custom line height, justified alignment, text case or decoration is approximated",
            );
        }
        text
    }

    fn layer_properties(&mut self, p: &Json, id: &str) -> (Properties, Properties) {
        let properties = fields(&p["componentPropertyDefinitions"])
            .filter_map(|(name, v)| {
                let value = simple(&v["default"]);
                match (s(&v["type"]), value) {
                    ("boolean" | "text", Some(value)) => Some((name.clone(), value)),
                    _ => {
                        self.warn(
                            "component-property",
                            Some(id),
                            format!("Component property {name:?} requires manual review"),
                        );
                        None
                    }
                }
            })
            .collect();
        let override_values = fields(&p["componentProperties"])
            .filter_map(|(key, v)| simple(v).map(|v| (key.clone(), v)))
            .collect();
        (properties, override_values)
    }

    fn control_mapping(&mut self, layer: &LayerInput<'_>) -> Option<Mapping> {
        let name = s(&layer.raw["name"]);
        let keys = [layer.id, &layer.source.to_string(), name];
        let configured = keys.iter().find_map(|key| self.mappings.get(*key)).cloned();
        configured.or_else(|| self.metadata_mapping(&layer.explicit["pluginData"], layer.id))
    }

    fn metadata_mapping(&mut self, metadata: &Json, id: &str) -> Option<Mapping> {
        if let Some(value) = metadata["fig2slint.mapping"].as_str() {
            match serde_json::from_str(value) {
                Ok(mapping) => return Some(mapping),
                Err(error) => self.warn(
                    "mapping",
                    Some(id),
                    format!("Invalid fig2slint.mapping: {error}"),
                ),
            }
        }
        let value = metadata["fig2slint.semantic"].as_str()?;
        match serde_json::from_value(json!(value)) {
            Ok(control) => Some(Mapping {
                control,
                style: WidgetStyle::Native,
                label: None,
            }),
            Err(_) => {
                self.warn("mapping", Some(id), format!("Unknown control {value:?}"));
                None
            }
        }
    }

    fn layer_bindings(&self, p: &Json) -> BTreeMap<String, Id> {
        let mut bindings = string_fields(&p["boundVariables"]);
        let styles = &p["styles"];
        let fields = [
            ("text", "fontSize", "fontSize"),
            ("text", "fontFamily", "fontFamily"),
            ("text", "letterSpacing", "letterSpacing"),
            ("fill", "fill", "color"),
            ("stroke", "stroke", "color"),
        ];
        let candidates = fields.into_iter().filter_map(|(style, property, token)| {
            let style = styles[style].as_str()?;
            Some((property, format!("style:{style}:{token}")))
        });
        for (property, key) in candidates.filter(|(_, key)| self.design.tokens.contains_key(key)) {
            bindings.entry(property.into()).or_insert(key);
        }
        bindings
    }
}

impl LayerInput<'_> {
    fn bounds(&self) -> Bounds {
        Bounds {
            x: self.coordinate("x"),
            y: self.coordinate("y"),
            width: self.coordinate("width"),
            height: self.coordinate("height"),
        }
    }

    fn coordinate(&self, key: &str) -> f64 {
        let derived = self.derived;
        n(
            &self.explicit[key],
            n(&derived[key], n(&derived["absoluteBounds"][key], 0.0)),
        )
    }
}

fn grid_cell(grid: &Json) -> Option<Cell> {
    (!grid.is_null()).then(|| Cell {
        row: index(&grid["row"], 0),
        column: index(&grid["column"], 0),
        row_span: index(&grid["rowSpan"], 1).max(1),
        column_span: index(&grid["columnSpan"], 1).max(1),
    })
}

fn has_visual_effect(value: &Json) -> bool {
    match value {
        Json::Null | Json::Bool(false) => false,
        Json::Number(number) => number.as_f64() != Some(0.0),
        Json::Array(items) => !items.is_empty(),
        _ => true,
    }
}

fn visible_paints(raw: &Json) -> impl Iterator<Item = &Json> {
    entries(raw).filter(|paint| paint["visible"] != false)
}

fn solid_color(paint: &Json) -> Option<String> {
    let mut fill = color(&paint["color"])?;
    let opacity = n(&paint["opacity"], 1.0);
    if opacity == 1.0 {
        return Some(fill);
    }
    if !matches!((fill.is_ascii(), fill.len()), (true, 7 | 9)) {
        return Some(fill);
    }
    let alpha = fill
        .get(7..9)
        .and_then(|v| u8::from_str_radix(v, 16).ok())
        .unwrap_or(255);
    fill.truncate(7);
    use std::fmt::Write;
    write!(
        fill,
        "{:02x}",
        (f64::from(alpha) * opacity.clamp(0.0, 1.0)).round() as u8
    )
    .unwrap();
    Some(fill)
}

fn kind(raw: &str) -> Kind {
    match raw {
        "FRAME" | "SECTION" => Kind::Frame,
        "GROUP" => Kind::Group,
        "RECTANGLE" => Kind::Rectangle,
        "ELLIPSE" => Kind::Ellipse,
        "TEXT" => Kind::Text,
        "COMPONENT" => Kind::Component,
        "COMPONENT_SET" => Kind::ComponentSet,
        "INSTANCE" => Kind::Instance,
        t if is_vector(t) => Kind::Vector,
        _ => Kind::Unknown,
    }
}
fn size(value: &Json) -> Size {
    match s(value) {
        "hug" => Size::Hug,
        "fill" => Size::Fill,
        _ => Size::Fixed,
    }
}
fn anchor(value: &Json) -> Anchor {
    match s(value) {
        "max" | "right" | "bottom" => Anchor::End,
        "center" => Anchor::Center,
        "stretch" | "leftRight" | "topBottom" => Anchor::Stretch,
        "scale" => Anchor::Scale,
        _ => Anchor::Start,
    }
}
fn align(value: &Json) -> Align {
    match s(value) {
        "center" => Align::Center,
        "max" | "right" | "bottom" => Align::End,
        "spaceBetween" => Align::SpaceBetween,
        "spaceAround" => Align::SpaceAround,
        "spaceEvenly" => Align::SpaceEvenly,
        _ => Align::Start,
    }
}
fn limits(a: &Json, b: &Json) -> [Option<f64>; 2] {
    [a, b].map(|v| v.as_f64().filter(|x| (0.0..=1_000_000.0).contains(x)))
}
fn four(value: &Json) -> [f64; 4] {
    std::array::from_fn(|i| {
        if value.is_array() {
            nonnegative(&value[i])
        } else {
            nonnegative(value)
        }
    })
}
fn index(v: &Json, default: u32) -> u32 {
    v.as_u64().unwrap_or(default.into()).min(1024) as u32
}
fn length(v: &Json, size: f64) -> f64 {
    if let Some(v) = v.as_f64() {
        return v.clamp(-1024.0, 1024.0);
    }
    let v = s(v);
    if let Some(v) = v
        .strip_suffix('%')
        .and_then(|v| v.parse::<f64>().ok())
        .filter(|v| v.is_finite())
    {
        return (v * size / 100.0).clamp(-1024.0, 1024.0);
    }
    v.trim_end_matches("px")
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite())
        .unwrap_or_default()
        .clamp(-1024.0, 1024.0)
}
