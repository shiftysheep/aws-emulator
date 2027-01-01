// SPDX-License-Identifier: CC0-1.0

//! Whether IAM lets a request to this service perform the action it names — the decision
//! taken ahead of the operation, whether it writes or reports, and before any handler resolves
//! the cluster, the service or any other resource the request addresses.
//!
//! `AccessDeniedException` (HTTP 403) is what AWS refuses a caller whose policies do not
//! cover the action it asked for with ("You don't have authorization to perform the
//! requested action", the shape's own doc), and the MESSAGE a refusal carries is IAM's own
//! clause, built from the request and the stored policies by the shared
//! [`::service_common::iam_authorization`]. AWS takes that decision at the IAM layer, AHEAD
//! of the service looking up what the request named, so the refusal is the same whether or
//! not the cluster in the request exists and a refused write stores nothing — which is why
//! it is taken once, before dispatch ([`super::request_pipeline`]), rather than inside each
//! handler.
//!
//! Three pieces, each held in exactly one place:
//!
//! 1. **who** — the principal the request's access key id speaks for: the session STS
//!    minted that key for (`sts_store::resolve_caller`, the same place
//!    `sts:GetCallerIdentity` answers from, so the principal a refusal blames is the one the
//!    caller reads back for the credentials it signed with), else the IAM user that holds
//!    the long-term key, else the account's own published credential;
//! 2. **what it may do** — the identity-based policy documents the IAM store holds for that
//!    principal and the permissions boundary that caps them, read through the IAM service's
//!    OWN accessors (`principal_policies`, `permissions_boundary_document`), where the
//!    collection rule itself lives — so a document `iam:PutRolePolicy` wrote takes effect on
//!    the next request and deleting it lifts it again;
//! 3. **the decision** — [`::service_common::iam_authorization`], the tree's ONE evaluation
//!    of those documents against `(action, resource)`, so this service and every other one
//!    handed the same documents answer alike: an explicit `Deny` wins, otherwise an `Allow`
//!    about the request grants it, and with neither the request falls to IAM's default deny.
//!
//! Only the store LOOKUPS live here; neither the decision nor the reading of a principal ARN
//! does (that is [`::service_common::iam_role`]). The lookups stay in this crate because
//! hoisting them into `service-common` would make every service depending on that crate link
//! the IAM and STS service crates.
//!
//! ## The action and the resource
//!
//! The action is `ecs:<OperationName>` ("Actions defined by Amazon Elastic Container
//! Service", IAM Service Authorization Reference), whose prefix is this service's
//! `arnNamespace` and its signing name ([`ACTION_PREFIX`]) — the same string every ARN this
//! service mints carries, so one statement scoped to this service's actions covers every
//! operation of it and nothing outside it.
//!
//! The resource is the ARN of the resource the REQUEST addresses ([`judged_resource`]),
//! built by this crate's own ARN builders from the names the request carried: the cluster
//! for a call addressed to a cluster, the service for one addressed to a service or to one
//! of its task sets, the container instance, the task, the capacity provider, the ARN the
//! caller supplied for a tagging call or a service-deployment call, and
//! [`EVERY_RESOURCE`] for an action IAM publishes no resource type for. Taking the
//! identifiers from the REQUEST rather than from a stored record is also what keeps a
//! refused call from telling an unauthorized caller whether what it named exists — with the
//! ONE exception AWS documents, a `taskDefinition` reference that names no revision, where
//! the revision is resolved from this account's registrations first and the decision is
//! taken on it ([`judged_task_definition`]).
//!
//! ## The condition context
//!
//! A statement may be narrowed by a condition key this service publishes for the action, or by
//! one of the GLOBAL keys the request itself answers for, and such a clause is decided against
//! the value the REQUEST carries for that key. The keys the request determines travel with the
//! access request ([`judged_context`]): the cluster a call acts in, the tags it asks Amazon ECS
//! to apply and the tag keys it removes. A clause over a key the request states no value for
//! cannot be decided at all, which grants nothing — so a grant AWS admits the call under would
//! otherwise refuse it here; the keys a request of this service determines IN FULL are
//! therefore declared as modelled ([`PUBLISHED_CONDITION_KEYS`]), where the absence of a value
//! is itself the answer rather than an unknown.
//!
//! ## Which operations this decides, and why only those
//!
//! The operations whose addressed resource is determined — by the request itself, or, for a
//! call addressed to a revision of a task-definition family, by RESOLVING the reference the
//! request carries before the decision is taken ([`judged_task_definition`]): "a change was
//! made to resolve the task definition revision before authorization. When a task definition
//! revision is not specified, authorization will occur using the latest revision of a task
//! definition" (`RunTask`'s own doc), so a `family` reference is judged on the revision such a
//! call would put to work rather than on a family-wide ARN no policy statement about one
//! revision matches.
//!
//! IAM decides a REPORTING call as it decides a mutating one — least privilege over a service
//! is nothing if a caller may read what it may not write — so the listings and the reads whose
//! addressed resource the request determines are decided here too. A listing's own action is
//! one IAM publishes no resource type for, so it is judged against [`EVERY_RESOURCE`] and a
//! grant scoped to one resource of this service covers none of them; the cluster such a
//! listing reports within narrows it through the condition key instead
//! ([`CLUSTER_CONDITION_KEY`]).
//!
//! An operation addressed to a LIST of resources (the container-instance state update, the
//! task-protection update, the task-definition delete, the describes that take a list of
//! identifiers) is NOT decided here ([`judged_resource`] answers `None`): the request does not
//! determine the ONE ARN IAM would judge such a call against, and withholding a grant from it
//! would refuse calls AWS permits — a policy scoped to that resource grants the action on it.
//! Those are left to a later change that can name every resource they address, and are served
//! exactly as before, as are the agent-plane state submissions.
//!
//! ## The callers this gate does not bound
//!
//! * **The account's own published credential.** A request whose access key id neither STS
//!   nor IAM holds a record for resolves to the account's own identity, which is not a
//!   principal the IAM store holds policies for — the position AWS account root credentials
//!   are in. Such a request is allowed.
//! * **A principal holding an attachment this emulator cannot read.** An AWS-managed policy
//!   belongs to AWS rather than to this account, so the account's store may hold no document
//!   for it; refusing on a grant this emulator cannot see would deny access AWS permits. An
//!   explicit `Deny` in a document that CAN be read still refuses.
//!
//! An expired session credential speaks for nobody: it carries no document, so every action
//! it asks for falls to the default deny, and the refusal names that state rather than
//! quoting the key it presented back.

use std::time::SystemTime;

use ::aws_smithy_runtime_api::http::Request as RtRequest;
use ::service_com_amazonaws_iam_awsidentitymanagementv20100508::state as iam_store;
use ::service_com_amazonaws_sts_awssecuritytokenservicev20110615::state as sts_store;
use ::service_common::iam_authorization::{self as iam, Decision};
use ::smithy_server_runtime::ServerHttpProtocol;

