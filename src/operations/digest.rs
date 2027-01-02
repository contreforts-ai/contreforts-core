use std::collections::BTreeSet;

use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};

use super::OperationDocument;

pub fn of(document: &OperationDocument) -> serde_json::Result<String> {
    let codes: BTreeSet<&str> = document.errors.iter().map(|e| e.code.as_str()).collect();
    let covered = json!({
        "name": document.name,
        "version": document.version,
        "action": document.action,
        "effect": document.effect,
        "errors": codes,
        "inputSchema": schema(&document.input_schema),
        "outputSchema": schema(&document.output_schema),
    });
    let canonical = serde_json_canonicalizer::to_vec(&covered)?;
    let hash: String = Sha256::digest(canonical)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    Ok(format!("sha256:{hash}"))
}

/// A schema without what is only there for people.
fn schema(value: &Value) -> Value {
    match value {
        Value::Object(keywords) => keywords
            .iter()
            .filter(|(keyword, _)| !for_people(keyword))
            .map(|(keyword, value)| (keyword.clone(), keyword_value(keyword, value)))
            .collect::<Map<_, _>>()
            .into(),
        Value::Array(schemas) => schemas.iter().map(schema).collect(),
        // `true` and `false` are schemas.
        other => other.clone(),
    }
}

fn for_people(keyword: &str) -> bool {
    matches!(keyword, "title" | "description" | "examples" | "$comment")
        || keyword.starts_with("x-")
}

/// Only what holds schemas is cleaned. Anything else, such as `enum`, `const` or `default`, is
/// data: a `title` in there is a value.
fn keyword_value(keyword: &str, value: &Value) -> Value {
    match (keyword, value) {
        // Here the keys are names, not keywords.
        (
            "properties" | "patternProperties" | "$defs" | "definitions" | "dependentSchemas",
            Value::Object(named),
        ) => named
            .iter()
            .map(|(name, value)| (name.clone(), schema(value)))
            .collect::<Map<_, _>>()
            .into(),
        (
            "items"
            | "prefixItems"
            | "contains"
            | "additionalProperties"
            | "propertyNames"
            | "unevaluatedItems"
            | "unevaluatedProperties"
            | "allOf"
            | "anyOf"
            | "oneOf"
            | "not"
            | "if"
            | "then"
            | "else"
            | "contentSchema",
            _,
        ) => schema(value),
        ("required", Value::Array(names)) => {
            let mut names = names.clone();
            names.sort_by(|a, b| a.as_str().cmp(&b.as_str()));
            names.into()
        }
        _ => value.clone(),
    }
}
