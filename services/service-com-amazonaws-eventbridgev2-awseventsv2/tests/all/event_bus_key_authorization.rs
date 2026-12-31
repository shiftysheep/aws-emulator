// SPDX-License-Identifier: CC0-1.0

//! Whether the CALLER of a request may put an event bus's customer managed key to the use
//! that request makes of it, read where a client reads it: off the `rpcv2Cbor` wire, with
//! AWS KMS, IAM and the token service mounted beside this service on ONE engine — the
//! arrangement `core/router/src/lib.rs` assembles them in.
//!
//! RULE: every cryptographic operation on an event bus's customer managed key that a call
//! performs, or commits the bus to, has to be one the authorities KMS holds over that key
//! permit the CALLING principal — opening the bus's data key (`kms:Decrypt`) on a key
//! already in force or being configured, and sealing it (`kms:Encrypt`) under a key a
//! change moves the bus onto. A caller those authorities withhold one of those from is
//! refused `AccessDeniedException` with the key-authorization sentence of that class,
//! having written nothing and published nothing; granting the permission lets the
//! identical call through with nothing else changed, which is what makes the decision a
//! fact of the policies rather than of the request.
//!
//! The rows span that class rather than the one recorded grant:
//!
//! * [`a_bus_key_the_caller_cannot_open_is_refused`] varies the DOCUMENT in force on the
//!   caller — the action it names (the operation itself, every action of the key service,
//!   another action of it, no statement about the key service at all), the resource it
//!   covers (this key, every key, another key), its effect (an explicit deny beside a
//!   wildcard grant) and which authority states it (the caller's identity-based policy and
//!   the KEY's own policy) — and asserts the bus is minted only where the key admits the
//!   caller, and is not enumerated otherwise;
//! * [`a_publish_onto_an_encrypted_bus_needs_the_callers_key_access`] varies the
//!   OPERATION: both publishes this service serves, each refused for a producer the key
//!   withholds and served for one it admits, with the bus's log proving nothing a refused
//!   publish carried was stored;
//! * [`a_key_change_is_judged_on_both_keys_and_rewraps_the_data_key`] varies which half of
//!   a key change the caller is missing — the open on the key going out of force, the seal
//!   on the one coming in, and neither — and asserts an accepted change rewraps the bus's
//!   data key under the new key and is reported in the account's event history as a call
//!   this service made as its own service principal;
//! * [`a_bus_moves_between_the_owned_key_and_a_customer_key`] asserts the other end of the
//!   configuration: an empty `EncryptionConfiguration` returns the bus to the Amazon Web
//!   Services owned key, which a read reports by carrying NO configuration at all, and the
//!   bus still takes events and still moves back onto a customer key.
//!
//! The principal is an IAM USER presenting a key `iam:CreateAccessKey` minted for it,
//! because that is the identity a least-privilege policy is attached to; the setup calls
//! are the account's own published credential, which holds no identity-based policies and
//! is therefore bounded by none of these rows.
//!
//! Nothing here waits on the wall clock: each wait is for a CONDITION (a bus reporting
//! `ACTIVE`, the account's event history carrying a call), polled under a generous
//! deadline.

use std::sync::Arc;
use std::time::Instant;

use aws_smithy_schema::codec::Codec;
use aws_smithy_schema_server::CborCodec;
use engine::InMemoryEngine;
use serde_json::{json, Value};
use smithy_server_runtime::{DeserializableStruct, MultiServiceRouter, Operation};

use service_com_amazonaws_eventbridgev2_awseventsv2 as eventsv2;

use eventsv2::ops::create_event_bus::CreateEventBus;
use eventsv2::ops::describe_event_bus::DescribeEventBus;
use eventsv2::ops::list_event_buses::ListEventBuses;
use eventsv2::ops::put_events::PutEvents;
use eventsv2::ops::put_raw_events::PutRawEvents;
use eventsv2::ops::types::{
    CreateEventBusInput, DescribeEventBusInput, EncryptionConfiguration, ListEventBusesInput,
    PutEventsInput, PutEventsRequestEntry, PutRawEventsInput, PutRawEventsRequestEntry,
    PutRawEventsSystemMetadata, UpdateEventBusInput,
};
use eventsv2::ops::update_event_bus::UpdateEventBus;

