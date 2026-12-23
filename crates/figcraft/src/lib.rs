//! Adapter for the command responses of FigCraft 0.21.0. The same snapshot is
//! consumed in the native CLI and in the plugin's WebAssembly sandbox.

mod components;
mod layer;
mod tokens;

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
        let mut followups = AssetCalls {
            vectors: cli,
            raster: self.request.assets.raster,
            calls: BTreeMap::new(),
        };
        for page in entries(&self.pages) {
            let id = numeric_id(&page["id"])?;
            followups.calls.insert(
                format!("page:{id}"),
                call("node.get", json!({"id":id,"depth":1,"fields":["id"]})),
            );
        }
        for node in entries(&self.context["nodes"]) {
            followups.visit(node, 0)?;
        }
        ensure!(
            followups.calls.len() <= 2048,
            "design exceeds the asset and page request limit"
        );
        Ok(followups.calls.into_iter().collect())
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
        self.warn_document_properties(&mut adapter);
        adapter.read_connections(&self.connections);
        for raw in entries(&self.context["nodes"]) {
            adapter.node(raw, None, 0)?;
        }
        adapter.design.pages = entries(&self.pages)
            .map(|raw| self.read_page(raw, &adapter.ids))
            .collect::<Result<_>>()?;
        adapter.read_assets(&self.assets)?;
        adapter.inherit_component_sets();
        adapter.resolve_components();
        adapter.design.validate()?;
        Ok(adapter.design)
    }

    fn warn_document_properties(&self, adapter: &mut Adapter) {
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
    }

    fn read_page(&self, raw: &Json, ids: &BTreeMap<u64, Id>) -> Result<Page> {
        let source = numeric_id(&raw["id"])?;
        let id = source.to_string();
        let page = self
            .page_roots
            .get(&id)
            .with_context(|| format!("missing roots for page {id}"))?;
        ensure!(
            numeric_id(&page["id"])? == source,
            "page response ID mismatch for {id}"
        );
        let roots = entries(&page["children"])
            .map(|v| {
                let id = numeric_id(&v["id"])?;
                ids.get(&id)
                    .cloned()
                    .with_context(|| format!("missing top-level layer {id}"))
            })
            .collect::<Result<_>>()?;
        Ok(Page {
            id,
            name: s(&raw["name"]).into(),
            roots,
        })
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

struct AssetCalls {
    vectors: bool,
    raster: bool,
    calls: BTreeMap<Id, Call>,
}

impl AssetCalls {
    fn visit(&mut self, raw: &Json, depth: usize) -> Result<()> {
        ensure!(depth <= MAX_DEPTH, "FigCraft snapshot is too deeply nested");
        if self.raster {
            self.image_calls(&raw["explicit"]["fills"]);
        }
        if self.vectors {
            self.vector_call(raw)?;
        }
        for child in entries(&raw["children"]) {
            self.visit(child, depth + 1)?;
        }
        Ok(())
    }

    fn image_calls(&mut self, fills: &Json) {
        let images = entries(fills)
            .filter(|paint| paint["visible"] != false)
            .filter(|paint| paint["type"] == "image")
            .filter_map(|paint| paint["image"].as_str());
        for image in images {
            self.calls
                .entry(format!("image:{image}"))
                .or_insert_with(|| call("image.data", json!({"image":image})));
        }
    }

    fn vector_call(&mut self, raw: &Json) -> Result<()> {
        if !is_vector(s(&raw["type"])) {
            return Ok(());
        }
        let id = numeric_id(&raw["id"])?;
        self.calls.insert(
            format!("vector:{id}"),
            call(
                "file.export",
                json!({
                    "ids":[id], "format":"svg", "includeBoundingBox":true
                }),
            ),
        );
        Ok(())
    }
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

    fn read_connections(&mut self, connections: &Json) {
        for entry in entries(&connections["components"]) {
            let Some(id) = entry["id"].as_u64() else {
                continue;
            };
            let mapped = entry["mapped"] == true;
            for link in entries(&entry["links"]) {
                self.read_connection(id, s(&link["notes"]), mapped);
            }
        }
    }

    fn read_connection(&mut self, id: u64, notes: &str, mapped: bool) {
        match notes.strip_prefix("fig2slint:") {
            Some(mapping) => match serde_json::from_str(mapping.trim()) {
                Ok(mapping) => {
                    self.mappings.entry(id.to_string()).or_insert(mapping);
                }
                Err(error) => self.warn(
                    "mapping",
                    None,
                    format!("Code connection for {id}: {error}"),
                ),
            },
            None if mapped => self.warn(
                "code-connection",
                None,
                format!("Code connection for {id} needs an explicit Fig2Slint mapping"),
            ),
            None => {}
        }
    }

    fn read_assets(&mut self, assets: &BTreeMap<Id, Json>) -> Result<()> {
        let mut total = 0;
        for (key, raw) in assets {
            let format = s(&raw["format"]);
            let encoded = s(&raw["data"]);
            if format.is_empty() || encoded.len() > MAX_ASSET.div_ceil(3) * 4 {
                self.warn(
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
            self.design.assets.insert(
                key.clone(),
                Asset {
                    format: format.into(),
                    bytes,
                },
            );
        }
        Ok(())
    }
}

fn string_fields(v: &Json) -> BTreeMap<String, Id> {
    fields(v)
        .filter_map(|(key, value)| Some((key.clone(), value.as_str()?.into())))
        .collect()
}
