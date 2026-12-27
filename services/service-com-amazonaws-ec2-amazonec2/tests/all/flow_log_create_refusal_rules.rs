// SPDX-License-Identifier: CC0-1.0

//! What `CreateFlowLogs` REFUSES before it turns logging on, and how each refusal is worded.
//!
//! Four rules, each asserted over a SET of inputs rather than on one request:
//!
//! 1. `TrafficType` IS REQUIRED BY THE RESOURCE TYPE, NOT BY THE MEMBER: "this parameter is not
//!    supported for transit gateway resource types. It is required for the other resource types"
//!    (`CreateFlowLogsRequest$TrafficType`), and the member is not `@required` on the request
//!    shape — so a request that leaves it out under a resource type that requires it is a pair of
//!    members that cannot be honoured together (`InvalidParameter`, naming that cross-member
//!    rule) rather than a request missing a parameter of its own.
//! 2. THE AGGREGATION-INTERVAL REFUSAL STATES WHAT WITHHELD IT: "the possible values are 60
//!    seconds (1 minute) or 600 seconds (10 minutes). This parameter must be 60 seconds for
//!    transit gateway resource types" (`$MaxAggregationInterval`) are two clauses, so a value
//!    outside the documented pair and a value the RESOURCE TYPE does not admit are refused in
//!    their own sentences.
//! 3. A DESTINATION UNDER THE DELIVERY SERVICE'S OWN KEY PREFIX IS REFUSED: "note that you can't
//!    use `AWSLogs` as a subfolder name" (`$LogDestination`) — the segment every delivered object
//!    sits under — reported the partial-success way this operation reports a flow log it could
//!    not create.
//! 4. A DESTINATION WHOSE OWN POLICY REFUSES THE DELIVERY'S WRITE IS REFUSED THE SAME WAY: the
//!    records are written by the log delivery service, so a bucket whose policy denies that
//!    service the object write takes none of them, and logging is not turned on towards it.
//!
//! The rows differ along what each rule generalises over: the resource type, the interval, the
//! place the reserved segment sits in the destination's subfolder, and what the destination
//! bucket's policy says about the delivery. No row is the specification.
//!
//! EC2 and Amazon S3 are mounted on ONE shared engine, exactly as the assembled emulator mounts
//! them, because a destination bucket and the policy on it are resources of that other service.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element, elements};

/// The Region this suite signs for, which is where an Amazon S3 `CreateBucket` with no
/// `CreateBucketConfiguration` places a bucket.
const REGION: &str = "us-east-1";

/// The service principal AWS delivers a flow log's records as — the identity a destination
/// bucket's policy decides about. Written out here rather than read from the crate so the suite
/// cannot drift from the implementation's own spelling.
const LOG_DELIVERY_PRINCIPAL: &str = "delivery.logs.amazonaws.com";

/// The key segment every delivered flow log object sits under, which no destination may name.
const DELIVERED_SEGMENT: &str = "AWSLogs";

/// The error code EC2 answers a request whose own members cannot be honoured together.
const INVALID_PARAMETER: &str = "InvalidParameter";

/// The `error.code` every per-resource flow-log failure carries.
const UNSUCCESSFUL_CODE: &str = "400";

/// One `(key, value)` request parameter.
fn p(key: &str, value: impl Into<String>) -> (String, String) {
    (key.to_string(), value.into())
}

