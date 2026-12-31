// SPDX-License-Identifier: CC0-1.0

//! The toolkit staging estate a bootstrap installs, deployed in the REGION the bootstrap
//! addressed.
//!
//! RULE under test: **a stack is a Regional record, and CloudFormation provisions every resource
//! it declares by calling the owning service at the endpoint of — and signed for — the stack's own
//! Region. So a bucket a stack creates comes into being in THAT Region, every follow-up call its
//! provider makes on the bucket it just created is served there, and a client addressing that
//! bucket at that Region's endpoint under a credential scope naming that Region is answered about
//! the bucket. Amazon S3 refuses a request for its authorization header only when the Region its
//! SigV4 credential scope names differs from the Region of the endpoint it reached, which for a
//! bucket is the Region the bucket itself lives in.**
//!
//! Why this estate: the staging estate is the whole of what a toolkit bootstrap installs — a key,
//! the staging bucket encrypted under it, its public-access block and its bucket policy — and a
//! bucket whose Region is not the Region of the call that created it fails the FIRST follow-up
//! call the provider makes on it and the delete that rolls the resource back, so the toolkit stack
//! never reaches a `*_COMPLETE` status and no asset can be staged at all. That is one composite
//! estate rather than a single bucket: the key, the bucket and the policy are three resources of
//! two services, each reached in the stack's Region.
//!
//! The rows differ along what the rule generalises over: the REGION the stack is created in — the
//! one the unspecified location constraint stands for (where a created bucket carries no
//! `CreateBucketConfiguration$LocationConstraint` at all, so the defect could never show), the
//! Region of the recorded bootstrap, and two Regions of other geographies. The qualifier differs
//! per row only so that each row's bucket is a bucket of its own; nothing is keyed to it.
//!
//! Each row asserts the whole chain: the stack settles `CREATE_COMPLETE`, the staging bucket is
//! named for the Region it was deployed in, Amazon S3 holds it AT that Region's endpoint and
//! reports that Region as the bucket's own, each sub-resource the toolkit declares reads back
//! there, and the stack's DELETE — which addresses the bucket again, the other half of the
//! recorded refusal — removes it.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    call_in, member, router, settled_stack, stack_event_reasons, xml_blocks, xml_text,
    AMBIENT_ACCESS_KEY_ID,
};
use crate::stack_lifecycle::{output_value, ACCOUNT_ID, REGION};
use crate::stack_resource_provisioning::{s3_in, S3Answer};
use service_com_amazonaws_cloudformation_cloudformation::state::{resource_status, status};

/// The logical ids the toolkit template declares.
const KEY: &str = "FileAssetsBucketEncryptionKey";
const BUCKET: &str = "StagingBucket";
const BUCKET_POLICY: &str = "StagingBucketPolicy";

/// The algorithm the toolkit names for its staging bucket's default encryption.
const KMS_ALGORITHM: &str = "aws:kms";

/// The statement id the toolkit's own bucket policy carries, which is what the policy read back
/// off Amazon S3 is recognised by.
const POLICY_STATEMENT_ID: &str = "AllowSSLRequestsOnly";

/// The header Amazon S3 reports a bucket's own Region in (`HeadBucketOutput$BucketRegion` is
/// bound to it), which is how an answer states which Region serves the bucket.
const BUCKET_REGION_HEADER: &str = "x-amz-bucket-region";

/// The error code Amazon S3 answers a request whose credential scope names another Region than the
/// endpoint it reached — the refusal the recorded bootstrap earned, which no row may earn.
const MALFORMED_AUTHORIZATION_HEADER: &str = "AuthorizationHeaderMalformed";

/// One row: the Region the bootstrap addresses, and the qualifier its staging bucket is named
/// from.
struct Row {
    case: &'static str,
    region: &'static str,
    qualifier: &'static str,
}

