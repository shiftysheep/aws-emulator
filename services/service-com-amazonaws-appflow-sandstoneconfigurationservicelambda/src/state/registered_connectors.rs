// SPDX-License-Identifier: CC0-1.0

//! The custom connectors this ACCOUNT registered: what `RegisterConnector` stores and what
//! `DescribeConnector` and `DescribeConnectors` report back.
//!
//! A registration is identified by its `connectorLabel` — "the name is unique for each
//! `ConnectorRegistration` in your Amazon Web Services account"
//! (`smithy_query(query="doc", shape="RegisterConnectorRequest", member="connectorLabel")`)
//! — and that label is the handle every later call on one takes: `DescribeConnector` names
//! it to read one, `UnregisterConnector` to take one away, `CreateConnectorProfile` to make
//! a profile an instance of one. So the label is the key the registrations are held under
//! ([`super::ComAmazonawsAppflowSandstoneconfigurationservicelambdaState::registered_connectors`]).
//!
//! What a read of a registration reports splits in two:
//!
//! * what the REGISTER call stated and AppFlow recorded — the label, the description, the
//!   provisioning type and configuration, the instant the registration was made and the
//!   principal that made it — which is held here;
//! * what the CONNECTOR publishes about itself — its name, its owner, its version, the
//!   connection modes it supports and the data transfer types it moves — which AppFlow learns
//!   by calling the connector's own Lambda while registering it
//!   ([`super::published_connector_configuration`]) and RETAINS here, so every read of the
//!   registration reports it. A connector that published nothing leaves those members unset
//!   rather than filled with values nothing published.

use crate::ops::types::{ConnectorDetail, ConnectorProvisioningConfig};

/// The most connector registrations one account's store may hold, which `RegisterConnector`
/// refuses to exceed with the modelled `ServiceQuotaExceededException`.
///
/// CHOSEN, not documented: AppFlow publishes no quota for custom connector registrations the
/// way it publishes the soft quota of 100 connector profiles
/// ([`super::MAX_CONNECTOR_PROFILES_PER_ACCOUNT`]), so this is the emulator's own bound — the
/// same order as the published profile quota, and what keeps a long-lived process from
/// growing this map without limit.
pub const MAX_REGISTERED_CONNECTORS_PER_ACCOUNT: usize = 100;

/// One custom connector this account registered, as `RegisterConnector` stored it.
///
/// [`ConnectorRegistration::detail`] is the registration as every read of it reports it (the
/// modelled `ConnectorDetail`); the rest is what the register call carried and no answer
/// states — the provisioning configuration, which names the Lambda the connector is deployed
/// as, and the `@idempotencyToken` of the call that stored the registration.
#[derive(Debug, Clone, Default)]
pub struct ConnectorRegistration {
    /// The registration as it is reported: by `DescribeConnectors` directly, and by
    /// `DescribeConnector` as the configuration projected from it
    /// ([`super::registered_connector_configuration`]).
    pub detail: ConnectorDetail,
    /// How the connector is provisioned — the Lambda the caller deployed it as. Part of the
    /// registration the caller stated, so a read of the registration reports it
    /// ([`super::registered_connector_configuration`] fills
    /// `ConnectorConfiguration$connectorProvisioningConfig` from it), and it is what makes a
    /// retried register carrying the same `@idempotencyToken` the same request only when it
    /// names the same Lambda ([`connector_registration_descriptor`]).
    pub connector_provisioning_config: Option<ConnectorProvisioningConfig>,
    /// What the connector PUBLISHED about itself that only the configuration a read projects
    /// reports, so the detail above has no member for it: the API versions it publishes, the
    /// credentials it takes and the runtime settings it needs
    /// ([`super::PublishedConnectorContract`]). Everything else the connector published is in
    /// the detail, because every listing of the registration reports it too.
    pub published: super::PublishedConnectorContract,
    /// The `@idempotencyToken` of the `RegisterConnector` that stored this registration, when
    /// it carried one. Held HERE rather than in a store-wide map, so the token is reclaimed by
    /// `UnregisterConnector` with the registration it identifies — the same reading a connector
    /// profile's token gets ([`super::ConnectorProfileRecord::client_token`]).
    pub client_token: Option<String>,
    /// The `@idempotencyToken` of the LAST `UpdateConnectorRegistration` that re-pointed this
    /// registration, when it carried one. Held beside the registration that token applied, so a
    /// retry of that same update is answered without re-applying it. Separate from
    /// [`ConnectorRegistration::client_token`], which belongs to the register: the two
    /// operations are different calls and their tokens are their own — the reading a connector
    /// profile's two tokens get ([`super::ConnectorProfileRecord::last_update_client_token`]).
    pub last_update_client_token: Option<String>,
}

