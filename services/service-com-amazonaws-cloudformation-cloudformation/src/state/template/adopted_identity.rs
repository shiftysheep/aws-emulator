// SPDX-License-Identifier: CC0-1.0

//! What the conventional return values of a resource become once the OWNING service has
//! assigned the resource its identity.
//!
//! [`super::adopt_identity`] is the one place a resource takes over an identifier that is not
//! the one the naming rules computed. The `Id`/`<Type>Id` attributes are brought into step
//! with it there; this module is the other half of that step — the names a resource's ARN is
//! read off ([`super::arn_attributes`]).
//!
//! The rule: where the identifier an owning service assigned IS an Amazon Resource Name, that
//! ARN is the resource's ARN, so the `Arn`/`<Type>Arn`/`ARN`/`<Type>ARN` names resolve to it
//! rather than to the one CloudFormation synthesized from the stand-in name the resource was
//! given before it existed. It is the same reading [`super::known_arn`] already applies to a
//! record — a physical id that is an ARN is that resource's ARN — applied at the moment the id
//! arrives, so `Ref` and `Fn::GetAtt … Arn` over one resource cannot name two different
//! things and a client that feeds the attribute to the owning service's own calls addresses
//! the resource the stack made.

use super::*;

/// The prefix every Amazon Resource Name begins with, which is how a value is read as one
/// ([`super::known_arn`]).
///
/// `pub(crate)` because that reading is not this module's alone: the provisioning arms ask the
/// same question of a value an owning service reported
/// ([`crate::state::provisioner::reconcile_inline_subscriptions`] of a listed subscription's
/// identifier), and a second spelling of it would be a second rule.
pub(crate) const ARN_PREFIX: &str = "arn:";

