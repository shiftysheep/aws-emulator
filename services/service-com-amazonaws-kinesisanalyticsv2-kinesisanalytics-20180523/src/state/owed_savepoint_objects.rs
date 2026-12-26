// SPDX-License-Identifier: CC0-1.0

//! What an export owes the DESTINATION's object store, as the service that serves a
//! consumer's read of that store reaches it.
//!
//! # The rule this module implements
//!
//! `ExportSnapshot` "writes the data under a unique prefix that it appends to the key prefix
//! that you specify" (`ExportDestinationConfiguration$DestinationS3PrefixLocation`), and the
//! operation is asynchronous: the write lands when the export COMPLETES, which the clock owes
//! rather than any call. The client that then consumes the export calls Amazon S3 and nothing
//! else — it lists the prefix the operation reported, or imports a snapshot from it — so
//! between its calls to this service there is nobody here to materialise what this store's
//! clock has already made due.
//!
//! So this store RECORDS how to hand over what a due export owes, in the register the service
//! that serves the consumer's read consults
//! ([`::service_common::due_object_deliveries`]): every exported savepoint the clock had
//! already made due at the instant of that read is in the bucket the read answers from,
//! whichever service the client last called.
//!
//! # What a hand-over does, and does not decide
//!
//! It writes exactly the objects the stored due instants have already made due
//! ([`super::OwedSavepointObject`]) and decides WHEN nothing: an export still inside its own
//! span is left exactly as it was, and a hand-over that finds nothing due writes nothing. The
//! objects are taken OUT of this store in the one critical section that observes them due, so
//! no object is handed over twice however many readers ask at once, and this store's guard is
//! never held across the write.
//!
//! The object written is the savepoint's metadata object
//! ([`super::SAVEPOINT_METADATA_OBJECT`]) at the key the operation reports its data under
//! ([`super::exported_savepoint_metadata_key`]), so what a later `ImportSnapshot` of that
//! prefix reads is what this export wrote. Its CONTENT is this service's record of the
//! snapshot whose data was exported, derived from the stored snapshot itself; the running
//! state of an Apache Flink job is not part of it, since this emulator runs none and bytes
//! invented for a job that never ran would be a savepoint nothing could restore.

use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Weak};
use std::time::Instant;

use super::OwedSavepointObject;

/// The owner this service's hand-over is recorded under in the shared register: the service
/// principal this service acts as, so however many calls record it the register holds ONE
/// record for this service.
const OWED_DELIVERIES_OWNER: &str = "kinesisanalytics.amazonaws.com";

/// This store's hand-over, as the register of owed object deliveries holds it.
pub struct OwedExportedSavepoints<Eng> {
    /// The shared engine this store lives in, held WEAKLY: the register is in that same
    /// engine, so a strong handle would keep it alive for as long as the register.
    engine: Weak<Eng>,
}

/// Written by hand rather than derived: a derive would demand `Debug` of the engine type, and
/// what is diagnosable about this record is whether the engine it is about is still here.
impl<Eng> ::std::fmt::Debug for OwedExportedSavepoints<Eng> {
    fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        formatter
            .debug_struct("OwedExportedSavepoints")
            .field("engine", &self.engine.upgrade().is_some())
            .finish()
    }
}

impl<Eng: Send + Sync + 'static> ::service_common::due_object_deliveries::OwedObjectDeliveries
    for OwedExportedSavepoints<Eng>
{
    /// Write every exported savepoint this store's clock has already made due, with no store
    /// guard held across the in-process calls it makes.
    fn hand_over<'a>(
        &'a self,
        callback: &'a ::smithy_server_runtime::EmbeddedEmulator,
    ) -> Pin<Box<dyn Future<Output = ()> + Send + 'a>> {
        Box::pin(async move {
            let Some(engine) = self.engine.upgrade() else {
                return;
            };
            let Some(state) = super::service_state(&*engine) else {
                return;
            };
            // The guard is taken for the one critical section that claims what is due and
            // released before anything is written.
            let due = state.lock().take_due_savepoint_objects(Instant::now());
            for object in due {
                write_exported_savepoint(callback, &object).await;
            }
        })
    }
}

/// Write one exported savepoint into the destination bucket, over the emulator's own
/// in-process transport.
///
/// The hop is the tree's shared one ([`::service_common::s3_client`]), so no socket is
/// opened, no name is resolved and nothing outside this process is reachable from it. A write
/// the object store refuses is logged rather than retried: the export it belongs to has
/// already been reported, and there is no caller here to answer.
///
/// The object is written UNDER THE KEY the export asked its destination data to be encrypted
/// with, when that is a key of the caller's own, so a consumer that reads the exported objects
/// back is told the key each one is encrypted under; data the service encrypts under the key
/// AWS owns names no key, leaving the destination to apply its own default.
async fn write_exported_savepoint(
    callback: &::smithy_server_runtime::EmbeddedEmulator,
    object: &OwedSavepointObject,
) {
    let mut write = ::service_common::s3_client::s3_client(callback, &object.region)
        .put_object()
        .bucket(&object.bucket)
        .key(&object.key)
        .body(::aws_sdk_s3::primitives::ByteStream::from(
            object.document.clone().into_bytes(),
        ));
    if let Some(key_id) = object.key_id.as_deref() {
        write = write
            .server_side_encryption(::aws_sdk_s3::types::ServerSideEncryption::AwsKms)
            .ssekms_key_id(key_id);
    }
    let answered = write.send().await;
    if let Err(error) = answered {
        ::tracing::warn!(
            bucket = %object.bucket,
            key = %object.key,
            error = ?error,
            "the emulator's Amazon S3 refused the savepoint an export wrote"
        );
    }
}

/// Record, in the shared register, how this store hands over what its due exports owe.
///
/// Called from the operation that leaves this store owing one, and recorded under the one
/// owner name, so the register holds one record for this service however many calls are
/// served. An engine that vends no register records nothing, which is the position every read
/// was in before the register existed.
pub fn record_owed_savepoint_objects<Eng: Send + Sync + 'static>(engine: &Arc<Eng>) {
    if let Some(register) =
        ::service_common::due_object_deliveries::DueObjectDeliveries::of(&**engine)
    {
        register.owing(
            OWED_DELIVERIES_OWNER,
            Arc::new(OwedExportedSavepoints {
                engine: Arc::downgrade(engine),
            }),
        );
    }
}
