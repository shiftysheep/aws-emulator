// SPDX-License-Identifier: CC0-1.0

//! The layer ahead of this endpoint's handlers that validates a request's JSON BODY, and
//! what it answers for a body it will not accept.
//!
//! This endpoint does not state every constraint refusal in its modelled wording, and WHICH
//! layer refuses one is a property of the OPERATION: each operation's recorded answer says
//! whether its body is refused ahead of the service or by the service itself, so the table
//! below names the operations served behind the door and the operations served in front of
//! it.
//!
//! For an operation served behind the door, a value the request carries in its BODY that is
//! outside a bound the operation's input schema carries — a string or collection `@length`,
//! or an enumerated type's value set — is refused by the layer AHEAD of the service: HTTP
//! 400 with the error code [`BAD_REQUEST_EXCEPTION`], a shape no operation of either model
//! of this endpoint declares, and the fixed sentence [`INVALID_REQUEST_BODY`], which names
//! neither the member nor the value nor the bound. That is the recorded answer to a create
//! whose name is past its `@length` maximum and to a search whose nested filter field is
//! outside its enumerated type.
//!
//! The CONTENT operations are recorded the other way: a `CreateContent` or `UpdateContent`
//! whose body breaks a modelled `@length` — a `metadata` map past its ten entries, a `title`
//! past its 255 characters — is refused by the operation's own modelled
//! `ValidationException`, carrying AWS's constraint-violation sentence (the violation count,
//! the member the offending value sat at, and the requirement it broke). They are therefore
//! NOT served behind the door; they are served in front of it, through the wrapper that
//! states the one half of that sentence the refusal seam cannot
//! ([`::service_common::submitted_collections`]): the value a clause about a COLLECTION is
//! about, which the framework's walk stores as a summary of the map's SIZE and AWS states as
//! the entries themselves — and the WHOLE value a clause quotes wherever that walk elided it
//! into a prefix plus a byte count, which AWS never sends ([`stated_clause`]).
//!
//! The QUICK-RESPONSE write is recorded the other way as well: a `CreateQuickResponse`
//! whose `description` or `name` is past its modelled `@length` maximum is refused by the
//! operation's own modelled `ValidationException` carrying AWS's constraint-violation
//! sentence, so that operation is served in front of the door too — behind nothing but the
//! stage that states a refusal of its TAGS ([`super::tag_entry_bounds`]).
//!
//! The RETRIEVAL and SESSION-MESSAGE operations are recorded that way too: a `Retrieve` whose
//! `retrievalQuery` is past its `@length` maximum and a `SendMessage` whose `type` is outside
//! its enumerated type are each refused by the operation's own modelled `ValidationException`
//! with that same sentence — which names the member the value sat at, the requirement it
//! broke and, for a member the model does not mark `@sensitive`, the value itself — and not
//! with the door's fixed sentence. They are served in front of the door ([`serve_modelled`]),
//! so EVERY constraint refusal of those two operations is the service's own, whichever class
//! was broken and wherever the value travelled.
//!
//! Two operations split the door's two classes between the layers rather than taking both
//! ([`enum_body`]): the QUICK-RESPONSE SEARCH and the MESSAGE-TEMPLATE CREATE state a `@length`
//! bound broken in their body as the operation's own modelled `ValidationException` — the
//! search quoting the list a filter or a query carried and nesting the element shape's whole
//! declared set at the list member ([`stated_search_refusal`]), the create naming the member
//! path inside its attributes document and, those members being `@sensitive`, no value — while
//! a token outside an enumerated type's value set is still the door's own fixed sentence. The
//! message-template UPDATE and RENDER split them the same way, and for the same reason: the
//! bound a value in a message-template ATTRIBUTES document breaks is the one that shape
//! declares, so it is stated alike wherever such a document travels — the recorded answer to a
//! render whose customer-profile attribute is past that maximum is the operation's own modelled
//! `ValidationException` naming the member path and, those members being `@sensitive`, no
//! value.
//!
//! And two carry a SUB-DOCUMENT the other way round ([`PARSED_SUB_DOCUMENTS`]): the
//! knowledge-base create's vector-ingestion configuration and the assistant-association
//! create's association input are validated by this service's own body parser, so a value
//! inside either that breaks ANY constraint — a `@range` on a chunking buffer, a `@pattern` on
//! an access role's ARN — is refused with the body validator's fixed sentence, while the same
//! classes broken elsewhere in those two bodies stay the service's own. An AI AGENT's own
//! configuration document is parsed that way too ([`PARSED_AI_AGENT_CONFIGURATION`]), on both
//! writes that carry one.
//!
//! Behind whichever of those layers answers for it, every operation of this table is served
//! over the one that states a clause's value half as the request carried it, WHOLE
//! ([`FrontDoorTable::restoring_elided_values`] and [`restoring_elided_values`]): the
//! framework's own walk renders a refused value through a ceiling of its own, which is text AWS
//! never emits, and a value the walk WITHHELD stays withheld.
//!
//! Everything else stays with the service, which states it in the modelled
//! `ValidationException` with AWS's constraint-violation sentence
//! (`crate::service::EmulatedService::override_refusal`): a value outside a declared
//! `@pattern` — the recorded refusal of an unsupported content media type quotes the
//! expression and the value, so that class is the service's own — an absent `@required`
//! member, a `@range`, and every value the request carries OUTSIDE its body (a path label,
//! a query parameter) whatever bound it broke. A request that breaks a class from each side
//! is left whole to the service, so no message is half in one voice and half in the other.
//!
//! One class is neither of those two voices: a TAG whose VALUE is past the bound the
//! resource-tagging layer holds one to. That layer judges the tags a request carries wherever
//! the map was carried, and states its own REPORT — the member it names added tags under, the
//! whole map it was handed and both of its own bounds — under the body validator's error
//! code, so every door of the table below asks it first ([`super::tag_entry_bounds`]).
//!
//! The rule, the violations it reads, the envelope it answers in and the WORDING are the
//! shared ones ([`::service_common::front_door`]), which is also the only layer that can
//! place a violation: the refusal seam is handed the violations alone, with no operation, so
//! it cannot tell a body member from one bound to the URI, while a door wrapped around ONE
//! operation reads each violated member's binding off that operation's own input schema.
//! This module holds only the per-service half — the table of operations served behind the
//! door.
//!
//! The legacy Amazon Connect Wisdom view of this SAME endpoint
//! (`services/service-com-amazonaws-wisdom-wisdomservice`) serves its operations behind its
//! own table and the SAME shared wording: the two are one endpoint, so a client cannot get a
//! different code or sentence for the same body depending on which key it addressed.

