// SPDX-License-Identifier: CC0-1.0

//! The Amplify app registry this service's app-identity gate reads — as a test fixture,
//! and over the wire with Amplify's own control plane mounted beside this one.
//!
//! An `AppId` is minted by Amplify's `CreateApp` and by nothing else, so
//! `crate::state::app_is_registered` answers from the Amplify service's own app store in
//! the shared engine. A suite that needs an app to EXIST therefore has to put one in that
//! store, and a suite that needs an id to name NO app simply leaves it out.
//!
//! [`register_amplify_app`] writes the record straight into that store rather than calling
//! Amplify's `CreateApp` over the wire, for two reasons: `CreateApp` mints the id itself,
//! so a suite could not name the app ids its own cases are written around, and its own
//! per-account app quota is Amplify's rule, not a rule of the fixture these suites need.
//! What AmplifyBackend reads of the record is its presence under the id, which is exactly
//! what this writes.
//!
//! The tests below are the other half: the SAME gate driven through Amplify's real
//! `CreateApp` and `DeleteApp`, with both services mounted on one router over one shared
//! engine exactly as `core/router/src/lib.rs` mounts them — the app registry filled by its
//! owner rather than by the fixture. Two rules are under test there:
//!
//! 1. an id Amplify holds no app for is refused as invalid INPUT by every operation that
//!    addresses an existing app (HTTP 400 `ValidationException` in this service's error
//!    envelope) and as the missing app it names by `CreateBackend` (404
//!    `NotFoundException`), while an app Amplify DID mint reaches its own resources — a
//!    resource missing INSIDE such an app is that resource's own 404, not the identity
//!    refusal;
//! 2. every value `CreateToken` mints is OPAQUE and PER-MINT, and the minted `SessionId`
//!    is the token's ADDRESS scoped to the app that issued it: it resolves under that app
//!    only, and once Amplify's `DeleteApp` has taken the app away every token operation
//!    addressing it is refused as the invalid app input it is, while another app's tokens
//!    keep working.
//!
//! The single-service tables for both rules — every app-addressing operation crossed with
//! every form of unregistered app id, and the token slice's own expiry, bounds and
//! not-found rows — are `crate::app_registration_gate` and `crate::challenge_tokens`,
//! whose assertions on what a mint reports these tests reach through rather than restate.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::SystemTime;

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_amplify_amplify::ops::types::App;
use service_com_amazonaws_amplify_amplify::state::{
    now, AmplifyApp, ComAmazonawsAmplifyAmplifyState,
};
use service_com_amazonaws_amplifybackend_amplifybackend::state::READ_PATH_TTL;
use smithy_server_runtime::MultiServiceRouter;

use crate::challenge_tokens::{
    assert_minted_identifiers, assert_minted_ttl, epoch_seconds, field,
};

/// The region the fixture's app ARNs name. Any region does: AmplifyBackend's gate reads
/// the app's presence, not its ARN.
const REGION: &str = "us-east-1";

/// Register an Amplify app under `app_id`, so AmplifyBackend's app-identity gate sees an
/// app that exists. Idempotent: registering the same id twice replaces the record.
pub fn register_amplify_app(engine: &engine::InMemoryEngine, app_id: &str, name: &str) {
    let created = now();
    let app = App {
        app_id: app_id.to_string(),
        app_arn: ::emulator_server::emulator_arn("amplify", REGION, &format!("apps/{app_id}")),
        name: name.to_string(),
        tags: None,
        description: String::new(),
        repository: String::new(),
        platform: "WEB".to_string(),
        create_time: created,
        update_time: created,
        compute_role_arn: None,
        iam_service_role_arn: None,
        environment_variables: std::collections::HashMap::new(),
        default_domain: format!("{app_id}.amplifyapp.com"),
        enable_branch_auto_build: false,
        enable_branch_auto_deletion: Some(false),
        enable_basic_auth: false,
        basic_auth_credentials: None,
        custom_rules: None,
        production_branch: None,
        build_spec: None,
        custom_headers: None,
        enable_auto_branch_creation: Some(false),
        auto_branch_creation_patterns: None,
        auto_branch_creation_config: None,
        repository_clone_method: None,
        cache_config: None,
        webhook_create_time: None,
        waf_configuration: None,
        job_config: None,
    };
    engine
        .state::<ComAmazonawsAmplifyAmplifyState>()
        .lock()
        .apps
        .insert(app_id.to_string(), AmplifyApp::new(app));
}

// ---------------------------------------------------------------------------
// The same gate, with the Amplify control plane mounted beside this service
// ---------------------------------------------------------------------------

