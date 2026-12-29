// SPDX-License-Identifier: CC0-1.0

//! The TWO classes of `policyArn` the export of a policy version refuses, driven end to end
//! over HTTP through the same `MultiServiceRouter` the emulator boots (`crate::support`).
//!
//! # The rule
//!
//! **An operation that reads a resource ARN itself refuses a value with 400
//! `ValidationException` and one of two fixed sentences, chosen by what it READ in the value
//! and not by which modelled clause the value broke: a value the member's own `@length` admits
//! whose REGION FIELD places what it
//! names at an endpoint this service does not serve — another Region — or that it read as that
//! family's ARN in a partition this endpoint does not mint ARNs in reports that the ARN is not
//! valid for the service region, and every other value the member's form refuses reports that
//! the ARN is invalid.** The second class is everything left: a value that is no ARN, one whose
//! region field is no region at all, one longer than any value this service READS as an ARN, and
//! one naming THIS
//! endpoint's own Region that this
//! service could not read as that family's ARN —
//! one of another service or another resource type, one whose account or partition field is
//! not the field an ARN of that resource carries, one naming the resource type with nothing
//! behind it and one carrying more behind that type than the resource id and version the model
//! spells there.
//!
//! The REGION field is read where the ARN form puts it, so it places what the value names
//! whatever the rest of the value spells: an ARN of another Region is refused as one this
//! endpoint will not serve however the member's expression then rules on the service
//! namespace, the account field, the policy id or the version behind it. That is what the
//! corpus records — a value whose service namespace is not this service's and whose Region is
//! not this endpoint's draws the region sentence. The field has to BE a region, though: one
//! spelled as every ARN pattern of this service spells it (`[a-z0-9-]{1,20}`), so a field past
//! that length or carrying characters no region does names NO endpoint and leaves the value in
//! the second class — and so does a value longer than the longest this service READS as an ARN,
//! which is shorter than the member's own `@length` admits.
//!
//! Both sentences are RECORDED behaviour (`simparity-wire-aws-v1`), not modelled rules: the
//! model states only that `ValidationException` is `@httpError 400`, and nothing in it marks
//! which refusal a value draws. The sentences themselves carry no part of the request.
//!
//! # What the table below generalises over
//!
//! One row per independent input along the axes the rule spans: the SPELLING of the value (an
//! ARN, a bare id, a filler string), the SERVICE NAMESPACE it carries (this service's and one
//! that is not), the REGION it names (this endpoint's, three others, a
//! field no region could be), the PARTITION (the one this endpoint serves and two others), the
//! ACCOUNT field (twelve digits and a field that is not), the RESOURCE field (a minted id, ids
//! one character narrower and wider than a policy's, an id filling the extent the model spells
//! and one past it, the version a cut version is addressed by, versions the clause refuses, and
//! the type with no id at all), the LENGTH of the whole value (inside the member's bound, at it
//! and past it), and the values the rule does NOT refuse at all (the ARN of a policy this
//! endpoint holds, and one it does not).

use serde_json::{json, Value};

use crate::support::{emulator, label, Emulator, Reply, ACCOUNT, REGION};

/// What this service answers for a policy ARN it read as placing a resource at an endpoint it
/// does not serve (`crate::state::ARN_INVALID_FOR_SERVICE_REGION`). Written out here rather
/// than read off the crate, so the recorded sentence is pinned by this suite independently of
/// the constant that produces it — the missing full stop included.
const NOT_SERVED: &str = "The provided ARN is invalid for the service region";

/// What this service answers for a value it could not read as a policy ARN at all
/// (`crate::state::PROVIDED_ARN_INVALID`), pinned here for the same reason — the trailing full
/// stop included.
const UNREADABLE: &str = "The provided ARN is invalid.";

/// The longest an `AutomatedReasoningPolicyArn` may be
/// (`@length(min: 1, max: 2048)`,
/// `smithy_query(query="shape",shape="AutomatedReasoningPolicyArn")`).
const ARN_MAX_LENGTH: usize = 2048;

/// The longest value this control plane READS as an ARN (`crate::state::ARN_READ_MAX_LENGTH`),
/// written out here so the recorded bound is pinned by this suite independently of the constant
/// that produces it: the corpus records the export answering the region sentence for a policy
/// ARN of another Region exactly this long and the unreadable-identifier sentence for the same
/// value one character longer.
const ARN_READ_MAX_LENGTH: usize = 1600;

