// SPDX-License-Identifier: CC0-1.0

//! The `com-amazonaws-artifact-artifact` service: how it claims requests and how it words the
//! failures the framework hands back.
//!
//! EDIT THIS FILE. It is emitted once with working defaults and is never
//! regenerated, so a choice made here survives adding another service or
//! re-running the generator.
//!
//! `EmulatedService` is what the router mounts (`EmulatedService::new(engine)`).
//! It wraps the generated [`ServiceDefinition`], which carries the model-derived half
//! of this service — its identity, its wire protocol, and its operation routing
//! table — built from the Smithy model at compile time. You do not edit the
//! entry; you edit the behavioral seams below.
//!
//! Five opt-in seams are yours to change; every one defaults to the framework's
//! own behaviour, so an unedited service still routes and answers correctly:
//!
//! - `can_handle` — which requests this service claims. The default matches the
//!   request's resolved route key against this service's signing name. Edit it
//!   for anything the model does not express: a signing name shared by several
//!   services, or routing that keys on the access-key id.
//! - `override_operation` — serve a request the model's routing key cannot name
//!   correctly. The default returns `None`, so every request resolves through the
//!   generated routing table. Return `Some(op)` to route one yourself.
//! - `override_refusal` — how this service words a request the framework refused
//!   before any handler ran. The default returns `None`, keeping the framework's
//!   wording. See the inline note on that method for how to reword.
//! - `override_routing_error` — how this service words a request that reached it
//!   but named no modeled operation. The default returns `None`, so the entry
//!   renders the protocol-correct default (query -> 400 InvalidAction, awsJson ->
//!   404, …). Return `Some(resp)` to answer in your own envelope if desired.
//! - `override_framework_error` — how this service words a transport-level
//!   failure the orchestrator detects up front (e.g. a malformed `aws-chunked`
//!   body). The default returns `None`, keeping the entry's protocol-correct
//!   rendering. Return `Some(resp)` to reword it if desired.
//!
//! A sixth seam, `override_protocol`, is the one this service also takes: every timestamp
//! member of this model declares the `date-time` form, so the codec that reads and writes
//! one is the workspace's shared [`service_common::date_time_json::DateTimeRestJson`] — the
//! model's own `restJson1` in every other respect. Its millisecond rendering is what this
//! service answers for the instants it names itself; a published reporting-period boundary
//! is rendered at the width the report that states it carries, which is read off the stored
//! record ([`report_period_protocol`]).
//!
//! The model-derived half of this service — its identity, wire protocol, routing
//! table, and the default error renderers — lives in the generated `ServiceDefinition`
//! and is reached, not edited, through the one `definition` method below. You
//! do not write it; editing the entry would let this file drift from the model.
//!
//! ## The front door
//!
//! AWS Artifact is not reached directly: it is served through a gateway that, BEFORE
//! the service runs,
//!
//! 1. authorizes the resource the request targets, and refuses a target it cannot
//!    authorize with HTTP 401 `UnauthorizedException`;
//! 2. resolves whether the request carries the parameters the route REQUIRES of every
//!    request, and refuses one that does not with HTTP 400 `BadRequestException`, naming
//!    the parameters it is missing; and
//! 3. validates the request BODY against the modelled shape, and refuses a body it
//!    cannot bind with HTTP 400 `BadRequestException`.
//!
//! The ORDER is the gateway's own and is observable: authorization answers before any
//! request value is read, parameter presence before any value is judged, and a value's own
//! constraints last. Which is why a target it cannot authorize is refused 401 whatever
//! else the request got wrong, and a `@required` parameter the request carries no value
//! for — absent, or present and EMPTY, which is the same thing to a REST front end — is
//! reported as the missing parameter it is rather than as a value that failed its member's
//! constraints. An OPTIONAL parameter spelled empty is a value, and is judged as one.
//!
//! None of those shapes is in this service's model — the gateway answers before the service
//! is reached, so it answers in its own shapes — and none of those refusals is a modelled
//! error: a caller sees `UnauthorizedException` where the service itself would have
//! said `ResourceNotFoundException`, and `BadRequestException` where it would have
//! said `ValidationException`. The VALUES the request carries in its URI are then not the
//! gateway's concern: a `@httpQuery` or `@httpLabel` value outside its modelled
//! constraint is refused by THIS service, as its modelled 400 `ValidationException` —
//! the whole shape, `reason` and `fieldList` included, not a message on its own.
//!
//! [`EmulatedService::examine`] is those judgements for every request this service serves, reached
//! through [`Service::override_operation`] because all of them precede the modelled walk:
//! constraint validation runs before a handler, so a handler cannot answer ahead of it.
//! The framework's own boundary refusal cannot carry the modelled shape (the seam it
//! offers chooses an error code and a message, and nothing else), so a request whose
//! URI-bound value the model's constraints refuse is answered HERE, by
//! [`ConstraintRefusal`], in the one envelope `crate::state` words every such refusal in,
//! and one missing a required parameter by [`MissingParameterAnswer`].
//! `override_refusal` below stays as the wording of anything that still reaches that
//! boundary. The one judgement the gateway cannot make here is whether a well-formed
//! identifier names a resource the account holds — that is this service's state — so each
//! report handler makes it, through `crate::scaffolded::Scaffolded::unauthorized`, and
//! answers the same 401.
//!
//! What the gateway authorizes is the resource ARN it builds from the identifiers the
//! request carried, and a report resource is named by its id AND the version of it the
//! request asks for, so BOTH halves are judged there: an id outside `ReportId`'s syntax
//! and a version outside the values `VersionAttribute`'s `@range` admits each name no
//! resource to authorize, and each is refused 401 before anything the request carried is
//! validated. A version the model DOES admit names a resource, and whether this account's
//! catalog published it is the service's own question, answered as the modelled
//! `ResourceNotFoundException`.
//!
//! All of them are judgements about ONE operation's input, so each needs the operation the
//! request addresses. The protocol names it for every request that carries what its route
//! needs; a request that leaves a `@required` `@httpQuery` member out matches no route at
//! all, and it still addressed the operation its method and path address, so
//! [`addresses`] reads the name off the input schema's own `@http` binding for that one.
//! Without it such a request would never be judged and would be answered as an operation
//! this emulator does not serve — which is not what it was, whatever it then deserves.
//!
//! ## The document plane
//!
//! `ExportComplianceInquiry` hands out a PRESIGNED URL, and a presigned URL is a promise
//! that a caller can follow it: it names the endpoint the CALLER reached this emulator on
//! (`crate::state::document_url_host`), under the path
//! `crate::state::EXPORT_DOCUMENT_PATH_PREFIX` owns, which names no modelled operation.
//! Two seams carry it, the same pair any emulated data plane uses:
//!
//! - [`Service::can_handle`] also claims a request to a path this service publishes its
//!   exports at, so a fetch that carries neither a credential nor a host naming a service
//!   — which is every fetch of a URL this service handed out — is not answered
//!   `UnknownService`;
//! - [`Service::override_routing_error`] serves it. A document request names no modelled
//!   operation by construction, so the router reaches exactly this seam for it, and
//!   reaches it BEFORE authentication — which is what lets a presigned URL be followed
//!   without a signature, as a presigned URL is.
//!
//! What it serves is the document the export STORED
//! (`crate::state::InquiryExport::document`), rendered from the inquiry when the export
//! ran: a download is a pure read, and a URL whose export has since been released, or
//! that names another inquiry or another object, serves no document. The fetch is
//! authorised by the download token the announced URL carries
//! (`crate::state::InquiryExport::download_token`), the ONE thing a caller that was handed
//! the URL holds — the ids its path carries are minted from counters, so they authorise
//! nobody — and a fetch presenting no such token is refused `403`, as the report plane
//! below refuses a fetch carrying no term grant.
//!
//! Each announced URL is SIGNED, as a presigned URL is: the address carries the SigV4
//! query-string signature this service computed over it
//! (`crate::state::presigned_document_url`), and a fetch is judged against that signature
//! before anything is read ([`query_auth_refusal`]) — so an address with a signing field
//! stripped, a window extended by hand, another endpoint host or another document's path is
//! refused in the object store's own `<Error>` envelope rather than served.
//!
//! The REPORT and TERM documents `GetReport` and `GetTermForReport` hand out are served
//! the same way, by [`Documents`] under `crate::state::DOCUMENT_PATH_PREFIX`: their bytes
//! are PERSISTED beside the catalog record they belong to (`crate::state::Document`), so
//! the URL those operations announce resolves to a document this service holds rather
//! than to a dead locator. What the page says is the stored record and that the emulator
//! published it — an AWS report's own contents are AWS's and are not invented here. That
//! URL names the endpoint the CALLER reached this emulator on
//! (`crate::state::document_url_host`), because this emulator is what serves it. That
//! plane is authorised by the SAME kind of receipt: the term grant's `termToken`
//! (`crate::state::TermGrant::token`), minted per acceptance from no counter, is the one
//! thing a caller that accepted the term holds, so a fetch of a report or term document
//! presenting anything derivable is refused `403` too.

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse, StatusCode};
use aws_smithy_schema::serde::SerializableStruct;
use aws_smithy_schema::Schema;
use aws_smithy_schema_server::constraints::{path, validate, RangeTrait, Violation};
use aws_smithy_schema_server::ProtocolError;
use aws_smithy_types::body::SdkBody;
use smithy_server_runtime::{
    http, BoxFuture, DeserializableStruct, ErasedOperation, Operation, Refusal, Refused,
    ServerHttpProtocol, Service,
};
use std::marker::PhantomData;
use std::sync::Arc;

use crate::ops::types;
use crate::scaffolded::FrontDoorRefusal;

