// SPDX-License-Identifier: CC0-1.0

//! The default-quota rows of `elastic-inference`, `interconnect`, `ivschat`,
//! `kafkaconnect`, `kendra`, `kendra-ranking`, `lakeformation` and `lex`, over the wire.
//!
//! THE RULE: `ListAWSDefaultServiceQuotas` answers a service code AWS publishes default
//! quotas for with that code's published rows — one per `QuotaCode` AWS mints for it,
//! carrying that quota's own published `QuotaName`, `Value`, `Unit`, `Adjustable`,
//! `GlobalQuota` and `Period` — rather than with an empty list, and the same row answers the
//! single default read and the applied read, because `QuotaCode` is the only key a client
//! resolves a limit by. A service code whose published rows this catalog cannot source still
//! answers 200, so an empty list is a gap in coverage and never a published fact.
//!
//! The rows below span what the rule generalises over rather than one recorded response:
//! eight service codes; a catalog of one row beside catalogs of three, four, six and seven;
//! counted
//! planes beside a per-API request rate published over a one-second window beside measured
//! quotas published in `Milliseconds` and in `Megabytes`; limits from 1 to 50000; and
//! adjustable rows beside hard limits.
//!
//! SOURCE for every expectation: AWS's published Service Quotas data for each of the eight
//! service codes (what `aws service-quotas list-aws-default-service-quotas --service-code
//! <code>` reports) and the recorded `ListAWSDefaultServiceQuotas` response of that code for
//! which `QuotaCode` publishes which quota and for the name, limit, unit, adjustability and
//! window it states — which is where `src/state/quota_rows/<code>.rs` takes each row from.
//! `smithy_query(query="shape", shape="ServiceQuota")` for the modelled members and for the
//! `@length 0..350` bound asserted on every served sentence. A row whose own published
//! sentence no source available here states carries the wording of its class, so this suite
//! pins every other member of it and asserts only the modelled bound on its text; a row whose
//! sentence `published_quota_sentences.rs` pins is left to that suite, so one row's text is
//! pinned in one place.
//!
//! The harness (`client`, `emulator`, `default_quotas_by_code`, `codes_publishing`,
//! `published_row`, `pinned_sentence`, `served_facts`) is the one `quota_workflow.rs` owns,
//! and `is_aws_minted_shape` is the one `catalog_identity.rs` owns, so this suite keeps no
//! second copy of either.

use serde_json::json;

use crate::catalog_identity::is_aws_minted_shape;
use crate::quota_workflow::{
    client, codes_publishing, default_quotas_by_code, emulator, pinned_sentence, published_row,
    served_facts, PublishedRow, DESCRIPTION_MAX_LENGTH,
};

/// The eight catalogs this suite reads.
const SERVICE_CODES: &[&str] = &[
    "elastic-inference",
    "interconnect",
    "ivschat",
    "kafkaconnect",
    "kendra",
    "kendra-ranking",
    "lakeformation",
    "lex",
];

