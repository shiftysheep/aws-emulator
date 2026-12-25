// SPDX-License-Identifier: CC0-1.0

//! The EMPTINESS of a batch read's name list, refused the way ECR refuses it.
//!
//! Some of this service's reads state their OWN requirement that the list of names they
//! batch over carry something, and ECR answers a request that sends it empty from that
//! requirement rather than from the list's modelled `@length` minimum: the clause names the
//! LIST ECR publishes — not the input member the request spells — and states that it must
//! not be empty, saying nothing of a bound ([`EMPTY_LIST_CONSTRAINT`]). A caller branching
//! on that clause is distinguishing "you asked about nothing" from "one of the names you
//! sent is malformed", which is a different remediation.
//!
//! The model-driven walk cannot word it, for two reasons: it states a `@length` minimum as
//! the bound that was missed ([`crate::service`]), and the seam it is worded through
//! ([`Service::override_refusal`]) is per SERVICE — it is handed the violations and not the
//! operation, so it cannot tell this read's empty list from the empty list of a read whose
//! refusal IS the walk's (`DescribeRepositories`, whose recorded clause states the
//! modelled minimum against the member `repositoryNames`). The list's MAXIMUM is the
//! model's to state here: the recorded refusal of a batch one name past it is the walk's,
//! stating that maximum about the `Member` at the wire member the request spells, so only
//! the EMPTINESS of a list is decided here ([`crate::service`] carries the value classes
//! whose ceiling ECR does state in its own voice).
//!
//! So the requirement is stated where the operation is still known and the walk has not
//! run: [`Service::override_operation`], the one seam a service has before dispatch — the
//! same seam, and the same shape of layer, as this service's request-deserialization leg
//! (`super::unreadable_body`). Nothing else about the request is read: a list with
//! elements in it, an absent list, a body that is not a JSON structure and every other
//! member reach the operation exactly as before, and the list's modelled MAXIMUM is still
//! the walk's to enforce.

use aws_smithy_runtime_api::http::Request as RtRequest;
use aws_smithy_schema::{Schema, ShapeId, ShapeType};
use serde_json::Value;
use smithy_server_runtime::ErasedServiceDefinition;

use super::pre_dispatch_refusal::PreDispatchRefusal;

/// The reads that state their own non-empty requirement on the list they batch over, as
/// (the operation, the wire member carrying the list, the LIST ECR names in the clause).
///
/// Keyed by operation because the requirement is the operation's own: the recorded refusal
/// of `BatchGetRepositoryScanningConfiguration` sent an empty `repositoryNames`
/// (`ScanningConfigurationRepositoryNameList`, `@length(1..25)` —
/// `smithy_query(query="operation", operation="BatchGetRepositoryScanningConfiguration")`)
/// and states the clause against `RepositoryNameList`, the list ECR publishes for a set of
/// repository names, while the recorded refusal of an empty `repositoryNames` on
/// `DescribeRepositories` states the modelled minimum against the member itself. A read
/// absent from this table therefore keeps the walk's own refusal.
const LISTS_WITH_THEIR_OWN_EMPTINESS_RULE: [(&str, &str, &str); 1] = [(
    "BatchGetRepositoryScanningConfiguration",
    "repositoryNames",
    crate::state::REPOSITORY_NAME_LIST_PARAMETER,
)];

/// What such a list failed: it has to name something. Fixed text, naming no bound — the
/// list is empty, so there is nothing of the request to state in it.
const EMPTY_LIST_CONSTRAINT: &str = "Must not be empty";

/// The error code this refusal carries: the client-input error nearly every operation of
/// this service declares, which is also what the model-driven walk's refusal answers with
/// (see [`crate::service::EmulatedService::override_refusal`]) — the request was read and a
/// value in it was refused, so the caller branches on the same code either way.
const INVALID_PARAMETER_EXCEPTION: &str = "InvalidParameterException";

/// The status it carries: 400, `InvalidParameterException`'s modelled status on this
/// protocol.
const INVALID_PARAMETER_STATUS: u16 = 400;

/// Whether this layer refuses `req`: it addresses one of the reads above, and the list that
/// read batches over is there and empty.
pub(super) fn refuses(definition: &dyn ErasedServiceDefinition, req: &RtRequest) -> bool {
    sentence(definition, req).is_some()
}

/// The clause refusing `req`, when the read it addresses states a non-empty requirement on
/// its list and the request sent that list empty.
///
/// `None` is "nothing for THIS layer to refuse": the request names another operation, or
/// one of these reads with a list that carries something — including a list the request
/// leaves out altogether, which is the `@required` member's absence for the walk to refuse.
fn sentence(definition: &dyn ErasedServiceDefinition, req: &RtRequest) -> Option<String> {
    // On this service's protocol the routing key IS the operation name, and it is read
    // through the definition's own protocol so this layer cannot disagree with the router
    // about which operation a request addressed.
    let operation = definition.protocol().routing_key(req).ok()?;
    definition.routing_table().get(operation)?;
    let (_, member, list) = LISTS_WITH_THEIR_OWN_EMPTINESS_RULE
        .iter()
        .find(|(named, _, _)| *named == operation)?;
    empty_list(req.body().bytes().unwrap_or_default(), member)
        .then(|| crate::state::parameter_constraint(list, EMPTY_LIST_CONSTRAINT))
}

