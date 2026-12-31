// SPDX-License-Identifier: CC0-1.0

//! The gateway's INSTANCE authorization, and which of a request's own values its refusal
//! precedes.
//!
//! RULE, as the recorded data-plane responses of this service show it: a call addressed to
//! a resource inside an AWS Supply Chain instance is answered in this order —
//!
//! 1. the request's members are held to the constraints the
//!    model declares for them, and a value outside one is `ValidationException` (HTTP 400)
//!    naming that member. An `instanceId` or an `executionId` outside the modelled `UUID`
//!    form is refused here: a value that is not of the form the service MINTS names nothing
//!    it could authorize or look up. On the DATA LAKE routes the resource NAME labels are
//!    held here too, which is what their recorded refusals show: a dataset listing whose
//!    `namespace` label is outside that shape's expression is refused about that member even
//!    when the `instanceId` it carries names no instance of the account;
//! 2. the addressed INSTANCE is authorized, and an `instanceId` that names no instance of
//!    the calling account is `AccessDeniedException` (HTTP 403) carrying the sentence the API
//!    SERVING the route states for that refusal — the data lake's own fixed sentence
//!    ([`crate::state::DATA_LAKE_INSTANCE_DENIAL_MESSAGE`], asked through
//!    [`data_lake_instance_refusal`]) on the data-lake routes, the data-integration sentence
//!    naming the `instanceId` and the account
//!    ([`crate::state::instance_authorization_failure_message`], asked through
//!    [`instance_refusal`]) on the rest, and the ARN-addressed form of it
//!    ([`crate::state::resource_authorization_failure_message`]) on the tagging routes, which
//!    address their resource by a `resourceArn` rather than by an `instanceId`;
//! 3. on the DATA-INTEGRATION routes, only INSIDE an authorized instance is a resource NAME
//!    held to its own constraint. A
//!    name addresses a resource WITHIN the instance, so it is only meaningful once the
//!    instance is — which is why a caller naming no instance of its account is told that,
//!    and not told to correct a resource name in a request that could not have been served
//!    either way;
//! 4. LAST come the rules a handler itself states about the request — the ones the model
//!    does not express, so no boundary walk can have applied them (a required member the
//!    model declares optional, a configuration a declared type needs, a page size the model's
//!    `@range` understates, a resume key an opaque token carries). Each of them is asked only
//!    once the call's ADDRESS has
//!    resolved: after step 2, and after whichever container the URI addresses the resource
//!    inside of (an instance's namespace, an instance's flow) is known to be one this data
//!    lake holds. A caller whose address names nothing is told THAT, not told to correct a
//!    value of a request that could not have been served either way.
//!
//! The recorded refusals of the flow-execution routes pin both halves of that order for the
//! data-integration API: a call
//! carrying a malformed `executionId` is refused about that member, while a call whose
//! `flowName` is outside its modelled expression and whose `instanceId` names no instance of
//! the account is refused as the authorization failure — the flow name is never mentioned.
//! Both the single-run read and the listing of a flow's runs are recorded answering that
//! way, so the order holds for that whole API rather than for one route. The data lake is
//! recorded answering the mirror image: its dataset listing refuses a `namespace` outside the
//! modelled expression about THAT member, for an `instanceId` naming no instance of the
//! account — so on that API every modelled constraint of the request, name labels included,
//! is judged at the boundary, before step 2. Which is why which labels a route holds back is
//! a property of the API serving it ([`NAME_LABELS_KEPT_OFF_THE_WALK`]) rather than of
//! whether the URI carries a name at all.
//!
//! A call that WRITES is answered by one further rule, which is about the addressed
//! INSTANCE rather than about anything the request carries: an accepted deletion does not
//! remove an instance, it owes its removal, and from that instant the instance and
//! everything addressed by it is leaving the store — so a write addressed to an instance
//! whose deletion has been accepted is refused by the instance's state machine
//! ([`instance_mutation_refusal`], `ValidationException`) rather than served and then
//! discarded. It is asked once every value of the request that can be judged without
//! reading the store has been judged — a caller whose request is itself invalid is told
//! that, exactly as the boundary walk would have told it — and before the handler looks the
//! addressed resource up, so a refused write touches nothing. Reads are not gated on it at
//! all: that an instance settling its deletion stays READABLE, with the resources addressed
//! by it, is what makes that state observable.
//!
//! WHAT LIVES HERE is step 2 for the whole instance-scoped surface — the predicate every
//! instance-scoped handler asks ([`instance_refusal`] and its data-lake sibling
//! [`data_lake_instance_refusal`]), which decides whether the addressed
//! instance is one of this account's and states the sentence the refusal carries — and
//! step 3 for every route that judges a resource NAME label after it: the
//! constraint the label is held to once the instance is authorized
//! ([`ResourceNameConstraint`]), and the clause it is refused with
//! ([`resource_name_refusal`]). The boundary walk runs BEFORE any handler
//! (`vendor/smithy-server-runtime/src/operation.rs`: deserialize -> validate -> handle), so
//! a member it validates can never be refused after the store is read; every such label is
//! therefore kept off that walk (`skip_validation` on the input type of each of those
//! routes, e.g. [`crate::ops::types::GetDataIntegrationFlowInput`] and
//! [`crate::ops::types::GetDataIntegrationFlowExecutionInput`]) and held to the same
//! constraint here instead. The CLAUSE and the envelope are the ones every constraint
//! refusal of this service states ([`super::validation`]), so moving WHEN the label is
//! judged does not change what a caller is told when it is — the clause still names the
//! member as the request spells it, which is why the refusal takes that path as an argument.
//!
//! Moving a label off that walk must not cost the caller the label's CLAUSE either. A request
//! breaking a held-back label AND a member the walk still judges is refused by that walk, so
//! the handler that would have stated the label's clause never runs; the clause is therefore
//! RESTORED into that refusal, by the layer every operation of this service is served behind
//! ([`super::modelled_patterns`]), which states it together with the walk's own clauses in the
//! order the model declares the members. Which labels a route holds back, and the constraint
//! each is held to, is [`name_labels_kept_off_the_walk`]. A request whose ONLY invalid values
//! are those labels is not refused there at all — it is handed on, so the addressed instance is
//! authorized before they are judged, which is the order this module exists for.
//!
//! The routes this covers are the DATA-INTEGRATION ones that ask step 2 and address a
//! resource of the authorized instance BY NAME, each holding back exactly the name labels ITS
//! OWN URI carries: the four data-integration flow routes and the two flow-execution routes
//! (`DataIntegrationFlowName`). Every one of them asks step 2, so every one of them judges
//! its name labels after it. A route whose only labels are identifiers the service mints (an
//! `instanceId`, an `executionId`, an `eventId`) has no name to hold back, and a DATA-LAKE
//! route keeps its name labels ON the walk, so it holds none back either; that each row of
//! the census below lists exactly the name labels the model's own `@http` URI spells for that
//! route is held by
//! [`tests::every_route_holds_back_exactly_the_name_labels_its_own_uri_carries`], that every
//! data-lake route's name labels are judged by the walk instead by
//! [`tests::every_data_lake_name_label_is_judged_by_the_boundary_walk`], and that no other
//! route this model publishes carries a name label at all by
//! [`tests::a_route_whose_uri_names_no_resource_holds_nothing_back`].
//!
//! The TAGGING routes address their resource by an `AscResourceArn` rather than by URI
//! labels, and an ARN of this service spells the instance the resource lives in — so they
//! ask the same step 2 about that instance ([`arn_instance_refusal`]) before they look the
//! addressed resource up, which is what makes a tag call and a read of the same resource
//! report one refusal. Because the ARN is the whole address, that step covers an ARN naming
//! the instance ITSELF and one naming nothing this account holds: those routes report the
//! authorization outcome about the `resourceArn`, and confirm the existence of a resource
//! only INSIDE an instance this account holds.
//!
//! A route carrying SEVERAL name labels judges them together ([`resource_name_refusals`]),
//! in the order the model declares its members, so a request breaking more than one of them
//! is refused with the same clauses in the same envelope the boundary walk would have
//! produced for it.

