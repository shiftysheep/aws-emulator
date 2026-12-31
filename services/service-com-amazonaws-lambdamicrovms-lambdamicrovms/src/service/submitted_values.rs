// SPDX-License-Identifier: CC0-1.0

//! Every modelled operation of this service, served so that a constraint clause states the
//! value the REQUEST carried and reports an ELEMENT's broken constraint where AWS reports it.
//!
//! # The rules
//!
//! An AWS constraint clause states the value that broke the constraint as the request sent
//! it — `<N> validation error(s) detected: Value '<the submitted value>' at '<member>' failed
//! to satisfy constraint: <requirement>` — however long that value was, and states a
//! COLLECTION as its bracketed elements. The framework's own validating walk does neither:
//! past an echo ceiling of its own it stores a byte-bounded prefix plus a marker naming the
//! whole value's byte count, and for a collection it stores a count of its items (`<n>
//! items`), neither of which is wire text AWS emits. It also reports a constraint broken by
//! one ELEMENT of a list at that element (`<list>.<position>.member`) where AWS reports it
//! once at the list member.
//!
//! # Why they are restored here
//!
//! `Service::override_refusal` is handed the violations ALONE — by then the elided value is
//! gone, the collection the request carried is out of reach and the request itself cannot be
//! re-read — so both are restored where the request still is: around the operation, by the
//! shared wrapper that owns those rules and every bound on what one clause may quote
//! ([`service_common::quoted_refusals::QuotedRefusals`]). That wrapper re-reads the request
//! through the framework's OWN machinery, so it cannot find a different set of violations
//! from the walk behind it.
//!
//! [`QuotedRefusals::over_grouping_elements_quoting_up_to`] is the mode these refusals need:
//! the clause whose stored text is the framework's ELISION of a value is restored to that
//! value, the clause whose stored text is that walk's size SUMMARY of a collection is restored
//! to the collection the request carried, a constraint one ELEMENT of a list broke is stated
//! at the LIST ([`super::stated_refusals`], which words the whole refusal because only this
//! wrapper holds the request the collection is read from), and every other clause keeps the
//! framework's own text.
//!
//! # Which error SHAPE a constraint refusal of the tagging path space names
//!
//! A request refused at the boundary is rendered under the framework's generic validation
//! shape, which is the shape AWS names for this service's OWN path space. The tagging path
//! space answers its own: `InvalidParameterValueException`, "One of the parameters in the
//! request is not valid" (`smithy_query(query="operation",
//! operation="ListTags,TagResource,UntagResource")`, which binds it at `@httpError` 400 — the
//! same status — beside the generic shape). Which shape a refusal names cannot be decided in
//! `Service::override_refusal`, which is handed the violations alone and not the operation
//! that was addressed, so it is restated here, where the operation is known
//! ([`::service_common::error_type_locator::with_restated_error_shape`], which moves the body's
//! discriminator and the header together). The handlers of those three operations answer that
//! shape themselves for a parameter they refuse, so one request space answers one shape for
//! one condition.
//!
//! # Which responses name their error shape in the QUALIFIED form
//!
//! The FORM a response names its error shape in ([`super::error_type_locator`]) is a property
//! of the STACK that serves the URI, and this service's operations are served under TWO of
//! them: its own path space, whose failures carry the qualified form, and the tagging path
//! space it shares with the Lambda control plane ([`TAGGING_OPERATIONS`]), whose failures name
//! the bare shape — the same bare form the control-plane service answers for the very same
//! URI, since exactly one of the two claims each request on it. Both are the one completion
//! [`QualifyingQuotedRefusals`] applies, the shared path space's with no locator at all, so a
//! failure of either space names its shape the way its own stack names it whichever layer
//! rendered it.

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use ::service_common::quoted_refusals::QuotedRefusals;
use ::smithy_server_runtime::{
    BoxFuture, ErasedOperation, OperationContext, OperationRoutingTable, Service,
};
use ::std::sync::Arc;