/// EC2 and Amazon S3 over ONE shared engine.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // Signature verification is the emulator's own concern and is exercised elsewhere;
        // these cases are about these services' behaviour.
        router.set_request_authentication(false);
        router.register_service(ec2::EmulatedService::new(Arc::clone(&engine)));
        router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
            engine,
        ));
        Self { router }
    }

    /// The SigV4 `Authorization` header of a request signed for `service`, which is how the
    /// router picks the service a request belongs to.
    fn authorization(service: &str) -> String {
        format!(
            "AWS4-HMAC-SHA256 Credential=AKIDTESTEC2/20260101/{REGION}/{service}/\
             aws4_request, SignedHeaders=host;x-amz-date, Signature=00"
        )
    }

    /// One of EC2's own ec2Query actions.
    async fn ec2_call(&self, action: &str, params: &[(String, String)]) -> (u16, String) {
        call(&self.router, REGION, action, params).await
    }

    /// One VPC of the account, through EC2's own `CreateVpc`.
    async fn given_vpc(&self, cidr_block: &str) -> String {
        let (status, body) = self
            .ec2_call("CreateVpc", &[p("CidrBlock", cidr_block)])
            .await;
        assert_eq!(
            status, 200,
            "CreateVpc({cidr_block}) must answer 200, got {status} with body {body}"
        );
        element(&body, "vpcId")
            .unwrap_or_else(|| panic!("CreateVpc({cidr_block}) reported no vpcId in {body}"))
    }

    /// One bucket, through Amazon S3's own wire.
    async fn given_bucket(&self, name: &str) {
        let request = http::Request::builder()
            .method("PUT")
            .uri(format!("/{name}"))
            .header("host", format!("s3.{REGION}.amazonaws.com"))
            .header("authorization", Self::authorization("s3"))
            .body(Bytes::new())
            .expect("the test request is well formed");
        let (status, payload) = self.dispatch(request).await;
        assert_eq!(
            status, 200,
            "CreateBucket({name}) must succeed, got {status} with {payload}"
        );
    }

    /// Attach `policy` to `name` through Amazon S3's own `PutBucketPolicy`.
    async fn given_bucket_policy(&self, name: &str, policy: &Value) {
        let request = http::Request::builder()
            .method("PUT")
            .uri(format!("/{name}?policy"))
            .header("host", format!("s3.{REGION}.amazonaws.com"))
            .header("authorization", Self::authorization("s3"))
            .body(Bytes::from(policy.to_string()))
            .expect("the test request is well formed");
        let (status, payload) = self.dispatch(request).await;
        assert_eq!(
            status, 204,
            "PutBucketPolicy({name}) must succeed, got {status} with {payload}"
        );
    }

    async fn dispatch(&self, request: http::Request<Bytes>) -> (u16, Value) {
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let body = response.into_body();
        let parsed = if body.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&body)
                .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&body).to_string()))
        };
        (status, parsed)
    }
}

/// The members a create carries for a CloudWatch Logs destination, which is the destination
/// type with nothing of its own to resolve — so a refusal of these rows is about the member the
/// row varies and nothing else.
fn group_params(resource_type: &str, resource_id: &str) -> Vec<(String, String)> {
    vec![
        p("ResourceType", resource_type),
        p("ResourceId.1", resource_id),
        p("LogGroupName", "flow-log-refusal-rules"),
        p(
            "DeliverLogsPermissionArn",
            "arn:aws:iam::000000000000:role/flow-logs",
        ),
    ]
}

/// A well-formed id of the resource kind `resource_type` names, which is what the member rules
/// below are asked of: they are facts of the REQUEST, settled before the store is reached, so no
/// row has to hold the resource itself.
fn resource_id_of(resource_type: &str) -> &'static str {
    match resource_type {
        "VPC" => "vpc-0123456789abcdef0",
        "Subnet" => "subnet-0123456789abcdef0",
        "NetworkInterface" => "eni-0123456789abcdef0",
        "TransitGatewayAttachment" => "tgw-attach-0123456789abcdef0",
        _ => "tgw-0123456789abcdef0",
    }
}

/// RULE 1: `TrafficType` is required by the RESOURCE TYPE, so a request that omits it under one
/// of the types that require it is refused as the member pair it is — `InvalidParameter`, in the
/// sentence that states which resource types require the parameter — and a transit gateway
/// resource type, which does not take the member at all, is not refused for it.
#[tokio::test]
async fn omitting_the_traffic_type_is_refused_as_the_cross_member_rule_it_breaks() {
    let emulator = Emulator::new();
    let expected = "traffic-type is required when the resource-type is VPC, Subnet or \
                    NetworkInterface";
    // (case, the resource type, whether omitting TrafficType is refused for that rule)
    let rows: [(&str, &str, bool); 5] = [
        ("a VPC", "VPC", true),
        ("a subnet", "Subnet", true),
        ("a network interface", "NetworkInterface", true),
        ("a transit gateway", "TransitGateway", false),
        (
            "a transit gateway attachment",
            "TransitGatewayAttachment",
            false,
        ),
    ];
    for (case, resource_type, refused) in rows {
        let params = group_params(resource_type, resource_id_of(resource_type));
        let (status, body) = emulator.ec2_call("CreateFlowLogs", &params).await;
        let message = element(&body, "Message").unwrap_or_default();
        let code = element(&body, "Code").unwrap_or_default();
        if refused {
            assert_eq!(
                (status, code.as_str(), message.as_str()),
                (400, INVALID_PARAMETER, expected),
                "case {case:?}: expected 400 {INVALID_PARAMETER} {expected:?}, got {status} \
                 with body {body}"
            );
        } else {
            assert_ne!(
                message.as_str(),
                expected,
                "case {case:?}: a resource type that does not take TrafficType must not be \
                 refused for it, got {body}"
            );
        }
    }
}

