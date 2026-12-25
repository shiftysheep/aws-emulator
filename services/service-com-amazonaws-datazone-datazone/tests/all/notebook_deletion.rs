// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for `DeleteNotebook`.
//!
//! Every case drives the service the way a client does — a real `restJson1` request through
//! the router — and uses only the responses as evidence, so a handler that answered from a
//! hardcoded value instead of from the store fails here.
//!
//! The rules under test, each asserted over a TABLE of inputs rather than one request:
//!
//! 1. A delete TAKES the stored notebook of the domain in the request path: afterwards
//!    `GetNotebook` misses it, `ListNotebooks` no longer reports it, and the
//!    `@idempotencyToken` the create carried no longer stands for anything — whatever the
//!    create and any later update put on the record.
//! 2. The operation is `@idempotent` and models no `ResourceNotFoundException` (smithy_query
//!    operation="DeleteNotebook"), so every call whose END STATE already holds — a repeat of
//!    the delete, an identifier this domain holds no notebook under — answers the same 200
//!    with no members, and writes nothing.
//! 3. A delete is scoped to the domain in the request path, so a notebook of another domain
//!    is not reachable through this one, while an identifier this account holds no domain
//!    under at all is DENIED before any lookup.

use crate::harness::{park_domain_unavailable, Emulator};
use serde_json::{json, Map, Value};

/// The `ResourceNotFoundException` message `GetNotebook` answers for a notebook this service
/// cannot find: the KIND alone, never the caller's identifier
/// (`crate::state::ResourceKind::Notebook`).
const NOTEBOOK_NOT_FOUND: &str = "Notebook not found";

/// The `AccessDeniedException` message every domain-scoped call of this service is denied
/// with: the fixed sentence plus the operation's own modelled name
/// (`crate::state::not_permitted_message`).
const DELETE_DENIED: &str = "User is not permitted to perform operation: DeleteNotebook";

/// One notebook to delete: what the create carried beyond the required members, what an
/// update changed about it before the delete, and the `clientToken` the create presented.
struct DeleteCase {
    label: &'static str,
    /// Members added to the `CreateNotebook` body.
    create_extra: Value,
    /// An `UpdateNotebook` patch applied before the delete, when the case has one.
    patch: Option<Value>,
    /// The `@idempotencyToken` the create carries, when the case has one.
    client_token: Option<&'static str>,
}

/// The cases rule 1 is asserted over: the rows differ along which members the create carried
/// (none beyond the required ones, text, an enum, both maps), whether a later update moved
/// the record (its status, its cells, its name and maps) and whether the create claimed an
/// `@idempotencyToken` at all.
fn delete_cases() -> Vec<DeleteCase> {
    vec![
        DeleteCase {
            label: "the required members alone",
            create_extra: json!({}),
            patch: None,
            client_token: None,
        },
        DeleteCase {
            label: "a description, a type and both maps",
            // `NotebookType` is DATA | SQL (smithy_query shape="NotebookType").
            create_extra: json!({
                "description": "what this notebook is for",
                "type": "SQL",
                "metadata": { "owner": "analytics", "tier": "gold" },
                "parameters": { "warehouse": "dev" },
            }),
            patch: None,
            client_token: None,
        },
        DeleteCase {
            label: "archived by a later update",
            create_extra: json!({ "type": "DATA" }),
            // `NotebookStatus` is ACTIVE | ARCHIVED | SYNC_FAILED | SYNC_IN_PROGRESS
            // (smithy_query shape="NotebookStatus"); a notebook in any of them is still a
            // notebook a delete takes.
            patch: Some(json!({ "status": "ARCHIVED" })),
            client_token: None,
        },
        DeleteCase {
            label: "a sync reported in progress by a later update",
            create_extra: json!({}),
            patch: Some(json!({ "status": "SYNC_IN_PROGRESS" })),
            client_token: None,
        },
        DeleteCase {
            label: "cells added by a later update",
            create_extra: json!({}),
            // `CellInformation` declares no members (smithy_query
            // shape="CellInformation"), so a cell is an empty object.
            patch: Some(json!({ "cellOrder": [{}, {}, {}] })),
            client_token: None,
        },
        DeleteCase {
            label: "renamed and re-mapped by a later update",
            create_extra: json!({ "metadata": { "owner": "analytics" } }),
            patch: Some(json!({ "name": "renamed before the delete", "metadata": {} })),
            client_token: None,
        },
        DeleteCase {
            label: "created with an idempotency token",
            create_extra: json!({}),
            patch: None,
            // `ClientToken` is 1..128 of `^[\x21-\x7E]+$` (smithy_query
            // operation="CreateNotebook" member="clientToken").
            client_token: Some("delete-notebook-token-1"),
        },
    ]
}

