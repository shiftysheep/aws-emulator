// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a cross-service driving of ONE rule, whose rows the OWNING crate
//! tables.
//!
//! What it held: the CloudFormation-declared Kinesis-sourced estate of its name, driven with a
//! record that only LOOKS packed — a record that merely begins with the four bytes a producer's
//! aggregation framing starts with is the producer's own bytes, so it is delivered exactly as the
//! source held it, frame-looking head and all, and a stream whose role may not read the records of
//! its source delivers neither, whatever its records look like.
//!
//! Both halves are tabled where the framing can be written and the digest it ends with computed:
//! `service-com-amazonaws-firehose-firehose-20150804`'s
//! `tests/all/kpl_aggregated_source_records.rs` spans the forms of published record — packed
//! frames, a plain record, a frame whose digest is over other bytes, and a record carrying nothing
//! but the magic prefix at its head — and asserts over the wire that the magic prefix reaches the
//! destination exactly as often as the delivered payloads themselves carry it; the same crate's
//! `kinesis_source_read_refusal.rs` and
//! `service-com-amazonaws-cloudformation-cloudformation`'s
//! `tests/all/firehose_kinesis_sourced_estate_delivers.rs` pin that a stream whose source role may
//! not make the read delivers nothing and reports it. So nothing this suite asserted is unasserted
//! now, and the estate it borrowed stands beside it, still driven by
//! `cfn_firehose_declared_source_grant_decides_the_retrieval` and
//! `cfn_firehose_pipeline_without_declared_names`.
//!
//! It is retired rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget the
//! merge gate measures: a binary that does not link blocks every release, and a driving of a rule
//! an owning crate tables is the first thing to go.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a file
//! but not remove one. `automod` declares it as an empty module, which runs no test; the next
//! change able to delete a file should delete it.
