// SPDX-License-Identifier: CC0-1.0

//! One portal, one published address: the default domain a portal publishes names THAT portal
//! and serves THAT portal's site alone.
//!
//! (The FORM of the member — the address this emulator serves the portal's site at, settled by
//! the create and reported by every reader — is
//! `portal_domain_name_is_the_served_address`'s subject, and the site a consumer fetches over a
//! real connection is `portal_published_address`'s. What is asserted HERE is what neither can
//! see: that an account holding several portals is handed a DIFFERENT address for each, and
//! that a request to one portal's published address is never answered with another's page,
//! including once one of them is deleted.)
//!
//! The rule, one level above the recorded cases that filed the issue (portals created one at a
//! time, each reading `endpointConfiguration.portalDefaultDomainName` out of its own create):
//!
//! > `EndpointConfigurationResponse$PortalDefaultDomainName` is "the portal default domain
//! > name. This domain name is generated and managed by API Gateway", typed
//! > `__stringMin3Max256`
//! > (`smithy_query(query="shape",shape="EndpointConfigurationResponse")`), and it is the one
//! > domain a consumer of the portal addresses its site by. The service mints it PER PORTAL, so
//! > no two portals of an account publish one value, and what that value answers is the portal
//! > it was minted for: the build of that portal's last settled publish, never another
//! > portal's, and nothing at all once `DeletePortal` has taken that portal away — while every
//! > other portal keeps serving its own.
//!
//! The rows span what the rule generalises over: how many portals the account holds (two,
//! three), which of them is published when the addresses are probed (one, all of them), and the
//! `EndpointConfigurationRequest` alternative each portal is created with (API Gateway's
//! default domain, and a domain the account brought with the certificate covering it).
//!
//! Nothing here is timed: a publish only STARTS the build the service then carries out, so every
//! wait is for the CONDITION the address answers, bounded only so a case that will never hold
//! cannot hang the suite.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::api_lifecycle::{as_str, call_at_host, emulator};
use crate::portal_data_plane::{
    fetch, fetch_path_until_served, refused, served, FORBIDDEN, FORBIDDEN_MESSAGE,
};
use crate::portal_lifecycle::{assert_announced_default_domain, portal_content};

/// The `Host` every control-plane call of this suite carries — the endpoint the client reached
/// this emulator at. It decides nothing about the addresses asserted here, which are the
/// portals' own ([`crate::portal_domain_name_is_the_served_address`] spans the endpoint).
const ENDPOINT_HOST: &str = "127.0.0.1:9297";

/// One row: the Region the calls are signed for, how many portals the account holds, how many
/// of them are published, and the endpoint configuration each is created with.
struct Row {
    case: &'static str,
    region: &'static str,
    portals: usize,
    /// How many of those portals are PUBLISHED before the addresses are probed; the rest hold
    /// nothing live.
    published: usize,
    endpoint_configuration: fn(&str) -> Value,
}

/// API Gateway's own generated domain: the alternative that brings nothing.
fn default_domain(_region: &str) -> Value {
    json!({ "none": {} })
}

/// A domain the account brought with the certificate it is served under: the other
/// alternative, whose two `AcmManaged` members are both required.
fn brought_domain(region: &str) -> Value {
    json!({
        "acmManaged": {
            "domainName": "developers.example.com",
            "certificateArn": format!(
                "arn:aws:acm:{region}:000000000000:certificate/\
                 11111111-2222-3333-4444-555555555555"
            )
        }
    })
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "two portals on API Gateway's default domain, one of them published",
            region: "us-west-2",
            portals: 2,
            published: 1,
            endpoint_configuration: default_domain,
        },
        Row {
            case: "three portals on domains the account brought, every one published",
            region: "eu-west-1",
            portals: 3,
            published: 3,
            endpoint_configuration: brought_domain,
        },
    ]
}

/// The `portalDefaultDomainName` a body reporting a portal carries.
fn published_address(case: &str, source: &str, body: &Value) -> String {
    let endpoint = body
        .get("endpointConfiguration")
        .cloned()
        .unwrap_or(Value::Null);
    let value = as_str(&endpoint, "portalDefaultDomainName");
    assert!(
        !value.is_empty(),
        "case {case:?}: {source} must report a portalDefaultDomainName, got {body}"
    );
    value
}

/// One portal of a row: its id, and the address it publishes.
struct Published {
    portal_id: String,
    address: String,
}

