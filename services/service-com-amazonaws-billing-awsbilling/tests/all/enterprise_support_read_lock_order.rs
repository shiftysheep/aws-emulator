// SPDX-License-Identifier: CC0-1.0

//! Billing's three Enterprise Support reads refuse a caller that is not a
//! designated primary payer of the Enterprise Support profile WITHOUT holding
//! Billing's own store while they resolve, out of the Amazon Web Services
//! Support store, the subscription that decision turns on.
//!
//! Whether the caller is a designated primary payer is two facts in two
//! services: the account that pays for the consolidated billing family, which
//! Billing holds, and whether that account is subscribed to Enterprise Support,
//! which the Support service holds — a Premium Support subscription is bought
//! outside both APIs. The decision reads them one store at a time, the Support
//! store first and Billing's only after it is released, so neither service's
//! store is ever locked inside the other's critical section and two callers
//! taking them from opposite ends cannot wedge each other.
//!
//! The rows span the class the rule generalises over: every read of the profile
//! (the two gets and the paginated list), the requests each one takes — a closed
//! billing month, a much earlier one, the current month and a future one (months
//! the read would refuse as not past, were the caller allowed to ask at all),
//! plus the list's account filter and page size — and, for the boundary itself,
//! which of the two facts is missing.
//!
//! Both stores are reached from ONE engine the way `core/router/src/lib.rs`
//! mounts them, and this crate's own test target already links both service
//! crates (the Support store is where `crate::billing_views::set_support_plan`
//! writes), so the suite reads them here rather than in the router's one test
//! target, which links every service crate of the workspace and has to stay
//! inside the link budget the merge gate enforces.
//!
//! The harness (`call`, `error_code`, `ENTERPRISE_SUPPORT_PLAN`, `PRIMARY_ARN`)
//! is the one `billing_views.rs` owns.

use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_billing_awsbilling::state::NOT_A_DESIGNATED_PRIMARY_PAYER;
use service_com_amazonaws_billing_awsbilling::ComAmazonawsBillingAwsbillingState;
use service_com_amazonaws_support_awssupport_20130415::state as support_state;
use smithy_server_runtime::MultiServiceRouter;

use crate::billing_views::{call, error_code, ENTERPRISE_SUPPORT_PLAN, PRIMARY_ARN};

/// An account that is not the caller: the payer of the consolidated billing
/// family in the worlds where the caller pays for nobody.
const OTHER_PAYER_ACCOUNT_ID: &str = "111122223333";

/// A second 12-digit account, for the list read's `accountId` filter.
const MEMBER_ACCOUNT_ID: &str = "123456789012";

/// A Premium Support plan that does NOT put the account inside the Enterprise
/// Support profile, in a spelling the Support service's own
/// `normalize_support_plan` recognises.
const BUSINESS_SUPPORT_PLAN: &str = "business";

/// The Billing read the probe drives: it answers from Billing's own store and
/// reaches no other service's, so a probe left unanswered is a probe that
/// cannot take Billing's lock.
const PROBE_OPERATION: &str = "GetBillingView";

/// How many probes must be served while a refused read waits for the Support
/// store.
///
/// One alone could be served before that read has even reached Billing's
/// store, so a run of them is what pins the rule; each probe is an in-process
/// call, so the run costs milliseconds even on a loaded host.
const PROBES: usize = 64;

/// How long any wait here may take before the test calls it stuck.
///
/// Every step it bounds is a handful of in-process calls, so this is orders of
/// magnitude more room than the busiest host needs: it is here only to turn a
/// lock cycle into a named failure instead of a hung test.
const DEADLINE: Duration = Duration::from_secs(120);

/// Billing and the Support service on ONE engine, as `core/router/src/lib.rs`
/// mounts them, with the consolidated billing family paid for by
/// `payer_account_id` and the account holding the Premium Support subscription
/// `support_plan` (`None` for an account that holds none, which is what a new
/// Amazon Web Services account has).
fn emulator(
    payer_account_id: &str,
    support_plan: Option<&str>,
) -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(service_com_amazonaws_billing_awsbilling::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(
        service_com_amazonaws_support_awssupport_20130415::EmulatedService::new(Arc::clone(&engine)),
    );
    {
        let state = engine.state::<ComAmazonawsBillingAwsbillingState>();
        let mut state = state.lock();
        state.billing_family_management_account_id = payer_account_id.to_string();
    }
    {
        let support = support_state::service_state(&*engine)
            .expect("the Support store is reachable from the shared engine");
        support.lock().support_plan = support_plan.map(str::to_string);
    }
    (router, engine)
}

