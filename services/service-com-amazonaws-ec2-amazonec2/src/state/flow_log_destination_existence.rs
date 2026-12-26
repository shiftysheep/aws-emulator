// SPDX-License-Identifier: CC0-1.0

//! Whether the destination a flow log would publish to EXISTS and can RECEIVE the records,
//! asked of the service that OWNS that destination.
//!
//! `CreateFlowLogs` points the log delivery service at a resource of ANOTHER service —
//! "specify the ARN of an S3 bucket", "specify the ARN of a Kinesis Data Firehose delivery
//! stream" (`CreateFlowLogsRequest$LogDestination`) — and no record can ever be delivered to
//! a resource that is not there. So a create resolves the destination where its owner holds
//! it BEFORE any flow log is stored, and reports the monitored resources it could not turn
//! logging on for in `Unsuccessful` ("Information about the flow logs that could not be
//! created successfully", `CreateFlowLogsResult$Unsuccessful`) instead of leaving behind a
//! flow log that asserts a delivery nothing performs.
//!
//! The ONE destination type this question is not asked of is CloudWatch Logs: that
//! destination is "a new or existing CloudWatch Logs log group"
//! (`CreateFlowLogsRequest$LogGroupName`), so a group that is not there yet is one the
//! delivery brings into existence rather than a destination the create has to find.
//!
//! A destination its owner DOES hold can still be configured so that the delivery's own write
//! into it cannot succeed, which turns logging on for nothing just as surely
//! ([`undeliverable_flow_log_destination`]), so that is asked of it too and reported the same
//! partial-success way.
//!
//! Each owning service is reached the way the framework documents a handler reaching another
//! emulated service ([`smithy_server_runtime::OperationContext::callback`]), through the
//! tree's ONE reading of each question — `service_common::s3_client::bucket_is_absent` and
//! `service_common::firehose_client::delivery_stream_is_absent` — so nothing here opens a
//! socket, leaves the process or names another service crate, and no two services asked
//! whether a destination exists can answer differently. Only that service's ANSWER
//! establishes anything: a read reporting no such resource is what refuses the create, while
//! every other outcome — an emulator assembled without that service to ask, or any other
//! failure to ask it — establishes nothing and so refuses nothing.
//!
//! The one caller-supplied value that reaches a client's authority is the Region, which
//! [`super::request_region`] has already narrowed to the Region grammar this service admits,
//! so no request can re-point one of these clients at a host of its own choosing.
//!
//! Split out of the [`crate::state`] module root so each file holds one concern, and
//! re-exported from it, so a handler reaches these as `crate::state::<item>` like every
//! other primitive there.

use super::*;
use crate::ops::types::{UnsuccessfulItem, UnsuccessfulItemError};

/// The `error.code` a per-resource flow-log failure carries.
///
/// `CreateFlowLogs` is a partial-success API: a monitored resource it could not turn logging
/// on for is reported as an `UnsuccessfulItem` rather than as a failure of the whole call, and
/// the code that item carries is the HTTP status the same fault would have been refused with
/// ("Information about the error that occurred", `UnsuccessfulItemError$Code`), which is what
/// a recorded answer of this class shows.
pub const FLOW_LOG_UNSUCCESSFUL_ERROR_CODE: &str = "400";

/// The NAME of the destination `log_destination` names, when the service that OWNS that
/// destination reports holding no such thing — and `None` when the create may proceed.
///
/// The name rather than a yes/no, because the name is what the owning service holds the
/// destination under and so what the failure below reports: an ARN also carries a partition, a
/// Region and an account, none of which is what is missing.
///
/// `None` — so the create proceeds — for the destination type whose group the delivery
/// creates, for a value that names no destination of its type at all (the create has already
/// refused that outright, [`flow_log_destination_names_its_type`]), and for every answer that
/// is not the owning service reporting the resource absent.
///
/// Call it with NO guard of this service's store held: it awaits.
pub async fn absent_flow_log_destination(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    log_destination_type: &str,
    log_destination: &str,
) -> Option<String> {
    match log_destination_type {
        LOG_DESTINATION_TYPE_S3 => {
            let bucket = flow_log_s3_destination(log_destination)?.bucket;
            ::service_common::s3_client::bucket_is_absent(ctx, region, &bucket)
                .await
                .then_some(bucket)
        }
        LOG_DESTINATION_TYPE_KINESIS_DATA_FIREHOSE => {
            let stream = firehose_delivery_stream_in_arn(log_destination)?;
            ::service_common::firehose_client::delivery_stream_is_absent(ctx, region, stream)
                .await
                .then(|| stream.to_string())
        }
        // "The name of a NEW or existing CloudWatch Logs log group where Amazon EC2 publishes
        // your flow logs" (`CreateFlowLogsRequest$LogGroupName`): a group that is not there is
        // created by the delivery, so there is nothing for the create to resolve.
        _ => None,
    }
}

