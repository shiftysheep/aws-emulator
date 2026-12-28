// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for WHICH resource types `ListResourceTypes` publishes.
//!
//! The rule the rows below pin: **the catalog carries one entry per resource type that can
//! be put into a resource share** — every type an owning service publishes as shareable,
//! including a later VERSION of a type the catalog already carries and a FURTHER type of a
//! service family or a service the catalog already carries — so a client enumerating the
//! read finds each of them, each exactly once, and the same string is the one the paths
//! that take a resource type accept.
//!
//! The rows vary along what the rule generalises over:
//!
//! * WHY a type is a membership case: a later version of an already-published type, a
//!   further resource code of a service family already carried, a further type of a service
//!   already carried, and the only type its service publishes;
//! * WHICH service publishes it: six service codes, hyphenated and not;
//! * HOW the entries are reached: unfiltered, and paged one entry at a time, so a catalog
//!   short of an entry is also a catalog short of a page;
//! * WHAT the published string is then used for: a customer managed permission created for
//!   the type, and the resource-type filter of the two reads that take one.
//!
//! The rows' source is the shareable-resource-type reference data RAM publishes, which
//! this operation is the API for (`smithy_query(query="shape",
//! shape="ServiceNameAndResourceType")`: `resourceType`, `serviceName`,
//! `resourceRegionScope`); the model enumerates no shape of them. Most rows name a type
//! the issue behind this suite did not cite.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{json, Value};
use service_com_amazonaws_ram_amazonresourcesharing::state::{
    RESOURCE_REGION_SCOPE_REGIONAL, RESOURCE_TYPES,
};
use smithy_server_runtime::MultiServiceRouter;

// Every suite in this crate calls the service the one way: through `tests/all/harness.rs`.
use super::harness::*;

/// One row: a resource type the catalog must publish, and why its membership is a case of
/// the rule.
struct MembershipRow {
    case: &'static str,
    resource_type: &'static str,
    service_name: &'static str,
}

/// The membership cases, each a type RAM publishes as shareable.
const PUBLISHED_MEMBERSHIP: &[MembershipRow] = &[
    MembershipRow {
        case: "a later version of a policy type the catalog already carries",
        resource_type: "network-firewall:FirewallPolicyV2",
        service_name: "network-firewall",
    },
    MembershipRow {
        case: "a second later-version type, of another service",
        resource_type: "events:EventBusv2",
        service_name: "events",
    },
    MembershipRow {
        case: "a further rule-group code of a family the catalog already carries",
        resource_type: "network-firewall:IpsRulegroup",
        service_name: "network-firewall",
    },
    MembershipRow {
        case: "a sibling rule-group code of that same family",
        resource_type: "network-firewall:StatefulRulegroup",
        service_name: "network-firewall",
    },
    MembershipRow {
        case: "a further type of a service the catalog already carries",
        resource_type: "sagemaker:TrainingPlan",
        service_name: "sagemaker",
    },
    MembershipRow {
        case: "a sibling type of that same service",
        resource_type: "sagemaker:ModelCard",
        service_name: "sagemaker",
    },
    MembershipRow {
        case: "a type of a service whose codes are storage resources",
        resource_type: "odb:ExascaleDbStorageVault",
        service_name: "odb",
    },
    MembershipRow {
        case: "a type of a service that publishes one shareable type only",
        resource_type: "apiportal:Products",
        service_name: "apiportal",
    },
    MembershipRow {
        case: "a type published for an encryption key",
        resource_type: "kms:Key",
        service_name: "kms",
    },
    MembershipRow {
        case: "a type whose service code carries a hyphen",
        resource_type: "vpc-lattice:ServiceNetwork",
        service_name: "vpc-lattice",
    },
];

async fn list_resource_types(router: &MultiServiceRouter, body: &Value) -> (u16, Value) {
    call(router, "POST", "/listresourcetypes", Some(body)).await
}

async fn create_permission(router: &MultiServiceRouter, body: &Value) -> (u16, Value) {
    call(router, "POST", "/createpermission", Some(body)).await
}