use crate::ops::types::*;
use crate::service::read_input;

/// This service's IAM action prefix: an action is `ecs:<OperationName>`, which is this
/// service's `arnNamespace` and its signing name
/// (`smithy_query(query="service_info")`).
pub const ACTION_PREFIX: &str = "ecs";

/// The resource an action IAM publishes no resource type for is judged against, as IAM
/// writes it for such a request: every resource.
pub const EVERY_RESOURCE: &str = "*";

/// The actions whose authorization refusal Amazon ECS is RECORDED stating with no resource
/// clause at all — the account-setting writes, which are taken on the ACCOUNT the credential
/// speaks for rather than on anything the request names.
///
/// Every other refusal names the resource the request was judged against, [`EVERY_RESOURCE`]
/// included: the sentence IAM words states what the decision was taken about, and a caller
/// reading it has to be able to tell which resource to grant the action on.
const RESOURCELESS_REFUSAL_ACTIONS: [&str; 3] = [
    "ecs:PutAccountSetting",
    "ecs:PutAccountSettingDefault",
    "ecs:DeleteAccountSetting",
];

/// The condition key naming the CLUSTER a call acts IN, which this service publishes for
/// the actions taken on a resource that lives in one ("Actions defined by Amazon Elastic
/// Container Service", IAM Service Authorization Reference, which lists it for
/// `ecs:RunTask` beside the task-definition resource type that action is taken ON). Its
/// value is the cluster's ARN, the form `Cluster$clusterArn` carries.
pub const CLUSTER_CONDITION_KEY: &str = "ecs:cluster";

/// The condition-key FAMILY the tags a request asks Amazon ECS to APPLY are named in, each
/// member after the tag key it carries: the value a request sends under the tag key `project`
/// is the value of `aws:RequestTag/project` ("the tag key-value pair that is passed in the
/// request", AWS General Reference, *Global condition context keys*). It is a GLOBAL key, so
/// this is the workspace's one spelling of it
/// ([`::service_common::attached_session_tags::REQUEST_TAG_CONDITION_KEY_FAMILY`]), and a
/// statement written over the tags one call passes is decided alike whichever service it gates.
pub const REQUEST_TAG_CONDITION_KEY_FAMILY: &str =
    ::service_common::attached_session_tags::REQUEST_TAG_CONDITION_KEY_FAMILY;

/// The condition key carrying every tag KEY a request names — the tags a write APPLIES and the
/// keys a delete REMOVES — in that same one spelling. Multi-valued, so a statement decides it
/// under one of IAM's set qualifiers and the request carries one value of it per key.
pub const TAG_KEYS_CONDITION_KEY: &str =
    ::service_common::attached_session_tags::TAG_KEYS_CONDITION_KEY;

/// The condition keys an access request of THIS service's own actions declares it models, so a
/// clause over a tag key the request names no value for is decided as absent rather than left
/// undecided: a request determines in full which tags it asks for and which keys it removes, so
/// both families are answerable for every request, including one that carries no tag at all.
const PUBLISHED_CONDITION_KEYS: &[&str] =
    ::service_common::attached_session_tags::ATTACHED_TAG_PUBLISHED_CONDITION_KEYS;

/// How many of ONE request's tags publish a condition key.
///
/// The model's own bound on every `tags` member of this service (`length` 0..50,
/// `smithy_query(query="operation",operation="CreateCluster")`), so a list this long is the
/// longest one any operation accepts and a longer one is refused by the framework's own walk —
/// this layer runs before that walk, which is why what it publishes is bounded here too.
const MAX_JUDGED_TAGS: usize = 50;

/// What a refusal names as the principal of a request whose session credential has already
/// expired: that credential speaks for nobody, and the key it presented is not quoted back.
const EXPIRED_CREDENTIAL_PRINCIPAL: &str = "an expired session credential";

/// What stands in a task-definition ARN for the revision a REGISTRATION does not name:
/// every revision of the family.
///
/// A revision ARN ends in the number the family's counter hands out
/// ([`crate::state::task_definition_arn`]), and a registration is judged before any number
/// is allocated — so what IAM is asked about is the family whichever revision the call would
/// mint, which is also how a policy statement scoped to a family is written.
const EVERY_REVISION: &str = "*";

