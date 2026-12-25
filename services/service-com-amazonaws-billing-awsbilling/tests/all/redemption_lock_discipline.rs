// SPDX-License-Identifier: CC0-1.0

//! The lock discipline a promotional-code redemption follows, end to end over the
//! awsJson1_0 wire.
//!
//! The RULE under test: serving one request holds ONE service's store at a time — a
//! handler that reaches another service's store reads or writes it under that store's own
//! guard and locks this service's own store around it, never across it. `RedeemCredits` is
//! the one path of this crate that WRITES another service's store (the promotional credit
//! code registry the service that ISSUES the codes owns), so it asks the ledger whether it
//! has room, releases it, spends the code, and takes the ledger again to mint the credit.
//!
//! Two readings of the rule are asserted here:
//!
//! * while a redemption waits for the credit-code registry another caller holds, this
//!   service's ledger is FREE — every billing-only read made meanwhile is answered — and
//!   the redemption mints the promotion's credit once the registry is released; and
//! * a redemption whose ledger fills while it is inside that registry takes NOTHING: it is
//!   refused with the modeled server error, mints no credit, and hands the code back, so
//!   the issuer reports it redeemable again.
//!
//! Both are driven with the stores held by another caller on a thread of its own, in the
//! order that makes the observation deterministic: this service's store first, so the
//! redemption parks on it rather than racing for it, then the registry, so a redemption
//! that gets past this service's store waits at the code it has to spend — and waits there
//! holding whatever it still holds of the ledger.

use std::sync::mpsc;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use serde_json::Value;
use service_com_amazonaws_billing_awsbilling::state as billing_state;
use service_com_amazonaws_billing_awsbilling::ComAmazonawsBillingAwsbillingState;
use service_com_amazonaws_partnercentralbenefits_partnercentralbenefitsservice::state as partner_state;

use crate::redeem_credits::{error_code, now_millis, Emulator, Promotion, ACCOUNT_ID, DAY_MILLIS};

/// How long an answer is waited for before the test calls the request unanswered.
/// Generous on purpose: what is asserted is THAT a caller is answered while a redemption
/// is inside the credit-code registry, never how fast the host runs.
const PATIENCE: Duration = Duration::from_secs(30);

/// How many billing-only reads are made while a redemption is parked inside the registry.
/// They are made one after another, each taking and releasing this service's store, so a
/// redemption that had not yet reached the registry when the first was made has reached it
/// well before the last — and a redemption holding the ledger across the registry would
/// leave every one of them unanswered.
const READS_WHILE_PARKED: usize = 5;

/// The currency the promotions of this emulator are denominated in
/// (`partner_state::ALLOCATION_CURRENCY`).
const CURRENCY_CODE: &str = "USD";

/// A code this emulator issued to nobody, which the warm-up below presents: it walks the
/// handler as far as the registry and spends nothing.
const WARM_UP_CODE: &str = "PROMONOTHINGISSUED";

/// This service's own store, as the handle the engine hands out.
type Ledger = engine::ServiceState<ComAmazonawsBillingAwsbillingState>;

/// One call of the emulator made on a thread of its own.
///
/// A handler waiting for a store's lock blocks the thread it runs on, so the thread making
/// the assertions can never be the thread the request under test runs on: each request
/// gets its own thread and its own current-thread runtime, and answers through a channel
/// the assertions wait on with a deadline.
struct InFlight<T> {
    /// Signalled by the request's thread once it is running, so the test knows the call is
    /// on its way before it goes on.
    started: mpsc::Receiver<()>,
    /// What the call was answered with.
    answered: mpsc::Receiver<T>,
}

/// `RedeemCredits` for `code`, in flight on a thread of its own.
fn redemption_in_flight(emulator: &Arc<Emulator>, code: &str) -> InFlight<(u16, Value)> {
    let (started_tx, started) = mpsc::channel();
    let (answered_tx, answered) = mpsc::channel();
    let emulator = Arc::clone(emulator);
    let code = code.to_string();
    std::thread::spawn(move || {
        let runtime = runtime();
        let _ = started_tx.send(());
        let answer = runtime.block_on(emulator.redeem(&code));
        let _ = answered_tx.send(answer);
    });
    InFlight { started, answered }
}

/// `GetCredits`, a read of THIS service's store and of nothing else, in flight on a thread
/// of its own.
fn read_in_flight(emulator: &Arc<Emulator>, case: &'static str) -> InFlight<Vec<Value>> {
    let (started_tx, started) = mpsc::channel();
    let (answered_tx, answered) = mpsc::channel();
    let emulator = Arc::clone(emulator);
    std::thread::spawn(move || {
        let runtime = runtime();
        let _ = started_tx.send(());
        let answer = runtime.block_on(emulator.credits(case));
        let _ = answered_tx.send(answer);
    });
    InFlight { started, answered }
}

