// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for ONE invariant of every answer this service gives about a resource a
//! client POLLS — a domain, an OpenSearch UI application and a package: the member a
//! documented readiness poll KEYS ON is always there, and the record reaches its settled
//! state on READS alone.
//!
//! Every case drives the real wire path — a `restJson1` HTTP request through the
//! multi-service router into the mounted service — so what is asserted is what a client
//! sees, not what a handler returns. The harness comes from [`super::domain_lifecycle`], the
//! application calls from [`super::application_updates`] and [`super::application_deletion`],
//! the listing from [`super::application_listing`], and the package calls from
//! [`super::package_associations`] and [`super::published_package_catalog`]; this suite adds
//! no second copy of any of them.
//!
//! ONE rule:
//!
//! > every answer that reports a domain carries `DomainStatus$Created` ("true if domain
//! > creation is complete") and `DomainStatus$Processing` ("true if OpenSearch Service is
//! > processing configuration changes, false if the configuration is active") as a boolean,
//! > every answer that reports an application carries `status` from `ApplicationStatus`, and
//! > every answer that reports a package carries `PackageDetails$PackageStatus` from
//! > `PackageStatus` — in EVERY lifecycle state the record passes through and on EVERY path
//! > that reports it — so a client's readiness poll always has a value to decide on and
//! > terminates on a read rather than on a member that is not there.
//!
//! What a client does with it is why it matters: the documented wait after `CreateDomain` is
//! a poll of `DescribeDomain` for `Created` and no longer `Processing` with an endpoint
//! published, the documented wait after `CreateApplication` is a poll of
//! `GetApplication` for a settled `status`, and the wait after `CreatePackage` is a poll of
//! `DescribePackages` for the content in place. A read that leaves the polled member absent
//! leaves such a client with nothing to branch on — it cannot tell "not ready yet" from "no
//! answer about readiness at all" — so it waits to its own deadline however correct every
//! other member of that answer is. The same client issues NO step call of its own: every
//! settled state below is reached by polling the condition through the read a client polls
//! and nothing else.
//!
//! The AXIS is presence across the whole lifecycle and across every read path, which is what
//! no sibling suite asserts: the VALUES these members take in one state are
//! [`super::vpc_domain_readiness`]'s (a created VPC domain settling and publishing its
//! hosts), [`super::provisioning_is_observable_after_a_create`]'s (the transient state a
//! create leaves behind), [`super::created_application_readiness`]'s (an application being up
//! when its create answers), [`super::application_listing`]'s (a listing row and a read
//! agreeing), [`super::application_deletion`]'s (a delete leaving the record `DELETING`) and
//! [`super::package_copy_window`]'s (what an import's own window reports). The statuses of a
//! node MAINTENANCE action are not here for that reason: [`super::domain_maintenance`] and
//! [`super::maintenance_status_value_set`] already walk every `MaintenanceType` to its
//! terminal status on reads alone and hold each reported status to the set this service
//! publishes.
//!
//! The rows differ along what the rule generalises over: how a domain is reached (a public
//! endpoint, a VPC placement over either address family), what an application's create
//! carried, and which `PackageType` a package holds its content as.

use serde_json::{json, Value};
use service_com_amazonaws_opensearch_amazonopensearchservice::ops::types::{
    APPLICATION_STATUS_VALUES, PACKAGE_STATUS_VALUES,
};
use service_com_amazonaws_opensearch_amazonopensearchservice::state::{
    APPLICATION_STATUS_ACTIVE, APPLICATION_STATUS_DELETING, PACKAGE_STATUS_AVAILABLE,
    PACKAGE_STATUS_COPYING,
};

use super::application_deletion::delete_application;
use super::application_listing::list_applications;
use super::application_updates::{create_application, get_application};
use super::domain_lifecycle::{
    poll_until, provisioning_in_flight, publishes_an_address, string_member, Answer, Emulator,
    PREFIX,
};
use super::package_associations::{
    content_not_in_place, create_importing_package, described_status, settled_package,
    PACKAGE_TYPES,
};
use super::published_package_catalog::{describe as describe_packages, reported as package_rows};

