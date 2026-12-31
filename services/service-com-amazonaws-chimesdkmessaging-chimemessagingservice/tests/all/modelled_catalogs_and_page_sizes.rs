// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHO admits the two constraints this model declares on this service's
//! scalar members: the `@enum` catalog of an enumerated member, and the `@range` on the
//! page-size member every paginated listing binds (`MaxResults`,
//! `smithy_query(query="shape", shape="MaxResults")`: `range 1..50`).
//!
//! RULE under test: both are admitted at the REQUEST BOUNDARY and nowhere else — a value
//! outside a modelled catalog or outside a modelled numeric range is refused before any
//! handler runs, with the framework's constraint refusal (HTTP 400 `ValidationException`,
//! `x-amzn-errortype` and `__type` naming that shape, and the
//! `N validation error detected:` envelope over the clause that names the member's wire
//! path, the value the request submitted and the requirement it broke) — and a value INSIDE
//! the declaration reaches the handler and is served. No operation states either rule a
//! second time, so no operation can word it differently from its siblings.
//!
//! Every case drives real HTTP through the production router — restJson1 both ways — and the
//! tables span what the rule generalises over: every operation of this service that carries
//! an enumerated member or a page size (fourteen enumerated members across nine operations,
//! and all eleven paginated listings), where the member is bound (a body member, a nested
//! structure's member, a list element's member, a `@httpQuery` parameter), and the way the
//! value falls outside its declaration (an unknown catalog value, the empty string, a page
//! size below the minimum, at zero, negative, and above the maximum).

use serde_json::{json, Value};

// ONE bearer-aware harness, ONE percent-encoder and ONE elastic-channel creator per test
// binary: the suites in this crate's single test target share
// `channel_membership.rs`'s `Emulator`/`Reply`, `channel_messaging.rs`'s `@httpLabel`
// encoder and `sub_channels.rs`'s `ElasticChannelConfiguration` rather than copying any of
// them.
use crate::channel_membership::{Emulator, APP_INSTANCE, CREATOR, MEMBER};
use crate::channel_messaging::encode;
use crate::channel_resource_refusals::error_shape;
use crate::sub_channels::{configuration, member};

/// The Lambda function a channel flow's processor names: the modelled
/// `LambdaFunctionArn` form (`smithy_query(query="shape", shape="LambdaConfiguration")`).
const PROCESSOR_LAMBDA: &str = "arn:aws:lambda:us-east-1:111122223333:function:redact";

/// The error SHAPE a boundary constraint refusal names, in the header and in the body's
/// `__type`.
const BOUNDARY_REFUSAL: &str = "ValidationException";

// The catalogs the model declares, each in the order the model declares its members in.
// A clause does NOT list them in that order: the layer in front of this service walks its own
// table of the admissible values ([`stated_catalog`]), so the order below is only the set.
// Source: `smithy_query(query="shape", shape="<the enum shape>",
// model_path="services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/\
// smithy-model/com-amazonaws-chimesdkmessaging-chimemessagingservice.json")`.
/// `ChannelMode` — `CreateChannel`'s and `UpdateChannel`'s `Mode`.
const CHANNEL_MODE: &[&str] = &["UNRESTRICTED", "RESTRICTED"];
/// `ChannelPrivacy` — `CreateChannel`'s `Privacy` and `ListChannels`' filter.
const CHANNEL_PRIVACY: &[&str] = &["PUBLIC", "PRIVATE"];
/// `ChannelMembershipType` — the membership writes' and the membership listing's `Type`.
const CHANNEL_MEMBERSHIP_TYPE: &[&str] = &["DEFAULT", "HIDDEN"];
/// `ChannelMessageType` — `SendChannelMessage`'s `Type`.
const CHANNEL_MESSAGE_TYPE: &[&str] = &["STANDARD", "CONTROL"];
/// `ChannelMessagePersistenceType` — `SendChannelMessage`'s `Persistence`.
const CHANNEL_MESSAGE_PERSISTENCE_TYPE: &[&str] = &["PERSISTENT", "NON_PERSISTENT"];
/// `SortOrder` — `ListChannelMessages`' ordering.
const SORT_ORDER: &[&str] = &["ASCENDING", "DESCENDING"];
/// `SearchFieldKey` — a `SearchChannels` field's `Key`.
const SEARCH_FIELD_KEY: &[&str] = &["MEMBERS"];
/// `SearchFieldOperator` — a `SearchChannels` field's `Operator`.
const SEARCH_FIELD_OPERATOR: &[&str] = &["EQUALS", "INCLUDES"];
/// `FallbackAction` — a channel flow processor's fallback action.
const FALLBACK_ACTION: &[&str] = &["CONTINUE", "ABORT"];
/// `InvocationType` — a processor's Lambda invocation type.
const INVOCATION_TYPE: &[&str] = &["ASYNC"];

