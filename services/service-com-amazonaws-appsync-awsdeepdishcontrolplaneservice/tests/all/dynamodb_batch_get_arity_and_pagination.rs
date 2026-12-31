// SPDX-License-Identifier: CC0-1.0

//! Superseded suite, intentionally empty.
//!
//! This crate holds ONE reading of the rules an `AMAZON_DYNAMODB` data source's `BatchGetItem`
//! and paginated `Query` resolvers are answered by — one slot per key a batch asked for, a hole
//! where the table held no item, and the refusal of a pagination token the endpoint did not mint
//! — and it is
//! [`crate::graphql_api_dynamodb_batch_get_arity_and_pagination`], which relocated the router
//! target's suite into this crate with every row and every assertion it carried. This file
//! relocated the same suite in the same change window; keeping both would run one set of rules
//! twice, so the rules are read there and this file states where.
//!
//! It is left without items because the fixer tool set that wrote it can write a file but not
//! remove one. `automod` declares it as an empty module, which runs no test; the next change to
//! touch this directory should delete it.
