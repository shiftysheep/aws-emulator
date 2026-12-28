// SPDX-License-Identifier: CC0-1.0

//! The REGION a stack provisions its `AWS::S3::Bucket` in.
//!
//! RULE: a stack is a REGIONAL record, and CloudFormation provisions every resource it declares
//! by calling the owning service in the stack's OWN Region — addressed to, and signed for, that
//! Region — so an `AWS::S3::Bucket` is created where the stack is
//! (`CreateBucketConfiguration$LocationConstraint` naming that Region, and naming none for the
//! Region the unspecified constraint stands for), every follow-up configuration call the provider
//! makes on the created bucket is served there too, and the resource reaches `CREATE_COMPLETE`
//! whichever Region the stack was created in.
//!
//! What the rows span is exactly that Region: the one the unspecified location constraint stands
//! for (where the create carries no constraint at all), another Region of the same partition, one
//! on another continent, and one whose area name is longer. Each is a Region code of the form
//! AWS publishes (`<geography>-<area>-<number>`); the Region the recorded lifecycle used is one
//! row of the table and nothing about the rule is keyed to it.
//!
//! Each case asserts the whole chain a client observes, not only the stack's status: the stack
//! settles `CREATE_COMPLETE`, the bucket resource's own event is `CREATE_COMPLETE`, Amazon S3
//! really holds that bucket at THAT Region's endpoint and reports that Region as the bucket's
//! own, and the sub-resource configuration the template declared — a `PutBucketVersioning` the
//! provider makes on the bucket AFTER the create — reads back, which is the call a provider
//! addressed at another Region than the bucket could not have made.
//!
//! The second case deploys the estate the OAC troubleshooting lifecycle deploys — a bucket, an
//! origin access control and a distribution whose S3 origin uses it — outside the default Region,
//! because that whole estate is unreachable while its bucket cannot be created.

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    call_in, member, router, settled_stack_status, stack_event_reasons, xml_blocks, xml_text,
    AMBIENT_ACCESS_KEY_ID,
};
use service_com_amazonaws_cloudformation_cloudformation::state::status;

/// The logical id the bucket is declared under in every case.
const LOGICAL_ID: &str = "TenantServicesBucket";

/// The versioning state the declaration asks for, applied by the `PutBucketVersioning` the
/// provider makes on the created bucket.
const DECLARED_VERSIONING: &str = "Enabled";

/// The `ResourceStatus` a created resource records, and the one a refused create records — the
/// two the bucket row can carry.
const RESOURCE_CREATED: &str = "CREATE_COMPLETE";

/// The header Amazon S3 reports a bucket's own Region in
/// (`HeadBucketOutput$BucketRegion` is bound to it).
const BUCKET_REGION_HEADER: &str = "x-amz-bucket-region";

/// The Regions the rule is read over, with the bucket each case deploys.
///
/// `located` is what `GetBucketLocation` must report for a bucket in that Region: the Region
/// itself, and NOTHING for the one the unspecified constraint stands for ("buckets in Region
/// us-east-1 have a LocationConstraint of null").
struct Row {
    case: &'static str,
    region: &'static str,
    bucket: &'static str,
    located: Option<&'static str>,
}

const ROWS: &[Row] = &[
    Row {
        case: "the Region the unspecified location constraint stands for",
        region: "us-east-1",
        bucket: "tenant-services-east",
        located: None,
    },
    Row {
        case: "another Region of the same partition",
        region: "us-west-2",
        bucket: "tenant-services-west",
        located: Some("us-west-2"),
    },
    Row {
        case: "a Region on another continent",
        region: "eu-central-1",
        bucket: "tenant-services-europe",
        located: Some("eu-central-1"),
    },
    Row {
        case: "a Region whose area name is longer",
        region: "ap-southeast-2",
        bucket: "tenant-services-pacific",
        located: Some("ap-southeast-2"),
    },
];

/// What one Amazon S3 request answered: the status, the Region the answer reports the bucket in,
/// and the body.
struct S3Answer {
    status: u16,
    bucket_region: Option<String>,
    body: String,
}

/// Drive one Amazon S3 request through the same router at `region`'s own endpoint, signed for
/// that Region — the way a client that knows where the bucket lives addresses it.
async fn s3_in(
    router: &MultiServiceRouter,
    region: &str,
    method: &str,
    path: &str,
) -> S3Answer {
    let host = format!("s3.{region}.amazonaws.com");
    let request = http::Request::builder()
        .method(method)
        .uri(format!("https://{host}{path}"))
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
    let bucket_region = response
        .headers()
        .get(BUCKET_REGION_HEADER)
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
    let body = String::from_utf8_lossy(&response.into_body()).to_string();
    S3Answer {
        status,
        bucket_region,
        body,
    }
}

