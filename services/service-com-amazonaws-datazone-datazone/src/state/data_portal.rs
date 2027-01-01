// SPDX-License-Identifier: CC0-1.0

//! A domain's DATA PORTAL: the address this emulator publishes for it, the addresses that
//! answer there, and the page a fetch of one of them renders.
//!
//! Every response that reports a domain's portal URL ("The data portal URL for the Amazon
//! DataZone domain", `smithy_query(query="doc", shape="DomainSummary", member="portalUrl")`)
//! hands the caller an address to FOLLOW, so the value has to be one a client of THIS machine
//! can open and reach that domain's portal at. That is what decides it
//! ([`data_portal_url`]): the address this emulator ANSWERS on — the endpoint it is served at
//! ([`announced_portal_base`]) — with the domain carried in the PATH
//! ([`data_portal_path`]), behind the reserved namespace every emulator-served plane is
//! addressed in (`::service_common::data_plane_addressing::EMULATOR_PATH_NAMESPACE`), because
//! an address is all a client configured with nothing but this emulator's endpoint resolves.
//!
//! The NAME a data portal is known by is the other half of the address and the half nothing on
//! this machine resolves: a portal is published under a host naming the domain — the domain's
//! own id as the leftmost label, the studio label after it and the Region after that, over the
//! portal domain ([`data_portal_host`]) — and a resolver a client of this machine has answers
//! for no such name, neither one in a zone AWS serves, which leads away from this process, nor
//! one of this emulator's own invention, which leads nowhere at all. So the name is ANSWERED
//! FOR rather than announced: `crate::service` claims a fetch of that host and serves the
//! stored domain's portal at it ([`data_portal_host_route`]), for a client whose own resolver,
//! hosts file or proxy sends the name here, while what a response PUBLISHES is the address
//! above.
//!
//! One function mints the published URL ([`data_portal_url`]) and one reads each address back
//! ([`data_portal_host_route`], [`data_portal_route`]), so what a response advertises and what
//! this service answers cannot drift apart.

use ::service_common::data_plane_addressing as addressing;

use super::Domain;

/// The label every data-portal host carries between the domain's own id and the Region it
/// lives in — the fixed text of the host a domain's portal is known by
/// (`<domainId>.sagemaker.<region>.on.aws`), which is the studio the data portal of a domain of
/// this service is served by.
///
/// Read by the route that ANSWERS for such a host ([`data_portal_host_route`]), so a client
/// whose own resolver sends that name here reaches the portal it names.
pub const DATA_PORTAL_SERVICE_LABEL: &str = "sagemaker";

/// The DOMAIN the host a data portal is known by sits under, behind the Region label: the other
/// half of that host's fixed text (`<domainId>.sagemaker.<region>.on.aws`).
///
/// This emulator answers for the name and never ANNOUNCES it: a zone AWS serves resolves at
/// genuine AWS infrastructure rather than anywhere near this process, so a client handed such a
/// name would be handed a portal address nothing here answers (see the module docs, and
/// [`data_portal_url`] for what a response publishes instead).
pub const DATA_PORTAL_DOMAIN: &str = "on.aws";

/// The scheme a data portal is reached over: a portal is a web page, and every address of this
/// process is served over TLS
/// (`::service_common::data_plane_addressing::ANNOUNCED_SCHEME`).
const DATA_PORTAL_SCHEME: &str = addressing::ANNOUNCED_SCHEME;

/// The segment that names this service's data-portal plane, behind the reserved namespace
/// segment: `/_aws/datazone-portal/{domainId}`.
///
/// Shared by the local path a client reaches a portal at and by the route that serves it.
pub const DATA_PORTAL_PLANE: &str = "datazone-portal";

