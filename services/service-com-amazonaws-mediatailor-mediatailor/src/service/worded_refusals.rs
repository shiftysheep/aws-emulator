// SPDX-License-Identifier: CC0-1.0

//! The layer that states ONE operation's pre-handler refusals in THAT operation's own words.
//!
//! # The rule
//!
//! MediaTailor words a request it refuses for a value the model does not admit PER OPERATION:
//! the channel write states "Value for `<Member>` is not valid.", the playback-configuration
//! write names the member and the values its enum admits, the log-configuration write points
//! the caller at the API reference, and the prefetch-schedule write names the member path and
//! the value the member has to carry. None of them is the framework's constraint envelope
//! (`N validation error detected: Value '<value>' at '<member path>' failed to satisfy
//! constraint: …`), which names an internal lowerCamel member path and echoes the value in a
//! sentence no MediaTailor route emits.
//!
//! # Why the wording lives in a layer in FRONT of the operation
//!
//! Every one of these values is refused by the framework's own constraint walk BEFORE the
//! handler runs, so no handler of this crate can word the refusal. The service-level seam
//! that words a pre-handler refusal (`crate::service::EmulatedService::override_refusal`) is
//! handed the violations alone — no operation and no request — and these sentences differ per
//! operation, so a service-wide seam cannot state them: it states only the sentence this
//! service's refusals share where an operation has no sentence of its own.
//!
//! So an operation whose words differ is served behind [`WordedRefusals`], which reads the
//! request with the framework's own machinery (`service_common::validation`, over the
//! protocol's deserializer and `constraints::validate`) and words what that walk found,
//! through the [`OperationWords`] that operation implements. A request the words do not
//! refuse is handed on untouched: deserialize -> validate -> handle -> serialize, telemetry
//! and every modelled error stay the generated operation's, and a class an operation states
//! no sentence for keeps the wording the framework's own walk gives it.

use ::std::marker::PhantomData;

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use ::service_common::validation::{SubmittedEcho, MAX_RESTORED_ECHO};
use ::smithy_server_runtime::{
    BoxFuture, ErasedOperation, Operation, OperationContext, Refused, Service,
};

/// The step into a collection, as the framework spells that position in a violation's path.
pub const COLLECTION_STEP: &str = "member";

/// How ONE operation of this service states a member of its request the model refuses.
///
/// Implemented by a unit type per operation, named for the operation's own words, so the
/// sentences of one operation live in one module beside the rule they come from and no
/// sentence is stated twice.
pub trait OperationWords {
    /// The largest single value one of this operation's sentences QUOTES, in bytes.
    ///
    /// The shared default is the collecting walk's own ceiling, which is right for every
    /// sentence that quotes a value the model keeps short (an enum value, an identifier); an
    /// operation whose sentence quotes a member declaring a `@length` maximum above it states
    /// its own ceiling, read from that maximum, so the ceiling is a MODEL constant and no
    /// answer is sized by the request.
    const MAX_QUOTED_VALUE: usize = MAX_RESTORED_ECHO;

    /// The refusal this operation states for the first violation it has words for, or `None`
    /// to leave the request to the layers behind it.
    ///
    /// The FIRST one, because each of these sentences states ONE member: it is the value a
    /// caller fixing the request changes next.
    fn refusal(refused: &[(::smithy_server_runtime::Violation, SubmittedEcho)]) -> Option<Refused>;
}

/// The member a violation's `path` is at, as the MODEL spells it: the last segment that names
/// a member, with the one letter the framework lowercased restored.
///
/// The framework spells a violation's path in lowerCamel and spells the step into a
/// collection `member`, with a list element contributing its 1-based position
/// (`aws_smithy_schema_server::constraints::path`), so the member a value arrived at is the
/// last segment that is neither — and every member of this model is declared in PascalCase,
/// so the model's own name for it is that segment with its first letter upper-cased again.
pub fn modelled_member_name(path: &str) -> String {
    let named = path
        .split('.')
        .rfind(|segment| *segment != COLLECTION_STEP && !is_position(segment))
        .unwrap_or(path);
    let mut characters = named.chars();
    match characters.next() {
        Some(first) => first.to_uppercase().chain(characters).collect(),
        None => String::new(),
    }
}

/// The member PATH a violation is at, as MediaTailor addresses the parameter it names: the
/// framework's lowerCamel traversal with each collection step folded into the ZERO-based
/// index of the element on the member that holds it.
///
/// The framework walks into an element as `<1-based position>.member`, which names no member
/// of the API at all; MediaTailor addresses the element by its index on the list member
/// (`availMatchingCriteria[0].operator`), so a caller fixing the request edits the element the
/// sentence points at. The rule and the rendering are
/// `service_common::validation_message::api_parameter_path`'s, shared with every other
/// emulated service that addresses an element that way.
pub fn modelled_member_path(path: &str) -> String {
    ::service_common::validation_message::api_parameter_path(path)
}

/// Whether `segment` is a list ELEMENT's position rather than a member name: the framework
/// spells one as the element's 1-based index.
fn is_position(segment: &str) -> bool {
    !segment.is_empty() && segment.bytes().all(|byte| byte.is_ascii_digit())
}

