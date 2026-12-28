// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a driving, through a CloudFormation stack, of two rules the
//! crates that OWN them pin over far wider tables, kept because `automod` declares one module
//! per `.rs` file under `tests/all/`.
//!
//! What it held: a stack whose `AWS::IAM::Role` declares `ManagedPolicyArns` in AWS's own
//! managed-policy namespace reaching `CREATE_COMPLETE` with every named policy attached and
//! going on to create the Elastic Beanstalk resources declared over those identities, while a
//! role declaring an ARN the namespace does not publish fails with `NoSuchEntity` quoted on its
//! own resource and the resources depending on it are never attempted. Its rows differed along
//! which published policies the role declared and how many, the path AWS publishes them at, the
//! identity the attachment was prepared for, whether an `AWS::IAM::InstanceProfile` was declared
//! over the role, and the Region.
//!
//! Who holds those rules now:
//!
//! * through CloudFormation, the same rule over a WIDER estate:
//!   `all/cdk_bootstrap_roles_carry_their_published_managed_grants.rs` deploys several roles in
//!   one stack, spanning how many policies one declaration names, the account root,
//!   `/service-role/` and `/job-function/` paths, a permissions boundary beside the
//!   attachments, and the refusal half — an ARN of the same namespace that AWS publishes
//!   nothing under stops the resource naming it;
//!   `all/stack_role_with_published_managed_policies.rs` reads it over one role and one grant;
//! * the IAM half — a `PolicyArn` in AWS's own namespace that names a published policy, at the
//!   path AWS publishes it at, is attachable in every account and is then reported, and only an
//!   ARN of that namespace naming no published policy is refused HTTP 404 `NoSuchEntity` — is
//!   read by the IAM crate's own suites, each over a wider table than this one drove:
//!   `tests/all/aws_managed_policy_attachability.rs` (every identity kind that takes a
//!   `PolicyArn`), `tests/all/aws_managed_policy_arn_resolution.rs` (the published path as part
//!   of the identifier), `tests/all/unpublished_aws_managed_policy_arn.rs` and
//!   `tests/all/policy_arn_absence_wording.rs` (the refusal and its sentence), and
//!   `tests/all/published_policy_attachment_span.rs` (the attachment as held state, read back
//!   through the listing);
//! * the CloudFormation half — a resource whose owning service refuses its create carries that
//!   service's refusal on its own resource, and the resources declared over it are never
//!   attempted — is read by `all/cloudformation_relayed_refusal_sdk_service_clause.rs`, which
//!   drives it across services (Elastic Beanstalk included) rather than for one of them, and by
//!   the `cloudformation_*_refused_resource_sdk_diagnostic` family that points there.
//!
//! What is knowingly given up: those rules driven over one Elastic Beanstalk estate in
//! particular — the identities an environment runs on — rather than over the roles of a toolkit
//! bootstrap.
//!
//! Why it is empty: this crate's one integration-test target links every service crate of the
//! workspace, and the x86-64 release refuses to link a binary whose code reaches further than
//! the limit the merge gate measures — a binary that does not link blocks every release. A
//! driving of rules whose owners already pin them over wider tables is where that reach is
//! bought most cheaply, which is the same trade the hundreds of husks beside this file record.
//! It asserts nothing, on purpose.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a file
//! but not remove one; the next change to touch this directory should delete it.
