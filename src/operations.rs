//! What a connector offers: operations, such as `matrix.notify`.
//!
//! A connector implements [`Operation`]. A data plane serves it, and publishes an
//! [`OperationDocument`] for each one. **The contract with the callers is that document, not this
//! trait**: a data plane in another language needs nothing of this crate.
//!
//! Nothing here knows of a process, a case or a company. Decided in ADR 0015 of
//! `contreforts-architecture`; the design is in `docs/architecture/connectors/runtime.md`.

mod digest;
mod document;
mod duration;

use std::time::{Duration, Instant};

use schemars::JsonSchema;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

pub use document::{ErrorDocument, OperationDocument};

/// The longest a call may take, unless [`OperationMeta::max_timeout`] says otherwise.
pub const DEFAULT_MAX_TIMEOUT: Duration = Duration::from_secs(30);

/// One operation of a connector. The connector holds its own credentials: it gets them when it is
/// built.
// `async_trait`'s expansion trips clippy's `double_must_use`.
#[allow(clippy::double_must_use)]
#[async_trait::async_trait]
pub trait Operation: Send + Sync + 'static {
    type Input: DeserializeOwned + JsonSchema + Send;
    type Output: Serialize + JsonSchema + Send;

    fn meta(&self) -> OperationMeta;

    /// What the input names in the tool, such as a room. The data plane refuses the call when it
    /// isn't the target of the asset. `None` when the input names nothing: the operation then uses
    /// [`CallContext::target`].
    fn target(&self, input: &Self::Input) -> Option<String>;

    async fn run(
        &self,
        cx: &CallContext,
        input: Self::Input,
    ) -> Result<Self::Output, OperationError>;
}

/// What an operation knows of the call.
#[derive(Debug, Clone)]
pub struct CallContext {
    /// The same at every try of one call. Given to the tool when it recognises such keys.
    pub idempotency_key: String,
    /// Who calls, once checked: to say it in the tool, or to send an answer back later.
    pub caller: String,
    /// The id of the asset that the call is for.
    pub asset: String,
    /// The target of the asset, used when the input names none.
    pub target: String,
    /// What the deployment says of the asset to the connector, such as the language of a room. The
    /// data plane passes it on unread. Never a secret: the connector gets those when it is built.
    pub settings: Map<String, Value>,
    /// When the caller stops waiting.
    pub deadline: Instant,
}

impl CallContext {
    /// The settings of the asset, as the type of the connector. To call before the tool: when they
    /// are wrong, nothing was done. The connector's type should refuse unknown fields.
    pub fn read_settings<T: DeserializeOwned>(&self) -> Result<T, OperationError> {
        serde_json::from_value(Value::Object(self.settings.clone()))
            .map_err(|e| OperationError::Unavailable(format!("the settings of the asset: {e}")))
    }
}

/// How an operation failed. The difference is what became of the tool: after `Unknown`, nobody
/// calls it again without care. **When in doubt, `Unknown`.**
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum OperationError {
    /// The tool said no, with a code declared in [`OperationMeta::errors`]. Nothing was done.
    #[error("{code}: {message}")]
    Business { code: String, message: String },
    /// Not reached, or refused before acting. Nothing was done.
    #[error("tool unavailable: {0}")]
    Unavailable(String),
    /// Anything else: the tool may have acted.
    #[error("outcome unknown: {0}")]
    Unknown(String),
}

impl OperationError {
    pub fn business(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self::Business {
            code: code.into(),
            message: message.into(),
        }
    }
}

/// Whether an operation changes something in the tool.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Effect {
    Read,
    /// The default: an operation that doesn't say counts as a write.
    #[default]
    Write,
}

/// What to do with a write whose outcome is unknown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Repeat {
    /// A person looks in the tool.
    #[default]
    Ask,
    /// The tool recognises the key for that long, counted from the first try: until then, the call
    /// is made again with the same key. Declare what the tool really guarantees, with a margin.
    /// Whole seconds; the rest is dropped.
    SafeFor(#[serde(with = "duration")] Duration),
}

/// A code that [`OperationError::Business`] may carry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ErrorSpec {
    /// `SCREAMING_SNAKE_CASE`, such as `NOT_FOUND`.
    pub code: &'static str,
    pub description: &'static str,
}

/// What an operation says of itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OperationMeta {
    /// `<connector>.<operation>`, such as `matrix.notify`.
    pub name: &'static str,
    /// Raised by an incompatible change of the contract.
    pub version: u32,
    /// The ODRL action that a policy has to permit.
    pub action: &'static str,
    pub effect: Effect,
    pub errors: &'static [ErrorSpec],
    /// For a write only.
    pub repeat: Repeat,
    pub max_timeout: Duration,
    pub label: &'static str,
    pub description: &'static str,
}

impl OperationMeta {
    /// The careful defaults: a write, that a person checks after an unknown outcome.
    pub const fn new(name: &'static str, version: u32, action: &'static str) -> Self {
        Self {
            name,
            version,
            action,
            effect: Effect::Write,
            errors: &[],
            repeat: Repeat::Ask,
            max_timeout: DEFAULT_MAX_TIMEOUT,
            label: name,
            description: "",
        }
    }
}
