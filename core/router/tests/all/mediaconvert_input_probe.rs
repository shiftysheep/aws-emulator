// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a suite that MOVED, assertion for assertion, into the crate
//! that owns the jobs it drove.
//!
//! What it held — a failed MediaConvert job classified from the input probe it actually
//! performed: `Job.ErrorCode` 1404 with an `ErrorMessage` naming the input URI for a
//! `Settings.Inputs[].FileInput` location S3 could not open, and no such code for a job whose
//! inputs were all readable or not probeable — needs MediaConvert and Amazon S3 and nothing
//! else. That crate's own test target already lists Amazon S3 among its dev-dependencies, so
//! the suite moved into
//! `services/service-com-amazonaws-mediaconvert-mediaconvert/tests/all/input_probe_classifies_a_failed_job.rs`,
//! row for row, with the whole-router assembly replaced by the two services it reads across —
//! so nothing this file asserted is unasserted now.
//!
//! Why the file is empty rather than absent: this crate's one integration-test target links
//! every service crate of the workspace and every suite of this directory, and the x86-64
//! release refuses to link a binary whose code reaches further than the limit the merge gate
//! measures — a binary that does not link blocks every release. A suite that needs two services
//! belongs in a crate that links them. The fixer tool set that wrote this can write a file but
//! not remove one; `automod` declares it as an empty module, which runs no test, and the next
//! change able to delete a path should delete it.
