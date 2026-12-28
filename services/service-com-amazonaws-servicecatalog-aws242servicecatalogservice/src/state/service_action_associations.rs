// SPDX-License-Identifier: CC0-1.0

//! The ASSOCIATION between a self-service action and a product version: its own concern,
//! in its own file, shared by every operation that makes or removes one.
//!
//! The association is stored on the VERSION
//! ([`super::ProvisioningArtifact::service_action_ids`]), so one rule decides what making
//! and removing one does, whether the request names a single triple
//! (`AssociateServiceActionWithProvisioningArtifact`,
//! `DisassociateServiceActionFromProvisioningArtifact`) or a list of them (the two
//! `Batch…` operations): a single-triple request lifts a refusal into its own modelled
//! error, and a batch reports the same refusal per entry under the error code the model
//! gives it ([`ServiceActionAssociationRefusalKind::error_code`]). Without that one rule a
//! triple written by one operation would not be the triple another reads.

use super::ComAmazonawsServicecatalogAws242servicecatalogserviceState as CatalogState;

/// WHY an association between a self-service action and a product version could not be
/// made or removed: the kind of refusal, and the sentence that names the resources it is
/// about.
#[derive(Debug, Clone)]
pub struct ServiceActionAssociationRefusal {
    /// Which refusal it is, which decides the modelled error or error code it is reported
    /// under.
    pub kind: ServiceActionAssociationRefusalKind,
    /// The sentence reported with it, naming the resources the refusal is about.
    pub message: String,
}

/// The kinds of refusal [`ServiceActionAssociationRefusal`] carries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ServiceActionAssociationRefusalKind {
    /// One of the three resources the association is made out of — the action, the
    /// product or the version — is not one this account holds, or the pair a removal
    /// addresses is not stored.
    NotFound,
    /// The (version, action) pair is already stored.
    Duplicate,
    /// The version already carries as many actions as it may
    /// ([`super::MAX_SERVICE_ACTIONS_PER_PROVISIONING_ARTIFACT`]).
    LimitExceeded,
}

impl ServiceActionAssociationRefusalKind {
    /// The modelled `ServiceActionAssociationErrorCode` a batch operation reports this
    /// refusal under: the model declares exactly DUPLICATE_RESOURCE, INTERNAL_FAILURE,
    /// LIMIT_EXCEEDED, RESOURCE_NOT_FOUND, THROTTLING and INVALID_PARAMETER
    /// (`smithy_query query="shape" shape="ServiceActionAssociationErrorCode"`).
    pub fn error_code(self) -> &'static str {
        match self {
            Self::NotFound => "RESOURCE_NOT_FOUND",
            Self::Duplicate => "DUPLICATE_RESOURCE",
            Self::LimitExceeded => "LIMIT_EXCEEDED",
        }
    }
}

impl CatalogState {
    /// Store the association of the self-service action `service_action_id` with the
    /// version `provisioning_artifact_id` of `product_id`, or answer WHY it could not be
    /// stored.
    ///
    /// Every one of the three resources the association is made out of must exist before
    /// anything is stored, so a refused association records nothing. The action is checked
    /// first: it is the subject of the call, and the account has to hold one before any
    /// version can carry it. A version lives ON its product, so the product is resolved
    /// before the version. A pair already stored is the duplicate — the association is
    /// addressed by that pair and mints no id of its own — and a version already carrying
    /// its full set is the limit, consulted BEFORE the pair is stored so a caller cannot
    /// grow one version's record without bound by repeating the call.
    pub fn associate_service_action_with_artifact(
        &mut self,
        product_id: &str,
        provisioning_artifact_id: &str,
        service_action_id: &str,
    ) -> Result<(), ServiceActionAssociationRefusal> {
        if !self.service_actions.contains_key(service_action_id) {
            return Err(not_found(super::service_action_not_found_message(
                service_action_id,
            )));
        }
        let artifact = self.addressed_provisioning_artifact(product_id, provisioning_artifact_id)?;
        if artifact.service_action_ids.contains(service_action_id) {
            return Err(ServiceActionAssociationRefusal {
                kind: ServiceActionAssociationRefusalKind::Duplicate,
                message: association_message(
                    service_action_id,
                    "is already associated with",
                    product_id,
                    provisioning_artifact_id,
                ),
            });
        }
        if artifact.service_action_ids.len() >= super::MAX_SERVICE_ACTIONS_PER_PROVISIONING_ARTIFACT
        {
            return Err(ServiceActionAssociationRefusal {
                kind: ServiceActionAssociationRefusalKind::LimitExceeded,
                message: format!(
                    "A provisioning artifact cannot hold more than {} associated service actions.",
                    super::MAX_SERVICE_ACTIONS_PER_PROVISIONING_ARTIFACT
                ),
            });
        }
        artifact
            .service_action_ids
            .insert(service_action_id.to_string());
        Ok(())
    }

