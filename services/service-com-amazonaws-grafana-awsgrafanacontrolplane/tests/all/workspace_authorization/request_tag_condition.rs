// SPDX-License-Identifier: CC0-1.0

//! WHICH CONDITION KEYS this service's authorization gate answers for, driven end to end
//! over the real wire path.
//!
//! THE RULE UNDER TEST: a `Condition` clause is part of a statement's grant, so the tags a
//! request PASSES travel with the authorization decision under IAM's global tag families —
//! `aws:RequestTag/<key>` holding the value the request sends under one tag key, and the
//! multi-valued `aws:TagKeys` holding every key it names (AWS General Reference, *Global
//! condition context keys*). Because the gate DECLARES those families, a request that passes
//! no tag answers that it passes none rather than leaving the clause undecided — so a grant
//! narrowed to a tag is refused for an untagged request exactly as IAM refuses it, with HTTP
//! 403 `AccessDeniedException` naming the action and the resource.
//!
//! And applying tags at creation time performs this service's own TAGGING action on top of
//! the create, which AWS authorizes separately and ahead of it: a request whose tags no grant
//! of `grafana:TagResource` covers is refused naming THAT action, while one carrying no tag
//! performs no tagging action and is judged for the create alone.
//!
//! The tables span what the rule generalises over: how many tags the request passes (none,
//! the one the grant names, that one beside another, a different key entirely), whether the
//! value matches the clause, which family the clause is written over
//! (`aws:RequestTag/<key>`, `aws:TagKeys`), and which of the two actions the refusal is
//! about.

use serde_json::{json, Value};

use super::{
    assert_refusal, call_as, given_role_policy, given_session, router_with_identity, session_arn,
    workspace_count, workspaces_arn, Answer, SESSION_KEY_ID,
};

/// The tag key an account's attribution guardrail is written over, and the value it admits.
const TEAM_KEY: &str = "team";
const ADMITTED_TEAM: &str = "observability";

/// A value of the same key the guardrail does NOT admit.
const OTHER_TEAM: &str = "reporting";

/// Another tag key, for a request that passes a tag the guardrail says nothing about.
const OWNER_KEY: &str = "owner";

/// The create every row below sends, carrying `tags` when the row passes any.
///
/// Its `clientToken` is deliberately outside `ClientToken`'s own `@pattern`
/// (`^[!-~]{1,64}$` — `smithy_query(query="operation",operation="CreateWorkspace")`), so a
/// request IAM ADMITS is stopped by the service's own request validator instead of minting a
/// workspace: what each row is about is the authorization decision, and a row that passes it
/// must be shown to have passed it rather than to have been refused for some other reason.
fn create_with(tags: &[(&str, &str)]) -> Value {
    let mut request = json!({
        "accountAccessType": "CURRENT_ACCOUNT",
        "permissionType": "CUSTOMER_MANAGED",
        "authenticationProviders": ["AWS_SSO"],
        "workspaceRoleArn": "arn:aws:iam::000000000000:role/GrafanaFixture",
        "clientToken": "c".repeat(65),
    });
    if !tags.is_empty() {
        request["tags"] = Value::Object(
            tags.iter()
                .map(|(key, value)| ((*key).to_string(), Value::from(*value)))
                .collect(),
        );
    }
    request
}

/// The account's attribution guardrail: the create and the tagging action, on every
/// resource, admitted only for a request whose `team` tag carries the value the account
/// means its workspaces to be attributed to.
fn guardrail() -> Value {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Action": ["grafana:CreateWorkspace", "grafana:TagResource"],
            "Resource": "*",
            "Condition": {
                "StringEquals": { format!("aws:RequestTag/{TEAM_KEY}"): ADMITTED_TEAM }
            }
        }]
    })
}

/// The same two actions, admitted only for a request that names NO tag key beyond `team`:
/// the other family the tags a request passes answer for.
fn only_the_team_key() -> Value {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Action": ["grafana:CreateWorkspace", "grafana:TagResource"],
            "Resource": "*",
            "Condition": {
                "ForAllValues:StringEquals": { "aws:TagKeys": [TEAM_KEY] }
            }
        }]
    })
}

/// IAM's sentence for a request no identity-based policy allows: the principal, the action
/// and the resource the request addressed, spelled out here rather than imported.
fn denied(action: &str, resource: &str) -> String {
    format!(
        "User: {} is not authorized to perform: {action} on resource: {resource} because no \
         identity-based policy allows the {action} action",
        session_arn()
    )
}

