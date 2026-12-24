// SPDX-License-Identifier: CC0-1.0

//! The ADDRESS this public registry PUBLISHES — for the registry itself and for every
//! repository in it — and the reading of a gallery host a client wrote a reference on.
//!
//! # What the two published URIs are
//!
//! `Registry$registryUri` is "The URI of a public registry. The URI contains a universal
//! prefix and the registry alias", and `Repository$repositoryUri` is "The URI for the
//! repository. You can use this URI for container image `push` and `pull` operations". Both
//! are values a client READS FOR ITS LABELS and DIALS: it writes them into a container
//! reference, splits the authority out of them and opens a connection to it, while everything
//! that validates a public-registry reference — alias extraction, a gallery lookup, a
//! `public.ecr.*` allow-list in an admission controller or a credential helper — reads the
//! universal prefix those labels spell. So the authority both members lead with carries the
//! LAYOUT AWS publishes — the two fixed labels [`GALLERY_HOST_LABELS`] over a non-empty domain,
//! with no account id, no `dkr` label, no Region label — written over the ZONE and the PORT of
//! an address THIS EMULATOR ANSWERS THE GALLERY'S REGISTRY API AT
//! ([`published_gallery_authority`], [`gallery_authority_served_at`], over
//! [`super::gallery_socket`]). A bare `host:port` of this process carries none of the registry
//! identity a consumer reads the member for, which is why the labels are what is handed out —
//! exactly as the private registry publishes its own `<account>.dkr.ecr.<region>` labels over
//! the zone and port of the socket it is served on
//! (`service-com-amazonaws-ecr-amazonec2containerregistry-v20150921`'s
//! `state::registry_socket::published_registry_name`).
//!
//! The zone AWS serves its own gallery in is never announced ([`AWS_GALLERY_ZONE`], the domain
//! of [`super::GALLERY_HOST`]): a name there resolves at genuine AWS infrastructure, so a push
//! or a pull aimed at it would leave the emulated environment carrying the credential its
//! `docker login` was issued with. The domain the labels stand over is the one the serving
//! address is announced in (`service_common::data_plane_addressing::announced_zone_of_authority`
//! — for the loopback interface the core binds its listeners on, the zone RFC 6761 reserves for
//! it, under which "any names falling within `.localhost.`" are answered with that interface),
//! and the port kept is that address's own, so the published value is both the gallery's name
//! and an address of this process: the socket serving the gallery answers a request that
//! arrives carrying it as its `Host`, and its own bare `host:port` is served beside it for a
//! client that dialled the address rather than resolving the name.
//!
//! The authority is still a property of the SERVICE rather than of the call: it is written over
//! the address this process answers that API at, so the host a request states, the principal it
//! signs as and the Region its credential scope names reach none of it, and two callers reading
//! one repository are handed one value. A public registry is one global registry per account,
//! addressed by its alias rather than by an account and a Region — which is why an ecr-public
//! ARN's Region field is empty, and why no account id, no `dkr` label and no Region label
//! appear in the value either.
//!
//! The composition AWS documents stands over that authority: the registry's URI is the
//! authority scoped by the registry's own alias ([`registry_uri`]) — the alias AWS "displayed
//! in both the repository URL and the image URI used in the docker pull commands" — and a
//! repository's URI is the registry's URI followed by the repository name
//! ([`repository_uri`]). So a client splits registry from repository path exactly as it does
//! on AWS, recovers the alias it needs to compose a pull reference, and reads
//! `repositoryUri == registryUri + "/" + repositoryName` as a value that holds.
//!
//! # Reading a gallery host a client wrote
//!
//! A reference a client brings IN is the other side of this, and it is read no more narrowly
//! than it was before: the authority may be a public-registry name written in any zone — the
//! gallery AWS serves among them ([`names_the_public_gallery`], over [`gallery_zone_of`]) — or
//! an address this emulator answers on ([`names_this_emulator`]), with or without the fixed
//! labels written over it — the authority every URI this registry publishes leads with. Both
//! kinds resolve ([`super::gallery_pull::parse_gallery_reference`]), so an image pushed to the
//! URI the API handed out is pulled back through a reference composed on it, and a container
//! definition written by hand in AWS's own spelling resolves to this gallery too. The alias
//! segment that follows the authority says WHICH public registry a reference names, and only
//! this registry's own alias is answered from its store.
//!
//! WHICH addresses that reading calls this emulator's own is its own question, answered the one
//! way for every reference this tree reads ([`names_this_emulator`]): the loopback interface the
//! core binds its listeners on, the base a process served on no port reports for itself, and the
//! one interface a non-wildcard bind names. A process an operator serves under a NAME of their
//! own is published the gallery's labels over that name — it is the zone its clients reach it in
//! — while a reference composed on it is recognised only where the bind names the address behind
//! it, which is the same scope the private registry's own reading has.
//!
//! Nothing here is DIALLED outward: a pull is decided in process against what this registry
//! holds — this service opens no outbound client and resolves no name — so the address
//! published is a name a client reaches this emulator at rather than a host anything here
//! connects to. Every consumer of a published URI inside this emulator resolves it through the
//! reading above and stays inside.
//!
//! The URI is read per RESPONSE rather than stored with the repository, which keeps the
//! stored record free of any address; the owning account and the resource's identity are
//! reported beside it (`Repository$registryId`, `Repository$repositoryArn`) as LABELS built
//! from that record.

