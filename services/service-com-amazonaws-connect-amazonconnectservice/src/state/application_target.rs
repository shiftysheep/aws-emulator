// SPDX-License-Identifier: CC0-1.0

//! The APPLICATION integration target an association points at: the Amazon AppIntegrations
//! application the `IntegrationArn` names, and the association this instance's use of it is in
//! the service that owns it.
//!
//! One concern, so one file, for the same reason as [`super::integration_target`]: an
//! association is a reference to another service's resource, and everything that has to be asked
//! of that service is one hop, written once here rather than in each operation that stores or
//! removes an association.
//!
//! An integration whose target is an AppIntegrations APPLICATION is the case this hop serves.
//! Such an application is a third-party application an agent uses INSIDE this instance, and it
//! does nothing until a client associates it — that service publishes no call that creates such
//! an association, so the client side is what writes one. Associating one therefore takes two
//! things of that service, in this order:
//!
//! * the `IntegrationArn` is RESOLVED there before anything is minted here, because it is that
//!   service that knows whether it holds the application; an identifier it answers no application
//!   for is a reference this service will not store, and the request is refused with the
//!   unvalidatable-ARN sentence below, quoting that service's own answer;
//! * the association is recorded against the application, with Amazon Connect named as the client
//!   that holds it, so that service can report which clients use the application and can refuse a
//!   delete of one that is still held.
//!
//! Both are that service's to do, so both are asked of it through its own seam
//! ([`appintegrations::state::client_application_associations`]) rather than written here.

use ::service_com_amazonaws_appintegrations_amazonappintegrationservice as appintegrations;

use appintegrations::state::client_application_associations::{
    associate_application as record_application_association, ApplicationAssociateOutcome,
};

/// The ARN resource type of an Amazon AppIntegrations application, as that service's own ARNs
/// carry it (`appintegrations::state::APPLICATION_ARN_SEGMENT`); the vendor field is that
/// service's `ARN_NAMESPACE`.
const APPLICATION_RESOURCE_TYPE: &str = "application";

/// The name Amazon AppIntegrations is reported under inside a wrapped lookup failure: the name
/// of the service shape the model binds (`com.amazonaws.appintegrations#AmazonAppIntegrationService`).
pub const APP_INTEGRATIONS_SERVICE_NAME: &str = "AmazonAppIntegrationService";

/// The status and the error code that service answers for a resource it does not hold, which the
/// wrapped sentence quotes (`smithy_query(query="operation", operation="GetApplication",
/// model_path="services/service-com-amazonaws-appintegrations-amazonappintegrationservice/\
/// smithy-model/com-amazonaws-appintegrations-amazonappintegrationservice.json")`:
/// `ResourceNotFoundException`, `httpError` 404).
pub const LOOKUP_NOT_FOUND_STATUS: u16 = 404;
/// See [`LOOKUP_NOT_FOUND_STATUS`].
pub const LOOKUP_NOT_FOUND_CODE: &str = "ResourceNotFoundException";

/// The Amazon AppIntegrations application `integration_arn` names, or `None` when the
/// integration's target is a resource of some other kind.
///
/// Read off the ARN itself — its vendor field and the resource type it addresses
/// (`service_common::arn`) — rather than off the integration TYPE, for the same reason
/// [`super::integration_function`] and [`super::integration_event_integration`] are: it is the
/// target's kind that decides what associating it takes.
#[must_use]
pub fn integration_application(integration_arn: &str) -> Option<&str> {
    let arn = ::service_common::arn::parse(integration_arn)?;
    (arn.vendor == appintegrations::state::ARN_NAMESPACE
        && arn.resource_type() == APPLICATION_RESOURCE_TYPE)
        .then_some(integration_arn)
}

/// How Amazon Connect words a refusal of an `IntegrationArn` whose OWNING service answered that
/// it holds no such resource.
///
/// The create resolves the ARN with that service before it associates anything, so what a client
/// is told is the answer that service gave, wrapped in the opening Amazon Connect states for an
/// ARN it could not validate. The fixed text is Amazon Connect's own; the variable parts are the
/// `IntegrationArn` the request carried, the sentence the owning service worded for that
/// identifier, and the id of that one lookup — drawn per call from the shared minter every
/// emulated service names a request with (`service_common::query_error_envelope`), so two
/// refusals of the same ARN never name the same lookup. The status and the error code are that
/// service's own answer for a resource it does not hold, which this sentence quotes.
#[must_use]
pub fn integration_arn_not_validated(
    integration_arn: &str,
    stated: &str,
    service_name: &str,
    request_id: &str,
) -> String {
    format!(
        "Unable to validate IntegrationArn: {integration_arn} due to exception: {stated} \
         (Service: {service_name}; Status Code: {LOOKUP_NOT_FOUND_STATUS}; Error Code: \
         {LOOKUP_NOT_FOUND_CODE}; Request ID: {request_id}; Proxy: null)"
    )
}

/// What Amazon AppIntegrations said about the application an integration names, and what it
/// recorded for it — the ONE reading of that answer, so every operation that resolves an
/// application target agrees on which answers establish what.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ApplicationAnswer {
    /// That service holds the application and now holds the association, under the id it minted
    /// for it — the handle the delete takes the association back out with.
    Associated(String),
    /// That service STATED it holds no application the ARN names, and the sentence a client is
    /// refused with for it ([`integration_arn_not_validated`]).
    NotValidated(String),
    /// That service stated nothing at all: an emulator with no AppIntegrations mounted beside
    /// this service, or a store that could record nothing. Evidence of nothing, so nothing may be
    /// refused for it, and the reference is stored as it stands.
    Unanswered,
}

