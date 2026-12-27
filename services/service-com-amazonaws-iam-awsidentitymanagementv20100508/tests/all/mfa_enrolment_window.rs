// SPDX-License-Identifier: CC0-1.0

//! The ENROLMENT window of a virtual MFA device, end to end over the awsQuery wire.
//!
//! The rule under test: **`EnableMFADevice` associates the device with the named user for any
//! pair of pass codes that device's own seed emits in two consecutive time steps within the
//! enrolment span, including a pair generated before the request is handled; only a pair no step
//! of that span emits is refused `InvalidAuthenticationCode` (HTTP 403).** AWS states the
//! outcome of a late submission itself: "submit your request immediately after generating the
//! authentication codes. If you generate the codes and then wait too long to submit the request,
//! the MFA device successfully associates with the user but the MFA device becomes out of sync.
//! This happens because time-based one-time passwords (TOTP) expire after a short period of
//! time. If this happens, you can resync the device"
//! (`EnableMFADeviceRequest$AuthenticationCode1`) — so a stale pair of the device's own codes
//! leaves the holder owing a resynchronisation, not a refusal, and a client that reads
//! `Base32StringSeed` and submits the codes of the step before this one and of this one — the
//! flow an authenticator-app integration performs — enrols the device.
//!
//! The step a presented pass code belongs to is counted from the emulator's own clock, the one
//! every other time-dependent fact of this service is decided against, so the second test crosses
//! the caller's delay by MOVING that clock rather than by waiting for it: the pair is generated
//! at the instant the clock stands at and the request is handled a known span later, with nothing
//! in the test depending on how fast the host runs.
//!
//! The table's rows differ along what the rule generalises over: how far the step the pair was
//! emitted in stands from the step the request is handled in (both edges of the enrolment span,
//! one step past each of them, an unrelated instant) and the shape of a pair that is not two of
//! the device's codes in a row (the same code twice, the pair reversed).
//!
//! The suite computes the pass codes itself, from RFC 6238's definition over the seed the create
//! answered with — the arithmetic a holder of the device does — so a wrong algorithm in the
//! service cannot be the reason a row passes. Those helpers, and the user and device fixtures,
//! are the ones `tests/all/virtual_mfa_device_enablement.rs` owns; the awsQuery harness is
//! `tests/all/user_lifecycle.rs`'s.

use std::time::Duration;

use service_com_amazonaws_iam_awsidentitymanagementv20100508::state;
use smithy_server_runtime::MultiServiceRouter;

use crate::user_lifecycle::{call, element, elements, error_code, router_with_engine};
use crate::virtual_mfa_device_enablement::{current_step, given_device, given_user, pass_code, TIME_STEP};

/// The IAM user every row enrols a device for.
const USER: &str = "mfa-enrollee";

/// The virtual MFA device every row enrols.
const DEVICE: &str = "enrolled-device";

/// The sentence IAM refuses a pair of codes the device's seed does not emit in two consecutive
/// steps of the enrolment span with: entirely fixed text, quoting neither code back.
const INVALID_AUTHENTICATION_CODE: &str = "Authentication code for device is not valid.";

/// One `EnableMFADevice` call for [`USER`].
async fn enable(
    router: &MultiServiceRouter,
    serial_number: &str,
    codes: (&str, &str),
) -> (u16, String) {
    call(
        router,
        "EnableMFADevice",
        &[
            ("UserName", USER),
            ("SerialNumber", serial_number),
            ("AuthenticationCode1", codes.0),
            ("AuthenticationCode2", codes.1),
        ],
    )
    .await
}

/// The account's ASSIGNED virtual MFA devices as the listing reports them, as the response body:
/// the operation's own output shape is `Unit`, so this listing is where an enrolment — the
/// device's serial, and the user named for it — is observable.
async fn assigned(router: &MultiServiceRouter, case: &str) -> String {
    let (status, body) = call(
        router,
        "ListVirtualMFADevices",
        &[("AssignmentStatus", "Assigned")],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the account's devices must be listable, got {status}: {body}"
    );
    body
}

/// The time step the SERVICE counts a presented pass code's step from: the step the emulator's
/// own clock stands in, read through the same function the handler reads it through.
fn service_step(engine: &engine::InMemoryEngine) -> u64 {
    let reads = state::clock_now(engine);
    let seconds =
        u64::try_from(reads.secs()).expect("the emulator's clock stands past the UNIX epoch");
    seconds / TIME_STEP.as_secs()
}

/// WHICH pair of codes a row presents.
#[derive(Debug, Clone, Copy)]
enum Codes {
    /// The pair the device emits in the two consecutive steps starting `offset` steps from the
    /// step the request is handled in: a pair generated that many steps before (negative) or
    /// after (positive) the handling.
    EmittedAt(i64),
    /// The same code twice, which is one code rather than two in a row.
    Repeated,
    /// The pair in the wrong order.
    Reversed,
}