/// Which refusal the front door states for one request. The wire facts of each
/// (status, error code, message) live on [`FrontDoorRefusal`], not here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FrontDoorVerdict {
    /// The request targets a resource the gateway cannot authorize.
    Unauthorized,
    /// The request's body does not bind to the modelled shape.
    InvalidRequestBody,
}

/// What the pre-dispatch examination of one request concluded, when it refuses it.
///
/// Two layers answer before the modelled walk, and they are NOT the same refusal: the
/// gateway in front of this service judges the target and the body in its own shapes (see
/// the module docs), while a value the request carried in its URI is this service's own to
/// refuse, as the modelled `ValidationException`.
#[derive(Debug, Clone, PartialEq, Eq)]
enum PreDispatchRefusal {
    /// The gateway refuses the request before this service is reached.
    FrontDoor(FrontDoorVerdict),
    /// The request carries no value for parameters its operation requires of every
    /// request, named as the model names them. The front door resolves their PRESENCE
    /// before any value is judged, so this refusal precedes the constraints below.
    MissingParameters(Vec<String>),
    /// The model's own constraints refuse values the request carried in its URI; each
    /// violation names the member and what its value failed.
    InvalidInput(Vec<Violation>),
}

/// The kind of resource one request targets, as the gateway reads it.
///
/// The gateway authorizes the resource ARN it builds from the identifier the request
/// carried, so a value that is not a well-formed identifier of its kind names no
/// resource to authorize at all — which is why this judgement precedes the modelled
/// constraint validation that would otherwise refuse the same value as a
/// `ValidationException`.
#[derive(Debug, Clone, Copy)]
enum Target {
    /// A `reportId` (`ReportId`), as every report operation carries.
    Report,
    /// A `complianceInquiryId` (`InquiryId`), as every compliance-inquiry operation
    /// carries.
    ComplianceInquiry,
}

impl Target {
    /// Whether `identifier` can name a resource of this kind at all.
    ///
    /// The syntax of each id lives in `crate::state` beside the catalog it keys, and
    /// is the model's: `ReportId`'s `^report-[a-zA-Z0-9]{16}$` and `InquiryId`'s
    /// `^compliance-inquiry-[a-zA-Z0-9]{16}$`.
    fn names_a_resource(self, identifier: &str) -> bool {
        match self {
            Self::Report => crate::state::is_report_id(identifier),
            Self::ComplianceInquiry => crate::state::is_inquiry_id(identifier),
        }
    }
}

/// Which member of one operation's input carries the identifier of the resource the
/// request targets, and which kind of resource that identifier names.
///
/// The member is named as the MODEL declares it, rather than reached through a field of
/// the bound input, because the target is authorized ahead of everything else the
/// request carried — including whether the input binds at all, which it does not when a
/// member the shape requires is absent. Naming the member is what lets the identifier be
/// read off such a request too, by [`bound_member`], which matches the name against the
/// operation's own input schema.
#[derive(Debug, Clone, Copy)]
struct TargetMember {
    /// The input member the identifier travels in, as the model names it.
    member: &'static str,
    /// What an identifier that member carried names.
    kind: Target,
    /// The input member carrying the VERSION of the resource that identifier names, for a
    /// resource the service versions, and `None` for one it does not. A versioned
    /// resource is named by BOTH halves, so both are read off the request here; an
    /// operation whose input declares no such member names the resource's current
    /// version and is unaffected.
    version: Option<&'static str>,
}

/// The target of every operation that names a report: the model gives each of them the
/// same `reportId` member, so the pair is stated once rather than per operation.
const REPORT_TARGET: Option<TargetMember> = Some(TargetMember {
    member: "reportId",
    kind: Target::Report,
    // A report resource is named by its id AND the version of it a request asks for
    // (`arn:aws:artifact:…:report/<reportId>:<reportVersion>`), and the model gives every
    // report operation that names a version the same `reportVersion` member, so the pair
    // is stated once here too. An operation whose input declares no such member is
    // unaffected: there is nothing to read off such a request.
    version: Some("reportVersion"),
});

/// The target of every operation that names a compliance inquiry — `complianceInquiryId`
/// on each of them, whether the model binds it to the query string or to the body.
const INQUIRY_TARGET: Option<TargetMember> = Some(TargetMember {
    member: "complianceInquiryId",
    kind: Target::ComplianceInquiry,
    // A compliance inquiry is not versioned: no operation of this service names a version
    // of one, so there is no second half of its name to read.
    version: None,
});

/// One refusal the front door answers with, as a pre-dispatch operation.
///
/// WHY this is a seam and not a line in a handler: both refusals happen BEFORE the
/// modelled walk — the gateway authorizes the target and validates the body ahead of
/// the service — and the walk refuses a modelled constraint violation before any
/// handler runs, so neither answer is reachable from inside `handle`.
/// [`Service::override_operation`] is the one hook that sees the whole request ahead of
/// that walk, which is exactly what this needs.
struct FrontDoorAnswer(FrontDoorRefusal);

impl ErasedOperation for FrontDoorAnswer {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        _ctx: &'r smithy_server_runtime::OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(async move {
            // Rendered through the service's own protocol, so the front door's refusal
            // carries the same envelope (and the same `x-amzn-errortype` header) as
            // every other error this service answers. The status and the error code
            // come from the refusal itself: the shape is not in the model, so there is
            // no modelled error to read them off.
            svc.definition()
                .protocol()
                .serialize_error(
                    &self.0,
                    &crate::scaffolded::FRONT_DOOR_SCHEMA,
                    self.0.code,
                    self.0.status,
                )
                .unwrap_or_else(|e| svc.definition().framework_error_response(e, req))
        })
    }
}

/// Whether the member at `path` is carried in the request BODY.
///
/// Read off the member schema the model generated — a member with an HTTP location
/// (`@httpLabel`, `@httpQuery`, `@httpQueryParams`, `@httpHeader`,
/// `@httpPrefixHeaders`) travels in the URI, and everything else is body — so no
/// binding is listed here. The first path segment is the member: a violation deeper
/// inside a structure, union, list or map names the top-level member first, and that
/// member is what the request carries the value in.
fn body_bound(schema: &Schema, violated: &str) -> bool {
    let member = violated.split('.').next().unwrap_or(violated);
    schema
        .members()
        .iter()
        .any(|candidate| named(candidate).as_deref() == Some(member) && !carried_in_uri(candidate))
}

/// Whether this member schema binds its value somewhere in the request URI rather than
/// in the body: the five HTTP locations a member can occupy outside the payload.
fn carried_in_uri(member: &Schema) -> bool {
    member.http_label().is_some()
        || member.http_query().is_some()
        || member.http_query_params().is_some()
        || member.http_header().is_some()
        || member.http_prefix_headers().is_some()
}

/// The member's name as this service names a member everywhere it states one: the
/// model's member name, in the lowerCamel form a violation path and a `fieldList` entry
/// carry.
fn named(member: &Schema) -> Option<String> {
    member.member_name().map(path::member)
}

/// The value one named member of an operation's input carries in this request, read
/// through the PROTOCOL's own binding — `None` when the request carries no such value,
/// when the shape declares no such member, or when the value is not a string.
///
/// Reads that ONE member and nothing else, which is what lets it answer for a request
/// the operation's own input reader cannot complete: a shape whose required member is
/// absent yields no bound input to read a field off, while the members the request DID
/// carry are bound exactly as dispatch would bind them — the same query, path and body
/// binding, with the same decoding.
fn bound_member(
    protocol: &dyn ServerHttpProtocol,
    req: &RtRequest,
    schema: &'static Schema,
    member: &str,
) -> Option<String> {
    let mut deserializer = protocol.deserialize_input(req, schema).ok()?;
    let mut found = None;
    // The result is deliberately dropped: a walk that reads the wanted member and then
    // stops short of the end of the request still read it, and a walk that cannot read
    // the request at all answers `None` like one that found no such member.
    let _ = deserializer.read_struct(schema, &mut |candidate, d| {
        if found.is_some() {
            return Ok(());
        }
        if named(candidate).as_deref() == Some(member) {
            found = Some(d.read_string(candidate)?);
            return Ok(());
        }
        // A member the walk passes over still has its value in the body's document, and
        // only the codec that reads values can step over one, so a body member's value is
        // read and discarded to keep that codec in step with its own input. A URI-bound
        // member carries its value outside the body, where there is nothing to step over.
        if !carried_in_uri(candidate) {
            d.read_document(candidate)?;
        }
        Ok(())
    });
    found
}

/// Whether `req` is a call to the operation `name`, whose input `schema` carries the
/// method and URI the model binds that operation to.
///
/// `key` is the name the PROTOCOL resolved, which names the operation for every request
/// that carries what its route needs. A request that leaves a `@required` `@httpQuery`
/// member out matches NO route — the framework's lookup refuses a route the request
/// could not invoke — and yet such a request still addresses the operation its method
/// and path address, so with no key the name is read off the input schema's own `@http`
/// binding instead. Without that the pre-dispatch judgements never see the request and
/// it is answered as an operation this emulator does not serve, which is not what it was.
fn addresses(key: Option<&str>, req: &RtRequest, schema: &Schema, name: &str) -> bool {
    if let Some(key) = key {
        return key == name;
    }
    schema.http().is_some_and(|binding| {
        binding.method().eq_ignore_ascii_case(req.method())
            && path_matches(binding.uri(), &split_uri(req.uri()).0)
    })
}

