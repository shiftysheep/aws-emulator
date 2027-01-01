// SPDX-License-Identifier: CC0-1.0

//! The SENTENCE and the ADJUSTABILITY each of the licence, migration, messaging, database and
//! network service codes publishes under its quota codes, over the wire.
//!
//! THE RULE: a default-quota row carries the members AWS publishes UNDER ITS OWN `QuotaCode` —
//! the `Description` that code's quota is documented by, verbatim, and the `Adjustable` flag,
//! `QuotaName`, `Value` and `Unit` published with it — so a client reading a row reads that
//! quota's own documentation rather than nothing at all, another quota's text, or a flag that
//! fell back to a default. `Adjustable` is the flag a client tests before asking for an
//! increase, so a row serving it the wrong way round makes the client offer an increase AWS
//! refuses or hide one that is available; a row serving no `Description` makes a quota AWS
//! documents look undocumented.
//!
//! The table below spans what the rule generalises over rather than one recorded response: ten
//! service codes; sentences from four words to three dependent clauses; rows whose text is
//! stated by the recorded listing beside rows whose text no source states, which therefore
//! publish none; a service whose sentence is its `QuotaName` beside services that word theirs
//! as a counted plane; rows published both ways round on `Adjustable`, including a service
//! that publishes one class both ways; limits from 1 to 2 000 000; rows measured in
//! `Gigabytes` and `Megabytes` beside the unitless counts; and a rate class metered by an
//! `AWS/Usage` call count over a one-second window, published at two different allowances. The
//! aggregate control-plane rate of `mq` and the two per-account-per-Region planes of
//! `network-firewall` are pinned to the sentences the recorded listing of those codes states,
//! which is what they publish now that it does.
//!
//! SOURCE for every expectation: AWS's published default-quota data for each `ServiceCode`
//! (what `aws service-quotas list-aws-default-service-quotas --service-code <code>` reports)
//! as the recorded listing of that code states it — which `QuotaCode` publishes which quota,
//! the sentence it is documented by, the name, the limit, the unit and the adjustability —
//! which is where `src/state/quota_rows/<code>.rs` takes each row from. Where the recorded
//! listing is known to carry a sentence under a code but not what that sentence says, the row
//! publishes the sentence of its own CLASS as the service words that class (memorydb
//! `L-48695EA8`, network-security-manager `L-8D39D572` and `L-948719E3`, the medical-imaging
//! measured planes `L-09BF036A` and `L-A880A4C2`, and the mgn rows,
//! which this service words as their own `QuotaName`); such a sentence is pinned here only
//! because replaying the recorded listing of that code reports the row as matching, so it is
//! the published text and not merely this catalog's choice. Every row of these ten catalogs
//! is documented that way, so each one pinned here carries a sentence.
//! `smithy_query(query="shape", shape="ServiceQuota")` for the modelled members:
//! `Description` is `QuotaDescription` (`@length` 0..350) and `Adjustable` is a boolean with
//! `@default false`.
//!
//! The harness (`call_count`, `client`, `default_quotas_by_code`, `emulator`,
//! `pinned_sentence`, `published_row`, `served_facts`, `DESCRIPTION_MAX_LENGTH`) is the one
//! `quota_workflow.rs` owns, so this suite keeps no second copy of it.

use std::collections::BTreeSet;

use serde_json::{json, Value};

use crate::quota_workflow::{
    call_count, client, default_quotas_by_code, emulator, pinned_sentence, published_row,
    served_facts, PublishedRow, RowSentence, DESCRIPTION_MAX_LENGTH,
};

/// One per-API request-rate row of Amazon Neptune Analytics, with the window, the usage
/// series and the adjustability the class is published with.
fn neptune_graph_rate(
    quota_code: &'static str,
    quota_name: &'static str,
    api: &'static str,
    rate: f64,
) -> PublishedRow {
    published_row("neptune-graph", quota_code, quota_name, rate)
        .fixed()
        .period(1, "SECOND")
        .metered(call_count("NeptuneGraph", api))
}

