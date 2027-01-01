// SPDX-License-Identifier: CC0-1.0

//! The default-quota catalogs of `assurance`, `cloudwatchprofiles`, `end-user-messaging`,
//! `launchwizard`, `license-manager-linux-subscriptions`, `macie2`, `mediapackage`,
//! `mediapackagev2`, `mediastore` and `mediatailor`, over the wire.
//!
//! THE RULE: `ListAWSDefaultServiceQuotas` answers a `ServiceCode` with the rows AWS publishes
//! for THAT code — in the order the published catalog lists them, each under the `QuotaCode`
//! AWS publishes it under and carrying that quota's own `QuotaName`, `Value`, `Unit`,
//! `Adjustable`, `GlobalQuota`, `Period`, `UsageMetric` and `Description` — never an empty
//! list for a code whose catalog has rows, because a code that resolves to nothing makes a
//! quota that exists in AWS look nonexistent.
//!
//! The rows below span what the rule generalises over rather than one recorded response: ten
//! service codes; a one-row catalog beside catalogs of three to six rows; per-API throttles
//! beside counted planes beside measured ceilings; three namings of a rate (`Transactions per
//! second (TPS) for the <Api> API`, `Rate of <Api> requests`, `Rate of <Api> API requests`);
//! limits from 2 to 10000; rows published in `Terabytes` and in `Megabytes` beside rows
//! published with `Unit` `None`; adjustable rows beside hard limits; rows metered by a call
//! count beside rows metered by a resource count beside rows metered by nothing; a window of
//! one second beside the window resource counts are published over beside rows with no window;
//! a plane counted on ONE RESOURCE beside planes managed for the account; and rows that publish
//! a sentence beside rows whose own sentence no source available here states, which publish
//! none.
//!
//! SOURCE for every expectation: AWS's published Service Quotas data for each of the ten
//! service codes (what `aws service-quotas list-aws-default-service-quotas --service-code
//! <code>` reports) and the recorded `ListAWSDefaultServiceQuotas` response of that code for
//! which `QuotaCode` publishes which quota and for the name, limit, unit, adjustability,
//! window, metric and text it states — which is where `src/state/quota_rows/<code>.rs` takes
//! each row from. `smithy_query(query="shape", shape="ServiceQuota")` for the modelled members
//! and for the `@length 0..350` bound asserted on every served sentence.
//!
//! The harness (`client`, `emulator`, `default_quotas`, `default_quotas_by_code`,
//! `codes_publishing`, `published_row`, `pinned_sentence`, `served_facts`, `call_count`,
//! `resource_count`) is the one `quota_workflow.rs` owns, so this suite keeps no second copy
//! of it. Each row is read back through the listing, through the single default read and
//! through the APPLIED read, because a code a client resolves a limit by is the key all three
//! answer.

use serde_json::{json, Value};
use service_com_amazonaws_servicequotas_servicequotasv20190624::state::LEVEL_PER_RESOURCE;

use crate::quota_workflow::{
    call_count, client, codes_publishing, default_quotas, default_quotas_by_code, emulator,
    pinned_sentence, published_row, resource_count, served_facts, PublishedRow, ACCOUNT,
    DESCRIPTION_MAX_LENGTH,
};
use crate::recorded_bindings_sns_through_xray::context_json;

/// The ten catalogs this suite reads.
const SERVICE_CODES: &[&str] = &[
    "assurance",
    "cloudwatchprofiles",
    "end-user-messaging",
    "launchwizard",
    "license-manager-linux-subscriptions",
    "macie2",
    "mediapackage",
    "mediapackagev2",
    "mediastore",
    "mediatailor",
];

/// The `AWS/Usage` DISPLAY names these services' usage is published under, which are the
/// `Service` dimension of every metered row of their catalogs.
const ASSURANCE_USAGE: &str = "Assurance";
const CLOUDWATCH_USAGE: &str = "CloudWatch";
const END_USER_MESSAGING_USAGE: &str = "End User Messaging";

