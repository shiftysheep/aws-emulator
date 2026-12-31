// SPDX-License-Identifier: CC0-1.0

//! The ONE plumbing for a service that answers a refusal the FRAMEWORK rendered in an
//! envelope only the REQUEST and the whole rendered response can decide.
//!
//! # Why a service needs this
//!
//! The framework refuses a request before any handler runs — an absent `@required` member, a
//! value outside a declared bound — and asks the service for the words through
//! `Service::override_refusal`. That seam is handed the violations ALONE: not the request,
//! not the operation, and it can return only an error code and one message. So a service
//! whose recorded wire shows the envelope of such a refusal depending on WHICH operation was
//! addressed — the body member its text travels in, the shape its body names, whether the
//! rejected value is quoted back — cannot state that there, and the framework's own renderer
//! (`vendor/smithy-server-runtime/src/pre_dispatch.rs`, one envelope for every service) is
//! agent-immutable.
//!
//! The seam that CAN see both is an operation wrapper handed back from
//! `Service::override_operation`: it serves the modelled operation the routing table names,
//! so the framework keeps the whole deserialize → validate → handle → serialize walk and
//! every status and code it answers with, and then sees the request beside the response.
//!
//! This module carries the two halves of that, so no service inlines them again:
//!
//! * [`note_refusal`] / the scope [`RestatedRefusalOperation`] opens — the words the refusal
//!   seam chose for the request being served, recorded as that seam runs and read back once
//!   the response exists. Scoped around ONE operation's run, so what is noted belongs to that
//!   request and to no other, and nothing is carried between requests. The scope carries the
//!   OTHER direction too, for the refusal wording that is a fact about the OPERATION rather
//!   than about the constraint: [`served_operation`] is the operation the request was
//!   routed to, put in scope before the walk begins and read back by the refusal seam, which
//!   the framework hands no request. WHAT a service concludes from the operation stays with
//!   that service — the name is all this module knows. A third thing travels the same way,
//!   for the refusal wording that is a fact about the REQUEST: [`served_collection_at`] is the
//!   COLLECTION the request carried at a member path, put in scope by the wrapper
//!   [`RestatedRefusalOperation::reading_collections`] builds and read back by the refusal
//!   seam. It is the one half of a clause the violations do not carry: a collection's
//!   `@length` is checked on the member, before the walk descends into the elements, so the
//!   walk records only how large it was. WHICH operations are read, and what a service
//!   concludes from a collection, stay with that service ([`SubmittedCollections`]).
//! * [`RestatedRefusalOperation`] — the wrapper itself, which delegates to the routed
//!   operation and hands the response, the request and whatever was noted to the service's own
//!   restatement ([`Restatement`]). What that restatement DOES is the service's: the body
//!   rewriting a JSON service needs for it is [`crate::error_detail_member`].
//!
//! # When the refusal is a modelled SHAPE rather than words
//!
//! A service whose own error shape declares more than a message — a `@required` reason, a list
//! of the fields that failed — cannot state that refusal through the seam either, and cannot
//! state it as a restatement of the rendered TEXT: what has to reach the wire is the whole
//! shape, serialized the way every other modelled error of that service is.
//! [`note_stated_refusal`] / [`CompletedRefusalOperation`] are that pair: the service records
//! the ANSWER its refusal is stated with ([`StatedRefusal`], handed the protocol the service
//! renders in and the status the framework answered with), and the wrapper serves the routed
//! operation and then replaces a body of the service's error code that the framework rendered
//! WITHOUT the member that shape requires ([`refusal_missing_a_member`]). Which code, which
//! member and how the shape is built stay with the service; the scope, the body inspection and
//! the protocol resolution are here.
//!
//! Nothing else about a response is touched here: the status, the headers and every body byte
//! stay with the renderer that owns them unless the service's own restatement changes them,
//! and a response the router renders outside the walk — an unroutable request, a
//! transport-level failure, the authentication refusal — never passes through this wrapper at
//! all.
//!
//! # Services still carrying their own copy
//!
//! This plumbing predates the module and is inlined in the service crates that needed it
//! before there was anywhere shared to put it:
//! `service-com-amazonaws-evs-amazonelasticvmwareservice` (`src/service/validation_envelope.rs`,
//! which notes the whole modelled shape rather than its text, so its migration target is
//! [`CompletedRefusalOperation`]) and
//! `service-com-amazonaws-kinesisvideo-kinesisvideo-20170930`
//! (`src/service/error_message_member.rs`, whose wrapper needs no note because both of its
//! envelopes carry the same words). Those copies are to be MIGRATED onto this module; they
//! are left in place only because this change does not own those services' issues, and each is
//! covered by its own suite. Nothing new should inline the plumbing again — call this module.

