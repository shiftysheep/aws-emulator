// SPDX-License-Identifier: CC0-1.0

//! The PRECISION an instant leaves this service at: ISO 8601 UTC with exactly three
//! fractional-second digits and a `Z` zone.
//!
//! # The rule
//!
//! EC2 renders every timestamp member of a response — the instant a volume was created, the
//! instant a snapshot was started and the instant it completed, the instant an image was
//! deprecated — in the fixed-width millisecond form `YYYY-MM-DDTHH:MM:SS.mmmZ`: three
//! fractional digits, always three, and never a numeric zone offset. It is the form the API
//! Reference states for every one of those members it gives an example of (`DescribeSnapshots`'
//! `start-time` filter: "2013-09-15T17:15:20.000Z"; `DescribeImages`' deprecation filter: "the
//! UTC time zone (YYYY-MM-DDThh:mm:ss.sssZ), for example, 2023-09-29T11:04:43.305Z"), and it
//! is what a client re-parsing, comparing or sorting the text with a fixed-width reader
//! expects. The INSTANT is whatever the clock read; its WIDTH on the wire is a property of the
//! service's rendering, so it is the same for every member and every operation.
//!
//! # The gap this closes
//!
//! No timestamp shape of this model declares a `@timestampFormat`
//! (`smithy_query(query="shape",shape="DateTime,MillisecondDateTime")` answers a bare
//! `timestamp` for both), so the framework renders every one of them in the query protocols'
//! default `date-time` form, which it writes by handing the value to `aws_smithy_types`' own
//! RFC-3339 formatter (`vendor/smithy-schema-server/src/xml.rs`'s `write_timestamp`). That
//! formatter prints whatever fractional precision the value happens to carry, with its
//! trailing zeros removed — so an instant read from the clock leaves as `…:53.257038Z`, one
//! that landed on a whole millisecond as `…:53.257Z`, and one that landed on a whole second
//! with no fractional component at all. Three widths, none of them EC2's.
//!
//! Nothing of the rendering itself is written here: the width this service answers is stated
//! by rendering its responses through the shared walk that applies one
//! ([`service_common::date_time_json`], reached the way the sibling rendering gaps of this
//! protocol family are — the fractional part of a floating-point member
//! ([`service_common::query_decimal_floats`]) and, for a service that serves its operations
//! from a table rather than rendering its own envelope,
//! [`service_common::query_millisecond_timestamps`]). That walk re-enters a structure, a list
//! and a map, so the width reaches a member at any depth; a member that declares a format of
//! its own keeps the model's, and an instant the formatter cannot express keeps the codec's
//! rendering, so no member is ever dropped.
//!
//! # Which operations
//!
//! EVERY operation of this service, because the rendering is applied where this service writes
//! a success body — [`super::Ec2QueryEnvelope::serialize_output`], the one seam every response
//! it renders passes through. An operation whose response carries no timestamp pays nothing
//! for it: the walk reaches no timestamp leaf. A modelled ERROR shape is outside it — every
//! fault of this model carries a code and a message and no instant at all — and so is a member
//! a handler reports as a STRING (a filter value, an image's `creationDate`), which is text
//! this service already writes in the form EC2 words it in.

use aws_smithy_schema::serde::SerializableStruct;
use aws_smithy_types::DateTime;
use service_common::date_time_json::{
    date_time_text_with, DateTimeMembers, DateTimes, FractionalSeconds,
};

/// The TEXT this service reports the instant `at` as — the millisecond form above — or `None`
/// for an instant that form cannot be written in (one outside the calendar the formatter
/// covers).
///
/// The wire rendering is applied by the walk [`in_this_services_precision`] hands the codec, so
/// nothing writes this text to the wire itself. It is public because a FILTER value is compared
/// against the instant as the caller was shown it
/// (`crate::state::filter_timestamp_values`), and a filter that compared against another
/// rendering would refuse to select the resource whose reported instant the caller read off an
/// earlier response.
#[must_use]
pub fn reported_instant_text(at: DateTime) -> Option<String> {
    date_time_text_with(&at, FractionalSeconds::Milliseconds)
}

/// `output` serialized with every instant it reports rendered in the millisecond form this
/// service reports one in.
///
/// Every timestamp member is covered ([`DateTimeMembers::Every`]): no shape of this model
/// declares a second timestamp form, so there is no member to hold back.
pub fn in_this_services_precision(output: &dyn SerializableStruct) -> DateTimes<'_> {
    DateTimes::at(
        output,
        DateTimeMembers::Every,
        FractionalSeconds::Milliseconds,
    )
}
