// SPDX-License-Identifier: CC0-1.0

//! The gate as a CLIENT meets it: agent calls served over the router this service mounts in
//! production, signed with the credential of an assumed-role session.
//!
//! RULE: a profiling group's resource-based policy authorizes the agent actions it grants on
//! THAT group alone, so a session a group's policy names may post to it and may not post to
//! another group — the second call is refused `AccessDeniedException` at HTTP 403, naming the
//! session that signed, the action it asked for and the ARN of the group it addressed, and it
//! records nothing against that group; once that group grants the same session, the identical
//! call is served.
//!
//! The rows span the group (granted, ungranted, then granted), the action (both the ones the
//! action group grants), and the credential (a session, and the account's own published
//! credential, which no policy bounds).

use ::std::sync::Arc;
use ::std::time::SystemTime;

use ::service_com_amazonaws_sts_awssecuritytokenservicev20110615::state as sts_store;

/// The Region every request below is signed for; the groups and the session carry it.
const REGION: &str = "us-east-1";

/// The access key id of the session under test, and the one the setup calls present — a key
/// no session was minted for, which is the account's own published credential.
const SESSION_KEY: &str = "ASIAAGENTSESSION0001";
const ACCOUNT_KEY: &str = "AKIDTEST";

/// The role that session speaks for, and the name it was assumed under.
const ROLE: &str = "profiler-agent";
const SESSION_NAME: &str = "poster";

/// The groups: the one the grant is made on, and the one it is not.
const GRANTED_GROUP: &str = "team-a";
const UNGRANTED_GROUP: &str = "team-b";

/// The profiling data every post below submits: the smallest document that is a profile —
/// one stating the start of the period it covers.
const PROFILE: &str = r#"{"start":1600000000000}"#;

/// The media type that profile is submitted under, one of the two
/// `PostAgentProfile$contentType` names.
const JSON: &str = "application/json";

/// The wire code and status AWS refuses a call the policies in force do not authorize with.
const ACCESS_DENIED: &str = "AccessDeniedException";
const ACCESS_DENIED_STATUS: u16 = 403;

/// How long the session under test lasts: the modelled minimum of
/// `AssumeRole$DurationSeconds` (`range 900..43200`), which is long enough that nothing here
/// depends on how fast the host runs.
const SESSION_SECONDS: i32 = 900;

/// The ARN `sts:AssumeRole` reports for the session under test, which is the principal a
/// refusal of its calls names and the principal the grants below are made to.
fn session_arn() -> String {
    format!(
        "arn:aws:sts::{}:assumed-role/{ROLE}/{SESSION_NAME}",
        ::engine::emulator_account_id()
    )
}

/// A signed-looking `Authorization` header presenting `access_key_id`, scoped to this
/// service, so the router resolves the service by its SigV4 scope the way an SDK request
/// does. Signature verification is off in this harness, so the signature is never checked.
fn authorization(access_key_id: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential={access_key_id}/20260101/{REGION}/codeguru-profiler/\
         aws4_request, SignedHeaders=host, Signature=0000"
    )
}

/// What one call answered: the status, the wire error code and the parsed body.
struct Served {
    status: u16,
    code: String,
    body: ::serde_json::Value,
}

impl Served {
    /// The `message` the answer carries, or the empty string.
    fn message(&self) -> &str {
        self.body["message"].as_str().unwrap_or_default()
    }
}

/// The emulator, assembled the way the router assembles it: one shared engine behind the
/// mounted service, with the session under test recorded where every service resolves a
/// temporary credential's principal from.
fn mounted() -> ::smithy_server_runtime::MultiServiceRouter {
    let engine: Arc<::engine::InMemoryEngine> = Arc::new(::engine::InMemoryEngine::new());
    let mut router = ::smithy_server_runtime::MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(crate::EmulatedService::new(Arc::clone(&engine)));
    let identity = sts_store::Identity {
        user_id: format!("AROAEXAMPLEAGENTROLE:{SESSION_NAME}"),
        account: ::engine::emulator_account_id().to_string(),
        arn: session_arn(),
    };
    let session = sts_store::NewSession::new(
        identity,
        sts_store::SessionKind::AssumedRole,
        SESSION_SECONDS,
    )
    .into_session(SESSION_KEY, SystemTime::now());
    sts_store::service_state(&*engine)
        .expect("the shared engine carries the token service's session registry")
        .lock()
        .insert(session)
        .expect("room for one session");
    router
}