impl Codes {
    /// The pair as this row presents it, for a device provisioned with `seed` whose enrolment is
    /// decided in the time step `step`.
    fn pair(self, seed: &str, step: u64) -> (String, String) {
        match self {
            Self::EmittedAt(offset) => {
                let from = step.saturating_add_signed(offset);
                (pass_code(seed, from), pass_code(seed, from + 1))
            }
            Self::Repeated => {
                let code = pass_code(seed, step);
                (code.clone(), code)
            }
            Self::Reversed => (pass_code(seed, step + 1), pass_code(seed, step)),
        }
    }
}

/// One row of the code table: what is presented, and whether the enrolment is served.
struct Row {
    case: &'static str,
    codes: Codes,
    /// Whether the enrolment is served (HTTP 200) rather than refused 403.
    served: bool,
}

/// The rows, over the enrolment span this service decides an enrolment within
/// ([`state::PASS_CODE_ENROLMENT_DRIFT_STEPS`]): both of its edges, one step past each of them,
/// the pair of the step before the handling (the one a client that read the seed and generated
/// the codes a moment earlier presents), a pair of an unrelated instant, and the two shapes that
/// are not two of the device's codes in a row.
fn rows() -> Vec<Row> {
    let span = i64::try_from(state::PASS_CODE_ENROLMENT_DRIFT_STEPS)
        .expect("the enrolment span is a few steps wide");
    vec![
        Row {
            case: "the pair of the step the request is handled in",
            codes: Codes::EmittedAt(0),
            served: true,
        },
        Row {
            case: "the pair of the step before and the step of the handling",
            codes: Codes::EmittedAt(-1),
            served: true,
        },
        Row {
            case: "a pair one step ahead of the handling",
            codes: Codes::EmittedAt(1),
            served: true,
        },
        Row {
            case: "a pair at the trailing edge of the enrolment span",
            codes: Codes::EmittedAt(-span),
            served: true,
        },
        Row {
            case: "a pair at the leading edge of the enrolment span",
            codes: Codes::EmittedAt(span),
            served: true,
        },
        Row {
            case: "a pair one step past the trailing edge",
            codes: Codes::EmittedAt(-span - 1),
            served: false,
        },
        Row {
            case: "a pair one step past the leading edge",
            codes: Codes::EmittedAt(span + 1),
            served: false,
        },
        Row {
            case: "a pair of an unrelated instant",
            codes: Codes::EmittedAt(500),
            served: false,
        },
        Row {
            case: "the same code twice",
            codes: Codes::Repeated,
            served: false,
        },
        Row {
            case: "the pair in the wrong order",
            codes: Codes::Reversed,
            served: false,
        },
    ]
}

/// RULE: a pair of pass codes the device's own seed emits in two consecutive time steps of the
/// enrolment span associates the device with the named user, however far inside that span the
/// pair was emitted; a pair no step of the span emits, and a pair that is not two of its codes in
/// a row, are refused 403 `InvalidAuthenticationCode` with AWS's fixed sentence and leave the
/// device assigned to nobody.
#[tokio::test]
async fn a_pair_of_the_device_s_consecutive_codes_enrols_it_across_the_enrolment_span() {
    for row in rows() {
        let case = row.case;
        let (router, engine) = router_with_engine();
        // The step the enrolment is decided in is fixed for the whole row, so a step boundary
        // crossed while the row runs cannot move a pair from one side of the span to the other.
        service_common::clock::stop(&*engine).expect("the in-memory engine holds a clock");
        given_user(&router, USER).await;
        let (serial_number, seed) = given_device(&router, DEVICE).await;
        let step = service_step(&engine);
        let (first, second) = row.codes.pair(&seed, step);

        let (status, body) = enable(&router, &serial_number, (&first, &second)).await;
        let listed = assigned(&router, case).await;
        let serials = elements(&listed, "SerialNumber");
        if row.served {
            assert_eq!(
                status, 200,
                "case {case:?}: expected the enrolment to be served, got {status}: {body}"
            );
            assert_eq!(
                serials,
                vec![serial_number.clone()],
                "case {case:?}: expected the device to be assigned, got {serials:?}"
            );
            let user = element(&listed, "UserName");
            assert_eq!(
                user, USER,
                "case {case:?}: expected the device to report its holder, got {user:?}: {listed}"
            );
        } else {
            assert_eq!(
                status, 403,
                "case {case:?}: expected HTTP 403, got {status}: {body}"
            );
            let code = error_code(&body);
            assert_eq!(
                code, "InvalidAuthenticationCode",
                "case {case:?}: expected InvalidAuthenticationCode, got {code:?}: {body}"
            );
            let message = element(&body, "Message");
            assert_eq!(
                message, INVALID_AUTHENTICATION_CODE,
                "case {case:?}: expected {INVALID_AUTHENTICATION_CODE:?}, got {message:?}"
            );
            assert!(
                serials.is_empty(),
                "case {case:?}: expected the device to stay unassigned, got {serials:?}"
            );
        }
    }
}

