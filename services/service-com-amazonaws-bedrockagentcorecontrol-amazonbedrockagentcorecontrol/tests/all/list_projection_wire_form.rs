// SPDX-License-Identifier: CC0-1.0

//! The wire form of what this service's LIST projections and the reads beside them report,
//! and the guardrail providers a policy engine carries.
//!
//! Four rules are under test, each read off the Smithy model or the documented semantics
//! rather than off any one recorded value:
//!
//! 1. Every read of a policy engine reports its guardrail providers, and that map always
//!    carries the BUILT-IN provider: "The guardrail providers registered on this policy
//!    engine, keyed by provider ID, including the built-in `BedrockGuardrails` provider"
//!    (`smithy_query(query="doc",shape="PolicyEngine",
//!    member="policyInformationProviderConfiguration")`), while a request may register only
//!    third-party providers — "Amazon Bedrock Guardrails (`BedrockGuardrails`) is a built-in
//!    provider on every policy engine. You can't include it in this map"
//!    (`smithy_query(query="doc",shape="CreatePolicyEngineRequest",
//!    member="policyInformationProviderConfiguration")`, and the same sentence on
//!    `UpdatePolicyEngineRequest`). So the built-in entry is on every engine, with the
//!    checks it offers, whatever the request registered, and naming it in a request is
//!    refused.
//! 2. A member whose target carries `@timestampFormat("date-time")` is serialized on
//!    restJson1 as an RFC 3339 / ISO-8601 STRING — never restJson1's default epoch-seconds
//!    number — on a LIST entry exactly as on the read of the same resource, since the form
//!    is the member's and not the operation's.
//! 3. A member targeting a plain `smithy.api#Timestamp` keeps restJson1's default form, an
//!    epoch-seconds NUMBER, and AWS reports at most millisecond precision in it, so a value
//!    carrying more fractional digits than three is a number no client could round-trip.
//! 4. A list entry is the stored resource projected through the ELEMENT SHAPE the model
//!    declares, so it carries every member that shape declares for the resource, each equal
//!    to the member of the same name on the single-resource read, and no member the element
//!    shape does not declare — rules 2 and 3 pin the FORM of a projected member, this one
//!    pins that the projection loses none.
//!
//! The rows differ along what each rule generalises over: the providers an engine was
//! created with and the Region it was created in, the operation and shape a timestamp member
//! is reported on, the optional members a resource carries, and how many resources the
//! listing pages over.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::{Duration, Instant};

use aws_smithy_schema::traits::TimestampFormat;
use aws_smithy_schema::Schema;
use aws_smithy_types::date_time::Format;
use aws_smithy_types::DateTime;
use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol::ops::types::{
    AgentRuntimeEndpoint, CreateGatewayRuleOutput, GatewayRuleDetail, GetGatewayRuleOutput, Policy,
    PolicyEngine, UpdateAgentRuntimeEndpointOutput,
};
use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol::EmulatedService;

/// The Region most rows sign for; one row signs for another to show the built-in provider's
/// endpoint follows the request rather than being a fixed string.
const REGION: &str = "us-east-1";

/// The provider ID of the built-in guardrail provider, and the checks it offers — the names
/// a policy's guardrails condition block writes.
const BUILT_IN_PROVIDER: &str = "BedrockGuardrails";
/// The checks the built-in provider offers, each with one category its result reports.
///
/// Source: `src/state/policy_information_providers.rs`, which lists Amazon Bedrock
/// Guardrails' own content-filter types, prompt-attack categories and
/// sensitive-information entity types. The category named per check is one the issue did
/// not cite, so a catalogue that reports only what the issue quoted would fail this row.
const BUILT_IN_CHECKS: [(&str, &str); 3] = [
    ("BedrockGuardrails::ContentFilter", "MISCONDUCT"),
    ("BedrockGuardrails::PromptAttack", "PROMPT_LEAKAGE"),
    (
        "BedrockGuardrails::SensitiveInformation",
        "US_SOCIAL_SECURITY_NUMBER",
    ),
];

/// The methods a check's result offers: "Methods include `allowed`, which reports whether a
/// profile check allows the content, and the aggregations `maxConfidenceScore`,
/// `minConfidenceScore`, `count`, and `categories`"
/// (`smithy_query(query="doc",shape="PolicyInformationProviderMethod")`).
const BUILT_IN_METHODS: [&str; 5] = [
    "allowed",
    "count",
    "maxConfidenceScore",
    "minConfidenceScore",
    "categories",
];

/// The most fractional digits AWS reports in an epoch-seconds timestamp: millisecond
/// precision.
const MAX_FRACTIONAL_DIGITS: usize = 3;

/// How long a row waits for a transition the clock owes a policy engine. Generous: the
/// CONDITION is polled, never timed, so a loaded host only takes more turns of the loop.
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);
const POLL_INTERVAL: Duration = Duration::from_millis(25);

fn router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::default();
    router.register_service(EmulatedService::new(engine));
    router
}

/// A SigV4 `Authorization` header for this service in `region`: what the router routes on,
/// and what the handlers read the ARN and endpoint Region from.
fn authorization(region: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{region}/bedrock-agentcore/\
         aws4_request, SignedHeaders=host, Signature=abc"
    )
}

