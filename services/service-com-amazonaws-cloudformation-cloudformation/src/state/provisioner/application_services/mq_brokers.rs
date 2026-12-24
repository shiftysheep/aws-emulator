// SPDX-License-Identifier: CC0-1.0

//! The lifecycle half of the `AWS::AmazonMQ::Broker` arm: whether Amazon MQ reports the broker
//! the stack created UP, and the values that type publishes which only a running broker has.
//!
//! One file of [`super::super`]'s per-type arms, dispatched to by its `Provisioner`, beside the
//! create, delete and drift read in [`super::databases_and_networks`] — a concern of its own
//! because it is the only part of the type that asks Amazon MQ about a broker it already
//! created.
//!
//! ## The rule this module implements
//!
//! `CreateBroker` is documented asynchronous ("Note: This API is asynchronous"): it answers with
//! the broker still `CREATION_IN_PROGRESS`, serving no client on its endpoints and publishing no
//! `BrokerInstances` at all. CloudFormation does not report such a resource `CREATE_COMPLETE` on
//! the strength of the accepted call ([`crate::state::stabilising`]) — it holds the resource, and
//! the stack operation behind it, until Amazon MQ reports the broker in the state it is ready in,
//! which is what makes a client that reads a broker as created read a broker that can serve
//! traffic.
//!
//! That wait is also WHEN the type's other return values exist. `Fn::GetAtt` on an
//! `AWS::AmazonMQ::Broker` reads nine values ([`MQ_BROKER_ATTRIBUTES`]), and all but the ARN are
//! Amazon MQ's own report of a broker that is up: the wire endpoints of each broker instance,
//! published one list per protocol, the addresses of the network interfaces attached to those
//! instances, and the id and revision of the configuration in force. So they are read off
//! `DescribeBroker` once that service reports the broker running
//! ([`mq_broker_ready_attributes`]), rather than being composed here from parts.

use super::*;
// Which of the attributes the type publishes are list-valued: the naming rules and this module
// answer the same names, so both read them from the one statement of that type's return values.
use crate::state::template::MQ_BROKER_LIST_ATTRIBUTES;

/// `BrokerState` once Amazon MQ has finished bringing the broker up, from that service's own
/// enum (`smithy_query(query="shape", shape="BrokerState")` answers `CREATION_FAILED |
/// CREATION_IN_PROGRESS | CRITICAL_ACTION_REQUIRED | DELETION_IN_PROGRESS | REBOOT_IN_PROGRESS |
/// REPLICA | RUNNING`).
const BROKER_STATE_RUNNING: &str = "RUNNING";

/// The `BrokerState` of the second broker of a cross-Region data-replication pair, which is up
/// and serving its primary — a broker in it is created, not still coming up.
const BROKER_STATE_REPLICA: &str = "REPLICA";

/// The `BrokerState` of a broker that is up and needs an operator's attention: the broker exists
/// and answers, so its creation is finished whatever action it is asking for.
const BROKER_STATE_CRITICAL_ACTION_REQUIRED: &str = "CRITICAL_ACTION_REQUIRED";

/// The states a broker is still being WORKED ON in: the one a create leaves it in, and the one a
/// restart does. Neither is a failure — the clock is what ends both — so each holds the wait.
const BROKER_STATES_COMING_UP: &[&str] = &["CREATION_IN_PROGRESS", "REBOOT_IN_PROGRESS"];

/// The `brokerState` member `DescribeBroker` reports a broker's state under
/// (`smithy_query(query="operation", operation="DescribeBroker")`).
const BROKER_STATE_MEMBER: &str = "brokerState";

/// The member `DescribeBroker` reports the broker's instances under, and the two members of one
/// this type publishes: the instance's wire-level protocol endpoints and the address of the
/// network interface attached to it (`smithy_query(query="shape", shape="BrokerInstance")`).
const BROKER_INSTANCES_MEMBER: &str = "brokerInstances";
/// See [`BROKER_INSTANCES_MEMBER`].
const BROKER_ENDPOINTS_MEMBER: &str = "endpoints";
/// See [`BROKER_INSTANCES_MEMBER`].
const BROKER_IP_ADDRESS_MEMBER: &str = "ipAddress";

