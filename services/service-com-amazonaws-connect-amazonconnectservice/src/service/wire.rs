// SPDX-License-Identifier: CC0-1.0

//! The wire form of the FAILURES of this service's operations: the body member a modelled
//! exception reports its explanatory text in, and how the layer in FRONT of a handler names (or
//! does not name) an error shape.
//!
//! Amazon Connect's surface is fronted by more than one stack, and the operations this module
//! names are served through the newer one. Three facts of that stack's wire cannot be expressed
//! by the model, so they are stated here, once; each names the operations it is applied to, and no
//! response of any other operation of this service is touched:
//!
//! * THE MEMBER — the operations in [`LOWERCASE_DETAIL_OPERATIONS`]. Every error document one of
//!   those operations answers with reports the text of the failure under the lowercase wire key
//!   `message`, whatever member name the model declares that text under. Each error shape of this
//!   model declares exactly one text member and spells it `Message`
//!   (`smithy_query(query="shape",shape="ResourceNotFoundException,InvalidParameterException",model_path="services/service-com-amazonaws-connect-amazonconnectservice/smithy-model/com-amazonaws-connect-amazonconnectservice.json")`
//!   reports `{"Message": {"target": "Message"}}` for each), and the JSON codecs key a member by
//!   its `@jsonName` or else by its member name — neither of which this model makes lowercase.
//!   The recorded refusals of the contact and metric operations beside them DO key it `Message`,
//!   so the key is a fact of the plane rather than of the model. Keyed otherwise, a client
//!   reading one of these operations' refusals finds no text at all — an SDK substitutes the
//!   empty string for a key the document does not carry — so the sentence reaches nobody. The
//!   same holds the OTHER way round on the plane whose validation refusals are stated under one
//!   of this model's own error shapes ([`MODELLED_VALIDATION_ERROR_OPERATIONS`]) while its
//!   failures travel under `Message`: the layer that renders such a refusal writes its text into
//!   its own synthetic shape's lowercase member, so the document names a modelled shape and
//!   carries no member that shape declares — and the text is moved back to the member the model
//!   declares, the one those operations' recorded refusals key it in.
//! * THE VALIDATION SHAPE'S FORM. A value that plane's own validation refuses is answered under
//!   [`VALIDATION_SHAPE`], which this model declares for no operation, and named in that layer's
//!   own form: the shape name, a `:`, and the locator of the namespace that declares it — on the
//!   operations of that same newer stack ([`LOWERCASE_DETAIL_OPERATIONS`]), whose recorded
//!   refusals carry it, while the older stack's operations beside them name the same shape bare. A
//!   modelled error one of this service's HANDLERS answers names its shape bare, so only the
//!   validation shape is qualified. Where that plane's own recordings carry a refused REQUEST
//!   VALUE under one of the operation's modelled errors instead
//!   ([`MODELLED_VALIDATION_ERROR_OPERATIONS`]), the service's refusal seam states that shape and
//!   no locator reaches it.
//! * THE BODY REJECTION — the operations named by [`GATEWAY_READ_BODY_MEMBERS`], whose request
//!   body that gateway reads. A violation naming a member the model binds to the request BODY is
//!   the body the gateway in front of the operation could not read against the model, whatever the
//!   value broke — a member the model requires that the request did not carry, a value outside the
//!   set its member's enum admits, a number outside a declared range, a string or list outside a
//!   declared length, at any depth — so the request never reaches the service: the gateway refuses
//!   it under its OWN error shape ([`BODY_REJECTION_SHAPE`]) and with its own fixed sentence, in a
//!   document that carries that sentence alone — no body discriminator, because the shape is the
//!   gateway's rather than one of this model's — and that reflects back neither the member path nor
//!   the value the caller sent. A violation naming a member the URI binds (a label, a query
//!   parameter) is no body at all and keeps the validation envelope above, which
//!   names the member path. The service's refusal seam states the shape and the sentence
//!   (`crate::service::EmulatedService::override_refusal`) and notes the class for this module,
//!   which is the only place that can see the rendered response.
//!
//! * THE SHAPE IN THE HEADER ALONE — the operations named by
//!   [`SHAPE_IN_THE_HEADER_ALONE_OPERATIONS`], whose recorded refusals name their error shape in
//!   `x-amzn-errortype` and carry, as the whole body, the error shape's own modelled members: for
//!   a refusal those operations supply no text for, an EMPTY JSON object. The framework's JSON
//!   renderers write the discriminator into every error body, so it is dropped for those
//!   operations, and the member rule above still decides which key their text travels under.
//!
//! None of the four is this service's alone, so none is written here:
//! [`service_common::error_detail_member::with_renamed_detail_member`] moves the member,
//! [`service_common::error_type_locator`] owns both the qualified form and the dropping of the
//! body's discriminator, and [`service_common::restated_refusal`] is the plumbing that carries
//! the refusal seam's words to the rendered response. This module states WHICH of them an
//! operation takes, and nothing else about a response changes: the status, the routing, the
//! request deserialization and every success body stay with the framework.

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use aws_smithy_schema_server::constraints::{Violation, ViolationKind};
use service_common::error_detail_member::with_renamed_detail_member;
use service_common::error_type_locator::{
    header_shape_named, namespace_locator, with_error_type_locator, without_error_shape_in_body,
    ERROR_TYPE_HEADER,
};
use service_common::restated_refusal::RestatedRefusalOperation;
use smithy_server_runtime::{ErasedOperation, Service};

