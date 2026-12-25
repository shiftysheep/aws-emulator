// SPDX-License-Identifier: CC0-1.0

//! The model one `PatchDocument` is applied to, and the model it leaves behind.
//!
//! The rules the suites here hold the service to:
//!
//! * **a patch is applied to the model the resource type's READ handler REPORTS — the
//!   properties the resource carries, nothing materialised beside them — so an operation
//!   whose pointer that model does not carry resolves to nothing, whichever operation WRITES
//!   through that pointer**, while
//! * **`add` is the operation that puts a property there: it creates the member the model
//!   reported nothing at, and every operation naming it then resolves**, and
//! * **the model the patch leaves behind carries the properties that HAVE a value and no
//!   others — which is the model a read of the resource reports — while a property the
//!   DOCUMENT ITSELF wrote carries what that document stated, and the resource type's schema
//!   is what judges it.**
//!
//! The rows differ along the patch operation, the property named, and the resource type that
//! declares it — two types, because which properties a read reports is each type's own.
//!
//! The two operations that READ a value to write elsewhere — `move` and `copy` — are not ones
//! the first rule bears on: a `from` the model does not carry resolves to NO VALUE, so the
//! operation writes a null at its target instead of refusing the document, and the resource's
//! own validation is what judges the model that leaves — `patch_absent_source_move` holds that
//! rule.

use serde_json::{json, Value};

use super::emulator::{code, message, progress, text, Emulator, STATUS_SUCCESS};

/// A log group type, whose schema declares `RetentionInDays` and `KmsKeyId` — neither of
/// which the owning service reports for a group that has never had one.
const GROUP: &str = "AWS::Logs::LogGroup";

/// A parameter type, whose schema declares a `Tags` property the owning service reports only
/// once a parameter carries tags.
const PARAMETER: &str = "AWS::SSM::Parameter";

/// The sentence the patch reader states for a pointer that resolved to nothing, as it words
/// one: the operation in the document's own spelling, upper-cased, and the path the request
/// provided behind the pointer prefix.
fn no_such_path(operation: &str, path: &str) -> String {
    format!("[{operation} Operation] noSuchPath in source, path provided : /{path}")
}

/// Whether `model` carries a value for every property it names — which is what makes it the
/// model a read of the resource reports, rather than one carrying the absences a patch could
/// have written.
fn every_property_has_a_value(model: &Value) -> bool {
    model
        .as_object()
        .is_some_and(|properties| properties.values().all(|value| !value.is_null()))
}

/// The resource model a mutating request reports it SUBMITS, parsed back from the JSON string
/// the `ProgressEvent` carries it as.
fn submitted_model(event: &Value) -> Value {
    serde_json::from_str(&text(event, "ResourceModel")).unwrap_or(Value::Null)
}