/// Whether `path` is the `@http` URI `pattern` with its `@httpLabel` placeholders filled:
/// one path segment per `{label}`, and the whole remaining path for a greedy `{label+}`.
///
/// Only the pattern's PATH is matched; a query literal in the pattern selects between
/// routes, and selecting is what the protocol's own lookup does whenever it can.
fn path_matches(pattern: &str, path: &str) -> bool {
    let pattern = pattern.split('?').next().unwrap_or(pattern);
    let expected: Vec<&str> = pattern.trim_matches('/').split('/').collect();
    let actual: Vec<&str> = path.trim_matches('/').split('/').collect();
    for (index, segment) in expected.iter().enumerate() {
        let greedy = segment.starts_with('{') && segment.ends_with("+}");
        let label = segment.starts_with('{') && segment.ends_with('}');
        match actual.get(index) {
            // A greedy label takes every segment that is left, and there must be one.
            Some(_) if greedy => return true,
            Some(carried) if label => {
                if carried.is_empty() {
                    return false;
                }
            }
            Some(carried) if carried == segment => {}
            _ => return false,
        }
    }
    actual.len() == expected.len()
}

/// Run the pre-dispatch checks over one operation's request: the front door's three, and
/// this service's own refusal of a URI-bound value the model's constraints reject.
///
/// `target` names the member the resource the input targets travels in, for an operation
/// whose input carries an identifier, and `None` for one that does not. `required` names
/// the members that operation requires of every request, as the model declares them.
///
/// The input is read through the PROTOCOL's own binding against the operation's own
/// input schema, so the value judged is the value dispatch would hand the handler —
/// percent-decoding, query and body alike — and the constraints checked are the
/// model's, through the same validator the walk runs. Deserialization does not enforce
/// constraints, which is what lets the gateway judge a value the modelled constraint
/// would have refused.
///
/// The layering decides the order: the gateway answers ahead of this service, so an
/// unauthorizable target comes first, the parameters every request of the operation must
/// carry are resolved second, a body it cannot bind third, and only a request all of them
/// pass is refused for a value its URI carried. The order holds whatever the request LEFT
/// OUT — a member the shape requires and the request omits is one more thing the request
/// carried, at one more member, judged after the target like any value it did carry —
/// which is why the identifier is read off the request rather than off the bound input,
/// there being no bound input for such a request to read it off.
fn judge<I>(
    protocol: &dyn ServerHttpProtocol,
    req: &RtRequest,
    schema: &'static Schema,
    target: Option<TargetMember>,
    required: &[&str],
) -> Option<PreDispatchRefusal>
where
    I: DeserializableStruct + SerializableStruct,
{
    // 1. Authorize the target and 2. resolve the PRESENCE of the parameters this operation
    // requires of every request. Neither reads the operation's own input TYPE — both are
    // decided from the request and the model-derived schema — so they are compiled ONCE
    // for every operation rather than once per operation, which is what keeps this
    // function's per-operation copy to the one step that cannot be shared.
    if let Some(refusal) = before_the_input(protocol, req, schema, target, required) {
        return Some(refusal);
    }

    let mut deserializer = protocol.deserialize_input(req, schema).ok()?;
    let input = match I::deserialize(&mut *deserializer) {
        Ok(input) => input,
        Err(aws_smithy_schema::serde::SerdeError::MissingMember { member_name }) => {
            return Some(absent_member_refusal(schema, member_name))
        }
        // Anything else the codec could not read (a body that is not the protocol's
        // format at all) is left to the framework's own refusal: the gateway's answer to
        // it is not recorded.
        Err(_) => return None,
    };

    // 3. Validate the body, and 4. state the refusal the violations call for. Both of
    // those steps are the same whatever operation is being judged, so they are decided
    // once rather than once per operation: only the two steps above read the operation's
    // own input type, and the ONE copy of this function's body is what the rest of it
    // compiles to.
    refusal_for(schema, validate(&input, schema))
}

/// Steps 1 and 2 of [`judge`], the ones that read no input TYPE: the refusal a request is
/// answered with before its input is bound at all, or `None` when it reaches the binding.
///
/// The ORDER is the front door's: the resource the request targets is authorized before
/// anything the request carried is judged, and the parameters the route requires are
/// resolved before any value is.
fn before_the_input(
    protocol: &dyn ServerHttpProtocol,
    req: &RtRequest,
    schema: &'static Schema,
    target: Option<TargetMember>,
    required: &[&str],
) -> Option<PreDispatchRefusal> {
    if let Some(refusal) = unauthorized_target(protocol, req, schema, target) {
        return Some(refusal);
    }
    let missing = missing_parameters(req, schema, required);
    (!missing.is_empty()).then_some(PreDispatchRefusal::MissingParameters(missing))
}

/// Step 2 of [`judge`], for every operation at once: the parameters `required` names that
/// this request carries no value for, in the order they are listed.
///
/// A REST front end resolves whether the request carries the parameters its route requires
/// before it hands anything to the service, and a parameter present with an EMPTY value
/// carries no value: the two are one case, so both are reported as missing. Only the
/// parameters an operation REQUIRES are resolved this way — an optional one the request
/// spells empty is a value the service goes on to judge against the member's own
/// constraints.
///
/// Where each parameter travels is read off the operation's own input schema (its
/// `@httpQuery` name), and its value through the one query decoder the protocol binds a
/// `@httpQuery` member with, so this reading and the binding cannot disagree about a
/// spelling. A member the schema does not declare, or declares somewhere other than the
/// query string, has no query parameter to resolve and is left to the judgements after
/// this one.
fn missing_parameters(req: &RtRequest, schema: &Schema, required: &[&str]) -> Vec<String> {
    let (_, query) = split_uri(req.uri());
    required
        .iter()
        .filter(|member| {
            query_bound(schema, member).is_some_and(|parameter| {
                query_param(&query, parameter).is_none_or(|value| value.is_empty())
            })
        })
        .map(|member| (*member).to_string())
        .collect()
}

/// The query-string parameter one named member of this input travels in, or `None` when
/// the shape declares no such member or binds it somewhere other than the query string.
fn query_bound<'schema>(schema: &'schema Schema, member: &str) -> Option<&'schema str> {
    schema
        .members()
        .iter()
        .find(|candidate| named(candidate).as_deref() == Some(member))
        .and_then(|candidate| candidate.http_query())
        .map(|binding| binding.value())
}

/// Step 1 of [`judge`], for every operation at once: the refusal a request naming a target
/// this account cannot reach is answered with, or `None` when it names one it can.
///
/// A request that leaves out a member the shape requires still names the target it names, so
/// the identifier is read off the REQUEST rather than off a bound input. An identifier the
/// request carries no value for names nothing to authorize, and is left to the judgements
/// after it.
fn unauthorized_target(
    protocol: &dyn ServerHttpProtocol,
    req: &RtRequest,
    schema: &'static Schema,
    target: Option<TargetMember>,
) -> Option<PreDispatchRefusal> {
    let target = target?;
    let identifier = bound_member(protocol, req, schema, target.member);
    let names_nothing = identifier
        .as_deref()
        .is_some_and(|identifier| !target.kind.names_a_resource(identifier))
        || target
            .version
            .is_some_and(|member| !names_a_version(req, schema, member));
    names_nothing.then_some(PreDispatchRefusal::FrontDoor(FrontDoorVerdict::Unauthorized))
}

/// Whether the VERSION this request names at `member` is one a resource of its kind can
/// have.
///
/// A versioned resource is named by its identifier AND its version, so the ARN the gateway
/// authorizes is built from both — and a value that is not a version at all names no
/// resource to authorize, exactly as an identifier outside its own syntax does. What a
/// version can BE is the model's: the `@range` on the member that carries it, read off the
/// member schema rather than restated here. So this is a judgement about the NAME, not
/// about the catalog: a version the model admits and the resource never published is a
/// resource this service goes on to resolve, and reports as the modelled not-found.
///
/// A request naming no version names the resource's current version, and a value that is
/// no number at all is left to the judgements after this one, which read it as the member's
/// own type.
fn names_a_version(req: &RtRequest, schema: &Schema, member: &str) -> bool {
    let Some(parameter) = query_bound(schema, member) else {
        return true;
    };
    let Some(carried) = query_param(&split_uri(req.uri()).1, parameter) else {
        return true;
    };
    let Some(floor) = version_floor(schema, member) else {
        return true;
    };
    carried
        .parse::<f64>()
        .ok()
        .is_none_or(|version| version >= floor)
}

/// The lowest value the member `member` of this input may carry, as the model declares it
/// (`@range`'s minimum), or `None` where the model declares no floor.
fn version_floor(schema: &Schema, member: &str) -> Option<f64> {
    schema
        .members()
        .iter()
        .find(|candidate| named(candidate).as_deref() == Some(member))
        .and_then(|candidate| candidate.traits())
        .and_then(|traits| traits.get(&RangeTrait::TRAIT_ID))
        .and_then(|declared| declared.as_any().downcast_ref::<RangeTrait>())
        .and_then(|range| range.min)
}

/// The refusal a request that left out a member the shape requires is answered with.
///
/// A member the shape requires, absent from the BODY, is a body the gateway cannot bind. A
/// URI-bound one is a parameter the request does not carry, which the front door reports as
/// the missing parameter it is ([`missing_parameters`] resolves the ones an operation
/// declares; this is the same answer for one the codec reached first).
fn absent_member_refusal(schema: &'static Schema, member_name: String) -> PreDispatchRefusal {
    if body_bound(schema, &member_name) {
        PreDispatchRefusal::FrontDoor(FrontDoorVerdict::InvalidRequestBody)
    } else {
        PreDispatchRefusal::MissingParameters(vec![member_name])
    }
}

/// The refusal `violations` call for: a violation on a URI-bound member is NOT the gateway's
/// — the service refuses that one itself, as its modelled `ValidationException` — and a
/// request with no violation at all is refused by neither.
fn refusal_for(schema: &'static Schema, violations: Vec<Violation>) -> Option<PreDispatchRefusal> {
    if violations
        .iter()
        .any(|violation| body_bound(schema, &violation.path))
    {
        return Some(PreDispatchRefusal::FrontDoor(
            FrontDoorVerdict::InvalidRequestBody,
        ));
    }
    (!violations.is_empty()).then_some(PreDispatchRefusal::InvalidInput(violations))
}

