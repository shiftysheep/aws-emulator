// SPDX-License-Identifier: CC0-1.0

//! A one-time pass code authenticates ONCE.
//!
//! RULE: the `TokenCode` an MFA challenge presents is a one-time pass code, so validating it
//! SPENDS it: a later request of this account presenting the same code against the same device
//! is refused whichever mint it is made to, and mints nothing. RFC 6238 defines the code a
//! virtual MFA device emits as a one-time password, and nothing about the device itself records
//! that it was used — the same code verifies for as long as its time step is inside the drift a
//! verification looks over — so the account is what remembers the codes it has accepted.
//!
//! The refusal is the sentence AWS words a pass code it will not accept with
//! (`MultiFactorAuthentication failed with invalid MFA one time pass code. `), because a code
//! the device has already spent is not one it emits for this request either and the service
//! does not disclose which of the two a presented code was.
//!
//! The rows differ along what the rule generalises over: which mint the code is presented to
//! (`GetSessionToken` and `AssumeRole`, the two this service gates on a challenge), whether the
//! code was presented before, whether the earlier presentation was to the SAME mint or the other
//! one, which time step the code is of, and which DEVICE it belongs to — the record is per
//! device, so another device's code of the same time step still authenticates.
//!
//! The device is provisioned and enabled through IAM's own operations over the same shared
//! engine, and the suite computes the pass code itself from RFC 6238's definition, as the holder
//! of the device does.

use std::time::SystemTime;

use service_com_amazonaws_sts_awssecuritytokenservicev20110615 as sts;
use sts::state::ComAmazonawsStsAwssecuritytokenservicev20110615State as StsState;

use super::mfa_challenged_mints::{current_step, given_enabled_device, pass_code};
use super::sts_sessions::{
    call, element, emulator_account, emulator_with_iam, iam_fixture, member, trust_policy_for,
    LONG_TERM_KEY,
};

/// The IAM user whose devices answer the challenges below, and the role one mint assumes.
const USER: &str = "replay-operator";
const ROLE: &str = "replay-target";

/// The sentence AWS refuses a pass code it will not accept with, padding included.
const INVALID_PASS_CODE_MESSAGE: &str =
    "MultiFactorAuthentication failed with invalid MFA one time pass code. ";

/// Which mint a row presents its challenge to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mint {
    SessionToken,
    AssumeRole,
}

impl Mint {
    /// The operation name, and the members the mint needs beside the challenge.
    fn operation(self) -> &'static str {
        match self {
            Self::SessionToken => "GetSessionToken",
            Self::AssumeRole => "AssumeRole",
        }
    }
}

/// RULE: a validated pass code is spent, so a second presentation of it is refused whichever
/// mint it is made to, while another code of the device and another device's code of the same
/// step still authenticate.
#[tokio::test]
async fn a_validated_pass_code_authenticates_exactly_once() {
    let (router, engine) = emulator_with_iam();
    let account = emulator_account();
    let root = format!("arn:aws:iam::{account}:root");
    let role_arn = format!("arn:aws:iam::{account}:role/{ROLE}");

    iam_fixture(
        &router,
        LONG_TERM_KEY,
        "the user",
        "CreateUser",
        &[("UserName", USER.to_string())],
    )
    .await;
    let body = iam_fixture(
        &router,
        LONG_TERM_KEY,
        "the user's key",
        "CreateAccessKey",
        &[("UserName", USER.to_string())],
    )
    .await;
    let user_key = member("the user's key", &body, "AccessKeyId");
    iam_fixture(
        &router,
        LONG_TERM_KEY,
        "the role",
        "CreateRole",
        &[
            ("RoleName", ROLE.to_string()),
            (
                "AssumeRolePolicyDocument",
                trust_policy_for(&root, &["sts:AssumeRole"]),
            ),
        ],
    )
    .await;

    let (serial_number, seed) = given_enabled_device(&router, USER, "replay-device").await;
    let (other_serial, other_seed) = given_enabled_device(&router, USER, "second-device").await;
    let step = current_step(SystemTime::now());

    // Each row: the case, the mint, the device the code is of, the time step it is of, and
    // whether the mint is served. The step offsets stay inside the drift a verification looks
    // over, so every code below is one the device really emits around now.
    let rows: &[(&str, Mint, bool, i64, bool)] = &[
        (
            "the first presentation of a live code",
            Mint::SessionToken,
            false,
            0,
            true,
        ),
        (
            "the same code presented to the same mint again",
            Mint::SessionToken,
            false,
            0,
            false,
        ),
        (
            "the same code presented to the other mint",
            Mint::AssumeRole,
            false,
            0,
            false,
        ),
        (
            "another step's code of the same device",
            Mint::AssumeRole,
            false,
            1,
            true,
        ),
        (
            "that code presented again",
            Mint::AssumeRole,
            false,
            1,
            false,
        ),
        (
            "the same step's code of ANOTHER device",
            Mint::SessionToken,
            true,
            0,
            true,
        ),
    ];

    for (case, mint, other_device, offset, served) in rows {
        let (serial, code) = if *other_device {
            (
                other_serial.clone(),
                pass_code(&other_seed, step.saturating_add_signed(*offset)),
            )
        } else {
            (
                serial_number.clone(),
                pass_code(&seed, step.saturating_add_signed(*offset)),
            )
        };
        let mut params = vec![
            ("SerialNumber", serial),
            ("TokenCode", code),
        ];
        if *mint == Mint::AssumeRole {
            params.push(("RoleArn", role_arn.clone()));
            params.push(("RoleSessionName", "replayed".to_string()));
        }
        let held = engine.state::<StsState>().lock().sessions.len();
        let (status, body) = call(&router, &user_key, mint.operation(), &params).await;
        if *served {
            assert_eq!(
                status, 200,
                "case {case:?}: {} must be served, got {status} {body}",
                mint.operation()
            );
            assert!(
                element(&body, "AccessKeyId").is_some(),
                "case {case:?}: the mint must vend a credential, got {body}"
            );
        } else {
            assert_eq!(
                status, 403,
                "case {case:?}: the replayed code must be refused, got {status} {body}"
            );
            assert_eq!(
                element(&body, "Code").as_deref(),
                Some("AccessDenied"),
                "case {case:?}: expected an access denial, got {body}"
            );
            let message = element(&body, "Message").unwrap_or_default();
            assert_eq!(
                message, INVALID_PASS_CODE_MESSAGE,
                "case {case:?}: expected {INVALID_PASS_CODE_MESSAGE:?}, got {message:?}"
            );
            let now_held = engine.state::<StsState>().lock().sessions.len();
            assert_eq!(
                now_held, held,
                "case {case:?}: a refused mint must record no session, got {now_held} where \
                 {held} were held"
            );
        }
    }
}
