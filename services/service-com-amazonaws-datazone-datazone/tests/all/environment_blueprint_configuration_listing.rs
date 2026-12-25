// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for LISTING the environment blueprint configurations of one domain.
//!
//! Every case drives the service the way a client does — a real `restJson1` request through
//! the router — and uses only the response as evidence, so a handler answering from a
//! hardcoded value instead of from the store fails these tests.
//!
//! The rules under test, each asserted over a TABLE of inputs rather than one request:
//!
//! 1. The listing reports one entry per configuration `PutEnvironmentBlueprintConfiguration`
//!    has written in the domain addressed, each describing the configuration exactly as
//!    `GetEnvironmentBlueprintConfiguration` describes the same record; a blueprint nothing
//!    has configured is no entry, so a domain nothing has been configured in lists nothing.
//! 2. The entries are served in the order of the identifier of the blueprint each one
//!    configures, in `maxResults`-sized pages, and the `nextToken` a page carries resumes
//!    exactly after the entry it ended on — so the pages of ANY admitted size cover the
//!    whole listing once, in that one order, and only the last page carries no token.
//! 3. The listing follows the stored records: a configuration taken by a delete leaves the
//!    listing, one written again rejoins it, and a write in one domain is no entry of
//!    another domain's listing.
//! 4. A listing scoped to a domain this store does not serve is denied before anything else
//!    about the request is looked at, and a `nextToken` this service never issued is refused
//!    as a bad request.

use crate::harness::{Answer, Emulator};
use serde_json::{json, Value};
use service_com_amazonaws_datazone_datazone::state::{
    not_permitted_message, MALFORMED_PAGINATION_TOKEN_MESSAGE,
};

/// The operation whose denial wording the refusal cases expect.
const OPERATION: &str = "ListEnvironmentBlueprintConfigurations";

/// The `maxResults` range the model declares for this operation (`@range` min 1, max 50 on
/// `MaxResults`, smithy_query operation="ListEnvironmentBlueprintConfigurations").
const MAX_RESULTS_RANGE: std::ops::RangeInclusive<i64> = 1..=50;

/// A role ARN of this account, which is what `RoleArn`'s modelled pattern
/// `^arn:aws[^:]*:iam::\d{12}:role(/[a-zA-Z0-9+=,.@_-]+)*/[a-zA-Z0-9+=,.@_-]+$` admits
/// (smithy_query shape="RoleArn").
fn role(name: &str) -> String {
    ::engine::emulator_arn("iam", "", &format!("role/{name}"))
}

/// The path one blueprint's configuration is written to, read at and deleted from
/// (`/v2/domains/{domainIdentifier}/environment-blueprint-configurations
/// /{environmentBlueprintIdentifier}`, smithy_query
/// operation="PutEnvironmentBlueprintConfiguration").
fn configuration_path(domain: &str, blueprint: &str) -> String {
    format!("/v2/domains/{domain}/environment-blueprint-configurations/{blueprint}")
}

/// The path the configurations of a domain are LISTED at (`/v2/domains/{domainIdentifier}
/// /environment-blueprint-configurations`, smithy_query
/// operation="ListEnvironmentBlueprintConfigurations"), with `query` as its query string.
fn listing_path(domain: &str, query: &str) -> String {
    let base = format!("/v2/domains/{domain}/environment-blueprint-configurations");
    if query.is_empty() {
        base
    } else {
        format!("{base}?{query}")
    }
}

/// List the configurations of `domain`.
async fn list(dz: &Emulator, domain: &str, query: &str) -> Answer {
    dz.call("GET", &listing_path(domain, query), None).await
}

/// The blueprints a domain holds, as a name -> id map, discovered the way a client discovers
/// them: by listing them.
async fn blueprints(dz: &Emulator, domain: &str) -> std::collections::BTreeMap<String, String> {
    let listed = dz
        .call(
            "GET",
            &format!("/v2/domains/{domain}/environment-blueprints"),
            None,
        )
        .await;
    assert_eq!(
        listed.status, 200,
        "listing the blueprints of {domain:?}: expected 200, got {} {:?}",
        listed.status, listed.body
    );
    listed
        .body
        .get("items")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|item| {
            Some((
                item.get("name").and_then(Value::as_str)?.to_string(),
                item.get("id").and_then(Value::as_str)?.to_string(),
            ))
        })
        .collect()
}

