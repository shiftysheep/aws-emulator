// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of one whose rows the OWNING crate now drives, kept because
//! `automod` declares one module per `.rs` file under `tests/all/` and this target refuses a file
//! it cannot declare.
//!
//! It drove, over the assembled router, what a WAFv2 web ACL LOGS about a request a client made on
//! the address an Application Load Balancer publishes: the record naming the web ACL that decided,
//! the rule that ended the evaluation and its kind, what each rule group the web ACL ran did to the
//! request, the resource the request arrived at, and the components the logging configuration
//! redacts.
//!
//! Every row of it is a row of the ELBv2 crate's own suites, which mount WAFv2 (the binding, the
//! evaluation and the record) and CloudWatch Logs (the destination) beside Elastic Load Balancing
//! on ONE engine — so a record is produced by the same three services in one emulator and read back
//! through CloudWatch Logs' own reader, exactly as it was here:
//!
//! * one record per evaluated request, over a sequence of requests and both decisions, in
//!   `services/service-com-amazonaws-elasticloadbalancingv2-elasticloadbalancing-v10/tests/all/web_acl_log_records_per_request.rs`;
//! * what the record says about a request a referenced rule GROUP decided — the per-group entry,
//!   the terminating rule inside the group, a group that only counted and a group never reached —
//!   in `.../tests/all/web_acl_log_record_rule_group_attribution.rs`, over a wider table than the
//!   two group rows here;
//! * the decisions that are the web ACL's OWN (a rule of its own on the URI path or on a single
//!   header, its `DefaultAction`, a web ACL with no rules at all), the resource the record names as
//!   its source, the components `RedactedFields` keeps out of the record, and that nothing is
//!   recorded until a logging configuration is put, in
//!   `.../tests/all/web_acl_log_record_source_and_enablement.rs`, which this change added with the
//!   rows this file alone carried;
//! * that the client is ANSWERED as the web ACL decided on the address the load balancer published,
//!   in `.../tests/all/web_acl_enforcement.rs` and `.../tests/all/web_acl_on_the_published_address.rs`,
//!   the second of which resolves the published value and dials it over a real connection;
//! * what `RedactedFields` admits and stores, per component, in the crate that OWNS the
//!   configuration: `services/service-com-amazonaws-wafv2-awswaf-20190729/tests/all/logging_redacted_fields.rs`
//!   and that crate's own `src/service/logs.rs` tests.
//!
//! Why it is empty rather than a second driving of those rows: this crate's one integration-test
//! target links every service crate of the workspace, and the x86-64 release refuses to link a
//! binary whose code reaches further than the limit the merge gate measures — a binary that does
//! not link blocks every release. A duplicate driving of a rule the owning crate pins over a wider
//! table is where that reach is bought most cheaply.
//!
//! The ONE dimension that is dropped rather than relocated, stated plainly: this suite drove its
//! requests on a real TCP connection to the published authority with the WHOLE router assembled,
//! while the crate suites that now carry its rows drive them in process through a router carrying
//! the three services the record needs. The published value is still resolved and dialled over a
//! real connection with the web ACL in front of it, and records are still read back there, in
//! `.../tests/all/web_acl_on_the_published_address.rs` (which reads the records of the requests it
//! dials) and `.../tests/all/web_acl_inline_block_at_the_dialled_address.rs` — so what is not
//! driven any more is only the ASSEMBLY: a record about traffic decided while every other service
//! of the workspace is mounted beside these three.
//!
//! It asserts nothing, on purpose.
