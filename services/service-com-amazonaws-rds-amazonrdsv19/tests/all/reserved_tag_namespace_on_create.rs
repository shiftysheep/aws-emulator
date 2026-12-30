// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the RESERVED tag namespaces on the calls of this front door that
//! take a `Tags` list for the resource they create.
//!
//! The rule under test: `Tag$Key` — "the string value can be from 1 to 128 Unicode characters
//! in length and can't be prefixed with `aws:` or `rds:`" — and `Tag$Value`, which documents
//! the same two prefixes, bind the CALLER that named the tag, on every call that carries one.
//! A create whose `Tags` names a key or value under a reserved prefix is therefore refused as
//! a whole, with HTTP 400 and the Query API's `InvalidParameterValue`, and nothing of it is
//! stored: the resource is not created, and one legal tag sent in the same list is not applied
//! either. The same holds for a caller's own tag WRITE (`AddTagsToResource`), which is the
//! other half of the one rule.
//!
//! The tags in those namespaces still EXIST on resources of this service — AWS writes them
//! from inside itself through no public API at all, which is how a resource a CloudFormation
//! stack provisioned carries the records that service keeps about everything it manages — so
//! the reservation is a rule about WHO names the key. The in-process path one emulated
//! service reaches another on is that inside path (the framework's own
//! `CallbackRecursionDepth` request extension, which nothing a client sends can carry), and a
//! create reaching this service on it still takes a reserved key.
//!
//! The tables span what the rule generalises over: both published prefixes, both halves of a
//! tag (key and value), the reserved tag alone and mixed with a legal one in either position,
//! the prefix as the whole key, the unreserved NEIGHBOUR keys that merely begin with the same
//! letters, and five creates of different resource families — each read back through its own
//! describe to show the refusal left nothing behind.

use service_com_amazonaws_rds_amazonrdsv19::state::RESERVED_TAG_PREFIXES;
use smithy_server_runtime::MultiServiceRouter;

use crate::db_instances::{
    call, emulator, expect_error, expect_ok, form_encode, text, texts, AWS_ENDPOINT, REGION,
};

/// The account every generated emulator presents, for the ARN a tag write addresses.
const ACCOUNT: &str = "000000000000";

/// One create of this front door that takes a `Tags` list: how it is called, and how the
/// resource it would create is read back.
struct CreateRow {
    case: &'static str,
    action: &'static str,
    /// The member the created resource is named by, which the describe below resolves it by
    /// too.
    name_member: &'static str,
    /// The create's other required members.
    extra: &'static [(&'static str, &'static str)],
    /// The report that answers for the resource by name.
    describe: &'static str,
    /// The `awsQueryError` code the describe answers for a name it resolves to nothing.
    not_found_code: &'static str,
}

/// The creates the rule is asserted over: five resource families of this front door, each
/// with a `Tags` member of its own and a not-found fault of its own.
const CREATE_ROWS: &[CreateRow] = &[
    CreateRow {
        case: "a DB cluster parameter group",
        action: "CreateDBClusterParameterGroup",
        name_member: "DBClusterParameterGroupName",
        extra: &[
            ("DBParameterGroupFamily", "neptune1.4"),
            ("Description", "a group under test"),
        ],
        describe: "DescribeDBClusterParameterGroups",
        not_found_code: "DBParameterGroupNotFound",
    },
    CreateRow {
        case: "a DB parameter group",
        action: "CreateDBParameterGroup",
        name_member: "DBParameterGroupName",
        extra: &[
            ("DBParameterGroupFamily", "mysql8.0"),
            ("Description", "a group under test"),
        ],
        describe: "DescribeDBParameterGroups",
        not_found_code: "DBParameterGroupNotFound",
    },
    CreateRow {
        case: "an option group",
        action: "CreateOptionGroup",
        name_member: "OptionGroupName",
        extra: &[
            ("EngineName", "mysql"),
            ("MajorEngineVersion", "8.0"),
            ("OptionGroupDescription", "a group under test"),
        ],
        describe: "DescribeOptionGroups",
        not_found_code: "OptionGroupNotFoundFault",
    },
    CreateRow {
        case: "a global database",
        action: "CreateGlobalCluster",
        name_member: "GlobalClusterIdentifier",
        extra: &[("Engine", "aurora-mysql")],
        describe: "DescribeGlobalClusters",
        not_found_code: "GlobalClusterNotFoundFault",
    },
    CreateRow {
        case: "a DB cluster",
        action: "CreateDBCluster",
        name_member: "DBClusterIdentifier",
        extra: &[("Engine", "aurora-mysql")],
        describe: "DescribeDBClusters",
        not_found_code: "DBClusterNotFoundFault",
    },
];