/// The ARN of the resource the request `operation` names addresses, which is what IAM judges
/// the call against — or `None` for an operation this gate does not decide (see the module
/// docs).
///
/// Every identifier is read out of the request through the SAME protocol and generated input
/// schema the dispatch sequence will hand the handler ([`read_input`]), so this gate cannot
/// judge a different value from the one the operation acts on; a body that cannot be read at
/// all is no decision here, and the framework's own walk refuses it.
///
/// `engine` is the shared store, consulted for the ONE identifier a request does not spell
/// in full: the revision a `taskDefinition` reference naming only a family resolves to
/// ([`judged_task_definition`]).
pub fn judged_resource<Eng: Send + Sync + 'static>(
    engine: &Eng,
    operation: &str,
    protocol: &dyn ServerHttpProtocol,
    req: &RtRequest,
    region: &str,
) -> Option<String> {
    let cluster = |reference: Option<&str>| {
        crate::state::cluster_arn(region, &crate::state::cluster_name_from_reference(reference))
    };
    // A service is named under the cluster that hosts it, and a full service ARN carries
    // that cluster itself — so the ARN the caller supplied wins over the `cluster` member,
    // exactly as every handler of this crate resolves the pair.
    let service = |cluster_reference: Option<&str>, service_reference: &str| {
        let (from_arn, service_name) =
            crate::state::cluster_and_service_from_reference(service_reference);
        let cluster_name = match from_arn {
            Some(name) => name,
            None => crate::state::cluster_name_from_reference(cluster_reference),
        };
        crate::state::service_arn(region, &cluster_name, &service_name)
    };
    match operation {
        // The task-definition FAMILY the registration addresses: the revision an accepted
        // registration would mint does not exist yet, so the resource IAM is asked about
        // names the family with every revision of it
        // ([`EVERY_REVISION`]).
        "RegisterTaskDefinition" => read_input::<RegisterTaskDefinitionInput>(
            protocol,
            REGISTER_TASK_DEFINITION_INPUT_SCHEMA,
            req,
        )
        .map(|input| {
            ::engine::emulator_arn(
                crate::state::ARN_NAMESPACE,
                region,
                &format!(
                    "{}/{}:{EVERY_REVISION}",
                    crate::state::TASK_DEFINITION_RESOURCE_TYPE,
                    input.family
                ),
            )
        }),
        // Every resource: an action IAM publishes no resource type for, so a statement
        // about it names every resource.
        "PutAccountSetting" | "PutAccountSettingDefault" | "DeleteAccountSetting" => {
            Some(EVERY_RESOURCE.to_string())
        }
        // The cluster the request addresses.
        "CreateCluster" => {
            read_input::<CreateClusterInput>(protocol, CREATE_CLUSTER_INPUT_SCHEMA, req)
                .map(|input| cluster(input.cluster_name.as_deref()))
        }
        "DeleteCluster" => {
            read_input::<DeleteClusterInput>(protocol, DELETE_CLUSTER_INPUT_SCHEMA, req)
                .map(|input| cluster(Some(&input.cluster)))
        }
        "UpdateCluster" => {
            read_input::<UpdateClusterInput>(protocol, UPDATE_CLUSTER_INPUT_SCHEMA, req)
                .map(|input| cluster(Some(&input.cluster)))
        }
        "UpdateClusterSettings" => read_input::<UpdateClusterSettingsInput>(
            protocol,
            UPDATE_CLUSTER_SETTINGS_INPUT_SCHEMA,
            req,
        )
        .map(|input| cluster(Some(&input.cluster))),
        "PutClusterCapacityProviders" => read_input::<PutClusterCapacityProvidersInput>(
            protocol,
            PUT_CLUSTER_CAPACITY_PROVIDERS_INPUT_SCHEMA,
            req,
        )
        .map(|input| cluster(Some(&input.cluster))),
        // An attribute write and a container-instance registration are addressed to the
        // CLUSTER they are scoped to, which is the resource of this service the request
        // names.
        "PutAttributes" => {
            read_input::<PutAttributesInput>(protocol, PUT_ATTRIBUTES_INPUT_SCHEMA, req)
                .map(|input| cluster(input.cluster.as_deref()))
        }
        "DeleteAttributes" => {
            read_input::<DeleteAttributesInput>(protocol, DELETE_ATTRIBUTES_INPUT_SCHEMA, req)
                .map(|input| cluster(input.cluster.as_deref()))
        }
        "RegisterContainerInstance" => read_input::<RegisterContainerInstanceInput>(
            protocol,
            REGISTER_CONTAINER_INSTANCE_INPUT_SCHEMA,
            req,
        )
        .map(|input| cluster(input.cluster.as_deref())),
        // The service the request addresses — including the calls addressed to one of its
        // task sets, which IAM judges on the service that holds them.
        "CreateService" => {
            read_input::<CreateServiceInput>(protocol, CREATE_SERVICE_INPUT_SCHEMA, req)
                .map(|input| service(input.cluster.as_deref(), &input.service_name))
        }
        "UpdateService" => {
            read_input::<UpdateServiceInput>(protocol, UPDATE_SERVICE_INPUT_SCHEMA, req)
                .map(|input| service(input.cluster.as_deref(), &input.service))
        }
        "DeleteService" => {
            read_input::<DeleteServiceInput>(protocol, DELETE_SERVICE_INPUT_SCHEMA, req)
                .map(|input| service(input.cluster.as_deref(), &input.service))
        }
        "CreateTaskSet" => {
            read_input::<CreateTaskSetInput>(protocol, CREATE_TASK_SET_INPUT_SCHEMA, req)
                .map(|input| service(Some(&input.cluster), &input.service))
        }
        "UpdateTaskSet" => {
            read_input::<UpdateTaskSetInput>(protocol, UPDATE_TASK_SET_INPUT_SCHEMA, req)
                .map(|input| service(Some(&input.cluster), &input.service))
        }
        "DeleteTaskSet" => {
            read_input::<DeleteTaskSetInput>(protocol, DELETE_TASK_SET_INPUT_SCHEMA, req)
                .map(|input| service(Some(&input.cluster), &input.service))
        }
        "UpdateServicePrimaryTaskSet" => read_input::<UpdateServicePrimaryTaskSetInput>(
            protocol,
            UPDATE_SERVICE_PRIMARY_TASK_SET_INPUT_SCHEMA,
            req,
        )
        .map(|input| service(Some(&input.cluster), &input.service)),
        // ONE container instance of one cluster, addressed by the id or the ARN the request
        // carries.
        "DeregisterContainerInstance" => read_input::<DeregisterContainerInstanceInput>(
            protocol,
            DEREGISTER_CONTAINER_INSTANCE_INPUT_SCHEMA,
            req,
        )
        .map(|input| {
            crate::state::container_instance_arn_from_reference(
                region,
                &crate::state::cluster_name_from_reference(input.cluster.as_deref()),
                &input.container_instance,
            )
        }),
        "UpdateContainerAgent" => read_input::<UpdateContainerAgentInput>(
            protocol,
            UPDATE_CONTAINER_AGENT_INPUT_SCHEMA,
            req,
        )
        .map(|input| {
            crate::state::container_instance_arn_from_reference(
                region,
                &crate::state::cluster_name_from_reference(input.cluster.as_deref()),
                &input.container_instance,
            )
        }),
        // ONE task of one cluster, addressed by the id or the ARN the request carries.
        "StopTask" => read_input::<StopTaskInput>(protocol, STOP_TASK_INPUT_SCHEMA, req).map(
            |input| {
                crate::state::task_arn_from_reference(
                    region,
                    &crate::state::cluster_name_from_reference(input.cluster.as_deref()),
                    &input.task,
                )
            },
        ),
        "ExecuteCommand" => {
            read_input::<ExecuteCommandInput>(protocol, EXECUTE_COMMAND_INPUT_SCHEMA, req).map(
                |input| {
                    crate::state::task_arn_from_reference(
                        region,
                        &crate::state::cluster_name_from_reference(input.cluster.as_deref()),
                        &input.task,
                    )
                },
            )
        }
        // ONE capacity provider of the account, addressed by the name the request carries.
        "CreateCapacityProvider" => read_input::<CreateCapacityProviderInput>(
            protocol,
            CREATE_CAPACITY_PROVIDER_INPUT_SCHEMA,
            req,
        )
        .map(|input| crate::state::capacity_provider_arn(region, &input.name)),
        "UpdateCapacityProvider" => read_input::<UpdateCapacityProviderInput>(
            protocol,
            UPDATE_CAPACITY_PROVIDER_INPUT_SCHEMA,
            req,
        )
        .map(|input| crate::state::capacity_provider_arn(region, &input.name)),
        "DeleteCapacityProvider" => read_input::<DeleteCapacityProviderInput>(
            protocol,
            DELETE_CAPACITY_PROVIDER_INPUT_SCHEMA,
            req,
        )
        .map(|input| {
            crate::state::capacity_provider_arn(
                region,
                &crate::state::capacity_provider_name_from_reference(&input.capacity_provider),
            )
        }),
        // The resource the caller named, which these calls carry as an ARN already.
        "TagResource" => read_input::<TagResourceInput>(protocol, TAG_RESOURCE_INPUT_SCHEMA, req)
            .map(|input| input.resource_arn),
        "UntagResource" => {
            read_input::<UntagResourceInput>(protocol, UNTAG_RESOURCE_INPUT_SCHEMA, req)
                .map(|input| input.resource_arn)
        }
        "StopServiceDeployment" => read_input::<StopServiceDeploymentInput>(
            protocol,
            STOP_SERVICE_DEPLOYMENT_INPUT_SCHEMA,
            req,
        )
        .map(|input| input.service_deployment_arn),
        "ContinueServiceDeployment" => read_input::<ContinueServiceDeploymentInput>(
            protocol,
            CONTINUE_SERVICE_DEPLOYMENT_INPUT_SCHEMA,
            req,
        )
        .map(|input| input.service_deployment_arn),
        // The task-definition REVISION a call addressed to one puts to work or retires,
        // resolved out of the reference the request carries before the decision is taken.
        "RunTask" => read_input::<RunTaskInput>(protocol, RUN_TASK_INPUT_SCHEMA, req)
            .and_then(|input| judged_task_definition(engine, region, &input.task_definition)),
        "StartTask" => read_input::<StartTaskInput>(protocol, START_TASK_INPUT_SCHEMA, req)
            .and_then(|input| judged_task_definition(engine, region, &input.task_definition)),
        "DeregisterTaskDefinition" => read_input::<DeregisterTaskDefinitionInput>(
            protocol,
            DEREGISTER_TASK_DEFINITION_INPUT_SCHEMA,
            req,
        )
        .and_then(|input| judged_task_definition(engine, region, &input.task_definition)),
        // The revision a READ addressed to one reports, resolved the same way.
        "DescribeTaskDefinition" => read_input::<DescribeTaskDefinitionInput>(
            protocol,
            DESCRIBE_TASK_DEFINITION_INPUT_SCHEMA,
            req,
        )
        .and_then(|input| judged_task_definition(engine, region, &input.task_definition)),
        // Every resource: a LISTING, whose action IAM publishes no resource type for, so a
        // statement about it names every resource — a grant scoped to one resource of this
        // service therefore covers no listing, which is IAM's own reading of such a statement.
        // The scope each of these listings reports within travels as this service's cluster
        // key instead ([`judged_context`]).
        "ListClusters"
        | "ListAccountSettings"
        | "ListTaskDefinitions"
        | "ListTaskDefinitionFamilies"
        | "ListServices"
        | "ListServicesByNamespace"
        | "ListTasks"
        | "ListContainerInstances"
        | "ListAttributes" => Some(EVERY_RESOURCE.to_string()),
        // The SERVICE whose rollouts a listing reports, which that request names in full.
        "ListServiceDeployments" => read_input::<ListServiceDeploymentsInput>(
            protocol,
            LIST_SERVICE_DEPLOYMENTS_INPUT_SCHEMA,
            req,
        )
        .map(|input| service(input.cluster.as_deref(), &input.service)),
        // The resource a tag READ names, which that call carries as an ARN already.
        "ListTagsForResource" => read_input::<ListTagsForResourceInput>(
            protocol,
            LIST_TAGS_FOR_RESOURCE_INPUT_SCHEMA,
            req,
        )
        .map(|input| input.resource_arn),
        // Everything else is agent-plane, or addressed to a resource the request does not
        // determine the ARN of (see the module docs).
        _ => None,
    }
}

