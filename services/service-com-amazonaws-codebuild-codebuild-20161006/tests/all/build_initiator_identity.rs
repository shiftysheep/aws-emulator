// SPDX-License-Identifier: CC0-1.0

//! WHO a build reports as the entity that started it, driven end to end over the wire this
//! service speaks (`awsJson1_1`, `POST /` with `X-Amz-Target: CodeBuild_20161006.<Operation>`),
//! with IAM and the token service mounted beside CodeBuild on ONE engine — the way
//! `core/router` assembles them.
//!
//! RULE: `Build$initiator` is "the entity that started the build", NAMED: a call made as a
//! session of a role is recorded as `<role name>/<session name>`, and one made as an IAM user
//! — "if a user started the build, the user's name (for example, `MyUserName`)" — as that
//! user's own name. The value comes from the credential the call was signed with and from
//! nothing in the request body, so no member of a start can ask for one, and it is reported by
//! the operation that STARTED the build and by every later read of it alike.
//!
//! The rows span the class rather than one case: they differ along the KIND of identity the
//! call is made as (a role session, an IAM user, the account's own published credential), along
//! the session name two sessions of ONE role are told apart by, and along the path the user is
//! held under — and the identities are created and assumed through IAM's and the token
//! service's OWN wire paths (`CreateRole`, `PutRolePolicy`, `CreateUser`, `CreateAccessKey`,
//! `AssumeRole`), so the credential a row signs with is one a client could have obtained.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::project_build_lifecycle::{create_project_body, REGION};

/// The `X-Amz-Target` prefix OPERATIONS.md records for this service.
const TARGET_PREFIX: &str = "CodeBuild_20161006";

/// The access key id the account's own calls present: neither IAM nor the token service holds
/// a record of it, so it resolves to the account's own published credential.
const ACCOUNT_KEY: &str = "AKIDEXAMPLE";

/// The project every row starts a build of.
const PROJECT: &str = "initiator-probe";

/// The IAM action a start has to be allowed, as this service publishes it.
const START_BUILD_ACTION: &str = "codebuild:StartBuild";

/// The role the probe project RUNS AS, as the name and the path IAM holds it under — the two
/// halves of the service-role ARN the shared project body states
/// (`arn:aws:iam::<account>:role/service-role/codebuild`).
const SERVICE_ROLE_NAME: &str = "codebuild";
const SERVICE_ROLE_PATH: &str = "/service-role/";

/// This service, IAM and the token service over ONE shared engine.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // Nothing is signed: the `Authorization` header carries only the credential scope, which
    // is where a service reads the Region and the caller's access key id.
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_codebuild_codebuild_20161006::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_sts_awssecuritytokenservicev20110615::EmulatedService::new(engine),
    );
    router
}

/// The ARN of the project `name`, the form this service mints and reports as `Project$arn`.
fn project_arn(name: &str) -> String {
    format!(
        "arn:aws:codebuild:{REGION}:{}:project/{name}",
        engine::EMULATOR_ACCOUNT_ID
    )
}

/// The ARN of the IAM role `name`.
fn role_arn(name: &str) -> String {
    format!("arn:aws:iam::{}:role/{name}", engine::EMULATOR_ACCOUNT_ID)
}

/// A SigV4 credential scope naming `access_key_id` and `signing_name`, in [`REGION`].
fn authorization(access_key_id: &str, signing_name: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential={access_key_id}/20260101/{REGION}/{signing_name}/\
         aws4_request, SignedHeaders=host;x-amz-target, Signature=00"
    )
}

/// One call of this service, presented as signed by `access_key_id`.
async fn call_signed_by(
    router: &MultiServiceRouter,
    access_key_id: &str,
    operation: &str,
    body: &Value,
) -> (u16, Value) {
    let request = ::http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("codebuild.{REGION}.amazonaws.com"))
        .header("authorization", authorization(access_key_id, "codebuild"))
        .header("x-amz-target", format!("{TARGET_PREFIX}.{operation}"))
        .header("content-type", "application/x-amz-json-1.1")
        .body(bytes::Bytes::from(body.to_string()))
        .expect("the harness builds a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload = response.into_body();
    let parsed = if payload.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&payload).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// One value, percent-encoded for the form body an awsQuery call carries.
