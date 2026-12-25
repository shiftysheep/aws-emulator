// SPDX-License-Identifier: CC0-1.0

//! What this service judges about the LENGTH of a structured-data document a request carries
//! — `CreateResource`'s `DesiredState`, `ListResources`' `ResourceModel` and
//! `UpdateResource`'s `PatchDocument`.
//!
//! The rules the suites here hold the service to:
//!
//! * **the MINIMUM of the length a document member's shape declares is applied at the request
//!   boundary: a member carrying no document at all is refused in the boundary walk's own
//!   clause for that bound, before anything the request names is resolved** — for all three
//!   members, because a member carrying no document describes nothing;
//! * **the MAXIMUM is applied to a `PatchDocument` and to it alone: a patch past it is
//!   refused for that length alone, while a structured-data MODEL document (a `DesiredState`,
//!   a `ResourceModel`) is read like any other however long it is — at the declared maximum
//!   and past it — and judged only by what it DESCRIBES, so padding one with insignificant
//!   whitespace never decides the call**; and
//! * **what a document DESCRIBES is held to the length a resource model can be reported
//!   back with, because every answer about the resource carries that model.**
//!
//! The rows differ along where the insignificant whitespace sits, how far the document
//! reaches (up to the declared maximum, one character past it, several times it), and which
//! member of which operation carries it.

use serde_json::{json, Map, Value};

use super::emulator::{
    code, descriptions, message, progress, properties_of, text, Emulator, STATUS_IN_PROGRESS,
    STATUS_SUCCESS,
};

/// A log group type: one whose schema this service holds a desired state to, so a padded
/// document is read and judged rather than waved through.
const GROUP: &str = "AWS::Logs::LogGroup";

/// A table type no provider of this emulator stands behind and whose schema this service
/// holds no row for, so the model a desired state describes is exactly what it spells.
const TABLE: &str = "AWS::Timestream::Table";

/// The most characters a resource model may be REPORTED with: the maximum length the model
/// declares on the `Properties` shape, which `CreateResourceInput$DesiredState`,
/// `ListResourcesInput$ResourceModel`, `ResourceDescription$Properties` and
/// `ProgressEvent$ResourceModel` all target.
///
/// Source: `smithy_query(query="shape",shape="Properties")` — `@length(min: 1, max: 262144)`.
const DECLARED_MAXIMUM: usize = 262_144;

/// The most characters a patch document may carry, which is the one declared maximum this
/// service applies to a document on the wire.
///
/// Source: `smithy_query(query="shape",shape="PatchDocument")` —
/// `@length(min: 1, max: 262144)`.
const PATCH_DECLARED_MAXIMUM: usize = 262_144;

/// Where the insignificant whitespace that pads a document sits.
#[derive(Debug, Clone, Copy)]
enum Padding {
    /// Before the document's opening bracket.
    Leading,
    /// After the document's closing bracket.
    Trailing,
    /// Between the document's last value and the bracket that closes it.
    Inside,
}

/// `document` padded with insignificant whitespace to exactly `length` characters.
///
/// JSON admits any amount of whitespace around a document and between its tokens, so every
/// padding below leaves the SAME document: what the padding changes is only the length of the
/// member carrying it.
fn padded(document: &str, length: usize, padding: Padding) -> String {
    let filler = " ".repeat(length.saturating_sub(document.chars().count()));
    let padded = match padding {
        Padding::Leading => format!("{filler}{document}"),
        Padding::Trailing => format!("{document}{filler}"),
        Padding::Inside => {
            let (body, close) = document.split_at(document.len() - 1);
            format!("{body}{filler}{close}")
        }
    };
    assert_eq!(
        padded.chars().count(),
        length,
        "the padded document must carry exactly {length} characters"
    );
    padded
}

/// One `CreateResource` request carrying `desired_state` exactly as spelled, rather than
/// rendered from a `Value` — which is what a padded document needs.
fn create_request(type_name: &str, desired_state: &str) -> Value {
    let mut request = Map::new();
    request.insert("TypeName".to_string(), json!(type_name));
    request.insert("DesiredState".to_string(), json!(desired_state));
    Value::Object(request)
}

/// The clause the boundary walk states for a document member carrying nothing: the member's
/// path as that walk spells one, and the framework's own sentence for the minimum the model
/// declares.
fn empty_document_refusal(member: &str) -> String {
    format!(
        "1 validation error detected: Value at '{member}' failed to satisfy constraint: \
         Member must have length greater than or equal to 1"
    )
}

