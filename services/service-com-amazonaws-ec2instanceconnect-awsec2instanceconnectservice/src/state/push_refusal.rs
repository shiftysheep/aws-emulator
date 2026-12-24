// SPDX-License-Identifier: CC0-1.0

//! The two refusals both key pushes answer the same way, each stated once.
//!
//! Both operations of this service push a short-lived SSH public key at an EC2 instance, and
//! two of the refusals they can answer with are decided ELSEWHERE and only worded here:
//!
//! * which answer each outcome of the IAM gate becomes — a credential the identity store does
//!   not hold as valid is the modelled `AuthException`, and a call the caller's policies do
//!   not allow is AWS's own `AccessDeniedException` ([`refused`], over
//!   [`super::authorization::Refusal`], which is what carries WHICH of the two happened out of
//!   the gate);
//! * which answer a lifecycle state that cannot take a key becomes, and the sentence it
//!   carries ([`connect_refused`], over [`super::ConnectBlocked`], which is what
//!   [`super::InstanceState::blocks_connect`] decided);
//! * which answer a hop into the OWNER of the instance that EC2 refused becomes
//!   ([`hop_refused`], over [`super::ec2::HopRefusal`], which is what
//!   [`super::ec2`] read off the error code EC2 answered that hop with).
//!
//! Each rule is one decision of this service, so it is stated once here rather than once per
//! handler: a change to either — a further outcome, or a different answer for one of them —
//! is then made in the one place both pushes read it from, the way the fallback rule for
//! resolving the instance lives on [`super::ec2::InstanceLookup::resolve`] and the
//! state-to-outcome rule on [`super::InstanceState::blocks_connect`].
//!
//! What differs between the two operations is only WHICH enum carries a modelled shape, since
//! each operation's error channel is its own type: that one per-operation fact is what
//! [`PushRefusal`] supplies, implemented beside each handler's error enum, so the rule itself
//! stays generic over it.
//!
//! The statuses are not chosen here: a modelled shape keeps whatever
//! [`crate::scaffolded::client_error_status`] gives it, and the authorization refusal keeps
//! the 403 that layer answers with ([`crate::scaffolded::Scaffolded::http_status`]).

use super::authorization::Refusal;
use super::ec2::HopRefusal;
use super::{ConnectBlocked, InstanceState};
use crate::ops::types::{
    AuthException, EC2InstanceStateInvalidException, EC2InstanceUnavailableException,
    ServiceException, ThrottlingException,
};
use crate::scaffolded::Scaffolded;

/// The modelled shapes a key push is refused with, as the operation's OWN error enum names
/// them.
///
/// One implementation per operation, beside that operation's `#[operation_error]` enum, each
/// arm being nothing but the variant the enum spells it with — so the rules in this module,
/// which decide WHICH shape and WHAT it says, are written once for both pushes.
///
/// Every operation that pushes a key models all three shapes
/// (`smithy_query(query="digest")`), which is why one trait covers both.
pub trait PushRefusal: Sized {
    /// `AuthException` — "Either your AWS credentials are not valid or you do not have access
    /// to the EC2 instance."
    fn auth_exception(error: AuthException) -> Self;

    /// `EC2InstanceUnavailableException` — "The instance is currently unavailable. Wait a few
    /// minutes and try again."
    fn ec2_instance_unavailable(error: EC2InstanceUnavailableException) -> Self;

    /// `EC2InstanceStateInvalidException` — "Unable to connect because the instance is not in
    /// a valid state. Connecting to a stopped or terminated instance is not supported."
    fn ec2_instance_state_invalid(error: EC2InstanceStateInvalidException) -> Self;

    /// `ThrottlingException` — "The requests were made too frequently and have been
    /// throttled. Wait a while and try again. To increase the limit on your request
    /// frequency, contact AWS Support."
    fn throttling(error: ThrottlingException) -> Self;

    /// `ServiceException` — "The service encountered an error. Follow the instructions in the
    /// error message and try again."
    fn service_exception(error: ServiceException) -> Self;
}

