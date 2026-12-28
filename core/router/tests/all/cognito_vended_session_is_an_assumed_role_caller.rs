// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty: it needed only services the OWNING crate's own test
//! binary already links.
//!
//! What it held — the credentials an identity pool vends resolving to an
//! `sts:AssumeRoleWithWebIdentity` session of the role the pool resolved, read off
//! `sts:GetCallerIdentity`'s caller ARN, `UserId` and `Account`, with a long-term key as the
//! contrast — needs this service, the user pools service that issues the login, IAM and STS.
//! All four are dependencies of the Amazon Cognito Identity crate, so it now lives, in full
//! and row for row, in that crate's own test target as
//! `services/service-com-amazonaws-cognitoidentity-awscognitoidentityservice/tests/all/vended_session_assumed_role_caller.rs`,
//! mounted on one shared engine exactly as it was here. Nothing it asserted is unasserted
//! now.
//!
//! It is relocated rather than kept because this crate's one integration-test target links
//! every service crate of the workspace, and its compiled code has to stay inside the link
//! budget.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test;
//! the next change to touch this directory should delete it.
