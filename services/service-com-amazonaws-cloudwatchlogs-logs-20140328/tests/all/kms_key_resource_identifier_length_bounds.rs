// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the constraints the KMS-key surface holds `resourceIdentifier` to on the
//! member's own face, before it reads the value as anything.
//!
//! RULE: a value the member's own constraints reject is refused as that constraint failure,
//! under the operation's modelled parameter error (`InvalidParameterException`), with the one
//! sentence a single constraint violation is stated in — `1 validation error detected: Value at
//! '<member>' failed to satisfy constraint: <the constraint that failed>` — and before the value
//! is read as the ARN of a target. Two constraints are the member's own: the `@length` FLOOR the
//! model declares (at least one character, so a blank identifier names nothing and is refused as
//! the empty value it is) and the character class it declares. The member carries
//! `skip_validation`, so nothing but the handler can state either.
//!
//! The ceiling is NOT such a refusal: a value past the member's maximum is one the surface reads
//! as an ARN and cannot parse, and is answered with that sentence
//! (`crate::preflight_refusals`, `crate::log_group_identifier_name_bound`), so a length clause is
//! stated only for a value under the floor.
//!
//! The table spans what the rule generalises over: which constraint the value fails, what shape
//! the value has (an ARN, a name, a bare run of characters), how long it is — at the floor, at
//! the ceiling and far past it — and both operations of the surface, so a rule keyed to one
//! request's shape cannot pass.
//!
//! Every case drives the service the way a client does — `POST /` with
//! `X-Amz-Target: Logs_20140328.<Operation>` through the router that mounts it.

use serde_json::json;

use crate::harness::{Logs, REGION};

/// The member the two operations carry the identifier of the encrypted resource on.
const MEMBER: &str = "resourceIdentifier";

/// The `@length` the model declares on the shape that member targets: `ResourceIdentifier` is
/// `@length(min: 1, max: 2048)`
/// (`smithy_query(query="operation",operation="AssociateKmsKey")`).
const MIN_CHARS: usize = 1;
const MAX_CHARS: usize = 2048;

/// The character class the same shape declares, as this service PUBLISHES the expression (the
/// model's `^[\w#+=/:,.@\-\*]*$` without the anchors AWS's own validator does not state).
const PUBLISHED_CLASS: &str = r"[\w#+=/:,.@\-\*]*";

/// The classes the refusals below are answered under: the operation's own modelled parameter
/// error for a member constraint, and the class the surface answers an identifier it could not
/// read as an ARN under.
const INVALID_PARAMETER: &str = "InvalidParameterException";
const VALIDATION: &str = "ValidationException";

/// The whole message ONE violation at [`MEMBER`] is stated in.
fn one_violation(requirement: &str) -> String {
    format!(
        "1 validation error detected: Value at '{MEMBER}' failed to satisfy constraint: \
         {requirement}"
    )
}

/// A `kmsKeyId` the association would read if a row ever got past the member's own constraints:
/// well formed, so nothing below is refused for the key instead of for the identifier.
fn key_id() -> String {
    engine::emulator_arn(
        "kms",
        REGION,
        "key/aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa",
    )
}

/// RULE: a `resourceIdentifier` the member's own constraints reject is refused as that
/// constraint failure under the operation's parameter error, before the value is read as an ARN
/// — and a value those constraints admit is read as one, whatever its length.
#[tokio::test]
async fn a_key_target_identifier_is_held_to_the_constraints_the_model_declares_on_it() {
    let logs = Logs::new();
    let key = key_id();
    let far_past_the_ceiling = format!(
        "arn:aws:logs:{REGION}:{}:log-group:{}",
        engine::emulator_account_id(),
        "g".repeat(MAX_CHARS * 2)
    );

    // (case, the submitted identifier, the code and the message it is refused with)
    let cases: Vec<(String, String, (&str, String))> = vec![
        (
            "a blank identifier, below the member's floor".to_string(),
            String::new(),
            (
                INVALID_PARAMETER,
                one_violation(&format!(
                    "Member must have length greater than or equal to {MIN_CHARS}"
                )),
            ),
        ),
        (
            "a value carrying a character the class does not admit".to_string(),
            "arn:aws:logs:eu-west-2:000000000000:log-group:bang!".to_string(),
            (
                INVALID_PARAMETER,
                one_violation(&format!(
                    "Member must satisfy regular expression pattern: {PUBLISHED_CLASS}"
                )),
            ),
        ),
        (
            // The boundary of the floor: one character is a length the member admits, so the
            // value is READ — as the ARN of a target, which it is not.
            format!("{MIN_CHARS} character, the shortest the member admits"),
            "a".repeat(MIN_CHARS),
            (
                VALIDATION,
                format!("Failed to parse {} to ARN", "a".repeat(MIN_CHARS)),
            ),
        ),
        (
            format!("{MAX_CHARS} characters, the longest it admits"),
            "a".repeat(MAX_CHARS),
            (
                VALIDATION,
                format!("Failed to parse {} to ARN", "a".repeat(MAX_CHARS)),
            ),
        ),
        (
            // Past the ceiling the value is still READ: the surface answers the identifier it
            // could not parse rather than the member's maximum.
            "an ARN-shaped value far past the member's ceiling".to_string(),
            far_past_the_ceiling.clone(),
            (
                VALIDATION,
                format!("Failed to parse {far_past_the_ceiling} to ARN"),
            ),
        ),
    ];

    for (case, identifier, (expected_code, expected_message)) in cases {
        for (operation, body) in [
            (
                "AssociateKmsKey",
                json!({"resourceIdentifier": identifier, "kmsKeyId": &key}),
            ),
            (
                "DisassociateKmsKey",
                json!({"resourceIdentifier": identifier}),
            ),
        ] {
            let (code, message) = logs.refusal(operation, &body).await;
            assert_eq!(
                (code.as_str(), message.as_str()),
                (expected_code, expected_message.as_str()),
                "case {case} ({operation}): expected {expected_code} {expected_message:?}, got \
                 {code} {message:?}"
            );
            // A constraint clause states the position and the constraint and withholds the
            // value submitted there.
            if expected_code == INVALID_PARAMETER {
                assert!(
                    identifier.is_empty() || !message.contains(&identifier),
                    "case {case} ({operation}): a constraint clause withholds the submitted \
                     value, got {message:?}"
                );
            }
        }
    }

    // The refusals left the surface working: a log group the account holds is still reported,
    // and still carries no key, so none of the rows above encrypted or broke anything.
    const GROUP: &str = "/length/bounds";
    logs.ok("CreateLogGroup", &json!({"logGroupName": GROUP}))
        .await;
    let described = logs
        .describe_group(GROUP)
        .await
        .unwrap_or_else(|| panic!("case the refused identifiers: the log group must exist"));
    assert!(
        described.get("kmsKeyId").is_none(),
        "case the refused identifiers: a refused association encrypts nothing, got {described}"
    );
}
