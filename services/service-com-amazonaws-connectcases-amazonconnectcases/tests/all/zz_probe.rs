// SPDX-License-Identifier: CC0-1.0

//! Intentionally empty, and kept only because it cannot be removed from here.
//!
//! This file was a scratch suite, used while fixing this crate's refusal wording to read what
//! the emulator answered for each candidate request before any assertion was written. The
//! cases it was used for now live in `related_item_content_refusals.rs`,
//! `case_rule_reference_refusals.rs` and `uri_list_element_clauses.rs`, which assert the rules
//! over tables rather than printing one run's answers.
//!
//! It holds no test and `automod` compiles it as an empty module. The tooling the fix was
//! made with can write a file but cannot delete one, and `git` restores a tracked file rather
//! than removing it, so the file outlived its use; delete it with the next change that touches
//! this directory.
