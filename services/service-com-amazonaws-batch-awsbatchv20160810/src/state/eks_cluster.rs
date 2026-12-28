// SPDX-License-Identifier: CC0-1.0

//! The Amazon EKS CLUSTER a compute environment is bound to: resolving it before the
//! environment is created, and the access entry AWS Batch manages on it.
//!
//! # The cluster must exist, and Batch must be able to read it
//!
//! `EksConfiguration` is "configuration for the Amazon EKS cluster that supports the Batch
//! compute environment. The cluster MUST EXIST before the compute environment can be created",
//! and `CreateComputeEnvironment$eksConfiguration` states how Batch learns that: "to create a
//! compute environment that uses EKS resources, the caller must have permissions to call
//! `eks:DescribeCluster`". So the create RESOLVES the named cluster through that operation
//! before it stores anything, and a cluster Amazon EKS does not answer for is refused with the
//! sentence Amazon EKS answered — a client that cannot read the cluster is told which cluster,
//! in the service's own words, instead of being handed a valid-looking environment bound to
//! nothing.
//!
//! What the cluster answers is also what the rest of the create is judged against: its
//! Kubernetes version against the window Batch supports ([`super::kubernetes_versions`]) and
//! its `accessConfig.authenticationMode` against the access entry the configuration asks for.
//!
//! # The access entry is a resource of the CLUSTER
//!
//! `EksConfiguration$accessEntry` records "whether Batch manages an access entry on the
//! cluster", and `EksAccessEntry$status` is "the observed state of the access entry ON THE
//! CLUSTER: `ACTIVE` means that an access entry for the compute environment exists on the
//! cluster … `INACTIVE` means that no Batch-managed access entry is present". The entry is
//! therefore Amazon EKS's resource, created and deleted through that service's own
//! `CreateAccessEntry`/`DeleteAccessEntry` for the principal Batch assumes
//! ([`super::service_linked_role_arn`]), and the status this store reports is what those calls
//! answered — never a value only this crate believes in.
//!
//! Which way the entry is owed is NOT one environment's `desiredState` alone: "Batch compares
//! the `desiredState` across all compute environments that target the same cluster. The
//! Batch-managed access entry is created only when all compute environments have
//! `desiredState=ENABLED`, and deleted only when all have `desiredState=DISABLED`"
//! ([`ComAmazonawsBatchAwsbatchv20160810State::owed_access_entry`]).
//!
//! # How it reaches Amazon EKS
//!
//! Exactly as the Amazon ECS cluster backing an environment does ([`super::ecs_cluster`]): the
//! call is QUEUED under this store's lock, where the environment changes, and drained by the
//! caller once that lock is released, so no in-process request is made while a guard is held.
//! The queue is a ring bounded by [`MAX_PENDING_ACCESS_ENTRIES`].

use super::*;

/// `EksAccessEntryDesiredState$ENABLED` — "Batch manages an access entry on the cluster for the
/// compute environment".
pub const ACCESS_ENTRY_ENABLED: &str = "ENABLED";

/// `EksAccessEntryDesiredState$DISABLED` — "Batch deletes the Batch-managed access entry for the
/// cluster".
pub const ACCESS_ENTRY_DISABLED: &str = "DISABLED";

/// `EksAccessEntryDesiredState$INHERIT_FROM_CLUSTER` — "Batch defers to the cluster's current
/// access entry status", which is also how a configuration that states no `accessEntry` at all
/// is read ("for the purpose of provisioning the access entry, Batch behaves as it does for
/// `INHERIT_FROM_CLUSTER`").
pub const ACCESS_ENTRY_INHERIT_FROM_CLUSTER: &str = "INHERIT_FROM_CLUSTER";

/// `EksAccessEntryStatus$ACTIVE` — "an access entry for the compute environment exists on the
/// cluster".
pub const ACCESS_ENTRY_ACTIVE: &str = "ACTIVE";

/// `EksAccessEntryStatus$INACTIVE` — "no Batch-managed access entry is present".
pub const ACCESS_ENTRY_INACTIVE: &str = "INACTIVE";

/// The one Amazon EKS `authenticationMode` that does not carry the `aws-auth` ConfigMap: the
/// cluster "relies only on access entries", which is why Batch cannot be asked to stop managing
/// one on it ([`disabled_access_entry_detail`]).
pub const API_AUTHENTICATION_MODE: &str = "API";

/// The Amazon EKS resource kind a cluster ARN names.
const CLUSTER_RESOURCE_KIND: &str = "cluster";

/// Amazon EKS's name as the SDK layer that relayed the call reports it in a relayed refusal's
/// envelope — neither the endpoint prefix nor the casing of that service's `sdkId`.
const EKS_RELAY_SERVICE: &str = "Eks";

/// The Amazon EKS error codes that say an `eksClusterArn` resolves to no cluster this caller can
/// read: `ResourceNotFoundException` for a name Amazon EKS holds no cluster of,
/// `InvalidParameterException` for a value that is not a cluster name at all, and
/// `AccessDeniedException` for a cluster the caller may not `DescribeCluster`. Each is a
/// judgement Amazon EKS states about the very cluster Batch was asked to resolve, so under any
/// of them the create cannot be made.
///
/// Anything else is this emulator failing to ASK rather than Amazon EKS reporting on the
/// cluster, so it grounds no refusal.
const CLUSTER_REFUSAL_CODES: [&str; 3] = [
    "ResourceNotFoundException",
    "InvalidParameterException",
    "AccessDeniedException",
];

