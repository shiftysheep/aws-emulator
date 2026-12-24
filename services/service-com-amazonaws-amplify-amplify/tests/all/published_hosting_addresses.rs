// SPDX-License-Identifier: CC0-1.0

//! The ADDRESS CLASS every hosting name this service publishes is answered with.
//!
//! A client that is handed `App$defaultDomain` or a `SubDomain$dnsRecord` does more than dial
//! what it composed: it RESOLVES the name and copies the answer into infrastructure of its own —
//! an address record in its own zone, a health check, an allow list, a certificate workflow, or
//! a plain check that the hosting edge is published at all. So the addresses a resolver of this
//! emulator answers such a name with are part of what this API reports.
//!
//! The rule under test, one level above the recorded cases (one `A` query for a branch's
//! default-domain host, and one for the target of a `www` subdomain's `CNAME`):
//!
//! > A hosting edge is reached from anywhere on the internet, so every address a name this
//! > service publishes for one resolves to is PUBLIC ADDRESS SPACE — globally routable unicast:
//! > an address the IANA Special-Purpose Address Registries mark as not globally reachable
//! > (loopback, private use, the shared address space, link-local, documentation, benchmarking,
//! > multicast, broadcast, reserved) is one no client out on the internet can route to, so a
//! > hosting name answered with one is indistinguishable from a name nothing publishes. The
//! > concrete octets are a per-environment value and are no part of the requirement.
//!
//! The CLASS itself is asked of the tree's one reading of that question
//! (`service_com_amazonaws_ec2_amazonec2::state::cidr_block_is_public`, which carries the
//! registry's blocks), the way the ECS and EventBridge suites that assert the public class of a
//! published address ask it — so nothing here carries a second copy of the registry.
//!
//! The table spans what the rule generalises over: every spelling of the endpoint a client is
//! configured with (the loopback address on two ports, the loopback name, a bracketed IPv6
//! literal, an address naming no port, and a host of AWS's own naming), two apps of one
//! emulator, and both names a client is handed — the host composed from the default domain and a
//! branch's label, and the target of the `CNAME` a custom-domain association hands out for a
//! configured prefix, followed through the account's own authoritative DNS as a recursing
//! resolver follows it.
//!
//! The harness (`Emulator`) is `app_branch_lifecycle`'s, the zone is
//! `domain_association_certificate_lifecycle`'s and the reported-record reader is
//! `custom_domain_names_resolve`'s — each reused rather than copied.

use std::net::IpAddr;
use std::sync::Arc;

use serde_json::json;

use service_common::authoritative_dns::{AuthoritativeDnsPlane, Querier};
use service_common::published_resource_names::{
    PublishedNameAnswer, PublishedResourceNameRegister,
};

use crate::app_branch_lifecycle::{string_member, Emulator};
use crate::domain_association_certificate_lifecycle::create_public_zone;

/// The branch every case deploys under, whose label is the default-domain prefix of its site.
const BRANCH: &str = "main";

/// Whether `address` is PUBLIC ADDRESS SPACE — space a registry allocates, which is the class a
/// hosting name is answered with — asked of the tree's one reading of that question over the one
/// address as its own block.
///
/// `service_com_amazonaws_ec2_amazonec2::state::cidr_block_is_public` carries the blocks the
/// IANA Special-Purpose Address Registries mark as not globally reachable, and is what the
/// sibling suites that assert the public class of a published address ask
/// (`…ecs…/tests/all/awsvpc_task_public_address_class.rs`, the EventBridge ECS-target suites),
/// so this suite pins the CLASS without writing a second copy of the registry.
pub(crate) fn is_globally_routable(address: IpAddr) -> bool {
    let prefix_length = match address {
        IpAddr::V4(_) => 32,
        IpAddr::V6(_) => 128,
    };
    service_com_amazonaws_ec2_amazonec2::state::cidr_block_is_public(&format!(
        "{address}/{prefix_length}"
    ))
}

