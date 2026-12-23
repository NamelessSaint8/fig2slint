//! Local Slint compilation, offscreen rendering and dimension-matched image comparison.
use anyhow::{Context, Result, ensure};
use image::{ImageReader, Rgb, RgbImage};
use serde::Serialize;
use slint::{
    ComponentHandle, PhysicalSize, Rgb8Pixel,
    platform::{
        Platform, WindowAdapter,
        software_renderer::{MinimalSoftwareWindow, RepaintBufferType},
    },
};
use slint_interpreter::{CompilationResult, Compiler, DiagnosticLevel};
use std::{path::Path, rc::Rc};

#[derive(Debug, Serialize)]
pub struct Report {
    pub valid: bool,
    pub files: Vec<FileReport>,
}

#[derive(Debug, Serialize)]
pub struct FileReport {
    pub path: String,
    pub errors: Vec<String>,
    pub warnings: Vec<String>,
}

fn compile(path: &Path) -> CompilationResult {
    let mut compiler = Compiler::new();
    compiler.set_style("fluent".into());
    compiler.set_edition((1, 19));
    if path.ends_with("themes/tokens.slint") {
        let path = path.with_file_name("fig2slint-token-validation.slint");
        let source = r#"import { DesignTokens } from "tokens.slint";
            export component TokenValidation inherits Window {}"#;
        return spin_on::spin_on(compiler.build_from_source(source.into(), path));
    }
    spin_on::spin_on(compiler.build_from_path(path))
}

pub fn validate(paths: &[impl AsRef<Path>]) -> Report {
    let files: Vec<_> = paths
        .iter()
        .map(|p| {
            let path = p.as_ref();
            let mut file = FileReport {
                path: path.display().to_string(),
                errors: vec![],
                warnings: vec![],
            };
            for d in compile(path).diagnostics() {
                match d.level() {
                    DiagnosticLevel::Error => file.errors.push(d.to_string()),
                    _ => file.warnings.push(d.to_string()),
                }
            }
            file
        })
        .collect();
    Report {
        valid: !files.is_empty() && files.iter().all(|f| f.errors.is_empty()),
        files,
    }
}

struct SoftwarePlatform(Rc<MinimalSoftwareWindow>);
impl Platform for SoftwarePlatform {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
        Ok(self.0.clone())
    }
}

pub fn render(path: &Path, component: &str, size: (u32, u32), output: &Path) -> Result<()> {
    let (width, height) = size;
    check_dimensions(width, height)?;
    let compiled = compile(path);
    ensure!(
        !compiled.has_errors(),
        "Slint compilation failed: {}",
        compiled
            .diagnostics()
            .map(|d| d.to_string())
            .collect::<Vec<_>>()
            .join("\n")
    );
    let definition = compiled.component(component).with_context(|| {
        format!(
            "component {component:?} is not exported in {}",
            path.display()
        )
    })?;
    let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    slint::platform::set_platform(Box::new(SoftwarePlatform(window.clone())))?;
    let instance = definition.create()?;
    instance.show()?;
    instance.window().set_size(PhysicalSize::new(width, height));
    let mut pixels = vec![Rgb8Pixel::default(); (width * height) as usize];
    window.request_redraw();
    ensure!(
        window.draw_if_needed(|renderer| {
            renderer.render(&mut pixels, width as usize);
        }),
        "Slint produced no frame"
    );
    let image = RgbImage::from_fn(width, height, |x, y| {
        let p = pixels[(y * width + x) as usize];
        Rgb([p.r, p.g, p.b])
    });
    image.save_with_format(output, image::ImageFormat::Png)?;
    Ok(())
}

#[derive(Debug, Serialize)]
pub struct Comparison {
    pub width: u32,
    pub height: u32,
    pub mean_absolute_error: f64,
    pub changed_fraction: f64,
    pub threshold: u8,
}

pub fn compare(reference: &Path, actual: &Path, threshold: u8) -> Result<Comparison> {
    let read = |path: &Path| -> Result<RgbImage> {
        let reader = ImageReader::open(path)?.with_guessed_format()?;
        let (width, height) = reader.into_dimensions()?;
        check_dimensions(width, height)?;
        let mut reader = ImageReader::open(path)?.with_guessed_format()?;
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(8192);
        limits.max_image_height = Some(8192);
        limits.max_alloc = Some(128 * 1024 * 1024);
        reader.limits(limits);
        Ok(reader.decode()?.to_rgb8())
    };
    let a = read(reference)?;
    let b = read(actual)?;
    let (width, height) = a.dimensions();
    ensure!(
        a.dimensions() == b.dimensions(),
        "image dimensions differ: {:?} vs {:?}",
        a.dimensions(),
        b.dimensions()
    );
    let mut absolute = 0_u64;
    let mut changed = 0_u64;
    for (a, b) in a.pixels().zip(b.pixels()) {
        let diff = [
            a[0].abs_diff(b[0]),
            a[1].abs_diff(b[1]),
            a[2].abs_diff(b[2]),
        ];
        absolute += diff.into_iter().map(u64::from).sum::<u64>();
        changed += u64::from(diff.into_iter().any(|v| v > threshold));
    }
    let count = f64::from(width * height);
    Ok(Comparison {
        width,
        height,
        mean_absolute_error: absolute as f64 / (count * 3.0 * 255.0),
        changed_fraction: changed as f64 / count,
        threshold,
    })
}

fn check_dimensions(width: u32, height: u32) -> Result<()> {
    ensure!(
        width > 0
            && height > 0
            && width <= 8192
            && height <= 8192
            && u64::from(width) * u64::from(height) <= 16_777_216,
        "image dimensions exceed the pixel limit"
    );
    Ok(())
}
