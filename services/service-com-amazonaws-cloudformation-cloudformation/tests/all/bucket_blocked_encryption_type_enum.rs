// SPDX-License-Identifier: CC0-1.0

//! The encryption types an `AWS::S3::Bucket` declares as BLOCKED, held to the `enum` its
//! resource type's registry schema states for them — end to end over the awsQuery wire.
//!
//! RULE: CloudFormation validates each declared resource against its resource type's registry
//! schema before invoking any provider, so a member that schema states an `enum` for admits
//! those values and no other, and a value outside the set fails the operation at that stage:
//! nothing is asked of the service that owns the resource, the stack rolls back, and the
//! configuration in force in that service is left exactly as it was. The set this suite is
//! about is the one an encryption rule's blocked types may name — Amazon S3's own
//! `EncryptionType` (`smithy_query(query="shape", shape="EncryptionType")` of the `s3` model),
//! the enum `BlockedEncryptionTypes$EncryptionType` targets, whose values are `NONE` and
//! `SSE-C`: "currently, this parameter only supports blocking or unblocking server-side
//! encryption with customer-provided keys (SSE-C)"
//! (`smithy_query(query="doc",shape="ServerSideEncryptionRule",member="BlockedEncryptionTypes")`).
//!
//! The rows of the first table differ along what the rule generalises over: whether the
//! declared value is one the set states (both of them) or not, HOW it differs from one it
//! states (a name the set does not carry at all, a name the OWNING API publishes for another
//! member, a spelling that differs only in case), WHICH spelling the declaration states the set
//! in (the flat list, and the API's own container under `EncryptionType`), WHICH rule of the
//! list carries it, and whether the declaration names a blocked set at all.
//!
//! The second test is the sequence a client performs: a stack deployed with a blocked set the
//! schema states, then updated to a value it does not state — the update is refused at the same
//! stage, rolls back, records no resource status for the bucket at all, and leaves the set
//! Amazon S3 holds as the create left it — and then updated to the OTHER value the schema
//! states, which reaches `UPDATE_COMPLETE` and is applied.
//!
//! Nothing here waits out a span: every stack is polled to its terminal status.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    call, create_stack, member, router, settled_stack_status, xml_blocks, xml_text, xml_texts,
    REGION,
};
use crate::stack_resource_provisioning::s3;
use service_com_amazonaws_cloudformation_cloudformation::state::status;

/// The validation CloudFormation names for the check that holds a declaration's properties to
/// its type's schema. Source: `state::property_validation::PROPERTY_VALIDATION`.
const PROPERTY_VALIDATION: &str = "PROPERTY_VALIDATION";

/// The `EventType` a validation result is reported under, from the model's `EventType` enum
/// (`smithy_query(query="shape", shape="EventType")`).
const VALIDATION_ERROR: &str = "VALIDATION_ERROR";

/// The logical id every template below declares its bucket under.
const BUCKET: &str = "Data";

/// The properties the declarations below nest the blocked set in: `BucketEncryption`, the LIST
/// of rules under it, and the rule member naming the types the bucket blocks beside the
/// container the owning API nests those types in.
const BUCKET_ENCRYPTION: &str = "BucketEncryption";
const SERVER_SIDE_ENCRYPTION_CONFIGURATION: &str = "ServerSideEncryptionConfiguration";
const BLOCKED_ENCRYPTION_TYPES: &str = "BlockedEncryptionTypes";
const ENCRYPTION_TYPE: &str = "EncryptionType";

/// The two values the resource type's schema states for a blocked encryption type, in the order
/// a refusal lists them back. Source: Amazon S3's own `EncryptionType`
/// (`smithy_query(query="shape", shape="EncryptionType")`), the enum
/// `BlockedEncryptionTypes$EncryptionType` targets.
const BLOCKED_ENCRYPTION_TYPES_ENUM: &[&str] = &["NONE", "SSE-C"];

/// The type that blocks server-side encryption with customer-provided keys, and the one that
/// blocks nothing — the two entries of [`BLOCKED_ENCRYPTION_TYPES_ENUM`], named for what each
/// says, so a case reads as the setting it asks for.
const BLOCKS_CUSTOMER_KEYS: &str = "SSE-C";
const BLOCKS_NOTHING: &str = "NONE";

