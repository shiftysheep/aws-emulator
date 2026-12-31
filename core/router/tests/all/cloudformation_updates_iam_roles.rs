// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty.
//!
//! It drove a CloudFormation stack update that re-declares an `AWS::IAM::Role` it created with
//! a changed configuration — every in-place property applied to the role through IAM's own
//! update APIs with the role's identity untouched, the NAME change that is a replacement
//! instead, the refusal of an update that writes down the name CloudFormation generated, and
//! the stack tag a dropped declaration falls back to — over the table of properties and
//! spellings that rule generalises over.
//!
//! All of it now runs, test for test and row for row, in the crate that MAKES those calls:
//! `services/service-com-amazonaws-cloudformation-cloudformation/tests/all/iam_role_in_place_updates.rs`,
//! whose test target mounts the same two services on one engine — CloudFormation and IAM, the
//! second of which that crate already depends on to make the calls this suite is about — so
//! nothing it asserted is asserted anywhere less.
//!
//! Why it moved rather than stayed: this crate's one integration-test target links every
//! service crate of the workspace, and the x86-64 release refuses to link a binary whose code
//! reaches further than the limit the merge gate measures — a binary that does not link blocks
//! every release. A suite that needs TWO services belongs in a test target that links two.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test; the
//! next change to touch this directory should delete it.
