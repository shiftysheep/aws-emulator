// SPDX-License-Identifier: CC0-1.0

//! The ONE rendering of the modelled `Revision` wire value, driven end to end over the wire
//! through both output paths of `UpdateBenefitApplication`.
//!
//! Every assertion goes through the real request path — the shared
//! [`crate::benefit_application_lifecycle::Harness`], i.e. `MultiServiceRouter::dispatch`
//! with `awsJson1_0` bodies, `POST /` and `X-Amz-Target:
//! PartnerCentralBenefitsService.<Operation>`.
//!
//! The rule under test: the `Revision` an answer carries is produced by this crate's single
//! rendering of that member (`crate::state::revision_text`, which
//! `BenefitApplication::revision_text` and the revision a replayed write carries both go
//! through) — the same rendering the optimistic-concurrency gate compares a request's
//! `Revision` against — so the revision a write hands back is exactly the revision the next
//! write may echo, whichever path reported it.
//!
//! The rows span what the rule generalises over rather than one call: both catalogs this
//! service holds, a revision advanced far enough that its rendering crosses from one digit
//! to two, an update that applied nothing (which reports the revision the record already
//! held), and both of the update's output paths — the applied path and the `ClientToken`
//! replay path, replayed only after later writes have moved the record on, so the revision
//! it reports is the one its own write produced rather than the current one. Every expected
//! value is read out of the live store through that single rendering, so a change to it
//! changes what each row must answer.

use serde_json::{json, Value};
use service_com_amazonaws_partnercentralbenefits_partnercentralbenefitsservice::state::{
    revision_text, service_state, MAX_APPLIED_WRITE_HISTORY, SEEDED_CATALOGS,
};

use crate::benefit_application_lifecycle::{text, Harness};

/// The operation whose two output paths the rows below drive.
const OPERATION: &str = "UpdateBenefitApplication";

/// How many accepted updates each row applies after the create, so the revision reported is
/// rendered from a two-digit number as well as from the create's single-digit one.
const BUMPS: usize = 11;

/// Every write a row makes — the [`BUMPS`] updates, the one that applies nothing and the one
/// that echoes the last reported revision back into the gate — has to stay in the
/// application's own write history, or the replays below would be new requests rather than
/// retries of those writes.
const _: () = assert!(BUMPS + 2 <= MAX_APPLIED_WRITE_HISTORY);

/// The `Revision` text this crate's single rendering produces for the stored application
/// `identifier` of `catalog`, read out of this harness's own store.
///
/// Both halves of that rendering are asserted to agree here — the accessor every report of
/// a stored record goes through, and the rendering of the bare revision number it delegates
/// to, which is what a replayed write carries — so every row below compares a response
/// against the one piece of code that produces the member.
fn stored_revision_text(harness: &Harness, case: &str, catalog: &str, identifier: &str) -> String {
    let state = service_state(&**harness.engine())
        .expect("the in-memory engine carries this service's state");
    let store = state.lock();
    let application = store
        .application(catalog, identifier)
        .unwrap_or_else(|| panic!("case {case:?}: {identifier:?} names no stored application"));
    let through_accessor = application.revision_text();
    let rendered = revision_text(application.revision);
    assert_eq!(
        through_accessor, rendered,
        "case {case:?}: the accessor and the rendering it delegates to must agree, got \
         {through_accessor:?} and {rendered:?}"
    );
    through_accessor
}

/// The `Revision` text the same rendering produces for the write `client_token` was spent
/// on, read off the stored application's own write record — what a replay of that token has
/// to report however far the record has moved on since.
fn recorded_revision_text(
    harness: &Harness,
    case: &str,
    catalog: &str,
    identifier: &str,
    client_token: &str,
) -> String {
    let state = service_state(&**harness.engine())
        .expect("the in-memory engine carries this service's state");
    let store = state.lock();
    let application = store
        .application(catalog, identifier)
        .unwrap_or_else(|| panic!("case {case:?}: {identifier:?} names no stored application"));
    let applied = application
        .applied_writes
        .iter()
        .find(|write| write.operation == OPERATION && write.client_token == client_token)
        .unwrap_or_else(|| {
            panic!("case {case:?}: the store records no {OPERATION} of {client_token:?}")
        });
    revision_text(applied.revision)
}

/// One `UpdateBenefitApplication` request that gives the application `description`.
fn update_body(catalog: &str, id: &str, revision: &str, token: &str, description: &str) -> Value {
    json!({
        "Catalog": catalog,
        "ClientToken": token,
        "Identifier": id,
        "Revision": revision,
        "Description": description,
    })
}

/// The description the update of row `row`'s `bump`-th write stores, distinct per write so
/// each one actually changes the record and moves its revision.
fn description(bump: usize) -> String {
    format!("the revision-rendering probe, write {bump}")
}

