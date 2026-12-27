// SPDX-License-Identifier: CC0-1.0

//! The SENTENCE, the limit and the usage series a default-quota row publishes under its own
//! `QuotaCode`.
//!
//! THE RULE: a row published under a `QuotaCode` carries the `Description`, `Value` and
//! `UsageMetric` AWS publishes UNDER THAT CODE, word for word and figure for figure — never
//! the wording, the limit or the series of a neighbouring row of the same class. A class
//! constructor fills the members the class really shares; a member AWS states for one code
//! alone is that code's, so a row AWS words differently from its siblings is published in its
//! own words rather than in theirs, and a row AWS publishes at a different limit from its
//! siblings keeps its own.
//!
//! The rows below span what the rule generalises over:
//!
//! * four services, so the rule is not a property of one catalog;
//! * a sentence that COUNTS a plane and one that MEASURES a size, with the unit it is
//!   reported in named inside the sentence rather than in `Unit`;
//! * a sentence closed with a stop and one published without one;
//! * a sentence carrying a parenthetical in the middle of its counted phrase, and one whose
//!   parenthetical qualifies the part at the end;
//! * two rows of ONE class whose sentences differ only in that qualifier, asserted together,
//!   so the class constructor cannot answer one with the other's text;
//! * two rows of one class whose sentences name DIFFERENT operations, each with its own
//!   `AWS/Usage` `Resource` dimension;
//! * two rows of one class published at different limits, so a sibling's figure cannot stand
//!   in for a row's own;
//! * two rows of one class whose sentences are worded differently, one a plain measured
//!   phrase and one a TOTAL, in different units;
//! * the two ARTIFACT planes of one workflow action, whose sentences differ only in the
//!   direction the artifacts move, so a class constructor cannot answer one with the other's
//!   text.
//!
//! SOURCE for every expectation: the recorded `ListAWSDefaultServiceQuotas` response of each
//! `ServiceCode`, which states the sentence, the limit and the usage series published under
//! each code; the row tables live in `src/state/quota_rows/<code>.rs`, whose doc comments
//! name the per-row sources.
//!
//! The harness (`client`, `emulator`, `default_quotas_by_code`) is the one
//! `quota_workflow.rs` owns.

use std::collections::BTreeMap;

use serde_json::{json, Value};

use crate::quota_workflow::{client, default_quotas_by_code, emulator, Client};

