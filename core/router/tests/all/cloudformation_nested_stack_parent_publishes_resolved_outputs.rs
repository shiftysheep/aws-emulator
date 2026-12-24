// SPDX-License-Identifier: CC0-1.0

//! Moved suite, intentionally empty.
//!
//! It read the resolved VALUES a parent stack publishes for outputs built out of its nested
//! stack, and every call it made was answered by CloudFormation, Amazon S3 and AWS Systems
//! Manager — the three services the owning crate's own integration target already mounts on one
//! engine. The suite now lives there, as
//! `services/service-com-amazonaws-cloudformation-cloudformation/tests/all/nested_stack_parent_publishes_resolved_outputs.rs`,
//! with every row, scenario and assertion unchanged; nothing of it was dropped.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the link budget.