/// Answers a request whose URI-bound values the model's own constraints refuse, in this
/// service's modelled `ValidationException` — the WHOLE shape, which declares `reason`
/// @required beside `message` and carries `fieldList` where the refused member is known.
///
/// WHY this is a seam and not the framework's boundary refusal: constraint validation runs
/// ahead of every handler, and the hook it offers a service
/// ([`Service::override_refusal`]) chooses an error code and a message and nothing else,
/// so the required `reason` cannot travel on it. [`Service::override_operation`] is the one
/// hook that sees the whole request ahead of that walk, which is what lets the refusal be
/// answered in the modelled shape — the same payload `crate::state` builds for every
/// field-validation refusal this service states itself.
///
/// The violations are derived from the request, by the same [`EmulatedService::examine`]
/// the routing decision used: nothing about one request is carried on this value, so one
/// instance serves every caller.
struct ConstraintRefusal<Eng> {
    /// The engine type this service's operations are named through; no store is read
    /// here, as a refusal of what the request CARRIED needs none.
    engine: PhantomData<fn() -> Eng>,
}

impl<Eng: Send + Sync + 'static> ErasedOperation for ConstraintRefusal<Eng> {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        _ctx: &'r smithy_server_runtime::OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(async move {
            let protocol = svc.definition().protocol();
            let violations = match EmulatedService::<::engine::InMemoryEngine>::examine(
                protocol, req,
            ) {
                Some(PreDispatchRefusal::InvalidInput(violations)) => violations,
                // Unreachable: this answer is routed to only for a request whose URI-bound
                // values the same examination refused, and it re-reads the same request.
                // Stated explicitly rather than folded into the arm above, so a routing
                // change that reached it leaves a record instead of a bare 400 — and
                // without failing the request on an invariant, which a refusal must never
                // do.
                other => {
                    ::tracing::warn!(
                        found = ?other,
                        "a request answered as a constraint refusal carried no modelled \
                         constraint violation"
                    );
                    Vec::new()
                }
            };
            match crate::state::constraint_violation_exception(&violations) {
                // Rendered through the service's own protocol, as every other modelled
                // error of this service is, with the status and the code the model
                // declares for the shape (`@error("client")`, `@httpError(400)`).
                Some(refusal) => protocol
                    .serialize_error(
                        &refusal,
                        &types::SCHEMA_VALIDATION_EXCEPTION,
                        VALIDATION_EXCEPTION_CODE,
                        VALIDATION_EXCEPTION_STATUS,
                    )
                    .unwrap_or_else(|e| svc.definition().framework_error_response(e, req)),
                // With no violation to state there is nothing this service can word, so
                // the framework answers the refusal itself, as it did before this seam.
                None => svc
                    .definition()
                    .framework_error_response(ProtocolError::Invalid(violations), req),
            }
        })
    }
}

/// The wire error code of this service's modelled input refusal (`__type` and
/// `x-amzn-errortype`), which is the shape's own name.
const VALIDATION_EXCEPTION_CODE: &str = "ValidationException";

/// The HTTP status the model declares for it (`@httpError(400)`).
const VALIDATION_EXCEPTION_STATUS: u16 = 400;

/// Answers a request that does not carry a parameter its operation requires of every
/// request, in the front door's own request shape — HTTP 400 `BadRequestException`, stating
/// the parameters the request is missing.
///
/// A seam for the same reason [`ConstraintRefusal`] is one: the front door resolves the
/// presence of those parameters BEFORE the service is reached, so no handler and no
/// boundary refusal of this service's can answer ahead of the modelled walk — and a request
/// that leaves out a `@required` `@httpQuery` member matches no route at all, so without
/// this seam it is answered as an operation this emulator does not serve.
///
/// The parameters are derived from the request, by the same [`EmulatedService::examine`]
/// the routing decision used, so nothing about one request is carried on this value and one
/// instance serves every caller.
struct MissingParameterAnswer<Eng> {
    /// The engine type this service's operations are named through; no store is read
    /// here, as a refusal of what the request CARRIED needs none.
    engine: PhantomData<fn() -> Eng>,
}

impl<Eng: Send + Sync + 'static> ErasedOperation for MissingParameterAnswer<Eng> {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        _ctx: &'r smithy_server_runtime::OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(async move {
            let protocol = svc.definition().protocol();
            let missing =
                match EmulatedService::<::engine::InMemoryEngine>::examine(protocol, req) {
                    Some(PreDispatchRefusal::MissingParameters(missing)) => missing,
                    // Unreachable for the same reason as in [`ConstraintRefusal`]: this
                    // answer is routed to only for a request the same examination found a
                    // parameter missing from, and it re-reads that request. Recorded
                    // rather than asserted, because a refusal must never fail a request on
                    // an invariant.
                    other => {
                        ::tracing::warn!(
                            found = ?other,
                            "a request answered as a missing-parameter refusal carried every \
                             parameter its operation requires"
                        );
                        Vec::new()
                    }
                };
            let refusal = crate::scaffolded::MissingRequestParameters::new(&missing);
            protocol
                .serialize_error(
                    &refusal,
                    &crate::scaffolded::FRONT_DOOR_SCHEMA,
                    crate::scaffolded::MissingRequestParameters::CODE,
                    crate::scaffolded::MissingRequestParameters::STATUS,
                )
                .unwrap_or_else(|e| svc.definition().framework_error_response(e, req))
        })
    }
}

/// What one document plane's store answered for one fetch: the three outcomes the serving
/// walk below has an answer for.
///
/// The bytes are BORROWED from the store they were read out of, so an authorised fetch
/// copies a document only when it is written to the response — and a `HEAD`, which carries
/// no body, copies none.
enum DocumentOutcome<'store> {
    /// No receipt this store holds authorises the fetch.
    Denied,
    /// The fetch is authorised, and the plane publishes no such document.
    Absent,
    /// The fetch is authorised and the document resolved: these bytes, under this type.
    Served {
        bytes: &'store [u8],
        content_type: &'store str,
    },
}

/// One of this service's document planes, as the one serving walk needs it.
///
/// The walk ([`serve_document`]) is the SAME for both planes, so it is written once; a
/// plane states only what is its own: which query parameter carries the receipt that
/// authorises a fetch, which store question authorises and resolves it, how the plane
/// words a store it cannot reach, and which fields its log line carries. The path parser
/// stays with the plane that publishes those paths, because that is also what decides
/// which requests this service claims ([`Service::can_handle`]).
trait DocumentPlane {
    /// What this plane's path parser read out of a request path: the document a fetch
    /// named.
    type Target;

    /// The query-string parameter the receipt that authorises a fetch of this plane's
    /// documents travels in.
    fn token_param(&self) -> &'static str;

    /// What this plane answers when the store it serves from cannot be reached.
    fn store_unavailable_message(&self) -> &'static str;

    /// Authorise the fetch and resolve the document it named, against the one store.
    ///
    /// One step, not two, because the authorisation rule and the lookup are the only
    /// things that differ between the planes; the ORDER they answer in is the walk's and
    /// is the same for both.
    fn resolve<'store>(
        &self,
        store: &'store crate::state::ComAmazonawsArtifactArtifactState,
        target: &Self::Target,
        token: &str,
    ) -> DocumentOutcome<'store>;

    /// Record a fetch this plane refused as unauthorised, in the plane's own fields.
    fn log_denied(&self, target: &Self::Target);

    /// Record a fetch this plane served, in the plane's own fields.
    fn log_served(&self, target: &Self::Target);
}

/// The ONE rule both document planes of this service serve a fetch under, so the two
/// cannot drift apart: the method policy, the store, the receipt the query string carries,
/// the order authorization and existence answer in, and the hand-off to
/// [`document_response`] are all decided here, once, for whichever plane is serving.
///
/// `target` is what the plane's own path parser read out of the request path, and `None`
/// for a path that plane publishes no document at — reported as absent, but only after the
/// method it was asked with, because a method this plane does not serve is refused as the
/// method it is whatever the path named.
///
/// A fetch is a pure READ: it answers the bytes the store holds and writes nothing, so
/// following one URL twice answers the same document and changes nothing a later caller
/// sees.
///
/// A document is READ, so `GET` carries it and `HEAD` reports its metadata without the
/// bytes; anything else is refused as the method it is.
///
/// DELIBERATE ORDERING: the address's own SIGNATURE answers first, because this plane
/// stands in for the object store a presigned download is served from and that store serves
/// what it signed ([`query_auth_refusal`]). Past it, authorization answers before existence,
/// so a path naming a document this
/// service does not hold is refused as unauthorised (403) rather than reported as absent —
/// a document URL is handed to ONE caller, and a 404 here would let anyone probe which ids
/// exist. Only a path the plane's rule authorises can be answered `404`, for an object that
/// plane does not publish. A fetch carrying NO token carries no receipt, so the empty token
/// is what the plane's rule is asked about.
fn serve_document<Eng, Plane>(
    engine: &Eng,
    req: &RtRequest,
    plane: &Plane,
    target: Option<Plane::Target>,
) -> RtResponse
where
    Eng: Send + Sync + 'static,
    Plane: DocumentPlane,
{
    if !matches!(req.method(), "GET" | "HEAD") {
        return method_not_allowed();
    }
    if let Some(refused) = query_auth_refusal(req) {
        return refused;
    }
    let Some(target) = target else {
        return document_error(404, "NoSuchKey", DOCUMENT_NOT_FOUND_MESSAGE);
    };
    let Some(state) = crate::state::service_state(engine) else {
        return document_error(
            500,
            "InternalServerException",
            plane.store_unavailable_message(),
        );
    };
    let (_, query) = split_uri(req.uri());
    let store = state.lock();
    let token = query_param(&query, plane.token_param()).unwrap_or_default();
    match plane.resolve(&store, &target, &token) {
        DocumentOutcome::Denied => {
            plane.log_denied(&target);
            document_error(403, "AccessDenied", crate::state::INVALID_TOKEN_MESSAGE)
        }
        DocumentOutcome::Absent => document_error(404, "NoSuchKey", DOCUMENT_NOT_FOUND_MESSAGE),
        DocumentOutcome::Served {
            bytes,
            content_type,
        } => {
            plane.log_served(&target);
            document_response(bytes, content_type, req.method() == "GET")
        }
    }
}

