// SPDX-License-Identifier: CC0-1.0

//! The VPC endpoint a server hosted in the caller's own virtual private cloud is reached
//! through, created in the service that OWNS VPC endpoints.
//!
//! `EndpointType` is "the type of endpoint that you want your server to use. You can choose to
//! make your server's endpoint publicly accessible (`PUBLIC`) or host it inside your VPC"; a
//! server hosted inside the VPC the request names is reached through an INTERFACE VPC endpoint
//! that the service places in that VPC on the caller's behalf, and `EndpointDetails` reports
//! its id as `VpcEndpointId`. That endpoint is not a record of this service: it is Amazon EC2's
//! resource, which is why `EndpointDetails$SecurityGroupIds` sends a client to EC2 for the
//! groups on it — "security groups are managed at the VPC endpoint level and can be modified
//! outside of the Transfer Family service. To retrieve current security group information, use
//! the EC2 `DescribeVpcEndpoints` API with the `VpcEndpointId` returned in the response". An id
//! this service reported for an endpoint EC2 does not hold would make that sentence false, so
//! the id reported is the one EC2 answered a create with and nothing is minted here.
//!
//! The ask goes over the in-process callback
//! ([`smithy_server_runtime::OperationContext::callback`]), the seam every service of this
//! emulator reaches another one through: this crate names no other service's crate, no socket
//! is opened, no host name is resolved and nothing leaves the process. The credentials are the
//! callback's own, which sign the hop and never appear in a response.
//!
//! The endpoint connects to the CELL of the Transfer Family server plane's endpoint service
//! that serves this server ([`server_endpoint_service_name`]) — the plane a file-transfer
//! client's connection to a server terminates on, which Amazon EC2 publishes in each Region
//! under the service's own name, with the cell serving one resource named after it. It carries
//! no private DNS: a server is reached at the public name of its own `ServerId`, and no private
//! hosted zone of the endpoint service is associated for it.
//!
//! An ask that answers no endpoint is one this emulator could not make — there is no Amazon EC2
//! in this process — or one EC2 refused, because the account holds no VPC or subnet by the ids
//! the request names, or none of them can hold an endpoint interface. Nothing of this service
//! is refused on that answer: the server is created as asked, and reports no `VpcEndpointId`,
//! because there is no endpoint to report rather than one in a VPC nobody confirmed. The
//! attempt is traced at `warn`.
//!
//! Nothing here holds this service's store: every function takes the values it needs and is
//! awaited with NO guard held, so an endpoint is never created or deleted behind a lock.

use ::std::collections::BTreeSet;

use super::{EndpointDetails, ENDPOINT_TYPE_VPC};

/// The label Amazon EC2 publishes the Transfer Family SERVER plane's endpoint service under,
/// within `com.amazonaws.<region>.<label>`: the plane a file-transfer client connects to,
/// published beside the `transfer` one of this API.
const SERVER_ENDPOINT_SERVICE_LABEL: &str = "transfer.server";

/// The `VpcEndpointType` a server's endpoint is created as: an INTERFACE endpoint, the type
/// reached through endpoint network interfaces in subnets — which is what hosting a server in
/// the caller's subnets means.
const SERVER_ENDPOINT_TYPE: ::aws_sdk_ec2::types::VpcEndpointType =
    ::aws_sdk_ec2::types::VpcEndpointType::Interface;

/// How many CELLS the server plane of a Region is partitioned into.
///
/// A server is served by ONE cell of the plane, and the endpoint placed for it connects to that
/// cell rather than to the plane as a whole — which is why a recorded `DescribeVpcEndpoints`
/// reports such an endpoint's `ServiceName` as the plane's name followed by a cell number. The
/// count is the service's own partitioning, so it is only ever read as "the cells a Region has":
/// nothing about a server follows from WHICH of them serves it.
const SERVER_PLANE_CELLS: u32 = 1_000;

/// The endpoint service a server hosted in `region` is reached through:
/// `com.amazonaws.<region>.transfer.server.c-<cell>`, the cell of the Region's server plane that
/// serves this one server.
///
/// `cell` is the number of that cell, which [`drawn_cell`] chooses when the endpoint is placed.
pub fn server_endpoint_service_name(region: &str, cell: u32) -> String {
    format!("com.amazonaws.{region}.{SERVER_ENDPOINT_SERVICE_LABEL}.c-{cell}")
}

/// The cell of the Region's server plane that serves a server whose endpoint is being placed:
/// one of the Region's [`SERVER_PLANE_CELLS`], drawn when the placement is made.
///
/// Which cell serves a resource is the service's own placement decision, so it is DRAWN rather
/// than derived from anything the caller sent or from the resource's own identifier. The first
/// cell stands in where the system's randomness is unavailable: a server is served by some cell
/// either way.
fn drawn_cell() -> u32 {
    let mut bytes = [0_u8; 4];
    if ::aws_lc_rs::rand::fill(&mut bytes).is_err() {
        return 0;
    }
    u32::from_be_bytes(bytes) % SERVER_PLANE_CELLS
}

