// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving of the record envelope's ATTRIBUTE members,
//! kept because `automod` declares one module per `.rs` file under `tests/all/` and this
//! target refuses a file it cannot declare.
//!
//! What it held: the shape of one message attribute inside the Amazon SQS record envelope a
//! FILTERED pipe delivers — its `dataType` and the value member its type names, with no member
//! for a value it does not carry — over the attribute forms a send can take, with the filter's
//! own differential asserted around it.
//!
//! Who holds that rule now: the crate that OWNS the pipe,
//! `services/service-com-amazonaws-pipes-pipes/tests/all/pipe_filtered_batch_envelope.rs`, which
//! mounts Pipes, Amazon SQS and IAM on the SAME engine and drives every call through
//! `MultiServiceRouter::dispatch` — the services this suite needed and the path it took — and
//! spans what one polled batch's envelopes report: how many message attributes each admitted
//! record carries (none, one, two), the declared TYPE of an attribute and so the value member it
//! travels and is reported under (text under `stringValue`, bytes under `binaryValue`, with the
//! other member absent), and whether the queue published an attribute digest for the record at
//! all. The row carrying a `Binary` attribute beside a text one was added to that table in the
//! same change that retired this file, so the filtered-and-binary combination keeps its pin; the
//! digests an unfiltered delivery reports are `.../tests/all/pipe_record_envelope.rs`, and which
//! records a pattern admits `.../tests/all/pipe_filter_body_format.rs`. So nothing this file
//! asserted is unasserted now.
//!
//! Why the file is empty rather than absent: this crate's one integration-test target links
//! every service crate and every router suite, and its compiled code had reached the link reach
//! the x86-64 release links under, which the merge gate measures — a binary that does not link
//! blocks every release. A suite that needs only services the OWNING crate's own test set
//! mounts is where that reach is bought most cheaply, because the rule keeps its pin and only
//! the second driving of it goes. It is to be removed by any change that can delete a path.
