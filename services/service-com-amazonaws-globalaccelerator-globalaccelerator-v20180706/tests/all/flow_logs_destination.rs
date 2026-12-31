// SPDX-License-Identifier: CC0-1.0

//! The Amazon S3 destination an accelerator's FLOW LOGS are published to, end to end over the
//! wire: whether the destination has to be there, and what the bucket is left carrying once it
//! is accepted.
//!
//! "The bucket must exist and have a bucket policy that grants Global Accelerator permission to
//! write to the bucket" (`UpdateAcceleratorAttributes$FlowLogsS3Bucket`), so two things follow
//! from one rule, both about a resource ANOTHER service owns:
//!
//! * a destination the object store answers it holds nothing under is refused at the API
//!   boundary and nothing about it is stored;
//! * an accepted destination is left carrying the log delivery's own two statements — the write
//!   of the objects the records land in, under the prefix the attributes name, and the read of
//!   the bucket's ACL — beside whatever its owner already wrote.
//!
//! Both are asserted over a SET of inputs: the prefix the records are keyed under (including
//! the slash the model's own doc calls out, which doubles the separator in the layout), the
//! Region the destination bucket lives in, and the accelerator's API family — a standard
//! accelerator and a custom routing one carry the same three flow-log members, so the rule
//! holds for both.
//!
//! Global Accelerator and Amazon S3 are mounted on ONE shared engine here, so the destination is
//! read back through Amazon S3's own operations: a grant that was never written cannot pass.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::accelerator_lifecycle::{arn_of, call, create_accelerator, error_code, ok};
use super::input_refusals::error_message;

/// The service principal a vended-logs delivery into Amazon S3 is made by — the identity the
/// destination bucket's policy has to grant. Spelled out here rather than read from the
/// service's own constant, so this suite pins the grant and not merely its reuse.
const DELIVERY_PRINCIPAL: &str = "delivery.logs.amazonaws.com";

/// The action the delivered objects are written with.
const DELIVERY_WRITE_ACTION: &str = "s3:PutObject";

/// The action the delivery reads the destination bucket's ACL with, before it writes.
const DELIVERY_ACL_CHECK_ACTION: &str = "s3:GetBucketAcl";

/// The canned ACL the delivered objects have to be written with, which is what bounds the
/// write grant.
const BUCKET_OWNER_FULL_CONTROL: &str = "bucket-owner-full-control";

/// The whole sentence a destination the object store holds nothing under is refused with:
/// fixed text, with no part of the request in it.
const DESTINATION_UNUSABLE_MESSAGE: &str =
    "Looks like your S3 bucket has some permissions issue or does not exist.";

/// The `Sid` the bucket owner's own statement carries, so a policy read back names which
/// statement is whose.
const OWN_STATEMENT_SID: &str = "OwnerReadsTagging";

/// An emulator holding both this service and the account's object store on ONE engine, with
/// signature checking off (these tests are about behaviour, not SigV4).
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_globalaccelerator_globalaccelerator_v20180706::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        engine,
    ));
    router
}

/// One request to the emulator's Amazon S3 front door, as `(status, body)`.
///
/// `host` is the endpoint the call is addressed to, which is what decides WHICH Region's
/// endpoint it reached: a bucket is served at the endpoint of the Region it lives in.
async fn s3(
    router: &MultiServiceRouter,
    host: &str,
    method: &str,
    path: &str,
    body: &str,
) -> (u16, Vec<u8>) {
    let region = host
        .strip_prefix("s3.")
        .and_then(|rest| rest.strip_suffix(".amazonaws.com"))
        .unwrap_or("us-east-1");
    let request = http::Request::builder()
        .method(method)
        .uri(format!("https://{host}{path}"))
        .header("host", host)
        .header("content-type", "application/json")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{region}/s3/aws4_request, \
                 SignedHeaders=host, Signature=0"
            ),
        )
        .body(bytes::Bytes::from(body.to_string()))
        .expect("build the Amazon S3 request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    (status, response.into_body().to_vec())
}

/// The host Amazon S3's endpoint for `region` is served at.
fn s3_host(region: &str) -> String {
    format!("s3.{region}.amazonaws.com")
}

