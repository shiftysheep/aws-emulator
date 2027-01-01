// SPDX-License-Identifier: CC0-1.0

//! A bucket a stack declares SEVERAL sub-resource configurations for at once, read back through
//! Amazon S3 once the stack has completed.
//!
//! **The rule.** CloudFormation provisions a declared resource by making, in the stack's own
//! Region, the create call the owning service publishes and then the one call that service
//! publishes for EACH sub-resource configuration the declaration carries — none of them being a
//! member of the create — so a declaration carrying several of them at once reaches
//! `CREATE_COMPLETE` with every one of them in force, and a bucket's name a template states
//! indirectly is the name the create was made under. For an `AWS::S3::Bucket` the create is
//! `CreateBucket` ("creates a new S3 bucket", whose only modelled refusals are the two
//! already-exists ones, `smithy_query(query="operation",operation="CreateBucket")`), the whole
//! `VersioningConfiguration` is one `PutBucketVersioning`, the whole `BucketEncryption` one
//! `PutBucketEncryption` and the whole `PublicAccessBlockConfiguration` one
//! `PutPublicAccessBlock`; an `AWS::S3::BucketPolicy` beside it is one `PutBucketPolicy`.
//!
//! What this suite adds to the sibling suites that each pin ONE of those configurations
//! (`bucket_default_encryption.rs`, `bucket_access_controls.rs`,
//! `declared_bucket_policy_is_applied.rs`, `bucket_created_in_the_stacks_own_region.rs`) is the
//! COUNT: every call after the create is made on a bucket that already exists, and a provider
//! that cannot make one of them takes the bucket away again and fails the resource — so a stack
//! whose one bucket declares three configurations and a policy over it either completes with all
//! of them or rolls back with no bucket at all. The rows therefore differ along how many
//! configurations the one declaration carries (three, two, one, none), and along the values
//! inside them: which versioning state is declared (each of the two
//! `smithy_query(query="shape",shape="BucketVersioningStatus")` publishes, and none at all),
//! which Block Public Access switches are declared (all four, a subset, none), and whether a
//! policy resource is declared beside the bucket.
//!
//! Every expectation is computed from what the row DECLARES, never read back out of the answer
//! under test, and the values a row leaves undeclared are asserted at what Amazon S3 reports for
//! a bucket nothing configured: no `Status` at all while no `PutBucketVersioning` has been made
//! ("the versioning state of the bucket"), the SSE-S3 default every bucket carries ("by default,
//! all buckets have a default encryption configuration that uses server-side encryption with
//! Amazon S3 managed keys", `GetBucketEncryption`), the Block Public Access settings a new bucket
//! is created with, and `NoSuchBucketPolicy` for a bucket no policy was put on.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    call_in, create_stack, member, router, settled_stack_status, stack_event_reasons, xml_text,
    REGION,
};
use crate::stack_resource_provisioning::{output_value, s3};
use service_com_amazonaws_cloudformation_cloudformation::state::status;

/// The template parameter every row takes its bucket's name from, so the name the create is
/// made under is one the template states INDIRECTLY rather than a literal.
const BUCKET_NAME_PARAMETER: &str = "BucketName";

/// The output every row publishes the bucket's own name under — the value a client reads out of
/// the settled stack and then calls Amazon S3 with.
const BUCKET_OUTPUT: &str = "SourceBucketName";

/// The logical ids the bucket and its policy are declared under.
const BUCKET_LOGICAL_ID: &str = "FrontendSourceBucket";
const POLICY_LOGICAL_ID: &str = "FrontendSourceBucketPolicy";

/// The `ResourceStatus` a created resource records.
const RESOURCE_CREATED: &str = "CREATE_COMPLETE";

/// The SSE-S3 algorithm: what a declaration naming it asks for, and what a bucket that declared
/// no default encryption at all reports anyway.
const AES256: &str = "AES256";

/// The four Block Public Access switches, in the order [`Row::declared_block`] and
/// [`Row::reported_block`] state them, as `PublicAccessBlockConfiguration` publishes them.
const SWITCHES: [&str; 4] = [
    "BlockPublicAcls",
    "BlockPublicPolicy",
    "IgnorePublicAcls",
    "RestrictPublicBuckets",
];

/// The switches a bucket nothing configured reports: "Amazon S3 automatically enables S3 Block
/// Public Access for new buckets".
const BLOCKED_BY_DEFAULT: [bool; 4] = [true, true, true, true];