    /// Remove that same association, or answer why it could not be removed.
    ///
    /// The three resources the association is made out of are resolved in the same order a
    /// removal as a storing of one does — the action, then the product, then the version —
    /// so an identifier this account holds no resource for is refused as THAT resource
    /// being absent, and never as an association that is merely not stored: an identifier
    /// naming no action is a fault no retry mends, while a pair that is not stored is the
    /// removal already being done. Only once all three resolve is the (version, action)
    /// PAIR the removal addresses looked for, and a pair the store does not hold is the
    /// not-found: there is no association to remove, whether the action was never
    /// associated with this version or has already been disassociated from it. The
    /// action's own record is untouched — it is the ASSOCIATION that is removed, and
    /// `DeleteServiceAction` is what removes the action itself.
    pub fn disassociate_service_action_from_artifact(
        &mut self,
        product_id: &str,
        provisioning_artifact_id: &str,
        service_action_id: &str,
    ) -> Result<(), ServiceActionAssociationRefusal> {
        if !self.service_actions.contains_key(service_action_id) {
            return Err(not_found(super::service_action_not_found_message(
                service_action_id,
            )));
        }
        let artifact = self.addressed_provisioning_artifact(product_id, provisioning_artifact_id)?;
        if !artifact.service_action_ids.remove(service_action_id) {
            return Err(not_found(association_message(
                service_action_id,
                "is not associated with",
                product_id,
                provisioning_artifact_id,
            )));
        }
        Ok(())
    }

    /// The stored version `provisioning_artifact_id` of `product_id`, or the not-found
    /// refusal naming whichever of the two the account does not hold — the one resolution
    /// both halves of the association rule share.
    fn addressed_provisioning_artifact(
        &mut self,
        product_id: &str,
        provisioning_artifact_id: &str,
    ) -> Result<&mut super::ProvisioningArtifact, ServiceActionAssociationRefusal> {
        let Some(product) = self.products.get_mut(product_id) else {
            return Err(not_found(super::product_not_found_message(product_id)));
        };
        product
            .provisioning_artifacts
            .get_mut(provisioning_artifact_id)
            .ok_or_else(|| {
                not_found(super::provisioning_artifact_not_found_for_id_message(
                    provisioning_artifact_id,
                ))
            })
    }
}

/// The sentence a refusal about the ASSOCIATION ITSELF states: an association IS the
/// (action, product, version) triple, so a refusal about one names all three — the action
/// first, then what is or is not the case of it, then the product and the version the
/// association hangs off, each named as this sentence spells that resource
/// ([`PRODUCT_IN_SENTENCE`], [`PROVISIONING_ARTIFACT_IN_SENTENCE`]).
///
/// One template for both halves of the rule — a pair already stored and a pair that is not
/// stored — so a caller reads the same triple back whichever way the request was refused,
/// and the single-triple operations and the batch ones cannot word it differently.
fn association_message(
    service_action_id: &str,
    state_of_it: &str,
    product_id: &str,
    provisioning_artifact_id: &str,
) -> String {
    format!(
        "Service action {service_action_id} {state_of_it} {PRODUCT_IN_SENTENCE} {product_id} and \
         {PROVISIONING_ARTIFACT_IN_SENTENCE} {provisioning_artifact_id}"
    )
}

/// How a refusal about the association names the PRODUCT the version hangs off: inside this
/// sentence the product is an ordinary noun, lower-case, NOT the emulator's internal type
/// name for the resource.
const PRODUCT_IN_SENTENCE: &str = "product";

/// How that same refusal names the VERSION: the lower-camel spelling the API itself gives
/// that resource inside this sentence, again not the internal type name. A sentence that
/// states a not-found for the ID LOOKUP is a different sentence and keeps its own wording
/// ([`crate::state::provisioning_artifact_not_found_for_id_message`]).
const PROVISIONING_ARTIFACT_IN_SENTENCE: &str = "provisioningArtifact";

/// The not-found refusal, worded by the caller: the action, the product, the version and
/// the pair a removal addresses are all refused this way, so the kind is spelled once.
fn not_found(message: String) -> ServiceActionAssociationRefusal {
    ServiceActionAssociationRefusal {
        kind: ServiceActionAssociationRefusalKind::NotFound,
        message,
    }
}
