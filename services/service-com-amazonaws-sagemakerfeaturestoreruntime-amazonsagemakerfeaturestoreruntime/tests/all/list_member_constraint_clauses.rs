// SPDX-License-Identifier: CC0-1.0

//! How this data plane reports a constraint broken by an ELEMENT of a modelled list.
//!
//! The rule under test: such a violation is attributed to the LIST member — no element
//! position, no `member` step — and the clause QUOTES the whole list the request carried,
//! in square brackets, with every requirement the ELEMENT shape declares nested inside
//! `Member must satisfy constraint: [ … ]`, in the model's order. So one list whose elements
//! are at fault is ONE validation error about one member, however many of its elements broke
//! however many of its requirements, and the member path names a member of the caller's own
//! request rather than a synthetic `<list>.<n>.member` position.
//!
//! The rows span what the rule generalises over: which operation and which list member
//! carries the offending element, which constraint class that element broke (a `@length`
//! maximum, a `@length` minimum, a `@pattern`, an enum value set), where the element sits in
//! its list, how many elements are at fault, how deeply the list is nested, and the two
//! element shapes this model constrains (`FeatureName` and `ValueAsString`) beside the
//! `TargetStore` enum.
//!
//! Every case goes through the real front door — the multi-service router, the restJson1
//! protocol, the modelled constraint validation — so what is asserted is the wire behaviour a
//! client sees.

use std::sync::Arc;

use serde_json::{json, Value};
use service_common::feature_store_groups::{FeatureGroupDirectory, FeatureGroupRecord};
use smithy_server_runtime::{http, MultiServiceRouter};

use service_com_amazonaws_sagemakerfeaturestoreruntime_amazonsagemakerfeaturestoreruntime::EmulatedService;

/// The feature group every row names, and the two key feature names its definition fixes.
const GROUP: &str = "customers";
const IDENTIFIER_FEATURE: &str = "customer_id";
const EVENT_TIME_FEATURE: &str = "event_time";

/// The requirement set `FeatureName` declares, in the order a clause states it: the
/// `@length` maximum, its minimum, then the expression — with the opening `^` the model
/// writes (`smithy_query(query="shape", shape="FeatureName")` — `@length 1..64`,
/// `@pattern "^[a-zA-Z0-9]([-_]*[a-zA-Z0-9]){0,63}$"`).
const FEATURE_NAME_SET: &str = "Member must satisfy constraint: [Member must have length less \
     than or equal to 64, Member must have length greater than or equal to 1, Member must \
     satisfy regular expression pattern: ^[a-zA-Z0-9]([-_]*[a-zA-Z0-9]){0,63}]";

/// The requirement set `ValueAsString` declares
/// (`smithy_query(query="shape", shape="ValueAsString")` — `@length 0..358400`,
/// `@pattern ".*"`, which carries no anchors and is therefore stated as the model writes it).
const VALUE_AS_STRING_SET: &str = "Member must satisfy constraint: [Member must have length \
     less than or equal to 358400, Member must have length greater than or equal to 0, Member \
     must satisfy regular expression pattern: .*]";

/// The requirement set the `TargetStore` enum declares
/// (`smithy_query(query="shape", shape="TargetStores")`).
const TARGET_STORE_SET: &str =
    "Member must satisfy constraint: [Member must satisfy enum value set: \
     [OnlineStore, OfflineStore]]";

/// The `@length` maximum of `ValueAsString`, so a row can send one character past it.
const MAX_VALUE_LENGTH: usize = 358_400;

/// A booted emulator holding this service only, with [`GROUP`] created.
struct Emulator {
    router: MultiServiceRouter,
}

