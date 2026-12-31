// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the caller's AGENT PREFERENCES and for the entitlement the one
//! preference they publish decides.
//!
//! The rules pinned here, each over a TABLE of inputs rather than one request:
//!
//! 1. `PutAgentPreferences` records the state each supplied update asks for and
//!    `GetAgentPreferences` reads it back: the read reports one entry per `PreferenceKey` the
//!    model publishes, each carrying the `PreferenceStatus` of the last successful write, and
//!    a key no write has named reports `DISABLED`.
//! 2. An operation of the ORGANIZATIONAL surface decides the caller's entitlement to the
//!    organization BEFORE it resolves anything: the organization itself is AWS Organizations'
//!    record, read from that service over the in-process callback, and while the caller's AWS
//!    Organizations integration is not enabled a data read is refused
//!    `403 AccessDeniedException` naming the organization the call was judged against — the
//!    one the account belongs to, or the one this surface infers from the caller's identity
//!    where it belongs to none — for an id that names no report, for one that names a ready
//!    report and for one that names a report still materialising alike, so the refusal
//!    discloses nothing about which report ids exist. Enabling the integration is what makes
//!    the caller entitled, and disabling it again takes the entitlement away.
//!
//! Requests go through the real `MultiServiceRouter` with both services mounted on one
//! engine, so routing, restJson1 (de)serialization, boundary constraint validation, the
//! handlers and the in-process hop to AWS Organizations all run as they do in production.
//! Nothing here waits for a span: a test that needs a transition the clock owes makes it due
//! in the store.

use serde_json::{json, Value};

use service_com_amazonaws_wellarchitected_wellarchitectedapiservicelambda::ops::types::PREFERENCE_KEY_VALUES;
use service_com_amazonaws_wellarchitected_wellarchitectedapiservicelambda::state;

use super::workload_harness::{Answer, Client};

/// `PutAgentPreferences` / `GetAgentPreferences`: `/api/v1/agent-preferences`.
const PREFERENCES_PATH: &str = "/api/v1/agent-preferences";

/// `CreateAgentOrganizationalReport`: `POST /api/v1/agent-organizational-reports`.
const REPORTS_PATH: &str = "/api/v1/agent-organizational-reports";

/// `PutAgentPreferences` over the wire, with one update per `(key, state)` pair.
async fn put_preferences(client: &Client, updates: &[(&str, &str)]) -> Answer {
    let preferences: Vec<Value> = updates
        .iter()
        .map(|(key, state)| json!({ "key": key, "state": state }))
        .collect();
    client
        .send(
            "PUT",
            PREFERENCES_PATH,
            Some(json!({ "preferences": preferences })),
        )
        .await
}

/// `GetAgentPreferences` over the wire.
async fn get_preferences(client: &Client) -> Answer {
    client.send("GET", PREFERENCES_PATH, None).await
}

/// Turn the caller's AWS Organizations integration ON over the wire, and make sure the
/// account belongs to an organization — what a test of the organizational surface does before
/// it expects that surface to serve it. Answers the organization's id, as AWS Organizations
/// minted it.
///
/// Shared with the suites that exercise that surface, so they all reach the entitlement the
/// same way a client does rather than by writing a store.
pub(crate) async fn entitle_caller(client: &Client) -> String {
    let organization_id = client.create_organization().await;
    let answer = put_preferences(
        client,
        &[(
            state::ORG_INTEGRATION_PREFERENCE,
            state::PREFERENCE_STATUS_ENABLED,
        )],
    )
    .await;
    assert_eq!(
        answer.status, 200,
        "case \"enable the organizations integration\": expected PutAgentPreferences 200, got \
         {answer:?}"
    );
    organization_id
}

/// The status the read reports for `key`.
fn reported_status(case: &str, answer: &Answer, key: &str) -> String {
    let preferences = answer
        .body
        .get("preferences")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("case {case:?}: expected a preferences list, got {answer:?}"));
    assert_eq!(
        preferences.len(),
        PREFERENCE_KEY_VALUES.len(),
        "case {case:?}: the read reports the caller's COMPLETE set, got {answer:?}"
    );
    preferences
        .iter()
        .find(|entry| entry.get("key").and_then(Value::as_str) == Some(key))
        .and_then(|entry| entry.get("status").and_then(Value::as_str))
        .unwrap_or_else(|| panic!("case {case:?}: expected an entry for {key}, got {answer:?}"))
        .to_string()
}

