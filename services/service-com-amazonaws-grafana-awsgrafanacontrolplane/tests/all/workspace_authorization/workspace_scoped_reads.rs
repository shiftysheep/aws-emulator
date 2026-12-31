// SPDX-License-Identifier: CC0-1.0

//! WHICH ACTIONS one call authorizes when it reads more than the resource its own name
//! addresses, driven end to end over the real wire path.
//!
//! THE RULE UNDER TEST: a read whose answer is computed from ANOTHER resource's record
//! authorizes the action that reads that record as well as its own. `ListVersions` naming a
//! `workspaceId` answers with the versions that workspace "can be upgraded to", computed from
//! the version the workspace persists, so it also authorizes
//! `grafana:DescribeWorkspace` on that workspace — and the decision is taken BEFORE the
//! record is resolved, from the ARN the request named, so a principal without that grant is
//! refused 403 rather than told whether the id names a workspace at all. A principal that
//! also holds the grant reaches the read's own answer: the catalogue for a workspace it
//! holds, and the modelled `ResourceNotFoundException` for an id that names none.
//!
//! The tables span what the rule generalises over: which grants the principal holds (the
//! read's own action alone, the extra action alone, both, and the whole service), and whether
//! the workspace the request names EXISTS — so the refusal is shown to come before the
//! existence check and not after it.
//!
//! Without that, the workspace-scoped form of this read is an unauthorized existence oracle:
//! a 404 for an id that names nothing and a 200 for one that does tells a principal with no
//! read grant which workspace ids the account holds.

use serde_json::{json, Value};

use super::{
    assert_refusal, call_as, given_role_policy, given_session, given_workspace,
    router_with_identity, session_arn, workspace_arn, ACCOUNT_KEY_ID, SESSION_KEY_ID,
};

/// A well-formed `WorkspaceId` nothing ever minted: it satisfies the member's own
/// `@pattern` (`^g-[0-9a-f]{10}$`), so the request walk admits it and only the handler could
/// find that it names no workspace.
const UNMINTED_WORKSPACE_ID: &str = "g-0123456789";

/// The read under test, and the action it authorizes on top of its own.
const READ_ACTION: &str = "grafana:ListVersions";
const EXTRA_ACTION: &str = "grafana:DescribeWorkspace";

/// IAM's sentence for a request no identity-based policy allows, spelled out here rather
/// than imported.
fn denied(action: &str, resource: &str) -> String {
    format!(
        "User: {} is not authorized to perform: {action} on resource: {resource} because no \
         identity-based policy allows the {action} action",
        session_arn()
    )
}

/// A policy allowing `actions` on every resource.
fn allow(actions: Value) -> Value {
    json!({
        "Version": "2012-10-17",
        "Statement": [{ "Effect": "Allow", "Action": actions, "Resource": "*" }]
    })
}

/// What a row expects: the refusal naming one action, or that both grants are in force and
/// the read reaches its own answer.
enum Expected {
    /// 403, naming the action the row's policy does not grant.
    RefusedOn(&'static str),
    /// Both grants are in force, so the read answers for itself.
    Served,
}

/// THE RULE: `ListVersions` naming a workspace authorizes `grafana:DescribeWorkspace` on
/// that workspace as well as its own action, before the record is resolved.
#[tokio::test]
async fn a_workspace_scoped_version_read_also_authorizes_the_workspace_read() {
    // (case, the document in force, what the row expects)
    let rows: Vec<(&str, Option<Value>, Expected)> = vec![
        ("no policy at all", None, Expected::RefusedOn(READ_ACTION)),
        (
            "the read's own action alone",
            Some(allow(json!(READ_ACTION))),
            Expected::RefusedOn(EXTRA_ACTION),
        ),
        (
            "the extra action alone",
            Some(allow(json!(EXTRA_ACTION))),
            Expected::RefusedOn(READ_ACTION),
        ),
        (
            "both actions",
            Some(allow(json!([READ_ACTION, EXTRA_ACTION]))),
            Expected::Served,
        ),
        (
            "every action of this service",
            Some(allow(json!("grafana:*"))),
            Expected::Served,
        ),
    ];

    for (case, document, expected) in rows {
        // The workspace the row reads, and an id nothing minted: whether the record EXISTS
        // must not change which refusal the principal meets.
        let (router, engine) = router_with_identity();
        given_session(&engine);
        let held = given_workspace(&router, &engine).await;
        given_role_policy(&engine, document.as_ref());

        for (which, id, found) in [
            ("a workspace the account holds", held.clone(), true),
            (
                "an id nothing ever minted",
                UNMINTED_WORKSPACE_ID.to_string(),
                false,
            ),
        ] {
            let case = format!("{case} reading {which}");
            let answer = call_as(
                &router,
                SESSION_KEY_ID,
                "GET",
                &format!("/versions?workspace-id={id}"),
                None,
            )
            .await;
            match expected {
                Expected::RefusedOn(action) => {
                    assert_refusal(&case, &answer, &denied(action, &workspace_arn(&id)));
                }
                Expected::Served if found => {
                    assert_eq!(
                        answer.status, 200,
                        "case {case:?}: a principal holding both grants must reach the read's \
                         own answer, got {} with {:?}",
                        answer.status, answer.body
                    );
                }
                Expected::Served => {
                    assert_eq!(
                        (answer.status, answer.error_code()),
                        (404, "ResourceNotFoundException"),
                        "case {case:?}: a principal holding both grants must reach the read's \
                         own not-found answer, got {} with {:?}",
                        answer.status,
                        answer.body
                    );
                }
            }
        }
    }
}

/// THE OTHER HALF: the read that names NO workspace reads no workspace record, so it
/// authorizes its own action alone — a principal allowed only `grafana:ListVersions` gets the
/// whole catalogue.
#[tokio::test]
async fn an_unscoped_version_read_authorizes_its_own_action_alone() {
    let (router, engine) = router_with_identity();
    given_session(&engine);
    given_role_policy(&engine, Some(&allow(json!(READ_ACTION))));

    let answer = call_as(&router, SESSION_KEY_ID, "GET", "/versions", None).await;
    assert_eq!(
        answer.status, 200,
        "a read that names no workspace must be served on its own action alone, got {} with \
         {:?}",
        answer.status, answer.body
    );
    let published = answer.body["grafanaVersions"]
        .as_array()
        .map(Vec::len)
        .unwrap_or_default();
    assert!(
        published > 0,
        "the catalogue must be answered, got {:?}",
        answer.body
    );

    // And the account's own credential, which this gate does not bound, reads the same
    // catalogue — so the row above turns on the grant and not on the catalogue being empty.
    let ambient = call_as(&router, ACCOUNT_KEY_ID, "GET", "/versions", None).await;
    assert_eq!(
        ambient.body["grafanaVersions"], answer.body["grafanaVersions"],
        "the catalogue must not depend on who asked, got {:?}",
        ambient.body
    );
}