/// The access policies AWS Batch associates with the entry it manages, the pair Amazon EKS
/// publishes for it: the CLUSTER-scoped access Batch is granted on the cluster's own objects,
/// and the NAMESPACE-scoped access it is granted on the namespace it manages pods in
/// (`EksConfiguration$kubernetesNamespace`: "Batch manages pods in this namespace").
///
/// Named by Amazon EKS's own published catalog (`ListAccessPolicies`), so the ARNs a client
/// reads off the entry are policies that service really publishes.
const BATCH_CLUSTER_ACCESS_POLICY: &str = "AWSBatchClusterPolicy";

/// The namespace-scoped half of that pair; see [`BATCH_CLUSTER_ACCESS_POLICY`].
const BATCH_NAMESPACE_ACCESS_POLICY: &str = "AWSBatchNamespacePolicy";

/// The ARN prefix every Amazon EKS access policy carries: the policies are the SERVICE's, so
/// the ARN names no Region and carries the literal `aws` where an account-owned resource
/// carries an account id.
const ACCESS_POLICY_ARN_PREFIX: &str = "arn:aws:eks::aws:cluster-access-policy/";

/// `AccessScope$type` for a policy granted over the whole cluster, and
/// [`NAMESPACE_ACCESS_SCOPE`] for one granted over named namespaces.
const CLUSTER_ACCESS_SCOPE: &str = "cluster";

/// `AccessScope$type` for a policy granted over named Kubernetes namespaces; see
/// [`CLUSTER_ACCESS_SCOPE`].
const NAMESPACE_ACCESS_SCOPE: &str = "namespace";

/// How many access-entry calls this store holds undelivered.
///
/// This store's OWN bound, read the way the backing clusters' is
/// ([`MAX_PENDING_ECS_CLUSTERS`]): an environment's access entry is reconciled when the
/// environment is created, updated and removed, and the environments are capped
/// ([`limits::MAX_COMPUTE_ENVIRONMENTS`]). It is a ring, so the oldest undelivered call is
/// dropped before a new one is queued rather than letting the queue grow.
const MAX_PENDING_ACCESS_ENTRIES: usize = 2 * limits::MAX_COMPUTE_ENVIRONMENTS;

/// How many of them ONE drain delivers, under [`MAX_PUBLISHED_PER_DRAIN`]'s rule: what a drain
/// leaves behind keeps the clock pump awake, so nothing is dropped.
const MAX_ACCESS_ENTRY_CALLS_PER_DRAIN: usize = 25;

/// What Amazon EKS answers about the cluster a compute environment names.
///
/// Only the facts the create is judged against: nothing of the cluster is copied into this
/// store, so a later reader asks Amazon EKS rather than this crate's idea of its cluster.
#[derive(Debug, Clone)]
pub struct EksClusterFacts {
    /// The cluster's name, as Amazon EKS keys it.
    pub name: String,
    /// `Cluster$version` — the Kubernetes version its control plane runs.
    pub version: String,
    /// `Cluster$accessConfig.authenticationMode` — how it authenticates Kubernetes callers.
    pub authentication_mode: String,
}

/// The cluster an `eksClusterArn` names, as Amazon EKS keys one: the resource id of a
/// `cluster/<name>` ARN, and the value itself when it is no ARN at all.
///
/// A member documented as an ARN is resolved the way every "name or ARN" member of this service
/// is, so a request that names the cluster plainly reaches the same cluster.
pub fn eks_cluster_name(cluster_arn: &str) -> &str {
    arn_resource(cluster_arn)
        .and_then(|resource| resource.strip_prefix(CLUSTER_RESOURCE_KIND))
        .and_then(|resource| resource.strip_prefix('/'))
        .unwrap_or(cluster_arn)
}

/// What `CreateComputeEnvironment` answers for an `accessEntry` whose `desiredState` is
/// `DISABLED` on a cluster that authenticates only through access entries, and `None` for every
/// configuration the cluster can serve.
///
/// `EksAccessEntryDesiredState$DISABLED` states the rule and the reason: the value "is rejected
/// if the cluster's `authenticationMode` is `API`, because such a cluster doesn't support the
/// `aws-auth` ConfigMap" — with Batch's access entry gone, nothing would authenticate Batch to
/// the cluster at all, which is why such a cluster REQUIRES one
/// ([`DISABLED_ACCESS_ENTRY_ON_API_CLUSTER`]).
pub fn disabled_access_entry_detail(
    configuration: &EksConfiguration,
    facts: &EksClusterFacts,
) -> Option<String> {
    let desired = configuration
        .access_entry
        .as_ref()
        .and_then(|entry| entry.desired_state.as_deref())?;
    (desired == ACCESS_ENTRY_DISABLED && facts.authentication_mode == API_AUTHENTICATION_MODE)
        .then(|| DISABLED_ACCESS_ENTRY_ON_API_CLUSTER.to_string())
}

