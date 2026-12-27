// SPDX-License-Identifier: CC0-1.0

//! A registration's `SubscriptionProviderStatus` reports on the credential this service
//! HOLDS for it, and a `SecretArn` says where that credential is rather than what it is: a
//! secret rotated IN PLACE keeps its ARN while the access token behind it becomes another
//! one.
//!
//! The rules under test:
//!
//! 1. a `RegisterSubscriptionProvider` call applies the verdict it reached about the value
//!    the named secret holds NOW: a credential whose verdict differs from the one the
//!    registration stands on is a new credential, so the registration goes back to
//!    `PENDING` and the validation behind it lands on the verdict THIS call reached —
//!    which is how a registration left `INVALID` recovers when the same secret is rotated
//!    to a token the validation honours, and how one standing `ACTIVE` stops reporting on
//!    a token the service no longer holds;
//! 2. a call that read the credential the registration already holds — the same secret
//!    with the same verdict about its value — is the `@idempotent` repeat: the status does
//!    not bounce through `PENDING` and whatever the service has to report about the token
//!    stays as it is;
//! 3. a rotation to a value this service cannot use at all is the refusal
//!    `RegisterSubscriptionProvider` states for any such credential, and it leaves the
//!    stored registration exactly as it was.
//!
//! Every call goes through the router's `dispatch`, with Secrets Manager mounted beside
//! this service on one engine, so the value a row rotates the secret to is the value the
//! handler reads.

use std::time::SystemTime;

use serde_json::{json, Value};

use crate::harness::{
    create_secret, get_provider, harness_with_secrets_manager, jwt, list_providers, listed, member,
    offline_token, provider_arn, put_secret_value, register, stored_provider_count,
    terminal_provider_report, token_header, unix_seconds, Reply, ACTIVE, INVALID, PENDING, RED_HAT,
    SSO_ISSUER, TOKEN_REFUSAL_MESSAGE,
};

/// What the re-registration that read the rotated value must do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Rotation {
    /// The verdict about the credential changed, so the registration is validated again:
    /// the call answers `PENDING` and the validation behind it lands on this status.
    Revalidated(&'static str),
    /// The verdict is the one the registration already stands on, so nothing moves: the
    /// call answers the status the registration has.
    Unchanged(&'static str),
}

impl Rotation {
    /// The `SubscriptionProviderStatus` the re-registration itself answers.
    fn answered(self) -> &'static str {
        match self {
            Self::Revalidated(_) => PENDING,
            Self::Unchanged(status) => status,
        }
    }

    /// The terminal `SubscriptionProviderStatus` the registration reports afterwards.
    fn lands(self) -> &'static str {
        match self {
            Self::Revalidated(status) | Self::Unchanged(status) => status,
        }
    }
}

/// One row: the window the registered token declares, the window the SAME secret is rotated
/// to, and what the re-registration must do.
struct Case {
    /// How the row reads in an assertion message.
    label: &'static str,
    /// The window claims of the token the registration is created with.
    registered: Value,
    /// The window claims of the token the secret holds after the rotation.
    rotated: Value,
    /// The terminal status the first registration reaches.
    settles_on: &'static str,
    /// What the call naming the same secret again must do.
    rotation: Rotation,
}

/// The rows, against `now` in whole seconds. They differ along the two verdicts the rotation
/// sits between — rejected to honoured, honoured to rejected, and each verdict to itself —
/// and along which window claim the rotated token carries.
fn cases(now: i64) -> Vec<Case> {
    vec![
        Case {
            label: "a rejected token rotated to one expiring a day out",
            registered: json!({ "nbf": now + 3_600, "exp": now + 86_400 }),
            rotated: json!({ "exp": now + 86_400 }),
            settles_on: INVALID,
            rotation: Rotation::Revalidated(ACTIVE),
        },
        Case {
            label: "a rejected token rotated to one naming no expiry at all",
            registered: json!({ "nbf": now + 86_400, "exp": now + 172_800 }),
            rotated: json!({}),
            settles_on: INVALID,
            rotation: Rotation::Revalidated(ACTIVE),
        },
        Case {
            label: "a live token rotated to one not valid for another hour",
            registered: json!({ "exp": now + 86_400 }),
            rotated: json!({ "nbf": now + 3_600, "exp": now + 86_400 }),
            settles_on: ACTIVE,
            rotation: Rotation::Revalidated(INVALID),
        },
        Case {
            label: "a live token rotated to one not valid for another day",
            registered: json!({ "nbf": now - 3_600, "exp": now + 3_600 }),
            rotated: json!({ "nbf": now + 86_400, "exp": now + 172_800 }),
            settles_on: ACTIVE,
            rotation: Rotation::Revalidated(INVALID),
        },
        Case {
            label: "a live token rotated to another live token",
            registered: json!({ "exp": now + 86_400 }),
            rotated: json!({ "exp": now + 172_800 }),
            settles_on: ACTIVE,
            rotation: Rotation::Unchanged(ACTIVE),
        },
        Case {
            label: "a rejected token rotated to another token not yet valid",
            registered: json!({ "nbf": now + 3_600, "exp": now + 86_400 }),
            rotated: json!({ "nbf": now + 86_400, "exp": now + 172_800 }),
            settles_on: INVALID,
            rotation: Rotation::Unchanged(INVALID),
        },
    ]
}

