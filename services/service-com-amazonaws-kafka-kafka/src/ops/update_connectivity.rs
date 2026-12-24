// SPDX-License-Identifier: CC0-1.0

//! @op UpdateConnectivity
//! Starts a connectivity update on a provisioned cluster registered in
//! [`crate::state::ComAmazonawsKafkaKafkaState`]: the submitted settings become
//! the cluster's own — together with a new cluster version — when the clock makes
//! the returned cluster operation due (see [`crate::state::Cluster::settle`]),
//! one update span after the accepting call
//! ([`crate::state::CLUSTER_UPDATE_DELAY`]): a `DescribeCluster*` taken straight
//! afterwards reports `UPDATING` under that operation, and a caller that tracks
//! the operation to `UPDATE_COMPLETE` reads the cluster back `ACTIVE` with the
//! change applied.
//!
//! The update is started through
//! [`crate::state::ComAmazonawsKafkaKafkaState::start_connectivity_update`], the
//! one path every update of this service comes through, so the cluster operation
//! this call answers with is filed in the registry and the cluster-operation
//! readers resolve that ARN.
//!
//! The call is accepted only for a cluster this endpoint's region holds, that is
//! `ACTIVE`, and whose stored version is the one the request names; every other
//! case is refused with the modelled error for it and changes nothing.
//!
//! Authentication is NOT this handler's business: the emulator verifies every
//! request signature centrally (see `AGENTS.md`), so the modelled
//! `UnauthorizedException`/`ForbiddenException` are raised by that path and never
//! constructed here. Resource-scoped AUTHORIZATION is: this call asks for an action
//! on the cluster its `ClusterArn` names, and that decision is taken on the ARN as
//! submitted, before anything is resolved ([`crate::state::authorization`]).
//!
//! A `ClusterArn` of the caller's own account that this endpoint's Region holds no
//! cluster for reaches no grant: the surface this call reconfigures — how clients
//! reach the brokers, the cluster's public access and its multi-VPC private
//! connectivity among them — is the surface a cluster's own resource-based policy is
//! attached for, so the grant for a call over it can rest on a document that lives ON
//! the target cluster, and a cluster this endpoint holds no record of carries no
//! document at all. There is therefore nothing for the decision to rest on, and the
//! answer is the authorization refusal in the sentence AWS words a decision no
//! resource-based policy allowed, naming the ARN exactly as the request submitted it
//! ([`crate::state::authorization::no_resource_policy_for_cluster`]) — taken before
//! anything about the registry is reported, so a caller it refuses learns nothing
//! about what this endpoint holds. A cluster of another REGION resolves to nothing
//! here either, so it draws the same answer, and an ARN of another ACCOUNT is refused
//! by the gate below before anything is resolved
//! ([`crate::state::authorization`]).
//!
//! The MANAGEMENT of a client connection made over that same surface
//! (`RejectClientVpcConnection`) answers an unresolvable target the same way, for the
//! same reason. A call that configures any OTHER part of a cluster — its storage, its
//! brokers, its monitoring — rests on the caller's own identity-based documents,
//! which are in force whether or not the cluster exists, so those operations report an
//! unresolvable target as the absence it is (HTTP 404 `NotFoundException`, the
//! service's one fixed not-found sentence naming the member that carried the
//! reference, [`crate::state::resource_not_found`]). Which actions a RESOLVED
//! cluster's stored document is evaluated for is the separate question
//! [`crate::state::authorization::CLUSTER_POLICY_ACTIONS`] answers.
//!
//! The authorization decision over the target still comes before any member of the
//! BODY is read, as every authorization decision of this service does.
//!
//! The scaffold notes below describe the framework; they are kept because they
//! document the seams this handler uses.
//!
//! ## Shape of an operation
//!
//! Each operation is a struct that owns the shared engine and implements
//! [`smithy_server_runtime::Operation`]. The framework constructs one per service via
//! `UpdateConnectivity::new(engine)` and drives it through the centralized request walk:
//! deserialize → validate → `handle` → serialize. You write ONLY the `handle` body.
//!
//! ## Reaching this service's state
//!
//! The engine is held on `self` (constructor-injected), NOT passed per request — so
//! engine access is guaranteed by the time any request runs. Reach the store through
//! [`crate::state::service_state`] and read and write it through the guard it hands back:
//!
//! ```ignore
//!     let state = crate::state::service_state(&*self.engine)
//!         .ok_or(/* a modelled server error */)?;
//!     state.lock().your_field = /* ... */;
//! ```
//!
//! `ctx` ([`smithy_server_runtime::OperationContext`]) carries request metadata only —
//! headers, URI, method, and anything middleware placed in `ctx.parts().extensions`.
//! The engine is NOT reached through `ctx`.
//!
//! @generated by the emulator core scaffold op-stub generator.
//! Shared types live in `super::types`; the error channel in `crate::scaffolded`.
//!
//! ---
//!
//! # Modeled contract for `UpdateConnectivity`
//!
//! What AWS documents for this operation, from this service's Smithy model. HTML is
//! stripped and long entries are clipped at ` …`. For the FULL text of any one item,
//! ask the model rather than reading the raw JSON:
//!
//! ```text
//! smithy_query(query="doc",shape="<Shape>",member="<Member>",model_path="services/service-com-amazonaws-kafka-kafka/smithy-model/com-amazonaws-kafka-kafka.json")
//! ```
//!
//! Updates the cluster's connectivity configuration.
//!
//! ## Input
//!
//! * `ClusterArn` (__string) **required** — The Amazon Resource Name (ARN) of the
//!   configuration.
//! * `ConnectivityInfo` (ConnectivityInfo) — Information about the broker access
//!   configuration.
//! * `CurrentVersion` (__string) **required** — The version of the MSK cluster to update.
//!   Cluster versions aren't simple numbers. You can describe an MSK cluster to find its
//!   version. When this update operation is successful, it generates a new cluster version.
//! * `ZookeeperAccess` (ZookeeperAccess) — Access control settings for zookeeper
//!
//! ## Output
//!
//! * `ClusterArn` (__string) — The Amazon Resource Name (ARN) of the cluster.
//! * `ClusterOperationArn` (__string) — The Amazon Resource Name (ARN) of the cluster
//!   operation.
//!
//! ## Errors
//!
//! * `BadRequestException` (HTTP 400) — Returns information about an error.
//! * `ForbiddenException` (HTTP 403) — Returns information about an error.
//! * `InternalServerErrorException` (HTTP 500) — Returns information about an error.
//! * `NotFoundException` (HTTP 404) — Returns information about an error.
//! * `ServiceUnavailableException` (HTTP 503) — Returns information about an error.
//! * `UnauthorizedException` (HTTP 401) — Returns information about an error.

