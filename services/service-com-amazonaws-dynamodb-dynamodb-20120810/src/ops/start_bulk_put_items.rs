// SPDX-License-Identifier: CC0-1.0

//! @op StartBulkPutItems
//! IMPLEMENTED: starts ONE bulk operation that reads the items staged in Amazon S3 and
//! writes them into an EXISTING table, records that operation under an ARN of its own and
//! answers that ARN with the status the operation is in.
//!
//! A bulk operation is a RESOURCE: it is addressed by its own ARN, it carries a status, and
//! `ListBulkOperations` reports it afterwards — so what this call answers is the operation
//! it started rather than the result of the writes. The operation is reported `IN_PROGRESS`
//! for one transition span and the status it settled into from then on
//! ([`crate::state::STATUS_TRANSITION`]), which is the span every clock-owed transition of
//! this emulator takes; nothing sleeps for it, because the due instant is stored on the
//! record and every reader derives the status from the clock
//! ([`crate::state::BulkOperation::status`]).
//!
//! IDEMPOTENT PER `ClientToken`: a call that repeats the token of an earlier call inside
//! the window a token stands for ([`crate::state::BULK_OPERATION_CLIENT_TOKEN_WINDOW`])
//! starts NO second operation and answers the one that token already started, so a client
//! that retries a bulk put reads back one operation rather than two — which is what makes
//! the retry safe, since a second operation would write the source a second time. A call
//! that reuses the token and CHANGES any other member asks for something that token does
//! not stand for, and is refused as the idempotency mismatch it is
//! ([`crate::state::bulk_put_request_signature`] is what two requests are compared
//! through).
//!
//! WHAT IT READS AND WHAT IT WRITES. `InputS3Configuration` names the bucket, the key
//! prefix, the format and the compression the items are staged in, which is the same source
//! an `ImportTable` reads — so this reads it through the same reader and decoder
//! ([`crate::state::read_import_source`], [`crate::state::imported_items`]), with the
//! calling principal's own S3 permissions — though the FORMATS it admits are its own and
//! narrower than an import's
//! (`smithy_query(query="shape", shape="com.amazonaws.dynamodb#BulkOperationInputFormat")`), and
//! each decoded item is then held to exactly
//! what a single-item write holds one to (its numbers canonicalized, its values held to the
//! documented domain, the documented 400 KB ceiling, the table's own key schema) and stored
//! through the one write seam this service stores an item through. So the items a bulk put
//! wrote are read back by `GetItem`, `Query`, `Scan` and every index of the table exactly as
//! a `PutItem`'s are, and the changes reach the table's stream the same way. A record the
//! table cannot hold is counted among the operation's errors and the rest still land, the
//! way an import task logs an error for one and carries on.
//!
//! A staged record is a WRITE REQUEST, so it may state the CONDITION its write is made
//! under beside the item ([`crate::state::RecordCondition`]), and a record whose condition
//! the item its key holds does not satisfy is SKIPPED: nothing is written for it, that item
//! is left exactly as it was, no stream record is emitted for it, and it is reported under
//! the operation's condition-check output rather than counted among its failed items — "the
//! bulk operation finished without parsing or validation errors. Condition-check failures do
//! not cause the operation to complete with errors" (`BulkOperationStatus`, COMPLETED) and
//! "condition-check failures do not increase this count"
//! (`BulkOperationDescription$FailedItemCount`), while the record is still one the operation
//! PROCESSED ([`crate::state::ComAmazonawsDynamodbDynamodb20120810State::apply_bulk_put_records`]).
//!
//! WHAT ELSE IT READS AND WHAT ELSE IT WRITES. `OutputS3Configuration` names where the
//! operation reports its per-record outcomes — a location every request must name — and the
//! task that RAN materializes those objects there, through Amazon S3's own store on this
//! engine and with the calling principal's own permissions, so a client that lists the
//! operation's output prefix and reads the manifest it holds reads what this task wrote
//! ([`crate::state::write_bulk_operation_output`]): the manifest naming the input objects it
//! read and how far it got through each, and one data file per kind of output the request
//! asked for that the task has records of, each under the segment of its own class — the
//! input records it could not process, and the writes a record's own condition turned down.
//! A destination the task cannot report into fails it, the
//! way an unreadable source does. `MaxWriteRequestUnits` is the throughput the operation may
//! consume while it runs and `PerformanceTier` the tier it runs in: both are read and held to
//! their own shape, and neither changes what the call answers or what it writes — this
//! emulator applies the whole source under the call that started it, so there is no rate to
//! bound and no long-running task to report progress of.
//!
//! An unknown — or not yet `ACTIVE` — table is `ResourceNotFoundException` naming the table
//! the request addressed, and a table whose resource-based policy denies the caller this
//! call is `AccessDeniedException`, both decided before the source is read. So are the two
//! facts about the TABLE that decide a bulk operation cannot be run on it at all — the
//! replication it carries and the index work still in flight on it
//! ([`crate::state::bulk_operation_unsupported`]).
//!
//! HOW THE RUN IS GRADED. What the task made of its input is graded by the LEVEL at which the
//! input defeated it: a failure of the SOURCE — a bucket it could not read, or an object whose
//! declared compression its bytes do not carry, out of which not one record was reached —
//! fails the run and is reported as its own `FailureCode`, while records the service could not
//! process inside readable objects leave it `COMPLETED_WITH_ERRORS` with the count of them
//! beside it ([`crate::state::BULK_OPERATION_FAILURE_INPUT_VALIDATION`]).
//!
//! WHERE THIS OPERATION'S CONTRACT COMES FROM. The model this crate is built from declares
//! the operation and the record it answers (`smithy_query(query="closure",
//! operation="StartBulkPutItems")`): the table, the input and output S3 configurations, the
//! write-unit ceiling, the performance tier and the client token a retry replays, and the
//! `BulkOperationDescription` the answer carries — the operation's ARN and status, the table
//! it acts on, the instants it ran between and the figures its task settled on.
//!
//! ## Reaching this service's state
//!
//! The engine is held on `self` (constructor-injected), NOT passed per request — so engine
//! access is guaranteed by the time any request runs. Reach the store through
//! [`crate::state::service_state`] and read and write it through the guard it hands back.