/// RULE 2: the aggregation-interval refusal states the clause that withheld the interval — the
/// value being outside the documented pair, or the resource type admitting only one of them.
#[tokio::test]
async fn the_aggregation_interval_refusal_states_the_clause_that_withheld_it() {
    let emulator = Emulator::new();
    let outside_the_pair = "Invalid Flow Log Max Aggregation Interval.";
    let not_for_the_resource_type =
        "max-aggregation-interval other than 60 sec / 1 min is not supported when the \
         resource-type is TransitGateway or TransitGatewayAttachment";
    // (case, the resource type, the interval the request asks for, the sentence it is refused
    // with — `None` for an interval that resource type admits)
    let rows: [(&str, &str, &str, Option<&str>); 8] = [
        ("a VPC at the documented default", "VPC", "600", None),
        ("a VPC at the shorter interval", "VPC", "60", None),
        (
            "a VPC at an interval outside the pair",
            "VPC",
            "300",
            Some(outside_the_pair),
        ),
        ("a VPC at no interval at all", "VPC", "0", Some(outside_the_pair)),
        (
            "a transit gateway at the ten-minute interval",
            "TransitGateway",
            "600",
            Some(not_for_the_resource_type),
        ),
        (
            "a transit gateway attachment at the ten-minute interval",
            "TransitGatewayAttachment",
            "600",
            Some(not_for_the_resource_type),
        ),
        (
            "a transit gateway at an interval outside the pair",
            "TransitGateway",
            "300",
            Some(outside_the_pair),
        ),
        (
            "a transit gateway at the one interval it admits",
            "TransitGateway",
            "60",
            None,
        ),
    ];
    for (case, resource_type, interval, expected) in rows {
        let mut params = group_params(resource_type, resource_id_of(resource_type));
        if !resource_type.starts_with("TransitGateway") {
            params.push(p("TrafficType", "ALL"));
        }
        params.push(p("MaxAggregationInterval", interval));
        let (_, body) = emulator.ec2_call("CreateFlowLogs", &params).await;
        let message = element(&body, "Message").unwrap_or_default();
        match expected {
            Some(expected) => assert_eq!(
                message.as_str(),
                expected,
                "case {case:?}: expected the refusal {expected:?}, got {body}"
            ),
            // An interval the resource type admits is not refused for its interval; the row
            // still fails later, on the resource the store does not hold, which is another
            // rule's refusal.
            None => {
                assert!(
                    message != outside_the_pair && message != not_for_the_resource_type,
                    "case {case:?}: an admitted interval must not be refused for it, got {body}"
                );
            }
        }
    }
}

/// The destination ARN of a bucket and an optional subfolder under it.
fn destination(bucket: &str, subfolder: &str) -> String {
    if subfolder.is_empty() {
        format!("arn:aws:s3:::{bucket}")
    } else {
        format!("arn:aws:s3:::{bucket}/{subfolder}")
    }
}

/// The flow log ids a `CreateFlowLogs` answer reports it created: the items of its
/// `flowLogIdSet`, which are the only elements of that answer carrying a flow log id.
fn created_ids(body: &str) -> Vec<String> {
    elements(body, "item")
        .into_iter()
        .filter(|item| item.starts_with("fl-"))
        .collect()
}

/// The members a create carries for an Amazon S3 destination.
fn s3_params(vpc_id: &str, log_destination: &str) -> Vec<(String, String)> {
    vec![
        p("ResourceType", "VPC"),
        p("ResourceId.1", vpc_id),
        p("TrafficType", "ALL"),
        p("LogDestinationType", "s3"),
        p("LogDestination", log_destination),
    ]
}

/// RULE 3: a destination whose subfolder names the segment the delivery writes under is refused
/// — wherever in the subfolder that segment sits — and reported per monitored resource, with no
/// flow log created; every other subfolder is accepted.
#[tokio::test]
async fn a_destination_under_the_delivery_services_own_segment_is_refused_per_resource() {
    let emulator = Emulator::new();
    let bucket = "flow-log-reserved-subfolder";
    emulator.given_bucket(bucket).await;
    let vpc_id = emulator.given_vpc("10.31.0.0/16").await;
    let expected = "AWSLogs is not allowed as a subfolder name in log-destination";
    // (case, the subfolder of the destination ARN, whether the create is refused for it)
    let rows: [(&str, &str, bool); 7] = [
        ("the segment itself", DELIVERED_SEGMENT, true),
        ("the segment with a trailing separator", "AWSLogs/", true),
        ("a subfolder under the segment", "AWSLogs/vpc", true),
        ("the segment under a subfolder of its own", "edge/AWSLogs", true),
        ("the segment between two subfolders", "edge/AWSLogs/vpc", true),
        // The segment the delivery writes is spelled ONE way, so a subfolder that is not it is
        // a subfolder like any other.
        ("the same name in lower case", "awslogs", false),
        ("a subfolder of the caller's own", "edge-traffic", false),
    ];
    for (case, subfolder, refused) in rows {
        let params = s3_params(&vpc_id, &destination(bucket, subfolder));
        let (status, body) = emulator.ec2_call("CreateFlowLogs", &params).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the partial-success envelope, got {status} with {body}"
        );
        let created = created_ids(&body);
        let messages = elements(&body, "message");
        let codes = elements(&body, "code");
        if refused {
            assert_eq!(
                (created.as_slice(), messages.as_slice(), codes.as_slice()),
                (
                    [].as_slice(),
                    [expected.to_string()].as_slice(),
                    [UNSUCCESSFUL_CODE.to_string()].as_slice(),
                ),
                "case {case:?}: expected no flow log and one {expected:?} failure, got {body}"
            );
            assert_eq!(
                elements(&body, "resourceId"),
                vec![vpc_id.clone()],
                "case {case:?}: the failure must name the monitored resource, got {body}"
            );
        } else {
            assert!(
                messages.is_empty() && created.len() == 1,
                "case {case:?}: a subfolder of the caller's own must be accepted, got {body}"
            );
        }
    }
}

