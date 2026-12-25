// SPDX-License-Identifier: CC0-1.0

//! What a `move` or a `copy` whose SOURCE the resource model does not carry does.
//!
//! The rule every case here holds the service to: **both operations READ the value at `from` and
//! write it at `path` — RFC 6902 states a `move` as the removal of that value followed by an
//! `add` of it, and a `copy` as the `add` alone. A `from` the model does not carry resolves to
//! NO VALUE, so the `add` writes a null at `path`, and the document is not refused for it: what
//! the model then HOLDS is judged by the resource's own validation, which is where a refusal
//! about a value belongs. So a member the resource type types is refused for the null, naming
//! that member, and a member the type admits a null at is applied — the document's later
//! operations included.**
//!
//! A caller told its patch is structurally impossible rewrites the patch; a caller told the
//! resulting value is wrong rewrites the value. Only the second is true of an operation reading
//! a path the model does not hold, and the message a client matches on must say so — never a
//! patch-library sentence naming an internal operation label and a pointer the caller did not
//! send.
//!
//! The rows differ along what the rule generalises over: which operation reads the absent source
//! (`move`, `copy`), where that source is (a top-level property, a member of an object the model
//! does carry, an index past the end of a list), what the target is (a member an item definition
//! requires a string for, a property the type's schema types as an integer out of a published
//! set, one it types as an object, a property the type admits any value at), and what follows in
//! the document. The control is the same document with a source the model DOES carry, which
//! moves the value.
//!
//! `patch_path_refusals` holds the neighbouring rule: the pointer either operation WRITES
//! through is resolved against the model like every other operation's, so a target the model
//! cannot take still refuses the document.

use serde_json::{json, Value};

use super::emulator::{code, message, progress, text, Emulator, STATUS_SUCCESS};
use super::tag_entry_members::tag_member_type_refusal;

/// The type whose model carries a tag list of `{ Key, Value }` objects, in the CloudWatch Logs
/// service's own store.
const LOG_GROUP: &str = "AWS::Logs::LogGroup";

/// A type whose resources live in this service's own store and whose schema types none of the
/// properties a row below moves into, so the model a move leaves there is one the type admits.
const STREAM: &str = "AWS::KinesisVideo::Stream";

/// How the resource type's own model validation refuses a model carrying a null at `property`,
/// where the schema types that property and publishes no set of values for it: the type it
/// declared and the type it found.
fn typed_property_refusal(property: &str, declared: &str) -> String {
    format!("Model validation failed (#/{property}: expected type: {declared}, found: Null)")
}

/// The same refusal where the schema states the property as a COMPOSITION — a declared type and
/// a published value set — which a null matches neither subschema of.
fn enumerated_property_refusal(property: &str, declared: &str) -> String {
    format!(
        "Model validation failed (#/{property}: #: only 0 subschema matches out of 2\n\
         #/{property}: expected type: {declared}, found: Null\n\
         #/{property}: failed validation constraint for keyword [enum])"
    )
}

/// The tags a group carries before each case patches it.
fn tags() -> Value {
    json!([
        { "Key": "team", "Value": "orders" },
        { "Key": "owner", "Value": "platform" },
    ])
}

#[tokio::test]
async fn an_absent_source_leaves_a_null_the_resources_own_validation_judges() {
    let emulator = Emulator::with_cloudwatch_logs();
    let identifier = emulator
        .provision(
            LOG_GROUP,
            &json!({
                "LogGroupName": "absent-source-move",
                "Tags": tags(),
                // Set here because a group reports this property only once something has set
                // it, and one row's document goes on to replace it.
                "RetentionInDays": 7,
            }),
        )
        .await;
    let before = emulator.properties(LOG_GROUP, &identifier).await;

    // (case, the patch, the refusal the resource's own validation states)
    let rows: Vec<(&str, Value, String)> = vec![
        (
            "moving from a member of a tag the entry does not carry",
            json!([
                { "op": "move", "from": "/Tags/1/Owner", "path": "/Tags/1/Key" },
                { "op": "add", "path": "/Tags/1/Value", "value": "moved" },
                { "op": "replace", "path": "/RetentionInDays", "value": 3 },
            ]),
            tag_member_type_refusal(1, "Key", "Null"),
        ),
        (
            "moving from a top-level property the model does not carry",
            json!([{ "op": "move", "from": "/NoSuchProperty", "path": "/Tags/0/Value" }]),
            tag_member_type_refusal(0, "Value", "Null"),
        ),
        (
            "moving from an index past the end of the list",
            json!([{ "op": "move", "from": "/Tags/9", "path": "/Tags/0/Key" }]),
            tag_member_type_refusal(0, "Key", "Null"),
        ),
        (
            "moving into a property the schema types out of a published set",
            json!([{ "op": "move", "from": "/NoSuchProperty", "path": "/RetentionInDays" }]),
            enumerated_property_refusal("RetentionInDays", "Integer"),
        ),
        (
            "moving into a property the schema types as an object",
            json!([{ "op": "move", "from": "/NoSuchProperty", "path": "/DataProtectionPolicy" }]),
            typed_property_refusal("DataProtectionPolicy", "JSONObject"),
        ),
        (
            "moving into that property after an operation that applies",
            json!([
                { "op": "add", "path": "/KmsKeyId", "value": "alias/orders" },
                { "op": "move", "from": "/NoSuchProperty", "path": "/DataProtectionPolicy" },
            ]),
            typed_property_refusal("DataProtectionPolicy", "JSONObject"),
        ),
        (
            "copying from a top-level property the model does not carry",
            json!([{ "op": "copy", "from": "/NoSuchProperty", "path": "/RetentionInDays" }]),
            enumerated_property_refusal("RetentionInDays", "Integer"),
        ),
        (
            "copying from a member of an object the model does carry",
            json!([{ "op": "copy", "from": "/Tags/0/Owner", "path": "/DataProtectionPolicy" }]),
            typed_property_refusal("DataProtectionPolicy", "JSONObject"),
        ),
        (
            "copying from a property an earlier operation of the document emptied",
            json!([
                { "op": "move", "from": "/NoSuchProperty", "path": "/KmsKeyId" },
                { "op": "copy", "from": "/KmsKeyId", "path": "/RetentionInDays" },
            ]),
            // The schema types the property the move emptied as well, and the validator reports
            // the first property of the type's own order that the model breaks.
            typed_property_refusal("KmsKeyId", "String"),
        ),
    ];

    for (case, patch, expected) in rows {
        let (status, body) = emulator.update(LOG_GROUP, &identifier, &patch, None).await;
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
            "case {case:?}: expected the resource's own validation {expected:?}, got {:?}",
            message(&body)
        );
        let stated = message(&body);
        assert!(
            !stated.contains("MOVE Operation")
                && !stated.contains("COPY Operation")
                && !stated.contains("noSuchPath"),
            "case {case:?}: expected no patch-reader sentence, got {stated:?}"
        );
        // Nothing of the document applied: the resource is exactly as it was, the later
        // operations included.
        let after = emulator.properties(LOG_GROUP, &identifier).await;
        assert_eq!(
            after, before,
            "case {case:?}: a refused document must change nothing, got {after:?}"
        );
    }
}