/// `MaxResults`' modelled bounds, the same ones every paginated listing of this service
/// binds (`smithy_query(query="shape", shape="MaxResults")`: `range 1..50`).
const MAX_RESULTS_MIN: i64 = 1;
const MAX_RESULTS_MAX: i64 = 50;

/// The framework envelope over ONE clause.
fn one_violation(clause: &str) -> String {
    format!("1 validation error detected: {clause}")
}

/// The clause an `@enum` violation states: the value the request submitted, the member's
/// wire path, and the catalog the value had to be in.
///
/// The catalog is listed in the order THIS SERVICE lists a value set in — the shared home for
/// that order (`service_common::validation_message::hashed_enum_order`), which is the order
/// the layer in front of it walks its own table of the admissible values and is neither the
/// model's declaration order nor a sorted one. `validation_refusal_wording.rs` is the suite
/// that pins the order itself; here it is only how a clause reads.
fn enum_clause(submitted: &str, member: &str, catalog: &[&str]) -> String {
    format!(
        "Value '{submitted}' at '{member}' failed to satisfy constraint: Member must satisfy \
         enum value set: [{}]",
        stated_catalog(catalog).join(", ")
    )
}

/// `catalog` in the order a clause of this service lists it.
fn stated_catalog(catalog: &[&str]) -> Vec<String> {
    ::service_common::validation_message::hashed_enum_order(catalog)
        .into_iter()
        .map(str::to_string)
        .collect()
}

/// The clause a `@range` MAXIMUM violation states.
fn max_value_clause(submitted: i64, member: &str, max: i64) -> String {
    format!(
        "Value '{submitted}' at '{member}' failed to satisfy constraint: Member must have value \
         less than or equal to {max}"
    )
}

/// The clause a `@range` MINIMUM violation states.
fn min_value_clause(submitted: i64, member: &str, min: i64) -> String {
    format!(
        "Value '{submitted}' at '{member}' failed to satisfy constraint: Member must have value \
         greater than or equal to {min}"
    )
}

/// The `message` a boundary refusal carries: the framework's own `ValidationException`
/// names the member `message`, where a modelled error shape of this service names it
/// `Message`.
fn boundary_message(reply: &crate::channel_membership::Reply) -> &str {
    reply
        .body
        .get("message")
        .and_then(Value::as_str)
        .unwrap_or("<no message>")
}

/// One row of a refusal table: a request that breaks exactly one declared constraint, and
/// the clause the boundary refusal owes it.
struct Case {
    label: String,
    method: &'static str,
    uri: String,
    body: Option<Value>,
    clause: String,
}

/// Drive `case` as [`CREATOR`] and assert the boundary refusal it owes.
async fn assert_boundary_refusal(emulator: &Emulator, case: &Case) {
    let reply = emulator
        .call(CREATOR, case.method, &case.uri, case.body.as_ref())
        .await;
    let expected = one_violation(&case.clause);
    assert_eq!(
        (
            reply.status,
            error_shape(&reply),
            reply.error_code(),
            boundary_message(&reply)
        ),
        (
            400,
            BOUNDARY_REFUSAL,
            BOUNDARY_REFUSAL,
            expected.as_str()
        ),
        "case {:?}: expected HTTP 400 {BOUNDARY_REFUSAL} {expected:?}, got {} {:?}",
        case.label,
        reply.status,
        reply.body
    );
}

