// SPDX-License-Identifier: CC0-1.0

//! The modelled constraints this model declares at the members of a UNION, driven over HTTP
//! through this service's own router so every assertion goes through routing, deserialization,
//! the handler and serialization.
//!
//! The rule under test: a value outside the `@length` bounds or the `@pattern` a member
//! declares is refused with the modelled `ValidationException` (HTTP 400), in the constraint
//! envelope this service states every such refusal in, before any state this service holds is
//! read or written — and that holds for every member the model declares one at, wherever in
//! the request that member sits. The framework's own validating walk applies NONE of the
//! requirements declared at a union member: the generated schema for such a member carries no
//! constraint traits at all, so these rules are only observable over the wire.
//!
//! The members driven here are the ones this model declares a constraint at below a registry's
//! discovery settings (`smithy_query(query="shape", shape="ClaimMatchValueType")` and
//! `smithy_query(query="shape", shape="SelfManagedLatticeResource")`):
//! `ClaimMatchValueType$matchValueString`, `ClaimMatchValueType$matchValueStringList` (and the
//! element shape that list carries) and
//! `SelfManagedLatticeResource$resourceConfigurationIdentifier`. The publisher identifier's own
//! member is driven by `publisher_identifier_constraints.rs`.
//!
//! Each test asserts over a TABLE of inputs whose rows differ along what the rule generalises
//! over — which member carries the value, which requirement it breaks, and which position in
//! the request it was given at — so a rule holds for a class of requests rather than for one
//! body. This suite needs THIS service and nothing else, so it lives in this crate.
//!
//! Every wait here is a wait on the CONDITION — a poll loop up to a generous deadline — so a
//! loaded host only polls more times.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The host that names this service's endpoint — the `endpointPrefix` its model publishes.
const HOST: &str = "agent-registry-control.us-west-2.amazonaws.com";

/// A SigV4 `Authorization` header whose credential scope names this service's signing name.
/// The signature is never checked: this router runs with request authentication off.
const AUTHORIZATION: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDTESTAGENTREGISTRY/20260101/us-west-2/agent-registry/aws4_request, \
     SignedHeaders=host;x-amz-date, Signature=0123456789abcdef";

/// How long a wait for the creation the clock owes a registry may take before a test gives up.
/// Generous on purpose: the wait is on the CONDITION, so a loaded host only polls more times.
const READY_DEADLINE: Duration = Duration::from_secs(30);

/// How long a poll loop pauses between two looks at the registry.
const POLL_INTERVAL: Duration = Duration::from_millis(20);

/// The expression `MatchValueString` declares, as a refusal of this service QUOTES it: the
/// model's own text (`smithy_query(query="shape", shape="ClaimMatchValueType")`) without the
/// pair of whole-value anchors it wraps it in, which is the rendering this service advertises.
const QUOTED_MATCH_VALUE_PATTERN: &str = r"[A-Za-z0-9_.:/-]+";

/// The expression `SelfManagedLatticeResource$resourceConfigurationIdentifier` declares, quoted
/// the same way (`smithy_query(query="shape", shape="SelfManagedLatticeResource")`).
const QUOTED_RESOURCE_CONFIGURATION_PATTERN: &str = r"((rcfg-[0-9a-z]{17})|(arn:[a-z0-9\-]+:vpc-lattice:[a-zA-Z0-9\-]+:\d{12}:resourceconfiguration/rcfg-[0-9a-z]{17}))";

/// A resource configuration id the expression admits: `rcfg-` and 17 lowercase alphanumerics,
/// which is also 22 characters — past the member's declared minimum of 20.
const CONFIGURATION_ID: &str = "rcfg-0a1b2c3d4e5f60718";

/// The identity provider metadata URL every authorizer below names, which `DiscoveryUrl`'s own
/// expression admits.
const DISCOVERY_URL: &str = "https://idp.example.com/.well-known/openid-configuration";

