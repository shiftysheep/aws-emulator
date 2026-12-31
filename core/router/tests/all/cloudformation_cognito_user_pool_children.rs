// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty.
//!
//! It drove the children of an Amazon Cognito user pool a CloudFormation stack declares — the
//! user created through `AdminCreateUser` and read back from that service, the pre-deployment
//! existence check that stops a child whose name the pool already holds, the identifier another
//! live stack manages being refused at the same stage, the SDK diagnostic a refused call is
//! reported with, and the drift entries the supported type gets and the others do not — over the
//! tables of pools, children and name properties those rules generalise over.
//!
//! All of it now runs, test for test and row for row, in the crate that MAKES those calls:
//! `services/service-com-amazonaws-cloudformation-cloudformation/tests/all/cognito_user_pool_children.rs`,
//! whose test target mounts the same two services on one engine — CloudFormation and Amazon
//! Cognito user pools, the second of which that crate already depends on to make the calls this
//! suite is about — so nothing it asserted is asserted anywhere less.
//!
//! Why it moved rather than stayed: this crate's one integration-test target links every
//! service crate of the workspace, and the x86-64 release refuses to link a binary whose code
//! reaches further than the limit the merge gate measures — a binary that does not link blocks
//! every release. A suite that needs TWO services belongs in a test target that links two.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test; the
//! next change to touch this directory should delete it.