/// Whether a server with this `EndpointType` is hosted in the CALLER's VPC, and so is reached
/// through an endpoint this service places there.
///
/// `VPC` is the one type the service places an endpoint for: `PUBLIC` is reached over the
/// internet and needs none, and `VPC_ENDPOINT` names an endpoint the CALLER already created
/// (`EndpointDetails$VpcEndpointId` "can only be set when `EndpointType` is set to
/// `VPC_ENDPOINT`"), which is the caller's to place and to report.
pub fn hosted_in_caller_vpc(endpoint_type: &str) -> bool {
    endpoint_type == ENDPOINT_TYPE_VPC
}

/// Ask Amazon EC2 to create the VPC endpoint of a server hosted in the caller's VPC, and answer
/// its `VpcEndpointId` — or `None` where EC2 created none (see the module docs).
///
/// The endpoint is placed in the VPC and the subnets `configured` names, with the security
/// groups it names attached to the endpoint's interfaces; a configuration naming none leaves
/// EC2 to attach the VPC's own default group, which is what it attaches to an interface
/// endpoint created without groups.
pub async fn create(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    configured: &EndpointDetails,
) -> Option<String> {
    let Some(vpc_id) = configured.vpc_id.as_deref().filter(|id| !id.is_empty()) else {
        // A server hosted in a VPC the request does not name places no endpoint: there is no
        // VPC to place one in, and nothing was refused.
        unasked("the request names no VpcId, so there is no VPC to place the endpoint in");
        return None;
    };
    let client = ec2_client(ctx, region)?;
    let subnet_ids = configured.subnet_ids.clone().unwrap_or_default();
    let answer = client
        .create_vpc_endpoint()
        .vpc_endpoint_type(SERVER_ENDPOINT_TYPE)
        .vpc_id(vpc_id)
        .set_subnet_ids((!subnet_ids.is_empty()).then_some(subnet_ids))
        .set_security_group_ids(
            configured
                .security_group_ids
                .clone()
                .filter(|groups| !groups.is_empty()),
        )
        .service_name(server_endpoint_service_name(region, drawn_cell()))
        // A server is reached at the public name of its own identifier, so no private hosted
        // zone of the endpoint service is associated for it.
        .private_dns_enabled(false)
        .send()
        .await;
    let created = match answer {
        Ok(output) => output.vpc_endpoint,
        Err(error) => {
            unasked(&::aws_smithy_types::error::display::DisplayErrorContext(&error).to_string());
            return None;
        }
    };
    let endpoint_id = created
        .as_ref()
        .and_then(::aws_sdk_ec2::types::VpcEndpoint::vpc_endpoint_id)
        .map(str::to_string);
    if endpoint_id.is_none() {
        unasked("Amazon EC2 reported no endpoint for the create");
    }
    endpoint_id
}