/// The member path a clause names for a value given under a CREATE's discovery settings.
const UNDER_CREATE: &str = "discoveryConfiguration.authorizerConfiguration.customJWTAuthorizer";

/// The same, for a value given under an UPDATE's: a patch names the configuration it would set
/// inside `UpdatedAuthorizerConfiguration$optionalValue`.
const UNDER_UPDATE: &str = "discoveryConfiguration.authorizerConfiguration.optionalValue.\
                            customJWTAuthorizer";

/// A registry id of `RegistryIdentifier`'s shape (`^[a-zA-Z0-9]{12,16}$`) that names no
/// registry this engine holds: a request carrying a value outside a declared constraint is
/// refused BEFORE any state is read, so such a request is answered 400 and not 404.
const UNHELD_REGISTRY_ID: &str = "unheldreg001";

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
        Some(value) => bytes::Bytes::from(serde_json::to_vec(value).expect("serializable body")),
        None => bytes::Bytes::new(),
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
    let code = code.rsplit(['#', '/']).next().unwrap_or_default().to_string();
    Reply { status, code, body }
}

/// The id at the end of a minted ARN.
fn id_of(arn: &str) -> &str {
    arn.rsplit('/').next().unwrap_or(arn)
}

/// The whole message a refusal over `clauses` states: one clause per broken requirement,
/// counted in the envelope this service words every constraint refusal in. Each entry is the
/// member path the value sat at and the requirement it had to satisfy.
fn refusal(clauses: &[Clause]) -> String {
    let stated: Vec<String> = clauses
        .iter()
        .map(|(at, requirement)| {
            format!("Value at '{at}' failed to satisfy constraint: {requirement}")
        })
        .collect();
    format!(
        "{} validation error{} detected: {}",
        clauses.len(),
        if clauses.len() == 1 { "" } else { "s" },
        stated.join("; ")
    )
}

/// The requirement clause a value outside `pattern` states.
fn pattern_requirement(pattern: &str) -> String {
    format!("Member must satisfy regular expression pattern: {pattern}")
}

/// The requirement clause a value under `min` states.
fn min_length_requirement(min: u32) -> String {
    format!("Member must have length greater than or equal to {min}")
}

/// The requirement clause a value past `max` states.
fn max_length_requirement(max: u32) -> String {
    format!("Member must have length less than or equal to {max}")
}

/// A custom JWT authorizer configuration whose one custom claim is matched against
/// `match_value`, as the request body spells it.
fn claim_matching(match_value: Value) -> Value {
    json!({
        "authorizerType": "CUSTOM_JWT",
        "authorizerConfiguration": {
            "customJWTAuthorizer": {
                "discoveryUrl": DISCOVERY_URL,
                // Member names and enum values are the model's own
                // (`smithy_query(query="shape", shape="CustomClaimValidationType")`).
                "customClaims": [{
                    "inboundTokenClaimName": "dept",
                    "inboundTokenClaimValueType": "STRING",
                    "authorizingClaimMatchValue": {
                        "claimMatchValue": match_value,
                        "claimMatchOperator": "EQUALS"
                    }
                }]
            }
        }
    })
}

/// A custom JWT authorizer configuration that reaches its identity provider through the
/// self-managed lattice resource `identifier`.
fn self_managed_endpoint(identifier: &str) -> Value {
    json!({
        "authorizerType": "CUSTOM_JWT",
        "authorizerConfiguration": {
            "customJWTAuthorizer": {
                "discoveryUrl": DISCOVERY_URL,
                "privateEndpoint": {
                    "selfManagedLatticeResource": {
                        "resourceConfigurationIdentifier": identifier
                    }
                }
            }
        }
    })
}

/// The same, as the endpoint an override names for one domain.
fn overridden_endpoint(identifier: &str) -> Value {
    json!({
        "authorizerType": "CUSTOM_JWT",
        "authorizerConfiguration": {
            "customJWTAuthorizer": {
                "discoveryUrl": DISCOVERY_URL,
                "privateEndpointOverrides": [{
                    "domain": "tools.acme.example",
                    "privateEndpoint": {
                        "selfManagedLatticeResource": {
                            "resourceConfigurationIdentifier": identifier
                        }
                    }
                }]
            }
        }
    })
}

