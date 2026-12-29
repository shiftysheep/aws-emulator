// SPDX-License-Identifier: CC0-1.0

//! What `Ref` returns for one of the four AWS Global Accelerator types and what `Fn::GetAtt`
//! reads off it — one concern of [`super`], carried here so that family's rows live together
//! and that file stays inside the line bound this project holds a file to.
//!
//! Each of the four publishes the ARN Global Accelerator MINTS for the resource, which is also
//! what the type's `Ref` returns: `accelerator/<uuid>` for an accelerator,
//! `attachment/<uuid>` for a cross-account attachment, and those nested
//! `…/listener/<id>` and `…/listener/<id>/endpoint-group/<id>` forms for the two resources
//! that hang off one. No create of the family takes an identifier for the resource, so every
//! value here is a STAND-IN of the form that service builds, which the deployment re-points at
//! what the create really answered
//! ([`crate::state::provisioner::global_accelerator`]).
//!
//! Global Accelerator is a GLOBAL service, so these ARNs carry no Region — which is what makes
//! the stand-in the same shape as the identity the create answers with.
//!
//! An accelerator's DNS names are that service's own to announce, so what the rules give the
//! resource is the stand-in a value only the owning service can produce carries
//! ([`service_assigned_document`]), re-pointed the same way. `DualStackDnsName` is published
//! for a DUAL_STACK accelerator alone: "if you have a dual-stack accelerator, you also have a
//! second DNS name, `DualStackDnsName`" (`Accelerator$DnsName`), so an IPv4 accelerator does
//! not have that attribute at all.
//!
//! `Ipv4Addresses` and `Ipv6Addresses` are not carried, for the reason [`super::rows`] records
//! of every list-valued return value this catalogue leaves out: the attribute map is
//! string-valued, and reporting one element of a list as the whole of it would be worse than
//! reporting no value.

use super::*;

use crate::state::provisioner::global_accelerator as ga;

/// How many hexadecimal characters each nested identifier of this family's ARNs carries, as
/// that service's own ARNs spell them (`…/listener/<8 hex>/endpoint-group/<12 hex>`).
const LISTENER_ID_DIGITS: usize = 8;
const ENDPOINT_GROUP_ID_DIGITS: usize = 12;

/// What `Ref` returns for a resource of one of these types, and what `Fn::GetAtt` reads off it.
///
/// `attributes` is the map the caller is building for the resource, so a row here adds to the
/// one map every row of the table adds to.
pub(super) fn global_accelerator_return_values(
    resource_type: &str,
    properties: &Value,
    name: &str,
    scope: &Scope<'_>,
    budget: &mut Budget,
    mut attributes: BTreeMap<String, String>,
) -> (String, BTreeMap<String, String>) {
    let Some(resource_kind) = ga::resource_of(resource_type) else {
        // A type this family holds no row for is named by its own declaration, which is what
        // every type with no entry in the table gets.
        return (name.to_string(), attributes);
    };
    let arn = match resource_kind {
        ga::Resource::Accelerator => {
            let arn = globalaccelerator_arn(&format!(
                "{}/{}",
                ga::ACCELERATOR_ARN_PATH,
                generated_uuid(resource_type, name)
            ));
            attributes.insert(
                ga::DNS_NAME_ATTRIBUTE.to_string(),
                service_assigned_document(name, ga::DNS_NAME_ATTRIBUTE),
            );
            // The two static address sets are values only that service allocates, so each
            // carries the stand-in for one until the create has answered; the IPv6 set belongs
            // to a dual-stack accelerator alone, which is the one kind that has IPv6 addresses
            // at all.
            attributes.insert(
                ga::IPV4_ADDRESSES_ATTRIBUTE.to_string(),
                service_assigned_document(name, ga::IPV4_ADDRESSES_ATTRIBUTE),
            );
            if declares_dual_stack(properties, scope, budget) {
                attributes.insert(
                    ga::DUAL_STACK_DNS_NAME_ATTRIBUTE.to_string(),
                    service_assigned_document(name, ga::DUAL_STACK_DNS_NAME_ATTRIBUTE),
                );
                attributes.insert(
                    ga::IPV6_ADDRESSES_ATTRIBUTE.to_string(),
                    service_assigned_document(name, ga::IPV6_ADDRESSES_ATTRIBUTE),
                );
            }
            arn
        }
        // A listener's and an endpoint group's ARNs nest under their parent's, which the
        // declaration states as a reference the deployment has already resolved to that
        // parent's own stand-in — so the stand-in here is that path with this resource's own
        // derived identifier appended, and a declaration naming no parent falls back to an
        // accelerator path of its own, the create being what refuses it.
        ga::Resource::Listener => format!(
            "{}/{}/{}",
            declared_parent(
                properties,
                ga::ACCELERATOR_ARN_ATTRIBUTE,
                name,
                scope,
                budget
            ),
            ga::LISTENER_ARN_PATH,
            derived_digits(resource_type, name, LISTENER_ID_DIGITS, Alphabet::Lower),
        ),
        ga::Resource::EndpointGroup => format!(
            "{}/{}/{}",
            declared_parent(
                properties,
                ga::LISTENER_ARN_ATTRIBUTE,
                name,
                scope,
                budget
            ),
            ga::ENDPOINT_GROUP_ARN_PATH,
            derived_digits(
                resource_type,
                name,
                ENDPOINT_GROUP_ID_DIGITS,
                Alphabet::Lower
            ),
        ),
        ga::Resource::CrossAccountAttachment => globalaccelerator_arn(&format!(
            "{}/{}",
            ga::ATTACHMENT_ARN_PATH,
            generated_uuid(resource_type, name)
        )),
    };
    // Every one of the four publishes its own ARN as the attribute of the same name, which is
    // the string its `Ref` resolves to.
    attributes.insert(arn_attribute(resource_kind).to_string(), arn.clone());
    (arn, attributes)
}