#[allow(unused_imports)]
use super::types::*;

smithy_macros::smithy_model!("smithy-model/com-amazonaws-dynamodb-dynamodb-20120810.json");

/// The operation's MODELED errors.
///
/// `InternalServerError` is widened in through `extra_errors`, for the reason the sibling
/// bulk-operation calls widen it in (`super::cancel_bulk_operation`): this SERVICE models the
/// shape, this operation's own `errors` list omits it
/// (`smithy_query(query="operation", operation="StartBulkPutItems")`), and a bulk put that
/// cannot reach this service's store — or the Amazon S3 store its source is staged in — has
/// failed on the server's side of the call.
#[smithy_macros::operation_error(
    "com.amazonaws.dynamodb#StartBulkPutItems",
    extra_errors = ["InternalServerError"]
)]
#[derive(Debug)]
pub enum StartBulkPutItemsErrorModeled {
    IdempotentParameterMismatchException(IdempotentParameterMismatchException),
    InternalServerError(InternalServerError),
    InvalidEndpointException(InvalidEndpointException),
    LimitExceededException(LimitExceededException),
    ResourceInUseException(ResourceInUseException),
    ResourceNotFoundException(ResourceNotFoundException),
}

/// This operation's error channel, as the generated `impl Operation` names it
/// (`crate::ops::start_bulk_put_items::StartBulkPutItemsError`).
pub type StartBulkPutItemsError = crate::scaffolded::Scaffolded<StartBulkPutItemsErrorModeled>;

