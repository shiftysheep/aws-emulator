// SPDX-License-Identifier: CC0-1.0

//! WHAT A DELETE-AND-WAIT CLIENT'S POLL SETTLES ON, driven end to end over HTTP the way such
//! a client drives it: create, poll until the directory is in service, delete, then keep
//! polling the same reporting operation until it answers something SETTLED.
//!
//! Every case goes through the same front door a client uses: `POST /` with
//! `X-Amz-Target: DirectoryService_20150416.<Operation>` and an `awsJson1_1` body, dispatched
//! by the multi-service router (the harness is `crate::harness`). Nothing a response claims is
//! read from the state struct, so an answer that is not computed from persisted state cannot
//! pass.
//!
//! RULE: a `DirectoryId` a request carries is resolved against the ids this account was
//! ISSUED. So the poll after a delete passes through the stages the teardown chain owes — the
//! record is still held while it runs — and then SETTLES on a SERVED answer that reports
//! nothing under the id, because once that chain has run out the account holds no directory
//! under an id it nonetheless issued: the reporting call whose `DirectoryIds` is a filter
//! (`DescribeDirectories`) reports no description for it and the read of ONE directory's
//! children (`ListSchemaExtensions`) reports no extension. An id the account was NEVER issued
//! is the one those two calls refuse, as the value the caller has to fix. That settled answer
//! is what makes the poll of a client that deletes and waits TERMINATE.
//!
//! The rows differ along what the rule generalises over: the create that persisted the
//! directory (and so the directory type, its size, edition and placement), whether the id ever
//! named a directory at all, and the look the poll takes (the first one after the delete, the
//! one the chain runs out on, and a later one).

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ad_connector::{connect_directory, minimal_connect};
use crate::directory_deletion::{
    does_not_exist, invalid_directory_ids, refused_with, TEARDOWN_STAGES,
};
use crate::directory_lifecycle::{create_directory, minimal_create};
use crate::harness::{
    call, ok, poll_until_in_service, poll_until_reported, service, string, POLL_DEADLINE,
    STAGE_ACTIVE,
};
use crate::microsoft_ad::{create_microsoft_ad, minimal_microsoft_ad};

/// Well-formed `DirectoryId`s (`^d-[0-9a-f]{10}$`) this account is never issued, so each one
/// reaches a read as an id that names no directory for the OTHER reason. Varied along their
/// digits, so no case can pass by matching one value.
const NEVER_ISSUED: [&str; 3] = ["d-0000000000", "d-ffffffffff", "d-5a4b3c2d1e"];

/// What ONE look at `DescribeDirectories` filtered by a single id answers.
#[derive(Debug, PartialEq, Eq)]
enum Look {
    /// The account still holds a directory under the id, reported in this stage.
    Stage(String),
    /// The id is one this account was issued and holds no directory under any more: the read
    /// is SERVED and reports nothing under it.
    ReportsNothing,
    /// The id names no directory this account was ever issued: the modelled not-found
    /// refusal, with the sentence it states.
    Unresolved(String),
}

