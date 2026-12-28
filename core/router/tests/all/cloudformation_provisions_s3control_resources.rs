// SPDX-License-Identifier: CC0-1.0

//! A CloudFormation stack that declares the Amazon S3 Control resource types really creates
//! each of them in S3 Control, and the handles the stack publishes for them are the values that
//! service reports.
//!
//! The rule under test: **a resource type CloudFormation publishes passes template validation
//! and is provisioned in the service that OWNS it, through that service's own public API; the
//! physical name CloudFormation GENERATES for a resource whose declaration states none is
//! fitted to the owning service's own naming rules, so the create is one that service accepts;
//! every attribute the type's "Return values" section publishes therefore resolves, so every
//! declared `Outputs` entry of a completed stack carries its `OutputValue`; and a declaration
//! the owning service will not carry out fails the resource with the handler's own reason and
//! rolls the stack back, leaving nothing behind in that service.**
//!
//! For the Amazon S3 Control types those naming rules are the DNS-compatible labels an access
//! point and a Multi-Region Access Point are addressed by — at most 50 characters, lowercase,
//! beginning and ending with a letter or number — while the three S3 Access Grants types carry
//! no name at all: each is addressed by the ARN or the id that service MINTS, which is what the
//! stack publishes for it.
//!
//! Three crates have to agree for that to hold (CloudFormation makes the calls, S3 Control
//! serves them, and Amazon S3 owns the buckets an access point fronts and a Multi-Region Access
//! Point associates), so the suite lives beside the router: a crate-local test can only ever
//! see one side of it.
//!
//! The rows differ along what the rule generalises over: the LENGTH and the CASE of the stack
//! name and the logical id a generated name is built from (so the name the handler has to fit
//! differs), whether the declaration names the resource itself or leaves the name to
//! CloudFormation, which of the six types the stack declares, and whether the declaration is
//! one S3 Control will carry out at all.
//!
//! No expected value is read out of the answer being checked: each is either what the row's own
//! template declares, or what the OWNING service reports for the resource through its own read.
//!
//! The awsQuery form encoder and the XML element readers are this test crate's own
//! ([`crate::query_wire`]), not another copy.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use super::query_wire::{
    authorization, element, elements, members_of, opt_element, outputs_of, query,
};

/// How long one poll waits before the next, and how many are made.
///
/// A stack's own status transitions and the `CREATING` -> `READY` transition S3 Control owes a
/// Multi-Region Access Point are due on their clocks, so the suite waits for the CONDITION
/// rather than for a span, with a deadline generous enough for a loaded host.
const POLL_INTERVAL: Duration = Duration::from_millis(50);
/// See [`POLL_INTERVAL`].
const POLLS: usize = 1_200;

/// The signing name Amazon S3 Control shares with Amazon S3, which is what routes a request to
/// either of them; the path space tells the two apart.
const S3_SIGNING_NAME: &str = "s3";

/// The account every call here is made under, which is the one this emulator mints resources
/// for.
const ACCOUNT: &str = "000000000000";

/// The status S3 Control reports a Multi-Region Access Point ready in, and the code it answers
/// for one it does not hold, with the sentence beside it.
const STATUS_READY: &str = "READY";
const NO_SUCH_MULTI_REGION_ACCESS_POINT: &str = "NoSuchMultiRegionAccessPoint";
const NO_SUCH_MULTI_REGION_ACCESS_POINT_MESSAGE: &str =
    "The specified Multi-Region Access Point does not exist.";

/// The reason a Multi-Region Access Point over a bucket that does not exist fails with: the
/// resource-provider plugin's invalid-request exception, whose opener is part of the message,
/// and the sentence the S3 family words a bucket that is not there with.
const BUCKET_ABSENT_REASON: &str = "Invalid request provided: The specified bucket does not exist.";
/// The `HandlerErrorCode` class that failure is filed under.
const INVALID_REQUEST: &str = "InvalidRequest";

