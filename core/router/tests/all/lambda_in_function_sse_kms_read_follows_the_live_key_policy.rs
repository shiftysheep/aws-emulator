// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving of a rule its neighbours pin over wider tables.
//!
//! What it held: an in-function Amazon S3 read of an SSE-KMS object, decided afresh against the
//! key policy in force at the moment of the read — one function on one role reading objects sealed
//! under two keys, with a `PutKeyPolicy` denying the decrypt on neither key, on each in turn, on
//! both, and then on neither again, asserting at every phase what the running handler reported,
//! that the object's own metadata still named the key it was sealed under, and that a principal
//! the deny did not name was still served the exact bytes.
//!
//! Every axis of that rule is driven by a neighbour, and each over more rows than this file held:
//!
//! * the DECISION itself — which authority an SSE-KMS read is decided by, an explicit deny beside
//!   an allow among them, scoped by key, by object and by service path — by the owning crate's own
//!   `services/service-com-amazonaws-s3-amazons3/tests/all/sse_kms_decrypt_authorization.rs`,
//!   which tables the authority asked, the kind of caller, the condition a statement is scoped by
//!   and the object's own encryption;
//! * the LIFECYCLE a client operates — a readable object made unreadable by a later key policy and
//!   readable again by the next one — and the PRINCIPAL scope of such a deny, by
//!   `lambda_in_function_sse_kms_read_follows_live_key_policy` beside it, whose rule is that same
//!   "each read is decided afresh, so lifting the deny serves the very next invocation", observed
//!   across three sessions of two roles at once;
//! * WHICH documents reach a function's own session, each key carrying the document it was created
//!   with, by `lambda_runtime_sdk_reads_an_sse_kms_object`; and a handler's OWN `kms:Decrypt` by
//!   `lambda_in_function_kms_grant_and_key_policy`.
//!
//! So nothing it asserted is unasserted now.
//!
//! It is retired rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget the
//! merge gate measures — a binary that does not link blocks every release. A second driving of a
//! rule the owning crates pin over wider tables is the first thing to go, which is why the rest of
//! this directory's husks were made the same way.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a file
//! but not remove one. `automod` declares it as an empty module, which runs no test; the next
//! change able to delete a file should delete it.
