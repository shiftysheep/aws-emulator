// SPDX-License-Identifier: CC0-1.0

//! End-to-end coverage of WHERE this service states a constraint one of a COLLECTION's
//! members broke, and WHAT it states there.
//!
//! The rule under test: a constraint broken by the elements of a list, the values of a map or
//! the keys of a map is stated ONCE at the collection member itself — the dotted wire path of
//! the member the request carried, never a 1-based position or a caller's key appended to it —
//! and the requirement is the WHOLE constraint set that position's shape declares, bracketed
//! inside `Member must satisfy constraint: [ … ]` for a list element, `Map value must satisfy
//! constraint: [ … ]` for a map value and `Map keys must satisfy constraint: [ … ]` for a map
//! key. So one offending collection is ONE validation error however many of its entries broke
//! the rule and however many of the set's clauses each of them broke, and a client reading the
//! bracketed list is told everything an entry has to satisfy rather than the one bound it
//! happened to miss.
//!
//! The constraint sets are the model's: `Attributes` is a map of `KeyAttributeName`
//! (`@pattern ^[a-zA-Z]{1,50}$`) to `KeyAttributeValue` (`@length 1..1024`,
//! `@pattern ^[ -~]*[!-~]+[ -~]*$`), `TagKeyList` a list of `TagKey` (`@length 1..128`) and
//! `MetricSourceTypes` a list of the enumerated `MetricSourceType`
//! (`smithy_query(query="shape", shape="Attributes,KeyAttributeName,KeyAttributeValue,\
//! TagKeyList,TagKey,MetricSourceTypes")`).
//!
//! The rows span the collection KINDS (list element, map value, map key), the constraint each
//! value broke (a length ceiling, a length floor, an expression, an enumerated set), the
//! NUMBER of offending entries (one, two, two in different collections), the POSITION of the
//! offending entry (first, later) and the DEPTH of the member (an operation's own member, one
//! nested three structures down) — and the operations they are driven through include ones the
//! issue did not cite (`ListEntityEvents`, `ListServiceLevelObjectives`' enumerated filter).
//!
//! The last two tests cover the OTHER rule about an attribute name, which the same seam
//! answers right after the grammar: a name the grammar admits that is no attribute of the
//! entity model at all addresses no object, and is refused — by the reads that take the map as
//! the entity to report on — with the sentence naming that attribute.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::period_ordering_refusal::{call, router};

/// A period that runs forwards, for the reads that require one: the refusals under test are
/// about the collections a request carries, not about its window.
const WINDOW: &str = "StartTime=1788650000&EndTime=1788660000";

/// The whole constraint set a `KeyAttributeValue` has to satisfy, in the order a clause states
/// it: the `@length` ceiling, its floor, then the expression — with the expression quoted as
/// this service quotes one, without the anchors the model writes around it.
const KEY_ATTRIBUTE_VALUE_SET: &str = "Member must have length less than or equal to 1024, \
     Member must have length greater than or equal to 1, \
     Member must satisfy regular expression pattern: [ -~]*[!-~]+[ -~]*";

/// The whole constraint set a `TagKey` has to satisfy, in that same order.
const TAG_KEY_SET: &str = "Member must have length less than or equal to 128, \
     Member must have length greater than or equal to 1";

/// The whole constraint set a `KeyAttributeName` has to satisfy: the one expression the key
/// shape declares.
const KEY_ATTRIBUTE_NAME_SET: &str = "Member must satisfy regular expression pattern: \
     [a-zA-Z]{1,50}";

/// The message a refusal about one collection member carries: AWS's envelope over the one
/// clause, which names the member and the bracketed set and states no value at all.
fn one_error(member: &str, position: &str, set: &str) -> String {
    format!(
        "1 validation error detected: Value at '{member}' failed to satisfy constraint: \
         {position} must satisfy constraint: [{set}]"
    )
}

/// How a clause names the position inside a LIST whose elements broke a constraint.
const ELEMENT: &str = "Member";

/// How a clause names the VALUES of a map.
const MAP_VALUE: &str = "Map value";

/// How a clause names the KEYS of a map.
const MAP_KEYS: &str = "Map keys";

/// A value longer than the `KeyAttributeValue` ceiling by one character.
fn over_long_value() -> String {
    "v".repeat(1025)
}

/// A tag key longer than the `TagKey` ceiling by one character.
fn over_long_tag_key() -> String {
    "k".repeat(129)
}

