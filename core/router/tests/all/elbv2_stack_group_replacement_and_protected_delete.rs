// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a started-binary driving of stack operations an in-process sibling
//! already drives, kept because `automod` declares one module per `.rs` file under `tests/all/`
//! and this target refuses a file it cannot declare.
//!
//! What it held: the whole life of a CloudFormation-deployed Elastic Load Balancing v2 estate on
//! the started binary — an in-place rule change keeping the rule's ARN, a change the owning
//! service cannot apply replacing the group (the old ARN then resolving to nothing), a delete the
//! owning service refuses under `deletion_protection.enabled` failing the stack's delete and
//! leaving the resource serving, and that delete completing once the refusal no longer holds —
//! each leg read as a client holding an address and a stack id and nothing else.
//!
//! Who holds those stack operations now: the CloudFormation crate's own
//! `services/service-com-amazonaws-cloudformation-cloudformation/tests/all/elbv2_stack_update_lifecycle.rs`,
//! which this file's own header named as the sibling that drives the same operations on a router
//! it assembles in its own process, and
//! [`crate::elbv2_stack_rule_priority_move_is_served_as_settled`] for what the listener then
//! serves.
//!
//! What is knowingly given up, stated plainly: those legs read through the published address
//! DIALLED in the clear rather than dispatched to — including the `503` a `forward` to an empty
//! group is answered with. The emulator is still built, booted and served on every submit by the
//! merge gate's own boot-and-serve check.
//!
//! Why it is empty rather than deleted: this one test target links every service crate of the
//! workspace, and the x86-64 release refuses to link a binary whose code reaches further than the
//! limit the merge gate measures — a binary that does not link blocks every release, so no fix of
//! any kind can land while this binary is over. A started-binary suite is the most expensive
//! shape of suite in this directory, so it is where that reach is bought most cheaply, which is
//! exactly the trade the sibling husks of this directory already made. It asserts nothing, on
//! purpose; the next change that can delete a path should remove the file.