use std::cell::RefCell;
use std::collections::HashMap;

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use serde_json::{Map, Value};
use smithy_server_runtime::{
    BoxFuture, ErasedOperation, ErasedServiceDefinition, OperationContext, ServerHttpProtocol,
    Service,
};

tokio::task_local! {
    /// The words a service chose for the framework-level refusal of the request this task is
    /// serving, recorded by its `Service::override_refusal` and read back by
    /// [`RestatedRefusalOperation::run`].
    ///
    /// Empty means nothing was noted: either the request was not refused at all, or it was
    /// refused for something the service does not word itself.
    static NOTED_REFUSAL: RefCell<Option<String>>;

    /// The operation the request this task is serving was routed to, as the service's own
    /// routing table names it, put in scope by [`RestatedRefusalOperation::run`] before the
    /// framework's walk begins and read back through [`served_operation`].
    ///
    /// Owned, because a routing key borrows from the request: the scope outlives no request,
    /// but a task-local cannot carry that borrow.
    static SERVED_OPERATION: String;

    /// The ANSWER a service stated for the framework-level refusal of the request this task is
    /// serving, recorded by its `Service::override_refusal` — which can return only a code and
    /// a message — and read back by [`CompletedRefusalOperation::run`] once the response
    /// exists.
    ///
    /// Scoped around ONE operation's run, exactly as [`NOTED_REFUSAL`] is, so the answer
    /// recorded in it belongs to that request and to no other. Empty means no such refusal was
    /// stated: either the request was not refused at all, or it was refused for something no
    /// member of the input explains.
    static STATED_REFUSAL: RefCell<Option<StatedRefusal>>;

    /// The COLLECTIONS the request this task is serving carried, rendered as a constraint
    /// clause quotes one and keyed by the member path the framework's validating walk reports
    /// each at — put in scope by the wrapper
    /// [`RestatedRefusalOperation::reading_collections`] builds, before that walk begins, and
    /// read back through [`served_collection_at`].
    ///
    /// Owned, because the renderings are built from a request the scope outlives no part of,
    /// and a task-local cannot carry that borrow. Empty for a request whose operation the
    /// service reads no collections for, and for one the codec could not read.
    static SERVED_COLLECTIONS: HashMap<String, String>;
}

/// The COLLECTION the request being served carried at `path`, rendered as a constraint clause
/// quotes one, for the refusal seam the framework hands no request.
///
/// What it is for: a list's and a map's `@length` is checked ON the member, before the
/// validating walk descends into the elements, so the only rendering that walk has for the
/// rejected value is a summary of its size and the collection itself never reaches the
/// violation. A service whose clause quotes that collection reads it here.
///
/// `None` outside a request served through a wrapper that puts the collections in scope
/// ([`RestatedRefusalOperation::reading_collections`]), and for a member path that walk
/// rendered no collection at — the fail-safe direction, where the clause keeps whatever the
/// framework wrote.
#[must_use]
pub fn served_collection_at(path: &str) -> Option<String> {
    SERVED_COLLECTIONS
        .try_with(|collections| collections.get(path).cloned())
        .ok()
        .flatten()
}