/// `PUT /<bucket>` — `CreateBucket` in `region`, which is where the bucket then lives.
async fn create_bucket(router: &MultiServiceRouter, region: &str, bucket: &str) {
    // The Region a bucket is created in is the one its own endpoint serves it at; `us-east-1`
    // takes no location constraint at all ("buckets in Region us-east-1 have a LocationConstraint
    // of null", `GetBucketLocation`).
    let body = if region == "us-east-1" {
        String::new()
    } else {
        format!(
            "<CreateBucketConfiguration xmlns=\"http://s3.amazonaws.com/doc/2006-03-01/\">\
             <LocationConstraint>{region}</LocationConstraint></CreateBucketConfiguration>"
        )
    };
    let (status, answered) = s3(
        router,
        &s3_host(region),
        "PUT",
        &format!("/{bucket}"),
        &body,
    )
    .await;
    assert_eq!(
        status,
        200,
        "setup CreateBucket({bucket}) in {region}: expected HTTP 200, got {status} with {:?}",
        String::from_utf8_lossy(&answered)
    );
}

/// `HEAD /<bucket>` — `HeadBucket`, as the status alone: 404 is the object store answering it
/// holds no bucket of that name.
async fn head_bucket(router: &MultiServiceRouter, bucket: &str) -> u16 {
    s3(router, "s3.amazonaws.com", "HEAD", &format!("/{bucket}"), "")
        .await
        .0
}

/// The policy the bucket's owner put on it before any flow log named it: one statement of the
/// account's own, which the delivery's grants are added BESIDE.
fn own_policy(bucket: &str) -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Sid": OWN_STATEMENT_SID,
            "Effect": "Allow",
            "Principal": { "AWS": format!("arn:aws:iam::{}:root", engine::emulator_account_id()) },
            "Action": "s3:GetBucketTagging",
            "Resource": format!("arn:aws:s3:::{bucket}"),
        }],
    })
    .to_string()
}

/// `PUT /<bucket>?policy` — `PutBucketPolicy`, the document put as the bucket's owner would.
async fn put_bucket_policy(router: &MultiServiceRouter, region: &str, bucket: &str, document: &str) {
    let (status, answered) = s3(
        router,
        &s3_host(region),
        "PUT",
        &format!("/{bucket}?policy"),
        document,
    )
    .await;
    assert_eq!(
        status,
        204,
        "setup PutBucketPolicy({bucket}): expected HTTP 204, got {status} with {:?}",
        String::from_utf8_lossy(&answered)
    );
}

/// The statements the policy of `bucket` holds, through Amazon S3's own `GetBucketPolicy` —
/// `None` for a bucket that carries no policy at all.
async fn bucket_policy_statements(
    router: &MultiServiceRouter,
    region: &str,
    bucket: &str,
) -> Option<Vec<Value>> {
    let (status, body) = s3(
        router,
        &s3_host(region),
        "GET",
        &format!("/{bucket}?policy"),
        "",
    )
    .await;
    if status != 200 {
        return None;
    }
    let document: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
    Some(document["Statement"].as_array().cloned().unwrap_or_default())
}

/// The statements of a policy that ALLOW the delivery principal anything — the grants the
/// delivery's own write leaves, and nothing else.
fn delivery_statements(statements: &[Value]) -> Vec<Value> {
    statements
        .iter()
        .filter(|statement| {
            statement["Effect"] == json!("Allow")
                && statement["Principal"]["Service"] == json!(DELIVERY_PRINCIPAL)
        })
        .cloned()
        .collect()
}

/// The statement of `statements` that allows the delivery principal `action`.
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

/// `UpdateAcceleratorAttributes` turning flow logs on toward `bucket` under `prefix`.
async fn enable_flow_logs(
    router: &MultiServiceRouter,
    accelerator_arn: &str,
    bucket: &str,
    prefix: &str,
) -> (u16, Value) {
    call(
        router,
        "UpdateAcceleratorAttributes",
        json!({
            "AcceleratorArn": accelerator_arn,
            "FlowLogsEnabled": true,
            "FlowLogsS3Bucket": bucket,
            "FlowLogsS3Prefix": prefix,
        }),
    )
    .await
}

/// The attributes `DescribeAcceleratorAttributes` reports for `accelerator_arn`.
async fn described_attributes(router: &MultiServiceRouter, accelerator_arn: &str) -> Value {
    ok(
        router,
        "DescribeAcceleratorAttributes",
        json!({ "AcceleratorArn": accelerator_arn }),
    )
    .await["AcceleratorAttributes"]
        .clone()
}

