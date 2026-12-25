// SPDX-License-Identifier: CC0-1.0

//! WHICH CLASS a failed delivery is dead-lettered under, and the two attributes a
//! dead letter reports it in.
//!
//! The rule this module holds: the `ERROR_CODE` on a dead letter — and the
//! condition on the matching invocation log — is EventBridge's OWN classification
//! of why the delivery failed, never the target service's error code: that answer
//! is what the `ERROR_MESSAGE` beside it carries, in full. A delivery the target's
//! service ANSWERED is placed by that ANSWER — its error code, refined by the
//! status beside it ([`answered_refusal`], [`answered_condition`]) — so a target
//! that was not there to take the event is the RESOURCE class and one that refused
//! the identity the call was made as is the PERMISSION class.
//!
//! One withheld delivery is the PERMISSION class whatever the target's service
//! answers such a call ([`scoped_grant_refusal`]): the one whose target's own
//! document GRANTS this service the call and withheld only this delivery through a
//! `Condition` on that grant. That document names the principal, the call and the
//! resource, so the target is established and what the delivery lacks is a
//! permission for the rule making it — where a document that admits the call
//! nowhere establishes neither, and leaves the answer the only thing to classify.
//!
//! Either way the `ERROR_MESSAGE` beside the class carries the refusal in full, so
//! the two attributes are built in one place and a consumer of a dead-letter queue
//! keys its alarms off the same few classes whichever service the target lives in.
//!
//! Neither attribute is a function of the DELIVERY: both come from the documents in
//! force over the TARGET and the one answer its service gave, so a target that is
//! allowed no retry at all, one allowed the published maxima and one failing beside
//! a sibling target the same rule delivered to are all classified the same way
//! (`tests/all/withheld_delivery_class_ignores_the_retry_configuration.rs`).

use super::*;

/// The CONDITION EventBridge reports for a delivery the target's service refused
/// with the error code `code`.
///
/// The rule the service follows: the condition on the invocation log and on the
/// dead letter's `ERROR_CODE` is EventBridge's OWN classification of why the
/// delivery failed, never the target service's error code — that answer is what
/// the `ERROR_MESSAGE` beside it carries, in full. A target that was not there to
/// take the event is [`crate::state::NO_RESOURCE`], one that refused the
/// identity the call was made as is [`crate::state::NO_PERMISSIONS`], and a
/// failure of any other kind is [`crate::state::UNKNOWN_CONDITION`] — the
/// condition for a refusal the code alone does not place, which an ANSWER's own
/// status narrows further ([`answered_condition`]).
///
/// So a consumer of a dead-letter queue keys its alarms off the same few
/// conditions whichever service the target lives in, which is exactly what it
/// cannot do if the code varies with the target's vendor.
pub(super) fn delivery_condition(code: &str) -> &'static str {
    if TARGET_RESOURCE_ABSENT_CODES.contains(&code) {
        return crate::state::NO_RESOURCE;
    }
    if TARGET_ACCESS_DENIED_CODES.contains(&code) {
        return crate::state::NO_PERMISSIONS;
    }
    crate::state::UNKNOWN_CONDITION
}

/// What a dead letter reports for a delivery the target's own service ANSWERED, as
/// the two message attributes that carry it: the sentence that service worded for
/// the refusal, inside the metadata block its answer carries, and the CLASS this
/// service puts that answer in.
///
/// Both halves are built from the ONE answer, and its error `code` is read exactly
/// once: the message states it through the tree's single rendering of a caught
/// service exception
/// (`::service_common::relayed_refusal::caught_exception_message`) and the class
/// comes from that same value through the one classifier ([`delivery_condition`]).
/// So a dead letter's `ERROR_CODE` and `ERROR_MESSAGE` cannot name two different
/// failures — no site may word one of them while naming the class of the other —
/// whichever service answered and whatever it answered. The one refused delivery
/// whose class is NOT read off the answer is the one its target's own document
/// scoped to other deliveries ([`scoped_grant_refusal`]), where the document itself
/// established the target.
///
/// The request id is MINTED here and nowhere else: it identifies the ONE refused
/// call, so it is drawn fresh rather than derived from the event or the target,
/// which is what makes two refused deliveries distinguishable in a dead-letter
/// queue. It comes from the tree's one mint of an AWS request id
/// (`::service_common::query_error_envelope::new_request_id`).
pub(super) fn answered_refusal(reason: &str, service: &str, status: u16, code: &str) -> (String, String) {
    let request_id = ::service_common::query_error_envelope::new_request_id();
    answered_refusal_of(reason, service, status, code, &request_id)
}

/// What a dead letter reports for a delivery the target's own document GRANTS this
/// service and withheld through a `Condition` on that grant
/// ([`crate::state::target_grant_withheld_by_condition`]), as the two message
/// attributes that carry it.
///
/// The class is the PERMISSION one ([`crate::state::NO_PERMISSIONS`]) rather than
/// the one the answer's own code belongs to, because that document established what
/// the answer does not: it names this service's principal, the call and the
/// resource, and scopes the grant more narrowly than this delivery — a grant
/// conditioned on `aws:SourceArn` authorizes the deliveries of the rule it names and
/// no other ([`crate::state::SOURCE_ARN_CONDITION_KEY`]). So the target is there, it
/// is addressed as the document names it, and what the delivery lacks is a
/// permission for the rule making it — which is what the class has to tell an
/// operator, and what the RESOURCE class ([`crate::state::NO_RESOURCE`]) would send
/// them to re-create or re-address instead.
///
/// The sentence beside it is still the ANSWER the target's own service words for
/// such a call, built through the one rendering every reported answer is built
/// through ([`answered_message`]) — Amazon SQS, for one, answers a send its queue's
/// document does not permit without disclosing the queue
/// ([`crate::state::SQS_QUEUE_UNDISCLOSED_MESSAGE`]), and that is what the delivery
/// saw. Nothing of the request, of the rule or of the grant is written into it.
pub(super) fn scoped_grant_refusal(reason: &str, service: &str, status: u16, code: &str) -> (String, String) {
    let request_id = ::service_common::query_error_envelope::new_request_id();
    (
        crate::state::NO_PERMISSIONS.to_string(),
        answered_message(reason, service, status, code, &request_id),
    )
}