async fn list_resources(router: &MultiServiceRouter, body: &Value) -> (u16, Value) {
    call(router, "POST", "/listresources", Some(body)).await
}

async fn list_permissions(router: &MultiServiceRouter, body: &Value) -> (u16, Value) {
    call(router, "POST", "/listpermissions", Some(body)).await
}

/// Every entry the read reports, and how many pages it took to report them.
async fn walk_catalog(
    router: &MultiServiceRouter,
    case: &str,
    max_results: Option<usize>,
) -> (Vec<Value>, usize) {
    let mut collected = Vec::new();
    let mut next_token: Option<String> = None;
    // One page per entry at worst, plus the last page that carries no token: a walk that
    // asks for more pages than that is not converging.
    let page_budget = RESOURCE_TYPES.len() + 2;
    for page in 1..=page_budget {
        let mut request = json!({});
        if let Some(size) = max_results {
            request["maxResults"] = json!(size);
        }
        if let Some(token) = &next_token {
            request["nextToken"] = json!(token);
        }
        let (status, body) = list_resource_types(router, &request).await;
        assert_eq!(
            status, 200,
            "case {case:?}: listing the catalog expected 200, got {status} with {body:?}"
        );
        let entries = body
            .get("resourceTypes")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_else(|| {
                panic!("case {case:?}: response carried no resourceTypes, got {body:?}")
            });
        collected.extend(entries);
        next_token = body
            .get("nextToken")
            .and_then(Value::as_str)
            .map(str::to_string);
        if next_token.is_none() {
            return (collected, page);
        }
    }
    panic!("case {case:?}: the catalog still reported a nextToken after {page_budget} pages");
}

/// A string member of a reported entry.
fn text(case: &str, entry: &Value, member: &str) -> String {
    entry
        .get(member)
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: expected a {member} member, got {entry:?}"))
        .to_string()
}

#[tokio::test]
async fn the_catalog_publishes_each_shareable_type_exactly_once() {
    let router = emulator();
    let case = "the whole catalog";
    let (reported, _) = walk_catalog(&router, case, None).await;
    let names: Vec<String> = reported
        .iter()
        .map(|entry| text(case, entry, "resourceType"))
        .collect();

    for row in PUBLISHED_MEMBERSHIP {
        let case = row.case;
        let published = names
            .iter()
            .filter(|name| name.as_str() == row.resource_type)
            .count();
        assert_eq!(
            published, 1,
            "case {case:?}: expected {:?} published exactly once, the read published it \
             {published} time(s) among its {} entries",
            row.resource_type,
            names.len()
        );
        let entry = reported
            .iter()
            .find(|entry| text(case, entry, "resourceType") == row.resource_type)
            .unwrap_or_else(|| panic!("case {case:?}: {:?} is published", row.resource_type));
        assert_eq!(
            text(case, entry, "serviceName"),
            row.service_name,
            "case {case:?}: expected the service the resources belong to, got {entry:?}"
        );
        assert_eq!(
            text(case, entry, "resourceRegionScope"),
            RESOURCE_REGION_SCOPE_REGIONAL,
            "case {case:?}: expected the Region scope published for {:?}, got {entry:?}",
            row.resource_type
        );
        assert_eq!(
            entry
                .get("restrictToServiceLinkedShares")
                .and_then(Value::as_bool),
            Some(false),
            "case {case:?}: expected the service-linked-share restriction published for \
             {:?}, got {entry:?}",
            row.resource_type
        );
    }

    // No entry is published twice, under either spelling of the same type: a catalog that
    // carried one type twice would report a type as two.
    let mut seen: BTreeSet<String> = BTreeSet::new();
    for name in &names {
        assert!(
            seen.insert(name.to_ascii_lowercase()),
            "case {case:?}: {name:?} is published more than once"
        );
    }
}