/// A channel flow of [`APP_INSTANCE`], created as [`CREATOR`], with one processor carrying
/// `fallback_action` and `invocation_type`.
fn processors(fallback_action: &str, invocation_type: &str) -> Value {
    json!([{
        "Name": "redactor",
        "ExecutionOrder": 1,
        "FallbackAction": fallback_action,
        "Configuration": {
            "Lambda": { "ResourceArn": PROCESSOR_LAMBDA, "InvocationType": invocation_type }
        }
    }])
}

/// Create a channel flow as [`CREATOR`] and answer its ARN.
async fn channel_flow(emulator: &Emulator, name: &str, token: &str) -> String {
    let reply = emulator
        .call(
            CREATOR,
            "POST",
            "/channel-flows",
            Some(&json!({
                "AppInstanceArn": APP_INSTANCE,
                "Name": name,
                "ClientRequestToken": token,
                "Processors": processors("ABORT", "ASYNC"),
            })),
        )
        .await;
    assert_eq!(
        reply.status, 201,
        "seeding {name:?}: CreateChannelFlow must answer 201, got {} {:?}",
        reply.status, reply.body
    );
    reply.body["ChannelFlowArn"]
        .as_str()
        .unwrap_or_else(|| panic!("seeding {name:?}: expected a ChannelFlowArn, got {:?}", reply.body))
        .to_string()
}

/// A `SearchChannels` field carrying `key` and `operator`.
fn search_fields(key: &str, operator: &str) -> Value {
    json!([{ "Key": key, "Operator": operator, "Values": [CREATOR] }])
}

/// The URI of every paginated listing of this service, each with the query its own required
/// members take, so a page size can be appended to any of them.
///
/// The eleven listings are the whole paginated surface of this model
/// (`smithy_query(query="digest")`: every operation whose `paginated` config names
/// `MaxResults` as its `pageSize`).
fn listings(channel: &str, elastic_channel: &str, flow: &str) -> Vec<(&'static str, String)> {
    let held = encode(channel);
    vec![
        (
            "ListChannels",
            format!("/channels?app-instance-arn={}", encode(APP_INSTANCE)),
        ),
        (
            "ListChannelFlows",
            format!("/channel-flows?app-instance-arn={}", encode(APP_INSTANCE)),
        ),
        ("ListChannelBans", format!("/channels/{held}/bans?")),
        (
            "ListChannelModerators",
            format!("/channels/{held}/moderators?"),
        ),
        (
            "ListChannelMemberships",
            format!("/channels/{held}/memberships?"),
        ),
        ("ListChannelMessages", format!("/channels/{held}/messages?")),
        (
            "ListSubChannels",
            format!("/channels/{}/subchannels?", encode(elastic_channel)),
        ),
        (
            "ListChannelMembershipsForAppInstanceUser",
            format!(
                "/channels?scope=app-instance-user-memberships&app-instance-user-arn={}",
                encode(CREATOR)
            ),
        ),
        (
            "ListChannelsModeratedByAppInstanceUser",
            format!(
                "/channels?scope=app-instance-user-moderated-channels&app-instance-user-arn={}",
                encode(CREATOR)
            ),
        ),
        (
            "ListChannelsAssociatedWithChannelFlow",
            format!("/channels?scope=channel-flow-associations&channel-flow-arn={}", encode(flow)),
        ),
        ("SearchChannels", "/channels?operation=search".to_string()),
    ]
}

/// Append `max-results=<size>` to a listing URI that already carries a query.
fn with_page_size(uri: &str, size: i64) -> String {
    let separator = if uri.ends_with('?') { "" } else { "&" };
    format!("{uri}{separator}max-results={size}")
}