/// The largest `@length` maximum any member of this model declares: the tagging operations'
/// `Resource`, a 10,000-character ARN (`smithy_query(query="shape", shape="TaggableResource")`;
/// every other member of the model is bounded below that).
const LARGEST_DECLARED_LENGTH: usize = 10_000;

/// The largest single value one constraint clause of this service quotes.
///
/// An AWS constraint clause states the value that broke the constraint as the request carried
/// it, so a ceiling able to quote the refusal of this model's largest member has to sit ABOVE
/// that member's own maximum — a value that breaks a maximum is longer than it. Twice
/// [`LARGEST_DECLARED_LENGTH`]: an ARN some way past its bound is still quoted whole while one
/// clause can never carry request-sized content, which makes this a MODEL constant rather than
/// a request-sized one. Past it the framework's own bounded rendering stands, which is the
/// fail-safe direction.
const MAX_QUOTED_VALUE: usize = 2 * LARGEST_DECLARED_LENGTH;

/// The operations of this service bound to the tagging path space it SHARES with the Lambda
/// control plane (`/2017-03-31/tags/{Resource}`, which `ListTags`, `TagResource` and
/// `UntagResource` bind with `GET`, `POST` and `DELETE`; source: `smithy_query(query="digest")`
/// on both models).
///
/// Named so the one fact that differs between the two path spaces — the FORM a failure names
/// its error shape in — is stated once rather than per operation.
const TAGGING_OPERATIONS: &[&str] = &["ListTags", "TagResource", "UntagResource"];

/// The error shape the framework's renderers name a boundary refusal with, for every service
/// and every operation: the generic validation shape of the JSON protocols.
const RENDERED_REFUSAL_SHAPE: &str = "ValidationException";

/// The error shape the TAGGING path space names a refused parameter with instead — "One of the
/// parameters in the request is not valid", bound to all three of its operations at
/// `@httpError` 400 (`smithy_query(query="operation",
/// operation="ListTags,TagResource,UntagResource")`), and the shape those handlers answer for a
/// parameter they refuse themselves.
const TAGGING_REFUSAL_SHAPE: &str = "InvalidParameterValueException";

/// One operation served behind [`QuotedRefusals`], with the error-shape FORM of this
/// operation's own path space applied to whatever that wrapper answered (see the module docs).
///
/// Holds the wrapper rather than being generic over the operation, because [`QuotedRefusals`]
/// is itself ONE type for every operation it wraps: nothing in the body below is about which
/// type carried the request, so the test binary that links every service carries one copy of
/// it.
pub struct QualifyingQuotedRefusals {
    /// Re-reads the request and renders a constraint refusal whose clause quotes the
    /// submitted value; otherwise serves the operation it holds.
    quoting: QuotedRefusals,
    /// What this operation's path space names its error shape WITH: this service's locator,
    /// or nothing at all for the shared tagging path space, whose failures name the bare
    /// shape ([`QualifyingQuotedRefusals::naming_the_bare_shape`]).
    locator: String,
    /// Whether a refusal the framework rendered under its generic validation shape names this
    /// path space's own shape instead (see the module docs).
    restates_the_refused_shape: bool,
}

impl QualifyingQuotedRefusals {
    /// Serve `quoting` with this service's own error-shape form.
    #[must_use]
    pub fn new(quoting: QuotedRefusals) -> Self {
        Self {
            quoting,
            locator: super::error_type_locator::locator(),
            restates_the_refused_shape: false,
        }
    }

    /// Serve `quoting` as the shared tagging path space answers: naming the BARE error shape,
    /// and naming a refused parameter with that space's own shape (see the module docs).
    ///
    /// The bare form is the same completion with no locator at all, rather than a second rule:
    /// a refusal this wrapper renders is rendered THROUGH the definition, which qualifies
    /// everything it renders, so naming the bare shape here is what takes that locator back off
    /// a response of the shared path space — whichever layer wrote the header.
    #[must_use]
    pub fn as_the_tagging_path_space_answers(quoting: QuotedRefusals) -> Self {
        Self {
            quoting,
            locator: String::new(),
            restates_the_refused_shape: true,
        }
    }
}

