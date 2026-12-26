// SPDX-License-Identifier: CC0-1.0

//! The `AWS::S3::Bucket` schema stage, the SECURITY CONTROLS a bucket's declaration asks for and
//! the READ MODEL of the deployed bucket, end to end over the awsQuery and REST wires.
//!
//! RULE (the pre-deployment stage): a stack operation holds every declared property document to
//! what its type's own schema states BEFORE anything is provisioned — a `CreateChangeSet`
//! included, since a change set is the plan of that operation — so a declaration carrying a value
//! outside a set, a spelling or a length bound that schema states settles the change set
//! `FAILED`/`UNAVAILABLE` with one `VALIDATION_ERROR` operation event per violation, naming the
//! member's own path in the submitted template and the schema validator's own sentence. Nothing
//! of the stack is created.
//!
//! RULE (the controls): a control the declaration asks the bucket to ENFORCE reaches the bucket —
//! its canned ACL through the create that takes it beside the Object Ownership Amazon S3 judges
//! it with, and its Object Lock configuration and its ABAC status through the one call that
//! service publishes for each — so a read of the deployed bucket reports the control the template
//! asked for rather than the state a bucket is created in.
//!
//! RULE (the read model): a read of the deployed resource reports the bucket's own identity and
//! the read-only attribute built on it, beside the configurations Amazon S3 publishes a read for;
//! a member the type's schema marks WRITE-ONLY is in neither side of a drift comparison, because
//! nothing reports its actual state.
//!
//! The rows differ along what each rule generalises over: WHICH member carries the refused value
//! and how deep in the declaration it sits (a property of the resource, a member one structure
//! down, a member inside the elements of a list), the kind of restriction it breaks, and — for
//! the controls — which canned ACL and which Object Ownership the bucket is created with, and
//! which unit its default retention is stated in.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::change_set_lifecycle::{create_change_set, settle_the_store};
use crate::harness::{
    call, create_stack, member, router_with_engine, settled_stack, xml_blocks, xml_text,
};
use crate::stack_resource_provisioning::s3;
use service_com_amazonaws_cloudformation_cloudformation::state::{
    change_set_status, execution_status,
    property_validation::{
        bounded_properties::{length_failure_reason, Bound},
        enum_properties::enum_failure_reason,
        patterned_properties::pattern_failure_reason,
    },
    status,
};

/// The logical id every row declares its bucket under, so the paths the rows expect are the paths
/// of that one element of the submitted template.
const LOGICAL_ID: &str = "Store";

/// One row of the schema table: the case, the property document a bucket declares, and the
/// `(path under the resource, reason)` the stage must report — or `None` for a declaration every
/// row of the catalogue admits.
struct Row {
    case: &'static str,
    stack: &'static str,
    properties: Value,
    reported: Option<(String, String)>,
}

/// The path one member of that bucket's property document sits at in the submitted template.
fn at(member_path: &str) -> String {
    format!("/Resources/{LOGICAL_ID}/Properties/{member_path}")
}

