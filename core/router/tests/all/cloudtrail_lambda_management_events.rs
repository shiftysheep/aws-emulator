// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving of ONE rule, whose wider table the sibling
//! beside it carries and whose service-side half the owning crate pins.
//!
//! What it held: an AWS Lambda control-plane call read back out of CloudTrail event history
//! through `LookupEvents`, with the `Invoke` calls of the same window as the control.
//!
//! The rule it stated — every management call an account's services serve is recorded in that
//! Region's event history and reported by `LookupEvents` whether or not a trail exists, each
//! record carrying the call's own `eventName`, the serving service's `eventSource`, the
//! `eventCategory` `Management`, `readOnly` from the operation's own semantics and the members
//! the request carried as `requestParameters`, while a call on the CONTENTS of a resource is a
//! data event and is in none of the lookup's pages — is stated by
//! [`crate::cloudtrail_s3_management_events`] beside it and driven there over a WIDER table: a
//! create and a delete of the resource itself, a configuration write and the read of what it
//! wrote, a read of the resource's own placement, two listings, and two REFUSED calls of
//! different fault shapes (which this file had no row for), with the data-plane calls of the
//! same window as the same control, every page of the lookup paged to exhaustion.
//!
//! The Lambda-side half — WHICH of that service's operations are recorded, with which
//! read/write class, and what a record withholds — is the owning crate's own
//! `services/service-com-amazonaws-lambda-awsgirapiservice/tests/all/management_event_recording.rs`,
//! which this file's own header already named as its other half. So no fact of the channel is
//! unasserted now; what is gone is a second driving of it over one more serving service.
//!
//! Why it is empty: this crate's one integration-test target links every service crate of the
//! workspace, and the x86-64 release refuses to link a binary whose code reaches further than
//! the limit the merge gate measures — a binary that does not link blocks every release, and
//! the gate refuses every fix while it is over. A second driving of a rule a sibling already
//! pins over a wider table is where that reach is bought most cheaply.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test; the
//! next change able to delete a file should delete it.
