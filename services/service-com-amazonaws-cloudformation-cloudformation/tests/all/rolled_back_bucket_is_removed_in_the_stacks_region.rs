// SPDX-License-Identifier: CC0-1.0

//! What a ROLLED-BACK create leaves of the `AWS::S3::Bucket` it had already made, in the Region
//! its stack was deployed in — with request authentication ON, the setting a served emulator runs
//! under and the only one in which the credential scope of the deployment's own call is a
//! credential the service it reaches can resolve at all.
//!
//! RULE under test: **CloudFormation reaches the service that owns a stack's resource in the
//! stack's OWN Region — addressed to, and signed for, that Region — for the DELETE a rollback
//! makes exactly as for the create, so a create whose later resource fails ends with the bucket it
//! had already made deleted again: Amazon S3 holds no bucket of that name afterwards, and a
//! client's own `CreateBucket` for the same name is then served rather than refused that the
//! account already owns it.** A regional endpoint names the Region the requests sent to it are
//! signed for, so a call addressed to one Region's endpoint while signed for another presents a
//! credential scope that endpoint does not sign under and is refused for its authorization header
//! instead of being served.
//!
//! Why it matters: a rollback whose delete is refused leaves the half-created bucket standing
//! after the stack that made it is gone, and the NAME is then permanently taken — every later
//! deploy and every direct `CreateBucket` of that name is answered that the account already owns
//! it, so one failed deploy blocks the name for good instead of releasing it.
//!
//! The rows differ along what the rule generalises over: the REGION the stack is deployed in — the
//! one the unspecified location constraint stands for (where a call addressed to another Region's
//! endpoint happens to be signed for the same one, so nothing is wrong to see), another Region of
//! the same partition, one on another continent, and one whose area name is longer. Each is a
//! Region code of the form AWS publishes (`<geography>-<area>-<number>`).
//!
//! The create is failed by a resource of the stack declared AFTER the bucket — a bucket policy for
//! a bucket nothing holds, which Amazon S3 refuses — so the create really gets as far as making
//! the bucket, which is what gives the rollback something to delete. What the stack recorded for
//! the bucket is asserted as well: a `CREATE_COMPLETE` followed by a `DELETE_COMPLETE`, which is
//! the create and the rollback's delete BOTH having been served in that Region.
//!
//! Every wait here is on the CONDITION the next step needs, looked at again until it holds or the
//! target's shared deadline passes, so a loaded host cannot decide an outcome.

use std::time::Instant;

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use crate::callback_signature::sign_with_the_emulators_credentials;
use crate::harness::{
    member, router_with_engine, xml_blocks, xml_text, xml_unescape, SETTLE_DEADLINE,
    SETTLE_POLL_INTERVAL,
};
use service_com_amazonaws_cloudformation_cloudformation::state::status;

/// The logical ids the template declares: the bucket the create makes, and the policy that fails
/// it.
const BUCKET_ID: &str = "DataBucket";
const POLICY_ID: &str = "DataBucketPolicy";

/// The `ResourceStatus` values the bucket's own event trail must carry, in this order: the create
/// that made it, and the rollback's delete that took it away again.
const RESOURCE_CREATED: &str = "CREATE_COMPLETE";
const RESOURCE_DELETED: &str = "DELETE_COMPLETE";

/// The code Amazon S3 answers a create of a bucket name the account already holds
/// (`CreateBucket`'s `BucketAlreadyOwnedByYou`: "your previous request to create the named bucket
/// succeeded and you already own it"), which is what a leftover bucket makes of every later create
/// of its name.
const ALREADY_OWNED_CODE: &str = "BucketAlreadyOwnedByYou";

/// The Regions the rule is read over, with the bucket each row's stack declares.
const ROWS: [(&str, &str, &str); 4] = [
    (
        "the Region the unspecified location constraint stands for",
        "us-east-1",
        "rolled-back-bucket-east",
    ),
    (
        "another Region of the same partition",
        "us-west-2",
        "rolled-back-bucket-west",
    ),
    (
        "a Region on another continent",
        "eu-central-1",
        "rolled-back-bucket-europe",
    ),
    (
        "a Region whose area name is longer",
        "ap-southeast-2",
        "rolled-back-bucket-pacific",
    ),
];

/// A router carrying this service beside the ones that own the declared types, with request
/// authentication ON.
fn authenticating_router() -> MultiServiceRouter {
    let (mut router, _engine) = router_with_engine();
    router.set_request_authentication(true);
    router
}