/// The members a response body carries, so a case can assert an answer has NONE.
fn members(body: &Value) -> Vec<String> {
    body.as_object()
        .map(|object| object.keys().cloned().collect())
        .unwrap_or_default()
}

/// Create one notebook for `case` in `project` of `domain` and apply its patch, answering
/// the notebook's id.
async fn notebook_for(dz: &Emulator, domain: &str, project: &str, case: &DeleteCase) -> String {
    let mut body = Map::new();
    body.insert("name".to_string(), json!(case.label));
    body.insert("owningProjectIdentifier".to_string(), json!(project));
    if let Some(extra) = case.create_extra.as_object() {
        for (member, value) in extra {
            body.insert(member.clone(), value.clone());
        }
    }
    if let Some(token) = case.client_token {
        body.insert("clientToken".to_string(), json!(token));
    }
    let created = dz
        .call(
            "POST",
            &format!("/v2/domains/{domain}/notebooks"),
            Some(Value::Object(body)),
        )
        .await;
    assert_eq!(
        created.status, 201,
        "case {:?}: creating the notebook: expected 201, got {} {:?}",
        case.label, created.status, created.body
    );
    let id = created.s("id");

    if let Some(patch) = case.patch.clone() {
        let updated = dz
            .call(
                "PATCH",
                &format!("/v2/domains/{domain}/notebooks/{id}"),
                Some(patch),
            )
            .await;
        assert_eq!(
            updated.status, 200,
            "case {:?}: patching the notebook: expected 200, got {} {:?}",
            case.label, updated.status, updated.body
        );
    }
    id
}

/// The notebook ids `ListNotebooks` reports for `project` of `domain`.
async fn listed(dz: &Emulator, domain: &str, project: &str) -> Vec<String> {
    let answer = dz
        .call(
            "GET",
            &format!("/v2/domains/{domain}/notebooks?owningProjectIdentifier={project}"),
            None,
        )
        .await;
    assert_eq!(
        answer.status, 200,
        "listing the notebooks of {project}: expected 200, got {} {:?}",
        answer.status, answer.body
    );
    answer
        .body
        .get("items")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|item| {
            item.get("id")
                .and_then(Value::as_str)
                .unwrap_or("<absent>")
                .to_string()
        })
        .collect()
}

/// A domain with one project in it: a notebook belongs to a project of a domain.
async fn domain_with_project(dz: &Emulator, name: &str) -> (String, String) {
    let domain = dz.available_domain(name).await;
    let project = dz.project(&domain, &format!("{name} owner")).await;
    (domain, project)
}