use crate::modelled_input_refusal::{
    encoded, fresh_client_token, refusal, rendered, POLL_DEADLINE, POLL_INTERVAL, REGION,
    WHOLE_PAGE,
};
// The awsQuery form encoder and the XML element reader this suite needs for its IAM and
// token-service calls are the ones `tests/all/sns_subscriber_delivery.rs` owns for this
// test binary, so a request is built and read exactly one way across the crate.
use crate::sns_subscriber_delivery::{form_encode, xml_text};

/// The access key id the account's own administrative calls present: neither the token
/// service nor IAM holds a record of it, so it resolves to the account's own published
/// credential — the position AWS account root credentials are in.
const ACCOUNT_KEY: &str = "AKIDTESTONLY";

/// The error shape a caller the authorities over a bus's key do not admit reads back, and
/// the whole `Message` of that class — fixed text, naming neither the key nor the caller.
/// Source: `smithy_query(query="shape",shape="AccessDeniedException")`, and
/// `eventsv2::state::KMS_ACCESS_DENIED_MESSAGE`.
const ACCESS_DENIED_EXCEPTION: &str = "AccessDeniedException";
const KMS_ACCESS_DENIED: &str = eventsv2::state::KMS_ACCESS_DENIED_MESSAGE;

/// The `X-Amz-Target` prefix of KMS's awsJson1_1 wire.
const KMS_TARGET_PREFIX: &str = "TrentService";

/// The name of the one inline policy a row's principal carries, so exactly one document
/// decides each row.
const POLICY_NAME: &str = "key-access";

/// The content type a raw publish states for the payload these rows carry.
const RAW_CONTENT_TYPE: &str = "application/json";

/// EventBridge V2, AWS KMS, IAM and the token service over ONE shared engine.
struct Emulator {
    router: MultiServiceRouter,
    engine: Arc<InMemoryEngine>,
}