use ::aws_smithy_runtime_api::http::Request as RtRequest;
use ::aws_smithy_schema::Schema;
use ::service_common::front_door::{
    length_or_enum_body, FrontDoor, FrontDoorTable, BAD_REQUEST_EXCEPTION, INVALID_REQUEST_BODY,
};
use ::service_common::quoted_refusals::QuotedRefusals;
use ::service_common::submitted_collections::{
    declaring_member, in_declared_value_order, in_hashed_entry_order, stated_requirement,
    QuotingSubmittedCollections, StatedClause,
};
use ::service_common::validation::{unanchored, SubmittedEcho, MAX_RESTORED_ECHO};
use ::service_common::validation_message::{element_constraint_set, element_set_requirement};
use ::smithy_server_runtime::{
    ErasedOperation, Operation, OperationRoutingTable, Refusal, Refused, Violation, ViolationKind,
};
use ::std::sync::Arc;

use super::content_route::ContentRouteAuthorized;
use super::unenforced_attribute_minimum::EmptyAttributeValuesAdmitted;
use crate::ops::types::{QuickResponseFilterField, QuickResponseQueryField};

/// How the door words a refused body for an operation whose recorded refusal of a value
/// outside an enumerated set is the SERVICE's own: the shared wording narrowed to the one
/// class it still answers for.
///
/// Which layer refuses an out-of-set enum value is a fact about the OPERATION, recorded per
/// operation: the body validator ahead of the service answers for most of this endpoint's
/// enumerated members ([`length_or_enum_body`]), while `StartImportJob`'s `importJobType` is
/// refused by the service itself, with the modelled `ValidationException` and AWS's
/// constraint sentence naming the member, the rejected value and the admissible set. An
/// operation served behind this wording leaves that class whole to the service behind the
/// door — which is what renders it
/// (`crate::service::EmulatedService::override_refusal`) — and keeps the shared wording for
/// a `@length` bound, so one operation differing on one class does not reword any other.
fn length_body(refused: &[(Violation, SubmittedEcho)]) -> Option<Refused> {
    let states_its_own_set = refused
        .iter()
        .any(|(violation, _)| matches!(violation.kind, ViolationKind::EnumValue(_)));
    if states_its_own_set {
        return None;
    }
    length_or_enum_body(refused)
}

/// The dual of [`length_body`]: how the door words a refused body for an operation whose
/// recorded refusal of a value outside a `@length` bound is the SERVICE's own, narrowed to the
/// enumerated class it still answers for.
///
/// Which layer refuses which class is a fact about the OPERATION, recorded per operation, and
/// the two classes the recorded body validator answers for part company on two of them: the
/// quick-response SEARCH and the message-template CREATE state a `@length` bound broken in
/// their body as the operation's own modelled `ValidationException` with AWS's
/// constraint-violation sentence — which names the member the offending value sat at, the
/// requirement it broke and, for a member the model does not mark `@sensitive`, the value
/// itself — while a token outside an enumerated type's value set is still refused by the layer
/// ahead of them with that layer's fixed sentence. An operation served behind this wording
/// leaves the `@length` class whole to the layers behind the door and keeps the shared wording
/// for the enumerated one, so one operation differing on one class does not reword any other.
fn enum_body(refused: &[(Violation, SubmittedEcho)]) -> Option<Refused> {
    let answered = !refused.is_empty()
        && refused
            .iter()
            .all(|(violation, _)| matches!(violation.kind, ViolationKind::EnumValue(_)));
    answered.then(|| Refused {
        code: BAD_REQUEST_EXCEPTION.to_string(),
        message: INVALID_REQUEST_BODY.to_string(),
    })
}

/// The top-level members of this endpoint's bodies whose SUB-DOCUMENT this service validates in
/// its own body parser rather than through the constraint validator that writes the
/// `<N> validation error detected` sentence.
///
/// Each is named by the member a violation's path hangs off ([`parsed_sub_document_body`]): the
/// knowledge-base create's vector-ingestion configuration and the assistant-association
/// create's association input. A value inside either that breaks ANY constraint its shape
/// declares — a `@range` bound on a chunking buffer, a `@pattern` on an access role's ARN — is
/// recorded refused as the body validator's fixed sentence, which names neither the member nor
/// the value nor the bound, where a constraint broken ELSEWHERE in the same two bodies is
/// recorded as the service's own modelled `ValidationException` naming all three (a nested
/// `appIntegrationArn` outside its `@pattern` is refused that way). So the subtree is what
/// decides it, not the class and not the depth.
const PARSED_SUB_DOCUMENTS: &[&str] = &["vectorIngestionConfiguration", "association"];

/// How the door words a refused body whose every violation sits inside one of the
/// sub-documents this service parses itself ([`PARSED_SUB_DOCUMENTS`]): the body validator's
/// error code and its one fixed sentence, whichever constraint class was broken.
///
/// `None` for every other refused body — including one that breaks a constraint inside such a
/// sub-document AND one outside it, which is left whole to the two layers that word the rest,
/// so no message is half in one voice and half in the other.
fn parsed_sub_document_body(
    refused: &[(Violation, SubmittedEcho)],
    sub_documents: &[&str],
) -> Option<Refused> {
    let answered = !refused.is_empty()
        && refused.iter().all(|(violation, _)| {
            sub_documents
                .iter()
                .any(|member| inside_member(&violation.path, member))
        });
    answered.then(|| Refused {
        code: BAD_REQUEST_EXCEPTION.to_string(),
        message: INVALID_REQUEST_BODY.to_string(),
    })
}