/// The ARN of the task-definition revision a `taskDefinition` reference addresses, which is
/// what IAM judges a call addressed to one against — or `None` when the reference resolves to
/// no revision of this account's at all.
///
/// The three forms the member documents ("The family and revision (family:revision) or full
/// ARN of the task definition ... If a revision isn't specified, the latest ACTIVE revision
/// is used") are read by this crate's one reader of the value
/// ([`crate::state::parse_task_definition_reference`]). A reference that SPELLS its revision
/// is judged on that revision, taken from the request alone; one that names only a family is
/// judged on the revision the call would act on, which is "the latest ACTIVE revision in that
/// family" — the resolution AWS performs ahead of the decision, so a statement scoped to one
/// revision decides a call that names its family.
///
/// `None` where that resolution finds nothing: the reference is unreadable, or the family
/// holds no `ACTIVE` revision, so there is no revision for the call to act on and the
/// operation's own not-found refusal — the answer AWS gives such a call, whose resolution
/// fails before authorization is reached — is what the caller gets.
fn judged_task_definition<Eng: Send + Sync + 'static>(
    engine: &Eng,
    region: &str,
    reference: &str,
) -> Option<String> {
    let (family, revision) = crate::state::parse_task_definition_reference(reference)?;
    let revision = match revision {
        Some(revision) => revision,
        None => crate::state::service_state(engine)?
            .lock()
            .latest_active_revision(region, &family)?
            .revision,
    };
    Some(crate::state::task_definition_arn(region, &family, revision))
}

