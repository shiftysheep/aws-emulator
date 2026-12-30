// SPDX-License-Identifier: CC0-1.0

//! The catalog lookup every operation that binds `Catalog` does, end to end over the
//! wire.
//!
//! The rule under test: every resource this service holds lives inside a catalog, so an
//! operation whose required `Catalog` names no stored catalog has nothing to look up
//! inside it and answers 404 `ResourceNotFoundException` naming the CATALOG and the name
//! the request supplied — before any resource inside that catalog is resolved, and
//! whatever other identifier the request carried.
//!
//! The tables span the class the rule covers, not one call: every operation the model
//! binds a `Catalog` member on (the well-formed request per operation that
//! `crate::service_error_rules` already keeps, with its `Catalog` replaced) crossed with
//! several catalog names the modelled `CatalogName` pattern admits
//! (`^[A-Za-z0-9_-]+$`, `smithy_query(query="shape",shape="CatalogName")`, which
//! constrains no length), and — for every one of the eight operations that resolve an
//! application — every form the modelled `BenefitApplicationIdentifier` admits, naming an
//! application that really exists as well as one that never did.
//!
//! "Before any resource inside that catalog is resolved" covers the steps that sit
//! BETWEEN the two on the writing paths as well: a write that binds a `ClientToken` and
//! resolves an application compares the request against the one that token was spent on
//! after the catalog resolved and before the application is looked up, so a request
//! naming an unheld catalog under a spent token is answered about the CATALOG rather than
//! with the `ConflictException` that comparison would otherwise reach.

use serde_json::{json, Value};
use service_com_amazonaws_partnercentralbenefits_partnercentralbenefitsservice::state::{
    not_found_message, CATALOG_KIND, IDEMPOTENT_PARAMETER_MISMATCH, SEEDED_CATALOGS,
};

use crate::benefit_application_lifecycle::{
    error_code, text, Harness, ACCOUNT, CATALOG, REGION,
};
use crate::service_error_rules::{message_of, well_formed_requests, UNKNOWN_APPLICATION};

/// The operations that bind a required `Catalog` member: every one this service declares
/// except the three tagging operations, which name their resource by ARN and bind no
/// catalog (`smithy_query(query="digest")`).
const CATALOG_BOUND_OPERATIONS: &[&str] = &[
    "AmendBenefitApplication",
    "AssociateBenefitApplicationResource",
    "CancelBenefitApplication",
    "CreateBenefitApplication",
    "DisassociateBenefitApplicationResource",
    "GetBenefit",
    "GetBenefitAllocation",
    "GetBenefitApplication",
    "ListBenefitAllocations",
    "ListBenefitApplications",
    "ListBenefits",
    "RecallBenefitApplication",
    "SubmitBenefitApplication",
    "UpdateBenefitApplication",
];

/// The operations that resolve an application inside the catalog the request names: the
/// reporting one and the seven writing ones, whichever member each binds the identifier
/// with — `Identifier` on six of them and `BenefitApplicationIdentifier` on the two
/// resource-association operations (`smithy_query(query="digest")`).
///
/// Every catalog-bound operation is either here or in
/// [`OPERATIONS_THAT_NAME_NO_APPLICATION`], which
/// [`application_identified_operations`] asserts, so an operation added to the service
/// lands on one side or the other rather than slipping out of this table.
const APPLICATION_IDENTIFIED_OPERATIONS: &[&str] = &[
    "AmendBenefitApplication",
    "AssociateBenefitApplicationResource",
    "CancelBenefitApplication",
    "DisassociateBenefitApplicationResource",
    "GetBenefitApplication",
    "RecallBenefitApplication",
    "SubmitBenefitApplication",
    "UpdateBenefitApplication",
];

/// The other side of that split: the catalog-bound operations that name no application to
/// resolve — the create, which mints one, the three list operations, and the two reads of
/// the other resources this service holds.
const OPERATIONS_THAT_NAME_NO_APPLICATION: &[&str] = &[
    "CreateBenefitApplication",
    "GetBenefit",
    "GetBenefitAllocation",
    "ListBenefitAllocations",
    "ListBenefitApplications",
    "ListBenefits",
];

