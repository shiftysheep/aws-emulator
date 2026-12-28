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
//! What the store refused the write FOR decides the class the catalog write is refused under
//! ([`object_store_answer`]):
//!
//! * a write the store did not PERMIT is an authorization failure, so the catalog write is
//!   refused as one — the service's fixed sentence for a metadata file access denied it
//!   ([`super::messages::ICEBERG_METADATA_ACCESS_DENIED`]), carrying nothing of the principal,
//!   the bucket, the key or the request, because what a client branches on there is the
//!   authorization class and not one run's identifiers;
//! * a write the store could not MAKE for any other reason is the refusal this service already
//!   states for a metadata file it could not write, quoting that store's own answer: its
//!   sentence, the status it answered with and the error code it named, in the clause form an
//!   SDK answer of that store carries — never a sentence this service composed about the
//!   location, so a client matching on `Error Code: NoSuchBucket` reads what the store really
//!   said.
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
/// The variants part over what the store said, because that is what decides the class the catalog
/// write is refused under: a write it did not PERMIT is an authorization failure, a write it could
/// not make for any other reason is reported as this service's sentence for a metadata file it
/// could not write ([`super::messages::iceberg_metadata_not_written`]) quoting that store's own
/// answer, and a call nothing answered at ALL establishes NOTHING about the write, so it refuses no
/// catalog write — an emulator assembled with no object store to ask is not a caller's fault.
#[derive(Debug, Clone)]
pub enum MetadataWriteRefusal {
    /// The store answered that it does not PERMIT the write for the principal it was made for.
    /// It carries that store's own answer, which is what a log of the refused write states — the
    /// catalog's caller is answered the authorization failure itself.
    Denied(String),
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
            Self::Denied(answered) | Self::NotWritten(answered) | Self::Unanswered(answered) => {
                answered
            }
        }
    }
}

/// The object store's OWN answer to a write it did not make, classified by whether that store
/// answered at all and by whether what it answered is that the write was not PERMITTED
/// ([`MetadataWriteRefusal`]), and rendered as that store's SDK renders it: the sentence it
/// stated, followed by the clause naming the store, the status it answered with and the error code
/// it named.
///
/// What the catalog write carries as the reason the metadata file could not be written, so the
/// refusal a client reads carries the store's own classification of the failure — `Error Code:
/// NoSuchBucket` — rather than a sentence this service composed, wherever the refusal quotes that
/// answer at all.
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
    let status = answered.raw().status().as_u16();
    let stated = messages::object_store_refusal(
        refusal.message().unwrap_or(UNSTATED_OBJECT_STORE_ANSWER),
        status,
        code,
    );
    if not_permitted(status, code) {
        return MetadataWriteRefusal::Denied(stated);
    }
    MetadataWriteRefusal::NotWritten(stated)
}

/// Whether the object store's answer says the write was not PERMITTED for the principal it was
/// made for, rather than that it could not be made at all: the store names such a request under
/// its own access-denied code and answers it with the status an unauthorized request is answered
/// with, so either of the two classifies the refusal as an authorization failure.
fn not_permitted(status: u16, code: &str) -> bool {
    status == OBJECT_STORE_FORBIDDEN_STATUS
        || code.eq_ignore_ascii_case(OBJECT_STORE_ACCESS_DENIED_CODE)
}

/// The error code the object store names a request its policies do not permit under.
const OBJECT_STORE_ACCESS_DENIED_CODE: &str = "AccessDenied";

/// The HTTP status the object store answers a request it does not permit with.
const OBJECT_STORE_FORBIDDEN_STATUS: u16 = 403;

/// What a write the object store said nothing about is reported as: there is no answer of that
/// store to quote, so the call is reported as the one thing that is known about it.
const UNSTATED_OBJECT_STORE_ANSWER: &str = "the object store did not answer the write";

#[cfg(test)]
mod tests {
    use super::*;

    /// WHICH answers of the object store say the write was not PERMITTED, which is what decides
    /// whether the catalog write that needed it is refused as an authorization failure or as a
    /// write that could not be made.
    ///
    /// The rows differ along what the store answered: its own access-denied code at the status it
    /// answers an unpermitted request with, that code in another casing, another code at that
    /// same status, and the codes and statuses it answers for things that are NOT authorization
    /// decisions — a bucket it holds none of, a malformed request and a fault of its own.
    #[test]
    fn only_an_authorization_answer_classifies_the_write_as_unpermitted() {
        // (case, the status the store answered with, the code it named, whether that answer says
        //  the write was not permitted)
        let rows: &[(&str, u16, &str, bool)] = &[
            (
                "the store's own code for a request its policies do not permit",
                OBJECT_STORE_FORBIDDEN_STATUS,
                OBJECT_STORE_ACCESS_DENIED_CODE,
                true,
            ),
            (
                "that code in another casing",
                OBJECT_STORE_FORBIDDEN_STATUS,
                "accessdenied",
                true,
            ),
            (
                "another code at the status an unpermitted request is answered with",
                OBJECT_STORE_FORBIDDEN_STATUS,
                "SignatureDoesNotMatch",
                true,
            ),
            (
                "that code answered with another status",
                400,
                OBJECT_STORE_ACCESS_DENIED_CODE,
                true,
            ),
            ("a bucket the store holds none of", 404, "NoSuchBucket", false),
            ("a request the store could not read", 400, "InvalidRequest", false),
            ("a fault of the store's own", 500, "InternalError", false),
        ];
        for (case, status, code, unpermitted) in rows {
            let decided = not_permitted(*status, code);
            assert_eq!(
                decided, *unpermitted,
                "case {case:?}: expected not_permitted({status}, {code:?}) to be {unpermitted}, \
                 got {decided}"
            );
        }
    }
}