/// The member `DescribeBroker` reports the broker's configurations under, the one of them that
/// is the configuration IN FORCE, and that record's own two members
/// (`smithy_query(query="shape", shape="Configurations,ConfigurationId")`).
const BROKER_CONFIGURATIONS_MEMBER: &str = "configurations";
/// See [`BROKER_CONFIGURATIONS_MEMBER`].
const BROKER_CURRENT_CONFIGURATION_MEMBER: &str = "current";
/// See [`BROKER_CONFIGURATIONS_MEMBER`].
const BROKER_CONFIGURATION_ID_MEMBER: &str = "id";
/// See [`BROKER_CONFIGURATIONS_MEMBER`].
const BROKER_CONFIGURATION_REVISION_MEMBER: &str = "revision";

/// The attribute the configuration in force is published under, and the attribute its revision
/// number is, as the type's own "Return values" section spells them.
const CONFIGURATION_ID_ATTRIBUTE: &str = "ConfigurationId";
/// See [`CONFIGURATION_ID_ATTRIBUTE`].
const CONFIGURATION_REVISION_ATTRIBUTE: &str = "ConfigurationRevision";

/// The attribute the addresses of the broker's network interfaces are published under.
const IP_ADDRESSES_ATTRIBUTE: &str = "IpAddresses";

/// Which list-valued attribute each endpoint URI scheme belongs to, as `(scheme, attribute)`
/// pairs.
///
/// A broker instance publishes its endpoints as ONE list of URIs
/// (`BrokerInstance$Endpoints`, "the broker's wire-level protocol endpoints"), while the
/// resource type publishes a list PER PROTOCOL — `AmqpEndpoints`, `MqttEndpoints`,
/// `OpenWireEndpoints`, `StompEndpoints` and `WssEndpoints`, each "of each broker instance as a
/// list of strings" — so the scheme of a published URI is what says which attribute carries it.
///
/// The schemes are the ones Amazon MQ publishes those protocols under: OpenWire over TLS is
/// `ssl`, AMQP is `amqp+ssl` for an ActiveMQ broker and `amqps` for a RabbitMQ one, STOMP is
/// `stomp+ssl`, MQTT is `mqtt+ssl` and the WebSocket wire is `wss`. An endpoint of any other
/// scheme belongs to no attribute of the type and is published under none.
const ENDPOINT_ATTRIBUTE_OF_SCHEME: &[(&str, &str)] = &[
    ("ssl", "OpenWireEndpoints"),
    ("amqp+ssl", "AmqpEndpoints"),
    ("amqps", "AmqpEndpoints"),
    ("stomp+ssl", "StompEndpoints"),
    ("mqtt+ssl", "MqttEndpoints"),
    ("wss", "WssEndpoints"),
];

/// What separates the scheme of a published endpoint URI from its authority.
const SCHEME_SEPARATOR: &str = "://";

