// SPDX-License-Identifier: CC0-1.0

//! The `codecatalyst` and `dataexchange` rows whose published facts became citable, over the
//! wire.
//!
//! THE RULE: for a `ServiceCode`, `ListAWSDefaultServiceQuotas` answers one row per quota code
//! AWS publishes for that service, and that row carries the members published UNDER THAT CODE
//! — the `QuotaName` AWS words it with, its `Value`, its `Unit`, its `Adjustable` and
//! `GlobalQuota` flags, a `QuotaArn` of the form
//! `arn:aws:servicequotas:<region>::<serviceCode>/<quotaCode>` and the `Description` published
//! for it, or none where AWS publishes none. A code AWS publishes that resolves to no row
//! makes a limit a client cannot discover; a row carrying a neighbouring plane's name, limit,
//! unit or sentence resolves the code to a quota AWS never published there.
//!
//! The rows below span what the rule generalises over rather than one recorded response: two
//! service codes; counted planes beside MEASURED ones, in four different units; limits from 2
//! to 1000; rows published both ways round on `Adjustable`; sentences published with a closing
//! stop and sentences published without one; two sibling planes of one class whose sentences
//! differ, so a class constructor cannot answer one with the other's text; and two rows of one
//! class published under different codes with the counted kind swapped.
//!
//! SOURCE for every expectation: the recorded `ListAWSDefaultServiceQuotas` response of the
//! `codecatalyst` and `dataexchange` service codes — AWS's published default-quota data for
//! the code (what `aws service-quotas list-aws-default-service-quotas --service-code <code>`
//! reports) — for which `QuotaCode` publishes which quota and for the name, limit, unit,
//! adjustability and sentence it states under each, which is where
//! `src/state/quota_rows/<code>.rs` takes each row from; and AWS Data Exchange's own
//! `LimitName` enum for the names that service publishes a limit under.
//! `smithy_query(query="shape", shape="ServiceQuota")` for the modelled members and for the
//! `@length 0..350` bound asserted on a served sentence. A row whose own sentence no source
//! available here states carries the wording of its CLASS, which is a choice of the catalog
//! rather than a published fact, so this suite pins every other member of such a row and
//! asserts only that it publishes a sentence within that bound.
//!
//! The harness (`client`, `emulator`, `default_quotas_by_code`, `codes_publishing`,
//! `published_row`, `pinned_sentence`, `served_facts`, `DESCRIPTION_MAX_LENGTH`) is the one
//! `quota_workflow.rs` owns, so this suite keeps no second copy of it.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::json;

use crate::quota_workflow::{
    client, codes_publishing, default_quotas_by_code, emulator, pinned_sentence, published_row,
    served_facts, PublishedRow, DESCRIPTION_MAX_LENGTH,
};

/// The two catalogs this suite reads.
const SERVICE_CODES: &[&str] = &["codecatalyst", "dataexchange"];