/// The operations served through the newer stack whose failure TEXT travels in the lowercase wire
/// key, whose wire facts this module states.
///
/// Read off the recorded refusals of this service: each of these answers `$.message`, while the
/// contact and metric operations beside them answer `$.Message` — the whole data-table VALUE plane
/// and the test-case plane, whose recorded constraint refusals carry their text under that key
/// even where the shape they name is one of this model's own (see
/// [`MODELLED_VALIDATION_ERROR_OPERATIONS`]), and whose recorded not-found for an identifier it
/// could not resolve carries it there too (the test-case execution START). An operation not named
/// here
/// keeps the member its error shape's model declares and the shape the framework named, so
/// adding an operation to this service changes nothing about how it answers until its own
/// recordings say it belongs here.
pub const LOWERCASE_DETAIL_OPERATIONS: &[&str] = &[
    "BatchCreateDataTableValue",
    "BatchDeleteDataTableValue",
    "BatchDescribeDataTableValue",
    "BatchUpdateDataTableValue",
    "EvaluateDataTableValues",
    "ListDataTableValues",
    "ListTestCaseExecutions",
    "StartTestCaseExecution",
];

/// The operations whose REQUEST-VALIDATION refusals the recorded wire carries under one of their
/// OWN modelled errors rather than under the validation layer's shape, each with the shape it
/// carries them under.
///
/// The data-table VALUE plane: its recorded refusals of a value past an attribute name's bound, of
/// a page size past its range and of an empty value list each carry the validation envelope — the
/// member path and the rule it broke — under `InvalidRequestException`, which is the same error the
/// evaluation beside them is recorded stating the same envelope under
/// (`crate::ops::evaluate_data_table_values`), so the plane states it in one voice. Listing the
/// batch DELETE states that same wording for the one plane rather than a second voice for it, and
/// the EVALUATION is listed on its own recordings: its refusal of a nested attribute name the
/// published expression does not admit carries that same envelope under that same modelled error,
/// which is the one its handler already states for every member it judges itself.
///
/// The v1 METRIC endpoints are the other plane here, and they carry it under the error they answer
/// for a parameter they cannot act on (`InvalidParameterException`), which is what their own
/// recorded refusal of a sort criteria past its member's bound names — the same shape every other
/// refusal those two endpoints state names, so one request's fault is one error class to a client
/// whichever layer found it. The two are listed together because they are one plane: a member one
/// of them judges this way is judged this way by the other.
///
/// An operation NOT listed here keeps the shape the layer that refused it named: the validation
/// layer's own, which the recorded refusals of the test-case plane carry instead.
pub const MODELLED_VALIDATION_ERROR_OPERATIONS: &[(&str, &str)] = &[
    ("BatchCreateDataTableValue", INVALID_REQUEST_SHAPE),
    ("BatchDeleteDataTableValue", INVALID_REQUEST_SHAPE),
    ("BatchDescribeDataTableValue", INVALID_REQUEST_SHAPE),
    ("BatchUpdateDataTableValue", INVALID_REQUEST_SHAPE),
    ("EvaluateDataTableValues", INVALID_REQUEST_SHAPE),
    ("ListDataTableValues", INVALID_REQUEST_SHAPE),
    ("GetCurrentMetricData", INVALID_PARAMETER_SHAPE),
    ("GetMetricData", INVALID_PARAMETER_SHAPE),
];

