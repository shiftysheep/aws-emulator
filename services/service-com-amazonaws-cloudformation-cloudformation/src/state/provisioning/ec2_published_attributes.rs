// SPDX-License-Identifier: CC0-1.0

//! The `Fn::GetAtt` attributes the Amazon EC2 VPC, subnet and network-interface types publish
//! that only that service can decide, read off what it reported for the resource it created.
//!
//! Every attribute a type publishes is published for a resource the stack created, from the
//! owning service's own view of it, so a template reading one resolves to the value that
//! service reports rather than failing as a read of an attribute nothing publishes. Beside the
//! identifier Amazon EC2 minted, these types publish values only that service holds: a VPC's
//! IPv4 block associations and the IPv6 blocks associated with it, an elastic network
//! interface's primary and secondary private addresses, and — read through the one call that
//! reports it ([`super::ec2_network_plumbing::subnet_network_acl_association_id`]) — the
//! network ACL association a subnet sits under.
//!
//! An attribute whose value is a LIST is published as ONE value carrying the whole list
//! ([`crate::state::template::published_list_attribute_names`] names which they are), which is
//! the form CloudFormation reports such a read in and what lets a list with NO entries be the
//! EMPTY value of an attribute the resource HAS rather than no attribute at all.
//!
//! One module rather than one copy per create, because the creates sit in two different trees —
//! [`super::ec2_vpc_network`] creates the interface and [`crate::state::provisioner`]'s own arms
//! create the VPC and the subnet — and all of them read the same answers the same way.

use std::collections::BTreeMap;

use serde_json::Value;

use super::{xml_entry_structures, xml_scalar_children};

/// The attributes an `AWS::EC2::VPC` publishes whose value is a list Amazon EC2 keeps for the
/// VPC: "CidrBlockAssociations — a list of IPv4 CIDR block association IDs for the VPC" and
/// "Ipv6CidrBlocks — a list of IPv6 CIDR blocks that are associated with the VPC".
pub(in crate::state) const VPC_CIDR_BLOCK_ASSOCIATIONS_ATTRIBUTE: &str = "CidrBlockAssociations";
pub(in crate::state) const VPC_IPV6_CIDR_BLOCKS_ATTRIBUTE: &str = "Ipv6CidrBlocks";

/// The attribute a subnet publishes for the network ACL association it sits under:
/// "NetworkAclAssociationId", the id of the association Amazon EC2 holds between the subnet and
/// the network ACL governing it (`NetworkAclAssociation$NetworkAclAssociationId`).
pub(in crate::state) const SUBNET_NETWORK_ACL_ASSOCIATION_ID_ATTRIBUTE: &str =
    "NetworkAclAssociationId";

/// The two an `AWS::EC2::NetworkInterface` publishes for the addresses Amazon EC2 gave it:
/// "PrimaryPrivateIpAddress — the primary private IP address of the network interface" and
/// "SecondaryPrivateIpAddresses — the secondary private IP addresses".
pub(in crate::state) const PRIMARY_PRIVATE_IP_ADDRESS_ATTRIBUTE: &str = "PrimaryPrivateIpAddress";
pub(in crate::state) const SECONDARY_PRIVATE_IP_ADDRESSES_ATTRIBUTE: &str =
    "SecondaryPrivateIpAddresses";

/// The result-set elements and members of the `ec2Query` answers this module reads, each
/// spelled as that member's own `xmlName`: a VPC's two association sets
/// (`Vpc$CidrBlockAssociationSet` of `VpcCidrBlockAssociation`,
/// `Vpc$Ipv6CidrBlockAssociationSet` of `VpcIpv6CidrBlockAssociation`) and an interface's own
/// record with the address list inside it
/// (`NetworkInterface$PrivateIpAddress`, `$PrivateIpAddresses` of
/// `NetworkInterfacePrivateIpAddress {PrivateIpAddress, Primary}`).
const CIDR_BLOCK_ASSOCIATION_SET: &str = "cidrBlockAssociationSet";
const IPV6_CIDR_BLOCK_ASSOCIATION_SET: &str = "ipv6CidrBlockAssociationSet";
const ASSOCIATION_ID_MEMBER: &str = "associationId";
const IPV6_CIDR_BLOCK_MEMBER: &str = "ipv6CidrBlock";
const NETWORK_INTERFACE_ELEMENT: &str = "networkInterface";
const PRIVATE_IP_ADDRESS_MEMBER: &str = "privateIpAddress";
const PRIVATE_IP_ADDRESSES_SET: &str = "privateIpAddressesSet";
const PRIMARY_MEMBER: &str = "primary";

/// The element an `ec2Query` answer wraps each entry of a list in: the same `<item>` every set
/// of such an answer carries its entries under.
const SET_ENTRY: &str = "item";

/// What the ONE value a list-valued attribute is published as joins its entries with: the comma
/// every other list-valued attribute of this emulator is published with, which is also the
/// separator the reader of such an attribute splits it back on.
const LIST_SEPARATOR: &str = ",";

/// How an `ec2Query` answer spells a boolean that is set.
const REPORTED_TRUE: &str = "true";