/// The addresses a resolver of this emulator answers `name` with, read out of the register every
/// one of them asks (`service_common::published_resource_names`), with the whole class assertion
/// applied: a published hosting name resolves to at least one address, every one of them is
/// public address space, and no two of them are the same.
pub(crate) fn resolved_hosting_addresses(
    engine: &Arc<engine::InMemoryEngine>,
    case: &str,
    name: &str,
) -> Vec<IpAddr> {
    let answered = PublishedResourceNameRegister::of(&**engine)
        .expect("the engine vends the register")
        .answer(name);
    let addresses = match answered {
        Some(PublishedNameAnswer::Addresses(addresses)) => addresses,
        other => panic!(
            "case {case:?}: the published hosting name {name:?} must resolve to addresses, got \
             {other:?}"
        ),
    };
    assert!(
        !addresses.is_empty(),
        "case {case:?}: {name:?} must resolve to at least one address"
    );
    for (index, address) in addresses.iter().enumerate() {
        assert!(
            is_globally_routable(*address),
            "case {case:?}: {name:?} must resolve to public, globally routable addresses, got \
             the non-public {address:?} among {addresses:?}"
        );
        assert!(
            !addresses[index + 1..].contains(address),
            "case {case:?}: {name:?} must resolve to distinct addresses, got {address:?} twice \
             among {addresses:?}"
        );
    }
    addresses
}

/// Rule: the host a client composes from `App$defaultDomain` and a branch's `displayName`
/// resolves to public, globally routable addresses, whatever endpoint the app was created at.
#[tokio::test]
async fn a_branchs_default_domain_resolves_to_public_addresses() {
    // Every spelling of the endpoint a client of this emulator is configured with, plus a host
    // of AWS's own naming — the caller that resolves AWS's hostnames, answered the address this
    // process is served at.
    let endpoints = [
        ("the IPv4 loopback address with a port", "127.0.0.1:44285"),
        ("the same address on another port", "127.0.0.1:9297"),
        ("the loopback name", "localhost:9297"),
        ("a bracketed IPv6 loopback", "[::1]:38199"),
        ("the loopback address naming no port", "127.0.0.1"),
        (
            "a client that resolves AWS's own hosts",
            "amplify.us-east-1.amazonaws.com",
        ),
    ];
    for (case, endpoint) in endpoints {
        let (emulator, engine) = Emulator::with_state();
        let created = emulator
            .call_at(
                endpoint,
                "POST",
                "/apps",
                Some(&json!({ "name": format!("public-hosting-{case}") })),
            )
            .await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: expected HTTP 200 from CreateApp, got {created:?}"
        );
        let app = created.member("app");
        let app_id = string_member(&app, "appId");
        let default_domain = string_member(&app, "defaultDomain");
        let branched = emulator
            .call_at(
                endpoint,
                "POST",
                &format!("/apps/{app_id}/branches"),
                Some(&json!({ "branchName": BRANCH })),
            )
            .await;
        assert_eq!(
            branched.status, 200,
            "case {case:?}: expected HTTP 200 from CreateBranch, got {branched:?}"
        );
        let display_name = string_member(&branched.member("branch"), "displayName");

        // The name the client composes and asks a resolver about, in each spelling a resolver
        // may be handed it in.
        let composed = format!("{display_name}.{default_domain}");
        let addresses = resolved_hosting_addresses(&engine, case, &composed);
        for spelling in [format!("{composed}."), composed.to_ascii_uppercase()] {
            assert_eq!(
                resolved_hosting_addresses(&engine, case, &spelling),
                addresses,
                "case {case:?}: {spelling:?} is the same name and resolves the same"
            );
        }

        // A name under the app's own domain that names no branch of it is NOT answered with an
        // address at all, so nothing of the class above is published for a label nothing serves.
        let absent = format!("no-such-branch.{default_domain}");
        let answered = PublishedResourceNameRegister::of(&*engine)
            .expect("the engine vends the register")
            .answer(&absent);
        assert!(
            !matches!(answered, Some(PublishedNameAnswer::Addresses(_))),
            "case {case:?}: {absent:?} names no branch, so no address is published for it, got \
             {answered:?}"
        );
    }
}

