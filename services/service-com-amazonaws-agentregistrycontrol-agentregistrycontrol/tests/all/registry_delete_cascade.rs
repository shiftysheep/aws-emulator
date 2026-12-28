// SPDX-License-Identifier: CC0-1.0

//! What `DeleteRegistry` does with the registry records a registry holds, driven over HTTP
//! through the real router so every assertion reads the bytes a client would.
//!
//! The rule under test: a delete the model documents as removing the resource ALONG WITH
//! the resources it contains takes the contents as no precondition — it is accepted whatever
//! lives under the resource (`smithy_query(query="doc", shape="DeleteRegistry")`: "Deletion
//! is asynchronous: the registry transitions to the DELETING status and is removed along
//! with its registry records"), answers the asynchronous status (HTTP 202, `status`
//! `DELETING`), and when the removal the clock owes comes due the resource and every child
//! under it are gone, releasing what named them.
//!
//! The rule is about the registry's CONTENTS, not about one record's shape, so the tests
//! assert it over a TABLE spanning what it generalises over: how many records the registry
//! holds, which `RecordType` each one is (`smithy_query(query="shape",
//! shape="RecordType")`), which `RegistryRecordStatus` they have reached, and whether the
//! delete addresses the registry by its bare id or by its ARN (both of which
//! `RegistryIdentifier`'s pattern admits).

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

/// How long the poll loop pauses between two looks at the resource.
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

/// Percent-encode a path segment the way an SDK encodes a non-greedy `@httpLabel`, so a
/// registry can also be addressed by its ARN (which carries `:` and `/`).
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

async fn create_registry(router: &MultiServiceRouter, body: Value) -> Reply {
    call(router, "POST", "/registries", Some(body)).await
}

async fn get_registry(router: &MultiServiceRouter, identifier: &str) -> Reply {
    call(
        router,
        "GET",
        &format!("/registries/{}", encode_label(identifier)),
        None,
    )
    .await
}

async fn delete_registry(router: &MultiServiceRouter, identifier: &str) -> Reply {
    call(
        router,
        "DELETE",
        &format!("/registries/{}", encode_label(identifier)),
        None,
    )
    .await
}

async fn create_record(router: &MultiServiceRouter, registry_id: &str, body: Value) -> Reply {
    call(
        router,
        "POST",
        &format!("/registries/{}/records", encode_label(registry_id)),
        Some(body),
    )
    .await
}

async fn get_record(router: &MultiServiceRouter, registry_id: &str, record_id: &str) -> Reply {
    call(
        router,
        "GET",
        &format!(
            "/registries/{}/records/{}",
            encode_label(registry_id),
            encode_label(record_id)
        ),
        None,
    )
    .await
}

async fn list_records(router: &MultiServiceRouter, registry_id: &str) -> Reply {
    call(
        router,
        "GET",
        &format!("/registries/{}/records", encode_label(registry_id)),
        None,
    )
    .await
}

async fn submit_record(router: &MultiServiceRouter, registry_id: &str, record_id: &str) -> Reply {
    call(
        router,
        "POST",
        &format!(
            "/registries/{}/records/{}/submit-for-approval",
            encode_label(registry_id),
            encode_label(record_id)
        ),
        None,
    )
    .await
}