/// RULE: a member whose value falls outside the `@enum` catalog its modelled shape declares
/// is refused at the request boundary, before the handler runs — the same HTTP 400
/// `ValidationException` envelope and the same clause whatever operation the member belongs
/// to and wherever it is bound, listing the catalog the model declares.
///
/// The rows span the enumerated members of this service's whole write and read surface: a
/// plain body member, a member of a structure nested inside a list element, a member of a
/// structure two levels down, and a `@httpQuery` parameter — against values outside the
/// catalog in two forms, an unknown token and the empty string.
#[tokio::test]
async fn a_value_outside_a_modelled_enum_catalog_is_refused_at_the_boundary() {
    let emulator = Emulator::new();
    let channel = emulator
        .channel("catalogs", "catalogs-token", "RESTRICTED", "PUBLIC")
        .await;
    let held = encode(&channel);
    let flow = channel_flow(&emulator, "catalog-flow", "catalog-flow-token").await;

    let mut cases = Vec::new();
    // Two forms of "outside the catalog": a token the catalog does not carry, and the empty
    // string, which no catalog of this model carries either.
    for submitted in ["NOT_A_VALUE", ""] {
        // A body member of a create: both of `CreateChannel`'s enumerated members.
        for (member_name, path, catalog) in [
            ("Mode", "mode", CHANNEL_MODE),
            ("Privacy", "privacy", CHANNEL_PRIVACY),
        ] {
            let mut body = json!({
                "AppInstanceArn": APP_INSTANCE,
                "Name": "catalog-case",
                "ClientRequestToken": "catalog-case-token",
            });
            body[member_name] = json!(submitted);
            cases.push(Case {
                label: format!("CreateChannel: {member_name} {submitted:?}"),
                method: "POST",
                uri: "/channels".to_string(),
                body: Some(body),
                clause: enum_clause(submitted, path, catalog),
            });
        }
        // The membership writes, one taking the member as required and one as optional.
        cases.push(Case {
            label: format!("CreateChannelMembership: Type {submitted:?}"),
            method: "POST",
            uri: format!("/channels/{held}/memberships"),
            body: Some(json!({ "MemberArn": MEMBER, "Type": submitted })),
            clause: enum_clause(submitted, "type", CHANNEL_MEMBERSHIP_TYPE),
        });
        cases.push(Case {
            label: format!("BatchCreateChannelMembership: Type {submitted:?}"),
            method: "POST",
            uri: format!("/channels/{held}/memberships?operation=batch-create"),
            body: Some(json!({ "MemberArns": [MEMBER], "Type": submitted })),
            clause: enum_clause(submitted, "type", CHANNEL_MEMBERSHIP_TYPE),
        });
        // Both of `SendChannelMessage`'s enumerated members.
        for (member_name, path, catalog) in [
            ("Type", "type", CHANNEL_MESSAGE_TYPE),
            (
                "Persistence",
                "persistence",
                CHANNEL_MESSAGE_PERSISTENCE_TYPE,
            ),
        ] {
            let mut body = json!({
                "Content": "hello",
                "Type": "STANDARD",
                "Persistence": "PERSISTENT",
                "ClientRequestToken": "message-case-token",
            });
            body[member_name] = json!(submitted);
            cases.push(Case {
                label: format!("SendChannelMessage: {member_name} {submitted:?}"),
                method: "POST",
                uri: format!("/channels/{held}/messages"),
                body: Some(body),
                clause: enum_clause(submitted, path, catalog),
            });
        }
        // A member of a structure inside a LIST element: both of a `SearchChannels` field's
        // enumerated members, whose path names the element's 1-based position.
        cases.push(Case {
            label: format!("SearchChannels: Fields[].Key {submitted:?}"),
            method: "POST",
            uri: "/channels?operation=search".to_string(),
            body: Some(json!({ "Fields": search_fields(submitted, "EQUALS") })),
            clause: enum_clause(submitted, "fields.1.member.key", SEARCH_FIELD_KEY),
        });
        cases.push(Case {
            label: format!("SearchChannels: Fields[].Operator {submitted:?}"),
            method: "POST",
            uri: "/channels?operation=search".to_string(),
            body: Some(json!({ "Fields": search_fields("MEMBERS", submitted) })),
            clause: enum_clause(submitted, "fields.1.member.operator", SEARCH_FIELD_OPERATOR),
        });
        // The two enumerated members a channel flow's processor carries — one on the
        // element's own structure, one two levels further down — on BOTH operations that
        // declare a flow's processors.
        for (operation, method, uri) in [
            ("CreateChannelFlow", "POST", "/channel-flows".to_string()),
            (
                "UpdateChannelFlow",
                "PUT",
                format!("/channel-flows/{}", encode(&flow)),
            ),
        ] {
            let seed = |processors: Value| -> Value {
                let mut body = json!({
                    "AppInstanceArn": APP_INSTANCE,
                    "Name": "processor-case",
                    "ClientRequestToken": "processor-case-token",
                });
                body["Processors"] = processors;
                body
            };
            cases.push(Case {
                label: format!("{operation}: Processors[].FallbackAction {submitted:?}"),
                method,
                uri: uri.clone(),
                body: Some(seed(processors(submitted, "ASYNC"))),
                clause: enum_clause(
                    submitted,
                    "processors.1.member.fallbackAction",
                    FALLBACK_ACTION,
                ),
            });
            cases.push(Case {
                label: format!("{operation}: Processors[].InvocationType {submitted:?}"),
                method,
                uri,
                body: Some(seed(processors("ABORT", submitted))),
                clause: enum_clause(
                    submitted,
                    "processors.1.member.configuration.lambda.invocationType",
                    INVOCATION_TYPE,
                ),
            });
        }
        // The enumerated members bound to the QUERY STRING, on three listings.
        cases.push(Case {
            label: format!("ListChannels: privacy {submitted:?}"),
            method: "GET",
            uri: format!(
                "/channels?app-instance-arn={}&privacy={}",
                encode(APP_INSTANCE),
                encode(submitted)
            ),
            body: None,
            clause: enum_clause(submitted, "privacy", CHANNEL_PRIVACY),
        });
        cases.push(Case {
            label: format!("ListChannelMemberships: type {submitted:?}"),
            method: "GET",
            uri: format!("/channels/{held}/memberships?type={}", encode(submitted)),
            body: None,
            clause: enum_clause(submitted, "type", CHANNEL_MEMBERSHIP_TYPE),
        });
        cases.push(Case {
            label: format!("ListChannelMessages: sort-order {submitted:?}"),
            method: "GET",
            uri: format!(
                "/channels/{held}/messages?sort-order={}",
                encode(submitted)
            ),
            body: None,
            clause: enum_clause(submitted, "sortOrder", SORT_ORDER),
        });
    }

    for case in &cases {
        assert_boundary_refusal(&emulator, case).await;
    }
}