/// The operations whose `ClientToken` replay comparison sits between the catalog
/// resolution and the application lookup: every write of this service that binds a
/// `ClientToken` and resolves an application — the member is `@required` on the amend, the
/// cancel and the update and optional on the recall
/// (`smithy_query(query="operation",operation="AmendBenefitApplication,\
/// CancelBenefitApplication,RecallBenefitApplication,UpdateBenefitApplication")`).
const TOKEN_REPLAY_OPERATIONS: &[&str] = &[
    "AmendBenefitApplication",
    "CancelBenefitApplication",
    "RecallBenefitApplication",
    "UpdateBenefitApplication",
];

/// [`APPLICATION_IDENTIFIED_OPERATIONS`], checked to be exactly the catalog-bound
/// operations that name an application: the two sides of the split must together span
/// [`CATALOG_BOUND_OPERATIONS`] with no operation listed twice.
fn application_identified_operations() -> &'static [&'static str] {
    let mut covered: Vec<&str> = APPLICATION_IDENTIFIED_OPERATIONS
        .iter()
        .chain(OPERATIONS_THAT_NAME_NO_APPLICATION)
        .copied()
        .collect();
    covered.sort_unstable();
    assert_eq!(
        covered, CATALOG_BOUND_OPERATIONS,
        "the two sides must span every catalog-bound operation exactly once, got {covered:?}"
    );
    for operation in TOKEN_REPLAY_OPERATIONS {
        assert!(
            APPLICATION_IDENTIFIED_OPERATIONS.contains(operation),
            "case {operation:?}: an operation that compares a replayed token before its \
             application lookup resolves an application"
        );
    }
    APPLICATION_IDENTIFIED_OPERATIONS
}

/// Catalog names no catalog of this service answers to, each one the modelled
/// `CatalogName` pattern admits: a hyphenated name, the production catalog's own name in
/// another case (the names are matched exactly), digits only, an underscored name, a
/// single character, and a long one — the pattern bounds the length not at all.
///
/// Shared with `crate::write_gate_order`, which drives the same spellings at the other
/// entitlement.
pub(crate) fn unknown_catalogs() -> Vec<(&'static str, String)> {
    vec![
        (
            // The instance the issue reported.
            "a hyphenated name",
            "not-a-real-catalog-34556872".to_string(),
        ),
        (
            "the production catalog in another case",
            CATALOG.to_ascii_lowercase(),
        ),
        ("digits only", "0123456789".to_string()),
        ("an underscored name", "not_a_real_catalog".to_string()),
        ("a single character", "x".to_string()),
        ("a long name", "c".repeat(256)),
    ]
}

/// The same request, naming `catalog` instead.
pub(crate) fn with_catalog(body: &Value, catalog: &str) -> Value {
    let mut body = body.clone();
    body["Catalog"] = json!(catalog);
    body
}