/// Which half of a tag a row puts the reserved prefix on, which is what the refusal names.
#[derive(Debug, Clone, Copy)]
enum Half {
    Key,
    Value,
}

impl Half {
    /// How Amazon RDS names this half in the refusal: the member KIND, in the plural and in
    /// prose rather than as the modelled member name.
    fn subject(self) -> &'static str {
        match self {
            Self::Key => "Tag keys",
            Self::Value => "Tag values",
        }
    }
}

/// One tag list a caller may not send, built around `prefix`: the case, the tags, and the
/// half the prefix sits on.
struct TagCase {
    case: String,
    tags: Vec<(String, String)>,
    half: Half,
}

/// The refused tag lists for `prefix`: the reserved tag alone, mixed with a legal tag in
/// either position, the prefix as the whole key, and the prefix on the VALUE.
fn refused_tag_cases(prefix: &str) -> Vec<TagCase> {
    vec![
        TagCase {
            case: format!("a key under {prefix}"),
            tags: vec![(format!("{prefix}note"), "x".to_string())],
            half: Half::Key,
        },
        TagCase {
            case: format!("a key under {prefix} after a legal key"),
            tags: vec![
                ("estate".to_string(), "1".to_string()),
                (format!("{prefix}note"), "x".to_string()),
            ],
            half: Half::Key,
        },
        TagCase {
            case: format!("a key under {prefix} before a legal key"),
            tags: vec![
                (format!("{prefix}note"), "x".to_string()),
                ("estate".to_string(), "1".to_string()),
            ],
            half: Half::Key,
        },
        TagCase {
            case: format!("the prefix {prefix} as the whole key"),
            tags: vec![(prefix.to_string(), "x".to_string())],
            half: Half::Key,
        },
        TagCase {
            case: format!("a value under {prefix}"),
            tags: vec![("estate".to_string(), format!("{prefix}owned"))],
            half: Half::Value,
        },
    ]
}

/// The sentence this front door answers a reserved prefix on `subject` with: fixed text, the
/// prefix double-quoted with the colon it ends in, and a terminal period. Neither the key nor
/// the value is echoed, so nothing of the request is substituted beyond the prefix.
fn reserved_prefix_message(subject: &str, prefix: &str) -> String {
    format!("{subject} cannot start with the reserved prefix \"{prefix}\".")
}

/// `Tags.Tag.<n>.Key` / `.Value` for one tag list, as an SDK frames it.
fn tag_params(tags: &[(String, String)]) -> Vec<(String, String)> {
    tags.iter()
        .enumerate()
        .flat_map(|(index, (key, value))| {
            [
                (format!("Tags.Tag.{}.Key", index + 1), key.clone()),
                (format!("Tags.Tag.{}.Value", index + 1), value.clone()),
            ]
        })
        .collect()
}

/// One create of `row` for `name`, carrying `tags`.
async fn create_with_tags(
    router: &MultiServiceRouter,
    row: &CreateRow,
    name: &str,
    tags: &[(String, String)],
) -> (u16, String) {
    let mut params: Vec<(String, String)> =
        vec![(row.name_member.to_string(), name.to_string())];
    params.extend(
        row.extra
            .iter()
            .map(|(member, value)| ((*member).to_string(), (*value).to_string())),
    );
    params.extend(tag_params(tags));
    call(router, row.action, &params).await
}