fn emulator() -> Emulator {
    let engine: Arc<InMemoryEngine> = Arc::new(InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // The suite signs nothing: the `Authorization` header carries only the credential
    // scope, which is where a service reads the Region and the caller's access key id.
    router.set_request_authentication(false);
    router.register_service(eventsv2::EmulatedService::new(Arc::clone(&engine)));
    router.register_service(service_com_amazonaws_kms_trentservice::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_sts_awssecuritytokenservicev20110615::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    Emulator { router, engine }
}

/// The account every ARN below carries.
fn account() -> String {
    ::engine::emulator_account_id().to_string()
}

impl Emulator {
    /// One `rpcv2Cbor` call against this service presenting `access_key_id`, as its status
    /// and body. The access key id is what selects the principal the request speaks for.
    async fn call<O: Operation>(
        &self,
        access_key_id: &str,
        input: &O::Input,
    ) -> (u16, bytes::Bytes) {
        let request = http::Request::builder()
            .method("POST")
            .uri(format!("/service/AWSEventsV2/operation/{}", O::NAME))
            .header("host", format!("eventsv2.{REGION}.amazonaws.com"))
            .header("content-type", "application/cbor")
            .header("smithy-protocol", "rpc-v2-cbor")
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential={access_key_id}/20260101/{REGION}/events/\
                     aws4_request, SignedHeaders=host, Signature=0"
                ),
            )
            .body(bytes::Bytes::from(encoded::<O>(input)))
            .expect("a well-formed test request");
        let response = self.router.dispatch(request).await;
        (response.status().as_u16(), response.into_body())
    }

    /// The same call, requiring a 200 and decoding the modelled output.
    async fn ok<O: Operation>(
        &self,
        case: &str,
        access_key_id: &str,
        input: &O::Input,
    ) -> O::Output
    where
        O::Output: DeserializableStruct,
    {
        let (status, body) = self.call::<O>(access_key_id, input).await;
        assert_eq!(
            status,
            200,
            "case {case:?}: {} must answer 200, got {status} with {:?}",
            O::NAME,
            rendered(&body)
        );
        let codec = CborCodec::default();
        let mut deserializer = codec.create_deserializer(&body);
        O::Output::deserialize(&mut deserializer).unwrap_or_else(|error| {
            panic!(
                "case {case:?}: {}'s body must decode as its modelled output, got {error:?}",
                O::NAME
            )
        })
    }

    /// The same call, requiring the key-authorization refusal of this service: the status,
    /// the error shape and the whole `Message` a client reads.
    async fn refused_for_the_key<O: Operation>(
        &self,
        case: &str,
        access_key_id: &str,
        input: &O::Input,
    ) {
        let (status, body) = self.call::<O>(access_key_id, input).await;
        assert_eq!(
            status,
            403,
            "case {case:?}: {} must refuse the caller, got {status} with {:?}",
            O::NAME,
            rendered(&body)
        );
        let (code, message) = refusal(case, &body);
        assert_eq!(
            (code.as_str(), message.as_str()),
            (ACCESS_DENIED_EXCEPTION, KMS_ACCESS_DENIED),
            "case {case:?}: {} must answer this service's key refusal, got {code:?} {message:?}",
            O::NAME
        );
    }

    /// One awsQuery call against IAM or the token service, signed by the account's own
    /// credential, as its status and raw body.
    async fn query(
        &self,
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
        let request = http::Request::builder()
            .method("POST")
            .uri(format!("https://{signing_name}.amazonaws.com/"))
            .header("content-type", "application/x-www-form-urlencoded")
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential={ACCOUNT_KEY}/20260101/{REGION}/{signing_name}/\
                     aws4_request, SignedHeaders=host, Signature=0"
                ),
            )
            .body(bytes::Bytes::from(body))
            .expect("a well-formed awsQuery request");
        let response = self.router.dispatch(request).await;
        (
            response.status().as_u16(),
            String::from_utf8_lossy(response.body()).to_string(),
        )
    }

    /// An awsQuery call that must be served.
    async fn query_ok(
        &self,
        case: &str,
        signing_name: &str,
        version: &str,
        action: &str,
        parameters: &[(&str, String)],
    ) -> String {
        let (status, body) = self.query(signing_name, version, action, parameters).await;
        assert_eq!(
            status, 200,
            "case {case:?}: {action} must answer 200, got {status} with {body}"
        );
        body
    }

    /// One KMS call on its awsJson1_1 wire, signed by the account's own credential.
    async fn kms(&self, case: &str, operation: &str, request: &Value) -> Value {
        let built = http::Request::builder()
            .method("POST")
            .uri("/")
            .header("host", format!("kms.{REGION}.amazonaws.com"))
            .header("content-type", "application/x-amz-json-1.1")
            .header("x-amz-target", format!("{KMS_TARGET_PREFIX}.{operation}"))
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential={ACCOUNT_KEY}/20260101/{REGION}/kms/\
                     aws4_request, SignedHeaders=host, Signature=0"
                ),
            )
            .body(bytes::Bytes::from(
                serde_json::to_vec(request).expect("the request body serializes"),
            ))
            .expect("a well-formed KMS request");
        let response = self.router.dispatch(built).await;
        let status = response.status().as_u16();
        let raw = response.into_body();
        let parsed: Value = if raw.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&raw)
                .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&raw).to_string()))
        };
        assert_eq!(
            status, 200,
            "case {case:?}: KMS {operation} must answer 200, got {status} with {parsed}"
        );
        parsed
    }

    /// A symmetric encryption key, created through KMS's own `CreateKey` — so it carries
    /// the default key policy, which delegates the key to this account's own identities.
    async fn key(&self, case: &str, description: &str) -> String {
        let created = self
            .kms(case, "CreateKey", &json!({ "Description": description }))
            .await;
        created["KeyMetadata"]["Arn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: CreateKey reports an Arn, got {created}"))
            .to_string()
    }

    /// An IAM user called `name` carrying `policy` as its one inline policy; answers the
    /// access key id of a LONG-TERM key minted for it.
    async fn user_key(&self, case: &str, name: &str, policy: &Value) -> String {
        self.query_ok(
            case,
            "iam",
            "2010-05-08",
            "CreateUser",
            &[("UserName", name.to_string())],
        )
        .await;
        self.put_user_policy(case, name, policy).await;
        let minted = self
            .query_ok(
                case,
                "iam",
                "2010-05-08",
                "CreateAccessKey",
                &[("UserName", name.to_string())],
            )
            .await;
        xml_text(&minted, "AccessKeyId").unwrap_or_else(|| {
            panic!("case {case:?}: CreateAccessKey answered no AccessKeyId: {minted}")
        })
    }

    /// Make `policy` the whole inline policy of the user `name` from now on.
    async fn put_user_policy(&self, case: &str, name: &str, policy: &Value) {
        self.query_ok(
            case,
            "iam",
            "2010-05-08",
            "PutUserPolicy",
            &[
                ("UserName", name.to_string()),
                ("PolicyName", POLICY_NAME.to_string()),
                ("PolicyDocument", policy.to_string()),
            ],
        )
        .await;
    }

    /// A bus called `name`, created by the account's own credential under `key` when a
    /// case names one, and polled until it REPORTS `ACTIVE` — the state an update and a
    /// publish require of it.
    async fn active_bus(&self, case: &str, name: &str, key: Option<&str>) -> String {
        let arn = self
            .ok::<CreateEventBus<InMemoryEngine>>(
                case,
                ACCOUNT_KEY,
                &create_bus(name, key),
            )
            .await
            .event_bus_arn
            .unwrap_or_else(|| panic!("case {case:?}: CreateEventBus must report an EventBusArn"));
        let deadline = Instant::now() + POLL_DEADLINE;
        loop {
            let reported = self.described(case, &arn).await.state;
            if reported.as_deref() == Some("ACTIVE") {
                return arn;
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: the bus {arn} never reported ACTIVE, last reported {reported:?}"
            );
            tokio::time::sleep(POLL_INTERVAL).await;
        }
    }

    /// The bus at `arn` as `DescribeEventBus` reports it to the account's own credential.
    async fn described(
        &self,
        case: &str,
        arn: &str,
    ) -> eventsv2::ops::types::DescribeEventBusOutput {
        self.ok::<DescribeEventBus<InMemoryEngine>>(
            case,
            ACCOUNT_KEY,
            &DescribeEventBusInput {
                event_bus_arn: arn.to_string(),
            },
        )
        .await
    }

    /// The key identifier the bus at `arn` reports being encrypted under, and `None` when
    /// the read carries no `EncryptionConfiguration` at all.
    async fn reported_key(&self, case: &str, arn: &str) -> Option<String> {
        self.described(case, arn)
            .await
            .encryption_configuration
            .and_then(|configuration| configuration.kms_key_identifier)
    }

    /// The names of every bus the account holds.
    async fn bus_names(&self, case: &str) -> Vec<String> {
        self.ok::<ListEventBuses<InMemoryEngine>>(
            case,
            ACCOUNT_KEY,
            &ListEventBusesInput {
                max_results: WHOLE_PAGE,
                ..Default::default()
            },
        )
        .await
        .event_buses
        .unwrap_or_default()
        .into_iter()
        .filter_map(|held| held.name)
        .collect()
    }

    /// The ARN of the KMS key the bus at `arn` holds its data key sealed under, read out
    /// of this service's own store — `None` for a bus holding none.
    fn sealed_under(&self, arn: &str) -> Option<String> {
        let store = eventsv2::state::service_state(&*self.engine)
            .expect("the engine carries this service's store");
        let held = store.lock();
        held.bus(arn)
            .and_then(|bus| bus.data_key.as_ref().map(|key| key.key_arn.clone()))
    }

    /// Look again until the account's event history carries a call `event_name` this
    /// service made as its own service principal on the key `key_arn`.
    ///
    /// Polled for that CONDITION under a generous deadline, never for a fixed time.
    async fn await_service_principal_call(&self, case: &str, event_name: &str, key_arn: &str) {
        let log = ::service_common::on_behalf_of_calls::management_event_log(&*self.engine)
            .expect("the engine carries the account's event history");
        let deadline = Instant::now() + POLL_DEADLINE;
        loop {
            let seen: Vec<(String, Option<String>)> = log
                .lock()
                .iter()
                .filter(|event| {
                    event
                        .call
                        .resources
                        .iter()
                        .any(|resource| resource.resource_name == key_arn)
                })
                .map(|event| (event.call.event_name.clone(), event.call.invoked_by.clone()))
                .collect();
            if seen.iter().any(|(name, invoked_by)| {
                name == event_name
                    && invoked_by.as_deref() == Some(eventsv2::state::SERVICE_PRINCIPAL)
            }) {
                return;
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: no service-principal {event_name} on {key_arn} was recorded; \
                 calls seen on that key: {seen:?}"
            );
            tokio::time::sleep(POLL_INTERVAL).await;
        }
    }
}

