// SPDX-License-Identifier: CC0-1.0

//! WHO the Amazon S3 write of an Iceberg METADATA FILE is made as: the CALLER of the catalog
//! write that mints or advances the table.
//!
//! # The rule this module implements
//!
//! An Iceberg table IS the object its `metadata_location` points at, and that object is written
//! as part of the catalog write that mints or advances the table — with the CALLER's own
//! credentials, not with a role of this service's choosing. So the object store authorizes it
//! like any other signed `PutObject` of that principal, against the documents in force on it and
//! the bucket's own policy, and a caller those documents do not permit cannot have the metadata
//! file written for it: the catalog write it asked for is refused with the store's own answer and
//! NOTHING is registered or repointed, while granting the write makes the same request succeed.
//!
//! The call is made on the caller's behalf, which is what a FORWARD ACCESS SESSION says: this
//! service mints a credential for the one call, records under it that the call arrives through
//! this service for the caller whose own request needed it
//! ([`::service_common::forward_access_sessions`]), and signs the write with it — so the object
//! store resolves the principal from the credential the ORIGINATING request presented and
//! decides the write for that caller. The credential and the record live only while the write is
//! in flight: dropping the session forgets the record and deletes the credential.
//!
//! A session that could not be opened at all leaves the write to be made with this emulator's own
//! credentials and decided as a direct call, which is the answer every write already got before
//! this path existed.
//!
//! # The answer a refused write carries
//!
//! The refusal reported to the catalog's caller is the one this service already states for a
//! metadata file it could not write, quoting the OBJECT STORE's own answer: its sentence, the
//! status it answered with and the error code it named, in the clause form an SDK answer of that
//! store carries ([`object_store_answer`]) — never a sentence this service composed about the
//! location, so a client matching on `Error Code: AccessDenied` or `Error Code: NoSuchBucket`
//! reads what the store really said.
//!
//! Nothing here reaches the network: the write travels the in-process hop every emulated service
//! reaches another through.

use ::aws_smithy_types::error::metadata::ProvideErrorMetadata;

use super::*;

/// The provider name the credential ONE write made in a forward access session carries: it names
/// this service's path to the object rather than any AWS credential source, and never travels on
/// the wire.
const SESSION_CREDENTIAL_PROVIDER: &str = "aws-emulator-forward-access-session";

/// This service's endpoint prefix, which its regional endpoint name is built from — the name the
/// directory of in-flight calls records as the service a write is arriving THROUGH.
const ENDPOINT_PREFIX: &str = "glue";

/// This service's regional endpoint name, which is what the directory of in-flight calls records
/// as the service a write is arriving THROUGH.
fn via_service(region: &str) -> String {
    format!("{ENDPOINT_PREFIX}.{region}.amazonaws.com")
}

/// The Amazon S3 client an Iceberg metadata write is made with, and the session it is made in.
///
/// The session is HELD by the value: it must outlive the call, because dropping it deletes the
/// credential the call is signed with and forgets the record that says whose behalf it is made
/// on.
pub(super) struct CallerWrite<'ctx> {
    /// The client the write goes through, signed as the session's credential where one was
    /// opened and with this emulator's own where none could be.
    client: ::aws_sdk_s3::Client,
    /// The in-flight record of this one call, dropped when the write is done.
    _session: Option<::service_common::forward_access_sessions::InFlightSession<'ctx>>,
}

impl CallerWrite<'_> {
    /// The client to make the write with.
    pub(super) fn client(&self) -> &::aws_sdk_s3::Client {
        &self.client
    }
}

impl ::std::fmt::Debug for CallerWrite<'_> {
    /// Names the session the write is made in and never the credential it is signed with.
    fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        formatter
            .debug_struct("CallerWrite")
            .field("in_session", &self._session.is_some())
            .finish_non_exhaustive()
    }
}

