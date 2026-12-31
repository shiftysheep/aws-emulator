// SPDX-License-Identifier: CC0-1.0

//! What a read of `ListContractualInvestmentAttestations` writes, end to end
//! over the awsJson1_0 wire.
//!
//! Every assertion here is about ONE rule: this read materialises exactly what
//! the CLOCK already owed the attestations it reports — the executive approval
//! and the review a submission starts, and a requested cancellation taking
//! effect, each of which happened at the instant it fell due whether or not
//! anybody read — and writes nothing else, so a step still ahead is not brought
//! forward by being read and a second read at the same instant answers exactly
//! what the first one did.
//!
//! A contract and its investment terms are negotiated with Amazon Web Services
//! outside this API, so each row puts the contract, its investment summary and
//! one attestation in state directly (the same shared engine the router hands
//! every handler), with the instant its step fell due placed relative to the
//! row's own reading of the clock. Nothing here waits for time to pass, so every
//! row reaches the same verdict however fast the host runs.
//!
//! The rows differ along everything the rule generalises over: which step the
//! clock owes (the approval, the review, both at once, a cancellation, none),
//! whether that step is already past or still ahead, what the review concludes
//! (the disbursement that grows the investment's recorded value, the rejection a
//! recorded cap forces), and a record already terminal.

use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};
use service_com_amazonaws_billing_awsbilling::state::{
    amount as amount_text, contract_arn, AttestationApprover, AttestedDistribution,
    ContractualInvestment, ContractualInvestmentAttestation, ContractualInvestmentSummary,
    ContractualInvestmentTerms, OutcomeBasedTerms, PrivatePricingContract, ATTESTATION_REVIEW,
    ATTESTATION_STATUS_CANCELLED, ATTESTATION_STATUS_DISBURSED,
    ATTESTATION_STATUS_PENDING_CANCELLATION, ATTESTATION_STATUS_PENDING_C_LEVEL_APPROVAL,
    ATTESTATION_STATUS_PENDING_REVIEW, ATTESTATION_STATUS_REJECTED, INVESTMENT_TYPE_OUTCOME_BASED,
};
use service_com_amazonaws_billing_awsbilling::{ComAmazonawsBillingAwsbillingState, EmulatedService};
use smithy_server_runtime::MultiServiceRouter;

/// The contract whose one attestation every row reads.
const CONTRACT_ID: &str = "ppa-settlement-2026";

/// The contract id printed on that contract's document.
const DOCUMENT_ID: &str = "CTR-7781204";

/// The investment summary the attested investment is under, and the name the
/// contract records it with.
const SUMMARY_ID: &str = "summary-outcomes-2026";
const SUMMARY_NAME: &str = "2026 modernization outcomes";

/// The investment every row attests.
const INVESTMENT_ID: &str = "outcome-migration";

/// The one account the contract makes eligible to receive an investment.
const INVESTMENT_ACCOUNT: &str = "111122223333";

/// The attestation each row puts in the store, and the value it attests in
/// minor units (USD 1500.00).
const ATTESTATION_ID: &str = "att-settlement";
const ATTESTED_VALUE_MINOR: i64 = 150_000;

/// How long after the instant it fell due the review a settled approval starts
/// is itself owed, in seconds — the crate's own span, so the row that watches
/// both steps settle in one pass states no number of its own.
const REVIEW_SECS: i64 = ATTESTATION_REVIEW.as_secs() as i64;

