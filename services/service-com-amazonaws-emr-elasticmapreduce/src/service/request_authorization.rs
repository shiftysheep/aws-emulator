// SPDX-License-Identifier: CC0-1.0

//! Whether the IAM policies in force on the CALLER let it make the request at all — the
//! decision taken ahead of every operation, before any handler reads or writes this service's
//! store.
//!
//! Every request to an AWS service is signed, and the credential it is signed with speaks
//! for a principal: an IAM user's long-term access key, or a temporary session the token
//! service minted for a ROLE. A cluster and a Studio are RESOURCES a policy statement can be
//! written about — `arn:aws:elasticmapreduce:<region>:<account>:cluster/<id>`
//! ([`crate::state::cluster_arn`]) and `…:studio/<id>` ([`crate::state::studio_arn`]) — so a
//! request that names one is decided against that resource, not against the operation name
//! alone: a grant scoped to one cluster does not reach another, an explicit `Deny` written
//! about one Studio refuses the call, and the call then changes nothing at all.
//!
//! Three pieces, each held in exactly one place:
//!
//! 1. **who** — the principal the request's access key id speaks for, and which IAM
//!    identity's documents are in force for it: the token service's OWN resolution of both
//!    ([`sts_store::resolve_request_caller`] and [`sts_store::Caller::identity_policies_arn`],
//!    the readings `sts:GetCallerIdentity` answers from), so the principal a refusal blames is
//!    the one the caller reads back for the credentials it signed with;
//! 2. **what it may do** — the identity-based policy documents the IAM store holds for that
//!    identity, read through the IAM service's OWN accessor (`principal_policies`), where the
//!    collection rule lives — so a document `iam:PutRolePolicy` wrote takes effect on the
//!    next request and deleting it lifts it again;
//! 3. **the decision** — [`::service_common::iam_authorization`], the tree's ONE evaluation
//!    of those documents against `(action, resource, condition context)`, and the SENTENCE a
//!    refusal carries, so nothing of IAM's wording is spelled here.
//!
//! Only the store LOOKUPS live here; neither the collection nor the decision nor the wording
//! does.
//!
//! ## What each request asks for
//!
//! One request can ask for more than one thing, and IAM decides each on its own
//! ([`asked_of_the_caller`]):
//!
//! * **the operation's own action**, `elasticmapreduce:<OperationName>`
//!   ([`ACTION_PREFIX`]) — `elasticmapreduce` is this service's `arnNamespace` and its
//!   `sigv4Name` alike (`smithy_query(query="service_info")`), which is the namespace its
//!   actions are published under — taken on each resource the request's own body NAMES
//!   ([`named_resources`]): the members this API names a cluster by (`ClusterId`, the legacy
//!   surface's `JobFlowId` and its `JobFlowIds` list), the member it names a Studio by
//!   (`StudioId`), and the `ResourceId` of a tagging call, which names either ("such as a
//!   cluster or an Amazon EMR Studio", `AddTags` doc), told apart by the id prefix each
//!   resource is minted under. A request that names SEVERAL is decided against each, because
//!   a statement written about one resource is about that resource alone. A create names no
//!   resource yet, so it is decided on the resource it would MINT ([`MINTED_RESOURCE`]), with
//!   the wildcard where the id it has not been given stands;
//! * **the tagging action** ([`TAGGING_OPERATION`]) where a create carries `Tags`: writing
//!   tags through a create is still a tag write, so AWS asks for the tagging action as well
//!   as the create — a caller holding only the create would otherwise cross a tag-based
//!   permission boundary through a surface its permissions do not cover;
//! * **`iam:PassRole`** ([`PASS_ROLE_ACTION`]) on each role the request HANDS this service
//!   ([`PASSED_ROLES`]): "to pass a role to a service, a user must have permission to pass
//!   the role to the service". Without that step any caller that may create a Studio or launch
//!   a cluster could make Amazon EMR act as any role of the account.
//!
//! The decision is taken on the ARN the REQUEST carried or on the one the account holds the
//! named resource under, never on whether that resource exists: AWS authorizes a call before
//! it resolves what the call is about, which is what keeps a refused call from telling an
//! unauthorized caller whether a cluster, a Studio or a role is there.
//!
//! ## The condition context
//!
//! A statement narrowed with a `Condition` is decided on the values the call itself fixes:
//!
//! * the global `aws:ResourceTag/<key>` family ([`RESOURCE_TAG_PREFIX`]) — "compares the tag
//!   key-value pair that you specify in the policy with the key-value pair attached to the
//!   resource" (IAM, global condition context keys) — answered from the tags the addressed
//!   cluster or Studio HOLDS, the ones `RunJobFlow`, `CreateStudio` and `AddTags` wrote and
//!   `DescribeCluster`/`DescribeStudio` report. The family is PUBLISHED only for a resource
//!   this service holds a record of, whose tag set is therefore known in full; for an id it
//!   holds none under, a clause over the family stays undecided, which never grants and never
//!   weakens a deny;
//! * the global `aws:RequestTag/<key>` family ([`REQUEST_TAG_PREFIX`]) and
//!   [`TAG_KEYS_CONDITION_KEY`], the tags the REQUEST itself passes — what tag-on-create
//!   governance is written over;
//! * [`EXECUTION_ROLE_CONDITION_KEY`], the runtime role a call names, for the operations
//!   whose input models that member ([`RUNTIME_ROLE_OPERATIONS`]) — the key a grant of
//!   interactive workload submission is scoped by, so a statement about one runtime role
//!   decides a call that names it and leaves a call naming another to the default deny;
//! * [`PASSED_TO_SERVICE_CONDITION_KEY`] on an `iam:PassRole` decision, naming the service
//!   principal the role is being handed to, which is the value AWS guidance tells a caller to
//!   scope every pass with.
//!
//! ## What this decides, and what it leaves alone
//!
//! IAM's own order, in one place ([`decided`]): an explicit `Deny` about the request WINS,
//! "whatever any `Allow` says"; otherwise the call needs an `Allow` about it, and with
//! neither it falls to IAM's default deny. Either refusal is answered with this service's
//! `AccessDeniedException` ([`crate::scaffolded::AccessDeniedException`], HTTP 400) carrying
//! IAM's own sentence for that refusal, and the operation never runs.
//!
//! Nothing is refused on evidence this emulator does not have ([`Caller::is_unbounded`]):
//! a principal the IAM store holds NO readable document for — the account's own published
//! credential among them, which is also what keeps an emulated service calling this one
//! through the in-process callback from being refused — and a principal carrying an
//! attachment whose document this account does not hold (an AWS-managed policy belongs to
//! AWS) are not refused for want of a grant, because a policy set that cannot be read in full
//! is no evidence about what the principal may do. An explicit `Deny` in a document that CAN
//! be read still refuses them.
//!
//! The caller is resolved through the token service's own resolution, which first
//! materialises the session expiries the clock has already made due; that write is owed at
//! the same instant whether or not anybody called, which is why a REPORTING operation of this
//! service is decided here too.

