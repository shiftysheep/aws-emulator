// SPDX-License-Identifier: CC0-1.0

//! The log-delivery permissions a web ACL's Amazon S3 logging destination is left carrying
//! once a `PutLoggingConfiguration` naming it is accepted.
//!
//! "When you successfully enable logging using a `PutLoggingConfiguration` request, WAF
//! creates an additional role or policy that is required to write logs to the logging
//! destination … For an Amazon S3 bucket, WAF creates a bucket policy"
//! (`PutLoggingConfiguration`). The records are written into the destination by the log
//! delivery service rather than by the caller or by this service, and what lets it write is
//! not a fact of this service's own store: the bucket belongs to Amazon S3, and so does the
//! policy on it. So a put that ACCEPTS an Amazon S3 destination grants the delivery there,
//! instead of reporting logging that is on while nothing could ever authorise a write into
//! the destination.
//!
//! The grant itself — the two statements, how they merge into the document the bucket's owner
//! wrote, and the hop that reads and writes that policy — is the one this tree holds for every
//! service pointed at a bucket of vended logs
//! ([`::service_common::s3_log_delivery_grants`]), and the grant on a destination LOG GROUP is
//! likewise the one this tree holds for that kind
//! ([`::service_common::cloudwatch_logs::delivery_grant_written`]) — "for an Amazon CloudWatch
//! Logs log group, WAF creates a resource policy on the log group". What belongs to WAFv2 is
//! WHICH destinations of a configuration are of which kind and WHERE in a bucket this web
//! ACL's files land, which is read by the one reading of a configured destination this crate
//! holds ([`super::destinations::addressed`]) — so the location WAF grants and the location it
//! delivers into (`super::delivered_objects::log_file_prefix`) cannot come apart.
//!
//! A destination naming an Amazon Data Firehose delivery stream is granted by neither: "for an
//! Amazon Kinesis Data Firehose, WAF creates a service-linked role", which is a role of the
//! account's own identity service rather than a policy on the destination, and nothing here
//! writes one.

use super::destinations::{addressed, resolvable, Addressed};

/// Write the permissions the log delivery needs onto every destination `configured` delivers
/// into whose own service holds that authority: an Amazon S3 bucket's own policy, and a
/// CloudWatch Logs log group's own resource policy.
///
/// `region` is where each destination is addressed, which is the Region WAF resolves this web
/// ACL's destinations in, and `account_id` the account whose logs are delivered. Each
/// destination is granted ONCE however many times the list names it; a configuration naming no
/// such destination grants nothing, there being nothing to grant on.
///
/// Call it with NO state guard held: it awaits.
pub async fn granted_on_destinations(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    configured: &[String],
    region: &str,
    account_id: &str,
) {
    for destination in resolvable(configured) {
        match addressed(destination) {
            Some(Addressed::Bucket { bucket, key_prefix }) => {
                let Some(arn) = ::service_common::arn::parse(destination) else {
                    continue;
                };
                ::service_common::s3_log_delivery_grants::granted(
                    ctx,
                    region,
                    account_id,
                    ::service_common::s3_log_delivery_grants::DeliveredLocation {
                        partition: arn.partition,
                        bucket,
                        key_prefix,
                    },
                )
                .await;
            }
            Some(Addressed::LogGroup(_)) => {
                ::service_common::cloudwatch_logs::delivery_grant_written(
                    ctx,
                    region,
                    destination,
                )
                .await;
            }
            Some(Addressed::DeliveryStream(_)) | None => {}
        }
    }
}
