// SPDX-License-Identifier: CC0-1.0

//! The ORDER this service states the clauses of one refusal in, when a single member breaks
//! its `@pattern` AND one of its `@length` bounds at once.
//!
//! Every case drives the real wire path — an `http::Request` through
//! `MultiServiceRouter::dispatch`, so the `restJson1` protocol and the boundary constraint
//! validation both run — and asserts the whole `message` of the 400, not just its status.
//!
//! The rule under test, one rule about every member of every operation: where one member
//! breaks its `@pattern` and another of its requirements, the refusal states the EXPRESSION
//! clause first and the other requirement behind it, joined by `; ` inside the one
//! `<N> validation errors detected: ` envelope — the expression is the SHAPE of the value and
//! every other requirement is a bound on it, so a consumer reading the first clause as the
//! primary cause is told the format is wrong rather than the size. The members themselves
//! keep the order the validating walk found them in.
//!
//! ```text
//! 2 validation errors detected: Value '<value>' at '<path>' failed to satisfy constraint:
//! Member must satisfy regular expression pattern: <expression>; Value '<value>' at '<path>'
//! failed to satisfy constraint: Member must have length <less|greater> than or equal to
//! <bound>
//! ```
//!
//! The rows differ along everything the rule generalises over: the operation, the binding the
//! value arrived in (a path label, a body member), which bound the value broke (a minimum, a
//! maximum), the shape whose expression and bounds it broke, and how many members of one
//! request broke two requirements each.
//!
//! Sources for the constraints written by hand here: the model —
//! `smithy_query(query="operation", operation="GetDeployment,ResetCache,
//! AcceptForkPullRequestDeployment")` and `smithy_query(query="shape",
//! shape="DeploymentId,CommitSha,PullRequestNumber,CustomDomainName,NetworkConnectorName,
//! BranchName")`. Each expression is written WITHOUT the whole-value `^` / `$` pair, which is
//! the form a clause of this service quotes (`pattern_constraint_messages`).

use serde_json::{json, Value};

use crate::git_repository_file_read::Emulator;
// The expressions three of the shapes below declare, in the one place this crate's suites keep
// them, so the two suites cannot drift from the model independently: `CustomDomainName`
// (`@length` 4..64), `NetworkConnectorName` (`@length` 1..64) and `BranchName` (`@length`
// 1..128), each already written there without the whole-value `^` / `$` pair.
use crate::pattern_constraint_messages::{
    BRANCH_NAME_EXPRESSION, CUSTOM_DOMAIN_NAME_EXPRESSION, NETWORK_CONNECTOR_NAME_EXPRESSION,
};

/// `DeploymentId`: `@length` 10..10, `@pattern` `^[a-z0-9]{10}$`.
const DEPLOYMENT_ID_EXPRESSION: &str = "[a-z0-9]{10}";
/// `CommitSha`: `@length` 40..40, `@pattern` `^[0-9a-f]{40}$`.
const COMMIT_SHA_EXPRESSION: &str = "[0-9a-f]{40}";
/// `PullRequestNumber`: `@length` 1..16, `@pattern` `^[0-9]+$`.
const PULL_REQUEST_NUMBER_EXPRESSION: &str = "[0-9]+";

/// A commit sha matching `CommitSha` whole, for the rows whose offending member is another
/// one.
const VALID_COMMIT_SHA: &str = "0123456789abcdef0123456789abcdef01234567";

/// Which `@length` bound a value broke, and the clause phrase for it.
#[derive(Clone, Copy)]
enum Bound {
    /// Under the `@length` minimum.
    Minimum(usize),
    /// Past the `@length` maximum.
    Maximum(usize),
}

impl Bound {
    /// The requirement sentence a clause states for this bound.
    fn requirement(self) -> String {
        match self {
            Self::Minimum(bound) => {
                format!("Member must have length greater than or equal to {bound}")
            }
            Self::Maximum(bound) => format!("Member must have length less than or equal to {bound}"),
        }
    }
}

/// One case: a request carrying exactly one value that breaks both its member's `@pattern`
/// and one of that member's `@length` bounds.
struct Case {
    /// What the case is, for an assertion to name.
    case: &'static str,
    method: &'static str,
    path: String,
    body: Option<Value>,
    /// The value the request carried in the offending member.
    value: String,
    /// The member path both clauses name.
    at: &'static str,
    /// The expression the pattern clause quotes.
    expression: &'static str,
    /// The `@length` bound the value broke.
    bound: Bound,
}

/// One clause of a refusal: the value, the member path and the requirement.
fn clause(value: &str, at: &str, requirement: &str) -> String {
    format!("Value '{value}' at '{at}' failed to satisfy constraint: {requirement}")
}

