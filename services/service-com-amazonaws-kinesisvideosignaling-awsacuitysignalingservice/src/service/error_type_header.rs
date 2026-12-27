// SPDX-License-Identifier: CC0-1.0

//! WHAT the `x-amzn-errortype` response header of this signaling endpoint carries, and what it
//! does NOT.
//!
//! A `restJson1` client resolves a failure's error SHAPE from that header, and `restJson1`
//! defines its value as the shape's bare NAME — no namespace before it and no locator suffix
//! after it:
//!
//! ```text
//! HTTP/1.1 400 Bad Request
//! x-amzn-errortype: InvalidArgumentException
//!
//! {"message":"Invalid request body"}
//! ```
//!
//! That is what the framework's renderers write at every layer of this endpoint — an
//! operation's modelled error, the shared validator's refusal of a body
//! ([`super::body_rejection`]), this service's wording for a refusal the framework raised
//! ([`super::EmulatedService::override_refusal`]), a routing failure, and a transport failure
//! detected up front — and this crate appends nothing to it and rewrites it at no layer.
//!
//! This is written down because the question has been asked of this service and the model
//! states no serialized form for the header at all: a replay of this endpoint's recorded
//! refusals reports the header's recorded value only as a SHAPE, never as a value, so anything
//! appended to the name here would be an invented wire fact rather than an emulated one — and
//! a client that reads the header verbatim to classify the failure (a non-SDK HTTP client, a
//! proxy, a log-based alarm, SDK code comparing the header to an expected code) would match it
//! against no modelled error and handle a precisely-classifiable refusal as an unknown fault.
//!
//! A success names no shape, so it carries no such header at all: the header belongs to the
//! RESPONSE and to no modelled shape, so no handler of this service sets it.
//!
//! WHICH error the header names is therefore the one question about it this crate answers, and
//! [`super::error_type_locator`] is where it is answered: the layer that RAISED the failure
//! owns the identity named there. Nothing about the header is decided in this module; it is the
//! signpost to the one that decides it, so a reader who comes here for the question finds where
//! it is answered.