/// RULE: the page size a paginated listing takes is admitted against the `@range` the model
/// declares on it, at the request boundary, so a size outside those bounds is refused there
/// — the same HTTP 400 `ValidationException` clause on every listing of this service,
/// naming the bound the value broke.
///
/// The rows span all eleven paginated listings of this service against sizes outside the
/// range from both ends: one below the minimum, zero, a negative size, one past the maximum
/// and one far past it.
#[tokio::test]
async fn a_page_size_outside_the_modelled_range_is_refused_at_the_boundary() {
    let emulator = Emulator::new();
    let channel = emulator
        .channel("page-sizes", "page-sizes-token", "RESTRICTED", "PUBLIC")
        .await;
    let elastic = crate::sub_channels::channel(
        &emulator,
        "elastic-page-sizes",
        "elastic-page-sizes-token",
        "RESTRICTED",
        "PUBLIC",
        Some(configuration(2, 2)),
    )
    .await;
    let flow = channel_flow(&emulator, "page-size-flow", "page-size-flow-token").await;

    let mut cases = Vec::new();
    for (operation, uri) in listings(&channel, &elastic, &flow) {
        for size in [MAX_RESULTS_MIN - 1, -1, MAX_RESULTS_MAX + 1, 1_000] {
            let clause = if size < MAX_RESULTS_MIN {
                min_value_clause(size, "maxResults", MAX_RESULTS_MIN)
            } else {
                max_value_clause(size, "maxResults", MAX_RESULTS_MAX)
            };
            // `SearchChannels` is the one listing that takes a body; its page size is a
            // query parameter like every other listing's.
            let body = (operation == "SearchChannels")
                .then(|| json!({ "Fields": search_fields("MEMBERS", "EQUALS") }));
            cases.push(Case {
                label: format!("{operation}: max-results {size}"),
                method: if operation == "SearchChannels" {
                    "POST"
                } else {
                    "GET"
                },
                uri: with_page_size(&uri, size),
                body,
                clause,
            });
        }
    }

    for case in &cases {
        assert_boundary_refusal(&emulator, case).await;
    }
}