/// A create of the bus `name`, encrypted under `key` when the case names one.
fn create_bus(name: &str, key: Option<&str>) -> CreateEventBusInput {
    CreateEventBusInput {
        name: name.to_string(),
        client_token: Some(fresh_client_token()),
        encryption_configuration: key.map(|key| EncryptionConfiguration {
            kms_key_identifier: Some(key.to_string()),
        }),
        ..Default::default()
    }
}

/// An update of the bus at `arn` that configures `key`, or the Amazon Web Services owned
/// key when the case names none — the empty `EncryptionConfiguration` a client sends to
/// return a bus to it.
fn update_key(arn: &str, key: Option<&str>) -> UpdateEventBusInput {
    UpdateEventBusInput {
        event_bus_arn: arn.to_string(),
        encryption_configuration: Some(EncryptionConfiguration {
            kms_key_identifier: key.map(ToString::to_string),
        }),
        ..Default::default()
    }
}

/// An identity-based document holding `statements`.
fn document(statements: Vec<Value>) -> Value {
    json!({ "Version": "2012-10-17", "Statement": statements })
}

/// One statement: `effect` of `action` over `resource`.
fn statement(effect: &str, action: Value, resource: &str) -> Value {
    json!({ "Effect": effect, "Action": action, "Resource": resource })
}

