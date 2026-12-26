// SPDX-License-Identifier: CC0-1.0

//! `UpdateContactAttributes` and `GetContactAttributes`: the user-defined attributes a
//! contact of an instance carries, driven over HTTP through the same `MultiServiceRouter`
//! the emulator serves with.
//!
//! RULE: an attribute update WRITES the attributes the request carries over the ones the
//! addressed contact already holds — a key the request does not mention keeps its value, a
//! key it names takes the request's value, and a key it gives an empty value is removed —
//! while the attribute read REPORTS the set that contact holds; both address a contact of
//! an instance whichever start recorded it, both refuse an identifier that names no such
//! contact with the modelled `ResourceNotFoundException` (HTTP 404), and an update whose
//! attributes break the key or the per-contact size rule is the bad parameter it is (HTTP 400)
//! and leaves the contact exactly as it was. Never a 501, which is not a response AWS emits for
//! a published operation. WHICH document a refusal carries is the serving plane's and lives in
//! `contact_attribute_refusals.rs` beside the refusals themselves.
//!
//! The tables span what the rule generalises over: which kind of start recorded the contact
//! (a chat and a task), how one update relates to the set already stored (adding, changing,
//! removing, several at once, and naming a key the contact never held), how updates compose
//! over several calls, both sides of the documented size bound
//! including the merged set two separate updates leave behind, and the reasons a request
//! resolves no contact (an absent instance, an absent contact and another instance's
//! contact).
//!
//! A read reports and changes nothing: the read tables read the same contact twice and
//! compare.

use std::collections::BTreeMap;

use serde_json::{json, Value};

use super::harness::{connect_managed, Answer, Connect, ABSENT_ID, RESOURCE_NOT_FOUND};

/// How many UTF-8 bytes ONE contact's attributes may hold across every key and value, from
/// the model's own `UpdateContactAttributesRequest$Attributes` documentation
/// (`smithy_query(query="doc",shape="UpdateContactAttributesRequest",member="Attributes")`):
/// "You can have up to 32,768 UTF-8 bytes across all attributes for a contact."
const MAX_ATTRIBUTES_BYTES: usize = 32_768;

impl Connect {
    /// `UpdateContactAttributes`: `POST /contact/attributes`.
    async fn update_contact_attributes(
        &self,
        instance_id: &str,
        initial_contact_id: &str,
        attributes: Value,
    ) -> Answer {
        self.send_answer(
            "POST",
            "/contact/attributes",
            Some(json!({
                "InstanceId": instance_id,
                "InitialContactId": initial_contact_id,
                "Attributes": attributes,
            })),
        )
        .await
    }

    /// `GetContactAttributes`: `GET /contact/attributes/{InstanceId}/{InitialContactId}`.
    async fn get_contact_attributes(&self, instance_id: &str, initial_contact_id: &str) -> Answer {
        self.send_answer(
            "GET",
            &format!("/contact/attributes/{instance_id}/{initial_contact_id}"),
            None,
        )
        .await
    }

    /// `DescribeContact`: `GET /contacts/{InstanceId}/{ContactId}` — the other reader of the
    /// same record, so a row can show both report one set.
    async fn contact_read(&self, instance_id: &str, contact_id: &str) -> Answer {
        self.send_answer("GET", &format!("/contacts/{instance_id}/{contact_id}"), None)
            .await
    }

    /// The id of the instance's own inbound sample flow — the flow a contact is started
    /// against.
    async fn attribute_flow_id(&self, instance_id: &str) -> String {
        let flows = self
            .send_answer(
                "GET",
                &format!("/contact-flows-summary/{instance_id}?contactFlowTypes=CONTACT_FLOW"),
                None,
            )
            .await;
        assert_eq!(
            flows.status, 200,
            "setup: ListContactFlows got {} {}",
            flows.status, flows.body
        );
        flows.body["ContactFlowSummaryList"][0]["Id"]
            .as_str()
            .unwrap_or_else(|| {
                panic!(
                    "setup: the instance has a CONTACT_FLOW flow, got {}",
                    flows.body
                )
            })
            .to_string()
    }

