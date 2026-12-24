// SPDX-License-Identifier: CC0-1.0

//! Every `QuotaCode` a service code publishes answers with ITS OWN published facts.
//!
//! `ListAWSDefaultServiceQuotas` reports AWS's published default-quota data for a
//! `ServiceCode`: every quota that code publishes, each row carrying the `QuotaName`,
//! `Value`, `Unit`, `Adjustable`, `Period`, `UsageMetric` and `Description` published under
//! THAT code. Two faults break that rule and both are asserted here:
//!
//! * a code the catalog does not carry resolves to nothing, so a quota that exists in AWS
//!   reads back as nonexistent — for a service code with no rows at all, the whole catalog
//!   does;
//! * a row published with a limit taken from a NEIGHBOUR of its class reports a limit that
//!   is not the one published under its code, so a client sizing a workload against it
//!   sizes against another quota.
//!
//! The table spans the class rather than one shape: ten service codes, values from 1 to
//! 100000, the countable `None` unit beside `Count` and `Count/Second`, rows published over
//! a one-second window and rows published over none, metered and unmetered rows, and
//! descriptions that are absent, that are the class's own sentence, and that carry a
//! further carve-out clause after it. Each row is read twice — out of the listing and
//! through `GetAWSDefaultServiceQuota` — because a code has to resolve on both planes.
//!
//! The harness (`client`, `emulator`, `default_quotas_by_code`) is the one
//! `quota_workflow.rs` owns.

use serde_json::{json, Value};

use crate::quota_workflow::{
    call_count, client, default_quotas_by_code, emulator, Metric, ACM_USAGE_SERVICE,
    AGENT_REGISTRY_USAGE_SERVICE, TEXTRACT_USAGE_SERVICE, TRUSTED_ADVISOR_USAGE_SERVICE,
};

