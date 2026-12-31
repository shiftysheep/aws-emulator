// SPDX-License-Identifier: CC0-1.0

//! What authorizes a fetch of a published EGRESS URL that ANOTHER service of this emulator is
//! making as its OWN SERVICE PRINCIPAL on behalf of one of its resources — the position a
//! content delivery network's origin fetch under an origin access control is in.
//!
//! RULE: such a fetch speaks for that service principal, which holds no identity-based
//! policies, so the addressed origin endpoint's OWN resource policy is the only document in
//! force on it: the fetch is admitted only where a statement of that policy names the
//! principal, covers the action the method needs (`mediapackagev2:GetObject` for a `GET`,
//! `mediapackagev2:GetHeadObject` for a `HEAD`) and the addressed endpoint's ARN, and holds
//! under the `aws:SourceArn` / `aws:SourceAccount` keys the call carries. An admitted fetch
//! falls through to the object lookup, which answers `404` while no content has been packaged
//! for the endpoint; every other fetch gets the endpoint's access-denied `403`. A fetch whose
//! credential names no such call is the anonymous audience, which only a grant to the `*`
//! principal reaches — so the admitted and the refused path really are distinguishable.
//!
//! WHICH requests are in that class is not a client's choice: the CALLING service mints a
//! credential for the one call and records, under its access key id, the principal it is
//! calling as and the resource it is calling for (`service_common::service_principal_calls`,
//! the one directory in the shared engine both sides use) — so this suite writes that record
//! itself and fetches with that credential, which is exactly what such an origin fetch
//! presents.
//!
//! The rows differ along what the rule generalises over: the PRINCIPAL a grant names (this
//! service principal, another one, an account, the wildcard), the CONDITION it is scoped by
//! (the resource the call is made for, another resource of the same kind, the account, the
//! console's own key casing, a key the fetch carries no value for, no condition at all), the
//! ACTION it grants (the read, the head, every action of the namespace, another action), the
//! EFFECT (a grant, and a deny beside it), the METHOD the fetch makes (`GET`, `HEAD`), and
//! whether the fetch presents a credential the directory holds a record of at all.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use service_common::service_principal_calls::{ServicePrincipalCall, ServicePrincipalCalls};
use smithy_server_runtime::MultiServiceRouter;

/// The Region every request in this suite is signed for, and the one the resources are created
/// in. It travels in the SigV4 credential scope, which is also what the service reads its
/// Region from.
const REGION: &str = "us-west-2";

/// The account every resource this emulator serves belongs to, and so the account a record has
/// to be a call of.
const ACCOUNT: &str = engine::EMULATOR_ACCOUNT_ID;

/// The names the one fixture chain is created under. Nothing in the rule depends on them.
const GROUP: &str = "sp-grp";
const CHANNEL: &str = "sp-chn";
const ENDPOINT: &str = "sp-ep";

/// The access key id the calling service's own fetch presents — the credential it minted for
/// that one call and recorded itself under.
const CALL_KEY_ID: &str = "EMULATORAKSERVICEPRINCIPAL";

/// An access key id no record was written for: a credential that speaks for nobody this
/// directory can place, which is decided as an anonymous fetch is.
const UNRECORDED_KEY_ID: &str = "AKIDTESTNORECORD";

/// The service principal a content delivery network signs an origin fetch as, which is the
/// principal such a grant names.
const SIGNING_PRINCIPAL: &str = "cloudfront.amazonaws.com";

/// Another service principal, which no fetch below is made as.
const ANOTHER_PRINCIPAL: &str = "mediatailor.amazonaws.com";

/// The action a `GET` of a published egress URL is authorized under.
const GET_OBJECT: &str = "mediapackagev2:GetObject";

/// The action a `HEAD` of one is authorized under.
const GET_HEAD_OBJECT: &str = "mediapackagev2:GetHeadObject";

/// What an admitted fetch answers: the endpoint resolves and holds no packaged content.
const ADMITTED: u16 = 404;