/// The two fixed labels every ECR Public registry authority AWS publishes LEADS with, as
/// `Registry$registryUri`'s "universal prefix" spells them (`public.ecr.<dns suffix>`, the
/// authority AWS serves its public gallery at).
///
/// They are fixed text rather than anything about the account or the Region: the account
/// appears only in `Repository$registryId` and the registry's alias in the path, and a
/// public registry is global, so no Region appears in the authority at all. They are what a
/// client reads to tell a public registry URI from a private
/// `<account>.dkr.ecr.<region>` one, which is why a reference written on such an authority is
/// read as naming this gallery ([`names_the_public_gallery`]).
pub const GALLERY_HOST_LABELS: [&str; 2] = ["public", "ecr"];

/// The domain AWS serves the public gallery of the commercial partition in — what follows the
/// fixed [`GALLERY_HOST_LABELS`] in [`super::GALLERY_HOST`].
pub const AWS_GALLERY_ZONE: &str = "aws";

/// The DNS domain each partition's public gallery is published in: the domain that follows the
/// fixed [`GALLERY_HOST_LABELS`] in the universal prefix of a registry in that partition.
///
/// One row, because the only public gallery AWS publishes is the commercial partition's, at
/// `public.ecr.aws`. It is a table rather than a bare constant so that a partition AWS gives a
/// gallery of its own (an isolated partition, whose services sit in a domain of that
/// partition's) is a ROW here, read by the one lookup below, rather than a second place where
/// an authority is composed.
const GALLERY_ZONES: [(&str, &str); 1] = [("aws", AWS_GALLERY_ZONE)];

/// `public.ecr.<zone>` — a public-registry host in `zone`: the authority layout AWS publishes
/// for a public registry, with the zone left open so the one reading of such a host
/// ([`gallery_zone_of`]) and the one composer of one are inverses — the gallery AWS serves is
/// this layout over that partition's own domain ([`published_gallery_zone`]), and a reference
/// a client wrote may carry it over any other.
pub fn gallery_host_in_zone(zone: &str) -> String {
    let [public, ecr] = GALLERY_HOST_LABELS;
    format!("{public}.{ecr}.{zone}")
}

/// The domain AWS serves the public gallery of this partition in: the domain [`GALLERY_ZONES`]
/// names for the partition this emulator mints its ARNs in
/// ([`super::minted_arn_partition`]), and the commercial partition's domain for a partition AWS
/// publishes no gallery of its own in, a public registry being one global registry rather than
/// a per-Region or per-partition resource.
///
/// It is read by the READING side alone — it names the authority a reference a client wrote BY
/// HAND carries ([`super::GALLERY_HOST`], [`names_the_public_gallery`]) — and never by what
/// this registry publishes, whose domain is the one an address this emulator answers the gallery
/// API at is announced in ([`gallery_authority_served_at`]): a name in AWS's own gallery zone
/// resolves at genuine AWS infrastructure rather than anywhere near this process.
pub fn published_gallery_zone() -> &'static str {
    let partition = super::minted_arn_partition();
    GALLERY_ZONES
        .iter()
        .find(|(named, _)| named.eq_ignore_ascii_case(&partition))
        .map_or(AWS_GALLERY_ZONE, |(_, zone)| *zone)
}