/// One domain to report on: how it is reached, and which endpoint member it publishes once
/// its cluster is up.
struct Row {
    case: &'static str,
    domain: &'static str,
    /// The `VPCOptions` the create carries, or `None` for a domain reached on a public
    /// endpoint.
    vpc: Option<Value>,
    ip_address_type: Option<&'static str>,
    /// Whether the settled read publishes the per-sub-resource `Endpoints` map (a VPC-access
    /// domain) rather than the public `Endpoint` (a domain outside a VPC).
    publishes_endpoints_map: bool,
}

/// The table: the ways a domain is reached, which is what decides WHICH endpoint member the
/// settled read publishes — the member a readiness poll reads beside `Created` and
/// `Processing`.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a domain reached on a public endpoint",
            domain: "polled-public",
            vpc: None,
            ip_address_type: None,
            publishes_endpoints_map: false,
        },
        Row {
            case: "a VPC-access domain in one subnet",
            domain: "polled-vpc",
            vpc: Some(json!({
                "SubnetIds": ["subnet-0123456789abcdef0"],
                "SecurityGroupIds": ["sg-0123456789abcdef0"],
            })),
            ip_address_type: None,
            publishes_endpoints_map: true,
        },
        Row {
            case: "a dual-stack VPC-access domain",
            domain: "polled-vpc-dualstack",
            vpc: Some(json!({
                "SubnetIds": ["subnet-00000000000000001"],
                "SecurityGroupIds": ["sg-00000000000000001"],
            })),
            // `IPAddressType`'s `dualstack` value, the setting that gives a VPC-access domain
            // a second host beside its IPv4 one
            // (`smithy_query(query="shape",shape="IPAddressType")`).
            ip_address_type: Some("dualstack"),
            publishes_endpoints_map: true,
        },
    ]
}

/// The `CreateDomain` body for one row: a single-node cluster on EBS, with the placement the
/// row names.
fn create_body(row: &Row) -> Value {
    let mut body = json!({
        "DomainName": row.domain,
        "EngineVersion": "OpenSearch_2.11",
        "ClusterConfig": {
            "InstanceType": "t3.small.search",
            "InstanceCount": 1,
            "DedicatedMasterEnabled": false,
            "ZoneAwarenessEnabled": false,
        },
        "EBSOptions": { "EBSEnabled": true, "VolumeType": "gp3", "VolumeSize": 10 },
        "AccessPolicies": "{\"Version\":\"2012-10-17\",\"Statement\":[]}",
    });
    if let Some(vpc) = &row.vpc {
        body["VPCOptions"] = vpc.clone();
    }
    if let Some(ip_address_type) = row.ip_address_type {
        body["IPAddressType"] = json!(ip_address_type);
    }
    body
}

/// `DescribeDomains`: `POST /2021-01-01/opensearch/domain-info`, the BATCH read path, which
/// answers the same `DomainStatus` the single read does.
async fn describe_domains(emulator: &Emulator, names: &[&str]) -> Answer {
    emulator
        .call(
            "POST",
            &format!("{PREFIX}/opensearch/domain-info"),
            Some(json!({ "DomainNames": names })),
        )
        .await
}

/// The `DomainStatus` a batch read reported for `name`.
fn batched_status(answer: &Answer, name: &str, case: &str) -> Value {
    answer.body["DomainStatusList"]
        .as_array()
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected a DomainStatusList, got {:?}",
                answer.body
            )
        })
        .iter()
        .find(|status| status["DomainName"].as_str() == Some(name))
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected the batch to report {name:?}, got {:?}",
                answer.body
            )
        })
        .clone()
}

