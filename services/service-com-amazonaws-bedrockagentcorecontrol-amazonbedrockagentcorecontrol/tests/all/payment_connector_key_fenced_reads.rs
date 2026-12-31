// SPDX-License-Identifier: CC0-1.0

//! What a READ of a payment connector reports while the payment manager's own customer
//! managed key fences the manager's execution role out of it, driven end to end over the
//! wire path with AWS KMS mounted beside the control plane.
//!
//! THE RULE UNDER TEST: a connector's name and description are held under the manager's key,
//! so serving either back needs `kms:Decrypt` on that key for the manager's execution role,
//! under the encryption context the payments plane passes the manager's own ARN in
//! (`kms:EncryptionContext:aws:payments-manager:arn`). While the KEY's own policy
//! explicitly DENIES that use, every read of the connector reports the fixed mask
//! `[UNAVAILABLE]` in place of each of those members and keeps every member it needs no
//! decryption for
//! — the row is still listed, still reports `READY`, and still carries its id, type,
//! provision mode and last-written instant. A policy that denies something else (another
//! action, another principal, the same action scoped to another manager's context), and a
//! manager carrying no customer managed key at all, withhold nothing. Nothing about the
//! connector is CHANGED by any of this: rewriting the policy back serves the real name
//! again, and a deletion — which needs no decryption — is accepted under the denied key
//! exactly as it is under a usable one, after which the connector is reported missing in
//! this plane's two not-found sentences and the manager is still listed `READY`.
//!
//! The rows span what the rule generalises over: which principal the deny names (the
//! execution role itself, the account the role belongs to, another role), which action it
//! names (`kms:Decrypt`, the wildcard that covers it, an action that is not it), whether
//! it is conditioned on this manager's encryption context, on another manager's, or on
//! nothing at all, and — through the tests beside the table — whether the manager names a
//! key at all, and both reads that report a connector.
//!
//! Every test drives the service the way the router does: an `http::Request` through
//! [`MultiServiceRouter::dispatch`], so the wire protocol (`restJson1`), the boundary
//! constraint validation and the handlers are all exercised, with KMS on the SAME engine,
//! so the policy the gate reads is one that service itself holds. Every wait polls for
//! the CONDITION it is about until it holds or a generous deadline passes, so nothing
//! here depends on how fast the host runs.

use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol::EmulatedService;

/// The Region every request in this suite is signed for.
const REGION: &str = "us-east-1";

/// The fixed literal a read reports in place of the member it could not decrypt. Written
/// out rather than read off the crate, so the expectation pins the text a caller compares.
const MASK: &str = "[UNAVAILABLE]";

/// `PaymentConnectorStatus` members this suite expects (`smithy_query(query="shape",
/// shape="PaymentConnectorStatus")`).
const STATUS_READY: &str = "READY";
const STATUS_DELETING: &str = "DELETING";

/// `PaymentManagerStatus`'s settled member (`smithy_query(query="shape",
/// shape="PaymentManagerStatus")`).
const MANAGER_STATUS_READY: &str = "READY";

/// The execution role a manager of this suite runs as, inside the modelled `RoleArn`
/// pattern `^arn:aws(-[^:]+)?:iam::([0-9]{12})?:role/.+$` (`smithy_query(
/// query="operation", operation="CreatePaymentManager")`), in the account this emulator
/// serves — the account a manager's own execution role belongs to.
fn role_arn() -> String {
    format!(
        "arn:aws:iam::{}:role/PaymentManagerExecutionRole",
        engine::emulator_account_id()
    )
}

/// Another role of the same account, for the row whose deny names a principal that is not
/// the manager's own.
fn other_role_arn() -> String {
    format!(
        "arn:aws:iam::{}:role/AnotherRole",
        engine::emulator_account_id()
    )
}

/// The account the execution role belongs to, as a key policy names it: "a key policy
/// that denies the account refuses each of its principals".
fn account_root_arn() -> String {
    format!("arn:aws:iam::{}:root", engine::emulator_account_id())
}

/// A payment manager ARN that is NOT the manager under test, for the row whose deny is
/// scoped to another manager's encryption context (`PaymentManagerArn` ends in
/// `…:payment-manager/{paymentManagerId}`, `smithy_query(query="shape",
/// shape="PaymentManagerArn")`).
fn other_manager_arn() -> String {
    format!(
        "arn:aws:bedrock-agentcore:{REGION}:{}:payment-manager/othermanager-0123456789",
        engine::emulator_account_id()
    )
}