use ::smithy_server_runtime::{Violation, ViolationKind};

use crate::state::ComAmazonawsSupplychainGalaxypublicapigatewayState;

/// The sentence an instance-scoped call of the DATA-INTEGRATION API is refused with when its
/// `instanceId` names no
/// instance of the calling account, or `None` for a call whose addressed instance IS one of
/// this account's.
///
/// This is step 2 of the order above, asked by every instance-scoped handler of that API
/// before it looks the addressed resource up. The store is the only thing consulted: an
/// instance this account holds is exactly an entry of
/// [`ComAmazonawsSupplychainGalaxypublicapigatewayState::instances`], whose records are all
/// owned by the one account this emulator serves — so a well-formed `instanceId` with no
/// entry is a caller naming an instance that does not exist or is not its own, which is the
/// refusal this sentence states ([`crate::state::instance_authorization_failure_message`]).
///
/// The error VARIANT stays with the caller, because the variant is the operation's own
/// (`AccessDeniedException` of that operation's modelled error enum); what is shared is the
/// decision and the sentence, so no handler can drift from either.
pub(crate) fn instance_refusal(
    store: &ComAmazonawsSupplychainGalaxypublicapigatewayState,
    instance_id: &str,
) -> Option<String> {
    if holds_instance(store, instance_id) {
        return None;
    }
    Some(crate::state::instance_authorization_failure_message(
        instance_id,
    ))
}

/// The same step 2 for a route of the DATA LAKE API: the sentence that API refuses a call
/// whose `instanceId` names no instance of the calling account with, or `None` for a call
/// whose addressed instance IS one of this account's.
///
/// The DECISION is the one above — the store holds an instance of this account under that id,
/// or it does not — and only the sentence differs, because the denial is worded by the API
/// serving the route ([`crate::state::DATA_LAKE_INSTANCE_DENIAL_MESSAGE`]). Asked by every
/// data-lake handler, so the namespace and dataset routes state one sentence between them.
pub(crate) fn data_lake_instance_refusal(
    store: &ComAmazonawsSupplychainGalaxypublicapigatewayState,
    instance_id: &str,
) -> Option<String> {
    if holds_instance(store, instance_id) {
        return None;
    }
    Some(crate::state::DATA_LAKE_INSTANCE_DENIAL_MESSAGE.to_string())
}

/// Whether `instance_id` names an instance of this account — the one decision every form of
/// step 2 above makes, whichever sentence the API serving the route states for it.
fn holds_instance(
    store: &ComAmazonawsSupplychainGalaxypublicapigatewayState,
    instance_id: &str,
) -> bool {
    store.instances.contains_key(instance_id)
}

/// The same step 2, for a call that addresses its resource by ARN rather than by an
/// `instanceId` label: the sentence it is refused with when the ARN names no resource of an
/// instance of the calling account, or `None` when there is nothing to refuse about the
/// instance.
///
/// An `AscResourceArn` of this service spells the instance the resource lives in
/// ([`crate::state::tagged_resource`]), so a call carrying one is addressed to a resource
/// inside an instance exactly as an instance-scoped route is, and the order above is the
/// same: the instance is authorized before the resource within it is looked up. Which is
/// why a namespace, dataset or flow ARN under an instance the store does not hold is the
/// authorization failure, not the namespace's, the dataset's or the flow's own not-found.
///
/// The ARN is the WHOLE address of such a call, so this step covers two further ARNs the
/// instance-scoped routes have no form of: one naming the INSTANCE ITSELF, whose existence is
/// the very question the authorization answers, and one this service can read no resource of
/// this account out of at all ([`crate::state::tagged_resource`] reads none) — an ARN of
/// another account, or one whose resource portion names no resource kind this service mints.
/// Both are refused here, because the sentence these routes state is about the `resourceArn`
/// naming nothing of this account's ([`crate::state::resource_authorization_failure_message`])
/// and covers exactly that. What stays a not-found is a resource missing INSIDE an instance
/// this account holds: existence is reported only where the caller's own instance is the one
/// addressed.
pub(crate) fn arn_instance_refusal(
    store: &ComAmazonawsSupplychainGalaxypublicapigatewayState,
    resource_arn: &str,
) -> Option<String> {
    let names_an_instance_of_this_account = match crate::state::tagged_resource(resource_arn) {
        Some(
            crate::state::TaggedResource::Instance(instance_id)
            | crate::state::TaggedResource::Namespace((instance_id, _))
            | crate::state::TaggedResource::Dataset((instance_id, _, _))
            | crate::state::TaggedResource::Flow((instance_id, _)),
        ) => holds_instance(store, &instance_id),
        None => false,
    };
    if names_an_instance_of_this_account {
        return None;
    }
    Some(crate::state::resource_authorization_failure_message(
        resource_arn,
    ))
}

/// The sentence a call that asks to WRITE state addressed by an instance is refused with
/// when a deletion of that instance has already been accepted, or `None` when it has not —
/// and `None` as well for an `instanceId` the store holds no instance for, whose refusal is
/// the authorization step's ([`instance_refusal`]) and is asked before this one.
///
/// This is the instance's STATE MACHINE, asked by every handler that writes state addressed
/// by an instance — a namespace, a dataset, a flow, an event, or the tags any of them and
/// the instance itself carries. It is a different refusal from the authorization failure,
/// because the instance DOES exist: what refused the call is the state the instance is in
/// ([`crate::state::INSTANCE_NOT_ACTIVE_MESSAGE`], `ValidationException`, HTTP 400), the
/// one sentence this service states for a call that asks to mutate an instance which is not
/// `Active`.
///
/// The rule it states is one rule for the whole surface: an accepted deletion does not
/// remove an instance, it OWES its removal
/// ([`crate::state::InstanceRecord::is_settling_deletion`]), and from that instant the
/// instance and everything addressed by it is on its way out of the store
/// ([`crate::state::ComAmazonawsSupplychainGalaxypublicapigatewayState::remove_instance`]) —
/// so a write served inside that window would be reported to its caller as a success and
/// then thrown away by the clock, with nothing the caller did removing it. Reads are NOT
/// gated on it: the instance and the resources addressed by it stay readable throughout the
/// window, which is what makes `Deleting` an observable state at all.
///
/// The instance's OWN members are held to MORE than this: `UpdateInstance` serves a
/// mutation of them only while the instance is `Active`, so it refuses while the instance is
/// still initializing too. That stricter half stays in that handler, because what it is
/// about is the instance's own state machine rather than the state addressed BY the
/// instance: an instance that is still being built already holds a data lake a caller can
/// write into, and nothing written into it is lost — whereas nothing written into an
/// instance whose deletion was accepted survives.
///
/// The sentence and the decision live here so no handler can drift from either; the error
/// VARIANT stays with the caller, because the variant is the operation's own
/// (`ValidationException` of that operation's modelled error enum).
pub(crate) fn instance_mutation_refusal(
    store: &ComAmazonawsSupplychainGalaxypublicapigatewayState,
    instance_id: &str,
) -> Option<String> {
    if !store.instances.get(instance_id)?.is_settling_deletion() {
        return None;
    }
    Some(crate::state::INSTANCE_NOT_ACTIVE_MESSAGE.to_string())
}

