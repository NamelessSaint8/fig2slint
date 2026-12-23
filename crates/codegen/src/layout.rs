use super::*;

pub(super) fn place(
    generator: &mut Generator<'_>,
    node: &Node,
    placement: Placement<'_>,
    out: &mut Source,
    depth: usize,
    scope: &RenderScope<'_>,
) {
    if let Placement::Root = placement {
        out.line(depth, "x: 0px; y: 0px; width: 100%; height: 100%;");
        return;
    }
    let axes = [
        ("x", "width", "horizontal", node.bounds.x, node.bounds.width),
        ("y", "height", "vertical", node.bounds.y, node.bounds.height),
    ];
    for (axis, (position, size, direction, offset, length)) in axes.into_iter().enumerate() {
        let length_px = generator.length(node, size, length, scope, out);
        match placement {
            Placement::Fixed(parent) => {
                let extent = if axis == 0 {
                    parent.bounds.width
                } else {
                    parent.bounds.height
                };
                let trailing = extent - length - offset;
                let anchor = node.anchors[axis];
                let (x, w) = match anchor {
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
                };
                out.line(depth, format!("{position}: {x}; {size}: {w};"));
            }
            Placement::Flow { parent, cross, .. } => {
                let flow = parent.layout.as_ref().unwrap().flow;
                match node.sizing[axis] {
                    Size::Fixed => out.line(
                        depth,
                        format!("min-{size}: {length_px}; max-{size}: {length_px};"),
                    ),
                    Size::Hug => {
                        if node.text.is_some() && node.mapping.is_none() {
                            let label = format!("label-{}", short_hash(&node.id));
                            out.line(
                                depth,
                                format!("preferred-{size}: {label}.preferred-{size};"),
                            );
                        } else if node.layout.is_some()
                            && node.component.is_none()
                            && node.mapping.is_none()
                        {
                            let layout = layout_id(node);
                            out.line(
                                depth,
                                format!("preferred-{size}: {layout}.preferred-{size};"),
                            );
                        } else {
                            out.line(depth, format!("preferred-{size}: {length_px};"));
                        }
                        out.line(depth, format!("{direction}-stretch: 0;"));
                    }
                    Size::Fill => out.line(depth, format!("{direction}-stretch: 1;")),
                }
                if node.sizing[axis] != Size::Fixed {
                    let keys = if axis == 0 {
                        ("minWidth", "maxWidth")
                    } else {
                        ("minHeight", "maxHeight")
                    };
                    if let Some(value) = node.min[axis] {
                        let min = generator.length(node, keys.0, value, scope, out);
                        out.line(depth, format!("min-{size}: {min};"));
                    }
                    if let Some(value) = node.max[axis] {
                        let max = generator.length(
                            node,
                            keys.1,
                            value.max(node.min[axis].unwrap_or_default()),
                            scope,
                            out,
                        );
                        out.line(depth, format!("max-{size}: {max};"));
                    }
                }
                let cross_axis =
                    matches!((flow, axis), (Flow::Horizontal, 1) | (Flow::Vertical, 0));
                if cross_axis && cross && node.sizing[axis] == Size::Fill {
                    out.line(depth, "cross-axis-self-alignment: stretch;");
                }
            }
            Placement::Root => unreachable!(),
        }
    }
    if let Placement::Flow {
        cell: Some(cell), ..
    } = placement
    {
        out.line(depth, format!("row: {}; col: {};", cell.row, cell.column));
        if cell.row_span > 1 {
            out.line(depth, format!("rowspan: {};", cell.row_span));
        }
        if cell.column_span > 1 {
            out.line(depth, format!("colspan: {};", cell.column_span));
        }
    }
}

pub(super) fn children(
    generator: &mut Generator<'_>,
    node: &Node,
    out: &mut Source,
    depth: usize,
    scope: &RenderScope<'_>,
) {
    let Some(layout) = &node.layout else {
        for id in &node.children {
            generator.element(
                &generator.design.nodes[id],
                out,
                depth,
                Placement::Fixed(node),
                scope,
            );
        }
        return;
    };
    let name = match layout.flow {
        Flow::Horizontal => "HorizontalLayout",
        Flow::Vertical => "VerticalLayout",
        Flow::Grid => "GridLayout",
    };
    let cross = !matches!(layout.flow, Flow::Grid);
    out.line(depth, format!("{} := {name} {{", layout_id(node)));
    out.line(depth + 1, "x: 0px; y: 0px; width: 100%; height: 100%;");
    let gap = generator.length(node, "gap", layout.gap, scope, out);
    if cross {
        let main_axis = usize::from(matches!(layout.flow, Flow::Vertical));
        let fill = node.children.iter().any(|id| {
            let child = &generator.design.nodes[id];
            child.visible && !child.absolute && child.sizing[main_axis] == Size::Fill
        });
        let alignment = if fill { "stretch" } else { align(layout.main) };
        out.line(
            depth + 1,
            format!(
                "spacing: {gap}; alignment: {alignment}; cross-axis-alignment: {};",
                align(layout.cross)
            ),
        );
    } else {
        let row_gap = generator.length(node, "crossGap", layout.cross_gap, scope, out);
        out.line(
            depth + 1,
            format!("spacing-horizontal: {gap}; spacing-vertical: {row_gap};"),
        );
    }
    for ((side, key), value) in [
        ("top", "paddingTop"),
        ("right", "paddingRight"),
        ("bottom", "paddingBottom"),
        ("left", "paddingLeft"),
    ]
    .into_iter()
    .zip(layout.padding)
    {
        let amount = generator.length(node, key, value, scope, out);
        out.line(depth + 1, format!("padding-{side}: {amount};"));
    }
    let mut index = 0;
    for id in &node.children {
        let child = &generator.design.nodes[id];
        if child.absolute {
            continue;
        }
        let cell = if cross {
            None
        } else {
            Some(child.cell.unwrap_or(Cell {
                row: index / layout.columns,
                column: index % layout.columns,
                row_span: 1,
                column_span: 1,
            }))
        };
        generator.element(
            child,
            out,
            depth + 1,
            Placement::Flow {
                parent: node,
                cell,
                cross,
            },
            scope,
        );
        index += 1;
    }
    out.line(depth, "}");
    for id in &node.children {
        let child = &generator.design.nodes[id];
        if child.absolute {
            generator.element(child, out, depth, Placement::Fixed(node), scope);
        }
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
