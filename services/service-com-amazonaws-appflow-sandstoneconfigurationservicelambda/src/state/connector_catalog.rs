// SPDX-License-Identifier: CC0-1.0

//! The catalog of connectors Amazon Web Services MANAGES: the connectors every account can
//! build a flow with without registering anything of its own.
//!
//! A connector is either one AppFlow itself manages — a property of the service, the same for
//! every caller, held as the table [`super::VENDED_CONNECTORS`] — or one an account registered
//! (`RegisterConnector`, held per account in
//! [`super::ComAmazonawsAppflowSandstoneconfigurationservicelambdaState::registered_connectors`]).
//! This module is the first family as a LISTING of connectors reports it: one
//! `ConnectorDetail` per connector AppFlow manages, projected from that connector's own
//! capability record so an entry cannot claim a direction the rest of the service denies.
//!
//! Recorded behaviour decides the three things the model does not state about a managed entry:
//! AppFlow reports it under the UPPER-CASE spelling of the token it publishes that connector as
//! ([`managed_connector_token`]), states the account that owns and registered it as the
//! provider itself ([`MANAGED_CONNECTOR_OWNER`]) at [`MANAGED_CONNECTOR_VERSION`], and leaves
//! every member that belongs to a REGISTRATION unset — an application type, a provisioning
//! type, the instant of a registration and the data transfer types a connector declares are
//! what a caller's own connector publishes about itself, and nobody registered these.

use crate::ops::types::ConnectorDetail;

/// Who owns a connector AppFlow manages, and who registered it: the provider itself, under the
/// name every managed entry of a listing carries.
///
/// Recorded behaviour — the model gives `ConnectorDetail$connectorOwner` and
/// `$registeredBy` no value of their own (`smithy_query(query="shape",
/// shape="ConnectorDetail")`: free-form strings) — and the same name for both, because a
/// connector the service manages was put there by the service.
pub const MANAGED_CONNECTOR_OWNER: &str = "AWS";

/// The `connectorVersion` every managed entry of a listing carries.
///
/// Recorded behaviour: a connector AppFlow manages is versioned by the service rather than by a
/// caller's deployment, and the service publishes one version for all of them, where a
/// registered connector reports whatever version its own Lambda published
/// ([`super::PublishedConnectorContract`]).
pub const MANAGED_CONNECTOR_VERSION: &str = "1.0";

/// Each connector a listing of the catalog publishes under a NAME that is not the one AppFlow
/// publishes for that connector's application elsewhere: the `ConnectorType` and the
/// description a managed entry carries.
///
/// A managed entry's `connectorDescription` is the human name of the application the connector
/// reaches, which for nearly every connector is the name AppFlow publishes for it
/// ([`super::VendedConnector::description`], what a `ConnectorConfiguration` describes it by).
/// Recorded behaviour for the two that differ: the catalog names them as the service's own
/// products rather than as the applications they feed, so a client reading a managed entry sees
/// these names. Stated as an override beside the catalog rather than in the capability record,
/// because the record answers a different question — what a flow may do with the connector —
/// and a configuration read of either one still describes it as its application.
pub const MANAGED_CONNECTOR_NAMES: [(&str, &str); 2] = [
    ("LookoutMetrics", "AWS Locke"),
    ("CustomerProfiles", "Customer Profiles"),
];

/// The prefix of the position a managed entry of a listing is ordered and resumed at. Ordered
/// before [`REGISTRATION_POSITION`], so a listing reports the catalog the service manages and
/// then the registrations the account holds.
const MANAGED_POSITION: &str = "aws-managed:";

/// The prefix of the position one of the account's own registrations is ordered and resumed at
/// (see [`MANAGED_POSITION`]).
const REGISTRATION_POSITION: &str = "registered:";