/// One row: the step the clock owes the stored attestation, and what a read of
/// it must therefore report.
struct Settlement {
    /// What the row is about.
    case: &'static str,
    /// The status the store holds the attestation in.
    seeded_status: &'static str,
    /// When the record's next lifecycle step falls due, in seconds from the
    /// row's reading of the clock — negative for a step the clock already owed,
    /// positive for one still ahead, `None` for a record carrying no step.
    lifecycle_due_in_secs: Option<i64>,
    /// When a requested cancellation takes effect, on the same scale.
    cancellation_in_secs: Option<i64>,
    /// The restriction caps the contract records on the attested investment, in
    /// minor units.
    restriction_caps_minor: &'static [i64],
    /// What the contract already records as disbursed against that investment,
    /// in minor units.
    recorded_disbursed_minor: i64,
    /// The status the read must report.
    expected_status: &'static str,
    /// How many seconds after the instant the row seeded as due the settled
    /// record is dated, or `None` when nothing fell due — in which case the read
    /// must leave the stored record exactly as it was.
    settled_after_secs: Option<i64>,
    /// The reasons the read must report, which only a rejection records.
    expected_reasons: &'static [&'static str],
    /// What the contract records as disbursed against the investment once the
    /// read has settled what was owed, in minor units.
    expected_disbursed_minor: i64,
}

/// The rows, one per shape the rule takes.
const SETTLEMENTS: &[Settlement] = &[
    Settlement {
        case: "the approval is still ahead, so the read does not bring it forward",
        seeded_status: ATTESTATION_STATUS_PENDING_C_LEVEL_APPROVAL,
        lifecycle_due_in_secs: Some(3600),
        cancellation_in_secs: None,
        restriction_caps_minor: &[],
        recorded_disbursed_minor: 0,
        expected_status: ATTESTATION_STATUS_PENDING_C_LEVEL_APPROVAL,
        settled_after_secs: None,
        expected_reasons: &[],
        expected_disbursed_minor: 0,
    },
    Settlement {
        case: "the review of an approved attestation fell due an hour ago",
        seeded_status: ATTESTATION_STATUS_PENDING_REVIEW,
        lifecycle_due_in_secs: Some(-3600),
        cancellation_in_secs: None,
        restriction_caps_minor: &[],
        recorded_disbursed_minor: 0,
        expected_status: ATTESTATION_STATUS_DISBURSED,
        settled_after_secs: Some(0),
        expected_reasons: &[],
        expected_disbursed_minor: ATTESTED_VALUE_MINOR,
    },
    Settlement {
        case: "the approval fell due an hour ago, so the review it starts is owed too",
        seeded_status: ATTESTATION_STATUS_PENDING_C_LEVEL_APPROVAL,
        lifecycle_due_in_secs: Some(-3600),
        cancellation_in_secs: None,
        restriction_caps_minor: &[],
        recorded_disbursed_minor: 0,
        expected_status: ATTESTATION_STATUS_DISBURSED,
        settled_after_secs: Some(REVIEW_SECS),
        expected_reasons: &[],
        expected_disbursed_minor: ATTESTED_VALUE_MINOR,
    },
    Settlement {
        case: "the review that fell due cannot disburse under the recorded cap",
        seeded_status: ATTESTATION_STATUS_PENDING_REVIEW,
        lifecycle_due_in_secs: Some(-3600),
        cancellation_in_secs: None,
        // The cap is already taken up by what the contract records as
        // disbursed, so the attested value has no room left under it.
        restriction_caps_minor: &[100_000],
        recorded_disbursed_minor: 100_000,
        expected_status: ATTESTATION_STATUS_REJECTED,
        settled_after_secs: Some(0),
        expected_reasons: &[
            "The attested value of USD 1500.00 exceeds the USD 0.00 still available under the \
             USD 1000.00 cap on investment outcome-migration for this attestation window.",
        ],
        expected_disbursed_minor: 100_000,
    },
    Settlement {
        case: "a requested cancellation took effect an hour ago",
        seeded_status: ATTESTATION_STATUS_PENDING_CANCELLATION,
        lifecycle_due_in_secs: None,
        cancellation_in_secs: Some(-3600),
        restriction_caps_minor: &[],
        recorded_disbursed_minor: 0,
        expected_status: ATTESTATION_STATUS_CANCELLED,
        settled_after_secs: Some(0),
        expected_reasons: &[],
        expected_disbursed_minor: 0,
    },
    Settlement {
        case: "a requested cancellation has not taken effect yet",
        seeded_status: ATTESTATION_STATUS_PENDING_CANCELLATION,
        lifecycle_due_in_secs: None,
        cancellation_in_secs: Some(3600),
        restriction_caps_minor: &[],
        recorded_disbursed_minor: 0,
        expected_status: ATTESTATION_STATUS_PENDING_CANCELLATION,
        settled_after_secs: None,
        expected_reasons: &[],
        expected_disbursed_minor: 0,
    },
    Settlement {
        case: "a terminal record the clock owes nothing",
        seeded_status: ATTESTATION_STATUS_DISBURSED,
        lifecycle_due_in_secs: None,
        cancellation_in_secs: None,
        restriction_caps_minor: &[],
        // The disbursement this record reports was recorded against the
        // investment when it happened, so a read must not count it again.
        recorded_disbursed_minor: ATTESTED_VALUE_MINOR,
        expected_status: ATTESTATION_STATUS_DISBURSED,
        settled_after_secs: None,
        expected_reasons: &[],
        expected_disbursed_minor: ATTESTED_VALUE_MINOR,
    },
];