/// `CreateStack` in `region`, as a client whose SDK is configured for that Region sends it.
async fn create_stack_in(
    router: &MultiServiceRouter,
    region: &str,
    stack: &str,
    template: &str,
) -> (u16, String) {
    call_in(
        router,
        region,
        "CreateStack",
        &[member("StackName", stack), member("TemplateBody", template)],
    )
    .await
}

/// The `ResourceStatus` and `PhysicalResourceId` the stack reports for `logical_id`.
async fn reported_resource(
    case: &str,
    router: &MultiServiceRouter,
    region: &str,
    stack: &str,
    logical_id: &str,
) -> (String, String) {
    let (code, body) = call_in(
        router,
        region,
        "DescribeStackResource",
        &[
            member("StackName", stack),
            member("LogicalResourceId", logical_id),
        ],
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: the {logical_id} record must be readable, got {code} {body}"
    );
    (
        xml_text(&body, "ResourceStatus").unwrap_or_default(),
        xml_text(&body, "PhysicalResourceId").unwrap_or_default(),
    )
}

/// The template one Region's case deploys: the bucket, with a sub-resource configuration the
/// provider applies to it by a call of its own after the create.
fn bucket_template(bucket: &str) -> String {
    json!({
        "Resources": {
            LOGICAL_ID: {
                "Type": "AWS::S3::Bucket",
                "Properties": {
                    "BucketName": bucket,
                    "VersioningConfiguration": {"Status": DECLARED_VERSIONING},
                },
            },
        },
        "Outputs": {"Bucket": {"Value": {"Ref": LOGICAL_ID}}},
    })
    .to_string()
}

#[tokio::test]
async fn a_declared_bucket_is_created_in_the_region_its_stack_was_created_in() {
    for row in ROWS {
        let Row {
            case,
            region,
            bucket,
            located,
        } = row;
        let router = router();
        let stack = "bucket-in-the-stacks-region";

        let (code, body) = create_stack_in(&router, region, stack, &bucket_template(bucket)).await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateStack must answer 200, got {code} {body}"
        );

        let settled = settled_stack_status(case, &router, region, stack).await;
        if settled != status::CREATE_COMPLETE {
            let recorded = stack_event_reasons(&router, region, stack).await;
            panic!(
                "case {case:?}: the stack must reach {}, got {settled:?}; the stack recorded \
                 {recorded:?}",
                status::CREATE_COMPLETE
            );
        }

        let (resource_status, physical_id) =
            reported_resource(case, &router, region, stack, LOGICAL_ID).await;
        assert_eq!(
            resource_status, RESOURCE_CREATED,
            "case {case:?}: the bucket resource must be {RESOURCE_CREATED}, got \
             {resource_status:?}"
        );
        assert_eq!(
            physical_id, *bucket,
            "case {case:?}: the stack must report the bucket it created, got {physical_id:?}"
        );

        // Amazon S3 really holds that bucket, at THAT Region's endpoint, and reports that Region
        // as the bucket's own.
        let held = s3_in(&router, region, "HEAD", &format!("/{bucket}")).await;
        assert_eq!(
            held.status, 200,
            "case {case:?}: Amazon S3 must hold {bucket} at the {region} endpoint, got {} {}",
            held.status, held.body
        );
        assert_eq!(
            held.bucket_region.as_deref(),
            Some(*region),
            "case {case:?}: the bucket must be reported in {region}, got {:?}",
            held.bucket_region
        );

        // ...and the location document reports the same Region, which is what a client asking
        // where the bucket lives reads.
        let location = s3_in(&router, region, "GET", &format!("/{bucket}?location")).await;
        assert_eq!(
            location.status, 200,
            "case {case:?}: GetBucketLocation must answer 200, got {} {}",
            location.status, location.body
        );
        let reported = xml_blocks(&location.body, "LocationConstraint")
            .into_iter()
            .next()
            .filter(|text| !text.trim().is_empty());
        assert_eq!(
            reported.as_deref(),
            *located,
            "case {case:?}: the location document must report {located:?}, got {reported:?} in {}",
            location.body
        );

        // ...and the configuration call the provider made on the created bucket was served there
        // too: the versioning the template declared reads back.
        let versioning = s3_in(&router, region, "GET", &format!("/{bucket}?versioning")).await;
        assert_eq!(
            versioning.status, 200,
            "case {case:?}: GetBucketVersioning must answer 200, got {} {}",
            versioning.status, versioning.body
        );
        assert_eq!(
            xml_text(&versioning.body, "Status").as_deref(),
            Some(DECLARED_VERSIONING),
            "case {case:?}: the declared versioning must read back, got {}",
            versioning.body
        );
    }
}