/// The published naming rules an access point's and a Multi-Region Access Point's name are held
/// to: "access point names must be between 3 and 50 characters long", "can consist only of
/// lowercase letters, numbers, and hyphens" and "must begin and end with a letter or number"
/// (Amazon S3's access point naming rules; the Multi-Region Access Point name's own model
/// pattern is `^[a-z0-9][-a-z0-9]{1,48}[a-z0-9]$`, `@length(min: 0, max: 50)`).
const NAME_MIN_LEN: usize = 3;
const NAME_MAX_LEN: usize = 50;

/// The emulator with the services this suite exercises, mounted on ONE engine exactly as
/// `core/router/src/lib.rs` mounts them. Request authentication is off, as in every other suite
/// here; the in-process callback CloudFormation makes signs its request either way (the
/// credential scope is what routes it).
fn build_router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_cloudformation_cloudformation::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_s3control_awss3controlservicev20180820::EmulatedService::new(engine),
    );
    router
}

/// Call one CloudFormation operation over its awsQuery wire, signed for `region`.
async fn cloudformation(
    router: &MultiServiceRouter,
    region: &str,
    action: &str,
    members: &[(&str, &str)],
) -> (u16, String) {
    query(
        router,
        "cloudformation",
        region,
        "2010-05-15",
        action,
        members,
    )
    .await
}

/// Call one Amazon S3 Control operation over the `restXml` binding its model declares, with the
/// account in the header that model binds every operation's `AccountId` to.
async fn s3control(
    router: &MultiServiceRouter,
    region: &str,
    method: &str,
    path: &str,
) -> (u16, String) {
    let host = format!("{S3_SIGNING_NAME}.{region}.amazonaws.com");
    let request = http::Request::builder()
        .method(method)
        .uri(format!("https://{host}{path}"))
        .header("host", host)
        .header("authorization", authorization(S3_SIGNING_NAME, region))
        .header("x-amz-account-id", ACCOUNT)
        .body(Bytes::new())
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    (status, String::from_utf8_lossy(response.body()).to_string())
}

/// Wait for `stack` to reach any TERMINAL status, which is what a deployment that fails ends
/// in, and answer that status with the answer it was read from.
async fn wait_for_terminal_status(
    router: &MultiServiceRouter,
    region: &str,
    stack: &str,
) -> (String, String) {
    let mut body = String::new();
    for _ in 0..POLLS {
        let (status, reported) =
            cloudformation(router, region, "DescribeStacks", &[("StackName", stack)]).await;
        assert_eq!(
            status, 200,
            "DescribeStacks {stack:?}: expected HTTP 200, got {status} with body {reported}"
        );
        body = reported;
        let reached = opt_element(&body, "StackStatus").unwrap_or_default();
        if !reached.ends_with("_IN_PROGRESS") && !reached.is_empty() {
            return (reached, body);
        }
        tokio::time::sleep(POLL_INTERVAL).await;
    }
    panic!("stack {stack:?} never reached a terminal status; last answer was {body}");
}

/// The `ResourceStatusReason` of the event `logical_id` reached `reported` in, looked for again
/// until the stack has recorded it or the polls run out.
async fn failure_reason(
    router: &MultiServiceRouter,
    region: &str,
    stack: &str,
    logical_id: &str,
    reported: &str,
) -> String {
    for _ in 0..POLLS {
        let (status, body) =
            cloudformation(router, region, "DescribeStackEvents", &[("StackName", stack)]).await;
        assert_eq!(
            status, 200,
            "DescribeStackEvents {stack:?}: expected HTTP 200, got {status} with body {body}"
        );
        let found = members_of(&body).into_iter().find_map(|member| {
            let named = elements(member, "LogicalResourceId")
                .into_iter()
                .next()
                .is_some_and(|named| named == logical_id);
            let at = elements(member, "ResourceStatus")
                .into_iter()
                .next()
                .is_some_and(|status| status == reported);
            (named && at)
                .then(|| elements(member, "ResourceStatusReason").into_iter().next())
                .flatten()
                .filter(|reason| !reason.is_empty())
        });
        if let Some(reason) = found {
            return reason;
        }
        tokio::time::sleep(POLL_INTERVAL).await;
    }
    panic!("stack {stack:?}: {logical_id} recorded no {reported} reason");
}

