// SPDX-License-Identifier: CC0-1.0

//! Which spellings of the payments plane's identifiers the request boundary admits.
//!
//! THE RULE: an identifier is admitted when it satisfies the `@length` and `@pattern` its
//! SHAPE declares and refused as the modelled `ValidationException` (HTTP 400) naming that
//! member otherwise — every branch of a pattern that offers several, and every character its
//! character classes admit. The two identifiers of this plane's instrument calls declare
//! (source: `smithy_query(query="shape",
//! shape="PaymentInstrumentId,PaymentConnectorId")`):
//!
//! * `PaymentInstrumentId` — `length 34..35`, pattern
//!   `^(payment-instrument-[0-9a-zA-Z-]{15}|aws\.agentcorepayments\.awsbilling\.v1)$`, so an
//!   id this plane MINTED (the first branch, 34 characters) and the fixed AWS-billing id (the
//!   second, 35) are both admitted, and nothing shorter or longer is;
//! * `PaymentConnectorId` — `length 12..211`, pattern
//!   `^([0-9a-z_][-]?){1,100}-[0-9a-z]{10}$`, so a stem carrying `_` is admitted and one
//!   carrying an upper-case letter is not.
//!
//! The rows span what the rule generalises over: which identifier the value spells, which
//! branch of its pattern, and whether the value sits inside its bounds, at a bound, one
//! character under the minimum, one past the maximum, or outside the character class.
//! `GetPaymentInstrument`
//! is the call every row drives because it carries both identifiers and no state of its own.
//! An identifier the boundary REFUSES is refused whatever manager the call names, so those rows
//! name one the control plane minted and read the boundary's own refusal; an identifier it
//! ADMITS reaches the operation, whose first act is to resolve the payment manager it names
//! against the plane that owns managers — so those rows name a manager nothing minted and are
//! answered with that plane's denial (HTTP 403). What each row asserts is therefore the
//! BOUNDARY's reading of the identifier and nothing about an instrument.
//!
//! Every case drives real HTTP through the same `MultiServiceRouter` the emulator serves
//! with, so what is asserted is what a client parses.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;
use std::sync::Arc;

use service_com_amazonaws_bedrockagentcore_amazonbedrockagentcore as agentcore;
use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol as agentcorecontrol;

/// The region every case signs for.
const REGION: &str = "us-east-1";

/// The modelled error code a value outside what its shape declares is refused with.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The modelled error code an admitted request reaches: the payments plane's denial for a
/// payment manager the account does not hold, which every call of that plane takes before it
/// reads anything of its own.
const ACCESS_DENIED: &str = "AccessDeniedException";

/// A `paymentManagerArn` of the modelled form (`length 66..2048`, pattern
/// `^arn:(aws|aws-[a-z0-9-]+):bedrock-agentcore:[a-z0-9-]+:[0-9]{12}:payment-manager/[a-z0-9]([a-z0-9-]{0,47}[a-z0-9])?-[a-z0-9]{10}$`)
/// that no row ever creates: the boundary reads it before anything looks a manager up.
const MANAGER_ARN: &str =
    "arn:aws:bedrock-agentcore:us-east-1:000000000000:payment-manager/probe-manager-0123456789";

/// The AWS-billing branch of `PaymentInstrumentId`, the 35-character id no create mints.
const BILLING_INSTRUMENT_ID: &str = "aws.agentcorepayments.awsbilling.v1";

/// The minted branch of `PaymentInstrumentId`: the prefix the shape fixes and fifteen
/// characters after it, 34 in all.
const MINTED_INSTRUMENT_ID: &str = "payment-instrument-0a1b2c3d4e5f6a7";

/// One HTTP exchange: the status, the response headers and the body as received.
struct Exchange {
    status: u16,
    headers: http::HeaderMap,
    body: bytes::Bytes,
}

impl Exchange {
    fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or(Value::Null)
    }

    /// The wire error code: the `x-amzn-errortype` header restJson1 sets, else the body's
    /// own `__type`.
    fn error_code(&self) -> String {
        let header = self
            .headers
            .get("x-amzn-errortype")
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_string();
        let code = if header.is_empty() {
            self.json()
                .get("__type")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string()
        } else {
            header
        };
        code.rsplit(['#', '/']).next().unwrap_or_default().to_string()
    }
}

/// The emulator, with request authentication off so a test signs nothing.
///
/// The CONTROL plane is mounted beside the data plane because a payment manager is that
/// plane's resource: a row that reads the boundary's refusal of an identifier names a manager
/// minted there, so the call gets past the resolution every payments call makes first.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(agentcorecontrol::EmulatedService::new(Arc::clone(&engine)));
    router.register_service(agentcore::EmulatedService::new(engine));
    router
}

/// Mint a payment manager through the plane that owns one, and answer its ARN.
async fn minted_manager(router: &MultiServiceRouter) -> String {
    let host = format!("bedrock-agentcore.{REGION}.amazonaws.com");
    let request = http::Request::builder()
        .method("POST")
        .uri(format!("https://{host}/payments/managers"))
        .header("host", &host)
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/bedrock-agentcore/\
                 aws4_request, SignedHeaders=host, Signature=0"
            ),
        )
        .header("content-type", "application/json")
        .body(bytes::Bytes::from(
            json!({
                "name": "probe",
                "authorizerType": "AWS_IAM",
                "roleArn": "arn:aws:iam::123456789012:role/AgentCorePayments",
            })
            .to_string(),
        ))
        .expect("build the request");
    let response = router.dispatch(request).await;
    let minted: Value = serde_json::from_slice(&response.into_body()).unwrap_or(Value::Null);
    minted["paymentManagerArn"]
        .as_str()
        .unwrap_or_else(|| panic!("CreatePaymentManager reported no ARN: {minted:?}"))
        .to_string()
}