/// Take that look, asserting the answer is one of the three the rule admits.
async fn look(router: &MultiServiceRouter, directory_id: &str, case: &str) -> Look {
    let (status, parsed) = call(
        router,
        "DescribeDirectories",
        json!({ "DirectoryIds": [directory_id] }),
    )
    .await;
    if status == 400 {
        assert_eq!(
            parsed["__type"],
            json!("EntityDoesNotExistException"),
            "case {case:?}: expected the modelled not-found refusal for {directory_id}, got \
             {parsed}"
        );
        return Look::Unresolved(string(&parsed, "Message", case));
    }
    assert_eq!(
        status, 200,
        "case {case:?}: expected the read of {directory_id} to be served or refused as absent, \
         got {status} with {parsed}"
    );
    let page: Vec<Value> = parsed["DirectoryDescriptions"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    assert!(
        page.len() <= 1,
        "case {case:?}: expected a served read of {directory_id} to report at most the one \
         directory it names, got {page:?}"
    );
    match page.first() {
        None => Look::ReportsNothing,
        Some(described) => Look::Stage(string(described, "Stage", case)),
    }
}

/// One row of the table: the create that persists the directory the row deletes.
struct Row {
    case: &'static str,
    operation: &'static str,
    body: Value,
}

/// The table: rows differing along the create that persisted the directory, and so along the
/// directory type, size, edition and placement the record carries.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a minimal Simple AD",
            operation: "CreateDirectory",
            body: minimal_create("poll-simple.example.com"),
        },
        Row {
            case: "a large Simple AD on a dual-stack network",
            operation: "CreateDirectory",
            body: json!({
                "Name": "poll-large.example.com",
                "Password": crate::directory_lifecycle::PASSWORD,
                "Size": "Large",
                "NetworkType": "Dual-stack"
            }),
        },
        Row {
            case: "a Managed Microsoft AD",
            operation: "CreateMicrosoftAD",
            body: minimal_microsoft_ad("poll-corp.example.com"),
        },
        Row {
            case: "an AD Connector",
            operation: "ConnectDirectory",
            body: minimal_connect("poll-connected.example.com"),
        },
    ]
}

/// Create the row's directory through whichever create operation it names.
async fn create(router: &MultiServiceRouter, row: &Row) -> String {
    match row.operation {
        "CreateMicrosoftAD" => create_microsoft_ad(router, row.body.clone(), row.case).await,
        "ConnectDirectory" => connect_directory(router, row.body.clone(), row.case).await,
        _ => create_directory(router, row.body.clone(), row.case).await,
    }
}

