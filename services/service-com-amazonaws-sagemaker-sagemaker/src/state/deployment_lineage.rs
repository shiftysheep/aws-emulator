// SPDX-License-Identifier: CC0-1.0

//! The AUTO-TRACKED lineage of a model DEPLOYMENT: the lineage entities and the edges this
//! service records itself when a model is deployed to an endpoint, so the lineage queries
//! report the deployment's graph without the caller making a single `CreateArtifact`,
//! `CreateAction`, `CreateContext` or `AddAssociation` call.
//!
//! One write path, shared by every call that DEPLOYS a model to an endpoint (`CreateEndpoint`
//! and the `UpdateEndpoint` that deploys another configuration over it), so a deployment's
//! graph has the same shape whichever call started it:
//!
//! * one ARTIFACT per distinct thing the deployment stands up — the container image each
//!   deployed model runs, and the model data it downloads — reported by `ListArtifacts`;
//! * one ACTION for the deployment itself, reported by `ListActions`;
//! * one CONTEXT for the endpoint being deployed to, reported by `ListContexts`; and
//! * the EDGES that join them, reported by `ListAssociations`: every artifact to the action,
//!   and the action to the endpoint's context.
//!
//! The entities are the SAME records the lineage creates write ([`super::Artifact`],
//! [`super::Action`], [`super::Context`], [`super::Association`]) in the same stores, under
//! the same bounds, so every lineage reader — the listings, `DescribeArtifact`,
//! `QueryLineage`, `DeleteAssociation` — sees an auto-tracked entity exactly as it sees one a
//! caller created.
//!
//! Nothing here is re-created: an artifact for a source the account already holds one for,
//! and the context of an endpoint already tracked, are REUSED, so redeploying the same model
//! to the same endpoint adds the deployment's own action and edges rather than a second copy
//! of its upstream graph.

use super::*;

/// The `ArtifactType` of the artifact that stands for a CONTAINER IMAGE a deployment runs.
///
/// A deployment's upstream graph answers "which model artifact and which image back this
/// endpoint", so the two kinds of thing it stands up are told apart by the artifact's own
/// type — `ArtifactType` is a free `String256`, and these are the words the lineage
/// documentation uses for the two entities a deployment produces.
pub const IMAGE_ARTIFACT_TYPE: &str = "Image";

/// The `ArtifactType` of the artifact that stands for a MODEL a deployment serves, and for the
/// model data it is served from. See [`IMAGE_ARTIFACT_TYPE`].
pub const MODEL_ARTIFACT_TYPE: &str = "Model";

/// The `ActionType` of the action that stands for one deployment of a model to an endpoint.
pub const MODEL_DEPLOYMENT_ACTION_TYPE: &str = "ModelDeployment";

/// The `ContextType` of the context that stands for the endpoint a deployment deploys to.
pub const ENDPOINT_CONTEXT_TYPE: &str = "Endpoint";

/// The edge an upstream artifact has to the deployment action: "ContributedTo - The source
/// contributed to the destination or had a part in enabling the destination"
/// (`AddAssociation$AssociationType`), which is what the model and its image did for the
/// deployment.
pub const EDGE_CONTRIBUTED_TO: &str = "ContributedTo";

/// The edge the deployment action has to the endpoint's context: "AssociatedWith - The source
/// is connected to the destination. For example, an approval workflow is associated with a
/// model deployment" (`AddAssociation$AssociationType`).
pub const EDGE_ASSOCIATED_WITH: &str = "AssociatedWith";

/// One thing a deployment stands up that the lineage graph records an ARTIFACT for: what kind
/// of thing it is ([`IMAGE_ARTIFACT_TYPE`] / [`MODEL_ARTIFACT_TYPE`]) and the URI that
/// identifies it — a model's own ARN, the Amazon S3 location of its data, or a container image
/// path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeployedSource {
    pub artifact_type: &'static str,
    pub uri: String,
}

