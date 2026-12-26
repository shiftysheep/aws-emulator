// SPDX-License-Identifier: CC0-1.0

//! The AMAZON-PROVIDED PRIVATE HOSTNAME of an instance, as the DNS of the VPC that holds it
//! answers that name.
//!
//! "The private DNS hostname name assigned to the instance … The Amazon-provided DNS server
//! resolves Amazon-provided private DNS hostnames if you've enabled DNS resolution and DNS
//! hostnames in your VPC" (`Instance$PrivateDnsName`): the name an instance is given at launch is
//! the name the VPC's own DNS answers with that instance's private IPv4 address, whichever form
//! the hostname type in force gave it ([`private_dns_name_of_hostname_type`]) — `ip-<dash-separated
//! address>` under the Region's private DNS domain for an `ip-name` instance, and the instance's
//! own ID under that domain for a `resource-name` one.
//!
//! The name is read off the instance RECORD rather than re-derived here, so the name
//! `DescribeInstances` reports for an instance and the name its VPC resolves are one value: an
//! instance whose hostname type a later call settled answers the name that call gave it, and a
//! terminated instance answers nothing, holding no address any more.
//!
//! Nothing here writes: it is one reading of what the instance store already holds, for the
//! components that carry a DNS query asked inside a VPC. Those components reach it through the
//! register every in-VPC resource name of this emulator is asked for
//! ([`::service_common::vpc_resource_names`]), which this store records itself in when the
//! service is mounted ([`super::register_as_the_vpc_endpoint_names`]) — so no resolver holds a
//! copy of the instances, their names or their addresses.

use ::std::net::Ipv4Addr;

use super::*;

/// The private IPv4 address the Amazon-provided private hostname `asked` stands for inside the
/// VPC `vpc_id`, and `None` for a name no instance of that VPC answers to — which is a question
/// this reading decides nothing about rather than one it answers with no address.
///
/// `asked` is compared as a DNS name is: without the root dot a resolver accepts and without
/// regard to case, since a resolver may hand on either spelling.
///
/// A VPC that resolves no Amazon-provided private hostnames at all — either DNS attribute off —
/// answers none of them ([`ComAmazonawsEc2Amazonec2State::vpc_resolves_private_hostnames`], the
/// one reading of that question every private-hostname report of this crate takes), which is the
/// same condition under which the instance reports no private DNS name.
#[must_use]
pub fn vpc_instance_name_address(
    store: &ComAmazonawsEc2Amazonec2State,
    vpc_id: &str,
    asked: &str,
) -> Option<Ipv4Addr> {
    let asked = asked.trim().trim_end_matches('.').to_ascii_lowercase();
    if asked.is_empty() || !store.vpc_resolves_private_hostnames(Some(vpc_id)) {
        return None;
    }
    for instance in store.instances.values() {
        if instance.state == InstanceStateName::Terminated
            || instance.private_dns_name.is_empty()
            || !instance
                .private_dns_name
                .trim_end_matches('.')
                .eq_ignore_ascii_case(&asked)
        {
            continue;
        }
        if store.instance_vpc_id(instance).as_deref() != Some(vpc_id) {
            continue;
        }
        return instance.private_ip.parse::<Ipv4Addr>().ok();
    }
    None
}