/// One published default-quota row, as the catalog publishes it under its code.
struct Row {
    service_code: &'static str,
    quota_code: &'static str,
    quota_name: &'static str,
    value: f64,
    unit: &'static str,
    adjustable: bool,
    /// The sentence published under the code, where the evidence behind the catalog states
    /// one; `None` pins no sentence (see the assertion loop), because a sentence the
    /// catalog chose for a row is not a published fact.
    description: Option<&'static str>,
    /// `(PeriodValue, PeriodUnit)` for a quota published over a window.
    period: Option<(i64, &'static str)>,
    /// The `AWS/Usage` series the row is metered by, for a metered row.
    metric: Option<Metric>,
}

/// A row with the shape most of these rows have: countable, adjustable, over no window and
/// metered by nothing.
const fn row(
    service_code: &'static str,
    quota_code: &'static str,
    quota_name: &'static str,
    value: f64,
) -> Row {
    Row {
        service_code,
        quota_code,
        quota_name,
        value,
        unit: "None",
        adjustable: true,
        description: None,
        period: None,
        metric: None,
    }
}

/// The one-second window a rate row is published over.
const PER_SECOND: Option<(i64, &str)> = Some((1, "SECOND"));

/// The rows this suite pins.
///
/// SOURCE: AWS's published Service Quotas data for each `ServiceCode` (what `aws
/// service-quotas list-aws-default-service-quotas --service-code <code>` reports), as
/// `src/state/quota_rows/<service>.rs` carries it, and the recorded default-quota listing
/// of each code for which `QuotaCode` publishes which quota and what its limit is.
fn rows() -> Vec<Row> {
    vec![
        // acm — the per-code limits of the ACME-endpoint rate class: the four codes whose
        // own figure the evidence states, at four DIFFERENT limits, which is the fact a
        // class-wide figure erases.
        Row {
            description: Some("The maximum number of ListAcmeDomainValidations API requests per second."),
            period: PER_SECOND,
            metric: Some(call_count(ACM_USAGE_SERVICE, "ListAcmeDomainValidations")),
            ..row(
                "acm",
                "L-DD60D132",
                "Rate of ListAcmeDomainValidations API requests",
                30.0,
            )
        },
        Row {
            description: Some("The maximum number of UpdateAcmeEndpoint API requests per second."),
            period: PER_SECOND,
            metric: Some(call_count(ACM_USAGE_SERVICE, "UpdateAcmeEndpoint")),
            ..row(
                "acm",
                "L-8849A1A8",
                "Rate of UpdateAcmeEndpoint API requests",
                20.0,
            )
        },
        Row {
            description: Some(
                "The maximum number of CreateAcmeDomainValidation API requests per second.",
            ),
            period: PER_SECOND,
            metric: Some(call_count(ACM_USAGE_SERVICE, "CreateAcmeDomainValidation")),
            ..row(
                "acm",
                "L-74BB4A99",
                "Rate of CreateAcmeDomainValidation API requests",
                5.0,
            )
        },
        Row {
            description: Some(
                "The maximum number of RevokeCertificate requests per second to an ACME \
                 endpoint (Public CA).",
            ),
            period: PER_SECOND,
            metric: Some(call_count(ACM_USAGE_SERVICE, "RevokeCertificate")),
            ..row(
                "acm",
                "L-4C8B8B5F",
                "Rate of RevokeCertificate requests (Public CA)",
                1.0,
            )
        },
        // The same service's rate published under the other name form it states, at a
        // limit three orders of magnitude above the rest of the catalog's, and as the hard
        // limit the evidence states for it.
        Row {
            adjustable: false,
            period: PER_SECOND,
            metric: Some(call_count(ACM_USAGE_SERVICE, "CreateTimeStamp")),
            ..row(
                "acm",
                "L-274E3CDD",
                "Throttle rate limit for CreateTimeStamp",
                1000.0,
            )
        },
        // acm-pca — four codes that resolved to nothing, each a row of this service's own
        // rate class: published as a hard limit, over the window the rate is measured on
        // and metered by nothing.
        Row {
            adjustable: false,
            description: Some(
                "The maximum number of RestoreCertificateAuthority requests that can be \
                 performed in an account in the current Region each second.",
            ),
            period: PER_SECOND,
            ..row(
                "acm-pca",
                "L-F3EBB4C3",
                "Rate of RestoreCertificateAuthority requests",
                20.0,
            )
        },
        Row {
            adjustable: false,
            description: Some(
                "The maximum number of UpdateCertificateAuthority requests that can be \
                 performed in an account in the current Region each second.",
            ),
            period: PER_SECOND,
            ..row(
                "acm-pca",
                "L-8FDDE81D",
                "Rate of UpdateCertificateAuthority requests",
                10.0,
            )
        },
        Row {
            adjustable: false,
            description: Some(
                "The maximum number of TagCertificateAuthority requests that can be performed \
                 in an account in the current Region each second.",
            ),
            period: PER_SECOND,
            ..row(
                "acm-pca",
                "L-E464E2C8",
                "Rate of TagCertificateAuthority requests",
                10.0,
            )
        },
        Row {
            adjustable: false,
            description: Some(
                "The maximum number of RevokeCertificate requests that can be performed in an \
                 account in the current Region each second.",
            ),
            period: PER_SECOND,
            ..row("acm-pca", "L-8842A328", "Rate of RevokeCertificate requests", 20.0)
        },
        // aco-automation — the event-starting throttle, published as a hard limit with the
        // sentence this service words its throttle class with.
        Row {
            adjustable: false,
            description: Some(
                "Maximum number of StartAutomationEvent requests you can make per second per \
                 account in the current region.",
            ),
            period: PER_SECOND,
            ..row(
                "aco-automation",
                "L-E8A3BF3D",
                "Throttle rate limit for StartAutomationEvent",
                5.0,
            )
        },
        // agent-registry — the KEYWORD-search rate the two carve-out sentences below name
        // as the quota those searches are counted against, published in calls per second
        // and metered by its own call count.
        Row {
            unit: "Count/Second",
            period: PER_SECOND,
            metric: Some(call_count(
                AGENT_REGISTRY_USAGE_SERVICE,
                "InvokeRegistryMcp KEYWORD search",
            )),
            ..row(
                "agent-registry",
                "L-7AB80D39",
                "InvokeRegistryMcp KEYWORD search requests per second",
                50.0,
            )
        },
        Row {
            unit: "Count/Second",
            description: Some(
                "The maximum number of QuarantineRegisteredWorkload API requests per second \
                 per account per Region",
            ),
            period: PER_SECOND,
            metric: Some(call_count(
                AGENT_REGISTRY_USAGE_SERVICE,
                "QuarantineRegisteredWorkload",
            )),
            ..row(
                "agent-registry",
                "L-C39ACAB3",
                "QuarantineRegisteredWorkload requests per second",
                1.0,
            )
        },
        // The two rows whose published sentence carries a CARVE-OUT clause after the
        // class's own: the requests counted against the rate above are named as excluded,
        // so the whole sentence is published rather than its first clause alone.
        Row {
            unit: "Count/Second",
            description: Some(
                "The maximum number of InvokeRegistryMcp API requests per second per account \
                 per Region. KEYWORD searches using the \
                 search_discoverable_registry_records_paginated tool are excluded, as they \
                 have their own quota.",
            ),
            period: PER_SECOND,
            metric: Some(call_count(AGENT_REGISTRY_USAGE_SERVICE, "InvokeRegistryMcp")),
            ..row(
                "agent-registry",
                "L-7F384C37",
                "InvokeRegistryMcp requests per second",
                10.0,
            )
        },
        Row {
            unit: "Count/Second",
            description: Some(
                "The maximum number of SearchDiscoverableRegistryRecords API requests per \
                 second per account per Region. Requests with searchType KEYWORD are \
                 excluded, as they have their own quota.",
            ),
            period: PER_SECOND,
            metric: Some(call_count(
                AGENT_REGISTRY_USAGE_SERVICE,
                "SearchDiscoverableRegistryRecords",
            )),
            ..row(
                "agent-registry",
                "L-255B1802",
                "SearchDiscoverableRegistryRecords requests per second",
                10.0,
            )
        },
        // aidevops — three planes of an agent space that resolved to nothing, published in
        // this service's own `Count` unit and named by the plane's slug.
        Row {
            unit: "Count",
            ..row(
                "aidevops",
                "L-0178C38B",
                "aws-orgs-associations-per-agent-space",
                20.0,
            )
        },
        Row {
            unit: "Count",
            ..row(
                "aidevops",
                "L-10E2D25F",
                "aws-orgs-secondary-accounts-per-agent-space",
                3000.0,
            )
        },
        Row {
            unit: "Count",
            ..row(
                "aidevops",
                "L-4C5B12AA",
                "concurrent-code-change-risk-analyses-per-agent-space",
                10.0,
            )
        },
        // aws-marketplace — the listing-attribute throttle of the Discovery plane,
        // published as a hard limit with the sentence that plane's class is worded with and
        // over no window at all.
        Row {
            adjustable: false,
            description: Some(
                "The maximum number of ListListingAttributes requests that you can make per \
                 second per account.",
            ),
            ..row(
                "aws-marketplace",
                "L-CA828333",
                "[AWS Marketplace Discovery] ListListingAttributes throttle quota",
                5.0,
            )
        },
        // textract — a service code whose catalog was empty: three throttle limits, each in
        // transactions per second over the window they are measured on, metered by the
        // operation's own call count and described for the plane the transactions are
        // counted on.
        Row {
            description: Some(
                "The maximum number of transactions per second for the \
                 StartDocumentTextDetection asynchronous API that you can perform in this \
                 account in the current region. You can use Textract Service quota \
                 calculator (https://console.aws.amazon.com/textract/home#/quotaCalculator) \
                 to estimate the required value of this limit.",
            ),
            period: PER_SECOND,
            metric: Some(call_count(TEXTRACT_USAGE_SERVICE, "StartDocumentTextDetection")),
            ..row(
                "textract",
                "L-AE9E2453",
                "StartDocumentTextDetection throttle limit in transactions per second",
                50.0,
            )
        },
        Row {
            description: Some(
                "The maximum number of transactions per second for the GetLendingAnalysis \
                 asynchronous API that you can perform in this account in the current \
                 region.",
            ),
            period: PER_SECOND,
            metric: Some(call_count(TEXTRACT_USAGE_SERVICE, "GetLendingAnalysis")),
            ..row(
                "textract",
                "L-78993479",
                "GetLendingAnalysis throttle limit in transactions per second",
                25.0,
            )
        },
        // The one Textract row published as a HARD limit, at the smallest limit of this
        // table.
        Row {
            adjustable: false,
            period: PER_SECOND,
            metric: Some(call_count(TEXTRACT_USAGE_SERVICE, "CreateAdapterVersion")),
            ..row(
                "textract",
                "L-F94EF855",
                "CreateAdapterVersion throttle limit in transactions per second",
                1.0,
            )
        },
        // trustedadvisor — likewise empty: the rate of its organization-recommendation
        // listing, published as a hard limit and metered by that operation's call count.
        Row {
            adjustable: false,
            description: Some(
                "The maximum number of ListOrganizationRecommendations API requests per \
                 second that you can perform in this account in the current Region.",
            ),
            period: PER_SECOND,
            metric: Some(call_count(
                TRUSTED_ADVISOR_USAGE_SERVICE,
                "ListOrganizationRecommendations",
            )),
            ..row(
                "trustedadvisor",
                "L-49DFB93E",
                "Rate of ListOrganizationRecommendations API requests",
                10.0,
            )
        },
        // verifiedpermissions — a rate named for the plane it is counted on, published over
        // no window of its own, and the one row of that catalog published for the ACCOUNT
        // plane rather than for a policy store.
        Row {
            description: Some(
                "The maximum number of DeleteIdentitySource requests per second per policy \
                 store.",
            ),
            ..row(
                "verifiedpermissions",
                "L-38A7DE67",
                "DeleteIdentitySource requests per second per Region per policy store",
                1.0,
            )
        },
        Row {
            adjustable: false,
            ..row(
                "verifiedpermissions",
                "L-3F1C6115",
                "CreatePolicyStore requests per second per Region per account",
                1.0,
            )
        },
        // voiceid — three planes of one domain, spanning the smallest and the largest limit
        // of this table, and the requests one batch job of each kind may carry.
        Row {
            description: Some("The maximum number of speakers you can enroll per domain."),
            ..row("voiceid", "L-65FE7850", "Speakers per domain", 100_000.0)
        },
        Row {
            description: Some("The maximum number of watchlists you can have per domain."),
            ..row("voiceid", "L-3790424B", "Watchlists per domain", 3.0)
        },
        Row {
            description: Some(
                "The maximum number of active speaker enrollment jobs you can have per \
                 domain.",
            ),
            ..row(
                "voiceid",
                "L-55441DAB",
                "Active speaker enrollment jobs per domain",
                1.0,
            )
        },
        row(
            "voiceid",
            "L-9EB99B73",
            "Speaker enrollment requests per speaker enrollment job",
            10_000.0,
        ),
    ]
}

/// The facts a row publishes, as both planes report them.
fn published_facts(record: &Value, row: &Row) -> Value {
    let mut facts = json!({
        "QuotaName": record["QuotaName"],
        "Value": record["Value"],
        "Unit": record["Unit"],
        "Adjustable": record["Adjustable"],
        "Period": record.get("Period").cloned().unwrap_or(Value::Null),
        "UsageMetric": record.get("UsageMetric").cloned().unwrap_or(Value::Null),
    });
    // A sentence this catalog chose rather than sourced is not pinned: only the rows whose
    // own text the evidence states carry one here.
    if row.description.is_some() {
        facts["Description"] = record.get("Description").cloned().unwrap_or(Value::Null);
    }
    facts
}

/// The facts the row is expected to publish, in the same shape.
fn expected_facts(row: &Row) -> Value {
    let mut facts = json!({
        "QuotaName": row.quota_name,
        "Value": row.value,
        "Unit": row.unit,
        "Adjustable": row.adjustable,
        "Period": row.period.map_or(Value::Null, |(value, unit)| json!({
            "PeriodValue": value,
            "PeriodUnit": unit,
        })),
        "UsageMetric": row
            .metric
            .as_ref()
            .map_or(Value::Null, Metric::published),
    });
    if let Some(description) = row.description {
        facts["Description"] = json!(description);
    }
    facts
}

/// RULE: a service code's default-quota listing reports every quota published under that
/// code, each row carrying the facts published under ITS OWN code.
#[tokio::test]
async fn every_published_code_reports_the_facts_published_under_it() {
    let engine = emulator();
    let caller = client(&engine, "us-west-2");

    let mut catalogs: std::collections::BTreeMap<&str, std::collections::BTreeMap<String, Value>> =
        std::collections::BTreeMap::new();
    for row in rows() {
        if !catalogs.contains_key(row.service_code) {
            let catalog = default_quotas_by_code(&caller, row.service_code).await;
            catalogs.insert(row.service_code, catalog);
        }
        let case = format!("{}/{}", row.service_code, row.quota_code);
        let published = catalogs[row.service_code]
            .get(row.quota_code)
            .unwrap_or_else(|| {
                panic!(
                    "case {case}: the code publishes a row, got the codes {:?}",
                    catalogs[row.service_code].keys().collect::<Vec<_>>()
                )
            });
        assert_eq!(
            published_facts(published, &row),
            expected_facts(&row),
            "case {case}: expected the facts published under this code, got {published}"
        );
        assert_eq!(
            published["QuotaArn"],
            json!(format!(
                "arn:aws:servicequotas:us-west-2::{}/{}",
                row.service_code, row.quota_code
            )),
            "case {case}: an AWS-default quota's ARN names the Region and no account, got \
             {published}"
        );
    }
}

/// RULE, on the single-row plane: the same code resolves to the same facts through
/// `GetAWSDefaultServiceQuota`, so a client that looks one quota up reads what the listing
/// reports for it.
#[tokio::test]
async fn every_published_code_resolves_through_the_default_read() {
    let engine = emulator();
    let caller = client(&engine, "eu-central-1");

    for row in rows() {
        let case = format!("{}/{}", row.service_code, row.quota_code);
        let read = caller
            .ok(
                "GetAWSDefaultServiceQuota",
                json!({"ServiceCode": row.service_code, "QuotaCode": row.quota_code}),
            )
            .await["Quota"]
            .clone();
        assert_eq!(
            published_facts(&read, &row),
            expected_facts(&row),
            "case {case}: the single read resolves the same row, got {read}"
        );
    }
}

/// RULE, stated the other way round: a limit belongs to the code it is published under, so
/// a catalog whose rows share one class publishes the limits of its own codes rather than
/// one figure for all of them.
#[tokio::test]
async fn a_rate_row_carries_its_own_limit_rather_than_its_classs() {
    let engine = emulator();
    let caller = client(&engine, "us-east-1");

    for (service_code, least_distinct) in [("acm", 5_usize), ("acm-pca", 5), ("aidevops", 5)] {
        let catalog = default_quotas_by_code(&caller, service_code).await;
        let limits: std::collections::BTreeSet<String> = catalog
            .values()
            .map(|quota| quota["Value"].to_string())
            .collect();
        assert!(
            limits.len() >= least_distinct,
            "case {service_code}: expected at least {least_distinct} distinct published \
             limits across the catalog, got {limits:?}"
        );
    }
}
