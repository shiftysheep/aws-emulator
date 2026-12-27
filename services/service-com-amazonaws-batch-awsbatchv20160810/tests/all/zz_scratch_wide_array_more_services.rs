// SPDX-License-Identifier: CC0-1.0

//! An EMPTY module — the husk of a measurement, kept because `automod` declares one module per
//! `.rs` file under `tests/all/` and this target refuses a file it cannot declare.
//!
//! It drove the wide-array fan-out of
//! [`crate::wide_array_fans_out_to_what_its_children_reserve`] with more of the assembled
//! emulator's services mounted beside it — EventBridge, the token service, Amazon SQS and both
//! registries — to see whether what a client waits through for such an array depends on which
//! services share the engine with Batch. It does not: the array settles on the same spans either
//! way, which is why nothing of it is asserted here. The rules it touched are asserted by that
//! suite and by [`crate::one_task_definition_per_job_definition`], which pins what the width of
//! an array costs the service that runs its containers.
//!
//! It asserts nothing, on purpose. The file itself stays only because the fixer tool set that
//! wrote it can write a file but not remove one; the next change able to delete a path should
//! delete it.
