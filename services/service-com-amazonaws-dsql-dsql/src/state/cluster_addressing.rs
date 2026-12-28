// SPDX-License-Identifier: CC0-1.0

//! WHERE a cluster's connection endpoints are ANNOUNCED — the value `CreateCluster`
//! publishes and every read of that cluster reports, and the VPC connection endpoint
//! `GetVpcEndpointServiceName` reports beside the endpoint service's name.
//!
//! `Endpoint` is "The connection endpoint for the created cluster"
//! (`smithy_query(query="operation", operation="CreateCluster")`) and `ClusterVpcEndpoint`
//! is "The VPC connection endpoint for the cluster": neither is a label a client only reads,
//! but a host it then DIALS to reach that cluster's data plane. So neither may name anything
//! outside this emulator — a name in a zone Amazon Web Services publishes its own endpoints
//! in ([`addressing::AWS_ENDPOINT_DNS_SUFFIXES`]) resolves nowhere near this process or,
//! worse, at genuine infrastructure, so a client handed one leaves the emulated environment
//! carrying the credentials it holds and reaches no cluster at all.
//!
//! The two members answer two DIFFERENT questions, so they carry two readings:
//!
//! * the cluster's own `endpoint` is the host of the one endpoint this process answers its
//!   whole surface at ([`addressing::announced_dns_host`], [`cluster_endpoint`]) — the member
//!   carries no port, so a client completes it with the database's own, and the address it
//!   dials has to be one this process is reached at;
//! * the cluster's VPC CONNECTION endpoint is a name of the CLUSTER's own
//!   ([`cluster_vpc_endpoint`]): the private name a client in a VPC resolves and dials to
//!   reach THAT one cluster, which Amazon Web Services publishes as
//!   `{identifier}.dsql-{endpoint-service-suffix}.{region}.on.aws` and this process publishes
//!   under the zone it may announce a name of its own in
//!   ([`addressing::announced_zone_of_authority`], never a zone Amazon Web Services serves).
//!   One address shared by every cluster of a deployment answers no part of that question: a
//!   client keys its connection configuration by this name, presigns an auth token against it
//!   and routes by it, and two clusters reported under one host cannot be told apart at all.
//!
//! A per-cluster name is one this deployment ANSWERS at, not a label prepended to a zone
//! nothing resolves: its leading labels are the cluster's, and its zone is the one the
//! interface the core binds every listener on owns — RFC 6761 reserves `localhost` AND "any
//! names falling within '.localhost.'" for that interface, which is this tree's own reading of
//! which hosts name it ([`addressing::names_the_loopback_interface`]). The name is recorded,
//! completed with the port a PostgreSQL client dials, as one more address the cluster's own
//! data plane answers at ([`crate::state::cluster_data_plane`], over
//! `service_common::dialable_data_planes`), so a client of this emulator that takes the
//! published name and connects to it reaches the cluster the name is about and no other.
//!
//! Neither value carries a scheme, a path or a PORT, which is all `Endpoint`'s and
//! `ClusterVpcEndpoint`'s `^[a-zA-Z0-9.-]+$` admit ([`is_endpoint_host`]) — so a client dials
//! either on the database's own port, exactly as it does the name Amazon Web Services
//! publishes. WHICH port the core assigned a cluster's listener is read off the plane the
//! store holds beside the cluster record
//! ([`crate::state::ClusterDataPlane::served_endpoint`]), since no member of either reply can
//! carry one.
//!
//! What neither host carries is the endpoint service's NAME: which endpoint service fronts a
//! cluster is `com.amazonaws.{region}.dsql-{suffix}` and not a host at all
//! ([`crate::state::vpc_endpoint_service_name`]), read off the same stored suffix the VPC
//! connection name carries, so the two members of one reply agree about the cluster.
//!
//! Nothing of a REQUEST moves either answer: where this emulator is served is a property of
//! the PROCESS, and which cluster a reply is about is read off the STORE — so the address the
//! create publishes and the address every later read reports cannot drift from one another.

use ::service_common::data_plane_addressing as addressing;