/// RULE (above): the poll a delete-and-wait client runs passes through the teardown's own
/// stages and then settles on the served answer that reports nothing under an id this account
/// was issued — while an id the account was never issued is refused.
#[tokio::test]
async fn a_delete_and_wait_poll_settles_on_the_id_reporting_nothing() {
    let router = service();
    let rows = rows();

    // A control directory, created first and never deleted, so every answer below is about
    // the row's own id rather than about the account emptying.
    let control = create_directory(
        &router,
        minimal_create("poll-control.example.com"),
        "the control directory",
    )
    .await;

    // Every row's directory is created before any of them is deleted, and each create's own
    // chain is POLLED for rather than waited out.
    let mut ids: Vec<(&Row, String)> = Vec::new();
    for row in &rows {
        ids.push((row, create(&router, row).await));
    }
    for (row, id) in &ids {
        poll_until_in_service(&router, id, row.case).await;
    }
    poll_until_in_service(&router, &control, "the control directory").await;

    // Every row's delete is ordered first, and each one's FIRST look is taken straight after
    // it — the teardown chains then run side by side, so the polls below cost one chain rather
    // than one per row.
    let mut deleted: Vec<(&Row, String, Vec<String>)> = Vec::new();
    for (row, id) in &ids {
        let case = row.case;
        ok(
            &router,
            "DeleteDirectory",
            json!({ "DirectoryId": id }),
            case,
        )
        .await;

        // The FIRST look after the delete, with nothing waited for: the account still holds
        // the record, in the first stage of the chain the teardown owes.
        let first = look(&router, id, case).await;
        assert_eq!(
            first,
            Look::Stage(TEARDOWN_STAGES[0].to_string()),
            "case {case:?}: expected the first look after the delete to report the teardown's \
             own first stage for {id}"
        );
        deleted.push((row, id.clone(), vec![TEARDOWN_STAGES[0].to_string()]));
    }

    for (row, id, seen_so_far) in &deleted {
        let case = row.case;
        let id = id.as_str();

        // The poll then runs to the SETTLED answer, recording every stage it reads on the way:
        // the condition is what it waits for, not a span of time.
        let seen = std::cell::RefCell::new(seen_so_far.clone());
        let settled = poll_until_reported(
            case,
            &format!("the poll of {id} to settle on an answer that is not a stage"),
            POLL_DEADLINE,
            || async {
                let observed = look(&router, id, case).await;
                if let Look::Stage(stage) = &observed {
                    let mut seen = seen.borrow_mut();
                    if seen.last() != Some(stage) {
                        seen.push(stage.clone());
                    }
                }
                observed
            },
            |observed| matches!(observed, Look::ReportsNothing),
        )
        .await;

        // Every stage the poll read on the way is one the teardown walks, and it read them in
        // the order the chain walks them.
        let walked = seen.into_inner();
        let positions: Vec<usize> = walked
            .iter()
            .map(|stage| {
                TEARDOWN_STAGES
                    .iter()
                    .position(|walked| walked == stage)
                    .unwrap_or_else(|| {
                        panic!(
                            "case {case:?}: expected every stage the poll of {id} read to be one \
                             of its teardown's, got {walked:?}"
                        )
                    })
            })
            .collect();
        assert!(
            positions.windows(2).all(|pair| pair[0] < pair[1]),
            "case {case:?}: expected the poll of {id} to read the teardown's stages in order, \
             got {walked:?}"
        );
        assert_eq!(
            walked.first().map(String::as_str),
            Some(TEARDOWN_STAGES[0]),
            "case {case:?}: expected the poll of {id} to start at the teardown's first stage, \
             got {walked:?}"
        );

        // And what it settled on is the SERVED answer that reports nothing under the id — the
        // END of the teardown — on that look and on any later one.
        assert_eq!(
            settled,
            Look::ReportsNothing,
            "case {case:?}: expected the poll of {id} to settle on the id reporting nothing"
        );
        assert_eq!(
            look(&router, id, &format!("{case}, a later look")).await,
            Look::ReportsNothing,
            "case {case:?}: expected a later look at {id} to report nothing as well"
        );

        // A read of what hung OFF the directory the id names takes the same reading: the id is
        // one this account was issued, so the listing is served and reports no extension.
        let listed = ok(
            &router,
            "ListSchemaExtensions",
            json!({ "DirectoryId": id }),
            &format!("{case}, the extensions of a directory that is gone"),
        )
        .await;
        assert_eq!(
            listed["SchemaExtensionsInfo"],
            json!([]),
            "case {case:?}: expected the extensions of {id} to be reported as none, got {listed}"
        );
    }

    // An id the account was never issued is the one REFUSED, from the first look: the poll of a
    // client that deleted a directory settles on a served answer, while the poll of one that
    // made the id up is refused the value it has to fix.
    for never in NEVER_ISSUED {
        let case = format!("an id the account was never issued, {never}");
        let observed = look(&router, never, &case).await;
        assert!(
            matches!(observed, Look::Unresolved(_)),
            "case {case:?}: expected the read of an id that names no directory to be refused, \
             got {observed:?}"
        );
        refused_with(
            &router,
            "DescribeDirectories",
            json!({ "DirectoryIds": [never] }),
            &invalid_directory_ids(&[never]),
            &case,
        )
        .await;
        refused_with(
            &router,
            "ListSchemaExtensions",
            json!({ "DirectoryId": never }),
            &does_not_exist(never),
            &case,
        )
        .await;
    }

    // The control directory went through none of it: what the poll settled on above is the
    // row's own id, and this one is still held and still in service.
    assert_eq!(
        look(&router, &control, "the control directory").await,
        Look::Stage(STAGE_ACTIVE.to_string()),
        "case \"the control directory\": expected the untouched directory to still be in service"
    );
    let listed = ok(
        &router,
        "ListSchemaExtensions",
        json!({ "DirectoryId": &control }),
        "the control directory",
    )
    .await;
    assert_eq!(
        listed["SchemaExtensionsInfo"],
        json!([]),
        "case \"the control directory\": expected a directory the account holds to report an \
         empty extension list rather than a refusal, got {listed}"
    );
}
