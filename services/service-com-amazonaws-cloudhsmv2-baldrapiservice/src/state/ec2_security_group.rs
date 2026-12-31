// SPDX-License-Identifier: CC0-1.0

//! THE HOP: the security group a cluster's HSMs sit behind, in the service that OWNS
//! security groups.
//!
//! A security group is not a resource of this service: it is Amazon EC2's. `CreateCluster`
//! reports one in `Cluster$SecurityGroup` ("the identifier (ID) of the cluster's security
//! group"), and a client reads that id to configure the HSM clients it runs — describing
//! the group, attaching it to an interface, auditing or extending its rules — so the id
//! has to name a group the owner of security groups really holds. An id minted HERE would
//! name a group EC2 never issued, and every one of those steps would fail on it.
//!
//! So the group is CREATED THERE, over the same in-process callback the subnets a cluster
//! is placed in are resolved through ([`super::ec2_subnets`], whose client builder this
//! module shares), and this service stores only the id EC2 answered with.
//!
//! The group goes in the VPC the cluster really sits in — the VPC of the subnets the
//! create resolved, as EC2 reports it — and carries the rule a cluster's HSMs are REACHED
//! through: one inbound rule over the ports an HSM client connects to an HSM on
//! ([`HSM_CLIENT_FIRST_PORT`]-[`HSM_CLIENT_LAST_PORT`]), whose only peer is the group
//! ITSELF, so the group admits only what carries it.
//!
//! Its OUTBOUND side is left as the owner of security groups seeds every new group — the
//! documented allow-all rule of each address family the VPC carries. CloudHSM's own group
//! narrows that side to the same self-referencing rule, and this service does not, for one
//! reason: the two EC2 operations that write an outbound rule are called by nothing else in
//! this workspace, and the one test binary that links every service crate of the workspace
//! stands at the code-size ceiling the x86-64 release links under, which two more generated
//! operation clients take it past. The owner's own rule writer is not reachable either —
//! this crate cannot depend on that service, because that service's own dependencies lead
//! back to this one. So the narrowing waits for a change that can pay for it, and nothing
//! here pretends it happened.
//!
//! A group provisioned FOR a cluster lives exactly as long as that cluster, so the
//! teardown `DeleteCluster` starts releases it again
//! ([`release_cluster_security_group`]) — in the same owner, over the same hop — and
//! nothing is left behind answering `DescribeSecurityGroups` for a cluster that is gone.
//!
//! Every hop is made with this service's store RELEASED, so no guard is held across one,
//! and nothing in any of them is caller-sized: the group's name and description are built
//! from the cluster's own identifier and the rules are a fixed pair.

use super::ec2_subnets::ec2;

/// The first port of the range an HSM client reaches an HSM on.
///
/// CloudHSM's own guidance for the cluster security group (the CloudHSM User Guide's
/// "Configure your Amazon EC2 instance's security groups") is that the group admits TCP
/// 2223-2225 from itself: 2223 is the port the client daemon connects to an HSM on, and
/// the range runs to the last of the three ports the cluster's HSMs serve.
pub const HSM_CLIENT_FIRST_PORT: i32 = 2223;

/// The last port of that range.
pub const HSM_CLIENT_LAST_PORT: i32 = 2225;

/// The `tcp` value of `IpPermission$IpProtocol`, the protocol those ports carry.
const IP_PROTOCOL_TCP: &str = "tcp";

/// The name of the security group this service provisions for the cluster `cluster_id`.
///
/// `cloudhsm-<ClusterId>-sg`: recognisable from the cluster it belongs to, and distinct
/// per cluster — which is what EC2 requires of a group name, since "you can't have two
/// security groups for the same VPC with the same name" (`CreateSecurityGroup`).
#[must_use]
pub fn cluster_security_group_name(cluster_id: &str) -> String {
    format!("cloudhsm-{cluster_id}-sg")
}

/// The description that group carries: fixed text naming the service and the cluster the
/// group belongs to, the cluster's own identifier being the only variable part.
#[must_use]
pub fn cluster_security_group_description(cluster_id: &str) -> String {
    format!("Security group for CloudHSM cluster {cluster_id}")
}

