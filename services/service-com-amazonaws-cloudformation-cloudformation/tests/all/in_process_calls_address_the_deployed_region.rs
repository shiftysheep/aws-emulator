// SPDX-License-Identifier: CC0-1.0

//! WHERE this service addresses the calls it makes to the other services of this emulator
//! while it deploys a stack, end to end over the awsQuery wire.
//!
//! RULE under test: **a call CloudFormation makes to another service on a caller's behalf is
//! addressed at the endpoint of the REGION the stack operation is running in, so the host it
//! reaches and the SigV4 credential scope it is signed under name the same Region. The Region
//! in a credential scope is part of the signing key, so a service that reads a scope naming
//! another Region than the endpoint the request arrived at answers that the request cannot
//! have been signed for that endpoint at all — Amazon S3's `AuthorizationHeaderMalformed`,
//! "the authorization header is malformed; the region '<signed for>' is wrong; expecting
//! '<the endpoint's>'". A deployment whose calls are addressed at one fixed Region's endpoint
//! therefore fails every resource it has to address AGAIN after creating it, in every Region
//! but that one.**
//!
//! Why it matters: an `AWS::S3::Bucket` is created by one call and configured by a call per
//! sub-resource the declaration states — its tag set, its versioning, its public-access block
//! — each addressing the bucket that now exists, and its removal addresses it too. Those
//! follow-up calls are what a mis-addressed endpoint refuses, so a stack deployed outside the
//! one Region came up, failed its own bucket and rolled back, with the object store's sentence
//! about an authorization header as the only trace — while the same template in that one
//! Region deployed cleanly.
//!
//! The rows differ along what the rule generalises over: the REGION the stack is deployed in —
//! the Region these suites deploy in, where a created bucket carries no
//! `CreateBucketConfiguration$LocationConstraint` at all ("buckets in Region us-east-1 have a
//! LocationConstraint of null"), and three Regions where that constraint is stated, one per
//! other continent this emulator's clients use. Every row deploys the same declaration and is
//! held to the same assertions, so what a row can differ in is the Region alone.
//!
//! Both of this service's SDK-client doors are exercised by that declaration: Amazon S3 for the
//! bucket and IAM for the role, which is why the role is read back in the service that owns it
//! rather than only off the stack's outputs.

use serde_json::json;

use crate::harness::{call_in, settled_stack as settled_stack_in, AMBIENT_ACCESS_KEY_ID};
use crate::stack_lifecycle::{iam, member, router, xml_blocks, xml_text, ACCOUNT_ID, REGION};
use crate::stack_resource_provisioning::s3_in;

/// One Amazon S3 request of this suite, addressed at and signed for `region`'s own endpoint as
/// the account's own published credential — the target's one S3 caller
/// ([`crate::stack_resource_provisioning::s3_in`]) with the principal every call here speaks
/// for.
async fn s3(
    router: &smithy_server_runtime::MultiServiceRouter,
    region: &str,
    method: &str,
    path: &str,
) -> crate::stack_resource_provisioning::S3Answer {
    s3_in(router, region, AMBIENT_ACCESS_KEY_ID, method, path, &[]).await
}
use service_com_amazonaws_cloudformation_cloudformation::state::{resource_status, status};

/// The `Capabilities` a create whose template names an IAM role under a name of its own has to
/// acknowledge ("if you have IAM resources with custom names, you must specify
/// CAPABILITY_NAMED_IAM").
const NAMED_IAM: &str = "CAPABILITY_NAMED_IAM";

/// The Regions the rows deploy in: the one these suites deploy in, and three where a created
/// bucket carries a location constraint of its own.
const REGIONS: [&str; 4] = [REGION, "us-west-2", "eu-central-1", "ap-southeast-2"];

/// The tag the template puts on the bucket itself, which is applied by a `PutBucketTagging` on
/// the bucket the create had just made — one of the follow-up calls the rule is about.
const BUCKET_TAG_KEY: &str = "purpose";
const BUCKET_TAG_VALUE: &str = "export-destination";

