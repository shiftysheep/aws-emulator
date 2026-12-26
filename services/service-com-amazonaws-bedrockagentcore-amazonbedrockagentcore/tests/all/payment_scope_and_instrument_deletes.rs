// SPDX-License-Identifier: CC0-1.0

//! How the PAYMENTS plane answers a call addressed OUTSIDE the scope the resource lives in,
//! and what `DeletePaymentInstrument` does to the instrument it addresses.
//!
//! THE RULES under test:
//!
//! * a payment session and a payment instrument are addressed WITHIN the payment manager that
//!   owns them and the user they belong to, so a call naming another user's resource
//!   addresses nothing of that caller's and answers the plane's `ResourceNotFoundException`
//!   rather than disclosing that the resource exists;
//! * `DeletePaymentInstrument` is a soft delete that "preserves the record for audit and
//!   compliance purposes": the instrument stays readable and reports `DELETED` from the
//!   delete on, and the delete answers that status;
//! * a payment intent the manager holds none of is refused with the plane's fixed sentence
//!   for that resource, which carries no part of the request at all.
//!
//! Each table's rows differ along what its rule generalises over: which operation makes the
//! call, which part of the scope the request disagrees with (the manager, the connector, the
//! user), whether the resource was ever created, and \u2014 for the intent sentence \u2014 which
//! well-formed identifier was asked about.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_bedrockagentcore_amazonbedrockagentcore as agentcore;
use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol as agentcorecontrol;

/// The header the user a payments call acts for is carried in (source: smithy_query
/// query="operation" operation="GetPaymentSession").
const USER_ID_HEADER: &str = "X-Amzn-Bedrock-AgentCore-Payments-User-Id";

/// The role a payment manager runs under, in the form `RoleArn` publishes as its pattern.
const ROLE_ARN: &str = "arn:aws:iam::123456789012:role/AgentCorePayments";

/// The connector the instruments below draw on, in the form `PaymentConnectorId` publishes
/// (len 12..211, pattern `^([0-9a-z_][-]?){1,100}-[0-9a-z]{10}$`).
const CONNECTOR: &str = "demo-0a1b2c3d4e";
/// A second connector, so a case can show an instrument is addressed within the one it draws
/// on.
const OTHER_CONNECTOR: &str = "other-1b2c3d4e5f";

/// `PaymentInstrumentType`'s value the instruments below are created as.
const INSTRUMENT_TYPE: &str = "EMBEDDED_CRYPTO_WALLET";

/// The wallet address an embedded crypto wallet is created with.
const WALLET_ADDRESS: &str = "0x00000000000000000000000000000000000000a1";

/// The user the resources below belong to, and a second user who is a stranger to them.
const OWNER: &str = "user-alice";
const STRANGER: &str = "user-bob";

/// The emulator, plus the two payment managers the cases work under. The AgentCore CONTROL
/// plane is mounted beside this service because it OWNS payment managers.
struct Fixture {
    router: MultiServiceRouter,
    manager: String,
    other_manager: String,
}

async fn emulator() -> Fixture {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(agentcore::EmulatedService::new(Arc::clone(&engine)));
    router.register_service(agentcorecontrol::EmulatedService::new(Arc::clone(&engine)));
    let manager = create_payment_manager(&router, "payments").await;
    let other_manager = create_payment_manager(&router, "otherpayments").await;
    Fixture {
        router,
        manager,
        other_manager,
    }
}

/// Send one request of the payments plane, with the user header when the case carries one.
async fn send(
    router: &MultiServiceRouter,
    path: &str,
    body: Value,
    user_id: Option<&str>,
) -> (u16, Value) {
    let mut request = http::Request::builder()
        .method("POST")
        .uri(format!(
            "https://bedrock-agentcore.us-east-1.amazonaws.com{path}"
        ))
        .header(
            "authorization",
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/us-east-1/bedrock-agentcore/aws4_request, \
             SignedHeaders=host, Signature=0",
        )
        .header("content-type", "application/json");
    if let Some(user_id) = user_id {
        request = request.header(USER_ID_HEADER, user_id);
    }
    let request = request
        .body(bytes::Bytes::from(body.to_string()))
        .expect("build the request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    (
        status,
        serde_json::from_slice(response.body()).unwrap_or(Value::Null),
    )
}

/// `CreatePaymentManager` on the control plane: `POST /payments/managers`, answering 202.
async fn create_payment_manager(router: &MultiServiceRouter, name: &str) -> String {
    let (status, created) = send(
        router,
        "/payments/managers",
        json!({"name": name, "authorizerType": "AWS_IAM", "roleArn": ROLE_ARN}),
        None,
    )
    .await;
    assert_eq!(
        status, 202,
        "the fixture payment manager must be created, got {status} with {created:?}"
    );
    created["paymentManagerArn"]
        .as_str()
        .unwrap_or_else(|| panic!("CreatePaymentManager reported no ARN: {created:?}"))
        .to_string()
}

fn error_code(body: &Value) -> &str {
    body.get("__type").and_then(Value::as_str).unwrap_or("")
}

