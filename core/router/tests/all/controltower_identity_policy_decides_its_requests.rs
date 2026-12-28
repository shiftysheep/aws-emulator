// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — what it held MOVED, in full, into the crate that owns the decision it
//! read.
//!
//! It drove IAM authorization of the AWS Control Tower API over its restJson1 wire with the
//! role, its inline documents and the session made through IAM's and the token service's OWN
//! wire operations (`iam:CreateRole`, `iam:PutRolePolicy`, `sts:AssumeRole`,
//! `iam:DeleteRolePolicy`): that a request is judged as `controltower:<OperationName>` on the
//! resource it addresses before the operation reads or writes anything, that an explicit
//! `Deny` about the request refuses it with HTTP 403 `AccessDeniedException` and IAM's own
//! sentence whatever an `Allow` says, that a `Deny` about another action or another resource
//! refuses nothing, and that lifting the `Deny` restores the service.
//!
//! Every row of it, unchanged, is now
//! `services/service-com-amazonaws-controltower-awscontroltowerapis/tests/all/identity_policy_decides_its_requests.rs`,
//! which mounts AWS Control Tower, IAM and the token service on ONE engine exactly as this
//! target did — the shape that crate's own `request_authorization` suite already mounts them
//! in. So nothing this file asserted is unasserted now.
//!
//! Why it moved: this crate's one integration-test target links every service crate of the
//! workspace and every suite of this directory, and the x86-64 release refuses to link a
//! binary whose code reaches further than the limit the merge gate measures — a binary that
//! does not link blocks every release. A suite whose services are all mounted by ONE service
//! crate's own test target belongs in that target. The file is left without items because
//! this fixer's tool set can write a file but not remove one; `automod` declares it as an
//! empty module, which runs no test, and the next change able to delete a path should delete
//! it.
