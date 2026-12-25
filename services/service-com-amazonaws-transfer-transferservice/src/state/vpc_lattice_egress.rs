// SPDX-License-Identifier: CC0-1.0

//! The SFTP server a connector whose egress is VPC LATTICE reaches, resolved through the
//! resource configuration its `EgressConfig` names.
//!
//! A connector routes its traffic one of two ways, and `EgressConfig` is what says which:
//! `SERVICE_MANAGED` egress reaches the endpoint the connector's `Url` names, while
//! `VPC_LATTICE` egress "routes traffic through customer VPCs using VPC Lattice" and
//! carries NO `Url` at all — its target is the "ARN of the VPC_LATTICE Resource
//! Configuration that defines the target SFTP server location", with a `PortNumber` that
//! "must match the port on which the target SFTP server is listening". So for such a
//! connector the address of the SFTP server is held by two OTHER services, and this module
//! asks each of them for its own half over the in-process callback:
//!
//! 1. VPC Lattice owns the resource configuration: it answers which address the
//!    configuration points at (`resourceConfigurationDefinition`), which TCP ports a
//!    consumer may reach it on (`portRanges`) and whether it is serving at all (`status`);
//! 2. Amazon EC2 owns the endpoint network interfaces: it answers which interface holds
//!    that private address, and which VPC endpoint that interface serves — and the VPC
//!    endpoint of a server hosted in the caller's VPC is the one this service placed for
//!    it ([`super::managed_vpc_endpoint`]), which is how the address resolves back to a
//!    `ServerId`.
//!
//! Nothing is resolved from the connector's own record beyond the ARN and the port it
//! carries: a target this emulator reports a host key for is a server whose endpoint
//! really holds the address the configuration names, so a configuration pointing anywhere
//! else resolves to no server and the connection to it is refused.
//!
//! Nothing here holds this service's store: the candidate servers are read out under the
//! lock by the caller and passed in, so no peer service is asked behind a lock.

use crate::ops::types::ConnectorVpcLatticeEgressConfig;

/// The ARN namespace of the service that owns a resource configuration, as
/// `ResourceConfigurationArn`'s modelled pattern spells it
/// (`^arn:[a-z0-9\-]+:vpc-lattice:...:resourceconfiguration/rcfg-[0-9a-z]{17}$`): the
/// Region of that ARN is the Region the configuration is read in.
const VPC_LATTICE_VENDOR: &str = "vpc-lattice";

/// The `status` a resource configuration a consumer can reach has:
/// `ResourceConfigurationStatus`' `ACTIVE`. One still being created, updated or deleted,
/// or one whose create failed, is not serving the address it names.
const RESOURCE_CONFIGURATION_ACTIVE: &str = "ACTIVE";

/// One server of this account and the VPC endpoint it is reached through — the pair the
/// address resolution below matches an endpoint network interface against.
///
/// Read out of this service's own store by the caller (with the lock held) and handed over,
/// because the peer services are asked with no lock held.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EndpointedServer {
    pub server_id: String,
    /// The `VpcEndpointId` the server is reached through: the endpoint this service placed
    /// for a server hosted in the caller's VPC, or the one a `VPC_ENDPOINT` server names
    /// itself — the same id a description of the server reports
    /// ([`super::reported_endpoint_details`]).
    pub vpc_endpoint_id: String,
}

/// The `ServerId` of the Transfer Family server a `VPC_LATTICE` connector's egress reaches,
/// when its resource configuration points at one.
///
/// `port` is the TCP port the connector reaches the target on, already resolved to its
/// documented default; it has to be one the configuration admits ("the TCP port ranges that a
/// consumer can use to access a resource configuration"). Whether the SERVER found is
/// listening on that port is the caller's check, because that is a property of the server
/// rather than of the configuration ([`super::sftp_target`] makes it for both egresses).
///
/// `request_region` is the Region the calling request was signed for, which is where the
/// peers are asked when the ARN carries no Region label of its own.
pub async fn target_server_id(
    callback: &::smithy_server_runtime::EmbeddedEmulator,
    request_region: &str,
    egress: &ConnectorVpcLatticeEgressConfig,
    port: i32,
    candidates: &[EndpointedServer],
) -> Option<String> {
    let arn = egress.resource_configuration_arn.as_str();
    // The Region ends up in the authority of the endpoint URL each peer is addressed at, so
    // it is read as a Region LABEL rather than interpolated as given: a value carrying a host
    // or path delimiter would name an authority a caller chose, and names no peer of this
    // emulator at all.
    let region = ::service_common::arn::region_of(arn, VPC_LATTICE_VENDOR)
        .or_else(|| ::service_common::arn::region_label(request_region))?
        .to_string();
    let configuration = read_resource_configuration(callback, &region, arn).await?;

    // A configuration that is not serving points at nothing a consumer can reach.
    if configuration.status.as_deref() != Some(RESOURCE_CONFIGURATION_ACTIVE) {
        return None;
    }
    if !port_is_reachable(&configuration.port_ranges, port) {
        return None;
    }

    match configuration.target {
        // An address of a VPC: the interface holding it says which endpoint — and so which
        // server — is listening there.
        Target::Address(address) => {
            server_at_address(callback, &region, &address, candidates).await
        }
        // A domain name: the server a Transfer Family endpoint host names, read the same way
        // a connector's `Url` is.
        Target::DomainName(domain_name) => super::sftp_target::endpoint_server_id(&domain_name),
    }
}

