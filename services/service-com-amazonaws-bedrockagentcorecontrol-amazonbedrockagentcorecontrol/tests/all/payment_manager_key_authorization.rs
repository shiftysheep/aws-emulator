// SPDX-License-Identifier: CC0-1.0

//! WHO may have this control plane use a CUSTOMER MANAGED key, and which key a resource
//! already configured with one runs under, driven end to end over the wire path with AWS KMS
//! mounted beside the control plane.
//!
//! THE RULES UNDER TEST:
//!
//! * Before a resource is written under a customer managed key, every identity this service
//!   would use that key AS has to be permitted the KMS operations the write performs by ALL
//!   the authorities in force on the key — its own policy, the grants on it, and that
//!   identity's own identity-based policies — and a request any of them withholds is refused
//!   with nothing written. Two identities are judged: the CALLER on whose behalf the data key
//!   is drawn, and the EXECUTION ROLE a resource names to run as, whose own permissions are a
//!   property of the resource being written rather than of the request, so the two are
//!   refused in their own classes with their own sentences.
//! * The key a payment manager's material is wrapped under is fixed at the create: an update
//!   naming ANOTHER key is refused and the manager keeps the key it was created with, while
//!   one re-stating the key it already runs under asks for no change and is accepted.
//!
//! The key, its policy and the grants on it live in the KMS store of the SAME shared engine —
//! the store that service's own handlers write — so the authorities under test are the ones
//! `kms:CreateKey` and `kms:PutKeyPolicy` put in force; the role, its inline policy and the
//! assumed-role session live in the IAM and STS stores of that same engine, as
//! `tests/all/mutation_authorization.rs` seeds them, so the documents judged are the ones
//! `iam:PutRolePolicy` stores and the principal a refusal names is the one the session speaks
//! for.
//!
//! The tables span what the rules generalise over: which KMS actions the identity's policy
//! grants (none at all, one of the two the write needs, both, the whole namespace), WHICH
//! identity carries them (the caller, the manager's execution role), and which key an update
//! names (none, the configured one, another one).

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol::EmulatedService;
use service_com_amazonaws_iam_awsidentitymanagementv20100508::ops::types::Role;
use service_com_amazonaws_iam_awsidentitymanagementv20100508::state as iam;
use service_com_amazonaws_sts_awssecuritytokenservicev20110615::state as sts;

/// The Region every request in this suite is signed for.
const REGION: &str = "us-east-1";

/// The account's own published credential, which no identity policy governs.
const AMBIENT_KEY_ID: &str = "AKIDEXAMPLE";

/// The assumed-role session the caller rows sign with, the role it is assumed from and the
/// session's own name.
const CALLER_SESSION_KEY_ID: &str = "ASIAEXAMPLEKEYEDCALLER";
const CALLER_ROLE: &str = "agentcore-keyed-caller";
const CALLER_SESSION: &str = "keyed-caller-session";

/// The execution role a payment manager of this suite runs as — an IAM role of this account,
/// so its own documents are ones this emulator can read.
const EXECUTION_ROLE: &str = "agentcore-payments-execution";

/// The name of the inline policy the rows put in force.
const POLICY_NAME: &str = "inline";

/// How long a seeded session lasts: an hour, STS's own default.
const SESSION_SECONDS: i32 = 3_600;

/// How long a wait for a clock-owed transition may take before the test gives up. Far longer
/// than the span the service gives one, so a loaded host cannot fail a row; every wait below
/// waits for the CONDITION, never for a span to pass.
const POLL_DEADLINE: Duration = Duration::from_secs(60);

/// How often such a wait looks again.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// `PaymentManagerStatus`'s settled member (`smithy_query(query="shape",
/// shape="PaymentManagerStatus")`).
const MANAGER_STATUS_READY: &str = "READY";

