// SPDX-License-Identifier: CC0-1.0

//! The network interfaces DataSync creates for a transfer location it reaches over the
//! account's own network.
//!
//! `DescribeTask` reports "the ARNs of the network interfaces that DataSync created for your
//! source location", and the same for the destination, so what a task reports is what DataSync
//! CREATED: a network interface is a resource of Amazon EC2, so each one is created there —
//! over the in-process callback, like every other cross-service hop of this crate, which opens
//! no socket — and the ARN reported is the one of the interface that service then holds and
//! reports itself.
//!
//! A location needs interfaces only where DataSync reaches it through the account's own
//! network, which is what a FILE SYSTEM location is: the interfaces go in the subnets that
//! location is reachable in — the subnets Amazon FSx placed the file system in, and for an
//! Amazon EFS location the subnet its `Ec2Config` names ("specifies the subnet and security
//! groups DataSync uses to connect to one of your subnets when transferring data") — carrying
//! that location's own security groups. A location DataSync reaches over the Amazon Web
//! Services network instead (an Amazon S3 bucket) needs none and reports none, which is why
//! both members are lists a task always reports rather than values: an empty list is the
//! answer for a side that needs no interface of its own.
//!
//! What Amazon EC2 did not ANSWER establishes nothing: a subnet or a security group it holds
//! no record of, and an emulator with no Amazon EC2 mounted, leave the task reporting no
//! interface for that location rather than an ARN with nothing behind it.
//!
//! A task's interfaces last as long as the task does: `DeleteTask` takes them away again, so a
//! deleted task leaves nothing behind in the account's network.

use ::smithy_server_runtime::EmbeddedEmulator;

use super::{Location, LocationConfig, DEFAULT_REGION};

/// The resource type an interface ARN names, which is also how this service reads one back
/// to ask Amazon EC2 about it.
const NETWORK_INTERFACE_RESOURCE_TYPE: &str = "network-interface";

/// The ARN namespace the account's network resources live in.
const EC2_ARN_NAMESPACE: &str = "ec2";

/// The resource type an `Ec2Config$SubnetArn` names.
const SUBNET_RESOURCE_TYPE: &str = "subnet";

/// The resource type a `SecurityGroupArns` entry names.
const SECURITY_GROUP_RESOURCE_TYPE: &str = "security-group";

/// The resource type an `FsxFilesystemArn`/`EfsFilesystemArn` names.
const FILE_SYSTEM_RESOURCE_TYPE: &str = "file-system";

/// How many interfaces DataSync creates for ONE location here: one per subnet that location
/// is reachable in, up to this many.
///
/// A RESOURCE GUARD, not an AWS-published number: AWS creates several interfaces per task and
/// publishes no fixed count, so this creates one interface per subnet — which is what makes
/// every interface of a task sit in a subnet the location really is reachable in — and stops
/// at a file system placed in more subnets than any of this service's own file system kinds
/// can have.
const MAX_INTERFACES_PER_LOCATION: usize = 4;

/// The interfaces one task has, by side.
#[derive(Debug, Default)]
pub struct TaskInterfaces {
    /// `DescribeTask$SourceNetworkInterfaceArns`.
    pub source: Vec<String>,
    /// `DescribeTask$DestinationNetworkInterfaceArns`.
    pub destination: Vec<String>,
}

/// Where in the account's network DataSync reaches ONE location.
#[derive(Debug)]
struct Placement {
    /// The Region holding the subnets, which is where the interfaces are created.
    region: String,
    /// The subnets the location is reachable in: one interface is created in each.
    subnet_ids: Vec<String>,
    /// The security groups the interfaces carry — the location's own.
    security_group_ids: Vec<String>,
}

/// Create the network interfaces a task joining these two locations needs, and report their
/// ARNs by side.
///
/// Call it with NO state guard held — it awaits Amazon EC2 and Amazon FSx.
pub async fn create_task_interfaces(
    callback: &EmbeddedEmulator,
    request_region: &str,
    source: Option<&Location>,
    destination: Option<&Location>,
) -> TaskInterfaces {
    let mut interfaces = TaskInterfaces::default();
    if let Some(location) = source {
        interfaces.source = created_for(callback, request_region, location).await;
    }
    if let Some(location) = destination {
        interfaces.destination = created_for(callback, request_region, location).await;
    }
    interfaces
}

