// SPDX-License-Identifier: CC0-1.0

//! Which of the two modelled refusals a CONDITIONED resource-policy write earns while the
//! write before it is still being applied.
//!
//! RULE under test: a resource-policy write that states an `ExpectedRevisionId` is decided on
//! that expectation BEFORE the resource's availability is consulted — "when you provide an
//! expected revision ID, if the revision ID of the existing policy on the resource doesn't
//! match or if there's no policy attached to the resource, your request will be rejected with
//! a PolicyNotFoundException" (`PutResourcePolicy$ExpectedRevisionId`), and "if you specified
//! an ExpectedRevisionId, it's possible that a policy is present for the resource but its
//! revision ID didn't match the expected value" (the `PolicyNotFoundException` doc) — so an
//! expectation the stored revision does not satisfy is refused 400 `PolicyNotFoundException`
//! naming the revision asked for and the revision the resource carries, whether or not the
//! previous write is still being applied. Only a request whose expectation the stored revision
//! DOES satisfy reaches the resource's availability, and the hold that availability states —
//! "wait for the ongoing update to complete and attempt the request again" (the
//! `ResourceInUseException` doc) — is transient: the same request is served once that previous
//! write has come into force, and an accepted attach of a different document advances the
//! revision.
//!
//! That precedence is what makes optimistic concurrency usable: a client told its view is
//! stale rereads, where a client told the resource is busy resends the view it has already
//! lost.
//!
//! The rows span what the rule generalises over: WHICH policy write carries the expectation
//! (attaching a document, removing the policy) and WHY the stored revision does not satisfy it
//! (a revision id nothing ever minted, the revision an earlier write left and a later one
//! replaced, and `NO_POLICY` — "to conditionally attach a policy when no policy exists for the
//! resource, specify NO_POLICY for the revision ID" — against a resource that carries one).
//! The expected sentences are written out here rather than read off the crate under test, so
//! the WORDING is what these rows hold the service to.
//!
//! Driven over the wire (`POST /` with `X-Amz-Target: DynamoDB_20120810.<Operation>`) through
//! the same `MultiServiceRouter` the emulator's front doors use, and every outcome is read
//! back through the service's own reader. Nothing sleeps for a span: every wait polls for the
//! CONDITION under a generous deadline.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{call, describe_when_active, emulator, error_code, message, ok, POLL_INTERVAL};

/// The fixed opening of every `PolicyNotFoundException` message this surface raises.
const PREFIX: &str = "Resource-based policy not found for the provided ResourceArn: ";

/// How long a poll for a policy write to come into force — and so for the hold it put on the
/// resource to lapse — may take before this suite calls it a defect: generously more than the
/// span itself, so a loaded or slow host is never one.
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);

/// The sentence a policy write against a resource still applying the write before it is
/// refused with, with the table the request's `ResourceArn` addressed the only variable part.
fn held_message(table: &str) -> String {
    format!(
        "Attempt to change a resource which is still in use: Table is pending previous \
         resource-based policy update: {table}"
    )
}

/// The sentence a write whose `ExpectedRevisionId` the attached policy does not match is
/// refused with: the revision asked for, the table the ARN named, and the revision stored.
fn mismatch_message(expected: &str, table: &str, current: &str) -> String {
    format!(
        "{PREFIX}Requested update for policy with revision id {expected}, but the policy \
         associated to target table {table} has revision id {current}."
    )
}

/// One policy document allowing `action` to this emulator's account root on `resource_arn`,
/// under the statement id `sid` — which is what tells one row's documents apart in a read.
fn document(resource_arn: &str, action: &str, sid: &str) -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Sid": sid,
            "Effect": "Allow",
            "Principal": {"AWS": format!("arn:aws:iam::{}:root", engine::emulator_account_id())},
            "Action": [action],
            "Resource": [resource_arn],
        }],
    })
    .to_string()
}

/// Why the stored revision does not satisfy the expectation a row states.
#[derive(Clone, Copy, Debug)]
enum Unmet {
    /// A revision id no write on this resource ever minted.
    Unminted,
    /// The revision an earlier write left, which a later write replaced — the lost race.
    Superseded,
    /// `NO_POLICY`, which asks for the ABSENCE of a policy, against a resource carrying one.
    NoPolicy,
}

/// One row: the policy write that carries the expectation, and why the stored revision does
/// not satisfy it.
#[derive(Clone, Copy, Debug)]
struct Row {
    case: &'static str,
    table: &'static str,
    operation: &'static str,
    unmet: Unmet,
}

