// SPDX-License-Identifier: CC0-1.0

//! The default-quota rows the recorded listings of `acm`, `textract` and `verifiedpermissions`
//! state under codes this catalog had left unpublished or published with another quota's text.
//!
//! THE RULE: `ListAWSDefaultServiceQuotas` reports, for a `ServiceCode`, ONE row per quota AWS
//! publishes for that code, and the row served under a `QuotaCode` carries the `QuotaName`,
//! `Value`, `Unit`, `Adjustable`, `GlobalQuota`, `Period`, `UsageMetric` — every dimension of
//! the series included — and `Description` of the quota published UNDER THAT CODE, never a
//! neighbouring quota's and never a re-wording of its text. No Smithy model carries those rows
//! (`ListAWSDefaultServiceQuotas` -> `ServiceQuotaListDefinition` of `ServiceQuota` is the shape
//! only, per `smithy_query(query="operation", operation="ListAWSDefaultServiceQuotas")`), so
//! the published set, its wording and its dimensions are recorded behaviour.
//!
//! The rows pinned below span what the rule generalises over rather than one recorded response:
//! three service codes; per-operation RATES beside a counted PLANE beside a count published with
//! no measurement block at all; limits from 3 to 50; windows of one second, of five minutes and
//! of none; and the sentence forms these services word a quota with — an API's per-second rate,
//! a plane worded as the account and the Region, and a throttle with the guidance sentence after
//! it. The rows `published_code_set_acm_textract_trustedadvisor_verifiedpermissions.rs` already
//! owns — the domain validations of one ACME endpoint and the policy templates of one policy
//! store — stay pinned there, member for member, rather than in a second table that could drift
//! from it.
//!
//! And, over EVERY counted plane of the three catalogs rather than the pinned ones: a plane
//! counted for one RESOURCE names that resource in its series, a plane counted for the ACCOUNT
//! names none.
//!
//! A code whose quota a source names but whose own LIMIT and TEXT it does not still answers that
//! quota, because a code that resolves to nothing makes a quota the service publishes look
//! nonexistent; the limit and wording such a row carries are this catalog's own choice of its
//! class's, so the suite asserts the members the source does state and only the modelled bounds
//! of those two.
//!
//! SOURCE for every expectation: the recorded `ListAWSDefaultServiceQuotas` response of each
//! service code — the same evidence `src/state/quota_rows/acm.rs`, `.../textract.rs` and
//! `.../verifiedpermissions.rs` name beside each row they build.
//!
//! The harness (`client`, `emulator`, `default_quotas_by_code`, `published_row`, `served_facts`)
//! is the one `quota_workflow.rs` owns.

use serde_json::json;

use crate::quota_workflow::{
    call_count, client, default_quotas_by_code, emulator, pinned_sentence, published_row,
    resource_count, served_facts, PublishedRow, ACM_USAGE_SERVICE, DESCRIPTION_MAX_LENGTH,
    TEXTRACT_USAGE_SERVICE,
};

/// The `ServiceCode`s this suite is about.
const SERVICE_CODES: &[&str] = &["acm", "textract", "verifiedpermissions"];

/// The modelled maximum of `ServiceQuota$Value` (`@range 0..10000000000`,
/// `smithy_query(query="shape", shape="ServiceQuota")`).
const VALUE_MAX: f64 = 10_000_000_000.0;

/// The plane a counted row's own `QuotaName` states its resources are held on: what follows the
/// last `per` of the name.
fn counted_on(quota_name: &str) -> &str {
    quota_name.rsplit(" per ").next().unwrap_or(quota_name)
}

