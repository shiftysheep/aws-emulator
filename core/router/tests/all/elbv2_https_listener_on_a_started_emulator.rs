// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving, on the STARTED binary, of a rule a sibling
//! already pins in process, kept because `automod` declares one module per `.rs` file under
//! `tests/all/`.
//!
//! What it held: the address an Application Load Balancer publishes as its `DNSName` answering a
//! client that was handed it — the HTTPS listener terminating TLS with the certificate
//! Certificate Manager holds for its `Certificates[]`, and answering out of its own actions (the
//! listener's `DefaultActions` for a request matching no rule, a rule's own `fixed-response` for
//! one matching its `http-header` condition) — driven against the built binary.
//!
//! Who holds that rule now: the crate that owns the listener, in
//! `services/service-com-amazonaws-elasticloadbalancingv2-elasticloadbalancing-v10/tests/all/alb_https_listener_tls.rs`
//! and `.../tests/all/tls_terminating_listener_presents_the_acm_leaf.rs`, which drive the same
//! rule in process — over Certificate Manager beside Elastic Load Balancing — and span the
//! listener port, the configured statuses, content types and bodies.
//!
//! Why it is empty: this one test target links every service crate of the workspace, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release. A second driving of a rule
//! a sibling already pins over a wider table is where that reach is bought most cheaply. It
//! asserts nothing, on purpose.