/// The origin the distribution of the estate case serves from, and the access control it signs
/// its origin requests with.
const ORIGIN_ID: &str = "the-bucket";
const OAC_LOGICAL_ID: &str = "TenantServicesOac";
const DISTRIBUTION_LOGICAL_ID: &str = "TenantServicesDistribution";

/// The AWS-managed cache policy id a `DefaultCacheBehavior` names, which it must carry one of
/// beside `ForwardedValues`.
const MANAGED_CACHING_OPTIMIZED: &str = "658327ea-f89d-4fab-a63d-7e88639e58f6";

/// The estate the OAC lifecycle deploys: a bucket, an origin access control, and a distribution
/// whose S3 origin is that bucket's own regional address behind that control.
fn estate_template(bucket: &str) -> String {
    json!({
        "Resources": {
            LOGICAL_ID: {
                "Type": "AWS::S3::Bucket",
                "Properties": {"BucketName": bucket},
            },
            OAC_LOGICAL_ID: {
                "Type": "AWS::CloudFront::OriginAccessControl",
                "Properties": {
                    "OriginAccessControlConfig": {
                        "Name": "tenant-services-origin-access",
                        "SigningProtocol": "sigv4",
                        "SigningBehavior": "always",
                        "OriginAccessControlOriginType": "s3",
                    },
                },
            },
            DISTRIBUTION_LOGICAL_ID: {
                "Type": "AWS::CloudFront::Distribution",
                "Properties": {
                    "DistributionConfig": {
                        "Enabled": true,
                        "Comment": "the tenant services estate",
                        "Origins": [{
                            "Id": ORIGIN_ID,
                            "DomainName": {"Fn::GetAtt": [LOGICAL_ID, "RegionalDomainName"]},
                            "S3OriginConfig": {"OriginAccessIdentity": ""},
                            "OriginAccessControlId": {"Ref": OAC_LOGICAL_ID},
                        }],
                        "DefaultCacheBehavior": {
                            "TargetOriginId": ORIGIN_ID,
                            "ViewerProtocolPolicy": "redirect-to-https",
                            "CachePolicyId": MANAGED_CACHING_OPTIMIZED,
                        },
                    },
                },
            },
        },
        "Outputs": {"Bucket": {"Value": {"Ref": LOGICAL_ID}}},
    })
    .to_string()
}

#[tokio::test]
async fn the_origin_access_control_estate_deploys_in_the_region_its_stack_was_created_in() {
    // The same Region span the rule is read over above, narrowed to the default Region and one
    // outside it: what this case adds is the ESTATE, not another Region.
    let rows: [(&str, &str, &str); 2] = [
        (
            "the Region the unspecified location constraint stands for",
            "us-east-1",
            "tenant-estate-east",
        ),
        ("another Region of the same partition", "us-west-2", "tenant-estate-west"),
    ];
    for (case, region, bucket) in rows {
        let router = router();
        let stack = "oac-estate-in-the-stacks-region";

        let (code, body) = create_stack_in(&router, region, stack, &estate_template(bucket)).await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateStack must answer 200, got {code} {body}"
        );

        let settled = settled_stack_status(case, &router, region, stack).await;
        if settled != status::CREATE_COMPLETE {
            let recorded = stack_event_reasons(&router, region, stack).await;
            panic!(
                "case {case:?}: the estate must reach {}, got {settled:?}; the stack recorded \
                 {recorded:?}",
                status::CREATE_COMPLETE
            );
        }

        for logical_id in [LOGICAL_ID, OAC_LOGICAL_ID, DISTRIBUTION_LOGICAL_ID] {
            let (resource_status, physical_id) =
                reported_resource(case, &router, region, stack, logical_id).await;
            assert_eq!(
                resource_status, RESOURCE_CREATED,
                "case {case:?}: {logical_id} must be {RESOURCE_CREATED}, got {resource_status:?}"
            );
            assert!(
                !physical_id.is_empty(),
                "case {case:?}: {logical_id} must publish the resource it created, got \
                 {physical_id:?}"
            );
        }

        let held = s3_in(&router, region, "HEAD", &format!("/{bucket}")).await;
        assert_eq!(
            held.status, 200,
            "case {case:?}: the origin bucket must be held at the {region} endpoint, got {} {}",
            held.status, held.body
        );
        assert_eq!(
            held.bucket_region.as_deref(),
            Some(region),
            "case {case:?}: the origin bucket must be reported in {region}, got {:?}",
            held.bucket_region
        );
    }
}
