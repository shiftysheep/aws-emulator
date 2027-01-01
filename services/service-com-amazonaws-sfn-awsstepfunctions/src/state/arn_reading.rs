// SPDX-License-Identifier: CC0-1.0

//! How an ARN of this service is READ, and what a refusal about one says.
//!
//! One concern, held in one file: every operation of this service that addresses a
//! resource addresses it by an ARN, and the ARN is read BEFORE anything is resolved from
//! it — so a syntactically wrong ARN, an ARN of another service, an ARN whose resource
//! path is not the path its resource type writes and an ARN of another region are each
//! the modelled `InvalidArn` rather than a resource that could not be found.
//!
//! The reading is in three layers, so no two operations can judge one ARN differently:
//!
//! * [`arn_fields`] reads the six fields, and [`states_arn_fields`] the service they
//!   name;
//! * [`resource_path`] states, ONCE, the path each of this service's resource types
//!   writes after it, and is what both the typed readers below and the whole-ARN screen
//!   ([`arn_shape_syntax`], which the request boundary runs ahead of the modelled
//!   constraints for the operations that read their ARN first) judge a path by;
//! * [`arn_within_region`] asks the LAST question, whether the ARN carries a region at all
//!   and whether that region is the one the endpoint serves.
//!
//! Each `read_*` reader accepts the resource type its own operations address and answers
//! the parts of it they resolve; the messages a refusal carries are built here too, so
//! the wording of one diagnosis lives in one place.
//!
//! The readers for the two QUALIFIED forms of a state machine ARN (a version, an alias)
//! and for the taggable resources stay in [`super`] beside the records they resolve.

use super::*;

/// The prefix every ARN begins with, which is what tells a value that is an ARN — and
/// may therefore be diagnosed as a malformed one — from a value that is no ARN at all.
const ARN_PREFIX: &str = "arn:";

/// The message the modelled `InvalidArn` carries for `diagnosis`, the ARN component
/// that failed validation.
///
/// Step Functions wraps every ARN diagnosis in this envelope — `Invalid Arn:
/// '<diagnosis>'` — and the diagnosis is built from the request: `Invalid ARN
/// prefix: <value>` for text that does not begin with `arn:`, `Expected the ARN
/// <arn> to be within region (<region>).` for an ARN of another region. Every
/// refusal in this module goes through here, so one envelope serves every operation.
pub fn invalid_arn_message(diagnosis: String) -> String {
    format!("Invalid Arn: '{diagnosis}'")
}

/// What the modelled `InvalidArn` says about text that cannot be read as an ARN at all
/// because it does not carry the fields an ARN is written in.
///
/// RECORDED text (`states-describe-state-machine-alias-arn-length-bounds#task#6` records
/// `Invalid Arn: 'Invalid ARN format: <the submitted value>'` for a value that stops
/// short of the fields an ARN carries): the service states ONE generic clause for an ARN
/// it could not parse, followed by the value the request sent — it says nothing about
/// WHICH field was missing or how many a parser expected, because the count a parser
/// works with is not part of the API's contract.
pub fn invalid_arn_format_message(arn: &str) -> String {
    invalid_arn_message(format!("Invalid ARN format: {arn}"))
}

/// What the modelled `InvalidArn` says about an ARN whose REGION field carries no text.
///
/// RECORDED text (`publish-state-machine-version-arn-length-edge#task#1`,
/// `stop-execution-execution-arn-length-edge#task#1` and
/// `tag-resource-arn-length-bounds#task#4` each record `Invalid Arn: 'Region can not be
/// empty: <the submitted ARN>'` for an ARN written with an empty region field): an ARN
/// that names no region is refused for the field it left empty, and the only value in
/// the sentence is the ARN the request carried — the endpoint's own region is NOT part
/// of it, which is what keeps the refusal about the caller's value alone.
pub fn empty_region_message(arn: &str) -> String {
    invalid_arn_message(format!("Region can not be empty: {arn}"))
}