/// The registration one `RegisterConnector` carries, as one comparable value: every member
/// the operation persists of what the REQUEST stated, with the provisioning configuration
/// rendered by the service's own codec.
///
/// It exists for ONE comparison — the contract's "If you specify input parameters that differ
/// from your first request, an error occurs" (`smithy_query(query="doc",
/// shape="RegisterConnectorRequest", member="clientToken")`) — and `serde_json::Value`'s own
/// equality decides it. Built on demand for that comparison, never stored and never put on
/// the wire, exactly as a connector profile's descriptor is
/// ([`super::connector_profile_descriptor`]).
///
/// `None` when the codec cannot render the configuration: the comparison is then impossible
/// rather than false, which the caller reports as a server fault instead of blaming the
/// request.
pub fn connector_registration_descriptor(
    connector_label: &str,
    description: Option<&str>,
    connector_provisioning_type: Option<&str>,
    connector_provisioning_config: Option<&ConnectorProvisioningConfig>,
) -> Option<::serde_json::Value> {
    let config = match connector_provisioning_config {
        Some(config) => super::rendered_shape(&ConnectorProvisioningConfig::SCHEMA, config)?,
        None => ::serde_json::Value::Null,
    };
    Some(::serde_json::json!({
        "connectorLabel": connector_label,
        "description": description,
        "connectorProvisioningType": connector_provisioning_type,
        "connectorProvisioningConfig": config,
    }))
}

/// The message of the `ConflictException` a `RegisterConnector` is refused with when the
/// account already holds a registration under that label — "the name is unique for each
/// `ConnectorRegistration` in your Amazon Web Services account".
///
/// Opened like every other conflict this service states ([`super::conflict`]); the label is
/// the only variable part and is taken verbatim from the request, and the sentence carries no
/// terminating period.
pub fn connector_label_already_exists(connector_label: &str) -> String {
    super::conflict(&format!(
        "Connector with label {connector_label} already exists"
    ))
}

/// The message of the `ResourceNotFoundException` a `DescribeConnector` naming a
/// `connectorLabel` this account holds no registration under is refused with.
///
/// A label is resolvable only while a registration AppFlow accepted is held under it, so a
/// lookup that misses — a label nothing was ever registered under, one whose registration was
/// refused, and one an `UnregisterConnector` took away — is this one absence. Fixed text plus
/// the label, taken verbatim from the request, and the sentence closes with a period.
///
/// This operation's own sentence, not a formatter the other label-addressed operations share:
/// AppFlow words one absent registration differently per operation, so an
/// `UnregisterConnector` states [`connector_with_label_does_not_exist`] and an
/// `UpdateConnectorRegistration` the label-free [`super::DESIRED_RESOURCE_ABSENT`].
pub fn no_connector_with_label(connector_label: &str) -> String {
    format!("Connector with label {connector_label} not found.")
}

/// The message of the `ResourceNotFoundException` an `UnregisterConnector` naming a
/// `connectorLabel` this account holds no registration under is refused with.
///
/// Fixed text around the one variable part: the opening `Connector with Label ` — with the
/// capital on `Label` that only this operation's sentence carries — and the closing
/// ` does not exist`, with NO terminating period. The label between them is taken verbatim
/// from the request.
///
/// A label nothing was ever registered under and one an earlier unregister already took away
/// are the same absence to the caller, so both are this sentence.
pub fn connector_with_label_does_not_exist(connector_label: &str) -> String {
    format!("Connector with Label {connector_label} does not exist")
}

/// The message of the `ValidationException` a `RegisterConnector` that names no Lambda is
/// refused with.
///
/// A custom connector IS the Lambda it was deployed as — "before you can register the
/// connector, you must deploy the associated AWS lambda function in your account"
/// (`smithy_query(query="doc", shape="RegisterConnector")`), and `LambdaArn` is the one thing
/// a `ConnectorProvisioningConfig` carries — so a request whose provisioning configuration
/// names none states no connector to register at all.
pub const REGISTRATION_NAMES_NO_LAMBDA: &str =
    "connectorProvisioningConfig must name the lambda the connector is deployed as";

/// The message of the `ValidationException` a `RegisterConnector` that names no label is
/// refused with.
///
/// The label is what identifies one registration in the account, so a request carrying none
/// names nothing the account could hold the registration under, nor anything a later
/// `DescribeConnector` or `UnregisterConnector` could address.
pub const REGISTRATION_NAMES_NO_LABEL: &str =
    "connectorLabel must be specified to register a connector";

/// The message of the `ConflictException` an UNFORCED `UnregisterConnector` is refused with
/// while a connector profile of this account is still an instance of the connector, naming
/// the profile that uses it.
///
/// "Indicates whether Amazon AppFlow should unregister the connector, even if it is currently
/// in use in one or more connector profiles" (`smithy_query(query="doc",
/// shape="UnregisterConnectorRequest", member="forceDelete")`), so an unforced unregister of a
/// connector in use is the conflict — worded like the one an unforced `DeleteConnectorProfile`
/// of a profile a flow still names is refused with
/// ([`super::connector_profile_is_in_use`]).
pub fn registered_connector_is_in_use(
    connector_label: &str,
    connector_profile_name: &str,
) -> String {
    super::conflict(&format!(
        "Connector with label {connector_label} is in use by the connector profile \
         {connector_profile_name}, please set forceDelete to true or delete the connector \
         profile first."
    ))
}