/// The answer a push is given when a hop into the owner of the instance was REFUSED by EC2:
/// which answer each refusal becomes, for both operations.
///
/// A push is served against what EC2 answered about the instance ([`super::ec2`]), so a call
/// EC2 refused leaves the push undecidable — and nothing this service holds of its own stands
/// in for EC2's answer. What the caller is told is what happened: a call refused for the rate
/// it was made at is the modelled shape for a request that was throttled, one refused for the
/// caller is the modelled shape for credentials that are not valid or that do not reach the
/// instance, and anything else EC2 would not serve is the modelled shape for a failure of the
/// service itself. Each sentence is the one the model documents for the shape, so a client
/// reads the same text it would from AWS.
#[must_use]
pub fn hop_refused<E: PushRefusal>(refusal: HopRefusal) -> Scaffolded<E> {
    Scaffolded::Modeled(match refusal {
        HopRefusal::Throttled => E::throttling(ThrottlingException {
            message: Some(
                "The requests were made too frequently and have been throttled. Wait a while \
                 and try again. To increase the limit on your request frequency, contact AWS \
                 Support."
                    .to_string(),
            ),
        }),
        HopRefusal::NotAuthorized => E::auth_exception(AuthException {
            message: Some(
                "Either your AWS credentials are not valid or you do not have access to the \
                 EC2 instance."
                    .to_string(),
            ),
        }),
        HopRefusal::Failed => E::service_exception(ServiceException {
            message: Some(
                "The service encountered an error. Follow the instructions in the error \
                 message and try again."
                    .to_string(),
            ),
        }),
    })
}

/// The answer a push the IAM gate withheld is given: which of the gate's two refusals becomes
/// which answer, for both operations.
///
/// A credential the identity store does not hold as valid speaks for no principal, so no
/// policy was consulted at all: the failure is the credential itself, and the model declares a
/// shape for exactly that case, so it is answered with that modelled shape carrying the
/// gate's sentence. A principal whose policies do not allow the call is AWS's own
/// authorization answer, which this service's model declares no shape for, so it is carried by
/// [`Scaffolded::access_denied`] instead.
///
/// The wording of each refusal is the gate's ([`super::authorization`]); this maps it to a
/// channel and adds nothing to it.
#[must_use]
pub fn refused<E: PushRefusal>(refusal: Refusal) -> Scaffolded<E> {
    match refusal {
        Refusal::InvalidCredential(message) => Scaffolded::Modeled(E::auth_exception(
            AuthException {
                message: Some(message),
            },
        )),
        Refusal::NotAuthorized(message) => Scaffolded::access_denied(message),
    }
}

