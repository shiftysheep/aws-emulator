// SPDX-License-Identifier: CC0-1.0

//! The estates whose Amazon S3 bucket is consumed by Amazon API Gateway and Amazon CloudFront,
//! deployed — and UPDATED — in the Region the stack itself was created in.
//!
//! RULE: a stack is a REGIONAL record, and CloudFormation provisions every resource a template
//! declares by calling the owning service in the stack's OWN Region, addressed to and signed for
//! that Region — on an update exactly as on a create. So a template whose bucket is read back by
//! the resources declared beside it (an API Gateway method integrating with that bucket under a
//! role API Gateway may assume, a CloudFront distribution serving that bucket as its origin)
//! settles `CREATE_COMPLETE`, and an update that points such a reference at ANOTHER bucket of the
//! same stack settles `UPDATE_COMPLETE`, whichever Region the stack lives in.
//!
//! The observable the rule buys is the stack's terminal status: a provider that signed its call
//! for a fixed Region while the stack belonged to another is answered about the ADDRESS its call
//! reached rather than about the resource — Amazon S3 refuses such a call for its authorization
//! header or redirects it to the Region that serves the bucket — the bucket resource fails, and
//! everything the deployment orders behind it (the api, the role, the distribution) is never
//! created at all.
//!
//! What the rows span is what the rule generalises over: the REGION the stack is created in — the
//! one a bucket's location constraint is left implicit in, another of the same partition, and two
//! on other continents. Each case asserts the estate BEHIND the status as well: the bucket held by
//! Amazon S3 at that Region's endpoint, the api and its integration held by API Gateway there, the
//! role held by IAM, and the distribution's origin held by CloudFront — each read through the
//! owning service's own wire.
//!
//! The sibling suites read the same rule over other estates: `bucket_created_in_the_stacks_own
//! _region.rs` over the bucket itself, and `stack_region_reaches_every_resource_provider.rs` over
//! a bucket-plus-function pipeline, whose Amazon S3 caller ([`s3_at`]) is shared with this one.
//!
//! Nothing is waited out: every stack is polled to the status it settles on.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    call_in, cloudfront, member, physical_resource_id_in, router, settled_stack,
    settled_stack_status, stack_event_reasons, xml_text, CLOUDFRONT_API_VERSION,
};
use crate::stack_lifecycle::{acknowledging_iam, iam, output_value, ACCOUNT_ID};
use crate::stack_region_reaches_every_resource_provider::{s3_at, signed};
use service_com_amazonaws_cloudformation_cloudformation::state::status;

/// The DNS suffix Amazon S3's endpoints live in, which the host a bucket's `RegionalDomainName`
/// publishes is named under — read from the template rules rather than spelled again here.
const URL_SUFFIX: &str =
    ::service_com_amazonaws_cloudformation_cloudformation::state::template::URL_SUFFIX;

/// The service principal an API Gateway integration's role is assumed by, which is what the
/// trust policy of the role in these templates names.
const APIGATEWAY_PRINCIPAL: &str = "apigateway.amazonaws.com";

/// The `ResourceStatus` every resource of a completed create records.
const RESOURCE_CREATED: &str = "CREATE_COMPLETE";

/// The Regions the rule is read over: the one a bucket's location constraint is left implicit in
/// (the control, which reaches the same endpoint whether or not the rule holds), another of the
/// same partition, and two on other continents.
const REGIONS: [(&str, &str); 4] = [
    ("the Region a bucket's location constraint is implicit in", "us-east-1"),
    ("another Region of the same partition", "us-west-2"),
    ("a Region on another continent", "eu-central-1"),
    ("a Region south of the equator", "ap-southeast-2"),
];

/// The host Amazon S3 serves `bucket`'s REST surface under in `region`, which is the value that
/// bucket's `RegionalDomainName` publishes and what a CloudFront origin is pointed at.
fn regional_domain_name(bucket: &str, region: &str) -> String {
    format!("{bucket}.s3.{region}.{URL_SUFFIX}")
}

/// One API Gateway control-plane read at `region`'s endpoint, signed for that Region: the status
/// and the document that service answered.
///
/// The request itself is the sibling Region suite's one signing convention ([`signed`]), which is
/// where this target states "a call to `<service>` at `<region>`'s endpoint, signed for it"; what
/// is added here is the restJson1 reading of the answer.
async fn apigateway_at(router: &MultiServiceRouter, region: &str, path: &str) -> (u16, Value) {
    let (status, _headers, body) = signed(
        router,
        region,
        "apigateway",
        "GET",
        path,
        &[("content-type", "application/json".to_string())],
        b"",
    )
    .await;
    (status, serde_json::from_slice(&body).unwrap_or(Value::Null))
}

