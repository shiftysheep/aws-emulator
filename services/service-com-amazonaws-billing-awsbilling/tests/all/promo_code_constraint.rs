// SPDX-License-Identifier: CC0-1.0

//! The modelled `@pattern` of `RedeemCredits$promoCode`, applied to the whole
//! value, end to end over the awsJson1_0 wire.
//!
//! The RULE under test: a member's modelled `@pattern` is a requirement on the
//! value a request carries, so a value the expression does not account for END TO
//! END is refused as a CONSTRAINT violation — in this service's constraint
//! envelope, naming the member and quoting the expression — before any store is
//! read. `RedeemCredits$promoCode` is `@required`, `@length(min: 1, max: 256)`
//! and `@pattern([^<>"&\%|'\n\t]*)` (`smithy_query(query="shape",
//! shape="com.amazonaws.billing#PromoCode")`), so a code carrying one of the
//! characters that class excludes does not satisfy it, whatever the promotions
//! registry holds.
//!
//! Why the operation cannot leave that to the framework's own walk: Smithy
//! `@pattern` semantics are a FIND — the expression has to match somewhere in the
//! value — and this expression, a character class repeated zero or more times,
//! matches the empty string and so matches somewhere in every value. A value AWS
//! refuses as invalid input would otherwise travel into the handler and be
//! answered from a promotions lookup: a different error class, telling a caller
//! its code could not be redeemed when what it has to fix is a character it sent.
//!
//! The table spans what the rule generalises over: every character the modelled
//! class excludes, where in the code it sits (first, middle, last), how long the
//! code is (one character, the modelled length maximum), and whether the code
//! names a promotion at all. The controls are the codes the same member ADMITS:
//! one character, the modelled maximum length, and every punctuation character
//! the class does not exclude — each of which reaches the promotions lookup and
//! is answered by it.

use serde_json::Value;

use crate::redeem_credits::{error_code, Emulator};

/// The `@pattern` of `PromoCode`, as the model declares it. Source:
/// `smithy_query(query="shape", shape="com.amazonaws.billing#PromoCode")`. The
/// class excludes nine characters; `\%` inside it is an escaped literal `%`, so a
/// backslash itself is admitted.
const PROMO_CODE_PATTERN: &str = "[^<>\"&\\%|'\n\t]*";

/// The same expression as a CLAUSE quotes it: as the model SPELLS it, with every
/// character a source string cannot carry literally written as the escape
/// sequence the model writes it with — so one line of regular expression rather
/// than a raw newline and tab inside the sentence.
const STATED_PATTERN: &str = "[^<>\\\"&\\\\%|'\\n\\t]*";

/// The characters the modelled class excludes, read off [`PROMO_CODE_PATTERN`].
const EXCLUDED: &[char] = &['<', '>', '"', '&', '%', '|', '\'', '\n', '\t'];

/// The two spellings must describe one expression: the model's own text, and the
/// escaped spelling a clause quotes.
#[test]
fn the_stated_spelling_is_the_modelled_expression_escaped() {
    let escaped: String = PROMO_CODE_PATTERN
        .chars()
        .map(|character| match character {
            '\n' => "\\n".to_string(),
            '\t' => "\\t".to_string(),
            '"' => "\\\"".to_string(),
            '\\' => "\\\\".to_string(),
            other => other.to_string(),
        })
        .collect();
    assert_eq!(
        escaped, STATED_PATTERN,
        "case \"the two spellings of one expression\": expected the escaped model text, got \
         {escaped:?}"
    );
}

/// The `ValidationExceptionReason` a refusal about one request member carries.
const FIELD_VALIDATION_FAILED: &str = "fieldValidationFailed";

/// What this service's `fieldList` puts where it would otherwise echo the value
/// (`state::REDACTED_VALUE`).
const REDACTED: &str = "[redacted]";

/// The longest code the modelled `@length` admits.
const MAX_CODE_LENGTH: usize = 256;

/// The requirement a clause states for this member's expression: the expression
/// as the model spells it, which carries no `^`/`$` anchors to drop.
fn requirement() -> String {
    format!("Member must satisfy regular expression pattern: {STATED_PATTERN}")
}

