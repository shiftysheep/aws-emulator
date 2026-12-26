// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: every rule it read is pinned, over a WIDER table,
//! by the sibling named below and by the crate that owns each single-service half.
//!
//! It drove the tag-driven discovery of one of the account's own hosted zones and the
//! sending identity of that zone's apex: `ListHostedZones` enumerating each zone once
//! across its `Marker`/`NextMarker` pages at whatever page size the caller asks for and
//! reporting the `Config/PrivateZone` flag the zone was created with,
//! `ListTagsForResource('hostedzone', <id>)` reporting exactly the tag map the last
//! `ChangeTagsForResource` batch left, and the apex of the public zone a selector tag marks
//! reporting itself verified for sending once the verification the clock owes it is due.
//!
//! Where each half is read now:
//!
//! * the cross-service composition — pages the zones, keeps the public ones, selects by tag,
//!   and sends from the apex — is `ses_sending_switch_gates_sends_from_a_tag_discovered_domain.rs`
//!   beside it, whose rows span the same dimensions (the zone's labels and case, how many
//!   tags it carries and whether the selector is among them, public against private, and the
//!   page size) and go further: the identity is recorded through EITHER SES API, and the
//!   configuration set that gates the send is driven on top;
//! * the pagination and tag projection on their own are Route 53's, read in the crate that
//!   owns them:
//!   `services/service-com-amazonaws-route53-awsdnsv20130401/tests/all/tag_driven_zone_discovery.rs`
//!   (the paged enumeration, the private flag and the tags read back together) and
//!   `.../tests/all/resource_tags.rs` (a key new, edited, removed, and both added and removed
//!   in one batch), whose test target links that crate alone.
//!
//! Why it is empty: this crate's one integration-test target links every service crate and
//! every suite of this directory, and the x86-64 release refuses to link a binary whose code
//! reaches further than the limit the merge gate measures — a binary that does not link
//! blocks every release. A row already spanned by a target that CAN carry it is where that
//! reach is bought most cheaply. The file itself stays because `automod` declares one module
//! per `.rs` file under `tests/all/` and this target refuses a file it cannot declare.