/// The physical resource id `DescribeStackResource` reports for `logical_id`.
async fn physical_resource_id(
    router: &MultiServiceRouter,
    region: &str,
    stack: &str,
    logical_id: &str,
) -> String {
    let (status, body) = cloudformation(
        router,
        region,
        "DescribeStackResource",
        &[("StackName", stack), ("LogicalResourceId", logical_id)],
    )
    .await;
    assert_eq!(
        status, 200,
        "DescribeStackResource {logical_id:?}: expected HTTP 200, got {status} with body {body}"
    );
    element(&body, "PhysicalResourceId")
}

/// Deploy `template` as `stack` and answer the outputs the COMPLETED stack publishes.
///
/// A stack that reaches another terminal status fails the suite at once, quoting the reason the
/// resource recorded: that reason is what says why the deployment the row describes did not go
/// through.
async fn deployed(
    router: &MultiServiceRouter,
    region: &str,
    case: &str,
    stack: &str,
    template: &str,
) -> BTreeMap<String, String> {
    let (status, body) = cloudformation(
        router,
        region,
        "CreateStack",
        &[("StackName", stack), ("TemplateBody", template)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from CreateStack, got {status} with body {body}"
    );
    let (reached, body) = wait_for_terminal_status(router, region, stack).await;
    assert_eq!(
        reached, "CREATE_COMPLETE",
        "case {case:?}: expected the stack to reach CREATE_COMPLETE, got {reached:?} with answer \
         {body}"
    );
    outputs_of(&body)
}

/// One output of a completed stack, or a panic naming the case and what was there — which is
/// what a row with no `OutputValue` reads as, since the map is built from the pairs that carry
/// both members.
fn output(outputs: &BTreeMap<String, String>, key: &str, case: &str) -> String {
    outputs
        .get(key)
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: expected an output {key:?}, got {outputs:?}"))
}

/// Whether `name` is inside the naming rules an access point's and a Multi-Region Access
/// Point's name are held to ([`NAME_MIN_LEN`]): the length bounds, lowercase alphanumerics and
/// hyphens only, and an alphanumeric at each end.
fn is_addressable_name(name: &str) -> bool {
    let characters: Vec<char> = name.chars().collect();
    (NAME_MIN_LEN..=NAME_MAX_LEN).contains(&characters.len())
        && characters
            .iter()
            .all(|character| character.is_ascii_lowercase() || character.is_ascii_digit() || *character == '-')
        && characters
            .first()
            .is_some_and(|first| first.is_ascii_alphanumeric())
        && characters
            .last()
            .is_some_and(|last| last.is_ascii_alphanumeric())
}

// ---------------------------------------------------------------------------
// The access point a stack names itself, and the one CloudFormation names
// ---------------------------------------------------------------------------

/// One access-point row: the stack and logical ids a generated name is built from, and the name
/// the declaration states for the point (none, so CloudFormation generates one).
struct NameRow {
    case: &'static str,
    stack: &'static str,
    logical_id: &'static str,
    declared_name: Option<&'static str>,
}

/// The rows the access-point rule is run over. No row is merely a renaming of another: each
/// differs in the LENGTH or the CASE of what a generated name is built from, or in whether the
/// declaration names the point at all.
const NAME_ROWS: &[NameRow] = &[
    NameRow {
        case: "a short lowercase stack name and an upper-case logical id",
        stack: "cfn-ap-short",
        logical_id: "AP",
        declared_name: None,
    },
    NameRow {
        case: "a mixed-case stack name and a mixed-case logical id",
        stack: "CfnApMixedCase",
        logical_id: "ReportsAccessPoint",
        declared_name: None,
    },
    NameRow {
        case: "a stack name and a logical id whose generated name is far past 50 characters",
        stack: "cfn-access-point-naming-rules-over-the-published-bound",
        logical_id: "AccessPointWithAVeryLongLogicalIdentifier",
        declared_name: None,
    },
    NameRow {
        case: "the name the declaration states itself",
        stack: "cfn-ap-declared",
        logical_id: "AP",
        declared_name: Some("declared-reports-ap"),
    },
];

/// The template one access-point row deploys: a bucket, an access point over it, and the four
/// return values that type publishes as its outputs.
fn access_point_template(row: &NameRow, bucket: &str) -> String {
    let mut properties = json!({ "Bucket": { "Ref": "Bucket" } });
    if let Some(name) = row.declared_name {
        properties["Name"] = json!(name);
    }
    json!({
        "Resources": {
            "Bucket": {
                "Type": "AWS::S3::Bucket",
                "Properties": { "BucketName": bucket }
            },
            (row.logical_id): { "Type": "AWS::S3::AccessPoint", "Properties": properties }
        },
        "Outputs": {
            "APRef": { "Value": { "Ref": row.logical_id } },
            "APArn": { "Value": { "Fn::GetAtt": [row.logical_id, "Arn"] } },
            "APAlias": { "Value": { "Fn::GetAtt": [row.logical_id, "Alias"] } },
            "APNetworkOrigin": {
                "Value": { "Fn::GetAtt": [row.logical_id, "NetworkOrigin"] }
            }
        }
    })
    .to_string()
}

/// Every row: the stack reaches `CREATE_COMPLETE`, every declared output carries a value, and
/// each of those values is the one Amazon S3 Control reports for the access point the stack
/// published — including for a stack and logical id whose generated name would otherwise be
/// outside the names that service can address at all.
#[tokio::test]
async fn a_stack_publishes_the_access_point_values_s3_control_reports() {
    let region = "us-west-2";
    for (index, row) in NAME_ROWS.iter().enumerate() {
        let case = row.case;
        // One router per row, so a bucket name a row spells cannot collide with another's.
        let router = build_router();
        let bucket = format!("cfn-s3control-ap-bucket-{index}");
        let template = access_point_template(row, &bucket);
        let outputs = deployed(&router, region, case, row.stack, &template).await;

        let name = physical_resource_id(&router, region, row.stack, row.logical_id).await;
        assert!(
            is_addressable_name(&name),
            "case {case:?}: expected the access point's name to be one S3 Control can address, \
             got {name:?}"
        );
        if let Some(declared) = row.declared_name {
            assert_eq!(
                name, declared,
                "case {case:?}: expected the declared name to be the point's own"
            );
        }

        // What the stack published, against what that service reports for the point.
        let (status, report) = s3control(
            &router,
            region,
            "GET",
            &format!("/v20180820/accesspoint/{name}"),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from GetAccessPoint({name}), got {status} with \
             body {report}"
        );
        assert_eq!(
            output(&outputs, "APRef", case),
            name,
            "case {case:?}: expected Ref to return the access point name"
        );
        for (key, element) in [
            ("APArn", "AccessPointArn"),
            ("APAlias", "Alias"),
            ("APNetworkOrigin", "NetworkOrigin"),
        ] {
            assert_eq!(
                Some(output(&outputs, key, case)),
                opt_element(&report, element),
                "case {case:?}: expected the output {key:?} to be the {element} S3 Control \
                 reports, got body {report}"
            );
        }
        assert_eq!(
            opt_element(&report, "Bucket"),
            Some(bucket.clone()),
            "case {case:?}: expected the point to front the bucket the template declared, got \
             body {report}"
        );
    }
}

// ---------------------------------------------------------------------------
// The Multi-Region Access Point and the policy on it
// ---------------------------------------------------------------------------

/// A stack declaring a Multi-Region Access Point and the policy on it really creates both: the
/// access point settles `READY` over the buckets the template associated, the policy is
/// ESTABLISHED at S3 Control, and the stack publishes the values that service reports.
#[tokio::test]
async fn a_stack_creates_a_multi_region_access_point_and_establishes_its_policy() {
    let region = "us-west-2";
    let router = build_router();
    let stack = "cfn-mrap-and-policy";
    let policy = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "AWS": format!("arn:aws:iam::{ACCOUNT}:root") },
            "Action": "s3:GetObject",
            "Resource": format!("arn:aws:s3::{ACCOUNT}:accesspoint/*/object/*")
        }]
    });
    let template = json!({
        "Resources": {
            "Bucket": {
                "Type": "AWS::S3::Bucket",
                "Properties": { "BucketName": "cfn-mrap-bucket" }
            },
            "Mrap": {
                "Type": "AWS::S3::MultiRegionAccessPoint",
                "Properties": {
                    "Name": "cfn-deployed-mrap",
                    "Regions": [{ "Bucket": { "Ref": "Bucket" } }],
                    "PublicAccessBlockConfiguration": {
                        "BlockPublicAcls": true,
                        "IgnorePublicAcls": true,
                        "BlockPublicPolicy": true,
                        "RestrictPublicBuckets": true
                    }
                }
            },
            "MrapPolicy": {
                "Type": "AWS::S3::MultiRegionAccessPointPolicy",
                "Properties": { "MrapName": { "Ref": "Mrap" }, "Policy": policy }
            }
        },
        "Outputs": {
            "MrapRef": { "Value": { "Ref": "Mrap" } },
            "MrapAlias": { "Value": { "Fn::GetAtt": ["Mrap", "Alias"] } },
            "PolicyRef": { "Value": { "Ref": "MrapPolicy" } },
            "PolicyIsPublic": {
                "Value": { "Fn::GetAtt": ["MrapPolicy", "PolicyStatus.IsPublic"] }
            }
        }
    })
    .to_string();
    let case = "a Multi-Region Access Point and the policy on it";
    let outputs = deployed(&router, region, case, stack, &template).await;

    let name = output(&outputs, "MrapRef", case);
    assert_eq!(
        name, "cfn-deployed-mrap",
        "expected Ref to return the name the declaration states, got {outputs:?}"
    );
    assert_eq!(
        output(&outputs, "PolicyRef", case),
        name,
        "expected the policy's Ref to return the MrapName it was put on, got {outputs:?}"
    );

    let (status, report) = s3control(
        &router,
        region,
        "GET",
        &format!("/v20180820/mrap/instances/{name}"),
    )
    .await;
    assert_eq!(
        status, 200,
        "expected HTTP 200 from GetMultiRegionAccessPoint({name}), got {status} with body \
         {report}"
    );
    assert_eq!(
        opt_element(&report, "Status").as_deref(),
        Some(STATUS_READY),
        "expected a completed stack to leave the access point ready, got body {report}"
    );
    assert_eq!(
        opt_element(&report, "Bucket").as_deref(),
        Some("cfn-mrap-bucket"),
        "expected the access point to associate the bucket the template declared, got body \
         {report}"
    );
    assert_eq!(
        Some(output(&outputs, "MrapAlias", case)),
        opt_element(&report, "Alias"),
        "expected the published alias to be the one S3 Control minted, got body {report}"
    );

    // The policy the stack put is the one that service has ESTABLISHED, not merely proposed.
    let (status, established) = s3control(
        &router,
        region,
        "GET",
        &format!("/v20180820/mrap/instances/{name}/policy"),
    )
    .await;
    assert_eq!(
        status, 200,
        "expected HTTP 200 from GetMultiRegionAccessPointPolicy({name}), got {status} with body \
         {established}"
    );
    // The document is `<Policy><Established><Policy>…`, so the read is scoped to the
    // ESTABLISHED block rather than taking the first `<Policy>` of the whole answer.
    let inside = super::query_wire::block_of(&established, "Established").unwrap_or_else(|| {
        panic!("expected the policy read to report an established document, got {established}")
    });
    let reported = super::query_wire::unescape(&element(inside, "Policy"));
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&reported).ok(),
        Some(policy),
        "expected the established policy to be the document the template declared, got body \
         {established}"
    );
    // The policy status the stack publishes is the one that service computed over it.
    let (status, policy_status) = s3control(
        &router,
        region,
        "GET",
        &format!("/v20180820/mrap/instances/{name}/policystatus"),
    )
    .await;
    assert_eq!(
        status, 200,
        "expected HTTP 200 from GetMultiRegionAccessPointPolicyStatus({name}), got {status} with \
         body {policy_status}"
    );
    assert_eq!(
        Some(output(&outputs, "PolicyIsPublic", case)),
        opt_element(&policy_status, "IsPublic"),
        "expected the published policy status to be the one S3 Control computed, got body \
         {policy_status}"
    );
}