/// A document allowing exactly `actions` on `resource` and nothing else.
fn allowing(actions: &[&str], resource: &str) -> Value {
    document(vec![statement("Allow", json!(actions), resource)])
}

/// The key policy `CreateKey` writes by default — the statement that delegates the key to
/// this account's own identities — plus `extra`, so a row can state an authority of the
/// KEY beside the caller's own.
fn key_policy(extra: Vec<Value>) -> Value {
    let mut statements = vec![json!({
        "Sid": "Enable IAM User Permissions",
        "Effect": "Allow",
        "Principal": { "AWS": format!("arn:aws:iam::{}:root", account()) },
        "Action": "kms:*",
        "Resource": "*",
    })];
    statements.extend(extra);
    document(statements)
}

/// The ARN of the IAM user `name` of this account, the spelling a key policy names it by.
fn user_arn(name: &str) -> String {
    format!("arn:aws:iam::{}:user/{name}", account())
}

/// RULE, the create half: a bus is configured onto a customer managed key only where the
/// authorities over that key let the CALLING principal open what it seals; otherwise the
/// create is refused and no bus is minted — so the name it asked for is not enumerated.
#[tokio::test]
async fn a_bus_key_the_caller_cannot_open_is_refused() {
    let emulator = emulator();
    let key = emulator.key("the bus key", "the bus key").await;
    let other_key = emulator.key("another key", "another key").await;
    let user = "bus-creator";

    // (case, the document in force on the caller, whether the create is served)
    let rows: Vec<(&str, Value, bool)> = vec![
        (
            "the operation the use performs, on this key",
            allowing(&["kms:Decrypt"], &key),
            true,
        ),
        (
            "every action of the key service, on every key",
            allowing(&["kms:*"], "*"),
            true,
        ),
        (
            "the operation on every key of the account",
            allowing(&["kms:Decrypt"], "*"),
            true,
        ),
        (
            "every action of the key service except the one the use performs",
            allowing(&["kms:Encrypt", "kms:GenerateDataKey", "kms:DescribeKey"], &key),
            false,
        ),
        (
            "the operation, but only on another key",
            allowing(&["kms:Decrypt"], &other_key),
            false,
        ),
        (
            "no statement about the key service at all",
            allowing(&["events:*"], "*"),
            false,
        ),
        (
            "an explicit deny of the operation beside a wildcard grant",
            document(vec![
                statement("Allow", json!("kms:*"), "*"),
                statement("Deny", json!("kms:Decrypt"), "*"),
            ]),
            false,
        ),
    ];

    let caller = emulator
        .user_key("the caller", user, &allowing(&["kms:Decrypt"], &key))
        .await;
    for (index, (case, policy, served)) in rows.into_iter().enumerate() {
        emulator.put_user_policy(case, user, &policy).await;
        let name = format!("key-bus-{index}");
        let input = create_bus(&name, Some(&key));
        if served {
            let created = emulator
                .ok::<CreateEventBus<InMemoryEngine>>(case, &caller, &input)
                .await;
            assert_eq!(
                created
                    .encryption_configuration
                    .and_then(|configuration| configuration.kms_key_identifier),
                Some(key.clone()),
                "case {case:?}: an accepted create must report the key it was configured with"
            );
        } else {
            emulator
                .refused_for_the_key::<CreateEventBus<InMemoryEngine>>(case, &caller, &input)
                .await;
        }
        let names = emulator.bus_names(case).await;
        assert_eq!(
            names.contains(&name),
            served,
            "case {case:?}: expected the bus {name} enumerated={served}, got {names:?}"
        );
    }

    // The KEY's own policy is the other authority over the same use: a document that
    // denies this caller the operation refuses the create however wide its identity-based
    // grant is, and the create is served again once the key policy is back to the one
    // `CreateKey` wrote.
    emulator
        .put_user_policy("the key policy rows", user, &allowing(&["kms:*"], "*"))
        .await;
    let denied_by_the_key = key_policy(vec![json!({
        "Effect": "Deny",
        "Principal": { "AWS": user_arn(user) },
        "Action": "kms:Decrypt",
        "Resource": "*",
    })]);
    for (case, policy, served) in [
        (
            "the key's own policy denies this caller the operation",
            denied_by_the_key,
            false,
        ),
        ("the key policy CreateKey wrote", key_policy(Vec::new()), true),
    ] {
        emulator
            .kms(
                case,
                "PutKeyPolicy",
                &json!({ "KeyId": key, "PolicyName": "default", "Policy": policy.to_string() }),
            )
            .await;
        let name = format!("key-policy-bus-{}", u8::from(served));
        let input = create_bus(&name, Some(&key));
        if served {
            emulator
                .ok::<CreateEventBus<InMemoryEngine>>(case, &caller, &input)
                .await;
        } else {
            emulator
                .refused_for_the_key::<CreateEventBus<InMemoryEngine>>(case, &caller, &input)
                .await;
        }
        let names = emulator.bus_names(case).await;
        assert_eq!(
            names.contains(&name),
            served,
            "case {case:?}: expected the bus {name} enumerated={served}, got {names:?}"
        );
    }
}