/// Every source the fleet of `variants` stands up, in the order the fleet names them and with
/// no URI repeated.
///
/// What a deployment stands up is, for each MODEL its variants host: the model itself, named by
/// its own ARN — the identifier every reader resolves a model by, and the one a client walks
/// back to from the endpoint serving it; the model data that model is served from, which is
/// what the fleet downloads to serve it ([`deployed_model_artifacts`], which resolves a registry
/// deployment's data the same way the download does); and each container image that runs it, by
/// the path the model registered ([`Model::deployed_images`], "the image path you specified when
/// you created the model").
///
/// A variant naming no model, or a model this account does not hold, stands up nothing and
/// contributes no artifact; two variants hosting ONE model stand up that model, its data and its
/// images once, not twice; and a model whose containers carry no model data stands up the model
/// and its images alone, there being no model data for an artifact to stand for.
pub fn deployment_sources<'variants>(
    store: &ComAmazonawsSagemakerSagemakerState,
    variants: impl IntoIterator<Item = &'variants ProductionVariant>,
) -> Vec<DeployedSource> {
    let mut sources: Vec<DeployedSource> = Vec::new();
    for variant in variants {
        let Some(model) = variant
            .model_name
            .as_deref()
            .and_then(|name| store.models.get(name))
        else {
            continue;
        };
        let of_this_model = ::std::iter::once(DeployedSource {
            artifact_type: MODEL_ARTIFACT_TYPE,
            uri: model.arn.clone(),
        })
        .chain(
            deployed_model_artifacts(store, [variant])
                .into_iter()
                .map(|artifact| DeployedSource {
                    artifact_type: MODEL_ARTIFACT_TYPE,
                    uri: artifact.uri,
                }),
        )
        .chain(
            model
                .deployed_images
                .iter()
                .filter_map(|image| image.specified_image.clone())
                .map(|uri| DeployedSource {
                    artifact_type: IMAGE_ARTIFACT_TYPE,
                    uri,
                }),
        );
        for source in of_this_model {
            if !sources.contains(&source) {
                sources.push(source);
            }
        }
    }
    sources
}

/// What auto-tracking a deployment put in the lineage stores: the ARNs of the entities and
/// the edges this call brought into being, so its caller records each as the state change it
/// is.
///
/// An entity that was already there is NOT listed: it is not a resource this call created.
#[derive(Debug, Clone, Default)]
pub struct TrackedLineage {
    pub created_arns: Vec<String>,
}

impl ComAmazonawsSagemakerSagemakerState {
    /// Record the lineage of one deployment of a model to the endpoint `endpoint_arn`: the
    /// artifacts of what it stands up, the action of the deployment itself, the context of the
    /// endpoint, and the edges joining them.
    ///
    /// Called by every write that DEPLOYS — `CreateEndpoint` and the `UpdateEndpoint` that
    /// deploys another configuration — with the sources that deployment stands up
    /// ([`deployment_sources`]). A reporting operation never calls it: auto-tracking is a
    /// side effect of the deployment, so the entities exist from the call that deployed and a
    /// later read neither adds nor changes one.
    ///
    /// Every store it writes keeps its own bound ([`ARTIFACT_QUOTA`], [`ACTION_QUOTA`],
    /// [`CONTEXT_QUOTA`], [`ASSOCIATION_QUOTA`]): an entity that does not fit is not written,
    /// and the deployment is NOT refused for it — the call is about the endpoint, exactly as
    /// `ensure_lineage_group` does not refuse a lineage-entity create for the group bound.
    pub fn track_deployment_lineage(
        &mut self,
        region: &str,
        endpoint_name: &str,
        endpoint_arn: &str,
        sources: &[DeployedSource],
        created_by: &UserContext,
        now: SystemTime,
    ) -> TrackedLineage {
        let mut tracked = TrackedLineage::default();
        // A lineage entity belongs to the Region's default lineage group, and SageMaker models
        // no `CreateLineageGroup`: whichever call puts the first entity in it materialises it,
        // exactly as the lineage-entity creates do.
        if let Some(group_arn) =
            self.ensure_lineage_group(region, &default_lineage_group_name(region), now)
        {
            tracked.created_arns.push(group_arn);
        }

        let artifact_arns: Vec<String> = sources
            .iter()
            .filter_map(|source| {
                self.ensure_lineage_artifact(
                    region,
                    source.artifact_type,
                    &source.uri,
                    now,
                    &mut tracked,
                )
            })
            .collect();
        let action_arn =
            self.record_deployment_action(region, endpoint_name, endpoint_arn, now, &mut tracked);
        let context_arn = self.ensure_endpoint_context(
            region,
            endpoint_name,
            endpoint_arn,
            created_by,
            now,
            &mut tracked,
        );

        if let Some(action_arn) = &action_arn {
            for artifact_arn in &artifact_arns {
                self.record_lineage_edge(
                    artifact_arn,
                    action_arn,
                    EDGE_CONTRIBUTED_TO,
                    created_by,
                    now,
                );
            }
            if let Some(context_arn) = &context_arn {
                self.record_lineage_edge(
                    action_arn,
                    context_arn,
                    EDGE_ASSOCIATED_WITH,
                    created_by,
                    now,
                );
            }
        }
        tracked
    }

