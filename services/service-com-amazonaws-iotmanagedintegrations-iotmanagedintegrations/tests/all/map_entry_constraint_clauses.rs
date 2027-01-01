// SPDX-License-Identifier: CC0-1.0

//! How this service states a request whose MAP member carries a key or a value outside the
//! constraints the model declares for that map's key or value shape.
//!
//! RULE: a constraint broken by one of a map's KEYS or VALUES is reported against the MAP
//! MEMBER — never against one of its entries — and the requirement it states is the WHOLE
//! declared constraint set of the shape whose value broke one of them, bracketed and
//! introduced by `Map keys must satisfy constraint:` for a key and `Map value must satisfy
//! constraint:` for a value. The key a caller chose is part of no member path, and the set is
//! the shape's rather than the single clause that happened to fail, so two entries of one map
//! outside their shape's bounds are ONE validation error. Both are refused with the modelled
//! `ValidationException` (HTTP 400, `x-amzn-errortype: ValidationException`) before any
//! handler mutates state.
//!
//! The recorded refusals this rule was derived from are the `customProtocolDetail` rows — a
//! value outside the value shape's character class, and a key outside the key shape's. The
//! rest span the class the rule is about: every map member an operation of this model
//! declares on its input (`customProtocolDetail`, `metaData`, `tags`), each bound of each
//! shape's `@length` and one past it, a key shape that declares no `@pattern` at all, an
//! entry breaking two constraints at once, and a request breaking a key constraint and a
//! value constraint together — which is two clauses in one envelope.
//!
//! What the maps ADMIT is asserted too: a request whose keys and values are inside their
//! shapes' sets reaches its handler and is answered with the operation's own success, so the
//! key check cannot refuse what the model accepts.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_iotmanagedintegrations_iotmanagedintegrations::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The region the suite's requests are signed for.
const REGION: &str = "us-east-1";

/// The set a `CustomProtocolDetail` VALUE has to satisfy, as the model declares it:
/// `smithy_query(query="shape",shape="CustomProtocolDetailValue")` reports
/// `@length(1, 512)` and `@pattern ^[a-zA-Z0-9 _.{}:"-]+$`, whose expression this service
/// publishes without the whole-value anchors.
const DETAIL_VALUE_SET: &str = "Map value must satisfy constraint: [Member must have length \
                                less than or equal to 512, Member must have length greater \
                                than or equal to 1, Member must satisfy regular expression \
                                pattern: [a-zA-Z0-9 _.{}:\"-]+]";

/// The set a `CustomProtocolDetail` KEY has to satisfy:
/// `smithy_query(query="shape",shape="CustomProtocolDetailKey")` reports `@length(1, 256)`
/// and `@pattern ^[a-zA-Z0-9 _.-]+$`.
const DETAIL_KEY_SET: &str = "Map keys must satisfy constraint: [Member must have length less \
                              than or equal to 256, Member must have length greater than or \
                              equal to 1, Member must satisfy regular expression pattern: \
                              [a-zA-Z0-9 _.-]+]";

/// The set a `MetaData` VALUE has to satisfy:
/// `smithy_query(query="shape",shape="AttributeValue")` reports a `@length` with no declared
/// minimum and a maximum of 800 — so the floor is `0`, the smallest length a Smithy
/// `@length` can bound — and `@pattern [a-zA-Z0-9_.,@/:#-]*`, which the model writes
/// unanchored.
const META_DATA_VALUE_SET: &str = "Map value must satisfy constraint: [Member must have length \
                                   less than or equal to 800, Member must have length greater \
                                   than or equal to 0, Member must satisfy regular expression \
                                   pattern: [a-zA-Z0-9_.,@/:#-]*]";