#[tokio::test]
async fn an_operation_naming_a_property_the_model_does_not_report_resolves_to_nothing() {
    let emulator = Emulator::with_cloudwatch_logs();

    // One row per operation that WRITES through the pointer it names: the pointer is resolved
    // against the model the read reports, and that model carries no retention for a group under
    // none — so each row is refused in the reader's own terms, naming its own operation and
    // the path the request provided.
    let rows: Vec<(&str, Value, &str, &str)> = vec![
        (
            "replacing a property no read reports",
            json!([{ "op": "replace", "path": "/RetentionInDays", "value": 7 }]),
            "REPLACE",
            "/RetentionInDays",
        ),
        (
            "removing a member of the property no read reports",
            json!([{ "op": "remove", "path": "/RetentionInDays/Days" }]),
            "REMOVE",
            "/RetentionInDays/Days",
        ),
        (
            "asserting a value for it",
            json!([{ "op": "test", "path": "/RetentionInDays", "value": null }]),
            "TEST",
            "/RetentionInDays",
        ),
        (
            "setting it only after an operation that reads it",
            json!([
                { "op": "test", "path": "/RetentionInDays", "value": 7 },
                { "op": "add", "path": "/RetentionInDays", "value": 14 },
            ]),
            "TEST",
            "/RetentionInDays",
        ),
    ];

    for (index, (case, patch, operation, path)) in rows.into_iter().enumerate() {
        let group = format!("unreported-property-group-{index}");
        let identifier = emulator
            .provision(GROUP, &json!({ "LogGroupName": &group }))
            .await;
        // Nothing has set the property, so no read of the resource carries it.
        let before = emulator.properties(GROUP, &identifier).await;
        assert_eq!(
            before.get("RetentionInDays"),
            None,
            "case {case:?}: expected the property to be reported by nothing yet, got {before:?}"
        );

        let (status, body) = emulator.update(GROUP, &identifier, &patch, None).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with body {body:?}"
        );
        assert_eq!(
            code(&body),
            "ValidationException",
            "case {case:?}: expected a ValidationException, got {:?}",
            code(&body)
        );
        assert_eq!(
            message(&body),
            no_such_path(operation, path),
            "case {case:?}: unexpected wording, got {:?}",
            message(&body)
        );

        // A refused patch applied nothing, including the operations before the one refused.
        let after = emulator.properties(GROUP, &identifier).await;
        assert_eq!(
            after.get("RetentionInDays"),
            None,
            "case {case:?}: a refused patch must apply nothing, got {after:?}"
        );
        assert!(
            every_property_has_a_value(&after),
            "case {case:?}: a refused patch must leave the reported model as it was, got \
             {after:?}"
        );
    }

    // The other side of the same rule: an operation that READS a value to write elsewhere
    // resolves a pointer the model reports nothing at to NO VALUE rather than to a refusal, so
    // the document applies and what it leaves at its target is judged by the type's schema —
    // which types that property as a string.
    let identifier = emulator
        .provision(GROUP, &json!({ "LogGroupName": "unreported-property-read" }))
        .await;
    let (status, body) = emulator
        .update(
            GROUP,
            &identifier,
            &json!([{ "op": "copy", "from": "/RetentionInDays", "path": "/KmsKeyId" }]),
            None,
        )
        .await;
    assert_eq!(
        status, 400,
        "copying a property no read reports: expected HTTP 400, got {status} with body {body:?}"
    );
    assert_eq!(
        message(&body),
        "Model validation failed (#/KmsKeyId: expected type: String, found: Null)",
        "copying a property no read reports: expected the type's own model validation, got {:?}",
        message(&body)
    );

    // ...and a REMOVAL of such a property is not about the pointer resolving at all: the model
    // reports nothing there, which is the state the operation asks for, so the document applies
    // and the model is left as it was.
    let before = emulator.properties(GROUP, &identifier).await;
    let (status, body) = emulator
        .update(
            GROUP,
            &identifier,
            &json!([{ "op": "remove", "path": "/RetentionInDays" }]),
            None,
        )
        .await;
    assert_eq!(
        status, 200,
        "removing a property no read reports: expected the document to be accepted, got {status} \
         with body {body:?}"
    );
    assert_eq!(
        text(&emulator.terminal(&text(&progress(&body), "RequestToken")).await, "OperationStatus"),
        STATUS_SUCCESS,
        "removing a property no read reports: expected the document to apply"
    );
    let after = emulator.properties(GROUP, &identifier).await;
    assert_eq!(
        after, before,
        "removing a property no read reports: expected the model to be left as it was, got \
         {after:?}"
    );
}

#[tokio::test]
async fn add_is_the_operation_that_puts_an_unreported_property_in_the_model() {
    let emulator = Emulator::with_cloudwatch_logs();
    let identifier = emulator
        .provision(GROUP, &json!({ "LogGroupName": "added-property-group" }))
        .await;

    // Catalog source: the `retentionInDays` values `logs:PutRetentionPolicy` publishes, of
    // which 7, 14 and 30 are three. The first row CREATES the member the read reported
    // nothing at; every later row names a property the read now reports, so each resolves.
    for (case, patch, expected) in [
        (
            "adding the property no read reported",
            json!([{ "op": "add", "path": "/RetentionInDays", "value": 7 }]),
            Some(json!(7)),
        ),
        (
            "replacing the value it now carries",
            json!([{ "op": "replace", "path": "/RetentionInDays", "value": 14 }]),
            Some(json!(14)),
        ),
        (
            "asserting that value, then adding over it",
            json!([
                { "op": "test", "path": "/RetentionInDays", "value": 14 },
                { "op": "add", "path": "/RetentionInDays", "value": 30 },
            ]),
            Some(json!(30)),
        ),
        (
            "removing it again",
            json!([{ "op": "remove", "path": "/RetentionInDays" }]),
            None,
        ),
    ] {
        let (status, body) = emulator.update(GROUP, &identifier, &patch, None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200, got {status} with body {body:?}"
        );
        let accepted = progress(&body);
        let submitted = submitted_model(&accepted);
        assert!(
            every_property_has_a_value(&submitted),
            "case {case:?}: expected the submitted model to carry a value for every \
             property it names, got {submitted:?}"
        );
        let settled = emulator.settled(&text(&accepted, "RequestToken")).await;
        assert_eq!(
            text(&settled, "OperationStatus"),
            STATUS_SUCCESS,
            "case {case:?}: expected the update to succeed, got {settled:?}"
        );

        let after = emulator.properties(GROUP, &identifier).await;
        assert_eq!(
            after.get("RetentionInDays"),
            expected.as_ref(),
            "case {case:?}: expected RetentionInDays to be {expected:?}, got {after:?}"
        );
        assert!(
            every_property_has_a_value(&after),
            "case {case:?}: expected the reported model to carry a value for every property \
             it names, got {after:?}"
        );
    }
}