/// What the modelled `InvalidArn` says about a well-formed ARN of this service that does
/// not name a state machine ALIAS, where an operation addresses an alias by it.
///
/// RECORDED text (`states-update-state-machine-alias-arn-refusals#task#3` records
/// `Invalid state machine alias ARN was specified for the resource: <the submitted ARN>`
/// for a state machine's own ARN handed to `UpdateStateMachineAlias`): where the ARN
/// parses and names a resource of this service but is not the KIND of reference the
/// member addresses, the service states one plain sentence about the resource the member
/// wanted, followed by the ARN the request sent — there is no `Invalid Arn: '...'`
/// envelope around it, because what the refusal reports is not a defect in the ARN's
/// shape.
///
/// The operation that records this sentence is the UPDATE of an alias; the READ and the
/// DELETE of one record the sentence about the missing qualifier instead
/// ([`missing_alias_qualifier_message`]), so each operation states the wording its own
/// recording carries.
pub fn invalid_alias_arn_message(arn: &str) -> String {
    format!("Invalid state machine alias ARN was specified for the resource: {arn}")
}

/// What the modelled `InvalidArn` says about an ARN an operation addresses an ALIAS by
/// and which carries no ALIAS qualifier.
///
/// RECORDED text (`stepfunctions-foreign-owner-and-empty-arn-reads-across-operations#task#36`
/// records `State machine alias ARN must contain an alias qualifier: <the submitted ARN>`
/// for a state machine's own ARN handed to `DescribeStateMachineAlias`, and
/// `stepfunctions-qualified-arn-forms-cross-refused#task#8` the same sentence for a
/// VERSION-qualified ARN handed to `DeleteStateMachineAlias`): where the ARN parses and
/// names a state machine of this service but carries no qualifier naming an alias of it,
/// the service names the one thing the ARN is missing, in a sentence of its own, followed
/// by the ARN the request sent — a version qualifier is no alias qualifier, so both forms
/// are the same missing thing. The condition is about the QUALIFIER rather than about the
/// ARN's shape, which is why it carries no `Invalid Arn: '...'` envelope, exactly as
/// [`missing_version_qualifier_message`] carries none.
pub fn missing_alias_qualifier_message(arn: &str) -> String {
    format!("State machine alias ARN must contain an alias qualifier: {arn}")
}

/// What the modelled `InvalidArn` says about an ARN an operation reads as a state machine
/// VERSION's, where the qualifier it carries names an alias instead.
///
/// RECORDED text (`stepfunctions-foreign-owner-and-empty-arn-reads-across-operations#task#38`
/// records `Invalid State Machine version ARN was specified for the resource: <the
/// submitted ARN>` for an ALIAS-qualified ARN handed to `ListStateMachineAliases`, whose
/// `stateMachineArn` selects by the version the aliases route to): the ARN parses and
/// names a state machine, so what the refusal reports is not a defect in its shape but
/// the KIND of reference the member took — one plain sentence about the reference it
/// wanted, followed by the ARN the request sent, as
/// [`invalid_alias_arn_message`] states it for the other qualified form.
pub fn invalid_version_arn_message(arn: &str) -> String {
    format!("Invalid State Machine version ARN was specified for the resource: {arn}")
}

/// What the modelled `InvalidArn` says about an ARN an operation needs a VERSION
/// qualifier on and which carries none.
///
/// RECORDED text (`stepfunctions-qualified-arn-forms-cross-refused#task#7` records `Arn
/// missing version qualifier: <the submitted ARN>` for an ALIAS-qualified ARN handed to
/// `DeleteStateMachineVersion`): where the ARN is well formed but names no VERSION of a
/// state machine — because it carries no qualifier at all, or one that names an alias
/// rather than a version number ([`qualifier_version`]) — the service does not state the
/// generic ARN diagnosis ([`invalid_arn_message`]): it names the one thing the ARN is
/// missing, in a sentence of its own, followed by the ARN the request sent. The condition
/// is about the QUALIFIER rather than about the ARN's shape, which is why it is worded
/// here and not through the envelope every other ARN diagnosis is wrapped in.
pub fn missing_version_qualifier_message(arn: &str) -> String {
    format!("Arn missing version qualifier: {arn}")
}

/// What the modelled `InvalidArn` says about an ARN an operation needs UNQUALIFIED and
/// which carries a version or alias qualifier.
///
/// RECORDED text, and the counterpart of [`missing_version_qualifier_message`], worded
/// for the same reason and in the same place: the ARN is well formed, so what the
/// refusal names is the QUALIFIER SUFFIX the operation cannot take, followed by the ARN
/// the request sent, rather than the generic ARN diagnosis every other refusal about an
/// ARN's shape is wrapped in. An operation whose subject is the state machine itself —
/// the one record with a current revision to publish from — takes neither reference to
/// it, and the ARN is what is wrong with such a request rather than a resource it could
/// not find.
pub fn unexpected_qualifier_message(arn: &str) -> String {
    format!("State machine ARN must not have a qualifier suffix: {arn}")
}

