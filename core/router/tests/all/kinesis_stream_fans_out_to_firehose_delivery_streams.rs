// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: it now lives in the crate that owns the fan-out it
//! drove.
//!
//! It read that one Kinesis data stream feeding SEVERAL Firehose delivery streams lands the
//! whole record set in each one's own Amazon S3 destination — every consumer reading the shared
//! source for itself, neither limited by how far another has read nor duplicating a record —
//! over the rows that span how many streams are attached, whether they share a bucket or a
//! delivery role, which destination member carries the location, how many shards the source
//! spreads the records over and how the producer publishes them.
//!
//! Kinesis Data Streams, Amazon S3 and IAM are all dependencies of the Firehose service crate
//! (the one source register, the one object store and the one IAM store in this emulator are
//! those services'), so that crate's own test target can mount the four services the flow spans
//! on one engine: the suite moved there, as
//! `services/service-com-amazonaws-firehose-firehose-20150804/tests/all/kinesis_source_fan_out_under_delivery_roles.rs`,
//! with every row and every assertion it had, beside the `kinesis_source_fan_out` suite that
//! drives the same rule with no IAM mounted.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the link budget the merge gate
//! measures: a binary that does not link blocks every release. `automod` declares it as an
//! empty module, which runs no test; the next change able to delete a file should delete it.