/// Every `DatasetSchemaType` value this suite needs (`smithy_query(query="shape",
/// shape="DatasetSchemaType")`).
const SCHEMA_TYPE: &str = "AGENTCORE_EVALUATION_PREDEFINED_V1";

/// One answer: the HTTP status and the parsed body.
struct Answer {
    status: u16,
    body: Value,
}

impl Answer {
    /// One top-level string member of the body, empty when it carries none.
    fn text(&self, member: &str) -> String {
        self.body[member].as_str().unwrap_or_default().to_string()
    }
}

/// This service and AWS KMS over one shared engine, the shape `core/router/src/lib.rs` mounts
/// them in, with the IAM and STS stores of that same engine seeded directly.
struct Emulator {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        router.register_service(service_com_amazonaws_kms_trentservice::EmulatedService::new(
            Arc::clone(&engine),
        ));
        Self { router, engine }
    }

    /// One `restJson1` request of this service, signed with `access_key_id` for [`REGION`].
    async fn call_as(
        &self,
        access_key_id: &str,
        method: &str,
        uri: &str,
        body: Option<&Value>,
    ) -> Answer {
        let payload = body.map_or_else(Bytes::new, |value| {
            Bytes::from(serde_json::to_vec(value).expect("the request body serializes"))
        });
        let mut request = http::Request::builder()
            .method(method)
            .uri(uri)
            .header("authorization", authorization(access_key_id, "bedrock-agentcore"))
            .header("host", "bedrock-agentcore-control.us-east-1.amazonaws.com");
        if body.is_some() {
            request = request.header("content-type", "application/json");
        }
        let response = self
            .router
            .dispatch(request.body(payload).expect("a well-formed request"))
            .await;
        Answer {
            status: response.status().as_u16(),
            body: parsed(response.body()),
        }
    }

    /// One `restJson1` request of this service, signed with the account's own credential.
    async fn call(&self, method: &str, uri: &str, body: Option<&Value>) -> Answer {
        self.call_as(AMBIENT_KEY_ID, method, uri, body).await
    }

    /// One awsJson1_1 call to the emulator's own KMS, signed with the account's credential.
    async fn kms(&self, operation: &str, body: &Value) -> Answer {
        let request = http::Request::builder()
            .method("POST")
            .uri("/")
            .header("authorization", authorization(AMBIENT_KEY_ID, "kms"))
            .header("host", "kms.us-east-1.amazonaws.com")
            .header("content-type", "application/x-amz-json-1.1")
            .header("x-amz-target", format!("TrentService.{operation}"))
            .body(Bytes::from(
                serde_json::to_vec(body).expect("the request body serializes"),
            ))
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        Answer {
            status: response.status().as_u16(),
            body: parsed(response.body()),
        }
    }

    /// Create one customer managed key whose policy delegates to this account, and answer its
    /// ARN — the default a key created with no policy of its own carries, which is what leaves
    /// the decision to each principal's own identity-based documents.
    async fn created_key(&self, case: &str) -> String {
        let created = self
            .kms(
                "CreateKey",
                &json!({"Policy": account_key_policy(), "BypassPolicyLockoutSafetyCheck": true}),
            )
            .await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: KMS must create the key, got {} ({})",
            created.status, created.body
        );
        created.body["KeyMetadata"]["Arn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the created key reports an ARN"))
            .to_string()
    }

    /// Record the IAM role `name`, as `iam:CreateRole` records it.
    fn given_role(&self, name: &str) {
        let role_arn = role_arn(name);
        let iam_store = iam::service_state(&*self.engine).expect("the IAM store");
        iam_store.lock().roles.insert(
            iam::name_key(name),
            Role {
                path: "/".to_string(),
                role_name: name.to_string(),
                role_id: sts::role_id(&role_arn),
                arn: role_arn,
                create_date: ::aws_smithy_types::DateTime::from_secs(0),
                assume_role_policy_document: None,
                description: None,
                max_session_duration: None,
                max_signin_session_duration: None,
                permissions_boundary: None,
                tags: None,
                role_last_used: None,
                source_role_template: None,
            },
        );
    }

    /// Record the assumed-role session `access_key_id` speaks for, as `sts:AssumeRole` records
    /// it, and answer the principal ARN a refusal of its calls names.
    fn given_session(&self, role: &str, session_name: &str, access_key_id: &str) -> String {
        self.given_role(role);
        let role_arn = role_arn(role);
        let principal = session_arn(role, session_name);
        let vend = sts::NewSession {
            role_arn: Some(role_arn.clone()),
            ..sts::NewSession::new(
                sts::Identity {
                    user_id: sts::role_id(&role_arn),
                    account: ::engine::emulator_account_id().to_string(),
                    arn: principal.clone(),
                },
                sts::SessionKind::AssumedRole,
                SESSION_SECONDS,
            )
        };
        let store = sts::service_state(&*self.engine).expect("the STS store");
        store
            .lock()
            .insert(vend.into_session(access_key_id, SystemTime::now()))
            .expect("the session is recorded");
        principal
    }

    /// Put `document` in force as the role's inline policy, replacing whatever it carried —
    /// what `iam:PutRolePolicy` does. `None` takes every policy off it.
    fn given_role_policy(&self, role: &str, document: Option<&str>) {
        let store = iam::service_state(&*self.engine).expect("the IAM store");
        let mut store = store.lock();
        let key = iam::name_key(role);
        store.role_inline_policies.remove(&key);
        if let Some(document) = document {
            store.role_inline_policies.insert(
                key,
                BTreeMap::from([(
                    iam::name_key(POLICY_NAME),
                    iam::InlinePolicy {
                        policy_name: POLICY_NAME.to_string(),
                        policy_document: document.to_string(),
                    },
                )]),
            );
        }
    }

    /// `CreatePaymentManager`: `POST /payments/managers`.
    async fn create_manager(&self, name: &str, kms_key_arn: Option<&str>) -> Answer {
        let mut body = json!({
            "name": name,
            "authorizerType": "AWS_IAM",
            "roleArn": role_arn(EXECUTION_ROLE),
        });
        if let Some(kms_key_arn) = kms_key_arn {
            body["kmsKeyArn"] = json!(kms_key_arn);
        }
        self.call("POST", "/payments/managers", Some(&body)).await
    }

    /// `GetPaymentManager`: `GET /payments/managers/{paymentManagerId}`.
    async fn get_manager(&self, payment_manager_id: &str) -> Answer {
        self.call(
            "GET",
            &format!("/payments/managers/{payment_manager_id}"),
            None,
        )
        .await
    }

    /// `UpdatePaymentManager`: `PATCH /payments/managers/{paymentManagerId}`.
    async fn update_manager(&self, payment_manager_id: &str, body: &Value) -> Answer {
        self.call(
            "PATCH",
            &format!("/payments/managers/{payment_manager_id}"),
            Some(body),
        )
        .await
    }

    /// Read the manager again until it reports `wanted`, or the generous [`POLL_DEADLINE`]
    /// passes: the transition is owed by the clock, so this waits for the CONDITION rather
    /// than for a span.
    async fn wait_until_manager_status(&self, case: &str, id: &str, wanted: &str) -> Answer {
        let deadline = std::time::Instant::now() + POLL_DEADLINE;
        loop {
            let read = self.get_manager(id).await;
            if read.text("status") == wanted {
                return read;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "case {case:?}: the manager never reported {wanted}, got {} ({})",
                read.status,
                read.body
            );
            tokio::time::sleep(POLL_INTERVAL).await;
        }
    }
}