/// How a service reads the COLLECTIONS one request carried, for the wrapper that puts them in
/// scope: the operation the request was routed to, the protocol it is served in and the request
/// itself, answered with the renderings keyed by member path.
///
/// A plain function pointer, for the reason [`Restatement`] is one. The reading itself belongs
/// to the service because only it can name the operation TYPE whose input schema the request is
/// read against (`crate::validation`'s collecting walk takes it as a type parameter), and
/// because WHICH of its operations pay for a second read of the request is its own choice — the
/// same choice `crate::submitted_collections::StatedClauseTable` leaves to a service.
/// An operation it answers an empty map for pays nothing.
pub type SubmittedCollections =
    fn(&str, &dyn ServerHttpProtocol, &RtRequest) -> HashMap<String, String>;

/// How a service ANSWERS one refusal it stated, once the response exists: it is handed the
/// protocol the service renders in and the status the framework answered with, and answers the
/// whole response — `None` to keep the one the framework rendered, which is what a shape the
/// protocol cannot serialize leaves in place.
///
/// Boxed and `FnOnce`, because what it closes over is the modelled shape the service built for
/// THIS request: the service names its own error type, so nothing of it is named here.
pub type StatedRefusal = Box<dyn FnOnce(&dyn ServerHttpProtocol, u16) -> Option<RtResponse> + Send>;

/// Record the whole modelled refusal a service stated for a framework-level refusal, so the
/// refusal can be answered as that shape rather than as the code and message the seam returns.
///
/// A refusal raised outside an operation's run — the authentication refusal the router renders
/// before the service is asked anything — is recorded nowhere and changes nothing.
pub fn note_stated_refusal(stated: StatedRefusal) {
    let _ = STATED_REFUSAL.try_with(|slot| {
        *slot.borrow_mut() = Some(stated);
    });
}

/// The answer stated for this request, taken out of the scope so it is read once.
fn stated_refusal() -> Option<StatedRefusal> {
    STATED_REFUSAL
        .try_with(|slot| slot.borrow_mut().take())
        .ok()
        .flatten()
}

/// The error code a JSON error body names, reduced to the bare shape name.
///
/// Read from the body's `__type`, which is what the JSON protocols' error rendering writes; it
/// may carry a namespace (`com.amazonaws.<service>#SomeException`) or a trailing locator,
/// neither of which is part of the code.
fn error_code(object: &Map<String, Value>) -> Option<&str> {
    let raw = object.get("__type").and_then(Value::as_str)?.trim();
    let after_namespace = raw.rsplit('#').next().unwrap_or(raw);
    let code = after_namespace.split(':').next().unwrap_or(after_namespace);
    (!code.is_empty()).then_some(code)
}

/// The `message` of an error body naming `code` that states no `required_member` — the refusal
/// a service completes — and `None` for every other body: one that is not a JSON object, one
/// naming another error code or none, and one that already states that member, which is every
/// refusal a handler built through its own modelled type.
///
/// `pub` because the decision is the same for every service that completes such a body, and a
/// service's own suite pins which bodies it owns against it.
#[must_use]
pub fn refusal_missing_a_member(
    body: &[u8],
    code: &str,
    required_member: &str,
) -> Option<String> {
    let document: Value = serde_json::from_slice(body).ok()?;
    let object = document.as_object()?;
    if error_code(object)? != code || object.contains_key(required_member) {
        return None;
    }
    Some(
        object
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
    )
}

/// The protocol a response of this service is rendered in: the one it serves its modelled
/// sequence with (`Service::override_protocol`), falling back to the model-derived one for a
/// service that overrides none — the same selection the framework's own dispatch makes.
fn served_protocol(svc: &dyn Service) -> &dyn ServerHttpProtocol {
    svc.override_protocol()
        .unwrap_or_else(|| svc.definition().protocol())
}