/// Write a configuration for `blueprint` of `domain` the way a client does, naming `marker`
/// as its manage-access role and `regions` as the Regions it enables, so what a listing
/// reports can only have come from this write.
async fn configure(dz: &Emulator, domain: &str, blueprint: &str, marker: &str, regions: &[&str]) {
    let written = dz
        .call(
            "PUT",
            &configuration_path(domain, blueprint),
            Some(json!({
                "enabledRegions": regions,
                "manageAccessRoleArn": role(marker),
            })),
        )
        .await;
    assert_eq!(
        written.status, 200,
        "configuring blueprint {blueprint:?} of {domain:?}: expected 200, got {} {:?}",
        written.status, written.body
    );
}

/// The entries of one page, as sent.
fn items(answer: &Answer) -> Vec<Value> {
    answer
        .body
        .get("items")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_else(|| panic!("a served page carries its items, got {:?}", answer.body))
}

/// The blueprint each entry of a page configures, in the order the page served them.
fn listed_blueprint_ids(answer: &Answer) -> Vec<String> {
    items(answer)
        .iter()
        .map(|item| {
            item.get("environmentBlueprintId")
                .and_then(Value::as_str)
                .unwrap_or("<absent>")
                .to_string()
        })
        .collect()
}

/// Every entry of the listing of `domain`, read page by page with `page_size` entries at a
/// time (the member left out when it is `None`), asserting along the way that no page is
/// larger than was asked for and that only the last page carries no token.
async fn walk_pages(dz: &Emulator, domain: &str, page_size: Option<i64>, case: &str) -> Vec<Value> {
    let mut collected: Vec<Value> = Vec::new();
    let mut token: Option<String> = None;
    // A page is served per call, so the loop is bounded by the number of entries; the bound
    // below is far above the configurations one domain can hold and only stops a handler
    // that never stops paginating from hanging the test.
    for _ in 0..64 {
        let mut query: Vec<String> = Vec::new();
        if let Some(size) = page_size {
            query.push(format!("maxResults={size}"));
        }
        if let Some(resume) = &token {
            query.push(format!("nextToken={resume}"));
        }
        let page = list(dz, domain, &query.join("&")).await;
        assert_eq!(
            page.status, 200,
            "case {case:?}: expected 200 for a page, got {} {:?}",
            page.status, page.body
        );
        let served = items(&page);
        if let Some(size) = page_size {
            assert!(
                i64::try_from(served.len()).unwrap_or(i64::MAX) <= size,
                "case {case:?}: expected at most {size} entries in a page, got {}",
                served.len()
            );
        }
        collected.extend(served);
        match page.body.get("nextToken").and_then(Value::as_str) {
            Some(next) => token = Some(next.to_string()),
            None => return collected,
        }
    }
    panic!("case {case:?}: the listing never ran out of pages");
}

/// A domain holding a configuration for each of its blueprints, and the ids of those
/// blueprints in the order the stored map holds them (by the blueprint's own identifier).
async fn domain_with_every_blueprint_configured(dz: &Emulator, name: &str) -> (String, Vec<String>) {
    let domain = dz.available_domain(name).await;
    let held = blueprints(dz, &domain).await;
    assert!(
        held.len() >= 3,
        "the domain holds the blueprints Amazon DataZone manages, got {held:?}"
    );
    for (index, (blueprint_name, id)) in held.iter().enumerate() {
        configure(
            dz,
            &domain,
            id,
            &format!("ManageAccess-{blueprint_name}"),
            &["us-east-1", "us-west-2"][..=index.min(1)],
        )
        .await;
    }
    let mut ids: Vec<String> = held.values().cloned().collect();
    ids.sort();
    (domain, ids)
}