/// Whether Amazon MQ reports the broker this stack created UP.
///
/// `CreateBroker` answers while the broker is still `CREATION_IN_PROGRESS`, in which it serves no
/// client and publishes no `BrokerInstances`, so the resource's creation is held open until that
/// service reports it `RUNNING` — or `REPLICA`, the state the second broker of a data-replication
/// pair is up in, or `CRITICAL_ACTION_REQUIRED`, in which the broker answers and is merely asking
/// for attention.
///
/// A broker Amazon MQ reports `CREATION_FAILED`, or no longer holds at all, is a failure: nothing
/// is going to bring it up, so the resource fails with what that service says about it rather
/// than waiting the window out.
pub(crate) async fn mq_broker_readiness(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<Readiness, Refusal> {
    let Some(reported) = read_mq_broker(ctx, region, physical_resource_id).await? else {
        return Ok(Readiness::Failed(format!(
            "Amazon MQ holds no broker {physical_resource_id}"
        )));
    };
    let state = reported
        .get(BROKER_STATE_MEMBER)
        .and_then(scalar_text)
        .unwrap_or_default();
    if matches!(
        state.as_str(),
        BROKER_STATE_RUNNING | BROKER_STATE_REPLICA | BROKER_STATE_CRITICAL_ACTION_REQUIRED
    ) {
        return Ok(Readiness::Ready);
    }
    if BROKER_STATES_COMING_UP.contains(&state.as_str()) {
        return Ok(Readiness::Pending(state));
    }
    Ok(Readiness::Failed(format!(
        "Amazon MQ reports the broker {physical_resource_id} in state {state}"
    )))
}

/// The attributes an `AWS::AmazonMQ::Broker` publishes now that Amazon MQ reports the broker up.
///
/// Every return value of the type except the ARN is read here, off that service's own record of
/// the broker: the create answers neither the broker's endpoints nor the configuration in force
/// on it, because a broker that is still coming up has neither. A broker that service no longer
/// holds publishes none rather than an invented value.
pub(crate) async fn mq_broker_ready_attributes(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<BTreeMap<String, String>, Refusal> {
    let Some(reported) = read_mq_broker(ctx, region, physical_resource_id).await? else {
        return Ok(BTreeMap::new());
    };
    Ok(broker_attributes(&reported))
}

/// Amazon MQ's own record of one broker, and `None` for a broker that service no longer holds
/// (`NotFoundException`, judged on the CODE and never on a message that carries the request's own
/// identifier).
async fn read_mq_broker(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<Option<Value>, Refusal> {
    let uri = mq_broker_uri(physical_resource_id);
    match call_rest_json(ctx, MQ_SIGNING_NAME, region, "GET", &uri, None).await {
        Ok(answered) => Ok(Some(answered)),
        Err(refusal) if refusal.code == MQ_NOT_FOUND => Ok(None),
        Err(refusal) => Err(refusal),
    }
}

/// The attributes the type publishes, read off one `DescribeBroker` answer.
///
/// The per-protocol endpoint lists and the instance addresses are LIST-valued return values
/// ([`MQ_BROKER_LIST_ATTRIBUTES`]), so each carries its entries as one value a template reads
/// with `Fn::Select` ([`crate::state::template::published_list_attribute_names`]). Every one of
/// them is published, EMPTY where the broker reports no entry for it: a RabbitMQ broker serves
/// AMQP alone and has no network interface of its own to report ("Does not apply to RabbitMQ
/// brokers"), so an attribute of the type it has nothing for is the empty list rather than a
/// missing attribute a read of it would never resolve.
///
/// The configuration's id and revision are published only where the broker reports one at all: a
/// broker given no configuration has no revision in force, so those two attributes keep the
/// stand-in the naming rules computed rather than reporting an id nothing holds.
fn broker_attributes(reported: &Value) -> BTreeMap<String, String> {
    let mut entries: BTreeMap<&str, Vec<String>> = MQ_BROKER_LIST_ATTRIBUTES
        .iter()
        .map(|attribute| (*attribute, Vec::new()))
        .collect();
    let instances = reported
        .get(BROKER_INSTANCES_MEMBER)
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default();
    for instance in instances {
        if let Some(address) = instance.get(BROKER_IP_ADDRESS_MEMBER).and_then(scalar_text) {
            push_entry(&mut entries, IP_ADDRESSES_ATTRIBUTE, address);
        }
        let endpoints = instance
            .get(BROKER_ENDPOINTS_MEMBER)
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or_default();
        for endpoint in endpoints.iter().filter_map(scalar_text) {
            if let Some(attribute) = endpoint_attribute(&endpoint) {
                push_entry(&mut entries, attribute, endpoint);
            }
        }
    }
    let mut attributes: BTreeMap<String, String> = entries
        .into_iter()
        .map(|(attribute, entries)| (attribute.to_string(), entries.join(LIST_SEPARATOR)))
        .collect();
    let current = reported
        .get(BROKER_CONFIGURATIONS_MEMBER)
        .and_then(|configurations| configurations.get(BROKER_CURRENT_CONFIGURATION_MEMBER));
    if let Some(current) = current {
        for (attribute, member) in [
            (CONFIGURATION_ID_ATTRIBUTE, BROKER_CONFIGURATION_ID_MEMBER),
            (
                CONFIGURATION_REVISION_ATTRIBUTE,
                BROKER_CONFIGURATION_REVISION_MEMBER,
            ),
        ] {
            if let Some(value) = current.get(member).and_then(scalar_text) {
                attributes.insert(attribute.to_string(), value);
            }
        }
    }
    attributes
}

/// What separates the entries of a list-valued attribute published as ONE value
/// ([`crate::state::template::published_list_attribute_names`]).
const LIST_SEPARATOR: &str = ",";

/// Add `entry` to the list-valued attribute `attribute`, which every caller takes from the
/// catalogue the map was built from.
fn push_entry(entries: &mut BTreeMap<&str, Vec<String>>, attribute: &str, entry: String) {
    if let Some(held) = entries.get_mut(attribute) {
        held.push(entry);
    }
}

/// Which list-valued attribute a published endpoint URI belongs to, by its SCHEME
/// ([`ENDPOINT_ATTRIBUTE_OF_SCHEME`]), and `None` for a URI whose scheme is no protocol the type
/// publishes a list for.
fn endpoint_attribute(endpoint: &str) -> Option<&'static str> {
    let (scheme, _) = endpoint.split_once(SCHEME_SEPARATOR)?;
    ENDPOINT_ATTRIBUTE_OF_SCHEME
        .iter()
        .find(|(published, _)| *published == scheme)
        .map(|(_, attribute)| *attribute)
}

#[cfg(test)]
mod tests {
    use super::*;
    // The WHOLE catalogue of the type's return values, which only the test below that compares
    // the two halves of it reads.
    use crate::state::template::MQ_BROKER_ATTRIBUTES;

    /// One row of the table below: the case, Amazon MQ's own report of the broker, and what each
    /// list-valued attribute the type publishes must then carry.
    type Row = (&'static str, Value, [(&'static str, &'static str); 6]);

    /// RULE: every return value the type publishes is read off Amazon MQ's own report of the
    /// broker — the per-protocol endpoint lists and the instance addresses as the entries that
    /// report carries, and the configuration in force as the id and revision it names.
    ///
    /// The rows span the engines a broker runs and what each of them reports: an ActiveMQ broker
    /// publishing all five wires and an ENI address, a RabbitMQ broker publishing AMQP alone and
    /// no address at all, a MULTI-instance broker whose lists carry one entry per instance, and a
    /// broker that is up and reports no instance yet.
    #[test]
    fn a_broker_publishes_the_values_amazon_mq_reports_for_it() {
        let rows: [Row; 4] = [
            (
                "an ActiveMQ broker, which serves all five wires",
                ::serde_json::json!({
                    "brokerInstances": [{
                        "ipAddress": "10.0.0.7",
                        "endpoints": [
                            "ssl://host:61617",
                            "amqp+ssl://host:5671",
                            "stomp+ssl://host:61614",
                            "mqtt+ssl://host:8883",
                            "wss://host:61619",
                        ],
                    }],
                }),
                [
                    ("AmqpEndpoints", "amqp+ssl://host:5671"),
                    ("IpAddresses", "10.0.0.7"),
                    ("MqttEndpoints", "mqtt+ssl://host:8883"),
                    ("OpenWireEndpoints", "ssl://host:61617"),
                    ("StompEndpoints", "stomp+ssl://host:61614"),
                    ("WssEndpoints", "wss://host:61619"),
                ],
            ),
            (
                "a RabbitMQ broker, which serves AMQP alone and has no ENI address",
                ::serde_json::json!({
                    "brokerInstances": [{ "endpoints": ["amqps://rabbit:5671"] }],
                }),
                [
                    ("AmqpEndpoints", "amqps://rabbit:5671"),
                    ("IpAddresses", ""),
                    ("MqttEndpoints", ""),
                    ("OpenWireEndpoints", ""),
                    ("StompEndpoints", ""),
                    ("WssEndpoints", ""),
                ],
            ),
            (
                "a broker of two instances, each publishing its own endpoint",
                ::serde_json::json!({
                    "brokerInstances": [
                        { "endpoints": ["amqps://one:5671"], "ipAddress": "10.0.0.1" },
                        { "endpoints": ["amqps://two:5671"], "ipAddress": "10.0.0.2" },
                    ],
                }),
                [
                    ("AmqpEndpoints", "amqps://one:5671,amqps://two:5671"),
                    ("IpAddresses", "10.0.0.1,10.0.0.2"),
                    ("MqttEndpoints", ""),
                    ("OpenWireEndpoints", ""),
                    ("StompEndpoints", ""),
                    ("WssEndpoints", ""),
                ],
            ),
            (
                "a broker reporting no instance at all",
                ::serde_json::json!({ "brokerState": "RUNNING" }),
                [
                    ("AmqpEndpoints", ""),
                    ("IpAddresses", ""),
                    ("MqttEndpoints", ""),
                    ("OpenWireEndpoints", ""),
                    ("StompEndpoints", ""),
                    ("WssEndpoints", ""),
                ],
            ),
        ];
        for (case, reported, published) in rows {
            let attributes = broker_attributes(&reported);
            for (attribute, wanted) in published {
                let read = attributes.get(attribute).map(String::as_str);
                assert_eq!(
                    read,
                    Some(wanted),
                    "case {case:?}: expected {attribute} {wanted:?}, got {read:?} in \
                     {attributes:?}"
                );
            }
            // A report naming no configuration publishes neither of the two values that name
            // one, so a stack reading either keeps what the naming rules computed.
            for attribute in [CONFIGURATION_ID_ATTRIBUTE, CONFIGURATION_REVISION_ATTRIBUTE] {
                assert!(
                    !attributes.contains_key(attribute),
                    "case {case:?}: expected no {attribute} for a broker reporting no \
                     configuration, got {attributes:?}"
                );
            }
        }
    }

    /// The configuration IN FORCE is published as the id and the revision Amazon MQ names for
    /// it, and the PENDING one — a revision the broker has not taken on yet — is no part of
    /// either value.
    #[test]
    fn the_configuration_in_force_is_what_the_broker_publishes() {
        let reported = ::serde_json::json!({
            "configurations": {
                "current": { "id": "c-1111", "revision": 3 },
                "pending": { "id": "c-1111", "revision": 4 },
            },
        });
        let attributes = broker_attributes(&reported);
        for (attribute, wanted) in [
            (CONFIGURATION_ID_ATTRIBUTE, "c-1111"),
            (CONFIGURATION_REVISION_ATTRIBUTE, "3"),
        ] {
            let read = attributes.get(attribute).map(String::as_str);
            assert_eq!(
                read,
                Some(wanted),
                "case \"a broker with a pending revision\": expected {attribute} {wanted:?}, \
                 got {read:?} in {attributes:?}"
            );
        }
    }

    /// Every attribute this module publishes is one the type's own catalogue names, and the
    /// scheme table covers every per-protocol list in it: a name in one and not the other would
    /// make a read of it resolve to nothing a template could use.
    #[test]
    fn the_published_names_are_the_types_own() {
        for (scheme, attribute) in ENDPOINT_ATTRIBUTE_OF_SCHEME {
            assert!(
                MQ_BROKER_LIST_ATTRIBUTES.contains(attribute),
                "case {scheme:?}: expected {attribute:?} among the type's list-valued return \
                 values {MQ_BROKER_LIST_ATTRIBUTES:?}"
            );
        }
        for attribute in [
            CONFIGURATION_ID_ATTRIBUTE,
            CONFIGURATION_REVISION_ATTRIBUTE,
            IP_ADDRESSES_ATTRIBUTE,
        ] {
            assert!(
                MQ_BROKER_ATTRIBUTES.contains(&attribute),
                "case {attribute:?}: expected it among the type's return values \
                 {MQ_BROKER_ATTRIBUTES:?}"
            );
        }
        // And every per-protocol list the type publishes has a scheme that fills it.
        for attribute in MQ_BROKER_LIST_ATTRIBUTES
            .iter()
            .filter(|attribute| **attribute != IP_ADDRESSES_ATTRIBUTE)
        {
            assert!(
                ENDPOINT_ATTRIBUTE_OF_SCHEME
                    .iter()
                    .any(|(_, published)| published == attribute),
                "case {attribute:?}: expected a published URI scheme that fills it"
            );
        }
    }
}
