// SPDX-License-Identifier: CC0-1.0

//! The halves of a constraint refusal that only the REQUEST can state, for the operations
//! of this service that are served through them.
//!
//! # The rule
//!
//! A value outside a constraint the model declares is refused before any handler runs,
//! over one clause per violation: `Value '<the value the request carried>' at '<member
//! path>' failed to satisfy constraint: <the requirement it failed>`. Two halves of that
//! clause are facts about the REQUEST rather than about the violation:
//!
//! * the VALUE is the caller's own bytes, however long they were — the clause is the only
//!   place the server reports the offending input back. The framework's own constraint walk
//!   renders it through a ceiling of its own instead (a byte-bounded prefix plus a marker
//!   naming the byte count, `vendor/smithy-schema-server/src/constraints.rs`), which is wire
//!   text AWS never emits, so a caller comparing the echo against what it sent cannot find
//!   its own value in it;
//! * a constraint broken by one ELEMENT of a list is reported at the LIST member, quoting
//!   the whole list as a list renders (`[<element>, …]`) and listing the element shape's
//!   whole declared constraint set, so one offending list is ONE validation error about one
//!   member — where the framework reports the element it found (`<list>.<n>.member`) and the
//!   single constraint that failed.
//!
//! # Why a layer around the operation
//!
//! [`Service::override_refusal`](smithy_server_runtime::Service::override_refusal) is handed
//! the violations ALONE: by then the value the framework elided is gone and the request it
//! came from is out of reach, and no violation carries the list a clause stated at a list
//! member is about. Both have to be read back from the request, so they are stated where the
//! request still is — in front of the operation, which is where this module sits.
//!
//! Nothing of the refusal is re-implemented here. The violations come from the tree's shared
//! collecting walk ([`::service_common::validation::refusing_violations_with_lists`], which
//! runs the protocol's OWN deserializer and the framework's own `constraints::validate` over
//! the built input and owns every bound on what one clause may quote), the clauses and the
//! envelope around them are the framework's own through the tree's shared renderer
//! ([`::service_common::validation_message::aws_validation_refusal_over_elements_quoting_withholding`]),
//! this service's own wording decides the error code and which member's value is withheld
//! ([`super::stated_refusal`]), and the wire envelope is the generated refusal channel's. A
//! request that breaks no modelled constraint is handed straight on, so the only cost it pays
//! is the collecting walk finding nothing.
//!
//! # Which operations are served through it
//!
//! EVERY operation the model binds ([`modelled_operations`]). The rule reaches a value wherever a
//! request can carry one past the framework's echo ceiling or a list whose elements are
//! constrained, and this model's constrained members — `AmazonResourceName` (1..1011),
//! `TagKey` (1..128), `TagValue` (0..256), `TagKeyList`'s elements, `attributeValue`,
//! `phoneNumber` and the rest — are spread across the whole surface. An operation whose
//! request carries no such value pays nothing for its row: the walk finds no violation and
//! the request travels on.
//!
//! # The table
//!
//! That enumeration of this service's whole surface is also what the layer in front of every
//! operation needs for the OTHER model-derived fact it reads per operation: the schema of that
//! operation's RESULT, which names the members an answer serialized as JSON states — a member
//! the query protocol's XML left out included ([`super::answered_as_asked`]). Both are facts of
//! the same modelled operation, so they are filed on ONE table ([`ModelledOperations`]) rather
//! than over two enumerations of the same surface, which would be a second thing to keep from
//! drifting from the model.

use std::collections::HashMap;

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use aws_smithy_schema::Schema;
use aws_smithy_schema_server::ProtocolError;
use smithy_server_runtime::{
    ErasedServiceDefinition, Operation, Refusal, Refused, ServerHttpProtocol, Violation,
};

/// How one request's refusal is collected and worded, bound to the input schema of ONE
/// modelled operation: the violations to render the wire envelope from, and this service's
/// own wording of them.
type Collect = fn(&dyn ServerHttpProtocol, &RtRequest) -> Option<(Vec<Violation>, Option<Refused>)>;

/// The refusal of one request against `O`'s input, worded with the halves only the request
/// can state, or `None` when the request breaks no modelled constraint.
///
/// Only the WALK is per-operation — it reads that operation's own input schema — so the
/// wording around it is a non-generic function ([`worded`]) this hands its result to rather
/// than a body copied into every operation's instantiation of this one: the table below files
/// one row per modelled operation, so each line of a generic body here is compiled as many
/// times as the service has operations.
fn collect<O: Operation>(
    protocol: &dyn ServerHttpProtocol,
    req: &RtRequest,
) -> Option<(Vec<Violation>, Option<Refused>)> {
    let (violations, lists) =
        ::service_common::validation::refusing_violations_with_lists::<O>(protocol, req);
    worded(violations, &lists, O::INPUT_SCHEMA)
}

