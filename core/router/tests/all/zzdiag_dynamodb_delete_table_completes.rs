// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty, the way the `zz_diag_*` husks beside it are.
//!
//! It drove two lifecycle polls — a deleted table and the backup a restore reads — against the
//! emulator a customer STARTS, to see that a client sending its next probe straight away
//! observes the terminal state.
//!
//! The RULE is the owning crate's own and needs no second service, so it is read where it
//! belongs, over a TABLE of shapes rather than over the one table this file created:
//! `services/service-com-amazonaws-dynamodb-dynamodb-20120810/tests/all/\
//! polled_transitions_settle_for_the_reader.rs` reads both halves of it —
//! `the_first_poll_after_an_accepted_delete_reports_the_table_gone` and
//! `the_first_poll_after_a_created_backup_reports_it_available_and_restorable` — and that
//! crate's `tests/all/transitional_status_span.rs` reads the span the transition is owed over.
//!
//! The axis this file alone added was the started process; what the served front door answers
//! over TLS with SigV4-signed calls is read by [`super::boot_serve`] and by the
//! `*_on_a_started_emulator` suites that share [`super::cfn_deployed_pipeline_on_a_started_emulator`].
//!
//! Why it is empty: this crate's one integration-test target links every service crate of the
//! workspace, and its compiled code has to stay inside the link budget the x86-64 release is
//! measured against — a binary that does not link blocks every release. A diagnostic that
//! re-drives a rule the owning crate already pins is where that reach is bought most cheaply.
//! The file stays because `automod` declares one module per `.rs` file under `tests/all/`; the
//! next change able to remove a path should delete it.