async fn send(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    region: &str,
    body: Option<&Value>,
) -> (u16, Value) {
    let payload = body.map_or_else(Bytes::new, |value| {
        Bytes::from(serde_json::to_vec(value).expect("the request body serializes"))
    });
    let mut request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("authorization", authorization(region))
        .header("host", "bedrock-agentcore-control.amazonaws.com");
    if body.is_some() {
        request = request.header("content-type", "application/json");
    }
    let request = request.body(payload).expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// Send one request and require it to have succeeded: a row says nothing about a wire form
/// the service never produced.
async fn ok(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    region: &str,
    body: Option<&Value>,
) -> Value {
    let (status, answer) = send(router, method, uri, region, body).await;
    assert!(
        (200..300).contains(&status),
        "{method} {uri} must succeed for this suite to say anything, got {status} with {answer}"
    );
    answer
}

/// The member at `pointer`, or `Value::Null` when the body carries none.
fn at(body: &Value, pointer: &str) -> Value {
    body.pointer(pointer).cloned().unwrap_or(Value::Null)
}

fn text(body: &Value, pointer: &str) -> String {
    at(body, pointer).as_str().unwrap_or_default().to_string()
}

/// The error code `restJson1` puts in the body's `__type`.
fn error_code(body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .unwrap_or("<no __type>")
        .rsplit('#')
        .next()
        .unwrap_or_default()
        .to_string()
}

/// An API key credential provider ARN inside
/// `PolicyInformationProviderApiKeyCredentialProvider$arn`'s grammar, which a third-party
/// provider is registered with.
///
/// One copy for the whole test binary: `crate::provider_capability_catalog_order` registers
/// third-party providers too, and the two suites must not drift apart over how a provider of
/// this account is credentialled.
pub(crate) fn api_key_credential_provider(region: &str) -> Value {
    json!({"apiKey": {"arn": format!(
        "arn:aws:bedrock-agentcore:{region}:000000000000:token-vault/default/\
         apikeycredentialprovider/guardrails"
    )}})
}

/// A Cedar definition that constrains its resource position, which a policy of this plane
/// has to do.
fn cedar_definition(action: &str) -> Value {
    json!({"cedar": {"statement": format!(
        "permit(principal, action == Action::\"{action}\", resource is AgentCore::Gateway);"
    )}})
}

/// Assert one `DateTimestamp` member's wire form: a JSON STRING that parses as an RFC 3339
/// date-time and renders back to the very same text, naming a real instant.
///
/// Parsed and re-rendered rather than matched against a literal: the instant comes from this
/// process's clock, so what is under test is the JSON type and the lexical form.
fn assert_date_time(case: &str, member: &str, value: &Value) {
    assert!(
        !value.is_number(),
        "case {case:?}: {member} targets DateTimestamp (@timestampFormat date-time), so it \
         must be an RFC 3339 string and never an epoch-seconds number, got {value:?}"
    );
    let rendered = value.as_str().unwrap_or_else(|| {
        panic!("case {case:?}: {member} must be an RFC 3339 date-time string, got {value:?}")
    });
    let parsed = DateTime::from_str(rendered, Format::DateTime).unwrap_or_else(|error| {
        panic!("case {case:?}: {member} must parse as a date-time ({error}), got {rendered:?}")
    });
    let again = parsed
        .fmt(Format::DateTime)
        .unwrap_or_else(|error| panic!("case {case:?}: {member} does not re-render ({error})"));
    assert_eq!(
        again, rendered,
        "case {case:?}: {member} must already be in the canonical date-time form, got \
         {rendered:?} against {again:?}"
    );
    assert!(
        parsed.secs() > 0,
        "case {case:?}: {member} must name a real instant, got {rendered:?}"
    );
}

/// Assert one plain-`Timestamp` member's wire form: an epoch-seconds JSON NUMBER naming a
/// real instant, with at most millisecond precision.
///
/// The fractional digits are counted off the number's own shortest round-tripping rendering,
/// which is what a client reads: a value truncated to whole milliseconds renders with three
/// of them at most, while one carried at the host clock's resolution renders with more.
fn assert_epoch_seconds(case: &str, member: &str, value: &Value) {
    let seconds = value.as_f64().unwrap_or_else(|| {
        panic!(
            "case {case:?}: {member} targets smithy.api#Timestamp with no @timestampFormat, so \
             it is an epoch-seconds number, got {value:?}"
        )
    });
    assert!(
        seconds > 0.0,
        "case {case:?}: {member} must name a real instant, got {seconds}"
    );
    let rendered = value.to_string();
    let digits = rendered
        .split_once('.')
        .map_or(0, |(_, fraction)| fraction.len());
    assert!(
        digits <= MAX_FRACTIONAL_DIGITS,
        "case {case:?}: {member} carries at most millisecond precision, so at most \
         {MAX_FRACTIONAL_DIGITS} fractional digits, got {digits} in {rendered}"
    );
}

/// Assert the provider map `reported` carries the built-in provider with its catalogue, plus
/// an entry for each of `registered`, and nothing else.
///
/// `pub(crate)` because `crate::policy_engine_retirement_reports_its_providers` asserts the
/// same descriptor on the faces of an engine on its way out: one reading of what the built-in
/// provider must report, so the two suites cannot drift over it.
pub(crate) fn assert_built_in_provider(
    case: &str,
    where_: &str,
    reported: &Value,
    registered: &[&str],
) {
    let map = reported.as_object().unwrap_or_else(|| {
        panic!(
            "case {case:?}: {where_} must report policyInformationProviderConfiguration, got \
             {reported}"
        )
    });
    let keys: BTreeSet<String> = map.keys().cloned().collect();
    let mut expected: BTreeSet<String> = registered.iter().map(|id| (*id).to_string()).collect();
    expected.insert(BUILT_IN_PROVIDER.to_string());
    assert_eq!(
        keys, expected,
        "case {case:?}: {where_} reports the built-in provider beside every registered one, \
         got {reported}"
    );

    let built_in = &map[BUILT_IN_PROVIDER];
    assert_eq!(
        at(built_in, "/credentialProvider"),
        json!({"iam": {}}),
        "case {case:?}: {where_} reports the built-in provider's IAM credential type, got \
         {built_in}"
    );
    assert!(
        at(built_in, "/url")
            .as_str()
            .is_some_and(|url| url.starts_with("https://")),
        "case {case:?}: {where_} reports the endpoint the engine calls the provider at, got \
         {built_in}"
    );
    assert!(
        at(built_in, "/settings/windowSize").is_number(),
        "case {case:?}: {where_} reports the provider's windowSize setting, got {built_in}"
    );

    let capabilities = at(built_in, "/providerCapabilities");
    for (check, category) in BUILT_IN_CHECKS {
        let capability = at(&capabilities, &format!("/{check}"));
        assert!(
            !capability.is_null(),
            "case {case:?}: {where_} reports the check {check} the provider offers, got \
             {capabilities}"
        );
        assert!(
            at(&capability, "/argumentTypes")
                .as_array()
                .is_some_and(|types| !types.is_empty()),
            "case {case:?}: {where_} reports what {check} takes, got {capability}"
        );
        // The result is a record of the categories the check assessed, each carrying the
        // provider's confidence in it, which is what the aggregations below read.
        assert_eq!(
            at(&capability, "/outputType/paramType"),
            json!("record"),
            "case {case:?}: {where_} reports the type {check} returns, got {capability}"
        );
        assert_eq!(
            at(
                &capability,
                &format!("/outputType/fields/{category}/fields/confidenceScore/paramType")
            ),
            json!("decimal"),
            "case {case:?}: {where_} reports {check}'s {category} category with the \
             provider's confidence in it, got {capability}"
        );
        for method in BUILT_IN_METHODS {
            assert!(
                !at(&capability, &format!("/availableMethods/{method}/outputType/paramType"))
                    .is_null(),
                "case {case:?}: {where_} reports the method {method} callable on {check}'s \
                 result, got {capability}"
            );
        }
    }
}

/// Look again until `condition` holds or a generous deadline passes, panicking with `case`
/// and whatever the last look saw.
///
/// What is waited for is a CONDITION the clock makes true — the transition a create owes —
/// never an elapsed time, so nothing here sleeps for a span and then asserts.
async fn poll_until<F, Fut>(case: &str, waiting_for: &str, mut look: F)
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = (bool, String)>,
{
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let (held, seen) = look().await;
        if held {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: timed out waiting for {waiting_for}; last saw {seen}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// One row: the providers a policy engine is created with, and the Region it is created in.
struct EngineRow {
    case: &'static str,
    region: &'static str,
    /// The provider IDs the create registers, each with its own documented default URL.
    registered: &'static [&'static str],
}

/// RULE 1: every read of a policy engine — the create, the read, and the entry a listing
/// carries — reports the built-in guardrail provider with its capability catalogue, beside
/// whatever third-party providers the request registered.
#[tokio::test]
async fn every_read_of_a_policy_engine_reports_the_built_in_guardrail_provider() {
    let rows = [
        EngineRow {
            case: "an engine created with no provider map at all",
            region: REGION,
            registered: &[],
        },
        EngineRow {
            case: "an engine created with one third-party provider",
            region: REGION,
            registered: &["CheckPoint"],
        },
        EngineRow {
            case: "an engine created with two third-party providers",
            region: REGION,
            registered: &["CheckPoint", "Zscaler"],
        },
        EngineRow {
            case: "an engine created in another Region",
            region: "eu-west-1",
            registered: &["PromptSecurity"],
        },
    ];

    // One router, so the listing below pages over a page holding EVERY engine these rows
    // created: the member is owed on every element, not just on a single-entry page.
    let router = router();
    let mut created_ids: Vec<(&str, &'static [&'static str], String, String)> = Vec::new();

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let mut body = json!({"name": format!("WireEngine{index}")});
        if !row.registered.is_empty() {
            let credential_provider = api_key_credential_provider(row.region);
            let providers: serde_json::Map<String, Value> = row
                .registered
                .iter()
                .map(|provider| {
                    (
                        (*provider).to_string(),
                        json!({"credentialProvider": credential_provider}),
                    )
                })
                .collect();
            body["policyInformationProviderConfiguration"] = Value::Object(providers);
        }

        let created = ok(&router, "POST", "/policy-engines", row.region, Some(&body)).await;
        assert_built_in_provider(
            case,
            "CreatePolicyEngine",
            &at(&created, "/policyInformationProviderConfiguration"),
            row.registered,
        );
        let engine_id = text(&created, "/policyEngineId");
        assert!(
            !engine_id.is_empty(),
            "case {case:?}: the create reports the minted policyEngineId, got {created}"
        );

        let read = ok(
            &router,
            "GET",
            &format!("/policy-engines/{engine_id}"),
            row.region,
            None,
        )
        .await;
        assert_built_in_provider(
            case,
            "GetPolicyEngine",
            &at(&read, "/policyInformationProviderConfiguration"),
            row.registered,
        );
        // The endpoint the engine calls the built-in provider at follows the Region the
        // engine was created in, so it is not one fixed string for every account.
        let url = text(&read, "/policyInformationProviderConfiguration/BedrockGuardrails/url");
        assert!(
            url.contains(row.region),
            "case {case:?}: the built-in provider's endpoint is the one of this engine's \
             Region, got {url:?}"
        );
        created_ids.push((case, row.registered, engine_id, url));
    }

    // Every element of a page holding more than one engine carries the member.
    let listed = ok(&router, "GET", "/policy-engines?maxResults=100", REGION, None).await;
    let entries = at(&listed, "/policyEngines");
    let entries = entries
        .as_array()
        .expect("ListPolicyEngines reports an array of engines");
    assert_eq!(
        entries.len(),
        created_ids.len(),
        "the page holds every engine the rows created, got {listed}"
    );
    for (case, registered, engine_id, url) in &created_ids {
        let entry = entries
            .iter()
            .find(|entry| text(entry, "/policyEngineId") == *engine_id)
            .unwrap_or_else(|| panic!("case {case:?}: the page carries the engine, got {listed}"));
        assert_built_in_provider(
            case,
            "ListPolicyEngines entry",
            &at(entry, "/policyInformationProviderConfiguration"),
            registered,
        );
        assert_eq!(
            text(entry, "/policyInformationProviderConfiguration/BedrockGuardrails/url"),
            *url,
            "case {case:?}: the entry reports the provider the read reports, got {entry}"
        );
    }
}

