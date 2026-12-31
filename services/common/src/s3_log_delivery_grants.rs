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
//! What the two statements are BOUND by differs with the service that writes them
//! ([`DeliveryScope`]): the grant of a service whose resource lives in one Region is scoped to
//! that account's logging there, while the grant of a service whose resource lives in no one
//! Region is bounded by the canned ACL the delivered objects carry alone — the shape AWS
//! documents for Global Accelerator's flow logs, whose accelerator is in no Region for a source
//! ARN to name. The principal, the actions, the locations and the merge are the same either way.
//!
//! Amazon S3 is reached through the one construction of that client this crate holds
//! ([`crate::s3_client`]), whose transport is the emulator's own in-process one — that client is
//! what makes the hop open no socket and resolve no name, and it signs with the emulator's own
//! credentials rather than with anything from a caller's request. The write is BEST EFFORT, as
//! every vended-logs side effect is: a destination the object store will
//! not answer about is traced rather than failing a configuration the service has already
//! accepted. A destination whose Region the service does not hold is addressed at the global
//! endpoint ([`granted_wherever_it_lives`]), which serves a bucket wherever it lives.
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

/// What BOUNDS a delivery grant beyond the location it covers.
///
/// AWS writes the vended-logs grant of a service whose resource lives in ONE Region scoped to
/// that account's logging there, and the grant of a service whose resource lives in no one
/// Region — a global service, whose destination carries no Region to scope by — bounded by the
/// canned ACL the delivered objects have to be written with alone. Both grant the same
/// principal the same two actions over the same location; what differs is the conditions the
/// statements carry, so WHICH of the two a service writes travels with the grant rather than
/// being decided here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeliveryScope<'region> {
    /// Bound to the logging of this account in `region`: both statements carry
    /// `aws:SourceAccount` and `aws:SourceArn` beside the write's canned-ACL condition.
    AccountLogging { region: &'region str },
    /// Bound by the canned ACL the delivered objects carry alone: the write states
    /// `s3:x-amz-acl` and the ACL check states no condition at all — the document AWS publishes
    /// for the flow logs of a global resource, which has no Region for a source ARN to name.
    DeliveredObjectAcl,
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
    granted_over(
        &crate::s3_client::s3_client(ctx.callback(), region),
        account_id,
        location,
        DeliveryScope::AccountLogging { region },
    )
    .await
}

/// [`granted`] for a service that holds the destination bucket by NAME alone — a global
/// service's logging destination, which states no Region to address the store at.
///
/// Amazon S3 serves a bucket at the endpoint of the Region it lives in and refuses a request
/// signed for another Region for its authorization header, so a grant that would have to GUESS
/// that Region is written at the GLOBAL endpoint instead
/// ([`crate::s3_client::s3_global_client`]), which serves a bucket wherever it lives — the
/// mirror of [`crate::vended_logs::delivered_object_wherever_it_lives`], which is how the files
/// this grant admits are then written. `scope` is what bounds the grant
/// ([`DeliveryScope`]). Call it with NO state guard held: it awaits.
pub async fn granted_wherever_it_lives(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    account_id: &str,
    location: DeliveredLocation<'_>,
    scope: DeliveryScope<'_>,
) -> bool {
    granted_over(
        &crate::s3_client::s3_global_client(ctx.callback()),
        account_id,
        location,
        scope,
    )
    .await
}

/// The ONE amendment every grant above makes, over the client the hop is addressed with: read
/// the document the bucket carries, merge the grants into it, and put it back.
///
/// Both calls name `account_id` as the bucket's EXPECTED OWNER, so the amendment is made only to a
/// bucket the object store itself holds for the account whose records are delivered into it: "if
/// the account ID that you provide does not match the actual owner of the bucket, the request
/// fails with the HTTP status code 403 Forbidden (access denied)"
/// (`PutBucketPolicyRequest$ExpectedBucketOwner`). A bucket of any other owner is left exactly as
/// it is, whatever name a configuration gave.
async fn granted_over(
    client: &::aws_sdk_s3::Client,
    account_id: &str,
    location: DeliveredLocation<'_>,
    scope: DeliveryScope<'_>,
) -> bool {
    let carried = match client
        .get_bucket_policy()
        .bucket(location.bucket)
        .expected_bucket_owner(account_id)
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
    let merged = merged_delivery_grants_scoped(carried, location, scope, account_id);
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
        .expected_bucket_owner(account_id)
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
    merged_delivery_grants_scoped(
        carried,
        location,
        DeliveryScope::AccountLogging { region },
        account_id,
    )
}

