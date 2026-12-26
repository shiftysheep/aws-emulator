// SPDX-License-Identifier: CC0-1.0

//! What a web ACL's Amazon S3 logging destination is left HOLDING once a logging
//! configuration naming it is accepted, end to end over the wire.
//!
//! Two halves of one rule, both about the destination rather than about the stored document:
//!
//! * An Amazon S3 destination is a BUCKET and, optionally, a place inside it: a
//!   `LogDestinationConfigs` entry of the form `arn:aws:s3:::<bucket>/<key prefix>` names the
//!   bucket by the first segment of the ARN's resource field, so WAF accepts it exactly as it
//!   accepts the bucket named alone, and the log files it delivers land under that key prefix
//!   in WAF's published layout
//!   (`<key prefix>/AWSLogs/<account-id>/WAFLogs/<region>/<web-acl-name>/<Y>/<m>/<d>/<H>/<M>/`).
//! * "When you successfully enable logging using a `PutLoggingConfiguration` request, WAF
//!   creates an additional role or policy that is required to write logs to the logging
//!   destination … For an Amazon S3 bucket, WAF creates a bucket policy"
//!   (`smithy_query(query="doc",shape="PutLoggingConfiguration")`): the accepted put leaves the
//!   destination bucket's own policy granting the log delivery service the object write over
//!   the location the files land in and the read of the bucket's ACL, BESIDE whatever
//!   statements the bucket's owner already wrote — and a destination of another kind whose own
//!   service holds that authority is granted there instead ("for an Amazon CloudWatch Logs log
//!   group, WAF creates a resource policy on the log group").
//!
//! The rows differ along what the rule generalises over: whether the destination names a key
//! prefix at all, how deep that prefix is, and how it is written (with and without the
//! trailing separator that names the same place) — and, for the policy, what the bucket
//! already carried and how often the same destination is configured.
//!
//! Every call goes through the same front door a real client uses, and the destination bucket
//! is read back through Amazon S3's own operations ([`crate::logging_destination_delivery`]'s
//! harness, which mounts WAFv2 beside the services a destination and a protected resource
//! live in on one shared engine), so a grant that was never written and an object that never
//! arrived cannot pass.

use serde_json::{json, Value};

use crate::logging_destination_delivery::{
    configure_logging, one_inspected_request, pool_with_a_client, web_acl_in_front, Emulator,
    REGION,
};

/// The service principal a vended-logs delivery into Amazon S3 is made by — the identity the
/// destination bucket's policy has to grant. Spelled out here independently of the service's
/// own constant, so this suite pins the grant and not merely its reuse.
const DELIVERY_PRINCIPAL: &str = "delivery.logs.amazonaws.com";

/// The action the delivered objects are written with.
const DELIVERY_WRITE_ACTION: &str = "s3:PutObject";

/// The action the delivery reads the destination bucket's ACL with, before it writes.
const DELIVERY_ACL_CHECK_ACTION: &str = "s3:GetBucketAcl";

/// The `Sid` the bucket owner's own statement carries in every row below, so a policy read
/// back names which statement is whose.
const OWN_STATEMENT_SID: &str = "OwnAccountReadsOverTls";

/// The policy document the bucket's owner put on it before any logging was configured: one
/// statement of the account's own, which the grants are added BESIDE.
fn own_policy(bucket: &str) -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Sid": OWN_STATEMENT_SID,
            "Effect": "Allow",
            "Principal": { "AWS": format!("arn:aws:iam::{}:root", engine::emulator_account_id()) },
            "Action": "s3:GetObject",
            "Resource": format!("arn:aws:s3:::{bucket}/*"),
            "Condition": { "Bool": { "aws:SecureTransport": "true" } },
        }],
    })
    .to_string()
}

/// Put `document` on `bucket` through Amazon S3's own `PutBucketPolicy` (`PUT /{Bucket}?policy`).
async fn put_bucket_policy(emulator: &Emulator, bucket: &str, document: &str) {
    let (status, body) = emulator
        .dispatch(
            "PUT",
            &format!("s3.{REGION}.amazonaws.com"),
            &format!("/{bucket}?policy"),
            &[
                ("authorization", &Emulator::authorization("s3")),
                ("content-type", "application/json"),
            ],
            ::bytes::Bytes::from(document.to_string()),
        )
        .await;
    assert_eq!(
        status,
        204,
        "setup PutBucketPolicy({bucket}): expected HTTP 204, got {status} with {:?}",
        String::from_utf8_lossy(&body)
    );
}