/// One published row, as this suite pins it.
struct Row {
    service_code: &'static str,
    quota_code: &'static str,
    quota_name: &'static str,
    value: f64,
    unit: &'static str,
    adjustable: bool,
    /// The sentence AWS publishes under this code, or `None` for a code whose own sentence
    /// no source available here states — such a row publishes none at all.
    description: Option<&'static str>,
    /// `(PeriodValue, PeriodUnit)` for a row published over a window.
    period: Option<(i64, &'static str)>,
    /// The `AWS/Usage` `Resource` dimension the row's call count is published under, for a
    /// metered row.
    usage_resource: Option<&'static str>,
}

/// A counted or measured plane: no window, no usage series.
const fn plane(
    service_code: &'static str,
    quota_code: &'static str,
    quota_name: &'static str,
    value: f64,
    adjustable: bool,
    description: Option<&'static str>,
) -> Row {
    Row {
        service_code,
        quota_code,
        quota_name,
        value,
        unit: "None",
        adjustable,
        description,
        period: None,
        usage_resource: None,
    }
}

/// An AWS KMS per-second rate, metered by the `AWS/Usage` call count of what it throttles.
const fn kms_rate(
    quota_code: &'static str,
    quota_name: &'static str,
    value: f64,
    description: &'static str,
    usage_resource: &'static str,
) -> Row {
    Row {
        service_code: "kms",
        quota_code,
        quota_name,
        value,
        unit: "None",
        adjustable: true,
        description: Some(description),
        period: Some((1, "SECOND")),
        usage_resource: Some(usage_resource),
    }
}

/// The rows this suite pins.
const ROWS: &[Row] = &[
    // codecatalyst — the PROJECT plane of a space, whose counted sentence closes with a stop,
    // and the SLACK CHANNEL plane, whose counted sentence is published without one: the stop
    // is a fact of the row, so neither row may take the other's shape.
    plane(
        "codecatalyst",
        "L-109E3AB2",
        "Projects per space",
        100.0,
        true,
        Some("The maximum number of projects per space."),
    ),
    plane(
        "codecatalyst",
        "L-45B15694",
        "Slack channels per space",
        500.0,
        false,
        Some("The maximum number of Slack channels per space"),
    ),
    // The pull-request plane, whose counted phrase carries a parenthetical in the MIDDLE,
    // naming the states the total covers.
    plane(
        "codecatalyst",
        "L-401675F7",
        "Total pull requests per space",
        10_000.0,
        true,
        Some("The maximum number of (open or otherwise) pull requests per space."),
    ),
    // The two MEASURED planes of the same service: each names the unit its size is reported
    // in inside the sentence, in the two units the service reports sizes in, while `Unit`
    // carries the measure the listing publishes for the row.
    Row {
        unit: "Kilobits",
        ..plane(
            "codecatalyst",
            "L-3A718BEC",
            "Workflow definition file size",
            256.0,
            false,
            Some("The maximum size (in KiB) of a workflow definition file."),
        )
    },
    Row {
        unit: "Megabits",
        ..plane(
            "codecatalyst",
            "L-66F8F842",
            "Metadata per commit",
            6.0,
            false,
            Some("The maximum size (in MiB) of the combined metadata per commit."),
        )
    },
    // A third MEASURED plane of the same service, in a third unit, whose sentence words the
    // size as a TOTAL rather than taking the form the two above share: the sentence is the
    // row's own, not the class's.
    Row {
        unit: "Gigabits",
        ..plane(
            "codecatalyst",
            "L-2C23F8E7",
            "Git blob size",
            2.0,
            false,
            Some("The maximum size (in GiB) of a single git blob per commit."),
        )
    },
    Row {
        unit: "Kilobits",
        ..plane(
            "codecatalyst",
            "L-8DC0AB7E",
            "Workflows output variables size",
            120.0,
            false,
            Some("The maximum total size (in KiB) of a single action's output variables."),
        )
    },
    // The source-REPOSITORY plane of a space, whose counted phrase names the SOURCE
    // repositories it bounds rather than the package repositories this service's other
    // repository rows count; the REFERENCES of one push, whose counted phrase names the three
    // kinds of reference change a push covers; and the two ARTIFACT planes of one workflow
    // action, asserted together, whose sentences differ only in the direction the artifacts
    // move, so a class constructor cannot answer one with the other's text.
    plane(
        "codecatalyst",
        "L-16D06E6F",
        "Repositories per space",
        5000.0,
        true,
        Some("The maximum number of source repositories per space."),
    ),
    plane(
        "codecatalyst",
        "L-079FC7E0",
        "References per push",
        4000.0,
        false,
        Some(
            "The maximum number of references per push, including create, delete, and update.",
        ),
    ),
    plane(
        "codecatalyst",
        "L-9C14627A",
        "Workflows input artifacts per action",
        10.0,
        false,
        Some("The maximum number of input artifacts per action in a workflow."),
    ),
    plane(
        "codecatalyst",
        "L-F1F2445C",
        "Workflows output artifacts per action",
        10.0,
        false,
        Some("The maximum number of output artifacts per action in a workflow."),
    ),
    // datapipeline — two rows of ONE class, the UTF-8 byte-size planes of a pipeline
    // definition. Their sentences differ only in the qualifier the published text closes the
    // counted part with: the bytes counted for a whole object are the ones its field names
    // take up as well, which the per-field row's sentence qualifies with nothing.
    plane(
        "datapipeline",
        "L-F1DEF7D4",
        "Number of UTF8 bytes per field",
        10_240.0,
        false,
        Some("The maximum number of UTF8 bytes per field."),
    ),
    plane(
        "datapipeline",
        "L-A7452F9F",
        "Number of UTF8 bytes per object",
        15_360.0,
        false,
        Some("The maximum number of UTF8 bytes per object (including field names)."),
    ),
    // ec2-ipam — the ALLOCATION plane of one pool, worded around the container the
    // allocations are held IN, beside a row of the per-IPAM class, worded `per` its
    // container: two wordings of one shape, each published under its own code.
    plane(
        "ec2-ipam",
        "L-BE3D23C2",
        "Allocations per IPAM pool",
        550_000.0,
        true,
        Some("The maximum number of allocations you can have in an IPAM pool."),
    ),
    plane(
        "ec2-ipam",
        "L-F493CFD2",
        "Scopes per IPAM",
        5.0,
        true,
        Some("The maximum number of scopes you can have per IPAM."),
    ),
    // kms — the two SHARED cryptographic-operation rates. Each sentence names the operations
    // ITS key kind admits (the ECC and SM2 row naming a different set per kind, and the
    // Regions one of those kinds is offered in), and each call count is published under its
    // own `Resource` dimension, so a dashboard built from the row resolves the series the
    // quota is actually metered on.
    kms_rate(
        "L-2AC98190",
        "Cryptographic operations (RSA) request rate",
        1000.0,
        "Maximum requests for cryptographic operations with RSA CMKs per second. This shared \
         quota applies to Encrypt, Decrypt, ReEncrypt, Sign, and Verify requests using RSA \
         CMKs. When you reach this quota, KMS rejects this type of request for the remainder \
         of the interval.",
        "CryptographicOperationsRsa",
    ),
    kms_rate(
        "L-DC14942D",
        "Cryptographic operations (ECC & SM2) request rate",
        1000.0,
        "Maximum DeriveSharedSecret, Sign, and Verify requests with ECC KMS keys and Decrypt, \
         DeriveSharedSecret, Encrypt, Sign, and Verify requests with SM2 (China Regions only) \
         KMS keys per second. When you reach this quota, KMS rejects this type of request for \
         the remainder of the interval.",
        "CryptographicOperationsEcc",
    ),
    // The two data-key-pair rates, one per key spec: one class, one sentence form — and two
    // LIMITS, the larger spec served at the lower rate, so neither row may carry the other's
    // figure.
    kms_rate(
        "L-AE57B391",
        "GenerateDataKeyPair (RSA_3072) request rate",
        4.0,
        "Maximum requests per second to generate RSA_3072 data key pairs. This shared quota \
         applies to GenerateDataKeyPair and GenerateDataKeyPairWithoutPlaintext requests for \
         RSA_3072 data key pairs. When you reach this quota, KMS rejects this type of request \
         for the remainder of the interval.",
        "GenerateDataKeyPair-RSA_3072",
    ),
    kms_rate(
        "L-FCE4492D",
        "GenerateDataKeyPair (RSA_4096) request rate",
        1.0,
        "Maximum requests per second to generate RSA_4096 data key pairs. This shared quota \
         applies to GenerateDataKeyPair and GenerateDataKeyPairWithoutPlaintext requests for \
         RSA_4096 data key pairs. When you reach this quota, KMS rejects this type of request \
         for the remainder of the interval.",
        "GenerateDataKeyPair-RSA_4096",
    ),
    // One row of the PER-OPERATION rate class, whose sentence is that class's fixed text
    // around the operation it throttles and whose series names that same operation.
    kms_rate(
        "L-A2A30EC6",
        "GetKeyPolicy request rate",
        1000.0,
        "Maximum GetKeyPolicy requests per second. When you reach this quota, KMS rejects \
         requests for this operation for the remainder of the interval.",
        "GetKeyPolicy",
    ),
];

/// The modelled maximum length of `ServiceQuota$Description`
/// (`smithy_query(query="shape", shape="ServiceQuota")`: `QuotaDescription`, `@length` 0..350).
const DESCRIPTION_MAX_LENGTH: usize = 350;

/// Every catalog these rows belong to, keyed by `QuotaCode`, walked once.
async fn catalogs(caller: &Client) -> BTreeMap<&'static str, BTreeMap<String, Value>> {
    let mut catalogs: BTreeMap<&'static str, BTreeMap<String, Value>> = BTreeMap::new();
    for service_code in ROWS.iter().map(|row| row.service_code) {
        if !catalogs.contains_key(service_code) {
            catalogs.insert(
                service_code,
                default_quotas_by_code(caller, service_code).await,
            );
        }
    }
    catalogs
}

