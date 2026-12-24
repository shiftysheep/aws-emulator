// SPDX-License-Identifier: CC0-1.0

//! The INFERENCE ROUTER slice of this service's state: the [`InferenceRouter`] record
//! `CreateInferenceRouter` writes and `DescribeInferenceRouter` replays, with the ARN kind,
//! the statuses, the clock span, the destination check and the lookups that belong to it.
//!
//! One submodule rather than more lines in [`crate::state`], because this is one resource
//! kind with its own key, quota, status span and lookups: a reader looking for how an
//! inference router is stored finds all of it here, and the parent module carries a single
//! map field for it.
//!
//! Keyed by `(Region, InferenceRouterName)`: `CreateInferenceRouter$InferenceRouterName` is
//! documented unique "within your account in the current Amazon Web Services Region", and the
//! ARN carries the Region beside the name, so the Region a caller created a router in is part
//! of its identity and a reader signing for another Region does not find it.
//!
//! A router is returned in a NON-TERMINAL status ("The router's status is Creating until it's
//! ready to use", `CreateInferenceRouter`), so its move to `InService` is owed by the clock:
//! the due instant is stored at create time and the readers only materialise what is already
//! due ([`InferenceRouter::settle_status`]), so a read never changes what a later caller sees
//! and the transient status is observable because the span is never zero.

use super::*;

use crate::ops::types::RoutingTarget;

/// How the data plane REACHES the destinations a router created here lists: this service's own
/// resources, so the reaching of them belongs to this service.
pub mod dispatch;
pub use dispatch::HostedDestinations;

/// The ARN resource kind an inference router carries, i.e. the `<kind>` in [`resource_arn`].
/// Fixed by `InferenceRouterArn`'s modelled pattern
/// (`^arn:aws[a-z-]*:sagemaker:[a-z0-9-]+:[0-9]{12}:inference-router/...`), and named once
/// here so the create mints and the readers match the same ARN.
pub const INFERENCE_ROUTER_KIND: &str = "inference-router";

/// The kind label the family's not-found sentence names an inference router by: the refusals
/// of a router the account does not hold in the Region signed for quote the
/// `InferenceRouterName` the request carried, which is the only member any operation of this
/// family addresses a router by, so every one of them words the same fact the same way. See
/// [`inference_router_not_found`].
pub const INFERENCE_ROUTER_KIND_LABEL: &str = "inference router";

/// See [`MODEL_QUOTA`]: the same bound on the inference-router store, which
/// `CreateInferenceRouter` answers `ResourceLimitExceeded` past.
pub const INFERENCE_ROUTER_QUOTA: usize = 1_000;

/// `InferenceRouterStatus`'s members this slice reaches: "The inference router is being
/// created", "The inference router's latest change has been applied, and the router is ready"
/// and the status a router being torn down carries (the modelled enum also declares `Updating`
/// and `Failed`, which the update of a router reaches). Named once here so no handler compares
/// a bare string literal.
pub const INFERENCE_ROUTER_STATUS_CREATING: &str = "Creating";
/// See [`INFERENCE_ROUTER_STATUS_CREATING`].
pub const INFERENCE_ROUTER_STATUS_IN_SERVICE: &str = "InService";
/// See [`INFERENCE_ROUTER_STATUS_CREATING`]: the status a router carries from
/// `DeleteInferenceRouter` until the removal that call started completes.
pub const INFERENCE_ROUTER_STATUS_DELETING: &str = "Deleting";
/// See [`INFERENCE_ROUTER_STATUS_CREATING`]: "the inference router is being updated", the
/// other status a change still in flight leaves a router in.
pub const INFERENCE_ROUTER_STATUS_UPDATING: &str = "Updating";

/// How long after a change to an inference router the clock owes that router's return to
/// `InService`.
///
/// "The router's status is Creating until it's ready to use" (`CreateInferenceRouter`) and "the
/// inference router is being updated" (`InferenceRouterStatus$Updating`), so a caller that
/// describes the router straight after creating or updating it still observes the transient
/// status, and one that waits observes `InService`. Real SageMaker AI takes its own time
/// ("Updates typically take effect within about 2 minutes", `UpdateInferenceRouter`); the span
/// here is compressed, never zero, and the due instant is STORED rather than slept on — see
/// [`InferenceRouter::settle_status`].
pub const INFERENCE_ROUTER_IN_SERVICE_AFTER: Duration = Duration::from_secs(3);

/// How long after `DeleteInferenceRouter` the clock owes the router's REMOVAL.
///
/// A router being deleted is one of the states the delete itself reports a conflict for ("If
/// the router is being created, updated, or deleted, you get a ConflictException"), so the
/// removal is asynchronous and `Deleting` is observable in between: the due instant is STORED
/// rather than slept on ([`InferenceRouter::is_released`]), and past it every lookup answers as
/// if the router were gone. Real SageMaker AI takes its own time; the span here is compressed
/// and never zero, so a caller reading straight after the delete still observes the status.
pub const INFERENCE_ROUTER_REMOVED_AFTER: Duration = Duration::from_secs(3);

