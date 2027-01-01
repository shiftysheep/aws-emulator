// SPDX-License-Identifier: CC0-1.0

//! Moved suite, intentionally empty: every leg of what it drove is driven in a crate whose
//! own test target links the services that leg needs.
//!
//! What it held — a certificate Certificate Manager ISSUED after a published CNAME proved the
//! name, serving an Application Load Balancing HTTPS listener that answers out of its own
//! actions — is two rules joined in one process, and each is pinned where its services are
//! already mounted:
//!
//! 1. That a requested certificate reaches `ISSUED` once the account publishes the CNAME ACM
//!    handed out, in a public hosted zone a registration delegates:
//!    `services/service-com-amazonaws-acm-certificatemanager/tests/all/dns_validation_published_record.rs`
//!    (the client that publishes the record and polls) and
//!    `.../tests/all/tag_discovered_zone_certificate_issuance.rs`, both over Certificate
//!    Manager, Route 53 and the registrar on one engine — the services that crate's own test
//!    target mounts.
//! 2. That a listener configured with such a certificate terminates TLS presenting THAT leaf
//!    and then answers from its own actions — the `DefaultActions` for a request matching no
//!    rule, a rule's own `fixed-response` for one matching its `http-header` condition — to a
//!    real `rustls` client dialling the address the load balancer published:
//!    `services/service-com-amazonaws-acm-certificatemanager/tests/all/issued_certificate_serves_an_https_listener.rs`,
//!    which carries every row of this table over the four services the hand-off spans (that
//!    crate's own test target links all four), beside
//!    `services/service-com-amazonaws-elasticloadbalancingv2-elasticloadbalancing-v10/tests/all/tls_terminating_listener_presents_the_acm_leaf.rs`
//!    and `.../tests/all/alb_https_listener_tls.rs`, which read the same presentation rule for
//!    an IMPORTED certificate over both load balancer families.
//!
//! The association the two leave behind — the load balancer reported among
//! `CertificateDetail$InUseBy`, and given up once the listener stops serving the certificate —
//! is pinned in the crate that owns the certificate too, in
//! `services/service-com-amazonaws-acm-certificatemanager/tests/all/certificate_served_by_a_load_balancer.rs`;
//! `all/elbv2_certificate_in_use_by_acm.rs` beside this file keeps only the shared wire
//! helpers the remaining suites of this crate call.
//!
//! It is moved rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget the
//! merge gate measures for the x86-64 release: a binary that does not link blocks every
//! release, and a suite whose every leg is pinned in a crate that links the services that leg
//! needs is where that reach is bought most cheaply.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test; the
//! next change able to delete a path should delete it. It asserts nothing, on purpose.
