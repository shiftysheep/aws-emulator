// SPDX-License-Identifier: CC0-1.0

//! What a Control Catalog page has to CONTAIN, row by row.
//!
//! The rule under test: **the Control Catalog is an Amazon Web Services-owned read-only
//! publication, so a listing carries every row the publication publishes for what the
//! request narrows to — each under the publication's own ARN and with the publication's
//! own `Name`, `Description` and dates — and no row the publication does not publish
//! there**. `ListControls` "[r]eturns a paginated list of all available controls in the
//! Control Catalog library" and its `Implementations.Identifiers` filter narrows that
//! library to the control one implementing surface identifies; `ListObjectives` returns
//! objectives "from the Amazon Web Services Control Catalog" and its filter only "narrows
//! the results to a specific domain"; `Arn`, `Name` and `Description` are `@required` on
//! both summaries
//! (`smithy_query(query="operation", operation="ListControls,ListObjectives",
//! model_path="services/service-com-amazonaws-controlcatalog-controlcatalog/smithy-model/com-amazonaws-controlcatalog-controlcatalog.json")`).
//! Neither `MaxResults`/`NextToken` nor a filter changes WHICH rows exist, so a published
//! row absent from a page is a page a client cannot build a compliance framework from: the
//! control it would enable, or the objective a common control and a control mapping join
//! on, resolves to nothing.
//!
//! Two tables, one per listing, each spanning what the rule generalises over:
//!
//! * the control table holds one row per published AWS Config managed-rule control, differing
//!   in published severity, in the requirement its `ParameterRequirementSummary` states, in
//!   the governed resource types it carries (one type, and none at all), in whether its
//!   published paragraph states a compliance criterion after the sentence that is its name,
//!   and in the instant the catalog dates its release at;
//! * the objective table holds every objective the publication puts under one domain,
//!   differing in the size of the common-control set served under each (four, two and none).
//!
//! Every row is read through the filter that selects it AND through the unfiltered listing,
//! at several page sizes, so neither narrowing nor paging can be what makes a row appear.
//! The harness (`Emulator`, `drain`) is the one `control_catalog.rs` drives the service
//! through: the same `MultiServiceRouter` front door.

use std::collections::BTreeSet;

use crate::control_catalog::{at_path, catalog_arn, catalog_kind_arn, drain, strings, Emulator};
use crate::controlcatalog_published_asset_library::{
    domain_filter, member, serves_no_common_control_set, PAGE_SIZES,
};

/// The AWS Config implementation type, as the catalog spells it.
const CONFIG_RULE: &str = "AWS::Config::ConfigRule";

/// The instant the Control Catalog published its common-control library, which every
/// library entry carries as both `CreateTime` and `LastUpdateTime`.
///
/// Source: a recorded `ListObjectives` page, which dates every objective it carries at this
/// instant — the library is published as a whole, so its entries are not dated one by one.
const LIBRARY_PUBLICATION_TIME: f64 = 1_710_288_000.0;

/// The published identifier and name of the incident management domain.
///
/// Source: a recorded `ListDomains` page.
const INCIDENT_MANAGEMENT: (&str, &str) = ("acslzu9jr992jv4hjejegjnf0", "Incident management");

/// One control the catalog publishes over an AWS Config managed rule.
struct PublishedControl {
    /// The managed rule identifier that implements it: what `Implementation.Identifier`
    /// reports and what an `Implementations.Identifiers` filter names.
    rule: &'static str,
    /// The opaque identifier the control's published ARN carries.
    identifier: &'static str,
    /// The designators the catalog publishes the control under (`Aliases`).
    designators: &'static [&'static str],
    /// The control's published display name.
    name: &'static str,
    /// The control's published description, where a recorded page quotes it in full;
    /// `None` where it does not, because nothing is reconstructed here.
    description: Option<&'static str>,
    severity: &'static str,
    parameter_requirement_summary: &'static str,
    governed_resources: &'static [&'static str],
    /// The instant the catalog publishes as the control's release time.
    release_time: f64,
}