/// The answer a push at an instance whose lifecycle state cannot take a key is given: which
/// variant each outcome becomes and the sentence it carries, for both operations.
///
/// `blocked` and `state` are what [`super::Instance::connect_blocked`] decided — the outcome
/// and the state the refusal states the instance was found in, a fact only whoever answered
/// for the instance can establish, which is why the state is named in the message rather than
/// described in general terms.
///
/// The sentences follow the shapes the model documents: an instance that cannot yet be reached
/// is "currently unavailable. Wait a few minutes and try again."
/// (`EC2InstanceUnavailableException`), and one that is stopped, terminated or on its way to
/// either is the state in which "connecting to a stopped or terminated instance is not
/// supported" (`EC2InstanceStateInvalidException`).
#[must_use]
pub fn connect_refused<E: PushRefusal>(
    instance_id: &str,
    blocked: ConnectBlocked,
    state: InstanceState,
) -> Scaffolded<E> {
    Scaffolded::Modeled(match blocked {
        ConnectBlocked::NotYetAvailable => E::ec2_instance_unavailable(
            EC2InstanceUnavailableException {
                message: Some(format!(
                    "Instance {instance_id} is {} and is currently unavailable. Wait a few \
                     minutes and try again.",
                    state.as_str()
                )),
            },
        ),
        ConnectBlocked::InvalidState => E::ec2_instance_state_invalid(
            EC2InstanceStateInvalidException {
                message: Some(format!(
                    "Instance {instance_id} is in state {}; connecting to a stopped or \
                     terminated instance is not supported",
                    state.as_str()
                )),
            },
        ),
    })
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use bytes::Bytes;
    use serde_json::{json, Value};
    use smithy_server_runtime::{MultiServiceRouter, OperationError};

    use super::{
        connect_refused, hop_refused, refused, ConnectBlocked, HopRefusal, InstanceState, Refusal,
    };
    use crate::ops::send_serial_console_ssh_public_key::SendSerialConsoleSSHPublicKeyErrorModeled;
    use crate::ops::send_ssh_public_key::SendSSHPublicKeyErrorModeled;
    use crate::state::{Instance, SERIAL_CONSOLE_PORT};

    /// The `X-Amz-Target` values this service's wire protocol names its operations by
    /// (`OPERATIONS.md`: `AWSEC2InstanceConnectService.<OperationName>`).
    const SEND_SSH: &str = "AWSEC2InstanceConnectService.SendSSHPublicKey";
    const SEND_SERIAL: &str = "AWSEC2InstanceConnectService.SendSerialConsoleSSHPublicKey";

    /// A SigV4 credential scope naming this service's signing name, which is how the router
    /// picks the service out. The harness switches request authentication off, so the
    /// signature itself is never verified and need not be real.
    const AUTHORIZATION: &str = "AWS4-HMAC-SHA256 \
         Credential=AKIDEXAMPLE/20260101/us-east-1/ec2-instance-connect/aws4_request, \
         SignedHeaders=host;x-amz-target, Signature=00";

    /// The instance every case below pushes at.
    const INSTANCE_ID: &str = "i-0a1b2c3d4e5f60718";

    /// Key material satisfying the modelled `SSHPublicKey` length (80..4096).
    fn ssh_key() -> String {
        format!("ssh-ed25519 {} probe@emulator", "A".repeat(80))
    }

    /// The error code an awsJson1_1 error envelope carries in `__type`, or `""` for a body
    /// that carries none (a success).
    fn error_code(body: &Value) -> String {
        body.get("__type")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .rsplit('#')
            .next()
            .unwrap_or_default()
            .to_string()
    }

    /// The `message` an error envelope carries, or `""`.
    fn message(body: &Value) -> String {
        body.get("message")
            .or_else(|| body.get("Message"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }

    /// One emulator with only this service mounted, driving real `POST /` requests through
    /// the router — the same path a signed SDK request takes.
    struct Emulator {
        engine: Arc<engine::InMemoryEngine>,
        router: MultiServiceRouter,
    }

    impl Emulator {
        fn new() -> Self {
            let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
            let mut router = MultiServiceRouter::new();
            router.set_request_authentication(false);
            router.register_service(crate::EmulatedService::new(Arc::clone(&engine)));
            Self { engine, router }
        }

        /// Register `instance`, and turn the account's serial-console access on, which is
        /// what EC2's `EnableSerialConsoleAccess` does — so no serial-console push below is
        /// refused for the account instead of for the instance.
        fn register(&self, instance: Instance) {
            let state = crate::state::service_state(&*self.engine)
                .expect("the service state must be reachable");
            let mut guard = state.lock();
            guard.register_instance(instance);
            guard.serial_console_access_enabled = true;
        }

        /// How many keys this service's store holds, so a refused push is seen to have
        /// stored nothing and a served one to have stored its key.
        fn stored_key_count(&self) -> usize {
            let state = crate::state::service_state(&*self.engine)
                .expect("the service state must be reachable");
            let guard = state.lock();
            guard.pushed_keys.len() + guard.serial_console_keys.len()
        }

        /// One push at `target`.
        async fn push(&self, target: &str) -> (u16, Value) {
            let body = if target == SEND_SSH {
                json!({
                    "InstanceId": INSTANCE_ID,
                    "InstanceOSUser": "ec2-user",
                    "SSHPublicKey": ssh_key(),
                })
            } else {
                json!({
                    "InstanceId": INSTANCE_ID,
                    "SerialPort": SERIAL_CONSOLE_PORT,
                    "SSHPublicKey": ssh_key(),
                })
            };
            let request = ::http::Request::builder()
                .method("POST")
                .uri("/")
                .header("host", "ec2-instance-connect.us-east-1.amazonaws.com")
                .header("content-type", "application/x-amz-json-1.1")
                .header("x-amz-target", target)
                .header("authorization", AUTHORIZATION)
                .body(Bytes::from(
                    serde_json::to_vec(&body).expect("serialize the request body"),
                ))
                .expect("build the request");
            let response = self.router.dispatch(request).await;
            let status = response.status().as_u16();
            let parsed: Value = if response.body().is_empty() {
                Value::Null
            } else {
                serde_json::from_slice(response.body()).unwrap_or(Value::Null)
            };
            (status, parsed)
        }
    }

    /// The wire answer a refusal of one operation renders as: the error code a client
    /// branches on and the status this service answers it with.
    fn answer<E: OperationError>(error: &super::Scaffolded<E>) -> (&'static str, u16) {
        (error.shape_name(), error.http_status())
    }

    /// RULE: each way EC2 can refuse a hop this service makes becomes ONE answer carrying ONE
    /// sentence, the same for every operation that pushes a key — the sentence the model
    /// documents for the shape, because a client reads the same text it would from AWS.
    ///
    /// The rows span what the rule generalises over: every refusal a hop can come back with,
    /// taken through every operation's error channel, with the wire code, the status and the
    /// displayed text read back through that channel.
    #[test]
    fn each_refused_hop_becomes_the_same_answer_for_every_operation() {
        let rows = [
            (
                HopRefusal::Throttled,
                "ThrottlingException",
                400u16,
                "The requests were made too frequently and have been throttled. Wait a while \
                 and try again. To increase the limit on your request frequency, contact AWS \
                 Support.",
            ),
            (
                HopRefusal::NotAuthorized,
                "AuthException",
                400,
                "Either your AWS credentials are not valid or you do not have access to the \
                 EC2 instance.",
            ),
            (
                HopRefusal::Failed,
                "ServiceException",
                500,
                "The service encountered an error. Follow the instructions in the error \
                 message and try again.",
            ),
        ];
        for (refusal, expected_code, expected_status, expected_message) in rows {
            let case = format!("{refusal:?}");
            let push = hop_refused::<SendSSHPublicKeyErrorModeled>(refusal);
            let serial = hop_refused::<SendSerialConsoleSSHPublicKeyErrorModeled>(refusal);
            for (operation, rendered, displayed) in [
                ("SendSSHPublicKey", answer(&push), push.to_string()),
                (
                    "SendSerialConsoleSSHPublicKey",
                    answer(&serial),
                    serial.to_string(),
                ),
            ] {
                assert_eq!(
                    rendered,
                    (expected_code, expected_status),
                    "case {case:?} on {operation}: expected {expected_code:?} \
                     {expected_status}, got {rendered:?}"
                );
                assert!(
                    displayed.contains(expected_message),
                    "case {case:?} on {operation}: expected the sentence \
                     {expected_message:?}, got {displayed:?}"
                );
            }
        }
    }

    /// RULE: each outcome of the IAM gate becomes ONE answer, the same for every operation
    /// that pushes a key — a credential the identity store does not hold as valid the
    /// modelled `AuthException` (which this service answers with its own client-error status),
    /// and a call the caller's policies do not allow AWS's own `AccessDeniedException` with
    /// the 403 that layer answers.
    ///
    /// The rows span what the rule generalises over: every outcome the gate can reach, taken
    /// through every operation's error channel.
    #[test]
    fn each_gate_refusal_becomes_the_same_answer_for_every_operation() {
        let rows = [
            (
                Refusal::InvalidCredential("a credential that is not valid".to_string()),
                ("AuthException", 400u16),
            ),
            (
                Refusal::NotAuthorized("no policy allows the call".to_string()),
                ("AccessDeniedException", 403),
            ),
        ];
        for (refusal, expected) in rows {
            let case = format!("{refusal:?}");
            let push = refused::<SendSSHPublicKeyErrorModeled>(refusal.clone());
            let serial = refused::<SendSerialConsoleSSHPublicKeyErrorModeled>(refusal);
            assert_eq!(
                answer(&push),
                expected,
                "case {case:?} on SendSSHPublicKey: expected {expected:?}, got {:?}",
                answer(&push)
            );
            assert_eq!(
                answer(&serial),
                expected,
                "case {case:?} on SendSerialConsoleSSHPublicKey: expected {expected:?}, got \
                 {:?}",
                answer(&serial)
            );
        }
    }

    /// RULE: each outcome a lifecycle state is blocked with becomes ONE answer carrying ONE
    /// sentence, the same for every operation that pushes a key, with the instance and the
    /// state it was found in named in it.
    ///
    /// The rows span what the rule generalises over: both outcomes, each over several of the
    /// states EC2 can report, taken through every operation's error channel. The displayed
    /// text is read back through the channel, so a variant worded differently per operation
    /// would fail.
    #[test]
    fn each_blocked_state_becomes_the_same_answer_for_every_operation() {
        let rows = [
            (
                ConnectBlocked::InvalidState,
                InstanceState::Stopped,
                "EC2InstanceStateInvalidException",
                400u16,
                "Instance i-0a1b2c3d4e5f60718 is in state stopped; connecting to a stopped or \
                 terminated instance is not supported",
            ),
            (
                ConnectBlocked::InvalidState,
                InstanceState::ShuttingDown,
                "EC2InstanceStateInvalidException",
                400,
                "Instance i-0a1b2c3d4e5f60718 is in state shutting-down; connecting to a \
                 stopped or terminated instance is not supported",
            ),
            (
                ConnectBlocked::NotYetAvailable,
                InstanceState::Pending,
                "EC2InstanceUnavailableException",
                503,
                "Instance i-0a1b2c3d4e5f60718 is pending and is currently unavailable. Wait a \
                 few minutes and try again.",
            ),
            (
                ConnectBlocked::NotYetAvailable,
                InstanceState::Running,
                "EC2InstanceUnavailableException",
                503,
                "Instance i-0a1b2c3d4e5f60718 is running and is currently unavailable. Wait a \
                 few minutes and try again.",
            ),
        ];
        for (blocked, state, expected_code, expected_status, expected_message) in rows {
            let case = format!("{blocked:?} in state {}", state.as_str());
            let push =
                connect_refused::<SendSSHPublicKeyErrorModeled>(INSTANCE_ID, blocked, state);
            let serial = connect_refused::<SendSerialConsoleSSHPublicKeyErrorModeled>(
                INSTANCE_ID,
                blocked,
                state,
            );
            for (operation, rendered, displayed) in [
                ("SendSSHPublicKey", answer(&push), push.to_string()),
                (
                    "SendSerialConsoleSSHPublicKey",
                    answer(&serial),
                    serial.to_string(),
                ),
            ] {
                assert_eq!(
                    rendered,
                    (expected_code, expected_status),
                    "case {case:?} on {operation}: expected \
                     {expected_code:?} {expected_status}, got {rendered:?}"
                );
                assert!(
                    displayed.contains(expected_message),
                    "case {case:?} on {operation}: expected the sentence \
                     {expected_message:?}, got {displayed:?}"
                );
            }
        }
    }

    /// The same rule, driven END TO END through both operations: a real request at an
    /// instance in a state that cannot take a key is answered with the shared refusal, byte
    /// for byte the same on both, and leaves no key behind — while the same request at an
    /// instance that can take one is served, so neither row passes on a canned answer.
    ///
    /// The rows span the states EC2 can report: the four a push is refused for, the two it is
    /// served for, and the record whose state nothing established, which refuses nothing.
    #[tokio::test]
    async fn both_operations_answer_a_blocked_state_through_the_shared_refusal() {
        let refusals = [
            InstanceState::Stopping,
            InstanceState::Stopped,
            InstanceState::ShuttingDown,
            InstanceState::Terminated,
        ];
        for state in refusals {
            let expected_message = format!(
                "Instance {INSTANCE_ID} is in state {}; connecting to a stopped or terminated \
                 instance is not supported",
                state.as_str()
            );
            for target in [SEND_SSH, SEND_SERIAL] {
                let case = format!("{target} at an instance in state {}", state.as_str());
                let emulator = Emulator::new();
                emulator.register(
                    Instance::new(
                        INSTANCE_ID,
                        "us-east-1a",
                        "m5.large",
                        InstanceState::Running,
                        /* serial_console_supported */ true,
                    )
                    .in_state(state),
                );
                let (status, body) = emulator.push(target).await;
                assert_eq!(
                    error_code(&body),
                    "EC2InstanceStateInvalidException",
                    "case {case:?}: expected the state refusal, got {status} {body}"
                );
                assert_eq!(
                    status, 400,
                    "case {case:?}: expected HTTP 400, got {status} {body}"
                );
                assert_eq!(
                    message(&body),
                    expected_message,
                    "case {case:?}: expected {expected_message:?}, got {body}"
                );
                assert_eq!(
                    emulator.stored_key_count(),
                    0,
                    "case {case:?}: a refused push must store no key"
                );
            }
        }

        for state in [
            Some(InstanceState::Running),
            Some(InstanceState::Pending),
            None,
        ] {
            for target in [SEND_SSH, SEND_SERIAL] {
                let case = format!("{target} at an instance in {state:?}");
                let emulator = Emulator::new();
                let mut instance = Instance::new(
                    INSTANCE_ID,
                    "us-east-1a",
                    "m5.large",
                    InstanceState::Running,
                    /* serial_console_supported */ true,
                );
                instance.state = state;
                emulator.register(instance);
                let (status, body) = emulator.push(target).await;
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected the push to be served, got {status} {body}"
                );
                assert_eq!(
                    emulator.stored_key_count(),
                    1,
                    "case {case:?}: a served push must store its key"
                );
            }
        }
    }
}