/// Ask Amazon EC2 to bring the endpoint `vpc_endpoint_id` names into line with the endpoint
/// settings a server now carries, as an update of a VPC-hosted server changes them.
///
/// A server keeps the endpoint it is reached through across an update: its placement and its
/// security groups are properties OF that endpoint, so they are changed on it
/// (`ec2:ModifyVpcEndpoint`) rather than by replacing it — a new endpoint would mean a new id
/// and new addresses for a server whose clients are already reaching the old ones. The endpoint
/// is read back from EC2 first, so what is asked for is the DIFFERENCE between what it carries
/// and what the server is now configured with, and an update that changes neither asks EC2 for
/// nothing.
///
/// A configuration naming no subnet names no placement to move the endpoint to, and one naming
/// no security group names no groups to carry ("if this parameter is not specified, we use the
/// default security group for the VPC" — `CreateVpcEndpointRequest$SecurityGroupIds`), so
/// either one leaves that half of the endpoint where it is. Best effort, like every other ask
/// here: a modification EC2 did not carry out is traced at `warn` and the update the caller is
/// being answered for is not failed by it.
pub async fn reconcile(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    vpc_endpoint_id: &str,
    configured: &EndpointDetails,
) {
    let Some(client) = ec2_client(ctx, region) else {
        return;
    };
    let answer = client
        .describe_vpc_endpoints()
        .vpc_endpoint_ids(vpc_endpoint_id)
        .send()
        .await;
    let held = match answer {
        Ok(output) => output.vpc_endpoints.unwrap_or_default().into_iter().next(),
        Err(error) => {
            unreconciled(&::aws_smithy_types::error::display::DisplayErrorContext(&error).to_string());
            return;
        }
    };
    let Some(held) = held else {
        unreconciled("Amazon EC2 holds no endpoint by the id the server carries");
        return;
    };
    let placed_subnets: BTreeSet<String> = held.subnet_ids().iter().cloned().collect();
    let placed_groups: BTreeSet<String> = held
        .groups()
        .iter()
        .filter_map(|group| group.group_id().map(str::to_string))
        .collect();
    let wanted_subnets: BTreeSet<String> = named(configured.subnet_ids.as_deref());
    let wanted_groups: BTreeSet<String> = named(configured.security_group_ids.as_deref());

    // A half the configuration names nothing for is left as it stands; see the doc above.
    let (add_subnets, remove_subnets) = if wanted_subnets.is_empty() {
        (Vec::new(), Vec::new())
    } else {
        (
            difference(&wanted_subnets, &placed_subnets),
            difference(&placed_subnets, &wanted_subnets),
        )
    };
    let (add_groups, remove_groups) = if wanted_groups.is_empty() {
        (Vec::new(), Vec::new())
    } else {
        (
            difference(&wanted_groups, &placed_groups),
            difference(&placed_groups, &wanted_groups),
        )
    };
    if add_subnets.is_empty()
        && remove_subnets.is_empty()
        && add_groups.is_empty()
        && remove_groups.is_empty()
    {
        // The endpoint already carries what the server is configured with.
        return;
    }
    let answer = client
        .modify_vpc_endpoint()
        .vpc_endpoint_id(vpc_endpoint_id)
        .set_add_subnet_ids((!add_subnets.is_empty()).then_some(add_subnets))
        .set_remove_subnet_ids((!remove_subnets.is_empty()).then_some(remove_subnets))
        .set_add_security_group_ids((!add_groups.is_empty()).then_some(add_groups))
        .set_remove_security_group_ids((!remove_groups.is_empty()).then_some(remove_groups))
        .send()
        .await;
    match answer {
        Ok(output) if output.r#return() == Some(true) => {}
        Ok(_) => unreconciled("Amazon EC2 did not apply the modification"),
        Err(error) => {
            unreconciled(&::aws_smithy_types::error::display::DisplayErrorContext(&error).to_string());
        }
    }
}

/// The DISTINCT, non-empty entries of an endpoint-settings list, as a set: an id named twice
/// names one resource, and an empty entry names none.
fn named(ids: Option<&[String]>) -> BTreeSet<String> {
    ids.unwrap_or_default()
        .iter()
        .filter(|id| !id.is_empty())
        .cloned()
        .collect()
}

/// The entries of `wanted` that `held` does not carry, in a stable order.
fn difference(wanted: &BTreeSet<String>, held: &BTreeSet<String>) -> Vec<String> {
    wanted.difference(held).cloned().collect()
}

/// Trace an endpoint Amazon EC2 did not bring into line with the server's settings, which
/// leaves it carrying the placement and the groups it already had.
fn unreconciled(why: &str) {
    ::tracing::warn!(
        why = %why,
        "the VPC endpoint of a server was not modified in Amazon EC2"
    );
}

/// Ask Amazon EC2 to delete the endpoint `vpc_endpoint_id` names, as the server it was placed
/// for goes away.
///
/// The exact reverse of [`create`]: the interfaces carry that one server's traffic, so they do
/// not outlive it, and the addresses they held go back to the subnets they came out of. There
/// is nothing to report back — the server's own record is gone either way — so an endpoint EC2
/// could not be asked about is traced at `warn` rather than failing the delete that owns it.
pub async fn remove(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    vpc_endpoint_id: &str,
) {
    let Some(client) = ec2_client(ctx, region) else {
        return;
    };
    let answer = client
        .delete_vpc_endpoints()
        .vpc_endpoint_ids(vpc_endpoint_id)
        .send()
        .await;
    match answer {
        Ok(output) if output.unsuccessful().is_empty() => {}
        Ok(_) => ::tracing::warn!("Amazon EC2 did not delete the VPC endpoint of a server"),
        Err(error) => ::tracing::warn!(
            error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
            "the VPC endpoint of a server could not be deleted in Amazon EC2"
        ),
    }
}

/// Trace an endpoint Amazon EC2 did not create or delete, which leaves the server reporting no
/// `VpcEndpointId` (see the module docs).
///
/// At `warn`: a deployment where this ask does not answer is one where no VPC-hosted server
/// reports the endpoint it is reached through, which is worth seeing, and `why` is what EC2 or
/// the SDK reported. No caller-supplied value is interpolated into the line.
fn unasked(why: &str) {
    ::tracing::warn!(
        why = %why,
        "the VPC endpoint of a server was not created in Amazon EC2"
    );
}

