# Feature compatibility

**Supported** features passed automated tests or direct verification on FigCraft 0.21.0 and Slint 1.19.1. **Partial** features have a working subset. **Unsupported** features require manual implementation. **Unverified** items are capabilities or integrations whose behavior still needs a dedicated test.

| Feature | Status | Behavior and boundaries |
| --- | --- | --- |
| Frame, multiple selected layers, page, document and project export | Supported | Scope uses stable GUIDs, exact names, or FigCraft IDs. Full project export includes its component library and app navigation state. |
| Independent previews and resizable windows | Supported | Compiled screen previews and runtime resize tests. Three screens were rendered at three sizes each. |
| Nested layout and stacking | Partial | Horizontal, vertical, and grid layout primitives with sizing, gap, padding, alignment and overlay support. Wrap, baseline alignment, custom grid tracks, reverse stacking, and responsive breakpoint annotations require review. |
| Fixed layout and constraints | Partial | Stored geometry and start, end, center, stretch and scale on fixed-position children. Complex transforms and group clipping are approximated. |
| Shapes, clipping and typography | Partial | Rectangles, ellipses, uniform and per-corner radii, plain text, clipping, font family/size/weight, alignment, wrapping and elision. Rich text, decoration, custom line height, masks, blending and effects need manual review. |
| Components and instances | Supported | Reuse shared Slint definitions. Text and boolean properties and overrides are covered by the fixture. Component callbacks include the instance path. |
| Variants and instance composition | Partial | Variant instances resolve to the selected concrete definition. Nested instances use imports and references. Variant switching, slots, exposed nested properties, and explicit instance-swap behavior need additional work. |
| Ad hoc text and image overrides | Partial | Matching descendant text, visibility and image values can become Slint properties. Structural changes, paint overrides, or changes within swapped components are reported or require manual integration. |
| Component mapping, metadata and Code Connect | Supported | Mappings are explicit. Read JSON from plugin data, Code Connect notes, the plugin panel, or a CLI mapping file. |
| Buttons and navigation controls | Supported | Native and custom buttons, keyboard focus and activation. A runtime test exercises a mapped custom button. App code defines routes. |
| Text and password inputs, checkboxes and switches | Supported | Native widgets compile and expose their typed state and events. Custom checkbox/switch affordances and password typing still need dedicated runtime coverage. |
| Dropdowns, sliders, progress, tabs, lists and tables | Partial | Standard widgets compile and expose model properties or tab content. The host supplies dynamic data. Interaction and custom visual parity still need dedicated tests. |
| Cards, radio buttons, dialogs and tooltips | Partial | Cards keep the designed element tree. Radio controls expose a selected state. Group exclusivity, dialog modality and tooltip positioning require app integration. |
| Color, numeric, string and boolean variables | Supported | Typed globals, aliases, collections and modes. The runtime test switches an aliased Light/Dark color. Number bindings can become dimensions without losing the underlying token. |
| Typography and paint styles | Partial | Basic uniform typography and single solid color styles. Effects, mixed text ranges, layered styles and variable color calculations require review. |
| PNG, JPEG, WebP and SVG assets | Partial | PNG and native paths are exercised on the fixture. SVG fallback is tested and restricted to a safe subset. Dedicated JPEG/WebP fixture tests and complex effect export remain pending. |
| Fonts | Partial | Font families are preserved. The CLI embedded and compiled an explicitly supplied TTF file. OTF parsing is implemented and remains unverified with a fixture. FigCraft font extraction and license inference are unsupported. |
| Incremental sync | Supported | Determinism, stable names, dry-run diff, conflict detection, explicit pruning and handwritten-file protection are exercised. Crash recovery across an interrupted multi-file commit is unsupported. |
| FigCraft plugin | Supported | The read-only WASM package imported and ran in the installed headless and desktop hosts. Preview, warnings and the save request were exercised. Final save dialog completion via the desktop UI is unverified. |
| Project output, compilation and sync from the panel | Partial | The panel hands off a local snapshot. Directory writes, Slint validation, vector extraction and sync run in the local CLI. |
| Platform coverage | Partial | macOS native host and WASM verified. Windows and Linux are unverified. |
| Prototype scripts, expressions, network or application logic | Unsupported | Generated presentation exposes callbacks and properties for handwritten integration. |
