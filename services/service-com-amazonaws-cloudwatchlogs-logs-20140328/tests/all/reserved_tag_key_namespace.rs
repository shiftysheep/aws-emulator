// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the tag-key namespace Amazon Web Services keeps for its own tags, over
//! EVERY door of this service a caller supplies tag keys through.
//!
//! The rule under test: a tag key in that namespace is not a CALLER's to assign, so every
//! CloudWatch Logs request a client makes carrying one — the dedicated tagging calls and each
//! create that carries a tag set in alike — is refused `InvalidParameterException` with the
//! service's one fixed sentence for the rule, and stores nothing at all: no resource is created
//! and no tag is assigned. What is reserved is the PREFIX rather than one spelling of it, so a
//! key is matched against it without regard to case, while a key that merely looks reserved —
//! the letters without the colon that makes the prefix, or the prefix anywhere but at the start
//! — stays the caller's to assign. The keys in that namespace nonetheless EXIST on resources of
//! this service, because AWS's own services write them through no public API at all (the
//! provenance a CloudFormation stack records on each resource it provisions), so the reservation
//! is a rule about WHO names the key: a request another emulated service makes in-process
//! carries one through.
//!
//! The same reading of a reserved namespace covers a log group's NAME, which CloudWatch Logs
//! reserves the `aws/` prefix of ("Log group names can't start with the string aws/",
//! `CreateLogGroup`'s own documentation), refused with that rule's own fixed sentence.
//!
//! Every case drives the service the way a client does — `POST /` with
//! `X-Amz-Target: Logs_20140328.<Operation>` through the router that mounts it — so a response
//! that is not computed from the shared store cannot pass, and what a create did or did not
//! store is read back through the operation that enumerates it.
//!
//! The tables span what the rule generalises over rather than one request: every operation that
//! takes caller-supplied tag keys, reserved keys in each spelling of the prefix and the prefix
//! alone, a reserved key sitting among keys that are the caller's, the reserved-looking keys the
//! rule does NOT refuse, the same reserved keys arriving on the in-process path, and — for the
//! name rule — names at and around the reserved prefix.

use serde_json::{json, Map, Value};

use service_com_amazonaws_cloudwatchlogs_logs_20140328::state::RESERVED_TAG_KEY_PREFIX;

use crate::harness::Logs;

/// The refusal class every operation here models for a parameter specified incorrectly.
const INVALID_PARAMETER: &str = "InvalidParameterException";

/// The service's whole sentence for a request naming a tag key in the reserved namespace. Fixed
/// text for the rule: it names nothing the request chose, so every such refusal reads alike.
const RESERVED_TAG_KEY_MESSAGE: &str = "Tags starting with 'AWS:' are reserved for AWS use.";

/// The service's whole sentence for a create whose log group name is in the reserved prefix.
const RESERVED_NAME_MESSAGE: &str = "Log groups starting with AWS/ are reserved for AWS.";

/// The log group the two dedicated tagging doors point at, created by every test that uses
/// them.
const TAGGED_GROUP: &str = "reserved-namespace/tagged-group";

/// A lookup table body: a header row naming the columns and one data row, the smallest content
/// `CreateLookupTable$tableBody` is read from.
const TABLE_BODY: &str = "user,team\nalice,platform\n";

/// The physical target and the role a destination is created with (`PutDestination$targetArn`'s
/// own example is a Kinesis stream; the role is one of the caller's own account).
const TARGET_ARN: &str = "arn:aws:kinesis:eu-west-2:123456789012:stream/log-events";
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/CWLtoKinesisRole";

/// Every operation of this service a caller supplies TAG KEYS to: the two dedicated tagging
/// calls and each create whose input carries a `Tags` map
/// (`smithy_query(query="operation",operation="CreateLogGroup,CreateLogAnomalyDetector,CreateLookupTable,PutDestination")`
/// — each takes `tags` targeting `Tags` and models `InvalidParameterException`).
#[derive(Clone, Copy, Debug)]
enum Door {
    CreateLogGroup,
    CreateLogAnomalyDetector,
    CreateLookupTable,
    PutDestination,
    TagResource,
    TagLogGroup,
}

