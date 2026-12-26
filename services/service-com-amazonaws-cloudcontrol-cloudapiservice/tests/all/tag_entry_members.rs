// SPDX-License-Identifier: CC0-1.0

//! What a resource model's TAG ENTRIES are held to before the request is admitted.
//!
//! The rule every case here holds the service to: **the validation of a resource model against
//! the type's registry schema does not stop at the document's root — a schema states
//! requirements at every level it defines, and a tag entry is an object whose `Key` and `Value`
//! that schema's `Tag` definition both declares `required` and declares `string`. So a model
//! whose tag entry breaks that definition is refused at the front door with
//! `ValidationException`, in the validator's own words and at the JSON POINTER of the instance
//! it judged: an entry that does not carry one of the members at all is reported as the required
//! key missing from THAT entry (`Model validation failed (#/<property>/<index>: required key
//! [<member>] not found)`), an entry carrying a member with a value of another JSON type is
//! reported as the type that member declares against the one it found, at that member's own
//! pointer, and an entry carrying a member with NO VALUE is reported by the reader of the tag
//! entries itself, in its own sentence naming that member (`'<member>' in tag must be a non-null
//! string.`). Nothing is provisioned either way.**
//!
//! A malformed desired state that is admitted provisions a resource whose tags are not what the
//! caller described, and the divergence surfaces only when something reads the tags back. A
//! refusal that names no pointer leaves a client with nothing to locate the failing element by.
//!
//! The rows differ along what the rule generalises over: which member is at fault, HOW it is at
//! fault (absent, null, a value of another JSON type), which entry of the list carries it, which
//! operation carries the model (a create's desired state, the model a patch leaves behind) and
//! which resource type the model is of. The controls are the same models with both members
//! carried, which are provisioned and read back.

use serde_json::{json, Value};

use super::emulator::{code, message, progress, text, Emulator, STATUS_SUCCESS};

/// A type whose schema carries `Tags` as a list of those objects, whose resources live in the
/// CloudWatch Logs service's own store.
const LOG_GROUP: &str = "AWS::Logs::LogGroup";

/// A second such type, whose resources live in this service's own store — so what a row pins is
/// the tag definition rather than one owning service's own reading of a tag set.
const TIMESTREAM_TABLE: &str = "AWS::Timestream::Table";

/// The property a resource type's schema carries its tag entries under, which is the first
/// segment of the pointer a refusal about one states.
pub(crate) const TAGS: &str = "Tags";

/// How the validator states a required member the entry at `position` does not carry: its own
/// required-key clause, at the JSON pointer of that ENTRY.
///
/// Published to the suites that drive a model into the same state by another route
/// (`patch_absent_source_move`), so no two of them spell the validator's wording differently.
pub(crate) fn missing_tag_member_refusal(position: usize, member: &str) -> String {
    format!("Model validation failed (#/{TAGS}/{position}: required key [{member}] not found)")
}

/// How it states a member that entry DOES carry with a value of another JSON type: the type the
/// definition declares against the type it found, at the MEMBER's own pointer.
///
/// Published for the same reason as [`missing_tag_member_refusal`]: another suite drives a model
/// into this state by another route (`patch_absent_source_move`), and no two of them may spell
/// the validator's wording differently.
pub(crate) fn tag_member_type_refusal(position: usize, member: &str, found: &str) -> String {
    format!(
        "Model validation failed (#/{TAGS}/{position}/{member}: expected type: String, found: \
         {found})"
    )
}

/// How the reader of the tag entries states a member an entry carries with NO VALUE: its own
/// fixed sentence, which names the member and nothing else — no pointer, no entry position and
/// no type.
///
/// A member carried as `null` has a value of no type to hold against the `string` the definition
/// declares, so it is the tag reader rather than the schema's `type` keyword that refuses it.
/// Published for the same reason as the two above: `patch_absent_source_move` drives an entry
/// into this state through an operation reading a pointer the model does not hold.
pub(crate) fn null_tag_member_refusal(member: &str) -> String {
    format!("'{member}' in tag must be a non-null string.")
}

/// One row of the malformed-tag table: what it is about, and the tag list the model carries.
struct MalformedTags {
    case: &'static str,
    tags: Value,
    /// The whole refusal the validator states for it.
    refusal: String,
}

fn malformed_rows() -> Vec<MalformedTags> {
    vec![
        MalformedTags {
            case: "an entry carrying no Key at all",
            tags: json!([{ "Value": "x" }]),
            refusal: missing_tag_member_refusal(0, "Key"),
        },
        MalformedTags {
            case: "an entry whose Key is null",
            tags: json!([{ "Key": null, "Value": "x" }]),
            refusal: null_tag_member_refusal("Key"),
        },
        MalformedTags {
            case: "an entry whose Key is a number",
            tags: json!([{ "Key": 7, "Value": "x" }]),
            refusal: tag_member_type_refusal(0, "Key", "Integer"),
        },
        MalformedTags {
            case: "an entry whose Key is an object",
            tags: json!([{ "Key": { "team": "orders" }, "Value": "x" }]),
            refusal: tag_member_type_refusal(0, "Key", "JSONObject"),
        },
        MalformedTags {
            case: "an entry carrying no Value at all",
            tags: json!([{ "Key": "team" }]),
            refusal: missing_tag_member_refusal(0, "Value"),
        },
        MalformedTags {
            case: "an entry whose Value is null",
            tags: json!([{ "Key": "team", "Value": null }]),
            refusal: null_tag_member_refusal("Value"),
        },
        MalformedTags {
            case: "the SECOND entry of the list carrying the fault",
            tags: json!([{ "Key": "team", "Value": "orders" }, { "Value": "x" }]),
            refusal: missing_tag_member_refusal(1, "Key"),
        },
        MalformedTags {
            case: "the FOURTH entry of the list carrying it",
            tags: json!([
                { "Key": "a", "Value": "1" },
                { "Key": "b", "Value": "2" },
                { "Key": "c", "Value": "3" },
                { "Key": "d" },
            ]),
            refusal: missing_tag_member_refusal(3, "Value"),
        },
    ]
}