/// Resolve the application `integration_arn` names with Amazon AppIntegrations and associate the
/// instance `instance_id` with it.
///
/// The client is Amazon Connect itself ([`super::CONNECT_SERVICE_PRINCIPAL`]): the association is
/// one this service makes on the customer's behalf, so the `ClientId` that service reports for it
/// is this service's own principal rather than anything a caller sent.
///
/// LOCK ORDER: this takes the OTHER service's store, so it is called with NO guard of this
/// service's own store held — the same one-directional order every cross-service hop of this
/// crate keeps.
pub fn associate_application<Eng: Send + Sync + 'static>(
    engine: &Eng,
    integration_arn: &str,
    instance_id: &str,
) -> ApplicationAnswer {
    match record_application_association(engine, integration_arn, super::CONNECT_SERVICE_PRINCIPAL)
    {
        ApplicationAssociateOutcome::Associated(association) => {
            ApplicationAnswer::Associated(association.id)
        }
        ApplicationAssociateOutcome::NoSuchApplication(stated) => {
            ApplicationAnswer::NotValidated(integration_arn_not_validated(
                integration_arn,
                &stated,
                APP_INTEGRATIONS_SERVICE_NAME,
                &::service_common::query_error_envelope::new_request_id(),
            ))
        }
        ApplicationAssociateOutcome::Unanswered => {
            // Worth a line to an operator: a deployment whose AppIntegrations could record
            // nothing is one where this half of the association does not run. The caller's own
            // values are rendered in their escaped `Debug` form, so an ARN carrying a newline
            // cannot forge a log line.
            ::tracing::warn!(
                named = ?integration_arn,
                instance = ?instance_id,
                "no AppIntegrations application association was recorded for this integration \
                 association"
            );
            ApplicationAnswer::Unanswered
        }
    }
}

/// Take the Amazon AppIntegrations application association `association_id` back out, reporting
/// whether that service held one.
///
/// The association existed because this instance was using the application, so an integration
/// association that is gone leaves none of it behind.
///
/// LOCK ORDER: as [`associate_application`].
pub fn disassociate_application<Eng: Send + Sync + 'static>(
    engine: &Eng,
    association_id: &str,
) -> bool {
    appintegrations::state::client_application_associations::disassociate_application(
        engine,
        association_id,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: which integration ARNs name an AppIntegrations application is read off the ARN's
    /// vendor and resource type, and no other vendor's resource is one.
    #[test]
    fn an_application_target_is_read_off_the_integration_arn() {
        let cases: Vec<(&str, &str, bool)> = vec![
            (
                "an application",
                "arn:aws:app-integrations:us-east-1:000000000000:application/EXAMPLE1234567890",
                true,
            ),
            (
                "an application in another Region and account",
                "arn:aws:app-integrations:eu-west-2:123456789012:application/EXAMPLE1234567890",
                true,
            ),
            (
                "an application of another partition",
                "arn:aws-us-gov:app-integrations:us-gov-west-1:000000000000:application/a",
                true,
            ),
            (
                "an AppIntegrations event integration, not an application",
                "arn:aws:app-integrations:us-east-1:000000000000:event-integration/orders",
                false,
            ),
            (
                "an AppIntegrations data integration",
                "arn:aws:app-integrations:us-east-1:000000000000:data-integration/EXAMPLE123",
                false,
            ),
            (
                "another vendor's application-shaped resource",
                "arn:aws:wisdom:us-east-1:000000000000:application/EXAMPLE1234567890",
                false,
            ),
            (
                "a Lambda function",
                "arn:aws:lambda:us-east-1:000000000000:function:message-processor",
                false,
            ),
            ("not an ARN at all", "EXAMPLE1234567890", false),
            ("an empty value", "", false),
        ];
        for (case, integration_arn, names_an_application) in cases {
            let actual = integration_application(integration_arn).is_some();
            assert_eq!(
                actual, names_an_application,
                "case {case:?}: expected names_an_application={names_an_application}, got {actual}"
            );
            if names_an_application {
                assert_eq!(
                    integration_application(integration_arn),
                    Some(integration_arn),
                    "case {case:?}: the target is the ARN itself"
                );
            }
        }
    }

    /// RULE: the refusal of an ARN the owning service answered nothing for wraps that service's
    /// own sentence, naming the ARN the request carried, that service, the status and code it
    /// answered under, and the id of that one lookup.
    #[test]
    fn an_unvalidatable_arn_quotes_the_owning_services_own_answer() {
        let cases = [
            (
                "an application ARN",
                "arn:aws:app-integrations:us-east-1:000000000000:application/EXAMPLE1234567890",
            ),
            (
                "an application ARN in another Region",
                "arn:aws:app-integrations:eu-west-2:123456789012:application/OTHER12345",
            ),
        ];
        for (case, integration_arn) in cases {
            let stated = format!("Could not find Application with identifier: {integration_arn}.");
            let request_id = "11111111-2222-3333-4444-555555555555";
            let actual = integration_arn_not_validated(
                integration_arn,
                &stated,
                APP_INTEGRATIONS_SERVICE_NAME,
                request_id,
            );
            let expected = format!(
                "Unable to validate IntegrationArn: {integration_arn} due to exception: {stated} \
                 (Service: AmazonAppIntegrationService; Status Code: 404; Error Code: \
                 ResourceNotFoundException; Request ID: {request_id}; Proxy: null)"
            );
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }
}