/// Rule, read the other way: the addresses a hosting name resolves to are the hosting edge of
/// the APP that publishes the name, so two apps of one emulator publish two hosting edges — each
/// public, and each its own.
///
/// The two apps are created through two endpoint spellings of the same emulator, which is what
/// gives them two announced domains to publish under: the register answers each composed host
/// out of the record of the app whose domain it sits under.
#[tokio::test]
async fn two_apps_of_one_emulator_publish_hosting_edges_of_their_own() {
    let (emulator, engine) = Emulator::with_state();
    let mut published: Vec<(&str, Vec<IpAddr>)> = Vec::new();
    for (case, endpoint) in [
        ("the app created at the loopback address", "127.0.0.1:44285"),
        ("the app created at the loopback name", "localhost:9297"),
    ] {
        let created = emulator
            .call_at(
                endpoint,
                "POST",
                "/apps",
                Some(&json!({ "name": format!("public-hosting-{case}") })),
            )
            .await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: expected HTTP 200 from CreateApp, got {created:?}"
        );
        let app = created.member("app");
        let app_id = string_member(&app, "appId");
        let default_domain = string_member(&app, "defaultDomain");
        let branched = emulator
            .call_at(
                endpoint,
                "POST",
                &format!("/apps/{app_id}/branches"),
                Some(&json!({ "branchName": BRANCH })),
            )
            .await;
        assert_eq!(
            branched.status, 200,
            "case {case:?}: expected HTTP 200 from CreateBranch, got {branched:?}"
        );
        let display_name = string_member(&branched.member("branch"), "displayName");
        let composed = format!("{display_name}.{default_domain}");
        published.push((case, resolved_hosting_addresses(&engine, case, &composed)));
    }
    let [(first_case, first), (second_case, second)] = published.as_slice() else {
        panic!("both apps must have been created, got {published:?}");
    };
    assert_ne!(
        first, second,
        "case {first_case:?} against {second_case:?}: each app's hosting names resolve to that \
         app's own edge addresses"
    );
}

/// Rule, over the OTHER name a client is handed: the target of the `CNAME` a custom-domain
/// association publishes for a configured prefix resolves to globally routable unicast
/// addresses, followed as a recursing resolver follows it — through the account's own
/// authoritative DNS and then through the register the branch's host is published in.
#[tokio::test]
async fn a_subdomain_cname_target_resolves_to_public_addresses() {
    // The associated domains, which differ along how deep under the zone the domain lies and
    // which prefix the subdomain carries.
    let rows: &[(&str, &str, &str, &str)] = &[
        (
            "a prefix at the zone apex",
            "public-hosting-proof.net",
            "public-hosting-proof.net",
            "www",
        ),
        (
            "a prefix under a label of the zone",
            "public-hosting-deep.example.net",
            "site.public-hosting-deep.example.net",
            "docs-v2",
        ),
    ];
    for (case, apex, domain_name, prefix) in rows {
        let (emulator, engine) = Emulator::with_dns();
        create_public_zone(&emulator, case, apex).await;
        let plane = AuthoritativeDnsPlane::of(&*engine).expect("the engine vends the register");

        let app_id = emulator.app_id_of_new_app("public-hosting-domain").await;
        let branched = emulator
            .create_branch(&app_id, &json!({ "branchName": BRANCH }))
            .await;
        assert_eq!(
            branched.status, 200,
            "case {case:?}: expected HTTP 200 from CreateBranch, got {branched:?}"
        );
        let created = emulator
            .call(
                "POST",
                &format!("/apps/{app_id}/domains"),
                Some(&json!({
                    "domainName": domain_name,
                    "subDomainSettings": [{ "prefix": prefix, "branchName": BRANCH }],
                })),
            )
            .await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: expected HTTP 200 from CreateDomainAssociation, got {created:?}"
        );

        // The record the association reports, polled for the CONDITION that it carries a target
        // at all, then followed from the subdomain's own name as a resolver follows it.
        let reported =
            crate::custom_domain_names_resolve::reported_subdomain_records(
                &emulator,
                case,
                &app_id,
                domain_name,
            )
            .await;
        let (_owner, target) = reported
            .first()
            .unwrap_or_else(|| panic!("case {case:?}: the association must report one record"));
        let asked = format!("{prefix}.{domain_name}");
        let answered = plane
            .zone_answer(&asked, &Querier::nowhere())
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: {asked:?} lies under a public zone of the account, so a \
                     resolver that recurses for it must be answered"
                )
            });
        let stands_for = answered.chain.last().unwrap_or_else(|| {
            panic!("case {case:?}: {asked:?} must be answered the reported target, got {answered:?}")
        });
        assert_eq!(
            stands_for.trim_end_matches('.').to_ascii_lowercase(),
            target.trim_end_matches('.').to_ascii_lowercase(),
            "case {case:?}: the chain must start with the reported target {target:?}, got \
             {answered:?}"
        );
        // The end of the chain: the addresses the published target resolves to.
        resolved_hosting_addresses(&engine, case, stands_for);
    }
}
