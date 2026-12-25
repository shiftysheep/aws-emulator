// SPDX-License-Identifier: CC0-1.0

//! What a client that POLLS this service gets out of the two surfaces a long-running client
//! drives — node maintenance and index management — over a front door that VERIFIES the
//! signature of every request, which is the configuration a deployed emulator serves in.
//!
//! The rules under test, each asserted over a table rather than over one call:
//!
//! * an accepted node maintenance action is addressed by the `MaintenanceId` the accepting
//!   call ANSWERS WITH, and the CLOCK — not a further client-driven step — walks that record
//!   to the terminal status this service reports a finished action with, which the status read
//!   and the listing of the domain's actions then agree on. The rows span every
//!   `MaintenanceType` the model publishes, so no action is finished by being read and none is
//!   left running for ever;
//! * an index's analysis settings define a component BY NAME, and the name decides which
//!   answer an index write earns: a name the domain's cluster can be handed is accepted and
//!   round-trips through the whole index-management family (create, read, update, delete, and
//!   the not-found refusal a read of the deleted index earns), while one carrying a character
//!   outside ASCII is a dependency failure of the domain the index is built on, sustained
//!   across retries and leaving nothing stored. The rows span scripts and both answers, with
//!   the component REFERENCED by a field mapping, which is how a client writes one.
//!
//! Both journeys are driven the way a client drives them: every request carries a real SigV4
//! signature, the domain's readiness is WAITED FOR as a condition rather than slept out, and
//! the action's status is read by nothing but the status read itself.

use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use aws_credential_types::Credentials;
use aws_sigv4::http_request::{sign, SignableBody, SignableRequest, SigningSettings};
use aws_sigv4::sign::v4::SigningParams;
use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_opensearch_amazonopensearchservice::state::{
    DOMAIN_UNAVAILABLE, INDEX_MANAGEMENT_ENGINE_VERSION, INDEX_STATUS_CREATED,
    INDEX_STATUS_DELETED, INDEX_STATUS_UPDATED, MAINTENANCE_STATUS_IN_PROGRESS,
    MAINTENANCE_STATUS_PENDING, MAINTENANCE_STATUS_SUCCESS,
};
use service_com_amazonaws_opensearch_amazonopensearchservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

use super::domain_lifecycle::{PREFIX, REGION};
use super::domain_maintenance::MAINTENANCE_TYPES;

/// The host every control-plane call of this suite is addressed to.
const HOST: &str = "es.us-east-1.amazonaws.com";

/// This service's own signing name, as its model publishes it
/// (`smithy_query(query="service_info")` gives `sigv4Name` `es`).
const SIGNING_NAME: &str = "es";

/// How long a wait on a CONDITION may take before waiting is called a failure. Generous on
/// purpose: what is under test is which answer a client earns, never how fast a host runs.
const WAIT_DEADLINE: Duration = Duration::from_secs(120);

/// How often this suite looks again while waiting for a condition.
const LOOK_AGAIN: Duration = Duration::from_millis(50);

/// How many times a refusal is re-driven to show it is SUSTAINED: a condition that passes
/// would stop refusing, so the same request is sent again and must earn the same answer.
const SUSTAINED_ATTEMPTS: usize = 3;

/// One emulator with this service mounted on a fresh shared engine, VERIFYING the signature of
/// every request that reaches its front door.
struct Verified {
    router: MultiServiceRouter,
}

/// One answered request: the status and the parsed document.
struct Answered {
    status: u16,
    body: Value,
}

impl Answered {
    /// The `__type` the error envelope carries, or the empty string for an answer that is not
    /// a refusal — the code a client branches on.
    fn code(&self) -> String {
        self.body["__type"]
            .as_str()
            .unwrap_or_default()
            .rsplit(['#', '/'])
            .next()
            .unwrap_or_default()
            .to_string()
    }

    /// The `message` the envelope carries.
    fn message(&self) -> String {
        self.body["message"].as_str().unwrap_or_default().to_string()
    }
}

