// SPDX-License-Identifier: CC0-1.0

//! The NAME this service generates for a portal's website, and the zone it is written in.
//!
//! Split out of `state.rs` byte for byte, so the composer of that name and the fixed text it is
//! composed from live in one file; nothing about it changed in the move.

/// The parts of the host a portal's default domain name is GENERATED from, around the
/// portal's own id and the Region it lives in:
/// `p-{portal-id}.apigw-portal.{region}.{zone}`.
///
/// The labels around the id and the Region are CARRIED from the answers AWS gives for a
/// created portal — the prefix the id is written behind and the label that names the portal
/// endpoint — the same practice [`crate::state::PORTAL_DOMAIN_HOSTED_ZONES`] follows for the
/// zone those
/// domains are aliased through. The id and the Region are the portal's own, the ZONE is
/// [`PORTAL_DEFAULT_DOMAIN_ZONE`], and everything between them is this fixed text.
///
/// The name those parts compose is what the member publishes
/// ([`portal_default_domain_name`], which states the whole rule).
const PORTAL_DEFAULT_DOMAIN_ID_PREFIX: &str = "p-";
const PORTAL_DEFAULT_DOMAIN_LABEL: &str = "apigw-portal";

/// The DNS zone this emulator writes a generated portal domain in: the zone RFC 6761 reserves
/// for the LOOPBACK interface — the interface the core binds its listeners on — which is where
/// a resolver answers every name under it
/// (`service_common::data_plane_addressing::LOOPBACK_ZONE`), so a name written here leads back
/// to this process.
///
/// AWS generates these domains in a zone of its OWN
/// (`service_common::data_plane_addressing::AWS_ENDPOINT_DNS_SUFFIXES`, the same question
/// [`crate::state::EXECUTE_API_DNS_ZONE`] answers for an api's endpoint), and a name written
/// there resolves
/// nowhere near this process or, worse, at genuine AWS infrastructure — so no name of this
/// emulator's own may be written in it.
pub const PORTAL_DEFAULT_DOMAIN_ZONE: &str =
    ::service_common::data_plane_addressing::LOOPBACK_ZONE;

