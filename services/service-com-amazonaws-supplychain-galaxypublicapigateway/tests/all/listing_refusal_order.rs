// SPDX-License-Identifier: CC0-1.0

//! In which order an instance-scoped LISTING of this service refuses a request, driven over
//! the wire (restJson1, signing name `scn`) through the same `MultiServiceRouter` the
//! emulator's front door uses — so every assertion is about what a real client observes.
//!
//! RULE under test: on an instance-scoped call the MODELLED constraints of the request are
//! held first — the page size's own minimum among them, whichever listing is asked — then the
//! addressed instance is authorized and whatever container the URI addresses the resource
//! inside of is looked up, and only then are the rules the HANDLER itself states about values
//! of the request asked at all (a `nextToken` the listing did not issue, and the page size's
//! MAXIMUM on the one listing whose recorded refusals put it after the address). So a request
//! whose address names nothing is answered as that address failure, never as a value to
//! correct in a request that could not have been served either way.
//!
//! The table spans what the rule generalises over: every instance-scoped listing of this
//! service (five of them, over three URI shapes — instance-scoped, namespace-scoped and
//! flow-scoped), which bound of `maxResults` the listing's own page-size shape declares
//! (`@range(min: 0)` for `DataIntegrationFlowMaxResults` and `DataLakeDatasetMaxResults`,
//! `@range(min: 1)` for `DataLakeNamespaceMaxResults`, `DataIntegrationEventMaxResults` and
//! `DataIntegrationFlowExecutionMaxResults`, each `max: 20`), which part of the address is
//! unresolvable (the instance, or the container inside an authorized instance), and which
//! value of the request is the one at fault (a page size under its member's minimum, one over
//! its maximum, a forged token, or nothing at all).

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_supplychain_galaxypublicapigateway::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The region these cases sign for.
const REGION: &str = "us-east-1";

/// The bounds of a page every listing of this service is held to, as each listing's own
/// page-size shape declares its `@range`: the minimum differs per shape (see [`LISTINGS`]) and
/// the maximum is twenty for every one of them. Written out HERE rather than read from the
/// crate: the bound a refusal quotes is the requirement, so a drift in the constant the handler
/// answers from fails this suite instead of travelling with it.
const PUBLISHED_MAX_MAX_RESULTS: i64 = 20;

/// The sentence a paginated read refuses a `nextToken` it did not issue with.
const UNISSUED_TOKEN_SENTENCE: &str = "nextToken is not a pagination token this service issued";

/// An `instanceId` of the modelled `UUID` form that no `CreateInstance` of a case minted.
const UNKNOWN_INSTANCE: &str = "00000000-0000-4000-8000-000000000000";

/// A namespace name of the modelled form (`^[a-z0-9_]+$`) no instance's data lake holds, and
/// a flow name of the modelled form (`^[A-Za-z0-9-]+$`) no instance holds a flow under.
const UNKNOWN_NAMESPACE: &str = "no_such_namespace";
const UNKNOWN_FLOW: &str = "no-such-flow";

/// A namespace every instance's data lake comes with
/// (`crate::state::PREDEFINED_NAMESPACES`), so a dataset listing addressed to it has a
/// resolvable address without a case creating anything inside it.
const PREDEFINED_NAMESPACE: &str = "default";

/// The emulator under test: one engine, one service, driven through the router.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // Keep the test independent of how this process was launched: no authenticator, so a
        // request routes on its credential scope alone.
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(engine));
        Self { router }
    }

    /// Send one request and return its HTTP status and JSON body.
    async fn send(&self, method: &str, path: &str, body: Option<Value>) -> (u16, Value) {
        let body_bytes = match &body {
            Some(value) => Bytes::from(serde_json::to_vec(value).expect("serialize request body")),
            None => Bytes::new(),
        };
        // A SigV4 `Authorization` header whose credential scope names this service (`scn`),
        // which is how the router picks the service that claims the request.
        let credential = format!(
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/scn/aws4_request, \
             SignedHeaders=host, Signature=00"
        );
        let request = http::Request::builder()
            .method(method)
            .uri(format!("https://scn.{REGION}.amazonaws.com{path}"))
            .header("host", format!("scn.{REGION}.amazonaws.com"))
            .header("authorization", credential)
            .header("content-type", "application/json")
            .body(body_bytes)
            .expect("build the request");

        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let bytes = response.into_body();
        let parsed = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap_or_else(|error| {
                panic!(
                    "{method} {path}: body is not JSON ({error}): {}",
                    String::from_utf8_lossy(&bytes)
                )
            })
        };
        (status, parsed)
    }

    /// A live instance of this account, created through `CreateInstance`.
    async fn given_instance(&self, name: &str) -> String {
        let (status, body) = self
            .send("POST", "/api/instance", Some(json!({ "instanceName": name })))
            .await;
        assert_eq!(
            status, 200,
            "CreateInstance expected 200, got {status} with {body}"
        );
        body.get("instance")
            .and_then(|instance| instance.get("instanceId"))
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("CreateInstance carried no instanceId: {body}"))
            .to_string()
    }

    /// One listing, with `query` appended verbatim.
    async fn list(&self, path: &str, query: &str) -> (u16, Value) {
        let path = if query.is_empty() {
            path.to_string()
        } else {
            format!("{path}?{query}")
        };
        self.send("GET", &path, None).await
    }
}

