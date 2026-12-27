// SPDX-License-Identifier: CC0-1.0

//! AWS X-Ray's own wire facts, reached for the reason AWS Account Management's and
//! Security Agent's are: a caller names an operation of it through the AWS SDK integration
//! FAMILY, and nothing else.
//!
//! AWS publishes no OPTIMIZED integration for this service, so
//! `arn:aws:states:::xray:<action>` names no `Task` state's work — only the family's own
//! `aws-sdk:xray:<operation>` does, which is also how Amazon EventBridge Scheduler's
//! UNIVERSAL target names a call ([`super::aws_sdk_call`]). Its entry is therefore carried
//! in [`super::AWS_SDK_APIS`] rather than in [`super::APIS`], the table the optimized
//! family is looked up in, and lives here with the REST bindings of the operations those
//! callers make, so the one concern sits in one file.
//!
//! Its protocol is `restJson1`, and every operation bound below binds no member to the
//! path, the query, a header or a payload: each is a `POST` to a URI of its own, so a
//! request to it carries the operation's whole input as the document body
//! ([`XRAY_REST`]) and each answer's body IS that operation's output document.

use super::*;

/// This service's ARN namespace, its signing name and its endpoint prefix, which are the
/// same label.
pub(super) const XRAY_NAMESPACE: &str = "xray";

/// AWS X-Ray, for the calls this crate makes to it: a `Task` state whose `Resource` names
/// one of its operations through the AWS SDK integration family, and an EventBridge
/// Scheduler universal target that names one the same way.
///
/// `services/service-com-amazonaws-xray-awsxray/smithy-model/
/// com-amazonaws-xray-awsxray.json` (`smithy_query(query="service_info")`): restJson1,
/// sigv4Name `xray`, endpointPrefix `xray`, arnNamespace `xray`, sdkId `XRay`, service
/// shape `AWSXRay`.
pub(super) static XRAY_API: Api = Api {
    namespace: XRAY_NAMESPACE,
    action_prefix: None,
    signing_name: XRAY_NAMESPACE,
    endpoint_prefix: XRAY_NAMESPACE,
    wire: Wire::Rest(XRAY_REST),
    sdk_id: "XRay",
    error_prefix: "XRay",
    // The AWS SDK names the service `XRay`, which its own `XRay` client carries — that id
    // lower-cased is the family's own token for it.
    sdk_error_prefix: "XRay",
    // The client class `AWSXRayClient`, whose base exception is `AWSXRayException`; the
    // model's service shape is that same `AWSXRay`. Only the OPTIMIZED family's rendering
    // reads these two ([`sdk_exception_message`]), and no optimized `Resource` names this
    // service — they are stated because an entry states the service's own names rather
    // than only the ones one caller reaches.
    sdk_client: "AWSXRay",
    sdk_exception: "AWSXRayException",
    // No operation bound below models an access error of its own
    // (`smithy_query(query="operation",operation="GetSamplingRules,GetGroup,GetGroups,
    // CreateGroup,PutTraceSegments,BatchGetTraces,GetTraceSummaries,GetEncryptionConfig",
    // model_path="services/service-com-amazonaws-xray-awsxray/smithy-model/
    // com-amazonaws-xray-awsxray.json")` declares only this service's own invalid-request
    // and throttling faults), so a call its caller may not make is answered by AWS's
    // authorization layer in the terms this service's own front door words it in: the
    // AWS-common code, under a Forbidden.
    access_denied_status: TARGET_FORBIDDEN_STATUS,
    access_denied_code: COMMON_ACCESS_DENIED_CODE,
    lowercases_refused_action: false,
    // `GetSamplingRules`' input: `NextToken`; `CreateGroup`'s: `GroupName`,
    // `FilterExpression`, `InsightsConfiguration`, `Tags`; `GetGroup`'s: `GroupName`,
    // `GroupARN`. No member of the operations bound below carries a `jsonName`, and none
    // of them is spelled in a way case-folding its first character does not produce, so no
    // [`super::MODEL_MEMBERS`] entry is needed.
    member_case: MemberCase::Pascal,
    query_compatible: false,
    models_errors: true,
};

/// The operation that lists the account's sampling rules, as that model spells it.
pub(super) const GET_SAMPLING_RULES_OPERATION: &str = "GetSamplingRules";
/// The operation that reports one group, as that model spells it.
pub(super) const GET_GROUP_OPERATION: &str = "GetGroup";
/// The operation that lists the account's groups, as that model spells it.
pub(super) const GET_GROUPS_OPERATION: &str = "GetGroups";
/// The operation that creates a group, as that model spells it.
pub(super) const CREATE_GROUP_OPERATION: &str = "CreateGroup";
/// The operation that submits trace segment documents, as that model spells it.
pub(super) const PUT_TRACE_SEGMENTS_OPERATION: &str = "PutTraceSegments";
/// The operation that reads a batch of traces, as that model spells it.
pub(super) const BATCH_GET_TRACES_OPERATION: &str = "BatchGetTraces";
/// The operation that summarises the traces of a time range, as that model spells it.
pub(super) const GET_TRACE_SUMMARIES_OPERATION: &str = "GetTraceSummaries";
/// The operation that reports the account's encryption configuration, as that model
/// spells it.
pub(super) const GET_ENCRYPTION_CONFIG_OPERATION: &str = "GetEncryptionConfig";