/// The encryption-context entry the payments plane passes the manager's ARN in, which is
/// what a key policy confines a payments grant to ONE manager with.
const MANAGER_CONTEXT_KEY: &str = "kms:EncryptionContext:aws:payments-manager:arn";

/// How long a wait for a clock-owed transition may take before the test gives up. Far
/// longer than the span the service gives one, so a loaded host cannot fail a row; every
/// wait below waits for the CONDITION, never for a span to pass.
const POLL_DEADLINE: Duration = Duration::from_secs(60);

/// How often such a wait looks again.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// One answer: the HTTP status and the parsed body.
struct Answer {
    status: u16,
    body: Value,
}

/// This service and AWS KMS over one shared engine, the shape `core/router/src/lib.rs`
/// mounts them in.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        router.register_service(service_com_amazonaws_kms_trentservice::EmulatedService::new(
            engine,
        ));
        Self { router }
    }

    /// One `restJson1` request of this service, signed for [`REGION`].
    async fn call(&self, method: &str, uri: &str, body: Option<&Value>) -> Answer {
        let payload = body.map_or_else(Bytes::new, |value| {
            Bytes::from(serde_json::to_vec(value).expect("the request body serializes"))
        });
        let mut request = http::Request::builder()
            .method(method)
            .uri(uri)
            .header("authorization", authorization("bedrock-agentcore"))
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

    /// One awsJson1_1 call to the emulator's own KMS.
    async fn kms(&self, operation: &str, body: &Value) -> Answer {
        let request = http::Request::builder()
            .method("POST")
            .uri("/")
            .header("authorization", authorization("kms"))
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

    /// Create one customer managed key holding `policy`, and answer its ARN.
    async fn created_key(&self, case: &str, policy: &str) -> String {
        let created = self
            .kms(
                "CreateKey",
                &json!({"Policy": policy, "BypassPolicyLockoutSafetyCheck": true}),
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

    /// Write `policy` onto the key `key_arn`, which is how the fence is raised and
    /// lowered.
    async fn put_key_policy(&self, case: &str, key_arn: &str, policy: &str) {
        let written = self
            .kms(
                "PutKeyPolicy",
                &json!({
                    "KeyId": key_arn,
                    "PolicyName": "default",
                    "Policy": policy,
                    "BypassPolicyLockoutSafetyCheck": true,
                }),
            )
            .await;
        assert_eq!(
            written.status, 200,
            "case {case:?}: KMS must write the key policy, got {} ({})",
            written.status, written.body
        );
    }

    /// `CreatePaymentManager`: `POST /payments/managers`, answering
    /// `(paymentManagerId, paymentManagerArn)`.
    async fn create_manager(&self, case: &str, name: &str, kms_key_arn: Option<&str>) -> (String, String) {
        let mut body = json!({"name": name, "authorizerType": "AWS_IAM", "roleArn": role_arn()});
        if let Some(kms_key_arn) = kms_key_arn {
            body["kmsKeyArn"] = json!(kms_key_arn);
        }
        let created = self.call("POST", "/payments/managers", Some(&body)).await;
        assert_eq!(
            created.status, 202,
            "case {case:?}: the payment manager {name:?} must be created, got {} ({})",
            created.status, created.body
        );
        (
            text(&created.body, "paymentManagerId"),
            text(&created.body, "paymentManagerArn"),
        )
    }

    /// `CreatePaymentConnector`: `POST
    /// /payments/managers/{paymentManagerId}/connectors`, and the id it minted.
    ///
    /// An `AwsBilling` connector authenticates through the account's own Amazon Web
    /// Services Marketplace service-linked role, so it names no credential provider —
    /// "For an AwsBilling payment connector, omit this parameter or specify an empty
    /// list" (`smithy_query(query="doc", shape="CreatePaymentConnectorRequest",
    /// member="credentialProviderConfigurations")`) — which is what keeps this suite's
    /// subject the KEY rather than the token vault.
    async fn create_connector(&self, case: &str, payment_manager_id: &str, name: &str) -> String {
        let created = self
            .call(
                "POST",
                &format!("/payments/managers/{payment_manager_id}/connectors"),
                Some(&json!({
                    "name": name,
                    "type": "AwsBilling",
                    "description": CONNECTOR_DESCRIPTION,
                })),
            )
            .await;
        assert_eq!(
            created.status, 202,
            "case {case:?}: the connector {name:?} must be created, got {} ({})",
            created.status, created.body
        );
        text(&created.body, "paymentConnectorId")
    }

    /// `ListPaymentConnectors`: `POST
    /// /payments/managers/{paymentManagerId}/connectors-list`.
    async fn list_connectors(&self, case: &str, payment_manager_id: &str) -> Vec<Value> {
        let listed = self
            .call(
                "POST",
                &format!("/payments/managers/{payment_manager_id}/connectors-list"),
                Some(&json!({})),
            )
            .await;
        assert_eq!(
            listed.status, 200,
            "case {case:?}: expected HTTP 200 from ListPaymentConnectors, got {} ({})",
            listed.status, listed.body
        );
        listed.body["paymentConnectors"]
            .as_array()
            .cloned()
            .unwrap_or_default()
    }

    /// The one row a manager holding exactly one connector lists.
    async fn listed_row(&self, case: &str, payment_manager_id: &str) -> Value {
        let rows = self.list_connectors(case, payment_manager_id).await;
        assert_eq!(
            rows.len(),
            1,
            "case {case:?}: expected exactly one listed connector, got {rows:?}"
        );
        rows[0].clone()
    }

    /// `GetPaymentConnector`: `GET
    /// /payments/managers/{paymentManagerId}/connectors/{paymentConnectorId}`.
    async fn get_connector(&self, payment_manager_id: &str, payment_connector_id: &str) -> Answer {
        self.call(
            "GET",
            &format!("/payments/managers/{payment_manager_id}/connectors/{payment_connector_id}"),
            None,
        )
        .await
    }

    /// `DeletePaymentConnector`: `DELETE
    /// /payments/managers/{paymentManagerId}/connectors/{paymentConnectorId}`.
    async fn delete_connector(
        &self,
        payment_manager_id: &str,
        payment_connector_id: &str,
    ) -> Answer {
        self.call(
            "DELETE",
            &format!("/payments/managers/{payment_manager_id}/connectors/{payment_connector_id}"),
            None,
        )
        .await
    }

    /// `ListPaymentManagers`: `POST /payments/managers-list`.
    async fn list_managers(&self, case: &str) -> Vec<Value> {
        let listed = self
            .call("POST", "/payments/managers-list", Some(&json!({})))
            .await;
        assert_eq!(
            listed.status, 200,
            "case {case:?}: expected HTTP 200 from ListPaymentManagers, got {} ({})",
            listed.status, listed.body
        );
        listed.body["paymentManagers"]
            .as_array()
            .cloned()
            .unwrap_or_default()
    }

    /// Read the listed row again until its `status` is `wanted`, or the generous
    /// [`POLL_DEADLINE`] passes: the transition is owed by the clock, so this waits for
    /// the CONDITION rather than for a span.
    async fn poll_until_listed_status(
        &self,
        case: &str,
        payment_manager_id: &str,
        wanted: &str,
    ) -> Value {
        let deadline = std::time::Instant::now() + POLL_DEADLINE;
        loop {
            let row = self.listed_row(case, payment_manager_id).await;
            if row["status"].as_str() == Some(wanted) {
                return row;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "case {case:?}: the connector never reached {wanted}, last row {row:?}"
            );
            tokio::time::sleep(POLL_INTERVAL).await;
        }
    }
}

/// The SigV4 credential scope every request carries: signing is not the subject here, but
/// the scope is what names the Region.
fn authorization(signing_name: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20240101/{REGION}/{signing_name}/aws4_request, \
         SignedHeaders=host, Signature=abc"
    )
}

fn parsed(body: &[u8]) -> Value {
    if body.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(body).unwrap_or(Value::Null)
    }
}

fn text(body: &Value, member: &str) -> String {
    body.get(member)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

fn error_code(body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .unwrap_or("<no __type>")
        .rsplit('#')
        .next()
        .unwrap_or_default()
        .to_string()
}

/// The statement every key policy here carries: the account's own root governs the key,
/// which is what a key created with the default policy says.
fn account_statement() -> Value {
    json!({
        "Sid": "EnableIAMUserPermissions",
        "Effect": "Allow",
        "Principal": {"AWS": account_root_arn()},
        "Action": "kms:*",
        "Resource": "*",
    })
}

/// A key policy: the account statement, plus whatever `statements` the row adds.
fn policy(statements: Vec<Value>) -> String {
    let mut all = vec![account_statement()];
    all.extend(statements);
    json!({"Version": "2012-10-17", "Statement": all}).to_string()
}

/// A `Deny` of `action` for `principal`, conditioned on `condition` when one is given.
fn deny(principal: &str, action: Value, condition: Option<Value>) -> Value {
    let mut statement = json!({
        "Sid": "BlockFieldUnwrap",
        "Effect": "Deny",
        "Principal": {"AWS": principal},
        "Action": action,
        "Resource": "*",
    });
    if let Some(condition) = condition {
        statement["Condition"] = condition;
    }
    statement
}

/// `StringEquals` on the manager encryption context naming `payment_manager_arn`.
fn for_manager(payment_manager_arn: &str) -> Value {
    json!({"StringEquals": {MANAGER_CONTEXT_KEY: payment_manager_arn}})
}

/// One row of the table: the key policy written after the connector is `READY`, and
/// whether it withholds the connector's name.
struct Row {
    /// What the row is about, named in every assertion.
    case: &'static str,
    /// The policy, built from the ARN of the manager the connector belongs to.
    policy: fn(&str) -> String,
    /// Whether a read of the connector reports the mask in place of its name.
    withheld: bool,
}

/// The rows, in the order they are driven.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "the account governs the key and nothing is denied",
            policy: |_| policy(Vec::new()),
            withheld: false,
        },
        Row {
            case: "the execution role is denied Decrypt for this manager's context",
            policy: |manager_arn| {
                policy(vec![deny(
                    &role_arn(),
                    json!("kms:Decrypt"),
                    Some(for_manager(manager_arn)),
                )])
            },
            withheld: true,
        },
        Row {
            case: "the execution role is denied Decrypt with no condition at all",
            policy: |_| policy(vec![deny(&role_arn(), json!("kms:Decrypt"), None)]),
            withheld: true,
        },
        Row {
            case: "the execution role is denied every KMS action for this manager's context",
            policy: |manager_arn| {
                policy(vec![deny(
                    &role_arn(),
                    json!("kms:*"),
                    Some(for_manager(manager_arn)),
                )])
            },
            withheld: true,
        },
        Row {
            case: "the account the execution role belongs to is denied Decrypt",
            policy: |manager_arn| {
                policy(vec![deny(
                    &account_root_arn(),
                    json!("kms:Decrypt"),
                    Some(for_manager(manager_arn)),
                )])
            },
            withheld: true,
        },
        Row {
            case: "the deny is scoped to ANOTHER manager's context",
            policy: |_| {
                policy(vec![deny(
                    &role_arn(),
                    json!("kms:Decrypt"),
                    Some(for_manager(&other_manager_arn())),
                )])
            },
            withheld: false,
        },
        Row {
            case: "another role is denied Decrypt for this manager's context",
            policy: |manager_arn| {
                policy(vec![deny(
                    &other_role_arn(),
                    json!("kms:Decrypt"),
                    Some(for_manager(manager_arn)),
                )])
            },
            withheld: false,
        },
        Row {
            case: "the execution role is denied an action that is not the unwrap",
            policy: |manager_arn| {
                policy(vec![deny(
                    &role_arn(),
                    json!("kms:ScheduleKeyDeletion"),
                    Some(for_manager(manager_arn)),
                )])
            },
            withheld: false,
        },
    ]
}

