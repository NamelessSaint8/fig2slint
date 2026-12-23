use anyhow::{Context, Result, bail, ensure};
use fig2slint_core::{MAX_INPUT, Request};
use fig2slint_figcraft::{Bundle, Call, inspect_calls};
use serde_json::{Value, json};
use std::{
    fs::{self, File},
    io::{BufRead, BufReader, Read},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};

pub fn read_bounded(path: &Path, limit: u64) -> Result<Vec<u8>> {
    let metadata = fs::metadata(path).with_context(|| format!("inspect {}", path.display()))?;
    ensure!(
        metadata.is_file(),
        "{} is not a regular file",
        path.display()
    );
    ensure!(
        metadata.len() <= limit,
        "{} exceeds the byte limit",
        path.display()
    );
    let file = File::open(path).with_context(|| format!("open {}", path.display()))?;
    ensure!(
        file.metadata()?.is_file(),
        "{} is not a regular file",
        path.display()
    );
    let mut bytes = vec![];
    file.take(limit + 1).read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() as u64 <= limit,
        "{} exceeds the byte limit",
        path.display()
    );
    Ok(bytes)
}

pub fn load(input: &Path, cli: Option<&Path>, request: Option<Request>) -> Result<Bundle> {
    let bytes = read_bounded(input, MAX_INPUT)?;
    if input.extension().is_some_and(|s| s == "json") {
        let mut bundle: Bundle =
            serde_json::from_slice(&bytes).context("read Fig2Slint snapshot")?;
        if let Some(request) = request {
            bundle.request.scope = request.scope;
            bundle.request.generate_project |= request.generate_project;
        }
        return Ok(bundle);
    }
    ensure!(
        input.extension().is_some_and(|s| s == "figcraft"),
        "expected a .figcraft document or Fig2Slint .json snapshot"
    );
    let cli = find_cli(cli);
    let temp = tempfile::tempdir()?;
    let root = temp.path().canonicalize()?;
    let input = root.join("document.figcraft");
    fs::write(&input, bytes)?;
    let values = run(&cli, &root, &input, &inspect_calls(), false)?;
    let mut bundle = Bundle::inspected(values, request.unwrap_or_default())?;
    let followups = bundle.followup_calls(true)?;
    let (keys, calls): (Vec<_>, Vec<_>) = followups.into_iter().unzip();
    for (keys, calls) in keys.chunks(16).zip(calls.chunks(16)) {
        let values = run(&cli, &root, &input, calls, true)?;
        for (key, value) in keys.iter().zip(values) {
            bundle.accept(key.clone(), value);
        }
        let total: usize = bundle
            .assets
            .values()
            .filter_map(|v| v["data"].as_str())
            .map(str::len)
            .sum();
        ensure!(
            total as u64 <= MAX_INPUT,
            "FigCraft response exceeded the asset budget"
        );
    }
    Ok(bundle)
}

pub fn find_cli(cli: Option<&Path>) -> PathBuf {
    if let Some(cli) = cli {
        return cli.into();
    }
    if let Some(cli) = std::env::var_os("FIGCRAFT_CLI") {
        return cli.into();
    }
    let bundled = PathBuf::from("/Applications/FigCraft.app/Contents/MacOS/figcraft-cli");
    if bundled.is_file() {
        bundled
    } else {
        "figcraft-cli".into()
    }
}

fn run(
    cli: &Path,
    root: &Path,
    input: &Path,
    calls: &[Call],
    asset_batch: bool,
) -> Result<Vec<Value>> {
    let script = root.join("commands.json");
    let output = root.join("responses.jsonl");
    let errors = root.join("errors.log");
    fs::write(&script, serde_json::to_vec(calls)?)?;
    let mut process = Command::new(cli)
        .args(["run", "--no-system-fonts"])
        .arg(&script)
        .arg("--in")
        .arg(input)
        .arg("--automation-read-root")
        .arg(root)
        .stdin(Stdio::null())
        .stdout(File::create(&output)?)
        .stderr(File::create(&errors)?)
        .spawn()
        .with_context(|| {
            format!(
                "start FigCraft CLI at {} (set FIGCRAFT_CLI to locate it)",
                cli.display()
            )
        })?;
    let start = Instant::now();
    let status = loop {
        if let Some(status) = process.try_wait()? {
            break status;
        }
        if start.elapsed() > Duration::from_secs(90)
            || fs::metadata(&output)?.len() > MAX_INPUT
            || fs::metadata(&errors)?.len() > 1024 * 1024
        {
            let _ = process.kill();
            let _ = process.wait();
            bail!("FigCraft inspection exceeded its resource limit");
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    let bytes = read_bounded(&output, MAX_INPUT)?;
    if !status.success() {
        if asset_batch && calls.len() > 1 {
            return calls
                .iter()
                .map(|call| {
                    run(cli, root, input, std::slice::from_ref(call), true).map(|mut v| v.remove(0))
                })
                .collect();
        }
        if asset_batch && calls[0].command != "node.get" {
            return Ok(vec![
                json!({"error":"FigCraft could not extract this asset"}),
            ]);
        }
        let stderr = read_bounded(&errors, 1024 * 1024)?;
        bail!(
            "FigCraft inspection failed: {} {}",
            String::from_utf8_lossy(&stderr),
            String::from_utf8_lossy(&bytes[..bytes.len().min(4096)])
        );
    }
    let responses = BufReader::new(bytes.as_slice())
        .lines()
        .collect::<std::io::Result<Vec<_>>>()?;
    ensure!(
        responses.len() == calls.len(),
        "unexpected number of FigCraft responses"
    );
    calls
        .iter()
        .zip(responses)
        .map(|(call, line)| {
            let mut result: Value = serde_json::from_str(&line)?;
            ensure!(
                result["ok"] == true && result["command"] == call.command,
                "FigCraft {} failed: {result}",
                call.command
            );
            Ok(result["result"].take())
        })
        .collect()
}