    /// Start one contact of `channel` with `attributes`, handing back its `ContactId`.
    ///
    /// The one place this suite starts a contact, so the chat rows and the task rows differ
    /// in nothing but the start the rule is meant to be blind to.
    async fn started_contact(
        &self,
        instance_id: &str,
        flow_id: &str,
        channel: StartedBy,
        attributes: &Value,
    ) -> String {
        let (uri, mut body) = match channel {
            StartedBy::Chat => (
                "/contact/chat",
                json!({
                    "InstanceId": instance_id,
                    "ContactFlowId": flow_id,
                    "ParticipantDetails": { "DisplayName": "Customer Pat" },
                }),
            ),
            StartedBy::Task => (
                "/contact/task",
                json!({
                    "InstanceId": instance_id,
                    "ContactFlowId": flow_id,
                    "Name": "Call the customer back",
                }),
            ),
        };
        if !attributes.as_object().expect("a map of attributes").is_empty() {
            body["Attributes"] = attributes.clone();
        }
        let started = self.send_answer("PUT", uri, Some(body.clone())).await;
        assert_eq!(
            started.status, 200,
            "setup: starting a {channel:?} contact with {body} got {} {}",
            started.status, started.body
        );
        started.body["ContactId"]
            .as_str()
            .unwrap_or_else(|| panic!("setup: a start answers a ContactId, got {}", started.body))
            .to_string()
    }
}

/// Which start recorded the contact a row acts on — the dimension the rule is blind to,
/// since both operations address a contact of an instance without naming its kind.
#[derive(Debug, Clone, Copy)]
enum StartedBy {
    /// `StartChatContact`.
    Chat,
    /// `StartTaskContact`.
    Task,
}

/// Both of them, as every table's outer dimension.
const EVERY_START: [StartedBy; 2] = [StartedBy::Chat, StartedBy::Task];

/// A live instance with its default flows: `(InstanceId, the inbound flow's id)`.
async fn live_instance(connect: &Connect, alias: &str) -> (String, String) {
    let (instance_id, _) = connect.create_instance(connect_managed(alias)).await;
    let flow_id = connect.attribute_flow_id(&instance_id).await;
    (instance_id, flow_id)
}

/// The attributes an answer reports, as a plain map.
///
/// A contact holding none reports no `Attributes` member at all — the one projection this
/// service states for a stored map — so a missing member is read as the empty set it stands
/// for, and no row has to know which of the two forms an empty set arrives in.
fn attributes_of(body: &Value, member: &str) -> BTreeMap<String, String> {
    match body.get(member) {
        None | Some(Value::Null) => BTreeMap::new(),
        Some(value) => value
            .as_object()
            .unwrap_or_else(|| panic!("{member} is a map, got {value}"))
            .iter()
            .map(|(key, value)| {
                (
                    key.clone(),
                    value
                        .as_str()
                        .unwrap_or_else(|| panic!("an attribute value is a string, got {value}"))
                        .to_string(),
                )
            })
            .collect(),
    }
}

/// `pairs` as the map a read should report.
fn want(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs
        .iter()
        .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
        .collect()
}

/// The attributes `GetContactAttributes` reports for one contact, asserting the read itself
/// was served.
async fn read_attributes(
    connect: &Connect,
    case: &str,
    instance_id: &str,
    contact_id: &str,
) -> BTreeMap<String, String> {
    let answer = connect.get_contact_attributes(instance_id, contact_id).await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: expected GetContactAttributes to answer 200, got {} {} {}",
        answer.status, answer.error_code, answer.body
    );
    attributes_of(&answer.body, "Attributes")
}

/// The attributes a row's start carries, as the set every merge row begins from.
const STARTED_WITH: [(&str, &str); 2] = [("order", "A-1"), ("tier", "gold")];

