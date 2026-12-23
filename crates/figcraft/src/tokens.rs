use super::*;

impl Adapter {
    pub(super) fn read_tokens(&mut self, raw: &Json, styles: &Json) {
        for c in entries(&raw["collections"]) {
            let modes = entries(&c["modes"])
                .filter_map(|m| Some((m["id"].as_str()?.into(), m["name"].as_str()?.into())))
                .collect();
            self.design.collections.insert(
                s(&c["id"]).into(),
                Collection {
                    name: s(&c["name"]).into(),
                    modes,
                },
            );
        }
        for t in entries(&raw["variables"]) {
            let key = s(&t["id"]);
            let ty = match s(&t["resolvedType"]) {
                "color" => ValueType::Color,
                "number" => ValueType::Number,
                "string" => ValueType::String,
                "boolean" => ValueType::Bool,
                ty => {
                    self.warn(
                        "token-type",
                        None,
                        format!("Skipping token {key:?} of type {ty:?}"),
                    );
                    continue;
                }
            };
            let values = fields(&t["values"])
                .filter_map(|(mode, v)| {
                    let x = &v["value"];
                    let value = match s(&v["type"]) {
                        "alias" => x.as_str().map(|v| Value::Alias(v.into())),
                        "color" => color(x).map(Value::Color),
                        "number" => x
                            .as_f64()
                            .filter(|v| v.abs() <= 1_000_000.0)
                            .map(Value::Number),
                        "string" | "boolean" => simple(x),
                        _ => None,
                    };
                    if value.is_none() {
                        self.warn(
                            "token-value",
                            None,
                            format!("Token {key:?} has an unsupported value in {mode:?}"),
                        );
                    }
                    value.map(|value| (mode.clone(), value))
                })
                .collect();
            self.design.tokens.insert(
                key.into(),
                Token {
                    name: s(&t["name"]).into(),
                    collection: s(&t["collection"]).into(),
                    kind: ty,
                    values,
                },
            );
        }
        for style in entries(styles) {
            let id = s(&style["id"]);
            match s(&style["type"]) {
                "text" => {
                    let props = &style["style"];
                    let size = n(&props["font_size"], 12.0);
                    let spacing = &props["letter_spacing"];
                    let spacing = match s(&spacing["unit"]) {
                        "percent" => n(&spacing["value"], 0.0) * size / 100.0,
                        "px" => n(&spacing["value"], 0.0),
                        _ => 0.0,
                    };
                    for (key, value) in [
                        ("fontSize", Value::Number(size)),
                        ("fontFamily", Value::String(s(&props["font_family"]).into())),
                        ("letterSpacing", Value::Number(spacing)),
                    ] {
                        let ty = if key == "fontFamily" {
                            ValueType::String
                        } else {
                            ValueType::Number
                        };
                        let value = style["bound"][key]
                            .as_str()
                            .map_or(value, |id| Value::Alias(id.into()));
                        self.style_token(style, id, key, "Typography", ty, value);
                    }
                }
                "paint" => {
                    let paints: Vec<_> = entries(&style["paints"]).collect();
                    if let [paint] = paints.as_slice()
                        && paint["type"] == "solid"
                        && n(&paint["opacity"], 1.0) == 1.0
                        && let Some(color) = color(&paint["color"])
                    {
                        self.style_token(
                            style,
                            id,
                            "color",
                            "Paint styles",
                            ValueType::Color,
                            Value::Color(color),
                        );
                    }
                }
                "effect" | "grid" | "animation" => {
                    self.warn(
                        "style-type",
                        None,
                        format!("Style {:?} requires manual integration", style["name"]),
                    );
                }
                _ => {}
            }
        }
    }

    fn style_token(
        &mut self,
        style: &Json,
        id: &str,
        key: &str,
        name: &str,
        ty: ValueType,
        value: Value,
    ) {
        let collection = format!("fig2slint:style:{name}");
        self.design
            .collections
            .entry(collection.clone())
            .or_insert_with(|| Collection {
                name: name.into(),
                modes: vec![("default".into(), "Default".into())],
            });
        self.design.tokens.insert(
            format!("style:{id}:{key}"),
            Token {
                name: format!("{}/{key}", s(&style["name"])),
                collection,
                kind: ty,
                values: BTreeMap::from([("default".into(), value)]),
            },
        );
    }
}
