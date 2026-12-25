// SPDX-License-Identifier: CC0-1.0

//! The detector a request's URI PATH names, resolved before the request is refused for a
//! member its BODY does not carry.
//!
//! Every detector-scoped operation of this service answers the SAME refusal for a
//! `DetectorId` label this account and Region do not hold: HTTP 400 under the
//! `InvalidInputException` class, carrying the ownership sentence for a well-formed id
//! and the parameter sentence for a value that could not be a detector id at all
//! ([`crate::state::detector_id_rejection`], which every one of those handlers calls).
//!
//! A request that omits a member the operation requires never reaches the handler that
//! answers it: the request boundary reads the body first, and refuses an ABSENT required
//! member before any handler runs. But an absent member says nothing about the detector
//! the request addressed, and the service's answer is about that detector — so the
//! absence is refused only once the detector it was addressed to resolves. That is what
//! this module decides: it reconsiders exactly that one refusal against the detector the
//! path names, and answers the ownership refusal when the path names one this endpoint
//! does not hold.
//!
//! It reconsiders NOTHING else. A value the request DID supply that the service will not
//! take — a value outside a bound the model declares, an identifier of a shape no id has,
//! a standing the caller does not hold — keeps its own refusal ahead of the detector,
//! which is where this service's other refusal suites pin it; those answers come from the
//! walk and the handlers and travel back untouched.
//!
//! Nothing here writes: the detector is resolved through the same read every handler
//! uses, built through the same constructor, so the refusal answered here and the one the
//! handler would have answered are the same answer in the same words. A refusal the
//! boundary made ran no handler either, so there is nothing to undo.
//!
//! The decision IAM takes about the action is a different question and stays ahead of
//! this one ([`super::authorization`]): a caller the policies refuse must learn nothing
//! about which detectors exist, so an operation that is judged runs that gate first and
//! reaches the request's own answer only once the action is allowed.

use std::sync::Arc;

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use ::smithy_server_runtime::{
    BoxFuture, ErasedOperation, OperationContext, ServerHttpProtocol, Service,
};

use crate::scaffolded::{ClassifiedError, CLASSIFIED_ERROR_SCHEMA};

/// The first path segment every detector-scoped operation is bound under
/// (`/detector/{DetectorId}…` — `smithy_query(operation="GetDetector")`).
const DETECTOR_PATH_SEGMENT: &str = "detector";

/// Every operation of this model whose URI binds a `{DetectorId}` label, i.e. the whole
/// set whose request line addresses one detector, as `Operation::NAME` spells each one.
///
/// Source: each operation's own `@http` URI (`smithy_query(query="digest")`), asserted
/// against the model by this module's own test — so an operation that gains or loses the
/// label fails there instead of resolving its detector in a different order from its
/// siblings. The collection operations bound at `/detector` itself (`CreateDetector`,
/// `ListDetectors`) carry no label and address no detector, so they are not in it.
pub const DETECTOR_SCOPED_OPERATIONS: &[&str] = &[
    "AcceptAdministratorInvitation",
    "AcceptInvitation",
    "ArchiveFindings",
    "CreateFilter",
    "CreateIPSet",
    "CreateInvestigation",
    "CreateMembers",
    "CreatePublishingDestination",
    "CreateSampleFindings",
    "CreateThreatEntitySet",
    "CreateThreatIntelSet",
    "CreateTrustedEntitySet",
    "DeleteDetector",
    "DeleteFilter",
    "DeleteIPSet",
    "DeleteMembers",
    "DeletePublishingDestination",
    "DeleteThreatEntitySet",
    "DeleteThreatIntelSet",
    "DeleteTrustedEntitySet",
    "DescribeMalwareScans",
    "DescribeOrganizationConfiguration",
    "DescribePublishingDestination",
    "DisassociateFromAdministratorAccount",
    "DisassociateFromMasterAccount",
    "DisassociateMembers",
    "GetAdministratorAccount",
    "GetCoverageStatistics",
    "GetDetector",
    "GetFilter",
    "GetFindings",
    "GetFindingsStatistics",
    "GetIPSet",
    "GetInvestigation",
    "GetMalwareScanSettings",
    "GetMasterAccount",
    "GetMemberDetectors",
    "GetMembers",
    "GetRemainingFreeTrialDays",
    "GetThreatEntitySet",
    "GetThreatIntelSet",
    "GetTrustedEntitySet",
    "GetUsageStatistics",
    "InviteMembers",
    "ListCoverage",
    "ListFilters",
    "ListFindings",
    "ListIPSets",
    "ListInvestigationRecords",
    "ListInvestigations",
    "ListMembers",
    "ListPublishingDestinations",
    "ListThreatEntitySets",
    "ListThreatIntelSets",
    "ListTrustedEntitySets",
    "StartMonitoringMembers",
    "StopMonitoringMembers",
    "UnarchiveFindings",
    "UpdateDetector",
    "UpdateFilter",
    "UpdateFindingsFeedback",
    "UpdateIPSet",
    "UpdateMalwareScanSettings",
    "UpdateMemberDetectors",
    "UpdateOrganizationConfiguration",
    "UpdatePublishingDestination",
    "UpdateThreatEntitySet",
    "UpdateThreatIntelSet",
    "UpdateTrustedEntitySet",
];

