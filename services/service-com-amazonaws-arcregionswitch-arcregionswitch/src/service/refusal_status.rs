// SPDX-License-Identifier: CC0-1.0

//! The HTTP status this service answers a modelled refusal with, where it is not the one
//! the model gives that error shape.
//!
//! A modelled error carries an `@httpError`, and the framework renders every handler
//! refusal at it. Some of this service's answers are recorded at ANOTHER status — the
//! shape, its `__type` and its message are the model's, only the status is the service's
//! own — so those operations need an error channel that can carry a status beside the
//! error.
//!
//! [`RefusalAtStatus`] is that channel, written once for every operation that needs it
//! rather than per operation: it wraps the same [`crate::scaffolded::Scaffolded`] channel
//! every other operation uses, and adds the one variant that names a status.

use smithy_server_runtime::OperationError;

/// An operation's error channel, for an operation that answers some refusal at a status of
/// this service's own.
///
/// Two variants, because the status is not always the one the model gives the shape:
/// [`Self::Scaffolded`] is the usual channel (a modelled error, the 501, or a refusal the
/// model cannot express), rendered exactly as every other operation renders it, and
/// [`Self::AtStatus`] is a modelled error this service answers at a status of its own —
/// the shape, its `__type` and its message stay the modelled ones.
#[derive(Debug)]
pub enum RefusalAtStatus<E> {
    /// A modelled error, the scaffold 501, or a handler refusal, at the status the model
    /// gives its shape.
    Scaffolded(crate::scaffolded::Scaffolded<E>),
    /// A modelled error at the HTTP status THIS service answers it with.
    AtStatus(E, u16),
}

impl<E> RefusalAtStatus<E> {
    /// The refusal a READ of a plan answers an ARN it resolves no plan from: the modelled
    /// `ResourceNotFoundException` and this service's one plan-not-found sentence
    /// ([`crate::state::plan_not_found_message`]), at
    /// [`crate::state::PLAN_READ_NOT_FOUND_STATUS`] — the status this service answers a
    /// plan read's unresolvable ARN with.
    ///
    /// `modelled` is the operation's own `ResourceNotFoundException` variant, since the
    /// modelled error enum is generated per operation.
    pub fn plan_not_found(modelled: E) -> Self {
        Self::AtStatus(modelled, crate::state::PLAN_READ_NOT_FOUND_STATUS)
    }
}

impl<E: ::std::fmt::Display> ::std::fmt::Display for RefusalAtStatus<E> {
    fn fmt(&self, f: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        match self {
            Self::Scaffolded(error) => write!(f, "{error}"),
            Self::AtStatus(error, _) => write!(f, "{error}"),
        }
    }
}

impl<E: ::std::error::Error + 'static> ::std::error::Error for RefusalAtStatus<E> {
    fn source(&self) -> Option<&(dyn ::std::error::Error + 'static)> {
        match self {
            Self::Scaffolded(error) => error.source(),
            Self::AtStatus(error, _) => error.source(),
        }
    }
}

/// Every method delegates to the modelled error the active variant carries, so the wire
/// shape, the error code and the message are the model's in both variants; only
/// [`RefusalAtStatus::AtStatus`] answers a status of the service's own.
impl<E: OperationError> OperationError for RefusalAtStatus<E> {
    fn as_serializable(&self) -> &dyn ::aws_smithy_schema::serde::SerializableStruct {
        match self {
            Self::Scaffolded(error) => error.as_serializable(),
            Self::AtStatus(error, _) => error.as_serializable(),
        }
    }

    fn variant_schema(&self) -> &'static ::aws_smithy_schema::Schema {
        match self {
            Self::Scaffolded(error) => error.variant_schema(),
            Self::AtStatus(error, _) => error.variant_schema(),
        }
    }

    fn shape_name(&self) -> &'static str {
        match self {
            Self::Scaffolded(error) => error.shape_name(),
            Self::AtStatus(error, _) => error.shape_name(),
        }
    }

    fn http_status(&self) -> u16 {
        match self {
            Self::Scaffolded(error) => error.http_status(),
            Self::AtStatus(_, status) => *status,
        }
    }

    fn query_error_code(&self) -> Option<&'static str> {
        match self {
            Self::Scaffolded(error) => error.query_error_code(),
            Self::AtStatus(error, _) => error.query_error_code(),
        }
    }
}