#[tokio::test]
async fn a_published_type_is_reported_the_same_however_the_catalog_is_paged() {
    let router = emulator();
    let (whole, pages) = walk_catalog(&router, "the whole catalog", None).await;
    assert_eq!(
        pages, 1,
        "case \"the whole catalog\": a read naming no page size reports the catalog in one \
         page, it took {pages}"
    );
    let by_name: BTreeMap<String, Value> = whole
        .iter()
        .map(|entry| (text("the whole catalog", entry, "resourceType"), entry.clone()))
        .collect();

    // A catalog short of an entry is short of a page too: one entry per page means one
    // page per entry, so the page count is what a client paging the catalog sees.
    for (case, size) in [
        ("one entry per page", 1usize),
        ("seven entries per page", 7),
        ("the whole catalog in one page", 500),
    ] {
        let (walked, pages) = walk_catalog(&router, case, Some(size)).await;
        assert_eq!(
            walked.len(),
            by_name.len(),
            "case {case:?}: expected every published entry, got {}",
            walked.len()
        );
        assert_eq!(
            pages,
            by_name.len().div_ceil(size),
            "case {case:?}: expected one page per {size} entries of the {} published, got \
             {pages}",
            by_name.len()
        );
        for row in PUBLISHED_MEMBERSHIP {
            let entry = walked
                .iter()
                .find(|entry| text(row.case, entry, "resourceType") == row.resource_type)
                .unwrap_or_else(|| {
                    panic!(
                        "case {:?}/{case}: the paged read must publish {:?}, it published {} \
                         entries",
                        row.case,
                        row.resource_type,
                        walked.len()
                    )
                });
            assert_eq!(
                Some(entry),
                by_name.get(row.resource_type),
                "case {:?}/{case}: expected the entry the unpaged read publishes for {:?}",
                row.case,
                row.resource_type
            );
        }
    }
}

#[tokio::test]
async fn a_published_type_is_accepted_wherever_the_catalog_governs() {
    let router = emulator();
    let (reported, _) = walk_catalog(&router, "the whole catalog", None).await;
    let published: BTreeSet<String> = reported
        .iter()
        .map(|entry| text("the whole catalog", entry, "resourceType"))
        .collect();

    for (index, row) in PUBLISHED_MEMBERSHIP.iter().enumerate() {
        let case = row.case;
        assert!(
            published.contains(row.resource_type),
            "case {case:?}: the read must publish {:?}, it published {} entries",
            row.resource_type,
            published.len()
        );

        // A client reads the string out of this catalog and hands it to `CreatePermission`,
        // which takes a display name "available in ListResourceTypes".
        let (status, created) = create_permission(
            &router,
            &json!({
                "name": format!("CatalogMember{index}"),
                "resourceType": row.resource_type,
                "policyTemplate": format!(
                    r#"{{"Effect":"ALLOW","Action":["{}:Get*"]}}"#,
                    row.service_name
                ),
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: a permission for the published type {:?} expected 200, got \
             {status} with {created:?}",
            row.resource_type
        );
        let permission = created
            .get("permission")
            .cloned()
            .unwrap_or_else(|| panic!("case {case:?}: create reported no permission"));
        assert_eq!(
            text(case, &permission, "resourceType"),
            row.resource_type,
            "case {case:?}: the permission records the type it was created for, got \
             {permission:?}"
        );

        // And to the resource-type filter of the reads that take one: a published type is
        // a type those reads can be narrowed to, whether or not anything of it is shared.
        let (status, resources) = list_resources(
            &router,
            &json!({"resourceOwner": "SELF", "resourceType": row.resource_type}),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: a resource listing narrowed to {:?} expected 200, got {status} \
             with {resources:?}",
            row.resource_type
        );
        let (status, permissions) =
            list_permissions(&router, &json!({"resourceType": row.resource_type})).await;
        assert_eq!(
            status, 200,
            "case {case:?}: a permission listing narrowed to {:?} expected 200, got {status} \
             with {permissions:?}",
            row.resource_type
        );
        let governed: Vec<String> = permissions
            .get("permissions")
            .and_then(Value::as_array)
            .unwrap_or_else(|| {
                panic!("case {case:?}: the listing carried no permissions, got {permissions:?}")
            })
            .iter()
            .map(|entry| text(case, entry, "resourceType"))
            .collect();
        assert!(
            governed.iter().all(|listed| listed == row.resource_type),
            "case {case:?}: expected only permissions governing {:?}, got {governed:?}",
            row.resource_type
        );
    }
}
