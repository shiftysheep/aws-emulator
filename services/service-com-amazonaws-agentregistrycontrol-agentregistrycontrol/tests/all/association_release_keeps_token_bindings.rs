// SPDX-License-Identifier: CC0-1.0

//! What a release of a publisher association does to the `@idempotencyToken` bindings this
//! service remembers, driven over HTTP through the real router so every assertion reads the
//! bytes a client would.
//!
//! The rule under test: a remembered idempotent answer is forgotten only when the resource
//! that answer names is itself gone, so a call that removes some OTHER resource leaves it
//! alone — `clientToken` is an `@idempotencyToken`
//! (`smithy_query(query="operation", operation="CreateRegistryRecord")`), and "if this token
//! matches a previous request, the service ignores the request, but does not return an
//! error", for as long as the resource that request created is there. A publisher
//! association is addressed by the ARN of the registry record it binds
//! (`smithy_query(query="operation", operation="DisassociatePublisher")`), and releasing it
//! removes the association and nothing else: the record outlives it, so the call that
//! created the record still replays, and so does the call that created the registry the
//! record lives in.
//!
//! Its boundary is tested too: deleting the RECORD does take the record's binding with it,
//! because then the resource the remembered answer names really is gone.
//!
//! Both tests assert over a TABLE whose rows differ along what the rule generalises over:
//! the record's `RecordType`, and whether the released record carried no association at
//! all, one waiting for a curator, or one a curator had already decided.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The region in the test's SigV4 credential scope.
const REGION: &str = "us-west-2";

/// A signed-looking request, so the router resolves this service's signing name
/// (`agent-registry`). The signature itself is never checked: the test router runs with
/// authentication off.
const AUTHORIZATION: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDTESTAGENTREGISTRY/20260101/us-west-2/agent-registry/aws4_request, \
     SignedHeaders=host;x-amz-date, Signature=0123456789abcdef";

/// How long a wait for a transition the clock owes may take before the test gives up.
/// Generous on purpose: the test waits for the CONDITION, so a loaded or slow host only
/// polls more times.
const TRANSITION_DEADLINE: Duration = Duration::from_secs(30);

/// How long the poll loop pauses between two looks at a resource.
const POLL_INTERVAL: Duration = Duration::from_millis(20);

/// One HTTP answer, reduced to what these tests assert on.
struct Reply {
    status: u16,
    body: Value,
    /// The wire error code (`x-amzn-errortype`), present only on a failure.
    error_code: Option<String>,
}

impl Reply {
    fn str_field(&self, name: &str) -> &str {
        self.body[name].as_str().unwrap_or_default()
    }
}

fn router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_agentregistrycontrol_agentregistrycontrol::EmulatedService::new(
            engine,
        ),
    );
    router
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

/// Percent-encode a path segment the way an SDK encodes a non-greedy `@httpLabel`.
fn encode_label(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len());
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() {
            encoded.push(byte as char);
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}

fn id_of(arn: &str) -> &str {
    arn.rsplit('/').next().unwrap_or(arn)
}

/// A client token of `ClientToken`'s shape (`@length 33..256`,
/// `^[a-zA-Z0-9](-*[a-zA-Z0-9]){0,256}$`), derived from `seed` so each row uses its own.
fn token(seed: &str) -> String {
    let padded = format!("{seed}{}", "0".repeat(40));
    padded[..40].to_string()
}

/// A `descriptors` value per `RecordType`
/// (`smithy_query(query="shape", shape="Descriptors")`).
fn descriptors_for(record_type: &str) -> Value {
    match record_type {
        "MCP" => json!({
            "mcpServer": {
                "data": r#"{"name":"com.example/checkout","description":"Checkout tools","version":"1.4.2"}"#,
                "dataSchemaVersion": "2025-06-18"
            }
        }),
        "AGENT" => {
            json!({ "a2aAgentCard": { "data": "{\"name\":\"checkout\"}", "dataSchemaVersion": "0.2.1" } })
        }
        "SKILL" => json!({ "agentSkillsDefinition": { "data": "{\"skills\":[]}" } }),
        _ => json!({ "custom": { "data": "{\"anything\":true}" } }),
    }
}