/// The sentence a refusal stated.
fn message(body: &Value) -> String {
    body.get("message")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// A current-thread runtime, for a thread that drives the emulator in-process.
fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .build()
        .expect("a current-thread runtime builds")
}

/// The `YYYY-MM` billing month `offset` whole months from the current one, on
/// the UTC civil calendar — so a row can name a month the reads answer for and
/// one they do not, whenever this suite runs.
fn month_from_now(offset: i32) -> String {
    let rendered = ::aws_smithy_types::DateTime::from(SystemTime::now())
        .fmt(::aws_smithy_types::date_time::Format::DateTime)
        .expect("the clock renders");
    let year: i32 = rendered[0..4].parse().expect("a four-digit year");
    let month: i32 = rendered[5..7].parse().expect("a two-digit month");
    let index = year * 12 + (month - 1) + offset;
    format!("{:04}-{:02}", index.div_euclid(12), index.rem_euclid(12) + 1)
}

/// Every read of the Enterprise Support profile, with the requests to drive it.
///
/// Source: the three operations of this service whose output is the profile's
/// own data, `smithy_query(query="digest",
/// model_path="services/service-com-amazonaws-billing-awsbilling/smithy-model/com-amazonaws-billing-awsbilling.json")`.
/// The rule is about WHO is asking, so the requests span the months a read
/// answers for and the months it does not, and the list read's own filter and
/// page size besides.
fn enterprise_support_reads() -> Vec<(&'static str, Vec<(String, Value)>)> {
    let months = [
        ("a closed billing month", "2024-03".to_string()),
        ("a much earlier closed month", "2019-12".to_string()),
        ("the current month", month_from_now(0)),
        ("a future month", month_from_now(1)),
    ];
    [
        "GetEnterpriseSupportContractDetails",
        "GetEnterpriseSupportChargeSummary",
        "ListEnterpriseSupportLinkedAccountCharges",
    ]
    .into_iter()
    .map(|operation| {
        let mut requests: Vec<(String, Value)> = months
            .iter()
            .map(|(what, month)| {
                (
                    format!("{operation} for {what}"),
                    json!({ "billingMonth": month }),
                )
            })
            .collect();
        if operation == "ListEnterpriseSupportLinkedAccountCharges" {
            requests.push((
                format!("{operation} filtered to one linked account"),
                json!({ "billingMonth": "2024-03", "accountId": MEMBER_ACCOUNT_ID }),
            ));
            requests.push((
                format!("{operation} with the smallest page"),
                json!({ "billingMonth": "2024-03", "maxResults": 1 }),
            ));
        }
        (operation, requests)
    })
    .collect()
}

/// The account classes the gate refuses: each missing one of the two facts that
/// make a designated primary payer, and one missing both.
fn refused_accounts() -> Vec<(&'static str, &'static str, Option<&'static str>)> {
    vec![
        (
            "the family's payer account, holding no Premium Support subscription",
            ::engine::emulator_account_id(),
            None,
        ),
        (
            "the family's payer account, subscribed to another Support profile",
            ::engine::emulator_account_id(),
            Some(BUSINESS_SUPPORT_PLAN),
        ),
        (
            "an Enterprise Support subscriber that pays for nobody",
            OTHER_PAYER_ACCOUNT_ID,
            Some(ENTERPRISE_SUPPORT_PLAN),
        ),
        (
            "an account that pays for nobody and holds no subscription",
            OTHER_PAYER_ACCOUNT_ID,
            None,
        ),
    ]
}

#[tokio::test]
async fn every_enterprise_support_read_refuses_a_caller_that_is_not_a_designated_primary_payer() {
    for (world, payer_account_id, support_plan) in refused_accounts() {
        let (router, _engine) = emulator(payer_account_id, support_plan);
        for (operation, requests) in enterprise_support_reads() {
            for (request_case, body) in requests {
                let case = format!("{world}: {request_case}");
                let (status, got) = call(&router, operation, &body).await;
                assert_eq!(
                    (status, error_code(&got).as_str()),
                    (403, "AccessDeniedException"),
                    "case {case:?}: expected 403 AccessDeniedException, got {status} {got:?}"
                );
                assert_eq!(
                    message(&got),
                    NOT_A_DESIGNATED_PRIMARY_PAYER,
                    "case {case:?}: expected the refusal sentence, got {:?}",
                    message(&got)
                );
            }
        }
    }
}