/// Whether a violation's `path` names `member` itself or something nested under it, as the
/// walk spells a path (lowerCamel steps joined with `.`,
/// `aws_smithy_schema_server::constraints::path`).
pub(super) fn inside_member(path: &str, member: &str) -> bool {
    path == member
        || path
            .strip_prefix(member)
            .is_some_and(|rest| rest.starts_with('.'))
}

/// Whether a violation's `path` names something nested INSIDE `member` — not the member
/// itself — as the walk spells a path.
///
/// The distinction a document whose own absence is not a value inside it needs: a `@required`
/// document the request left out is refused as the member it is, with the clause this endpoint
/// states for a member that must not be null, while a value WITHIN one is the document's own
/// parser's to refuse.
pub(super) fn strictly_inside_member(path: &str, member: &str) -> bool {
    path.strip_prefix(member)
        .is_some_and(|rest| rest.starts_with('.'))
}
/// (`smithy_query(query="operation",operation="CreateMessageTemplate,UpdateMessageTemplate,RenderMessageTemplate")`:
/// the two writes carry it as `defaultAttributes` and the render as `attributes`), as a
/// violation path spells one. The `@length` MINIMUM of a value inside either is the one
/// modelled requirement this endpoint does not apply
/// ([`super::unenforced_attribute_minimum`]).
const DEFAULT_ATTRIBUTES: &str = "defaultAttributes";
const RENDER_ATTRIBUTES: &str = "attributes";

/// How every door of this table words a refused body: the refusal the resource-tagging
/// layer states for a tag whose VALUE is past the bound it holds one to
/// ([`super::tag_entry_bounds`]), else the shared wording for the two classes the body
/// validator refuses.
///
/// A report rather than a wording because the tagging layer's clause quotes the whole map the
/// request carried, which the violations alone cannot state: the walk reports one ENTRY with
/// the one bound it broke. The rule is the SERVICE's — which member a finding is about is
/// read off the request and the model, not from a list of operations — so it is attached to
/// the whole table.
fn reported_body(
    refused: &[(Violation, SubmittedEcho)],
    req: &RtRequest,
    _input_schema: &'static Schema,
) -> Option<Refused> {
    super::tag_entry_bounds::tag_value_report(refused, req)
        .or_else(|| length_or_enum_body(refused))
}

/// The same report for the one operation whose out-of-set enum refusal is the service's own
/// ([`length_body`]): the tagging layer's clause first, then the shared wording narrowed to
/// the one class that operation still answers for.
fn reported_length_body(
    refused: &[(Violation, SubmittedEcho)],
    req: &RtRequest,
    _input_schema: &'static Schema,
) -> Option<Refused> {
    super::tag_entry_bounds::tag_value_report(refused, req).or_else(|| length_body(refused))
}

/// The report of an operation served in FRONT of the door: the tagging layer's clause for a
/// tag past its bound, and NOTHING else — every other constraint its input declares is left
/// to the service itself (`crate::service::EmulatedService::override_refusal`), in the
/// modelled `ValidationException` with AWS's constraint-violation sentence.
fn reported_modelled_body(
    refused: &[(Violation, SubmittedEcho)],
    req: &RtRequest,
    _input_schema: &'static Schema,
) -> Option<Refused> {
    super::tag_entry_bounds::tag_value_report(refused, req)
}

/// The report of an operation whose `@length` refusal is the SERVICE's own ([`enum_body`]):
/// the tagging layer's clause first, then the shared wording narrowed to the enumerated class.
fn reported_enum_body(
    refused: &[(Violation, SubmittedEcho)],
    req: &RtRequest,
    _input_schema: &'static Schema,
) -> Option<Refused> {
    super::tag_entry_bounds::tag_value_report(refused, req).or_else(|| enum_body(refused))
}

/// The report of an operation carrying one of the sub-documents this service parses itself
/// ([`PARSED_SUB_DOCUMENTS`]): the tagging layer's clause, then that sub-document's own
/// refusal, then the shared wording for the two classes the body validator answers for
/// everywhere else in the same body.
fn reported_sub_document_body(
    refused: &[(Violation, SubmittedEcho)],
    req: &RtRequest,
    _input_schema: &'static Schema,
) -> Option<Refused> {
    super::tag_entry_bounds::tag_value_report(refused, req)
        .or_else(|| parsed_sub_document_body(refused, PARSED_SUB_DOCUMENTS))
        .or_else(|| length_or_enum_body(refused))
}

/// The member an AI AGENT's own configuration document travels at
/// (`smithy_query(query="operation",operation="CreateAIAgent,UpdateAIAgent")`: both writes
/// carry it as `configuration`, targeting the `AIAgentConfiguration` union), as a violation
/// path spells one.
///
/// That document is one this service parses itself, exactly as the two in
/// [`PARSED_SUB_DOCUMENTS`] are: the recorded answer to a `configuration` whose
/// `answerGenerationAIGuardrailId` is outside the `@pattern` `UuidWithQualifier` declares is
/// the body validator's fixed sentence, which names neither the member nor the value nor the
/// expression — not the per-member constraint sentence the service states for a `@pattern`
/// broken ELSEWHERE in the same body. So the subtree is what decides it, not the class and not
/// the depth, and the rule is the configuration document's wherever one travels.
///
/// What that parser answers for is a value WITHIN the document ([`strictly_inside_member`]):
/// the document is `@required`, and a request that carries none broke a rule about the member
/// rather than about anything inside it, so it keeps the clause this endpoint states for a
/// member that must not be null.
const PARSED_AI_AGENT_CONFIGURATION: &[&str] = &["configuration"];