/// `row`'s describe for `name`.
async fn describe(
    router: &MultiServiceRouter,
    row: &CreateRow,
    name: &str,
) -> (u16, String) {
    call(router, row.describe, &[(row.name_member, name)]).await
}

/// RULE: a create whose `Tags` names a key or a value under a reserved prefix is refused with
/// `InvalidParameterValue` naming the member kind and the prefix, and creates nothing.
#[tokio::test]
async fn a_create_naming_a_reserved_tag_prefix_is_refused_and_stores_nothing() {
    let router = emulator();

    for (row_index, row) in CREATE_ROWS.iter().enumerate() {
        for prefix in RESERVED_TAG_PREFIXES {
            for (case_index, tag_case) in refused_tag_cases(prefix).iter().enumerate() {
                let case = format!("{}: {}", row.case, tag_case.case);
                let name = format!(
                    "emu-rsvtag-{row_index}-{case_index}-{}",
                    prefix.trim_end_matches(':')
                );
                let body = expect_error(
                    &case,
                    create_with_tags(&router, row, &name, &tag_case.tags).await,
                    400,
                    "InvalidParameterValue",
                );
                let message = text(&body, "Message");
                let expected = reserved_prefix_message(tag_case.half.subject(), prefix);
                assert_eq!(
                    message, expected,
                    "case {case:?}: expected {expected:?}, got {message:?}"
                );
                // The whole request was refused: the resource the create named is not
                // there, so neither it nor the legal tag beside the reserved one was kept.
                expect_error(
                    &case,
                    describe(&router, row, &name).await,
                    404,
                    row.not_found_code,
                );
            }
        }
    }
}

/// The keys and values a create MAY carry, which is what makes the refusals above about the
/// reserved prefixes themselves: the unreserved neighbours that begin with the same letters,
/// the prefix somewhere other than the start, and a value that merely opens with `aws`.
const ADMITTED_TAGS: &[(&str, &str, &str)] = &[
    ("an unreserved neighbour of aws:", "aws-note", "x"),
    ("an unreserved neighbour of rds:", "rds-note", "x"),
    ("a key carrying the prefix elsewhere", "estate:aws:owned", "x"),
    ("a value opening with the letters only", "estate", "awsome"),
];

/// RULE: a key or value outside the reserved namespaces is stored, so the create succeeds and
/// the resource is there to read back.
#[tokio::test]
async fn a_create_naming_no_reserved_prefix_is_served() {
    let router = emulator();

    for (row_index, row) in CREATE_ROWS.iter().enumerate() {
        for (case_index, (label, key, value)) in ADMITTED_TAGS.iter().enumerate() {
            let case = format!("{}: {label}", row.case);
            let name = format!("emu-oktag-{row_index}-{case_index}");
            let tags = vec![((*key).to_string(), (*value).to_string())];
            expect_ok(&case, create_with_tags(&router, row, &name, &tags).await);
            // ROUND TRIP: the resource the create stored answers its own describe, under the
            // name the request asked for (folded, as every name of this front door is
            // stored).
            let body = expect_ok(&case, describe(&router, row, &name).await);
            assert!(
                texts(&body, row.name_member)
                    .iter()
                    .any(|reported| reported == &name),
                "case {case:?}: expected {name:?} among the {} the report names, got {body}",
                row.name_member
            );
        }
    }
}

/// One awsQuery call carrying the framework's own in-process stamp — the extension its
/// callback transport puts on every call one emulated service makes to another, and which no
/// request from a socket can carry.
async fn call_in_process(
    router: &MultiServiceRouter,
    action: &str,
    params: &[(String, String)],
) -> (u16, String) {
    let mut body = format!("Action={action}&Version=2014-10-31");
    for (name, value) in params {
        body.push('&');
        body.push_str(name);
        body.push('=');
        body.push_str(&form_encode(value));
    }
    let request = http::Request::builder()
        .method("POST")
        .uri(AWS_ENDPOINT)
        .header("content-type", "application/x-www-form-urlencoded")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEMULATOR/20260101/{REGION}/rds/aws4_request, \
                 SignedHeaders=host, Signature=unverified"
            ),
        )
        .extension(smithy_server_runtime::CallbackRecursionDepth(1))
        .body(bytes::Bytes::from(body))
        .expect("a well-formed test request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let body = String::from_utf8(response.body().to_vec()).expect("a UTF-8 response body");
    (status, body)
}