/// What a fetch nothing admits answers.
const REFUSED: u16 = 403;

/// The ARN of the resource a signed fetch is made ON BEHALF OF: a content delivery
/// distribution, whose ARN names no Region.
fn source_arn() -> String {
    format!("arn:aws:cloudfront::{ACCOUNT}:distribution/E1SERVICEPRINCIPAL")
}

/// Another resource of the same kind, which no fetch below is made for.
fn another_source_arn() -> String {
    format!("arn:aws:cloudfront::{ACCOUNT}:distribution/E2SOMEONEELSEXX")
}

/// A MediaPackageV2 emulator plus the two clients this suite needs: the control plane that
/// writes the policy, and the data plane that fetches a published URL.
struct Emulator {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // This suite verifies no signature: what it exercises is WHICH caller a request is
        // decided for, which is keyed by the access key id a request presents.
        router.set_request_authentication(false);
        router.register_service(
            service_com_amazonaws_mediapackagev2_mediapackagev2::EmulatedService::new(Arc::clone(
                &engine,
            )),
        );
        Self { router, engine }
    }

    /// Send one request and answer its status and body text.
    async fn send(
        &self,
        method: &str,
        host: &str,
        path: &str,
        access_key_id: Option<&str>,
        payload: Vec<u8>,
    ) -> (u16, String) {
        let mut request = http::Request::builder()
            .method(method)
            .uri(path)
            .header("host", host)
            .header("content-type", "application/json");
        if let Some(access_key_id) = access_key_id {
            request = request
                .header("authorization", credential_scope(access_key_id))
                .header("x-amz-date", "20260101T000000Z");
        }
        let request = request
            .body(bytes::Bytes::from(payload))
            .expect("a well-formed test request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let body = String::from_utf8_lossy(&response.into_body()).to_string();
        (status, body)
    }

    /// One control-plane call, the way a client makes it.
    async fn control(&self, method: &str, path: &str, body: Option<Value>) -> (u16, Value) {
        let payload = body.map(|body| body.to_string()).unwrap_or_default();
        let (status, text) = self
            .send(
                method,
                &format!("mediapackagev2.{REGION}.amazonaws.com"),
                path,
                Some(UNRECORDED_KEY_ID),
                payload.into_bytes(),
            )
            .await;
        let parsed = if text.is_empty() {
            Value::Null
        } else {
            serde_json::from_str(&text).unwrap_or_else(|error| {
                panic!("{method} {path} answered {status} with a body that is not JSON: {error}: {text}")
            })
        };
        (status, parsed)
    }

    /// One fetch of a published egress URL, presenting the credential `access_key_id` names
    /// (`None` for the anonymous fetch a player makes).
    async fn fetch(
        &self,
        method: &str,
        host: &str,
        path: &str,
        access_key_id: Option<&str>,
    ) -> (u16, String) {
        self.send(method, host, path, access_key_id, Vec::new())
            .await
    }

    /// Record that the fetch signed with [`CALL_KEY_ID`] is `principal`'s own call for
    /// `source_arn` — the record the calling service writes while its call is in flight.
    fn remember_call(&self, principal: &str, source_arn: &str) {
        let now = SystemTime::now();
        let recorded = self.engine.state::<ServicePrincipalCalls>().lock().remember(
            CALL_KEY_ID.to_string(),
            ServicePrincipalCall {
                principal: principal.to_string(),
                source_arn: source_arn.to_string(),
                source_account: ACCOUNT.to_string(),
                // Well past one in-process request: what ENDS a real record is the calling
                // service dropping it, and nothing here waits on the clock.
                expires_at: now + Duration::from_secs(600),
            },
            now,
        );
        assert!(
            recorded,
            "setup: the directory must record the call signed with {CALL_KEY_ID:?}"
        );
    }
}