/// The set a `MetaData` KEY has to satisfy:
/// `smithy_query(query="shape",shape="AttributeName")` reports the same `@length` shape with
/// a maximum of 128 and `@pattern [a-zA-Z0-9_.,@/:#-]+`.
const META_DATA_KEY_SET: &str = "Map keys must satisfy constraint: [Member must have length \
                                 less than or equal to 128, Member must have length greater \
                                 than or equal to 0, Member must satisfy regular expression \
                                 pattern: [a-zA-Z0-9_.,@/:#-]+]";

/// The set a `TagsMap` VALUE has to satisfy:
/// `smithy_query(query="shape",shape="TagsMap")` reports value target `TagValue`
/// `@length(0, 256)` and NO `@pattern`, so the bracketed set states the two bounds alone.
const TAGS_VALUE_SET: &str = "Map value must satisfy constraint: [Member must have length less \
                              than or equal to 256, Member must have length greater than or \
                              equal to 0]";

/// The set a `TagsMap` KEY has to satisfy: key target `TagKey` `@length(1, 128)`, with no
/// `@pattern` either.
const TAGS_KEY_SET: &str = "Map keys must satisfy constraint: [Member must have length less \
                            than or equal to 128, Member must have length greater than or \
                            equal to 1]";

/// One HTTP answer, reduced to what the assertions read.
struct Reply {
    status: u16,
    /// The restJson1 error code, from `x-amzn-errortype`.
    error_type: Option<String>,
    body: Value,
}

impl Reply {
    /// The prose in the member the model names `Message`, or the empty string.
    fn message(&self) -> String {
        self.body
            .get("Message")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }
}

/// A router holding one `iotmanagedintegrations` service over a fresh shared engine.
fn emulator() -> MultiServiceRouter {
    let mut router = MultiServiceRouter::new();
    // The signature itself is not under test here, so requests are unauthenticated.
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(Arc::new(engine::InMemoryEngine::new())));
    router
}

/// Send one request and reduce the answer. The `Authorization` credential scope is what
/// routes the request to this service.
async fn call(router: &MultiServiceRouter, method: &str, path: &str, body: Value) -> Reply {
    let payload = bytes::Bytes::from(serde_json::to_vec(&body).expect("serialize the body"));
    let request = http::Request::builder()
        .method(method)
        .uri(format!("https://iotmanagedintegrations.{REGION}.amazonaws.com{path}"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDMAPENTRYCLAUSES/20260101/{REGION}/\
                 iotmanagedintegrations/aws4_request, SignedHeaders=host, Signature=0"
            ),
        )
        .header("content-type", "application/json")
        .body(payload)
        .expect("a well-formed request");

    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let error_type = response
        .headers()
        .get("x-amzn-errortype")
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
    let bytes = response.into_body();
    let body = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    Reply {
        status,
        error_type,
        body,
    }
}

/// A `StartDeviceDiscovery` body carrying `detail` as its `CustomProtocolDetail`.
fn discovery(detail: Value) -> Value {
    json!({"DiscoveryType": "CUSTOM", "CustomProtocolDetail": detail})
}

/// A `CreateManagedThing` body with the three members the model requires, plus `extra`.
fn managed_thing(extra: &[(&str, Value)]) -> Value {
    let mut body = json!({
        "Role": "DEVICE",
        "AuthenticationMaterialType": "ZWAVE_QR_BAR_CODE",
        "AuthenticationMaterial": "qr:0000000000",
    });
    let object = body.as_object_mut().expect("a JSON object");
    for (member, value) in extra {
        object.insert((*member).to_string(), value.clone());
    }
    body
}

/// A one-entry JSON object.
fn entry(key: &str, value: &str) -> Value {
    json!({ key: value })
}

/// The envelope the clauses are stated in, as the framework words it.
fn envelope(member: &str, sets: &[&str]) -> String {
    let clauses: Vec<String> = sets
        .iter()
        .map(|set| format!("Value at '{member}' failed to satisfy constraint: {set}"))
        .collect();
    match clauses.as_slice() {
        [only] => format!("1 validation error detected: {only}"),
        many => format!(
            "{} validation errors detected: {}",
            many.len(),
            many.join("; ")
        ),
    }
}

