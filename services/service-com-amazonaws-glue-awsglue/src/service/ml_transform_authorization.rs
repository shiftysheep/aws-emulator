// SPDX-License-Identifier: CC0-1.0

//! Whether IAM lets the CALLER of a request that addresses a machine learning TRANSFORM
//! perform the action it asks for, decided IN FRONT of the operation that would serve it.
//!
//! # The rule
//!
//! A machine learning transform is an IAM RESOURCE of this service
//! (`arn:aws:glue:<region>:<account>:mlTransform/<transform id>`, the resource portion the
//! shared table gives that kind — [`crate::state::TaggedResourceKind::MlTransform`]), so every
//! call that addresses one is authorized against the identity-based policies in force on the
//! principal that signed it, against the action `glue:<OperationName>` and THAT ARN: a client
//! holding a grant written for one transform may act on it and on no other, and one holding no
//! grant for the action cannot act on any.
//!
//! The decision is taken BEFORE the request's own input is judged and before anything is looked
//! up, because it is IAM's and not the operation's: a caller the policies do not cover is told
//! it is not authorized rather than told anything about the id it named — whether a transform
//! exists under it, and even whether the id is one the model's bound admits. That ordering is
//! why this is a layer in front of the operation rather than a check inside each handler: the
//! handler runs after the framework's boundary walk, which would answer a value outside
//! `TransformId`'s `@length` first.
//!
//! # What it covers
//!
//! Every operation whose input carries the member a request names a transform by
//! ([`TRANSFORM_ID_MEMBER`]), read off the operation's own input schema
//! ([`addresses_a_transform`]) rather than from a list written here — the reads of a transform
//! and of its task runs, the write and the delete of a transform, and every task run started
//! over one. An operation whose input carries no such member addresses no transform (a create,
//! a listing) and is left exactly as it was.
//!
//! The resource is built from what the REQUEST carried, as sent, which is what keeps the
//! decision independent of whether that transform exists — and of whether the id could name
//! one at all.
//!
//! Three pieces are NOT this layer's, and each is where it already was: WHO the request speaks
//! for and WHAT its policies say ([`crate::state::identity_refusal`], the one gate of this
//! service that reads them), the SENTENCE a refusal carries
//! (`service_common::iam_authorization`, the one wording of this refusal in the tree), and the
//! Data Catalog's own resource-based policy, which is a separate question answered where it
//! already is ([`crate::state::catalog_refusal`]).
//!
//! # Where it sits
//!
//! It WRAPS the operation this service's routing seam picked for the request
//! ([`crate::service::EmulatedService::override_operation`]) rather than replacing it: a
//! request it does not refuse is served by exactly the layer that would have served it, with
//! nothing reordered, re-worded or re-rendered. Wrapping is what puts the decision in front of
//! the layers that answer a request's own input — the constraint refusal this service words
//! itself ([`super::GlueInputValidation`]), the expressions the boundary cannot apply
//! ([`super::declared_patterns`]) and the clause that quotes the whole submitted value
//! ([`super::quoted_values`]) — all of which are behind this one.
//!
//! The two front ends that carry a response of their own surface
//! ([`super::REST_JSON_MEDIA_TYPE_OPERATIONS`] and
//! [`super::metadata_front_door::FRONT_DOOR_OPERATIONS`]) are NOT wrapped: no operation they
//! serve carries [`TRANSFORM_ID_MEMBER`], so no request of theirs is judged here — which
//! [`tests::no_transform_request_is_served_by_another_front_end`] holds them to.
//!
//! A request whose body names no transform at all is not judged here either: there is no
//! resource for a decision to be taken on, so the request is left to the operation's own
//! refusal of a `@required` member it was given no value for.

use std::sync::Arc;

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use ::smithy_server_runtime::{
    BoxFuture, ErasedOperation, OperationContext, ServerHttpProtocol, Service,
};

/// The input member a request names the machine learning transform it addresses by, as the
/// wire carries it.
///
/// Every operation of this API that addresses a transform spells it this way
/// (`smithy_query(query="operation",operation="GetMLTransform,StartMLEvaluationTaskRun,…")`),
/// which is what makes the member — rather than a list of operation names — the thing this
/// layer is keyed by.
const TRANSFORM_ID_MEMBER: &str = "TransformId";

/// The error a request IAM does not permit is refused with: "Access to a resource was denied",
/// the code this model declares for exactly that, at the status this service's client errors
/// carry (`smithy_query(query="operation",operation="UpdateMLTransform")`, which binds
/// `AccessDeniedException` at HTTP 400).
const ACCESS_DENIED_EXCEPTION: &str = "AccessDeniedException";

/// The status such a refusal is answered with; see [`ACCESS_DENIED_EXCEPTION`].
const ACCESS_DENIED_EXCEPTION_STATUS: u16 = 400;

