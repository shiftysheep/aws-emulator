// SPDX-License-Identifier: CC0-1.0

//! The refusal this service answers for a customer managed key that cannot be used, and the error
//! channel that carries it.
//!
//! Two things about an answer are decided by the MODEL for a modelled error: the shape — and with
//! it the `__type` a client branches on — and the `@httpError` status. This front door answers a
//! write whose `customerEncryptionKeyArn` names a key it cannot draw a data key under
//! ([`crate::state::customer_managed_key`]) under the modelled `AccessDeniedException` shape but
//! NOT at the status that shape declares: the recorded answer is HTTP 400 carrying
//! `AccessDeniedException`, while the `@httpError` the model puts on that shape says 403
//! (`smithy_query(query="operation",operation="CreateFlow")` reports `httpError 403` for it, as
//! it does for every operation of this model). A refusal at the recorded status therefore cannot
//! be constructed as a plain variant of an operation's `#[operation_error]` enum, so it lives
//! here as [`WireRefusal`].
//!
//! Clients, and the proxies in front of them, branch on the status CLASS before they parse a
//! body, and a 403 is classified unlike a bad request — as an authentication failure to repair by
//! re-signing rather than by fixing what the request named — so the status is part of the answer,
//! not a detail of it. The IAM-layer denial this service answers ahead of every operation
//! (`crate::service::authorization`) is a different condition and keeps the 403 the model
//! declares: that one is the CALLER not being permitted the action, this one is the request
//! naming a key the resource cannot be encrypted under.
//!
//! It lives here once, rather than in each operation's file: what a refusal looks like on the wire
//! is a property of the SERVICE, and the writers that take a `customerEncryptionKeyArn` —
//! `CreateFlow`, `UpdateFlow`, `CreatePrompt`, `UpdatePrompt`, `CreateAgent` and
//! `CreateRetrievalInstruction` — must not answer one condition two ways. An operation carries it
//! by declaring its error channel [`Refusable`], which widens that operation's own modelled
//! channel without changing how any modelled error is rendered.

use ::aws_smithy_schema::serde::SerializableStruct;
use ::aws_smithy_schema::Schema;
use ::smithy_server_runtime::OperationError;

use crate::ops::types::AccessDeniedException;

/// The status this service answers a key it cannot draw a data key under with: the 400 of a
/// client error, as the recorded answer carries it, rather than the 403 the modelled shape's
/// `@httpError` declares.
const KEY_CANNOT_BE_USED_STATUS: u16 = 400;

/// The `__type` such a refusal is named by, which is the modelled shape's own name: only the
/// STATUS of this refusal differs from the model's declaration, and a client branches on the code.
const ACCESS_DENIED_CODE: &str = "AccessDeniedException";

/// A refusal this service words itself, carrying the ONE mapping from the refusal class to the
/// wire code, the HTTP status and the body it answers with.
#[derive(Debug)]
pub enum WireRefusal {
    /// The `customerEncryptionKeyArn` the request named is a key this service cannot draw a data
    /// key under, so the resource could never be encrypted. The body is the modelled
    /// `AccessDeniedException` the operation would otherwise have carried.
    KeyCannotBeUsed(AccessDeniedException),
}

impl WireRefusal {
    /// The refusal reporting that the key a write named cannot be used, stating the one sentence
    /// this service words that condition with
    /// ([`crate::state::customer_managed_key::KEY_CANNOT_BE_USED_MESSAGE`]).
    #[must_use]
    pub fn key_cannot_be_used() -> Self {
        Self::KeyCannotBeUsed(AccessDeniedException {
            message: Some(
                crate::state::customer_managed_key::KEY_CANNOT_BE_USED_MESSAGE.to_string(),
            ),
        })
    }

    /// The body this refusal serializes: the modelled shape itself, so its own schema decides
    /// which members the answer carries.
    fn as_serializable(&self) -> &dyn SerializableStruct {
        match self {
            Self::KeyCannotBeUsed(body) => body,
        }
    }

    /// The schema the answer is written against.
    fn variant_schema(&self) -> &'static Schema {
        match self {
            Self::KeyCannotBeUsed(_) => &crate::ops::types::SCHEMA_ACCESS_DENIED_EXCEPTION,
        }
    }

    /// The code on the wire, which the framework reads from an operation's `shape_name` rather
    /// than from the schema.
    fn error_code(&self) -> &'static str {
        match self {
            Self::KeyCannotBeUsed(_) => ACCESS_DENIED_CODE,
        }
    }

    /// The HTTP status this refusal answers with.
    fn http_status(&self) -> u16 {
        match self {
            Self::KeyCannotBeUsed(_) => KEY_CANNOT_BE_USED_STATUS,
        }
    }

    /// The sentence the body states, for the [`std::fmt::Display`] rendering below.
    fn message(&self) -> &str {
        match self {
            Self::KeyCannotBeUsed(body) => body.message.as_deref().unwrap_or_default(),
        }
    }
}

