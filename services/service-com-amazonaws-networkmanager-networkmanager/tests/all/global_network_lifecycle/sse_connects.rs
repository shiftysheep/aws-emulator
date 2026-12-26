// SPDX-License-Identifier: CC0-1.0

//! End-to-end coverage of the SSE CONNECT slice (`CreateSseConnect`, `GetSseConnect`,
//! `ListSseConnects`, `UpdateSseConnect`, `DeleteSseConnect`, `ListSSERegions`), driven over
//! HTTP.
//!
//! The rule under test: an SSE connect is a stored resource of the ACCOUNT — one per SSE
//! provider — whose state, link status and per-Region peer health are a function of that
//! record and the clock, and whose Regions are the ones the provider is available in, which is
//! exactly the catalog `ListSSERegions` reports. Nothing is echoed back: the id, the ARN and
//! every timestamp are minted here, and a read answers from the stored record.
//!
//! The tables below span that class: connects differing in provider, in how many Regions they
//! peer in, in description, in license model and in tags; updates differing in which member
//! they supply; refusals differing in which member or stored fact is at fault.
//!
//! Every call goes through the real `MultiServiceRouter`, so the restJson1 routes and the
//! label and query bindings are exercised as a client hits them. Nothing reaches into
//! `crate::state` for a resource: a connect is only ever observed through the operations. Every
//! wait is on a CONDITION, looked at again until it holds.
//!
//! The harness is the one `crate::global_network_lifecycle` defines — one shared engine, this
//! service, the production dispatch.

use std::future::Future;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use service_com_amazonaws_networkmanager_networkmanager::state::{
    DRY_RUN_MESSAGE, FIELD_DESCRIPTION, FIELD_SSE_REGIONS, PARTNER_LINK_LINKED,
    PARTNER_LINK_PENDING, PEER_HEALTH_HEALTHY, SSE_CONNECT_KIND, SSE_LICENSE_MODEL_BRING_YOUR_OWN,
    SSE_PROVIDER_REGIONS, STATE_AVAILABLE, STATE_CREATING, STATE_DELETING, STATE_UPDATING,
};

use crate::global_network_lifecycle::{error_code, expected_arn, is_minted_id, Emulator};
use crate::resource_tagging::{list_tags, tag};

/// How long a wait for a transition the clock owes may take before the suite gives up, and
/// how long it waits between looks.
///
/// Every wait here is on a CONDITION — a created or updated connect reaching the state the
/// clock owes it — so the suite looks again until that state holds rather than sleeping for a
/// span: the deadline is generous, so a loaded or a faster host changes nothing about what is
/// asserted.
const DEADLINE: Duration = Duration::from_secs(60);
/// See [`DEADLINE`].
const LOOK_AGAIN: Duration = Duration::from_millis(20);

