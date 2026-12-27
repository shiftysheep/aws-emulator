// SPDX-License-Identifier: CC0-1.0

//! The ONE offline-token form of this crate's suites, driven through an operation of each
//! suite that used to state its own copy of it.
//!
//! The rule: ONE implementation states what makes a secret value the OFFLINE token a
//! `RedHat` registration is accepted for — a JSON Web Token whose payload declares the
//! offline token type, the provider's single sign-on issuer and the offline scope, merged
//! with whatever validity claims a caller names, written in the NumericDate form `exp` and
//! `nbf` take (whole seconds since the epoch, RFC 7519 §2) — so a registration naming a
//! secret that holds one is judged the same way whichever suite minted it.
//!
//! That form used to be written once per suite, in three spellings:
//! `tests/all/provider_token_window.rs`, `tests/all/provider_token_not_before.rs`,
//! `tests/all/provider_credential_rotation.rs` and
//! `tests/all/stored_token_verdict_agrees_with_status.rs` each carried the pair of helpers,
//! `tests/all/credential_lookup_region.rs` and
//! `tests/all/one_in_process_client_construction.rs` inlined the payload, and
//! `tests/all/provider_credential_validation.rs` declared its claims a third time. All of
//! them now call `crate::harness::offline_token` / `crate::harness::offline_payload`, and
//! every response they assert is unchanged.
//!
//! The rows differ along what the one form generalises over: which validity claims the
//! payload carries (none at all, the far side alone, both sides, a claim that is no
//! NumericDate), and where each side of the window sits relative to the instant the
//! credential is presented and the instant the validation behind an admitted registration
//! falls due — so both a taken registration and the two refusals of an unusable credential
//! travel the one minting path. Every call goes over the wire, with Secrets Manager mounted
//! beside this service on one engine, so the token a row mints is the token the handler
//! reads.

use std::time::SystemTime;

use serde_json::{json, Value};

use crate::harness::{
    create_secret, create_secret_in, harness_with_secrets_manager, list_providers, listed, member,
    offline_token, provider_arn, put_secret_value, register, stored_provider_count,
    terminal_provider_report, unix_seconds, Harness, ACTIVE, INVALID, PENDING, RED_HAT,
    TOKEN_REFUSAL_MESSAGE,
};

/// Another AWS Region, so the one minting path is driven through a credential hop addressed
/// somewhere other than the Region the request is signed for.
const OTHER_REGION: &str = "eu-central-1";

/// What a registration naming a secret that holds the row's token must do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Expected {
    /// Refused at the call itself: nothing is created.
    Refused,
    /// Taken (`PENDING`), with the validation behind it landing on this status.
    Lands(&'static str),
}

/// One row: the validity claims the minted offline token declares beside the claims that
/// make it an offline token, and what a registration naming it must do.
struct Case {
    label: &'static str,
    window: Value,
    expected: Expected,
}

/// The rows, against `now` in whole seconds. The spans are hours and days on either side of
/// `now`, far outside the sub-second span the validation falls due after, so no row depends
/// on how fast the host runs.
fn cases(now: i64) -> Vec<Case> {
    vec![
        Case {
            label: "an offline token naming no validity claims at all",
            window: json!({}),
            expected: Expected::Lands(ACTIVE),
        },
        Case {
            label: "an offline token expiring a day from now",
            window: json!({ "exp": now + 86_400 }),
            expected: Expected::Lands(ACTIVE),
        },
        Case {
            label: "an offline token valid since an hour ago and expiring a day from now",
            window: json!({ "nbf": now - 3_600, "exp": now + 86_400 }),
            expected: Expected::Lands(ACTIVE),
        },
        Case {
            label: "an offline token whose expiry is no NumericDate, which is no expiry",
            window: json!({ "exp": "not a NumericDate" }),
            expected: Expected::Lands(ACTIVE),
        },
        Case {
            label: "an offline token that expired an hour ago",
            window: json!({ "exp": now - 3_600 }),
            expected: Expected::Refused,
        },
        Case {
            label: "an offline token not valid until an hour from now",
            window: json!({ "nbf": now + 3_600 }),
            expected: Expected::Lands(INVALID),
        },
    ]
}

/// The statuses `ListRegisteredSubscriptionProviders` reports for the ARNs it lists.
async fn listed_statuses(h: &Harness, case: &str) -> Vec<(String, String)> {
    let reply = list_providers(h, &json!({ "SubscriptionProviderSources": [RED_HAT] })).await;
    listed(&reply, case)
        .into_iter()
        .map(|(arn, _, _, status)| (arn, status))
        .collect()
}