/// Whether `body` carries `member` as an EMPTY JSON array.
///
/// Only that one shape answers true: a body that is not a JSON object, a member that is
/// not there, and a member holding anything else — a non-empty array, or a value of another
/// class, which is the codec's to refuse — are all left exactly as they are today.
fn empty_list(body: &[u8], member: &str) -> bool {
    serde_json::from_slice::<Value>(body)
        .ok()
        .as_ref()
        .and_then(|body| body.get(member))
        .and_then(Value::as_array)
        .is_some_and(|names| names.is_empty())
}

/// The `message` member of the shape this refusal renders in.
///
/// Lowercase `message`, as this service's own modelled error shapes spell it: the refusal
/// IS this service's `InvalidParameterException`, so it carries its sentence under the
/// member a client reads that error's sentence from.
static INVALID_PARAMETER_MESSAGE: Schema = Schema::new_member(
    ShapeId::from_static(
        "smithy.framework#InvalidParameterException$message",
        "smithy.framework",
        "message",
    ),
    ShapeType::String,
    "message",
    0,
)
.with_xml_name("Message");

/// Schema for the shape this refusal renders in.
///
/// In the `smithy.framework` namespace for the same reason as the scaffold's synthetic
/// shapes (`crate::scaffolded`) and this service's framing refusal
/// (`super::unreadable_body`): this layer runs ahead of dispatch, where no operation's
/// generated error channel exists to carry a modelled shape, so the shape it serializes
/// must not collide with the modelled one. The wire `__type` is
/// [`INVALID_PARAMETER_EXCEPTION`], passed to the protocol's own error serializer rather
/// than taken from this id, so the caller still sees the modelled code.
static INVALID_PARAMETER_SCHEMA: Schema = Schema::new_struct(
    ShapeId::from_static(
        "smithy.framework#InvalidParameterException",
        "smithy.framework",
        "InvalidParameterException",
    ),
    ShapeType::Structure,
    &[&INVALID_PARAMETER_MESSAGE],
);

/// The refusal this service serves for a request whose batch list is empty: the clause above
/// in this service's own client-input error, answered through the one pre-dispatch layer
/// both such refusals of this service share (`super::pre_dispatch_refusal`).
pub(super) static EMPTY_BATCH_LIST: PreDispatchRefusal = PreDispatchRefusal {
    code: INVALID_PARAMETER_EXCEPTION,
    status: INVALID_PARAMETER_STATUS,
    schema: &INVALID_PARAMETER_SCHEMA,
    member: &INVALID_PARAMETER_MESSAGE,
    sentence,
};

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: only the named member, present and holding an EMPTY array, is this layer's to
    /// refuse — every other body reaches the operation it addressed.
    #[test]
    fn only_a_present_and_empty_list_is_refused() {
        // (the body, whether `repositoryNames` is there and empty)
        let rows: [(&str, bool); 9] = [
            (r#"{"repositoryNames":[]}"#, true),
            (r#"{"repositoryNames":[],"other":1}"#, true),
            (r#"{ "repositoryNames" : [ ] }"#, true),
            (r#"{"repositoryNames":["a"]}"#, false),
            (r#"{"repositoryNames":null}"#, false),
            (r#"{"repositoryNames":"a"}"#, false),
            (r#"{"repositoryName":[]}"#, false),
            ("{}", false),
            ("[]", false),
        ];
        for (body, expected) in rows {
            let refused = empty_list(body.as_bytes(), "repositoryNames");
            assert!(
                refused == expected,
                "case {body:?}: expected {expected:?}, got {refused:?}"
            );
        }
    }

    /// RULE: the clause names the list ECR publishes and states that it must not be empty,
    /// with no bound in it.
    #[test]
    fn the_clause_names_the_published_list_and_no_bound() {
        for (operation, member, list) in LISTS_WITH_THEIR_OWN_EMPTINESS_RULE {
            let clause = crate::state::parameter_constraint(list, EMPTY_LIST_CONSTRAINT);
            assert_eq!(
                clause,
                format!("Invalid parameter at '{list}' failed to satisfy constraint: 'Must not be empty'"),
                "case {operation:?}: the clause must name the published list"
            );
            assert!(
                !clause.contains(member),
                "case {operation:?}: the clause names the published list and not the member \
                 {member:?}, got {clause:?}"
            );
        }
    }
}
