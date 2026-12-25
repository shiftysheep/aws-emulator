// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of this rule's attach-and-detach driving, which now lives in
//! `logs_subscription_filter_refusal_until_the_write_is_granted.rs`. It carries no item: what
//! removes the module is deleting the file, which the tooling that wrote this one cannot do, so
//! the next change to touch this directory should delete it.
//!
//! What it held: one unchanging configuration read through the states of its delivery role's policy
//! set — empty, a managed document granting another action of the destination's own service
//! attached, that document detached again, then one granting the write — asserting which refusal
//! each state earned and that the grant serves the put.
//!
//! Why it moved: it graded the EMPTY policy set as a state no answer stood behind, earning this
//! service's own stream-state sentence. A write a role's identity-based policies allow nowhere is
//! refused by IAM's default deny whether the role holds no such policy at all or ones that cover
//! the write nowhere, so the spelling of the set does not move the answer and the suite under its
//! new name grades exactly that, over the same four states and the same harness.