/// The rows this suite pins.
fn rows() -> Vec<PublishedRow> {
    vec![
        // license-manager-user-subscriptions — the instance plane of one user, worded by the
        // association, beside the subscription class it sits among.
        published_row(
            "license-manager-user-subscriptions",
            "L-8BE7CFDB",
            "Instance associations per user",
            25.0,
        )
        .describe(
            "The maximum number of instances that a user can be associated with in this \
             account in the current Region.",
        ),
        published_row(
            "license-manager-user-subscriptions",
            "L-79A245D6",
            "User-based subscriptions for Visual Studio Enterprise",
            30.0,
        )
        .describe(
            "The maximum number of user-based subscriptions for Visual Studio Enterprise that \
             you can create in this account in the current Region.",
        ),
        // medical-imaging — the two import/metadata planes, both fixed and both documented,
        // beside the two rows whose own sentence no source states.
        published_row(
            "medical-imaging",
            "L-3A735C4C",
            "Maximum number of instances in an image set for GetImageSetMetadata",
            6000.0,
        )
        .fixed()
        .describe(
            "The maximum number of instances in an instance-store image set for which \
             GetImageSetMetadata can return metadata. For larger image sets, retrieve \
             metadata per series or instance with the DICOMweb WADO-RS APIs.",
        ),
        published_row(
            "medical-imaging",
            "L-82EB2111",
            "Maximum number of nested folders in a DICOM import job",
            10_000.0,
        )
        .fixed()
        .describe(
            "The maximum number of nested folders in a DICOM import job in the current AWS \
             Region",
        ),
        published_row(
            "medical-imaging",
            "L-685AAB3A",
            "Maximum number of files in a DICOM import job",
            5000.0,
        )
        .describe(
            "The maximum number of files in a DICOM import job in the current AWS Region",
        ),
        published_row(
            "medical-imaging",
            "L-50CE6E80",
            "Maximum uncompressed size of ImageSetMetadata for a CopyImageSet source or \
             destination image set",
            1024.0,
        )
        .unit("Megabytes")
        .fixed()
        .describe(
            "The maximum uncompressed size (in MB) of the ImageSetMetadata of the source and \
             destination image sets in a CopyImageSet request, for image sets stored in the \
             older (non-instance-store) format. The request fails if either is larger.",
        ),
        published_row(
            "medical-imaging",
            "L-2020885D",
            "Maximum concurrent DeleteImageSet requests per data store",
            100.0,
        )
        .describe(
            "The maximum concurrent DeleteImageSet requests per data store in the current AWS \
             Region",
        ),
        // The two measured planes this service publishes with NO sentence of their own: the
        // payload one `UpdateImageSetMetadata` request may carry and the total file size of one
        // DICOM import job, each measured in the unit its own name states.
        published_row(
            "medical-imaging",
            "L-A880A4C2",
            "Maximum payload size limit (in KB) accepted by UpdateImageSetMetadata",
            30.0,
        )
        .unit("Kilobytes")
        .fixed()
        .describe(
            "The maximum payload size limit (in KB) accepted by UpdateImageSetMetadata in the \
             current AWS Region",
        ),
        published_row(
            "medical-imaging",
            "L-09BF036A",
            "Maximum size (in GB) of all files in a DICOM import job",
            10.0,
        )
        .unit("Gigabytes")
        .fixed()
        .describe(
            "The maximum size (in GB) of all files in a DICOM import job in the current AWS \
             Region",
        ),
        // memorydb — the per-Region and per-user-group planes, each documented with what it
        // counts named in the sentence.
        published_row("memorydb", "L-7BC2A09E", "Nodes per Region (MemoryDB)", 300.0).describe(
            "The maximum number of nodes across all MemoryDB clusters in a Region. This quota \
             applies to both your reserved and non-reserved nodes within the given Region. You \
             can have up to 300 reserved nodes and 300 non-reserved nodes in the same Region.",
        ),
        published_row(
            "memorydb",
            "L-9DDCFD10",
            "Users per User Group (MemoryDB)",
            100.0,
        )
        .describe("The maximum number of users you can define for a user group for MemoryDB."),
        published_row(
            "memorydb",
            "L-8B9CD3D0",
            "Subnet groups per Region (MemoryDB)",
            300.0,
        )
        .describe(
            "The maximum number of subnet groups you can create in a Region for MemoryDB.",
        ),
        published_row(
            "memorydb",
            "L-4BFB02AA",
            "User Groups per Region (MemoryDB)",
            200.0,
        )
        .describe(
            "The maximum number of user groups you can create in a Region for MemoryDB.",
        ),
        published_row(
            "memorydb",
            "L-48695EA8",
            "Parameter groups per Region (MemoryDB)",
            300.0,
        )
        .describe(
            "The maximum number of parameter groups you can create in a Region for MemoryDB.",
        ),
        published_row(
            "memorydb",
            "L-A1C3C09E",
            "Nodes per cluster (Cluster mode enabled) (MemoryDB)",
            90.0,
        )
        .describe("The maximum number of nodes in an individual MemoryDB cluster."),
        published_row(
            "memorydb",
            "L-63EE95F8",
            "Subnets per subnet group (MemoryDB)",
            20.0,
        )
        .describe(
            "The maximum number of subnets you can define for a subnet group for MemoryDB.",
        ),
        // mgn — the service that documents every quota with its own name, published both ways
        // round on Adjustable.
        published_row("mgn", "L-D5507441", "Max active applications", 200.0)
            .fixed()
            .describe("Max active applications"),
        published_row(
            "mgn",
            "L-D617A7E7",
            "Max network migration definitions per account per Region",
            5.0,
        )
        .describe("Max network migration definitions per account per Region"),
        published_row(
            "mgn",
            "L-866BF8B4",
            "Max NSX security policy rules per network migration definition",
            2500.0,
        )
        .describe("Max NSX security policy rules per network migration definition"),
        published_row("mgn", "L-BB9C7114", "Max archived waves", 10_000.0)
            .fixed()
            .describe("Max archived waves"),
        published_row(
            "mgn",
            "L-967C958D",
            "Max Total Source Servers Per AWS Account",
            50_000.0,
        )
        .fixed()
        .describe("Max Total Source Servers Per AWS Account"),
        published_row("mgn", "L-0E532B45", "Max actions per source server", 100.0)
            .fixed()
            .describe("Max actions per source server"),
        published_row("mgn", "L-9FD6E875", "Max active waves", 200.0)
            .fixed()
            .describe("Max active waves"),
        // migrationhuborchestrator — the whole catalog of that code, each row documented by
        // the plane it counts in a given step group, workflow or region.
        published_row(
            "migrationhuborchestrator",
            "L-71F71C2E",
            "Maximum steps per step group",
            15.0,
        )
        .describe("The maximum number of step in a given step group"),
        published_row(
            "migrationhuborchestrator",
            "L-9E55B371",
            "Maximum workflows",
            50.0,
        )
        .describe("The maximum number of workflows for a given account in a given region"),
        published_row(
            "migrationhuborchestrator",
            "L-FD489B05",
            "Maximum step groups per workflow",
            15.0,
        )
        .describe("The maximum number of step groups in a given workflow"),
        // mq — the fixed control-plane, storage and security-group planes, each documented
        // with the engines its sentence calls out, beside the rate row that publishes none.
        published_row("mq", "L-5EF2BBC7", "Revisions per configuration", 300.0)
            .fixed()
            .describe(
                "The maximum number of revisions per configuration. This does not apply to \
                 RabbitMQ brokers.",
            ),
        published_row("mq", "L-5775772E", "API burst limit", 100.0)
            .fixed()
            .describe(
                "The API burst limit, aggregated per AWS account, across all Amazon MQ APIs \
                 to maintain service bandwidth. This doesn't apply to ActiveMQ or RabbitMQ \
                 broker messaging APIs. For example, Amazon MQ doesn't throttle the sending \
                 or receiving of messages.",
            ),
        published_row(
            "mq",
            "L-B0F7ED94",
            "Storage capacity per larger broker",
            200.0,
        )
        .unit("Gigabytes")
        .fixed()
        .describe("The maximum storage capacity (in GB) per mq.m5.* instance type broker."),
        published_row("mq", "L-8113B3FA", "Security groups per broker", 5.0)
            .fixed()
            .describe("The maximum number of security groups per broker."),
        published_row("mq", "L-D9C3728B", "API rate limit", 15.0)
            .fixed()
            .describe(
                "The API rate limit, aggregated per AWS account, across all Amazon MQ APIs to \
                 maintain service bandwidth. This doesn't apply to ActiveMQ or RabbitMQ broker \
                 messaging APIs. For example, Amazon MQ doesn't throttle the sending or \
                 receiving of messages.",
            ),
        // neptune-graph — the per-API rate class, documented by the operation it throttles and
        // the region the calls are made in, published at two allowances.
        neptune_graph_rate("L-BAD55E25", "Rate of TagResource API requests", "TagResource", 25.0)
            .describe(
                "The maximum number of TagResource requests that you can make per second in \
                 current region.",
            ),
        neptune_graph_rate(
            "L-F4990E36",
            "Rate of ListGraphSnapshots API requests",
            "ListGraphSnapshots",
            25.0,
        )
        .describe(
            "The maximum number of ListGraphSnapshots requests that you can make per second \
             in current region.",
        ),
        neptune_graph_rate(
            "L-ACC6671C",
            "Rate of CreateGraphSnapshot API requests",
            "CreateGraphSnapshot",
            10.0,
        )
        .describe(
            "The maximum number of CreateGraphSnapshot requests that you can make per second \
             in current region.",
        ),
        neptune_graph_rate(
            "L-145FBBEC",
            "Rate of DeletePrivateGraphEndpoint API requests",
            "DeletePrivateGraphEndpoint",
            25.0,
        )
        .describe(
            "The maximum number of DeletePrivateGraphEndpoint requests that you can make per \
             second in current region.",
        ),
        // network-firewall — the rule-group size and the three fixed planes, each documented
        // by the resource its limit is counted on, beside the two rows that publish none.
        published_row(
            "network-firewall",
            "L-9E55B2E0",
            "Suricata rules string size",
            2_000_000.0,
        )
        .fixed()
        .describe(
            "The maximum size of a Suricata-compatible rules string for a rule group, in \
             bytes.",
        ),
        published_row(
            "network-firewall",
            "L-4F6C862E",
            "TLS inspection configurations per policy",
            1.0,
        )
        .fixed()
        .describe("The maximum number of TLS inspection configurations per policy."),
        published_row(
            "network-firewall",
            "L-9B5B9EFB",
            "Number of policies that can use the same rule group",
            1000.0,
        )
        .fixed()
        .describe("The maximum number of firewall policies that can use the same rule group."),
        published_row(
            "network-firewall",
            "L-00042DEC",
            "Number of firewalls that can use the same policy",
            1000.0,
        )
        .fixed()
        .describe("The maximum number of firewalls that can use the same firewall policy."),
        published_row("network-firewall", "L-DBC1A782", "Resource filters", 50.0)
            .describe("The maximum number of resource filters per account per Region."),
        published_row("network-firewall", "L-801F8132", "TLS configurations", 20.0)
            .describe("The maximum number of TLS configurations per account per Region."),
        // network-security-manager — the fixed scope, deployment and template planes, worded
        // by what a deployment references and what the account creates.
        published_row(
            "network-security-manager",
            "L-9E165C73",
            "Scope expression depth",
            2.0,
        )
        .fixed()
        .describe("The maximum number of nested levels in a scope expression."),
        published_row(
            "network-security-manager",
            "L-52A995F6",
            "Policies per deployment",
            2.0,
        )
        .fixed()
        .describe(
            "The maximum number of policies that each deployment in this account can \
             reference.",
        ),
        published_row(
            "network-security-manager",
            "L-3B39598A",
            "Scopes per deployment",
            1.0,
        )
        .fixed()
        .describe(
            "The maximum number of scopes that each deployment in this account can reference.",
        ),
        published_row(
            "network-security-manager",
            "L-B9F0D15B",
            "Templates per account",
            100.0,
        )
        .fixed()
        .describe(
            "The maximum number of templates that you can create in this account in the \
             current Region.",
        ),
        published_row(
            "network-security-manager",
            "L-948719E3",
            "Templates per AWS WAF policy",
            2.0,
        )
        .fixed()
        .describe(
            "The maximum number of templates that each AWS WAF policy in this account can \
             reference.",
        ),
        // networkinsights — one code serving both analyzers, every row documented by what the
        // account is allowed and named for the analyzer the plane belongs to.
        published_row(
            "networkinsights",
            "L-B393345A",
            "Reachability Analyzer concurrent Analyses",
            100.0,
        )
        .describe("The maximum number of concurrently running analyses allowed for the account"),
        published_row(
            "networkinsights",
            "L-06B98CB1",
            "Network Access Analyzer Access Scope Analyses",
            10_000.0,
        )
        .describe("The maximum number of access scope analyses allowed for the account"),
        published_row(
            "networkinsights",
            "L-72DF2E0E",
            "Network Access Analyzer Access Scopes",
            1000.0,
        )
        .describe("The maximum number of access scopes allowed for the account."),
        published_row(
            "networkinsights",
            "L-51CB2D5B",
            "Reachability Analyzer Paths",
            1000.0,
        )
        .describe("The maximum number of paths allowed for the account."),
        published_row(
            "networkinsights",
            "L-2AC9F231",
            "Network Access Analyzer Concurrent Access Scope Analyses",
            25.0,
        )
        .describe(
            "The maximum number of concurrently running access scope analyses allowed for \
             the account",
        ),
        published_row(
            "networkinsights",
            "L-44B7545B",
            "Reachability Analyzer Analyses",
            10_000.0,
        )
        .describe("The maximum number of analyses allowed for the account"),
    ]
}