/// What the modelled `InvalidArn` says about an ARN whose RESOURCE TYPE is not one
/// the operation reading it accepts.
///
/// RECORDED text (`sfn.express-sync-failure-returns-a-result-not-an-error-with-billing-details`
/// records `Invalid Arn: 'Resource type not valid in this context: express'` for a
/// synchronous Express execution ARN handed to `GetExecutionHistory`): the service
/// states that the type the ARN names is not valid HERE — it does not name the type
/// the operation wanted — and the one value in the sentence is that type, read off
/// the ARN the request carried. ONE construction, so every reader of an ARN in this
/// service words that refusal the same way, whichever resource type it accepts.
pub fn resource_type_not_valid_message(kind: &str) -> String {
    invalid_arn_message(format!("Resource type not valid in this context: {kind}"))
}

/// What the modelled `InvalidArn` says about an ARN whose RESOURCE PATH is not the
/// path the resource type it names carries.
///
/// RECORDED text (`describe-state-machine-for-execution-arn-length-bound#task#9`
/// records `Invalid Arn: 'Resource path not valid: <the submitted ARN>'` for an
/// `executionArn` whose resource names an execution path of one field): the service
/// states that the path is not valid and then the ARN the request sent, reproduced
/// whole, and says nothing about which field of it was missing. ONE construction, so
/// every reader of an ARN in this service words that refusal the same way, whichever
/// resource type's path it was reading.
pub fn resource_path_not_valid_message(arn: &str) -> String {
    invalid_arn_message(format!("Resource path not valid: {arn}"))
}

/// What the modelled `InvalidArn` says about an ARN whose SERVICE field names another
/// AWS service than this one.
///
/// RECORDED text (`states-start-execution-invalid-arn-forms#task#4` records `Invalid
/// Arn: 'Service not valid in this context: lambda'` for another service's ARN handed
/// to `StartExecution`): the service states that the service the ARN names is not valid
/// HERE — it does not name the service the operation wanted — and the one value in the
/// sentence is that service token, read off the ARN the request carried. The shape of
/// the sentence is the one [`resource_type_not_valid_message`] states for the other
/// component an ARN can name the wrong thing in, because both report a field of the ARN
/// that is valid text yet wrong for the context it was used in.
pub fn service_not_valid_message(service: &str) -> String {
    invalid_arn_message(format!("Service not valid in this context: {service}"))
}

/// The SERVICE and REGION fields and the resource portion of `arn`, or the message the
/// modelled `InvalidArn` carries for text that cannot be read as an ARN at all.
///
/// Step Functions validates an ARN BEFORE it looks the resource up, so a
/// syntactically wrong ARN, an ARN of another service and an ARN of another region
/// are each the client ARN error rather than a resource that could not be found. An
/// ARN is six colon-delimited fields, the last of which carries the colons of the
/// resource itself; the checks run in the order the fields are written, so the
/// diagnosis names the FIRST component that failed.
///
/// Only what every reading of an ARN judges alike is judged here — the prefix, the
/// partition and whether a resource portion was written at all. WHICH service and which
/// resource type an ARN must name is the reading's own question, asked in the order that
/// reading asks it ([`states_arn_fields`], [`execution_arn_shape`]), because the
/// component a refusal names is the first one the READING rejected.
///
/// The account field is deliberately not checked: no operation here is scoped by
/// account, and the emulator serves one account.
fn arn_fields(arn: &str) -> Result<(&str, &str, &str), String> {
    let Some(fields) = arn.strip_prefix(ARN_PREFIX) else {
        return Err(invalid_arn_message(format!("Invalid ARN prefix: {arn}")));
    };
    // A field the ARN stops short of reads as empty, so the checks below judge the
    // fields in the order they are written and the resource's own presence last.
    let mut fields = fields.splitn(5, ':');
    let partition = fields.next().unwrap_or_default();
    let service = fields.next().unwrap_or_default();
    let region = fields.next().unwrap_or_default();
    let _account = fields.next().unwrap_or_default();
    let resource = fields.next();
    if partition.is_empty() {
        return Err(invalid_arn_message(format!("Invalid ARN partition: {arn}")));
    }
    let resource = resource.ok_or_else(|| invalid_arn_format_message(arn))?;
    Ok((service, region, resource))
}

