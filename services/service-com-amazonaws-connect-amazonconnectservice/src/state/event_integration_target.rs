// SPDX-License-Identifier: CC0-1.0

//! The EVENT integration target an association points at: the Amazon AppIntegrations event
//! integration the `IntegrationArn` names, and the association this instance's use of it is in
//! the service that owns it.
//!
//! One concern, so one file, for the same reason as [`super::integration_target`]: an
//! association is a reference to another service's resource, and everything that has to be
//! asked of that service is one hop, written once here rather than in each operation that
//! stores or removes an association.
//!
//! An integration whose target is an event integration is the case this hop serves. Such an
//! integration exists so an AWS service can receive the events of its source on behalf of the
//! customer, and it does nothing until a client associates it — Amazon AppIntegrations
//! publishes no call that creates such an association, so the client side is what writes one.
//! Associating one therefore takes two things of that service: the association has to be
//! recorded against the integration, with THIS instance named as the client's own resource, and
//! the EventBridge rule that association runs on has to be put on the integration's bus. Both
//! are that service's to do, so both are asked of it through its own seam
//! ([`appintegrations::state::client_event_associations`]) rather than written here.
//!
//! An integration this emulator's AppIntegrations holds no record of takes no association at
//! all, and the reference is stored as it stands: a reference is not a claim that the resource
//! exists, exactly as it is for a target of any other kind.

use ::service_com_amazonaws_appintegrations_amazonappintegrationservice as appintegrations;

/// The ARN vendor field and resource type of an Amazon AppIntegrations event integration, as
/// that service's own ARNs carry them (`appintegrations::state::ARN_NAMESPACE` and its
/// event-integration ARN segment).
const EVENT_INTEGRATION_RESOURCE_TYPE: &str = "event-integration";

/// The key the client association's metadata names this instance under.
///
/// The metadata is "the metadata associated with the client"
/// (`EventIntegrationAssociation$ClientAssociationMetadata`), and what identifies the client's
/// resource behind an Amazon Connect association is the instance the integration was associated
/// with, so the entry carries this instance's own id.
pub const CLIENT_ASSOCIATION_INSTANCE_ID_KEY: &str = "instanceId";

/// The Amazon AppIntegrations event integration `integration_arn` names, or `None` when the
/// integration's target is a resource of some other kind.
///
/// Read off the ARN itself — its vendor field and the resource type it addresses
/// (`service_common::arn`) — rather than off the integration TYPE, for the same reason
/// [`super::integration_function`] is: it is the target's kind that decides what associating it
/// takes.
#[must_use]
pub fn integration_event_integration(integration_arn: &str) -> Option<&str> {
    let arn = ::service_common::arn::parse(integration_arn)?;
    (arn.vendor == appintegrations::state::ARN_NAMESPACE
        && arn.resource_type() == EVENT_INTEGRATION_RESOURCE_TYPE)
        .then_some(integration_arn)
}

/// Associate the event integration `integration_arn` names with the instance `instance_id`, and
/// answer the identifier Amazon AppIntegrations minted for the association — `None` when that
/// service holds no such integration, or could record no association of it.
///
/// The client is Amazon Connect itself ([`super::CONNECT_SERVICE_PRINCIPAL`]): the association
/// is one this service makes on the customer's behalf, so the `ClientId` that service reports
/// for it is this service's own principal rather than anything a caller sent.
///
/// LOCK ORDER: this takes the OTHER service's store, so it is called with NO guard of this
/// service's own store held — the same one-directional order every cross-service hop of this
/// crate keeps.
pub async fn associate_event_integration<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    integration_arn: &str,
    instance_id: &str,
) -> Option<String> {
    let metadata = ::std::collections::BTreeMap::from([(
        CLIENT_ASSOCIATION_INSTANCE_ID_KEY.to_string(),
        instance_id.to_string(),
    )]);
    let associated = appintegrations::state::client_event_associations::associate_event_integration(
        engine,
        ctx,
        integration_arn,
        super::CONNECT_SERVICE_PRINCIPAL,
        &metadata,
    )
    .await;
    match associated {
        Some(association) => Some(association.id),
        None => {
            // Worth a line to an operator: a deployment whose AppIntegrations holds no such
            // integration is one where this half of the association does not run. The caller's
            // own value is rendered in its escaped `Debug` form, so an ARN carrying a newline
            // cannot forge a log line.
            ::tracing::warn!(
                named = ?integration_arn,
                "no AppIntegrations event integration was associated for this integration \
                 association"
            );
            None
        }
    }
}

/// Take the Amazon AppIntegrations association `association_id` back out, reporting whether that
/// service held one.
///
/// The association existed because this instance was using the integration, so an integration
/// association that is gone leaves none of it behind — the record, and the EventBridge rule it
/// ran on, both go.
///
/// LOCK ORDER: as [`associate_event_integration`].
pub async fn disassociate_event_integration<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    association_id: &str,
) -> bool {
    appintegrations::state::client_event_associations::disassociate_event_integration(
        engine,
        ctx,
        association_id,
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: which integration ARNs name an event integration is read off the ARN's vendor and
    /// resource type, over both ARN resource forms, and no other vendor's resource is one.
    #[test]
    fn an_event_integration_target_is_read_off_the_integration_arn() {
        let cases: Vec<(&str, &str, bool)> = vec![
            (
                "an event integration",
                "arn:aws:app-integrations:us-east-1:000000000000:event-integration/orders",
                true,
            ),
            (
                "an event integration in another Region and account",
                "arn:aws:app-integrations:eu-west-2:123456789012:event-integration/cases",
                true,
            ),
            (
                "an event integration of another partition",
                "arn:aws-us-gov:app-integrations:us-gov-west-1:000000000000:event-integration/a",
                true,
            ),
            (
                "an AppIntegrations data integration, not an event one",
                "arn:aws:app-integrations:us-east-1:000000000000:data-integration/EXAMPLE123",
                false,
            ),
            (
                "an AppIntegrations application",
                "arn:aws:app-integrations:us-east-1:000000000000:application/EXAMPLE123",
                false,
            ),
            (
                "another vendor's event-integration-shaped resource",
                "arn:aws:wisdom:us-east-1:000000000000:event-integration/orders",
                false,
            ),
            (
                "a Lambda function",
                "arn:aws:lambda:us-east-1:000000000000:function:message-processor",
                false,
            ),
            ("not an ARN at all", "orders", false),
            ("an empty value", "", false),
        ];
        for (case, integration_arn, names_an_integration) in cases {
            let actual = integration_event_integration(integration_arn).is_some();
            assert_eq!(
                actual, names_an_integration,
                "case {case:?}: expected names_an_integration={names_an_integration}, got \
                 {actual}"
            );
            if names_an_integration {
                assert_eq!(
                    integration_event_integration(integration_arn),
                    Some(integration_arn),
                    "case {case:?}: the target is the ARN itself"
                );
            }
        }
    }
}
