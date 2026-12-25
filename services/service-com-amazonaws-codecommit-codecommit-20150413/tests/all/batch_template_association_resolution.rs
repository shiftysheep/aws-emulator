// SPDX-License-Identifier: CC0-1.0

//! WHEN the two approval-rule-template batch operations resolve the template, over the
//! wire: `BatchAssociateApprovalRuleTemplateWithRepositories` and
//! `BatchDisassociateApprovalRuleTemplateFromRepositories`, driven as awsJson1_1
//! requests through the router that serves the real emulator (the wire harness comes
//! from the sibling `repository_lifecycle` suite rather than a second copy).
//!
//! The rule under test: a batch operation resolves each repository name on its own and
//! reports the ones it cannot resolve as per-item `errors` entries of a 200 — the
//! partial-success contract its `@required` names-plus-errors output states
//! (`smithy_query(query="operation",operation="BatchAssociateApprovalRuleTemplateWithRepositories")`)
//! — so the OTHER side of the association, the template, is a precondition only of the
//! names that resolved: a call no name of which names a repository can write no
//! association at all, and answers with its per-item failures rather than failing
//! outright on a template it never needed. Where a name does resolve, a template the
//! service holds none of refuses the whole call and writes nothing.
//!
//! The table spans what that rule generalises over rather than one recorded request:
//! whether the template is held, how many names the request carries and in which order,
//! whether each of them resolves, a repeated name, and the empty array `repositoryNames`
//! documents ("The array itself can be empty"). Both operations are asked every row,
//! because the two share one contract.

use serde_json::{json, Value};

use crate::harness::error_with_message;
use crate::repository_lifecycle::{emulator, ok};

/// The status `ApprovalRuleTemplateDoesNotExistException` models (`errorKind: client`,
/// `httpError: 400`, defaulted).
const CLIENT_ERROR_STATUS: u16 = 400;

/// The schema version of an approval rule template document and the only statement
/// type its schema defines, as the CodeCommit User Guide documents them.
const TEMPLATE_VERSION: &str = "2018-11-08";
const STATEMENT_TYPE: &str = "Approvers";

/// The template the account holds, and a name it holds none under.
const HELD_TEMPLATE: &str = "batch-resolution-template";
const ABSENT_TEMPLATE: &str = "no-such-template";

/// The repositories the account holds, and names it holds none under.
const HELD_ONE: &str = "batch-resolution-one";
const HELD_TWO: &str = "batch-resolution-two";
const ABSENT_ONE: &str = "batch-resolution-absent";
const ABSENT_TWO: &str = "batch-resolution-absent-too";

/// What the call answers.
enum Expect {
    /// HTTP 200 carrying these names (associated or disassociated) and one `errors`
    /// entry per name here, in this order.
    Served {
        names: Vec<&'static str>,
        errors: Vec<&'static str>,
    },
    /// HTTP 400 `ApprovalRuleTemplateDoesNotExistException`, with nothing written.
    Refused,
}

struct Row {
    case: &'static str,
    /// Does the request name the template the account holds?
    template_held: bool,
    names: Vec<&'static str>,
    expect: Expect,
}

fn minimal_content() -> String {
    json!({
        "Version": TEMPLATE_VERSION,
        "Statements": [{ "Type": STATEMENT_TYPE, "NumberOfApprovalsNeeded": 1 }],
    })
    .to_string()
}

/// An emulator holding the template and the two repositories, with the template
/// already associated with both when `associated` — the state a disassociation has
/// something to release in.
async fn seeded(associated: bool) -> smithy_server_runtime::MultiServiceRouter {
    let router = emulator();
    ok(
        &router,
        "CreateApprovalRuleTemplate",
        &json!({
            "approvalRuleTemplateName": HELD_TEMPLATE,
            "approvalRuleTemplateContent": minimal_content(),
        }),
    )
    .await;
    for name in [HELD_ONE, HELD_TWO] {
        ok(
            &router,
            "CreateRepository",
            &json!({ "repositoryName": name }),
        )
        .await;
        if associated {
            ok(
                &router,
                "AssociateApprovalRuleTemplateWithRepository",
                &json!({
                    "approvalRuleTemplateName": HELD_TEMPLATE,
                    "repositoryName": name,
                }),
            )
            .await;
        }
    }
    router
}

