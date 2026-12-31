// SPDX-License-Identifier: CC0-1.0

//! What a CLIENT SERVICE starting to use an event integration puts in place, and takes down
//! again when it stops.
//!
//! # The rule this module implements
//!
//! An event integration is a subscription an Amazon Web Services service makes on the
//! customer's behalf: the integration itself only names the bus and the event source, and it
//! does nothing until a client associates it. AWS publishes no create for an
//! `EventIntegrationAssociation` (`smithy_query(query="digest")` binds a create for every other
//! resource of this service and none for this one) — the association comes into being on the
//! side of the client that associates the integration — so this module is the seam that client
//! reaches, and the two observable things such an association is are both put in place here:
//!
//! * this service holds ONE `EventIntegrationAssociation` for it, which
//!   `ListEventIntegrationAssociations` reports with the associating client's own id and the
//!   metadata that client named, and which `DeleteEventIntegration` refuses to let the
//!   integration be deleted under;
//! * EventBridge holds ONE rule for it on the integration's own bus, named under the prefix AWS
//!   names such a rule with ([`MANAGED_RULE_NAME_PREFIX`]), `ENABLED`, selecting exactly the
//!   integration's own event source, and carrying this service's principal as its `ManagedBy`,
//!   because the rule is written by this service and not by the customer.
//!
//! Disassociating takes both down again: the association record goes, and so does the rule it
//! ran on — forced, because a managed rule is removed by the service that owns it.
//!
//! # How the rule is reached
//!
//! The way any emulated service reaches another: the AWS SDK over the emulator's own in-process
//! transport, through the operation callback
//! ([`smithy_server_runtime::OperationContext::callback`]), so no socket is opened and nothing
//! outside this process is reachable. The write is made as this service's own SERVICE PRINCIPAL
//! ([`super::service_principal_call`]), which is what makes the rule a managed one.
//!
//! The rule is reported only when EventBridge really wrote it: an emulator with no EventBridge
//! beside this service, or a bus that holds no such rule, leaves the association carrying no
//! `EventBridgeRuleName` at all rather than naming a rule nothing holds.

use std::collections::BTreeMap;

use super::{
    event_integration_association_arn, service_state, EventIntegrationAssociationRecord,
    ARN_NAMESPACE, DEFAULT_REGION,
};

/// The most event integration associations this emulator stores at once.
///
/// An EMULATOR bound, not an AWS quota, for the same reason as
/// [`super::MAX_STORED_DATA_INTEGRATION_ASSOCIATIONS`]: a record is kept until the client that
/// made it disassociates, so the map a client's associate grows needs a declared ceiling.
pub const MAX_STORED_EVENT_INTEGRATION_ASSOCIATIONS: usize = 1_000;

/// The prefix AWS names the EventBridge rule of an event integration association with: the rule
/// is one AWS manages for the association, and the name says so.
pub const MANAGED_RULE_NAME_PREFIX: &str = "ManagedRule";

/// The `State` the rule of an association carries: an association that is in place is one whose
/// rule is matching events, which is the `ENABLED` state of a rule.
pub const MANAGED_RULE_STATE: ::aws_sdk_eventbridge::types::RuleState =
    ::aws_sdk_eventbridge::types::RuleState::Enabled;

/// The name of the EventBridge rule an association runs on: the prefix above and a fresh v4
/// UUID, so the rules of two associations of one bus never collide.
#[must_use]
pub fn managed_rule_name() -> String {
    format!("{MANAGED_RULE_NAME_PREFIX}-{}", ::uuid::Uuid::new_v4())
}

/// The `EventPattern` the rule of an association on the integration whose filter names `source`
/// carries.
///
/// The integration's `EventFilter` is "the event filter" of the integration and its `Source` is
/// "the source of the events" (`smithy_query(query="shape",shape="EventFilter")`), so the rule
/// an association runs on selects exactly the events of that source and nothing narrower: every
/// event of the source the integration names reaches the client that associated it.
#[must_use]
pub fn managed_rule_event_pattern(source: &str) -> String {
    ::serde_json::json!({ "source": [source] }).to_string()
}

/// One association as this seam reports it back to the client that made it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EventIntegrationAssociated {
    /// The `EventIntegrationAssociationId` this service minted, which the client holds to
    /// disassociate again ([`disassociate_event_integration`]).
    pub id: String,
    /// The association's own ARN.
    pub arn: String,
    /// The name of the event integration it is an association of.
    pub event_integration_name: String,
    /// The EventBridge rule the association runs on, absent when none was written.
    pub event_bridge_rule_name: Option<String>,
}

