// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty.
//!
//! It deployed an `AWS::AppSync::Resolver` against the schema the same estate installs and read
//! the resolver back through AWS AppSync's own `GetResolver`. Both services are mounted on one
//! engine by the CloudFormation crate's own test harness, exactly as the router mounts them, so
//! the suite reads the same wires there: it now lives at
//! `services/service-com-amazonaws-cloudformation-cloudformation/tests/all/appsync_resolver_schema_field.rs`,
//! with both of its tests and every assertion they carried.
//!
//! The file is left without items because this crate's one integration-test target links
//! every service crate, and its compiled code has to stay inside the link budget.
