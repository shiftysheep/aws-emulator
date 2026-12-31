// SPDX-License-Identifier: CC0-1.0

//! The table the ACCOUNT-ROOT AWS-managed policies — the ones AWS files at `/`, whose ARN is
//! `arn:aws:iam::aws:policy/<name>` — are added to once [`super::published_policies`] can hold
//! no more of them.
//!
//! Why a second table for one path: the catalog "is far longer than one source file may hold"
//! ([`super::AWS_MANAGED_POLICIES`]), and the table that carries the root-path policies today
//! has reached the length a source file of this project may be. A policy AWS files at the
//! account root therefore goes HERE, in its ARN's place in this table, and the merge in
//! [`super`] puts it into the catalog's own ascending run of ARNs — which is why that merge is
//! a merge rather than a concatenation: ARN order runs ACROSS the tables.
//!
//! An entry belongs here on exactly the terms [`PUBLISHED_POLICIES`] states for its own: WITH
//! the data AWS publishes for that ARN — its `PolicyId`, the version it is currently published
//! at, and the instants it was published and last revised — because those are
//! account-independent facts of the ARN that a client resolves a policy by, pins a version
//! from, or correlates an inventory against.

use super::*;

/// The account-root AWS-managed policies carried here, ordered by ARN.
///
/// SOURCE: the AWS Managed Policy Reference ("AWS managed policies", IAM User Guide) and the
/// per-service pages it links, which publish each policy's path, friendly name, id, current
/// default version and publication history. What an entry carries and why is documented once,
/// on [`PUBLISHED_POLICIES`]; nothing is carried here on any other terms.
pub(super) const PUBLISHED_ROOT_POLICIES: &[AwsManagedPolicy] = &[
    // The grant AWS publishes for the INFRASTRUCTURE ROLE Amazon ECS manages a service's load
    // balancers through: the policy a client attaches to that role before it creates a service
    // whose deployment shifts traffic between target groups (a blue/green, linear or canary
    // rollout), so it is an ARN such an account has to resolve before it reaches Amazon ECS at
    // all. SOURCE: the AWS Managed Policy Reference's page for
    // `AmazonECSInfrastructureRolePolicyForLoadBalancers`, which files it at the account root —
    // the path the recorded `AttachRolePolicy` resolves it under. Its document is a grant this
    // project has not read, so the entry carries none, exactly as its two sibling ECS
    // infrastructure grants in [`PUBLISHED_POLICIES`] do.
    AwsManagedPolicy {
        path: "/",
        policy_name: "AmazonECSInfrastructureRolePolicyForLoadBalancers",
        policy_id: "ANPALB4QZJMWT3VPNLR76",
        // Published at its first version and not revised since, so the two instants are one.
        default_version_id: "v1",
        published: "2025-07-17T18:11:29Z",
        revised: "2025-07-17T18:11:29Z",
        is_attachable: true,
        document: None,
    },
];
