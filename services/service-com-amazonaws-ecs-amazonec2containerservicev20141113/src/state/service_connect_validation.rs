// SPDX-License-Identifier: CC0-1.0

//! What a SERVICE CONNECT configuration a request carries has to say for itself, before Amazon
//! ECS creates anything in Cloud Map for it.
//!
//! Two rules, both stated by the members themselves, and both about names the configuration asks
//! Amazon ECS to USE rather than about anything this store holds:
//!
//! * `ServiceConnectService$discoveryName` is "the name of the new Cloud Map service that Amazon
//!   ECS creates for this Amazon ECS service. This must be unique within the Cloud Map namespace.
//!   The name can contain up to 64 characters. The name can include lowercase letters, numbers,
//!   underscores (_), and hyphens (-). The name can't start with a hyphen." So a stated name
//!   outside that shape names no Cloud Map service Amazon ECS could create
//!   ([`service_connect_discovery_name_violation`]). WHETHER the name is free is the namespace's
//!   own membership, which is a different question and answered where that membership lives
//!   ([`super::taken_discovery_name_refusal`]).
//! * `ServiceConnectService$portName` "must match the name of one of the `portMappings` from all
//!   the containers in the task definition of this Amazon ECS service" — the same question a
//!   gateway connector's own `portName` is put ([`super::gateway_connector_port_violation`]),
//!   since a port of a service is named in exactly one place, worded as THIS surface words it
//!   ([`service_connect_port_name_message`]).
//!
//! Both hold wherever the member is submitted — the create of a service and its update alike —
//! and a configuration that breaks either is refused as the `ClientException` this surface
//! answers a Service Connect configuration it cannot serve with, with nothing written for it, so
//! no Cloud Map service is created for a name Amazon ECS would not have named one after.

use crate::ops::types::{ServiceConnectConfiguration, ServiceConnectService};

use super::{
    declares_port_mapping_named, is_valid_port_mapping_name, TaskDefinitionRecord,
    MAX_SERVICE_CONNECT_SERVICES,
};

/// How long a `discoveryName` may be — `ServiceConnectService$discoveryName`: "The name can
/// contain up to 64 characters." The LENGTH and the characters are checked by the one reading of
/// that rule this crate holds ([`super::is_valid_port_mapping_name`]), since `PortMapping$name`
/// states it in the same words; this is the bound the refusal states.
pub const MAX_SERVICE_CONNECT_DISCOVERY_NAME: usize = 64;

/// `ClientException$message` for a Service Connect entry whose `portName` names no
/// `portMappings` entry of the revision the service deploys.
///
/// RECORDED wording of this surface: the member with the value the request sent in parentheses,
/// and the rule it broke stated over the place a port is named — the named port mappings of the
/// container definitions. The gateway connector's own `portName` states the same rule in the
/// sentence that surface was recorded answering it with
/// ([`super::port_name_not_declared_message`]).
pub fn service_connect_port_name_message(port_name: &str) -> String {
    format!(
        "portName({port_name}) does not refer to any named PortMapping in the container \
         definitions."
    )
}

/// `ClientException$message` for a `discoveryName` outside the shape that member documents.
///
/// RECORDED wording: the member Amazon ECS calls it in prose, the uniqueness it is held to and
/// the shape the name has to take — the bound, then the characters, then where a hyphen may not
/// stand. Entirely fixed text, with no variable part at all: the value the request sent is the
/// caller's own and is not quoted back, and EVERY way a name can be outside the shape earns this
/// one sentence, because the member states one rule — the name Amazon ECS would create the Cloud
/// Map service under has to be a name that service accepts. The closing sentence is the
/// REFUSAL's own wording ("A hyphen can’t be the first character.", with the right single
/// quotation mark Amazon ECS words it with), not the member documentation's way of stating the
/// same rule.
pub fn service_connect_discovery_name_message() -> String {
    "The discovery name that you provided is invalid. This must be unique within the AWS Cloud \
     Map namespace. Up to 64 characters are allowed. The characters can include lowercase \
     letters, numbers, underscores (_), and hyphens (-). A hyphen can\u{2019}t be the first \
     character."
        .to_string()
}

/// The refusal a STATED `discoveryName` earns, or `None` for a name Amazon ECS can create a
/// Cloud Map service under.
///
/// The rule is the member's own: at most [`MAX_SERVICE_CONNECT_DISCOVERY_NAME`] characters, each
/// a lowercase letter, a digit, an underscore or a hyphen, and not a hyphen first — which is the
/// same rule `PortMapping$name` states, so it is asked of the one reading of it this crate holds
/// ([`super::is_valid_port_mapping_name`]) rather than spelled again here. An entry that states
/// NO name is not held to it: such an entry takes the port mapping's own name instead
/// ([`super::service_connect_discovery_name`]), which is a name of the task definition rather
/// than one this request spelled.
pub fn service_connect_discovery_name_violation(name: &str) -> Option<String> {
    (!is_valid_port_mapping_name(name)).then(service_connect_discovery_name_message)
}

/// The refusal ONE `services[]` entry earns, or `None` when both of its names are ones Amazon
/// ECS can serve the entry with.
///
/// The stated discovery name first, then the port the entry publishes on: the name is the
/// resource Amazon ECS would create, and the port is where traffic to it goes.
fn service_connect_entry_violation(
    definition: Option<&TaskDefinitionRecord>,
    entry: &ServiceConnectService,
) -> Option<String> {
    // The name the entry STATES, read exactly as the registry reads it
    // ([`super::service_connect_discovery_name`]): a member carrying nothing states no name at
    // all, and such an entry takes the port mapping's own name instead.
    let stated = entry
        .discovery_name
        .as_deref()
        .map(str::trim)
        .filter(|name| !name.is_empty());
    if let Some(stated) = stated {
        if let Some(message) = service_connect_discovery_name_violation(stated) {
            return Some(message);
        }
    }
    // A revision this store has not resolved publishes no names to judge the port against, so
    // nothing is refused for it — exactly as the gateway connector's own check reads it.
    let definition = definition?;
    (!declares_port_mapping_named(definition, &entry.port_name))
        .then(|| service_connect_port_name_message(&entry.port_name))
}

/// The refusal a `serviceConnectConfiguration` earns, or `None` when every entry of it names a
/// Cloud Map service Amazon ECS can create and a port the revision publishes.
///
/// Judged on the configuration the REQUEST carries and the revision the call leaves the service
/// on, so the create and the update are held to the same rule. A request carrying no
/// configuration, and one whose configuration turns Service Connect OFF, asks Amazon ECS for no
/// name at all and is never refused here. Bounded by this store, as every read of a
/// configuration's `services[]` is ([`MAX_SERVICE_CONNECT_SERVICES`]).
pub fn service_connect_configuration_violation(
    definition: Option<&TaskDefinitionRecord>,
    configuration: Option<&ServiceConnectConfiguration>,
) -> Option<String> {
    configuration
        .filter(|configuration| configuration.enabled)?
        .services
        .iter()
        .flatten()
        .take(MAX_SERVICE_CONNECT_SERVICES)
        .find_map(|entry| service_connect_entry_violation(definition, entry))
}
