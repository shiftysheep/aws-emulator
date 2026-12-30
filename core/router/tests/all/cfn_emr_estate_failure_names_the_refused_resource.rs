// SPDX-License-Identifier: CC0-1.0

//! Moved: the estate this file deployed — an `AWS::EMR::Cluster` logging into the stack's own
//! `AWS::S3::Bucket`, deployed in several Regions and refused in two of them — is asserted by
//! `services/service-com-amazonaws-cloudformation-cloudformation/tests/all/\
//! emr_cluster_estate_failure_names_the_refused_resource.rs`.
//!
//! It lives in that crate because every service the rule needs beside CloudFormation (the Amazon
//! S3 that owns the bucket, the IAM that holds the instance profile a launch resolves, and the
//! Amazon EMR that owns the cluster) is reachable from that crate's own test target, and because
//! the binary THIS test crate links is at the link-size ceiling the release is bounded by: a
//! suite is added here only when the services it needs can be assembled nowhere else.