/// The operation the request this task is serving was routed to, as the service's own routing
/// table names it.
///
/// `None` outside a served request — a refusal the router raised before any operation was
/// reached (an authentication refusal), where no operation's wording applies.
///
/// What a service CONCLUDES from the name is the service's own: this module carries the scope,
/// because the plumbing is the part every service would otherwise inline.
#[must_use]
pub fn served_operation() -> Option<String> {
    SERVED_OPERATION.try_with(String::clone).ok()
}

/// Serve `served` with `operation` in scope as the operation the request being served was
/// routed to, so the refusal seam can read it back through [`served_operation`].
///
/// For a service whose operation wrapper is its OWN rather than one of this module's — it adds
/// something else to every response — and which still has to word a framework-level refusal by
/// the operation the request addressed. The wrapper puts the operation in scope around the
/// framework's whole walk, exactly as the wrappers above do, so nothing is carried between
/// requests and the seam reads the operation of the request it is being asked about.
pub async fn serving<F: std::future::Future>(operation: &str, served: F) -> F::Output {
    SERVED_OPERATION.scope(operation.to_string(), served).await
}

/// Record the words a service states for the framework-level refusal of the request being
/// served, so its restatement can report them once the response exists.
///
/// A refusal raised outside an operation's run — the authentication refusal the router renders
/// before the service is asked anything — is recorded nowhere and changes nothing.
pub fn note_refusal(words: &str) {
    let _ = NOTED_REFUSAL.try_with(|slot| {
        *slot.borrow_mut() = Some(words.to_string());
    });
}

/// The words noted for this request, taken out of the scope so they are read once.
fn noted_refusal() -> Option<String> {
    NOTED_REFUSAL
        .try_with(|slot| slot.borrow_mut().take())
        .ok()
        .flatten()
}

/// How a service answers one served request: the request it was serving, the response the
/// framework rendered, and the words [`note_refusal`] recorded for it, if any.
///
/// A plain function pointer rather than a closure, so the wrapper a service holds in a field
/// is `Copy` and names no lifetime.
pub type Restatement = fn(&RtRequest, RtResponse, Option<String>) -> RtResponse;

/// Whether `definition`'s generated routing table can serve this request — the condition
/// under which a service claims it for [`RestatedRefusalOperation`].
///
/// A request the table cannot serve is declined rather than claimed, so the router answers it
/// as the unroutable request it is instead of handing it to a wrapper that would have to
/// guess.
#[must_use]
pub fn routes(definition: &dyn ErasedServiceDefinition, req: &RtRequest) -> bool {
    routed(definition, req).is_some()
}

/// The operation `definition`'s generated routing table names for this request, with the
/// routing key it was found under.
///
/// The ONE resolution here: [`routes`] and [`RestatedRefusalOperation::run`] are both
/// expressed through it, so the claim and the delegation target cannot drift apart.
///
/// The key is read with the protocol THIS REQUEST is served in
/// (`ErasedServiceDefinition::wire_protocol`), which is the protocol the router itself routes
/// a request with, rather than with the definition's first declared one
/// (`ErasedServiceDefinition::protocol`, whose own docs say code that serves a request reads
/// the former). For a service with one wire form the two are the same protocol; for a service
/// whose requests can arrive in more than one, only the former names the operation a request
/// in the second form addresses, so this wrapper serves exactly the requests the router would
/// have routed without it.
fn routed<'s, 'q>(
    definition: &'s dyn ErasedServiceDefinition,
    req: &'q RtRequest,
) -> Option<(&'q str, &'s dyn ErasedOperation)> {
    let key = definition.wire_protocol(req).protocol().routing_key(req).ok()?;
    Some((key, definition.routing_table().get(key)?))
}

/// Serves the modelled operation the service's routing table names for the request, exactly as
/// that table would, then hands what it answered to the service's own [`Restatement`].
///
/// It holds no operation of its own: the one it delegates to is the one the routing table
/// names for the request, resolved from the `svc` the framework passes into
/// [`ErasedOperation::run`] — a wrapper held on the service cannot borrow from the entry it is
/// held beside, which is why the key is resolved here rather than carried in.
#[derive(Debug, Clone, Copy)]
pub struct RestatedRefusalOperation {
    restate: Restatement,
    /// Whether the COLLECTIONS the request carried are put in scope for the refusal seam
    /// ([`served_collection_at`]), and how they are read. `None` reads none, so a service that
    /// quotes no collection pays for no second read of a request.
    collections: Option<SubmittedCollections>,
}