#[tokio::test]
async fn the_listing_reports_every_written_configuration_as_the_single_read_describes_it() {
    let dz = Emulator::new();
    let domain = dz.available_domain("blueprint-configuration-listing").await;

    // A domain nothing has been configured in lists nothing: the page is served and empty,
    // never a blueprint reported with defaults it was never configured with.
    let empty = list(&dz, &domain, "").await;
    assert_eq!(
        (empty.status, items(&empty).len()),
        (200, 0),
        "an unconfigured domain lists no configuration, got {} {:?}",
        empty.status,
        empty.body
    );
    assert!(
        empty.body.get("nextToken").is_none(),
        "an empty page resumes nothing, got {:?}",
        empty.body
    );

    let held = blueprints(&dz, &domain).await;
    // Configure the blueprints ONE at a time, so each step shows the listing growing by
    // exactly the configuration that was written and by nothing else.
    let mut configured: Vec<String> = Vec::new();
    for (name, id) in &held {
        configure(
            &dz,
            &domain,
            id,
            &format!("ManageAccess-{name}"),
            &["eu-west-1"],
        )
        .await;
        configured.push(id.clone());
        configured.sort();

        let listed = list(&dz, &domain, "").await;
        assert_eq!(
            listed.status, 200,
            "case {name:?}: expected 200, got {} {:?}",
            listed.status, listed.body
        );
        assert_eq!(
            listed_blueprint_ids(&listed),
            configured,
            "case {name:?}: expected exactly the configured blueprints, in blueprint-id order, \
             got {:?}",
            listed.body
        );
    }

    // Every entry describes the configuration exactly as the read of that one blueprint's
    // configuration describes it: both are rendered from the one stored record.
    for entry in items(&list(&dz, &domain, "").await) {
        let id = entry
            .get("environmentBlueprintId")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        let read = dz.call("GET", &configuration_path(&domain, &id), None).await;
        assert_eq!(
            read.status, 200,
            "case {id:?}: expected the listed configuration to be readable, got {} {:?}",
            read.status, read.body
        );
        assert_eq!(
            entry, read.body,
            "case {id:?}: expected the listed entry to describe the configuration as the read \
             does, got {entry:?} against {:?}",
            read.body
        );
    }
}

