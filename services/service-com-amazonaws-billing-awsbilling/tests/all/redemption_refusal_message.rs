// SPDX-License-Identifier: CC0-1.0

//! How `RedeemCredits` words the refusal of a code it cannot redeem, end to end over
//! the awsJson1_0 wire.
//!
//! The RULE under test: a `promoCode` that satisfies every constraint the model states
//! for it but names no promotion this account can redeem is refused 400
//! `ValidationException` whose whole `message` reports the REDEMPTION as unsuccessful —
//! fixed text, quoting neither the submitted code nor the member that carried it and
//! stating no constraint at all — with the member whose value could not be redeemed,
//! and why, in the one `fieldList` entry beside it under the `fieldValidationFailed`
//! reason. A code OUTSIDE those constraints is a different class and is refused by the
//! constraint clause the bound itself words, so a caller can tell "this code did not go
//! through" from "this code is malformed" by the sentence alone.
//!
//! The table spans what the rule generalises over: how long the code is (one character,
//! a plain code, the modelled length maximum), the form it takes (a code nothing issued,
//! the lower-case and space-padded forms of an issued one, a prefix of one, punctuation
//! the modelled pattern admits), which account the code was issued to, and which state
//! the presented code is in — never issued, already redeemed, past its validity period.

use serde_json::Value;

use crate::redeem_credits::{
    error_code, now_millis, Emulator, ACCOUNT_ID, ALREADY_REDEEMED_DETAIL, DAY_MILLIS,
    EXPIRED_DETAIL, NOT_ISSUED_DETAIL, REDEMPTION_UNSUCCESSFUL_MESSAGE,
};

/// The modelled `@length` of `PromoCode`. Source:
/// `smithy_query(query="shape", shape="com.amazonaws.billing#PromoCode")` —
/// `@length(min: 1, max: 256)`.
const MIN_CODE_LENGTH: usize = 1;
const MAX_CODE_LENGTH: usize = 256;

/// The `ValidationExceptionReason` a refusal about one request member carries.
const FIELD_VALIDATION_FAILED: &str = "fieldValidationFailed";

/// The fixed opening of the clause a CONSTRAINT refusal of a length bound carries, as
/// this service words one for every member it holds to a modelled bound.
const LENGTH_CLAUSE: &str = "Member must have length";

/// A second 12-digit account, for a code issued to somebody else.
const OTHER_ACCOUNT_ID: &str = "210987654321";

/// The `(name, message)` pairs a refusal's `fieldList` carries.
fn fields(body: &Value) -> Vec<(String, String)> {
    body["fieldList"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|entry| {
            (
                entry["name"].as_str().unwrap_or_default().to_string(),
                entry["message"].as_str().unwrap_or_default().to_string(),
            )
        })
        .collect()
}

/// Assert that `body` is the refusal of a redemption that did not go through, carrying
/// `expected_detail` as the reason under `promoCode`.
fn assert_failed_redemption(case: &str, status: u16, body: &Value, expected_detail: &str) {
    assert_eq!(
        status, 400,
        "case {case:?}: expected 400, got {status} with {body:?}"
    );
    assert_eq!(
        error_code(body),
        "ValidationException",
        "case {case:?}: expected ValidationException, got {body:?}"
    );
    let message = body["message"].as_str().unwrap_or_default();
    assert_eq!(
        message, REDEMPTION_UNSUCCESSFUL_MESSAGE,
        "case {case:?}: expected the refusal to report the redemption as unsuccessful, got \
         {message:?}"
    );
    assert!(
        !message.contains(LENGTH_CLAUSE) && !message.contains("failed to satisfy constraint"),
        "case {case:?}: a code inside every modelled constraint must not be refused by a \
         constraint clause, got {message:?}"
    );
    assert_eq!(
        body["reason"].as_str().unwrap_or_default(),
        FIELD_VALIDATION_FAILED,
        "case {case:?}: expected the modeled reason, got {body:?}"
    );
    assert_eq!(
        fields(body),
        vec![(
            "promoCode".to_string(),
            expected_detail.to_string()
        )],
        "case {case:?}: expected the one fieldList entry naming the member and why, got \
         {body:?}"
    );
}