/// One router over ONE shared engine — what `core/router` builds in production,
/// so every call in a row observes the same state.
fn emulator() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(Arc::clone(&engine)));
    (router, engine)
}

/// Send one awsJson1_0 call and return its HTTP status and decoded body.
async fn call(router: &MultiServiceRouter, operation: &str, body: &Value) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("content-type", "application/x-amz-json-1.0")
        .header("x-amz-target", format!("AWSBilling.{operation}"))
        .header(
            "authorization",
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/us-east-1/billing/aws4_request, \
             SignedHeaders=host, Signature=0",
        )
        .body(bytes::Bytes::from(
            serde_json::to_vec(body).expect("the request body serializes"),
        ))
        .expect("a well-formed request");

    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let value = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    (status, value)
}

/// An instant from epoch seconds — a fixed date, never one the code under test
/// computed.
fn at_secs(secs: u64) -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(secs)
}

/// Now, truncated to a whole second, so every instant a row derives from it is
/// reported as an exact number of seconds.
fn clock_reading() -> SystemTime {
    at_secs(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("the clock is at or after the epoch")
            .as_secs(),
    )
}

/// The instant `secs` seconds from `at`, before it for a negative `secs`.
fn shifted(at: SystemTime, secs: i64) -> SystemTime {
    match secs {
        ahead if ahead >= 0 => at + Duration::from_secs(ahead as u64),
        behind => at - Duration::from_secs(behind.unsigned_abs()),
    }
}

/// An instant as the epoch seconds the wire reports it in.
fn epoch_secs(at: SystemTime) -> f64 {
    at.duration_since(UNIX_EPOCH)
        .expect("the instant is at or after the epoch")
        .as_secs_f64()
}

/// Record the contract and the investment summary that holds the attested
/// investment, under the terms the row states.
fn seed(
    engine: &Arc<engine::InMemoryEngine>,
    restriction_caps_minor: &[i64],
    disbursed_value_minor: i64,
) {
    let now = clock_reading();
    let contract = PrivatePricingContract {
        arn: contract_arn(CONTRACT_ID),
        term_start: at_secs(1_735_689_600),
        term_end: at_secs(1_798_761_600),
        contract_type: Some("Cross-Service".to_string()),
        associated: true,
        last_associated_at: Some(at_secs(1_735_689_600)),
        contract_document_id: DOCUMENT_ID.to_string(),
        investment_accounts: vec![INVESTMENT_ACCOUNT.to_string()],
        contract_restrictions: Vec::new(),
        legal_entities: Vec::new(),
    };
    let investment = ContractualInvestment {
        investment_id: INVESTMENT_ID.to_string(),
        currency_code: "USD".to_string(),
        terms: ContractualInvestmentTerms::OutcomeBased(OutcomeBasedTerms {
            outcome_description: format!("complete the {INVESTMENT_ID} outcome"),
            // A window that is open while the row runs, so no row depends on
            // how fast the host runs.
            attestation_window_start: now - Duration::from_secs(24 * 60 * 60),
            attestation_window_end: now + Duration::from_secs(365 * 24 * 60 * 60),
            multipliers: Vec::new(),
            restriction_caps_minor: restriction_caps_minor.to_vec(),
            disbursed_value_minor,
        }),
    };
    let state = engine.state::<ComAmazonawsBillingAwsbillingState>();
    let mut state = state.lock();
    assert!(
        state.record_private_pricing_contract(contract),
        "the store must take the contract {CONTRACT_ID:?}"
    );
    assert!(
        state.record_contractual_investment_summary(ContractualInvestmentSummary {
            contract_arn: contract_arn(CONTRACT_ID),
            investment_summary_id: SUMMARY_ID.to_string(),
            investment_name: SUMMARY_NAME.to_string(),
            investment_type: INVESTMENT_TYPE_OUTCOME_BASED.to_string(),
            // No ceiling on the summary, so the only cap a review weighs the
            // attested value against is the investment's own.
            max_allowed_disbursement: None,
            investments: vec![investment],
        }),
        "the store must take the investment summary {SUMMARY_ID:?}"
    );
}

