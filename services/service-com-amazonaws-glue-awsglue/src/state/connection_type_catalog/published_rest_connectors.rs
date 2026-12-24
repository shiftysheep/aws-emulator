// SPDX-License-Identifier: CC0-1.0

//! The connectors the service publishes as REST-REACHED APPLICATIONS, read with a key their
//! provider issues.
//!
//! These are the other half of the published catalog: a connector the service ships for an
//! application that has no driver of its own, reached by calling the provider's API with the
//! key that provider issued, which is the same way a connector an account REGISTERS reaches
//! its source ([`crate::state::RegisteredConnectionTypeEntry`]). The catalog publishes them
//! by the protocol they speak rather than by a vendor of their own, so a read of one answers:
//!
//! * the protocol token as its one CATEGORY, the token a REST integration is filed under
//!   ([`CATEGORY_REST`]);
//! * capabilities naming the one authentication type its credentials are keyed by, the one
//!   runtime that loads its connector and the read it supports, with every capability flag
//!   published as `false`;
//! * the credential the provider issues, sent in a request HEADER
//!   ([`rest_connector_credential_descriptors`]), beside the secret it may be held in instead;
//! * the entity option a job names what it reads under, the create properties every
//!   REST-reached type carries and the placement a connection may state;
//! * the authentication its CONNECTOR declares
//!   ([`published_rest_connector_authentication`]), which is the declaration those credential
//!   descriptors are composed from — the member a read of a registered connector answers from
//!   its registration;
//!
//! and NO vendor id, no page of this service's own documentation and no per-compute-environment
//! configuration, none of which the catalog publishes for a connector of this kind.
//!
//! RECORDED catalog data, keyed by the type: WHICH connectors the service publishes this way is
//! published by the catalog and derivable from nothing else. Source: the recorded
//! connection-type walk (`glue-catalog-describe-connection-type-01` and `-02`), which reads
//! every type the catalog publishes in turn and is answered, for each of the types below, with
//! the connector catalog described above.
//!
//! INCOMPLETE per connector, deliberately: what a row records is the type's own name, and the
//! per-connector detail the catalog publishes beside the shared document — the header name the
//! provider takes its key under and the REST configuration its requests and responses are
//! interpreted by — is recorded for none of them, because the corpus discloses it for none. A
//! connector whose own published detail becomes available records it as a profile of its own
//! ([`CONNECTOR_PROFILES`](super::CONNECTOR_PROFILES)) rather than having one written for it.

use std::collections::HashMap;

use super::*;
use crate::ops::types::{ConnectorProperty, CustomAuthenticationProperties};

/// The connection types the service publishes as REST-reached applications, in the order the
/// catalog declares them. Each is a type a create may name and a type a read describes; the
/// name each is DISPLAYED under is recorded beside every other type's
/// ([`CONNECTION_TYPE_DISPLAY_NAMES`](super::CONNECTION_TYPE_DISPLAY_NAMES)).
pub const PUBLISHED_REST_CONNECTORS: &[&str] = &[
    "AMPLITUDE-EXPERIMENT",
    "ATTIO",
    "AVALARA",
    "BAMBOOHR",
    "BITBUCKET",
    "BREVO",
    "BREX",
    "BUGSNAG",
    "CALENDLY",
    "CHARGEBEE",
    "CHECKOUT",
    "CLICKUP",
    "CLOSE",
    "COALESCE",
    "CODA",
    "CONSTANTCONTACT",
    "CONTENTFUL",
    "COPPER",
    "CRISP",
    "DBT",
    "DEVREV",
    "FINCH",
    "FIREHYDRANT",
    "FIVETRAN",
    "FOLK",
    "FRONT",
    "FULLSTORY",
    "GETRESPONSE",
    "GHOST",
    "GOCARDLESS",
    "GORGIAS",
    "GRAFANA",
    "GUSTO",
    "HARNESS",
    "HEX",
    "HONEYCOMB",
    "INSIGHTLY",
    "JENKINS",
    "KAMELEOON",
    "KLAVIYO",
    "KOMMO",
    "LAUNCHDARKLY",
    "LEMON-SQUEEZY",
    "LIVECHATAI",
    "LOGROCKET",
    "MABL",
    "MAXIO",
    "MIRO",
    "MOLLIE",
    "NEWRELIC",
    "NIMBLE",
    "NUCLINO",
    "OCTOPUS",
    "OMNISEND",
    "ONTRAPORT",
    "PADDLE",
    "PAGERDUTY",
    "PERSONA",
    "PINECONE",
    "PIPELINER",
    "PORT",
    "POSTMAN",
    "REAMAZE",
    "RECURLY",
    "RHO",
    "ROLLBAR",
    "ROOTLY",
    "RUDDERSTACK",
    "SENDER",
    "SENTRY",
    "SHIPBOB",
    "SHORTCUT",
    "SMARTLOOK",
    "SONARCLOUD",
    "SQUARE",
    "STATUSPAGE",
    "STREAK",
    "TABLEAU",
    "TEAMWORK",
    "TESTRAIL",
    "TODOIST",
    "TRELLO",
    "TWENTY",
    "TYPEFORM",
    "VERCEL",
    "VONAGE",
    "VWO",
    "WEAVIATE",
    "WEBEX",
    "WEBFLOW",
    "XERO",
    "ZOHOBOOKS",
    "ZOHODESK",
    "ZOHOINVOICE",
    "ZUORA",
];

