// SPDX-License-Identifier: CC0-1.0

//! A stack deploys in the REGION its caller addressed, whatever that Region is.
//!
//! RULE under test: the in-process calls a deployment makes to the services that own its
//! resources are addressed at the endpoint of the REGION they are signed for — an AWS client
//! resolves its endpoint from the Region of its credential scope, so the two are one Region and
//! never two. A provisioner that signs for the caller's Region while addressing another's is
//! making a call that endpoint could not have signed, and Amazon S3 answers exactly that with
//! `AuthorizationHeaderMalformed` ("The authorization header is malformed; the region '<signed>'
//! is wrong; expecting '<expected>'"), which fails the resource and rolls the stack back.
//!
//! The reported case deployed a monitoring template carrying an `AWS::S3::Bucket` from a
//! non-`us-east-1` endpoint and got `ROLLBACK_COMPLETE`, the bucket `CREATE_FAILED` with that
//! refusal, on both the create and the rollback's delete.
//!
//! The rows differ along what the rule generalises over — the Region the caller addresses: the
//! default one (the control, which could never show the defect), the Region of the reported case,
//! and two Regions of other geographies. Each row deploys the resources whose provisioning calls
//! another service in that Region (a bucket, through Amazon S3; a role, through IAM), reads the
//! bucket back off Amazon S3 at that Region's own endpoint, and then DELETES the stack, because
//! the delete path makes those same calls again.
//!
//! Nothing is waited out: each stack is polled to the status it settles on.

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_cloudformation_cloudformation::state::status;

use crate::harness::{
    call_in, member, router, settled_stack, stack_event_reasons, xml_blocks, xml_text,
    AMBIENT_ACCESS_KEY_ID, REGION,
};
use crate::stack_lifecycle::{acknowledging_iam, output_value};

/// One row: the Region the caller addresses, and the stack it deploys there.
struct Row {
    case: &'static str,
    region: &'static str,
    stack: &'static str,
}

/// The Regions the rule is read over. `REGION` is the emulator's default and the one every other
/// suite of this target deploys in, so it is the control: a deployment there reaches the same
/// endpoint whether or not the rule holds.
const ROWS: &[Row] = &[
    Row {
        case: "the default Region, where the endpoint and the scope agree either way",
        region: REGION,
        stack: "region-scoped-deploy-default",
    },
    Row {
        case: "the Region of the reported deployment",
        region: "us-west-2",
        stack: "region-scoped-deploy-us-west-2",
    },
    Row {
        case: "a Region of another geography",
        region: "eu-central-1",
        stack: "region-scoped-deploy-eu-central-1",
    },
    Row {
        case: "a Region on the other side of the world",
        region: "ap-southeast-2",
        stack: "region-scoped-deploy-ap-southeast-2",
    },
];

/// The bucket a row declares: one name per row, because a bucket name names one bucket.
fn bucket_of(row: &Row) -> String {
    format!("{}-store", row.stack)
}

/// The template a row deploys: the resources whose provisioning is a call to the service that
/// OWNS them — a bucket, carrying a tag so the deployment makes S3's follow-on call too, and a
/// role, which is IAM's.
fn template(row: &Row) -> String {
    json!({
        "Resources": {
            "Store": {
                "Type": "AWS::S3::Bucket",
                "Properties": {
                    "BucketName": bucket_of(row),
                    "Tags": [{"Key": "Purpose", "Value": "metric-stream-destination"}],
                },
            },
            "StreamRole": {
                "Type": "AWS::IAM::Role",
                "Properties": {
                    "RoleName": format!("{}-role", row.stack),
                    "AssumeRolePolicyDocument": {
                        "Version": "2012-10-17",
                        "Statement": [{
                            "Effect": "Allow",
                            "Principal": {"Service": "streams.metrics.cloudwatch.amazonaws.com"},
                            "Action": "sts:AssumeRole",
                        }],
                    },
                },
            },
        },
        "Outputs": {
            "StoreArn": {"Value": {"Fn::GetAtt": ["Store", "Arn"]}},
        },
    })
    .to_string()
}