/// RULE 1, the other half: the built-in provider is not a provider a request registers, so
/// naming it in a create's or an update's provider map is the modelled `ValidationException`.
#[tokio::test]
async fn the_built_in_guardrail_provider_cannot_be_named_in_a_request() {
    let router = router();
    let credential_provider = api_key_credential_provider(REGION);

    let (status, refused) = send(
        &router,
        "POST",
        "/policy-engines",
        REGION,
        Some(&json!({
            "name": "BuiltInEngine",
            "policyInformationProviderConfiguration": {
                BUILT_IN_PROVIDER: {"credentialProvider": credential_provider.clone()}
            },
        })),
    )
    .await;
    assert_eq!(
        (status, error_code(&refused).as_str()),
        (400, "ValidationException"),
        "case \"a create naming the built-in provider\": expected the modelled refusal, got \
         {status} ({refused})"
    );

    let created = ok(
        &router,
        "POST",
        "/policy-engines",
        REGION,
        Some(&json!({"name": "UpdatedBuiltInEngine"})),
    )
    .await;
    let engine_id = text(&created, "/policyEngineId");

    // An update is only accepted once the engine's own create has settled, so the ACTIVE
    // the clock owes it is waited for rather than slept through.
    poll_until(
        "an update naming the built-in provider",
        "the engine to report ACTIVE",
        || async {
            let read = ok(
                &router,
                "GET",
                &format!("/policy-engines/{engine_id}"),
                REGION,
                None,
            )
            .await;
            let status = text(&read, "/status");
            (status == "ACTIVE", format!("status {status:?}"))
        },
    )
    .await;

    for (case, entry) in [
        (
            "an update registering the built-in provider",
            json!({"providerConfiguration": {"credentialProvider": credential_provider.clone()}}),
        ),
        ("an update removing the built-in provider", json!({})),
    ] {
        let (status, refused) = send(
            &router,
            "PATCH",
            &format!("/policy-engines/{engine_id}"),
            REGION,
            Some(&json!({
                "policyInformationProviderConfiguration": {BUILT_IN_PROVIDER: entry}
            })),
        )
        .await;
        assert_eq!(
            (status, error_code(&refused).as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected the modelled refusal, got {status} ({refused})"
        );
    }
}

/// RULE 2: every `DateTimestamp` member of the policy plane is an RFC 3339 string on the
/// wire, on a list ENTRY exactly as on the read of the same resource.
#[tokio::test]
async fn every_date_time_member_of_a_list_entry_is_an_rfc3339_string() {
    let router = router();
    let created_engine = ok(
        &router,
        "POST",
        "/policy-engines",
        REGION,
        Some(&json!({"name": "TimestampEngine"})),
    )
    .await;
    let engine_id = text(&created_engine, "/policyEngineId");
    let read_engine = ok(
        &router,
        "GET",
        &format!("/policy-engines/{engine_id}"),
        REGION,
        None,
    )
    .await;
    let listed_engines = ok(&router, "GET", "/policy-engines", REGION, None).await;

    // Two policies, so the listing's rows are entries of a page and not of a single-element
    // one, and the two definition kinds the union carries are both rendered.
    let created_policy = ok(
        &router,
        "POST",
        &format!("/policy-engines/{engine_id}/policies"),
        REGION,
        Some(&json!({
            "name": "TimestampPolicy",
            "definition": cedar_definition("invokeTool"),
        })),
    )
    .await;
    let policy_id = text(&created_policy, "/policyId");
    ok(
        &router,
        "POST",
        &format!("/policy-engines/{engine_id}/policies"),
        REGION,
        Some(&json!({
            "name": "SecondTimestampPolicy",
            "definition": {"policy": {"statement":
                "forbid(principal, action, resource) when { tool == \"search\" };"}},
        })),
    )
    .await;
    let read_policy = ok(
        &router,
        "GET",
        &format!("/policy-engines/{engine_id}/policies/{policy_id}"),
        REGION,
        None,
    )
    .await;
    let listed_policies = ok(
        &router,
        "GET",
        &format!("/policy-engines/{engine_id}/policies"),
        REGION,
        None,
    )
    .await;
    let listed_count = at(&listed_policies, "/policies")
        .as_array()
        .map_or(0, Vec::len);
    assert_eq!(
        listed_count, 2,
        "the listing reports both policies the rows created, got {listed_policies}"
    );

    // (case, body, member pointer) — one row per `DateTimestamp` member these operations
    // report, on the envelope of a create, of a read, and on each element of a listing.
    let rows: Vec<(&str, &Value, &str)> = vec![
        ("CreatePolicyEngine", &created_engine, "/createdAt"),
        ("CreatePolicyEngine", &created_engine, "/updatedAt"),
        ("GetPolicyEngine", &read_engine, "/createdAt"),
        ("GetPolicyEngine", &read_engine, "/updatedAt"),
        (
            "ListPolicyEngines/PolicyEngine",
            &listed_engines,
            "/policyEngines/0/createdAt",
        ),
        (
            "ListPolicyEngines/PolicyEngine",
            &listed_engines,
            "/policyEngines/0/updatedAt",
        ),
        ("CreatePolicy", &created_policy, "/createdAt"),
        ("CreatePolicy", &created_policy, "/updatedAt"),
        ("GetPolicy", &read_policy, "/createdAt"),
        ("GetPolicy", &read_policy, "/updatedAt"),
        ("ListPolicies/Policy", &listed_policies, "/policies/0/createdAt"),
        ("ListPolicies/Policy", &listed_policies, "/policies/0/updatedAt"),
        ("ListPolicies/Policy", &listed_policies, "/policies/1/createdAt"),
        ("ListPolicies/Policy", &listed_policies, "/policies/1/updatedAt"),
    ];
    for (case, body, pointer) in rows {
        let value = at(body, pointer);
        assert!(
            !value.is_null(),
            "case {case:?}: {pointer} is @required, so the answer must carry it, got {body}"
        );
        assert_date_time(case, pointer, &value);
    }

    // A listing entry reports the very instant the read of the same resource reports, in the
    // same rendering: the form belongs to the member, not to the operation.
    for (case, entry, read, member) in [
        (
            "the engine's entry beside its read",
            at(&listed_engines, "/policyEngines/0"),
            read_engine.clone(),
            "createdAt",
        ),
        (
            "the engine's entry beside its read",
            at(&listed_engines, "/policyEngines/0"),
            read_engine.clone(),
            "updatedAt",
        ),
    ] {
        assert_eq!(
            at(&entry, &format!("/{member}")),
            at(&read, &format!("/{member}")),
            "case {case:?}: the entry's {member} is the read's, got {entry} beside {read}"
        );
    }
    let listed_policy = at(&listed_policies, "/policies")
        .as_array()
        .and_then(|entries| {
            entries
                .iter()
                .find(|entry| text(entry, "/policyId") == policy_id)
                .cloned()
        })
        .unwrap_or(Value::Null);
    for member in ["createdAt", "updatedAt"] {
        assert_eq!(
            at(&listed_policy, &format!("/{member}")),
            at(&read_policy, &format!("/{member}")),
            "case \"the policy's entry beside its read\": the entry's {member} is the read's, \
             got {listed_policy} beside {read_policy}"
        );
    }
}

/// RULE 3: a member targeting a plain `Timestamp` is an epoch-seconds number with at most
/// millisecond precision, on a list entry exactly as on the read of the same resource.
///
/// The rows differ along how many resources the account holds (so the listing reports one
/// entry and then several) and along the operation the member is reported on.
#[tokio::test]
async fn an_epoch_seconds_timestamp_carries_at_most_millisecond_precision() {
    let router = router();

    for (case, count) in [("one memory", 1usize), ("three memories", 3usize)] {
        let mut created = Vec::new();
        for index in 0..count {
            let answer = ok(
                &router,
                "POST",
                "/memories/create",
                REGION,
                Some(&json!({
                    "name": format!("WireMemory{count}_{index}"),
                    "eventExpiryDuration": 30,
                })),
            )
            .await;
            for member in ["createdAt", "updatedAt"] {
                assert_epoch_seconds(
                    case,
                    &format!("CreateMemory/memory/{member}"),
                    &at(&answer, &format!("/memory/{member}")),
                );
            }
            created.push(text(&answer, "/memory/id"));
        }

        let listed = ok(
            &router,
            "POST",
            "/memories/",
            REGION,
            Some(&json!({"maxResults": 100})),
        )
        .await;
        let entries = at(&listed, "/memories");
        let entries = entries
            .as_array()
            .expect("ListMemories reports an array of summaries");
        for memory_id in &created {
            let entry = entries
                .iter()
                .find(|entry| text(entry, "/id") == *memory_id)
                .unwrap_or_else(|| panic!("case {case:?}: the page carries {memory_id}"));
            for member in ["createdAt", "updatedAt"] {
                assert_epoch_seconds(
                    case,
                    &format!("ListMemories/MemorySummary/{member}"),
                    &at(entry, &format!("/{member}")),
                );
            }

            let read = ok(
                &router,
                "GET",
                &format!("/memories/{memory_id}/details"),
                REGION,
                None,
            )
            .await;
            for member in ["createdAt", "updatedAt"] {
                assert_epoch_seconds(
                    case,
                    &format!("GetMemory/memory/{member}"),
                    &at(&read, &format!("/memory/{member}")),
                );
                assert_eq!(
                    at(entry, &format!("/{member}")),
                    at(&read, &format!("/memory/{member}")),
                    "case {case:?}: the summary's {member} is the read's, got {entry} beside \
                     {read}"
                );
            }
        }
    }
}

/// Every member `PolicyEngine` declares, in the model's order.
///
/// Source: `smithy_query(query="shape",shape="PolicyEngine")`. `encryptionKeyArn` and
/// `description` are the only optional ones; the rest are `@required` apart from the provider
/// map, which the engine always carries because the built-in provider is always registered.
const POLICY_ENGINE_MEMBERS: &[&str] = &[
    "policyEngineId",
    "name",
    "createdAt",
    "updatedAt",
    "policyEngineArn",
    "status",
    "encryptionKeyArn",
    "description",
    "statusReasons",
    "policyInformationProviderConfiguration",
];

/// Every member `Policy` declares, in the model's order.
///
/// Source: `smithy_query(query="shape",shape="Policy")`. `description` is the only optional
/// one; `enforcementMode` carries the model's own `ACTIVE` default.
const POLICY_MEMBERS: &[&str] = &[
    "policyId",
    "name",
    "policyEngineId",
    "createdAt",
    "updatedAt",
    "policyArn",
    "status",
    "enforcementMode",
    "definition",
    "description",
    "statusReasons",
];

/// One row: a list entry beside the single-resource read of the very same resource.
struct MirrorRow {
    case: &'static str,
    /// Every member the ELEMENT shape declares. An entry carries no member outside this set.
    declared: &'static [&'static str],
    /// The members this row's resource holds: the entry must carry each one, and the read of
    /// the same resource must report the very same value.
    reported: &'static [&'static str],
    entry: Value,
    read: Value,
}

