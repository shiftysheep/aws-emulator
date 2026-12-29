// SPDX-License-Identifier: CC0-1.0

//! WHICH values this service reads as an ARN placed at another endpoint, read through the one
//! operation whose refusals name the two classes apart — the export of an Automated Reasoning
//! policy version — over the same `MultiServiceRouter` the emulator boots.
//!
//! # The rule
//!
//! **The field an ARN places a resource by is its REGION field; that field places the resource
//! only while it IS a region and only for a value this service READS as an ARN at all.** A
//! region is spelled as every ARN pattern of this service spells it
//! (`[a-z0-9-]{1,20}`,
//! `smithy_query(query="shape",shape="AutomatedReasoningPolicyArn")`), which is the same form
//! a request's own credential scope names a region in; a field of any other shape — one past
//! that length, one carrying characters no region does, or none at all — names NO endpoint,
//! neither this one nor another. And a value longer than the longest ARN this service reads is
//! not read at all — a bound SHORTER than the member's own `@length(min: 1, max: 2048)` admits,
//! and recorded rather than modelled. Either way the value is one this service could not read
//! rather than one it will not serve, and it draws the unreadable-identifier sentence instead
//! of the region one.
//!
//! What the member's EXPRESSION then makes of a value it does read — the service
//! namespace, the account field, the policy id's characters, the version suffix, the width of
//! the resource field — does not change which sentence it draws: the corpus records the region
//! sentence for an ARN of another Region whose policy id is one character too wide and for one
//! whose service namespace is not this service's.
//!
//! Why it is one rule: the two sentences arrive as the same 400 `ValidationException` with no
//! distinguishing code, so the message is the only thing that tells a caller whether to point
//! its client at another endpoint or to fix the identifier it spelled.
//!
//! # What the tables below generalise over
//!
//! One row per independent form of the REGION field: this endpoint's own, two others, the
//! longest spelling a region takes and one character past it, a field carrying characters no
//! region does (in two forms), and an empty field — each paired with a resource field the
//! member's form admits and with two it refuses, so the sentence follows from the region
//! field and not from the clause the rest of the value broke. The second table spans the LENGTH
//! of the whole value: one well inside the bound, one exactly at it, one character past it, one
//! at the member's own `@length` maximum and one far past that — each in this endpoint's region
//! and in two others.

use crate::support::{emulator, label, Emulator, Reply, ACCOUNT, REGION};

/// What this service answers for an ARN it read as placing a resource at an endpoint it does
/// not serve (`crate::state::ARN_INVALID_FOR_SERVICE_REGION`), written out here so the
/// recorded sentence is pinned independently of the constant that produces it — the missing
/// full stop included.
const NOT_SERVED: &str = "The provided ARN is invalid for the service region";

/// What this service answers for a value it could not read as a policy ARN at all
/// (`crate::state::PROVIDED_ARN_INVALID`), pinned for the same reason — the trailing full stop
/// included.
const UNREADABLE: &str = "The provided ARN is invalid.";

/// The longest a REGION field is spelled, as every ARN `@pattern` of this service spells it
/// (`arn:aws(-[^:]+)?:bedrock:[a-z0-9-]{1,20}:…`).
const REGION_FIELD_MAX_LENGTH: usize = 20;

/// A policy ARN naming `resource` in `region`, of this endpoint's partition and account.
fn policy_arn(region: &str, resource: &str) -> String {
    format!("arn:aws:bedrock:{region}:{ACCOUNT}:automated-reasoning-policy/{resource}")
}

async fn export(emu: &Emulator, policy_arn: &str) -> Reply {
    emu.call(
        "GET",
        &format!("/automated-reasoning-policies/{}/export", label(policy_arn)),
        None,
    )
    .await
}

/// `(case, the region field, the sentence a refused value carrying it draws)`.
fn region_fields() -> Vec<(&'static str, String, &'static str)> {
    vec![
        ("this endpoint's own region", REGION.to_string(), UNREADABLE),
        ("another region", "eu-west-1".to_string(), NOT_SERVED),
        (
            "another region on another continent",
            "ap-southeast-2".to_string(),
            NOT_SERVED,
        ),
        (
            "a field at the longest a region is spelled",
            "a".repeat(REGION_FIELD_MAX_LENGTH),
            NOT_SERVED,
        ),
        (
            "a field one character past that length",
            "a".repeat(REGION_FIELD_MAX_LENGTH + 1),
            UNREADABLE,
        ),
        ("a field far past that length", "a".repeat(512), UNREADABLE),
        (
            "a field spelled in another case",
            "EU-WEST-1".to_string(),
            UNREADABLE,
        ),
        (
            "a field carrying a character no region does",
            "eu_west_1".to_string(),
            UNREADABLE,
        ),
        (
            "an empty field, how a partition-global resource is written",
            String::new(),
            UNREADABLE,
        ),
    ]
}