/// The REGION field and the resource portion of `arn`, which must be the ARN of a
/// resource of THIS service, or the message the modelled `InvalidArn` carries.
///
/// [`arn_fields`] with the SERVICE field judged straight after the partition, which is
/// the order every reading of this service's ARNs but the EXECUTION one asks its
/// questions in: a state machine, an activity, a Map Run and a taggable resource are
/// addressed as resources OF this service, so the service token is the first thing wrong
/// with an ARN that names another one ([`service_not_valid_message`]).
///
/// The ARN's own SYNTAX is judged here and its REGION is not
/// ([`arn_within_region`]), because the service screens the shape of the resource
/// path — whether the ARN names a resource at all — before it asks whether that
/// resource would belong to this endpoint: the recorded refusal for an ARN that is
/// wrong in both is the path one.
pub(super) fn states_arn_fields(arn: &str) -> Result<(&str, &str), String> {
    let (service, region, resource) = arn_fields(arn)?;
    if service != ARN_SERVICE {
        return Err(service_not_valid_message(service));
    }
    Ok((region, resource))
}

/// `Ok` when the `region` field of `arn` is the region the endpoint serves, else the
/// message the modelled `InvalidArn` carries.
///
/// A regional endpoint serves only its own region's resources: an ARN naming another
/// region is a defect in the REQUEST, not a resource that is absent here. It is the
/// LAST thing asked about an ARN, after everything about its shape
/// ([`states_arn_fields`], [`resource_path`]).
///
/// An ARN whose region field is EMPTY names no region to compare, so it is refused for
/// the empty field ([`empty_region_message`]) rather than as a region that does not
/// match: there is nothing in such an ARN for the endpoint's region to disagree with,
/// and the clause about a mismatch would state the endpoint's region in a refusal that
/// is about the caller's value.
pub(super) fn arn_within_region(arn: &str, region: &str, endpoint_region: &str) -> Result<(), String> {
    if region.is_empty() {
        return Err(empty_region_message(arn));
    }
    match region == endpoint_region {
        true => Ok(()),
        false => Err(invalid_arn_message(format!(
            "Expected the ARN {arn} to be within region ({endpoint_region})."
        ))),
    }
}

/// `Ok` when the resource portion `resource` of `arn` carries the path the resource
/// type it names is addressed by, else the message the modelled `InvalidArn` carries.
///
/// ONE statement of how many fields each of this service's resource types writes after
/// it, read both by the readers that accept one type ([`read_execution_arn`] and its
/// siblings) and by the whole-ARN screen every operation's boundary runs
/// ([`arn_shape_syntax`]), so the two cannot judge one ARN differently. Each count is
/// the form the ARN is MINTED in: a state machine's name, with an optional version or
/// alias qualifier after it ([`state_machine_arn`]); an execution's state machine and
/// its own name ([`execution_arn`]); an Express run's state machine, name and run id
/// ([`express_execution_arn`]); an activity's name; and a Map Run's labeled state
/// machine and its id ([`map_run_arn`]). No field may be empty: an ARN that writes the
/// colon and nothing after it names no resource.
///
/// A resource type this service mints none of is not judged here — WHICH types an
/// operation accepts is that operation's own reading
/// ([`resource_type_not_valid_message`]) — so nothing is claimed about an ARN whose
/// type is none of these.
pub(super) fn resource_path(arn: &str, resource: &str) -> Result<(), String> {
    let (kind, path) = resource.split_once(':').unwrap_or((resource, ""));
    let fields: Vec<&str> = match path.is_empty() {
        true => Vec::new(),
        false => path.split(':').collect(),
    };
    let written = match kind {
        STATE_MACHINE_RESOURCE => matches!(fields.len(), 1 | 2),
        EXECUTION_RESOURCE => fields.len() == 2,
        EXPRESS_EXECUTION_RESOURCE => fields.len() == 3,
        ACTIVITY_RESOURCE => fields.len() == 1,
        MAP_RUN_RESOURCE => matches!(fields.len(), 1 | 2),
        _ => return Ok(()),
    };
    match written && fields.iter().all(|field| !field.is_empty()) {
        true => Ok(()),
        false => Err(resource_path_not_valid_message(arn)),
    }
}