/// The resource type AWS End User Messaging publishes its per-brand-profile plane on, which
/// is the `ContextScopeType` every record of that quota reports.
const BRAND_PROFILE: &str = "AWS::EndUserMessaging::BrandProfile";

/// The rows of these catalogs published as a quota OF A RESOURCE: the code, the resource type
/// the plane applies to and the level an increase may be asked for at.
///
/// `QuotaContext` is not among the members `served_facts` compares, so the plane a row
/// publishes is pinned here beside the table; every OTHER code of these catalogs publishes no
/// context at all, which the rule below asserts for each of them.
///
/// SOURCE: the recorded `ListAWSDefaultServiceQuotas` response of `end-user-messaging`, whose
/// attributes row names this type and this level.
const RESOURCE_PLANES: &[(&str, &str, &str)] = &[("L-5EA12AFB", BRAND_PROFILE, LEVEL_PER_RESOURCE)];

/// The per-resource plane `quota_code` publishes, or `None` for a quota managed for the
/// account.
fn resource_plane(quota_code: &str) -> Option<(&'static str, &'static str)> {
    RESOURCE_PLANES
        .iter()
        .find(|(code, _, _)| *code == quota_code)
        .map(|(_, scope_type, level)| (*scope_type, *level))
}

/// The rows these catalogs publish, in the order the published catalog of each code lists
/// them.
fn rows() -> Vec<PublishedRow> {
    vec![
        // assurance — per-API throttles: named for the operation they throttle, published
        // over the one-second window the rate is measured on, metered by that operation's own
        // call count, as quotas that cannot be raised.
        published_row(
            "assurance",
            "L-E57C7FF8",
            "Transactions per second (TPS) for the UpdateEvidence API",
            20.0,
        )
        .fixed()
        .describe("The maximum number of UpdateEvidence API requests per second per account")
        .period(1, "SECOND")
        .metered(call_count(ASSURANCE_USAGE, "UpdateEvidence")),
        published_row(
            "assurance",
            "L-7C319118",
            "Transactions per second (TPS) for the CreateFramework API",
            2.0,
        )
        .fixed()
        .describe("The maximum number of CreateFramework API requests per second per account")
        .period(1, "SECOND")
        .metered(call_count(ASSURANCE_USAGE, "CreateFramework")),
        published_row(
            "assurance",
            "L-DF998DFF",
            "Transactions per second (TPS) for the GetComment API",
            100.0,
        )
        .fixed()
        .describe("The maximum number of GetComment API requests per second per account")
        .period(1, "SECOND")
        .metered(call_count(ASSURANCE_USAGE, "GetComment")),
        published_row(
            "assurance",
            "L-30DD5419",
            "Transactions per second (TPS) for the UpdateFramework API",
            2.0,
        )
        .fixed()
        .describe("The maximum number of UpdateFramework API requests per second per account")
        .period(1, "SECOND")
        .metered(call_count(ASSURANCE_USAGE, "UpdateFramework")),
        published_row(
            "assurance",
            "L-BC643D48",
            "Transactions per second (TPS) for the DeleteProject API",
            2.0,
        )
        .fixed()
        .describe("The maximum number of DeleteProject API requests per second per account")
        .period(1, "SECOND")
        .metered(call_count(ASSURANCE_USAGE, "DeleteProject")),
        published_row(
            "assurance",
            "L-0AF8E19E",
            "Transactions per second (TPS) for the ListChatSessions API",
            2.0,
        )
        .fixed()
        .describe("The maximum number of ListChatSessions API requests per second per account")
        .period(1, "SECOND")
        .metered(call_count(ASSURANCE_USAGE, "ListChatSessions")),
        // cloudwatchprofiles — the same class worded the other way round, published as
        // adjustable and metered under the CloudWatch family's usage display name.
        published_row(
            "cloudwatchprofiles",
            "L-F78D421D",
            "Rate of SelectProfileSeries requests",
            5.0,
        )
        .describe(
            "The maximum number of SelectProfileSeries requests that you can make, per second, \
             in this account in the current Region.",
        )
        .period(1, "SECOND")
        .metered(call_count(CLOUDWATCH_USAGE, "SelectProfileSeries")),
        published_row(
            "cloudwatchprofiles",
            "L-3ABA75C1",
            "Rate of GetProfileLabelValues requests",
            5.0,
        )
        .describe(
            "The maximum number of GetProfileLabelValues requests that you can make, per \
             second, in this account in the current Region.",
        )
        .period(1, "SECOND")
        .metered(call_count(CLOUDWATCH_USAGE, "GetProfileLabelValues")),
        published_row(
            "cloudwatchprofiles",
            "L-A2AE7ACB",
            "Rate of GetProfileSeries requests",
            5.0,
        )
        .describe(
            "The maximum number of GetProfileSeries requests that you can make, per second, in \
             this account in the current Region.",
        )
        .period(1, "SECOND")
        .metered(call_count(CLOUDWATCH_USAGE, "GetProfileSeries")),
        published_row(
            "cloudwatchprofiles",
            "L-5D83B497",
            "Rate of SelectProfileMergeStacktraces requests",
            5.0,
        )
        .describe(
            "The maximum number of SelectProfileMergeStacktraces requests that you can make, \
             per second, in this account in the current Region.",
        )
        .period(1, "SECOND")
        .metered(call_count(CLOUDWATCH_USAGE, "SelectProfileMergeStacktraces")),
        published_row(
            "cloudwatchprofiles",
            "L-3E650043",
            "Rate of GetProfileLabelNames requests",
            5.0,
        )
        .describe(
            "The maximum number of GetProfileLabelNames requests that you can make, per \
             second, in this account in the current Region.",
        )
        .period(1, "SECOND")
        .metered(call_count(CLOUDWATCH_USAGE, "GetProfileLabelNames")),
        // end-user-messaging — counted planes: named by the resource they count, metered by
        // that plane's resource count over the window those counts are published on, and
        // described as what the account may create in the current Region. The third row is a
        // plane of ONE BRAND PROFILE rather than of the account, so it publishes the resource
        // context asserted below and no sentence of the account-plane class.
        published_row("end-user-messaging", "L-983B073D", "BrandProfiles", 25.0)
            .describe(
                "The maximum number of brand profiles that you can create in this account in \
                 the current Region.",
            )
            .period(5, "MINUTE")
            .metered(resource_count(END_USER_MESSAGING_USAGE, "BrandProfiles")),
        published_row(
            "end-user-messaging",
            "L-DFB27F64",
            "NotifyCodeConfigurations",
            25.0,
        )
        .describe(
            "The maximum number of notify code configurations that you can create in this \
             account in the current Region.",
        )
        .period(5, "MINUTE")
        .metered(resource_count(
            END_USER_MESSAGING_USAGE,
            "NotifyCodeConfigurations",
        )),
        published_row(
            "end-user-messaging",
            "L-5EA12AFB",
            "AttributesPerBrandProfile",
            100.0,
        )
        .period(5, "MINUTE")
        .metered(resource_count(
            END_USER_MESSAGING_USAGE,
            "AttributesPerBrandProfile",
        )),
        // launchwizard — the whole published catalog of that code: four counted planes, with
        // no window and no usage series, each describing the plane it counts in this account in
        // the current Region, which is the only thing that tells the two deployment planes
        // apart.
        published_row("launchwizard", "L-B644EE89", "Settings Set", 50.0).describe(
            "The maximum number of settings sets that you can create in this account in the \
             current Region.",
        ),
        published_row("launchwizard", "L-E64920AC", "Active deployments", 75.0).describe(
            "The maximum number of deployments with a status other than DELETED in this account \
             in the current Region.",
        ),
        published_row("launchwizard", "L-0DE2E185", "In-Progress Deployments", 10.0).describe(
            "The maximum number of in-progress deployments with a status of IN_PROGRESS or \
             DELETE_IN_PROGRESS in this account in the current Region.",
        ),
        published_row("launchwizard", "L-067B0AC5", "Deployments", 300.0).describe(
            "The maximum number of deployments that you can have in this account in the current \
             Region.",
        ),
        // license-manager-linux-subscriptions — a ONE-row catalog: the discovered-resource
        // ceiling of the account, which cannot be raised and publishes its own sentence.
        published_row(
            "license-manager-linux-subscriptions",
            "L-5373D1AB",
            "Number of discovered resources",
            5000.0,
        )
        .fixed()
        .describe(
            "The total number of resources (EC2 instances) that can be discovered and \
             displayed.",
        ),
        // macie2 — measured ceilings: the monthly discovery volume is published in terabytes
        // and adjustable, the per-file ceiling in megabytes, beside two counted ceilings.
        published_row("macie2", "L-08803FD0", "Preventative control monitoring", 10_000.0).fixed(),
        published_row(
            "macie2",
            "L-FEB8D34D",
            "Sensitive data discovery per month per account",
            5.0,
        )
        .unit("Terabytes"),
        published_row(
            "macie2",
            "L-6C7B3990",
            "Portable Document Format (.pdf) file size",
            1024.0,
        )
        .unit("Megabytes")
        .fixed()
        .describe(
            "The maximum size (in MB) of an individual Portable Document Format (.pdf) file \
             that Macie can analyze. If a file is larger, Macie doesn't analyze any data in \
             the file.",
        ),
        published_row("macie2", "L-A8D2158C", "Sensitive data finding occurrences", 15.0).fixed(),
        published_row("macie2", "L-7AF7F5C8", "Member accounts by invitation", 1000.0).fixed(),
        published_row("macie2", "L-E2FBEE6E", "Findings rules", 1000.0).fixed(),
        // mediapackage — per-stream track ceilings and the per-asset egress rate, published as
        // quotas that cannot be raised, beside the account's adjustable packaging-group plane,
        // the adjustable live manifest length and the fixed live REST API rate.
        published_row("mediapackage", "L-81A8E99B", "Tracks per ingest stream (VOD)", 10.0)
            .fixed()
            .describe("The maximum number of tracks per stream that you can ingest."),
        published_row(
            "mediapackage",
            "L-258E8DBA",
            "Tracks per ingest stream (Live)",
            10.0,
        )
        .fixed()
        .describe("The maximum number of tracks per stream that you can ingest."),
        published_row("mediapackage", "L-66FFDBE4", "Packaging groups", 10.0).describe(
            "The maximum number of packaging groups that you can create in this account in the \
             current Region.",
        ),
        published_row(
            "mediapackage",
            "L-1E11547D",
            "Rate of manifest egress requests per asset",
            1000.0,
        )
        .fixed()
        .describe("The maximum number of manifest egress requests per second allowed per asset."),
        published_row("mediapackage", "L-F7CB14AC", "Live manifest length", 5.0),
        published_row(
            "mediapackage",
            "L-2FF063D2",
            "Rate of REST API requests (Live)",
            5.0,
        )
        .fixed(),
        // mediapackagev2 — the account's channel groups and the two planes counted inside a
        // channel group or a channel, all adjustable, beside the per-channel ingest rate that
        // cannot be raised.
        published_row("mediapackagev2", "L-A7040149", "Channel Groups", 3.0),
        published_row(
            "mediapackagev2",
            "L-628CF433",
            "Active harvest jobs per channel group",
            10.0,
        ),
        published_row(
            "mediapackagev2",
            "L-305BEE26",
            "Origin endpoints per channel",
            10.0,
        ),
        published_row(
            "mediapackagev2",
            "L-DC0E43E8",
            "Rate of ingest requests per channel",
            200.0,
        )
        .fixed()
        .describe("The maximum number of ingest requests per second allowed per channel."),
        published_row(
            "mediapackagev2",
            "L-0FB78A52",
            "Manifests per origin endpoint",
            10.0,
        ),
        // mediastore — per-API request rates, two of them published per upload availability,
        // all adjustable, each describing the operation it throttles and closing with the
        // statement that the rest are throttled.
        published_row(
            "mediastore",
            "L-CAF2EF73",
            "Rate of PutObject API requests for chunked transfer encoding (also known as \
             streaming upload availability)",
            10.0,
        )
        .describe(
            "The maximum number of PutObject requests that you can make per second, when you \
             use streaming upload availability. Additional requests are throttled.",
        ),
        published_row("mediastore", "L-2FCDD326", "Rate of DeleteObject API requests", 100.0)
            .describe(
                "The maximum number of DeleteObject requests that you can make per second. \
                 Additional requests are throttled.",
            ),
        published_row(
            "mediastore",
            "L-DB1D877F",
            "Rate of GetObject API requests for standard upload availability",
            1000.0,
        )
        .describe(
            "The maximum number of GetObject requests that you can make per second, when you \
             use standard upload availability. Additional requests are throttled.",
        ),
        published_row("mediastore", "L-97AEAA6B", "Rate of ListItems API requests", 5.0).describe(
            "The maximum number of ListItems requests that you can make per second. Additional \
             requests are throttled.",
        ),
        published_row(
            "mediastore",
            "L-CA39FABB",
            "Rate of PutObject API requests for standard upload availability",
            100.0,
        )
        .describe(
            "The maximum number of PutObject requests that you can make per second, when you \
             use standard upload availability. Additional requests are throttled.",
        ),
        published_row(
            "mediastore",
            "L-FA6DBE33",
            "Rate of GetObject API requests for streaming upload availability",
            1000.0,
        )
        .describe(
            "The maximum number of GetObject requests that you can make per second, when you \
             use streaming upload availability. Additional requests are throttled.",
        ),
        // mediatailor — the session expiration and the account's configuration plane cannot be
        // raised; the source-location plane, the per-channel program plane and the channel
        // manifest rate are adjustable, the last two carrying their own sentences.
        published_row("mediatailor", "L-BE3CDF89", "Session expiration", 10.0).fixed(),
        published_row("mediatailor", "L-2290981E", "Source Locations", 100.0),
        published_row("mediatailor", "L-7946CFE6", "Programs Per Channel", 400.0)
            .describe("The maximum number of programs per channel."),
        published_row("mediatailor", "L-C13EFDBD", "Channel Manifest Requests", 50.0).describe(
            "The maximum number of manifest requests per second for any single Channel Assembly \
             channel. This is an account-level quota.",
        ),
        published_row("mediatailor", "L-0F7265C4", "Package configurations", 5.0),
        published_row("mediatailor", "L-F60EC97B", "Configurations", 1000.0).fixed(),
    ]
}