/// The list-valued attributes an `AWS::EC2::VPC` publishes, read off the two association sets
/// Amazon EC2 reported for the VPC.
///
/// Each entry is taken from its own set's element, so the IPv4 associations are never read as
/// the IPv6 ones. BOTH attributes are published whatever the sets hold: an IPv4-only VPC is
/// associated with no IPv6 block, and the list it publishes for that attribute is the EMPTY
/// list — an attribute the VPC HAS, whose value is empty — rather than an attribute the type
/// does not publish, so a template reading it resolves to the empty list exactly as
/// CloudFormation does.
pub(in crate::state) fn vpc_list_attributes(document: &str) -> BTreeMap<String, String> {
    let mut attributes = BTreeMap::new();
    attributes.insert(
        VPC_CIDR_BLOCK_ASSOCIATIONS_ATTRIBUTE.to_string(),
        joined(&set_members(
            document,
            CIDR_BLOCK_ASSOCIATION_SET,
            ASSOCIATION_ID_MEMBER,
        )),
    );
    attributes.insert(
        VPC_IPV6_CIDR_BLOCKS_ATTRIBUTE.to_string(),
        joined(&set_members(
            document,
            IPV6_CIDR_BLOCK_ASSOCIATION_SET,
            IPV6_CIDR_BLOCK_MEMBER,
        )),
    );
    attributes
}

/// The address attributes an `AWS::EC2::NetworkInterface` publishes, read off the interface
/// record Amazon EC2 reported.
///
/// The PRIMARY address is the interface's own `PrivateIpAddress` member — "the IPv4 address of
/// the network interface within the subnet" — read as a direct child of the record so an
/// address nested in its address list cannot be mistaken for it. The SECONDARY addresses are
/// the entries of that list which are not the primary one (`$Primary`, "indicates whether this
/// IPv4 address is the primary private IPv4 address"), in that service's own order; an
/// interface with none publishes the empty list, which is the list it really has.
pub(in crate::state) fn network_interface_address_attributes(
    document: &str,
) -> BTreeMap<String, String> {
    let mut attributes = BTreeMap::new();
    if let Some(primary) = xml_scalar_children(document, NETWORK_INTERFACE_ELEMENT)
        .get(PRIVATE_IP_ADDRESS_MEMBER)
        .and_then(Value::as_str)
        .filter(|address| !address.is_empty())
    {
        attributes.insert(
            PRIMARY_PRIVATE_IP_ADDRESS_ATTRIBUTE.to_string(),
            primary.to_string(),
        );
    }
    let secondary: Vec<String> = xml_entry_structures(document, PRIVATE_IP_ADDRESSES_SET, SET_ENTRY)
        .iter()
        .filter(|entry| {
            entry.get(PRIMARY_MEMBER).and_then(Value::as_str) != Some(REPORTED_TRUE)
        })
        .filter_map(|entry| reported_member(entry, PRIVATE_IP_ADDRESS_MEMBER))
        .collect();
    attributes.insert(
        SECONDARY_PRIVATE_IP_ADDRESSES_ATTRIBUTE.to_string(),
        joined(&secondary),
    );
    attributes
}

/// One member of every entry of the `<set>` an `ec2Query` answer nests a list of STRUCTURES
/// under, in that service's own order and without the entries reporting no value for it.
///
/// Scoped to that set's own entries ([`xml_entry_structures`]), so a list elsewhere in the same
/// answer — a VPC reports an IPv4 and an IPv6 association set, each an `<item>` list — is never
/// folded into this one.
fn set_members(document: &str, set: &str, member: &str) -> Vec<String> {
    xml_entry_structures(document, set, SET_ENTRY)
        .iter()
        .filter_map(|entry| reported_member(entry, member))
        .collect()
}

/// One scalar member of a structure an answer reported, as the non-empty text it holds.
fn reported_member(
    members: &::serde_json::Map<String, Value>,
    member: &str,
) -> Option<String> {
    members
        .get(member)
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
}