/// The default algorithm a bucket's encryption rule applies, which every declaration below
/// states beside the blocked set so the rule carries a default as well: it is what a bucket
/// with no configuration of its own encrypts with ("all buckets have a default encryption
/// configuration that uses server-side encryption with Amazon S3 managed keys (SSE-S3)",
/// `GetBucketEncryption`).
const AES256: &str = "AES256";

/// How the schema validator reports a value outside the set its property's schema states.
/// Written out from the rule: the fixed text around the value that was judged and the values
/// the property admits.
fn not_a_valid_enum_value(value: &str) -> String {
    format!(
        "{value} is not a valid enum value. Supported values: [{}]",
        BLOCKED_ENCRYPTION_TYPES_ENUM.join(", ")
    )
}

/// WHICH spelling a declaration states the blocked set in. Both name the same list: the
/// template states the types flat, as the list the owning API nests inside its
/// `BlockedEncryptionTypes` container under `EncryptionType`, and a declaration may state that
/// container instead.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Spelling {
    /// `BlockedEncryptionTypes: [<types>]`.
    FlatList,
    /// `BlockedEncryptionTypes: {EncryptionType: [<types>]}`.
    ApiContainer,
}

impl Spelling {
    /// The declared value of `BlockedEncryptionTypes` for `types` in this spelling.
    fn declared(self, types: &[&str]) -> Value {
        let listed: Vec<Value> = types.iter().map(|kind| json!(kind)).collect();
        match self {
            Spelling::FlatList => Value::Array(listed),
            Spelling::ApiContainer => json!({ENCRYPTION_TYPE: Value::Array(listed)}),
        }
    }

    /// The JSON-pointer segments between the rule and the judged entry, for the entry at
    /// `index` of the list: the member itself, the container's own list member where the
    /// declaration states the container, and the entry's position in the list.
    fn path_tail(self, index: usize) -> String {
        match self {
            Spelling::FlatList => format!("{BLOCKED_ENCRYPTION_TYPES}/{index}"),
            Spelling::ApiContainer => {
                format!("{BLOCKED_ENCRYPTION_TYPES}/{ENCRYPTION_TYPE}/{index}")
            }
        }
    }
}

/// A template declaring one bucket whose `BucketEncryption` carries `rules` blocked sets — one
/// encryption rule per entry, each applying the default algorithm, and each naming the blocked
/// set its entry states (or none at all for `None`).
fn template(bucket_name: &str, spelling: Spelling, rules: &[Option<&[&str]>]) -> String {
    let declared_rules: Vec<Value> = rules
        .iter()
        .map(|blocked| {
            let mut rule = json!({
                "ServerSideEncryptionByDefault": {"SSEAlgorithm": AES256},
            });
            if let (Value::Object(document), Some(types)) = (&mut rule, blocked) {
                document.insert(
                    BLOCKED_ENCRYPTION_TYPES.to_string(),
                    spelling.declared(types),
                );
            }
            rule
        })
        .collect();
    json!({
        "Resources": {
            BUCKET: {
                "Type": "AWS::S3::Bucket",
                "Properties": {
                    "BucketName": bucket_name,
                    BUCKET_ENCRYPTION: {
                        SERVER_SIDE_ENCRYPTION_CONFIGURATION: Value::Array(declared_rules),
                    },
                },
            },
        },
    })
    .to_string()
}

/// The blocked encryption types Amazon S3 itself reports for `bucket`, one entry per rule's
/// `BlockedEncryptionTypes` in document order, read through that service's own
/// `GetBucketEncryption`.
async fn blocked_types(router: &MultiServiceRouter, case: &str, bucket: &str) -> Vec<Vec<String>> {
    let answer = s3(router, "GET", &format!("/{bucket}?encryption"), b"").await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: GetBucketEncryption({bucket:?}) must answer 200, got {} {}",
        answer.status, answer.body
    );
    xml_blocks(&answer.body, "Rule")
        .iter()
        .map(|rule| {
            xml_blocks(rule, BLOCKED_ENCRYPTION_TYPES)
                .iter()
                .flat_map(|blocked| xml_texts(blocked, ENCRYPTION_TYPE))
                .collect()
        })
        .collect()
}