/// Why a create presenting a `ClientToken` already spent on a DIFFERENT request is refused.
///
/// "If you reuse a client token, use the same request parameters. Otherwise, the request
/// fails" (`CreateInferenceRouter$ClientToken`), so a retry that changed what it asks for is
/// not the original call and is answered with the operation's modelled `ConflictException`
/// rather than with the ARN of a router it did not describe. The sentence is this service's
/// recorded idempotency-reuse template, naming the entity and the identity of the record the
/// token was spent on.
pub fn inference_router_client_token_reused(name: &str) -> String {
    format!(
        "Specified idempotent client token in Inference router with Name:{name} was used with \
         different request parameters within the idempotency window."
    )
}

/// Why a reader could not resolve an inference router.
///
/// The recorded sentence this family states a router the account does not hold in the Region
/// signed for with: the kind, the name and the fact that no such router exists. The identifier
/// it names is the caller's OWN — `InferenceRouterName` is the only member any operation of
/// this family addresses a router by, so the name the request carried is what the sentence
/// names, never an ARN the handler resolved from it.
pub fn inference_router_not_found(name: &str) -> String {
    format!("No {INFERENCE_ROUTER_KIND_LABEL} named {name} exists.")
}

/// Why a create of an inference router name the account already holds in the Region signed for
/// is refused.
///
/// The recorded sentence for that error class, worded on the same rule as
/// [`inference_router_not_found`]: the kind, then the name the request carried — "The name must
/// be unique within your account in the current Amazon Web Services Region"
/// (`CreateInferenceRouter$InferenceRouterName`), so the name is what the sentence names,
/// never an ARN the handler resolved from it.
pub fn inference_router_already_exists(name: &str) -> String {
    format!("An {INFERENCE_ROUTER_KIND_LABEL} named {name} already exists.")
}

/// Why a delete of an inference router whose latest change is still in flight is refused:
/// "If the router is being created, updated, or deleted, you get a ConflictException"
/// (`DeleteInferenceRouter`). Names the router the request addressed and the status that stands
/// in the way, the way this crate's other in-flight refusals word the same fact.
pub fn inference_router_not_deletable(name: &str, status: &str) -> String {
    format!(
        "Cannot delete {INFERENCE_ROUTER_KIND_LABEL} {name} while its status is {status}. Wait \
         until its latest change has been applied and retry."
    )
}

/// Why an update of an inference router whose latest change is still in flight is refused: "If
/// the router is being created, updated, or deleted, or another request changes it at the same
/// time, you get a ConflictException" (`UpdateInferenceRouter`). Worded on the same rule as
/// [`inference_router_not_deletable`] — the router the request addressed and the status that
/// stands in the way — so the two in-flight refusals of this family cannot drift apart.
pub fn inference_router_not_updatable(name: &str, status: &str) -> String {
    format!(
        "Cannot update {INFERENCE_ROUTER_KIND_LABEL} {name} while its status is {status}. Wait \
         until its latest change has been applied and retry."
    )
}

/// Why a routing target naming the same destination twice is refused: "Each destination can
/// appear only once in a routing target" (`RoutingTarget$Destinations`).
///
/// The recorded sentence for that rule, which names the routing target and the destination it
/// repeats, both taken from the request.
pub fn duplicate_destination(target: &str, destination: &str) -> String {
    format!(
        "Routing target {target} lists the destination {destination} more than once. Each \
         destination may appear at most once within a routing target."
    )
}

/// Why a request carrying two routing targets of one name is refused: "The name must be
/// unique within the router" (`RoutingTarget$Name`). Worded on the recorded sentence
/// [`duplicate_destination`] states for the sibling rule of the same member's list.
pub fn duplicate_routing_target(target: &str) -> String {
    format!(
        "Inference router lists the routing target {target} more than once. Each routing \
         target name may appear at most once within an inference router."
    )
}

/// Why a destination of the wrong INFERENCE MODE is refused: "In an asynchronous routing
/// target, every destination must be an asynchronous inference endpoint. In a real-time
/// routing target, no destination can be one" (`RoutingTarget$Destinations`).
///
/// `asynchronous` is whether the routing target carries
/// `RoutingTarget$AsyncInferenceConfig`, which is what makes it asynchronous ("Specify this
/// setting to make the routing target asynchronous. If you omit it, the routing target serves
/// real-time requests").
pub fn destination_wrong_mode(target: &str, destination: &str, asynchronous: bool) -> String {
    if asynchronous {
        format!(
            "Routing target {target} is asynchronous, and its destination {destination} is not \
             an asynchronous inference endpoint. In an asynchronous routing target, every \
             destination must be an asynchronous inference endpoint."
        )
    } else {
        format!(
            "Routing target {target} is real-time, and its destination {destination} is an \
             asynchronous inference endpoint. In a real-time routing target, no destination \
             can be one."
        )
    }
}

/// `RoutingStatus`'s three members, named once here so no handler compares a bare string
/// literal: whether the router can send a destination requests.
///
/// "The destination is serving, and the inference router can send it requests."
pub const ROUTING_STATUS_ROUTABLE: &str = "Routable";
/// "The destination can't serve requests now, or it doesn't exist in your account."
pub const ROUTING_STATUS_UNROUTABLE: &str = "Unroutable";
/// "SageMaker AI couldn't check the destination. The destination might be serving."
pub const ROUTING_STATUS_UNKNOWN: &str = "Unknown";