/// The canned ACLs an `AWS::S3::Bucket`'s schema states, in the order a refusal lists them.
const CANNED_ACLS: &[&str] = &[
    "AuthenticatedRead",
    "AwsExecRead",
    "BucketOwnerFullControl",
    "BucketOwnerRead",
    "LogDeliveryWrite",
    "Private",
    "PublicRead",
    "PublicReadWrite",
];

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a versioning state outside the two the schema states",
            stack: "bucket-schema-versioning",
            properties: json!({"VersioningConfiguration": {"Status": "Disabled"}}),
            reported: Some((
                at("VersioningConfiguration/Status"),
                enum_failure_reason("Disabled", &["Enabled", "Suspended"]),
            )),
        },
        Row {
            case: "a canned ACL in the wire spelling rather than the template's",
            stack: "bucket-schema-acl",
            properties: json!({"AccessControl": "private"}),
            reported: Some((
                at("AccessControl"),
                enum_failure_reason("private", CANNED_ACLS),
            )),
        },
        Row {
            case: "a lifecycle rule whose state the schema does not state",
            stack: "bucket-schema-rule-status",
            properties: json!({"LifecycleConfiguration": {"Rules": [
                {"Id": "first", "Status": "Enabled", "ExpirationInDays": 1},
                {"Id": "second", "Status": "enabled", "ExpirationInDays": 2},
            ]}}),
            reported: Some((
                at("LifecycleConfiguration/Rules/1/Status"),
                enum_failure_reason("enabled", &["Enabled", "Disabled"]),
            )),
        },
        Row {
            case: "a default encryption algorithm outside the template's own set",
            stack: "bucket-schema-sse",
            properties: json!({"BucketEncryption": {"ServerSideEncryptionConfiguration": [
                {"ServerSideEncryptionByDefault": {"SSEAlgorithm": "aws:fsx"}},
            ]}}),
            reported: Some((
                at(
                    "BucketEncryption/ServerSideEncryptionConfiguration/0/\
                     ServerSideEncryptionByDefault/SSEAlgorithm",
                ),
                enum_failure_reason("aws:fsx", &["aws:kms", "AES256", "aws:kms:dsse"]),
            )),
        },
        Row {
            case: "a website redirect over a protocol the schema does not state",
            stack: "bucket-schema-protocol",
            properties: json!({"WebsiteConfiguration": {
                "RedirectAllRequestsTo": {"HostName": "example.com", "Protocol": "ftp"},
            }}),
            reported: Some((
                at("WebsiteConfiguration/RedirectAllRequestsTo/Protocol"),
                enum_failure_reason("ftp", &["http", "https"]),
            )),
        },
        Row {
            case: "a bucket namespace the schema does not state",
            stack: "bucket-schema-namespace",
            properties: json!({"BucketNamespace": "regional"}),
            reported: Some((
                at("BucketNamespace"),
                enum_failure_reason("regional", &["account-regional", "global"]),
            )),
        },
        Row {
            case: "an object-size bound that spells no number of bytes",
            stack: "bucket-schema-size-spelling",
            properties: json!({"LifecycleConfiguration": {"Rules": [
                {"Status": "Enabled", "ExpirationInDays": 1, "ObjectSizeLessThan": "small"},
            ]}}),
            reported: Some((
                at("LifecycleConfiguration/Rules/0/ObjectSizeLessThan"),
                pattern_failure_reason("small", "[0-9]+"),
            )),
        },
        Row {
            case: "an object-size bound of more digits than the schema admits",
            stack: "bucket-schema-size-length",
            properties: json!({"LifecycleConfiguration": {"Rules": [
                {"Status": "Enabled", "ExpirationInDays": 1,
                 "ObjectSizeGreaterThan": "123456789012345678901"},
            ]}}),
            reported: Some((
                at("LifecycleConfiguration/Rules/0/ObjectSizeGreaterThan"),
                length_failure_reason(
                    &[
                        "LifecycleConfiguration",
                        "Rules",
                        "0",
                        "ObjectSizeGreaterThan",
                    ],
                    Bound::Maximum(20),
                    21,
                ),
            )),
        },
        Row {
            case: "a lifecycle rule identified by more characters than the schema admits",
            stack: "bucket-schema-rule-id",
            properties: json!({"LifecycleConfiguration": {"Rules": [
                {"Id": "i".repeat(256), "Status": "Enabled", "ExpirationInDays": 1},
            ]}}),
            reported: Some((
                at("LifecycleConfiguration/Rules/0/Id"),
                length_failure_reason(
                    &["LifecycleConfiguration", "Rules", "0", "Id"],
                    Bound::Maximum(255),
                    256,
                ),
            )),
        },
        Row {
            // The contrast row: every one of those members inside the sets and the bounds the
            // schema states, including values the report that led here did not cite, so the stage
            // is not read as refusing whatever it is shown.
            case: "every one of those members inside what the schema states",
            stack: "bucket-schema-admitted",
            properties: json!({
                "AccessControl": "BucketOwnerFullControl",
                "BucketNamespace": "global",
                "VersioningConfiguration": {"Status": "Suspended"},
                "BucketEncryption": {"ServerSideEncryptionConfiguration": [
                    {"ServerSideEncryptionByDefault": {"SSEAlgorithm": "aws:kms:dsse"}},
                ]},
                "LifecycleConfiguration": {
                    "TransitionDefaultMinimumObjectSize": "all_storage_classes_128K",
                    "Rules": [{"Id": "age-out", "Status": "Disabled", "ExpirationInDays": 7,
                               "ObjectSizeGreaterThan": "4096"}],
                },
                "WebsiteConfiguration": {
                    "IndexDocument": "index.html",
                    "RoutingRules": [
                        {"RedirectRule": {"HostName": "a.example.com", "Protocol": "https"}},
                    ],
                },
            }),
            reported: None,
        },
    ]
}