/// The templates a repository is associated with, as the service reports them.
async fn templates_of(
    router: &smithy_server_runtime::MultiServiceRouter,
    repository: &str,
) -> Vec<String> {
    let payload = ok(
        router,
        "ListAssociatedApprovalRuleTemplatesForRepository",
        &json!({ "repositoryName": repository }),
    )
    .await;
    payload
        .get("approvalRuleTemplateNames")
        .and_then(Value::as_array)
        .map(|names| {
            names
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a held template and two names that resolve",
            template_held: true,
            names: vec![HELD_ONE, HELD_TWO],
            expect: Expect::Served {
                names: vec![HELD_ONE, HELD_TWO],
                errors: vec![],
            },
        },
        Row {
            case: "a held template, one name that resolves and one that does not",
            template_held: true,
            names: vec![ABSENT_ONE, HELD_TWO],
            expect: Expect::Served {
                names: vec![HELD_TWO],
                errors: vec![ABSENT_ONE],
            },
        },
        Row {
            case: "a template the account holds none of, and one name that resolves to nothing",
            template_held: false,
            names: vec![ABSENT_ONE],
            expect: Expect::Served {
                names: vec![],
                errors: vec![ABSENT_ONE],
            },
        },
        Row {
            case: "a template the account holds none of, and two names that resolve to nothing",
            template_held: false,
            names: vec![ABSENT_TWO, ABSENT_ONE],
            expect: Expect::Served {
                names: vec![],
                errors: vec![ABSENT_TWO, ABSENT_ONE],
            },
        },
        Row {
            case: "a template the account holds none of, and the same absent name twice",
            template_held: false,
            names: vec![ABSENT_ONE, ABSENT_ONE],
            expect: Expect::Served {
                names: vec![],
                errors: vec![ABSENT_ONE],
            },
        },
        Row {
            case: "a template the account holds none of, and no name at all",
            template_held: false,
            names: vec![],
            expect: Expect::Served {
                names: vec![],
                errors: vec![],
            },
        },
        Row {
            case: "a template the account holds none of, and a name that does resolve",
            template_held: false,
            names: vec![HELD_ONE],
            expect: Expect::Refused,
        },
        Row {
            case: "a template the account holds none of, with one name resolving among absent ones",
            template_held: false,
            names: vec![ABSENT_ONE, HELD_TWO, ABSENT_TWO],
            expect: Expect::Refused,
        },
    ]
}

/// The one message a per-item repository failure carries, built from the request's own
/// name — the sentence CodeCommit words that cause with.
fn absent_repository_message(name: &str) -> String {
    format!("No repository with the name {name} was found. Please specify a valid repository name")
}

/// Drive one row against one of the two operations. `names_member` is the output
/// member that operation reports the names it acted on in, and `associated` says
/// whether the fixture starts with the template already associated.
async fn check(row: &Row, operation: &str, names_member: &str, associated: bool) {
    let case = format!("{} [{operation}]", row.case);
    let router = seeded(associated).await;
    let template = if row.template_held {
        HELD_TEMPLATE
    } else {
        ABSENT_TEMPLATE
    };
    let body = json!({
        "approvalRuleTemplateName": template,
        "repositoryNames": row.names,
    });

    match &row.expect {
        Expect::Served { names, errors } => {
            let payload = ok(&router, operation, &body).await;
            let reported: Vec<&str> = payload
                .get(names_member)
                .and_then(Value::as_array)
                .unwrap_or_else(|| panic!("case {case:?}: expected a {names_member} in {payload}"))
                .iter()
                .filter_map(Value::as_str)
                .collect();
            assert_eq!(
                reported, *names,
                "case {case:?}: expected {names:?} in {names_member}, got {payload}"
            );
            let entries = payload
                .get("errors")
                .and_then(Value::as_array)
                .unwrap_or_else(|| panic!("case {case:?}: expected an errors list in {payload}"))
                .clone();
            assert_eq!(
                entries.len(),
                errors.len(),
                "case {case:?}: expected {} per-item error(s), got {payload}",
                errors.len()
            );
            for (entry, name) in entries.iter().zip(errors) {
                assert_eq!(
                    entry.get("repositoryName").and_then(Value::as_str),
                    Some(*name),
                    "case {case:?}: the entry names the failing repository, got {entry}"
                );
                assert_eq!(
                    entry.get("errorCode").and_then(Value::as_str),
                    Some("RepositoryDoesNotExistException"),
                    "case {case:?}: the entry's cause, got {entry}"
                );
                assert_eq!(
                    entry.get("errorMessage").and_then(Value::as_str),
                    Some(absent_repository_message(name).as_str()),
                    "case {case:?}: the entry's message names that repository, got {entry}"
                );
            }
        }
        Expect::Refused => {
            // The held repositories' associations before the call, which a refusal
            // must leave exactly as they are.
            let mut before = Vec::new();
            for name in [HELD_ONE, HELD_TWO] {
                before.push(templates_of(&router, name).await);
            }
            let (code, message) =
                error_with_message(&router, operation, &body, CLIENT_ERROR_STATUS).await;
            assert_eq!(
                code, "ApprovalRuleTemplateDoesNotExistException",
                "case {case:?}: expected ApprovalRuleTemplateDoesNotExistException, got {code} \
                 saying {message:?}"
            );
            for (name, held) in [HELD_ONE, HELD_TWO].into_iter().zip(before) {
                let after = templates_of(&router, name).await;
                assert_eq!(
                    after, held,
                    "case {case:?}: a refused call writes nothing, {name:?} now holds {after:?}"
                );
            }
        }
    }
}

#[tokio::test]
async fn an_association_resolves_every_name_before_it_needs_the_template() {
    for row in rows() {
        check(
            &row,
            "BatchAssociateApprovalRuleTemplateWithRepositories",
            "associatedRepositoryNames",
            false,
        )
        .await;
    }
}

#[tokio::test]
async fn a_disassociation_resolves_every_name_before_it_needs_the_template() {
    for row in rows() {
        check(
            &row,
            "BatchDisassociateApprovalRuleTemplateFromRepositories",
            "disassociatedRepositoryNames",
            true,
        )
        .await;
    }
}
