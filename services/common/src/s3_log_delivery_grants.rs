// SPDX-License-Identifier: CC0-1.0

//! The permissions the LOG DELIVERY service needs on an Amazon S3 bucket a service was
//! pointed at, written where Amazon S3 OWNS them: in that bucket's own policy.
//!
//! AWS's vended-logs contract names one principal for every service that delivers records on
//! an account's behalf ([`LOG_DELIVERY_SERVICE_PRINCIPAL`], the sibling of
//! [`crate::cloudwatch_logs::delivery_grant_written`] for a destination log group), and the
//! destination BUCKET's own policy is what admits that principal's writes. So a service that
//! accepts a bucket as a logging destination grants the delivery there as part of accepting
//! it, instead of reporting logging that is on while nothing could ever authorise a write
//! into the destination.
//!
//! The grant is two statements: the write of the objects the records land in, over the
//! location they land under ([`DELIVERY_WRITE_SID`]), and the read of the destination
//! bucket's ACL the delivery makes before it writes ([`DELIVERY_ACL_CHECK_SID`]). Both are
//! MERGED into whatever document the bucket already carries — a statement ALLOWING the
//! delivery the same action is the grant this write replaces, carrying over every location it
//! already covered, so a bucket several resources deliver into under key prefixes of their own
//! grants each of those locations, and every other statement (the owner's own reads, and a
//! refusal of the delivery principal itself) is left exactly where and as it was.
//!
//! The document the grants land in is NAMED the way the log delivery writes it: it carries the
//! log-delivery grant document's own `Id` unless it already carries one of the owner's, and it
//! declares the policy language version this grant is written in unless the owner's document
//! declares one. Nothing else about the document is rewritten, so a policy read back after a
//! grant is the one the bucket carries.
//!
//! Amazon S3 is reached through the one construction of that client this crate holds
//! ([`crate::s3_client`]), so nothing here opens a socket or leaves the process, and the write
//! is BEST EFFORT, as every vended-logs side effect is: a destination the object store will
//! not answer about is traced rather than failing a configuration the service has already
//! accepted.
//!
//! The copies that predate this module — one per service that grants a log delivery on a
//! bucket (`service-com-amazonaws-ec2-amazonec2`'s `state::flow_log_s3_delivery`,
//! `service-com-amazonaws-cognitoidentityprovider-awscognitoidentityproviderservice`'s
//! `ops::set_log_delivery_configuration::s3_delivery_grants`) — are to be MIGRATED onto it,
//! each in the change that owns its service.

/// The service principal that writes an account's vended logs into a destination bucket — the
/// identity the bucket's policy grants.
pub const LOG_DELIVERY_SERVICE_PRINCIPAL: &str = "delivery.logs.amazonaws.com";

/// The `Sid` of the statement granting that principal the object write.
pub const DELIVERY_WRITE_SID: &str = "AWSLogDeliveryWrite";

/// The `Sid` of the statement granting it the bucket-ACL read.
pub const DELIVERY_ACL_CHECK_SID: &str = "AWSLogDeliveryAclCheck";

/// The action the delivered objects are written with.
pub const DELIVERY_WRITE_ACTION: &str = "s3:PutObject";

/// The action the delivery reads the destination bucket's ACL with, before it writes.
pub const DELIVERY_ACL_CHECK_ACTION: &str = "s3:GetBucketAcl";

/// The key segment every delivered log object sits under, followed by the account whose logs
/// they are — the root of the layout AWS keys vended logs in.
pub const DELIVERED_LOGS_KEY_SEGMENT: &str = "AWSLogs";

/// The `Id` the log-delivery grant document carries — the NAME of that document, which the
/// delivery writes on the policy it leaves on a destination bucket.
///
/// A fixed part of the document rather than anything read from a request: no bucket, account
/// or Region appears in it. A document that already carries an `Id` of its own KEEPS it — the
/// grants are merged into the owner's document, and naming it is the owner's.
const DELIVERY_POLICY_DOCUMENT_ID: &str = "AWSLogDeliveryWrite20150319";

/// The canned ACL every delivered object has to be written with, so the objects the delivery
/// puts in the bucket belong to the bucket's owner.
const BUCKET_OWNER_FULL_CONTROL: &str = "bucket-owner-full-control";

/// The version every AWS resource policy declares, as Amazon S3's own bucket-policy examples
/// spell it.
const POLICY_VERSION: &str = "2012-10-17";

