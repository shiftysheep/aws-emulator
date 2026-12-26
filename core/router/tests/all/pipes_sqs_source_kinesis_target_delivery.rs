// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty: it now lives in the crate that owns what it tests.
//!
//! What it held: a RUNNING EventBridge Pipe whose source is an Amazon SQS queue and whose
//! target is an Amazon Kinesis data stream putting each event its target stage was handed on
//! that stream as one record — the payload the stage was handed, under the `PartitionKey` its
//! `PipeTargetKinesisStreamParameters` configure, the value as configured or the value that
//! record resolves a JSON path to — with the source message then leaving the queue, over a
//! table of literal and path keys, a rendered `InputTemplate` and several batch sizes.
//!
//! Where that rule is read now, row for row:
//! `services/service-com-amazonaws-pipes-pipes/tests/all/pipe_kinesis_stream_source.rs`
//! (`an_sqs_sourced_pipe_puts_each_message_on_its_kinesis_target_under_its_partition_key`),
//! beside that crate's own tables for the mirror topology, a stream as the SOURCE.
//!
//! Nothing is given up: the three services the rows mount — EventBridge Pipes, Amazon SQS and
//! Kinesis Data Streams — are each already linked by that crate's own integration-test target,
//! every call still goes through `MultiServiceRouter::dispatch`, the one path a socket-served
//! request takes, and the records are still read back off the target stream with
//! `GetShardIterator`/`GetRecords` while the source is read with `GetQueueAttributes`.
//!
//! Why the file is empty rather than absent: `automod` declares one module per `.rs` file under
//! `tests/all/`, so this target refuses a file it cannot declare. It is to be removed by any
//! change that can delete a path.
//!
//! Why it moved at all: this crate's one integration-test target links every service crate and
//! every router suite, and its compiled code has to stay inside the link budget the x86-64
//! release links under — a suite every service of which the owning crate already links is reach
//! that target buys nothing with.