/// The condition keys the request `operation` names DETERMINES the value of, which travel
/// with the access request (see the module docs).
///
/// Two families of them. [`CLUSTER_CONDITION_KEY`], the cluster a call acts IN, is published
/// for the actions taken on a resource that LIVES in a cluster — a task the request places or
/// acts on, a service, a task set, a container instance, and the listings that report what one
/// cluster holds — whose `cluster` member "the short name or full Amazon Resource Name (ARN) of
/// the cluster" names, and whose value is that cluster's ARN. A call addressed to the CLUSTER
/// ITSELF carries none: the cluster is then the resource the action is taken on, which the
/// statement's `Resource` element is what narrows.
///
/// Beside them travel the GLOBAL tag keys of the request itself
/// ([`REQUEST_TAG_CONDITION_KEY_FAMILY`], [`TAG_KEYS_CONDITION_KEY`]): the tags a call asks
/// Amazon ECS to apply to the resource it addresses, and the keys a delete removes. They are
/// what tag-on-create governance is written over — a grant conditioned on
/// `aws:RequestTag/<key>` admits the call whose own tag satisfies it and refuses the one whose
/// tag does not — so every operation of this service that carries a `tags` member determines
/// them, whether or not it also names a cluster.
///
/// Every identifier is read out of the request through the same [`read_input`] walk
/// [`judged_resource`] reads it with, so the decision reads ONE request; a request this
/// cannot read determines no key, exactly as it determines no resource.
pub fn judged_context(
    operation: &str,
    protocol: &dyn ServerHttpProtocol,
    req: &RtRequest,
    region: &str,
) -> Vec<(String, String)> {
    let cluster = |reference: Option<&str>| {
        vec![(
            CLUSTER_CONDITION_KEY.to_string(),
            crate::state::cluster_arn(region, &crate::state::cluster_name_from_reference(reference)),
        )]
    };
    // A call that acts in a cluster AND carries tags determines both: the scope it acts in and
    // the tags it asks for.
    let cluster_tagged = |reference: Option<&str>, tags: Option<&[Tag]>| {
        let mut context = cluster(reference);
        context.extend(applied_tag_conditions(tags));
        context
    };
    let carried = match operation {
        // A placement acts on the task-definition revision it runs, IN the cluster it
        // places into, and tags the task it places.
        "RunTask" => read_input::<RunTaskInput>(protocol, RUN_TASK_INPUT_SCHEMA, req)
            .map(|input| cluster_tagged(input.cluster.as_deref(), input.tags.as_deref())),
        "StartTask" => read_input::<StartTaskInput>(protocol, START_TASK_INPUT_SCHEMA, req)
            .map(|input| cluster_tagged(input.cluster.as_deref(), input.tags.as_deref())),
        // A call addressed to a TASK acts in the cluster "that hosts the task".
        "StopTask" => read_input::<StopTaskInput>(protocol, STOP_TASK_INPUT_SCHEMA, req)
            .map(|input| cluster(input.cluster.as_deref())),
        "ExecuteCommand" => {
            read_input::<ExecuteCommandInput>(protocol, EXECUTE_COMMAND_INPUT_SCHEMA, req)
                .map(|input| cluster(input.cluster.as_deref()))
        }
        // A call addressed to a SERVICE, or to one of its task sets, acts in the cluster
        // that holds the service.
        "CreateService" => {
            read_input::<CreateServiceInput>(protocol, CREATE_SERVICE_INPUT_SCHEMA, req)
                .map(|input| cluster_tagged(input.cluster.as_deref(), input.tags.as_deref()))
        }
        "UpdateService" => {
            read_input::<UpdateServiceInput>(protocol, UPDATE_SERVICE_INPUT_SCHEMA, req)
                .map(|input| cluster(input.cluster.as_deref()))
        }
        "DeleteService" => {
            read_input::<DeleteServiceInput>(protocol, DELETE_SERVICE_INPUT_SCHEMA, req)
                .map(|input| cluster(input.cluster.as_deref()))
        }
        "CreateTaskSet" => {
            read_input::<CreateTaskSetInput>(protocol, CREATE_TASK_SET_INPUT_SCHEMA, req)
                .map(|input| cluster_tagged(Some(&input.cluster), input.tags.as_deref()))
        }
        "UpdateTaskSet" => {
            read_input::<UpdateTaskSetInput>(protocol, UPDATE_TASK_SET_INPUT_SCHEMA, req)
                .map(|input| cluster(Some(&input.cluster)))
        }
        "DeleteTaskSet" => {
            read_input::<DeleteTaskSetInput>(protocol, DELETE_TASK_SET_INPUT_SCHEMA, req)
                .map(|input| cluster(Some(&input.cluster)))
        }
        "UpdateServicePrimaryTaskSet" => read_input::<UpdateServicePrimaryTaskSetInput>(
            protocol,
            UPDATE_SERVICE_PRIMARY_TASK_SET_INPUT_SCHEMA,
            req,
        )
        .map(|input| cluster(Some(&input.cluster))),
        // A call addressed to a CONTAINER INSTANCE acts in the cluster it is registered
        // with.
        "DeregisterContainerInstance" => read_input::<DeregisterContainerInstanceInput>(
            protocol,
            DEREGISTER_CONTAINER_INSTANCE_INPUT_SCHEMA,
            req,
        )
        .map(|input| cluster(input.cluster.as_deref())),
        "UpdateContainerAgent" => read_input::<UpdateContainerAgentInput>(
            protocol,
            UPDATE_CONTAINER_AGENT_INPUT_SCHEMA,
            req,
        )
        .map(|input| cluster(input.cluster.as_deref())),
        // A registration puts a container instance INTO a cluster and tags it.
        "RegisterContainerInstance" => read_input::<RegisterContainerInstanceInput>(
            protocol,
            REGISTER_CONTAINER_INSTANCE_INPUT_SCHEMA,
            req,
        )
        .map(|input| cluster_tagged(input.cluster.as_deref(), input.tags.as_deref())),
        // A LISTING reports what one cluster holds, so it too acts in the cluster its own
        // `cluster` member names.
        "ListTasks" => read_input::<ListTasksInput>(protocol, LIST_TASKS_INPUT_SCHEMA, req)
            .map(|input| cluster(input.cluster.as_deref())),
        "ListServices" => {
            read_input::<ListServicesInput>(protocol, LIST_SERVICES_INPUT_SCHEMA, req)
                .map(|input| cluster(input.cluster.as_deref()))
        }
        "ListContainerInstances" => read_input::<ListContainerInstancesInput>(
            protocol,
            LIST_CONTAINER_INSTANCES_INPUT_SCHEMA,
            req,
        )
        .map(|input| cluster(input.cluster.as_deref())),
        "ListAttributes" => {
            read_input::<ListAttributesInput>(protocol, LIST_ATTRIBUTES_INPUT_SCHEMA, req)
                .map(|input| cluster(input.cluster.as_deref()))
        }
        "ListServiceDeployments" => read_input::<ListServiceDeploymentsInput>(
            protocol,
            LIST_SERVICE_DEPLOYMENTS_INPUT_SCHEMA,
            req,
        )
        .map(|input| cluster(input.cluster.as_deref())),
        // A call addressed to the CLUSTER itself, or to a resource of the account rather than
        // of one cluster, determines no cluster key — the resource the action is taken on is
        // what the statement's `Resource` element narrows — but the tags it asks for are
        // determined by the request all the same.
        "CreateCluster" => {
            read_input::<CreateClusterInput>(protocol, CREATE_CLUSTER_INPUT_SCHEMA, req)
                .map(|input| applied_tag_conditions(input.tags.as_deref()))
        }
        "CreateCapacityProvider" => read_input::<CreateCapacityProviderInput>(
            protocol,
            CREATE_CAPACITY_PROVIDER_INPUT_SCHEMA,
            req,
        )
        .map(|input| applied_tag_conditions(input.tags.as_deref())),
        "RegisterTaskDefinition" => read_input::<RegisterTaskDefinitionInput>(
            protocol,
            REGISTER_TASK_DEFINITION_INPUT_SCHEMA,
            req,
        )
        .map(|input| applied_tag_conditions(input.tags.as_deref())),
        "TagResource" => read_input::<TagResourceInput>(protocol, TAG_RESOURCE_INPUT_SCHEMA, req)
            .map(|input| applied_tag_conditions(Some(&input.tags))),
        // A tag DELETE names keys alone, so it determines the key list and no value under it.
        "UntagResource" => {
            read_input::<UntagResourceInput>(protocol, UNTAG_RESOURCE_INPUT_SCHEMA, req)
                .map(|input| removed_tag_key_conditions(&input.tag_keys))
        }
        // Every other operation acts on the resource the action names and carries no tag, so
        // the request determines no key of this decision's (see the module docs).
        _ => None,
    };
    carried.unwrap_or_default()
}

