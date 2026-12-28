// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — merged into `cognito_published_quotas_are_enforced`.
//!
//! What it held — the per-identity-pool count of Amazon Cognito user pool providers that
//! Service Quotas publishes for `cognito-identity` being the limit the Federated Identities
//! service enforces — is asserted there, row for row, as
//! `the_published_user_pool_provider_quota_is_the_limit_the_identity_pool_enforces`: both ways
//! a client reads the quota, the create at the quota, the create and the update past it with
//! their modelled refusal and sentence, the pool after the refusals and the account's pools.
//! So nothing it asserted is unasserted now.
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