impl Verified {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(true);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        Self { router }
    }

    /// One SIGNED request through the front door, where the signature is verified.
    async fn call(&self, method: &str, path: &str, body: Option<Value>) -> Answered {
        let payload = body.map(|value| value.to_string()).unwrap_or_default();
        let request = ::http::Request::builder()
            .method(method)
            .uri(format!("https://{HOST}{path}"))
            .header("host", HOST)
            .header("content-type", "application/json")
            .body(payload.into_bytes())
            .expect("the suite's request is well formed");
        let (parts, body) = signed(request).into_parts();
        let answered = self
            .router
            .dispatch(::http::Request::from_parts(parts, Bytes::from(body)))
            .await;
        let status = answered.status().as_u16();
        let bytes = answered.into_body();
        let body = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap_or(Value::Null)
        };
        Answered { status, body }
    }
}

/// `request` signed the way an SDK signs it, with the key pair this process publishes once
/// request authentication is on — the ONE signing site of this suite.
fn signed(mut request: ::http::Request<Vec<u8>>) -> ::http::Request<Vec<u8>> {
    let minted = ::emulator_server::SigV4Authenticator::minted_credentials()
        .expect("turning request authentication on publishes this process's keys");
    let credentials = Credentials::new(
        &minted.access_key_id,
        &minted.secret_access_key,
        None,
        None,
        "the credential under test",
    );
    let identity = credentials.into();
    let params: ::aws_sigv4::http_request::SigningParams<'_> = SigningParams::builder()
        .identity(&identity)
        .region(REGION)
        .name(SIGNING_NAME)
        .time(SystemTime::now())
        .settings(SigningSettings::default())
        .build()
        .expect("the signing parameters are complete")
        .into();
    let (method, uri) = (request.method().to_string(), request.uri().to_string());
    let fields: Vec<(String, String)> = request
        .headers()
        .iter()
        .map(|(name, value)| {
            (
                name.as_str().to_string(),
                value.to_str().expect("a text header").to_string(),
            )
        })
        .collect();
    let signable = SignableRequest::new(
        &method,
        &uri,
        fields
            .iter()
            .map(|(name, value)| (name.as_str(), value.as_str())),
        SignableBody::Bytes(request.body()),
    )
    .expect("the request is signable");
    let (instructions, _signature) = sign(signable, &params)
        .expect("the request signs")
        .into_parts();
    instructions.apply_to_request_http1x(&mut request);
    request
}