/// The `ResourceStatus` the stack reports for one logical id.
async fn reported_resource_status(
    case: &str,
    router: &MultiServiceRouter,
    region: &str,
    stack: &str,
    logical_id: &str,
) -> String {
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
        "case {case:?}: DescribeStackResource({stack}, {logical_id}) must answer 200, got {code} \
         {body}"
    );
    xml_text(&body, "ResourceStatus").unwrap_or_default()
}

// ---------------------------------------------------------------------------
// The API Gateway estate that serves objects out of a bucket
// ---------------------------------------------------------------------------

/// The logical ids the API Gateway estate declares.
const BUCKET_ID: &str = "AssetBucket";
const ROLE_ID: &str = "AssetReaderRole";
const API_ID: &str = "AssetApi";
const RESOURCE_ID: &str = "AssetResource";
const METHOD_ID: &str = "GetAsset";
const DEPLOYMENT_ID: &str = "AssetDeployment";
const STAGE_ID: &str = "AssetStage";

/// The path segment the api serves the object under, and the object the integration reads.
const PATH_PART: &str = "assets";
const OBJECT_KEY: &str = "index.html";

/// The stage the api is deployed to.
const STAGE_NAME: &str = "live";

/// The names one Region's estate is declared under, each carrying the Region so a failure names
/// the row it belongs to.
struct Names {
    stack: String,
    bucket: String,
    role: String,
    api: String,
}

impl Names {
    fn of(region: &str) -> Self {
        Self {
            stack: format!("asset-api-{region}"),
            bucket: format!("asset-origin-{region}"),
            role: format!("asset-reader-{region}"),
            api: format!("asset-api-{region}"),
        }
    }
}

/// The template one Region's estate deploys: the bucket the api serves out of, the role API
/// Gateway assumes to read it, the api with one resource and one method whose AWS integration
/// addresses that bucket in the stack's own Region, and the deployment and stage that serve it.
fn api_estate_template(names: &Names) -> String {
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": {
            BUCKET_ID: {
                "Type": "AWS::S3::Bucket",
                "Properties": {"BucketName": names.bucket},
            },
            ROLE_ID: {
                "Type": "AWS::IAM::Role",
                "Properties": {
                    "RoleName": names.role,
                    "AssumeRolePolicyDocument": {
                        "Version": "2012-10-17",
                        "Statement": [{
                            "Effect": "Allow",
                            "Principal": {"Service": APIGATEWAY_PRINCIPAL},
                            "Action": "sts:AssumeRole",
                        }],
                    },
                    "Policies": [{
                        "PolicyName": "read-the-assets",
                        "PolicyDocument": {
                            "Version": "2012-10-17",
                            "Statement": [{
                                "Effect": "Allow",
                                "Action": "s3:GetObject",
                                "Resource": {"Fn::Sub": format!("${{{BUCKET_ID}.Arn}}/*")},
                            }],
                        },
                    }],
                },
            },
            API_ID: {
                "Type": "AWS::ApiGateway::RestApi",
                "Properties": {
                    "Name": names.api,
                    "EndpointConfiguration": {"Types": ["REGIONAL"]},
                },
            },
            RESOURCE_ID: {
                "Type": "AWS::ApiGateway::Resource",
                "Properties": {
                    "RestApiId": {"Ref": API_ID},
                    "ParentId": {"Fn::GetAtt": [API_ID, "RootResourceId"]},
                    "PathPart": PATH_PART,
                },
            },
            METHOD_ID: {
                "Type": "AWS::ApiGateway::Method",
                "Properties": {
                    "RestApiId": {"Ref": API_ID},
                    "ResourceId": {"Ref": RESOURCE_ID},
                    "HttpMethod": "GET",
                    "AuthorizationType": "NONE",
                    "MethodResponses": [{"StatusCode": "200"}],
                    "Integration": {
                        "Type": "AWS",
                        "IntegrationHttpMethod": "GET",
                        "Credentials": {"Fn::GetAtt": [ROLE_ID, "Arn"]},
                        "Uri": {"Fn::Sub": format!(
                            "arn:aws:apigateway:${{AWS::Region}}:s3:path/${{{BUCKET_ID}}}/\
                             {OBJECT_KEY}"
                        )},
                        "IntegrationResponses": [{"StatusCode": "200"}],
                    },
                },
            },
            DEPLOYMENT_ID: {
                "Type": "AWS::ApiGateway::Deployment",
                "DependsOn": [METHOD_ID],
                "Properties": {"RestApiId": {"Ref": API_ID}},
            },
            STAGE_ID: {
                "Type": "AWS::ApiGateway::Stage",
                "Properties": {
                    "RestApiId": {"Ref": API_ID},
                    "DeploymentId": {"Ref": DEPLOYMENT_ID},
                    "StageName": STAGE_NAME,
                },
            },
        },
        "Outputs": {
            "BucketName": {"Value": {"Ref": BUCKET_ID}},
            "BucketOrigin": {"Value": {"Fn::GetAtt": [BUCKET_ID, "RegionalDomainName"]}},
            "ApiId": {"Value": {"Ref": API_ID}},
            "ReaderRoleArn": {"Value": {"Fn::GetAtt": [ROLE_ID, "Arn"]}},
        },
    })
    .to_string()
}

