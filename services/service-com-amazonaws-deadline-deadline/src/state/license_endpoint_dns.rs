// SPDX-License-Identifier: CC0-1.0

//! Where a license endpoint is ANNOUNCED: the `dnsName` a read of one reports.
//!
//! `GetLicenseEndpointResponse$dnsName` is "the DNS name" of a license endpoint — the host a
//! licence client resolves and then DIALS to reach the licence plane of that endpoint. A
//! license endpoint is served through an INTERFACE VPC ENDPOINT, so the name Amazon Web
//! Services reports for one carries that endpoint's own labels: the VPC endpoint's id with a
//! per-name suffix, the id of the endpoint SERVICE it is served through, the Region, and the
//! zone the names of VPC endpoints sit in.
//!
//! Both halves of that are requirements here, and they pull in opposite directions until the
//! name is composed rather than copied:
//!
//! * the FORM is Amazon Web Services' — a reader that parses the name for the endpoint, the
//!   endpoint service or the Region finds all three where it looks for them;
//! * the ZONE is this emulator's own ([`addressing::announced_zone_of_authority`]), never one
//!   Amazon Web Services publishes its endpoints in ([`addressing::AWS_ENDPOINT_DNS_SUFFIXES`]):
//!   a name in such a zone resolves nowhere near this process or, worse, at genuine
//!   infrastructure, so a client handed one leaves the emulated environment carrying the
//!   credentials it holds. The zone this emulator is reached under answers for this process,
//!   and the loopback zone RFC 6761 reserves — which is what a process reached at an address
//!   literal announces in — is answered with the interface the core binds its listeners on,
//!   for that name and for every name under it.
//!
//! Which endpoint a name is about, and which Region it was asked about in, travel in the name
//! itself: the labels are derived from the endpoint's own id and from the Region the call was
//! signed for, so two reads of one endpoint in one Region report one name and two endpoints
//! never share one.

use ::service_common::data_plane_addressing as addressing;
use ::sha2::{Digest, Sha256};

/// The label Amazon Web Services puts on the names of VPC endpoints, ahead of the zone those
/// names sit in (`<endpoint>-<suffix>.<service>.<region>.vpce.amazonaws.com` on AWS).
const VPC_ENDPOINT_LABEL: &str = "vpce";

/// The prefix of an ENDPOINT SERVICE's id, which is the second label of such a name
/// (`vpce-svc-<hex>`).
const ENDPOINT_SERVICE_PREFIX: &str = "vpce-svc";

/// How many hexadecimal characters a VPC-endpoint id and an endpoint-service id carry
/// (`vpce-0123456789abcdef0`, `vpce-svc-0123456789abcdef0`).
const ENDPOINT_ID_HEX: usize = 17;

/// How many hexadecimal characters the per-name suffix of a VPC endpoint's DNS name carries
/// (the `-27529dbb` of `vpce-<id>-27529dbb`).
const NAME_SUFFIX_HEX: usize = 8;

/// The endpoint SERVICE a license endpoint is served through: one service per Region, which
/// every license endpoint of that Region is an interface endpoint OF — so the id derived for
/// it is shared by the endpoints of a Region and differs between Regions, as the real
/// service's own id does.
const LICENSE_ENDPOINT_SERVICE: &str = "license-endpoint-service";

/// The DNS name a read reports for the license endpoint `license_endpoint_id`, as asked about
/// in `region` of an emulator served at `served_base`.
///
/// The form Amazon Web Services reports for an interface VPC endpoint,
/// `vpce-<hex>-<suffix>.vpce-svc-<hex>.<region>.vpce.<zone>`, composed from this emulator's
/// own records: the endpoint's id decides the VPC-endpoint labels, the Region the call was
/// signed for is the Region label, and the zone is the one this emulator may announce a name
/// of its own in ([`announced_zone`]) rather than the zone Amazon Web Services publishes its
/// endpoints in.
///
/// Stable by construction: the labels are DERIVED from the endpoint's id and the Region and
/// are not drawn from anything per-call, so every read of one endpoint through its whole
/// lifecycle reports the same name, two endpoints never report the same one, and nothing a
/// request carries beyond the Region it is signed for moves the answer.
#[must_use]
pub fn license_endpoint_dns_name(
    served_base: &str,
    license_endpoint_id: &str,
    region: &str,
) -> String {
    let region_label = addressing::dns_label(region);
    format!(
        "{}-{}.{}.{region_label}.{VPC_ENDPOINT_LABEL}.{}",
        vpc_endpoint_id(license_endpoint_id),
        derived_hex(&["license-endpoint-dns-suffix", license_endpoint_id], NAME_SUFFIX_HEX),
        endpoint_service_id(&region_label),
        announced_zone(served_base)
    )
}