/// The entry of `collection` whose `key` member is `id`.
fn entry_of(listed: &Value, collection: &str, key: &str, id: &str) -> Value {
    at(listed, &format!("/{collection}"))
        .as_array()
        .and_then(|entries| {
            entries
                .iter()
                .find(|entry| text(entry, &format!("/{key}")) == id)
                .cloned()
        })
        .unwrap_or_else(|| panic!("the page must carry {id:?}, got {listed}"))
}

/// Wait until the resource at `uri` reports `ACTIVE`, the transition its create owes.
async fn await_active(router: &MultiServiceRouter, case: &str, uri: &str) {
    poll_until(case, "the resource to leave its transient status", || async {
        let read = ok(router, "GET", uri, REGION, None).await;
        (text(&read, "/status") == "ACTIVE", read.to_string())
    })
    .await;
}

/// RULE 4, the COMPLETENESS half of rules 2 and 3: a list entry is the stored resource
/// projected through the element shape the model declares, so it carries every member that
/// shape declares for the resource — the guardrail-provider map and both instants included —
/// each equal to the member of the same name on the single-resource read, and no member the
/// element shape does not declare. A listing is never a reduced projection of its own
/// invention.
///
/// Rules 2 and 3 pin the FORM a projected member takes; this one pins that the projection
/// loses none of them. The memory plane's own summary — a metadata subset the model declares
/// as such — is pinned the same way in `tests/all/memory_listing.rs`.
///
/// The rows differ along what the rule generalises over: the element shape, whether the
/// resource carries the optional members a create can set, whether a third-party guardrail
/// provider is registered beside the built-in one, and which member of the `definition` union
/// a policy carries. Both pages hold more than one element, so nothing here is a projection of
/// a single-element page.
#[tokio::test]
async fn every_member_a_list_element_shape_declares_is_the_single_reads() {
    let router = router();

    // One engine carrying every optional member a create can set beside a registered
    // third-party provider, and one carrying none of them.
    let described_id = text(
        &ok(
            &router,
            "POST",
            "/policy-engines",
            REGION,
            Some(&json!({
                "name": "MirroredEngine",
                "description": "the engine this row reads back",
                "policyInformationProviderConfiguration": {
                    "CheckPoint": {"credentialProvider": api_key_credential_provider(REGION)},
                },
            })),
        )
        .await,
        "/policyEngineId",
    );
    let bare_id = text(
        &ok(
            &router,
            "POST",
            "/policy-engines",
            REGION,
            Some(&json!({"name": "BareMirroredEngine"})),
        )
        .await,
        "/policyEngineId",
    );

    // Two policies under the first engine, differing in the member of the `definition` union
    // they carry and in whether they carry a description.
    let described_policy = text(
        &ok(
            &router,
            "POST",
            &format!("/policy-engines/{described_id}/policies"),
            REGION,
            Some(&json!({
                "name": "MirroredCedarPolicy",
                "description": "the policy this row reads back",
                "definition": cedar_definition("invokeTool"),
            })),
        )
        .await,
        "/policyId",
    );
    let bare_policy = text(
        &ok(
            &router,
            "POST",
            &format!("/policy-engines/{described_id}/policies"),
            REGION,
            Some(&json!({
                "name": "BareMirroredPolicy",
                "definition": {"policy": {"statement":
                    "forbid(principal, action, resource) when { tool == \"search\" };"}},
            })),
        )
        .await,
        "/policyId",
    );

    // Both planes settle before anything is compared, so the status and the status reasons a
    // listing reports and the ones the read reports cannot straddle the transition the create
    // owes: what is under test is the projection, not the clock.
    for engine_id in [&described_id, &bare_id] {
        await_active(
            &router,
            "a settled policy engine",
            &format!("/policy-engines/{engine_id}"),
        )
        .await;
    }
    for policy_id in [&described_policy, &bare_policy] {
        await_active(
            &router,
            "a settled policy",
            &format!("/policy-engines/{described_id}/policies/{policy_id}"),
        )
        .await;
    }

    let listed_engines = ok(&router, "GET", "/policy-engines?maxResults=100", REGION, None).await;
    let listed_policies = ok(
        &router,
        "GET",
        &format!("/policy-engines/{described_id}/policies?maxResults=100"),
        REGION,
        None,
    )
    .await;

    let rows = vec![
        MirrorRow {
            case: "a policy engine carrying a description and a registered provider",
            declared: POLICY_ENGINE_MEMBERS,
            reported: &[
                "policyEngineId",
                "name",
                "createdAt",
                "updatedAt",
                "policyEngineArn",
                "status",
                "description",
                "statusReasons",
                "policyInformationProviderConfiguration",
            ],
            entry: entry_of(
                &listed_engines,
                "policyEngines",
                "policyEngineId",
                &described_id,
            ),
            read: ok(
                &router,
                "GET",
                &format!("/policy-engines/{described_id}"),
                REGION,
                None,
            )
            .await,
        },
        MirrorRow {
            case: "a policy engine carrying neither a description nor a registered provider",
            declared: POLICY_ENGINE_MEMBERS,
            reported: &[
                "policyEngineId",
                "name",
                "createdAt",
                "updatedAt",
                "policyEngineArn",
                "status",
                "statusReasons",
                "policyInformationProviderConfiguration",
            ],
            entry: entry_of(&listed_engines, "policyEngines", "policyEngineId", &bare_id),
            read: ok(
                &router,
                "GET",
                &format!("/policy-engines/{bare_id}"),
                REGION,
                None,
            )
            .await,
        },
        MirrorRow {
            case: "a policy carrying a description and a Cedar definition",
            declared: POLICY_MEMBERS,
            reported: &[
                "policyId",
                "name",
                "policyEngineId",
                "createdAt",
                "updatedAt",
                "policyArn",
                "status",
                "enforcementMode",
                "definition",
                "description",
                "statusReasons",
            ],
            entry: entry_of(&listed_policies, "policies", "policyId", &described_policy),
            read: ok(
                &router,
                "GET",
                &format!("/policy-engines/{described_id}/policies/{described_policy}"),
                REGION,
                None,
            )
            .await,
        },
        MirrorRow {
            case: "a policy carrying no description and the other definition member",
            declared: POLICY_MEMBERS,
            reported: &[
                "policyId",
                "name",
                "policyEngineId",
                "createdAt",
                "updatedAt",
                "policyArn",
                "status",
                "enforcementMode",
                "definition",
                "statusReasons",
            ],
            entry: entry_of(&listed_policies, "policies", "policyId", &bare_policy),
            read: ok(
                &router,
                "GET",
                &format!("/policy-engines/{described_id}/policies/{bare_policy}"),
                REGION,
                None,
            )
            .await,
        },
    ];

    for row in rows {
        let MirrorRow {
            case,
            declared,
            reported,
            entry,
            read,
        } = row;
        let keys: BTreeSet<String> = entry
            .as_object()
            .unwrap_or_else(|| {
                panic!("case {case:?}: a listing reports one object per element, got {entry}")
            })
            .keys()
            .cloned()
            .collect();
        let declared: BTreeSet<String> = declared.iter().map(|m| (*m).to_string()).collect();
        let undeclared: Vec<&String> = keys.difference(&declared).collect();
        assert!(
            undeclared.is_empty(),
            "case {case:?}: the entry carries only members the element shape declares, got \
             {undeclared:?} beyond them in {entry}"
        );

        for member in reported {
            let listed = at(&entry, &format!("/{member}"));
            assert!(
                !listed.is_null(),
                "case {case:?}: the element shape declares {member} and the resource holds it, \
                 so the entry must carry it, got {entry}"
            );
            assert_eq!(
                listed,
                at(&read, &format!("/{member}")),
                "case {case:?}: expected the entry's {member} to be the read's, got {entry} \
                 beside {read}"
            );
        }

        // An optional member the resource does not hold is reported by neither, so the two
        // agree about its absence as well.
        for member in declared.difference(&reported.iter().map(|m| (*m).to_string()).collect()) {
            assert!(
                at(&entry, &format!("/{member}")).is_null()
                    && at(&read, &format!("/{member}")).is_null(),
                "case {case:?}: neither the entry nor the read reports {member} for this \
                 resource, got {entry} beside {read}"
            );
        }
    }
}