    /// The artifact that stands for the thing `uri` names, creating it when the account holds
    /// none for that `(SourceUri, ArtifactType)` pair in `region`.
    ///
    /// Shared by every write that AUTO-TRACKS lineage — a deployment's ([`Self::track_deployment_lineage`])
    /// and a training job's ([`Self::track_training_job_lineage`]) — so an artifact one of them
    /// stood up is the one the other joins to rather than a second node for the same thing.
    ///
    /// REUSED rather than re-created, because an artifact is the thing its source URI names:
    /// two deployments of one image are two deployments OF THE SAME IMAGE, so they share its
    /// upstream node and a client walking either one reaches it. The artifact carries NO name
    /// — `ArtifactName` is optional, and a model ARN, an image path or an S3 URI is not an
    /// `ExperimentEntityName` — so nothing invents one for it.
    ///
    /// `None` when the artifact store is at [`ARTIFACT_QUOTA`] and cannot take another.
    pub(crate) fn ensure_lineage_artifact(
        &mut self,
        region: &str,
        artifact_type: &str,
        uri: &str,
        now: SystemTime,
        tracked: &mut TrackedLineage,
    ) -> Option<String> {
        if let Some(existing) = self.artifacts.values().find(|artifact| {
            artifact.region == region
                && artifact.artifact_type == artifact_type
                && artifact.source.source_uri == uri
        }) {
            return Some(existing.arn.clone());
        }
        if !self.artifacts_below_quota() {
            tracing::warn!(
                bound = ARTIFACT_QUOTA,
                region,
                "the artifact store is at its bound, so this auto-tracked artifact was not \
                 recorded"
            );
            return None;
        }
        // The id is the server's, as it is for every artifact: a lineage artifact is named by
        // its ARN and nothing the service auto-tracks carries an identifier to name one by.
        let arn = resource_arn(region, ARTIFACT_KIND, &mint_opaque_resource_id());
        self.artifacts.insert(
            arn.clone(),
            Artifact {
                arn: arn.clone(),
                region: region.to_string(),
                name: None,
                artifact_type: artifact_type.to_string(),
                source: stored_artifact_source(ArtifactSource {
                    source_uri: uri.to_string(),
                    source_types: None,
                }),
                properties: BTreeMap::new(),
                metadata_properties: None,
                tags: Vec::new(),
                creation_time: now,
                last_modified_time: now,
            },
        );
        tracked.created_arns.push(arn.clone());
        Some(arn)
    }

    /// The action that stands for THIS deployment, which is always a new one: every deployment
    /// of a model to an endpoint is its own event, so a second deployment to the same endpoint
    /// records a second action rather than moving the first.
    ///
    /// Its `Source` is the endpoint being deployed to, so `ListActions` narrowed by that
    /// `SourceUri` reports the deployments of one endpoint. Its NAME carries the endpoint's
    /// name and a minted id, because `ActionName` is unique to the account in the Region and a
    /// deployment carries no name of its own; both parts keep the name inside
    /// `ExperimentEntityName` (`len 1..120`, `^[a-zA-Z0-9](-*[a-zA-Z0-9]){0,119}$`), since an
    /// `EndpointName` is at most 63 of those characters and the id is 32 hex digits.
    ///
    /// `None` when the action store is at [`ACTION_QUOTA`] and cannot take another.
    fn record_deployment_action(
        &mut self,
        region: &str,
        endpoint_name: &str,
        endpoint_arn: &str,
        now: SystemTime,
        tracked: &mut TrackedLineage,
    ) -> Option<String> {
        if !self.actions_below_quota() {
            tracing::warn!(
                bound = ACTION_QUOTA,
                region,
                "the action store is at its bound, so this deployment's action was not \
                 auto-tracked"
            );
            return None;
        }
        let name = format!("{endpoint_name}-{}", mint_opaque_resource_id());
        let arn = resource_arn(region, ACTION_KIND, &name);
        self.actions.insert(
            arn.clone(),
            Action {
                name,
                arn: arn.clone(),
                region: region.to_string(),
                source: crate::ops::types::ActionSource {
                    source_uri: endpoint_arn.to_string(),
                    source_type: None,
                    source_id: None,
                },
                action_type: MODEL_DEPLOYMENT_ACTION_TYPE.to_string(),
                description: None,
                // `ActionStatus` is what a caller sets on an action it manages; a deployment
                // reports its own progress through the endpoint's `EndpointStatus`, so the
                // action carries no status rather than one nothing moves.
                status: None,
                properties: BTreeMap::new(),
                metadata_properties: None,
                tags: Vec::new(),
                creation_time: now,
                last_modified_time: now,
            },
        );
        tracked.created_arns.push(arn.clone());
        Some(arn)
    }