/// RULE's other side: a value the model DOES declare reaches the handler and is served —
/// every value of every catalog above, and a page size at each published bound, on the same
/// operations the refusal tables drive.
#[tokio::test]
async fn a_value_inside_a_modelled_catalog_or_range_is_served() {
    let emulator = Emulator::new();
    // Two of the reads below are reserved to an app-instance ADMINISTRATOR (listing the
    // PRIVATE channels of an app instance, and the channels a flow is associated with), so
    // the caller is promoted the way Chime SDK Identity promotes one: what these cases are
    // about is the value's admission, not the role gate behind it.
    emulator.record_administrator(APP_INSTANCE, CREATOR);

    // Every `ChannelMode` × `ChannelPrivacy` pair is accepted by the create.
    let mut channels = Vec::new();
    for mode in CHANNEL_MODE {
        for privacy in CHANNEL_PRIVACY {
            let label = format!("{mode}-{privacy}");
            let reply = emulator
                .call(
                    CREATOR,
                    "POST",
                    "/channels",
                    Some(&json!({
                        "AppInstanceArn": APP_INSTANCE,
                        "Name": label,
                        "Mode": mode,
                        "Privacy": privacy,
                        "ClientRequestToken": label,
                    })),
                )
                .await;
            assert_eq!(
                reply.status, 201,
                "case Mode {mode} / Privacy {privacy}: CreateChannel must answer 201, got {} {:?}",
                reply.status, reply.body
            );
            channels.push(
                reply.body["ChannelArn"]
                    .as_str()
                    .unwrap_or_else(|| {
                        panic!("case {label}: CreateChannel must return a ChannelArn")
                    })
                    .to_string(),
            );
        }
    }
    let channel = channels
        .first()
        .cloned()
        .unwrap_or_else(|| panic!("the catalog of channel modes must not be empty"));
    let held = encode(&channel);

    // Every `ChannelMembershipType` is accepted by the membership write, one identity each.
    for (index, kind) in CHANNEL_MEMBERSHIP_TYPE.iter().enumerate() {
        let reply = emulator
            .add_member(CREATOR, &channel, &member(index), kind)
            .await;
        assert_eq!(
            reply.status, 201,
            "case Type {kind}: CreateChannelMembership must answer 201, got {} {:?}",
            reply.status, reply.body
        );
    }

    // Every `ChannelMessageType` × `ChannelMessagePersistenceType` pair is accepted by the
    // send.
    for kind in CHANNEL_MESSAGE_TYPE {
        for persistence in CHANNEL_MESSAGE_PERSISTENCE_TYPE {
            let token = format!("{kind}-{persistence}");
            let reply = emulator
                .call(
                    CREATOR,
                    "POST",
                    &format!("/channels/{held}/messages"),
                    Some(&json!({
                        "Content": "hello",
                        "Type": kind,
                        "Persistence": persistence,
                        "ClientRequestToken": token,
                    })),
                )
                .await;
            assert_eq!(
                reply.status, 201,
                "case Type {kind} / Persistence {persistence}: SendChannelMessage must answer \
                 201, got {} {:?}",
                reply.status, reply.body
            );
        }
    }

    // Every `FallbackAction` × `InvocationType` pair is accepted by the channel-flow write.
    for action in FALLBACK_ACTION {
        for invocation in INVOCATION_TYPE {
            let token = format!("flow-{action}-{invocation}");
            let reply = emulator
                .call(
                    CREATOR,
                    "POST",
                    "/channel-flows",
                    Some(&json!({
                        "AppInstanceArn": APP_INSTANCE,
                        "Name": token,
                        "ClientRequestToken": token,
                        "Processors": processors(action, invocation),
                    })),
                )
                .await;
            assert_eq!(
                reply.status, 201,
                "case FallbackAction {action} / InvocationType {invocation}: CreateChannelFlow \
                 must answer 201, got {} {:?}",
                reply.status, reply.body
            );
        }
    }

    // Every catalog value a listing filters or orders by is accepted by that listing.
    for privacy in CHANNEL_PRIVACY {
        let reply = emulator
            .call(
                CREATOR,
                "GET",
                &format!(
                    "/channels?app-instance-arn={}&privacy={privacy}",
                    encode(APP_INSTANCE)
                ),
                None,
            )
            .await;
        assert_eq!(
            reply.status, 200,
            "case privacy {privacy}: ListChannels must answer 200, got {} {:?}",
            reply.status, reply.body
        );
    }
    for kind in CHANNEL_MEMBERSHIP_TYPE {
        let reply = emulator
            .call(
                CREATOR,
                "GET",
                &format!("/channels/{held}/memberships?type={kind}"),
                None,
            )
            .await;
        assert_eq!(
            reply.status, 200,
            "case type {kind}: ListChannelMemberships must answer 200, got {} {:?}",
            reply.status, reply.body
        );
    }
    for order in SORT_ORDER {
        let reply = emulator
            .call(
                CREATOR,
                "GET",
                &format!("/channels/{held}/messages?sort-order={order}"),
                None,
            )
            .await;
        assert_eq!(
            reply.status, 200,
            "case sort-order {order}: ListChannelMessages must answer 200, got {} {:?}",
            reply.status, reply.body
        );
    }
    for key in SEARCH_FIELD_KEY {
        for operator in SEARCH_FIELD_OPERATOR {
            let reply = emulator
                .call(
                    CREATOR,
                    "POST",
                    "/channels?operation=search",
                    Some(&json!({ "Fields": search_fields(key, operator) })),
                )
                .await;
            assert_eq!(
                reply.status, 200,
                "case Key {key} / Operator {operator}: SearchChannels must answer 200, got {} {:?}",
                reply.status, reply.body
            );
        }
    }

    // Both published page-size bounds are served by every paginated listing, and so is a
    // size between them.
    let elastic = crate::sub_channels::channel(
        &emulator,
        "elastic-served",
        "elastic-served-token",
        "RESTRICTED",
        "PUBLIC",
        Some(configuration(2, 2)),
    )
    .await;
    let flow = channel_flow(&emulator, "served-flow", "served-flow-token").await;
    for (operation, uri) in listings(&channel, &elastic, &flow) {
        for size in [MAX_RESULTS_MIN, 25, MAX_RESULTS_MAX] {
            let (method, body) = if operation == "SearchChannels" {
                (
                    "POST",
                    Some(json!({ "Fields": search_fields("MEMBERS", "EQUALS") })),
                )
            } else {
                ("GET", None)
            };
            let reply = emulator
                .call(CREATOR, method, &with_page_size(&uri, size), body.as_ref())
                .await;
            assert_eq!(
                reply.status, 200,
                "case {operation} at max-results {size}: the listing must answer 200, got {} {:?}",
                reply.status, reply.body
            );
        }
    }
}