/// The member schemas the codec reads the wire form off: a member whose target carries
/// `@timestampFormat("date-time")` carries the format, and a member targeting a plain
/// `Timestamp` carries none, so it keeps the protocol's epoch-seconds default.
///
/// This is what fails if any of these schemas goes back to the vendored codegen's output,
/// which drops the trait (see `src/ops/types/date_time_wire.rs`).
#[test]
fn every_reported_timestamp_member_schema_carries_the_format_the_model_names() {
    // Source: `smithy_query(query="shape",shape="Policy,PolicyEngine,AgentRuntimeEndpoint,
    // GatewayRuleDetail")` and `smithy_query(query="operation",operation="GetGatewayRule,
    // CreateGatewayRule,UpdateAgentRuntimeEndpoint")` — every member of these shapes
    // targeting `DateTimestamp`.
    let date_time_members: Vec<(&str, &Schema)> = vec![
        ("Policy$createdAt", &Policy::M_CREATED_AT),
        ("Policy$updatedAt", &Policy::M_UPDATED_AT),
        ("PolicyEngine$createdAt", &PolicyEngine::M_CREATED_AT),
        ("PolicyEngine$updatedAt", &PolicyEngine::M_UPDATED_AT),
        (
            "AgentRuntimeEndpoint$createdAt",
            &AgentRuntimeEndpoint::M_CREATED_AT,
        ),
        (
            "AgentRuntimeEndpoint$lastUpdatedAt",
            &AgentRuntimeEndpoint::M_LAST_UPDATED_AT,
        ),
        (
            "UpdateAgentRuntimeEndpointResponse$createdAt",
            &UpdateAgentRuntimeEndpointOutput::M_CREATED_AT,
        ),
        (
            "UpdateAgentRuntimeEndpointResponse$lastUpdatedAt",
            &UpdateAgentRuntimeEndpointOutput::M_LAST_UPDATED_AT,
        ),
        ("GatewayRuleDetail$createdAt", &GatewayRuleDetail::M_CREATED_AT),
        ("GatewayRuleDetail$updatedAt", &GatewayRuleDetail::M_UPDATED_AT),
        ("GetGatewayRuleResponse$createdAt", &GetGatewayRuleOutput::M_CREATED_AT),
        ("GetGatewayRuleResponse$updatedAt", &GetGatewayRuleOutput::M_UPDATED_AT),
        (
            "CreateGatewayRuleResponse$createdAt",
            &CreateGatewayRuleOutput::M_CREATED_AT,
        ),
    ];
    for (case, schema) in date_time_members {
        let format = schema.timestamp_format().map(|trait_| trait_.format());
        assert!(
            matches!(format, Some(TimestampFormat::DateTime)),
            "case {case:?}: the member schema must carry @timestampFormat(date-time), got \
             {format:?}"
        );
    }

    // A member the model annotates no format for keeps the protocol's default form, so
    // nothing above put a format where the model names none. `MemorySummary`'s own
    // timestamps target `smithy.api#Timestamp` with no `@timestampFormat`
    // (`smithy_query(query="shape",shape="MemorySummary")`), which the epoch-seconds rows
    // above check end to end on the wire.
    for (case, schema) in [
        ("Policy$policyArn", &Policy::M_POLICY_ARN),
        ("Policy$status", &Policy::M_STATUS),
        ("GatewayRuleDetail$ruleId", &GatewayRuleDetail::M_RULE_ID),
        (
            "AgentRuntimeEndpoint$agentRuntimeArn",
            &AgentRuntimeEndpoint::M_AGENT_RUNTIME_ARN,
        ),
    ] {
        let format = schema.timestamp_format().map(|trait_| trait_.format());
        assert!(
            format.is_none(),
            "case {case:?}: the model annotates no format for this member, got {format:?}"
        );
    }
}