/// How the door words a refused body whose every violation sits INSIDE one of
/// `sub_documents`: the body validator's error code and its one fixed sentence, whichever
/// constraint class was broken.
///
/// [`parsed_sub_document_body`] narrowed to the values within such a document — see
/// [`PARSED_AI_AGENT_CONFIGURATION`] for why that narrowing is the document's own fact.
fn parsed_sub_document_value(
    refused: &[(Violation, SubmittedEcho)],
    sub_documents: &[&str],
) -> Option<Refused> {
    let answered = !refused.is_empty()
        && refused.iter().all(|(violation, _)| {
            sub_documents
                .iter()
                .any(|member| strictly_inside_member(&violation.path, member))
        });
    answered.then(|| Refused {
        code: BAD_REQUEST_EXCEPTION.to_string(),
        message: INVALID_REQUEST_BODY.to_string(),
    })
}

/// The report of the two AI-agent writes, which carry that document: the tagging layer's
/// clause, then the configuration document's own refusal, then the shared wording for the two
/// classes the body validator answers for everywhere else in the same body.
fn reported_ai_agent_configuration_body(
    refused: &[(Violation, SubmittedEcho)],
    req: &RtRequest,
    _input_schema: &'static Schema,
) -> Option<Refused> {
    super::tag_entry_bounds::tag_value_report(refused, req)
        .or_else(|| parsed_sub_document_value(refused, PARSED_AI_AGENT_CONFIGURATION))
        .or_else(|| length_or_enum_body(refused))
}

/// Serve one operation behind a door this table words differently, under the same modelled
/// name [`FrontDoorTable::serve`] would file it under.
fn serve_reporting<O: Operation + ::smithy_server_runtime::ErasedOperation + 'static>(
    table: &mut OperationRoutingTable,
    operation: O,
    report: ::service_common::front_door::BodyReport,
) {
    table.add_operation(
        O::NAME,
        Box::new(FrontDoor::over_reporting::<O>(
            restoring_elided_values(operation),
            report,
        )),
    );
}

/// `operation` behind the layer that states a clause's value half as the request carried it,
/// WHOLE, leaving a `@sensitive` member's withheld — the one every door of [`table`] is served
/// over ([`FrontDoorTable::restoring_elided_values`]), for the operations this module serves by
/// hand rather than through that table.
///
/// Needed wherever an operation is served: the framework's own walk renders a refused value
/// through a ceiling of its own (a byte-bounded prefix plus a marker naming the byte count),
/// which is text AWS never emits, and that is a fact about the ENDPOINT rather than about one
/// of its operations.
fn restoring_elided_values<O: Operation + ::smithy_server_runtime::ErasedOperation + 'static>(
    operation: O,
) -> Box<dyn ErasedOperation> {
    Box::new(
        QuotedRefusals::over_restoring_elided_values_keeping_withheld::<O>(Box::new(operation)),
    )
}

/// Serve one operation IN FRONT of the door, under the same modelled name
/// [`FrontDoorTable::serve`] would file it under: the operation is handed the request
/// untouched, so every constraint its input declares is refused by the service itself
/// (`crate::service::EmulatedService::override_refusal`) in the modelled
/// `ValidationException` with AWS's constraint-violation sentence.
///
/// For an operation whose own recorded refusal of a body value outside a `@length` bound or
/// an enumerated type's value set is that modelled sentence rather than the door's fixed
/// one. Nothing is reworded here: the operation simply never passes the layer whose words
/// are not its recorded ones.
fn serve_modelled<O: Operation + ::smithy_server_runtime::ErasedOperation + 'static>(
    table: &mut OperationRoutingTable,
    operation: O,
) {
    table.add_operation(O::NAME, restoring_elided_values(operation));
}

/// Serve one content operation behind the authorization stage ahead of its door
/// ([`ContentRouteAuthorized`]), under the same modelled name.
fn serve_authorized<O: Operation + ::smithy_server_runtime::ErasedOperation + 'static>(
    table: &mut OperationRoutingTable,
    operation: O,
) {
    table.add_operation(
        O::NAME,
        Box::new(ContentRouteAuthorized::<O, _>::new(
            FrontDoor::over_reporting::<O>(restoring_elided_values(operation), reported_body),
        )),
    );
}

/// Serve one content operation in FRONT of the door ([`serve_quoting`]) and behind the
/// authorization stage ahead of THAT, under the same modelled name: the two layers an
/// operation needs when its own recorded answers put it in front of the door and its route
/// carries a `contentId`.
fn serve_authorized_quoting<O: Operation + ::smithy_server_runtime::ErasedOperation + 'static>(
    table: &mut OperationRoutingTable,
    operation: O,
) {
    table.add_operation(
        O::NAME,
        Box::new(ContentRouteAuthorized::<O, _>::new(
            QuotingSubmittedCollections::new(operation, stated_clause()),
        )),
    );
}

/// Serve one operation carrying a message-template attributes document behind its door, with
/// the stage that admits an EMPTY attribute value in front of that door, under the same
/// modelled name.
///
/// `operation` is asked for TWO instances of the same operation, both built from the same
/// shared engine: one is served behind the door and one is what the stage in front of it calls
/// `handle` on for the request it serves past the walk
/// ([`super::unenforced_attribute_minimum`]).
fn serve_admitting_empty_attributes<O: Operation + ::smithy_server_runtime::ErasedOperation + 'static>(
    table: &mut OperationRoutingTable,
    document: &'static str,
    report: ::service_common::front_door::BodyReport,
    operation: impl Fn() -> O,
) {
    table.add_operation(
        O::NAME,
        Box::new(EmptyAttributeValuesAdmitted::new(
            operation(),
            FrontDoor::over_reporting::<O>(restoring_elided_values(operation()), report),
            document,
        )),
    );
}