/// Serves a report or term document from the stored bytes [`crate::state`] holds.
///
/// This is the data plane behind the URL `GetReport` and `GetTermForReport` announce. It
/// is NOT a modelled operation — AWS serves those documents from a presigned S3 URL, and
/// this emulator serves them from its own endpoint, because a URL it announces has to
/// resolve. It only READS: a download neither consumes the grant it was authorised by
/// nor changes the document.
struct Documents<Eng> {
    engine: Arc<Eng>,
}

impl<Eng: Send + Sync + 'static> ErasedOperation for Documents<Eng> {
    fn run<'r>(
        &'r self,
        _svc: &'r dyn Service,
        req: &'r RtRequest,
        _ctx: &'r smithy_server_runtime::OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(async move {
            // Served by the one walk both document planes answer under, over the path
            // this plane publishes its documents at.
            serve_document(
                &*self.engine,
                req,
                &ReportDocumentPlane,
                parse_document_path(&split_uri(req.uri()).0),
            )
        })
    }

    /// Served without the framework's own signature check, and verified by this plane
    /// instead. A document URL is handed to a caller to fetch directly, so the fetch
    /// carries no SigV4 `Authorization` header: what it carries is the QUERY-STRING
    /// signature this service put on the address it announced
    /// (`crate::state::document_url_signature`), computed under the document planes' own
    /// key, which the framework's verifier — which checks a caller's SigV4 against the
    /// credentials the emulator minted — neither holds nor should. The term grant the
    /// address carries is what then authorises the fetch, and a fetch without one is
    /// refused. The modelled operations are unaffected — the router reads their schemes
    /// from the model, which this answer cannot weaken.
    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        Some(&[])
    }
}

/// What a document path named.
struct WantedDocument {
    kind: String,
    report_id: String,
    version: i64,
    object: String,
}

/// The report/term plane of [`serve_document`]: what is this plane's own about serving a
/// report or term document.
///
/// A download is authorised by the SAME rule `GetReport` applies, from the one place that
/// rule lives (`crate::state::ComAmazonawsArtifactArtifactState::download_authorised`):
/// only a grant covering the term governing the report authorises the fetch, whatever that
/// report's acceptance type. A path this rule authorises is then answered for the version
/// and the object the report publishes, and no others.
///
/// Carries nothing: the document a fetch names travels as the walk's target, so one
/// instance serves every caller.
struct ReportDocumentPlane;

impl DocumentPlane for ReportDocumentPlane {
    type Target = WantedDocument;

    fn token_param(&self) -> &'static str {
        crate::state::TERM_TOKEN_PARAM
    }

    fn store_unavailable_message(&self) -> &'static str {
        "the artifact report catalog is unavailable"
    }

    fn resolve<'store>(
        &self,
        store: &'store crate::state::ComAmazonawsArtifactArtifactState,
        target: &WantedDocument,
        token: &str,
    ) -> DocumentOutcome<'store> {
        let authorised = store
            .reports
            .get(&target.report_id)
            .is_some_and(|report| store.download_authorised(token, report));
        if !authorised {
            return DocumentOutcome::Denied;
        }
        match store
            .document(&target.kind, &target.report_id, target.version)
            .filter(|held| held.object == target.object)
        {
            Some(document) => DocumentOutcome::Served {
                bytes: &document.bytes,
                content_type: document.content_type,
            },
            None => DocumentOutcome::Absent,
        }
    }

    fn log_denied(&self, target: &WantedDocument) {
        ::tracing::info!(
            operation = "GetReportDocument",
            report_id = ?target.report_id,
            report_version = target.version,
            document_kind = ?target.kind,
            outcome = "denied",
            reason = "no term grant covers this report's term",
            "refused a document fetch"
        );
    }

    fn log_served(&self, target: &WantedDocument) {
        ::tracing::info!(
            operation = "GetReportDocument",
            report_id = ?target.report_id,
            report_version = target.version,
            document_kind = ?target.kind,
            outcome = "served",
            "served a document"
        );
    }
}

/// The document a data-plane path names, or `None` when the path is not one this service
/// publishes documents at.
///
/// Read through the one segment reader both document planes resolve a path with
/// ([`crate::state::decoded_path_segments`]), so every spelling of the announced path
/// names the same document.
fn parse_document_path(path: &str) -> Option<WantedDocument> {
    let segments = crate::state::decoded_path_segments(path, crate::state::DOCUMENT_PATH_PREFIX)?;
    let [kind, report_id, version, object] = segments.as_slice() else {
        return None;
    };
    Some(WantedDocument {
        kind: kind.clone(),
        report_id: report_id.clone(),
        version: version.strip_prefix('v')?.parse::<i64>().ok()?,
        object: object.clone(),
    })
}

/// Serve one stored document: its own bytes, under its own content type and length.
///
/// `with_body` is false for a `HEAD`, which reports a document's metadata without its
/// bytes. BOTH document planes of this service answer through here, so one service does
/// not serve its documents under two conventions.
fn document_response(bytes: &[u8], content_type: &str, with_body: bool) -> RtResponse {
    let body = if with_body {
        SdkBody::from(bytes.to_vec())
    } else {
        SdkBody::empty()
    };
    let mut response = RtResponse::new(status(200), body);
    response
        .headers_mut()
        .insert("content-type", content_type.to_string());
    response
        .headers_mut()
        .insert("content-length", bytes.len().to_string());
    response
}

/// A status this module answers with. Every call site passes a constant, so the
/// conversion cannot fail.
fn status(code: u16) -> StatusCode {
    StatusCode::try_from(code).expect("the data plane's statuses are valid constants")
}

/// A request URI's path and query string, in whichever form the request carries them:
/// an origin-form `/path?query`, or the absolute-form `https://host/path?query` an
/// SDK-built request carries.
///
/// Parsed with `::http::Uri` — the same parser [`Service::can_handle`] reads
/// `parts.uri.path()` from — so the request this service CLAIMS and the request it then
/// dispatches cannot disagree about which path was asked for. It is the one path reader
/// in this module: both document planes (the report documents below and the inquiry
/// exports above) resolve their path through it.
fn split_uri(uri: &str) -> (String, String) {
    if let Ok(parsed) = uri.parse::<::http::Uri>() {
        return (
            parsed.path().to_string(),
            parsed.query().unwrap_or_default().to_string(),
        );
    }
    // A form the URI parser will not accept is still matched the way it reads, rather
    // than discarded: split at the `?` that separates the two parts.
    match uri.split_once('?') {
        Some((path, query)) => (path.to_string(), query.to_string()),
        None => (uri.to_string(), String::new()),
    }
}

/// This service's wire protocol: the shared `restJson1` date-time codec, reading each
/// reporting-period boundary's fractional-second width off the stored report that states
/// it ([`crate::state::PublishedPeriodWidths`]) and rendering every other instant at the
/// width this service answers.
///
/// Built from the engine the service was handed, so the widths come from the SAME store the
/// handlers read. An engine this service's state cannot be reached through serves no report
/// at all, so there is no record to read a width from and the service's own width stands
/// for every instant.
fn report_period_protocol<Eng: Send + Sync + 'static>(
    engine: &Arc<Eng>,
) -> ::service_common::date_time_json::DateTimeRestJson {
    use ::service_common::date_time_json::DateTimeRestJson;

    match crate::state::service_state(&**engine) {
        Some(store) => DateTimeRestJson::per_record(Arc::new(
            crate::state::PublishedPeriodWidths::new(store),
        )),
        None => DateTimeRestJson::milliseconds(),
    }
}

/// The value `name` carries in a URL query string, decoded. `None` when the query string
/// does not carry it.
///
/// The grammar is NOT restated here: the pairs are split and decoded by the framework's
/// own query decoder (`aws_smithy_schema_server::query::parse_form_urlencoded`), which is
/// what the protocol's `@httpQuery` binding reads a request with, so the document plane
/// and the modelled operations cannot disagree about decoding (`+`, `%XX`, a valueless
/// key). First match wins, as a repeated key's first binding does.
fn query_param(query: &str, name: &str) -> Option<String> {
    ::aws_smithy_schema_server::query::parse_form_urlencoded(query.as_bytes())
        .into_iter()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value)
}

/// The `com-amazonaws-artifact-artifact` emulated service: the generated [`ServiceDefinition`] plus
/// the behavioral seams this file owns.
///
/// Generic over the engine type `Eng` so this file names no concrete engine; the
/// router builds one shared engine and hands it to `new`.
pub struct EmulatedService<Eng: Send + Sync + 'static> {
    entry: crate::ServiceDefinition<Eng>,
    /// The SAME shared engine the generated entry threads into every operation.
    ///
    /// Held here because the document plane is served from
    /// [`Service::override_routing_error`], which is not an operation and so has no
    /// `self.engine` of its own; it must read the one store the operations write, not a
    /// second copy.
    engine: Arc<Eng>,
    /// Answers a request whose targeted resource the front door cannot authorize.
    unauthorized: FrontDoorAnswer,
    /// Answers a request whose body the front door cannot bind to the modelled shape.
    invalid_request_body: FrontDoorAnswer,
    /// Answers a request that does not carry a parameter its operation requires.
    missing_parameters: MissingParameterAnswer<Eng>,
    /// Answers a request whose URI-bound values the model's own constraints refuse, in
    /// this service's modelled `ValidationException`.
    invalid_input: ConstraintRefusal<Eng>,
    /// Serves the report and term documents the control plane announces URLs for.
    documents: Documents<Eng>,
    /// This service's wire protocol, built ONCE here because
    /// [`Service::override_protocol`] hands back a borrow of it.
    protocol: ::service_common::date_time_json::DateTimeRestJson,
}

