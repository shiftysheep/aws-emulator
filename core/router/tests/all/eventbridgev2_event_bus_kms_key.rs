// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of the ROUTER's smoke test of an EventBridge v2 event bus's KMS
//! key, whose rule and whose rows the OWNING crate already carries.
//!
//! What it held: one `CreateEventBus` naming a key AWS KMS does not hold and one naming a key it
//! does, over a router it assembled itself from those two services, reading the STATUS of each
//! answer and nothing else. The EventBridge v2 crate's own suite
//! `services/service-com-amazonaws-eventbridgev2-awseventsv2/tests/all/event_bus_kms_key.rs`
//! drives that same rule over a SUPERSET of these rows — AWS KMS mounted beside EventBridge v2 on
//! one engine there too, "exactly as the router mounts them", over two keys KMS holds (named by
//! ARN and by bare id), three it does not, both operations that take the configuration and the
//! requests naming no key at all, with the modelled `AccessDeniedException` (403), its reason code
//! and its whole sentence asserted and the bus read back afterwards. So nothing this file
//! asserted is unasserted now.
//!
//! It is retired because this crate's one integration-test target links every service crate of the
//! workspace, and the x86-64 release refuses to link a binary whose code reaches further than the
//! limit the merge gate measures — a binary that does not link blocks every release. A second
//! driving of a rule the owning crate pins over a wider table is the first thing to go.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a file
//! but not remove one. `automod` declares it as an empty module, which runs no test; the next
//! change able to delete a file should delete it.
