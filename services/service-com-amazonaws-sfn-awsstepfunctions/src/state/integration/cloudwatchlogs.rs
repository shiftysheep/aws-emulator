// SPDX-License-Identifier: CC0-1.0

//! Amazon CloudWatch Logs' own wire facts, reached for the reason Amazon CloudWatch's and
//! AWS Secrets Manager's are: a caller names an operation of it through the AWS SDK
//! integration FAMILY, and nothing else.
//!
//! AWS publishes no OPTIMIZED integration for this service, so
//! `arn:aws:states:::logs:<action>` names no `Task` state's work — only the family's own
//! `aws-sdk:cloudwatchlogs:<operation>` does, which is also how Amazon EventBridge
//! Scheduler's UNIVERSAL target names a call ([`super::aws_sdk_call`]). Its entry is
//! therefore kept out of [`super::APIS`], the table the optimized family is looked up in,
//! and lives here, so the one concern sits in one file.
//!
//! Its protocol is `awsJson1_1`: the operation is named in a header and the request BODY is
//! the operation's own input document ([`super::Wire::Json`]), which is exactly what a
//! payload template builds and what a universal target's `Input` is, so every operation it
//! models is reachable without a per-operation binding.

use super::*;

/// This service's ARN namespace, which is also its signing name and its endpoint prefix —
/// none of them the name an AWS SDK gives the service ([`CLOUDWATCHLOGS_API`]).
pub(super) const LOGS_NAMESPACE: &str = "logs";

/// Amazon CloudWatch Logs, for the calls this crate makes to it: a `Task` state whose
/// `Resource` names one of its operations through the AWS SDK integration family, and an
/// EventBridge Scheduler universal target that names one the same way.
///
/// `services/service-com-amazonaws-cloudwatchlogs-logs-20140328/smithy-model/
/// com-amazonaws-cloudwatchlogs-logs-20140328.json`
/// (`smithy_query(query="service_info")`): awsJson1_1, sigv4Name `logs`, endpointPrefix
/// `logs`, arnNamespace `logs`, sdkId `CloudWatch Logs`, version `2014-03-28`, service shape
/// `Logs_20140328` — which is the prefix an `X-Amz-Target` of it carries.
pub(super) static CLOUDWATCHLOGS_API: Api = Api {
    namespace: LOGS_NAMESPACE,
    // This service publishes its IAM actions under its own ARN namespace ("Actions defined
    // by Amazon CloudWatch Logs", IAM Service Authorization Reference), which is the
    // spelling this emulator's own CloudWatch Logs service words its refusals with
    // (`service_com_amazonaws_cloudwatchlogs_logs_20140328::state::identity_authorization`).
    action_prefix: None,
    signing_name: LOGS_NAMESPACE,
    endpoint_prefix: LOGS_NAMESPACE,
    wire: Wire::Json {
        target_prefix: "Logs_20140328",
        version: "1.1",
    },
    sdk_id: "CloudWatch Logs",
    // No optimized `Resource` names this service, so only the AWS SDK family's name for it
    // is ever read; it is stated because an entry states the service's own names rather
    // than only the ones one caller reaches.
    error_prefix: "CloudWatchLogs",
    // The AWS SDK names the service `CloudWatchLogs`, which its own `CloudWatchLogs` client
    // carries — the family's own token for it is that name lower-cased.
    sdk_error_prefix: "CloudWatchLogs",
    // The client class `AWSLogsClient`, whose base exception is `AWSLogsException`; the
    // model's service shape carries the API's date (`Logs_20140328`), which the SDK's own
    // names do not.
    sdk_client: "AWSLogs",
    sdk_exception: "AWSLogsException",
    // The write a `Task` state makes to a stream models no access error of its own
    // (`smithy_query(query="operation",operation="PutLogEvents")` lists
    // `DataAlreadyAcceptedException`, `InvalidParameterException`,
    // `InvalidSequenceTokenException`, `ResourceNotFoundException`,
    // `ServiceUnavailableException` and `UnrecognizedClientException` and nothing else), so a
    // call its caller may not make is answered by the authorization layer ahead of the
    // service, with the AWS-common code under the client-error status every error of this
    // `awsJson1_1` model carries (`httpError` 400 on each client error) — which is what this
    // emulator's own CloudWatch Logs answers an unauthorized call with
    // (`service_com_amazonaws_cloudwatchlogs_logs_20140328::scaffolded::ACCESS_DENIED_CODE`
    // under its `ACCESS_DENIED_STATUS`).
    access_denied_status: TARGET_CLIENT_ERROR_STATUS,
    access_denied_code: COMMON_ACCESS_DENIED_CODE,
    lowercases_refused_action: false,
    // `PutLogEvents`' input: `logGroupName`, `logStreamName`, `logEvents`, `sequenceToken`,
    // `entity`; `GetLogEvents`': `logGroupName`, `logGroupIdentifier`, `logStreamName`,
    // `startTime`, `endTime`, `nextToken`, `limit`, `startFromHead`, `unmask`. No member of
    // this model carries a `jsonName`, and none is spelled in a way case-folding its first
    // character does not produce, so no [`super::MODEL_MEMBERS`] entry is needed.
    member_case: MemberCase::LowerCamel,
    query_compatible: false,
    models_errors: true,
};

#[cfg(test)]
mod tests {
    use super::*;

    /// The AWS SDK family's `Resource` names this service by its SDK id lower-cased with the
    /// space dropped, which is NOT the ARN namespace, signing name or endpoint prefix it
    /// answers on; and an operation of an AWS JSON service is reached by that token whatever
    /// the action is.
    #[test]
    fn the_family_names_this_service_by_its_sdk_id() {
        assert_eq!(
            CLOUDWATCHLOGS_API.sdk_token(),
            "cloudwatchlogs",
            "the family's token for this service is its SDK id lower-cased, got {:?}",
            CLOUDWATCHLOGS_API.sdk_token()
        );
        assert_ne!(
            CLOUDWATCHLOGS_API.sdk_token(),
            LOGS_NAMESPACE,
            "this service's SDK id is not the namespace it answers on"
        );
    }

    /// RULE: a refusal this service answers reaches a failed `Task` as the class its own
    /// client resolves the answer's code to, named by the AWS SDK's own name for the service.
    ///
    /// The rows span that class: an error shape of this model, one more, and a code no shape
    /// of it names — which every client resolves to its base exception.
    #[test]
    fn a_refusal_of_this_service_is_named_the_way_its_own_client_names_one() {
        // (case, the code the answer named, the error name a failed task reports)
        let rows: [(&str, &str, &str); 3] = [
            (
                "the refusal a write to a stream that does not exist is answered with",
                "ResourceNotFoundException",
                "CloudWatchLogs.ResourceNotFoundException",
            ),
            (
                "a batch this service would not take",
                "InvalidParameterException",
                "CloudWatchLogs.InvalidParameterException",
            ),
            (
                "one of the errors every service answers, which no shape of any model names",
                "Throttling",
                "CloudWatchLogs.CloudWatchLogsException",
            ),
        ];
        for (case, code, expected) in rows {
            let named = CLOUDWATCHLOGS_API.task_error(Family::AwsSdk, code);
            assert_eq!(
                named, expected,
                "case {case:?}: expected {expected:?}, got {named:?}"
            );
        }
    }
}
