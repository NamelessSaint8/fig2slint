use serde_json::{Value, json};
use slint::{
    ComponentHandle, LogicalPosition, PhysicalSize, Rgb8Pixel,
    platform::{
        Platform, PointerEventButton, WindowAdapter, WindowEvent,
        software_renderer::{MinimalSoftwareWindow, RepaintBufferType},
    },
};
use slint_interpreter::{Compiler, Value as SlintValue};
use std::collections::BTreeMap;
use std::{
    cell::RefCell,
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
    rc::Rc,
};

fn fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/workspace.figcraft")
}

fn cli() -> Option<PathBuf> {
    let cli = std::env::var_os("FIGCRAFT_CLI")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/Applications/FigCraft.app/Contents/MacOS/figcraft-cli"));
    if cli.is_file() {
        Some(cli)
    } else {
        let success = Command::new(&cli)
            .arg("--version")
            .output()
            .is_ok_and(|o| o.status.success());
        if success {
            Some(cli)
        } else {
            eprintln!("Skipping FigCraft integration test: set FIGCRAFT_CLI");
            None
        }
    }
}

fn run(cli: &Path, input: &Path, root: &Path, (operation, flags): (&str, &[&str])) -> Output {
    Command::new(env!("CARGO_BIN_EXE_fig2slint"))
        .arg("--json")
        .arg("--figcraft-cli")
        .arg(cli)
        .arg(operation)
        .arg(input)
        .arg("--output")
        .arg(root)
        .args(flags)
        .output()
        .unwrap()
}