/// The code Amazon S3 answers for a bucket that exists and carries no policy.
const NO_SUCH_BUCKET_POLICY: &str = "NoSuchBucketPolicy";

/// One row: what the one `AWS::S3::Bucket` declares, and what Amazon S3 must then report for it.
struct Row {
    case: &'static str,
    stack: &'static str,
    bucket: &'static str,
    /// The `VersioningConfiguration.Status` the declaration carries, or `None` for a
    /// declaration that carries no versioning configuration at all.
    declared_versioning: Option<&'static str>,
    /// Whether the declaration carries a `BucketEncryption` naming [`AES256`].
    declares_encryption: bool,
    /// The `PublicAccessBlockConfiguration` the declaration carries, or `None` for a
    /// declaration that carries none.
    declared_block: Option<[bool; 4]>,
    /// Whether an `AWS::S3::BucketPolicy` is declared beside the bucket.
    declares_policy: bool,
    /// The `Status` `GetBucketVersioning` must report, or `None` for no `Status` element.
    reported_versioning: Option<&'static str>,
    /// The switches `GetPublicAccessBlock` must report.
    reported_block: [bool; 4],
}

fn rows() -> Vec<Row> {
    vec![
        // THREE configurations and a policy, the class a frontend source bucket is stood up
        // with: every call after the create is made on the bucket the create made.
        Row {
            case: "versioning, default encryption and all four switches, with a policy",
            stack: "source-bucket-every-configuration",
            bucket: "source-bucket-every-configuration-store",
            declared_versioning: Some("Enabled"),
            declares_encryption: true,
            declared_block: Some([true, true, true, true]),
            declares_policy: true,
            reported_versioning: Some("Enabled"),
            reported_block: [true, true, true, true],
        },
        // TWO of them: the other versioning state, a SUBSET of the switches, and no encryption
        // declared — so the bucket reports the default every bucket carries.
        Row {
            case: "suspended versioning and two of the four switches, with a policy",
            stack: "source-bucket-two-configurations",
            bucket: "source-bucket-two-configurations-store",
            declared_versioning: Some("Suspended"),
            declares_encryption: false,
            declared_block: Some([true, false, true, false]),
            declares_policy: true,
            reported_versioning: Some("Suspended"),
            reported_block: [true, false, true, false],
        },
        // ONE of them: the default encryption alone, with a policy over the bucket.
        Row {
            case: "the default encryption alone, with a policy",
            stack: "source-bucket-one-configuration",
            bucket: "source-bucket-one-configuration-store",
            declared_versioning: None,
            declares_encryption: true,
            declared_block: None,
            declares_policy: true,
            reported_versioning: None,
            reported_block: BLOCKED_BY_DEFAULT,
        },
        // NONE of them, and no policy either: the control, which is what the rows above are
        // read against — the bucket reports what Amazon S3 gives a bucket nothing configured.
        Row {
            case: "the bucket's name alone, so only Amazon S3's own defaults",
            stack: "source-bucket-no-configuration",
            bucket: "source-bucket-no-configuration-store",
            declared_versioning: None,
            declares_encryption: false,
            declared_block: None,
            declares_policy: false,
            reported_versioning: None,
            reported_block: BLOCKED_BY_DEFAULT,
        },
    ]
}

/// The bucket's declared properties: its name read from [`BUCKET_NAME_PARAMETER`], and whichever
/// of the three sub-resource configurations the row carries.
fn bucket_properties(row: &Row) -> Value {
    let mut properties = json!({ "BucketName": { "Ref": BUCKET_NAME_PARAMETER } });
    let members = properties
        .as_object_mut()
        .expect("the bucket's properties are an object");
    if let Some(declared) = row.declared_versioning {
        members.insert(
            "VersioningConfiguration".to_string(),
            json!({ "Status": declared }),
        );
    }
    if row.declares_encryption {
        members.insert(
            "BucketEncryption".to_string(),
            json!({
                "ServerSideEncryptionConfiguration": [
                    { "ServerSideEncryptionByDefault": { "SSEAlgorithm": AES256 } },
                ],
            }),
        );
    }
    if let Some(declared) = row.declared_block {
        let switches: serde_json::Map<String, Value> = SWITCHES
            .iter()
            .zip(declared)
            .map(|(switch, on)| ((*switch).to_string(), json!(on)))
            .collect();
        members.insert(
            "PublicAccessBlockConfiguration".to_string(),
            Value::Object(switches),
        );
    }
    properties
}

