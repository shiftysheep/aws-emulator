// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: it crossed two rules the suites beside it already read,
//! each over a wider table.
//!
//! What it held — the SPA estate behind one distribution (an Amazon S3 shell origin and an API
//! Gateway REST stage whose `AWS_PROXY` methods write Amazon DynamoDB) reached at the published
//! `DomainName` by a viewer that OPENS AN ENCRYPTED CONNECTION there — is the estate of
//! [`super::cloudfront_spa_estate_published_edge_address`], which stands up the same stack, the
//! same api, the same bucket and the same distribution and holds every path of it to the answer
//! its origin gives, crossed with the scheme half that
//! [`super::cloudfront_dialled_edge_scheme_publishes_its_series`] reads: that one published
//! address answers a viewer on either scheme, `dial_as_a_viewer` opening the encrypted
//! connection against the one certificate this emulator's listeners present. The listener's
//! encrypted half itself is read by the crate that owns the listener, in
//! `services/service-com-amazonaws-elasticloadbalancingv2-elasticloadbalancing-v10/tests/all/tls_terminating_listener_presents_the_acm_leaf.rs`.
//! So no row of it is unasserted: what it added over the two was the estate standing behind the
//! encrypted half rather than any rule of its own.
//!
//! It is retired rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget: a
//! suite that crosses two already-pinned rules is that budget spent twice.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test; the
//! next change to touch this directory should delete it.
