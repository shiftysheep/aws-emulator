// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty: it now lives in the crate that owns what it tests.
//!
//! What it held: a RUNNING EventBridge Pipe whose source is an Amazon Kinesis data stream
//! discarding every record its `MaximumRecordAgeInSeconds` puts past its cap — documented
//! "Discard records older than the specified age. The default value is -1, which sets the
//! maximum age to infinite" — while a pipe configuring no cap delivers a record however old it
//! is and a cap no record is past discards nothing, over a table of caps (none, the longest the
//! member admits, the shortest the service accepts) and record ages.
//!
//! Where that rule is read now, row for row, including the aged record whose arrival instant is
//! set back in the Kinesis store rather than waited for:
//! `services/service-com-amazonaws-pipes-pipes/tests/all/pipe_kinesis_stream_source.rs`
//! (`a_kinesis_sourced_pipe_discards_the_records_its_maximum_age_puts_past_its_cap`), beside
//! that crate's own table of what a Kinesis-sourced pipe delivers.
//!
//! Nothing is given up: the three services the rows mount — EventBridge Pipes, Kinesis Data
//! Streams and Amazon SQS — are each already linked by that crate's own integration-test
//! target, and every call still goes through `MultiServiceRouter::dispatch`, the one path a
//! socket-served request takes.
//!
//! Why the file is empty rather than absent: `automod` declares one module per `.rs` file under
//! `tests/all/`, so this target refuses a file it cannot declare. It is to be removed by any
//! change that can delete a path.
//!
//! Why it moved at all: this crate's one integration-test target links every service crate and
//! every router suite, and its compiled code has to stay inside the link budget the x86-64
//! release links under — a suite every service of which the owning crate already links is reach
//! that target buys nothing with.