/// RULE, the publish half: every event on a bus encrypted under a customer managed key is
/// sealed under that key, so a producer the authorities over it withhold it from publishes
/// nothing — and the bus's log proves it, because the first entry an admitted producer
/// publishes is still the bus's first.
#[tokio::test]
async fn a_publish_onto_an_encrypted_bus_needs_the_callers_key_access() {
    let emulator = emulator();
    let key = emulator.key("the bus key", "the bus key").await;
    let producer = "producer";
    let caller = emulator
        .user_key("the producer", producer, &allowing(&["events:*"], "*"))
        .await;

    // One bus per publish operation, so each row's log is its own.
    let events_bus = emulator
        .active_bus("PutEvents", "put-events-bus", Some(&key))
        .await;
    let raw_bus = emulator
        .active_bus("PutRawEvents", "put-raw-events-bus", Some(&key))
        .await;

    // Refused while the producer's policy says nothing about the key.
    emulator
        .refused_for_the_key::<PutEvents<InMemoryEngine>>(
            "a producer with no access to the bus's key",
            &caller,
            &put_events(&events_bus),
        )
        .await;
    emulator
        .refused_for_the_key::<PutRawEvents<InMemoryEngine>>(
            "a producer without decrypt on the bus's key",
            &caller,
            &put_raw_events(&raw_bus),
        )
        .await;

    // Granted the one operation the use performs, the identical calls are served — and
    // each reports SequenceNumber 1, so nothing the refused publishes carried was stored.
    emulator
        .put_user_policy(
            "the producer granted the key",
            producer,
            &document(vec![
                statement("Allow", json!("events:*"), "*"),
                statement("Allow", json!("kms:Decrypt"), &key),
            ]),
        )
        .await;
    let published = emulator
        .ok::<PutEvents<InMemoryEngine>>(
            "the admitted producer",
            &caller,
            &put_events(&events_bus),
        )
        .await;
    assert_eq!(
        (
            published.failed_entry_count,
            published
                .entries
                .as_ref()
                .and_then(|entries| entries.first())
                .and_then(|entry| entry.sequence_number.clone())
        ),
        (0, Some("1".to_string())),
        "case \"the admitted producer\": PutEvents must publish the bus's FIRST event, got \
         {published:?}"
    );
    let published = emulator
        .ok::<PutRawEvents<InMemoryEngine>>(
            "the admitted raw producer",
            &caller,
            &put_raw_events(&raw_bus),
        )
        .await;
    assert_eq!(
        (
            published.failed_entry_count,
            published
                .entries
                .as_ref()
                .and_then(|entries| entries.first())
                .and_then(|entry| entry.sequence_number.clone())
        ),
        (0, Some("1".to_string())),
        "case \"the admitted raw producer\": PutRawEvents must publish the bus's FIRST event, \
         got {published:?}"
    );
}