/// Controls the catalog publishes over AWS Config managed rules, as recorded
/// `ListControls` pages carry them.
///
/// Source: the recorded responses of `ListControls` narrowed to each rule below, which name
/// the control by `arn:{PARTITION}:controlcatalog:::control/{identifier}` and carry the
/// designators, name, description, severity, parameter requirement, governed resource types
/// and release instant written here. The rows span the class the rule generalises over (see
/// the header) rather than one shape of control, and the assertions below hold for each.
const PUBLISHED_CONFIG_RULE_CONTROLS: &[PublishedControl] = &[
    // The control published over the Amplify Hosting branch the Git repository no longer
    // has: governs one resource type, states its compliance criterion after its name, and
    // is published at the lowest severity the catalog uses.
    PublishedControl {
        rule: "AMPLIFY_APP_BRANCH_AUTO_DELETION_ENABLED",
        identifier: "euxuvowxng7e4is06zzg6avbj",
        designators: &["CONFIG.AMPLIFY.DT.3"],
        name: "Checks if AWS Amplify apps automatically disconnect a branch in Amplify \
               Hosting when you delete a branch from your Git repository",
        description: Some(
            "Checks if AWS Amplify apps automatically disconnect a branch in Amplify \
             Hosting when you delete a branch from your Git repository. The rule is \
             NON_COMPLIANT if configuration.EnableBranchAutoDeletion is false.",
        ),
        severity: "LOW",
        parameter_requirement_summary: "NONE",
        governed_resources: &["AWS::Amplify::App"],
        release_time: 1_735_516_800.0,
    },
    PublishedControl {
        rule: "ACM_CERTIFICATE_TRANSPARENT_LOGGING_ENABLED",
        identifier: "807si05f8op37hy9qnk5nzylq",
        designators: &["CONFIG.ACM.DT.2"],
        name: "Checks if AWS Certificate Manager certificates have certificate \
               transparency logging enabled",
        description: Some(
            "Checks if AWS Certificate Manager certificates have certificate transparency \
             logging enabled. The rule is NON_COMPLIANT if \
             CertificateTransparencyLoggingPreference is explicitly set DISABLED.",
        ),
        severity: "MEDIUM",
        parameter_requirement_summary: "NONE",
        governed_resources: &["AWS::CertificateManager::Certificate"],
        release_time: 1_779_840_000.0,
    },
    // A control whose implementing rule takes input parameters, so its summary is OPTIONAL
    // rather than NONE.
    PublishedControl {
        rule: "ALB_TAGGED",
        identifier: "a47tzg7i4roo5rk94ibqzs34i",
        designators: &["CONFIG.ELASTICLOADBALANCING.DT.7"],
        name: "Checks if Application Load Balancers have tags",
        description: Some(
            "Checks if Application Load Balancers have tags. Optionally, you can specify \
             tag keys. The rule is NON_COMPLIANT if there are no tags or if the specified \
             tag keys are not present. The rule does not check for tags starting with \
             'aws:'.",
        ),
        severity: "LOW",
        parameter_requirement_summary: "OPTIONAL",
        governed_resources: &["AWS::ElasticLoadBalancingV2::LoadBalancer"],
        release_time: 1_745_884_800.0,
    },
    PublishedControl {
        rule: "ALB_INTERNAL_SCHEME_CHECK",
        identifier: "5b7z25mxeg9slqbc518xu5sv0",
        designators: &["CONFIG.ELASTICLOADBALANCING.DT.6"],
        name: "Checks if an Application Load Balancer scheme is internal",
        description: Some(
            "Checks if an Application Load Balancer scheme is internal. The rule is \
             NON_COMPLIANT if configuration.scheme is not set to internal.",
        ),
        severity: "HIGH",
        parameter_requirement_summary: "NONE",
        governed_resources: &["AWS::ElasticLoadBalancingV2::LoadBalancer"],
        release_time: 1_731_283_200.0,
    },
    // A control over an account-wide setting, which the catalog publishes with no governed
    // resource type at all, and whose paragraph a recorded page does not quote.
    PublishedControl {
        rule: "ACCOUNT_PART_OF_ORGANIZATIONS",
        identifier: "4x11tie7h25sws4g7ilakhcb7",
        designators: &["CONFIG.ACCOUNT.DT.1"],
        name: "Rule checks whether AWS account is part of AWS Organizations",
        description: None,
        severity: "HIGH",
        parameter_requirement_summary: "OPTIONAL",
        governed_resources: &[],
        release_time: 1_594_166_400.0,
    },
    PublishedControl {
        rule: "MULTI_REGION_CLOUD_TRAIL_ENABLED",
        identifier: "d5kdbugbadk3r481vtwnvoynv",
        designators: &["CONFIG.CLOUDTRAIL.DT.10"],
        name: "Checks that there is at least one multi-region AWS CloudTrail",
        description: None,
        severity: "HIGH",
        parameter_requirement_summary: "OPTIONAL",
        governed_resources: &["AWS::CloudTrail::Trail"],
        release_time: 1_539_993_600.0,
    },
];

