use super::*;

impl Adapter {
    pub(super) fn read_tokens(&mut self, raw: &Json, styles: &Json) {
        for collection in entries(&raw["collections"]) {
            self.read_collection(collection);
        }
        for variable in entries(&raw["variables"]) {
            self.read_variable(variable);
        }
        for style in entries(styles) {
            self.read_style(style);
        }
    }

    fn read_collection(&mut self, collection: &Json) {
        let modes = entries(&collection["modes"])
            .filter_map(|mode| Some((mode["id"].as_str()?.into(), mode["name"].as_str()?.into())))
            .collect();
        self.design.collections.insert(
            s(&collection["id"]).into(),
            Collection {
                name: s(&collection["name"]).into(),
                modes,
            },
        );
    }

    fn read_variable(&mut self, raw: &Json) {
        let id = s(&raw["id"]);
        let normalized = s(&raw["resolvedType"]);
        let Some(kind) = variable_type(normalized) else {
            self.warn(
                "token-type",
                None,
                format!("Skipping token {id:?} of type {normalized:?}"),
            );
            return;
        };
        let values = fields(&raw["values"])
            .filter_map(|(mode, raw)| {
                let value = variable_value(raw);
                if value.is_none() {
                    self.warn(
                        "token-value",
                        None,
                        format!("Token {id:?} has an unsupported value in {mode:?}"),
                    );
                }
                value.map(|value| (mode.clone(), value))
            })
            .collect();
        self.design.tokens.insert(
            id.into(),
            Token {
                name: s(&raw["name"]).into(),
                collection: s(&raw["collection"]).into(),
                kind,
                values,
            },
        );
    }

    fn read_style(&mut self, style: &Json) {
        match s(&style["type"]) {
            "text" => self.read_text_style(style),
            "paint" => self.read_paint_style(style),
            "effect" | "grid" | "animation" => self.warn(
                "style-type",
                None,
                format!("Style {:?} requires manual integration", style["name"]),
            ),
            _ => {}
        }
    }

    fn read_text_style(&mut self, style: &Json) {
        let props = &style["style"];
        let size = n(&props["font_size"], 12.0);
        let fields = [
            ("fontSize", ValueType::Number, Value::Number(size)),
            (
                "fontFamily",
                ValueType::String,
                Value::String(s(&props["font_family"]).into()),
            ),
            (
                "letterSpacing",
                ValueType::Number,
                Value::Number(spacing(&props["letter_spacing"], size)),
            ),
        ];
        for (key, kind, value) in fields {
            let value = style["bound"][key]
                .as_str()
                .map_or(value, |id| Value::Alias(id.into()));
            self.style_token(style, "Typography", (key, kind, value));
        }
    }

    fn read_paint_style(&mut self, style: &Json) {
        let paints: Vec<_> = entries(&style["paints"]).collect();
        let [paint] = paints.as_slice() else {
            return;
        };
        if paint["type"] != "solid" || n(&paint["opacity"], 1.0) != 1.0 {
            return;
        }
        if let Some(value) = color(&paint["color"]) {
            self.style_token(
                style,
                "Paint styles",
                ("color", ValueType::Color, Value::Color(value)),
            );
        }
    }

    fn style_token(&mut self, style: &Json, name: &str, field: (&str, ValueType, Value)) {
        let (key, kind, value) = field;
        let id = s(&style["id"]);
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
                kind,
                values: BTreeMap::from([("default".into(), value)]),
            },
        );
    }
}

fn spacing(raw: &Json, size: f64) -> f64 {
    let value = n(&raw["value"], 0.0);
    match s(&raw["unit"]) {
        "percent" => value * size / 100.0,
        "px" => value,
        _ => 0.0,
    }
}

fn variable_type(kind: &str) -> Option<ValueType> {
    Some(match kind {
        "color" => ValueType::Color,
        "number" => ValueType::Number,
        "string" => ValueType::String,
        "boolean" => ValueType::Bool,
        _ => return None,
    })
}

fn variable_value(raw: &Json) -> Option<Value> {
    let value = &raw["value"];
    match s(&raw["type"]) {
        "alias" => value.as_str().map(|v| Value::Alias(v.into())),
        "color" => color(value).map(Value::Color),
        "number" => value
            .as_f64()
            .filter(|v| v.abs() <= 1_000_000.0)
            .map(Value::Number),
        "string" | "boolean" => simple(value),
        _ => None,
    }
}