/// The template one row submits: its bucket under [`LOGICAL_ID`], with the row's properties.
fn template(properties: &Value) -> String {
    json!({"Resources": {LOGICAL_ID: {"Type": "AWS::S3::Bucket", "Properties": properties}}})
        .to_string()
}

/// Every `(logical id, path, reason)` a VALIDATION_ERROR event of one operation reports.
async fn validation_errors(
    router: &MultiServiceRouter,
    stack: &str,
    change_set: &str,
) -> Vec<(String, String, String)> {
    let (code, body) = call(
        router,
        "DescribeEvents",
        &[
            member("StackName", stack),
            member("ChangeSetName", change_set),
        ],
    )
    .await;
    assert_eq!(
        code, 200,
        "case {stack:?}: the operation's events must be readable, got {code} {body}"
    );
    xml_blocks(&body, "member")
        .iter()
        .filter(|event| xml_text(event, "ValidationName").is_some())
        .map(|event| {
            (
                xml_text(event, "LogicalResourceId").unwrap_or_default(),
                xml_text(event, "ValidationPath").unwrap_or_default(),
                xml_text(event, "ValidationStatusReason").unwrap_or_default(),
            )
        })
        .collect()
}

#[tokio::test]
async fn a_bucket_property_outside_its_schema_fails_the_change_set() {
    let (router, engine) = router_with_engine();
    for row in rows() {
        let case = row.case;
        let change_set = format!("cs-{}", row.stack);
        let (code, body) = create_change_set(
            &router,
            row.stack,
            &change_set,
            &[
                member("ChangeSetType", "CREATE"),
                member("TemplateBody", &template(&row.properties)),
            ],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: the change set is created and then validated, got {code} {body}"
        );
        settle_the_store(&router, &engine).await;

        let (code, described) = call(
            &router,
            "DescribeChangeSet",
            &[
                member("StackName", row.stack),
                member("ChangeSetName", &change_set),
            ],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: DescribeChangeSet answered {code} with {described}"
        );
        let settled = (
            xml_text(&described, "Status").unwrap_or_default(),
            xml_text(&described, "ExecutionStatus").unwrap_or_default(),
        );
        let expected = match row.reported {
            Some(_) => (
                change_set_status::FAILED.to_string(),
                execution_status::UNAVAILABLE.to_string(),
            ),
            None => (
                change_set_status::CREATE_COMPLETE.to_string(),
                execution_status::AVAILABLE.to_string(),
            ),
        };
        assert_eq!(
            settled, expected,
            "case {case:?}: expected the change set to settle {expected:?}, got {settled:?}"
        );

        let reported = validation_errors(&router, row.stack, &change_set).await;
        let wanted: Vec<(String, String, String)> = row
            .reported
            .iter()
            .map(|(path, reason)| (LOGICAL_ID.to_string(), path.clone(), reason.clone()))
            .collect();
        assert_eq!(
            reported, wanted,
            "case {case:?}: expected the validation errors {wanted:?}, got {reported:?}"
        );
    }
}

/// Deploy one template and wait for the create to settle `CREATE_COMPLETE`.
async fn deployed(router: &MultiServiceRouter, case: &str, stack: &str, properties: &Value) {
    let (code, body) = create_stack(router, stack, &template(properties), &[]).await;
    assert_eq!(
        code, 200,
        "case {case:?}: CreateStack answered {code} with {body}"
    );
    let described = settled_stack(case, router, crate::harness::REGION, stack).await;
    assert_eq!(
        xml_text(&described, "StackStatus").as_deref(),
        Some(status::CREATE_COMPLETE),
        "case {case:?}: expected the create to complete, got {described}"
    );
}