/// Whether the operation `operation` names addresses a machine learning transform: its input
/// carries [`TRANSFORM_ID_MEMBER`].
///
/// Read off the operation's own input schema — the same schemas this service's
/// deserialization layer resolves an operation by ([`super::unreadable_values::input_schema`])
/// — so which operations are judged here follows the MODEL rather than a table that can drift
/// from it. `false` for a routing key this service serves no operation for.
pub(super) fn addresses_a_transform(operation: &str) -> bool {
    super::unreadable_values::input_schema(operation).is_some_and(|input| {
        ::service_common::json_wire_values::member_by_wire_name(input, TRANSFORM_ID_MEMBER)
            .is_some()
    })
}

/// The transform id `req` addresses, exactly as the request carried it, or `None` when its
/// body names none — which is also what a body that is not a JSON object names.
///
/// Read from the request's own bytes rather than from a built input, because the whole point of
/// this layer is to decide before the boundary walk has turned those bytes into one: an id past
/// the member's modelled bound is still the id the caller addressed.
fn addressed_transform_id(req: &RtRequest) -> Option<String> {
    let body: ::serde_json::Value = ::serde_json::from_slice(req.body().bytes()?).ok()?;
    Some(body.get(TRANSFORM_ID_MEMBER)?.as_str()?.to_string())
}

/// Why IAM refuses this request, as the sentence an `AccessDeniedException` carries — or
/// `None` when it permits the call, when the operation addresses no transform, and when the
/// request names none.
///
/// The action is `glue:<OperationName>` and the resource the ARN of the transform the request
/// named; both go to the one gate of this service that reads a principal's policies
/// ([`crate::state::identity_refusal`]), so a refusal stated here cannot word or decide
/// anything differently from the handlers that take the same decision for a Data Catalog
/// resource.
fn refusal<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &OperationContext<'_>,
    req: &RtRequest,
    operation: &str,
) -> Option<String> {
    if !addresses_a_transform(operation) {
        return None;
    }
    let transform_id = addressed_transform_id(req)?;
    let region = crate::state::request_region(ctx.parts());
    let resource = crate::state::TaggedResourceKind::MlTransform.arn(&region, &transform_id);
    crate::state::identity_refusal(engine, ctx, operation, &resource)
}

/// The refusal as this service puts it on the wire: the modelled `AccessDeniedException`
/// carrying `message`, rendered in the protocol the request is served in through the one place
/// this service serializes a refusal it words itself ([`super::serialized_refusal`]).
///
/// The request id is reported here rather than by a scope around the request, because this
/// layer answers BEFORE the one that decides an id for the request it serves
/// ([`super::served_request_id`]) — the same position this service's deserialization layer
/// answers from, which names its own refusals the same way.
fn denied(
    protocol: &dyn ServerHttpProtocol,
    operation: &str,
    message: &str,
) -> Option<RtResponse> {
    let refused = super::serialized_refusal(
        operation,
        protocol,
        &crate::ops::types::AccessDeniedException {
            message: Some(message.to_string()),
        },
        &crate::ops::types::SCHEMA_ACCESS_DENIED_EXCEPTION,
        ACCESS_DENIED_EXCEPTION,
        ACCESS_DENIED_EXCEPTION_STATUS,
    )?;
    Some(::service_common::query_error_envelope::with_request_id_header(refused))
}

/// One layer of this service, served only to a caller IAM allows to perform the action its
/// request asks for on the transform that request addresses.
///
/// It holds no operation of its own: what it wraps is the layer
/// [`crate::service::EmulatedService::override_operation`] picked for the request, which stays
/// the only thing that serves one. The engine is the shared one, so the policies the decision
/// reads are the records IAM persisted for every service of this emulator.
pub(super) struct Authorized<Eng> {
    /// The shared engine the decision's policies are read through.
    engine: Arc<Eng>,
    /// The layer a permitted request is handed to.
    served: Box<dyn ErasedOperation>,
}

impl<Eng> Authorized<Eng> {
    /// Serve `served` to a caller this decision permits.
    pub(super) fn new(engine: Arc<Eng>, served: Box<dyn ErasedOperation>) -> Self {
        Self { engine, served }
    }
}