/// The `SubscriptionProviderStatusMessage` a 200 body reports, or `None` when it carries
/// none.
fn status_message(reply: &Reply, case: &str) -> Option<String> {
    string_member(reply, case, "SubscriptionProviderStatusMessage")
}

/// The `LastSuccessfulDataRetrievalTime` a 200 body reports, or `None`.
fn retrieval_time(reply: &Reply, case: &str) -> Option<String> {
    string_member(reply, case, "LastSuccessfulDataRetrievalTime")
}

/// A string member of a 200 body that may be absent or null.
fn string_member(reply: &Reply, case: &str, name: &str) -> Option<String> {
    match reply.ok(case).get(name) {
        None | Some(Value::Null) => None,
        Some(value) => Some(
            value
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: {name} must be a string, got {value:?}"))
                .to_string(),
        ),
    }
}

/// What a registration in `status` must report about its token: the service's one sentence
/// about a token it cannot use, and nothing for a token it can.
fn expected_message(status: &str) -> Option<&'static str> {
    (status == INVALID).then_some(TOKEN_REFUSAL_MESSAGE)
}

/// Rules 1 and 2 over the whole table.
#[tokio::test]
async fn a_secret_rotated_in_place_is_judged_again_by_the_next_registration() {
    let now = unix_seconds(SystemTime::now());
    for (index, case) in cases(now).into_iter().enumerate() {
        // An emulator per row: the account holds ONE registration per source, so a row's
        // registration has to be the call that creates it.
        let h = harness_with_secrets_manager();
        let label = case.label;
        let secret_arn = create_secret(
            &h,
            &format!("provider-rotation-{index:02}"),
            &json!({ "SecretString": offline_token(&case.registered) }),
        )
        .await;
        let request = json!({ "SubscriptionProviderSource": RED_HAT, "SecretArn": secret_arn });

        let arn = provider_arn(&register(&h, &request).await, label);
        let settled = terminal_provider_report(&h, &arn, label).await;
        assert_eq!(
            member(&settled, label, "SubscriptionProviderStatus"),
            Some(case.settles_on),
            "case {label:?}: the registered token must leave the registration \
             {}, got {:?}",
            case.settles_on,
            settled.body
        );
        let retrieval_before = retrieval_time(&settled, label);

        // The rotation: the SAME secret, holding another access token. Nothing about the
        // request below changes — only the value behind the ARN it names.
        put_secret_value(
            &h,
            &secret_arn,
            &format!("rotated-provider-rotation-{index:02}"),
            &json!({ "SecretString": offline_token(&case.rotated) }),
        )
        .await;

        let again = register(&h, &request).await;
        assert_eq!(
            provider_arn(&again, label),
            arn,
            "case {label:?}: a registration of the same source must answer the registration \
             already made"
        );
        assert_eq!(
            member(&again, label, "SubscriptionProviderStatus"),
            Some(case.rotation.answered()),
            "case {label:?}: expected the call to answer {}, got {:?}",
            case.rotation.answered(),
            again.body
        );

        let lands = case.rotation.lands();
        let report = terminal_provider_report(&h, &arn, label).await;
        assert_eq!(
            member(&report, label, "SubscriptionProviderStatus"),
            Some(lands),
            "case {label:?}: expected the registration to report {lands} for the token the \
             service now holds, got {:?}",
            report.body
        );
        assert_eq!(
            status_message(&report, label).as_deref(),
            expected_message(lands),
            "case {label:?}: expected {:?} about the token the service now holds, got {:?}",
            expected_message(lands),
            report.body
        );
        assert_eq!(
            member(&report, label, "SecretArn"),
            Some(secret_arn.as_str()),
            "case {label:?}: the registration must still hold the secret it was created \
             with, got {:?}",
            report.body
        );
        // A retrieval that happened does not un-happen, and one a rejected token could not
        // make adds none.
        let retrieval_after = retrieval_time(&report, label);
        if lands == ACTIVE {
            assert!(
                retrieval_after.is_some(),
                "case {label:?}: a usable registration reports the retrieval that status is \
                 about, got {:?}",
                report.body
            );
        } else {
            assert_eq!(
                retrieval_after, retrieval_before,
                "case {label:?}: expected the recorded retrieval to stand at \
                 {retrieval_before:?}, got {retrieval_after:?}"
            );
        }

        // The listing projects the same stored registration, so it reports the same status.
        let listing = list_providers(&h, &json!({})).await;
        assert_eq!(
            listed(&listing, label)
                .iter()
                .map(|(_, _, secret, status)| (secret.clone(), status.clone()))
                .collect::<Vec<(String, String)>>(),
            vec![(secret_arn.clone(), lands.to_string())],
            "case {label:?}: the listing must agree with the read, got {:?}",
            listing.body
        );
        assert_eq!(
            stored_provider_count(&h),
            1,
            "case {label:?}: the account holds one registration per source"
        );
    }
}

