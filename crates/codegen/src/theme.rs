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
    let mut out = Source::default();
    for (id, collection) in &design.collections {
        if collection.modes.is_empty() {
            continue;
        }
        let names = collection
            .modes
            .iter()
            .map(member)
            .collect::<Vec<_>>()
            .join(", ");
        out.line(
            0,
            format!("export enum {} {{ {names} }}", enum_name(id, collection)),
        );
    }
    out.line(0, "export global DesignTokens {");
    for (id, collection) in &design.collections {
        let Some(first) = collection.modes.first() else {
            continue;
        };
        let ty = enum_name(id, collection);
        out.line(
            1,
            format!(
                "in-out property <{ty}> active-{}-{}: {ty}.{};",
                words(&collection.name).join("-"),
                short_hash(id),
                member(first)
            ),
        );
    }
    for (id, token) in &design.tokens {
        let name = token_name(id, token);
        let ty = type_name(token.kind);
        let mut computed = default_value(token.kind).to_owned();
        if let Some(collection) = design.collections.get(&token.collection) {
            let active = format!(
                "root.active-{}-{}",
                words(&collection.name).join("-"),
                short_hash(&token.collection)
            );
            let default = collection
                .modes
                .first()
                .and_then(|(mode, _)| token.values.get(mode));
            let mut choices = Vec::new();
            for mode in &collection.modes {
                let key = mode_value(&name, &mode.0);
                let expr = token
                    .values
                    .get(&mode.0)
                    .or(default)
                    .and_then(|value| match value {
                        Value::Alias(other) => {
                            let other_token = design
                                .tokens
                                .get(other)
                                .filter(|other| other.kind == token.kind)?;
                            let other_name = token_name(other, other_token);
                            let other_name = if other_token.collection == token.collection {
                                mode_value(&other_name, &mode.0)
                            } else {
                                other_name
                            };
                            Some(format!("root.{other_name}"))
                        }
                        value if value_type(value) == Some(token.kind) => literal(value),
                        _ => None,
                    })
                    .unwrap_or_else(|| {
                        diagnostics.push(Diagnostic::warning(
                            "token-fallback",
                            None,
                            format!(
                                "Token {:?} has no compatible value in mode {:?}",
                                token.name, mode.1
                            ),
                        ));
                        default_value(token.kind).into()
                    });
                out.line(1, format!("out property <{ty}> {key}: {expr};"));
                choices.push((key, member(mode)));
            }
            if let Some((first, rest)) = choices.split_first() {
                computed =
                    rest.iter()
                        .fold(format!("root.{}", first.0), |fallback, (key, member)| {
                            format!(
                                "{active} == {}.{member} ? root.{key} : ({fallback})",
                                enum_name(&token.collection, collection)
                            )
                        });
            }
        } else {
            diagnostics.push(Diagnostic::warning(
                "token-collection",
                None,
                format!("Token {:?} has no collection", token.name),
            ));
        }
        out.line(1, format!("out property <{ty}> {name}: {computed};"));
    }
    out.line(0, "}");
    Ok(out.finish())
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
