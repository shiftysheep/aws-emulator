// SPDX-License-Identifier: CC0-1.0

//! The default-quota rows the recorded listings of `ssm-quicksetup`, `textract` and
//! `verifiedpermissions` state under codes this catalog had left unpublished, or published
//! with another quota's plane and text.
//!
//! THE RULE: `ListAWSDefaultServiceQuotas` reports, for a `ServiceCode`, ONE row per quota AWS
//! publishes for that code, and the row served under a `QuotaCode` carries the `QuotaName`,
//! `Value`, `Unit`, `Adjustable`, `GlobalQuota`, `Period`, `UsageMetric` — every dimension of
//! the series and the statistic it recommends included — and `Description` of the quota
//! published UNDER THAT CODE, never a neighbouring quota's, never a re-scoping of its plane and
//! never a re-wording or a truncation of its text. No Smithy model carries those rows
//! (`ListAWSDefaultServiceQuotas` -> `ServiceQuotaListDefinition` of `ServiceQuota` is the row
//! SHAPE only, per `smithy_query(query="operation",
//! operation="ListAWSDefaultServiceQuotas")`), so which rows exist, what they say and what they
//! are metered by is recorded behaviour.
//!
//! The rows pinned below span what the rule generalises over rather than one recorded response:
//! three service codes; a rate published over a one-second window beside one published over no
//! window at all; a call count recommended `Sum` beside one recommended `Maximum`; limits of 5,
//! 10 and a class figure; adjustable rows beside hard limits; a plane counted for ONE POLICY
//! STORE beside the same operation class counted for the ACCOUNT; and the three forms a
//! `Description` takes here — the service's own sentence followed by the guidance sentence it
//! appends, the sentence derived from the plane the row's own name states, and no sentence at
//! all for a service that words none.
//!
//! SOURCE for every expectation: the recorded `ListAWSDefaultServiceQuotas` response of each
//! service code — the same evidence `src/state/quota_rows/ssm_quicksetup.rs`,
//! `.../textract.rs` and `.../verifiedpermissions.rs` name beside each row they build.
//!
//! A code whose quota a source names but whose own LIMIT it does not still answers that quota,
//! because a code that resolves to nothing makes a quota the service publishes look
//! nonexistent; the figure such a row carries is this catalog's own choice of its class's, so
//! this suite asserts only the modelled bound of it. The same holds for a sentence this
//! catalog words from the class of the row's plane rather than from the row's own published
//! text.
//!
//! The harness (`client`, `emulator`, `default_quotas_by_code`, `call_count`,
//! `call_count_at_maximum`) is the one `quota_workflow.rs` owns.

use serde_json::json;

use crate::quota_workflow::{
    call_count, call_count_at_maximum, client, default_quotas_by_code, emulator, Metric,
    DESCRIPTION_MAX_LENGTH, TEXTRACT_USAGE_SERVICE,
};

/// The `ServiceCode`s this suite is about.
const SERVICE_CODES: &[&str] = &["ssm-quicksetup", "textract", "verifiedpermissions"];

/// The `ServiceName` Service Quotas reports for each of them, as the integrated-service
/// inventory registers it.
const SERVICE_NAMES: &[(&str, &str)] = &[
    ("ssm-quicksetup", "AWS Systems Manager - Quicksetup"),
    ("textract", "Amazon Textract"),
    ("verifiedpermissions", "Amazon Verified Permissions"),
];

/// The `AWS/Usage` display name CloudWatch publishes the Quicksetup plane's call counts under,
/// which is the `Service` dimension of every metered row of that catalog.
const SSM_QUICKSETUP_USAGE_SERVICE: &str = "AWS Systems Manager - Quicksetup";

/// The modelled maximum of `ServiceQuota$Value` (`@range 0..10000000000`,
/// `smithy_query(query="shape", shape="ServiceQuota")`).
const VALUE_MAX: f64 = 10_000_000_000.0;