/// RULE: each row publishes, under its own code, the sentence, the limit and the usage series
/// AWS publishes there — through the listing and through the code-keyed single read alike.
#[tokio::test]
async fn a_row_publishes_the_sentence_and_the_limit_stated_under_its_own_code() {
    let engine = emulator();
    let region = "eu-west-2";
    let caller = client(&engine, region);

    let catalogs = catalogs(&caller).await;
    for row in ROWS {
        let case = format!("{}/{}", row.service_code, row.quota_code);
        let listed = catalogs[row.service_code]
            .get(row.quota_code)
            .unwrap_or_else(|| {
                panic!(
                    "case {case}: every code this catalog publishes keeps a row, got the codes \
                     {:?}",
                    catalogs[row.service_code].keys().collect::<Vec<_>>()
                )
            });

        assert_eq!(
            (
                listed["QuotaName"].as_str(),
                listed["Value"].as_f64(),
                listed["Unit"].as_str(),
                listed["Adjustable"].as_bool(),
                listed["GlobalQuota"].as_bool(),
            ),
            (
                Some(row.quota_name),
                Some(row.value),
                Some(row.unit),
                Some(row.adjustable),
                Some(false),
            ),
            "case {case}: expected the quota AWS publishes under this code, got {listed}"
        );
        assert_eq!(
            listed["Description"].as_str(),
            row.description,
            "case {case}: expected the sentence AWS publishes under this code, got {listed}"
        );
        if let Some(description) = row.description {
            assert!(
                description.chars().count() <= DESCRIPTION_MAX_LENGTH,
                "case {case}: a published sentence fits the modelled bound, got {} characters",
                description.chars().count()
            );
        }
        assert_eq!(
            listed["Period"],
            match row.period {
                Some((value, unit)) => json!({"PeriodValue": value, "PeriodUnit": unit}),
                None => Value::Null,
            },
            "case {case}: a rate is published over its own window and a plane over none, got \
             {listed}"
        );
        assert_eq!(
            listed["UsageMetric"],
            match row.usage_resource {
                Some(usage_resource) => json!({
                    "MetricNamespace": "AWS/Usage",
                    "MetricName": "CallCount",
                    "MetricStatisticRecommendation": "Sum",
                    "MetricDimensions": {
                        "Service": "KMS",
                        "Resource": usage_resource,
                        "Type": "API",
                        "Class": "None",
                    },
                }),
                None => Value::Null,
            },
            "case {case}: expected the series this quota's usage is published in, got {listed}"
        );
        assert_eq!(
            listed["QuotaArn"],
            json!(format!(
                "arn:aws:servicequotas:{region}::{}/{}",
                row.service_code, row.quota_code
            )),
            "case {case}: a default quota's ARN names the Region and no account, got {listed}"
        );

        let read = caller
            .ok(
                "GetAWSDefaultServiceQuota",
                json!({"ServiceCode": row.service_code, "QuotaCode": row.quota_code}),
            )
            .await["Quota"]
            .clone();
        assert_eq!(
            &read, listed,
            "case {case}: the code-keyed read answers the record the listing carries, got {read}"
        );
    }
}

