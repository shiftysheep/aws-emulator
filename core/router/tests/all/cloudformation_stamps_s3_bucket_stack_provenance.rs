// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: it needed only services the OWNING crate's own test
//! router already mounts, so the rule it read is read there.
//!
//! The rule — a resource CloudFormation provisions carries, in the service that owns it, the
//! stack-level `Tags` in force PLUS the three records CloudFormation writes itself
//! (`aws:cloudformation:stack-name`, `aws:cloudformation:stack-id`,
//! `aws:cloudformation:logical-id`); a key the declaration states keeps the declaration's
//! value; and those three are CloudFormation's to set wherever they are written — is read over
//! the SAME axes by the CloudFormation crate's own test target, whose router mounts Amazon S3
//! beside CloudFormation and reads each tag set back through that service's own wire:
//!
//! * `services/service-com-amazonaws-cloudformation-cloudformation/tests/all/stack_tag_propagation.rs`
//!   varies how many stack-level tags the operation supplies (none, one, several), how many
//!   resources one stack declares (so the `logical-id` record differs per resource while the
//!   other two do not), whether the resource declares `Tags` of its own, whether a declared key
//!   COLLIDES with a stack tag, whether a declaration spells one of the three reserved keys
//!   (it does not displace CloudFormation's value), the form a declared value takes and where
//!   the resource's name comes from — over an `AWS::S3::Bucket`, whose create takes no tags so
//!   they are a `PutBucketTagging` of its own, beside an `AWS::SNS::Topic`, whose tags ride on
//!   the create itself;
//! * `services/service-com-amazonaws-cloudformation-cloudformation/tests/all/bucket_stack_provenance_handles.rs`
//!   reads the whole set back through `GetBucketTagging` on the handle the stack publishes,
//!   resolves the reported `stack-id` to the stack that deployed the bucket, and keeps the
//!   `NoSuchTagSet` control for a bucket no stack provisioned — which is what makes the 200 a
//!   statement about the provisioning rather than about the reader.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate and every suite of this directory and stands at its link ceiling, so a suite
//! whose rule is read in the crate that owns it is not kept here as well.