#[tokio::test]
async fn pages_of_any_admitted_size_cover_the_listing_once_in_one_order() {
    let dz = Emulator::new();
    let (domain, ids) =
        domain_with_every_blueprint_configured(&dz, "blueprint-configuration-paging").await;

    // Every page size the model admits that can divide this listing differently, each
    // published bound of the modelled range included: one entry at a time, a page smaller
    // than the listing, a page exactly its size, and pages larger than it.
    let sizes: Vec<(&str, Option<i64>)> = vec![
        ("no page size at all", None),
        (
            "the smallest page the model admits",
            Some(*MAX_RESULTS_RANGE.start()),
        ),
        ("a page smaller than the listing", Some(2)),
        (
            "a page exactly the size of the listing",
            Some(i64::try_from(ids.len()).expect("a small count")),
        ),
        (
            "the largest page the model admits",
            Some(*MAX_RESULTS_RANGE.end()),
        ),
    ];
    for (case, size) in sizes {
        let walked = walk_pages(&dz, &domain, size, case).await;
        let walked_ids: Vec<String> = walked
            .iter()
            .map(|item| {
                item.get("environmentBlueprintId")
                    .and_then(Value::as_str)
                    .unwrap_or("<absent>")
                    .to_string()
            })
            .collect();
        assert_eq!(
            walked_ids, ids,
            "case {case:?}: expected the pages to cover every configuration once in \
             blueprint-id order, got {walked_ids:?}"
        );
    }

    // One page past each published bound of the modelled range: the boundary validator
    // refuses it as a bad request before the listing is served at all.
    let outside: Vec<(&str, i64)> = vec![
        (
            "one page smaller than the model admits",
            MAX_RESULTS_RANGE.start() - 1,
        ),
        (
            "one page larger than the model admits",
            MAX_RESULTS_RANGE.end() + 1,
        ),
    ];
    for (case, size) in outside {
        let answer = list(&dz, &domain, &format!("maxResults={size}")).await;
        assert_eq!(
            (answer.status, answer.error_code.as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected the request to be refused, got {} {:?}",
            answer.status,
            answer.body
        );
    }
}

#[tokio::test]
async fn the_listing_follows_the_stored_records_of_its_own_domain() {
    let dz = Emulator::new();
    let (domain, ids) =
        domain_with_every_blueprint_configured(&dz, "blueprint-configuration-listing-state").await;
    let neighbour = dz
        .available_domain("blueprint-configuration-listing-neighbour")
        .await;

    // A write in one domain configures nothing in another, even where the two hold
    // blueprints of the same name: a configuration belongs to one blueprint of one domain.
    let other = list(&dz, &neighbour, "").await;
    assert_eq!(
        (other.status, items(&other).len()),
        (200, 0),
        "another domain lists none of this domain's configurations, got {} {:?}",
        other.status,
        other.body
    );

    // Taking a configuration takes it OUT of the listing, one entry at a time, and leaves
    // every other entry where it is.
    let mut left = ids.clone();
    for id in &ids {
        let deleted = dz
            .call("DELETE", &configuration_path(&domain, id), None)
            .await;
        assert_eq!(
            deleted.status, 204,
            "case {id:?}: expected the delete to be served, got {} {:?}",
            deleted.status, deleted.body
        );
        left.retain(|held| held != id);

        let listed = list(&dz, &domain, "").await;
        assert_eq!(
            listed_blueprint_ids(&listed),
            left,
            "case {id:?}: expected the deleted configuration to leave the listing, got {:?}",
            listed.body
        );
    }

    // A blueprint whose configuration was taken rejoins the listing when it is written
    // again: the delete removed the record, not the blueprint's ability to carry one.
    let rejoining = &ids[0];
    configure(&dz, &domain, rejoining, "ManageAccess-Rewritten", &["us-east-1"]).await;
    let listed = list(&dz, &domain, "").await;
    assert_eq!(
        listed_blueprint_ids(&listed),
        vec![rejoining.clone()],
        "expected a configuration written again to be listed, got {:?}",
        listed.body
    );
    assert_eq!(
        items(&listed)[0].get("manageAccessRoleArn").and_then(Value::as_str),
        Some(role("ManageAccess-Rewritten").as_str()),
        "expected the listed entry to report the latest write, got {:?}",
        listed.body
    );
}

#[tokio::test]
async fn a_listing_is_denied_outside_a_served_domain_and_refuses_a_token_it_never_issued() {
    let dz = Emulator::new();
    let (domain, _) =
        domain_with_every_blueprint_configured(&dz, "blueprint-configuration-listing-refusals")
            .await;

    // A token this service never issued satisfies `PaginationToken`'s modelled length, so it
    // reaches the handler and is refused there as a bad request.
    let tokens: Vec<(&str, &str)> = vec![
        ("a token this service never issued", "not-a-token-this-service-issued"),
        ("a token that is not even hexadecimal", "zzzz"),
        ("a token of one odd hexadecimal digit", "a"),
    ];
    for (case, token) in tokens {
        let answer = list(&dz, &domain, &format!("nextToken={token}")).await;
        assert_eq!(
            (answer.status, answer.error_code.as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected the token to be refused, got {} {:?}",
            answer.status,
            answer.body
        );
        assert_eq!(
            answer.s("message"),
            MALFORMED_PAGINATION_TOKEN_MESSAGE,
            "case {case:?}: expected the service's own wording, got {:?}",
            answer.body
        );
    }

    // An identifier this store serves no domain for is outside every scope the caller holds
    // a permission on, and the denial comes FIRST: a malformed token on such an identifier
    // is still answered with the denial rather than with a report about the request.
    let unserved: Vec<(&str, &str)> = vec![
        ("an identifier no domain is served for", ""),
        (
            "the same identifier with a token this service never issued",
            "nextToken=not-a-token-this-service-issued",
        ),
        ("the same identifier with a page size", "maxResults=1"),
    ];
    for (case, query) in unserved {
        let answer = list(&dz, "dzd-no-such-domain", query).await;
        assert_eq!(
            (answer.status, answer.error_code.as_str()),
            (403, "AccessDeniedException"),
            "case {case:?}: expected the listing to be denied, got {} {:?}",
            answer.status,
            answer.body
        );
        assert_eq!(
            answer.s("message"),
            not_permitted_message(OPERATION),
            "case {case:?}: expected the denial every domain-scoped operation answers, got {:?}",
            answer.body
        );
    }
}