/// The records AWS itself keeps on a resource a CloudFormation stack provisioned, which is
/// what travels on the in-process path. Source: CloudFormation's own documentation of the
/// tags it adds to the resources of a stack.
const SERVICE_SET_TAGS: &[(&str, &str)] = &[
    ("aws:cloudformation:stack-name", "an-estate"),
    ("aws:cloudformation:logical-id", "Provisioned"),
];

/// RULE: the reservation is about WHO names the key — a create reaching this service on the
/// in-process path another emulated service provisions a resource on still carries a key in
/// the reserved namespace.
#[tokio::test]
async fn a_create_on_the_in_process_path_carries_a_reserved_key() {
    let router = emulator();

    for (index, row) in CREATE_ROWS.iter().enumerate() {
        let case = format!("{}: provisioned in-process", row.case);
        let name = format!("emu-svctag-{index}");
        let mut params: Vec<(String, String)> =
            vec![(row.name_member.to_string(), name.clone())];
        params.extend(
            row.extra
                .iter()
                .map(|(member, value)| ((*member).to_string(), (*value).to_string())),
        );
        params.extend(tag_params(
            &SERVICE_SET_TAGS
                .iter()
                .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
                .collect::<Vec<_>>(),
        ));
        expect_ok(&case, call_in_process(&router, row.action, &params).await);
        // The resource exists: the reserved keys were stored rather than refused.
        let body = expect_ok(&case, describe(&router, row, &name).await);
        assert!(
            texts(&body, row.name_member)
                .iter()
                .any(|reported| reported == &name),
            "case {case:?}: expected {name:?} among the {} the report names, got {body}",
            row.name_member
        );
    }
}

/// RULE: a caller's own tag WRITE is held to the same rule, and the whole batch is refused —
/// a legal key sent beside the reserved one is not applied either.
#[tokio::test]
async fn a_tag_write_naming_a_reserved_prefix_applies_no_tag_of_the_batch() {
    let router = emulator();
    let group = "emu-rsvtag-write-pg";
    expect_ok(
        "the group the tags are written to",
        call(
            &router,
            "CreateDBClusterParameterGroup",
            &[
                ("DBClusterParameterGroupName", group),
                ("DBParameterGroupFamily", "neptune1.4"),
                ("Description", "a group under test"),
            ],
        )
        .await,
    );
    let arn = format!("arn:aws:rds:{REGION}:{ACCOUNT}:cluster-pg:{group}");

    for prefix in RESERVED_TAG_PREFIXES {
        for tag_case in refused_tag_cases(prefix) {
            let case = format!("AddTagsToResource: {}", tag_case.case);
            let mut params: Vec<(String, String)> =
                vec![("ResourceName".to_string(), arn.clone())];
            params.extend(tag_params(&tag_case.tags));
            let body = expect_error(
                &case,
                call(&router, "AddTagsToResource", &params).await,
                400,
                "InvalidParameterValue",
            );
            let message = text(&body, "Message");
            let expected = reserved_prefix_message(tag_case.half.subject(), prefix);
            assert_eq!(
                message, expected,
                "case {case:?}: expected {expected:?}, got {message:?}"
            );
            // Nothing of the batch was applied: the resource carries no tag at all, not even
            // the legal key some of the rows send beside the reserved one.
            let listed = expect_ok(
                &case,
                call(&router, "ListTagsForResource", &[("ResourceName", &arn)]).await,
            );
            assert!(
                texts(&listed, "Key").is_empty(),
                "case {case:?}: expected no tag on the group, got {listed}"
            );
        }
    }
}
