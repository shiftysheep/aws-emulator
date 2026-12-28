// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — merged into `cognito_published_quotas_are_enforced`.
//!
//! What it held — the per-user-pool resource-server count Service Quotas publishes for
//! `cognito-idp` being the limit the user pools service enforces — is asserted there, row for
//! row, as `the_published_resource_server_quota_is_the_limit_the_user_pool_enforces`: the same
//! published read, the creates up to the quota, the one past it with its modelled refusal and
//! sentence, the identifier the refusal stored nothing under, the second pool and the create
//! after a delete. So nothing it asserted is unasserted now.
//!
//! The two suites implemented ONE rule — a limit a service enforces is the number Service
//! Quotas publishes for it — each over its own Cognito service and each carrying its own copy
//! of the router harness. They are merged because this crate's one integration-test target
//! links every service crate of the workspace, and its compiled code has to stay inside the
//! link budget: one harness mounting both Cognito services beside Service Quotas does what two
//! copies of it did.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test; the
//! next change to touch this directory should delete it.