/// The DNS name a cluster's own data-plane endpoint is announced at, for the emulator serving
/// `ctx`: the host of the one endpoint this process answers on, with no port and no path
/// ([`announced_host`]).
///
/// The reading for the address of the cluster's own DATA PLANE — `CreateCluster`'s and
/// `GetCluster`'s `endpoint`, the host a client opens a database session on — so the address
/// the create publishes cannot drift onto one this process does not answer on. A cluster's VPC
/// CONNECTION endpoint is a name of the cluster's own, composed in the zone this host stands
/// in ([`cluster_vpc_endpoint`]).
///
/// What it is read from is the tree's one statement of where this emulator answers
/// ([`::smithy_server_runtime::OperationContext::endpoint`], "the base URL a later request
/// addresses… Callers send normally signed requests to it"), so this service states no
/// second rule for it.
#[must_use]
pub fn cluster_endpoint(ctx: &::smithy_server_runtime::OperationContext<'_>) -> String {
    announced_host(ctx.endpoint().as_str())
}

/// The host a cluster is announced at for an emulator whose own endpoint is `served_base`:
/// the host of the endpoint this process answers on, with no port, because the member carries
/// a name a client dials on the database's own port rather than an address carrying one.
///
/// The workspace's one reading of that question
/// ([`addressing::announced_dns_host`]): an emulator that is served on no endpoint at all (one
/// embedded in another process, whose base names a host RFC 6761 reserves against resolution),
/// and one reached at an address no client can dial a cluster at (a bracketed IPv6 literal,
/// which no hostname member can carry, or a wildcard address naming no one interface), announce
/// the loopback zone instead ([`addressing::LOOPBACK_ZONE`]) — the interface the core binds its
/// listeners on, and the only name left that leads back here.
#[must_use]
pub fn announced_host(served_base: &str) -> String {
    addressing::announced_dns_host(served_base)
}

/// Whether `value` is a host `Endpoint`'s `^[a-zA-Z0-9.-]+$` admits
/// (`smithy_query(query="shape", shape="Endpoint")`), which `ClusterVpcEndpoint` — the member
/// `GetVpcEndpointServiceName` reports a cluster's VPC connection endpoint in — declares too.
#[must_use]
pub fn is_endpoint_host(value: &str) -> bool {
    !value.is_empty()
        && value
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || matches!(character, '.' | '-'))
}

/// The VPC CONNECTION endpoint of the cluster `identifier`, whose endpoint service carries
/// `endpoint_service_suffix` in `region`, for the emulator serving `ctx`.
///
/// `ClusterVpcEndpoint` is "The VPC connection endpoint for the cluster"
/// (`smithy_query(query="doc", shape="GetVpcEndpointServiceNameOutput",
/// member="clusterVpcEndpoint")`): the private name a client in a VPC resolves and then DIALS
/// to reach THAT cluster, so it is a name of the cluster's own and not an address every
/// cluster of this deployment shares ([`vpc_endpoint_host`]).
///
/// Every label of it is read off the stored cluster — its identifier, the endpoint-service
/// suffix it was minted with (the same one the `serviceName` beside this member carries) and
/// the Region of its ARN — so two reads of one cluster report one name, two clusters never
/// report one name, and nothing of the request moves either.
#[must_use]
pub fn cluster_vpc_endpoint(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    identifier: &str,
    region: &str,
    endpoint_service_suffix: &str,
) -> String {
    vpc_endpoint_host(
        ctx.endpoint().as_str(),
        identifier,
        region,
        endpoint_service_suffix,
    )
}

/// The per-cluster VPC connection name for an emulator whose own endpoint is `served_base`:
/// `{identifier}.dsql-{suffix}.{region}` under the zone this emulator may announce a name of
/// its own in.
///
/// The SHAPE is the one Amazon Web Services publishes — the cluster's identifier as the
/// leading DNS label, the `dsql-` label carrying that cluster's endpoint-service suffix, and
/// the cluster's Region — because that shape is what a client reads the name as: it keys
/// connection configuration by it, presigns an auth token against it and routes by it, all of
/// which need the name to be the CLUSTER's.
///
/// The ZONE is this deployment's and never Amazon Web Services' own
/// ([`addressing::announced_zone_of_authority`], which answers the host of the endpoint this
/// process is served at, or the zone RFC 6761 reserves for the loopback interface the core
/// binds its listeners on when that endpoint names an address literal, a host Amazon Web
/// Services publishes its own endpoints at, or no endpoint at all): a name in a zone Amazon
/// Web Services serves resolves nowhere near this process or, worse, at genuine
/// infrastructure, and a client handed one leaves the emulated environment carrying the
/// credentials it holds.
///
/// Each label is written as ONE DNS label ([`addressing::dns_label`]), so the result satisfies
/// `ClusterVpcEndpoint`'s `^[a-zA-Z0-9.-]+$` ([`is_endpoint_host`]) whatever a stored cluster
/// carries.
#[must_use]
pub fn vpc_endpoint_host(
    served_base: &str,
    identifier: &str,
    region: &str,
    endpoint_service_suffix: &str,
) -> String {
    let zone = addressing::announced_zone_of_authority(&announced_host(served_base));
    let cluster = addressing::dns_label(identifier);
    let service = addressing::dns_label(endpoint_service_suffix);
    let region = addressing::dns_label(region);
    format!("{cluster}.dsql-{service}.{region}.{zone}")
}

