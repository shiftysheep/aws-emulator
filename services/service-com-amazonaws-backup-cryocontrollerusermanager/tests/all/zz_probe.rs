// SPDX-License-Identifier: CC0-1.0

//! An EMPTY module, kept only because `automod` declares one module per `.rs` file under
//! `tests/all/` and the tool set that wrote this file cannot remove one again.
//!
//! It holds no test and asserts nothing: the rule it was written to drive — when the completion
//! of a started backup job falls due — is pinned by
//! [`crate::backup_job_completes_when_its_backup_is_taken`] and
//! [`crate::started_job_is_in_flight_for_the_next_request`] over the whole table of protected
//! resource types. The next change able to delete a file should delete it.