/// The rows this suite pins: the quota each of these codes publishes.
fn rows() -> Vec<PublishedRow> {
    vec![
        // elastic-inference — the whole published catalog of this code: the accelerator plane
        // of the account, with the sentence AWS publishes under it.
        published_row(
            "elastic-inference",
            "L-495D9A1B",
            "Number of Elastic Inference accelerators",
            5.0,
        )
        .describe(
            "The maximum number of Elastic Inference accelerators that you can request in this \
             Region.",
        ),
        // interconnect — four connection planes, two counted per provider and two per account.
        // The sentences this service publishes under two of these codes are pinned by
        // `published_quota_sentences.rs`, so one row's text is pinned in one place.
        published_row(
            "interconnect",
            "L-14D2B214",
            "Last Mile Connections Per Provider",
            2.0,
        )
        .describe(
            "The maximum number of last mile AWS Interconnect connections allowed per provider \
             per account.",
        ),
        published_row(
            "interconnect",
            "L-29F85628",
            "Interconnect Outstanding Requested Connections",
            4.0,
        )
        .describe(
            "The maximum number of requested AWS Interconnect connections allowed per account.",
        ),
        published_row(
            "interconnect",
            "L-7B96960D",
            "Multicloud Connections Per Provider",
            2.0,
        ),
        published_row(
            "interconnect",
            "L-00139C4D",
            "Interconnect Maximum Created Connections",
            10.0,
        ),
        // ivschat — a per-API request rate published over the one-second window it is
        // measured on, two counted planes, and the handler timeout published in milliseconds.
        published_row("ivschat", "L-0CF8D910", "Rate of DisconnectUser requests", 100.0)
            .period(1, "SECOND"),
        published_row("ivschat", "L-85B84D18", "Rooms", 50_000.0),
        published_row(
            "ivschat",
            "L-12580D29",
            "Message review handler timeout period",
            200.0,
        )
        .unit("Milliseconds")
        .fixed(),
        published_row("ivschat", "L-F87B0F22", "Logging Configurations", 10.0),
        // kafkaconnect — three counted planes of the Region; the custom-plugin and
        // connect-worker sentences are pinned by `published_quota_sentences.rs`.
        published_row("kafkaconnect", "L-F71212B3", "Maximum custom plugins", 100.0),
        published_row(
            "kafkaconnect",
            "L-5BED8C47",
            "Maximum worker configurations",
            100.0,
        )
        .describe("The maximum number of worker configurations per Region that you can create."),
        published_row("kafkaconnect", "L-C78B0952", "Maximum connect workers", 60.0),
        // kendra — request-shape limits beside the thesaurus file and extracted text sizes,
        // which are published in megabytes rather than as counts.
        published_row("kendra", "L-7107C1BC", "Characters in query text", 1000.0),
        published_row(
            "kendra",
            "L-4E1777B8",
            "Query suggestions returned in API",
            10.0,
        )
        .describe(
            "The maximum number of query suggestions returned in a GetQuerySuggestions API call.",
        ),
        published_row("kendra", "L-C0EA1398", "Thesaurus file size", 5.0).unit("Megabytes"),
        published_row("kendra", "L-962D0B14", "Extracted text size", 5.0)
            .unit("Megabytes")
            .fixed(),
        published_row(
            "kendra",
            "L-740FA277",
            "Spell correction query suggestions",
            1.0,
        ),
        published_row(
            "kendra",
            "L-31DA7514",
            "Query suggestions max additional response attributes in API",
            5.0,
        ),
        published_row(
            "kendra",
            "L-78CBE960",
            "Query attributes user group list size",
            10.0,
        ),
        // kendra-ranking — four hard limits of the Rescore request shape beside the two rows
        // of this catalog AWS publishes as adjustable, the capacity of the account and the
        // capacity of one execution plan.
        published_row(
            "kendra-ranking",
            "L-C0B580BB",
            "Maximum tokens per document body",
            200.0,
        )
                .fixed(),
        published_row(
            "kendra-ranking",
            "L-B329A296",
            "Maximum tokens per document title",
            100.0,
        )
        .fixed()
        .describe("The maximum number of tokens in the title of a single document."),
        published_row(
            "kendra-ranking",
            "L-287E18CF",
            "Maximum documents per group per Rescore request",
            3.0,
        )
        .fixed()
        .describe("The maximum number of documents per group per Rescore request."),
        published_row(
            "kendra-ranking",
            "L-B524EEB2",
            "Maximum unique documents per Rescore request",
            25.0,
        )
        .fixed(),
        published_row(
            "kendra-ranking",
            "L-B6E8F579",
            "Rescore capacity units per account",
            50.0,
        ),
        published_row(
            "kendra-ranking",
            "L-B4084F86",
            "Maximum rescore capacity units per execution plan",
            1000.0,
        )
        .fixed(),
        // lakeformation — the registered-path, administrator and LF-Tag planes of the catalog
        // and of the account, with the sentences AWS publishes under them — the LF-Tag row
        // with no closing stop.
        published_row(
            "lakeformation",
            "L-3D55E97C",
            "Length of a path that can be registered",
            700.0,
        ),
        published_row("lakeformation", "L-B0A837CA", "Number of registered paths", 10_000.0)
            .describe("The maximum number of registered paths per catalog."),
        published_row(
            "lakeformation",
            "L-3E3798DF",
            "Number of data lake administrators",
            30.0,
        )
        .describe("The maximum number of data lake administrators per catalog."),
        published_row("lakeformation", "L-F165AF61", "Number of lf tag per account", 1000.0),
        published_row(
            "lakeformation",
            "L-47097528",
            "Number of tag values per lf tag",
            1000.0,
        )
        .describe("The maximum number of tag values per lf tag."),
        published_row(
            "lakeformation",
            "L-1343AC0E",
            "Number of subfolders in an Amazon S3 path",
            20.0,
        ),
        published_row(
            "lakeformation",
            "L-9F3EFFAB",
            "Number of lf tag policy per principal per resource type",
            50.0,
        ),
        // lex — five hard limits of a bot definition beside the account's adjustable bot
        // plane, each naming the API version AWS publishes it for.
        published_row(
            "lex",
            "L-824BBA1D",
            "Custom slot type values and synonyms per bot locale (V2)",
            50_000.0,
        )
        .fixed(),
        published_row("lex", "L-9030FC28", "Slots per bot locale (V2)", 2000.0).fixed(),
        published_row("lex", "L-36FA8BD2", "Bots per account (V2)", 100.0),
        published_row("lex", "L-4F321B43", "Characters per sample utterance (V2)", 500.0)
            .fixed()
            .describe(
                "The maximum number of characters that you can have per intent or slot sample \
                 utterance in this account in the current Region.",
            ),
        published_row("lex", "L-ED50DA7C", "Sample utterances per intent (V2)", 1500.0),
        published_row("lex", "L-BCD96794", "Versions per bot (V2)", 100.0).fixed(),
    ]
}