/// What this store knows about one DESTINATION of a routing target: whether the resource it
/// names can be checked here at all, and — where it can — whether it exists and what
/// inference mode it serves.
///
/// SageMaker AI "accepts an endpoint that it can't check, for example one that doesn't exist"
/// (`CreateInferenceRouter`), so this is the distinction both the create's mode check and the
/// describe's `RoutingStatus` rest on, resolved in ONE place rather than twice.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DestinationCheck {
    /// The destination names no resource this emulator holds the control plane for — another
    /// account, another Region, or an identifier that is no SageMaker resource ARN at all —
    /// so nothing here can say whether it serves.
    Unchecked,
    /// The account holds no endpoint or inference component in this Region under the name the
    /// destination ARN carries.
    Missing,
    /// The destination resolves to a resource of this account in this Region.
    Resolved {
        /// Whether the destination is serving requests right now: an endpoint that is
        /// `InService`, or one whose next deployment is still rolling out while the fleet
        /// that is serving keeps serving.
        serving: bool,
        /// Whether the destination serves ASYNCHRONOUS inference, i.e. the endpoint behind it
        /// was created from a configuration carrying `AsyncInferenceConfig`.
        asynchronous: bool,
    },
}

impl DestinationCheck {
    /// The `RoutingStatus` this check reports for the destination, as the modelled enum
    /// documents its three members.
    pub fn routing_status(self) -> &'static str {
        match self {
            DestinationCheck::Unchecked => ROUTING_STATUS_UNKNOWN,
            DestinationCheck::Missing => ROUTING_STATUS_UNROUTABLE,
            DestinationCheck::Resolved { serving: true, .. } => ROUTING_STATUS_ROUTABLE,
            DestinationCheck::Resolved { serving: false, .. } => ROUTING_STATUS_UNROUTABLE,
        }
    }
}

/// An inference router created by `CreateInferenceRouter`, as `DescribeInferenceRouter`
/// replays it.
///
/// Holds exactly what the create carried plus what the service assigns: the ARN it minted, the
/// status it is in and the two instants it reports. The destinations are stored WITHOUT the
/// `RoutingStatus` a request may have carried, because that member is the service's reading of
/// a destination rather than the caller's: the readers resolve it against the store each time
/// they report one ([`DestinationCheck`]), so a destination that stops serving stops being
/// reported as routable.
///
/// `in_service_at` is the instant the clock owes the return to `InService` of the router's
/// latest change — the create's `Creating` or an update's `Updating`; it is stored, never slept
/// on, and materialised by whichever reporting call first runs at or after it.
#[derive(Debug, Clone)]
pub struct InferenceRouter {
    pub name: String,
    pub arn: String,
    pub routing_targets: Vec<RoutingTarget>,
    pub tags: Vec<Tag>,
    /// The `ClientToken` the create presented, or `None` when it presented none: what makes a
    /// retry of that one call answer the ARN it already minted instead of a second router
    /// (`CreateInferenceRouter$ClientToken` is modelled `@idempotencyToken`).
    pub client_token: Option<String>,
    pub status: String,
    pub status_reason: Option<String>,
    pub creation_time: SystemTime,
    pub last_modified_time: SystemTime,
    pub in_service_at: SystemTime,
    /// When the removal `DeleteInferenceRouter` started completes, or `None` while nothing has
    /// asked for one. Stored, never slept on: past that instant the router is gone whether or
    /// not the record has been dropped yet ([`Self::is_released`]).
    pub release_due_at: Option<SystemTime>,
}

impl InferenceRouter {
    /// Materialise the transition the clock already owes a router whose latest change is still
    /// in flight — `Creating` or `Updating` -> `InService` — the way
    /// [`crate::state::Endpoint::settle_status`] does for an endpoint: it was due at
    /// `in_service_at` whether or not anybody called, and `last_modified_time` moves to that
    /// instant rather than to "now", so the value is stable across later reads.
    ///
    /// Both in-flight statuses settle here because both are one fact — a change that has been
    /// asked for and not yet applied — and the status a router reaches when it is applied is
    /// `InService` either way ("The inference router's latest change has been applied, and the
    /// router is ready", `InferenceRouterStatus$InService`).
    ///
    /// Answers whether the transition happened on this call, so the caller can record it.
    pub fn settle_status(&mut self, now: SystemTime) -> bool {
        if self.is_changing() && now >= self.in_service_at {
            self.status = INFERENCE_ROUTER_STATUS_IN_SERVICE.to_string();
            self.last_modified_time = self.in_service_at;
            return true;
        }
        false
    }

    /// Park the router in `Updating` around the routing targets `targets` and store the instant
    /// the clock owes its return to `InService` ([`INFERENCE_ROUTER_IN_SERVICE_AFTER`] later).
    ///
    /// "The routing targets that you specify replace all of the router's existing routing
    /// targets" (`UpdateInferenceRouter`), so the stored list is REPLACED rather than merged
    /// into, and "the update is applied in full or not at all", so the whole replacement is one
    /// write. `LastModifiedTime` moves to the instant the change was asked for, the way
    /// [`Self::begin_deletion`] does, and the due instant is stored rather than slept on, so a
    /// caller reading straight after the update still observes `Updating`.
    pub fn begin_update(&mut self, targets: Vec<RoutingTarget>, now: SystemTime) {
        self.routing_targets = targets;
        self.status = INFERENCE_ROUTER_STATUS_UPDATING.to_string();
        self.status_reason = None;
        self.last_modified_time = now;
        self.in_service_at = now + INFERENCE_ROUTER_IN_SERVICE_AFTER;
    }

    /// Whether a removal has been asked for, i.e. the router is on its way out.
    pub fn is_deleting(&self) -> bool {
        self.release_due_at.is_some()
    }