/// One request to `signing_name` at `region`'s own endpoint, REALLY signed with the emulator's own
/// published credential — because with authentication on a request carrying anything else is
/// refused before any service sees it — dispatched through the router.
async fn signed(
    router: &MultiServiceRouter,
    signing_name: &str,
    region: &str,
    method: &str,
    path: &str,
    content_type: Option<&str>,
    body: Vec<u8>,
) -> (u16, String) {
    let host = format!("{signing_name}.{region}.amazonaws.com");
    let mut builder = http::Request::builder()
        .method(method)
        .uri(format!("https://{host}{path}"))
        .header("host", &host);
    if let Some(content_type) = content_type {
        builder = builder.header("content-type", content_type);
    }
    let mut request = builder.body(body).expect("a well-formed request");
    sign_with_the_emulators_credentials(region, &mut request, signing_name, region);
    let (parts, body) = request.into_parts();
    let request = http::Request::from_parts(parts, bytes::Bytes::from(body));
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let body = String::from_utf8_lossy(&response.into_body()).to_string();
    (status, body)
}

/// One CloudFormation call in `region`, signed (`Version: 2010-05-15`).
async fn cfn(
    router: &MultiServiceRouter,
    region: &str,
    action: &str,
    members: &[(String, String)],
) -> (u16, String) {
    let mut form = form_urlencoded::Serializer::new(String::new());
    form.append_pair("Action", action);
    form.append_pair("Version", "2010-05-15");
    for (key, value) in members {
        form.append_pair(key, value);
    }
    signed(
        router,
        "cloudformation",
        region,
        "POST",
        "/",
        Some("application/x-www-form-urlencoded"),
        form.finish().into_bytes(),
    )
    .await
}

/// One Amazon S3 request at `region`'s own endpoint, signed — the way a client that knows where
/// the bucket lives addresses it.
async fn s3(
    router: &MultiServiceRouter,
    region: &str,
    method: &str,
    path: &str,
    body: Vec<u8>,
) -> (u16, String) {
    signed(router, "s3", region, method, path, None, body).await
}

/// `CreateBucket` for `bucket` at `region`'s endpoint, as a client's own SDK sends it: the
/// configuration document naming that Region as the location, and none for the Region the
/// unspecified constraint stands for ("buckets in Region us-east-1 have a LocationConstraint of
/// null", `CreateBucketConfiguration$LocationConstraint`).
async fn create_bucket(
    router: &MultiServiceRouter,
    region: &str,
    bucket: &str,
) -> (u16, String) {
    let body = match region {
        "us-east-1" => Vec::new(),
        _ => format!(
            "<CreateBucketConfiguration><LocationConstraint>{region}</LocationConstraint>\
             </CreateBucketConfiguration>"
        )
        .into_bytes(),
    };
    s3(router, region, "PUT", &format!("/{bucket}"), body).await
}

/// The `(LogicalResourceId, ResourceStatus, ResourceStatusReason)` triples the stack recorded, in
/// the order the events report them.
async fn recorded_events(
    router: &MultiServiceRouter,
    region: &str,
    stack: &str,
) -> Vec<(String, String, String)> {
    let (_, body) = cfn(
        router,
        region,
        "DescribeStackEvents",
        &[member("StackName", stack)],
    )
    .await;
    xml_blocks(&body, "member")
        .iter()
        .map(|event| {
            (
                xml_text(event, "LogicalResourceId").unwrap_or_default(),
                xml_text(event, "ResourceStatus").unwrap_or_default(),
                xml_text(event, "ResourceStatusReason")
                    .map(|reason| xml_unescape(&reason))
                    .unwrap_or_default(),
            )
        })
        .collect()
}

/// Wait for the stack to leave its in-progress status and answer the status it settled on.
///
/// The deadline and the interval are the target's shared ones, so this wait cannot drift from the
/// waiter every other suite polls with; only the CALL differs, since the shared one presents an
/// authorization header this router — which verifies signatures — would refuse.
async fn settled_status(
    case: &str,
    router: &MultiServiceRouter,
    region: &str,
    stack: &str,
) -> String {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let (code, body) = cfn(
            router,
            region,
            "DescribeStacks",
            &[member("StackName", stack)],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: DescribeStacks must answer 200, got {code} {body}"
        );
        let reported = xml_text(&body, "StackStatus").unwrap_or_default();
        if !reported.is_empty() && !reported.ends_with("_IN_PROGRESS") {
            return reported;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {stack} to settle, it is still {reported:?}"
        );
        tokio::time::sleep(SETTLE_POLL_INTERVAL).await;
    }
}