impl EmulatedService<::engine::InMemoryEngine> {
    /// Build this service from the shared engine. The engine is threaded into the
    /// generated [`ServiceDefinition`], which constructs each operation from it; the
    /// operation's behaviour lives in that operation's own `impl Operation`.
    pub fn new(engine: Arc<::engine::InMemoryEngine>) -> Self {
        Self {
            entry: crate::ServiceDefinition::new(Arc::clone(&engine)),
            engine: Arc::clone(&engine),
            unauthorized: FrontDoorAnswer(FrontDoorRefusal::unauthorized()),
            invalid_request_body: FrontDoorAnswer(FrontDoorRefusal::invalid_request_body()),
            missing_parameters: MissingParameterAnswer {
                engine: PhantomData,
            },
            invalid_input: ConstraintRefusal {
                engine: PhantomData,
            },
            protocol: report_period_protocol(&engine),
            documents: Documents { engine },
        }
    }

    /// The pre-dispatch judgement on one request, or `None` when it passes through to the
    /// modelled walk.
    ///
    /// One arm per operation, because the judgement needs that operation's own input
    /// shape: the gateway's two checks for an input that names a resource or carries
    /// members in its body, and the model's constraints over what the URI carried for
    /// every operation, which is every one of them. Each arm names its operation through
    /// that operation's own [`Operation::NAME`] and its input through the model-derived
    /// input schema, so nothing here is spelled out that the model already states.
    ///
    /// Takes the protocol rather than reading it off `self`, so the refusal this returns
    /// can be re-derived from the same request by [`ConstraintRefusal`], which is handed a
    /// `&dyn Service` and not this type.
    ///
    /// The three tag operations' `resourceArn` is deliberately not a [`Target`]: it is a
    /// `LongStringAttribute` the model gives no identifier syntax (any string without
    /// `<>` is admissible), so the gateway's own pre-dispatch pass has no identifier form
    /// to judge it against here. Each tag handler therefore answers both halves itself:
    /// whether the value is an ARN at all is a question about the REQUEST, refused with the
    /// front door's 400 request shape
    /// (`crate::scaffolded::Scaffolded::invalid_resource_arn`), and which tag set an ARN
    /// addresses is a question about this service's STATE, refused with that door's 401
    /// through `crate::scaffolded::Scaffolded::unauthorized`.
    fn examine(protocol: &dyn ServerHttpProtocol, req: &RtRequest) -> Option<PreDispatchRefusal> {
        use crate::ops;

        // The one engine every crate that mounts this service names, spelled once so the
        // operation names below read as they did when this impl block was generic.
        type Eng = ::engine::InMemoryEngine;

        // The name the protocol resolved for this request, where it resolved one; see
        // [`addresses`], which decides each arm below, for the request that has none.
        let key = protocol.routing_key(req).ok();
        let addressed =
            |schema: &'static Schema, name: &'static str| addresses(key, req, schema, name);

        // Reports: the `reportId` every report operation targets, which each of them also
        // REQUIRES of every request (`@required` + `@httpQuery`, as
        // `smithy_query(query="operation", operation="GetReportMetadata")` and its three
        // siblings report).
        if addressed(
            types::GET_REPORT_METADATA_INPUT_SCHEMA,
            <ops::get_report_metadata::GetReportMetadata<Eng> as Operation>::NAME,
        ) {
            return judge::<types::GetReportMetadataInput>(
                protocol,
                req,
                types::GET_REPORT_METADATA_INPUT_SCHEMA,
                REPORT_TARGET,
                &["reportId"],
            );
        }
        if addressed(
            types::LIST_REPORT_VERSIONS_INPUT_SCHEMA,
            <ops::list_report_versions::ListReportVersions<Eng> as Operation>::NAME,
        ) {
            return judge::<types::ListReportVersionsInput>(
                protocol,
                req,
                types::LIST_REPORT_VERSIONS_INPUT_SCHEMA,
                REPORT_TARGET,
                &["reportId"],
            );
        }
        if addressed(
            types::GET_TERM_FOR_REPORT_INPUT_SCHEMA,
            <ops::get_term_for_report::GetTermForReport<Eng> as Operation>::NAME,
        ) {
            return judge::<types::GetTermForReportInput>(
                protocol,
                req,
                types::GET_TERM_FOR_REPORT_INPUT_SCHEMA,
                REPORT_TARGET,
                &["reportId"],
            );
        }
        if addressed(
            types::GET_REPORT_INPUT_SCHEMA,
            <ops::get_report::GetReport<Eng> as Operation>::NAME,
        ) {
            return judge::<types::GetReportInput>(
                protocol,
                req,
                types::GET_REPORT_INPUT_SCHEMA,
                REPORT_TARGET,
                &["reportId", "termToken"],
            );
        }

        // Compliance inquiries: the `complianceInquiryId` each one targets, whether the
        // model binds it to the query string or to the body. The two that bind it to the
        // query string require it of every request; on the other two it travels in the
        // body, which the gateway BINDS rather than resolves the presence of.
        if addressed(
            types::GET_COMPLIANCE_INQUIRY_METADATA_INPUT_SCHEMA,
            <ops::get_compliance_inquiry_metadata::GetComplianceInquiryMetadata<Eng> as Operation>::NAME,
        ) {
            return judge::<types::GetComplianceInquiryMetadataInput>(
                protocol,
                req,
                types::GET_COMPLIANCE_INQUIRY_METADATA_INPUT_SCHEMA,
                INQUIRY_TARGET,
                &["complianceInquiryId"],
            );
        }
        if addressed(
            types::LIST_COMPLIANCE_INQUIRY_QUERIES_INPUT_SCHEMA,
            <ops::list_compliance_inquiry_queries::ListComplianceInquiryQueries<Eng> as Operation>::NAME,
        ) {
            return judge::<types::ListComplianceInquiryQueriesInput>(
                protocol,
                req,
                types::LIST_COMPLIANCE_INQUIRY_QUERIES_INPUT_SCHEMA,
                INQUIRY_TARGET,
                &["complianceInquiryId"],
            );
        }
        if addressed(
            types::EXPORT_COMPLIANCE_INQUIRY_INPUT_SCHEMA,
            <ops::export_compliance_inquiry::ExportComplianceInquiry<Eng> as Operation>::NAME,
        ) {
            return judge::<types::ExportComplianceInquiryInput>(
                protocol,
                req,
                types::EXPORT_COMPLIANCE_INQUIRY_INPUT_SCHEMA,
                INQUIRY_TARGET,
                &[],
            );
        }
        if addressed(
            types::PUT_COMPLIANCE_INQUIRY_FEEDBACK_INPUT_SCHEMA,
            <ops::put_compliance_inquiry_feedback::PutComplianceInquiryFeedback<Eng> as Operation>::NAME,
        ) {
            return judge::<types::PutComplianceInquiryFeedbackInput>(
                protocol,
                req,
                types::PUT_COMPLIANCE_INQUIRY_FEEDBACK_INPUT_SCHEMA,
                INQUIRY_TARGET,
                &[],
            );
        }

        // Bodies without a target of their own.
        if addressed(
            types::CREATE_COMPLIANCE_INQUIRY_INPUT_SCHEMA,
            <ops::create_compliance_inquiry::CreateComplianceInquiry<Eng> as Operation>::NAME,
        ) {
            return judge::<types::CreateComplianceInquiryInput>(
                protocol,
                req,
                types::CREATE_COMPLIANCE_INQUIRY_INPUT_SCHEMA,
                None,
                &[],
            );
        }
        if addressed(
            types::PUT_ACCOUNT_SETTINGS_INPUT_SCHEMA,
            <ops::put_account_settings::PutAccountSettings<Eng> as Operation>::NAME,
        ) {
            return judge::<types::PutAccountSettingsInput>(
                protocol,
                req,
                types::PUT_ACCOUNT_SETTINGS_INPUT_SCHEMA,
                None,
                &[],
            );
        }
        if addressed(
            types::TAG_RESOURCE_INPUT_SCHEMA,
            <ops::tag_resource::TagResource<Eng> as Operation>::NAME,
        ) {
            return judge::<types::TagResourceInput>(
                protocol,
                req,
                types::TAG_RESOURCE_INPUT_SCHEMA,
                None,
                &[],
            );
        }

        // And every remaining operation, which neither names a resource the gateway
        // authorizes nor carries a body it binds — so what is judged for these is only
        // what their URI carried, against the model's own constraints. They are listed
        // for exactly that: the refusal of a `@httpQuery` or `@httpLabel` value is this
        // service's, and it is the same refusal on every operation that has one.
        if addressed(
            types::LIST_REPORTS_INPUT_SCHEMA,
            <ops::list_reports::ListReports<Eng> as Operation>::NAME,
        ) {
            return judge::<types::ListReportsInput>(
                protocol,
                req,
                types::LIST_REPORTS_INPUT_SCHEMA,
                None,
                &[],
            );
        }
        if addressed(
            types::LIST_CUSTOMER_AGREEMENTS_INPUT_SCHEMA,
            <ops::list_customer_agreements::ListCustomerAgreements<Eng> as Operation>::NAME,
        ) {
            return judge::<types::ListCustomerAgreementsInput>(
                protocol,
                req,
                types::LIST_CUSTOMER_AGREEMENTS_INPUT_SCHEMA,
                None,
                &[],
            );
        }
        if addressed(
            types::LIST_COMPLIANCE_INQUIRIES_INPUT_SCHEMA,
            <ops::list_compliance_inquiries::ListComplianceInquiries<Eng> as Operation>::NAME,
        ) {
            return judge::<types::ListComplianceInquiriesInput>(
                protocol,
                req,
                types::LIST_COMPLIANCE_INQUIRIES_INPUT_SCHEMA,
                None,
                &[],
            );
        }
        if addressed(
            types::GET_ACCOUNT_SETTINGS_INPUT_SCHEMA,
            <ops::get_account_settings::GetAccountSettings<Eng> as Operation>::NAME,
        ) {
            return judge::<types::GetAccountSettingsInput>(
                protocol,
                req,
                types::GET_ACCOUNT_SETTINGS_INPUT_SCHEMA,
                None,
                &[],
            );
        }
        if addressed(
            types::LIST_TAGS_FOR_RESOURCE_INPUT_SCHEMA,
            <ops::list_tags_for_resource::ListTagsForResource<Eng> as Operation>::NAME,
        ) {
            return judge::<types::ListTagsForResourceInput>(
                protocol,
                req,
                types::LIST_TAGS_FOR_RESOURCE_INPUT_SCHEMA,
                None,
                &[],
            );
        }
        if addressed(
            types::UNTAG_RESOURCE_INPUT_SCHEMA,
            <ops::untag_resource::UntagResource<Eng> as Operation>::NAME,
        ) {
            // `tagKeys` is `@required` + `@httpQuery` on this one operation
            // (`smithy_query(query="operation", operation="UntagResource")`): a removal
            // that names no key to remove carries no value for a parameter the route
            // requires, whatever its path named.
            return judge::<types::UntagResourceInput>(
                protocol,
                req,
                types::UNTAG_RESOURCE_INPUT_SCHEMA,
                None,
                &["tagKeys"],
            );
        }

        // A request naming no modelled operation of this service: there is no input shape
        // to judge it against, and the router answers it itself.
        None
    }
}