/// The URI of the group Amazon S3 grants a `LogDeliveryWrite` bucket's log delivery to.
const LOG_DELIVERY_GROUP: &str = "http://acs.amazonaws.com/groups/s3/LogDelivery";

/// The `(grantee kind, permission)` pairs `GetBucketAcl` reports for `bucket`, sorted — the
/// grantee read as the GROUP the log-delivery URI names, or as the canonical user every other
/// grant names.
async fn reported_grants(
    router: &MultiServiceRouter,
    case: &str,
    bucket: &str,
) -> Vec<(String, String)> {
    let read = s3(router, "GET", &format!("/{bucket}?acl"), b"").await;
    assert_eq!(
        read.status, 200,
        "case {case:?}: GetBucketAcl answered {} with {}",
        read.status, read.body
    );
    let mut grants: Vec<(String, String)> = xml_blocks(&read.body, "Grant")
        .iter()
        .map(|grant| {
            let kind = match grant.contains(LOG_DELIVERY_GROUP) {
                true => "Group".to_string(),
                false => "CanonicalUser".to_string(),
            };
            (kind, xml_text(grant, "Permission").unwrap_or_default())
        })
        .collect();
    grants.sort();
    grants
}

#[tokio::test]
async fn the_controls_a_bucket_declares_are_in_force_on_the_deployed_bucket() {
    let (router, _engine) = router_with_engine();
    // The rows differ along the canned ACL the bucket is created with and the Object Ownership
    // Amazon S3 judges it against: the log-delivery ACL on a bucket whose ownership leaves ACLs
    // in force, and the private ACL — the one every bucket is created with — on a bucket that
    // states no ownership at all. Each states its ABAC status beside it.
    let rows = [
        (
            "the log-delivery ACL, on a bucket whose Object Ownership leaves ACLs on",
            "bucket-controls-logs",
            "bucket-controls-log-delivery",
            json!({
                "BucketName": "bucket-controls-log-delivery",
                "AccessControl": "LogDeliveryWrite",
                "OwnershipControls": {"Rules": [{"ObjectOwnership": "ObjectWriter"}]},
                "AbacStatus": {"Status": "Enabled"},
            }),
            vec![
                ("CanonicalUser".to_string(), "FULL_CONTROL".to_string()),
                ("Group".to_string(), "READ_ACP".to_string()),
                ("Group".to_string(), "WRITE".to_string()),
            ],
            "Enabled",
        ),
        (
            "the private ACL, which is the one every bucket is created with",
            "bucket-controls-private",
            "bucket-controls-private-acl",
            json!({
                "BucketName": "bucket-controls-private-acl",
                "AccessControl": "Private",
                "AbacStatus": {"Status": "Disabled"},
            }),
            vec![("CanonicalUser".to_string(), "FULL_CONTROL".to_string())],
            "Disabled",
        ),
    ];
    for (case, stack, bucket, properties, wanted, abac_status) in rows {
        deployed(&router, case, stack, &properties).await;

        let grants = reported_grants(&router, case, bucket).await;
        assert_eq!(
            grants, wanted,
            "case {case:?}: expected the deployed bucket's ACL to grant {wanted:?}, got \
             {grants:?}"
        );

        let abac = s3(&router, "GET", &format!("/{bucket}?abac"), b"").await;
        assert_eq!(
            abac.status, 200,
            "case {case:?}: GetBucketAbac answered {} with {}",
            abac.status, abac.body
        );
        assert_eq!(
            xml_text(&abac.body, "Status").as_deref(),
            Some(abac_status),
            "case {case:?}: expected the deployed bucket's ABAC status {abac_status:?}, got {}",
            abac.body
        );
    }
}