/// The statements the policy of `bucket` holds, read through Amazon S3's own
/// `GetBucketPolicy` (`GET /{Bucket}?policy`) — `None` when the bucket carries no policy.
async fn bucket_policy_statements(emulator: &Emulator, bucket: &str) -> Option<Vec<Value>> {
    let (status, body) = emulator
        .dispatch(
            "GET",
            &format!("s3.{REGION}.amazonaws.com"),
            &format!("/{bucket}?policy"),
            &[("authorization", &Emulator::authorization("s3"))],
            ::bytes::Bytes::new(),
        )
        .await;
    if status != 200 {
        return None;
    }
    let document: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
    Some(
        document["Statement"]
            .as_array()
            .cloned()
            .unwrap_or_default(),
    )
}

/// The statement of `statements` that ALLOWS the delivery principal `action`, or `None` when
/// the policy grants it nothing of the kind.
fn delivery_grant<'statements>(
    statements: &'statements [Value],
    action: &str,
) -> Option<&'statements Value> {
    statements.iter().find(|statement| {
        statement["Effect"] == json!("Allow")
            && statement["Principal"]["Service"] == json!(DELIVERY_PRINCIPAL)
            && statement["Action"] == json!(action)
    })
}

/// One destination form a configuration may name: the case, the ARN's resource field after
/// the bucket, and the key prefix the delivered files then land under.
struct PrefixRow {
    case: &'static str,
    /// What the destination ARN names after the bucket, the separator included — empty for a
    /// destination that names the bucket alone.
    named: &'static str,
    /// The prefix every delivered object's key then starts with, the separator included.
    under: &'static str,
}

/// Every form the rows below span, from the bucket alone to a nested prefix written both
/// with and without its trailing separator.
const PREFIX_ROWS: &[PrefixRow] = &[
    PrefixRow {
        case: "the bucket alone",
        named: "",
        under: "",
    },
    PrefixRow {
        case: "one key prefix of the bucket",
        named: "/edge-traffic",
        under: "edge-traffic/",
    },
    PrefixRow {
        case: "a nested key prefix",
        named: "/team/edge-traffic",
        under: "team/edge-traffic/",
    },
    PrefixRow {
        case: "a key prefix written with its trailing separator, which names the same place",
        named: "/edge-traffic/",
        under: "edge-traffic/",
    },
];

/// A destination naming a bucket and a key prefix inside it is accepted, read back as given,
/// and its log files land under that prefix in WAF's published layout.
#[tokio::test]
async fn a_prefixed_bucket_destination_is_accepted_and_keys_its_files_under_the_prefix() {
    for row in PREFIX_ROWS {
        let (case, named, under) = (row.case, row.named, row.under);
        let bucket = "aws-waf-logs-prefixed-destination";
        let destination = format!("arn:aws:s3:::{bucket}{named}");
        let emulator = Emulator::new();
        emulator.given_bucket(bucket).await;
        let (pool_arn, client_id) = pool_with_a_client(&emulator, bucket).await;
        let web_acl = web_acl_in_front(&emulator, bucket, &pool_arn).await;
        configure_logging(&emulator, &web_acl, &destination).await;

        // The put answers, and a later read reports, the destination exactly as it was given:
        // the prefix belongs to the configuration the caller stored.
        let read = emulator
            .waf_ok("GetLoggingConfiguration", json!({ "ResourceArn": web_acl }))
            .await;
        assert_eq!(
            read["LoggingConfiguration"]["LogDestinationConfigs"],
            json!([destination]),
            "case {case:?}: the read must answer the stored destination, got {read}"
        );

        one_inspected_request(&emulator, &client_id).await;

        let keys = emulator.keys_in_bucket(bucket).await;
        assert_eq!(
            keys.len(),
            1,
            "case {case:?}: one inspected request is one delivered object, got {keys:?}"
        );
        let expected = format!(
            "{under}AWSLogs/{}/WAFLogs/{REGION}/{bucket}/",
            engine::emulator_account_id()
        );
        assert!(
            keys[0].starts_with(&expected),
            "case {case:?}: expected the object under {expected:?}, got {:?}",
            keys[0]
        );
        assert!(
            keys[0].ends_with(".log.gz"),
            "case {case:?}: expected a gzipped log file, got {:?}",
            keys[0]
        );
        let records = emulator.records_in_object(case, bucket, &keys[0]).await;
        assert_eq!(
            records.len(),
            1,
            "case {case:?}: the object must carry the record, got {records:?}"
        );
        assert_eq!(
            records[0]["webaclId"],
            json!(web_acl),
            "case {case:?}: the record must name the web ACL that decided, got {:?}",
            records[0]
        );
    }
}