/// An attribute map built from `entries`, so a row can name a key or a value the `json!`
/// macro cannot spell as a literal — a name past the grammar's length, a value past the value
/// shape's ceiling.
fn attributes(entries: &[(&str, &str)]) -> Value {
    let mut map = serde_json::Map::new();
    for (key, value) in entries {
        map.insert((*key).to_string(), Value::String((*value).to_string()));
    }
    Value::Object(map)
}

/// The key attributes of one Application Signals service entity, which identify it completely.
fn service_entity() -> Value {
    attributes(&[
        ("Type", "Service"),
        ("Name", "checkout"),
        ("Environment", "prod"),
    ])
}

/// One request and the message it must be refused with.
struct Case {
    case: &'static str,
    method: &'static str,
    uri: String,
    body: Option<Value>,
    message: String,
}

/// Drive every row and assert the refusal: HTTP 400, the `ValidationException` errortype and
/// the exact message.
async fn refuses(router: &MultiServiceRouter, cases: Vec<Case>) {
    for refused in cases {
        let (status, answer) = call(
            router,
            refused.method,
            &refused.uri,
            refused.body.clone(),
        )
        .await;
        let case = refused.case;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with {answer:?}"
        );
        assert_eq!(
            answer["message"].as_str(),
            Some(refused.message.as_str()),
            "case {case:?}: expected {:?}, got {:?}",
            refused.message,
            answer["message"]
        );
    }
}

/// An `UntagResource` request whose `TagKeys` carries `keys`.
fn untag(keys: Vec<String>) -> Option<Value> {
    Some(json!({
        "ResourceArn": "arn:aws:application-signals:eu-west-2:123456789012:slo/checkout-latency",
        "TagKeys": keys,
    }))
}

/// A constraint one of a LIST's elements broke is stated at the list member, with the element
/// shape's whole set — whichever bound the element missed, wherever in the list it sat, and
/// however many elements missed one.
#[tokio::test]
async fn a_list_element_constraint_is_stated_at_the_list_member() {
    let expected = one_error("tagKeys", ELEMENT, TAG_KEY_SET);
    let cases = vec![
        Case {
            case: "the only key is over the ceiling",
            method: "POST",
            uri: "/untag-resource".to_string(),
            body: untag(vec![over_long_tag_key()]),
            message: expected.clone(),
        },
        Case {
            case: "a later key is over the ceiling",
            method: "POST",
            uri: "/untag-resource".to_string(),
            body: untag(vec![
                "team".to_string(),
                "env".to_string(),
                over_long_tag_key(),
            ]),
            message: expected.clone(),
        },
        Case {
            case: "a key is under the floor",
            method: "POST",
            uri: "/untag-resource".to_string(),
            body: untag(vec![String::new()]),
            message: expected.clone(),
        },
        Case {
            case: "two keys break the two different bounds",
            method: "POST",
            uri: "/untag-resource".to_string(),
            body: untag(vec![over_long_tag_key(), String::new()]),
            message: expected.clone(),
        },
    ];

    refuses(&router(), cases).await;
}

/// A value outside an ENUMERATED element shape's set is stated the same way, at the list
/// member: a collection of a type rather than of a bounded string, which the issue did not
/// cite.
#[tokio::test]
async fn an_enumerated_list_element_is_stated_at_the_list_member() {
    let router = router();
    let (status, answer) = call(
        &router,
        "POST",
        "/slos",
        Some(json!({ "MetricSourceTypes": ["ServiceOperation", "NotAMetricSource"] })),
    )
    .await;
    assert_eq!(
        status, 400,
        "expected HTTP 400, got {status} with {answer:?}"
    );
    let message = answer["message"].as_str().unwrap_or_default();
    assert!(
        message.starts_with("1 validation error detected: Value at 'metricSourceTypes' failed to \
             satisfy constraint: Member must satisfy constraint: [Member must satisfy enum value \
             set: ["),
        "expected the set stated at the list member, got {message:?}"
    );
}

