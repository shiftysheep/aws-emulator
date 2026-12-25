// SPDX-License-Identifier: CC0-1.0

//! The one member-reading rule every refusal suite of this target shares.
//!
//! Reading the message a refusal carries is ONE rule — look the member up under the
//! modelled spelling `Message` and under the lowercase `message` the JSON protocols render,
//! and take whichever is present — so it lives once, beside `error_code`, in
//! `report_definition_lifecycle.rs`: [`error_message`] answers the member itself (`None` for
//! a refusal that carries none) and [`error_message_text`] answers its text (the empty
//! string for the same). This suite drives that shared reader through an operation from each
//! suite that used to spell the rule out for itself.
//!
//! Nothing here changes what the service answers: the rows below are refusals the sibling
//! suites already pin, read here through the shared helpers to show the two shapes agree on
//! every one of them and that both spellings are found.

use serde_json::{json, Value};

use service_com_amazonaws_costandusagereportservice_awsorigamiservicegatewayservice as cur;

use cur::state::{
    parquet_preference_not_usable, report_to_update_not_found, TagLimitExceeded,
    MAX_TAGS_PER_REPORT,
};

use super::report_definition_lifecycle::{
    error_code, error_message, error_message_text, minimal_definition, Cur,
};

/// One refusal: the calls that build the account state, the call that is refused, the
/// modelled error code it is reported under, and the message it carries — `None` for a
/// refusal that carries no message member at all.
struct Row {
    case: &'static str,
    setup: Vec<(&'static str, Value)>,
    refused: (&'static str, Value),
    code: &'static str,
    message: Option<String>,
}

/// `count` tags whose keys all differ.
fn tags(count: usize) -> Value {
    Value::Array(
        (0..count)
            .map(|index| json!({ "Key": format!("key-{index}"), "Value": "v" }))
            .collect(),
    )
}

/// A definition that states Parquet in one member only, which is the preference neither
/// write path accepts.
fn half_parquet(report_name: &str) -> Value {
    let mut definition = minimal_definition(report_name);
    definition["Format"] = json!("Parquet");
    definition["Compression"] = json!("GZIP");
    definition
}

/// The refusals of this service that a message is read off, one per operation the former
/// copies of the reading rule served: the update path's not-found refusal and its
/// rename collision, the create path's duplicate name, the per-report tag limit through both
/// paths that attach tags, the Parquet preference through both paths that take a definition,
/// and the tag plane's not-found refusal. The expected text is taken from the crate's own
/// refusal constructors, so this suite pins the READER and the wording stays pinned where it
/// already is (`refusal_message_text.rs`, `tag_limit_refusal.rs`,
/// `parquet_preference_refusal_is_one_rule.rs`).
fn refusal_table() -> Vec<Row> {
    let over_limit = MAX_TAGS_PER_REPORT + 1;
    let crossed = TagLimitExceeded {
        requested: over_limit,
        limit: MAX_TAGS_PER_REPORT,
    };

    vec![
        Row {
            case: "the update path cannot find the report (ModifyReportDefinition)",
            setup: vec![],
            refused: (
                "ModifyReportDefinition",
                json!({
                    "ReportName": "absent-report",
                    "ReportDefinition": minimal_definition("absent-report"),
                }),
            ),
            code: "ValidationException",
            message: report_to_update_not_found("absent-report").message,
        },
        Row {
            case: "the create path crosses the per-report tag limit (PutReportDefinition)",
            setup: vec![],
            refused: (
                "PutReportDefinition",
                json!({
                    "ReportDefinition": minimal_definition("tagged-report"),
                    "Tags": tags(over_limit),
                }),
            ),
            code: "ValidationException",
            message: crossed.refusal_on_create().message,
        },
        Row {
            case: "the merge path crosses the per-report tag limit (TagResource)",
            setup: vec![(
                "PutReportDefinition",
                json!({ "ReportDefinition": minimal_definition("merge-report") }),
            )],
            refused: (
                "TagResource",
                json!({ "ReportName": "merge-report", "Tags": tags(over_limit) }),
            ),
            code: "ValidationException",
            message: crossed.refusal_on_merge().message,
        },
        Row {
            case: "the create path gets an unusable Parquet preference (PutReportDefinition)",
            setup: vec![],
            refused: (
                "PutReportDefinition",
                json!({ "ReportDefinition": half_parquet("parquet-create") }),
            ),
            code: "ValidationException",
            message: parquet_preference_not_usable().message,
        },
        Row {
            case: "the update path gets an unusable Parquet preference (ModifyReportDefinition)",
            setup: vec![(
                "PutReportDefinition",
                json!({ "ReportDefinition": minimal_definition("parquet-update") }),
            )],
            refused: (
                "ModifyReportDefinition",
                json!({
                    "ReportName": "parquet-update",
                    "ReportDefinition": half_parquet("parquet-update"),
                }),
            ),
            code: "ValidationException",
            message: parquet_preference_not_usable().message,
        },
        Row {
            case: "the update path renames onto a held name (ModifyReportDefinition)",
            setup: vec![
                (
                    "PutReportDefinition",
                    json!({ "ReportDefinition": minimal_definition("renamed-report") }),
                ),
                (
                    "PutReportDefinition",
                    json!({ "ReportDefinition": minimal_definition("held-report") }),
                ),
            ],
            refused: (
                "ModifyReportDefinition",
                json!({
                    "ReportName": "renamed-report",
                    "ReportDefinition": minimal_definition("held-report"),
                }),
            ),
            code: "ValidationException",
            message: None,
        },
        Row {
            case: "the create path gets a name the account holds (PutReportDefinition)",
            setup: vec![(
                "PutReportDefinition",
                json!({ "ReportDefinition": minimal_definition("duplicate-report") }),
            )],
            refused: (
                "PutReportDefinition",
                json!({ "ReportDefinition": minimal_definition("duplicate-report") }),
            ),
            code: "DuplicateReportNameException",
            message: None,
        },
        Row {
            case: "the tag plane cannot find the report (ListTagsForResource)",
            setup: vec![],
            refused: (
                "ListTagsForResource",
                json!({ "ReportName": "absent-report" }),
            ),
            code: "ResourceNotFoundException",
            message: None,
        },
    ]
}

#[tokio::test]
async fn every_refusal_path_is_read_through_the_one_shared_message_reader() {
    for row in refusal_table() {
        let Row {
            case,
            setup,
            refused,
            code,
            message,
        } = row;
        let cur = Cur::new();
        for (operation, body) in &setup {
            let (status, response) = cur.call(operation, body).await;
            assert_eq!(
                status, 200,
                "case {case:?}: setup call {operation} got {status} {response:?}"
            );
        }

        let (operation, body) = &refused;
        let (status, response) = cur.call(operation, body).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400 from {operation}, got {status} {response:?}"
        );
        assert_eq!(
            error_code(&response),
            code,
            "case {case:?}: expected error code {code}, got {:?}",
            error_code(&response)
        );

        let read = error_message(&response).and_then(Value::as_str);
        assert_eq!(
            read,
            message.as_deref(),
            "case {case:?}: expected the member reader to answer {:?}, got {read:?} from \
             {response:?}",
            message.as_deref()
        );
        let text = error_message_text(&response);
        assert_eq!(
            text,
            message.clone().unwrap_or_default(),
            "case {case:?}: expected the text reader to answer {:?}, got {text:?} from \
             {response:?}",
            message.clone().unwrap_or_default()
        );
    }
}

#[tokio::test]
async fn the_shared_reader_finds_the_member_under_either_spelling() {
    // The rule the two readers implement, over the forms an error body can take: the
    // modelled spelling `Message`, the lowercase `message` the JSON protocols render, both
    // (the modelled spelling is the one answered), and neither — which is what a refusal
    // reporting a resource-state condition sends, and reads as no message rather than as an
    // empty one.
    let cases: Vec<(&str, Value, Option<&str>)> = vec![
        (
            "the modelled spelling",
            json!({ "__type": "ValidationException", "Message": "modelled" }),
            Some("modelled"),
        ),
        (
            "the lowercase spelling the JSON protocols render",
            json!({ "__type": "ValidationException", "message": "rendered" }),
            Some("rendered"),
        ),
        (
            "both spellings present",
            json!({ "__type": "ValidationException", "Message": "modelled", "message": "rendered" }),
            Some("modelled"),
        ),
        (
            "no message member at all",
            json!({ "__type": "DuplicateReportNameException" }),
            None,
        ),
        ("an empty body", json!({}), None),
    ];

    for (case, body, expected) in cases {
        let read = error_message(&body).and_then(Value::as_str);
        assert_eq!(
            read, expected,
            "case {case:?}: expected the member reader to answer {expected:?}, got {read:?}"
        );
        let text = error_message_text(&body);
        assert_eq!(
            text,
            expected.unwrap_or_default(),
            "case {case:?}: expected the text reader to answer {:?}, got {text:?}",
            expected.unwrap_or_default()
        );
    }
}
