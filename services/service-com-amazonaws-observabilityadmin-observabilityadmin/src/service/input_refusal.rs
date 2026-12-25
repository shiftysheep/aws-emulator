// SPDX-License-Identifier: CC0-1.0

//! Which modelled operations of this service are served so a request that breaks the model's
//! own rules is refused with every one of them stated, and how it answers a create that names
//! no supported provider.
//!
//! # Why a door rather than a wording seam
//!
//! Two of the model's rules are broken while the request is READ rather than while the value
//! it was read into is walked, so the read stops at the first of them and the refusal the
//! framework hands to a wording seam carries only that one:
//!
//! * a `@required` member the request omits is raised by the generated input read, which
//!   assembles the shape's members in declaration order and stops at the first slot nothing
//!   filled. Every member after it is never looked at, so a request omitting two of them is
//!   refused with one clause — and the position that clause names is the one the read's own
//!   unwinding spelled, which skips the VARIANT of a union, naming a position no request body
//!   carries;
//! * a union-typed member the request does not set exactly one variant of is no constraint at
//!   all: the generated read keeps the last variant stated and fails, carrying no violation,
//!   when none was.
//!
//! The seam a service words its refusals in (`Service::override_refusal`) is handed the
//! violations ALONE, never the request they came from, so neither can be found there.
//!
//! Nothing about any of that is implemented here. The wrapper, the re-reading walk it asks,
//! the decision to ask it only where something can be hidden, the delegation of every other
//! request and the auth-scheme passthrough are the tree's one copy of this wiring
//! ([`::service_common::unstated_members::StatingEveryAbsence`]), and the words are the ONE
//! renderer behind every operation ([`super::constraint_refusal`]). This module is the list
//! of operations the wrapper is wired in front of and the one sentence that is this service's
//! own, which is all that is not shared.
//!
//! # Which operations stand behind it
//!
//! Every one the model declares. Which members an input requires, and which of them sit
//! inside a union variant, is a property of the INPUT SHAPE, so the door goes in front of all
//! of them — implemented or still scaffolded — rather than in front of the ones a report
//! happened to name. An operation left out would silently keep the single-clause refusal, so
//! the list is not left to review: the cases at the end of this file read every operation the
//! model declares, off the model file itself, and fail when one of them is missing.
//!
//! # The provider a connector is created for
//!
//! `ConnectorConfiguration` is the one union-typed member of this service whose arity its own
//! answer is recorded for: the union documents "Specify one provider", and a request naming no
//! supported provider is refused with this service's MODELLED `ValidationException` (HTTP
//! 400) carrying the fixed sentence [`NO_SUPPORTED_PROVIDER`] in `Message` — the capital-`M`
//! member the shape declares, which is what tells a client the service itself answered rather
//! than the framework layer that states its text under a lowercase `message`. The sentence has
//! no variable part: it names neither the member nor the variants, so nothing of the request
//! reaches it.
//!
//! It is attached to an operation whose own INPUT SHAPE declares that union-typed member
//! ([`selects_a_provider`], read off `Operation::INPUT_SCHEMA` rather than listed here), and
//! to no other: the arity of any other union this service declares is left to the layers
//! behind the door, which answer it as they always did, because what those endpoints state for
//! it is not recorded and a sentence about a provider is not true of them.

use std::collections::HashMap;

use ::aws_smithy_runtime_api::http::Response as RtResponse;
use ::aws_smithy_schema::{Schema, ShapeType};
use ::service_common::unstated_members::{StatingEveryAbsence, Unstated};
use ::smithy_server_runtime::{ErasedOperation, ErasedServiceDefinition, Operation, ServerHttpProtocol};

use crate::ops::types::shared_types::{ValidationException, SCHEMA_VALIDATION_EXCEPTION};

/// The whole `Message` of the refusal of a request that names no supported provider: fixed
/// text, with nothing of the request in it.
pub(super) const NO_SUPPORTED_PROVIDER: &str =
    "Exactly one supported provider configuration must be set.";

