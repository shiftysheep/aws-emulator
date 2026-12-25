// SPDX-License-Identifier: CC0-1.0

//! How a stored amount reaches the wire, over the awsJson1_0 wire, in every
//! read of the contractual-investment plane that reports one.
//!
//! One rule, stated once in `crate::state::modeled_amount` and asserted here
//! through an operation of each read that calls it: an amount this service
//! holds in minor units is reported as the modelled `Amount` pairing the
//! record's OWN currency code with the decimal rendering of that scale, so no
//! two reads can report one stored amount two ways. The rows differ along
//! everything the rule generalises over: the currency the record is denominated
//! in and the size of the amount (zero, less than one unit, a whole number of
//! units, a part of a unit, and an amount of millions), and every row is
//! asserted on each of the amount members the three reads carry —
//! `ListContractualInvestmentSummaries`'
//! `maxAllowedInvestmentDisbursementValue`, `ListContractualInvestments`'
//! `investmentValue`, `investmentRestrictions[].amount` and `disbursedValue`,
//! and `ListContractualInvestmentAttestations`' `attestedValue` and
//! `investmentDistributions[].investmentAmount`.
//!
//! A currency code is "the ISO 4217 currency code for the amount (for example,
//! `USD`)" of `^[A-Z]{3}$` and the amount is "a decimal string (for example,
//! `"743.21"`)" (`smithy_query(query="shape", shape="Amount")`), so the rows
//! below are ISO 4217 codes other than the one the issue's records used; the
//! member's own pattern admits no sign, so no row states a negative amount.
//!
//! A contract, its investment terms and the attestations against them are
//! negotiated with Amazon Web Services outside this API, so — as the suites for
//! those reads do — the cases put the records in state directly, through the
//! same shared engine the router hands every handler, and then read them back
//! over the wire. The harness (`call`, `standalone_emulator_with_engine`, …) is
//! the one `billing_views.rs` owns.

use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};
use service_com_amazonaws_billing_awsbilling::state::{
    contract_arn, AttestationApprover, AttestedDistribution, ContractualInvestment,
    ContractualInvestmentAttestation, ContractualInvestmentSummary, ContractualInvestmentTerms,
    InvestmentDisbursementCeiling, MilestoneBasedTerms, OutcomeBasedTerms, PrivatePricingContract,
    ATTESTATION_STATUS_PENDING_REVIEW, INVESTMENT_TYPE_OUTCOME_BASED,
};
use service_com_amazonaws_billing_awsbilling::ComAmazonawsBillingAwsbillingState;

use crate::billing_views::{call, standalone_emulator_with_engine};

/// The contract every case records its investment terms under.
const CONTRACT_ID: &str = "ppa-modeled-amounts";

/// An account the contract makes eligible to receive an investment — a 12-digit
/// id that is not the caller.
const INVESTMENT_ACCOUNT: &str = "111122223333";

/// One case: an amount as the store holds it, and the decimal string the one
/// rendering of this service's minor-unit scale states it as.
struct Row {
    /// What the case is called in an assertion message.
    case: &'static str,
    /// The ISO 4217 code the record is denominated in.
    currency_code: &'static str,
    /// The amount itself, in minor units of that currency.
    minor: i64,
    /// What `currencyAmount` must carry for it.
    rendered: &'static str,
}

/// The table: one stored amount per row, spanning the currencies a record can
/// be denominated in and the sizes an amount can take.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "nothing at all, in USD",
            currency_code: "USD",
            minor: 0,
            rendered: "0.00",
        },
        Row {
            case: "less than one unit, in EUR",
            currency_code: "EUR",
            minor: 5,
            rendered: "0.05",
        },
        Row {
            case: "a whole number of units, in GBP",
            currency_code: "GBP",
            minor: 500_000,
            rendered: "5000.00",
        },
        Row {
            case: "a part of a unit beside whole ones, in CHF",
            currency_code: "CHF",
            minor: 1_234_567,
            rendered: "12345.67",
        },
        Row {
            case: "millions of units, in CAD",
            currency_code: "CAD",
            minor: 12_345_678_900,
            rendered: "123456789.00",
        },
    ]
}

/// The investment summary a row's records live under.
fn summary_id(index: usize) -> String {
    format!("summary-amount-{index}")
}

/// The outcome-based investment of that summary, whose caps and disbursed value
/// the row's amount is recorded as.
fn outcome_investment_id(index: usize) -> String {
    format!("outcome-amount-{index}")
}