/// The one `Deny` statement a source bucket's policy carries: every S3 action refused over an
/// insecure connection, naming the bucket and its objects through the bucket's own `Arn`
/// attribute. It grants nobody anything, so a bucket that blocks public policies takes it.
fn policy_document() -> Value {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Deny",
            "Principal": { "AWS": "*" },
            "Action": "s3:*",
            "Resource": [
                { "Fn::GetAtt": [BUCKET_LOGICAL_ID, "Arn"] },
                { "Fn::Join": ["", [{ "Fn::GetAtt": [BUCKET_LOGICAL_ID, "Arn"] }, "/*"]] },
            ],
            "Condition": { "Bool": { "aws:SecureTransport": "false" } },
        }],
    })
}

/// The whole template a row deploys: the parameter its bucket is named from, the bucket with
/// the configurations the row declares, the policy where the row declares one, and the output
/// publishing the bucket's own name.
fn template(row: &Row) -> String {
    let mut resources = json!({
        BUCKET_LOGICAL_ID: {
            "Type": "AWS::S3::Bucket",
            // The retention the source-bucket class states, so the bucket goes away with the
            // stack that made it rather than outliving it.
            "DeletionPolicy": "Delete",
            "UpdateReplacePolicy": "Delete",
            "Properties": bucket_properties(row),
        },
    });
    if row.declares_policy {
        resources
            .as_object_mut()
            .expect("the resources are an object")
            .insert(
                POLICY_LOGICAL_ID.to_string(),
                json!({
                    "Type": "AWS::S3::BucketPolicy",
                    "Properties": {
                        "Bucket": { "Ref": BUCKET_LOGICAL_ID },
                        "PolicyDocument": policy_document(),
                    },
                }),
            );
    }
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Parameters": { BUCKET_NAME_PARAMETER: { "Type": "String" } },
        "Resources": resources,
        "Outputs": { BUCKET_OUTPUT: { "Value": { "Ref": BUCKET_LOGICAL_ID } } },
    })
    .to_string()
}

/// The settled stack's whole `DescribeStacks` body, which the published output is read out of.
async fn described(case: &str, router: &MultiServiceRouter, stack: &str) -> String {
    let (code, body) =
        call_in(router, REGION, "DescribeStacks", &[member("StackName", stack)]).await;
    assert_eq!(
        code, 200,
        "case {case:?}: DescribeStacks must answer 200, got {code} {body}"
    );
    body
}

/// The `Effect` of every statement the document carries, in document order.
fn statement_effects(document: &Value) -> Vec<String> {
    document
        .get("Statement")
        .and_then(Value::as_array)
        .map(|statements| {
            statements
                .iter()
                .map(|statement| {
                    statement
                        .get("Effect")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string()
                })
                .collect()
        })
        .unwrap_or_default()
}

