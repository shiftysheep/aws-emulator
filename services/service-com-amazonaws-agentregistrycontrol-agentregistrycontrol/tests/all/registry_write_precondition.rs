// SPDX-License-Identifier: CC0-1.0

//! The one precondition every WRITE of this service is held to, driven over HTTP through the
//! real router so every assertion reads the bytes a client would.
//!
//! The rule under test: a registry becomes usable once it reaches `READY`
//! (`smithy_query(query="shape", shape="RegistryStatus")`), so an operation that writes a
//! registry or one of the records it holds is accepted only while the registry is in that
//! status, and is otherwise refused with the modelled `ConflictException` (errorKind client,
//! httpError 409) naming the status the registry IS in — whether the registry is still being
//! created, is being deleted, or is carrying out an update. A refused write stores nothing.
//!
//! The rule generalises over the WRITE, so the rows span the operations that reach a record
//! of a registry — `QuarantineRegisteredWorkload`, `UnquarantineRegisteredWorkload` and
//! `DeleteRegistryRecord` — and, for each, over every status a registry can be in when the
//! write arrives. The operations that already held themselves to it (a registry patch, a
//! record create, a record edit, a record status change and a submission) have their own
//! suites; what they share with these is the one rule stated in
//! `crate::state::registry_accepts_writes`.
//!
//! A write that names a record the registry does not hold is a `ResourceNotFoundException`
//! whatever status the registry is in: the resources a request addresses resolve before the
//! state they are in is held against it.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_com_amazonaws_agentregistrycontrol_agentregistrycontrol::state as control;
use smithy_server_runtime::MultiServiceRouter;

/// The region in the test's SigV4 credential scope; every minted ARN carries it.
const REGION: &str = "us-west-2";

/// A signed-looking request, so the router resolves this service's signing name
/// (`agent-registry`). The signature itself is never checked: the test router runs with
/// authentication off.
const AUTHORIZATION: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDTESTAGENTREGISTRY/20260101/us-west-2/agent-registry/aws4_request, \
     SignedHeaders=host;x-amz-date, Signature=0123456789abcdef";

/// How long a wait for a transition the clock owes may take before a test gives up. Generous
/// on purpose: the wait is on the CONDITION, so a loaded host only polls more times.
const TRANSITION_DEADLINE: Duration = Duration::from_secs(30);

/// How long a poll loop pauses between two looks at a resource.
const POLL_INTERVAL: Duration = Duration::from_millis(20);

/// Every status a registry can be in when a write arrives, with whether a write is accepted
/// then. The catalogue is `RegistryStatus`'s own (`smithy_query(query="shape",
/// shape="RegistryStatus")`); only `READY` takes a write.
const REGISTRY_STATUS_ROWS: [(&str, &str, bool); 4] = [
    (
        "a registry still being created",
        control::REGISTRY_CREATING,
        false,
    ),
    (
        "a registry whose update is still being processed",
        control::REGISTRY_UPDATING,
        false,
    ),
    (
        "a registry being deleted",
        control::REGISTRY_DELETING,
        false,
    ),
    ("a usable registry", control::REGISTRY_READY, true),
];

/// One HTTP answer, reduced to what these tests assert on.
struct Reply {
    status: u16,
    body: Value,
    /// The wire error code (`x-amzn-errortype`), present only on a failure.
    error_code: Option<String>,
}

impl Reply {
    fn field(&self, name: &str) -> &Value {
        &self.body[name]
    }

    fn str_field(&self, name: &str) -> &str {
        self.body[name].as_str().unwrap_or_default()
    }

    fn message(&self) -> &str {
        self.str_field("message")
    }
}

/// The router and the engine behind it, so a test can put a registry into a status only this
/// service's own asynchronous work reaches.
fn router() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_agentregistrycontrol_agentregistrycontrol::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    (router, engine)
}