#[tokio::test]
async fn an_object_lock_configuration_a_bucket_declares_is_in_force_on_it() {
    let (router, _engine) = router_with_engine();
    // The rows differ along the retention the declaration asks for: each mode `DefaultRetention`
    // publishes, in each of the two units it takes.
    let rows = [
        (
            "governance retention in days",
            "bucket-lock-days",
            "bucket-lock-days-store",
            json!({"Mode": "GOVERNANCE", "Days": 30}),
            ("GOVERNANCE", "Days", "30"),
        ),
        (
            "compliance retention in years",
            "bucket-lock-years",
            "bucket-lock-years-store",
            json!({"Mode": "COMPLIANCE", "Years": 2}),
            ("COMPLIANCE", "Years", "2"),
        ),
    ];
    for (case, stack, bucket, retention, (mode, unit, period)) in rows {
        deployed(
            &router,
            case,
            stack,
            &json!({
                "BucketName": bucket,
                "ObjectLockEnabled": true,
                "ObjectLockConfiguration": {
                    "ObjectLockEnabled": "Enabled",
                    "Rule": {"DefaultRetention": retention},
                },
            }),
        )
        .await;
        let read = s3(&router, "GET", &format!("/{bucket}?object-lock"), b"").await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: GetObjectLockConfiguration answered {} with {}",
            read.status, read.body
        );
        assert_eq!(
            (
                xml_text(&read.body, "ObjectLockEnabled").unwrap_or_default(),
                xml_text(&read.body, "Mode").unwrap_or_default(),
                xml_text(&read.body, unit).unwrap_or_default(),
            ),
            ("Enabled".to_string(), mode.to_string(), period.to_string()),
            "case {case:?}: expected the declared default retention to be in force, got {}",
            read.body
        );
    }
}

#[tokio::test]
async fn the_read_model_of_a_deployed_bucket_reports_its_identity_and_no_write_only_member() {
    let (router, _engine) = router_with_engine();
    let stack = "bucket-read-model";
    let bucket = "bucket-read-model-store";
    let case = "a bucket declaring members of both kinds";
    // A declaration carrying both kinds of member: ones the read model reports (the name, and the
    // lifecycle rule's id, state and prefix) and ones the schema marks WRITE-ONLY (the canned
    // ACL, the namespace, the rule's transitions and its delete-marker expiry).
    deployed(
        &router,
        case,
        stack,
        &json!({
            "BucketName": bucket,
            "AccessControl": "Private",
            "BucketNamespace": "global",
            "VersioningConfiguration": {"Status": "Enabled"},
            "LifecycleConfiguration": {"Rules": [{
                "Id": "to-infrequent-access",
                "Status": "Enabled",
                "Prefix": "logs/",
                "ExpiredObjectDeleteMarker": true,
                "Transitions": [{"StorageClass": "STANDARD_IA", "TransitionInDays": 45}],
            }]},
        }),
    )
    .await;

    let (code, body) = call(
        &router,
        "DetectStackResourceDrift",
        &[
            member("StackName", stack),
            member("LogicalResourceId", LOGICAL_ID),
        ],
    )
    .await;
    assert_eq!(
        code, 200,
        "DetectStackResourceDrift answered {code} with {body}"
    );

    let reported = xml_text(&body, "ActualProperties")
        .expect("the drift record carries the properties the read reported");
    let actual: Value =
        serde_json::from_str(&reported).expect("ActualProperties is a JSON document");
    assert_eq!(
        actual.get("BucketName").and_then(Value::as_str),
        Some(bucket),
        "the read model must report the bucket it read: {actual}"
    );
    assert_eq!(
        actual.get("Arn").and_then(Value::as_str),
        Some(format!("arn:aws:s3:::{bucket}").as_str()),
        "the read model must report the created bucket's own ARN: {actual}"
    );
    let rules = actual
        .get("LifecycleConfiguration")
        .and_then(|configuration| configuration.get("Rules"))
        .cloned()
        .unwrap_or(Value::Null);
    assert_eq!(
        rules,
        json!([{"Id": "to-infrequent-access", "Status": "Enabled", "Prefix": "logs/"}]),
        "the read model must report the lifecycle rule without its write-only members, got {rules}"
    );

    let declared = xml_text(&body, "ExpectedProperties")
        .expect("the drift record carries the properties it compared");
    let expected: Value =
        serde_json::from_str(&declared).expect("ExpectedProperties is a JSON document");
    for write_only in ["AccessControl", "BucketNamespace"] {
        assert!(
            expected.get(write_only).is_none(),
            "the compared properties must leave out the write-only {write_only}, got {expected}"
        );
    }
    let compared_rule = expected
        .get("LifecycleConfiguration")
        .and_then(|configuration| configuration.get("Rules"))
        .and_then(|rules| rules.get(0))
        .cloned()
        .unwrap_or(Value::Null);
    assert_eq!(
        compared_rule,
        json!({"Id": "to-infrequent-access", "Status": "Enabled", "Prefix": "logs/"}),
        "the compared rule must leave out the write-only members, got {compared_rule}"
    );
    assert_eq!(
        xml_blocks(&body, "PropertyDifferences")
            .iter()
            .map(|differences| xml_blocks(differences, "member").len())
            .sum::<usize>(),
        0,
        "a resource the check found in sync reports no difference, got {body}"
    );
    assert!(
        body.contains("<PropertyDifferences"),
        "every drift record carries the PropertyDifferences member, got {body}"
    );
}