/// One `PutEvents` request onto `bus`.
fn put_events(bus: &str) -> PutEventsInput {
    PutEventsInput {
        event_bus_arn: bus.to_string(),
        entries: vec![PutEventsRequestEntry {
            source: "com.demo.orders".to_string(),
            detail_type: "OrderPlaced".to_string(),
            detail: Some(r#"{"id":"o-1"}"#.to_string()),
            ..Default::default()
        }],
        ..Default::default()
    }
}

/// One `PutRawEvents` request onto `bus`.
fn put_raw_events(bus: &str) -> PutRawEventsInput {
    PutRawEventsInput {
        event_bus_arn: bus.to_string(),
        entries: vec![PutRawEventsRequestEntry {
            data: br#"{"id":"o-1"}"#.to_vec(),
            metadata: None,
            system_metadata: PutRawEventsSystemMetadata {
                content_type: RAW_CONTENT_TYPE.to_string(),
                ..Default::default()
            },
        }],
        ..Default::default()
    }
}

/// RULE, the key-change half: moving a bus to another key OPENS its data key under the key
/// going out of force and SEALS it under the one coming in, so the caller needs each of
/// those operations on the key it is performed on — and an accepted change really rewraps
/// the data key, which the account's event history reports as a call this service made as
/// its own service principal on the new key.
#[tokio::test]
async fn a_key_change_is_judged_on_both_keys_and_rewraps_the_data_key() {
    let emulator = emulator();
    let current = emulator.key("the current key", "the current key").await;
    let incoming = emulator.key("the incoming key", "the incoming key").await;
    let user = "bus-admin";
    let caller = emulator
        .user_key("the caller", user, &allowing(&["kms:*"], "*"))
        .await;
    let bus = emulator
        .active_bus("the bus under test", "rewrapped-bus", Some(&current))
        .await;
    assert_eq!(
        emulator.sealed_under(&bus),
        Some(current.clone()),
        "a bus created under a customer managed key must hold its data key sealed under it"
    );

    // (case, the caller's document, whether the change is served)
    let rows: Vec<(&str, Value, bool)> = vec![
        (
            "no open on the key going out of force",
            document(vec![
                statement("Allow", json!("kms:*"), &incoming),
                statement("Allow", json!(["kms:Encrypt", "kms:DescribeKey"]), &current),
            ]),
            false,
        ),
        (
            "no seal on the key coming in",
            document(vec![
                statement("Allow", json!("kms:*"), &current),
                statement("Allow", json!(["kms:Decrypt", "kms:DescribeKey"]), &incoming),
            ]),
            false,
        ),
        (
            "both halves of the change",
            document(vec![
                statement("Allow", json!("kms:Decrypt"), &current),
                statement("Allow", json!("kms:Encrypt"), &incoming),
            ]),
            true,
        ),
    ];

    for (case, policy, served) in rows {
        emulator.put_user_policy(case, user, &policy).await;
        let input = update_key(&bus, Some(&incoming));
        if served {
            let updated = emulator
                .ok::<UpdateEventBus<InMemoryEngine>>(case, &caller, &input)
                .await;
            assert_eq!(
                updated
                    .encryption_configuration
                    .and_then(|configuration| configuration.kms_key_identifier),
                Some(incoming.clone()),
                "case {case:?}: an accepted change must report the key it moved to"
            );
        } else {
            emulator
                .refused_for_the_key::<UpdateEventBus<InMemoryEngine>>(case, &caller, &input)
                .await;
        }
        let expected = if served { &incoming } else { &current };
        assert_eq!(
            emulator.reported_key(case, &bus).await.as_ref(),
            Some(expected),
            "case {case:?}: expected the bus to report {expected}"
        );
        assert_eq!(
            emulator.sealed_under(&bus).as_ref(),
            Some(expected),
            "case {case:?}: expected the bus's data key sealed under {expected}"
        );
    }

    // The rewrap is a call on each key: the data key was opened under the key going out of
    // force and sealed under the one coming in, both as this service's own principal.
    emulator
        .await_service_principal_call("the rewrap", "Decrypt", &current)
        .await;
    emulator
        .await_service_principal_call("the rewrap", "Encrypt", &incoming)
        .await;
}

/// RULE, the owned-key half: an empty `EncryptionConfiguration` returns a bus to the
/// Amazon Web Services owned key, which a read reports by carrying NO configuration at all
/// — and the bus keeps taking events and can move back onto a customer managed key.
#[tokio::test]
async fn a_bus_moves_between_the_owned_key_and_a_customer_key() {
    let emulator = emulator();
    let key = emulator.key("the bus key", "the bus key").await;
    let bus = emulator
        .active_bus("the bus under test", "owned-key-bus", Some(&key))
        .await;

    // (case, the key the update configures, what a read must then report)
    let rows: Vec<(&str, Option<&str>, Option<String>)> = vec![
        (
            "an empty EncryptionConfiguration",
            None,
            None,
        ),
        (
            "back onto the customer managed key",
            Some(key.as_str()),
            Some(key.clone()),
        ),
        (
            "an empty EncryptionConfiguration again",
            None,
            None,
        ),
    ];

    for (case, configured, expected) in rows {
        let updated = emulator
            .ok::<UpdateEventBus<InMemoryEngine>>(case, ACCOUNT_KEY, &update_key(&bus, configured))
            .await;
        assert_eq!(
            updated
                .encryption_configuration
                .and_then(|configuration| configuration.kms_key_identifier),
            expected,
            "case {case:?}: the update must report the key the bus is left on"
        );
        assert_eq!(
            emulator.reported_key(case, &bus).await,
            expected,
            "case {case:?}: a read must report the key the bus is left on"
        );
        assert_eq!(
            emulator.described(case, &bus).await.encryption_configuration.is_some(),
            expected.is_some(),
            "case {case:?}: a bus on the Amazon Web Services owned key must carry no \
             EncryptionConfiguration at all"
        );
        assert_eq!(
            emulator.sealed_under(&bus),
            expected,
            "case {case:?}: a bus holds a data key exactly while it is on a customer managed key"
        );

        // It keeps delivering either way: the publish is served and the log grows.
        let published = emulator
            .ok::<PutEvents<InMemoryEngine>>(case, ACCOUNT_KEY, &put_events(&bus))
            .await;
        assert_eq!(
            published.failed_entry_count, 0,
            "case {case:?}: the bus must keep taking events, got {published:?}"
        );
    }
}