/// Whether `host` is an address this emulator can ANNOUNCE for a client to dial: a host
/// `ClusterVpcEndpoint`'s and `Endpoint`'s pattern admits ([`is_endpoint_host`]), naming
/// neither an endpoint of Amazon Web Services' own nor every interface at once.
///
/// The workspace's one reading of that question
/// ([`addressing::is_announceable_host`]), which admits exactly the hosts those patterns do: a
/// wildcard bind (`0.0.0.0`, `::`) is the address of no single interface, so it is the one
/// address literal a listener reports that names nowhere to connect to.
#[must_use]
pub fn is_dialable_host(host: &str) -> bool {
    addressing::is_announceable_host(host)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A cluster identifier of the form `ClusterId`'s `^[a-z0-9]{26}$` admits, and another, so
    /// no row below depends on one draw.
    const FIRST_CLUSTER: &str = "01m93hacn8xtx3p0wr6fwq7r0x";
    const SECOND_CLUSTER: &str = "abcdefghijklmnopqrstuvwxyz";

    /// RULE: the announced host is the host this emulator is served at, whatever form its
    /// endpoint takes — never a port, a scheme, a host no hostname member can carry, or a
    /// host Amazon Web Services publishes its own endpoints at.
    ///
    /// The rows span the forms an endpoint base takes: a loopback literal with a port, a
    /// name with another port, a name with no port, a routable address, a wildcard address
    /// (which names no one interface), a bracketed IPv6 literal (which no hostname member can
    /// carry), the base of an emulator served on no port at all, and a base in a zone Amazon
    /// Web Services serves.
    #[test]
    fn the_announced_host_is_the_host_this_emulator_is_served_at() {
        let loopback = addressing::LOOPBACK_ZONE;
        // (case, the base this emulator is served at, the host it announces)
        let rows: &[(&str, &str, &str)] = &[
            ("a loopback literal", "https://127.0.0.1:9297", "127.0.0.1"),
            ("a name with a port", "https://localhost:39355", "localhost"),
            ("a name with no port", "https://emulator-host", "emulator-host"),
            ("a routable address", "https://198.51.100.7:8443", "198.51.100.7"),
            ("a wildcard address", "https://0.0.0.0:9297", loopback),
            ("a bracketed IPv6 literal", "https://[::1]:8443", loopback),
            (
                "an emulator served on no port",
                ::smithy_server_runtime::UNSERVED_URL_BASE,
                loopback,
            ),
            (
                "a base in a zone Amazon Web Services serves",
                "https://dsql.us-west-2.on.aws",
                loopback,
            ),
        ];
        for (case, base, want) in rows {
            let announced = announced_host(base);
            assert_eq!(
                announced, *want,
                "case {case:?}: expected {want:?}, got {announced:?}"
            );
            assert!(
                is_endpoint_host(&announced),
                "case {case:?}: {announced:?} must satisfy Endpoint's pattern"
            );
        }
    }

    /// RULE: `Endpoint`'s pattern admits a hostname and nothing else — not a port, not a
    /// scheme, not a path, and not the brackets an IPv6 literal is written in.
    #[test]
    fn the_endpoint_pattern_admits_a_hostname_and_nothing_else() {
        // (case, the value, whether the pattern admits it)
        let rows: &[(&str, &str, bool)] = &[
            ("a loopback literal", "127.0.0.1", true),
            ("the loopback zone", "localhost", true),
            ("a hyphenated name", "emulator-host.internal", true),
            ("a host carrying a port", "127.0.0.1:9297", false),
            ("a bracketed IPv6 literal", "[::1]", false),
            ("a URL", "https://127.0.0.1:9297", false),
            ("a host carrying userinfo", "user@127.0.0.1", false),
            ("nothing at all", "", false),
        ];
        for (case, value, want) in rows {
            let admitted = is_endpoint_host(value);
            assert_eq!(
                admitted, *want,
                "case {case:?}: expected {want:?} for {value:?}, got {admitted:?}"
            );
        }
    }

    /// RULE: a cluster's VPC CONNECTION endpoint is a name of THAT cluster's own — its
    /// identifier as the leading DNS label, then the `dsql-` label of its endpoint service and
    /// its Region — composed in the zone this deployment answers in, never in one Amazon Web
    /// Services serves.
    ///
    /// The rows span what the reading generalises over: the base this emulator is served at
    /// (an address literal, a name an operator serves it under, a wildcard bind, a bracketed
    /// IPv6 literal, no endpoint at all, and a base in a zone Amazon Web Services serves), the
    /// cluster, its Region and its endpoint-service suffix.
    #[test]
    fn a_clusters_vpc_endpoint_is_a_name_of_that_cluster() {
        let loopback = addressing::LOOPBACK_ZONE;
        // (case, the base this emulator is served at, the zone it composes a name in)
        let bases: &[(&str, &str, &str)] = &[
            ("a loopback literal", "https://127.0.0.1:9297", loopback),
            ("the loopback name", "https://localhost:39355", loopback),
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
                "https://dsql.us-west-2.on.aws",
                loopback,
            ),
        ];
        // (the cluster, its Region, the endpoint-service suffix it was minted with)
        let clusters: &[(&str, &str, &str)] = &[
            (FIRST_CLUSTER, "us-east-1", "r0hc"),
            (SECOND_CLUSTER, "ap-southeast-2", "7cwu"),
            (FIRST_CLUSTER, "eu-west-1", "r0hc"),
        ];
        for (base_case, base, zone) in bases {
            let mut reported: Vec<(String, String)> = Vec::new();
            for (identifier, region, suffix) in clusters {
                let case = format!("{base_case} ({base}) / {identifier} in {region}");
                let name = vpc_endpoint_host(base, identifier, region, suffix);
                let want = format!("{identifier}.dsql-{suffix}.{region}.{zone}");
                assert_eq!(name, want, "case {case:?}: expected {want:?}, got {name:?}");
                assert!(
                    name.starts_with(&format!("{identifier}.")),
                    "case {case:?}: the leading label must be the cluster's identifier, got \
                     {name:?}"
                );
                assert!(
                    is_endpoint_host(&name),
                    "case {case:?}: {name:?} must satisfy ClusterVpcEndpoint's pattern"
                );
                assert!(
                    !addressing::addresses_an_aws_endpoint(&name),
                    "case {case:?}: {name:?} must name no endpoint of Amazon Web Services' own"
                );
                // A name composed in the zone the core's listeners are bound in resolves to
                // that interface, which is what leads a client that resolves it back here.
                if zone == &loopback {
                    assert!(
                        addressing::names_the_loopback_interface(&name),
                        "case {case:?}: {name:?} must name the interface the core binds its \
                         listeners on"
                    );
                }
                reported.push((format!("{identifier} in {region}"), name));
            }
            // No two clusters of one deployment are reported under one name: a client tells
            // them apart by this value alone.
            for (index, (which, name)) in reported.iter().enumerate() {
                for (other, other_name) in reported.iter().skip(index + 1) {
                    assert_ne!(
                        name, other_name,
                        "case {base_case:?}: {which} and {other} must report two names, got \
                         {name:?} twice"
                    );
                }
            }
        }
    }

    /// RULE: an address this emulator may announce for a client to dial is one the member's
    /// pattern admits, that names no endpoint of Amazon Web Services' own and that names one
    /// interface rather than every interface at once.
    #[test]
    fn only_an_address_a_client_can_dial_is_announced() {
        // (case, the value, whether it may be announced)
        let rows: &[(&str, &str, bool)] = &[
            ("a loopback literal", "127.0.0.1", true),
            ("the loopback zone", "localhost", true),
            ("a routable address", "198.51.100.7", true),
            ("the IPv4 wildcard bind", "0.0.0.0", false),
            ("the IPv6 wildcard bind", "::", false),
            ("a bracketed IPv6 literal", "[::1]", false),
            ("a host carrying a port", "127.0.0.1:9297", false),
            ("an endpoint of Amazon Web Services' own", "dsql.us-west-2.on.aws", false),
            ("nothing at all", "", false),
        ];
        for (case, value, want) in rows {
            let announceable = is_dialable_host(value);
            assert_eq!(
                announceable, *want,
                "case {case:?}: expected {want:?} for {value:?}, got {announceable:?}"
            );
        }
    }
}