/// The failure a monitored resource is reported with when the destination the create named is
/// not there: the code every per-resource flow-log failure carries
/// ([`FLOW_LOG_UNSUCCESSFUL_ERROR_CODE`]), the sentence a recorded answer of this class pins —
/// the member's own name, the destination that is missing, and the fixed ` does not exist` —
/// and the monitored resource the item is about.
///
/// The member is what the sentence names because the destination is what the caller has to
/// fix, and `destination_name` is the destination as its OWN service names it
/// ([`absent_flow_log_destination`]). The echo is bounded the way every refusal of this crate
/// bounds a value the caller chose the length of ([`echoed_resource_id`]).
pub fn flow_log_destination_absent_item(
    resource_id: &str,
    destination_name: &str,
) -> UnsuccessfulItem {
    UnsuccessfulItem {
        error: Some(UnsuccessfulItemError {
            code: Some(FLOW_LOG_UNSUCCESSFUL_ERROR_CODE.to_string()),
            message: Some(format!(
                "LogDestination: {destination} does not exist",
                destination = echoed_resource_id(destination_name),
            )),
        }),
        resource_id: Some(resource_id.to_string()),
    }
}

/// The `ServerSideEncryption` values that name encryption under an AWS KMS KEY — the two
/// Amazon S3 publishes beside `AES256`, which is SSE-S3
/// (`smithy_query(query="shape",shape="ServerSideEncryption")` of the object store's model).
/// A bucket whose default encryption applies one of them encrypts every object written into
/// it, the log delivery service's own writes included, with the key that rule names.
const KMS_SSE_ALGORITHMS: [&str; 2] = ["aws:kms", "aws:kms:dsse"];

/// The resource type an AWS KMS KEY ARN names: `arn:<partition>:kms:<region>:<account>:key/<key
/// id>`, the one form that addresses a key rather than an alias pointing at one.
const KMS_KEY_ARN_VENDOR: &str = "kms";
const KMS_KEY_ARN_RESOURCE_PREFIX: &str = "key/";

/// The DESTINATION BUCKET a flow log's records could not be delivered into, and `None` for a
/// destination the delivery can write to.
///
/// Asked of a destination its owner DOES hold ([`absent_flow_log_destination`]): a bucket that
/// is there can still be configured so that the log delivery service's write into it cannot
/// succeed, and a flow log is turned on only towards a destination that can receive its
/// records. The one such configuration is the bucket's DEFAULT ENCRYPTION: every object
/// written into the bucket is encrypted with the key that configuration names, and the
/// delivery resolves that key by its Amazon Resource Name — so a default SSE-KMS rule that
/// names its key any other way (a bare key id, an alias) names nothing the delivery can
/// resolve, and nothing it writes could be encrypted. A bucket encrypted with Amazon S3
/// managed keys, and one whose KMS rule names no key at all, name no key for the delivery to
/// resolve and are left alone.
///
/// The name of the bucket rather than a yes/no, for the reason
/// [`absent_flow_log_destination`] answers one: the bucket is what the failure below reports
/// and what the caller has to fix.
///
/// `None` for every destination type but Amazon S3 — the configuration asked about is a
/// bucket's — and for every answer that is NOT Amazon S3 reporting such a configuration: a
/// bucket this emulator could not ask about establishes nothing, which is the rule every
/// cross-service pre-condition in this tree follows.
///
/// Call it with NO guard of this service's store held: it awaits.
pub async fn undeliverable_flow_log_destination(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    log_destination_type: &str,
    log_destination: &str,
) -> Option<String> {
    if log_destination_type != LOG_DESTINATION_TYPE_S3 {
        return None;
    }
    let bucket = flow_log_s3_destination(log_destination)?.bucket;
    // Where the configuration lives — Amazon S3's own `GetBucketEncryption`, over the tree's
    // one construction of the in-process client.
    let answered = ::service_common::s3_client::s3_client(ctx.callback(), region)
        .get_bucket_encryption()
        .bucket(&bucket)
        .send()
        .await
        .ok()?;
    let rules = answered
        .server_side_encryption_configuration()
        .map(::aws_sdk_s3::types::ServerSideEncryptionConfiguration::rules)
        .unwrap_or_default();
    rules
        .iter()
        .filter_map(::aws_sdk_s3::types::ServerSideEncryptionRule::apply_server_side_encryption_by_default)
        .filter(|by_default| KMS_SSE_ALGORITHMS.contains(&by_default.sse_algorithm().as_str()))
        .filter_map(::aws_sdk_s3::types::ServerSideEncryptionByDefault::kms_master_key_id)
        .any(|identifier| !names_a_kms_key_arn(identifier))
        .then_some(bucket)
}