use ::std::time::SystemTime;

use ::serde_json::Value;
use ::service_com_amazonaws_sts_awssecuritytokenservicev20110615::state as sts_store;
use ::service_common::iam_authorization::{self as iam, Decision};
use ::smithy_server_runtime::OperationContext;

/// The namespace this service's actions are published under, which is its `arnNamespace` and
/// its SigV4 signing name alike (`smithy_query(query="service_info")`).
pub const ACTION_PREFIX: &str = "elasticmapreduce";

/// The operation whose action a TAG WRITE asks for, spelled as the API name because that is
/// what [`iam::iam_action`] takes — so the action a create's tag write is decided under is
/// the one the standalone tagging operation is decided under.
const TAGGING_OPERATION: &str = "AddTags";

/// The IAM action a caller performs by handing a service a role: in IAM's own namespace
/// rather than this service's, because the resource it is performed on is the ROLE.
const PASS_ROLE_ACTION: &str = "iam:PassRole";

/// The condition key naming the service a role is being handed TO, which AWS guidance tells a
/// caller to scope every `iam:PassRole` grant with and which IAM populates from the call
/// itself rather than from the request.
const PASSED_TO_SERVICE_CONDITION_KEY: &str = "iam:PassedToService";

/// The members this API names a cluster by, as the wire spells them: the cluster-plane
/// member, the legacy job-flow surface's singular and plural members, and the resource a
/// tagging call addresses.
const CLUSTER_ID: &str = "ClusterId";
const JOB_FLOW_ID: &str = "JobFlowId";
const JOB_FLOW_IDS: &str = "JobFlowIds";
const RESOURCE_ID: &str = "ResourceId";

/// The member this API names a Studio by.
const STUDIO_ID: &str = "StudioId";

/// The member carrying the tags a request passes, and the members of one tag, as the wire
/// spells them (`smithy_query(query="shape", shape="Tag")`).
const TAGS: &str = "Tags";
const TAG_KEY: &str = "Key";
const TAG_VALUE: &str = "Value";

/// The member carrying the runtime role a call names, as the wire spells it.
const EXECUTION_ROLE_ARN: &str = "ExecutionRoleArn";

/// The global condition-key FAMILY whose values are the tags the addressed resource carries,
/// each member named after the tag key it holds.
const RESOURCE_TAG_PREFIX: &str = "aws:ResourceTag/";

/// The global condition-key FAMILY whose values are the tags the REQUEST passes: "the tag
/// key-value pair that is passed in the request" (IAM, global condition context keys).
const REQUEST_TAG_PREFIX: &str = "aws:RequestTag/";

/// The global condition key carrying the KEYS of the tags a request passes, one value per
/// key.
const TAG_KEYS_CONDITION_KEY: &str = "aws:TagKeys";

/// This service's condition key for the runtime role a call names, the one a grant of
/// interactive workload submission is scoped by.
const EXECUTION_ROLE_CONDITION_KEY: &str = "elasticmapreduce:ExecutionRoleArn";

/// The operations whose INPUT models the runtime-role member, which are the calls that fix a
/// value for [`EXECUTION_ROLE_CONDITION_KEY`].
///
/// Source: `smithy_query(query="operation", operation="AddJobFlowSteps,
/// GetClusterSessionCredentials,StartSession,GetOnClusterAppUIPresignedURL,
/// GetPersistentAppUIPresignedURL")` — the five whose input carries `ExecutionRoleArn`.
const RUNTIME_ROLE_OPERATIONS: &[&str] = &[
    "AddJobFlowSteps",
    "GetClusterSessionCredentials",
    "StartSession",
    "GetOnClusterAppUIPresignedURL",
    "GetPersistentAppUIPresignedURL",
];

/// The roles a request HANDS this service, as `(operation, member, service principal)`: the
/// member the role arrives on, and the service it is being handed to, which is the value
/// [`PASSED_TO_SERVICE_CONDITION_KEY`] carries for that pass.
///
/// Source for the members: `smithy_query(query="operation", operation="CreateStudio,
/// RunJobFlow,StartNotebookExecution")`. A Studio "assumes" its `ServiceRole` and logs its
/// users in under its `UserRole` (`CreateStudio$ServiceRole` / `$UserRole` doc); a cluster
/// runs under its `ServiceRole` and scales under its `AutoScalingRole`, while its
/// `JobFlowRole` is the EC2 instance profile its instances run under, so that one is handed
/// to Amazon EC2 ([`crate::state::INSTANCE_PROFILE_PRINCIPAL`]) while every other is handed
/// to this service itself ([`crate::state::SERVICE_PRINCIPAL`]).
pub const PASSED_ROLES: &[(&str, &str, &str)] = &[
    (
        "CreateStudio",
        "ServiceRole",
        crate::state::SERVICE_PRINCIPAL,
    ),
    (
        "CreateStudio",
        "UserRole",
        crate::state::SERVICE_PRINCIPAL,
    ),
    (
        "RunJobFlow",
        "ServiceRole",
        crate::state::SERVICE_PRINCIPAL,
    ),
    (
        "RunJobFlow",
        "AutoScalingRole",
        crate::state::SERVICE_PRINCIPAL,
    ),
    (
        "RunJobFlow",
        "JobFlowRole",
        crate::state::INSTANCE_PROFILE_PRINCIPAL,
    ),
    (
        "StartNotebookExecution",
        "ServiceRole",
        crate::state::SERVICE_PRINCIPAL,
    ),
];