/// `CreateDomain` for `name` with `cluster`, asserting it was accepted, and then the WAIT a
/// client makes before it drives anything on the domain: the condition it polls for is the
/// domain reporting itself created, with nothing in flight and an address published.
///
/// Polls the CONDITION rather than sleeping out this service's own provisioning span, so no
/// case here is decided by how fast the host runs.
async fn settled_domain(
    emulator: &Verified,
    name: &str,
    engine_version: &str,
    cluster: Value,
) -> Value {
    let created = emulator
        .call(
            "POST",
            &format!("{PREFIX}/opensearch/domain"),
            Some(json!({
                "DomainName": name,
                "EngineVersion": engine_version,
                "ClusterConfig": cluster,
                "EBSOptions": { "EBSEnabled": true, "VolumeType": "gp3", "VolumeSize": 10 }
            })),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "case CreateDomain({name:?}): expected 200, got {} with {:?}",
        created.status, created.body
    );

    let deadline = Instant::now() + WAIT_DEADLINE;
    loop {
        let read = emulator
            .call("GET", &format!("{PREFIX}/opensearch/domain/{name}"), None)
            .await;
        let status = read.body["DomainStatus"].clone();
        let ready = status["Created"].as_bool() == Some(true)
            && status["Processing"].as_bool() == Some(false)
            && status["Endpoint"].as_str().is_some_and(|value| !value.is_empty());
        if ready {
            return status;
        }
        assert!(
            Instant::now() < deadline,
            "case DescribeDomain({name:?}): the domain never reported itself ready to serve, \
             last read {status:?}"
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// The id of one data node of `name`, read off the census a client reads it off.
async fn a_data_node(emulator: &Verified, name: &str) -> String {
    let nodes = emulator
        .call(
            "GET",
            &format!("{PREFIX}/opensearch/domain/{name}/nodes"),
            None,
        )
        .await;
    assert_eq!(
        nodes.status, 200,
        "case DescribeDomainNodes({name:?}): expected 200, got {} with {:?}",
        nodes.status, nodes.body
    );
    nodes.body["DomainNodesStatusList"]
        .as_array()
        .and_then(|list| {
            list.iter()
                .find(|node| node["NodeType"].as_str() == Some("Data"))
        })
        .and_then(|node| node["NodeId"].as_str())
        .unwrap_or_else(|| {
            panic!(
                "case DescribeDomainNodes({name:?}): expected a data node to maintain, got {:?}",
                nodes.body
            )
        })
        .to_string()
}

/// The statuses this service reports an action UNDER WAY in, which a polling client keeps
/// waiting on — every other reported status is terminal by contrast with these.
const NON_TERMINAL: [&str; 2] = [MAINTENANCE_STATUS_PENDING, MAINTENANCE_STATUS_IN_PROGRESS];

/// RULE: a started node maintenance action is addressed by the `MaintenanceId` the accepting
/// call answers with, and the clock walks it to the terminal status this service reports a
/// finished action with — read by NOTHING but `GetDomainMaintenanceStatus` — which
/// `ListDomainMaintenances` then reports that same action under.
#[tokio::test]
async fn a_started_action_reaches_a_terminal_status_for_a_client_that_only_polls_it() {
    let emulator = Verified::new();
    let domain = "polled-maintenance";
    settled_domain(
        &emulator,
        domain,
        "OpenSearch_2.11",
        json!({ "InstanceType": "t3.small.search", "InstanceCount": 3 }),
    )
    .await;
    let node = a_data_node(&emulator, domain).await;

    // Every action the model publishes, so no one of them is finished by being read and none
    // is left running for ever.
    for action in MAINTENANCE_TYPES {
        let started = emulator
            .call(
                "POST",
                &format!("{PREFIX}/opensearch/domain/{domain}/domainMaintenance"),
                Some(json!({ "Action": action, "NodeId": &node })),
            )
            .await;
        assert_eq!(
            started.status, 200,
            "case StartDomainMaintenance({action}): expected 200, got {} with {:?}",
            started.status, started.body
        );
        // The id the ANSWER carries is what a client addresses the action by: an answer that
        // carries none leaves a polling client with nothing to read.
        let maintenance_id = started.body["MaintenanceId"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        assert!(
            !maintenance_id.is_empty(),
            "case StartDomainMaintenance({action}): expected the accepted action's id in the \
             answer, got {:?}",
            started.body
        );

        // NOTHING but the status read: the action finishes on the clock, so a client that
        // issues no further step still reads it finished.
        let read = &format!(
            "{PREFIX}/opensearch/domain/{domain}/domainMaintenance?maintenanceId={maintenance_id}"
        );
        let deadline = Instant::now() + WAIT_DEADLINE;
        let mut seen: Vec<String> = Vec::new();
        let terminal = loop {
            let answer = emulator.call("GET", read, None).await;
            assert_eq!(
                answer.status, 200,
                "case GetDomainMaintenanceStatus({action}): expected 200, got {} with {:?}",
                answer.status, answer.body
            );
            let status = answer.body["Status"].as_str().unwrap_or_default().to_string();
            assert!(
                !status.is_empty(),
                "case GetDomainMaintenanceStatus({action}): expected a status, got {:?}",
                answer.body
            );
            if seen.last() != Some(&status) {
                seen.push(status.clone());
            }
            if !NON_TERMINAL.contains(&status.as_str()) {
                break answer;
            }
            assert!(
                Instant::now() < deadline,
                "case GetDomainMaintenanceStatus({action}): the action never left the statuses \
                 it is under way in, the reads saw {seen:?}"
            );
            tokio::time::sleep(LOOK_AGAIN).await;
        };

        assert_eq!(
            (
                terminal.body["Status"].as_str(),
                terminal.body["Action"].as_str(),
                terminal.body["NodeId"].as_str(),
            ),
            (
                Some(MAINTENANCE_STATUS_SUCCESS),
                Some(action),
                Some(node.as_str()),
            ),
            "case GetDomainMaintenanceStatus({action}): expected the action and node the \
             request named, finished, got {:?}",
            terminal.body
        );
        // The walk is DATED: the instant the status last moved is at or after the instant the
        // action was created, whichever read happened to observe it.
        let created_at = terminal.body["CreatedAt"].as_f64().unwrap_or_default();
        let updated_at = terminal.body["UpdatedAt"].as_f64().unwrap_or_default();
        assert!(
            created_at > 0.0 && updated_at >= created_at,
            "case GetDomainMaintenanceStatus({action}): expected the record's own instants, got \
             {:?}",
            terminal.body
        );

        // And the listing reports that same action under that same status, so a client that
        // read one and narrows the other cannot be told two different things.
        let listed = emulator
            .call(
                "GET",
                &format!("{PREFIX}/opensearch/domain/{domain}/domainMaintenances"),
                None,
            )
            .await;
        assert_eq!(
            listed.status, 200,
            "case ListDomainMaintenances({action}): expected 200, got {} with {:?}",
            listed.status, listed.body
        );
        let row = listed.body["DomainMaintenances"]
            .as_array()
            .unwrap_or(&Vec::new())
            .iter()
            .find(|row| row["MaintenanceId"].as_str() == Some(maintenance_id.as_str()))
            .cloned()
            .unwrap_or_else(|| {
                panic!(
                    "case ListDomainMaintenances({action}): expected the started action to be \
                     listed, got {:?}",
                    listed.body
                )
            });
        assert_eq!(
            (row["Status"].as_str(), row["Action"].as_str(), row["NodeId"].as_str()),
            (
                Some(MAINTENANCE_STATUS_SUCCESS),
                Some(action),
                Some(node.as_str()),
            ),
            "case ListDomainMaintenances({action}): expected the same terminal record the \
             status read reports, got {row:?}"
        );
    }
}

/// One analysis-component name a case writes: the name, and whether the domain's cluster can
/// be handed it.
struct NameRow {
    case: &'static str,
    name: &'static str,
    nameable: bool,
}

/// The names the rows below define an analyzer under: names made of what the cluster takes,
/// and names carrying a character outside ASCII — several scripts, and a name that is ASCII
/// everywhere but one character, so the rule is about the characters rather than one value.
const NAME_ROWS: [NameRow; 6] = [
    NameRow { case: "an ASCII name", name: "s2r_custom_analyzer", nameable: true },
    NameRow { case: "an ASCII name with digits", name: "analyzer_2", nameable: true },
    NameRow { case: "Han characters", name: "自定义分析器", nameable: false },
    NameRow { case: "Cyrillic characters", name: "анализатор", nameable: false },
    NameRow {
        case: "a Latin letter with a diacritic",
        name: "analyseur_français",
        nameable: false,
    },
    NameRow {
        case: "one non-ASCII character in an ASCII name",
        name: "s2r_analyzer_é",
        nameable: false,
    },
];

/// The schema a row writes: one custom analyzer defined under `name`, and a field mapping that
/// REFERS to it by that name — which is how a client writes a custom analyzer.
fn analyzer_schema(name: &str) -> Value {
    json!({
        "settings": {
            "index": {
                "analysis": {
                    "analyzer": { name: { "type": "custom", "tokenizer": "standard" } }
                }
            }
        },
        "mappings": { "properties": { "title": { "type": "text", "analyzer": name } } }
    })
}

/// RULE: an index's analysis settings define a component BY NAME, and that name decides the
/// answer an index write earns: a name the cluster can be handed is accepted and the index
/// round-trips through the whole index-management family, while a name carrying a character
/// outside ASCII is the domain's own dependency failure — sustained across retries, with
/// nothing stored.
#[tokio::test]
async fn an_analysis_component_name_decides_which_answer_an_index_write_earns() {
    let emulator = Verified::new();
    let domain = "polled-index-names";
    settled_domain(
        &emulator,
        domain,
        INDEX_MANAGEMENT_ENGINE_VERSION,
        json!({ "InstanceType": "t3.small.search", "InstanceCount": 1 }),
    )
    .await;

    for (index, row) in NAME_ROWS.iter().enumerate() {
        let name = format!("s2r-index-{index}");
        let schema = analyzer_schema(row.name);
        let write = format!("{PREFIX}/opensearch/domain/{domain}/index");
        let body = json!({ "IndexName": &name, "IndexSchema": &schema });
        let create = || emulator.call("POST", &write, Some(body.clone()));
        let read = format!("{PREFIX}/opensearch/domain/{domain}/index/{name}");

        if !row.nameable {
            // SUSTAINED: a dependency failure a client retries earns the same answer, and the
            // index is never there to read.
            for attempt in 0..SUSTAINED_ATTEMPTS {
                let refused = create().await;
                assert_eq!(
                    (refused.status, refused.code().as_str()),
                    (424, "DependencyFailureException"),
                    "case {} / attempt {attempt}: expected the dependency failure of the domain \
                     the index is built on, got {} with {:?}",
                    row.case,
                    refused.status,
                    refused.body
                );
                assert_eq!(
                    refused.message(),
                    DOMAIN_UNAVAILABLE,
                    "case {} / attempt {attempt}: expected this service's dependency sentence, \
                     got {:?}",
                    row.case,
                    refused.body
                );
            }
            let absent = emulator.call("GET", &read, None).await;
            assert_eq!(
                absent.code(),
                "ResourceNotFoundException",
                "case {}: a refused create stores nothing, so the name resolves to no index, \
                 got {} with {:?}",
                row.case,
                absent.status,
                absent.body
            );
            assert_eq!(
                absent.message(),
                format!("Resource index {name} does not exist"),
                "case {}: expected the not-found wording this service states for an index, got \
                 {:?}",
                row.case,
                absent.body
            );
            continue;
        }

        // A name the cluster takes: accepted, and the whole family answers for the index.
        let created = create().await;
        assert_eq!(
            (created.status, created.body["Status"].as_str()),
            (200, Some(INDEX_STATUS_CREATED)),
            "case {}: expected the create to be accepted, got {} with {:?}",
            row.case,
            created.status,
            created.body
        );

        let round_trip = emulator.call("GET", &read, None).await;
        assert_eq!(
            round_trip.status, 200,
            "case {}: expected 200 from GetIndex, got {} with {:?}",
            row.case, round_trip.status, round_trip.body
        );
        let reported = round_trip.body["IndexSchema"][&name].clone();
        assert_eq!(
            reported["settings"]["index"]["analysis"]["analyzer"][row.name]["tokenizer"].as_str(),
            Some("standard"),
            "case {}: expected the analyzer the write defined, got {reported:?}",
            row.case
        );
        assert_eq!(
            reported["mappings"]["properties"]["title"]["analyzer"].as_str(),
            Some(row.name),
            "case {}: expected the field's own analyzer to be preserved, got {reported:?}",
            row.case
        );

        let updated = emulator
            .call(
                "PUT",
                &read,
                Some(json!({
                    "IndexSchema": {
                        "mappings": { "properties": { "body": { "type": "keyword" } } }
                    }
                })),
            )
            .await;
        assert_eq!(
            (updated.status, updated.body["Status"].as_str()),
            (200, Some(INDEX_STATUS_UPDATED)),
            "case {}: expected a mappings-only update to be accepted, got {} with {:?}",
            row.case,
            updated.status,
            updated.body
        );

        let deleted = emulator.call("DELETE", &read, None).await;
        assert_eq!(
            (deleted.status, deleted.body["Status"].as_str()),
            (200, Some(INDEX_STATUS_DELETED)),
            "case {}: expected the delete to be accepted, got {} with {:?}",
            row.case,
            deleted.status,
            deleted.body
        );

        let gone = emulator.call("GET", &read, None).await;
        assert_eq!(
            gone.code(),
            "ResourceNotFoundException",
            "case {}: a deleted index resolves to nothing, got {} with {:?}",
            row.case,
            gone.status,
            gone.body
        );
        assert_eq!(
            gone.message(),
            format!("Resource index {name} does not exist"),
            "case {}: expected the not-found wording this service states for an index, got {:?}",
            row.case,
            gone.body
        );
    }
}