/// The interfaces DataSync creates for ONE location, as the ARNs of what Amazon EC2 minted.
async fn created_for(
    callback: &EmbeddedEmulator,
    request_region: &str,
    location: &Location,
) -> Vec<String> {
    let Some(placement) = placement_of(callback, request_region, location).await else {
        return Vec::new();
    };
    let client = ec2_client(callback, &placement.region);
    let mut created = Vec::new();
    for subnet_id in placement
        .subnet_ids
        .iter()
        .take(MAX_INTERFACES_PER_LOCATION)
    {
        let answer = client
            .create_network_interface()
            .subnet_id(subnet_id)
            .set_groups(Some(placement.security_group_ids.clone()))
            .send()
            .await;
        match answer {
            Ok(answer) => {
                if let Some(id) = answer
                    .network_interface()
                    .and_then(::aws_sdk_ec2::types::NetworkInterface::network_interface_id)
                {
                    created.push(network_interface_arn(&placement.region, id));
                }
            }
            // Visible to an operator: an interface Amazon EC2 did not mint is one this task
            // has not got, so the side reports one fewer rather than an ARN nothing is
            // behind.
            Err(error) => ::tracing::debug!(
                error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                subnet = %subnet_id,
                "Amazon EC2 did not create a network interface for a transfer location"
            ),
        }
    }
    created
}

/// Take a task's interfaces away again, as `DeleteTask` does: what DataSync created for the
/// task it no longer has is no longer in the account's network either.
///
/// Call it with NO state guard held — it awaits Amazon EC2.
pub async fn delete_interfaces(callback: &EmbeddedEmulator, interface_arns: &[String]) {
    for arn in interface_arns {
        let Some(parsed) = ::service_common::arn::parse_of(arn, EC2_ARN_NAMESPACE) else {
            continue;
        };
        let (Some(region), Some(id)) = (
            ::service_common::arn::region_label(parsed.region),
            ::service_common::arn::resource_id_of_type(arn, NETWORK_INTERFACE_RESOURCE_TYPE),
        ) else {
            continue;
        };
        let removed = ec2_client(callback, region)
            .delete_network_interface()
            .network_interface_id(id)
            .send()
            .await;
        if let Err(error) = removed {
            ::tracing::debug!(
                error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                network_interface = %id,
                "Amazon EC2 did not remove a network interface a deleted task had created"
            );
        }
    }
}

/// Where DataSync reaches `location`, and `None` for a location it reaches over the Amazon
/// Web Services network rather than through the account's own — which needs no interface at
/// all.
async fn placement_of(
    callback: &EmbeddedEmulator,
    request_region: &str,
    location: &Location,
) -> Option<Placement> {
    match &location.config {
        // "Specifies the subnet and security groups DataSync uses to connect to one of your
        // subnets when transferring data" (`CreateLocationEfs$Ec2Config`): the location
        // itself states where its interfaces go.
        LocationConfig::Efs(config) => {
            let subnet_arn = config.ec2_config.subnet_arn.as_str();
            let region = region_holding(subnet_arn, EC2_ARN_NAMESPACE, request_region)?;
            let subnet_id =
                ::service_common::arn::resource_id_of_type(subnet_arn, SUBNET_RESOURCE_TYPE)
                    .filter(|id| !id.is_empty())?;
            Some(Placement {
                region,
                subnet_ids: vec![subnet_id.to_string()],
                security_group_ids: security_group_ids(&config.ec2_config.security_group_arns),
            })
        }
        // An FSx for Lustre location states no subnet of its own: DataSync reaches the file
        // system where Amazon FSx placed it, so the interfaces go in that file system's own
        // subnets, read off the service that holds it.
        LocationConfig::FsxLustre(config) => {
            let filesystem_arn = config.filesystem_arn.as_str();
            let region = region_holding(
                filesystem_arn,
                crate::state::fsx_file_system::FSX_ARN_NAMESPACE,
                request_region,
            )?;
            let subnet_ids = file_system_subnets(callback, &region, filesystem_arn).await;
            (!subnet_ids.is_empty()).then(|| Placement {
                region,
                subnet_ids,
                security_group_ids: security_group_ids(&config.security_group_arns),
            })
        }
        _ => None,
    }
}

/// The Region the resource `arn` of the namespace `namespace` lives in: the one that ARN
/// names, and the Region the request was signed for when it carries none.
///
/// Narrowed to a Region LABEL, so no caller-supplied value reaches the authority of the
/// client the hop below is made with.
fn region_holding(arn: &str, namespace: &str, request_region: &str) -> Option<String> {
    let parsed = ::service_common::arn::parse_of(arn, namespace)?;
    ::service_common::arn::region_label(parsed.region)
        .or_else(|| ::service_common::arn::region_label(request_region))
        .or(Some(DEFAULT_REGION))
        .map(ToString::to_string)
}