/// Assert that `status` carries the two members a domain readiness poll keys on, as booleans,
/// and answer the pair it carried so the caller can state what they mean in that state.
fn polled_members(status: &Value, case: &str, path: &str) -> (bool, bool) {
    let created = status["Created"].as_bool().unwrap_or_else(|| {
        panic!(
            "case {case:?}: expected {path} to carry a boolean Created, got {status:?}"
        )
    });
    let processing = status["Processing"].as_bool().unwrap_or_else(|| {
        panic!(
            "case {case:?}: expected {path} to carry a boolean Processing, got {status:?}"
        )
    });
    (created, processing)
}

/// RULE, the domain half: every path that answers a `DomainStatus` carries `Created` and
/// `Processing`, in every state the domain passes through — so the poll a client makes after
/// a create reads a value on its first look and terminates on one.
#[tokio::test]
async fn every_domain_status_answered_carries_the_members_a_poll_keys_on() {
    let emulator = Emulator::new();
    let rows = rows();

    // Every row's domain is created FIRST, so the provisioning the clock owes them runs
    // alongside rather than one row after another.
    for row in &rows {
        let created = emulator.create(create_body(row)).await;
        assert_eq!(
            created.status, 200,
            "case {:?}: expected 200 from CreateDomain, got {} with {:?}",
            row.case, created.status, created.body
        );
        // The CREATE's own answer is a read path too: a client that waits on what the create
        // returned must find the members there.
        let status = created.body["DomainStatus"].clone();
        let (created_member, _) = polled_members(&status, row.case, "the CreateDomain answer");
        assert!(
            created_member,
            "case {:?}: expected the create to report the domain as created, got {status:?}",
            row.case
        );
    }

    for row in &rows {
        let case = row.case;

        // THE TRANSIENT STATE. The provisioning window is re-armed so the state a domain
        // being provisioned rests in is what the next reads see, whatever the host's pace.
        provisioning_in_flight(&emulator, row.domain);
        let read = emulator.describe(row.domain).await;
        let status = read.body["DomainStatus"].clone();
        assert_eq!(
            polled_members(&status, case, "DescribeDomain while the provisioning is in flight"),
            (true, true),
            "case {case:?}: expected a created domain with its provisioning in flight, got \
             {status:?}"
        );
        assert!(
            !publishes_an_address(&status),
            "case {case:?}: expected no address while the cluster is not up, got {status:?}"
        );

        let batch = describe_domains(&emulator, &[row.domain]).await;
        let batched = batched_status(&batch, row.domain, case);
        assert_eq!(
            polled_members(&batched, case, "DescribeDomains while the provisioning is in flight"),
            (true, true),
            "case {case:?}: expected the batch read to report what the single read does, got \
             {batched:?}"
        );
    }

    for row in &rows {
        let case = row.case;

        // THE SETTLED STATE, reached by polling the CONDITION through `DescribeDomain` reads
        // alone — the wait a client makes, with no other call to materialise it.
        poll_until(case, || async {
            let read = emulator.describe(row.domain).await;
            let status = read.body["DomainStatus"].clone();
            status["Created"].as_bool() == Some(true)
                && status["Processing"].as_bool() == Some(false)
                && publishes_an_address(&status)
        })
        .await;

        let read = emulator.describe(row.domain).await;
        let status = read.body["DomainStatus"].clone();
        assert_eq!(
            polled_members(&status, case, "DescribeDomain once the domain has settled"),
            (true, false),
            "case {case:?}: expected a created, idle domain, got {status:?}"
        );
        // And the endpoint member that goes with how the domain is reached: a VPC-access
        // domain publishes the per-sub-resource map, a domain outside a VPC the public host.
        assert_eq!(
            (
                status["Endpoints"].as_object().is_some(),
                status["Endpoint"].as_str().is_some(),
            ),
            (row.publishes_endpoints_map, !row.publishes_endpoints_map),
            "case {case:?}: expected the endpoint member this domain publishes, got {status:?}"
        );

        let batch = describe_domains(&emulator, &[row.domain]).await;
        let batched = batched_status(&batch, row.domain, case);
        assert_eq!(
            polled_members(&batched, case, "DescribeDomains once the domain has settled"),
            (true, false),
            "case {case:?}: expected the batch read to report the settled domain, got {batched:?}"
        );

        // THE TEAR-DOWN. The delete's own answer is the last report of the domain, and a
        // client reading it finds the same two members.
        let deleted = emulator.delete(row.domain).await;
        assert_eq!(
            deleted.status, 200,
            "case {case:?}: expected 200 from DeleteDomain, got {} with {:?}",
            deleted.status, deleted.body
        );
        let status = deleted.body["DomainStatus"].clone();
        let (created_member, _) = polled_members(&status, case, "the DeleteDomain answer");
        assert!(
            created_member,
            "case {case:?}: expected the delete to report the domain it took away as created, \
             got {status:?}"
        );
    }
}