/// One refusal as the wire carries it.
struct Reply {
    status: u16,
    errortype: String,
    message: String,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        // Create the feature group the way the SageMaker control plane does, so a row is
        // refused for the constraint it is about and not for an unresolvable name.
        engine
            .state::<FeatureGroupDirectory>()
            .lock()
            .register(FeatureGroupRecord {
                name: GROUP.to_owned(),
                arn: format!("arn:aws:sagemaker:us-east-1:000000000000:feature-group/{GROUP}"),
                record_identifier_feature_name: IDENTIFIER_FEATURE.to_owned(),
                event_time_feature_name: EVENT_TIME_FEATURE.to_owned(),
                feature_definitions: Vec::new(),
                online_store_enabled: true,
                offline_store: None,
                default_ttl_seconds: None,
                creation_failed: false,
            });
        Self { router }
    }

    async fn send(&self, method: &str, uri: &str, body: Option<Value>) -> Reply {
        // The SigV4 credential scope is how the router picks the claiming service: the 4th
        // field is this service's signing name.
        let request = http::Request::builder()
            .method(method)
            .uri(uri)
            .header(
                "authorization",
                "AWS4-HMAC-SHA256 Credential=AKIDTESTONLY/20240101/us-east-1/sagemaker/aws4_request, \
                 SignedHeaders=host, Signature=0000",
            )
            .header("host", "featurestore-runtime.sagemaker.us-east-1.amazonaws.com")
            .header("content-type", "application/json")
            .body(
                body.map(|value| bytes::Bytes::from(value.to_string()))
                    .unwrap_or_default(),
            )
            .expect("build the request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let errortype = response
            .headers()
            .get("x-amzn-errortype")
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_owned();
        let parsed = serde_json::from_slice::<Value>(response.body()).unwrap_or(Value::Null);
        let message = parsed
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        Reply {
            status,
            errortype,
            message,
        }
    }
}

/// A record that satisfies the group's definition, so a row's only defect is the one it is
/// about.
fn a_record() -> Value {
    json!([
        { "FeatureName": IDENTIFIER_FEATURE, "ValueAsString": "C1" },
        { "FeatureName": EVENT_TIME_FEATURE, "ValueAsString": "2035-01-01T00:00:00Z" }
    ])
}

/// The clause this service states for the list `member` holding `elements`, whose element
/// shape declares `set`.
fn expected_message(elements: &[&str], member: &str, set: &str) -> String {
    format!(
        "1 validation error detected: Value '[{}]' at '{member}' failed to satisfy constraint: \
         {set}",
        elements.join(", ")
    )
}

/// One row: the request to send, the list it is about and the clause it must be refused
/// with.
struct Case {
    what: &'static str,
    method: &'static str,
    uri: String,
    body: Option<Value>,
    /// The elements the clause must quote, in the order the request sent them.
    elements: Vec<String>,
    /// The member path the clause names.
    member: &'static str,
    /// The requirement set the clause nests.
    set: &'static str,
}