/// RULE: each row answers the sentence and the flags published under ITS OWN code, through the
/// listing and through the single default read alike.
#[tokio::test]
async fn each_code_answers_the_sentence_and_flags_published_under_it() {
    let engine = emulator();
    let rows = rows();

    // Two Regions, because the catalog is published per Region while the facts pinned here
    // are the service's rather than one Region's.
    for region in ["us-west-2", "eu-central-1"] {
        let caller = client(&engine, region);
        let services: BTreeSet<&str> = rows.iter().map(|row| row.service_code).collect();
        let mut catalogs = std::collections::BTreeMap::new();
        for service_code in services {
            catalogs.insert(
                service_code,
                default_quotas_by_code(&caller, service_code).await,
            );
        }

        for row in &rows {
            let case = format!("{region} {}/{}", row.service_code, row.quota_code);
            let listed = catalogs[row.service_code]
                .get(row.quota_code)
                .unwrap_or_else(|| panic!("case {case}: expected the code to publish a row"));

            let wanted = row.expected_facts();
            assert_eq!(
                served_facts(listed),
                wanted,
                "case {case}: expected {wanted}, got {listed}"
            );

            let served = listed.get("Description").cloned().unwrap_or(Value::Null);
            match pinned_sentence(row) {
                Some(sentence) => assert_eq!(
                    served,
                    json!(sentence),
                    "case {case}: expected the sentence published under this code, got {served}"
                ),
                // A row whose own sentence no source states publishes none at all rather
                // than another quota's text.
                None => assert!(
                    served.is_null(),
                    "case {case}: a row whose published text no source states carries none, \
                     got {served}"
                ),
            }
            assert!(
                served.as_str().unwrap_or_default().chars().count() <= DESCRIPTION_MAX_LENGTH,
                "case {case}: a published sentence fits the modelled bound, got {} characters",
                served.as_str().unwrap_or_default().chars().count()
            );

            // The single default read answers the same record the listing carries.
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

/// RULE: a sentence documents ONE quota, so no two codes of a service publish the same text —
/// a row carrying a neighbour's sentence would document the wrong limit.
#[tokio::test]
async fn a_published_sentence_documents_one_code_of_its_service() {
    let engine = emulator();
    let caller = client(&engine, "ap-southeast-2");
    let services: BTreeSet<&str> = rows().iter().map(|row| row.service_code).collect();

    for service_code in services {
        let catalog = default_quotas_by_code(&caller, service_code).await;
        let mut seen: std::collections::BTreeMap<String, String> = std::collections::BTreeMap::new();
        for (quota_code, quota) in &catalog {
            let Some(sentence) = quota["Description"].as_str() else {
                continue;
            };
            let case = format!("{service_code}/{quota_code}");
            if let Some(other) = seen.insert(sentence.to_string(), quota_code.clone()) {
                panic!(
                    "case {case}: a sentence documents one code of its service, got it \
                     published under {other} too: {sentence:?}"
                );
            }
        }
    }
}

/// The pinned table spans what the rule generalises over rather than one recorded row.
#[test]
fn the_pinned_table_spans_the_class() {
    let rows = rows();
    let services: BTreeSet<&str> = rows.iter().map(|row| row.service_code).collect();
    assert_eq!(
        services.len(),
        10,
        "expected every covered catalog to be pinned, got {services:?}"
    );

    assert!(
        rows.iter().any(|row| row.adjustable) && rows.iter().any(|row| !row.adjustable),
        "expected the table to span both adjustabilities"
    );
    assert!(
        rows.iter()
            .all(|row| matches!(row.sentence, RowSentence::Published(_))),
        "expected every pinned row of these catalogs to be documented, because each row's \
         sentence is either stated by a source or yielded by its service's class wording"
    );

    let sentences: Vec<usize> = rows
        .iter()
        .filter_map(|row| pinned_sentence(row).map(|sentence| sentence.chars().count()))
        .collect();
    let shortest = sentences.iter().copied().min().unwrap_or_default();
    let longest = sentences.iter().copied().max().unwrap_or_default();
    assert!(
        shortest < 30 && longest > 200 && longest <= DESCRIPTION_MAX_LENGTH,
        "expected the pinned sentences to span the modelled length, got {shortest}..{longest}"
    );

    let units: BTreeSet<&str> = rows.iter().map(|row| row.unit).collect();
    assert!(
        units.len() == 4
            && units.contains("Gigabytes")
            && units.contains("Megabytes")
            && units.contains("Kilobytes"),
        "expected the measured rows beside the unitless counts, got {units:?}"
    );

    let rates: BTreeSet<u64> = rows
        .iter()
        .filter(|row| row.period.is_some())
        .map(|row| row.value as u64)
        .collect();
    assert!(
        rates.len() >= 2,
        "expected one rate class published at more than one allowance, got {rates:?}"
    );
}
