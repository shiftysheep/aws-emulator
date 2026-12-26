// SPDX-License-Identifier: CC0-1.0

//! The two halves of the quoted-value rule that `refused_identifier_echo` does not reach: a
//! refusal whose member broke MORE THAN ONE of its constraints, and a value whose `@length`
//! is counted in CHARACTERS while the framework's own echo ceiling counts BYTES.
//!
//! RULE: a constraint clause quotes the value the REQUEST carried — `Value '<the submitted
//! value>' at '<member path>' failed to satisfy constraint: <requirement>` — whole, in EVERY
//! clause of the envelope, whatever the value's length is measured in. `refused_identifier_echo`
//! states that rule over the positions a value arrives at and the maxima this model declares;
//! what is added here is the clause SET of one member with two broken requirements, and a value
//! whose characters and bytes differ, where a clause restored from a byte-bounded echo would
//! quote a different value than the one sent.
//!
//! The wire harness (`emulator`, `call`, `call_for_error_type`) is the one `microvm_lifecycle`
//! owns.

use serde_json::{json, Value};

use crate::microvm_lifecycle::{call, call_for_error_type, emulator, ERROR_TYPE_LOCATOR, REGION};

/// A `buildRoleArn` the model's role-ARN pattern admits, so that the ONE member outside its
/// constraint is the one a row is about.
const BUILD_ROLE_ARN: &str = "arn:aws:iam::123456789012:role/microvm-build";

/// `n` characters of `unit` repeated: a row varies the LENGTH of its value rather than any one
/// spelling of it.
fn padded(unit: &str, n: usize) -> String {
    unit.chars().cycle().take(n).collect()
}

/// A `CreateMicrovmImage` body whose `baseImageArn` is `value`, with every other required
/// member well formed.
fn create_body(name: &str, base_image_arn: &str) -> Value {
    json!({
        "name": name,
        "baseImageArn": base_image_arn,
        "buildRoleArn": BUILD_ROLE_ARN,
        "codeArtifact": {"uri": "s3://artifacts/app.zip"},
    })
}

/// RULE: `@length` counts a string's CHARACTERS, and the clause quotes the whole value — so a
/// value one character past its maximum is refused and echoed in full however many BYTES those
/// characters take, which is what the framework's own byte-bounded echo cannot do.
#[tokio::test]
async fn a_multi_byte_value_past_its_maximum_is_echoed_whole() {
    let router = emulator();

    // `CreateMicrovmImage.baseImageArn` -> NonBlankString, `@length(min 1, max 2048)` with the
    // `^[^\s]+$` pattern every row satisfies, so the ONE broken requirement is the maximum
    // (`smithy_query(query="operation", operation="CreateMicrovmImage")`).
    const MAXIMUM: usize = 2048;
    // (case, the character the value repeats, the bytes one such character takes)
    let rows: Vec<(&str, &str, usize)> = vec![
        ("a one-byte character", "a", 1),
        ("a two-byte character", "é", 2),
        ("a three-byte character", "€", 3),
        ("a four-byte character", "𝄞", 4),
    ];

    for (index, (case, unit, bytes)) in rows.into_iter().enumerate() {
        let value = padded(unit, MAXIMUM + 1);
        assert_eq!(
            value.len(),
            (MAXIMUM + 1) * bytes,
            "case {case:?}: expected {bytes} bytes per character, got {}",
            value.len()
        );
        let (status, error_type, answer) = call_for_error_type(
            &router,
            REGION,
            "POST",
            "/2025-09-09/microvm-images",
            Some(create_body(&format!("multi-byte-{index}"), &value)),
        )
        .await;

        assert_eq!(
            status, 400,
            "case {case:?}: a value one character past the maximum is refused, got {status} \
             {answer}"
        );
        assert_eq!(
            error_type,
            format!("ValidationException{ERROR_TYPE_LOCATOR}"),
            "case {case:?}: expected the qualified error shape, got {error_type:?}"
        );
        let expected = format!(
            "1 validation error detected: Value '{value}' at 'baseImageArn' failed to satisfy \
             constraint: Member must have length less than or equal to {MAXIMUM}"
        );
        let stated = answer["message"].as_str().unwrap_or_default();
        assert_eq!(
            stated, expected,
            "case {case:?}: expected the clause to quote the whole submitted value, got \
             {stated:?}"
        );
    }
}

/// RULE: where ONE value breaks SEVERAL of its member's constraints, the envelope counts every
/// clause and EACH of them quotes that same submitted value whole.
#[tokio::test]
async fn every_clause_of_a_multi_constraint_refusal_quotes_the_whole_value() {
    let router = emulator();

    // `ListTags.Resource` -> TaggableResource, `@length(min 1, max 10000)` plus an ARN
    // `@pattern` admitting only `[a-zA-Z0-9-_]+` as a MicroVM image's id
    // (`smithy_query(query="shape", shape="TaggableResource")`), so an id longer than the
    // maximum that carries a character outside that set breaks both requirements at once.
    let rows: Vec<(&str, String)> = vec![
        (
            "one character of the id outside the pattern",
            format!(
                "arn:aws:lambda:{REGION}:123456789012:microvm-image:{}.tail",
                padded("abcdefgh", 10_000)
            ),
        ),
        (
            "an id several hundred characters longer still",
            format!(
                "arn:aws:lambda:{REGION}:123456789012:microvm-image:{}.tail.tail",
                padded("z", 10_400)
            ),
        ),
    ];

    for (case, resource) in rows {
        let uri = format!("/2017-03-31/tags/{resource}");
        let (status, answer) = call(&router, "GET", &uri, None).await;

        assert_eq!(
            status, 400,
            "case {case:?}: a value outside two constraints is refused, got {status} {answer}"
        );
        let stated = answer["message"].as_str().unwrap_or_default();
        assert!(
            stated.starts_with("2 validation errors detected: "),
            "case {case:?}: expected both constraints reported, got {stated:?}"
        );
        // The clauses of one envelope, as the framework joins them.
        let clauses: Vec<&str> = stated
            .split_once(": ")
            .map(|(_, clauses)| clauses)
            .unwrap_or_default()
            .split("; ")
            .collect();
        assert_eq!(
            clauses.len(),
            2,
            "case {case:?}: expected two clauses, got {stated:?}"
        );
        let quoted = format!("Value '{resource}' at '");
        for clause in &clauses {
            assert!(
                clause.starts_with(&quoted),
                "case {case:?}: every clause must quote the whole submitted value, got \
                 {clause:?}"
            );
        }
        // Both of the member's requirements are reported, each about that same value.
        assert!(
            clauses.iter().any(|clause| clause
                .ends_with("Member must have length less than or equal to 10000")),
            "case {case:?}: expected the length clause, got {stated:?}"
        );
        assert!(
            clauses
                .iter()
                .any(|clause| clause.contains("Member must satisfy regular expression pattern: ")),
            "case {case:?}: expected the pattern clause, got {stated:?}"
        );
        // The two shapes a shortened echo takes, neither of which is wire text AWS emits.
        assert!(
            !stated.contains("bytes]") && !stated.contains("... ["),
            "case {case:?}: the clauses must carry no elision of the value, got {stated:?}"
        );
    }
}