/// One row of the merge tables: the case, the update it sends, and the attributes the
/// contact must hold once that update has been written.
type MergeRow = (&'static str, Value, Vec<(&'static str, &'static str)>);

/// One row of the size table: the case, the attributes the contact is started with, the
/// update it sends, the HTTP status that update must be answered with, and the attributes
/// the contact must hold afterwards.
type SizeRow = (
    &'static str,
    Value,
    Value,
    u16,
    Vec<(&'static str, String)>,
);

/// RULE (the merge half): one update writes the attributes it carries over the ones the
/// contact already holds, and the read reports what the contact then holds.
///
/// The rows differ in how the update relates to the stored set — which is what the merge
/// generalises over: a key the contact does not hold, a key it does, both at once, a key
/// given an empty value (which the model documents as the way to take an attribute off a
/// contact), and an empty value for a key the contact never held. (An update carrying no entry
/// at all is no update: it supplies none of the parameter the operation cannot act without, and
/// `contact_attribute_refusals.rs` is where that refusal is pinned.) Every row runs for both
/// kinds of start.
#[tokio::test]
async fn an_update_writes_over_the_attributes_the_contact_already_holds() {
    let rows: Vec<MergeRow> = vec![
        (
            "an update that adds a key the contact does not hold",
            json!({ "channel": "inbound" }),
            vec![("channel", "inbound"), ("order", "A-1"), ("tier", "gold")],
        ),
        (
            "an update that changes a key the contact holds",
            json!({ "tier": "silver" }),
            vec![("order", "A-1"), ("tier", "silver")],
        ),
        (
            "an update that adds one key and changes another",
            json!({ "channel": "inbound", "tier": "silver" }),
            vec![("channel", "inbound"), ("order", "A-1"), ("tier", "silver")],
        ),
        (
            "an update that removes a key by giving it an empty value",
            json!({ "tier": "" }),
            vec![("order", "A-1")],
        ),
        (
            "an update that removes one key and adds another",
            json!({ "channel": "inbound", "tier": "" }),
            vec![("channel", "inbound"), ("order", "A-1")],
        ),
        (
            "an update that empties a key the contact never held",
            json!({ "note": "" }),
            vec![("order", "A-1"), ("tier", "gold")],
        ),
    ];

    for started_by in EVERY_START {
        let connect = Connect::new();
        let (instance_id, flow_id) =
            live_instance(&connect, &format!("merge-{started_by:?}")).await;
        for (case, update, expected) in &rows {
            let case = format!("{case} ({started_by:?})");
            let contact_id = connect
                .started_contact(
                    &instance_id,
                    &flow_id,
                    started_by,
                    &json!(STARTED_WITH.iter().copied().collect::<BTreeMap<_, _>>()),
                )
                .await;

            let updated = connect
                .update_contact_attributes(&instance_id, &contact_id, update.clone())
                .await;
            assert_eq!(
                updated.status, 200,
                "case {case:?}: expected the update to answer 200, got {} {} {}",
                updated.status, updated.error_code, updated.body
            );

            let actual = read_attributes(&connect, &case, &instance_id, &contact_id).await;
            let expected = want(expected);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected the contact to hold {expected:?}, got {actual:?}"
            );

            // The one record: the contact read reports the same set the attribute read
            // does, so an update is not written into a second copy of the contact.
            let described = connect.contact_read(&instance_id, &contact_id).await;
            assert_eq!(
                described.status, 200,
                "case {case:?}: expected DescribeContact to answer 200, got {} {} {}",
                described.status, described.error_code, described.body
            );
            let reported = attributes_of(&described.body["Contact"], "Attributes");
            assert_eq!(
                reported, expected,
                "case {case:?}: expected the contact read to report {expected:?}, got \
                 {reported:?}"
            );
        }
    }
}

/// RULE (the composition half): updates compose — each one is written over what the ones
/// before it left, so the contact holds the accumulation of every update it has taken.
///
/// The steps span the orderings a sequence can take: adding onto a start, changing what an
/// earlier update wrote, removing what an earlier update added, and writing a removed key
/// back.
#[tokio::test]
async fn updates_compose_over_the_set_the_earlier_ones_left() {
    for started_by in EVERY_START {
        let connect = Connect::new();
        let (instance_id, flow_id) =
            live_instance(&connect, &format!("compose-{started_by:?}")).await;
        let contact_id = connect
            .started_contact(&instance_id, &flow_id, started_by, &json!({ "order": "A-1" }))
            .await;

        let steps: Vec<MergeRow> = vec![
            (
                "the first update adds onto what the start recorded",
                json!({ "tier": "gold" }),
                vec![("order", "A-1"), ("tier", "gold")],
            ),
            (
                "the next changes what the first wrote",
                json!({ "tier": "silver" }),
                vec![("order", "A-1"), ("tier", "silver")],
            ),
            (
                "the next removes it again",
                json!({ "tier": "" }),
                vec![("order", "A-1")],
            ),
            (
                "the next writes the removed key back",
                json!({ "tier": "bronze" }),
                vec![("order", "A-1"), ("tier", "bronze")],
            ),
        ];

        for (case, update, expected) in steps {
            let case = format!("{case} ({started_by:?})");
            let updated = connect
                .update_contact_attributes(&instance_id, &contact_id, update)
                .await;
            assert_eq!(
                updated.status, 200,
                "case {case:?}: expected the update to answer 200, got {} {} {}",
                updated.status, updated.error_code, updated.body
            );
            let actual = read_attributes(&connect, &case, &instance_id, &contact_id).await;
            let expected = want(&expected);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected the contact to hold {expected:?}, got {actual:?}"
            );
        }
    }
}

