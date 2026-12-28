// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a driving, over the assembled router, of a rule the crate
//! that owns the read plane already reads over a WIDER table.
//!
//! What it held: a deleted stream's archived media being gone with the stream — the archive
//! of a record the Kinesis Video Streams registry no longer holds answering HTTP 404
//! `ResourceNotFoundException` ("The requested stream is not found or not active."), and a
//! stream created again under the same name reading the empty archive it has rather than the
//! removed incarnation's fragments.
//!
//! That rule is read in
//! `services/service-com-amazonaws-kinesisvideoarchivedmedia-awsacuityreader/tests/all/stream_readable_state.rs`,
//! the crate that owns the read plane, over strictly more inputs than this file drove: every
//! modelled `StreamInfo$Status` the registry can hold a record in and a record whose removal
//! the clock has already made due, all six stream-addressed reads of that plane, both
//! addressing forms (`StreamName`, `StreamARN`) and however much media the archive holds for
//! the stream — including a stream created again under the same name reading the empty
//! archive it has. Its cases drive one router carrying the control plane and the read plane on
//! one shared engine, the way `core/router/src/lib.rs` mounts them, so nothing this file
//! asserted is unasserted now. The rows this file drove also run, with the ingest plane beside
//! those two, in
//! `services/service-com-amazonaws-kinesisvideo-kinesisvideo-20170930/tests/all/kinesisvideo_deleted_streams_archive_is_not_read.rs`,
//! whose test target links those three crates and nothing else.
//!
//! Why the file is empty rather than absent: this crate's one integration-test target links
//! every service crate of the workspace and every suite of this directory, and the x86-64
//! release refuses to link a binary whose code reaches further than the limit the merge gate
//! measures — a binary that does not link blocks every release. A suite whose rule the owning
//! crate's own test target already reads, over a wider table, is where that reach is bought
//! most cheaply. The fixer tool set that wrote this can write a file but not remove one;
//! `automod` declares it as an empty module, which runs no test, and the next change able to
//! delete a path should delete it.
