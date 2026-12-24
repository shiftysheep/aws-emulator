// SPDX-License-Identifier: CC0-1.0

//! What a RECURSING resolver of this emulator answers about the names Amplify hosting hands a
//! client: the host composed from `App$defaultDomain` and a branch's `displayName`, and the
//! `<prefix> CNAME <target>` a custom-domain association reports.
//!
//! A client that is handed those names does not dial them — it RESOLVES them first, and it is a
//! resolver that answers it: the one a running function reads out of its resolver configuration,
//! and the one every in-process lookup of this emulator goes through. Both read the same two
//! seams, which is what this suite drives:
//!
//! * the register of the names a SERVICE publishes for its own resources
//!   (`service_common::published_resource_names`), where this service records one name per branch
//!   of each app;
//! * the authoritative DNS of the account's own public hosted zones
//!   (`service_common::authoritative_dns`), asked by FOLLOWING the delegation of the zone that
//!   covers the name — which is the step a recursing resolver takes for a name under somebody's
//!   zone.
//!
//! The rule under test, one level above the recorded case (one association with one `www`
//! prefix):
//!
//! > The DNS record a domain association reports for a subdomain is published into the public
//! > hosted zone of the account that covers the associated domain, so a resolver that recurses
//! > for `<prefix>.<domain>` is answered a `CNAME` to exactly the target the association
//! > reported, and that target — the host of the branch the subdomain is pointed at — resolves
//! > to the addresses this emulator serves that branch's site at. A name that zone carries
//! > nothing at is answered with no record and the zone apex's own `SOA`, so the absence is
//! > cacheable and tells a client the zone exists and the name does not.
//!
//! The table spans what the rule generalises over: the number of subdomains an association
//! configures (one, several), the prefixes they carry (a plain label, one carrying digits and
//! hyphens, and the APEX prefix, whose record stands at the wildcard label and answers for every
//! name beneath it), whether the queried prefix is one the association configured, and how deep
//! under the zone the associated domain itself lies.

use std::thread::sleep;

use serde_json::{json, Value};

use service_common::authoritative_dns::{AuthoritativeDnsPlane, Querier};
use service_common::published_resource_names::{
    PublishedNameAnswer, PublishedResourceNameRegister,
};

use crate::app_branch_lifecycle::{
    list_member, string_member, Emulator, Reply, POLL_INTERVAL, POLL_PASSES,
};
use crate::domain_association_certificate_lifecycle::create_public_zone;

/// The branch every row associates its subdomains with.
const BRANCH: &str = "main";

/// One row: a zone the account holds, a domain associated under it, the prefixes the
/// association configures, and prefixes it does NOT configure.
struct Row {
    /// What the row is, named in every assertion.
    case: &'static str,
    /// The apex of the public hosted zone the account creates.
    apex: &'static str,
    /// The `domainName` the association is created for, which lies under that apex.
    domain_name: &'static str,
    /// The `prefix` of each configured subdomain, in the order the request states them.
    prefixes: &'static [&'static str],
    /// Names under the domain the association configures nothing for, which the zone must
    /// answer as names that do not exist. Empty for a row whose APEX prefix publishes a
    /// wildcard, because a wildcard record answers for every name beneath it.
    unconfigured: &'static [&'static str],
    /// Names the WILDCARD a prefix-less subdomain publishes answers for, and empty for a row
    /// that configures no such subdomain.
    covered_by_the_wildcard: &'static [&'static str],
}

/// The rows: one subdomain and several, prefixes of every shape the model allows, the apex
/// prefix beside them, and a domain sitting at the zone apex as well as deep under it.
const ROWS: &[Row] = &[
    Row {
        case: "one subdomain at the zone apex",
        apex: "resolving-proof.net",
        domain_name: "resolving-proof.net",
        prefixes: &["www"],
        unconfigured: &["api", "staging"],
        covered_by_the_wildcard: &[],
    },
    Row {
        case: "several subdomains under a label of the zone",
        apex: "baseline-resolving.example.net",
        domain_name: "site.baseline-resolving.example.net",
        prefixes: &["www", "docs-v2", "9lives"],
        unconfigured: &["api", "two.labels"],
        covered_by_the_wildcard: &[],
    },
    Row {
        case: "a domain deep under the zone",
        apex: "deep-resolving.my-team.io",
        domain_name: "a.b.deep-resolving.my-team.io",
        prefixes: &["www"],
        unconfigured: &["api"],
        covered_by_the_wildcard: &[],
    },
    Row {
        case: "the apex prefix, whose record stands at the wildcard label",
        apex: "wildcard-resolving.net",
        domain_name: "wildcard-resolving.net",
        prefixes: &[""],
        unconfigured: &[],
        covered_by_the_wildcard: &["anything", "two.labels"],
    },
];

