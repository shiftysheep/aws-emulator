// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty: it needed only services the OWNING crate's own test
//! binary already links.
//!
//! What it held — a user pool stating a user's attributes as the claims of its identity
//! token, and an identity pool's `Rules` role mapping resolving the vended role from the
//! first rule those claims match — needs this crate's own service, the user pools service,
//! IAM and STS. All four are dependencies of the Amazon Cognito Identity crate, so it now
//! lives, in full and row for row, in that crate's own test target as
//! `services/service-com-amazonaws-cognitoidentity-awscognitoidentityservice/tests/all/user_pool_rules_role_mapping.rs`,
//! reading the same wire harness from the sibling it read it from here. Nothing it asserted
//! is unasserted now.
//!
//! It is relocated rather than kept because this crate's one integration-test target links
//! every service crate of the workspace, and its compiled code has to stay inside the link
//! budget.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test;
//! the next change to touch this directory should delete it.