/// The resource each create of this service MINTS, as the ARN tail it would carry with the
/// wildcard where the id it has not been given yet stands.
///
/// A create names no resource of this service, so this is what its own action and its tag
/// write are decided on — the KIND of resource in the Region the request was made for and the
/// account this endpoint serves.
const MINTED_RESOURCE: &[(&str, &str)] = &[
    ("CreateStudio", "studio/*"),
    ("RunJobFlow", "cluster/*"),
    ("StartNotebookExecution", "notebook-execution/*"),
    ("StartSession", "cluster/*/session/*"),
];

/// How many resources ONE request is decided against, and how many of its own tags are
/// published to that decision. CHOSEN: a bound on what deciding one request costs, above the
/// clusters a legacy job-flow call names and the tags a create carries by a wide margin.
const MAX_DECIDED_PER_REQUEST: usize = 64;

/// The sentence this service refuses `operation` with when the documents in force on the
/// caller do not let it make this request, and `None` when they do.
///
/// Each thing the request asks for is decided on its own, in the order
/// [`asked_of_the_caller`] assembles them, so the refusal is about the first one the caller
/// may not perform.
#[must_use]
pub fn authorization_refusal<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &OperationContext<'_>,
    operation: &str,
    req: &::aws_smithy_runtime_api::http::Request,
) -> Option<String> {
    let region = crate::state::request_region(ctx.parts());
    let asked = asked_of_the_caller(engine, &region, operation, req);
    if asked.is_empty() {
        return None;
    }
    let caller = caller(engine, ctx);
    // Nothing readable in force on this principal is no evidence about what it may do.
    if caller.is_unbounded() {
        return None;
    }
    let documents = iam::prepare_documents(&caller.documents);
    asked
        .iter()
        .find_map(|asked| decided(&documents, &caller.arn, asked))
}

/// IAM's own order over ONE thing a request asks for: the sentence stating the refusal it
/// reaches, and `None` for a request the documents in force allow.
///
/// An explicit `Deny` is read FIRST, so a call a document that CAN be read denies is refused
/// whatever else the principal carries; otherwise the call needs an `Allow` about it, and
/// with neither it falls to IAM's default deny — the refusal that names the action nothing
/// allowed, which is what a grant scoped to other resources or narrowed by a `Condition` the
/// request does not satisfy leaves behind.
fn decided(
    documents: &[iam::PreparedDocument],
    principal: &str,
    asked: &Asked,
) -> Option<String> {
    let request = iam::Request::new(&asked.action, &asked.resource, &[])
        .with_context(&asked.context)
        .with_published_keys(&asked.published);
    let reason = match iam::identity_decision_prepared(documents, &request) {
        Decision::Allowed => return None,
        Decision::Denied => iam::IDENTITY_POLICY_EXPLICIT_DENY.to_string(),
        Decision::NotStated => iam::no_identity_policy_allows(&asked.action),
    };
    Some(iam::not_authorized_by_identity_policy(
        principal,
        &asked.action,
        &asked.resource,
        &reason,
    ))
}

/// ONE question this gate asks IAM: the action, the ARN it is taken on, and the condition
/// context it is taken under.
///
/// The context travels with the ARN because every key in it is a fact about THIS question, so
/// the resource judged and the values a clause is compared against can never be read from two
/// different requests.
#[derive(Debug, Clone)]
struct Asked {
    /// The fully qualified IAM action asked for.
    action: String,
    /// The ARN the action is judged against.
    resource: String,
    /// The condition keys this question carries values for, as `(key, value)` pairs.
    context: Vec<(String, String)>,
    /// The condition keys the decision answers whether or not a value is carried: a key
    /// published here and absent from the context means the request carries none, where an
    /// unpublished one means this emulator does not model it, which decides nothing.
    published: Vec<&'static str>,
}