/// Whether Amazon S3 holds `bucket` at all, read through that service's own wire.
async fn bucket_exists(router: &MultiServiceRouter, case: &str, bucket: &str) -> bool {
    let head = s3(router, "HEAD", &format!("/{bucket}"), b"").await;
    match head.status {
        200 => true,
        404 => false,
        other => panic!(
            "case {case:?}: a HEAD of {bucket:?} must answer 200 or 404, got {other} {}",
            head.body
        ),
    }
}

/// The validation RESULTS the operation's events report for `stack`: the resource, the
/// validation, its status reason and the path it failed at, in the order they are reported.
async fn validation_results(
    router: &MultiServiceRouter,
    case: &str,
    stack: &str,
) -> Vec<(String, String, String, String)> {
    let (code, body) = call(router, "DescribeEvents", &[member("StackName", stack)]).await;
    assert_eq!(
        code, 200,
        "case {case:?}: the operation's events must be readable, got {code} {body}"
    );
    xml_blocks(&body, "member")
        .iter()
        .filter(|event| xml_text(event, "EventType").as_deref() == Some(VALIDATION_ERROR))
        .map(|event| {
            (
                xml_text(event, "LogicalResourceId").unwrap_or_default(),
                xml_text(event, "ValidationName").unwrap_or_default(),
                xml_text(event, "ValidationStatusReason").unwrap_or_default(),
                xml_text(event, "ValidationPath").unwrap_or_default(),
            )
        })
        .collect()
}

/// The one validation result a refused declaration owes: the bucket it was declared on, the
/// schema check, the rejected value beside the set it had to be in, and the JSON pointer of the
/// judged entry in the submitted template.
fn expected_result(
    rejected: &str,
    spelling: Spelling,
    rule_index: usize,
    entry_index: usize,
) -> Vec<(String, String, String, String)> {
    vec![(
        BUCKET.to_string(),
        PROPERTY_VALIDATION.to_string(),
        not_a_valid_enum_value(rejected),
        format!(
            "/Resources/{BUCKET}/Properties/{BUCKET_ENCRYPTION}/\
             {SERVER_SIDE_ENCRYPTION_CONFIGURATION}/{rule_index}/{}",
            spelling.path_tail(entry_index)
        ),
    )]
}

/// How many events `stack` recorded about the bucket it declares, which is how a declaration
/// refused BEFORE provisioning is told from one that was deployed: a refusal at the validation
/// stage asks nothing of the owning service, so the declared resource has no status at all.
async fn resource_events(router: &MultiServiceRouter, case: &str, stack: &str) -> Vec<String> {
    let (code, body) = call(router, "DescribeStackEvents", &[member("StackName", stack)]).await;
    assert_eq!(
        code, 200,
        "case {case:?}: the stack's events must be readable, got {code} {body}"
    );
    xml_blocks(&body, "member")
        .iter()
        .filter(|event| xml_text(event, "LogicalResourceId").as_deref() == Some(BUCKET))
        .filter_map(|event| xml_text(event, "ResourceStatus"))
        .collect()
}

/// One row of the create table.
struct Row {
    case: &'static str,
    stack: &'static str,
    bucket: &'static str,
    spelling: Spelling,
    /// The blocked set each declared encryption rule names, in rule order.
    rules: Vec<Option<&'static [&'static str]>>,
    /// The value the validation must refuse, with the rule and the entry it sits at — `None`
    /// for a declaration the schema admits.
    refused: Option<(&'static str, usize, usize)>,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a blocked type the schema's set does not carry at all",
            stack: "blocked-type-unknown",
            bucket: "blocked-type-unknown-bucket",
            spelling: Spelling::ApiContainer,
            rules: vec![Some(&["SSE-KMS"])],
            refused: Some(("SSE-KMS", 0, 0)),
        },
        Row {
            case: "a blocked type naming the algorithm the OWNING API publishes for the default",
            stack: "blocked-type-algorithm-name",
            bucket: "blocked-type-algorithm-name-bucket",
            spelling: Spelling::FlatList,
            rules: vec![Some(&[AES256])],
            refused: Some((AES256, 0, 0)),
        },
        Row {
            case: "a blocked type differing from one the set carries only in case",
            stack: "blocked-type-lowercase",
            bucket: "blocked-type-lowercase-bucket",
            spelling: Spelling::ApiContainer,
            rules: vec![Some(&["sse-c"])],
            refused: Some(("sse-c", 0, 0)),
        },
        Row {
            case: "a second rule carrying the value the set does not carry",
            stack: "blocked-type-second-rule",
            bucket: "blocked-type-second-rule-bucket",
            spelling: Spelling::FlatList,
            rules: vec![
                Some(&[BLOCKS_CUSTOMER_KEYS]),
                Some(&[BLOCKS_NOTHING, "SSE-S3"]),
            ],
            refused: Some(("SSE-S3", 1, 1)),
        },
        Row {
            case: "the type the schema's set carries for customer-provided keys",
            stack: "blocked-type-customer-keys",
            bucket: "blocked-type-customer-keys-bucket",
            spelling: Spelling::ApiContainer,
            rules: vec![Some(&[BLOCKS_CUSTOMER_KEYS])],
            refused: None,
        },
        Row {
            case: "the type the schema's set carries for blocking nothing, spelled flat",
            stack: "blocked-type-nothing",
            bucket: "blocked-type-nothing-bucket",
            spelling: Spelling::FlatList,
            rules: vec![Some(&[BLOCKS_NOTHING])],
            refused: None,
        },
        Row {
            case: "a rule naming no blocked set at all",
            stack: "blocked-type-unstated",
            bucket: "blocked-type-unstated-bucket",
            spelling: Spelling::FlatList,
            rules: vec![None],
            refused: None,
        },
    ]
}