fn message(body: &Value) -> &str {
    body.get("message").and_then(Value::as_str).unwrap_or("")
}

/// Open one payment session for `user` and answer the id it was minted under.
async fn create_session(router: &MultiServiceRouter, manager: &str, user: &str) -> String {
    let (status, opened) = send(
        router,
        "/payments/createPaymentSession",
        json!({"paymentManagerArn": manager, "expiryTimeInMinutes": 30}),
        Some(user),
    )
    .await;
    assert_eq!(
        status, 201,
        "the fixture payment session must be opened, got {status} with {opened:?}"
    );
    opened["paymentSession"]["paymentSessionId"]
        .as_str()
        .unwrap_or_else(|| panic!("CreatePaymentSession reported no id: {opened:?}"))
        .to_string()
}

/// Create one payment instrument for `user` on `connector` and answer the id it was minted
/// under.
async fn create_instrument(
    router: &MultiServiceRouter,
    manager: &str,
    connector: &str,
    user: &str,
) -> String {
    let (status, created) = send(
        router,
        "/payments/createPaymentInstrument",
        json!({
            "paymentManagerArn": manager,
            "paymentConnectorId": connector,
            "paymentInstrumentType": INSTRUMENT_TYPE,
            "paymentInstrumentDetails": {"embeddedCryptoWallet": {
                "network": "ETHEREUM",
                "linkedAccounts": [{"email": {"emailAddress": "payer@example.com"}}],
                "walletAddress": WALLET_ADDRESS,
            }},
        }),
        Some(user),
    )
    .await;
    assert!(
        (200..300).contains(&status),
        "the fixture payment instrument must be created, got {status} with {created:?}"
    );
    created["paymentInstrument"]["paymentInstrumentId"]
        .as_str()
        .unwrap_or_else(|| panic!("CreatePaymentInstrument reported no id: {created:?}"))
        .to_string()
}

/// A payment session belongs to ONE user: every call that addresses one is scoped to that
/// user, so a stranger's call addresses no session and is refused as the not-found it is,
/// with the session left exactly as it was.
#[tokio::test]
async fn a_payment_session_is_addressed_within_the_user_it_belongs_to() {
    let fixture = emulator().await;

    // (case, the user the call names, whether the call reaches the session)
    let rows: [(&str, Option<&str>, bool); 4] = [
        ("the user the session belongs to", Some(OWNER), true),
        ("no user at all", None, true),
        ("another user", Some(STRANGER), false),
        ("a user where the session belongs to none", Some("user-nobody"), false),
    ];

    for (case, caller, reaches) in rows {
        let session = create_session(&fixture.router, &fixture.manager, OWNER).await;
        for route in ["/payments/getPaymentSession", "/payments/deletePaymentSession"] {
            let (status, answered) = send(
                &fixture.router,
                route,
                json!({
                    "paymentManagerArn": fixture.manager,
                    "paymentSessionId": session,
                }),
                caller,
            )
            .await;
            if reaches {
                assert_eq!(
                    status, 200,
                    "case {case:?} on {route}: expected HTTP 200, got {status} with {answered:?}"
                );
                continue;
            }
            assert_eq!(
                status, 404,
                "case {case:?} on {route}: expected HTTP 404, got {status} with {answered:?}"
            );
            assert_eq!(
                (error_code(&answered), message(&answered)),
                (
                    "ResourceNotFoundException",
                    format!("Payment session not found: {session}").as_str()
                ),
                "case {case:?} on {route}: expected the plane's not-found refusal naming the \
                 session the request addressed, got {answered:?}"
            );
            // The refused call left the session alone: its own user still reads it.
            let (status, read) = send(
                &fixture.router,
                "/payments/getPaymentSession",
                json!({
                    "paymentManagerArn": fixture.manager,
                    "paymentSessionId": session,
                }),
                Some(OWNER),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?} on {route}: expected the session to be readable still, got \
                 {status} with {read:?}"
            );
        }
    }
}