/// Serve the message-template CREATE behind the three layers its own recorded answers put in
/// front of it, under the same modelled name: the stage that admits an EMPTY attribute value
/// ([`super::unenforced_attribute_minimum`]), then a door narrowed to the enumerated class
/// ([`enum_body`]), then the layer that quotes a refused value in full while leaving a
/// `@sensitive` member's withheld.
///
/// Two instances of the operation are built from the same shared engine, for the reason
/// [`serve_admitting_empty_attributes`] states.
fn serve_message_template_create<Eng: Send + Sync + 'static>(
    table: &mut OperationRoutingTable,
    engine: &Arc<Eng>,
) {
    type Create<Eng> = crate::ops::create_message_template::CreateMessageTemplate<Eng>;
    let restoring: Box<dyn ErasedOperation> = Box::new(
        QuotedRefusals::over_restoring_elided_values_keeping_withheld::<Create<Eng>>(Box::new(
            Create::new(Arc::clone(engine)),
        )),
    );
    let door = FrontDoor::over_reporting::<Create<Eng>>(restoring, reported_enum_body);
    table.add_operation(
        <Create<Eng> as Operation>::NAME,
        Box::new(EmptyAttributeValuesAdmitted::new(
            Create::new(Arc::clone(engine)),
            door,
            DEFAULT_ATTRIBUTES,
        )),
    );
}

/// Serve the quick-response SEARCH behind a door of its own, with the layer that states a
/// constraint one element of a filter's or a query's value list broke served BETWEEN that door
/// and the operation, under the same modelled name.
///
/// Both layers are needed and neither can do the other's work: the door reads each violated
/// member's BINDING off the operation's input schema, which is the only place a body violation
/// can be told from one bound to the URI, and the layer behind it re-reads the request for the
/// COLLECTION a grouped clause quotes, which no wording seam is handed. The door is asked
/// first, so a body it answers for never reaches the grouping layer, and a request neither
/// refuses is handed to the operation untouched.
fn serve_grouping_search<Eng: Send + Sync + 'static>(
    table: &mut OperationRoutingTable,
    engine: &Arc<Eng>,
) {
    type Search<Eng> = crate::ops::search_quick_responses::SearchQuickResponses<Eng>;
    // The largest value one clause may quote is the shared ceiling: this model's filter and
    // query values are declared far below it (`len 1..2048` and `len 1..1024`), so no clause of
    // this operation is ever elided and none is sized by the request either.
    let grouped: Box<dyn ErasedOperation> = Box::new(
        QuotedRefusals::over_grouping_elements_quoting_up_to::<MAX_RESTORED_ECHO, Search<Eng>>(
            Box::new(Search::new(Arc::clone(engine))),
            stated_search_refusal,
        ),
    );
    table.add_operation(
        <Search<Eng> as Operation>::NAME,
        Box::new(FrontDoor::over_reporting::<Search<Eng>>(
            grouped,
            reported_enum_body,
        )),
    );
}

/// The error code every operation of this model declares for input it will not accept, and
/// the only constraint-refusal code any of them declares
/// (`smithy_query(query="operation",operation="CreateContent,UpdateContent")`).
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// What this endpoint states about a constraint clause of the operations served IN FRONT of
/// the door: the modelled error code the refusal carries, the order a quoted map's entries are
/// stated in, and that the value a clause quotes is the WHOLE value the request carried.
///
/// A map reaches the layer that refuses it as a TABLE keyed on each entry's own key, not as
/// the list the request wrote, so the order the clause states its entries in is the order
/// that table is walked ([`in_hashed_entry_order`], the tree's one derivation of it) rather
/// than the order they were sent in: the recorded refusal of an eleven-entry `metadata` map
/// states the entries in that order, and the order the request carried them in is not a
/// property of the value that was refused.
///
/// The value half is the request's own, however long it was: an AWS constraint clause quotes
/// the value that broke the constraint as the request carried it, while the framework's walk
/// renders it through a ceiling of its own — a byte-bounded prefix plus a marker naming the
/// byte count, which is text AWS never emits and in which a caller comparing the echo against
/// what it sent cannot find its own value ([`StatedClause::restoring_elided_values`]). Neither
/// operation served under this clause declares a `@sensitive` member
/// (`smithy_query(query="shape",shape="CreateContentRequest,UpdateContentRequest")`), so no
/// value this endpoint withholds is restored by it.
fn stated_clause() -> StatedClause {
    StatedClause::under(VALIDATION_EXCEPTION)
        .ordering_entries(in_hashed_entry_order)
        .restoring_elided_values()
}

/// The shapes of this model that declare the VALUE lists a quick-response search filters and
/// queries on, by the member path a clause about one is stated at
/// ([`stated_search_value_set`]).
///
/// Both shapes declare a member spelled `values` and they do NOT declare the same element
/// shape (`smithy_query(query="shape",shape="QuickResponseFilterValueList,QuickResponseQueryValueList")`:
/// a filter value is `len 1..2048`, a query value `len 1..1024`), so which list a clause is
/// about is decided by the path it is stated at rather than by the member's own name.
fn declaring_search_shape(collection: &str) -> Option<&'static Schema> {
    if inside_member(collection, "searchExpression.filters") {
        return Some(&QuickResponseFilterField::SCHEMA);
    }
    if inside_member(collection, "searchExpression.queries") {
        return Some(&QuickResponseQueryField::SCHEMA);
    }
    None
}

/// The requirement a clause about one of those value lists states: the ELEMENT shape's whole
/// declared constraint set, read off the shape that declares the list and nested in AWS's
/// `Member must satisfy constraint: [ … ]` sentence.
///
/// `None` for every other member path, which keeps the clause the framework's walk wrote.
fn stated_search_value_set(collection: &str) -> Option<String> {
    let declaring = declaring_search_shape(collection)?;
    let declared = element_constraint_set(&[declaring], declaring_member(collection))?;
    let requirements: Vec<String> = declared
        .into_iter()
        .map(|kind| stated_requirement(kind, unanchored, in_declared_value_order))
        .collect();
    Some(element_set_requirement(&requirements))
}

