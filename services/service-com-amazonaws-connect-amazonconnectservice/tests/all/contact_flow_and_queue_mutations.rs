// SPDX-License-Identifier: CC0-1.0

//! The WRITE half of Amazon Connect's flow and queue lifecycles — the mutations that edit a
//! stored flow or queue, and the deletion that removes one — driven over HTTP through the
//! same `MultiServiceRouter` the emulator serves with.
//!
//! RULE under test: a Connect mutation that answers 200 has COMMITTED its change to the
//! stored resource, so the resource's own reader reports the new values and never the ones
//! it was created with; and a delete that answers 200 has removed the resource, so a later
//! read of it is the plane's modelled `ResourceNotFoundException` (404). Beside it, the two
//! projections a flow and a queue read report: `ContactFlow$IsDefault`, which follows from
//! whether the flow is one the service provisions, and the `Tags` member, which a flow and a
//! queue read report as a present map — empty when the resource carries none.
//!
//! Every suite asserts the rule over a TABLE of inputs rather than over the one recorded
//! call: which members a request carries, the sizes and forms of the values, the label form
//! the flow is addressed by, and the order the mutations are applied in.

use serde_json::{json, Value};

use super::harness::{connect_managed, label, sha256_hex, Answer, Connect, ABSENT_ID, FLOW_CONTENT};

/// The sentence the flow plane states for a `ContactFlowId` the instance does not hold,
/// written out here rather than read off the implementation so the suite pins the text.
fn flow_not_found(contact_flow_id: &str) -> String {
    format!("Cannot find flow with id: {contact_flow_id}")
}

/// The `Message` member of an answered error — the member name the model gives it.
fn message_of(body: &Value) -> String {
    body["Message"].as_str().unwrap_or_default().to_string()
}

impl Connect {
    /// `CreateContactFlow`: `PUT /contact-flows/{InstanceId}`.
    async fn create_flow(&self, instance_id: &str, body: Value) -> Answer {
        self.send_answer("PUT", &format!("/contact-flows/{instance_id}"), Some(body))
            .await
    }

    /// `CreateContactFlow`, asserting success and handing back the minted flow id.
    async fn created_flow_id(&self, case: &str, instance_id: &str, body: Value) -> String {
        let created = self.create_flow(instance_id, body).await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: CreateContactFlow got {} {}",
            created.status, created.body
        );
        created.body["ContactFlowId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: no ContactFlowId in {}", created.body))
            .to_string()
    }

    /// `DescribeContactFlow`: `GET /contact-flows/{InstanceId}/{ContactFlowId}`. The label
    /// travels as ONE path segment, so an ARN form has its `:` and `/` percent-encoded the
    /// way a client addressing that route has to send them.
    async fn describe_flow(&self, instance_id: &str, flow_label: &str) -> Answer {
        self.send_answer(
            "GET",
            &format!("/contact-flows/{instance_id}/{}", label(flow_label)),
            None,
        )
        .await
    }

    /// The stored flow a read reports, asserting the read was served.
    async fn stored_flow(&self, case: &str, instance_id: &str, flow_label: &str) -> Value {
        let read = self.describe_flow(instance_id, flow_label).await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: DescribeContactFlow {flow_label} got {} {}",
            read.status, read.body
        );
        read.body["ContactFlow"].clone()
    }

    /// `UpdateContactFlowName`: `POST /contact-flows/{InstanceId}/{ContactFlowId}/name`.
    async fn update_flow_name(&self, instance_id: &str, flow_label: &str, body: Value) -> Answer {
        self.send_answer(
            "POST",
            &format!("/contact-flows/{instance_id}/{}/name", label(flow_label)),
            Some(body),
        )
        .await
    }

    /// `UpdateContactFlowMetadata`:
    /// `POST /contact-flows/{InstanceId}/{ContactFlowId}/metadata`.
    async fn update_flow_metadata(
        &self,
        instance_id: &str,
        flow_label: &str,
        body: Value,
    ) -> Answer {
        self.send_answer(
            "POST",
            &format!("/contact-flows/{instance_id}/{}/metadata", label(flow_label)),
            Some(body),
        )
        .await
    }

    /// `UpdateContactFlowContent`: `POST /contact-flows/{InstanceId}/{ContactFlowId}/content`.
    async fn update_flow_content(
        &self,
        instance_id: &str,
        flow_label: &str,
        content: &str,
    ) -> Answer {
        self.send_answer(
            "POST",
            &format!("/contact-flows/{instance_id}/{}/content", label(flow_label)),
            Some(json!({ "Content": content })),
        )
        .await
    }

    /// `DeleteContactFlow`: `DELETE /contact-flows/{InstanceId}/{ContactFlowId}`.
    async fn delete_flow(&self, instance_id: &str, flow_label: &str) -> Answer {
        self.send_answer(
            "DELETE",
            &format!("/contact-flows/{instance_id}/{}", label(flow_label)),
            None,
        )
        .await
    }

    /// `CreateQueue`, asserting success and handing back the minted queue id.
    async fn created_queue_id(&self, case: &str, instance_id: &str, body: Value) -> String {
        let created = self
            .send_answer("PUT", &format!("/queues/{instance_id}"), Some(body))
            .await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: CreateQueue got {} {}",
            created.status, created.body
        );
        created.body["QueueId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: no QueueId in {}", created.body))
            .to_string()
    }

    /// The stored queue a read reports, asserting the read was served.
    async fn stored_queue(&self, case: &str, instance_id: &str, queue_id: &str) -> Value {
        let read = self
            .send_answer("GET", &format!("/queues/{instance_id}/{queue_id}"), None)
            .await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: DescribeQueue got {} {}",
            read.status, read.body
        );
        read.body["Queue"].clone()
    }

    /// `UpdateQueueHoursOfOperation`:
    /// `POST /queues/{InstanceId}/{QueueId}/hours-of-operation`.
    async fn update_queue_hours(
        &self,
        instance_id: &str,
        queue_id: &str,
        hours_of_operation_id: &str,
    ) -> Answer {
        self.send_answer(
            "POST",
            &format!("/queues/{instance_id}/{queue_id}/hours-of-operation"),
            Some(json!({ "HoursOfOperationId": hours_of_operation_id })),
        )
        .await
    }

    /// `UpdateQueueMaxContacts`: `POST /queues/{InstanceId}/{QueueId}/max-contacts`.
    async fn update_queue_max_contacts(
        &self,
        instance_id: &str,
        queue_id: &str,
        body: Value,
    ) -> Answer {
        self.send_answer(
            "POST",
            &format!("/queues/{instance_id}/{queue_id}/max-contacts"),
            Some(body),
        )
        .await
    }

    /// `CreateHoursOfOperation`, asserting success and handing back the minted id — the
    /// resource a queue's `HoursOfOperationId` names.
    async fn created_hours_id(&self, case: &str, instance_id: &str, name: &str) -> String {
        let created = self
            .send_answer(
                "PUT",
                &format!("/hours-of-operations/{instance_id}"),
                Some(json!({
                    "Name": name,
                    "TimeZone": "UTC",
                    "Config": [{
                        "Day": "MONDAY",
                        "StartTime": { "Hours": 9, "Minutes": 0 },
                        "EndTime": { "Hours": 17, "Minutes": 30 },
                    }],
                })),
            )
            .await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: CreateHoursOfOperation got {} {}",
            created.status, created.body
        );
        created.body["HoursOfOperationId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: no HoursOfOperationId in {}", created.body))
            .to_string()
    }
}