/// The condition keys the tags a request asks Amazon ECS to APPLY publish about it: one
/// `aws:RequestTag/<key>` carrying the value the request sends under that key, and one
/// [`TAG_KEYS_CONDITION_KEY`] value per key it names — rendered by the workspace's ONE renderer
/// of that pair ([`::service_common::attached_session_tags::attached_tag_conditions`]), so the
/// context a statement over those keys is decided against is built one way whichever service
/// the statement gates.
///
/// A tag the request spells no key for publishes nothing: there is no key for a clause to be
/// written over. The first [`MAX_JUDGED_TAGS`] tags of the request publish theirs, which is
/// the longest list any operation of this service accepts.
fn applied_tag_conditions(tags: Option<&[Tag]>) -> Vec<(String, String)> {
    let applied: Vec<(String, String)> = tags
        .unwrap_or_default()
        .iter()
        .take(MAX_JUDGED_TAGS)
        .filter_map(|tag| {
            let key = tag.key.clone()?;
            Some((key, tag.value.clone().unwrap_or_default()))
        })
        .collect();
    ::service_common::attached_session_tags::attached_tag_conditions(&applied)
}

/// The same for the keys a tag DELETE removes: each publishes one
/// [`TAG_KEYS_CONDITION_KEY`] value and no `aws:RequestTag/<key>`, because no value is being
/// written under any of them.
fn removed_tag_key_conditions(tag_keys: &[String]) -> Vec<(String, String)> {
    tag_keys
        .iter()
        .take(MAX_JUDGED_TAGS)
        .map(|key| (TAG_KEYS_CONDITION_KEY.to_string(), key.clone()))
        .collect()
}

/// Whether IAM lets this request perform `operation`'s action on `resource`.
///
/// `Ok(())` for a request IAM permits and for every caller this gate does not bound (see the
/// module docs); the modelled `AccessDeniedException` otherwise. It is asked BEFORE anything
/// the request names is resolved, so a denial says nothing about what the account holds.
///
/// This service's own case of [`authorize_action`]: what it adds is the action's own name
/// ([`ACTION_PREFIX`]), so one `decide`/[`not_authorized`] pairing answers every action this
/// gate judges, and the keys such a request DECLARES it models
/// ([`PUBLISHED_CONDITION_KEYS`]) — a request of this service determines in full which tags it
/// asks for, so a clause over a tag key it names no value for is decided as absent.
pub fn authorize<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    operation: &str,
    resource: &str,
    context: &[(String, String)],
) -> Result<(), AccessDeniedException> {
    authorize_action(
        engine,
        ctx,
        &format!("{ACTION_PREFIX}:{operation}"),
        resource,
        context,
        PUBLISHED_CONDITION_KEYS,
    )
}

/// Whether IAM lets this request perform `action` — an action named IN FULL, this service's
/// own or ANOTHER service's — on `resource`.
///
/// An operation that mutates another service's resource as part of its own work needs that
/// other service's action on that resource as well, and the caller's policies are what decide
/// it: the same documents, the same evaluation and the same `(action, resource)` reading as
/// this service's own actions take, so one statement is read one way whichever service's
/// action it names. The refusal's own wording belongs to the operation that asked, which is
/// why this answers a decision rather than a sentence.
pub fn permits_action<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    action: &str,
    resource: &str,
) -> bool {
    // The caller states no condition key of its own: such a decision is about the action
    // and the resource alone, and a clause over a key nothing states grants nothing either
    // way (see the module docs).
    decide(engine, ctx, action, resource, &[], &[]).is_ok()
}

/// Whether IAM lets this request perform `action` — named IN FULL, this service's own or
/// ANOTHER service's — on `resource`, answered as the refusal a caller that may not states.
///
/// The counterpart of [`permits_action`] for an operation whose refusal is the modelled
/// `AccessDeniedException` itself: the decision, the principal it blames and the clause it
/// closes with are the ones [`authorize`] answers this service's own actions with
/// ([`not_authorized`]), so one action is worded one way whichever service publishes it.
pub fn authorize_action<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    action: &str,
    resource: &str,
    context: &[(String, String)],
    published: &[&str],
) -> Result<(), AccessDeniedException> {
    decide(engine, ctx, action, resource, context, published)
        .map_err(|refused| not_authorized(&refused.principal, action, resource, &refused.reason))
}

/// Who a decision refused, and which of IAM's rules withheld the grant.
#[derive(Debug, Clone)]
struct Refused {
    /// The principal the request speaks for, as `sts:GetCallerIdentity` reports it.
    principal: String,
    /// Why the grant was withheld, as the refusal's closing clause words it.
    reason: String,
}

/// IAM's decision about `action` on `resource` for this request: `Ok(())` for a request the
/// policies in force permit and for every caller this gate does not bound (see the module
/// docs), and the refusal otherwise.
///
/// `context` is the condition keys the request determines ([`judged_context`]), which the
/// access request carries: a clause over one of them is decided on that value, and one over
/// a key nothing states cannot be decided at all — unless the request DECLARES it models that
/// key (`published`), where absence from the context is a value the request carries none of
/// and the clause is decided as absent.
fn decide<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    action: &str,
    resource: &str,
    context: &[(String, String)],
    published: &[&str],
) -> Result<(), Refused> {
    let caller = caller(engine, ctx);
    let refused = |reason: String| {
        Err(Refused {
            principal: caller.arn.clone(),
            reason,
        })
    };
    // An identity-based document states no `Principal` element, so the decision rests on the
    // action and the resource the request addressed.
    let said = iam::identity_decision(
        &caller.documents,
        &iam::Request::new(action, resource, &[])
            .with_context(context)
            .with_published_keys(published),
    );
    // The decision is taken FIRST, so an explicit `Deny` in a document that CAN be read
    // refuses the request whatever else the principal carries — including a grant this
    // emulator cannot read, which only lifts the DEFAULT deny of a request no readable
    // statement allows (see the module docs).
    if said == Decision::Denied {
        return refused(iam::IDENTITY_POLICY_EXPLICIT_DENY.to_string());
    }
    if !(iam::is_allowed(said, Decision::NotStated) || caller.identity_is_unbounded()) {
        return refused(iam::no_identity_policy_allows(action));
    }
    // "A permissions boundary sets the maximum permissions that an identity-based policy can
    // grant" (IAM, permissions boundaries): a grant the boundary does not also allow is not a
    // permission the principal has. The account's own credential carries none.
    let Some(boundary) = caller.boundary.as_ref() else {
        return Ok(());
    };
    let reason = match iam::identity_decision(
        ::std::slice::from_ref(boundary),
        &iam::Request::new(action, resource, &[])
            .with_context(context)
            .with_published_keys(published),
    ) {
        Decision::Allowed => return Ok(()),
        // An explicit deny is a fact about the boundary document, so the refusal names it; a
        // boundary that merely states nothing withheld the grant the identity-based policies
        // gave.
        Decision::Denied => iam::PERMISSIONS_BOUNDARY_EXPLICIT_DENY.to_string(),
        Decision::NotStated => iam::no_permissions_boundary_allows(action),
    };
    refused(reason)
}

