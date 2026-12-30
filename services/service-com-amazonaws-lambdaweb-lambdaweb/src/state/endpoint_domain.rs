// SPDX-License-Identifier: CC0-1.0

//! The DOMAIN NAME a web function endpoint is published under: the value every endpoint
//! reader reports as `domainName`, and the address that name stands for.
//!
//! RULE: `domainName` is "the domain name assigned to the endpoint" (source:
//! `smithy_query(query="shape", shape="DomainName,FunctionEndpointSummary")`, targeted by
//! `FunctionEndpointSummary$domainName`, `RegionalEndpoint$domainName` and the three
//! endpoint responses' own member), a `DomainName`: a string of 4 to 256 characters matching
//! `^([a-z0-9-]+\.)+[a-z]+$`. So the member carries a DNS HOST NAME — two or more
//! dot-separated lowercase labels ending in an all-alphabetic one — and it carries NO port,
//! no address literal and no path: a client reads it off the endpoint, resolves it and sends
//! its HTTP request there.
//!
//! Both halves of that hold at once here. The name is written in the FORM the service's own
//! zone gives an endpoint — `<id>.lambda-web.<region>.<zone>`, the id opaque and the
//! [`ENDPOINT_DNS_LABEL`] label naming the service — over the zone this emulator may announce
//! a name of its own in ([`announced_zone`]), which is the zone RFC 6761 reserves for the
//! loopback interface the core binds its listeners on unless an operator serves this emulator
//! under a name of their own. A name in the zone AWS publishes its OWN endpoints in is never
//! announced: it resolves nowhere near this process or, worse, at genuine Lambda
//! infrastructure, so a client handed one leaves the emulated environment carrying the
//! credentials it holds.
//!
//! And the name is one this emulator ANSWERS at, which is the half a `host:port` authority
//! bought by breaking the member's own form. A resolver answers a name in that zone with the
//! interface every listener of this emulator is opened on, and three readers of this emulator
//! serve the endpoint there:
//!
//! * the endpoint's OWN listener ([`super::endpoint_plane`]) admits the published name as the
//!   host a request is addressed by, so a client that dials that listener under this name is
//!   served the endpoint;
//! * the engine-wide registers of what answers where carry the name beside that listener's
//!   `host:port` (`service_common::published_data_planes` and
//!   `service_common::dialable_data_planes`), so a client INSIDE this emulator — a running
//!   function's code, a distribution fronting this endpoint — that dials the published name
//!   reaches this endpoint's own handler, and a service handed the name resolves the endpoint
//!   off it;
//! * this emulator's own front door answers it ([`crate::service`]): a request whose host is a
//!   published endpoint name is served by that endpoint whatever port of this emulator it
//!   arrived on.
//!
//! The PORT is therefore carried outside the member, which is where the member's form leaves
//! it: the default port of the scheme for a client that dials the name as it stands, and the
//! address of this emulator's own endpoint for one that dials the front door.

use ::sha2::{Digest as _, Sha256};

use ::service_common::data_plane_addressing::{
    addressed_port, announced_zone_of_authority, dns_label, host_only,
    names_the_loopback_interface, served_endpoint_authority, LOOPBACK_ZONE,
};

/// The label a web function endpoint's published name carries ahead of its Region and zone —
/// the one part of the form that is neither the endpoint's nor the emulator's.
///
/// The service's own name as a host label wears it, which is the spelling the register of what
/// answers where names this kind of plane by
/// (`service_common::published_data_planes::LAMBDA_WEB_ENDPOINT_PLANE`), so the name a client
/// is handed and the record behind it cannot drift.
pub const ENDPOINT_DNS_LABEL: &str = "lambda-web";

/// How many hexadecimal characters the opaque id label of a published endpoint name carries.
const ENDPOINT_HOST_ID_HEX: usize = 32;

/// The shortest a `DomainName` may be and the longest it may be: `@length(min: 4, max: 256)`
/// (source: `smithy_query(query="shape", shape="DomainName")`).
const DOMAIN_NAME_LENGTH: std::ops::RangeInclusive<usize> = 4..=256;

