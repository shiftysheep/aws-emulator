// SPDX-License-Identifier: CC0-1.0

//! Which LISTING MODE a `ListConfigurationCheckOperations` continuation token belongs to,
//! driven over the wire.
//!
//! Every case goes through the real router (the harness `tests/all/application_lifecycle.rs`
//! owns), so the restJson1 routing, the boundary constraint validation, the handler and the
//! response serialization all run exactly as they do in the emulator binary. Nothing reaches
//! into `crate::state`: the records are the ones `StartConfigurationChecks` reported and the
//! sets a row expects are read off the listing itself.
//!
//! RULE under test: a `NextToken` names a position in ONE listing taken over ONE scope, and
//! the scope includes every request member that selects WHICH records the listing reports —
//! so the mode a token was handed out under resumes from it, while the other mode, which
//! reports a different set of the same application's runs, refuses it as a token it never
//! handed out (the 400 `ValidationException` this operation models) rather than applying its
//! key to records it names no position among and silently dropping the ones below it.
//!
//! The rows span what the rule generalises over: which of the two modes issued the token and
//! which it is presented to (both directions), how the resuming request spells the mode it
//! resumes in (named, and left to the member's declared default), and the page sizes a walk
//! of either mode is taken at — one record per page, a partial page, exactly the whole set,
//! past it, and the published `MaxResults` bound.
//!
//! Nothing here waits a fixed time: a started run ends at a stored due instant and nothing in
//! the emulator sleeps for one, so every wait LOOKS AGAIN until the condition holds or
//! [`SETTLE_DEADLINE`] passes, and no assertion is made about elapsed time.

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_com_amazonaws_ssmsap_ssmsap::ops::types::CONFIGURATION_CHECK_TYPE_VALUES;
use service_com_amazonaws_ssmsap_ssmsap::state::{MAX_PAGE_SIZE, OPERATION_STATUS_INPROGRESS};

use crate::application_lifecycle::{valid_registration, Emulator, Reply, REGION};
use crate::configuration_checks::{started, string_field};
use crate::database_arn_region_scope::wait_until_activated;
use crate::validation_message_rendering::{message, VALIDATION_EXCEPTION};

/// The application every row's records are started against.
const APPLICATION: &str = "hdb-token-listing-mode";

/// The path the listing is bound to (`smithy_query(query="operation",
/// operation="ListConfigurationCheckOperations")`).
const PATH: &str = "/list-configuration-check-operations";

/// `ConfigurationCheckOperationListingMode$ALL_OPERATIONS`, as the model spells it.
const ALL_OPERATIONS: &str = "ALL_OPERATIONS";

/// `ConfigurationCheckOperationListingMode$LATEST_PER_CHECK`, as the model spells it — and
/// the declared default of `ListConfigurationCheckOperationsInput$ListMode`.
const LATEST_PER_CHECK: &str = "LATEST_PER_CHECK";

/// How long a condition the clock owes is given to come about.
///
/// Generous on purpose: the condition is a stored due instant and nothing sleeps for one, so
/// every wait below looks again until it holds. All this bound is for is that a condition
/// which never comes fails instead of hanging; nothing asserts on elapsed time.
const SETTLE_DEADLINE: Duration = Duration::from_secs(120);

/// How long one look-again cycle pauses before reading again. Not a bound on anything.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// How many pages a walk follows before it gives up: a listing that handed out a token which
/// does not advance fails its case rather than looping forever.
const PAGE_LIMIT: usize = 64;

/// One listing request: `mode` left out spells no `ListMode` at all, which is how the
/// member's declared default is exercised.
async fn list(
    emulator: &Emulator,
    mode: Option<&str>,
    max_results: Option<i32>,
    token: Option<&str>,
) -> Reply {
    let mut body = serde_json::Map::new();
    body.insert("ApplicationId".to_string(), json!(APPLICATION));
    if let Some(mode) = mode {
        body.insert("ListMode".to_string(), json!(mode));
    }
    if let Some(max_results) = max_results {
        body.insert("MaxResults".to_string(), json!(max_results));
    }
    if let Some(token) = token {
        body.insert("NextToken".to_string(), json!(token));
    }
    emulator.send(PATH, Value::Object(body)).await
}