/// What a source available here states about a row's `Description`.
enum Sentence {
    /// The text the service publishes under this code, verbatim.
    Published(&'static str),
    /// No source states this row's own text, and the row carries the wording of the class its
    /// plane belongs to — a choice of this catalog, so only the modelled bound is asserted.
    ClassWording,
    /// The service words no sentence for this row and none for its class either, so the row
    /// publishes none at all.
    Unworded,
}

/// One pinned row: the code, and what a source available here states the service publishes
/// under it.
struct Row {
    service_code: &'static str,
    quota_code: &'static str,
    quota_name: &'static str,
    /// The limit the source states — `None` where it names the code's quota but not that
    /// row's own figure, in which case only the modelled bound is asserted.
    value: Option<f64>,
    adjustable: bool,
    /// `(PeriodValue, PeriodUnit)`, for a row published over a window.
    period: Option<(i64, &'static str)>,
    /// The `AWS/Usage` series the row is metered by, where it publishes one.
    metric: Option<Metric>,
    sentence: Sentence,
}

/// The rows pinned member for member: one per member class a published row can get wrong.
fn rows() -> Vec<Row> {
    vec![
        // ssm-quicksetup — three rates of this service's per-API class, which it publishes as
        // hard limits, over NO window of its own, metered by the operation's `AWS/Usage` call
        // count taken at its largest, and with no sentence at all.
        Row {
            service_code: "ssm-quicksetup",
            quota_code: "L-4BC9630F",
            quota_name: "Rate of GetConfiguration API requests",
            value: Some(5.0),
            adjustable: false,
            period: None,
            metric: Some(call_count_at_maximum(
                SSM_QUICKSETUP_USAGE_SERVICE,
                "GetConfiguration",
            )),
            sentence: Sentence::Unworded,
        },
        Row {
            service_code: "ssm-quicksetup",
            quota_code: "L-F5453BBF",
            quota_name: "Rate of UpdateServiceSettings API requests",
            value: Some(5.0),
            adjustable: false,
            period: None,
            metric: Some(call_count_at_maximum(
                SSM_QUICKSETUP_USAGE_SERVICE,
                "UpdateServiceSettings",
            )),
            sentence: Sentence::Unworded,
        },
        // The configuration-manager create: the recorded listing names the operation under this
        // code but states no figure of its own for it.
        Row {
            service_code: "ssm-quicksetup",
            quota_code: "L-08FD86E5",
            quota_name: "Rate of CreateConfigurationManager API requests",
            value: None,
            adjustable: false,
            period: None,
            metric: Some(call_count_at_maximum(
                SSM_QUICKSETUP_USAGE_SERVICE,
                "CreateConfigurationManager",
            )),
            sentence: Sentence::Unworded,
        },
        // textract — the synchronous TEXT DETECTION: the sentence this service publishes under
        // the code is its throttle sentence FOLLOWED BY the guidance sentence it appends to the
        // limits a caller sizes, so a row that drops the second half re-words the published
        // text. The row's own figure is not stated, so only its bound is asserted.
        Row {
            service_code: "textract",
            quota_code: "L-75788A8B",
            quota_name: "DetectDocumentText throttle limit in transactions per second",
            value: None,
            adjustable: true,
            period: Some((1, "SECOND")),
            metric: Some(call_count(TEXTRACT_USAGE_SERVICE, "DetectDocumentText")),
            sentence: Sentence::Published(
                "The maximum number of transactions per second for the DetectDocumentText \
                 synchronous API that you can perform in this account in the current region. You \
                 can use Textract Service quota calculator \
                 (https://console.aws.amazon.com/textract/home#/quotaCalculator) to estimate the \
                 required value of this limit.",
            ),
        },
        // The TAG REMOVAL: a throttle of this service's class at the figure the recorded listing
        // states for this code, worded with the class of its plane.
        Row {
            service_code: "textract",
            quota_code: "L-C3BB1AF3",
            quota_name: "UntagResource throttle limit in transactions per second",
            value: Some(10.0),
            adjustable: true,
            period: Some((1, "SECOND")),
            metric: Some(call_count(TEXTRACT_USAGE_SERVICE, "UntagResource")),
            sentence: Sentence::ClassWording,
        },
        // The LENDING-ANALYSIS SUMMARY read: the code's operation is stated, its own figure is
        // not.
        Row {
            service_code: "textract",
            quota_code: "L-4CDADAE4",
            quota_name: "GetLendingAnalysisSummary throttle limit in transactions per second",
            value: None,
            adjustable: true,
            period: Some((1, "SECOND")),
            metric: Some(call_count(
                TEXTRACT_USAGE_SERVICE,
                "GetLendingAnalysisSummary",
            )),
            sentence: Sentence::ClassWording,
        },
        // verifiedpermissions — the POLICY-STORE read, counted for the ACCOUNT: its own name
        // states that plane and its sentence names no plane at all, so a row served per policy
        // store reports a ceiling on the wrong plane.
        Row {
            service_code: "verifiedpermissions",
            quota_code: "L-E1924570",
            quota_name: "GetPolicyStore requests per second per Region per account",
            value: Some(10.0),
            adjustable: true,
            period: None,
            metric: None,
            sentence: Sentence::Published(
                "The maximum number of GetPolicyStore requests per second.",
            ),
        },
        // Three rates of the POLICY-STORE plane, each named per Region per policy store and
        // described per policy store, as this service words the plane its own name states.
        Row {
            service_code: "verifiedpermissions",
            quota_code: "L-5CA93A13",
            quota_name: "DeletePolicyTemplate requests per second per Region per policy store",
            value: Some(10.0),
            adjustable: true,
            period: None,
            metric: None,
            sentence: Sentence::Published(
                "The maximum number of DeletePolicyTemplate requests per second per policy store.",
            ),
        },
        Row {
            service_code: "verifiedpermissions",
            quota_code: "L-7CE71035",
            quota_name: "CreatePolicyStoreAlias requests per second per Region per policy store",
            value: Some(10.0),
            adjustable: true,
            period: None,
            metric: None,
            sentence: Sentence::Published(
                "The maximum number of CreatePolicyStoreAlias requests per second per policy \
                 store.",
            ),
        },
        Row {
            service_code: "verifiedpermissions",
            quota_code: "L-DE99D97D",
            quota_name: "BatchGetPolicy requests per second per Region per policy store",
            value: Some(10.0),
            adjustable: true,
            period: None,
            metric: None,
            sentence: Sentence::Published(
                "The maximum number of BatchGetPolicy requests per second per policy store.",
            ),
        },
    ]
}

/// RULE: the row published under a code carries every member of the quota the service publishes
/// UNDER THAT CODE — the same facts read through the listing and through
/// `GetAWSDefaultServiceQuota`, and in every Region, because a published catalog is the
/// service's rather than one Region's view of it.
#[tokio::test]
async fn a_published_code_carries_the_members_of_its_own_quota() {
    let engine = emulator();
    let pinned = rows();

    for region in ["us-west-2", "ap-southeast-2"] {
        let caller = client(&engine, region);
        for service_code in SERVICE_CODES {
            let catalog = default_quotas_by_code(&caller, service_code).await;
            for row in pinned.iter().filter(|row| &row.service_code == service_code) {
                let case = format!("{region} {service_code}/{}", row.quota_code);
                let served = catalog.get(row.quota_code).unwrap_or_else(|| {
                    panic!(
                        "case {case}: a code this service publishes resolves to a row, got none \
                         among {:?}",
                        catalog.keys().collect::<Vec<_>>()
                    )
                });

                let wanted = json!({
                    "QuotaName": row.quota_name,
                    "Unit": "None",
                    "Adjustable": row.adjustable,
                    "GlobalQuota": false,
                    "Period": row.period.map_or(json!(null), |(value, unit)| json!({
                        "PeriodValue": value,
                        "PeriodUnit": unit,
                    })),
                    "UsageMetric": row
                        .metric
                        .as_ref()
                        .map_or(json!(null), Metric::published),
                });
                let actual = json!({
                    "QuotaName": served["QuotaName"],
                    "Unit": served["Unit"],
                    "Adjustable": served["Adjustable"],
                    "GlobalQuota": served["GlobalQuota"],
                    "Period": served.get("Period").cloned().unwrap_or(json!(null)),
                    "UsageMetric": served.get("UsageMetric").cloned().unwrap_or(json!(null)),
                });
                assert_eq!(
                    actual, wanted,
                    "case {case}: expected {wanted}, got {actual}"
                );

                let value = served["Value"].as_f64().unwrap_or(-1.0);
                match row.value {
                    Some(published) => assert_eq!(
                        served["Value"],
                        json!(published),
                        "case {case}: expected the limit published under this code \
                         ({published}), got {value}"
                    ),
                    None => assert!(
                        value > 0.0 && value <= VALUE_MAX,
                        "case {case}: a row whose own figure no source states still publishes \
                         one within its modelled bound, got {value}"
                    ),
                }

                let text = served["Description"].as_str();
                match row.sentence {
                    Sentence::Published(expected) => assert_eq!(
                        text,
                        Some(expected),
                        "case {case}: expected the text published under this code, got {text:?}"
                    ),
                    Sentence::ClassWording => assert!(
                        text.is_some_and(|text| {
                            (1..=DESCRIPTION_MAX_LENGTH).contains(&text.chars().count())
                        }),
                        "case {case}: a row whose own text no source states still publishes one \
                         within its modelled bound, got {text:?}"
                    ),
                    Sentence::Unworded => assert!(
                        text.is_none(),
                        "case {case}: a service that words no sentence for this row publishes \
                         none, got {text:?}"
                    ),
                }

                let single = caller
                    .ok(
                        "GetAWSDefaultServiceQuota",
                        json!({"ServiceCode": service_code, "QuotaCode": row.quota_code}),
                    )
                    .await["Quota"]
                    .clone();
                assert_eq!(
                    &single, served,
                    "case {case}: the single default read returns the record the listing \
                     carries, got {single}"
                );
            }
        }
    }
}

/// RULE, over EVERY row of these three catalogs rather than the pinned ones: a published row
/// names the service it belongs to, both as the `ServiceCode` asked for and as the
/// `ServiceName` the inventory registers, and carries the ARN that resolves the pair
/// `arn:aws:servicequotas:<region>::<serviceCode>/<quotaCode>` — so a client that walked the
/// catalog can address any row it read.
#[tokio::test]
async fn every_published_row_of_these_codes_resolves_its_own_service_and_arn() {
    let engine = emulator();
    let region = "eu-west-1";
    let caller = client(&engine, region);

    for (service_code, service_name) in SERVICE_NAMES {
        let catalog = default_quotas_by_code(&caller, service_code).await;
        assert!(
            !catalog.is_empty(),
            "case {service_code}: the service publishes a default-quota catalog, got none"
        );
        for (code, row) in &catalog {
            let case = format!("{service_code}/{code}");
            assert_eq!(
                (
                    row["ServiceCode"].clone(),
                    row["ServiceName"].clone(),
                    row["QuotaArn"].clone(),
                ),
                (
                    json!(service_code),
                    json!(service_name),
                    json!(format!("arn:aws:servicequotas:{region}::{service_code}/{code}")),
                ),
                "case {case}: expected the row to name its own service and resolve its own ARN, \
                 got {row}"
            );
            if let Some(text) = row["Description"].as_str() {
                assert!(
                    (1..=DESCRIPTION_MAX_LENGTH).contains(&text.chars().count()),
                    "case {case}: a published sentence fits the modelled bound, got {text:?}"
                );
            }
        }
    }
}