    /// Whether the router's latest change is still IN FLIGHT, i.e. it is being created or
    /// updated: "If the router is being created, updated, or deleted, you get a
    /// ConflictException" (`DeleteInferenceRouter`), of which the deletion itself is
    /// [`Self::is_deleting`]. A router in a terminal status — ready, or one whose change
    /// failed — has no change in flight.
    pub fn is_changing(&self) -> bool {
        self.status == INFERENCE_ROUTER_STATUS_CREATING
            || self.status == INFERENCE_ROUTER_STATUS_UPDATING
    }

    /// Whether the removal a delete started has completed, i.e. the router is gone.
    ///
    /// Past the stored instant the router no longer exists whether or not anybody called, so
    /// every lookup treats such a record as absent
    /// ([`ComAmazonawsSagemakerSagemakerState::release_due_inference_routers`]) and the reader
    /// that arrives before it still observes `Deleting`.
    pub fn is_released(&self, now: SystemTime) -> bool {
        self.release_due_at.is_some_and(|due| now >= due)
    }

    /// Park the router in `Deleting` and store the instant the clock owes its removal
    /// ([`INFERENCE_ROUTER_REMOVED_AFTER`] later), the way the other asynchronous deletes of
    /// this crate do: the record is kept until then, so the status this call leaves behind is
    /// observable, and `LastModifiedTime` moves to the instant the change was asked for.
    pub fn begin_deletion(&mut self, now: SystemTime) {
        self.status = INFERENCE_ROUTER_STATUS_DELETING.to_string();
        self.status_reason = None;
        self.last_modified_time = now;
        self.release_due_at = Some(now + INFERENCE_ROUTER_REMOVED_AFTER);
    }
}

/// Whether a routing target serves ASYNCHRONOUS inference: it does exactly when it carries
/// `RoutingTarget$AsyncInferenceConfig` ("Specify this setting to make the routing target
/// asynchronous. If you omit it, the routing target serves real-time requests").
pub fn routing_target_is_asynchronous(target: &RoutingTarget) -> bool {
    target.async_inference_config.is_some()
}

/// `InferenceRouterRoutingPreference`'s two members, named once here so no handler compares a
/// bare string literal: "how the inference router chooses among the routing target's
/// destinations".
///
/// "The default is `LocalRegionFirst`" (`RoutingTarget$RoutingPreference`), so that is what a
/// target naming no preference is stored with — resolved ONCE, where the record is written,
/// rather than left to each reader to decide again.
pub const ROUTING_PREFERENCE_LOCAL_REGION_FIRST: &str = "LocalRegionFirst";
/// See [`ROUTING_PREFERENCE_LOCAL_REGION_FIRST`]: the preference that "is supported only for
/// asynchronous routing targets".
pub const ROUTING_PREFERENCE_INSTANCE_POOL_ORDER: &str = "InstancePoolOrder";

/// Why a REAL-TIME routing target naming [`ROUTING_PREFERENCE_INSTANCE_POOL_ORDER`] is
/// refused: that preference "is supported only for asynchronous routing targets"
/// (`RoutingTarget$RoutingPreference`).
pub fn routing_preference_needs_async(target: &str) -> String {
    format!(
        "Routing target {target} is real-time, so it cannot use the routing preference \
         {ROUTING_PREFERENCE_INSTANCE_POOL_ORDER}. That routing preference is supported only \
         for asynchronous routing targets."
    )
}

/// Why the `RoutingTargets` a request carries are ones this service will not accept, or `None`
/// when every rule the list itself has to satisfy holds.
///
/// What the REQUEST says about itself, judged before any store is reached: a routing target is
/// "a model that callers name when they invoke the router", so its name "must be unique within
/// the router" (`RoutingTarget$Name`) and "each destination can appear only once in a routing
/// target" (`RoutingTarget$Destinations`); and `InstancePoolOrder` "is supported only for
/// asynchronous routing targets" (`RoutingTarget$RoutingPreference`), what makes a target
/// asynchronous being the `AsyncInferenceConfig` it carries. None of the three is expressible in
/// the model, so the boundary validator passes such a request and the handlers refuse it here.
///
/// Stated once for every operation that takes a `RoutingTargetList` — the create that mints a
/// router and the update that replaces its targets — so the two cannot word, or weigh, the same
/// rules differently. The targets are walked in the order the request carries them and the first
/// offending one decides the sentence, so the refusal names the same target whichever others the
/// request also carries.
pub fn routing_targets_refusal(targets: &[RoutingTarget]) -> Option<String> {
    let mut named_targets: ::std::collections::BTreeSet<&str> = ::std::collections::BTreeSet::new();
    for target in targets {
        if !named_targets.insert(target.name.as_str()) {
            return Some(duplicate_routing_target(&target.name));
        }
        if target.routing_preference.as_deref() == Some(ROUTING_PREFERENCE_INSTANCE_POOL_ORDER)
            && !routing_target_is_asynchronous(target)
        {
            return Some(routing_preference_needs_async(&target.name));
        }
        let mut destinations: ::std::collections::BTreeSet<&str> =
            ::std::collections::BTreeSet::new();
        for destination in &target.destinations {
            if !destinations.insert(destination.resource_arn.as_str()) {
                return Some(duplicate_destination(&target.name, &destination.resource_arn));
            }
        }
    }
    None
}

