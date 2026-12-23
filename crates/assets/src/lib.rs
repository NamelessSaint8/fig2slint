//! Validate design assets and give every emitted resource a content-addressed path.
use anyhow::{Context, Result, bail, ensure};
use fig2slint_core::{Asset, Files, MAX_ASSET, VectorOutput};
use image::{ImageFormat, ImageReader};
use roxmltree::{Document, Node, ParsingOptions};
use sha2::{Digest, Sha256};
use std::io::Cursor;

pub fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

#[derive(Debug)]
pub enum Resource {
    File(String),
    Path {
        commands: String,
        fill: String,
        view: [f64; 4],
    },
}

pub fn prepare(asset: &Asset, files: &mut Files, vector: VectorOutput) -> Result<Resource> {
    ensure!(
        !asset.bytes.is_empty() && asset.bytes.len() <= MAX_ASSET,
        "asset is empty or exceeds the byte limit"
    );
    let extension = match asset.format.as_str() {
        "svg" => {
            let svg = svg(&asset.bytes)?;
            if matches!(vector, VectorOutput::Native)
                && let Some(path) = native_path(&svg)
            {
                return Ok(path);
            }
            "svg"
        }
        "png" => {
            raster(asset, ImageFormat::Png)?;
            "png"
        }
        "jpg" | "jpeg" => {
            raster(asset, ImageFormat::Jpeg)?;
            "jpg"
        }
        "webp" => {
            raster(asset, ImageFormat::WebP)?;
            "webp"
        }
        other => bail!("unsupported asset format {other:?}"),
    };
    let path = format!("assets/{}.{extension}", digest(&asset.bytes));
    files
        .entry(path.clone())
        .or_insert_with(|| asset.bytes.clone());
    Ok(Resource::File(path))
}

fn raster(asset: &Asset, expected: ImageFormat) -> Result<()> {
    let reader = ImageReader::new(Cursor::new(&asset.bytes)).with_guessed_format()?;
    ensure!(
        reader.format() == Some(expected),
        "image format does not match the bytes"
    );
    let (width, height) = reader.into_dimensions()?;
    verify_dimensions(f64::from(width), f64::from(height))
}

fn svg(bytes: &[u8]) -> Result<Document<'_>> {
    let options = ParsingOptions {
        allow_dtd: false,
        nodes_limit: 16_384,
        ..ParsingOptions::default()
    };
    let doc = Document::parse_with_options(std::str::from_utf8(bytes)?, options)?;
    verify_viewport(doc.root_element())?;
    for node in doc.descendants().filter(Node::is_element) {
        verify_svg_element(node)?;
    }
    Ok(doc)
}

fn verify_viewport(root: Node<'_, '_>) -> Result<()> {
    ensure!(
        root.tag_name().name() == "svg",
        "asset does not contain an SVG root"
    );
    let [_, _, width, height] = view_box(root).context("SVG requires a bounded viewBox")?;
    verify_dimensions(width, height).context("SVG exceeds the pixel limit")?;
    for key in ["width", "height"] {
        if let Some(value) = root.attribute(key) {
            let size: f64 = value
                .trim_end_matches("px")
                .parse()
                .context("invalid SVG size")?;
            ensure!(valid_edge(size), "invalid SVG size");
        }
    }
    Ok(())
}

fn verify_dimensions(width: f64, height: f64) -> Result<()> {
    ensure!(
        valid_edge(width) && valid_edge(height) && width * height <= 16_777_216.0,
        "image exceeds the pixel limit"
    );
    Ok(())
}

fn valid_edge(size: f64) -> bool {
    size > 0.0 && size <= 8192.0
}