/// Rule 1: what a write asks for is what the read reports, and a preference nothing has
/// written reports `DISABLED`.
///
/// The rows differ along what the rule generalises over: the state asked for, whether it
/// differs from the one in force, and whether the preference had been written before.
#[tokio::test]
async fn a_preference_reports_the_state_the_last_write_asked_for() {
    let client = Client::new();

    // Before any write: every published key is reported, each in the state an account that
    // has opted into nothing is in.
    let read = get_preferences(&client).await;
    assert_eq!(
        read.status, 200,
        "case \"before any write\": expected GetAgentPreferences 200, got {read:?}"
    );
    for key in PREFERENCE_KEY_VALUES {
        assert_eq!(
            reported_status("before any write", &read, key),
            state::PREFERENCE_STATUS_DISABLED,
            "case \"before any write\": a preference nothing has written is not on, got {read:?}"
        );
    }

    // The states a write may ask for are exactly `PreferenceState`'s values
    // (`smithy_query(query="shape", shape="PreferenceState")`); each is asked for in turn,
    // including the one already in force.
    for (case, asked) in [
        ("enable", state::PREFERENCE_STATUS_ENABLED),
        ("enable again", state::PREFERENCE_STATUS_ENABLED),
        ("disable", state::PREFERENCE_STATUS_DISABLED),
        ("enable once more", state::PREFERENCE_STATUS_ENABLED),
    ] {
        let written = put_preferences(&client, &[(state::ORG_INTEGRATION_PREFERENCE, asked)]).await;
        assert_eq!(
            written.status, 200,
            "case {case:?}: expected PutAgentPreferences 200, got {written:?}"
        );
        assert_eq!(
            written.body.as_object().map(serde_json::Map::len),
            Some(0),
            "case {case:?}: the write answers an empty response, got {written:?}"
        );
        let read = get_preferences(&client).await;
        assert_eq!(
            reported_status(case, &read, state::ORG_INTEGRATION_PREFERENCE),
            asked,
            "case {case:?}: expected the state the write asked for, got {read:?}"
        );
    }

    // A read changes nothing a later caller sees: two reads answer the same set.
    let first = get_preferences(&client).await;
    let second = get_preferences(&client).await;
    assert_eq!(
        first.body.get("preferences"),
        second.body.get("preferences"),
        "case \"two reads\": a read leaves the preferences as they stood, got {second:?}"
    );
}

