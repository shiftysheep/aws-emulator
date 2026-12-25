// SPDX-License-Identifier: CC0-1.0

//! In which ORDER this service lists an enumerated type's value set when it refuses a value
//! outside one, end to end over its own `rpcv2Cbor` wire.
//!
//! The rule, one level above any one recorded request: a constraint clause about an enumerated
//! member lists the values that member's TYPE admits in the order the hash table of those
//! values is walked — ascending bucket of each value's own string hash, a shared bucket read
//! from the head it was pushed onto
//! (`service_common::validation_message::in_hashed_enum_order`, the tree's one derivation of
//! that order) — and not in the order the model happens to declare them. The order is a
//! function of the admissible values alone, so it belongs to the TYPE: the member that carried
//! a value, the operation that carried that member and the depth it sat at do not enter into
//! it, and one type is listed alike wherever it is carried.
//!
//! The rows differ along what the rule generalises over: how many values the type admits (two,
//! five and seven), whether two of them share a bucket (the invitation status and the evidence
//! filter name each have one collision, the framework and principal types none), whether the
//! stated order differs from the model's declaration order at all, how deep the member sits (a
//! top-level member and a member of a structure inside a list), which operation carried it,
//! and what the caller submitted (a value outside every set, a mis-cased member of the set,
//! and the empty string).
//!
//! The wire harness is the one this crate's suites share: `tests/all/*.rs` are modules of ONE
//! test target, so `Assurance`, `Answer` and `assert_failure` come from there rather than being
//! copied.

use service_com_amazonaws_assurance_assurance::ops::types::{
    AssignPermissionSetInput, EvidenceFilter, ListEvidenceInput, ListFrameworksInput,
    ListInboundInvitationsInput, ListOutboundInvitationsInput,
    ASSIGN_PERMISSION_SET_INPUT_SCHEMA, LIST_EVIDENCE_INPUT_SCHEMA, LIST_FRAMEWORKS_INPUT_SCHEMA,
    LIST_INBOUND_INVITATIONS_INPUT_SCHEMA, LIST_OUTBOUND_INVITATIONS_INPUT_SCHEMA,
};

use crate::environment_and_project_lifecycle::{assert_failure, Answer, Assurance};

/// The error class every constraint refusal of this service carries, and the status it carries
/// it at (`smithy_query(query="operation",operation="ListFrameworks")`: `ValidationException`,
/// `httpError` 400).
const VALIDATION_EXCEPTION: &str = "ValidationException";
const VALIDATION_STATUS: u16 = 400;

/// An environment reference inside the form `EnvironmentArn` declares — its bare-id branch — so
/// no case here is refused for a member it is not about.
const AN_ENVIRONMENT: &str = "env-reference";

/// A project name inside the form `ProjectName` declares, for the same reason.
const A_PROJECT: &str = "payments-governance";

/// `InvitationStatus` as its refusals LIST it. The text AWS's own recorded refusal of an
/// out-of-set `status` carries, which is neither the order the model declares
/// (`smithy_query(query="shape",shape="InvitationStatus")`: `PENDING`, `ACTIVE`, `REJECTED`,
/// `REVOKED`, `EXPIRED`) nor a sort of the values.
const STATED_INVITATION_STATUSES: &str = "[EXPIRED, ACTIVE, PENDING, REVOKED, REJECTED]";

/// `FrameworkType` as its refusals list it, from the same source. The model declares
/// `MANAGED`, `CUSTOM`.
const STATED_FRAMEWORK_TYPES: &str = "[CUSTOM, MANAGED]";

/// `PrincipalType` as its refusals list it, from the same source — a type whose listing happens
/// to agree with the model's declaration order (`USER`, `GROUP`), since the order is a function
/// of the values and not of the declaration.
const STATED_PRINCIPAL_TYPES: &str = "[USER, GROUP]";

/// `EvidenceFilterName` as its refusals list it: the same derivation over the values
/// `smithy_query(query="closure",operation="ListEvidence")` reports (`evidence-id`, `status`,
/// `framework`, `framework-version`, `control-id`, `purpose`, `connection-type`), the widest
/// value set a member of this service's requests carries.
const STATED_EVIDENCE_FILTER_NAMES: &str =
    "[connection-type, framework-version, control-id, evidence-id, status, purpose, framework]";

/// The whole message of a refusal carrying ONE clause about `member`, whose value set is
/// `listed`.
fn one_value_set(member: &str, listed: &str) -> String {
    format!(
        "1 validation error detected: Value at '{member}' failed to satisfy constraint: Member \
         must satisfy enum value set: {listed}"
    )
}

/// Assert `answer` is the constraint refusal whose one clause lists `listed` for `member`.
fn assert_lists(case: &str, answer: &Answer, member: &str, listed: &str) {
    assert_failure(
        case,
        answer,
        VALIDATION_STATUS,
        VALIDATION_EXCEPTION,
        &one_value_set(member, listed),
    );
}