/// The attribute each type publishes its ARN under, which is also the member the owning API
/// addresses the resource by.
fn arn_attribute(resource_kind: ga::Resource) -> &'static str {
    match resource_kind {
        ga::Resource::Accelerator => ga::ACCELERATOR_ARN_ATTRIBUTE,
        ga::Resource::Listener => ga::LISTENER_ARN_ATTRIBUTE,
        ga::Resource::EndpointGroup => ga::ENDPOINT_GROUP_ARN_ATTRIBUTE,
        ga::Resource::CrossAccountAttachment => ga::ATTACHMENT_ARN_ATTRIBUTE,
    }
}

/// Whether a declaration asks for a DUAL_STACK accelerator, which is the one kind that
/// announces a second DNS name.
fn declares_dual_stack(properties: &Value, scope: &Scope<'_>, budget: &mut Budget) -> bool {
    properties
        .get(ga::IP_ADDRESS_TYPE_PROPERTY)
        .and_then(|value| text(value, scope, 0, budget))
        .is_some_and(|declared| declared == ga::DUAL_STACK_IP_ADDRESS_TYPE)
}

/// The ARN of the PARENT a nested resource of this family hangs off, as its declaration states
/// it — evaluated through the template's intrinsics, so `ListenerArn: !Ref Listener` is the
/// stand-in that listener was given.
///
/// A declaration naming no parent falls back to an accelerator path built from this resource's
/// own name: such a declaration addresses no resource at all, and the create is what refuses
/// it.
fn declared_parent(
    properties: &Value,
    property: &str,
    name: &str,
    scope: &Scope<'_>,
    budget: &mut Budget,
) -> String {
    properties
        .get(property)
        .and_then(|value| text(value, scope, 0, budget))
        .filter(|declared| !declared.is_empty())
        .unwrap_or_else(|| {
            globalaccelerator_arn(&format!(
                "{}/{}",
                ga::ACCELERATOR_ARN_PATH,
                generated_uuid(ga::GLOBALACCELERATOR_ACCELERATOR, name)
            ))
        })
}

/// One ARN of that service: its own namespace, no Region, and the resource path given.
fn globalaccelerator_arn(resource: &str) -> String {
    ::emulator_server::emulator_arn(
        ga::GLOBALACCELERATOR_ARN_NAMESPACE,
        ga::GLOBALACCELERATOR_ARN_REGION,
        resource,
    )
}
