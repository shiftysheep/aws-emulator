// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty: it needed only services the OWNING crate's own test
//! target reaches, so it now lives in that crate — this crate's one integration-test target
//! links every service crate, and its compiled code has to stay inside the link budget the
//! x86-64 release is measured against.
//!
//! What it held, and where it is read now: both rules it drove — that a request naming a
//! SECONDARY INDEX is authorized against that index's own ARN while one naming none is
//! authorized against the table's, and that a PartiQL statement publishes
//! `dynamodb:FullTableScan` so a clause over that key selects exactly the statements whose
//! plan reads every entry of their source — are read, over the same rows and the same
//! principal, in
//! `services/service-com-amazonaws-dynamodb-dynamodb-20120810/tests/all/index_scoped_reads_authorization.rs`.
//!
//! The three services the rules span are all reachable there: STS is a dependency of that
//! service and IAM a dev-dependency of it, so its own test target mounts the same IAM, STS
//! and DynamoDB on one engine and drives the same requests over the same
//! `MultiServiceRouter` — which is the arrangement
//! `services/service-com-amazonaws-dynamodb-dynamodb-20120810/tests/all/data_plane_authorization.rs`
//! already states for the identity half of the same decision.
