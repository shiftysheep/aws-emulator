// SPDX-License-Identifier: CC0-1.0

//! What every row of a published default-quota catalog SAYS, for the Amplify Gen3,
//! MediaConnect, MediaLive, Payment Cryptography, Private CA Connector for Active Directory,
//! Incident Manager and Connect AI agent service codes, over the wire.
//!
//! THE RULE: for a `ServiceCode` AWS supports, `ListAWSDefaultServiceQuotas` enumerates every
//! default quota AWS publishes for it, each under AWS's own `QuotaCode`, and the row published
//! under a code carries that quota's own published `QuotaName`, `Value`, `Unit`, `Adjustable`
//! and `Description`. The `Description` is AWS's fixed prose for that quota and `Adjustable` is
//! AWS's fact about whether an increase can be requested. A sentence omitted here makes a quota
//! AWS describes look undescribed, and a sentence re-worded here makes a client that diffs the
//! published catalog against AWS see a change AWS never made.
//!
//! The suites that pin ROW BY ROW what each of these codes publishes are
//! `published_rows_amplifygen3_through_wisdom.rs` (amplifygen3, mediaconnect, medialive,
//! ssm-incidents, wisdom) and `catalog_sentences_and_rows_acm_through_pca_connector_ad.rs`
//! (payment-cryptography, pca-connector-ad), so this suite keeps no second copy of those
//! expectations: it asserts what holds over the WHOLE of each of the seven catalogs, however
//! many rows they grow to — every row describes its quota, every per-API rate row describes its
//! OWN throttled operation, and every row reads back identically through the single default
//! read.
//!
//! SOURCE: AWS's published Service Quotas data for each of the seven codes (what `aws
//! service-quotas list-aws-default-service-quotas --service-code <code>` reports) as the
//! recorded listing of that code states it, which is where `src/state/quota_rows/<code>.rs`
//! takes each row from; `smithy_query(query="shape", shape="ServiceQuota")` for the modelled
//! members and for the `@length 0..350` bound every served sentence fits.
//!
//! The harness (`client`, `emulator`, `default_quotas_by_code`, `DESCRIPTION_MAX_LENGTH`) is
//! the one `quota_workflow.rs` owns.

use serde_json::json;

use crate::quota_workflow::{client, default_quotas_by_code, emulator, DESCRIPTION_MAX_LENGTH};

/// The seven catalogs this suite reads.
const SERVICE_CODES: &[&str] = &[
    "amplifygen3",
    "mediaconnect",
    "medialive",
    "payment-cryptography",
    "pca-connector-ad",
    "ssm-incidents",
    "wisdom",
];

/// RULE over each WHOLE catalog rather than one row: every quota these services publish is
/// described, so no row of these seven catalogs answers with a `Description` of `null` or an
/// empty string, and every sentence served fits the modelled bound.
#[tokio::test]
async fn every_row_of_these_catalogs_publishes_a_sentence() {
    let engine = emulator();
    let caller = client(&engine, "eu-west-3");

    let mut rows = 0_usize;
    for service_code in SERVICE_CODES {
        let catalog = default_quotas_by_code(&caller, service_code).await;
        assert!(
            !catalog.is_empty(),
            "case {service_code}: a code AWS publishes quotas for answers rows, got none"
        );
        for (quota_code, quota) in &catalog {
            let case = format!("{service_code}/{quota_code}");
            let served = quota["Description"].as_str().unwrap_or_default();
            assert!(
                (1..=DESCRIPTION_MAX_LENGTH).contains(&served.chars().count()),
                "case {case}: a quota these services describe publishes a sentence within the \
                 modelled bound, got {quota}"
            );
            rows += 1;
        }
    }
    assert!(
        rows >= 40,
        "expected the whole published set of these seven catalogs, got {rows} rows"
    );
}

/// RULE over a CLASS rather than a row: the per-API rate rows of these services name THEIR OWN
/// throttled operation in the sentence they publish, so no rate row carries a neighbouring
/// operation's text.
#[tokio::test]
async fn a_per_api_rate_row_describes_its_own_operation() {
    let engine = emulator();
    let caller = client(&engine, "sa-east-1");

    // The three services whose catalogs publish a rate per operation, and how each words the
    // throttled operation into the quota's own name.
    let classes: &[(&str, &str)] = &[
        ("pca-connector-ad", "Rate of {} requests"),
        ("ssm-incidents", "{} requests per second"),
        ("wisdom", "Rate of API requests for {}"),
    ];
    let mut seen = 0_usize;
    for (service_code, name_form) in classes {
        let catalog = default_quotas_by_code(&caller, service_code).await;
        let (prefix, suffix) = name_form
            .split_once("{}")
            .expect("the name form of a rate class names where the operation sits");
        for (quota_code, quota) in &catalog {
            let name = quota["QuotaName"].as_str().unwrap_or_default();
            let Some(api) = name
                .strip_prefix(prefix)
                .and_then(|rest| rest.strip_suffix(suffix))
            else {
                continue;
            };
            let case = format!("{service_code}/{quota_code}");
            let served = quota["Description"].as_str().unwrap_or_default();
            assert!(
                served.contains(api),
                "case {case}: a rate row names the operation it throttles ({api}) in its \
                 sentence, got {served:?}"
            );
            // And the window the rate is measured on, which is what makes it a rate at all.
            assert_eq!(
                quota["Period"],
                json!({"PeriodValue": 1, "PeriodUnit": "SECOND"}),
                "case {case}: a per-second rate is published over the one-second window, got \
                 {quota}"
            );
            seen += 1;
        }
    }
    assert!(
        seen >= 10,
        "expected the rate rows of these three catalogs, got {seen}"
    );
}

/// RULE over each WHOLE catalog: the record a code answers is ONE record, so every row of the
/// listing comes back member for member from the single default read of the same code — in
/// every Region, because the catalog is published per Region while the facts it carries are the
/// service's.
#[tokio::test]
async fn every_row_reads_back_identically_through_the_single_default_read() {
    let engine = emulator();

    for region in ["us-east-2", "ap-northeast-1"] {
        let caller = client(&engine, region);
        for service_code in SERVICE_CODES {
            let catalog = default_quotas_by_code(&caller, service_code).await;
            for (quota_code, listed) in &catalog {
                let case = format!("{region} {service_code}/{quota_code}");
                let single = caller
                    .ok(
                        "GetAWSDefaultServiceQuota",
                        json!({"ServiceCode": service_code, "QuotaCode": quota_code}),
                    )
                    .await["Quota"]
                    .clone();
                assert_eq!(
                    &single, listed,
                    "case {case}: the single default read returns the record the listing \
                     carries, got {single}"
                );
                assert_eq!(
                    single["QuotaArn"],
                    json!(format!(
                        "arn:aws:servicequotas:{region}::{service_code}/{quota_code}"
                    )),
                    "case {case}: an AWS-default quota's ARN names the Region, the service code \
                     and the quota code, got {single}"
                );
            }
        }
    }
}