/// `(case, the resource field)`: one the member's form admits and two it refuses, so the
/// sentence a value draws is not read off the clause the resource field broke.
const RESOURCE_FIELDS: &[(&str, &str)] = &[
    ("a policy id the member's form admits", "abcdef123456"),
    ("a policy id one character too wide", "abcdef1234567"),
    ("a policy id that is no id", "NOT-A-POLICY-ID"),
];

/// The longest an `AutomatedReasoningPolicyArn` may be (`@length(min: 1, max: 2048)`,
/// `smithy_query(query="shape",shape="AutomatedReasoningPolicyArn")`) — the member's own bound,
/// which admits values longer than this service reads as an ARN.
const ARN_MAX_LENGTH: usize = 2048;

/// The longest value this control plane READS as an ARN (`crate::state::ARN_READ_MAX_LENGTH`),
/// written out here so the recorded bound is pinned by this suite independently of the constant
/// that produces it: the corpus records the export answering the region sentence for a policy
/// ARN of another Region exactly this long and the unreadable-identifier sentence for the same
/// value one character longer.
const ARN_READ_MAX_LENGTH: usize = 1600;

/// A policy ARN of `region` whose whole value is exactly `length` characters, padded in the
/// resource field.
fn padded(region: &str, length: usize) -> String {
    let base = policy_arn(region, "");
    let value = policy_arn(region, &"a".repeat(length - base.len()));
    assert_eq!(
        value.len(),
        length,
        "the padded ARN must be exactly {length} characters, got {}",
        value.len()
    );
    value
}

/// RULE, the length half: the region field is read of the values this service READS as an ARN —
/// a value longer than the longest of those is not read at all, so it places nothing and reports
/// the identifier this service could not read whichever region that field names. Inside that
/// bound the field places the resource however far past its own extent the resource field runs.
#[tokio::test]
async fn a_value_too_long_to_read_as_an_arn_places_nothing() {
    let emu = emulator();
    // `(case, the length of the whole value, whether this service reads a value that long as an
    // ARN)`: one well inside the bound, one exactly at it, one character past it, one at the
    // member's own `@length` maximum, and one far past that.
    let lengths: &[(&str, usize, bool)] = &[
        ("well inside the bound", 200, true),
        ("exactly at the bound", ARN_READ_MAX_LENGTH, true),
        ("one character past it", ARN_READ_MAX_LENGTH + 1, false),
        ("at the member's own length maximum", ARN_MAX_LENGTH, false),
        ("far past the member's maximum", ARN_MAX_LENGTH * 3, false),
    ];
    // The region the padded value names: this endpoint's own and two others.
    let regions: &[(&str, &str)] = &[
        ("this endpoint's own region", REGION),
        ("another region", "eu-west-1"),
        ("another region on another continent", "ap-southeast-2"),
    ];

    for (length_case, length, read_as_an_arn) in lengths {
        for (region_case, region) in regions {
            let case = format!("{region_case} / {length_case}");
            let reply = export(&emu, &padded(region, *length)).await;
            // A value this service reads is placed by its region field; a longer one is not.
            let expected = if *read_as_an_arn && *region != REGION {
                NOT_SERVED
            } else {
                UNREADABLE
            };
            assert_refused(&case, &reply, expected);
        }
    }
}

/// `reply` is 400 `ValidationException` whose `$.message` is exactly `sentence`.
fn assert_refused(case: &str, reply: &Reply, sentence: &str) {
    assert_eq!(
        (reply.status, reply.error.as_deref()),
        (400, Some("ValidationException")),
        "case {case:?}: expected 400 ValidationException, got {} {:?}",
        reply.status,
        reply.body
    );
    assert_eq!(
        reply.text("message"),
        sentence,
        "case {case:?}: expected the message {sentence:?}, got {:?}",
        reply.body
    );
}

/// RULE, the region half: which sentence a refused `policyArn` draws follows from whether its
/// region field IS a region, over every form of that field and whatever the resource field
/// behind it spells.
#[tokio::test]
async fn the_region_field_places_a_resource_only_while_it_is_a_region() {
    let emu = emulator();

    for (region_case, region, sentence) in region_fields() {
        for (resource_case, resource) in RESOURCE_FIELDS {
            let case = format!("{region_case} / {resource_case}");
            let reply = export(&emu, &policy_arn(&region, resource)).await;
            // An ARN of THIS endpoint whose resource field the member's form admits is read
            // and taken to the operation, which answers for the policy it names instead of
            // refusing the input; every other row is refused as input.
            if region == REGION && *resource == RESOURCE_FIELDS[0].1 {
                assert_ne!(
                    reply.status, 400,
                    "case {case:?}: an ARN of this endpoint the form admits reaches the \
                     operation, got {:?}",
                    reply.body
                );
                continue;
            }
            assert_eq!(
                (reply.status, reply.error.as_deref()),
                (400, Some("ValidationException")),
                "case {case:?}: expected 400 ValidationException, got {} {:?}",
                reply.status,
                reply.body
            );
            assert_eq!(
                reply.text("message"),
                sentence,
                "case {case:?}: expected the message {sentence:?}, got {:?}",
                reply.body
            );
        }
    }
}