/// What a row expects of the answer: the refusal naming one action, or that IAM admitted the
/// request and the SERVICE's own validator is what stopped it.
enum Expected {
    /// 403, naming `grafana:<action>` on the workspaces collection.
    RefusedOn(&'static str),
    /// IAM admitted it; the request validator refuses the body for its own reason.
    AdmittedByIam,
}

/// The service's own refusal of a request body it would not read: the unmodelled code and
/// the fixed sentence its request validator states, which is what a row that PASSES
/// authorization must reach.
const BAD_REQUEST: &str = "BadRequestException";
const INVALID_REQUEST_BODY: &str = "Invalid request body";

/// Assert the answer is what the row expects, and that nothing was minted either way: a
/// refused request creates nothing, and an admitted one is still stopped by the validator.
async fn assert_row(
    router: &smithy_server_runtime::MultiServiceRouter,
    case: &str,
    answer: &Answer,
    expected: &Expected,
) {
    match expected {
        Expected::RefusedOn(action) => {
            assert_refusal(case, answer, &denied(action, &workspaces_arn()));
        }
        Expected::AdmittedByIam => {
            assert_eq!(
                answer.status, 400,
                "case {case:?}: IAM must admit this request and the validator refuse it, got \
                 {} with {:?}",
                answer.status, answer.body
            );
            assert_eq!(
                answer.error_code(),
                BAD_REQUEST,
                "case {case:?}: expected the request validator's own code, got {:?}",
                answer.body
            );
            assert_eq!(
                answer.message(),
                INVALID_REQUEST_BODY,
                "case {case:?}: expected the request validator's own sentence, got {:?}",
                answer.message()
            );
        }
    }
    let held = workspace_count(router).await;
    assert_eq!(
        held, 0,
        "case {case:?}: no row of this suite may mint a workspace, the account holds {held}"
    );
}

/// One row of the first table: the case, the document in force, the tags the create passes,
/// and what the row expects of the answer.
type GuardrailRow = (&'static str, Value, Vec<(&'static str, &'static str)>, Expected);

/// One row of the second table: the case, the tags the create passes, and what the row
/// expects of the answer.
type TagOnCreateRow = (&'static str, Vec<(&'static str, &'static str)>, Expected);

/// THE RULE: a grant narrowed by the tags a request passes is decided on those tags, and a
/// request passing NONE is refused rather than admitted on an undecided clause.
#[tokio::test]
async fn a_grant_narrowed_by_the_request_tags_decides_a_create_on_the_tags_it_passes() {
    // (case, the document in force, the tags the create passes, what the row expects)
    let rows: Vec<GuardrailRow> = vec![
        (
            "no tag at all against a guardrail narrowed to one",
            guardrail(),
            vec![],
            Expected::RefusedOn("grafana:CreateWorkspace"),
        ),
        (
            "the tag the guardrail admits",
            guardrail(),
            vec![(TEAM_KEY, ADMITTED_TEAM)],
            Expected::AdmittedByIam,
        ),
        (
            "the tag the guardrail admits beside another the clause says nothing about",
            guardrail(),
            vec![(TEAM_KEY, ADMITTED_TEAM), (OWNER_KEY, "platform")],
            Expected::AdmittedByIam,
        ),
        (
            // The tagging action is judged first, so a wrongly tagged request is told about
            // THAT action rather than about the create it asked for.
            "the guardrail's own key carrying a value it does not admit",
            guardrail(),
            vec![(TEAM_KEY, OTHER_TEAM)],
            Expected::RefusedOn("grafana:TagResource"),
        ),
        (
            "another key entirely, which leaves the guardrail's own unanswered for",
            guardrail(),
            vec![(OWNER_KEY, "platform")],
            Expected::RefusedOn("grafana:TagResource"),
        ),
        (
            "only the tag key the grant admits",
            only_the_team_key(),
            vec![(TEAM_KEY, ADMITTED_TEAM)],
            Expected::AdmittedByIam,
        ),
        (
            "no tag key at all, which every key of an admitted set covers",
            only_the_team_key(),
            vec![],
            Expected::AdmittedByIam,
        ),
        (
            "a tag key outside the admitted set",
            only_the_team_key(),
            vec![(TEAM_KEY, ADMITTED_TEAM), (OWNER_KEY, "platform")],
            Expected::RefusedOn("grafana:TagResource"),
        ),
    ];

    for (case, document, tags, expected) in rows {
        // A fresh store, role and session per row: no row can pass on another's write.
        let (router, engine) = router_with_identity();
        given_session(&engine);
        given_role_policy(&engine, Some(&document));

        let answer = call_as(
            &router,
            SESSION_KEY_ID,
            "POST",
            "/workspaces",
            Some(create_with(&tags)),
        )
        .await;
        assert_row(&router, case, &answer, &expected).await;
    }
}

/// THE OTHER HALF: the two actions are judged separately, so a principal allowed the create
/// alone may create an UNTAGGED workspace and is refused the tagging action the moment its
/// request carries a tag.
#[tokio::test]
async fn a_create_that_carries_tags_also_authorizes_the_tagging_action() {
    let create_only = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Action": "grafana:CreateWorkspace",
            "Resource": "*"
        }]
    });

    // (case, the tags the create passes, what the row expects)
    let rows: Vec<TagOnCreateRow> = vec![
        (
            "no tag at all, which performs no tagging action",
            vec![],
            Expected::AdmittedByIam,
        ),
        (
            "one tag, which performs the tagging action the grant omits",
            vec![(TEAM_KEY, ADMITTED_TEAM)],
            Expected::RefusedOn("grafana:TagResource"),
        ),
        (
            "two tags, the same way",
            vec![(TEAM_KEY, ADMITTED_TEAM), (OWNER_KEY, "platform")],
            Expected::RefusedOn("grafana:TagResource"),
        ),
    ];

    for (case, tags, expected) in rows {
        let (router, engine) = router_with_identity();
        given_session(&engine);
        given_role_policy(&engine, Some(&create_only));

        let answer = call_as(
            &router,
            SESSION_KEY_ID,
            "POST",
            "/workspaces",
            Some(create_with(&tags)),
        )
        .await;
        assert_row(&router, case, &answer, &expected).await;
    }
}