/// RULE: a pair the caller generated BEFORE the request is handled still enrols the device —
/// "if you generate the codes and then wait too long to submit the request, the MFA device
/// successfully associates with the user but the MFA device becomes out of sync"
/// (`$AuthenticationCode1`) — for as long as the pair falls in the enrolment span; past that span
/// the pair is no longer the device's and the enrolment is refused.
///
/// The delay is crossed by moving the clock the service counts a pass code's time step from, so
/// the test waits for no wall-clock span: the pair is generated at the instant that clock stands
/// at and the request is handled a known span later.
#[tokio::test]
async fn a_pair_generated_before_the_request_is_handled_still_enrols_the_device() {
    let span = Duration::from_secs(TIME_STEP.as_secs() * state::PASS_CODE_ENROLMENT_DRIFT_STEPS);
    // Rows: how long the caller took between generating the pair and the request being handled,
    // and whether the device is enrolled for it.
    let rows: [(&str, Duration, bool); 5] = [
        ("no wait at all", Duration::ZERO, true),
        ("part of one time step", TIME_STEP / 2, true),
        ("one whole time step", TIME_STEP, true),
        ("the width of the enrolment span", span, true),
        ("one time step past that span", span + TIME_STEP, false),
    ];

    for (case, waited, served) in rows {
        let (router, engine) = router_with_engine();
        service_common::clock::stop(&*engine).expect("the in-memory engine holds a clock");
        given_user(&router, USER).await;
        let (serial_number, seed) = given_device(&router, DEVICE).await;

        // The pair a holder of the device reads off it at the instant the clock stands at.
        let generated_in = service_step(&engine);
        let (first, second) = (
            pass_code(&seed, generated_in),
            pass_code(&seed, generated_in + 1),
        );

        // Then the caller takes `waited` over submitting it.
        service_common::clock::advance(&*engine, waited)
            .expect("the in-memory engine holds a clock");
        let (status, body) = enable(&router, &serial_number, (&first, &second)).await;
        let listed = assigned(&router, case).await;
        let serials = elements(&listed, "SerialNumber");

        if served {
            assert_eq!(
                status, 200,
                "case {case:?}: expected a pair generated {waited:?} earlier to enrol the \
                 device, got {status}: {body}"
            );
            assert_eq!(
                serials,
                vec![serial_number.clone()],
                "case {case:?}: expected the device to be assigned, got {serials:?}"
            );
            let user = element(&listed, "UserName");
            assert_eq!(
                user, USER,
                "case {case:?}: expected the device to report its holder, got {user:?}: {listed}"
            );
        } else {
            assert_eq!(
                (status, error_code(&body).as_str()),
                (403, "InvalidAuthenticationCode"),
                "case {case:?}: expected the modelled refusal, got {status}: {body}"
            );
            assert!(
                serials.is_empty(),
                "case {case:?}: expected the device to stay unassigned, got {serials:?}"
            );
        }
    }
}

/// RULE: the step a presented pass code belongs to is counted from the EMULATOR's clock, not from
/// the process clock — the clock every other time-dependent fact of this service is decided
/// against. With that clock held a quarter of an hour from where the process clock stands, the
/// pair of the step the service reads enrols the device and the pair of the step the process
/// clock stands in does not.
#[tokio::test]
async fn the_pass_code_step_is_counted_from_the_emulator_s_own_clock() {
    let moved_by = Duration::from_secs(15 * 60);
    let (router, engine) = router_with_engine();
    service_common::clock::stop(&*engine).expect("the in-memory engine holds a clock");
    let process_step = current_step(std::time::SystemTime::now());
    service_common::clock::advance(&*engine, moved_by).expect("the in-memory engine holds a clock");
    let moved_step = service_step(&engine);
    assert!(
        moved_step > process_step,
        "case the moved clock: expected the emulator's clock to stand past the process clock's \
         step {process_step}, got {moved_step}"
    );

    given_user(&router, USER).await;
    let (serial_number, seed) = given_device(&router, DEVICE).await;

    // The pair of the step the PROCESS clock stands in: a quarter of an hour behind the step the
    // service decides in, which is past the enrolment span.
    let stale = (
        pass_code(&seed, process_step),
        pass_code(&seed, process_step + 1),
    );
    let (status, body) = enable(&router, &serial_number, (&stale.0, &stale.1)).await;
    assert_eq!(
        (status, error_code(&body).as_str()),
        (403, "InvalidAuthenticationCode"),
        "case the process clock's pair: expected the modelled refusal, got {status}: {body}"
    );

    // The pair of the step the EMULATOR's clock stands in enrols the device.
    let current = (pass_code(&seed, moved_step), pass_code(&seed, moved_step + 1));
    let (status, body) = enable(&router, &serial_number, (&current.0, &current.1)).await;
    assert_eq!(
        status, 200,
        "case the emulator clock's pair: expected the enrolment to be served, got {status}: \
         {body}"
    );
    let listed = assigned(&router, "the emulator clock's pair").await;
    let (serials, user) = (
        elements(&listed, "SerialNumber"),
        element(&listed, "UserName"),
    );
    assert_eq!(
        (serials, user.as_str()),
        (vec![serial_number.clone()], USER),
        "case the emulator clock's pair: expected the device to be assigned to {USER}: {listed}"
    );
}