/// The doors every table below runs over.
const DOORS: [Door; 6] = [
    Door::CreateLogGroup,
    Door::CreateLogAnomalyDetector,
    Door::CreateLookupTable,
    Door::PutDestination,
    Door::TagResource,
    Door::TagLogGroup,
];

impl Door {
    /// The wire operation this door is.
    fn operation(self) -> &'static str {
        match self {
            Door::CreateLogGroup => "CreateLogGroup",
            Door::CreateLogAnomalyDetector => "CreateLogAnomalyDetector",
            Door::CreateLookupTable => "CreateLookupTable",
            Door::PutDestination => "PutDestination",
            Door::TagResource => "TagResource",
            Door::TagLogGroup => "TagLogGroup",
        }
    }

    /// Whether this door CREATES the resource it tags, so a refusal has a resource to leave
    /// unstored.
    fn creates(self) -> bool {
        !matches!(self, Door::TagResource | Door::TagLogGroup)
    }

    /// The name the resource of case `index` is created under, inside the member's own pattern:
    /// `logGroupName` is `^[\.\-_/#A-Za-z0-9]+$`, `lookupTableName` `^[a-zA-Z0-9_]+$`,
    /// `destinationName` `^[^:*]*$` and `detectorName` carries none.
    fn resource(self, index: usize) -> String {
        match self {
            Door::CreateLogGroup => format!("reserved-namespace/group-{index}"),
            Door::CreateLogAnomalyDetector => format!("reserved namespace detector {index}"),
            Door::CreateLookupTable => format!("reserved_namespace_table_{index}"),
            Door::PutDestination => format!("reserved-namespace-destination-{index}"),
            Door::TagResource | Door::TagLogGroup => TAGGED_GROUP.to_string(),
        }
    }

    /// The request this door carries `tags` in on.
    fn body(self, fixture: &Fixture, resource: &str, tags: &Value) -> Value {
        match self {
            Door::CreateLogGroup => json!({"logGroupName": resource, "tags": tags}),
            Door::CreateLogAnomalyDetector => json!({
                "logGroupArnList": [fixture.group_arn],
                "detectorName": resource,
                "tags": tags,
            }),
            Door::CreateLookupTable => {
                json!({"lookupTableName": resource, "tableBody": TABLE_BODY, "tags": tags})
            }
            Door::PutDestination => json!({
                "destinationName": resource,
                "targetArn": TARGET_ARN,
                "roleArn": ROLE_ARN,
                "tags": tags,
            }),
            Door::TagResource => json!({"resourceArn": fixture.group_arn, "tags": tags}),
            Door::TagLogGroup => json!({"logGroupName": TAGGED_GROUP, "tags": tags}),
        }
    }
}

/// The log group the tagging doors and the detector creates point at, and the ARN form the
/// generic tagging API names it by.
struct Fixture {
    group_arn: String,
}

impl Fixture {
    async fn new(logs: &Logs) -> Self {
        logs.ok("CreateLogGroup", &json!({"logGroupName": TAGGED_GROUP}))
            .await;
        let (_wildcard, group_arn) = logs.group_arns(TAGGED_GROUP).await;
        Self { group_arn }
    }
}

/// A tag map as the wire carries one.
fn tags_of(tags: &[(&str, &str)]) -> Value {
    Value::Object(
        tags.iter()
            .map(|(key, value)| ((*key).to_string(), json!(value)))
            .collect::<Map<String, Value>>(),
    )
}

/// The names one enumeration reports, under the member that carries them.
async fn reported_names(
    logs: &Logs,
    operation: &str,
    collection: &str,
    member: &str,
) -> Vec<String> {
    let page = logs.ok(operation, &json!({})).await;
    page.get(collection)
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|item| {
            item.get(member)
                .and_then(Value::as_str)
                .map(ToString::to_string)
        })
        .collect()
}

