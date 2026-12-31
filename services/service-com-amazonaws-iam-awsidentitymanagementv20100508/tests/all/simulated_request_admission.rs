// SPDX-License-Identifier: CC0-1.0

//! What a policy SIMULATION request is ADMITTED by, over the awsQuery wire.
//!
//! The rule under test: every member of a simulation request is taken against the bounds and
//! forms the service publishes for THAT member, and against nothing else — so a value inside
//! them is simulated and answered a decision, and a value outside one is refused with the
//! error class that bound belongs to. Four readings of it, one suite each:
//!
//! * `ResourceHandlingOption` declares a length and no value set, so a value inside that
//!   length is admitted whether or not it names a published simulation scenario, while a
//!   scenario it DOES name is still run only once that scenario's resources are named;
//! * a service control policy document is additionally capped by the size the service states
//!   for an SCP, far below the length a policy document's shape declares, and a document past
//!   it is refused naming where it sat;
//! * a `PolicyExclusionList` identifier is a MATCH EXPRESSION over the policies in force, so
//!   it admits IAM's wildcards and any value within the published length of a name, and an
//!   identifier matching nothing is ignored rather than refused;
//! * a policy document is held to the character class the service accepts for one, which the
//!   printable-range expression its shape declares is wider than.
//!
//! Each suite is a TABLE whose rows differ along what the rule generalises over: the value's
//! length, the characters it carries, the member it arrived in and the position inside that
//! member. No single request is the specification.
//!
//! The awsQuery harness is the one `tests/all/user_lifecycle.rs` owns, and each simulation is
//! requested through the call its own suite owns (`tests/all/custom_policy_simulation.rs`,
//! `tests/all/policy_simulation.rs`), so a request here is built exactly as every other
//! simulation of this crate is.

use crate::custom_policy_simulation::simulate as simulate_custom;
use crate::policy_simulation::{
    principal, reported, simulate as simulate_principal, ALLOWED, EXPLICIT_DENY,
};
// The one spelling of a form parameter this crate's suites share.
use crate::role_lifecycle::param;
use crate::user_lifecycle::{call, element, elements, error_code, router};

/// The grant every row that must be SERVED simulates, so a served request reports a decision.
const ALLOW_LIST_USERS: &str = r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Action":"iam:ListUsers","Resource":"*"}]}"#;

/// The action those rows ask about.
const SIMULATED_ACTION: &str = "iam:ListUsers";

/// The longest `ResourceHandlingOption` the model admits (`ResourceHandlingOptionType`, len
/// 1..64, `smithy_query(query="shape",shape="ResourceHandlingOptionType")`) — the member
/// declares that length and no value set at all.
const MAX_RESOURCE_HANDLING_OPTION: usize = 64;

/// RULE: `ResourceHandlingOption` is taken against its published LENGTH alone — a value inside
/// it is simulated whether or not it names one of the scenarios the member documents — while a
/// value that does name one is run only once that scenario's resources are named.
#[tokio::test]
async fn a_resource_handling_option_is_taken_against_its_published_length() {
    let router = router();
    let whole_bound = "E".repeat(MAX_RESOURCE_HANDLING_OPTION);
    let past_bound = "E".repeat(MAX_RESOURCE_HANDLING_OPTION + 1);
    // (the case, the value, the resources the request names, the status, the error code for a
    // refused row)
    let rows: [(&str, &str, &[&str], u16, &str); 6] = [
        ("one character", "x", &[], 200, ""),
        ("the whole published length", &whole_bound, &[], 200, ""),
        (
            "a value carrying characters no published scenario's name has",
            "not a scenario at all!",
            &[],
            200,
            "",
        ),
        (
            "a published scenario's name with a suffix",
            "EC2-VPC-EBS-Snapshot",
            &[],
            200,
            "",
        ),
        (
            "a value past the published length",
            &past_bound,
            &[],
            400,
            // The bound is the MODEL's, so it is the request-validation fault this service
            // answers every value outside a declared bound with.
            "ValidationError",
        ),
        (
            "a published scenario short of the resources it requires",
            "EC2-VPC-EBS",
            &[],
            400,
            "InvalidInput",
        ),
    ];
    for (case, option, resources, status, code) in rows {
        let (answered, body) = simulate_custom(
            &router,
            &[ALLOW_LIST_USERS],
            &[SIMULATED_ACTION],
            resources,
            &[param("ResourceHandlingOption", option)],
        )
        .await;
        assert_eq!(
            answered, status,
            "case {case:?}: expected {status}, got {answered}: {body}"
        );
        if status == 200 {
            assert_eq!(
                reported(&body),
                vec![(SIMULATED_ACTION.to_string(), ALLOWED.to_string())],
                "case {case:?}: expected the supplied grant to decide, got {body}"
            );
            continue;
        }
        assert_eq!(
            error_code(&body),
            code,
            "case {case:?}: expected {code}, got {:?}: {body}",
            error_code(&body)
        );
    }
}

