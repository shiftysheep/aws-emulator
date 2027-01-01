// SPDX-License-Identifier: CC0-1.0

//! Moved suite, intentionally empty: every rule it read is read in a crate whose own test
//! target links the services that rule needs.
//!
//! What it held — a certificate Certificate Manager will never issue, offered to an Elastic
//! Load Balancing listener that terminates TLS — was three rules, and each is driven, over
//! the same rows or wider ones, where the services it needs are already linked:
//!
//! 1. The clock-owed terminal `FAILED` with `ADDITIONAL_VERIFICATION_REQUIRED` for a name no
//!    evidence from the account could ever cover, over all three published catalogs of such
//!    names, each name form and each `ValidationMethod`:
//!    `services/service-com-amazonaws-acm-certificatemanager/tests/all/unvalidatable_certificate_settles_on_the_clock.rs`.
//! 2. That a listener terminating TLS admits exactly the certificates the owning service
//!    reports `ISSUED` and refuses any other status with HTTP 400 and `UnsupportedCertificate`,
//!    creating nothing and leaving the certificate as that service holds it:
//!    `services/service-com-amazonaws-elasticloadbalancingv2-elasticloadbalancing-v10/tests/all/certificate_usability.rs`,
//!    which drives every status through all THREE operations that attach a certificate
//!    (`CreateListener`, `AddListenerCertificates`, `ModifyListener`) against real Certificate
//!    Manager certificates on one shared engine — a wider table than this suite carried.
//! 3. The admitted counterpart, up to the load balancer appearing in that certificate's
//!    `InUseBy` and the reference being given up once the listener's teardown falls due:
//!    `services/service-com-amazonaws-acm-certificatemanager/tests/all/certificate_served_by_a_load_balancer.rs`,
//!    the crate that OWNS the certificate, whose own test target links both services that rule
//!    spans (the sibling module `all/elbv2_certificate_in_use_by_acm.rs` keeps only the shared
//!    wire helpers the suites of this crate still call).
//!
//! It is moved rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget
//! the merge gate measures for the x86-64 release: a second driving of rules the owning crates
//! already pin is the coverage that costs that budget for nothing.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test; the
//! next change able to delete a path should delete it. It asserts nothing, on purpose.
