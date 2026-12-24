// SPDX-License-Identifier: CC0-1.0

//! The Amazon MQ BROKER row — what `Ref` returns for one and what `Fn::GetAtt` reads off it —
//! carried in a file of its own so that type's row lives together and [`super`] stays inside the
//! line bound this project holds a file to.

use super::*;

/// The one return value of an [`MQ_BROKER`] these naming rules can COMPUTE: the broker's own
/// ARN, which Amazon MQ builds around the id it minted.
const BROKER_ARN_ATTRIBUTE: &str = "Arn";

/// What `Ref` returns for the broker an `AWS::AmazonMQ::Broker` declares, and what `Fn::GetAtt`
/// reads off it.
///
/// "Ref returns the Amazon MQ broker ID", which Amazon MQ MINTS — `CreateBroker` takes a broker
/// NAME and answers with the `brokerId` it generated — so the identifier computed here is a
/// stand-in of that service's own shape, which `super::super::provisioning` re-points at the id
/// the create answered with ([`identity_is_service_assigned`] names the type).
///
/// Every OTHER attribute the type publishes ([`MQ_BROKER_ATTRIBUTES`]) is a value only Amazon MQ
/// can produce — the wire endpoints of each broker instance, the ENI addresses attached to them
/// and the configuration revision in force on the broker, none of which exists until that service
/// has brought the broker up — so each stands in until the broker reports itself running and its
/// own record is read off it
/// ([`crate::state::provisioner::mq_brokers::mq_broker_ready_attributes`]).
pub(super) fn broker_return_values(
    region: &str,
    name: &str,
    resource_type: &str,
    mut attributes: BTreeMap<String, String>,
) -> (String, BTreeMap<String, String>) {
    let id = format!("{MQ_BROKER_ID_PREFIX}{}", generated_uuid(resource_type, name));
    for attribute in MQ_BROKER_ATTRIBUTES {
        let value = if *attribute == BROKER_ARN_ATTRIBUTE {
            ::emulator_server::emulator_arn(
                MQ_ARN_NAMESPACE,
                region,
                &format!("broker:{name}:{id}"),
            )
        } else {
            service_assigned_document(name, attribute)
        };
        attributes.insert((*attribute).to_string(), value);
    }
    (id, attributes)
}