#[tokio::test]
async fn the_model_a_patch_resolves_against_is_the_declaring_types_own() {
    let emulator = Emulator::with_ssm();
    let identifier = emulator
        .provision(
            PARAMETER,
            &json!({ "Name": "/complete/model", "Type": "String", "Value": "v1" }),
        )
        .await;
    let before = emulator.properties(PARAMETER, &identifier).await;
    assert_eq!(
        before.get("Tags"),
        None,
        "a parameter carrying no tags must report no Tags, got {before:?}"
    );

    // `Tags` is declared by this type's schema and reported by no read of a parameter under
    // none, so an operation that reads that pointer resolves to nothing exactly as
    // `RetentionInDays` does for a log group...
    let (status, body) = emulator
        .update(
            PARAMETER,
            &identifier,
            &json!([{ "op": "replace", "path": "/Tags", "value": { "team": "orders" } }]),
            None,
        )
        .await;
    assert_eq!(
        status, 400,
        "replacing the tags nothing has set: expected HTTP 400, got {status} with body {body:?}"
    );
    assert_eq!(
        message(&body),
        no_such_path("REPLACE", "/Tags"),
        "unexpected wording, got {:?}",
        message(&body)
    );

    // ...and `add` is what puts it in the model.
    let settled = emulator
        .update_and_settle(
            PARAMETER,
            &identifier,
            &json!([{ "op": "add", "path": "/Tags", "value": { "team": "orders" } }]),
        )
        .await;
    assert_eq!(
        text(&settled, "OperationStatus"),
        STATUS_SUCCESS,
        "expected the patch to succeed, got {settled:?}"
    );
    let after = emulator.properties(PARAMETER, &identifier).await;
    assert_eq!(
        after.get("Tags"),
        Some(&json!({ "team": "orders" })),
        "expected the tags the patch asked for, got {after:?}"
    );
    assert!(
        every_property_has_a_value(&after),
        "expected the reported model to carry a value for every property it names, got \
         {after:?}"
    );
}

#[tokio::test]
async fn a_pointer_the_schema_declares_nothing_at_still_resolves_to_nothing() {
    let emulator = Emulator::with_cloudwatch_logs();
    let identifier = emulator
        .provision(GROUP, &json!({ "LogGroupName": "undeclared-pointer-group" }))
        .await;

    for (case, patch, operation, path) in [
        (
            "replacing a property the type does not declare",
            json!([{ "op": "replace", "path": "/NoSuchProperty", "value": 1 }]),
            "REPLACE",
            "/NoSuchProperty",
        ),
        (
            "removing a member inside one, whose containing object the model does not carry",
            json!([{ "op": "remove", "path": "/NoSuchProperty/Deeper" }]),
            "REMOVE",
            "/NoSuchProperty/Deeper",
        ),
        (
            "naming a member INSIDE a declared property that holds no value",
            json!([{ "op": "replace", "path": "/RetentionInDays/Days", "value": 1 }]),
            "REPLACE",
            "/RetentionInDays/Days",
        ),
    ] {
        let (status, body) = emulator.update(GROUP, &identifier, &patch, None).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with body {body:?}"
        );
        assert_eq!(
            message(&body),
            no_such_path(operation, path),
            "case {case:?}: unexpected wording, got {:?}",
            message(&body)
        );
        let model = emulator.properties(GROUP, &identifier).await;
        assert!(
            every_property_has_a_value(&model),
            "case {case:?}: a refused patch must leave the reported model as it was, got \
             {model:?}"
        );
    }
}