#[allow(unused_imports)]
use super::types::*;

// `#[operation_error]` below expands to an invocation of the LOCAL declarative
// `smithy!` macro, which this line is what emits into the module. Without it the
// expansion fails with `cannot find macro 'smithy' in this scope` and the
// `UpdateConnectivityError` enum is never produced.
smithy_macros::smithy_model!("smithy-model/com-amazonaws-kafka-kafka.json");

// The operation's MODELED errors. `#[operation_error]` accepts only variants the
// model declares for this operation, so the scaffold's `NotImplemented` cannot live
// here — hence the `UpdateConnectivityError` alias below. An operation that models no errors
// generates an UNINHABITED enum here, which is correct and expected: there is nothing
// to construct until the model says otherwise.
#[smithy_macros::operation_error("com.amazonaws.kafka#UpdateConnectivity")]
#[derive(Debug)]
pub enum UpdateConnectivityErrorModeled {
    BadRequestException(BadRequestException),
    ForbiddenException(ForbiddenException),
    InternalServerErrorException(InternalServerErrorException),
    NotFoundException(NotFoundException),
    ServiceUnavailableException(ServiceUnavailableException),
    UnauthorizedException(UnauthorizedException),
}

/// This operation's error channel, as the generated `impl Operation` names it
/// (`crate::ops::update_connectivity::UpdateConnectivityError`). Wrapping the modeled enum is what
/// lets a scaffolded operation answer 501 for one whose model declares no errors at all.
pub type UpdateConnectivityError = crate::scaffolded::Scaffolded<UpdateConnectivityErrorModeled>;