/// RULE: a code one of these services publishes answers a row carrying that quota's published
/// facts and text — through the listing, through the single default read and through the
/// applied read alike — and the quota is published under that one code only.
#[tokio::test]
async fn every_published_row_answers_its_own_code() {
    let engine = emulator();

    // Two Regions, because the catalog is published per Region while the facts pinned here
    // are the service's rather than one Region's.
    for region in ["us-west-2", "eu-central-1"] {
        let caller = client(&engine, region);
        for service_code in SERVICE_CODES {
            let catalog = default_quotas_by_code(&caller, service_code).await;
            for row in rows().iter().filter(|row| &row.service_code == service_code) {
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

                // The sentence: the text published under the code where a source states it,
                // and NO sentence where none does — this catalog publishes a wording of its
                // own for neither.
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
                    None => assert_eq!(
                        listed.get("Description").cloned().unwrap_or(Value::Null),
                        Value::Null,
                        "case {case}: a row whose own sentence no source states publishes none, \
                         got {listed}"
                    ),
                }

                let carriers = codes_publishing(&catalog, row.quota_name);
                assert_eq!(
                    carriers,
                    vec![&row.quota_code.to_string()],
                    "case {case}: a quota is published under one code only, got {carriers:?}"
                );

                // The PLANE the quota is counted on: a quota published as a quota of a
                // resource names that resource type and the level an increase may be asked
                // for at, and one managed for the account names no context at all, so a
                // client can tell the two apart.
                let plane = resource_plane(row.quota_code);
                assert_eq!(
                    listed
                        .get("QuotaContext")
                        .cloned()
                        .unwrap_or(Value::Null),
                    context_json(plane),
                    "case {case}: expected the context of the plane this quota is counted on, \
                     got {listed}"
                );

                // The single default read answers the same record the listing carries.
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
                // value in force for a code with no increase behind it is that code's published
                // default. A quota raised only for an individual resource is read on that
                // resource's plane, which is the only plane it has.
                let mut applied_for = json!({
                    "ServiceCode": service_code,
                    "QuotaCode": row.quota_code,
                });
                if plane.is_some_and(|(_, level)| level == LEVEL_PER_RESOURCE) {
                    applied_for["ContextId"] =
                        json!(format!("arn:aws:{service_code}:{region}:{ACCOUNT}:probe"));
                }
                let applied = caller.ok("GetServiceQuota", applied_for).await["Quota"].clone();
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

/// RULE: the listing reports a service's quotas in the order the published catalog lists them,
/// so the first row a client reads is the first quota that catalog publishes rather than
/// whichever code happens to sort first — and the whole set is what the code publishes, with
/// no row of a neighbouring service in it.
#[tokio::test]
async fn each_catalog_is_published_in_the_order_it_lists_its_rows() {
    let engine = emulator();
    let caller = client(&engine, "ap-south-1");

    for service_code in SERVICE_CODES {
        let published = default_quotas(&caller, service_code).await;
        let expected: Vec<&str> = rows()
            .iter()
            .filter(|row| &row.service_code == service_code)
            .map(|row| row.quota_code)
            .collect();
        let served: Vec<&str> = published
            .iter()
            .map(|quota| quota["QuotaCode"].as_str().unwrap_or_default())
            .collect();
        assert_eq!(
            served, expected,
            "case {service_code}: expected the catalog's own order, got {served:?}"
        );
        for quota in &published {
            assert_eq!(
                quota["ServiceCode"],
                json!(service_code),
                "case {service_code}: every row of a listing belongs to the service asked for, \
                 got {quota}"
            );
        }
    }
}

/// RULE: every row of these catalogs is published under the `L-` code AWS mints for it, since
/// each of them is read out of the recorded listing of its service — a plane this catalog can
/// cite no code for is published under no row rather than under a code derived from its name,
/// which would resolve a quota AWS never published.
#[tokio::test]
async fn these_catalogs_publish_only_codes_aws_mints() {
    let engine = emulator();
    let caller = client(&engine, "us-east-1");

    let mut published = 0_usize;
    for service_code in SERVICE_CODES {
        let catalog = default_quotas_by_code(&caller, service_code).await;
        for (code, quota) in &catalog {
            let case = format!("{service_code}/{code}");
            assert!(
                code.len() == 10
                    && code.starts_with("L-")
                    && code[2..]
                        .chars()
                        .all(|char| char.is_ascii_digit() || char.is_ascii_uppercase()),
                "case {case}: expected the code AWS mints for the quota, got {quota}"
            );
            published += 1;
        }
    }
    assert_eq!(
        published,
        rows().len(),
        "case catalog: expected every pinned row and nothing else, got {published} rows"
    );
}
