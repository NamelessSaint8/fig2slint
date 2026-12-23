# Verification

The workspace contains the original FigCraft fixture and the generated Cargo app. The app compiled with the generated Cargo configuration and launched into its native macOS event loop. The test suite compiles all generated Slint files against 1.19.1. It instantiates the app with Slint's software backend, resizes its window, switches an aliased theme token, and dispatches a pointer click to a custom button. Sync tests change a real FigCraft frame, confirm a dry-run diff, apply the change without renaming the generated screen file, preserve handwritten Rust, and detect generated-file edits.

The FigCraft 0.21.0 headless and desktop hosts both imported the WASM package and exercised panel preview, diagnostics, validation and sync guidance, and the save request. The desktop test uses a temporary profile. Complete the file picker manually when exporting interactively.

## Visual comparisons

Run `python3 scripts/visual-check.py /tmp/fig2slint-visual --max-mean-error 0.03` to regenerate the PNGs and report. FigCraft lays out each resized frame after its dimensions change. Slint lays out the same generated source in a resized window. The comparisons use one pixel per logical unit. Mean error is the mean absolute difference across RGB channels, normalized to 0–1. A changed pixel has a channel difference greater than 8 out of 255. The fixture intentionally uses native Slint controls on Settings and Login, so those regions differ from the corresponding design layers.

| Screen | Size | Mean RGB error | Changed pixels |
| --- | --- | ---: | ---: |
| Dashboard | 704 × 480 | 1.046% | 3.43% |
| Dashboard | 880 × 600 | 0.704% | 2.26% |
| Dashboard | 1100 × 750 | 0.450% | 1.45% |
| Settings | 592 × 384 | 1.039% | 10.50% |
| Settings | 740 × 480 | 0.668% | 6.77% |
| Settings | 925 × 600 | 0.440% | 4.45% |
| Login | 432 × 368 | 1.873% | 30.48% |
| Login | 540 × 460 | 1.372% | 23.59% |
| Login | 675 × 575 | 1.017% | 18.37% |

These are observations from the example fixture on macOS. Installed fonts, renderer differences and widget styling affect the results.