/// A SigV4 credential scope naming `access_key_id`, scoped to this service's signing name:
/// what a call signed with the credential a service minted for it carries. Nothing in it is
/// verified here, so what the rows vary is WHICH access key id the request presents.
fn credential_scope(access_key_id: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential={access_key_id}/20260101/{REGION}/mediapackagev2/\
         aws4_request, SignedHeaders=host, Signature=0123456789abcdef"
    )
}

/// One policy statement: the effect, the `Principal` element as JSON, the action, the resource
/// ARN and the `Condition` clause (when the row carries one).
fn statement(
    effect: &str,
    principal: Value,
    action: &str,
    resource: &str,
    condition: Option<Value>,
) -> Value {
    let mut written = json!({
        "Effect": effect,
        "Principal": principal,
        "Action": action,
        "Resource": resource,
    });
    if let Some(condition) = condition {
        written["Condition"] = condition;
    }
    written
}

/// A policy document carrying `statements`.
fn policy(statements: Vec<Value>) -> String {
    json!({"Version": "2012-10-17", "Statement": statements}).to_string()
}

/// The `Principal` element naming one service principal.
fn service(principal: &str) -> Value {
    json!({ "Service": principal })
}

/// A `StringEquals` clause over one condition key, so a row can state the key the way the AWS
/// console writes it and can scope a grant by the resource or by its account.
fn string_equals(key: &str, value: &str) -> Value {
    json!({"StringEquals": {key: value}})
}

/// One row: the policy the endpoint carries, the method the fetch makes, the credential it
/// presents, and the status the rule says it answers.
struct Row {
    case: &'static str,
    /// The policy document, built from the endpoint's own ARN (a statement's `Resource`).
    policy: fn(&str) -> String,
    method: &'static str,
    /// The access key id the fetch presents, or `None` for an anonymous fetch.
    access_key_id: Option<&'static str>,
    expected: u16,
}