const ROWS: &[Row] = &[
    Row {
        case: "the Region the unspecified location constraint stands for",
        region: REGION,
        qualifier: "qbootstrapeast",
    },
    Row {
        case: "the Region of the recorded bootstrap",
        region: "us-west-2",
        qualifier: "qbootstrapwest",
    },
    Row {
        case: "a Region on another continent",
        region: "eu-central-1",
        qualifier: "qbootstrapeurope",
    },
    Row {
        case: "a Region on the other side of the world",
        region: "ap-southeast-2",
        qualifier: "qbootstrappacific",
    },
];

/// The bucket a row's toolkit stack stages assets in: the name the toolkit composes from the
/// qualifier, the account and the Region the stack is deployed in.
fn staging_bucket(row: &Row) -> String {
    format!(
        "cdk-{}-assets-{ACCOUNT_ID}-{}",
        row.qualifier, row.region
    )
}

/// The key policy the toolkit gives the key it creates: the account's own identities may use it,
/// which is what lets a publishing caller write under it.
fn key_policy() -> Value {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Sid": "Default",
            "Effect": "Allow",
            "Principal": {"AWS": {"Ref": "AWS::AccountId"}},
            "Action": "kms:*",
            "Resource": "*",
        }],
    })
}

/// The toolkit staging estate, as a bootstrap's own template declares it: the encryption key, the
/// staging bucket named from the qualifier and the deployed Region and encrypted under that key,
/// and the bucket policy that denies plaintext access to it.
///
/// `DeletionPolicy: Retain` is deliberately NOT declared here, as it is on a real toolkit stack:
/// the stack's delete is what addresses the created bucket a second time, which is the other half
/// of the recorded refusal, so the rows let the stack take its bucket away again.
fn toolkit_template() -> String {
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Description": "The toolkit stack a bootstrap installs",
        "Parameters": {
            "Qualifier": {"Type": "String"},
        },
        "Resources": {
            KEY: {
                "Type": "AWS::KMS::Key",
                "Properties": {"KeyPolicy": key_policy()},
            },
            BUCKET: {
                "Type": "AWS::S3::Bucket",
                "Properties": {
                    "BucketName": {
                        "Fn::Sub": "cdk-${Qualifier}-assets-${AWS::AccountId}-${AWS::Region}",
                    },
                    "AccessControl": "Private",
                    "BucketEncryption": {
                        "ServerSideEncryptionConfiguration": [{
                            "ServerSideEncryptionByDefault": {
                                "SSEAlgorithm": KMS_ALGORITHM,
                                "KMSMasterKeyID": {"Fn::Sub": format!("${{{KEY}.Arn}}")},
                            },
                        }],
                    },
                    "PublicAccessBlockConfiguration": {
                        "BlockPublicAcls": true,
                        "BlockPublicPolicy": true,
                        "IgnorePublicAcls": true,
                        "RestrictPublicBuckets": true,
                    },
                    "VersioningConfiguration": {"Status": "Enabled"},
                },
            },
            BUCKET_POLICY: {
                "Type": "AWS::S3::BucketPolicy",
                "Properties": {
                    "Bucket": {"Ref": BUCKET},
                    "PolicyDocument": {
                        "Id": "AccessControl",
                        "Version": "2012-10-17",
                        "Statement": [{
                            "Sid": POLICY_STATEMENT_ID,
                            "Action": "s3:*",
                            "Effect": "Deny",
                            "Principal": "*",
                            "Resource": [
                                {"Fn::Sub": format!("${{{BUCKET}.Arn}}")},
                                {"Fn::Sub": format!("${{{BUCKET}.Arn}}/*")},
                            ],
                            "Condition": {"Bool": {"aws:SecureTransport": "false"}},
                        }],
                    },
                },
            },
        },
        "Outputs": {
            "BucketName": {"Value": {"Ref": BUCKET}},
            "KeyArn": {"Value": {"Fn::GetAtt": [KEY, "Arn"]}},
        },
    })
    .to_string()
}