/// RULE: a value outside an enumerated member's set is refused with that member's whole value
/// set listed in the order this service lists one in — whichever operation carried the member,
/// however deep it sat, and whatever the caller submitted.
#[tokio::test]
async fn a_value_outside_an_enumerated_set_lists_the_set_in_the_stated_order() {
    let emulator = Assurance::new();

    // (case, the answer, the member the clause names, the value set it lists)
    let answers: Vec<(&str, Answer, &str, &str)> = vec![
        (
            "an invitation status outside the set, on the inbound listing",
            emulator
                .call(
                    "ListInboundInvitations",
                    LIST_INBOUND_INVITATIONS_INPUT_SCHEMA,
                    &ListInboundInvitationsInput {
                        status: Some("SUSPENDED".to_string()),
                        ..Default::default()
                    },
                )
                .await,
            "status",
            STATED_INVITATION_STATUSES,
        ),
        (
            "a mis-cased member of the same set, on the outbound listing",
            emulator
                .call(
                    "ListOutboundInvitations",
                    LIST_OUTBOUND_INVITATIONS_INPUT_SCHEMA,
                    &ListOutboundInvitationsInput {
                        environment_arn: AN_ENVIRONMENT.to_string(),
                        status: Some("active".to_string()),
                        ..Default::default()
                    },
                )
                .await,
            "status",
            STATED_INVITATION_STATUSES,
        ),
        (
            "a framework type outside its two-value set",
            emulator
                .call(
                    "ListFrameworks",
                    LIST_FRAMEWORKS_INPUT_SCHEMA,
                    &ListFrameworksInput {
                        r#type: Some("SHARED".to_string()),
                        environment_arn: AN_ENVIRONMENT.to_string(),
                        ..Default::default()
                    },
                )
                .await,
            "type",
            STATED_FRAMEWORK_TYPES,
        ),
        (
            "an empty framework type, which no set holds either",
            emulator
                .call(
                    "ListFrameworks",
                    LIST_FRAMEWORKS_INPUT_SCHEMA,
                    &ListFrameworksInput {
                        r#type: Some(String::new()),
                        environment_arn: AN_ENVIRONMENT.to_string(),
                        ..Default::default()
                    },
                )
                .await,
            "type",
            STATED_FRAMEWORK_TYPES,
        ),
        (
            "a principal type outside its two-value set",
            emulator
                .call(
                    "AssignPermissionSet",
                    ASSIGN_PERMISSION_SET_INPUT_SCHEMA,
                    &AssignPermissionSetInput {
                        environment_arn: AN_ENVIRONMENT.to_string(),
                        principal_type: "ROLE".to_string(),
                        principal_id: "payments-auditors".to_string(),
                        permission_set_id: "ps-reader".to_string(),
                        scopes: None,
                    },
                )
                .await,
            "principalType",
            STATED_PRINCIPAL_TYPES,
        ),
        (
            "an evidence filter name outside its seven-value set, inside a list",
            emulator
                .call(
                    "ListEvidence",
                    LIST_EVIDENCE_INPUT_SCHEMA,
                    &ListEvidenceInput {
                        environment_arn: AN_ENVIRONMENT.to_string(),
                        project: A_PROJECT.to_string(),
                        filters: Some(vec![EvidenceFilter {
                            name: "uploaded-by".to_string(),
                            values: vec!["someone".to_string()],
                        }]),
                        ..Default::default()
                    },
                )
                .await,
            "filters.1.member.name",
            STATED_EVIDENCE_FILTER_NAMES,
        ),
    ];

    for (case, answer, member, listed) in answers {
        assert_lists(case, &answer, member, listed);
    }
}

/// RULE (the other half): the stated order is the TYPE's own listing and not the model's
/// declaration order — a refusal never lists a set in the order the model declares it where
/// the two differ, and never echoes the value that was refused.
#[tokio::test]
async fn a_stated_listing_is_not_the_models_declaration_order() {
    let emulator = Assurance::new();

    // (case, the answer, the submitted value, the order the model DECLARES the set in)
    let answers: Vec<(&str, Answer, &str, &str)> = vec![
        (
            "the invitation statuses",
            emulator
                .call(
                    "ListInboundInvitations",
                    LIST_INBOUND_INVITATIONS_INPUT_SCHEMA,
                    &ListInboundInvitationsInput {
                        status: Some("SUSPENDED".to_string()),
                        ..Default::default()
                    },
                )
                .await,
            "SUSPENDED",
            "[PENDING, ACTIVE, REJECTED, REVOKED, EXPIRED]",
        ),
        (
            "the framework types",
            emulator
                .call(
                    "ListFrameworks",
                    LIST_FRAMEWORKS_INPUT_SCHEMA,
                    &ListFrameworksInput {
                        r#type: Some("SHARED".to_string()),
                        environment_arn: AN_ENVIRONMENT.to_string(),
                        ..Default::default()
                    },
                )
                .await,
            "SHARED",
            "[MANAGED, CUSTOM]",
        ),
        (
            "the evidence filter names",
            emulator
                .call(
                    "ListEvidence",
                    LIST_EVIDENCE_INPUT_SCHEMA,
                    &ListEvidenceInput {
                        environment_arn: AN_ENVIRONMENT.to_string(),
                        project: A_PROJECT.to_string(),
                        filters: Some(vec![EvidenceFilter {
                            name: "uploaded-by".to_string(),
                            values: vec!["someone".to_string()],
                        }]),
                        ..Default::default()
                    },
                )
                .await,
            "uploaded-by",
            "[evidence-id, status, framework, framework-version, control-id, purpose, \
             connection-type]",
        ),
    ];

    for (case, answer, submitted, declared) in answers {
        assert!(
            !answer.mentions(declared),
            "case {case:?}: the model's declaration order {declared:?} must not be listed, got {}",
            answer.render()
        );
        assert!(
            !answer.mentions(&format!("Value '{submitted}'")),
            "case {case:?}: the submitted value {submitted:?} must not reach the message, got {}",
            answer.render()
        );
    }
}