/// RULE 2 on the METADATA-ONLY projections, whose element shape is a different one the same
/// rule governs: the two instants of a summary are RFC 3339 date-time strings — `PolicySummary`
/// and `GetPolicySummaryResponse` target `DateTimestamp` for both of them, exactly as the full
/// `Policy` does (`smithy_query(query="shape",shape="PolicySummary")` and
/// `smithy_query(query="operation",operation="GetPolicySummary,GetPolicyEngineSummary")`) — and
/// they are the instants the FULL read of the same resource reports, because one stored record
/// stands behind both projections.
///
/// `tests/all/policy_summary_listing.rs` pins WHICH members a summary carries and that an entry
/// equals the summary read; what is new here is the wire FORM those members take, which an
/// entry-equals-read comparison cannot see: two epoch numbers compare equal just as well.
///
/// The rows differ along what the rule generalises over: the operation and shape the member is
/// reported on (a listing entry, a metadata-only read of a policy, a metadata-only read of an
/// engine) and the enforcement mode the policy carries — the model's default and the other value
/// of the enum.
#[tokio::test]
async fn a_metadata_only_projection_renders_its_instants_in_the_form_the_model_names() {
    let router = router();

    let engine_id = text(
        &ok(
            &router,
            "POST",
            "/policy-engines",
            REGION,
            Some(&json!({"name": "SummaryProjectionEngine"})),
        )
        .await,
        "/policyEngineId",
    );

    // (case, request body, the enforcement mode the answer must report)
    let requested: [(&str, Value, &str); 2] = [
        (
            "a policy on the model's default enforcement mode",
            json!({
                "name": "SummarizedCedarPolicy",
                "definition": cedar_definition("invokeTool"),
            }),
            // `EnforcementMode` carries `@default("ACTIVE")`
            // (`smithy_query(query="shape",shape="EnforcementMode")`), so a create that
            // names none reports that one.
            "ACTIVE",
        ),
        (
            "a policy on the other enforcement mode",
            json!({
                "name": "SummarizedLogOnlyPolicy",
                "enforcementMode": "LOG_ONLY",
                "definition": {"policy": {"statement":
                    "forbid(principal, action, resource) when { tool == \"search\" };"}},
            }),
            "LOG_ONLY",
        ),
    ];

    let mut rows: Vec<(&str, String, &str)> = Vec::new();
    for (case, body, enforcement_mode) in &requested {
        let created = ok(
            &router,
            "POST",
            &format!("/policy-engines/{engine_id}/policies"),
            REGION,
            Some(body),
        )
        .await;
        rows.push((case, text(&created, "/policyId"), enforcement_mode));
    }

    // Both planes settle before anything is compared, so no two answers compared below can
    // straddle the transition the create owes: what is under test is the wire form, not the
    // clock.
    await_active(
        &router,
        "a settled policy engine",
        &format!("/policy-engines/{engine_id}"),
    )
    .await;
    for (case, policy_id, _) in &rows {
        await_active(
            &router,
            case,
            &format!("/policy-engines/{engine_id}/policies/{policy_id}"),
        )
        .await;
    }

    let listed = ok(
        &router,
        "GET",
        &format!("/policy-engines/{engine_id}/policy-summaries?maxResults=100"),
        REGION,
        None,
    )
    .await;
    assert_eq!(
        at(&listed, "/policies").as_array().map_or(0, Vec::len),
        rows.len(),
        "the summary listing reports every policy the rows created, got {listed}"
    );

    for (case, policy_id, enforcement_mode) in &rows {
        let entry = entry_of(&listed, "policies", "policyId", policy_id);
        let read = ok(
            &router,
            "GET",
            &format!("/policy-engines/{engine_id}/policy-summaries/{policy_id}"),
            REGION,
            None,
        )
        .await;

        assert_eq!(
            at(&entry, "/enforcementMode"),
            json!(enforcement_mode),
            "case {case:?}: expected the enforcement mode the policy carries, got {entry}"
        );

        for member in ["createdAt", "updatedAt"] {
            assert_date_time(
                case,
                &format!("ListPolicySummaries/PolicySummary/{member}"),
                &at(&entry, &format!("/{member}")),
            );
            assert_date_time(
                case,
                &format!("GetPolicySummary/{member}"),
                &at(&read, &format!("/{member}")),
            );
        }

        // One stored record behind both projections: the full read of the same policy reports
        // the very same instants, in the very same rendering.
        let full = ok(
            &router,
            "GET",
            &format!("/policy-engines/{engine_id}/policies/{policy_id}"),
            REGION,
            None,
        )
        .await;
        for member in ["createdAt", "updatedAt"] {
            assert_eq!(
                at(&entry, &format!("/{member}")),
                at(&full, &format!("/{member}")),
                "case {case:?}: expected the summary's {member} to be the full read's, got \
                 {entry} beside {full}"
            );
        }
    }

    // The engine's own metadata-only read is the same projection of the same record: its two
    // instants are date-time strings and the very ones the full read reports.
    let engine_summary = ok(
        &router,
        "GET",
        &format!("/policy-engine-summaries/{engine_id}"),
        REGION,
        None,
    )
    .await;
    let engine_read = ok(
        &router,
        "GET",
        &format!("/policy-engines/{engine_id}"),
        REGION,
        None,
    )
    .await;
    for member in ["createdAt", "updatedAt"] {
        assert_date_time(
            "the engine's metadata-only read",
            &format!("GetPolicyEngineSummary/{member}"),
            &at(&engine_summary, &format!("/{member}")),
        );
        assert_eq!(
            at(&engine_summary, &format!("/{member}")),
            at(&engine_read, &format!("/{member}")),
            "case \"the engine's metadata-only read\": expected the summary's {member} to be \
             the full read's, got {engine_summary} beside {engine_read}"
        );
    }
}