/// The tag the CREATE carries for the whole stack, which CloudFormation propagates to the
/// resources it creates — so it reaches the bucket through that same call.
const STACK_TAG_KEY: &str = "owner";
const STACK_TAG_VALUE: &str = "deployed-region-suite";

/// The logical ids the template declares.
const BUCKET: &str = "GoodBucket";
const ROLE: &str = "ExportRole";

/// The names the stack, the bucket and the role carry in `region`, so every row is an estate of
/// its own on the one engine and nothing a row deploys can be mistaken for another row's.
fn names(region: &str) -> (String, String, String) {
    (
        format!("addressed-region-{region}"),
        format!("addressed-region-{region}-bucket"),
        format!("addressed-region-{region}-role"),
    )
}

/// The declaration every row deploys: a bucket whose own sub-resources have to be configured on
/// the bucket the create made, and a role in the other service this deployment calls.
fn template(bucket: &str, role: &str) -> String {
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": {
            BUCKET: {
                "Type": "AWS::S3::Bucket",
                "Properties": {
                    "BucketName": bucket,
                    "Tags": [{"Key": BUCKET_TAG_KEY, "Value": BUCKET_TAG_VALUE}],
                    "VersioningConfiguration": {"Status": "Enabled"},
                    "PublicAccessBlockConfiguration": {
                        "BlockPublicAcls": true,
                        "BlockPublicPolicy": true,
                        "IgnorePublicAcls": true,
                        "RestrictPublicBuckets": true,
                    },
                },
            },
            ROLE: {
                "Type": "AWS::IAM::Role",
                "Properties": {
                    "RoleName": role,
                    "AssumeRolePolicyDocument": {
                        "Version": "2012-10-17",
                        "Statement": [{
                            "Effect": "Allow",
                            "Principal": {"Service": "export.rds.amazonaws.com"},
                            "Action": "sts:AssumeRole",
                        }],
                    },
                },
            },
        },
        "Outputs": {
            "BucketName": {"Value": {"Ref": BUCKET}},
            "RoleArn": {"Value": {"Fn::GetAtt": [ROLE, "Arn"]}},
        },
    })
    .to_string()
}

/// The `(LogicalResourceId, ResourceStatus)` pairs the stack reports, so a failure names the
/// resource that did not come up.
async fn resource_statuses(
    router: &smithy_server_runtime::MultiServiceRouter,
    region: &str,
    stack: &str,
) -> Vec<(String, String)> {
    let (_, body) = call_in(
        router,
        region,
        "DescribeStackResources",
        &[member("StackName", stack)],
    )
    .await;
    xml_blocks(&body, "member")
        .iter()
        .map(|entry| {
            (
                xml_text(entry, "LogicalResourceId").unwrap_or_default(),
                xml_text(entry, "ResourceStatus").unwrap_or_default(),
            )
        })
        .collect()
}