/// A runtime for one request's own thread.
fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .build()
        .expect("a runtime for the request's own thread")
}

/// The promotion every case below redeems: a code of this account, worth a four-figure
/// amount, valid for a month from now.
fn promotion(emulator: &Emulator, code: &str) -> Promotion {
    emulator.issue_code(
        "AWS",
        0,
        code,
        ACCOUNT_ID,
        250_000,
        now_millis() + 30 * DAY_MILLIS,
    )
}

/// Walk each path the experiments below observe once with NOTHING held: the schemas a
/// request deserializes through and the store handles it resolves are resolved by the
/// first walk, so what an experiment observes afterwards is the locks a handler takes and
/// not the cost of that first walk. The warm-up redemption presents a code this emulator
/// issued to nobody, so it spends nothing.
fn warm_up(emulator: &Emulator) {
    let runtime = runtime();
    let (status, body) = runtime.block_on(emulator.redeem(WARM_UP_CODE));
    assert_eq!(
        status, 400,
        "the warm-up redemption must walk the handler as far as the credit-code registry, got \
         {status} with {body:?}"
    );
    let credits = runtime.block_on(emulator.credits("the warm-up read"));
    assert!(
        credits.is_empty(),
        "the warm-up must leave the ledger a fresh account holds, got {credits:?}"
    );
}

/// Put `count` credits in the ledger, the way the billing systems this emulator does not
/// run put AWS's own credits there: straight into the store, under its own guard, which is
/// released again when this returns.
fn fill_ledger(ledger: &Ledger, count: usize) {
    let mut store = ledger.lock();
    for index in 0..count {
        let amount = billing_state::CreditAmount {
            currency_code: CURRENCY_CODE.to_string(),
            currency_amount: "1.00".to_string(),
        };
        let stored = store.insert_credit(billing_state::Credit {
            credit_id: format!("9{index:0>6}"),
            account_id: ACCOUNT_ID.to_string(),
            credit_type: "Refund".to_string(),
            initial_amount: amount.clone(),
            remaining_amount: amount,
            estimated_amount: None,
            applicable_product_names: Vec::new(),
            description: "a credit AWS's billing systems issued".to_string(),
            start_date: SystemTime::now(),
            end_date: None,
            exhaust_date: None,
            application_type: None,
            shareable_accounts: Vec::new(),
            account_has_credit_sharing_enabled: None,
            credit_console_visibility: None,
            credit_sharing_type: None,
            cost_category_arn: None,
            rule_name: None,
            credit_status: None,
            purchase_type_applications: Vec::new(),
        });
        assert!(
            stored,
            "case \"filling the ledger\": entry {index} must be stored, up to the bound"
        );
    }
}

/// How many credits the ledger holds, and how many of them a promotional code earned.
fn ledger_counts(ledger: &Ledger) -> (usize, usize) {
    let store = ledger.lock();
    let promotional = store
        .credits
        .values()
        .filter(|credit| credit.credit_type == "Promotion")
        .count();
    (store.credits.len(), promotional)
}