/// A bucket policy with one statement about the log delivery service's object write.
fn delivery_policy(effect: &str, bucket: &str) -> Value {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Sid": "TheOwnersOwnStatement",
            "Effect": effect,
            "Principal": { "Service": LOG_DELIVERY_PRINCIPAL },
            "Action": "s3:PutObject",
            "Resource": format!("arn:aws:s3:::{bucket}/*"),
        }],
    })
}

/// RULE 4: a destination bucket whose own policy REFUSES the delivery's write takes none of the
/// records, so logging is not turned on towards it: the create reports no flow log and one
/// per-resource failure naming the bucket. A policy that permits that write, one that says
/// nothing about it, and one whose refusal is conditioned on something the delivery's own write
/// satisfies are all accepted.
#[tokio::test]
async fn a_destination_whose_policy_refuses_the_delivery_write_is_refused_per_resource() {
    let emulator = Emulator::new();
    let vpc_id = emulator.given_vpc("10.32.0.0/16").await;
    // (case, the bucket, the policy it carries, whether the create is refused)
    let rows: [(&str, &str, Option<Value>, bool); 5] = [
        (
            "a policy denying the delivery the object write",
            "flow-log-denied-delivery",
            Some(delivery_policy("Deny", "flow-log-denied-delivery")),
            true,
        ),
        (
            "a policy denying every principal that write",
            "flow-log-denied-everyone",
            Some(json!({
                "Version": "2012-10-17",
                "Statement": [{
                    "Effect": "Deny",
                    "Principal": "*",
                    "Action": "s3:*",
                    "Resource": "arn:aws:s3:::flow-log-denied-everyone/*",
                }],
            })),
            true,
        ),
        (
            "a policy granting the delivery that write",
            "flow-log-granted-delivery",
            Some(delivery_policy("Allow", "flow-log-granted-delivery")),
            false,
        ),
        (
            // A refusal the delivery's own write does not fall under: it is made over TLS, so
            // the clause this statement turns on is decidably false for it.
            "a policy refusing what does not arrive over TLS",
            "flow-log-enforced-tls",
            Some(json!({
                "Version": "2012-10-17",
                "Statement": [{
                    "Sid": "DenyInsecureTransport",
                    "Effect": "Deny",
                    "Principal": "*",
                    "Action": "s3:*",
                    "Resource": "arn:aws:s3:::flow-log-enforced-tls/*",
                    "Condition": { "Bool": { "aws:SecureTransport": "false" } },
                }],
            })),
            false,
        ),
        (
            "a bucket carrying no policy at all",
            "flow-log-no-policy",
            None,
            false,
        ),
    ];
    for (case, bucket, policy, refused) in rows {
        emulator.given_bucket(bucket).await;
        if let Some(policy) = policy.as_ref() {
            emulator.given_bucket_policy(bucket, policy).await;
        }
        let params = s3_params(&vpc_id, &destination(bucket, "vpc"));
        let (status, body) = emulator.ec2_call("CreateFlowLogs", &params).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the partial-success envelope, got {status} with {body}"
        );
        let expected = format!(
            "Access Denied for LogDestination: {bucket}. Please check LogDestination permission"
        );
        if refused {
            assert_eq!(
                (
                    created_ids(&body).as_slice(),
                    elements(&body, "message").as_slice(),
                ),
                (
                    [].as_slice(),
                    [expected.clone()].as_slice(),
                ),
                "case {case:?}: expected no flow log and the {expected:?} failure, got {body}"
            );
        } else {
            assert!(
                elements(&body, "message").is_empty() && created_ids(&body).len() == 1,
                "case {case:?}: a destination the delivery may write to must be accepted, \
                 got {body}"
            );
        }
    }
}