/// Create a registry named `name` carrying `discovery`, and answer the reply.
async fn create_registry(
    router: &MultiServiceRouter,
    name: &str,
    discovery: Option<Value>,
) -> Reply {
    let mut body = json!({ "name": name });
    if let Some(discovery) = discovery {
        body["discoveryConfiguration"] = discovery;
    }
    call(router, "POST", "/registries", Some(body)).await
}

/// Create a registry carrying `discovery` and poll until this service reports it `READY`,
/// answering its id. The wait is on the CONDITION, up to a generous deadline.
async fn ready_registry(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    discovery: Option<Value>,
) -> String {
    let created = create_registry(router, name, discovery).await;
    assert_eq!(
        created.status, 202,
        "case {case:?}: CreateRegistry answers 202 for an admitted configuration, got {} {:?} \
         with {:?}",
        created.status, created.code, created.body
    );
    let registry_id = id_of(created.str_field("registryArn")).to_string();
    let started = Instant::now();
    loop {
        let got = read_registry(router, &registry_id).await;
        if got.str_field("status") == "READY" {
            return registry_id;
        }
        assert!(
            started.elapsed() < READY_DEADLINE,
            "case {case:?}: a created registry becomes READY, last answer {} {:?} with {:?}",
            got.status,
            got.code,
            got.body
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Read the registry `registry_id` names.
async fn read_registry(router: &MultiServiceRouter, registry_id: &str) -> Reply {
    call(
        router,
        "GET",
        &format!("/registries/{}", encode_label(registry_id)),
        None,
    )
    .await
}

/// How many registries this account holds.
async fn held_registries(router: &MultiServiceRouter) -> usize {
    let listed = call(router, "POST", "/registries-list", Some(json!({}))).await;
    assert_eq!(
        listed.status, 200,
        "ListRegistries answers 200, got {} {:?} with {:?}",
        listed.status, listed.code, listed.body
    );
    listed.body["registries"]
        .as_array()
        .map(Vec::len)
        .unwrap_or(0)
}

/// One clause a refusal states: the member path the value sat at, and the requirement that
/// value had to satisfy.
type Clause = (String, String);

/// One row of the tables below: what the row is called, the configuration a request carries,
/// and the clauses the refusal states for it.
type RefusedRow = (&'static str, Value, Vec<Clause>);

/// The rows every refusal test below shares: a configuration a request carries, and the clauses
/// the refusal states for it, with `at` the path prefix of the operation the row is driven
/// through. Each row names which member carries the value and what about it breaks the
/// requirement the model declares there.
fn refused_rows(at: &str) -> Vec<RefusedRow> {
    let claim_value = format!("{at}.customClaims.1.member.authorizingClaimMatchValue.claimMatchValue");
    let single = format!("{claim_value}.matchValueString");
    let list = format!("{claim_value}.matchValueStringList");
    let endpoint =
        format!("{at}.privateEndpoint.selfManagedLatticeResource.resourceConfigurationIdentifier");
    let overridden = format!(
        "{at}.privateEndpointOverrides.1.member.privateEndpoint.selfManagedLatticeResource.\
         resourceConfigurationIdentifier"
    );
    vec![
        (
            "the empty match value, which is under the declared minimum and outside the class",
            claim_matching(json!({ "matchValueString": "" })),
            vec![
                (
                    single.clone(),
                    pattern_requirement(QUOTED_MATCH_VALUE_PATTERN),
                ),
                (single.clone(), min_length_requirement(1)),
            ],
        ),
        (
            "a match value holding characters outside the declared class",
            claim_matching(json!({ "matchValueString": "has spaces & punctuation" })),
            vec![(
                single.clone(),
                pattern_requirement(QUOTED_MATCH_VALUE_PATTERN),
            )],
        ),
        (
            "a match value one character past the declared ceiling",
            claim_matching(json!({ "matchValueString": "a".repeat(256) })),
            vec![(single, max_length_requirement(255))],
        ),
        (
            "the empty list of match values, under the list's declared minimum",
            claim_matching(json!({ "matchValueStringList": [] })),
            vec![(list.clone(), min_length_requirement(1))],
        ),
        (
            "a list whose second element is outside the element shape's class",
            claim_matching(json!({ "matchValueStringList": ["finance/eu", "has spaces"] })),
            vec![(
                format!("{list}.2.member"),
                pattern_requirement(QUOTED_MATCH_VALUE_PATTERN),
            )],
        ),
        (
            "an endpoint identifier that is neither a resource configuration id nor an ARN",
            self_managed_endpoint("not-an-rcfg"),
            vec![
                (
                    endpoint.clone(),
                    pattern_requirement(QUOTED_RESOURCE_CONFIGURATION_PATTERN),
                ),
                (endpoint.clone(), min_length_requirement(20)),
            ],
        ),
        (
            "an endpoint identifier holding a character outside the id's class",
            self_managed_endpoint("rcfg-0A1B2C3D4E5F60718"),
            vec![(
                endpoint,
                pattern_requirement(QUOTED_RESOURCE_CONFIGURATION_PATTERN),
            )],
        ),
        (
            "an override's endpoint identifier, outside the same expression",
            overridden_endpoint("arn:aws:vpc-lattice:us-west-2:012345678901:resourceconfiguration/rcfg-nope"),
            vec![(
                overridden,
                pattern_requirement(QUOTED_RESOURCE_CONFIGURATION_PATTERN),
            )],
        ),
    ]
}

/// Assert `reply` is the constraint refusal `clauses` describes, and that it echoes nothing of
/// the value the request carried.
fn assert_refused(case: &str, reply: &Reply, clauses: &[Clause]) {
    assert_eq!(
        (reply.status, reply.code.as_str(), reply.str_field("message")),
        (400, "ValidationException", refusal(clauses).as_str()),
        "case {case:?}: expected the modelled constraint refusal, got {} {:?} with {:?}",
        reply.status,
        reply.code,
        reply.body
    );
    assert!(
        !reply.str_field("message").contains("Value '"),
        "case {case:?}: a clause of this service states no value, got {:?}",
        reply.body
    );
}

#[tokio::test]
async fn a_create_carrying_a_value_outside_a_union_members_constraint_is_refused() {
    for (case, discovery, clauses) in refused_rows(UNDER_CREATE) {
        let router = router();
        let refused = create_registry(&router, "jwt-registry", Some(discovery)).await;
        assert_refused(case, &refused, &clauses);
        // The refusal is about the REQUEST, so it is answered before any state is written: the
        // account holds no registry at all afterwards.
        assert_eq!(
            held_registries(&router).await,
            0,
            "case {case:?}: a refused create leaves the account holding no registry"
        );
    }
}

#[tokio::test]
async fn an_update_carrying_a_value_outside_a_union_members_constraint_is_refused() {
    let router = router();
    // The registry the update is applied to carries a configuration the model admits, so each
    // row's refusal is about the value the PATCH names and nothing else.
    let admitted = claim_matching(json!({ "matchValueStringList": ["dept", "finance/eu"] }));
    let registry_id = ready_registry(&router, "update", "jwt-registry", Some(admitted.clone())).await;

    for (case, discovery, clauses) in refused_rows(UNDER_UPDATE) {
        let patched = call(
            &router,
            "PATCH",
            &format!("/registries/{}", encode_label(&registry_id)),
            // `UpdatedAuthorizerConfiguration` is a patch wrapper: the value it would set sits
            // at `optionalValue` (`smithy_query(query="shape",
            // shape="UpdatedAuthorizerConfiguration")`).
            Some(json!({
                "discoveryConfiguration": {
                    "authorizerConfiguration": {
                        "optionalValue": discovery["authorizerConfiguration"].clone()
                    }
                }
            })),
        )
        .await;
        assert_refused(case, &patched, &clauses);
        // Nothing of the registry changed: a refused patch leaves the configuration in force.
        let got = read_registry(&router, &registry_id).await;
        assert_eq!(
            (got.status, &got.body["discoveryConfiguration"]),
            (200, &admitted),
            "case {case:?}: a refused update leaves the configuration in force, got {} with {:?}",
            got.status,
            got.body
        );
    }
}

#[tokio::test]
async fn a_record_whose_provenance_carries_such_a_value_is_refused_before_any_state_is_read() {
    let router = router();
    // The same constrained members are reachable through a provenance entry's source details,
    // which carry the authorizer configuration of the resource the record was detected from.
    let under = "provenance.1.member.sourceDetails.agentcoreRuntime.authorizerConfiguration.\
                 customJWTAuthorizer";
    for (case, discovery, clauses) in refused_rows(under) {
        let refused = call(
            &router,
            "POST",
            // The registry names nothing this engine holds: a value outside a declared
            // constraint is refused before any state is read, so the answer is this refusal and
            // not a 404 about the registry.
            &format!("/registries/{}/records", encode_label(UNHELD_REGISTRY_ID)),
            Some(json!({
                "name": "payments-mcp",
                "recordType": "MCP",
                "descriptors": {
                    "mcpServer": {
                        "data": r#"{"name":"com.example/checkout","description":"Checkout tools","version":"1.4.2"}"#,
                        "dataSchemaVersion": "2025-06-18"
                    }
                },
                // Enum values and the source id's ARN form are the model's own
                // (`smithy_query(query="shape", shape="Provenance")`).
                "provenance": [{
                    "relation": "DETECTED_FROM",
                    "sourceId": "arn:aws:bedrock-agentcore:us-west-2:012345678901:runtime/r-1",
                    "sourceType": "AWS::BedrockAgentCore::Runtime",
                    "sourceDetails": {
                        "agentcoreRuntime": {
                            "authorizerConfiguration": discovery["authorizerConfiguration"].clone()
                        }
                    }
                }]
            })),
        )
        .await;
        assert_refused(case, &refused, &clauses);
    }
}

#[tokio::test]
async fn a_configuration_the_model_admits_is_stored_and_reported_back() {
    // The rows differ along which constrained member the configuration sets and what it holds:
    // a single match value drawn from the declared class, a list of them, a resource
    // configuration named by its bare id, and one named by its ARN.
    let rows: Vec<(&str, Value)> = vec![
        (
            "a single match value",
            claim_matching(json!({ "matchValueString": "engineering_dept-7" })),
        ),
        (
            "a list of match values",
            claim_matching(json!({ "matchValueStringList": ["dept", "finance/eu"] })),
        ),
        (
            "an endpoint named by a resource configuration id",
            self_managed_endpoint(CONFIGURATION_ID),
        ),
        (
            "an endpoint named by a resource configuration ARN",
            self_managed_endpoint(&format!(
                "arn:aws:vpc-lattice:us-west-2:012345678901:resourceconfiguration/{CONFIGURATION_ID}"
            )),
        ),
        (
            "an override's endpoint named by a resource configuration id",
            overridden_endpoint(CONFIGURATION_ID),
        ),
    ];

    for (index, (case, discovery)) in rows.into_iter().enumerate() {
        let router = router();
        let registry_id = ready_registry(
            &router,
            case,
            &format!("jwt-registry-{index}"),
            Some(discovery.clone()),
        )
        .await;
        let got = read_registry(&router, &registry_id).await;
        assert_eq!(
            (got.status, &got.body["discoveryConfiguration"]),
            (200, &discovery),
            "case {case:?}: a read reports the configuration the create stored, got {} {:?} with \
             {:?}",
            got.status,
            got.code,
            got.body
        );
    }
}