/// The REST bindings of the AWS X-Ray operations a call is made for.
///
/// Read from that service's own model with
/// `smithy_query(query="operation",operation="GetSamplingRules,GetGroup,GetGroups,
/// CreateGroup,PutTraceSegments,BatchGetTraces,GetTraceSummaries,GetEncryptionConfig",
/// model_path="services/service-com-amazonaws-xray-awsxray/smithy-model/
/// com-amazonaws-xray-awsxray.json")`: each is a `POST` to the URI stated below with no
/// `httpLabel`, `httpQuery`, `httpHeader` or `httpPayload` member at all, so its request
/// carries the operation's whole input as the body and its answer's body IS its output
/// document; none of them binds an output member to the status or to a header, and each
/// answers the default `200`. An operation of this service with no entry is one no call is
/// made for ([`super::read`]).
pub(super) const XRAY_REST: &[Rest] = &[
    Rest {
        operation: GET_SAMPLING_RULES_OPERATION,
        method: "POST",
        uri: "/GetSamplingRules",
        request_body: Body::Document,
        headers: &[],
        query: &[],
        response_body: Body::Document,
        response_status: "",
        response_headers: &[],
    },
    Rest {
        operation: GET_GROUP_OPERATION,
        method: "POST",
        uri: "/GetGroup",
        request_body: Body::Document,
        headers: &[],
        query: &[],
        response_body: Body::Document,
        response_status: "",
        response_headers: &[],
    },
    // The listing of the account's groups, whose URI names the RESOURCE rather than the
    // action, as three of the bindings below do.
    Rest {
        operation: GET_GROUPS_OPERATION,
        method: "POST",
        uri: "/Groups",
        request_body: Body::Document,
        headers: &[],
        query: &[],
        response_body: Body::Document,
        response_status: "",
        response_headers: &[],
    },
    Rest {
        operation: CREATE_GROUP_OPERATION,
        method: "POST",
        uri: "/CreateGroup",
        request_body: Body::Document,
        headers: &[],
        query: &[],
        response_body: Body::Document,
        response_status: "",
        response_headers: &[],
    },
    Rest {
        operation: PUT_TRACE_SEGMENTS_OPERATION,
        method: "POST",
        uri: "/TraceSegments",
        request_body: Body::Document,
        headers: &[],
        query: &[],
        response_body: Body::Document,
        response_status: "",
        response_headers: &[],
    },
    Rest {
        operation: BATCH_GET_TRACES_OPERATION,
        method: "POST",
        uri: "/Traces",
        request_body: Body::Document,
        headers: &[],
        query: &[],
        response_body: Body::Document,
        response_status: "",
        response_headers: &[],
    },
    Rest {
        operation: GET_TRACE_SUMMARIES_OPERATION,
        method: "POST",
        uri: "/TraceSummaries",
        request_body: Body::Document,
        headers: &[],
        query: &[],
        response_body: Body::Document,
        response_status: "",
        response_headers: &[],
    },
    Rest {
        operation: GET_ENCRYPTION_CONFIG_OPERATION,
        method: "POST",
        uri: "/EncryptionConfig",
        request_body: Body::Document,
        headers: &[],
        query: &[],
        response_body: Body::Document,
        response_status: "",
        response_headers: &[],
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    /// The AWS SDK family's `Resource` names this service by its SDK id lower-cased, and
    /// an operation whose bindings are stated is one a call is made for.
    #[test]
    fn the_family_names_this_service_by_its_sdk_id() {
        assert_eq!(
            XRAY_API.sdk_token(),
            XRAY_NAMESPACE,
            "the family's token for this service is its SDK id lower-cased, got {:?}",
            XRAY_API.sdk_token()
        );
        // (case, the operation, whether a request to it is bound)
        let rows: [(&str, &str, bool); 5] = [
            (
                "the sampling-rule listing the recorded workflow reads",
                GET_SAMPLING_RULES_OPERATION,
                true,
            ),
            ("a read of one group beside it", GET_GROUP_OPERATION, true),
            ("the create of a group", CREATE_GROUP_OPERATION, true),
            (
                "the submission of segment documents",
                PUT_TRACE_SEGMENTS_OPERATION,
                true,
            ),
            (
                "an operation of the service with no binding",
                "GetInsightSummaries",
                false,
            ),
        ];
        for (case, operation, expected) in rows {
            let bound = XRAY_REST.iter().any(|rest| rest.operation == operation);
            assert_eq!(
                bound, expected,
                "case {case:?}: expected bound={expected}, got {bound}"
            );
        }
    }

    /// Each binding is the method and URI that operation's own model declares for it, so
    /// the call made for a `Task` state reaches the operation the `Resource` named.
    #[test]
    fn each_bound_operation_carries_its_own_method_and_uri() {
        // (case, the operation, its method, its URI)
        let rows: [(&str, &str, &str, &str); 4] = [
            (
                "a listing whose URI names the action",
                GET_SAMPLING_RULES_OPERATION,
                "POST",
                "/GetSamplingRules",
            ),
            (
                "a listing whose URI names the resource",
                GET_GROUPS_OPERATION,
                "POST",
                "/Groups",
            ),
            (
                "the batch read of traces",
                BATCH_GET_TRACES_OPERATION,
                "POST",
                "/Traces",
            ),
            (
                "the read of the encryption configuration",
                GET_ENCRYPTION_CONFIG_OPERATION,
                "POST",
                "/EncryptionConfig",
            ),
        ];
        for (case, operation, method, uri) in rows {
            let bound = XRAY_REST
                .iter()
                .find(|rest| rest.operation == operation)
                .unwrap_or_else(|| panic!("case {case:?}: {operation} is bound"));
            assert_eq!(
                (bound.method, bound.uri),
                (method, uri),
                "case {case:?}: expected {method} {uri}, got {} {}",
                bound.method,
                bound.uri
            );
        }
    }
}