/// The AUTHORITY every URI this registry publishes is built on, for the call in `ctx`: this
/// gallery's own universal prefix written over the endpoint this process reports for itself
/// ([`gallery_authority_served_at`] over
/// `::service_common::data_plane_addressing::emulator_endpoint_authority`).
///
/// The fallback composer, for an emulator whose engine vends no listener at all and so serves
/// the gallery's registry API at its own front door rather than on a socket of the gallery's
/// ([`super::gallery_socket::published_gallery_authority`], which is what every operation
/// calls): the endpoint such a caller reached is the one address it is known to reach, and the
/// gallery's labels are written over it exactly as they are over a socket's.
///
/// A public registry is ONE global registry per account and its prefix is "universal", so the
/// value says nothing about the call that read it: the endpoint a request states, the principal
/// it signs as and the Region its credential scope names reach none of it, and two callers
/// reading one repository are handed one value.
pub fn published_gallery_authority(ctx: &::smithy_server_runtime::OperationContext<'_>) -> String {
    gallery_authority_served_at(
        &::service_common::data_plane_addressing::emulator_endpoint_authority(ctx),
    )
}

/// The authority this registry publishes while the gallery's registry API is answered at
/// `served_at`: this gallery's own universal prefix — the fixed [`GALLERY_HOST_LABELS`]
/// ([`gallery_host_in_zone`]) — written over the ZONE that address is announced in
/// (`::service_common::data_plane_addressing::announced_zone_of_authority`, the tree's one
/// reading of that question), carrying that address's own PORT.
///
/// `Registry$registryUri` "contains a universal prefix and the registry alias", and the prefix
/// is what a consumer READS the value for: a client tells a public registry from a private
/// `<account>.dkr.ecr.<region>` one by those two labels, and a bare `host:port` of this process
/// spells neither registry nor gallery. So the labels are published, over a domain of this
/// emulator's rather than the one AWS serves its own gallery in: the zone a loopback-served
/// process announces is the one RFC 6761 reserves for the loopback interface, under which "any
/// names falling within `.localhost.`" are answered with that interface, so the value a client
/// resolves leads back to the socket this emulator answers the gallery API on.
///
/// The PORT is kept, because it is the other half of the address a client dials: the registry
/// component of a container reference is `host[:port]`, and the value is only reachable with the
/// port the socket answering it was opened on. What is dropped is everything that is not an
/// address — the scheme a base URL leads with and the path, query or root it ends on
/// (`::service_common::data_plane_addressing::announced_uri_authority`) — since a client appends
/// the alias-scoped path to this value rather than resolving it as a URL.
///
/// The path the alias and the repository name make is unchanged ([`registry_uri`],
/// [`repository_uri`]), so `repositoryUri == registryUri + "/" + repositoryName` holds and the
/// alias still says WHICH public registry a reference names.
///
/// The ONE composer of such a name, so the socket's own record ([`super::gallery_socket`]) and
/// every reader of it cannot spell it two ways.
pub fn gallery_authority_served_at(served_at: &str) -> String {
    use ::service_common::data_plane_addressing as addressing;

    let served_at = addressing::announced_uri_authority(served_at);
    // An address that ALREADY carries the universal prefix — a front door an operator reached
    // under a public-registry name of their own — is written over the address those labels stand
    // over ([`address_under_the_universal_prefix`]), so the prefix appears once however the call
    // that published it arrived.
    let under_the_prefix = address_under_the_universal_prefix(served_at);
    let host = gallery_host_in_zone(&addressing::announced_zone_of_authority(under_the_prefix));
    match addressing::addressed_port(Some(served_at)).and_then(|port| u16::try_from(port).ok()) {
        Some(port) => addressing::host_port_authority(&host, port),
        None => host,
    }
}

