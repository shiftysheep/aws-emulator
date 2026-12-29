// SPDX-License-Identifier: CC0-1.0

//! How a stored pair of instants reaches the wire, over the awsJson1_0 wire, in
//! every read of this crate that reports a period on a modelled `Interval`
//! member.
//!
//! One rule, stated once in `crate::state::interval` and asserted here through
//! an operation of each read that calls it: a period this service holds as two
//! stored instants is reported as the modelled `Interval` carrying the earlier
//! instant on `startDateInclusive` and the later one on `endDateInclusive`, each
//! as the one timestamp projection of this crate renders a stored instant — so
//! no two reads can report one stored period two ways. The two reads of ONE
//! stored pair (`GetContractInformation` and `ListContracts`, both over a
//! contract's term) are asserted to report the very same member value, which is
//! the drift the single-site rule exists to prevent, and
//! `ListContractualInvestments` is asserted over the other stored pair this
//! crate projects, an outcome-based investment's attestation window.
//!
//! The rows differ along everything the rule generalises over: the width of the
//! period (a single instant, one day, one year, a decade), where it sits on the
//! clock (the epoch itself, the present, the end of this century), and the
//! resolution of its ends (whole seconds and a fraction of a second).
//!
//! A private pricing contract and the investment terms it awards are negotiated
//! with Amazon Web Services outside this API, so — as the suites for those reads
//! do — the cases put the records in state directly, through the same shared
//! engine the router hands every handler, and then read them back over the wire.
//! The harness (`call`, `standalone_emulator_with_engine`) is the one
//! `billing_views.rs` owns.

use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use aws_smithy_types::date_time::Format;
use aws_smithy_types::DateTime;
use serde_json::{json, Value};
use service_com_amazonaws_billing_awsbilling::state::{
    contract_arn, ContractualInvestment, ContractualInvestmentSummary, ContractualInvestmentTerms,
    OutcomeBasedTerms, PrivatePricingContract, INVESTMENT_TYPE_OUTCOME_BASED,
};
use service_com_amazonaws_billing_awsbilling::ComAmazonawsBillingAwsbillingState;

use crate::billing_views::{call, standalone_emulator_with_engine};

/// How far a reported instant may sit from the instant the store holds, in
/// seconds: the store reports instants on a seconds scale whose own resolution
/// at this distance from the epoch is finer than a microsecond but coarser than
/// a nanosecond — the tolerance `billing_view_segment_subsecond_instants.rs`
/// reads sub-second instants at.
const REPORTED_INSTANT_TOLERANCE: f64 = 1e-6;

/// One row: a period as the store holds it, on both of the stored pairs this
/// crate projects onto a modelled `Interval`.
struct Row {
    /// What the case is called in an assertion message.
    case: &'static str,
    /// The resource id the row's contract carries in its ARN.
    contract_id: &'static str,
    /// The inclusive ends of the period, as RFC 3339 UTC instants — read from
    /// the text below, so no expected value is computed by the code under test.
    start_inclusive: &'static str,
    end_inclusive: &'static str,
}

/// The table: one period per combination of width, place on the clock and
/// resolution.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a period of one instant",
            contract_id: "ppa-interval-instant",
            start_inclusive: "2026-06-30T12:00:00Z",
            end_inclusive: "2026-06-30T12:00:00Z",
        },
        Row {
            case: "a period of one day",
            contract_id: "ppa-interval-one-day",
            start_inclusive: "2024-02-29T00:00:00Z",
            end_inclusive: "2024-02-29T23:59:59Z",
        },
        Row {
            case: "a period of one year",
            contract_id: "ppa-interval-one-year",
            start_inclusive: "2025-01-01T00:00:00Z",
            end_inclusive: "2025-12-31T23:59:59Z",
        },
        Row {
            case: "a period of a decade",
            contract_id: "ppa-interval-decade",
            start_inclusive: "2020-01-01T00:00:00Z",
            end_inclusive: "2029-12-31T23:59:59Z",
        },
        Row {
            case: "a period opening at the epoch",
            contract_id: "ppa-interval-epoch",
            start_inclusive: "1970-01-01T00:00:00Z",
            end_inclusive: "1970-01-02T00:00:00Z",
        },
        Row {
            case: "a period reaching past the end of the century",
            contract_id: "ppa-interval-next-century",
            start_inclusive: "2099-12-31T00:00:00Z",
            end_inclusive: "2100-01-01T00:00:00Z",
        },
        Row {
            case: "a period whose ends carry a fraction of a second",
            contract_id: "ppa-interval-subsecond",
            start_inclusive: "2026-03-01T00:00:00.250Z",
            end_inclusive: "2026-03-01T00:00:00.750Z",
        },
    ]
}