/// The accepted put leaves the destination bucket's policy granting the log delivery the
/// object write over the location the files land in and the read of the bucket's ACL, beside
/// the statement the bucket's owner already wrote.
#[tokio::test]
async fn the_destination_bucket_is_left_granting_the_log_delivery() {
    let account = engine::emulator_account_id();
    for row in PREFIX_ROWS {
        let (case, named, under) = (row.case, row.named, row.under);
        let bucket = "aws-waf-logs-granted-destination";
        let destination = format!("arn:aws:s3:::{bucket}{named}");
        let emulator = Emulator::new();
        emulator.given_bucket(bucket).await;
        put_bucket_policy(&emulator, bucket, &own_policy(bucket)).await;
        let (pool_arn, _client_id) = pool_with_a_client(&emulator, bucket).await;
        let web_acl = web_acl_in_front(&emulator, bucket, &pool_arn).await;

        configure_logging(&emulator, &web_acl, &destination).await;

        let statements = bucket_policy_statements(&emulator, bucket)
            .await
            .unwrap_or_else(|| panic!("case {case:?}: the destination must carry a policy"));
        assert_eq!(
            statements.len(),
            3,
            "case {case:?}: expected the owner's statement plus the two delivery grants, got \
             {statements:?}"
        );
        assert_eq!(
            statements[0]["Sid"],
            json!(OWN_STATEMENT_SID),
            "case {case:?}: the owner's own statement must stand, got {statements:?}"
        );
        let source_arn = json!(format!("arn:aws:logs:{REGION}:{account}:*"));
        let write = delivery_grant(&statements, DELIVERY_WRITE_ACTION)
            .unwrap_or_else(|| panic!("case {case:?}: no write grant in {statements:?}"));
        assert_eq!(
            write["Resource"],
            json!(format!("arn:aws:s3:::{bucket}/{under}AWSLogs/{account}/*")),
            "case {case:?}: the write grant must cover where the files land, got {write}"
        );
        assert_eq!(
            write["Condition"],
            json!({
                "StringEquals": {
                    "s3:x-amz-acl": "bucket-owner-full-control",
                    "aws:SourceAccount": account,
                },
                "ArnLike": { "aws:SourceArn": source_arn },
            }),
            "case {case:?}: the write grant must be scoped to this account's logging, got \
             {write}"
        );
        let acl_check = delivery_grant(&statements, DELIVERY_ACL_CHECK_ACTION)
            .unwrap_or_else(|| panic!("case {case:?}: no ACL-check grant in {statements:?}"));
        assert_eq!(
            acl_check["Resource"],
            json!(format!("arn:aws:s3:::{bucket}")),
            "case {case:?}: the ACL check is made against the bucket itself, got {acl_check}"
        );
        assert_eq!(
            acl_check["Condition"],
            json!({
                "StringEquals": { "aws:SourceAccount": account },
                "ArnLike": { "aws:SourceArn": source_arn },
            }),
            "case {case:?}: the ACL-check grant must be scoped to this account's logging, got \
             {acl_check}"
        );

        // The same destination configured again grants exactly the same thing: the bucket
        // ends up with one grant per action, not a second copy of each.
        configure_logging(&emulator, &web_acl, &destination).await;
        let again = bucket_policy_statements(&emulator, bucket)
            .await
            .unwrap_or_else(|| panic!("case {case:?}: the destination must carry a policy"));
        assert_eq!(
            again, statements,
            "case {case:?}: configuring the same destination again must leave the policy as it \
             was, got {again:?}"
        );
    }
}