/// The `DetectorId` label `req`'s path carries, or `None` for a path that carries none.
///
/// The label is decoded the way the codec that deserializes the request decodes it
/// ([`::service_common::percent_decode_path_label`]), so the id read here is the one the
/// handler reads. An empty label is no id: `/detector/` addresses the collection.
fn path_detector_id(req: &RtRequest) -> Option<String> {
    let path = ::service_common::request_path(req.uri());
    let mut segments = path.trim_start_matches('/').split('/');
    if segments.next()? != DETECTOR_PATH_SEGMENT {
        return None;
    }
    let detector_id = ::service_common::percent_decode_path_label(segments.next()?);
    (!detector_id.is_empty()).then_some(detector_id)
}

/// The refusal this service answers `req` with for the detector its path names, or
/// `None` when the request names a detector this endpoint holds — and for a request
/// whose path names none at all, which this module has nothing to say about.
///
/// The one rejection every detector-scoped handler answers for an unresolved id
/// ([`crate::state::detector_id_rejection`]), built through the one constructor they
/// build it with ([`crate::scaffolded::invalid_input_rejection`]).
#[must_use]
fn rejection<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &OperationContext<'_>,
    req: &RtRequest,
) -> Option<ClassifiedError> {
    let detector_id = path_detector_id(req)?;
    let region = crate::state::request_region(ctx);
    // No store on this engine: the modelled server error is the handler's to answer, and
    // it is reached by delegating rather than refused here.
    let state = crate::state::service_state(engine)?;
    let held = state.lock().detector_in(&region, &detector_id).is_some();
    (!held).then(|| {
        crate::scaffolded::invalid_input_rejection(crate::state::detector_id_rejection(&detector_id))
    })
}

/// The wire answer to a request this module refused: the classified rejection at its own
/// status, serialized through the SAME schema and protocol a handler-returned rejection
/// of that class goes through, so the two are indistinguishable on the wire.
///
/// The hand-built fallback carries the same three things a client branches on — the
/// status, the class in the body and the envelope shape in `x-amzn-errortype` — for the
/// one case the serializer can fail: a value it cannot render.
#[must_use]
fn rejection_response(protocol: &dyn ServerHttpProtocol, rejection: &ClassifiedError) -> RtResponse {
    protocol
        .serialize_error(
            rejection,
            &CLASSIFIED_ERROR_SCHEMA,
            rejection.class(),
            rejection.status(),
        )
        .unwrap_or_else(|_| {
            crate::scaffolded::refusal_fallback_response(
                rejection.class(),
                rejection.envelope(),
                rejection.status(),
                rejection.message(),
            )
        })
}

/// `served`, reconsidered against the detector `req`'s path names: the ownership refusal
/// when `served` is the boundary's refusal of a member the body does not carry and that
/// path names a detector this endpoint does not hold, and `served` itself otherwise.
///
/// This is the ONE answer this module decides. Everything else — every success, every
/// refusal about a value the request did supply, and every answer a handler reached —
/// travels back exactly as the walk produced it.
#[must_use]
pub fn reconsidered<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &OperationContext<'_>,
    req: &RtRequest,
    protocol: &dyn ServerHttpProtocol,
    served: RtResponse,
) -> RtResponse {
    if !refuses_an_absent_member(&served) {
        return served;
    }
    match rejection(engine, ctx, req) {
        Some(rejection) => rejection_response(protocol, &rejection),
        None => served,
    }
}

/// The status every client refusal of this service carries
/// (`BadRequestException`'s `httpError` 400).
const REFUSED_STATUS: u16 = 400;