/// One row's resources: the key the manager is under, the manager and the connector whose
/// name the policy decides.
struct Fixture {
    key_arn: String,
    payment_manager_id: String,
    payment_manager_arn: String,
    payment_connector_id: String,
    connector_name: &'static str,
}

/// The connector name every fixture is created under: one name, so a masked row is told
/// from a served one by the mask alone.
const CONNECTOR_NAME: &str = "FencedConnector";

/// The description every fixture's connector is created with: the OTHER member a read of
/// one connector reports from under the manager's key.
const CONNECTOR_DESCRIPTION: &str = "the storefront's fenced connector";

/// Stand one row's resources up, with the key still holding the permissive policy: every
/// row's manager and connector are created BEFORE anything waits, so the one span the
/// clock owes them is waited out once for the whole table rather than per row.
async fn fixture(aws: &Emulator, case: &str, index: usize) -> Fixture {
    let key_arn = aws.created_key(case, &policy(Vec::new())).await;
    let (payment_manager_id, payment_manager_arn) = aws
        .create_manager(case, &format!("fenced{index}"), Some(&key_arn))
        .await;
    let payment_connector_id = aws
        .create_connector(case, &payment_manager_id, CONNECTOR_NAME)
        .await;
    Fixture {
        key_arn,
        payment_manager_id,
        payment_manager_arn,
        payment_connector_id,
        connector_name: CONNECTOR_NAME,
    }
}