/// Every row this rule is read over. See the module docs for what they span.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "the grant a private origin is published with, read by the call it was \
                   written for",
            policy: |arn| {
                policy(vec![statement(
                    "Allow",
                    service(SIGNING_PRINCIPAL),
                    GET_OBJECT,
                    arn,
                    Some(string_equals("aws:SourceArn", &source_arn())),
                )])
            },
            method: "GET",
            access_key_id: Some(CALL_KEY_ID),
            expected: ADMITTED,
        },
        Row {
            case: "the same grant, with the condition key cased the way the console writes it",
            policy: |arn| {
                policy(vec![statement(
                    "Allow",
                    service(SIGNING_PRINCIPAL),
                    GET_OBJECT,
                    arn,
                    Some(string_equals("AWS:SourceArn", &source_arn())),
                )])
            },
            method: "GET",
            access_key_id: Some(CALL_KEY_ID),
            expected: ADMITTED,
        },
        Row {
            case: "the same grant scoped by the account the resource belongs to",
            policy: |arn| {
                policy(vec![statement(
                    "Allow",
                    service(SIGNING_PRINCIPAL),
                    GET_OBJECT,
                    arn,
                    Some(string_equals("aws:SourceAccount", ACCOUNT)),
                )])
            },
            method: "GET",
            access_key_id: Some(CALL_KEY_ID),
            expected: ADMITTED,
        },
        Row {
            case: "a grant scoped by ANOTHER resource of the same kind",
            policy: |arn| {
                policy(vec![statement(
                    "Allow",
                    service(SIGNING_PRINCIPAL),
                    GET_OBJECT,
                    arn,
                    Some(string_equals("aws:SourceArn", &another_source_arn())),
                )])
            },
            method: "GET",
            access_key_id: Some(CALL_KEY_ID),
            expected: REFUSED,
        },
        Row {
            case: "a grant to this principal scoped by nothing at all",
            policy: |arn| {
                policy(vec![statement(
                    "Allow",
                    service(SIGNING_PRINCIPAL),
                    GET_OBJECT,
                    arn,
                    None,
                )])
            },
            method: "GET",
            access_key_id: Some(CALL_KEY_ID),
            expected: ADMITTED,
        },
        Row {
            case: "a grant conditioned on a key this fetch carries no value for",
            policy: |arn| {
                policy(vec![statement(
                    "Allow",
                    service(SIGNING_PRINCIPAL),
                    GET_OBJECT,
                    arn,
                    Some(string_equals("aws:SourceVpc", "vpc-01234567")),
                )])
            },
            method: "GET",
            access_key_id: Some(CALL_KEY_ID),
            expected: REFUSED,
        },
        Row {
            case: "a grant to ANOTHER service principal",
            policy: |arn| {
                policy(vec![statement(
                    "Allow",
                    service(ANOTHER_PRINCIPAL),
                    GET_OBJECT,
                    arn,
                    Some(string_equals("aws:SourceArn", &source_arn())),
                )])
            },
            method: "GET",
            access_key_id: Some(CALL_KEY_ID),
            expected: REFUSED,
        },
        Row {
            case: "a grant to the account rather than to a service",
            policy: |arn| {
                policy(vec![statement(
                    "Allow",
                    json!({ "AWS": format!("arn:aws:iam::{ACCOUNT}:root") }),
                    GET_OBJECT,
                    arn,
                    None,
                )])
            },
            method: "GET",
            access_key_id: Some(CALL_KEY_ID),
            expected: REFUSED,
        },
        Row {
            case: "a deny of the read beside the grant",
            policy: |arn| {
                policy(vec![
                    statement(
                        "Allow",
                        service(SIGNING_PRINCIPAL),
                        GET_OBJECT,
                        arn,
                        Some(string_equals("aws:SourceArn", &source_arn())),
                    ),
                    statement("Deny", service(SIGNING_PRINCIPAL), GET_OBJECT, arn, None),
                ])
            },
            method: "GET",
            access_key_id: Some(CALL_KEY_ID),
            expected: REFUSED,
        },
        Row {
            case: "the endpoint carries a policy that grants nothing to anybody",
            policy: |_| policy(Vec::new()),
            method: "GET",
            access_key_id: Some(CALL_KEY_ID),
            expected: REFUSED,
        },
        Row {
            case: "a HEAD under the read grant alone, which does not name the head action",
            policy: |arn| {
                policy(vec![statement(
                    "Allow",
                    service(SIGNING_PRINCIPAL),
                    GET_OBJECT,
                    arn,
                    Some(string_equals("aws:SourceArn", &source_arn())),
                )])
            },
            method: "HEAD",
            access_key_id: Some(CALL_KEY_ID),
            expected: REFUSED,
        },
        Row {
            case: "a HEAD under the grant of the head action",
            policy: |arn| {
                policy(vec![statement(
                    "Allow",
                    service(SIGNING_PRINCIPAL),
                    GET_HEAD_OBJECT,
                    arn,
                    Some(string_equals("aws:SourceArn", &source_arn())),
                )])
            },
            method: "HEAD",
            access_key_id: Some(CALL_KEY_ID),
            expected: ADMITTED,
        },
        Row {
            case: "a GET under a grant of every action of the namespace",
            policy: |arn| {
                policy(vec![statement(
                    "Allow",
                    service(SIGNING_PRINCIPAL),
                    "mediapackagev2:*",
                    arn,
                    Some(string_equals("aws:SourceArn", &source_arn())),
                )])
            },
            method: "GET",
            access_key_id: Some(CALL_KEY_ID),
            expected: ADMITTED,
        },
        Row {
            case: "a grant naming another endpoint's ARN as its resource",
            policy: |_| {
                policy(vec![statement(
                    "Allow",
                    service(SIGNING_PRINCIPAL),
                    GET_OBJECT,
                    &format!(
                        "arn:aws:mediapackagev2:{REGION}:{ACCOUNT}:channelGroup/{GROUP}/channel/\
                         {CHANNEL}/originEndpoint/somewhere-else"
                    ),
                    Some(string_equals("aws:SourceArn", &source_arn())),
                )])
            },
            method: "GET",
            access_key_id: Some(CALL_KEY_ID),
            expected: REFUSED,
        },
        Row {
            case: "a credential the directory holds no record of, under the service-principal \
                   grant",
            policy: |arn| {
                policy(vec![statement(
                    "Allow",
                    service(SIGNING_PRINCIPAL),
                    GET_OBJECT,
                    arn,
                    Some(string_equals("aws:SourceArn", &source_arn())),
                )])
            },
            method: "GET",
            access_key_id: Some(UNRECORDED_KEY_ID),
            expected: REFUSED,
        },
        Row {
            case: "no credential at all, under the service-principal grant",
            policy: |arn| {
                policy(vec![statement(
                    "Allow",
                    service(SIGNING_PRINCIPAL),
                    GET_OBJECT,
                    arn,
                    Some(string_equals("aws:SourceArn", &source_arn())),
                )])
            },
            method: "GET",
            access_key_id: None,
            expected: REFUSED,
        },
        Row {
            case: "the grant to everyone, read by the anonymous audience",
            policy: |arn| {
                policy(vec![statement(
                    "Allow",
                    json!("*"),
                    GET_OBJECT,
                    arn,
                    None,
                )])
            },
            method: "GET",
            access_key_id: None,
            expected: ADMITTED,
        },
        Row {
            case: "the grant to everyone, read by the recorded call",
            policy: |arn| {
                policy(vec![statement(
                    "Allow",
                    json!("*"),
                    GET_OBJECT,
                    arn,
                    None,
                )])
            },
            method: "GET",
            access_key_id: Some(CALL_KEY_ID),
            expected: ADMITTED,
        },
    ]
}