/// The clause that same walk states for a `PatchDocument` past the declared maximum — the
/// sibling of [`empty_document_refusal`] for the other bound of the same `@length`. The
/// member is `@sensitive`, so neither clause quotes the document back.
fn long_document_refusal(member: &str) -> String {
    format!(
        "1 validation error detected: Value at '{member}' failed to satisfy constraint: \
         Member must have length less than or equal to {PATCH_DECLARED_MAXIMUM}"
    )
}


#[tokio::test]
async fn a_desired_state_at_the_declared_length_creates_the_resource() {
    let emulator = Emulator::with_cloudwatch_logs();

    for (index, (case, length, padding)) in [
        ("at the declared maximum", DECLARED_MAXIMUM, Padding::Inside),
        (
            "at it, padded before the document",
            DECLARED_MAXIMUM,
            Padding::Leading,
        ),
        (
            "one character inside it, padded after the document",
            DECLARED_MAXIMUM - 1,
            Padding::Trailing,
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let group = format!("padded-{index}-group");
        let document = padded(
            &json!({ "LogGroupName": &group, "RetentionInDays": 7 }).to_string(),
            length,
            padding,
        );
        let (status, body) = emulator
            .cc("CreateResource", create_request(GROUP, &document))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200, got {status} with body {body:?}"
        );
        let accepted = progress(&body);
        assert_eq!(
            text(&accepted, "Operation"),
            "CREATE",
            "case {case:?}: expected a CREATE event, got {accepted:?}"
        );
        assert_eq!(
            text(&accepted, "Identifier"),
            group,
            "case {case:?}: expected the identifier the document names, got {accepted:?}"
        );

        // The create is a create: the resource reads back through `GetResource`, carrying
        // the properties the padded document described and nothing the padding added.
        let settled = emulator.settled(&text(&accepted, "RequestToken")).await;
        assert_eq!(
            text(&settled, "OperationStatus"),
            STATUS_SUCCESS,
            "case {case:?}: expected the create to succeed, got {settled:?}"
        );
        let model = emulator.properties(GROUP, &group).await;
        assert_eq!(
            model.get("LogGroupName"),
            Some(&json!(group)),
            "case {case:?}: expected the group the document named, got {model:?}"
        );
        assert_eq!(
            model.get("RetentionInDays"),
            Some(&json!(7)),
            "case {case:?}: expected the retention the document named, got {model:?}"
        );
    }
}

#[tokio::test]
async fn a_resource_model_selector_at_the_declared_length_narrows_the_listing() {
    let emulator = Emulator::with_cloudwatch_logs();
    let group = emulator
        .provision(GROUP, &json!({ "LogGroupName": "padded-selector-group" }))
        .await;
    emulator
        .provision(GROUP, &json!({ "LogGroupName": "other-selector-group" }))
        .await;

    for (case, length, padding) in [
        ("at the declared maximum", DECLARED_MAXIMUM, Padding::Inside),
        ("at it, padded before the document", DECLARED_MAXIMUM, Padding::Leading),
        (
            "one character inside it",
            DECLARED_MAXIMUM - 1,
            Padding::Trailing,
        ),
    ] {
        let selector = padded(
            &json!({ "LogGroupName": &group }).to_string(),
            length,
            padding,
        );
        let mut request = Map::new();
        request.insert("TypeName".to_string(), json!(GROUP));
        request.insert("ResourceModel".to_string(), json!(selector));
        let (status, body) = emulator.cc("ListResources", Value::Object(request)).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200, got {status} with body {body:?}"
        );
        assert_eq!(
            text(&body, "TypeName"),
            GROUP,
            "case {case:?}: expected the type listed to be echoed, got {body:?}"
        );
        let listed: Vec<String> = descriptions(&body)
            .iter()
            .map(|description| text(description, "Identifier"))
            .collect();
        assert_eq!(
            listed,
            vec![group.clone()],
            "case {case:?}: expected the selector to narrow the page to the group it \
             names, got {listed:?}"
        );
        let reported = properties_of(&descriptions(&body)[0]);
        assert_eq!(
            reported.get("LogGroupName"),
            Some(&json!(group)),
            "case {case:?}: expected the group's own model, got {reported:?}"
        );
    }
}