/// The whole message AWS words for a member that broke its expression and one of its
/// bounds: the expression first, the bound behind it.
fn expected_message(case: &Case) -> String {
    let pattern = clause(
        &case.value,
        case.at,
        &format!("Member must satisfy regular expression pattern: {}", case.expression),
    );
    let length = clause(&case.value, case.at, &case.bound.requirement());
    format!("2 validation errors detected: {pattern}; {length}")
}

/// The body `ResetCache` carries around the one offending member, with every other member
/// satisfying its constraints.
fn reset_cache_body(deployment_id: &str) -> Value {
    json!({
        "AppName": "demo",
        "EnvironmentName": "production",
        "DeploymentId": deployment_id,
        "CacheTags": ["/index.html"],
    })
}

/// The body `AcceptForkPullRequestDeployment` carries, with every member but the ones named
/// satisfying its constraints.
fn fork_pr_body(commit_sha: &str, pull_request_number: &str) -> Value {
    json!({
        "EnvironmentName": "preview",
        "CommitSha": commit_sha,
        "PullRequestNumber": pull_request_number,
    })
}

/// Every operation, binding, bound and shape this suite drives.
fn cases() -> Vec<Case> {
    // 11 characters, one past `DeploymentId`'s maximum of 10, and not the fixed-width
    // expression either.
    let over_long_deployment_id = "zze9b86d8e9".to_string();
    // 41 hex characters, one past `CommitSha`'s maximum of 40.
    let over_long_commit_sha = format!("{VALID_COMMIT_SHA}8");
    // 65 characters carrying a `.`, one past `NetworkConnectorName`'s maximum of 64.
    let over_long_connector = format!("{}.{}", "c".repeat(32), "o".repeat(32));
    // 129 upper-case characters, one past `BranchName`'s maximum of 128.
    let over_long_branch = "A".repeat(129);
    vec![
        Case {
            case: "GetDeployment: a path label under its minimum and outside its expression",
            method: "GET",
            path: "/apps/demo/environments/production/deployments/A1B2C3".to_string(),
            body: None,
            value: "A1B2C3".to_string(),
            at: "deploymentId",
            expression: DEPLOYMENT_ID_EXPRESSION,
            bound: Bound::Minimum(10),
        },
        Case {
            case: "ResetCache: a body member past its maximum and outside its expression",
            method: "POST",
            path: "/runtime/reset-cache".to_string(),
            body: Some(reset_cache_body(&over_long_deployment_id)),
            value: over_long_deployment_id,
            at: "deploymentId",
            expression: DEPLOYMENT_ID_EXPRESSION,
            bound: Bound::Maximum(10),
        },
        Case {
            case: "AcceptForkPullRequestDeployment: a sha past its maximum",
            method: "POST",
            path: "/apps/demo/fork-pr-authorizations".to_string(),
            body: Some(fork_pr_body(&over_long_commit_sha, "42")),
            value: over_long_commit_sha,
            at: "commitSha",
            expression: COMMIT_SHA_EXPRESSION,
            bound: Bound::Maximum(40),
        },
        Case {
            case: "AcceptForkPullRequestDeployment: a sha under its minimum",
            method: "POST",
            path: "/apps/demo/fork-pr-authorizations".to_string(),
            body: Some(fork_pr_body("ABC", "42")),
            value: "ABC".to_string(),
            at: "commitSha",
            expression: COMMIT_SHA_EXPRESSION,
            bound: Bound::Minimum(40),
        },
        Case {
            case: "AcceptForkPullRequestDeployment: a pull request number past its maximum",
            method: "POST",
            path: "/apps/demo/fork-pr-authorizations".to_string(),
            body: Some(fork_pr_body(VALID_COMMIT_SHA, "abcdefghijklmnopq")),
            value: "abcdefghijklmnopq".to_string(),
            at: "pullRequestNumber",
            expression: PULL_REQUEST_NUMBER_EXPRESSION,
            bound: Bound::Maximum(16),
        },
        Case {
            case: "GetDomainAssociation: a domain under its minimum and outside its expression",
            method: "GET",
            path: "/apps/demo/domains/A.b".to_string(),
            body: None,
            value: "A.b".to_string(),
            at: "domainName",
            expression: CUSTOM_DOMAIN_NAME_EXPRESSION,
            bound: Bound::Minimum(4),
        },
        Case {
            case: "GetNetworkConnector: a name past its maximum and outside its expression",
            method: "GET",
            path: format!("/network-connectors/{over_long_connector}"),
            body: None,
            value: over_long_connector,
            at: "networkConnectorName",
            expression: NETWORK_CONNECTOR_NAME_EXPRESSION,
            bound: Bound::Maximum(64),
        },
        Case {
            case: "GetBranch: a branch name past its maximum and outside its expression",
            method: "GET",
            path: format!("/apps/demo/environments/production/branches/{over_long_branch}"),
            body: None,
            value: over_long_branch,
            at: "branchName",
            expression: BRANCH_NAME_EXPRESSION,
            bound: Bound::Maximum(128),
        },
    ]
}