/// The id of the interface VPC endpoint the license endpoint `license_endpoint_id` is served
/// through: `vpce-` and [`ENDPOINT_ID_HEX`] hexadecimal characters derived from that endpoint's
/// own id, so the two are in one-to-one correspondence and neither is read off the other's text.
#[must_use]
pub fn vpc_endpoint_id(license_endpoint_id: &str) -> String {
    format!(
        "{VPC_ENDPOINT_LABEL}-{}",
        derived_hex(&["license-endpoint-vpc-endpoint", license_endpoint_id], ENDPOINT_ID_HEX)
    )
}

/// The id of the endpoint SERVICE the license endpoints of `region` are served through:
/// `vpce-svc-` and [`ENDPOINT_ID_HEX`] hexadecimal characters derived from the Region, so one
/// Region's endpoints name one service and two Regions name two.
#[must_use]
pub fn endpoint_service_id(region: &str) -> String {
    format!(
        "{ENDPOINT_SERVICE_PREFIX}-{}",
        derived_hex(&[LICENSE_ENDPOINT_SERVICE, region], ENDPOINT_ID_HEX)
    )
}

/// The DNS zone this emulator may announce a name of its OWN in, for a process served at
/// `served_base`.
///
/// Read through the tree's one reading of that question
/// ([`addressing::announced_zone_of_authority`], applied to the authority that base names):
/// the host's own name where it is a name, and the zone RFC 6761 reserves for the interface
/// the core binds its listeners on ([`addressing::LOOPBACK_ZONE`]) where the base names an
/// address literal, no endpoint at all, or a host Amazon Web Services publishes its own
/// endpoints at.
#[must_use]
pub fn announced_zone(served_base: &str) -> String {
    let served = addressing::served_endpoint_authority(served_base).unwrap_or_default();
    addressing::announced_zone_of_authority(&served)
}

