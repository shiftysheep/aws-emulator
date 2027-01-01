// SPDX-License-Identifier: CC0-1.0

//! MOVED — this file is intentionally empty and carries no test; `automod` declares it as a
//! module of this target with nothing in it.
//!
//! What it held — that a target identifying its resources by `resourceTags` resolves at
//! experiment start to the resources of its `resourceType` the owning service holds for the
//! account in the experiment's Region carrying every one of those tags, narrowed by `filters`
//! and scoped by `selectionMode`, and that a read of that resolution is refused HTTP 400
//! `ValidationException` with the sentence FIS words it in until the resolution has ENDED and
//! answered with the resolution afterwards, so a client's poll terminates — moved unchanged,
//! assertion for assertion, into
//! `services/service-com-amazonaws-fis-faultinjectionsimulator/tests/all/tag_identified_target_resolution.rs`.
//!
//! Nothing it asserted is unasserted now, and nothing about it is weakened: the Amazon EC2
//! store the resolution reads is already one of that crate's dependencies — the built-in EC2
//! actions are carried out on it — so its own test target mounts EC2 beside FIS on ONE engine
//! exactly as `core/router/src/lib.rs` mounts them, and every instance is still launched by a
//! real `ec2:RunInstances` with its tags in the launch's `TagSpecification`.
//!
//! It is moved rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget the
//! merge gate measures: a suite whose services one crate's own test binary already mounts
//! belongs in that binary.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one; the next change able to delete a file should delete it.