/// Every row: a blocked encryption type outside the set its schema states fails the stack
/// before the bucket is touched — the validation result naming the resource, the rejected
/// value, the set and the entry's own path, with no resource status for the bucket and no
/// bucket in Amazon S3 — while a declaration the set admits is deployed and reports exactly the
/// set it declared.
#[tokio::test]
async fn a_blocked_encryption_type_outside_the_schemas_enum_rolls_the_stack_back() {
    for row in rows() {
        let case = row.case;
        // A router of its own per row: what each case is about is its own declaration, not what
        // another row left behind.
        let router = router();
        let template = template(row.bucket, row.spelling, &row.rules);

        let (code, created) = create_stack(&router, row.stack, &template, &[]).await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateStack must answer 200 — the request is valid and the stack \
             exists — got {code} {created}"
        );

        let settled = settled_stack_status(case, &router, REGION, row.stack).await;
        let expected_status = match row.refused {
            Some(_) => status::ROLLBACK_COMPLETE,
            None => status::CREATE_COMPLETE,
        };
        assert_eq!(
            settled, expected_status,
            "case {case:?}: expected the stack to settle {expected_status}, got {settled:?}"
        );

        let results = validation_results(&router, case, row.stack).await;
        let expected_results = row
            .refused
            .map(|(value, rule_index, entry_index)| {
                expected_result(value, row.spelling, rule_index, entry_index)
            })
            .unwrap_or_default();
        assert_eq!(
            results, expected_results,
            "case {case:?}: expected the validation results {expected_results:?}, got {results:?}"
        );

        let statuses = resource_events(&router, case, row.stack).await;
        let held = bucket_exists(&router, case, row.bucket).await;
        match row.refused {
            Some(_) => {
                assert!(
                    statuses.is_empty(),
                    "case {case:?}: a refusal before provisioning must record no status for \
                     {BUCKET}, got {statuses:?}"
                );
                assert!(
                    !held,
                    "case {case:?}: a refusal before provisioning must leave no bucket in \
                     Amazon S3, yet {:?} is there",
                    row.bucket
                );
            }
            None => {
                assert!(
                    !statuses.is_empty(),
                    "case {case:?}: a deployed declaration must record the bucket's statuses, \
                     got none"
                );
                assert!(
                    held,
                    "case {case:?}: a deployed declaration must leave {:?} in Amazon S3",
                    row.bucket
                );
                // The set the schema admits is the one Amazon S3 was really asked for: the
                // declared types where the declaration named a set, and the setting every
                // general purpose bucket carries where it named none.
                let reported = blocked_types(&router, case, row.bucket).await;
                let expected: Vec<Vec<String>> = row
                    .rules
                    .iter()
                    .map(|blocked| {
                        blocked
                            .unwrap_or(&[BLOCKS_CUSTOMER_KEYS])
                            .iter()
                            .map(|kind| (*kind).to_string())
                            .collect()
                    })
                    .collect();
                assert_eq!(
                    reported, expected,
                    "case {case:?}: expected Amazon S3 to report the blocked sets \
                     {expected:?}, got {reported:?}"
                );
            }
        }
    }
}