fn cases() -> Vec<Case> {
    // 65 characters: one past `FeatureName`'s `@length` maximum.
    let too_long = format!("basket_total_{}", "9".repeat(52));
    // One character past `ValueAsString`'s `@length` maximum.
    let too_large = "p".repeat(MAX_VALUE_LENGTH + 1);
    vec![
        Case {
            what: "GetRecord, a FeatureName past the length maximum",
            method: "GET",
            uri: format!(
                "/FeatureGroup/{GROUP}?RecordIdentifierValueAsString=C1&FeatureName={too_long}"
            ),
            body: None,
            elements: vec![too_long.clone()],
            member: "featureNames",
            set: FEATURE_NAME_SET,
        },
        Case {
            what: "GetRecord, a FeatureName ending in a separator (the recorded case)",
            method: "GET",
            uri: format!(
                "/FeatureGroup/{GROUP}?RecordIdentifierValueAsString=C1&FeatureName=plan_tier_"
            ),
            body: None,
            elements: vec!["plan_tier_".to_owned()],
            member: "featureNames",
            set: FEATURE_NAME_SET,
        },
        Case {
            what: "GetRecord, the offending FeatureName after two sound ones",
            method: "GET",
            uri: format!(
                "/FeatureGroup/{GROUP}?RecordIdentifierValueAsString=C1&FeatureName=plan_tier\
                 &FeatureName=basket_total&FeatureName=plan_tier_"
            ),
            body: None,
            elements: vec![
                "plan_tier".to_owned(),
                "basket_total".to_owned(),
                "plan_tier_".to_owned(),
            ],
            member: "featureNames",
            set: FEATURE_NAME_SET,
        },
        Case {
            what: "GetRecord, TWO offending FeatureNames: still one validation error",
            method: "GET",
            uri: format!(
                "/FeatureGroup/{GROUP}?RecordIdentifierValueAsString=C1&FeatureName=_leading\
                 &FeatureName=trailing_"
            ),
            body: None,
            elements: vec!["_leading".to_owned(), "trailing_".to_owned()],
            member: "featureNames",
            set: FEATURE_NAME_SET,
        },
        Case {
            what: "BatchGetRecord, a record identifier past the length maximum (the recorded \
                   case)",
            method: "POST",
            uri: "/BatchGetRecord".to_string(),
            body: Some(json!({
                "Identifiers": [
                    {
                        "FeatureGroupName": GROUP,
                        "RecordIdentifiersValueAsString": ["parcel-88", too_large],
                    }
                ]
            })),
            elements: vec!["parcel-88".to_owned(), too_large.clone()],
            member: "identifiers.1.member.recordIdentifiersValueAsString",
            set: VALUE_AS_STRING_SET,
        },
        Case {
            what: "BatchGetRecord, the offending identifier in the SECOND element",
            method: "POST",
            uri: "/BatchGetRecord".to_string(),
            body: Some(json!({
                "Identifiers": [
                    {
                        "FeatureGroupName": GROUP,
                        "RecordIdentifiersValueAsString": ["parcel-1"],
                    },
                    {
                        "FeatureGroupName": format!("{GROUP}2"),
                        "RecordIdentifiersValueAsString": [""],
                        "FeatureNames": ["plan_tier_"],
                    }
                ]
            })),
            elements: vec!["plan_tier_".to_owned()],
            member: "identifiers.2.member.featureNames",
            set: FEATURE_NAME_SET,
        },
        Case {
            what: "UpdateRecord, a ValueAsStringList element past the length maximum (the \
                   recorded case)",
            method: "POST",
            uri: format!("/FeatureGroup/{GROUP}/Record"),
            body: Some(json!({
                "RecordIdentifierValueAsString": "C1",
                "Features": [
                    { "FeatureName": "basket", "ValueAsStringList": [too_large] }
                ]
            })),
            elements: vec![too_large.clone()],
            member: "features.1.member.valueAsStringList",
            set: VALUE_AS_STRING_SET,
        },
        Case {
            what: "PutRecord, a ValueAsStringList element beside sound ones",
            method: "PUT",
            uri: format!("/FeatureGroup/{GROUP}"),
            body: Some(json!({
                "Record": [
                    { "FeatureName": IDENTIFIER_FEATURE, "ValueAsString": "C1" },
                    { "FeatureName": EVENT_TIME_FEATURE, "ValueAsString": "2035-01-01T00:00:00Z" },
                    { "FeatureName": "basket", "ValueAsStringList": ["one", "two\nthree"] }
                ]
            })),
            elements: vec!["one".to_owned(), "two\nthree".to_owned()],
            member: "record.3.member.valueAsStringList",
            set: VALUE_AS_STRING_SET,
        },
        Case {
            what: "BatchWriteRecord, a TargetStore the enum does not declare",
            method: "POST",
            uri: "/BatchWriteRecord".to_string(),
            body: Some(json!({
                "Entries": [
                    {
                        "FeatureGroupName": GROUP,
                        "Record": a_record(),
                        "TargetStores": ["ColdStore"],
                    }
                ]
            })),
            elements: vec!["ColdStore".to_owned()],
            member: "entries.1.member.targetStores",
            set: TARGET_STORE_SET,
        },
        Case {
            what: "DeleteRecord, a query-bound TargetStore the enum does not declare",
            method: "DELETE",
            uri: format!(
                "/FeatureGroup/{GROUP}?RecordIdentifierValueAsString=C1\
                 &EventTime=2035-01-01T00:00:00Z&TargetStores=ColdStore"
            ),
            body: None,
            elements: vec!["ColdStore".to_owned()],
            member: "targetStores",
            set: TARGET_STORE_SET,
        },
    ]
}