/// One objective the publication puts under a domain.
struct PublishedObjective {
    /// The opaque identifier the objective's published ARN carries.
    identifier: &'static str,
    name: &'static str,
    description: &'static str,
}

/// Every objective the publication puts under the incident management domain.
///
/// Source: a recorded `ListObjectives` page, which carries exactly these five identifiers
/// with this domain and quotes the name and paragraph written here for each.
const PUBLISHED_INCIDENT_OBJECTIVES: &[PublishedObjective] = &[
    PublishedObjective {
        identifier: "asbzma1bnognuxjbc67dbbbxb",
        name: "Incident response planning",
        description: "This control objective focuses on developing and maintaining incident response plans, assimilating an incident response team, defining roles and responsibilities, and conducting incident response training and exercises. This enables the organization to act quickly and respond efficiently in the event of a threat.",
    },
    PublishedObjective {
        identifier: "q5m8ag0ewo2q1gj2egt0oiw6",
        name: "Incident containment and mitigation",
        description: "This control objective focuses on containing and limiting the impact of security incidents, and mitigating the root cause of an incident to prevent further damage to the organization and assets.",
    },
    PublishedObjective {
        identifier: "h9ksc6g04mhzx2ewthrtktco",
        name: "Incident investigation and response",
        description: "This control objective focuses on investigating security incidents, including preserving and analyzing evidence, conducting interviews, performing root cause analysis, and implementing remediation measures. This enables organizations to take corrective actions to prevent recurrence and demonstrates the organization's commitment to protect the well-being of people.",
    },
    PublishedObjective {
        identifier: "a6ihee17qsvu28p9orr72ri00",
        name: "Incident reporting and communication",
        description: "This control objective focuses on reporting potential security incidents to appropriate security personnel and communicating security incidents to relevant stakeholders to improve risk management, take necessary response actions, and track incident progress to help determine business impacts.",
    },
    // The objective the publication puts under this domain for the MEASUREMENT of incident
    // management. Its paragraph ends without a closing full stop, as the recorded page
    // carries it, and no record of the common-control set it publishes is served, because
    // this project holds neither the identifiers nor the paragraphs of that set.
    PublishedObjective {
        identifier: "710tiwdcbaqxcewwfhpfu40xx",
        name: "Incident metrics and continuous improvement",
        description: "This control objective focuses on measuring and tracking incident management performance, such as incident response times, incident resolution rates, and root cause analysis outcomes",
    },
];

