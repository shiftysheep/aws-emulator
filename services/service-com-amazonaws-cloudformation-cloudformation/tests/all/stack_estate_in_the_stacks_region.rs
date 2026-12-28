// SPDX-License-Identifier: CC0-1.0

//! The estate a stack deploys OUTSIDE the Region these suites default to.
//!
//! RULE under test: **a stack deploys its declared resources in the Region the stack itself is
//! in, whichever Region that is — every call a resource provider makes to the service that OWNS
//! a declared resource is addressed at the endpoint of the Region it is SIGNED for, so the
//! owning service reads one Region from the host it was reached at and from the request's
//! credential scope, and answers about the resource rather than about the request's
//! authorization header. The stack therefore reaches `CREATE_COMPLETE` and publishes its
//! Outputs in every Region, with each resource really held by its owning service in THAT
//! Region.**
//!
//! Why it matters: a client deploys into the Region its own session names, which is not this
//! emulator's default one. The Region in a SigV4 credential scope is part of the signing key,
//! so it states which Region's endpoint a request was built for: a provider that signs for the
//! stack's Region while addressing another Region's endpoint has made a call that could not
//! have been signed at that endpoint, and the owning service refuses it for its authorization
//! header. The resource then fails, the stack rolls back, and a client deploying anywhere but
//! the default Region is told its request was malformed instead of having its template
//! deployed — with the estate behind the deploy (here an Amazon RDS snapshot export: the
//! destination bucket, the key, the export role and the DB instance) never reached at all.
//!
//! The rows differ along what the rule generalises over: WHICH Region the deployment is in —
//! the default one and three others of different geographies — since the Region is the only
//! thing that decides which endpoint such a call is addressed at.
//!
//! Every wait here is on the CONDITION the next step needs, looked at again until it holds or a
//! deadline far beyond this emulator's own spans passes, so a loaded host cannot decide any
//! outcome.

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{call_in, member, router, settled_stack, xml_text, xml_texts};
use crate::stack_lifecycle::{rds_in, xml_blocks};

/// The `Capabilities` a create whose template names an IAM role under a name of its own has to
/// acknowledge ("if you have IAM resources with custom names, you must specify
/// CAPABILITY_NAMED_IAM"), beside the acknowledgement a template that creates IAM resources at
/// all asks for.
const IAM: &str = "CAPABILITY_IAM";
const NAMED_IAM: &str = "CAPABILITY_NAMED_IAM";

/// The master user every declared instance is created with, and its password — test
/// credentials, and the only place in this suite they appear.
const MASTER_USER: &str = "estateadmin";
const MASTER_PASSWORD: &str = "estate-Secret-99";

/// `Stack$StackStatus` — the status a create that finished its work carries.
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";

/// The Region whose buckets carry no location constraint of their own: "buckets in Region
/// us-east-1 have a `LocationConstraint` of null" (`GetBucketLocation`'s own documentation), so
/// that Region's endpoint reports an empty constraint where every other Region reports its own
/// name.
const NULL_CONSTRAINT_REGION: &str = "us-east-1";

/// The Regions this rule is spanned over: the one this emulator treats as its default and three
/// others, so a provider that reaches an owning service at one endpoint alone cannot pass.
const REGIONS: &[(&str, &str)] = &[
    ("the Region this emulator treats as its default", "us-east-1"),
    ("another Region of the same geography", "us-west-2"),
    ("a Region of another geography", "eu-central-1"),
    ("a Region whose name carries a longer area", "ap-southeast-2"),
];

/// One row of the deployment: the Region the stack is created in, and the names its resources
/// are created under.
struct Row {
    case: &'static str,
    region: &'static str,
    stack: &'static str,
    bucket: &'static str,
    role: &'static str,
    instance: &'static str,
}

const ROWS: &[Row] = &[
    Row {
        case: "the Region this emulator treats as its default",
        region: "us-east-1",
        stack: "regional-estate-use1",
        bucket: "regional-estate-use1-destination",
        role: "regional-estate-use1-role",
        instance: "regional-estate-use1-instance",
    },
    Row {
        case: "another Region of the same geography",
        region: "us-west-2",
        stack: "regional-estate-usw2",
        bucket: "regional-estate-usw2-destination",
        role: "regional-estate-usw2-role",
        instance: "regional-estate-usw2-instance",
    },
    Row {
        case: "a Region of another geography",
        region: "eu-central-1",
        stack: "regional-estate-euc1",
        bucket: "regional-estate-euc1-destination",
        role: "regional-estate-euc1-role",
        instance: "regional-estate-euc1-instance",
    },
    Row {
        case: "a Region whose name carries a longer area",
        region: "ap-southeast-2",
        stack: "regional-estate-apse2",
        bucket: "regional-estate-apse2-destination",
        role: "regional-estate-apse2-role",
        instance: "regional-estate-apse2-instance",
    },
];