/// The maximum size the service states for a service control policy document, in characters —
/// the bound this suite reads back, far below the length the policy-document shape the member
/// carries declares (`policyDocumentType`, len 1..131072).
const MAX_SERVICE_CONTROL_POLICY: usize = 10_240;

/// A service control policy document of exactly `characters` characters: the grant, padded out
/// with the trailing whitespace a JSON policy document admits.
fn service_control_policy_of(characters: usize) -> String {
    let padding = characters.saturating_sub(ALLOW_LIST_USERS.len());
    format!("{ALLOW_LIST_USERS}{}", " ".repeat(padding))
}

/// The form parameter one service control policy document arrives in: the level of the
/// Organizations hierarchy and the document's position inside that level, both counted from
/// one, as the awsQuery protocol flattens the two nested lists.
fn service_control_policy(level: usize, position: usize, document: &str) -> (String, String) {
    param(
        &format!(
            "OrderedOrganizationPolicyInputList.member.{level}.ServiceControlPolicyInputList\
             .member.{position}"
        ),
        document,
    )
}

/// One service control policy document a row supplies: the level of the Organizations
/// hierarchy it applies at, its position inside that level, and the document itself — both
/// positions counted from one, as the request writes them.
type SuppliedPolicy<'a> = (usize, usize, &'a str);

/// One row of the size table: the case, the documents the request supplies, the status it is
/// answered with, and the position a refusal has to name.
type SizeRow<'a> = (&'a str, &'a [SuppliedPolicy<'a>], u16, &'a str);

/// RULE: a service control policy document a simulation is handed is capped by the size the
/// service states for one, and a document past it is refused naming the level of the hierarchy
/// and the position inside that level the document sat at, both counted from one.
#[tokio::test]
async fn a_service_control_policy_past_the_published_size_is_refused_by_its_position() {
    let router = router();
    let within = service_control_policy_of(MAX_SERVICE_CONTROL_POLICY);
    let past = service_control_policy_of(MAX_SERVICE_CONTROL_POLICY + 1);
    let rows: [SizeRow; 4] = [
        (
            "a document of exactly the published size",
            &[(1, 1, &within)],
            200,
            "",
        ),
        (
            "a document one character past it",
            &[(1, 1, &past)],
            400,
            "organization 1, policy 1",
        ),
        (
            "the second document of the first level",
            &[(1, 1, &within), (1, 2, &past)],
            400,
            "organization 1, policy 2",
        ),
        (
            "the second document of the second level",
            &[
                (1, 1, &within),
                (2, 1, &within),
                (2, 2, &past),
            ],
            400,
            "organization 2, policy 2",
        ),
    ];
    for (case, documents, status, named) in rows {
        let supplied: Vec<(String, String)> = documents
            .iter()
            .map(|(level, position, document)| {
                service_control_policy(*level, *position, document)
            })
            .collect();
        let (answered, body) = simulate_custom(
            &router,
            &[ALLOW_LIST_USERS],
            &[SIMULATED_ACTION],
            &[],
            &supplied,
        )
        .await;
        assert_eq!(
            answered, status,
            "case {case:?}: expected {status}, got {answered}: {body}"
        );
        if status == 200 {
            assert_eq!(
                elements(&body, "EvalDecision").len(),
                1,
                "case {case:?}: expected the simulation to be decided, got {body}"
            );
            continue;
        }
        assert_eq!(
            error_code(&body),
            "InvalidInput",
            "case {case:?}: expected InvalidInput, got {:?}: {body}",
            error_code(&body)
        );
        assert_eq!(
            element(&body, "Message"),
            format!(
                "Service control policy at {named} exceeds the maximum size of \
                 {MAX_SERVICE_CONTROL_POLICY} characters."
            ),
            "case {case:?}: expected the refusal to name {named:?}, got {body}"
        );
    }
}