/// The two sentences that refusal states, as AWS Batch words them for this error class: the
/// `desiredState` that cannot be asked for and the `authenticationMode` that cannot serve it,
/// then the remedy — on such a cluster an access entry is what grants Batch its access, so one
/// is REQUIRED.
///
/// WHOLE and FIXED: the `desiredState` and the `authenticationMode` it names are the only pair
/// this condition holds for, both members of the model's own enums
/// (`EksAccessEntryDesiredState$DISABLED`, which is "rejected if the cluster's
/// `authenticationMode` is `API`, because such a cluster doesn't support the `aws-auth`
/// ConfigMap"), so nothing here is read out of the request or out of the cluster and every
/// caller that asks for the one configuration the cluster cannot serve reads the same text.
pub const DISABLED_ACCESS_ENTRY_ON_API_CLUSTER: &str =
    "EKS Access Entry desiredState cannot be DISABLED when cluster authentication mode is API. \
     Clusters with API authentication mode require an Access Entry for Batch access.";

/// Which way the Batch-managed access entry of ONE cluster is owed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccessEntryCall {
    /// Create it: every compute environment on the cluster asks Batch to manage one.
    Create,
    /// Delete it: every compute environment on the cluster asks Batch to stop.
    Delete,
}

/// ONE call this store owes Amazon EKS for a cluster's Batch-managed access entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingAccessEntryCall {
    /// What is owed.
    pub call: AccessEntryCall,
    /// The cluster the entry lives on, as Amazon EKS keys it.
    pub cluster_name: String,
    /// The principal the entry is for: the role Batch assumes for the environments on that
    /// cluster ([`super::service_linked_role_arn`]).
    pub principal_arn: String,
    /// The namespace Batch manages pods in on that cluster, which is what the namespace-scoped
    /// half of its access is granted over ([`BATCH_NAMESPACE_ACCESS_POLICY`]).
    pub kubernetes_namespace: String,
    /// The Region whose Amazon EKS holds the cluster — the Region its own ARN names.
    pub region: String,
}

impl ComputeEnvironment {
    /// The Amazon EKS cluster this environment is bound to, and `None` for an environment
    /// orchestrated with Amazon ECS.
    pub fn eks_cluster_arn(&self) -> Option<&str> {
        self.eks_configuration
            .as_ref()
            .map(|configuration| configuration.eks_cluster_arn.as_str())
    }

    /// The `desiredState` this environment recorded for Batch's access entry, read as the
    /// member's own documentation reads an absent one: a configuration that states no
    /// `accessEntry` records none, and "for the purpose of provisioning the access entry, Batch
    /// behaves as it does for `INHERIT_FROM_CLUSTER`".
    fn access_entry_desired_state(&self) -> &str {
        self.eks_configuration
            .as_ref()
            .and_then(|configuration| configuration.access_entry.as_ref())
            .and_then(|entry| entry.desired_state.as_deref())
            .unwrap_or(ACCESS_ENTRY_INHERIT_FROM_CLUSTER)
    }

    /// How this environment votes on the entry its cluster holds: `Some(true)` for an
    /// environment that asks Batch to manage one, `Some(false)` for one that asks Batch to stop,
    /// and `None` for one that defers.
    ///
    /// `INHERIT_FROM_CLUSTER` is the deferring value, and what it defers TO is the cluster's
    /// authentication mode: "on a cluster whose authentication mode is `API`, Batch creates and
    /// manages an access entry. On a cluster whose authentication mode is `API_AND_CONFIG_MAP`
    /// or `CONFIG_MAP`, Batch neither adds nor removes an access entry."
    fn access_entry_vote(&self) -> Option<bool> {
        match self.access_entry_desired_state() {
            ACCESS_ENTRY_ENABLED => Some(true),
            ACCESS_ENTRY_DISABLED => Some(false),
            _ => (self.eks_authentication_mode.as_deref() == Some(API_AUTHENTICATION_MODE))
                .then_some(true),
        }
    }
}

impl ComAmazonawsBatchAwsbatchv20160810State {
    /// What the Batch-managed access entry of `cluster_arn` is owed, across every compute
    /// environment that targets that cluster, and `None` while the environments disagree or
    /// every one of them defers.
    ///
    /// The reconciliation `EksAccessEntry` documents: "the Batch-managed access entry is created
    /// only when all compute environments have `desiredState=ENABLED`, and deleted only when all
    /// have `desiredState=DISABLED`", with a deferring environment neither adding nor removing
    /// one.
    pub fn owed_access_entry(&self, cluster_arn: &str) -> Option<AccessEntryCall> {
        let votes: Vec<Option<bool>> = self
            .compute_environments
            .values()
            .filter(|environment| environment.eks_cluster_arn() == Some(cluster_arn))
            .map(ComputeEnvironment::access_entry_vote)
            .collect();
        if votes.is_empty() || votes.iter().any(Option::is_none) {
            return None;
        }
        if votes.iter().all(|vote| *vote == Some(true)) {
            return Some(AccessEntryCall::Create);
        }
        votes
            .iter()
            .all(|vote| *vote == Some(false))
            .then_some(AccessEntryCall::Delete)
    }

    /// Queue whatever the Batch-managed access entry of the cluster `cluster_arn` now owes, after
    /// a compute environment on it was created, updated or removed.
    ///
    /// Nothing is queued while the environments on the cluster leave the entry alone, and
    /// nothing is queued for a cluster this store holds no environment for whose entry it was
    /// not already managing — the removal of the LAST environment on a cluster is what makes the
    /// deletion fall due, which is why the caller passes the configuration of the environment
    /// that went.
    pub fn reconcile_access_entry(&mut self, cluster_arn: &str) {
        let Some(call) = self.owed_access_entry(cluster_arn) else {
            return;
        };
        self.queue_access_entry_call(cluster_arn, call);
    }

