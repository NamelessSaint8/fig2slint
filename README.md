# Fig2Slint

Fig2Slint converts FigCraft designs into Slint presentation code, reusable components, assets, and design tokens. The Rust CLI validates generated source before writing it. A read-only WASM plugin previews the conversion inside FigCraft and saves a snapshot for the local CLI. Both operate offline after installation.

The [example project](examples/workspace) contains a dashboard, settings screen, login screen, and shared component library generated from [workspace.figcraft](fixtures/workspace.figcraft). See the [compatibility matrix](docs/compatibility.md) for verified features and limitations.

[![Made with Slint](https://raw.githubusercontent.com/slint-ui/slint/v1.19.1/logo/MadeWithSlint-logo-whitebg.png)](https://slint.dev/)

## Install and build

Use Rust 1.95 or newer and FigCraft 0.21.0. The CLI locates the macOS app's bundled `figcraft-cli` automatically. On other installations, add `figcraft-cli` to your path or set `FIGCRAFT_CLI` to its executable.

```sh
cargo install --locked --path crates/cli
rustup target add wasm32-unknown-unknown
./scripts/build-plugin.sh
```

In FigCraft, choose **Plugins → Development → Import plugin from manifest…** and select `dist/fig2slint-plugin/figcraft-plugin.json`. Keep the WASM file beside the manifest. Open **Export to Slint…** in the **Plugins** menu. The Fig2Slint panel offers selection, screen, page, project, component, and token scopes. Use **Preview code** and **Warnings** before saving. **Choose snapshot destination…** opens FigCraft's file picker for a single JSON file.

The panel provides CLI handoff commands for validation and sync preview. The desktop bridge uses the output directory you pass with `--output`. Use `--source-design` with a matching saved FigCraft document to recover vector exports for a plugin snapshot. Save the design first so FigCraft's stored vector geometry matches the open document.

```sh
fig2slint export fig2slint-snapshot.json --source-design design.figcraft --output my-app
fig2slint sync fig2slint-snapshot.json --source-design design.figcraft --output my-app --dry-run --diff
```

## Export from the command line

```sh
fig2slint inspect design.figcraft
fig2slint export design.figcraft --output my-app --generate-project
fig2slint export design.figcraft --frame Dashboard --output dashboard
fig2slint export design.figcraft --page Application --output screens
fig2slint export design.figcraft --selection 2,12 --output selected
fig2slint export design.figcraft --components --output library
fig2slint export design.figcraft --tokens --output theme
fig2slint validate my-app
fig2slint --json sync design.figcraft --output my-app --dry-run --diff
cargo run --manifest-path my-app/Cargo.toml
```

The output directory is the project root. It contains `ui/app.slint`, `ui/generated/{components,screens,themes}`, `assets`, and `fig2slint.lock.json`. Cargo mode also creates `Cargo.toml`, `build.rs`, `src/main.rs`, and `ui/custom`. Cargo can run offline after dependencies are available locally. The checked-in example has its own Cargo lockfile.

Use `fig2slint snapshot design.figcraft -o design.json` to package the CLI's read results for later conversion without FigCraft. Snapshots can contain the full inspected design and embedded image bytes even when exporting a single screen. Store them with the same access controls as the original.

Use `--json` for automation. Exit codes are `0` for success, `1` for an input or I/O failure, `2` for usage, `3` for Slint compiler errors, and `4` for sync conflicts. Dry runs generate change plans without writing the project or running the compiler. Explicit `--prune` removes stale generated files whose hashes still match the manifest. Use a separate output directory for narrow exports when you want to preserve the full application's screen list.

## Map controls and connect Rust

Fig2Slint uses explicit mappings on layers and component definitions. Set a FigCraft layer's `fig2slint.mapping` plugin-data value to a JSON object such as `{"control":"button","style":"custom"}`. For a simple native mapping, set `fig2slint.semantic` to a supported control name. FigCraft's Code Connect notes can carry the same JSON with a `fig2slint:` prefix.

The plugin mapping field and the CLI's `--mappings mappings.json` accept an object keyed by stable layer GUID, FigCraft numeric ID, or exact layer name. Prefer GUIDs when names repeat.

```json
{
  "Primary action": { "control": "button", "style": "custom" },
  "Password field": { "control": "password-input", "style": "native", "label": "Password" }
}
```

Generated components expose typed properties such as `control-text`, `control-checked`, `control-options`, and `control-value` where applicable. Bind input models and application behavior in handwritten Slint or Rust. The app exposes `active-screen`, `activated(string)`, and `edited(string, string)`. Event IDs encode the screen and component instance path. The example prints the event ID without writing input values to logs. Each generated screen also exports a `Window` preview.

Design tokens are typed properties on `DesignTokens`. Each collection has an `active-…` property and a generated enum for switching modes. Token names, aliases, and enum values are visible in `ui/generated/themes/tokens.slint`. Set the appropriate global property in Slint or use the generated Rust global accessor to select a theme.

Keep business logic in `src` and handwritten Slint in `ui/custom`. Generated UI changes only when its content changes. Scaffold files are created once. If a generated file was edited, sync lists it as a conflict. Merge or relocate the edit before applying the export.

Image and vector assets are extracted locally. To embed a TrueType or OpenType file that you have permission to redistribute, pass `--font path/to/font.ttf`. Include the required font license notices alongside your application. For Slint redistribution options, see [Slint licensing](https://slint.dev/faqs).

## Develop and verify

```sh
cargo fmt --all --check
cargo test --workspace --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
./scripts/build-plugin.sh
python3 scripts/test-plugin.py
python3 scripts/test-plugin.py --desktop /Applications/FigCraft.app/Contents/MacOS/FigCraft
python3 scripts/visual-check.py /tmp/fig2slint-visual --max-mean-error 0.03
```

Use `scripts/make-fixture.py new.figcraft` to build the example design through the FigCraft command API. Newly created designs receive fresh layer GUIDs. The checked-in fixture keeps its original IDs so regeneration and sync tests can compare outputs.

See [architecture and discovery](docs/architecture.md), [quality gates](docs/quality.md), [installation and distribution](docs/distribution.md), and [visual verification](docs/verification.md).