/// The wire error code of this service's own input-validation refusal: the shape every
/// operation that takes a configuration declares for it.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The status that shape is served on: `ValidationException`'s own `@httpError(400)`.
const VALIDATION_EXCEPTION_STATUS: u16 = 400;

/// The Smithy member name of the union that selects the third-party cloud provider.
const CONNECTOR_CONFIGURATION: &str = "ConnectorConfiguration";

/// Whether `input` declares the union-typed member that selects a provider — the one member
/// whose arity this service answers for itself ([`no_supported_provider`]).
///
/// Read off the operation's own input schema rather than listed per operation, so an
/// operation the model later gives that member is answered by the same rule, and an operation
/// whose input cannot reach the union is registered without the extra read.
fn selects_a_provider(input: &Schema) -> bool {
    input.members().iter().any(|member| {
        matches!(member.shape_type(), ShapeType::Union)
            && member.member_name() == Some(CONNECTOR_CONFIGURATION)
    })
}

/// This service's answer to a request that set the provider-configuration union to other than
/// exactly one variant, and `None` for every other request — including one that broke the
/// arity of some OTHER union, which the layers behind the door answer.
///
/// Serialized through the codec the request is served in, exactly as a handler-returned
/// `ValidationException` is: the same body member name (`Message`), the same error type and
/// the status the model declares. A modelled error that will not serialize leaves the request
/// to those layers, which is the divergence this door removes, so it is logged rather than
/// passed over silently.
fn no_supported_provider(
    protocol: &dyn ServerHttpProtocol,
    unstated: &Unstated,
) -> Option<RtResponse> {
    if !unstated
        .unions
        .iter()
        .any(|member| member == CONNECTOR_CONFIGURATION)
    {
        return None;
    }
    let refused = ValidationException {
        message: Some(NO_SUPPORTED_PROVIDER.to_string()),
        ..Default::default()
    };
    protocol
        .serialize_error(
            &refused,
            &SCHEMA_VALIDATION_EXCEPTION,
            VALIDATION_EXCEPTION,
            VALIDATION_EXCEPTION_STATUS,
        )
        .inspect_err(|error| {
            ::tracing::warn!(
                %error,
                "the modelled ValidationException would not serialize; this refusal falls \
                 back to the framework's envelope"
            );
        })
        .ok()
}

/// One operation's door: the shared wrapper, with this service's own sentence attached where
/// the operation's input declares the union that selects a provider and not otherwise — and,
/// in front of it, the layer that states the collection a clause about a collection member
/// quotes ([`super::quoted_collections`]), which every operation is served through for the
/// reason stated there.
fn door<Op: Operation + 'static>(
    served: &dyn ErasedServiceDefinition,
) -> (&'static str, Box<dyn ErasedOperation>) {
    let stated = if selects_a_provider(Op::INPUT_SCHEMA) {
        StatingEveryAbsence::<Op>::serving_further(served, no_supported_provider)
    } else {
        StatingEveryAbsence::<Op>::serving(served)
    };
    super::quoted_collections::QuotingSubmittedCollections::<Op>::serving(stated)
}