/// The milestone-based investment of that summary, whose investment value the
/// row's amount is recorded as.
fn milestone_investment_id(index: usize) -> String {
    format!("milestone-amount-{index}")
}

/// The attestation submitted against that outcome-based investment, whose
/// attested value and distribution the row's amount is recorded as.
fn attestation_id(index: usize) -> String {
    format!("att-amount-{index}")
}

/// An instant from fixed epoch seconds — never one the code under test
/// computed. No assertion here is about a time.
fn at_secs(secs: u64) -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(secs)
}

/// The contract of the caller's own account every row records under.
fn recorded_contract() -> PrivatePricingContract {
    PrivatePricingContract {
        arn: contract_arn(CONTRACT_ID),
        term_start: at_secs(1_735_689_600),
        term_end: at_secs(1_798_761_600),
        contract_type: Some("Cross-Service".to_string()),
        associated: true,
        last_associated_at: Some(at_secs(1_735_689_600)),
        contract_document_id: format!("CTR-{CONTRACT_ID}"),
        investment_accounts: vec![INVESTMENT_ACCOUNT.to_string()],
        contract_restrictions: Vec::new(),
        legal_entities: Vec::new(),
    }
}

/// One row's investment summary: the ceiling, the outcome-based investment and
/// the milestone-based one all denominated in the row's currency and carrying
/// its amount.
fn recorded_summary(row: &Row, index: usize) -> ContractualInvestmentSummary {
    ContractualInvestmentSummary {
        contract_arn: contract_arn(CONTRACT_ID),
        investment_summary_id: summary_id(index),
        investment_name: format!("2026 outcomes {index}"),
        investment_type: INVESTMENT_TYPE_OUTCOME_BASED.to_string(),
        max_allowed_disbursement: Some(InvestmentDisbursementCeiling {
            currency_code: row.currency_code.to_string(),
            value_minor: row.minor,
        }),
        investments: vec![
            ContractualInvestment {
                investment_id: outcome_investment_id(index),
                currency_code: row.currency_code.to_string(),
                terms: ContractualInvestmentTerms::OutcomeBased(OutcomeBasedTerms {
                    outcome_description: format!("complete outcome {index}"),
                    attestation_window_start: at_secs(1_735_689_600),
                    attestation_window_end: at_secs(1_798_761_600),
                    multipliers: Vec::new(),
                    restriction_caps_minor: vec![row.minor],
                    disbursed_value_minor: row.minor,
                }),
            },
            ContractualInvestment {
                investment_id: milestone_investment_id(index),
                currency_code: row.currency_code.to_string(),
                terms: ContractualInvestmentTerms::MilestoneBased(MilestoneBasedTerms {
                    investment_value_minor: row.minor,
                    disbursed_at: at_secs(1_767_225_600),
                }),
            },
        ],
    }
}

/// One row's attestation, denominated in the row's currency and attesting its
/// amount — pending review with no lifecycle step owed, so the clock moves
/// nothing while the case runs.
fn recorded_attestation(row: &Row, index: usize) -> ContractualInvestmentAttestation {
    ContractualInvestmentAttestation {
        attestation_id: attestation_id(index),
        contract_arn: contract_arn(CONTRACT_ID),
        investment_summary_id: summary_id(index),
        investment_id: outcome_investment_id(index),
        attested_at: at_secs(1_767_225_600),
        updated_at: at_secs(1_767_312_000),
        status: ATTESTATION_STATUS_PENDING_REVIEW.to_string(),
        investment_disbursed_at: None,
        currency_code: row.currency_code.to_string(),
        attested_value_minor: row.minor,
        distributions: vec![AttestedDistribution {
            account_id: INVESTMENT_ACCOUNT.to_string(),
            amount_minor: row.minor,
        }],
        rejection_reasons: Vec::new(),
        approver: AttestationApprover {
            name: "Dana Reyes".to_string(),
            title: "Chief Financial Officer".to_string(),
            email: "dana.reyes@example.com".to_string(),
        },
        additional_recipients: Vec::new(),
        client_token: None,
        cancellation_reason: None,
        cancellation_completes_at: None,
        lifecycle_due_at: None,
    }
}