/// The error code of a refusal envelope (restJson1 renders it in `__type`).
fn error_code(case: &str, body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: refusal carries no `__type`: {body}"))
        .rsplit('#')
        .next()
        .unwrap_or_default()
        .to_string()
}

/// The `message` of a refusal envelope.
fn error_message(case: &str, body: &Value) -> String {
    body.get("message")
        .or_else(|| body.get("Message"))
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: refusal carries no message: {body}"))
        .to_string()
}

/// The URI prefix the DATA LAKE API of this gateway serves its routes under, as the model's
/// own `@http` patterns spell it, and the sentence that API states for a denial — the whole
/// sentence is fixed, and it names neither the instance nor the account.
const DATA_LAKE_URI_PREFIX: &str = "/api/datalake/";
const DATA_LAKE_DENIAL_SENTENCE: &str = "Access denied, instance not belong to account";

/// How the API serving `path` refuses a call whose `instanceId` names no instance of this
/// account: the data lake states its own fixed sentence, every other API of this gateway the
/// one naming the `instanceId` and the account.
fn expected_authorization_failure(path: &str, instance_id: &str) -> String {
    if path.starts_with(DATA_LAKE_URI_PREFIX) {
        return DATA_LAKE_DENIAL_SENTENCE.to_string();
    }
    format!(
        "Authorization Failed (Public). The instanceId {instance_id} does not exist, or does not \
         belong to the account {}",
        engine::emulator_account_id()
    )
}

/// How this service states one refused value of a request: AWS's envelope over one clause
/// naming the member and the requirement it broke.
fn expected_value_clause(member: &str, requirement: &str) -> String {
    format!(
        "1 validation error detected: Value at '{member}' failed to satisfy constraint: \
         {requirement}"
    )
}

/// What a refusal is expected to be: the status, the modelled error code and the sentence.
struct Refusal {
    status: u16,
    code: &'static str,
    message: String,
}

impl Refusal {
    /// The gateway's step-2 refusal of an instance this account does not hold, worded by the
    /// API serving `path`.
    fn authorization(path: &str, instance_id: &str) -> Self {
        Self {
            status: 403,
            code: "AccessDeniedException",
            message: expected_authorization_failure(path, instance_id),
        }
    }

    /// A refusal naming one value of the request, with the requirement it broke.
    fn value(member: &str, requirement: &str) -> Self {
        Self {
            status: 400,
            code: "ValidationException",
            message: expected_value_clause(member, requirement),
        }
    }

    /// A container the addressed instance does not hold.
    fn not_found(message: String) -> Self {
        Self {
            status: 404,
            code: "ResourceNotFoundException",
            message,
        }
    }
}

/// Assert one response IS `expected`, naming the case and the actual values.
fn assert_refused(case: &str, status: u16, body: &Value, expected: &Refusal) {
    assert_eq!(
        status, expected.status,
        "case {case:?}: expected HTTP {}, got {status} with {body}",
        expected.status
    );
    assert_eq!(
        error_code(case, body),
        expected.code,
        "case {case:?}: expected {}, got {body}",
        expected.code
    );
    assert_eq!(
        error_message(case, body),
        expected.message,
        "case {case:?}: expected {:?}, got {body}",
        expected.message
    );
}

/// One instance-scoped listing of this service, as a case addresses it.
struct Listing {
    /// The operation, for the case names.
    operation: &'static str,
    /// The URI of the listing, for an instance whose id is substituted for `{instance}`.
    path: &'static str,
    /// The minimum the listing's OWN page-size shape declares, which is what a page size
    /// under it is refused by — before the call's address is resolved, whichever listing it
    /// is.
    modelled_minimum: i64,
    /// Whether this listing judges the page size's MAXIMUM only once the call's address has
    /// resolved, so a page size past it on an unknown instance is answered as the
    /// authorization failure.
    judges_the_maximum_after_the_address: bool,
}