fn form_encode(value: &str) -> String {
    let mut encoded = String::new();
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                encoded.push(char::from(byte));
            }
            _ => encoded.push_str(&format!("%{byte:02X}")),
        }
    }
    encoded
}

/// One awsQuery call against the service whose signing name is `signing_name`, made by the
/// account's own credential, as its status and raw body.
async fn query(
    router: &MultiServiceRouter,
    signing_name: &str,
    version: &str,
    action: &str,
    parameters: &[(&str, String)],
) -> (u16, String) {
    let mut body = format!("Action={action}&Version={version}");
    for (name, value) in parameters {
        body.push('&');
        body.push_str(name);
        body.push('=');
        body.push_str(&form_encode(value));
    }
    let request = ::http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("{signing_name}.amazonaws.com"))
        .header("authorization", authorization(ACCOUNT_KEY, signing_name))
        .header("content-type", "application/x-www-form-urlencoded")
        .body(bytes::Bytes::from(body))
        .expect("the harness builds a well-formed awsQuery request");
    let response = router.dispatch(request).await;
    (
        response.status().as_u16(),
        String::from_utf8_lossy(response.body()).to_string(),
    )
}

/// The text of the single `<tag>` element an awsQuery response carries.
fn xml_element(body: &str, tag: &str) -> String {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let start = body
        .find(&open)
        .unwrap_or_else(|| panic!("<{tag}> is absent from {body}"));
    let rest = &body[start + open.len()..];
    let end = rest
        .find(&close)
        .unwrap_or_else(|| panic!("<{tag}> is never closed in {body}"));
    rest[..end].to_string()
}

/// An identity-based document allowing [`START_BUILD_ACTION`] on the probe project.
fn start_build_policy() -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Action": START_BUILD_ACTION,
            "Resource": project_arn(PROJECT),
        }],
    })
    .to_string()
}