/// WHERE one resource configuration points, as this service can read it.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Target {
    /// `ipResource.ipAddress`: "a single resource" reached at that address.
    Address(String),
    /// `dnsResource.domainName`: a resource reached at that name.
    DomainName(String),
}

/// One resource configuration, as much of it as a target resolution reads.
#[derive(Debug, Clone, PartialEq, Eq)]
struct ResourceConfiguration {
    status: Option<String>,
    port_ranges: Vec<String>,
    target: Target,
}

/// Read the resource configuration `arn` names out of VPC Lattice — `None` when that
/// service holds none under the ARN, or holds one this service cannot read a target out of
/// (one naming an Amazon Web Services resource or a network segment rather than an address
/// or a name).
async fn read_resource_configuration(
    callback: &::smithy_server_runtime::EmbeddedEmulator,
    region: &str,
    arn: &str,
) -> Option<ResourceConfiguration> {
    let answer = vpc_lattice_client(callback, region)
        .get_resource_configuration()
        .resource_configuration_identifier(arn)
        .send()
        .await;
    let configuration = match answer {
        Ok(configuration) => configuration,
        Err(error) => {
            // Visible to an operator: the connector's test reports an endpoint it could not
            // open a connection to, and this is what says which answer the lookup got.
            ::tracing::info!(
                error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                "the VPC Lattice resource configuration a connector names could not be read"
            );
            return None;
        }
    };
    let target = match configuration.resource_configuration_definition() {
        Some(::aws_sdk_vpclattice::types::ResourceConfigurationDefinition::IpResource(
            ip_resource,
        )) => ip_resource.ip_address().map(|address| Target::Address(address.to_string())),
        Some(::aws_sdk_vpclattice::types::ResourceConfigurationDefinition::DnsResource(
            dns_resource,
        )) => dns_resource
            .domain_name()
            .map(|domain_name| Target::DomainName(domain_name.to_string())),
        _ => None,
    }?;
    Some(ResourceConfiguration {
        status: configuration
            .status()
            .map(|status| status.as_str().to_string()),
        port_ranges: configuration.port_ranges().to_vec(),
        target,
    })
}

/// Whether `port` is one of the ports `port_ranges` admits.
///
/// An entry is one port or a `<first>-<last>` span, the grammar `PortRange`'s modelled
/// pattern `^((\d{1,5}\-\d{1,5})|(\d+))$` states; a configuration carrying NO ranges
/// restricts none, which is what the member's absence means.
fn port_is_reachable(port_ranges: &[String], port: i32) -> bool {
    if port_ranges.is_empty() {
        return true;
    }
    port_ranges.iter().any(|entry| {
        let (first, last) = entry.split_once('-').unwrap_or((entry, entry));
        match (first.trim().parse::<i32>(), last.trim().parse::<i32>()) {
            (Ok(first), Ok(last)) => (first..=last).contains(&port),
            _ => false,
        }
    })
}

