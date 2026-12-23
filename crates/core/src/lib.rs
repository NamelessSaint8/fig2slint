//! Design interchange types and invariants shared by the native and WASM pipelines.
use anyhow::{Result, bail, ensure};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub const FORMAT: u32 = 1;
pub const MAX_INPUT: u64 = 128 * 1024 * 1024;
pub const MAX_ASSET: usize = 12 * 1024 * 1024;
pub const MAX_NODES: usize = 10_000;
pub const MAX_DEPTH: usize = 48;
pub type Id = String;
pub type Files = BTreeMap<String, Vec<u8>>;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Design {
    pub name: String,
    pub pages: Vec<Page>,
    pub nodes: BTreeMap<Id, Node>,
    pub tokens: BTreeMap<Id, Token>,
    pub collections: BTreeMap<Id, Collection>,
    #[serde(skip)]
    pub assets: BTreeMap<Id, Asset>,
    pub diagnostics: Vec<Diagnostic>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Page {
    pub id: Id,
    pub name: String,
    pub roots: Vec<Id>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Diagnostic {
    pub code: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub node: Option<Id>,
    pub message: String,
}

impl Diagnostic {
    pub fn warning(code: &str, node: Option<&str>, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            node: node.map(str::to_owned),
            message: message.into(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    Frame,
    Group,
    Rectangle,
    Ellipse,
    Text,
    Vector,
    Component,
    ComponentSet,
    Instance,
    Unknown,
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
pub struct Bounds {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Size {
    #[default]
    Fixed,
    Hug,
    Fill,
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
pub enum Anchor {
    #[default]
    Start,
    End,
    Center,
    Stretch,
    Scale,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub enum Flow {
    Horizontal,
    Vertical,
    Grid,
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
pub enum Align {
    #[default]
    Start,
    Center,
    End,
    SpaceBetween,
    SpaceAround,
    SpaceEvenly,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Layout {
    pub flow: Flow,
    pub gap: f64,
    pub cross_gap: f64,
    pub padding: [f64; 4],
    pub main: Align,
    pub cross: Align,
    pub columns: u32,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Cell {
    pub row: u32,
    pub column: u32,
    pub row_span: u32,
    pub column_span: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ImageRef {
    pub key: Id,
    pub fit: ImageFit,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ImageFit {
    Contain,
    Cover,
    Fill,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Text {
    pub value: String,
    pub family: String,
    pub size: f64,
    pub weight: u16,
    pub italic: bool,
    pub wrap: bool,
    pub elide: bool,
    pub align: Align,
    pub vertical: Align,
    pub letter_spacing: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Value {
    Color(String),
    Number(f64),
    String(String),
    Bool(bool),
    Image(Id),
    Alias(Id),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ValueType {
    Color,
    Number,
    String,
    Bool,
    Image,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Collection {
    pub name: String,
    pub modes: Vec<(Id, String)>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Token {
    pub name: String,
    pub collection: Id,
    pub kind: ValueType,
    pub values: BTreeMap<Id, Value>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Control {
    Button,
    Label,
    TextInput,
    PasswordInput,
    Checkbox,
    Radio,
    Switch,
    Dropdown,
    Slider,
    Progress,
    Dialog,
    Navigation,
    Tabs,
    List,
    Table,
    Card,
    Tooltip,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum WidgetStyle {
    Native,
    Custom,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Mapping {
    pub control: Control,
    pub style: WidgetStyle,
    #[serde(default)]
    pub label: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Node {
    pub id: Id,
    pub source: Id,
    pub name: String,
    pub kind: Kind,
    pub bounds: Bounds,
    pub parent: Option<Id>,
    pub children: Vec<Id>,
    pub visible: bool,
    pub opacity: f64,
    pub rotation: f64,
    pub clip: bool,
    pub fill: Option<String>,
    pub stroke: Option<String>,
    pub stroke_width: f64,
    pub radius: [f64; 4],
    pub image: Option<ImageRef>,
    pub vector: Option<Id>,
    pub text: Option<Text>,
    pub layout: Option<Layout>,
    pub sizing: [Size; 2],
    pub min: [Option<f64>; 2],
    pub max: [Option<f64>; 2],
    pub absolute: bool,
    pub anchors: [Anchor; 2],
    pub cell: Option<Cell>,
    pub component: Option<Id>,
    pub properties: BTreeMap<String, Value>,
    pub overrides: BTreeMap<String, Value>,
    pub text_property: Option<String>,
    pub visible_property: Option<String>,
    pub image_property: Option<String>,
    pub bindings: BTreeMap<String, Id>,
    pub modes: BTreeMap<Id, Id>,
    pub mapping: Option<Mapping>,
}

#[derive(Clone, Debug)]
pub struct Asset {
    pub format: String,
    pub bytes: Vec<u8>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Request {
    pub scope: Scope,
    pub generate_project: bool,
    #[serde(default)]
    pub mappings: BTreeMap<Id, Mapping>,
    #[serde(default)]
    pub assets: AssetOptions,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct AssetOptions {
    pub raster: bool,
    pub vector: VectorOutput,
}

impl Default for AssetOptions {
    fn default() -> Self {
        Self {
            raster: true,
            vector: VectorOutput::Native,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum VectorOutput {
    #[default]
    Native,
    Svg,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "kebab-case")]
pub enum Scope {
    #[default]
    Document,
    Selection(Vec<Id>),
    Frame(String),
    Page(String),
    Components,
    Tokens,
}

impl Design {
    pub fn resolve(&self, scope: &Scope) -> Result<Vec<Id>> {
        let screen = |id: &&Id| self.nodes.get(*id).is_some_and(|n| n.kind == Kind::Frame);
        let roots = || self.pages.iter().flat_map(|p| &p.roots);
        match scope {
            Scope::Document => Ok(roots().filter(screen).cloned().collect()),
            Scope::Page(query) => {
                let pages: Vec<_> = self
                    .pages
                    .iter()
                    .filter(|p| p.id == *query || p.name == *query)
                    .collect();
                ensure!(
                    pages.len() == 1,
                    "expected one page matching {query:?}, found {}",
                    pages.len()
                );
                Ok(pages[0].roots.iter().filter(screen).cloned().collect())
            }
            Scope::Frame(query) => {
                let nodes: Vec<_> = self
                    .nodes
                    .values()
                    .filter(|n| {
                        n.kind == Kind::Frame
                            && (&n.id == query || &n.source == query || &n.name == query)
                    })
                    .collect();
                ensure!(
                    nodes.len() == 1,
                    "expected one frame matching {query:?}, found {}",
                    nodes.len()
                );
                Ok(vec![nodes[0].id.clone()])
            }
            Scope::Selection(selected) => {
                ensure!(!selected.is_empty(), "select at least one frame or layer");
                let mut seen = BTreeSet::new();
                selected
                    .iter()
                    .map(|id| {
                        let node = self
                            .nodes
                            .get(id)
                            .or_else(|| self.nodes.values().find(|n| &n.source == id));
                        node.map(|n| n.id.clone())
                            .ok_or_else(|| anyhow::anyhow!("unknown selected layer {id:?}"))
                    })
                    .filter(|id| id.as_ref().map_or(true, |id| seen.insert(id.clone())))
                    .collect()
            }
            Scope::Components => Ok(self
                .nodes
                .values()
                .filter(|n| n.kind == Kind::Component)
                .map(|n| n.id.clone())
                .collect()),
            Scope::Tokens => Ok(vec![]),
        }
    }

    pub fn validate(&self) -> Result<()> {
        ensure!(
            self.nodes.len() <= MAX_NODES,
            "design exceeds {MAX_NODES} layers"
        );
        ensure!(
            self.tokens.len() <= 8192 && self.collections.len() <= 256,
            "design exceeds the token or collection limit"
        );
        ensure!(
            self.collections.values().all(|c| c.modes.len() <= 64),
            "variable collection exceeds the mode limit"
        );
        let typed_properties: usize = self
            .tokens
            .values()
            .map(|token| {
                self.collections
                    .get(&token.collection)
                    .map_or(1, |c| c.modes.len() + 1)
            })
            .sum();
        ensure!(
            typed_properties <= 32_768,
            "design exceeds the generated token property limit"
        );
        let mut seen = BTreeSet::new();
        for page in &self.pages {
            for root in &page.roots {
                self.visit(root, None, &mut seen)?;
            }
        }
        ensure!(
            seen.len() == self.nodes.len(),
            "design contains layers outside page trees"
        );
        Ok(())
    }

    fn visit(&self, root: &str, parent: Option<&str>, seen: &mut BTreeSet<Id>) -> Result<()> {
        let mut pending = vec![(root, parent, 0)];
        while let Some((id, parent, depth)) = pending.pop() {
            ensure!(
                depth <= MAX_DEPTH,
                "design exceeds {MAX_DEPTH} layers of nesting"
            );
            ensure!(seen.insert(id.into()), "duplicate or cyclic layer {id}");
            let node = self.validate_layer(id, parent)?;
            pending.extend(
                node.children
                    .iter()
                    .rev()
                    .map(|child| (child.as_str(), Some(id), depth + 1)),
            );
        }
        Ok(())
    }

    fn validate_layer(&self, id: &str, parent: Option<&str>) -> Result<&Node> {
        let Some(node) = self.nodes.get(id) else {
            bail!("missing layer {id}")
        };
        ensure!(
            node.parent.as_deref() == parent,
            "inconsistent parent of layer {id}"
        );
        ensure!(node.bounds.is_valid(), "invalid bounds for layer {id}");
        Ok(node)
    }
}

impl Bounds {
    fn is_valid(self) -> bool {
        let Self {
            x,
            y,
            width,
            height,
        } = self;
        let bounded = [x, y, width, height]
            .iter()
            .all(|v| v.is_finite() && v.abs() <= 1_000_000.0);
        bounded && width >= 0.0 && height >= 0.0
    }
}