/// Create `name` keyed on one string attribute, wait for it to report `ACTIVE` the way a
/// client's waiter does, and answer the ARN it reports — the whole selector a policy call
/// carries.
async fn active_table(router: &MultiServiceRouter, case: &str, name: &str) -> String {
    ok(
        router,
        "CreateTable",
        json!({
            "TableName": name,
            "BillingMode": "PAY_PER_REQUEST",
            "KeySchema": [{"AttributeName": "pk", "KeyType": "HASH"}],
            "AttributeDefinitions": [{"AttributeName": "pk", "AttributeType": "S"}],
        }),
    )
    .await;
    let table = describe_when_active(router, case, name).await;
    table["TableArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: an active table reports its ARN, got {table}"))
        .to_string()
}

/// The `RevisionId` a policy write reported.
fn revision_id(case: &str, operation: &str, body: &Value) -> String {
    body["RevisionId"]
        .as_str()
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected {operation} to report a RevisionId, got {body}")
        })
        .to_string()
}

/// Attach `policy` to `arn` and answer the revision the write left.
async fn attach(router: &MultiServiceRouter, case: &str, arn: &str, policy: &str) -> String {
    let written = ok(
        router,
        "PutResourcePolicy",
        json!({"ResourceArn": arn, "Policy": policy}),
    )
    .await;
    revision_id(case, "PutResourcePolicy", &written)
}