/// RULE as an INVARIANT over each of these whole catalogs: a sentence names ONE quota, so no
/// two codes of a service publish the same text. A row served with a neighbour's wording is
/// exactly what that would look like.
#[tokio::test]
async fn no_two_codes_of_a_service_publish_the_same_sentence() {
    let engine = emulator();
    let caller = client(&engine, "ap-south-1");

    let catalogs = catalogs(&caller).await;
    for (service_code, catalog) in &catalogs {
        let mut sentences: BTreeMap<&str, &String> = BTreeMap::new();
        for (code, quota) in catalog {
            let Some(sentence) = quota["Description"].as_str() else {
                continue;
            };
            assert!(
                !sentence.is_empty() && !sentence.contains('\n'),
                "case {service_code}/{code}: a published sentence is one non-empty line, got \
                 {sentence:?}"
            );
            if let Some(other) = sentences.insert(sentence, code) {
                panic!(
                    "case {service_code}/{code}: a sentence names ONE quota, but {other} \
                     publishes it too: {sentence:?}"
                );
            }
        }
        assert!(
            !sentences.is_empty(),
            "case {service_code}: expected the catalog's published sentences, got none"
        );
    }
}

/// A guard on the TABLE above rather than on the emulator: it must span the shapes the rule
/// holds over, so a later edit that narrows it to one service, one class or one shape of
/// sentence fails here instead of quietly reducing the coverage.
#[test]
fn the_pinned_table_spans_the_shapes_the_rule_covers() {
    let services: std::collections::BTreeSet<&str> =
        ROWS.iter().map(|row| row.service_code).collect();
    let units: std::collections::BTreeSet<&str> = ROWS.iter().map(|row| row.unit).collect();
    let rates = ROWS.iter().filter(|row| row.period.is_some()).count();
    let closed_with_a_stop = ROWS
        .iter()
        .filter_map(|row| row.description)
        .filter(|sentence| sentence.ends_with('.'))
        .count();
    let parenthesised = ROWS
        .iter()
        .filter_map(|row| row.description)
        .filter(|sentence| sentence.contains('('))
        .count();
    let described = ROWS.iter().filter(|row| row.description.is_some()).count();

    assert!(
        services.len() == 4
            && units.len() == 4
            && rates >= 5
            && rates < ROWS.len()
            && closed_with_a_stop < described
            && parenthesised >= 4,
        "the table must span the services, units, windows, stops and parentheticals the rule \
         generalises over, got {} services, {} units, {rates} rates, {closed_with_a_stop} \
         closed with a stop and {parenthesised} parenthesised of {} rows",
        services.len(),
        units.len(),
        ROWS.len()
    );

    // The two ARTIFACT planes of one workflow action, whose published sentences differ only in
    // the direction the artifacts move: without a pair like this the suite could not tell a
    // class constructor that answers one plane with its sibling's text.
    let artifacts: Vec<&str> = ROWS
        .iter()
        .filter(|row| {
            row.quota_name.starts_with("Workflows ")
                && row.quota_name.ends_with(" artifacts per action")
        })
        .filter_map(|row| row.description)
        .collect();
    assert!(
        artifacts.len() == 2 && artifacts[0] != artifacts[1],
        "the table must pin both artifact planes of an action with their own sentences, got \
         {artifacts:?}"
    );

    // Two rows of ONE class whose published sentences differ: without a pair like this the
    // suite could not tell a class constructor that answers one row with another's text.
    let utf8_bytes: Vec<&str> = ROWS
        .iter()
        .filter(|row| row.quota_name.starts_with("Number of UTF8 bytes per "))
        .filter_map(|row| row.description)
        .collect();
    assert!(
        utf8_bytes.len() == 2 && utf8_bytes[0] != utf8_bytes[1],
        "the table must pin two rows of one class with different published sentences, got \
         {utf8_bytes:?}"
    );

    // Two rows of one class published at DIFFERENT limits, for the same reason.
    let data_key_pairs: Vec<f64> = ROWS
        .iter()
        .filter(|row| row.quota_name.starts_with("GenerateDataKeyPair ("))
        .map(|row| row.value)
        .collect();
    assert!(
        data_key_pairs.len() == 2 && data_key_pairs[0] != data_key_pairs[1],
        "the table must pin two rows of one class published at different limits, got \
         {data_key_pairs:?}"
    );
}