/// RULE: the NAMESPACE a bucket's declaration asks for decides what the `BucketName` it states
/// is. In the shared GLOBAL namespace that name is the bucket's own; in the caller's ACCOUNT
/// REGIONAL namespace it is a PREFIX, and the bucket Amazon S3 allocates is that prefix with the
/// account, the Region and the `-an` segment that namespace's names end with after it — "bucket
/// names must follow the format `bucket-name-prefix-accountId-region-an`"
/// (`smithy_query(query="doc",shape="CreateBucketRequest",member="BucketNamespace")`).
///
/// The rows differ along the namespace the declaration asks for, which is what the rule
/// generalises over: the account regional one, the global one, and a declaration that asks for
/// none at all.
#[tokio::test]
async fn the_namespace_a_bucket_declares_decides_what_its_name_is() {
    let (router, _engine) = router_with_engine();
    let account = "000000000000";
    let rows = [
        (
            "the account regional namespace, where the declared name is a prefix",
            "bucket-namespace-regional",
            json!({"BucketName": "bucket-namespace-prefix",
                   "BucketNamespace": "account-regional"}),
            format!("bucket-namespace-prefix-{account}-{}-an", crate::harness::REGION),
        ),
        (
            "the global namespace, where the declared name is the bucket's own",
            "bucket-namespace-global",
            json!({"BucketName": "bucket-namespace-global-name", "BucketNamespace": "global"}),
            "bucket-namespace-global-name".to_string(),
        ),
        (
            "a declaration that asks for no namespace at all",
            "bucket-namespace-unstated",
            json!({"BucketName": "bucket-namespace-unstated-name"}),
            "bucket-namespace-unstated-name".to_string(),
        ),
    ];
    for (case, stack, properties, named) in rows {
        deployed(&router, case, stack, &properties).await;
        let (code, described) = call(
            &router,
            "DescribeStackResource",
            &[
                member("StackName", stack),
                member("LogicalResourceId", LOGICAL_ID),
            ],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: DescribeStackResource answered {code} with {described}"
        );
        assert_eq!(
            xml_text(&described, "PhysicalResourceId").as_deref(),
            Some(named.as_str()),
            "case {case:?}: expected the bucket to be named {named:?}, got {described}"
        );
        // ...and the bucket really is there under that name, which is what makes the name the
        // one a client addresses.
        let head = s3(&router, "HEAD", &format!("/{named}"), b"").await;
        assert_eq!(
            head.status, 200,
            "case {case:?}: Amazon S3 must hold the bucket {named:?}, got {} {}",
            head.status, head.body
        );
    }
}

/// `GET /<bucket>?tagging` — the tag set Amazon S3 holds for the bucket, as `(key, value)`
/// pairs, sorted.
async fn reported_tags(
    router: &MultiServiceRouter,
    case: &str,
    bucket: &str,
) -> Vec<(String, String)> {
    let read = s3(router, "GET", &format!("/{bucket}?tagging"), b"").await;
    assert_eq!(
        read.status, 200,
        "case {case:?}: GetBucketTagging answered {} with {}",
        read.status, read.body
    );
    let mut tags: Vec<(String, String)> = xml_blocks(&read.body, "Tag")
        .iter()
        .map(|tag| {
            (
                xml_text(tag, "Key").unwrap_or_default(),
                xml_text(tag, "Value").unwrap_or_default(),
            )
        })
        .collect();
    tags.sort();
    tags
}