/// The attestation a row puts in the store, carrying the step the clock owes it.
fn recorded_attestation(
    seeded_status: &str,
    lifecycle_due_at: Option<SystemTime>,
    cancellation_completes_at: Option<SystemTime>,
) -> ContractualInvestmentAttestation {
    ContractualInvestmentAttestation {
        attestation_id: ATTESTATION_ID.to_string(),
        contract_arn: contract_arn(CONTRACT_ID),
        investment_summary_id: SUMMARY_ID.to_string(),
        investment_id: INVESTMENT_ID.to_string(),
        attested_at: at_secs(1_767_225_600),
        updated_at: at_secs(1_767_312_000),
        status: seeded_status.to_string(),
        investment_disbursed_at: None,
        currency_code: "USD".to_string(),
        attested_value_minor: ATTESTED_VALUE_MINOR,
        distributions: vec![AttestedDistribution {
            account_id: INVESTMENT_ACCOUNT.to_string(),
            amount_minor: ATTESTED_VALUE_MINOR,
        }],
        rejection_reasons: Vec::new(),
        approver: AttestationApprover {
            name: "Dana Reyes".to_string(),
            title: "Chief Financial Officer".to_string(),
            email: "dana.reyes@example.com".to_string(),
        },
        additional_recipients: Vec::new(),
        client_token: None,
        cancellation_reason: cancellation_completes_at
            .map(|_| "the outcome was not completed".to_string()),
        cancellation_completes_at,
        lifecycle_due_at,
    }
}

/// Put `attestation` in the store, asserting it took it.
fn seed_attestation(
    engine: &Arc<engine::InMemoryEngine>,
    attestation: ContractualInvestmentAttestation,
) {
    let state = engine.state::<ComAmazonawsBillingAwsbillingState>();
    let mut state = state.lock();
    assert!(
        state.record_investment_attestation(attestation),
        "the store must take the attestation {ATTESTATION_ID:?}"
    );
}

/// The attestation as the store holds it.
fn held(engine: &Arc<engine::InMemoryEngine>) -> ContractualInvestmentAttestation {
    let state = engine.state::<ComAmazonawsBillingAwsbillingState>();
    let state = state.lock();
    state
        .investment_attestation(&contract_arn(CONTRACT_ID), ATTESTATION_ID)
        .cloned()
        .unwrap_or_else(|| panic!("the store must hold the attestation {ATTESTATION_ID:?}"))
}

/// The attestation as `ListContractualInvestmentAttestations` reports it.
async fn reported(router: &MultiServiceRouter, case: &str) -> Value {
    let (status, body) = call(
        router,
        "ListContractualInvestmentAttestations",
        &json!({ "contractArn": contract_arn(CONTRACT_ID) }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the attestations to be readable, got {status} {body}"
    );
    body["items"]
        .as_array()
        .unwrap_or(&Vec::new())
        .iter()
        .find(|item| item["attestationId"].as_str() == Some(ATTESTATION_ID))
        .cloned()
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected the attestation to be reported, got {body}")
        })
}