/// The rows this suite pins.
const ROWS: &[PublishedRow] = &[
    // codecatalyst — the REFERENCES one push may carry, with the sentence stated under its own
    // code: a counted phrase whose counted plane names the three kinds of reference change the
    // push covers, which is this row's own wording rather than the bare plane its siblings
    // count.
    published_row("codecatalyst", "L-079FC7E0", "References per push", 4000.0)
        .fixed()
        .describe(
            "The maximum number of references per push, including create, delete, and update.",
        ),
    // The SPACES one user may create: a counted plane this service publishes as ADJUSTABLE,
    // where most of its counted rows are fixed, whose sentence names the calendar month the
    // creations are counted over.
    published_row("codecatalyst", "L-ED5AD0F3", "Spaces per user", 5.0)
        .describe("The maximum number of spaces a user can create in a calendar month."),
    // Two MEASURED planes of the same service, each in its own unit and each worded its own
    // way: a plain measured phrase for the git blob and a TOTAL for an action's output
    // variables, so neither row takes the other's form.
    published_row("codecatalyst", "L-2C23F8E7", "Git blob size", 2.0)
        .fixed()
        .unit("Gigabits")
        .describe("The maximum size (in GiB) of a single git blob per commit."),
    published_row(
        "codecatalyst",
        "L-8DC0AB7E",
        "Workflows output variables size",
        120.0,
    )
    .fixed()
    .unit("Kilobits")
    .describe("The maximum total size (in KiB) of a single action's output variables."),
    // The two ARTIFACT planes of one workflow action, pinned together: AWS publishes a
    // sentence under the INPUT code and none under the OUTPUT one, so the output row carries
    // no sentence at all rather than the input row's text with the direction swapped.
    published_row(
        "codecatalyst",
        "L-9C14627A",
        "Workflows input artifacts per action",
        10.0,
    )
    .fixed()
    .describe("The maximum number of input artifacts per action in a workflow."),
    published_row(
        "codecatalyst",
        "L-F1F2445C",
        "Workflows output artifacts per action",
        10.0,
    )
    .fixed()
    .describe("The maximum number of output artifacts per action in a workflow."),
    // Four more planes of the same service, each pinned with the facts stated under its own
    // code: the OPEN PULL REQUESTS of one source repository and the REVIEWERS of one pull
    // request, two counted planes whose sentences close with a stop; the INVITATIONS one email
    // address may be sent in a day, whose sentence is published WITHOUT one; and the size one
    // file may reach and still be viewable in the web console, a MEASURED plane in a fourth
    // unit whose sentence names the mebibytes it reports that size in.
    published_row(
        "codecatalyst",
        "L-06773CC7",
        "Open pull requests per repository",
        1000.0,
    )
    .fixed()
    .describe("The maximum number of open pull requests per source repository."),
    published_row(
        "codecatalyst",
        "L-78EDDBFF",
        "Reviewers per pull request",
        100.0,
    )
    .fixed()
    .describe("The maximum number of reviewers (optional or required) per pull request."),
    published_row(
        "codecatalyst",
        "L-83827088",
        "Invitations per email address",
        25.0,
    )
    .fixed()
    .describe("The maximum number of invitations sent to an email address in a given day"),
    published_row(
        "codecatalyst",
        "L-2B1585B9",
        "File size viewable in the web console",
        6.0,
    )
    .fixed()
    .unit("Megabits")
    .describe(
        "The maximum file size (in MiB) for any individual file when using the web console.",
    ),
    // dataexchange — the REVISION plane of the Amazon API Gateway API data-set kind, published
    // as adjustable with the sentence stated under its code, beside the same plane of the
    // Amazon Redshift datashare kind: one class, two codes, the counted kind swapped, so a
    // lookup of either resolves its own data-set kind.
    published_row(
        "dataexchange",
        "L-237CFF3D",
        "Revisions per Amazon API Gateway API data set",
        20.0,
    )
    .describe(
        "The maximum number of revisions that a single Amazon API Gateway API data set can \
         contain.",
    ),
    published_row(
        "dataexchange",
        "L-A8722A7A",
        "Revisions per Amazon Redshift datashare data set",
        20.0,
    ),
    // The CONCURRENCY planes of the revision-export and datashare-import job kinds, both
    // published as FIXED like the rest of that class: the export row counts jobs that move
    // REVISIONS to Amazon S3, which is a different plane from the jobs that move assets there,
    // so the two resolve under codes of their own.
    published_row(
        "dataexchange",
        "L-09B749AD",
        "Concurrent in progress jobs to export revisions to Amazon S3",
        5.0,
    )
    .fixed(),
    published_row(
        "dataexchange",
        "L-9D7AE86C",
        "Concurrent in progress jobs to import assets from Amazon Redshift datashares",
        10.0,
    )
    .fixed()
    .describe(
        "The maximum number of concurrently running jobs (i.e. jobs with IN_PROGRESS state) to \
         import Amazon Redshift datashares.",
    ),
    // The two Amazon Redshift DATASHARE ASSET planes of that service: the assets ONE REVISION
    // may contain, published as adjustable, beside the assets ONE IMPORT JOB may bring in from
    // Redshift, published as fixed and at half the limit — one kind of asset counted on two
    // planes, so neither row may borrow the other's limit, flag or sentence.
    published_row(
        "dataexchange",
        "L-9961D71E",
        "Amazon Redshift datashare assets per revision",
        20.0,
    )
    .describe(
        "The maximum number of Amazon Redshift datashare assets that a single revision can \
         contain.",
    ),
    published_row(
        "dataexchange",
        "L-2BA57A8A",
        "Amazon Redshift datashare assets per import job from Redshift",
        10.0,
    )
    .fixed()
    .describe(
        "The maximum number of Amazon Redshift datashare assets you can import from Redshift in \
         a single job.",
    ),
    // The two EVENT ACTION planes of that service, both published as adjustable: the auto
    // export actions of ONE DATA SET and the actions of the whole ACCOUNT, two planes of one
    // kind of resource counted at limits an order of magnitude apart.
    published_row(
        "dataexchange",
        "L-7053BE85",
        "Auto export event actions per data set",
        5.0,
    )
    .describe("The maximum number of auto export event actions per data set."),
    published_row("dataexchange", "L-8EB7960E", "Event actions per account", 50.0)
        .describe("The maximum number of event actions per account."),
];