/// RULE: a quota one of these services publishes answers its OWN code, carrying that quota's
/// published facts — through the listing, through the single default read and through the
/// applied read alike — and it is published under that one code only.
#[tokio::test]
async fn every_published_row_answers_its_own_code() {
    let engine = emulator();
    let rows = rows();

    // Two Regions, because the catalog is published per Region while the facts pinned here
    // are the service's rather than one Region's.
    for region in ["us-west-2", "eu-central-1"] {
        let caller = client(&engine, region);
        for service_code in SERVICE_CODES {
            let catalog = default_quotas_by_code(&caller, service_code).await;
            for row in rows.iter().filter(|row| &row.service_code == service_code) {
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
                    "case {case} in ListAWSDefaultServiceQuotas: expected {wanted}, got {listed}"
                );
                assert_eq!(
                    listed["QuotaArn"],
                    json!(format!(
                        "arn:aws:servicequotas:{region}::{service_code}/{}",
                        row.quota_code
                    )),
                    "case {case}: an AWS-default quota's ARN names the Region, the service code \
                     and the quota code, got {listed}"
                );
                match pinned_sentence(row) {
                    Some(sentence) => {
                        assert_eq!(
                            listed["Description"],
                            json!(sentence),
                            "case {case}: expected the text published under this code \
                             {sentence:?}, got {listed}"
                        );
                        assert!(
                            sentence.chars().count() <= DESCRIPTION_MAX_LENGTH,
                            "case {case}: a published text fits the modelled bound, got {} \
                             characters",
                            sentence.chars().count()
                        );
                    }
                    // No source available here states this row's own text, so it carries a
                    // wording of its class and only the modelled bound is asserted.
                    None => {
                        let served = listed["Description"].as_str().unwrap_or_default();
                        assert!(
                            (1..=DESCRIPTION_MAX_LENGTH).contains(&served.chars().count()),
                            "case {case}: a quota the service describes publishes a sentence \
                             within the modelled bound, got {listed}"
                        );
                    }
                }

                let carriers = codes_publishing(&catalog, row.quota_name);
                assert_eq!(
                    carriers,
                    vec![&row.quota_code.to_string()],
                    "case {case}: a quota is published under one code only, got {carriers:?}"
                );

                let single = caller
                    .ok(
                        "GetAWSDefaultServiceQuota",
                        json!({"ServiceCode": service_code, "QuotaCode": row.quota_code}),
                    )
                    .await["Quota"]
                    .clone();
                assert_eq!(
                    &single, listed,
                    "case {case}: the single default read returns the record the listing carries, \
                     got {single}"
                );

                // And the APPLIED read resolves the same quota at the same default, because the
                // value in force for a code with no increase behind it is the published default
                // of THAT code.
                let applied = caller
                    .ok(
                        "GetServiceQuota",
                        json!({"ServiceCode": service_code, "QuotaCode": row.quota_code}),
                    )
                    .await["Quota"]
                    .clone();
                assert_eq!(
                    (
                        applied["QuotaCode"].clone(),
                        applied["QuotaName"].clone(),
                        applied["Value"].clone(),
                        applied["Unit"].clone(),
                    ),
                    (
                        json!(row.quota_code),
                        json!(row.quota_name),
                        json!(row.value),
                        json!(row.unit),
                    ),
                    "case {case}: the applied read resolves the same quota at its published \
                     default, got {applied}"
                );
            }
        }
    }
}