#[tokio::test]
async fn a_stack_is_deployed_in_the_region_it_was_submitted_in() {
    for region in REGIONS {
        let case = region;
        let (stack, bucket, role) = names(region);
        let router = router();

        // ---- the deployment itself ----
        let (code, created) = call_in(
            &router,
            region,
            "CreateStack",
            &[
                member("StackName", &stack),
                member("TemplateBody", &template(&bucket, &role)),
                member("Capabilities.member.1", NAMED_IAM),
                member("Tags.member.1.Key", STACK_TAG_KEY),
                member("Tags.member.1.Value", STACK_TAG_VALUE),
            ],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateStack must answer 200, got {code} {created}"
        );
        let described = settled_stack_in(case, &router, region, &stack).await;
        let reached = xml_text(&described, "StackStatus").unwrap_or_default();
        assert_eq!(
            reached,
            status::CREATE_COMPLETE,
            "case {case:?}: expected the deploy to complete, got {reached:?} with the resources \
             {:?} and {described}",
            resource_statuses(&router, region, &stack).await
        );
        for (logical, reported) in resource_statuses(&router, region, &stack).await {
            assert_eq!(
                reported,
                resource_status::CREATE_COMPLETE,
                "case {case:?}: expected {logical} to be created, got {reported:?}"
            );
        }

        // ---- the object store holds the bucket, in the Region the stack was deployed in ----
        let located = s3(&router, region, "GET", &format!("/{bucket}?location")).await;
        assert_eq!(
            located.status, 200,
            "case {case:?}: expected the object store to answer for the deployed bucket at that \
             Region's endpoint, got HTTP {} with {}",
            located.status, located.body
        );
        let constraint = xml_blocks(&located.body, "LocationConstraint")
            .into_iter()
            .next()
            .unwrap_or_default();
        let expected_constraint = match region == REGION {
            // "Buckets in Region us-east-1 have a LocationConstraint of null."
            true => String::new(),
            false => region.to_string(),
        };
        assert_eq!(
            constraint, expected_constraint,
            "case {case:?}: expected the bucket's location constraint to be \
             {expected_constraint:?}, got {}",
            located.body
        );

        // ---- and every sub-resource the declaration states was applied to THAT bucket ----
        let tagged = s3(&router, region, "GET", &format!("/{bucket}?tagging")).await;
        assert_eq!(
            tagged.status, 200,
            "case {case:?}: expected the deployed bucket's tag set to be readable, got HTTP {} \
             with {}",
            tagged.status, tagged.body
        );
        for (key, value) in [
            (BUCKET_TAG_KEY, BUCKET_TAG_VALUE),
            (STACK_TAG_KEY, STACK_TAG_VALUE),
        ] {
            let carried = xml_blocks(&tagged.body, "Tag").iter().any(|entry| {
                xml_text(entry, "Key").as_deref() == Some(key)
                    && xml_text(entry, "Value").as_deref() == Some(value)
            });
            assert!(
                carried,
                "case {case:?}: expected the deployed bucket to carry {key}={value}, got {}",
                tagged.body
            );
        }
        let versioning = s3(&router, region, "GET", &format!("/{bucket}?versioning")).await;
        assert_eq!(
            (versioning.status, xml_text(&versioning.body, "Status")),
            (200, Some("Enabled".to_string())),
            "case {case:?}: expected the declared versioning on the deployed bucket, got HTTP {} \
             with {}",
            versioning.status,
            versioning.body
        );
        let blocked = s3(
            &router,
            region,
            "GET",
            &format!("/{bucket}?publicAccessBlock"),
        )
        .await;
        assert_eq!(
            (blocked.status, xml_text(&blocked.body, "BlockPublicAcls")),
            (200, Some("true".to_string())),
            "case {case:?}: expected the declared public-access block on the deployed bucket, got \
             HTTP {} with {}",
            blocked.status,
            blocked.body
        );

        // ---- the other service this deployment calls holds what it was asked to create ----
        let (code, read) = iam(&router, "GetRole", &[("RoleName", &role)]).await;
        assert_eq!(
            code, 200,
            "case {case:?}: expected IAM to hold the role the stack created, got {code} {read}"
        );
        assert_eq!(
            xml_text(&read, "Arn").as_deref(),
            Some(format!("arn:aws:iam::{ACCOUNT_ID}:role/{role}").as_str()),
            "case {case:?}: expected the role IAM minted for the declaration, got {read}"
        );

        // ---- and the removal addresses the bucket at that same endpoint ----
        let (code, asked) = call_in(
            &router,
            region,
            "DeleteStack",
            &[member("StackName", &stack)],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: DeleteStack must answer 200, got {code} {asked}"
        );
        let left = settled_stack_in(case, &router, region, &stack).await;
        assert_eq!(
            left,
            String::new(),
            "case {case:?}: expected the deletion to conclude and the stack to be resolvable by \
             name no longer, got {left} with the resources {:?}",
            resource_statuses(&router, region, &stack).await
        );
        let gone = s3(&router, region, "HEAD", &format!("/{bucket}")).await;
        assert_eq!(
            gone.status, 404,
            "case {case:?}: expected the object store to hold the deleted stack's bucket no \
             longer, got HTTP {}",
            gone.status
        );
    }
}