/// RULE (the reporting half): the attribute read reports and CHANGES NOTHING — two reads of
/// one contact, either side of each other, report the same set.
#[tokio::test]
async fn reading_the_attributes_changes_nothing_a_later_caller_sees() {
    for started_by in EVERY_START {
        let connect = Connect::new();
        let (instance_id, flow_id) = live_instance(&connect, &format!("read-{started_by:?}")).await;
        let contact_id = connect
            .started_contact(
                &instance_id,
                &flow_id,
                started_by,
                &json!({ "order": "A-1", "tier": "gold" }),
            )
            .await;
        let case = format!("a repeated read ({started_by:?})");

        let first = read_attributes(&connect, &case, &instance_id, &contact_id).await;
        let second = read_attributes(&connect, &case, &instance_id, &contact_id).await;
        let expected = want(&STARTED_WITH);
        assert_eq!(
            first, expected,
            "case {case:?}: expected the first read to report {expected:?}, got {first:?}"
        );
        assert_eq!(
            second, first,
            "case {case:?}: expected the second read to report {first:?}, got {second:?}"
        );
    }
}

/// RULE (the resolution half): an update and a read both address a contact of an instance,
/// so a request that resolves no such contact is the modelled `ResourceNotFoundException`
/// (HTTP 404) — and the update writes nothing. Which DOCUMENT that refusal carries follows the
/// plane the operation is served through: the read states this service's one sentence for a
/// resource inside an instance, while the update's plane names the class in `x-amzn-errortype`
/// alone and answers no document at all (`src/service/wire.rs`'s
/// `SHAPE_IN_THE_HEADER_ALONE_OPERATIONS`).
///
/// The rows span the reasons nothing resolves: an instance this account does not hold, a
/// contact no start recorded, and a contact of ANOTHER instance.
#[tokio::test]
async fn a_request_naming_no_contact_of_the_instance_is_refused() {
    let connect = Connect::new();
    let (instance_id, flow_id) = live_instance(&connect, "absent-contact").await;
    let (other_instance_id, other_flow_id) = live_instance(&connect, "other-instance").await;
    let contact_id = connect
        .started_contact(
            &instance_id,
            &flow_id,
            StartedBy::Chat,
            &json!({ "order": "A-1" }),
        )
        .await;
    let other_contact_id = connect
        .started_contact(
            &other_instance_id,
            &other_flow_id,
            StartedBy::Task,
            &json!({ "order": "B-2" }),
        )
        .await;

    let rows: Vec<(&str, String, String)> = vec![
        (
            "an instance this account does not hold",
            ABSENT_ID.to_string(),
            contact_id.clone(),
        ),
        (
            "a contact no start recorded",
            instance_id.clone(),
            ABSENT_ID.to_string(),
        ),
        (
            "a contact of another instance",
            instance_id.clone(),
            other_contact_id.clone(),
        ),
    ];

    for (case, addressed_instance, addressed_contact) in rows {
        for (operation, states_the_sentence, answer) in [
            (
                "UpdateContactAttributes",
                false,
                connect
                    .update_contact_attributes(
                        &addressed_instance,
                        &addressed_contact,
                        json!({ "tier": "gold" }),
                    )
                    .await,
            ),
            (
                "GetContactAttributes",
                true,
                connect
                    .get_contact_attributes(&addressed_instance, &addressed_contact)
                    .await,
            ),
        ] {
            let case = format!("{case} ({operation})");
            assert_eq!(
                (answer.status, answer.error_code.as_str()),
                (404, "ResourceNotFoundException"),
                "case {case:?}: expected 404 ResourceNotFoundException, got {} {} {}",
                answer.status,
                answer.error_code,
                answer.body
            );
            if states_the_sentence {
                let message = answer.body["Message"].as_str().unwrap_or_default();
                assert_eq!(
                    message, RESOURCE_NOT_FOUND,
                    "case {case:?}: expected the message {RESOURCE_NOT_FOUND:?}, got {message:?}"
                );
            } else {
                assert_eq!(
                    answer.body,
                    json!({}),
                    "case {case:?}: expected an empty document, got {}",
                    answer.body
                );
            }
        }
    }

    // A refused update writes nothing: each contact still holds what its start recorded.
    for (case, instance, contact, expected) in [
        (
            "the addressed instance's contact",
            &instance_id,
            &contact_id,
            want(&[("order", "A-1")]),
        ),
        (
            "the other instance's contact",
            &other_instance_id,
            &other_contact_id,
            want(&[("order", "B-2")]),
        ),
    ] {
        let actual = read_attributes(&connect, case, instance, contact).await;
        assert_eq!(
            actual, expected,
            "case {case:?}: expected a refused update to leave {expected:?}, got {actual:?}"
        );
    }
}