/// Open the forward access session ONE Iceberg metadata write is made in, and build the client
/// that presents its credential.
///
/// Call it with NO state guard held, and keep the value for the whole call.
pub(super) fn as_the_caller<'ctx, Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &'ctx ::smithy_server_runtime::OperationContext<'_>,
    region: &str,
) -> CallerWrite<'ctx> {
    let session = ::service_common::forward_access_sessions::open(engine, ctx, &via_service(region));
    let client = match session.as_ref() {
        Some(session) => ::service_common::s3_client::s3_client_signed_as(
            ctx.callback(),
            region,
            ::aws_sdk_s3::config::Credentials::new(
                session.access_key_id().to_string(),
                session.secret_access_key().to_string(),
                None,
                None,
                SESSION_CREDENTIAL_PROVIDER,
            ),
        ),
        None => column_statistics_source::s3_client(ctx, region),
    };
    CallerWrite {
        client,
        _session: session,
    }
}

/// WHY the object store did not make the write, as that store answered it.
///
/// What the catalog answers its own caller with is the refusal this service already states for a
/// metadata file it could not write ([`super::messages::iceberg_metadata_not_written`]), quoting
/// that store's own answer — the write the store refused as unauthorized included, because it is
/// the same write of the same file, reported by the same sentence over whatever the store said.
/// What the two variants part over is whether the store SAID anything: a call nothing answered at
/// all establishes NOTHING about the write, so it refuses no catalog write — an emulator assembled
/// with no object store to ask is not a caller's fault.
#[derive(Debug, Clone)]
pub enum MetadataWriteRefusal {
    /// The store answered the write, carrying that answer: the sentence it stated, the status it
    /// answered with and the error code it named.
    NotWritten(String),
    /// Nothing answered the write: there is no object store to ask, or the call could not be
    /// dispatched. It carries what is known about the call, which is nothing about the location.
    Unanswered(String),
}

impl MetadataWriteRefusal {
    /// The store's answer, as the refusal carries it.
    #[must_use]
    pub fn answered(&self) -> &str {
        match self {
            Self::NotWritten(answered) | Self::Unanswered(answered) => answered,
        }
    }
}

/// The object store's OWN answer to a write it did not make, classified by whether that store
/// answered at all ([`MetadataWriteRefusal`]) and rendered as that store's SDK renders it: the
/// sentence it stated, followed by the clause naming the store, the status it answered with and
/// the error code it named.
///
/// What the catalog write carries as the reason the metadata file could not be written, so the
/// refusal a client reads carries the store's own classification of the failure — `Error Code:
/// AccessDenied`, `Error Code: NoSuchBucket` — rather than a sentence this service composed.
///
/// A failure carrying no error CODE is not an answer about the write at all — there was no object
/// store to ask, or the call could not be dispatched — which is the same reading every other
/// question this tree puts to an object store makes of it
/// ([`::service_common::s3_object_read::answered_refusal`]).
pub(super) fn object_store_answer<E: ProvideErrorMetadata + ::std::error::Error + 'static>(
    error: &::aws_smithy_runtime_api::client::result::SdkError<
        E,
        ::aws_smithy_runtime_api::client::orchestrator::HttpResponse,
    >,
) -> MetadataWriteRefusal {
    let unanswered = || {
        ::tracing::warn!(
            error = %::aws_smithy_types::error::display::DisplayErrorContext(error),
            "nothing answered the write of an Iceberg metadata file: this emulator has no Amazon \
             S3 to write to"
        );
        MetadataWriteRefusal::Unanswered(UNSTATED_OBJECT_STORE_ANSWER.to_string())
    };
    let ::aws_smithy_runtime_api::client::result::SdkError::ServiceError(answered) = error else {
        return unanswered();
    };
    let refusal = answered.err();
    let Some(code) = refusal.code() else {
        return unanswered();
    };
    MetadataWriteRefusal::NotWritten(messages::object_store_refusal(
        refusal.message().unwrap_or(UNSTATED_OBJECT_STORE_ANSWER),
        answered.raw().status().as_u16(),
        code,
    ))
}

/// What a write the object store said nothing about is reported as: there is no answer of that
/// store to quote, so the call is reported as the one thing that is known about it.
const UNSTATED_OBJECT_STORE_ANSWER: &str = "the object store did not answer the write";
