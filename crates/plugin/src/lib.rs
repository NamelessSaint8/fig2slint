//! FigCraft API 4 guest. The only imports are the documented, allowlisted host calls.
#[cfg(target_arch = "wasm32")]
mod guest {
    use anyhow::{Context, Result, ensure};
    use fig2slint_core::{AssetOptions, Mapping, Request, Scope, VectorOutput};
    use fig2slint_figcraft::{Bundle, Call, inspect_calls};
    use serde_json::{Value, json};
    use std::collections::BTreeMap;

    const SNAPSHOT_LIMIT: usize = 8 * 1024 * 1024;

    #[link(wasm_import_module = "figcraft")]
    unsafe extern "C" {
        fn call(cmd: *const u8, cmd_len: usize, params: *const u8, params_len: usize) -> i32;
        fn reply_len() -> usize;
        fn reply_read(ptr: *mut u8, len: usize) -> usize;
        fn set_output(ptr: *const u8, len: usize);
        fn ui_show(ptr: *const u8, len: usize) -> i32;
        fn save_file(
            name: *const u8,
            name_len: usize,
            mime: *const u8,
            mime_len: usize,
            data: *const u8,
            data_len: usize,
        ) -> i32;
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn figcraft_run(input_len: usize) -> i32 {
        let result = read_reply(input_len)
            .and_then(|input| serde_json::from_str(&input).map_err(Into::into))
            .and_then(run);
        match result {
            Ok(output) => {
                unsafe { set_output(output.as_ptr(), output.len()) };
                0
            }
            Err(error) => {
                let message = format!("{error:#}");
                unsafe { set_output(message.as_ptr(), message.len()) };
                1
            }
        }
    }

    fn read_reply(len: usize) -> Result<String> {
        ensure!(
            len <= SNAPSHOT_LIMIT,
            "FigCraft reply exceeded the plugin size limit; export the saved design with the CLI"
        );
        let mut bytes = vec![0; len];
        let got = unsafe { reply_read(bytes.as_mut_ptr(), len) };
        ensure!(got == len, "FigCraft supplied an incomplete reply");
        Ok(String::from_utf8(bytes)?)
    }

    fn latest_reply() -> Result<String> {
        read_reply(unsafe { reply_len() })
    }

    fn host(request: &Call) -> Result<Value> {
        let params = serde_json::to_vec(&request.params)?;
        let status = unsafe {
            call(
                request.command.as_ptr(),
                request.command.len(),
                params.as_ptr(),
                params.len(),
            )
        };
        let reply = latest_reply()?;
        ensure!(status == 0, "{}: {reply}", request.command);
        serde_json::from_str(&reply).with_context(|| format!("decode {} result", request.command))
    }

    fn panel(notes: &[String]) -> Result<()> {
        let mut controls = vec![
            json!({"type":"select","name":"scope","label":"Export scope","options":["Selection","Screen","Page","Project","Components","Tokens"]}),
            json!({"type":"text","name":"target","label":"Screen or page name / ID"}),
            json!({"type":"boolean","name":"cargo","label":"Generate Cargo project"}),
            json!({"type":"boolean","name":"omit_raster","label":"Omit embedded raster images"}),
            json!({"type":"boolean","name":"svg_vectors","label":"Keep vectors as SVG files"}),
            json!({"type":"text","name":"mapping","label":"Mapping JSON by layer ID or name"}),
            json!({"type":"number","name":"line","label":"First preview line","min":1,"max":10000}),
            json!({"type":"button","name":"preview","label":"Preview code"}),
            json!({"type":"button","name":"warnings","label":"Warnings"}),
            json!({"type":"button","name":"save","label":"Choose snapshot destination…"}),
            json!({"type":"button","name":"validation","label":"Validate"}),
            json!({"type":"button","name":"sync","label":"Sync preview"}),
        ];
        for note in notes.iter().take(16) {
            controls.push(json!({"type":"note","label":note.chars().map(|c| if c.is_control() { ' ' } else { c }).take(930).collect::<String>()}));
        }
        let spec = serde_json::to_vec(&json!({"title":"Fig2Slint","controls":controls}))?;
        let status = unsafe { ui_show(spec.as_ptr(), spec.len()) };
        if status != 0 {
            anyhow::bail!("FigCraft panel: {}", latest_reply()?);
        }
        Ok(())
    }

    fn run(input: Value) -> Result<String> {
        let control = input["event"]["control"].as_str().unwrap_or("");
        let values = &input["values"];
        match control {
            "" => {
                panel(&["Choose an export scope. Save a snapshot to validate, synchronize or write an output directory with the local CLI.".into()])?;
                return Ok("{}".into());
            }
            "sync" => {
                panel(&["Save a snapshot, then run fig2slint sync snapshot.json --output PROJECT --dry-run --diff. The CLI reads the export manifest and checks for edits and conflicts.".into()])?;
                return Ok("{}".into());
            }
            "preview" | "warnings" | "save" | "validation" => {}
            _ => return Ok("{}".into()),
        }
        let results = inspect_calls()
            .iter()
            .map(host)
            .collect::<Result<Vec<_>>>()?;
        let request = export_request(&input, &results[0])?;
        let bundle = capture(results, request)?;
        let design = bundle.adapt(&BTreeMap::new())?;
        let export = fig2slint_codegen::generate(&design, &bundle.request, &BTreeMap::new())?;
        if matches!(control, "save" | "validation") {
            save_snapshot(&bundle)?;
        }
        panel(&result_notes(&export, control, values))?;
        Ok(serde_json::to_string(
            &json!({"screens":export.screens,"diagnostics":export.diagnostics}),
        )?)
    }

    fn export_request(input: &Value, context: &Value) -> Result<Request> {
        let values = &input["values"];
        let current_page = context["document"]["page"]["id"].to_string();
        let selected: Vec<_> = input["selection"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_u64)
            .map(|id| id.to_string())
            .collect();
        let target = values["target"].as_str().unwrap_or("").trim();
        let scope = match values["scope"].as_str().unwrap_or("Selection") {
            "Selection" => Scope::Selection(selected.clone()),
            "Screen" if target.is_empty() && selected.len() == 1 => {
                Scope::Frame(selected[0].clone())
            }
            "Screen" => Scope::Frame(target.into()),
            "Page" => Scope::Page(if target.is_empty() {
                current_page
            } else {
                target.into()
            }),
            "Project" => Scope::Document,
            "Components" => Scope::Components,
            "Tokens" => Scope::Tokens,
            _ => anyhow::bail!("Pick an export scope"),
        };
        let mapping = values["mapping"].as_str().unwrap_or("").trim();
        let mappings: BTreeMap<String, Mapping> = if mapping.is_empty() {
            BTreeMap::new()
        } else {
            serde_json::from_str(mapping).context("parse mapping JSON")?
        };
        Ok(Request {
            scope,
            generate_project: values["cargo"] == true,
            mappings,
            assets: AssetOptions {
                raster: values["omit_raster"] != true,
                vector: if values["svg_vectors"] == true {
                    VectorOutput::Svg
                } else {
                    VectorOutput::Native
                },
            },
        })
    }

    fn capture(results: Vec<Value>, request: Request) -> Result<Bundle> {
        let mut bundle = Bundle::inspected(results, request)?;
        let mut total = 0;
        for (key, call) in bundle.followup_calls(false)? {
            let value = if call.command == "node.get" {
                host(&call)?
            } else {
                host(&call).unwrap_or_else(|error| json!({"error":error.to_string()}))
            };
            total += value["data"].as_str().map_or(0, str::len);
            ensure!(
                total <= SNAPSHOT_LIMIT,
                "Embedded images exceed the plugin size limit; export the saved design with the CLI"
            );
            bundle.accept(key, value);
        }
        Ok(bundle)
    }

    fn save_snapshot(bundle: &Bundle) -> Result<()> {
        let bytes = serde_json::to_vec(&bundle)?;
        ensure!(
            bytes.len() <= SNAPSHOT_LIMIT,
            "Snapshot exceeds the plugin size limit; export the saved design with the CLI"
        );
        let name = b"fig2slint-snapshot.json";
        let mime = b"application/json";
        let status = unsafe {
            save_file(
                name.as_ptr(),
                name.len(),
                mime.as_ptr(),
                mime.len(),
                bytes.as_ptr(),
                bytes.len(),
            )
        };
        if status != 0 {
            anyhow::bail!("FigCraft save dialog: {}", latest_reply()?);
        }

        Ok(())
    }

    fn result_notes(
        export: &fig2slint_codegen::Export,
        control: &str,
        values: &Value,
    ) -> Vec<String> {
        let summary = format!(
            "{} screens, {} generated files, {} warnings",
            export.screens.len(),
            export.files.len(),
            export.diagnostics.len()
        );
        let mut notes = vec![summary];
        if control == "preview" {
            let path = export
                .screens
                .first()
                .map(|screen| screen.file.as_str())
                .or_else(|| {
                    export
                        .files
                        .keys()
                        .find(|path| path.ends_with(".slint") && !path.contains("/themes/"))
                        .map(String::as_str)
                })
                .unwrap_or("ui/generated/themes/tokens.slint");
            if let Some(bytes) = export.files.get(path) {
                notes.push(path.into());
                let code = String::from_utf8_lossy(bytes);
                let offset =
                    values["line"].as_f64().unwrap_or(1.0).clamp(1.0, 10_000.0) as usize - 1;
                notes.extend(
                    code.lines()
                        .skip(offset)
                        .take(12)
                        .enumerate()
                        .map(|(i, line)| format!("{}  {line}", offset + i + 1)),
                );
                if code.lines().count() > offset + 12 {
                    notes.push(format!(
                        "Set First preview line to {} to continue.",
                        offset + 13
                    ));
                }
            }
        } else {
            notes.extend(
                export
                    .diagnostics
                    .iter()
                    .take(12)
                    .map(|d| format!("{}: {}", d.code, d.message)),
            );
            if control == "validation" {
                notes.push("After saving, run fig2slint export fig2slint-snapshot.json --validate-only. The local Slint compiler checks the generated source in temporary storage.".into());
            } else if control == "save" {
                notes.push("After saving, run fig2slint export fig2slint-snapshot.json --output PROJECT. Use the saved .figcraft file as input when you need vector assets.".into());
            }
        }
        notes
    }
}