/// `GetBucketLocation` for `bucket`, at `region`'s own Amazon S3 endpoint and signed for it — the
/// read a client makes to ask which Region holds the bucket.
async fn bucket_location(
    router: &MultiServiceRouter,
    region: &str,
    bucket: &str,
) -> (u16, String) {
    let host = format!("s3.{region}.amazonaws.com");
    let request = http::Request::builder()
        .method("GET")
        .uri(format!("https://{host}/{bucket}?location"))
        .header("host", &host)
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential={AMBIENT_ACCESS_KEY_ID}/20260101/{region}/s3/\
                 aws4_request, SignedHeaders=host, Signature=0123456789abcdef"
            ),
        )
        .body(bytes::Bytes::new())
        .expect("a well-formed S3 request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let body = String::from_utf8_lossy(&response.into_body()).to_string();
    (status, body)
}

/// What `GetBucketLocation` reports for a bucket in `region`: "Buckets in Region us-east-1 have a
/// LocationConstraint of null", so the default Region is reported as no constraint at all and
/// every other Region as its own name.
fn expected_constraint(region: &str) -> Option<&str> {
    (region != REGION).then_some(region)
}

#[tokio::test]
async fn a_stack_deploys_its_resources_in_the_region_its_caller_addressed() {
    for row in ROWS {
        let case = row.case;
        let router = router();
        let bucket = bucket_of(row);

        let (code, created) = call_in(
            &router,
            row.region,
            "CreateStack",
            &acknowledging_iam(&[
                member("StackName", row.stack),
                member("TemplateBody", &template(row)),
            ]),
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateStack must answer 200, got {code} {created}"
        );

        let described = settled_stack(case, &router, row.region, row.stack).await;
        assert_eq!(
            xml_text(&described, "StackStatus").as_deref(),
            Some(status::CREATE_COMPLETE),
            "case {case:?}: a stack deployed at {}'s endpoint must reach CREATE_COMPLETE, got \
             {described} because {:?}",
            row.region,
            stack_event_reasons(&router, row.region, row.stack).await
        );

        // The bucket really is there, in the Region the caller addressed, and Amazon S3 says so
        // at that Region's own endpoint.
        let (code, located) = bucket_location(&router, row.region, &bucket).await;
        assert_eq!(
            code, 200,
            "case {case:?}: GetBucketLocation({bucket:?}) at {}'s endpoint must answer 200, got \
             {code} {located}",
            row.region
        );
        // The element carries the service's own `xmlns`, so the BLOCK is read rather than a bare
        // `<LocationConstraint>` tag.
        let constraint = xml_blocks(&located, "LocationConstraint")
            .into_iter()
            .next()
            .filter(|text| !text.is_empty());
        assert_eq!(
            constraint.as_deref(),
            expected_constraint(row.region),
            "case {case:?}: expected the bucket to be held in {}, got {located}",
            row.region
        );
        // ...and the stack published the bucket it created.
        let published = output_value(&described, "StoreArn");
        assert_eq!(
            published.as_deref(),
            Some(format!("arn:aws:s3:::{bucket}").as_str()),
            "case {case:?}: expected the stack to publish the created bucket's ARN, got \
             {published:?}"
        );

        // The DELETE makes those same calls again, so a Region that cannot be deployed in cannot
        // be torn down in either.
        let (code, deleted) = call_in(
            &router,
            row.region,
            "DeleteStack",
            &[member("StackName", row.stack)],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: DeleteStack must answer 200, got {code} {deleted}"
        );
        let redescribed = settled_stack(case, &router, row.region, row.stack).await;
        let settled = xml_text(&redescribed, "StackStatus");
        assert!(
            redescribed.is_empty() || settled.as_deref() == Some(status::DELETE_COMPLETE),
            "case {case:?}: the stack must be deleted, got {settled:?} because {:?}",
            stack_event_reasons(&router, row.region, row.stack).await
        );
        let (code, gone) = bucket_location(&router, row.region, &bucket).await;
        assert_eq!(
            code, 404,
            "case {case:?}: the deleted stack's bucket must be gone from Amazon S3, got {code} \
             {gone}"
        );
    }
}