/// The effect a GRANT carries, as IAM spells it — the one the delivery's own statements have,
/// and what tells a grant apart from a refusal of the same principal.
const ALLOW_EFFECT: &str = "Allow";

/// The error code Amazon S3 answers a read of the policy of a bucket that carries none with,
/// which is "this bucket has no policy yet" rather than a failure to ask: the grants are then
/// the first statements the document holds.
const NO_SUCH_BUCKET_POLICY_CODE: &str = "NoSuchBucketPolicy";

/// WHERE one service's records are delivered inside the object store: the bucket, the place
/// in it, and the partition the destination's own ARN named.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DeliveredLocation<'destination> {
    /// The partition the destination ARN named, which the granted ARNs are written in.
    pub partition: &'destination str,
    /// The bucket Amazon S3 holds.
    pub bucket: &'destination str,
    /// The key prefix inside that bucket the delivery writes under, with no separator of its
    /// own — empty for a destination that named the bucket alone.
    pub key_prefix: &'destination str,
}

/// What Amazon S3 answered about the policy a bucket carries, in the three cases the
/// amendment has to tell apart.
///
/// Only a bucket S3 reports carrying NO policy is one whose policy the grants may become the
/// whole of; a document S3 did report is merged into; and a question S3 left unanswered — a
/// read that failed, or a body that is no JSON document — establishes nothing, so the policy
/// in force stays as it is rather than being overwritten with the grants alone.
#[derive(Debug)]
enum CarriedPolicy {
    /// Amazon S3 reports the bucket carrying no policy at all.
    None,
    /// The policy document Amazon S3 reports the bucket carrying.
    Document(::serde_json::Value),
    /// Amazon S3 did not say what the bucket carries.
    Unknown,
}

/// Write the permissions the log delivery needs into the own policy of the bucket `location`
/// names.
///
/// `region` is where the object store is addressed and which the grant's conditions scope the
/// delivery to, and `account_id` the account whose logs are delivered. `true` once the bucket
/// carries the grants, `false` when they could not be written — which never fails the
/// configuration the caller is being answered for. Call it with NO state guard held: it
/// awaits.
pub async fn granted(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    account_id: &str,
    location: DeliveredLocation<'_>,
) -> bool {
    let client = crate::s3_client::s3_client(ctx.callback(), region);
    let carried = match client
        .get_bucket_policy()
        .bucket(location.bucket)
        .send()
        .await
    {
        Ok(answer) => match answer.policy.as_deref() {
            None => CarriedPolicy::None,
            Some(text) => match ::serde_json::from_str::<::serde_json::Value>(text) {
                Ok(document) => CarriedPolicy::Document(document),
                Err(error) => {
                    ungranted(location.bucket, &error);
                    CarriedPolicy::Unknown
                }
            },
        },
        Err(error) => {
            // A bucket that carries no policy yet is the ordinary case of a first logging
            // destination, not a failure: the grants become the document's first statements.
            // Anything else leaves what the bucket carries unanswered.
            if ::aws_smithy_types::error::metadata::ProvideErrorMetadata::code(&error)
                == Some(NO_SUCH_BUCKET_POLICY_CODE)
            {
                CarriedPolicy::None
            } else {
                ungranted(location.bucket, &error);
                CarriedPolicy::Unknown
            }
        }
    };
    let carried = match carried {
        CarriedPolicy::None => None,
        CarriedPolicy::Document(document) => Some(document),
        // A policy this emulator could not read is not one it may replace: the write below
        // would put a document holding the grants alone, dropping statements the bucket's
        // owner wrote. Nothing is written, and the read that failed is already traced.
        CarriedPolicy::Unknown => return false,
    };
    let merged = merged_delivery_grants(carried, location, region, account_id);
    let document = match ::serde_json::to_string(&merged) {
        Ok(document) => document,
        Err(error) => {
            ungranted(location.bucket, &error);
            return false;
        }
    };
    if let Err(error) = client
        .put_bucket_policy()
        .bucket(location.bucket)
        .policy(document)
        .send()
        .await
    {
        ungranted(location.bucket, &error);
        return false;
    }
    true
}