/// A constraint one of a MAP's values broke is stated at the map member, with the value
/// shape's whole set — at the member's own dotted path however deeply the map is nested, and
/// never with the offending entry's key appended.
#[tokio::test]
async fn a_map_value_constraint_is_stated_at_the_map_member() {
    let long = over_long_value();
    let cases = vec![
        Case {
            case: "GetService: a key attribute value over the ceiling",
            method: "POST",
            uri: format!("/service?{WINDOW}"),
            body: Some(json!({
                "KeyAttributes": attributes(&[
                    ("Type", "Service"),
                    ("Name", &long),
                    ("Environment", "prod"),
                ])
            })),
            message: one_error("keyAttributes", MAP_VALUE, KEY_ATTRIBUTE_VALUE_SET),
        },
        Case {
            case: "GetService: a key attribute value under the floor",
            method: "POST",
            uri: format!("/service?{WINDOW}"),
            body: Some(json!({
                "KeyAttributes": attributes(&[
                    ("Type", "Service"),
                    ("Name", ""),
                    ("Environment", "prod"),
                ])
            })),
            message: one_error("keyAttributes", MAP_VALUE, KEY_ATTRIBUTE_VALUE_SET),
        },
        Case {
            case: "GetService: a key attribute value outside the expression",
            method: "POST",
            uri: format!("/service?{WINDOW}"),
            body: Some(json!({
                "KeyAttributes": attributes(&[
                    ("Type", "Service"),
                    ("Name", "  "),
                    ("Environment", "prod"),
                ])
            })),
            message: one_error("keyAttributes", MAP_VALUE, KEY_ATTRIBUTE_VALUE_SET),
        },
        Case {
            case: "ListEntityEvents: an entity attribute value over the ceiling",
            method: "POST",
            uri: "/events".to_string(),
            body: Some(json!({
                "Entity": attributes(&[
                    ("Type", "Service"),
                    ("Name", &long),
                    ("Environment", "prod"),
                ]),
                "StartTime": 1_788_650_000.0,
                "EndTime": 1_788_660_000.0,
            })),
            message: one_error("entity", MAP_VALUE, KEY_ATTRIBUTE_VALUE_SET),
        },
        Case {
            case: "ListServiceLevelObjectives: a metric source attribute over the ceiling",
            method: "POST",
            uri: "/slos".to_string(),
            body: Some(json!({
                "MetricSource": {
                    "MetricSourceKeyAttributes": attributes(&[
                        ("Type", "Service"),
                        ("Name", "checkout"),
                    ]),
                    "MetricSourceAttributes": attributes(&[("Detail", &long)]),
                }
            })),
            message: one_error(
                "metricSource.metricSourceAttributes",
                MAP_VALUE,
                KEY_ATTRIBUTE_VALUE_SET,
            ),
        },
        Case {
            case: "CreateServiceLevelObjective: a dependency attribute over the ceiling",
            method: "POST",
            uri: "/slo".to_string(),
            body: Some(json!({
                "Name": "checkout-latency",
                "SliConfig": {
                    "SliMetricConfig": {
                        "KeyAttributes": service_entity(),
                        "DependencyConfig": {
                            "DependencyKeyAttributes": attributes(&[
                                ("Type", "Service"),
                                ("Name", &long),
                            ]),
                            "DependencyOperationName": "GET /orders",
                        },
                    }
                },
            })),
            message: one_error(
                "sliConfig.sliMetricConfig.dependencyConfig.dependencyKeyAttributes",
                MAP_VALUE,
                KEY_ATTRIBUTE_VALUE_SET,
            ),
        },
    ];

    refuses(&router(), cases).await;
}

