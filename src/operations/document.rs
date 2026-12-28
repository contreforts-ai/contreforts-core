use std::time::Duration;

use schemars::JsonSchema;
use schemars::generate::SchemaSettings;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{DEFAULT_MAX_TIMEOUT, Effect, Operation, Repeat, digest, duration};

/// What a data plane publishes of one operation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OperationDocument {
    pub name: String,
    pub version: u32,
    /// The digest of the contract, `sha256:…`. A caller binds to it, and sends it with each call.
    pub contract: String,
    /// The ODRL action that a policy has to permit.
    pub action: String,
    /// Absent is a write.
    #[serde(default)]
    pub effect: Effect,
    #[serde(default)]
    pub errors: Vec<ErrorDocument>,
    /// Absent for a read. For a write, absent is [`Repeat::Ask`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repeat: Option<Repeat>,
    #[serde(default = "default_max_timeout", with = "duration")]
    pub max_timeout: Duration,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub description: String,
    /// JSON Schema, draft 2020-12.
    pub input_schema: Value,
    pub output_schema: Value,
}

/// A business error, as published.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ErrorDocument {
    pub code: String,
    #[serde(default)]
    pub description: String,
}

fn default_max_timeout() -> Duration {
    DEFAULT_MAX_TIMEOUT
}

impl OperationDocument {
    /// The document of `operation`. Fails only if a schema has no canonical JSON.
    pub fn of<Op: Operation>(operation: &Op) -> serde_json::Result<Self> {
        let meta = operation.meta();
        let mut document = Self {
            name: meta.name.into(),
            version: meta.version,
            contract: String::new(),
            action: meta.action.into(),
            effect: meta.effect,
            errors: meta
                .errors
                .iter()
                .map(|e| ErrorDocument {
                    code: e.code.into(),
                    description: e.description.into(),
                })
                .collect(),
            repeat: (meta.effect == Effect::Write).then_some(meta.repeat),
            max_timeout: meta.max_timeout,
            label: meta.label.into(),
            description: meta.description.into(),
            // The input as it is read, the output as it is written: a field left out when empty
            // is optional for whoever reads the output.
            input_schema: schema::<Op::Input>(SchemaSettings::draft2020_12().for_deserialize()),
            output_schema: schema::<Op::Output>(SchemaSettings::draft2020_12().for_serialize()),
        };
        document.contract = document.digest()?;
        Ok(document)
    }

    /// The digest computed again from the rest of the document: [`Self::contract`] should be equal
    /// to it.
    ///
    /// SHA-256 of the canonical JSON (RFC 8785) of what a caller relies on:
    ///
    /// - **covered**: name, version, action, effect, the codes of the errors, both schemas;
    /// - **not covered**: label, descriptions, `repeat`, `maxTimeout`, and in a schema the
    ///   keywords `title`, `description`, `examples`, `$comment` and `x-…`. A **field** with one
    ///   of these names is covered.
    ///
    /// The order of the errors and of the required fields doesn't count. The rest of a schema is
    /// taken as written, so two ways to write the same schema have two digests. For example, the
    /// first doc comment on a variant of a Rust enum turns `enum` into `oneOf`.
    pub fn digest(&self) -> serde_json::Result<String> {
        digest::of(self)
    }
}

fn schema<T: JsonSchema>(settings: SchemaSettings) -> Value {
    settings
        .into_generator()
        .into_root_schema_for::<T>()
        .to_value()
}