/// A destination of another kind leaves no bucket policy behind: the grant belongs to the
/// Amazon S3 destination, and nothing is written for a destination Amazon S3 does not own.
#[tokio::test]
async fn a_destination_of_another_kind_grants_nothing_on_a_bucket() {
    let case = "a CloudWatch Logs log group named like the bucket";
    let bucket = "aws-waf-logs-ungranted-destination";
    let emulator = Emulator::new();
    emulator.given_bucket(bucket).await;
    emulator.given_log_group(bucket).await;
    let (pool_arn, _client_id) = pool_with_a_client(&emulator, bucket).await;

    let web_acl = web_acl_in_front(&emulator, bucket, &pool_arn).await;
    configure_logging(
        &emulator,
        &web_acl,
        &format!(
            "arn:aws:logs:{REGION}:{}:log-group:{bucket}",
            engine::emulator_account_id()
        ),
    )
    .await;

    let carried = bucket_policy_statements(&emulator, bucket).await;
    assert!(
        carried.is_none(),
        "case {case:?}: expected the bucket to carry no policy, got {carried:?}"
    );

    // The group that destination names is where THAT kind's grant belongs, and it is there:
    // the rule is the destination's own service holding the delivery's authority, not Amazon
    // S3 in particular.
    let (status, described) = emulator
        .logs(
            "DescribeResourcePolicies",
            json!({
                "resourceArn": format!(
                    "arn:aws:logs:{REGION}:{}:log-group:{bucket}",
                    engine::emulator_account_id()
                ),
                "policyScope": "RESOURCE",
            }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeResourcePolicies must answer, got {status} with {described}"
    );
    let granted = described["resourcePolicies"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .filter_map(|policy| policy["policyDocument"].as_str())
        .any(|document| document.contains(DELIVERY_PRINCIPAL));
    assert!(
        granted,
        "case {case:?}: expected the destination group to carry the delivery grant, got \
         {described}"
    );
}

/// Each destination kind in one list is granted where ITS OWN service holds that authority:
/// a configuration naming a bucket and a log group leaves both carrying the delivery's grant.
#[tokio::test]
async fn every_destination_kind_of_one_configuration_is_granted_on_its_own_service() {
    let case = "a bucket and a log group in one configuration";
    let bucket = "aws-waf-logs-two-kinds-bucket";
    let group = "aws-waf-logs-two-kinds-group";
    let account = engine::emulator_account_id();
    let emulator = Emulator::new();
    emulator.given_bucket(bucket).await;
    emulator.given_log_group(group).await;
    let (pool_arn, _client_id) = pool_with_a_client(&emulator, bucket).await;
    let web_acl = web_acl_in_front(&emulator, bucket, &pool_arn).await;

    emulator
        .waf_ok(
            "PutLoggingConfiguration",
            json!({
                "LoggingConfiguration": {
                    "ResourceArn": web_acl,
                    "LogDestinationConfigs": [
                        format!("arn:aws:s3:::{bucket}/shared"),
                        format!("arn:aws:logs:{REGION}:{account}:log-group:{group}"),
                    ],
                }
            }),
        )
        .await;

    let statements = bucket_policy_statements(&emulator, bucket)
        .await
        .unwrap_or_else(|| panic!("case {case:?}: the bucket must carry a policy"));
    let write = delivery_grant(&statements, DELIVERY_WRITE_ACTION)
        .unwrap_or_else(|| panic!("case {case:?}: no write grant in {statements:?}"));
    assert_eq!(
        write["Resource"],
        json!(format!("arn:aws:s3:::{bucket}/shared/AWSLogs/{account}/*")),
        "case {case:?}: the bucket must be granted where its files land, got {write}"
    );
    let (_status, described) = emulator
        .logs(
            "DescribeResourcePolicies",
            json!({
                "resourceArn": format!("arn:aws:logs:{REGION}:{account}:log-group:{group}"),
                "policyScope": "RESOURCE",
            }),
        )
        .await;
    let granted = described["resourcePolicies"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .filter_map(|policy| policy["policyDocument"].as_str())
        .any(|document| document.contains(DELIVERY_PRINCIPAL));
    assert!(
        granted,
        "case {case:?}: expected the group to carry the delivery grant too, got {described}"
    );
}
