// SPDX-License-Identifier: CC0-1.0

//! A filter carrying a tagged union selects on the member the value arrived in AS WELL AS
//! the value that member carries, and every reader of that union inside one request reads
//! the same projection of it.
//!
//! RULE under test: a `Provider` and an `AttachPoint` are each identified by the pair
//! (member, value) — `Provider` models `cloudServiceProvider` and `lastMileProvider`,
//! `AttachPoint` models `directConnectGateway` and `arn`
//! (`smithy_query(query="shape",shape="Provider,AttachPoint")`) — so a filtered listing
//! returns a record exactly when BOTH halves of that pair agree, the refusal about a
//! value the member cannot hold names that same member, and the scope a page cursor is
//! issued under distinguishes that same pair. One projection of the union answers all
//! three, so no reader of it can tell two values apart that another reader cannot.
//!
//! This is the shared path both former copies of the comparison reach: the `provider`
//! filter of `ListConnections` and of `ListEnvironments`, and the `attachPoint` filter of
//! `ListConnections`.
//!
//! The rows differ along what the rule generalises over: which member the value arrived
//! in, whether the value matches, the form the value takes (a partner name, a gateway
//! identifier, a connection ARN), the operation the filter is carried on, and the reader
//! of the union that answers (the comparison, the refusal, the cursor scope).

use std::collections::BTreeSet;

use serde_json::{json, Map, Value};

use service_com_amazonaws_interconnect_interconnect::state::{
    cursor_not_issued_message, PROVIDER_NAME_MAX_LENGTH,
};

use crate::emulator::{
    available_bandwidths, code, creatable_environments, message, remote_account_for, text, Emulator,
    DEFAULT_SIGNING_REGION,
};

/// The members `Provider` models, in the order the model lists them
/// (`smithy_query(query="shape",shape="Provider")`): both target an `@length(max: 32)`
/// string with no pattern, which is why one and the same partner name can arrive in
/// either of them — the case that tells a comparison on the pair apart from one on the
/// value alone.
const PROVIDER_MEMBERS: [&str; 2] = ["cloudServiceProvider", "lastMileProvider"];

/// A well-formed `DirectConnectGatewayAttachPoint` (the 36-character UUID the member's
/// pattern spells out) that names no gateway of the account.
const UNOWNED_GATEWAY_UUID: &str = "00000000-0000-4000-8000-000000000000";

/// The gateways the attach-point rows are placed on, so two records differ in the
/// identifier their `directConnectGateway` member carries.
const GATEWAY_ROWS: [(&str, Option<i64>); 2] = [
    ("ic-member-spelling-a", None),
    ("ic-member-spelling-b", Some(64_512)),
];

/// The single-member union a listing's filter carries, as the `(member, value)` pair that
/// identifies it — read off the wire form rather than assumed, so a row cannot be keyed to
/// one member's spelling.
fn member_of(union: &Value) -> (String, String) {
    let members = union.as_object().expect("the union is sent as an object");
    assert_eq!(
        members.len(),
        1,
        "case \"union\": expected exactly one member to be set, got {union:?}"
    );
    let (member, value) = members.iter().next().expect("one member");
    (
        member.clone(),
        value.as_str().unwrap_or_default().to_string(),
    )
}

/// The `Provider` member that is NOT `member`.
fn other_provider_member(member: &str) -> &'static str {
    PROVIDER_MEMBERS
        .into_iter()
        .find(|candidate| *candidate != member)
        .expect("the union models two members")
}

/// `CreateConnection` on `environment` with `attach_point` as sent, answering the stored
/// `Connection`.
async fn create_attached(
    emulator: &Emulator,
    environment: &Value,
    bandwidth: &str,
    attach_point: &Value,
) -> Value {
    let mut request = Map::new();
    request.insert(
        "environmentId".to_string(),
        json!(text(environment, "environmentId")),
    );
    request.insert("bandwidth".to_string(), json!(bandwidth));
    request.insert("attachPoint".to_string(), attach_point.clone());
    if let Some(remote_account) = remote_account_for(environment) {
        request.insert("remoteAccount".to_string(), remote_account);
    }
    let created = emulator
        .ic_ok_in(
            DEFAULT_SIGNING_REGION,
            "CreateConnection",
            Value::Object(request),
        )
        .await;
    created["connection"].clone()
}