async fn call(router: &MultiServiceRouter, method: &str, path: &str, body: Option<Value>) -> Reply {
    let payload = match &body {
        Some(value) => bytes::Bytes::from(serde_json::to_vec(value).expect("serializable body")),
        None => bytes::Bytes::new(),
    };
    let request = http::Request::builder()
        .method(method)
        .uri(format!(
            "https://agent-registry-control.{REGION}.amazonaws.com{path}"
        ))
        .header("authorization", AUTHORIZATION)
        .header("content-type", "application/json")
        .body(payload)
        .expect("a valid request");

    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let error_code = response
        .headers()
        .get("x-amzn-errortype")
        .and_then(|value| value.to_str().ok())
        .map(|value| value.rsplit('#').next().unwrap_or(value).to_string());
    let bytes = response.into_body();
    let body = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    Reply {
        status,
        body,
        error_code,
    }
}

fn id_of(arn: &str) -> &str {
    arn.rsplit('/').next().unwrap_or(arn)
}

async fn get_registry(router: &MultiServiceRouter, registry: &str) -> Reply {
    call(router, "GET", &format!("/registries/{registry}"), None).await
}

async fn get_record(router: &MultiServiceRouter, registry: &str, record: &str) -> Reply {
    call(
        router,
        "GET",
        &format!("/registries/{registry}/records/{record}"),
        None,
    )
    .await
}

async fn quarantine(
    router: &MultiServiceRouter,
    registry: &str,
    record: &str,
    reason: &str,
) -> Reply {
    call(
        router,
        "POST",
        &format!("/registries/{registry}/records/{record}/quarantine"),
        Some(json!({ "reason": reason })),
    )
    .await
}

async fn unquarantine(router: &MultiServiceRouter, registry: &str, record: &str) -> Reply {
    call(
        router,
        "POST",
        &format!("/registries/{registry}/records/{record}/unquarantine"),
        None,
    )
    .await
}

async fn delete_record(router: &MultiServiceRouter, registry: &str, record: &str) -> Reply {
    call(
        router,
        "DELETE",
        &format!("/registries/{registry}/records/{record}"),
        None,
    )
    .await
}