#[tokio::test]
async fn a_delete_takes_the_stored_notebook_and_repeats_answer_the_same_success() {
    let dz = Emulator::new();
    let (domain, project) = domain_with_project(&dz, "notebook-deletes").await;

    // A notebook of the SAME project that no case addresses: every delete must leave it
    // exactly where it is, so a handler that cleared the map rather than removing one entry
    // fails here.
    let bystander = notebook_for(
        &dz,
        &domain,
        &project,
        &DeleteCase {
            label: "bystander",
            create_extra: json!({}),
            patch: None,
            client_token: None,
        },
    )
    .await;

    for case in delete_cases() {
        let id = notebook_for(&dz, &domain, &project, &case).await;
        let uri = format!("/v2/domains/{domain}/notebooks/{id}");
        assert!(
            listed(&dz, &domain, &project).await.contains(&id),
            "case {:?}: the notebook must be listed before the delete",
            case.label
        );

        let answer = dz.call("DELETE", &uri, None).await;
        assert_eq!(
            answer.status, 200,
            "case {:?}: expected 200, got {} {:?}",
            case.label, answer.status, answer.body
        );
        assert!(
            members(&answer.body).is_empty(),
            "case {:?}: the output shape carries no members, got {:?}",
            case.label,
            answer.body
        );

        // The record is GONE from the store: the reader misses it by the kind alone and the
        // listing no longer reports it.
        let gone = dz.call("GET", &uri, None).await;
        assert_eq!(
            (gone.status, gone.error_code.as_str()),
            (404, "ResourceNotFoundException"),
            "case {:?}: a deleted notebook must not be readable, got {} {:?}",
            case.label,
            gone.status,
            gone.body
        );
        assert_eq!(
            gone.s("message"),
            NOTEBOOK_NOT_FOUND,
            "case {:?}: expected {NOTEBOOK_NOT_FOUND:?}, got {:?}",
            case.label,
            gone.s("message")
        );
        let after = listed(&dz, &domain, &project).await;
        assert!(
            !after.contains(&id),
            "case {:?}: a deleted notebook must not be listed, got {after:?}",
            case.label
        );
        assert!(
            after.contains(&bystander),
            "case {:?}: the notebook no delete addressed must still be listed, got {after:?}",
            case.label
        );

        // Rule 2: the end state the repeat asks for already holds, and the operation models
        // no miss to report, so the repeat answers exactly as the delete that removed it did.
        let repeat = dz.call("DELETE", &uri, None).await;
        assert_eq!(
            repeat.status, 200,
            "case {:?}: a second delete must answer 200, got {} {:?}",
            case.label, repeat.status, repeat.body
        );
        assert!(
            members(&repeat.body).is_empty(),
            "case {:?}: a second delete carries no members, got {:?}",
            case.label,
            repeat.body
        );

        // The token the create claimed stands for nothing once the notebook it created is
        // gone: the same token carrying the same request creates a NEW notebook rather than
        // replaying the one this delete took.
        if let Some(token) = case.client_token {
            let again = notebook_for(&dz, &domain, &project, &case).await;
            assert_ne!(
                again, id,
                "case {:?}: token {token:?} must not replay a deleted notebook",
                case.label
            );
            let remade = dz
                .call("GET", &format!("/v2/domains/{domain}/notebooks/{again}"), None)
                .await;
            assert_eq!(
                remade.status, 200,
                "case {:?}: the notebook the token created again must be readable, got {} {:?}",
                case.label, remade.status, remade.body
            );
        }
    }

    // Nothing above touched the bystander.
    let untouched = dz
        .call("GET", &format!("/v2/domains/{domain}/notebooks/{bystander}"), None)
        .await;
    assert_eq!(
        untouched.status, 200,
        "a notebook no delete addressed must still be readable, got {} {:?}",
        untouched.status, untouched.body
    );
}

#[tokio::test]
async fn an_identifier_the_domain_holds_no_notebook_under_is_the_same_success() {
    let dz = Emulator::new();
    let (domain, project) = domain_with_project(&dz, "notebook-delete-misses").await;
    let (other_domain, other_project) =
        domain_with_project(&dz, "notebook-delete-misses-other").await;

    let kept = notebook_for(
        &dz,
        &domain,
        &project,
        &DeleteCase {
            label: "the notebook every miss must leave alone",
            create_extra: json!({}),
            patch: None,
            client_token: None,
        },
    )
    .await;
    let elsewhere = notebook_for(
        &dz,
        &other_domain,
        &other_project,
        &DeleteCase {
            label: "a notebook of another domain",
            create_extra: json!({}),
            patch: None,
            client_token: None,
        },
    )
    .await;

    // The rows span `NotebookId`'s published form, `^[a-zA-Z0-9_-]{1,36}$` (smithy_query
    // operation="DeleteNotebook" member="identifier"): its 1-character minimum, its
    // 36-character maximum, both punctuation characters it admits, and — rule 3 — an
    // identifier that DOES name a notebook, of another domain.
    let misses: Vec<(&str, &String, String)> = vec![
        ("a one-character id nothing created", &domain, "n".to_string()),
        ("a 36-character id nothing created", &domain, "a".repeat(36)),
        (
            "an id nothing created carrying both admitted punctuation characters",
            &domain,
            "no-such_notebook-0123456789".to_string(),
        ),
        (
            "a notebook of another domain, addressed in this one",
            &domain,
            elsewhere.clone(),
        ),
        (
            "a notebook of this domain, addressed in the other one",
            &other_domain,
            kept.clone(),
        ),
    ];

    for (label, addressed_in, identifier) in misses {
        let uri = format!("/v2/domains/{addressed_in}/notebooks/{identifier}");
        for attempt in 1..=2 {
            let answer = dz.call("DELETE", &uri, None).await;
            assert_eq!(
                answer.status, 200,
                "case {label:?} (attempt {attempt}): expected 200, got {} {:?}",
                answer.status, answer.body
            );
            assert!(
                members(&answer.body).is_empty(),
                "case {label:?}: the output shape carries no members, got {:?}",
                answer.body
            );
        }
    }

    // Nothing was written: each notebook is still readable in the domain that holds it.
    for (label, domain_id, notebook) in [
        ("this domain's notebook", &domain, &kept),
        ("the other domain's notebook", &other_domain, &elsewhere),
    ] {
        let still = dz
            .call("GET", &format!("/v2/domains/{domain_id}/notebooks/{notebook}"), None)
            .await;
        assert_eq!(
            still.status, 200,
            "case {label:?}: a delete that addressed no stored notebook must leave it \
             readable, got {} {:?}",
            still.status, still.body
        );
        assert_eq!(
            still.s("id"),
            **notebook,
            "case {label:?}: expected the same notebook, got {:?}",
            still.s("id")
        );
    }
}