/// The Environment the rows are placed on, and the bandwidths it currently offers.
async fn placement(emulator: &Emulator) -> (Value, Vec<String>) {
    let catalog = emulator.environments().await;
    let environment = creatable_environments(&catalog)
        .first()
        .cloned()
        .expect("case \"catalog\": the catalog offers an environment that takes connections");
    let bandwidths = available_bandwidths(&environment);
    assert!(
        bandwidths.len() >= 3,
        "case \"catalog\": expected the environment to offer enough bandwidths for the rows, got {bandwidths:?}"
    );
    (environment, bandwidths)
}

/// The connection ids a `ListConnections` request selects, as a set.
async fn selected(emulator: &Emulator, filter: Value) -> BTreeSet<String> {
    let mut request = filter.as_object().cloned().unwrap_or_default();
    request.insert("maxResults".to_string(), json!(100));
    let listed = emulator
        .ic_ok_in(
            DEFAULT_SIGNING_REGION,
            "ListConnections",
            Value::Object(request),
        )
        .await;
    listed["connections"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|summary| text(summary, "id"))
        .collect()
}

/// RULE, the `provider` filter: a listing returns a record exactly when the filter's
/// partner name arrived in the SAME member the record's own provider did — the same name
/// in the other member selects nothing, and so does the same member carrying another
/// name. Asserted on both operations that carry this filter.
#[tokio::test]
async fn a_provider_filter_selects_on_the_member_as_well_as_the_name() {
    let emulator = Emulator::new();
    let (environment, bandwidths) = placement(&emulator).await;
    let environment_id = text(&environment, "environmentId");
    let (member, name) = member_of(&environment["provider"]);
    let other = other_provider_member(&member);
    let gateway = emulator.attach_point().await;

    // More than one record, so a narrowed listing is a selection and not a single row.
    let mut created = BTreeSet::new();
    for bandwidth in bandwidths.iter().take(2) {
        let connection = emulator
            .create_connection(&environment_id, bandwidth, &gateway, "member spelling row")
            .await;
        created.insert(text(&connection, "id"));
    }

    // The rows differ in the member the name arrives in and in the name itself, so an
    // answer keyed to either half alone fails one of them.
    let rows: Vec<(String, Value, bool)> = vec![
        (
            format!("the name in {member}, the member the records carry"),
            json!({ member.clone(): name.clone() }),
            true,
        ),
        (
            format!("the same name in {other}"),
            json!({ other: name.clone() }),
            false,
        ),
        (
            format!("{member} carrying a name nothing is placed with"),
            json!({ member.clone(): format!("{name}-elsewhere") }),
            false,
        ),
        (
            format!("{member} carrying a case variant of the name"),
            json!({ member.clone(): name.to_ascii_uppercase() }),
            false,
        ),
        (
            format!("{other} carrying a name nothing is placed with"),
            json!({ other: format!("{name}-elsewhere") }),
            false,
        ),
    ];

    for (case, provider, selects) in rows {
        let got = selected(&emulator, json!({ "provider": provider.clone() })).await;
        let want = if selects {
            created.clone()
        } else {
            BTreeSet::new()
        };
        assert_eq!(
            got, want,
            "case {case:?}: expected ListConnections to select {want:?}, got {got:?}"
        );

        // The other reader of this same comparison: the Environment catalog, narrowed by
        // the same union on the same pair.
        let catalog = emulator.environments().await;
        let expected: Vec<Value> = catalog
            .iter()
            .filter(|environment| environment["provider"] == provider)
            .cloned()
            .collect();
        let listed = emulator
            .ic_ok_in(
                DEFAULT_SIGNING_REGION,
                "ListEnvironments",
                json!({ "provider": provider }),
            )
            .await;
        let got = listed["environments"].as_array().cloned().unwrap_or_default();
        assert_eq!(
            got, expected,
            "case {case:?}: expected ListEnvironments to select {} environment(s), got {got:?}",
            expected.len()
        );
    }
}

