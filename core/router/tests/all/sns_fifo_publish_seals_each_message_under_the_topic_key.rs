// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving, over the mounted service set, of a rule its
//! own sibling and the owning crate both pin, kept because `automod` declares one module per
//! `.rs` file under `tests/all/`.
//!
//! What it held: a publish to a FIFO topic encrypted with a customer managed KMS key — a data
//! key is generated only under a symmetric encryption key, so a FIFO topic on a key of any other
//! kind takes no message, the subscribed FIFO queue receives nothing and the topic's ordering
//! state is not spent.
//!
//! Who holds that rule now: `sns_publish_refuses_a_topic_key_that_seals_no_data_key` beside this
//! file, which asserts the same rule — the same key specs and usages, the same forms the topic
//! names its key by, and the same relayed KMS sentence — over standard topics; the SNS crate's
//! own `topic_encryption_key_state` (which mounts KMS on the same engine) pins that the key's
//! KIND and its STATE are judged by one resolution of the topic's own key at publish time; and
//! that crate's `fifo_message_deduplication` and `fifo_pairing_and_subscribe_conflicts` pin what
//! a FIFO topic's sequence run and deduplication window spend, which is the dimension this
//! driving added.
//!
//! Why it is empty: this one test target links every service crate of the workspace, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release. A second driving of a rule
//! a sibling already pins over a wider table is where that reach is bought most cheaply. It
//! asserts nothing, on purpose.