#[tokio::test]
async fn a_delete_is_denied_on_an_identifier_this_account_holds_no_domain_under() {
    let (dz, engine) = Emulator::with_engine();
    let (domain, project) = domain_with_project(&dz, "notebook-delete-scoping").await;
    let notebook = notebook_for(
        &dz,
        &domain,
        &project,
        &DeleteCase {
            label: "a notebook of a domain that is on its way out",
            create_extra: json!({}),
            patch: None,
            client_token: None,
        },
    )
    .await;

    // An identifier this store serves no domain for: a permission is held ON a domain, so
    // the caller holds none and the request is denied before any lookup rather than
    // answered.
    let denied = dz
        .call(
            "DELETE",
            "/v2/domains/dzd_nosuchdomain000/notebooks/anynotebook",
            None,
        )
        .await;
    assert_eq!(
        (denied.status, denied.error_code.as_str()),
        (403, "AccessDeniedException"),
        "an unknown domain must be denied, got {} {:?}",
        denied.status,
        denied.body
    );
    assert_eq!(
        denied.s("message"),
        DELETE_DENIED,
        "expected the operation name in the denial, got {:?}",
        denied.s("message")
    );

    // A domain whose delete is UNDER WAY holds no notebook a caller still reaches: the read
    // of one misses, so the end state the delete asks for already holds and the call answers
    // the same 200 every satisfied delete does.
    park_domain_unavailable(&engine, &domain);
    let unreachable = dz
        .call("GET", &format!("/v2/domains/{domain}/notebooks/{notebook}"), None)
        .await;
    assert_eq!(
        (unreachable.status, unreachable.error_code.as_str()),
        (404, "ResourceNotFoundException"),
        "a notebook of a domain on its way out must not be readable, got {} {:?}",
        unreachable.status,
        unreachable.body
    );
    let on_the_way_out = dz
        .call("DELETE", &format!("/v2/domains/{domain}/notebooks/{notebook}"), None)
        .await;
    assert_eq!(
        on_the_way_out.status, 200,
        "a domain on its way out must answer the delete with 200, got {} {:?}",
        on_the_way_out.status, on_the_way_out.body
    );

    // A domain a delete has TAKEN is outside every scope the caller holds a permission on,
    // so the call is denied rather than answered at all.
    let (doomed, doomed_project) = domain_with_project(&dz, "notebook-delete-doomed").await;
    let orphan_notebook = notebook_for(
        &dz,
        &doomed,
        &doomed_project,
        &DeleteCase {
            label: "a notebook of a doomed domain",
            create_extra: json!({}),
            patch: None,
            client_token: None,
        },
    )
    .await;
    let taken = dz.call("DELETE", &format!("/v2/domains/{doomed}"), None).await;
    assert_eq!(
        taken.status, 202,
        "deleting the domain: expected 202, got {} {:?}",
        taken.status, taken.body
    );
    let orphan = dz
        .call(
            "DELETE",
            &format!("/v2/domains/{doomed}/notebooks/{orphan_notebook}"),
            None,
        )
        .await;
    assert_eq!(
        (orphan.status, orphan.error_code.as_str()),
        (403, "AccessDeniedException"),
        "a domain a delete has taken must deny the call, got {} {:?}",
        orphan.status,
        orphan.body
    );
    assert_eq!(
        orphan.s("message"),
        DELETE_DENIED,
        "the denial must name the operation only, got {:?}",
        orphan.s("message")
    );
}