/// Look at a registry until it reports `wanted`, or give up at the deadline. The wait is on
/// the CONDITION — a transition the clock owes — never on a fixed span.
async fn registry_reaching(router: &MultiServiceRouter, case: &str, registry: &str, wanted: &str) {
    let started = Instant::now();
    loop {
        let reply = get_registry(router, registry).await;
        if reply.str_field("status") == wanted {
            return;
        }
        assert!(
            started.elapsed() < TRANSITION_DEADLINE,
            "case {case:?}: the registry never reached {wanted}, last answer {} {:?}",
            reply.status,
            reply.body
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Look at a record until its lifecycle status is `wanted`, or give up at the deadline.
async fn record_reaching(
    router: &MultiServiceRouter,
    case: &str,
    registry: &str,
    record: &str,
    wanted: &str,
) {
    let started = Instant::now();
    loop {
        let reply = get_record(router, registry, record).await;
        if reply.str_field("status") == wanted {
            return;
        }
        assert!(
            started.elapsed() < TRANSITION_DEADLINE,
            "case {case:?}: the record never reached {wanted}, last answer {} {:?}",
            reply.status,
            reply.body
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Look at a record until its workload reports quarantine status `wanted`.
async fn quarantine_reaching(
    router: &MultiServiceRouter,
    case: &str,
    registry: &str,
    record: &str,
    wanted: &str,
) {
    let started = Instant::now();
    loop {
        let reply = get_record(router, registry, record).await;
        if reply.str_field("quarantineStatus") == wanted {
            return;
        }
        assert!(
            started.elapsed() < TRANSITION_DEADLINE,
            "case {case:?}: the workload never reached quarantine status {wanted}, last answer \
             {} {:?}",
            reply.status,
            reply.body
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Create a registry and wait for the creation the clock owes. Answers its id.
async fn ready_registry(router: &MultiServiceRouter, case: &str, name: &str) -> String {
    let created = call(router, "POST", "/registries", Some(json!({ "name": name }))).await;
    assert_eq!(
        created.status, 202,
        "case {case:?}: CreateRegistry answers 202, got {} {:?}",
        created.status, created.body
    );
    let registry_id = id_of(created.str_field("registryArn")).to_string();
    registry_reaching(router, case, &registry_id, "READY").await;
    registry_id
}

/// Create a record and wait for the creation the clock owes, so it is `DRAFT`. Answers its id
/// and the ARN the create answered.
async fn draft_record(
    router: &MultiServiceRouter,
    case: &str,
    registry_id: &str,
    name: &str,
) -> (String, String) {
    let created = call(
        router,
        "POST",
        &format!("/registries/{registry_id}/records"),
        Some(json!({
            "name": name,
            "recordType": "CUSTOM",
            "descriptors": { "custom": { "data": "{\"anything\":true}" } },
        })),
    )
    .await;
    assert_eq!(
        created.status, 202,
        "case {case:?}: CreateRegistryRecord answers 202, got {} {:?}",
        created.status, created.body
    );
    let record_arn = created.str_field("recordArn").to_string();
    let record_id = id_of(&record_arn).to_string();
    record_reaching(router, case, registry_id, &record_id, "DRAFT").await;
    (record_id, record_arn)
}

/// Put a registry into `status` directly in this service's store: only this service's own
/// asynchronous work reaches `CREATING` and `DELETING`, and none of the transient statuses
/// lasts long enough for a test to address the registry's records while it holds.
fn set_registry_status(engine: &Arc<engine::InMemoryEngine>, registry_id: &str, status: &str) {
    let state =
        engine.state::<control::ComAmazonawsAgentregistrycontrolAgentregistrycontrolState>();
    let mut state = state.lock();
    let registry = state
        .registries
        .get_mut(registry_id)
        .expect("the registry the suite created");
    registry.status = status.to_string();
    registry.pending = None;
}

/// What a refusal over the registry's status must be: the modelled 409 `ConflictException`
/// whose message names the status the registry is in and the status it has to reach.
fn assert_not_ready_refusal(
    case: &str,
    answered: &Reply,
    registry_id: &str,
    registry_status: &str,
) {
    assert_eq!(
        (answered.status, answered.error_code.as_deref()),
        (409, Some("ConflictException")),
        "case {case:?}: expected the modelled 409 ConflictException, got {} {:?}",
        answered.status,
        answered.body
    );
    for expected in [registry_id, registry_status, control::REGISTRY_READY] {
        assert!(
            answered.message().contains(expected),
            "case {case:?}: the refusal names {expected}, got {:?}",
            answered.message()
        );
    }
}

#[tokio::test]
async fn a_quarantine_is_held_to_its_registry_being_ready() {
    let (router, engine) = router();
    let registry_id = ready_registry(&router, "quarantine gate", "quarantine-gate").await;

    for (index, (case, registry_status, accepted)) in REGISTRY_STATUS_ROWS.iter().enumerate() {
        // A workload is quarantined once, so each row gets a record of its own.
        let (record_id, _record_arn) =
            draft_record(&router, case, &registry_id, &format!("quarantined-{index}")).await;
        set_registry_status(&engine, &registry_id, registry_status);

        let answered = quarantine(&router, &registry_id, &record_id, "abuse report").await;
        if *accepted {
            assert_eq!(
                (answered.status, answered.str_field("quarantineStatus")),
                (202, "QUARANTINING"),
                "case {case:?}: an accepted quarantine reports the asynchronous status, got {} \
                 {:?}",
                answered.status,
                answered.body
            );
            quarantine_reaching(&router, case, &registry_id, &record_id, "QUARANTINED").await;
        } else {
            assert_not_ready_refusal(case, &answered, &registry_id, registry_status);
            // A refused quarantine wrote nothing: with the registry usable again the record
            // carries no quarantine status at all.
            set_registry_status(&engine, &registry_id, control::REGISTRY_READY);
            let read_back = get_record(&router, &registry_id, &record_id).await;
            assert!(
                read_back.field("quarantineStatus").is_null(),
                "case {case:?}: a refused quarantine leaves the stored record alone, got {:?}",
                read_back.body
            );
        }
    }
}

#[tokio::test]
async fn a_lift_of_a_quarantine_is_held_to_its_registry_being_ready() {
    let (router, engine) = router();
    let registry_id = ready_registry(&router, "lift gate", "lift-gate").await;
    let (record_id, _record_arn) = draft_record(&router, "lift gate", &registry_id, "lifted").await;
    let quarantined = quarantine(&router, &registry_id, &record_id, "abuse report").await;
    assert_eq!(
        quarantined.status, 202,
        "case \"quarantine the workload first\": got {} {:?}",
        quarantined.status, quarantined.body
    );
    quarantine_reaching(&router, "lift gate", &registry_id, &record_id, "QUARANTINED").await;

    for (case, registry_status, accepted) in REGISTRY_STATUS_ROWS {
        set_registry_status(&engine, &registry_id, registry_status);
        let answered = unquarantine(&router, &registry_id, &record_id).await;
        if accepted {
            assert_eq!(
                (answered.status, answered.str_field("quarantineStatus")),
                (202, "UNQUARANTINING"),
                "case {case:?}: an accepted lift reports the asynchronous status, got {} {:?}",
                answered.status,
                answered.body
            );
        } else {
            assert_not_ready_refusal(case, &answered, &registry_id, registry_status);
            // A refused lift wrote nothing: with the registry usable again the workload is
            // still in the quarantine it was put into.
            set_registry_status(&engine, &registry_id, control::REGISTRY_READY);
            let read_back = get_record(&router, &registry_id, &record_id).await;
            assert_eq!(
                read_back.str_field("quarantineStatus"),
                "QUARANTINED",
                "case {case:?}: a refused lift leaves the stored quarantine alone, got {:?}",
                read_back.body
            );
        }
    }
}

#[tokio::test]
async fn a_record_delete_is_held_to_its_registry_being_ready() {
    let (router, engine) = router();
    let registry_id = ready_registry(&router, "delete gate", "delete-gate").await;

    for (index, (case, registry_status, accepted)) in REGISTRY_STATUS_ROWS.iter().enumerate() {
        // A record is deleted once, so each row gets a record of its own.
        let (record_id, _record_arn) =
            draft_record(&router, case, &registry_id, &format!("doomed-{index}")).await;
        set_registry_status(&engine, &registry_id, registry_status);

        let answered = delete_record(&router, &registry_id, &record_id).await;
        if *accepted {
            assert_eq!(
                answered.status, 200,
                "case {case:?}: an accepted delete answers 200, got {} {:?}",
                answered.status, answered.body
            );
            let read_back = get_record(&router, &registry_id, &record_id).await;
            assert_eq!(
                read_back.status, 404,
                "case {case:?}: a deleted record is gone, got {} {:?}",
                read_back.status, read_back.body
            );
        } else {
            assert_not_ready_refusal(case, &answered, &registry_id, registry_status);
            // A refused delete removed nothing: with the registry usable again the record is
            // still there.
            set_registry_status(&engine, &registry_id, control::REGISTRY_READY);
            let read_back = get_record(&router, &registry_id, &record_id).await;
            assert_eq!(
                read_back.status, 200,
                "case {case:?}: a refused delete leaves the stored record alone, got {} {:?}",
                read_back.status, read_back.body
            );
        }
    }
}

#[tokio::test]
async fn a_write_addressing_an_unknown_record_is_not_found_whatever_the_registry_status() {
    let (router, engine) = router();
    let registry_id = ready_registry(&router, "resolution order", "resolution-order").await;
    // A well-formed `RecordIdentifier` (`^[a-zA-Z0-9]{12}$`) that names no record of the
    // registry, so the request fails on resolution rather than on validation.
    let unknown_record = "aaaa11112222";

    for (case, registry_status, _accepted) in REGISTRY_STATUS_ROWS {
        set_registry_status(&engine, &registry_id, registry_status);
        let writes: Vec<(&str, Reply)> = vec![
            (
                "QuarantineRegisteredWorkload",
                quarantine(&router, &registry_id, unknown_record, "abuse report").await,
            ),
            (
                "UnquarantineRegisteredWorkload",
                unquarantine(&router, &registry_id, unknown_record).await,
            ),
            (
                "DeleteRegistryRecord",
                delete_record(&router, &registry_id, unknown_record).await,
            ),
        ];
        for (operation, answered) in writes {
            assert_eq!(
                (answered.status, answered.error_code.as_deref()),
                (404, Some("ResourceNotFoundException")),
                "case {case:?} {operation}: a write naming an unknown record is the modelled \
                 404, got {} {:?}",
                answered.status,
                answered.body
            );
            assert!(
                answered.message().contains(unknown_record),
                "case {case:?} {operation}: the refusal names the record that resolved to \
                 nothing, got {:?}",
                answered.message()
            );
        }
    }
}