fn decode(output: &Output, code: i32) -> Value {
    assert_eq!(
        output.status.code(),
        Some(code),
        "stdout: {}\nstderr: {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}

#[test]
fn complete_project_compiles_reuses_components_and_syncs_without_touching_rust() {
    let Some(cli) = cli() else {
        return;
    };
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("project");
    let fixture = fixture();
    let first = decode(
        &run(&cli, &fixture, &root, ("export", &["--generate-project"])),
        0,
    );
    assert_eq!(first["screens"].as_array().unwrap().len(), 3);
    assert_eq!(first["validation"]["valid"], true);
    let manifest = root.join("fig2slint.lock.json");
    let original_manifest = fs::read(&manifest).unwrap();
    let dashboard = dashboard(&first);
    let dashboard_file = root.join(dashboard["file"].as_str().unwrap());
    let generated = fs::read_to_string(&dashboard_file).unwrap();
    assert_dashboard(&root, &generated);
    let rust = root.join("src/main.rs");
    let handwritten = b"fn main() { println!(\"handwritten\"); }\n";
    fs::write(&rust, handwritten).unwrap();
    let second = decode(
        &run(&cli, &fixture, &root, ("sync", &["--generate-project"])),
        0,
    );
    assert!(
        second["changes"]
            .as_array()
            .unwrap()
            .iter()
            .all(|change| matches!(
                change["action"].as_str(),
                Some("unchanged" | "keep-handwritten")
            ))
    );
    assert_eq!(fs::read(&manifest).unwrap(), original_manifest);

    let commands = json!([{
        "command":"node.set","params":{"ids":[2],"props":{"name":"Renamed dashboard","paddingLeft":32}}
    }]);
    let edited = write_design(&cli, temp.path(), &commands, Some(&fixture));
    let plan = decode(
        &run(&cli, &edited, &root, ("sync", &["--dry-run", "--diff"])),
        0,
    );
    assert_eq!(plan["applied"], false);
    assert!(plan["changes"].as_array().unwrap().iter().any(|change| {
        change["path"] == dashboard["file"]
            && change["action"] == "update"
            && change["diff"]
                .as_str()
                .unwrap()
                .contains("+        padding-left: 32px;")
    }));
    assert_eq!(fs::read_to_string(&dashboard_file).unwrap(), generated);
    decode(
        &run(&cli, &edited, &root, ("sync", &["--generate-project"])),
        0,
    );
    let new_sources = fs::read_to_string(&dashboard_file).unwrap();
    assert!(new_sources.contains("padding-left: 32px;"));
    assert_eq!(fs::read(&rust).unwrap(), handwritten);

    assert_manual_edits_survive(&cli, &root, &edited, &dashboard_file);
    assert_eq!(fs::read(&rust).unwrap(), handwritten);
}

fn dashboard(report: &Value) -> &Value {
    report["screens"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["label"] == "Dashboard")
        .unwrap()
}

fn assert_dashboard(root: &Path, generated: &str) {
    assert_eq!(generated.matches("UiMetricCard").count(), 3);
    for syntax in [
        "HorizontalLayout",
        "VerticalLayout",
        "cross-axis-self-alignment",
        "DesignTokens",
        "Path {",
        "@image-url",
        ": \"108\"",
        ": false;",
    ] {
        assert!(generated.contains(syntax), "missing {syntax:?}");
    }
    assert_eq!(fs::read_dir(root.join("assets")).unwrap().count(), 1);
}

fn assert_manual_edits_survive(cli: &Path, root: &Path, edited: &Path, dashboard: &Path) {
    let mut text = fs::read_to_string(dashboard).unwrap();
    text.push_str("\n// handwritten conflict\n");
    fs::write(dashboard, &text).unwrap();
    decode(&run(cli, &fixture(), root, ("sync", &[])), 4);
    assert_eq!(fs::read_to_string(dashboard).unwrap(), text);
    decode(
        &run(cli, edited, root, ("sync", &["--tokens", "--prune"])),
        4,
    );
    assert_eq!(fs::read_to_string(dashboard).unwrap(), text);
}

fn write_design(cli: &Path, directory: &Path, commands: &Value, input: Option<&Path>) -> PathBuf {
    let script = directory.join("commands.json");
    let design = directory.join("edited.figcraft");
    fs::write(&script, commands.to_string()).unwrap();
    let mut process = Command::new(cli);
    process.arg("run").arg(&script).arg("--out").arg(&design);
    if let Some(input) = input {
        process.arg("--in").arg(input);
    }
    let output = process.output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    design
}

struct TestPlatform(Rc<MinimalSoftwareWindow>);
impl Platform for TestPlatform {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
        Ok(self.0.clone())
    }
}

#[test]
fn real_slint_window_resizes_activates_a_mapped_button_and_switches_theme() {
    let Some(cli) = cli() else {
        return;
    };
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("project");
    decode(&run(&cli, &fixture(), &root, ("export", &[])), 0);
    let mut compiler = Compiler::new();
    compiler.set_style("fluent".into());
    compiler.set_edition((1, 19));
    let compiled = spin_on::spin_on(compiler.build_from_path(root.join("ui/app.slint")));
    assert!(!compiled.has_errors());
    let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    slint::platform::set_platform(Box::new(TestPlatform(window.clone()))).unwrap();
    let def = compiled.component("App").unwrap();
    let app = def.create().unwrap();
    app.show().unwrap();
    let actions = Rc::new(RefCell::new(Vec::new()));
    let observed = actions.clone();
    app.set_callback("activated", move |args| {
        observed.borrow_mut().push(args[0].clone());
        SlintValue::Void
    })
    .unwrap();
    let render = |width: u32, height: u32| {
        app.window().set_size(PhysicalSize::new(width, height));
        assert_eq!(app.window().size(), PhysicalSize::new(width, height));
        let mut pixels = vec![Rgb8Pixel::default(); (width * height) as usize];
        window.request_redraw();
        assert!(window.draw_if_needed(|r| {
            r.render(&mut pixels, width as usize);
        }));
        pixels
    };
    let light = render(880, 600);
    let tokens = fs::read_to_string(root.join("ui/generated/themes/tokens.slint")).unwrap();
    select_dark_palette(&app, &tokens);
    let resized = render(704, 480);
    assert_ne!(
        light[0], resized[0],
        "theme alias should change the background"
    );
    press(app.window(), LogicalPosition::new(80., 480. - 18.));
    assert_eq!(
        actions.borrow().len(),
        1,
        "mapped control should emit activation"
    );
    assert!(
        format!("{:?}", actions.borrow()[0]).contains('/'),
        "activation should include the instance path"
    );
}

fn select_dark_palette(app: &slint_interpreter::ComponentInstance, tokens: &str) {
    let enum_line = tokens
        .lines()
        .find(|line| line.starts_with("export enum ModePalette"))
        .unwrap();
    let enum_type = enum_line.split_whitespace().nth(2).unwrap();
    let dark = enum_line
        .split_whitespace()
        .find(|v| v.starts_with("dark-"))
        .unwrap();
    let field = tokens
        .lines()
        .find_map(|line| {
            line.trim()
                .split_once("> active-palette-")
                .map(|(_, v)| format!("active-palette-{}", v.split(':').next().unwrap()))
        })
        .unwrap();
    app.set_global_property(
        "DesignTokens",
        &field,
        SlintValue::EnumerationValue(enum_type.into(), dark.into()),
    )
    .unwrap();
}

fn press(window: &slint::Window, position: LogicalPosition) {
    window.dispatch_event(WindowEvent::PointerPressed {
        position,
        button: PointerEventButton::Left,
    });
    window.dispatch_event(WindowEvent::PointerReleased {
        position,
        button: PointerEventButton::Left,
    });
}

#[test]
fn rejects_malformed_snapshot_and_output_symlinks() {
    let temp = tempfile::tempdir().unwrap();
    let source = temp.path().join("broken.json");
    fs::write(&source, b"{\"format\":999}").unwrap();
    let root = temp.path().join("out");
    let result = decode(
        &run(Path::new("unused"), &source, &root, ("export", &[])),
        1,
    );
    assert!(result["error"].as_str().unwrap().contains("snapshot"));
    assert!(!root.exists());
    #[cfg(unix)]
    if let Some(cli) = cli() {
        fs::create_dir_all(&root).unwrap();
        let other = temp.path().join("other");
        fs::create_dir(&other).unwrap();
        std::os::unix::fs::symlink(&other, root.join("ui")).unwrap();
        let result = decode(&run(&cli, &fixture(), &root, ("export", &["--dry-run"])), 1);
        assert!(result["error"].as_str().unwrap().contains("symlink"));
        assert_eq!(fs::read_dir(other).unwrap().count(), 0);
    }
}

#[test]
fn named_variants_nested_instances_and_unbound_image_overrides() {
    let Some(cli) = cli() else {
        return;
    };
    let temp = tempfile::tempdir().unwrap();
    let design = write_design(&cli, temp.path(), &variant_commands(), None);
    let root = temp.path().join("project");
    let export = decode(&run(&cli, &design, &root, ("export", &[])), 0);
    let screen = root.join(export["screens"][0]["file"].as_str().unwrap());
    let generated = fs::read_to_string(screen).unwrap();
    assert!(generated.contains("UiNestedWrapper"));
    assert!(
        generated.contains("@image-url"),
        "instance should pass an image property"
    );
    let mut definitions = BTreeMap::new();
    for file in fs::read_dir(root.join("ui/generated/components"))
        .unwrap()
        .flatten()
    {
        let name = file.file_name().into_string().unwrap();
        definitions.insert(name, fs::read_to_string(file.path()).unwrap());
    }
    let wrapper = definitions
        .iter()
        .find(|(key, _)| key.starts_with("nested-wrapper"))
        .unwrap()
        .1;
    assert!(wrapper.contains("UiStateSelected"));
    assert!(
        definitions
            .values()
            .any(|v| v.contains("in property <image>"))
    );
    assert!(
        definitions
            .values()
            .any(|v| v.contains("DesignTokens.state-text-fontsize"))
    );
    assert_eq!(fs::read_dir(root.join("assets")).unwrap().count(), 2);
}

fn variant_commands() -> Value {
    use base64::{Engine, engine::general_purpose::STANDARD};
    use image::{DynamicImage, ImageFormat, Rgb, RgbImage};
    use std::io::Cursor;

    let encode = |color| {
        let mut bytes = Cursor::new(vec![]);
        DynamicImage::ImageRgb8(RgbImage::from_pixel(8, 8, Rgb(color)))
            .write_to(&mut bytes, ImageFormat::Png)
            .unwrap();
        STANDARD.encode(bytes.into_inner())
    };
    json!([
        {"command":"node.create","as":"screen","params":{"type":"frame","name":"Variant screen","width":400,"height":260}},
        {"command":"node.create","as":"base","params":{"type":"component","name":"State=Default","x":500,"width":120,"height":60,
            "children":[{"type":"text","name":"State label","text":"Default"}]}},
        {"command":"component.addVariant","as":"selected","params":{"id":{"$ref":"base"},"property":"State","value":"Selected"}},
        {"command":"node.create","as":"wrap","params":{"type":"component","name":"Nested wrapper","x":650,"width":200,"height":100}},
        {"command":"instance.create","params":{"component":{"$ref":"selected"},"parent":{"$ref":"wrap"}}},
        {"command":"instance.create","params":{"component":{"$ref":"wrap"},"parent":{"$ref":"screen"}}},
        {"command":"node.create","as":"card","params":{"type":"component","name":"Cover with image","x":650,"y":150,"width":120,"height":80}},
        {"command":"node.create","as":"photo","params":{"type":"rectangle","name":"Photo","parent":{"$ref":"card"},"width":100,"height":60,"props":{"fill":"none"}}},
        {"command":"image.place","params":{"target":{"$ref":"photo"},"data":encode([28,120,110]),"mode":"fit"}},
        {"command":"instance.create","as":"cover","params":{"component":{"$ref":"card"},"parent":{"$ref":"screen"},"y":120}},
        {"command":"node.get","as":"contents","params":{"id":{"$ref":"cover"}}},
        {"command":"image.place","params":{"target":{"$ref":"contents","field":"children/0/id"},"data":encode([160,100,60]),"mode":"fit"}},
        {"command":"style.create","as":"type-style","params":{"type":"text","name":"State text","from":{"$ref":"base","field":"children/0/id"}}},
        {"command":"style.apply","params":{"ids":[{"$ref":"base","field":"children/0/id"}],"style":{"$ref":"type-style"}}}
    ])
}
