use super::*;

pub(super) struct Writer<'a, 'design, 'scope> {
    generator: &'a mut Generator<'design>,
    out: &'a mut Source,
    depth: usize,
    scope: &'a RenderScope<'scope>,
}

#[derive(Clone, Copy)]
enum Axis {
    Horizontal,
    Vertical,
}

impl Axis {
    fn index(self) -> usize {
        usize::from(matches!(self, Self::Vertical))
    }

    fn position(self) -> &'static str {
        match self {
            Self::Horizontal => "x",
            Self::Vertical => "y",
        }
    }

    fn size(self) -> &'static str {
        match self {
            Self::Horizontal => "width",
            Self::Vertical => "height",
        }
    }

    fn direction(self) -> &'static str {
        match self {
            Self::Horizontal => "horizontal",
            Self::Vertical => "vertical",
        }
    }

    fn limits(self) -> (&'static str, &'static str) {
        match self {
            Self::Horizontal => ("minWidth", "maxWidth"),
            Self::Vertical => ("minHeight", "maxHeight"),
        }
    }

    fn dimensions(self, bounds: Bounds) -> (f64, f64) {
        match self {
            Self::Horizontal => (bounds.x, bounds.width),
            Self::Vertical => (bounds.y, bounds.height),
        }
    }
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

    pub(super) fn place(&mut self, node: &Node, placement: Placement<'_>) {
        match placement {
            Placement::Root => self
                .out
                .line(self.depth, "x: 0px; y: 0px; width: 100%; height: 100%;"),
            Placement::Fixed(parent) => self.fixed(node, parent),
            Placement::Flow {
                parent,
                cell,
                cross,
            } => {
                self.flow_size(node, parent, cross);
                if let Some(cell) = cell {
                    self.grid_cell(cell);
                }
            }
        }
    }

    fn fixed(&mut self, node: &Node, parent: &Node) {
        for axis in [Axis::Horizontal, Axis::Vertical] {
            let size = axis.size();
            let (offset, length) = axis.dimensions(node.bounds);
            let (_, extent) = axis.dimensions(parent.bounds);
            let length_px = self.generator.length(
                node,
                size,
                length,
                BoundSource {
                    scope: self.scope,
                    out: self.out,
                },
            );
            let (x, w) = fixed_axis(
                node.anchors[axis.index()],
                size,
                (offset, length, extent),
                length_px,
            );
            self.out.line(
                self.depth,
                format!("{}: {x}; {size}: {w};", axis.position()),
            );
        }
    }

    fn flow_size(&mut self, node: &Node, parent: &Node, cross: bool) {
        for axis in [Axis::Horizontal, Axis::Vertical] {
            let index = axis.index();
            let sizing = node.sizing[index];
            let size = axis.size();
            let direction = axis.direction();
            let (_, length) = axis.dimensions(node.bounds);
            let length_px = self.generator.length(
                node,
                size,
                length,
                BoundSource {
                    scope: self.scope,
                    out: self.out,
                },
            );
            match sizing {
                Size::Fixed => self.out.line(
                    self.depth,
                    format!("min-{size}: {length_px}; max-{size}: {length_px};"),
                ),
                Size::Hug => self.hug(node, axis, &length_px),
                Size::Fill => self
                    .out
                    .line(self.depth, format!("{direction}-stretch: 1;")),
            }
            if sizing != Size::Fixed {
                self.explicit_limits(node, axis);
            }
            let flow = parent.layout.as_ref().unwrap().flow;
            if cross_axis_stretch(cross, sizing, flow, axis) {
                self.out
                    .line(self.depth, "cross-axis-self-alignment: stretch;");
            }
        }
    }

    fn hug(&mut self, node: &Node, axis: Axis, size_px: &str) {
        let size = axis.size();
        let content = intrinsic_size(node, size).unwrap_or_else(|| size_px.into());
        self.out
            .line(self.depth, format!("preferred-{size}: {content};"));
        self.out
            .line(self.depth, format!("{}-stretch: 0;", axis.direction()));
    }

    fn explicit_limits(&mut self, node: &Node, axis: Axis) {
        let index = axis.index();
        let (min, max) = axis.limits();
        if let Some(value) = node.min[index] {
            let minimum = self.generator.length(
                node,
                min,
                value,
                BoundSource {
                    scope: self.scope,
                    out: self.out,
                },
            );
            self.out
                .line(self.depth, format!("min-{}: {minimum};", axis.size()));
        }
        if let Some(value) = node.max[index] {
            let value = value.max(node.min[index].unwrap_or_default());
            let maximum = self.generator.length(
                node,
                max,
                value,
                BoundSource {
                    scope: self.scope,
                    out: self.out,
                },
            );
            self.out
                .line(self.depth, format!("max-{}: {maximum};", axis.size()));
        }
    }

    fn grid_cell(&mut self, cell: Cell) {
        self.out.line(
            self.depth,
            format!("row: {}; col: {};", cell.row, cell.column),
        );
        if cell.row_span > 1 {
            self.out
                .line(self.depth, format!("rowspan: {};", cell.row_span));
        }
        if cell.column_span > 1 {
            self.out
                .line(self.depth, format!("colspan: {};", cell.column_span));
        }
    }

    pub(super) fn children(&mut self, node: &Node) {
        if let Some(layout) = &node.layout {
            self.flow_children(node, layout);
        }
        self.overlays(node);
    }

    fn flow_children(&mut self, node: &Node, layout: &Layout) {
        let name = layout_name(layout.flow);
        let cross = !matches!(layout.flow, Flow::Grid);
        self.out
            .line(self.depth, format!("{} := {name} {{", layout_id(node)));
        self.out
            .line(self.depth + 1, "x: 0px; y: 0px; width: 100%; height: 100%;");
        self.layout_rules(node, layout, cross);
        let items = node
            .children
            .iter()
            .map(|id| &self.generator.design.nodes[id])
            .filter(|child| !child.absolute);
        for (index, child) in items.enumerate() {
            let cell = (!cross).then(|| {
                child
                    .cell
                    .unwrap_or_else(|| auto_cell(index, layout.columns))
            });
            let placement = Placement::Flow {
                parent: node,
                cell,
                cross,
            };
            render::Writer::new(self.generator, self.out, self.depth + 1, self.scope)
                .element(child, placement);
        }
        self.out.line(self.depth, "}");
    }

    fn layout_rules(&mut self, node: &Node, layout: &Layout, cross: bool) {
        let gap = self.generator.length(
            node,
            "gap",
            layout.gap,
            BoundSource {
                scope: self.scope,
                out: self.out,
            },
        );
        let spacing = if cross {
            let main_axis = usize::from(matches!(layout.flow, Flow::Vertical));
            let fill = node
                .children
                .iter()
                .any(|id| fills(&self.generator.design.nodes[id], main_axis));
            let alignment = if fill { "stretch" } else { align(layout.main) };
            format!(
                "spacing: {gap}; alignment: {alignment}; cross-axis-alignment: {};",
                align(layout.cross)
            )
        } else {
            let row_gap = self.generator.length(
                node,
                "crossGap",
                layout.cross_gap,
                BoundSource {
                    scope: self.scope,
                    out: self.out,
                },
            );
            format!("spacing-horizontal: {gap}; spacing-vertical: {row_gap};")
        };
        self.out.line(self.depth + 1, spacing);
        for ((side, key), value) in [
            ("top", "paddingTop"),
            ("right", "paddingRight"),
            ("bottom", "paddingBottom"),
            ("left", "paddingLeft"),
        ]
        .into_iter()
        .zip(layout.padding)
        {
            let amount = self.generator.length(
                node,
                key,
                value,
                BoundSource {
                    scope: self.scope,
                    out: self.out,
                },
            );
            self.out
                .line(self.depth + 1, format!("padding-{side}: {amount};"));
        }
    }

    fn overlays(&mut self, node: &Node) {
        for id in &node.children {
            let child = &self.generator.design.nodes[id];
            if child.absolute || node.layout.is_none() {
                render::Writer::new(self.generator, self.out, self.depth, self.scope)
                    .element(child, Placement::Fixed(node));
            }
        }
    }
}