/// Put every record the table reads in state, asserting the store took each.
fn seed(engine: &Arc<engine::InMemoryEngine>) {
    let state = engine.state::<ComAmazonawsBillingAwsbillingState>();
    let mut state = state.lock();
    assert!(
        state.record_private_pricing_contract(recorded_contract()),
        "the store must take the contract {CONTRACT_ID:?}"
    );
    for (index, row) in rows().iter().enumerate() {
        let summary = summary_id(index);
        assert!(
            state.record_contractual_investment_summary(recorded_summary(row, index)),
            "case {:?}: the store must take the investment summary {summary:?}",
            row.case
        );
        let attestation = attestation_id(index);
        assert!(
            state.record_investment_attestation(recorded_attestation(row, index)),
            "case {:?}: the store must take the attestation {attestation:?}",
            row.case
        );
    }
}

/// The entry of `list` whose `key` member carries `value`, or `Value::Null`.
fn entry_of(list: &Value, key: &str, value: &str) -> Value {
    list.as_array()
        .and_then(|entries| {
            entries
                .iter()
                .find(|entry| entry[key].as_str() == Some(value))
        })
        .cloned()
        .unwrap_or(Value::Null)
}

/// The `member` union member of the reported investment `id`, or `Value::Null`.
fn investment_of(body: &Value, member: &str, id: &str) -> Value {
    body["items"]
        .as_array()
        .and_then(|items| {
            items
                .iter()
                .find(|item| item[member]["investmentId"].as_str() == Some(id))
        })
        .map(|item| item[member].clone())
        .unwrap_or(Value::Null)
}

#[tokio::test]
async fn one_stored_amount_is_one_modeled_amount_in_every_read_that_reports_one() {
    let (router, engine) = standalone_emulator_with_engine();
    seed(&engine);

    let arn = contract_arn(CONTRACT_ID);
    let (status, summaries) = call(
        &router,
        "ListContractualInvestmentSummaries",
        &json!({ "contractArn": arn }),
    )
    .await;
    assert_eq!(
        status, 200,
        "expected ListContractualInvestmentSummaries to answer 200, got {status} {summaries}"
    );
    let (status, attestations) = call(
        &router,
        "ListContractualInvestmentAttestations",
        &json!({ "contractArn": arn }),
    )
    .await;
    assert_eq!(
        status, 200,
        "expected ListContractualInvestmentAttestations to answer 200, got {status} {attestations}"
    );

    for (index, row) in rows().iter().enumerate() {
        let case = row.case;
        let request = json!({ "contractArn": arn, "investmentSummaryId": summary_id(index) });
        let (status, investments) = call(&router, "ListContractualInvestments", &request).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected ListContractualInvestments to answer 200 for {request}, \
             got {status} {investments}"
        );

        let summary = entry_of(
            &summaries["items"],
            "investmentSummaryId",
            &summary_id(index),
        );
        let outcome = investment_of(
            &investments,
            "outcomeBasedInvestment",
            &outcome_investment_id(index),
        );
        let milestone = investment_of(
            &investments,
            "milestoneBasedInvestment",
            &milestone_investment_id(index),
        );
        let attestation = entry_of(
            &attestations["items"],
            "attestationId",
            &attestation_id(index),
        );
        for (what, reported) in [
            ("the recorded summary", &summary),
            ("the recorded outcome-based investment", &outcome),
            ("the recorded milestone-based investment", &milestone),
            ("the recorded attestation", &attestation),
        ] {
            assert!(
                reported.is_object(),
                "case {case:?}: expected {what} to be reported, got {reported}"
            );
        }

        // The one modelled amount every member below must carry: the record's
        // own currency code beside the one rendering of the minor units it
        // holds.
        let expected = json!({
            "currencyCode": row.currency_code,
            "currencyAmount": row.rendered,
        });
        for (member, reported) in [
            (
                "ListContractualInvestmentSummaries' maxAllowedInvestmentDisbursementValue",
                summary["maxAllowedInvestmentDisbursementValue"].clone(),
            ),
            (
                "ListContractualInvestments' milestone investmentValue",
                milestone["investmentValue"].clone(),
            ),
            (
                "ListContractualInvestments' investmentRestrictions[0].amount",
                outcome["investmentRestrictions"][0]["amount"].clone(),
            ),
            (
                "ListContractualInvestments' disbursedValue",
                outcome["disbursedValue"].clone(),
            ),
            (
                "ListContractualInvestmentAttestations' attestedValue",
                attestation["attestedValue"].clone(),
            ),
            (
                "ListContractualInvestmentAttestations' \
                 investmentDistributions[0].investmentAmount",
                attestation["investmentDistributions"][0]["investmentAmount"].clone(),
            ),
        ] {
            assert_eq!(
                reported, expected,
                "case {case:?}: expected {member} to report the stored amount as {expected}, \
                 got {reported}"
            );
        }
    }
}
