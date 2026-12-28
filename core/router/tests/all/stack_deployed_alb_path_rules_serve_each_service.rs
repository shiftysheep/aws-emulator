// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a started-binary driving of rules its in-process siblings already
//! drive, kept because `automod` declares one module per `.rs` file under `tests/all/` and this
//! target refuses a file it cannot declare.
//!
//! What it held: an Application Load Balancer a CloudFormation stack deploys in front of TWO
//! Amazon ECS services, on the started binary — the address the stack published dialled in the
//! clear, and each request answered by the actions of the first rule, in priority order, whose
//! conditions it meets, with the listener's own `DefaultActions` when none are.
//!
//! Who holds those rules now, each on a router assembled inside the test process:
//! [`crate::alb_path_rules_fan_out_to_two_ecs_services`] for the rule-evaluation half (one
//! listener fanning out to two ECS services by path, over rows that span which rule matches, the
//! default action, where a wildcard tail matches, a path under neither pattern and a path
//! differing only in case), [`crate::alb_published_address_names_its_own_load_balancer`] and
//! [`crate::alb_published_address_reaches_its_ecs_task`] for the published address being one a
//! client addresses as it stands, and [`crate::cfn_deployed_ecs_alb_stack_routes_traffic_to_its_task`]
//! for the same estate declared by a CloudFormation stack.
//!
//! What is knowingly given up, stated plainly: those halves meeting on the STARTED binary — the
//! published address dialled over a real socket against a stack-deployed estate. The emulator is
//! still built, booted and served on every submit by the merge gate's own boot-and-serve check.
//!
//! Why it is empty rather than deleted: this one test target links every service crate of the
//! workspace, and the x86-64 release refuses to link a binary whose code reaches further than the
//! limit the merge gate measures — a binary that does not link blocks every release, so no fix of
//! any kind can land while this binary is over. A started-binary suite is the most expensive
//! shape of suite in this directory, so it is where that reach is bought most cheaply, which is
//! exactly the trade the sibling husks of this directory already made
//! (`started_alb_serves_its_code_deploy_task_sets_body`, `alb_fail_open_for_a_standalone_logged_task`).
//! It asserts nothing, on purpose; the next change that can delete a path should remove the file.
