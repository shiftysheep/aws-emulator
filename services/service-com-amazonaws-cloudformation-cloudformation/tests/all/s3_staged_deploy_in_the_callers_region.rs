// SPDX-License-Identifier: CC0-1.0

//! A deployment whose template is STAGED in Amazon S3, made in the caller's own Region —
//! whichever Region that is.
//!
//! RULE: Amazon S3 authorizes a signed request whose credential-scope Region is the Region of
//! the endpoint it reached, and serves a bucket at the endpoint of the Region the bucket was
//! created in; so the Region is a PARAMETER of every hop a deployment makes through it — the
//! read CloudFormation takes of a caller's `TemplateURL` object is made in the Region of the
//! stack being deployed, and an `AWS::S3::Bucket` the stack declares is created in that same
//! Region — and a deployment outside one fixed Region is served exactly like one inside it.
//!
//! That is what `cdk bootstrap` and `cdk deploy` do: the CLI stages the synthesized template
//! (and its assets) in the bootstrap bucket of the Region it deploys to, then calls
//! `CreateChangeSet` with a `TemplateURL` naming that object and executes the change set, so
//! both halves of the rule are exercised by one deployment.
//!
//! The rows differ along what the rule generalises over: the REGION the whole deployment is
//! made in — the default Region, another Region of the same geography, one of another
//! geography, and one of another hemisphere — none of which may change what the caller
//! observes. Nothing in a row is read out of a recording: each Region is driven through the
//! same two paths and asserted against the same expectations.
//!
//! Every case drives the real request path for BOTH services through one router — the
//! CloudFormation calls over the awsQuery wire and the Amazon S3 calls as a client makes them,
//! each addressed to the Region's own endpoint and signed for it.

use std::time::Instant;

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    call_in, member, router, settled_stack, xml_text, AMBIENT_ACCESS_KEY_ID, SETTLE_DEADLINE,
    SETTLE_POLL_INTERVAL,
};
use crate::stack_resource_provisioning::{s3_in, S3Answer};
use service_com_amazonaws_cloudformation_cloudformation::state::{change_set_status, status};

/// The Regions one deployment each is made in: the default Region (the one every other suite of
/// this target works in), another Region of the same geography, one of another geography, and
/// one of another hemisphere.
const REGIONS: [(&str, &str); 4] = [
    ("the default Region", "us-east-1"),
    ("another Region of the same geography", "us-west-2"),
    ("a Region of another geography", "eu-central-1"),
    ("a Region of another hemisphere", "ap-southeast-2"),
];

/// The `Description` the staged template carries and NO request member does: a stack reporting
/// it can only have come from the object CloudFormation read out of Amazon S3.
const STAGED_DESCRIPTION: &str = "staged in the caller's own Region";

/// The key the template object is staged under, with a prefix of its own — the shape
/// `cdk deploy` stages a synthesized template under.
const TEMPLATE_KEY: &str = "assets/template.json";

/// The logical id of the bucket the staged template declares.
const DECLARED: &str = "Data";

/// The field Amazon S3 reports a bucket's own Region in (the modelled binding of
/// `HeadBucketOutput$BucketRegion`).
const BUCKET_REGION_HEADER: &str = "x-amz-bucket-region";

/// The bucket a client stages its template in, named for the Region it is created in.
fn staging_bucket(region: &str) -> String {
    format!("cfn-staging-{region}")
}

/// The bucket the staged template declares, named for the Region the stack deploys it in.
fn declared_bucket(region: &str) -> String {
    format!("cfn-deployed-{region}")
}

/// The template that deployment stages: one bucket, plus the `Description` only the staged
/// object carries.
fn staged_template(region: &str) -> String {
    json!({
        "Description": STAGED_DESCRIPTION,
        "Resources": {
            DECLARED: {
                "Type": "AWS::S3::Bucket",
                "Properties": {"BucketName": declared_bucket(region)},
            }
        },
    })
    .to_string()
}