/// An RFC 3339 UTC instant as the epoch seconds the modeled `Timestamp` carries
/// on the awsJson wire.
fn secs(rfc3339: &str) -> f64 {
    DateTime::from_str(rfc3339, Format::DateTime)
        .unwrap_or_else(|error| panic!("{rfc3339:?} is an instant: {error}"))
        .as_secs_f64()
}

/// The same instant as the `SystemTime` the store holds.
fn at(rfc3339: &str) -> SystemTime {
    UNIX_EPOCH + Duration::from_secs_f64(secs(rfc3339))
}

/// The investment summary id the row's contract records its terms under.
fn summary_id(row: &Row) -> String {
    format!("summary-{}", row.contract_id)
}

/// The one investment that summary awards.
fn investment_id(row: &Row) -> String {
    format!("outcome-{}", row.contract_id)
}

/// The row as a stored contract whose TERM is the row's period.
fn held_contract(row: &Row) -> PrivatePricingContract {
    PrivatePricingContract {
        arn: contract_arn(row.contract_id),
        term_start: at(row.start_inclusive),
        term_end: at(row.end_inclusive),
        contract_type: Some("Cross-Service".to_string()),
        associated: true,
        last_associated_at: Some(at(row.start_inclusive)),
        contract_document_id: format!("CTR-{}", row.contract_id),
        investment_accounts: vec!["111122223333".to_string()],
        contract_restrictions: Vec::new(),
        legal_entities: vec!["Example Holdings".to_string()],
    }
}

/// The row as a stored investment summary whose one outcome-based investment's
/// ATTESTATION WINDOW is the row's period.
fn held_summary(row: &Row) -> ContractualInvestmentSummary {
    ContractualInvestmentSummary {
        contract_arn: contract_arn(row.contract_id),
        investment_summary_id: summary_id(row),
        investment_name: format!("outcomes of {}", row.contract_id),
        investment_type: INVESTMENT_TYPE_OUTCOME_BASED.to_string(),
        max_allowed_disbursement: None,
        investments: vec![ContractualInvestment {
            investment_id: investment_id(row),
            currency_code: "USD".to_string(),
            terms: ContractualInvestmentTerms::OutcomeBased(OutcomeBasedTerms {
                outcome_description: format!("complete the {} outcome", row.contract_id),
                attestation_window_start: at(row.start_inclusive),
                attestation_window_end: at(row.end_inclusive),
                multipliers: Vec::new(),
                restriction_caps_minor: Vec::new(),
                disbursed_value_minor: 0,
            }),
        }],
    }
}

/// Put every record the table reads in state, asserting the store took each.
///
/// The agreements the store is provisioned with, and the investment terms they
/// award, are dropped first: the listings below then report the rows' own
/// records and nothing else.
fn seed(engine: &Arc<engine::InMemoryEngine>, table: &[Row]) {
    let state = engine.state::<ComAmazonawsBillingAwsbillingState>();
    let mut state = state.lock();
    state.private_pricing_contracts.clear();
    state.contractual_investments.clear();
    for row in table {
        let case = row.case;
        assert!(
            state.record_private_pricing_contract(held_contract(row)),
            "case {case:?}: the store must take the contract {:?}",
            row.contract_id
        );
        assert!(
            state.record_contractual_investment_summary(held_summary(row)),
            "case {case:?}: the store must take the investment summary {:?}",
            summary_id(row)
        );
    }
}