/// Every instance-scoped listing of this service, with the page-size minimum its own shape
/// declares (from the model's `@range` on each page-size shape) and where its maximum is
/// judged.
const LISTINGS: &[Listing] = &[
    Listing {
        operation: "ListDataIntegrationFlows",
        path: "/api/data-integration/instance/{instance}/data-integration-flows",
        modelled_minimum: 0,
        judges_the_maximum_after_the_address: true,
    },
    Listing {
        operation: "ListDataLakeDatasets",
        path: "/api/datalake/instance/{instance}/namespaces/default/datasets",
        modelled_minimum: 0,
        judges_the_maximum_after_the_address: false,
    },
    Listing {
        operation: "ListDataLakeNamespaces",
        path: "/api/datalake/instance/{instance}/namespaces",
        modelled_minimum: 1,
        judges_the_maximum_after_the_address: false,
    },
    Listing {
        operation: "ListDataIntegrationEvents",
        path: "/api-data/data-integration/instance/{instance}/data-integration-events",
        modelled_minimum: 1,
        judges_the_maximum_after_the_address: false,
    },
    Listing {
        operation: "ListDataIntegrationFlowExecutions",
        path: "/api-data/data-integration/instance/{instance}/data-integration-flows/a-flow/executions",
        modelled_minimum: 1,
        judges_the_maximum_after_the_address: false,
    },
];

impl Listing {
    /// This listing's URI for `instance_id`.
    fn path_for(&self, instance_id: &str) -> String {
        self.path.replace("{instance}", instance_id)
    }
}

/// RULE: a request addressed to an instance this account does not hold is answered as the
/// authorization failure, whatever this service's OWN rules would have said about the page
/// size or the token it carries — while a value a MODELLED constraint the boundary walk
/// applies refuses is still refused before the instance is authorized at all.
#[tokio::test]
async fn an_unresolvable_instance_outranks_every_rule_a_listing_states_itself() {
    let emulator = Emulator::new();

    for listing in LISTINGS {
        let path = listing.path_for(UNKNOWN_INSTANCE);

        // A page size BELOW the listing's own modelled minimum: a requirement about the
        // request, answered before the address is resolved whichever listing is asked.
        let under = listing.modelled_minimum - 1;
        let case = format!(
            "{}: maxResults={under} on an unknown instance",
            listing.operation
        );
        let expected = Refusal::value(
            "maxResults",
            &format!(
                "Member must have value greater than or equal to {}",
                listing.modelled_minimum
            ),
        );
        let (status, body) = emulator.list(&path, &format!("maxResults={under}")).await;
        assert_refused(&case, status, &body, &expected);

        // A token no listing issued: a rule the handler states, always asked after the
        // instance is authorized.
        let case = format!("{}: a forged token on an unknown instance", listing.operation);
        let (status, body) = emulator.list(&path, "nextToken=not-a-token").await;
        assert_refused(
            &case,
            status,
            &body,
            &Refusal::authorization(&path, UNKNOWN_INSTANCE),
        );

        // Both at once: the page size under the member's minimum is what the caller is told,
        // the token being the handler's own rule and asked after the address resolves.
        let case = format!(
            "{}: maxResults={under} and a forged token on an unknown instance",
            listing.operation
        );
        let (status, body) = emulator
            .list(&path, &format!("maxResults={under}&nextToken=not-a-token"))
            .await;
        assert_refused(&case, status, &body, &expected);

        // A page size PAST the maximum: answered about the member by every listing whose
        // member the boundary walk still judges, and as the address failure by the one whose
        // page size this service judges after the address resolves.
        let over = PUBLISHED_MAX_MAX_RESULTS + 1;
        let case = format!(
            "{}: maxResults={over} on an unknown instance",
            listing.operation
        );
        let expected = if listing.judges_the_maximum_after_the_address {
            Refusal::authorization(&path, UNKNOWN_INSTANCE)
        } else {
            Refusal::value(
                "maxResults",
                &format!(
                    "Member must have value less than or equal to {PUBLISHED_MAX_MAX_RESULTS}"
                ),
            )
        };
        let (status, body) = emulator.list(&path, &format!("maxResults={over}")).await;
        assert_refused(&case, status, &body, &expected);

        // A page size nothing objects to, and none at all: the authorization failure alone.
        for query in ["", "maxResults=1", "maxResults=20"] {
            let case = format!(
                "{}: {:?} on an unknown instance",
                listing.operation,
                if query.is_empty() { "no query" } else { query }
            );
            let (status, body) = emulator.list(&path, query).await;
            assert_refused(
                &case,
                status,
                &body,
                &Refusal::authorization(&path, UNKNOWN_INSTANCE),
            );
        }
    }
}