#[tokio::test]
async fn a_designated_primary_payer_is_never_refused_on_this_boundary() {
    // The control for the rule above: the boundary is about the designated
    // primary payer, so the account that pays for the family AND holds the
    // profile's subscription is answered — or refused for the month it asked
    // about, never for who it is.
    let (router, _engine) = emulator(
        ::engine::emulator_account_id(),
        Some(ENTERPRISE_SUPPORT_PLAN),
    );
    for (operation, requests) in enterprise_support_reads() {
        for (case, body) in requests {
            let (status, got) = call(&router, operation, &body).await;
            assert_ne!(
                (status, error_code(&got).as_str()),
                (403, "AccessDeniedException"),
                "case {case:?}: a designated primary payer is not refused the profile's own \
                 data, got {status} {got:?}"
            );
        }
    }
}

/// Drive one refused read while this test holds the store its refusal must read
/// the account's subscription from, and assert Billing's own store stays
/// reachable for every other caller meanwhile.
fn assert_refusal_leaves_the_billing_store_reachable(case: &str, operation: &str, body: &Value) {
    let (router, engine) = emulator(OTHER_PAYER_ACCOUNT_ID, None);
    let support = support_state::service_state(&*engine)
        .expect("the Support store is reachable from the shared engine");

    // The other service's store, held for as long as this guard lives: the
    // refused read below cannot decide the boundary until it is released.
    let support_guard = support.lock();

    let (read_started, read_starting) = mpsc::channel();
    let (read_answered, read_answering) = mpsc::channel();
    let read_router = router.clone();
    let read_operation = operation.to_string();
    let read_body = body.clone();
    let reader = thread::spawn(move || {
        let runtime = runtime();
        read_started.send(()).expect("the test awaits the start");
        let answer = runtime.block_on(call(&read_router, &read_operation, &read_body));
        read_answered.send(answer).expect("the test awaits the answer");
    });
    read_starting
        .recv_timeout(DEADLINE)
        .unwrap_or_else(|_| panic!("case {case:?}: the refused read never started"));

    // THE RULE: the read reaches for the subscription in the other service's
    // store BEFORE it takes a guard of Billing's own, so while it waits there
    // every other caller of Billing is still served.
    let (probes_done, probing) = mpsc::channel();
    let probe_router = router.clone();
    let prober = thread::spawn(move || {
        let runtime = runtime();
        for probe in 0..PROBES {
            let (status, got) = runtime.block_on(call(
                &probe_router,
                PROBE_OPERATION,
                &json!({ "arn": PRIMARY_ARN }),
            ));
            assert_eq!(
                status, 200,
                "probe {probe}: expected Billing's store to answer {PROBE_OPERATION}, \
                 got {status} {got:?}"
            );
        }
        probes_done.send(()).expect("the test awaits the probes");
    });
    match probing.recv_timeout(DEADLINE) {
        Ok(()) => {}
        Err(RecvTimeoutError::Timeout) => panic!(
            "case {case:?}: expected Billing's store to stay reachable while the refused read \
             resolved the account's subscription from the other service's store, but \
             {PROBE_OPERATION} was still waiting for it after {DEADLINE:?}"
        ),
        Err(RecvTimeoutError::Disconnected) => {
            panic!("case {case:?}: a probe failed; its own assertion says which")
        }
    }

    // Releasing the other store lets the boundary be decided: the read answers
    // the 403 it was always going to.
    drop(support_guard);
    let (status, got) = read_answering
        .recv_timeout(DEADLINE)
        .unwrap_or_else(|_| panic!("case {case:?}: the refused read never answered"));
    assert_eq!(
        (status, error_code(&got).as_str()),
        (403, "AccessDeniedException"),
        "case {case:?}: expected 403 AccessDeniedException, got {status} {got:?}"
    );
    assert_eq!(
        message(&got),
        NOT_A_DESIGNATED_PRIMARY_PAYER,
        "case {case:?}: expected the refusal sentence, got {:?}",
        message(&got)
    );

    reader.join().expect("the reader thread finished");
    prober.join().expect("the prober thread finished");
}

#[test]
fn no_enterprise_support_read_holds_the_billing_store_while_it_reads_the_support_store() {
    for (operation, requests) in enterprise_support_reads() {
        // One request per read is enough for the lock order — which pair of
        // stores a read takes does not depend on the month it was asked about,
        // and every request of every read is refused the same way in the table
        // above.
        let (case, body) = requests
            .into_iter()
            .next()
            .expect("every read has at least one request");
        assert_refusal_leaves_the_billing_store_reachable(&case, operation, &body);
    }
}