/// Lets `?` and `.into()` lift a modeled failure into the error channel, so an
/// implemented handler writes `Err(SomeModeledError.into())` rather than naming the
/// wrapper variant. See `crate::scaffolded` for how to drop the wrapper entirely once
/// this operation is implemented.
impl From<UpdateConnectivityErrorModeled> for UpdateConnectivityError {
    fn from(modeled: UpdateConnectivityErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

/// The `UpdateConnectivity` operation.
///
/// Owns the shared engine (the constructor seam) and implements
/// [`smithy_server_runtime::Operation`]. Generic over the engine type `Eng`, so this
/// crate names no concrete engine type: a migrated service that needs state picks a
/// concrete engine where it mounts the service, not here.
pub struct UpdateConnectivity<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> UpdateConnectivity<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for UpdateConnectivity<Eng>
{
    type Input = UpdateConnectivityInput;
    type Output = UpdateConnectivityOutput;
    type Error = UpdateConnectivityError;

    const NAME: &'static str = "UpdateConnectivity";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::UPDATE_CONNECTIVITY_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::UPDATE_CONNECTIVITY_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        // Decided FIRST, before anything the request names is resolved: AWS
        // authorizes at the IAM layer ahead of the service, so a caller whose own
        // identity policies do not permit this action is told it is not authorized
        // rather than told whether the cluster exists — and the caller holds no
        // resource-based policy over a cluster of another account either, so such a
        // request is refused rather than answered out of what this registry happens
        // to hold under that ARN. See [`crate::state::authorization`].
        crate::state::authorization::authorize_caller_operation(
            &*self.engine,
            ctx,
            Self::NAME,
            &input.cluster_arn,
        )?;
        let Some(state) = crate::state::service_state(&*self.engine) else {
            return Err(
                UpdateConnectivityErrorModeled::InternalServerErrorException(
                    InternalServerErrorException {
                        invalid_parameter: None,
                        message: Some("the kafka service state is unavailable".to_string()),
                    },
                )
                .into(),
            );
        };
        let region = crate::state::request_region(ctx.parts());

        // Request-only refusals first, so the registry lock below is held for
        // the state-dependent work alone. A value that is not an MSK cluster ARN
        // is no cluster reference at all — a request this service cannot parse,
        // which every operation of this crate answers as the parameter refusal it
        // is rather than as a decision about a resource.
        if !crate::state::is_cluster_arn(&input.cluster_arn) {
            return Err(UpdateConnectivityErrorModeled::BadRequestException(
                crate::state::malformed_arn(crate::state::CLUSTER_ARN_MEMBER),
            )
            .into());
        }

        let mut state = state.lock();
        let now = std::time::SystemTime::now();
        // The TARGET first, before any member of the body is read, through the
        // settling lookup every other operation uses, so the transitions the clock
        // already owed this cluster are materialised before its state and version
        // are judged. An ARN this endpoint's Region holds no cluster for — absent,
        // or belonging to another Region — resolves to nothing, and a call that
        // reconfigures the surface clients reach a cluster over is one a document
        // attached to THAT cluster can grant: there being no cluster, there is no
        // document, so the call reaches no grant and is refused as unauthorized
        // before anything about the registry is reported
        // ([`crate::state::authorization::no_resource_policy_for_cluster`]).
        let Some(cluster) = state.settled_cluster_in_mut(&region, &input.cluster_arn, now) else {
            return Err(crate::state::authorization::no_resource_policy_for_cluster(
                &*self.engine,
                ctx,
                Self::NAME,
                &input.cluster_arn,
            ));
        };

        // Both members the operation can change are optional in the model, so a
        // request carrying neither asks for no change at all: there is no
        // connectivity configuration to apply and nothing for the cluster
        // operation it would mint to do. Refusing it is CHOSEN: no recording
        // shows what the real service does
        // with an empty update, and answering a modelled client error is
        // honest where minting an operation that changes nothing would not be.
        // `ConnectivityInfo` is named as the member at fault because it is the
        // operation's subject; `ZookeeperAccess` is the alternative the message
        // spells out. It is a defect of the REQUEST, so it is answered after the
        // decision over the target above, which every authorization decision of
        // this service precedes the body with.
        if input.connectivity_info.is_none() && input.zookeeper_access.is_none() {
            return Err(
                UpdateConnectivityErrorModeled::BadRequestException(BadRequestException {
                    invalid_parameter: Some("connectivityInfo".to_string()),
                    message: Some(
                        "An UpdateConnectivity request must specify ConnectivityInfo, \
                         ZookeeperAccess, or both."
                            .to_string(),
                    ),
                })
                .into(),
            );
        }

        // A `CurrentVersion` is a token the SERVICE mints and the caller quotes
        // back, so a value outside that shape
        // ([`crate::state::is_current_version_token`]) names no version of this
        // cluster or of any other: the PARAMETER is at fault, which is answered
        // before every refusal about the cluster's own kind, state or version —
        // the caller has to fix the request rather than read the cluster again
        // and retry.
        if !crate::state::is_current_version_token(&input.current_version) {
            return Err(UpdateConnectivityErrorModeled::BadRequestException(
                crate::state::malformed_current_version(),
            )
            .into());
        }

        // The one network type this operation moves a cluster TO is the one value
        // it admits, and a value it does not is answered on the VALUE — before the
        // cluster's kind, state or version is judged, since no read of the cluster
        // and no retry fixes it, and in the member's own sentence rather than in the
        // generic parameter one the stale-version refusal below keeps, so a client
        // can tell the two apart ([`crate::state::update_connectivity_violation`]).
        // A value the model's own enum does not name is judged by the same rule
        // ahead of the request walk (`crate::service::BodyMemberEndpoint`), which
        // would otherwise report it as a body this service could not read.
        if let Some((parameter, message)) =
            crate::state::update_connectivity_violation(input.connectivity_info.as_ref())
        {
            return Err(bad_request(parameter, message));
        }

        // This update reconfigures how CLIENTS REACH the cluster, and which parts of
        // that surface a cluster HAS follows from its kind: the brokers' public
        // access, their multi-VPC private connectivity and the ZooKeeper ensemble
        // are a provisioned cluster's, and a serverless cluster has none of them —
        // MSK Serverless runs the brokers itself — so a request naming one of them
        // is refused on the cluster's kind. The NETWORK TYPE is the one part both
        // kinds carry (`Serverless$ConnectivityInfo` models it as
        // `ConnectivityInfo` does), so a serverless cluster is moved onto the other
        // network layer by this same call.
        if cluster.is_serverless() {
            if let Some(member) = provisioned_only_member(
                input.connectivity_info.as_ref(),
                input.zookeeper_access.as_ref(),
            ) {
                return Err(
                    UpdateConnectivityErrorModeled::BadRequestException(BadRequestException {
                        invalid_parameter: Some(member.to_string()),
                        message: Some(crate::state::PROVISIONED_ONLY_MESSAGE.to_string()),
                    })
                    .into(),
                );
            }
        }
        // A cluster reconfigures one change at a time, and the version the caller
        // is updating FROM is what decides which of the two refusals that implies:
        // a version an accepted change has already spent is answered as a stale
        // version, and only a call quoting the version the cluster will accept its
        // next change from is answered on the state it is in. Both through the one
        // precondition every update of this service shares.
        if let Some(refusal) =
            crate::state::state_gate::cluster_change_refusal(&input.current_version, cluster)
        {
            return Err(UpdateConnectivityErrorModeled::BadRequestException(refusal).into());
        }

        // The registry starts the operation: it records what changes, moves the
        // cluster to UPDATING, stores the instant the change comes due and files
        // the cluster operation this call answers with, so the ARN below
        // resolves for every cluster-operation reader.
        let cluster_arn = cluster.arn.clone();
        let Some(operation_arn) = state.start_connectivity_update(
            &region,
            &cluster_arn,
            now,
            input.connectivity_info,
            input.zookeeper_access,
        ) else {
            // Unreachable: the cluster was resolved above under the lock this
            // call still holds, so the registry path finds the same record.
            // Reported as a server fault rather than as a success that started
            // nothing, which is how `UpdateStorage` answers the same case.
            return Err(
                UpdateConnectivityErrorModeled::InternalServerErrorException(
                    InternalServerErrorException {
                        invalid_parameter: None,
                        message: Some(
                            "the cluster vanished while its update was starting".to_string(),
                        ),
                    },
                )
                .into(),
            );
        };
        Ok(UpdateConnectivityOutput {
            // Both members come from the stored cluster, not from the request.
            cluster_arn: Some(cluster_arn),
            cluster_operation_arn: Some(operation_arn),
        })
    }
}

/// The member a submitted connectivity change names that only a PROVISIONED
/// cluster has, or `None` when the request asks for nothing of the sort.
///
/// Those are the parts of the surface that are the BROKERS': whether their
/// endpoints are reachable from the internet (`ConnectivityInfo$PublicAccess`),
/// which schemes they admit over a multi-VPC private connection
/// (`ConnectivityInfo$VpcConnectivity`) and whether the cluster's ZooKeeper
/// ensemble is reachable (`ZookeeperAccess`). A cluster whose brokers Amazon MSK
/// runs itself has none of them, which is what makes such a request one its kind
/// cannot serve; the network type is left out because both kinds carry it.
///
/// Named by its WIRE spelling, as every refusal of this service names the
/// parameter at fault, and the FIRST one the request carries, so a body naming
/// several is answered about one member rather than about a list.
fn provisioned_only_member(
    connectivity_info: Option<&ConnectivityInfo>,
    zookeeper_access: Option<&ZookeeperAccess>,
) -> Option<&'static str> {
    if connectivity_info.is_some_and(|info| info.public_access.is_some()) {
        return Some("publicAccess");
    }
    if connectivity_info.is_some_and(|info| info.vpc_connectivity.is_some()) {
        return Some("vpcConnectivity");
    }
    zookeeper_access.map(|_| "zookeeperAccess")
}