/// The refusal IAM states an authorization failure with — who was refused, which action, on
/// which resource, and which of IAM's rules refused it — as the modelled error this service
/// answers it in.
///
/// Every refusal carries the shared [`iam::not_authorized_by_identity_policy`], naming the
/// resource the request was judged against — `*` for an action IAM publishes no resource type
/// for, which is the resource such a request IS judged against — so nothing of IAM's wording is
/// spelled here and every value in the sentence comes from the request and from the stored
/// policies. The exception is the handful of actions whose refusal Amazon ECS is RECORDED
/// stating with no resource clause at all ([`RESOURCELESS_REFUSAL_ACTIONS`]).
fn not_authorized(
    principal: &str,
    action: &str,
    resource: &str,
    reason: &str,
) -> AccessDeniedException {
    let message = if RESOURCELESS_REFUSAL_ACTIONS.contains(&action) {
        format!("User: {principal} is not authorized to perform: {action} {reason}")
    } else {
        iam::not_authorized_by_identity_policy(principal, action, resource, reason)
    };
    AccessDeniedException {
        message: Some(message),
    }
}

/// WHO a request speaks for, for an operation whose own rule is about the CALLING PRINCIPAL
/// rather than about what a policy permits.
///
/// An account setting belongs to ONE principal, and whose settings a request may name is
/// stated by the member that names them ("In order to use this parameter, you must be the root
/// user, or the principal", `ListAccountSettings$principalArn`) — so such an operation has to
/// know which principal the credential the request was signed with speaks for. That is a
/// different question from what a policy PERMITS that principal: a credential nothing
/// identity-based bounds still speaks for the one principal it resolves to, and reaches that
/// principal's settings alone unless the principal it resolves to is the account's root user.
#[derive(Debug, Clone)]
pub struct CallingPrincipal {
    /// The principal's ARN: the IAM identity the credential is of
    /// ([`crate::state::account_setting_principal`]), which is what
    /// `sts:GetCallerIdentity` reports for it except for a role session, whose settings are
    /// the ROLE's.
    pub arn: String,
}

/// The principal the credential this request was signed with speaks for ([`CallingPrincipal`]).
///
/// Resolved through the same reading every authorization decision of this service is taken on
/// ([`caller`]): a session credential through STS's own store, a long-term access key through
/// the IAM user that owns it, and the account's own published credential as itself.
///
/// A credential that speaks for NOBODY — a session whose expiry has passed — is reported as the
/// principal that gate names it by ([`EXPIRED_CREDENTIAL_PRINCIPAL`]), which is no principal of
/// the account: it matches no `principalArn` a request may name, so such a request reaches no
/// principal's settings but its own. Every MUTATING operation of this service is refused for it
/// before any handler runs (an expired credential carries no identity-based document and is not
/// among the callers this gate leaves unbounded), so nothing is ever stored under it.
pub fn calling_principal<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
) -> CallingPrincipal {
    CallingPrincipal {
        // The IAM identity the credential is OF, which for a credential obtained by assuming
        // a role is that role rather than the session it minted
        // ([`crate::state::account_setting_principal`]).
        arn: crate::state::account_setting_principal(&caller(engine, ctx).arn),
    }
}

/// The principal a request speaks for, and everything the decision is made from.
#[derive(Debug, Clone, Default)]
struct Caller {
    /// The principal's ARN, as `sts:GetCallerIdentity` reports it — what a refusal names.
    arn: String,
    /// The identity-based policy documents in force on the principal.
    documents: Vec<String>,
    /// The permissions boundary in force on the principal, when it carries one whose
    /// document this emulator holds.
    boundary: Option<String>,
    /// Set when this request presents the account's own published credential, which holds no
    /// IAM policies (see the module docs).
    account_credential: bool,
    /// Set when the principal has a policy attached whose document the IAM store does not
    /// hold — an AWS-managed policy (see the module docs).
    unreadable_attachment: bool,
}

impl Caller {
    /// Whether nothing the identity-based decision found can refuse this caller once no
    /// readable document DENIES the action: the account's own credential, which holds no IAM
    /// policies, or a principal carrying a grant this emulator cannot read.
    fn identity_is_unbounded(&self) -> bool {
        self.account_credential || self.unreadable_attachment
    }

    /// Read what the IAM identity `identity_arn` names may do, through the IAM service's OWN
    /// accessors: the documents in force on it, whether it carries an attachment whose
    /// document this emulator cannot read, and the permissions boundary that caps it.
    fn read_policies_of(
        &mut self,
        store: &iam_store::ComAmazonawsIamAwsidentitymanagementv20100508State,
        identity_arn: &str,
    ) {
        if let Some(policies) = store.principal_policies(identity_arn) {
            self.documents = policies.documents;
            // An attachment the collection resolved no document for is an entry of AWS's own
            // catalog this emulator does not carry: a grant it cannot read.
            self.unreadable_attachment = !policies.uncarried.is_empty();
        }
        self.boundary = store.permissions_boundary_document(identity_arn);
    }
}