/// RULE: each of these codes answers the quota published UNDER IT, with every member AWS
/// publishes for it, through the listing and through the single default read alike, and under
/// one code of its own service only.
#[tokio::test]
async fn each_code_answers_the_quota_published_under_it() {
    let engine = emulator();

    // Two Regions, because the catalog is published per Region while the facts pinned here are
    // the service's rather than one Region's.
    for region in ["us-west-2", "eu-central-1"] {
        let caller = client(&engine, region);
        let mut catalogs = BTreeMap::new();
        for service_code in SERVICE_CODES {
            catalogs.insert(
                *service_code,
                default_quotas_by_code(&caller, service_code).await,
            );
        }

        for row in ROWS {
            let case = format!("{region} {}/{}", row.service_code, row.quota_code);
            let catalog = &catalogs[row.service_code];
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
            assert_eq!(
                listed["QuotaArn"],
                json!(format!(
                    "arn:aws:servicequotas:{region}::{}/{}",
                    row.service_code, row.quota_code
                )),
                "case {case}: an AWS-default quota's ARN names the Region, the service code and \
                 the quota code, got {listed}"
            );

            // A sentence a source available here states is pinned verbatim, including the row
            // AWS publishes NO sentence under, which carries none. A sentence the catalog words
            // from the row's class is pinned only as one sentence within the modelled bound,
            // because its text is a choice of the catalog rather than a published fact.
            match pinned_sentence(row) {
                Some(sentence) => assert_eq!(
                    listed["Description"].as_str(),
                    Some(sentence),
                    "case {case}: expected the text published under this code, got {listed}"
                ),
                None => {
                    let served = listed["Description"].as_str().unwrap_or_default();
                    assert!(
                        served.chars().count() <= DESCRIPTION_MAX_LENGTH,
                        "case {case}: a published sentence fits the modelled bound, got {} \
                         characters",
                        served.chars().count()
                    );
                }
            }

            // The quota is published under this one code of its service...
            let carriers = codes_publishing(catalog, row.quota_name);
            assert_eq!(
                carriers,
                vec![&row.quota_code.to_string()],
                "case {case}: a quota is published under one code only, got {carriers:?}"
            );

            // ...and the single default read answers the record the listing carries.
            let single = caller
                .ok(
                    "GetAWSDefaultServiceQuota",
                    json!({"ServiceCode": row.service_code, "QuotaCode": row.quota_code}),
                )
                .await["Quota"]
                .clone();
            assert_eq!(
                &single, listed,
                "case {case}: the single default read returns the record the listing carries, \
                 got {single}"
            );
        }
    }
}

