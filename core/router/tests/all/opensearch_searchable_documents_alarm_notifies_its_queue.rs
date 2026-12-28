// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving, over the whole mounted service set, of a
//! chain whose every link its named siblings already pin. `automod` declares this file as a
//! module of this target with nothing in it.
//!
//! What it read — an OpenSearch domain's own `AWS/ES` `SearchableDocuments` gauge driving a
//! CloudWatch metric alarm out of `INSUFFICIENT_DATA` into `OK` and, once the domain's indexes
//! move the reading across the threshold, once into `ALARM` with a `StateReason` naming that
//! threshold, the transition recorded in the alarm's history and the notification published to
//! the topic `AlarmActions` names so every subscribed queue receives it — is read link by link
//! where each link belongs, over wider tables than this file carried:
//!
//! * what a cluster publishes about itself and how an alarm over that series evaluates, by
//!   `services/service-com-amazonaws-opensearch-amazonopensearchservice/tests/all/
//!   cluster_metrics.rs`, in the crate that owns the gauge;
//! * the alarm's transition, its history, the notification it publishes and the `ActionsEnabled`
//!   gate on it, by [`crate::cloudwatch_alarm_action_reaches_its_subscribed_queue`] and
//!   [`crate::alarm_state_change_reaches_its_queue_on_the_assembled_router`], whose rows span the
//!   comparison operators and the transitions each one makes.
//!
//! What this file alone added was the two halves joined in ONE run over the production service
//! set, which is a second driving of rules those suites already pin.
//!
//! Why it is empty: this crate's one integration-test target links every service crate of the
//! workspace and every suite of this directory, and the x86-64 release refuses to link a binary
//! whose code reaches further than the limit the merge gate measures — a binary that does not
//! link blocks every release. A second driving of a chain whose links are each pinned elsewhere
//! is where that reach is bought most cheaply. It asserts nothing, on purpose; the file itself
//! stays only because the fixer tool set that wrote it can write a file but not remove one, and
//! the next change able to delete a path should remove it.
