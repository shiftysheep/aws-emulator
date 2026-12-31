// SPDX-License-Identifier: CC0-1.0

//! A domain's DATA PORTAL: the address this emulator publishes for it, the addresses that
//! answer there, and the page a fetch of one of them renders.
//!
//! Every response that reports a domain's portal URL ("The data portal URL for the Amazon
//! DataZone domain", `smithy_query(query="doc", shape="DomainSummary", member="portalUrl")`)
//! hands the caller an address to FOLLOW, and the address names WHICH domain's portal it is in
//! the HOST: the domain's own id as the leftmost label, this service's own label after it and
//! the Region after that ([`data_portal_host`]) — the layout AWS publishes a domain's data
//! portal under — so a client that reads the portal host recovers the domain and the Region
//! from it, and a portal is one page at the root of its own host rather than a path on the API
//! endpoint.
//!
//! The ZONE those labels sit over is the one this emulator may announce a name of its own in
//! (`::service_common::data_plane_addressing::announced_zone_of_authority`), with the port the
//! request was dialled on: a name in a zone AWS serves resolves at genuine AWS infrastructure
//! rather than anywhere near this process, while the zone RFC 6761 reserves for the loopback
//! interface covers `localhost` "and any names falling within `.localhost.`", which is the
//! interface the core binds its listeners on. So the published address carries AWS's own
//! layout over an address this emulator ANSWERS — and `crate::service` serves exactly that
//! host from the stored domain ([`data_portal_host_route`]).
//!
//! The same page is served at a PATH on this emulator's own endpoint as well
//! ([`data_portal_path`], [`data_portal_route`]), under the reserved namespace every
//! emulator-served plane is addressed in
//! (`::service_common::data_plane_addressing::EMULATOR_PATH_NAMESPACE`), which is how a client
//! configured with nothing but this emulator's endpoint URL — resolving no name of its own —
//! reaches the portal of a domain it read.
//!
//! One function mints the published URL ([`data_portal_url`]) and one reads each address back
//! ([`data_portal_host_route`], [`data_portal_route`]), so what a response advertises and what
//! this service answers cannot drift apart.

use ::service_common::data_plane_addressing as addressing;

use super::Domain;

/// The label every DataZone data-portal host carries between the domain's own id and the
/// Region it lives in: this service's own name, as AWS's portal host for a domain spells it
/// (`<domainId>.datazone.<region>.<zone>`).
///
/// Shared by the host a domain reports and by the route that answers there, so the address
/// this service publishes is the address it answers on.
pub const DATA_PORTAL_SERVICE_LABEL: &str = "datazone";

/// The segment that names this service's data-portal plane, behind the reserved namespace
/// segment: `/_aws/datazone-portal/{domainId}`.
///
/// Shared by the local path a client reaches a portal at and by the route that serves it.
pub const DATA_PORTAL_PLANE: &str = "datazone-portal";

/// `<domainId>.datazone.<region>.<zone>` — the HOST a domain's data portal is published at in
/// `zone`: the domain's own id, this service's label ([`DATA_PORTAL_SERVICE_LABEL`]) and the
/// Region, which is the layout AWS publishes a domain's portal host under, with the zone left
/// open because the zone a portal is announced in is the zone THIS emulator answers in.
///
/// The ONE composer of such a host, so the reading of one ([`data_portal_host_route`]) reads
/// back exactly what is published. The domain id is written AS THE SERVICE MINTED IT: a
/// `DomainId` is admitted only by `^dzd[-_][a-zA-Z0-9_-]{1,36}$` (`smithy_query(query="shape",
/// shape="DomainId")`), so it carries no host or path delimiter at all, and a client that
/// reads the leftmost label back gets the id the store holds rather than a folded copy of it.
/// The Region is folded through the workspace's one reading of a value a service publishes a
/// name from (`addressing::dns_label`), because it is read off the caller's own credential
/// scope.
#[must_use]
pub fn data_portal_host(domain_id: &str, region: &str, zone: &str) -> String {
    format!(
        "{domain_id}.{DATA_PORTAL_SERVICE_LABEL}.{}.{zone}",
        addressing::dns_label(region)
    )
}

