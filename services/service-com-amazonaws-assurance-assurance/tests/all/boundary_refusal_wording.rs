// SPDX-License-Identifier: CC0-1.0

//! How this service words a request its own request boundary refused, end to end over its own
//! `rpcv2Cbor` wire.
//!
//! Every case drives the real request path (`MultiServiceRouter::dispatch` over this service
//! mounted on one shared engine, through the harness this crate's suites share), so the
//! refusal a case asserts is the one a client sees: its status, its error class and the whole
//! message it carries.
//!
//! The rules these cases pin:
//!
//! * a clause names the member and what it had to satisfy and states NO value the caller
//!   submitted, whatever constraint class it broke;
//! * a `@pattern` requirement quotes the expression without the `^`…`$` pair the model wraps
//!   around it;
//! * the clauses of ONE member state that member's expression before every bound on the same
//!   value, joined in one counted envelope;
//! * a member whose model publishes only the open ARN placeholder is held to — and its clause
//!   quotes — the expression this service applies to an ARN, so a value the placeholder admits
//!   and that expression does not is refused at the boundary rather than carried past it.
//!
//! Several of the operations driven here are still scaffolded: a modelled constraint is
//! checked at the request BOUNDARY, ahead of any handler, so a refused request of a scaffolded
//! operation is this refusal and never its 501.

use aws_smithy_schema::serde::{SerdeError, SerializableStruct, ShapeSerializer};
use service_com_amazonaws_assurance_assurance::ops::types::{
    CreateEnvironmentInput, DeleteInvitationInput, GetInvitationInput,
    GetResourceActivitiesQueryResultsInput, ListTagsForResourceInput, RevokePermissionSetInput,
    StartResourceActivitiesQueryInput, CREATE_ENVIRONMENT_INPUT_SCHEMA,
    DELETE_INVITATION_INPUT_SCHEMA, GET_INVITATION_INPUT_SCHEMA,
    GET_RESOURCE_ACTIVITIES_QUERY_RESULTS_INPUT_SCHEMA, LIST_TAGS_FOR_RESOURCE_INPUT_SCHEMA,
    REVOKE_PERMISSION_SET_INPUT_SCHEMA, START_RESOURCE_ACTIVITIES_QUERY_INPUT_SCHEMA,
};

use crate::environment_and_project_lifecycle::{assert_failure, Answer, Assurance};

/// The error class every constraint refusal of this service carries, at HTTP 400 — the
/// `@httpError` the model declares on `ValidationException`
/// (`smithy_query(query="operation",operation="DeleteInvitation")`: `errorKind` `client`).
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The status that class carries.
const VALIDATION_STATUS: u16 = 400;

/// The status a scaffolded operation answers a request nothing refused with, which is what a
/// request the boundary ADMITS reaches here.
const NOT_IMPLEMENTED_STATUS: u16 = 501;

/// An environment reference inside the form `EnvironmentArn` declares — the bare-id branch of
/// its expression (`smithy_query(query="shape",shape="EnvironmentArn")`) — so no case is
/// refused for a member it is not about.
const AN_ENVIRONMENT: &str = "env-reference";

/// A project name inside the form `ProjectName` declares, for the same reason.
const A_PROJECT: &str = "payments-governance";

/// An ARN inside the expression this service applies to an ARN-typed member.
const AN_ARN: &str = "arn:aws:bedrock-agentcore:eu-west-1:123456789012:runtime/agent-1";

/// The expression this service publishes for an ARN-typed member, whose model declares only
/// the open `^arn:.+$` placeholder — the text its recorded refusals quote.
const PUBLISHED_ARN_EXPRESSION: &str = r"arn:[^\s#\u0000-\u001F\u007F-\u00A0\u2028\u2029]+";

/// The whole message of a refusal carrying ONE clause about `member`.
fn one_clause(member: &str, requirement: &str) -> String {
    format!(
        "1 validation error detected: Value at '{member}' failed to satisfy constraint: \
         {requirement}"
    )
}