/// How this endpoint states a quick-response search refused for a constraint one ELEMENT of a
/// filter's or a query's value list broke: at the LIST member, quoting the collection that
/// member held and nesting the element shape's whole declared set.
///
/// The framework's walk reports such a constraint at the element (`<list>.<position>.member`)
/// with the one requirement that failed, where AWS reports it at the list, quotes the list the
/// request carried and states every requirement the element shape declares — so two offending
/// values of one list are ONE validation error about one member. The collection is the value
/// no violation carries and only the request can answer, which is why this is stated here
/// rather than in the service's refusal seam, and every other clause of the refusal is the
/// shared one (`::service_common::validation_message::aws_validation_refusal_over_elements_stating`,
/// which words the envelope, the member paths and every requirement).
fn stated_search_refusal(
    refusal: &Refusal,
    quoted_collection: &dyn Fn(&str) -> Option<String>,
) -> Option<Refused> {
    ::service_common::validation_message::aws_validation_refusal_over_elements_stating(
        refusal,
        unanchored,
        quoted_collection,
        stated_search_value_set,
    )
}

/// Serve `operation` in FRONT of the door, so a clause about a bounded COLLECTION member of
/// its input quotes the collection the request submitted rather than the walk's own summary
/// of that collection's size.
///
/// A request this wrapper does not refuse is handed to the operation untouched, so every
/// other refusal of it — a `@pattern`, a `@range`, an absent `@required` member, a value
/// bound to the URI — is still the service's own
/// (`crate::service::EmulatedService::override_refusal`).
fn serve_quoting<O: Operation + ::smithy_server_runtime::ErasedOperation + 'static>(
    table: &mut OperationRoutingTable,
    operation: O,
) {
    table.add_operation(
        O::NAME,
        Box::new(QuotingSubmittedCollections::new(operation, stated_clause())),
    );
}

