mod bridge;
mod sync;

use anyhow::{Context, Result, ensure};
use clap::{Args, Parser, Subcommand};
use fig2slint_core::{Id, Mapping, Request, Scope, VectorOutput};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    process::ExitCode,
};

#[derive(Parser)]
#[command(version, about = "Compile FigCraft designs to responsive Slint UI")]
struct Cli {
    #[arg(long, global = true)]
    json: bool,
    #[arg(long, global = true, value_name = "EXECUTABLE")]
    figcraft_cli: Option<PathBuf>,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// List screens, components, variables and diagnostic context.
    Inspect { input: PathBuf },
    /// Compile a document or plugin snapshot into Slint source and assets.
    Export(ExportArgs),
    /// Reconcile previously generated files with the current design.
    Sync(ExportArgs),
    /// Write a portable Fig2Slint snapshot from a saved FigCraft document.
    Snapshot {
        input: PathBuf,
        #[arg(short, long)]
        output: PathBuf,
    },
    /// Run the real Slint compiler on a generated project, UI directory or source file.
    Validate { path: PathBuf },
    /// Render an exported Window to a PNG at exact dimensions.
    Render {
        path: PathBuf,
        #[arg(long)]
        component: String,
        #[arg(long)]
        width: u32,
        #[arg(long)]
        height: u32,
        #[arg(short, long)]
        output: PathBuf,
    },
    /// Measure pixel differences between same-size renders.
    Compare {
        reference: PathBuf,
        actual: PathBuf,
        #[arg(long, default_value_t = 8)]
        threshold: u8,
    },
}

#[derive(Args)]
struct ExportArgs {
    input: PathBuf,
    /// Project root that will contain ui/, assets/ and the lock manifest.
    #[arg(short, long, default_value = ".", value_name = "DIRECTORY")]
    output: PathBuf,
    #[arg(long, group = "scope")]
    frame: Option<String>,
    #[arg(long, group = "scope")]
    page: Option<String>,
    #[arg(long, group = "scope", value_delimiter = ',')]
    selection: Vec<String>,
    #[arg(long, group = "scope")]
    components: bool,
    #[arg(long, group = "scope")]
    tokens: bool,
    #[arg(long)]
    generate_project: bool,
    /// JSON object keyed by layer GUID, FigCraft numeric ID or exact layer name.
    #[arg(long)]
    mappings: Option<PathBuf>,
    /// Supply vectors for a plugin snapshot from its matching saved FigCraft document.
    #[arg(long, value_name = "DESIGN.FIGCRAFT")]
    source_design: Option<PathBuf>,
    /// Embed a local font file that you have permission to redistribute.
    #[arg(long = "font", value_name = "LICENSED_FONT")]
    fonts: Vec<PathBuf>,
    /// Preserve vectors as SVG assets even when a native path is available.
    #[arg(long)]
    svg_vectors: bool,
    /// Omit embedded raster images from the generated presentation.
    #[arg(long)]
    omit_raster: bool,
    /// Plan changes without writing to the project.
    #[arg(long)]
    dry_run: bool,
    /// Compile the design in temporary storage without opening the output directory.
    #[arg(long, conflicts_with_all = ["dry_run", "diff", "prune"])]
    validate_only: bool,
    /// Include unified diffs in the results.
    #[arg(long)]
    diff: bool,
    /// Explicitly remove stale generated files that still match the lock manifest.
    #[arg(long)]
    prune: bool,
}

impl ExportArgs {
    fn apply_options(&self, request: &mut Request) {
        if let Some(scope) = self.scope() {
            request.scope = scope;
        }
        request.generate_project |= self.generate_project;
        request.assets.raster &= !self.omit_raster;
        if self.svg_vectors {
            request.assets.vector = VectorOutput::Svg;
        }
    }

    fn scope(&self) -> Option<Scope> {
        if let Some(frame) = &self.frame {
            Some(Scope::Frame(frame.clone()))
        } else if let Some(page) = &self.page {
            Some(Scope::Page(page.clone()))
        } else if !self.selection.is_empty() {
            Some(Scope::Selection(self.selection.clone()))
        } else if self.components {
            Some(Scope::Components)
        } else if self.tokens {
            Some(Scope::Tokens)
        } else {
            None
        }
    }
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    match run(&cli) {
        Ok(code) => ExitCode::from(code),
        Err(error) => {
            if cli.json {
                println!("{}", json!({"error":format!("{error:#}")}));
            } else {
                eprintln!("fig2slint: {error:#}");
            }
            ExitCode::from(1)
        }
    }
}