/// The template every row deploys: the four resources an Amazon RDS snapshot export needs, each
/// owned by a different service, so the deployment has to reach four services at the Region's
/// own endpoints before it can settle.
fn template() -> String {
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Parameters": {
            "RoleName": {"Type": "String"},
            "GoodBucketName": {"Type": "String"},
            "DbInstanceId": {"Type": "String"},
            "MasterUserPassword": {"Type": "String", "NoEcho": true},
        },
        "Resources": {
            "GoodBucket": {
                "Type": "AWS::S3::Bucket",
                "DeletionPolicy": "Delete",
                "Properties": {"BucketName": {"Ref": "GoodBucketName"}},
            },
            "ExportRole": {
                "Type": "AWS::IAM::Role",
                "Properties": {
                    "RoleName": {"Ref": "RoleName"},
                    "AssumeRolePolicyDocument": {
                        "Version": "2012-10-17",
                        "Statement": [{
                            "Effect": "Allow",
                            "Principal": {"Service": "export.rds.amazonaws.com"},
                            "Action": "sts:AssumeRole",
                        }],
                    },
                    "Policies": [{
                        "PolicyName": "export-to-s3",
                        "PolicyDocument": {
                            "Version": "2012-10-17",
                            "Statement": [{
                                "Effect": "Allow",
                                "Action": [
                                    "s3:PutObject*",
                                    "s3:GetObject*",
                                    "s3:ListBucket",
                                    "s3:DeleteObject*",
                                    "s3:GetBucketLocation",
                                ],
                                "Resource": [
                                    {"Fn::GetAtt": ["GoodBucket", "Arn"]},
                                    {"Fn::Sub": "${GoodBucket.Arn}/*"},
                                ],
                            }],
                        },
                    }],
                },
            },
            "ExportKmsKey": {
                "Type": "AWS::KMS::Key",
                "DeletionPolicy": "Delete",
                "Properties": {
                    "Description": "the export's own key",
                    "KeyPolicy": {
                        "Version": "2012-10-17",
                        "Statement": [{
                            "Sid": "Default",
                            "Effect": "Allow",
                            "Principal": {
                                "AWS": {"Fn::Sub": "arn:aws:iam::${AWS::AccountId}:root"},
                            },
                            "Action": "kms:*",
                            "Resource": "*",
                        }],
                    },
                },
            },
            "DbInstance": {
                "Type": "AWS::RDS::DBInstance",
                "DeletionPolicy": "Delete",
                "Properties": {
                    "DBInstanceIdentifier": {"Ref": "DbInstanceId"},
                    "Engine": "postgres",
                    "DBInstanceClass": "db.t3.micro",
                    "AllocatedStorage": "20",
                    "MasterUsername": MASTER_USER,
                    "MasterUserPassword": {"Ref": "MasterUserPassword"},
                    "BackupRetentionPeriod": 0,
                },
            },
        },
        "Outputs": {
            "ExportRoleArn": {"Value": {"Fn::GetAtt": ["ExportRole", "Arn"]}},
            "ExportKmsKeyArn": {"Value": {"Fn::GetAtt": ["ExportKmsKey", "Arn"]}},
            "GoodBucketName": {"Value": {"Ref": "GoodBucket"}},
            "DbInstanceId": {"Value": {"Ref": "DbInstance"}},
        },
    })
    .to_string()
}

/// One Amazon S3 request addressed at `region`'s own endpoint, path style, the way the emulated
/// object store routes it.
async fn s3_in(router: &MultiServiceRouter, region: &str, method: &str, uri: &str) -> (u16, String) {
    let host = format!("s3.{region}.amazonaws.com");
    let request = http::Request::builder()
        .method(method)
        .uri(format!("https://{host}{uri}"))
        .header("host", &host)
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{region}/s3/aws4_request, \
                 SignedHeaders=host, Signature=0123456789abcdef"
            ),
        )
        .body(bytes::Bytes::new())
        .expect("a well-formed S3 request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let body = String::from_utf8_lossy(&response.into_body()).to_string();
    (status, body)
}