/// The application creates the rule is asserted over: what each one carries differs, the
/// presence of the member a poll keys on does not.
fn application_rows() -> Vec<(&'static str, Value)> {
    vec![
        ("a create naming nothing but the name", json!({ "name": "polled-ui" })),
        (
            "a create carrying tags",
            json!({
                "name": "polled-tagged-ui",
                "tagList": [{ "Key": "team", "Value": "search" }],
            }),
        ),
        (
            "a create linking a data source",
            json!({
                "name": "polled-sourced-ui",
                "dataSources": [{
                    "dataSourceArn": "arn:aws:es:us-east-1:123456789012:domain/logs",
                }],
            }),
        ),
    ]
}

/// The `status` a listing reported for `id`.
fn listed_status(answer: &Answer, id: &str, case: &str) -> String {
    let rows = answer.body["ApplicationSummaries"]
        .as_array()
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected an ApplicationSummaries list, got {:?}",
                answer.body
            )
        })
        .clone();
    let row = rows
        .iter()
        .find(|row| row["id"].as_str() == Some(id))
        .unwrap_or_else(|| panic!("case {case:?}: expected the listing to report {id:?}, got {rows:?}"));
    string_member(row, "status", case)
}

/// RULE, the application half: every path that reports an application carries `status` from
/// `ApplicationStatus`, in every state the record passes through — so the poll a client makes
/// after a create reads a value on its first look.
#[tokio::test]
async fn every_application_reported_carries_its_status() {
    let emulator = Emulator::new();
    let mut created: Vec<(&str, String)> = Vec::new();

    for (case, body) in application_rows() {
        let answer = create_application(&emulator, body.clone()).await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: expected 200 from CreateApplication({body}), got {} with {:?}",
            answer.status, answer.body
        );
        let id = string_member(&answer.body, "id", case);

        // The FIRST read after the create — the first look a documented poll takes.
        let read = get_application(&emulator, &id).await;
        let status = string_member(&read.body, "status", case);
        assert!(
            APPLICATION_STATUS_VALUES.contains(&status.as_str()),
            "case {case:?}: expected one of the modelled {APPLICATION_STATUS_VALUES:?}, got \
             {status:?}"
        );
        assert_eq!(
            status, APPLICATION_STATUS_ACTIVE,
            "case {case:?}: expected the first read after the create to settle the poll, got \
             {status:?}"
        );

        // And the listing row for the same application reports that status too, so a client
        // that polls either path reads a value.
        let listed = list_applications(&emulator, "").await;
        assert_eq!(
            listed_status(&listed, &id, case),
            status,
            "case {case:?}: expected the listing row to report what the read reports, got {:?}",
            listed.body
        );
        created.push((case, id));
    }

    // THE TEAR-DOWN state: a delete leaves the record resting in its deleting status, and
    // both read paths still carry the member — a client polling through a delete is told
    // where the application is rather than nothing at all.
    for (case, id) in &created {
        let dropped = delete_application(&emulator, id).await;
        assert_eq!(
            dropped.status, 200,
            "case {case:?}: expected 200 from DeleteApplication, got {} with {:?}",
            dropped.status, dropped.body
        );
        let read = get_application(&emulator, id).await;
        let status = string_member(&read.body, "status", case);
        assert_eq!(
            status, APPLICATION_STATUS_DELETING,
            "case {case:?}: expected the read of a deleting application to report it so, got \
             {status:?}"
        );
        let listed = list_applications(&emulator, "").await;
        assert_eq!(
            listed_status(&listed, id, case),
            status,
            "case {case:?}: expected the listing row to report what the read reports, got {:?}",
            listed.body
        );
    }
}