/// The well-formed request per operation that binds a `Catalog`, which is the class the
/// rule spans.
pub(crate) fn catalog_bound_requests() -> Vec<(&'static str, Value)> {
    let requests: Vec<(&'static str, Value)> = well_formed_requests()
        .into_iter()
        .filter(|(_, body)| body.get("Catalog").is_some())
        .collect();
    let mut covered: Vec<&str> = requests.iter().map(|(operation, _)| *operation).collect();
    covered.sort_unstable();
    assert_eq!(
        covered, CATALOG_BOUND_OPERATIONS,
        "the table must span every operation that binds a Catalog, got {covered:?}"
    );
    requests
}

/// One well-formed request body for `operation` naming `catalog` and the application
/// `identifier`, with nothing in it the model refuses.
///
/// `token_suffix` keeps every `ClientToken` distinct across rows, so no row can be read as
/// a retry of the one before it; each token below is admitted by the narrowest modelled
/// pattern on one (`^[a-zA-Z0-9-]{1,64}$`, on the cancel and the amend).
fn application_body(operation: &str, catalog: &str, identifier: &str, token_suffix: &str) -> Value {
    let token = format!("catalog-lookup-probe-{token_suffix}");
    match operation {
        "AssociateBenefitApplicationResource" | "DisassociateBenefitApplicationResource" => json!({
            "Catalog": catalog,
            "BenefitApplicationIdentifier": identifier,
            "ResourceArn": "arn:aws:s3:::catalog-lookup-probe-bucket",
        }),
        "RecallBenefitApplication" => json!({
            "Catalog": catalog,
            "ClientToken": token,
            "Identifier": identifier,
            "Reason": "a catalog-lookup probe",
        }),
        "AmendBenefitApplication" => json!({
            "Catalog": catalog,
            "ClientToken": token,
            "Identifier": identifier,
            "Revision": "1",
            "AmendmentReason": "a catalog-lookup probe",
            "Amendments": [{ "FieldPath": "Name", "NewValue": "a catalog-lookup probe" }],
        }),
        "CancelBenefitApplication" => json!({
            "Catalog": catalog,
            "ClientToken": token,
            "Identifier": identifier,
        }),
        "UpdateBenefitApplication" => json!({
            "Catalog": catalog,
            "ClientToken": token,
            "Identifier": identifier,
            "Revision": "1",
            "Name": "a catalog-lookup probe",
        }),
        _ => json!({ "Catalog": catalog, "Identifier": identifier }),
    }
}

/// Call `operation` and require the catalog answer: 404 `ResourceNotFoundException`
/// naming the catalog the request supplied.
pub(crate) async fn assert_catalog_not_found(
    harness: &Harness,
    case: &str,
    operation: &str,
    body: &Value,
) {
    let catalog = body["Catalog"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the request body names no catalog: {body:?}"));
    let (status, response) = harness.call(operation, body).await;
    assert_eq!(
        status, 404,
        "case {case:?} on {operation}: expected 404, got {status} with {response:?}"
    );
    assert_eq!(
        error_code(&response),
        "ResourceNotFoundException",
        "case {case:?} on {operation}: expected ResourceNotFoundException, got {response:?}"
    );
    let message = message_of(&response).unwrap_or_else(|| {
        panic!("case {case:?} on {operation}: the answer carries no message: {response:?}")
    });
    let expected = not_found_message(CATALOG_KIND, catalog);
    assert_eq!(
        message, expected,
        "case {case:?} on {operation}: expected {expected:?}, got {message:?}"
    );
}

/// Every operation that binds a `Catalog`, for every spelling of a catalog this service
/// does not hold: the 404 names the CATALOG and the name the request supplied, not a
/// resource that would have lived inside it.
#[tokio::test]
async fn every_operation_that_binds_a_catalog_reports_the_catalog_it_could_not_find() {
    let harness = Harness::new();
    let requests = catalog_bound_requests();
    for (case, catalog) in unknown_catalogs() {
        assert!(
            !SEEDED_CATALOGS.contains(&catalog.as_str()),
            "case {case:?}: {catalog:?} must name no catalog this service serves"
        );
        for (operation, body) in &requests {
            let body = with_catalog(body, &catalog);
            assert_catalog_not_found(&harness, case, operation, &body).await;
        }
    }
}

/// The catalog is resolved BEFORE the application inside it, so the answer is the same
/// whichever form the identifier takes and whether or not that identifier names a stored
/// application in a catalog that does exist.
#[tokio::test]
async fn a_catalog_that_does_not_exist_outranks_the_identifier_it_was_given() {
    let harness = Harness::new();
    let unknown = "not-a-real-catalog-34556872";
    let case = "an application stored in a catalog that exists";

    // One application that really exists, in a catalog that really exists, so the rows
    // below differ only in the catalog the request names.
    let benefit_id = text(case, &harness.active_benefit_of(CATALOG).await, "Id");
    let created = harness
        .create(
            case,
            &json!({
                "Catalog": CATALOG,
                "ClientToken": "catalog-lookup-probe",
                "BenefitIdentifier": benefit_id,
                "Name": "catalog-lookup-probe",
            }),
        )
        .await;
    let stored_id = text(case, &created, "Id");
    let stored_arn = text(case, &created, "Arn");
    let unknown_arn = format!(
        "arn:aws:partnercentral:{REGION}:{ACCOUNT}:catalog/{CATALOG}/benefit-application/{UNKNOWN_APPLICATION}"
    );

    // (case, identifier) — both forms the modelled `BenefitApplicationIdentifier` admits,
    // naming a stored application and one no create ever minted.
    let identifiers = [
        ("the id of a stored application", stored_id.clone()),
        ("the ARN of a stored application", stored_arn),
        ("an id no create minted", UNKNOWN_APPLICATION.to_string()),
        ("an ARN no create minted", unknown_arn),
    ];
    // The record exactly as the create left it, so the rows below can be shown to have
    // changed nothing about it — the writing operations in the table included.
    let before = harness.get_in(case, CATALOG, &stored_id).await;
    for (index, (identifier_case, identifier)) in identifiers.into_iter().enumerate() {
        for operation in application_identified_operations() {
            let body = application_body(operation, unknown, &identifier, &index.to_string());
            assert_catalog_not_found(&harness, identifier_case, operation, &body).await;
        }
    }

    // Nothing above touched the record: a refused lookup is a read that changed no state,
    // so the application is still there in the catalog it was created in, with every
    // member the create reported — no status, revision or content a refused write carried.
    let stored = harness.get_in(case, CATALOG, &stored_id).await;
    assert_eq!(
        stored["Id"],
        json!(stored_id),
        "case {case:?}: the stored application must still be readable, got {stored:?}"
    );
    assert_eq!(
        stored, before,
        "case {case:?}: a refused request must leave the record as it was, got {stored:?}"
    );
}

/// One application this store holds, as the create reported it.
struct Stored {
    id: String,
    arn: String,
    revision: String,
}

/// Create one draft application of [`CATALOG`] applying for `benefit_id`.
async fn draft(harness: &Harness, case: &str, benefit_id: &str, token_suffix: &str) -> Stored {
    let created = harness
        .create(
            case,
            &json!({
                "Catalog": CATALOG,
                "ClientToken": format!("catalog-outranks-token-seed-{token_suffix}"),
                "BenefitIdentifier": benefit_id,
                "Name": "a token-ordering probe",
            }),
        )
        .await;
    Stored {
        id: text(case, &created, "Id"),
        arn: text(case, &created, "Arn"),
        revision: text(case, &created, "Revision"),
    }
}

/// The write that spends `token` on the application `identifier` names, one per operation
/// in [`TOKEN_REPLAY_OPERATIONS`] and each well formed per the model. `revision` is the
/// stored record's current one, which the two revision-bearing writes require and the
/// other two bind no member for.
fn token_bearing_write(operation: &str, identifier: &str, revision: &str, token: &str) -> Value {
    match operation {
        "AmendBenefitApplication" => json!({
            "Catalog": CATALOG,
            "ClientToken": token,
            "Identifier": identifier,
            "Revision": revision,
            "AmendmentReason": "the partner corrected the application",
            "Amendments": [{ "FieldPath": "Name", "NewValue": "a token-ordering probe" }],
        }),
        "CancelBenefitApplication" => json!({
            "Catalog": CATALOG,
            "ClientToken": token,
            "Identifier": identifier,
        }),
        "RecallBenefitApplication" => json!({
            "Catalog": CATALOG,
            "ClientToken": token,
            "Identifier": identifier,
            "Reason": "the partner withdrew the application",
        }),
        "UpdateBenefitApplication" => json!({
            "Catalog": CATALOG,
            "ClientToken": token,
            "Identifier": identifier,
            "Revision": revision,
            "Name": "a token-ordering probe",
        }),
        other => panic!("{other} binds no ClientToken: it belongs in no row of this table"),
    }
}

/// The same rule where something DOES run between the catalog resolution and the
/// application lookup: on every write that compares a replayed `ClientToken` there, a
/// request naming a catalog this service does not hold is answered about the catalog — not
/// with the `ConflictException` that comparison answers the identical request with once the
/// catalog resolves.
///
/// Each row spends the token on one stored application and then replays it naming another,
/// in both forms the modelled `BenefitApplicationIdentifier` admits: the control row, in a
/// catalog the service holds, shows the token comparison really does refuse such a request,
/// so the 404 of the rows after it is the catalog's answer and not an absent comparison.
#[tokio::test]
async fn a_catalog_that_does_not_exist_outranks_a_client_token_already_spent() {
    let harness = Harness::new();
    let benefit_id = text("seed", &harness.active_benefit_of(CATALOG).await, "Id");

    for (index, operation) in TOKEN_REPLAY_OPERATIONS.iter().enumerate() {
        let case = format!("{operation} under a token already spent");
        let token = format!("catalog-outranks-token-{index}");
        // The application the token is spent on, and a second one the replay names
        // instead — so a replayed request differs from the one the token was spent on in
        // the application it names, whatever else it carries.
        let spent_on = draft(&harness, &case, &benefit_id, &format!("{index}-spent")).await;
        let other = draft(&harness, &case, &benefit_id, &format!("{index}-other")).await;
        let other_before = harness.get_in(&case, CATALOG, &other.id).await;

        // A recall takes back a SUBMITTED application, so the write that spends the token
        // is reached only from that status; the recall binds no `Revision`, so the
        // submit's revision bump is immaterial to the write below.
        if *operation == "RecallBenefitApplication" {
            harness
                .ok(
                    &case,
                    "SubmitBenefitApplication",
                    &json!({ "Catalog": CATALOG, "Identifier": spent_on.id }),
                )
                .await;
        }
        let spending = token_bearing_write(operation, &spent_on.id, &spent_on.revision, &token);
        harness.ok(&case, operation, &spending).await;

        for (identifier_case, identifier) in [
            ("the id of a stored application", other.id.clone()),
            ("the ARN of a stored application", other.arn.clone()),
        ] {
            let replay = token_bearing_write(operation, &identifier, &other.revision, &token);

            // The control: in a catalog this service holds, the token comparison is what
            // answers this request.
            let case = format!("{case}, {identifier_case}, a catalog the service holds");
            let (status, response) = harness.call(operation, &replay).await;
            assert_eq!(
                status, 409,
                "case {case:?}: expected the token comparison's 409, got {status} with \
                 {response:?}"
            );
            assert_eq!(
                error_code(&response),
                "ConflictException",
                "case {case:?}: expected ConflictException, got {response:?}"
            );
            let message = message_of(&response).unwrap_or_else(|| {
                panic!("case {case:?}: the answer carries no message: {response:?}")
            });
            assert_eq!(
                message, IDEMPOTENT_PARAMETER_MISMATCH,
                "case {case:?}: expected {IDEMPOTENT_PARAMETER_MISMATCH:?}, got {message:?}"
            );

            // The rule: the same request naming a catalog this service does not hold is
            // answered about the catalog, before that comparison is reached.
            for (catalog_case, catalog) in unknown_catalogs() {
                assert!(
                    !SEEDED_CATALOGS.contains(&catalog.as_str()),
                    "case {catalog_case:?}: {catalog:?} must name no catalog this service serves"
                );
                let body = with_catalog(&replay, &catalog);
                let case = format!("{case}, {catalog_case}");
                assert_catalog_not_found(&harness, &case, operation, &body).await;
            }
        }

        // Every refusal above changed nothing: the application the replay named is as its
        // create left it, and the token is still the one its own write was made under, so
        // a genuine retry of that write still answers success rather than a refusal.
        let other_now = harness.get_in(&case, CATALOG, &other.id).await;
        assert_eq!(
            other_now, other_before,
            "case {case:?}: a refused request must leave the record as it was, got {other_now:?}"
        );
        harness.ok(&case, operation, &spending).await;
    }
}

/// The other side of the rule: a catalog this service DOES hold is never reported
/// missing, on any operation that binds the member — whatever the request asks of it.
#[tokio::test]
async fn a_catalog_this_service_holds_is_never_reported_missing() {
    let harness = Harness::new();
    let requests = catalog_bound_requests();
    for catalog in SEEDED_CATALOGS {
        let forbidden = not_found_message(CATALOG_KIND, catalog);
        for (operation, body) in &requests {
            let body = with_catalog(body, catalog);
            let (status, response) = harness.call(operation, &body).await;
            let message = message_of(&response).unwrap_or_default();
            assert_ne!(
                message, forbidden,
                "case {catalog:?} on {operation}: a catalog the service serves must never \
                 be reported missing, got {status} with {response:?}"
            );
        }
    }
}
