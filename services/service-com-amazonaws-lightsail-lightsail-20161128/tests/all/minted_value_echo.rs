// SPDX-License-Identifier: CC0-1.0

//! Whether a value the SERVICE minted publishes a string the CALLER chose — and
//! how a suite states that it does not.
//!
//! A support code names the resource behind the record: the account the service
//! holds that resource in, a `/`, and the identifier that service knows it by,
//! which for a bucket's store is the handle the object-storage plane holds it
//! under — `crate::state::support_code` over
//! `crate::state::backing_bucket_store_id`, the store type ahead of a one-way
//! digest of a record id drawn per process, so the digest's characters differ on
//! every run of a suite.
//! Searching such a value for a caller-chosen name therefore answers two
//! different things: for a name the code's own alphabet cannot spell it answers
//! "never", and for one that alphabet CAN spell it answers "whichever digest this
//! run drew" — a three-character name of nothing but hexadecimal digits turns up
//! inside a seventeen-character digest about once in a few thousand runs. An
//! assertion whose outcome is drawn with the digest is no assertion, so the
//! absence of the name is stated the two ways that hold for EVERY digest the
//! service can mint:
//!
//! * the code is never the one the NAME would have produced — neither the name
//!   taken as the backing identifier nor the name digested as a record id, the
//!   two ways a caller's name could reach a support code at all; and
//! * the code carries the name NOWHERE, asserted for a name no digest spells,
//!   which is where finding it is evidence of a copy rather than a coincidence.
//!
//! [`assert_support_code_publishes_no_name`] is `pub(crate)` so the bucket
//! suites (`bucket_lifecycle.rs`, `bucket_store_identity.rs`) hold a support
//! code to this one statement wherever they read one, rather than each carrying
//! a copy of it.

use serde_json::{json, Value};
use service_com_amazonaws_lightsail_lightsail_20161128::state;

use crate::instance_lifecycle::Emulator;

/// Whether a published code can spell `value`, so finding `value` inside one
/// says nothing about where it came from.
///
/// The alphabet is the code's own: the handle a bucket's support code names is
/// the store type (`bucket`) ahead of a hex-encoded digest written in the ten
/// digits and `a`..`f` in lower case, the two joined by `-`. A value carrying any
/// other character — a letter the type and the digest both leave out, an
/// upper-case letter — is one no handle holds, and no bucket name carries the `/`
/// the code's account field is followed by. The empty value is spelled by every
/// digest.
pub(crate) fn a_digest_can_spell(value: &str) -> bool {
    value
        .chars()
        .all(|c| matches!(c, '0'..='9' | 'a'..='f' | '-') || "bucket".contains(c))
}

/// Assert the support `code` of a bucket publishes nothing of the caller-chosen
/// `name`, whatever digest this run minted — the module's two statements, in
/// that order.
pub(crate) fn assert_support_code_publishes_no_name(case: &str, code: &str, name: &str) {
    for (how, derived) in [
        ("the name taken as the identifier", state::support_code(name)),
        (
            "the name digested as a record id",
            state::support_code(&state::backing_bucket_store_id(name)),
        ),
    ] {
        assert_ne!(
            code, derived,
            "case {case}: a support code names the store the service minted for this bucket, so \
             it is never the code {how} would have produced, got {code:?}"
        );
    }
    assert!(
        a_digest_can_spell(name) || !code.contains(name),
        "case {case}: the name the caller chose belongs to the name member, not to the support \
         code, got {code:?}"
    );
}

/// One create case: the name the caller chose, and what makes that name a case.
struct Row {
    case: &'static str,
    name: &'static str,
}

/// The names, spanning what the rule generalises over: the alphabet the name is
/// written in — one a digest spells and one it cannot — and its length at both
/// bounds the modelled `BucketName` admits (length 3..54, pattern
/// `^[a-z0-9][a-z0-9-]{1,52}[a-z0-9]$`, from
/// `smithy_query(query="shape",shape="BucketName")`).
const ROWS: &[Row] = &[
    Row {
        case: "the shortest name the model admits, every character one a digest spells",
        name: "abc",
    },
    Row {
        case: "a digits-only name, likewise spelled by a digest",
        name: "012345",
    },
    Row {
        case: "the longest name the model admits, every character one a digest spells",
        name: "deadbeefdeadbeefdeadbeefdeadbeefdeadbeefdeadbeefdeadbe",
    },
    Row {
        case: "a hyphenated name carrying letters no digest spells",
        name: "minted-value-echo-bucket",
    },
];

/// RULE: a bucket's support code names the store handle the service minted for
/// it, so no name a caller can choose reaches it — whatever alphabet
/// or length that name is written in — and the stored record answers the same
/// code a later read reports.
#[tokio::test]
async fn no_caller_chosen_bucket_name_reaches_the_support_code() {
    // ONE account holding every row, so each case is made against a store that
    // already holds the rows before it.
    let emulator = Emulator::new();

    for row in ROWS {
        let case = row.case;
        let created = emulator
            .ok(
                "CreateBucket",
                json!({"bucketName": row.name, "bundleId": "small_1_0"}),
            )
            .await;
        let bucket = created["bucket"].clone();
        let code = support_code(case, &bucket);
        assert_support_code_publishes_no_name(case, &code, row.name);

        // The round trip: the record the create reported is the one the reader
        // answers from, so the same code is published by both.
        let listed = emulator
            .ok("GetBuckets", json!({"bucketName": row.name}))
            .await["buckets"][0]
            .clone();
        assert_eq!(
            support_code(case, &listed),
            code,
            "case {case}: the read must report the support code the create did, got {listed:?}"
        );
    }
}

/// RULE: a value is one a published code can spell exactly when every character
/// of it is one the store type or its digest is written in — a lower-case
/// hexadecimal digit, a letter of the type, or the `-` the two are joined by — so
/// it is a value whose presence inside a code says nothing.
#[test]
fn a_digest_spells_a_value_exactly_when_every_character_is_one_a_code_is_written_in() {
    // The rows walk the alphabet from both sides: values a digest can produce
    // (the bucket names of [`ROWS`] among them) and values it cannot, each
    // differing in the one character that decides the case.
    let cases: &[(&str, bool)] = &[
        ("", true),
        ("abc", true),
        ("012345", true),
        ("deadbeefdeadbeefdeadbeefdeadbeefdeadbeefdeadbeefdeadbe", true),
        ("0123456789abcdef", true),
        // The `-` the store type and its digest are joined by is one of its
        // characters too, and so is every letter of the type itself.
        ("abc-", true),
        ("bucket", true),
        // One character past the alphabet is enough: `g`, or the same digits in
        // upper case, which a hex-encoded digest never carries.
        ("abcg", false),
        ("ABC", false),
        ("storage-one", false),
        ("minted-value-echo-bucket", false),
        ("zzz", false),
    ];
    for (value, expected) in cases {
        let actual = a_digest_can_spell(value);
        assert_eq!(
            actual, *expected,
            "case {value:?}: expected a_digest_can_spell to answer {expected}, got {actual}"
        );
    }
}

/// The `supportCode` of `record`, asserted present.
fn support_code(case: &str, record: &Value) -> String {
    record["supportCode"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case}: expected a supportCode, got {record:?}"))
        .to_string()
}