/// The policy the destination bucket is to carry: the one it carries now with the log
/// delivery's two grants merged in.
///
/// A statement already granting the delivery one of the two actions is REPLACED where it
/// sits, keeping every location it already covered, so the grants are written once however
/// often one destination is configured and a bucket several resources deliver into grants the
/// location of each. Every other statement is left exactly as it was. A document that is not
/// an object holding statements is not one that can be merged into, so the grants stand alone
/// in a fresh document, which is the state a bucket carrying no policy is in.
#[must_use]
pub fn merged_delivery_grants(
    carried: Option<::serde_json::Value>,
    location: DeliveredLocation<'_>,
    region: &str,
    account_id: &str,
) -> ::serde_json::Value {
    let bucket_arn = bucket_arn(location.partition, location.bucket);
    let source_arn = delivery_source_arn(location.partition, region, account_id);
    let delivered = delivered_objects_arn(&bucket_arn, location.key_prefix, account_id);
    let mut document = match carried {
        Some(::serde_json::Value::Object(document)) => document,
        _ => ::serde_json::Map::new(),
    };
    let mut statements: Vec<::serde_json::Value> = match document.get("Statement") {
        Some(::serde_json::Value::Array(statements)) => statements.clone(),
        Some(statement @ ::serde_json::Value::Object(_)) => vec![statement.clone()],
        _ => Vec::new(),
    };

    // The ACL check first, which is the order the log delivery's own grant document lists the
    // two in: the delivery reads the bucket's ACL before it writes anything into it.
    for (action, grant) in [
        (
            DELIVERY_ACL_CHECK_ACTION,
            delivery_acl_check_grant(&bucket_arn, &source_arn, account_id),
        ),
        (
            DELIVERY_WRITE_ACTION,
            delivery_write_grant(&delivered, &source_arn, account_id),
        ),
    ] {
        match statements
            .iter()
            .position(|statement| grants_delivery(statement, action))
        {
            Some(at) => {
                let mut grant = grant;
                if let Some(covered) = statements
                    .get(at)
                    .and_then(|replaced| covered_beside(replaced, &grant))
                {
                    if let Some(written) = grant.as_object_mut() {
                        written.insert("Resource".to_string(), covered);
                    }
                }
                if let Some(slot) = statements.get_mut(at) {
                    *slot = grant;
                }
            }
            None => statements.push(grant),
        }
    }

    // The policy LANGUAGE version the document declares is the owner's where the document
    // already declared one: the grants are merged into that document, and the version
    // governs how every statement in it is read, this service's two included.
    document
        .entry("Version".to_string())
        .or_insert_with(|| ::serde_json::Value::String(POLICY_VERSION.to_string()));
    document.insert(
        "Statement".to_string(),
        ::serde_json::Value::Array(statements),
    );
    // The document the delivery writes carries its own name, and a document that already
    // carries one keeps it: the grants are merged into the owner's document.
    document
        .entry("Id".to_string())
        .or_insert_with(|| ::serde_json::Value::String(DELIVERY_POLICY_DOCUMENT_ID.to_string()));
    ::serde_json::Value::Object(document)
}

/// The `Resource` the replacing grant is to carry so the locations `replaced` already granted
/// the delivery stay granted: every one of them, with this grant's own location, in the order
/// they were first granted — or `None` when the grant's own `Resource` already says exactly
/// that, which is the same destination being configured again.
fn covered_beside(
    replaced: &::serde_json::Value,
    grant: &::serde_json::Value,
) -> Option<::serde_json::Value> {
    let own = named_values(grant.get("Resource"));
    let mut covered: Vec<String> = named_values(replaced.get("Resource"));
    // A statement that covered nothing readable leaves nothing to carry over.
    if covered.is_empty() {
        return None;
    }
    for location in &own {
        if !covered.contains(location) {
            covered.push(location.clone());
        }
    }
    if covered == own {
        return None;
    }
    Some(if let [only] = covered.as_slice() {
        ::serde_json::Value::String(only.clone())
    } else {
        ::serde_json::Value::Array(
            covered
                .into_iter()
                .map(::serde_json::Value::String)
                .collect(),
        )
    })
}

/// The values a policy element written as one string or a list of them names.
fn named_values(element: Option<&::serde_json::Value>) -> Vec<String> {
    match element {
        Some(::serde_json::Value::String(named)) => vec![named.clone()],
        Some(::serde_json::Value::Array(named)) => named
            .iter()
            .filter_map(|value| value.as_str().map(ToString::to_string))
            .collect(),
        _ => Vec::new(),
    }
}