/// The `CreateBucketConfiguration` a create outside the default Region carries: a bucket is
/// placed in the Region its create names, and the default Region is the one named by naming
/// none ("if you don't specify a Region, the bucket is created in the US East (N. Virginia)
/// Region", `CreateBucket`).
fn placement(region: &str) -> Vec<u8> {
    match region {
        "us-east-1" => Vec::new(),
        region => format!(
            "<CreateBucketConfiguration xmlns=\"http://s3.amazonaws.com/doc/2006-03-01/\">\
             <LocationConstraint>{region}</LocationConstraint></CreateBucketConfiguration>"
        )
        .into_bytes(),
    }
}

/// One Amazon S3 call at `region`'s own endpoint, signed for that Region, as a client makes it.
async fn s3(
    router: &MultiServiceRouter,
    region: &str,
    method: &str,
    path: &str,
    body: &[u8],
) -> S3Answer {
    s3_in(router, region, AMBIENT_ACCESS_KEY_ID, method, path, body).await
}

/// Stage the template object in a bucket of `region`, as `cdk deploy` publishes it before it
/// creates the change set.
async fn stage_the_template(case: &str, router: &MultiServiceRouter, region: &str) {
    let bucket = staging_bucket(region);
    let created = s3(router, region, "PUT", &format!("/{bucket}"), &placement(region)).await;
    assert_eq!(
        created.status, 200,
        "case {case:?}: the staging bucket must be created in {region} first, got {} {}",
        created.status, created.body
    );
    let staged = s3(
        router,
        region,
        "PUT",
        &format!("/{bucket}/{TEMPLATE_KEY}"),
        staged_template(region).as_bytes(),
    )
    .await;
    assert_eq!(
        staged.status, 200,
        "case {case:?}: the template must be staged in {region} first, got {} {}",
        staged.status, staged.body
    );
}

/// The `TemplateURL` naming that object, in the virtual-hosted REGIONAL form an SDK addressing
/// the Region's endpoint publishes.
fn staged_url(region: &str) -> String {
    format!(
        "https://{}.s3.{region}.amazonaws.com/{TEMPLATE_KEY}",
        staging_bucket(region)
    )
}

/// Look again until the change set `change_set` reports a `Status` that is no longer a creation
/// in flight, and answer that read's body — the CONDITION a client's waiter looks for, never a
/// span of time.
///
/// `pub(crate)` because the other suite about a Region-parameterised read CloudFormation takes of
/// Amazon S3 waits for exactly this condition
/// ([`crate::include_snippet_read_in_the_callers_region`]): the wait is spelled once.
pub(crate) async fn change_set_once_created(
    case: &str,
    router: &MultiServiceRouter,
    region: &str,
    change_set: &str,
) -> String {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let (code, body) = call_in(
            router,
            region,
            "DescribeChangeSet",
            &[member("ChangeSetName", change_set)],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: the change set must be describable, got {code} {body}"
        );
        let reported = xml_text(&body, "Status").unwrap_or_default();
        let in_flight = matches!(
            reported.as_str(),
            change_set_status::CREATE_PENDING | change_set_status::CREATE_IN_PROGRESS
        );
        if !in_flight {
            return body;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the change set to settle, last read {reported:?}"
        );
        tokio::time::sleep(SETTLE_POLL_INTERVAL).await;
    }
}

/// Assert Amazon S3 holds the bucket the stack deployed, in the Region the stack is in: the
/// bucket exists at that Region's endpoint and reports that Region as its own.
async fn assert_bucket_lives_in(case: &str, router: &MultiServiceRouter, region: &str) {
    let bucket = declared_bucket(region);
    let held = s3(router, region, "HEAD", &format!("/{bucket}"), b"").await;
    assert_eq!(
        held.status, 200,
        "case {case:?}: Amazon S3 must hold {bucket} at the {region} endpoint, got {} {}",
        held.status, held.body
    );
    assert_eq!(
        held.header(BUCKET_REGION_HEADER).as_deref(),
        Some(region),
        "case {case:?}: expected {bucket} to live in {region}, got {:?}",
        held.header(BUCKET_REGION_HEADER)
    );
}