/// Is `served` the refusal the request BOUNDARY makes for a member the body does not
/// carry?
///
/// Two facts identify it, and both come from this service's own rendering of that
/// refusal: it names the modelled error SHAPE in the body's `__type`, which is what
/// `crate::service::EmulatedService::override_refusal` puts there and which no handler of
/// this service does (a handler names the error CLASS), and it carries the sentence
/// [`crate::state::missing_parameter_message`] renders for the absent member.
fn refuses_an_absent_member(served: &RtResponse) -> bool {
    if served.status().as_u16() != REFUSED_STATUS {
        return false;
    }
    let Some(body) = served.body().bytes() else {
        return false;
    };
    let Ok(body) = ::serde_json::from_slice::<::serde_json::Value>(body) else {
        return false;
    };
    let names_the_envelope = body["__type"]
        .as_str()
        .and_then(|class| class.rsplit('#').next())
        .is_some_and(|class| class == crate::scaffolded::BAD_REQUEST_EXCEPTION);
    names_the_envelope
        && body["message"]
            .as_str()
            .is_some_and(states_an_absent_member)
}

/// The stand-in for the member name in the absent-member sentence, so the FIXED text
/// either side of it is read off the renderer rather than written out a second time.
const MEMBER_STAND_IN: &str = "\u{1}";

/// Is `message` the sentence this service refuses an absent required member with, for
/// some member name?
///
/// Read from [`crate::state::missing_parameter_message`] itself — the one renderer of
/// that sentence — so the two cannot drift: the member name is its only variable part,
/// and what is matched is the fixed text before and after it.
fn states_an_absent_member(message: &str) -> bool {
    let sentence = crate::state::missing_parameter_message(MEMBER_STAND_IN);
    let Some((opens, closes)) = sentence.split_once(MEMBER_STAND_IN) else {
        return false;
    };
    message.len() > opens.len() + closes.len()
        && message.starts_with(opens)
        && message.ends_with(closes)
}

/// One modelled operation, served with the refusal of an absent body member reconsidered
/// against the detector its request line addresses.
///
/// It carries the operation's own routing key — which is what resolves the delegate —
/// and a handle on the ONE shared engine, which is what the detector is resolved through.
/// Every request is delegated to the one operation instance the generated routing table
/// built from that same engine, so there is no second instance of any operation and no
/// second store.
///
/// It stands in front of the operations this stage is the ONLY pre-handler one for; an
/// operation that is also judged by IAM is wrapped by [`super::authorization::Gated`]
/// instead, which takes that decision first and then reconsiders the same refusal
/// ([`reconsidered`]).
pub struct Scoped<Eng> {
    operation: &'static str,
    engine: Arc<Eng>,
}

impl<Eng> Scoped<Eng> {
    /// Wrap the operation `operation` names, whose detector is resolved through `engine`.
    pub fn new(operation: &'static str, engine: Arc<Eng>) -> Self {
        Self { operation, engine }
    }
}

