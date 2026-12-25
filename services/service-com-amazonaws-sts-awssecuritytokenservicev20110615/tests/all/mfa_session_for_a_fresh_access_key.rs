// SPDX-License-Identifier: CC0-1.0

//! The sequence a client follows to reach an MFA-gated call with an access key it has just been
//! given, end to end, on an emulator that VERIFIES request signatures.
//!
//! The rule under test: **a credential `iam:CreateAccessKey` mints resolves on its FIRST signed
//! call, and the session `sts:GetSessionToken` mints for it against the serial of the user's
//! device and a current one-time pass code reaches exactly what that key cannot — the call the
//! user's own document allows only when multi-factor authentication validated the credentials
//! that made the request.** There is no settling window between the mint of a key and its first
//! use ("the secret access key is available only one time", `CreateAccessKey`, says what the
//! answer carries, not when the key starts working), and "MFA-enabled IAM users must call
//! `GetSessionToken` and submit an MFA code that is associated with their MFA device"
//! (`GetSessionToken`, this service's model) is how the session that satisfies such a document is
//! obtained — so the whole sequence runs with no retry and no backoff anywhere in it.
//!
//! Every step here is made with exactly ONE call, so a step that passes passes on the first
//! attempt: nothing in this suite loops, and a step that needed a second call could not be
//! written without changing it.
//!
//! The table over the condition keys themselves — which credential class answers them with what,
//! and which clause each answer admits — is [`super::mfa_context_decides_an_iam_grant`], whose
//! fixture this suite drives: one enrolment of one device, so the two cannot provision it
//! differently.

use super::mfa_context_decides_an_iam_grant::{
    authenticating_emulator, given_the_grant, given_the_user, presented_credential,
    Clause, Presented, AUTHORIZATION_DENIAL, GET_USER, USER,
};
use super::role_deletion_withdraws_its_credentials::{iam_call, sts_call, Signer};
use super::sts_sessions::{element, emulator_account, member};

/// The one case this suite drives, named in every assertion it makes.
const CASE: &str = "a fresh access key minting an MFA session";

/// RULE: the key IAM just minted resolves at once, the read its user's MFA-conditioned document
/// gates is refused to that key, and the session minted from it against a live pass code is
/// served that same read and resolves to the same user.
#[tokio::test]
async fn a_session_minted_against_a_live_code_reaches_what_the_long_term_key_cannot() {
    let (router, _engine) = authenticating_emulator();
    let account = Signer::published();
    let account_id = emulator_account();
    let user_arn = format!("arn:aws:iam::{account_id}:user/{USER}");
    let (long_term, serial_number, seed) = given_the_user(&router, &account).await;
    given_the_grant(&router, &account, CASE, &user_arn, Clause::MfaPresent).await;

    // The key resolves on its FIRST signed call: the identity it reports is the user it was
    // minted for, with no window in which it is refused as an unknown credential.
    let (status, body) = sts_call(&router, &long_term, "GetCallerIdentity", &[]).await;
    assert_eq!(
        status, 200,
        "case {CASE:?}: a key IAM just minted must resolve on its first signed call, got \
         {status}: {body}"
    );
    let reported = member(CASE, &body, "Arn");
    assert_eq!(
        reported, user_arn,
        "case {CASE:?}: the fresh key must resolve to the user it was minted for, got \
         {reported:?}"
    );

    // ...and it is refused the read its own user's document allows only with MFA.
    let (status, body) = iam_call(
        &router,
        &long_term,
        GET_USER,
        &[("UserName", USER.to_string())],
    )
    .await;
    assert_eq!(
        status, 403,
        "case {CASE:?}: the long-term key must be refused the MFA-gated read, got {status}: \
         {body}"
    );
    let code = element(&body, "Code").unwrap_or_default();
    assert_eq!(
        code, AUTHORIZATION_DENIAL,
        "case {CASE:?}: the long-term key's refusal is an authorization denial, got {code:?}: \
         {body}"
    );

    // The session minted with the device's serial and a current code reads the user back...
    let session = presented_credential(
        &router,
        &long_term,
        CASE,
        Presented::MfaSession,
        &serial_number,
        &seed,
    )
    .await;
    let (status, body) = iam_call(
        &router,
        &session,
        GET_USER,
        &[("UserName", USER.to_string())],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {CASE:?}: the MFA session must be served the read, got {status}: {body}"
    );
    let read = member(CASE, &body, "Arn");
    assert_eq!(
        read, user_arn,
        "case {CASE:?}: the read must answer the user the session speaks for, got {read:?}"
    );

    // ...and resolves to that same user and account.
    let (status, body) = sts_call(&router, &session, "GetCallerIdentity", &[]).await;
    assert_eq!(
        status, 200,
        "case {CASE:?}: the MFA session must resolve, got {status}: {body}"
    );
    let resolved = (member(CASE, &body, "Arn"), member(CASE, &body, "Account"));
    assert_eq!(
        resolved,
        (user_arn.clone(), account_id.clone()),
        "case {CASE:?}: the session must report the user it was minted for and this account, got \
         {body}"
    );
}
