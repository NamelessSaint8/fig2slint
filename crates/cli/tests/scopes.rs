use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
};

struct Fixture {
    home: tempfile::TempDir,
    input: PathBuf,
    cli: PathBuf,
}

impl Fixture {
    fn open() -> Option<Self> {
        let cli = std::env::var_os("FIGCRAFT_CLI")
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                PathBuf::from("/Applications/FigCraft.app/Contents/MacOS/figcraft-cli")
            });
        if !Command::new(&cli)
            .arg("--version")
            .output()
            .is_ok_and(|out| out.status.success())
        {
            assert!(
                std::env::var_os("CI").is_none_or(|flag| flag != "true"),
                "FigCraft CLI is required in CI"
            );
            return None;
        }
        let input = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/workspace.figcraft");
        Some(Self {
            home: tempfile::tempdir().unwrap(),
            input,
            cli,
        })
    }

    fn run(&self, arguments: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_fig2slint"))
            .args(["--json", "--figcraft-cli"])
            .arg(&self.cli)
            .args(arguments)
            .output()
            .unwrap()
    }

    fn snapshot(&self) -> PathBuf {
        let path = self.home.path().join("snapshot.json");
        let output = self.run(&[
            "snapshot",
            self.input.to_str().unwrap(),
            "-o",
            path.to_str().unwrap(),
        ]);
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stdout)
        );
        path
    }

    fn export(&self, input: &Path, name: &str, arguments: &[&str]) -> Value {
        let output = self.home.path().join(name);
        let args = [
            "export",
            input.to_str().unwrap(),
            "-o",
            output.to_str().unwrap(),
        ];
        let result = self.run(&[args.as_slice(), arguments].concat());
        let report: Value = serde_json::from_slice(&result.stdout).unwrap();
        assert!(result.status.success(), "{report:#}");
        report
    }
}

#[test]
fn retains_snapshot_scope_and_supports_independent_selection_modes() {
    let Some(fixture) = Fixture::open() else {
        return;
    };
    let snapshot = fixture.snapshot();
    for (name, args, screens) in [
        ("page", vec!["--page", "Application"], 3),
        ("selection", vec!["--selection", "2,12,2"], 2),
        ("frame", vec!["--frame", "Dashboard"], 1),
        ("components", vec!["--components"], 0),
        ("tokens", vec!["--tokens"], 0),
    ] {
        let result = fixture.export(&snapshot, name, &args);
        assert_eq!(result["screens"].as_array().unwrap().len(), screens);
    }
}

#[test]
fn restores_missing_snapshot_vectors_and_honors_asset_processing_options() {
    let Some(fixture) = Fixture::open() else {
        return;
    };
    let path = fixture.snapshot();
    let mut snapshot: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    snapshot["assets"]
        .as_object_mut()
        .unwrap()
        .retain(|key, _| !key.starts_with("vector:"));
    snapshot["request"]["scope"] = json!({"kind":"frame","value":"Dashboard"});
    fs::write(&path, snapshot.to_string()).unwrap();
    let result = fixture.export(
        &path,
        "rehydrated",
        &[
            "--source-design",
            fixture.input.to_str().unwrap(),
            "--svg-vectors",
            "--omit-raster",
        ],
    );
    assert_eq!(result["screens"].as_array().unwrap().len(), 1);
    let assets: Vec<_> = fs::read_dir(fixture.home.path().join("rehydrated/assets"))
        .unwrap()
        .map(|file| file.unwrap().path())
        .collect();
    assert_eq!(assets.len(), 1);
    assert_eq!(assets[0].extension().unwrap(), "svg");
}