/// The principal this request speaks for, with the identity-based policies in force on it.
///
/// Resolving the caller goes through STS's own `resolve_caller`, which materialises the
/// session expiries the clock has already made due before it answers: that write is owed at
/// the same instant whether or not anybody called.
fn caller<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
) -> Caller {
    let access_key_id = ::service_common::request_access_key_id(ctx.parts());
    let identity = match sts_store::service_state(engine) {
        Some(sts) => sts_store::resolve_caller(
            &mut sts.lock(),
            &access_key_id,
            SystemTime::now(),
            ctx.credential_store(),
        ),
        // No STS store on this engine: the only identity a request can present is the
        // account's own published credential, which holds no identity policy.
        None => Ok(sts_store::ambient_identity()),
    };
    // An expired session credential speaks for nobody: it carries no document, so every
    // action it asks for is refused — and the refusal names the credential's STATE rather
    // than the key id that was presented, which this module never quotes back.
    let identity = match identity {
        Ok(identity) => identity,
        Err(expired) => {
            let _ = expired;
            return Caller {
                arn: EXPIRED_CREDENTIAL_PRINCIPAL.to_string(),
                ..Caller::default()
            };
        }
    };
    let mut caller = Caller {
        account_credential: identity.arn == sts_store::ambient_identity().arn,
        arn: identity.arn,
        ..Caller::default()
    };
    let Some(iam) = iam_store::service_state(engine) else {
        return caller;
    };
    let store = iam.lock();
    // A LONG-TERM access key: STS's store holds SESSIONS, so its answer for a key it never
    // minted is the account's ambient identity — but IAM's store maps an access key id to the
    // user that owns it (the map `iam:GetUser` resolves a caller through), so a request signed
    // with one speaks for THAT user and is judged on the user's policies. A key the IAM store
    // does not hold either really is the account's own published credential.
    if caller.account_credential {
        if let Some(user) = store
            .access_keys
            .get(&access_key_id)
            .and_then(|record| store.users.get(&record.user_key))
        {
            caller.account_credential = false;
            caller.arn = user.arn.clone();
        }
    }
    // Which IAM identity the principal's policies are held under is read through the tree's
    // shared readings of a principal ARN.
    if let Some(role_name) = ::service_common::iam_role::assumed_role_session_role_name(&caller.arn)
    {
        // An assumed-role session's permissions are the ROLE's, and the role is addressed by
        // the ARN the account holds it under — which carries its PATH, where the session ARN
        // does not.
        if let Some(role_arn) = store
            .roles
            .get(&iam_store::name_key(role_name))
            .map(|held| held.arn.clone())
        {
            caller.read_policies_of(&store, &role_arn);
        }
    } else if ::service_common::iam_role::user_name(&caller.arn).is_some() {
        // An IAM user's permissions are its own, under the ARN it was resolved by.
        let user_arn = caller.arn.clone();
        caller.read_policies_of(&store, &user_arn);
    }
    caller
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The decision one stored document reaches about an action on a resource, through the
    /// shared evaluator this gate consults.
    fn decision(document: &str, action: &str, resource: &str) -> Decision {
        iam::identity_decision(
            &[document.to_string()],
            &iam::Request::new(action, resource, &[]),
        )
    }

    /// RULE: the action this gate asks about carries this service's own prefix, so a
    /// statement scoped to this service's actions covers every operation of it and nothing
    /// outside it.
    #[test]
    fn the_action_asked_about_carries_this_services_prefix() {
        let document = r#"{"Statement":[{"Effect":"Deny","Action":"ecs:*","Resource":"*"}]}"#;
        for operation in [
            "CreateCluster",
            "DeleteCluster",
            "UpdateService",
            "RegisterTaskDefinition",
            "TagResource",
        ] {
            let action = format!("{ACTION_PREFIX}:{operation}");
            let reached = decision(document, &action, EVERY_RESOURCE);
            assert_eq!(
                reached,
                Decision::Denied,
                "case {operation:?}: expected ecs:* to deny {action}, got {reached:?}"
            );
        }
        let outside = decision(document, "eks:DescribeCluster", EVERY_RESOURCE);
        assert_eq!(
            outside,
            Decision::NotStated,
            "case \"another service\": expected ecs:* to state nothing outside this service, \
             got {outside:?}"
        );
    }

    /// RULE: an explicit `Deny` about the action is final, whatever else the principal
    /// carries, and it reaches only the action it names.
    #[test]
    fn an_explicit_deny_wins_over_a_wildcard_grant() {
        let document = r#"{"Version":"2012-10-17","Statement":[
            {"Effect":"Allow","Action":"*","Resource":"*"},
            {"Effect":"Deny","Action":["ecs:CreateCluster","ecs:DeleteCluster"],
             "Resource":"*"}]}"#;
        let resource = crate::state::cluster_arn("us-west-2", "denied");
        for operation in ["CreateCluster", "DeleteCluster"] {
            let said = decision(document, &format!("{ACTION_PREFIX}:{operation}"), &resource);
            assert_eq!(
                said,
                Decision::Denied,
                "case {operation:?}: expected the deny to win, got {said:?}"
            );
        }
        let allowed = decision(
            document,
            &format!("{ACTION_PREFIX}:CreateService"),
            &resource,
        );
        assert_eq!(
            allowed,
            Decision::Allowed,
            "case \"an action the deny does not name\": expected Allowed, got {allowed:?}"
        );
    }

    /// RULE: the refusal names the principal, the action, the resource the request addressed
    /// and which of IAM's rules refused it — every part taken from the request and the stored
    /// policies.
    #[test]
    fn the_refusal_names_the_principal_the_action_and_the_resource() {
        let principal = format!(
            "arn:aws:sts::{}:assumed-role/ecs-deployer/session-1",
            ::engine::emulator_account_id()
        );
        let action = format!("{ACTION_PREFIX}:CreateCluster");
        let resource = crate::state::cluster_arn("us-west-2", "a-cluster");
        // (case, the clause the decision closed with)
        let rows: &[(&str, String)] = &[
            (
                "an explicit deny",
                iam::IDENTITY_POLICY_EXPLICIT_DENY.to_string(),
            ),
            ("no statement at all", iam::no_identity_policy_allows(&action)),
            (
                "a permissions boundary that states nothing",
                iam::no_permissions_boundary_allows(&action),
            ),
        ];
        for (case, reason) in rows {
            let refusal = not_authorized(&principal, &action, &resource, reason);
            assert_eq!(
                refusal.message,
                Some(iam::not_authorized_by_identity_policy(
                    &principal, &action, &resource, reason
                )),
                "case {case:?}: expected IAM's wording, got {:?}",
                refusal.message
            );
        }
        // A LISTING, whose action IAM publishes no resource type for, is judged against every
        // resource and names that resource in the sentence like any other.
        let listing = format!("{ACTION_PREFIX}:ListClusters");
        let every = not_authorized(
            &principal,
            &listing,
            EVERY_RESOURCE,
            iam::IDENTITY_POLICY_EXPLICIT_DENY,
        );
        assert_eq!(
            every.message,
            Some(iam::not_authorized_by_identity_policy(
                &principal,
                &listing,
                EVERY_RESOURCE,
                iam::IDENTITY_POLICY_EXPLICIT_DENY
            )),
            "case \"a listing judged against every resource\": expected IAM's wording naming \
             that resource, got {:?}",
            every.message
        );
        // And the account-setting writes, whose refusal is RECORDED stating no resource clause
        // at all, keep that sentence.
        for action in RESOURCELESS_REFUSAL_ACTIONS {
            let refusal = not_authorized(
                &principal,
                action,
                EVERY_RESOURCE,
                iam::IDENTITY_POLICY_EXPLICIT_DENY,
            );
            assert_eq!(
                refusal.message,
                Some(format!(
                    "User: {principal} is not authorized to perform: {action} {}",
                    iam::IDENTITY_POLICY_EXPLICIT_DENY
                )),
                "case {action:?}: expected no resource clause, got {:?}",
                refusal.message
            );
        }
    }
}