/// Whether the account holds the resource `resource` of the kind this door creates — read back
/// through the operation that enumerates that kind, so it is what a client can see.
async fn holds(logs: &Logs, door: Door, resource: &str) -> bool {
    match door {
        Door::CreateLogGroup => logs.describe_group(resource).await.is_some(),
        Door::CreateLogAnomalyDetector => {
            reported_names(
                logs,
                "ListLogAnomalyDetectors",
                "anomalyDetectors",
                "detectorName",
            )
            .await
            .iter()
            .any(|name| name == resource)
        }
        Door::CreateLookupTable => {
            reported_names(logs, "DescribeLookupTables", "lookupTables", "lookupTableName")
                .await
                .iter()
                .any(|name| name == resource)
        }
        Door::PutDestination => {
            reported_names(logs, "DescribeDestinations", "destinations", "destinationName")
                .await
                .iter()
                .any(|name| name == resource)
        }
        Door::TagResource | Door::TagLogGroup => true,
    }
}

/// The tag set the log group the tagging doors point at holds, through the wire reader.
async fn tagged_group_tags(logs: &Logs) -> Map<String, Value> {
    let response = logs
        .ok("ListTagsLogGroup", &json!({"logGroupName": TAGGED_GROUP}))
        .await;
    response
        .get("tags")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_else(|| panic!("ListTagsLogGroup must report a tag set, got {response}"))
}

/// The tag keys the rule refuses: the prefix in each spelling, the prefix alone, and keys under
/// it that AWS itself assigns.
fn reserved_keys() -> Vec<(&'static str, String)> {
    vec![
        ("the documented spelling", format!("{RESERVED_TAG_KEY_PREFIX}createdBy")),
        ("a key AWS itself assigns", "aws:cloudformation:stack-name".to_string()),
        ("the prefix in capitals", "AWS:Billing".to_string()),
        ("the prefix in mixed case", "Aws:billing".to_string()),
        ("the prefix alone", RESERVED_TAG_KEY_PREFIX.to_string()),
    ]
}

/// The tag keys the rule leaves alone: reserved-LOOKING keys that are the caller's own.
fn callers_keys() -> Vec<(&'static str, &'static str)> {
    vec![
        ("the letters without the colon", "awsome.key"),
        ("a longer word in capitals", "AWSBilling"),
        ("the prefix inside the key", "team:aws:owner"),
        ("the letters inside a word", "sawstooth"),
        ("a key naming nothing reserved", "Team"),
    ]
}

#[tokio::test]
async fn every_door_onto_a_tag_set_refuses_a_key_in_the_reserved_namespace() {
    let logs = Logs::new();
    let fixture = Fixture::new(&logs).await;

    for (index, (label, key)) in reserved_keys().into_iter().enumerate() {
        for door in DOORS {
            let operation = door.operation();
            let resource = door.resource(index);
            let body = door.body(&fixture, &resource, &tags_of(&[(key.as_str(), "value")]));

            let (code, message) = logs.refusal(operation, &body).await;
            assert_eq!(
                code, INVALID_PARAMETER,
                "case {label} {key:?} at {operation}: a reserved tag key is refused as a \
                 parameter specified incorrectly, got {code}"
            );
            assert_eq!(
                message, RESERVED_TAG_KEY_MESSAGE,
                "case {label} {key:?} at {operation}: the refusal carries the rule's own \
                 sentence, got {message:?}"
            );

            if door.creates() {
                let stored = holds(&logs, door, &resource).await;
                assert!(
                    !stored,
                    "case {label} {key:?} at {operation}: a refused create stores no resource, \
                     yet {resource:?} is there"
                );
            }
        }

        // Neither tagging door assigned anything either: the group they point at still holds the
        // empty tag set it was created with.
        let tags = tagged_group_tags(&logs).await;
        assert!(
            tags.is_empty(),
            "case {label} {key:?}: a refused tagging call assigns nothing, got {tags:?}"
        );
    }
}

