// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: it now lives in the crate that owns the delivery it
//! drove.
//!
//! It read what a Firehose delivery does when the DESTINATION BUCKET's own policy is in force
//! on the write: an explicit `Deny` from either the delivery role's identity policies or the
//! bucket's policy withholds the object and is reported as an `S3.AccessDenied` event through
//! the destination's `CloudWatchLoggingOptions`, an `Allow` from either side delivers it, and a
//! write neither states anything about falls to the implicit deny — over the rows that span
//! which side states the permission, which effect it carries and what it is about.
//!
//! Amazon S3, IAM and CloudWatch Logs are all dependencies of the Firehose service crate (the
//! one object store, the one IAM store and the one log register in this emulator are those
//! services'), so that crate's own test target can mount the four services the flow spans on
//! one engine: the suite moved there, as
//! `services/service-com-amazonaws-firehose-firehose-20150804/tests/all/delivery_honours_the_destination_bucket_policy.rs`,
//! with every row and every assertion it had.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the link budget the merge gate
//! measures: a binary that does not link blocks every release. `automod` declares it as an
//! empty module, which runs no test; the next change able to delete a file should delete it.