/// One call of this service's REST surface, signed with `access_key_id`.
async fn send(
    router: &::smithy_server_runtime::MultiServiceRouter,
    access_key_id: &str,
    method: &str,
    uri: &str,
    body: &str,
) -> Served {
    let request = ::http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", "codeguru-profiler.us-east-1.amazonaws.com")
        .header("authorization", authorization(access_key_id))
        .header("content-type", JSON)
        .body(::bytes::Bytes::from(body.to_string()))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let header_code = response
        .headers()
        .get("x-amzn-errortype")
        .and_then(|value| value.to_str().ok())
        .map(ToString::to_string);
    let raw = response.into_body().to_vec();
    let body: ::serde_json::Value = if raw.is_empty() {
        ::serde_json::Value::Null
    } else {
        ::serde_json::from_slice(&raw).unwrap_or(::serde_json::Value::Null)
    };
    let code = header_code
        .or_else(|| {
            body.get("__type")
                .and_then(::serde_json::Value::as_str)
                .map(ToString::to_string)
        })
        .unwrap_or_default();
    Served {
        status,
        // An error code can arrive namespaced (`com.amazonaws…#Shape`); a client reads the
        // shape name out of it.
        code: code.split('#').next_back().unwrap_or_default().to_string(),
        body,
    }
}

/// Create the profiling group `name`, as the account's own credential.
async fn create_group(router: &::smithy_server_runtime::MultiServiceRouter, name: &str) {
    let created = send(
        router,
        ACCOUNT_KEY,
        "POST",
        &format!("/profilingGroups?clientToken=token-{name}"),
        &::serde_json::json!({ "profilingGroupName": name }).to_string(),
    )
    .await;
    assert_eq!(
        created.status, 201,
        "setup: CreateProfilingGroup({name}) must succeed, got {} with {:?}",
        created.status, created.body
    );
}

/// Grant the agent action group on `name` to `principal`, as the account's own credential.
async fn grant(router: &::smithy_server_runtime::MultiServiceRouter, name: &str, principal: &str) {
    let written = send(
        router,
        ACCOUNT_KEY,
        "PUT",
        &format!(
            "/profilingGroups/{name}/policy/{}",
            crate::state::ACTION_GROUP_AGENT_PERMISSIONS
        ),
        &::serde_json::json!({ "principals": [principal] }).to_string(),
    )
    .await;
    assert_eq!(
        written.status, 200,
        "setup: PutPermission({name}) must succeed, got {} with {:?}",
        written.status, written.body
    );
}

/// What `DescribeProfilingGroup` reports for `name`'s
/// `profilingStatus.latestAgentProfileReportedAt`, read as the account's own credential.
async fn latest_profile_reported_at(
    router: &::smithy_server_runtime::MultiServiceRouter,
    name: &str,
) -> ::serde_json::Value {
    let described = send(
        router,
        ACCOUNT_KEY,
        "GET",
        &format!("/profilingGroups/{name}"),
        "",
    )
    .await;
    assert_eq!(
        described.status, 200,
        "setup: DescribeProfilingGroup({name}) must succeed, got {} with {:?}",
        described.status, described.body
    );
    // `profilingGroup` is this operation's `@httpPayload`, so the body IS the group's
    // description document.
    described.body["profilingStatus"]["latestAgentProfileReportedAt"].clone()
}

/// Post [`PROFILE`] to `name` as `access_key_id`.
async fn post_profile(
    router: &::smithy_server_runtime::MultiServiceRouter,
    access_key_id: &str,
    name: &str,
) -> Served {
    send(
        router,
        access_key_id,
        "POST",
        &format!("/profilingGroups/{name}/agentProfile"),
        PROFILE,
    )
    .await
}