/// A Multi-Region Access Point whose `Regions` name a bucket that does not exist fails the
/// resource and rolls the stack back, with the handler's own reason on the failed resource —
/// and S3 Control holds no such access point afterwards.
#[tokio::test]
async fn a_multi_region_access_point_over_an_absent_bucket_fails_its_resource() {
    let region = "us-west-2";
    let router = build_router();
    let stack = "cfn-mrap-absent-bucket";
    let name = "cfn-rejected-mrap";
    let template = json!({
        "Resources": {
            "Bucket": {
                "Type": "AWS::S3::Bucket",
                "Properties": { "BucketName": "cfn-mrap-present-bucket" }
            },
            "Mrap": {
                "Type": "AWS::S3::MultiRegionAccessPoint",
                "Properties": {
                    "Name": name,
                    "Regions": [{ "Bucket": "cfn-mrap-bucket-that-exists-nowhere" }]
                }
            }
        }
    })
    .to_string();
    let (status, body) = cloudformation(
        &router,
        region,
        "CreateStack",
        &[("StackName", stack), ("TemplateBody", &template)],
    )
    .await;
    assert_eq!(
        status, 200,
        "expected HTTP 200 from CreateStack, got {status} with body {body}"
    );

    let (reached, body) = wait_for_terminal_status(&router, region, stack).await;
    assert_eq!(
        reached, "ROLLBACK_COMPLETE",
        "expected the refused create to roll the stack back, got {reached:?} with answer {body}"
    );
    let reason = failure_reason(&router, region, stack, "Mrap", "CREATE_FAILED").await;
    assert!(
        reason.contains(BUCKET_ABSENT_REASON),
        "expected the failed resource to carry the handler's own reason for a bucket that is \
         not there, got {reason:?}"
    );
    assert!(
        reason.contains(&format!("HandlerErrorCode: {INVALID_REQUEST}")),
        "expected the failure to be filed under the invalid-request class, got {reason:?}"
    );

    // Nothing was left behind: that service holds no access point under the declared name.
    let (status, absent) = s3control(
        &router,
        region,
        "GET",
        &format!("/v20180820/mrap/instances/{name}"),
    )
    .await;
    assert_eq!(
        status, 404,
        "expected S3 Control to hold no access point after the rollback, got {status} with body \
         {absent}"
    );
    assert_eq!(
        opt_element(&absent, "Code").as_deref(),
        Some(NO_SUCH_MULTI_REGION_ACCESS_POINT),
        "expected that service's own absence code, got body {absent}"
    );
    assert_eq!(
        opt_element(&absent, "Message").as_deref(),
        Some(NO_SUCH_MULTI_REGION_ACCESS_POINT_MESSAGE),
        "expected that service's own absence message, got body {absent}"
    );
}

