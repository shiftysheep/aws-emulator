// SPDX-License-Identifier: CC0-1.0

//! The sentence an IAM decision refuses a request to this service with, stated WHOLE.
//!
//! THE RULE UNDER TEST: an authorization refusal carries IAM's own sentence, and the two
//! ARNs it is worded around — the principal the presented credential speaks for and the
//! resource the request addressed — are stated in full however long they are. The sentence
//! belongs to the identity layer rather than to this service, which holds it to no length of
//! its own: nothing in it is shortened or replaced by a byte count to fit the `@length` the
//! `Message` member carrying it declares
//! (`smithy_query(query="shape",shape="com.amazonaws.ebs#ErrorMessage")` reports 0..256, and
//! an ordinary assumed-role session already puts this sentence past it). A refusal this
//! service words around a value a REQUEST MEMBER carried is a different rule, held to that
//! maximum, which `crate::refusal_messages_fit_the_modelled_length` owns.
//!
//! Rows span what the rule generalises over: which operation's action is judged (all six the
//! model binds, `smithy_query(query="digest")`), which of IAM's rules withheld the grant,
//! how long the principal is (an IAM user, an assumed-role session, a role and session name
//! at IAM's own maxima) and how long the resource ARN is (both snapshot id widths this
//! service mints, the collection a create is judged against, and a Region read off a
//! credential scope that is bounded by nothing) — the longer rows putting the sentence far
//! past that modelled maximum. The same sentence is driven end to end, over the wire and
//! against seeded IAM and STS stores, by `crate::identity_authorization`.

/// Every action this service judges, one per operation the model binds to it
/// (`smithy_query(query="digest")` lists them), spelled in the namespace the gate publishes
/// them under.
const ACTIONS: [&str; 6] = [
    "ebs:StartSnapshot",
    "ebs:PutSnapshotBlock",
    "ebs:CompleteSnapshot",
    "ebs:GetSnapshotBlock",
    "ebs:ListSnapshotBlocks",
    "ebs:ListChangedBlocks",
];

/// IAM's whole sentence for an authorization refusal: who was refused, which action, on
/// which resource, and which of IAM's rules refused it — every value as the request and the
/// stored policies carried it, with nothing held back.
///
/// Spelled out here rather than built from the helper the implementation calls, so a change
/// to the wording, or any shortening of either ARN, fails this test.
///
/// `pub(crate)` so the sibling suite that drives this refusal over the wire names this one
/// rendering rather than growing a second copy of it.
pub(crate) fn expected_denial(
    principal: &str,
    action: &str,
    resource: &str,
    reason: &str,
) -> String {
    format!(
        "User: {principal} is not authorized to perform: {action} on resource: {resource} \
         {reason}"
    )
}

/// RULE: the sentence an IAM decision refuses a request with names the principal and the
/// resource whole, for every action this service judges, every rule a refusal can rest on,
/// and ARNs of any length — including the ones that carry the sentence past the `@length`
/// the `Message` member declares.
#[test]
fn the_authorization_refusal_states_the_principal_and_the_resource_whole() {
    // (case, the principal a refusal names) — `RoleName` is `@length` 1..64 and
    // `RoleSessionName` 2..64 in IAM's own model, so the third row is the longest principal
    // an assumed-role session can be named by.
    let principals: [(&str, String); 3] = [
        (
            "an IAM user",
            "arn:aws:iam::000000000000:user/ebs-writer".to_string(),
        ),
        (
            "an assumed-role session",
            "arn:aws:sts::000000000000:assumed-role/ebs-direct-api-writer/deny-test".to_string(),
        ),
        (
            "a role and session name at IAM's maxima",
            format!(
                "arn:aws:sts::000000000000:assumed-role/{}/{}",
                "r".repeat(64),
                "s".repeat(64)
            ),
        ),
    ];
    // (case, the resource ARN the request addressed) — the two snapshot id widths this
    // service accepts, the collection a create is judged against, and a Region read off a
    // credential scope that is bounded by nothing.
    let resources: [(&str, String); 4] = [
        (
            "a 17-hex snapshot id",
            "arn:aws:ec2:us-east-1::snapshot/snap-0123456789abcdef0".to_string(),
        ),
        (
            "an 8-hex snapshot id",
            "arn:aws:ec2:us-east-1::snapshot/snap-0123abcd".to_string(),
        ),
        (
            "every snapshot of the Region",
            "arn:aws:ec2:us-east-1::snapshot/*".to_string(),
        ),
        (
            "a 500-character credential-scope Region",
            format!(
                "arn:aws:ec2:{}::snapshot/snap-0123456789abcdef0",
                "e".repeat(500)
            ),
        ),
    ];

    // At least one row has to be longer than the modelled maximum, or the rule the suite is
    // about — that this sentence is not held to it — would never be exercised.
    let mut past_the_modelled_maximum = 0_usize;

    for action in ACTIONS {
        // (case, which of IAM's rules withheld the grant), as the shared module words each.
        let reasons: [(&str, String); 3] = [
            (
                "no identity-based policy allows it",
                format!("because no identity-based policy allows the {action} action"),
            ),
            (
                "an explicit deny",
                "with an explicit deny in an identity-based policy".to_string(),
            ),
            (
                "no permissions boundary allows it",
                format!("because no permissions boundary allows the {action} action"),
            ),
        ];
        for (who, principal) in &principals {
            for (what, resource) in &resources {
                for (why, reason) in &reasons {
                    let case = format!("{action} for {who} on {what}, refused by {why}");
                    let message = service_com_amazonaws_ebs_ebs::state::unauthorized_action_message(
                        principal, action, resource, reason,
                    );
                    assert_eq!(
                        message,
                        expected_denial(principal, action, resource, reason),
                        "case {case:?}: expected IAM's whole sentence, got {message:?}"
                    );
                    // Each ARN appears as itself, so a caller can compare it to the
                    // principals and resources it knows.
                    for value in [principal, resource] {
                        assert!(
                            message.contains(value.as_str()),
                            "case {case:?}: expected {value:?} stated whole, got {message:?}"
                        );
                    }
                    // And no part of it is replaced by a count of the bytes it had.
                    assert!(
                        !message.contains("... ["),
                        "case {case:?}: no part of the sentence may be elided, got {message:?}"
                    );
                    if message.chars().count() > 256 {
                        past_the_modelled_maximum += 1;
                    }
                }
            }
        }
    }

    assert!(
        past_the_modelled_maximum > 0,
        "the rows must include a sentence longer than the 256 characters the Message member \
         declares, got {past_the_modelled_maximum} such rows"
    );
}