/// This service, built for the one engine every crate that mounts it shares: compiled once
/// here, so each of those crates links this copy instead of compiling the operation set again.
pub fn emulated_service(
    engine: Arc<::engine::InMemoryEngine>,
) -> EmulatedService<::engine::InMemoryEngine> {
    EmulatedService::new(engine)
}

impl Service for EmulatedService<::engine::InMemoryEngine> {
    fn definition(&self) -> &dyn smithy_server_runtime::ErasedServiceDefinition {
        // The model-derived half of this service — identity, protocol, routing
        // table, and the default error renderers — lives in the generated entry.
        // The router reads it through this one accessor. Do not edit the entry.
        &self.entry
    }

    fn can_handle(&self, parts: &http::request::Parts) -> bool {
        // Claim a request whose resolved route key is this service's signing
        // name. Edit this for anything the model does not express — a signing
        // name shared by several services, or access-key-id-based routing.
        if smithy_server_runtime::resolve_route_key(parts)
            .is_some_and(|key| key == self.entry.identity().signing_name())
        {
            return true;
        }
        // A REPORT or TERM document fetch carries no credential in a header and no
        // `X-Amz-Target`: what it carries is the query-string credential of a presigned
        // OBJECT address, whose scope names the object store
        // (`crate::state::DOCUMENT_SIGNING_NAME`) rather than this service, so the path this
        // service publishes those documents at is the only thing that identifies it. The
        // paths claimed here are the ones `crate::state::DOCUMENT_PATH_PREFIX` owns, under
        // the namespace this emulator reserves for its own data planes, which no modelled
        // operation of any service is bound to and no bucket of the object store is addressed
        // under — so claiming a read of one cannot take a request another service would have
        // served. Every method is claimed, not only the two that are served: a `POST` to a
        // path this service publishes is this service's to refuse as a method, exactly as the
        // inquiry-export plane refuses it. And so is a path under that prefix naming no
        // document, which this plane answers for rather than leaving to be read as an
        // operation this emulator does not serve.
        if crate::state::addresses_report_document_plane(parts.uri.path()) {
            return true;
        }
        // And the same claim for the compliance-inquiry EXPORT documents, whose paths
        // `crate::state::EXPORT_DOCUMENT_PATH_PREFIX` owns: a fetch of a presigned URL
        // this service handed out carries no credential naming this service and no host
        // naming a service either, so without this the router answers `UnknownService` for a
        // URL this service announced. See the module docs.
        crate::state::addresses_export_document_plane(parts.uri.path())
    }

    fn override_operation(&self, req: &RtRequest) -> Option<&dyn ErasedOperation> {
        // Return `Some(op)` to serve a request the model's routing key cannot name
        // correctly; `None` (the default) lets the generated routing table resolve
        // it. `req` is the whole request, so a decision that depends on the body —
        // the `Action` form field on a query protocol, say — is reachable here.
        //
        // The document data plane comes first: a fetch of a URL this service announced
        // names no modelled operation at all, so there is no routing key to resolve for
        // it (see the module docs). The plane itself decides the method: a read is served
        // and anything else is refused as a method, rather than falling through to the
        // router's answer for an unrouted request.
        if crate::state::addresses_report_document_plane(&split_uri(req.uri()).0) {
            return Some(&self.documents as &dyn ErasedOperation);
        }

        // And the three refusals that precede the modelled walk (see the module docs):
        // this service is reached through a gateway whose authorization of the target and
        // binding of the body answer before it, and a value the request carried in its URI
        // is refused by this service in its modelled `ValidationException`, which the
        // framework's own boundary refusal cannot carry.
        //
        // The request's auth schemes are unaffected: the router reads them off the
        // MODELLED operation the routing key names, so a pre-dispatch refusal is still
        // only reached by a request whose signature verified.
        match Self::examine(self.definition().protocol(), req)? {
            PreDispatchRefusal::FrontDoor(FrontDoorVerdict::Unauthorized) => {
                Some(&self.unauthorized as &dyn ErasedOperation)
            }
            PreDispatchRefusal::FrontDoor(FrontDoorVerdict::InvalidRequestBody) => {
                Some(&self.invalid_request_body as &dyn ErasedOperation)
            }
            PreDispatchRefusal::MissingParameters(_) => {
                Some(&self.missing_parameters as &dyn ErasedOperation)
            }
            PreDispatchRefusal::InvalidInput(_) => {
                Some(&self.invalid_input as &dyn ErasedOperation)
            }
        }
    }

    fn override_refusal(&self, refusal: &Refusal) -> Option<Refused> {
        // The centralized walk calls this on a framework-level refusal (an absent
        // required member, or a value outside a declared bound) to let this service
        // reword it.
        //
        // A refusal of a modelled constraint on a value the request carried does not reach
        // here: `override_operation` answers it ahead of the walk, in the modelled
        // `ValidationException` whose required `reason` this seam cannot carry (`Refused`
        // is a code and a message). This stays as the wording of whatever still reaches
        // the boundary — a refusal on a request `examine` could not read an input from —
        // so such a request is still answered in this service's validation envelope,
        // naming the member path and the requirement it failed WITHOUT quoting the
        // rejected value back at the caller. The STATUS and the CODE are already the
        // framework's, and are what the model declares (`ValidationException`,
        // `@httpError(400)`); the code is restated unchanged alongside the reworded
        // message, because a message without its matching code is worse than leaving
        // both alone.
        //
        // An authentication refusal is left to the framework: it is not a
        // modelled-input failure and this service does not restate it.
        let Refusal::Invalid(violations) = refusal else {
            return None;
        };
        Some(Refused {
            code: VALIDATION_EXCEPTION_CODE.to_string(),
            message: crate::state::constraint_violation_message(violations)?,
        })
    }

    fn override_routing_error(&self, req: &RtRequest) -> Option<RtResponse> {
        // The router calls this when a request reached this service but named no
        // modeled operation — neither `override_operation` nor the generated
        // routing table resolved it. Returning `None` renders the protocol-correct
        // default for this service's envelope (query -> 400 InvalidAction text/xml,
        // awsJson -> 404, rpcv2Cbor -> 404, rest -> 501).
        //
        // A request to a DOCUMENT URL this service handed out is exactly that case by
        // construction — the path is not in the model — so this is where an export's
        // presigned URL is served. Anything else keeps the framework's default.
        let path = split_uri(req.uri()).0;
        if !crate::state::addresses_export_document_plane(&path) {
            return None;
        }
        Some(self.serve_export_document(req, crate::state::parse_export_document_path(&path)))
    }

    fn override_framework_error(
        &self,
        error: &aws_smithy_schema_server::ProtocolError,
    ) -> Option<RtResponse> {
        // The router calls this on a transport-level failure it detects up front —
        // before (or instead of) naming an operation — such as a malformed
        // `aws-chunked` body. Returning `None` keeps the entry's protocol-correct
        // rendering. Return `Some(resp)` to reword that failure in your own
        // envelope. The error is borrowed, so the default renderer can still
        // consume it on `None`.
        let _ = error;
        None
    }

    fn override_protocol(&self) -> Option<&dyn smithy_server_runtime::ServerHttpProtocol> {
        // This model declares ONE timestamp shape, `com.amazonaws.artifact#TimestampAttribute`,
        // and it carries `@timestampFormat("date-time")`
        // (`smithy_query(query="shape",shape="TimestampAttribute")`), so every timestamp member
        // of every shape of this service is a date-time one: an RFC 3339 string rather than the
        // protocol's default epoch-seconds number, in both directions. The generated member
        // schemas drop that format, and the shared codec supplies it — it never overrides a
        // member that declares one, so a member whose schema does carry a format keeps it.
        //
        // The width of the fractional-seconds component RFC 3339 leaves optional is this
        // service's own: it answers every date-time at MILLISECOND precision — three digits,
        // an instant on the second included — which is the form its responses carry.
        Some(&self.protocol)
    }
}