/// Lets `?` and `.into()` lift a modeled failure into the error channel.
impl From<StartBulkPutItemsErrorModeled> for StartBulkPutItemsError {
    fn from(modeled: StartBulkPutItemsErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

/// The `StartBulkPutItems` operation.
///
/// Owns the shared engine (the constructor seam) and implements
/// [`smithy_server_runtime::Operation`]. Generic over the engine type `Eng`, so this crate
/// names no concrete engine type.
pub struct StartBulkPutItems<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> StartBulkPutItems<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for StartBulkPutItems<Eng>
{
    type Input = StartBulkPutItemsInput;
    type Output = StartBulkPutItemsOutput;
    type Error = StartBulkPutItemsError;

    const NAME: &'static str = "StartBulkPutItems";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::START_BULK_PUT_ITEMS_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::START_BULK_PUT_ITEMS_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        let region = crate::state::request_region(ctx.parts());
        let now = ::std::time::SystemTime::now();
        let state = crate::state::service_state(&*self.engine).ok_or_else(store_unavailable)?;
        let name = crate::state::resolve_table_name_in(&input.table_name, &region).map_err(lift)?;
        // The two S3 locations this operation reads and reports into, with the members that
        // RESOLVE settled: each bucket's owner, resolved to the requester's own account where
        // the request named none, and the source's compression, resolved to the value its
        // member defaults to ([`crate::state::resolved_input_s3_configuration`]). They are
        // resolved HERE, ahead of the token comparison and of the record, so what the task
        // reads, what two requests are compared on and what every reader reports are one.
        let source = crate::state::resolved_input_s3_configuration(&input.input_s3_configuration);
        let destination =
            crate::state::resolved_output_s3_configuration(&input.output_s3_configuration);
        let source = &source;
        // The format the source is read in, which every request states
        // (`InputS3Configuration$InputFormat` is `@required`), and the compression it is
        // read with, resolved to what that member defaults to where the request named none —
        // the same two values an import reads its own source with.
        let format = source.input_format.clone();
        let compression = source
            .input_compression_type
            .clone()
            .unwrap_or_else(|| crate::state::DEFAULT_INPUT_COMPRESSION_TYPE.to_string());
        // The DESTINATION's encryption has to be one destination: "specify this value when
        // S3SseAlgorithm is KMS. Don't specify it when the algorithm is AES256"
        // (`OutputS3Configuration$S3SseKmsKeyId`), so a request naming a key beside the
        // S3-managed algorithm asks for two encryptions at once and is REFUSED — nothing is
        // recorded and nothing is written, because resolving the contradiction either way
        // would seal the output under something other than what the caller asked for.
        if let Some(defect) = crate::state::output_encryption_defect(
            destination.s3_sse_algorithm.as_deref(),
            destination.s3_sse_kms_key_id.as_deref(),
        ) {
            return Err(lift(defect));
        }

        // WHO this request speaks for, resolved before this service's store is locked
        // ([`crate::state::authorization`]).
        let caller = crate::state::request_caller(&*self.engine, ctx);
        // What this request ASKED FOR, in the one form two requests are compared in: a
        // replayed `ClientToken` answers the operation it already started only if every
        // other member is the one that operation was started with.
        let signature = crate::state::bulk_put_request_signature(
            &name,
            source,
            &destination,
            input.max_write_request_units,
            input.performance_tier.as_deref(),
        );
        // The table this call writes into, the caller's authorization for it, the token it
        // may be replaying and this emulator's own ceiling on the catalogue — all settled
        // under the store's own guard and BEFORE the source is read, so a call refused for
        // any of them reads nothing and records nothing. The guard is released before the
        // source is read, and the token is asked again under the guard that writes.
        //
        // AUTHORIZATION COMES FIRST, ahead of the token: what a replay answers is the
        // operation that token started — its ARN, the source it read and its figures — so a
        // caller the policies in force do not let run this call must be refused before any
        // of that is reported back, exactly as the sibling import orders the two
        // (`super::import_table`).
        let declared_types: ::std::collections::BTreeMap<String, String> = {
            let mut store = state.lock();
            store.apply_due_transitions(now);
            let table = store.active_table_named(&region, &name, now).map_err(lift)?;
            authorize(&caller, table, now)?;
            // ...and whether the TABLE admits a load at all, decided before the source is
            // read so a refused call reads nothing and records nothing ([`admit`]).
            admit(table, now)?;
            // The items would be stored ENCRYPTED under the table's KMS key, so a key KMS
            // will not use leaves nothing this call could encrypt its writes with
            // ([`crate::state::check_table_key_accessible`]).
            crate::state::check_table_key_accessible(&*self.engine, table).map_err(lift)?;
            // Opening the table key of a CUSTOMER managed key is a `kms:Decrypt` this call
            // performs on that key as the caller, so a caller no authority on the key
            // reaches that operation for is answered the KMS denial and NOTHING is written
            // ([`crate::state::table_key_use_denial`]).
            if let Some(denial) = crate::state::table_key_use_denial(&*self.engine, ctx, table) {
                return Err(crate::scaffolded::Scaffolded::access_denied(denial));
            }
            // The attribute types the TABLE declares, which is what a column of a
            // record that carries no type of its own is read as.
            let declared_types = table
                .attribute_definitions
                .iter()
                .map(|definition| {
                    (
                        definition.attribute_name.clone(),
                        definition.attribute_type.clone(),
                    )
                })
                .collect();
            if let Some(started) =
                replayed(&store, &region, input.client_token.as_deref(), &signature, now)
            {
                return started;
            }
            if store.bulk_operation_count_in(&region)
                >= crate::state::MAX_BULK_OPERATIONS_PER_REGION
            {
                return Err(limit_exceeded(format!(
                    "Subscriber limit exceeded: this account already holds the maximum of {} \
                     bulk operations in {region}",
                    crate::state::MAX_BULK_OPERATIONS_PER_REGION
                )));
            }
            declared_types
        };

        // The source objects this operation reads, out of Amazon S3's own store on this
        // engine, with the CALLING PRINCIPAL's own permissions: the listing that selects the
        // objects and the read of each one are authorized exactly as those calls by that
        // principal are ([`crate::state::import_listing_denial`],
        // [`crate::state::import_read_denial`]). A bucket that store holds none of, and a
        // read the policies refuse, are a source nothing can be read from — the operation is
        // accepted and SETTLES FAILED, reporting that reason as its own failure, because what
        // could not be read is the task's own outcome rather than a fault in this request.
        let s3_source = source_of(source);
        let objects = match crate::state::read_import_source(&*self.engine, &s3_source) {
            Ok(objects) => {
                let denied =
                    crate::state::import_listing_denial(&*self.engine, &caller, &s3_source.s3_bucket)
                        .or_else(|| {
                            crate::state::import_read_denial(
                                &*self.engine,
                                &caller,
                                &s3_source.s3_bucket,
                                &objects,
                            )
                        });
                match denied {
                    Some(denial) => Err(denial),
                    None => Ok(objects),
                }
            }
            Err(crate::state::ImportSourceFault::StoreUnavailable) => {
                return Err(StartBulkPutItemsErrorModeled::InternalServerError(
                    InternalServerError {
                        message: Some("the Amazon S3 object store is unavailable".to_string()),
                    },
                )
                .into())
            }
            Err(crate::state::ImportSourceFault::NoSuchBucket) => {
                Err(crate::state::ImportFailure {
                    code: crate::state::IMPORT_FAILURE_NO_SUCH_BUCKET.to_string(),
                    message: crate::state::IMPORT_FAILURE_NO_SUCH_BUCKET_MESSAGE.to_string(),
                })
            }
            // A selection past what one call of this emulator reads is REFUSED rather than
            // accepted and settled FAILED: it is this emulator's own ceiling on the request,
            // and it is answered before the objects are held.
            Err(crate::state::ImportSourceFault::TooLarge) => {
                return Err(limit_exceeded(crate::state::import_too_large_message(
                    &s3_source.s3_bucket,
                )))
            }
        };
        // Decoding the source is CPU-bound and sized by the objects read, so it runs on a
        // BLOCKING task rather than on a runtime worker a large source would starve.
        let read = match objects {
            Ok(objects) => {
                let decoded = ::tokio::task::spawn_blocking(move || {
                    crate::state::imported_items(
                        &objects,
                        &format,
                        &compression,
                        None,
                        &declared_types,
                        // A bulk put's source carries WRITE REQUESTS, whose members are a
                        // closed set: a record carrying a top-level field outside it ends the
                        // read of its object ([`crate::state::RecordReading`]).
                        crate::state::RecordReading::BulkPut,
                    )
                })
                .await;
                match decoded {
                    Ok(Ok(read)) => Ok(read),
                    // A source past this emulator's own ceilings is refused BEFORE anything
                    // is written, with the modelled limit error.
                    Ok(Err(crate::state::ImportTooLarge)) => {
                        return Err(limit_exceeded(crate::state::import_too_large_message(
                            &s3_source.s3_bucket,
                        )))
                    }
                    Err(error) => {
                        return Err(StartBulkPutItemsErrorModeled::InternalServerError(
                            InternalServerError {
                                message: Some(format!(
                                    "the bulk operation could not read its source: {error}"
                                )),
                            },
                        )
                        .into())
                    }
                }
            }
            Err(failure) => Err(failure),
        };

        let mut store = state.lock();
        store.apply_due_transitions(now);
        // The table and the caller's authorization for it are settled again under the guard
        // that writes, and again AHEAD of the token: the guard was released while the source
        // was read, so a table that has gone — or a policy that has changed — decides this
        // call rather than whatever stood when it started.
        let table = store.active_table_named(&region, &name, now).map_err(lift)?;
        authorize(&caller, table, now)?;
        // The table's own admission of the load is settled again here for the same reason:
        // the guard was released while the source was read, so a table that has gained a
        // replica — or started an index change — in the meantime decides this call.
        admit(table, now)?;
        // The table's own id, which a reader reports beside its name as the one entry of the
        // operation's `TableDetails`: read from the table the writes land in, so the identity
        // reported cannot drift from the one that table reports for itself.
        let table_id = table.id.clone();
        // Asked again under the same guard: a concurrent replay must answer the operation
        // the token already started rather than record a second one.
        if let Some(started) =
            replayed(&store, &region, input.client_token.as_deref(), &signature, now)
        {
            return started;
        }
        let mut counts = Counts::default();
        // The input records the task read and could not apply, with the reason each was
        // dropped: what the operation REPORTS into its output location
        // ([`crate::state::bulk_operation_output_objects`]).
        let mut dropped: Vec<crate::state::ImportItemError> = Vec::new();
        // The input records it SKIPPED because the condition each stated was not met: what it
        // reports under the other kind of output ([`crate::state::ConditionCheckFailure`]).
        let mut skipped: Vec<crate::state::ConditionCheckFailure> = Vec::new();
        // The input objects the task read, with how far it got through each: the coverage the
        // operation REPORTS in its manifest
        // ([`crate::state::bulk_operation_output_objects`]).
        let mut sources: Vec<crate::state::ImportedSource> = Vec::new();
        // Why the task could not read its source at all, where it could not: what a FAILED
        // operation reports as its own failure — the bucket it could not reach, or an input
        // OBJECT it could not decode a single record out of.
        let mut failure = None;
        match read {
            Ok(read) => {
                counts.read_its_source = true;
                // A failure at an input OBJECT's level is the RUN's and not one record's: no
                // record of that object was ever reached, so what the task read was not the
                // source it was given ([`crate::state::ImportedData::object_failure`]). The
                // row reported for it is still one of the per-record output's, located by the
                // object rather than by a record inside it.
                if let Some(reason) = read.object_failure.clone() {
                    failure = Some(crate::state::ImportFailure {
                        code: crate::state::BULK_OPERATION_FAILURE_INPUT_VALIDATION.to_string(),
                        message: reason,
                    });
                }
                counts.processed = read.processed_item_count;
                counts.failed = read.error_count;
                counts.input_bytes = read.processed_size_bytes;
                // Each decoded record is APPLIED to the table it addresses, in the order it
                // was read and against the table as the records before it left it: a record
                // the table cannot hold is counted among the failures, and one whose
                // condition the item its key holds does not satisfy is SKIPPED — it writes
                // nothing and is reported under the operation's condition-check output
                // ([`crate::state::ComAmazonawsDynamodbDynamodb20120810State::apply_bulk_put_records`]).
                let applied = store
                    .apply_bulk_put_records(&region, &name, now, read.items)
                    .map_err(lift)?;
                counts.failed = counts.failed.saturating_add(applied.failed_item_count);
                counts.written = applied.written_item_count;
                counts.stored_bytes = applied.stored_bytes;
                counts.global_index_bytes = applied.global_index_bytes;
                counts.local_index_bytes = applied.local_index_bytes;
                dropped.extend(read.errors);
                dropped.extend(applied.errors);
                skipped = applied.condition_check_failures;
                sources = read.sources;
            }
            Err(reason) => failure = Some(reason),
        }
        // The changes this call made reach the table's stream before the response does, so a
        // consumer that reads the stream after seeing this answer sees them.
        crate::state::publish_item_changes(&*self.engine, &mut store, now);

        let operation = crate::state::BulkOperation {
            arn: crate::state::new_bulk_operation_arn(&region, now),
            region: region.clone(),
            table_name: name.clone(),
            table_id,
            client_token: input.client_token.clone(),
            input_s3_configuration: source.clone(),
            output_s3_configuration: destination.clone(),
            max_write_request_units: input.max_write_request_units,
            performance_tier: input.performance_tier.clone(),
            started_at: crate::state::at_timestamp_precision(now),
            ended_at: now + crate::state::STATUS_TRANSITION,
            // Nothing has asked for this operation to stop: a cancel is what sets it
            // ([`crate::state::BulkOperation::cancel`]).
            cancelled_at: None,
            // What the task SETTLES INTO, decided by the LEVEL at which its input defeated
            // it: a failure of the SOURCE — a bucket it could not read, or an object it could
            // not decode a record out of — is the run's own and fails it, with the reason
            // recorded beside it as its `FailureCode`; otherwise the status is decided by the
            // records it could not PARSE OR VALIDATE and by nothing else — "the bulk operation
            // finished without parsing or validation errors. Condition-check failures do not
            // cause the operation to complete with errors" (`BulkOperationStatus`, COMPLETED),
            // against "the bulk operation finished, but DynamoDB couldn't process at least one
            // input item because of a parsing or validation error" (the same enum,
            // COMPLETED_WITH_ERRORS). So a run every record of which was read and either
            // written or skipped for its own condition completes, and the count beside it is
            // the one that figure reports.
            status: match (failure.is_some(), counts.failed) {
                (true, _) => crate::state::BULK_OPERATION_STATUS_FAILED.to_string(),
                (false, 0) => crate::state::BULK_OPERATION_STATUS_COMPLETED.to_string(),
                (false, _) => {
                    crate::state::BULK_OPERATION_STATUS_COMPLETED_WITH_ERRORS.to_string()
                }
            },
            processed_item_count: counts.processed,
            written_item_count: counts.written,
            failed_item_count: counts.failed,
            processed_input_bytes: counts.input_bytes,
            bulk_put_bytes: counts.stored_bytes,
            global_index_bytes: counts.global_index_bytes.clone(),
            local_index_bytes: counts.local_index_bytes.clone(),
            failure,
        };
        audited(Self::NAME, ctx, &operation, &s3_source.s3_bucket);
        let answer = started_output(&operation, now);
        // The record this call is about to insert, copied out so the OUTPUT objects below are
        // rendered and written with NO store guard held.
        let settled = operation.clone();
        store.insert_bulk_operation(operation);
        drop(store);

        // WHAT THE TASK REPORTS. "The name of the Amazon S3 bucket where DynamoDB writes
        // output records" (`OutputS3Configuration$S3Bucket`): a task that RAN materializes its
        // output objects into that location through Amazon S3's own store on this engine, so
        // what a client lists and reads under the operation's output prefix is what this task
        // wrote ([`crate::state::write_bulk_operation_output`]). A task whose source could not
        // be read at all read no record and reports none, leaving that prefix empty — it has
        // its failure to report instead. The write is the CALLER's, made with the permissions
        // of the principal that asked for the operation.
        if counts.read_its_source {
            let refused = crate::state::write_bulk_operation_output(
                &*self.engine,
                &caller,
                &settled,
                &sources,
                &dropped,
                &skipped,
            );
            if let Some(refused) = refused {
                // The output IS the task's work, so a destination it could not report into is
                // the task failing — recorded on the record this call inserted, read back
                // under a new guard, which is where every reader of the operation then reports
                // it from.
                let mut store = state.lock();
                if let Some(recorded) = store.bulk_operation_in_mut(&region, &settled.arn) {
                    recorded.status = crate::state::BULK_OPERATION_STATUS_FAILED.to_string();
                    recorded.failure = Some(refused);
                }
            }
        }
        Ok(answer)
    }
}

/// What one bulk operation's task counted.
#[derive(Debug, Default)]
struct Counts {
    /// Whether the source was read at all, which is what decides whether the task has output
    /// to report. The terminal status is decided by the run's own failure beside it, which an
    /// input object nothing could be read out of also sets.
    read_its_source: bool,
    /// Every record the task read, the ones it could not decode and the ones it skipped for
    /// their own condition included: "this count includes successful writes, parsing or
    /// validation failures, and condition-check failures"
    /// (`BulkOperationDescription$ProcessedItemCount`).
    processed: i64,
    /// The items that landed in the table.
    written: i64,
    /// The records the task read and could not PARSE OR VALIDATE: "condition-check failures
    /// do not increase this count" (`$FailedItemCount`), so a record skipped for its own
    /// condition is counted by neither this figure nor the status it decides.
    failed: i64,
    /// The bytes of the source objects the task read.
    input_bytes: i64,
    /// The item bytes the writes it made added to the table.
    stored_bytes: i64,
    /// What those writes added to each global secondary index the operation affected, and to
    /// each local one ([`crate::state::AppliedBulkPut::global_index_bytes`]).
    global_index_bytes: ::std::collections::BTreeMap<String, i64>,
    /// The same, per local secondary index.
    local_index_bytes: ::std::collections::BTreeMap<String, i64>,
}

/// The `S3BucketSource` an `InputS3Configuration` names, so the source is read and
/// authorized through the one reader this service reads a staged source with.
fn source_of(configuration: &InputS3Configuration) -> S3BucketSource {
    S3BucketSource {
        s3_bucket: configuration.s3_bucket.clone(),
        s3_key_prefix: configuration.s3_key_prefix.clone(),
        s3_bucket_owner: configuration.s3_bucket_owner.clone(),
    }
}

/// What a call replaying `client_token` answers: the operation that token already started,
/// as it stands at `now`, for a call that asks for exactly what that operation was started
/// with — and the conflict for one that changed any other member, because a token stands
/// for the operation it started rather than for whatever a later call asks under it.
/// `None` where the request carries no token, or where the token stands for no operation of
/// this region, which is a call that starts work of its own.
fn replayed(
    store: &crate::state::ComAmazonawsDynamodbDynamodb20120810State,
    region: &str,
    client_token: Option<&str>,
    signature: &str,
    now: ::std::time::SystemTime,
) -> Option<Result<StartBulkPutItemsOutput, StartBulkPutItemsError>> {
    let started = store.bulk_operation_for_client_token(region, client_token?, now)?;
    if started.request_signature() != signature {
        return Some(Err(conflict()));
    }
    Some(Ok(started_output(started, now)))
}

/// The modelled refusal of a `ClientToken` that already stands for a DIFFERENT request:
/// "DynamoDB rejected the request because you retried a request with a different payload
/// but with an idempotent token that was already used"
/// (`IdempotentParameterMismatchException`), stated in the fixed sentence the
/// bulk-operation surface states for that refusal
/// ([`crate::state::BULK_OPERATION_IDEMPOTENT_PARAMETER_MISMATCH_MESSAGE`]) — naming
/// neither the token nor the member that changed.
fn conflict() -> StartBulkPutItemsError {
    StartBulkPutItemsErrorModeled::IdempotentParameterMismatchException(
        IdempotentParameterMismatchException {
            message: Some(
                crate::state::BULK_OPERATION_IDEMPOTENT_PARAMETER_MISMATCH_MESSAGE.to_string(),
            ),
        },
    )
    .into()
}

/// What a call that started — or replayed — `operation` answers: that operation's own
/// description, as it stands at `now`.
fn started_output(
    operation: &crate::state::BulkOperation,
    now: ::std::time::SystemTime,
) -> StartBulkPutItemsOutput {
    StartBulkPutItemsOutput {
        bulk_operation_description: operation.describe(now),
    }
}

/// Whether the policies in force let this caller run a bulk put against `table`.
///
/// The decision is the table's: a bulk put writes that table's items, so it is decided
/// against the table's own resource-based policy and the caller's identity documents, over
/// the whole table rather than over any one partition — the items this operation will write
/// are not known until its source has been read.
fn authorize(
    caller: &crate::state::authorization::Caller,
    table: &crate::state::Table,
    now: ::std::time::SystemTime,
) -> Result<(), StartBulkPutItemsError> {
    match crate::state::authorization::denial(caller, table, ACTION, now) {
        Some(denial) => Err(crate::scaffolded::Scaffolded::access_denied(denial)),
        None => Ok(()),
    }
}

/// Whether the TABLE itself admits this load, decided before the source is read and before an
/// operation is recorded ([`crate::state::bulk_operation_unsupported`] states both rules): a
/// table bulk operations are not supported on is refused the validation that says so, and one
/// whose index set is still being changed the in-use class for a resource a change is already
/// running on. Either way nothing is read and nothing is recorded, so no operation is listed
/// for the call.
fn admit(
    table: &crate::state::Table,
    now: ::std::time::SystemTime,
) -> Result<(), StartBulkPutItemsError> {
    match crate::state::bulk_operation_unsupported(table, now) {
        Some(crate::state::BulkOperationUnsupported::GlobalTableReplica(message)) => {
            Err(crate::scaffolded::Scaffolded::validation(message))
        }
        Some(crate::state::BulkOperationUnsupported::IndexOperationInFlight(message)) => Err(
            StartBulkPutItemsErrorModeled::ResourceInUseException(ResourceInUseException {
                message: Some(message),
            })
            .into(),
        ),
        None => Ok(()),
    }
}

/// The IAM action this operation performs, which a refusal names.
///
/// The action is the one AWS authorizes a bulk put under — `dynamodb:BulkPutItems`, the name
/// of the WORK rather than of the API that starts it — so the policy an operator writes from
/// the refusal is the policy that grants the call, and a statement the table's own
/// resource-based policy carries about that action decides it.
const ACTION: &str = "dynamodb:BulkPutItems";

/// The modelled limit error for a bulk put past one of the quotas it is held to.
fn limit_exceeded(message: String) -> StartBulkPutItemsError {
    StartBulkPutItemsErrorModeled::LimitExceededException(LimitExceededException {
        message: Some(message),
    })
    .into()
}

/// The audit record for a state-changing call: who asked, what was started and how its task
/// ended up. Never a credential — only the access key id the caller presented.
/// Request-sourced strings are rendered with `Debug`, so a control character in one cannot
/// shape the record.
fn audited(
    operation: &str,
    ctx: &smithy_server_runtime::OperationContext<'_>,
    started: &crate::state::BulkOperation,
    source_bucket: &str,
) {
    ::tracing::info!(
        operation,
        akid = %::emulator_server::extract_akid(&ctx.parts().headers),
        table_name = ?started.table_name,
        bulk_operation_arn = %started.arn,
        source_bucket = ?source_bucket,
        processed = started.processed_item_count,
        written = started.written_item_count,
        failed = started.failed_item_count,
        outcome = ?started.status,
        "bulk put items started"
    );
}

/// The modelled server error for a request that cannot reach this service's store.
fn store_unavailable() -> StartBulkPutItemsError {
    StartBulkPutItemsErrorModeled::InternalServerError(InternalServerError {
        message: Some("the DynamoDB table store is unavailable".to_string()),
    })
    .into()
}

/// Lift a store refusal into this operation's error channel.
fn lift(error: crate::state::RequestError) -> StartBulkPutItemsError {
    match error {
        crate::state::RequestError::NotFound(message) => {
            StartBulkPutItemsErrorModeled::ResourceNotFoundException(ResourceNotFoundException {
                message: Some(message),
            })
            .into()
        }
        crate::state::RequestError::Validation(message) => {
            crate::scaffolded::Scaffolded::validation(message)
        }
    }
}