/// Every modelled operation of this service behind the door, keyed by the routing key the
/// model names each operation by ([`Operation::NAME`], the same key the generated routing
/// table uses).
///
/// `served` is this service's own generated definition, whose routing table holds the one
/// instance of each operation: every door is built from it, so each reports the auth schemes
/// of the operation it fronts.
pub(super) fn refusal_table<Eng: Send + Sync + 'static>(
    served: &dyn ErasedServiceDefinition,
) -> HashMap<&'static str, Box<dyn ErasedOperation>> {
    let mut wrapped: HashMap<&'static str, Box<dyn ErasedOperation>> = HashMap::new();
    macro_rules! register {
        ($($module:ident :: $operation:ident),+ $(,)?) => {
            $({
                let (key, served) = door::<crate::ops::$module::$operation<Eng>>(served);
                wrapped.insert(key, served);
            })+
        };
    }
    register!(
        create_centralization_rule_for_organization::CreateCentralizationRuleForOrganization,
        create_connector::CreateConnector,
        create_dataset_integration::CreateDatasetIntegration,
        create_s3_table_integration::CreateS3TableIntegration,
        create_telemetry_pipeline::CreateTelemetryPipeline,
        create_telemetry_rule::CreateTelemetryRule,
        create_telemetry_rule_for_organization::CreateTelemetryRuleForOrganization,
        delete_centralization_rule_for_organization::DeleteCentralizationRuleForOrganization,
        delete_connector::DeleteConnector,
        delete_dataset_integration::DeleteDatasetIntegration,
        delete_s3_table_integration::DeleteS3TableIntegration,
        delete_telemetry_pipeline::DeleteTelemetryPipeline,
        delete_telemetry_rule::DeleteTelemetryRule,
        delete_telemetry_rule_for_organization::DeleteTelemetryRuleForOrganization,
        get_centralization_rule_for_organization::GetCentralizationRuleForOrganization,
        get_connector::GetConnector,
        get_connector_telemetry_manifest::GetConnectorTelemetryManifest,
        get_connector_telemetry_setup::GetConnectorTelemetrySetup,
        get_dataset_integration::GetDatasetIntegration,
        get_s3_table_integration::GetS3TableIntegration,
        get_telemetry_enrichment_status::GetTelemetryEnrichmentStatus,
        get_telemetry_evaluation_status::GetTelemetryEvaluationStatus,
        get_telemetry_evaluation_status_for_organization::GetTelemetryEvaluationStatusForOrganization,
        get_telemetry_pipeline::GetTelemetryPipeline,
        get_telemetry_rule::GetTelemetryRule,
        get_telemetry_rule_for_organization::GetTelemetryRuleForOrganization,
        get_third_party_telemetry_enrichment::GetThirdPartyTelemetryEnrichment,
        list_centralization_rules_for_organization::ListCentralizationRulesForOrganization,
        list_connectors::ListConnectors,
        list_dataset_integrations::ListDatasetIntegrations,
        list_resource_telemetry::ListResourceTelemetry,
        list_resource_telemetry_for_organization::ListResourceTelemetryForOrganization,
        list_resources_by_connector::ListResourcesByConnector,
        list_s3_table_integrations::ListS3TableIntegrations,
        list_tags_for_resource::ListTagsForResource,
        list_telemetry_pipelines::ListTelemetryPipelines,
        list_telemetry_rules::ListTelemetryRules,
        list_telemetry_rules_for_organization::ListTelemetryRulesForOrganization,
        list_third_party_telemetry_enrichments::ListThirdPartyTelemetryEnrichments,
        put_connector_telemetry_manifest::PutConnectorTelemetryManifest,
        start_telemetry_enrichment::StartTelemetryEnrichment,
        start_telemetry_evaluation::StartTelemetryEvaluation,
        start_telemetry_evaluation_for_organization::StartTelemetryEvaluationForOrganization,
        start_telemetry_pipeline_refresh::StartTelemetryPipelineRefresh,
        start_third_party_telemetry_enrichment::StartThirdPartyTelemetryEnrichment,
        stop_telemetry_enrichment::StopTelemetryEnrichment,
        stop_telemetry_evaluation::StopTelemetryEvaluation,
        stop_telemetry_evaluation_for_organization::StopTelemetryEvaluationForOrganization,
        stop_third_party_telemetry_enrichment::StopThirdPartyTelemetryEnrichment,
        tag_resource::TagResource,
        test_telemetry_pipeline::TestTelemetryPipeline,
        untag_resource::UntagResource,
        update_centralization_rule_for_organization::UpdateCentralizationRuleForOrganization,
        update_dataset_integration::UpdateDatasetIntegration,
        update_telemetry_pipeline::UpdateTelemetryPipeline,
        update_telemetry_rule::UpdateTelemetryRule,
        update_telemetry_rule_for_organization::UpdateTelemetryRuleForOrganization,
        validate_telemetry_pipeline_configuration::ValidateTelemetryPipelineConfiguration,
    );
    wrapped
}

#[cfg(test)]
mod tests {
    use super::{refusal_table, selects_a_provider};

    use std::sync::Arc;

    use ::serde_json::Value;
    use ::smithy_server_runtime::{Operation, Service};