impl ::std::fmt::Display for WireRefusal {
    fn fmt(&self, f: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        write!(f, "{}: {}", self.error_code(), self.message())
    }
}

impl ::std::error::Error for WireRefusal {}

/// One operation's error channel, widened by the refusal above.
///
/// `Channel` is the operation's own channel — its modelled errors, the scaffold's 501 and the
/// framework's synthetic `ValidationException` — rendered exactly as it is rendered without this
/// wrapper. `Refused` is the service's own refusal, rendered by [`WireRefusal`]. An operation
/// declares `type Error = Refusable<{Op}ErrorModeled>` and keeps writing
/// `Err(SomeModeledError.into())` for every modelled failure.
#[derive(Debug)]
pub enum Refusable<E> {
    /// The operation's own error channel.
    Channel(crate::scaffolded::Scaffolded<E>),
    /// A refusal this service words itself.
    Refused(WireRefusal),
}

impl<E> From<crate::scaffolded::Scaffolded<E>> for Refusable<E> {
    fn from(channel: crate::scaffolded::Scaffolded<E>) -> Self {
        Self::Channel(channel)
    }
}

impl<E> From<WireRefusal> for Refusable<E> {
    fn from(refusal: WireRefusal) -> Self {
        Self::Refused(refusal)
    }
}

impl<E: ::std::fmt::Display> ::std::fmt::Display for Refusable<E> {
    fn fmt(&self, f: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        match self {
            Self::Channel(error) => write!(f, "{error}"),
            Self::Refused(refusal) => write!(f, "{refusal}"),
        }
    }
}

/// `source()` forwards to the wrapped failure rather than taking the default `None`.
impl<E: ::std::error::Error + 'static> ::std::error::Error for Refusable<E> {
    fn source(&self) -> Option<&(dyn ::std::error::Error + 'static)> {
        match self {
            Self::Channel(error) => error.source(),
            Self::Refused(refusal) => refusal.source(),
        }
    }
}

/// Every method delegates: the operation's own channel renders a modelled error exactly as it
/// would without this wrapper, and a refusal renders as [`WireRefusal`] states it — so every
/// operation that carries this channel answers one condition exactly as its siblings do.
impl<E: OperationError> OperationError for Refusable<E> {
    fn as_serializable(&self) -> &dyn SerializableStruct {
        match self {
            Self::Channel(error) => error.as_serializable(),
            Self::Refused(refusal) => refusal.as_serializable(),
        }
    }

    fn variant_schema(&self) -> &'static Schema {
        match self {
            Self::Channel(error) => error.variant_schema(),
            Self::Refused(refusal) => refusal.variant_schema(),
        }
    }

    fn shape_name(&self) -> &'static str {
        match self {
            Self::Channel(error) => error.shape_name(),
            Self::Refused(refusal) => refusal.error_code(),
        }
    }

    fn http_status(&self) -> u16 {
        match self {
            Self::Channel(error) => error.http_status(),
            Self::Refused(refusal) => refusal.http_status(),
        }
    }

    fn query_error_code(&self) -> Option<&'static str> {
        match self {
            Self::Channel(error) => error.query_error_code(),
            // Nothing to honour: the modelled `AccessDeniedException` carries no `awsQueryError`
            // trait, and this service speaks `restJson1` in any case.
            Self::Refused(_) => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the refusal for a key that cannot be used is answered under the modelled
    /// `AccessDeniedException` code at the recorded HTTP 400, carrying this service's one
    /// sentence for that condition.
    #[test]
    fn the_key_refusal_carries_the_recorded_code_status_and_sentence() {
        let refusal = WireRefusal::key_cannot_be_used();
        let actual = (
            refusal.error_code(),
            refusal.http_status(),
            refusal.message().to_string(),
        );
        let expected = (
            "AccessDeniedException",
            400,
            crate::state::customer_managed_key::KEY_CANNOT_BE_USED_MESSAGE.to_string(),
        );
        assert_eq!(
            actual, expected,
            "case {:?}: expected {expected:?}, got {actual:?}",
            "a key no data key can be drawn under"
        );
    }
}