/// One Amazon S3 request of this suite: addressed at `region`'s own endpoint and signed for that
/// same Region, as the account's own published credential — the way a client that knows where the
/// bucket lives addresses it. The target's one S3 caller, parameterised by Region.
async fn s3(
    router: &MultiServiceRouter,
    region: &str,
    method: &str,
    path: &str,
) -> S3Answer {
    s3_in(router, region, AMBIENT_ACCESS_KEY_ID, method, path, &[]).await
}

/// The `(LogicalResourceId, ResourceStatus)` pairs the stack reports, so a failure names the
/// resource that did not come up.
async fn resource_statuses(
    router: &MultiServiceRouter,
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

/// Assert that `answer` is not Amazon S3's refusal of a credential scope naming the wrong Region —
/// the recorded symptom, whose sentence names two Regions.
fn assert_not_refused_for_its_region(case: &str, what: &str, answer: &S3Answer) {
    assert!(
        !answer.body.contains(MALFORMED_AUTHORIZATION_HEADER),
        "case {case:?}: {what} must be answered about the bucket rather than refused for its \
         authorization header, got HTTP {} with {}",
        answer.status,
        answer.body
    );
}

#[tokio::test]
async fn the_toolkit_staging_estate_is_served_in_the_region_it_was_bootstrapped_in() {
    for row in ROWS {
        let Row {
            case,
            region,
            qualifier,
        } = row;
        let router = router();
        let stack = format!("toolkit-staging-{region}");
        let bucket = staging_bucket(row);

        let (code, created) = call_in(
            &router,
            region,
            "CreateStack",
            &[
                member("StackName", &stack),
                member("TemplateBody", &toolkit_template()),
                member("Parameters.member.1.ParameterKey", "Qualifier"),
                member("Parameters.member.1.ParameterValue", qualifier),
            ],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateStack must answer 200, got {code} {created}"
        );

        let described = settled_stack(case, &router, region, &stack).await;
        let reached = xml_text(&described, "StackStatus").unwrap_or_default();
        assert_eq!(
            reached,
            status::CREATE_COMPLETE,
            "case {case:?}: the toolkit stack must reach {}, got {reached:?} with the resources \
             {:?} because {:?}",
            status::CREATE_COMPLETE,
            resource_statuses(&router, region, &stack).await,
            stack_event_reasons(&router, region, &stack).await
        );
        for (logical, reported) in resource_statuses(&router, region, &stack).await {
            assert_eq!(
                reported,
                resource_status::CREATE_COMPLETE,
                "case {case:?}: expected {logical} to be created, got {reported:?}"
            );
        }

        // The staging bucket the stack published is the one the toolkit composes for the Region it
        // was deployed in.
        let published = output_value(&described, "BucketName");
        assert_eq!(
            published.as_deref(),
            Some(bucket.as_str()),
            "case {case:?}: expected the stack to publish {bucket:?}, got {published:?}"
        );

        // Amazon S3 holds that bucket AT that Region's endpoint, under a scope naming that Region,
        // and reports that Region as the bucket's own.
        let held = s3(&router, region, "HEAD", &format!("/{bucket}")).await;
        assert_not_refused_for_its_region(case, "HeadBucket", &held);
        assert_eq!(
            held.status, 200,
            "case {case:?}: Amazon S3 must hold {bucket} at the {region} endpoint, got HTTP {} \
             with {}",
            held.status, held.body
        );
        assert_eq!(
            held.header(BUCKET_REGION_HEADER).as_deref(),
            Some(*region),
            "case {case:?}: the bucket must be reported in {region}, got {:?}",
            held.header(BUCKET_REGION_HEADER)
        );

        // ...and the location document reports the same Region: "buckets in Region us-east-1 have
        // a LocationConstraint of null", so the default Region is reported as no constraint at all
        // and every other Region as its own name.
        let located = s3(&router, region, "GET", &format!("/{bucket}?location")).await;
        assert_eq!(
            located.status, 200,
            "case {case:?}: GetBucketLocation must answer 200, got HTTP {} with {}",
            located.status, located.body
        );
        let constraint = xml_blocks(&located.body, "LocationConstraint")
            .into_iter()
            .next()
            .filter(|text| !text.trim().is_empty());
        let expected = (*region != REGION).then_some(*region);
        assert_eq!(
            constraint.as_deref(),
            expected,
            "case {case:?}: the location document must report {expected:?}, got {}",
            located.body
        );

        // Every follow-up call the provider made on the bucket it had just created was served
        // there too: the encryption under the key THIS stack minted, the public-access block, the
        // versioning, and the policy the sibling resource attached.
        let key_arn = output_value(&described, "KeyArn").unwrap_or_default();
        assert!(
            key_arn.contains(&format!(":{region}:")),
            "case {case:?}: the key the stack created must be a key of {region}, got {key_arn:?}"
        );
        let encrypted = s3(&router, region, "GET", &format!("/{bucket}?encryption")).await;
        assert_not_refused_for_its_region(case, "GetBucketEncryption", &encrypted);
        assert_eq!(
            (
                encrypted.status,
                xml_text(&encrypted.body, "SSEAlgorithm"),
                xml_text(&encrypted.body, "KMSMasterKeyID"),
            ),
            (
                200,
                Some(KMS_ALGORITHM.to_string()),
                Some(key_arn.clone()),
            ),
            "case {case:?}: expected the declared default encryption on the staging bucket, got \
             HTTP {} with {}",
            encrypted.status,
            encrypted.body
        );
        let blocked = s3(
            &router,
            region,
            "GET",
            &format!("/{bucket}?publicAccessBlock"),
        )
        .await;
        assert_not_refused_for_its_region(case, "GetPublicAccessBlock", &blocked);
        assert_eq!(
            (blocked.status, xml_text(&blocked.body, "BlockPublicAcls")),
            (200, Some("true".to_string())),
            "case {case:?}: expected the declared public-access block, got HTTP {} with {}",
            blocked.status,
            blocked.body
        );
        let versioned = s3(&router, region, "GET", &format!("/{bucket}?versioning")).await;
        assert_eq!(
            (versioned.status, xml_text(&versioned.body, "Status")),
            (200, Some("Enabled".to_string())),
            "case {case:?}: expected the declared versioning, got HTTP {} with {}",
            versioned.status,
            versioned.body
        );
        let policy = s3(&router, region, "GET", &format!("/{bucket}?policy")).await;
        assert_not_refused_for_its_region(case, "GetBucketPolicy", &policy);
        assert!(
            policy.status == 200 && policy.body.contains(POLICY_STATEMENT_ID),
            "case {case:?}: expected the toolkit's bucket policy on the staging bucket, got HTTP \
             {} with {}",
            policy.status,
            policy.body
        );

        // And the stack's DELETE addresses the bucket again, at that same endpoint: the half of
        // the recorded refusal that left a bucket the provider could not take away.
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
        let left = settled_stack(case, &router, region, &stack).await;
        let settled = xml_text(&left, "StackStatus");
        assert!(
            left.is_empty() || settled.as_deref() == Some(status::DELETE_COMPLETE),
            "case {case:?}: the toolkit stack must be deleted, got {settled:?} with the resources \
             {:?} because {:?}",
            resource_statuses(&router, region, &stack).await,
            stack_event_reasons(&router, region, &stack).await
        );
        let gone = s3(&router, region, "HEAD", &format!("/{bucket}")).await;
        assert_not_refused_for_its_region(case, "the HeadBucket after the delete", &gone);
        assert_eq!(
            gone.status, 404,
            "case {case:?}: the deleted stack's staging bucket must be gone, got HTTP {} with {}",
            gone.status, gone.body
        );
    }
}