/// RULE: every code inside the modelled constraints that names no promotion this account
/// can redeem is refused as a failed REDEMPTION, whatever its length or form.
#[tokio::test]
async fn a_constraint_valid_code_that_names_no_promotion_is_refused_as_a_failed_redemption() {
    let emulator = Emulator::new();
    let mine = emulator.issue_code(
        "AWS",
        0,
        "PROMOREFUSALWORDING1",
        ACCOUNT_ID,
        100_000,
        now_millis() + 30 * DAY_MILLIS,
    );
    let theirs = emulator.issue_code(
        "AWS",
        1,
        "PROMOFORANOTHERACCOUNT",
        OTHER_ACCOUNT_ID,
        100_000,
        now_millis() + 30 * DAY_MILLIS,
    );

    // Rows: the shortest code the length bound admits, a plain one, one at the modelled
    // maximum, punctuation the modelled pattern admits, the lower-case and space-padded
    // forms of an issued code and a prefix of one (a code is its exact text), and a code
    // issued to another account.
    let rows: Vec<(String, String)> = vec![
        (
            "the shortest code the bound admits".to_string(),
            "P".repeat(MIN_CODE_LENGTH),
        ),
        ("a plain code".to_string(), "PROMO2026".to_string()),
        (
            "a code at the modelled length maximum".to_string(),
            "9".repeat(MAX_CODE_LENGTH),
        ),
        (
            "punctuation the modelled pattern admits".to_string(),
            "PROMO-_.+=/:@#$^*()[]{}~`?,;!\\".to_string(),
        ),
        (
            "the lower-case form of an issued code".to_string(),
            mine.code.to_lowercase(),
        ),
        (
            "an issued code with a trailing space".to_string(),
            format!("{} ", mine.code),
        ),
        (
            "a prefix of an issued code".to_string(),
            mine.code[..mine.code.len() - 1].to_string(),
        ),
        (
            "a code issued to another account".to_string(),
            theirs.code.clone(),
        ),
    ];

    for (case, code) in rows {
        assert!(
            (MIN_CODE_LENGTH..=MAX_CODE_LENGTH).contains(&code.len()),
            "case {case:?}: the row must sit inside the modelled length bound, got {} \
             character(s)",
            code.len()
        );
        let (status, body) = emulator.redeem(&code).await;
        assert_failed_redemption(&case, status, &body, NOT_ISSUED_DETAIL);
    }
}

/// RULE: the same sentence reports every state a presented code can be in that stops the
/// redemption — which state it was is the `fieldList` entry's own detail.
#[tokio::test]
async fn every_state_that_stops_a_redemption_is_reported_as_a_failed_redemption() {
    let emulator = Emulator::new();

    // Already redeemed: the code redeems once, and the second presentation is refused.
    let spent = emulator.issue_code(
        "AWS",
        0,
        "PROMOSPENTONCE",
        ACCOUNT_ID,
        250_000,
        now_millis() + 90 * DAY_MILLIS,
    );
    let (status, body) = emulator.redeem(&spent.code).await;
    assert_eq!(
        status, 200,
        "case \"the first redemption\": expected 200, got {status} with {body:?}"
    );
    let (status, body) = emulator.redeem(&spent.code).await;
    assert_failed_redemption(
        "a code already redeemed",
        status,
        &body,
        ALREADY_REDEEMED_DETAIL,
    );

    // Past its validity period: closed a minute ago, and closed at the instant the
    // period names (the published bound — `ExpiresAt` is when the code "expires and can
    // no longer be redeemed").
    for (case, code, offset_millis) in [
        ("a code closed a minute ago", "PROMOPASTITSPERIOD1", -60_000_i64),
        ("a code closed at this instant", "PROMOPASTITSPERIOD2", 0),
    ] {
        let promotion = emulator.issue_code(
            "AWS",
            0,
            code,
            ACCOUNT_ID,
            100_000,
            now_millis() + offset_millis,
        );
        let (status, body) = emulator.redeem(&promotion.code).await;
        assert_failed_redemption(case, status, &body, EXPIRED_DETAIL);
    }

    // And a code nothing issued, for the same table: one sentence over every state.
    let (status, body) = emulator.redeem("ZZZZZZZZZZZZZZ").await;
    assert_failed_redemption("a code nothing issued", status, &body, NOT_ISSUED_DETAIL);
}

/// RULE: a code OUTSIDE the modelled length bound is the other class — refused by the
/// clause that bound words, never as a failed redemption; each published bound itself is
/// inside it.
#[tokio::test]
async fn a_code_outside_the_modelled_length_bound_is_refused_by_that_bound() {
    let emulator = Emulator::new();

    // One past each published bound: the empty code below the minimum, and one character
    // past the maximum.
    for (case, code) in [
        ("one below the minimum".to_string(), String::new()),
        (
            "one past the maximum".to_string(),
            "9".repeat(MAX_CODE_LENGTH + 1),
        ),
    ] {
        let (status, body) = emulator.redeem(&code).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected 400, got {status} with {body:?}"
        );
        assert_eq!(
            error_code(&body),
            "ValidationException",
            "case {case:?}: expected ValidationException, got {body:?}"
        );
        let message = body["message"].as_str().unwrap_or_default();
        assert!(
            message.contains(LENGTH_CLAUSE),
            "case {case:?}: expected the length clause, got {message:?}"
        );
        assert!(
            !message.contains(REDEMPTION_UNSUCCESSFUL_MESSAGE),
            "case {case:?}: a code the bound excludes must not be reported as a failed \
             redemption, got {message:?}"
        );
    }

    // Each published bound itself is admitted, so what answers is the redemption.
    for (case, code) in [
        ("the minimum itself".to_string(), "P".repeat(MIN_CODE_LENGTH)),
        (
            "the maximum itself".to_string(),
            "P".repeat(MAX_CODE_LENGTH),
        ),
    ] {
        let (status, body) = emulator.redeem(&code).await;
        assert_failed_redemption(&case, status, &body, NOT_ISSUED_DETAIL);
    }
}