/// A redemption inside the credit-code registry holds no guard of this service's ledger:
/// every billing-only read made while it waits there is answered, and the redemption mints
/// the promotion's credit once the registry is released.
#[test]
fn a_redemption_inside_the_code_registry_leaves_this_services_ledger_free() {
    let emulator = Arc::new(Emulator::new());
    let promotion = promotion(&emulator, "PROMOLOCKDISCIPLINE");
    let ledger = billing_state::service_state(&*emulator.engine)
        .expect("the in-memory engine carries the billing store's state");
    let registry = partner_state::service_state(&*emulator.engine)
        .expect("the in-memory engine carries the issuer's state");
    warm_up(&emulator);

    // This service's own store first, so the redemption parks on it rather than racing
    // this test for it; the registry next, so the redemption waits at the code it has to
    // spend once this service's store is released.
    let held_ledger = ledger.lock();
    let redemption = redemption_in_flight(&emulator, &promotion.code);
    redemption
        .started
        .recv_timeout(PATIENCE)
        .expect("the redemption's thread runs");
    let held_registry = registry.lock();
    drop(held_ledger);

    // With the redemption on its way to that code, a plain read of THIS service must
    // still be answered: a redemption that held this service's guard across the registry
    // would hold it until the registry was released, and every read would wait behind it.
    // The reads stop at the first one left unanswered: what it reports is already the
    // whole answer, and the ones after it would report the same.
    let mut reads: Vec<Result<Vec<Value>, mpsc::RecvTimeoutError>> = Vec::new();
    while reads.len() < READS_WHILE_PARKED {
        let read = read_in_flight(&emulator, "a read while a redemption spends a code")
            .answered
            .recv_timeout(PATIENCE);
        let answered = read.is_ok();
        reads.push(read);
        if !answered {
            break;
        }
    }

    // Still unanswered: the code it has to spend is held by this test, so what the reads
    // above were answered beside is a redemption parked inside the registry.
    let parked = redemption.answered.try_recv().is_err();

    // Released, so the redemption finishes whatever the reads answered.
    drop(held_registry);
    let (status, body) = redemption
        .answered
        .recv_timeout(PATIENCE)
        .expect("the redemption is answered once the registry is released");

    for (index, read) in reads.iter().enumerate() {
        let case = "a read while a redemption spends a code";
        let credits = read.as_ref().unwrap_or_else(|error| {
            panic!(
                "case {case:?} (read {index}): expected this service to answer a read while a \
                 redemption was inside the credit-code registry, got {error}"
            )
        });
        // Answered from the ledger as it stood: the credit a redemption mints is minted
        // after the code it spends is spent, and that code was held by this test.
        assert!(
            credits.is_empty(),
            "case {case:?} (read {index}): expected the ledger a fresh account holds, got \
             {credits:?}"
        );
    }
    assert!(
        parked,
        "case \"a read while a redemption spends a code\": the redemption must still have been \
         inside the credit-code registry this test held"
    );
    assert_eq!(
        status, 200,
        "case \"the registry released\": expected the redemption to be served, got {status} with \
         {body:?}"
    );

    // And what it served is a real redemption: the credit is in the ledger, and the issuer
    // reports the code as spent.
    let runtime = runtime();
    let credits = runtime.block_on(emulator.credits("the registry released"));
    assert_eq!(
        credits.len(),
        1,
        "case \"the registry released\": expected the promotion's credit in the ledger, got \
         {credits:?}"
    );
    let reported = runtime.block_on(emulator.issued_code_status("the registry released", &promotion));
    assert_eq!(
        reported,
        partner_state::ALLOCATION_STATUS_FULFILLED,
        "case \"the registry released\": the issuer must report the spent code as redeemed"
    );
}

/// A redemption whose ledger fills while it is inside the credit-code registry takes
/// nothing at all: it is refused with the modeled server error, mints no credit, and hands
/// the code back for when there is room again.
#[test]
fn a_redemption_the_ledger_fills_under_hands_the_code_back() {
    let emulator = Arc::new(Emulator::new());
    let promotion = promotion(&emulator, "PROMOLEDGERRACE");
    let ledger = billing_state::service_state(&*emulator.engine)
        .expect("the in-memory engine carries the billing store's state");
    let registry = partner_state::service_state(&*emulator.engine)
        .expect("the in-memory engine carries the issuer's state");
    warm_up(&emulator);

    // One place short of the bound, so the redemption below is admitted — and the place is
    // then taken while it is inside the registry.
    fill_ledger(&ledger, billing_state::MAX_CREDITS - 1);

    let held_ledger = ledger.lock();
    let redemption = redemption_in_flight(&emulator, &promotion.code);
    redemption
        .started
        .recv_timeout(PATIENCE)
        .expect("the redemption's thread runs");
    let held_registry = registry.lock();
    drop(held_ledger);

    // The ledger is free while the redemption is inside the registry, which is what lets
    // this last place be taken at all.
    read_in_flight(&emulator, "a ledger filling under a redemption")
        .answered
        .recv_timeout(PATIENCE)
        .expect("this service must answer a read while a redemption spends a code");
    fill_ledger(&ledger, billing_state::MAX_CREDITS);
    drop(held_registry);

    let (status, body) = redemption
        .answered
        .recv_timeout(PATIENCE)
        .expect("the redemption is answered once the registry is released");
    assert_eq!(
        (status, error_code(&body).as_str()),
        (500, "InternalServerException"),
        "case \"a ledger filling under a redemption\": expected the modeled server error, got \
         {status} with {body:?}"
    );

    // Nothing taken: no credit was minted, and the code is redeemable again.
    let (held, promotional) = ledger_counts(&ledger);
    assert_eq!(
        (held, promotional),
        (billing_state::MAX_CREDITS, 0),
        "case \"a ledger filling under a redemption\": the refused redemption must mint no \
         credit, got {held} credits of which {promotional} promotional"
    );
    let runtime = runtime();
    let reported =
        runtime.block_on(emulator.issued_code_status("a ledger filling under a redemption", &promotion));
    assert_eq!(
        reported,
        partner_state::ALLOCATION_STATUS_ACTIVE,
        "case \"a ledger filling under a redemption\": a redemption that minted nothing must hand \
         the code back, redeemable"
    );
}
