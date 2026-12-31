// SPDX-License-Identifier: CC0-1.0

//! Why this service publishes no CloudTrail DATA events: the classification half of its
//! audit leg, recorded here so the answer is not re-derived the next time an operation is
//! added.
//!
//! CloudTrail classes the calls of an account in two. A MANAGEMENT event is recorded in the
//! account's event history, where `LookupEvents` reports it, whether or not a trail exists
//! and whether the call changed anything or only read. A DATA event is never event history:
//! the only sink for one is the bucket of each trail whose event selectors admit it, and such
//! a selector admits it by naming the TYPE of the resource the call acted on
//! (`resources.type`).
//!
//! The resource types a `resources.type` condition may name are a closed, documented set —
//! CloudTrail's own `AdvancedFieldSelector` catalog, held in
//! `service-com-amazonaws-cloudtrail-cloudtrail-20131101` — and that set declares no type for
//! this service. So no selector of any trail could admit a data event of this service, and
//! classing one of its calls that way would record that call NOWHERE: absent from event
//! history by the class, and delivered to no trail for want of a type to select it by. That
//! is the opposite of what an audit leg is for.
//!
//! Every call this service serves is therefore recorded as a management event of
//! `nova-act.amazonaws.com` ([`super::management_events`]), the read-only ones included —
//! event history holds the management calls of a service whether or not a trail exists, and
//! `readOnly` is what tells a read from a write inside it. A later change that does publish a
//! data event of this service has to name the resource type a trail selects it by, in this
//! module, and wire it through
//! `service_common::audited_operation::AuditedTable::serves_data_event`.