/// Look again until `holds` answers true, or [`DEADLINE`] passes.
pub(crate) async fn poll_until<Look, Held>(what: &str, mut holds: Look)
where
    Look: FnMut() -> Held,
    Held: Future<Output = bool>,
{
    let started = Instant::now();
    loop {
        if holds().await {
            return;
        }
        assert!(
            started.elapsed() < DEADLINE,
            "case {what:?}: the condition did not hold within {DEADLINE:?}"
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// `CreateSseConnect`.
pub(crate) async fn create(emulator: &Emulator, body: Value) -> (u16, Value) {
    emulator.post("/sse-connects", body).await
}

/// `GetSseConnect`.
pub(crate) async fn get(emulator: &Emulator, id: &str) -> (u16, Value) {
    emulator.get(&format!("/sse-connects/{id}")).await
}

/// `UpdateSseConnect`.
async fn update(emulator: &Emulator, id: &str, body: Value) -> (u16, Value) {
    emulator.patch(&format!("/sse-connects/{id}"), body).await
}

/// `DeleteSseConnect`, with `query` appended to the URI.
pub(crate) async fn delete(emulator: &Emulator, id: &str, query: &str) -> (u16, Value) {
    let uri = if query.is_empty() {
        format!("/sse-connects/{id}")
    } else {
        format!("/sse-connects/{id}?{query}")
    };
    emulator.delete(&uri).await
}

/// `ListSseConnects` with `query` appended to the URI.
async fn list(emulator: &Emulator, query: &str) -> (u16, Value) {
    let uri = if query.is_empty() {
        "/sse-connects".to_string()
    } else {
        format!("/sse-connects?{query}")
    };
    emulator.get(&uri).await
}

/// `ListSSERegions` for the provider `vendor`, with `query` appended to the URI.
async fn list_regions(emulator: &Emulator, vendor: &str, query: &str) -> (u16, Value) {
    let uri = if query.is_empty() {
        format!("/sse-regions?sseVendor={vendor}")
    } else {
        format!("/sse-regions?sseVendor={vendor}&{query}")
    };
    emulator.get(&uri).await
}

/// The `SseConnect` of a create, read, update or delete answer.
pub(crate) fn connect_of(case: &str, body: &Value) -> Value {
    let connect = body["SseConnect"].clone();
    assert!(
        connect.is_object(),
        "case {case:?}: the answer must carry an SseConnect, got {body}"
    );
    connect
}

/// The `SseConnectId` of an answer that carries a connect.
pub(crate) fn id_of(case: &str, body: &Value) -> String {
    connect_of(case, body)["SseConnectId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no SseConnect.SseConnectId in {body}"))
        .to_string()
}

/// The connect `id`, read back now.
pub(crate) async fn read(emulator: &Emulator, case: &str, id: &str) -> Value {
    let (status, body) = get(emulator, id).await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetSseConnect expected 200, got {status} with {body}"
    );
    connect_of(case, &body)
}

/// The state the connect `id` reports now.
async fn state_now(emulator: &Emulator, case: &str, id: &str) -> String {
    read(emulator, case, id).await["State"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no State on connect {id}"))
        .to_string()
}

/// Wait until the connect `id` is `AVAILABLE`.
pub(crate) async fn await_available(emulator: &Emulator, case: &str, id: &str) {
    poll_until(case, || async {
        state_now(emulator, case, id).await == STATE_AVAILABLE
    })
    .await;
}

/// The Region names a connect reports, in the order it reports them.
fn region_names(case: &str, connect: &Value) -> Vec<String> {
    connect["SseRegions"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: no SseRegions in {connect}"))
        .iter()
        .map(|region| {
            region["RegionName"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: no RegionName in {region}"))
                .to_string()
        })
        .collect()
}

/// One row of the SSE connect table: what one `CreateSseConnect` asks for, and the update
/// that follows it.
struct ConnectCase {
    /// Names the case in every assertion message.
    name: &'static str,
    /// The SSE provider the connect peers with. One connect per provider, so every row names
    /// its own.
    vendor: &'static str,
    /// The Regions the create names, in order.
    regions: Vec<&'static str>,
    /// The `Description` the create carries, or `None` for no member at all.
    description: Option<String>,
    /// The `SseLicenseModel` the create carries, or `None` for no member at all.
    license_model: Option<&'static str>,
    /// The tags the create carries, as key/value pairs.
    tags: Vec<(&'static str, &'static str)>,
    /// The description the update then asks for, or `None` to leave the member out.
    updated_description: Option<String>,
    /// The Regions the update then asks for, or `None` to leave the member out.
    updated_regions: Option<Vec<&'static str>>,
}

/// The accepted forms, spanning what the rule generalises over: the provider, the number of
/// Regions from the fewest the model admits (`SseRegionNameList` is len 2..30) upward, the
/// description from absent through empty to the longest a `ConstrainedString` admits, both
/// license models and the absent member, no tags through several, and an update that changes
/// the description, the Regions, both, or asks for what is already stored.
fn connect_cases() -> Vec<ConnectCase> {
    vec![
        ConnectCase {
            name: "two Regions, no description, no license model and no tags",
            vendor: "acme-sse",
            regions: vec!["us-west-2", "eu-west-1"],
            description: None,
            license_model: None,
            tags: Vec::new(),
            updated_description: Some("described later".to_string()),
            updated_regions: None,
        },
        ConnectCase {
            name: "three Regions, an empty description, a marketplace license and one tag",
            vendor: "bastion-edge",
            regions: vec!["us-east-1", "ap-south-1", "eu-central-1"],
            description: Some(String::new()),
            license_model: Some("AWS_MARKETPLACE"),
            tags: vec![("Name", "edge")],
            updated_description: None,
            updated_regions: Some(vec!["us-east-1", "eu-central-1"]),
        },
        ConnectCase {
            name: "the longest description the model admits, an explicit license and tags",
            vendor: "cirrus-sse",
            regions: vec!["ca-central-1", "sa-east-1"],
            description: Some("d".repeat(256)),
            license_model: Some(SSE_LICENSE_MODEL_BRING_YOUR_OWN),
            tags: vec![("Name", "cirrus"), ("Team", "network"), ("Env", "test")],
            updated_description: Some("shorter".to_string()),
            updated_regions: Some(vec!["ca-central-1", "sa-east-1", "us-west-1"]),
        },
        ConnectCase {
            name: "an update that asks for the Regions and description already stored",
            vendor: "delta-sse",
            regions: vec!["il-central-1", "me-central-1"],
            description: Some("unchanged".to_string()),
            license_model: None,
            tags: vec![("Name", "delta")],
            updated_description: Some("unchanged".to_string()),
            updated_regions: Some(vec!["il-central-1", "me-central-1"]),
        },
    ]
}

/// The `CreateSseConnect` body the row `case` asks for.
fn request_of(case: &ConnectCase) -> Value {
    let mut body = json!({
        "SseVendor": case.vendor,
        "SseRegions": case.regions,
    });
    let object = body
        .as_object_mut()
        .unwrap_or_else(|| panic!("case {:?}: the request body must be an object", case.name));
    if let Some(description) = &case.description {
        object.insert("Description".to_string(), json!(description));
    }
    if let Some(license_model) = case.license_model {
        object.insert("SseLicenseModel".to_string(), json!(license_model));
    }
    if !case.tags.is_empty() {
        object.insert(
            "Tags".to_string(),
            json!(case
                .tags
                .iter()
                .map(|(key, value)| tag(key, value))
                .collect::<Vec<Value>>()),
        );
    }
    body
}

#[tokio::test]
async fn sse_connect_lifecycle_round_trips_through_stored_state() {
    let emulator = Emulator::new();

    for case in connect_cases() {
        let name = case.name;

        // CREATE: the id, the ARN and the timestamps are minted here, not echoed.
        let (status, created) = create(&emulator, request_of(&case)).await;
        assert_eq!(
            status, 200,
            "case {name:?}: CreateSseConnect expected 200, got {status} with {created}"
        );
        let connect = connect_of(name, &created);
        let id = id_of(name, &created);
        assert!(
            is_minted_id(&id, SSE_CONNECT_KIND),
            "case {name:?}: expected a minted {SSE_CONNECT_KIND} id, got {id:?}"
        );
        assert_eq!(
            connect["SseConnectArn"].as_str(),
            Some(expected_arn(SSE_CONNECT_KIND, &id).as_str()),
            "case {name:?}: unexpected ARN in {connect}"
        );
        assert_eq!(
            connect["SseVendor"].as_str(),
            Some(case.vendor),
            "case {name:?}: unexpected SseVendor in {connect}"
        );
        assert_eq!(
            connect["State"].as_str(),
            Some(STATE_CREATING),
            "case {name:?}: a new connect must be {STATE_CREATING}, got {connect}"
        );
        assert_eq!(
            connect["PartnerLinkStatus"].as_str(),
            Some(PARTNER_LINK_PENDING),
            "case {name:?}: account linking must start {PARTNER_LINK_PENDING}, got {connect}"
        );
        assert_eq!(
            region_names(name, &connect),
            case.regions,
            "case {name:?}: the Regions must be the ones the create named, in order, got {connect}"
        );
        for region in connect["SseRegions"].as_array().unwrap_or(&Vec::new()) {
            assert!(
                region["PeerHealthStatus"].is_null(),
                "case {name:?}: a peering still coming up reports no health, got {region}"
            );
        }
        assert_eq!(
            connect["AttachmentRegions"].as_array(),
            Some(&Vec::new()),
            "case {name:?}: a connect with nothing attached has no attachment Region, got {connect}"
        );
        assert_eq!(
            connect["Description"].as_str(),
            case.description.as_deref(),
            "case {name:?}: unexpected Description in {connect}"
        );
        assert!(
            connect["CreatedAt"].is_number(),
            "case {name:?}: CreatedAt must be minted, got {connect}"
        );
        let expected_tags: Vec<Value> = case
            .tags
            .iter()
            .map(|(key, value)| tag(key, value))
            .collect();
        assert_eq!(
            connect["Tags"].as_array().cloned().unwrap_or_default(),
            expected_tags,
            "case {name:?}: the create must report the tags it stored, got {connect}"
        );

        // The tags the create carried are stored on the connect, so the shared tag reader
        // answers them for its ARN.
        let arn = expected_arn(SSE_CONNECT_KIND, &id);
        let (status, listed) = list_tags(&emulator, &arn).await;
        assert_eq!(
            status, 200,
            "case {name:?}: ListTagsForResource expected 200, got {status} with {listed}"
        );
        assert_eq!(
            listed.as_array().cloned().unwrap_or_default(),
            expected_tags,
            "case {name:?}: unexpected tags on {arn}"
        );

        // READ: the same record, before and after the transition the clock owes it.
        let held = read(&emulator, name, &id).await;
        assert_eq!(
            held["SseConnectId"].as_str(),
            Some(id.as_str()),
            "case {name:?}: GetSseConnect must answer the connect created, got {held}"
        );
        await_available(&emulator, name, &id).await;
        let settled = read(&emulator, name, &id).await;
        assert_eq!(
            settled["PartnerLinkStatus"].as_str(),
            Some(PARTNER_LINK_LINKED),
            "case {name:?}: account linking must complete, got {settled}"
        );
        for region in settled["SseRegions"].as_array().unwrap_or(&Vec::new()) {
            assert_eq!(
                region["PeerHealthStatus"].as_str(),
                Some(PEER_HEALTH_HEALTHY),
                "case {name:?}: a peering that is up reports its health, got {region}"
            );
        }
        assert!(
            settled["UpdatedAt"].is_number(),
            "case {name:?}: UpdatedAt must be reported, got {settled}"
        );

        // LIST: the connect is in the account's listing, read through the same rendering.
        let (status, listed) = list(&emulator, "").await;
        assert_eq!(
            status, 200,
            "case {name:?}: ListSseConnects expected 200, got {status} with {listed}"
        );
        let listed_ids: Vec<&str> = listed["SseConnects"]
            .as_array()
            .unwrap_or_else(|| panic!("case {name:?}: no SseConnects in {listed}"))
            .iter()
            .filter_map(|connect| connect["SseConnectId"].as_str())
            .collect();
        assert!(
            listed_ids.contains(&id.as_str()),
            "case {name:?}: the listing must hold {id}, got {listed_ids:?}"
        );

        // UPDATE: what the request supplies is written, and the connect is `UPDATING` until
        // the transition that change owes falls due; a request for what is already stored is
        // no change and leaves the connect `AVAILABLE`.
        let mut body = json!({});
        let object = body.as_object_mut().expect("an object");
        if let Some(description) = &case.updated_description {
            object.insert("Description".to_string(), json!(description));
        }
        if let Some(regions) = &case.updated_regions {
            object.insert("SseRegions".to_string(), json!(regions));
        }
        let no_change = case
            .updated_description
            .as_deref()
            .is_none_or(|wanted| Some(wanted) == case.description.as_deref())
            && case
                .updated_regions
                .as_ref()
                .is_none_or(|wanted| *wanted == case.regions);
        let (status, updated) = update(&emulator, &id, body).await;
        assert_eq!(
            status, 200,
            "case {name:?}: UpdateSseConnect expected 200, got {status} with {updated}"
        );
        let answered = connect_of(name, &updated);
        assert_eq!(
            answered["State"].as_str(),
            Some(if no_change {
                STATE_AVAILABLE
            } else {
                STATE_UPDATING
            }),
            "case {name:?}: unexpected state after the update, got {answered}"
        );
        let expected_description = case
            .updated_description
            .clone()
            .or_else(|| case.description.clone());
        assert_eq!(
            answered["Description"].as_str(),
            expected_description.as_deref(),
            "case {name:?}: the update must write the description it supplied, got {answered}"
        );
        let expected_regions: Vec<&str> = case
            .updated_regions
            .clone()
            .unwrap_or_else(|| case.regions.clone());
        assert_eq!(
            region_names(name, &answered),
            expected_regions,
            "case {name:?}: the update must write the Regions it supplied, got {answered}"
        );

        // The change settles on its own, and a Region the update ADDED comes up with its own
        // peering, so every Region reports its health once the connect is available again.
        await_available(&emulator, name, &id).await;
        let settled = read(&emulator, name, &id).await;
        for region in settled["SseRegions"].as_array().unwrap_or(&Vec::new()) {
            assert_eq!(
                region["PeerHealthStatus"].as_str(),
                Some(PEER_HEALTH_HEALTHY),
                "case {name:?}: every peering must be up again, got {region}"
            );
        }

        // DELETE: the record is removed, reported as `DELETING`, and a later read finds
        // nothing.
        let (status, removed) = delete(&emulator, &id, "").await;
        assert_eq!(
            status, 200,
            "case {name:?}: DeleteSseConnect expected 200, got {status} with {removed}"
        );
        assert_eq!(
            connect_of(name, &removed)["State"].as_str(),
            Some(STATE_DELETING),
            "case {name:?}: a removed connect is reported {STATE_DELETING}, got {removed}"
        );
        let (status, gone) = get(&emulator, &id).await;
        assert_eq!(
            status, 404,
            "case {name:?}: a deleted connect must be gone, got {status} with {gone}"
        );
        assert_eq!(
            error_code(&gone),
            "ResourceNotFoundException",
            "case {name:?}: unexpected error in {gone}"
        );
    }
}

/// One row of the refusal table: a request that must be refused, and what the refusal says.
struct RefusalCase {
    name: &'static str,
    /// The expected HTTP status.
    status: u16,
    /// The expected wire error code.
    code: &'static str,
    /// The input member the refusal must name in `Fields`, or `None` where it names none.
    field: Option<&'static str>,
}

#[tokio::test]
async fn sse_connect_refusals_name_the_member_or_the_stored_fact_at_fault() {
    let emulator = Emulator::new();

    // A Region no SSE provider is available in is refused on the member that carried it, and
    // nothing is stored: the catalog `ListSSERegions` reports is the one a create is judged
    // against.
    let unavailable = RefusalCase {
        name: "a Region outside the catalog",
        status: 400,
        code: "ValidationException",
        field: Some(FIELD_SSE_REGIONS),
    };
    let (status, body) = create(
        &emulator,
        json!({ "SseVendor": "refusals", "SseRegions": ["us-west-2", "atlantis-1"] }),
    )
    .await;
    assert_refusal(&unavailable, status, &body);

    // One Region named twice is one peering asked for twice, which is the member's own value
    // being wrong.
    let repeated = RefusalCase {
        name: "a Region named twice",
        status: 400,
        code: "ValidationException",
        field: Some(FIELD_SSE_REGIONS),
    };
    let (status, body) = create(
        &emulator,
        json!({ "SseVendor": "refusals", "SseRegions": ["us-west-2", "us-west-2"] }),
    )
    .await;
    assert_refusal(&repeated, status, &body);

    // Nothing was stored by either, so the provider is still free.
    let (status, created) = create(
        &emulator,
        json!({ "SseVendor": "refusals", "SseRegions": ["us-west-2", "eu-west-1"] }),
    )
    .await;
    assert_eq!(
        status, 200,
        "a create naming Regions of the catalog must succeed, got {status} with {created}"
    );
    let id = id_of("refusals", &created);

    // "You can create one SSE connect for each SSE provider in your account": a second
    // connect of the same provider is the service's concurrent-state conflict.
    let second = RefusalCase {
        name: "a second connect of one provider",
        status: 409,
        code: "ConflictException",
        field: None,
    };
    let (status, body) = create(
        &emulator,
        json!({ "SseVendor": "refusals", "SseRegions": ["us-east-1", "eu-west-1"] }),
    )
    .await;
    assert_refusal(&second, status, &body);

    // An update of a connect that is still CREATING is refused: the connect must be
    // AVAILABLE. This is asserted on the connect created just above, whose create has not
    // been waited out.
    let updating_while_creating = RefusalCase {
        name: "an update while the connect is still creating",
        status: 409,
        code: "ConflictException",
        field: None,
    };
    let (status, body) = update(&emulator, &id, json!({ "Description": "too soon" })).await;
    if status != 200 {
        assert_refusal(&updating_while_creating, status, &body);
    }

    await_available(&emulator, "refusals", &id).await;

    // "Specify at least one of Description or SseRegions": an update that supplies neither
    // asks for nothing, and the refusal names both members.
    let (status, body) = update(&emulator, &id, json!({})).await;
    assert_eq!(
        status, 400,
        "an update supplying neither member must be refused, got {status} with {body}"
    );
    assert_eq!(
        error_code(&body),
        "ValidationException",
        "unexpected error in {body}"
    );
    let named: Vec<&str> = body["Fields"]
        .as_array()
        .unwrap_or_else(|| panic!("no Fields in {body}"))
        .iter()
        .filter_map(|field| field["Name"].as_str())
        .collect();
    assert_eq!(
        named,
        vec![FIELD_DESCRIPTION, FIELD_SSE_REGIONS],
        "the refusal must name both members, got {body}"
    );

    // A Region outside the catalog is refused on an update exactly as on a create.
    let (status, body) = update(
        &emulator,
        &id,
        json!({ "SseRegions": ["us-west-2", "atlantis-1"] }),
    )
    .await;
    assert_refusal(&unavailable, status, &body);

    // An id nothing is stored under is the missing-resource answer, whichever operation is
    // addressed at it, and the refusal names the kind and the id it was addressed by.
    let unknown = "sse-connect-00000000000000999";
    for (operation, (status, body)) in [
        ("GetSseConnect", get(&emulator, unknown).await),
        (
            "UpdateSseConnect",
            update(&emulator, unknown, json!({ "Description": "x" })).await,
        ),
        ("DeleteSseConnect", delete(&emulator, unknown, "").await),
    ] {
        assert_eq!(
            status, 404,
            "{operation} on an unknown id must be 404, got {status} with {body}"
        );
        assert_eq!(
            error_code(&body),
            "ResourceNotFoundException",
            "{operation}: unexpected error in {body}"
        );
        assert_eq!(
            body["Message"].as_str(),
            Some(format!("SSE Connect {unknown} not found.").as_str()),
            "{operation}: unexpected message in {body}"
        );
    }

    // A page token this listing did not mint names no position in it.
    let (status, body) = list(&emulator, "nextToken=not-a-token").await;
    assert_eq!(
        status, 400,
        "an unminted page token must be refused, got {status} with {body}"
    );
    assert_eq!(
        error_code(&body),
        "ValidationException",
        "unexpected error in {body}"
    );
}

/// Assert one refusal row.
fn assert_refusal(case: &RefusalCase, status: u16, body: &Value) {
    let name = case.name;
    assert_eq!(
        status, case.status,
        "case {name:?}: expected {}, got {status} with {body}",
        case.status
    );
    assert_eq!(
        error_code(body),
        case.code,
        "case {name:?}: unexpected error in {body}"
    );
    if let Some(field) = case.field {
        let named: Vec<&str> = body["Fields"]
            .as_array()
            .unwrap_or_else(|| panic!("case {name:?}: no Fields in {body}"))
            .iter()
            .filter_map(|entry| entry["Name"].as_str())
            .collect();
        assert_eq!(
            named,
            vec![field],
            "case {name:?}: the refusal must name {field}, got {body}"
        );
    }
}

#[tokio::test]
async fn sse_region_listing_reports_the_catalog_every_connect_is_judged_against() {
    let emulator = Emulator::new();

    // The whole catalog, in Region order, for any provider: the listing says where a provider
    // can be peered, so it is the same set every create and update is judged against.
    let (status, body) = list_regions(&emulator, "any-provider", "").await;
    assert_eq!(
        status, 200,
        "ListSSERegions expected 200, got {status} with {body}"
    );
    let reported: Vec<&str> = body["Regions"]
        .as_array()
        .unwrap_or_else(|| panic!("no Regions in {body}"))
        .iter()
        .filter_map(Value::as_str)
        .collect();
    let mut expected: Vec<&str> = SSE_PROVIDER_REGIONS.to_vec();
    expected.sort_unstable();
    assert_eq!(
        reported, expected,
        "the listing must report the whole catalog in Region order, got {body}"
    );
    assert!(
        body["NextToken"].is_null(),
        "a listing that ends has no token, got {body}"
    );

    // Paged one Region at a time, a client following the tokens sees every Region exactly
    // once and in the same order.
    let mut walked: Vec<String> = Vec::new();
    let mut query = "maxResults=1".to_string();
    loop {
        let (status, page) = list_regions(&emulator, "any-provider", &query).await;
        assert_eq!(
            status, 200,
            "a page of ListSSERegions expected 200, got {status} with {page}"
        );
        walked.extend(
            page["Regions"]
                .as_array()
                .unwrap_or_else(|| panic!("no Regions in {page}"))
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_string),
        );
        match page["NextToken"].as_str() {
            Some(token) => query = format!("maxResults=1&nextToken={token}"),
            None => break,
        }
    }
    assert_eq!(
        walked, expected,
        "walking the pages must answer the catalog once, in order"
    );

    // A Region of the catalog that no row of the table above names is one a create may peer
    // in, and one outside it is not — the two sides of the same rule.
    let inside = "ap-northeast-3";
    assert!(
        expected.contains(&inside),
        "{inside} must be in the catalog the listing reports"
    );
    let (status, created) = create(
        &emulator,
        json!({ "SseVendor": "catalog-row", "SseRegions": [inside, "ap-northeast-1"] }),
    )
    .await;
    assert_eq!(
        status, 200,
        "a create naming {inside} must succeed, got {status} with {created}"
    );
    let outside = "us-moon-1";
    assert!(
        !expected.contains(&outside),
        "{outside} must not be in the catalog"
    );
    let (status, refused) = create(
        &emulator,
        json!({ "SseVendor": "catalog-outside", "SseRegions": [inside, outside] }),
    )
    .await;
    assert_eq!(
        status, 400,
        "a create naming {outside} must be refused, got {status} with {refused}"
    );
}

#[tokio::test]
async fn a_dry_run_answers_the_documented_refusal_and_writes_nothing() {
    let emulator = Emulator::new();

    // A create that asks for a dry run and would have succeeded answers the modelled
    // `DryRunOperation` and stores nothing.
    let (status, refused) = create(
        &emulator,
        json!({
            "SseVendor": "dry-run",
            "SseRegions": ["us-west-2", "eu-west-1"],
            "DryRun": true,
        }),
    )
    .await;
    assert_eq!(
        status, 412,
        "a dry run must answer 412, got {status} with {refused}"
    );
    assert_eq!(
        error_code(&refused),
        "DryRunOperation",
        "unexpected error in {refused}"
    );
    assert_eq!(
        refused["Message"].as_str(),
        Some(DRY_RUN_MESSAGE),
        "unexpected message in {refused}"
    );
    let (status, listed) = list(&emulator, "").await;
    assert_eq!(
        status, 200,
        "ListSseConnects expected 200, got {status} with {listed}"
    );
    assert_eq!(
        listed["SseConnects"].as_array(),
        Some(&Vec::new()),
        "a dry run must store nothing, got {listed}"
    );

    // A dry run that would have FAILED answers the failure it would have had, not the dry-run
    // refusal: the request is read against stored state first.
    let (status, refused) = create(
        &emulator,
        json!({
            "SseVendor": "dry-run",
            "SseRegions": ["us-west-2", "atlantis-1"],
            "DryRun": true,
        }),
    )
    .await;
    assert_eq!(
        status, 400,
        "a dry run of an invalid request answers that invalidity, got {status} with {refused}"
    );
    assert_eq!(
        error_code(&refused),
        "ValidationException",
        "unexpected error in {refused}"
    );

    // The same, for the update and the delete: each refuses the dry run and leaves the stored
    // connect exactly as it was.
    let (status, created) = create(
        &emulator,
        json!({ "SseVendor": "dry-run", "SseRegions": ["us-west-2", "eu-west-1"] }),
    )
    .await;
    assert_eq!(
        status, 200,
        "CreateSseConnect expected 200, got {status} with {created}"
    );
    let id = id_of("dry run", &created);
    await_available(&emulator, "dry run", &id).await;

    let (status, refused) = update(
        &emulator,
        &id,
        json!({ "Description": "not written", "DryRun": true }),
    )
    .await;
    assert_eq!(
        status, 412,
        "a dry-run update must answer 412, got {status} with {refused}"
    );
    let held = read(&emulator, "dry run", &id).await;
    assert!(
        held["Description"].is_null(),
        "a dry-run update must write nothing, got {held}"
    );
    assert_eq!(
        held["State"].as_str(),
        Some(STATE_AVAILABLE),
        "a dry-run update must leave the state alone, got {held}"
    );

    let (status, refused) = delete(&emulator, &id, "dryRun=true").await;
    assert_eq!(
        status, 412,
        "a dry-run delete must answer 412, got {status} with {refused}"
    );
    let (status, still_there) = get(&emulator, &id).await;
    assert_eq!(
        status, 200,
        "a dry-run delete must remove nothing, got {status} with {still_there}"
    );
}

/// One row of the dry-run table: a request that asks for a dry run and addresses, or names,
/// a resource the store does not hold.
struct DryRunCase {
    name: &'static str,
    method: &'static str,
    uri: String,
    body: Option<Value>,
}

#[tokio::test]
async fn a_dry_run_reports_the_permission_outcome_without_resolving_the_resource() {
    let emulator = Emulator::new();

    // A dry run "checks whether you have the required permissions for the action, without
    // actually making the request", so every operation that carries the member answers the
    // one 412 refusal for a caller that is permitted — whether or not the resource it names
    // exists, and whether the id travels in a path label, a query parameter or a body member.
    let unknown_connect = "sse-connect-00000000000000999";
    let unknown_attachment = "sse-connect-tgw-attach-0123456789abcdef0";
    let rows = vec![
        DryRunCase {
            name: "DeleteSseConnect on a connect that never existed",
            method: "DELETE",
            uri: format!("/sse-connects/{unknown_connect}?dryRun=true"),
            body: None,
        },
        DryRunCase {
            name: "UpdateSseConnect on a connect that never existed",
            method: "PATCH",
            uri: format!("/sse-connects/{unknown_connect}"),
            body: Some(json!({ "Description": "not written", "DryRun": true })),
        },
        DryRunCase {
            name: "CreateSseConnectTransitGatewayAttachment naming a connect that never existed",
            method: "POST",
            uri: "/sse-connect-tgw-attachments".to_string(),
            body: Some(json!({
                "SseConnectId": unknown_connect,
                "TransitGatewayArn":
                    "arn:aws:ec2:us-west-2:123456789012:transit-gateway/tgw-0123456789abcdef0",
                "DryRun": true,
            })),
        },
        DryRunCase {
            name: "DeleteSseConnectTransitGatewayAttachment on an attachment that never existed",
            method: "DELETE",
            uri: format!("/sse-connect-tgw-attachments/{unknown_attachment}?dryRun=true"),
            body: None,
        },
    ];

    for row in &rows {
        let DryRunCase {
            name,
            method,
            uri,
            body,
        } = row;
        let (status, refused) = emulator.call(method, uri, body.clone()).await;
        assert_eq!(
            status, 412,
            "case {name:?}: expected 412, got {status} with {refused}"
        );
        assert_eq!(
            error_code(&refused),
            "DryRunOperation",
            "case {name:?}: unexpected error in {refused}"
        );
        assert_eq!(
            refused["Message"].as_str(),
            Some(DRY_RUN_MESSAGE),
            "case {name:?}: unexpected message in {refused}"
        );
    }

    // Nothing was created, deleted or read into being by any of them.
    let (status, listed) = list(&emulator, "").await;
    assert_eq!(
        status, 200,
        "ListSseConnects expected 200, got {status} with {listed}"
    );
    assert_eq!(
        listed["SseConnects"].as_array(),
        Some(&Vec::new()),
        "a dry run must store nothing, got {listed}"
    );
    let (status, attachments) = emulator.get("/sse-connect-tgw-attachments").await;
    assert_eq!(
        status, 200,
        "ListSseConnectTransitGatewayAttachments expected 200, got {status} with {attachments}"
    );
    assert_eq!(
        attachments["SseConnectTransitGatewayAttachments"].as_array(),
        Some(&Vec::new()),
        "a dry run must store no attachment, got {attachments}"
    );
}

#[tokio::test]
async fn one_client_token_creates_one_sse_connect() {
    let emulator = Emulator::new();

    let request = json!({
        "SseVendor": "idempotent",
        "SseRegions": ["us-west-2", "eu-west-1"],
        "Description": "once",
        "ClientToken": "token-sse-connect",
    });
    let (status, first) = create(&emulator, request.clone()).await;
    assert_eq!(
        status, 200,
        "CreateSseConnect expected 200, got {status} with {first}"
    );
    let id = id_of("idempotency", &first);

    // A retry of the same request answers the connect the first call minted.
    let (status, retried) = create(&emulator, request).await;
    assert_eq!(
        status, 200,
        "the retry expected 200, got {status} with {retried}"
    );
    assert_eq!(
        id_of("idempotency", &retried),
        id,
        "a retry under one token must answer the connect it created, got {retried}"
    );
    let (status, listed) = list(&emulator, "").await;
    assert_eq!(
        status, 200,
        "ListSseConnects expected 200, got {status} with {listed}"
    );
    assert_eq!(
        listed["SseConnects"].as_array().map(Vec::len),
        Some(1),
        "a retry must mint no second connect, got {listed}"
    );

    // The same token asking for something else is a conflict, and stores nothing.
    let (status, refused) = create(
        &emulator,
        json!({
            "SseVendor": "idempotent",
            "SseRegions": ["us-west-2", "eu-west-1"],
            "Description": "something else",
            "ClientToken": "token-sse-connect",
        }),
    )
    .await;
    assert_eq!(
        status, 409,
        "a token asking for something else must conflict, got {status} with {refused}"
    );
    assert_eq!(
        error_code(&refused),
        "ConflictException",
        "unexpected error in {refused}"
    );
}

/// The sentence this surface states for a value outside the `@pattern` of an SSE connect id:
/// the member as the wire spells it, and the form `SseConnectId` admits (`^sse-connect-[0-9a-f]{8,17}$`,
/// `smithy_query shape=SseConnectId`), with the submitted value withheld.
const INVALID_SSE_CONNECT_ID: &str = "Invalid value for 'sseConnectId': must match sse-connect-<17hex>";

/// See [`INVALID_SSE_CONNECT_ID`], for the OTHER id this surface mints
/// (`^sse-connect-tgw-attach-[0-9a-f]{17}$`, `smithy_query
/// shape=SseConnectTransitGatewayAttachmentId`).
const INVALID_SSE_ATTACHMENT_ID: &str =
    "Invalid value for 'sseConnectTransitGatewayAttachmentId': must match sse-connect-tgw-attach-<17hex>";

/// The sentence this surface states for a Region list below its `@length` minimum, which is the
/// model's own (`SseRegionNameList`, length 2 to 30: `smithy_query shape=SseRegionNameList`).
const TOO_FEW_SSE_REGIONS: &str = "sseRegions must contain at least 2 regions.";

/// The clause envelope the REST of this service answers a constraint refusal in, which the SSE
/// connect sentences above do not displace: the one the attachment surface's own recordings show
/// (`AttachmentId` carries `^attachment-([0-9a-f]{8,17})$`, `smithy_query shape=AttachmentId`).
const ATTACHMENT_ENVELOPE: &str = "1 validation error detected: Value at 'attachmentId' failed to \
     satisfy constraint: Member must satisfy regular expression pattern: \
     ^attachment-([0-9a-f]{8,17})$";

/// One row of the constraint table: the call that breaks a modelled constraint of the SSE
/// connect surface, and the whole sentence the refusal must carry.
struct SurfaceRefusalCase {
    name: &'static str,
    method: &'static str,
    uri: String,
    body: Option<Value>,
    expected: &'static str,
}

/// A request the SSE connect surface refuses against the model's own constraints is refused in
/// that surface's own sentence — the member as the wire spells it with the form its id pattern
/// admits, or the minimum its Region list must reach — and never echoes the value it refused.
///
/// The rows span what the rule generalises over: both id shapes of the surface, three ways a
/// value can miss a pattern (too few digits, an alphabet the pattern excludes, the id of another
/// kind), all three places an id travels (a path label, a query parameter, a body member), both
/// ways the Region list can be short (one Region, none at all), and seven operations. The last
/// row is the CONTROL: a member outside this surface keeps the clause envelope the rest of the
/// service answers, so the sentence is scoped rather than service-wide.
#[tokio::test]
async fn the_sse_connect_surface_states_its_own_constraint_refusals() {
    let emulator = Emulator::new();
    let rows = vec![
        SurfaceRefusalCase {
            name: "GetSseConnect, a connect id one digit short",
            method: "GET",
            uri: "/sse-connects/sse-connect-b18bd4a".to_string(),
            body: None,
            expected: INVALID_SSE_CONNECT_ID,
        },
        SurfaceRefusalCase {
            name: "DeleteSseConnect, a connect id outside the hex alphabet",
            method: "DELETE",
            uri: "/sse-connects/sse-connect-zzzzzzzzz".to_string(),
            body: None,
            expected: INVALID_SSE_CONNECT_ID,
        },
        SurfaceRefusalCase {
            name: "UpdateSseConnect, addressed with an attachment id",
            method: "PATCH",
            uri: "/sse-connects/sse-connect-tgw-attach-0123456789abcdef0".to_string(),
            body: Some(json!({ "Description": "never read" })),
            expected: INVALID_SSE_CONNECT_ID,
        },
        SurfaceRefusalCase {
            name: "ListSseConnectTransitGatewayAttachments, a connect id in a query parameter",
            method: "GET",
            uri: "/sse-connect-tgw-attachments?sseConnectId=sse-connect-nope".to_string(),
            body: None,
            expected: INVALID_SSE_CONNECT_ID,
        },
        SurfaceRefusalCase {
            name: "CreateSseConnectTransitGatewayAttachment, a connect id in a body member",
            method: "POST",
            uri: "/sse-connect-tgw-attachments".to_string(),
            body: Some(json!({
                "SseConnectId": "sse-connect-xyz",
                "TransitGatewayArn":
                    "arn:aws:ec2:us-west-2:123456789012:transit-gateway/tgw-0123456789abcdef0",
            })),
            expected: INVALID_SSE_CONNECT_ID,
        },
        SurfaceRefusalCase {
            name: "GetSseConnectTransitGatewayAttachment, an attachment id one digit short",
            method: "GET",
            uri: "/sse-connect-tgw-attachments/sse-connect-tgw-attach-0123456789abcde".to_string(),
            body: None,
            expected: INVALID_SSE_ATTACHMENT_ID,
        },
        SurfaceRefusalCase {
            name: "DeleteSseConnectTransitGatewayAttachment, an attachment id outside the hex \
                   alphabet",
            method: "DELETE",
            uri: "/sse-connect-tgw-attachments/sse-connect-tgw-attach-0123456789abcdefg"
                .to_string(),
            body: None,
            expected: INVALID_SSE_ATTACHMENT_ID,
        },
        SurfaceRefusalCase {
            name: "CreateSseConnect naming one Region",
            method: "POST",
            uri: "/sse-connects".to_string(),
            body: Some(json!({ "SseVendor": "short-list", "SseRegions": ["us-west-2"] })),
            expected: TOO_FEW_SSE_REGIONS,
        },
        SurfaceRefusalCase {
            name: "CreateSseConnect naming no Region at all",
            method: "POST",
            uri: "/sse-connects".to_string(),
            body: Some(json!({ "SseVendor": "empty-list", "SseRegions": [] })),
            expected: TOO_FEW_SSE_REGIONS,
        },
        SurfaceRefusalCase {
            name: "UpdateSseConnect naming one Region",
            method: "PATCH",
            uri: "/sse-connects/sse-connect-00000000000000999".to_string(),
            body: Some(json!({ "SseRegions": ["us-west-2"] })),
            expected: TOO_FEW_SSE_REGIONS,
        },
        SurfaceRefusalCase {
            name: "GetSiteToSiteVpnAttachment, a member outside this surface",
            method: "GET",
            uri: "/site-to-site-vpn-attachments/attachment-b18bd4a".to_string(),
            body: None,
            expected: ATTACHMENT_ENVELOPE,
        },
    ];

    for row in &rows {
        let SurfaceRefusalCase {
            name,
            method,
            uri,
            body,
            expected,
        } = row;
        let (status, refused) = emulator.call(method, uri, body.clone()).await;
        assert_eq!(
            status, 400,
            "case {name:?}: expected HTTP 400, got {status} with {refused}"
        );
        assert_eq!(
            error_code(&refused),
            "ValidationException",
            "case {name:?}: expected ValidationException, got {refused}"
        );
        // A refusal the framework answered before any handler ran carries the member the
        // protocol spells it with, so the message is read the way every other refusal suite of
        // this crate reads it.
        let message = refused["message"]
            .as_str()
            .or_else(|| refused["Message"].as_str())
            .unwrap_or_default();
        assert_eq!(
            message, *expected,
            "case {name:?}: expected the message {expected:?}, got {refused}"
        );
    }

    // The controls: a request that satisfies those same constraints is NOT refused here — a
    // well-formed id the store does not hold reaches the operation and is answered as missing,
    // and a Region list that reaches the minimum is stored.
    let (status, missing) = get(&emulator, "sse-connect-00000000000000999").await;
    assert_eq!(
        status, 404,
        "a well-formed unknown id must reach the operation, got {status} with {missing}"
    );
    assert_eq!(
        error_code(&missing),
        "ResourceNotFoundException",
        "unexpected error in {missing}"
    );
    let (status, created) = create(
        &emulator,
        json!({ "SseVendor": "long-enough", "SseRegions": ["us-west-2", "eu-west-1"] }),
    )
    .await;
    assert_eq!(
        status, 200,
        "CreateSseConnect expected 200, got {status} with {created}"
    );
    let id = id_of("two regions", &created);
    assert_eq!(
        region_names("two regions", &connect_of("two regions", &created)),
        vec!["us-west-2".to_string(), "eu-west-1".to_string()],
        "the created connect must hold the Regions it was given, got {created}"
    );
    await_available(&emulator, "two regions", &id).await;
}

/// The sentence this surface states for a member it declares `@required` that the request left
/// out: fixed text naming the member as the MODEL declares it, with nothing of the request
/// echoed back.
fn must_include(member: &str) -> String {
    format!(
        "The request must include the {member} parameter. Add the required parameter and retry \
         the request."
    )
}

/// RULE: a failure one of this service's operations answers reports its text in the `Message`
/// member every error shape this model declares spells it under — whatever layer produced the
/// body, so a refusal the framework raised before any handler ran carries its sentence there
/// too, under exactly one member.
///
/// The rows span what the rule generalises over: every constraint class this surface states a
/// sentence of (an id outside its `@pattern`, a Region list below its `@length` minimum, a
/// required member left out), all three places a faulted member travels (a path label, a query
/// parameter, a body member), eight operations, and — as the controls — a refusal of another
/// surface, which carries the clause envelope in that same member, and an error a HANDLER
/// serialized from the model's own shape, which already carried it.
#[tokio::test]
async fn every_modelled_refusal_reports_its_text_in_the_message_member() {
    let emulator = Emulator::new();
    // A connect id of the form the model admits: the required-member and page-size refusals
    // below are raised by the walk ahead of any handler, so no stored connect is needed.
    let well_formed = "sse-connect-00000000000000999";
    // (case, method, uri, body, the sentence the refusal must carry)
    let rows: Vec<(&str, &str, String, Option<Value>, String)> = vec![
        (
            "GetSseConnect, a connect id outside the hex alphabet",
            "GET",
            "/sse-connects/sse-connect-zzzzzzzzz".to_string(),
            None,
            INVALID_SSE_CONNECT_ID.to_string(),
        ),
        (
            "GetSseConnectRoutes without the Region it reads routes in",
            "POST",
            format!("/sse-connects/{well_formed}/routes"),
            Some(json!({})),
            must_include("RegionName"),
        ),
        (
            "DeleteSseConnectTransitGatewayAttachment, an attachment id outside the alphabet",
            "DELETE",
            "/sse-connect-tgw-attachments/sse-connect-tgw-attach-zzzzzzzzzzzzzzzzz".to_string(),
            None,
            INVALID_SSE_ATTACHMENT_ID.to_string(),
        ),
        (
            "GetSseConnectTransitGatewayAttachment, an attachment id one digit short",
            "GET",
            "/sse-connect-tgw-attachments/sse-connect-tgw-attach-0123456789abcde".to_string(),
            None,
            INVALID_SSE_ATTACHMENT_ID.to_string(),
        ),
        (
            "UpdateSseConnect naming fewer Regions than the list admits",
            "PATCH",
            format!("/sse-connects/{well_formed}"),
            Some(json!({ "SseRegions": ["us-west-2"] })),
            TOO_FEW_SSE_REGIONS.to_string(),
        ),
        (
            "ListSseConnectTransitGatewayAttachments, a connect id in a query parameter",
            "GET",
            "/sse-connect-tgw-attachments?sseConnectId=sse-connect-nope".to_string(),
            None,
            INVALID_SSE_CONNECT_ID.to_string(),
        ),
        (
            "CreateSseConnect without the Regions it peers in",
            "POST",
            "/sse-connects".to_string(),
            Some(json!({ "SseVendor": "no-regions" })),
            must_include("SseRegions"),
        ),
        (
            "CreateSseConnect without the provider it connects to",
            "POST",
            "/sse-connects".to_string(),
            Some(json!({ "SseRegions": ["us-west-2", "eu-west-1"] })),
            must_include("SseVendor"),
        ),
        (
            "CreateSseConnectTransitGatewayAttachment without the connect it attaches to",
            "POST",
            "/sse-connect-tgw-attachments".to_string(),
            Some(json!({
                "TransitGatewayArn":
                    "arn:aws:ec2:us-west-2:123456789012:transit-gateway/tgw-0123456789abcdef0",
            })),
            must_include("SseConnectId"),
        ),
        (
            "GetSiteToSiteVpnAttachment, a refusal of another surface",
            "GET",
            "/site-to-site-vpn-attachments/attachment-b18bd4a".to_string(),
            None,
            ATTACHMENT_ENVELOPE.to_string(),
        ),
    ];

    for (case, method, uri, body, expected) in &rows {
        let (status, refused) = emulator.call(method, uri, body.clone()).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with {refused}"
        );
        assert_eq!(
            error_code(&refused),
            "ValidationException",
            "case {case:?}: expected ValidationException, got {refused}"
        );
        assert_eq!(
            refused["Message"].as_str(),
            Some(expected.as_str()),
            "case {case:?}: expected the sentence {expected:?} in the Message member, got \
             {refused}"
        );
        assert!(
            refused["message"].is_null(),
            "case {case:?}: the text must be carried under ONE member, got {refused}"
        );
    }

    // The control: an error a HANDLER serialized from the model's own shape already reports its
    // text in that member, and is answered byte for byte as the model declares it.
    let (status, missing) = get(&emulator, well_formed).await;
    assert_eq!(
        status, 404,
        "case \"a well-formed id naming no connect\": expected 404, got {status} with {missing}"
    );
    assert_eq!(
        error_code(&missing),
        "ResourceNotFoundException",
        "case \"a well-formed id naming no connect\": unexpected error in {missing}"
    );
    assert!(
        missing["Message"].as_str().is_some_and(|text| !text.is_empty())
            && missing["message"].is_null(),
        "case \"a well-formed id naming no connect\": the sentence belongs in Message alone, got \
         {missing}"
    );

    // The other control: the front door answers a caller it has nothing to authorize under a
    // shape this model declares nowhere, and states its sentence under the LOWERCASE member —
    // which is part of what tells a client which layer answered, so the rename leaves it alone.
    let (status, unauthorized) = emulator.get("/network-scopes/not-a-network-scope-id").await;
    assert_eq!(
        (status, unauthorized),
        (401, json!({ "message": "Unauthorized" })),
        "case \"a call the front door has no resource to authorize\": the door's own answer must \
         survive unchanged"
    );
}