#[tokio::test]
async fn a_patch_document_at_the_declared_length_is_applied() {
    let emulator = Emulator::with_cloudwatch_logs();
    let group = emulator
        .provision(
            GROUP,
            &json!({ "LogGroupName": "padded-patch-group", "RetentionInDays": 1 }),
        )
        .await;

    // Catalog source: the `retentionInDays` values `logs:PutRetentionPolicy` publishes, of
    // which 3, 7 and 14 are three.
    for (case, length, padding, retention) in [
        ("at the declared maximum", DECLARED_MAXIMUM, Padding::Inside, 3),
        (
            "at it, padded before the document",
            DECLARED_MAXIMUM,
            Padding::Leading,
            7,
        ),
        (
            "one character inside it",
            DECLARED_MAXIMUM - 1,
            Padding::Trailing,
            14,
        ),
    ] {
        let document = padded(
            &json!([{ "op": "replace", "path": "/RetentionInDays", "value": retention }])
                .to_string(),
            length,
            padding,
        );
        let mut request = Map::new();
        request.insert("TypeName".to_string(), json!(GROUP));
        request.insert("Identifier".to_string(), json!(&group));
        request.insert("PatchDocument".to_string(), json!(document));
        let (status, body) = emulator.cc("UpdateResource", Value::Object(request)).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200, got {status} with body {body:?}"
        );
        let accepted = progress(&body);
        assert_eq!(
            text(&accepted, "Operation"),
            "UPDATE",
            "case {case:?}: expected an UPDATE event, got {accepted:?}"
        );
        let settled = emulator.settled(&text(&accepted, "RequestToken")).await;
        assert_eq!(
            text(&settled, "OperationStatus"),
            STATUS_SUCCESS,
            "case {case:?}: expected the update to succeed, got {settled:?}"
        );
        let model = emulator.properties(GROUP, &group).await;
        assert_eq!(
            model.get("RetentionInDays"),
            Some(&json!(retention)),
            "case {case:?}: expected the retention the patch asked for, got {model:?}"
        );
    }
}

#[tokio::test]
async fn a_document_member_carrying_nothing_is_refused_in_the_boundary_walks_own_clause() {
    let emulator = Emulator::with_cloudwatch_logs();
    let group = emulator
        .provision(GROUP, &json!({ "LogGroupName": "empty-document-group" }))
        .await;

    let mut create = Map::new();
    create.insert("TypeName".to_string(), json!(GROUP));
    create.insert("DesiredState".to_string(), json!(""));
    let mut list = Map::new();
    list.insert("TypeName".to_string(), json!(GROUP));
    list.insert("ResourceModel".to_string(), json!(""));
    let mut update = Map::new();
    update.insert("TypeName".to_string(), json!(GROUP));
    update.insert("Identifier".to_string(), json!(&group));
    update.insert("PatchDocument".to_string(), json!(""));

    for (case, operation, request, member) in [
        (
            "a desired state carrying no document",
            "CreateResource",
            Value::Object(create),
            "desiredState",
        ),
        (
            "a selector carrying no document",
            "ListResources",
            Value::Object(list),
            "resourceModel",
        ),
        (
            "a patch carrying no document",
            "UpdateResource",
            Value::Object(update),
            "patchDocument",
        ),
    ] {
        let (status, body) = emulator.cc(operation, request).await;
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
            empty_document_refusal(member),
            "case {case:?}: unexpected wording, got {:?}",
            message(&body)
        );
    }
}

/// Which member of which operation carries a row's document: the three this service reads a
/// structured-data document from. Named rather than keyed by the operation's text, so a row
/// cannot name a member the request is not built for.
#[derive(Debug, Clone, Copy)]
enum Carrier {
    /// `CreateResource$DesiredState`, which carries the resource model to create.
    DesiredState,
    /// `ListResources$ResourceModel`, which carries the model a listing is narrowed by.
    ResourceModel,
    /// `UpdateResource$PatchDocument`, which carries RFC 6902 operations.
    PatchDocument,
}