/// The two inline policies the exclusion rows simulate: one granting the action and one
/// denying it, so WHICH of them the identifier selects is what the reported decision says.
const ALLOW_LIST_GROUPS: &str = r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Action":"iam:ListGroups","Resource":"*"}]}"#;
const DENY_LIST_GROUPS: &str = r#"{"Version":"2012-10-17","Statement":[{"Effect":"Deny","Action":"iam:ListGroups","Resource":"*"}]}"#;

/// The longest name a `PolicyExclusionList` identifier may carry
/// (`InlinePolicyIdentifierType$PolicyName` and `$AttachmentName`, len 1..128 each,
/// `smithy_query(query="shape",shape="InlinePolicyIdentifierType")`).
const MAX_IDENTIFIER_NAME: usize = 128;

/// The form parameters one inline-policy identifier arrives in.
fn excluded_inline_policy(
    policy_name: &str,
    attachment_name: &str,
) -> Vec<(String, String)> {
    vec![
        param(
            "PolicyExclusionList.member.1.InlinePolicyIdentifier.PolicyName",
            policy_name,
        ),
        param(
            "PolicyExclusionList.member.1.InlinePolicyIdentifier.AttachmentType",
            "user",
        ),
        param(
            "PolicyExclusionList.member.1.InlinePolicyIdentifier.AttachmentName",
            attachment_name,
        ),
    ]
}