/// A key the key shape's own grammar does not admit is stated at the map member too, with that
/// shape's whole set — the rule the framework's walk applies to no map, because it reads a key
/// as a path segment rather than as a value of its own.
///
/// The rows differ along what makes the name inadmissible (a digit, a punctuation character,
/// a name past the expression's own length), along how many keys of one map break it, and
/// along the map: an operation's own member, the entity member of a read the issue did not
/// cite, and a map nested three structures down inside an SLO write.
#[tokio::test]
async fn a_map_key_outside_its_grammar_is_stated_at_the_map_member() {
    let fifty_one = "k".repeat(51);
    let cases = vec![
        Case {
            case: "GetService: an attribute name carrying a digit",
            method: "POST",
            uri: format!("/service?{WINDOW}"),
            body: Some(json!({
                "KeyAttributes": attributes(&[
                    ("Type", "Service"),
                    ("Name1", "checkout"),
                    ("Environment", "prod"),
                ])
            })),
            message: one_error("keyAttributes", MAP_KEYS, KEY_ATTRIBUTE_NAME_SET),
        },
        Case {
            case: "GetService: an attribute name carrying a hyphen",
            method: "POST",
            uri: format!("/service?{WINDOW}"),
            body: Some(json!({
                "KeyAttributes": attributes(&[
                    ("Type", "Service"),
                    ("Service-Name", "checkout"),
                    ("Environment", "prod"),
                ])
            })),
            message: one_error("keyAttributes", MAP_KEYS, KEY_ATTRIBUTE_NAME_SET),
        },
        Case {
            case: "GetService: an attribute name one character past the expression",
            method: "POST",
            uri: format!("/service?{WINDOW}"),
            body: Some(json!({
                "KeyAttributes": attributes(&[("Type", "Service"), (&fifty_one, "checkout")])
            })),
            message: one_error("keyAttributes", MAP_KEYS, KEY_ATTRIBUTE_NAME_SET),
        },
        Case {
            case: "GetService: two inadmissible names in one map are one error",
            method: "POST",
            uri: format!("/service?{WINDOW}"),
            body: Some(json!({
                "KeyAttributes": attributes(&[
                    ("Type", "Service"),
                    ("Name1", "checkout"),
                    ("env-ironment", "prod"),
                ])
            })),
            message: one_error("keyAttributes", MAP_KEYS, KEY_ATTRIBUTE_NAME_SET),
        },
        Case {
            case: "GetService: the grammar is answered before the identity rule",
            method: "POST",
            uri: format!("/service?{WINDOW}"),
            body: Some(json!({
                "KeyAttributes": attributes(&[("Type", "Service"), ("Name1", "checkout")])
            })),
            message: one_error("keyAttributes", MAP_KEYS, KEY_ATTRIBUTE_NAME_SET),
        },
        Case {
            case: "ListEntityEvents: an inadmissible entity attribute name",
            method: "POST",
            uri: "/events".to_string(),
            body: Some(json!({
                "Entity": attributes(&[("Type", "Service"), ("Name1", "checkout")]),
                "StartTime": 1_788_650_000.0,
                "EndTime": 1_788_660_000.0,
            })),
            message: one_error("entity", MAP_KEYS, KEY_ATTRIBUTE_NAME_SET),
        },
        Case {
            case: "ListServiceLevelObjectives: an inadmissible filter attribute name",
            method: "POST",
            uri: "/slos".to_string(),
            body: Some(json!({
                "KeyAttributes": attributes(&[("Type", "Service"), ("Name_1", "checkout")])
            })),
            message: one_error("keyAttributes", MAP_KEYS, KEY_ATTRIBUTE_NAME_SET),
        },
        Case {
            case: "CreateServiceLevelObjective: an inadmissible dependency attribute name",
            method: "POST",
            uri: "/slo".to_string(),
            body: Some(json!({
                "Name": "checkout-latency",
                "SliConfig": {
                    "SliMetricConfig": {
                        "KeyAttributes": service_entity(),
                        "DependencyConfig": {
                            "DependencyKeyAttributes": attributes(&[
                                ("Type", "Service"),
                                ("Name 1", "orders"),
                            ]),
                            "DependencyOperationName": "GET /orders",
                        },
                    }
                },
            })),
            message: one_error(
                "sliConfig.sliMetricConfig.dependencyConfig.dependencyKeyAttributes",
                MAP_KEYS,
                KEY_ATTRIBUTE_NAME_SET,
            ),
        },
    ];

    refuses(&router(), cases).await;
}