/// How this service words the `violations` a walk of one operation's input found, with the
/// `lists` that walk read back and the `input_schema` it walked, or `None` when it found none.
///
/// ONE copy for the whole service ([`collect`] states why).
fn worded(
    violations: Vec<Violation>,
    lists: &HashMap<String, String>,
    input_schema: &'static Schema,
) -> Option<(Vec<Violation>, Option<Refused>)> {
    if violations.is_empty() {
        return None;
    }
    // The same violations the walk behind this layer would find, worded by this service's
    // own refusal wording — so a refusal stated here and one stated by that walk can differ
    // in nothing but the two halves above.
    let chosen = super::stated_refusal(
        &Refusal::Invalid(violations.clone()),
        &[input_schema],
        lists,
    );
    Some((violations, chosen))
}

/// Every modelled operation of this service, each able to word a constraint refusal of its
/// own request and each naming the members of its own result (see the [module docs](self)).
///
/// Keyed by the operation's own [`Operation::NAME`] — the model-derived routing key the
/// protocol resolves from a request — so a row cannot land under a key no request resolves
/// to.
#[derive(Default)]
pub(super) struct ModelledOperations {
    collecting: HashMap<&'static str, Collect>,
    /// The schema of each operation's OUTPUT shape, which names the members its result
    /// declares.
    results: HashMap<&'static str, &'static Schema>,
}

impl ModelledOperations {
    /// How this service refuses `req` with the clause halves read back from it, or `None`
    /// when `req` breaks no modelled constraint — which leaves it to the operation behind
    /// this layer.
    pub(super) fn refusal(
        &self,
        definition: &dyn ErasedServiceDefinition,
        req: &RtRequest,
    ) -> Option<RtResponse> {
        let protocol = definition.protocol();
        let operation = protocol.routing_key(req).ok()?;
        let collect = self.collecting.get(operation)?;
        let (violations, chosen) = collect(protocol, req)?;
        Some(definition.refusal_response(ProtocolError::Invalid(violations), chosen, req))
    }

    /// The schema of the result the operation `req` names declares, or `None` for a request
    /// that names no modelled operation of this service — which has no result to name the
    /// members of.
    pub(super) fn result_schema(
        &self,
        definition: &dyn ErasedServiceDefinition,
        req: &RtRequest,
    ) -> Option<&'static Schema> {
        let operation = definition.protocol().routing_key(req).ok()?;
        self.results.get(operation).copied()
    }
}

/// File one modelled operation per line, under its own modelled name.
macro_rules! stating {
    ( $clauses:expr, $( $module:ident :: $operation:ident ),* $(,)? ) => {{
        $(
            $clauses.collecting.insert(
                <crate::ops::$module::$operation<Eng> as Operation>::NAME,
                collect::<crate::ops::$module::$operation<Eng>> as Collect,
            );
            $clauses.results.insert(
                <crate::ops::$module::$operation<Eng> as Operation>::NAME,
                <crate::ops::$module::$operation<Eng> as Operation>::OUTPUT_SCHEMA,
            );
        )*
    }};
}