/// RULE: while the manager's key policy denies its execution role the unwrap, every read
/// of one of its connectors reports the mask in place of each member the key holds — the
/// name a listing reports, and the name and the description a read of one connector reports
/// — and keeps every member it needs no decryption for; a policy that denies something else
/// withholds nothing.
#[tokio::test]
async fn a_connectors_name_is_withheld_exactly_while_the_managers_key_denies_the_unwrap() {
    let aws = Emulator::new();
    let rows = rows();
    let mut fixtures = Vec::new();
    for (index, row) in rows.iter().enumerate() {
        fixtures.push(fixture(&aws, row.case, index).await);
    }

    for (row, fixture) in rows.iter().zip(&fixtures) {
        let case = row.case;
        // The connector settles to READY under the permissive policy the key was created
        // with, so what the row changes is the policy alone.
        let settled = aws
            .poll_until_listed_status(case, &fixture.payment_manager_id, STATUS_READY)
            .await;
        assert_eq!(
            settled["name"].as_str(),
            Some(fixture.connector_name),
            "case {case:?}: before the policy is written the row reports its real name, got \
             {settled:?}"
        );

        aws.put_key_policy(case, &fixture.key_arn, &(row.policy)(&fixture.payment_manager_arn))
            .await;

        let expected_name = if row.withheld {
            MASK
        } else {
            fixture.connector_name
        };
        let row_now = aws.listed_row(case, &fixture.payment_manager_id).await;
        assert_eq!(
            (row_now["name"].as_str(), row_now["status"].as_str()),
            (Some(expected_name), Some(STATUS_READY)),
            "case {case:?}: expected the listed row to report name {expected_name:?} with status \
             {STATUS_READY}, got {row_now:?}"
        );
        // Everything the service reports without decrypting anything is unchanged by the
        // fence: the row is still listed, under its own id, type, provision mode and the
        // instant of the last write to it.
        for member in ["paymentConnectorId", "type", "provisionMode", "lastUpdatedAt"] {
            assert_eq!(
                row_now[member], settled[member],
                "case {case:?}: {member} must be reported as before the policy was written, got \
                 {row_now:?}"
            );
        }

        // The read of ONE connector answers from the same record, so it withholds the same
        // member — and the description it reports beside the name is held under the key in
        // exactly the same way, so it carries the mask too.
        let expected_description = if row.withheld {
            MASK
        } else {
            CONNECTOR_DESCRIPTION
        };
        let read = aws
            .get_connector(&fixture.payment_manager_id, &fixture.payment_connector_id)
            .await;
        assert_eq!(
            (
                read.status,
                read.body["name"].as_str(),
                read.body["description"].as_str(),
                read.body["status"].as_str(),
            ),
            (
                200,
                Some(expected_name),
                Some(expected_description),
                Some(STATUS_READY),
            ),
            "case {case:?}: expected GetPaymentConnector to report name {expected_name:?} and \
             description {expected_description:?} with status {STATUS_READY}, got {} ({})",
            read.status,
            read.body
        );
    }
}