/// The request path the data portal of `domain_id` is served at on this emulator's own
/// endpoint, for a client that resolves nothing but the endpoint it is configured with.
///
/// The namespace segment and the split into segments are
/// `::service_common::data_plane_addressing`'s, so this plane is addressed the way every
/// other emulator-served plane is. A `DomainId` is admitted only by
/// `^dzd[-_][a-zA-Z0-9_-]{1,36}$` (the model enforces it at the request boundary), so every
/// character it can carry is already a path character and the id needs no escaping.
#[must_use]
pub fn data_portal_path(domain_id: &str) -> String {
    format!(
        "/{}/{DATA_PORTAL_PLANE}/{domain_id}",
        addressing::EMULATOR_PATH_NAMESPACE
    )
}

/// Where a client reaches the data portal of the domain `domain_id` in `region`: the portal's
/// own host ([`data_portal_host`]) over the address this emulator was reached at
/// (`announced_base`, as `addressing::announced_emulator_base` reads it), carrying the port
/// that address was dialled on.
///
/// The zone is the one this emulator may announce a name of its own in
/// ([`addressing::announced_zone_of_authority`]) rather than the zone AWS serves its own
/// portals in, and the port is the one the request itself arrived on, so the published address
/// leads back to the listener that answered the call: a URL a caller is told to follow has to
/// reach the emulator it is already talking to. The address names no path, because a data
/// portal is one page at the root of its own host.
#[must_use]
pub fn data_portal_url(announced_base: &str, domain_id: &str, region: &str) -> String {
    let (scheme, authority) = match announced_base.split_once("://") {
        Some((scheme, authority)) => (scheme, authority.trim_end_matches('/')),
        None => (
            addressing::ANNOUNCED_SCHEME,
            announced_base.trim_end_matches('/'),
        ),
    };
    let host = data_portal_host(
        domain_id,
        region,
        &addressing::announced_zone_of_authority(authority),
    );
    match addressing::addressed_port(Some(authority)) {
        Some(port) => format!("{scheme}://{host}:{port}"),
        None => format!("{scheme}://{host}"),
    }
}

/// The BASE URL — `scheme://host[:port]`, no path — this emulator publishes a domain's portal
/// over, for the request in `ctx`.
///
/// The workspace's one reading of which address this emulator announces an address of its own
/// at ([`addressing::announced_emulator_base`]): the emulator's own endpoint this request
/// reached, port included, for a client that resolves nothing else; else the address this
/// process is served at, for a request that addressed one of AWS's own hosts — an in-process
/// call of another service included; else the base an emulator served on no port at all
/// reports.
#[must_use]
pub fn announced_portal_base(ctx: &::smithy_server_runtime::OperationContext<'_>) -> String {
    addressing::announced_emulator_base(ctx.parts(), ctx.endpoint().as_str())
}

/// The domain whose data portal the authority `authority` addresses, for a host of the form
/// [`data_portal_host`] publishes, and `None` for every other host.
///
/// The inverse of the minting above: the leftmost label is the domain's id, the next is this
/// service's own label and the one after it names the Region, with the zone the emulator
/// answers in behind them — whichever zone and port that is, since one domain is published at
/// one host per address this emulator answers on. The id is reported as the host carries it,
/// which is how the store keys the domain.
///
/// The labels after the id are compared without regard to case, because a DNS name is
/// (RFC 4343); the id is not, because it keys the store.
#[must_use]
pub fn data_portal_host_route(authority: &str) -> Option<&str> {
    let host = addressing::host_only(authority.trim()).trim_end_matches('.');
    let mut labels = host.split('.');
    let domain_id = labels.next().filter(|label| is_domain_id(label))?;
    if !labels
        .next()
        .is_some_and(|label| label.eq_ignore_ascii_case(DATA_PORTAL_SERVICE_LABEL))
    {
        return None;
    }
    // The Region label, and at least one label of the zone the portal is answered in behind
    // it: a host naming no zone names no address at all.
    labels.next().filter(|region| !region.is_empty())?;
    labels.next()?;
    Some(domain_id)
}