/// The one minted form carries `RegisterSubscriptionProvider`, the read-back through
/// `GetRegisteredSubscriptionProvider` and the projection
/// `ListRegisteredSubscriptionProviders` reports — for every class of validity claim.
#[tokio::test]
async fn the_shared_offline_token_drives_the_provider_registration_operations() {
    let now = unix_seconds(SystemTime::now());
    for (index, case) in cases(now).into_iter().enumerate() {
        // An emulator per row: the account holds ONE registration per source, so a row
        // whose registration is taken must be the call that creates it.
        let h = harness_with_secrets_manager();
        let label = case.label;
        let secret_arn = create_secret(
            &h,
            &format!("shared-offline-token-{index:02}"),
            &json!({ "SecretString": offline_token(&case.window) }),
        )
        .await;

        let reply = register(
            &h,
            &json!({ "SubscriptionProviderSource": RED_HAT, "SecretArn": secret_arn }),
        )
        .await;

        match case.expected {
            Expected::Refused => {
                reply.refused(label, (400, "ValidationException", TOKEN_REFUSAL_MESSAGE));
                assert_eq!(
                    stored_provider_count(&h),
                    0,
                    "case {label:?}: a refused registration must create nothing, the store \
                     holds {}",
                    stored_provider_count(&h)
                );
                let statuses = listed_statuses(&h, label).await;
                assert!(
                    statuses.is_empty(),
                    "case {label:?}: expected an empty listing, got {statuses:?}"
                );
            }
            Expected::Lands(expected_status) => {
                let arn = provider_arn(&reply, label);
                assert_eq!(
                    member(&reply, label, "SubscriptionProviderStatus"),
                    Some(PENDING),
                    "case {label:?}: expected {PENDING} from the registration call, got {:?}",
                    reply.body
                );

                let settled = terminal_provider_report(&h, &arn, label).await;
                assert_eq!(
                    member(&settled, label, "SubscriptionProviderStatus"),
                    Some(expected_status),
                    "case {label:?}: expected {expected_status}, got {:?}",
                    settled.body
                );

                let statuses = listed_statuses(&h, label).await;
                assert_eq!(
                    statuses,
                    vec![(arn.clone(), expected_status.to_string())],
                    "case {label:?}: expected the listing to report {arn} as \
                     {expected_status}, got {statuses:?}"
                );
            }
        }
    }
}

/// The same minted form carries the credential hop WHEREVER the secret it reads lives: a
/// registration naming a secret stored in another Region is taken and becomes usable, so
/// the one token form travels a hop addressed outside the Region the request is signed for.
#[tokio::test]
async fn the_shared_offline_token_drives_the_credential_hop_in_another_region() {
    let h = harness_with_secrets_manager();
    let case = &format!("a secret stored in {OTHER_REGION}");

    let secret_arn = create_secret_in(
        &h,
        OTHER_REGION,
        "shared-offline-token-elsewhere",
        &json!({ "SecretString": offline_token(&json!({})) }),
    )
    .await;

    let reply = register(
        &h,
        &json!({ "SubscriptionProviderSource": RED_HAT, "SecretArn": secret_arn }),
    )
    .await;
    let arn = provider_arn(&reply, case);
    assert_eq!(
        member(&reply, case, "SubscriptionProviderStatus"),
        Some(PENDING),
        "case {case:?}: expected {PENDING} from the registration call, got {:?}",
        reply.body
    );
    let settled = terminal_provider_report(&h, &arn, case).await;
    assert_eq!(
        member(&settled, case, "SubscriptionProviderStatus"),
        Some(ACTIVE),
        "case {case:?}: the hop must have read the secret in the Region its ARN names, got \
         {:?}",
        settled.body
    );
}

/// The same minted form carries a rotation IN PLACE: a secret rotated to a token minted the
/// same way, with a window the validation honours, is the credential the re-registration
/// reads — so one statement of the form decides both verdicts a rotation moves between.
#[tokio::test]
async fn the_shared_offline_token_drives_a_rotation_in_place() {
    let h = harness_with_secrets_manager();
    let now = unix_seconds(SystemTime::now());
    let case = "a secret rotated in place from a token not yet valid to a live one";

    let secret_arn = create_secret(
        &h,
        "rotated-offline-token",
        &json!({ "SecretString": offline_token(&json!({ "nbf": now + 3_600 })) }),
    )
    .await;

    let reply = register(
        &h,
        &json!({ "SubscriptionProviderSource": RED_HAT, "SecretArn": secret_arn }),
    )
    .await;
    let arn = provider_arn(&reply, case);
    let settled = terminal_provider_report(&h, &arn, case).await;
    assert_eq!(
        member(&settled, case, "SubscriptionProviderStatus"),
        Some(INVALID),
        "case {case:?}: a token not yet valid at the instant the validation falls due must \
         be reported as rejected, got {:?}",
        settled.body
    );

    put_secret_value(
        &h,
        &secret_arn,
        "rotation-of-the-shared-token",
        &json!({ "SecretString": offline_token(&json!({ "exp": now + 86_400 })) }),
    )
    .await;

    let reply = register(
        &h,
        &json!({ "SubscriptionProviderSource": RED_HAT, "SecretArn": secret_arn }),
    )
    .await;
    assert_eq!(
        member(&reply, case, "SubscriptionProviderStatus"),
        Some(PENDING),
        "case {case:?}: a credential whose verdict changed is validated again, got {:?}",
        reply.body
    );
    let settled = terminal_provider_report(&h, &arn, case).await;
    assert_eq!(
        member(&settled, case, "SubscriptionProviderStatus"),
        Some(ACTIVE),
        "case {case:?}: the rotated token is inside its window, got {:?}",
        settled.body
    );
}
