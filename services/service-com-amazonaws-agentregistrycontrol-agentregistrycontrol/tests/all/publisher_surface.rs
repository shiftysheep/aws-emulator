// SPDX-License-Identifier: CC0-1.0

//! The publisher surface of `agent-registry-control`, driven over HTTP through this
//! service's own router so every assertion goes through routing, deserialization, the
//! handler and serialization.
//!
//! The rule under test: each of these operations computes its answer from the state the
//! writes persisted. A publisher is created for a domain and waits in `ACTION_REQUIRED`
//! with the DNS-01 challenge the caller has to publish until the verification the clock
//! owes settles it at `ACTIVE`; an association binds an `APPROVED` registry record to an
//! `ACTIVE` publisher and mints the record's public identifier in the layout the model
//! states for it; the curator's decision is what the association reports; a
//! disassociation releases the identifier; and a delete is refused while the publisher
//! still holds associations. Every test therefore asserts over a TABLE of inputs, so it
//! holds for a class of requests and not for one shape.
//!
//! Every wait here is a wait on the CONDITION — a poll loop up to a generous deadline —
//! so a loaded host only polls more times.
//!
//! This suite needs THIS service and nothing else, so it lives in this crate rather than in
//! `core/router/tests/all/`, where every service of the workspace is linked into one test
//! binary.

use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The region in the credential scope every call carries; a minted registry ARN must carry
/// it, and a publisher ARN — a global resource's — must not.
const REGION: &str = "us-west-2";

/// A SigV4 `Authorization` header whose credential scope names this service's signing name.
/// The signature is never checked: this router runs with request authentication off.
const AUTHORIZATION: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDTESTAGENTREGISTRY/20260101/us-west-2/agent-registry/aws4_request, \
     SignedHeaders=host;x-amz-date, Signature=0123456789abcdef";

/// The host that names this service's endpoint — the `endpointPrefix` its model publishes.
const HOST: &str = "agent-registry-control.us-west-2.amazonaws.com";

/// The ARN namespace the model publishes, which is also its signing name.
const ARN_NAMESPACE: &str = "agent-registry";

/// How long a wait for a transition the clock owes (a registry becoming `READY`, a record
/// becoming `DRAFT`, a publisher's domain verifying) may take before a test gives up.
/// Generous on purpose: the wait is on the CONDITION, so a loaded host only polls more
/// times.
const TRANSITION_DEADLINE: Duration = Duration::from_secs(30);

/// How long a poll loop pauses between two looks at a resource.
const POLL_INTERVAL: Duration = Duration::from_millis(20);

/// The DNS label a domain's challenge record sits at, as `DomainChallenge$recordName`
/// documents it (`smithy_query(query="shape", shape="DomainChallenge")`).
const CHALLENGE_LABEL: &str = "_acme-challenge";

/// Percent-encode a path segment the way an SDK encodes a non-greedy `@httpLabel`, so an
/// ARN (which carries `:` and `/`) can be given where the model allows the ARN form.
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

/// One HTTP answer, reduced to what these tests assert on.
struct Reply {
    status: u16,
    /// The wire error code, from `x-amzn-errortype` or the body's `__type`.
    code: String,
    body: Value,
}

impl Reply {
    fn str_field(&self, name: &str) -> &str {
        self.body[name].as_str().unwrap_or_default()
    }

    fn field(&self, name: &str) -> &Value {
        &self.body[name]
    }
}

/// A router carrying this service over one shared engine.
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
        Some(value) => Bytes::from(serde_json::to_vec(value).expect("serializable body")),
        None => Bytes::new(),
    };
    let request = http::Request::builder()
        .method(method)
        .uri(format!("https://{HOST}{path}"))
        .header("host", HOST)
        .header("authorization", AUTHORIZATION)
        .header("content-type", "application/json")
        .body(payload)
        .expect("a valid request");

    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let header_code = response
        .headers()
        .get("x-amzn-errortype")
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_string();
    let bytes = response.into_body();
    let body: Value = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    let code = if header_code.is_empty() {
        body.get("__type")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    } else {
        header_code
    };
    let code = code
        .rsplit(['#', '/'])
        .next()
        .unwrap_or_default()
        .to_string();
    Reply { status, code, body }
}

/// The id at the end of a minted ARN.
fn id_of(arn: &str) -> &str {
    arn.rsplit('/').next().unwrap_or(arn)
}

/// The ARN of a registry, built the way every emulated ARN is (`engine::emulator_arn`), in
/// the namespace the model publishes.
fn registry_arn(registry_id: &str) -> String {
    ::engine::emulator_arn(ARN_NAMESPACE, REGION, &format!("registry/{registry_id}"))
}

/// The ARN of a publisher: `PublisherIdentifierArn` is the ARN of a GLOBAL resource, so the
/// region field is empty and the resource part names the publisher resource — the resource
/// type, the kind of identifier it is named by, the identifier value (a DNS name being
/// case-insensitive, in its folded form) and the publisher's own minted id.
fn publisher_arn(domain: &str, publisher_id: &str) -> String {
    ::engine::emulator_arn(
        ARN_NAMESPACE,
        "",
        &format!("publisher/domain/{}/{publisher_id}", domain.to_lowercase()),
    )
}

/// A publisher ARN of that layout naming no publisher this account holds, for the cases that
/// address one.
fn unknown_publisher_arn(domain: &str) -> String {
    publisher_arn(domain, "0123456789ab")
}

/// A `clientToken` of `ClientToken`'s shape (len 33..256, `^[a-zA-Z0-9](-*[a-zA-Z0-9]){0,256}$`).
fn client_token(seed: &str) -> String {
    let mut token = format!("{seed}-");
    while token.len() < 40 {
        token.push('0');
    }
    token
}

/// A `descriptors` value per `RecordType`, so each row of a record table carries a
/// descriptor of its own shape. Member names are `Descriptors`' own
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
        _ => json!({ "custom": { "data": "{\"anything\":true}" } }),
    }
}