/// The ONE value a list-valued attribute is published as: its entries joined, and the EMPTY
/// value for a list with no entries.
fn joined(values: &[String]) -> String {
    values.join(LIST_SEPARATOR)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a list-valued attribute of one of these types is the list Amazon EC2 reports,
    /// scoped to its own element — so one set of an answer is never read as another's — and a
    /// list with no entries is published as the EMPTY value of an attribute the resource has.
    #[test]
    fn a_vpcs_block_attributes_are_each_read_from_its_own_association_set() {
        // (the case, the answer Amazon EC2 made, the two attributes it publishes)
        let rows: &[(&str, String, &str, &str)] = &[
            (
                "an IPv4-only VPC, whose IPv6 set is reported empty",
                answered_vpc(
                    "<cidrBlockAssociationSet><item>\
                     <associationId>vpc-cidr-assoc-0a1b2c3d4e5f60718</associationId>\
                     <cidrBlock>10.0.0.0/16</cidrBlock>\
                     <cidrBlockState><state>associated</state></cidrBlockState>\
                     </item></cidrBlockAssociationSet>\
                     <ipv6CidrBlockAssociationSet></ipv6CidrBlockAssociationSet>",
                ),
                "vpc-cidr-assoc-0a1b2c3d4e5f60718",
                "",
            ),
            (
                "a dual-stack VPC with a second IPv4 block",
                answered_vpc(
                    "<cidrBlockAssociationSet>\
                     <item><associationId>vpc-cidr-assoc-0a1b2c3d4e5f60718</associationId>\
                     <cidrBlock>10.0.0.0/16</cidrBlock></item>\
                     <item><associationId>vpc-cidr-assoc-0a1b2c3d4e5f60719</associationId>\
                     <cidrBlock>10.1.0.0/16</cidrBlock></item>\
                     </cidrBlockAssociationSet>\
                     <ipv6CidrBlockAssociationSet><item>\
                     <associationId>vpc-cidr-assoc-0a1b2c3d4e5f6071a</associationId>\
                     <ipv6CidrBlock>2600:1f16:1000:100::/56</ipv6CidrBlock>\
                     </item></ipv6CidrBlockAssociationSet>",
                ),
                "vpc-cidr-assoc-0a1b2c3d4e5f60718,vpc-cidr-assoc-0a1b2c3d4e5f60719",
                "2600:1f16:1000:100::/56",
            ),
            (
                "a VPC whose answer carries neither set",
                answered_vpc(""),
                "",
                "",
            ),
        ];
        for (case, document, associations, ipv6_blocks) in rows {
            let attributes = vpc_list_attributes(document);
            assert_eq!(
                attributes
                    .get(VPC_CIDR_BLOCK_ASSOCIATIONS_ATTRIBUTE)
                    .map(String::as_str),
                Some(*associations),
                "case {case:?}: expected the IPv4 association ids {associations:?}, got \
                 {attributes:?}"
            );
            assert_eq!(
                attributes
                    .get(VPC_IPV6_CIDR_BLOCKS_ATTRIBUTE)
                    .map(String::as_str),
                Some(*ipv6_blocks),
                "case {case:?}: expected the IPv6 blocks {ipv6_blocks:?}, got {attributes:?}"
            );
        }
    }

    /// RULE, over the interface half: the primary address is the interface's own member and the
    /// secondary ones are every OTHER entry of its address list, in the reported order.
    #[test]
    fn an_interfaces_addresses_are_the_primary_and_every_other_entry() {
        let rows: &[(&str, String, Option<&str>, &str)] = &[
            (
                "an interface with one address, which is the primary one",
                answered_interface(
                    "<privateIpAddress>10.0.1.10</privateIpAddress>\
                     <privateIpAddressesSet><item>\
                     <privateIpAddress>10.0.1.10</privateIpAddress><primary>true</primary>\
                     </item></privateIpAddressesSet>",
                ),
                Some("10.0.1.10"),
                "",
            ),
            (
                "an interface with two secondary addresses",
                answered_interface(
                    "<privateIpAddress>10.0.1.10</privateIpAddress>\
                     <privateIpAddressesSet>\
                     <item><privateIpAddress>10.0.1.10</privateIpAddress>\
                     <primary>true</primary></item>\
                     <item><privateIpAddress>10.0.1.11</privateIpAddress>\
                     <primary>false</primary></item>\
                     <item><privateIpAddress>10.0.1.12</privateIpAddress>\
                     <primary>false</primary></item>\
                     </privateIpAddressesSet>",
                ),
                Some("10.0.1.10"),
                "10.0.1.11,10.0.1.12",
            ),
            (
                "an interface whose answer carries no address at all",
                answered_interface("<status>pending</status>"),
                None,
                "",
            ),
        ];
        for (case, document, primary, secondary) in rows {
            let attributes = network_interface_address_attributes(document);
            assert_eq!(
                attributes
                    .get(PRIMARY_PRIVATE_IP_ADDRESS_ATTRIBUTE)
                    .map(String::as_str),
                *primary,
                "case {case:?}: expected the primary address {primary:?}, got {attributes:?}"
            );
            assert_eq!(
                attributes
                    .get(SECONDARY_PRIVATE_IP_ADDRESSES_ATTRIBUTE)
                    .map(String::as_str),
                Some(*secondary),
                "case {case:?}: expected the secondary addresses {secondary:?}, got \
                 {attributes:?}"
            );
        }
    }

    /// One `CreateVpc` answer carrying `members` inside the VPC record it reports.
    fn answered_vpc(members: &str) -> String {
        format!(
            "<CreateVpcResponse><vpc><vpcId>vpc-0a1b2c3d4e5f60718</vpcId>\
             <cidrBlock>10.0.0.0/16</cidrBlock>{members}</vpc></CreateVpcResponse>"
        )
    }

    /// One `CreateNetworkInterface` answer, written the same way.
    fn answered_interface(members: &str) -> String {
        format!(
            "<CreateNetworkInterfaceResponse><networkInterface>\
             <networkInterfaceId>eni-0a1b2c3d4e5f60718</networkInterfaceId>\
             {members}</networkInterface></CreateNetworkInterfaceResponse>"
        )
    }
}