/// The same state machine, for a write that addresses its resource by ARN rather than by an
/// `instanceId` label: the sentence it is refused with when a deletion of the instance the
/// ARN names, or of the instance the resource it names lives in, has already been accepted.
///
/// An `AscResourceArn` of this service spells the instance the resource lives in
/// ([`crate::state::tagged_resource`]), so a tag write carried by one is a write addressed
/// to that instance exactly as an instance-scoped route is. Unlike the authorization step
/// ([`arn_instance_refusal`]), an ARN naming the INSTANCE ITSELF is gated here too: the
/// instance is then the resource the write addresses, and its tags are its own state, which
/// goes with it when the deletion settles. An ARN this service mints no resource kind for
/// names no instance to ask about, so there is nothing to refuse here and the caller keeps
/// its not-found.
pub(crate) fn arn_instance_mutation_refusal(
    store: &ComAmazonawsSupplychainGalaxypublicapigatewayState,
    resource_arn: &str,
) -> Option<String> {
    let instance_id = match crate::state::tagged_resource(resource_arn)? {
        crate::state::TaggedResource::Instance(instance_id) => instance_id,
        crate::state::TaggedResource::Namespace((instance_id, _))
        | crate::state::TaggedResource::Dataset((instance_id, _, _))
        | crate::state::TaggedResource::Flow((instance_id, _)) => instance_id,
    };
    instance_mutation_refusal(store, &instance_id)
}

/// The modelled constraint a resource NAME label is held to once its instance is
/// authorized: the published `@length` bounds and the `@pattern` of the string shape the
/// label targets.
///
/// Stated here because the member schema of a route whose name label is kept off the
/// boundary walk does not carry the traits that walk reads any more;
/// [`tests::every_stated_constraint_is_the_one_the_model_declares`] holds each constraint
/// below against the generated schema of a REPORTED shape that binds the same target and
/// does carry them, so a model refresh cannot move a constraint without failing that test.
#[derive(Debug, Clone, Copy)]
pub(crate) struct ResourceNameConstraint {
    /// The published minimum length of the shape.
    min_length: i64,
    /// The published maximum length of the shape.
    max_length: i64,
    /// The expression the shape declares, as the model writes it — anchors included. The
    /// CHECK uses it as written; the clause that quotes it is the one place the anchors are
    /// dropped (see [`super::validation`]).
    pattern: &'static str,
}

/// `DataIntegrationFlowName`, the shape every flow name of this service targets — the `name`
/// label of the four flow routes and the `flowName` label of the two flow-execution routes
/// (`smithy_query(query="shape", shape="DataIntegrationFlowName", model_path="services/service-com-amazonaws-supplychain-galaxypublicapigateway/smithy-model/com-amazonaws-supplychain-galaxypublicapigateway.json")`:
/// `@length(min: 1, max: 256)` with `@pattern`).
pub(crate) const DATA_INTEGRATION_FLOW_NAME: ResourceNameConstraint = ResourceNameConstraint {
    min_length: 1,
    max_length: 256,
    pattern: "^[A-Za-z0-9-]+$",
};

/// `DataLakeNamespaceName`, the shape the `name` label of the four data-lake namespace
/// routes and the `namespace` label of the five data-lake dataset routes target (the same
/// query with `shape="DataLakeNamespaceName"`: `@length(min: 1, max: 50)` with `@pattern`).
pub(crate) const DATA_LAKE_NAMESPACE_NAME: ResourceNameConstraint = ResourceNameConstraint {
    min_length: 1,
    max_length: 50,
    pattern: "^[a-z0-9_]+$",
};

/// `DataLakeDatasetName`, the shape the `name` label of the four single-dataset data-lake
/// routes targets (the same query with `shape="DataLakeDatasetName"`:
/// `@length(min: 1, max: 75)` with `@pattern`).
pub(crate) const DATA_LAKE_DATASET_NAME: ResourceNameConstraint = ResourceNameConstraint {
    min_length: 1,
    max_length: 75,
    pattern: "^[a-z0-9_]+$",
};

/// One name label a route carries: the constraint its shape declares, the member path the
/// REQUEST spells it at, and the value the caller sent.
pub(crate) type NameLabel<'a> = (&'a ResourceNameConstraint, &'a str, &'a str);

impl ResourceNameConstraint {
    /// Whether `name` is a value the shape ADMITS: inside its published bounds and matched by
    /// its published expression.
    ///
    /// The same judgement [`resource_name_refusal`] refuses a label with, asked as a
    /// predicate — so nothing that has to RECOGNISE a name of one of these shapes restates
    /// the bounds or the expression. What needs it is a name that arrives INSIDE an opaque
    /// value rather than as a member of its own: the resume key a paginated listing's
    /// `nextToken` carries ([`crate::state::PageTokenEnvelope`]), which no boundary walk and
    /// no label check ever sees.
    pub(crate) fn admits(&self, name: &str) -> bool {
        let mut violations: Vec<Violation> = Vec::new();
        name_violations(self, "", name, &mut violations);
        violations.is_empty()
    }
}

/// The `ValidationException` message a resource name outside `constraint` is refused with,
/// or `None` for a name the shape admits.
///
/// Reached by each instance-scoped handler whose URI carries a name label, AFTER it has
/// authorized the addressed instance, which is the whole point of the ordering above.
/// `path` is the member path the label sits at, as the REQUEST spells that member (`name` on
/// the flow, namespace and dataset routes, `flowName` on the flow-execution routes,
/// `namespace` on the dataset routes), so the clause names the member the caller sent
/// whatever moved WHEN it is judged. The constraints are
/// taken in the order the framework's own leaf walk takes them — `@length` before
/// `@pattern` — and EVERY one the value fails is reported, in that order, so a name refused
/// here carries exactly the clauses the boundary would have produced for it and the envelope
/// counts them the same way ([`super::validation::envelope`], the one envelope every
/// constraint refusal of this service is carried in).
pub(crate) fn resource_name_refusal(
    constraint: &ResourceNameConstraint,
    path: &str,
    name: &str,
) -> Option<String> {
    resource_name_refusals(&[(constraint, path, name)])
}

