// SPDX-License-Identifier: CC0-1.0

//! One call over this service's own wire, for the crate's unit tests.
//!
//! The record a served call leaves in the account's event history and the id its response
//! names the request by are properties of SERVING a call, so the tests of the module that
//! owns them ([`super::management_events`]) need a mounted service and a request that
//! reaches it. That harness is stated once here rather than per test, because a second copy
//! of it would be a second way of asking this service a question, and two harnesses drift.
//!
//! Compiled only under `cfg(test)`, so nothing here is part of the emulator a router mounts.

use std::sync::Arc;

use serde_json::Value;
use smithy_server_runtime::MultiServiceRouter;

use service_common::management_events::{ManagementEvent, ManagementEventLog};

/// The Region every call below is signed for, and so the Region every ARN this service
/// mints for it carries.
pub(crate) const REGION: &str = "us-west-2";

/// The `X-Amz-Target` prefix this service's `awsJson1_0` wire names an operation under
/// (this crate's `OPERATIONS.md` wire-protocol section).
const TARGET_PREFIX: &str = "PaymentCryptographyControlPlane";

/// The response header this protocol names the request a response answers in. HTTP header
/// names are case-insensitive; the wire carries this one spelled `x-amzn-RequestId`.
const REQUEST_ID_HEADER: &str = "x-amzn-requestid";

/// An access key id neither STS nor IAM holds a record of, so it resolves to the account's
/// own published credential, which no identity policy governs: the caller for every case
/// below, none of which is about authorization.
pub(crate) const AMBIENT_KEY: &str = "AKIDEXAMPLE";

/// What one call answered: the status, the id the response named its request by, and the
/// parsed body.
pub(crate) struct Answer {
    pub(crate) status: u16,
    pub(crate) request_id: Option<String>,
    pub(crate) body: Value,
}

impl Answer {
    /// The prose a failed call carries, as a caller reads it.
    pub(crate) fn message(&self) -> String {
        self.body
            .get("Message")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }
}

/// This service mounted on one shared engine — the engine carrying the account's
/// management-event log, which is the store CloudTrail's `LookupEvents` reads.
pub(crate) struct Emulator {
    router: MultiServiceRouter,
    engine: Arc<::engine::InMemoryEngine>,
}

impl Emulator {
    /// This service alone, the way `build_router` mounts it.
    pub(crate) fn new() -> Self {
        let engine: Arc<::engine::InMemoryEngine> = Arc::new(::engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // Signatures are the emulator core's business, not this service's: the credential
        // scope routes the request and names the Region, and the access key id names the
        // caller.
        router.set_request_authentication(false);
        router.register_service(crate::EmulatedService::new(Arc::clone(&engine)));
        Self { router, engine }
    }

    /// One `awsJson1_0` call to this service, signed as `access_key_id`.
    pub(crate) async fn call(
        &self,
        access_key_id: &str,
        operation: &str,
        body: Value,
    ) -> Answer {
        let request = ::http::Request::builder()
            .method("POST")
            .uri("/")
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential={access_key_id}/20260101/{REGION}/\
                     payment-cryptography/aws4_request, SignedHeaders=host;x-amz-target, \
                     Signature=0000"
                ),
            )
            .header("host", "controlplane.payment-cryptography.example.com")
            .header("content-type", "application/x-amz-json-1.0")
            .header("x-amz-target", format!("{TARGET_PREFIX}.{operation}"))
            .body(::bytes::Bytes::from(
                serde_json::to_vec(&body).expect("the request body serializes"),
            ))
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let request_id = response
            .headers()
            .get(REQUEST_ID_HEADER)
            .and_then(|value| value.to_str().ok())
            .map(ToString::to_string);
        let bytes = response.into_body();
        let body = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap_or(Value::Null)
        };
        Answer {
            status,
            request_id,
            body,
        }
    }

    /// One symmetric key encryption key this service minted, by its `KeyArn`: what a case
    /// that needs a key the account really holds addresses.
    pub(crate) async fn minted_key(&self) -> String {
        let created = self
            .call(
                AMBIENT_KEY,
                "CreateKey",
                serde_json::json!({
                    "KeyAttributes": {
                        "KeyUsage": "TR31_K0_KEY_ENCRYPTION_KEY",
                        "KeyClass": "SYMMETRIC_KEY",
                        "KeyAlgorithm": "AES_128",
                        "KeyModesOfUse": {"Wrap": true, "Unwrap": true},
                    },
                    "Exportable": true,
                }),
            )
            .await;
        assert_eq!(
            created.status, 200,
            "the setup create must be served, got {} with {}",
            created.status, created.body
        );
        created.body["Key"]["KeyArn"]
            .as_str()
            .unwrap_or_else(|| panic!("CreateKey answers a KeyArn: {}", created.body))
            .to_string()
    }

    /// Every record in the account's shared log, oldest first, as the CloudTrail event
    /// document a lookup reports.
    pub(crate) fn records(&self) -> Vec<Value> {
        let log = self.engine.state::<ManagementEventLog>();
        let held = log.lock();
        held.iter()
            .map(ManagementEvent::to_cloudtrail_event_json)
            .collect()
    }

    /// The record of the call its caller was answered under `request_id` — the join a client
    /// holding a response makes.
    pub(crate) fn record_of(&self, case: &str, request_id: &str) -> Value {
        assert!(
            !request_id.is_empty(),
            "case {case:?}: a record is looked up by the id the response named its request \
             by, and this response named none"
        );
        let records = self.records();
        let found: Vec<&Value> = records
            .iter()
            .filter(|event| event.get("requestID") == Some(&serde_json::json!(request_id)))
            .collect();
        assert_eq!(
            found.len(),
            1,
            "case {case:?}: expected exactly one record naming request {request_id:?}, got \
             {found:?}"
        );
        found[0].clone()
    }
}