/// Rule 2: the organizational surface decides the caller's entitlement to the organization
/// before it resolves the report the request names.
///
/// The rows differ along what the rule generalises over: whether the id names no report, a
/// report the clock has made ready, or a report still walking the pipeline — the three
/// answers that differ once the caller IS entitled, and the one answer it gets while it is
/// not — and along which half of the entitlement is missing (no organization at all, then an
/// organization whose integration is off).
#[tokio::test]
async fn the_organizational_surface_refuses_a_caller_outside_the_organization() {
    let client = Client::new();

    // Two reports, created before the caller is entitled: the create records them, so the
    // ids below name a report that exists and one that does not.
    let ready = created_report(&client, "a ready report").await;
    make_ready(&client, &ready);
    let materialising = created_report(&client, "a report still materialising").await;
    let absent = "0140c998-d495-4e63-8b16-6aedee07c22a";

    // An account that belongs to NO organization is entitled to none, and the refusal names
    // the organization this surface infers from the caller's identity, AWS Organizations
    // holding no record of one to read. What the refusal has to name is an organization
    // IDENTIFIER — the form AWS Organizations publishes one in, `o-` and ten characters of
    // `[a-z0-9]` (`OrganizationId`'s `^o-[a-z0-9]{10,32}$`) — rather than the account number
    // behind that prefix, which is a value of another namespace entirely.
    let standalone = get_report_data(&client, &ready).await;
    assert_eq!(
        (standalone.status, standalone.error_code.as_str()),
        (403, "AccessDeniedException"),
        "case \"an account in no organization\": expected the access denial, got {standalone:?}"
    );
    let message = standalone
        .body
        .get("Message")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let inferred = message
        .strip_prefix("Caller is not authorized for organization ")
        .unwrap_or_default()
        .to_string();
    let suffix = inferred.strip_prefix("o-").unwrap_or_default();
    assert!(
        suffix.len() == 10
            && suffix
                .chars()
                .all(|character| character.is_ascii_lowercase() || character.is_ascii_digit()),
        "case \"an account in no organization\": the refusal must name an organization \
         identifier in the published form, got {standalone:?}"
    );
    assert_ne!(
        suffix,
        engine::emulator_account_id(),
        "case \"an account in no organization\": an organization identifier is not the account \
         number behind the 'o-' prefix, got {standalone:?}"
    );

    // An organization the caller IS in, with the integration still off: the refusal names
    // that organization, whatever the id it is asked about resolves to.
    let organization = client.create_organization().await;
    let denial = format!("Caller is not authorized for organization {organization}");
    for (case, report_id) in [
        ("an id no create minted", absent),
        ("an id naming a ready report", ready.as_str()),
        ("an id naming a report still materialising", &materialising),
    ] {
        let answer = get_report_data(&client, report_id).await;
        assert_eq!(
            answer.status, 403,
            "case {case:?}: expected 403 while the integration is off, got {answer:?}"
        );
        assert_eq!(
            answer.error_code, "AccessDeniedException",
            "case {case:?}: expected the modelled access denial, got {answer:?}"
        );
        assert_eq!(
            answer.body.get("Message").and_then(Value::as_str),
            Some(denial.as_str()),
            "case {case:?}: the refusal names the organization and nothing else, got {answer:?}"
        );
        assert!(
            answer.body.get("downloadUrl").is_none(),
            "case {case:?}: a refusal hands out no address, got {answer:?}"
        );
    }

    // Enabled: the same three ids now answer what each deserves — the ready report its
    // address, the absent id the modelled not-found, the materialising report the refusal
    // naming the state it is in.
    let entitled = entitle_caller(&client).await;
    assert_eq!(
        entitled, organization,
        "case \"the organization under test\": Organizations holds one organization, got \
         {entitled:?} beside {organization:?}"
    );
    let served = get_report_data(&client, &ready).await;
    assert_eq!(
        served.status, 200,
        "case \"a ready report, entitled\": expected the data to be served, got {served:?}"
    );
    let missing = get_report_data(&client, absent).await;
    assert_eq!(
        (missing.status, missing.error_code.as_str()),
        (404, "ResourceNotFoundException"),
        "case \"an id no create minted, entitled\": expected the modelled not-found, got \
         {missing:?}"
    );
    let early = get_report_data(&client, &materialising).await;
    assert_eq!(
        (early.status, early.error_code.as_str()),
        (400, "ValidationException"),
        "case \"a report still materialising, entitled\": expected the state refusal, got \
         {early:?}"
    );

    // Disabled again: the entitlement goes with the integration, so the ready report is
    // refused exactly as it was before it was ever enabled.
    let written = put_preferences(
        &client,
        &[(
            state::ORG_INTEGRATION_PREFERENCE,
            state::PREFERENCE_STATUS_DISABLED,
        )],
    )
    .await;
    assert_eq!(
        written.status, 200,
        "case \"disable the integration\": expected PutAgentPreferences 200, got {written:?}"
    );
    let refused = get_report_data(&client, &ready).await;
    assert_eq!(
        (refused.status, refused.error_code.as_str()),
        (403, "AccessDeniedException"),
        "case \"a ready report, no longer entitled\": expected the access denial, got {refused:?}"
    );
}

/// `GetAgentOrganizationalReportData` over the wire, in a format every published encoding
/// set admits.
async fn get_report_data(client: &Client, report_id: &str) -> Answer {
    client
        .send(
            "GET",
            &format!("{REPORTS_PATH}/{report_id}/data?format=CSV"),
            None,
        )
        .await
}

/// The `reportId` a successful create answered with.
async fn created_report(client: &Client, case: &str) -> String {
    let answer = client.send("POST", REPORTS_PATH, Some(json!({}))).await;
    assert_eq!(
        answer.status, 202,
        "case {case:?}: expected CreateAgentOrganizationalReport 202, got {answer:?}"
    );
    answer
        .body
        .get("reportId")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: expected a reportId, got {answer:?}"))
        .to_string()
}

/// Make the materialisation of `report_id` DUE, as the clock does once this service's
/// materialisation span has passed, by backdating the create instant its state is derived
/// from. Nothing waits for the span, so no outcome depends on how fast the host runs.
fn make_ready(client: &Client, report_id: &str) {
    let state_handle = client.store();
    let mut store = state_handle.lock();
    let record = store
        .organizational_reports
        .get_mut(report_id)
        .expect("the report under test must be stored");
    record.created_at -= state::ORGANIZATIONAL_REPORT_MATERIALISATION;
}