impl Carrier {
    /// The operation that takes this member.
    fn operation(self) -> &'static str {
        match self {
            Self::DesiredState => "CreateResource",
            Self::ResourceModel => "ListResources",
            Self::PatchDocument => "UpdateResource",
        }
    }

    /// A well-formed document of the kind this member takes, about the group `group` and
    /// padded to `length` characters: what the row is about is the LENGTH, so the document
    /// itself is one the call is served for at any length.
    fn document(self, group: &str, length: usize, padding: Padding) -> String {
        let well_formed = match self {
            Self::PatchDocument => {
                json!([{ "op": "add", "path": "/RetentionInDays", "value": PATCHED_RETENTION }])
                    .to_string()
            }
            Self::DesiredState | Self::ResourceModel => {
                json!({ "LogGroupName": group }).to_string()
            }
        };
        padded(&well_formed, length, padding)
    }

    /// The request carrying `document` in this member, addressed at `identifier` where the
    /// operation resolves a resource.
    fn request(self, document: &str, identifier: &str) -> Value {
        let mut request = Map::new();
        request.insert("TypeName".to_string(), json!(GROUP));
        match self {
            Self::DesiredState => {
                request.insert("DesiredState".to_string(), json!(document));
            }
            Self::ResourceModel => {
                request.insert("ResourceModel".to_string(), json!(document));
            }
            Self::PatchDocument => {
                request.insert("Identifier".to_string(), json!(identifier));
                request.insert("PatchDocument".to_string(), json!(document));
            }
        }
        Value::Object(request)
    }
}

/// The retention a row's patch document asks for.
///
/// Catalog source: the `retentionInDays` values `logs:PutRetentionPolicy` publishes, of which
/// 7 is one.
const PATCHED_RETENTION: i64 = 7;

#[tokio::test]
async fn a_model_document_past_the_declared_length_is_read_and_judged_by_what_it_describes() {
    let emulator = Emulator::with_cloudwatch_logs();

    // The rows differ in how far past the maximum the document reaches, where the padding
    // that takes it there sits, and which structured-data MODEL member of which operation
    // carries it: the size of such a document decides no call, so each one is served for what
    // it DESCRIBES.
    let rows = [
        (
            "a desired state one character past the maximum",
            Carrier::DesiredState,
            DECLARED_MAXIMUM + 1,
            Padding::Trailing,
        ),
        (
            "a desired state far past it",
            Carrier::DesiredState,
            DECLARED_MAXIMUM * 2,
            Padding::Leading,
        ),
        (
            "a selector one character past the maximum",
            Carrier::ResourceModel,
            DECLARED_MAXIMUM + 1,
            Padding::Leading,
        ),
        (
            "a selector far past it",
            Carrier::ResourceModel,
            DECLARED_MAXIMUM * 2,
            Padding::Inside,
        ),
    ];

    for (index, (case, carrier, length, padding)) in rows.into_iter().enumerate() {
        let group = format!("past-the-maximum-{index}-group");
        // Every row but the create's is about a resource the request names, so that resource
        // is provisioned first — from a document of its own, nothing this row is about.
        if !matches!(carrier, Carrier::DesiredState) {
            emulator
                .provision(GROUP, &json!({ "LogGroupName": &group }))
                .await;
        }

        let document = carrier.document(&group, length, padding);
        let (status, body) = emulator
            .cc(carrier.operation(), carrier.request(&document, &group))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200, got {status} with body {body:?}"
        );

        match carrier {
            // The create is a create: the group the padded document names is provisioned and
            // reads back through `GetResource`.
            Carrier::DesiredState => {
                let accepted = progress(&body);
                assert_eq!(
                    text(&accepted, "Operation"),
                    "CREATE",
                    "case {case:?}: expected a CREATE event, got {accepted:?}"
                );
                assert_eq!(
                    text(&accepted, "OperationStatus"),
                    STATUS_IN_PROGRESS,
                    "case {case:?}: expected the create to be accepted in progress, got \
                     {accepted:?}"
                );
                assert_eq!(
                    text(&accepted, "Identifier"),
                    group,
                    "case {case:?}: expected the identifier the document names, got {accepted:?}"
                );
                let settled = emulator.settled(&text(&accepted, "RequestToken")).await;
                assert_eq!(
                    text(&settled, "OperationStatus"),
                    STATUS_SUCCESS,
                    "case {case:?}: expected the create to succeed, got {settled:?}"
                );
                let model = emulator.properties(GROUP, &group).await;
                assert_eq!(
                    model.get("LogGroupName"),
                    Some(&json!(group)),
                    "case {case:?}: expected the group the document named, got {model:?}"
                );
            }
            // The selector is a selector: the page carries the group it names and no other.
            Carrier::ResourceModel => {
                assert_eq!(
                    text(&body, "TypeName"),
                    GROUP,
                    "case {case:?}: expected the type listed to be echoed, got {body:?}"
                );
                let listed: Vec<String> = descriptions(&body)
                    .iter()
                    .map(|description| text(description, "Identifier"))
                    .collect();
                assert_eq!(
                    listed,
                    vec![group.clone()],
                    "case {case:?}: expected the selector to narrow the page to the group it \
                     names, got {listed:?}"
                );
            }
            // The patch is not read here: its own shape's maximum IS applied at the door, so
            // no row of this suite carries one.
            Carrier::PatchDocument => unreachable!("case {case:?}: no row carries a patch"),
        }
    }
}