/// AWS's refusal of a call no document in force authorizes, for the session under test.
fn not_authorized(operation: &str, group: &str) -> String {
    let action = format!("{}:{operation}", crate::state::ARN_NAMESPACE);
    let resource = crate::state::profiling_group_arn(REGION, group);
    format!(
        "User: {} is not authorized to perform: {action} on resource: {resource} because no \
         identity-based policy allows the {action} action",
        session_arn()
    )
}

/// RULE: the grant on one group decides calls to THAT group and refuses calls to another,
/// which record nothing — until that group grants the session too.
#[tokio::test]
async fn a_grant_on_one_group_does_not_authorize_an_agent_call_on_another() {
    let router = mounted();
    create_group(&router, GRANTED_GROUP).await;
    create_group(&router, UNGRANTED_GROUP).await;
    grant(&router, GRANTED_GROUP, &session_arn()).await;

    // The control: the group the grant was made on serves the session's post.
    let granted = post_profile(&router, SESSION_KEY, GRANTED_GROUP).await;
    assert_eq!(
        granted.status, 204,
        "case the granted group: expected the modelled 204, got {} with {:?}",
        granted.status, granted.body
    );
    assert!(
        !latest_profile_reported_at(&router, GRANTED_GROUP)
            .await
            .is_null(),
        "case the granted group: an accepted post records \
         profilingStatus.latestAgentProfileReportedAt, which reads back absent"
    );

    // The same session, the same submission, another group: nothing authorizes it.
    for (operation, uri, body) in [
        (
            "PostAgentProfile",
            format!("/profilingGroups/{UNGRANTED_GROUP}/agentProfile"),
            PROFILE,
        ),
        (
            "ConfigureAgent",
            format!("/profilingGroups/{UNGRANTED_GROUP}/configureAgent"),
            "{}",
        ),
    ] {
        let refused = send(&router, SESSION_KEY, "POST", &uri, body).await;
        assert_eq!(
            (refused.status, refused.code.as_str()),
            (ACCESS_DENIED_STATUS, ACCESS_DENIED),
            "case {operation} on the ungranted group: expected HTTP {ACCESS_DENIED_STATUS} \
             {ACCESS_DENIED}, got {} {:?} with {:?}",
            refused.status,
            refused.code,
            refused.body
        );
        assert_eq!(
            refused.message(),
            not_authorized(operation, UNGRANTED_GROUP),
            "case {operation} on the ungranted group: expected AWS's refusal sentence, got {:?}",
            refused.message()
        );
    }
    assert!(
        latest_profile_reported_at(&router, UNGRANTED_GROUP)
            .await
            .is_null(),
        "case the ungranted group: a refused post records nothing, so \
         profilingStatus.latestAgentProfileReportedAt must stay absent"
    );

    // Once that group grants the session, the identical call is served.
    grant(&router, UNGRANTED_GROUP, &session_arn()).await;
    let served = post_profile(&router, SESSION_KEY, UNGRANTED_GROUP).await;
    assert_eq!(
        served.status, 204,
        "case the group once it grants the session: expected the modelled 204, got {} with {:?}",
        served.status, served.body
    );
    assert!(
        !latest_profile_reported_at(&router, UNGRANTED_GROUP)
            .await
            .is_null(),
        "case the group once it grants the session: the accepted post must record \
         profilingStatus.latestAgentProfileReportedAt"
    );
}

/// RULE: the account's own published credential holds no IAM policy at all, so this gate does
/// not bound it — an agent call it signs is served whether or not the group carries a policy.
#[tokio::test]
async fn the_accounts_own_credential_is_not_bounded_by_a_groups_policy() {
    let router = mounted();
    create_group(&router, GRANTED_GROUP).await;
    create_group(&router, UNGRANTED_GROUP).await;
    // One group carries a policy naming somebody else, the other carries none at all.
    grant(&router, GRANTED_GROUP, &session_arn()).await;
    for (case, group) in [
        (
            "a group whose policy names another principal",
            GRANTED_GROUP,
        ),
        ("a group carrying no policy at all", UNGRANTED_GROUP),
    ] {
        let served = post_profile(&router, ACCOUNT_KEY, group).await;
        assert_eq!(
            served.status, 204,
            "case {case:?}: expected the modelled 204, got {} with {:?}",
            served.status, served.body
        );
    }
}