/// How a write addresses the flow it edits: the case, and the label built from the flow's id
/// and its instance's ARN. `DescribeContactFlow` documents three forms for a `ContactFlowId`
/// label — the flow id, the flow's ARN, and either with the `:$SAVED` qualifier — and every
/// operation of the flow plane reads the label the same way, so a suite walks the forms rather
/// than one of them.
type LabelForm = (&'static str, fn(&str, &str) -> String);

/// The documented label forms, as [`LabelForm`] rows.
fn label_forms() -> Vec<LabelForm> {
    vec![
        ("the flow id", |id, _| id.to_string()),
        ("the flow ARN", |id, instance_arn| {
            format!("{instance_arn}/contact-flow/{id}")
        }),
        ("the flow id with the $SAVED qualifier", |id, _| {
            format!("{id}:$SAVED")
        }),
        (
            "the flow ARN with the $SAVED qualifier",
            |id, instance_arn| format!("{instance_arn}/contact-flow/{id}:$SAVED"),
        ),
    ]
}

/// A `CreateContactFlow` body of the minimal valid form.
fn flow_named(name: &str) -> Value {
    json!({ "Name": name, "Type": "CONTACT_FLOW", "Content": FLOW_CONTENT })
}

/// One row of the rename table: the case, the `Name` the request carries (if any), the
/// `Description` it carries (if any), and the name and description the flow should then
/// report.
struct RenameRow {
    case: &'static str,
    name: Option<String>,
    description: Option<String>,
    want_name: String,
    want_description: Value,
}

/// RULE: a flow-metadata mutation COMMITS the metadata it carries — the `Name` and the
/// `Description` every later `DescribeContactFlow` reports are the ones the call carried, and
/// a member the request omits leaves the stored one alone. Both operations that change a
/// flow's metadata apply it: `UpdateContactFlowName` and `UpdateContactFlowMetadata`.
///
/// The rows span what the request can carry (both members, each alone, neither), the sizes
/// and character classes a `ContactFlowName` can take (the modelled 1-character lower bound,
/// a long name, a name with spaces), and a description that is replaced over one that was
/// never set — each driven through BOTH operations, so neither reads the rule off the other.
#[tokio::test]
async fn a_renamed_flow_reports_the_name_and_description_the_rename_carried() {
    let connect = Connect::new();

    let long_name = "n".repeat(256);
    let rows: Vec<RenameRow> = vec![
        RenameRow {
            case: "both members",
            name: Some("renamed".to_string()),
            description: Some("renamed flow that ends the contact".to_string()),
            want_name: "renamed".to_string(),
            want_description: json!("renamed flow that ends the contact"),
        },
        RenameRow {
            case: "the name alone, the created description kept",
            name: Some("name-only".to_string()),
            description: None,
            want_name: "name-only".to_string(),
            want_description: json!("flow that ends the contact"),
        },
        RenameRow {
            case: "the description alone, the created name kept",
            name: None,
            description: Some("described, not renamed".to_string()),
            want_name: String::new(),
            want_description: json!("described, not renamed"),
        },
        RenameRow {
            case: "neither member: the request changes nothing",
            name: None,
            description: None,
            want_name: String::new(),
            want_description: json!("flow that ends the contact"),
        },
        RenameRow {
            case: "the ContactFlowName lower bound, one character",
            name: Some("f".to_string()),
            description: Some(String::new()),
            want_name: "f".to_string(),
            want_description: json!(""),
        },
        RenameRow {
            case: "a long name",
            name: Some(long_name.clone()),
            description: Some("a long name".to_string()),
            want_name: long_name.clone(),
            want_description: json!("a long name"),
        },
        RenameRow {
            case: "a name with spaces and punctuation",
            name: Some("renamed: first contact (v2)".to_string()),
            description: None,
            want_name: "renamed: first contact (v2)".to_string(),
            want_description: json!("flow that ends the contact"),
        },
    ];

    for (index, row) in rows.into_iter().enumerate() {
        for operation in ["UpdateContactFlowName", "UpdateContactFlowMetadata"] {
            // Each operation runs the row in an instance of its own, so the two passes
            // cannot collide on the names the row names — a flow name is unique within its
            // instance, and the row's names are the point of the row. The alias is short
            // because `InstanceAlias` is bounded at 45 characters.
            let member = if operation.ends_with("Name") {
                "name"
            } else {
                "metadata"
            };
            let (instance_id, _) = connect
                .create_instance(connect_managed(&format!("renames-{index}-{member}")))
                .await;
            let case = format!("{operation}: {}", row.case);
            // Every row starts from its own flow, created under a name unique to the row,
            // with the same create-time description — so what a read reports after the write
            // cannot be the create-time value by accident. A row that names no `Name` keeps
            // that created name, which is what it then expects.
            let created_name = format!("created-{case}");
            let mut body = flow_named(&created_name);
            body["Description"] = json!("flow that ends the contact");
            let flow_id = connect.created_flow_id(&case, &instance_id, body).await;

            let mut request = json!({});
            if let Some(name) = &row.name {
                request["Name"] = json!(name);
            }
            if let Some(description) = &row.description {
                request["Description"] = json!(description);
            }
            let written = if operation == "UpdateContactFlowName" {
                connect
                    .update_flow_name(&instance_id, &flow_id, request.clone())
                    .await
            } else {
                connect
                    .update_flow_metadata(&instance_id, &flow_id, request.clone())
                    .await
            };
            assert_eq!(
                written.status, 200,
                "case {case:?}: {request} got {} {}",
                written.status, written.body
            );

            let want_name = if row.want_name.is_empty() {
                created_name.clone()
            } else {
                row.want_name.clone()
            };
            let flow = connect.stored_flow(&case, &instance_id, &flow_id).await;
            assert_eq!(
                flow["Name"],
                json!(want_name),
                "case {case:?}: expected Name {want_name:?}, got {}",
                flow["Name"]
            );
            assert_eq!(
                flow["Description"], row.want_description,
                "case {case:?}: expected Description {}, got {}",
                row.want_description, flow["Description"]
            );
            // The write touches the metadata and nothing else: the content, and so the
            // checksum, are still the ones the create stored, and the flow is still ACTIVE.
            assert_eq!(
                flow["Content"],
                json!(FLOW_CONTENT),
                "case {case:?}: the write must leave the content alone, got {}",
                flow["Content"]
            );
            assert_eq!(
                flow["FlowContentSha256"],
                json!(sha256_hex(FLOW_CONTENT)),
                "case {case:?}: the write must leave the checksum alone, got {}",
                flow["FlowContentSha256"]
            );
            assert_eq!(
                flow["State"],
                json!("ACTIVE"),
                "case {case:?}: a write that names no ContactFlowState leaves the state \
                 alone, got {}",
                flow["State"]
            );
        }
    }
}

/// RULE: `UpdateContactFlowMetadata` carries ONE member more than `UpdateContactFlowName` —
/// the flow's `ContactFlowState` — and commits it the same way: the state every later
/// `DescribeContactFlow` reports is the one the call carried, and a call that names none
/// leaves the stored state alone.
///
/// The rows walk both `ContactFlowState` members the model declares in both directions, plus
/// a call that names the state alone, one that names all three members and one that names no
/// state at all.
#[tokio::test]
async fn a_flows_state_is_the_one_the_metadata_write_committed() {
    let connect = Connect::new();
    let (instance_id, _) = connect.create_instance(connect_managed("states")).await;

    for (case, request, want_state) in [
        (
            "the state alone, ARCHIVED",
            json!({ "ContactFlowState": "ARCHIVED" }),
            "ARCHIVED",
        ),
        (
            "the state alone, back to ACTIVE",
            json!({ "ContactFlowState": "ACTIVE" }),
            "ACTIVE",
        ),
        (
            "all three members",
            json!({
                "Name": "archived and renamed",
                "Description": "retired",
                "ContactFlowState": "ARCHIVED",
            }),
            "ARCHIVED",
        ),
        (
            "no state at all: the stored state is kept",
            json!({ "Description": "still active" }),
            "ACTIVE",
        ),
    ] {
        let flow_id = connect
            .created_flow_id(case, &instance_id, flow_named(&format!("state-{case}")))
            .await;
        // A row that walks BACK to ACTIVE has to start from a flow that is ARCHIVED.
        if want_state == "ACTIVE" && case.contains("back to") {
            let archived = connect
                .update_flow_metadata(
                    &instance_id,
                    &flow_id,
                    json!({ "ContactFlowState": "ARCHIVED" }),
                )
                .await;
            assert_eq!(
                archived.status, 200,
                "case {case:?}: the setup write got {} {}",
                archived.status, archived.body
            );
        }

        let written = connect
            .update_flow_metadata(&instance_id, &flow_id, request.clone())
            .await;
        assert_eq!(
            written.status, 200,
            "case {case:?}: UpdateContactFlowMetadata {request} got {} {}",
            written.status, written.body
        );
        let flow = connect.stored_flow(case, &instance_id, &flow_id).await;
        assert_eq!(
            flow["State"],
            json!(want_state),
            "case {case:?}: expected State {want_state:?}, got {}",
            flow["State"]
        );
        // An archived flow is still the stored flow: its content and status are untouched.
        assert_eq!(
            flow["Content"],
            json!(FLOW_CONTENT),
            "case {case:?}: the metadata write must leave the content alone, got {}",
            flow["Content"]
        );
        assert_eq!(
            flow["Status"],
            json!("PUBLISHED"),
            "case {case:?}: the metadata write must leave the status alone, got {}",
            flow["Status"]
        );
    }
}

/// RULE: a flow `Name` another flow of the same instance already holds is refused with
/// `DuplicateResourceException` (409) carrying `A flow with the name <Name> already exists`,
/// and the refused write commits nothing — while a write that names the flow's OWN current
/// name is not a duplicate. Every operation that names a flow applies it: the create and both
/// metadata mutations.
#[tokio::test]
async fn a_flow_name_another_flow_holds_is_a_duplicate_on_every_write() {
    let connect = Connect::new();
    let (instance_id, _) = connect.create_instance(connect_managed("duplicates")).await;

    let taken = connect
        .created_flow_id("the flow holding the name", &instance_id, flow_named("taken"))
        .await;
    let other = connect
        .created_flow_id("the flow being renamed", &instance_id, flow_named("other"))
        .await;

    for operation in ["UpdateContactFlowName", "UpdateContactFlowMetadata"] {
        // What the flow being renamed holds BEFORE the refused write, so the check that the
        // refusal changed nothing compares against the stored flow rather than a literal.
        let before = connect.stored_flow(operation, &instance_id, &other).await;
        let request = json!({ "Name": "taken", "Description": "should not land" });
        let refused = if operation == "UpdateContactFlowName" {
            connect
                .update_flow_name(&instance_id, &other, request.clone())
                .await
        } else {
            connect
                .update_flow_metadata(&instance_id, &other, request.clone())
                .await
        };
        assert_eq!(
            (refused.status, refused.error_code.as_str()),
            (409, "DuplicateResourceException"),
            "case {operation:?}: expected HTTP 409 DuplicateResourceException, got {} {:?} {}",
            refused.status,
            refused.error_code,
            refused.body
        );
        assert_eq!(
            message_of(&refused.body),
            "A flow with the name taken already exists",
            "case {operation:?}: expected the duplicate sentence, got {}",
            refused.body
        );

        // The refusal wrote nothing: the flow keeps the name and description it already
        // held, and the flow that holds the name is untouched.
        let flow = connect.stored_flow(operation, &instance_id, &other).await;
        assert_eq!(
            (flow["Name"].clone(), flow["Description"].clone()),
            (before["Name"].clone(), before["Description"].clone()),
            "case {operation:?}: the refused write must change nothing, got {flow}"
        );
        let holder = connect.stored_flow(operation, &instance_id, &taken).await;
        assert_eq!(
            holder["Name"],
            json!("taken"),
            "case {operation:?}: the flow holding the name is untouched, got {holder}"
        );

        // A write that names the flow's OWN current name is not a duplicate.
        let request = json!({ "Name": "other", "Description": format!("renamed by {operation}") });
        let accepted = if operation == "UpdateContactFlowName" {
            connect
                .update_flow_name(&instance_id, &other, request.clone())
                .await
        } else {
            connect
                .update_flow_metadata(&instance_id, &other, request.clone())
                .await
        };
        assert_eq!(
            accepted.status, 200,
            "case {operation:?}: a flow's own name is not a duplicate, got {} {}",
            accepted.status, accepted.body
        );
        let flow = connect.stored_flow(operation, &instance_id, &other).await;
        assert_eq!(
            flow["Description"],
            json!(format!("renamed by {operation}")),
            "case {operation:?}: the accepted write landed, got {flow}"
        );
    }

    // A create under a name the instance holds is the same refusal.
    let refused = connect.create_flow(&instance_id, flow_named("taken")).await;
    assert_eq!(
        (refused.status, refused.error_code.as_str()),
        (409, "DuplicateResourceException"),
        "CreateContactFlow: expected HTTP 409 DuplicateResourceException, got {} {:?} {}",
        refused.status,
        refused.error_code,
        refused.body
    );
    assert_eq!(
        message_of(&refused.body),
        "A flow with the name taken already exists",
        "CreateContactFlow: expected the duplicate sentence, got {}",
        refused.body
    );
}

/// RULE: `UpdateContactFlowContent` COMMITS the content it carries, and
/// `ContactFlow$FlowContentSha256` is the checksum of the content that is STORED — so after
/// an update a read reports the new document and the digest of that new document.
///
/// The rows span contents of different shapes and sizes (an empty object, the single-action
/// flow, a two-action flow, a deeply nested one and a large one), and each row updates a
/// flow that already holds a different content, so a read cannot pass by reporting the
/// create-time one.
#[tokio::test]
async fn an_updated_flow_reports_the_new_content_and_its_checksum() {
    let connect = Connect::new();
    let (instance_id, _) = connect.create_instance(connect_managed("contents")).await;

    let two_actions = json!({
        "Version": "2019-10-30",
        "StartAction": "a1",
        "Actions": [
            { "Identifier": "a1", "Type": "MessageParticipant", "Transitions": { "NextAction": "a2" } },
            { "Identifier": "a2", "Type": "DisconnectParticipant", "Parameters": {} },
        ],
    })
    .to_string();
    let big = json!({
        "Version": "2019-10-30",
        "StartAction": "a0",
        "Actions": (0..64)
            .map(|index| json!({ "Identifier": format!("a{index}"), "Type": "MessageParticipant" }))
            .collect::<Vec<Value>>(),
    })
    .to_string();

    let contents: Vec<(&str, String)> = vec![
        (
            "a one-action flow, the smallest document there is",
            json!({
                "Version": "2019-10-30",
                "StartAction": "only",
                "Actions": [{ "Identifier": "only", "Type": "DisconnectParticipant" }],
            })
            .to_string(),
        ),
        (
            "the two-action flow the update publishes",
            two_actions.clone(),
        ),
        (
            "a flow whose actions carry nested parameters",
            json!({
                "Version": "2019-10-30",
                "StartAction": "ask",
                "Actions": [{
                    "Identifier": "ask",
                    "Type": "GetParticipantInput",
                    "Parameters": { "Text": "hello", "StoreInput": { "Keys": [1, 2, 3] } },
                }],
                "Metadata": { "entryPointPosition": { "x": 20, "y": 20 } },
            })
            .to_string(),
        ),
        ("a large flow object", big),
        (
            "the same content the flow already holds",
            FLOW_CONTENT.to_string(),
        ),
    ];

    for (case, content) in contents {
        let flow_id = connect
            .created_flow_id(case, &instance_id, flow_named(&format!("flow-{case}")))
            .await;

        let updated = connect
            .update_flow_content(&instance_id, &flow_id, &content)
            .await;
        assert_eq!(
            updated.status, 200,
            "case {case:?}: UpdateContactFlowContent got {} {}",
            updated.status, updated.body
        );

        let flow = connect.stored_flow(case, &instance_id, &flow_id).await;
        assert_eq!(
            flow["Content"],
            json!(content),
            "case {case:?}: expected the stored content to be the one the update carried, \
             got {}",
            flow["Content"]
        );
        assert_eq!(
            flow["FlowContentSha256"],
            json!(sha256_hex(&content)),
            "case {case:?}: FlowContentSha256 must be the SHA-256 of the STORED content, got {}",
            flow["FlowContentSha256"]
        );
    }

    // A content that is not a flow document is refused on a PUBLISHED flow, and the
    // refusal commits nothing: the flow still holds the content the last accepted write
    // stored. The rows span the ways a content can fail to be one — not JSON, JSON that is
    // not an object, and an object that is not a flow document (a missing member of the
    // language, an `Actions` that is not a list, an empty one, an action missing its own
    // members, and a `StartAction` naming no action of the document).
    let published = connect
        .created_flow_id("validation", &instance_id, flow_named("validated"))
        .await;
    let accepted = connect
        .update_flow_content(&instance_id, &published, &two_actions)
        .await;
    assert_eq!(
        accepted.status, 200,
        "the accepted write must succeed, got {} {}",
        accepted.status, accepted.body
    );
    let refusals: Vec<String> = vec![
        "not JSON at all".to_string(),
        "[]".to_string(),
        "\"flow\"".to_string(),
        "42".to_string(),
        "{\"Version\":".to_string(),
        "{}".to_string(),
        json!({ "Version": "2019-10-30" }).to_string(),
        json!({ "Version": "2019-10-30", "StartAction": "a1" }).to_string(),
        json!({ "Version": "2019-10-30", "StartAction": "a1", "Actions": {} }).to_string(),
        json!({ "Version": "2019-10-30", "StartAction": "a1", "Actions": [] }).to_string(),
        json!({
            "Version": "2019-10-30",
            "StartAction": "a1",
            "Actions": [{ "Identifier": "a1" }],
        })
        .to_string(),
        json!({
            "Version": "2019-10-30",
            "StartAction": "nowhere",
            "Actions": [{ "Identifier": "a1", "Type": "DisconnectParticipant" }],
        })
        .to_string(),
    ];
    for case in &refusals {
        let refused = connect
            .update_flow_content(&instance_id, &published, case)
            .await;
        assert_eq!(
            refused.status, 400,
            "case {case:?}: a published flow's new content is validated, got {} {}",
            refused.status, refused.body
        );
        assert_eq!(
            refused.error_code, "InvalidContactFlowException",
            "case {case:?}: expected InvalidContactFlowException, got {:?} {}",
            refused.error_code, refused.body
        );
        assert!(
            refused.body["problems"]
                .as_array()
                .is_some_and(|problems| problems.iter().all(|problem| problem["message"]
                    .as_str()
                    .is_some_and(|message| !message.is_empty()))),
            "case {case:?}: every problem must carry a message, got {}",
            refused.body
        );
        let flow = connect.stored_flow(case, &instance_id, &published).await;
        assert_eq!(
            flow["Content"],
            json!(two_actions),
            "case {case:?}: the refused update must leave the stored content alone, got {}",
            flow["Content"]
        );
    }
}

/// RULE: the mutations COMPOSE — a flow that has been renamed and has had its content
/// replaced reports all of those values at once, whatever order the writes were applied in,
/// and whichever documented label form addressed them (the flow id, its ARN, and either with
/// the `:$SAVED` qualifier).
#[tokio::test]
async fn successive_mutations_all_land_on_the_same_stored_flow() {
    let connect = Connect::new();
    let (instance_id, instance_arn) = connect.create_instance(connect_managed("compose")).await;

    let new_content = json!({
        "Version": "2019-10-30",
        "StartAction": "m1",
        "Actions": [{ "Identifier": "m1", "Type": "MessageParticipant" }],
    })
    .to_string();

    // (case, whether the rename runs before the content update, how the writes address the
    // flow — a function of the flow's id and its instance's ARN)
    for (form, label_of) in label_forms() {
        for rename_first in [true, false] {
            let case = format!("{form}, rename first: {rename_first}");
            let mut body = flow_named(&format!("first draft-{case}"));
            body["Description"] = json!("first draft");
            let flow_id = connect.created_flow_id(&case, &instance_id, body).await;
            let label = label_of(&flow_id, &instance_arn);

            let (first, second) = if rename_first {
                let first = connect
                    .update_flow_name(
                        &instance_id,
                        &label,
                        json!({
                            "Name": format!("renamed-{case}"),
                            "Description": "renamed for review",
                        }),
                    )
                    .await;
                let second = connect
                    .update_flow_content(&instance_id, &label, &new_content)
                    .await;
                (first, second)
            } else {
                let first = connect
                    .update_flow_content(&instance_id, &label, &new_content)
                    .await;
                let second = connect
                    .update_flow_name(
                        &instance_id,
                        &label,
                        json!({
                            "Name": format!("renamed-{case}"),
                            "Description": "renamed for review",
                        }),
                    )
                    .await;
                (first, second)
            };
            for (which, answer) in [("the first write", first), ("the second write", second)] {
                assert_eq!(
                    answer.status, 200,
                    "case {case:?}: {which} got {} {}",
                    answer.status, answer.body
                );
            }

            // Read back through the label the writes addressed: a `$SAVED`-qualified write
            // edits the flow's saved content, so the read that reports it is the one the same
            // qualifier addresses. The flow's metadata is the flow's own either way.
            let flow = connect.stored_flow(&case, &instance_id, &label).await;
            for (member, expected) in [
                ("Name", json!(format!("renamed-{case}"))),
                ("Description", json!("renamed for review")),
                ("Content", json!(new_content)),
                ("FlowContentSha256", json!(sha256_hex(&new_content))),
            ] {
                assert_eq!(
                    flow[member], expected,
                    "case {case:?}: expected {member} {expected}, got {}",
                    flow[member]
                );
            }
        }
    }
}

/// RULE: `DeleteContactFlow` REMOVES the flow, so every later read of it is the flow plane's
/// `ResourceNotFoundException` (404) carrying `Cannot find flow with id: <ContactFlowId>` —
/// the identifier the request carried — and the flow leaves the instance's listing, while
/// every other flow of the instance is untouched.
///
/// The rows span the documented label forms a delete can address the flow by, so the rule is
/// not read off one parse of the label.
#[tokio::test]
async fn a_deleted_flow_is_gone_from_every_later_read() {
    let connect = Connect::new();
    let (instance_id, instance_arn) = connect.create_instance(connect_managed("deletes")).await;

    // A flow nobody deletes, so each row can show the delete removed ONE flow.
    let kept = connect
        .created_flow_id("the kept flow", &instance_id, flow_named("kept"))
        .await;

    for (case, label_of) in label_forms() {
        let flow_id = connect
            .created_flow_id(case, &instance_id, flow_named(&format!("doomed-{case}")))
            .await;
        let label = label_of(&flow_id, &instance_arn);

        let deleted = connect.delete_flow(&instance_id, &label).await;
        assert_eq!(
            deleted.status, 200,
            "case {case:?}: DeleteContactFlow {label} got {} {}",
            deleted.status, deleted.body
        );

        // Every form of the label now resolves to nothing, not only the one that deleted it.
        for (read_case, read_label) in [
            ("by id", flow_id.clone()),
            (
                "by ARN",
                format!("{instance_arn}/contact-flow/{flow_id}"),
            ),
            ("by the $SAVED alias", format!("{flow_id}:$SAVED")),
        ] {
            let read = connect.describe_flow(&instance_id, &read_label).await;
            assert_eq!(
                read.status, 404,
                "case {case:?} read {read_case:?}: expected HTTP 404, got {} {}",
                read.status, read.body
            );
            assert_eq!(
                read.error_code, "ResourceNotFoundException",
                "case {case:?} read {read_case:?}: expected ResourceNotFoundException, got {:?} {}",
                read.error_code, read.body
            );
            assert_eq!(
                message_of(&read.body),
                flow_not_found(&read_label),
                "case {case:?} read {read_case:?}: expected the flow sentence, got {}",
                read.body
            );
        }

        // A second delete of the same flow removes nothing and states the same sentence.
        let again = connect.delete_flow(&instance_id, &label).await;
        assert_eq!(
            again.status, 404,
            "case {case:?}: a repeated delete is a 404, got {} {}",
            again.status, again.body
        );
        assert_eq!(
            message_of(&again.body),
            flow_not_found(&label),
            "case {case:?}: a repeated delete states the flow sentence, got {}",
            again.body
        );

        // The flow left the listing, and the flow nobody deleted is still there.
        let listed = connect
            .send_answer(
                "GET",
                &format!("/contact-flows-summary/{instance_id}?maxResults=100"),
                None,
            )
            .await;
        let ids: Vec<&str> = listed.body["ContactFlowSummaryList"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: no listing in {}", listed.body))
            .iter()
            .filter_map(|entry| entry["Id"].as_str())
            .collect();
        assert!(
            !ids.contains(&flow_id.as_str()),
            "case {case:?}: the deleted flow must leave the listing, got {}",
            listed.body
        );
        let still_there = connect.describe_flow(&instance_id, &kept).await;
        assert_eq!(
            still_there.status, 200,
            "case {case:?}: the flow nobody deleted is still served, got {} {}",
            still_there.status, still_there.body
        );
    }
}

/// RULE: the queue mutations COMMIT what they carry — `UpdateQueueHoursOfOperation` sets the
/// `HoursOfOperationId` every later `DescribeQueue` reports, and `UpdateQueueMaxContacts`
/// sets its `MaxContacts` — and each one touches only its own member.
///
/// The rows walk the `QueueMaxContacts` range (its modelled minimum of 0, small and large
/// values, and a request that carries no value at all) against a queue created with a
/// different pair, so a read cannot pass by reporting the create-time configuration.
#[tokio::test]
async fn queue_capacity_and_hours_are_what_the_updates_committed() {
    let connect = Connect::new();
    let (instance_id, _) = connect.create_instance(connect_managed("capacity")).await;

    // (case, the MaxContacts the request carries, the value a read should then report)
    let rows: Vec<(&str, Option<i64>, Value)> = vec![
        ("the recorded capacity", Some(12), json!(12)),
        ("the modelled minimum, zero", Some(0), json!(0)),
        ("one contact", Some(1), json!(1)),
        ("a large capacity", Some(1_000_000), json!(1_000_000)),
        ("no MaxContacts member at all", None, Value::Null),
    ];

    for (case, max_contacts, want_max) in rows {
        let created_hours = connect
            .created_hours_id(case, &instance_id, &format!("created-{case}"))
            .await;
        let queue_id = connect
            .created_queue_id(
                case,
                &instance_id,
                json!({
                    "Name": format!("queue-{case}"),
                    "HoursOfOperationId": created_hours,
                    "MaxContacts": 5,
                }),
            )
            .await;
        let new_hours = connect
            .created_hours_id(case, &instance_id, &format!("updated-{case}"))
            .await;
        assert_ne!(
            new_hours, created_hours,
            "case {case:?}: the update has to name hours of operation the queue does not \
             already carry"
        );

        let associated = connect
            .update_queue_hours(&instance_id, &queue_id, &new_hours)
            .await;
        assert_eq!(
            associated.status, 200,
            "case {case:?}: UpdateQueueHoursOfOperation got {} {}",
            associated.status, associated.body
        );

        let mut request = json!({});
        if let Some(value) = max_contacts {
            request["MaxContacts"] = json!(value);
        }
        let capped = connect
            .update_queue_max_contacts(&instance_id, &queue_id, request.clone())
            .await;
        assert_eq!(
            capped.status, 200,
            "case {case:?}: UpdateQueueMaxContacts {request} got {} {}",
            capped.status, capped.body
        );

        let queue = connect.stored_queue(case, &instance_id, &queue_id).await;
        assert_eq!(
            queue["HoursOfOperationId"],
            json!(new_hours),
            "case {case:?}: expected the associated hours of operation, got {}",
            queue["HoursOfOperationId"]
        );
        assert_eq!(
            queue["MaxContacts"], want_max,
            "case {case:?}: expected MaxContacts {want_max}, got {}",
            queue["MaxContacts"]
        );
        // The updates touched their own members only: the queue's name and status are the
        // ones the create stored.
        assert_eq!(
            queue["Name"],
            json!(format!("queue-{case}")),
            "case {case:?}: the updates must leave the queue's name alone, got {}",
            queue["Name"]
        );
        assert_eq!(
            queue["Status"],
            json!("ENABLED"),
            "case {case:?}: the updates must leave the queue's status alone, got {}",
            queue["Status"]
        );
    }
}

/// RULE: a flow or queue mutation that cannot resolve what it addresses CHANGES NOTHING —
/// an unknown `InstanceId` and an unknown child are both `ResourceNotFoundException` (404),
/// the flow and queue planes naming the resource they could not resolve and the container
/// instance stating this service's fixed sentence, and the live resources are untouched.
#[tokio::test]
async fn a_mutation_that_resolves_nothing_writes_nothing() {
    let connect = Connect::new();
    let (instance_id, _) = connect.create_instance(connect_managed("refusals")).await;
    let hours_id = connect
        .created_hours_id("the live queue", &instance_id, "live hours")
        .await;
    let queue_id = connect
        .created_queue_id(
            "the live queue",
            &instance_id,
            json!({ "Name": "live", "HoursOfOperationId": hours_id, "MaxContacts": 5 }),
        )
        .await;
    let flow_id = connect
        .created_flow_id("the live flow", &instance_id, flow_named("live"))
        .await;

    // (case, method, URI, body, the sentence the plane states)
    let rows: Vec<(&str, &str, String, Option<Value>, String)> = vec![
        (
            "UpdateContactFlowName in an absent instance",
            "POST",
            format!("/contact-flows/{ABSENT_ID}/{flow_id}/name"),
            Some(json!({ "Name": "elsewhere" })),
            "Resource not found".to_string(),
        ),
        (
            "UpdateContactFlowName of an absent flow",
            "POST",
            format!("/contact-flows/{instance_id}/{ABSENT_ID}/name"),
            Some(json!({ "Name": "nowhere" })),
            flow_not_found(ABSENT_ID),
        ),
        (
            "UpdateContactFlowMetadata in an absent instance",
            "POST",
            format!("/contact-flows/{ABSENT_ID}/{flow_id}/metadata"),
            Some(json!({ "Name": "elsewhere", "ContactFlowState": "ARCHIVED" })),
            "Resource not found".to_string(),
        ),
        (
            "UpdateContactFlowMetadata of an absent flow",
            "POST",
            format!("/contact-flows/{instance_id}/{ABSENT_ID}/metadata"),
            Some(json!({ "ContactFlowState": "ARCHIVED" })),
            flow_not_found(ABSENT_ID),
        ),
        (
            "UpdateContactFlowContent of an absent flow",
            "POST",
            format!("/contact-flows/{instance_id}/{ABSENT_ID}/content"),
            Some(json!({ "Content": "{}" })),
            flow_not_found(ABSENT_ID),
        ),
        (
            "DeleteContactFlow of an absent flow",
            "DELETE",
            format!("/contact-flows/{instance_id}/{ABSENT_ID}"),
            None,
            flow_not_found(ABSENT_ID),
        ),
        (
            "UpdateContactFlowContent of a flow version that was never created",
            "POST",
            format!("/contact-flows/{instance_id}/{flow_id}:3/content"),
            Some(json!({ "Content": "{}" })),
            flow_not_found(&format!("{flow_id}:3")),
        ),
        (
            "UpdateQueueHoursOfOperation in an absent instance",
            "POST",
            format!("/queues/{ABSENT_ID}/{queue_id}/hours-of-operation"),
            Some(json!({ "HoursOfOperationId": hours_id })),
            "Resource not found".to_string(),
        ),
        (
            "UpdateQueueMaxContacts of an absent queue",
            "POST",
            format!("/queues/{instance_id}/{ABSENT_ID}/max-contacts"),
            Some(json!({ "MaxContacts": 99 })),
            format!("Queue not found: {ABSENT_ID}"),
        ),
    ];

    for (case, method, uri, body, expected) in rows {
        let answer = connect.send_answer(method, &uri, body).await;
        assert_eq!(
            answer.status, 404,
            "case {case:?}: expected HTTP 404, got {} {}",
            answer.status, answer.body
        );
        assert_eq!(
            answer.error_code, "ResourceNotFoundException",
            "case {case:?}: expected ResourceNotFoundException, got {:?} {}",
            answer.error_code, answer.body
        );
        assert_eq!(
            message_of(&answer.body),
            expected,
            "case {case:?}: expected message {expected:?}, got {}",
            answer.body
        );
    }

    // The refusals wrote nothing: the live flow and queue still report what their creates
    // stored.
    let flow = connect.stored_flow("the live flow", &instance_id, &flow_id).await;
    assert_eq!(
        (flow["Name"].clone(), flow["State"].clone()),
        (json!("live"), json!("ACTIVE")),
        "the refusals left the live flow alone, got {flow}"
    );
    let queue = connect
        .stored_queue("the live queue", &instance_id, &queue_id)
        .await;
    assert_eq!(
        (
            queue["HoursOfOperationId"].clone(),
            queue["MaxContacts"].clone()
        ),
        (json!(hours_id), json!(5)),
        "the refusals left the live queue alone, got {queue}"
    );

    // A path label this service could never have minted is refused as the bad parameter it
    // is, before anything is resolved — the queue plane's rule, which the mutations apply
    // too.
    for (case, uri, body) in [
        (
            "UpdateQueueHoursOfOperation with a QueueId that is not an identifier",
            format!("/queues/{instance_id}/not-an-id/hours-of-operation"),
            json!({ "HoursOfOperationId": hours_id }),
        ),
        (
            "UpdateQueueMaxContacts with an InstanceId that is not an identifier",
            format!("/queues/support/{queue_id}/max-contacts"),
            json!({ "MaxContacts": 1 }),
        ),
    ] {
        let answer = connect.send_answer("POST", &uri, Some(body)).await;
        assert_eq!(
            (answer.status, answer.error_code.as_str()),
            (400, "InvalidParameterException"),
            "case {case:?}: expected HTTP 400 InvalidParameterException, got {} {:?} {}",
            answer.status,
            answer.error_code,
            answer.body
        );
    }
}

/// RULE: a queue capacity below the `@range` minimum its target shape declares is refused
/// with the service's own `InvalidParameterException` (400) naming that shape and the bound
/// it broke — on every operation that takes a queue capacity — and a value AT the bound is
/// stored.
///
/// The rows walk both ends of the published bound (`QueueMaxContacts`, range min 0) and one
/// past it, against both operations that carry the member, so neither reads the bound off the
/// other's copy.
#[tokio::test]
async fn a_queue_capacity_below_the_published_bound_is_refused() {
    let connect = Connect::new();
    let (instance_id, _) = connect.create_instance(connect_managed("capacity bound")).await;
    let hours_id = connect
        .created_hours_id("the bound", &instance_id, "bound hours")
        .await;
    let queue_id = connect
        .created_queue_id(
            "the bound",
            &instance_id,
            json!({ "Name": "bounded", "HoursOfOperationId": hours_id }),
        )
        .await;

    // The message names the member's TARGET shape and the bound, and nothing the request
    // carried: `smithy_query(query="shape",shape="QueueMaxContacts")` -> range min 0.
    let refusal = "The value for QueueMaxContacts must be greater than or equal to 0";

    // (case, the MaxContacts the request carries, whether it is inside the bound)
    for (case, requested, inside) in [
        ("the bound itself", 0, true),
        ("one inside the bound", 1, true),
        ("one past the bound", -1, false),
        ("far past the bound", -1_000_000, false),
    ] {
        let updated = connect
            .update_queue_max_contacts(&instance_id, &queue_id, json!({ "MaxContacts": requested }))
            .await;
        let created = connect
            .send_answer(
                "PUT",
                &format!("/queues/{instance_id}"),
                Some(json!({
                    "Name": format!("created-{case}"),
                    "HoursOfOperationId": hours_id,
                    "MaxContacts": requested,
                })),
            )
            .await;

        for (operation, answer) in [
            ("UpdateQueueMaxContacts", updated),
            ("CreateQueue", created),
        ] {
            if inside {
                assert_eq!(
                    answer.status, 200,
                    "case {case:?}: {operation} must accept {requested}, got {} {}",
                    answer.status, answer.body
                );
                continue;
            }
            assert_eq!(
                (answer.status, answer.error_code.as_str()),
                (400, "InvalidParameterException"),
                "case {case:?}: {operation} with {requested} expected HTTP 400 \
                 InvalidParameterException, got {} {:?} {}",
                answer.status,
                answer.error_code,
                answer.body
            );
            assert_eq!(
                message_of(&answer.body),
                refusal,
                "case {case:?}: {operation} expected message {refusal:?}, got {}",
                answer.body
            );
        }

        // A refused capacity commits nothing: the queue still reports the last accepted one.
        if !inside {
            let queue = connect.stored_queue(case, &instance_id, &queue_id).await;
            assert_eq!(
                queue["MaxContacts"],
                json!(1),
                "case {case:?}: the refused update must leave the stored capacity alone, got {}",
                queue["MaxContacts"]
            );
        }
    }
}

/// RULE: a flow read reports `IsDefault` — the recorded read carries it as the WORD, `true`
/// for the DEFAULT flows the service provisions an instance with and `false` for a sample and
/// for any flow a caller created — and a flow read and a queue read report their `Tags` member
/// whatever the resource carries, as an empty object when it carries none.
#[tokio::test]
async fn flow_and_queue_reads_report_is_default_and_a_present_tag_map() {
    let connect = Connect::new();
    let (instance_id, _) = connect.create_instance(connect_managed("members")).await;

    // The flows the instance is born with: the Administrator Guide's DEFAULT flows (one per
    // hold/whisper/queue/transfer role, named "Default …") and the SAMPLE flows beside them.
    let listed = connect
        .send_answer(
            "GET",
            &format!("/contact-flows-summary/{instance_id}?maxResults=100"),
            None,
        )
        .await;
    let born = listed.body["ContactFlowSummaryList"]
        .as_array()
        .unwrap_or_else(|| panic!("no listing in {}", listed.body))
        .clone();
    assert!(
        born.len() > 1,
        "a new instance is born with its flows, got {}",
        listed.body
    );

    let mut defaults = 0usize;
    let mut samples = 0usize;
    for summary in &born {
        let name = summary["Name"].as_str().expect("a flow name").to_string();
        let id = summary["Id"].as_str().expect("a flow id");
        let want = name.starts_with("Default ");
        let flow = connect.stored_flow(&name, &instance_id, id).await;
        assert_eq!(
            flow["IsDefault"],
            json!(want.to_string()),
            "case {name:?}: expected IsDefault {want}, got {}",
            flow["IsDefault"]
        );
        assert_eq!(
            flow["Tags"],
            json!({}),
            "case {name:?}: an untagged flow reports an empty Tags map, got {}",
            flow["Tags"]
        );
        if want {
            defaults += 1;
        } else {
            samples += 1;
        }
    }
    assert!(
        defaults > 0 && samples > 0,
        "the instance is born with both default flows ({defaults}) and samples ({samples})"
    );

    // A flow a CALLER created is never a default one, whatever it is named — including a
    // name that looks like one of the service's own.
    for name in ["customer made", "Default agent hold copy"] {
        let flow_id = connect
            .created_flow_id(name, &instance_id, flow_named(name))
            .await;
        let flow = connect.stored_flow(name, &instance_id, &flow_id).await;
        assert_eq!(
            flow["IsDefault"],
            json!("false"),
            "case {name:?}: a created flow is not a default one, got {}",
            flow["IsDefault"]
        );
    }

    // The `Tags` member is PRESENT either way: a tagged resource reports its map, an
    // untagged one the empty map. The rows cross both readers with both states.
    let tagged_flow = {
        let mut body = flow_named("tagged");
        body["Tags"] = json!({ "env": "prod" });
        connect.created_flow_id("a tagged flow", &instance_id, body).await
    };
    let tagged_flow_read = connect
        .stored_flow("a tagged flow", &instance_id, &tagged_flow)
        .await;
    assert_eq!(
        tagged_flow_read["Tags"],
        json!({ "env": "prod" }),
        "a tagged flow reports the map it carries, got {tagged_flow_read}"
    );

    let hours_id = connect
        .created_hours_id("queue tags", &instance_id, "tag hours")
        .await;
    for (case, tags, want) in [
        ("a queue created without Tags", None, json!({})),
        (
            "a queue created with two tags",
            Some(json!({ "env": "dev", "team": "cx" })),
            json!({ "env": "dev", "team": "cx" }),
        ),
    ] {
        let mut body = json!({ "Name": format!("queue-{case}"), "HoursOfOperationId": hours_id });
        if let Some(tags) = tags {
            body["Tags"] = tags;
        }
        let queue_id = connect.created_queue_id(case, &instance_id, body).await;
        let queue = connect.stored_queue(case, &instance_id, &queue_id).await;
        assert_eq!(
            queue["Tags"], want,
            "case {case:?}: expected Tags {want}, got {}",
            queue["Tags"]
        );
    }
}
