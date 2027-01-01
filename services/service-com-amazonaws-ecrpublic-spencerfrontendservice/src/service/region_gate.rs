// SPDX-License-Identifier: CC0-1.0

//! The REGION ADMISSION in front of every operation this service serves: whether the Region
//! a request is signed for performs the action it named at all.
//!
//! AWS performs ECR Public's actions where it publishes a front door of this API
//! ([`crate::state::ENDPOINT_REGIONS`]) and answers `UnsupportedCommandException` ("The
//! action isn't supported in this Region", client, HTTP 400) to a caller signed for a Region
//! that publishes none — such a caller never reached this API there at all. Its
//! account-global control action, the registry-catalog write that rebrands the account's
//! single public registry, is performed at the primary front door alone
//! ([`crate::state::API_REGION`], [`crate::state::REGION_SCOPED_OPERATIONS`]), so even the
//! other published Region is refused that one; every other action, the legs of an image push
//! included, is performed at either front door this API publishes. A request a Region does
//! not perform is
//! REFUSED before anything of it is read: before its input is validated against the model,
//! before the IAM decision, and before any handler resolves the registry, the repository or
//! the upload it names.
//!
//! WHY IT IS ONE WRAPPER round the dispatch rather than a line in each handler: the
//! admission is a fact of the REGION the request was signed for and of the ACTION it named,
//! and not of what that action carries, so it is owed the same answer whichever layer
//! would otherwise have built one. A handler-level check cannot give it: the framework reads
//! and validates a request's input BEFORE a handler runs, so a malformed member would be
//! answered `InvalidParameterException` where AWS answers the Region refusal, and the caller
//! would be told to fix a parameter of a call that Region does not perform.
//!
//! What is held to the rule is a CLIENT's request. The call one emulated service makes INTO
//! this one in-process is this process reaching its own registry on behalf of a client it
//! already served elsewhere, not a credential presented at a regional front door, so such a
//! hop is admitted ([`is_in_process_call`]).
//!
//! A request carrying no SigV4 credential scope names no Region at all, so there is nothing
//! to refuse it for ([`crate::state::unsupported_in_region`]).
//!
//! The refusal is rendered through the service's OWN definition, so it leaves this endpoint
//! in the same `awsJson1_1` envelope as every other pre-dispatch refusal. It names the
//! operation the caller invoked and the Region such a caller is directed to, and nothing of
//! this registry's state.
//!
//! The same dispatch carries the one other answer this service owes AHEAD of the model's own
//! input validation: the registry a layer-upload request addresses
//! ([`super::upload_addressing`]).

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use ::aws_smithy_schema_server::ProtocolError;
use ::smithy_server_runtime::{BoxFuture, ErasedOperation, OperationContext, Refused, Service};
use ::std::sync::Arc;

/// The `__type` a Region refusal carries: the service-common error the model declares for
/// it (`smithy_query(query="service_info")` reports `UnsupportedCommandException` under
/// `common_errors`), whose modelled `httpError` is the 400 the envelope below renders.
const UNSUPPORTED_COMMAND: &str = "UnsupportedCommandException";

/// Serves the modelled operation this service's routing table names, for a request whose
/// Region performs that action; refuses a request whose Region does not perform it.
///
/// The operation a request named is resolved from the service's own routing table at
/// dispatch, so this one wrapper fronts every modelled operation at once rather than holding
/// one of each. It carries the shared engine because the ordering question it settles for a
/// layer-upload request is answered from this service's own state
/// ([`super::upload_addressing`]).
pub struct RegionAdmitted<Eng> {
    /// The shared engine, so the repository a layer-upload request names is resolved in the
    /// store its handlers answer from rather than in a second copy of it.
    engine: Arc<Eng>,
}

impl<Eng> RegionAdmitted<Eng> {
    /// Front this service's dispatch, reading its registry through the shared engine.
    pub fn new(engine: Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: Send + Sync + 'static> ErasedOperation for RegionAdmitted<Eng> {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(async move {
            // The service's model-derived half is read inside these blocks and not held
            // past them: `&dyn ErasedServiceDefinition` is not `Sync`, and the future
            // returned here is `Send`.
            let refused = {
                let definition = svc.definition();
                match definition.protocol().routing_key(req).ok() {
                    Some(operation) => refusal_for_region(operation, ctx).or_else(|| {
                        // Then the one answer this service owes ahead of the model's own
                        // input validation, for a request whose Region performs the action:
                        // the registry a layer-upload request addresses.
                        super::upload_addressing::registry_before_the_request_is_read(
                            &*self.engine,
                            definition.wire_protocol(req).protocol(),
                            req,
                            operation,
                        )
                    }),
                    None => None,
                }
            };
            if let Some(refused) = refused {
                // The status and the envelope stay with the protocol, which owns them: a
                // client refusal renders as this service's 400, and the code and message
                // chosen here replace the framework's wording for it.
                return svc
                    .definition()
                    .refusal_response(ProtocolError::Invalid(Vec::new()), Some(refused), req);
            }
            let Some(operation) = modelled_operation(svc, req) else {
                // Unreachable: this dispatch is reached only through
                // `override_operation`, which resolved its key from that same table.
                return svc.definition().routing_error_response(req);
            };
            operation.run(svc, req, ctx).await
        })
    }
}

/// How this service states a call of `operation` asked for from a Region that does not
/// perform it, or `None` when that Region performs it
/// ([`crate::state::unsupported_in_region`]) and when the request is this process calling
/// itself ([`is_in_process_call`]).
fn refusal_for_region(operation: &str, ctx: &OperationContext<'_>) -> Option<Refused> {
    if is_in_process_call(ctx.parts()) {
        return None;
    }
    let unsupported = crate::state::unsupported_in_region(ctx.parts(), operation)?;
    Some(Refused {
        code: UNSUPPORTED_COMMAND.to_string(),
        message: unsupported.message.unwrap_or_default(),
    })
}

/// Whether the request arrived through the IN-PROCESS callback one emulated service calls
/// another with, rather than from a client outside the emulator.
///
/// Such a call carries the chain-depth extension the framework stamps on every callback
/// ([`::smithy_server_runtime::CallbackRecursionDepth`]), which an external request carries
/// none of — so it is the one thing about a request a caller outside this process cannot
/// state for itself. The stamp is always the NEXT depth of the chain, so it is never zero.
fn is_in_process_call(parts: &::http::request::Parts) -> bool {
    parts
        .extensions
        .get::<::smithy_server_runtime::CallbackRecursionDepth>()
        .is_some_and(|depth| depth.0 > 0)
}

/// The operation this service's model-derived routing table names for this request.
fn modelled_operation<'s>(
    svc: &'s dyn Service,
    req: &RtRequest,
) -> Option<&'s dyn ErasedOperation> {
    let key = svc.definition().protocol().routing_key(req).ok()?;
    svc.definition().routing_table().get(key)
}