/// The first violation of `refused` reporting a value outside the set a member's enum
/// declares, or `None` when nothing was refused for that reason.
///
/// The FIRST one, because each sentence stated for this class names ONE member: it is the
/// value a caller fixing the request changes next. Every other class is left to the layers
/// behind the one asking, which is what an operation stating a sentence for this class alone
/// wants.
pub fn first_enum_violation(
    refused: &[(::smithy_server_runtime::Violation, SubmittedEcho)],
) -> Option<&::smithy_server_runtime::Violation> {
    refused.iter().map(|(violation, _)| violation).find(|violation| {
        matches!(
            violation.kind,
            ::smithy_server_runtime::ViolationKind::EnumValue(_)
        )
    })
}

/// This layer's answer to `req`, or `None` when the request breaks nothing `W` words — in
/// which case the operation behind it is served.
///
/// The protocol is read, used and dropped inside this one function: neither it nor
/// `&dyn ErasedServiceDefinition` is `Sync`, so holding one across an await would make the
/// served future non-`Send`.
fn worded_refusal<O: Operation, W: OperationWords>(
    svc: &dyn Service,
    req: &RtRequest,
) -> Option<RtResponse> {
    // The codec the request is SERVED in, resolved the way the framework's own dispatch
    // resolves it: this service's own `override_protocol` where it replaces the
    // model-derived one, else the one the definition selects for this request. A layer
    // reading the request with another codec would find another violation set, or none.
    let protocol = svc
        .override_protocol()
        .unwrap_or_else(|| svc.definition().wire_protocol(req).protocol());
    let refused = ::service_common::validation::refusing_violations_with_echoes_quoting_up_to::<O>(
        protocol,
        req,
        W::MAX_QUOTED_VALUE,
    );
    let chosen = W::refusal(&refused)?;
    // The status (400) and the envelope stay the framework's — what this layer chose is the
    // code and the words.
    let violations = refused.into_iter().map(|(violation, _)| violation).collect();
    Some(::service_common::front_door::worded_rejection(
        svc,
        req,
        violations,
        chosen,
    ))
}

/// One modelled operation, served with the members of its request stated in that operation's
/// own words.
///
/// It is an [`Operation`] as well as an [`ErasedOperation`] — every associated item delegated
/// to the operation behind it — so the layers this service already composes around each of
/// its operations (`crate::service::body_member_names::MemberNamedBody`, which reads the
/// operation's own input schema) wrap this one exactly as they wrap an unwrapped operation.
pub struct WordedRefusals<O, W> {
    operation: O,
    /// Which words the refusals of this operation are stated in. A function pointer, so the
    /// marker is `Send + Sync` whatever `W` is and the wrapper can be mounted on the router.
    words: PhantomData<fn() -> W>,
}

impl<O, W> WordedRefusals<O, W> {
    /// Serve `operation` with its refused members stated in `W`'s words.
    pub fn new(operation: O) -> Self {
        Self {
            operation,
            words: PhantomData,
        }
    }
}

impl<O: Operation, W: Send + Sync + 'static> Operation for WordedRefusals<O, W> {
    type Input = O::Input;
    type Output = O::Output;
    type Error = O::Error;

    const NAME: &'static str = O::NAME;
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = O::INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = O::OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = O::SUCCESS_STATUS;

    fn handle(
        &self,
        input: Self::Input,
        ctx: &OperationContext<'_>,
    ) -> impl ::std::future::Future<Output = Result<Self::Output, Self::Error>> + Send {
        self.operation.handle(input, ctx)
    }
}

impl<O: Operation + ErasedOperation, W: OperationWords + Send + Sync + 'static> ErasedOperation
    for WordedRefusals<O, W>
{
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        match worded_refusal::<O, W>(svc, req) {
            Some(response) => ::service_common::served_future::answered(response),
            None => self.operation.run(svc, req, ctx),
        }
    }

    /// The wrapped operation's modelled auth schemes: wording a refusal cannot change which
    /// schemes sign a request.
    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        self.operation.auth_schemes()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The member a path names is the model's own spelling of it, at every depth and through
    /// a collection step.
    #[test]
    fn a_path_names_the_member_the_model_declares() {
        for (case, path, expected) in [
            ("a top-level member", "insertionMode", "InsertionMode"),
            (
                "a member two structures down",
                "beaconingConfiguration.clientSide.reportingMode",
                "ReportingMode",
            ),
            (
                "a member one structure down",
                "yieldOptimizationConfiguration.openRtbTemplate",
                "OpenRtbTemplate",
            ),
            (
                "an element of a list",
                "beaconingConfiguration.clientSide.additionalEventTypes.1.member",
                "AdditionalEventTypes",
            ),
            (
                "a member of a structure inside a list",
                "recurringPrefetchConfiguration.recurringConsumption.availMatchingCriteria.1.member.operator",
                "Operator",
            ),
            ("no path at all", "", ""),
        ] {
            let actual = modelled_member_name(path);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// A path addresses a list ELEMENT by its zero-based index on the member that holds it,
    /// and leaves every other segment as the model spells it.
    #[test]
    fn a_path_addresses_an_element_by_its_index() {
        for (case, path, expected) in [
            ("no collection at all", "scheduleType", "scheduleType"),
            (
                "a member of the first element",
                "consumption.availMatchingCriteria.1.member.operator",
                "consumption.availMatchingCriteria[0].operator",
            ),
            (
                "a member of a later element, two structures down",
                "recurringPrefetchConfiguration.recurringConsumption.availMatchingCriteria.3.member.operator",
                "recurringPrefetchConfiguration.recurringConsumption.availMatchingCriteria[2].operator",
            ),
            (
                "an element that is itself the value",
                "enabledLoggingStrategies.2.member",
                "enabledLoggingStrategies[1]",
            ),
        ] {
            let actual = modelled_member_path(path);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }
}