/// RULE: an origin endpoint's resource policy decides a fetch of its published URL for the
/// caller that fetch speaks for — the service principal of a recorded cross-service call,
/// under the source keys that call carries, and the anonymous audience for every other fetch.
#[tokio::test]
async fn the_endpoint_policy_decides_a_service_principals_fetch_for_that_principal() {
    let emulator = Emulator::new();
    emulator.remember_call(SIGNING_PRINCIPAL, &source_arn());

    let (status, group) = emulator
        .control("POST", "/channelGroup", Some(json!({"ChannelGroupName": GROUP})))
        .await;
    assert_eq!(status, 200, "setup: creating the group answered {status} {group}");
    let (status, channel) = emulator
        .control(
            "POST",
            &format!("/channelGroup/{GROUP}/channel"),
            Some(json!({"ChannelName": CHANNEL})),
        )
        .await;
    assert_eq!(
        status, 200,
        "setup: creating the channel answered {status} {channel}"
    );
    let (status, endpoint) = emulator
        .control(
            "POST",
            &format!("/channelGroup/{GROUP}/channel/{CHANNEL}/originEndpoint"),
            Some(json!({
                "OriginEndpointName": ENDPOINT,
                "ContainerType": "TS",
                "HlsManifests": [{"ManifestName": "index"}],
            })),
        )
        .await;
    assert_eq!(
        status, 200,
        "setup: creating the endpoint answered {status} {endpoint}"
    );
    let endpoint_arn = endpoint["Arn"]
        .as_str()
        .unwrap_or_else(|| panic!("setup: the endpoint must report its ARN: {endpoint}"))
        .to_string();
    let manifest_url = endpoint["HlsManifests"][0]["Url"]
        .as_str()
        .unwrap_or_else(|| panic!("setup: the endpoint must publish a manifest URL: {endpoint}"))
        .to_string();
    // The one URL splitter this crate's data-plane suites share.
    let (egress_host, egress_path) =
        crate::rejection_rule_and_negative_paths::split_url(&manifest_url);

    for row in rows() {
        let document = (row.policy)(&endpoint_arn);
        let (status, put) = emulator
            .control(
                "POST",
                &format!("/channelGroup/{GROUP}/channel/{CHANNEL}/originEndpoint/{ENDPOINT}/policy"),
                Some(json!({ "Policy": document })),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {:?}: the policy must be attached, got {status} {put}",
            row.case
        );
        let (status, body) = emulator
            .fetch(row.method, &egress_host, &egress_path, row.access_key_id)
            .await;
        assert_eq!(
            status, row.expected,
            "case {:?}: expected HTTP {}, got {status} with body {body:?}",
            row.case, row.expected
        );
    }
}