/// RULE: a constraint broken by a list's elements is ONE validation error stated at the LIST
/// member, quoting the whole submitted list and nesting the element shape's whole declared
/// requirement set.
#[tokio::test]
async fn a_list_elements_constraint_is_stated_at_the_list_member() {
    let emulator = Emulator::new();

    for case in cases() {
        let Case {
            what,
            method,
            uri,
            body,
            elements,
            member,
            set,
        } = case;
        let reply = emulator.send(method, &uri, body).await;

        assert_eq!(
            reply.status, 400,
            "case {what:?}: expected HTTP 400, got {} with a {}-byte message",
            reply.status,
            reply.message.len()
        );
        assert_eq!(
            reply.errortype, "ValidationException",
            "case {what:?}: expected x-amzn-errortype ValidationException, got {:?}",
            reply.errortype
        );
        let quoted: Vec<&str> = elements.iter().map(String::as_str).collect();
        let expected = expected_message(&quoted, member, set);
        assert_eq!(
            reply.message.len(),
            expected.len(),
            "case {what:?}: expected a {}-byte message, got {} bytes: {:?}",
            expected.len(),
            reply.message.len(),
            reply.message.chars().take(200).collect::<String>()
        );
        assert!(
            reply.message == expected,
            "case {what:?}: expected {:?}, got {:?}",
            expected.chars().take(200).collect::<String>(),
            reply.message.chars().take(200).collect::<String>()
        );
    }
}

/// RULE: the clause quotes the value the caller SENT — a long element is echoed whole, never
/// as the byte-count elision the framework's own walk renders a value past its ceiling with.
#[tokio::test]
async fn a_long_element_is_echoed_whole() {
    let emulator = Emulator::new();
    let too_large = "p".repeat(MAX_VALUE_LENGTH + 1);
    let reply = emulator
        .send(
            "POST",
            "/BatchGetRecord",
            Some(json!({
                "Identifiers": [
                    {
                        "FeatureGroupName": GROUP,
                        "RecordIdentifiersValueAsString": [too_large],
                    }
                ]
            })),
        )
        .await;
    assert!(
        reply.message.contains(&too_large),
        "case \"an identifier one character past the maximum\": expected the whole value \
         echoed, got a {}-byte message",
        reply.message.len()
    );
    assert!(
        !reply.message.contains("bytes]"),
        "case \"an identifier one character past the maximum\": expected no byte-count \
         elision, got a message ending {:?}",
        reply
            .message
            .chars()
            .rev()
            .take(80)
            .collect::<String>()
            .chars()
            .rev()
            .collect::<String>()
    );
}

/// RULE: a list whose elements all satisfy the element shape's constraints is not refused at
/// all — the grouping states a violation, it does not invent one.
#[tokio::test]
async fn a_sound_list_is_not_refused() {
    let emulator = Emulator::new();
    // The names, identifiers and values each row holds are inside every requirement their
    // element shapes declare: the longest name the expression admits, the empty value its
    // `@length` minimum of zero admits, and a list of several of them.
    let sound = [
        (
            "the longest FeatureName the expression admits",
            format!(
                "/FeatureGroup/{GROUP}?RecordIdentifierValueAsString=C1&FeatureName={}",
                format_args!("a1234567890123456789012345678901234567890123456789012345678901b")
            ),
        ),
        (
            "several sound FeatureNames",
            format!(
                "/FeatureGroup/{GROUP}?RecordIdentifierValueAsString=C1&FeatureName=plan_tier\
                 &FeatureName=basket-total&FeatureName=A1"
            ),
        ),
    ];
    for (case, uri) in sound {
        let reply = emulator.send("GET", &uri, None).await;
        assert!(
            !reply.message.contains("Member must satisfy constraint: ["),
            "case {case:?}: expected no element-set clause, got {} with {:?}",
            reply.status,
            reply.message
        );
    }
}
