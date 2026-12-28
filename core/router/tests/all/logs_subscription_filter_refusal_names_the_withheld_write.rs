// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty — the third of four drivings of ONE rule, after
//! `logs_subscription_probe_refusal_wording.rs`.
//!
//! What it held: what a `PutSubscriptionFilter` refusal SAYS when a document in force withheld the
//! test delivery, over the document that withheld it, the form of the role, and both vendors. What
//! it says is this service's own fixed text for the class — the delivery it could not make, closed
//! by the state of that kind of stream to check — which reports nothing of the decision behind it:
//! no session the write would have been made as, no action a grant would have to cover, no
//! destination resource and no account.
//!
//! Where that rule is asserted now:
//!
//! * `logs_subscription_filter_refusal_separates_grant_from_stream.rs` states that same sentence for
//!   every refusal of such a delivery, and checks it names nothing of the request or of state, over
//!   a role with no permissions at all, permissions stated inline and through an attached managed
//!   policy, the write on another stream, the batch sibling of the write, an action of another
//!   service, an explicit deny, the write itself, every action on every resource, and a role this
//!   service may not assume;
//! * `logs_subscription_filter_refusal_until_the_write_is_granted.rs` states it again over the
//!   grant being written while the configuration is retried;
//! * `logs_subscription_filter_test_delivery_authorization.rs` grades WHICH configurations the rule
//!   serves and refuses, and owns the harness and the wordings.
//!
//! One row of this suite is, with this retirement, asserted nowhere in this directory, and is
//! recorded here rather than implied to be covered: a session named from a role held under an IAM
//! path. It belongs in the table of the suite that grades what a refused configuration is answered,
//! where it is a row rather than new compiled scaffolding. (A `Deny` in the DESTINATION's own
//! resource policy is a row of the CloudWatch Logs crate's own
//! `subscription_filter_delivery_test_sentence.rs` table.)
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the link budget: a further driving of a
//! rule three suites already span is where that reach is bought most cheaply.