/// Every operation this service's model binds, each served through [`ModelledOperations`].
///
/// A COMPLETE table: an operation this list does not name keeps the framework's own clauses
/// (the walk behind this layer still refuses the request), which the test below is what
/// keeps from happening silently.
pub(super) fn modelled_operations<Eng: Send + Sync + 'static>() -> ModelledOperations {
    let mut clauses = ModelledOperations::default();
    stating!(
        clauses,
        add_permission::AddPermission,
        check_if_phone_number_is_opted_out::CheckIfPhoneNumberIsOptedOut,
        confirm_subscription::ConfirmSubscription,
        create_platform_application::CreatePlatformApplication,
        create_platform_endpoint::CreatePlatformEndpoint,
        create_sms_sandbox_phone_number::CreateSMSSandboxPhoneNumber,
        create_topic::CreateTopic,
        delete_endpoint::DeleteEndpoint,
        delete_platform_application::DeletePlatformApplication,
        delete_sms_sandbox_phone_number::DeleteSMSSandboxPhoneNumber,
        delete_topic::DeleteTopic,
        get_data_protection_policy::GetDataProtectionPolicy,
        get_endpoint_attributes::GetEndpointAttributes,
        get_platform_application_attributes::GetPlatformApplicationAttributes,
        get_sms_attributes::GetSMSAttributes,
        get_sms_sandbox_account_status::GetSMSSandboxAccountStatus,
        get_subscription_attributes::GetSubscriptionAttributes,
        get_topic_attributes::GetTopicAttributes,
        list_endpoints_by_platform_application::ListEndpointsByPlatformApplication,
        list_origination_numbers::ListOriginationNumbers,
        list_phone_numbers_opted_out::ListPhoneNumbersOptedOut,
        list_platform_applications::ListPlatformApplications,
        list_sms_sandbox_phone_numbers::ListSMSSandboxPhoneNumbers,
        list_subscriptions::ListSubscriptions,
        list_subscriptions_by_topic::ListSubscriptionsByTopic,
        list_tags_for_resource::ListTagsForResource,
        list_topics::ListTopics,
        opt_in_phone_number::OptInPhoneNumber,
        publish::Publish,
        publish_batch::PublishBatch,
        put_data_protection_policy::PutDataProtectionPolicy,
        remove_permission::RemovePermission,
        set_endpoint_attributes::SetEndpointAttributes,
        set_platform_application_attributes::SetPlatformApplicationAttributes,
        set_sms_attributes::SetSMSAttributes,
        set_subscription_attributes::SetSubscriptionAttributes,
        set_topic_attributes::SetTopicAttributes,
        subscribe::Subscribe,
        tag_resource::TagResource,
        unsubscribe::Unsubscribe,
        untag_resource::UntagResource,
        verify_sms_sandbox_phone_number::VerifySMSSandboxPhoneNumber,
    );
    clauses
}

/// Whether this service's model BINDS an operation `action` names — which is what the api
/// PUBLISHES, read off the same table rather than from a second enumeration of the surface.
///
/// The set is this service's own, so it is built once per process off the table above: the
/// rows name only the operations' model-derived constants, so the engine type never enters
/// into it.
pub(super) fn publishes(action: &str) -> bool {
    static PUBLISHED: ::std::sync::OnceLock<::std::collections::BTreeSet<&'static str>> =
        ::std::sync::OnceLock::new();
    PUBLISHED
        .get_or_init(|| modelled_operations::<()>().collecting.into_keys().collect())
        .contains(action)
}

#[cfg(test)]
mod tests {
    use super::modelled_operations;

    /// Every operation the service shape BINDS, read off this service's own Smithy model
    /// rather than written out here, so the enumeration above cannot drift from the model.
    fn modelled_operations_of_the_model() -> Vec<String> {
        let path = ::std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("smithy-model/com-amazonaws-sns-amazonsimplenotificationservice.json");
        let text = ::std::fs::read_to_string(&path).expect("this service's own Smithy model");
        let model: ::serde_json::Value =
            ::serde_json::from_str(&text).expect("a Smithy JSON AST model");
        let shapes = model["shapes"].as_object().expect("the model's shapes");
        let service = shapes
            .values()
            .find(|shape| shape["type"] == "service")
            .expect("the model's service shape");
        service["operations"]
            .as_array()
            .expect("the operations the service binds")
            .iter()
            .filter_map(|bound| bound["target"].as_str())
            // The routing key the protocol resolves is the operation's shape NAME, the last
            // segment of its shape id.
            .filter_map(|target| target.split('#').next_back())
            .map(::std::string::ToString::to_string)
            .collect()
    }

    /// Every operation this service models can word a constraint refusal of its own
    /// request and names the members of its own result, filed under the key the protocol
    /// resolves, and nothing else is.
    #[test]
    fn every_modelled_operation_states_its_own_clauses() {
        let clauses = modelled_operations::<()>();
        let modelled = modelled_operations_of_the_model();
        assert!(
            modelled.len() > 30,
            "expected the model to bind this service's whole surface, got {} operation(s)",
            modelled.len()
        );
        for name in &modelled {
            assert!(
                clauses.collecting.contains_key(name.as_str()),
                "case {name:?}: expected the operation to state its own refusal clauses"
            );
            assert!(
                clauses.results.contains_key(name.as_str()),
                "case {name:?}: expected the operation to name the members of its own result"
            );
        }
        assert_eq!(
            (clauses.collecting.len(), clauses.results.len()),
            (modelled.len(), modelled.len()),
            "expected one row per modelled operation, got {} and {} for {} operation(s)",
            clauses.collecting.len(),
            clauses.results.len(),
            modelled.len()
        );
    }
}