/// Both output paths of the update report the `Revision` the one rendering produces, the
/// read reports that same text, and the gate accepts it back on the next write.
#[tokio::test]
async fn every_update_path_reports_the_revision_the_one_rendering_produces() {
    let harness = Harness::new();

    for (row, catalog) in SEEDED_CATALOGS.iter().enumerate() {
        let row_case = format!("the catalog {catalog:?}");
        let benefit_id = text(&row_case, &harness.active_benefit_of(catalog).await, "Id");
        let created = harness
            .create(
                &row_case,
                &json!({
                    "Catalog": catalog,
                    "ClientToken": format!("revision-text-seed-{row}"),
                    "BenefitIdentifier": benefit_id,
                    "Name": "an application the revision rendering is asserted on",
                }),
            )
            .await;
        let id = text(&row_case, &created, "Id");
        let mut revision = text(&row_case, &created, "Revision");
        let stored = stored_revision_text(&harness, &row_case, catalog, &id);
        assert_eq!(
            revision, stored,
            "case {row_case:?}: expected the create to report the stored record's rendering \
             {stored:?}, got {revision:?}"
        );

        // Each accepted update is remembered with the request it was spent on, so the
        // replay path can be driven below once later writes have moved the record on.
        let mut replays: Vec<(String, Value)> = Vec::new();
        for bump in 0..BUMPS {
            let case = format!("{row_case}, write {bump} from revision {revision:?}");
            let token = format!("revision-text-{row}-{bump}");
            // The `Revision` this request names is the text the PREVIOUS answer reported:
            // the gate accepting it is the round trip the rule is about.
            let body = update_body(catalog, &id, &revision, &token, &description(bump));
            let out = harness.ok(&case, OPERATION, &body).await;
            let reported = text(&case, &out, "Revision");
            let expected = stored_revision_text(&harness, &case, catalog, &id);
            assert_eq!(
                reported, expected,
                "case {case:?}: expected the applied path to report the one rendering \
                 {expected:?}, got {reported:?}"
            );
            let read = harness.get_in(&case, catalog, &id).await;
            let read_back = text(&case, &read, "Revision");
            assert_eq!(
                read_back, reported,
                "case {case:?}: expected the read to report the same text as the update, got \
                 {read_back:?} after {reported:?}"
            );
            replays.push((token, body));
            revision = reported;
        }

        // The row advanced the revision past a single digit, so the rendering above was
        // asserted on a multi-digit number as well as on the create's single-digit one.
        assert!(
            revision.len() > 1,
            "case {row_case:?}: the row must advance the revision past one digit, got \
             {revision:?}"
        );

        // A write that applies nothing — the same description the last accepted write
        // stored — reports the revision the record already holds, through the same
        // rendering.
        let case = format!("{row_case}, a write that applies nothing");
        let out = harness
            .ok(
                &case,
                OPERATION,
                &update_body(
                    catalog,
                    &id,
                    &revision,
                    &format!("revision-text-unchanged-{row}"),
                    &description(BUMPS - 1),
                ),
            )
            .await;
        let reported = text(&case, &out, "Revision");
        let expected = stored_revision_text(&harness, &case, catalog, &id);
        assert_eq!(
            reported, expected,
            "case {case:?}: expected the unchanged write to report the one rendering \
             {expected:?}, got {reported:?}"
        );
        assert_eq!(
            reported, revision,
            "case {case:?}: a write that applied nothing must report the revision it was \
             given, got {reported:?} for {revision:?}"
        );

        // The replay path, driven for every write of this row now that the record has moved
        // well past each of them: a replay reports the revision ITS write produced, rendered
        // by the same code.
        for (token, body) in &replays {
            let case = format!("{row_case}, the replay of {token:?}");
            let out = harness.ok(&case, OPERATION, body).await;
            let reported = text(&case, &out, "Revision");
            let expected = recorded_revision_text(&harness, &case, catalog, &id, token);
            assert_eq!(
                reported, expected,
                "case {case:?}: expected the replay path to report the one rendering \
                 {expected:?}, got {reported:?}"
            );
            let current = stored_revision_text(&harness, &case, catalog, &id);
            assert_eq!(
                current, revision,
                "case {case:?}: a replay must apply nothing, so the record must still be at \
                 {revision:?}, got {current:?}"
            );
        }

        // The last text any of those answers reported is still what the gate accepts: one
        // more update naming it succeeds and moves the record on.
        let case = format!("{row_case}, the gate accepting the reported revision {revision:?}");
        let out = harness
            .ok(
                &case,
                OPERATION,
                &update_body(
                    catalog,
                    &id,
                    &revision,
                    &format!("revision-text-echo-{row}"),
                    "the revision-rendering probe, echoed back into the gate",
                ),
            )
            .await;
        let reported = text(&case, &out, "Revision");
        let expected = stored_revision_text(&harness, &case, catalog, &id);
        assert_eq!(
            reported, expected,
            "case {case:?}: expected the one rendering {expected:?}, got {reported:?}"
        );
        assert_ne!(
            reported, revision,
            "case {case:?}: a write that changed the record must move the revision on from \
             {revision:?}"
        );
    }
}