/// Every modelled operation of this service, each served where its OWN recorded answer puts
/// it and keyed by its own modelled name, so the rule is applied by ONE code path rather
/// than per operation.
///
/// Behind the door: the WORDING is the shared one
/// ([`::service_common::front_door::length_or_enum_body`]): it answers for the two classes
/// the recorded body validator refuses — a `@length` bound and an enumerated type's value
/// set — with the code and the sentence that layer states, and declines every other class
/// (a `@pattern`, an absent `@required` member, a `@range`) so such a refusal is left whole
/// to the service behind the door. Both views of this one endpoint pass it, which is what
/// makes them word a refused body identically by construction.
///
/// An operation that binds nothing to the body — a read whose only member is its path label
/// — simply never has a body violation to find, which the door reads off its input schema,
/// so it is served there too and nothing has to decide which of those to list.
///
/// In FRONT of the door: the content operations ([`serve_quoting`], which also quotes the
/// collection a clause about one is about) and the retrieval and session-message write
/// ([`serve_modelled`]), whose recorded answer to a body outside a modelled `@length` bound
/// or an enumerated type's value set is the operation's own modelled `ValidationException`
/// with AWS's constraint-violation sentence. They are the only ones listed by hand, each
/// beside the recording that puts it there.
pub fn table<Eng: Send + Sync + 'static>(engine: &Arc<Eng>) -> OperationRoutingTable {
    let mut door = FrontDoorTable::reporting(reported_body).restoring_elided_values();
    door.serve(crate::ops::activate_message_template::ActivateMessageTemplate::new(Arc::clone(
        engine,
    )))
    .serve(crate::ops::create_ai_agent_version::CreateAIAgentVersion::new(Arc::clone(engine)))
    .serve(crate::ops::create_ai_guardrail::CreateAIGuardrail::new(Arc::clone(engine)))
    .serve(crate::ops::create_ai_guardrail_version::CreateAIGuardrailVersion::new(Arc::clone(
        engine,
    )))
    .serve(crate::ops::create_ai_prompt::CreateAIPrompt::new(Arc::clone(engine)))
    .serve(crate::ops::create_ai_prompt_version::CreateAIPromptVersion::new(Arc::clone(engine)))
    .serve(crate::ops::create_assistant::CreateAssistant::new(Arc::clone(engine)))
    .serve(crate::ops::create_content_association::CreateContentAssociation::new(Arc::clone(
        engine,
    )))
    .serve(crate::ops::create_message_template_attachment::CreateMessageTemplateAttachment::new(
        Arc::clone(engine),
    ))
    .serve(crate::ops::create_message_template_version::CreateMessageTemplateVersion::new(
        Arc::clone(engine),
    ))
    .serve(crate::ops::create_session::CreateSession::new(Arc::clone(engine)))
    .serve(crate::ops::deactivate_message_template::DeactivateMessageTemplate::new(Arc::clone(
        engine,
    )))
    .serve(crate::ops::delete_ai_agent::DeleteAIAgent::new(Arc::clone(engine)))
    .serve(crate::ops::delete_ai_agent_version::DeleteAIAgentVersion::new(Arc::clone(engine)))
    .serve(crate::ops::delete_ai_guardrail::DeleteAIGuardrail::new(Arc::clone(engine)))
    .serve(crate::ops::delete_ai_guardrail_version::DeleteAIGuardrailVersion::new(Arc::clone(
        engine,
    )))
    .serve(crate::ops::delete_ai_prompt::DeleteAIPrompt::new(Arc::clone(engine)))
    .serve(crate::ops::delete_ai_prompt_version::DeleteAIPromptVersion::new(Arc::clone(engine)))
    .serve(crate::ops::delete_assistant::DeleteAssistant::new(Arc::clone(engine)))
    .serve(crate::ops::delete_assistant_association::DeleteAssistantAssociation::new(
        Arc::clone(engine),
    ))
    .serve(crate::ops::delete_content_association::DeleteContentAssociation::new(Arc::clone(
        engine,
    )))
    .serve(crate::ops::delete_import_job::DeleteImportJob::new(Arc::clone(engine)))
    .serve(crate::ops::delete_knowledge_base::DeleteKnowledgeBase::new(Arc::clone(engine)))
    .serve(crate::ops::delete_message_template::DeleteMessageTemplate::new(Arc::clone(engine)))
    .serve(crate::ops::delete_message_template_attachment::DeleteMessageTemplateAttachment::new(
        Arc::clone(engine),
    ))
    .serve(crate::ops::delete_quick_response::DeleteQuickResponse::new(Arc::clone(engine)))
    .serve(crate::ops::get_ai_agent::GetAIAgent::new(Arc::clone(engine)))
    .serve(crate::ops::get_ai_guardrail::GetAIGuardrail::new(Arc::clone(engine)))
    .serve(crate::ops::get_ai_prompt::GetAIPrompt::new(Arc::clone(engine)))
    .serve(crate::ops::get_assistant::GetAssistant::new(Arc::clone(engine)))
    .serve(crate::ops::get_assistant_association::GetAssistantAssociation::new(Arc::clone(
        engine,
    )))
    .serve(crate::ops::get_content_association::GetContentAssociation::new(Arc::clone(engine)))
    .serve(crate::ops::get_import_job::GetImportJob::new(Arc::clone(engine)))
    .serve(crate::ops::get_knowledge_base::GetKnowledgeBase::new(Arc::clone(engine)))
    .serve(crate::ops::get_message_template::GetMessageTemplate::new(Arc::clone(engine)))
    .serve(crate::ops::get_next_message::GetNextMessage::new(Arc::clone(engine)))
    .serve(crate::ops::get_quick_response::GetQuickResponse::new(Arc::clone(engine)))
    .serve(crate::ops::get_recommendations::GetRecommendations::new(Arc::clone(engine)))
    .serve(crate::ops::get_session::GetSession::new(Arc::clone(engine)))
    .serve(crate::ops::list_ai_agent_versions::ListAIAgentVersions::new(Arc::clone(engine)))
    .serve(crate::ops::list_ai_agents::ListAIAgents::new(Arc::clone(engine)))
    .serve(crate::ops::list_ai_guardrail_versions::ListAIGuardrailVersions::new(Arc::clone(
        engine,
    )))
    .serve(crate::ops::list_ai_guardrails::ListAIGuardrails::new(Arc::clone(engine)))
    .serve(crate::ops::list_ai_prompt_versions::ListAIPromptVersions::new(Arc::clone(engine)))
    .serve(crate::ops::list_ai_prompts::ListAIPrompts::new(Arc::clone(engine)))
    .serve(crate::ops::list_assistant_associations::ListAssistantAssociations::new(Arc::clone(
        engine,
    )))
    .serve(crate::ops::list_assistants::ListAssistants::new(Arc::clone(engine)))
    .serve(crate::ops::list_content_associations::ListContentAssociations::new(Arc::clone(
        engine,
    )))
    .serve(crate::ops::list_contents::ListContents::new(Arc::clone(engine)))
    .serve(crate::ops::list_import_jobs::ListImportJobs::new(Arc::clone(engine)))
    .serve(crate::ops::list_knowledge_bases::ListKnowledgeBases::new(Arc::clone(engine)))
    .serve(crate::ops::list_message_template_versions::ListMessageTemplateVersions::new(
        Arc::clone(engine),
    ))
    .serve(crate::ops::list_message_templates::ListMessageTemplates::new(Arc::clone(engine)))
    .serve(crate::ops::list_messages::ListMessages::new(Arc::clone(engine)))
    .serve(crate::ops::list_models::ListModels::new(Arc::clone(engine)))
    .serve(crate::ops::list_quick_responses::ListQuickResponses::new(Arc::clone(engine)))
    .serve(crate::ops::list_spans::ListSpans::new(Arc::clone(engine)))
    .serve(crate::ops::list_tags_for_resource::ListTagsForResource::new(Arc::clone(engine)))
    .serve(crate::ops::notify_recommendations_received::NotifyRecommendationsReceived::new(
        Arc::clone(engine),
    ))
    .serve(crate::ops::put_feedback::PutFeedback::new(Arc::clone(engine)))
    .serve(crate::ops::query_assistant::QueryAssistant::new(Arc::clone(engine)))
    .serve(crate::ops::register_assistant_replica_key::RegisterAssistantReplicaKey::new(
        Arc::clone(engine),
    ))
    .serve(crate::ops::register_knowledge_base_replica_key::RegisterKnowledgeBaseReplicaKey::new(
        Arc::clone(engine),
    ))
    .serve(crate::ops::remove_assistant_ai_agent::RemoveAssistantAIAgent::new(Arc::clone(
        engine,
    )))
    .serve(crate::ops::remove_knowledge_base_template_uri::RemoveKnowledgeBaseTemplateUri::new(
        Arc::clone(engine),
    ))
    .serve(crate::ops::search_content::SearchContent::new(Arc::clone(engine)))
    .serve(crate::ops::search_message_templates::SearchMessageTemplates::new(Arc::clone(
        engine,
    )))
    .serve(crate::ops::search_sessions::SearchSessions::new(Arc::clone(engine)))
    .serve(crate::ops::start_content_upload::StartContentUpload::new(Arc::clone(engine)))
    .serve(crate::ops::tag_resource::TagResource::new(Arc::clone(engine)))
    .serve(crate::ops::untag_resource::UntagResource::new(Arc::clone(engine)))
    .serve(crate::ops::update_ai_guardrail::UpdateAIGuardrail::new(Arc::clone(engine)))
    .serve(crate::ops::update_ai_prompt::UpdateAIPrompt::new(Arc::clone(engine)))
    .serve(crate::ops::update_assistant_ai_agent::UpdateAssistantAIAgent::new(Arc::clone(
        engine,
    )))
    .serve(crate::ops::update_knowledge_base_template_uri::UpdateKnowledgeBaseTemplateUri::new(
        Arc::clone(engine),
    ))
    .serve(crate::ops::update_message_template_metadata::UpdateMessageTemplateMetadata::new(
        Arc::clone(engine),
    ))
    .serve(crate::ops::update_quick_response::UpdateQuickResponse::new(Arc::clone(engine)))
    .serve(crate::ops::update_session::UpdateSession::new(Arc::clone(engine)))
    .serve(crate::ops::update_session_data::UpdateSessionData::new(Arc::clone(engine)));
    let mut table = door.finish();
    // The content operations, served in FRONT of the door: the recorded answer to a
    // `CreateContent` with more `metadata` entries than the modelled maximum, and to an
    // `UpdateContent` with such a map or with a `title` past its modelled maximum, is the
    // operation's own modelled `ValidationException` carrying AWS's constraint-violation
    // sentence — which names the member, the requirement and the offending value — rather
    // than the door's fixed sentence.
    serve_quoting(
        &mut table,
        crate::ops::create_content::CreateContent::new(Arc::clone(engine)),
    );

    // The retrieval and the session-message write, served in FRONT of the door: the
    // recorded answer to a `Retrieve` whose `retrievalQuery` is past its `@length` maximum,
    // and to a `SendMessage` whose `type` is outside `MessageType`, is the operation's own
    // modelled `ValidationException` carrying AWS's constraint-violation sentence — which
    // names the member and the requirement, and the value where the model does not mark the
    // member `@sensitive` — rather than the door's fixed sentence.
    serve_modelled(&mut table, crate::ops::retrieve::Retrieve::new(Arc::clone(engine)));
    serve_modelled(
        &mut table,
        crate::ops::send_message::SendMessage::new(Arc::clone(engine)),
    );

    // The quick-response write, served in FRONT of the door: the recorded answer to a
    // `CreateQuickResponse` whose `description` or `name` is past its modelled `@length`
    // maximum is the operation's own modelled `ValidationException` carrying AWS's
    // constraint-violation sentence — which names the member, the requirement and the value
    // — rather than the door's fixed sentence. Its TAGS are still the tagging layer's to
    // state, which is the one class its report answers for.
    serve_reporting(
        &mut table,
        crate::ops::create_quick_response::CreateQuickResponse::new(Arc::clone(engine)),
        reported_modelled_body,
    );

    // The one operation whose out-of-set enum refusal is the service's own.
    serve_reporting(
        &mut table,
        crate::ops::start_import_job::StartImportJob::new(Arc::clone(engine)),
        reported_length_body,
    );

    // The message-template create, served behind a door narrowed to the enumerated class, with
    // the layer that quotes a clause's value in full between that door and the operation: the
    // recorded answer to a `defaultAttributes` value past the `@length` maximum its attribute
    // shape declares is the operation's own modelled `ValidationException` carrying AWS's
    // constraint-violation sentence — which names the member path the value sat at and, for
    // these `@sensitive` attribute members, no value at all — rather than the door's fixed
    // sentence. The stage ahead of both admits an EMPTY attribute value, the one modelled
    // requirement this endpoint does not apply.
    serve_message_template_create(&mut table, engine);

    // The other two operations carrying such a document, each behind the shared door with that
    // same stage in front of it: the requirement the endpoint does not apply is the ATTRIBUTE
    // VALUE shape's, so it goes unapplied wherever a document built from that shape travels.
    serve_admitting_empty_attributes(&mut table, DEFAULT_ATTRIBUTES, reported_enum_body, || {
        crate::ops::update_message_template::UpdateMessageTemplate::new(Arc::clone(engine))
    });
    serve_admitting_empty_attributes(&mut table, RENDER_ATTRIBUTES, reported_enum_body, || {
        crate::ops::render_message_template::RenderMessageTemplate::new(Arc::clone(engine))
    });

    // The two creates carrying a sub-document this service parses itself
    // ([`PARSED_SUB_DOCUMENTS`]): a constraint broken INSIDE one of them is refused by the body
    // validator whichever class it was, while the same body's other members keep the two
    // classes that layer answers for everywhere else.
    serve_reporting(
        &mut table,
        crate::ops::create_knowledge_base::CreateKnowledgeBase::new(Arc::clone(engine)),
        reported_sub_document_body,
    );
    serve_reporting(
        &mut table,
        crate::ops::create_assistant_association::CreateAssistantAssociation::new(Arc::clone(
            engine,
        )),
        reported_sub_document_body,
    );

    // The two AI-agent writes, each carrying the configuration document this service parses
    // itself ([`PARSED_AI_AGENT_CONFIGURATION`]): a constraint broken INSIDE it is refused by
    // the body validator whichever class it was, while the same body's other members keep the
    // two classes that layer answers for everywhere else.
    serve_reporting(
        &mut table,
        crate::ops::create_ai_agent::CreateAIAgent::new(Arc::clone(engine)),
        reported_ai_agent_configuration_body,
    );
    serve_reporting(
        &mut table,
        crate::ops::update_ai_agent::UpdateAIAgent::new(Arc::clone(engine)),
        reported_ai_agent_configuration_body,
    );

    // The quick-response search, served behind a door narrowed to the enumerated class and, in
    // front of the operation but BEHIND that door, the layer that states a constraint one
    // element of a filter's or a query's value list broke at the list member
    // ([`stated_search_refusal`]): the recorded answer to a filter value past its `@length`
    // maximum is that clause, while a token outside an enumerated type's value set stays the
    // door's own fixed sentence.
    serve_grouping_search(&mut table, engine);

    // Every content operation whose route carries a `contentId`: the content read, its
    // summary, the delete and the update, each served behind the authorization stage ahead
    // of the layer it was already served through.
    serve_authorized(
        &mut table,
        crate::ops::get_content::GetContent::new(Arc::clone(engine)),
    );
    serve_authorized(
        &mut table,
        crate::ops::get_content_summary::GetContentSummary::new(Arc::clone(engine)),
    );
    serve_authorized(
        &mut table,
        crate::ops::delete_content::DeleteContent::new(Arc::clone(engine)),
    );
    serve_authorized_quoting(
        &mut table,
        crate::ops::update_content::UpdateContent::new(Arc::clone(engine)),
    );
    table
}