/// The `ConfigurationCheckOperations` of a listing reply.
fn listed(reply: &Reply) -> Vec<Value> {
    reply
        .member("ConfigurationCheckOperations")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

/// The `Id`s of some listed rows, in the order the listing reported them.
fn ids(rows: &[Value]) -> Vec<String> {
    rows.iter().map(|row| string_field(row, "Id")).collect()
}

/// The `NextToken` a reply handed out, absent when it reported the last page.
fn next_token(reply: &Reply) -> Option<String> {
    reply
        .member("NextToken")
        .and_then(Value::as_str)
        .map(str::to_string)
}

/// Follow one mode's pages to exhaustion at `max_results` records per page, and answer the
/// ids in the order the pages reported them.
async fn walk(
    emulator: &Emulator,
    mode: Option<&str>,
    max_results: Option<i32>,
    case: &str,
) -> Vec<String> {
    let mut seen: Vec<String> = Vec::new();
    let mut token: Option<String> = None;
    for page in 0..PAGE_LIMIT {
        let reply = list(emulator, mode, max_results, token.as_deref()).await;
        assert_eq!(
            reply.status, 200,
            "case {case:?} page {page}: expected 200, got {reply:?}"
        );
        let rows = listed(&reply);
        if let Some(limit) = max_results {
            assert!(
                rows.len() <= limit as usize,
                "case {case:?} page {page}: expected at most {limit} records, got {}",
                rows.len()
            );
        }
        seen.extend(ids(&rows));
        token = next_token(&reply);
        if token.is_none() {
            return seen;
        }
    }
    panic!("case {case:?}: the listing handed out tokens for more than {PAGE_LIMIT} pages");
}

/// Start `checks` against the application and answer the ids of the runs the start reported.
async fn start(emulator: &Emulator, checks: &[&str], case: &str) -> Vec<String> {
    let reply = emulator
        .start_checks(json!({"ApplicationId": APPLICATION, "ConfigurationCheckIds": checks}))
        .await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: expected 200 from StartConfigurationChecks, got {reply:?}"
    );
    let runs = started(&reply);
    assert_eq!(
        runs.len(),
        checks.len(),
        "case {case:?}: expected one run per requested check, got {runs:?}"
    );
    ids(&runs)
}