/// An AWS SDK client for Amazon EC2 over the in-process callback into this same emulator, or
/// `None` when `region` is not a Region LABEL.
///
/// The callback is the framework's documented seam for calling another emulated service: it
/// dispatches IN PROCESS to a service registered in this very emulator, so no socket is opened
/// and nothing leaves the host. The endpoint URL is only the address the SDK needs to name the
/// service and the Region it is addressing — the callback's HTTP client never resolves or
/// connects to it — which is also why there is nothing to retry, time out, watch for a stalled
/// stream or cache an identity for.
///
/// The Region a request is signed for is CALLER-SUPPLIED text, and here it ends up in that
/// URL's authority, so it is read as a Region label (`service_common::arn::region_label`, the
/// one place this tree states that grammar) instead of being interpolated as given: a value
/// carrying a host or path delimiter would name an authority the caller chose rather than the
/// peer service this emulator asks.
fn ec2_client(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
) -> Option<::aws_sdk_ec2::Client> {
    let Some(region) = ::service_common::arn::region_label(region) else {
        unasked("the request names no Region label, so Amazon EC2 cannot be asked");
        return None;
    };
    Some(ec2_client_for(ctx.callback(), region))
}

/// An AWS SDK client for Amazon EC2 over the in-process callback into this same emulator,
/// addressed at `region` — which the caller has already read as a Region LABEL, for the
/// reason [`ec2_client`] states.
///
/// The ONE place this crate builds that client, so every path of this service that asks
/// Amazon EC2 something asks it over the same transport and with the same settings — see
/// [`super::vpc_lattice_egress`], which asks it over a callback it holds rather than a
/// request context.
pub(crate) fn ec2_client_for(
    callback: &::smithy_server_runtime::EmbeddedEmulator,
    region: &str,
) -> ::aws_sdk_ec2::Client {
    let config = ::aws_sdk_ec2::Config::builder()
        .behavior_version(::aws_sdk_ec2::config::BehaviorVersion::latest())
        .http_client(callback.http_client())
        .credentials_provider(callback.aws_credentials_provider())
        .region(::aws_sdk_ec2::config::Region::new(region.to_string()))
        .endpoint_url(format!("https://ec2.{region}.amazonaws.com"))
        .retry_config(::aws_sdk_ec2::config::retry::RetryConfig::disabled())
        .timeout_config(::aws_sdk_ec2::config::timeout::TimeoutConfig::disabled())
        .identity_cache(::aws_sdk_ec2::config::IdentityCache::no_cache())
        .stalled_stream_protection(::aws_sdk_ec2::config::StalledStreamProtectionConfig::disabled())
        .build();
    ::aws_sdk_ec2::Client::from_conf(config)
}

#[cfg(test)]
mod tests {
    use super::{
        drawn_cell, hosted_in_caller_vpc, server_endpoint_service_name, SERVER_PLANE_CELLS,
    };

    /// The endpoint service a server's endpoint connects to is a cell of the Region's own
    /// Transfer Family server plane, named the way a recorded endpoint reports it.
    #[test]
    fn the_endpoint_service_is_a_cell_of_the_regions_transfer_server_plane() {
        for region in ["us-east-1", "eu-west-1", "ap-southeast-2"] {
            for cell in [0, 7, SERVER_PLANE_CELLS - 1] {
                let expected = format!("com.amazonaws.{region}.transfer.server.c-{cell}");
                let named = server_endpoint_service_name(region, cell);
                assert_eq!(
                    named, expected,
                    "case {region:?}/{cell}: expected {expected:?}, got {named:?}"
                );
            }
        }
    }

    /// Every drawn cell is one of the Region's.
    #[test]
    fn a_drawn_cell_is_one_of_the_regions_cells() {
        for case in 0..16 {
            let cell = drawn_cell();
            assert!(
                cell < SERVER_PLANE_CELLS,
                "case {case}: expected a cell below {SERVER_PLANE_CELLS}, got {cell}"
            );
        }
    }

    /// Only `VPC` has the service place an endpoint: the rows are every member of the
    /// `EndpointType` enum.
    #[test]
    fn only_a_vpc_hosted_server_has_an_endpoint_placed_for_it() {
        // (the EndpointType, whether the service places the endpoint)
        for (endpoint_type, places) in [("PUBLIC", false), ("VPC", true), ("VPC_ENDPOINT", false)] {
            let placed = hosted_in_caller_vpc(endpoint_type);
            assert_eq!(
                placed, places,
                "case {endpoint_type:?}: expected hosted_in_caller_vpc {places}, got {placed}"
            );
        }
    }
}