#[tokio::test]
async fn a_tag_entry_breaking_its_definition_is_refused_and_provisions_nothing() {
    let emulator = Emulator::with_cloudwatch_logs();

    for (index, row) in malformed_rows().into_iter().enumerate() {
        let case = row.case;
        let name = format!("tag-entry-refused-{index}");
        let (status, body) = emulator
            .create(
                LOG_GROUP,
                &json!({ "LogGroupName": &name, "Tags": row.tags }),
                None,
            )
            .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with body {body:?}"
        );
        assert!(
            code(&body).contains("ValidationException"),
            "case {case:?}: expected ValidationException, got {:?} with message {:?}",
            code(&body),
            message(&body)
        );
        let expected = row.refusal.as_str();
        assert_eq!(
            message(&body),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            message(&body)
        );
        // Nothing was provisioned: neither this service nor the owning one holds a group.
        let (status, read) = emulator.get(LOG_GROUP, &name).await;
        assert_eq!(
            status, 400,
            "case {case:?}: a refused create must leave no resource, got {status} with body \
             {read:?}"
        );
        let (status, described) = emulator
            .logs(
                "DescribeLogGroups",
                json!({ "logGroupNamePrefix": &name }),
            )
            .await;
        assert_eq!(status, 200, "case {case:?}: the owning service must answer");
        assert_eq!(
            described["logGroups"].as_array().map(Vec::len),
            Some(0),
            "case {case:?}: the owning service must hold no group, got {described:?}"
        );
    }

    // The control: the same model with both members carried is provisioned, and the tags read
    // back as the caller described them.
    let identifier = emulator
        .provision(
            LOG_GROUP,
            &json!({
                "LogGroupName": "tag-entry-admitted",
                "Tags": [{ "Key": "team", "Value": "orders" }],
            }),
        )
        .await;
    let reported = emulator.properties(LOG_GROUP, &identifier).await;
    assert_eq!(
        reported["Tags"],
        json!([{ "Key": "team", "Value": "orders" }]),
        "case \"a well-formed tag entry\": expected the tags the create described, got \
         {reported:?}"
    );
}

#[tokio::test]
async fn the_rule_holds_for_the_model_a_patch_leaves_behind() {
    // The same validation on the UPDATE path, and on a type of another owning plane: the model
    // a patch leaves behind is validated exactly as a create's desired state is.
    let emulator = Emulator::new();
    let identifier = emulator
        .provision(
            TIMESTREAM_TABLE,
            &json!({
                "TableName": "tag-entry-table",
                "DatabaseName": "metrics",
                "Tags": [{ "Key": "team", "Value": "orders" }],
            }),
        )
        .await;
    let before = emulator.properties(TIMESTREAM_TABLE, &identifier).await;

    // (case, the patch, the refusal the validator states)
    let rows: Vec<(&str, Value, String)> = vec![
        (
            "removing the Key of a tag the resource carries",
            json!([{ "op": "remove", "path": "/Tags/0/Key" }]),
            missing_tag_member_refusal(0, "Key"),
        ),
        (
            "replacing it with null",
            json!([{ "op": "replace", "path": "/Tags/0/Key", "value": null }]),
            null_tag_member_refusal("Key"),
        ),
        (
            "appending an entry with no Value",
            json!([{ "op": "add", "path": "/Tags/-", "value": { "Key": "owner" } }]),
            missing_tag_member_refusal(1, "Value"),
        ),
    ];
    for (case, patch, expected) in rows {
        let (status, body) = emulator
            .update(TIMESTREAM_TABLE, &identifier, &patch, None)
            .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with body {body:?}"
        );
        assert!(
            code(&body).contains("ValidationException"),
            "case {case:?}: expected ValidationException, got {:?}",
            code(&body)
        );
        assert_eq!(
            message(&body),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            message(&body)
        );
        let after = emulator.properties(TIMESTREAM_TABLE, &identifier).await;
        assert_eq!(
            after, before,
            "case {case:?}: a refused patch must leave the resource as it was, got {after:?}"
        );
    }

    // The control: a patch that leaves every entry whole applies.
    let (status, body) = emulator
        .update(
            TIMESTREAM_TABLE,
            &identifier,
            &json!([{ "op": "add", "path": "/Tags/-", "value": { "Key": "owner", "Value": "platform" } }]),
            None,
        )
        .await;
    assert_eq!(
        status, 200,
        "case \"a patch leaving every entry whole\": expected HTTP 200, got {status} with body \
         {body:?}"
    );
    let settled = emulator
        .terminal(&text(&progress(&body), "RequestToken"))
        .await;
    assert_eq!(
        text(&settled, "OperationStatus"),
        STATUS_SUCCESS,
        "case \"a patch leaving every entry whole\": expected the patch to apply, got {settled:?}"
    );
    let after = emulator.properties(TIMESTREAM_TABLE, &identifier).await;
    assert_eq!(
        after["Tags"],
        json!([
            { "Key": "team", "Value": "orders" },
            { "Key": "owner", "Value": "platform" },
        ]),
        "case \"a patch leaving every entry whole\": expected both tags, got {after:?}"
    );
}