#[tokio::test]
async fn such_an_operation_applies_where_the_model_it_leaves_is_one_the_type_admits() {
    let emulator = Emulator::new();
    let identifier = emulator
        .provision(
            STREAM,
            &json!({
                "StreamName": "absent-source-move-applied",
                "DeviceName": "camera-1",
            }),
        )
        .await;

    // The target is a property this type's schema types nothing for, so the null the move
    // leaves is a model the type admits and the document applies — the later operations
    // included.
    let (status, body) = emulator
        .update(
            STREAM,
            &identifier,
            &json!([
                { "op": "move", "from": "/NoSuchProperty", "path": "/DeviceName" },
                { "op": "add", "path": "/MediaType", "value": "video/h264" },
            ]),
            None,
        )
        .await;
    assert_eq!(
        status, 200,
        "expected the document to be accepted, got {status} with body {body:?}"
    );
    let settled = emulator
        .terminal(&text(&progress(&body), "RequestToken"))
        .await;
    assert_eq!(
        text(&settled, "OperationStatus"),
        STATUS_SUCCESS,
        "expected the document to apply, got {settled:?}"
    );
    let after = emulator.properties(STREAM, &identifier).await;
    assert_eq!(
        after["DeviceName"],
        Value::Null,
        "expected the move to leave the member holding a null, got {after:?}"
    );
    assert_eq!(
        after["MediaType"],
        json!("video/h264"),
        "expected the operation after the move to have applied, got {after:?}"
    );

    // The control: a move whose source the model DOES carry moves the value, so what the rows
    // above show is the absent source rather than a move this service will not apply.
    let (status, body) = emulator
        .update(
            STREAM,
            &identifier,
            &json!([{ "op": "move", "from": "/MediaType", "path": "/DeviceName" }]),
            None,
        )
        .await;
    assert_eq!(
        status, 200,
        "case \"a move whose source the model carries\": expected the document to be accepted, \
         got {status} with body {body:?}"
    );
    emulator
        .terminal(&text(&progress(&body), "RequestToken"))
        .await;
    let after = emulator.properties(STREAM, &identifier).await;
    assert_eq!(
        after["DeviceName"],
        json!("video/h264"),
        "case \"a move whose source the model carries\": expected the value to have moved, got \
         {after:?}"
    );
    assert!(
        after.get("MediaType").is_none(),
        "case \"a move whose source the model carries\": expected the source to have been \
         removed, got {after:?}"
    );

    // ...and a `copy` reading an absent source applies the same way: it writes the null and
    // leaves the source alone, where a move has none to leave.
    let (status, body) = emulator
        .update(
            STREAM,
            &identifier,
            &json!([{ "op": "copy", "from": "/NoSuchProperty", "path": "/MediaType" }]),
            None,
        )
        .await;
    assert_eq!(
        status, 200,
        "case \"a copy whose source the model does not carry\": expected the document to be \
         accepted, got {status} with body {body:?}"
    );
    emulator
        .terminal(&text(&progress(&body), "RequestToken"))
        .await;
    let after = emulator.properties(STREAM, &identifier).await;
    assert_eq!(
        after["MediaType"],
        Value::Null,
        "case \"a copy whose source the model does not carry\": expected the copy to leave the \
         member holding a null, got {after:?}"
    );
}