/// Associate the event integration `event_integration_arn` names with the client `client_id`,
/// on behalf of the client's resource the metadata describes.
///
/// `None` when this service holds no event integration under that ARN — a client's reference to
/// an integration is not a claim that it exists — when its store cannot be reached at all, or
/// when it already holds as many associations as it stores. Idempotent in what identifies one
/// association: a client that already holds an association of this integration under the same
/// metadata gets that association back rather than a second one.
///
/// Call it with NO guard of the calling service's store held: it locks this store and reaches
/// EventBridge.
pub async fn associate_event_integration<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    event_integration_arn: &str,
    client_id: &str,
    client_association_metadata: &BTreeMap<String, String>,
) -> Option<EventIntegrationAssociated> {
    let state = service_state(engine)?;
    // The integration's own facts, read under the lock and then released: what follows writes
    // a rule in another service, and no guard of this store is held across that call.
    let integration = {
        let store = state.lock();
        let held = store
            .event_integrations
            .values()
            .find(|record| record.arn == event_integration_arn)?;
        // One association per (integration, client, metadata): a client asking again for the
        // association it already holds is not making a second one.
        if let Some(existing) = store.event_integration_associations.values().find(|record| {
            record.event_integration_name == held.name
                && record.client_id.as_deref() == Some(client_id)
                && &record.client_association_metadata == client_association_metadata
        }) {
            return Some(EventIntegrationAssociated {
                id: existing.id.clone(),
                arn: existing.arn.clone(),
                event_integration_name: existing.event_integration_name.clone(),
                event_bridge_rule_name: existing.event_bridge_rule_name.clone(),
            });
        }
        if store.event_integration_associations.len() >= MAX_STORED_EVENT_INTEGRATION_ASSOCIATIONS
        {
            return None;
        }
        held.clone()
    };
    let region = integration_region(&integration.arn);
    let rule_name = managed_rule_name();
    // The rule FIRST, so the association is reported with a rule only when EventBridge really
    // holds one: a write that could not be made leaves the association carrying no rule name
    // rather than naming a rule nothing holds.
    let rule_written = put_managed_rule(
        engine,
        ctx,
        &region,
        &integration.event_bridge_bus,
        &rule_name,
        &integration.event_filter.source,
        &integration.arn,
    )
    .await;

    let id = ::uuid::Uuid::new_v4().to_string();
    let arn = event_integration_association_arn(&region, &integration.name, &id);
    let record = EventIntegrationAssociationRecord {
        id: id.clone(),
        arn: arn.clone(),
        event_integration_name: integration.name.clone(),
        client_id: Some(client_id.to_string()),
        event_bridge_rule_name: rule_written.then(|| rule_name.clone()),
        client_association_metadata: client_association_metadata.clone(),
    };
    // The write, under the lock the hop above was not allowed to hold: the integration is read
    // as it is NOW, so one deleted while the rule was being written leaves no association
    // behind — and the rule written for it is taken back again.
    let integration_gone = {
        let mut store = state.lock();
        if store.event_integrations.contains_key(&integration.name) {
            store
                .event_integration_associations
                .insert(id.clone(), record.clone());
            false
        } else {
            true
        }
    };
    if integration_gone {
        if rule_written {
            remove_managed_rule(
                engine,
                ctx,
                &region,
                &integration.event_bridge_bus,
                &rule_name,
                &integration.arn,
            )
            .await;
        }
        return None;
    }
    Some(EventIntegrationAssociated {
        id,
        arn,
        event_integration_name: record.event_integration_name,
        event_bridge_rule_name: record.event_bridge_rule_name,
    })
}

/// Take the association `association_id` back out, reporting whether this service held one.
///
/// Everything the associate put in place goes: the record, and the EventBridge rule it ran on.
///
/// Call it with NO guard of the calling service's store held, for the same reason as
/// [`associate_event_integration`].
pub async fn disassociate_event_integration<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    association_id: &str,
) -> bool {
    let Some(state) = service_state(engine) else {
        return false;
    };
    // The record and the bus its rule lives on, read and removed under the lock; the guard is
    // released before EventBridge is reached.
    let removed = {
        let mut store = state.lock();
        let Some(record) = store.event_integration_associations.remove(association_id) else {
            return false;
        };
        let integration = store
            .event_integrations
            .get(&record.event_integration_name)
            .map(|held| (held.arn.clone(), held.event_bridge_bus.clone()));
        (record.event_bridge_rule_name, integration)
    };
    if let (Some(rule_name), Some((integration_arn, bus))) = removed {
        let region = integration_region(&integration_arn);
        remove_managed_rule(engine, ctx, &region, &bus, &rule_name, &integration_arn).await;
    }
    true
}