/// The ONE rule the group carries: the ports an HSM client reaches an HSM on, whose only
/// peer is `group_id` — the group itself.
fn hsm_client_permission(group_id: &str) -> ::aws_sdk_ec2::types::IpPermission {
    ::aws_sdk_ec2::types::IpPermission::builder()
        .ip_protocol(IP_PROTOCOL_TCP)
        .from_port(HSM_CLIENT_FIRST_PORT)
        .to_port(HSM_CLIENT_LAST_PORT)
        .user_id_group_pairs(
            ::aws_sdk_ec2::types::UserIdGroupPair::builder()
                .group_id(group_id)
                .build(),
        )
        .build()
}

/// Provision the security group the cluster `cluster_id`'s HSMs sit behind and answer the
/// id EC2 minted for it, or `None` when there is no group to report.
///
/// `vpc_id` is the network the group goes in: the VPC of the subnets the create resolved,
/// as the owner of subnets reports it ([`super::common_vpc`]), so the group sits on the
/// network the cluster's HSMs really do.
///
/// A hop that could not be made is evidence of nothing and mints nothing: the cluster then
/// reports NO security group rather than an id that names a group nowhere — a client
/// reading an absent member knows there is none to configure, where it cannot tell that
/// from an id EC2 would call malformed.
///
/// THREE calls, none of them carrying a caller-sized value.
pub async fn provision_cluster_security_group(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    cluster_id: &str,
    vpc_id: &str,
) -> Option<String> {
    let client = ec2(ctx, region).or_else(|| {
        ::tracing::warn!(
            "the request names no Region label, so no security group can be created for the \
             cluster's HSMs"
        );
        None
    })?;
    let group_id = match client
        .create_security_group()
        .group_name(cluster_security_group_name(cluster_id))
        .description(cluster_security_group_description(cluster_id))
        .vpc_id(vpc_id)
        .send()
        .await
    {
        // The id EC2 minted, read off its own answer: this service reports the group the
        // owner of security groups holds and never a value of its own.
        Ok(output) => output.group_id,
        Err(error) => {
            // At `warn`: a cluster whose HSMs no security group was created for reports
            // none, which is worth seeing, and this IS why.
            ::tracing::warn!(
                %region,
                %vpc_id,
                error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                "the security group for a cluster's HSMs could not be created in EC2"
            );
            None
        }
    }?;

    // The rule is what the group IS: a group with no inbound rule admits nothing, so the
    // HSMs behind it would be reachable by nothing and the id this service reports would
    // say so. It is authorized in the same owner, against the group it just minted.
    //
    // The id is reported whatever that call answers, and deliberately: the group EC2
    // minted EXISTS and is the one the teardown has to release again
    // ([`release_cluster_security_group`]), so a cluster that reported none would leave it
    // behind for good. A call that could not be made is logged where it happens.
    authorize_hsm_client_rules(&client, region, &group_id).await;
    Some(group_id)
}

/// Author the inbound rule of the group, admitting only the group itself on the ports an
/// HSM client reaches an HSM on.
async fn authorize_hsm_client_rules(client: &::aws_sdk_ec2::Client, region: &str, group_id: &str) {
    if let Err(error) = client
        .authorize_security_group_ingress()
        .group_id(group_id)
        .ip_permissions(hsm_client_permission(group_id))
        .send()
        .await
    {
        // At `warn`: a cluster reporting a group that admits nothing is worth seeing, and
        // this IS why.
        ::tracing::warn!(
            %region,
            %group_id,
            error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
            "the inbound rule of the group for a cluster's HSMs could not be authorized in EC2"
        );
    }
}