/// Create the role `name`, trusting the account, with the grant a start needs — and answer the
/// access key id of a session of it, assumed under `session_name` through the token service's
/// own `AssumeRole`.
async fn session_of_a_role(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    session_name: &str,
) -> String {
    let trust = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "AWS": format!("arn:aws:iam::{}:root", engine::EMULATOR_ACCOUNT_ID) },
            "Action": "sts:AssumeRole",
        }],
    })
    .to_string();
    let (status, body) = query(
        router,
        "iam",
        "2010-05-08",
        "CreateRole",
        &[
            ("RoleName", name.to_string()),
            ("AssumeRolePolicyDocument", trust),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateRole {name} answered {status} {body}"
    );
    let (status, body) = query(
        router,
        "iam",
        "2010-05-08",
        "PutRolePolicy",
        &[
            ("RoleName", name.to_string()),
            ("PolicyName", "start-the-build".to_string()),
            ("PolicyDocument", start_build_policy()),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: PutRolePolicy answered {status} {body}"
    );
    let (status, body) = query(
        router,
        "sts",
        "2011-06-15",
        "AssumeRole",
        &[
            ("RoleArn", role_arn(name)),
            ("RoleSessionName", session_name.to_string()),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: AssumeRole answered {status} {body}"
    );
    xml_element(&body, "AccessKeyId")
}

/// Create the IAM user `name` under `path`, with the grant a start needs, and answer the
/// access key id of a long-term key of it — the credential such a user signs with.
async fn long_term_key_of_a_user(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    path: &str,
) -> String {
    let (status, body) = query(
        router,
        "iam",
        "2010-05-08",
        "CreateUser",
        &[
            ("UserName", name.to_string()),
            ("Path", path.to_string()),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateUser {name} answered {status} {body}"
    );
    let (status, body) = query(
        router,
        "iam",
        "2010-05-08",
        "PutUserPolicy",
        &[
            ("UserName", name.to_string()),
            ("PolicyName", "start-the-build".to_string()),
            ("PolicyDocument", start_build_policy()),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: PutUserPolicy answered {status} {body}"
    );
    let (status, body) = query(
        router,
        "iam",
        "2010-05-08",
        "CreateAccessKey",
        &[("UserName", name.to_string())],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateAccessKey answered {status} {body}"
    );
    xml_element(&body, "AccessKeyId")
}

/// WHICH identity one row makes its start as.
enum Identity {
    /// A session of the role named here, assumed under this session name.
    RoleSession { role: &'static str, session: &'static str },
    /// A long-term access key of the IAM user named here, held under this path.
    User { name: &'static str, path: &'static str },
    /// The account's own published credential, which no identity record names.
    AccountCredential,
}

/// RULE: a build names the identity that started it — a role session as
/// `<role>/<session>`, an IAM user as its own name — and the start and every later read of the
/// build report that one value.
#[tokio::test(flavor = "current_thread")]
async fn a_build_names_the_identity_that_started_it() {
    let router = emulator();
    // The role the project RUNS AS: CodeBuild has to be able to assume it before a project
    // naming it is stored at all, so this account holds it with that trust.
    let trust = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "Service": "codebuild.amazonaws.com" },
            "Action": "sts:AssumeRole",
        }],
    })
    .to_string();
    let (status, created) = query(
        &router,
        "iam",
        "2010-05-08",
        "CreateRole",
        &[
            ("RoleName", SERVICE_ROLE_NAME.to_string()),
            ("Path", SERVICE_ROLE_PATH.to_string()),
            ("AssumeRolePolicyDocument", trust),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "setup: CreateRole for the project's service role answered {status} {created}"
    );
    let (status, created) = call_signed_by(
        &router,
        ACCOUNT_KEY,
        "CreateProject",
        &create_project_body(PROJECT, json!({})),
    )
    .await;
    assert_eq!(
        status, 200,
        "setup: CreateProject answered {status} {created}"
    );

    // (case, the identity the start is made as, the initiator the build is recorded under)
    let rows: [(&str, Identity, &str); 5] = [
        (
            "a session of a role",
            Identity::RoleSession {
                role: "nightly-builder",
                session: "probe",
            },
            "nightly-builder/probe",
        ),
        (
            // The SAME role under another session name: the second segment is the session,
            // so two sessions of one role are two initiators.
            "another session of another role",
            Identity::RoleSession {
                role: "release-builder",
                session: "second-session",
            },
            "release-builder/second-session",
        ),
        (
            "an IAM user at the account root",
            Identity::User {
                name: "MyUserName",
                path: "/",
            },
            "MyUserName",
        ),
        (
            // A user IAM holds under a path is named by the name alone, which is the name IAM
            // holds it under.
            "an IAM user held under a path",
            Identity::User {
                name: "ada",
                path: "/engineering/",
            },
            "ada",
        ),
        (
            "the account's own published credential",
            Identity::AccountCredential,
            ::service_common::caller_principal::AMBIENT_USER_NAME,
        ),
    ];

    for (case, identity, expected) in rows {
        let access_key_id = match identity {
            Identity::RoleSession { role, session } => {
                session_of_a_role(&router, case, role, session).await
            }
            Identity::User { name, path } => {
                long_term_key_of_a_user(&router, case, name, path).await
            }
            Identity::AccountCredential => ACCOUNT_KEY.to_string(),
        };
        let (status, started) = call_signed_by(
            &router,
            &access_key_id,
            "StartBuild",
            &json!({ "projectName": PROJECT }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: StartBuild answered {status} {started}"
        );
        let reported = started["build"]["initiator"].as_str();
        assert_eq!(
            reported,
            Some(expected),
            "case {case:?}: expected the build to name its starter {expected:?}, got {started}"
        );

        // The same value is what the build HOLDS: read it back through the service's own
        // reader, by the id the start reported.
        let id = started["build"]["id"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the start reported no build id: {started}"));
        let (status, read) = call_signed_by(
            &router,
            ACCOUNT_KEY,
            "BatchGetBuilds",
            &json!({ "ids": [id] }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: BatchGetBuilds answered {status} {read}"
        );
        let held = read["builds"][0]["initiator"].as_str();
        assert_eq!(
            held,
            Some(expected),
            "case {case:?}: expected the stored build to name {expected:?}, got {read}"
        );
    }
}