/// `<domainId>.sagemaker.<region>.on.aws` — the HOST a domain's data portal is KNOWN by: the
/// domain's own id, the studio label ([`DATA_PORTAL_SERVICE_LABEL`]), the Region and the portal
/// domain ([`DATA_PORTAL_DOMAIN`]), which is the layout a domain's portal host is published
/// under.
///
/// The ONE spelling of that host: no response announces it (what a response publishes is the
/// address this emulator answers the portal at, [`data_portal_url`]), and the route that
/// ANSWERS for it reads a host apart rather than composing one
/// ([`data_portal_host_route`]) — so this composer is what states the layout that reading is
/// the inverse of, and what the suites drive a fetch of the known-by host at.
/// The domain id is written AS THE SERVICE MINTED IT: a
/// `DomainId` is admitted only by `^dzd[-_][a-zA-Z0-9_-]{1,36}$` (`smithy_query(query="shape",
/// shape="DomainId")`), so it carries no host or path delimiter at all, and a client that
/// reads the leftmost label back gets the id the store holds rather than a folded copy of it.
/// The Region is folded through the workspace's one reading of a value a service publishes a
/// name from (`addressing::dns_label`), because it is read off the caller's own credential
/// scope.
#[must_use]
pub fn data_portal_host(domain_id: &str, region: &str) -> String {
    format!(
        "{domain_id}.{DATA_PORTAL_SERVICE_LABEL}.{}.{DATA_PORTAL_DOMAIN}",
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

/// What a response PUBLISHES as the data portal of `domain_id`: the address this emulator
/// ANSWERS that portal at — the base it is reached at (`announced_base`, as
/// [`announced_portal_base`] reads it) with the portal's own plane path behind it
/// ([`data_portal_path`]).
///
/// What a client DOES with the member is open it, and the only address a client of this
/// machine can open is one of this process's own: no resolver it has answers for the host a
/// portal is KNOWN by ([`data_portal_host`]) — a name in a zone AWS serves leads away from this
/// process and a name of this emulator's own invention leads nowhere — so a name published here
/// would be a portal address nothing reaches, however a portal host reads. The domain is
/// therefore carried in the PATH, the only part of such an address left to carry it, and
/// `crate::service` answers the portal of the stored domain there ([`data_portal_route`]).
///
/// Settled ONCE, by the create that mints the domain, and stored on its record, so
/// `GetDomain`, `ListDomains` and every other read of that domain report the one address the
/// create published rather than recomposing it per request.
#[must_use]
pub fn data_portal_url(announced_base: &str, domain_id: &str) -> String {
    format!(
        "{}{}",
        announced_base.trim_end_matches('/'),
        data_portal_path(domain_id)
    )
}

/// The BASE URL — `scheme://host[:port]`, no path — a domain's portal is published over, for
/// the emulator serving `ctx`.
///
/// The workspace's one reading of which address a STORED address of this emulator's own is
/// announced at ([`addressing::announced_bound_emulator_authority`]): the endpoint a forwarding
/// front end states the client dialled, else the one the request states about itself — each
/// taken only where this process ANSWERS on that host, because a portal address outlives the
/// call that minted it and is opened by somebody else, so a host a caller merely stated must
/// not become the address that later caller is sent to — else the port of this emulator's front
/// door such a request dialled, else the address this process is served at.
///
/// The scheme is this process's own ([`DATA_PORTAL_SCHEME`]): every listener the core opens
/// presents a certificate for it, which is why the base `OperationContext::endpoint` reports is
/// always written with it.
#[must_use]
pub fn announced_portal_base(ctx: &::smithy_server_runtime::OperationContext<'_>) -> String {
    format!(
        "{DATA_PORTAL_SCHEME}://{}",
        addressing::announced_bound_emulator_authority(ctx.parts(), ctx.endpoint().as_str())
    )
}

/// The domain whose data portal the authority `authority` addresses, for a host of the form
/// [`data_portal_host`] names, and `None` for every other host.
///
/// The inverse of the minting above: the leftmost label is the domain's id, the next is the
/// studio label and the one after it names the Region, with the portal domain behind them. The
/// domain behind the name is read whatever zone those labels sit over, because a request
/// reaches this process at whatever name a client's own resolver, hosts file or proxy sends
/// here — the published host's own domain included. The id is reported as the host carries it,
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

    /// The host a data portal is known by, written out here rather than read from the
    /// composer, so a change to either constant fails a case instead of travelling into the
    /// expectation: `<domainId>.sagemaker.<region>.on.aws`.
    const EXPECTED_STUDIO_LABEL: &str = "sagemaker";
    const EXPECTED_PORTAL_DOMAIN: &str = "on.aws";

    /// RULE: what a response PUBLISHES for a domain's data portal is an address THIS emulator
    /// answers on — the endpoint it is served at, with the portal's own plane path naming the
    /// domain behind it — and never a host of AWS's own, which this process answers at none of.
    ///
    /// The rows span what the composition generalises over: the forms the endpoint this
    /// emulator is served at takes (a loopback literal with a port, a name an operator serves it
    /// under, a bracketed IPv6 literal, a base written with a trailing slash, and the base an
    /// emulator served on no port reports) and the domain ids a create mints.
    #[test]
    fn a_published_portal_url_is_an_address_this_emulator_answers_on() {
        // (case, the base this emulator is served at, the domain id, the published URL)
        let rows: &[(&str, &str, &str, &str)] = &[
            (
                "a loopback literal",
                "https://127.0.0.1:9297",
                "dzd_one",
                "https://127.0.0.1:9297/_aws/datazone-portal/dzd_one",
            ),
            (
                "a name an operator serves this emulator under",
                "https://emulator-host:39355",
                "dzd-two",
                "https://emulator-host:39355/_aws/datazone-portal/dzd-two",
            ),
            (
                "a bracketed IPv6 literal",
                "https://[::1]:8443",
                "dzd_three",
                "https://[::1]:8443/_aws/datazone-portal/dzd_three",
            ),
            (
                "a base written with a trailing slash",
                "https://127.0.0.1:9297/",
                "dzd_four",
                "https://127.0.0.1:9297/_aws/datazone-portal/dzd_four",
            ),
            (
                "the base an emulator served on no port reports",
                ::smithy_server_runtime::UNSERVED_URL_BASE,
                "dzd_0123456789012345678901234567890123456",
                "https://emulator.invalid/_aws/datazone-portal/\
                 dzd_0123456789012345678901234567890123456",
            ),
        ];
        for (case, base, domain_id, expected) in rows {
            let url = data_portal_url(base, domain_id);
            assert_eq!(
                url, *expected,
                "case {case:?}: expected the portal of {domain_id} to be published at \
                 {expected:?}, got {url:?}"
            );
            // The address READS BACK as that domain's portal, which is what this service
            // answers there: what is published and what is served cannot drift apart.
            assert_eq!(
                data_portal_route(&url),
                Some(*domain_id),
                "case {case:?}: expected {url:?} to address the portal of {domain_id}, got {:?}",
                data_portal_route(&url)
            );
            // And it names no endpoint of AWS's own: this process answers at none of them.
            let authority = url
                .split_once("://")
                .map_or(url.as_str(), |(_scheme, rest)| rest)
                .split('/')
                .next()
                .unwrap_or_default();
            assert!(
                !addressing::addresses_an_aws_endpoint(authority),
                "case {case:?}: a published portal address must name no host of AWS's own, got \
                 {url:?}"
            );
            assert_eq!(
                data_portal_url(base, domain_id),
                url,
                "case {case:?}: expected one domain on one endpoint to publish one portal \
                 address, got a second value"
            );
        }
    }

    /// RULE: the host a domain's data portal is KNOWN by names the domain in its leading labels
    /// — its own id, the studio label and the Region, over the portal domain — carries no port,
    /// and reads back as the domain it names, which is what this emulator answers for host-style.
    ///
    /// The rows span what that composition generalises over: the two separators a `DomainId`
    /// admits behind `dzd`, a short id, an id as long as the pattern allows, and the Regions —
    /// another partition's, and one written in capitals, which is folded to the one case a
    /// minted label has.
    #[test]
    fn a_portal_host_names_the_domain_in_its_leading_labels() {
        // (case, domain id, the Region the domain lives in, the host its portal is known by)
        let rows: &[(&str, &str, &str, &str)] = &[
            (
                "a minted id",
                "dzd_one",
                "us-west-2",
                "dzd_one.sagemaker.us-west-2.on.aws",
            ),
            (
                "the other separator the id pattern admits",
                "dzd-two",
                "eu-central-1",
                "dzd-two.sagemaker.eu-central-1.on.aws",
            ),
            ("the shortest id", "dzd_a", "us-east-1", "dzd_a.sagemaker.us-east-1.on.aws"),
            (
                "the longest id the pattern admits",
                "dzd_012345678901234567890123456789012345",
                "ap-southeast-4",
                "dzd_012345678901234567890123456789012345.sagemaker.ap-southeast-4.on.aws",
            ),
            (
                "another partition's Region",
                "dzd_three",
                "cn-north-1",
                "dzd_three.sagemaker.cn-north-1.on.aws",
            ),
            (
                "a Region written in capitals",
                "dzd_four",
                "US-WEST-2",
                "dzd_four.sagemaker.us-west-2.on.aws",
            ),
        ];
        for (case, domain_id, region, expected_host) in rows {
            let host = data_portal_host(domain_id, region);
            assert_eq!(
                host, *expected_host,
                "case {case:?}: expected the portal of {domain_id} to be known by \
                 {expected_host:?}, got {host:?}"
            );
            // A host is a NAME: no port, no userinfo, no path.
            assert!(
                addressing::addressed_port(Some(host.as_str())).is_none()
                    && !host.contains('/')
                    && !host.contains('@'),
                "case {case:?}: expected a portless host with no path, got {host:?}"
            );
            let labels: Vec<&str> = host.split('.').collect();
            assert_eq!(
                labels.first().copied(),
                Some(*domain_id),
                "case {case:?}: expected the domain's own id as the leftmost label, got {host:?}"
            );
            assert!(
                labels
                    .get(1)
                    .is_some_and(|label| *label == EXPECTED_STUDIO_LABEL)
                    && host.ends_with(&format!(".{EXPECTED_PORTAL_DOMAIN}")),
                "case {case:?}: expected the studio label and the portal domain around the \
                 Region, got {host:?}"
            );
            assert_eq!(
                data_portal_host_route(&host),
                Some(*domain_id),
                "case {case:?}: expected {host:?} to resolve back to the domain it names, \
                 got {:?}",
                data_portal_host_route(&host)
            );
        }
    }

    /// RULE: only a host carrying a domain id, the studio label, a Region and a domain behind
    /// them addresses a data portal; every other host is some other address.
    #[test]
    fn only_a_portal_host_resolves_to_a_domain() {
        // (case, authority, the domain it addresses)
        let rows: &[(&str, &str, Option<&str>)] = &[
            (
                "a published portal host",
                "dzd-two.sagemaker.eu-west-1.on.aws",
                Some("dzd-two"),
            ),
            (
                "the same host carrying the port a client dialled",
                "dzd_two.sagemaker.eu-west-1.on.aws:443",
                Some("dzd_two"),
            ),
            (
                "the same labels over an operator's own zone",
                "dzd_two.sagemaker.eu-west-1.emulator.example:9297",
                Some("dzd_two"),
            ),
            (
                "the labels in another case",
                "dzd_two.SageMaker.EU-WEST-1.ON.AWS",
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
                "portal.sagemaker.us-west-2.on.aws",
                None,
            ),
            (
                "another service's label",
                "dzd_two.glue.us-west-2.on.aws",
                None,
            ),
            ("nothing behind the Region", "dzd_two.sagemaker.us-west-2", None),
            ("the id alone", "dzd_two.on.aws", None),
            (
                "an id longer than the pattern admits",
                "dzd_0123456789012345678901234567890123456789.sagemaker.us-west-2.on.aws",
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