/// What this store ANSWERS about the destinations of `targets`: why one of them is of the wrong
/// inference mode for the target listing it (`None` when none is), the ARNs of the endpoints
/// whose clock-owed deployment was materialised while they were read, and whether each
/// destination can take a request right now.
///
/// "In an asynchronous routing target, every destination must be an asynchronous inference
/// endpoint. In a real-time routing target, no destination can be one"
/// (`RoutingTarget$Destinations`), and a destination SageMaker AI cannot check is ACCEPTED
/// ("SageMaker AI accepts an endpoint that it can't check, for example one that doesn't exist",
/// `CreateInferenceRouter`) — so only a destination that RESOLVES here is weighed. The same
/// reading answers the readiness the data-plane registration needs
/// ([`register_with_data_plane`]), so the control plane and the data plane agree about one
/// destination.
///
/// Stated once for every operation that configures a router's targets, for the reason
/// [`routing_targets_refusal`] records.
pub fn destination_modes(
    store: &mut ComAmazonawsSagemakerSagemakerState,
    now: SystemTime,
    region: &str,
    targets: &[RoutingTarget],
) -> (Option<String>, Vec<String>, BTreeMap<String, bool>) {
    let mut wrong_mode: Option<String> = None;
    let mut settled_endpoints: Vec<String> = Vec::new();
    let mut ready: BTreeMap<String, bool> = BTreeMap::new();
    'targets: for target in targets {
        let asynchronous = routing_target_is_asynchronous(target);
        for destination in &target.destinations {
            let (check, settled) = store.destination_check(now, region, &destination.resource_arn);
            settled_endpoints.extend(settled);
            ready.insert(
                destination.resource_arn.clone(),
                check.routing_status() == ROUTING_STATUS_ROUTABLE,
            );
            if let DestinationCheck::Resolved {
                asynchronous: serves_asynchronously,
                ..
            } = check
            {
                if serves_asynchronously != asynchronous {
                    wrong_mode = Some(destination_wrong_mode(
                        &target.name,
                        &destination.resource_arn,
                        asynchronous,
                    ));
                    break 'targets;
                }
            }
        }
    }
    (wrong_mode, settled_endpoints, ready)
}

/// The routing targets a create or an update STORES for what the request carried: the targets
/// as sent, with every destination's `RoutingStatus` cleared and the routing preference
/// resolved to the documented default where the request named none.
///
/// `RoutingStatus` is the service's reading of a destination rather than something the caller
/// configures, so it is resolved against the store each time a destination is reported
/// ([`ComAmazonawsSagemakerSagemakerState::destination_check`]) instead of being replayed from
/// a request. Stated once here so the create and the update of a router store the same shape.
pub fn stored_routing_targets(targets: &[RoutingTarget]) -> Vec<RoutingTarget> {
    targets
        .iter()
        .map(|target| RoutingTarget {
            name: target.name.clone(),
            destinations: target
                .destinations
                .iter()
                .map(|destination| crate::ops::types::Destination {
                    resource_arn: destination.resource_arn.clone(),
                    routing_status: None,
                })
                .collect(),
            async_inference_config: target.async_inference_config.clone(),
            routing_preference: Some(
                target
                    .routing_preference
                    .clone()
                    .unwrap_or_else(|| ROUTING_PREFERENCE_LOCAL_REGION_FIRST.to_string()),
            ),
        })
        .collect()
}

impl ComAmazonawsSagemakerSagemakerState {
    /// Whether another inference router fits, i.e. the store is below
    /// [`INFERENCE_ROUTER_QUOTA`].
    pub fn inference_routers_below_quota(&self) -> bool {
        self.inference_routers.len() < INFERENCE_ROUTER_QUOTA
    }

    /// Drop every inference router whose removal the clock has completed, and answer the ARNs
    /// dropped so the caller can record each removal.
    ///
    /// The one write a reporting operation may make about a delete: each removal was due at its
    /// stored instant whether or not anybody called, so materialising it leaves what a later
    /// caller sees unchanged. Every handler of this family runs it before it resolves a name, so
    /// a router whose removal is over is found by none of them — and the name and the quota slot
    /// it held are free again.
    pub fn release_due_inference_routers(&mut self, now: SystemTime) -> Vec<String> {
        let released: Vec<(String, String)> = self
            .inference_routers
            .iter()
            .filter(|(_, router)| router.is_released(now))
            .map(|(key, _)| key.clone())
            .collect();
        released
            .into_iter()
            .filter_map(|key| self.inference_routers.remove(&key))
            .map(|router| router.arn)
            .collect()
    }

    /// The router a retry of `CreateInferenceRouter` presenting `client_token` already created
    /// in `region`, or `None` when the token is new there.
    ///
    /// An idempotency token identifies one CALL of the operation, so the record it created is
    /// what a request presenting it again answers with — rather than a second router, or a
    /// refusal of a name the same caller already took.
    pub fn inference_router_by_client_token(
        &self,
        region: &str,
        client_token: &str,
    ) -> Option<&InferenceRouter> {
        self.inference_routers
            .iter()
            .find(|((router_region, _), router)| {
                router_region == region && router.client_token.as_deref() == Some(client_token)
            })
            .map(|(_, router)| router)
    }