impl<Eng: Send + Sync + 'static> EmulatedService<Eng> {
    /// Serve one request to a published export-document URL, through the one walk both
    /// document planes of this service answer under ([`serve_document`]).
    ///
    /// `target` is `None` for a path under this plane's prefix that names no export document,
    /// which the walk answers for as the object store answers an address naming no object.
    fn serve_export_document(
        &self,
        req: &RtRequest,
        target: Option<crate::state::ExportDocumentTarget>,
    ) -> RtResponse {
        serve_document(&*self.engine, req, &InquiryExportPlane, target)
    }
}

/// The inquiry-export plane of [`serve_document`]: what is this plane's own about serving
/// an exported compliance-inquiry document.
///
/// The fetch is authorised by the token the announced URL carries, by the one place that
/// question lives
/// ([`crate::state::ComAmazonawsArtifactArtifactState::export_download_authorised`]), as a
/// report download is authorised by its term grant: the URL was handed to one caller, and
/// the token is what that caller holds. A path that rule authorises is then answered for
/// the object the export publishes, and no other.
///
/// Carries nothing: the document a fetch names travels as the walk's target, so one
/// instance serves every caller.
struct InquiryExportPlane;

impl DocumentPlane for InquiryExportPlane {
    type Target = crate::state::ExportDocumentTarget;

    fn token_param(&self) -> &'static str {
        crate::state::INQUIRY_EXPORT_TOKEN_PARAM
    }

    fn store_unavailable_message(&self) -> &'static str {
        "the artifact compliance inquiry store is unavailable"
    }

    fn resolve<'store>(
        &self,
        store: &'store crate::state::ComAmazonawsArtifactArtifactState,
        target: &crate::state::ExportDocumentTarget,
        token: &str,
    ) -> DocumentOutcome<'store> {
        if !store.export_download_authorised(token, target) {
            return DocumentOutcome::Denied;
        }
        match store
            .inquiry_exports
            .get(&target.export_id)
            .filter(|_| target.object == crate::state::INQUIRY_EXPORT_OBJECT)
        {
            Some(export) => DocumentOutcome::Served {
                bytes: &export.document,
                content_type: crate::state::INQUIRY_EXPORT_CONTENT_TYPE,
            },
            None => DocumentOutcome::Absent,
        }
    }

    fn log_denied(&self, target: &crate::state::ExportDocumentTarget) {
        ::tracing::info!(
            operation = "GetComplianceInquiryExportDocument",
            compliance_inquiry_id = ?target.inquiry_id,
            export_id = ?target.export_id,
            outcome = "denied",
            reason = "no export token authorises this document",
            "refused a document fetch"
        );
    }

    fn log_served(&self, target: &crate::state::ExportDocumentTarget) {
        ::tracing::info!(
            operation = "GetComplianceInquiryExportDocument",
            compliance_inquiry_id = ?target.inquiry_id,
            export_id = ?target.export_id,
            outcome = "served",
            "served a document"
        );
    }
}

/// The body of a document-plane refusal that found no document: one sentence carrying
/// nothing from the request, so a caller cannot probe for exports it was not handed.
const DOCUMENT_NOT_FOUND_MESSAGE: &str = "The requested document does not exist";

/// The read methods a document plane of this service serves: `GET` carries the bytes and
/// `HEAD` reports the metadata without them.
const DOCUMENT_READ_METHODS: &str = "GET, HEAD";

/// The refusal BOTH document planes answer a method they do not serve with. RFC 9110
/// requires a `405` to state which methods the target does support, so the refusal names
/// them in the `Allow` header and in its message rather than only in this file.
fn method_not_allowed() -> RtResponse {
    let mut response = document_error(
        405,
        "MethodNotAllowed",
        "This document is served by GET or HEAD",
    );
    response
        .headers_mut()
        .insert("allow", DOCUMENT_READ_METHODS);
    response
}

/// One document-plane error response: the status, the code in `x-amzn-errortype`, and the
/// `<Error>` document the object store this plane stands in for answers a refused fetch
/// with — its `<Code>` and its `<Message>`.
///
/// A document URL is a presigned object address rather than a modelled operation, and every
/// client of one — the SDKs, the CLI, any S3-style downloader — reads a refusal of it as an
/// XML `<Error>` document, so the plane answers in that store's envelope instead of this
/// service's restJson1 one. Every code and message is a constant of this module, never
/// built from the request, and each is still output-encoded on the way into the document,
/// through the one XML escape this tree's response encoders use.
fn document_error(status: u16, code: &str, message: &str) -> RtResponse {
    let escape = ::aws_smithy_schema_server::xml_escape;
    let body = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<Error><Code>{}</Code>\
         <Message>{}</Message></Error>",
        escape(code),
        escape(message),
    );
    let mut resp = RtResponse::new(
        StatusCode::try_from(status).expect("the status is a constant of this module"),
        SdkBody::from(body),
    );
    resp.headers_mut().insert("content-type", DOCUMENT_ERROR_MEDIA_TYPE);
    resp.headers_mut()
        .insert("x-amzn-errortype", code.to_string());
    resp
}

/// The media type a document-plane refusal is served as: the XML an object store's
/// `<Error>` document is.
const DOCUMENT_ERROR_MEDIA_TYPE: &str = "application/xml";

/// How this plane refuses a fetch whose SigV4 query-string authorization it does not
/// honour, or `None` for one it does — the verdict every fetch of both document planes is
/// judged by, before the store is read.
///
/// The address a document URL names is signed over the endpoint it was announced on and the
/// target it names (`crate::state::document_url_signature`), so the refusals are the object
/// store's own for each way an address can fail to be the one this service minted:
///
/// * an address stating SOME of the six query-authorization fields and not all of them has
///   stated an incomplete authorization, which S3's query-string authentication refuses
///   `400 AuthorizationQueryParametersError` — the class a client that strips or drops one
///   field sees;
/// * one stating NONE of them presents no credential at all, which is an anonymous fetch of
///   an object only a presigned address reaches, and is denied;
/// * one whose window has closed is an expired request, which is a different answer from
///   one that never verified; and
/// * one presenting a signature that was not computed over the address it was presented on
///   is the signature mismatch it is.
fn query_auth_refusal(req: &RtRequest) -> Option<RtResponse> {
    match crate::state::document_url_signature(
        request_authority(req),
        request_target(req.uri()),
        ::std::time::SystemTime::now(),
    ) {
        crate::state::DocumentUrlSignature::Honoured => None,
        crate::state::DocumentUrlSignature::Incomplete => Some(document_error(
            400,
            "AuthorizationQueryParametersError",
            QUERY_AUTH_INCOMPLETE_MESSAGE,
        )),
        crate::state::DocumentUrlSignature::Absent => {
            Some(document_error(403, "AccessDenied", DOCUMENT_UNSIGNED_MESSAGE))
        }
        crate::state::DocumentUrlSignature::Expired => {
            Some(document_error(403, "AccessDenied", DOCUMENT_EXPIRED_MESSAGE))
        }
        crate::state::DocumentUrlSignature::Invalid => Some(document_error(
            403,
            "SignatureDoesNotMatch",
            SIGNATURE_MISMATCH_MESSAGE,
        )),
    }
}

/// The body of a refusal whose address states part of a query-string authorization and not
/// the whole of it: entirely fixed text, as the object store words that class — it names
/// the six fields version 4 of query-string authentication requires and nothing of the
/// request.
const QUERY_AUTH_INCOMPLETE_MESSAGE: &str = "Query-string authentication version 4 requires \
     the X-Amz-Algorithm, X-Amz-Credential, X-Amz-Signature, X-Amz-Date, X-Amz-SignedHeaders, \
     and X-Amz-Expires parameters.";

/// The body of a refusal that presented no authorization at all: an anonymous request for
/// content only a presigned address reaches.
const DOCUMENT_UNSIGNED_MESSAGE: &str = "Access Denied";

/// The body of a refusal whose address is past the window it states.
const DOCUMENT_EXPIRED_MESSAGE: &str = "Request has expired";

/// The body of a refusal whose address presents a signature that was not computed over what
/// was presented — the fixed sentence the object store this plane stands in for answers a
/// signature mismatch with.
const SIGNATURE_MISMATCH_MESSAGE: &str = "The request signature we calculated does not \
     match the signature you provided. Check your key and signing method.";

/// The endpoint a request reached this emulator on: its `Host` header, or the authority an
/// HTTP/2 or SDK-built request carries on the URI instead of one. It is the host a published
/// URL was signed over, so an address is verified against the endpoint it is followed
/// through — the same two sources, in the same order, that
/// `crate::state::document_url_host` names a URL after.
fn request_authority(req: &RtRequest) -> &str {
    req.headers()
        .get(::http::header::HOST.as_str())
        .or_else(|| {
            req.uri()
                .split_once("://")
                .map(|(_scheme, rest)| match rest.find(['/', '?', '#']) {
                    Some(end) => &rest[..end],
                    None => rest,
                })
        })
        .unwrap_or_default()
}

/// The request TARGET of a request URI: its path and its query, with any scheme and
/// authority removed — the two halves of the address a published URL's signature covers.
///
/// [`split_uri`] reads the two apart for the seams that need them apart; a signature covers
/// the address as one string, which is what this answers.
fn request_target(uri: &str) -> &str {
    // The scheme is looked for only BEFORE the query: a query VALUE may carry `://`, which
    // a scan over the whole URI would mistake for the authority.
    let query_at = uri.find('?').unwrap_or(uri.len());
    let path_at = match uri[..query_at].find("://") {
        Some(scheme_end) => uri[scheme_end + 3..query_at]
            .find('/')
            .map_or(query_at, |slash| scheme_end + 3 + slash),
        None => 0,
    };
    &uri[path_at..]
}