/// The requirement sentence a clause states for the expression `pattern`.
fn expression(pattern: &str) -> String {
    format!("Member must satisfy regular expression pattern: {pattern}")
}

/// Assert `answer` is the constraint refusal carrying exactly `message`, and that nothing of
/// `submitted` — the value the caller sent — reached it.
fn assert_refusal(case: &str, answer: &Answer, message: &str, submitted: &str) {
    assert_failure(case, answer, VALIDATION_STATUS, VALIDATION_EXCEPTION, message);
    assert!(
        !answer.mentions(submitted),
        "case {case:?}: the submitted value {submitted:?} must not reach the message, got {}",
        answer.render()
    );
}

/// A `DeleteInvitation` request stating its environment and NOTHING else — the body a caller
/// that omits a `@required` member sends, which the generated input shape (whose required
/// members are not optional) cannot express.
///
/// The member is the model's own, taken off the generated input schema rather than written out
/// here, so this body cannot name a member the model does not declare.
struct OnlyTheEnvironment(&'static str);

impl SerializableStruct for OnlyTheEnvironment {
    fn serialize_members(&self, serializer: &mut dyn ShapeSerializer) -> Result<(), SerdeError> {
        let member = DELETE_INVITATION_INPUT_SCHEMA
            .members()
            .iter()
            .find(|member| member.member_name() == Some("environmentArn"))
            .expect("the model declares environmentArn on DeleteInvitationInput");
        serializer.write_string(member, self.0)
    }
}

/// RULE: a member the request never carried is named with what it had to satisfy and no value
/// half at all — neither a submitted value, since none was sent, nor a `null` in its place.
#[tokio::test]
async fn a_member_the_request_never_carried_is_named_with_no_value() {
    let emulator = Assurance::new();
    let answered = emulator
        .call(
            "DeleteInvitation",
            DELETE_INVITATION_INPUT_SCHEMA,
            &OnlyTheEnvironment(AN_ENVIRONMENT),
        )
        .await;
    let case = "a required account id the request omits";
    assert_failure(
        case,
        &answered,
        VALIDATION_STATUS,
        VALIDATION_EXCEPTION,
        &one_clause("inviteeAccountId", "Member must not be null"),
    );
    assert!(
        !answered.mentions("Value null"),
        "case {case:?}: no value half is stated for a member the request never carried, got {}",
        answered.render()
    );
}

/// RULE: a `@pattern` clause names the member, quotes the expression without the pair the
/// model wraps around it, and states no submitted value.
///
/// The rows span what the rule generalises over: which operation and member carried the
/// value, and which shape of expression the member declares — a counted digit class, a
/// character class, a first-character-then-rest pair, a lower-case prefix form, and the open
/// ARN placeholder this service publishes another expression for.
#[tokio::test]
async fn a_pattern_clause_quotes_the_published_expression_and_no_value() {
    let emulator = Assurance::new();

    // (case, the answer, the value the caller submitted, the whole message)
    let answers: Vec<(&str, Answer, &str, String)> = vec![
        (
            "a twelve-digit account id that is not digits",
            emulator
                .call(
                    "DeleteInvitation",
                    DELETE_INVITATION_INPUT_SCHEMA,
                    &DeleteInvitationInput {
                        environment_arn: AN_ENVIRONMENT.to_string(),
                        invitee_account_id: "abcdefghijkl".to_string(),
                    },
                )
                .await,
            "abcdefghijkl",
            one_clause("inviteeAccountId", &expression("[0-9]{12}")),
        ),
        (
            "an environment name carrying a space",
            emulator
                .call(
                    "CreateEnvironment",
                    CREATE_ENVIRONMENT_INPUT_SCHEMA,
                    &CreateEnvironmentInput {
                        environment_name: "a name with spaces".to_string(),
                        ..Default::default()
                    },
                )
                .await,
            "a name with spaces",
            one_clause("environmentName", &expression("[a-zA-Z0-9._-]+")),
        ),
        (
            "a domain prefix carrying upper case",
            emulator
                .call(
                    "CreateEnvironment",
                    CREATE_ENVIRONMENT_INPUT_SCHEMA,
                    &CreateEnvironmentInput {
                        environment_name: "domain-prefix-form".to_string(),
                        domain_prefix: Some("Payments-Portal".to_string()),
                        ..Default::default()
                    },
                )
                .await,
            "Payments-Portal",
            one_clause(
                "domainPrefix",
                &expression("[a-z][a-z0-9-]{1,62}[a-z0-9]"),
            ),
        ),
        (
            "a query id carrying a dot",
            emulator
                .call(
                    "GetResourceActivitiesQueryResults",
                    GET_RESOURCE_ACTIVITIES_QUERY_RESULTS_INPUT_SCHEMA,
                    &GetResourceActivitiesQueryResultsInput {
                        environment_arn: AN_ENVIRONMENT.to_string(),
                        project: A_PROJECT.to_string(),
                        query_id: "query.id".to_string(),
                        ..Default::default()
                    },
                )
                .await,
            "query.id",
            one_clause("queryId", &expression("[A-Za-z0-9_-]+")),
        ),
        (
            "an assignment id opening with a hyphen",
            emulator
                .call(
                    "RevokePermissionSet",
                    REVOKE_PERMISSION_SET_INPUT_SCHEMA,
                    &RevokePermissionSetInput {
                        environment_arn: AN_ENVIRONMENT.to_string(),
                        assignment_id: "-leading-hyphen".to_string(),
                    },
                )
                .await,
            "-leading-hyphen",
            one_clause(
                "assignmentId",
                &expression(r"[a-zA-Z0-9][a-zA-Z0-9\-_:/.]*"),
            ),
        ),
        (
            "an actor that is not an ARN at all",
            emulator
                .call(
                    "StartResourceActivitiesQuery",
                    START_RESOURCE_ACTIVITIES_QUERY_INPUT_SCHEMA,
                    &StartResourceActivitiesQueryInput {
                        environment_arn: AN_ENVIRONMENT.to_string(),
                        project: A_PROJECT.to_string(),
                        actor_arn: "role/not-an-arn".to_string(),
                        ..Default::default()
                    },
                )
                .await,
            "role/not-an-arn",
            one_clause("actorArn", &expression(PUBLISHED_ARN_EXPRESSION)),
        ),
    ];

    for (case, answer, submitted, message) in answers {
        assert_refusal(case, &answer, &message, submitted);
        assert!(
            !answer.mentions("pattern: ^"),
            "case {case:?}: the model's anchored text must not reach the message, got {}",
            answer.render()
        );
    }
}

/// RULE: a clause about a bound names the member and the bound and states no submitted value
/// either, and the clauses of ONE member state its expression before every bound on the same
/// value, joined in one counted envelope.
///
/// The rows span what the rule generalises over: how many constraints one value breaks, and
/// which bound it broke — each published `@length` bound of a member, and the pair a value
/// breaks together with the expression.
#[tokio::test]
async fn the_clauses_of_one_member_state_its_expression_before_its_bounds() {
    let emulator = Assurance::new();
    // One character past `EnvironmentName`'s published maximum of 128, inside its expression,
    // so the ceiling is the only constraint the value breaks.
    let too_long = "e".repeat(129);
    // One character under `InviteeAccountId`'s published minimum of 12, which its expression
    // (exactly twelve digits) therefore also refuses.
    let too_short = "12345678901";

    // (case, the answer, the value the caller submitted, the whole message)
    let answers: Vec<(&str, Answer, &str, String)> = vec![
        (
            "a name one character past its published maximum",
            emulator
                .call(
                    "CreateEnvironment",
                    CREATE_ENVIRONMENT_INPUT_SCHEMA,
                    &CreateEnvironmentInput {
                        environment_name: too_long.clone(),
                        ..Default::default()
                    },
                )
                .await,
            too_long.as_str(),
            one_clause(
                "environmentName",
                "Member must have length less than or equal to 128",
            ),
        ),
        (
            "an account id one character under its published minimum",
            emulator
                .call(
                    "GetInvitation",
                    GET_INVITATION_INPUT_SCHEMA,
                    &GetInvitationInput {
                        environment_arn: AN_ENVIRONMENT.to_string(),
                        invitee_account_id: Some(too_short.to_string()),
                    },
                )
                .await,
            too_short,
            format!(
                "2 validation errors detected: Value at 'inviteeAccountId' failed to satisfy \
                 constraint: {}; Value at 'inviteeAccountId' failed to satisfy constraint: \
                 Member must have length greater than or equal to 12",
                expression("[0-9]{12}")
            ),
        ),
    ];

    for (case, answer, submitted, message) in answers {
        assert_refusal(case, &answer, &message, submitted);
    }
}

/// RULE: a member whose model publishes only the open ARN placeholder is held to the
/// expression this service applies to an ARN — a value the placeholder admits and that
/// expression does not is refused at the boundary, in the same clause, rather than carried
/// past it — while a value that expression admits is served.
///
/// The rows span what the rule generalises over: which operation and member carried the ARN,
/// and which of the character classes the expression excludes the value carried.
#[tokio::test]
async fn an_arn_is_held_to_the_expression_this_service_publishes_for_one() {
    let emulator = Assurance::new();

    // (case, the answer, the value the caller submitted, the member the clause names)
    let answers: Vec<(&str, Answer, String, &str)> = vec![
        (
            "an actor ARN carrying a space",
            emulator
                .call(
                    "StartResourceActivitiesQuery",
                    START_RESOURCE_ACTIVITIES_QUERY_INPUT_SCHEMA,
                    &StartResourceActivitiesQueryInput {
                        environment_arn: AN_ENVIRONMENT.to_string(),
                        project: A_PROJECT.to_string(),
                        actor_arn: format!("{AN_ARN} 1"),
                        ..Default::default()
                    },
                )
                .await,
            format!("{AN_ARN} 1"),
            "actorArn",
        ),
        (
            "a resource ARN carrying a fragment separator",
            emulator
                .call(
                    "ListTagsForResource",
                    LIST_TAGS_FOR_RESOURCE_INPUT_SCHEMA,
                    &ListTagsForResourceInput {
                        resource_arn: format!("{AN_ARN}#1"),
                    },
                )
                .await,
            format!("{AN_ARN}#1"),
            "resourceArn",
        ),
        (
            "a resource ARN carrying a line feed",
            emulator
                .call(
                    "ListTagsForResource",
                    LIST_TAGS_FOR_RESOURCE_INPUT_SCHEMA,
                    &ListTagsForResourceInput {
                        resource_arn: format!("{AN_ARN}\n"),
                    },
                )
                .await,
            format!("{AN_ARN}\n"),
            "resourceArn",
        ),
    ];

    for (case, answer, submitted, member) in answers {
        assert_refusal(
            case,
            &answer,
            &one_clause(member, &expression(PUBLISHED_ARN_EXPRESSION)),
            &submitted,
        );
    }

    // And a value that expression ADMITS is not refused: it reaches the operation behind the
    // front, which is still scaffolded and answers for itself.
    for (case, answered) in [
        (
            "an actor ARN the expression admits",
            emulator
                .call(
                    "StartResourceActivitiesQuery",
                    START_RESOURCE_ACTIVITIES_QUERY_INPUT_SCHEMA,
                    &StartResourceActivitiesQueryInput {
                        environment_arn: AN_ENVIRONMENT.to_string(),
                        project: A_PROJECT.to_string(),
                        actor_arn: AN_ARN.to_string(),
                        ..Default::default()
                    },
                )
                .await,
        ),
        (
            "a resource ARN the expression admits",
            emulator
                .call(
                    "ListTagsForResource",
                    LIST_TAGS_FOR_RESOURCE_INPUT_SCHEMA,
                    &ListTagsForResourceInput {
                        resource_arn: AN_ARN.to_string(),
                    },
                )
                .await,
        ),
    ] {
        assert_eq!(
            answered.status,
            NOT_IMPLEMENTED_STATUS,
            "case {case:?}: expected the request to reach the operation behind the front, got \
             {} with body {}",
            answered.status,
            answered.render()
        );
    }
}
