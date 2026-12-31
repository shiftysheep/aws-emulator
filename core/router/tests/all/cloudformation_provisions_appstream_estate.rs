// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a two-service suite the CloudFormation crate now carries.
//!
//! What it held — a CloudFormation stack that declares one of the four STREAMING
//! `AWS::AppStream::*` types deploys: the fleet, the stack users connect through, the
//! association that wires one to the other and the image builder an image is produced on are
//! created in Amazon AppStream 2.0's own control plane, the stack publishes the name each
//! resource is addressed by (stated by the declaration or generated and fitted to that
//! service's own name rules), deleting the stack takes every one of them away, and a
//! declaration naming a resource that service does not hold fails that resource in the
//! provider's own not-found sentence rather than as a template-format error.
//!
//! It needs CloudFormation and Amazon AppStream 2.0 and nothing else, which is a pair the
//! CloudFormation crate's own test binary mounts on one engine. It moved there, row for row and
//! together with the APPLICATION-and-IDENTITY suite whose harness it shared (which is now a
//! husk beside this one), as
//! `services/service-com-amazonaws-cloudformation-cloudformation/tests/all/\
//! appstream_streaming_estate_provisioning.rs`.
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