/// The request body that narrows `ListControls` to one implementation identifier.
fn identifier_filter(rule: &str) -> String {
    format!(r#"{{"Filter":{{"Implementations":{{"Identifiers":["{rule}"]}}}}}}"#)
}


/// Every member of the control table is served for the filter that names its implementing
/// rule — under the catalog's published ARN, designators, text, severity, parameter
/// requirement, governed resources and release instant — and the same record comes back in
/// the unfiltered library at every page size.
#[tokio::test]
async fn a_rule_filtered_page_carries_the_published_control_for_that_rule() {
    let emulator = Emulator::new();
    let library = drain(&emulator, "/list-controls", "Controls", None, "{}").await;
    assert!(
        !library.is_empty(),
        "case catalog: ListControls must publish the catalog's controls"
    );

    for row in PUBLISHED_CONFIG_RULE_CONTROLS {
        let arn = catalog_arn(row.identifier);
        for page_size in PAGE_SIZES {
            let case = format!("{} at page size {page_size:?}", row.rule);
            let selected = drain(
                &emulator,
                "/list-controls",
                "Controls",
                page_size,
                &identifier_filter(row.rule),
            )
            .await;
            assert_eq!(
                selected.len(),
                1,
                "case {case}: expected the one control the catalog publishes over this \
                 rule, got {selected:?}"
            );
            let control = &selected[0];

            assert_eq!(
                member(control, &["Arn"], &case),
                arn,
                "case {case}: expected the catalog's published ARN {arn}, got {:?}",
                control["Arn"]
            );
            assert_eq!(
                member(control, &["Implementation", "Type"], &case),
                CONFIG_RULE,
                "case {case}: expected the implementing surface {CONFIG_RULE}, got {:?}",
                control["Implementation"]
            );
            assert_eq!(
                member(control, &["Implementation", "Identifier"], &case),
                row.rule,
                "case {case}: expected the implementing rule {}, got {:?}",
                row.rule,
                control["Implementation"]
            );
            assert_eq!(
                strings(control, "Aliases"),
                row.designators,
                "case {case}: expected the published designators {:?}, got {:?}",
                row.designators,
                strings(control, "Aliases")
            );
            assert_eq!(
                member(control, &["Name"], &case),
                row.name,
                "case {case}: expected the published name {:?}, got {:?}",
                row.name,
                control["Name"]
            );
            if let Some(description) = row.description {
                assert_eq!(
                    member(control, &["Description"], &case),
                    description,
                    "case {case}: expected the published description {description:?}, got \
                     {:?}",
                    control["Description"]
                );
            }
            // The published name is the first sentence of the published paragraph, so a
            // record whose paragraph does not restate it is not the published one.
            let description = member(control, &["Description"], &case);
            assert!(
                description.starts_with(row.name),
                "case {case}: expected a description opening with the published name {:?}, \
                 got {description:?}",
                row.name
            );
            assert_eq!(
                member(control, &["Behavior"], &case),
                "DETECTIVE",
                "case {case}: expected the behavior the catalog publishes for a control \
                 over a Config managed rule, got {:?}",
                control["Behavior"]
            );
            assert_eq!(
                member(control, &["Severity"], &case),
                row.severity,
                "case {case}: expected the published severity {}, got {:?}",
                row.severity,
                control["Severity"]
            );
            assert_eq!(
                member(control, &["ParameterRequirementSummary"], &case),
                row.parameter_requirement_summary,
                "case {case}: expected ParameterRequirementSummary {}, got {:?}",
                row.parameter_requirement_summary,
                control["ParameterRequirementSummary"]
            );
            assert_eq!(
                strings(control, "GovernedResources"),
                row.governed_resources,
                "case {case}: expected the governed resource types {:?}, got {:?}",
                row.governed_resources,
                strings(control, "GovernedResources")
            );
            assert_eq!(
                strings(control, "GovernedProviders"),
                ["AWS"],
                "case {case}: expected the governing provider AWS, got {:?}",
                strings(control, "GovernedProviders")
            );
            assert_eq!(
                control["CreateTime"].as_f64(),
                Some(row.release_time),
                "case {case}: expected the published release instant {}, got {:?}",
                row.release_time,
                control["CreateTime"]
            );

            // The filter narrows the library; it does not hold records of its own.
            let published = library
                .iter()
                .find(|entry| at_path(entry, &["Arn"]) == Some(arn.as_str()))
                .unwrap_or_else(|| {
                    panic!("case {case}: the unfiltered library must publish {arn} too")
                });
            assert_eq!(
                control, published,
                "case {case}: the filtered and the unfiltered listing must report one record"
            );
        }

        // What a client does with the row it walked: read the control back by the ARN the
        // page carried.
        let published = library
            .iter()
            .find(|entry| at_path(entry, &["Arn"]) == Some(arn.as_str()))
            .unwrap_or_else(|| panic!("case {}: the library publishes {arn}", row.rule));
        let read_back = emulator
            .ok("/get-control", &format!(r#"{{"ControlArn":"{arn}"}}"#))
            .await;
        for path in ["Arn", "Name", "Description", "Severity", "CreateTime"] {
            assert_eq!(
                read_back[path], published[path],
                "case {}: GetControl and ListControls must report one {path}",
                row.rule
            );
        }
    }

    // The rows span what the rule generalises over, so nothing above is read off one shape
    // of published control.
    let severities: BTreeSet<&str> = PUBLISHED_CONFIG_RULE_CONTROLS
        .iter()
        .map(|row| row.severity)
        .collect();
    let summaries: BTreeSet<&str> = PUBLISHED_CONFIG_RULE_CONTROLS
        .iter()
        .map(|row| row.parameter_requirement_summary)
        .collect();
    let resource_counts: BTreeSet<usize> = PUBLISHED_CONFIG_RULE_CONTROLS
        .iter()
        .map(|row| row.governed_resources.len())
        .collect();
    assert!(
        severities.len() >= 3,
        "case table: the rows must span several published severities, saw {severities:?}"
    );
    assert!(
        summaries.len() >= 2,
        "case table: the rows must span several published parameter requirements, saw \
         {summaries:?}"
    );
    assert!(
        resource_counts.contains(&0) && resource_counts.contains(&1),
        "case table: the rows must span controls with and without a governed resource \
         type, saw {resource_counts:?}"
    );
}

/// A domain's objective page is exactly the set of objectives the publication puts under
/// that domain: every one of them, under the publication's own identifier and with its
/// published name, paragraph and library dates, and nothing beside them — at every page
/// size and identically in the unfiltered listing.
#[tokio::test]
async fn a_domains_objective_page_is_the_published_objective_set() {
    let emulator = Emulator::new();
    let (domain, domain_name) = INCIDENT_MANAGEMENT;
    let domain_arn = catalog_kind_arn("domain", domain);
    let published: BTreeSet<String> = PUBLISHED_INCIDENT_OBJECTIVES
        .iter()
        .map(|row| catalog_kind_arn("objective", row.identifier))
        .collect();

    for page_size in PAGE_SIZES {
        let case = format!("domain {domain} at page size {page_size:?}");
        let whole = drain(&emulator, "/objectives", "Objectives", page_size, "{}").await;
        let served = drain(
            &emulator,
            "/objectives",
            "Objectives",
            page_size,
            &domain_filter(&domain_arn),
        )
        .await;
        let served_arns: BTreeSet<String> = served
            .iter()
            .filter_map(|objective| at_path(objective, &["Arn"]).map(str::to_string))
            .collect();
        assert_eq!(
            served_arns, published,
            "case {case}: expected exactly the objectives the publication puts under this \
             domain, got {served_arns:?}"
        );

        for row in PUBLISHED_INCIDENT_OBJECTIVES {
            let arn = catalog_kind_arn("objective", row.identifier);
            let case = format!("{} under {case}", row.identifier);
            let objective = served
                .iter()
                .find(|objective| at_path(objective, &["Arn"]) == Some(arn.as_str()))
                .unwrap_or_else(|| panic!("case {case}: the page must carry this objective"));
            assert_eq!(
                member(objective, &["Name"], &case),
                row.name,
                "case {case}: expected the published name {:?}, got {:?}",
                row.name,
                objective["Name"]
            );
            assert_eq!(
                member(objective, &["Description"], &case),
                row.description,
                "case {case}: expected the published paragraph {:?}, got {:?}",
                row.description,
                objective["Description"]
            );
            assert_eq!(
                member(objective, &["Domain", "Arn"], &case),
                domain_arn,
                "case {case}: expected the domain filtered on, got {:?}",
                objective["Domain"]
            );
            assert_eq!(
                member(objective, &["Domain", "Name"], &case),
                domain_name,
                "case {case}: expected the domain's published name {domain_name:?}, got {:?}",
                objective["Domain"]
            );
            for dated in ["CreateTime", "LastUpdateTime"] {
                assert_eq!(
                    objective[dated].as_f64(),
                    Some(LIBRARY_PUBLICATION_TIME),
                    "case {case}: expected the library's publication instant as {dated}, \
                     got {:?}",
                    objective[dated]
                );
            }
            assert!(
                whole.contains(objective),
                "case {case}: the unfiltered listing must report the same record"
            );
        }
    }

    // The rows span the size of the common-control set served under an objective, so the
    // membership rule above is not read off one shape of objective.
    let mut set_sizes: BTreeSet<usize> = BTreeSet::new();
    for row in PUBLISHED_INCIDENT_OBJECTIVES {
        let arn = catalog_kind_arn("objective", row.identifier);
        let served = drain(
            &emulator,
            "/common-controls",
            "CommonControls",
            Some(3),
            &format!(r#"{{"CommonControlFilter":{{"Objectives":[{{"Arn":"{arn}"}}]}}}}"#),
        )
        .await;
        assert_eq!(
            served.is_empty(),
            serves_no_common_control_set(&arn),
            "case objective {}: only the objective the census of \
             `controlcatalog_published_asset_library` names is served with no \
             common-control set, got {} rows",
            row.identifier,
            served.len()
        );
        for common_control in &served {
            let case = format!("{} under objective {}", common_control["Arn"], row.identifier);
            assert_eq!(
                member(common_control, &["Objective", "Arn"], &case),
                arn,
                "case {case}: expected the objective filtered on, got {:?}",
                common_control["Objective"]
            );
            assert_eq!(
                member(common_control, &["Objective", "Name"], &case),
                row.name,
                "case {case}: expected the objective's published name {:?}, got {:?}",
                row.name,
                common_control["Objective"]
            );
        }
        set_sizes.insert(served.len());
    }
    assert!(
        set_sizes.len() >= 3 && set_sizes.contains(&0),
        "case table: the rows must span several common-control set sizes, including an \
         objective served with none, saw {set_sizes:?}"
    );
}
