// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty.
//!
//! It submitted templates declaring the `AWS::AppSync::*` types an Event API and a Merged API's
//! link are declared with, and a type the resource reference publishes none for, and then read
//! the Event API an admitted template provisioned back through AWS AppSync. Both services are
//! mounted on one engine by the CloudFormation crate's own test harness, exactly as the router
//! mounts them, so the suite reads the same wires there: it now lives at
//! `services/service-com-amazonaws-cloudformation-cloudformation/tests/all/appsync_declared_resource_types.rs`,
//! with all three of its tests and every row and assertion they carried.
//!
//! The file is left without items because this crate's one integration-test target links
//! every service crate, and its compiled code has to stay inside the link budget.