/// Create a registry whose approval configuration approves every submission, and wait for
/// the creation the clock owes so it is `READY`. Returns its id.
async fn ready_registry(router: &MultiServiceRouter, case: &str, name: &str) -> String {
    let created = call(
        router,
        "POST",
        "/registries",
        // `APPROVE_ALL` is the one `AutoApprovalRule` the model declares, and it approves a
        // record on submission (`smithy_query(query="shape", shape="ApprovalConfiguration")`).
        Some(json!({
            "name": name,
            "approvalConfiguration": { "autoApprovalRules": ["APPROVE_ALL"] }
        })),
    )
    .await;
    assert_eq!(
        created.status, 202,
        "case {case:?}: CreateRegistry answers 202, got {} {:?} with {:?}",
        created.status, created.code, created.body
    );
    let registry_id = id_of(created.str_field("registryArn")).to_string();

    let started = std::time::Instant::now();
    loop {
        let got = call(
            router,
            "GET",
            &format!("/registries/{}", encode_label(&registry_id)),
            None,
        )
        .await;
        if got.str_field("status") == "READY" {
            return registry_id;
        }
        assert!(
            started.elapsed() < TRANSITION_DEADLINE,
            "case {case:?}: a created registry becomes READY, last answer {} {:?} with {:?}",
            got.status,
            got.code,
            got.body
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
) -> Reply {
    let started = std::time::Instant::now();
    loop {
        let got = call(
            router,
            "GET",
            &format!(
                "/registries/{}/records/{}",
                encode_label(registry_id),
                encode_label(record_id)
            ),
            None,
        )
        .await;
        if got.str_field("status") == wanted {
            return got;
        }
        assert!(
            started.elapsed() < TRANSITION_DEADLINE,
            "case {case:?}: the record never reached {wanted}, last answer {} {:?} with {:?}",
            got.status,
            got.code,
            got.body
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Create a record in `registry_id`, wait for the creation the clock owes, and leave it in
/// `DRAFT`. Returns its ARN.
async fn draft_record(
    router: &MultiServiceRouter,
    case: &str,
    registry_id: &str,
    name: &str,
    record_type: &str,
) -> String {
    let created = call(
        router,
        "POST",
        &format!("/registries/{}/records", encode_label(registry_id)),
        Some(json!({
            "name": name,
            "recordType": record_type,
            "descriptors": descriptors_for(record_type),
        })),
    )
    .await;
    assert_eq!(
        created.status, 202,
        "case {case:?}: CreateRegistryRecord answers 202 for {name:?}, got {} {:?} with {:?}",
        created.status, created.code, created.body
    );
    let record_arn = created.str_field("recordArn").to_string();
    record_reaching(router, case, registry_id, id_of(&record_arn), "DRAFT").await;
    record_arn
}

/// Create a record and take it through the registry's approval workflow, which approves it
/// on submission. Returns its ARN.
async fn approved_record(
    router: &MultiServiceRouter,
    case: &str,
    registry_id: &str,
    name: &str,
    record_type: &str,
) -> String {
    let record_arn = draft_record(router, case, registry_id, name, record_type).await;
    let record_id = id_of(&record_arn).to_string();
    let submitted = call(
        router,
        "POST",
        &format!(
            "/registries/{}/records/{}/submit-for-approval",
            encode_label(registry_id),
            encode_label(&record_id)
        ),
        None,
    )
    .await;
    assert_eq!(
        submitted.status, 202,
        "case {case:?}: SubmitRegistryRecordForApproval answers 202 for {name:?}, got {} {:?} \
         with {:?}",
        submitted.status, submitted.code, submitted.body
    );
    record_reaching(router, case, registry_id, &record_id, "APPROVED").await;
    record_arn
}

/// Create a publisher for `domain`, check what the create answered, and wait for the domain
/// verification the clock owes so it is `ACTIVE`. Returns its ARN.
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
        "case {case:?}: CreatePublisher answers 201 for {domain:?}, got {} {:?} with {:?}",
        created.status, created.code, created.body
    );
    let arn = created.str_field("publisherArn").to_string();
    assert_eq!(
        arn,
        publisher_arn(domain, id_of(&arn)),
        "case {case:?}: CreatePublisher mints a region-less ARN naming the publisher resource, \
         got {arn:?}"
    );

    let started = std::time::Instant::now();
    loop {
        let got = call(
            router,
            "GET",
            &format!("/publishers/{}", encode_label(&arn)),
            None,
        )
        .await;
        if got.str_field("status") == "ACTIVE" {
            return arn;
        }
        assert!(
            started.elapsed() < TRANSITION_DEADLINE,
            "case {case:?}: a created publisher's domain verifies, last answer {} {:?} with {:?}",
            got.status,
            got.code,
            got.body
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The associations `ListPublisherAssociations` reports, optionally for one publisher alone.
async fn listed_associations(
    router: &MultiServiceRouter,
    case: &str,
    publisher: Option<&str>,
) -> Vec<Value> {
    let path = match publisher {
        Some(arn) => format!("/associations?publisherArn={}", encode_label(arn)),
        None => "/associations".to_string(),
    };
    let listed = call(router, "GET", &path, None).await;
    assert_eq!(
        listed.status, 200,
        "case {case:?}: ListPublisherAssociations answers 200, got {} {:?} with {:?}",
        listed.status, listed.code, listed.body
    );
    listed.body["items"].as_array().cloned().unwrap_or_default()
}

#[tokio::test]
async fn a_created_publisher_is_reported_as_the_create_stored_it() {
    // The rows differ along the domain's shape and whether the create carried tags, so what
    // a read reports is what that row's create persisted rather than one fixed answer.
    let cases: Vec<(&str, &str, Option<Value>)> = vec![
        ("a bare domain", "acme.example", None),
        (
            "a domain with tags",
            "tools.acme.example",
            Some(json!({ "team": "catalog", "tier": "gold" })),
        ),
        ("a deeper domain", "eu.west.acme.example", None),
        ("a long single-label domain", "a-very-long-label.example", None),
    ];

    for (case, domain, tags) in cases {
        let router = router();
        let mut body = json!({ "value": { "domain": domain } });
        if let Some(tags) = tags.clone() {
            body["tags"] = tags;
        }
        let created = call(&router, "POST", "/publishers", Some(body)).await;
        assert_eq!(
            created.status, 201,
            "case {case:?}: CreatePublisher answers 201, got {} {:?} with {:?}",
            created.status, created.code, created.body
        );
        // "The publisher starts in ACTION_REQUIRED, and the response includes a
        // domainChallenge."
        assert_eq!(
            created.str_field("status"),
            "ACTION_REQUIRED",
            "case {case:?}: a created publisher waits for its domain to verify, got {:?}",
            created.body
        );
        assert_eq!(
            created.str_field("identifierType"),
            "DOMAIN",
            "case {case:?}: `DOMAIN` is the only identifier type the model declares, got {:?}",
            created.body
        );
        assert_eq!(
            created.field("value")["domain"].as_str().unwrap_or_default(),
            domain,
            "case {case:?}: the identifier reports the domain the create named, got {:?}",
            created.body
        );
        let challenge = created.field("domainChallenge").clone();
        assert_eq!(
            challenge["recordName"].as_str().unwrap_or_default(),
            format!("{CHALLENGE_LABEL}.{domain}"),
            "case {case:?}: the challenge names the TXT record on the publisher's domain, got \
             {challenge:?}"
        );
        assert!(
            !challenge["recordValue"]
                .as_str()
                .unwrap_or_default()
                .is_empty(),
            "case {case:?}: the challenge carries a value to publish, got {challenge:?}"
        );
        let arn = created.str_field("publisherArn").to_string();
        assert_eq!(
            arn,
            publisher_arn(domain, id_of(&arn)),
            "case {case:?}: a publisher's ARN is region-less and names the publisher resource, \
             got {arn:?}"
        );

        // The read reports what the create stored, member for member.
        let got = call(
            &router,
            "GET",
            &format!("/publishers/{}", encode_label(&arn)),
            None,
        )
        .await;
        assert_eq!(
            got.status, 200,
            "case {case:?}: GetPublisher answers 200 for the ARN the create minted, got {} {:?} \
             with {:?}",
            got.status, got.code, got.body
        );
        assert_eq!(
            (
                got.str_field("publisherArn"),
                got.field("value").clone(),
                got.field("createdAt").clone(),
                got.field("tags").clone(),
            ),
            (
                arn.as_str(),
                created.field("value").clone(),
                created.field("createdAt").clone(),
                created.field("tags").clone(),
            ),
            "case {case:?}: GetPublisher reports the publisher the create stored, got {:?}",
            got.body
        );
        if let Some(tags) = tags {
            assert_eq!(
                got.field("tags").clone(),
                tags,
                "case {case:?}: the tags the create attached are the ones a read reports, got {:?}",
                got.body
            );
        }

        // The verification the clock owes settles the publisher, and the listing reports it
        // with the association counts its associations give — none yet.
        let started = std::time::Instant::now();
        loop {
            let polled = call(
                &router,
                "GET",
                &format!("/publishers/{}", encode_label(&arn)),
                None,
            )
            .await;
            if polled.str_field("status") == "ACTIVE" {
                break;
            }
            assert!(
                started.elapsed() < TRANSITION_DEADLINE,
                "case {case:?}: a created publisher's domain verifies, last answer {} {:?} with \
                 {:?}",
                polled.status,
                polled.code,
                polled.body
            );
            tokio::time::sleep(POLL_INTERVAL).await;
        }

        let listed = call(&router, "GET", "/publishers", None).await;
        assert_eq!(
            listed.status, 200,
            "case {case:?}: ListPublishers answers 200, got {} {:?} with {:?}",
            listed.status, listed.code, listed.body
        );
        let items = listed.body["items"].as_array().cloned().unwrap_or_default();
        assert_eq!(
            items.len(),
            1,
            "case {case:?}: the account's one publisher is listed once, got {items:?}"
        );
        assert_eq!(
            (
                items[0]["publisherArn"].as_str().unwrap_or_default(),
                items[0]["status"].as_str().unwrap_or_default(),
                items[0]["associationCount"].as_i64().unwrap_or(-1),
                items[0]["pendingAssociationApprovalCount"]
                    .as_i64()
                    .unwrap_or(-1),
            ),
            (arn.as_str(), "ACTIVE", 0, 0),
            "case {case:?}: the summary reports the publisher as it stands and counts the \
             associations it holds, got {items:?}"
        );

        // The delete answers a success that carries no status, and the clock owes the
        // removal: until it is due the publisher reads back exactly as the delete found it.
        let deleted = call(
            &router,
            "DELETE",
            &format!("/publishers/{}", encode_label(&arn)),
            None,
        )
        .await;
        assert_eq!(
            deleted.status, 204,
            "case {case:?}: DeletePublisher answers 204, got {} {:?} with {:?}",
            deleted.status, deleted.code, deleted.body
        );
        let started = std::time::Instant::now();
        loop {
            let polled = call(
                &router,
                "GET",
                &format!("/publishers/{}", encode_label(&arn)),
                None,
            )
            .await;
            if polled.status == 404 {
                assert_eq!(
                    polled.code, "ResourceNotFoundException",
                    "case {case:?}: a deleted publisher is reported as not found, got {:?}",
                    polled.body
                );
                break;
            }
            assert_eq!(
                polled.str_field("status"),
                "ACTIVE",
                "case {case:?}: a publisher whose delete is in flight reports the status the \
                 delete found it in until it is gone, got {} {:?} with {:?}",
                polled.status,
                polled.code,
                polled.body
            );
            assert!(
                started.elapsed() < TRANSITION_DEADLINE,
                "case {case:?}: a deleted publisher is removed, last answer {} {:?} with {:?}",
                polled.status,
                polled.code,
                polled.body
            );
            tokio::time::sleep(POLL_INTERVAL).await;
        }
    }
}

#[tokio::test]
async fn one_publisher_per_domain_whatever_case_the_domain_is_given_in() {
    let router = router();
    let domain = "acme.example";
    let token = client_token("publisher-first-call");
    let body = json!({ "value": { "domain": domain }, "clientToken": token });

    let first = call(&router, "POST", "/publishers", Some(body.clone())).await;
    assert_eq!(
        first.status, 201,
        "the first create of a domain answers 201, got {} {:?} with {:?}",
        first.status, first.code, first.body
    );
    let arn = first.str_field("publisherArn").to_string();

    // "Your account can have one publisher per domain. Creating a second publisher for the
    // same domain fails with ConflictException." A DNS name is case-insensitive, so the
    // rows that differ only in case name the same domain.
    let duplicates = [
        ("the same domain", "acme.example"),
        ("the domain upper-cased", "ACME.EXAMPLE"),
        ("the domain's first label capitalised", "Acme.example"),
        ("the domain's last label capitalised", "acme.Example"),
    ];
    for (case, duplicate) in duplicates {
        let refused = call(
            &router,
            "POST",
            "/publishers",
            Some(json!({
                "value": { "domain": duplicate },
                "clientToken": client_token("publisher-another-call")
            })),
        )
        .await;
        assert_eq!(
            (refused.status, refused.code.as_str()),
            (409, "ConflictException"),
            "case {case:?}: a second publisher for a domain this account already publishes is a \
             conflict, got {} {:?} with {:?}",
            refused.status,
            refused.code,
            refused.body
        );
    }

    // "...unless the request repeats the original clientToken, which returns the existing
    // publisher": the SAME request creates nothing and answers the publisher that is there.
    let replay = call(&router, "POST", "/publishers", Some(body)).await;
    assert_eq!(
        (
            replay.status,
            replay.str_field("publisherArn"),
            replay.field("createdAt").clone()
        ),
        (201, arn.as_str(), first.field("createdAt").clone()),
        "a replay of the original clientToken answers the existing publisher, got {} {:?} with \
         {:?}",
        replay.status,
        replay.code,
        replay.body
    );

    // The same token presented for ANOTHER domain is already bound to a different request.
    let rebound = call(
        &router,
        "POST",
        "/publishers",
        Some(json!({
            "value": { "domain": "other.example" },
            "clientToken": client_token("publisher-first-call")
        })),
    )
    .await;
    assert_eq!(
        (rebound.status, rebound.code.as_str()),
        (409, "ConflictException"),
        "one token bound to two different requests is a conflict, got {} {:?} with {:?}",
        rebound.status,
        rebound.code,
        rebound.body
    );

    let listed = call(&router, "GET", "/publishers", None).await;
    let items = listed.body["items"].as_array().cloned().unwrap_or_default();
    assert_eq!(
        items.len(),
        1,
        "the refused creates and the replay left the account's one publisher, got {items:?}"
    );
}

/// One row of the public-identifier table: the association to make, and the identifier the
/// model's layout gives it.
struct IdentifierCase {
    case: &'static str,
    name: &'static str,
    record_type: &'static str,
    subdomain: Option<&'static str>,
    categories: &'static [&'static str],
    expected: String,
}

#[tokio::test]
async fn a_public_identifier_is_minted_in_the_layout_the_model_states() {
    let case = "public identifier layout";
    let router = router();
    let registry_id = ready_registry(&router, case, "publisher-identifier-layout").await;
    let domain = "acme.example";
    let publisher = active_publisher(&router, case, domain).await;

    // The layout, and the kind each `RecordType` contributes, are the ones the model states
    // (`smithy_query(query="doc", shape="AssociatePublisherResponse",
    // member="publicIdentifier")`): `urn:air:<authority>:[<category>/...]<name>[:<kind>]`,
    // with the categories opening the name segment, each followed by `/`, and `MCP` -> `mcp`,
    // `AGENT` and `CUSTOM` -> `agent`, `SKILL` -> `skill`, `WEB_BOT` -> `webbot`, and no
    // kind for `GATEWAY`. The rows differ along the subdomain, the number of categories and
    // the record type, which is everything the layout varies over.
    let rows: Vec<IdentifierCase> = vec![
        IdentifierCase {
            case: "no subdomain and no categories",
            name: "weather",
            record_type: "MCP",
            subdomain: None,
            categories: &[],
            expected: format!("urn:air:{domain}:weather:mcp"),
        },
        IdentifierCase {
            case: "a subdomain and two categories",
            name: "finance-agent",
            record_type: "AGENT",
            subdomain: Some("agents"),
            categories: &["financial", "money"],
            expected: format!("urn:air:agents.{domain}:financial/money/finance-agent:agent"),
        },
        IdentifierCase {
            case: "a record type with no kind",
            name: "edge-gateway",
            record_type: "GATEWAY",
            subdomain: None,
            categories: &["tools"],
            expected: format!("urn:air:{domain}:tools/edge-gateway"),
        },
        IdentifierCase {
            case: "a custom record carries the agent kind",
            name: "bespoke.thing",
            record_type: "CUSTOM",
            subdomain: None,
            categories: &[],
            expected: format!("urn:air:{domain}:bespoke.thing:agent"),
        },
        IdentifierCase {
            case: "a skill under a subdomain",
            name: "pdf-skill",
            record_type: "SKILL",
            subdomain: Some("skills"),
            categories: &[],
            expected: format!("urn:air:skills.{domain}:pdf-skill:skill"),
        },
        IdentifierCase {
            case: "a web bot under a deep namespace",
            name: "crawler",
            record_type: "WEB_BOT",
            subdomain: None,
            categories: &["search", "crawlers", "public"],
            expected: format!("urn:air:{domain}:search/crawlers/public/crawler:webbot"),
        },
    ];

    let mut minted: Vec<(String, String)> = Vec::new();
    for IdentifierCase {
        case: row,
        name,
        record_type,
        subdomain,
        categories,
        expected,
    } in rows
    {
        let record_arn = approved_record(&router, row, &registry_id, name, record_type).await;
        let mut body = json!({ "recordArn": record_arn, "publisherArn": publisher });
        if let Some(subdomain) = subdomain {
            body["subdomain"] = json!(subdomain);
        }
        if !categories.is_empty() {
            body["categories"] = json!(categories);
        }
        let associated = call(&router, "POST", "/associations", Some(body)).await;
        assert_eq!(
            associated.status, 201,
            "case {row:?}: AssociatePublisher answers 201, got {} {:?} with {:?}",
            associated.status, associated.code, associated.body
        );
        assert_eq!(
            associated.str_field("publicIdentifier"),
            expected,
            "case {row:?}: the public identifier follows the layout the model states, got {:?}",
            associated.body
        );
        assert_eq!(
            (
                associated.str_field("recordArn"),
                associated.str_field("publisher"),
                associated.str_field("status"),
            ),
            (record_arn.as_str(), publisher.as_str(), "PENDING_APPROVAL"),
            "case {row:?}: a new association names both resources and waits for a curator, got \
             {:?}",
            associated.body
        );
        minted.push((record_arn, expected));
    }

    // Every association is listed, for the publisher that holds them and across all
    // publishers alike, and none of them is listed for another publisher.
    let other = active_publisher(&router, case, "other.example").await;
    for (listing, publisher_filter) in [
        ("across all publishers", None),
        ("for the publisher that holds them", Some(publisher.as_str())),
    ] {
        let listed = listed_associations(&router, case, publisher_filter).await;
        let mut got: Vec<(String, String)> = listed
            .iter()
            .map(|association| {
                (
                    association["recordArn"].as_str().unwrap_or_default().into(),
                    association["publicIdentifier"]
                        .as_str()
                        .unwrap_or_default()
                        .into(),
                )
            })
            .collect();
        got.sort();
        let mut wanted = minted.clone();
        wanted.sort();
        assert_eq!(
            got, wanted,
            "case {case:?}: the listing {listing} reports every association that was minted"
        );
    }
    assert!(
        listed_associations(&router, case, Some(&other))
            .await
            .is_empty(),
        "case {case:?}: a publisher that holds no association lists none"
    );

    let listed = call(&router, "GET", "/publishers", None).await;
    let summary = listed.body["items"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .find(|item| item["publisherArn"].as_str() == Some(publisher.as_str()))
        .unwrap_or(Value::Null);
    assert_eq!(
        (
            summary["associationCount"].as_i64().unwrap_or(-1),
            summary["pendingAssociationApprovalCount"].as_i64().unwrap_or(-1),
        ),
        (minted.len() as i64, minted.len() as i64),
        "case {case:?}: the summary counts the associations the publisher holds and the ones \
         waiting for a decision, got {summary:?}"
    );
}

/// One row of the authority table: the publisher domain and subdomain an association is made
/// under, and the authority the identifier the model states carries for them.
struct AuthorityCase {
    case: &'static str,
    /// The domain `CreatePublisher` is called with, as the caller spells it.
    domain: &'static str,
    subdomain: Option<&'static str>,
    categories: &'static [&'static str],
    name: &'static str,
    record_type: &'static str,
    expected: String,
}

#[tokio::test]
async fn a_public_identifiers_authority_is_the_placement_folded_to_lower_case() {
    let case = "public identifier authority";
    let router = router();
    let registry_id = ready_registry(&router, case, "publisher-identifier-authority").await;

    // The authority is "the publisher's domain, prefixed by the subdomain if you specified
    // one, in lowercase" (`smithy_query(query="doc",
    // shape="AssociatePublisherResponse", member="publicIdentifier")`), so two spellings of
    // one DNS name mint one authority. The rows differ along WHERE the upper case sits — the
    // domain, the subdomain, both, neither — since each is folded into the same segment.
    let rows: Vec<AuthorityCase> = vec![
        AuthorityCase {
            case: "an upper-case domain",
            domain: "ACME-UP.Example",
            subdomain: None,
            categories: &[],
            name: "weather",
            record_type: "MCP",
            expected: "urn:air:acme-up.example:weather:mcp".to_string(),
        },
        AuthorityCase {
            case: "a mixed-case subdomain over a mixed-case domain",
            domain: "Mixed.Example",
            subdomain: Some("Agents"),
            categories: &["ops"],
            name: "pdf-skill",
            record_type: "SKILL",
            expected: "urn:air:agents.mixed.example:ops/pdf-skill:skill".to_string(),
        },
        AuthorityCase {
            case: "an upper-case subdomain over a lower-case domain",
            domain: "lower.example",
            subdomain: Some("TOOLS"),
            categories: &[],
            name: "edge-gateway",
            record_type: "GATEWAY",
            expected: "urn:air:tools.lower.example:edge-gateway".to_string(),
        },
        AuthorityCase {
            case: "a domain already in lower case is folded to itself",
            domain: "plain.example",
            subdomain: None,
            categories: &[],
            name: "bespoke.thing",
            record_type: "CUSTOM",
            expected: "urn:air:plain.example:bespoke.thing:agent".to_string(),
        },
    ];

    for AuthorityCase {
        case: row,
        domain,
        subdomain,
        categories,
        name,
        record_type,
        expected,
    } in rows
    {
        let publisher = active_publisher(&router, row, domain).await;
        let record_arn = approved_record(&router, row, &registry_id, name, record_type).await;
        let mut body = json!({ "recordArn": record_arn, "publisherArn": publisher });
        if let Some(subdomain) = subdomain {
            body["subdomain"] = json!(subdomain);
        }
        if !categories.is_empty() {
            body["categories"] = json!(categories);
        }
        let associated = call(&router, "POST", "/associations", Some(body)).await;
        assert_eq!(
            (associated.status, associated.str_field("publicIdentifier")),
            (201, expected.as_str()),
            "case {row:?}: the identifier's authority is the placement folded to lower case, got \
             {} {:?} with {:?}",
            associated.status,
            associated.code,
            associated.body
        );

        // The fold is the IDENTIFIER's: the publisher still reports the domain exactly as the
        // create supplied it.
        let publisher_read = call(
            &router,
            "GET",
            &format!("/publishers/{}", encode_label(&publisher)),
            None,
        )
        .await;
        assert_eq!(
            publisher_read.field("value")["domain"]
                .as_str()
                .unwrap_or_default(),
            domain,
            "case {row:?}: the publisher reports the domain the create named, got {:?}",
            publisher_read.body
        );
    }
}

/// A record ARN of `RegistryRecordArn`'s shape that names no record: the ids are of the
/// shapes `RegistryId` and `RegistryRecordId` declare, so the value reaches the handler.
fn unknown_record_arn() -> String {
    format!("{}/record/bbbbbbbbbbbb", registry_arn("aaaaaaaaaaaa"))
}

#[tokio::test]
async fn an_association_is_refused_unless_the_record_and_its_identifier_are_free() {
    let case = "association preconditions";
    let router = router();
    let registry_id = ready_registry(&router, case, "publisher-association-refusals").await;
    let publisher = active_publisher(&router, case, "acme.example").await;

    let draft = draft_record(&router, case, &registry_id, "not-approved", "CUSTOM").await;
    let taken = approved_record(&router, case, &registry_id, "already-associated", "MCP").await;
    let free = approved_record(&router, case, &registry_id, "free-record", "AGENT").await;
    let first = call(
        &router,
        "POST",
        "/associations",
        Some(json!({ "recordArn": taken, "publisherArn": publisher })),
    )
    .await;
    assert_eq!(
        first.status, 201,
        "case {case:?}: the record is associated once before the refusals, got {} {:?} with {:?}",
        first.status, first.code, first.body
    );

    // A second registry holding a record of the SAME name: the public identifier minted for
    // it under the same publisher, subdomain and categories is the one the first record
    // already holds.
    let other_registry = ready_registry(&router, case, "publisher-association-refusals-two").await;
    let namesake =
        approved_record(&router, case, &other_registry, "already-associated", "MCP").await;

    let rows: Vec<(&str, Value, u16, &str)> = vec![
        (
            "a record that is not approved",
            json!({ "recordArn": draft, "publisherArn": publisher }),
            409,
            "ConflictException",
        ),
        (
            "a record that already has an association",
            json!({ "recordArn": taken, "publisherArn": publisher }),
            409,
            "ConflictException",
        ),
        (
            "a public identifier another record holds",
            json!({ "recordArn": namesake, "publisherArn": publisher }),
            409,
            "ConflictException",
        ),
        (
            "a record ARN that names nothing",
            json!({ "recordArn": unknown_record_arn(), "publisherArn": publisher }),
            400,
            "ValidationException",
        ),
        (
            "a publisher ARN that names nothing",
            json!({ "recordArn": free, "publisherArn": unknown_publisher_arn("nowhere.example") }),
            400,
            "ValidationException",
        ),
    ];

    for (row, body, status, code) in rows {
        let refused = call(&router, "POST", "/associations", Some(body)).await;
        assert_eq!(
            (refused.status, refused.code.as_str()),
            (status, code),
            "case {row:?}: the association is refused with {code} at {status}, got {} {:?} with \
             {:?}",
            refused.status,
            refused.code,
            refused.body
        );
        let held = listed_associations(&router, case, None).await;
        assert_eq!(
            held.len(),
            1,
            "case {row:?}: a refused association writes nothing, got {held:?}"
        );
    }
}

#[tokio::test]
async fn a_curators_decision_is_what_the_association_reports() {
    let case = "curator decisions";
    let router = router();
    let registry_id = ready_registry(&router, case, "publisher-association-decisions").await;
    let publisher = active_publisher(&router, case, "acme.example").await;
    let record_arn = approved_record(&router, case, &registry_id, "under-review", "MCP").await;
    let associated = call(
        &router,
        "POST",
        "/associations",
        Some(json!({ "recordArn": record_arn, "publisherArn": publisher })),
    )
    .await;
    assert_eq!(
        (associated.status, associated.str_field("status")),
        (201, "PENDING_APPROVAL"),
        "case {case:?}: a new association waits for a decision, got {} {:?} with {:?}",
        associated.status,
        associated.code,
        associated.body
    );

    // The rows walk the decisions in order: a verdict with a reason, the same verdict with
    // another reason (which updates the reason), the same verdict with an empty reason
    // (which leaves none to report), and the other verdict. `AssociationApprovalStatus`
    // declares the two values (`smithy_query(query="shape",
    // shape="AssociationApprovalStatus")`).
    let rows: Vec<(&str, &str, &str, Option<&str>)> = vec![
        (
            "approved with a reason",
            "APPROVED",
            "meets the catalogue bar",
            Some("meets the catalogue bar"),
        ),
        (
            "the same decision with another reason",
            "APPROVED",
            "re-reviewed after an edit",
            Some("re-reviewed after an edit"),
        ),
        ("an empty reason reports none", "APPROVED", "", None),
        (
            "turned down",
            "REJECTED",
            "fails the catalogue bar",
            Some("fails the catalogue bar"),
        ),
    ];

    for (row, approval_status, reason, reported) in rows {
        let decided = call(
            &router,
            "PATCH",
            &format!("/associations/{record_arn}"),
            Some(json!({ "approvalStatus": approval_status, "approvalStatusReason": reason })),
        )
        .await;
        assert_eq!(
            decided.status, 200,
            "case {row:?}: UpdatePublisherAssociationApprovalStatus answers 200, got {} {:?} \
             with {:?}",
            decided.status, decided.code, decided.body
        );
        let held = listed_associations(&router, row, None).await;
        assert_eq!(
            held.len(),
            1,
            "case {row:?}: the decision changed the association rather than adding one, got \
             {held:?}"
        );
        assert_eq!(
            (
                held[0]["status"].as_str().unwrap_or_default(),
                held[0]["statusReason"].as_str(),
            ),
            (approval_status, reported),
            "case {row:?}: the association reports the decision and the reason it was given, \
             got {held:?}"
        );
    }

    // The decided association is no longer one waiting for a decision, which the publisher's
    // summary counts separately from the associations it holds.
    let listed = call(&router, "GET", "/publishers", None).await;
    let items = listed.body["items"].as_array().cloned().unwrap_or_default();
    assert_eq!(
        (
            items[0]["associationCount"].as_i64().unwrap_or(-1),
            items[0]["pendingAssociationApprovalCount"].as_i64().unwrap_or(-1),
        ),
        (1, 0),
        "case {case:?}: a decided association is held but no longer pending, got {items:?}"
    );

    // "If the caller has no publisher association for the registry record, the request fails
    // with AccessDeniedException."
    let unknown = call(
        &router,
        "PATCH",
        &format!("/associations/{}", unknown_record_arn()),
        Some(json!({ "approvalStatus": "APPROVED", "approvalStatusReason": "" })),
    )
    .await;
    assert_eq!(
        (unknown.status, unknown.code.as_str()),
        (403, "AccessDeniedException"),
        "case {case:?}: a decision on an association this account does not hold is refused, got \
         {} {:?} with {:?}",
        unknown.status,
        unknown.code,
        unknown.body
    );
}

#[tokio::test]
async fn a_disassociation_releases_the_record_and_its_public_identifier() {
    let case = "disassociation";
    let router = router();
    let registry_id = ready_registry(&router, case, "publisher-disassociation").await;
    let publisher = active_publisher(&router, case, "acme.example").await;
    let record_arn = approved_record(&router, case, &registry_id, "released", "MCP").await;
    let body = json!({
        "recordArn": record_arn,
        "publisherArn": publisher,
        "subdomain": "agents",
        "categories": ["tools"]
    });

    let associated = call(&router, "POST", "/associations", Some(body.clone())).await;
    assert_eq!(
        associated.status, 201,
        "case {case:?}: the record is associated first, got {} {:?} with {:?}",
        associated.status, associated.code, associated.body
    );
    let identifier = associated.str_field("publicIdentifier").to_string();

    // "You can't delete a publisher that has registry record associations."
    let refused = call(
        &router,
        "DELETE",
        &format!("/publishers/{}", encode_label(&publisher)),
        None,
    )
    .await;
    assert_eq!(
        (refused.status, refused.code.as_str()),
        (409, "ConflictException"),
        "case {case:?}: a publisher holding an association cannot be deleted, got {} {:?} with \
         {:?}",
        refused.status,
        refused.code,
        refused.body
    );

    // The disassociation removes the association, and repeating it on a record that has
    // none succeeds all the same.
    for row in ["the association it holds", "no association at all"] {
        let released = call(
            &router,
            "DELETE",
            &format!("/associations/{record_arn}"),
            None,
        )
        .await;
        assert_eq!(
            released.status, 204,
            "case {row:?}: DisassociatePublisher answers 204, got {} {:?} with {:?}",
            released.status, released.code, released.body
        );
        assert!(
            listed_associations(&router, row, None).await.is_empty(),
            "case {row:?}: the record's association is gone"
        );
    }

    // The public identifier was released with it, so the same association can be made again.
    let again = call(&router, "POST", "/associations", Some(body)).await;
    assert_eq!(
        (again.status, again.str_field("publicIdentifier")),
        (201, identifier.as_str()),
        "case {case:?}: a released public identifier can be minted again, got {} {:?} with {:?}",
        again.status,
        again.code,
        again.body
    );

    // A record that is deleted takes its association with it: an association for a record
    // that is no longer there would claim the record exists.
    let deleted = call(
        &router,
        "DELETE",
        &format!(
            "/registries/{}/records/{}",
            encode_label(&registry_id),
            encode_label(id_of(&record_arn))
        ),
        None,
    )
    .await;
    assert_eq!(
        deleted.status, 200,
        "case {case:?}: DeleteRegistryRecord answers 200, got {} {:?} with {:?}",
        deleted.status, deleted.code, deleted.body
    );
    assert!(
        listed_associations(&router, case, None).await.is_empty(),
        "case {case:?}: the deleted record's association is gone with it"
    );

    // With nothing holding it, the publisher deletes.
    let gone = call(
        &router,
        "DELETE",
        &format!("/publishers/{}", encode_label(&publisher)),
        None,
    )
    .await;
    assert_eq!(
        gone.status, 204,
        "case {case:?}: a publisher holding no association deletes, got {} {:?} with {:?}",
        gone.status, gone.code, gone.body
    );
}

#[tokio::test]
async fn the_publisher_listings_page_through_their_collections() {
    let case = "pagination";
    let router = router();
    // The publishers are created out of domain order, so the pages prove the order is the
    // collection's rather than the order they arrived in.
    for domain in ["gamma.example", "alpha.example", "beta.example"] {
        let created = call(
            &router,
            "POST",
            "/publishers",
            Some(json!({ "value": { "domain": domain } })),
        )
        .await;
        assert_eq!(
            created.status, 201,
            "case {case:?}: CreatePublisher answers 201 for {domain:?}, got {} {:?} with {:?}",
            created.status, created.code, created.body
        );
    }

    let first = call(&router, "GET", "/publishers?maxResults=2", None).await;
    assert_eq!(
        first.status, 200,
        "case {case:?}: ListPublishers answers 200, got {} {:?} with {:?}",
        first.status, first.code, first.body
    );
    let page = first.body["items"].as_array().cloned().unwrap_or_default();
    assert_eq!(
        page.len(),
        2,
        "case {case:?}: a page carries at most the maxResults asked for, got {page:?}"
    );
    let token = first.str_field("nextToken").to_string();
    assert!(
        !token.is_empty(),
        "case {case:?}: a page that left publishers behind carries a nextToken, got {:?}",
        first.body
    );

    let second = call(
        &router,
        "GET",
        &format!("/publishers?maxResults=2&nextToken={}", encode_label(&token)),
        None,
    )
    .await;
    let rest = second.body["items"].as_array().cloned().unwrap_or_default();
    assert_eq!(
        rest.len(),
        1,
        "case {case:?}: the resumed page carries what was left, got {rest:?}"
    );
    assert!(
        second.field("nextToken").is_null(),
        "case {case:?}: the last page carries no nextToken, got {:?}",
        second.body
    );
    let paged: Vec<&str> = page
        .iter()
        .chain(rest.iter())
        .map(|item| item["value"]["domain"].as_str().unwrap_or_default())
        .collect();
    assert_eq!(
        paged,
        vec!["alpha.example", "beta.example", "gamma.example"],
        "case {case:?}: the pages together are the collection, in the order it is keyed in"
    );

    let refused = call(&router, "GET", "/publishers?nextToken=notatoken", None).await;
    assert_eq!(
        (refused.status, refused.code.as_str()),
        (400, "ValidationException"),
        "case {case:?}: a token this service did not issue is refused, got {} {:?} with {:?}",
        refused.status,
        refused.code,
        refused.body
    );

    // The association listing pages the same way, over the collection it keys by the
    // associated record's ARN.
    let registry_id = ready_registry(&router, case, "publisher-pagination").await;
    let publisher = active_publisher(&router, case, "pager.example").await;
    let mut associated: Vec<String> = Vec::new();
    for name in ["first-record", "second-record"] {
        let record_arn = approved_record(&router, case, &registry_id, name, "MCP").await;
        let reply = call(
            &router,
            "POST",
            "/associations",
            Some(json!({ "recordArn": record_arn, "publisherArn": publisher })),
        )
        .await;
        assert_eq!(
            reply.status, 201,
            "case {case:?}: AssociatePublisher answers 201 for {name:?}, got {} {:?} with {:?}",
            reply.status, reply.code, reply.body
        );
        associated.push(record_arn);
    }
    associated.sort();

    let first = call(&router, "GET", "/associations?maxResults=1", None).await;
    let page = first.body["items"].as_array().cloned().unwrap_or_default();
    assert_eq!(
        page.len(),
        1,
        "case {case:?}: one association per page, got {page:?}"
    );
    let token = first.str_field("nextToken").to_string();
    assert!(
        !token.is_empty(),
        "case {case:?}: a page that left an association behind carries a nextToken, got {:?}",
        first.body
    );
    let second = call(
        &router,
        "GET",
        &format!(
            "/associations?maxResults=1&nextToken={}",
            encode_label(&token)
        ),
        None,
    )
    .await;
    let rest = second.body["items"].as_array().cloned().unwrap_or_default();
    assert_eq!(
        rest.len(),
        1,
        "case {case:?}: the resumed association page carries what was left, got {rest:?}"
    );
    let paged: Vec<&str> = page
        .iter()
        .chain(rest.iter())
        .map(|item| item["recordArn"].as_str().unwrap_or_default())
        .collect();
    assert_eq!(
        paged,
        associated.iter().map(String::as_str).collect::<Vec<&str>>(),
        "case {case:?}: the association pages together are the collection, in its own order"
    );

    let refused = call(&router, "GET", "/associations?nextToken=notatoken", None).await;
    assert_eq!(
        (refused.status, refused.code.as_str()),
        (400, "ValidationException"),
        "case {case:?}: a token this service did not issue is refused, got {} {:?} with {:?}",
        refused.status,
        refused.code,
        refused.body
    );
}

/// One row of the delete-transition table: a publisher to create, and whether the test waits
/// for the domain verification the clock owes before deleting it. The rows differ along the
/// status the delete finds the publisher in, the shape of its domain and whether it carries
/// tags, because the rule is about the state a read reports and not about one publisher.
struct DeleteCase {
    case: &'static str,
    domain: &'static str,
    tags: Option<&'static str>,
    verified_first: bool,
}

/// How this service states that the publisher an ARN named is not there. Fixed text that
/// names the resource class and nothing else (`smithy_query(query="shape",
/// shape="ResourceNotFoundException")` models the member; the wording is the service's).
const PUBLISHER_NOT_FOUND: &str = "Publisher not found.";

#[tokio::test]
async fn an_accepted_publisher_delete_changes_nothing_a_read_reports_until_the_publisher_is_gone()
{
    // `DeletePublisher` answers a success that carries no output at all, so it publishes no
    // status: the publisher reads back exactly as the delete found it until the removal the
    // clock owes takes it away, and from then on every read of the ARN is not-found. A
    // repeat delete is refused the whole way: a conflict while the delete is in flight, and
    // not-found once it has taken effect.
    let cases = [
        DeleteCase {
            case: "a publisher still waiting for its domain to verify",
            domain: "acme.example",
            tags: None,
            verified_first: false,
        },
        DeleteCase {
            case: "a publisher whose domain is verified",
            domain: "tools.acme.example",
            tags: None,
            verified_first: true,
        },
        DeleteCase {
            case: "a publisher that carries tags",
            domain: "eu.west.acme.example",
            tags: Some("catalog"),
            verified_first: false,
        },
        DeleteCase {
            case: "a verified publisher of a single-label domain",
            domain: "a-very-long-label.example",
            tags: Some("gold"),
            verified_first: true,
        },
    ];

    for DeleteCase {
        case,
        domain,
        tags,
        verified_first,
    } in cases
    {
        let router = router();
        let arn = if verified_first && tags.is_none() {
            active_publisher(&router, case, domain).await
        } else {
            let mut body = json!({ "value": { "domain": domain } });
            if let Some(team) = tags {
                body["tags"] = json!({ "team": team });
            }
            let created = call(&router, "POST", "/publishers", Some(body)).await;
            assert_eq!(
                created.status, 201,
                "case {case:?}: CreatePublisher answers 201, got {} {:?} with {:?}",
                created.status, created.code, created.body
            );
            let arn = created.str_field("publisherArn").to_string();
            if verified_first {
                let started = std::time::Instant::now();
                loop {
                    let polled = call(
                        &router,
                        "GET",
                        &format!("/publishers/{}", encode_label(&arn)),
                        None,
                    )
                    .await;
                    if polled.str_field("status") == "ACTIVE" {
                        break;
                    }
                    assert!(
                        started.elapsed() < TRANSITION_DEADLINE,
                        "case {case:?}: a created publisher's domain verifies, last answer {} \
                         {:?} with {:?}",
                        polled.status,
                        polled.code,
                        polled.body
                    );
                    tokio::time::sleep(POLL_INTERVAL).await;
                }
            }
            arn
        };

        // What the delete finds: everything a read reports about the publisher.
        let before = call(
            &router,
            "GET",
            &format!("/publishers/{}", encode_label(&arn)),
            None,
        )
        .await;
        assert_eq!(
            before.status, 200,
            "case {case:?}: the publisher reads back before the delete, got {} {:?} with {:?}",
            before.status, before.code, before.body
        );

        let deleted = call(
            &router,
            "DELETE",
            &format!("/publishers/{}", encode_label(&arn)),
            None,
        )
        .await;
        assert_eq!(
            (deleted.status, deleted.body.clone()),
            (204, Value::Null),
            "case {case:?}: DeletePublisher answers 204 and carries no output, got {} {:?} with \
             {:?}",
            deleted.status,
            deleted.code,
            deleted.body
        );

        // Wait on the CONDITION the removal is: every look until then reports the publisher
        // the delete found, and the delete repeated in that window is refused rather than
        // performed again.
        //
        // A publisher only ever goes from present to gone, so the three looks are ordered to
        // make that monotone: the LISTING is taken first and the single read after it, so a
        // read that still answers 200 was taken at a LATER instant than a listing that must
        // therefore still have carried the publisher. Once the read answers 404 the listing is
        // taken again, after it, for the same reason.
        let started = std::time::Instant::now();
        loop {
            let listed = call(&router, "GET", "/publishers", None).await;
            let read = call(
                &router,
                "GET",
                &format!("/publishers/{}", encode_label(&arn)),
                None,
            )
            .await;
            let again = call(
                &router,
                "DELETE",
                &format!("/publishers/{}", encode_label(&arn)),
                None,
            )
            .await;
            let listed = if read.status == 404 {
                call(&router, "GET", "/publishers", None).await
            } else {
                listed
            };
            let items = listed.body["items"].as_array().cloned().unwrap_or_default();
            let listed_statuses: Vec<&str> = items
                .iter()
                .filter(|item| item["publisherArn"].as_str() == Some(arn.as_str()))
                .map(|item| item["status"].as_str().unwrap_or_default())
                .collect();

            if read.status == 404 {
                assert_eq!(
                    (read.code.as_str(), read.str_field("message")),
                    ("ResourceNotFoundException", PUBLISHER_NOT_FOUND),
                    "case {case:?}: a removed publisher reads back as not found, got {} {:?} \
                     with {:?}",
                    read.status,
                    read.code,
                    read.body
                );
                assert_eq!(
                    (again.status, again.code.as_str(), again.str_field("message")),
                    (404, "ResourceNotFoundException", PUBLISHER_NOT_FOUND),
                    "case {case:?}: a delete of a publisher that is gone is not found, got {} \
                     {:?} with {:?}",
                    again.status,
                    again.code,
                    again.body
                );
                assert!(
                    listed_statuses.is_empty(),
                    "case {case:?}: a removed publisher is listed no more, got {items:?}"
                );
                break;
            }

            assert_eq!(
                read.body,
                before.body,
                "case {case:?}: a publisher whose delete is in flight reads back exactly as the \
                 delete found it — status {:?}, not a status of its own — got {:?}",
                before.str_field("status"),
                read.body
            );
            assert_eq!(
                listed_statuses,
                vec![before.str_field("status")],
                "case {case:?}: the listing reports the publisher in the status the delete found \
                 it in while it is still there, got {items:?}"
            );
            assert!(
                (again.status == 409 && again.code == "ConflictException")
                    || (again.status == 404
                        && again.code == "ResourceNotFoundException"
                        && again.str_field("message") == PUBLISHER_NOT_FOUND),
                "case {case:?}: a repeat delete is refused — a conflict while the delete is in \
                 flight, not found once it has taken effect — got {} {:?} with {:?}",
                again.status,
                again.code,
                again.body
            );
            assert!(
                started.elapsed() < TRANSITION_DEADLINE,
                "case {case:?}: a deleted publisher is removed, last answer {} {:?} with {:?}",
                read.status,
                read.code,
                read.body
            );
            tokio::time::sleep(POLL_INTERVAL).await;
        }
    }
}

#[tokio::test]
async fn a_publisher_whose_delete_is_in_flight_takes_no_new_association() {
    // "A delete is in progress. You can't associate registry records with the publisher"
    // (`smithy_query(query="shape", shape="VerificationStatus")`): the publisher still reads
    // back in the status the delete found it in, so the association is refused for the delete
    // that is in flight and no association is ever created for it.
    let case = "associate a record with a publisher whose delete is in flight";
    let router = router();
    let registry_id = ready_registry(&router, case, "catalog-delete-window").await;
    let record_arn = approved_record(&router, case, &registry_id, "checkout", "MCP").await;
    let publisher = active_publisher(&router, case, "acme.example").await;

    let deleted = call(
        &router,
        "DELETE",
        &format!("/publishers/{}", encode_label(&publisher)),
        None,
    )
    .await;
    assert_eq!(
        deleted.status, 204,
        "case {case:?}: DeletePublisher answers 204, got {} {:?} with {:?}",
        deleted.status, deleted.code, deleted.body
    );

    let refused = call(
        &router,
        "POST",
        "/associations",
        Some(json!({ "publisherArn": publisher, "recordArn": record_arn })),
    )
    .await;
    assert!(
        (refused.status == 409 && refused.code == "ConflictException")
            || (refused.status == 400 && refused.code == "ValidationException"),
        "case {case:?}: an association for a publisher on its way out is refused — a conflict \
         while the delete is in flight, a field that resolves to nothing once it is gone — got \
         {} {:?} with {:?}",
        refused.status,
        refused.code,
        refused.body
    );
    assert!(
        listed_associations(&router, case, None).await.is_empty(),
        "case {case:?}: no association is created for a publisher whose delete was accepted"
    );
}

#[tokio::test]
async fn verification_restarts_only_for_a_publisher_whose_verification_settled() {
    let case = "verification restart";
    let router = router();
    let publisher = active_publisher(&router, case, "acme.example").await;
    let before = call(
        &router,
        "GET",
        &format!("/publishers/{}", encode_label(&publisher)),
        None,
    )
    .await;

    // "The request fails with ConflictException when the publisher is ACTIVE, verification is
    // already in progress (ACTION_REQUIRED), or the publisher is being deleted"; an ARN that
    // names no publisher of this account is DENIED instead, opaquely, because this operation
    // models no not-found error at all and a not-found answer would disclose what the denial
    // withholds.
    let rows: Vec<(&str, String, u16, &str, Option<&str>)> = vec![
        (
            "a publisher whose domain is verified",
            publisher.clone(),
            409,
            "ConflictException",
            None,
        ),
        (
            "an ARN that names no publisher",
            unknown_publisher_arn("nowhere.example"),
            403,
            "AccessDeniedException",
            Some(ACCESS_DENIED),
        ),
        (
            "the publisher's own ARN in another account",
            in_another_account(&publisher),
            403,
            "AccessDeniedException",
            Some(ACCESS_DENIED),
        ),
    ];

    for (row, arn, status, code, message) in rows {
        let refused = call(
            &router,
            "POST",
            &format!("/publishers/{}/verification", encode_label(&arn)),
            None,
        )
        .await;
        assert_eq!(
            (refused.status, refused.code.as_str()),
            (status, code),
            "case {row:?}: the restart is refused with {code} at {status}, got {} {:?} with {:?}",
            refused.status,
            refused.code,
            refused.body
        );
        if let Some(message) = message {
            assert_eq!(
                refused.str_field("message"),
                message,
                "case {row:?}: expected the opaque denial, got {:?}",
                refused.body
            );
        }
    }

    let after = call(
        &router,
        "GET",
        &format!("/publishers/{}", encode_label(&publisher)),
        None,
    )
    .await;
    assert_eq!(
        (
            after.str_field("status"),
            after.field("domainChallenge").clone(),
            after.field("updatedAt").clone(),
        ),
        (
            before.str_field("status"),
            before.field("domainChallenge").clone(),
            before.field("updatedAt").clone(),
        ),
        "case {case:?}: a refused restart writes nothing, got {:?}",
        after.body
    );
}

/// How this service refuses a restart of verification for a publisher whose verification is
/// still in flight — "the request fails with ConflictException when ... verification is already
/// in progress (ACTION_REQUIRED)". Fixed text naming the condition and nothing of the
/// publisher, as every other refusal of this surface is.
const VERIFICATION_IN_PROGRESS: &str = "Verification already in progress.";

#[tokio::test]
async fn a_restart_while_verification_is_in_flight_is_refused_as_already_in_progress() {
    // The rows differ along the domain the publisher was created for, so the refusal follows
    // from the verification being in flight rather than from one publisher.
    for (row, domain) in [
        ("an apex domain", "pending.example"),
        ("a subdomain", "tools.pending.example"),
    ] {
        let router = router();
        let created = call(
            &router,
            "POST",
            "/publishers",
            Some(json!({ "value": { "domain": domain } })),
        )
        .await;
        assert_eq!(
            (created.status, created.str_field("status")),
            (201, "ACTION_REQUIRED"),
            "case {row:?}: a created publisher waits for its domain to verify, got {} {:?} with \
             {:?}",
            created.status,
            created.code,
            created.body
        );
        let arn = created.str_field("publisherArn").to_string();
        let refused = call(
            &router,
            "POST",
            &format!("/publishers/{}/verification", encode_label(&arn)),
            None,
        )
        .await;
        assert_eq!(
            (refused.status, refused.code.as_str()),
            (409, "ConflictException"),
            "case {row:?}: a restart while verification is in flight is refused, got {} {:?} with \
             {:?}",
            refused.status,
            refused.code,
            refused.body
        );
        // A publisher's verification settles once, forwards: a read that still reports
        // `ACTION_REQUIRED` proves the restart above was refused in that status, so the
        // refusal is the one the in-flight condition states. (A read that reports a settled
        // verification leaves which of the two conditions the restart met undecided, so that
        // run asserts only that the refusal is one of the two this service states.)
        let read = call(
            &router,
            "GET",
            &format!("/publishers/{}", encode_label(&arn)),
            None,
        )
        .await;
        let message = refused.str_field("message");
        if read.str_field("status") == "ACTION_REQUIRED" {
            assert_eq!(
                message, VERIFICATION_IN_PROGRESS,
                "case {row:?}: expected the fixed in-flight refusal, got {:?}",
                refused.body
            );
        } else {
            assert!(
                message == VERIFICATION_IN_PROGRESS || message.contains(&arn),
                "case {row:?}: expected a refusal this service states for a restart, got {:?}",
                refused.body
            );
        }
        assert!(
            !message.contains("ACTION_REQUIRED"),
            "case {row:?}: the in-flight refusal names the condition and no status of its own, \
             got {:?}",
            refused.body
        );
    }
}

/// How this service denies a caller a read it is not entitled to make. Fixed text with no
/// variable parts, so the refusal names neither what was addressed nor whether it exists
/// (`smithy_query(query="shape", shape="AccessDeniedException")` models the member; the
/// wording is the service's).
const ACCESS_DENIED: &str = "Access denied.";

/// An account id that is not the one this emulator serves, for the row whose publisher ARN
/// names a publisher of another account.
const OTHER_ACCOUNT: &str = "210987654321";

/// The same publisher ARN in another account: only the account field differs, so that row
/// isolates the field the entitlement turns on. `PublisherIdentifierArn` names a global
/// resource, so its fields are `arn:<partition>:<service>::<account>:<resource>`.
fn in_another_account(publisher_arn: &str) -> String {
    let fields: Vec<&str> = publisher_arn.splitn(6, ':').collect();
    assert_eq!(
        fields.len(),
        6,
        "case {:?}: a publisher ARN carries six fields, got {publisher_arn:?}",
        "the ARN the row rewrites"
    );
    format!(
        "arn:{}:{}::{OTHER_ACCOUNT}:{}",
        fields[1], fields[2], fields[5]
    )
}

#[tokio::test]
async fn a_publisher_association_listing_is_authorized_against_the_publisher_it_names() {
    // "Pass publisherArn to list only the associations for that publisher": a listing
    // narrowed that way is a read OF that publisher, and this operation models no
    // `ResourceNotFoundException` at all — `AccessDeniedException` (403),
    // `InternalServerException`, `ThrottlingException` and `ValidationException` are the
    // whole set (`smithy_query(query="operation", operation="ListPublisherAssociations")`).
    // So a filter naming a publisher this account does not hold is DENIED, opaquely, rather
    // than answered with a page: an empty page would disclose exactly what a not-found would.
    let case = "association listing entitlement";
    let router = router();
    let registry_id = ready_registry(&router, case, "association-entitlement").await;
    let publisher = active_publisher(&router, case, "holder.example").await;
    let record_arn = approved_record(&router, case, &registry_id, "checkout", "MCP").await;
    let associated = call(
        &router,
        "POST",
        "/associations",
        Some(json!({ "recordArn": record_arn, "publisherArn": publisher })),
    )
    .await;
    assert_eq!(
        associated.status, 201,
        "case {case:?}: AssociatePublisher answers 201, got {} {:?} with {:?}",
        associated.status, associated.code, associated.body
    );
    // A second publisher this account holds, which holds no association of its own.
    let empty_holder = active_publisher(&router, case, "quiet.example").await;
    // And one it held and deleted: the removal is the clock's, so the test waits for it on
    // the CONDITION rather than for a span.
    let removed = active_publisher(&router, case, "gone.example").await;
    let deleted = call(
        &router,
        "DELETE",
        &format!("/publishers/{}", encode_label(&removed)),
        None,
    )
    .await;
    assert_eq!(
        deleted.status, 204,
        "case {case:?}: DeletePublisher answers 204, got {} {:?} with {:?}",
        deleted.status, deleted.code, deleted.body
    );
    let started = std::time::Instant::now();
    loop {
        let read = call(
            &router,
            "GET",
            &format!("/publishers/{}", encode_label(&removed)),
            None,
        )
        .await;
        if read.status == 404 {
            break;
        }
        assert!(
            started.elapsed() < TRANSITION_DEADLINE,
            "case {case:?}: a deleted publisher is removed, last answer {} {:?} with {:?}",
            read.status,
            read.code,
            read.body
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }

    // The rows differ along WHY the publisher the filter names is not one this account holds
    // — never created, created and removed, a held domain named with another publisher id, the
    // held publisher's own ARN in another account, an ARN of this namespace that names no
    // publisher resource at all — and along the other query parameters the request carries,
    // because the entitlement is decided before any paging is.
    let unknown = unknown_publisher_arn("nowhere.example");
    let denied: Vec<(&str, String)> = vec![
        (
            "a domain no publisher was ever created for",
            format!("/associations?publisherArn={}", encode_label(&unknown)),
        ),
        (
            "a publisher this account held and removed",
            format!("/associations?publisherArn={}", encode_label(&removed)),
        ),
        (
            "a held domain named with a publisher id the account does not hold",
            format!(
                "/associations?publisherArn={}",
                encode_label(&unknown_publisher_arn("holder.example"))
            ),
        ),
        (
            "the held publisher's own ARN in another account",
            format!(
                "/associations?publisherArn={}",
                encode_label(&in_another_account(&publisher))
            ),
        ),
        (
            "an ARN of this namespace that names no publisher resource",
            format!(
                "/associations?publisherArn={}",
                encode_label(&::engine::emulator_arn(ARN_NAMESPACE, "", "holder.example"))
            ),
        ),
        (
            "a denied publisher with a page size asked for as well",
            format!(
                "/associations?maxResults=1&publisherArn={}",
                encode_label(&unknown)
            ),
        ),
        (
            "a denied publisher with a token this service never issued",
            format!(
                "/associations?publisherArn={}&nextToken=notatoken",
                encode_label(&unknown)
            ),
        ),
    ];

    for (row, path) in denied {
        let refused = call(&router, "GET", &path, None).await;
        assert_eq!(
            (
                refused.status,
                refused.code.as_str(),
                refused.str_field("message")
            ),
            (403, "AccessDeniedException", ACCESS_DENIED),
            "case {row:?}: the listing is denied at 403 with the opaque refusal, got {} {:?} \
             with {:?}",
            refused.status,
            refused.code,
            refused.body
        );
        assert!(
            refused.field("items").is_null(),
            "case {row:?}: a denied listing reports no associations at all, got {:?}",
            refused.body
        );
    }

    // The listings this account IS entitled to are the listings it was: the publisher that
    // holds the association, a held publisher that holds none, and no filter at all. The
    // denials above wrote nothing, so each still reports what the association created.
    let allowed: Vec<(&str, Option<&str>, Vec<&str>)> = vec![
        (
            "the publisher that holds the association",
            Some(publisher.as_str()),
            vec![record_arn.as_str()],
        ),
        (
            "a held publisher that holds none",
            Some(empty_holder.as_str()),
            vec![],
        ),
        ("no filter at all", None, vec![record_arn.as_str()]),
    ];
    for (row, filter, wanted) in allowed {
        let listed = listed_associations(&router, row, filter).await;
        let got: Vec<&str> = listed
            .iter()
            .map(|association| association["recordArn"].as_str().unwrap_or_default())
            .collect();
        assert_eq!(
            got, wanted,
            "case {row:?}: the listing reports the associations the publisher holds, got \
             {listed:?}"
        );
    }
}

/// Edit a registry record: the PATCH every member of `patch` is applied through.
async fn patch_record(
    router: &MultiServiceRouter,
    registry_id: &str,
    record_id: &str,
    patch: Value,
) -> Reply {
    call(
        router,
        "PATCH",
        &format!(
            "/registries/{}/records/{}",
            encode_label(registry_id),
            encode_label(record_id)
        ),
        Some(patch),
    )
    .await
}

/// The summary `ListRegistryRecords` reports for one record of a registry.
async fn listed_record(
    router: &MultiServiceRouter,
    case: &str,
    registry_id: &str,
    record_id: &str,
) -> Value {
    let listed = call(
        router,
        "POST",
        &format!("/registries/{}/records-list", encode_label(registry_id)),
        Some(json!({})),
    )
    .await;
    assert_eq!(
        listed.status, 200,
        "case {case:?}: ListRegistryRecords answers 200, got {} {:?} with {:?}",
        listed.status, listed.code, listed.body
    );
    listed
        .field("registryRecords")
        .as_array()
        .and_then(|records| {
            records
                .iter()
                .find(|record| record["recordId"].as_str() == Some(record_id))
        })
        .cloned()
        .unwrap_or(Value::Null)
}

/// The public identifier a record's association reports, in the record's own read, in its
/// summary, and in the publisher surface's listing — the three paths that serve it, so a
/// test asserts on all of them at once and they cannot drift apart.
async fn reported_identifiers(
    router: &MultiServiceRouter,
    case: &str,
    registry_id: &str,
    record_arn: &str,
) -> Vec<(&'static str, String)> {
    let record_id = id_of(record_arn).to_string();
    let read = call(
        router,
        "GET",
        &format!(
            "/registries/{}/records/{}",
            encode_label(registry_id),
            encode_label(&record_id)
        ),
        None,
    )
    .await;
    let summary = listed_record(router, case, registry_id, &record_id).await;
    let held = listed_associations(router, case, None)
        .await
        .into_iter()
        .find(|association| association["recordArn"].as_str() == Some(record_arn))
        .unwrap_or(Value::Null);
    vec![
        (
            "GetRegistryRecord",
            read.field("publisherAssociation")["publicIdentifier"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
        ),
        (
            "ListRegistryRecords",
            summary["publisherAssociation"]["publicIdentifier"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
        ),
        (
            "ListPublisherAssociations",
            held["publicIdentifier"].as_str().unwrap_or_default().to_string(),
        ),
    ]
}

/// One row of the table below: the record an association is made for, the placement it is
/// made under, the edit applied to the record afterwards, and the identifier the record's
/// association assigns it before and after that edit.
struct RenameCase {
    case: &'static str,
    name: &'static str,
    record_type: &'static str,
    subdomain: Option<&'static str>,
    categories: &'static [&'static str],
    /// The edit, in the PATCH wrappers `UpdateRegistryRecord` declares.
    patch: Value,
    /// The name the record carries once the edit has settled.
    settles_named: &'static str,
    /// The identifier the association assigns the record as the association found it, and
    /// the one it assigns the record the edit leaves behind.
    before: String,
    after: String,
}

#[tokio::test]
async fn an_associated_records_public_identifier_follows_the_name_and_type_the_record_now_has() {
    let case = "an edited record's public identifier";
    let router = router();
    let domain = "acme.example";
    let registry_id = ready_registry(&router, case, "identifier-follows-the-record").await;
    let publisher = active_publisher(&router, case, domain).await;

    // The identity segment of a public identifier is "the registry record's name" and its
    // kind segment is "derived from the record type" (`smithy_query(query="doc",
    // shape="AssociatePublisherResponse", member="publicIdentifier")`), so both follow the
    // record rather than the record as the association found it. The rows differ along WHICH
    // of the two an edit changes — the name, the type, both, neither — and along the
    // placement the association was made under, since the authority and the categories are
    // the association's and an edit of the record changes neither.
    let rows: Vec<RenameCase> = vec![
        RenameCase {
            case: "a rename with no subdomain and no categories",
            name: "weather",
            record_type: "MCP",
            subdomain: None,
            categories: &[],
            patch: json!({ "name": "forecast" }),
            settles_named: "forecast",
            before: format!("urn:air:{domain}:weather:mcp"),
            after: format!("urn:air:{domain}:forecast:mcp"),
        },
        RenameCase {
            case: "a rename under a subdomain and two categories",
            name: "finance-agent",
            record_type: "AGENT",
            subdomain: Some("agents"),
            categories: &["financial", "money"],
            patch: json!({ "name": "treasury-agent" }),
            settles_named: "treasury-agent",
            before: format!("urn:air:agents.{domain}:financial/money/finance-agent:agent"),
            after: format!("urn:air:agents.{domain}:financial/money/treasury-agent:agent"),
        },
        RenameCase {
            case: "a retype to a record type that carries no kind",
            name: "atlas",
            record_type: "MCP",
            subdomain: None,
            categories: &["tools"],
            patch: json!({ "recordType": "GATEWAY" }),
            settles_named: "atlas",
            before: format!("urn:air:{domain}:tools/atlas:mcp"),
            after: format!("urn:air:{domain}:tools/atlas"),
        },
        RenameCase {
            case: "a rename and a retype in one edit",
            name: "pdf-skill",
            record_type: "SKILL",
            subdomain: Some("skills"),
            categories: &[],
            patch: json!({ "name": "pdf.tools", "recordType": "CUSTOM" }),
            settles_named: "pdf.tools",
            before: format!("urn:air:skills.{domain}:pdf-skill:skill"),
            after: format!("urn:air:skills.{domain}:pdf.tools:agent"),
        },
        RenameCase {
            case: "an edit that changes neither leaves the identifier alone",
            name: "crawler",
            record_type: "WEB_BOT",
            subdomain: None,
            categories: &["search"],
            patch: json!({ "description": { "optionalValue": "re-described" } }),
            settles_named: "crawler",
            before: format!("urn:air:{domain}:search/crawler:webbot"),
            after: format!("urn:air:{domain}:search/crawler:webbot"),
        },
    ];

    for RenameCase {
        case: row,
        name,
        record_type,
        subdomain,
        categories,
        patch,
        settles_named,
        before,
        after,
    } in rows
    {
        let record_arn = approved_record(&router, row, &registry_id, name, record_type).await;
        let record_id = id_of(&record_arn).to_string();
        let mut body = json!({ "recordArn": record_arn, "publisherArn": publisher });
        if let Some(subdomain) = subdomain {
            body["subdomain"] = json!(subdomain);
        }
        if !categories.is_empty() {
            body["categories"] = json!(categories);
        }
        let associated = call(&router, "POST", "/associations", Some(body)).await;
        assert_eq!(
            (associated.status, associated.str_field("publicIdentifier")),
            (201, before.as_str()),
            "case {row:?}: the association mints the identifier of the record as it stands, got \
             {} {:?} with {:?}",
            associated.status,
            associated.code,
            associated.body
        );

        let edited = patch_record(&router, &registry_id, &record_id, patch).await;
        assert_eq!(
            edited.status, 202,
            "case {row:?}: UpdateRegistryRecord answers 202, got {} {:?} with {:?}",
            edited.status, edited.code, edited.body
        );
        // The edit takes the record out of the registry's approval workflow, so the status
        // the clock owes it is `DRAFT`; the wait is on that condition.
        let settled = record_reaching(&router, row, &registry_id, &record_id, "DRAFT").await;
        assert_eq!(
            settled.str_field("name"),
            settles_named,
            "case {row:?}: the edit is persisted on the record, got {:?}",
            settled.body
        );

        for (path, reported) in reported_identifiers(&router, row, &registry_id, &record_arn).await
        {
            assert_eq!(
                reported, after,
                "case {row:?}: {path} reports the identifier the record as it now stands mints, \
                 got {reported:?}"
            );
        }
    }
}

#[tokio::test]
async fn renaming_an_associated_record_frees_its_identifier_and_is_held_to_their_uniqueness() {
    let case = "an identifier a rename frees and takes";
    let router = router();
    let domain = "acme.example";
    let registry_id = ready_registry(&router, case, "identifier-uniqueness-one").await;
    // The namesake lives in ANOTHER registry: record names are unique within a registry, so
    // only a record of another registry can hold the name an associated record left behind
    // while that record is still there.
    let other_registry = ready_registry(&router, case, "identifier-uniqueness-two").await;
    let publisher = active_publisher(&router, case, domain).await;

    let record_arn = approved_record(&router, case, &registry_id, "weather", "MCP").await;
    let record_id = id_of(&record_arn).to_string();
    let associated = call(
        &router,
        "POST",
        "/associations",
        Some(json!({ "recordArn": record_arn, "publisherArn": publisher })),
    )
    .await;
    assert_eq!(
        (associated.status, associated.str_field("publicIdentifier")),
        (201, format!("urn:air:{domain}:weather:mcp").as_str()),
        "case {case:?}: the association mints the identifier of the record as it stands, got {} \
         {:?} with {:?}",
        associated.status,
        associated.code,
        associated.body
    );

    // The rename moves the identifier with the record, which leaves the one the record held
    // free: a record that genuinely carries that name can be associated under the same
    // placement and is assigned it.
    let renamed = patch_record(
        &router,
        &registry_id,
        &record_id,
        json!({ "name": "forecast" }),
    )
    .await;
    assert_eq!(
        renamed.status, 202,
        "case {case:?}: the rename answers 202, got {} {:?} with {:?}",
        renamed.status, renamed.code, renamed.body
    );
    record_reaching(&router, case, &registry_id, &record_id, "DRAFT").await;

    let namesake = approved_record(&router, case, &other_registry, "weather", "MCP").await;
    let takes_it = call(
        &router,
        "POST",
        "/associations",
        Some(json!({ "recordArn": namesake, "publisherArn": publisher })),
    )
    .await;
    assert_eq!(
        (takes_it.status, takes_it.str_field("publicIdentifier")),
        (201, format!("urn:air:{domain}:weather:mcp").as_str()),
        "case {case:?}: the identifier the renamed record no longer mints is free for the record \
         that does, got {} {:?} with {:?}",
        takes_it.status,
        takes_it.code,
        takes_it.body
    );

    // And the uniqueness holds the other way about: an edit whose identifier another record's
    // association already holds is refused, with the sentence that states exactly that, and
    // the record is left as the edit found it. The rows differ along what the edit would
    // change — the name alone, the name together with another member — since the identifier
    // is what decides either.
    let refusals: Vec<(&str, Value)> = vec![
        ("a rename onto the held identifier", json!({ "name": "weather" })),
        (
            "a rename carried with another member",
            json!({ "name": "weather", "description": { "optionalValue": "renamed back" } }),
        ),
    ];
    for (row, patch) in refusals {
        let refused = patch_record(&router, &registry_id, &record_id, patch).await;
        assert_eq!(
            (
                refused.status,
                refused.code.as_str(),
                refused.str_field("message")
            ),
            (
                409,
                "ConflictException",
                format!(
                    "Public identifier urn:air:{domain}:weather:mcp is already held by registry \
                     record {namesake}"
                )
                .as_str()
            ),
            "case {row:?}: the edit is refused for the identifier it would take, got {} {:?} with \
             {:?}",
            refused.status,
            refused.code,
            refused.body
        );
        let read = call(
            &router,
            "GET",
            &format!(
                "/registries/{}/records/{}",
                encode_label(&registry_id),
                encode_label(&record_id)
            ),
            None,
        )
        .await;
        assert_eq!(
            (
                read.str_field("name"),
                read.field("publisherAssociation")["publicIdentifier"]
                    .as_str()
                    .unwrap_or_default(),
            ),
            ("forecast", format!("urn:air:{domain}:forecast:mcp").as_str()),
            "case {row:?}: the refused edit wrote nothing, got {:?}",
            read.body
        );
    }

    // Both associations are still exactly one each, and neither identifier moved.
    let mut held: Vec<(String, String)> = listed_associations(&router, case, None)
        .await
        .into_iter()
        .map(|association| {
            (
                association["recordArn"].as_str().unwrap_or_default().to_string(),
                association["publicIdentifier"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
            )
        })
        .collect();
    held.sort();
    let mut wanted = vec![
        (record_arn.clone(), format!("urn:air:{domain}:forecast:mcp")),
        (namesake.clone(), format!("urn:air:{domain}:weather:mcp")),
    ];
    wanted.sort();
    assert_eq!(
        held, wanted,
        "case {case:?}: each record holds the identifier its own name and type mint"
    );
}

/// `arn` with one of its colon-separated fields replaced, so a row below can address one
/// record by another ARN of the shape `RegistryRecordArn` admits (pattern
/// `^arn:aws(-[^:]+)?:agent-registry:[a-z0-9-]+:[0-9]{12}:registry/[a-zA-Z0-9]{12,16}/record/[a-zA-Z0-9]{12}$`,
/// `smithy_query(query="shape", shape="RegistryRecordArn")`): field 1 is the partition and
/// field 3 the region. The resource part carries no `:`, so the split stops before it.
fn with_arn_field(arn: &str, field: usize, value: &str) -> String {
    let mut fields: Vec<&str> = arn.splitn(6, ':').collect();
    assert_eq!(
        fields.len(),
        6,
        "case {:?}: a registry record ARN carries six fields, got {arn:?}",
        "the ARN the row rewrites"
    );
    fields[field] = value;
    fields.join(":")
}

/// One row of the addressing table below: how the record's ARN is spelled in the requests
/// that act on its association, and the decision recorded through that spelling.
struct Addressed {
    row: &'static str,
    record: &'static str,
    /// The addressing form, built from the ARN the record's own create answered.
    spell: fn(&str) -> String,
    decision: &'static str,
    reason: &'static str,
}

#[tokio::test]
async fn an_associations_decision_and_release_reach_the_association_the_create_made() {
    // An association is addressed by the ARN of the registry record it binds, and one record
    // is named by every ARN `RegistryRecordArn` admits for it, while the association is held
    // under the ARN the stored record carries. So the create, the decision and the release
    // resolve one request's ARN to one association: whichever admitted form a row spells,
    // the decision lands on the association the create made and the release removes it.
    //
    // The rows differ along the ARN field the spelling varies in — none, the region (at two
    // lengths), the partition (at two of the ones the pattern admits) — and along the
    // decision recorded through it.
    let case = "association addressing";
    let router = router();
    let registry_id = ready_registry(&router, case, "association-addressing").await;
    let publisher = active_publisher(&router, case, "addressing.example").await;

    let rows = vec![
        Addressed {
            row: "the ARN the record's own create answered",
            record: "addressed-as-created",
            spell: |arn| arn.to_string(),
            decision: "APPROVED",
            reason: "meets the catalogue bar",
        },
        Addressed {
            row: "another well-formed region",
            record: "addressed-in-another-region",
            spell: |arn| with_arn_field(arn, 3, "us-east-1"),
            decision: "REJECTED",
            reason: "fails the catalogue bar",
        },
        Addressed {
            row: "a longer region",
            record: "addressed-in-a-longer-region",
            spell: |arn| with_arn_field(arn, 3, "ap-southeast-4"),
            decision: "APPROVED",
            reason: "reviewed by the catalogue team",
        },
        Addressed {
            row: "another partition",
            record: "addressed-in-another-partition",
            spell: |arn| with_arn_field(arn, 1, "aws-us-gov"),
            decision: "REJECTED",
            reason: "withdrawn by the publisher",
        },
        Addressed {
            row: "a partition of another length",
            record: "addressed-in-a-short-partition",
            spell: |arn| with_arn_field(arn, 1, "aws-cn"),
            decision: "APPROVED",
            reason: "re-reviewed after an edit",
        },
    ];

    for Addressed {
        row,
        record,
        spell,
        decision,
        reason,
    } in rows
    {
        let record_arn = approved_record(&router, case, &registry_id, record, "MCP").await;
        let addressed = spell(&record_arn);

        let associated = call(
            &router,
            "POST",
            "/associations",
            Some(json!({ "recordArn": addressed, "publisherArn": publisher })),
        )
        .await;
        assert_eq!(
            (associated.status, associated.str_field("recordArn")),
            (201, record_arn.as_str()),
            "case {row:?}: the association for {addressed:?} is created and answers the ARN the \
             stored record carries, got {} {:?} with {:?}",
            associated.status,
            associated.code,
            associated.body
        );

        // The decision reaches the association that create made, rather than a 403 for an
        // association nobody holds.
        let decided = call(
            &router,
            "PATCH",
            &format!("/associations/{addressed}"),
            Some(json!({ "approvalStatus": decision, "approvalStatusReason": reason })),
        )
        .await;
        assert_eq!(
            decided.status, 200,
            "case {row:?}: a decision addressed as {addressed:?} answers 200, got {} {:?} with \
             {:?}",
            decided.status, decided.code, decided.body
        );
        let held = listed_associations(&router, row, None).await;
        let mine: Vec<&Value> = held
            .iter()
            .filter(|item| item["recordArn"].as_str() == Some(record_arn.as_str()))
            .collect();
        assert_eq!(
            mine.len(),
            1,
            "case {row:?}: the record holds the one association the create made, got {held:?}"
        );
        assert_eq!(
            (
                mine[0]["status"].as_str().unwrap_or_default(),
                mine[0]["statusReason"].as_str()
            ),
            (decision, Some(reason)),
            "case {row:?}: the association reports the decision recorded through {addressed:?}, \
             got {:?}",
            mine[0]
        );

        // And the release reaches it too: it is gone from the listing, and the record is free
        // to be associated afresh rather than answering 409 after a 204.
        let released = call(
            &router,
            "DELETE",
            &format!("/associations/{addressed}"),
            None,
        )
        .await;
        assert_eq!(
            released.status, 204,
            "case {row:?}: a release addressed as {addressed:?} answers 204, got {} {:?} with {:?}",
            released.status, released.code, released.body
        );
        let held = listed_associations(&router, row, None).await;
        assert!(
            !held
                .iter()
                .any(|item| item["recordArn"].as_str() == Some(record_arn.as_str())),
            "case {row:?}: the released association is gone from the listing, got {held:?}"
        );
        let again = call(
            &router,
            "POST",
            "/associations",
            Some(json!({ "recordArn": addressed, "publisherArn": publisher })),
        )
        .await;
        assert_eq!(
            (again.status, again.str_field("status")),
            (201, "PENDING_APPROVAL"),
            "case {row:?}: the record whose association was released is associated afresh, got {} \
             {:?} with {:?}",
            again.status,
            again.code,
            again.body
        );
    }
}

#[tokio::test]
async fn a_decision_on_an_association_this_account_does_not_hold_is_denied_opaquely() {
    // "If the caller has no publisher association for the registry record, the request fails
    // with AccessDeniedException." The refusal is this service's one authorization sentence:
    // fixed text that names neither the record it was asked about nor whether an association
    // for it exists, so the 403 is no oracle for which records are associated.
    let case = "a decision with no association";
    let router = router();
    let registry_id = ready_registry(&router, case, "decision-entitlement").await;
    let publisher = active_publisher(&router, case, "curator.example").await;

    // A record this account approved and never associated.
    let never = approved_record(&router, case, &registry_id, "never-associated", "MCP").await;
    // One it associated and then disassociated, so the association is gone rather than absent
    // from the start.
    let released = approved_record(&router, case, &registry_id, "released", "MCP").await;
    let associated = call(
        &router,
        "POST",
        "/associations",
        Some(json!({ "recordArn": released, "publisherArn": publisher })),
    )
    .await;
    assert_eq!(
        associated.status, 201,
        "case {case:?}: AssociatePublisher answers 201, got {} {:?} with {:?}",
        associated.status, associated.code, associated.body
    );
    let disassociated = call(&router, "DELETE", &format!("/associations/{released}"), None).await;
    assert_eq!(
        disassociated.status, 204,
        "case {case:?}: DisassociatePublisher answers 204, got {} {:?} with {:?}",
        disassociated.status, disassociated.code, disassociated.body
    );

    // The rows differ along WHY the caller holds no association for the record the decision
    // names — never associated, associated and released, no such record at all — and along the
    // decision the request carries, because the entitlement is decided before the decision is.
    let denied: Vec<(&str, String, Value)> = vec![
        (
            "a record this account never associated",
            never.clone(),
            json!({ "approvalStatus": "APPROVED", "approvalStatusReason": "meets the bar" }),
        ),
        (
            "a record whose association was released",
            released.clone(),
            json!({ "approvalStatus": "APPROVED", "approvalStatusReason": "" }),
        ),
        (
            "a record ARN naming no record at all",
            unknown_record_arn(),
            json!({ "approvalStatus": "REJECTED", "approvalStatusReason": "fails the bar" }),
        ),
    ];
    for (row, record_arn, decision) in denied {
        let refused = call(
            &router,
            "PATCH",
            &format!("/associations/{record_arn}"),
            Some(decision),
        )
        .await;
        assert_eq!(
            (
                refused.status,
                refused.code.as_str(),
                refused.str_field("message")
            ),
            (403, "AccessDeniedException", ACCESS_DENIED),
            "case {row:?}: the decision is denied at 403 with the opaque refusal, got {} {:?} \
             with {:?}",
            refused.status,
            refused.code,
            refused.body
        );
        assert!(
            !refused.str_field("message").contains(&record_arn),
            "case {row:?}: the refusal discloses nothing of the record it was asked about, got \
             {:?}",
            refused.body
        );
    }

    // And the decision the account IS entitled to make is still made: the denials refused a
    // request rather than the operation.
    let held = approved_record(&router, case, &registry_id, "held", "MCP").await;
    let associated = call(
        &router,
        "POST",
        "/associations",
        Some(json!({ "recordArn": held, "publisherArn": publisher })),
    )
    .await;
    assert_eq!(
        associated.status, 201,
        "case {case:?}: the record this account holds is associated, got {} {:?} with {:?}",
        associated.status, associated.code, associated.body
    );
    let decided = call(
        &router,
        "PATCH",
        &format!("/associations/{held}"),
        Some(json!({ "approvalStatus": "APPROVED", "approvalStatusReason": "meets the bar" })),
    )
    .await;
    assert_eq!(
        decided.status, 200,
        "case {case:?}: a decision on the association this account holds answers 200, got {} {:?} \
         with {:?}",
        decided.status, decided.code, decided.body
    );
}