/// The Region an association's rule lives in: the Region the integration's own ARN names, and
/// [`DEFAULT_REGION`] when it names none.
///
/// Read through `service_common::arn::region_of`, so a Region field that is not a Region LABEL —
/// one that could re-point or truncate an endpoint's authority — is reported as no Region at all
/// and the default stands in.
fn integration_region(integration_arn: &str) -> String {
    ::service_common::arn::region_of(integration_arn, ARN_NAMESPACE)
        .unwrap_or(DEFAULT_REGION)
        .to_string()
}

/// Write the managed rule of one association onto `bus`, reporting whether EventBridge wrote it.
///
/// Made as this service's own service principal, which is what records the rule as a MANAGED one
/// ([`super::service_principal_call`]). A rule this emulator cannot write — no EventBridge
/// mounted, no bus of that name, or no credential to make the call as — is logged and reported
/// as not written.
async fn put_managed_rule<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    bus: &str,
    rule_name: &str,
    source: &str,
    integration_arn: &str,
) -> bool {
    let Some(call) = super::service_principal_call::OwnServicePrincipalCall::begin(
        engine,
        ctx,
        integration_arn,
    ) else {
        ::tracing::warn!(
            integration = ?integration_arn,
            "no credential could be minted for this service's own call, so the association's \
             managed EventBridge rule is not written"
        );
        return false;
    };
    let answered = call
        .eventbridge_client(ctx, region)
        .put_rule()
        .name(rule_name)
        .event_bus_name(bus)
        .event_pattern(managed_rule_event_pattern(source))
        .state(MANAGED_RULE_STATE)
        .send()
        .await;
    match answered {
        Ok(_) => true,
        Err(error) => {
            ::tracing::warn!(
                integration = ?integration_arn,
                rule = ?rule_name,
                error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                "the association's managed EventBridge rule could not be written"
            );
            false
        }
    }
}

/// Take the managed rule of one association off `bus` again.
///
/// The delete is FORCED, which is the way a managed rule is removed at all: "if you see this
/// error in response to DeleteRule or RemoveTargets, you can use the Force parameter in those
/// calls to delete the rule" (`ManagedRuleException`). The service that owns the rule is what
/// removes it, so it forces its own delete rather than being refused by the protection it
/// installed.
async fn remove_managed_rule<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    bus: &str,
    rule_name: &str,
    integration_arn: &str,
) {
    let Some(call) = super::service_principal_call::OwnServicePrincipalCall::begin(
        engine,
        ctx,
        integration_arn,
    ) else {
        return;
    };
    if let Err(error) = call
        .eventbridge_client(ctx, region)
        .delete_rule()
        .name(rule_name)
        .event_bus_name(bus)
        .force(true)
        .send()
        .await
    {
        ::tracing::warn!(
            integration = ?integration_arn,
            rule = ?rule_name,
            error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
            "the association's managed EventBridge rule could not be removed"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the rule of an association is named under the prefix AWS names such a rule with,
    /// carries a v4 UUID of its own, and fits the `RuleName` ceiling EventBridge admits
    /// (`PutRule$Name`, `@length(min: 1, max: 64)`) — and no two are the same name.
    #[test]
    fn a_managed_rules_name_is_the_reserved_prefix_and_a_fresh_uuid() {
        /// `PutRule$Name` is `@length(min: 1, max: 64)` in the EventBridge model.
        const MAX_RULE_NAME_CHARS: usize = 64;
        let mut seen: Vec<String> = Vec::new();
        for case in 0..8 {
            let name = managed_rule_name();
            assert!(
                name.starts_with(&format!("{MANAGED_RULE_NAME_PREFIX}-")),
                "case {case}: expected the reserved prefix, got {name:?}"
            );
            assert!(
                name.len() <= MAX_RULE_NAME_CHARS,
                "case {case}: expected at most {MAX_RULE_NAME_CHARS} characters, got {} in \
                 {name:?}",
                name.len()
            );
            let minted = name
                .strip_prefix(&format!("{MANAGED_RULE_NAME_PREFIX}-"))
                .unwrap_or_default();
            assert!(
                ::uuid::Uuid::parse_str(minted).is_ok(),
                "case {case}: expected a UUID after the prefix, got {minted:?}"
            );
            assert!(
                !seen.contains(&name),
                "case {case}: expected a fresh name, got {name:?} again"
            );
            seen.push(name);
        }
    }

    /// RULE: the pattern of an association's rule selects the event source the integration's
    /// own filter names, whatever that source is.
    #[test]
    fn the_rules_pattern_selects_the_integrations_own_source() {
        for source in ["aws.cases", "aws.partner/example.com/1234/events", "my.app"] {
            let pattern: ::serde_json::Value =
                ::serde_json::from_str(&managed_rule_event_pattern(source))
                    .expect("the pattern is a JSON document");
            assert_eq!(
                pattern,
                ::serde_json::json!({ "source": [source] }),
                "case {source:?}: expected the integration's source alone, got {pattern}"
            );
        }
    }
}