/// The `CreateDomainAssociation` request this row sends.
fn request(row: &Row) -> Value {
    json!({
        "domainName": row.domain_name,
        "subDomainSettings": row.prefixes
            .iter()
            .map(|prefix| json!({ "prefix": prefix, "branchName": BRANCH }))
            .collect::<Vec<Value>>(),
    })
}

/// `GetDomainAssociation` over the wire.
async fn get_domain(emulator: &Emulator, app_id: &str, domain_name: &str) -> Reply {
    emulator
        .call("GET", &format!("/apps/{app_id}/domains/{domain_name}"), None)
        .await
}

/// The association's record, polled until every subdomain it reports carries a record with a
/// target — which is what the status waiting on the caller's records reports.
///
/// The wait is for the CONDITION and not for a span: each pass looks again, and the pass count
/// is generous enough that only a record the service never publishes ends the loop.
///
/// `pub(crate)` so the sibling suite that follows the published target to the ADDRESSES it
/// resolves to reads the reported record the same way rather than writing a second poll loop.
pub(crate) async fn reported_subdomain_records(
    emulator: &Emulator,
    case: &str,
    app_id: &str,
    domain_name: &str,
) -> Vec<(String, String)> {
    for _pass in 0..POLL_PASSES {
        let read = get_domain(emulator, app_id, domain_name).await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: expected HTTP 200 from GetDomainAssociation, got {read:?}"
        );
        let record = read.member("domainAssociation");
        let reported: Vec<(String, String)> = list_member(&record, "subDomains")
            .iter()
            .map(|sub_domain| {
                let published = string_member(sub_domain, "dnsRecord");
                let fields: Vec<&str> = published.split_whitespace().collect();
                assert_eq!(
                    fields.len(),
                    3,
                    "case {case:?}: a subdomain's record is <owner> <type> <target>, got \
                     {published:?}"
                );
                assert_eq!(
                    fields[1], "CNAME",
                    "case {case:?}: a subdomain is served under a CNAME, got {published:?}"
                );
                (fields[0].to_string(), fields[2].to_string())
            })
            .collect();
        if reported
            .iter()
            .all(|(_owner, target)| !target.contains('<'))
        {
            return reported;
        }
        sleep(POLL_INTERVAL);
    }
    panic!("case {case:?}: the association never reported a record for every subdomain")
}

/// A DNS name in the one form two spellings of it compare in: lower case, no trailing root dot.
fn dns_name(name: &str) -> String {
    name.trim().trim_end_matches('.').to_ascii_lowercase()
}