/// The statement granting the delivery the write of the objects the records land in.
///
/// The conditions are what bound the grant: the objects have to be written so their content
/// belongs to the bucket's owner, and the delivery has to be acting for this account's own
/// logging ([`delivery_source_arn`]).
fn delivery_write_grant(
    delivered: &str,
    source_arn: &str,
    account_id: &str,
) -> ::serde_json::Value {
    ::serde_json::json!({
        "Sid": DELIVERY_WRITE_SID,
        "Effect": ALLOW_EFFECT,
        "Principal": { "Service": LOG_DELIVERY_SERVICE_PRINCIPAL },
        "Action": DELIVERY_WRITE_ACTION,
        "Resource": delivered,
        "Condition": {
            "StringEquals": {
                "s3:x-amz-acl": BUCKET_OWNER_FULL_CONTROL,
                "aws:SourceAccount": account_id,
            },
            "ArnLike": { "aws:SourceArn": source_arn },
        },
    })
}

/// The statement granting the delivery the read of the destination bucket's ACL, which it
/// makes against the bucket itself rather than against any object of it.
fn delivery_acl_check_grant(
    bucket_arn: &str,
    source_arn: &str,
    account_id: &str,
) -> ::serde_json::Value {
    ::serde_json::json!({
        "Sid": DELIVERY_ACL_CHECK_SID,
        "Effect": ALLOW_EFFECT,
        "Principal": { "Service": LOG_DELIVERY_SERVICE_PRINCIPAL },
        "Action": DELIVERY_ACL_CHECK_ACTION,
        "Resource": bucket_arn,
        "Condition": {
            "StringEquals": { "aws:SourceAccount": account_id },
            "ArnLike": { "aws:SourceArn": source_arn },
        },
    })
}

/// The ARN of the destination bucket itself, in the partition its own ARN named.
fn bucket_arn(partition: &str, bucket: &str) -> String {
    format!("arn:{partition}:s3:::{bucket}")
}

/// The ARN of the objects the delivery writes into the destination: the bucket, the key
/// prefix the destination addressed, the segment every delivered log object sits under
/// ([`DELIVERED_LOGS_KEY_SEGMENT`]) and the account whose logs they are.
fn delivered_objects_arn(bucket_arn: &str, key_prefix: &str, account_id: &str) -> String {
    let under = if key_prefix.is_empty() {
        String::new()
    } else {
        format!("{key_prefix}/")
    };
    format!("{bucket_arn}/{under}{DELIVERED_LOGS_KEY_SEGMENT}/{account_id}/*")
}

/// The ARN pattern the delivery acts under: the logging of `account_id` in `region`, which is
/// what scopes the grant to this account's own logs rather than to anything the delivery
/// service is asked to write.
fn delivery_source_arn(partition: &str, region: &str, account_id: &str) -> String {
    format!("arn:{partition}:logs:{region}:{account_id}:*")
}

/// Whether `statement` ALLOWS `action` to the delivery principal — the statement a grant for
/// that action replaces.
///
/// A statement that DENIES the delivery principal is not a grant and is never one of these:
/// it is the bucket owner's own refusal, which the merge leaves exactly where it is rather
/// than taking its place.
#[must_use]
pub fn grants_delivery(statement: &::serde_json::Value, action: &str) -> bool {
    let allows =
        statement.get("Effect").and_then(::serde_json::Value::as_str) == Some(ALLOW_EFFECT);
    let granted = statement
        .pointer("/Principal/Service")
        .is_some_and(|service| names(service, LOG_DELIVERY_SERVICE_PRINCIPAL));
    allows
        && granted
        && statement
            .get("Action")
            .is_some_and(|actions| names(actions, action))
}

/// Whether a policy element written as one string or a list of them names `value`.
fn names(element: &::serde_json::Value, value: &str) -> bool {
    match element {
        ::serde_json::Value::String(named) => named == value,
        ::serde_json::Value::Array(named) => named.iter().any(|named| named.as_str() == Some(value)),
        _ => false,
    }
}