/// The whole rule over one Region's API Gateway estate.
async fn the_api_estate_is_deployed_in(case: &str, region: &str) {
    let names = Names::of(region);
    let router = router();

    let (code, created) = call_in(
        &router,
        region,
        "CreateStack",
        &acknowledging_iam(&[
            member("StackName", &names.stack),
            member("TemplateBody", &api_estate_template(&names)),
        ]),
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: CreateStack in {region} must answer 200, got {code} {created}"
    );

    // THE OBSERVABLE: the stack completes, with every resource of the estate created.
    let described = settled_stack(case, &router, region, &names.stack).await;
    let settled = xml_text(&described, "StackStatus").unwrap_or_default();
    if settled != status::CREATE_COMPLETE {
        let reasons = stack_event_reasons(&router, region, &names.stack).await;
        panic!(
            "case {case:?}: the estate deployed in {region} must reach {}, got {settled:?}; the \
             stack recorded {reasons:?}",
            status::CREATE_COMPLETE
        );
    }
    for logical_id in [
        BUCKET_ID,
        ROLE_ID,
        API_ID,
        RESOURCE_ID,
        METHOD_ID,
        DEPLOYMENT_ID,
        STAGE_ID,
    ] {
        let reported =
            reported_resource_status(case, &router, region, &names.stack, logical_id).await;
        assert_eq!(
            reported, RESOURCE_CREATED,
            "case {case:?}: {logical_id} must be {RESOURCE_CREATED} in {region}, got {reported:?}"
        );
    }

    // ...and the addresses it published name the stack's own Region.
    let published = output_value(&described, "BucketOrigin");
    assert_eq!(
        published.as_deref(),
        Some(regional_domain_name(&names.bucket, region).as_str()),
        "case {case:?}: expected the bucket's {region} address, got {published:?}"
    );
    let reported_bucket = output_value(&described, "BucketName");
    assert_eq!(
        reported_bucket.as_deref(),
        Some(names.bucket.as_str()),
        "case {case:?}: expected the stack to publish the bucket it created, got \
         {reported_bucket:?}"
    );

    // THE BUCKET really is held by Amazon S3 at that Region's endpoint.
    let (code, _headers, held) = s3_at(&router, region, "HEAD", &format!("/{}", names.bucket), b"")
        .await;
    assert_eq!(
        code, 200,
        "case {case:?}: Amazon S3 must hold {} at the {region} endpoint, got {code} {held}",
        names.bucket
    );

    // THE ROLE API Gateway assumes to read it, held by IAM for the account.
    let (code, role) = iam(&router, "GetRole", &[("RoleName", names.role.as_str())]).await;
    assert_eq!(
        code, 200,
        "case {case:?}: IAM must hold the role the stack created, got {code} {role}"
    );
    let published_arn = output_value(&described, "ReaderRoleArn");
    assert_eq!(
        published_arn.as_deref(),
        Some(format!("arn:aws:iam::{ACCOUNT_ID}:role/{}", names.role).as_str()),
        "case {case:?}: expected the declared role's own ARN, got {published_arn:?}"
    );
    let trust = xml_text(&role, "AssumeRolePolicyDocument").unwrap_or_default();
    assert!(
        trust.contains(APIGATEWAY_PRINCIPAL),
        "case {case:?}: the role's trust policy must name {APIGATEWAY_PRINCIPAL}, got {trust:?}"
    );

    // THE API, held by API Gateway at that Region's endpoint, with the method whose integration
    // addresses the bucket in the stack's own Region.
    let api = physical_resource_id_in(&router, case, region, &names.stack, API_ID).await;
    let resource = physical_resource_id_in(&router, case, region, &names.stack, RESOURCE_ID).await;
    let (code, read) = apigateway_at(&router, region, &format!("/restapis/{api}")).await;
    assert_eq!(
        code, 200,
        "case {case:?}: API Gateway in {region} must hold the api the stack created, got {code} \
         {read}"
    );
    assert_eq!(
        read.get("name").and_then(Value::as_str),
        Some(names.api.as_str()),
        "case {case:?}: expected the declared api name, got {read}"
    );
    let (code, method) = apigateway_at(
        &router,
        region,
        &format!("/restapis/{api}/resources/{resource}/methods/GET"),
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: the declared method must be held in {region}, got {code} {method}"
    );
    let integration = method.get("methodIntegration").cloned().unwrap_or(Value::Null);
    assert_eq!(
        integration.get("uri").and_then(Value::as_str),
        Some(
            format!(
                "arn:aws:apigateway:{region}:s3:path/{}/{OBJECT_KEY}",
                names.bucket
            )
            .as_str()
        ),
        "case {case:?}: the integration must address the bucket in {region}, got {method}"
    );
    assert_eq!(
        integration.get("credentials").and_then(Value::as_str),
        Some(format!("arn:aws:iam::{ACCOUNT_ID}:role/{}", names.role).as_str()),
        "case {case:?}: the integration must carry the declared role, got {method}"
    );
}