/// Bring the names a resource's ARN is read off into step with the identity it has just
/// adopted.
///
/// Two conditions, both of them about what is KNOWN about the resource rather than about its
/// type:
///
/// 1. the adopted identity has to BE an ARN — for a type whose identifier is an id, a name or
///    a composite of its declared properties, nothing about the resource's ARN was learnt, so
///    the conventional ARN stands;
/// 2. the type's own published return values must carry no ARN of their own. Where the
///    catalogue publishes one (`AWS::SNS::Topic`'s `TopicArn`, `AWS::SQS::Queue`'s `Arn`),
///    that value is the type's documented ARN and wins here exactly as it wins over the
///    convention in [`super::conventional_attributes`], and re-pointing only some of the
///    spellings would leave one resource reporting two ARNs.
pub(super) fn repoint_arn_attributes(resource: &mut StoredResource) {
    if !resource.physical_resource_id.starts_with(ARN_PREFIX) {
        return;
    }
    if published_attribute_names(&resource.resource_type)
        .iter()
        .any(|attribute| names_an_arn(attribute))
    {
        return;
    }
    let arn = resource.physical_resource_id.clone();
    for (attribute, value) in arn_attributes(&resource.resource_type, &arn) {
        // An attribute the convention already gave the resource is re-pointed; a new one is
        // added only while the resource is under its attribute bound, which is the same cap
        // the adopted identity's own attributes are held to.
        if resource.attributes.contains_key(&attribute)
            || resource.attributes.len() < MAX_ATTRIBUTES_PER_RESOURCE
        {
            resource.attributes.insert(attribute, value);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A record as [`super::super::provision`] leaves it before the deployment runs: the
    /// conventional attributes computed around the stand-in name, under the type and the
    /// physical id the row states.
    fn recorded(
        resource_type: &str,
        physical_resource_id: &str,
        attributes: &[(&str, &str)],
    ) -> StoredResource {
        StoredResource {
            logical_id: "ARes".to_string(),
            resource_type: resource_type.to_string(),
            physical_resource_id: physical_resource_id.to_string(),
            attributes: attributes
                .iter()
                .map(|(name, value)| ((*name).to_string(), (*value).to_string()))
                .collect(),
            metadata: None,
            properties: Value::Null,
            materialised: true,
            deletion_policy: None,
            update_replace_policy: None,
        }
    }

    /// The ARN this emulator's uniform convention mints for a resource of `AWS::SNS::Subscription`
    /// before anything exists: the service segment as the namespace and the type segment as the
    /// resource path, around the stand-in name.
    const MINTED: &str = "arn:aws:sns:us-east-1:000000000000:subscription/a-stack-ARes-0123456789";

    /// The ARN Amazon SNS mints for a subscription: the topic's own ARN with the id that
    /// service drew for the subscription appended.
    const SUBSCRIPTION_ARN: &str =
        "arn:aws:sns:us-east-1:000000000000:a-topic:09be905e-a4dd-4dfb-9e00-58ab6ce2e43a";

    /// One row of the table below: a record, the identity its owning service assigned it, and
    /// what its ARN names must then read.
    struct Adoption {
        case: &'static str,
        resource_type: &'static str,
        identity: &'static str,
        /// The attributes the record carried before the identity arrived.
        before: &'static [(&'static str, &'static str)],
        /// The `(attribute, value)` pairs the record must carry after it.
        expected: &'static [(&'static str, &'static str)],
    }

    /// RULE: where the identifier an owning service assigned IS an ARN and the type's published
    /// return values carry no ARN of their own, every name the resource's ARN is read off
    /// answers that identifier; otherwise the ARN the record already carried stands.
    ///
    /// The rows span what the rule generalises over: an identity that is an ARN against one that
    /// is not, and a type the catalogue publishes an ARN for against one it does not.
    #[test]
    fn an_adopted_arn_is_the_arn_every_name_reads() {
        const QUEUE_ARN: &str = "arn:aws:sqs:us-east-1:000000000000:a-queue";
        const TOPIC_ARN: &str = "arn:aws:sns:us-east-1:000000000000:a-topic";
        const IP_SET_ARN: &str = "arn:aws:waf-regional:us-east-1:000000000000:ipset/a-set";
        let rows: &[Adoption] = &[
            Adoption {
                case: "a subscription, whose identity Amazon SNS minted and is its ARN",
                resource_type: SNS_SUBSCRIPTION,
                identity: SUBSCRIPTION_ARN,
                before: &[("Arn", MINTED), ("SubscriptionArn", MINTED), ("ARN", MINTED)],
                expected: &[
                    ("Arn", SUBSCRIPTION_ARN),
                    ("SubscriptionArn", SUBSCRIPTION_ARN),
                    ("ARN", SUBSCRIPTION_ARN),
                    ("SubscriptionARN", SUBSCRIPTION_ARN),
                ],
            },
            Adoption {
                case: "a queue, whose identity is its url rather than an ARN",
                resource_type: SQS_QUEUE,
                identity: "https://sqs.us-east-1.amazonaws.com/000000000000/a-queue",
                before: &[("Arn", QUEUE_ARN)],
                expected: &[("Arn", QUEUE_ARN)],
            },
            Adoption {
                case: "a topic, whose own published return values carry its ARN",
                resource_type: SNS_TOPIC,
                identity: TOPIC_ARN,
                before: &[("TopicArn", TOPIC_ARN)],
                expected: &[("TopicArn", TOPIC_ARN)],
            },
            Adoption {
                case: "a type whose owning service assigned it an id rather than an ARN",
                resource_type: "AWS::WAFRegional::IPSet",
                identity: "0f4a7c1e-6a4b-4c0d-8a7e-2b1c3d4e5f60",
                before: &[("Arn", IP_SET_ARN)],
                expected: &[("Arn", IP_SET_ARN)],
            },
        ];
        for Adoption {
            case,
            resource_type,
            identity,
            before,
            expected,
        } in rows
        {
            let mut resource = recorded(resource_type, "a-stack-ARes-0123456789", before);
            super::super::adopt_identity(&mut resource, (*identity).to_string());
            assert_eq!(
                resource.physical_resource_id, *identity,
                "case {case:?}: the record must carry the identity it adopted, got {:?}",
                resource.physical_resource_id
            );
            for (attribute, value) in *expected {
                assert_eq!(
                    resource.attributes.get(*attribute).map(String::as_str),
                    Some(*value),
                    "case {case:?}: expected {attribute} to read {value:?}, got {:?}",
                    resource.attributes.get(*attribute)
                );
            }
        }
    }
}