    /// The context that stands for the endpoint being deployed to, creating it when the
    /// account holds none for that endpoint in `region`.
    ///
    /// ONE context per endpoint, found by the endpoint its `Source` names: an endpoint is one
    /// node of the graph whatever has been deployed to it, so a redeployment joins its action
    /// to the context the first deployment made rather than minting a second node for the same
    /// endpoint.
    ///
    /// `None` when the context store is at [`CONTEXT_QUOTA`], or when the account already
    /// holds a context of its own under the endpoint's name: `ContextName` is unique to the
    /// account in the Region, and auto-tracking never takes a name a caller created something
    /// else under.
    fn ensure_endpoint_context(
        &mut self,
        region: &str,
        endpoint_name: &str,
        endpoint_arn: &str,
        created_by: &UserContext,
        now: SystemTime,
        tracked: &mut TrackedLineage,
    ) -> Option<String> {
        if let Some(existing) = self.contexts.values().find(|context| {
            context.region == region
                && context.context_type == ENDPOINT_CONTEXT_TYPE
                && context.source.source_uri == endpoint_arn
        }) {
            return Some(existing.arn.clone());
        }
        // An `EndpointName` is already a legal `ContextName` (`len 1..63` of
        // `^[a-zA-Z0-9](-*[a-zA-Z0-9]){0,62}$`, inside `ContextName`'s own
        // `^[a-zA-Z0-9]([-_]*[a-zA-Z0-9]){0,119}$`), so the endpoint's own name is what its
        // context answers to — the name a client looks the endpoint's node up by.
        let arn = resource_arn(region, CONTEXT_KIND, endpoint_name);
        if self.contexts.contains_key(&arn) {
            tracing::warn!(
                region,
                "a context of that name is already held, so this endpoint's context was not \
                 auto-tracked"
            );
            return None;
        }
        if !self.contexts_below_quota() {
            tracing::warn!(
                bound = CONTEXT_QUOTA,
                region,
                "the context store is at its bound, so this endpoint's context was not \
                 auto-tracked"
            );
            return None;
        }
        self.contexts.insert(
            arn.clone(),
            Context {
                name: endpoint_name.to_string(),
                arn: arn.clone(),
                region: region.to_string(),
                source: crate::ops::types::ContextSource {
                    source_uri: endpoint_arn.to_string(),
                    source_type: None,
                    source_id: None,
                },
                context_type: ENDPOINT_CONTEXT_TYPE.to_string(),
                description: None,
                properties: BTreeMap::new(),
                created_by: created_by.clone(),
                last_modified_by: created_by.clone(),
                tags: Vec::new(),
                creation_time: now,
                last_modified_time: now,
            },
        );
        tracked.created_arns.push(arn.clone());
        Some(arn)
    }

    /// Record one edge of an auto-tracked graph, unless the association store is at
    /// [`ASSOCIATION_QUOTA`] or the edge is already there.
    ///
    /// The `(SourceArn, DestinationArn)` pair is an association's whole identity, so an edge
    /// the graph already holds keeps the instant it came into being — the same rule
    /// `AddAssociation` applies to a repeated add.
    pub(crate) fn record_lineage_edge(
        &mut self,
        source_arn: &str,
        destination_arn: &str,
        association_type: &str,
        created_by: &UserContext,
        now: SystemTime,
    ) {
        debug_assert!(
            crate::ops::types::ASSOCIATION_EDGE_TYPE_VALUES.contains(&association_type),
            "an auto-tracked edge must carry a modelled AssociationEdgeType"
        );
        let key = (source_arn.to_string(), destination_arn.to_string());
        if self.associations.contains_key(&key) {
            return;
        }
        if !self.associations_below_quota() {
            tracing::warn!(
                bound = ASSOCIATION_QUOTA,
                "the association store is at its bound, so this auto-tracked edge was not \
                 recorded"
            );
            return;
        }
        self.associations.insert(
            key,
            Association {
                source_arn: source_arn.to_string(),
                destination_arn: destination_arn.to_string(),
                association_type: Some(association_type.to_string()),
                created_by: created_by.clone(),
                creation_time: now,
            },
        );
    }
}