/// One refused request: what is sent, and the whole message the refusal must carry.
struct Refused {
    label: &'static str,
    path: &'static str,
    body: Value,
    /// The map member every clause must be stated at.
    member: &'static str,
    /// The requirement sets the envelope states, in order.
    sets: Vec<&'static str>,
    /// The offending key, which the message must not name anywhere — `None` for the empty
    /// key, which is no text to look for.
    key: Option<String>,
}

/// RULE (see the module docs): a key or a value outside its shape's declared set is refused
/// against the MAP MEMBER with that shape's whole set.
#[tokio::test]
async fn a_map_key_or_value_outside_its_shape_is_refused_at_the_map_member() {
    let router = emulator();

    // One past each key shape's `@length` maximum, and one past each value shape's.
    let overlong_detail_key = "k".repeat(257);
    let overlong_detail_value = "v".repeat(513);
    let overlong_meta_data_key = "m".repeat(129);
    let overlong_meta_data_value = "d".repeat(801);
    let overlong_tag_key = "t".repeat(129);
    let overlong_tag_value = "g".repeat(257);

    let cases = vec![
        // The recorded refusal this issue was filed about: a value outside the value
        // shape's character class. AWS states the value shape's WHOLE set at the member,
        // and names no key.
        Refused {
            label: "StartDeviceDiscovery/CustomProtocolDetail value outside the pattern",
            path: "/device-discoveries",
            body: discovery(entry("Name", "bad*value")),
            member: "customProtocolDetail",
            sets: vec![DETAIL_VALUE_SET],
            key: Some("Name".to_string()),
        },
        // The same class at the other end: a value past the shape's length maximum breaks a
        // different constraint and earns the same bracketed set.
        Refused {
            label: "StartDeviceDiscovery/CustomProtocolDetail value past the length maximum",
            path: "/device-discoveries",
            body: discovery(entry("Name", &overlong_detail_value)),
            member: "customProtocolDetail",
            sets: vec![DETAIL_VALUE_SET],
            key: Some("Name".to_string()),
        },
        // An entry breaking TWO of the value shape's constraints at once — the empty value is
        // below the floor and outside the expression — is still one validation error, because
        // the clause states the whole set.
        Refused {
            label: "StartDeviceDiscovery/CustomProtocolDetail empty value",
            path: "/device-discoveries",
            body: discovery(entry("Name", "")),
            member: "customProtocolDetail",
            sets: vec![DETAIL_VALUE_SET],
            key: Some("Name".to_string()),
        },
        // Two offending entries of one map: one clause, because it names the member and the
        // set rather than an entry.
        Refused {
            label: "StartDeviceDiscovery/CustomProtocolDetail two values outside the pattern",
            path: "/device-discoveries",
            body: discovery(json!({"Name": "bad*value", "Other": "also*bad"})),
            member: "customProtocolDetail",
            sets: vec![DETAIL_VALUE_SET],
            key: Some("Other".to_string()),
        },
        // The second recorded refusal: a KEY outside the key shape's character class, which
        // the validating walk reports nothing about.
        Refused {
            label: "StartDeviceDiscovery/CustomProtocolDetail key outside the pattern",
            path: "/device-discoveries",
            body: discovery(entry("Name:1", "custom")),
            member: "customProtocolDetail",
            sets: vec![DETAIL_KEY_SET],
            key: Some("Name:1".to_string()),
        },
        Refused {
            label: "StartDeviceDiscovery/CustomProtocolDetail empty key",
            path: "/device-discoveries",
            body: discovery(entry("", "custom")),
            member: "customProtocolDetail",
            sets: vec![DETAIL_KEY_SET],
            key: None,
        },
        Refused {
            label: "StartDeviceDiscovery/CustomProtocolDetail key past the length maximum",
            path: "/device-discoveries",
            body: discovery(entry(&overlong_detail_key, "custom")),
            member: "customProtocolDetail",
            sets: vec![DETAIL_KEY_SET],
            key: Some(overlong_detail_key.clone()),
        },
        // A key constraint and a value constraint broken together: AWS counts every
        // violation of one request in one envelope.
        Refused {
            label: "StartDeviceDiscovery/CustomProtocolDetail bad key and bad value",
            path: "/device-discoveries",
            body: discovery(entry("Name:1", "bad*value")),
            member: "customProtocolDetail",
            sets: vec![DETAIL_VALUE_SET, DETAIL_KEY_SET],
            key: Some("Name:1".to_string()),
        },
        // The same rule on another operation and another map member. `AttributeName`'s
        // expression is UNANCHORED, and a Smithy `@pattern` is a SEARCH — the reading the
        // framework's own walk applies to every other member — so a key breaks it only by
        // carrying no admitted character at all.
        Refused {
            label: "CreateManagedThing/MetaData key outside the pattern",
            path: "/managed-things",
            body: managed_thing(&[("MetaData", entry("!!!", "living"))]),
            member: "metaData",
            sets: vec![META_DATA_KEY_SET],
            key: Some("!!!".to_string()),
        },
        // The key shape's `@length` bounds the length from 0, so the empty key is inside the
        // bounds — and still refused, because the expression admits no empty key.
        Refused {
            label: "CreateManagedThing/MetaData empty key",
            path: "/managed-things",
            body: managed_thing(&[("MetaData", entry("", "living"))]),
            member: "metaData",
            sets: vec![META_DATA_KEY_SET],
            key: None,
        },
        Refused {
            label: "CreateManagedThing/MetaData key past the length maximum",
            path: "/managed-things",
            body: managed_thing(&[("MetaData", entry(&overlong_meta_data_key, "living"))]),
            member: "metaData",
            sets: vec![META_DATA_KEY_SET],
            key: Some(overlong_meta_data_key.clone()),
        },
        Refused {
            label: "CreateManagedThing/MetaData value past the length maximum",
            path: "/managed-things",
            body: managed_thing(&[("MetaData", entry("room", &overlong_meta_data_value))]),
            member: "metaData",
            sets: vec![META_DATA_VALUE_SET],
            key: Some("room".to_string()),
        },
        // And on the map whose key shape declares NO expression at all: the bracketed set
        // names the two bounds and nothing more.
        Refused {
            label: "CreateManagedThing/Tags empty key",
            path: "/managed-things",
            body: managed_thing(&[("Tags", entry("", "test"))]),
            member: "tags",
            sets: vec![TAGS_KEY_SET],
            key: None,
        },
        Refused {
            label: "CreateManagedThing/Tags key past the length maximum",
            path: "/managed-things",
            body: managed_thing(&[("Tags", entry(&overlong_tag_key, "test"))]),
            member: "tags",
            sets: vec![TAGS_KEY_SET],
            key: Some(overlong_tag_key.clone()),
        },
        Refused {
            label: "CreateManagedThing/Tags value past the length maximum",
            path: "/managed-things",
            body: managed_thing(&[("Tags", entry("env", &overlong_tag_value))]),
            member: "tags",
            sets: vec![TAGS_VALUE_SET],
            key: Some("env".to_string()),
        },
    ];

    for case in &cases {
        let label = case.label;
        let reply = call(&router, "POST", case.path, case.body.clone()).await;

        assert_eq!(
            reply.status, 400,
            "case {label:?}: expected HTTP 400, got {} with body {:?}",
            reply.status, reply.body
        );
        assert_eq!(
            reply.error_type.as_deref(),
            Some("ValidationException"),
            "case {label:?}: expected the modelled ValidationException code, got {:?}",
            reply.error_type
        );
        let message = reply.message();
        let expected = envelope(case.member, &case.sets);
        assert_eq!(
            message, expected,
            "case {label:?}: expected {expected:?}, got {message:?}"
        );
        assert!(
            !message.contains(&format!("{}.", case.member)),
            "case {label:?}: the clause names the map member alone, never one of its \
             entries, got {message:?}"
        );
        if let Some(key) = &case.key {
            assert!(
                !message.contains(key.as_str()),
                "case {label:?}: the offending entry's key {key:?} is part of no path AWS \
                 states, got {message:?}"
            );
        }
    }
}