/// The rows pinned member for member: one per member class a published row can get wrong.
fn rows() -> Vec<PublishedRow> {
    vec![
        // acm — the ACME ACCOUNT's revocation and the DOMAIN-VALIDATION update: two rates of
        // this service's per-operation class, each published over the one-second window with
        // that operation's own `AWS/Usage` call count and the sentence the class is worded
        // with.
        published_row(
            "acm",
            "L-D0E9B342",
            "Rate of RevokeAcmeAccount API requests",
            20.0,
        )
        .describe("The maximum number of RevokeAcmeAccount API requests per second.")
        .period(1, "SECOND")
        .metered(call_count(ACM_USAGE_SERVICE, "RevokeAcmeAccount")),
        published_row(
            "acm",
            "L-B97889A6",
            "Rate of UpdateAcmeDomainValidation API requests",
            5.0,
        )
        .describe("The maximum number of UpdateAcmeDomainValidation API requests per second.")
        .period(1, "SECOND")
        .metered(call_count(ACM_USAGE_SERVICE, "UpdateAcmeDomainValidation")),
        // The DOMAIN VALIDATIONS of one ACME endpoint are pinned by
        // `published_code_set_acm_textract_trustedadvisor_verifiedpermissions.rs`, which owns
        // that code and now states its series name and the endpoint its count is scoped to; so
        // is the policy-template plane of the authorization service and its published sentence.
        // The ACME ENDPOINTS of the ACCOUNT: the counted class on the account's plane, so its
        // series names no scoped resource, and a sentence that words the account and the
        // Region rather than the plane the row's own name states.
        published_row("acm", "L-8E212782", "ACME endpoints per account", 50.0)
            .describe(
                "The maximum number of ACME endpoints you can have in this account in the \
                 current Region.",
            )
            .period(5, "MINUTE")
            .metered(resource_count(ACM_USAGE_SERVICE, "AcmeEndpoint")),
        // textract — the asynchronous EXPENSE-ANALYSIS start: a throttle of one operation's
        // transactions, published with the asynchronous wording of its own plane followed by
        // the guidance sentence this service appends to the limits a caller sizes.
        published_row(
            "textract",
            "L-E31D91C2",
            "StartExpenseAnalysis throttle limit in transactions per second",
            5.0,
        )
        .describe(
            "The maximum number of transactions per second for the StartExpenseAnalysis \
             asynchronous API that you can perform in this account in the current region. You \
             can use Textract Service quota calculator \
             (https://console.aws.amazon.com/textract/home#/quotaCalculator) to estimate the \
             required value of this limit.",
        )
        .period(1, "SECOND")
        .metered(call_count(TEXTRACT_USAGE_SERVICE, "StartExpenseAnalysis")),
        // The IN-PROGRESS ADAPTER VERSIONS of an account: a COUNT rather than a throttle,
        // published under the name the create of that plane is throttled under, with neither a
        // window nor a usage series.
        published_row(
            "textract",
            "L-E6985921",
            "CreateAdapterVersion throttle limit for max number of in-progress adapter versions \
             per account",
            3.0,
        )
        .describe(
            "The maximum number of in-progress adapter versions that you can have in this \
             account in the current region.",
        ),
        // The synchronous TEXT DETECTION is NOT pinned here: the recorded listing states the
        // code, the operation and the row's own sentence but not that row's own figure, so the
        // figure is a choice of the catalog's class rather than a published fact. The test
        // below asserts the members that listing does state and nothing about the figure; the
        // sentence is pinned by `published_rows_ssm_quicksetup_textract_verifiedpermissions.rs`.
        // verifiedpermissions — three rates of the POLICY-STORE plane and one of the ACCOUNT
        // plane: the first named per Region per policy store and described per policy store,
        // the last named per Region per account and described with no plane at all, and all of
        // them published with neither window nor series, which is how this service publishes
        // its rates.
        published_row(
            "verifiedpermissions",
            "L-2AFF096D",
            "UpdatePolicy requests per second per Region per policy store",
            10.0,
        )
        .describe("The maximum number of UpdatePolicy requests per second per policy store."),
        published_row(
            "verifiedpermissions",
            "L-70239429",
            "ListPolicyTemplates requests per second per Region per policy store",
            10.0,
        )
        .describe(
            "The maximum number of ListPolicyTemplates requests per second per policy store.",
        ),
        published_row(
            "verifiedpermissions",
            "L-E1924570",
            "GetPolicyStore requests per second per Region per account",
            10.0,
        )
        .describe("The maximum number of GetPolicyStore requests per second."),
        published_row(
            "verifiedpermissions",
            "L-F81CF58F",
            "DeletePolicy requests per second per Region per policy store",
            10.0,
        )
        .describe("The maximum number of DeletePolicy requests per second per policy store."),
    ]
}

/// RULE: the row published under a code carries every member of the quota the service publishes
/// UNDER THAT CODE — the same facts read through the listing, through `GetAWSDefaultServiceQuota`
/// and through `GetServiceQuota`, and in every Region, because a published catalog is the
/// service's rather than one Region's view of it.
#[tokio::test]
async fn a_sourced_code_carries_every_member_of_its_own_quota() {
    let engine = emulator();
    let pinned = rows();

    for region in ["us-west-2", "ap-southeast-2"] {
        let caller = client(&engine, region);
        for service_code in SERVICE_CODES {
            let catalog = default_quotas_by_code(&caller, service_code).await;
            for row in pinned.iter().filter(|row| &row.service_code == service_code) {
                let case = format!("{region} {service_code}/{}", row.quota_code);
                let listed = catalog.get(row.quota_code).unwrap_or_else(|| {
                    panic!(
                        "case {case}: a code this service publishes resolves to a row, got none \
                         among {:?}",
                        catalog.keys().collect::<Vec<_>>()
                    )
                });
                let wanted = row.expected_facts();
                assert_eq!(
                    served_facts(listed),
                    wanted,
                    "case {case}: expected {wanted}, got {listed}"
                );
                let sentence = pinned_sentence(row);
                assert_eq!(
                    listed["Description"],
                    json!(sentence),
                    "case {case}: expected the text published under this code, got {listed}"
                );
                assert!(
                    sentence.is_some_and(|text| text.chars().count() <= DESCRIPTION_MAX_LENGTH),
                    "case {case}: a published sentence fits the modelled bound, got {sentence:?}"
                );
                assert_eq!(
                    listed["QuotaArn"],
                    json!(format!(
                        "arn:aws:servicequotas:{region}::{service_code}/{}",
                        row.quota_code
                    )),
                    "case {case}: a default quota's ARN names the Region, the service code and \
                     the quota code, got {listed}"
                );

                let pair = json!({"ServiceCode": service_code, "QuotaCode": row.quota_code});
                let single = caller
                    .ok("GetAWSDefaultServiceQuota", pair.clone())
                    .await["Quota"]
                    .clone();
                assert_eq!(
                    &single, listed,
                    "case {case}: the single default read returns the record the listing \
                     carries, got {single}"
                );
                let applied = caller.ok("GetServiceQuota", pair).await["Quota"].clone();
                assert_eq!(
                    (
                        applied["QuotaName"].clone(),
                        applied["Value"].clone(),
                        applied["Description"].clone(),
                    ),
                    (
                        json!(row.quota_name),
                        json!(row.value),
                        listed["Description"].clone(),
                    ),
                    "case {case}: the applied read resolves the same quota at its default, got \
                     {applied}"
                );
            }
        }
    }
}