/// RULE: a `PolicyExclusionList` identifier is a match expression over the policies in force —
/// it carries IAM's wildcards (at most one `*`, any number of `?`) and any other value within
/// the published length of a name, selects every policy it matches, and is IGNORED when it
/// matches none; only an identifier that is syntactically no identifier at all is refused.
#[tokio::test]
async fn an_exclusion_identifier_selects_the_policies_it_matches() {
    let router = router();
    let entity = "excluded-layers";
    let arn = principal(
        &router,
        "exclusion identifiers",
        entity,
        &[
            ("allow-listgroups", ALLOW_LIST_GROUPS),
            ("deny-listgroups", DENY_LIST_GROUPS),
        ],
    )
    .await;
    // With both policies in force the deny decides, so a row reporting `allowed` is one whose
    // identifier selected the deny and a row reporting `explicitDeny` is one whose identifier
    // selected nothing.
    let (status, body) = simulate_principal(&router, &arn, &["iam:ListGroups"], &[], &[]).await;
    assert_eq!(status, 200, "expected 200, got {status}: {body}");
    assert_eq!(
        reported(&body),
        vec![("iam:ListGroups".to_string(), EXPLICIT_DENY.to_string())],
        "expected the embedded deny to decide with no exclusion: {body}"
    );

    let whole_bound = "n".repeat(MAX_IDENTIFIER_NAME);
    let past_bound = "n".repeat(MAX_IDENTIFIER_NAME + 1);
    // (the case, the policy name, the entity name, the status, the decision a served row
    // reports)
    let rows: [(&str, &str, &str, u16, &str); 8] = [
        (
            "the policy's own name",
            "deny-listgroups",
            entity,
            200,
            ALLOWED,
        ),
        (
            "the policy's name in another case",
            "DENY-LISTGROUPS",
            entity,
            200,
            ALLOWED,
        ),
        (
            "a wildcard run over the policy name",
            "deny-*",
            entity,
            200,
            ALLOWED,
        ),
        (
            "a single-character wildcard in the policy name",
            "deny-listgroup?",
            entity,
            200,
            ALLOWED,
        ),
        (
            "a wildcard run over the entity name",
            "deny-listgroups",
            "excluded-*",
            200,
            ALLOWED,
        ),
        (
            // A name no policy of an account is created under is still an identifier: it
            // matches nothing, so the simulation runs with every policy in force.
            "a name carrying a character no policy is created under",
            "deny listgroups",
            entity,
            200,
            EXPLICIT_DENY,
        ),
        (
            "a name of the whole published length",
            &whole_bound,
            entity,
            200,
            EXPLICIT_DENY,
        ),
        (
            "a name past the published length",
            &past_bound,
            entity,
            400,
            "",
        ),
    ];
    for (case, policy_name, attachment_name, status, decision) in rows {
        let (answered, body) = simulate_principal(
            &router,
            &arn,
            &["iam:ListGroups"],
            &[],
            &excluded_inline_policy(policy_name, attachment_name),
        )
        .await;
        assert_eq!(
            answered, status,
            "case {case:?}: expected {status}, got {answered}: {body}"
        );
        if status != 200 {
            // The published LENGTH of a name is the MODEL's, so a value outside it is refused
            // with the request-validation fault this service answers every value outside a
            // declared bound with, naming the member and the bound.
            assert_eq!(
                error_code(&body),
                "ValidationError",
                "case {case:?}: expected ValidationError, got {:?}: {body}",
                error_code(&body)
            );
            assert_eq!(
                element(&body, "Message"),
                format!(
                    "1 validation error detected: Value at \
                     'policyExclusionList.1.member.inlinePolicyIdentifier.policyName' failed \
                     to satisfy constraint: Member must have length less than or equal to \
                     {MAX_IDENTIFIER_NAME}"
                ),
                "case {case:?}: expected the clause to name the member and the bound: {body}"
            );
            continue;
        }
        assert_eq!(
            reported(&body),
            vec![("iam:ListGroups".to_string(), decision.to_string())],
            "case {case:?}: expected {decision}, got {body}"
        );
    }

    // Both names of one identifier outside that bound are ONE counted refusal with a clause
    // for each, in the order the request declares the two members — the way the walk counts a
    // request's broken requirements.
    let (status, body) = simulate_principal(
        &router,
        &arn,
        &["iam:ListGroups"],
        &[],
        &excluded_inline_policy(&past_bound, &past_bound),
    )
    .await;
    assert_eq!(status, 400, "expected 400, got {status}: {body}");
    assert_eq!(
        element(&body, "Message"),
        format!(
            "2 validation errors detected: Value at \
             'policyExclusionList.1.member.inlinePolicyIdentifier.policyName' failed to \
             satisfy constraint: Member must have length less than or equal to \
             {MAX_IDENTIFIER_NAME}; Value at \
             'policyExclusionList.1.member.inlinePolicyIdentifier.attachmentName' failed to \
             satisfy constraint: Member must have length less than or equal to \
             {MAX_IDENTIFIER_NAME}"
        ),
        "expected one refusal counting both names, got {body}"
    );

    // More than one `*` is a wildcard in a position the member does not admit, so the
    // identifier names no policy at all and the request is refused rather than simulated.
    let (status, body) = simulate_principal(
        &router,
        &arn,
        &["iam:ListGroups"],
        &[],
        &excluded_inline_policy("deny-*-*", entity),
    )
    .await;
    assert_eq!(status, 400, "expected 400, got {status}: {body}");
    assert_eq!(
        error_code(&body),
        "InvalidInput",
        "expected InvalidInput for two wildcard runs, got {:?}: {body}",
        error_code(&body)
    );

    // Nothing above changed which policies the principal carries: the simulation with no
    // exclusion still reads the deny.
    let (status, body) = simulate_principal(&router, &arn, &["iam:ListGroups"], &[], &[]).await;
    assert_eq!(status, 200, "expected 200, got {status}: {body}");
    assert_eq!(
        reported(&body),
        vec![("iam:ListGroups".to_string(), EXPLICIT_DENY.to_string())],
        "a simulation must not change which policies are attached: {body}"
    );
    let (status, held) = call(
        &router,
        "GetUserPolicy",
        &[("UserName", entity), ("PolicyName", "deny-listgroups")],
    )
    .await;
    assert_eq!(
        status, 200,
        "the excluded policy must still be attached, got {status}: {held}"
    );
}