/// RULE over the WHOLE catalog of each of these codes rather than the pinned rows: a service
/// AWS publishes default quotas for answers its listing with a non-empty set of rows, every
/// row keyed on a code in AWS's minted namespace, every row naming its own quota, and the
/// quotas of one service named once.
#[tokio::test]
async fn each_catalog_publishes_minted_codes_and_no_empty_list() {
    let engine = emulator();
    let caller = client(&engine, "ap-south-1");

    for service_code in SERVICE_CODES {
        let catalog = default_quotas_by_code(&caller, service_code).await;
        assert!(
            !catalog.is_empty(),
            "case {service_code}: the service publishes a default-quota catalog, got an empty list"
        );

        let mut names: Vec<&str> = Vec::new();
        for (code, quota) in &catalog {
            let case = format!("{service_code}/{code}");
            assert!(
                is_aws_minted_shape(code),
                "case {case}: every row of this catalog is keyed on a code AWS mints, got {code:?}"
            );
            assert_eq!(
                quota["ServiceCode"],
                json!(service_code),
                "case {case}: a row reports the service it belongs to, got {quota}"
            );
            let name = quota["QuotaName"].as_str().unwrap_or_default();
            assert!(
                !name.is_empty(),
                "case {case}: expected the quota's own name, got {quota}"
            );
            names.push(name);
        }

        let published = names.len();
        names.sort_unstable();
        names.dedup();
        assert_eq!(
            names.len(),
            published,
            "case {service_code}: a quota is published under one code only, got {published} rows \
             naming {} quotas",
            names.len()
        );
    }
}

/// The pinned table spans the classes the rule generalises over, so a row cannot quietly drop
/// out of it.
#[test]
fn the_pinned_table_spans_the_class() {
    let rows = rows();
    let services: std::collections::BTreeSet<&str> =
        rows.iter().map(|row| row.service_code).collect();
    assert_eq!(
        services.len(),
        SERVICE_CODES.len(),
        "expected a row per service code this suite reads, got {services:?}"
    );

    let units: std::collections::BTreeSet<&str> = rows.iter().map(|row| row.unit).collect();
    assert!(
        units.contains("None") && units.contains("Milliseconds") && units.contains("Megabytes"),
        "expected counted planes beside measured quotas, got the units {units:?}"
    );
    assert!(
        rows.iter().any(|row| row.adjustable) && rows.iter().any(|row| !row.adjustable),
        "expected adjustable rows beside hard limits"
    );
    assert!(
        rows.iter().any(|row| row.period.is_some()),
        "expected a rate row published over a window"
    );
    assert!(
        rows.iter().any(|row| pinned_sentence(row).is_some())
            && rows.iter().any(|row| pinned_sentence(row).is_none()),
        "expected rows with a sourced sentence beside rows whose text is pinned only to the \
         modelled bound"
    );

    let smallest = rows.iter().map(|row| row.value).fold(f64::MAX, f64::min);
    let largest = rows.iter().map(|row| row.value).fold(0.0_f64, f64::max);
    assert!(
        smallest <= 1.0 && largest >= 50_000.0,
        "expected the table to span the published range of limits, got {smallest} to {largest}"
    );
}