/// RULE: inside an AUTHORIZED instance, a container the URI addresses the resource inside of
/// is looked up before the handler's own rules too — so a listing of an unknown namespace or
/// of an unknown flow is answered as that resource's not-found, not as a page size to
/// correct.
#[tokio::test]
async fn an_unresolvable_container_outranks_every_rule_a_listing_states_itself() {
    let emulator = Emulator::new();
    let instance = emulator.given_instance("refusal-order-host").await;

    // `ListDataLakeDatasets`, whose page-size shape states a minimum of zero: the namespace's
    // not-found is what a page size the member admits is answered with.
    let datasets =
        format!("/api/datalake/instance/{instance}/namespaces/{UNKNOWN_NAMESPACE}/datasets");
    let namespace_not_found = format!("Namespace {UNKNOWN_NAMESPACE} not exist");
    for query in [
        "maxResults=0",
        "nextToken=not-a-token",
        "maxResults=0&nextToken=not-a-token",
        "maxResults=1",
        "",
    ] {
        let case = format!("ListDataLakeDatasets: {query:?} on an unknown namespace");
        let (status, body) = emulator.list(&datasets, query).await;
        assert_refused(
            &case,
            status,
            &body,
            &Refusal::not_found(namespace_not_found.clone()),
        );
    }

    // `ListDataIntegrationFlowExecutions`, whose page-size shape states a minimum of one: the
    // flow's not-found is what every value the walk admits is answered with.
    let executions = format!(
        "/api-data/data-integration/instance/{instance}/data-integration-flows/{UNKNOWN_FLOW}/executions"
    );
    let flow_not_found = format!("Flow {UNKNOWN_FLOW} does not exist in instance {instance}");
    for query in ["nextToken=not-a-token", "maxResults=1", "maxResults=20", ""] {
        let case = format!("ListDataIntegrationFlowExecutions: {query:?} on an unknown flow");
        let (status, body) = emulator.list(&executions, query).await;
        assert_refused(
            &case,
            status,
            &body,
            &Refusal::not_found(flow_not_found.clone()),
        );
    }
}

/// RULE: once the address resolves, the rules a listing states about the values of the
/// request are answered — a page size outside the range its own member declares is refused
/// with this service's own constraint wording, and so is a token it did not issue, while every
/// page size that member admits is served.
#[tokio::test]
async fn a_resolved_address_is_where_a_listings_own_rules_are_answered() {
    let emulator = Emulator::new();
    let instance = emulator.given_instance("refusal-order-served").await;

    // The two listings whose page-size shape states a minimum of zero, so a page of nothing is
    // a page they serve: both URI shapes, instance- and namespace-scoped.
    let rows: Vec<(&str, String, &str)> = vec![
        (
            "ListDataIntegrationFlows",
            format!("/api/data-integration/instance/{instance}/data-integration-flows"),
            "flows",
        ),
        (
            "ListDataLakeDatasets",
            format!(
                "/api/datalake/instance/{instance}/namespaces/{PREDEFINED_NAMESPACE}/datasets"
            ),
            "datasets",
        ),
    ];

    for (operation, path, items) in rows {
        let over = PUBLISHED_MAX_MAX_RESULTS + 1;
        let case = format!("{operation}: maxResults={over} inside a resolved address");
        let (status, body) = emulator.list(&path, &format!("maxResults={over}")).await;
        assert_refused(
            &case,
            status,
            &body,
            &Refusal::value(
                "maxResults",
                &format!(
                    "Member must have value less than or equal to {PUBLISHED_MAX_MAX_RESULTS}"
                ),
            ),
        );

        let case = format!("{operation}: a forged token inside a resolved address");
        let (status, body) = emulator.list(&path, "nextToken=not-a-token").await;
        assert_refused(
            &case,
            status,
            &body,
            &Refusal {
                status: 400,
                code: "ValidationException",
                message: UNISSUED_TOKEN_SENTENCE.to_string(),
            },
        );

        // Every page size the member admits is served, at both of its bounds: a page of
        // nothing is a page, and the largest page is not refused at the top of the range.
        for size in [0, PUBLISHED_MAX_MAX_RESULTS] {
            let case = format!("{operation}: maxResults={size} inside a resolved address");
            let (status, body) = emulator.list(&path, &format!("maxResults={size}")).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected HTTP 200, got {status} with {body}"
            );
            assert!(
                body.get(items).and_then(Value::as_array).is_some(),
                "case {case:?}: expected a `{items}` list, got {body}"
            );
        }
    }
}