/// The extent of the resource field behind the policy's resource type, as the model spells
/// what it holds (`automated-reasoning-policy/[a-z0-9]{12}(:([1-9][0-9]{0,11}))?`): a
/// twelve-character id, a `:`, and up to twelve version digits.
const RESOURCE_MAX_LENGTH: usize = 12 + 1 + 12;

/// A policy ARN of `partition`, `region` and `account` naming the resource field `resource`.
fn arn(partition: &str, region: &str, account: &str, resource: &str) -> String {
    format!("arn:{partition}:bedrock:{region}:{account}:automated-reasoning-policy/{resource}")
}

/// A policy ARN of this endpoint's partition and account naming `resource` in `region`.
fn in_region(region: &str, resource: &str) -> String {
    arn("aws", region, ACCOUNT, resource)
}

/// A policy ARN of another Region whose whole value is exactly `length` characters, padded in
/// the resource field — the field whose extent the rule reads.
fn padded_elsewhere(length: usize) -> String {
    let base = in_region("eu-west-1", "");
    let padded = in_region("eu-west-1", &"a".repeat(length - base.len()));
    assert_eq!(
        padded.len(),
        length,
        "the padded ARN must be exactly {length} characters, got {}",
        padded.len()
    );
    padded
}

/// What one request must be answered with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Expect {
    /// 400 `ValidationException` whose `$.message` is EXACTLY this sentence.
    Sentence(&'static str),
    /// The value is one this service reads and serves, so the request reaches the operation,
    /// which answers for the revision the ARN names instead of refusing the input.
    Read,
}

