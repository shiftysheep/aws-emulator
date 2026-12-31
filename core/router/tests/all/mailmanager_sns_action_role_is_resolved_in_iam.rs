// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a cross-service driving of the rule that the ROLE a Mail
//! Manager rule action assumes is resolved against IAM.
//!
//! It read: an SNS publish action's `RoleArn` is not only read for its FORM but resolved — a
//! well-formed role ARN of this account that IAM holds nothing under is refused in that
//! action's own sentence (`The specified ARN is not a valid IAM Role`), a role IAM does hold is
//! served and round-trips through `GetRuleSet`, and a role of ANOTHER account is taken as
//! written, because that account's IAM is not this emulator's to ask. Two services answer that
//! between them, which is why it was written here.
//!
//! Where its axes are read now:
//!
//! * the recorded fixture the emulator replays for this very step
//!   (`mailmanager-rule-set-sns-role-arn-length-bounds`), which creates the role through IAM's
//!   own API and then drives the create both ways — that is the evidence the resolution is
//!   asked for and answered;
//! * `services/service-com-amazonaws-mailmanager-mailmanagersvc/tests/all/refusal_surface.rs`,
//!   which spans the FORM half of the same reading over the actions that carry a role and the
//!   ways a value fails to be one, including that action's own sentence for an ARN that is not
//!   a role's.
//!
//! What they do NOT carry between them, stated plainly: no test in this tree asks IAM about a
//! role of THIS account that it holds nothing under, so the refusal that needs IAM mounted
//! beside Mail Manager is driven only by the recorded fixture. A change that can afford the
//! reach should restore this suite.
//!
//! Why it is empty rather than kept: this crate's one integration-test target links every
//! service crate of the workspace, and the x86-64 release refuses to link a binary whose code
//! reaches further than the limit the merge gate measures — the gate refused this very fix
//! while this suite was in it, 2 MiB over, and a binary that does not link blocks every
//! release.
//!
//! `automod` declares it as an empty module, which runs no test, because this target refuses a
//! file it cannot declare and the fixer tool set that wrote this file can write a path but not
//! remove one; the next change able to remove a path should delete it. It asserts nothing, on
//! purpose.