/// RULE: the INPUT and OUTPUT artifact planes of a workflow action are two quotas, so each
/// publishes the sentence stated under its OWN code — a client that renders the catalog never
/// reads one plane's text against the other's code.
#[tokio::test]
async fn the_artifact_planes_of_one_action_keep_their_own_sentences() {
    let engine = emulator();
    let caller = client(&engine, "ap-south-1");
    let catalog = default_quotas_by_code(&caller, "codecatalyst").await;

    let input = &catalog["L-9C14627A"];
    let output = &catalog["L-F1F2445C"];
    assert_eq!(
        (
            input["Description"].as_str(),
            output["Description"].as_str(),
            input["Value"].as_f64(),
            output["Value"].as_f64(),
        ),
        (
            Some("The maximum number of input artifacts per action in a workflow."),
            Some("The maximum number of output artifacts per action in a workflow."),
            Some(10.0),
            Some(10.0),
        ),
        "case codecatalyst artifact planes: each plane publishes the sentence stated under its \
         own code, got {input} and {output}"
    );
}

/// RULE: a code belongs to ONE service code, so a quota code of one of these services resolves
/// nothing under the other — a row keyed under the wrong service would answer a limit for a
/// service that does not publish it.
#[tokio::test]
async fn a_code_resolves_under_its_own_service_code_only() {
    let engine = emulator();
    let caller = client(&engine, "ap-southeast-2");

    let mut catalogs = BTreeMap::new();
    for service_code in SERVICE_CODES {
        catalogs.insert(
            *service_code,
            default_quotas_by_code(&caller, service_code).await,
        );
    }

    for row in ROWS {
        for other in SERVICE_CODES
            .iter()
            .filter(|code| **code != row.service_code)
        {
            let case = format!("{other}/{}", row.quota_code);
            assert!(
                !catalogs[*other].contains_key(row.quota_code),
                "case {case}: a quota belongs to one service code, got it published here too"
            );
            let (status, error) = caller
                .refused(
                    "GetAWSDefaultServiceQuota",
                    json!({"ServiceCode": other, "QuotaCode": row.quota_code}),
                )
                .await;
            assert_eq!(
                (status, error.as_str()),
                (400, "NoSuchResourceException"),
                "case {case}: another service's code must resolve nothing here"
            );
        }
    }
}

/// A guard on the TABLE above rather than on the emulator: it must span the shapes the rule
/// holds over, so a later edit that narrows it to one service, one unit or one adjustability
/// fails here instead of quietly reducing the coverage.
#[test]
fn the_pinned_table_spans_the_shapes_the_rule_covers() {
    let services: BTreeSet<&str> = ROWS.iter().map(|row| row.service_code).collect();
    assert_eq!(
        services.len(),
        SERVICE_CODES.len(),
        "expected a row from each covered catalog, got {services:?}"
    );

    assert!(
        ROWS.iter().any(|row| row.adjustable) && ROWS.iter().any(|row| !row.adjustable),
        "expected the table to span both adjustabilities"
    );

    let units: BTreeSet<&str> = ROWS.iter().map(|row| row.unit).collect();
    assert!(
        units.len() == 4
            && units.contains("Gigabits")
            && units.contains("Kilobits")
            && units.contains("Megabits"),
        "expected measured rows in their own units beside the unitless counts, got {units:?}"
    );

    let limits: BTreeSet<u64> = ROWS.iter().map(|row| row.value as u64).collect();
    assert!(
        limits.len() >= 5 && limits.contains(&2) && limits.contains(&4000),
        "expected the table to span the limits these catalogs publish, got {limits:?}"
    );

    let stated: Vec<&str> = ROWS.iter().filter_map(pinned_sentence).collect();
    assert!(
        stated.len() >= 6 && stated.len() < ROWS.len(),
        "expected rows whose own sentence is stated beside rows worded from their class, got \
         {} of {}",
        stated.len(),
        ROWS.len()
    );

    // A sentence published WITHOUT a closing stop beside the ones published with one: the stop
    // is a fact of the row, so the table has to hold both or a constructor could add one
    // everywhere unnoticed.
    assert!(
        stated.iter().any(|sentence| sentence.ends_with('.'))
            && stated.iter().any(|sentence| !sentence.ends_with('.')),
        "expected the table to span both shapes of published sentence, got {stated:?}"
    );
}
