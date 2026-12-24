// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty.
//!
//! It deployed the `AWS::AppSync::DomainName` and `AWS::AppSync::DomainNameApiAssociation`
//! resources a CloudFormation stack declares and read them back through AWS AppSync's own
//! calls. Both services are mounted on one engine by the CloudFormation crate's own test
//! harness, exactly as the router mounts them, so the suite reads the same wires there: it now
//! lives at
//! `services/service-com-amazonaws-cloudformation-cloudformation/tests/all/appsync_custom_domains.rs`,
//! with every row and every assertion it carried.
//!
//! The file is left without items because this crate's one integration-test target links
//! every service crate, and its compiled code has to stay inside the link budget.