fn run(cli: &Cli) -> Result<u8> {
    match &cli.command {
        Command::Inspect { input } => {
            let bundle = bridge::load(input, cli.figcraft_cli.as_deref(), None)?;
            let design = bundle.adapt(&BTreeMap::new())?;
            let components: Vec<_> = design.nodes.values().filter(|n| n.kind == fig2slint_core::Kind::Component)
                .map(|n| json!({"id":n.id,"source":n.source,"name":n.name,"properties":n.properties})).collect();
            let screens: Vec<_> = design
                .resolve(&Scope::Document)?
                .iter()
                .map(|id| {
                    let n = &design.nodes[id];
                    json!({"id":id,"source":n.source,"name":n.name,"bounds":n.bounds})
                })
                .collect();
            print_value(
                &json!({"document":design.name, "pages":design.pages,"screens":screens,
                "components":components,"collections":design.collections,"tokens":design.tokens,
                "diagnostics":design.diagnostics}),
            );
        }
        Command::Export(args) | Command::Sync(args) => return export(args, cli),
        Command::Snapshot { input, output } => {
            let bundle = bridge::load(input, cli.figcraft_cli.as_deref(), None)?;
            write_new(output, &serde_json::to_vec(&bundle)?)?;
            print_value(&json!({"snapshot":output}));
        }
        Command::Validate { path } => {
            let report = fig2slint_validation::validate(&source_files(path)?);
            print_value(&serde_json::to_value(&report)?);
            return Ok(if report.valid { 0 } else { 3 });
        }
        Command::Render {
            path,
            component,
            width,
            height,
            output,
        } => {
            fig2slint_validation::render(path, component, (*width, *height), output)?;
            print_value(&json!({"render":output,"width":width,"height":height}));
        }
        Command::Compare {
            reference,
            actual,
            threshold,
        } => {
            print_value(&serde_json::to_value(fig2slint_validation::compare(
                reference, actual, *threshold,
            )?)?);
        }
    }
    Ok(0)
}

fn export(args: &ExportArgs, cli: &Cli) -> Result<u8> {
    let (design, request) = prepare_export(args, cli.figcraft_cli.as_deref())?;
    if args.validate_only {
        let export = generate_export(&design, &request, &BTreeMap::new(), &args.fonts)?;
        let report = validate_export(&export)?;
        print_value(&json!({"validation":report,"diagnostics":export.diagnostics}));
        return Ok(if report.valid { 0 } else { 3 });
    }
    sync_export(args, &design, &request, cli.json)
}

fn prepare_export(
    args: &ExportArgs,
    figcraft_cli: Option<&Path>,
) -> Result<(fig2slint_core::Design, Request)> {
    let mut bundle = bridge::load(&args.input, figcraft_cli, None)?;
    args.apply_options(&mut bundle.request);
    let mappings: BTreeMap<Id, Mapping> = args
        .mappings
        .as_ref()
        .map(|file| {
            let bytes = bridge::read_bounded(file, 1024 * 1024)?;
            serde_json::from_slice(&bytes).context("read component mappings JSON")
        })
        .transpose()?
        .unwrap_or_default();
    if let Some(path) = &args.source_design {
        let extensions = (
            args.input.extension().and_then(|s| s.to_str()),
            path.extension().and_then(|s| s.to_str()),
        );
        ensure!(
            extensions == (Some("json"), Some("figcraft")),
            "--source-design pairs a JSON snapshot with a saved .figcraft document"
        );
        let saved = bridge::load(path, figcraft_cli, None)?;
        bundle.supplement_vectors(&saved)?;
    }
    let design = bundle.adapt(&mappings)?;
    let request = Request {
        mappings,
        ..bundle.request
    };
    Ok((design, request))
}

fn sync_export(
    args: &ExportArgs,
    design: &fig2slint_core::Design,
    request: &Request,
    json: bool,
) -> Result<u8> {
    let root = absolute(&args.output)?;
    let _lock = if args.dry_run {
        None
    } else {
        Some(sync::lock(&root)?)
    };
    let previous = sync::read_manifest(&root)?;
    let export = generate_export(design, request, &previous.symbols, &args.fonts)?;
    let plan = sync::plan(
        &root,
        &previous,
        &export,
        sync::SyncOptions {
            prune: args.prune,
            diff: args.diff,
        },
    )?;
    let conflict = plan.conflicts();
    if conflict || args.dry_run {
        output(&plan, &export, json, None);
        return Ok(if conflict { 4 } else { 0 });
    }
    let report = validate_export(&export)?;
    if report.valid {
        plan.apply(&root)?;
    }
    output(&plan, &export, json, Some(&report));
    Ok(if report.valid { 0 } else { 3 })
}