/// Rule: the record an association reports for a subdomain is answered to a resolver that
/// recurses for it — the `CNAME` to exactly the reported target, whose own name then resolves to
/// the addresses this emulator serves that branch's site at — and a name the zone carries nothing
/// at is answered with no record and the zone apex's own `SOA`.
#[tokio::test]
async fn a_subdomains_record_is_answered_to_a_resolver_that_recurses_for_it() {
    for row in ROWS {
        let case = row.case;
        // A fresh store per row, so one row's zone or association cannot explain another's.
        let (emulator, engine) = Emulator::with_dns();
        create_public_zone(&emulator, case, row.apex).await;
        let plane = AuthoritativeDnsPlane::of(&*engine).expect("the engine vends the register");
        let register =
            PublishedResourceNameRegister::of(&*engine).expect("the engine vends the register");

        let app_id = emulator.app_id_of_new_app("resolving").await;
        let branch = emulator
            .create_branch(&app_id, &json!({ "branchName": BRANCH }))
            .await;
        assert_eq!(
            branch.status, 200,
            "case {case:?}: expected HTTP 200 from CreateBranch, got {branch:?}"
        );
        let created = emulator
            .call(
                "POST",
                &format!("/apps/{app_id}/domains"),
                Some(&request(row)),
            )
            .await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: expected HTTP 200 from CreateDomainAssociation, got {created:?}"
        );

        let reported = reported_subdomain_records(&emulator, case, &app_id, row.domain_name).await;
        assert_eq!(
            reported.len(),
            row.prefixes.len(),
            "case {case:?}: expected one record per configured prefix, got {reported:?}"
        );

        for ((owner, target), prefix) in reported.iter().zip(row.prefixes) {
            // The name a client asks about: the subdomain's own name under the associated
            // domain. A prefix-less subdomain's record stands at the WILDCARD label, which is
            // asked for by a name beneath it rather than by its own.
            let asked: Vec<String> = match prefix.is_empty() {
                true => row
                    .covered_by_the_wildcard
                    .iter()
                    .map(|label| format!("{label}.{}", row.domain_name))
                    .collect(),
                false => vec![format!("{prefix}.{}", row.domain_name)],
            };
            assert!(
                !asked.is_empty(),
                "case {case:?}: the row must name what the record at {owner:?} answers for"
            );
            for name in asked {
                let answered = plane
                    .zone_answer(&name, &Querier::nowhere())
                    .unwrap_or_else(|| {
                        panic!(
                            "case {case:?}: {name:?} lies under a public zone of the account, so \
                             a resolver that recurses for it must be answered"
                        )
                    });
                assert_eq!(
                    answered
                        .chain
                        .iter()
                        .map(|name| dns_name(name))
                        .collect::<Vec<String>>(),
                    vec![dns_name(target)],
                    "case {case:?}: {name:?} must be answered the reported target {target:?}, \
                     got {answered:?}"
                );

                // And the target itself resolves: the branch's host is a name this service
                // publishes, so the resolver that followed the chain ends at the addresses
                // this emulator serves that branch's site at.
                let stands_for = answered.chain.last().expect("the chain was asserted");
                let resolved = register.answer(stands_for);
                let addresses = match resolved {
                    Some(PublishedNameAnswer::Addresses(addresses)) => addresses,
                    other => panic!(
                        "case {case:?}: the target {stands_for:?} must resolve to this \
                         emulator's own addresses, got {other:?}"
                    ),
                };
                assert!(
                    !addresses.is_empty(),
                    "case {case:?}: {stands_for:?} must resolve to at least one address"
                );
            }
        }

        // A name the association configured nothing at does not exist — and the zone that
        // covers it says so, so the absence is cacheable.
        for label in row.unconfigured {
            let name = format!("{label}.{}", row.domain_name);
            let answered = plane
                .zone_answer(&name, &Querier::nowhere())
                .unwrap_or_else(|| {
                    panic!(
                        "case {case:?}: {name:?} lies under a public zone of the account, so the \
                         zone must answer for it"
                    )
                });
            assert!(
                answered.chain.is_empty() && answered.addresses.is_empty(),
                "case {case:?}: {name:?} is configured by nothing, so no record answers it, got \
                 {answered:?}"
            );
            let authority = answered.authority.clone().unwrap_or_else(|| {
                panic!(
                    "case {case:?}: the absence of {name:?} is stated by the zone's own SOA, got \
                     {answered:?}"
                )
            });
            assert_eq!(
                dns_name(&authority.zone),
                dns_name(row.apex),
                "case {case:?}: the authority is the zone apex's, got {authority:?}"
            );
            assert!(
                authority.ttl > 0 && authority.start_of_authority.split_whitespace().count() == 7,
                "case {case:?}: an SOA carries its seven fields and a cacheable TTL, got \
                 {authority:?}"
            );
        }

        // A name under no zone of the account at all is one this account's DNS says nothing
        // about, rather than one it establishes the absence of.
        let elsewhere = format!("www.not-a-zone-of.{}", row.domain_name.replace('.', "-"));
        assert_eq!(
            plane.zone_answer(&elsewhere, &Querier::nowhere()),
            None,
            "case {case:?}: {elsewhere:?} is under no zone of the account, so nothing answers \
             for it"
        );
    }
}
