// SPDX-License-Identifier: CC0-1.0

//! @op CreateMountSession
//!
//! Issues a mount session for an existing file system: the endpoints a client can mount it
//! at, each with its address, the port it answers on and a mount token the client presents.
//!
//! An endpoint is not minted per request. The places a file system is mountable are the
//! endpoints the SERVICE provisioned for it as it was brought to `available` — one per
//! Availability Zone of its Region, each at an address of the service's own network (the
//! mount-session rules in [`crate::state`]) — so a client that created a file system, waited
//! for it to be available and asked for a session is handed those endpoints without creating
//! anything else first. `preferredAvailabilityZoneId` is best effort: it ORDERS those
//! endpoints and never removes one, so a preference nothing matches still answers with the
//! endpoints the file system has. A file system this service is still configuring has no
//! session to issue yet, which is the modelled 409; a file system this service does not hold
//! is the modelled 404; and the `EXTERNAL_NETWORK` connection the model documents as
//! unsupported is the modelled 400 — asked in that order, because what this service supports
//! for a file system is a question about a file system it holds.
//!
//! Shared types live in `super::types`; the error channel in `crate::scaffolded`.
//!
//! ---
//!
//! # Modeled contract for `CreateMountSession`
//!
//! What AWS documents for this operation, from this service's Smithy model. HTML is
//! stripped and long entries are clipped at ` …`. For the FULL text of any one item,
//! ask the model rather than reading the raw JSON:
//!
//! ```text
//! smithy_query(query="doc",shape="<Shape>",member="<Member>",model_path="services/service-com-amazonaws-s3files-s3files/smithy-model/com-amazonaws-s3files-s3files.json")
//! ```
//!
//! Creates a mount session for an S3 File System and returns a set of endpoints that you
//! can use to mount the file system. Each endpoint includes an IP address, a port, and a
//! mount token that a client presents when it connects to the endpoint.
//!
//! ## Input
//!
//! * `fileSystemId` (FileSystemId, len ..128, pattern
//!   ^(arn:aws[-a-z]*:s3files:[0-9a-z-:]+:file-system/fs-[0-9a-f]{17,40}|fs-[0-9a-f]{17,40})$)
//!   **required** — The ID of the S3 File System for which to create the mount session.
//! * `networkOrigin` (NetworkOrigin, one of: AWS_NETWORK | EXTERNAL_NETWORK) — Indicates
//!   whether the client connects to the file system from within the Amazon Web Services Cloud
//!   (AWS_NETWORK). External network (EXTERNAL_NETWORK) connections are not supported.
//! * `preferredAvailabilityZoneId` (AvailabilityZoneId) — The ID of the Availability Zone
//!   (for example, use1-az1) in which you prefer the returned endpoints to be located. The
//!   Availability Zone must be in the same Amazon Web Services Region as the file system.
//!   This preference is best effort: if an endpoint in the preferred Availability Zone isn't
//!   available, endpoints in another Availability Zone are returned instead of failing the
//!   request. If you don't specify a value, endpoints are returned without an Availability
//!   Zone preference.
//!
//! ## Output
//!
//! * `endpoints` (MountSessionEndpoints) — The endpoints that you can use to mount the file
//!   system. Each endpoint includes an IP address, a port, and a mount token.
//! * `fileSystemId` (FileSystemId, len ..128, pattern
//!   ^(arn:aws[-a-z]*:s3files:[0-9a-z-:]+:file-system/fs-[0-9a-f]{17,40}|fs-[0-9a-f]{17,40})$)
//!   — The ID of the S3 File System that the mount session applies to.
//! * `preferredAvailabilityZoneId` (AvailabilityZoneId) — The ID of the preferred
//!   Availability Zone that was specified in the request, if any. The Availability Zone of an
//!   individual endpoint can differ from this value.
//!
//! ## Errors
//!
//! * `ConflictException` (HTTP 409) — The request conflicts with the current state of the
//!   resource. This can occur when trying to create a resource that already exists or delete
//!   a resource that is in use.
//! * `InternalServerException` (HTTP 500) — An internal server error occurred. Retry your
//!   request.
//! * `ResourceNotFoundException` (HTTP 404) — The specified resource was not found. Verify
//!   that the resource exists and that you have permission to access it.
//! * `ValidationException` (HTTP 400) — The input parameters are not valid. Check the
//!   parameter values and try again.

#[allow(unused_imports)]
use super::types::*;

// `#[operation_error]` below expands to an invocation of the LOCAL declarative
// `smithy!` macro, which this line is what emits into the module. Without it the
// expansion fails with `cannot find macro 'smithy' in this scope` and the
// `CreateMountSessionError` enum is never produced.
smithy_macros::smithy_model!("smithy-model/com-amazonaws-s3files-s3files.json");

// The operation's MODELED errors. `#[operation_error]` accepts only variants the
// model declares for this operation, so the scaffold's `NotImplemented` cannot live
// here — hence the `CreateMountSessionError` alias below. An operation that models no errors
// generates an UNINHABITED enum here, which is correct and expected: there is nothing
// to construct until the model says otherwise.
#[smithy_macros::operation_error("com.amazonaws.s3files#CreateMountSession")]
#[derive(Debug)]
pub enum CreateMountSessionErrorModeled {
    ConflictException(ConflictException),
    InternalServerException(InternalServerException),
    ResourceNotFoundException(ResourceNotFoundException),
    ValidationException(ValidationException),
}

