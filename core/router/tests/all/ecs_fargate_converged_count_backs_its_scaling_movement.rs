// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty: it drove one more row through the runner of
//! [`crate::application_autoscaling_ecs_converged_service_settles_its_movement`], which is itself
//! relocated — that file names, rule by rule, the crates that hold what both of them read.
//!
//! The row it added was a movement landing EXACTLY on the floor of the registered window
//! (`MinCapacity`, "the minimum value to scale to in response to a scale-in activity"). A capacity
//! held at a registered bound is one more input to the one rule, and it is a row of the table the
//! crate that owns the ledger carries:
//! `services/service-com-amazonaws-applicationautoscaling-anyscalefrontendservice/tests/all/capacity_window_enforcement.rs`
//! pins what a bound does to the capacity a decision asks for, and
//! `.../tests/all/movement_fulfilment.rs` pins the activity such a movement settles with, with the
//! count Amazon ECS then holds and the tasks it runs for it read back through `DescribeServices`.
//!
//! Why this module is empty rather than absent: this crate's one integration-test target links
//! every service crate of the workspace, and its compiled code has to stay inside the link budget
//! the merge gate enforces. `automod` declares it as an empty module, which runs no test; the next
//! change able to delete a path should delete it.