/// The `PackageStatus` the WHOLE listing — `DescribePackages` narrowed by nothing, the other
/// path a client reads a package through — reports for `package_id`.
///
/// `None` where the listing does not carry the package at all, so a case can tell a package
/// the listing left out from one it reported without the member.
async fn listed_package_status(emulator: &Emulator, package_id: &str, case: &str) -> Option<String> {
    package_rows(&describe_packages(emulator, json!({})).await, case)
        .into_iter()
        .find(|details| details["PackageID"].as_str() == Some(package_id))
        .and_then(|details| details["PackageStatus"].as_str().map(str::to_string))
}

/// Assert that both read paths report `package_id` carrying a `PackageStatus` the model
/// declares, and answer the value the filtered read reported.
async fn package_polled_member(emulator: &Emulator, package_id: &str, case: &str) -> String {
    let described = described_status(emulator, package_id)
        .await
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected DescribePackages to carry a PackageStatus for \
                 {package_id}"
            )
        });
    assert!(
        PACKAGE_STATUS_VALUES.contains(&described.as_str()),
        "case {case:?}: expected one of the modelled {PACKAGE_STATUS_VALUES:?}, got {described:?}"
    );
    let listed = listed_package_status(emulator, package_id, case).await;
    assert_eq!(
        listed.as_deref(),
        Some(described.as_str()),
        "case {case:?}: expected the whole listing to report what the filtered read reports, got \
         {listed:?}"
    );
    described
}

/// RULE, the package half: every path that reports a package carries `PackageStatus` from the
/// modelled enum, in every state the record passes through, and the content an import started
/// comes to rest IN PLACE on `DescribePackages` reads alone — so the client wait the package
/// operations are gated behind terminates on a read.
#[tokio::test]
async fn every_package_reported_carries_the_status_a_poll_keys_on() {
    let emulator = Emulator::new();

    // The rows span the `PackageType` the content is held as: the window an import is owed is
    // a property of the import, not of what it carries.
    for package_type in PACKAGE_TYPES {
        let case = format!("a {package_type} package");
        let name = format!("polled-{}", package_type.to_lowercase().replace(['-', '_'], ""));
        let package_id = create_importing_package(&emulator, &name, package_type).await;

        // The FIRST read after the create — the first look a documented poll takes. Whatever
        // the import is owed at that instant, the member a client branches on is there.
        let first = package_polled_member(&emulator, &package_id, &case).await;
        assert!(
            [PACKAGE_STATUS_COPYING, PACKAGE_STATUS_AVAILABLE].contains(&first.as_str()),
            "case {case:?}: expected the first read to report the import in flight or in place, \
             got {first:?}"
        );

        // THE SETTLED STATE, reached by polling the CONDITION through `DescribePackages` reads
        // alone — the wait a client makes, with no call of its own to carry the copy.
        settled_package(&emulator, &package_id).await;
        for probe in 1..=2 {
            let settled = package_polled_member(&emulator, &package_id, &case).await;
            assert_eq!(
                settled, PACKAGE_STATUS_AVAILABLE,
                "case {case:?} (read {probe}): expected the content in place on every later \
                 read, got {settled:?}"
            );
        }

        // THE TRANSIENT STATE, held on the stored record so the reads below are about the
        // projection and not about how fast the host runs: a package whose content is not in
        // place is reported under that status on both paths rather than without the member.
        content_not_in_place(&emulator, &package_id);
        let copying = package_polled_member(&emulator, &package_id, &case).await;
        assert_eq!(
            copying, PACKAGE_STATUS_COPYING,
            "case {case:?}: expected the import in flight to be reported as such, got \
             {copying:?}"
        );
    }
}

