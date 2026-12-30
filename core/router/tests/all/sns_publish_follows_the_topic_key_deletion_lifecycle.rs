// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving, over the mounted service set, of a rule the
//! owning crate already pins, kept because `automod` declares one module per `.rs` file under
//! `tests/all/`.
//!
//! What it held: a publish to a topic encrypted with a customer managed KMS key followed through
//! the whole of that key's deletion lifecycle — scheduled for deletion, the deletion canceled,
//! the key enabled again — with each publish refused in the class KMS answered for the key's
//! state and the refusal carrying KMS's own sentence.
//!
//! Who holds that rule now: the SNS crate's own `topic_encryption_key_state`, which mounts KMS on
//! the same engine and holds the single-shot rows of the same rule — a key that is merely
//! disabled refused `KMSDisabled` and enabled again by a client, a key whose deletion is
//! scheduled refused `KMSInvalidState`, each with KMS's own sentence and the metadata block an
//! AWS error carries — beside `topic_key_resolution_at_publish`, which spans the identifiers a
//! topic may name its key by. The three KMS calls that move one key between those states are
//! that service's own, pinned in the KMS crate.
//!
//! Why it is empty: this one test target links every service crate of the workspace, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release. A second driving of a rule
//! a sibling already pins over a wider table is where that reach is bought most cheaply. It
//! asserts nothing, on purpose.