    /// What this store knows about the destination `destination_arn` names for a router in
    /// `region`, materialising any clock-owed transition of the endpoint behind it and
    /// answering that endpoint's ARN when one was materialised, so the caller can record the
    /// state change.
    ///
    /// A destination is one SageMaker AI can check only where this emulator holds that
    /// Region's control plane: a `DestinationResourceArn` naming another account, another
    /// Region or anything that is no SageMaker resource ARN is [`DestinationCheck::Unchecked`]
    /// — "SageMaker AI couldn't check the destination" — and is accepted unchecked, the way
    /// the real service accepts "an endpoint that it can't check". An inference component is
    /// served by the endpoint hosting it, so a component destination reports that endpoint's
    /// mode and whether it is serving.
    pub fn destination_check(
        &mut self,
        now: SystemTime,
        region: &str,
        destination_arn: &str,
    ) -> (DestinationCheck, Option<String>) {
        let Some(resource) = arn_resource(destination_arn, region) else {
            return (DestinationCheck::Unchecked, None);
        };
        // The two resource kinds a `DestinationResourceArn` may name
        // (`…:(endpoint|inference-component)/<name>`); anything else names no destination this
        // service serves, so nothing here can check it.
        let endpoint_name = match resource.split_once('/') {
            Some(("endpoint", name)) => name.to_string(),
            Some(("inference-component", name)) => {
                let Some(component) = self
                    .inference_components
                    .get(name)
                    .filter(|component| component.arn == destination_arn)
                else {
                    return (DestinationCheck::Missing, None);
                };
                component.endpoint_name.clone()
            }
            _ => return (DestinationCheck::Unchecked, None),
        };
        let Some(endpoint) = self.endpoints.get_mut(&endpoint_name) else {
            return (DestinationCheck::Missing, None);
        };
        // The only write resolving a destination makes: the deployment the clock already owed
        // that endpoint. It was due at the stored instant whether or not anybody asked about
        // the router, so what a later caller sees is unchanged.
        let settled = endpoint
            .settle_status(now)
            .then(|| endpoint.arn.clone());
        let check = DestinationCheck::Resolved {
            // An endpoint part-way through a deployment keeps serving on the fleet that is
            // already up (`Endpoint::settle_update`), so both statuses are serving ones.
            serving: endpoint.status == STATUS_IN_SERVICE || endpoint.status == STATUS_UPDATING,
            asynchronous: endpoint.async_inference_config.is_some(),
        };
        (check, settled)
    }
}

/// Register `router` and its routing targets with the inference router's DATA PLANE, so the
/// router this control plane created is one that plane really holds.
///
/// `SageMakerInferenceRouterRuntime` serves `InvokeInferenceRouter` and
/// `InvokeInferenceRouterAsync` out of its own registry, and its model binds no operation that
/// writes one — the registry is written through that service's registration seam instead. The
/// router's control plane is what creates a router, so this is the call that makes the created
/// resource routable: without it a caller that creates a router and invokes it is told by the
/// data plane that no such router exists.
///
/// `ready` says, per destination ARN, whether that destination can take a request right now —
/// resolved by [`ComAmazonawsSagemakerSagemakerState::destination_check`] against this
/// account's own state, so a destination nothing here holds or nothing here can check is not
/// registered as one that serves. What a destination ANSWERS is the destination's own, and is
/// not registered here either: the data plane is handed what REACHES the destination
/// ([`dispatch::HostedDestinations`]) and an invocation is answered by the model deployed behind
/// it, read at invocation time out of this service's own store — never by a body this
/// registration invented for it.
///
/// Both stores live on the SAME shared engine and are reached by the same downcast of it, so a
/// caller that reached this service's own state ([`crate::state::service_state`], which every
/// handler does before anything else and refuses with [`NO_STATE`] without) is on an engine
/// that carries the data plane's store too: there is no reachable case in which this registers
/// nothing, which is why it answers nothing.
///
/// REGISTERED BY THE CREATE, not by the transition the clock owes the router. The router's
/// STATUS lives in the control plane, which is what reports it and what a caller polls; the data
/// plane's registry holds the routing configuration and no status, and its invocations model no
/// "the router is not ready yet" failure at all (`ModelNotReadyException` is a DESTINATION that
/// "isn't ready to serve the model"). Registering the configuration when the router is created
/// is therefore what this seam can say truthfully; withholding it until the transition falls due
/// would leave the router unroutable until something happened to read it, and representing
/// `Creating` down there would mean choosing an error class the data plane's model does not
/// declare for it.
///
/// ONE REGION PER NAME, because that is what the data plane can address. Its route is
/// `/inference-routers/{InferenceRouterName}/invocations`, so the name is the whole identifier
/// an invocation carries and its registry is keyed by that name, recording the router's Region
/// on the registration that created the entry. This control plane keys routers by `(Region,
/// InferenceRouterName)`, so the same name can name two routers here. Such a second router is
/// left UNREGISTERED rather than merged into the entry of the Region that holds the name: a
/// merge would let an invocation of one Region's router reach a destination of the other's,
/// which is worse than a router whose data plane does not answer. Its control-plane record is
/// untouched, and `DescribeInferenceRouter` reports it like any other.
pub fn register_with_data_plane<Eng: Send + Sync + 'static>(
    engine: &Eng,
    region: &str,
    router: &InferenceRouter,
    ready: &BTreeMap<String, bool>,
) {
    use ::service_com_amazonaws_sagemakerinferencerouterruntime_sagemakerinferencerouterruntime::state as router_runtime;

    let Some(registry) = router_runtime::service_state(engine) else {
        return;
    };
    let mut held = registry.lock();
    if held
        .router(&router.name)
        .is_some_and(|registered| registered.region != region)
    {
        return;
    }
    // What the data plane cannot write itself: how a destination of this router is REACHED. The
    // resources a destination names are this service's own, so the reaching of them is handed
    // over here, and an invocation is answered by the model deployed behind the destination
    // rather than by what this registration alone could say about it
    // ([`dispatch::HostedDestinations`]).
    held.serve_destinations_with(::std::sync::Arc::new(HostedDestinations));
    held.put_router(region, &router.name);
    for target in &router.routing_targets {
        let destinations = target
            .destinations
            .iter()
            .map(|destination| {
                let mut registered =
                    router_runtime::Destination::new(destination.resource_arn.clone());
                if !ready
                    .get(&destination.resource_arn)
                    .copied()
                    .unwrap_or(false)
                {
                    registered = registered.not_ready();
                }
                registered
            })
            .collect();
        let mut registered = router_runtime::RoutingTarget::new(target.name.clone(), destinations);
        // The asynchronous settings the data plane needs to report an accepted submission:
        // where the inference response and a failure object are written, and how long a
        // destination may leave a request unstarted. Taken from the target the create carried,
        // so the paths a submission reports are the ones the router was configured with.
        if let Some(async_config) = target.async_inference_config.as_ref() {
            registered = registered.writing_to(
                async_config.output_config.s3_output_path.clone(),
                Some(async_config.output_config.s3_failure_path.clone()),
            );
            if let Some(seconds) = async_config
                .client_config
                .as_ref()
                .and_then(|client| client.max_time_in_backlog_seconds)
            {
                registered = registered.with_max_time_in_backlog_seconds(seconds);
            }
        }
        held.put_routing_target(&router.name, registered);
    }
    // The registration is the router's WHOLE routing configuration, not an addition to it: an
    // update "replace[s] all of the router's existing routing targets"
    // (`UpdateInferenceRouter`), so a target the router no longer lists is withdrawn here rather
    // than left behind for an invocation to name. A target the router still lists is left as it
    // was just written, keeping its selection cursor.
    let dropped: Vec<String> = held
        .router(&router.name)
        .map(|registered| {
            registered
                .routing_targets
                .keys()
                .filter(|name| {
                    !router
                        .routing_targets
                        .iter()
                        .any(|target| &&target.name == name)
                })
                .cloned()
                .collect()
        })
        .unwrap_or_default();
    for target_name in dropped {
        held.forget_routing_target(&router.name, &target_name);
    }
}

