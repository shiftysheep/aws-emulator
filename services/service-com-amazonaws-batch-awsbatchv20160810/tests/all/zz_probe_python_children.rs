// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a probe, kept because `automod` declares one module per `.rs`
//! file under `tests/all/`.
//!
//! It drove a twenty-four child array job whose children's containers run a PYTHON program and
//! reported how long the array took to settle, how many of its children ran at once and what each
//! one's reported run window was, rather than asserting any of it. The rule it probed — the
//! children a compute environment's published maximum admits run TOGETHER, each for the span one
//! container's work takes, whichever language their program is written in — is asserted by
//! [`crate::array_children_run_their_python_programs_together`], and the ceiling behind it by the
//! Amazon ECS suite `containers_started_together_run_together`. It asserts nothing, on purpose.