/// The two endpoint hosts, each claimed by the first label of its own: this service's, and
/// the Amplify control plane's beside it.
const BACKEND_HOST: &str = "amplifybackend.us-east-1.amazonaws.com";
const AMPLIFY_HOST: &str = "amplify.us-east-1.amazonaws.com";

/// The media type this service declares on an error response, and the error codes the rows
/// below pin — the wire values, written out here rather than read from the crate, so what
/// is asserted is what a client sees.
const JSON_CONTENT_TYPE: &str = "application/json; charset=utf-8";
const VALIDATION_EXCEPTION: &str = "ValidationException";
const RESOURCE_NOT_FOUND_EXCEPTION: &str = "ResourceNotFoundException";
const NOT_FOUND_EXCEPTION: &str = "NotFoundException";

/// AmplifyBackend and Amplify over ONE shared engine, exactly as `core/router/src/lib.rs`
/// mounts them: the app registry the identity gate reads is then filled by Amplify's own
/// `CreateApp` over the wire rather than by [`register_amplify_app`].
fn router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // These tests exercise the services, not SigV4: requests carry no signature.
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_amplifybackend_amplifybackend::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(service_com_amazonaws_amplify_amplify::EmulatedService::new(
        engine,
    ));
    router
}

/// One response: the status, the two headers this service's error envelope is about, and
/// the parsed body.
struct Answer {
    status: u16,
    content_type: String,
    etag: Option<String>,
    body: Value,
}

impl Answer {
    /// The error code the body carries, or the empty string on a success.
    fn code(&self) -> &str {
        self.body.get("code").and_then(Value::as_str).unwrap_or("")
    }

    /// A string member of the body, for an assertion that names the case.
    fn field(&self, name: &str) -> &str {
        field(&self.body, name)
    }
}

/// Send one request to `host` and read the answer back.
async fn call(
    router: &MultiServiceRouter,
    host: &str,
    method: &str,
    path: &str,
    body: Option<Value>,
) -> Answer {
    let bytes = match &body {
        Some(document) => {
            Bytes::from(serde_json::to_vec(document).expect("serialize the request body"))
        }
        None => Bytes::new(),
    };
    let request = http::Request::builder()
        .method(method)
        .uri(format!("https://{host}{path}"))
        .header("host", host)
        .header("content-type", "application/json")
        .body(bytes)
        .expect("build the request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let content_type = response
        .headers()
        .get("content-type")
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_string();
    let etag = response
        .headers()
        .get("etag")
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
    let payload = response.into_body();
    let body = if payload.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&payload).unwrap_or(Value::Null)
    };
    Answer {
        status,
        content_type,
        etag,
        body,
    }
}