/// RULE: a member that broke its `@pattern` and one of its `@length` bounds is refused with
/// the expression clause FIRST and the bound clause behind it.
///
/// Each row is asserted twice over the ONE answer it drove: as the whole message, and as the
/// invariant behind it — the offset of the expression clause is before the offset of the bound
/// clause, whichever bound was broken — so a wording change elsewhere in the clause cannot make
/// the order claim vacuous.
#[tokio::test]
async fn the_expression_clause_precedes_the_bound_clause_of_one_member() {
    let emulator = Emulator::new();
    for case in cases() {
        let reply = emulator
            .send_with(case.method, &case.path, case.body.as_ref())
            .await;
        let actual = reply.refused(case.case, 400, "ValidationException");
        assert_eq!(
            actual,
            expected_message(&case),
            "case {:?}: expected the expression clause first, got {actual:?}",
            case.case
        );
        let pattern_at = actual
            .find("Member must satisfy regular expression pattern: ")
            .unwrap_or_else(|| {
                panic!("case {:?}: expected an expression clause, got {actual:?}", case.case)
            });
        let bound_at = actual.find(&case.bound.requirement()).unwrap_or_else(|| {
            panic!("case {:?}: expected a bound clause, got {actual:?}", case.case)
        });
        assert!(
            pattern_at < bound_at,
            "case {:?}: expected the expression clause before the bound clause, got {actual:?}",
            case.case
        );
    }
}

/// RULE: the order is per MEMBER — a request breaking two requirements on EACH of two members
/// states both of one member's clauses expression-first, and does not interleave the members.
#[tokio::test]
async fn each_member_states_its_expression_before_its_bound() {
    let emulator = Emulator::new();
    let case = "AcceptForkPullRequestDeployment: two members, two requirements each";
    let reply = emulator
        .send_with(
            "POST",
            "/apps/demo/fork-pr-authorizations",
            Some(&fork_pr_body("ABC", "abcdefghijklmnopq")),
        )
        .await;
    let message = reply.refused(case, 400, "ValidationException");
    assert!(
        message.starts_with("4 validation errors detected: "),
        "case {case:?}: expected four clauses, got {message:?}"
    );
    let clauses: Vec<&str> = message
        .split_once(" validation errors detected: ")
        .unwrap_or_else(|| panic!("case {case:?}: expected the fleet envelope, got {message:?}"))
        .1
        .split("; ")
        .collect();
    for (member, expression, bound) in [
        ("commitSha", COMMIT_SHA_EXPRESSION, Bound::Minimum(40)),
        (
            "pullRequestNumber",
            PULL_REQUEST_NUMBER_EXPRESSION,
            Bound::Maximum(16),
        ),
    ] {
        let at = format!(" at '{member}' ");
        let positions: Vec<usize> = clauses
            .iter()
            .enumerate()
            .filter(|(_, text)| text.contains(&at))
            .map(|(position, _)| position)
            .collect();
        assert_eq!(
            positions.len(),
            2,
            "case {case:?}: expected two clauses about {member}, got {clauses:?}"
        );
        // The member's two clauses are adjacent: the members are not interleaved.
        assert_eq!(
            positions[1],
            positions[0] + 1,
            "case {case:?}: expected {member}'s clauses adjacent, got {clauses:?}"
        );
        assert!(
            clauses[positions[0]].ends_with(&format!(
                "Member must satisfy regular expression pattern: {expression}"
            )),
            "case {case:?}: expected {member}'s expression clause first, got {clauses:?}"
        );
        assert!(
            clauses[positions[1]].ends_with(&bound.requirement()),
            "case {case:?}: expected {member}'s bound clause second, got {clauses:?}"
        );
    }
}

/// RULE, at the boundary: a member breaking ONLY its expression is still one clause in the
/// singular envelope — the order rule moves clauses, it does not add or drop one.
#[tokio::test]
async fn one_broken_requirement_is_still_one_clause() {
    let emulator = Emulator::new();
    // 10 characters, so `DeploymentId`'s `@length` 10..10 holds; upper case, so only its
    // expression is broken.
    let case = "GetDeployment: a path label of the right length outside its expression";
    let reply = emulator
        .send_with(
            "GET",
            "/apps/demo/environments/production/deployments/A1B2C3D4E5",
            None,
        )
        .await;
    let actual = reply.refused(case, 400, "ValidationException");
    assert_eq!(
        actual,
        format!(
            "1 validation error detected: {}",
            clause(
                "A1B2C3D4E5",
                "deploymentId",
                &format!(
                    "Member must satisfy regular expression pattern: {DEPLOYMENT_ID_EXPRESSION}"
                ),
            )
        ),
        "case {case:?}: expected one clause, got {actual:?}"
    );
}