/// RULE, the `attachPoint` filter: a listing returns a record exactly when the filter's
/// identifier arrived in the SAME member the record's own attach point did — an ARN that
/// names a connection of the account selects the record ATTACHED by that ARN and not the
/// record attached to a gateway, and an identifier nothing is attached by selects nothing
/// in either member.
#[tokio::test]
async fn an_attach_point_filter_selects_on_the_member_as_well_as_the_identifier() {
    let emulator = Emulator::new();
    let (environment, bandwidths) = placement(&emulator).await;
    let gateways = emulator.ready_gateways(&GATEWAY_ROWS).await;

    // One record per form the union takes: two attached to a gateway (differing in the
    // identifier) and one attached by the full ARN of the first, which is an attach point
    // only once it is itself providing connectivity.
    let on_first_gateway = create_attached(
        &emulator,
        &environment,
        &bandwidths[0],
        &json!({ "directConnectGateway": gateways[0] }),
    )
    .await;
    let on_second_gateway = create_attached(
        &emulator,
        &environment,
        &bandwidths[1],
        &json!({ "directConnectGateway": gateways[1] }),
    )
    .await;
    let provisioned = emulator
        .provisioned_connection(DEFAULT_SIGNING_REGION, &text(&on_first_gateway, "id"))
        .await;
    let arn = text(&provisioned, "arn");
    let on_arn = create_attached(
        &emulator,
        &environment,
        &bandwidths[2],
        &json!({ "arn": arn }),
    )
    .await;

    let rows: Vec<(String, Value, BTreeSet<String>)> = vec![
        (
            "the gateway the first record is attached to".to_string(),
            json!({ "directConnectGateway": gateways[0] }),
            BTreeSet::from([text(&on_first_gateway, "id")]),
        ),
        (
            "the gateway the second record is attached to".to_string(),
            json!({ "directConnectGateway": gateways[1] }),
            BTreeSet::from([text(&on_second_gateway, "id")]),
        ),
        (
            "the ARN the third record is attached by".to_string(),
            json!({ "arn": arn }),
            BTreeSet::from([text(&on_arn, "id")]),
        ),
        (
            "an ARN of the account nothing is attached by".to_string(),
            json!({ "arn": text(&on_second_gateway, "arn") }),
            BTreeSet::new(),
        ),
        (
            "a gateway identifier the account does not hold".to_string(),
            json!({ "directConnectGateway": UNOWNED_GATEWAY_UUID }),
            BTreeSet::new(),
        ),
    ];

    for (case, attach_point, want) in rows {
        let got = selected(&emulator, json!({ "attachPoint": attach_point })).await;
        assert_eq!(
            got, want,
            "case {case:?}: expected the attachPoint filter to select {want:?}, got {got:?}"
        );
    }
}

/// RULE, the refusal reader: a value the member it arrived in cannot hold is refused
/// naming THAT member, so the member the comparison selects on and the member the refusal
/// names are one and the same spelling. Asserted on both operations that carry this
/// filter.
#[tokio::test]
async fn a_refused_provider_value_names_the_member_it_arrived_in() {
    let emulator = Emulator::new();
    // One character past the ceiling both members' targets carry, so what is refused is
    // the length and the row is about which member the refusal names.
    let too_long = "p".repeat(PROVIDER_NAME_MAX_LENGTH + 1);

    for member in PROVIDER_MEMBERS {
        let other = other_provider_member(member);
        for operation in ["ListConnections", "ListEnvironments"] {
            let case = format!("{operation} / {member}");
            let (status, body) = emulator
                .ic_in(
                    DEFAULT_SIGNING_REGION,
                    operation,
                    json!({ "provider": { member: too_long } }),
                )
                .await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected the request's own fault to be refused, got {status} with {body:?}"
            );
            let worded = message(&body);
            assert!(
                worded.contains(&format!("provider.{member}")),
                "case {case:?}: expected the refusal to name the member the value arrived in, got {worded:?}"
            );
            assert!(
                !worded.contains(other),
                "case {case:?}: expected the refusal not to name {other:?}, got {worded:?}"
            );
        }
    }
}