/// The modelled error the data-table value plane states a request-validation refusal under: the one
/// this service words an invalid REQUEST with, which every operation of that plane declares.
pub const INVALID_REQUEST_SHAPE: &str = "InvalidRequestException";

/// The modelled error the v1 metric endpoints state one under: the one this service words a
/// parameter it cannot act on with, which both of them declare.
pub const INVALID_PARAMETER_SHAPE: &str = "InvalidParameterException";

/// The modelled error shape the operation BEING SERVED states a request-validation refusal under,
/// or `None` for an operation that keeps the shape the layer that refused it named.
///
/// For the refusal seam, which the framework hands no request: the operation comes from the scope
/// [`LAYER`] opens, exactly as [`gateway_read_every_member`] reads it, so no shape is stated for
/// an operation this module says nothing about.
#[must_use]
pub fn modelled_validation_error() -> Option<&'static str> {
    let operation = service_common::restated_refusal::served_operation()?;
    MODELLED_VALIDATION_ERROR_OPERATIONS
        .iter()
        .find(|(named, _)| *named == operation)
        .map(|(_, shape)| *shape)
}

/// The operations whose request BODY the gateway in FRONT of them reads, each with the input
/// schema this service's model generated for it.
///
/// WHICH of an operation's members that gateway read is not written here: it is read off those
/// bindings ([`service_common::front_door::binds_to_body`]) — a member the model binds to a
/// label, a query parameter, a header or the query-parameter map travels in the URI, and every
/// other member is the body — so no list of member names is kept beside the model, and none can
/// drift from it.
///
/// An operation is listed once its own recordings show that gateway's refusal in front of it, and
/// both contact media-processing operations are, because they are the one plane: the start's
/// recorded refusal of a body it could not read carries that shape and that sentence, and the
/// stop beside it words a body rejection identically rather than in a second voice (no violation
/// can reach it today — both of its members carry `skip_validation` in `crate::ops::types` — so
/// listing it states the wording rather than changing an answer). The three metric endpoints are
/// listed on the same evidence: the recorded refusal of an off-enum `Filters.Channels` value, of
/// an absent `HistoricalMetrics` and of an off-enum `FailureMode` beside them all carry that
/// shape and that one sentence, and the three are one plane with each other. The test-case
/// execution START and the contact-attribute UPDATE are listed on their own recordings too: the
/// start's recorded refusal of a body member sent as a JSON number, and the update's of a
/// `@required` member sent as `null`, each carry that shape and that one sentence rather than a
/// member-by-member constraint report. An operation NOT listed is one no recording puts behind
/// that gateway, so its refusals keep the framework's.
///
/// The list is what this service's own seam needs and what
/// [`service_common::front_door::FrontDoor`] would otherwise remove: that wrapper answers a
/// refused body with the shared document, which NAMES the shape in the body, while the document
/// this service's gateway is recorded answering carries the sentence alone (see
/// `service_common::front_door::rejection` against `restate` below). So the split is the
/// shared module's and only the document is this service's.
///
/// It is also the table [`crate::service::unreadable_body`] reads: a body that gateway could not
/// READ at all — a member carrying a value of a class its modelled type cannot be read from — is
/// refused by that same gateway, in the same document, before the operation behind it runs. So
/// an operation is listed here once, and both halves of what that gateway does to a body follow.
pub const GATEWAY_READ_BODY_MEMBERS: &[(&str, &::aws_smithy_schema::Schema)] = &[
    (
        "EvaluateDataTableValues",
        crate::ops::types::EVALUATE_DATA_TABLE_VALUES_INPUT_SCHEMA,
    ),
    (
        "ListTestCaseExecutions",
        crate::ops::types::LIST_TEST_CASE_EXECUTIONS_INPUT_SCHEMA,
    ),
    (
        "StartContactMediaProcessing",
        crate::ops::types::START_CONTACT_MEDIA_PROCESSING_INPUT_SCHEMA,
    ),
    (
        "StopContactMediaProcessing",
        crate::ops::types::STOP_CONTACT_MEDIA_PROCESSING_INPUT_SCHEMA,
    ),
    (
        "GetCurrentMetricData",
        crate::ops::types::GET_CURRENT_METRIC_DATA_INPUT_SCHEMA,
    ),
    (
        "GetMetricData",
        crate::ops::types::GET_METRIC_DATA_INPUT_SCHEMA,
    ),
    (
        "GetMetricDataV2",
        crate::ops::types::GET_METRIC_DATA_V2_INPUT_SCHEMA,
    ),
    (
        "StartTestCaseExecution",
        crate::ops::types::START_TEST_CASE_EXECUTION_INPUT_SCHEMA,
    ),
    (
        "UpdateContactAttributes",
        crate::ops::types::UPDATE_CONTACT_ATTRIBUTES_INPUT_SCHEMA,
    ),
];