/// The token AppFlow reports a managed connector's `connectorName`, `connectorLabel` and
/// `connectorType` under in a listing: the UPPER-CASE spelling of the token AppFlow publishes
/// that connector as ([`super::published_connector_token`], so the connector AppFlow publishes
/// under a token of its own is reported under that token and not under the modelled type).
///
/// Recorded behaviour, and the reason a listing states a token where the modelled
/// `ConnectorType` enum spells the same connector in mixed case: a client that filters a
/// listing for a connector is comparing against this spelling.
#[must_use]
pub fn managed_connector_token(connector_type: &str) -> String {
    super::published_connector_token(connector_type).to_uppercase()
}

/// What a managed entry describes the connector as: the override
/// [`MANAGED_CONNECTOR_NAMES`] states for it, and the name AppFlow publishes for the
/// application it reaches for every other connector.
#[must_use]
pub fn managed_connector_name(connector: &super::VendedConnector) -> &'static str {
    MANAGED_CONNECTOR_NAMES
        .iter()
        .find(|(connector_type, _)| *connector_type == connector.connector_type)
        .map_or(connector.description, |(_, name)| *name)
}

/// The connection modes a managed connector supports, in the order a listing reports them:
/// reading from the application before writing to it, and only the directions that connector's
/// own capability record says a flow can use it in.
#[must_use]
pub fn managed_connector_modes(connector: &super::VendedConnector) -> Vec<String> {
    let mut modes: Vec<String> = Vec::with_capacity(2);
    if connector.can_use_as_source {
        modes.push(super::CONNECTOR_MODE_SOURCE.to_string());
    }
    if connector.can_use_as_destination {
        modes.push(super::CONNECTOR_MODE_DESTINATION.to_string());
    }
    modes
}

/// One connector AppFlow manages, as a listing of connectors reports it.
///
/// Everything is projected from that connector's own record: the token it is published under,
/// the application it reaches and the directions a flow may use it in. The members a
/// REGISTRATION fills — `applicationType`, `connectorProvisioningType`, `registeredAt` and
/// `supportedDataTransferTypes` — are left unset, because a managed connector is not one a
/// caller deployed and nothing published them.
#[must_use]
pub fn managed_connector_detail(connector: &super::VendedConnector) -> ConnectorDetail {
    let token = managed_connector_token(connector.connector_type);
    ConnectorDetail {
        connector_description: Some(managed_connector_name(connector).to_string()),
        connector_name: Some(token.clone()),
        connector_owner: Some(MANAGED_CONNECTOR_OWNER.to_string()),
        connector_version: Some(MANAGED_CONNECTOR_VERSION.to_string()),
        connector_type: Some(token.clone()),
        connector_label: Some(token),
        connector_modes: Some(managed_connector_modes(connector)),
        registered_by: Some(MANAGED_CONNECTOR_OWNER.to_string()),
        ..ConnectorDetail::default()
    }
}

/// The whole catalog AppFlow manages, in the order a listing publishes it: one entry per
/// connector of [`super::VENDED_CONNECTORS`], in the order that table declares them.
///
/// AppFlow publishes no order of its own for the catalog, so the listing's order is this one —
/// stable across calls, which is what lets a cursor resume at a position in it.
#[must_use]
pub fn managed_connector_catalog() -> Vec<ConnectorDetail> {
    super::VENDED_CONNECTORS
        .iter()
        .map(managed_connector_detail)
        .collect()
}

/// The position the `index`th managed entry of a listing is ordered and resumed at.
///
/// Zero padded, so the positions sort in the order the catalog publishes its entries however
/// many entries it holds, the way a fixture label is padded to sort in the order it is
/// numbered.
#[must_use]
pub fn managed_connector_position(index: usize) -> String {
    format!("{MANAGED_POSITION}{index:04}")
}

/// The position the registration held under `connector_label` is ordered and resumed at: after
/// every managed entry, and among the registrations in the order of the label each is keyed
/// under.
#[must_use]
pub fn registered_connector_position(connector_label: &str) -> String {
    format!("{REGISTRATION_POSITION}{connector_label}")
}