/// The DNS ZONE this emulator may announce a name of its own in, for the emulator serving
/// `ctx` — the zone a published endpoint name is written over
/// ([`endpoint_domain_name`]).
///
/// The workspace's one reading of that question
/// (`service_common::data_plane_addressing::announced_zone_of_authority`), applied to the
/// address this emulator is SERVED at (`OperationContext::endpoint`, "the base URL a later
/// request addresses"): the loopback zone — which a resolver answers with the interface the
/// core binds its listeners on — for an emulator served at an address, the served name itself
/// for one an operator serves under a name of their own, and never a zone AWS publishes its
/// own endpoints in.
///
/// Read off the SERVED base and not off the host a request STATED, because the zone a name of
/// this emulator's own sits in is the operator's: a caller-written host would otherwise put
/// the name this service publishes in a zone that caller chose, and a client that resolved it
/// would leave this emulator for whatever answers there.
#[must_use]
pub fn announced_zone(ctx: &::smithy_server_runtime::OperationContext<'_>) -> String {
    match served_endpoint_authority(ctx.endpoint().as_str()) {
        Some(authority) => announced_zone_of_authority(&authority),
        None => LOOPBACK_ZONE.to_string(),
    }
}

/// The name the endpoint whose ARN is `endpoint_arn` is PUBLISHED under, in `region` and over
/// the zone `zone` this emulator may announce a name of its own in ([`announced_zone`]).
///
/// `<id>.lambda-web.<region>.<zone>`: the form Lambda's own zone gives a web function endpoint
/// (`<id>.lambda-web.<region>.on.aws`) with this emulator's announced zone standing where that
/// service's own stands. What is FIXED is the [`ENDPOINT_DNS_LABEL`] label and the dots; what
/// is VARIABLE is the id, the Region the endpoint belongs to and the zone.
///
/// The id is DERIVED from the endpoint's own ARN ([`endpoint_host_id`]), so the name is the
/// endpoint's identity written as a host: two endpoints never publish one name, every reader
/// of one endpoint reports the same name, and nothing of the request or of the run it was
/// created in enters it.
///
/// Each part is written as ONE DNS label (`service_common::data_plane_addressing::dns_label`),
/// so a Region a credential scope spelled with a host or path delimiter cannot make the
/// published name address an authority the caller chose. A composition longer than a
/// `DomainName` may be — which only an emulator served under a very long name of its own could
/// reach — is written over the loopback zone instead, the zone every listener of this emulator
/// is bound on anyway, so the published value is a `DomainName` by construction.
#[must_use]
pub fn endpoint_domain_name(endpoint_arn: &str, region: &str, zone: &str) -> String {
    let composed = |zone: &str| {
        format!(
            "{}.{ENDPOINT_DNS_LABEL}.{}.{}",
            endpoint_host_id(endpoint_arn),
            dns_label(region),
            zone.trim_matches('.').to_ascii_lowercase()
        )
    };
    let name = composed(zone);
    match DOMAIN_NAME_LENGTH.contains(&name.len()) {
        true => name,
        false => composed(LOOPBACK_ZONE),
    }
}