    /// The same, for a cluster whose LAST compute environment has just been removed: with no
    /// environment left, Batch manages no entry on it, so the entry it was managing is deleted.
    pub(super) fn reconcile_removed_access_entry(&mut self, removed: &ComputeEnvironment) {
        let Some(cluster_arn) = removed.eks_cluster_arn().map(str::to_string) else {
            return;
        };
        match self.owed_access_entry(&cluster_arn) {
            Some(call) => self.queue_access_entry_call(&cluster_arn, call),
            // No environment on the cluster votes for one any more: whatever this one had Batch
            // manage goes with it.
            None if !self
                .compute_environments
                .values()
                .any(|environment| environment.eks_cluster_arn() == Some(cluster_arn.as_str())) =>
            {
                self.queue_access_entry_call(&cluster_arn, AccessEntryCall::Delete);
            }
            None => {}
        }
    }

    /// Put one access-entry call on the ring, dropping the oldest undelivered one at the bound.
    fn queue_access_entry_call(&mut self, cluster_arn: &str, call: AccessEntryCall) {
        let pending = PendingAccessEntryCall {
            call,
            cluster_name: eks_cluster_name(cluster_arn).to_string(),
            principal_arn: service_linked_role_arn(),
            // The namespace Batch manages pods in on this cluster, read off an environment bound
            // to it; the environments on one cluster may name different namespaces, so the one
            // the grant covers is the first this store holds for it, in a stable order.
            kubernetes_namespace: self
                .compute_environments
                .values()
                .filter(|environment| environment.eks_cluster_arn() == Some(cluster_arn))
                .filter_map(|environment| environment.eks_configuration.as_ref())
                .map(|configuration| configuration.kubernetes_namespace.clone())
                .min()
                .unwrap_or_default(),
            region: arn_region(cluster_arn).unwrap_or(DEFAULT_REGION).to_string(),
        };
        while self.pending_eks_access_entries.len() >= MAX_PENDING_ACCESS_ENTRIES {
            self.pending_eks_access_entries.pop_front();
        }
        self.pending_eks_access_entries.push_back(pending);
    }

    /// Take at most [`MAX_ACCESS_ENTRY_CALLS_PER_DRAIN`] of the access-entry calls not yet
    /// delivered, oldest first.
    ///
    /// Taking the records out under the lock is what stops two concurrent requests from making
    /// the same call twice.
    fn take_pending_access_entries(&mut self) -> Vec<PendingAccessEntryCall> {
        let taking = MAX_ACCESS_ENTRY_CALLS_PER_DRAIN.min(self.pending_eks_access_entries.len());
        self.pending_eks_access_entries.drain(..taking).collect()
    }

    /// Record what Amazon EKS answered for the Batch-managed entry of `cluster_name`: every
    /// compute environment on that cluster observes the one entry, so every one of them reports
    /// the status it now has.
    ///
    /// Written only from a call Amazon EKS ANSWERED, so `ACTIVE` is reported for an entry that
    /// service really holds.
    fn record_access_entry_status(&mut self, cluster_name: &str, status: &str) {
        for environment in self.compute_environments.values_mut() {
            let on_cluster = environment
                .eks_cluster_arn()
                .is_some_and(|arn| eks_cluster_name(arn) == cluster_name);
            if on_cluster {
                environment.eks_access_entry_status = Some(status.to_string());
            }
        }
    }
}

/// `EksConfiguration` as `DescribeComputeEnvironments` reports it for a stored environment.
///
/// The configuration the create recorded, plus the one member only a read carries: `status` is
/// "the observed state of the access entry on the cluster … a READ-ONLY field returned by
/// `DescribeComputeEnvironments`", so EVERY environment bound to a cluster reports it, read off
/// what Amazon EKS answered for that cluster's entry
/// ([`ComAmazonawsBatchAwsbatchv20160810State::record_access_entry_status`]) rather than from
/// the request. The `desiredState` beside it is only the one the create RECORDED: "if you don't
/// specify this field, Batch doesn't record a `desiredState` for the compute environment and
/// `DescribeComputeEnvironments` doesn't return one", so an environment that stated none reports
/// the observed status alone.
pub fn described_eks_configuration(environment: &ComputeEnvironment) -> Option<EksConfiguration> {
    let mut configuration = environment.eks_configuration.clone()?;
    let entry = configuration
        .access_entry
        .get_or_insert_with(EksAccessEntry::default);
    entry.status = Some(
        environment
            .eks_access_entry_status
            .clone()
            .unwrap_or_else(|| ACCESS_ENTRY_INACTIVE.to_string()),
    );
    Some(configuration)
}

/// The IAM action Amazon EKS publishes for reading a cluster, which
/// `CreateComputeEnvironment$eksConfiguration` names as the permission the CALLER must hold:
/// "to create a compute environment that uses EKS resources, the caller must have permissions
/// to call `eks:DescribeCluster`".
const DESCRIBE_CLUSTER_ACTION: &str = "eks:DescribeCluster";

/// The HTTP status Amazon EKS answers a caller it will not let read a cluster.
const ACCESS_DENIED_STATUS: u16 = 403;

