use anyhow::{Context, Result, bail, ensure};
use fig2slint_core::{MAX_INPUT, Request};
use fig2slint_figcraft::{Bundle, Call, inspect_calls};
use serde_json::{Value, json};
use std::{
    fs::{self, File},
    io::{BufRead, BufReader, Read},
    path::{Path, PathBuf},
    process::{Child, Command, ExitStatus, Stdio},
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
    match input.extension().and_then(|name| name.to_str()) {
        Some("json") => read_snapshot(&bytes, request),
        Some("figcraft") => inspect_document(&bytes, &find_cli(cli), request.unwrap_or_default()),
        _ => bail!("expected a .figcraft document or Fig2Slint .json snapshot"),
    }
}

fn read_snapshot(bytes: &[u8], request: Option<Request>) -> Result<Bundle> {
    let mut bundle: Bundle = serde_json::from_slice(bytes).context("read Fig2Slint snapshot")?;
    if let Some(request) = request {
        bundle.request.scope = request.scope;
        bundle.request.generate_project |= request.generate_project;
    }
    Ok(bundle)
}

fn inspect_document(bytes: &[u8], cli: &Path, request: Request) -> Result<Bundle> {
    let temp = tempfile::tempdir()?;
    let root = temp.path().canonicalize()?;
    fs::write(root.join("document.figcraft"), bytes)?;
    let session = Inspection { cli, root };
    let values = session.run(&inspect_calls(), false)?;
    let mut bundle = Bundle::inspected(values, request)?;
    session.collect_assets(&mut bundle)?;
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

struct Inspection<'a> {
    cli: &'a Path,
    root: PathBuf,
}

impl Inspection<'_> {
    fn collect_assets(&self, bundle: &mut Bundle) -> Result<()> {
        let (keys, calls): (Vec<_>, Vec<_>) = bundle.followup_calls(true)?.into_iter().unzip();
        for (keys, calls) in keys.chunks(16).zip(calls.chunks(16)) {
            for (key, value) in keys.iter().zip(self.run(calls, true)?) {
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
        Ok(())
    }

    fn run(&self, calls: &[Call], asset_batch: bool) -> Result<Vec<Value>> {
        let output = self.execute(calls)?;
        if output.status.success() {
            return parse_results(calls, &output.stdout);
        }
        if asset_batch {
            return self.recover_assets(calls, output);
        }
        Err(output.failure())
    }

    fn recover_assets(&self, calls: &[Call], output: CommandOutput) -> Result<Vec<Value>> {
        match calls {
            [call] if call.command == "node.get" => Err(output.failure()),
            [_] => Ok(vec![
                json!({"error":"FigCraft could not extract this asset"}),
            ]),
            _ => calls
                .iter()
                .map(|call| {
                    self.run(std::slice::from_ref(call), true)
                        .map(|mut v| v.remove(0))
                })
                .collect(),
        }
    }

    fn execute(&self, calls: &[Call]) -> Result<CommandOutput> {
        let script = self.root.join("commands.json");
        let stdout = self.root.join("responses.jsonl");
        let stderr = self.root.join("errors.log");
        fs::write(&script, serde_json::to_vec(calls)?)?;
        let mut child = Command::new(self.cli)
            .args(["run", "--no-system-fonts"])
            .arg(&script)
            .arg("--in")
            .arg(self.root.join("document.figcraft"))
            .arg("--automation-read-root")
            .arg(&self.root)
            .stdin(Stdio::null())
            .stdout(File::create(&stdout)?)
            .stderr(File::create(&stderr)?)
            .spawn()
            .with_context(|| {
                format!(
                    "start FigCraft CLI at {} (set FIGCRAFT_CLI to locate it)",
                    self.cli.display()
                )
            })?;
        let status = supervise(&mut child, &stdout, &stderr)?;
        Ok(CommandOutput {
            status,
            stdout: read_bounded(&stdout, MAX_INPUT)?,
            stderr: read_bounded(&stderr, 1024 * 1024)?,
        })
    }
}

struct CommandOutput {
    status: ExitStatus,
    stdout: Vec<u8>,
    stderr: Vec<u8>,
}

impl CommandOutput {
    fn failure(self) -> anyhow::Error {
        anyhow::anyhow!(
            "FigCraft inspection failed: {} {}",
            String::from_utf8_lossy(&self.stderr),
            String::from_utf8_lossy(&self.stdout[..self.stdout.len().min(4096)])
        )
    }
}

fn supervise(child: &mut Child, output: &Path, errors: &Path) -> Result<ExitStatus> {
    let start = Instant::now();
    loop {
        if let Some(status) = child.try_wait()? {
            return Ok(status);
        }
        let exceeds_limits = [
            start.elapsed() > Duration::from_secs(90),
            fs::metadata(output)?.len() > MAX_INPUT,
            fs::metadata(errors)?.len() > 1024 * 1024,
        ];
        if exceeds_limits.into_iter().any(|exceeded| exceeded) {
            let _ = child.kill();
            let _ = child.wait();
            bail!("FigCraft inspection exceeded its resource limit");
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn parse_results(calls: &[Call], bytes: &[u8]) -> Result<Vec<Value>> {
    let responses = BufReader::new(bytes)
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