/// This operation's error channel, as the generated `impl Operation` names it
/// (`crate::ops::create_mount_session::CreateMountSessionError`). Wrapping the modeled enum is what
/// lets a scaffolded operation answer 501 for one whose model declares no errors at all.
pub type CreateMountSessionError = crate::scaffolded::Scaffolded<CreateMountSessionErrorModeled>;

/// Lets `?` and `.into()` lift a modeled failure into the error channel, so an
/// implemented handler writes `Err(SomeModeledError.into())` rather than naming the
/// wrapper variant. See `crate::scaffolded` for how to drop the wrapper entirely once
/// this operation is implemented.
impl From<CreateMountSessionErrorModeled> for CreateMountSessionError {
    fn from(modeled: CreateMountSessionErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

/// The `CreateMountSession` operation.
///
/// Owns the shared engine (the constructor seam) and implements
/// [`smithy_server_runtime::Operation`]. Generic over the engine type `Eng`, so this
/// crate names no concrete engine type: a migrated service that needs state picks a
/// concrete engine where it mounts the service, not here.
pub struct CreateMountSession<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> CreateMountSession<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for CreateMountSession<Eng>
{
    type Input = CreateMountSessionInput;
    type Output = CreateMountSessionOutput;
    type Error = CreateMountSessionError;

    const NAME: &'static str = "CreateMountSession";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::CREATE_MOUNT_SESSION_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::CREATE_MOUNT_SESSION_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        let now = ::std::time::SystemTime::now();

        let state = crate::state::service_state(&*self.engine).ok_or_else(|| {
            CreateMountSessionErrorModeled::InternalServerException(
                crate::state::store_unavailable(),
            )
        })?;

        // `fileSystemId` accepts the bare id or the ARN; both name the same record.
        let file_system_id = crate::state::file_system_id_of(&input.file_system_id)
            .ok_or_else(|| {
                CreateMountSessionErrorModeled::ValidationException(crate::state::invalid(
                    format!(
                        "fileSystemId must be a file system id (fs-<hex>) or its ARN, got {:?}",
                        input.file_system_id
                    ),
                ))
            })?
            .to_string();

        let endpoints = {
            let mut store = state.lock();
            // The move to `available` every resource was already owed: owed at its own instant
            // whether or not anybody called, and it is what provisions the endpoints a session
            // is issued over.
            store.settle(now);
            let Some(file_system) = store.file_systems.get(&file_system_id) else {
                return Err(CreateMountSessionErrorModeled::ResourceNotFoundException(
                    crate::state::not_found(crate::state::FILE_SYSTEM_NOT_FOUND_MESSAGE),
                )
                .into());
            };

            // "External network (EXTERNAL_NETWORK) connections are not supported": every
            // endpoint this service reports is a private address of its own network inside the
            // Amazon Web Services Cloud, so a request asking to connect from outside it asks
            // for an endpoint there is none of. `AWS_NETWORK` is the origin served, a request
            // that named none is answered for it, and a value the enum does not declare names
            // no origin at all.
            //
            // Asked AFTER the file system the path names is resolved: what this service
            // supports for a file system is a question about that file system, so a request
            // naming one this service does not hold is answered for the resource it named and
            // never for a rule about a resource that is not there.
            if let Some(network_origin) = input.network_origin.as_deref() {
                if network_origin == crate::state::NETWORK_ORIGIN_EXTERNAL_NETWORK {
                    return Err(CreateMountSessionErrorModeled::ValidationException(
                        crate::state::invalid(crate::state::EXTERNAL_NETWORK_UNSUPPORTED_MESSAGE),
                    )
                    .into());
                }
                if network_origin != crate::state::NETWORK_ORIGIN_AWS_NETWORK {
                    return Err(CreateMountSessionErrorModeled::ValidationException(
                        crate::state::invalid(crate::state::undeclared_network_origin(
                            network_origin,
                        )),
                    )
                    .into());
                }
            }

            // A file system is provisioned with its endpoints as it is brought to
            // `available`, so one the service is still configuring has no session to issue
            // yet — the modelled 409, which clears on its own.
            if file_system.status != crate::state::STATUS_AVAILABLE {
                return Err(CreateMountSessionErrorModeled::ConflictException(
                    crate::state::file_system_still_configuring(&file_system_id),
                )
                .into());
            }
            // The endpoints the file system IS reachable at, read off its own record — never
            // a value this handler composes — with the request's zone preference ordering
            // them.
            store.mount_session_endpoints(
                &file_system_id,
                input.preferred_availability_zone_id.as_deref(),
            )
        };

        let mut reported = Vec::with_capacity(endpoints.len());
        for endpoint in &endpoints {
            // Each endpoint carries its own token, minted by the emulator's credential store;
            // nothing here constructs a secret.
            let Some(mount_token) = crate::state::mint_mount_token(ctx.credential_store()) else {
                return Err(CreateMountSessionErrorModeled::InternalServerException(
                    crate::state::mount_token_not_issued(),
                )
                .into());
            };
            reported.push(crate::state::mount_session_endpoint(
                endpoint,
                mount_token,
                now,
            ));
        }

        Ok(CreateMountSessionOutput {
            // The id of the record the session was issued for, so a caller that named the ARN
            // is answered with the file system the session applies to either way.
            file_system_id: Some(file_system_id),
            // "The ID of the preferred Availability Zone that was specified in the request, if
            // any" — the preference as asked for, which an individual endpoint's own zone may
            // differ from.
            preferred_availability_zone_id: input.preferred_availability_zone_id,
            endpoints: Some(reported),
        })
    }
}