/// The member name this model declares the text of a failure under, in every one of its error
/// shapes.
const MODELLED_MESSAGE_MEMBER: &str = "Message";

/// The wire key the operations above report that text under.
const WIRE_MESSAGE_KEY: &str = "message";

/// The error shapes the operations above declare, by the wire code they render under — the
/// bodies the member rule owns.
///
/// Source: this service's own model
/// (`smithy_query(query="operation",operation="EvaluateDataTableValues,ListTestCaseExecutions")`
/// -> these six, each declaring one `Message` member). A failure whose class is not one of them
/// keeps the member the layer that rendered it wrote its text in.
const MODELLED_ERROR_SHAPES: &[&str] = &[
    "AccessDeniedException",
    "InternalServiceException",
    "InvalidParameterException",
    "InvalidRequestException",
    "ResourceNotFoundException",
    "ThrottlingException",
];

/// The operations whose refusal DOCUMENT names no error shape at all: the class of the failure
/// travels in `x-amzn-errortype` and the body carries the error shape's own modelled members and
/// nothing else — which, for a refusal this service supplies no text for, is an EMPTY JSON object.
///
/// That is what `restJson1` prescribes and what the recorded refusals of the contact-attribute
/// UPDATE carry: its not-found for an identifier it could not resolve is answered with the status,
/// the shape in that header, and `{}` as the whole body — no discriminator and no sentence (the
/// handler supplies none, `crate::state::resource_not_found_without_a_sentence`). The framework's
/// own JSON renderers write the discriminator into every error body, which is right for the AWS
/// JSON family and wrong here, so it is dropped for the operations listed
/// ([`service_common::error_type_locator::without_error_shape_in_body`]).
///
/// An operation NOT listed keeps the body the framework rendered, discriminator and all, until its
/// own recordings say otherwise — so adding an operation to this service changes nothing about how
/// it answers.
pub const SHAPE_IN_THE_HEADER_ALONE_OPERATIONS: &[&str] = &["UpdateContactAttributes"];

/// `resp` as one of [`SHAPE_IN_THE_HEADER_ALONE_OPERATIONS`] answers it: the failure's text under
/// the member this model declares it in, and no error shape named in the body.
///
/// Public because a layer that answers such a request BEFORE its operation runs
/// ([`crate::service::absent_mandatory_parameter`]) renders its own response and has to state the
/// same two facts over it.
#[must_use]
pub fn as_the_shape_in_the_header_alone(resp: RtResponse) -> RtResponse {
    without_error_shape_in_body(with_renamed_detail_member(
        resp,
        MODELLED_ERROR_SHAPES,
        WIRE_MESSAGE_KEY,
        MODELLED_MESSAGE_MEMBER,
    ))
}

/// Whether the operation being served is one whose refusal document names no error shape.
///
/// For the restatement, which is handed no operation: it reads the operation out of the scope
/// [`LAYER`] opens, exactly as [`serving_a_lowercase_detail_operation`] does.
fn serving_an_operation_that_names_its_shape_in_the_header_alone() -> bool {
    service_common::restated_refusal::served_operation().is_some_and(|operation| {
        SHAPE_IN_THE_HEADER_ALONE_OPERATIONS.contains(&operation.as_str())
    })
}

/// The shape the validation layer in FRONT of this service's handlers names when it refuses a
/// value, which this model declares for no operation at all: the recorded refusals that carry
/// that layer's own envelope name it, and the modelled errors the handlers themselves answer
/// name their own shapes instead.
pub const VALIDATION_SHAPE: &str = "ValidationException";

/// The namespace that validation layer declares its shape under, which its locator names. It is
/// the layer's own namespace rather than this service's, because the shape is the layer's: a
/// client that reads the whole header value sees where the refusal came from.
const VALIDATION_NAMESPACE: &str = "com.amazon.coral.validate";