/// Create `row.portals` portals and answer each one's id and published address.
async fn portals_of_row(emulator: &MultiServiceRouter, row: &Row) -> Vec<Published> {
    let case = row.case;
    let mut held: Vec<Published> = Vec::with_capacity(row.portals);
    for index in 0..row.portals {
        let (status, created) = call_at_host(
            emulator,
            ENDPOINT_HOST,
            row.region,
            "POST",
            "/v2/portals",
            Some(json!({
                "authorization": { "none": {} },
                "endpointConfiguration": (row.endpoint_configuration)(row.region),
                "portalContent": portal_content(&format!("Portal Of Its Own {index}"))
            })),
        )
        .await;
        assert_eq!(
            status, 201,
            "case {case:?}: expected 201 from CreatePortal, got {status} {created}"
        );
        let portal_id = as_str(&created, "portalId");
        let address = published_address(case, "CreatePortal", &created);
        assert_announced_default_domain(&format!("{case}: portal {index}"), &address, &portal_id);
        assert!(
            !held.iter().any(|held| held.address == address),
            "case {case:?}: expected portal {portal_id} its own published address, got \
             {address:?} which {held:?} already publishes",
            held = held
                .iter()
                .map(|held| held.portal_id.as_str())
                .collect::<Vec<&str>>()
        );
        held.push(Published { portal_id, address });
    }
    held
}

/// Publish the portal `portal_id` and wait for its own address to serve its page: a publish
/// only STARTS the build, so the wait is for the CONDITION the address answers.
async fn publish(emulator: &MultiServiceRouter, row: &Row, portal: &Published) {
    let case = row.case;
    let (status, body) = call_at_host(
        emulator,
        ENDPOINT_HOST,
        row.region,
        "POST",
        &format!("/v2/portals/{}/publish", portal.portal_id),
        Some(json!({})),
    )
    .await;
    assert_eq!(
        status, 202,
        "case {case:?}: expected 202 from PublishPortal, got {status} {body}"
    );
    let page = fetch_path_until_served(emulator, case, &portal.address, "/").await;
    served(case, &page, &portal.portal_id);
}

/// RULE: each portal publishes its own address, and that address serves that portal's site and
/// no other portal's — before and after another portal of the account is deleted.
#[tokio::test]
async fn each_published_address_serves_only_its_own_portal() {
    for row in rows() {
        let case = row.case;
        let emulator = emulator();
        let portals = portals_of_row(&emulator, &row).await;
        for portal in portals.iter().take(row.published) {
            publish(&emulator, &row, portal).await;
        }

        // Every published address answers for the portal it was minted for: its own page where
        // that portal has a publication live, and the refusal a site with nothing live earns
        // where it has none.
        for (index, portal) in portals.iter().enumerate() {
            let page = fetch(&emulator, &portal.address, "/").await;
            let labelled = format!("{case}: portal {index} at {}", portal.address);
            match index < row.published {
                true => served(&labelled, &page, &portal.portal_id),
                false => refused(&labelled, &page, FORBIDDEN, FORBIDDEN_MESSAGE),
            }
        }

        // The first portal goes: its address serves nothing from the instant the delete is
        // accepted, while every other portal keeps serving its own.
        let (gone, rest) = portals
            .split_first()
            .expect("every row holds at least two portals");
        let (status, body) = call_at_host(
            &emulator,
            ENDPOINT_HOST,
            row.region,
            "DELETE",
            &format!("/v2/portals/{}", gone.portal_id),
            None,
        )
        .await;
        assert_eq!(
            status, 204,
            "case {case:?}: expected 204 from DeletePortal, got {status} {body}"
        );
        let page = fetch(&emulator, &gone.address, "/").await;
        assert_ne!(
            page.status,
            200,
            "case {case:?}: the deleted portal's address {} must serve nothing, got {}",
            gone.address,
            page.summary()
        );
        assert!(
            !page.text.contains("data-portal-id="),
            "case {case:?}: the deleted portal's address {} must serve no portal's page, got {}",
            gone.address,
            page.summary()
        );
        for (index, portal) in rest.iter().enumerate() {
            let page = fetch(&emulator, &portal.address, "/").await;
            let labelled = format!("{case}: portal {} after the delete", index + 1);
            match index + 1 < row.published {
                true => served(&labelled, &page, &portal.portal_id),
                false => refused(&labelled, &page, FORBIDDEN, FORBIDDEN_MESSAGE),
            }
        }
    }
}