/// The security group IDS a location's `SecurityGroupArns` name, which is how a network
/// interface names its groups.
fn security_group_ids(security_group_arns: &[String]) -> Vec<String> {
    security_group_arns
        .iter()
        .filter_map(|arn| {
            ::service_common::arn::resource_id_of_type(arn, SECURITY_GROUP_RESOURCE_TYPE)
        })
        .filter(|id| !id.is_empty())
        .map(ToString::to_string)
        .collect()
}

/// The subnets Amazon FSx placed the file system `filesystem_arn` in, as that service reports
/// them — and none at all for a file system it does not hold, or any other answer this
/// emulator could not read.
async fn file_system_subnets(
    callback: &EmbeddedEmulator,
    region: &str,
    filesystem_arn: &str,
) -> Vec<String> {
    let Some(file_system_id) =
        ::service_common::arn::resource_id_of_type(filesystem_arn, FILE_SYSTEM_RESOURCE_TYPE)
            .filter(|id| !id.is_empty())
    else {
        return Vec::new();
    };
    let described = crate::state::fsx_file_system::fsx_client(callback, region)
        .describe_file_systems()
        .file_system_ids(file_system_id)
        .send()
        .await;
    match described {
        Ok(answer) => answer
            .file_systems()
            .iter()
            .flat_map(|file_system| file_system.subnet_ids().to_vec())
            .collect(),
        Err(error) => {
            ::tracing::debug!(
                error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                file_system = %file_system_id,
                "Amazon FSx gave no answer about the subnets a file system is placed in"
            );
            Vec::new()
        }
    }
}

/// The ARN of the network interface `network_interface_id` in `region`, through the one
/// canonical ARN builder so the account segment is the emulator's.
fn network_interface_arn(region: &str, network_interface_id: &str) -> String {
    ::emulator_server::emulator_arn(
        EC2_ARN_NAMESPACE,
        region,
        &format!("{NETWORK_INTERFACE_RESOURCE_TYPE}/{network_interface_id}"),
    )
}

/// The Amazon EC2 client every network-interface call is put through, for the Region the
/// interface lives in.
///
/// Built the one way this crate builds a cross-service hop (see
/// [`crate::state::fsx_file_system`]): the endpoint URL names the service's public host so the
/// request is signed and routed as that service's, while the TRANSPORT is the emulator's own
/// in-process connector, with everything a network client needs and this one cannot have
/// turned off.
fn ec2_client(callback: &EmbeddedEmulator, region: &str) -> ::aws_sdk_ec2::Client {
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
    use super::*;

    /// RULE: an interface ARN names the interface Amazon EC2 minted, in the Region holding it
    /// and under this emulator's own account, and this service reads the same ARN back to the
    /// id it has to ask Amazon EC2 about.
    #[test]
    fn an_interface_arn_round_trips_to_the_interface_it_names() {
        // The id widths Amazon EC2's own `NetworkInterfaceId` admits, in two Regions.
        let rows = [
            ("us-west-2", "eni-0123456789abcdef0"),
            ("eu-west-1", "eni-00ff11ee"),
        ];
        for (region, id) in rows {
            let arn = network_interface_arn(region, id);
            let expected = format!(
                "arn:aws:ec2:{region}:{}:network-interface/{id}",
                ::engine::emulator_account_id()
            );
            assert_eq!(
                arn, expected,
                "case {id:?}: expected the ARN {expected:?}, got {arn:?}"
            );
            assert_eq!(
                ::service_common::arn::resource_id_of_type(&arn, NETWORK_INTERFACE_RESOURCE_TYPE),
                Some(id),
                "case {id:?}: expected the ARN to read back to the interface id"
            );
        }
    }

    /// RULE: the groups an interface carries are the ones the location's own
    /// `SecurityGroupArns` name, read to the ids a network interface names its groups by —
    /// and a value naming no security group contributes none.
    #[test]
    fn the_groups_of_an_interface_are_the_locations_own() {
        let account = ::engine::emulator_account_id();
        let arns = vec![
            format!("arn:aws:ec2:us-west-2:{account}:security-group/sg-0123456789abcdef0"),
            format!("arn:aws:ec2:us-west-2:{account}:security-group/sg-00ff11ee"),
            // Neither of these names a security group, so neither contributes an id.
            format!("arn:aws:ec2:us-west-2:{account}:subnet/subnet-0123456789abcdef0"),
            "sg-0123456789abcdef0".to_string(),
        ];
        let ids = security_group_ids(&arns);
        assert_eq!(
            ids,
            vec![
                "sg-0123456789abcdef0".to_string(),
                "sg-00ff11ee".to_string()
            ],
            "case \"a location's security groups\": expected only the group ids, got {ids:?}"
        );
    }
}