impl RestatedRefusalOperation {
    /// The wrapper that answers through `restate`.
    #[must_use]
    pub const fn new(restate: Restatement) -> Self {
        Self {
            restate,
            collections: None,
        }
    }

    /// [`Self::new`], with the COLLECTIONS the request carried in scope for the service's
    /// refusal seam ([`served_collection_at`]), read through `collections`.
    ///
    /// For a service one of whose clauses states something no violation carries — the
    /// COLLECTION a clause about a collection member is about, which the framework's walk
    /// summarises as its size — so the words can only be composed with the request beside the
    /// violations. The reading costs a second read of the request for every operation it
    /// answers a collection for, which is why it is this constructor rather than the default.
    #[must_use]
    pub const fn reading_collections(
        restate: Restatement,
        collections: SubmittedCollections,
    ) -> Self {
        Self {
            restate,
            collections: Some(collections),
        }
    }
}

impl ErasedOperation for RestatedRefusalOperation {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(async move {
            let Some((operation, op)) = routed(svc.definition(), req) else {
                // Unreachable through a `Service::override_operation` that claims a request
                // only when the routing table holds its key ([`routes`]); answered as the
                // framework answers an unroutable request rather than guessed at.
                return svc.definition().routing_error_response(req);
            };
            let collections = self
                .collections
                .map(|read| read(operation, served_protocol(svc), req))
                .unwrap_or_default();
            SERVED_OPERATION
                .scope(
                    operation.to_string(),
                    SERVED_COLLECTIONS.scope(
                        collections,
                        NOTED_REFUSAL.scope(RefCell::new(None), async move {
                            let resp = op.run(svc, req, ctx).await;
                            (self.restate)(req, resp, noted_refusal())
                        }),
                    ),
                )
                .await
        })
    }

    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        // `None` is "defer to the modelled operation the routing key names" — which is the
        // operation this wrapper delegates to, so its model-declared schemes decide and this
        // wrapper cannot weaken them.
        None
    }
}

/// Serves the modelled operation the service's routing table names for the request, exactly as
/// that table would, then answers a refusal that reached the caller WITHOUT a member the
/// service's error shape requires as the whole modelled shape the service stated for it.
///
/// `code` is the error code whose body is completed, `required_member` the member whose
/// absence marks a body the FRAMEWORK rendered rather than one a handler returned through its
/// own modelled type, and `unstated` how the service answers a refusal of that code it stated
/// nothing for — a body it could not read as the operation's input, which reached no member to
/// check. All three are the service's; the scope, the body inspection and the protocol are
/// this module's.
///
/// It holds no operation of its own, for the reason [`RestatedRefusalOperation`] holds none.
#[derive(Debug, Clone, Copy)]
pub struct CompletedRefusalOperation {
    code: &'static str,
    required_member: &'static str,
    unstated: fn(String) -> StatedRefusal,
}

impl CompletedRefusalOperation {
    /// The wrapper that completes a body of `code` stated without `required_member`.
    #[must_use]
    pub const fn new(
        code: &'static str,
        required_member: &'static str,
        unstated: fn(String) -> StatedRefusal,
    ) -> Self {
        Self {
            code,
            required_member,
            unstated,
        }
    }