/// Whether `identifier` is the Amazon Resource Name of an AWS KMS KEY:
/// `arn:<partition>:kms:<region>:<account>:key/<key id>`, with a key id of a form AWS KMS
/// issues (`service_common::kms_key::names_a_key_id`, this tree's one reading of that form).
///
/// Every other spelling of a key identifier AWS KMS accepts — the bare key id, `alias/<name>`,
/// an alias ARN — is not that ARN, and so is not a key the log delivery can resolve.
fn names_a_kms_key_arn(identifier: &str) -> bool {
    ::service_common::arn::parse(identifier).is_some_and(|arn| {
        arn.vendor == KMS_KEY_ARN_VENDOR
            && arn
                .resource
                .strip_prefix(KMS_KEY_ARN_RESOURCE_PREFIX)
                .is_some_and(::service_common::kms_key::names_a_key_id)
    })
}

/// Why logging cannot be turned on towards the destination a create named, as the per-resource
/// failure that destination is reported with.
///
/// The two things that can be wrong with a destination, which are one question to the caller —
/// the records would go nowhere — and two different fixes: a destination its owner does not
/// hold has to be created, while one it holds but the delivery cannot write into has to be
/// reconfigured.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FlowLogDestinationFault {
    /// The service that OWNS the destination reports holding no such thing — carrying the name
    /// it would be held under ([`absent_flow_log_destination`]).
    Absent(String),
    /// It holds the destination, but the delivery's write into it could not succeed — carrying
    /// the destination bucket ([`undeliverable_flow_log_destination`]).
    Undeliverable(String),
}

impl FlowLogDestinationFault {
    /// The `Unsuccessful` item the monitored resource `resource_id` is reported with: one item
    /// per monitored resource, each worded for the fault in force.
    #[must_use]
    pub fn unsuccessful_item(&self, resource_id: &str) -> UnsuccessfulItem {
        match self {
            Self::Absent(destination_name) => {
                flow_log_destination_absent_item(resource_id, destination_name)
            }
            Self::Undeliverable(bucket) => {
                flow_log_destination_undeliverable_item(resource_id, bucket)
            }
        }
    }
}

/// Why `log_destination` could not receive this flow log's records, and `None` for a
/// destination a create may be served towards.
///
/// The ONE question a create asks about its destination, so the handler cannot ask half of it:
/// whether the service that owns the destination holds it at all, and then — only for one it
/// does hold — whether the delivery's write into it could succeed. In that order, because a
/// destination that is not there has no configuration to read.
///
/// Call it with NO guard of this service's store held: it awaits.
pub async fn flow_log_destination_fault(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    log_destination_type: &str,
    log_destination: &str,
) -> Option<FlowLogDestinationFault> {
    if let Some(absent) =
        absent_flow_log_destination(ctx, region, log_destination_type, log_destination).await
    {
        return Some(FlowLogDestinationFault::Absent(absent));
    }
    undeliverable_flow_log_destination(ctx, region, log_destination_type, log_destination)
        .await
        .map(FlowLogDestinationFault::Undeliverable)
}