/// A SigV4 `Authorization` header signed with `access_key_id` for `signing_name` in
/// [`REGION`]. The credential scope routes the request, names its Region and names the
/// identity it speaks for; the signature itself is not checked here.
fn authorization(access_key_id: &str, signing_name: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential={access_key_id}/20260101/{REGION}/{signing_name}/\
         aws4_request, SignedHeaders=host, Signature=abc"
    )
}

/// The ARN the account holds the role under.
fn role_arn(role: &str) -> String {
    format!(
        "arn:aws:iam::{}:role/{role}",
        ::engine::emulator_account_id()
    )
}

/// The principal ARN a session of `role` named `session` speaks for.
fn session_arn(role: &str, session: &str) -> String {
    format!(
        "arn:aws:sts::{}:assumed-role/{role}/{session}",
        ::engine::emulator_account_id()
    )
}

/// The key policy every key here carries: the account's own root governs it, which is what a
/// key created with the default policy says and what delegates the decision to each
/// principal's own identity-based documents.
fn account_key_policy() -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Sid": "EnableIAMUserPermissions",
            "Effect": "Allow",
            "Principal": {"AWS": format!("arn:aws:iam::{}:root", ::engine::emulator_account_id())},
            "Action": "kms:*",
            "Resource": "*",
        }],
    })
    .to_string()
}

