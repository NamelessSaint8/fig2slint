use super::*;

pub(super) fn token_name(id: &str, token: &Token) -> String {
    format!("{}-{}", words(&token.name).join("-"), short_hash(id))
}

pub(super) fn enum_name(id: &str, collection: &Collection) -> String {
    format!("Mode{}{}", pascal(&words(&collection.name)), short_hash(id))
}

pub(super) fn mode_value(token: &str, mode: &str) -> String {
    format!("{token}-mode-{}", short_hash(mode))
}

fn member(mode: &(Id, String)) -> String {
    format!("{}-{}", words(&mode.1).join("-"), short_hash(&mode.0))
}

fn default_value(ty: ValueType) -> &'static str {
    match ty {
        ValueType::Color => "#00000000",
        ValueType::Number => "0",
        ValueType::String => "\"\"",
        ValueType::Bool => "false",
        ValueType::Image => "@image-url(\"\")",
    }
}

pub(super) fn emit(design: &Design, diagnostics: &mut Vec<Diagnostic>) -> Result<String> {
    let mut checked = BTreeSet::new();
    for id in design.tokens.keys() {
        check_aliases(design, id, &mut BTreeSet::new(), &mut checked)?;
    }
    let mut theme = Theme {
        design,
        diagnostics,
        out: Source::default(),
    };
    theme.collections();
    for (id, token) in &design.tokens {
        theme.token(id, token);
    }
    theme.out.line(0, "}");
    Ok(theme.out.finish())
}

struct Theme<'a> {
    design: &'a Design,
    diagnostics: &'a mut Vec<Diagnostic>,
    out: Source,
}

impl Theme<'_> {
    fn collections(&mut self) {
        let collections = self
            .design
            .collections
            .iter()
            .filter(|(_, c)| !c.modes.is_empty());
        for (id, collection) in collections.clone() {
            let names = collection
                .modes
                .iter()
                .map(member)
                .collect::<Vec<_>>()
                .join(", ");
            self.out.line(
                0,
                format!("export enum {} {{ {names} }}", enum_name(id, collection)),
            );
        }
        self.out.line(0, "export global DesignTokens {");
        for (id, collection) in collections {
            let ty = enum_name(id, collection);
            let property = active_mode(id, collection);
            self.out.line(
                1,
                format!(
                    "in-out property <{ty}> {property}: {ty}.{};",
                    member(&collection.modes[0])
                ),
            );
        }
    }

    fn token(&mut self, id: &str, token: &Token) {
        let name = token_name(id, token);
        let ty = type_name(token.kind);
        let computed = match self.design.collections.get(&token.collection) {
            Some(collection) => self.collection_values(&name, token, collection),
            None => {
                self.diagnostics.push(Diagnostic::warning(
                    "token-collection",
                    None,
                    format!("Token {:?} has no collection", token.name),
                ));
                default_value(token.kind).into()
            }
        };
        self.out
            .line(1, format!("out property <{ty}> {name}: {computed};"));
    }

    fn collection_values(&mut self, name: &str, token: &Token, collection: &Collection) -> String {
        let ty = type_name(token.kind);
        let default = collection
            .modes
            .first()
            .and_then(|(mode, _)| token.values.get(mode));
        let choices: Vec<_> = collection
            .modes
            .iter()
            .map(|mode| {
                let key = mode_value(name, &mode.0);
                let input = token.values.get(&mode.0).or(default);
                let expression = self.mode_expression(token, mode, input);
                self.out
                    .line(1, format!("out property <{ty}> {key}: {expression};"));
                (key, member(mode))
            })
            .collect();
        let Some((first, rest)) = choices.split_first() else {
            return default_value(token.kind).into();
        };
        let active = active_mode(&token.collection, collection);
        let mode_type = enum_name(&token.collection, collection);
        rest.iter()
            .fold(format!("root.{}", first.0), |fallback, (key, member)| {
                format!("root.{active} == {mode_type}.{member} ? root.{key} : ({fallback})")
            })
    }

    fn mode_expression(
        &mut self,
        token: &Token,
        mode: &(Id, String),
        input: Option<&Value>,
    ) -> String {
        let expression = input.and_then(|input| match input {
            Value::Alias(other) => self.alias(token, &mode.0, other),
            value if value_type(value) == Some(token.kind) => literal(value),
            _ => None,
        });
        expression.unwrap_or_else(|| {
            self.diagnostics.push(Diagnostic::warning(
                "token-fallback",
                None,
                format!(
                    "Token {:?} has no compatible value in mode {:?}",
                    token.name, mode.1
                ),
            ));
            default_value(token.kind).into()
        })
    }

    fn alias(&self, token: &Token, mode: &str, id: &str) -> Option<String> {
        let target = self
            .design
            .tokens
            .get(id)
            .filter(|other| other.kind == token.kind)?;
        let name = token_name(id, target);
        let property = if target.collection == token.collection {
            mode_value(&name, mode)
        } else {
            name
        };
        Some(format!("root.{property}"))
    }
}

fn active_mode(id: &str, collection: &Collection) -> String {
    format!(
        "active-{}-{}",
        words(&collection.name).join("-"),
        short_hash(id)
    )
}

fn check_aliases<'a>(
    design: &'a Design,
    id: &'a str,
    stack: &mut BTreeSet<&'a str>,
    done: &mut BTreeSet<&'a str>,
) -> Result<()> {
    if done.contains(id) {
        return Ok(());
    }
    ensure!(
        stack.len() < MAX_DEPTH && stack.insert(id),
        "token alias cycle or depth limit at {id}"
    );
    if let Some(token) = design.tokens.get(id) {
        for value in token.values.values() {
            if let Value::Alias(other) = value {
                check_aliases(design, other, stack, done)?;
            }
        }
    }
    stack.remove(id);
    done.insert(id);
    Ok(())
}