/// The name generated for a portal: `p-{portal-id}.apigw-portal.{region}.localhost`, the
/// parts of which are [`PORTAL_DEFAULT_DOMAIN_ID_PREFIX`], [`PORTAL_DEFAULT_DOMAIN_LABEL`] and
/// [`PORTAL_DEFAULT_DOMAIN_ZONE`], filled in with the portal's own id and the Region it
/// lives in.
///
/// It is the NAME API Gateway gives a portal's website — "this domain name is generated and
/// managed by API Gateway" — a portless, multi-label name whose labels name ONE portal and
/// nothing else, which a client resolves, writes into a `CNAME` or a Route 53 alias beside the
/// hosted zone the member next to it reports ([`crate::state::portal_domain_hosted_zone_id`]),
/// and presents
/// as a TLS `server_name`. This service ANSWERS for it: its portal plane claims it host-style
/// (`crate::service::portal`) and the create records it as an address this emulator answers at
/// (`::service_common::published_data_planes`, which is where Route 53 reads what an alias or a
/// `CNAME` pointed at the value resolves to), in a zone that resolves to the interface this
/// process is reached on.
///
/// What `EndpointConfigurationResponse$PortalDefaultDomainName` PUBLISHES, though, is the
/// ADDRESS that name stands for — the `host:port` of the socket the core opened for the portal
/// ([`crate::state::portal_transport`]), which the portal's URL-typed members carry too
/// ([`crate::state::portal_preview_url`]) — because what a client does with the member is reach the portal's
/// site at it, and no resolver on the machine this emulator runs on answers for a name composed
/// here, so a name published there would be a portal address nothing reaches. The name is
/// published only where this emulator could open no socket for the portal at all. That is the
/// reading every member of this tree publishing an endpoint shares
/// (`::service_common::regional_custom_domain_host::published_endpoint_address`, which
/// `DomainNameConfiguration$ApiGatewayDomainName` publishes through as well).
///
/// Both are settled ONCE, by the create, and stored on the record
/// ([`crate::state::Portal::site_base`], [`crate::state::Portal::generated_domain_name`]), so
/// every later reader of the
/// portal reports that one value and no later caller's endpoint moves it.
pub fn portal_default_domain_name(portal_id: &str, region: &str) -> String {
    format!(
        "{PORTAL_DEFAULT_DOMAIN_ID_PREFIX}{portal_id}.{PORTAL_DEFAULT_DOMAIN_LABEL}.\
         {region}.{PORTAL_DEFAULT_DOMAIN_ZONE}"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The window the member this name fills carries: `PortalDefaultDomainName` targets
    /// `__stringMin3Max256`, `@length` 3..256
    /// (`smithy_query(query="shape", shape="EndpointConfigurationResponse")`).
    const PUBLISHED_NAME_LENGTH: (usize, usize) = (3, 256);

    /// The fewest labels a name with a parent zone to ask for name servers carries here: the
    /// portal's own label, the label naming the portal endpoint, the Region and the zone.
    const PORTAL_NAME_LABELS: usize = 4;

    /// The FIXED text AWS writes around a portal's own id and Region in the name it generates
    /// for that portal's website, written out here rather than read from the composer, so a
    /// change to either constant fails a case instead of travelling into the expectation.
    const EXPECTED_ID_PREFIX: &str = "p-";
    const EXPECTED_ENDPOINT_LABEL: &str = "apigw-portal";

    /// The zone a name of this emulator's own is written in: the one RFC 6761 reserves for the
    /// loopback interface its listeners are bound on, read from the tree's own reading of that
    /// question rather than from the composer under test.
    const EXPECTED_ZONE: &str = ::service_common::data_plane_addressing::LOOPBACK_ZONE;

    /// The rows: a portal id as this state mints one, a shorter one, a long one whose label is
    /// still one a resolver admits, and ids that differ in one character only — each in a
    /// Region spanning the forms AWS writes them in (a digit among the labels, a long one, and
    /// a Region of another partition's naming).
    fn rows() -> Vec<(&'static str, &'static str, &'static str)> {
        vec![
            ("a minted portal id", "k4m2x9qp7b", "eu-central-1"),
            ("a short portal id", "a1", "us-east-1"),
            (
                "a long portal id, whose label a resolver still admits",
                "qp7b4m2x9k4m2x9qp7bk4m2x9qp7b4m2x9k4m2x9qp7b",
                "ap-southeast-4",
            ),
            (
                "an id differing in its last character",
                "k4m2x9qp7c",
                "eu-central-1",
            ),
            ("another partition's Region", "r3t8w0vz2y", "cn-north-1"),
        ]
    }

    /// RULE: the name this service GENERATES for a portal's website is a portless, multi-label
    /// DNS name whose parent zone can be asked for name servers, written in the zone that leads
    /// back to THIS process — never in a zone AWS publishes its own endpoints in, where a name
    /// resolves nowhere near this process or at genuine AWS infrastructure — and it fits the
    /// window of the member that publishes it.
    #[test]
    fn a_generated_portal_domain_is_a_portless_name_in_the_zone_that_leads_back_here() {
        for (case, portal_id, region) in rows() {
            let name = portal_default_domain_name(portal_id, region);

            let (min, max) = PUBLISHED_NAME_LENGTH;
            let length = name.chars().count();
            assert!(
                (min..=max).contains(&length),
                "case {case:?}: expected a name of {min}..{max} characters, got {length} in \
                 {name:?}"
            );
            assert!(
                !name.contains("://")
                    && !name.contains(':')
                    && !name.contains('/')
                    && !name.contains('@')
                    && !name.contains(' '),
                "case {case:?}: expected a name with no scheme, port, userinfo or path, got \
                 {name:?}"
            );
            assert!(
                ::service_common::data_plane_addressing::addressed_port(Some(&name)).is_none(),
                "case {case:?}: expected a name no port is part of, got {name:?}"
            );

            let labels: Vec<&str> = name.split('.').collect();
            assert!(
                labels.len() >= PORTAL_NAME_LABELS,
                "case {case:?}: expected at least {PORTAL_NAME_LABELS} labels, got \
                 {:?} in {name:?}",
                labels.len()
            );
            for label in &labels {
                assert!(
                    !label.is_empty()
                        && label.chars().count()
                            <= ::service_common::data_plane_addressing::MAX_DNS_LABEL_LENGTH,
                    "case {case:?}: expected every label to be one a resolver admits, got \
                     {label:?} in {name:?}"
                );
            }
            assert_eq!(
                labels.last().copied(),
                Some(EXPECTED_ZONE),
                "case {case:?}: expected the name written in the zone that leads back to this \
                 process, got {name:?}"
            );
            assert!(
                !::service_common::data_plane_addressing::addresses_an_aws_endpoint(&name),
                "case {case:?}: expected a name outside the zones AWS publishes its own \
                 endpoints in, got {name:?}"
            );
            assert!(
                labels.contains(&region),
                "case {case:?}: expected the portal's Region among the labels, got {name:?}"
            );
        }
    }

    /// RULE's other half: the labels in front of that zone name ONE portal — the name carries
    /// the portal's own id, so no two portals of a Region share a name and no two Regions share
    /// a portal's — and the composition is a function of those two alone, so every later reader
    /// of one portal composes the one name.
    #[test]
    fn a_generated_portal_domain_names_one_portal_and_nothing_else() {
        let mut seen: ::std::collections::BTreeMap<String, &str> =
            ::std::collections::BTreeMap::new();
        for (case, portal_id, region) in rows() {
            let name = portal_default_domain_name(portal_id, region);
            assert_eq!(
                name,
                format!(
                    "{EXPECTED_ID_PREFIX}{portal_id}.{EXPECTED_ENDPOINT_LABEL}.{region}.\
                     {EXPECTED_ZONE}"
                ),
                "case {case:?}: expected the portal's own id and Region written between the \
                 fixed labels, got {name:?}"
            );
            assert_eq!(
                portal_default_domain_name(portal_id, region),
                name,
                "case {case:?}: expected one portal to compose one name, got a second value"
            );
            if let Some(other) = seen.insert(name.clone(), case) {
                panic!(
                    "case {case:?}: expected a name of this portal's own, got the one {other:?} \
                     composed: {name:?}"
                );
            }
            // Another Region's portal of the same id is another portal, and another id's in
            // the same Region is too: neither composes this name.
            for (other_case, other_name) in [
                (
                    "the same id in another Region",
                    portal_default_domain_name(portal_id, "sa-east-1"),
                ),
                (
                    "another id in the same Region",
                    portal_default_domain_name(&format!("{portal_id}0"), region),
                ),
            ] {
                assert_ne!(
                    other_name, name,
                    "case {case:?}: expected {other_case} to compose another name, got {name:?}"
                );
            }
        }
    }
}