/// Assert `reported` is the modelled `Interval` the row's stored pair projects
/// to: both inclusive ends, each as the stored instant itself.
fn assert_reports_period(case: &str, member: &str, reported: &Value, row: &Row) {
    for (bound, wire, expected) in [
        ("start", "startDateInclusive", secs(row.start_inclusive)),
        ("end", "endDateInclusive", secs(row.end_inclusive)),
    ] {
        let actual = reported.get(wire).and_then(Value::as_f64);
        let actual = actual.unwrap_or_else(|| {
            panic!("case {case:?}: {member} carries a {bound} instant, got {reported}")
        });
        assert!(
            (actual - expected).abs() <= REPORTED_INSTANT_TOLERANCE,
            "case {case:?}: expected {member}'s inclusive {bound} at {expected}, got {actual}"
        );
    }
    // Both ends are `@required` and the shape carries nothing else, so the
    // projection reports exactly two members.
    let members = reported.as_object().unwrap_or_else(|| {
        panic!("case {case:?}: expected {member} to be a structure, got {reported}")
    });
    let mut names: Vec<&str> = members.keys().map(String::as_str).collect();
    names.sort_unstable();
    assert_eq!(
        names,
        vec!["endDateInclusive", "startDateInclusive"],
        "case {case:?}: expected {member} to carry exactly the interval's two ends, got {reported}"
    );
}

#[tokio::test]
async fn one_stored_period_is_one_modelled_interval_in_every_read_that_reports_one() {
    let (router, engine) = standalone_emulator_with_engine();
    let table = rows();
    seed(&engine, &table);

    // The listing of every contract the account is an eligible payer account of:
    // one answer, read once, that each row looks its own contract up in.
    let (status, listed) = call(&router, "ListContracts", &json!({})).await;
    assert_eq!(
        status, 200,
        "expected ListContracts to answer 200, got {status} {listed}"
    );
    let summaries = listed["items"]
        .as_array()
        .unwrap_or_else(|| panic!("the required items member must be a list, got {listed}"))
        .clone();
    assert_eq!(
        summaries.len(),
        table.len(),
        "the listing reports the table's own contracts and nothing else, got {listed}"
    );

    for row in &table {
        let case = row.case;
        let arn = contract_arn(row.contract_id);

        // Copy one: the contract's term, as `GetContractInformation` reports it.
        let (status, body) = call(
            &router,
            "GetContractInformation",
            &json!({ "contractArn": arn }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected GetContractInformation to answer 200 for {arn:?}, \
             got {status} {body}"
        );
        let read_term = body["contract"]["privatePricingAddendum"]["contractTerm"].clone();
        assert_reports_period(case, "contractTerm", &read_term, row);

        // Copy two: the SAME stored pair, as `ListContracts` reports it.
        let summary = summaries
            .iter()
            .find(|summary| summary["contractArn"].as_str() == Some(arn.as_str()))
            .unwrap_or_else(|| {
                panic!("case {case:?}: the listing must report {arn:?}, got {listed}")
            });
        let listed_term = summary["contractTerm"].clone();
        assert_reports_period(case, "contractTerm", &listed_term, row);
        assert_eq!(
            listed_term, read_term,
            "case {case:?}: both reads project ONE stored term, got {listed_term} and {read_term}"
        );

        // Copy three: the other stored pair this crate projects the same way.
        let (status, investments) = call(
            &router,
            "ListContractualInvestments",
            &json!({ "contractArn": arn, "investmentSummaryId": summary_id(row) }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected ListContractualInvestments to answer 200 for {arn:?}, \
             got {status} {investments}"
        );
        let id = investment_id(row);
        let items = investments["items"]
            .as_array()
            .unwrap_or_else(|| {
                panic!("case {case:?}: the required items member must be a list, got {investments}")
            })
            .clone();
        assert_eq!(
            items.len(),
            1,
            "case {case:?}: the summary awards exactly the row's one investment, got {investments}"
        );
        let outcome = items
            .iter()
            .find(|item| {
                item["outcomeBasedInvestment"]["investmentId"].as_str() == Some(id.as_str())
            })
            .map(|item| item["outcomeBasedInvestment"].clone())
            .unwrap_or_else(|| {
                panic!("case {case:?}: the listing must report {id:?}, got {investments}")
            });
        assert_reports_period(
            case,
            "attestationWindow",
            &outcome["attestationWindow"],
            row,
        );
    }
}