/// RULE: a manager that names no customer managed key fences nothing — there is no
/// customer policy to judge — so its connectors are reported in clear.
#[tokio::test]
async fn a_manager_with_no_customer_managed_key_reports_its_connectors_in_clear() {
    let case = "the manager names no key";
    let aws = Emulator::new();
    let (payment_manager_id, _) = aws.create_manager(case, "nokeymanager", None).await;
    let payment_connector_id = aws
        .create_connector(case, &payment_manager_id, CONNECTOR_NAME)
        .await;

    let row = aws
        .poll_until_listed_status(case, &payment_manager_id, STATUS_READY)
        .await;
    assert_eq!(
        row["name"].as_str(),
        Some(CONNECTOR_NAME),
        "case {case:?}: expected the listed row to report its real name, got {row:?}"
    );
    let read = aws
        .get_connector(&payment_manager_id, &payment_connector_id)
        .await;
    assert_eq!(
        (read.status, read.body["name"].as_str()),
        (200, Some(CONNECTOR_NAME)),
        "case {case:?}: expected GetPaymentConnector to report its real name, got {} ({})",
        read.status,
        read.body
    );
}

/// RULE: the fence is the policy IN FORCE, and a read changes nothing: writing the deny
/// away serves the real name again, from the same stored record.
#[tokio::test]
async fn lowering_the_fence_serves_the_connectors_name_again() {
    let case = "the deny is written and then written away";
    let aws = Emulator::new();
    let fixture = fixture(&aws, case, 0).await;
    aws.poll_until_listed_status(case, &fixture.payment_manager_id, STATUS_READY)
        .await;

    let denying = policy(vec![deny(
        &role_arn(),
        json!("kms:Decrypt"),
        Some(for_manager(&fixture.payment_manager_arn)),
    )]);
    aws.put_key_policy(case, &fixture.key_arn, &denying).await;
    let masked = aws.listed_row(case, &fixture.payment_manager_id).await;
    assert_eq!(
        masked["name"].as_str(),
        Some(MASK),
        "case {case:?}: expected the mask while the deny is in force, got {masked:?}"
    );

    aws.put_key_policy(case, &fixture.key_arn, &policy(Vec::new()))
        .await;
    let served = aws.listed_row(case, &fixture.payment_manager_id).await;
    assert_eq!(
        (served["name"].as_str(), served["status"].as_str()),
        (Some(fixture.connector_name), Some(STATUS_READY)),
        "case {case:?}: expected the real name once the deny is gone, got {served:?}"
    );
}