/// The `ValidationException` message the name labels of ONE request are refused with when
/// any of them is outside the shape it targets, or `None` when every one of them is admitted.
///
/// The same step 3 as [`resource_name_refusal`], for a route whose URI carries more than one
/// name label — a data-lake dataset, addressed by the namespace it lives in AND its own name.
/// Every label is judged and EVERY violation is reported, in the order the labels are listed
/// (the order the model declares the members), so one envelope counts the clauses exactly as
/// the boundary walk's would have for the same request.
pub(crate) fn resource_name_refusals(labels: &[NameLabel<'_>]) -> Option<String> {
    let mut violations: Vec<Violation> = Vec::new();
    for (constraint, path, name) in labels {
        name_violations(constraint, path, name, &mut violations);
    }
    super::validation::envelope(&violations)
}

/// Every modelled constraint `name` breaks, appended to `violations` in the order the
/// framework's own leaf walk takes them — `@length` before `@pattern` — so a label refused
/// here carries exactly the clauses the boundary would have produced for it.
fn name_violations(
    constraint: &ResourceNameConstraint,
    path: &str,
    name: &str,
    violations: &mut Vec<Violation>,
) {
    // `@length` on a string counts characters, the way the framework's walk counts them.
    let length = i64::try_from(name.chars().count()).unwrap_or(i64::MAX);
    if length < constraint.min_length {
        violations.push(at(path, ViolationKind::MinLength(constraint.min_length)));
    } else if length > constraint.max_length {
        violations.push(at(path, ViolationKind::MaxLength(constraint.max_length)));
    }
    // The expression is a SEPARATE constraint, judged whatever the length did — as the walk
    // judges it — so a name that breaks both is refused about both.
    if !::service_common::unapplied_patterns::modelled_pattern_admits(constraint.pattern, name) {
        violations.push(at(
            path,
            ViolationKind::Pattern(constraint.pattern.to_string()),
        ));
    }
}

/// One violation of `kind` at the `path` label, as the framework's walk reports one: the
/// member path it sits at, and no value — this service's refusals state the member and the
/// requirement alone (see [`super::validation`]).
fn at(path: &str, kind: ViolationKind) -> Violation {
    Violation {
        path: path.to_string(),
        kind,
        value: None,
        sensitive: false,
    }
}

/// The name labels of ONE route that are kept off the boundary walk, in the order the model
/// declares those members: the member path the REQUEST spells each label at, and the
/// constraint the shape it targets declares.
pub(crate) type HeldBackNameLabels = &'static [(&'static str, &'static ResourceNameConstraint)];

/// One route whose name labels are kept off the boundary walk: the modelled operation name,
/// its input schema, and those labels.
type HeldBackRoute = (
    &'static str,
    &'static ::aws_smithy_schema::Schema,
    HeldBackNameLabels,
);

/// Every route of this service whose resource NAME labels are judged AFTER the addressed
/// instance is authorized, and so kept off the boundary walk (`skip_validation` on its input
/// type) — the data-integration routes the module header lists, each with the labels its URI
/// carries. A DATA LAKE route is not among them: that API judges its name labels at the
/// boundary ([`DATA_LAKE_NAME_LABELS_ON_THE_WALK`]).
///
/// This is what lets the clauses of those labels be restored into a refusal that happens
/// before any handler runs ([`name_label_violations`]): the walk cannot state a constraint
/// that is not on the schema it reads, so the ones taken off it are named here instead. Each
/// row is held against its own input schema by
/// [`tests::every_restored_label_is_one_the_boundary_walk_does_not_judge`], so a label that
/// got its traits back cannot stay listed here.
const NAME_LABELS_KEPT_OFF_THE_WALK: &[HeldBackRoute] = &[
    (
        "CreateDataIntegrationFlow",
        crate::ops::types::CREATE_DATA_INTEGRATION_FLOW_INPUT_SCHEMA,
        &[("name", &DATA_INTEGRATION_FLOW_NAME)],
    ),
    (
        "GetDataIntegrationFlow",
        crate::ops::types::GET_DATA_INTEGRATION_FLOW_INPUT_SCHEMA,
        &[("name", &DATA_INTEGRATION_FLOW_NAME)],
    ),
    (
        "UpdateDataIntegrationFlow",
        crate::ops::types::UPDATE_DATA_INTEGRATION_FLOW_INPUT_SCHEMA,
        &[("name", &DATA_INTEGRATION_FLOW_NAME)],
    ),
    (
        "DeleteDataIntegrationFlow",
        crate::ops::types::DELETE_DATA_INTEGRATION_FLOW_INPUT_SCHEMA,
        &[("name", &DATA_INTEGRATION_FLOW_NAME)],
    ),
    (
        "GetDataIntegrationFlowExecution",
        crate::ops::types::GET_DATA_INTEGRATION_FLOW_EXECUTION_INPUT_SCHEMA,
        &[("flowName", &DATA_INTEGRATION_FLOW_NAME)],
    ),
    (
        "ListDataIntegrationFlowExecutions",
        crate::ops::types::LIST_DATA_INTEGRATION_FLOW_EXECUTIONS_INPUT_SCHEMA,
        &[("flowName", &DATA_INTEGRATION_FLOW_NAME)],
    ),
];

/// Every DATA LAKE route of this service, with the resource NAME labels its own URI carries:
/// the labels the boundary walk judges, so a request breaking one is refused about that member
/// before the addressed instance is authorized at all.
///
/// They are listed — rather than left implicit in the absence of a row above — because that is
/// the half of the order this model cannot state: nothing on a generated schema says which API
/// serves a route. Each row is held against its own input schema by
/// [`tests::every_data_lake_name_label_is_judged_by_the_boundary_walk`], so a label taken off
/// that walk again cannot stay listed here.
#[cfg(test)]
const DATA_LAKE_NAME_LABELS_ON_THE_WALK: &[HeldBackRoute] = &[
    (
        "CreateDataLakeNamespace",
        crate::ops::types::CREATE_DATA_LAKE_NAMESPACE_INPUT_SCHEMA,
        &[("name", &DATA_LAKE_NAMESPACE_NAME)],
    ),
    (
        "GetDataLakeNamespace",
        crate::ops::types::GET_DATA_LAKE_NAMESPACE_INPUT_SCHEMA,
        &[("name", &DATA_LAKE_NAMESPACE_NAME)],
    ),
    (
        "UpdateDataLakeNamespace",
        crate::ops::types::UPDATE_DATA_LAKE_NAMESPACE_INPUT_SCHEMA,
        &[("name", &DATA_LAKE_NAMESPACE_NAME)],
    ),
    (
        "DeleteDataLakeNamespace",
        crate::ops::types::DELETE_DATA_LAKE_NAMESPACE_INPUT_SCHEMA,
        &[("name", &DATA_LAKE_NAMESPACE_NAME)],
    ),
    (
        "ListDataLakeDatasets",
        crate::ops::types::LIST_DATA_LAKE_DATASETS_INPUT_SCHEMA,
        &[("namespace", &DATA_LAKE_NAMESPACE_NAME)],
    ),
    (
        "CreateDataLakeDataset",
        crate::ops::types::CREATE_DATA_LAKE_DATASET_INPUT_SCHEMA,
        &[
            ("namespace", &DATA_LAKE_NAMESPACE_NAME),
            ("name", &DATA_LAKE_DATASET_NAME),
        ],
    ),
    (
        "GetDataLakeDataset",
        crate::ops::types::GET_DATA_LAKE_DATASET_INPUT_SCHEMA,
        &[
            ("namespace", &DATA_LAKE_NAMESPACE_NAME),
            ("name", &DATA_LAKE_DATASET_NAME),
        ],
    ),
    (
        "UpdateDataLakeDataset",
        crate::ops::types::UPDATE_DATA_LAKE_DATASET_INPUT_SCHEMA,
        &[
            ("namespace", &DATA_LAKE_NAMESPACE_NAME),
            ("name", &DATA_LAKE_DATASET_NAME),
        ],
    ),
    (
        "DeleteDataLakeDataset",
        crate::ops::types::DELETE_DATA_LAKE_DATASET_INPUT_SCHEMA,
        &[
            ("namespace", &DATA_LAKE_NAMESPACE_NAME),
            ("name", &DATA_LAKE_DATASET_NAME),
        ],
    ),
];

/// The name labels `operation` keeps off the boundary walk, empty for an operation that keeps
/// none — every operation whose URI carries no resource name, and every one whose labels the
/// walk still judges.
pub(crate) fn name_labels_kept_off_the_walk(operation: &str) -> HeldBackNameLabels {
    for (named, _, labels) in NAME_LABELS_KEPT_OFF_THE_WALK {
        if *named == operation {
            return labels;
        }
    }
    &[]
}

/// Every constraint the held-back `labels` of one request break, as the violations a refusal
/// states a clause per — empty when every one of them is admitted, and empty for a label the
/// request did not carry a value for.
///
/// `submitted` is the (member path, value) pairs the request itself carried
/// ([`::service_common::validation::submitted_request_leaves`]), so the value judged here is
/// the one the handler would have judged, and the clauses are the ones
/// [`resource_name_refusals`] would have stated for it: the same constraint, at the same member
/// path, in the same order ([`name_violations`]).
///
/// A request the codec could build no input from — a body it cannot open, or one omitting a
/// `@required` member — carries no such pairs, so nothing is judged here and the clauses that
/// walk states for it stand alone. That is the shared collecting walk's own boundary, shared by
/// every class of constraint judged outside it.
pub(crate) fn name_label_violations(
    labels: HeldBackNameLabels,
    submitted: &[(String, String)],
) -> Vec<Violation> {
    let mut violations: Vec<Violation> = Vec::new();
    for (path, constraint) in labels {
        let Some((_, value)) = submitted.iter().find(|(at, _)| at == path) else {
            continue;
        };
        name_violations(constraint, path, value, &mut violations);
    }
    violations
}

#[cfg(test)]
mod tests {
    use ::aws_smithy_schema_server::constraints::{LengthTrait, PatternTrait};

    use super::*;

    /// The member of a shape the service REPORTS whose schema still carries the modelled
    /// traits: a route whose name label is kept off the boundary walk no longer has them on
    /// its own input schema, while the shape its answer carries binds the same member name
    /// to the same string shape and does carry them.
    fn reported_member(
        schema: &'static ::aws_smithy_schema::Schema,
        member_name: &str,
    ) -> &'static ::aws_smithy_schema::Schema {
        schema
            .members()
            .iter()
            .copied()
            .find(|member| member.member_name() == Some(member_name))
            .unwrap_or_else(|| panic!("the reported shape declares a {member_name} member"))
    }

    /// RULE: every label whose clauses this module restores into a pre-handler refusal is
    /// really one the boundary walk does not judge — its member carries neither of the
    /// constraint traits that walk reads — so a restored clause can never be a second
    /// statement of one the walk already made.
    ///
    /// One row per route that keeps a name label off the walk, each held against THAT
    /// operation's own input schema, so a label that got its traits back (or a member path
    /// the input does not declare) fails here.
    #[test]
    fn every_restored_label_is_one_the_boundary_walk_does_not_judge() {
        for (operation, schema, labels) in NAME_LABELS_KEPT_OFF_THE_WALK {
            assert!(
                !labels.is_empty(),
                "case {operation:?}: a listed route carries at least one held-back label"
            );
            for (path, _) in *labels {
                let case = format!("{operation}${path}");
                let member = reported_member(schema, path);
                let judged = member.traits().is_some_and(|traits| {
                    traits.get(&LengthTrait::TRAIT_ID).is_some()
                        || traits.get(&PatternTrait::TRAIT_ID).is_some()
                });
                assert!(
                    !judged,
                    "case {case:?}: expected a member kept off the boundary walk, got one \
                     carrying its constraint traits"
                );
            }
        }
    }

    /// The URI labels of this service that identify a resource without NAMING one: the
    /// values the service itself mints for a caller to address a resource by — an instance,
    /// a flow run, an event and an import job — rather than a name a caller chose. A route
    /// whose only labels are these holds nothing back, because there is no resource name in
    /// its URI to judge after the instance is authorized.
    ///
    /// Nothing on a generated schema tells a minted identifier from a name, so this list is
    /// stated here and belongs with the routes of this model: a refresh that publishes a
    /// route addressed by a new minted identifier adds it here, and one that publishes a new
    /// resource name leaves it alone.
    const MINTED_IDENTIFIER_LABELS: &[&str] = &["instanceId", "executionId", "eventId", "jobId"];

    /// The `@httpLabel` placeholders of one route's URI, in the order the model's own `@http`
    /// pattern spells them: each `{member}` segment of that pattern's path, with the braces
    /// and a greedy `+` dropped, and the query literal a pattern may pin left out of it.
    fn uri_labels(schema: &'static ::aws_smithy_schema::Schema) -> Vec<String> {
        let binding = schema.http().expect("the route publishes its @http binding");
        let uri = binding.uri();
        // Only the pattern's PATH carries labels; a query literal a pattern pins selects
        // between routes sharing a path and names no member.
        let path = uri.split_once('?').map_or(uri, |(path, _)| path);
        path.split('/')
            .filter_map(|segment| {
                let label = segment.strip_prefix('{')?.strip_suffix('}')?;
                Some(label.trim_end_matches('+').to_string())
            })
            .collect()
    }

    /// RULE: a route holds back exactly the resource NAME labels its own URI carries — every
    /// label of its `@http` pattern that is not an identifier this service mints
    /// ([`MINTED_IDENTIFIER_LABELS`]), in the order that pattern spells them — so the census
    /// can neither claim a label a route's URI does not address its resource by nor drop one
    /// it does.
    ///
    /// One row per listed route, so the cases span both name-label member paths the
    /// data-integration URIs spell (`name` on the flow routes, `flowName` on the
    /// flow-execution ones). The expectation is read
    /// off the generated schema of THAT operation, so a model refresh that moves a label fails
    /// here rather than leaving the census behind.
    #[test]
    fn every_route_holds_back_exactly_the_name_labels_its_own_uri_carries() {
        for (operation, schema, labels) in NAME_LABELS_KEPT_OFF_THE_WALK {
            let carried: Vec<String> = uri_labels(schema)
                .into_iter()
                .filter(|label| !MINTED_IDENTIFIER_LABELS.contains(&label.as_str()))
                .collect();
            let held: Vec<String> = labels
                .iter()
                .map(|(path, _)| (*path).to_string())
                .collect();
            assert_eq!(
                held, carried,
                "case {operation:?}: expected the name labels this route's URI carries \
                 ({carried:?}), got {held:?}"
            );
            // The same census, asked the way every caller of this module asks it.
            let answered: Vec<String> = name_labels_kept_off_the_walk(operation)
                .iter()
                .map(|(path, _)| (*path).to_string())
                .collect();
            assert_eq!(
                answered, carried,
                "case {operation:?}: expected the reader to answer the labels this route's \
                 URI carries ({carried:?}), got {answered:?}"
            );
        }
    }

    /// RULE: a DATA LAKE route's resource NAME labels are judged by the boundary walk — its
    /// member carries the constraint traits that walk reads, and the route holds nothing back —
    /// so a request breaking one is refused about that member before the addressed instance is
    /// authorized at all, which is the order that API is recorded answering in.
    ///
    /// One row per data-lake route, each held against THAT operation's own input schema, and
    /// the rows span both label counts a data-lake URI carries: the namespace routes and the
    /// dataset listing carry one name, the four addressing a single dataset carry the namespace
    /// they live in beside the dataset's own name.
    #[test]
    fn every_data_lake_name_label_is_judged_by_the_boundary_walk() {
        for (operation, schema, labels) in DATA_LAKE_NAME_LABELS_ON_THE_WALK {
            let carried: Vec<String> = uri_labels(schema)
                .into_iter()
                .filter(|label| !MINTED_IDENTIFIER_LABELS.contains(&label.as_str()))
                .collect();
            let listed: Vec<String> = labels.iter().map(|(path, _)| (*path).to_string()).collect();
            assert_eq!(
                listed, carried,
                "case {operation:?}: expected the name labels this route's URI carries \
                 ({carried:?}), got {listed:?}"
            );
            for (path, constraint) in *labels {
                let case = format!("{operation}${path}");
                let member = reported_member(schema, path);
                let traits = member
                    .traits()
                    .unwrap_or_else(|| panic!("case {case:?}: expected a member the walk judges"));
                let length = traits
                    .get(&LengthTrait::TRAIT_ID)
                    .and_then(|held| held.as_any().downcast_ref::<LengthTrait>())
                    .copied();
                assert_eq!(
                    length.map(|length| (length.min, length.max)),
                    Some((Some(constraint.min_length), Some(constraint.max_length))),
                    "case {case:?}: expected the walk to judge the modelled @length, got \
                     {length:?}"
                );
                let pattern = traits
                    .get(&PatternTrait::TRAIT_ID)
                    .and_then(|held| held.as_any().downcast_ref::<PatternTrait>())
                    .map(|declared| declared.regex);
                assert_eq!(
                    pattern,
                    Some(constraint.pattern),
                    "case {case:?}: expected the walk to judge the modelled @pattern, got \
                     {pattern:?}"
                );
            }
            let held = name_labels_kept_off_the_walk(operation);
            assert!(
                held.is_empty(),
                "case {operation:?}: expected no held-back label, got {held:?}"
            );
        }
    }

    /// The label an ARN-addressed route carries: a whole `AscResourceArn`, which SPELLS the
    /// instance the resource lives in rather than naming a resource of an instance already
    /// addressed, so those routes ask step 2 through [`arn_instance_refusal`] and hold no name
    /// label back.
    const ARN_LABEL: &str = "resourceArn";

    /// Every route of this service NEITHER table lists, with its own input schema: the
    /// routes addressed only by identifiers the service mints and the three addressed by an
    /// `AscResourceArn`.
    const ROUTES_OUTSIDE_THE_CENSUS: &[(&str, &::aws_smithy_schema::Schema)] = &[
        ("CreateInstance", crate::ops::types::CREATE_INSTANCE_INPUT_SCHEMA),
        ("GetInstance", crate::ops::types::GET_INSTANCE_INPUT_SCHEMA),
        ("UpdateInstance", crate::ops::types::UPDATE_INSTANCE_INPUT_SCHEMA),
        ("DeleteInstance", crate::ops::types::DELETE_INSTANCE_INPUT_SCHEMA),
        ("ListInstances", crate::ops::types::LIST_INSTANCES_INPUT_SCHEMA),
        (
            "CreateBillOfMaterialsImportJob",
            crate::ops::types::CREATE_BILL_OF_MATERIALS_IMPORT_JOB_INPUT_SCHEMA,
        ),
        (
            "GetBillOfMaterialsImportJob",
            crate::ops::types::GET_BILL_OF_MATERIALS_IMPORT_JOB_INPUT_SCHEMA,
        ),
        (
            "SendDataIntegrationEvent",
            crate::ops::types::SEND_DATA_INTEGRATION_EVENT_INPUT_SCHEMA,
        ),
        (
            "GetDataIntegrationEvent",
            crate::ops::types::GET_DATA_INTEGRATION_EVENT_INPUT_SCHEMA,
        ),
        (
            "ListDataIntegrationEvents",
            crate::ops::types::LIST_DATA_INTEGRATION_EVENTS_INPUT_SCHEMA,
        ),
        (
            "ListDataIntegrationFlows",
            crate::ops::types::LIST_DATA_INTEGRATION_FLOWS_INPUT_SCHEMA,
        ),
        (
            "ListDataLakeNamespaces",
            crate::ops::types::LIST_DATA_LAKE_NAMESPACES_INPUT_SCHEMA,
        ),
        ("TagResource", crate::ops::types::TAG_RESOURCE_INPUT_SCHEMA),
        ("UntagResource", crate::ops::types::UNTAG_RESOURCE_INPUT_SCHEMA),
        (
            "ListTagsForResource",
            crate::ops::types::LIST_TAGS_FOR_RESOURCE_INPUT_SCHEMA,
        ),
    ];

    /// RULE, the other direction of the one above: a route holds a name label back only
    /// because its URI carries one, so every route whose URI carries NO resource name — one
    /// addressed solely by identifiers the service mints, or by a whole `AscResourceArn` —
    /// holds nothing back, and the census enumerates every route of this model that does.
    ///
    /// The rows are every route neither table above lists, so the three tests together hold
    /// all 30
    /// routes this model publishes against their own `@http` URIs: a refresh that publishes a
    /// name-labelled route would have to be listed in one table or another, and listing it
    /// here fails this test until one of them covers it.
    #[test]
    fn a_route_whose_uri_names_no_resource_holds_nothing_back() {
        for (operation, schema) in ROUTES_OUTSIDE_THE_CENSUS {
            let named: Vec<String> = uri_labels(schema)
                .into_iter()
                .filter(|label| {
                    !MINTED_IDENTIFIER_LABELS.contains(&label.as_str()) && label != ARN_LABEL
                })
                .collect();
            assert!(
                named.is_empty(),
                "case {operation:?}: expected a URI naming no resource of an addressed \
                 instance, got the name labels {named:?}"
            );
            let held = name_labels_kept_off_the_walk(operation);
            assert!(
                held.is_empty(),
                "case {operation:?}: expected no held-back label, got {held:?}"
            );
        }
    }

    /// One row of [`a_restored_label_carries_the_clauses_the_handler_would_have_stated`]: the
    /// case, the labels a route holds back, and the (member path, value) pairs the request
    /// carried for them.
    type RestoredCase = (
        &'static str,
        HeldBackNameLabels,
        Vec<(&'static str, String)>,
    );

    /// RULE: the violations restored for a request's held-back labels are exactly the ones
    /// [`resource_name_refusals`] states for the same values — same member paths, same
    /// constraint classes, same order — so a clause a caller reads does not depend on which
    /// of the two judged the label.
    ///
    /// Rows cross the label counts a route carries (one, two) and the ways the values can
    /// stand: admitted, one outside its expression, one past its bound, and one breaking both
    /// classes.
    #[test]
    fn a_restored_label_carries_the_clauses_the_handler_would_have_stated() {
        let flow: HeldBackNameLabels = &[("flowName", &DATA_INTEGRATION_FLOW_NAME)];
        let dataset: HeldBackNameLabels = &[
            ("namespace", &DATA_LAKE_NAMESPACE_NAME),
            ("name", &DATA_LAKE_DATASET_NAME),
        ];
        let namespace_max = DATA_LAKE_NAMESPACE_NAME.max_length as usize;
        let rows: Vec<RestoredCase> = vec![
            (
                "one label the shape admits",
                flow,
                vec![("flowName", "orders-flow".to_string())],
            ),
            (
                "one label outside its expression",
                flow,
                vec![("flowName", "orders_flow".to_string())],
            ),
            (
                "one label breaking its bound and its expression",
                flow,
                vec![("flowName", String::new())],
            ),
            (
                "two labels both shapes admit",
                dataset,
                vec![
                    ("namespace", "orders".to_string()),
                    ("name", "shipment_lines".to_string()),
                ],
            ),
            (
                "two labels both outside their expression",
                dataset,
                vec![
                    ("namespace", "Orders".to_string()),
                    ("name", "Lines".to_string()),
                ],
            ),
            (
                "a label past its bound beside one the shape admits",
                dataset,
                vec![
                    ("namespace", "z".repeat(namespace_max + 1)),
                    ("name", "shipment_lines".to_string()),
                ],
            ),
            (
                // The value the walk would never see at all: a label the request carries no
                // value for contributes nothing.
                "a label the request did not carry",
                dataset,
                vec![("namespace", "Orders".to_string())],
            ),
        ];
        for (case, labels, submitted) in rows {
            let carried: Vec<(String, String)> = submitted
                .iter()
                .map(|(path, value)| ((*path).to_string(), value.clone()))
                .collect();
            let restored = name_label_violations(labels, &carried);
            let stated: Vec<NameLabel<'_>> = labels
                .iter()
                .filter_map(|(path, constraint)| {
                    submitted
                        .iter()
                        .find(|(at, _)| at == path)
                        .map(|(_, value)| (*constraint, *path, value.as_str()))
                })
                .collect();
            let expected = resource_name_refusals(&stated);
            let actual = super::super::validation::envelope(&restored);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected the clauses the handler states, got {actual:?}"
            );
        }
    }

    /// RULE: every bound and expression stated above is the one the MODEL declares, so a
    /// model refresh that moves one fails here rather than leaving the restatement behind.
    ///
    /// One row per constraint this module states, each paired with a shape the service
    /// REPORTS that binds a member to the same string shape: `DataIntegrationFlowExecution`
    /// binds `flowName` to `DataIntegrationFlowName`, `DataLakeNamespace` binds `name` to
    /// `DataLakeNamespaceName`, and `DataLakeDataset` binds `namespace` to
    /// `DataLakeNamespaceName` and `name` to `DataLakeDatasetName`.
    #[test]
    fn every_stated_constraint_is_the_one_the_model_declares() {
        let rows: Vec<(
            &str,
            ResourceNameConstraint,
            &'static ::aws_smithy_schema::Schema,
            &str,
        )> = vec![
            (
                "DataIntegrationFlowName",
                DATA_INTEGRATION_FLOW_NAME,
                &crate::ops::types::DataIntegrationFlowExecution::SCHEMA,
                "flowName",
            ),
            (
                "DataLakeNamespaceName",
                DATA_LAKE_NAMESPACE_NAME,
                &crate::ops::types::DataLakeNamespace::SCHEMA,
                "name",
            ),
            (
                "DataLakeNamespaceName, at the member the dataset routes spell it",
                DATA_LAKE_NAMESPACE_NAME,
                &crate::ops::types::DataLakeDataset::SCHEMA,
                "namespace",
            ),
            (
                "DataLakeDatasetName",
                DATA_LAKE_DATASET_NAME,
                &crate::ops::types::DataLakeDataset::SCHEMA,
                "name",
            ),
        ];
        for (case, constraint, schema, member_name) in rows {
            let member = reported_member(schema, member_name);
            let traits = member.traits().expect("the member carries its constraints");
            let length = traits
                .get(&LengthTrait::TRAIT_ID)
                .and_then(|held| held.as_any().downcast_ref::<LengthTrait>())
                .copied()
                .expect("the shape declares a @length");
            assert_eq!(
                (length.min, length.max),
                (Some(constraint.min_length), Some(constraint.max_length)),
                "case {case:?}: expected the stated bounds, got {length:?}"
            );
            let pattern = traits
                .get(&PatternTrait::TRAIT_ID)
                .and_then(|held| held.as_any().downcast_ref::<PatternTrait>())
                .map(|declared| declared.regex)
                .expect("the shape declares a @pattern");
            assert_eq!(
                pattern, constraint.pattern,
                "case {case:?}: expected the stated expression, got {pattern:?}"
            );
        }
    }

    /// RULE: a name the shape admits is not refused, and one outside it is refused with the
    /// clauses the boundary states for the constraint classes it breaks — the `@length`
    /// bounds before the expression, and BOTH when the name breaks both — at the member path
    /// the request spells the label.
    #[test]
    fn a_resource_name_outside_the_modelled_constraint_carries_the_boundary_clause() {
        fn clause(path: &str, requirement: &str) -> String {
            format!("Value at '{path}' failed to satisfy constraint: {requirement}")
        }
        fn one(path: &str, requirement: &str) -> Option<String> {
            Some(format!(
                "1 validation error detected: {}",
                clause(path, requirement)
            ))
        }
        fn two(path: &str, first: &str, second: &str) -> Option<String> {
            Some(format!(
                "2 validation errors detected: {}; {}",
                clause(path, first),
                clause(path, second)
            ))
        }
        let too_short = "Member must have length greater than or equal to 1";
        let flow_too_long = "Member must have length less than or equal to 256";
        let flow_outside = "Member must satisfy regular expression pattern: [A-Za-z0-9-]+";
        let namespace_too_long = "Member must have length less than or equal to 50";
        let namespace_outside = "Member must satisfy regular expression pattern: [a-z0-9_]+";
        let dataset_too_long = "Member must have length less than or equal to 75";
        let flow_max = DATA_INTEGRATION_FLOW_NAME.max_length as usize;
        let namespace_max = DATA_LAKE_NAMESPACE_NAME.max_length as usize;
        let dataset_max = DATA_LAKE_DATASET_NAME.max_length as usize;
        // Rows cross the two constraints of this surface and the two member paths it spells
        // a name at with the form of the name: both published length bounds, one past each,
        // the alphabet each expression admits or refuses, and names breaking both classes.
        let rows: Vec<(&str, &ResourceNameConstraint, &str, String, Option<String>)> = vec![
            (
                "the shortest flow name the shape admits",
                &DATA_INTEGRATION_FLOW_NAME,
                "flowName",
                "a".to_string(),
                None,
            ),
            (
                "the longest flow name the shape admits",
                &DATA_INTEGRATION_FLOW_NAME,
                "flowName",
                "f".repeat(flow_max),
                None,
            ),
            (
                "a mixed-case, digit-bearing, hyphenated flow name",
                &DATA_INTEGRATION_FLOW_NAME,
                "name",
                "Orders-Flow-2026".to_string(),
                None,
            ),
            (
                // Also outside the expression, which demands at least one character: the
                // walk judges both constraints, so both clauses are stated.
                "an empty flow name",
                &DATA_INTEGRATION_FLOW_NAME,
                "flowName",
                String::new(),
                two("flowName", too_short, flow_outside),
            ),
            (
                "one character past the longest flow name",
                &DATA_INTEGRATION_FLOW_NAME,
                "flowName",
                "f".repeat(flow_max + 1),
                one("flowName", flow_too_long),
            ),
            (
                "a flow name carrying an underscore, at the execution routes' member",
                &DATA_INTEGRATION_FLOW_NAME,
                "flowName",
                "orders_flow".to_string(),
                one("flowName", flow_outside),
            ),
            (
                "a flow name carrying an underscore, at the flow routes' member",
                &DATA_INTEGRATION_FLOW_NAME,
                "name",
                "orders_flow".to_string(),
                one("name", flow_outside),
            ),
            (
                "a flow name carrying a space",
                &DATA_INTEGRATION_FLOW_NAME,
                "name",
                "orders flow".to_string(),
                one("name", flow_outside),
            ),
            (
                "a flow name carrying a path separator",
                &DATA_INTEGRATION_FLOW_NAME,
                "name",
                "orders/flow".to_string(),
                one("name", flow_outside),
            ),
            (
                // Both constraints broken: both clauses, counted by the envelope, in the
                // order the walk judges them.
                "a flow name past the longest one AND outside the expression",
                &DATA_INTEGRATION_FLOW_NAME,
                "name",
                "_".repeat(flow_max + 1),
                two("name", flow_too_long, flow_outside),
            ),
            (
                "the shortest namespace name the shape admits",
                &DATA_LAKE_NAMESPACE_NAME,
                "name",
                "n".to_string(),
                None,
            ),
            (
                "the longest namespace name the shape admits",
                &DATA_LAKE_NAMESPACE_NAME,
                "name",
                "z".repeat(namespace_max),
                None,
            ),
            (
                "a namespace name of letters, digits and underscores",
                &DATA_LAKE_NAMESPACE_NAME,
                "name",
                "zone_42_raw".to_string(),
                None,
            ),
            (
                // A hyphen is inside the flow expression and outside this one, which is why
                // each constraint travels with the label it belongs to.
                "a namespace name carrying a hyphen",
                &DATA_LAKE_NAMESPACE_NAME,
                "name",
                "zone-42".to_string(),
                one("name", namespace_outside),
            ),
            (
                "a namespace name carrying uppercase",
                &DATA_LAKE_NAMESPACE_NAME,
                "name",
                "Orders".to_string(),
                one("name", namespace_outside),
            ),
            (
                "one character past the longest namespace name",
                &DATA_LAKE_NAMESPACE_NAME,
                "name",
                "z".repeat(namespace_max + 1),
                one("name", namespace_too_long),
            ),
            (
                "an empty namespace name",
                &DATA_LAKE_NAMESPACE_NAME,
                "name",
                String::new(),
                two("name", too_short, namespace_outside),
            ),
            (
                "a namespace name past the longest one AND outside the expression",
                &DATA_LAKE_NAMESPACE_NAME,
                "name",
                "Z".repeat(namespace_max + 1),
                two("name", namespace_too_long, namespace_outside),
            ),
            (
                "the shortest dataset name the shape admits",
                &DATA_LAKE_DATASET_NAME,
                "name",
                "d".to_string(),
                None,
            ),
            (
                "the longest dataset name the shape admits",
                &DATA_LAKE_DATASET_NAME,
                "name",
                "d".repeat(dataset_max),
                None,
            ),
            (
                // Longer than a NAMESPACE name may be and still inside the dataset shape,
                // which is why each label travels with the constraint of the shape it
                // targets.
                "a dataset name past the longest namespace name but inside its own bound",
                &DATA_LAKE_DATASET_NAME,
                "name",
                "d".repeat(namespace_max + 1),
                None,
            ),
            (
                "one character past the longest dataset name",
                &DATA_LAKE_DATASET_NAME,
                "name",
                "d".repeat(dataset_max + 1),
                one("name", dataset_too_long),
            ),
            (
                "a dataset name carrying uppercase",
                &DATA_LAKE_DATASET_NAME,
                "name",
                "Lines".to_string(),
                one("name", namespace_outside),
            ),
            (
                "an empty dataset name",
                &DATA_LAKE_DATASET_NAME,
                "name",
                String::new(),
                two("name", too_short, namespace_outside),
            ),
        ];
        for (case, constraint, path, name, expected) in rows {
            let actual = resource_name_refusal(constraint, path, &name);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: a route carrying SEVERAL name labels judges every one of them, so one envelope
    /// carries a clause per violated constraint of every label, in the order the labels are
    /// listed — the same envelope, counted the same way, the boundary walk would have
    /// produced for the same request.
    ///
    /// Rows cross the ways two labels of one request can stand: both admitted, each one
    /// alone outside its shape, both outside, and a label outside two constraint classes
    /// beside one that is admitted.
    #[test]
    fn a_route_with_several_name_labels_states_a_clause_for_each_violated_one() {
        fn clause(path: &str, requirement: &str) -> String {
            format!("Value at '{path}' failed to satisfy constraint: {requirement}")
        }
        let too_short = "Member must have length greater than or equal to 1";
        let outside = "Member must satisfy regular expression pattern: [a-z0-9_]+";
        let namespace_too_long = "Member must have length less than or equal to 50";
        let dataset_too_long = "Member must have length less than or equal to 75";
        let namespace_max = DATA_LAKE_NAMESPACE_NAME.max_length as usize;
        let dataset_max = DATA_LAKE_DATASET_NAME.max_length as usize;
        let rows: Vec<(&str, String, String, Option<String>)> = vec![
            (
                "both labels admitted",
                "orders".to_string(),
                "shipment_lines".to_string(),
                None,
            ),
            (
                "the namespace label alone outside its expression",
                "Orders".to_string(),
                "shipment_lines".to_string(),
                Some(format!(
                    "1 validation error detected: {}",
                    clause("namespace", outside)
                )),
            ),
            (
                "the dataset label alone outside its expression",
                "orders".to_string(),
                "shipment-lines".to_string(),
                Some(format!(
                    "1 validation error detected: {}",
                    clause("name", outside)
                )),
            ),
            (
                "the namespace label alone past its bound",
                "z".repeat(namespace_max + 1),
                "shipment_lines".to_string(),
                Some(format!(
                    "1 validation error detected: {}",
                    clause("namespace", namespace_too_long)
                )),
            ),
            (
                // Inside the DATASET bound and past the NAMESPACE one: only the label whose
                // own shape refuses the value is named.
                "a value past the namespace bound carried as the dataset label",
                "orders".to_string(),
                "d".repeat(namespace_max + 1),
                None,
            ),
            (
                "the dataset label alone past its bound",
                "orders".to_string(),
                "d".repeat(dataset_max + 1),
                Some(format!(
                    "1 validation error detected: {}",
                    clause("name", dataset_too_long)
                )),
            ),
            (
                "both labels outside their expression",
                "Orders".to_string(),
                "Lines".to_string(),
                Some(format!(
                    "2 validation errors detected: {}; {}",
                    clause("namespace", outside),
                    clause("name", outside)
                )),
            ),
            (
                "an empty dataset label beside an admitted namespace",
                "orders".to_string(),
                String::new(),
                Some(format!(
                    "2 validation errors detected: {}; {}",
                    clause("name", too_short),
                    clause("name", outside)
                )),
            ),
            (
                "both labels breaking both constraint classes",
                "Z".repeat(namespace_max + 1),
                "D".repeat(dataset_max + 1),
                Some(format!(
                    "4 validation errors detected: {}; {}; {}; {}",
                    clause("namespace", namespace_too_long),
                    clause("namespace", outside),
                    clause("name", dataset_too_long),
                    clause("name", outside)
                )),
            ),
        ];
        for (case, namespace, name, expected) in rows {
            let actual = resource_name_refusals(&[
                (&DATA_LAKE_NAMESPACE_NAME, "namespace", namespace.as_str()),
                (&DATA_LAKE_DATASET_NAME, "name", name.as_str()),
            ]);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }
}
