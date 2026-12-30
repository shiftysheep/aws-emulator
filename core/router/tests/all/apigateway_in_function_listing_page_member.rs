// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving of the page-member rule, which the crate that
//! OWNS the collections pins over a wider table.
//!
//! What it held: an SDK client running INSIDE a function reading the page member of an API
//! Gateway REST control-plane listing — a `boto3` handler whose calls are signed as its
//! execution-role session, listing an api's deployments, authorizers, request validators,
//! models and resources and the account's own apis, across three beats, so that an indexed read
//! of the member resolved at every count the collection passes through.
//!
//! Where the rule is read now, over MORE rows than this file drove:
//! `services/service-com-amazonaws-apigateway-backplanecontrolservice/tests/all/\
//! collection_member_always_present.rs` reads the member once for EVERY collection that service
//! publishes and, for one of them, at every count the collection passes through crossed with
//! every page size and every cursor of the sequence; `.../collection_empty_page_member.rs` and
//! `.../emptied_collection_page_member.rs` read the empty-collection half of it, and
//! `.../base_path_mapping_empty_page_envelope.rs` the one answer that carries no member at all.
//! Each drives the real `restJson1` wire path, which is the answer an SDK parses, so the rule
//! this file asserted is asserted there.
//!
//! What is knowingly given up, stated plainly rather than claimed away: the READER — a real SDK
//! client, inside a function, indexing the member rather than a test reading the wire body — and
//! with it the only row in which the listing follows a management call the execution role did
//! not cover. What that reader adds is a second spelling of the same answer; the answer itself
//! is what the suites above pin.
//!
//! Why the file is empty rather than absent: this crate's one integration-test target links
//! every service crate of the workspace and every suite of this directory, and the merge gate
//! refuses a fix while that binary's code reaches further than the x86-64 link limit — a binary
//! that does not link blocks every release. A second driving of a rule the owning crate already
//! pins, through the heaviest harness in this directory (a language runtime, an SDK and a
//! five-service router per row), is where that reach is bought most cheaply, exactly the trade
//! the sibling husks of this directory record. The file itself stays only because the fixer tool
//! set that wrote it can write a file but not remove one; `automod` declares it as an empty
//! module, which runs no test. The next change able to delete a path should delete it.