/// `UpdateStack` with the same template carrying one blocked set.
async fn update_blocked_set(
    router: &MultiServiceRouter,
    stack: &str,
    bucket: &str,
    types: &[&str],
) -> (u16, String) {
    let template = template(bucket, Spelling::ApiContainer, &[Some(types)]);
    call(
        router,
        "UpdateStack",
        &[member("StackName", stack), member("TemplateBody", &template)],
    )
    .await
}

/// The sequence a client performs: a stack deployed with a blocked set the schema states, then
/// updated to a value it does not state — refused at the validation stage, rolled back, with no
/// status recorded for the bucket and the set Amazon S3 holds unchanged — and then updated to
/// the other value the schema states, which completes and is applied.
#[tokio::test]
async fn an_update_to_a_blocked_type_outside_the_enum_leaves_the_bucket_as_it_was() {
    let case = "an update changing the blocked set to a type the schema does not state";
    let router = router();
    let stack = "blocked-type-updated";
    let bucket = "blocked-type-updated-bucket";

    let created_template = template(bucket, Spelling::ApiContainer, &[Some(&[BLOCKS_NOTHING])]);
    let (code, created) = create_stack(&router, stack, &created_template, &[]).await;
    assert_eq!(
        code, 200,
        "case {case:?}: CreateStack must answer 200, got {code} {created}"
    );
    let settled = settled_stack_status(case, &router, REGION, stack).await;
    assert_eq!(
        settled,
        status::CREATE_COMPLETE,
        "case {case:?}: expected the stack to be created, got {settled:?}"
    );
    let reported = blocked_types(&router, case, bucket).await;
    assert_eq!(
        reported,
        vec![vec![BLOCKS_NOTHING.to_string()]],
        "case {case:?}: expected the created bucket to block the declared set, got {reported:?}"
    );
    let statuses_after_create = resource_events(&router, case, stack).await;

    // The same template, with the one member changed to a value the schema's set does not carry.
    let (code, updated) = update_blocked_set(&router, stack, bucket, &["SSE-KMS"]).await;
    assert_eq!(
        code, 200,
        "case {case:?}: UpdateStack must answer 200 — the request itself is valid — got {code} \
         {updated}"
    );
    let settled = settled_stack_status(case, &router, REGION, stack).await;
    assert_eq!(
        settled,
        status::UPDATE_ROLLBACK_COMPLETE,
        "case {case:?}: expected the refused update to roll back, got {settled:?}"
    );
    let results = validation_results(&router, case, stack).await;
    let expected_results = expected_result("SSE-KMS", Spelling::ApiContainer, 0, 0);
    assert_eq!(
        results, expected_results,
        "case {case:?}: expected the validation results {expected_results:?}, got {results:?}"
    );
    let statuses = resource_events(&router, case, stack).await;
    assert_eq!(
        statuses, statuses_after_create,
        "case {case:?}: the refused update must record no further status for {BUCKET}, got \
         {statuses:?} after {statuses_after_create:?}"
    );
    let reported = blocked_types(&router, case, bucket).await;
    assert_eq!(
        reported,
        vec![vec![BLOCKS_NOTHING.to_string()]],
        "case {case:?}: expected the refused update to leave the blocked set as it was, got \
         {reported:?}"
    );

    // ...and the same update to the OTHER value the schema states is applied.
    let case = "an update changing the blocked set to the other type the schema states";
    let (code, updated) = update_blocked_set(&router, stack, bucket, &[BLOCKS_CUSTOMER_KEYS]).await;
    assert_eq!(
        code, 200,
        "case {case:?}: UpdateStack must answer 200, got {code} {updated}"
    );
    let settled = settled_stack_status(case, &router, REGION, stack).await;
    assert_eq!(
        settled,
        status::UPDATE_COMPLETE,
        "case {case:?}: expected the accepted update to complete, got {settled:?}"
    );
    let reported = blocked_types(&router, case, bucket).await;
    assert_eq!(
        reported,
        vec![vec![BLOCKS_CUSTOMER_KEYS.to_string()]],
        "case {case:?}: expected Amazon S3 to hold the set the accepted update declared, got \
         {reported:?}"
    );
}