/// The `$.message` of `reply`'s error envelope, or the empty string when it carries none.
fn message(reply: &Reply) -> String {
    reply
        .body
        .get("message")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// Export the revision `policy_arn` names.
async fn export(emu: &Emulator, policy_arn: &str) -> Reply {
    emu.call(
        "GET",
        &format!("/automated-reasoning-policies/{}/export", label(policy_arn)),
        None,
    )
    .await
}

/// Every value this suite submits to `policyArn`, one row per form the rule distinguishes.
fn cases() -> Vec<(&'static str, String, Expect)> {
    vec![
        // ---- read as a policy ARN placed at another endpoint ----------------------
        (
            "another Region, a minted id",
            in_region("eu-west-1", "abcdef123456"),
            Expect::Sentence(NOT_SERVED),
        ),
        (
            "another Region on another continent",
            in_region("ap-southeast-2", "abcdef123456"),
            Expect::Sentence(NOT_SERVED),
        ),
        (
            "another Region, a version the policy could have cut",
            in_region("eu-central-1", "abcdef123456:7"),
            Expect::Sentence(NOT_SERVED),
        ),
        (
            "another Region, a policy id one character narrower than a policy's",
            in_region("eu-west-1", "abcdef12345"),
            Expect::Sentence(NOT_SERVED),
        ),
        (
            "another Region, a policy id one character wider than a policy's",
            in_region("eu-west-1", "abcdef1234567"),
            Expect::Sentence(NOT_SERVED),
        ),
        (
            "another Region, a policy id of the wrong case",
            in_region("eu-west-1", "ABCDEF123456"),
            Expect::Sentence(NOT_SERVED),
        ),
        (
            "another Region, a version the clause refuses",
            in_region("eu-west-1", "abcdef123456:0"),
            Expect::Sentence(NOT_SERVED),
        ),
        (
            "another Region, a resource field filling the extent the model spells",
            in_region("eu-west-1", &"a".repeat(RESOURCE_MAX_LENGTH)),
            Expect::Sentence(NOT_SERVED),
        ),
        (
            "a partition this endpoint does not mint ARNs in",
            arn("aws-cn", REGION, ACCOUNT, "abcdef123456"),
            Expect::Sentence(NOT_SERVED),
        ),
        (
            "a partition no vendor publishes",
            arn("aws-zzz", REGION, ACCOUNT, "abcdef123456"),
            Expect::Sentence(NOT_SERVED),
        ),
        (
            // RECORDED: the service namespace is not this service's and the Region is not this
            // endpoint's, and the refusal is the Region's — so the namespace is not read here.
            "another Region, a service namespace that is not this service's (recorded)",
            format!(
                "arn:aws:bedrock-x:eu-west-1:{ACCOUNT}:automated-reasoning-policy/abcdef123456"
            ),
            Expect::Sentence(NOT_SERVED),
        ),
        (
            "a partition this endpoint does not serve, with an id one character too wide",
            arn("aws-cn", REGION, ACCOUNT, "abcdef1234567"),
            Expect::Sentence(NOT_SERVED),
        ),
        // ---- values this service could not read as a policy ARN -------------------
        (
            "another Region, one character past that resource extent",
            in_region("eu-west-1", &"a".repeat(RESOURCE_MAX_LENGTH + 1)),
            Expect::Sentence(NOT_SERVED),
        ),
        (
            "a partition this endpoint does not serve, past the member's length",
            format!(
                "arn:aws-cn:bedrock:{REGION}:{ACCOUNT}:automated-reasoning-policy/{}",
                "a".repeat(ARN_MAX_LENGTH)
            ),
            Expect::Sentence(UNREADABLE),
        ),
        (
            // Longer than any value this service reads as an ARN: its region field places
            // nothing, so this is a value the service could not read — the same answer its
            // sibling row in another partition draws.
            "another Region, a resource field filling the member's whole length",
            padded_elsewhere(ARN_MAX_LENGTH),
            Expect::Sentence(UNREADABLE),
        ),
        (
            "another Region, one character past the member's length",
            padded_elsewhere(ARN_MAX_LENGTH + 1),
            Expect::Sentence(UNREADABLE),
        ),
        (
            // The longest value this service reads as an ARN, and one character past it: the
            // first is placed by its region field and the second is not read at all.
            "another Region, at the longest ARN this service reads",
            padded_elsewhere(ARN_READ_MAX_LENGTH),
            Expect::Sentence(NOT_SERVED),
        ),
        (
            "another Region, one character past the longest ARN this service reads",
            padded_elsewhere(ARN_READ_MAX_LENGTH + 1),
            Expect::Sentence(UNREADABLE),
        ),
        (
            "another Region, far past the member's length",
            padded_elsewhere(ARN_MAX_LENGTH * 2),
            Expect::Sentence(UNREADABLE),
        ),
        (
            "another Region, the resource type with no id behind it",
            in_region("eu-west-1", ""),
            Expect::Sentence(NOT_SERVED),
        ),
        (
            "another Region, an account field that is no account",
            arn("aws", "eu-west-1", "0", "abcdef123456"),
            Expect::Sentence(NOT_SERVED),
        ),
        (
            // The region FIELD places what the value names, and a field no region could be
            // places it nowhere — so this is a value the service could not read, not one it
            // will not serve. The field is a region while it is spelled as one, which the row
            // below holds at the longest spelling a region takes.
            "a region field no region could be",
            in_region(&"a".repeat(21), "abcdef123456"),
            Expect::Sentence(UNREADABLE),
        ),
        (
            "a region field at the longest a region is spelled",
            in_region(&"a".repeat(20), "abcdef123456"),
            Expect::Sentence(NOT_SERVED),
        ),
        (
            "a region field spelled in another case",
            in_region("EU-WEST-1", "abcdef123456"),
            Expect::Sentence(UNREADABLE),
        ),
        (
            "this endpoint's own Region, a policy id that is not one",
            in_region(REGION, "NOT-A-POLICY-ID"),
            Expect::Sentence(UNREADABLE),
        ),
        (
            "this endpoint's own Region, a version the clause refuses",
            in_region(REGION, "abcdef123456:0"),
            Expect::Sentence(UNREADABLE),
        ),
        (
            "this endpoint's own Region, the resource type with no id behind it",
            in_region(REGION, ""),
            Expect::Sentence(UNREADABLE),
        ),
        (
            "an ARN of another resource of this service",
            format!("arn:aws:bedrock:{REGION}:{ACCOUNT}:model-invocation-job/abcdef123456"),
            Expect::Sentence(UNREADABLE),
        ),
        (
            "an ARN of another service",
            format!("arn:aws:iam::{ACCOUNT}:role/not-a-policy"),
            Expect::Sentence(UNREADABLE),
        ),
        (
            "a bare policy id rather than an ARN",
            "abcdef123456".to_string(),
            Expect::Sentence(UNREADABLE),
        ),
        (
            "a filler string inside the member's length",
            "r".repeat(ARN_MAX_LENGTH - 1),
            Expect::Sentence(UNREADABLE),
        ),
        (
            "a filler string past the member's length",
            "r".repeat(ARN_MAX_LENGTH + 1),
            Expect::Sentence(UNREADABLE),
        ),
        // ---- the values this rule refuses nothing for ------------------------------
        // Read as policy ARNs of this endpoint, so the input rule under test says nothing
        // about them: what the export then answers for an id this account never issued is
        // `export_policy_version_ownership.rs`'s rule.
        (
            "a well-formed ARN of this endpoint nothing minted",
            in_region(REGION, "00000000000z"),
            Expect::Read,
        ),
        (
            "a well-formed versioned ARN of this endpoint nothing minted",
            in_region(REGION, "00000000000z:1"),
            Expect::Read,
        ),
    ]
}

/// RULE: which of the two sentences a refused `policyArn` draws follows from what this service
/// read in the value — an ARN placing a resource at an endpoint it does not serve, or a value
/// it could not read as a policy ARN at all — over every spelling, field and length the rule
/// spans.
#[tokio::test]
async fn a_refused_policy_arn_states_the_class_this_service_read_it_as() {
    let emu = emulator();
    for (case, value, expect) in cases() {
        let reply = export(&emu, &value).await;
        match expect {
            Expect::Sentence(sentence) => {
                assert_eq!(
                    (reply.status, reply.error.as_deref()),
                    (400, Some("ValidationException")),
                    "case {case:?}: expected 400 ValidationException, got {} {:?}",
                    reply.status,
                    reply.body
                );
                assert_eq!(
                    message(&reply),
                    sentence,
                    "case {case:?}: expected the message {sentence:?}, got {:?}",
                    message(&reply)
                );
            }
            Expect::Read => {
                assert_ne!(
                    reply.status, 400,
                    "case {case:?}: expected the ARN to be read and the request to reach the \
                     operation, got 400 with {:?}",
                    message(&reply)
                );
            }
        }
    }
}

/// RULE, the disclosure half: neither sentence carries any part of the request — not the value,
/// not the member that carried it, not the expression that member declares — which is what
/// tells them apart from the constraint envelope for a client branching on the message.
#[tokio::test]
async fn neither_sentence_carries_any_part_of_the_request() {
    let emu = emulator();
    for (case, value, expect) in cases() {
        if expect == Expect::Read {
            continue;
        }
        let answered = message(&export(&emu, &value).await);
        for forbidden in [
            "validation error",
            "failed to satisfy constraint",
            "regular expression pattern",
            "arn:aws",
            "policyArn",
            ACCOUNT,
            REGION,
        ] {
            assert!(
                !answered.contains(forbidden),
                "case {case:?}: the sentence must not carry {forbidden:?}, got {answered:?}"
            );
        }
    }
}

/// RULE, the other half of the two classes: a policy this endpoint HOLDS exports under the ARN
/// it was minted with, and the same policy's ARN read in another Region is refused as one this
/// endpoint will not serve — so the rows above are refused for the ARN they carry and not for
/// the operation.
#[tokio::test]
async fn the_policy_this_endpoint_holds_exports_while_its_arn_elsewhere_is_refused() {
    let emu = emulator();
    let created = emu
        .call(
            "POST",
            "/automated-reasoning-policies",
            Some(json!({
                "name": "refusal-class-probe",
                "policyDefinition": { "version": "1" },
            })),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "case setup: CreateAutomatedReasoningPolicy must answer 200, got {} {:?}",
        created.status, created.body
    );
    let policy_arn = created.text("policyArn");
    let served = export(&emu, &policy_arn).await;
    assert_eq!(
        served.status, 200,
        "case \"the policy this endpoint holds\": the export must answer 200, got {} {:?}",
        served.status, served.body
    );

    let id = policy_arn
        .rsplit_once('/')
        .map(|(_, id)| id.to_string())
        .expect("the minted ARN carries the policy id");
    for region in ["eu-west-1", "us-east-1", "ap-southeast-2"] {
        let elsewhere = export(&emu, &in_region(region, &id)).await;
        assert_eq!(
            (elsewhere.status, elsewhere.error.as_deref()),
            (400, Some("ValidationException")),
            "case {region:?}: the same policy's ARN elsewhere is refused, got {} {:?}",
            elsewhere.status,
            elsewhere.body
        );
        assert_eq!(
            message(&elsewhere),
            NOT_SERVED,
            "case {region:?}: expected the message {NOT_SERVED:?}, got {:?}",
            message(&elsewhere)
        );
    }
}