    /// Where this service's Smithy model sits in the crate that ships it: the one place the
    /// set of operations it declares can be read from rather than listed again. READ at run
    /// time rather than embedded — nothing of the model belongs in a binary that only has to
    /// know which operations it declares.
    const MODEL_PATH: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/smithy-model/com-amazonaws-observabilityadmin-observabilityadmin.json"
    );

    /// The shape name of every operation the model declares, which is the routing key the
    /// generated table files that operation under.
    fn modelled_operations() -> Vec<String> {
        let source = ::std::fs::read_to_string(MODEL_PATH).expect("the model is readable");
        let model: Value = ::serde_json::from_str(&source).expect("the model parses");
        let shapes = model
            .get("shapes")
            .and_then(Value::as_object)
            .expect("the model declares shapes");
        shapes
            .iter()
            .filter(|(_, shape)| shape.get("type").and_then(Value::as_str) == Some("operation"))
            .map(|(id, _)| {
                id.rsplit_once('#')
                    .map_or_else(|| id.clone(), |(_, name)| name.to_string())
            })
            .collect()
    }

    /// One service over the shared engine, as the router builds it.
    fn service() -> crate::EmulatedService<::engine::InMemoryEngine> {
        crate::EmulatedService::new(Arc::new(::engine::InMemoryEngine::new()))
    }

    /// RULE: every operation the model declares is served behind the door, so no operation
    /// keeps the single-clause refusal because a list was not extended.
    #[test]
    fn every_modelled_operation_states_its_refusal_through_the_door() {
        let served = service();
        let table = refusal_table::<::engine::InMemoryEngine>(served.definition());
        let declared = modelled_operations();
        assert!(
            !declared.is_empty(),
            "expected the model to declare operations, found none"
        );
        for operation in &declared {
            assert!(
                table.contains_key(operation.as_str()),
                "case {operation:?}: expected it to be served behind the door, which only \
                 these keys are: {:?}",
                {
                    let mut keys: Vec<&str> = table.keys().copied().collect();
                    keys.sort_unstable();
                    keys
                }
            );
        }
        assert_eq!(
            table.len(),
            declared.len(),
            "expected one door per modelled operation, got {} for {} operations",
            table.len(),
            declared.len()
        );
    }

    /// RULE: the sentence about a provider is attached to an operation whose own input shape
    /// declares the union that selects one, read off that schema rather than listed by hand.
    ///
    /// The rows span what the rule generalises over: an input that declares the member, inputs
    /// that declare a DIFFERENT union-typed member, one that declares a member of the same
    /// shape family under another name, and one that declares no member at all.
    #[test]
    fn only_an_input_declaring_the_provider_union_carries_that_sentence() {
        type Eng = ::engine::InMemoryEngine;
        let rows: [(&str, &::aws_smithy_schema::Schema, bool); 5] = [
            (
                "the create that takes a connector configuration",
                <crate::ops::create_connector::CreateConnector<Eng> as Operation>::INPUT_SCHEMA,
                true,
            ),
            (
                "a read whose selector is another union",
                <crate::ops::list_resources_by_connector::ListResourcesByConnector<Eng> as Operation>::INPUT_SCHEMA,
                false,
            ),
            (
                "a start whose source configuration is another union",
                <crate::ops::start_third_party_telemetry_enrichment::StartThirdPartyTelemetryEnrichment<Eng> as Operation>::INPUT_SCHEMA,
                false,
            ),
            (
                "a create that takes a structure, not a union",
                <crate::ops::create_telemetry_rule::CreateTelemetryRule<Eng> as Operation>::INPUT_SCHEMA,
                false,
            ),
            (
                "an operation whose input declares no member",
                <crate::ops::get_telemetry_evaluation_status::GetTelemetryEvaluationStatus<Eng> as Operation>::INPUT_SCHEMA,
                false,
            ),
        ];
        for (case, input, expected) in rows {
            let selects = selects_a_provider(input);
            assert_eq!(
                selects, expected,
                "case {case:?}: expected selects_a_provider {expected}, got {selects}"
            );
        }
    }
}