/// [`answered_refusal`] for a caller that HOLDS the answer's own request id — one it read off
/// the answer the called service gave ([`::service_common::relayed_refusal::answered_request_id`])
/// — rather than minting one for it: the id in the dead letter's message is then the id of the
/// call that was actually refused.
pub(super) fn answered_refusal_of(
    reason: &str,
    service: &str,
    status: u16,
    code: &str,
    request_id: &str,
) -> (String, String) {
    (
        answered_condition(code, status).to_string(),
        answered_message(reason, service, status, code, request_id),
    )
}

/// The SENTENCE a dead letter reports an answer in: what the answering service
/// worded for the refusal, inside the metadata block an AWS error carries — that
/// service's name, the status, the error code and the id of the refused call.
///
/// The one rendering of a caught service exception every reported answer is built
/// through (`::service_common::relayed_refusal::caught_exception_message`), so a
/// refusal this service read off an answer and one it decided itself state the
/// answer the same way.
fn answered_message(
    reason: &str,
    service: &str,
    status: u16,
    code: &str,
    request_id: &str,
) -> String {
    ::service_common::relayed_refusal::caught_exception_message(
        "",
        "",
        reason,
        ::service_common::relayed_refusal::CaughtCall {
            service,
            status,
            code,
            request_id,
        },
    )
}

/// The CONDITION EventBridge reports for a delivery the target's service ANSWERED:
/// [`delivery_condition`] refined by the one fact an answer carries that a bare
/// error code does not — the STATUS it was answered with.
///
/// An answer the classification places by its code keeps that class. One it does
/// not place is read off the status: a CLIENT status is the target refusing the
/// CALL, which another attempt would not change, so it is the class EventBridge
/// does not retry ([`crate::state::INVALID_PARAMETER`] — "the call was made and
/// the target rejected what it was handed"), while every other unsuccessful answer
/// is a failure of the ATTEMPT and stays [`crate::state::UNKNOWN_CONDITION`]. It is
/// the same reading the answer of an api destination's endpoint gets, where "a 4xx
/// response is not retried" and is dead-lettered under the first of those
/// conditions while every other non-2xx answer is retried and dead-lettered under
/// the second ([`api_destination::endpoint_refused`]).
pub(super) fn answered_condition(code: &str, status: u16) -> &'static str {
    let placed = delivery_condition(code);
    if placed == crate::state::UNKNOWN_CONDITION && api_destination::endpoint_refused(status) {
        return crate::state::INVALID_PARAMETER;
    }
    placed
}

/// Every error code a target's service answers for a RESOURCE THAT IS NOT THERE,
/// as each of those services publishes one: the `awsQueryError` code or the error
/// shape's own name, for the services a target of this service can live in.
///
/// Source: each target service's own model —
/// `smithy_query(query="operation", operation="SendMessage"|"Invoke"|"Publish"|
/// "StartExecution"|"PutRecord"|"StartPipelineExecution"|"PutLogEvents")` names
/// the shapes, and `query="shape"` carries the `awsQueryError` code of each.
pub(super) const TARGET_RESOURCE_ABSENT_CODES: [&str; 9] = [
    // Amazon SQS: `QueueDoesNotExist`, whose query code is the prefixed one.
    "AWS.SimpleQueueService.NonExistentQueue",
    "QueueDoesNotExist",
    // AWS Lambda, Amazon Kinesis, CloudWatch Logs and Amazon SNS all name the
    // absent resource with one of these two.
    "ResourceNotFoundException",
    "NotFound",
    // AWS Step Functions.
    "StateMachineDoesNotExist",
    // AWS Glue.
    "EntityNotFoundException",
    // AWS CodePipeline.
    "PipelineNotFoundException",
    // Amazon SNS's `NotFoundException` under its shape name.
    "NotFoundException",
    // Amazon ECS, whose `RunTask` answers this for a cluster the account holds
    // none of (`smithy_query(query="operation", operation="RunTask")` of that
    // service names `ClusterNotFoundException`).
    "ClusterNotFoundException",
];

/// Every error code a target's service answers when it refuses the IDENTITY the
/// invocation was made as, from the same models: an authorization failure, or one
/// the key the target is encrypted under decided — which a service relays under a
/// code of its own (`KMS.AccessDeniedException` is Amazon SQS's for the second,
/// `KMSAccessDenied` Amazon SNS's).
pub(super) const TARGET_ACCESS_DENIED_CODES: [&str; 9] = [
    "AccessDenied",
    "AccessDeniedException",
    "AuthorizationError",
    "AuthorizationErrorException",
    "NotAuthorized",
    "KmsAccessDenied",
    "KMSAccessDenied",
    "KMSAccessDeniedException",
    "KMS.AccessDeniedException",
];