/// Release the security group this service provisioned for a cluster's HSMs: delete it in
/// the service that OWNS security groups.
///
/// The group exists FOR that cluster — nothing else of the account was ever given it — so
/// the teardown that takes the cluster away takes the group with it: one left behind would
/// keep occupying the account's per-VPC group quota and keep answering
/// `DescribeSecurityGroups` for a cluster that no longer exists. `group_id` is the id the
/// create recorded off EC2's own answer, so this deletes the group EC2 minted and never an
/// id of this service's own.
///
/// An owner that still holds it — it could not be asked, or it refused the delete because
/// something of the account still references the group — is logged rather than reported
/// back: the cluster the group was for is on its way out by then, and the delete it was
/// asked for has been accepted.
pub async fn release_cluster_security_group(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    group_id: &str,
) {
    let Some(client) = ec2(ctx, region) else {
        ::tracing::warn!(
            "the request names no Region label, so the security group of the cluster's HSMs \
             cannot be released"
        );
        return;
    };
    if let Err(error) = client
        .delete_security_group()
        .group_id(group_id)
        .send()
        .await
    {
        // At `warn` for the same reason the create's hop logs one: a cluster torn down with
        // its security group left behind in EC2 is worth seeing, and this IS why.
        ::tracing::warn!(
            %region,
            %group_id,
            error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
            "the security group of a cluster's HSMs could not be deleted in EC2"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the group's name and description are built from the cluster's own identifier,
    /// the fixed text around it being the same for every cluster.
    #[test]
    fn the_group_is_named_and_described_after_the_cluster_it_belongs_to() {
        // (the cluster's id, the name AWS gives its group, the description it carries) —
        // written out rather than built from the same template the code uses, so a change to
        // either sentence fails here. The rows differ in the identifier's length and
        // alphabet, inside the modelled `^cluster-[2-7a-zA-Z]{11,16}$`.
        let rows = [
            (
                "cluster-abcdefghijk",
                "cloudhsm-cluster-abcdefghijk-sg",
                "Security group for CloudHSM cluster cluster-abcdefghijk",
            ),
            (
                "cluster-2345674abcD",
                "cloudhsm-cluster-2345674abcD-sg",
                "Security group for CloudHSM cluster cluster-2345674abcD",
            ),
            (
                "cluster-ZYXWVUTSRQPONML",
                "cloudhsm-cluster-ZYXWVUTSRQPONML-sg",
                "Security group for CloudHSM cluster cluster-ZYXWVUTSRQPONML",
            ),
        ];
        for (cluster_id, expected_name, expected_description) in rows {
            let name = cluster_security_group_name(cluster_id);
            assert_eq!(
                name, expected_name,
                "case {cluster_id:?}: expected the cluster's group name, got {name:?}"
            );
            let description = cluster_security_group_description(cluster_id);
            assert_eq!(
                description, expected_description,
                "case {cluster_id:?}: expected the cluster's group description, got \
                 {description:?}"
            );
        }
    }

    /// RULE: the group's rule admits only the group itself, over TCP, on the ports an HSM
    /// client reaches an HSM on — and names no address range at all.
    #[test]
    fn the_only_peer_of_the_groups_rule_is_the_group_itself() {
        for group_id in ["sg-0123456789abcdef0", "sg-abcdef01"] {
            let permission = hsm_client_permission(group_id);
            assert_eq!(
                permission.ip_protocol(),
                Some(IP_PROTOCOL_TCP),
                "case {group_id:?}: expected a TCP rule, got {:?}",
                permission.ip_protocol()
            );
            assert_eq!(
                (permission.from_port(), permission.to_port()),
                (Some(HSM_CLIENT_FIRST_PORT), Some(HSM_CLIENT_LAST_PORT)),
                "case {group_id:?}: expected the HSM client ports, got {:?}",
                (permission.from_port(), permission.to_port())
            );
            let peers: Vec<Option<&str>> = permission
                .user_id_group_pairs()
                .iter()
                .map(::aws_sdk_ec2::types::UserIdGroupPair::group_id)
                .collect();
            assert_eq!(
                peers,
                vec![Some(group_id)],
                "case {group_id:?}: expected the group itself as the only peer, got {peers:?}"
            );
            assert!(
                permission.ip_ranges().is_empty()
                    && permission.ipv6_ranges().is_empty()
                    && permission.prefix_list_ids().is_empty(),
                "case {group_id:?}: expected no address range on the rule, got {permission:?}"
            );
        }
    }
}