/// One destination form the rule is asserted over: where the bucket lives and what the records
/// are keyed under inside it.
struct DestinationRow {
    case: &'static str,
    /// The Region the destination bucket is created in — the grant is about the BUCKET, which
    /// Amazon S3 serves at that Region's endpoint alone.
    region: &'static str,
    bucket: &'static str,
    /// `FlowLogsS3Prefix`, as the request carries it.
    prefix: &'static str,
    /// The key prefix the delivered objects then sit under, the separator included: exactly one
    /// separator sits between the prefix and the segment below it, so a prefix that already
    /// ends in one supplies its own.
    under: &'static str,
}

/// Every destination form below, differing along what the rule generalises over: the depth and
/// the form of the prefix, and the Region the bucket lives in.
const DESTINATION_ROWS: &[DestinationRow] = &[
    DestinationRow {
        case: "one prefix segment",
        region: "us-east-1",
        bucket: "ga-flow-logs-edge",
        prefix: "edge-flows",
        under: "edge-flows/",
    },
    DestinationRow {
        case: "a nested prefix",
        region: "us-east-1",
        bucket: "ga-flow-logs-nested",
        prefix: "team/edge",
        under: "team/edge/",
    },
    DestinationRow {
        case: "a prefix written with its trailing separator, which names the same place",
        region: "us-east-1",
        bucket: "ga-flow-logs-trailing",
        prefix: "edge-flows/",
        under: "edge-flows/",
    },
    DestinationRow {
        // "If you specify slash (/) for the S3 bucket prefix, the log file bucket folder
        // structure will include a double slash (//)"
        // (`UpdateAcceleratorAttributes$FlowLogsS3Prefix`).
        case: "the separator alone, which doubles the separator in the layout",
        region: "us-east-1",
        bucket: "ga-flow-logs-slash",
        prefix: "/",
        under: "/",
    },
    DestinationRow {
        case: "a bucket living in another Region than the one this API is served in",
        region: "eu-west-1",
        bucket: "ga-flow-logs-elsewhere",
        prefix: "edge-flows",
        under: "edge-flows/",
    },
];

/// RULE: turning flow logs on toward a bucket the account holds leaves that bucket's own policy
/// granting the log delivery the write of the objects the records land in — under the prefix the
/// attributes name — and the read of the bucket's ACL, beside every statement the owner already
/// wrote.
#[tokio::test]
async fn an_accepted_destination_is_left_granting_the_log_delivery() {
    let account = engine::emulator_account_id();
    for row in DESTINATION_ROWS {
        let (case, region, bucket, prefix, under) =
            (row.case, row.region, row.bucket, row.prefix, row.under);
        let router = emulator();
        create_bucket(&router, region, bucket).await;
        put_bucket_policy(&router, region, bucket, &own_policy(bucket)).await;
        let arn = arn_of(&create_accelerator(&router, "flow-logs-granted", case).await);

        let (status, body) = enable_flow_logs(&router, &arn, bucket, prefix).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the enable to be accepted, got {status} with {body}"
        );

        let statements = bucket_policy_statements(&router, region, bucket)
            .await
            .unwrap_or_else(|| panic!("case {case:?}: the destination must carry a policy"));
        assert_eq!(
            statements.first().map(|statement| statement["Sid"].clone()),
            Some(json!(OWN_STATEMENT_SID)),
            "case {case:?}: the owner's own statement must stand, got {statements:?}"
        );
        let delivery = delivery_statements(&statements);
        assert_eq!(
            delivery.len(),
            2,
            "case {case:?}: expected exactly the two delivery grants, got {delivery:?}"
        );
        let write = delivery_grant(&statements, DELIVERY_WRITE_ACTION)
            .unwrap_or_else(|| panic!("case {case:?}: no write grant in {statements:?}"));
        assert_eq!(
            write["Resource"],
            json!(format!(
                "arn:aws:s3:::{bucket}/{under}AWSLogs/{account}/*"
            )),
            "case {case:?}: the write grant must cover where the records land, got {write}"
        );
        assert_eq!(
            write["Condition"],
            json!({ "StringEquals": { "s3:x-amz-acl": BUCKET_OWNER_FULL_CONTROL } }),
            "case {case:?}: the write grant must require the bucket owner's ACL, got {write}"
        );
        let acl_check = delivery_grant(&statements, DELIVERY_ACL_CHECK_ACTION)
            .unwrap_or_else(|| panic!("case {case:?}: no ACL-check grant in {statements:?}"));
        assert_eq!(
            acl_check["Resource"],
            json!(format!("arn:aws:s3:::{bucket}")),
            "case {case:?}: the ACL check is made against the bucket itself, got {acl_check}"
        );

        // Turning them on again over the same destination grants exactly the same thing: one
        // grant per action, not a second copy of each.
        let (status, body) = enable_flow_logs(&router, &arn, bucket, prefix).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the repeated enable to be accepted, got {status} with {body}"
        );
        let again = bucket_policy_statements(&router, region, bucket)
            .await
            .unwrap_or_else(|| panic!("case {case:?}: the destination must carry a policy"));
        assert_eq!(
            again, statements,
            "case {case:?}: a repeated enable must leave the policy as it was, got {again:?}"
        );
    }
}