/// Create an app through Amplify's own `CreateApp` (`POST /apps`) and hand back the `appId`
/// it minted — the only thing that mints one.
async fn create_amplify_app(router: &MultiServiceRouter, name: &str) -> String {
    let created = call(
        router,
        AMPLIFY_HOST,
        "POST",
        "/apps",
        Some(json!({ "name": name })),
    )
    .await;
    assert_eq!(
        created.status, 200,
        "seeding Amplify CreateApp for {name:?} expected 200, got {} {}",
        created.status, created.body
    );
    let app_id = created
        .body
        .get("app")
        .and_then(|app| app.get("appId"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    assert!(
        !app_id.is_empty(),
        "seeding Amplify CreateApp for {name:?} must report the id it minted, got {}",
        created.body
    );
    app_id
}

/// Amplify's `DeleteApp`: `DELETE /apps/{appId}`.
async fn delete_amplify_app(router: &MultiServiceRouter, app_id: &str) -> Answer {
    call(
        router,
        AMPLIFY_HOST,
        "DELETE",
        &format!("/apps/{app_id}"),
        None,
    )
    .await
}

/// `GetBackend`: `POST /backend/{AppId}/details`.
async fn get_backend(router: &MultiServiceRouter, app_id: &str) -> Answer {
    call(
        router,
        BACKEND_HOST,
        "POST",
        &format!("/backend/{app_id}/details"),
        Some(json!({})),
    )
    .await
}

/// `CreateToken`: `POST /backend/{AppId}/challenge`.
async fn create_token(router: &MultiServiceRouter, app_id: &str) -> Answer {
    call(
        router,
        BACKEND_HOST,
        "POST",
        &format!("/backend/{app_id}/challenge"),
        Some(json!({})),
    )
    .await
}

/// `GetToken`: `GET /backend/{AppId}/challenge/{SessionId}`.
async fn get_token(router: &MultiServiceRouter, app_id: &str, session_id: &str) -> Answer {
    call(
        router,
        BACKEND_HOST,
        "GET",
        &format!("/backend/{app_id}/challenge/{session_id}"),
        None,
    )
    .await
}

/// Assert everything the MINT reports about one freshly created token: the app it is for,
/// the two opaque per-mint identifiers, and the expiry instant.
///
/// What counts as an opaque minted identifier and as the expiry instant is decided by
/// [`crate::challenge_tokens`]'s own readers, so the two suites cannot disagree on either.
/// `window` is (just before, just after) the call, so the bound on `Ttl` holds however long
/// the call took.
fn assert_mint(case: &str, app_id: &str, answer: &Answer, window: (SystemTime, SystemTime)) {
    assert_eq!(
        answer.status, 200,
        "case {case:?}: CreateToken expected 200, got {} {}",
        answer.status, answer.body
    );
    assert_eq!(
        answer.field("appId"),
        app_id,
        "case {case:?}: the mint is for the app asked for, got {}",
        answer.body
    );
    assert_minted_identifiers(case, &answer.body);
    for member in ["sessionId", "challengeCode"] {
        let value = answer.field(member);
        // An opaque id carries no legible part of the request it answered: an id built out
        // of the address it is for is guessable from that address.
        assert!(
            !value.contains(&app_id.to_ascii_lowercase()),
            "case {case:?}: {member} is opaque, got {value:?} for app {app_id:?}"
        );
    }
    assert_minted_ttl(case, &answer.body, window);
    let instant: u64 = answer.field("ttl").parse().unwrap_or_default();
    assert!(
        instant > epoch_seconds(window.1),
        "case {case:?}: ttl is an instant after the call that granted it ({}), got {instant}",
        epoch_seconds(window.1)
    );
}

/// An app id Amplify holds no app for is refused as invalid INPUT — 400 with the code
/// `ValidationException` and this service's error envelope — however well-formed it is,
/// and whatever else the Amplify control plane mounted beside it holds.
#[tokio::test]
async fn an_unregistered_app_id_is_refused_through_the_router() {
    let router = router();

    // An app Amplify minted. None of the ids below is it, so none of them decides any
    // answer here — the row is what shows the refusals are not an artefact of an empty
    // engine.
    let minted = create_amplify_app(&router, "router-app").await;

    // (case, app id) — the rows differ in the FORM and SIZE of the id; Amplify holds no
    // app for any of them.
    let rows: Vec<(&str, String)> = vec![
        ("an id no app ever had", "d12440e142099".to_string()),
        ("the shortest id Amplify's pattern allows", "d0".to_string()),
        (
            "an id outside Amplify's pattern altogether",
            "not-an-app-id".to_string(),
        ),
        ("one character past the minted id", format!("{minted}9")),
    ];

    for (case, app_id) in rows {
        let answer = get_backend(&router, &app_id).await;
        assert_eq!(
            answer.status, 400,
            "case {case:?}: GetBackend expected 400, got {} {}",
            answer.status, answer.body
        );
        assert_eq!(
            answer.code(),
            VALIDATION_EXCEPTION,
            "case {case:?}: expected code {VALIDATION_EXCEPTION:?}, got {}",
            answer.body
        );
        assert!(
            !answer.field("message").is_empty(),
            "case {case:?}: the refusal carries a message beside the code, got {}",
            answer.body
        );
        assert_eq!(
            answer.content_type, JSON_CONTENT_TYPE,
            "case {case:?}: expected content-type {JSON_CONTENT_TYPE:?}, got {:?}",
            answer.content_type
        );
        assert!(
            answer.etag.as_deref().is_some_and(|tag| !tag.is_empty()),
            "case {case:?}: an error response carries an ETag, got {:?}",
            answer.etag
        );
    }
}

/// An app AMPLIFY minted reaches its own resources through the same router: the gate
/// narrows nothing but the app id, the reads of an app that has no backend YET answer the
/// missing resource rather than the identity refusal, and `GetBackend`'s answer is
/// computed from the record `CreateBackend` stored.
#[tokio::test]
async fn a_registered_app_reaches_its_backend_through_the_router() {
    let router = router();
    let app_id = create_amplify_app(&router, "router").await;

    // Before any backend exists for it, the app is NOT refused as a bad app id: the
    // resource the request addresses is what is missing, which is the recorded
    // `ResourceNotFoundException` for a resource read.
    let before = call(
        &router,
        BACKEND_HOST,
        "GET",
        &format!("/backend/{app_id}/job/staging/999"),
        None,
    )
    .await;
    assert_eq!(
        before.status, 404,
        "case \"app with no backend yet\": GetBackendJob expected 404, got {} {}",
        before.status, before.body
    );
    assert_eq!(
        before.code(),
        RESOURCE_NOT_FOUND_EXCEPTION,
        "case \"app with no backend yet\": expected code {RESOURCE_NOT_FOUND_EXCEPTION:?}, got {}",
        before.body
    );

    let created = call(
        &router,
        BACKEND_HOST,
        "POST",
        "/backend",
        Some(json!({
            "appId": app_id,
            "appName": "router",
            "backendEnvironmentName": "staging",
        })),
    )
    .await;
    assert_eq!(
        created.status, 200,
        "seeding CreateBackend expected 200, got {} {}",
        created.status, created.body
    );

    let answer = get_backend(&router, &app_id).await;
    assert_eq!(
        answer.status, 200,
        "case \"registered app\": GetBackend expected 200, got {} {}",
        answer.status, answer.body
    );
    assert_eq!(
        answer.field("appId"),
        app_id,
        "case \"registered app\": the answer is about the app asked for, got {}",
        answer.body
    );
    assert_eq!(
        answer
            .body
            .get("backendEnvironmentList")
            .and_then(Value::as_array)
            .map(|items| items.iter().filter_map(Value::as_str).collect::<Vec<_>>()),
        Some(vec!["staging"]),
        "case \"registered app\": the environments are the ones created, got {}",
        answer.body
    );
    assert_ne!(
        answer.code(),
        VALIDATION_EXCEPTION,
        "case \"registered app\": a registered app never earns the app-identity refusal, got {}",
        answer.body
    );

    // A resource missing INSIDE the app is the not-found of that resource, not the
    // identity refusal — the distinction the gate exists to make.
    let missing = call(
        &router,
        BACKEND_HOST,
        "POST",
        &format!("/backend/{app_id}/auth/nosuchenv/details"),
        Some(json!({ "resourceName": "authone" })),
    )
    .await;
    assert_eq!(
        missing.status, 404,
        "case \"missing environment\": expected 404, got {} {}",
        missing.status, missing.body
    );
    assert_eq!(
        missing.code(),
        RESOURCE_NOT_FOUND_EXCEPTION,
        "case \"missing environment\": expected code {RESOURCE_NOT_FOUND_EXCEPTION:?}, got {}",
        missing.body
    );
    assert_eq!(
        missing.content_type, JSON_CONTENT_TYPE,
        "case \"missing environment\": expected content-type {JSON_CONTENT_TYPE:?}, got {:?}",
        missing.content_type
    );

    // And an id Amplify minted no app for is the missing APP on the create path: a
    // backend is never created for an app that does not exist.
    let unknown = call(
        &router,
        BACKEND_HOST,
        "POST",
        "/backend",
        Some(json!({
            "appId": format!("{app_id}9"),
            "appName": "router",
            "backendEnvironmentName": "staging",
        })),
    )
    .await;
    assert_eq!(
        unknown.status, 404,
        "case \"CreateBackend for an app Amplify never minted\": expected 404, got {} {}",
        unknown.status, unknown.body
    );
    assert_eq!(
        unknown.code(),
        NOT_FOUND_EXCEPTION,
        "case \"CreateBackend for an app Amplify never minted\": expected code \
         {NOT_FOUND_EXCEPTION:?}, got {}",
        unknown.body
    );
}

/// One row of the mint table: an app, and how many tokens are minted for it.
struct MintCase {
    name: &'static str,
    /// The name Amplify's `CreateApp` mints the app under — the rows differ in it, and in
    /// nothing the mint is allowed to depend on.
    app_name: &'static str,
    /// How many tokens this app mints, so the rule is asserted for a first mint, for
    /// repeated mints of one app, and across apps.
    tokens: usize,
}

/// Every token `CreateToken` mints reports two opaque per-mint identifiers and an expiry
/// INSTANT, for one app, for repeated mints of one app and across apps — and no value is
/// ever minted twice.
#[tokio::test]
async fn every_mint_reports_opaque_identifiers_and_an_expiry_instant() {
    let router = router();
    let rows = [
        MintCase {
            name: "a single token",
            app_name: "mint-one",
            tokens: 1,
        },
        MintCase {
            name: "repeated mints of one app",
            app_name: "mint-many",
            tokens: 4,
        },
        MintCase {
            name: "an app whose name is a long sentence",
            app_name: "mint for the admin ui sign-in flow, repeatedly",
            tokens: 2,
        },
    ];

    // Every minted value of every row, so uniqueness is across apps and not merely within
    // one: a session id derived from a visible counter would repeat here.
    let mut minted_values: BTreeSet<String> = BTreeSet::new();

    for row in &rows {
        let app_id = create_amplify_app(&router, row.app_name).await;
        for index in 1..=row.tokens {
            let case = format!("{} token {index}", row.name);
            let before = SystemTime::now();
            let answer = create_token(&router, &app_id).await;
            let after = SystemTime::now();
            assert_mint(&case, &app_id, &answer, (before, after));
            for member in ["sessionId", "challengeCode"] {
                let value = answer.field(member).to_string();
                assert!(
                    minted_values.insert(value.clone()),
                    "case {case:?}: {member} {value:?} was already minted by an earlier call"
                );
            }
        }
    }

    let expected = rows.iter().map(|row| row.tokens * 2).sum::<usize>();
    assert_eq!(
        minted_values.len(),
        expected,
        "case \"every row\": each mint contributes two fresh values, expected {expected}, got {}",
        minted_values.len()
    );
}

/// The minted `SessionId` is the token's ADDRESS, and it is scoped to the app that issued
/// it: it resolves under that app, reporting the same minted values with no lifetime; it
/// does not resolve under another app Amplify holds; and once Amplify's `DeleteApp` has
/// taken the issuing app away, both the mint and the read of that app are refused as
/// invalid app input while another app's tokens are untouched.
#[tokio::test]
async fn a_minted_session_addresses_its_token_only_under_the_app_that_issued_it() {
    let router = router();
    let issuer = create_amplify_app(&router, "token-issuer").await;
    let bystander = create_amplify_app(&router, "token-bystander").await;

    let before = SystemTime::now();
    let minted = create_token(&router, &issuer).await;
    let after = SystemTime::now();
    assert_mint("the issuing app", &issuer, &minted, (before, after));
    let session_id = minted.field("sessionId").to_string();
    let challenge_code = minted.field("challengeCode").to_string();

    // The address the mint handed out resolves, twice, reporting the same two minted
    // values — and no lifetime, which only the granting call reports.
    for read in 1..=2 {
        let answer = get_token(&router, &issuer, &session_id).await;
        assert_eq!(
            answer.status, 200,
            "case \"read {read} under the issuing app\": GetToken expected 200, got {} {}",
            answer.status, answer.body
        );
        assert_eq!(
            (
                answer.field("appId"),
                answer.field("sessionId"),
                answer.field("challengeCode"),
                answer.field("ttl"),
            ),
            (
                issuer.as_str(),
                session_id.as_str(),
                challenge_code.as_str(),
                READ_PATH_TTL,
            ),
            "case \"read {read} under the issuing app\": the read reports the minted token \
             with no lifetime, got {}",
            answer.body
        );
    }

    // Another app Amplify holds cannot reach it: the app exists, so this is the missing
    // resource it is and not the app-identity refusal.
    let foreign = get_token(&router, &bystander, &session_id).await;
    assert_eq!(
        foreign.status, 404,
        "case \"read under another app\": GetToken expected 404, got {} {}",
        foreign.status, foreign.body
    );
    assert_eq!(
        foreign.code(),
        RESOURCE_NOT_FOUND_EXCEPTION,
        "case \"read under another app\": expected code {RESOURCE_NOT_FOUND_EXCEPTION:?}, got {}",
        foreign.body
    );
    assert!(
        !foreign.field("message").contains(&session_id),
        "case \"read under another app\": the refusal names no identifier from the request, \
         got {}",
        foreign.body
    );

    // Amplify takes the issuing app away. Its id then identifies no app, which is invalid
    // INPUT to every token operation addressing it — before any token lookup.
    let deleted = delete_amplify_app(&router, &issuer).await;
    assert_eq!(
        deleted.status, 200,
        "seeding Amplify DeleteApp expected 200, got {} {}",
        deleted.status, deleted.body
    );
    for (case, answer) in [
        (
            "read on the deleted app",
            get_token(&router, &issuer, &session_id).await,
        ),
        (
            "mint on the deleted app",
            create_token(&router, &issuer).await,
        ),
    ] {
        assert_eq!(
            answer.status, 400,
            "case {case:?}: expected 400, got {} {}",
            answer.status, answer.body
        );
        assert_eq!(
            answer.code(),
            VALIDATION_EXCEPTION,
            "case {case:?}: expected code {VALIDATION_EXCEPTION:?}, got {}",
            answer.body
        );
    }

    // The app that is still there keeps minting, and its mint is its own value.
    let before = SystemTime::now();
    let other = create_token(&router, &bystander).await;
    let after = SystemTime::now();
    assert_mint("the surviving app", &bystander, &other, (before, after));
    assert_ne!(
        other.field("sessionId"),
        session_id,
        "case \"the surviving app\": a later mint never repeats an earlier session id, got {}",
        other.body
    );
}