#[tokio::test]
async fn an_api_gateway_estate_over_a_bucket_deploys_in_the_stacks_own_region() {
    for (case, region) in REGIONS {
        the_api_estate_is_deployed_in(case, region).await;
    }
}

// ---------------------------------------------------------------------------
// The content-delivery estate whose origin an UPDATE swaps
// ---------------------------------------------------------------------------

/// The logical ids the content-delivery estate declares.
const FIRST_BUCKET_ID: &str = "FirstOriginBucket";
const SECOND_BUCKET_ID: &str = "SecondOriginBucket";
const OAC_ID: &str = "OriginAccess";
const DISTRIBUTION_ID: &str = "Edge";

/// The id the distribution's one origin is declared under, which its default behaviour targets.
const ORIGIN_ID: &str = "the-origin-bucket";

/// The AWS-managed cache policy id the default behaviour names, which it must carry one of
/// beside `ForwardedValues`.
const MANAGED_CACHING_OPTIMIZED: &str = "658327ea-f89d-4fab-a63d-7e88639e58f6";

/// The template the content-delivery estate deploys: the bucket named by `origin`, the origin
/// access control that signs the distribution's origin requests, and the distribution serving
/// that bucket's own regional address. `second` declares the bucket an update swaps the origin
/// to, so the update's template carries both buckets.
fn edge_estate_template(first: &str, second: Option<&str>, origin: &str) -> String {
    let mut resources = json!({
        FIRST_BUCKET_ID: {
            "Type": "AWS::S3::Bucket",
            "Properties": {"BucketName": first},
        },
        OAC_ID: {
            "Type": "AWS::CloudFront::OriginAccessControl",
            "Properties": {
                "OriginAccessControlConfig": {
                    "Name": "the-origin-access",
                    "SigningProtocol": "sigv4",
                    "SigningBehavior": "always",
                    "OriginAccessControlOriginType": "s3",
                },
            },
        },
        DISTRIBUTION_ID: {
            "Type": "AWS::CloudFront::Distribution",
            "Properties": {
                "DistributionConfig": {
                    "Enabled": true,
                    "Comment": "the content-delivery estate",
                    "Origins": [{
                        "Id": ORIGIN_ID,
                        "DomainName": {"Fn::GetAtt": [origin, "RegionalDomainName"]},
                        "S3OriginConfig": {"OriginAccessIdentity": ""},
                        "OriginAccessControlId": {"Ref": OAC_ID},
                    }],
                    "DefaultCacheBehavior": {
                        "TargetOriginId": ORIGIN_ID,
                        "ViewerProtocolPolicy": "redirect-to-https",
                        "CachePolicyId": MANAGED_CACHING_OPTIMIZED,
                    },
                },
            },
        },
    });
    if let Some(second) = second {
        resources
            .as_object_mut()
            .expect("the resources are an object")
            .insert(
                SECOND_BUCKET_ID.to_string(),
                json!({
                    "Type": "AWS::S3::Bucket",
                    "Properties": {"BucketName": second},
                }),
            );
    }
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": resources,
        "Outputs": {
            "OriginDomainName": {"Value": {"Fn::GetAtt": [origin, "RegionalDomainName"]}},
        },
    })
    .to_string()
}