/// RULE: a `PolicyExclusionList` entry naming a managed policy selects every policy its ARN
/// matches — the wildcards the member admits sit in the resource name portion of the ARN — and
/// an ARN that matches none of the attached policies is ignored.
#[tokio::test]
async fn an_excluded_policy_arn_selects_the_managed_policies_it_matches() {
    let router = router();
    let entity = "excluded-attachments";
    let arn = principal(
        &router,
        "excluded attachments",
        entity,
        &[("allow-listgroups", ALLOW_LIST_GROUPS)],
    )
    .await;
    let (status, body) = call(
        &router,
        "CreatePolicy",
        &[
            ("PolicyName", "deny-listgroups"),
            ("PolicyDocument", DENY_LIST_GROUPS),
        ],
    )
    .await;
    assert_eq!(status, 200, "CreatePolicy must succeed, got {status}: {body}");
    let policy_arn = element(&body, "Arn");
    let (status, body) = call(
        &router,
        "AttachUserPolicy",
        &[("UserName", entity), ("PolicyArn", policy_arn.as_str())],
    )
    .await;
    assert_eq!(
        status, 200,
        "AttachUserPolicy must succeed, got {status}: {body}"
    );
    let path = policy_arn
        .rsplit_once('/')
        .map(|(addressed, _name)| addressed.to_string())
        .expect("a managed policy ARN carries its path");
    // (the case, the ARN the entry names, the status, the decision a served row reports)
    let rows: [(&str, String, u16, &str); 5] = [
        (
            "the policy's own ARN",
            policy_arn.clone(),
            200,
            ALLOWED,
        ),
        (
            "a wildcard run over the resource name",
            format!("{path}/deny-*"),
            200,
            ALLOWED,
        ),
        (
            "a single-character wildcard in the resource name",
            format!("{path}/deny-listgroup?"),
            200,
            ALLOWED,
        ),
        (
            "an ARN matching no attached policy",
            format!("{path}/allow-*"),
            200,
            EXPLICIT_DENY,
        ),
        (
            // A wildcard outside the resource name portion is one in a position the member
            // does not admit, so the entry names no policy at all.
            "a wildcard in the account the ARN names",
            "arn:aws:iam::*:policy/deny-listgroups".to_string(),
            400,
            "",
        ),
    ];
    for (case, excluded, status, decision) in rows {
        let (answered, body) = simulate_principal(
            &router,
            &arn,
            &["iam:ListGroups"],
            &[],
            &[param("PolicyExclusionList.member.1.PolicyArn", &excluded)],
        )
        .await;
        assert_eq!(
            answered, status,
            "case {case:?}: expected {status}, got {answered}: {body}"
        );
        if status != 200 {
            assert_eq!(
                error_code(&body),
                "InvalidInput",
                "case {case:?}: expected InvalidInput, got {:?}: {body}",
                error_code(&body)
            );
            continue;
        }
        assert_eq!(
            reported(&body),
            vec![("iam:ListGroups".to_string(), decision.to_string())],
            "case {case:?}: expected {decision}, got {body}"
        );
    }
}

/// A policy document carrying `glyph` inside a resource name — a position the policy grammar
/// leaves to the caller, so the document is a policy document whatever character sits there.
fn document_carrying(glyph: char) -> String {
    format!(
        r#"{{"Version":"2012-10-17","Statement":[{{"Effect":"Allow","Action":"iam:ListUsers","Resource":"arn:aws:iam::123456789012:user/caf{glyph}"}}]}}"#
    )
}

/// RULE: a policy document is held to the character class the service accepts for one — the
/// printable ASCII range and the printable half of Latin-1, with the control band between them
/// outside it — at every member a simulation takes a document in, and a document outside that
/// class is refused as the invalid request value it is.
#[tokio::test]
async fn a_policy_document_is_held_to_the_character_class_the_service_accepts() {
    let router = router();
    // (the case, the character the document carries, the status it is answered with)
    let characters = [
        ("a printable Latin-1 character", '\u{00e9}', 200),
        ("the last printable Latin-1 character", '\u{00ff}', 200),
        ("the delete character", '\u{007f}', 400),
        ("a character of the control band", '\u{0090}', 400),
        ("the last character of the control band", '\u{00a0}', 400),
    ];
    for (case, glyph, status) in characters {
        let document = document_carrying(glyph);
        // (the member the document arrives in, the parameters that carry it)
        let members: [(&str, Vec<(String, String)>); 3] = [
            ("PolicyInputList", Vec::new()),
            (
                "PermissionsBoundaryPolicyInputList",
                vec![param("PermissionsBoundaryPolicyInputList.member.1", &document)],
            ),
            (
                "ServiceControlPolicyInputList",
                vec![service_control_policy(1, 1, &document)],
            ),
        ];
        for (member, extra) in members {
            let documents: Vec<&str> = if member == "PolicyInputList" {
                vec![document.as_str()]
            } else {
                vec![ALLOW_LIST_USERS]
            };
            let (answered, body) = simulate_custom(
                &router,
                &documents,
                &[SIMULATED_ACTION],
                &[],
                &extra,
            )
            .await;
            assert_eq!(
                answered, status,
                "case {case:?} at {member}: expected {status}, got {answered}: {body}"
            );
            if status == 200 {
                continue;
            }
            assert_eq!(
                error_code(&body),
                "ValidationError",
                "case {case:?} at {member}: expected ValidationError, got {:?}: {body}",
                error_code(&body)
            );
        }
    }
}