/// The error shape the gateway in front of these operations names when it refuses a request body
/// it could not read against the model: the shape every REST front door names
/// ([`service_common::front_door::BAD_REQUEST_EXCEPTION`]), which this service's model declares
/// nowhere.
///
/// The gateway answers that refusal as `400` with the sentence
/// [`service_common::front_door::INVALID_REQUEST_BODY`] and this shape in `x-amzn-errortype`,
/// before the request reaches the service at all, which is why neither the shape nor the sentence
/// is one of the service's own — and neither is written here.
pub use service_common::front_door::BAD_REQUEST_EXCEPTION as BODY_REJECTION_SHAPE;

/// The words the gateway in front of these operations refuses a request body it could not read
/// with, noted by this service's refusal seam so the restatement below recognises that one
/// refusal class. It is a note, not a second copy of the sentence: the seam states the words.
pub const BODY_REJECTION_NOTE: &str = "body-rejection";

/// The per-operation layer `service.rs` serves the operations above through: it delegates to the
/// operation this service's routing table names and then states the wire facts that apply to that
/// operation over whatever it answered.
pub const LAYER: RestatedRefusalOperation = RestatedRefusalOperation::new(restate);

/// How an operation answers: the response the framework rendered, with the member the text
/// travels in and the way an error shape is named (or not named) corrected.
fn restate(req: &RtRequest, resp: RtResponse, noted: Option<String>) -> RtResponse {
    // The request decides nothing here: which operation was served is read from the scope this
    // layer opens, and the rest is read off the response.
    let _ = req;
    let reported = if serving_a_lowercase_detail_operation() {
        with_renamed_detail_member(
            resp,
            MODELLED_ERROR_SHAPES,
            MODELLED_MESSAGE_MEMBER,
            WIRE_MESSAGE_KEY,
        )
    } else if modelled_validation_error().is_some() {
        // An operation whose recorded failures carry the member its model declares, whose
        // request-validation refusals are stated under one of the model's OWN error shapes
        // ([`MODELLED_VALIDATION_ERROR_OPERATIONS`]): the layer that renders such a refusal writes
        // the text into its own synthetic shape's lowercase member, so the document would name a
        // modelled shape and carry no member that shape declares at all — and a client reading
        // that error finds no sentence, because an SDK substitutes the empty string for a detail
        // key the document does not carry. The text is moved back to the member the model declares
        // it under, which is the one those operations' recorded refusals key it in. A refusal one
        // of these HANDLERS answered already carries that member and no other, so this moves
        // nothing on it.
        with_renamed_detail_member(
            resp,
            MODELLED_ERROR_SHAPES,
            WIRE_MESSAGE_KEY,
            MODELLED_MESSAGE_MEMBER,
        )
    } else {
        // An operation whose recorded failures carry the member its model declares keeps it:
        // only the body-rejection shape below is this gateway's rather than the service's.
        resp
    };
    if noted.as_deref() == Some(BODY_REJECTION_NOTE) {
        // The gateway's own refusal document carries the sentence alone: the shape it names is
        // the gateway's, in the header, and the body names none. The status, that sentence and
        // every header stay as they were rendered.
        return without_error_shape_in_body(reported);
    }
    if serving_an_operation_that_names_its_shape_in_the_header_alone() {
        // The same half of that document, for every refusal of an operation whose recorded wire
        // names its error shape in the header alone: only the discriminator goes, so the status,
        // the headers and the shape's own members stay as they were rendered.
        return as_the_shape_in_the_header_alone(reported);
    }
    with_located_validation_shape(reported)
}

/// `resp` with the error shape its header names qualified by the validation layer's locator,
/// when that is the shape the response carries AND the operation being served is one of the newer
/// stack's; unchanged otherwise.
///
/// The FORM is that stack's, not this service's: the recorded refusals of the operations whose
/// failure text travels in the lowercase wire key ([`LOWERCASE_DETAIL_OPERATIONS`], the data-table
/// value plane and the test-case plane) carry the shape name, a `:` and the locator, while the
/// contact and metric operations beside them — the OLDER stack, whose refusals carry the member
/// their model declares — name the same shape bare. So the locator follows the same plane the
/// member does, and is applied to the same operations.
///
/// Only that one shape is qualified: a modelled error of this service is named bare, which is
/// what the recorded refusals of these operations carry, so the locator cannot leak onto a shape
/// the service itself answered.
fn with_located_validation_shape(resp: RtResponse) -> RtResponse {
    if !serving_a_lowercase_detail_operation() {
        return resp;
    }
    let names_validation_shape = resp
        .headers()
        .get(ERROR_TYPE_HEADER)
        .is_some_and(|named| header_shape_named(named) == VALIDATION_SHAPE);
    if names_validation_shape {
        return with_error_type_locator(resp, &namespace_locator(VALIDATION_NAMESPACE));
    }
    resp
}