/// Why `arn` is not the SHAPE `shape` reads, screened where a request is refused before
/// any handler runs; `None` for an ARN that reader accepts, and `None` for a value that
/// is no ARN at all.
///
/// The whole-ARN screen: the SHAPE half of one of this service's typed readers, run over
/// the value of the member the operation being served addresses its resource by. It is
/// what lets that reading run AHEAD of the request's modelled constraints where the
/// service reads the ARN first, so a value that is both outside a modelled bound and
/// malformed as the ARN the operation wanted is reported as the ARN defect
/// ([`crate::service::arn_syntax`] states WHICH operations the boundary reads this way,
/// and cites the recordings on both sides of that split). The reader is the handler's
/// own, so the boundary and the handler cannot diagnose one ARN differently.
///
/// A value carrying no ARN PREFIX is deliberately not screened here: there is no ARN to
/// diagnose, so what is wrong with such a value is its own bound. RECORDED
/// (`describe-map-run-arn-length-bounds#task#2`, `states-delete-state-machine-arn-length-bounds#task#6`
/// and `states-delete-state-machine-version-arn-length-bounds#task#5` answer an over-long
/// value carrying no `arn:` prefix with the `@length` clause, while
/// `describe-state-machine-for-execution-arn-length-bound#task#9` answers an over-long
/// value that IS an ARN whose resource path names no execution with the ARN diagnosis).
/// Inside its bound such a value still reaches the handler, whose own reader states the
/// prefix diagnosis ([`arn_fields`]).
///
/// The EMPTY value is the one exception, and for the same reason: it carries no text to
/// measure either, so the only thing a refusal can state about it is the ARN it is not —
/// which is the prefix diagnosis [`arn_fields`] states for it, read here so the
/// request boundary and the handler answer one empty ARN alike (RECORDED:
/// `describe-execution-arn-length-bounds` answers an empty `executionArn` with
/// `InvalidArn`, "Invalid Arn: 'Invalid ARN prefix: '", rather than with the clause about
/// its modelled minimum, and `stepfunctions-foreign-owner-and-empty-arn-reads-across-operations#task#33`
/// answers an empty `stateMachineArn` on `DescribeStateMachine` the same way, while the
/// three fixtures above answer an empty value of the ARN members whose operations read
/// the bound first with the clause about THEIR modelled minimum).
///
/// The ARN's REGION is deliberately not part of it: RECORDED
/// (`describe-state-machine-for-execution-arn-length-bound#task#8` answers an
/// over-long, well-shaped `executionArn` of ANOTHER region with the `@length` clause,
/// while `#task#9` answers an over-long one whose resource path names no execution with
/// the ARN diagnosis), so what the service screens ahead of the bound is the shape and
/// the region stays the reader's own question ([`arn_within_region`]), asked once the
/// request has reached the handler.
fn arn_shape_syntax(arn: &str, shape: fn(&str) -> Result<(), String>) -> Option<String> {
    if !arn.is_empty() && !arn.starts_with(ARN_PREFIX) {
        return None;
    }
    shape(arn).err()
}

/// Why `arn` is not the shape an EXECUTION of this service is addressed by, screened
/// ahead of the modelled constraints of the request it sits in ([`arn_shape_syntax`]).
pub fn execution_arn_syntax(arn: &str) -> Option<String> {
    arn_shape_syntax(arn, |arn| execution_arn_shape(arn).map(|_| ()))
}

/// Why `arn` is not the shape a STATE MACHINE of this service is addressed by, screened
/// ahead of the modelled constraints of the request it sits in ([`arn_shape_syntax`]).
pub fn state_machine_arn_syntax(arn: &str) -> Option<String> {
    arn_shape_syntax(arn, |arn| state_machine_arn_shape(arn).map(|_| ()))
}

/// Whether `arn` NAMES a resource of this service at all: a value this service can read as
/// one of its own ARNs, whatever resource type that ARN names and whichever Region it is
/// in.
///
/// The same two readings of an ARN's shape as [`arn_shape_syntax`] — its fields
/// ([`states_arn_fields`]) and the path the type it names carries ([`resource_path`]) — with
/// NO exemption for a value carrying no ARN prefix: such a value names no resource either,
/// which is the question asked here. The Region is no part of it, for the reason that
/// function gives: the shape of an ARN is what says whether it names a resource, and which
/// endpoint serves that resource is a later question.
///
/// Asked where a decision has to be taken OVER a resource the request named: an access
/// request the execution role is judged by ([`crate::state::integration::access_requests`])
/// and the identity decision this service's front door takes
/// ([`crate::service::identity_authorization`]). A request whose ARN member carries
/// something that is no ARN names no resource for either of them to decide anything about,
/// so the value is left to the modelled `InvalidArn` the operation answers a value it
/// cannot read as an ARN with.
#[must_use]
pub fn names_a_states_resource(arn: &str) -> bool {
    let Ok((_region, resource)) = states_arn_fields(arn) else {
        return false;
    };
    resource_path(arn, resource).is_ok()
}