/// Read one payment instrument under `manager`, naming `connector` and `instrument`.
async fn get_payment_instrument_under(
    router: &MultiServiceRouter,
    manager: &str,
    connector: &str,
    instrument: &str,
) -> Exchange {
    let host = format!("bedrock-agentcore.{REGION}.amazonaws.com");
    let body = json!({
        "paymentManagerArn": manager,
        "paymentConnectorId": connector,
        "paymentInstrumentId": instrument,
    });
    let request = http::Request::builder()
        .method("POST")
        .uri(format!("https://{host}/payments/getPaymentInstrument"))
        .header("host", &host)
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/bedrock-agentcore/\
                 aws4_request, SignedHeaders=host, Signature=0"
            ),
        )
        .header("content-type", "application/json")
        .body(bytes::Bytes::from(body.to_string()))
        .expect("build the request");
    let response = router.dispatch(request).await;
    let (parts, body) = response.into_parts();
    Exchange {
        status: parts.status.as_u16(),
        headers: parts.headers,
        body,
    }
}

/// Read one payment instrument under the manager nothing minted, so the call is answered by
/// the resolution every payments call makes first.
async fn get_payment_instrument(
    router: &MultiServiceRouter,
    connector: &str,
    instrument: &str,
) -> Exchange {
    get_payment_instrument_under(router, MANAGER_ARN, connector, instrument).await
}

/// Every spelling the two shapes admit reaches the operation: both branches of the instrument
/// id, and a connector id whose stem carries `_` or sits at the shape's length minimum.
#[tokio::test]
async fn every_identifier_the_shapes_admit_reaches_the_operation() {
    let router = emulator();

    // (case, the connector id, the instrument id)
    let rows: Vec<(&str, &str, &str)> = vec![
        (
            "the AWS-billing branch, with an underscored connector stem",
            "connector_one-0123456789",
            BILLING_INSTRUMENT_ID,
        ),
        (
            "the minted branch, with a plain connector stem",
            "connectorone-0123456789",
            MINTED_INSTRUMENT_ID,
        ),
        (
            "a connector id at the shape's length minimum",
            "a-0123456789",
            MINTED_INSTRUMENT_ID,
        ),
        (
            "an underscored connector stem one character above that minimum",
            "a_-0123456789",
            MINTED_INSTRUMENT_ID,
        ),
        (
            "an instrument id of mixed case, which its character class admits",
            "connector_one-0123456789",
            "payment-instrument-A1b2C3d4E5f6A7b",
        ),
    ];

    for (case, connector, instrument) in rows {
        let answered = get_payment_instrument(&router, connector, instrument).await;
        let body = answered.json();

        assert_eq!(
            answered.status, 403,
            "case {case:?}: expected an admitted request to reach the operation and be denied \
             the manager it named, got {} with {body:?}",
            answered.status
        );
        assert_eq!(
            answered.error_code(),
            ACCESS_DENIED,
            "case {case:?}: expected {ACCESS_DENIED}, got {:?} with {body:?}",
            answered.error_code()
        );
    }
}

/// A value outside what its shape declares is refused at the boundary, as the modelled
/// `ValidationException` naming the member at fault.
#[tokio::test]
async fn an_identifier_outside_what_its_shape_declares_is_refused() {
    let router = emulator();
    // The boundary's refusal is only reachable once the call gets past the resolution every
    // payments call makes first, so these rows name a manager the control plane minted.
    let manager = minted_manager(&router).await;

    // (case, the connector id, the instrument id, the member the refusal must name)
    let rows: Vec<(&str, &str, &str, &str)> = vec![
        (
            "an instrument id one character under the minimum",
            "connector_one-0123456789",
            "payment-instrument-0a1b2c3d4e5f6a",
            "paymentInstrumentId",
        ),
        (
            "an instrument id at the maximum length but of neither branch",
            "connector_one-0123456789",
            "payment-instrument-0a1b2c3d4e5f6a7b",
            "paymentInstrumentId",
        ),
        (
            "an instrument id one character past the maximum",
            "connector_one-0123456789",
            "payment-instrument-0a1b2c3d4e5f6a7b8",
            "paymentInstrumentId",
        ),
        (
            "an instrument id of neither branch",
            "connector_one-0123456789",
            "aws.agentcorepayments.awsbilling.v2",
            "paymentInstrumentId",
        ),
        (
            "a connector stem carrying an upper-case letter",
            "Connector_one-0123456789",
            MINTED_INSTRUMENT_ID,
            "paymentConnectorId",
        ),
        (
            "a connector id one character under the minimum",
            "a-012345678",
            MINTED_INSTRUMENT_ID,
            "paymentConnectorId",
        ),
    ];

    for (case, connector, instrument, member) in rows {
        let refused = get_payment_instrument_under(&router, &manager, connector, instrument).await;
        let body = refused.json();

        assert_eq!(
            refused.status, 400,
            "case {case:?}: expected HTTP 400, got {} with {body:?}",
            refused.status
        );
        assert_eq!(
            refused.error_code(),
            VALIDATION_EXCEPTION,
            "case {case:?}: expected {VALIDATION_EXCEPTION}, got {:?} with {body:?}",
            refused.error_code()
        );
        let message = body
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or_default();
        assert!(
            message.contains(member),
            "case {case:?}: the refusal must name {member:?}, got {message:?}"
        );
    }
}