/// Whether `candidate` is shaped like a domain id — `^dzd[-_][a-zA-Z0-9_-]{1,36}$`, the
/// pattern `DomainId` admits (`smithy_query(query="shape", shape="DomainId")`).
///
/// Read off the leftmost label of a portal host, so a request addressing some other host whose
/// second label happens to be this service's name is never read as a portal address.
fn is_domain_id(candidate: &str) -> bool {
    let Some(body) = candidate
        .strip_prefix("dzd-")
        .or_else(|| candidate.strip_prefix("dzd_"))
    else {
        return false;
    };
    (1..=36).contains(&body.chars().count())
        && body
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || matches!(character, '_' | '-'))
}

/// The domain whose data portal a request `uri` addresses by PATH, for a path of the form
/// [`data_portal_path`] mints, and `None` for every other path.
///
/// Read through the shared addressing module, so a URL this service published resolves back to
/// the domain behind it. A trailing `/` is the same address (that is how a browser normalises a
/// bare path), and nothing below the portal's own segment is this route: the portal is one
/// page, not a path space.
#[must_use]
pub fn data_portal_route(uri: &str) -> Option<&str> {
    use addressing::{first_segment, EMULATOR_PATH_NAMESPACE};
    let path = request_path(uri);
    let (namespace, rest) = first_segment(path)?;
    if namespace != EMULATOR_PATH_NAMESPACE {
        return None;
    }
    let (plane, rest) = first_segment(rest)?;
    if plane != DATA_PORTAL_PLANE {
        return None;
    }
    let (domain_id, below) = first_segment(rest)?;
    (!domain_id.is_empty() && below == "/").then_some(domain_id)
}

/// Whether `uri` addresses the ROOT of the host it names — the one page a portal host serves,
/// which is what a published portal URL names.
///
/// A fetch of a bare address carries `/` (that is how a client normalises an empty path), and
/// a request target that states none at all names the root too; nothing deeper belongs to the
/// portal, because the portal is one page.
#[must_use]
pub fn addresses_the_root(uri: &str) -> bool {
    matches!(request_path(uri), "" | "/")
}

/// The PATH of a request target, whether it arrived in origin form (`/a/b?q`) or in
/// absolute form (`https://host/a/b?q`), which is how a request that carries its endpoint in
/// the URI spells the same address.
fn request_path(uri: &str) -> &str {
    let path = uri.split(['?', '#']).next().unwrap_or(uri);
    match path.split_once("://") {
        Some((_scheme, authority_and_path)) => authority_and_path
            .find('/')
            .map_or("/", |at| &authority_and_path[at..]),
        None => path,
    }
}

/// The media type the data portal is served as: a web page, served from this emulator's own
/// origin.
pub const DATA_PORTAL_MEDIA_TYPE: &str = "text/html; charset=utf-8";

/// The page a fetch of a domain's portal address renders: the domain this portal belongs to,
/// as the store holds it right now — its id, its name and the status it currently reports.
///
/// Every value comes from the stored record, so the page a caller opens cannot disagree with
/// what `GetDomain` reports about the same domain. The name is a caller-supplied string, so
/// it is written into the document through the HTML escaping of the `html-escape` crate
/// rather than inlined.
#[must_use]
pub fn data_portal_page(domain: &Domain) -> String {
    let title = format!("Amazon DataZone data portal — {}", domain.name);
    format!(
        "<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n\
         <title>{title}</title>\n</head>\n<body>\n<h1>{name}</h1>\n\
         <dl>\n<dt>Domain</dt><dd>{id}</dd>\n<dt>Status</dt><dd>{status}</dd>\n</dl>\n\
         </body>\n</html>\n",
        title = escaped(&title),
        name = escaped(&domain.name),
        id = escaped(&domain.id),
        status = escaped(&domain.status),
    )
}

/// The page a fetch of a portal address this emulator holds no domain for renders: a domain
/// that was never created, or one whose deletion has completed.
#[must_use]
pub fn data_portal_not_found_page() -> String {
    "<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n\
     <title>Amazon DataZone data portal</title>\n</head>\n<body>\n\
     <h1>No such data portal</h1>\n</body>\n</html>\n"
        .to_string()
}