/// RULE: a map whose keys and values are inside their shapes' sets reaches its handler, and
/// what it stored is read back — so the constraint layer refuses nothing the model admits.
/// The rows sit at the bounds the refusals above sit one past: the shortest and the longest
/// key and value each shape admits.
#[tokio::test]
async fn a_map_the_model_admits_still_reaches_its_handler() {
    let router = emulator();

    let longest_detail_key = "k".repeat(256);
    let longest_detail_value = "v".repeat(512);
    let longest_meta_data_key = "m".repeat(128);
    let longest_tag_key = "t".repeat(128);
    let longest_tag_value = "g".repeat(256);

    let discoveries: Vec<(&str, Value)> = vec![
        ("the documented key", entry("Name", "custom")),
        (
            "the characters the value class admits",
            entry("Name", "{\"zone\": \"hall-1_2.3\"}"),
        ),
        ("a key at the length maximum", entry(&longest_detail_key, "custom")),
        ("a value at the length maximum", entry("Name", &longest_detail_value)),
        ("a key and a value at their minimum", entry("n", "v")),
    ];
    for (name, detail) in &discoveries {
        let case = format!("StartDeviceDiscovery: {name}");
        let reply = call(&router, "POST", "/device-discoveries", discovery(detail.clone())).await;
        assert_eq!(
            reply.status, 201,
            "case {case:?}: expected HTTP 201 from StartDeviceDiscovery, got {} with body {:?}",
            reply.status, reply.body
        );
        let id = reply
            .body
            .get("Id")
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("case {case:?}: expected an Id, got {:?}", reply.body))
            .to_string();
        let read = call(&router, "GET", &format!("/device-discoveries/{id}"), json!({})).await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: expected the started job to be readable, got {} with body {:?}",
            read.status, read.body
        );
    }

    let things: Vec<(&str, Vec<(&str, Value)>)> = vec![
        (
            "metaData and tags the model admits",
            vec![
                ("MetaData", entry("room", "living")),
                ("Tags", entry("env", "test")),
            ],
        ),
        (
            "a metaData key at the length maximum",
            vec![("MetaData", entry(&longest_meta_data_key, "living"))],
        ),
        (
            // `AttributeValue`'s `@length` floor is 0, so the empty value is admitted.
            "a metaData value at the length minimum",
            vec![("MetaData", entry("room", ""))],
        ),
        (
            "a tag key at the length maximum and a value at its maximum",
            vec![("Tags", json!({ longest_tag_key.clone(): longest_tag_value.clone() }))],
        ),
        (
            // `TagValue`'s `@length` floor is 0 as well.
            "a tag value at the length minimum",
            vec![("Tags", entry("note", ""))],
        ),
    ];
    for (name, extra) in &things {
        let case = format!("CreateManagedThing: {name}");
        let reply = call(&router, "POST", "/managed-things", managed_thing(extra)).await;
        assert_eq!(
            reply.status, 201,
            "case {case:?}: expected HTTP 201 from CreateManagedThing, got {} with body {:?}",
            reply.status, reply.body
        );
        let id = reply
            .body
            .get("Id")
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("case {case:?}: expected an Id, got {:?}", reply.body))
            .to_string();
        let read = call(&router, "GET", &format!("/managed-things/{id}"), json!({})).await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: expected the created thing to be readable, got {} with body {:?}",
            read.status, read.body
        );
        for (member, written) in extra {
            assert_eq!(
                read.body.get(*member),
                Some(written),
                "case {case:?}: the read must report the {member:?} the create stored, got \
                 {:?}",
                read.body.get(*member)
            );
        }
    }
}