/// `length` hexadecimal characters derived from `parts`, which is how an id this emulator
/// mints for a resource it does not otherwise store is held to one value per input: the same
/// parts always derive the same characters, and parts that differ anywhere derive others.
///
/// The leading part of each call is what SEPARATES one derivation from another, so the
/// endpoint id, the name suffix and the service id of one license endpoint are three different
/// values rather than three readings of one.
fn derived_hex(parts: &[&str], length: usize) -> String {
    let mut hasher = Sha256::new();
    for part in parts {
        hasher.update(part.as_bytes());
        hasher.update([0u8]);
    }
    hex::encode(hasher.finalize())
        .chars()
        .take(length)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The endpoint ids the rows are built from: the modelled `^le-[0-9a-f]{32}$` form.
    const ENDPOINTS: [&str; 2] = [
        "le-0123456789abcdef0123456789abcdef",
        "le-fedcba9876543210fedcba9876543210",
    ];

    /// Whether `name` is the form Amazon Web Services reports for an interface VPC endpoint:
    /// `vpce-<hex>-<suffix>.vpce-svc-<hex>.<region>.vpce.<zone>`, with the Region label asked
    /// for and a zone behind the `vpce` label.
    fn is_vpc_endpoint_dns_name(name: &str, region: &str) -> bool {
        let labels: Vec<&str> = name.split('.').collect();
        let [endpoint, service, region_label, vpce, zone @ ..] = labels.as_slice() else {
            return false;
        };
        let endpoint_id_and_suffix = endpoint
            .strip_prefix("vpce-")
            .and_then(|rest| rest.split_once('-'));
        let Some((endpoint_id, suffix)) = endpoint_id_and_suffix else {
            return false;
        };
        endpoint_id.len() == ENDPOINT_ID_HEX
            && endpoint_id.chars().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
            && !suffix.is_empty()
            && suffix.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
            && service
                .strip_prefix("vpce-svc-")
                .is_some_and(|hex| {
                    hex.len() == ENDPOINT_ID_HEX
                        && hex.chars().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
                })
            && *region_label == region
            && *vpce == VPC_ENDPOINT_LABEL
            && !zone.is_empty()
            && zone.iter().all(|label| !label.is_empty())
    }

    /// RULE: the announced name is the form Amazon Web Services reports for an interface VPC
    /// endpoint, in the Region the call was signed for and in a zone this emulator answers for
    /// — never a zone Amazon Web Services publishes its own endpoints in, and never an address
    /// no client can dial a name at.
    ///
    /// The rows span the forms a served base takes: a loopback literal with a port, a name with
    /// another port, a name with no port, a routable address, a wildcard address (which names
    /// no one interface), a bracketed IPv6 literal (which names no zone), the base of an
    /// emulator served on no port at all, and a base in a zone Amazon Web Services serves.
    #[test]
    fn the_dns_name_is_a_vpc_endpoint_name_in_a_zone_this_emulator_answers_for() {
        let loopback = addressing::LOOPBACK_ZONE;
        // (case, the base this emulator is served at, the zone it announces names in)
        let rows: &[(&str, &str, &str)] = &[
            ("a loopback literal", "https://127.0.0.1:9297", loopback),
            ("a name with a port", "https://localhost:39355", loopback),
            ("a name with no port", "https://emulator-host", "emulator-host"),
            (
                "a name an operator serves it under",
                "https://emulator.test:39355",
                "emulator.test",
            ),
            ("a routable address", "https://198.51.100.7:8443", loopback),
            ("a wildcard address", "https://0.0.0.0:9297", loopback),
            ("a bracketed IPv6 literal", "https://[::1]:8443", loopback),
            (
                "an emulator served on no port",
                ::smithy_server_runtime::UNSERVED_URL_BASE,
                loopback,
            ),
            (
                "a base in a zone Amazon Web Services serves",
                "https://deadline.us-west-2.amazonaws.com",
                loopback,
            ),
        ];

        for (case, base, zone) in rows {
            for region in ["us-west-2", "eu-west-1"] {
                for license_endpoint_id in ENDPOINTS {
                    let name = license_endpoint_dns_name(base, license_endpoint_id, region);
                    assert!(
                        is_vpc_endpoint_dns_name(&name, region),
                        "case {case:?}: expected a VPC endpoint DNS name in {region:?}, got \
                         {name:?}"
                    );
                    assert!(
                        name.ends_with(&format!(".{VPC_ENDPOINT_LABEL}.{zone}")),
                        "case {case:?}: expected a name in the zone {zone:?}, got {name:?}"
                    );
                    assert!(
                        addressing::is_announceable_host(&name),
                        "case {case:?}: {name:?} must be a host a client can resolve and dial"
                    );
                    assert!(
                        !addressing::addresses_an_aws_endpoint(&name),
                        "case {case:?}: {name:?} must name no endpoint of Amazon Web Services' \
                         own"
                    );
                    // The endpoint's own id is not readable out of the name: what the labels
                    // carry is the VPC endpoint the licence plane is served through.
                    assert!(
                        !name.contains(license_endpoint_id),
                        "case {case:?}: {name:?} must carry no license endpoint label \
                         ({license_endpoint_id:?})"
                    );
                }
            }
        }
    }

    /// RULE: one endpoint asked about in one Region reports one name, two endpoints report two,
    /// and two Regions name two endpoint services — the labels are derived from the endpoint
    /// and the Region and from nothing per-call.
    #[test]
    fn one_endpoint_in_one_region_announces_one_name() {
        let base = "https://127.0.0.1:9297";
        let first = license_endpoint_dns_name(base, ENDPOINTS[0], "us-west-2");
        let again = license_endpoint_dns_name(base, ENDPOINTS[0], "us-west-2");
        assert_eq!(
            first, again,
            "expected one name for one endpoint, got {first:?} then {again:?}"
        );

        let other_endpoint = license_endpoint_dns_name(base, ENDPOINTS[1], "us-west-2");
        assert_ne!(
            first, other_endpoint,
            "expected two endpoints to announce two names, got {first:?} twice"
        );

        let other_region = license_endpoint_dns_name(base, ENDPOINTS[0], "eu-west-1");
        assert_ne!(
            first, other_region,
            "expected the Region to travel in the name, got {first:?} twice"
        );
        assert_ne!(
            endpoint_service_id("us-west-2"),
            endpoint_service_id("eu-west-1"),
            "expected one endpoint service per Region, got {:?} twice",
            endpoint_service_id("us-west-2")
        );
        // Every endpoint of one Region is an interface endpoint of that Region's one service.
        assert!(
            first.contains(&endpoint_service_id("us-west-2"))
                && other_endpoint.contains(&endpoint_service_id("us-west-2")),
            "expected both endpoints of a Region to name its service, got {first:?} and \
             {other_endpoint:?}"
        );
    }
}