/// Everything `req` asks IAM for, in the order it is decided: the operation's own action on
/// each resource the request names (or on the one it would mint), the tagging action a create
/// carrying `Tags` performs, and the `iam:PassRole` of each role it hands this service.
///
/// `region` is the Region the request was signed for, which is the Region every ARN built
/// here names. ONE read of this service's store for the whole request, taken and given up
/// again before the operation runs, so it changes nothing a later caller sees.
fn asked_of_the_caller<Eng: Send + Sync + 'static>(
    engine: &Eng,
    region: &str,
    operation: &str,
    req: &::aws_smithy_runtime_api::http::Request,
) -> Vec<Asked> {
    let Some(body) = body_object(req) else {
        return Vec::new();
    };
    let action = iam::iam_action(ACTION_PREFIX, operation);
    let request_tags = passed_tags(&body);
    // The keys every call of this service fixes a value for: the tags it passes, and — for a
    // call whose input models the member — the runtime role it names.
    let mut call_context = request_tag_context(&request_tags);
    let mut call_published = vec![REQUEST_TAG_PREFIX, TAG_KEYS_CONDITION_KEY];
    if RUNTIME_ROLE_OPERATIONS.contains(&operation) {
        call_published.push(EXECUTION_ROLE_CONDITION_KEY);
        if let Some(role) = member(&body, EXECUTION_ROLE_ARN) {
            call_context.push((EXECUTION_ROLE_CONDITION_KEY.to_string(), role.to_string()));
        }
    }

    let mut asked: Vec<Asked> = Vec::new();
    let named = named_resources(&body);
    if named.is_empty() {
        // A create addresses no resource of this service yet: its own action is decided on
        // the resource it would mint.
        if let Some(minted) = minted_resource(region, operation) {
            asked.push(Asked {
                action: action.clone(),
                resource: minted,
                context: call_context.clone(),
                published: call_published.clone(),
            });
        }
    } else {
        for addressed in addressed_resources(engine, region, &named) {
            let mut context = call_context.clone();
            context.extend(addressed.resource_tags);
            let mut published = call_published.clone();
            published.extend(addressed.published);
            asked.push(Asked {
                action: action.clone(),
                resource: addressed.arn,
                context,
                published,
            });
        }
    }

    // Writing tags through a create is a tag write, so the create asks for the tagging
    // action as well — on the resource it would mint, which is what it is writing them onto.
    if !request_tags.is_empty() {
        if let Some(minted) = minted_resource(region, operation) {
            asked.push(Asked {
                action: iam::iam_action(ACTION_PREFIX, TAGGING_OPERATION),
                resource: minted,
                context: call_context.clone(),
                published: call_published.clone(),
            });
        }
    }

    // Each role the request hands over is a pass of its own, decided on that role's ARN. A
    // member carrying no value hands nothing over, so there is no pass to decide.
    for (member_name, principal) in handed_roles(operation) {
        let Some(role) = member(&body, member_name).map(str::trim).filter(|role| !role.is_empty())
        else {
            continue;
        };
        asked.push(Asked {
            action: PASS_ROLE_ACTION.to_string(),
            resource: role_arn(role),
            context: vec![(
                PASSED_TO_SERVICE_CONDITION_KEY.to_string(),
                principal.to_string(),
            )],
            published: vec![PASSED_TO_SERVICE_CONDITION_KEY],
        });
    }
    asked
}

/// The role members `operation` hands this service, with the service principal each is handed
/// to ([`PASSED_ROLES`]).
fn handed_roles(operation: &str) -> impl Iterator<Item = (&'static str, &'static str)> + '_ {
    PASSED_ROLES
        .iter()
        .filter(move |(named_operation, _, _)| *named_operation == operation)
        .map(|(_, member, principal)| (*member, *principal))
}

/// The ARN `iam:PassRole` is decided on for the role `value` names: the value itself where it
/// already is an IAM role ARN, and otherwise the ARN this account holds a role of that NAME
/// under — the form the EMR surfaces that take a role by name are written in.
fn role_arn(value: &str) -> String {
    if ::service_common::iam_role::is_role_arn(value) {
        return value.to_string();
    }
    ::engine::emulator_arn("iam", "", &format!("role/{value}"))
}

/// The ARN the create `operation` is decided on, or `None` for an operation that mints no
/// resource of this service ([`MINTED_RESOURCE`]).
fn minted_resource(region: &str, operation: &str) -> Option<String> {
    let tail = MINTED_RESOURCE
        .iter()
        .find(|(named_operation, _)| *named_operation == operation)
        .map(|(_, tail)| *tail)?;
    Some(::engine::emulator_arn(
        crate::state::ARN_VENDOR,
        region,
        tail,
    ))
}

/// A resource one request names, as the decision needs it: the ARN IAM judges the action
/// against, and the condition keys that resource answers.
#[derive(Debug, Clone)]
struct Addressed {
    /// The ARN IAM judges the action against.
    arn: String,
    /// The tags the resource HOLDS, as `aws:ResourceTag/<key>` pairs.
    resource_tags: Vec<(String, String)>,
    /// The condition keys the decision answers whether or not a value is carried, which is
    /// the resource-tag family for a resource this service holds a record of and nothing for
    /// an id it holds none under (see the module docs).
    published: Vec<&'static str>,
}

/// One resource a request names: which kind it is, and the id it was named by.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Named {
    /// Whether the id names a cluster or a Studio.
    kind: Kind,
    /// The id itself, as the request spelled it.
    id: String,
}

/// The kinds of resource of this service a request addresses by id.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// A cluster, the resource the job-flow surface and the cluster plane name.
    Cluster,
    /// An EMR Studio.
    Studio,
}

impl Kind {
    /// The prefix an id of this kind is minted under.
    fn id_prefix(self) -> &'static str {
        match self {
            Self::Cluster => crate::state::CLUSTER_ID_PREFIX,
            Self::Studio => crate::state::STUDIO_ID_PREFIX,
        }
    }

    /// The ARN a resource of this kind has in `region` when this account holds no record of
    /// it under `id`.
    fn arn(self, region: &str, id: &str) -> String {
        match self {
            Self::Cluster => crate::state::cluster_arn(region, id),
            Self::Studio => crate::state::studio_arn(region, id),
        }
    }
}

