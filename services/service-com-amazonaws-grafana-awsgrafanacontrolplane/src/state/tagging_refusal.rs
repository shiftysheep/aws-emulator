// SPDX-License-Identifier: CC0-1.0

//! The error CHANNEL this service's three `/tags/{resourceArn}` operations answer through, and
//! the classes the resource-tagging layer in front of them refuses a request in: an ARN that
//! names no resource, and a tag collection carrying an entry outside the window the model
//! publishes for it — which is why `CreateWorkspace`, the other operation that carries a
//! collection of its own, answers through this channel too.
//!
//! `TagResource`, `UntagResource` and `ListTagsForResource` share ONE route
//! (`/tags/{resourceArn}`, by method) and are answered by that layer rather than by this
//! service's own workspace operations. Recorded behaviour: a well-formed workspace ARN whose
//! id was never issued is refused there with an error code this model declares NOWHERE —
//! `smithy_query(query="operation",operation="TagResource,UntagResource,ListTagsForResource")`
//! lists `AccessDeniedException`, `InternalServerException`, `ResourceNotFoundException`,
//! `ThrottlingException` and `ValidationException` and nothing else — so it cannot be a
//! variant of an operation's generated error enum, and a client branches on the code, so
//! answering it under the modelled `ResourceNotFoundException` would send a caller into the
//! wrong `catch` and disclose the id and the account in a sentence the layer says nothing
//! in.
//!
//! The refusal ITSELF — its code, its status, its fixed sentence and the
//! `smithy.framework` shape it is written through — is the shared
//! [`::service_common::tagging_refusal`]'s, because the same layer fronts several services
//! and two of them must not drift in the code a client branches on. What lives here is the
//! channel [`TaggingError`], which names this crate's own scaffold wrapper and so cannot
//! live in a shared crate.
//!
//! The WORKSPACE operations keep the modelled spelling: `DescribeWorkspace` and its siblings
//! answer `ResourceNotFoundException` naming the id and the account, which an SDK unmarshals
//! into a different exception class, so a client can tell a tag-plane miss from a workspace
//! read's miss.

use ::aws_smithy_schema::serde::SerializableStruct;
use ::aws_smithy_schema::Schema;
use ::service_common::tagging_refusal::TaggingRefusal;
use ::smithy_server_runtime::OperationError;

use crate::scaffolded::Scaffolded;

/// The wire error code the tag plane names a resource it did not find by, for the one place
/// this crate needs it as a plain value (its own tests).
pub use ::service_common::tagging_refusal::TAG_NOT_FOUND_ERROR_CODE as TAG_NOT_FOUND_CODE;

/// The fixed sentence that refusal states — naming neither the ARN, the id nor the account.
pub use ::service_common::tagging_refusal::TAG_NOT_FOUND_MESSAGE as TAG_NOT_FOUND_SENTENCE;

/// The fixed sentence the tag plane states for an ARN it READ and which names no resource
/// of this service — as distinct from a value it could not read as an ARN at all, which it
/// states as [`TAG_BAD_SYNTAX_SENTENCE`].
pub use ::service_common::tagging_refusal::TAG_BAD_REQUEST_MESSAGE as TAG_BAD_SYNTAX_SENTENCE;

/// The fixed sentence the tag plane states for a well-formed ARN that names no resource of
/// this service: the bad-request class's sentence for THIS family, which says nothing of the
/// value it was handed.
pub const INVALID_RESOURCE_ARN: &str = "Invalid input resource arn";

/// The error channel of a tag-plane operation: two channels, not one.
///
/// [`Self::Scaffolded`] is the usual one — the operation's own modelled errors, plus the
/// refusals the scaffold channel words — and [`Self::TagPlane`] is the tagging layer's own
/// refusal, which this model declares on no shape. Generic over the operation's modelled
/// error enum, so all three tag-plane operations share one spelling of the second channel.
#[derive(Debug)]
pub enum TaggingError<E> {
    /// A modelled error, or a refusal the scaffold channel words.
    Scaffolded(Scaffolded<E>),
    /// The tagging layer's own refusal: its code, status, sentence and shape.
    TagPlane(TaggingRefusal),
}

impl<E> TaggingError<E> {
    /// The layer's refusal of a `resourceArn` it read and resolved to no resource of this
    /// service — a workspace id that was never issued, or one whose workspace is gone.
    #[must_use]
    pub fn not_found() -> Self {
        Self::TagPlane(TaggingRefusal::not_found())
    }

    /// The layer's refusal of a value it could not read as an ARN AT ALL: a bad request
    /// about the value it was handed, stated in the layer's own fixed sentence for that
    /// class.
    #[must_use]
    pub fn malformed_resource_arn() -> Self {
        Self::TagPlane(TaggingRefusal::malformed_resource_arn())
    }

    /// The layer's refusal of an ARN it READ which names no resource this service tags —
    /// another service's resource, or another resource type of this one. The same class as
    /// the one above, because both are about the value rather than about a missing resource,
    /// in the sentence this family states for it.
    #[must_use]
    pub fn invalid_resource_arn() -> Self {
        Self::TagPlane(TaggingRefusal::worded(
            &::service_common::tagging_refusal::TAG_BAD_REQUEST,
            INVALID_RESOURCE_ARN,
        ))
    }

