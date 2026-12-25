// SPDX-License-Identifier: CC0-1.0

//! How a layer-upload request is ADDRESSED, and what is resolved in what order.
//!
//! An upload is a SUBRESOURCE: `InitiateLayerUpload` opens it against one repository of one
//! registry, and `UploadLayerPart` / `CompleteLayerUpload` address it by the `uploadId` that
//! call minted, inside the repository it was opened for. The REGISTRY such a request names
//! is ADDRESSING — `registryId` says which registry the call is served by, an account id or
//! a registry alias ([`crate::state`]) — so it is resolved before the request is read at
//! all: a request naming a registry this service does not serve is answered with the
//! repository-level miss that registry holds for every name, naming the registry the request
//! asked about, whatever upload id it carries. The REPOSITORY, by contrast, is resolved by
//! the operation's own handler, after the model's input validation: a request naming the
//! registry it is served by keeps the parameter refusal the model states for a malformed
//! upload id, and is answered the repository-level miss only once that id is well formed.
//!
//! WHY IT IS HERE and not in the handlers: the framework reads and validates a request's
//! input against the model BEFORE any handler runs, so an `uploadId` outside the modelled
//! `@pattern` on `UploadId` would otherwise be answered as a parameter refusal even for a
//! request addressed to a registry this service does not serve. This layer is therefore
//! where that one ordering is decided, and it decides it with the framework's own validating
//! walk (`aws_smithy_schema_server::constraints::validate`) and this service's own registry
//! and refusal wording ([`crate::state`]) rather than with a second copy of either: nothing
//! about which values are admitted, which registries are served, or how the refusal is
//! worded is restated here.
//!
//! What this layer does NOT re-order: a request whose repository-ADDRESSING members are
//! themselves outside the model (a `repositoryName` outside the naming grammar, a
//! `registryId` outside its length, a `repositoryType` outside its value set) keeps the
//! parameter refusal the framework states for it — such a request addresses no registry and
//! names no repository to state a miss about.

use ::aws_smithy_runtime_api::http::Request as RtRequest;
use ::aws_smithy_schema_server::constraints::validate;
use ::smithy_server_runtime::{DeserializableStruct, Operation, Refused, ServerHttpProtocol};

use crate::ops::types::{CompleteLayerUploadInput, UploadLayerPartInput};

/// The members that say WHERE a layer-upload request's upload is looked for, as the
/// validating walk spells the paths to them: a request the model refuses one of these about
/// addresses nothing, so its own parameter refusal stands.
const ADDRESSING_MEMBERS: &[&str] = &["repositoryName", "registryId", "repositoryType"];

/// The `__type` a repository this registry cannot resolve is stated as: the error the model
/// declares for it on every operation that takes a `repositoryName`.
const REPOSITORY_NOT_FOUND: &str = "RepositoryNotFoundException";

/// What a layer-upload request addresses: the repository it names, in the registry it names,
/// in the tier it selects.
///
/// Implemented for the input of each operation that addresses an upload INSIDE a repository,
/// so the ordering below is stated once over both rather than per operation.
trait AddressesAnUpload {
    /// The `repositoryName` the request names.
    fn repository_name(&self) -> &str;
    /// The `registryId` the request names, if any — an account id or a registry alias.
    fn requested_registry(&self) -> Option<&str>;
}

impl AddressesAnUpload for UploadLayerPartInput {
    fn repository_name(&self) -> &str {
        &self.repository_name
    }

    fn requested_registry(&self) -> Option<&str> {
        self.registry_id.as_deref()
    }
}

impl AddressesAnUpload for CompleteLayerUploadInput {
    fn repository_name(&self) -> &str {
        &self.repository_name
    }

    fn requested_registry(&self) -> Option<&str> {
        self.registry_id.as_deref()
    }
}

/// How this service answers a layer-upload request addressed to a registry it does not
/// serve — or `None` when the request is not one of those, which leaves every answer exactly
/// as the framework and the operation's own handler make it.
pub fn registry_before_the_request_is_read<Eng: Send + Sync + 'static>(
    engine: &Eng,
    protocol: &dyn ServerHttpProtocol,
    req: &RtRequest,
    operation: &str,
) -> Option<Refused> {
    match operation {
        name if name == <crate::ops::upload_layer_part::UploadLayerPart<Eng> as Operation>::NAME => {
            unserved_registry::<crate::ops::upload_layer_part::UploadLayerPart<Eng>, Eng>(
                engine, protocol, req,
            )
        }
        name
            if name
                == <crate::ops::complete_layer_upload::CompleteLayerUpload<Eng> as Operation>::NAME =>
        {
            unserved_registry::<crate::ops::complete_layer_upload::CompleteLayerUpload<Eng>, Eng>(
                engine, protocol, req,
            )
        }
        _ => None,
    }
}

/// The repository-level refusal for `Op`'s request, when the registry it addresses is not
/// one this service serves and the model refuses nothing about the members that address it.
///
/// `None` in every other case: a request addressed to the registry this service serves
/// reaches the framework's validation and then the handler, which resolve the upload id's
/// form and the repository in that order; and a request the model refuses an addressing
/// member about keeps the parameter refusal for that member.
fn unserved_registry<Op, Eng>(
    engine: &Eng,
    protocol: &dyn ServerHttpProtocol,
    req: &RtRequest,
) -> Option<Refused>
where
    Op: Operation,
    Op::Input: DeserializableStruct + AddressesAnUpload,
    Eng: Send + Sync + 'static,
{
    let input = read_input::<Op>(protocol, req)?;
    // The framework's own walk, so WHICH values the model admits is not restated here: it
    // is read only to leave an addressing member's own refusal standing.
    let violations = validate(&input, Op::INPUT_SCHEMA);
    if violations
        .iter()
        .any(|violation| ADDRESSING_MEMBERS.contains(&violation.path.as_str()))
    {
        return None;
    }
    let state = crate::state::service_state(engine)?;
    let store = state.lock();
    if store.serves_requested_registry(input.requested_registry()) {
        return None;
    }
    Some(Refused {
        code: REPOSITORY_NOT_FOUND.to_string(),
        message: store.repository_not_found_in(input.repository_name(), input.requested_registry()),
    })
}

/// `Op`'s input as the request carries it, or `None` when the request does not READ at all
/// — an unreadable body or an absent required member names no registry, and the framework
/// words both itself.
fn read_input<Op: Operation>(protocol: &dyn ServerHttpProtocol, req: &RtRequest) -> Option<Op::Input>
where
    Op::Input: DeserializableStruct,
{
    let mut deserializer = protocol.deserialize_input(req, Op::INPUT_SCHEMA).ok()?;
    <Op::Input as DeserializableStruct>::deserialize(&mut *deserializer).ok()
}
