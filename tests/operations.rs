//! The published document of an operation, and the digest of its contract.
#![cfg(feature = "operations")]

use std::time::{Duration, Instant};

use contreforts_core::operations::{
    CallContext, Effect, ErrorSpec, Operation, OperationDocument, OperationError, OperationMeta,
    Repeat,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[allow(dead_code)]
struct CreateIssue {
    repository: Option<String>,
    /// A field, not the keyword.
    title: String,
    #[schemars(extend("x-contreforts-widget" = "textarea"))]
    description: String,
}

#[derive(Serialize, JsonSchema)]
struct Created {
    number: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    url: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    labels: Vec<String>,
}

const META: OperationMeta = OperationMeta {
    errors: &[
        ErrorSpec {
            code: "NOT_FOUND",
            description: "No such repository.",
        },
        ErrorSpec {
            code: "ARCHIVED",
            description: "The repository is archived.",
        },
    ],
    label: "Create an issue",
    ..OperationMeta::new("forgejo.create-issue", 1, "use")
};

struct Fake(OperationMeta);

#[async_trait::async_trait]
impl Operation for Fake {
    type Input = CreateIssue;
    type Output = Created;

    fn meta(&self) -> OperationMeta {
        self.0
    }

    fn target(&self, input: &CreateIssue) -> Option<String> {
        input.repository.clone()
    }

    async fn run(&self, cx: &CallContext, input: CreateIssue) -> Result<Created, OperationError> {
        let repository = input.repository.unwrap_or_else(|| cx.target.clone());
        if repository == "gone" {
            return Err(OperationError::business("NOT_FOUND", repository));
        }
        Ok(Created {
            number: 1,
            url: Some(format!("{repository}#{}", cx.idempotency_key)),
            labels: vec![],
        })
    }
}

fn document(meta: OperationMeta) -> OperationDocument {
    OperationDocument::of(&Fake(meta)).unwrap()
}

/// The digest after `change` on the document of [`META`].
fn changed(change: impl FnOnce(&mut OperationDocument)) -> String {
    let mut document = document(META);
    change(&mut document);
    document.digest().unwrap()
}

fn with_input(schema: Value) -> String {
    changed(|d| d.input_schema = schema)
}

#[tokio::test]
async fn an_operation_runs_on_the_target_of_the_asset() {
    let cx = CallContext {
        idempotency_key: "k1".into(),
        caller: "engine".into(),
        asset: "support".into(),
        target: "team/app".into(),
        settings: Default::default(),
        deadline: Instant::now() + Duration::from_secs(30),
    };
    let input = |v| serde_json::from_value::<CreateIssue>(v).unwrap();
    let named = input(json!({ "repository": "gone", "title": "t", "description": "d" }));
    assert_eq!(Fake(META).target(&named).as_deref(), Some("gone"));
    let refused = Fake(META).run(&cx, named).await.err().unwrap();
    assert_eq!(refused, OperationError::business("NOT_FOUND", "gone"));

    let unnamed = input(json!({ "title": "t", "description": "d" }));
    assert_eq!(Fake(META).target(&unnamed), None);
    let done = Fake(META).run(&cx, unnamed).await.unwrap();
    assert_eq!(done.url.as_deref(), Some("team/app#k1"));
}

#[test]
fn the_document_carries_its_own_digest() {
    let document = document(META);
    assert_eq!(document.contract, document.digest().unwrap());
    let read: OperationDocument =
        serde_json::from_str(&serde_json::to_string(&document).unwrap()).unwrap();
    assert_eq!(read, document);
    assert_eq!(read.contract, read.digest().unwrap());
}

#[test]
fn the_document_as_published() {
    let value = serde_json::to_value(document(META)).unwrap();
    assert_eq!(value["name"], "forgejo.create-issue");
    assert_eq!(value["effect"], "write");
    assert_eq!(value["repeat"], "ask");
    assert_eq!(value["maxTimeout"], "30s");
    assert_eq!(value["errors"][0]["code"], "NOT_FOUND");
    // Titles and widgets are published: the editor uses them.
    assert_eq!(
        value["inputSchema"]["properties"]["description"]["x-contreforts-widget"],
        "textarea"
    );
    // What the output leaves out when empty isn't promised.
    assert_eq!(value["outputSchema"]["required"], json!(["number"]));
}

#[test]
fn repeat_is_written_as_in_the_call() {
    let write = |repeat| {
        let document = document(OperationMeta { repeat, ..META });
        serde_json::to_value(document).unwrap()["repeat"].clone()
    };
    let hours = |h: u64| Repeat::SafeFor(Duration::from_secs(h * 3600));
    assert_eq!(write(hours(24)), json!({ "safeFor": "24h" }));
    let short = Repeat::SafeFor(Duration::from_millis(90_900));
    assert_eq!(write(short), json!({ "safeFor": "90s" }));
    for (text, repeat) in [
        (json!({ "safeFor": "24h" }), Some(hours(24))),
        (json!({ "safeFor": "120m" }), Some(hours(2))),
        (json!({ "safeFor": "7200s" }), Some(hours(2))),
        (json!({ "safeFor": "24" }), None),
        (json!({ "safeFor": "h" }), None),
        (json!({ "safeFor": "+1h" }), None),
        (json!({ "safeFor": "é" }), None),
        (json!({ "safeFor": "18446744073709551615h" }), None),
    ] {
        assert_eq!(serde_json::from_value(text.clone()).ok(), repeat, "{text}");
    }
    let read = document(OperationMeta {
        effect: Effect::Read,
        ..META
    });
    assert_eq!(read.repeat, None);
}

#[test]
fn an_operation_that_declares_no_effect_is_a_write() {
    assert_eq!(OperationMeta::new("a.b", 1, "use").effect, Effect::Write);
    let mut value = serde_json::to_value(document(META)).unwrap();
    value.as_object_mut().unwrap().remove("effect");
    let read: OperationDocument = serde_json::from_value(value).unwrap();
    assert_eq!(read.effect, Effect::Write);
    assert_eq!(read.digest().unwrap(), read.contract);
}

#[test]
fn the_digest_ignores_what_is_for_people_and_for_the_proxy() {
    let same = document(META).contract;
    for meta in [
        OperationMeta {
            label: "Open a ticket",
            ..META
        },
        OperationMeta {
            description: "Longer.",
            ..META
        },
        OperationMeta {
            repeat: Repeat::SafeFor(Duration::from_secs(3600)),
            ..META
        },
        OperationMeta {
            max_timeout: Duration::from_secs(5),
            ..META
        },
    ] {
        assert_eq!(document(meta).contract, same, "{meta:?}");
    }
    assert_eq!(same, changed(|d| d.errors.reverse()));
    assert_eq!(same, changed(|d| d.errors[0].description.clear()));
    assert_eq!(
        same,
        changed(|d| {
            let schema = d.input_schema.as_object_mut().unwrap();
            for keyword in ["title", "description", "$comment", "x-icon"] {
                schema.insert(keyword.into(), "new".into());
            }
            schema["required"].as_array_mut().unwrap().reverse();
            let field = &mut schema["properties"]["title"];
            field["description"] = "Another help text.".into();
            field["examples"] = json!(["Broken door"]);
        })
    );
}

#[test]
fn the_digest_sees_what_a_caller_relies_on() {
    let same = document(META).contract;
    let mut seen = vec![
        same,
        changed(|d| d.name = "forgejo.open-issue".into()),
        changed(|d| d.version = 2),
        changed(|d| d.action = "modify".into()),
        changed(|d| d.effect = Effect::Read),
        changed(|d| d.errors[0].code = "MISSING".into()),
        changed(|d| drop(d.errors.pop())),
        changed(|d| d.input_schema["properties"]["title"]["maxLength"] = 10.into()),
        changed(|d| d.output_schema["properties"]["number"]["type"] = "string".into()),
        changed(|d| d.input_schema["required"] = json!(["title"])),
        changed(|d| d.input_schema["additionalProperties"] = true.into()),
    ];
    let count = seen.len();
    seen.sort();
    seen.dedup();
    assert_eq!(seen.len(), count);
}

#[test]
fn a_field_named_as_a_keyword_stays() {
    for name in ["title", "description", "examples", "$comment", "x-ray"] {
        let without = changed(|d| {
            let fields = d.input_schema["properties"].as_object_mut().unwrap();
            fields.remove(name);
        });
        let with = changed(|d| {
            d.input_schema["properties"][name] = json!({ "type": "integer" });
        });
        assert_ne!(with, without, "{name}");
    }
}

#[test]
fn keywords_are_removed_at_every_depth_and_data_is_kept() {
    let nested = |inner: Value| {
        with_input(json!({
            "$defs": { "title": inner },
            "properties": { "a": { "type": "array", "items": inner } },
            "prefixItems": [inner],
            "additionalProperties": inner,
            "oneOf": [{ "not": inner }, { "if": inner, "then": true }]
        }))
    };
    let plain = nested(json!({ "type": "string" }));
    assert_eq!(plain, nested(json!({ "type": "string", "title": "T" })));
    assert_ne!(plain, nested(json!({ "type": "integer" })));
    // Values of the caller, not keywords.
    for keyword in ["const", "default", "enum"] {
        let with = |title| with_input(json!({ keyword: [{ "title": title }] }));
        assert_ne!(with("a"), with("b"), "{keyword}");
    }
}

/// The value was computed apart from this crate. **If it changes, every process already bound is
/// refused until it is deployed again.**
#[test]
fn the_digest_of_a_known_document() {
    let document: OperationDocument = serde_json::from_value(json!({
        "name": "matrix.notify", "version": 1, "action": "use", "contract": "",
        "label": "Send a message",
        "errors": [{ "code": "TOO_LONG", "description": "Too long." }, { "code": "NOT_FOUND" }],
        "inputSchema": {
            "$schema": "https://json-schema.org/draft/2020-12/schema",
            "title": "Notify", "type": "object",
            "properties": {
                "é": { "type": "integer", "minimum": 0.0, "description": "Accents too." },
                "title": { "type": "string", "x-contreforts-widget": "textarea" }
            },
            "required": ["é", "title"], "additionalProperties": false
        },
        "outputSchema": { "type": "object" }
    }))
    .unwrap();
    assert_eq!(
        document.digest().unwrap(),
        "sha256:af5ed3a92e6a3151aaba7008525e208ee36f9f365774a90c3852a7c8d61b75f9"
    );
}

/// The same for the schemas that `schemars` makes: a new version of it that writes them otherwise
/// has the same effect, so it must not go unseen.
#[test]
fn the_digest_of_a_generated_document() {
    assert_eq!(
        document(META).contract,
        "sha256:e02f64b09f4f9dc1efd48464af4a2c31133ebd919940345ba1bad129a27c7ce3"
    );
}

#[test]
fn the_settings_of_an_asset_are_read_as_the_type_of_the_connector() {
    #[derive(Debug, Default, PartialEq, Deserialize)]
    #[serde(default, deny_unknown_fields)]
    struct Settings {
        language: Option<String>,
    }
    let read = |settings: serde_json::Value| {
        let cx = CallContext {
            idempotency_key: "k".into(),
            caller: "engine".into(),
            asset: "support".into(),
            target: "t".into(),
            settings: serde_json::from_value(settings).unwrap(),
            deadline: Instant::now(),
        };
        cx.read_settings::<Settings>()
    };
    assert_eq!(read(json!({})).unwrap(), Settings::default());
    let language = Some("fr".to_owned());
    assert_eq!(
        read(json!({ "language": "fr" })).unwrap(),
        Settings { language }
    );
    for wrong in [json!({ "langage": "fr" }), json!({ "language": 1 })] {
        let error = read(wrong).unwrap_err();
        assert!(matches!(error, OperationError::Unavailable(_)), "{error}");
    }
}