/// RULE, the cursor reader: a cursor names a position in the sequence ONE filtered
/// listing walks, and the sequence a union-valued filter names is the (member, value)
/// pair — so the cursor of a listing filtered on one member is not one a listing filtered
/// on the other member issued, even when both carry the same value, while the listing
/// that issued it resumes its own walk.
#[tokio::test]
async fn a_page_cursor_is_scoped_to_the_member_the_filter_arrived_in() {
    let emulator = Emulator::new();
    let (environment, bandwidths) = placement(&emulator).await;
    let environment_id = text(&environment, "environmentId");
    let (member, name) = member_of(&environment["provider"]);
    let other = other_provider_member(&member);
    let gateway = emulator.attach_point().await;

    let mut created = BTreeSet::new();
    let mut arns = Vec::new();
    for bandwidth in bandwidths.iter().take(2) {
        let connection = emulator
            .create_connection(&environment_id, bandwidth, &gateway, "cursor scope row")
            .await;
        created.insert(text(&connection, "id"));
        arns.push(text(&connection, "arn"));
    }

    // Both unions this listing filters on, each with the value the records carry: a page
    // of one, so the listing hands back a cursor into its own sequence. The member the
    // cursor is then replayed under carries a value ITS member may hold — the same partner
    // name for the provider, a connection ARN of this account for the attach point — so
    // what the replay is refused for is the scope and not the value.
    let filters: Vec<(String, Value, Value)> = vec![
        (
            format!("provider in {member}"),
            json!({ "provider": { member.clone(): name.clone() } }),
            json!({ "provider": { other: name.clone() } }),
        ),
        (
            "attachPoint in directConnectGateway".to_string(),
            json!({ "attachPoint": { "directConnectGateway": gateway.clone() } }),
            json!({ "attachPoint": { "arn": arns[0].clone() } }),
        ),
    ];

    for (case, issuing, rescoped) in filters {
        let mut request = issuing.as_object().cloned().unwrap_or_default();
        request.insert("maxResults".to_string(), json!(1));
        let first = emulator
            .ic_ok_in(
                DEFAULT_SIGNING_REGION,
                "ListConnections",
                Value::Object(request.clone()),
            )
            .await;
        let token = first["nextToken"]
            .as_str()
            .unwrap_or_else(|| {
                panic!("case {case:?}: expected a cursor into a sequence of {} records, got {first:?}", created.len())
            })
            .to_string();

        // The listing that issued it resumes its own walk, so what is refused below is
        // the scope and not the token.
        request.insert("nextToken".to_string(), json!(token));
        let resumed = emulator
            .ic_ok_in(
                DEFAULT_SIGNING_REGION,
                "ListConnections",
                Value::Object(request),
            )
            .await;
        let walked: BTreeSet<String> = [&first, &resumed]
            .iter()
            .flat_map(|page| page["connections"].as_array().cloned().unwrap_or_default())
            .map(|summary| text(&summary, "id"))
            .collect();
        assert_eq!(
            walked, created,
            "case {case:?}: expected the issuing listing to walk its own sequence, got {walked:?}"
        );

        let mut request = rescoped.as_object().cloned().unwrap_or_default();
        request.insert("maxResults".to_string(), json!(1));
        request.insert("nextToken".to_string(), json!(token));
        let (status, body) = emulator
            .ic_in(
                DEFAULT_SIGNING_REGION,
                "ListConnections",
                Value::Object(request),
            )
            .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected a cursor of another member's sequence to be refused, got {status} with {body:?}"
        );
        assert!(
            code(&body).contains("InterconnectValidationException"),
            "case {case:?}: expected the cursor refusal class, got {:?}",
            code(&body)
        );
        assert_eq!(
            message(&body),
            cursor_not_issued_message("ListConnections"),
            "case {case:?}: expected the shared cursor wording, got {:?}",
            message(&body)
        );
    }
}
