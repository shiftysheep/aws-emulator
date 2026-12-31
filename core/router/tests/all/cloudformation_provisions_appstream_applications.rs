// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a two-service suite the CloudFormation crate now carries.
//!
//! What it held — a CloudFormation stack that declares one of the seven `AWS::AppStream::*`
//! APPLICATION-and-IDENTITY types deploys: each resource is created in Amazon AppStream 2.0's
//! own control plane, the stack publishes the handle that service's own read resolves (the ARN
//! for an app block and an application, the composite identity its declaration states for the
//! other five, and — for the pool user — the ARN `DescribeUsers` itself answers), a changed
//! declaration reaches that service's own `Update…` where it publishes one, deleting the stack
//! takes every resource away, and a declaration that service REFUSES fails that resource with
//! its own sentence rather than a template-format error.
//!
//! It needs CloudFormation and Amazon AppStream 2.0 and nothing else, which is a pair the
//! CloudFormation crate's own test binary mounts on one engine. It moved there, row for row, as
//! `services/service-com-amazonaws-cloudformation-cloudformation/tests/all/\
//! appstream_application_estate_provisioning.rs`.
//!
//! It is moved rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and the x86-64 release refuses to link a binary whose code
//! reaches further than the limit the merge gate measures — a binary that does not link blocks
//! every release. A suite that needs one service crate and one other belongs in that service's
//! test binary, which no such limit bounds.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test; the
//! next change to touch this directory should delete it.
