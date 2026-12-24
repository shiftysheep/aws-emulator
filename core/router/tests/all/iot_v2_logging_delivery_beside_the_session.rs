// SPDX-License-Identifier: CC0-1.0

//! Merged suite, intentionally empty: every rule it read is now read by the sibling that holds
//! the rest of the same subject, `iot_v2_logging_delivers_broker_session_entries`.
//!
//! It read WHERE a V2 logging delivery happens relative to the session it is about — that the
//! service-owned group `AWSIotLogsV2` is there as soon as an account configures logging and
//! before any session has made an event to log, that options which disable every log turn
//! nothing on, and that the broker answers every packet of a session itself however many
//! entries that session owes, one exchange at a time or a burst of publications at once. The
//! sibling drives the same two services over the same real MQTT sessions and now carries each of
//! those legs: the group's existence before any session and the account configured with every log
//! disabled are read in `the_kill_switch_suspends_delivery_and_clearing_it_resumes_it`, and the
//! burst, whose publications are each answered by the broker and each delivered as its own entry,
//! in `a_configured_account_gets_its_brokers_session_events_in_the_service_owned_group`. Every
//! session there is still driven packet by packet, so a delivery made inside a session rather
//! than beside it stalls that suite exactly as it stalled this one.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the link budget the merge gate holds
//! it to: a second harness over the same two services, driving the same wire, is code that
//! budget pays for twice.