/// The failure a monitored resource is reported with when the destination the create named is
/// there but cannot receive the records ([`undeliverable_flow_log_destination`]): the code
/// every per-resource flow-log failure carries ([`FLOW_LOG_UNSUCCESSFUL_ERROR_CODE`]), and the
/// sentence an answer of this class pins — the member's own name, the destination bucket, and
/// the fixed ` is undeliverable`.
///
/// The member is what the sentence names because the destination is what the caller has to
/// fix, exactly as in [`flow_log_destination_absent_item`], and the echo is bounded the same
/// way ([`echoed_resource_id`]).
pub fn flow_log_destination_undeliverable_item(
    resource_id: &str,
    destination_name: &str,
) -> UnsuccessfulItem {
    UnsuccessfulItem {
        error: Some(UnsuccessfulItemError {
            code: Some(FLOW_LOG_UNSUCCESSFUL_ERROR_CODE.to_string()),
            message: Some(format!(
                "LogDestination: {destination} is undeliverable",
                destination = echoed_resource_id(destination_name),
            )),
        }),
        resource_id: Some(resource_id.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A key identifier is the ARN of a key only in the one form that addresses a key:
    /// `arn:<partition>:kms:<region>:<account>:key/<key id>`. The rows span the other
    /// spellings AWS KMS accepts for the same key and the ARN forms that address no key.
    #[test]
    fn only_a_key_arn_names_a_key_the_delivery_can_resolve() {
        // (case, the identifier, whether it is a key ARN)
        let cases: [(&str, &str, bool); 10] = [
            (
                "a single-Region key ARN",
                "arn:aws:kms:us-east-1:000000000000:key/1234abcd-12ab-34cd-56ef-1234567890ab",
                true,
            ),
            (
                "a multi-Region key ARN",
                "arn:aws:kms:eu-west-1:000000000000:key/mrk-1234abcd12ab34cd56ef1234567890ab",
                true,
            ),
            (
                "a key ARN in another partition",
                "arn:aws-us-gov:kms:us-gov-west-1:000000000000:key/\
                 abcdef12-3456-7890-abcd-ef1234567890",
                true,
            ),
            (
                "a bare single-Region key id",
                "1234abcd-12ab-34cd-56ef-1234567890ab",
                false,
            ),
            (
                "a bare multi-Region key id",
                "mrk-1234abcd12ab34cd56ef1234567890ab",
                false,
            ),
            ("an alias name", "alias/flow-logs", false),
            (
                "an alias ARN",
                "arn:aws:kms:us-east-1:000000000000:alias/flow-logs",
                false,
            ),
            (
                "an ARN of another service",
                "arn:aws:s3:::flow-logs-bucket",
                false,
            ),
            (
                "a key ARN whose resource is no key id AWS KMS issues",
                "arn:aws:kms:us-east-1:000000000000:key/not-a-key-id",
                false,
            ),
            ("no identifier at all", "", false),
        ];
        for (case, identifier, expected) in cases {
            assert_eq!(
                names_a_kms_key_arn(identifier),
                expected,
                "case {case:?}: expected names_a_kms_key_arn({identifier:?}) to be {expected}"
            );
        }
    }

    /// The per-resource failure of an undeliverable destination names the member, the bucket
    /// and the monitored resource — whatever the bucket's own form.
    #[test]
    fn the_unsuccessful_item_names_the_destination_that_cannot_receive_the_records() {
        // (case, the monitored resource, the destination bucket)
        let cases: [(&str, &str, &str); 3] = [
            ("a bucket", "vpc-0123456789abcdef0", "ec2-flow-logs"),
            (
                "a bucket whose name carries dots",
                "subnet-0123456789abcdef0",
                "ec2.flow.logs.2026",
            ),
            (
                "a bucket whose name carries digits",
                "eni-0123456789abcdef0",
                "flow-logs-000000000000",
            ),
        ];
        for (case, resource_id, bucket) in cases {
            let item = flow_log_destination_undeliverable_item(resource_id, bucket);
            let error = item.error.expect("the item reports an error");
            assert_eq!(
                error.code.as_deref(),
                Some(FLOW_LOG_UNSUCCESSFUL_ERROR_CODE),
                "case {case:?}: expected the per-resource failure code, got {:?}",
                error.code
            );
            let expected = format!("LogDestination: {bucket} is undeliverable");
            assert_eq!(
                error.message.as_deref(),
                Some(expected.as_str()),
                "case {case:?}: expected the message {expected:?}, got {:?}",
                error.message
            );
            assert_eq!(
                item.resource_id.as_deref(),
                Some(resource_id),
                "case {case:?}: expected the monitored resource as resourceId, got {:?}",
                item.resource_id
            );
        }
    }

    /// The per-resource failure names the member, the missing destination and the monitored
    /// resource — whatever the destination's own form.
    #[test]
    fn the_unsuccessful_item_names_the_destination_that_is_missing() {
        // (case, the monitored resource, the destination name)
        let cases: [(&str, &str, &str); 4] = [
            (
                "a delivery stream",
                "vpc-0123456789abcdef0",
                "absent-stream",
            ),
            (
                "a bucket",
                "subnet-0123456789abcdef0",
                "absent-flow-logs-bucket",
            ),
            (
                "a bucket whose name carries dots",
                "eni-0123456789abcdef0",
                "absent.flow.logs",
            ),
            (
                "a delivery stream whose name carries underscores",
                "tgw-0123456789abcdef0",
                "absent_stream_2026",
            ),
        ];
        for (case, resource_id, log_destination) in cases {
            let item = flow_log_destination_absent_item(resource_id, log_destination);
            let error = item.error.expect("the item reports an error");
            assert_eq!(
                error.code.as_deref(),
                Some(FLOW_LOG_UNSUCCESSFUL_ERROR_CODE),
                "case {case:?}: expected the per-resource failure code, got {:?}",
                error.code
            );
            let expected = format!("LogDestination: {log_destination} does not exist");
            assert_eq!(
                error.message.as_deref(),
                Some(expected.as_str()),
                "case {case:?}: expected the message {expected:?}, got {:?}",
                error.message
            );
            assert_eq!(
                item.resource_id.as_deref(),
                Some(resource_id),
                "case {case:?}: expected the monitored resource as resourceId, got {:?}",
                item.resource_id
            );
        }
    }
}