/// Whether `req` names one of the operations above — the condition
/// `Service::override_operation` serves it through [`LAYER`] under, so every other request stays
/// with the generated routing table.
#[must_use]
pub fn claims(svc: &dyn Service, req: &RtRequest) -> bool {
    routing_key(svc, req).is_some_and(served_through_this_layer)
        && service_common::restated_refusal::routes(svc.definition(), req)
}

/// Whether `operation` is one whose wire this module states anything about: the member its
/// failure text travels in, or the shape the gateway in front of it names.
fn served_through_this_layer(operation: &str) -> bool {
    LOWERCASE_DETAIL_OPERATIONS.contains(&operation)
        || MODELLED_VALIDATION_ERROR_OPERATIONS
            .iter()
            .any(|(named, _)| *named == operation)
        || GATEWAY_READ_BODY_MEMBERS
            .iter()
            .any(|(named, _)| *named == operation)
}

/// The routing key the protocol this service declares resolves for `req`, or `None` for a
/// request that names none. It is the operation's own shape name, which is what
/// [`LOWERCASE_DETAIL_OPERATIONS`] names its operations by.
fn routing_key<'a>(svc: &dyn Service, req: &'a RtRequest) -> Option<&'a str> {
    svc.definition().protocol().routing_key(req).ok()
}

/// Whether the operation being served is one whose failure text travels in the lowercase wire
/// key.
///
/// For the restatement, which is handed no operation either: it reads the operation out of the
/// scope [`LAYER`] opens, so a wire fact that belongs to those operations is not stated for the
/// rest of the service.
fn serving_a_lowercase_detail_operation() -> bool {
    service_common::restated_refusal::served_operation()
        .is_some_and(|operation| LOWERCASE_DETAIL_OPERATIONS.contains(&operation.as_str()))
}

/// Whether every one of `violation_paths` names a member the gateway in front of the operation
/// being served READ — that is, whether this refusal is that gateway's: the body it could not
/// read against the model, rather than a value the service's own validation judged.
///
/// For the refusal seam, which the framework hands no request: the operation comes from the scope
/// [`LAYER`] opens ([`service_common::restated_refusal::served_operation`]), so no wording is
/// stated for an operation this module says nothing about. The split itself is the shared one
/// ([`service_common::front_door::binds_to_body`]), read off that operation's own input schema, so
/// a member nested inside a body member is placed with the member it hangs off and this module
/// states no rule of its own about a violation path.
#[must_use]
pub fn gateway_read_every_member<'paths>(
    violation_paths: impl IntoIterator<Item = &'paths str>,
) -> bool {
    let Some(operation) = service_common::restated_refusal::served_operation() else {
        return false;
    };
    let Some((_, input)) = GATEWAY_READ_BODY_MEMBERS
        .iter()
        .find(|(named, _)| *named == operation)
    else {
        return false;
    };
    violation_paths
        .into_iter()
        .all(|path| service_common::front_door::binds_to_body(input, path))
}

/// Whether `violations` are a request BODY that gateway could not READ: every one of them names a
/// member it reads ([`gateway_read_every_member`]) and at least one of them is of a class the READ
/// itself refuses — a member the model requires that the document did not carry, or a value
/// outside the set its member's enumerated type admits, neither of which becomes a value at all.
///
/// The other classes are NOT that gateway's, however deep in the body they sit: a string, a list
/// or a number outside a declared `@length`, `@range` or `@pattern` READ perfectly well, and what
/// refused it is the validation behind that gateway — which states where the value sat and what it
/// had to satisfy — or the operation's own published sentence for the limit it broke. A document
/// carrying both is the read's, because the read comes first: nothing of such a body became a
/// value for the later layers to judge.
#[must_use]
pub fn body_the_gateway_could_not_read(violations: &[Violation]) -> bool {
    !violations.is_empty()
        && gateway_read_every_member(violations.iter().map(|violation| violation.path.as_str()))
        && violations.iter().any(|violation| {
            matches!(
                violation.kind,
                ViolationKind::MissingRequiredMember | ViolationKind::EnumValue(_)
            )
        })
}

/// Erase [`LAYER`] for the seam that hands it back.
#[must_use]
pub fn layer() -> &'static dyn ErasedOperation {
    &LAYER
}