/// An attribute value of `bytes` bytes, for the rows that sit at and past the size bound.
fn value_of(bytes: usize) -> String {
    "v".repeat(bytes)
}

/// RULE (the size half): one contact's attributes hold at most the documented number of
/// UTF-8 bytes across every key and value, so an update that would take the set the contact
/// holds past that bound is the bad parameter it is (HTTP 400) and leaves the contact
/// exactly as it was — while one that lands exactly on the bound is served.
///
/// The rows sit at the bound, one byte past it, and past it only once the update is merged
/// with what the contact already holds — which is the case a check of the request alone
/// would serve.
#[tokio::test]
async fn an_update_is_held_to_the_size_one_contact_s_attributes_have() {
    let connect = Connect::new();
    let (instance_id, flow_id) = live_instance(&connect, "attribute-size").await;

    // Each row acts on a contact of its own, started with the attributes it is to begin
    // from, so one row's refusal cannot be read off another row's contact.
    let rows: Vec<SizeRow> = vec![
        (
            "attributes exactly at the documented bound",
            json!({}),
            json!({ "k": value_of(MAX_ATTRIBUTES_BYTES - 1) }),
            200,
            vec![("k", value_of(MAX_ATTRIBUTES_BYTES - 1))],
        ),
        (
            // One byte past, with the extra byte in the KEY: the value itself sits at its
            // own modelled `@length` maximum (`AttributeValue`, 0..32767), so a longer
            // value would be refused by that bound instead of by this one.
            "attributes one byte past the documented bound",
            json!({}),
            json!({ "kk": value_of(MAX_ATTRIBUTES_BYTES - 1) }),
            400,
            vec![],
        ),
        (
            "an update that only together with the stored set passes the bound",
            json!({ "a": value_of(MAX_ATTRIBUTES_BYTES / 2) }),
            json!({ "b": value_of(MAX_ATTRIBUTES_BYTES / 2) }),
            400,
            vec![("a", value_of(MAX_ATTRIBUTES_BYTES / 2))],
        ),
        (
            "an update that together with the stored set lands on the bound",
            json!({ "a": value_of(MAX_ATTRIBUTES_BYTES / 2 - 1) }),
            json!({ "b": value_of(MAX_ATTRIBUTES_BYTES / 2 - 1) }),
            200,
            vec![
                ("a", value_of(MAX_ATTRIBUTES_BYTES / 2 - 1)),
                ("b", value_of(MAX_ATTRIBUTES_BYTES / 2 - 1)),
            ],
        ),
    ];

    for (case, started_with, update, expected_status, expected) in rows {
        let contact_id = connect
            .started_contact(&instance_id, &flow_id, StartedBy::Chat, &started_with)
            .await;
        let answer = connect
            .update_contact_attributes(&instance_id, &contact_id, update)
            .await;
        assert_eq!(
            answer.status, expected_status,
            "case {case:?}: expected HTTP {expected_status}, got {} {}",
            answer.status, answer.error_code
        );
        if expected_status != 200 {
            assert_eq!(
                answer.error_code, "InvalidParameterException",
                "case {case:?}: expected an InvalidParameterException, got {}",
                answer.error_code
            );
        }
        let actual = read_attributes(&connect, case, &instance_id, &contact_id).await;
        let expected: BTreeMap<String, String> = expected
            .into_iter()
            .map(|(key, value)| (key.to_string(), value))
            .collect();
        let same = actual == expected;
        assert!(
            same,
            "case {case:?}: expected the contact to hold {} entries of {} bytes, got {} \
             entries of {} bytes",
            expected.len(),
            expected.values().map(String::len).sum::<usize>(),
            actual.len(),
            actual.values().map(String::len).sum::<usize>()
        );
    }
}

