//! Adapter for the command responses of FigCraft 0.21.0. The same snapshot is
//! consumed in the native CLI and in the plugin's WebAssembly sandbox.
use anyhow::{Context, Result, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use fig2slint_core::*;
use serde::{Deserialize, Serialize};
use serde_json::{Value as Json, json};
use std::collections::BTreeMap;

#[derive(Clone, Debug, Serialize)]
pub struct Call {
    pub command: &'static str,
    pub params: Json,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Bundle {
    pub format: u32,
    pub context: Json,
    pub variables: Json,
    pub pages: Json,
    pub styles: Json,
    pub connections: Json,
    pub page_roots: BTreeMap<Id, Json>,
    pub assets: BTreeMap<Id, Json>,
    pub request: Request,
}

pub fn inspect_calls() -> Vec<Call> {
    vec![
        call(
            "inspect.designContext",
            json!({"scope":"document","maxNodes":MAX_NODES,"depth":MAX_DEPTH}),
        ),
        call("variable.list", json!({})),
        call("page.list", json!({})),
        call("style.list", json!({})),
        call("codeConnect.list", json!({})),
    ]
}

fn call(command: &'static str, params: Json) -> Call {
    Call { command, params }
}

impl Bundle {
    pub fn inspected(results: Vec<Json>, request: Request) -> Result<Self> {
        let [context, variables, pages, styles, connections]: [Json; 5] = results
            .try_into()
            .map_err(|_| anyhow::anyhow!("incomplete FigCraft inspection"))?;
        ensure!(
            context["version"] == 1,
            "unsupported FigCraft designContext version"
        );
        ensure!(
            context["truncated"].is_null(),
            "FigCraft returned a truncated design: {}",
            context["truncated"]
        );
        ensure!(
            context["nodes"].is_array() && pages.is_array(),
            "malformed FigCraft inspection"
        );
        Ok(Self {
            format: FORMAT,
            context,
            variables,
            pages,
            styles,
            connections,
            request,
            ..Self::default()
        })
    }

    pub fn followup_calls(&self, cli: bool) -> Result<Vec<(Id, Call)>> {
        let mut calls = BTreeMap::new();
        for page in entries(&self.pages) {
            let id = numeric_id(&page["id"])?;
            calls.insert(
                format!("page:{id}"),
                call("node.get", json!({"id":id,"depth":1,"fields":["id"]})),
            );
        }
        for node in entries(&self.context["nodes"]) {
            asset_calls(node, cli, &mut calls, 0)?;
        }
        ensure!(
            calls.len() <= 2048,
            "design exceeds the asset and page request limit"
        );
        Ok(calls.into_iter().collect())
    }

    pub fn accept(&mut self, key: Id, result: Json) {
        if let Some(id) = key.strip_prefix("page:") {
            self.page_roots.insert(id.into(), result);
        } else {
            self.assets.insert(key, result);
        }
    }

    /// Supply the vector bytes the plugin sandbox cannot export. Compare the
    /// inspected vector records before attaching data to an open-document snapshot.
    pub fn supplement_vectors(&mut self, saved: &Bundle) -> Result<usize> {
        let mut open_nodes = BTreeMap::new();
        let mut saved_nodes = BTreeMap::new();
        for node in entries(&self.context["nodes"]) {
            vector_records(node, &mut open_nodes, 0)?;
        }
        for node in entries(&saved.context["nodes"]) {
            vector_records(node, &mut saved_nodes, 0)?;
        }
        let mut copied = 0;
        for (id, (open_id, node)) in open_nodes {
            let Some((saved_id, saved_node)) = saved_nodes.get(id) else {
                continue;
            };
            // The inspection has counts and paint settings, but no path geometry.
            // The saved document is the explicit authority for those path bytes.
            if node["explicit"] != saved_node["explicit"] || node["type"] != saved_node["type"] {
                continue;
            }
            if let Some(asset) = saved.assets.get(&format!("vector:{saved_id}")) {
                self.assets
                    .insert(format!("vector:{open_id}"), asset.clone());
                copied += 1;
            }
        }
        Ok(copied)
    }

    pub fn adapt(&self, mappings: &BTreeMap<Id, Mapping>) -> Result<Design> {
        ensure!(
            self.format == FORMAT,
            "unsupported Fig2Slint snapshot version {}",
            self.format
        );
        ensure!(
            self.context["version"] == 1 && self.context["truncated"].is_null(),
            "snapshot needs a complete FigCraft designContext v1"
        );
        let mut adapter = Adapter {
            design: Design {
                name: s(&self.context["document"]["name"]).into(),
                ..Design::default()
            },
            ids: BTreeMap::new(),
            source_refs: BTreeMap::new(),
            mappings: self.request.mappings.clone(),
        };
        adapter.mappings.extend(mappings.clone());
        adapter.read_tokens(&self.variables, &self.styles);
        if self.context["document"]["colorProfile"] == "displayP3" {
            adapter.warn(
                "color-profile",
                None,
                "Display P3 colors may differ in Slint's sRGB rendering",
            );
        }
        if self.context["responsive"]["explicit"] == true {
            adapter.warn(
                "responsive-annotations",
                None,
                "FigCraft breakpoint and responsive annotations require manual review",
            );
        }
        for entry in entries(&self.connections["components"]) {
            let Some(id) = entry["id"].as_u64() else {
                continue;
            };
            for link in entries(&entry["links"]) {
                if let Some(mapping) = s(&link["notes"]).strip_prefix("fig2slint:") {
                    match serde_json::from_str(mapping.trim()) {
                        Ok(mapping) => {
                            adapter.mappings.entry(id.to_string()).or_insert(mapping);
                        }
                        Err(error) => adapter.warn(
                            "mapping",
                            None,
                            format!("Code connection for {id}: {error}"),
                        ),
                    }
                } else if entry["mapped"] == true {
                    adapter.warn(
                        "code-connection",
                        None,
                        format!("Code connection for {id} needs an explicit Fig2Slint mapping"),
                    );
                }
            }
        }
        for raw in entries(&self.context["nodes"]) {
            adapter.node(raw, None, 0)?;
        }
        for raw in entries(&self.pages) {
            let id = numeric_id(&raw["id"])?.to_string();
            let page = self
                .page_roots
                .get(&id)
                .with_context(|| format!("missing roots for page {id}"))?;
            ensure!(
                numeric_id(&page["id"])?.to_string() == id,
                "page response ID mismatch for {id}"
            );
            let roots = entries(&page["children"])
                .map(|v| {
                    let id = numeric_id(&v["id"])?;
                    adapter
                        .ids
                        .get(&id)
                        .cloned()
                        .with_context(|| format!("missing top-level layer {id}"))
                })
                .collect::<Result<_>>()?;
            adapter.design.pages.push(Page {
                id,
                name: s(&raw["name"]).into(),
                roots,
            });
        }
        let mut total = 0;
        for (key, raw) in &self.assets {
            let format = s(&raw["format"]);
            let encoded = s(&raw["data"]);
            if format.is_empty() || encoded.len() > MAX_ASSET.div_ceil(3) * 4 {
                adapter.warn(
                    "asset-unavailable",
                    None,
                    format!("Asset {key} could not be read or exceeded the size limit"),
                );
                continue;
            }
            let bytes = STANDARD
                .decode(encoded)
                .with_context(|| format!("invalid base64 for asset {key}"))?;
            total += bytes.len();
            ensure!(
                total <= MAX_INPUT as usize,
                "snapshot exceeds the asset budget"
            );
            adapter.design.assets.insert(
                key.clone(),
                Asset {
                    format: format.into(),
                    bytes,
                },
            );
        }
        adapter.inherit_component_sets();
        adapter.resolve_components();
        adapter.design.validate()?;
        Ok(adapter.design)
    }
}

fn vector_records<'a>(
    node: &'a Json,
    records: &mut BTreeMap<&'a str, (u64, &'a Json)>,
    depth: usize,
) -> Result<()> {
    ensure!(
        depth <= MAX_DEPTH,
        "vector records exceed the nesting limit"
    );
    if is_vector(s(&node["type"]))
        && let Some(guid) = node["explicit"]["guid"].as_str()
    {
        ensure!(
            records
                .insert(guid, (numeric_id(&node["id"])?, node))
                .is_none(),
            "duplicate vector GUID"
        );
    }
    for child in entries(&node["children"]) {
        vector_records(child, records, depth + 1)?;
    }
    Ok(())
}

