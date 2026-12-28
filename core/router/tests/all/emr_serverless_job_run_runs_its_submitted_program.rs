// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: it needed only services the OWNING crate's own test
//! router already mounts, so it now lives in that crate.
//!
//! What it held — that an EMR Serverless job run RUNS the program its `sparkSubmit` driver
//! named, that a program which exits cleanly reaches `SUCCESS` with the objects it wrote
//! readable afterwards while one that raises or exits non-zero reaches the modelled failure
//! state carrying its OWN error, and that a terminated run reports the span it executed, the
//! time it spent `QUEUED` and the two utilisation structures under the documented one-minute
//! minimum — needs EMR Serverless and Amazon S3 and nothing else. It moved unchanged,
//! assertion for assertion, into
//! `services/service-com-amazonaws-emrserverless-awstoledowebservice/tests/all/job_run_runs_its_submitted_program.rs`,
//! where both services are mounted on one router over one shared engine by that crate's own
//! `application_lifecycle::emulator`, exactly as `core/router/src/lib.rs` mounts them — so
//! nothing it asserted is unasserted now.
//!
//! It is moved rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget.
//!
//! What is left is this file, and only because the tool set that wrote it can write a file but
//! not remove one. `automod` declares it as an empty module, which runs no test; the next
//! change to touch this directory should delete it.