/// RULE (the key half): an attribute key is written with alphanumeric, dash and underscore
/// characters alone, so an update carrying any other key is the bad parameter it is (HTTP
/// 400) and leaves the contact exactly as it was.
///
/// The rows span the characters a key can go wrong with — a space, a dot, a colon and a
/// slash — against keys of every admitted character class, which must be served. (A key of
/// no characters at all is refused by the request boundary instead: `AttributeName` carries
/// a modelled `@length` minimum of 1.)
#[tokio::test]
async fn an_update_is_held_to_the_characters_an_attribute_key_may_carry() {
    let connect = Connect::new();
    let (instance_id, flow_id) = live_instance(&connect, "attribute-keys").await;

    // The admitted classes, from the model's own `Attributes` documentation: "Attribute
    // keys can include only alphanumeric, dash, and underscore characters."
    for key in ["order", "ORDER", "order9", "order-9", "order_9", "9"] {
        let contact_id = connect
            .started_contact(&instance_id, &flow_id, StartedBy::Chat, &json!({}))
            .await;
        let answer = connect
            .update_contact_attributes(&instance_id, &contact_id, json!({ key: "A-1" }))
            .await;
        assert_eq!(
            answer.status, 200,
            "case {key:?}: expected an admitted key to be served, got {} {} {}",
            answer.status, answer.error_code, answer.body
        );
        let actual = read_attributes(&connect, key, &instance_id, &contact_id).await;
        let expected = want(&[(key, "A-1")]);
        assert_eq!(
            actual, expected,
            "case {key:?}: expected the contact to hold {expected:?}, got {actual:?}"
        );
    }

    for key in ["order key", "order.key", "order:key", "order/key"] {
        let contact_id = connect
            .started_contact(
                &instance_id,
                &flow_id,
                StartedBy::Chat,
                &json!({ "order": "A-1" }),
            )
            .await;
        let answer = connect
            .update_contact_attributes(&instance_id, &contact_id, json!({ key: "A-1" }))
            .await;
        assert_eq!(
            (answer.status, answer.error_code.as_str()),
            (400, "InvalidParameterException"),
            "case {key:?}: expected 400 InvalidParameterException, got {} {} {}",
            answer.status,
            answer.error_code,
            answer.body
        );
        let actual = read_attributes(&connect, key, &instance_id, &contact_id).await;
        let expected = want(&[("order", "A-1")]);
        assert_eq!(
            actual, expected,
            "case {key:?}: expected a refused update to leave {expected:?}, got {actual:?}"
        );
    }
}