/// The template one row deploys: the bucket, and — declared to be created after it — the policy of
/// a bucket nothing holds, which the owning service refuses and which therefore fails the create
/// once the bucket exists.
fn template(bucket: &str) -> String {
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": {
            BUCKET_ID: {
                "Type": "AWS::S3::Bucket",
                "Properties": {"BucketName": bucket},
            },
            POLICY_ID: {
                "Type": "AWS::S3::BucketPolicy",
                "DependsOn": BUCKET_ID,
                "Properties": {
                    "Bucket": format!("{bucket}-nobody-holds-this"),
                    "PolicyDocument": {
                        "Version": "2012-10-17",
                        "Statement": [{
                            "Effect": "Allow",
                            "Principal": {"Service": "glue.amazonaws.com"},
                            "Action": "s3:GetObject",
                            "Resource": format!("arn:aws:s3:::{bucket}-nobody-holds-this/*"),
                        }],
                    },
                },
            },
        },
    })
    .to_string()
}

#[tokio::test]
async fn a_rolled_back_create_deletes_the_bucket_it_made_in_the_stacks_own_region() {
    for (case, region, bucket) in ROWS {
        let router = authenticating_router();
        let stack = format!("rolled-back-estate-{region}");

        let (code, body) = cfn(
            &router,
            region,
            "CreateStack",
            &[
                member("StackName", &stack),
                member("TemplateBody", &template(bucket)),
            ],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateStack must answer 200, got {code} {body}"
        );

        // The create fails on the resource that cannot be made, and the stack unwinds.
        let settled = settled_status(case, &router, region, &stack).await;
        let events = recorded_events(&router, region, &stack).await;
        assert_eq!(
            settled,
            status::ROLLBACK_COMPLETE,
            "case {case:?}: expected the create to unwind to {}, got {settled:?}; the stack \
             recorded {events:?}",
            status::ROLLBACK_COMPLETE
        );

        // What failed is the resource the owning service refused, and NOT the bucket: a bucket the
        // deployment could not create is a create that never got as far as the rollback this rule
        // is about.
        let failed: Vec<&(String, String, String)> = events
            .iter()
            .filter(|(_, reported, _)| reported.ends_with("_FAILED"))
            .collect();
        assert!(
            failed.iter().all(|(logical, _, _)| logical != BUCKET_ID),
            "case {case:?}: the bucket must be created and then deleted, not failed; the stack \
             recorded {failed:?}"
        );
        assert!(
            failed.iter().any(|(logical, _, _)| logical == POLICY_ID),
            "case {case:?}: the declared policy of a bucket nothing holds must be the resource \
             that failed the create, got {failed:?}"
        );

        // ...and the bucket's own trail is the create and the rollback's delete, both served.
        let bucket_trail: Vec<&str> = events
            .iter()
            .filter(|(logical, _, _)| logical == BUCKET_ID)
            .map(|(_, reported, _)| reported.as_str())
            .collect();
        for wanted in [RESOURCE_CREATED, RESOURCE_DELETED] {
            assert!(
                bucket_trail.contains(&wanted),
                "case {case:?}: the bucket must record {wanted}, got {bucket_trail:?} with the \
                 failures {failed:?}"
            );
        }

        // Amazon S3 holds no bucket of that name at that Region's endpoint any more.
        let (code, body) = s3(&router, region, "HEAD", &format!("/{bucket}"), Vec::new()).await;
        assert_eq!(
            code, 404,
            "case {case:?}: expected Amazon S3 to hold no {bucket} after the rollback, got {code} \
             {body}"
        );

        // ...so the NAME is free: a client's own create of it is served rather than refused that
        // the account already owns it.
        let (code, body) = create_bucket(&router, region, bucket).await;
        assert_eq!(
            code, 200,
            "case {case:?}: expected a client's own CreateBucket for the released name to be \
             served, got {code} {body}"
        );
        assert!(
            !body.contains(ALREADY_OWNED_CODE),
            "case {case:?}: expected no {ALREADY_OWNED_CODE} for the released name, got {body}"
        );
    }
}