fn verify_svg_element(node: Node<'_, '_>) -> Result<()> {
    ensure!(
        node.ancestors().take(65).count() < 65,
        "SVG nesting is too deep"
    );
    let tag = node.tag_name();
    ensure!(
        tag.namespace()
            .is_none_or(|ns| ns == "http://www.w3.org/2000/svg"),
        "unsupported SVG namespace"
    );
    ensure!(
        SVG_TAGS.contains(&tag.name()),
        "unsupported SVG element {}",
        tag.name()
    );
    for attr in node.attributes() {
        verify_svg_attr(attr.name(), attr.value().trim())?;
    }
    Ok(())
}

const SVG_TAGS: &[&str] = &[
    "svg",
    "g",
    "path",
    "rect",
    "circle",
    "ellipse",
    "line",
    "polyline",
    "polygon",
    "defs",
    "linearGradient",
    "radialGradient",
    "stop",
    "clipPath",
    "mask",
    "symbol",
    "use",
    "title",
    "desc",
];

fn verify_svg_attr(name: &str, value: &str) -> Result<()> {
    ensure!(
        !name.starts_with("on") && !matches!(name, "style" | "base"),
        "unsupported SVG attribute {name}"
    );
    if name == "href" {
        ensure!(fragment(value), "SVG references must name local IDs");
    }
    if value.to_ascii_lowercase().contains("url(") {
        let target = value.strip_prefix("url(").and_then(|v| v.strip_suffix(')'));
        ensure!(
            target.is_some_and(fragment),
            "SVG paint references must name local IDs"
        );
    }
    Ok(())
}

fn fragment(s: &str) -> bool {
    s.strip_prefix('#').is_some_and(|id| {
        !id.is_empty()
            && id
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "_-.:".contains(c))
    })
}

fn view_box(node: Node<'_, '_>) -> Option<[f64; 4]> {
    let values = node
        .attribute("viewBox")?
        .split(|c: char| c == ',' || c.is_ascii_whitespace())
        .filter(|v| !v.is_empty())
        .map(str::parse::<f64>)
        .collect::<Result<Vec<_>, _>>()
        .ok()?;
    let view: [f64; 4] = values.try_into().ok()?;
    (view.iter().all(|n| n.is_finite() && n.abs() <= 1_000_000.0) && view[2] > 0.0 && view[3] > 0.0)
        .then_some(view)
}

fn native_path(svg: &Document<'_>) -> Option<Resource> {
    let root = svg.root_element();
    let path = single_path(root)?;
    let view = view_box(root)?;
    let fill = path.attribute("fill")?;
    let commands = path.attribute("d")?;
    let valid = [
        supported_path_attributes(root, path),
        valid_path_color(fill),
        valid_commands(commands),
    ];
    valid.into_iter().all(|item| item).then(|| Resource::Path {
        commands: commands.into(),
        fill: fill.into(),
        view,
    })
}

fn single_path<'a, 'input>(root: Node<'a, 'input>) -> Option<Node<'a, 'input>> {
    let mut elements = root.descendants().skip(1).filter(Node::is_element);
    let path = elements.find(|node| !plain_group(*node))?;
    let only_path = elements.next().is_none() && path.tag_name().name() == "path";
    only_path.then_some(path)
}

fn plain_group(node: Node<'_, '_>) -> bool {
    node.has_tag_name(("http://www.w3.org/2000/svg", "g")) && node.attributes().len() == 0
}

fn supported_path_attributes(root: Node<'_, '_>, path: Node<'_, '_>) -> bool {
    let root_supported = root
        .attributes()
        .all(|a| matches!(a.name(), "width" | "height" | "viewBox" | "fill"));
    let path_supported = path
        .attributes()
        .all(|a| matches!(a.name(), "transform" | "d" | "fill"));
    let untransformed = path
        .attribute("transform")
        .is_none_or(|v| v == "matrix(1 0 0 1 0 0)");
    root_supported && path_supported && untransformed
}

fn valid_path_color(color: &str) -> bool {
    color.strip_prefix('#').is_some_and(|digits| {
        matches!(digits.len(), 6 | 8) && digits.bytes().all(|b| b.is_ascii_hexdigit())
    })
}