// ---------------------------------------------------------------------------
// The Storage Lens group
// ---------------------------------------------------------------------------

/// A stack declaring an `AWS::S3::StorageLensGroup` creates the group in S3 Control, and the
/// ARN the stack publishes for it is the one that service assigned.
///
/// The rows differ in the FILTER the group narrows objects by — one prefix list, a list of
/// object tags, a numeric range, and an `And` of two conditions — which is what the type's one
/// required property generalises over.
#[tokio::test]
async fn a_stack_creates_the_storage_lens_group_it_declares() {
    let region = "us-east-1";
    let rows = [
        ("a prefix list", json!({ "MatchAnyPrefix": ["logs/", "reports/2024/"] })),
        (
            "a list of object tags",
            json!({ "MatchAnyTag": [{ "Key": "retention", "Value": "long term" }] }),
        ),
        (
            "an object-size range",
            json!({ "MatchObjectSize": { "BytesGreaterThan": 1024, "BytesLessThan": 5368709120u64 } }),
        ),
        (
            "an And of a suffix and an age",
            json!({
                "And": {
                    "MatchAnySuffix": [".parquet"],
                    "MatchObjectAge": { "DaysGreaterThan": 30, "DaysLessThan": 365 }
                }
            }),
        ),
    ];
    for (index, (case, filter)) in rows.iter().enumerate() {
        let router = build_router();
        let stack = format!("cfn-storage-lens-group-{index}");
        let group = format!("cfn-group-{index}");
        let template = json!({
            "Resources": {
                "Group": {
                    "Type": "AWS::S3::StorageLensGroup",
                    "Properties": { "Name": group, "Filter": filter }
                }
            },
            "Outputs": {
                "GroupRef": { "Value": { "Ref": "Group" } },
                "GroupArn": { "Value": { "Fn::GetAtt": ["Group", "StorageLensGroupArn"] } }
            }
        })
        .to_string();
        let outputs = deployed(&router, region, case, &stack, &template).await;
        assert_eq!(
            output(&outputs, "GroupRef", case),
            group,
            "case {case:?}: expected Ref to return the group's name"
        );

        let (status, read) = s3control(
            &router,
            region,
            "GET",
            &format!("/v20180820/storagelensgroup/{group}"),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from GetStorageLensGroup({group}), got {status} \
             with body {read}"
        );
        assert_eq!(
            Some(output(&outputs, "GroupArn", case)),
            opt_element(&read, "StorageLensGroupArn"),
            "case {case:?}: expected the published ARN to be the one S3 Control assigned, got \
             body {read}"
        );
        // The filter the group really carries is the one the template declared: every leaf of
        // the declared document is reported back.
        for leaf in declared_leaves(filter) {
            assert!(
                read.contains(&leaf),
                "case {case:?}: expected the group to carry the declared filter leaf {leaf:?}, \
                 got body {read}"
            );
        }
    }
}