/// Whether the CALLER may read the cluster an `eksConfiguration` names, and `Err(detail)` with
/// the sentence the refusal states when it may not.
///
/// The create resolves the cluster "using the caller's identity", so the permission is decided
/// against the policies in force on the caller
/// ([`crate::service::authorization::caller_may_perform`]) — the same documents Amazon EKS's own
/// gate reads — and the refusal carries what that service answers a caller it will not let read
/// a cluster: IAM's own sentence, inside the envelope naming the relayed call, exactly as a
/// cluster Amazon EKS reports nothing for is relayed ([`resolve_eks_cluster`]).
pub fn caller_may_read_eks_cluster<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &smithy_server_runtime::OperationContext<'_>,
    cluster_arn: &str,
) -> Result<(), String> {
    let Err(denial) = crate::service::authorization::caller_may_perform(
        engine,
        ctx,
        DESCRIBE_CLUSTER_ACTION,
        cluster_arn,
    ) else {
        return Ok(());
    };
    let relayed =
        ::service_common::relayed_refusal::RelayedCall::once(EKS_RELAY_SERVICE, ACCESS_DENIED_STATUS);
    Err(::service_common::relayed_refusal::relayed_refusal_message(
        &denial.message,
        relayed,
    ))
}

/// Resolve the cluster an `eksConfiguration` names through Amazon EKS, as the create does
/// before it stores anything.
///
/// `Err` carries the sentence the refusal states: the one AMAZON EKS answered, verbatim, inside
/// the envelope naming the relayed call ([`::service_common::relayed_refusal`]) — the service it
/// was made to, the status that service answered with and that answer's own request id. The
/// cluster is Amazon EKS's resource, so what it says about one it cannot read is what Batch
/// relays rather than a sentence of Batch's own.
///
/// What Amazon EKS answered refuses the cluster only where it says so in its own error code AND
/// states a sentence to carry through ([`CLUSTER_REFUSAL_CODES`]). Anything else is this
/// emulator failing to ASK — an emulator with no Amazon EKS mounted — which grounds no refusal:
/// it is reported in tracing and resolves to `Ok(None)`, so nothing is judged against a cluster
/// nothing answered for, the same best-effort reading every cross-service hop in this crate
/// makes.
pub async fn resolve_eks_cluster(
    callback: &smithy_server_runtime::EmbeddedEmulator,
    cluster_arn: &str,
) -> Result<Option<EksClusterFacts>, String> {
    use ::aws_smithy_types::error::metadata::ProvideErrorMetadata;

    let name = eks_cluster_name(cluster_arn).to_string();
    let region = arn_region(cluster_arn).unwrap_or(DEFAULT_REGION).to_string();
    let answered = eks_client(callback, &region)
        .describe_cluster()
        .name(&name)
        .send()
        .await;
    let error = match answered {
        Ok(answered) => {
            let cluster = answered.cluster();
            return Ok(Some(EksClusterFacts {
                name: cluster
                    .and_then(|cluster| cluster.name())
                    .unwrap_or(&name)
                    .to_string(),
                version: cluster
                    .and_then(|cluster| cluster.version())
                    .unwrap_or_default()
                    .to_string(),
                authentication_mode: cluster
                    .and_then(|cluster| cluster.access_config())
                    .and_then(|config| config.authentication_mode())
                    .map(|mode| mode.as_str())
                    .unwrap_or_default()
                    .to_string(),
            }));
        }
        Err(error) => error,
    };
    let service_error = error.as_service_error();
    let code = service_error
        .and_then(ProvideErrorMetadata::code)
        .unwrap_or_default();
    let reason = service_error
        .and_then(ProvideErrorMetadata::message)
        .unwrap_or_default();
    let answered = CLUSTER_REFUSAL_CODES.contains(&code) && !reason.is_empty();
    let (true, Some(response)) = (answered, error.raw_response()) else {
        ::tracing::warn!(
            cluster = %name,
            error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
            "the Amazon EKS cluster a Batch compute environment names could not be read, \
             so nothing about it is held against the request"
        );
        return Ok(None);
    };
    let relayed = ::service_common::relayed_refusal::RelayedCall::once(
        EKS_RELAY_SERVICE,
        response.status().as_u16(),
    );
    Err(format!(
        "{reason}{}",
        ::service_common::relayed_refusal::relay_envelope_answered(relayed, response.headers())
    ))
}