/// The `PhysicalResourceId` the stack in `region` reports for its declared bucket.
async fn physical_id_in(
    case: &str,
    router: &MultiServiceRouter,
    region: &str,
    stack: &str,
) -> String {
    let (code, body) = call_in(
        router,
        region,
        "DescribeStackResources",
        &[
            member("StackName", stack),
            member("LogicalResourceId", DECLARED),
        ],
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: DescribeStackResources must answer 200, got {code} {body}"
    );
    xml_text(&body, "PhysicalResourceId").unwrap_or_default()
}

#[tokio::test]
async fn a_change_set_reads_its_staged_template_and_deploys_it_in_the_callers_region() {
    let router = router();
    for (case, region) in REGIONS {
        stage_the_template(case, &router, region).await;
        let stack = format!("staged-deploy-{region}");

        // The change set is created from the object the caller staged — exactly the call
        // `cdk deploy` makes once it has published its assets.
        let (code, body) = call_in(
            &router,
            region,
            "CreateChangeSet",
            &[
                member("StackName", &stack),
                member("ChangeSetName", "staged-deploy"),
                member("ChangeSetType", "CREATE"),
                member("TemplateURL", &staged_url(region)),
            ],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateChangeSet with a staged TemplateURL must be answered in \
             {region}, got {code} {body}"
        );
        let change_set = xml_text(&body, "Id").unwrap_or_default();
        assert!(
            change_set.starts_with(&format!("arn:aws:cloudformation:{region}:")),
            "case {case:?}: expected a change set ARN of {region}, got {change_set:?}"
        );

        let created = change_set_once_created(case, &router, region, &change_set).await;
        assert_eq!(
            xml_text(&created, "Status").as_deref(),
            Some(change_set_status::CREATE_COMPLETE),
            "case {case:?}: expected the plan to be computed from the staged template, got \
             {created}"
        );

        let (code, body) = call_in(
            &router,
            region,
            "ExecuteChangeSet",
            &[member("ChangeSetName", &change_set)],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: ExecuteChangeSet must be answered in {region}, got {code} {body}"
        );

        let settled = settled_stack(case, &router, region, &stack).await;
        assert_eq!(
            xml_text(&settled, "StackStatus").as_deref(),
            Some(status::CREATE_COMPLETE),
            "case {case:?}: expected the staged deployment to complete in {region}, got {:?} \
             because {:?}",
            xml_text(&settled, "StackStatus"),
            xml_text(&settled, "StackStatusReason")
        );
        // The body the stack deployed was the STAGED object's: no request member carried this
        // description.
        assert_eq!(
            xml_text(&settled, "Description").as_deref(),
            Some(STAGED_DESCRIPTION),
            "case {case:?}: expected the stack to report the staged template's description, got \
             {settled}"
        );

        // ... and the bucket that template declared is one Amazon S3 really holds, in the
        // Region the stack was deployed in.
        let physical_id = physical_id_in(case, &router, region, &stack).await;
        assert_eq!(
            physical_id,
            declared_bucket(region),
            "case {case:?}: expected the stack to report the declared bucket, got \
             {physical_id:?}"
        );
        assert_bucket_lives_in(case, &router, region).await;
    }
}

#[tokio::test]
async fn a_stack_created_in_any_region_provisions_its_bucket_in_that_region() {
    let router = router();
    for (case, region) in REGIONS {
        let stack = format!("inline-deploy-{region}");
        let (code, body) = call_in(
            &router,
            region,
            "CreateStack",
            &[
                member("StackName", &stack),
                member("TemplateBody", &staged_template(region)),
            ],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateStack must be answered in {region}, got {code} {body}"
        );

        let settled = settled_stack(case, &router, region, &stack).await;
        assert_eq!(
            xml_text(&settled, "StackStatus").as_deref(),
            Some(status::CREATE_COMPLETE),
            "case {case:?}: expected the create to complete in {region}, got {:?} because {:?}",
            xml_text(&settled, "StackStatus"),
            xml_text(&settled, "StackStatusReason")
        );
        assert_bucket_lives_in(case, &router, region).await;
    }
}
