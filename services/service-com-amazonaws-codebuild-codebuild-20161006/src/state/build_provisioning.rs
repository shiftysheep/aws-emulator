// SPDX-License-Identifier: CC0-1.0

//! WHO waits out the span a build this service is still PROVISIONING takes: the CLIENT, by
//! reading the build again, and nothing in this process.
//!
//! # The rule this module states
//!
//! A build is announced in a transient state and reaches its outcome by itself; the only way a
//! client learns what it came to is to READ it back, which is why `BatchGetBuilds` is the
//! operation every waiter polls. This emulator compresses the bring-up every build walks before
//! its first command runs — `SUBMITTED`, `QUEUED`, `PROVISIONING` — into one span
//! ([`super::BUILD_SETTLE_MILLIS`]) and records the instant it falls due on the build itself
//! ([`super::StoredBuild::settle_due_millis`]), so the transition is owed to the clock and to
//! nothing else.
//!
//! RULE: that due instant is READ, never SLEPT FOR. Every call that reports on a build
//! materialises what the clock owes it by the instant the report is served
//! ([`super::settle_due_builds`]) and answers from the record as it stands — both sides of the
//! transition, the transient state until the instant falls due and the settled one from the
//! first report taken after it. A reader that waited the remainder of the span out before
//! answering would report the settled state to the FIRST read a client takes, and a window the
//! next request out-waits is indistinguishable from none at all: the `IN_PROGRESS` CodeBuild
//! answers such a read would never be on the wire, and a client that polls until a build leaves
//! it — or that acts on the build while it is still coming up — would read a different sequence
//! from this emulator than from CodeBuild.
//!
//! So the client polls, exactly as it does against CodeBuild, and the span is short enough
//! ([`super::BUILD_SETTLE_MILLIS`]) that such a poll loop converges in a round or two. The
//! time a build's own commands state they take is not a bring-up and is not this span: the
//! build is readable throughout, walking the phases it has reached
//! ([`super::ExecutingRun`]).
//!
//! Nothing is implemented here: the rule is a rule ABOUT the reporting operations, which hold
//! it by reading the stored instant rather than by waiting for it.