/// RULE: a deletion needs no decryption, so it is accepted under the denied key exactly as
/// under a usable one — 202 reporting the id it was asked for and `DELETING` — after which
/// the connector is reported missing in this plane's two not-found sentences and the
/// manager that held it is still listed `READY`.
#[tokio::test]
async fn a_connector_under_a_denied_key_is_still_deleted() {
    let case = "the connector is deleted while the key denies the unwrap";
    let aws = Emulator::new();
    let fixture = fixture(&aws, case, 0).await;
    aws.poll_until_listed_status(case, &fixture.payment_manager_id, STATUS_READY)
        .await;
    let denying = policy(vec![deny(
        &role_arn(),
        json!("kms:Decrypt"),
        Some(for_manager(&fixture.payment_manager_arn)),
    )]);
    aws.put_key_policy(case, &fixture.key_arn, &denying).await;

    let deleted = aws
        .delete_connector(&fixture.payment_manager_id, &fixture.payment_connector_id)
        .await;
    assert_eq!(
        (
            deleted.status,
            text(&deleted.body, "paymentConnectorId"),
            text(&deleted.body, "status"),
        ),
        (
            202,
            fixture.payment_connector_id.clone(),
            STATUS_DELETING.to_string(),
        ),
        "case {case:?}: expected the deletion to be accepted, got {} ({})",
        deleted.status,
        deleted.body
    );

    // Once the removal the clock owes comes due, the connector is gone: the read of it
    // reports the resource it was asked for, and a second delete reports the pair its path
    // addressed.
    let deadline = std::time::Instant::now() + POLL_DEADLINE;
    loop {
        let read = aws
            .get_connector(&fixture.payment_manager_id, &fixture.payment_connector_id)
            .await;
        if read.status == 404 {
            assert_eq!(
                (error_code(&read.body), text(&read.body, "message")),
                (
                    "ResourceNotFoundException".to_string(),
                    format!("Payment connector not found: {}", fixture.payment_connector_id),
                ),
                "case {case:?}: expected the read's not-found sentence, got {}",
                read.body
            );
            break;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "case {case:?}: the deleted connector never stopped resolving, last answer {} ({})",
            read.status,
            read.body
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }

    let again = aws
        .delete_connector(&fixture.payment_manager_id, &fixture.payment_connector_id)
        .await;
    assert_eq!(
        (
            again.status,
            error_code(&again.body),
            text(&again.body, "message"),
        ),
        (
            404,
            "ResourceNotFoundException".to_string(),
            format!(
                "Payment connector not found: connectorId={}, managerId={}",
                fixture.payment_connector_id, fixture.payment_manager_id
            ),
        ),
        "case {case:?}: expected the delete's not-found sentence, got {} ({})",
        again.status,
        again.body
    );

    // The manager itself was never touched by any of this.
    let managers = aws.list_managers(case).await;
    let listed = managers
        .iter()
        .find(|manager| text(manager, "paymentManagerId") == fixture.payment_manager_id)
        .unwrap_or_else(|| panic!("case {case:?}: the manager must still be listed, got {managers:?}"));
    assert_eq!(
        listed["status"].as_str(),
        Some(MANAGER_STATUS_READY),
        "case {case:?}: expected the manager to be listed {MANAGER_STATUS_READY}, got {listed:?}"
    );
}
