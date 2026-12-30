// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a driving of ONE rule, whose rows the OWNING crate now carries
//! over a wider table.
//!
//! What it held: an `UpdateStack` that states a deployed Firehose stream's Amazon S3 destination
//! differently — the stack completing, the stream keeping its identity, Firehose reporting the
//! declared configuration under a new `VersionId`, and the records that follow landing where the
//! new declaration says while the superseded prefix keeps what it held. Its rows differed along
//! the member the destination is declared under, how many members the revision moves (the prefix
//! alone, the prefix and the error-output prefix together) and where the records come from (the
//! template's own Kinesis data stream, a client's `PutRecord` on a `DirectPut` stream) — all in
//! ONE Region.
//!
//! `service-com-amazonaws-cloudformation-cloudformation`'s
//! `tests/all/firehose_prefix_update_in_the_stacks_region.rs` drives that same rule, on the same
//! five services mounted on one engine, over a SUPERSET of those rows: each of those axes, and the
//! REGION the caller addresses beside them — which is the axis the deployment this family was
//! filed for turns on, since a provider that signs for one Region while addressing another is
//! refused by the object store for its authorization header and fails the whole estate. So nothing
//! this suite asserted is unasserted now, and its sibling
//! `cloudformation_firehose_destination_retuning` still pins what a revision of the destination's
//! OTHER members does.
//!
//! It is retired rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget the
//! merge gate measures: a binary that does not link blocks every release, and a driving of a rule
//! the owning crate pins over a wider table is the first thing to go.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a file
//! but not remove one. `automod` declares it as an empty module, which runs no test; the next
//! change able to delete a file should delete it.