fn valid_commands(commands: &str) -> bool {
    let alphabet = b"MmLlHhVvCcSsQqTtAaZzEe.,+- \r\n\t";
    commands.len() <= 32_768
        && commands
            .bytes()
            .all(|b| b.is_ascii_digit() || alphabet.contains(&b))
}

/// Accept an explicitly supplied standalone OpenType or TrueType font.
pub fn font(bytes: Vec<u8>) -> Result<(String, Vec<u8>)> {
    ensure!(bytes.len() <= MAX_ASSET, "font exceeds the byte limit");
    let extension = match bytes.get(..4) {
        Some(b"OTTO") => "otf",
        Some(b"\x00\x01\x00\x00" | b"true") => "ttf",
        _ => bail!("font must be a standalone TrueType or OpenType face"),
    };
    ttf_parser::Face::parse(&bytes, 0).map_err(|e| anyhow::anyhow!("invalid font: {e}"))?;
    Ok((format!("assets/{}.{extension}", digest(&bytes)), bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asset(svg: &str) -> Asset {
        Asset {
            format: "svg".into(),
            bytes: svg.as_bytes().to_vec(),
        }
    }

    #[test]
    fn native_paths_and_svg_deduplication() {
        let plain = asset(
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10"><path d="M0 0 L10 10 Z" fill="#123456"/></svg>"##,
        );
        let layered = asset(
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10"><rect width="10" height="10"/><circle cx="5" cy="5" r="3"/></svg>"#,
        );
        let mut output = Files::new();
        assert!(matches!(
            prepare(&plain, &mut output, VectorOutput::Native).unwrap(),
            Resource::Path { .. }
        ));
        let Resource::File(first) = prepare(&layered, &mut output, VectorOutput::Native).unwrap()
        else {
            panic!("expected an asset")
        };
        let Resource::File(second) = prepare(&layered, &mut output, VectorOutput::Native).unwrap()
        else {
            panic!("expected an asset")
        };
        assert_eq!(first, second);
        assert_eq!(output.len(), 1);
    }

    #[test]
    fn asset_references_cannot_read_local_or_remote_files() {
        for markup in [
            r#"<use href="../private.svg"/>"#,
            r#"<path fill="url(https://invalid.example/image.svg)"/>"#,
            r#"<script>alert(1)</script>"#,
            r#"<path onload="anything"/>"#,
        ] {
            let mut output = Files::new();
            let a = asset(&format!(r#"<svg viewBox="0 0 10 10">{markup}</svg>"#));
            assert!(prepare(&a, &mut output, VectorOutput::Native).is_err());
            assert!(output.is_empty());
        }
    }
    #[test]
    fn retains_supported_raster_encodings_and_rejects_mismatched_headers() {
        let mut output = Files::new();
        for (name, format) in [("jpg", ImageFormat::Jpeg), ("webp", ImageFormat::WebP)] {
            let mut buffer = Cursor::new(Vec::new());
            image::DynamicImage::new_rgb8(3, 3)
                .write_to(&mut buffer, format)
                .unwrap();
            let asset = Asset {
                format: name.into(),
                bytes: buffer.into_inner(),
            };
            assert!(matches!(
                prepare(&asset, &mut output, VectorOutput::Native),
                Ok(Resource::File(_))
            ));
            let wrong = Asset {
                format: "png".into(),
                bytes: asset.bytes,
            };
            assert!(prepare(&wrong, &mut output, VectorOutput::Native).is_err());
        }
        assert!(
            prepare(
                &Asset {
                    format: "gif".into(),
                    bytes: vec![1]
                },
                &mut output,
                VectorOutput::Native
            )
            .is_err()
        );
    }

    #[test]
    fn rejects_fonts_without_a_supported_and_parseable_face() {
        assert!(font(b"ttcf".to_vec()).is_err());
        assert!(font(b"OTTO".to_vec()).is_err());
        assert!(font(b"\0\x01\0\0".to_vec()).is_err());
    }
}