fn fixed_axis(
    anchor: Anchor,
    size: &str,
    dimensions: (f64, f64, f64),
    length_px: String,
) -> (String, String) {
    let (offset, length, extent) = dimensions;
    let trailing = extent - length - offset;
    match anchor {
        Anchor::End => (
            format!("parent.{size} - self.{size} - {}", px(trailing)),
            length_px,
        ),
        Anchor::Center => (
            format!(
                "(parent.{size} - self.{size}) / 2 + {}",
                px(offset - (extent - length) / 2.0)
            ),
            length_px,
        ),
        Anchor::Stretch => (
            px(offset),
            format!("max(0px, parent.{size} - {})", px(offset + trailing)),
        ),
        Anchor::Scale if extent > 0.0 => (
            format!("parent.{size} * {}", number(offset / extent)),
            format!("parent.{size} * {}", number(length / extent)),
        ),
        _ => (px(offset), length_px),
    }
}

fn intrinsic_size(node: &Node, size: &str) -> Option<String> {
    if node.mapping.is_some() {
        return None;
    }
    if node.text.is_some() {
        let id = short_hash(&node.id);
        return Some(format!("label-{id}.preferred-{size}"));
    }
    if node.layout.is_some() && node.component.is_none() {
        return Some(format!("{}.preferred-{size}", layout_id(node)));
    }
    None
}

fn cross_axis_stretch(cross: bool, sizing: Size, flow: Flow, axis: Axis) -> bool {
    matches!(
        (cross, sizing, flow, axis),
        (true, Size::Fill, Flow::Horizontal, Axis::Vertical)
            | (true, Size::Fill, Flow::Vertical, Axis::Horizontal)
    )
}

fn fills(child: &Node, axis: usize) -> bool {
    child.visible && !child.absolute && child.sizing[axis] == Size::Fill
}

fn auto_cell(index: usize, columns: u32) -> Cell {
    let index = index as u32;
    let columns = columns.max(1);
    Cell {
        row: index / columns,
        column: index % columns,
        row_span: 1,
        column_span: 1,
    }
}

fn layout_name(flow: Flow) -> &'static str {
    match flow {
        Flow::Horizontal => "HorizontalLayout",
        Flow::Vertical => "VerticalLayout",
        Flow::Grid => "GridLayout",
    }
}

fn align(align: Align) -> &'static str {
    match align {
        Align::Start => "start",
        Align::Center => "center",
        Align::End => "end",
        Align::SpaceBetween => "space-between",
        Align::SpaceAround => "space-around",
        Align::SpaceEvenly => "space-evenly",
    }
}

fn layout_id(node: &Node) -> String {
    format!("layout-{}", short_hash(&node.id))
}