/// Whether the catalog publishes `connection_type` as a REST-reached application of the kind
/// this module records, which is what decides the shape of the document a read of it answers.
#[must_use]
pub fn is_published_rest_connector(connection_type: &str) -> bool {
    PUBLISHED_REST_CONNECTORS.contains(&connection_type)
}

/// The category token such a connector is filed under: the PROTOCOL its connector speaks,
/// which is the token a REST integration an account registered is filed under too
/// (`RegisterConnectionTypeRequest$IntegrationType`), so one kind of connector is filed one
/// way however it came to be published.
pub const CATEGORY_REST: &str = "REST";

/// The categories published for a connector of this kind.
pub const REST_INTEGRATION: &[&str] = &[CATEGORY_REST];

/// Where such a connector's credential travels in the requests it makes: in a request HEADER,
/// one of the modelled `PropertyLocation` values.
const PROPERTY_LOCATION_HEADER: &str = "HEADER";

/// The key the credential map of such a connector is keyed by — the key
/// `AuthenticationConfigurationInput$CustomAuthenticationCredentials` is addressed with for
/// these types, which is what "the connector itself defines" means for a connector reached
/// with the key its provider issues.
const REST_CONNECTOR_CREDENTIAL_KEY: &str = "api_key";

/// What that credential IS, as the catalog publishes the descriptor.
const REST_CONNECTOR_CREDENTIAL_DESCRIPTION: &str =
    "The API key the provider issues for its own API, which the connector sends with every \
     request it makes.";

/// The credentials a connection of such a type is created with, keyed as a create states them:
/// the key the provider issues, supplied as a secret and sent in a request header.
#[must_use]
pub fn rest_connector_credential_descriptors() -> HashMap<String, Property> {
    let mut credential = secret_property(
        REST_CONNECTOR_CREDENTIAL_KEY,
        REST_CONNECTOR_CREDENTIAL_DESCRIPTION,
    );
    credential.property_location = Some(PROPERTY_LOCATION_HEADER.to_string());
    property_map(vec![credential])
}

/// The authentication the CONNECTOR of such a type declares, reported beside the credential
/// descriptors composed from it: the one authentication type its credentials are keyed by, and
/// the parameter that key names, which the connector sends in a request header.
#[must_use]
pub fn published_rest_connector_authentication() -> ConnectorAuthenticationConfiguration {
    ConnectorAuthenticationConfiguration {
        __type: Some(CONNECTOR_AUTHENTICATION_CONFIGURATION_TYPE_TAG.to_string()),
        authentication_types: vec![AUTHENTICATION_TYPE_CUSTOM.to_string()],
        o_auth2_properties: None,
        basic_authentication_properties: None,
        custom_authentication_properties: Some(CustomAuthenticationProperties {
            authentication_parameters: vec![ConnectorProperty {
                name: REST_CONNECTOR_CREDENTIAL_KEY.to_string(),
                required: true,
                property_type: PROPERTY_TYPE_SECRET.to_string(),
                property_location: Some(PROPERTY_LOCATION_HEADER.to_string()),
                ..ConnectorProperty::default()
            }],
        }),
    }
}