/// Make every access-entry call this store has queued and nothing has made yet.
///
/// Called by the compute-environment plane's publisher once this store's lock is released, so no
/// guard is held across the in-process request ([`settle_backing_clusters`], which is the one
/// place that plane's cross-service work is delivered). BEST EFFORT, as every cross-service
/// delivery in this tree is: an emulator with no Amazon EKS mounted to ask, and an entry that
/// service refuses, are reported in tracing and leave the observed status as it was — so nothing
/// reports an access entry Amazon EKS does not hold.
pub(super) async fn settle_access_entries(
    callback: &smithy_server_runtime::EmbeddedEmulator,
    state: &::engine::ServiceState<ComAmazonawsBatchAwsbatchv20160810State>,
) {
    // The guard is taken and dropped inside this statement: the records are moved out here so no
    // call is made twice, and no lock is held across an await.
    let calls = state.lock().take_pending_access_entries();
    for pending in calls {
        let client = eks_client(callback, &pending.region);
        let (answered, status) = match pending.call {
            AccessEntryCall::Create => (
                create_managed_access_entry(&client, &pending).await,
                ACCESS_ENTRY_ACTIVE,
            ),
            AccessEntryCall::Delete => (
                client
                    .delete_access_entry()
                    .cluster_name(&pending.cluster_name)
                    .principal_arn(&pending.principal_arn)
                    .send()
                    .await
                    .map(|_| ())
                    .map_err(|error| {
                        ::aws_smithy_types::error::display::DisplayErrorContext(&error).to_string()
                    }),
                ACCESS_ENTRY_INACTIVE,
            ),
        };
        match answered {
            Ok(()) => state
                .lock()
                .record_access_entry_status(&pending.cluster_name, status),
            Err(error) => ::tracing::warn!(
                cluster = %pending.cluster_name,
                principal = %pending.principal_arn,
                error = %error,
                "the Amazon EKS access entry AWS Batch manages for a compute environment could \
                 not be settled, so the status reported for it stands"
            ),
        }
    }
}

/// Create the entry AWS Batch manages on a cluster, and grant it the access Batch needs there.
///
/// An access entry on its own authenticates the principal and authorizes nothing: the ACCESS is
/// the policies associated with it, so the entry is created and the pair Amazon EKS publishes
/// for Batch is associated with it — the cluster-scoped policy over the cluster's own objects
/// and the namespace-scoped one over the namespace Batch manages pods in
/// ([`BATCH_CLUSTER_ACCESS_POLICY`]). A grant Amazon EKS refuses leaves the whole call refused,
/// so no entry is reported `ACTIVE` with the access it needs missing.
async fn create_managed_access_entry(
    client: &::aws_sdk_eks::Client,
    pending: &PendingAccessEntryCall,
) -> Result<(), String> {
    let render = |error: &dyn ::std::fmt::Display| error.to_string();
    client
        .create_access_entry()
        .cluster_name(&pending.cluster_name)
        .principal_arn(&pending.principal_arn)
        .send()
        .await
        .map(|_| ())
        .or_else(|error| {
            // An entry this store already had Amazon EKS create is the entry it wanted: the
            // reconciliation is what decides whether one exists, not how many times it was
            // asked for.
            match ::aws_smithy_types::error::metadata::ProvideErrorMetadata::code(&error) {
                Some("ResourceInUseException") => Ok(()),
                _ => Err(render(
                    &::aws_smithy_types::error::display::DisplayErrorContext(&error),
                )),
            }
        })?;
    for (policy, scope) in [
        (BATCH_CLUSTER_ACCESS_POLICY, CLUSTER_ACCESS_SCOPE),
        (BATCH_NAMESPACE_ACCESS_POLICY, NAMESPACE_ACCESS_SCOPE),
    ] {
        let mut access_scope = ::aws_sdk_eks::types::AccessScope::builder()
            .r#type(::aws_sdk_eks::types::AccessScopeType::from(scope));
        if scope == NAMESPACE_ACCESS_SCOPE {
            if pending.kubernetes_namespace.is_empty() {
                continue;
            }
            access_scope = access_scope.namespaces(&pending.kubernetes_namespace);
        }
        client
            .associate_access_policy()
            .cluster_name(&pending.cluster_name)
            .principal_arn(&pending.principal_arn)
            .policy_arn(format!("{ACCESS_POLICY_ARN_PREFIX}{policy}"))
            .access_scope(access_scope.build())
            .send()
            .await
            .map(|_| ())
            .map_err(|error| {
                render(&::aws_smithy_types::error::display::DisplayErrorContext(
                    &error,
                ))
            })?;
    }
    Ok(())
}