/// The `currencyAmount` `ListContractualInvestments` reports as the attested
/// investment's `disbursedValue`.
async fn reported_disbursed_value(router: &MultiServiceRouter, case: &str) -> String {
    let (status, body) = call(
        router,
        "ListContractualInvestments",
        &json!({
            "contractArn": contract_arn(CONTRACT_ID),
            "investmentSummaryId": SUMMARY_ID,
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the investments to be readable, got {status} {body}"
    );
    body["items"]
        .as_array()
        .unwrap_or(&Vec::new())
        .iter()
        .map(|item| item["outcomeBasedInvestment"].clone())
        .find(|member| member["investmentId"].as_str() == Some(INVESTMENT_ID))
        .and_then(|member| {
            member["disbursedValue"]["currencyAmount"]
                .as_str()
                .map(str::to_string)
        })
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected a disbursedValue for {INVESTMENT_ID:?}, got {body}")
        })
}

#[tokio::test]
async fn the_listing_settles_exactly_what_the_clock_owed() {
    for row in SETTLEMENTS {
        let case = row.case;
        let (router, engine) = emulator();
        let now = clock_reading();
        let lifecycle_due_at = row.lifecycle_due_in_secs.map(|secs| shifted(now, secs));
        let cancellation_completes_at = row.cancellation_in_secs.map(|secs| shifted(now, secs));
        seed(
            &engine,
            row.restriction_caps_minor,
            row.recorded_disbursed_minor,
        );
        let seeded = recorded_attestation(
            row.seeded_status,
            lifecycle_due_at,
            cancellation_completes_at,
        );
        seed_attestation(&engine, seeded.clone());

        // Two reads at one instant, with nothing between them: the clock owed
        // what it owed before the first of them.
        let first = reported(&router, case).await;
        let after_first = held(&engine);
        let second = reported(&router, case).await;
        let after_second = held(&engine);

        assert_eq!(
            first["attestationStatus"].as_str(),
            Some(row.expected_status),
            "case {case:?}: expected the status the clock left the attestation in, got {first}"
        );
        // A settled step is dated at the instant it FELL DUE, not at the read
        // that materialised it; a record nothing was owed keeps its own stamp.
        let stamped_at = match row.settled_after_secs {
            None => seeded.updated_at,
            Some(after) => shifted(
                lifecycle_due_at
                    .or(cancellation_completes_at)
                    .unwrap_or_else(|| panic!("case {case:?}: a settled row seeds a due instant")),
                after,
            ),
        };
        assert_eq!(
            first["updatedAt"].as_f64(),
            Some(epoch_secs(stamped_at)),
            "case {case:?}: expected the record dated {:?}, got {first}",
            epoch_secs(stamped_at)
        );
        if row.expected_reasons.is_empty() {
            assert!(
                first.get("rejectionReasons").is_none_or(Value::is_null),
                "case {case:?}: only a rejection records reasons, got {first}"
            );
        } else {
            assert_eq!(
                first["rejectionReasons"],
                Value::Array(
                    row.expected_reasons
                        .iter()
                        .map(|reason| Value::String((*reason).to_string()))
                        .collect()
                ),
                "case {case:?}: expected the reasons the review recorded, got {first}"
            );
        }
        assert_eq!(
            first, second,
            "case {case:?}: a second read at the same instant answers what the first did, \
             got {second} after {first}"
        );
        assert_eq!(
            after_first, after_second,
            "case {case:?}: no attestation is moved on by being read, got {after_second:?} \
             after {after_first:?}"
        );
        if row.settled_after_secs.is_none() {
            assert_eq!(
                after_first, seeded,
                "case {case:?}: the clock owed nothing, so the read left the record as it was, \
                 got {after_first:?}"
            );
        }
        assert_eq!(
            after_first.status, row.expected_status,
            "case {case:?}: expected the stored status to be the reported one, got {after_first:?}"
        );
        assert_eq!(
            reported_disbursed_value(&router, case).await,
            amount_text(row.expected_disbursed_minor),
            "case {case:?}: expected the investment to record {} as disbursed",
            amount_text(row.expected_disbursed_minor)
        );
    }
}
