//! `contreforts:sendsTo` (contreforts/contreforts-config#28): a secret field names the fields
//! that say where it is sent, so a write that changes one of them must re-send the secret.
//!
//! What this crate owns of that: the term itself, the meta-shape that allows it only on a
//! `contreforts:secret true` property shape, the lint that requires its object to be the
//! `sh:path` of a property on the same node shape, and the digest into
//! `FieldDescriptor::sends_to` (field ids), which `contreforts-config` enforces.

use contreforts_declaration::{
    FormSchema, Rule, SecretBinding, VOCABULARY_TTL, form_schemas, validate,
};

const VALID: &str = include_str!("fixtures/sends-to-valid.ttl");
const NOT_SECRET: &str = include_str!("fixtures/sends-to-not-secret.ttl");
const UNKNOWN_FIELD: &str = include_str!("fixtures/sends-to-unknown-field.ttl");
const CALDAV: &str = include_str!("fixtures/caldav-declaration.ttl");

const NS: &str = "https://contreforts.ds-labs.org/ontologies/sendsto#";

fn schema(ttl: &str) -> FormSchema {
    let mut schemas = form_schemas(ttl).unwrap_or_else(|errors| {
        panic!(
            "expected a schema, got {}",
            errors
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join(" | ")
        )
    });
    assert_eq!(schemas.len(), 1);
    schemas.remove(0)
}

fn sends_to<'a>(schema: &'a FormSchema, id: &str) -> &'a [String] {
    &schema
        .groups
        .iter()
        .flat_map(|g| g.fields.iter())
        .find(|f| f.id == id)
        .unwrap_or_else(|| panic!("no field {id}"))
        .sends_to
}

#[test]
fn the_vocabulary_defines_sends_to() {
    assert!(VOCABULARY_TTL.contains("contreforts:sendsTo a rdf:Property"));
}

#[test]
fn a_valid_binding_validates_and_reaches_the_model_as_path_iris() {
    let declaration = validate(VALID).unwrap_or_else(|v| panic!("{v}"));
    let property = |local: &str| {
        declaration
            .properties
            .iter()
            .find(|p| p.path == format!("{NS}{local}"))
            .unwrap_or_else(|| panic!("no property {local}"))
    };
    assert_eq!(
        property("apiKey").sends_to,
        [format!("{NS}instanceUrl"), format!("{NS}tls")]
    );
    assert_eq!(property("apiSecret").sends_to, [format!("{NS}instanceUrl")]);
    assert!(property("instanceUrl").sends_to.is_empty());
}

#[test]
fn the_digest_carries_the_binding_as_field_ids() {
    let schema = schema(VALID);
    assert_eq!(sends_to(&schema, "apiKey"), ["instanceUrl", "tls"]);
    assert_eq!(sends_to(&schema, "apiSecret"), ["instanceUrl"]);
    assert!(sends_to(&schema, "instanceUrl").is_empty());
    assert!(sends_to(&schema, "label").is_empty());
}

#[test]
fn secret_bindings_lists_every_bound_secret_and_nothing_else() {
    assert_eq!(
        schema(VALID).secret_bindings(),
        [
            SecretBinding {
                secret: "apiKey".into(),
                sends_to: vec!["instanceUrl".into(), "tls".into()],
            },
            SecretBinding {
                secret: "apiSecret".into(),
                sends_to: vec!["instanceUrl".into()],
            },
        ]
    );
    // A declaration with secrets but no binding binds nothing.
    assert!(schema(CALDAV).secret_bindings().is_empty());
}

/// The new key is on every field, `[]` when unbound, and the rest of the wire shape is as before.
#[test]
fn every_serialised_field_carries_sends_to() {
    let json = serde_json::to_value(schema(VALID)).expect("serialises");
    for field in json["groups"][0]["fields"].as_array().expect("fields") {
        let mut keys: Vec<&str> = field
            .as_object()
            .expect("object")
            .keys()
            .map(String::as_str)
            .collect();
        keys.sort_unstable();
        assert_eq!(
            keys,
            [
                "config_field",
                "control",
                "description",
                "id",
                "label",
                "required",
                "secret",
                "sends_to",
                "ui_shape",
                "variant_governed",
            ],
            "{field}"
        );
    }
    assert_eq!(
        json["groups"][0]["fields"][3]["sends_to"],
        serde_json::json!(["instanceUrl", "tls"])
    );
    assert_eq!(
        json["groups"][0]["fields"][0]["sends_to"],
        serde_json::json!([])
    );
}

#[test]
fn sends_to_on_a_field_that_is_not_secret_is_a_meta_shape_violation() {
    let violations = validate(NOT_SECRET).expect_err("sendsTo on a plain field must be refused");
    let meta: Vec<String> = violations
        .iter()
        .filter(|v| v.rule() == Rule::MetaShape)
        .map(ToString::to_string)
        .collect();
    assert_eq!(meta.len(), 1, "{violations}");
    assert!(meta[0].contains("contreforts:sendsTo"), "{}", meta[0]);
    assert!(meta[0].contains("contreforts:secret true"), "{}", meta[0]);
}

#[test]
fn a_binding_to_anything_but_a_field_of_the_same_node_shape_is_refused() {
    let violations = validate(UNKNOWN_FIELD).expect_err("dangling bindings must be refused");
    let lint: Vec<String> = violations
        .iter()
        .filter(|v| v.rule() == Rule::SendsTo)
        .map(ToString::to_string)
        .collect();
    assert_eq!(lint.len(), 3, "{violations}");
    let all = lint.join("\n");
    for named in [
        "https://contreforts.ds-labs.org/ontologies/other#endpoint",
        "https://contreforts.ds-labs.org/ontologies/sendsto#nowhere",
        "\"instanceUrl\"",
    ] {
        assert!(all.contains(named), "no violation names {named}: {all}");
    }
    assert!(
        lint.iter().all(|l| l.contains("Token")),
        "each names the secret: {all}"
    );
}