/// `value` as text inside an HTML element: the `html-escape` crate's own escaping, so no
/// stored string can open or close an element of the page it is written into.
fn escaped(value: &str) -> String {
    ::html_escape::encode_safe(value).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a domain's portal URL names the domain in the HOST — its own id, this service's
    /// label and the Region — over the zone this emulator may announce a name of its own in and
    /// the port it was reached at, and never a zone AWS serves its own endpoints in.
    ///
    /// The rows span the forms the address this emulator is reached at takes: a loopback
    /// literal with a port, a name an operator serves it under, a name with no port, a
    /// bracketed IPv6 literal, and a host AWS publishes its own endpoints at (which is no name
    /// of this emulator's to label).
    #[test]
    fn a_published_portal_url_names_the_domain_in_its_host() {
        // (case, the base this emulator is reached at, the host[:port] the portal is published
        // at)
        let rows: &[(&str, &str, &str)] = &[
            (
                "a loopback literal",
                "https://127.0.0.1:9297",
                "dzd_one.datazone.us-west-2.localhost:9297",
            ),
            (
                "a name an operator serves this emulator under",
                "https://emulator-host:39355",
                "dzd_one.datazone.us-west-2.emulator-host:39355",
            ),
            (
                "a name with no port",
                "https://emulator-host",
                "dzd_one.datazone.us-west-2.emulator-host",
            ),
            (
                "a bracketed IPv6 literal",
                "https://[::1]:8443",
                "dzd_one.datazone.us-west-2.localhost:8443",
            ),
            (
                "a host AWS publishes its own endpoints at",
                "https://datazone.us-west-2.amazonaws.com",
                "dzd_one.datazone.us-west-2.localhost",
            ),
        ];
        for (case, base, expected_authority) in rows {
            let url = data_portal_url(base, "dzd_one", "us-west-2");
            let expected = format!("https://{expected_authority}");
            assert_eq!(
                url, expected,
                "case {case:?}: expected the portal of dzd_one to be published at \
                 {expected:?}, got {url:?}"
            );
            for suffix in addressing::AWS_ENDPOINT_DNS_SUFFIXES {
                assert!(
                    !addressing::host_only(expected_authority).ends_with(suffix),
                    "case {case:?}: a published portal host must name no zone AWS serves, got \
                     {url:?}"
                );
            }
            assert_eq!(
                data_portal_host_route(expected_authority),
                Some("dzd_one"),
                "case {case:?}: expected {expected_authority:?} to resolve back to the domain \
                 it names, got {:?}",
                data_portal_host_route(expected_authority)
            );
        }
    }

    /// RULE: only a host carrying a domain id, this service's label, a Region and a zone
    /// addresses a data portal; every other host is some other address.
    #[test]
    fn only_a_portal_host_resolves_to_a_domain() {
        // (case, authority, the domain it addresses)
        let rows: &[(&str, &str, Option<&str>)] = &[
            (
                "a portal host",
                "dzd-two.datazone.eu-west-1.localhost:9297",
                Some("dzd-two"),
            ),
            (
                "a zone of several labels",
                "dzd_two.datazone.eu-west-1.emulator.example:9297",
                Some("dzd_two"),
            ),
            (
                "the labels in another case",
                "dzd_two.DataZone.EU-WEST-1.LOCALHOST",
                Some("dzd_two"),
            ),
            ("this emulator's own endpoint", "127.0.0.1:9297", None),
            (
                "the service endpoint AWS publishes",
                "datazone.us-west-2.amazonaws.com",
                None,
            ),
            (
                "a first label that is no domain id",
                "portal.datazone.us-west-2.localhost",
                None,
            ),
            (
                "another service's label",
                "dzd_two.glue.us-west-2.localhost",
                None,
            ),
            ("no zone behind the Region", "dzd_two.datazone.us-west-2", None),
            ("the id alone", "dzd_two.localhost", None),
            (
                "an id longer than the pattern admits",
                "dzd_0123456789012345678901234567890123456789.datazone.us-west-2.localhost",
                None,
            ),
        ];
        for (case, authority, expected) in rows {
            let got = data_portal_host_route(authority);
            assert_eq!(
                got, *expected,
                "case {case:?}: expected {authority:?} to address {expected:?}, got {got:?}"
            );
        }
    }
}