/// The state machine `name[/label][:qualifier]` the remaining resource fields name,
/// shared by the readers that accept a state machine ARN.
///
/// Infallible: that the path a `stateMachine` ARN writes is a non-empty name, optionally
/// followed by one non-empty qualifier, is judged before this reads it
/// ([`resource_path`]), so there is nothing left here to refuse.
pub(super) fn state_machine_resource<'a>(
    parts: &mut impl Iterator<Item = &'a str>,
) -> StateMachineArn {
    StateMachineArn {
        name: parts.next().unwrap_or_default().to_string(),
        qualifier: parts.next().map(str::to_string),
    }
}

/// The REGION field of `arn` and the state machine it names, read as a state machine ARN
/// of this service, or the message the modelled `InvalidArn` carries.
///
/// Everything about the ARN's SHAPE and nothing about the endpoint it was sent to, so the
/// same reading serves the handler ([`read_state_machine_arn`]) and the screen the
/// request boundary runs ahead of a request's modelled constraints
/// ([`state_machine_arn_syntax`]). A state machine is addressed as a resource OF this
/// service, so the components are judged in the order they are written: the service token
/// ([`states_arn_fields`]), then the resource type, then the path that type writes.
fn state_machine_arn_shape(arn: &str) -> Result<(&str, StateMachineArn), String> {
    let (region, resource) = states_arn_fields(arn)?;
    let mut parts = resource.splitn(3, ':');
    let kind = parts.next().unwrap_or_default();
    if kind != STATE_MACHINE_RESOURCE {
        return Err(resource_type_not_valid_message(kind));
    }
    resource_path(arn, resource)?;
    Ok((region, state_machine_resource(&mut parts)))
}

/// The state machine `arn` names, read as an ARN of this service in
/// `endpoint_region`, or the message the modelled `InvalidArn` carries.
pub fn read_state_machine_arn(arn: &str, endpoint_region: &str) -> Result<StateMachineArn, String> {
    let (region, parsed) = state_machine_arn_shape(arn)?;
    arn_within_region(arn, region, endpoint_region)?;
    Ok(parsed)
}

/// The `(stateMachineName, executionName)` `arn` names, read as an execution ARN of
/// this service in `endpoint_region`, or the message the modelled `InvalidArn`
/// carries.
///
/// Both forms an execution of this service is named by are read: the `execution` ARN a
/// STANDARD execution carries ([`execution_arn`]), and the `express` ARN an EXPRESS one
/// carries ([`EXPRESS_EXECUTION_RESOURCE`]) when it is a Map Run's CHILD workflow
/// execution — "executions of an `EXPRESS` state machine aren't supported by
/// `DescribeExecution` unless a Map Run dispatched them", and a child's ARN is the one
/// that carries the `Map` state's label beside the state machine's name
/// ([`child_execution_arn`]). An `express` ARN carrying no label names a run of the
/// state machine itself — what a synchronous start answers — which no execution read of
/// this service serves, so the resource type is what is wrong with such a request.
pub fn read_execution_arn(arn: &str, endpoint_region: &str) -> Result<(String, String), String> {
    let (region, state_machine, execution) = execution_arn_shape(arn)?;
    arn_within_region(arn, region, endpoint_region)?;
    Ok((state_machine, execution))
}