/// The `ServerId` of the candidate server whose VPC endpoint holds the private address
/// `address`, asked of the service that owns both the interfaces and the endpoints.
///
/// Two asks, and no walk of either service's store: the interfaces AT that address, and the
/// endpoints of the candidate servers — the server is the one whose endpoint is served by an
/// interface holding the address.
async fn server_at_address(
    callback: &::smithy_server_runtime::EmbeddedEmulator,
    region: &str,
    address: &str,
    candidates: &[EndpointedServer],
) -> Option<String> {
    if candidates.is_empty() {
        return None;
    }
    let client = super::managed_vpc_endpoint::ec2_client_for(callback, region);
    let interfaces = client
        .describe_network_interfaces()
        .filters(
            ::aws_sdk_ec2::types::Filter::builder()
                .name("private-ip-address")
                .values(address)
                .build(),
        )
        .send()
        .await;
    let interface_ids: Vec<String> = match interfaces {
        Ok(answer) => answer
            .network_interfaces
            .unwrap_or_default()
            .into_iter()
            .filter_map(|interface| interface.network_interface_id)
            .collect(),
        Err(error) => {
            unresolved(&::aws_smithy_types::error::display::DisplayErrorContext(&error).to_string());
            return None;
        }
    };
    if interface_ids.is_empty() {
        return None;
    }

    // Asked as a FILTER rather than by id, so an endpoint EC2 no longer holds is an absent
    // row instead of a failure of the whole lookup.
    let endpoints = client
        .describe_vpc_endpoints()
        .filters(
            ::aws_sdk_ec2::types::Filter::builder()
                .name("vpc-endpoint-id")
                .set_values(Some(
                    candidates
                        .iter()
                        .map(|candidate| candidate.vpc_endpoint_id.clone())
                        .collect(),
                ))
                .build(),
        )
        .send()
        .await;
    let endpoints = match endpoints {
        Ok(answer) => answer.vpc_endpoints.unwrap_or_default(),
        Err(error) => {
            unresolved(&::aws_smithy_types::error::display::DisplayErrorContext(&error).to_string());
            return None;
        }
    };
    let serving = endpoints.into_iter().find(|endpoint| {
        endpoint
            .network_interface_ids()
            .iter()
            .any(|held| interface_ids.iter().any(|at_address| held == at_address))
    })?;
    let endpoint_id = serving.vpc_endpoint_id?;
    candidates
        .iter()
        .find(|candidate| candidate.vpc_endpoint_id == endpoint_id)
        .map(|candidate| candidate.server_id.clone())
}

/// Trace an address this emulator could not resolve to an endpoint of a server, which
/// leaves the connector's connection refused with no host key (see the module docs).
fn unresolved(why: &str) {
    ::tracing::info!(
        why = %why,
        "the address a connector's VPC Lattice resource configuration names could not be \
         resolved in Amazon EC2"
    );
}

/// A VPC Lattice client over the IN-PROCESS callback into this same emulator: the resource
/// configuration a connector names is one this emulator holds, so the lookup never leaves
/// the process.
///
/// Everything a network client needs and this one cannot have is disabled, on the same
/// basis as every other peer client of this crate: the callback transport is given no sleep
/// implementation, and there is nothing behind it to retry.
fn vpc_lattice_client(
    callback: &::smithy_server_runtime::EmbeddedEmulator,
    region: &str,
) -> ::aws_sdk_vpclattice::Client {
    let config = ::aws_sdk_vpclattice::Config::builder()
        .behavior_version(::aws_sdk_vpclattice::config::BehaviorVersion::latest())
        .region(::aws_sdk_vpclattice::config::Region::new(
            region.to_string(),
        ))
        .endpoint_url(format!("https://vpc-lattice.{region}.amazonaws.com"))
        .credentials_provider(callback.aws_credentials_provider())
        .http_client(callback.http_client())
        .retry_config(::aws_sdk_vpclattice::config::retry::RetryConfig::disabled())
        .timeout_config(::aws_sdk_vpclattice::config::timeout::TimeoutConfig::disabled())
        .identity_cache(::aws_sdk_vpclattice::config::IdentityCache::no_cache())
        .stalled_stream_protection(
            ::aws_sdk_vpclattice::config::StalledStreamProtectionConfig::disabled(),
        )
        .build();
    ::aws_sdk_vpclattice::Client::from_conf(config)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the ports a consumer may reach a resource configuration on are the ones its
    /// `portRanges` name, where an entry is one port or a `<first>-<last>` span, and a
    /// configuration naming no range restricts no port.
    ///
    /// The rows span the forms the member's grammar admits — a single port, a span, several
    /// entries, the published bounds of a port (1 and 65535) and one past each end — rather
    /// than the one entry a recorded configuration carried.
    #[test]
    fn the_configurations_port_ranges_decide_which_port_is_reachable() {
        // (case, the portRanges entries, the port, whether it is reachable)
        let rows: [(&str, &[&str], i32, bool); 12] = [
            ("no ranges at all restricts nothing", &[], 22, true),
            ("a single port, named", &["22"], 22, true),
            ("a single port, another port asked for", &["22"], 2222, false),
            ("a span covering the port", &["20-30"], 22, true),
            ("a span below the port", &["20-21"], 22, false),
            ("a span above the port", &["23-30"], 22, false),
            ("the first port of a span", &["22-30"], 22, true),
            ("the last port of a span", &["1-22"], 22, true),
            ("several entries, the last covering it", &["80", "443", "20-30"], 22, true),
            ("several entries, none covering it", &["80", "443", "20-21"], 22, false),
            ("the whole port space", &["1-65535"], 65_535, true),
            ("an entry that names no ports at all", &["ssh"], 22, false),
        ];
        for (case, entries, port, expected) in rows {
            let port_ranges: Vec<String> = entries.iter().map(|entry| (*entry).to_string()).collect();
            let reachable = port_is_reachable(&port_ranges, port);
            assert_eq!(
                reachable, expected,
                "case {case:?}: expected port {port} reachable {expected}, got {reachable}"
            );
        }
    }
}
