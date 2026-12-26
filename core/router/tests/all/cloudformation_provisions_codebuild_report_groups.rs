// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty: it needed only services the OWNING crate's own test
//! target mounts.
//!
//! It deployed an `AWS::CodeBuild::ReportGroup` and an `AWS::CodeBuild::Project` and read what
//! the stack published for each back through CodeBuild's own wire — two services, both of which
//! the CloudFormation crate's test target already mounts beside the one engine, so it needed
//! none of the other service crates this crate's one integration-test target links, whose
//! compiled code has to stay inside the link budget.
//!
//! The same rules are now read over the same two services, together with the wording a refused
//! provider call is reported with, at
//! `services/service-com-amazonaws-cloudformation-cloudformation/tests/all/\
//! codebuild_report_group_provisioning.rs`.
