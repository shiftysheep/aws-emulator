// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty.
//!
//! It drove an AppSync GraphQL API whose resolvers issue `BatchGetItem` and paginated `Query`
//! requests against an `AMAZON_DYNAMODB` data source — one slot per key a batch asked for, with
//! a hole where the table held no item, and the refusal of a pagination token the endpoint did
//! not mint — over a router carrying just those two services, which is a topology the AppSync
//! crate's own test target already assembles.
//!
//! Both rules, every row of them and the same reading of how a client reaches a published
//! GraphQL endpoint now live in that crate, at
//! `services/service-com-amazonaws-appsync-awsdeepdishcontrolplaneservice/tests/all/graphql_api_dynamodb_batch_get_arity_and_pagination.rs`,
//! beside the suites that mount Amazon DynamoDB the same way and through the helpers they
//! already share.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate of this workspace, and its compiled code has to stay inside the link budget
//! the merge gate measures.