impl<Eng: Send + Sync + 'static> ErasedOperation for Authorized<Eng> {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(async move {
            let started = ::std::time::Instant::now();
            // The protocol is read, used and dropped inside this one block: `&dyn
            // ErasedServiceDefinition` is not `Sync`, so holding it across the await below
            // would make this future non-`Send`. The routing key is borrowed from the request,
            // which outlives it.
            let refused = {
                let protocol: &dyn ServerHttpProtocol = svc.definition().protocol();
                // WHICH operation this is: the routing key the protocol resolves, which is the
                // operation's own shape name, so the action asked about cannot drift from the
                // operation that would be served.
                protocol.routing_key(req).ok().and_then(|operation| {
                    let message = refusal(&*self.engine, ctx, req, operation)?;
                    Some((operation, denied(protocol, operation, &message)?))
                })
            };
            if let Some((operation, response)) = refused {
                // The row the framework sequence would have recorded for this request, so a
                // refused one is not a hole in the telemetry series — through the one writer
                // of such a row in this service.
                super::record_refusal(
                    ctx,
                    operation,
                    started.elapsed(),
                    ACCESS_DENIED_EXCEPTION_STATUS,
                    ACCESS_DENIED_EXCEPTION,
                );
                return response;
            }
            self.served.run(svc, req, ctx).await
        })
    }

    /// The wrapped layer's own: the framework reads the schemes off the MODELLED operation the
    /// request's routing key names, which is what the model bakes them on, so wrapping cannot
    /// change which schemes sign a request.
    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        self.served.auth_schemes()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: which operations this layer judges follows the MODEL — an operation addresses a
    /// transform exactly when its input carries the member a request names one by — so the
    /// reads, the writes and the task runs of a transform are all judged, and an operation that
    /// addresses none is not.
    #[test]
    fn an_operation_is_judged_when_its_input_names_a_transform() {
        // (case, the routing key, whether the operation addresses a transform)
        let rows = [
            ("the evaluation task run", "StartMLEvaluationTaskRun", true),
            ("a transform read", "GetMLTransform", true),
            ("a transform write", "UpdateMLTransform", true),
            ("a transform delete", "DeleteMLTransform", true),
            ("its task run listing", "GetMLTaskRuns", true),
            ("one of its task runs", "GetMLTaskRun", true),
            ("a task run cancellation", "CancelMLTaskRun", true),
            (
                "a labelling set generation",
                "StartMLLabelingSetGenerationTaskRun",
                true,
            ),
            ("a label export", "StartExportLabelsTaskRun", true),
            ("a label import", "StartImportLabelsTaskRun", true),
            ("the create, which addresses no transform", "CreateMLTransform", false),
            ("the listing, which addresses none either", "GetMLTransforms", false),
            ("an operation of another surface", "GetTable", false),
            ("a routing key this service serves nothing for", "NoSuchOperation", false),
        ];
        for (case, operation, judged) in rows {
            let reached = addresses_a_transform(operation);
            assert_eq!(
                reached, judged,
                "case {case:?}: expected addresses_a_transform({operation}) = {judged}, got \
                 {reached}"
            );
        }
    }

    /// RULE: a request is judged against the transform it NAMES, as the body carried it —
    /// whatever its length, and whether or not an id of that form could name a transform at
    /// all. A body naming none names nothing to decide against.
    #[test]
    fn a_request_is_judged_against_the_transform_id_it_carried() {
        // (case, the request body, the id it addresses)
        let past_the_bound = "t".repeat(256);
        let rows: Vec<(&str, String, Option<String>)> = vec![
            (
                "an id the bound admits",
                r#"{"TransformId":"tfm-12345"}"#.to_string(),
                Some("tfm-12345".to_string()),
            ),
            (
                "an id one byte past the bound",
                format!(r#"{{"TransformId":"{past_the_bound}"}}"#),
                Some(past_the_bound.clone()),
            ),
            (
                "an id supplied empty",
                r#"{"TransformId":""}"#.to_string(),
                Some(String::new()),
            ),
            (
                "an id beside the other members of the call",
                r#"{"TransformId":"tfm-9","TaskRunId":"run-1"}"#.to_string(),
                Some("tfm-9".to_string()),
            ),
            (
                "a body naming no transform",
                r#"{"TaskRunId":"run-1"}"#.to_string(),
                None,
            ),
            (
                "a value of another JSON class",
                r#"{"TransformId":7}"#.to_string(),
                None,
            ),
            ("a body that is no JSON object", "[]".to_string(), None),
        ];
        for (case, body, addressed) in rows {
            let request =
                RtRequest::new(::aws_smithy_types::body::SdkBody::from(body.to_string()));
            let reached = addressed_transform_id(&request);
            assert_eq!(
                reached, addressed,
                "case {case:?}: expected {addressed:?}, got {reached:?}"
            );
        }
    }

    /// RULE: the resource a decision is taken on is spelled as AWS addresses a machine learning
    /// transform, built from the id the request carried.
    #[test]
    fn a_transform_resource_is_addressed_as_aws_addresses_it() {
        let account = ::engine::emulator_account_id();
        // (case, the region, the id, the ARN AWS publishes for that transform)
        let rows = [
            (
                "a transform of this account",
                "us-east-1",
                "tfm-abc",
                format!("arn:aws:glue:us-east-1:{account}:mlTransform/tfm-abc"),
            ),
            (
                "the same transform in another Region",
                "eu-west-1",
                "tfm-abc",
                format!("arn:aws:glue:eu-west-1:{account}:mlTransform/tfm-abc"),
            ),
        ];
        for (case, region, transform_id, expected) in rows {
            let actual = crate::state::TaggedResourceKind::MlTransform.arn(region, transform_id);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: no request this layer judges is served by one of the two front ends this service
    /// does not wrap, so the decision really does sit in front of every request that addresses
    /// a transform.
    #[test]
    fn no_transform_request_is_served_by_another_front_end() {
        for operation in super::super::REST_JSON_MEDIA_TYPE_OPERATIONS
            .iter()
            .chain(super::super::metadata_front_door::FRONT_DOOR_OPERATIONS.iter())
        {
            assert!(
                !addresses_a_transform(operation),
                "case {operation:?}: an operation of another front end must address no \
                 transform, got addresses_a_transform = true"
            );
        }
    }
}