#[tokio::test]
async fn a_reserved_key_among_the_callers_own_refuses_the_whole_request() {
    let logs = Logs::new();
    let fixture = Fixture::new(&logs).await;

    // The map carries keys that are plainly the caller's on either side of one reserved key, so
    // the rule is judged over the WHOLE map rather than its first entry.
    let tags = tags_of(&[
        ("Team", "observability"),
        ("aws:createdBy", "someone"),
        ("Zone", "eu-west-2"),
    ]);

    for door in DOORS {
        let operation = door.operation();
        let resource = door.resource(0);
        let (code, message) = logs
            .refusal(operation, &door.body(&fixture, &resource, &tags))
            .await;
        assert_eq!(
            (code.as_str(), message.as_str()),
            (INVALID_PARAMETER, RESERVED_TAG_KEY_MESSAGE),
            "case a reserved key among the caller's own at {operation}: the whole request is \
             refused with the rule's own refusal, got {code}/{message:?}"
        );
        if door.creates() {
            let stored = holds(&logs, door, &resource).await;
            assert!(
                !stored,
                "case a reserved key among the caller's own at {operation}: nothing is stored, \
                 yet {resource:?} is there"
            );
        }
    }

    let held = tagged_group_tags(&logs).await;
    assert!(
        held.is_empty(),
        "case a reserved key among the caller's own: not one key of the map is assigned, \
         got {held:?}"
    );
}

#[tokio::test]
async fn a_reserved_looking_tag_key_is_the_callers_to_assign() {
    let logs = Logs::new();
    let fixture = Fixture::new(&logs).await;

    let mut expected_on_the_group: Vec<(String, String)> = Vec::new();
    for (index, (label, key)) in callers_keys().into_iter().enumerate() {
        for door in DOORS {
            let operation = door.operation();
            let resource = door.resource(index);
            logs.ok(
                operation,
                &door.body(&fixture, &resource, &tags_of(&[(key, "value")])),
            )
            .await;

            if door.creates() {
                let stored = holds(&logs, door, &resource).await;
                assert!(
                    stored,
                    "case {label} {key:?} at {operation}: a key outside the reserved namespace is \
                     the caller's, so the resource {resource:?} is created"
                );
            }
        }

        expected_on_the_group.push((key.to_string(), "value".to_string()));
        let held = tagged_group_tags(&logs).await;
        let reported: Vec<(String, String)> = held
            .iter()
            .map(|(name, value)| {
                (
                    name.clone(),
                    value.as_str().unwrap_or_default().to_string(),
                )
            })
            .collect();
        let mut expected = expected_on_the_group.clone();
        expected.sort();
        let mut got = reported.clone();
        got.sort();
        assert_eq!(
            got, expected,
            "case {label} {key:?}: the tagging doors assign exactly the keys they named, \
             expected {expected:?}, got {got:?}"
        );
    }
}