fn asset_calls(raw: &Json, cli: bool, calls: &mut BTreeMap<Id, Call>, depth: usize) -> Result<()> {
    ensure!(depth <= MAX_DEPTH, "FigCraft snapshot is too deeply nested");
    let p = &raw["explicit"];
    for paint in entries(&p["fills"]).filter(|v| v["visible"] != false && v["type"] == "image") {
        if let Some(image) = paint["image"].as_str() {
            calls
                .entry(format!("image:{image}"))
                .or_insert_with(|| call("image.data", json!({"image":image})));
        }
    }
    if cli && is_vector(s(&raw["type"])) {
        let id = numeric_id(&raw["id"])?;
        calls.insert(
            format!("vector:{id}"),
            call(
                "file.export",
                json!({
                    "ids":[id], "format":"svg", "includeBoundingBox":true
                }),
            ),
        );
    }
    for child in entries(&raw["children"]) {
        asset_calls(child, cli, calls, depth + 1)?;
    }
    Ok(())
}

fn entries(value: &Json) -> impl Iterator<Item = &Json> {
    value.as_array().into_iter().flatten()
}

fn fields(value: &Json) -> impl Iterator<Item = (&String, &Json)> {
    value.as_object().into_iter().flatten()
}

fn numeric_id(value: &Json) -> Result<u64> {
    value
        .as_u64()
        .filter(|id| *id > 0)
        .context("missing or invalid FigCraft numeric ID")
}