/// The `Tagging` document a client's `PutBucketTagging` carries for `tags`.
fn tagging_document(tags: &[(String, String)]) -> String {
    let entries: String = tags
        .iter()
        .map(|(key, value)| format!("<Tag><Key>{key}</Key><Value>{value}</Value></Tag>"))
        .collect();
    format!("<Tagging><TagSet>{entries}</TagSet></Tagging>")
}

/// RULE: the tags in the namespace AWS keeps for itself are AWS's own — "you can't edit, delete,
/// or add tags with the `aws:` prefix` — so a client's `PutBucketTagging` on a stack-managed
/// bucket is refused whenever its set would ADD, UPDATE or DELETE one of them, and the bucket
/// keeps the tag set it carries; a set that states them back unchanged is served.
///
/// The rows differ along which of those three mutations the set would make, with the served row
/// beside them so the rule is not read as refusing every replacement.
#[tokio::test]
async fn a_client_may_not_mutate_the_system_tags_of_a_stack_managed_bucket() {
    let (router, _engine) = router_with_engine();
    let stack = "bucket-system-tags";
    let bucket = "bucket-system-tags-store";
    deployed(
        &router,
        "a bucket a stack manages",
        stack,
        &json!({"BucketName": bucket, "Tags": [{"Key": "owner", "Value": "data"}]}),
    )
    .await;
    let deployed_tags = reported_tags(&router, "the deployed bucket", bucket).await;
    let system: Vec<(String, String)> = deployed_tags
        .iter()
        .filter(|(key, _)| key.starts_with("aws:"))
        .cloned()
        .collect();
    assert!(
        !system.is_empty(),
        "the deployment must tag the bucket with the stack's own tags, got {deployed_tags:?}"
    );

    let changed_system: Vec<(String, String)> = system
        .iter()
        .map(|(key, _)| (key.clone(), "somewhere-else".to_string()))
        .collect();
    let mut restated = system.clone();
    restated.push(("owner".to_string(), "search".to_string()));
    let rows = [
        (
            "a set that leaves the system tags out, which would delete them",
            vec![("owner".to_string(), "search".to_string())],
            Some("System tags cannot be removed by requester"),
        ),
        (
            "a set that states a system tag with another value, which would update it",
            changed_system,
            Some("System tags cannot be added/updated by requester"),
        ),
        (
            "a set that states them back unchanged beside a tag of the caller's own",
            restated,
            None,
        ),
    ];
    for (case, tags, refused) in rows {
        let answer = s3(
            &router,
            "PUT",
            &format!("/{bucket}?tagging"),
            tagging_document(&tags).as_bytes(),
        )
        .await;
        match refused {
            Some(message) => {
                assert_eq!(
                    (
                        answer.status,
                        xml_text(&answer.body, "Code").unwrap_or_default(),
                        xml_text(&answer.body, "Message").unwrap_or_default(),
                    ),
                    (400, "InvalidTag".to_string(), message.to_string()),
                    "case {case:?}: expected the call to be refused, got {} {}",
                    answer.status,
                    answer.body
                );
                let kept = reported_tags(&router, case, bucket).await;
                assert_eq!(
                    kept, deployed_tags,
                    "case {case:?}: a refused call leaves the bucket's tags as they were, got \
                     {kept:?}"
                );
            }
            None => {
                assert!(
                    (200..300).contains(&answer.status),
                    "case {case:?}: expected the call to be served, got {} {}",
                    answer.status,
                    answer.body
                );
                let mut wanted = tags.clone();
                wanted.sort();
                let held = reported_tags(&router, case, bucket).await;
                assert_eq!(
                    held, wanted,
                    "case {case:?}: expected the bucket to carry the set it was given, got \
                     {held:?}"
                );
            }
        }
    }
}