/// Look at a registry until it reports `wanted`, or give up at the deadline. The wait is on
/// the CONDITION — a transition the clock owes — never on a fixed span.
async fn registry_reaching(
    router: &MultiServiceRouter,
    case: &str,
    registry_id: &str,
    wanted: &str,
) {
    let started = Instant::now();
    loop {
        let reply = get_registry(router, registry_id).await;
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

/// Look at a record until it reports `wanted`, or give up at the deadline.
async fn record_reaching(
    router: &MultiServiceRouter,
    case: &str,
    registry_id: &str,
    record_id: &str,
    wanted: &str,
) {
    let started = Instant::now();
    loop {
        let reply = get_record(router, registry_id, record_id).await;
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

/// Look at a registry until it is gone, or give up at the deadline: an accepted delete is
/// asynchronous, so the removal is owed by the clock.
async fn registry_gone(router: &MultiServiceRouter, case: &str, registry_id: &str) {
    let started = Instant::now();
    loop {
        let reply = get_registry(router, registry_id).await;
        if reply.status == 404 {
            assert_eq!(
                reply.error_code.as_deref(),
                Some("ResourceNotFoundException"),
                "case {case:?}: a removed registry reads as the modelled 404, got {:?}",
                reply.error_code
            );
            return;
        }
        assert!(
            started.elapsed() < TRANSITION_DEADLINE,
            "case {case:?}: the registry was never removed, last answer {} {:?}",
            reply.status,
            reply.body
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Create a registry from `body` and wait for the creation the clock owes. Returns its
/// registry id and the ARN the create answered.
async fn ready_registry(router: &MultiServiceRouter, case: &str, body: Value) -> (String, String) {
    let created = create_registry(router, body).await;
    assert_eq!(
        created.status, 202,
        "case {case:?}: CreateRegistry answers 202, got {} {:?}",
        created.status, created.body
    );
    let registry_arn = created.str_field("registryArn").to_string();
    let registry_id = id_of(&registry_arn).to_string();
    registry_reaching(router, case, &registry_id, "READY").await;
    (registry_id, registry_arn)
}

/// An MCP server definition a supported MCP server schema version accepts: the MCP server
/// descriptor's content is validated against that schema, so a record of this type carries a
/// named server with a description and a version.
const MCP_SERVER_DEFINITION: &str =
    r#"{"name":"com.example/checkout","description":"Checkout tools","version":"1.4.2"}"#;

/// A `descriptors` value per `RecordType`, so each row of a record table carries a
/// descriptor of its own shape. Member names are `Descriptors`' own
/// (`smithy_query(query="shape", shape="Descriptors")`).
fn descriptors_for(record_type: &str) -> Value {
    match record_type {
        "MCP" => {
            json!({ "mcpServer": { "data": MCP_SERVER_DEFINITION, "dataSchemaVersion": "2025-06-18" } })
        }
        "AGENT" => {
            json!({ "a2aAgentCard": { "data": "{\"name\":\"checkout\"}", "dataSchemaVersion": "0.2.1" } })
        }
        "SKILL" => json!({ "agentSkillsDefinition": { "data": "{\"skills\":[]}" } }),
        "GATEWAY" => {
            json!({ "http": { "source": { "fromUrl": { "url": "https://example.test/gateway" } } } })
        }
        _ => json!({ "custom": { "data": "{\"anything\":true}" } }),
    }
}

/// Create a record of `record_type` and wait for the creation the clock owes, so it is
/// `DRAFT`. Returns its record id.
async fn draft_record(
    router: &MultiServiceRouter,
    case: &str,
    registry_id: &str,
    name: &str,
    record_type: &str,
) -> String {
    let created = create_record(
        router,
        registry_id,
        json!({
            "name": name,
            "recordType": record_type,
            "descriptors": descriptors_for(record_type),
        }),
    )
    .await;
    assert_eq!(
        created.status, 202,
        "case {case:?}: CreateRegistryRecord answers 202, got {} {:?}",
        created.status, created.body
    );
    let record_id = id_of(created.str_field("recordArn")).to_string();
    record_reaching(router, case, registry_id, &record_id, "DRAFT").await;
    record_id
}

/// Assert `reply` is the accepted, asynchronous delete the model documents.
fn assert_accepted(case: &str, reply: &Reply) {
    assert_eq!(
        reply.status, 202,
        "case {case:?}: DeleteRegistry is accepted with 202, got {} {:?}",
        reply.status, reply.body
    );
    assert_eq!(
        reply.error_code, None,
        "case {case:?}: an accepted delete carries no error code, got {:?}",
        reply.error_code
    );
    assert_eq!(
        reply.str_field("status"),
        "DELETING",
        "case {case:?}: deletion is asynchronous, so the status is DELETING, got {:?}",
        reply.body
    );
}

/// One row of the table below: the registry to create, the records it comes to hold, and
/// how the delete addresses it.
struct Case {
    case: &'static str,
    /// The `CreateRegistry` body.
    registry: Value,
    /// `(name, recordType)` of each record created in the registry.
    records: Vec<(&'static str, &'static str)>,
    /// Submit each record for approval first, so the row's records sit past `DRAFT`.
    submit: bool,
    /// Address the registry by its ARN rather than by its bare id.
    by_arn: bool,
}

#[tokio::test]
async fn delete_registry_is_accepted_whatever_the_registry_holds() {
    let router = router();
    // Rows differ along how many records the registry holds, which record types they are,
    // which status they have reached, and whether the delete addresses the registry by its
    // bare id or by its ARN. `submit` sends each record for approval first, so the row's
    // records sit past `DRAFT`; the registry of the fifth row auto-approves a submission
    // (`APPROVE_ALL`), so that row's record reaches `APPROVED` rather than
    // `PENDING_APPROVAL`.
    let cases = vec![
        Case {
            case: "an empty registry",
            registry: json!({ "name": "holds-no-record" }),
            records: Vec::new(),
            submit: false,
            by_arn: false,
        },
        Case {
            case: "one CUSTOM record, registry by id",
            registry: json!({ "name": "holds-one-record" }),
            records: vec![("only-record", "CUSTOM")],
            submit: false,
            by_arn: false,
        },
        Case {
            case: "a record of every modelled type, registry by ARN",
            registry: json!({ "name": "holds-many-records" }),
            records: vec![
                ("mcp-record", "MCP"),
                ("agent-record", "AGENT"),
                ("custom-record", "CUSTOM"),
                ("skill-record", "SKILL"),
                ("gateway-record", "GATEWAY"),
            ],
            submit: false,
            by_arn: true,
        },
        Case {
            case: "a record awaiting manual approval, registry by id",
            registry: json!({ "name": "holds-pending-record" }),
            records: vec![("pending-record", "SKILL")],
            submit: true,
            by_arn: false,
        },
        Case {
            case: "an auto-approved record, registry by ARN",
            registry: json!({
                "name": "holds-approved-record",
                "approvalConfiguration": { "autoApprovalRules": ["APPROVE_ALL"] }
            }),
            records: vec![("approved-record", "MCP")],
            submit: true,
            by_arn: true,
        },
    ];

    for Case {
        case,
        registry,
        records,
        submit,
        by_arn,
    } in cases
    {
        let name = registry["name"].as_str().unwrap_or_default().to_string();
        let (registry_id, registry_arn) = ready_registry(&router, case, registry).await;
        let mut record_ids = Vec::new();
        for (record_name, record_type) in &records {
            let record_id =
                draft_record(&router, case, &registry_id, record_name, record_type).await;
            if submit {
                let submitted = submit_record(&router, &registry_id, &record_id).await;
                assert_eq!(
                    submitted.status, 202,
                    "case {case:?}: SubmitRegistryRecordForApproval answers 202, got {} {:?}",
                    submitted.status, submitted.body
                );
            }
            record_ids.push(record_id);
        }
        let label = if by_arn {
            registry_arn.clone()
        } else {
            registry_id.clone()
        };

        // The records are no precondition: the delete is accepted with the registry holding
        // every one of them.
        let accepted = delete_registry(&router, &label).await;
        assert_accepted(case, &accepted);

        // @idempotent: a second delete of a registry already on its way out is accepted and
        // reports the same status, rather than conflicting.
        let again = delete_registry(&router, &label).await;
        assert_accepted(&format!("{case}, deleted twice"), &again);

        // The removal the clock owes takes the registry AND the records it held.
        registry_gone(&router, case, &registry_id).await;
        for record_id in &record_ids {
            let read = get_record(&router, &registry_id, record_id).await;
            assert_eq!(
                read.status, 404,
                "case {case:?}: record {record_id} went with its registry, got {} {:?}",
                read.status, read.body
            );
        }
        let listed = list_records(&router, &registry_id).await;
        assert_eq!(
            listed.status, 404,
            "case {case:?}: the removed registry holds no records to list, got {} {:?}",
            listed.status, listed.body
        );

        // The name the removed registry held is free again.
        let reused = create_registry(&router, json!({ "name": name })).await;
        assert_eq!(
            reused.status, 202,
            "case {case:?}: the name of a removed registry is free again, got {} {:?}",
            reused.status, reused.body
        );
    }
}

#[tokio::test]
async fn a_record_that_is_still_being_created_does_not_block_the_delete() {
    // A record counts from the instant its create is accepted, whatever status it has
    // reached — and a record in any status is removed with its registry rather than
    // standing in the way of the delete.
    let case = "a record still being created";
    let router = router();
    let (registry_id, _) =
        ready_registry(&router, case, json!({ "name": "holds-a-fresh-record" })).await;
    let created = create_record(
        &router,
        &registry_id,
        json!({
            "name": "fresh-record",
            "recordType": "AGENT",
            "descriptors": descriptors_for("AGENT"),
        }),
    )
    .await;
    assert_eq!(
        created.status, 202,
        "case {case:?}: CreateRegistryRecord answers 202, got {} {:?}",
        created.status, created.body
    );
    let record_id = id_of(created.str_field("recordArn")).to_string();

    let accepted = delete_registry(&router, &registry_id).await;
    assert_accepted(case, &accepted);

    registry_gone(&router, case, &registry_id).await;
    let read = get_record(&router, &registry_id, &record_id).await;
    assert_eq!(
        read.status, 404,
        "case {case:?}: the record went with its registry, got {} {:?}",
        read.status, read.body
    );
}

#[tokio::test]
async fn removing_a_registry_releases_what_named_it_and_its_records() {
    // What the removed resources were named by goes with them: the creation token that
    // remembered the registry, and the publisher association that bound one of its records
    // — an association for a record that is no longer there would claim the record exists,
    // and it is what blocks the publisher's own delete.
    let case = "a registry whose record is published by a publisher";
    let router = router();
    let token = "tokenforthecascadedeleteregistry0001";
    let registry_body = json!({
        "name": "cascade-delete-registry",
        "clientToken": token,
        "approvalConfiguration": { "autoApprovalRules": ["APPROVE_ALL"] }
    });
    let (registry_id, first_arn) = ready_registry(&router, case, registry_body.clone()).await;
    let record_id = draft_record(&router, case, &registry_id, "published", "MCP").await;
    let submitted = submit_record(&router, &registry_id, &record_id).await;
    assert_eq!(
        submitted.status, 202,
        "case {case:?}: SubmitRegistryRecordForApproval answers 202, got {} {:?}",
        submitted.status, submitted.body
    );
    record_reaching(&router, case, &registry_id, &record_id, "APPROVED").await;

    // A publisher of a verified domain, which an association needs.
    let publisher = call(
        &router,
        "POST",
        "/publishers",
        Some(json!({ "value": { "domain": "acme.example" } })),
    )
    .await;
    assert_eq!(
        publisher.status, 201,
        "case {case:?}: CreatePublisher answers 201, got {} {:?}",
        publisher.status, publisher.body
    );
    let publisher_arn = publisher.str_field("publisherArn").to_string();
    let started = Instant::now();
    loop {
        let read = call(
            &router,
            "GET",
            &format!("/publishers/{}", encode_label(&publisher_arn)),
            None,
        )
        .await;
        if read.str_field("status") == "ACTIVE" {
            break;
        }
        assert!(
            started.elapsed() < TRANSITION_DEADLINE,
            "case {case:?}: the publisher never became ACTIVE, last answer {} {:?}",
            read.status,
            read.body
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }

    let associated = call(
        &router,
        "POST",
        "/associations",
        Some(json!({
            "recordArn": format!("{first_arn}/record/{record_id}"),
            "publisherArn": publisher_arn,
            "subdomain": "agents",
            "categories": ["tools"]
        })),
    )
    .await;
    assert_eq!(
        associated.status, 201,
        "case {case:?}: AssociatePublisher answers 201, got {} {:?}",
        associated.status, associated.body
    );

    let accepted = delete_registry(&router, &registry_id).await;
    assert_accepted(case, &accepted);
    registry_gone(&router, case, &registry_id).await;

    // The association named a record that no longer exists, so it is gone with it — and
    // with nothing holding it, the publisher itself now deletes.
    let listed = call(&router, "GET", "/associations", None).await;
    assert_eq!(
        listed.status, 200,
        "case {case:?}: ListPublisherAssociations answers 200, got {} {:?}",
        listed.status, listed.body
    );
    let items = listed.body["items"].as_array().cloned().unwrap_or_default();
    assert!(
        items.is_empty(),
        "case {case:?}: the removed record's association is gone with it, got {items:?}"
    );
    let publisher_deleted = call(
        &router,
        "DELETE",
        &format!("/publishers/{}", encode_label(&publisher_arn)),
        None,
    )
    .await;
    assert_eq!(
        publisher_deleted.status, 204,
        "case {case:?}: a publisher holding no association deletes, got {} {:?}",
        publisher_deleted.status, publisher_deleted.body
    );

    // The token that created the registry no longer names anything, so the same request
    // creates a NEW registry rather than answering with the removed one.
    let replayed = create_registry(&router, registry_body).await;
    assert_eq!(
        replayed.status, 202,
        "case {case:?}: the replayed create answers 202, got {} {:?}",
        replayed.status, replayed.body
    );
    assert_ne!(
        replayed.str_field("registryArn"),
        first_arn,
        "case {case:?}: a token naming a removed registry must create a new one, got {:?}",
        replayed.body
    );
}