/// RULE: the record answers for the one call it was written for, so a fetch is decided as that
/// service principal only while the calling service's call is in flight — a record it has
/// forgotten leaves the next fetch to the anonymous reading, which the service-principal grant
/// does not admit.
#[tokio::test]
async fn a_forgotten_call_is_decided_as_the_anonymous_audience_again() {
    let emulator = Emulator::new();
    emulator.remember_call(SIGNING_PRINCIPAL, &source_arn());

    let (status, group) = emulator
        .control(
            "POST",
            "/channelGroup",
            Some(json!({"ChannelGroupName": "sp-forgotten"})),
        )
        .await;
    assert_eq!(status, 200, "setup: creating the group answered {status} {group}");
    let (status, channel) = emulator
        .control(
            "POST",
            "/channelGroup/sp-forgotten/channel",
            Some(json!({"ChannelName": CHANNEL})),
        )
        .await;
    assert_eq!(
        status, 200,
        "setup: creating the channel answered {status} {channel}"
    );
    let (status, endpoint) = emulator
        .control(
            "POST",
            &format!("/channelGroup/sp-forgotten/channel/{CHANNEL}/originEndpoint"),
            Some(json!({
                "OriginEndpointName": ENDPOINT,
                "ContainerType": "TS",
                "HlsManifests": [{"ManifestName": "index"}],
            })),
        )
        .await;
    assert_eq!(
        status, 200,
        "setup: creating the endpoint answered {status} {endpoint}"
    );
    let endpoint_arn = endpoint["Arn"]
        .as_str()
        .unwrap_or_else(|| panic!("setup: the endpoint must report its ARN: {endpoint}"))
        .to_string();
    let manifest_url = endpoint["HlsManifests"][0]["Url"]
        .as_str()
        .unwrap_or_else(|| panic!("setup: the endpoint must publish a manifest URL: {endpoint}"))
        .to_string();
    let (egress_host, egress_path) =
        crate::rejection_rule_and_negative_paths::split_url(&manifest_url);
    let document = policy(vec![statement(
        "Allow",
        service(SIGNING_PRINCIPAL),
        GET_OBJECT,
        &endpoint_arn,
        Some(string_equals("aws:SourceArn", &source_arn())),
    )]);
    let (status, put) = emulator
        .control(
            "POST",
            &format!(
                "/channelGroup/sp-forgotten/channel/{CHANNEL}/originEndpoint/{ENDPOINT}/policy"
            ),
            Some(json!({ "Policy": document })),
        )
        .await;
    assert_eq!(status, 200, "setup: the policy must be attached, got {status} {put}");

    let (status, body) = emulator
        .fetch("GET", &egress_host, &egress_path, Some(CALL_KEY_ID))
        .await;
    assert_eq!(
        status, ADMITTED,
        "case the call in flight: expected HTTP {ADMITTED}, got {status} with body {body:?}"
    );

    emulator
        .engine
        .state::<ServicePrincipalCalls>()
        .lock()
        .forget(CALL_KEY_ID);

    let (status, body) = emulator
        .fetch("GET", &egress_host, &egress_path, Some(CALL_KEY_ID))
        .await;
    assert_eq!(
        status, REFUSED,
        "case the call the calling service forgot: expected HTTP {REFUSED}, got {status} with \
         body {body:?}"
    );
}