/// The resources `named` as IAM judges an action on them: the ARN each resource itself carries
/// and the tags it holds, read from this service's own store, and the ARN the id would have in
/// the Region the request was signed for — with no tags read — for an id this account holds no
/// resource under.
fn addressed_resources<Eng: Send + Sync + 'static>(
    engine: &Eng,
    region: &str,
    named: &[Named],
) -> Vec<Addressed> {
    let held = crate::state::service_state(engine);
    let store = held.as_ref().map(|state| state.lock());
    named
        .iter()
        .map(|named| {
            // A tag stored with no value carries the empty one, which is the value every
            // read of it reports.
            let held = store.as_ref().and_then(|store| match named.kind {
                Kind::Cluster => store.clusters.get(&named.id).map(|cluster| {
                    (
                        cluster.arn.clone(),
                        resource_tag_context(cluster.tags.iter().map(|tag| {
                            (tag.key.clone(), tag.value.clone().unwrap_or_default())
                        })),
                    )
                }),
                Kind::Studio => store.studios.get(&named.id).map(|studio| {
                    (
                        studio
                            .studio_arn
                            .clone()
                            .unwrap_or_else(|| named.kind.arn(region, &named.id)),
                        resource_tag_context(studio.tags.iter().flatten().map(|tag| {
                            (tag.key.clone(), tag.value.clone().unwrap_or_default())
                        })),
                    )
                }),
            });
            match held {
                Some((arn, resource_tags)) => Addressed {
                    arn,
                    resource_tags,
                    published: vec![RESOURCE_TAG_PREFIX],
                },
                None => Addressed {
                    arn: named.kind.arn(region, &named.id),
                    resource_tags: Vec::new(),
                    published: Vec::new(),
                },
            }
        })
        .collect()
}

/// The tags a resource holds as the condition context it answers: one
/// `aws:ResourceTag/<key>` entry per tag, skipping a tag stored under no key at all.
fn resource_tag_context(
    tags: impl Iterator<Item = (Option<String>, String)>,
) -> Vec<(String, String)> {
    tags.filter_map(|(key, value)| Some((format!("{RESOURCE_TAG_PREFIX}{}", key?), value)))
        .collect()
}

/// The tags the REQUEST passes as the condition context they answer: one
/// `aws:RequestTag/<key>` entry per tag, and one [`TAG_KEYS_CONDITION_KEY`] value per key.
fn request_tag_context(tags: &[(String, String)]) -> Vec<(String, String)> {
    let mut context: Vec<(String, String)> = Vec::with_capacity(tags.len() * 2);
    for (key, value) in tags {
        context.push((format!("{REQUEST_TAG_PREFIX}{key}"), value.clone()));
        context.push((TAG_KEYS_CONDITION_KEY.to_string(), key.clone()));
    }
    context
}

/// The tags `body` passes, as `(key, value)` pairs in the order it spells them: a tag
/// submitted without a `Value` passes the empty one, which is the value the resource then
/// holds under that key.
fn passed_tags(body: &Value) -> Vec<(String, String)> {
    let Some(tags) = body.get(TAGS).and_then(Value::as_array) else {
        return Vec::new();
    };
    tags.iter()
        .filter_map(|tag| {
            let key = tag.get(TAG_KEY).and_then(Value::as_str)?;
            let value = tag.get(TAG_VALUE).and_then(Value::as_str).unwrap_or_default();
            Some((key.to_string(), value.to_string()))
        })
        .take(MAX_DECIDED_PER_REQUEST)
        .collect()
}

/// The resources a request's own body names, in the order it names them and without repeating
/// one it names twice.
fn named_resources(body: &Value) -> Vec<Named> {
    let mut named: Vec<Named> = Vec::new();
    for member_name in [CLUSTER_ID, JOB_FLOW_ID] {
        if let Some(id) = member(body, member_name) {
            take(&mut named, Kind::Cluster, id, false);
        }
    }
    if let Some(cluster_ids) = body.get(JOB_FLOW_IDS).and_then(Value::as_array) {
        for cluster_id in cluster_ids.iter().filter_map(Value::as_str) {
            take(&mut named, Kind::Cluster, cluster_id, false);
        }
    }
    if let Some(studio_id) = member(body, STUDIO_ID) {
        take(&mut named, Kind::Studio, studio_id, false);
    }
    // The resource a tagging call addresses is a cluster or a Studio ("such as a cluster or an
    // Amazon EMR Studio", `AddTags` doc), told apart by the id prefix each resource is minted
    // under.
    if let Some(resource_id) = member(body, RESOURCE_ID) {
        for kind in [Kind::Cluster, Kind::Studio] {
            take(&mut named, kind, resource_id, true);
        }
    }
    named
}

/// One member of the request body read as the string it carries, `None` for a member the body
/// does not carry or carries no string under.
fn member<'a>(body: &'a Value, member_name: &str) -> Option<&'a str> {
    body.get(member_name).and_then(Value::as_str)
}

/// The body of one awsJson1_1 request as the object it is, `None` for a body that is not
/// readable as one — which names no resource this decision can read.
///
/// The body is this service's one protocol (`smithy_query(query="service_info")`:
/// awsJson1_1).
fn body_object(req: &::aws_smithy_runtime_api::http::Request) -> Option<Value> {
    let body = req.body().bytes()?;
    let document = ::serde_json::from_slice::<Value>(body).ok()?;
    document.is_object().then_some(document)
}

/// Keep `id` as a resource of `kind` this request names, unless it is already there or the
/// request has named as many as one request is decided against
/// ([`MAX_DECIDED_PER_REQUEST`]).
///
/// A value carrying characters no id of this service is drawn from names no resource this
/// service could hold ([`crate::state::is_minted_id_shaped`] is the one reading of that
/// class, which every id of this service is drawn from), so there is no resource to judge an
/// action on; `prefixed` additionally holds the value to the prefix that kind's ids are minted
/// under, for a member that names resources of more than one type.
fn take(named: &mut Vec<Named>, kind: Kind, id: &str, prefixed: bool) {
    if id.is_empty() || !crate::state::is_minted_id_shaped(id) {
        return;
    }
    if prefixed && !id.starts_with(kind.id_prefix()) {
        return;
    }
    let held = Named {
        kind,
        id: id.to_string(),
    };
    if named.len() < MAX_DECIDED_PER_REQUEST && !named.contains(&held) {
        named.push(held);
    }
}