/// An identity-based policy allowing `actions` on every resource, beside the whole of this
/// control plane's own namespace — a caller is decided by this endpoint's authorization gate
/// before its request reaches a handler, so a row about the KEY says nothing about the API.
fn identity_policy(actions: &[&str]) -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [
            {"Effect": "Allow", "Action": "bedrock-agentcore:*", "Resource": "*"},
            {"Effect": "Allow", "Action": actions, "Resource": "*"},
        ],
    })
    .to_string()
}

/// The parsed body of one answer.
fn parsed(body: &[u8]) -> Value {
    if body.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(body).unwrap_or(Value::Null)
    }
}

/// The modelled error code an answer carries, from the `restJson1` discriminator.
fn error_code(body: &Value) -> String {
    body["__type"]
        .as_str()
        .unwrap_or_default()
        .rsplit(['#', '/'])
        .next()
        .unwrap_or_default()
        .to_string()
}

/// RULE: a payment manager is written under a key only where the EXECUTION ROLE it would run
/// as is permitted both the draw and the unwrap of the data keys its material is wrapped
/// under; a role whose own policy grants less is refused the create in the operation's
/// validation class, naming the member that carries the role and the key its policy has to
/// grant on, and nothing is created.
///
/// The rows differ along what the rule generalises over: how much of what the write needs the
/// role's own policy grants — nothing at all, each of the two actions alone, both, and the
/// whole key-service namespace.
#[tokio::test]
async fn a_payment_manager_needs_its_execution_role_to_be_granted_the_key() {
    let emulator = Emulator::new();
    emulator.given_role(EXECUTION_ROLE);
    let key_arn = emulator.created_key("the manager's key").await;
    let expected = format!(
        "The roleArn does not have kms:GenerateDataKey/kms:Decrypt permission on the KMS key. \
         Ensure the role's policy grants these actions on {key_arn}"
    );

    // (case, the actions the role's own policy grants, whether the create is accepted)
    let rows: [(&str, Option<Vec<&str>>, bool); 5] = [
        ("no policy on the role at all", None, false),
        (
            "the unwrap alone",
            Some(vec!["kms:Decrypt"]),
            false,
        ),
        (
            "the draw alone",
            Some(vec!["kms:GenerateDataKey"]),
            false,
        ),
        (
            "both operations the write performs",
            Some(vec!["kms:GenerateDataKey", "kms:Decrypt"]),
            true,
        ),
        ("the whole key-service namespace", Some(vec!["kms:*"]), true),
    ];

    for (index, (case, granted, accepted)) in rows.into_iter().enumerate() {
        emulator.given_role_policy(
            EXECUTION_ROLE,
            granted
                .map(|actions| identity_policy(&actions))
                .as_deref(),
        );
        let created = emulator
            .create_manager(&format!("keyedManager{index}"), Some(&key_arn))
            .await;
        if accepted {
            assert_eq!(
                created.status, 202,
                "case {case:?}: expected the manager to be created, got {} ({})",
                created.status, created.body
            );
            assert_eq!(
                created.text("kmsKeyArn"),
                key_arn,
                "case {case:?}: the created manager runs under the key it was given, got {}",
                created.body
            );
            continue;
        }
        assert_eq!(
            (created.status, error_code(&created.body).as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected the create to be refused, got {} ({})",
            created.status,
            created.body
        );
        assert_eq!(
            created.text("message"),
            expected,
            "case {case:?}: expected the sentence naming the role and the key, got {}",
            created.body
        );
        // Nothing was written for a refused create: the account holds no manager of that
        // name, which a listing of the family is the record of.
        let listed = emulator
            .call("POST", "/payments/managers-list", Some(&json!({})))
            .await;
        let names: Vec<String> = listed.body["paymentManagers"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .map(|row| row["name"].as_str().unwrap_or_default().to_string())
            .collect();
        assert!(
            !names.contains(&format!("keyedManager{index}")),
            "case {case:?}: a refused create leaves nothing behind, got {names:?}"
        );
    }
}

/// RULE: a resource is written under a key only where the CALLER on whose behalf this service
/// draws the data key is permitted that draw by every authority in force on the key — its own
/// policy and the caller's own identity-based documents together — and a caller holding less
/// is refused the modelled access denial naming the key, the principal and the action it was
/// not authorized to perform; granting the action makes the identical call succeed, and the
/// resource it then writes reads back.
///
/// The rows differ along what the rule generalises over: which of the key-service actions the
/// caller's own policy grants — the read of the key and the unwrap but not the draw, the draw
/// alone, and the whole namespace.
#[tokio::test]
async fn a_dataset_needs_the_caller_to_be_granted_the_data_key_draw() {
    let emulator = Emulator::new();
    let principal =
        emulator.given_session(CALLER_ROLE, CALLER_SESSION, CALLER_SESSION_KEY_ID);
    let key_arn = emulator.created_key("the dataset's key").await;
    let denied = format!(
        "The caller does not have permission to use the KMS key: {key_arn}. User: {principal} is \
         not authorized to perform: kms:GenerateDataKey on resource: {key_arn} because no \
         identity-based policy allows the kms:GenerateDataKey action"
    );

    // (case, the key-service actions the caller's own policy grants, whether the create is
    //  accepted)
    let rows: [(&str, Vec<&str>, bool); 3] = [
        (
            "the read and the unwrap, but not the draw",
            vec!["kms:Decrypt", "kms:DescribeKey"],
            false,
        ),
        (
            "the draw the create performs",
            vec!["kms:GenerateDataKey"],
            true,
        ),
        ("the whole key-service namespace", vec!["kms:*"], true),
    ];

    for (index, (case, granted, accepted)) in rows.into_iter().enumerate() {
        emulator.given_role_policy(CALLER_ROLE, Some(&identity_policy(&granted)));
        let name = format!("keyedDataset{index}");
        let created = emulator
            .call_as(
                CALLER_SESSION_KEY_ID,
                "POST",
                "/datasets",
                Some(&json!({
                    "datasetName": name,
                    "schemaType": SCHEMA_TYPE,
                    "kmsKeyArn": key_arn,
                    "source": {"inlineExamples": {"examples": [{
                        "scenario_id": "scenario-0",
                        "turns": [{"role": "user", "content": "turn 0"}],
                        "input": "turn 0",
                    }]}},
                })),
            )
            .await;
        if !accepted {
            assert_eq!(
                (created.status, error_code(&created.body).as_str()),
                (403, "AccessDeniedException"),
                "case {case:?}: expected the create to be refused, got {} ({})",
                created.status,
                created.body
            );
            assert_eq!(
                created.text("message"),
                denied,
                "case {case:?}: expected the sentence naming the key, the principal and the \
                 action, got {}",
                created.body
            );
            continue;
        }
        assert_eq!(
            created.status, 202,
            "case {case:?}: expected the dataset to be created, got {} ({})",
            created.status, created.body
        );
        // The create is proved by reading the dataset back through the service's own read:
        // the key it was written under is the one the caller named.
        let dataset_id = created.text("datasetId");
        let read = emulator
            .call_as(
                CALLER_SESSION_KEY_ID,
                "GET",
                &format!("/datasets/{dataset_id}"),
                None,
            )
            .await;
        assert_eq!(
            (read.status, read.text("kmsKeyArn").as_str()),
            (200, key_arn.as_str()),
            "case {case:?}: expected the stored dataset to read back under its key, got {} ({})",
            read.status,
            read.body
        );
    }
}

/// RULE: the key a payment manager's material is wrapped under is fixed at the create. An
/// update naming another key is refused with the sentence AWS words for it, the manager keeps
/// the key it was created with and stays exactly as it was; an update naming the SAME key, and
/// one naming no key at all, change nothing about the key and are accepted.
///
/// The rows differ along what the rule generalises over: which key the update names — none,
/// the configured one, another key of this account — and they are driven against ONE manager
/// in turn, so each row also proves the refused ones left the manager usable.
#[tokio::test]
async fn a_payment_managers_key_cannot_be_changed_once_it_is_configured() {
    let emulator = Emulator::new();
    emulator.given_role(EXECUTION_ROLE);
    emulator.given_role_policy(EXECUTION_ROLE, Some(&identity_policy(&["kms:*"])));
    let key_arn = emulator.created_key("the key the manager is created with").await;
    let other_key_arn = emulator.created_key("another key of this account").await;
    let created = emulator
        .create_manager("immutableKeyManager", Some(&key_arn))
        .await;
    assert_eq!(
        created.status, 202,
        "the manager must be created under its key, got {} ({})",
        created.status, created.body
    );
    let id = created.text("paymentManagerId");
    let expected = "Changing kmsKeyArn is not supported. Once a KMS key is configured on a \
                    payment manager, it cannot be changed. To use a different key, delete and \
                    recreate the payment manager.";

    // (case, the kmsKeyArn the update names, whether it is accepted)
    let rows: [(&str, Option<&str>, bool); 4] = [
        ("no kmsKeyArn at all", None, true),
        ("the key the manager already runs under", Some(&key_arn), true),
        ("another key of this account", Some(&other_key_arn), false),
        (
            "another key, asked again after the refusal",
            Some(&other_key_arn),
            false,
        ),
    ];

    for (case, named, accepted) in rows {
        emulator
            .wait_until_manager_status(case, &id, MANAGER_STATUS_READY)
            .await;
        let mut body = json!({"description": format!("as of {case}")});
        if let Some(named) = named {
            body["kmsKeyArn"] = json!(named);
        }
        let updated = emulator.update_manager(&id, &body).await;
        if accepted {
            assert_eq!(
                updated.status, 202,
                "case {case:?}: expected the update to be accepted, got {} ({})",
                updated.status, updated.body
            );
        } else {
            assert_eq!(
                (updated.status, error_code(&updated.body).as_str()),
                (400, "ValidationException"),
                "case {case:?}: expected the update to be refused, got {} ({})",
                updated.status,
                updated.body
            );
            assert_eq!(
                updated.text("message"),
                expected,
                "case {case:?}: expected the sentence AWS words for an immutable key, got {}",
                updated.body
            );
        }
        // Whatever the row asked, the manager runs under the key it was created with.
        let read = emulator.get_manager(&id).await;
        assert_eq!(
            (read.status, read.text("kmsKeyArn").as_str()),
            (200, key_arn.as_str()),
            "case {case:?}: expected the manager to keep its own key, got {} ({})",
            read.status,
            read.body
        );
    }
}