/// THE RULE: see the module header — a declaration carrying several sub-resource
/// configurations at once completes with every one of them in force on the bucket the create
/// made, and reports that bucket's name as its own.
#[tokio::test]
async fn a_bucket_carries_every_configuration_its_declaration_states() {
    let router = router();
    for row in rows() {
        let case = row.case;
        let parameters = vec![
            member("Parameters.member.1.ParameterKey", BUCKET_NAME_PARAMETER),
            member("Parameters.member.1.ParameterValue", row.bucket),
        ];
        let (code, answered) =
            create_stack(&router, row.stack, &template(&row), &parameters).await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateStack must answer 200, got {code} {answered}"
        );

        let settled = settled_stack_status(case, &router, REGION, row.stack).await;
        assert_eq!(
            settled,
            status::CREATE_COMPLETE,
            "case {case:?}: expected the stack to complete, got {settled:?}; the stack reports \
             {:?}",
            stack_event_reasons(&router, REGION, row.stack).await
        );

        // The bucket resource itself came up, and the name the stack publishes for it is the
        // one the parameter named.
        let (resource_code, resource) = call_in(
            &router,
            REGION,
            "DescribeStackResource",
            &[
                member("StackName", row.stack),
                member("LogicalResourceId", BUCKET_LOGICAL_ID),
            ],
        )
        .await;
        assert_eq!(
            resource_code, 200,
            "case {case:?}: DescribeStackResource must answer 200, got {resource_code} {resource}"
        );
        assert_eq!(
            xml_text(&resource, "ResourceStatus").as_deref(),
            Some(RESOURCE_CREATED),
            "case {case:?}: the bucket resource must be {RESOURCE_CREATED}, got {resource}"
        );
        let published = output_value(&described(case, &router, row.stack).await, BUCKET_OUTPUT);
        assert_eq!(
            published, row.bucket,
            "case {case:?}: expected the stack to publish {:?} as its bucket, got {published:?}",
            row.bucket
        );

        // Amazon S3 really holds that bucket...
        let held = s3(&router, "HEAD", &format!("/{published}"), b"").await;
        assert_eq!(
            held.status, 200,
            "case {case:?}: Amazon S3 must hold {published:?}, got {} {}",
            held.status, held.body
        );

        // ...with the versioning state the declaration stated, and none where it stated none.
        let versioning = s3(&router, "GET", &format!("/{published}?versioning"), b"").await;
        assert_eq!(
            versioning.status, 200,
            "case {case:?}: GetBucketVersioning must answer 200, got {} {}",
            versioning.status, versioning.body
        );
        assert_eq!(
            xml_text(&versioning.body, "Status").as_deref(),
            row.reported_versioning,
            "case {case:?}: expected the versioning state {:?}, got {}",
            row.reported_versioning,
            versioning.body
        );

        // ...the default encryption, which is SSE-S3 whether the declaration named it or left
        // the bucket on the one every bucket carries.
        let encryption = s3(&router, "GET", &format!("/{published}?encryption"), b"").await;
        assert_eq!(
            encryption.status, 200,
            "case {case:?}: GetBucketEncryption must answer 200, got {} {}",
            encryption.status, encryption.body
        );
        assert_eq!(
            xml_text(&encryption.body, "SSEAlgorithm").as_deref(),
            Some(AES256),
            "case {case:?}: expected the {AES256} default in force, got {}",
            encryption.body
        );

        // ...the Block Public Access switches it declared, and the ones a new bucket carries
        // where it declared none.
        let blocked = s3(&router, "GET", &format!("/{published}?publicAccessBlock"), b"").await;
        assert_eq!(
            blocked.status, 200,
            "case {case:?}: GetPublicAccessBlock must answer 200, got {} {}",
            blocked.status, blocked.body
        );
        for (switch, expected) in SWITCHES.iter().zip(row.reported_block) {
            assert_eq!(
                xml_text(&blocked.body, switch).as_deref(),
                Some(expected.to_string().as_str()),
                "case {case:?}: expected {switch} {expected}, got {}",
                blocked.body
            );
        }

        // ...and the POLICY the stack declared beside it, with every intrinsic resolved —
        // or Amazon S3's own answer for a bucket no policy was put on.
        let answered = s3(&router, "GET", &format!("/{published}?policy"), b"").await;
        if row.declares_policy {
            assert_eq!(
                answered.status, 200,
                "case {case:?}: the bucket must carry the declared policy, got {} {}",
                answered.status, answered.body
            );
            let in_force: Value = serde_json::from_str(&answered.body).unwrap_or_else(|error| {
                panic!(
                    "case {case:?}: GetBucketPolicy must answer a JSON document, got {} ({error})",
                    answered.body
                )
            });
            let effects = statement_effects(&in_force);
            assert_eq!(
                effects,
                vec!["Deny".to_string()],
                "case {case:?}: expected the one Deny statement in force, got {effects:?} in {}",
                answered.body
            );
            let expected_resources = json!([
                format!("arn:aws:s3:::{published}"),
                format!("arn:aws:s3:::{published}/*"),
            ]);
            let resources = in_force
                .get("Statement")
                .and_then(Value::as_array)
                .and_then(|statements| statements.first())
                .and_then(|statement| statement.get("Resource"))
                .cloned()
                .unwrap_or(Value::Null);
            assert_eq!(
                resources, expected_resources,
                "case {case:?}: expected the bucket's own ARNs {expected_resources} in the \
                 stored document, got {resources}"
            );
        } else {
            assert_eq!(
                answered.status, 404,
                "case {case:?}: a bucket no policy was put on must answer 404, got {} {}",
                answered.status, answered.body
            );
            assert_eq!(
                xml_text(&answered.body, "Code").as_deref(),
                Some(NO_SUCH_BUCKET_POLICY),
                "case {case:?}: expected {NO_SUCH_BUCKET_POLICY}, got {}",
                answered.body
            );
        }
    }
}