#[test]
fn validates_pinned_theme_modes_and_reports_unsupported_visual_properties() {
    let Some(fixture) = Fixture::open() else {
        return;
    };
    let path = fixture.snapshot();
    let mut snapshot: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    snapshot["context"]["responsive"]["explicit"] = json!(true);
    let dashboard = &mut snapshot["context"]["nodes"][0];
    let p = dashboard["explicit"].as_object_mut().unwrap();
    p.insert("effects".into(), json!([{"type":"blur"}]));
    p.insert("blend".into(), json!("multiply"));
    p.insert(
        "variableModes".into(),
        json!({"VariableCollectionId:1":"VariableCollectionId:1/mode2"}),
    );
    p.insert("layout".into(), json!({"mode":"vertical","wrap":true,"mainAlign":"spaceBetween","gap":12,"padding":[3,4,5,6]}));
    fs::write(&path, snapshot.to_string()).unwrap();
    let report = fixture.export(&path, "styled", &["--frame", "Dashboard"]);
    let screen = report["screens"][0]["file"].as_str().unwrap();
    let code = fs::read_to_string(fixture.home.path().join("styled").join(screen)).unwrap();
    assert!(
        code.contains("background: DesignTokens.screen-background-") && code.contains("-mode-")
    );
    let messages: Vec<_> = report["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|item| item["code"].as_str())
        .collect();
    for expected in [
        "responsive-annotations",
        "layout",
        "visual-property",
        "compositing",
    ] {
        assert!(messages.contains(&expected), "{messages:?}");
    }
}

fn add_typed_tokens(snapshot: &mut Value) {
    snapshot["variables"]["collections"].as_array_mut().unwrap().push(json!({
        "id":"extra", "name":"Extra", "modes":[{"id":"base","name":"Default"},{"id":"contrast","name":"Contrast"}]
    }));
    for variable in [
        json!({"id":"message","name":"Message","collection":"extra","resolvedType":"string",
               "values":{"base":{"type":"string","value":"Typed string"}}}),
        json!({"id":"show","name":"Show","collection":"extra","resolvedType":"boolean",
               "values":{"base":{"type":"boolean","value":true},"contrast":{"type":"boolean","value":false}}}),
        json!({"id":"bad","name":"Unsupported calculation","collection":"extra","resolvedType":"color",
               "values":{"base":{"type":"mix","value":null}}}),
        json!({"id":"easing","name":"Timing","collection":"extra","resolvedType":"easing","values":{}}),
        json!({"id":"orphan","name":"Unknown collection","collection":"missing","resolvedType":"string","values":{}}),
    ] {
        snapshot["variables"]["variables"]
            .as_array_mut()
            .unwrap()
            .push(variable);
    }
}

#[test]
fn translates_fixed_anchors_and_typed_tokens_and_reports_unavailable_values() {
    let Some(fixture) = Fixture::open() else {
        return;
    };
    let path = fixture.snapshot();
    let mut snapshot: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    add_typed_tokens(&mut snapshot);
    snapshot["context"]["document"]["colorProfile"] = json!("displayP3");
    let dashboard = &mut snapshot["context"]["nodes"][0];
    dashboard["explicit"]["layout"]["mode"] = json!("unsupported");
    let children = dashboard["children"].as_array_mut().unwrap();
    for (node, anchor) in children
        .iter_mut()
        .zip(["right", "center", "stretch", "scale"])
    {
        node["explicit"]["constraints"] = json!({"horizontal":anchor,"vertical":anchor});
    }
    let title = &mut children[0]["children"][0]["explicit"];
    title["boundVariables"] = json!({"characters":"message","visible":"show","fontSize":"missing"});
    title["lineHeight"] = json!("20px");
    title["textStyleRanges"] = json!([[0, 3, "A"], [3, 6, "B"]]);
    title["textDecoration"] = json!("underline");
    save_value(&path, &snapshot);
    let report = fixture.export(&path, "anchors", &["--frame", "Dashboard"]);
    let code = screen_source(&fixture, "anchors", &report);
    assert!(code.contains("parent.width - self.width"));
    assert!(code.contains("(parent.width - self.width) / 2"));
    assert!(code.contains("max(0px, parent.width -"));
    assert!(code.contains("parent.width *"));
    let messages = diagnostic_codes(&report);
    for expected in [
        "token-type",
        "token-value",
        "token-fallback",
        "token-collection",
        "binding",
        "color-profile",
        "text-ranges",
        "typography",
    ] {
        assert!(messages.contains(&expected), "{messages:?}");
    }
}

fn save_value(path: &Path, value: &Value) {
    fs::write(path, value.to_string()).unwrap();
}

fn screen_source(fixture: &Fixture, output: &str, report: &Value) -> String {
    let screen = report["screens"][0]["file"].as_str().unwrap();
    fs::read_to_string(fixture.home.path().join(output).join(screen)).unwrap()
}

fn diagnostic_codes(report: &Value) -> Vec<&str> {
    report["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|item| item["code"].as_str())
        .collect()
}

#[test]
fn preserves_controls_without_hiding_degraded_graphics() {
    let Some(fixture) = Fixture::open() else {
        return;
    };
    let path = fixture.snapshot();
    let mut snapshot: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    let dashboard = &mut snapshot["context"]["nodes"][0]["children"];
    let header = &mut dashboard[0];
    header["explicit"]["cornerRadius"] = json!([2, 4, 6, 8]);
    header["explicit"]["strokes"] = json!([{"type":"solid", "color": "#52AA78"}]);
    header["explicit"]["strokeWeight"] = json!(2);
    header["explicit"]["strokeAlign"] = json!("center");
    header["explicit"]["boundVariables"] = json!({"opacity": "VariableID:3"});
    let text = &mut header["children"][0]["explicit"];
    text["fontStyle"] = json!("Italic");
    text["textAlign"] = json!("right");
    text["textAlignVertical"] = json!("bottom");
    text["letterSpacing"] = json!("2px");
    text["textAutoResize"] = json!("truncate");
    let feature = &mut dashboard[2]["children"][0]["explicit"];
    feature["fills"][0]["scale_mode"] = json!("tile");
    feature["fills"][0]["filters"] = json!({"contrast":0.7});
    feature["fills"]
        .as_array_mut()
        .unwrap()
        .insert(0, json!({"type":"solid","color":"#222222"}));
    save_value(&path, &snapshot);
    let report = fixture.export(&path, "paint", &["--frame", "Dashboard"]);
    let code = screen_source(&fixture, "paint", &report);
    assert!(code.contains("font-italic: true"));
    assert!(code.contains("overflow: elide"));
    assert!(code.contains("border-bottom-left-radius: 8px"));
    assert!(code.contains("border-width: 2px"));
    let messages = diagnostic_codes(&report);
    for expected in ["image-transform", "multiple-fills", "stroke"] {
        assert!(messages.contains(&expected), "{messages:?}");
    }
}

#[test]
fn compiler_check_never_creates_an_output_directory() {
    let Some(fixture) = Fixture::open() else {
        return;
    };
    let output = fixture.home.path().join("untouched");
    let result = fixture.export(
        &fixture.input,
        "untouched",
        &["--frame", "Dashboard", "--validate-only"],
    );
    assert_eq!(result["validation"]["valid"], true);
    assert!(!output.exists());
}