/// Look at the listing until every run the application holds carries a terminal status, so a
/// check can be started again and the sets below cannot change under the rows.
async fn wait_until_settled(emulator: &Emulator, expected: usize, case: &str) {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let reply = list(emulator, Some(ALL_OPERATIONS), None, None).await;
        assert_eq!(
            reply.status, 200,
            "case {case:?}: expected 200 from the listing, got {reply:?}"
        );
        let rows = listed(&reply);
        let settled = rows.len() == expected
            && rows
                .iter()
                .all(|row| string_field(row, "Status") != OPERATION_STATUS_INPROGRESS);
        if settled {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {expected} settled runs, got {rows:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The emulator the rows are driven against: one registered application with TWO rounds of
/// the same two checks run against it, so `ALL_OPERATIONS` reports every run while
/// `LATEST_PER_CHECK` reports the second round alone — two record sets over one key order,
/// each holding more than one record, which is what a token of either mode names a position
/// in.
///
/// Answers the ids each mode reports, both in the listing's `Id` order.
async fn fixture() -> (Emulator, Vec<String>, Vec<String>) {
    assert!(
        CONFIGURATION_CHECK_TYPE_VALUES.len() >= 2,
        "the rows need two distinct checks, the model's catalogue holds {}",
        CONFIGURATION_CHECK_TYPE_VALUES.len()
    );
    let checks = [
        CONFIGURATION_CHECK_TYPE_VALUES[0],
        CONFIGURATION_CHECK_TYPE_VALUES[1],
    ];

    let emulator = Emulator::new();
    let registration = emulator
        .send(
            "/register-application",
            valid_registration(APPLICATION, "HANA"),
        )
        .await;
    assert_eq!(
        registration.status, 200,
        "expected 200 from RegisterApplication, got {registration:?}"
    );
    wait_until_activated(&emulator, "the fixture", REGION, APPLICATION).await;

    // A check that is still running cannot be started again, so the first round is waited
    // out before the second. That makes the second round the latest run of each check.
    let first_round = start(&emulator, &checks, "the first round").await;
    wait_until_settled(&emulator, first_round.len(), "the first round").await;
    let second_round = start(&emulator, &checks, "the second round").await;
    wait_until_settled(
        &emulator,
        first_round.len() + second_round.len(),
        "the second round",
    )
    .await;

    let every = walk(&emulator, Some(ALL_OPERATIONS), None, ALL_OPERATIONS).await;
    let latest = walk(&emulator, Some(LATEST_PER_CHECK), None, LATEST_PER_CHECK).await;

    // The row is only about something if the two modes report DIFFERENT sets: the collapsed
    // one holds the second round alone, so every record of the first round is one that a
    // walk resuming a collapsed token under the other mode could silently drop.
    let every_set: BTreeSet<&String> = every.iter().collect();
    let latest_set: BTreeSet<&String> = latest.iter().collect();
    assert_eq!(
        latest_set,
        second_round.iter().collect::<BTreeSet<&String>>(),
        "expected {LATEST_PER_CHECK:?} to report the latest run of each check, got {latest:?}"
    );
    assert!(
        latest_set.is_subset(&every_set) && latest_set.len() < every_set.len(),
        "expected the collapsed set to be a strict subset of every run, got {latest:?} inside \
         {every:?}"
    );
    assert!(
        latest.len() >= 2,
        "every row needs each mode to hold at least two records, got {latest:?}"
    );

    (emulator, every, latest)
}

/// Every page size the walks are taken at: one record per page, a partial page, exactly the
/// whole set, one past it, and the published `MaxResults` bound.
fn page_sizes(total: usize) -> Vec<Option<i32>> {
    vec![
        Some(1),
        Some(2),
        Some(total as i32),
        Some(total as i32 + 1),
        Some(MAX_PAGE_SIZE),
        None,
    ]
}

/// RULE: a token of this listing belongs to the listing mode it was handed out under — that
/// mode resumes from it, and the other mode refuses it as a token it never handed out rather
/// than resuming a position among records it names none in.
#[tokio::test]
async fn a_token_resumes_only_the_listing_mode_it_was_issued_under() {
    let (emulator, every, latest) = fixture().await;

    for (issuer, other, issued, reported) in [
        (LATEST_PER_CHECK, ALL_OPERATIONS, &latest, &every),
        (ALL_OPERATIONS, LATEST_PER_CHECK, &every, &latest),
    ] {
        let case = format!("a token of {issuer} presented to {other}");

        // A token the issuing mode hands out, one record in.
        let first = list(&emulator, Some(issuer), Some(1), None).await;
        assert_eq!(
            first.status, 200,
            "case {case:?}: expected 200 from {issuer}, got {first:?}"
        );
        assert_eq!(
            ids(&listed(&first)),
            issued[..1].to_vec(),
            "case {case:?}: expected the first record of {issuer}, got {first:?}"
        );
        let token = next_token(&first).unwrap_or_else(|| {
            panic!("case {case:?}: expected {issuer} to hand out a token, got {first:?}")
        });

        // The mode that issued it resumes from it, at the very next record.
        let resumed = list(&emulator, Some(issuer), Some(1), Some(&token)).await;
        assert_eq!(
            resumed.status, 200,
            "case {case:?}: a mode resumes from its own token, got {resumed:?}"
        );
        assert_eq!(
            ids(&listed(&resumed)),
            issued[1..2].to_vec(),
            "case {case:?}: expected the record after the first of {issuer}, got {resumed:?}"
        );

        // The other mode does not: it reports a different set of the same application's
        // runs, so the key names a position among records it is not a position in.
        let refused = list(&emulator, Some(other), None, Some(&token)).await;
        assert_eq!(
            refused.status, 400,
            "case {case:?}: expected 400, got {refused:?}"
        );
        assert_eq!(
            refused.code(),
            VALIDATION_EXCEPTION,
            "case {case:?}: expected {VALIDATION_EXCEPTION}, got {refused:?}"
        );
        let expected = format!("NextToken {token} is not a valid pagination token");
        let stated = message(&refused);
        assert_eq!(
            stated, expected,
            "case {case:?}: expected {expected:?}, got {stated:?}"
        );

        // And the refusal left that mode reporting every record it holds, exactly once and in
        // the listing's `Id` order, whatever page size it is walked at.
        for max_results in page_sizes(reported.len()) {
            let walked = walk(&emulator, Some(other), max_results, &case).await;
            assert_eq!(
                &walked, reported,
                "case {case:?} at MaxResults {max_results:?}: expected every record of {other} \
                 exactly once, got {walked:?}"
            );
            let mut sorted = walked.clone();
            sorted.sort();
            assert_eq!(
                walked, sorted,
                "case {case:?} at MaxResults {max_results:?}: expected the listing's Id order, \
                 got {walked:?}"
            );
        }
    }
}

/// RULE, the other side of the same one: what a token is bound to is the mode the listing was
/// TAKEN in, not how the request spelled it — so a request that leaves `ListMode` to its
/// declared default and one that names that default are one scope, and either resumes the
/// other's token.
#[tokio::test]
async fn the_declared_default_and_the_mode_spelled_out_are_one_scope() {
    let (emulator, _every, latest) = fixture().await;

    for (issuer, resumer) in [
        (None, Some(LATEST_PER_CHECK)),
        (Some(LATEST_PER_CHECK), None),
    ] {
        let case = format!("a token of ListMode {issuer:?} resumed with ListMode {resumer:?}");

        let first = list(&emulator, issuer, Some(1), None).await;
        assert_eq!(
            first.status, 200,
            "case {case:?}: expected 200, got {first:?}"
        );
        let token = next_token(&first)
            .unwrap_or_else(|| panic!("case {case:?}: expected a token, got {first:?}"));

        let resumed = list(&emulator, resumer, None, Some(&token)).await;
        assert_eq!(
            resumed.status, 200,
            "case {case:?}: expected 200, got {resumed:?}"
        );
        assert_eq!(
            ids(&listed(&resumed)),
            latest[1..].to_vec(),
            "case {case:?}: expected every record after the first, got {resumed:?}"
        );
    }
}