    /// The response the caller gets: the one the framework rendered, unless it is a refusal of
    /// this service's code stated without the member its shape requires, in which case the
    /// same refusal is answered as the whole modelled shape.
    ///
    /// The status is the one the response already carried and the error code is the shape's
    /// own name, so neither changes; a response that is not a failure, or whose body is not
    /// such a refusal, is returned untouched.
    fn completed(
        &self,
        svc: &dyn Service,
        resp: RtResponse,
        stated: Option<StatedRefusal>,
    ) -> RtResponse {
        let status = resp.status().as_u16();
        if status < 400 {
            return resp;
        }
        let message = {
            // An error body is built in memory by its renderer, so the bytes are readable
            // here; a streamed body is not an error body and is left alone.
            let Some(bytes) = resp.body().bytes() else {
                return resp;
            };
            match refusal_missing_a_member(bytes, self.code, self.required_member) {
                Some(message) => message,
                None => return resp,
            }
        };
        let answer = stated.unwrap_or_else(|| (self.unstated)(message));
        answer(served_protocol(svc), status).unwrap_or(resp)
    }
}

impl ErasedOperation for CompletedRefusalOperation {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(async move {
            let Some((operation, op)) = routed(svc.definition(), req) else {
                // Unreachable through a `Service::override_operation` that claims a request
                // only when the routing table holds its key ([`routes`]); answered as the
                // framework answers an unroutable request rather than guessed at.
                return svc.definition().routing_error_response(req);
            };
            SERVED_OPERATION
                .scope(
                    operation.to_string(),
                    STATED_REFUSAL.scope(RefCell::new(None), async move {
                        let resp = op.run(svc, req, ctx).await;
                        self.completed(svc, resp, stated_refusal())
                    }),
                )
                .await
        })
    }

    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        // `None` is "defer to the modelled operation the routing key names" — which is the
        // operation this wrapper delegates to, so its model-declared schemes decide and this
        // wrapper cannot weaken them.
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aws_smithy_types::body::SdkBody;

    /// A response at 400 carrying `body`.
    fn response(body: &str) -> RtResponse {
        RtResponse::new(
            aws_smithy_runtime_api::http::StatusCode::try_from(400u16).expect("400"),
            SdkBody::from(body),
        )
    }

    /// Words noted inside one scope are the words that scope reads back, and the slot is
    /// emptied by the read, so nothing carries into the next request.
    #[tokio::test]
    async fn the_words_noted_for_a_request_are_read_back_once() {
        NOTED_REFUSAL
            .scope(RefCell::new(None), async {
                assert_eq!(noted_refusal(), None, "a fresh scope notes nothing");
                note_refusal("the service's words");
                assert_eq!(
                    noted_refusal().as_deref(),
                    Some("the service's words"),
                    "expected the noted words"
                );
                assert_eq!(noted_refusal(), None, "the words are read once");
            })
            .await;
    }

    /// Outside any scope — the authentication refusal the router renders before an operation
    /// is served — noting is a no-op rather than a panic.
    #[tokio::test]
    async fn noting_outside_a_served_request_changes_nothing() {
        note_refusal("nowhere to put these");
        assert_eq!(noted_refusal(), None, "expected nothing noted");
    }

    /// The operation in scope is the one the request was routed to, and outside any scope
    /// there is no operation to read — the refusal the router raises before an operation is
    /// served.
    #[tokio::test]
    async fn the_operation_in_scope_is_the_one_being_served() {
        assert_eq!(
            served_operation(),
            None,
            "expected no operation outside a served request"
        );
        SERVED_OPERATION
            .scope("DescribeThing".to_string(), async {
                assert_eq!(
                    served_operation().as_deref(),
                    Some("DescribeThing"),
                    "expected the served operation in scope"
                );
            })
            .await;
    }

    /// RULE: a service serving through its OWN wrapper puts the operation in scope the same
    /// way, and the scope ends with the request — so one request's operation is never read for
    /// another's.
    #[tokio::test]
    async fn a_service_wrapper_can_open_the_served_operation_scope_itself() {
        for operation in ["CreateThing", "DeleteThing"] {
            let seen = serving(operation, async { served_operation() }).await;
            assert_eq!(
                seen.as_deref(),
                Some(operation),
                "case {operation:?}: expected the operation in scope, got {seen:?}"
            );
        }
        assert_eq!(
            served_operation(),
            None,
            "expected no operation once the scope has ended"
        );
    }

    /// A restatement is handed the response its service rendered, and may answer with its
    /// own.
    #[tokio::test]
    async fn a_restatement_answers_for_the_response_it_was_handed() {
        fn restate(_req: &RtRequest, resp: RtResponse, noted: Option<String>) -> RtResponse {
            match noted {
                Some(words) => response(&words),
                None => resp,
            }
        }
        let wrapper = RestatedRefusalOperation::new(restate);
        let req = RtRequest::new(SdkBody::empty());
        let answered = (wrapper.restate)(&req, response("rendered"), Some("restated".to_string()));
        assert_eq!(
            answered.body().bytes().expect("bytes"),
            b"restated",
            "expected the restatement's own body"
        );
        let kept = (wrapper.restate)(&req, response("rendered"), None);
        assert_eq!(
            kept.body().bytes().expect("bytes"),
            b"rendered",
            "expected the rendered body kept when nothing was noted"
        );
    }

    /// RULE: the body a service completes is one naming ITS error code and stating no member
    /// its shape requires, and the message re-stated is the one that body carried.
    ///
    /// The rows span the forms the code arrives in and the ways the message can be stated.
    #[test]
    fn a_body_missing_a_required_member_is_the_one_to_complete() {
        for (case, body, message) in [
            (
                "a bare code",
                r#"{"__type":"ValidationException","message":"1 validation error detected"}"#,
                "1 validation error detected",
            ),
            (
                "a namespaced code",
                r#"{"__type":"com.amazonaws.example#ValidationException","message":"no"}"#,
                "no",
            ),
            (
                "a code with a locator",
                r#"{"__type":"ValidationException:http://internal.amazon.com/coral/","message":"no"}"#,
                "no",
            ),
            (
                "a message the renderer left out",
                r#"{"__type":"ValidationException"}"#,
                "",
            ),
        ] {
            assert_eq!(
                refusal_missing_a_member(body.as_bytes(), "ValidationException", "reason")
                    .as_deref(),
                Some(message),
                "case {case:?}: expected the message {message:?} to be re-stated"
            );
        }
    }

    /// RULE, the other way round: a body that already states the member, one of another error
    /// code, and one that is not an error document at all are left exactly as rendered.
    #[test]
    fn a_body_the_service_does_not_own_is_left_alone() {
        for (case, body) in [
            (
                "a handler's own refusal",
                r#"{"__type":"ValidationException","message":"no","reason":"other"}"#,
            ),
            (
                "another error shape",
                r#"{"__type":"ResourceNotFoundException","message":"no"}"#,
            ),
            ("no code at all", r#"{"message":"no"}"#),
            ("an empty code", r#"{"__type":"","message":"no"}"#),
            ("not an object", r#"["ValidationException"]"#),
            ("not JSON", "<Error/>"),
        ] {
            assert!(
                refusal_missing_a_member(body.as_bytes(), "ValidationException", "reason")
                    .is_none(),
                "case {case:?}: expected the body to be left alone"
            );
        }
    }

    /// The answer stated inside one scope is the answer that scope reads back, and the slot is
    /// emptied by the read, so nothing carries into the next request — and stating one outside
    /// any scope is a no-op rather than a panic.
    #[tokio::test]
    async fn the_answer_stated_for_a_request_is_read_back_once() {
        fn answering() -> StatedRefusal {
            Box::new(|_protocol, _status| None)
        }
        note_stated_refusal(answering());
        assert!(
            stated_refusal().is_none(),
            "outside a served request nothing is stated"
        );
        STATED_REFUSAL
            .scope(RefCell::new(None), async {
                assert!(
                    stated_refusal().is_none(),
                    "a fresh scope states nothing"
                );
                note_stated_refusal(answering());
                assert!(
                    stated_refusal().is_some(),
                    "expected the stated answer in scope"
                );
                assert!(
                    stated_refusal().is_none(),
                    "the answer is read once"
                );
            })
            .await;
    }
}
