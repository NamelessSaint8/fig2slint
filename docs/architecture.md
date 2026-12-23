# Discovery and architecture

## FigCraft 0.21.0

The macOS bundle reported version 0.21.0 and build commit `8484515ecdaaeb1da86e4a452cad52b4d9bd5857`. The implementation was checked against that revision and the installed CLI's command catalog. [FigCraft 0.21.0 plugin API](https://github.com/storytold/figcraft/blob/8484515ecdaaeb1da86e4a452cad52b4d9bd5857/docs/plugins.md) · [CLI reference](https://github.com/storytold/figcraft/blob/8484515ecdaaeb1da86e4a452cad52b4d9bd5857/docs/cli.md)

| Surface | Verified behavior |
| --- | --- |
| SDK and lifecycle | The upstream Rust SDK wraps the same `figcraft` imports and JSON ABI used here. Fig2Slint uses the documented API 4 ABI with Rust's `wasm32-unknown-unknown` target. The module exports `figcraft_run` and `memory`. FigCraft invokes the same entry point for a panel callback with the current field values and selection. |
| Sandbox | FigCraft uses a metered WASM interpreter without WASI. The manifest requests document reads and exactly the commands used by the guest. The save-file capability offers one file through a host dialog. The manifest has no network permission. |
| Documents and components | `inspect.designContext` returns structured explicit and derived node data, library references, bindings, and diagnostics. `page.list` plus shallow `node.get` recover page order and boundaries. The design context supplies stable layer GUIDs, link IDs, property definitions, and resolved instance selections. |
| Variables and styles | `variable.list` supplies all collections, values, modes and aliases, including unused variables. `style.list` and `codeConnect.list` supply styles and component mappings. Raw code snippets and templates are treated as data. |
| Assets | `image.data` reads the source bytes available to the plugin. `file.export` provides an SVG per vector to the CLI. The plugin host refuses that command. Its vector layer inspection describes bounds and geometry counts. |
| CLI and MCP | `run` executes local JSON command scripts and returns one JSON result per step. MCP exposes the same engine commands along with inspection, scripting and rendering. Its file roots and lifecycle are documented separately. The converter uses one-shot CLI sessions to avoid depending on an open desktop or agent connection. |
| Desktop validation | The package imported and ran in FigCraft's headless and desktop hosts. The desktop smoke test uses the documented authenticated loopback control protocol and an isolated FigCraft profile. |

[FigCraft MCP API](https://github.com/storytold/figcraft/blob/8484515ecdaaeb1da86e4a452cad52b4d9bd5857/docs/mcp.md) · [Desktop control protocol](https://github.com/storytold/figcraft/blob/8484515ecdaaeb1da86e4a452cad52b4d9bd5857/docs/control-protocol.md)

The plugin save dialog provides the handoff for output directories, compiler validation, project inspection and sync. Slint 1.19.1 built for the guest, but compiling the sample project exceeded FigCraft 0.21.0's WASM instruction budget. The **Validate** action saves a snapshot for the local Slint compiler. When a snapshot is paired with a saved design, the CLI matches the inspected vector GUIDs and records before attaching SVG data. Path geometry comes from the saved design. Save open edits before pairing.

## Slint

The workspace and generated Cargo app pin Slint 1.19.1 and use Slint language edition 1.19. The source emitter uses native elements, layouts, application globals, standard widgets and reusable components. Validation uses `slint_interpreter::Compiler`. The Cargo scaffold uses `slint_build`. The offscreen renderer uses Slint's software backend with path rendering enabled. [Slint language and integrations](https://docs.slint.dev/) · [Positioning and layouts](https://docs.slint.dev/latest/docs/slint/guide/language/coding/positioning-and-layouts/) · [Rust interpreter](https://docs.slint.dev/latest/docs/rust/slint_interpreter/) · [Slint source and licensing](https://github.com/slint-ui/slint/tree/v1.19.1)

## Pipeline

```mermaid
flowchart LR
    A["FigCraft document"] --> B["Local FigCraft CLI"]
    A --> C["Read-only WASM plugin"]
    B --> D["Versioned snapshot"]
    C --> D
    D --> E["FigCraft adapter"]
    E --> F["Design IR"]
    F --> G["Slint and assets"]
    G --> H["Compiler validation"]
    H --> I["Sync to project"]
    G --> J["Plugin source preview"]
```

- `fig2slint-core` defines the source-neutral scene graph, token types, mappings and diagnostics.
- `fig2slint-figcraft` converts verified FigCraft command responses into the core model.
- `fig2slint-codegen` emits deterministic Slint definitions, previews, theming, and Cargo scaffolding.
- `fig2slint-assets` checks asset format and size, generates native paths for simple vectors, and content-addresses retained files.
- `fig2slint-cli` runs the local bridge, stages and validates outputs, and reconciles the manifest.
- `fig2slint-plugin` hosts the panel and saves a local snapshot or previews generated source.
- `fig2slint-validation` compiles, renders and compares generated UI.

Layer GUIDs bind generated names and files to source identity. For older nodes the adapter uses FigCraft's numeric ID as a fallback. Each managed file has an owner and hash. A sync stages writes under the chosen directory, detects edited files, validates generated output before applying, locks against concurrent Fig2Slint writers, and rolls back completed file operations if a write fails. Each file replacement uses an atomic rename. A process or machine interruption during a multi-file sync can leave a mix of revisions, which subsequent sync detects through the stored hashes.

Imported content has limits for messages, layers, depth, image dimensions, vector XML, subprocess time and staged asset bytes. Asset filenames are derived from content. SVG links are limited to local fragments. The sync writer checks output path components and rejects descendant symlinks. Build and validation use local dependencies and inputs.