#[tokio::test]
async fn the_in_process_path_carries_the_keys_aws_itself_writes() {
    let logs = Logs::new();
    let fixture = Fixture::new(&logs).await;

    // The keys AWS's own services write: the provenance a stack records on each resource it
    // provisions, and the key that records who created one. A client is refused every one of
    // them (the table above); the in-process path carries them.
    let service_keys = [
        ("the stack a resource belongs to", "aws:cloudformation:stack-name"),
        ("the stack's own id", "aws:cloudformation:stack-id"),
        ("the resource's logical id", "aws:cloudformation:logical-id"),
        ("who created the resource", "aws:createdBy"),
    ];

    let mut expected_on_the_group: Vec<(String, String)> = Vec::new();
    for (index, (label, key)) in service_keys.into_iter().enumerate() {
        for door in DOORS {
            let operation = door.operation();
            let resource = door.resource(index);
            logs.ok_in_process(
                operation,
                &door.body(&fixture, &resource, &tags_of(&[(key, "stated")])),
            )
            .await;

            if door.creates() {
                let stored = holds(&logs, door, &resource).await;
                assert!(
                    stored,
                    "case {label} {key:?} at {operation}: the path AWS's own tags arrive on is \
                     carried through, so {resource:?} is created"
                );
            }
        }

        expected_on_the_group.push((key.to_string(), "stated".to_string()));
        let held = tagged_group_tags(&logs).await;
        let reported: Vec<(String, String)> = held
            .iter()
            .map(|(name, value)| (name.clone(), value.as_str().unwrap_or_default().to_string()))
            .collect();
        let mut expected = expected_on_the_group.clone();
        expected.sort();
        let mut got = reported;
        got.sort();
        assert_eq!(
            got, expected,
            "case {label} {key:?}: a key written on the in-process path is stored and read back, \
             expected {expected:?}, got {got:?}"
        );
    }

    // The allowance is on the PATH: the very same keys from a client are still refused, and the
    // tag set the in-process writes built is left exactly as it was.
    let (code, message) = logs
        .refusal(
            "TagLogGroup",
            &json!({
                "logGroupName": TAGGED_GROUP,
                "tags": {"aws:cloudformation:stack-name": "forged"},
            }),
        )
        .await;
    assert_eq!(
        (code.as_str(), message.as_str()),
        (INVALID_PARAMETER, RESERVED_TAG_KEY_MESSAGE),
        "case a client naming a key AWS wrote: the caller is still refused, got {code}/{message:?}"
    );
    let held = tagged_group_tags(&logs).await;
    assert_eq!(
        held.get("aws:cloudformation:stack-name")
            .and_then(Value::as_str),
        Some("stated"),
        "case a client naming a key AWS wrote: the refused call changes nothing, got {held:?}"
    );
}

#[tokio::test]
async fn a_log_group_name_in_the_reserved_prefix_is_refused_with_the_rules_own_sentence() {
    let logs = Logs::new();

    // (what the row varies, the name, whether it is the caller's to create). The reserved prefix
    // is the documented `aws/`; a name that merely carries those letters, or carries the prefix
    // anywhere but at the start, is a name the account may hold. Every name is inside
    // `logGroupName`'s own pattern (`^[\.\-_/#A-Za-z0-9]+$`).
    let cases: Vec<(&str, &str, bool)> = vec![
        ("the prefix alone", "aws/", false),
        ("a group directly under it", "aws/reserved", false),
        ("a nested group under it", "aws/lambda/emulator-probe", false),
        ("the letters without the slash", "awsome-group", true),
        ("the prefix behind a slash", "/aws/lambda/emulator-probe", true),
        ("the prefix inside the name", "team/aws/group", true),
        ("the letters in capitals", "AWSBilling", true),
    ];

    for (label, name, is_callers) in cases {
        if is_callers {
            logs.ok("CreateLogGroup", &json!({"logGroupName": name}))
                .await;
            let held = logs.describe_group(name).await;
            assert!(
                held.is_some(),
                "case {label} {name:?}: a name outside the reserved prefix is the caller's to \
                 create, got {held:?}"
            );
        } else {
            let (code, message) = logs
                .refusal("CreateLogGroup", &json!({"logGroupName": name}))
                .await;
            assert_eq!(
                code, INVALID_PARAMETER,
                "case {label} {name:?}: a reserved name is refused as a parameter specified \
                 incorrectly, got {code}"
            );
            assert_eq!(
                message, RESERVED_NAME_MESSAGE,
                "case {label} {name:?}: the refusal carries the rule's own sentence, \
                 got {message:?}"
            );
            let held = logs.describe_group(name).await;
            assert!(
                held.is_none(),
                "case {label} {name:?}: a refused create stores no log group, got {held:?}"
            );
        }
    }
}