impl ErasedOperation for QualifyingQuotedRefusals {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(async move {
            let answered = self.quoting.run(svc, req, ctx).await;
            // A response naming another shape, and every success, is returned untouched.
            let answered = match self.restates_the_refused_shape {
                true => ::service_common::error_type_locator::with_restated_error_shape(
                    answered,
                    RENDERED_REFUSAL_SHAPE,
                    TAGGING_REFUSAL_SHAPE,
                ),
                false => answered,
            };
            // Idempotent, so a refusal the wrapper rendered through the definition — which
            // already qualifies what it renders — is rewritten to itself rather than doubled,
            // and the bare form takes that locator back off.
            super::error_type_locator::with_error_type_locator(answered, &self.locator)
        })
    }

    /// The wrapped operation's modelled auth schemes: wrapping an operation must not change
    /// which schemes sign it.
    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        self.quoting.auth_schemes()
    }
}

/// Wire one `crate::ops::<module>::<Operation>` per line into `table`, each built from the
/// SHARED engine and served behind [`QuotedRefusals`], keyed by its operation shape name —
/// the routing key `ServerHttpProtocol::routing_key` resolves and the generated table is
/// keyed by, so this resolves the operation that table would and never re-routes a request.
///
/// An operation of this service's OWN path space names its error shape in the qualified form;
/// one of the shared tagging path space answers as that space does — the bare shape, and its
/// own shape for a refused parameter (see the module docs).
macro_rules! quoting_submitted_values {
    ($table:expr, $engine:expr, $($module:ident :: $operation:ident),+ $(,)?) => {
        $(
            {
                let quoting = QuotedRefusals::over_grouping_elements_quoting_up_to::<
                    MAX_QUOTED_VALUE,
                    crate::ops::$module::$operation<Eng>,
                >(
                    ::std::boxed::Box::new(
                        crate::ops::$module::$operation::new(::std::sync::Arc::clone($engine)),
                    ),
                    super::stated_refusals::as_stated,
                );
                let name = stringify!($operation);
                let served = match TAGGING_OPERATIONS.contains(&name) {
                    true => QualifyingQuotedRefusals::as_the_tagging_path_space_answers(quoting),
                    false => QualifyingQuotedRefusals::new(quoting),
                };
                $table.add_operation(
                    name,
                    ::std::boxed::Box::new(served) as ::std::boxed::Box<dyn ErasedOperation>,
                );
            }
        )+
    };
}

/// This service's modelled operations, each built from the SHARED engine and served behind
/// [`QuotedRefusals`].
pub fn operations<Eng: Send + Sync + 'static>(engine: &Arc<Eng>) -> OperationRoutingTable {
    let mut table = OperationRoutingTable::new();
    quoting_submitted_values!(
        table,
        engine,
        create_microvm_auth_token::CreateMicrovmAuthToken,
        create_microvm_image::CreateMicrovmImage,
        create_microvm_shell_auth_token::CreateMicrovmShellAuthToken,
        delete_microvm_image::DeleteMicrovmImage,
        delete_microvm_image_version::DeleteMicrovmImageVersion,
        get_microvm::GetMicrovm,
        get_microvm_image::GetMicrovmImage,
        get_microvm_image_build::GetMicrovmImageBuild,
        get_microvm_image_version::GetMicrovmImageVersion,
        list_managed_microvm_image_versions::ListManagedMicrovmImageVersions,
        list_managed_microvm_images::ListManagedMicrovmImages,
        list_microvm_image_builds::ListMicrovmImageBuilds,
        list_microvm_image_versions::ListMicrovmImageVersions,
        list_microvm_images::ListMicrovmImages,
        list_microvms::ListMicrovms,
        list_tags::ListTags,
        resume_microvm::ResumeMicrovm,
        run_microvm::RunMicrovm,
        suspend_microvm::SuspendMicrovm,
        tag_resource::TagResource,
        terminate_microvm::TerminateMicrovm,
        untag_resource::UntagResource,
        update_microvm_image::UpdateMicrovmImage,
        update_microvm_image_version::UpdateMicrovmImageVersion,
    );
    table
}