/// The REGION field of `arn` and the `(stateMachineName, executionName)` it names, read
/// as an execution ARN of this service, or the message the modelled `InvalidArn` carries.
///
/// Everything about the ARN's SHAPE and nothing about the endpoint it was sent to, so the
/// same reading serves the handler ([`read_execution_arn`]) and the screen the request
/// boundary runs ahead of a request's modelled constraints ([`execution_arn_syntax`]).
///
/// The RESOURCE TYPE is the first component this reading judges, ahead of the service the
/// ARN names: an execution is addressed by the type that names one, so what is wrong with
/// an ARN naming any other resource is that type, whichever service minted it. RECORDED
/// (`states-describe-state-machine-for-execution-invalid-arn-forms#task#4` answers another
/// service's `function` ARN in `executionArn` with `Invalid Arn: 'Resource type not valid
/// in this context: function'`, while `states-start-execution-invalid-arn-forms#task#4`
/// answers the same ARN in `stateMachineArn` with the SERVICE diagnosis) — the component a
/// refusal names is the first one the reading rejected, and the two readings differ in
/// which they ask about first.
fn execution_arn_shape(arn: &str) -> Result<(&str, String, String), String> {
    let (service, region, resource) = arn_fields(arn)?;
    let mut parts = resource.splitn(4, ':');
    let kind = parts.next().unwrap_or_default();
    let express = match kind {
        EXECUTION_RESOURCE => false,
        EXPRESS_EXECUTION_RESOURCE => true,
        other => return Err(resource_type_not_valid_message(other)),
    };
    if service != ARN_SERVICE {
        return Err(service_not_valid_message(service));
    }
    let state_machine = parts.next().unwrap_or_default().to_string();
    // The resource TYPE is judged before the path it writes: an `express` ARN that names
    // no child workflow execution is refused for its type whatever it writes after it.
    // A child's ARN carries the `Map` state's label after the state machine's name, which
    // is what a LABELED ARN is ([`StateMachineArn::label`]).
    if express && !state_machine.contains('/') {
        return Err(resource_type_not_valid_message(kind));
    }
    resource_path(arn, resource)?;
    let execution = parts.next().unwrap_or_default().to_string();
    Ok((region, state_machine, execution))
}

/// Reads `arn` as a Map Run ARN of this service in `endpoint_region`, answering the
/// message the modelled `InvalidArn` carries when it is not one.
///
/// A Map Run ARN is `mapRun:<stateMachineName>/<label>:<id>` ([`map_run_arn`]), so
/// only its resource type and the path that type writes are judged here: the ARN names
/// one record in the store, which the caller looks up by the whole ARN.
pub fn read_map_run_arn(arn: &str, endpoint_region: &str) -> Result<(), String> {
    let (region, resource) = states_arn_fields(arn)?;
    let kind = resource.split(':').next().unwrap_or_default();
    if kind != MAP_RUN_RESOURCE {
        return Err(resource_type_not_valid_message(kind));
    }
    resource_path(arn, resource)?;
    arn_within_region(arn, region, endpoint_region)
}

/// WHICH ARN an operation QUOTES when it resolves nothing for the state machine ARN
/// `submitted`: the resource that answers for nothing.
///
/// The counterpart of [`absent_reference_condition`], which answers which CONDITION such a
/// refusal states, and read off the same qualifier beside what the store holds
/// (`holds_the_state_machine`, whether a record answers for the state machine the ARN is
/// an ARN of):
///
/// * a VERSION-qualified ARN identifies one published version, which is the resource that
///   answers for nothing wherever its state machine stands, so the ARN is quoted as
///   submitted;
/// * an ALIAS-qualified ARN names no resource of its own — an alias is a pointer into a
///   state machine's versions — so where the STATE MACHINE itself is gone, what answers
///   for nothing is that state machine and the refusal names its own unqualified ARN: an
///   alias is deleted with the machine it belonged to, and naming the alias would report a
///   resource that was never the subject. Where the state machine IS there, the reference
///   the request appended is the thing the store holds nothing under, and it is quoted as
///   submitted. It is the same reading a listing already makes when the resource it
///   reports missing is the state machine behind a qualifier the caller appended
///   (`crate::ops::list_executions`);
/// * an unqualified ARN is the state machine's own and is quoted as submitted.
///
/// A map-run LABELED ARN carries no qualifier at all ([`StateMachineArn::label`]), so it
/// is quoted as submitted like every other unqualified form.
#[must_use]
pub fn absent_reference_subject<'a>(
    parsed: &StateMachineArn,
    submitted: &'a str,
    holds_the_state_machine: bool,
) -> &'a str {
    let alias = parsed
        .qualifier
        .as_deref()
        .filter(|_| parsed.label().is_none())
        .is_some_and(|qualifier| qualifier_version(qualifier).is_none());
    match alias && !holds_the_state_machine {
        true => crate::service::request_conditions::unqualified_arn(submitted),
        false => submitted,
    }
}
