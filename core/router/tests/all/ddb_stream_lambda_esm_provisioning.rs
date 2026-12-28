// SPDX-License-Identifier: CC0-1.0

//! A MOVED suite, intentionally empty.
//!
//! What it held — a stream-enabled `CreateTable` being describable from the instant the create
//! returned, reaching `ACTIVE`, serving its data plane, and the `LatestStreamArn` it reports
//! being a stream DynamoDB Streams resolves and Lambda accepts as a mapping's
//! `EventSourceArn`, over every `StreamViewType` the model declares crossed with both billing
//! modes and both key schemas — is pinned in the crate that consumes the hand-off, at
//! `services/service-com-amazonaws-lambda-awsgirapiservice/tests/all/ddb_stream_enabled_table_mapping_provisioning.rs`,
//! which mounts the same four services on one engine and drives them over the same router, row
//! for row and assertion for assertion. Nothing it asserted is unasserted now.
//!
//! It is moved rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget the
//! merge gate measures: a suite whose services are ALL reachable from one crate's own test
//! target — DynamoDB, DynamoDB Streams and SQS are dependencies of the Lambda service — spends
//! none of that budget there, and that crate already carries this rule's neighbours
//! (`dynamodb_stream_event_source_*`).
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test; the
//! next change to touch this directory should delete it.