/// Withdraw the router named `name` from the inference router's DATA PLANE, so a router this
/// control plane is tearing down is one that plane no longer routes to.
///
/// The other half of [`register_with_data_plane`]: that registry is written through this seam
/// alone (its service's model binds no operation that creates or removes a router), so a delete
/// that only dropped the control-plane record would leave the data plane answering invocations
/// for a router the control plane no longer reports. Called when `DeleteInferenceRouter` starts
/// the removal — the router is on its way out from that call, and the control plane keeps
/// reporting its `Deleting` status until the removal falls due.
///
/// ONE REGION PER NAME, for the reason [`register_with_data_plane`] records: the data plane
/// keys its registry by the bare name and remembers the Region the registration came from, so a
/// delete in another Region withdraws nothing — the entry belongs to the Region that holds the
/// name there.
pub fn deregister_from_data_plane<Eng: Send + Sync + 'static>(
    engine: &Eng,
    region: &str,
    name: &str,
) {
    use ::service_com_amazonaws_sagemakerinferencerouterruntime_sagemakerinferencerouterruntime::state as router_runtime;

    let Some(registry) = router_runtime::service_state(engine) else {
        return;
    };
    let mut held = registry.lock();
    if held
        .router(name)
        .is_some_and(|registered| registered.region != region)
    {
        return;
    }
    held.forget_router(name);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A router created at `created_at`, as `CreateInferenceRouter` writes one.
    fn router(created_at: SystemTime) -> InferenceRouter {
        InferenceRouter {
            name: "router".to_string(),
            arn: resource_arn("us-east-1", INFERENCE_ROUTER_KIND, "router"),
            routing_targets: Vec::new(),
            tags: Vec::new(),
            client_token: None,
            status: INFERENCE_ROUTER_STATUS_CREATING.to_string(),
            status_reason: None,
            creation_time: created_at,
            last_modified_time: created_at,
            in_service_at: created_at + INFERENCE_ROUTER_IN_SERVICE_AFTER,
            release_due_at: None,
        }
    }

    /// The transition is owed by the CLOCK: it is not materialised before it falls due, it is
    /// materialised at or after the due instant, and a second settle at any later instant
    /// changes nothing — so a reader never moves a router a caller would not already have
    /// seen moved.
    #[test]
    fn the_in_service_transition_is_materialised_only_once_it_is_due() {
        let created_at = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        let before_due = [
            Duration::ZERO,
            Duration::from_millis(1),
            INFERENCE_ROUTER_IN_SERVICE_AFTER - Duration::from_millis(1),
        ];
        for early in before_due {
            let mut subject = router(created_at);
            let settled = subject.settle_status(created_at + early);
            assert!(
                !settled && subject.status == INFERENCE_ROUTER_STATUS_CREATING,
                "case {early:?} before the due instant: the router must still report \
                 {INFERENCE_ROUTER_STATUS_CREATING}, got {:?}",
                subject.status
            );
        }
        for late in [
            INFERENCE_ROUTER_IN_SERVICE_AFTER,
            INFERENCE_ROUTER_IN_SERVICE_AFTER + Duration::from_secs(60),
        ] {
            let mut subject = router(created_at);
            let settled = subject.settle_status(created_at + late);
            assert!(
                settled && subject.status == INFERENCE_ROUTER_STATUS_IN_SERVICE,
                "case {late:?} past the due instant: the router must report \
                 {INFERENCE_ROUTER_STATUS_IN_SERVICE}, got {:?}",
                subject.status
            );
            assert_eq!(
                subject.last_modified_time,
                created_at + INFERENCE_ROUTER_IN_SERVICE_AFTER,
                "case {late:?}: LastModifiedTime must be the instant the transition was due, \
                 not the instant it was observed"
            );
            assert!(
                !subject.settle_status(created_at + late + Duration::from_secs(1)),
                "case {late:?}: a second settle must report no transition"
            );
        }
    }

    /// The `RoutingStatus` each reading of a destination reports, as the modelled enum
    /// documents its members.
    #[test]
    fn a_destination_check_reports_the_modelled_routing_status() {
        let cases = [
            (DestinationCheck::Unchecked, ROUTING_STATUS_UNKNOWN),
            (DestinationCheck::Missing, ROUTING_STATUS_UNROUTABLE),
            (
                DestinationCheck::Resolved {
                    serving: true,
                    asynchronous: false,
                },
                ROUTING_STATUS_ROUTABLE,
            ),
            (
                DestinationCheck::Resolved {
                    serving: true,
                    asynchronous: true,
                },
                ROUTING_STATUS_ROUTABLE,
            ),
            (
                DestinationCheck::Resolved {
                    serving: false,
                    asynchronous: false,
                },
                ROUTING_STATUS_UNROUTABLE,
            ),
        ];
        for (check, expected) in cases {
            assert_eq!(
                check.routing_status(),
                expected,
                "case {check:?}: expected {expected}, got {:?}",
                check.routing_status()
            );
        }
    }

    /// RULE: a delete parks the router in `Deleting` and the REMOVAL it starts is owed by the
    /// clock, so the record is held until the due instant and is gone from the store at or
    /// after it, whichever call runs then.
    ///
    /// The rows differ along the instant the store is next touched, relative to the due one.
    #[test]
    fn a_deleted_router_is_released_from_the_store_only_once_its_removal_is_due() {
        let created_at = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        let deleted_at = created_at + INFERENCE_ROUTER_IN_SERVICE_AFTER;
        let cases = [
            (Duration::ZERO, false),
            (Duration::from_millis(1), false),
            (INFERENCE_ROUTER_REMOVED_AFTER - Duration::from_millis(1), false),
            (INFERENCE_ROUTER_REMOVED_AFTER, true),
            (INFERENCE_ROUTER_REMOVED_AFTER + Duration::from_secs(600), true),
        ];
        for (elapsed, released) in cases {
            let mut store = ComAmazonawsSagemakerSagemakerState::default();
            let mut subject = router(created_at);
            subject.settle_status(deleted_at);
            subject.begin_deletion(deleted_at);
            assert_eq!(
                (subject.status.as_str(), subject.is_deleting()),
                (INFERENCE_ROUTER_STATUS_DELETING, true),
                "case {elapsed:?}: the delete must park the router in \
                 {INFERENCE_ROUTER_STATUS_DELETING}, got {:?}",
                subject.status
            );
            assert!(
                !subject.is_changing(),
                "case {elapsed:?}: a router being deleted has no create or update in flight"
            );
            let arn = subject.arn.clone();
            let key = ("us-east-1".to_string(), subject.name.clone());
            store.inference_routers.insert(key.clone(), subject);

            let now = deleted_at + elapsed;
            let dropped = store.release_due_inference_routers(now);
            assert_eq!(
                store.inference_routers.contains_key(&key),
                !released,
                "case {elapsed:?} after the delete: the record must {} be held, store holds {:?}",
                if released { "no longer" } else { "still" },
                store.inference_routers.keys().collect::<Vec<_>>()
            );
            assert_eq!(
                dropped,
                if released { vec![arn.clone()] } else { Vec::new() },
                "case {elapsed:?} after the delete: the removal must be reported exactly when \
                 it fell due, got {dropped:?}"
            );
            assert!(
                store.release_due_inference_routers(now).is_empty(),
                "case {elapsed:?} after the delete: a second release must report nothing"
            );
        }
    }

    /// RULE: the family states a router the account does not hold, and a name it already
    /// holds, by the KIND and the `InferenceRouterName` the request carried, which is the only
    /// member any operation of this family addresses a router by.
    ///
    /// The rows differ along the name's shape, including the modelled 63-character maximum.
    #[test]
    fn the_not_found_sentence_names_the_requested_router() {
        for name in ["absent", "a", "never-created-7", &format!("r{}", "o".repeat(62))] {
            let actual = inference_router_not_found(name);
            let expected = format!("No inference router named {name} exists.");
            assert_eq!(
                actual, expected,
                "case {name:?}: expected {expected}, got {actual}"
            );
            let actual = inference_router_already_exists(name);
            let expected = format!("An inference router named {name} already exists.");
            assert_eq!(
                actual, expected,
                "case {name:?}: expected {expected}, got {actual}"
            );
        }
    }
}