fn generate_export(
    design: &fig2slint_core::Design,
    request: &Request,
    symbols: &BTreeMap<Id, fig2slint_codegen::Symbol>,
    fonts: &[PathBuf],
) -> Result<fig2slint_codegen::Export> {
    let mut export = fig2slint_codegen::generate(design, request, symbols)?;
    for font in fonts {
        let bytes = bridge::read_bounded(font, fig2slint_core::MAX_ASSET as u64)?;
        let (path, bytes) = fig2slint_assets::font(bytes)?;
        fig2slint_codegen::embed_font(&mut export, path, bytes);
    }
    Ok(export)
}

fn validate_export(export: &fig2slint_codegen::Export) -> Result<fig2slint_validation::Report> {
    let temp = tempfile::tempdir()?;
    for (file, bytes) in &export.files {
        let path = temp.path().join(file);
        fs::create_dir_all(path.parent().unwrap())?;
        fs::write(path, bytes)?;
    }
    let files = source_files(temp.path())?;
    let mut report = fig2slint_validation::validate(&files);
    let staging = temp.path().display().to_string();
    for file in &mut report.files {
        for diagnostic in file.errors.iter_mut().chain(&mut file.warnings) {
            *diagnostic = diagnostic.replace(&format!("{staging}/"), "");
        }
        if let Ok(relative) = Path::new(&file.path).strip_prefix(temp.path()) {
            file.path = relative.display().to_string();
        }
    }
    Ok(report)
}

fn output(
    plan: &sync::Plan,
    export: &fig2slint_codegen::Export,
    json: bool,
    validation: Option<&fig2slint_validation::Report>,
) {
    let applied = validation.is_some_and(|report| report.valid);
    if json {
        print_value(
            &json!({"applied":applied,"changes":plan.changes,"screens":export.screens,
            "diagnostics":export.diagnostics,"validation":validation}),
        );
        return;
    }
    for change in &plan.changes {
        if !matches!(
            change.action,
            sync::Action::Unchanged | sync::Action::KeepHandwritten
        ) {
            println!("{:?} {}", change.action, change.path);
        }
        if let Some(diff) = &change.diff {
            println!("{diff}");
        }
    }
    for d in &export.diagnostics {
        eprintln!(
            "warning [{}] {} {}",
            d.code,
            d.node.as_deref().unwrap_or(""),
            d.message
        );
    }
    if let Some(report) = validation {
        print_validation(report);
    }
}

fn print_validation(report: &fig2slint_validation::Report) {
    for file in &report.files {
        for diagnostic in file.warnings.iter().chain(&file.errors) {
            eprintln!("{}: {diagnostic}", file.path);
        }
    }
    if report.valid {
        println!(
            "Validated {} Slint files and applied export",
            report.files.len()
        );
    }
}

fn source_files(path: &Path) -> Result<Vec<PathBuf>> {
    if path.is_file() {
        ensure!(
            path.extension().is_some_and(|s| s == "slint"),
            "expected a .slint file"
        );
        return Ok(vec![path.into()]);
    }
    let root = if path.join("ui").is_dir() {
        path.join("ui")
    } else {
        path.into()
    };
    let mut out = vec![];
    visit_slint(&root, &mut out, 0)?;
    out.sort();
    ensure!(!out.is_empty(), "no Slint source under {}", root.display());
    Ok(out)
}

fn visit_slint(dir: &Path, out: &mut Vec<PathBuf>, depth: usize) -> Result<()> {
    ensure!(
        depth <= 20 && out.len() < 10_000,
        "validation tree exceeds file limits"
    );
    for entry in fs::read_dir(dir).with_context(|| format!("read {}", dir.display()))? {
        let entry = entry?;
        let ty = entry.file_type()?;
        if ty.is_dir() {
            visit_slint(&entry.path(), out, depth + 1)?;
        } else if ty.is_file() && entry.path().extension().is_some_and(|s| s == "slint") {
            out.push(entry.path());
        }
    }
    Ok(())
}

fn absolute(path: &Path) -> Result<PathBuf> {
    let mut normalized = PathBuf::new();
    for part in std::path::absolute(path)?.components() {
        match part {
            std::path::Component::ParentDir => {
                normalized.pop();
            }
            _ => normalized.push(part.as_os_str()),
        }
    }
    let existing = normalized
        .ancestors()
        .find(|p| p.exists())
        .context("no existing output parent")?;
    let suffix = normalized.strip_prefix(existing)?;
    Ok(existing.canonicalize()?.join(suffix))
}
fn print_value(value: &Value) {
    println!("{}", serde_json::to_string_pretty(value).unwrap());
}
fn write_new(path: &Path, bytes: &[u8]) -> Result<()> {
    use std::io::Write;
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let mut file = tempfile::NamedTempFile::new_in(parent)?;
    file.write_all(bytes)?;
    file.as_file().sync_all()?;
    file.persist_noclobber(path)
        .with_context(|| format!("create {}", path.display()))?;
    Ok(())
}