fn s(value: &Json) -> &str {
    value.as_str().unwrap_or_default()
}
fn n(value: &Json, default: f64) -> f64 {
    value
        .as_f64()
        .filter(|v| v.abs() <= 1_000_000.0)
        .unwrap_or(default)
}
fn nonnegative(value: &Json) -> f64 {
    n(value, 0.0).max(0.0)
}
fn is_vector(t: &str) -> bool {
    matches!(
        t,
        "VECTOR" | "LINE" | "ARROW" | "STAR" | "POLYGON" | "BOOLEAN_OPERATION"
    )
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
fn simple(value: &Json) -> Option<Value> {
    match value {
        Json::String(v) => Some(Value::String(v.clone())),
        Json::Bool(v) => Some(Value::Bool(*v)),
        _ => None,
    }
}
fn color(value: &Json) -> Option<String> {
    if let Some(v) = value.as_str() {
        return Some(v.into());
    }
    let channels = ["r", "g", "b", "a"].map(|key| {
        value[key]
            .as_f64()
            .map(|v| (255.0 * v.clamp(0.0, 1.0)).round() as u8)
    });
    let [Some(r), Some(g), Some(b), Some(a)] = channels else {
        return None;
    };
    Some(format!("#{r:02x}{g:02x}{b:02x}{a:02x}"))
}

struct Adapter {
    design: Design,
    ids: BTreeMap<u64, Id>,
    source_refs: BTreeMap<Id, u64>,
    mappings: BTreeMap<Id, Mapping>,
}

impl Adapter {
    fn warn(&mut self, code: &str, id: Option<&str>, message: impl Into<String>) {
        self.design
            .diagnostics
            .push(Diagnostic::warning(code, id, message));
    }

    fn node(&mut self, raw: &Json, parent: Option<&str>, depth: usize) -> Result<()> {
        ensure!(
            depth <= MAX_DEPTH && self.ids.len() < MAX_NODES,
            "FigCraft snapshot exceeds layer limits"
        );
        let source = numeric_id(&raw["id"])?;
        let p = &raw["explicit"];
        let d = &raw["derived"];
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
        let number = |key: &str| n(&p[key], n(&d[key], n(&d["absoluteBounds"][key], 0.0)));
        let k = kind(s(&raw["type"]));
        let mut fill = None;
        let mut image = None;
        let paints: Vec<_> = entries(&p["fills"])
            .filter(|v| v["visible"] != false)
            .collect();
        if paints.len() > 1 && k != Kind::Vector {
            self.warn(
                "multiple-fills",
                Some(&id),
                "Only the top visible paint is translated",
            );
        }
        if let Some(paint) = paints.last() {
            match s(&paint["type"]) {
                "solid" => {
                    fill = color(&paint["color"]);
                    let opacity = n(&paint["opacity"], 1.0);
                    if let Some(c) = &mut fill
                        && opacity != 1.0
                        && (c.len() == 7 || c.len() == 9)
                        && c.is_ascii()
                    {
                        let a = c
                            .get(7..9)
                            .and_then(|v| u8::from_str_radix(v, 16).ok())
                            .unwrap_or(255);
                        *c = format!(
                            "{}{:02x}",
                            &c[..7],
                            (f64::from(a) * opacity.clamp(0.0, 1.0)).round() as u8
                        );
                    }
                }
                "image" => {
                    image = paint["image"].as_str().map(|v| ImageRef {
                        key: format!("image:{v}"),
                        fit: match s(&paint["scale_mode"]) {
                            "fit" => ImageFit::Contain,
                            "fill" | "crop" => ImageFit::Cover,
                            _ => ImageFit::Fill,
                        },
                    });
                    if matches!(s(&paint["scale_mode"]), "crop" | "tile")
                        || !paint["crop"].is_null()
                        || n(&paint["rotation"], 0.0) != 0.0
                        || n(&paint["opacity"], 1.0) != 1.0
                        || fields(&paint["filters"]).any(|(_, v)| n(v, 0.0) != 0.0)
                    {
                        self.warn(
                            "image-transform",
                            Some(&id),
                            "Image crop, tile or transform is approximated",
                        );
                    }
                }
                t if k != Kind::Vector => {
                    self.warn("paint", Some(&id), format!("Unsupported paint {t:?}"))
                }
                _ => {}
            }
        }
        let strokes: Vec<_> = entries(&p["strokes"])
            .filter(|v| v["visible"] != false)
            .collect();
        let stroke = strokes.last().and_then(|v| color(&v["color"]));
        if k != Kind::Vector
            && (!strokes.is_empty()
                && (stroke.is_none()
                    || strokes.len() > 1
                    || matches!(s(&p["strokeAlign"]), "center" | "outside")
                    || !p["dashes"].is_null()
                    || !p["strokeSides"].is_null()))
        {
            self.warn(
                "stroke",
                Some(&id),
                "Stroke style or placement is approximated",
            );
        }
        let l = &p["layout"];
        let layout = match s(&l["mode"]) {
            "horizontal" | "vertical" | "grid" => {
                let flow = match s(&l["mode"]) {
                    "horizontal" => Flow::Horizontal,
                    "grid" => Flow::Grid,
                    _ => Flow::Vertical,
                };
                if l["wrap"] == true
                    || l["reverseZ"] == true
                    || l["crossAlign"] == "baseline"
                    || entries(&l["columnTracks"]).next().is_some()
                    || entries(&l["rowTracks"]).next().is_some()
                {
                    self.warn("layout", Some(&id), "Wrap, baseline alignment, reverse stacking or explicit grid tracks are approximated");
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
                    Some(&id),
                    format!("Unsupported layout {mode:?}; using stored positions"),
                );
                None
            }
        };
        for key in [
            "effects",
            "interactions",
            "cornerSmoothing",
            "mask",
            "repeat",
            "paragraphSpacing",
            "paragraphIndent",
            "maxLines",
        ] {
            let property = &p[key];
            if !property.is_null()
                && property != false
                && property.as_f64() != Some(0.0)
                && property.as_array().is_none_or(|v| !v.is_empty())
            {
                self.warn(
                    "visual-property",
                    Some(&id),
                    format!("Review FigCraft property {key}; it has no generated equivalent"),
                );
            }
        }
        if p["isMask"] == true
            || p["overflow"].as_str().is_some_and(|v| v != "none")
            || p["blend"]
                .as_str()
                .is_some_and(|v| v != "normal" && v != "passThrough")
        {
            self.warn(
                "compositing",
                Some(&id),
                "Masking, scroll overflow or layer blending is unsupported",
            );
        }
        if k == Kind::Unknown {
            self.warn(
                "layer-type",
                Some(&id),
                format!("Unsupported layer type {:?}", raw["type"]),
            );
        }
        let font_size = n(&p["fontSize"], 12.0).clamp(1.0, 1024.0);
        let text = (k == Kind::Text).then(|| Text {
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
        });
        if k == Kind::Text && entries(&p["textStyleRanges"]).count() > 1 {
            self.warn(
                "text-ranges",
                Some(&id),
                "Mixed text styles are approximated with the base style",
            );
        }
        if k == Kind::Text
            && (!matches!(s(&p["lineHeight"]), "" | "Auto" | "auto")
                || p["textAlign"] == "justified"
                || p["textCase"].as_str().is_some_and(|v| v != "original")
                || p["textDecoration"].as_str().is_some_and(|v| v != "none"))
        {
            self.warn(
                "typography",
                Some(&id),
                "Custom line height, justified alignment, text case or decoration is approximated",
            );
        }
        let properties = fields(&p["componentPropertyDefinitions"])
            .filter_map(|(name, v)| {
                let value = simple(&v["default"]);
                match (s(&v["type"]), value) {
                    ("boolean" | "text", Some(value)) => Some((name.clone(), value)),
                    _ => {
                        self.warn(
                            "component-property",
                            Some(&id),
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
        let metadata = &p["pluginData"];
        let mut mapping = self
            .mappings
            .get(&id)
            .or_else(|| self.mappings.get(&source.to_string()))
            .or_else(|| self.mappings.get(s(&raw["name"])))
            .cloned();
        if mapping.is_none()
            && let Some(value) = metadata["fig2slint.mapping"].as_str()
        {
            match serde_json::from_str(value) {
                Ok(v) => mapping = Some(v),
                Err(error) => self.warn(
                    "mapping",
                    Some(&id),
                    format!("Invalid fig2slint.mapping: {error}"),
                ),
            }
        }
        if mapping.is_none()
            && let Some(value) = metadata["fig2slint.semantic"].as_str()
        {
            match serde_json::from_value(json!(value)) {
                Ok(control) => {
                    mapping = Some(Mapping {
                        control,
                        style: WidgetStyle::Native,
                        label: None,
                    })
                }
                Err(_) => self.warn("mapping", Some(&id), format!("Unknown control {value:?}")),
            }
        }
        let grid = &d["gridCell"];
        let cell = (!grid.is_null()).then(|| Cell {
            row: index(&grid["row"], 0),
            column: index(&grid["column"], 0),
            row_span: index(&grid["rowSpan"], 1).max(1),
            column_span: index(&grid["columnSpan"], 1).max(1),
        });
        let mut bindings = string_fields(&p["boundVariables"]);
        if let Some(style) = p["styles"]["text"].as_str() {
            for key in ["fontSize", "fontFamily", "letterSpacing"] {
                let style_key = format!("style:{style}:{key}");
                if self.design.tokens.contains_key(&style_key) {
                    bindings.entry(key.into()).or_insert(style_key);
                }
            }
        }
        for field in ["fill", "stroke"] {
            if let Some(style) = p["styles"][field].as_str() {
                let style_key = format!("style:{style}:color");
                if self.design.tokens.contains_key(&style_key) {
                    bindings.entry(field.into()).or_insert(style_key);
                }
            }
        }
        let mut node = Node {
            id: id.clone(),
            source: source.to_string(),
            name: s(&raw["name"]).into(),
            kind: k,
            bounds: Bounds {
                x: number("x"),
                y: number("y"),
                width: number("width"),
                height: number("height"),
            },
            parent: parent.map(str::to_owned),
            children: vec![],
            visible: p["visible"] != false,
            opacity: n(&p["opacity"], 1.0).clamp(0.0, 1.0),
            rotation: number("rotation"),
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
            cell,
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
        };
        for child in entries(&raw["children"]) {
            let child_source = numeric_id(&child["id"])?;
            self.node(child, Some(&id), depth + 1)?;
            let child_id = self.ids[&child_source].clone();
            if k == Kind::Group {
                // FigCraft groups share the containing frame's coordinates.
                // Slint containers establish their own local coordinates.
                let child = self.design.nodes.get_mut(&child_id).unwrap();
                child.bounds.x -= node.bounds.x;
                child.bounds.y -= node.bounds.y;
            }
            node.children.push(child_id);
        }
        self.design.nodes.insert(id, node);
        Ok(())
    }

    fn read_tokens(&mut self, raw: &Json, styles: &Json) {
        for c in entries(&raw["collections"]) {
            let modes = entries(&c["modes"])
                .filter_map(|m| Some((m["id"].as_str()?.into(), m["name"].as_str()?.into())))
                .collect();
            self.design.collections.insert(
                s(&c["id"]).into(),
                Collection {
                    name: s(&c["name"]).into(),
                    modes,
                },
            );
        }
        for t in entries(&raw["variables"]) {
            let key = s(&t["id"]);
            let ty = match s(&t["resolvedType"]) {
                "color" => ValueType::Color,
                "number" => ValueType::Number,
                "string" => ValueType::String,
                "boolean" => ValueType::Bool,
                ty => {
                    self.warn(
                        "token-type",
                        None,
                        format!("Skipping token {key:?} of type {ty:?}"),
                    );
                    continue;
                }
            };
            let values = fields(&t["values"])
                .filter_map(|(mode, v)| {
                    let x = &v["value"];
                    let value = match s(&v["type"]) {
                        "alias" => x.as_str().map(|v| Value::Alias(v.into())),
                        "color" => color(x).map(Value::Color),
                        "number" => x
                            .as_f64()
                            .filter(|v| v.abs() <= 1_000_000.0)
                            .map(Value::Number),
                        "string" | "boolean" => simple(x),
                        _ => None,
                    };
                    if value.is_none() {
                        self.warn(
                            "token-value",
                            None,
                            format!("Token {key:?} has an unsupported value in {mode:?}"),
                        );
                    }
                    value.map(|value| (mode.clone(), value))
                })
                .collect();
            self.design.tokens.insert(
                key.into(),
                Token {
                    name: s(&t["name"]).into(),
                    collection: s(&t["collection"]).into(),
                    kind: ty,
                    values,
                },
            );
        }
        for style in entries(styles) {
            let id = s(&style["id"]);
            match s(&style["type"]) {
                "text" => {
                    let props = &style["style"];
                    let size = n(&props["font_size"], 12.0);
                    let spacing = &props["letter_spacing"];
                    let spacing = match s(&spacing["unit"]) {
                        "percent" => n(&spacing["value"], 0.0) * size / 100.0,
                        "px" => n(&spacing["value"], 0.0),
                        _ => 0.0,
                    };
                    for (key, value) in [
                        ("fontSize", Value::Number(size)),
                        ("fontFamily", Value::String(s(&props["font_family"]).into())),
                        ("letterSpacing", Value::Number(spacing)),
                    ] {
                        let ty = if key == "fontFamily" {
                            ValueType::String
                        } else {
                            ValueType::Number
                        };
                        let value = style["bound"][key]
                            .as_str()
                            .map_or(value, |id| Value::Alias(id.into()));
                        self.style_token(style, id, key, "Typography", ty, value);
                    }
                }
                "paint" => {
                    let paints: Vec<_> = entries(&style["paints"]).collect();
                    if let [paint] = paints.as_slice()
                        && paint["type"] == "solid"
                        && n(&paint["opacity"], 1.0) == 1.0
                        && let Some(color) = color(&paint["color"])
                    {
                        self.style_token(
                            style,
                            id,
                            "color",
                            "Paint styles",
                            ValueType::Color,
                            Value::Color(color),
                        );
                    }
                }
                "effect" | "grid" | "animation" => {
                    self.warn(
                        "style-type",
                        None,
                        format!("Style {:?} requires manual integration", style["name"]),
                    );
                }
                _ => {}
            }
        }
    }

    fn style_token(
        &mut self,
        style: &Json,
        id: &str,
        key: &str,
        name: &str,
        ty: ValueType,
        value: Value,
    ) {
        let collection = format!("fig2slint:style:{name}");
        self.design
            .collections
            .entry(collection.clone())
            .or_insert_with(|| Collection {
                name: name.into(),
                modes: vec![("default".into(), "Default".into())],
            });
        self.design.tokens.insert(
            format!("style:{id}:{key}"),
            Token {
                name: format!("{}/{key}", s(&style["name"])),
                collection,
                kind: ty,
                values: BTreeMap::from([("default".into(), value)]),
            },
        );
    }

    fn inherit_component_sets(&mut self) {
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

    fn resolve_components(&mut self) {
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

fn index(v: &Json, default: u32) -> u32 {
    v.as_u64().unwrap_or(default.into()).min(1024) as u32
}
fn string_fields(v: &Json) -> BTreeMap<String, Id> {
    fields(v)
        .filter_map(|(key, value)| Some((key.clone(), value.as_str()?.into())))
        .collect()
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