/// Poll the reader until the write that left `revision` has come into force — or, for `None`,
/// until the resource carries no policy at all — and answer the read that reported it.
///
/// The application of a policy write is asynchronous ("the policy application is eventually
/// consistent"), so this waits for the CONDITION rather than for a span.
async fn applied(
    router: &MultiServiceRouter,
    case: &str,
    arn: &str,
    revision: Option<&str>,
) -> Value {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let (status, read) = call(router, "GetResourcePolicy", json!({"ResourceArn": arn})).await;
        match revision {
            Some(revision) if (status, read["RevisionId"].as_str()) == (200, Some(revision)) => {
                return read
            }
            None if (status, error_code(&read).as_str()) == (400, "PolicyNotFoundException") => {
                return read
            }
            _ => {}
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the write of revision {revision:?} to come into force, last \
             {status} with {read}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The statement id of the document a read reported, which is how a row tells WHICH of its
/// documents is the one attached.
fn attached_sid(case: &str, read: &Value) -> String {
    let text = read["Policy"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a Policy document, got {read}"));
    let parsed: Value = serde_json::from_str(text)
        .unwrap_or_else(|_| panic!("case {case:?}: expected a JSON document, got {text:?}"));
    parsed["Statement"][0]["Sid"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected the stored statement id, got {parsed}"))
        .to_string()
}

/// Send `request` until it is SERVED, accepting only the documented transient hold as a reason
/// to look again — and holding that refusal to its own status, code and sentence while it
/// lasts. A hold that never lapses fails the row instead of hanging.
async fn served_once_the_hold_lapses(
    router: &MultiServiceRouter,
    case: &str,
    table: &str,
    operation: &str,
    request: Value,
) -> Value {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let (status, body) = call(router, operation, request.clone()).await;
        if status == 200 {
            return body;
        }
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, "ResourceInUseException"),
            "case {case:?}: expected {operation} with the current revision to be served or held, \
             got {status} with {body}"
        );
        assert_eq!(
            message(&body),
            held_message(table),
            "case {case:?}: expected the hold's sentence {:?}, got {:?}",
            held_message(table),
            message(&body)
        );
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the hold on {table} to lapse once the previous write came \
             into force, still refused after {SETTLE_DEADLINE:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Hold one row to the rule, end to end.
async fn the_expectation_decides_before_the_hold(router: &MultiServiceRouter, row: Row) {
    let Row {
        case,
        table,
        operation,
        unmet,
    } = row;
    let arn = active_table(router, case, table).await;
    let first = document(&arn, "dynamodb:GetItem", "First");
    let second = document(&arn, "dynamodb:Query", "Second");
    let offered = document(&arn, "dynamodb:PutItem", "Offered");

    // The revision the WRITES have left on the resource, and the expectation this row states
    // that it does not satisfy.
    let mut current = attach(router, case, &arn, &first).await;
    let mut attached_statement = "First";
    let stale = match unmet {
        // Of the modelled length (1..255) and never a revision this resource carried.
        Unmet::Unminted => format!("{current}-no-write-ever-minted-this"),
        Unmet::NoPolicy => "NO_POLICY".to_string(),
        Unmet::Superseded => {
            applied(router, case, &arn, Some(&current)).await;
            let superseded = std::mem::replace(
                &mut current,
                attach(router, case, &arn, &second).await,
            );
            attached_statement = "Second";
            assert_ne!(
                current, superseded,
                "case {case:?}: expected the replacing write to mint its own revision, got \
                 {current} again"
            );
            superseded
        }
    };

    // Issued STRAIGHT AFTER the accepted write, so the resource is pending that write's
    // application and the hold is in force: the request's own expectation is what decides.
    let mut request = json!({"ResourceArn": &arn, "ExpectedRevisionId": &stale});
    if operation == "PutResourcePolicy" {
        request["Policy"] = json!(&offered);
    }
    let (status, refused) = call(router, operation, request.clone()).await;
    assert_eq!(
        (status, error_code(&refused).as_str()),
        (400, "PolicyNotFoundException"),
        "case {case:?}: expected the unmet expectation to be refused 400 \
         PolicyNotFoundException, got {status} with {refused}"
    );
    let expected_message = mismatch_message(&stale, table, &current);
    assert_eq!(
        message(&refused),
        expected_message,
        "case {case:?}: expected {expected_message:?}, got {:?}",
        message(&refused)
    );

    // The refused write changed nothing: the revision the accepted write left is still the one
    // the resource carries, and it carries that write's own document.
    let read = applied(router, case, &arn, Some(&current)).await;
    assert_eq!(
        attached_sid(case, &read),
        attached_statement,
        "case {case:?}: expected the refused write to leave the attached document alone, got \
         {read}"
    );

    // The same request, now stating the CURRENT revision, is served — the hold is transient —
    // and an accepted attach is a new revision of a new document, where an accepted removal
    // reports the revision it removed and leaves the resource carrying none.
    request["ExpectedRevisionId"] = json!(&current);
    let served = served_once_the_hold_lapses(router, case, table, operation, request).await;
    let after = revision_id(case, operation, &served);
    if operation == "DeleteResourcePolicy" {
        assert_eq!(
            after, current,
            "case {case:?}: expected the removal to report the revision it removed ({current}), \
             got {after}"
        );
        applied(router, case, &arn, None).await;
    } else {
        // A revision id is opaque — "if you're comparing revision IDs, make sure to always use
        // string comparison logic" — so what the accepted write owes is a DIFFERENT one.
        assert_ne!(
            after, current,
            "case {case:?}: expected the accepted write to advance the revision from {current}"
        );
        let read = applied(router, case, &arn, Some(&after)).await;
        assert_eq!(
            attached_sid(case, &read),
            "Offered",
            "case {case:?}: expected the served write's own document to be the one attached, got \
             {read}"
        );
    }
}

/// Attaching a document: an `ExpectedRevisionId` the stored revision does not satisfy is
/// answered on that revision even while the previous write is still being applied, and the
/// same attach with the current revision lands.
#[tokio::test]
async fn a_conditioned_attach_is_decided_on_the_stored_revision() {
    let router = emulator();
    for row in [
        Row {
            case: "an attach conditioned on a revision id nothing minted",
            table: "PrecedenceAttachUnminted",
            operation: "PutResourcePolicy",
            unmet: Unmet::Unminted,
        },
        Row {
            case: "an attach conditioned on the revision a later write replaced",
            table: "PrecedenceAttachSuperseded",
            operation: "PutResourcePolicy",
            unmet: Unmet::Superseded,
        },
        Row {
            case: "an attach conditioned on no policy against a table carrying one",
            table: "PrecedenceAttachNoPolicy",
            operation: "PutResourcePolicy",
            unmet: Unmet::NoPolicy,
        },
    ] {
        the_expectation_decides_before_the_hold(&router, row).await;
    }
}

/// Removing a policy is the same write under the same rule: the expectation is decided on the
/// stored revision first, and only a removal that satisfies it meets the transient hold.
#[tokio::test]
async fn a_conditioned_removal_is_decided_on_the_stored_revision() {
    let router = emulator();
    for row in [
        Row {
            case: "a removal conditioned on a revision id nothing minted",
            table: "PrecedenceRemovalUnminted",
            operation: "DeleteResourcePolicy",
            unmet: Unmet::Unminted,
        },
        Row {
            case: "a removal conditioned on the revision a later write replaced",
            table: "PrecedenceRemovalSuperseded",
            operation: "DeleteResourcePolicy",
            unmet: Unmet::Superseded,
        },
    ] {
        the_expectation_decides_before_the_hold(&router, row).await;
    }
}