/// [`merged_delivery_grants`] for a grant bounded by `scope` rather than by this account's
/// logging in one Region — the two differ in the CONDITIONS their statements carry and in
/// nothing else, so one merge writes both.
#[must_use]
pub fn merged_delivery_grants_scoped(
    carried: Option<::serde_json::Value>,
    location: DeliveredLocation<'_>,
    scope: DeliveryScope<'_>,
    account_id: &str,
) -> ::serde_json::Value {
    let bucket_arn = bucket_arn(location.partition, location.bucket);
    let source_arn = match scope {
        DeliveryScope::AccountLogging { region } => {
            Some(delivery_source_arn(location.partition, region, account_id))
        }
        DeliveryScope::DeliveredObjectAcl => None,
    };
    let source_arn = source_arn.as_deref();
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
            delivery_acl_check_grant(&bucket_arn, source_arn, account_id),
        ),
        (
            DELIVERY_WRITE_ACTION,
            delivery_write_grant(&delivered, source_arn, account_id),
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
/// belongs to the bucket's owner, and — where the grant names a source at all
/// ([`bound_to_the_source`]) — the delivery has to be acting for this account's own logging
/// ([`delivery_source_arn`]).
fn delivery_write_grant(
    delivered: &str,
    source_arn: Option<&str>,
    account_id: &str,
) -> ::serde_json::Value {
    let mut grant = ::serde_json::json!({
        "Sid": DELIVERY_WRITE_SID,
        "Effect": ALLOW_EFFECT,
        "Principal": { "Service": LOG_DELIVERY_SERVICE_PRINCIPAL },
        "Action": DELIVERY_WRITE_ACTION,
        "Resource": delivered,
        "Condition": {
            "StringEquals": { "s3:x-amz-acl": BUCKET_OWNER_FULL_CONTROL },
        },
    });
    bound_to_the_source(&mut grant, source_arn, account_id);
    grant
}

/// The statement granting the delivery the read of the destination bucket's ACL, which it
/// makes against the bucket itself rather than against any object of it.
///
/// It carries no condition of its own beyond the source the grant names, there being no object
/// write for the canned ACL to bound.
fn delivery_acl_check_grant(
    bucket_arn: &str,
    source_arn: Option<&str>,
    account_id: &str,
) -> ::serde_json::Value {
    let mut grant = ::serde_json::json!({
        "Sid": DELIVERY_ACL_CHECK_SID,
        "Effect": ALLOW_EFFECT,
        "Principal": { "Service": LOG_DELIVERY_SERVICE_PRINCIPAL },
        "Action": DELIVERY_ACL_CHECK_ACTION,
        "Resource": bucket_arn,
    });
    bound_to_the_source(&mut grant, source_arn, account_id);
    grant
}

/// Bind `grant` to the account and the source ARN the delivery acts under, where the grant
/// names one at all: a grant bounded by the delivered objects' canned ACL alone names no
/// source, and is left exactly as it was written.
fn bound_to_the_source(
    grant: &mut ::serde_json::Value,
    source_arn: Option<&str>,
    account_id: &str,
) {
    let (Some(source_arn), Some(written)) = (source_arn, grant.as_object_mut()) else {
        return;
    };
    let condition = written
        .entry("Condition".to_string())
        .or_insert_with(|| ::serde_json::json!({}));
    let Some(condition) = condition.as_object_mut() else {
        return;
    };
    let string_equals = condition
        .entry("StringEquals".to_string())
        .or_insert_with(|| ::serde_json::json!({}));
    if let Some(string_equals) = string_equals.as_object_mut() {
        string_equals.insert(
            "aws:SourceAccount".to_string(),
            ::serde_json::Value::String(account_id.to_string()),
        );
    }
    condition.insert(
        "ArnLike".to_string(),
        ::serde_json::json!({ "aws:SourceArn": source_arn }),
    );
}

/// The ARN of the destination bucket itself, in the partition its own ARN named.
fn bucket_arn(partition: &str, bucket: &str) -> String {
    format!("arn:{partition}:s3:::{bucket}")
}

/// The ARN of the objects the delivery writes into the destination: the bucket, the key
/// prefix the destination addressed, the segment every delivered log object sits under
/// ([`DELIVERED_LOGS_KEY_SEGMENT`]) and the account whose logs they are.
fn delivered_objects_arn(bucket_arn: &str, key_prefix: &str, account_id: &str) -> String {
    // ONE separator between the prefix and the segment below it: a prefix that already ends in
    // the separator supplies its own, which is what leaves a destination addressed by the
    // separator ALONE keying its objects under the doubled separator the layout then has
    // (`<bucket>//AWSLogs/<account>`) rather than under a third one.
    let under = if key_prefix.is_empty() || key_prefix.ends_with('/') {
        key_prefix.to_string()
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

    /// RULE: a grant bounded by the delivered objects' canned ACL alone names no source — the
    /// write carries that one condition and the ACL check carries none — and the location it
    /// covers takes exactly ONE separator between the key prefix and the segment below it,
    /// whichever way the prefix ends.
    #[test]
    fn a_grant_bounded_by_the_object_acl_names_no_source() {
        // (case, the key prefix the destination addressed, the granted location)
        let rows = [
            (
                "a destination naming the bucket alone",
                "",
                "arn:aws:s3:::edge-flow-logs/AWSLogs/000000000000/*",
            ),
            (
                "a destination naming one key prefix",
                "edge-flows",
                "arn:aws:s3:::edge-flow-logs/edge-flows/AWSLogs/000000000000/*",
            ),
            (
                // A prefix that is the separator alone: the layout below it then carries the
                // doubled separator, not a third one.
                "a destination addressed by the separator alone",
                "/",
                "arn:aws:s3:::edge-flow-logs//AWSLogs/000000000000/*",
            ),
            (
                "a destination whose prefix already ends in the separator",
                "team/edge/",
                "arn:aws:s3:::edge-flow-logs/team/edge/AWSLogs/000000000000/*",
            ),
        ];
        for (case, key_prefix, granted) in rows {
            let document = merged_delivery_grants_scoped(
                None,
                location("edge-flow-logs", key_prefix),
                DeliveryScope::DeliveredObjectAcl,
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
                            "Resource": "arn:aws:s3:::edge-flow-logs",
                        },
                        {
                            "Sid": DELIVERY_WRITE_SID,
                            "Effect": ALLOW_EFFECT,
                            "Principal": { "Service": LOG_DELIVERY_SERVICE_PRINCIPAL },
                            "Action": DELIVERY_WRITE_ACTION,
                            "Resource": granted,
                            "Condition": {
                                "StringEquals": { "s3:x-amz-acl": BUCKET_OWNER_FULL_CONTROL },
                            },
                        },
                    ],
                }),
                "case {case:?}: expected the two unscoped grants over {granted:?}, got {document}"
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