/// The principal a request speaks for, and the documents the decision is made from.
#[derive(Debug, Clone, Default)]
struct Caller {
    /// The principal's ARN, as `sts:GetCallerIdentity` reports it — what a refusal names.
    arn: String,
    /// The identity-based policy documents in force on the principal.
    documents: Vec<String>,
    /// Set when the principal carries an attachment whose document this account does not
    /// hold, so what that attachment grants cannot be read here.
    unreadable_attachment: bool,
}

impl Caller {
    /// Whether nothing readable in force on this caller can refuse it once no document
    /// DENIES the request: a principal the IAM store holds no document for, and one carrying
    /// a grant this emulator cannot read (see the module docs).
    fn is_unbounded(&self) -> bool {
        self.documents.is_empty() || self.unreadable_attachment
    }
}

/// The principal this request speaks for, with the identity-based policies in force on it.
///
/// The IAM guard is taken and given up again around the session registry's rather than held
/// across it, so no request holds the two at once.
fn caller<Eng: Send + Sync + 'static>(engine: &Eng, ctx: &OperationContext<'_>) -> Caller {
    let access_key_id = ::service_common::request_access_key_id(ctx.parts());
    let iam_state = sts_store::iam_state(engine);
    // A LONG-TERM access key speaks for the IAM user that holds it, and a key IAM holds no
    // record of is the account's own published credential — the identity service's own reading
    // of both.
    let long_term = match &iam_state {
        Some(iam) => sts_store::long_term_identity(Some(&iam.lock()), &access_key_id),
        None => sts_store::ambient_identity(),
    };
    let (arn, policies_arn) = match sts_store::service_state(engine) {
        Some(sts) => {
            let resolved = {
                let mut sessions = sts.lock();
                sts_store::resolve_request_caller(
                    &mut sessions,
                    &access_key_id,
                    SystemTime::now(),
                    ctx.credential_store(),
                    long_term,
                )
            };
            match resolved {
                Ok(resolved) => (
                    resolved.identity.arn.clone(),
                    resolved.identity_policies_arn().to_string(),
                ),
                // An expired session credential speaks for nobody, so it carries no document
                // to refuse on — and in the assembled emulator the layer that authenticates a
                // request refuses it before any handler runs. The key it presented is not
                // quoted back: this module echoes no value of the request.
                Err(_) => return Caller::default(),
            }
        }
        // No session registry on this engine: the only identity a request can present is a
        // long-term one.
        None => (long_term.arn.clone(), long_term.arn),
    };
    let mut caller = Caller {
        arn,
        documents: Vec::new(),
        unreadable_attachment: false,
    };
    let Some(iam) = &iam_state else {
        return caller;
    };
    if let Some(policies) = iam.lock().principal_policies(&policies_arn) {
        caller.documents = policies.documents;
        // An attachment the collection resolved no document for is an entry of AWS's own
        // catalog this emulator does not carry: a grant it cannot read.
        caller.unreadable_attachment = !policies.uncarried.is_empty();
    }
    caller
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One row of the request-tag table: the case, the body, and the `(key, value)` context
    /// its tags answer.
    type TagRow = (&'static str, Value, Vec<(&'static str, &'static str)>);

    /// One row of the asked-for table: the case, the operation, the body, and the
    /// `(action, resource)` pairs that request asks IAM for.
    type AskedRow = (&'static str, &'static str, Value, Vec<(String, String)>);

    /// One awsJson1_1 request carrying `body`.
    fn request(body: Value) -> ::aws_smithy_runtime_api::http::Request {
        let built = ::http::Request::builder()
            .method("POST")
            .uri("/")
            .body(::aws_smithy_types::body::SdkBody::from(
                ::serde_json::to_vec(&body).expect("the body serializes"),
            ))
            .expect("a well-formed request");
        ::aws_smithy_runtime_api::http::Request::try_from(built)
            .expect("the runtime request builds")
    }

    /// The ids `body` names, each rendered as `<kind>:<id>` so a row reads as the request
    /// spells it.
    fn named_as_text(body: Value) -> Vec<String> {
        named_resources(&body)
            .into_iter()
            .map(|named| {
                let kind = match named.kind {
                    Kind::Cluster => "cluster",
                    Kind::Studio => "studio",
                };
                format!("{kind}:{}", named.id)
            })
            .collect()
    }

    /// RULE: the resources a request is decided against are the ones its own body names, under
    /// each member this API names a cluster or a Studio by — and nothing else.
    #[test]
    fn the_resources_a_request_names_are_read_off_its_own_body() {
        // (case, body, the resources the request names)
        let rows: Vec<(&str, Value, Vec<&str>)> = vec![
            (
                "the cluster-plane member",
                ::serde_json::json!({"ClusterId": "j-ONE"}),
                vec!["cluster:j-ONE"],
            ),
            (
                "the legacy singular member",
                ::serde_json::json!({"JobFlowId": "j-TWO"}),
                vec!["cluster:j-TWO"],
            ),
            (
                "the legacy plural member",
                ::serde_json::json!({"JobFlowIds": ["j-ONE", "j-TWO"]}),
                vec!["cluster:j-ONE", "cluster:j-TWO"],
            ),
            (
                "one cluster named twice",
                ::serde_json::json!({"ClusterId": "j-ONE", "JobFlowIds": ["j-ONE"]}),
                vec!["cluster:j-ONE"],
            ),
            (
                "the Studio member",
                ::serde_json::json!({"StudioId": "es-STUDIO"}),
                vec!["studio:es-STUDIO"],
            ),
            (
                "a tagging call addressing a cluster",
                ::serde_json::json!({"ResourceId": "j-THREE"}),
                vec!["cluster:j-THREE"],
            ),
            (
                "a tagging call addressing a Studio",
                ::serde_json::json!({"ResourceId": "es-STUDIO"}),
                vec!["studio:es-STUDIO"],
            ),
            (
                "a request naming no resource at all",
                ::serde_json::json!({"InstanceGroups": [{"InstanceGroupId": "ig-ONE"}]}),
                vec![],
            ),
            (
                "an id no resource could be minted under",
                ::serde_json::json!({"ClusterId": "arn:aws:elasticmapreduce:::cluster/j-ONE"}),
                vec![],
            ),
            (
                "an empty cluster id",
                ::serde_json::json!({"ClusterId": ""}),
                vec![],
            ),
        ];
        for (case, body, expected) in rows {
            let named = named_as_text(body);
            assert_eq!(
                named,
                expected
                    .iter()
                    .map(|id| (*id).to_string())
                    .collect::<Vec<String>>(),
                "case {case:?}: expected {expected:?}, got {named:?}"
            );
        }
    }

    /// RULE: the action asked about is `elasticmapreduce:<OperationName>`, so a statement
    /// naming the operation's own action is about the call and one naming another is not.
    #[test]
    fn the_action_is_this_services_namespace_and_the_operation_name() {
        let action = iam::iam_action(ACTION_PREFIX, "ModifyInstanceGroups");
        assert_eq!(
            action, "elasticmapreduce:ModifyInstanceGroups",
            "case the action of ModifyInstanceGroups: got {action:?}"
        );
    }

    /// RULE: a create is decided on the resource it would MINT — this service's namespace, the
    /// request's Region, this endpoint's account and the wildcard where the id it has not been
    /// given yet stands — whichever kind of resource it mints.
    #[test]
    fn a_create_is_decided_on_the_kind_of_resource_it_mints() {
        let account = ::engine::emulator_account_id();
        for region in ["us-west-2", "eu-central-1"] {
            for (operation, tail) in MINTED_RESOURCE {
                let minted = minted_resource(region, operation);
                let expected = format!("arn:aws:elasticmapreduce:{region}:{account}:{tail}");
                assert_eq!(
                    minted,
                    Some(expected.clone()),
                    "case {operation:?} in {region:?}: expected {expected:?}, got {minted:?}"
                );
            }
        }
        let names_none = minted_resource("us-west-2", "DescribeCluster");
        assert_eq!(
            names_none, None,
            "case \"an operation that mints no resource\": expected no minted ARN, got \
             {names_none:?}"
        );
    }

    /// RULE: `iam:PassRole` is decided on the role's own ARN — the value as sent where it
    /// already is one, and otherwise the ARN this account holds a role of that name under.
    #[test]
    fn a_pass_is_decided_on_the_roles_own_arn() {
        let account = ::engine::emulator_account_id();
        // (case, the value the request carried, the ARN the pass is decided on)
        let rows = [
            (
                "a role named by its ARN",
                format!("arn:aws:iam::{account}:role/EMR_DefaultRole"),
                format!("arn:aws:iam::{account}:role/EMR_DefaultRole"),
            ),
            (
                "a role under a path",
                format!("arn:aws:iam::{account}:role/emr/Studio"),
                format!("arn:aws:iam::{account}:role/emr/Studio"),
            ),
            (
                "a role named by its name",
                "EMR_DefaultRole".to_string(),
                format!("arn:aws:iam::{account}:role/EMR_DefaultRole"),
            ),
        ];
        for (case, value, expected) in rows {
            let decided = role_arn(&value);
            assert_eq!(
                decided, expected,
                "case {case:?}: expected {expected:?}, got {decided:?}"
            );
        }
    }

    /// RULE: a request's own `Tags` are published to the decision as `aws:RequestTag/<key>`
    /// and `aws:TagKeys`, and a tag passed without a value passes the empty one — so
    /// tag-on-create governance is decided on what the request carries.
    #[test]
    fn the_tags_a_request_passes_are_published_to_the_decision() {
        // (case, body, the context the tags answer)
        let rows: Vec<TagRow> = vec![
            (
                "no tags at all",
                ::serde_json::json!({"Name": "a studio"}),
                vec![],
            ),
            (
                "one tag",
                ::serde_json::json!({"Tags": [{"Key": "env", "Value": "dev"}]}),
                vec![("aws:RequestTag/env", "dev"), ("aws:TagKeys", "env")],
            ),
            (
                "a tag passed without a value",
                ::serde_json::json!({"Tags": [{"Key": "env"}]}),
                vec![("aws:RequestTag/env", ""), ("aws:TagKeys", "env")],
            ),
            (
                "two tags",
                ::serde_json::json!({"Tags": [
                    {"Key": "env", "Value": "dev"},
                    {"Key": "team", "Value": "data"}
                ]}),
                vec![
                    ("aws:RequestTag/env", "dev"),
                    ("aws:TagKeys", "env"),
                    ("aws:RequestTag/team", "data"),
                    ("aws:TagKeys", "team"),
                ],
            ),
        ];
        for (case, body, expected) in rows {
            let context = request_tag_context(&passed_tags(&body));
            let expected: Vec<(String, String)> = expected
                .iter()
                .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
                .collect();
            assert_eq!(
                context, expected,
                "case {case:?}: expected {expected:?}, got {context:?}"
            );
        }
    }

    /// RULE: IAM's order over one question — an explicit `Deny` refuses whatever an `Allow`
    /// says, an `Allow` about the request serves it, and a request no statement is about
    /// falls to the default deny, each worded in IAM's own sentence.
    #[test]
    fn the_decision_follows_iams_order_and_is_worded_in_iams_sentence() {
        let principal = "arn:aws:iam::000000000000:user/least-privilege";
        let cluster = "arn:aws:elasticmapreduce:us-west-2:000000000000:cluster/j-ONE";
        let other = "arn:aws:elasticmapreduce:us-west-2:000000000000:cluster/j-TWO";
        let action = iam::iam_action(ACTION_PREFIX, "AddJobFlowSteps");
        let allow = |resource: &str| {
            format!(
                r#"{{"Statement":[{{"Effect":"Allow","Action":"{action}","Resource":"{resource}"}}]}}"#
            )
        };
        let deny = |resource: &str| {
            format!(
                r#"{{"Statement":[{{"Effect":"Deny","Action":"{action}","Resource":"{resource}"}}]}}"#
            )
        };
        // (case, the documents in force, the reason the decision states)
        let rows: Vec<(&str, Vec<String>, Option<String>)> = vec![
            ("a grant naming this very cluster", vec![allow(cluster)], None),
            (
                "a grant naming every resource",
                vec![allow("*")],
                None,
            ),
            (
                "a grant scoped to another cluster",
                vec![allow(other)],
                Some(iam::no_identity_policy_allows(&action)),
            ),
            (
                "a grant of another action only",
                vec![allow(cluster).replace(&action, "elasticmapreduce:DescribeCluster")],
                Some(iam::no_identity_policy_allows(&action)),
            ),
            (
                "an explicit deny beside a grant of everything",
                vec![allow("*"), deny(cluster)],
                Some(iam::IDENTITY_POLICY_EXPLICIT_DENY.to_string()),
            ),
        ];
        for (case, documents, expected_reason) in rows {
            let asked = Asked {
                action: action.clone(),
                resource: cluster.to_string(),
                context: Vec::new(),
                published: Vec::new(),
            };
            let stated = decided(&iam::prepare_documents(&documents), principal, &asked);
            let expected = expected_reason.map(|reason| {
                iam::not_authorized_by_identity_policy(principal, &action, cluster, &reason)
            });
            assert_eq!(
                stated, expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }

    /// RULE: the runtime role a call names is published to the decision under this service's
    /// own condition key, for the operations whose input models that member — so a statement
    /// narrowed by it is decided on the role the request carried.
    #[test]
    fn the_runtime_role_a_call_names_is_published_to_the_decision() {
        let role = "arn:aws:iam::000000000000:role/Runtime";
        let body = ::serde_json::json!({"ClusterId": "j-ONE", "ExecutionRoleArn": role});
        // (case, the operation, whether the key carries the role)
        let rows = [
            ("a step submission", "AddJobFlowSteps", true),
            ("a session credential mint", "GetClusterSessionCredentials", true),
            ("an operation that models no runtime role", "DescribeCluster", false),
        ];
        for (case, operation, carries) in rows {
            let asked = asked_of_the_caller(&(), "us-west-2", operation, &request(body.clone()));
            let first = asked.first().expect("the cluster is decided");
            let published = first
                .published
                .contains(&EXECUTION_ROLE_CONDITION_KEY);
            let value = first
                .context
                .iter()
                .any(|(key, held)| key == EXECUTION_ROLE_CONDITION_KEY && held == role);
            assert_eq!(
                (published, value),
                (carries, carries),
                "case {case:?}: expected the key published and valued {carries}, got \
                 published {published} and valued {value}"
            );
        }
    }

    /// RULE: one request asks for everything it does: the operation's own action on what it
    /// addresses or would mint, the tagging action where it passes tags, and `iam:PassRole`
    /// on every role it hands this service.
    #[test]
    fn a_request_asks_for_every_action_it_performs() {
        let account = ::engine::emulator_account_id();
        let service_role = format!("arn:aws:iam::{account}:role/EMRStudio");
        let user_role = format!("arn:aws:iam::{account}:role/EMRStudioUser");
        // (case, operation, body, the (action, resource) pairs the request asks for)
        let rows: Vec<AskedRow> = vec![
            (
                "a tagged Studio create naming two roles",
                "CreateStudio",
                ::serde_json::json!({
                    "ServiceRole": service_role,
                    "UserRole": user_role,
                    "Tags": [{"Key": "env", "Value": "dev"}],
                }),
                vec![
                    (
                        "elasticmapreduce:CreateStudio".to_string(),
                        format!("arn:aws:elasticmapreduce:us-west-2:{account}:studio/*"),
                    ),
                    (
                        "elasticmapreduce:AddTags".to_string(),
                        format!("arn:aws:elasticmapreduce:us-west-2:{account}:studio/*"),
                    ),
                    ("iam:PassRole".to_string(), service_role.clone()),
                    ("iam:PassRole".to_string(), user_role.clone()),
                ],
            ),
            (
                "an untagged Studio create naming one role",
                "CreateStudio",
                ::serde_json::json!({"ServiceRole": service_role}),
                vec![
                    (
                        "elasticmapreduce:CreateStudio".to_string(),
                        format!("arn:aws:elasticmapreduce:us-west-2:{account}:studio/*"),
                    ),
                    ("iam:PassRole".to_string(), service_role.clone()),
                ],
            ),
            (
                "a Studio delete",
                "DeleteStudio",
                ::serde_json::json!({"StudioId": "es-ONE"}),
                vec![(
                    "elasticmapreduce:DeleteStudio".to_string(),
                    format!("arn:aws:elasticmapreduce:us-west-2:{account}:studio/es-ONE"),
                )],
            ),
            (
                "a step submission",
                "AddJobFlowSteps",
                ::serde_json::json!({"JobFlowId": "j-ONE"}),
                vec![(
                    "elasticmapreduce:AddJobFlowSteps".to_string(),
                    format!("arn:aws:elasticmapreduce:us-west-2:{account}:cluster/j-ONE"),
                )],
            ),
            (
                "a reporting call that names nothing of this service",
                "ListClusters",
                ::serde_json::json!({}),
                vec![],
            ),
        ];
        for (case, operation, body, expected) in rows {
            let asked: Vec<(String, String)> =
                asked_of_the_caller(&(), "us-west-2", operation, &request(body))
                    .into_iter()
                    .map(|asked| (asked.action, asked.resource))
                    .collect();
            assert_eq!(
                asked, expected,
                "case {case:?}: expected {expected:?}, got {asked:?}"
            );
        }
    }
}