/// A well-spelled name that names no attribute of the entity model is refused, by the read
/// that takes the map as the ENTITY TO REPORT ON, with the sentence naming that attribute —
/// the rule that is answered after the grammar and before the rule about which entries the map
/// has to carry.
///
/// The rows differ along why the name is not an attribute (a word of the caller's own, a
/// documented attribute in another case, a name at the longest the grammar admits), along how
/// many of a map's names are not attributes, and along the read.
#[tokio::test]
async fn a_name_outside_the_entity_attributes_is_refused_as_no_identifier() {
    // The documented attribute names, from `smithy_query(query="doc",
    // shape="GetServiceInput", member="KeyAttributes")` ("It can include the following
    // fields": Type, ResourceType, Name, Identifier, Environment) and
    // `smithy_query(query="doc", shape="ListEntityEventsInput", member="Entity")`
    // (AwsAccountId) — a name outside that set addresses no object of the entity model, and a
    // spelling is an attribute only in the case the doc writes it in.
    let fifty = "k".repeat(50);
    let cases = vec![
        Case {
            case: "GetService: a word of the caller's own",
            method: "POST",
            uri: format!("/service?{WINDOW}"),
            body: Some(json!({ "KeyAttributes": attributes(&[("Colour", "blue")]) })),
            message: not_an_identifier("Colour"),
        },
        Case {
            case: "GetService: the type attribute spelled in lower case",
            method: "POST",
            uri: format!("/service?{WINDOW}"),
            body: Some(json!({
                "KeyAttributes": attributes(&[
                    ("type", "Service"),
                    ("Name", "checkout"),
                    ("Environment", "prod"),
                ])
            })),
            message: not_an_identifier("type"),
        },
        Case {
            case: "GetService: an applicable attribute spelled in lower case",
            method: "POST",
            uri: format!("/service?{WINDOW}"),
            body: Some(json!({
                "KeyAttributes": attributes(&[
                    ("Type", "Service"),
                    ("name", "checkout"),
                    ("Environment", "prod"),
                ])
            })),
            message: not_an_identifier("name"),
        },
        Case {
            case: "GetService: the longest name the grammar admits is still no attribute",
            method: "POST",
            uri: format!("/service?{WINDOW}"),
            body: Some(json!({
                "KeyAttributes": attributes(&[
                    ("Type", "Service"),
                    ("Name", "checkout"),
                    ("Environment", "prod"),
                    (&fifty, "spelled in letters only"),
                ])
            })),
            message: not_an_identifier(&fifty),
        },
        Case {
            case: "GetService: two names outside the set are answered by one of them",
            method: "POST",
            uri: format!("/service?{WINDOW}"),
            body: Some(json!({
                "KeyAttributes": attributes(&[
                    ("Type", "Service"),
                    ("Colour", "blue"),
                    ("Shape", "round"),
                ])
            })),
            message: not_an_identifier("Colour"),
        },
        Case {
            case: "ListServiceDependencies: the same name, a read the issue did not cite",
            method: "POST",
            uri: format!("/service-dependencies?{WINDOW}"),
            body: Some(json!({ "KeyAttributes": attributes(&[("Colour", "blue")]) })),
            message: not_an_identifier("Colour"),
        },
        Case {
            case: "ListEntityEvents: the same name in the entity it reports on",
            method: "POST",
            uri: "/events".to_string(),
            body: Some(json!({
                "Entity": attributes(&[("Type", "Service"), ("Colour", "blue")]),
                "StartTime": 1_788_650_000.0,
                "EndTime": 1_788_660_000.0,
            })),
            message: not_an_identifier("Colour"),
        },
    ];

    refuses(&router(), cases).await;
}

/// The whole message a name outside the entity model's attributes earns: the sentence naming
/// that attribute, with no envelope, no member path and no count.
fn not_an_identifier(name: &str) -> String {
    format!("Attribute {name} is not a valid identifier")
}

/// Every documented attribute name is admitted, and a map built only from them is answered by
/// the rules about its ENTRIES: the account an entity map may state its account in is one of
/// them, and a map short of an applicable attribute still earns the identity rule.
///
/// That second half is what makes the order above a rule rather than a short circuit: the name
/// rules are answered first, and the identity rule still answers every map they admit.
#[tokio::test]
async fn the_documented_attribute_names_are_admitted() {
    let router = router();
    // Each documented name in a map its own `Type` makes applicable, so no row is refused for
    // an attribute it does not carry: the service identity, then the resource identity, each
    // with the account entry beside it.
    let admitted = [
        (
            "a service identity with the account entry",
            attributes(&[
                ("Type", "Service"),
                ("Name", "checkout"),
                ("Environment", "prod"),
                ("AwsAccountId", "123456789012"),
            ]),
        ),
        (
            "a resource identity",
            attributes(&[
                ("Type", "AWS::Resource"),
                ("ResourceType", "AWS::Logs::LogGroup"),
                ("Identifier", "app-logs"),
                ("Environment", "prod"),
            ]),
        ),
    ];
    for (case, key_attributes) in admitted {
        let (status, answer) = call(
            &router,
            "POST",
            &format!("/service?{WINDOW}"),
            Some(json!({ "KeyAttributes": key_attributes })),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the documented attribute names to be served, \
             got {status} with {answer:?}"
        );
    }

    // Admissible names that do not identify an entity: the ENTRY rule answers, naming the
    // attribute the identity is missing rather than a name or the grammar.
    let (status, answer) = call(
        &router,
        "POST",
        &format!("/service?{WINDOW}"),
        Some(json!({
            "KeyAttributes": attributes(&[("Type", "Service"), ("Name", "checkout")])
        })),
    )
    .await;
    assert_eq!(
        status, 400,
        "expected the identity refusal, got {status} with {answer:?}"
    );
    let message = answer["message"].as_str().unwrap_or_default();
    assert_eq!(
        message,
        "1 validation error detected: Value at 'keyAttributes' failed to satisfy constraint: \
         Member must contain the entity identity attribute 'Environment'",
        "expected the identity refusal, got {message:?}"
    );
}