/// An Amazon EKS client over the in-process callback into this same emulator.
///
/// The same configuration every callback client in this workspace uses (see the Amazon ECS one
/// beside it in [`super::ecs_cluster`]): nothing to retry, time out or watch for a stalled
/// stream, because the transport is in process, and the credentials the callback hands over are
/// the emulator's own.
fn eks_client(
    callback: &smithy_server_runtime::EmbeddedEmulator,
    region: &str,
) -> ::aws_sdk_eks::Client {
    let config = ::aws_sdk_eks::Config::builder()
        .behavior_version(::aws_sdk_eks::config::BehaviorVersion::latest())
        .region(::aws_sdk_eks::config::Region::new(region.to_string()))
        .endpoint_url(format!("https://eks.{region}.amazonaws.com"))
        .credentials_provider(callback.aws_credentials_provider())
        .http_client(callback.http_client())
        .retry_config(::aws_sdk_eks::config::retry::RetryConfig::disabled())
        .timeout_config(::aws_sdk_eks::config::timeout::TimeoutConfig::disabled())
        .identity_cache(::aws_sdk_eks::config::IdentityCache::no_cache())
        .stalled_stream_protection(
            ::aws_sdk_eks::config::StalledStreamProtectionConfig::disabled(),
        )
        .build();
    ::aws_sdk_eks::Client::from_conf(config)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The two sentences AWS Batch answers this refusal with, spelled out here rather than read
    /// off the implementation's own constant, so a sentence of the emulator's own invention
    /// cannot make this suite pass.
    const AWS_REFUSAL: &str = "EKS Access Entry desiredState cannot be DISABLED when cluster \
                               authentication mode is API. Clusters with API authentication mode \
                               require an Access Entry for Batch access.";

    /// The cluster Amazon EKS answers for, at one authentication mode.
    fn facts(authentication_mode: &str) -> EksClusterFacts {
        EksClusterFacts {
            name: "analytics".to_string(),
            version: "1.36".to_string(),
            authentication_mode: authentication_mode.to_string(),
        }
    }

    /// The configuration a create carries for that cluster, asking for `desired_state`.
    fn configuration(desired_state: Option<&str>) -> EksConfiguration {
        EksConfiguration {
            eks_cluster_arn: "arn:aws:eks:us-east-1:000000000000:cluster/analytics".to_string(),
            kubernetes_namespace: "batch-jobs".to_string(),
            access_entry: desired_state.map(|state| EksAccessEntry {
                desired_state: Some(state.to_string()),
                status: None,
            }),
        }
    }

    /// One compute environment on that cluster, asking for `desired_state`, on a cluster of
    /// `authentication_mode`.
    fn environment(
        name: &str,
        desired_state: Option<&str>,
        authentication_mode: &str,
    ) -> ComputeEnvironment {
        ComputeEnvironment {
            name: name.to_string(),
            arn: compute_environment_arn("us-east-1", name),
            ce_type: CE_TYPE_MANAGED.to_string(),
            state: STATE_ENABLED.to_string(),
            status: STATUS_VALID.to_string(),
            status_reason: None,
            status_due_at: None,
            capacity_ready_at: None,
            capacity_release_due_at: None,
            uuid: format!("{name}-id"),
            ecs_cluster_name: None,
            ecs_cluster_arn: None,
            unmanagedv_cpus: None,
            compute_resources: None,
            update_policy: None,
            service_role: None,
            eks_configuration: Some(configuration(desired_state)),
            eks_authentication_mode: Some(authentication_mode.to_string()),
            eks_access_entry_status: None,
            ecs_settings: None,
            context: None,
            tags: None,
            managed_instances: Vec::new(),
            managed_instances_requested: 0,
            refused_instance_launches: 0,
        }
    }

    /// RULE: an `accessEntry` that asks Batch to STOP managing the entry is refused on a cluster
    /// that authenticates only through access entries, with the two sentences AWS words that
    /// refusal with, and is accepted on every mode that also carries the `aws-auth` ConfigMap; no
    /// other `desiredState` is refused on any mode.
    #[test]
    fn a_disabled_access_entry_is_refused_only_where_the_configmap_is_absent() {
        // (case, the desiredState, the cluster's authenticationMode, refused)
        let rows: &[(&str, Option<&str>, &str, bool)] = &[
            ("disabled on an API cluster", Some(ACCESS_ENTRY_DISABLED), "API", true),
            (
                "disabled on an API_AND_CONFIG_MAP cluster",
                Some(ACCESS_ENTRY_DISABLED),
                "API_AND_CONFIG_MAP",
                false,
            ),
            (
                "disabled on a CONFIG_MAP cluster",
                Some(ACCESS_ENTRY_DISABLED),
                "CONFIG_MAP",
                false,
            ),
            ("enabled on an API cluster", Some(ACCESS_ENTRY_ENABLED), "API", false),
            (
                "inherited on an API cluster",
                Some(ACCESS_ENTRY_INHERIT_FROM_CLUSTER),
                "API",
                false,
            ),
            ("no accessEntry at all on an API cluster", None, "API", false),
            (
                "disabled on a cluster whose mode Amazon EKS stated nothing for",
                Some(ACCESS_ENTRY_DISABLED),
                "",
                false,
            ),
        ];

        for (case, desired_state, mode, refused) in rows {
            let facts = facts(mode);
            let detail = disabled_access_entry_detail(&configuration(*desired_state), &facts);
            assert_eq!(
                detail.is_some(),
                *refused,
                "case {case}: expected refused: {refused}, got {detail:?}"
            );
            if let Some(detail) = detail.as_deref() {
                assert_eq!(
                    detail, AWS_REFUSAL,
                    "case {case}: expected {AWS_REFUSAL:?}, got {detail:?}"
                );
            }
        }
    }

    /// RULE: the Batch-managed entry of a cluster is created only when every compute environment
    /// on it asks Batch to manage one and deleted only when every one of them asks Batch to
    /// stop, with a deferring environment — one that inherits from a cluster carrying the
    /// `aws-auth` ConfigMap — neither adding nor removing one.
    #[test]
    fn the_cluster_entry_follows_every_environment_that_targets_it() {
        let cluster = configuration(None).eks_cluster_arn;
        /// One row: the case, the environments on the cluster as `(desiredState, mode)` pairs,
        /// and what their votes add up to.
        struct Row {
            case: &'static str,
            environments: &'static [(Option<&'static str>, &'static str)],
            owed: Option<AccessEntryCall>,
        }
        let rows: &[Row] = &[
            Row {
                case: "one environment asking Batch to manage the entry",
                environments: &[(Some(ACCESS_ENTRY_ENABLED), "API_AND_CONFIG_MAP")],
                owed: Some(AccessEntryCall::Create),
            },
            Row {
                case: "one environment asking Batch to stop",
                environments: &[(Some(ACCESS_ENTRY_DISABLED), "API_AND_CONFIG_MAP")],
                owed: Some(AccessEntryCall::Delete),
            },
            Row {
                case: "two environments that both ask Batch to manage it",
                environments: &[
                    (Some(ACCESS_ENTRY_ENABLED), "API_AND_CONFIG_MAP"),
                    (Some(ACCESS_ENTRY_ENABLED), "API_AND_CONFIG_MAP"),
                ],
                owed: Some(AccessEntryCall::Create),
            },
            Row {
                case: "two environments that disagree",
                environments: &[
                    (Some(ACCESS_ENTRY_ENABLED), "API_AND_CONFIG_MAP"),
                    (Some(ACCESS_ENTRY_DISABLED), "API_AND_CONFIG_MAP"),
                ],
                owed: None,
            },
            Row {
                case: "an environment that inherits from an API cluster",
                environments: &[(Some(ACCESS_ENTRY_INHERIT_FROM_CLUSTER), "API")],
                owed: Some(AccessEntryCall::Create),
            },
            Row {
                case: "an environment that states nothing, on an API cluster",
                environments: &[(None, "API")],
                owed: Some(AccessEntryCall::Create),
            },
            Row {
                case: "an environment that inherits from a ConfigMap cluster",
                environments: &[(Some(ACCESS_ENTRY_INHERIT_FROM_CLUSTER), "CONFIG_MAP")],
                owed: None,
            },
            Row {
                case: "an enabled environment beside one that defers",
                environments: &[
                    (Some(ACCESS_ENTRY_ENABLED), "CONFIG_MAP"),
                    (None, "CONFIG_MAP"),
                ],
                owed: None,
            },
            Row {
                case: "no environment on the cluster at all",
                environments: &[],
                owed: None,
            },
        ];

        for row in rows {
            let mut state = ComAmazonawsBatchAwsbatchv20160810State::default();
            for (index, (desired_state, mode)) in row.environments.iter().enumerate() {
                let name = format!("ce-{index}");
                state
                    .compute_environments
                    .insert(name.clone(), environment(&name, *desired_state, mode));
            }
            let owed = state.owed_access_entry(&cluster);
            assert_eq!(
                owed, row.owed,
                "case {}: expected {:?}, got {owed:?}",
                row.case, row.owed
            );
        }
    }

    /// RULE: a read reports the observed state of the cluster's entry beside the recorded
    /// `desiredState` — `INACTIVE` while Amazon EKS holds none — and reports no access entry at
    /// all for an environment that recorded no `desiredState`.
    #[test]
    fn a_read_reports_the_observed_state_of_the_entry() {
        let mut enabled = environment("enabled", Some(ACCESS_ENTRY_ENABLED), "API_AND_CONFIG_MAP");
        let described = described_eks_configuration(&enabled).expect("an EKS environment");
        let entry = described.access_entry.expect("the recorded access entry");
        assert_eq!(
            entry.status.as_deref(),
            Some(ACCESS_ENTRY_INACTIVE),
            "case nothing settled yet: expected {ACCESS_ENTRY_INACTIVE}, got {:?}",
            entry.status
        );

        enabled.eks_access_entry_status = Some(ACCESS_ENTRY_ACTIVE.to_string());
        let described = described_eks_configuration(&enabled).expect("an EKS environment");
        let entry = described.access_entry.expect("the recorded access entry");
        assert_eq!(
            entry.status.as_deref(),
            Some(ACCESS_ENTRY_ACTIVE),
            "case the entry Amazon EKS answered for: expected {ACCESS_ENTRY_ACTIVE}, got {:?}",
            entry.status
        );
        assert_eq!(
            entry.desired_state.as_deref(),
            Some(ACCESS_ENTRY_ENABLED),
            "case the recorded desiredState: expected {ACCESS_ENTRY_ENABLED}, got {:?}",
            entry.desired_state
        );

        let stated_none = environment("inherits", None, "API_AND_CONFIG_MAP");
        let described = described_eks_configuration(&stated_none).expect("an EKS environment");
        let entry = described.access_entry.expect("the observed access entry");
        assert_eq!(
            (entry.desired_state.as_deref(), entry.status.as_deref()),
            (None, Some(ACCESS_ENTRY_INACTIVE)),
            "case no desiredState recorded: expected the observed status alone, got {entry:?}"
        );
    }

    /// RULE: the cluster an `eksClusterArn` names is the resource id of its ARN, and a value
    /// that is no ARN names the cluster itself.
    #[test]
    fn the_cluster_name_is_read_off_the_arn() {
        // (case, the value, the cluster it names)
        let rows: &[(&str, &str, &str)] = &[
            (
                "a cluster ARN",
                "arn:aws:eks:us-west-2:000000000000:cluster/analytics",
                "analytics",
            ),
            (
                "a cluster ARN in another partition",
                "arn:aws-us-gov:eks:us-gov-west-1:000000000000:cluster/gov",
                "gov",
            ),
            ("a plain name", "analytics", "analytics"),
            (
                "an ARN of another resource kind",
                "arn:aws:eks:us-west-2:000000000000:nodegroup/analytics/ng",
                "arn:aws:eks:us-west-2:000000000000:nodegroup/analytics/ng",
            ),
        ];

        for (case, value, expected) in rows {
            let named = eks_cluster_name(value);
            assert_eq!(
                named, *expected,
                "case {case}: expected {expected:?}, got {named:?}"
            );
        }
    }
}