/// RULE: a destination the object store answers it holds nothing under is refused — HTTP 400,
/// `InvalidArgumentException`, the fixed sentence — and nothing of it is stored: the attributes
/// still report flow logs off with no destination, and the bucket does not come into existence.
#[tokio::test]
async fn a_destination_the_object_store_does_not_hold_is_refused() {
    let router = emulator();
    // One bucket the account DOES hold, so the refusals below are about the destination rather
    // than about an emulator with no object store to ask.
    create_bucket(&router, "us-east-1", "ga-flow-logs-held").await;

    // Rows differing in the name the destination gives: a name never created, one differing
    // from a held bucket by a character, and one that merely looks like a path into it.
    let rows = [
        ("a name never created", "ga-flow-logs-absent"),
        ("a name one character off a held bucket", "ga-flow-logs-hel"),
        ("a held bucket's name with a suffix", "ga-flow-logs-held-2"),
    ];
    for (index, (case, bucket)) in rows.into_iter().enumerate() {
        let arn = arn_of(
            &create_accelerator(
                &router,
                &format!("flow-logs-absent-{index}"),
                &format!("tok-absent-{index}"),
            )
            .await,
        );

        let (status, body) = enable_flow_logs(&router, &arn, bucket, "edge-flows").await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, "InvalidArgumentException"),
            "case {case:?}: expected the destination to be refused, got {status} with {body}"
        );
        let message = error_message(&body);
        assert_eq!(
            message, DESTINATION_UNUSABLE_MESSAGE,
            "case {case:?}: expected the refusal to read {DESTINATION_UNUSABLE_MESSAGE:?}, got \
             {message:?}"
        );

        let reported = described_attributes(&router, &arn).await;
        assert_eq!(
            reported,
            json!({ "FlowLogsEnabled": false }),
            "case {case:?}: the refused update must store nothing, got {reported}"
        );
        let head = head_bucket(&router, bucket).await;
        assert_eq!(
            head, 404,
            "case {case:?}: the refused destination must not come into existence, got {head}"
        );
    }

    // The control: the same call toward the bucket the account holds is accepted, so what the
    // rows above assert is the destination's absence and nothing else.
    let arn = arn_of(&create_accelerator(&router, "flow-logs-held", "tok-held").await);
    let (status, body) = enable_flow_logs(&router, &arn, "ga-flow-logs-held", "edge-flows").await;
    assert_eq!(
        status, 200,
        "case {:?}: expected the held bucket to be accepted, got {status} with {body}",
        "a bucket the account holds"
    );

    // ... and a name no Amazon S3 bucket can carry names no bucket to hold the records either,
    // so it is refused by the same sentence: the characters a bucket name may hold are Amazon
    // S3's own grammar (`service_common::s3_bucket_name`), not something this service invents.
    let malformed = [
        ("an uppercase name", "GA-Flow-Logs"),
        ("a name holding an underscore", "ga_flow_logs"),
        ("a name shorter than three characters", "ga"),
    ];
    for (index, (case, named)) in malformed.into_iter().enumerate() {
        let arn = arn_of(
            &create_accelerator(
                &router,
                &format!("flow-logs-malformed-{index}"),
                &format!("tok-malformed-{index}"),
            )
            .await,
        );
        let (status, body) = enable_flow_logs(&router, &arn, named, "edge-flows").await;
        assert_eq!(
            (status, error_code(&body).as_str(), error_message(&body)),
            (
                400,
                "InvalidArgumentException",
                DESTINATION_UNUSABLE_MESSAGE.to_string()
            ),
            "case {case:?}: expected the destination to be refused, got {status} with {body}"
        );
        let reported = described_attributes(&router, &arn).await;
        assert_eq!(
            reported,
            json!({ "FlowLogsEnabled": false }),
            "case {case:?}: the refused update must store nothing, got {reported}"
        );
    }
}