/// The host `authority` names UNDER every universal prefix it leads with — the address those
/// fixed labels were written over ([`gallery_zone_of`] applied until none is left), and the
/// host itself for an authority that leads with none.
///
/// What makes the reading of an arriving reference one question: a reference a client wrote on
/// a public-registry authority is judged by the address those labels stand over
/// ([`names_this_emulator`]), so a caller that composed the fixed labels over an address of
/// this process is talking to this gallery.
/// Any `:port` belongs to the address rather than to the name and is removed with it
/// (`service_common::data_plane_addressing::host_only`).
fn address_under_the_universal_prefix(authority: &str) -> &str {
    let mut host = ::service_common::data_plane_addressing::host_only(authority);
    // Each reading strips at least the two fixed labels, so the walk is bounded by the host's
    // own length rather than by how deeply a caller wrote them.
    while let Some(zone) = gallery_zone_of(host) {
        host = zone;
    }
    host
}

/// The zone a public-registry authority is served in — what follows the fixed
/// [`GALLERY_HOST_LABELS`] — and `None` for an authority that does not lead with them, which
/// names no public registry.
///
/// The ONE reading of such an authority, and the inverse of the one composer of one
/// ([`gallery_host_in_zone`]): the gallery AWS serves and one a client wrote in a zone of its
/// own differ only in that zone, so both read back as naming a public registry.
///
/// Any `:port` belongs to the address rather than to the name and is removed first
/// (`service_common::data_plane_addressing::host_only`); the labels are compared without
/// regard to case, as a host is.
pub fn gallery_zone_of(authority: &str) -> Option<&str> {
    let mut rest = ::service_common::data_plane_addressing::host_only(authority);
    for fixed in GALLERY_HOST_LABELS {
        let (label, tail) = rest.split_once('.')?;
        if !label.eq_ignore_ascii_case(fixed) {
            return None;
        }
        rest = tail;
    }
    (!rest.is_empty()).then_some(rest)
}

/// Whether `authority` names an ECR Public registry: an authority leading with the fixed
/// [`GALLERY_HOST_LABELS`] over a zone ([`gallery_zone_of`]).
///
/// The gallery AWS serves ([`super::GALLERY_HOST`]) is such a name, which is what lets a
/// container reference a client wrote BY HAND — the form a container definition written for
/// AWS carries — be read as addressing
/// this gallery ([`super::gallery_pull::parse_gallery_reference`]) — the alias segment that
/// follows then says WHICH public registry it names, and only this registry's own alias is
/// answered.
pub fn names_the_public_gallery(authority: &str) -> bool {
    gallery_zone_of(authority).is_some()
}

/// `<authority>/<registry alias>` — `Registry$registryUri`, "The URI of a public registry. The
/// URI contains a universal prefix and the registry alias": the authority this registry is
/// published on ([`published_gallery_authority`]) scoped by the account's primary alias, which
/// is what makes the value name WHICH public registry a client is talking to.
pub fn registry_uri(gallery_authority: &str, registry_alias: &str) -> String {
    format!(
        "{}/{registry_alias}",
        gallery_authority.trim_end_matches('/')
    )
}

/// `<registry URI>/<repository name>` — the URI a client pushes the repository
/// `repository_name` to and pulls it from.
///
/// The repository's own name is appended to the registry's URI exactly as AWS appends it,
/// including any `a/b/c` namespacing the modelled `RepositoryName` pattern admits, so a
/// client composes the same tag, digest or registry path on what it was handed.
pub fn repository_uri(registry_uri: &str, repository_name: &str) -> String {
    format!("{registry_uri}/{repository_name}")
}