/// Every scalar leaf of a declared filter document, as the text the group's own read reports it
/// in — the values the comparison above is made over.
fn declared_leaves(filter: &serde_json::Value) -> Vec<String> {
    match filter {
        serde_json::Value::Object(members) => members
            .values()
            .flat_map(declared_leaves)
            .collect(),
        serde_json::Value::Array(entries) => entries.iter().flat_map(declared_leaves).collect(),
        serde_json::Value::String(text) => vec![text.clone()],
        other => vec![other.to_string()],
    }
}

// ---------------------------------------------------------------------------
// The S3 Access Grants chain
// ---------------------------------------------------------------------------

/// A stack declaring the S3 Access Grants instance, a location registered in it and a grant on
/// that location creates all three in S3 Control, and what the stack publishes for each is the
/// identifier that service MINTED — which every read of the resource then resolves.
#[tokio::test]
async fn a_stack_creates_the_access_grants_instance_location_and_grant() {
    let region = "us-east-1";
    let router = build_router();
    let stack = "cfn-access-grants";
    let role = format!("arn:aws:iam::{ACCOUNT}:role/cfn-access-grants-location");
    let grantee = format!("arn:aws:iam::{ACCOUNT}:role/cfn-access-grants-reader");
    let template = json!({
        "Resources": {
            "Bucket": {
                "Type": "AWS::S3::Bucket",
                "Properties": { "BucketName": "cfn-access-grants-bucket" }
            },
            "Instance": { "Type": "AWS::S3::AccessGrantsInstance" },
            "Location": {
                "Type": "AWS::S3::AccessGrantsLocation",
                "DependsOn": ["Instance", "Bucket"],
                "Properties": {
                    "LocationScope": "s3://cfn-access-grants-bucket/data/*",
                    "IamRoleArn": role
                }
            },
            "Grant": {
                "Type": "AWS::S3::AccessGrant",
                "Properties": {
                    "AccessGrantsLocationId": { "Ref": "Location" },
                    "AccessGrantsLocationConfiguration": { "S3SubPrefix": "reports/*" },
                    "Grantee": { "GranteeType": "IAM", "GranteeIdentifier": grantee },
                    "Permission": "READ"
                }
            }
        },
        "Outputs": {
            "InstanceRef": { "Value": { "Ref": "Instance" } },
            "InstanceId": { "Value": { "Fn::GetAtt": ["Instance", "AccessGrantsInstanceId"] } },
            "LocationRef": { "Value": { "Ref": "Location" } },
            "LocationArn": { "Value": { "Fn::GetAtt": ["Location", "AccessGrantsLocationArn"] } },
            "GrantRef": { "Value": { "Ref": "Grant" } },
            "GrantArn": { "Value": { "Fn::GetAtt": ["Grant", "AccessGrantArn"] } },
            "GrantScope": { "Value": { "Fn::GetAtt": ["Grant", "GrantScope"] } }
        }
    })
    .to_string();
    let case = "the Access Grants instance, a location and a grant";
    let outputs = deployed(&router, region, case, stack, &template).await;

    // The instance: "Ref returns the AccessGrantsInstanceArn", which its own read resolves.
    let (status, instance) = s3control(&router, region, "GET", "/v20180820/accessgrantsinstance")
        .await;
    assert_eq!(
        status, 200,
        "expected HTTP 200 from GetAccessGrantsInstance, got {status} with body {instance}"
    );
    assert_eq!(
        Some(output(&outputs, "InstanceRef", case)),
        opt_element(&instance, "AccessGrantsInstanceArn"),
        "expected the instance's Ref to be the ARN S3 Control minted, got body {instance}"
    );
    assert_eq!(
        Some(output(&outputs, "InstanceId", case)),
        opt_element(&instance, "AccessGrantsInstanceId"),
        "expected the published instance id to be the one S3 Control minted, got body {instance}"
    );

    // The location: "Ref returns the AccessGrantsLocationId", the handle its own read takes.
    let location = output(&outputs, "LocationRef", case);
    let (status, read) = s3control(
        &router,
        region,
        "GET",
        &format!("/v20180820/accessgrantsinstance/location/{location}"),
    )
    .await;
    assert_eq!(
        status, 200,
        "expected HTTP 200 from GetAccessGrantsLocation({location}), got {status} with body \
         {read}"
    );
    assert_eq!(
        opt_element(&read, "IAMRoleArn").as_deref(),
        Some(role.as_str()),
        "expected the location to be reached through the declared role, got body {read}"
    );
    assert_eq!(
        Some(output(&outputs, "LocationArn", case)),
        opt_element(&read, "AccessGrantsLocationArn"),
        "expected the published location ARN to be the one S3 Control minted, got body {read}"
    );

    // The grant: "Ref returns the AccessGrantId", and its scope is the prefix that service
    // computed from the location and the declared sub-prefix.
    let grant = output(&outputs, "GrantRef", case);
    let (status, read) = s3control(
        &router,
        region,
        "GET",
        &format!("/v20180820/accessgrantsinstance/grant/{grant}"),
    )
    .await;
    assert_eq!(
        status, 200,
        "expected HTTP 200 from GetAccessGrant({grant}), got {status} with body {read}"
    );
    assert_eq!(
        opt_element(&read, "GranteeIdentifier").as_deref(),
        Some(grantee.as_str()),
        "expected the grant to name the declared grantee, got body {read}"
    );
    assert_eq!(
        Some(output(&outputs, "GrantArn", case)),
        opt_element(&read, "AccessGrantArn"),
        "expected the published grant ARN to be the one S3 Control minted, got body {read}"
    );
    assert_eq!(
        Some(output(&outputs, "GrantScope", case)),
        opt_element(&read, "GrantScope"),
        "expected the published grant scope to be the one S3 Control computed, got body {read}"
    );
}