/// Rule 3: a rotation to a value this service cannot use at all is refused, and the stored
/// registration is left exactly as it stood.
#[tokio::test]
async fn a_rotation_to_an_unusable_value_is_refused_and_changes_nothing() {
    let now = unix_seconds(SystemTime::now());
    // Rows differ along WHAT the rotated value is: not a token at all, a token of another
    // kind, and a token whose own expiry has already passed.
    let rows: Vec<(&str, Value)> = vec![
        (
            "rotated to a value that is no token",
            json!({ "SecretString": "sha256~not-a-json-web-token" }),
        ),
        (
            "rotated to a token that does not declare the offline type",
            json!({
                "SecretString": jwt(
                    &token_header(),
                    &json!({ "typ": "Bearer", "iss": SSO_ISSUER, "exp": now + 86_400 }),
                    false,
                ),
            }),
        ),
        (
            "rotated to a token that expired an hour ago",
            json!({ "SecretString": offline_token(&json!({ "exp": now - 3_600 })) }),
        ),
    ];

    for (index, (label, rotated)) in rows.into_iter().enumerate() {
        let h = harness_with_secrets_manager();
        let secret_arn = create_secret(
            &h,
            &format!("provider-rotation-refused-{index:02}"),
            &json!({ "SecretString": offline_token(&json!({ "exp": now + 86_400 })) }),
        )
        .await;
        let request = json!({ "SubscriptionProviderSource": RED_HAT, "SecretArn": secret_arn });

        let arn = provider_arn(&register(&h, &request).await, label);
        let settled = terminal_provider_report(&h, &arn, label).await;
        assert_eq!(
            member(&settled, label, "SubscriptionProviderStatus"),
            Some(ACTIVE),
            "case {label:?}: the registration must be usable before the rotation, got {:?}",
            settled.body
        );
        let retrieval_before = retrieval_time(&settled, label);

        put_secret_value(
            &h,
            &secret_arn,
            &format!("rotated-provider-rotation-refused-{index:02}"),
            &rotated,
        )
        .await;

        register(&h, &request)
            .await
            .refused(label, (400, "ValidationException", TOKEN_REFUSAL_MESSAGE));

        let after = get_provider(&h, &arn).await;
        assert_eq!(
            member(&after, label, "SubscriptionProviderStatus"),
            Some(ACTIVE),
            "case {label:?}: a refused call must leave the registration as it was, got {:?}",
            after.body
        );
        assert_eq!(
            status_message(&after, label),
            None,
            "case {label:?}: a refused call must report nothing about the registration's \
             token, got {:?}",
            after.body
        );
        assert_eq!(
            retrieval_time(&after, label),
            retrieval_before,
            "case {label:?}: expected the recorded retrieval to stand at \
             {retrieval_before:?}, got {:?}",
            retrieval_time(&after, label)
        );
        assert_eq!(
            member(&after, label, "SecretArn"),
            Some(secret_arn.as_str()),
            "case {label:?}: the registration must still hold the secret it was created \
             with, got {:?}",
            after.body
        );
        assert_eq!(
            stored_provider_count(&h),
            1,
            "case {label:?}: a refused call must create nothing"
        );
    }
}