/// Whether `host` — a `host[:port]`, with or without a universal prefix written over it —
/// names an address THIS emulator answers on.
///
/// Part of the READING of a reference a client brings in, beside
/// [`names_the_public_gallery`]: a client may have dialled this emulator's own endpoint and
/// composed a reference on that address, and such a reference names this gallery as readily as
/// one written on the universal prefix, so a push and the pull that follows it agree however
/// the client spelled the registry.
///
/// Every reading is the tree's own, and each is an address this emulator really answers on:
/// the LOOPBACK interface the core binds its listeners on
/// (`service_common::data_plane_addressing::names_the_loopback_interface`, which admits every
/// spelling of that interface and every name under the zone RFC 6761 reserves for it), the
/// host of the base this emulator reports while it is served on no
/// port at all ([`::smithy_server_runtime::UNSERVED_URL_BASE`], a name RFC 6761 reserves so
/// nothing resolves it), and the interface an operator bound this emulator on
/// ([`::emulator_server::bind_address_from_env`]) — the last only when that bind names ONE
/// address, since a wildcard bind names every interface and so says nothing about which
/// registry a reference addresses. That last point is why
/// `service_common::data_plane_addressing::host_names_the_bound_interface` is not the reading
/// here: it admits ANY host on a wildcard bind, which is right for deciding whether a request
/// reached a socket of this emulator and wrong for deciding whose registry a reference names.
///
/// Any `:port` is removed first ([`::service_common::data_plane_addressing::host_only`]): a
/// client may have dialled this emulator's own socket and written its port into a reference,
/// and it is the host that says whose registry a reference addresses.
pub fn names_this_emulator(host: &str) -> bool {
    // A PUBLIC-REGISTRY authority is an address of this emulator exactly when the zone it is
    // served in is one — the fixed labels written over an address of this emulator
    // ([`address_under_the_universal_prefix`]) — while the gallery AWS serves and any other
    // registry's name are served in a zone that names nothing here.
    let host = address_under_the_universal_prefix(host);
    if ::service_common::data_plane_addressing::names_the_loopback_interface(host) {
        return true;
    }
    let unserved = ::service_common::data_plane_addressing::url_authority(
        ::smithy_server_runtime::UNSERVED_URL_BASE,
    );
    if host.eq_ignore_ascii_case(unserved) {
        return true;
    }
    let Ok(bound) = ::emulator_server::bind_address_from_env() else {
        return false;
    };
    !bound.is_unspecified()
        && host
            .trim_start_matches('[')
            .trim_end_matches(']')
            .parse::<::std::net::IpAddr>()
            .is_ok_and(|named| named == bound)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{default_registry_alias, GALLERY_HOST};

    /// The alias this emulator's registry is assigned, which the composition rows scope a
    /// registry URI by.
    fn alias() -> String {
        default_registry_alias(::engine::EMULATOR_ACCOUNT_ID)
    }

    /// RULE: the authority every URI this registry publishes carries is this gallery's own
    /// universal prefix — the fixed labels `public.ecr.` — written over the ZONE an address this
    /// emulator answers the gallery's registry API at is announced in, carrying that address's
    /// own PORT. Never the zone AWS serves its own gallery in, and never a bare `host:port`,
    /// which spells no registry at all.
    #[test]
    fn the_published_authority_is_the_gallery_prefix_over_the_served_address() {
        // The rows span the address forms the gallery's registry API is answered at: the loopback
        // literal the core binds by default, a bracketed IPv6 literal, the loopback name on
        // another port, a host an operator serves this emulator under, the base an emulator
        // served on no port at all reports, a base URL carrying its scheme, and an address
        // carrying the trailing root of one. The last column is whether this emulator's own
        // reading of an arriving reference recognises the published value as one of its own — the
        // loopback forms and the unserved base are, and a NAME an operator points a client at is
        // not, that reading admitting an operator's own interface by its bound address rather
        // than by its name (see [`names_this_emulator`]). The column is that reading's scope,
        // read back here so a change to it is visible on this rule too.
        // (case, the address the API is answered at, the authority published, read back)
        let rows: &[(&str, &str, &str, bool)] = &[
            (
                "the loopback literal the core binds",
                "127.0.0.1:9297",
                "public.ecr.localhost:9297",
                true,
            ),
            (
                "a bracketed IPv6 literal",
                "[::1]:41509",
                "public.ecr.localhost:41509",
                true,
            ),
            (
                "the loopback name on another port",
                "localhost:34731",
                "public.ecr.localhost:34731",
                true,
            ),
            (
                "a host an operator serves this emulator at",
                "emulator.example.test:8443",
                "public.ecr.emulator.example.test:8443",
                false,
            ),
            (
                // `smithy_server_runtime::UNSERVED_URL_BASE`, a host RFC 6761 reserves so that
                // nothing resolves it: such a process is served on no port, so the published
                // value carries none either.
                "the base an emulator served on no port reports",
                "emulator.invalid",
                "public.ecr.emulator.invalid",
                true,
            ),
            (
                "a base URL carrying its scheme",
                "https://127.0.0.1:9297",
                "public.ecr.localhost:9297",
                true,
            ),
            (
                "an address carrying the trailing root of a base URL",
                "127.0.0.1:9297/",
                "public.ecr.localhost:9297",
                true,
            ),
            (
                // A front door an operator reached under a public-registry name of their own:
                // the prefix is written over the address those labels stand over, so it is
                // written once rather than doubled.
                "an address already carrying the universal prefix",
                "public.ecr.emulator.example.test:8443",
                "public.ecr.emulator.example.test:8443",
                false,
            ),
        ];
        for (case, served_at, expected, read_back) in rows {
            let published = gallery_authority_served_at(served_at);
            assert_eq!(
                &published.as_str(),
                expected,
                "case {case:?}: expected the gallery prefix over the address {served_at:?} is \
                 answered at ({expected:?}), got {published:?}"
            );
            // An authority and nothing else: no scheme, no path and no userinfo, because a
            // client writes the value into an image reference and appends the alias-scoped path
            // to it. The PORT stays, being half of the address the client dials.
            assert!(
                !published.contains('/') && !published.contains('@'),
                "case {case:?}: expected a bare authority, got {published:?}"
            );
            // The universal prefix a consumer reads a public registry back from, over a
            // non-empty domain — and never the gallery AWS serves or any other host AWS
            // publishes its own endpoints at, since a client that followed one of those would
            // leave the emulated environment.
            assert_eq!(
                gallery_zone_of(&published).map(str::to_string),
                Some(::service_common::data_plane_addressing::announced_zone_of_authority(
                    address_under_the_universal_prefix(
                        ::service_common::data_plane_addressing::announced_uri_authority(served_at)
                    )
                )),
                "case {case:?}: expected the fixed labels over the announced zone of \
                 {served_at:?}, got {published:?}"
            );
            assert_ne!(
                published, GALLERY_HOST,
                "case {case:?}: expected no AWS gallery authority, got {published:?}"
            );
            assert!(
                !::service_common::data_plane_addressing::addresses_an_aws_endpoint(&published),
                "case {case:?}: expected no host AWS serves its own endpoints at, got \
                 {published:?}"
            );
            // The port of the address the API is answered at is kept, because it is half of what
            // a client dials.
            assert_eq!(
                ::service_common::data_plane_addressing::addressed_port(Some(&published)),
                ::service_common::data_plane_addressing::addressed_port(Some(
                    ::service_common::data_plane_addressing::announced_uri_authority(served_at)
                )),
                "case {case:?}: expected the port {served_at:?} is answered on, got {published:?}"
            );
            // And a reference composed on it is read back as naming THIS gallery: the prefix
            // makes it a public-registry reference whatever domain it stands over, and the alias
            // that follows says which public registry it names — which is the property that
            // keeps a push and the pull after it inside this process.
            assert_eq!(
                names_this_emulator(&published),
                *read_back,
                "case {case:?}: expected names_this_emulator to be {read_back}, got {published:?}"
            );
            let reference = format!("{published}/{}/team/app:latest", alias());
            assert!(
                super::super::gallery_pull::parse_gallery_reference(&reference).is_some(),
                "case {case:?}: expected {reference:?} to name this gallery"
            );
        }
    }

    #[test]
    fn a_reference_on_the_published_authority_is_this_gallerys_to_answer() {
        // Every consumer of a published URI inside this emulator resolves it through the one
        // reading of a container reference, which decides a pull from what this registry holds
        // rather than by connecting anywhere. So a reference composed on what was published —
        // the universal prefix over the domain this emulator is served in — is read as naming
        // this gallery, which is the property that keeps a push and the pull after it inside
        // the emulator, and so is one a client wrote by hand in AWS's own spelling.
        let published = gallery_authority_served_at("127.0.0.1:9297");
        let alias = alias();
        let rows = [
            ("the authority this registry publishes", published.clone()),
            (
                "the gallery AWS serves, as a hand-written reference spells it",
                GALLERY_HOST.to_string(),
            ),
            (
                "another address of this process a client dialled",
                "localhost:34731".to_string(),
            ),
            (
                "the fixed labels over an address of this process",
                gallery_host_in_zone(::service_common::data_plane_addressing::LOOPBACK_ZONE),
            ),
        ];
        for (case, authority) in rows {
            let reference = format!("{authority}/{alias}/team/app:latest");
            let parsed = super::super::gallery_pull::parse_gallery_reference(&reference)
                .unwrap_or_else(|| {
                    panic!("case {case:?}: expected {reference:?} to name this gallery")
                });
            assert_eq!(
                (
                    parsed.registry_alias.as_str(),
                    parsed.repository_name.as_str()
                ),
                (alias.as_str(), "team/app"),
                "case {case:?}: expected the alias and repository the reference names, got \
                 {parsed:?}"
            );
        }
        // A registry of somebody else's is still nothing this gallery answers for, whatever
        // this service publishes.
        for foreign in ["quay.io", "000000000000.dkr.ecr.us-east-1.amazonaws.com"] {
            let reference = format!("{foreign}/{alias}/team/app:latest");
            assert!(
                super::super::gallery_pull::parse_gallery_reference(&reference).is_none(),
                "case {foreign:?}: expected no reference into this gallery, got one"
            );
        }
    }

    #[test]
    fn the_gallery_aws_serves_is_named_by_the_fixed_labels_and_its_own_zone() {
        // The host AWS publishes the gallery at is the fixed prefix over AWS's own zone, so
        // the one reading of such an authority recognises it.
        let [public, ecr] = GALLERY_HOST_LABELS;
        assert_eq!(
            gallery_zone_of(GALLERY_HOST),
            Some(AWS_GALLERY_ZONE),
            "expected {GALLERY_HOST:?} to lead with {public}.{ecr}. and name its own zone"
        );
        assert!(
            names_the_public_gallery(GALLERY_HOST),
            "expected {GALLERY_HOST:?} to name a public registry"
        );
        // The one composer of such a host and the one reading of it are inverses, so the
        // gallery AWS serves is recognised however it is spelled.
        assert_eq!(
            gallery_host_in_zone(AWS_GALLERY_ZONE),
            GALLERY_HOST,
            "expected the composer to spell the gallery AWS serves"
        );
    }

    #[test]
    fn an_authority_that_names_no_public_registry_is_told_from_one_that_does() {
        // The rows span the authorities a container reference can carry: the gallery AWS
        // serves, another registry altogether, an Amazon ECR private registry host, and the
        // prefix written without a zone behind it.
        let cases: [(&str, bool); 8] = [
            (GALLERY_HOST, true),
            ("PUBLIC.ECR.AWS", true),
            ("public.ecr.gallery.example", true),
            ("public.ecr.aws:443", true),
            ("public.ecr.", false),
            ("public.ecr", false),
            ("000000000000.dkr.ecr.us-east-1.amazonaws.com", false),
            ("quay.io", false),
        ];
        for (authority, expected) in cases {
            let named = names_the_public_gallery(authority);
            assert_eq!(
                named, expected,
                "case {authority:?}: expected names_the_public_gallery to be {expected}, got \
                 {named}"
            );
        }
    }

    #[test]
    fn an_address_this_emulator_answers_on_is_told_from_one_it_does_not() {
        // The rows span the hosts a reference a client brings in can carry — the loopback
        // forms a core listener admits, with and without a port, the base the emulator reports
        // while it is served on no port at all, and those same addresses with the universal
        // prefix written over them — against the registry hosts a reference names instead: the
        // gallery AWS serves, a public-registry name served in somebody else's zone, another
        // registry altogether, and an Amazon ECR private registry host.
        let cases: [(&str, bool); 14] = [
            ("127.0.0.1:9297", true),
            ("127.0.0.1", true),
            ("127.3.2.1:8443", true),
            ("localhost:39355", true),
            ("[::1]:9297", true),
            ("emulator.invalid", true),
            ("public.ecr.localhost:9297", true),
            ("PUBLIC.ECR.LOCALHOST", true),
            ("public.ecr.emulator.invalid", true),
            (GALLERY_HOST, false),
            ("public.ecr.gallery.example", false),
            ("quay.io", false),
            ("000000000000.dkr.ecr.us-east-1.amazonaws.com", false),
            ("10.1.2.3:5000", false),
        ];
        for (host, expected) in cases {
            let answered = names_this_emulator(host);
            assert_eq!(
                answered, expected,
                "case {host:?}: expected names_this_emulator to be {expected}, got {answered}"
            );
        }
    }

    #[test]
    fn a_public_registry_name_reads_back_as_the_zone_it_was_composed_over() {
        // The READING side's inverse pair, which is what lets a reference a client wrote BY
        // HAND on a public-registry authority be recognised: the one composer of such a host
        // and the one reading of one answer each other. The rows span the zones such a name
        // can carry — AWS's own gallery zone, a zone of an operator's own, the loopback zone,
        // and a zone that merely carries those labels further in.
        let cases: [&str; 4] = [
            AWS_GALLERY_ZONE,
            "gallery.internal.example",
            ::service_common::data_plane_addressing::LOOPBACK_ZONE,
            "gallery.public.ecr.example",
        ];
        for zone in cases {
            let composed = gallery_host_in_zone(zone);
            assert_eq!(
                gallery_zone_of(&composed).map(str::to_string),
                Some(zone.to_string()),
                "case {zone:?}: expected {composed:?} to read back as {zone:?}"
            );
            assert!(
                names_the_public_gallery(&composed),
                "case {zone:?}: expected {composed:?} to name a public registry"
            );
        }
    }

    #[test]
    fn a_repository_uri_extends_the_registry_uri_it_is_held_in() {
        // The rows span what the composition generalises over: the address forms this emulator
        // is served at (a loopback literal with its port, a bracketed IPv6 literal, the
        // loopback name on another port), crossed with the repository-name forms the modelled
        // `RepositoryName` pattern admits — including the `a/b/c` namespacing it allows, which
        // is appended whole.
        let served = ["127.0.0.1:9297", "[::1]:41509", "localhost:34731"];
        let names = ["ab", "nginx", "team.app", "project-a/nginx-web-app"];
        let alias = alias();
        for served_at in served {
            let authority = gallery_authority_served_at(served_at);
            let authority = authority.as_str();
            let registry = registry_uri(authority, &alias);
            assert_eq!(
                registry,
                format!("{authority}/{alias}"),
                "case {served_at:?}: expected the published authority scoped by the alias, got \
                 {registry:?}"
            );
            for name in names {
                let uri = repository_uri(&registry, name);
                assert_eq!(
                    uri,
                    format!("{registry}/{name}"),
                    "case {served_at:?}/{name:?}: expected the repository URI under the registry \
                     URI, got {uri:?}"
                );
                // The authority half is what a client reads as the registry, and the rest is
                // the path it extends: the alias that says which public registry holds the
                // repository, then the repository's own name.
                let (dialled, path) = uri
                    .split_once('/')
                    .unwrap_or_else(|| panic!("case {name:?}: {uri:?} names no path"));
                assert_eq!(
                    dialled, authority,
                    "case {served_at:?}/{name:?}: expected the published authority first, got \
                     {dialled:?}"
                );
                assert!(
                    names_this_emulator(dialled),
                    "case {served_at:?}/{name:?}: expected a prefix over a domain this emulator \
                     answers on, got {dialled:?}"
                );
                assert_eq!(
                    path,
                    format!("{alias}/{name}"),
                    "case {served_at:?}/{name:?}: expected the alias-scoped repository path, got \
                     {path:?}"
                );
                // A reference composed on what was published reads back as naming this gallery,
                // which is what keeps a pull working.
                let reference = format!("{uri}:latest");
                let parsed = super::super::gallery_pull::parse_gallery_reference(&reference)
                    .unwrap_or_else(|| {
                        panic!("case {served_at:?}/{name:?}: expected {reference:?} to name this \
                                gallery")
                    });
                assert_eq!(
                    (parsed.registry_alias.as_str(), parsed.repository_name.as_str()),
                    (alias.as_str(), name),
                    "case {served_at:?}/{name:?}: expected the alias and repository the URI \
                     names, got {parsed:?}"
                );
            }
        }
    }
}