/// `DeletePaymentInstrument` takes the instrument out of use and keeps the record: the call
/// answers `DELETED`, every later read reports that status, and a second delete answers the
/// same thing.
#[tokio::test]
async fn deleting_a_payment_instrument_is_a_soft_delete_the_reads_report() {
    let fixture = emulator().await;
    let instrument = create_instrument(&fixture.router, &fixture.manager, CONNECTOR, OWNER).await;

    let delete = json!({
        "paymentManagerArn": fixture.manager,
        "paymentConnectorId": CONNECTOR,
        "paymentInstrumentId": instrument,
    });
    for attempt in ["the first delete", "a repeated delete"] {
        let (status, deleted) = send(
            &fixture.router,
            "/payments/deletePaymentInstrument",
            delete.clone(),
            Some(OWNER),
        )
        .await;
        assert_eq!(
            (status, deleted["status"].as_str().unwrap_or_default()),
            (200, "DELETED"),
            "case {attempt:?}: expected HTTP 200 reporting DELETED, got {status} with {deleted:?}"
        );

        // The record is preserved: the read and the listing both report it, with the status
        // the delete left it in.
        let (status, read) = send(
            &fixture.router,
            "/payments/getPaymentInstrument",
            json!({
                "paymentManagerArn": fixture.manager,
                "paymentInstrumentId": instrument,
            }),
            Some(OWNER),
        )
        .await;
        assert_eq!(
            (
                status,
                read["paymentInstrument"]["status"].as_str().unwrap_or_default()
            ),
            (200, "DELETED"),
            "case {attempt:?}: expected the instrument to read back as DELETED, got {status} \
             with {read:?}"
        );
        let (status, listed) = send(
            &fixture.router,
            "/payments/listPaymentInstruments",
            json!({"paymentManagerArn": fixture.manager}),
            Some(OWNER),
        )
        .await;
        let statuses: Vec<&str> = listed["paymentInstruments"]
            .as_array()
            .map(|rows| {
                rows.iter()
                    .map(|row| row["status"].as_str().unwrap_or_default())
                    .collect()
            })
            .unwrap_or_default();
        assert_eq!(
            (status, statuses.as_slice()),
            (200, ["DELETED"].as_slice()),
            "case {attempt:?}: expected the listing to keep the record and report it DELETED, \
             got {status} with {listed:?}"
        );
    }
}

/// An instrument is addressed within the manager that owns it, the connector it draws on and
/// the user it belongs to: a delete outside that scope deletes nothing and is refused with
/// the plane's sentence naming the instrument the request asked for.
#[tokio::test]
async fn deleting_an_instrument_outside_its_scope_is_refused() {
    let fixture = emulator().await;
    let instrument = create_instrument(&fixture.router, &fixture.manager, CONNECTOR, OWNER).await;
    // A `paymentInstrumentId` of the modelled form (len 34, `^payment-instrument-[0-9a-zA-Z-]{15}$`)
    // that no create ever minted.
    let ghost = "payment-instrument-00000000ghost";
    let ghost = format!("{ghost}{}", "0".repeat(34 - ghost.len()));

    // (case, the manager, the connector, the user, the instrument id)
    let rows: Vec<(&str, &str, &str, Option<&str>, &str)> = vec![
        (
            "an id nothing was ever created under",
            &fixture.manager,
            CONNECTOR,
            Some(OWNER),
            &ghost,
        ),
        (
            "another manager",
            &fixture.other_manager,
            CONNECTOR,
            Some(OWNER),
            &instrument,
        ),
        (
            "another connector",
            &fixture.manager,
            OTHER_CONNECTOR,
            Some(OWNER),
            &instrument,
        ),
        (
            "another user",
            &fixture.manager,
            CONNECTOR,
            Some(STRANGER),
            &instrument,
        ),
    ];

    for (case, manager, connector, user, id) in rows {
        let (status, answered) = send(
            &fixture.router,
            "/payments/deletePaymentInstrument",
            json!({
                "paymentManagerArn": manager,
                "paymentConnectorId": connector,
                "paymentInstrumentId": id,
            }),
            user,
        )
        .await;
        assert_eq!(
            status, 404,
            "case {case:?}: expected HTTP 404, got {status} with {answered:?}"
        );
        assert_eq!(
            (error_code(&answered), message(&answered)),
            (
                "ResourceNotFoundException",
                format!("Payment instrument not found: {id}").as_str()
            ),
            "case {case:?}: expected the plane's refusal naming the instrument the request \
             asked for, got {answered:?}"
        );
    }

    // Nothing of that was a delete: the instrument is still in use for its own scope.
    let (status, read) = send(
        &fixture.router,
        "/payments/getPaymentInstrument",
        json!({
            "paymentManagerArn": fixture.manager,
            "paymentInstrumentId": instrument,
        }),
        Some(OWNER),
    )
    .await;
    assert_ne!(
        read["paymentInstrument"]["status"].as_str().unwrap_or_default(),
        "DELETED",
        "the refused deletes must have deleted nothing, got {status} with {read:?}"
    );
}

/// A payment intent the manager holds none of is refused with the plane's sentence for that
/// resource, which has NO variable part: the id a caller asked about is not echoed into it.
#[tokio::test]
async fn an_unknown_payment_intent_is_refused_with_a_sentence_that_names_no_id() {
    let fixture = emulator().await;

    // `PaymentIntentId` is `^payment-intent-[0-9a-zA-Z-]{15}$`, length exactly 30. The rows
    // differ along the identifier asked about, which the sentence must not carry.
    let ids = [
        "payment-intent-000000000000000",
        "payment-intent-aaaaaaaaaaaaaaa",
        "payment-intent-0a1b2c3d4e5f6a7",
    ];
    for id in ids {
        let (status, answered) = send(
            &fixture.router,
            "/payments/getPaymentIntent",
            json!({"paymentManagerArn": fixture.manager, "paymentIntentId": id}),
            Some(OWNER),
        )
        .await;
        assert_eq!(
            (status, error_code(&answered), message(&answered)),
            (404, "ResourceNotFoundException", "Payment intent not found"),
            "case {id:?}: expected the fixed not-found sentence, got {status} with {answered:?}"
        );
    }
}