/// The `(OutputKey, OutputValue)` pairs a settled stack reports.
fn outputs_of(body: &str) -> Vec<(String, String)> {
    xml_blocks(body, "Outputs")
        .first()
        .map(|block| {
            xml_blocks(block, "member")
                .iter()
                .map(|entry| {
                    (
                        xml_text(entry, "OutputKey").unwrap_or_default(),
                        xml_text(entry, "OutputValue").unwrap_or_default(),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The value one output of a settled stack carries, or the empty string where it published none.
fn output(outputs: &[(String, String)], key: &str) -> String {
    outputs
        .iter()
        .find(|(name, _)| name == key)
        .map(|(_, value)| value.clone())
        .unwrap_or_default()
}

/// RULE, at the seam the agreement is decided on: the host the workspace states for a service's
/// endpoint in one Region ([`::service_common::data_plane_addressing`], which is what every
/// in-process hop of this emulator is addressed at) is read back by the OBJECT STORE's own
/// reading of which Region's endpoint a host addresses — the reading it holds a request's
/// credential scope against, and so the agreement a call signed for one Region and addressed at
/// another fails.
#[test]
fn an_owning_service_is_reached_at_the_endpoint_of_the_region_the_call_signs_for() {
    use service_com_amazonaws_s3_amazons3::service::bucket_region_redirect::endpoint_region;
    use service_common::data_plane_addressing::partition_service_endpoint_host;

    for (case, region) in REGIONS {
        let host = partition_service_endpoint_host("s3", region);
        let reached = endpoint_region(&host);
        assert_eq!(
            reached,
            Some(*region),
            "case {case:?}: a call signed for {region} must be addressed at that Region's \
             endpoint, but {host:?} is read as reaching {reached:?}"
        );
    }
}

/// RULE, end to end: every row's stack settles at `CREATE_COMPLETE` in the Region it was created
/// in, publishes its Outputs, and each resource it declared is really held by its owning service
/// at that Region's endpoint.
#[tokio::test]
async fn a_stack_deploys_its_estate_in_its_own_region() {
    for row in ROWS {
        let case = row.case;
        let region = row.region;
        // One router — and so one store — per row, since a bucket's NAME is global to the
        // object store and every row creates an estate of its own.
        let router = router();

        let members = vec![
            member("StackName", row.stack),
            member("TemplateBody", &template()),
            member("Capabilities.member.1", IAM),
            member("Capabilities.member.2", NAMED_IAM),
            member("Parameters.member.1.ParameterKey", "RoleName"),
            member("Parameters.member.1.ParameterValue", row.role),
            member("Parameters.member.2.ParameterKey", "GoodBucketName"),
            member("Parameters.member.2.ParameterValue", row.bucket),
            member("Parameters.member.3.ParameterKey", "DbInstanceId"),
            member("Parameters.member.3.ParameterValue", row.instance),
            member("Parameters.member.4.ParameterKey", "MasterUserPassword"),
            member("Parameters.member.4.ParameterValue", MASTER_PASSWORD),
        ];
        let (code, body) = call_in(&router, region, "CreateStack", &members).await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateStack in {region} must be accepted, got {code} {body}"
        );

        let settled = settled_stack(case, &router, region, row.stack).await;
        let status = xml_text(&settled, "StackStatus").unwrap_or_default();
        if status != CREATE_COMPLETE {
            let (_, events) = call_in(
                &router,
                region,
                "DescribeStackEvents",
                &[member("StackName", row.stack)],
            )
            .await;
            let reasons = xml_texts(&events, "ResourceStatusReason");
            panic!(
                "case {case:?}: expected {CREATE_COMPLETE} in {region}, got {status:?} with \
                 reasons {reasons:?}"
            );
        }

        // The four values a deploying client reads what it created from.
        let outputs = outputs_of(&settled);
        for key in [
            "ExportRoleArn",
            "ExportKmsKeyArn",
            "GoodBucketName",
            "DbInstanceId",
        ] {
            assert!(
                !output(&outputs, key).is_empty(),
                "case {case:?}: expected output {key} to be published, got {outputs:?}"
            );
        }
        // A KMS key is a Regional resource, so the ARN the stack publishes for it names the
        // Region the stack deployed it in.
        let key_arn = output(&outputs, "ExportKmsKeyArn");
        assert!(
            key_arn.contains(&format!(":{region}:")),
            "case {case:?}: expected the key's ARN to name {region}, got {key_arn:?}"
        );

        // The bucket is really held by the object store at THAT Region's endpoint, and reports
        // that Region as its location constraint.
        let (head, head_body) = s3_in(&router, region, "HEAD", &format!("/{}", row.bucket)).await;
        assert_eq!(
            head, 200,
            "case {case:?}: expected {} to be held at {region}, got {head} {head_body}",
            row.bucket
        );
        let (located, location) =
            s3_in(&router, region, "GET", &format!("/{}?location", row.bucket)).await;
        assert_eq!(
            located, 200,
            "case {case:?}: GetBucketLocation must answer 200, got {located} {location}"
        );
        // The element carries the document's namespace on its open tag, so it is read as the
        // BLOCK it is rather than by its bare name.
        let constraint = xml_blocks(&location, "LocationConstraint")
            .first()
            .cloned()
            .unwrap_or_default();
        let expected = if region == NULL_CONSTRAINT_REGION {
            String::new()
        } else {
            region.to_string()
        };
        assert_eq!(
            constraint, expected,
            "case {case:?}: expected a location constraint of {expected:?}, got {constraint:?} \
             in {location}"
        );

        // ...and the DB instance is really held by Amazon RDS in that same Region.
        let (described, instances) = rds_in(
            &router,
            region,
            "DescribeDBInstances",
            &[("DBInstanceIdentifier", row.instance)],
        )
        .await;
        assert_eq!(
            described, 200,
            "case {case:?}: expected {} to be held by RDS in {region}, got {described} \
             {instances}",
            row.instance
        );
    }
}
