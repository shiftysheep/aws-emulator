// SPDX-License-Identifier: CC0-1.0

//! Superseded: the authorization of the route a request resolved to is no longer the content
//! paths' own stage.
//!
//! The recordings behind it now span a create on a sub-collection, a delete of a sub-resource
//! and the reads of one, across three resource families, so the decision is the endpoint's
//! rule for EVERY route that addresses a resource inside another and is read off the model
//! rather than attached to a list of operations. It lives in `super::nested_route`, named from
//! the service's `override_operation` seam, which is ahead of the body layer this stage used
//! to be wrapped around.
//!
//! This file is no longer part of the crate; nothing declares it.