/// The `DomainName` CloudFront holds for the distribution's one origin.
async fn held_origin_domain_name(
    case: &str,
    router: &MultiServiceRouter,
    distribution: &str,
) -> String {
    let (code, document) = cloudfront(
        router,
        "GET",
        &format!("/{CLOUDFRONT_API_VERSION}/distribution/{distribution}/config"),
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: GetDistributionConfig({distribution}) must answer 200, got {code} \
         {document}"
    );
    xml_text(&document, "DomainName").unwrap_or_default()
}

/// The whole rule over one Region's content-delivery estate: the create, then the update that
/// points the distribution's origin at the second bucket of the same stack.
async fn the_edge_estate_is_updated_in(case: &str, region: &str) {
    let stack = format!("edge-estate-{region}");
    let first = format!("edge-origin-first-{region}");
    let second = format!("edge-origin-second-{region}");
    let router = router();

    let (code, created) = call_in(
        &router,
        region,
        "CreateStack",
        &[
            member("StackName", &stack),
            member(
                "TemplateBody",
                &edge_estate_template(&first, None, FIRST_BUCKET_ID),
            ),
        ],
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: CreateStack in {region} must answer 200, got {code} {created}"
    );
    let settled = settled_stack_status(case, &router, region, &stack).await;
    if settled != status::CREATE_COMPLETE {
        let reasons = stack_event_reasons(&router, region, &stack).await;
        panic!(
            "case {case:?}: the estate deployed in {region} must reach {}, got {settled:?}; the \
             stack recorded {reasons:?}",
            status::CREATE_COMPLETE
        );
    }

    let distribution = physical_resource_id_in(&router, case, region, &stack, DISTRIBUTION_ID).await;
    let served = held_origin_domain_name(case, &router, &distribution).await;
    assert_eq!(
        served,
        regional_domain_name(&first, region),
        "case {case:?}: the distribution must serve the first bucket's {region} address, got \
         {served:?}"
    );

    // THE UPDATE: the same estate with a second bucket, which the distribution's origin now
    // names — a walk whose every provider call is made again in the stack's own Region.
    let (code, updated) = call_in(
        &router,
        region,
        "UpdateStack",
        &[
            member("StackName", &stack),
            member(
                "TemplateBody",
                &edge_estate_template(&first, Some(&second), SECOND_BUCKET_ID),
            ),
        ],
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: UpdateStack in {region} must answer 200, got {code} {updated}"
    );
    let described = settled_stack(case, &router, region, &stack).await;
    let settled = xml_text(&described, "StackStatus").unwrap_or_default();
    if settled != status::UPDATE_COMPLETE {
        let reasons = stack_event_reasons(&router, region, &stack).await;
        panic!(
            "case {case:?}: the updated estate must reach {}, got {settled:?}; the stack \
             recorded {reasons:?}",
            status::UPDATE_COMPLETE
        );
    }

    // ...and the swap really reached CloudFront: the distribution now serves the second bucket's
    // own regional address, which Amazon S3 holds in that same Region.
    let served = held_origin_domain_name(case, &router, &distribution).await;
    assert_eq!(
        served,
        regional_domain_name(&second, region),
        "case {case:?}: the updated distribution must serve the second bucket's {region} \
         address, got {served:?}"
    );
    let published = output_value(&described, "OriginDomainName");
    assert_eq!(
        published.as_deref(),
        Some(regional_domain_name(&second, region).as_str()),
        "case {case:?}: expected the updated stack to publish the new origin, got {published:?}"
    );
    for bucket in [&first, &second] {
        let (code, _headers, held) = s3_at(&router, region, "HEAD", &format!("/{bucket}"), b"").await;
        assert_eq!(
            code, 200,
            "case {case:?}: Amazon S3 must hold {bucket} at the {region} endpoint, got {code} \
             {held}"
        );
    }
}

#[tokio::test]
async fn a_content_delivery_estate_updates_its_origin_in_the_stacks_own_region() {
    for (case, region) in REGIONS {
        the_edge_estate_is_updated_in(case, region).await;
    }
}
