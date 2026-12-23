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