#[tokio::test]
async fn a_patch_document_past_the_declared_length_is_refused_in_the_boundary_walks_own_clause() {
    let emulator = Emulator::with_cloudwatch_logs();
    let group = emulator
        .provision(GROUP, &json!({ "LogGroupName": "over-length-patch-group" }))
        .await;

    // The rows differ in how far past the maximum the patch reaches and where the padding
    // that takes it there sits: the refusal is the declared length's, not one request's.
    for (case, length, padding) in [
        (
            "a patch one character past the maximum",
            PATCH_DECLARED_MAXIMUM + 1,
            Padding::Trailing,
        ),
        (
            "a patch far past it",
            PATCH_DECLARED_MAXIMUM * 2,
            Padding::Inside,
        ),
        (
            "a patch past it, padded before the document",
            PATCH_DECLARED_MAXIMUM + 2,
            Padding::Leading,
        ),
    ] {
        let carrier = Carrier::PatchDocument;
        let document = carrier.document(&group, length, padding);
        let (status, body) = emulator
            .cc(carrier.operation(), carrier.request(&document, &group))
            .await;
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
            long_document_refusal("patchDocument"),
            "case {case:?}: unexpected wording, got {:?}",
            message(&body)
        );
    }

    // Nothing the refused patches described was applied: the group still carries no retention.
    let model = emulator.properties(GROUP, &group).await;
    assert_eq!(
        model.get("RetentionInDays"),
        None,
        "a refused patch must apply nothing, got {model:?}"
    );
}

#[tokio::test]
async fn a_document_describing_an_unreportable_model_is_refused() {
    let emulator = Emulator::new();

    // A desired state well inside the declared length creates the resource...
    let comment = "c".repeat(DECLARED_MAXIMUM / 2);
    let name = "unreportable-table";
    let identifier = emulator
        .provision(
            TABLE,
            &json!({ "TableName": name, "Comment": &comment }),
        )
        .await;

    // ...and a patch stays inside the length its own shape declares while describing a model
    // that could not be reported back: `copy` duplicates a whole subtree, so a document of a
    // few bytes doubles the model it is applied to.
    let (status, body) = emulator
        .update(
            TABLE,
            &identifier,
            &json!([{ "op": "copy", "from": "/Comment", "path": "/Schema" }]),
            None,
        )
        .await;
    assert_eq!(
        status, 400,
        "a patch describing an unreportable model: expected HTTP 400, got {status} with body \
         {body:?}"
    );
    assert_eq!(
        code(&body),
        "InvalidRequestException",
        "expected an InvalidRequestException, got {:?}",
        code(&body)
    );
    assert_eq!(
        message(&body),
        format!(
            "Invalid request provided: the patch document would leave a resource model longer \
             than {DECLARED_MAXIMUM} characters"
        ),
        "unexpected wording, got {:?}",
        message(&body)
    );

    // The refused patch applied nothing.
    let model = emulator.properties(TABLE, &identifier).await;
    assert_eq!(
        model.get("Schema"),
        None,
        "a refused patch must apply nothing, got a model carrying {:?}",
        model.get("Schema")
    );

    // A desired state is held to the same bound, and to that bound alone: what is measured is
    // the MODEL it describes, not the document carrying it, so one describing a model past
    // the reportable length is refused however the document itself is sized.
    let (status, body) = emulator
        .create(
            TABLE,
            &json!({
                "TableName": "unreportable-created-table",
                "Comment": "c".repeat(DECLARED_MAXIMUM),
            }),
            None,
        )
        .await;
    assert_eq!(
        status, 400,
        "a desired state describing an unreportable model: expected HTTP 400, got {status} \
         with body {body:?}"
    );
    assert_eq!(
        code(&body),
        "InvalidRequestException",
        "expected an InvalidRequestException, got {:?}",
        code(&body)
    );
    assert_eq!(
        message(&body),
        format!(
            "Invalid request provided: DesiredState describes a resource model longer than \
             {DECLARED_MAXIMUM} characters"
        ),
        "unexpected wording, got {:?}",
        message(&body)
    );

    // ...and nothing it described was written.
    let (status, body) = emulator.get(TABLE, "unreportable-created-table").await;
    assert_eq!(
        status, 400,
        "a refused create must leave no resource behind, got {status} with body {body:?}"
    );
}