impl<Eng: Send + Sync + 'static> ErasedOperation for Scoped<Eng> {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(async move {
            let served = match svc.definition().routing_table().get(self.operation) {
                // The modelled walk — deserialize, validate, handle, serialize — runs
                // behind the delegate exactly as it did before, so nothing of how this
                // service serves the request changes.
                Some(operation) => operation.run(svc, req, ctx).await,
                // Unreachable in practice: this wrapper is only reachable under the key
                // the generated table registered. Answer the framework's own
                // no-such-operation response rather than inventing one.
                None => return svc.definition().routing_error_response(req),
            };
            // The protocol is read, used and dropped inside this one statement:
            // `&dyn ErasedServiceDefinition` is not `Sync`, so holding it across an await
            // would make this future non-`Send`.
            reconsidered(&*self.engine, ctx, req, svc.definition().protocol(), served)
        })
    }

    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        // The wrapper is not an operation of its own: the request is signed as the MODEL
        // says for the operation it names, so authentication is decided by the modelled
        // operation this wrapper stands in front of.
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ::aws_smithy_types::body::SdkBody;

    /// This service's Smithy model, as it ships beside this crate. Read at test time
    /// rather than embedded: it is megabytes of JSON that no non-test build needs.
    const MODEL_PATH: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/smithy-model/com-amazonaws-guardduty-guarddutyapiservice.json"
    );

    /// RULE: [`DETECTOR_SCOPED_OPERATIONS`] is EXACTLY the set of operations whose `@http`
    /// URI binds a `{DetectorId}` label.
    ///
    /// The names come from the MODEL rather than from a second hand list, so an operation
    /// that gains the label — and with it a detector to resolve — fails here instead of
    /// resolving it in a different order from every other detector-scoped operation.
    #[test]
    fn the_scoped_set_is_exactly_the_operations_binding_a_detector_label() {
        let model = std::fs::read_to_string(MODEL_PATH)
            .expect("the model that generated this crate ships beside it");
        let model: ::serde_json::Value =
            ::serde_json::from_str(&model).expect("the model that generated this crate is JSON");
        let mut bound: Vec<String> = model["shapes"]
            .as_object()
            .expect("the model carries shapes")
            .iter()
            .filter(|(_, shape)| shape["type"] == "operation")
            .filter(|(_, shape)| {
                shape["traits"]["smithy.api#http"]["uri"]
                    .as_str()
                    .is_some_and(|uri| uri.contains("{DetectorId}"))
            })
            .filter_map(|(id, _)| id.rsplit('#').next().map(str::to_string))
            .collect();
        bound.sort();
        let mut scoped: Vec<String> = DETECTOR_SCOPED_OPERATIONS
            .iter()
            .map(|name| (*name).to_string())
            .collect();
        scoped.sort();
        assert_eq!(
            scoped, bound,
            "case \"the detector-scoped set\": expected exactly the operations whose URI binds \
             a detector label, got {scoped:?} against {bound:?}"
        );
    }

    /// RULE: the sentence the boundary refuses an ABSENT member with is told from every
    /// other sentence this service refuses a request with, whichever member it names.
    ///
    /// The rows differ along what the rule generalises over: the member the sentence
    /// names, and the other classes of refusal it must not be confused with — a value
    /// outside a modelled bound, an unreadable payload, the detector sentences themselves,
    /// and a sentence that merely resembles the template.
    #[test]
    fn only_the_absent_member_sentence_is_the_one_reconsidered() {
        let cases: [(String, bool); 9] = [
            (crate::state::missing_parameter_message("investigationId"), true),
            (crate::state::missing_parameter_message("detectorId"), true),
            (crate::state::missing_parameter_message("accountDetails"), true),
            (crate::state::missing_parameter_message(""), false),
            (
                crate::state::INVALID_INPUT_PARAMETERS_MESSAGE.to_string(),
                false,
            ),
            (crate::state::INVALID_INPUT_VALUE_MESSAGE.to_string(), false),
            (
                crate::state::not_owned_message(crate::state::DETECTOR_ID_MEMBER),
                false,
            ),
            (
                crate::state::invalid_parameter_message(crate::state::DETECTOR_ID_MEMBER),
                false,
            ),
            (
                "The request is rejected because the parameter".to_string(),
                false,
            ),
        ];
        for (message, expected) in cases {
            let read = states_an_absent_member(&message);
            assert_eq!(
                read, expected,
                "case {message:?}: expected states-an-absent-member {expected}, got {read}"
            );
        }
    }

    /// RULE: the label the pre-handler resolves is the one the request's path carries,
    /// decoded as the codec decodes it — and a path that names no detector carries none.
    ///
    /// The rows differ along what the rule generalises over: the depth of the path under
    /// the label, the FORM of the id, whether the label is percent-encoded, and the
    /// detector paths that carry no label at all.
    #[test]
    fn the_detector_label_is_read_from_the_request_path() {
        let request = |uri: &str| {
            let mut req = RtRequest::new(SdkBody::empty());
            req.set_uri(format!("https://guardduty.us-east-1.amazonaws.com{uri}"))
                .expect("a target the test states");
            req
        };
        let cases: [(&str, Option<&str>); 9] = [
            ("/detector", None),
            ("/detector/", None),
            ("/detector?maxResults=1", None),
            ("/tags/arn%3Aaws%3Aguardduty%3A%3A%3Adetector%2Fx", None),
            ("/malware-scan/abc", None),
            ("/detector/0123456789abcdef0123456789abcdef", Some("0123456789abcdef0123456789abcdef")),
            ("/detector/0123456789abcdef0123456789abcdef/ipset", Some("0123456789abcdef0123456789abcdef")),
            (
                "/detector/0123456789abcdef0123456789abcdef/investigation/records?x=1",
                Some("0123456789abcdef0123456789abcdef"),
            ),
            ("/detector/not%20an%20id", Some("not an id")),
        ];
        for (uri, expected) in cases {
            let read = path_detector_id(&request(uri));
            assert_eq!(
                read.as_deref(),
                expected,
                "case {uri:?}: expected the path to name {expected:?}, got {read:?}"
            );
        }
    }
}