    /// The layer's refusal of a tag collection carrying an entry outside the window the model
    /// publishes for it, carrying the REPORT that layer states about the collection
    /// ([`crate::state::tag_entry_report`]).
    ///
    /// The bad-request class again, and for the same reason: what is refused is the VALUE the
    /// request carried rather than a resource that is not there — and it is the class the layer
    /// ahead of the handlers refuses a body with, which is where the collection was weighed.
    /// The sentence is the report itself, because a report about a collection quotes that
    /// collection and so cannot be fixed text.
    #[must_use]
    pub fn tag_entry_report(report: String) -> Self {
        Self::TagPlane(TaggingRefusal::reporting(
            &::service_common::tagging_refusal::TAG_BAD_REQUEST,
            report,
        ))
    }
}

impl<E: ::std::fmt::Display> ::std::fmt::Display for TaggingError<E> {
    fn fmt(&self, f: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        match self {
            Self::Scaffolded(error) => write!(f, "{error}"),
            Self::TagPlane(error) => write!(f, "{error}"),
        }
    }
}

/// `source()` forwards to the channel the active variant belongs to rather than taking the
/// default `None`, so a modelled error's own `source()` survives the wrapper.
impl<E: ::std::error::Error + 'static> ::std::error::Error for TaggingError<E> {
    fn source(&self) -> Option<&(dyn ::std::error::Error + 'static)> {
        match self {
            Self::Scaffolded(error) => error.source(),
            Self::TagPlane(error) => error.source(),
        }
    }
}

/// Every method delegates to the channel the active variant belongs to, so a modelled error
/// renders exactly as it does for every other operation of this service and only the
/// layer's own variant answers the layer's code.
impl<E: OperationError> OperationError for TaggingError<E> {
    fn as_serializable(&self) -> &dyn SerializableStruct {
        match self {
            Self::Scaffolded(error) => error.as_serializable(),
            Self::TagPlane(error) => error,
        }
    }

    fn variant_schema(&self) -> &'static Schema {
        match self {
            Self::Scaffolded(error) => error.variant_schema(),
            Self::TagPlane(error) => error.schema(),
        }
    }

    fn shape_name(&self) -> &'static str {
        match self {
            Self::Scaffolded(error) => error.shape_name(),
            Self::TagPlane(error) => error.error_code(),
        }
    }

    fn http_status(&self) -> u16 {
        match self {
            Self::Scaffolded(error) => error.http_status(),
            Self::TagPlane(error) => error.http_status(),
        }
    }

    fn query_error_code(&self) -> Option<&'static str> {
        match self {
            Self::Scaffolded(error) => error.query_error_code(),
            // No `awsQueryError` trait to honour: the layer's shape is in no model, and
            // this service speaks restJson1 in any case.
            Self::TagPlane(_) => None,
        }
    }
}

/// Lets a modelled failure, or a refusal the scaffold channel words, lift into this channel
/// so a handler keeps writing `?` and `.into()`.
impl<E> From<Scaffolded<E>> for TaggingError<E> {
    fn from(scaffolded: Scaffolded<E>) -> Self {
        Self::Scaffolded(scaffolded)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The modelled error enum of one tag-plane operation, which the channel is generic in.
    type Modeled = crate::ops::tag_resource::TagResourceErrorModeled;

    /// RULE: the tag plane's not-found refusal carries the layer's OWN class — the code a
    /// client branches on and the fixed sentence — and not the workspace surface's
    /// `ResourceNotFoundException`, whose sentence names the id and the account.
    #[test]
    fn the_tag_planes_not_found_refusal_carries_the_layers_own_class() {
        let refused: TaggingError<Modeled> = TaggingError::not_found();
        assert_eq!(
            refused.shape_name(),
            "NotFoundException",
            "case \"the wire code\": expected the tag plane's own class, got {:?}",
            refused.shape_name()
        );
        assert_eq!(
            refused.http_status(),
            404,
            "case \"the status\": expected 404, got {}",
            refused.http_status()
        );
        let stated = refused.to_string();
        assert!(
            stated.ends_with("Resource was not found"),
            "case \"the sentence\": expected the layer's fixed sentence, got {stated:?}"
        );
    }

    /// RULE: a refusal of the VALUE is a different class from a refusal about a missing
    /// resource — the bad-request class, in this family's own sentence for an ARN that names
    /// no resource of this service and the layer's for a value that is no ARN at all — so a
    /// client can tell "that string is not an ARN" from "that ARN names nothing".
    #[test]
    fn a_refusal_of_the_value_carries_the_bad_request_class() {
        // (case, the refusal, the sentence it states)
        let rows: Vec<(&str, TaggingError<Modeled>, &str)> = vec![
            (
                "a value that is no ARN at all",
                TaggingError::malformed_resource_arn(),
                "Invalid input resource arn: bad syntax",
            ),
            (
                "an ARN naming no resource this service tags",
                TaggingError::invalid_resource_arn(),
                "Invalid input resource arn",
            ),
        ];
        for (case, refused, sentence) in rows {
            assert_eq!(
                refused.shape_name(),
                "BadRequestException",
                "case {case:?}: expected the layer's bad-request class, got {:?}",
                refused.shape_name()
            );
            assert_eq!(
                refused.http_status(),
                400,
                "case {case:?}: expected 400, got {}",
                refused.http_status()
            );
            let stated = refused.to_string();
            assert!(
                stated.ends_with(sentence),
                "case {case:?}: expected {sentence:?}, got {stated:?}"
            );
        }
    }
}