/// RULE, for a code whose quota a source names but whose own LIMIT it does not: the row
/// still answers that quota — the code resolves, carries the name, unit, adjustability, window
/// and series the source does state, and publishes a limit within its modelled bounds —
/// because a code that resolves to nothing makes a quota the service publishes look
/// nonexistent. The limit such a row carries is this catalog's own choice of its class's, so
/// nothing is asserted about its content.
#[tokio::test]
async fn a_code_whose_limit_no_source_states_still_answers_its_own_quota() {
    let engine = emulator();
    let caller = client(&engine, "us-east-1");

    // The synchronous text detection of the document-reading service: the recorded listing
    // names the operation under this code and states no figure of its own for it. The name, the
    // unit, the adjustability, the one-second window and the operation's call count are the
    // THROTTLE class's own members, which every row of that class is published with; the figure
    // belongs to the one row, so it is not pinned here.
    let case = ("textract", "L-75788A8B");
    let quota_name = "DetectDocumentText throttle limit in transactions per second";
    let catalog = default_quotas_by_code(&caller, case.0).await;
    let served = catalog.get(case.1).unwrap_or_else(|| {
        panic!(
            "case {}/{}: a code this service publishes resolves to a row, got none among {:?}",
            case.0,
            case.1,
            catalog.keys().collect::<Vec<_>>()
        )
    });
    assert_eq!(
        (
            served["QuotaName"].clone(),
            served["Unit"].clone(),
            served["Adjustable"].clone(),
            served["GlobalQuota"].clone(),
            served["Period"].clone(),
            served["UsageMetric"].clone(),
        ),
        (
            json!(quota_name),
            json!("None"),
            json!(true),
            json!(false),
            json!({"PeriodValue": 1, "PeriodUnit": "SECOND"}),
            call_count(TEXTRACT_USAGE_SERVICE, "DetectDocumentText").published(),
        ),
        "case {}/{}: expected the members the class is published with, got {served}",
        case.0,
        case.1,
    );
    let sentence = served["Description"].as_str().unwrap_or_default();
    let value = served["Value"].as_f64().unwrap_or(-1.0);
    assert!(
        (1..=DESCRIPTION_MAX_LENGTH).contains(&sentence.chars().count())
            && value > 0.0
            && value <= VALUE_MAX,
        "case {}/{}: a row whose own figure no source states still publishes it within its \
         modelled bounds, got {served}",
        case.0,
        case.1,
    );
}

/// RULE, over EVERY counted plane of these catalogs rather than the pinned ones: a plane counted
/// for ONE resource identifies that resource in its `AWS/Usage` series, so the dimension set
/// selects that resource's own count; a plane counted for the ACCOUNT identifies none, because
/// the account is the whole series.
#[tokio::test]
async fn a_counted_plane_names_the_resource_its_count_is_scoped_to() {
    let engine = emulator();
    let caller = client(&engine, "eu-west-1");

    let mut per_resource = 0_usize;
    let mut per_account = 0_usize;
    for service_code in SERVICE_CODES {
        for (code, row) in &default_quotas_by_code(&caller, service_code).await {
            let case = format!("{service_code}/{code}");
            let Some(metric) = row.get("UsageMetric").filter(|metric| !metric.is_null()) else {
                continue;
            };
            if metric["MetricName"] != json!("ResourceCount") {
                continue;
            }
            let scope = metric["MetricDimensions"].get("ResourceId");
            let name = row["QuotaName"].as_str().unwrap_or_default();
            if counted_on(name) == "account" {
                per_account += 1;
                assert!(
                    scope.is_none(),
                    "case {case}: a plane counted for the account names no scoped resource, got \
                     {row}"
                );
            } else {
                per_resource += 1;
                assert!(
                    scope.and_then(serde_json::Value::as_str).is_some_and(|id| !id.is_empty()),
                    "case {case}: a plane counted for one resource names the resource its count \
                     is read for, got {row}"
                );
            }
        }
    }

    assert!(
        per_resource >= 1 && per_account >= 1,
        "expected the rule asserted on both counted planes, got {per_resource} counted per \
         resource and {per_account} counted for the account"
    );
}