/// Trace a destination bucket whose policy could not be amended, which is a deployment with no
/// object store mounted rather than a bucket reported missing.
///
/// The caller's own value is rendered in its escaped `Debug` form, so a name carrying a
/// newline cannot forge a log line.
fn ungranted<E: ::std::error::Error + 'static>(bucket: &str, error: &E) {
    ::tracing::warn!(
        bucket_name = ?bucket,
        error = %::aws_smithy_types::error::display::DisplayErrorContext(error),
        "the log delivery grants this logging destination needs could not be written into the \
         destination bucket's policy"
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The account every document below is granted for, and the Region its source ARN names.
    const ACCOUNT: &str = "000000000000";
    const REGION: &str = "us-west-2";

    /// The destination `bucket`, addressed under `key_prefix`, in the public partition.
    fn location<'a>(bucket: &'a str, key_prefix: &'a str) -> DeliveredLocation<'a> {
        DeliveredLocation {
            partition: "aws",
            bucket,
            key_prefix,
        }
    }

    /// RULE: a destination bucket is left granting the delivery principal the object write
    /// over the location its files land in — the key prefix the destination addressed, then
    /// the root segment of the vended-logs layout and the account — and the read of the
    /// bucket's own ACL.
    #[test]
    fn the_grants_cover_the_location_the_files_land_in() {
        // (case, the key prefix the destination addressed, the granted location)
        let rows = [
            (
                "a destination naming the bucket alone",
                "",
                "arn:aws:s3:::aws-waf-logs-guard/AWSLogs/000000000000/*",
            ),
            (
                "a destination naming one key prefix",
                "edge-traffic",
                "arn:aws:s3:::aws-waf-logs-guard/edge-traffic/AWSLogs/000000000000/*",
            ),
            (
                "a destination naming a nested key prefix",
                "team/edge",
                "arn:aws:s3:::aws-waf-logs-guard/team/edge/AWSLogs/000000000000/*",
            ),
        ];
        for (case, key_prefix, granted) in rows {
            let document = merged_delivery_grants(
                None,
                location("aws-waf-logs-guard", key_prefix),
                REGION,
                ACCOUNT,
            );
            assert_eq!(
                document,
                ::serde_json::json!({
                    "Version": POLICY_VERSION,
                    "Id": DELIVERY_POLICY_DOCUMENT_ID,
                    "Statement": [
                        {
                            "Sid": DELIVERY_ACL_CHECK_SID,
                            "Effect": ALLOW_EFFECT,
                            "Principal": { "Service": LOG_DELIVERY_SERVICE_PRINCIPAL },
                            "Action": DELIVERY_ACL_CHECK_ACTION,
                            "Resource": "arn:aws:s3:::aws-waf-logs-guard",
                            "Condition": {
                                "StringEquals": { "aws:SourceAccount": ACCOUNT },
                                "ArnLike": {
                                    "aws:SourceArn": "arn:aws:logs:us-west-2:000000000000:*",
                                },
                            },
                        },
                        {
                            "Sid": DELIVERY_WRITE_SID,
                            "Effect": ALLOW_EFFECT,
                            "Principal": { "Service": LOG_DELIVERY_SERVICE_PRINCIPAL },
                            "Action": DELIVERY_WRITE_ACTION,
                            "Resource": granted,
                            "Condition": {
                                "StringEquals": {
                                    "s3:x-amz-acl": BUCKET_OWNER_FULL_CONTROL,
                                    "aws:SourceAccount": ACCOUNT,
                                },
                                "ArnLike": {
                                    "aws:SourceArn": "arn:aws:logs:us-west-2:000000000000:*",
                                },
                            },
                        },
                    ],
                }),
                "case {case:?}: expected the two grants over {granted:?}, got {document}"
            );
        }
    }

    /// RULE: the grants are merged into the document the bucket already carries — every
    /// statement of the owner's stays, and the document is named and versioned the way the
    /// delivery writes one unless the owner's document already says so.
    #[test]
    fn the_owners_own_statements_are_kept_beside_the_grants() {
        let own = ::serde_json::json!({
            "Sid": "OwnAccountReadsOverTls",
            "Effect": ALLOW_EFFECT,
            "Principal": { "AWS": format!("arn:aws:iam::{ACCOUNT}:root") },
            "Action": "s3:GetObject",
            "Resource": "arn:aws:s3:::vended-logs/*",
            "Condition": { "Bool": { "aws:SecureTransport": "true" } },
        });
        // (case, the document the bucket carries, how many statements it then holds, the Id,
        // the policy language version it then declares)
        let rows = [
            (
                "a bucket carrying no policy",
                None,
                2,
                DELIVERY_POLICY_DOCUMENT_ID,
                POLICY_VERSION,
            ),
            (
                "a bucket carrying one statement of the owner's",
                Some(::serde_json::json!({
                    "Version": POLICY_VERSION,
                    "Statement": [own.clone()],
                })),
                3,
                DELIVERY_POLICY_DOCUMENT_ID,
                POLICY_VERSION,
            ),
            (
                "a bucket whose owner named the document",
                Some(::serde_json::json!({
                    "Version": POLICY_VERSION,
                    "Id": "TheOwnersName",
                    "Statement": [own.clone()],
                })),
                3,
                "TheOwnersName",
                POLICY_VERSION,
            ),
            (
                "a bucket whose owner declared an earlier policy language version",
                Some(::serde_json::json!({
                    "Version": "2008-10-17",
                    "Statement": [own.clone()],
                })),
                3,
                DELIVERY_POLICY_DOCUMENT_ID,
                "2008-10-17",
            ),
            (
                "a bucket whose policy holds one statement, written as one object",
                Some(::serde_json::json!({
                    "Version": POLICY_VERSION,
                    "Statement": own.clone(),
                })),
                3,
                DELIVERY_POLICY_DOCUMENT_ID,
                POLICY_VERSION,
            ),
            (
                "a bucket whose policy is no document this merge can read",
                Some(::serde_json::json!("not a policy document")),
                2,
                DELIVERY_POLICY_DOCUMENT_ID,
                POLICY_VERSION,
            ),
        ];
        for (case, carried, held, id, version) in rows {
            let document =
                merged_delivery_grants(carried, location("vended-logs", ""), REGION, ACCOUNT);
            let statements = document["Statement"].as_array().cloned().unwrap_or_default();
            assert_eq!(
                statements.len(),
                held,
                "case {case:?}: expected {held} statements, got {statements:?}"
            );
            if held > 2 {
                assert_eq!(
                    statements.first(),
                    Some(&own),
                    "case {case:?}: the owner's own statement must stand, got {statements:?}"
                );
            }
            assert_eq!(
                document["Id"],
                ::serde_json::json!(id),
                "case {case:?}: expected the document named {id:?}, got {document}"
            );
            assert_eq!(
                document["Version"],
                ::serde_json::json!(version),
                "case {case:?}: expected the document to declare {version:?}, got {document}"
            );
        }
    }

    /// RULE: granting a bucket again leaves ONE grant per action — the same location grants
    /// exactly what it granted before, and another location is granted BESIDE the one already
    /// covered, which is how several resources share one logging bucket.
    #[test]
    fn a_bucket_granted_again_keeps_one_grant_per_action() {
        let first =
            merged_delivery_grants(None, location("vended-logs", "edge"), REGION, ACCOUNT);
        // (case, the prefix the next destination addresses, the write grant's Resource)
        let rows = [
            (
                "the same destination granted again",
                "edge",
                ::serde_json::json!("arn:aws:s3:::vended-logs/edge/AWSLogs/000000000000/*"),
            ),
            (
                "another resource delivering under a prefix of its own",
                "api",
                ::serde_json::json!([
                    "arn:aws:s3:::vended-logs/edge/AWSLogs/000000000000/*",
                    "arn:aws:s3:::vended-logs/api/AWSLogs/000000000000/*",
                ]),
            ),
        ];
        for (case, key_prefix, covered) in rows {
            let document = merged_delivery_grants(
                Some(first.clone()),
                location("vended-logs", key_prefix),
                REGION,
                ACCOUNT,
            );
            let statements = document["Statement"].as_array().cloned().unwrap_or_default();
            assert_eq!(
                statements.len(),
                2,
                "case {case:?}: expected one grant per action, got {statements:?}"
            );
            let write = statements
                .iter()
                .find(|statement| grants_delivery(statement, DELIVERY_WRITE_ACTION))
                .cloned()
                .unwrap_or(::serde_json::Value::Null);
            assert_eq!(
                write["Resource"], covered,
                "case {case:?}: expected the write grant over {covered}, got {write}"
            );
        }
    }

    /// RULE: a statement that DENIES the delivery principal is the bucket owner's refusal, not
    /// a grant: it stays where it is and the grants are added beside it.
    #[test]
    fn a_refusal_of_the_delivery_principal_is_not_replaced() {
        let case = "a refusal of the delivery principal";
        let deny = ::serde_json::json!({
            "Sid": "DenyTheDelivery",
            "Effect": "Deny",
            "Principal": { "Service": LOG_DELIVERY_SERVICE_PRINCIPAL },
            "Action": DELIVERY_WRITE_ACTION,
            "Resource": "arn:aws:s3:::vended-logs/*",
        });
        let document = merged_delivery_grants(
            Some(::serde_json::json!({ "Statement": [deny.clone()] })),
            location("vended-logs", ""),
            REGION,
            ACCOUNT,
        );
        let statements = document["Statement"].as_array().cloned().unwrap_or_default();
        assert_eq!(
            statements.len(),
            3,
            "case {case:?}: expected the refusal beside the two grants, got {statements:?}"
        );
        assert_eq!(
            statements.first(),
            Some(&deny),
            "case {case:?}: the owner's refusal must stand, got {statements:?}"
        );
    }
}