/// RULE: a CUSTOM ROUTING accelerator's flow-log destination follows the same rule as a standard
/// accelerator's — the two carry the same three flow-log members, so an absent destination is
/// refused the same way and an accepted one is granted on the same way.
#[tokio::test]
async fn a_custom_routing_accelerators_destination_follows_the_same_rule() {
    let account = engine::emulator_account_id();
    let router = emulator();
    let bucket = "ga-flow-logs-custom-routing";
    create_bucket(&router, "us-east-1", bucket).await;

    let arn = arn_of(
        &ok(
            &router,
            "CreateCustomRoutingAccelerator",
            json!({ "Name": "flow-logs-cra", "IdempotencyToken": "tok-cra" }),
        )
        .await["Accelerator"],
    );

    // The absent destination first: refused, and nothing stored.
    let (status, body) = call(
        &router,
        "UpdateCustomRoutingAcceleratorAttributes",
        json!({
            "AcceleratorArn": arn,
            "FlowLogsEnabled": true,
            "FlowLogsS3Bucket": "ga-flow-logs-cra-absent",
            "FlowLogsS3Prefix": "edge-flows",
        }),
    )
    .await;
    assert_eq!(
        (status, error_code(&body).as_str(), error_message(&body)),
        (
            400,
            "InvalidArgumentException",
            DESTINATION_UNUSABLE_MESSAGE.to_string()
        ),
        "an absent destination must be refused, got {status} with {body}"
    );

    // ... and the held one is accepted and granted on.
    let (status, body) = call(
        &router,
        "UpdateCustomRoutingAcceleratorAttributes",
        json!({
            "AcceleratorArn": arn,
            "FlowLogsEnabled": true,
            "FlowLogsS3Bucket": bucket,
            "FlowLogsS3Prefix": "cra-flows",
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "the held destination must be accepted, got {status} with {body}"
    );
    let statements = bucket_policy_statements(&router, "us-east-1", bucket)
        .await
        .expect("the destination must carry a policy");
    let write = delivery_grant(&statements, DELIVERY_WRITE_ACTION)
        .unwrap_or_else(|| panic!("no write grant in {statements:?}"));
    assert_eq!(
        write["Resource"],
        json!(format!(
            "arn:aws:s3:::{bucket}/cra-flows/AWSLogs/{account}/*"
        )),
        "the write grant must cover where the records land, got {write}"
    );
    assert_eq!(
        delivery_statements(&statements).len(),
        2,
        "expected exactly the two delivery grants, got {statements:?}"
    );
}

/// RULE: a configuration that publishes nothing asks nothing of the object store and grants
/// nothing on it — flow logs left off name no destination to resolve, whatever bucket the
/// attributes carry.
#[tokio::test]
async fn a_destination_stored_while_flow_logs_are_off_grants_nothing() {
    let router = emulator();
    let bucket = "ga-flow-logs-still-off";
    create_bucket(&router, "us-east-1", bucket).await;
    let arn = arn_of(&create_accelerator(&router, "flow-logs-off", "tok-off").await);

    // Rows: each leaves flow logs OFF while naming a destination — including one naming a
    // bucket the account does not hold, which is not resolved because nothing publishes to it.
    let rows = [
        ("a held bucket, flow logs off", bucket),
        ("an absent bucket, flow logs off", "ga-flow-logs-off-absent"),
    ];
    for (case, named) in rows {
        let (status, body) = call(
            &router,
            "UpdateAcceleratorAttributes",
            json!({
                "AcceleratorArn": arn,
                "FlowLogsEnabled": false,
                "FlowLogsS3Bucket": named,
                "FlowLogsS3Prefix": "edge-flows",
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected storing a destination while off to be accepted, got {status} \
             with {body}"
        );
        let carried = bucket_policy_statements(&router, "us-east-1", bucket).await;
        assert!(
            carried.is_none(),
            "case {case:?}: expected the bucket to carry no policy at all, got {carried:?}"
        );
    }
}