/// This operation's refusal of a request member it cannot act on: the modelled
/// `BadRequestException` (HTTP 400), naming the member at fault by the camelCase
/// name the API documents and the request itself carries.
fn bad_request(parameter: &str, message: String) -> UpdateConnectivityError {
    UpdateConnectivityErrorModeled::BadRequestException(BadRequestException {
        invalid_parameter: Some(parameter.to_string()),
        message: Some(message),
    })
    .into()
}

/// This operation's own `BadRequestException`, type-erased so the endpoint that
/// reads the network type a body asks for AHEAD of the modelled request walk
/// (`crate::service`) can render it in the protocol the request is served in.
///
/// The refusal is this operation's, built here from the one helper every other
/// refusal of it is built from, so the endpoint adds no second spelling of it.
pub(crate) fn erased_bad_request(
    parameter: &str,
    message: String,
) -> Box<dyn smithy_server_runtime::OperationError> {
    Box::new(bad_request(parameter, message))
}

/// The same for the AUTHORIZATION refusal that endpoint answers a body carrying an
/// unmodelled enum token with: the code and status this service answers such a
/// decision with ([`crate::state::authorization`]), carrying `message`.
pub(crate) fn erased_access_denied(
    message: String,
) -> Box<dyn smithy_server_runtime::OperationError> {
    Box::new(crate::state::authorization::access_denied::<
        UpdateConnectivityErrorModeled,
    >(message))
}