/// The whole `message` the refusal of `code` must carry: the AWS envelope over
/// one clause naming the member, the submitted code and the requirement.
fn expected_message(code: &str) -> String {
    format!(
        "1 validation error detected: Value '{code}' at 'promoCode' failed to satisfy \
         constraint: {}",
        requirement()
    )
}

/// The `fieldList` entries a refusal carries, as `(name, message)` pairs.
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

/// The codes the table refuses: every excluded character, in each position a
/// code can carry it, plus the two length extremes and a code built of nothing
/// but excluded characters.
fn refused_codes() -> Vec<(String, String)> {
    let mut rows: Vec<(String, String)> = Vec::new();
    for excluded in EXCLUDED {
        let shown = excluded.escape_default().to_string();
        rows.push((
            format!("{shown} as the whole code"),
            excluded.to_string(),
        ));
        rows.push((format!("{shown} first"), format!("{excluded}PROMO2026")));
        rows.push((format!("{shown} in the middle"), format!("PROMO{excluded}2026")));
        rows.push((format!("{shown} last"), format!("PROMO2026{excluded}")));
        // A code at the modelled length maximum: the length constraint must not
        // be what refuses it.
        let padded = format!("{}{excluded}", "P".repeat(MAX_CODE_LENGTH - 1));
        rows.push((format!("{shown} at the length maximum"), padded));
    }
    rows.push((
        "nothing but excluded characters".to_string(),
        EXCLUDED.iter().collect::<String>(),
    ));
    rows
}

#[tokio::test]
async fn a_code_outside_the_modelled_pattern_is_a_constraint_violation() {
    let emulator = Emulator::new();
    for (case, code) in refused_codes() {
        assert!(
            code.len() <= MAX_CODE_LENGTH && !code.is_empty(),
            "case {case:?}: the row must sit inside the modelled length bound, got {} \
             character(s)",
            code.len()
        );

        let before = emulator.credits(&case).await;
        let (status, body) = emulator.redeem(&code).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected 400 for {code:?}, got {status} {body:?}"
        );
        assert_eq!(
            error_code(&body),
            "ValidationException",
            "case {case:?}: expected ValidationException, got {body:?}"
        );
        assert_eq!(
            body["message"].as_str().unwrap_or_default(),
            expected_message(&code),
            "case {case:?}: expected the constraint clause for {code:?}, got {body:?}"
        );
        assert_eq!(
            body["reason"].as_str().unwrap_or_default(),
            FIELD_VALIDATION_FAILED,
            "case {case:?}: expected the modelled reason, got {body:?}"
        );
        assert_eq!(
            fields(&body),
            vec![(
                "promoCode".to_string(),
                format!("Value {REDACTED} failed to satisfy constraint: {}", requirement())
            )],
            "case {case:?}: expected the one fieldList entry naming the member, got {body:?}"
        );
        let after = emulator.credits(&case).await;
        assert_eq!(
            before.len(),
            after.len(),
            "case {case:?}: a refused redemption must mint nothing, got {after:?} after \
             {before:?}"
        );
    }
}

#[tokio::test]
async fn a_code_the_modelled_pattern_admits_reaches_the_promotions_lookup() {
    let emulator = Emulator::new();
    // The control: a code the class admits is NOT a constraint violation, so it
    // is answered by the promotions lookup instead — here with the refusal of a
    // code this emulator issued to nobody, which is a different sentence and
    // names no constraint at all.
    let punctuation: String = "PROMO-_.+=/:@#$^*()[]{}~`?,;!\\".to_string();
    let codes: Vec<(&str, String)> = vec![
        ("a single character", "P".to_string()),
        ("a plain code", "PROMO2026".to_string()),
        (
            "every punctuation character the class admits",
            punctuation,
        ),
        (
            "a code at the modelled length maximum",
            "P".repeat(MAX_CODE_LENGTH),
        ),
    ];
    for (case, code) in codes {
        let (status, body) = emulator.redeem(&code).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected the promotions lookup to answer, got {status} {body:?}"
        );
        let message = body["message"].as_str().unwrap_or_default();
        assert!(
            !message.contains("failed to satisfy constraint"),
            "case {case:?}: a code the pattern admits must not be refused as a constraint \
             violation, got {message:?}"
        );
    }
}