/// The opaque id label a published endpoint name carries: [`ENDPOINT_HOST_ID_HEX`] lowercase
/// hexadecimal characters, the form Lambda's own endpoint hosts carry.
///
/// Derived from the endpoint's ARN with the maintained `sha2` crate's SHA-256 — the digest
/// this crate already derives a stable value from a string with ([`super::stable_digest`]) —
/// so the label is determined by the endpoint's identity and by nothing else. Truncated, it is
/// an OPAQUE value rather than an unguessable one, so nothing may authenticate on it.
fn endpoint_host_id(endpoint_arn: &str) -> String {
    let digest = Sha256::digest(endpoint_arn.as_bytes());
    digest
        .iter()
        .take(ENDPOINT_HOST_ID_HEX / 2)
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// Whether `value` is a value of the modelled `DomainName`: 4 to 256 characters matching
/// `^([a-z0-9-]+\.)+[a-z]+$` — two or more dot-separated labels of lowercase letters, digits
/// and hyphens, the last of them all-alphabetic (source:
/// `smithy_query(query="shape", shape="DomainName")`).
///
/// The constraint the published name is held to, read here rather than left to the boundary:
/// the member is an OUTPUT, so nothing on the way to the client checks it, and a value that
/// breaks it is one an SDK enforcing the model rejects or fails to deserialize.
#[must_use]
pub fn matches_the_modelled_domain_name(value: &str) -> bool {
    if !DOMAIN_NAME_LENGTH.contains(&value.len()) {
        return false;
    }
    let Some((leading, last)) = value.rsplit_once('.') else {
        return false;
    };
    let is_label = |label: &str| {
        !label.is_empty()
            && label.chars().all(|character| {
                character.is_ascii_lowercase() || character.is_ascii_digit() || character == '-'
            })
    };
    let all_alphabetic = !last.is_empty() && last.chars().all(|c| c.is_ascii_lowercase());
    all_alphabetic && leading.split('.').all(is_label)
}

/// Whether `value` is a name this service PUBLISHES a web function endpoint under: a value of
/// the modelled `DomainName` ([`matches_the_modelled_domain_name`]) carrying this service's
/// own label ([`ENDPOINT_DNS_LABEL`]), in a zone this emulator may announce a name of its own
/// in rather than one AWS publishes its endpoints in.
///
/// The predicate a published `domainName` is held to — the half of the rule that can be
/// decided from the value alone. The zone is any zone but AWS's own
/// (`service_common::data_plane_addressing::addresses_an_aws_endpoint`), because which zone
/// this emulator announces in is the OPERATOR's ([`announced_zone`]): the loopback zone a
/// resolver answers with the interface the core binds its listeners on, or the name an
/// operator serves this emulator under.
#[must_use]
pub fn is_a_published_endpoint_domain(value: &str) -> bool {
    if !matches_the_modelled_domain_name(value) {
        return false;
    }
    let names_this_service = value.split('.').any(|label| label == ENDPOINT_DNS_LABEL);
    names_this_service
        && !::service_common::data_plane_addressing::addresses_an_aws_endpoint(value)
}

/// Whether `value` is an address this emulator SERVES an endpoint at: a `host:port` whose host
/// names an interface the core binds its listeners on and whose port is a port a client dials.
///
/// The predicate the address kept BESIDE the published name is held to
/// ([`super::Endpoint::published_authority`], the core's own reading of the listener opened
/// for the endpoint): that value is a `host:port`, which is what a client dials the endpoint's
/// own socket by. The host is read through the tree's one reading of which hosts name the
/// interface the core binds on
/// (`service_common::data_plane_addressing::names_the_loopback_interface`).
#[must_use]
pub fn is_a_served_endpoint_address(value: &str) -> bool {
    let Some(port) = addressed_port(Some(value)) else {
        return false;
    };
    if !(1..=i32::from(u16::MAX)).contains(&port) {
        return false;
    }
    let host = host_only(value);
    !host.is_empty() && names_the_loopback_interface(host)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the value a web function endpoint publishes as its `domainName` is a value of the
    /// modelled `DomainName` — 4 to 256 characters of dot-separated lowercase labels ending in
    /// an all-alphabetic one, with no port and no address literal — so an authority carrying a
    /// port, an address literal, a single label or a character no label admits is not one.
    ///
    /// The rows span what the reading generalises over: the address forms a core listener is
    /// published at (an IPv4 literal, a bracketed IPv6 one, the loopback name, a name under
    /// the loopback zone), with and without a port; the case a name is written in; the name
    /// forms AWS and this emulator publish; and the length bounds with one value past each of
    /// them.
    #[test]
    fn a_published_domain_name_is_a_value_of_the_modelled_shape() {
        let shortest = "a.bc";
        let longest = format!("{}.localhost", "a".repeat(256 - "a.localhost".len() + 1));
        let past_the_longest = format!("{longest}x");
        // (case, the value, whether it is a value of the modelled `DomainName`)
        let rows: &[(&str, &str, bool)] = &[
            ("a name this service publishes", "3f2ab1.lambda-web.us-west-2.localhost", true),
            ("the public name AWS assigns", "30a3d3b458495b83c7b222404a451600.lambda-web.us-west-2.on.aws", true),
            ("a name under the loopback zone", "ep.orders.us-west-2.lambda.localhost", true),
            ("the shortest admissible name", shortest, true),
            ("the longest admissible name", longest.as_str(), true),
            ("one character past the longest", past_the_longest.as_str(), false),
            ("one label short of a name", "localhost", false),
            ("a name carrying a port", "ep.orders.us-west-2.lambda.localhost:8443", false),
            ("a loopback listener", "127.0.0.1:38001", false),
            ("a bracketed IPv6 listener", "[::1]:40127", false),
            ("an IPv4 literal with no port", "127.0.0.1", false),
            ("a name in upper case", "EP.LAMBDA-WEB.US-WEST-2.LOCALHOST", false),
            ("a name with an empty label", "ep..lambda-web.localhost", false),
            ("a name ending in a digit label", "ep.lambda-web.us-west-2", false),
            ("a trailing root dot", "ep.lambda-web.localhost.", false),
            ("nothing at all", "", false),
        ];
        for (case, value, modelled) in rows {
            let decided = matches_the_modelled_domain_name(value);
            assert_eq!(
                decided, *modelled,
                "case {case:?}: expected {value:?} to be a value of the modelled DomainName \
                 {modelled}, got {decided}"
            );
        }
    }

    /// RULE: the name composed for an endpoint is `<id>.lambda-web.<region>.<zone>` — a value
    /// of the modelled `DomainName` whatever Region and zone it is written over, one name per
    /// endpoint, and the same name every time that endpoint's name is composed.
    ///
    /// The rows span what the composition generalises over: the zone an emulator announces
    /// names in (the loopback zone, a name of the operator's own), a Region label and a Region
    /// spelled with a delimiter no label admits, and a zone far longer than the member admits.
    #[test]
    fn a_composed_endpoint_name_is_the_published_form() {
        let function_arn = "arn:aws:lambda:us-west-2:123456789012:web-function/orders";
        let endpoint_arn = format!("{function_arn}/endpoint/site");
        let other_endpoint = format!("{function_arn}/endpoint/other");
        // (case, the zone, the region)
        let rows: &[(&str, &str, &str)] = &[
            ("the loopback zone", "localhost", "us-west-2"),
            ("a zone of the operator's own", "emulator.internal", "us-west-2"),
            ("another Region", "localhost", "eu-central-1"),
            ("a Region carrying a delimiter", "localhost", "us-west-2/evil:9999"),
            ("a zone longer than the member admits", &"z".repeat(300), "us-west-2"),
        ];
        for (case, zone, region) in rows {
            let name = endpoint_domain_name(&endpoint_arn, region, zone);
            assert!(
                matches_the_modelled_domain_name(&name),
                "case {case:?}: expected a value of the modelled DomainName, got {name:?}"
            );
            assert!(
                is_a_published_endpoint_domain(&name),
                "case {case:?}: expected a name this service publishes, got {name:?}"
            );
            assert_eq!(
                name,
                endpoint_domain_name(&endpoint_arn, region, zone),
                "case {case:?}: expected one endpoint to compose one name, got {name:?}"
            );
            assert_ne!(
                name,
                endpoint_domain_name(&other_endpoint, region, zone),
                "case {case:?}: expected two endpoints to publish two names, got {name:?}"
            );
            let labels: Vec<&str> = name.split('.').collect();
            assert_eq!(
                labels.get(1).copied(),
                Some(ENDPOINT_DNS_LABEL),
                "case {case:?}: expected the service's own label behind the id, got {name:?}"
            );
            assert_eq!(
                labels.first().map(|id| id.len()),
                Some(ENDPOINT_HOST_ID_HEX),
                "case {case:?}: expected an opaque id of {ENDPOINT_HOST_ID_HEX} characters, got \
                 {name:?}"
            );
        }
    }

    /// RULE: the address kept beside the published name is one this emulator answers at — a
    /// host naming the interface the core binds on, and the port of the endpoint's own
    /// listener — so a value naming any other host, or no port at all, is not one.
    ///
    /// The rows span what the reading generalises over: the address forms a core listener is
    /// published at (an IPv4 literal, a bracketed IPv6 one, the loopback name, a name under the
    /// loopback zone), the case a host is written in, a host of AWS's own, a public name of the
    /// shape AWS assigns, a host naming no interface of this machine, an address carrying no
    /// port, and the port bounds with one value past each of them.
    #[test]
    fn a_published_endpoint_address_is_one_this_emulator_answers_at() {
        // (case, the value, whether this emulator serves an endpoint at it)
        let rows: &[(&str, &str, bool)] = &[
            ("a loopback listener", "127.0.0.1:38001", true),
            ("another loopback address", "127.0.0.2:38001", true),
            ("a bracketed IPv6 listener", "[::1]:40127", true),
            ("the loopback name with a port", "localhost:8443", true),
            ("a name under the loopback zone", "ep.orders.us-west-2.lambda.localhost:8443", true),
            ("the loopback name in another case", "LOCALHOST:8443", true),
            ("the highest port", "127.0.0.1:65535", true),
            ("the lowest port", "127.0.0.1:1", true),
            ("a port past the highest", "127.0.0.1:65536", false),
            ("no port at all", "127.0.0.1", false),
            ("a dotted name carrying no port", "ep.orders.us-west-2.lambda.localhost", false),
            ("the public name AWS assigns", "30a3d3b458495b83c7b222404a451600.lambda-web.us-west-2.on.aws", false),
            ("a host of AWS's own with a port", "lambda.us-west-2.amazonaws.com:443", false),
            ("a routable host", "10.0.0.1:38001", false),
            ("a port with no host", ":38001", false),
            ("nothing at all", "", false),
        ];
        for (case, value, served) in rows {
            let decided = is_a_served_endpoint_address(value);
            assert_eq!(
                decided, *served,
                "case {case:?}: expected {value:?} to be an address this emulator serves \
                 {served}, got {decided}"
            );
        }
    }
}