/// Look at a resource until `reached` holds for the answer, or give up at the deadline. The
/// wait is on the CONDITION — a transition the clock owes — never on a fixed span.
async fn waiting_for<F>(router: &MultiServiceRouter, case: &str, path: String, reached: F) -> Reply
where
    F: Fn(&Reply) -> bool,
{
    let started = Instant::now();
    loop {
        let reply = call(router, "GET", &path, None).await;
        if reached(&reply) {
            return reply;
        }
        assert!(
            started.elapsed() < TRANSITION_DEADLINE,
            "case {case:?}: the resource at {path} never got there, last answer {} {:?}",
            reply.status,
            reply.body
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Create a registry that auto-approves submissions, under the given `clientToken`, and
/// wait for the creation the clock owes. Returns its id and the body it was created with,
/// so the create can be replayed.
async fn ready_registry(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    client_token: &str,
) -> (String, Value) {
    let body = json!({
        "name": name,
        "approvalConfiguration": { "autoApprovalRules": ["APPROVE_ALL"] },
        "clientToken": client_token
    });
    let created = call(router, "POST", "/registries", Some(body.clone())).await;
    assert_eq!(
        created.status, 202,
        "case {case:?}: CreateRegistry answers the modelled 202, got {} {:?}",
        created.status, created.body
    );
    let registry_id = id_of(created.str_field("registryArn")).to_string();
    waiting_for(router, case, format!("/registries/{registry_id}"), |reply| {
        reply.str_field("status") == "READY"
    })
    .await;
    (registry_id, body)
}

/// Create a publisher for `domain` and wait for the domain verification the clock owes.
/// Returns its ARN.
async fn active_publisher(router: &MultiServiceRouter, case: &str, domain: &str) -> String {
    let created = call(
        router,
        "POST",
        "/publishers",
        Some(json!({ "value": { "domain": domain } })),
    )
    .await;
    assert_eq!(
        created.status, 201,
        "case {case:?}: CreatePublisher answers 201, got {} {:?}",
        created.status, created.body
    );
    let publisher_arn = created.str_field("publisherArn").to_string();
    waiting_for(
        router,
        case,
        format!("/publishers/{}", encode_label(&publisher_arn)),
        |reply| reply.str_field("status") == "ACTIVE",
    )
    .await;
    publisher_arn
}

/// Bring a record to `APPROVED`, the status it has to be in to be associated with a
/// publisher.
async fn approve(router: &MultiServiceRouter, case: &str, registry_id: &str, record_id: &str) {
    let record_path = format!("/registries/{registry_id}/records/{record_id}");
    waiting_for(router, case, record_path.clone(), |reply| {
        reply.str_field("status") == "DRAFT"
    })
    .await;
    let submitted = call(
        router,
        "POST",
        &format!("/registries/{registry_id}/records/{record_id}/submit-for-approval"),
        None,
    )
    .await;
    assert_eq!(
        submitted.status, 202,
        "case {case:?}: SubmitRegistryRecordForApproval answers 202, got {} {:?}",
        submitted.status, submitted.body
    );
    waiting_for(router, case, record_path, |reply| {
        reply.str_field("status") == "APPROVED"
    })
    .await;
}

/// What the record carried when its association was released.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Carried {
    /// No association at all — "disassociating a registry record that has no association
    /// succeeds".
    Nothing,
    /// An association waiting for a curator.
    PendingAssociation,
    /// An association a curator has already decided.
    DecidedAssociation,
}

/// One row of the tables below.
struct Case {
    case: &'static str,
    name: &'static str,
    record_type: &'static str,
    carried: Carried,
}

/// The rows both tests run: they differ along the record's type and along what the record
/// carried when the removal under test was called.
fn cases() -> Vec<Case> {
    vec![
        Case {
            case: "a CUSTOM record that was never associated",
            name: "never-associated",
            record_type: "CUSTOM",
            carried: Carried::Nothing,
        },
        Case {
            case: "an MCP record whose association waits for a curator",
            name: "pending-association",
            record_type: "MCP",
            carried: Carried::PendingAssociation,
        },
        Case {
            case: "an AGENT record whose association a curator decided",
            name: "decided-association",
            record_type: "AGENT",
            carried: Carried::DecidedAssociation,
        },
    ]
}

/// Create a record under `client_token`, and bring it to whatever `carried` says it holds
/// when the removal under test is called. Returns the create's body and its answer.
async fn record_carrying(
    router: &MultiServiceRouter,
    row: &Case,
    registry_id: &str,
    publisher_arn: &str,
    client_token: &str,
) -> (Value, Reply) {
    let body = json!({
        "name": row.name,
        "recordType": row.record_type,
        "descriptors": descriptors_for(row.record_type),
        "clientToken": client_token
    });
    let created = call(
        router,
        "POST",
        &format!("/registries/{registry_id}/records"),
        Some(body.clone()),
    )
    .await;
    assert_eq!(
        created.status, 202,
        "case {:?}: CreateRegistryRecord answers the modelled 202, got {} {:?}",
        row.case, created.status, created.body
    );
    let record_arn = created.str_field("recordArn").to_string();

    if row.carried != Carried::Nothing {
        approve(router, row.case, registry_id, id_of(&record_arn)).await;
        let associated = call(
            router,
            "POST",
            "/associations",
            Some(json!({ "recordArn": record_arn, "publisherArn": publisher_arn })),
        )
        .await;
        assert_eq!(
            associated.status, 201,
            "case {:?}: AssociatePublisher answers 201, got {} {:?}",
            row.case, associated.status, associated.body
        );
    }
    if row.carried == Carried::DecidedAssociation {
        let decided = call(
            router,
            "PATCH",
            &format!("/associations/{record_arn}"),
            Some(json!({
                "approvalStatus": "APPROVED",
                "approvalStatusReason": "reviewed by the catalog team"
            })),
        )
        .await;
        assert_eq!(
            decided.status, 200,
            "case {:?}: UpdatePublisherAssociationApprovalStatus answers 200, got {} {:?}",
            row.case, decided.status, decided.body
        );
    }

    (body, created)
}

#[tokio::test]
async fn releasing_an_association_keeps_what_the_creates_answered() {
    let router = router();
    let registry_token = token("registry-keeps-its-binding");
    let (registry_id, registry_body) = ready_registry(
        &router,
        "the parent registry",
        "release-keeps-bindings",
        &registry_token,
    )
    .await;
    let publisher_arn = active_publisher(&router, "the publisher", "example.test").await;

    for row in cases() {
        let client_token = token(row.name);
        let (body, created) =
            record_carrying(&router, &row, &registry_id, &publisher_arn, &client_token).await;
        let record_arn = created.str_field("recordArn").to_string();
        let created_status = created.str_field("status").to_string();

        let released = call(
            &router,
            "DELETE",
            &format!("/associations/{record_arn}"),
            None,
        )
        .await;
        assert_eq!(
            released.status, 204,
            "case {:?}: DisassociatePublisher answers the modelled 204, got {} {:?}",
            row.case, released.status, released.body
        );

        // The record is still there, so the token that created it still names it: a replay
        // is ignored and answered with what the first call answered.
        let replay = call(
            &router,
            "POST",
            &format!("/registries/{registry_id}/records"),
            Some(body.clone()),
        )
        .await;
        assert_eq!(
            replay.status, 202,
            "case {:?}: the create replays rather than failing, got {} {:?}",
            row.case, replay.status, replay.body
        );
        assert_eq!(
            (replay.str_field("recordArn"), replay.str_field("status")),
            (record_arn.as_str(), created_status.as_str()),
            "case {:?}: a replay answers what the first call answered ({record_arn}, \
             {created_status}), got {:?}",
            row.case,
            replay.body
        );

        // And it created no second record: the name is still held by exactly one record, so
        // the same request under ANOTHER token is the duplicate-name conflict.
        let mut other = body.clone();
        other["clientToken"] = Value::from(token(&format!("other-{}", row.name)));
        let duplicate = call(
            &router,
            "POST",
            &format!("/registries/{registry_id}/records"),
            Some(other),
        )
        .await;
        assert_eq!(
            (duplicate.status, duplicate.error_code.as_deref()),
            (409, Some("ConflictException")),
            "case {:?}: the replay created no second record, so the name is still taken, \
             got {} {:?}",
            row.case,
            duplicate.status,
            duplicate.body
        );

        // The record the replay named reads back, which is what makes the answer a real
        // one rather than a remembered ARN naming nothing.
        let read = call(
            &router,
            "GET",
            &format!("/registries/{registry_id}/records/{}", id_of(&record_arn)),
            None,
        )
        .await;
        assert_eq!(
            read.status, 200,
            "case {:?}: the record the replay answered is readable, got {} {:?}",
            row.case, read.status, read.body
        );

        // The association itself is gone, so associating the record again is a fresh
        // association rather than a refusal.
        if row.carried != Carried::Nothing {
            let again = call(
                &router,
                "POST",
                "/associations",
                Some(json!({ "recordArn": record_arn, "publisherArn": publisher_arn })),
            )
            .await;
            assert_eq!(
                again.status, 201,
                "case {:?}: the released record can be associated again, got {} {:?}",
                row.case, again.status, again.body
            );
        }
    }

    // A record's ARN continues its registry's, and the registry is no more removed by a
    // release than the record is: the create that minted it still replays its own answer.
    let registry_replay = call(&router, "POST", "/registries", Some(registry_body)).await;
    assert_eq!(
        (
            registry_replay.status,
            id_of(registry_replay.str_field("registryArn"))
        ),
        (202, registry_id.as_str()),
        "case \"the parent registry\": CreateRegistry still replays its own answer, got {} {:?}",
        registry_replay.status,
        registry_replay.body
    );
}

#[tokio::test]
async fn deleting_the_record_forgets_what_its_create_answered() {
    let router = router();
    let registry_token = token("registry-outlives-its-records");
    let (registry_id, registry_body) = ready_registry(
        &router,
        "the parent registry",
        "delete-forgets-bindings",
        &registry_token,
    )
    .await;
    let publisher_arn = active_publisher(&router, "the publisher", "example.test").await;

    for row in cases() {
        let client_token = token(row.name);
        let (body, created) =
            record_carrying(&router, &row, &registry_id, &publisher_arn, &client_token).await;
        let record_arn = created.str_field("recordArn").to_string();
        let record_id = id_of(&record_arn).to_string();

        let deleted = call(
            &router,
            "DELETE",
            &format!("/registries/{registry_id}/records/{record_id}"),
            None,
        )
        .await;
        assert_eq!(
            deleted.status, 200,
            "case {:?}: DeleteRegistryRecord answers the modelled 200, got {} {:?}",
            row.case, deleted.status, deleted.body
        );

        // The record the remembered answer named is gone, so the token names nothing: the
        // same request creates afresh rather than answering with a deleted record.
        let after = call(
            &router,
            "POST",
            &format!("/registries/{registry_id}/records"),
            Some(body),
        )
        .await;
        assert_eq!(
            after.status, 202,
            "case {:?}: the create after the delete answers 202, got {} {:?}",
            row.case, after.status, after.body
        );
        assert_ne!(
            after.str_field("recordArn"),
            record_arn,
            "case {:?}: the create mints a new record rather than replaying the deleted \
             {record_arn}, got {:?}",
            row.case,
            after.body
        );
        let gone = call(
            &router,
            "GET",
            &format!("/registries/{registry_id}/records/{record_id}"),
            None,
        )
        .await;
        assert_eq!(
            (gone.status, gone.error_code.as_deref()),
            (404, Some("ResourceNotFoundException")),
            "case {:?}: the deleted record is gone, got {} {:?}",
            row.case,
            gone.status,
            gone.body
        );
    }

    // The registry outlives its records, so its own create still replays.
    let registry_replay = call(&router, "POST", "/registries", Some(registry_body)).await;
    assert_eq!(
        (
            registry_replay.status,
            id_of(registry_replay.str_field("registryArn"))
        ),
        (202, registry_id.as_str()),
        "case \"the parent registry\": CreateRegistry still replays its own answer, got {} {:?}",
        registry_replay.status,
        registry_replay.body
    );
}
