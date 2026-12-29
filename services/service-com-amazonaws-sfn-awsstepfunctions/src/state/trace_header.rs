// SPDX-License-Identifier: CC0-1.0

//! The X-RAY TRACE HEADER a start carries: where a supplied one is read from, what the
//! run is associated with, and the modelled bound a supplied one is held to.
//!
//! The member is `traceHeader`, whose own documentation names both sources a caller may
//! supply it through and which of them wins, and the shape it targets
//! (`smithy_query(query="shape",shape="TraceHeader")`, len 0..256 with the pattern
//! `^\p{ASCII}*$`) is what a supplied value is judged against — in WHICHEVER source
//! carried it, because the constraints belong to the member and not to a binding.

/// The HTTP header an X-Ray trace header is passed in.
///
/// From `traceHeader`'s own documentation: "For X-Ray traces, all Amazon Web Services
/// services use the X-Amzn-Trace-Id header from the HTTP request."
pub const TRACE_HEADER_HEADER: &str = "x-amzn-trace-id";

/// The most characters a `traceHeader` may carry: the modelled `TraceHeader` shape's own
/// bound (len 0..256, pattern `^\p{ASCII}*$`).
pub const MAX_TRACE_HEADER_CHARS: usize = 256;

/// The trace header the request's own HTTP header carries, as the text it holds; `None`
/// for a request that sent none, or that sent bytes this service cannot read as text.
///
/// Every byte a header value can be read as text from is ASCII, so the modelled
/// `@pattern` holds for every value this reader answers with and the only modelled
/// constraint such a value can break is the length maximum
/// ([`supplied_trace_header_refusal`]).
fn header_trace_header(parts: &::http::request::Parts) -> Option<&str> {
    parts
        .headers
        .get(TRACE_HEADER_HEADER)
        .and_then(|value| value.to_str().ok())
}

/// The whole message a trace header outside the modelled `TraceHeader` constraints is
/// refused with, or `None` for a request whose header is inside them (and for one that
/// carries none).
///
/// A value a caller supplies for `traceHeader` is held to that member's modelled
/// constraints whichever source carried it: the centralized walk judges the one the
/// request BODY sent, and the one its HTTP header sent — the source the member's
/// documentation names as preferred — is judged here, because no modelled member binding
/// carries it to the walk. The clause states the submitted value and the requirement the
/// framework words for that bound, inside the framework's own envelope
/// ([`::service_common::validation_message`], the one home of both), and names no member
/// path, since the value arrived in a header rather than at a member of the input shape.
pub fn supplied_trace_header_refusal(parts: &::http::request::Parts) -> Option<String> {
    let supplied = header_trace_header(parts)?;
    if supplied.chars().count() <= MAX_TRACE_HEADER_CHARS {
        return None;
    }
    let clause = format!(
        "Value {supplied} failed to satisfy constraint: {}",
        ::service_common::validation_message::requirement(
            // The bound as the framework states one, which is what its requirement
            // sentence names.
            ::aws_smithy_schema_server::ViolationKind::MaxLength(
                i64::try_from(MAX_TRACE_HEADER_CHARS).unwrap_or(i64::MAX),
            ),
        )
    );
    Some(
        ::service_common::validation_message::envelope_over(::std::slice::from_ref(&clause))
            .unwrap_or(clause),
    )
}

/// The trace header an execution carries, given the one its request body supplied.
///
/// From `traceHeader`'s own documentation, on `StartExecution` and
/// `StartSyncExecution` alike: "Using the header is the preferred mechanism to
/// identify a trace. StartExecution and StartSyncExecution API operations can also
/// use traceHeader from the body of the request payload. If both sources are
/// provided, Step Functions will use the header value (preferred) over the value in
/// the request body."
///
/// A header past the modelled bound never reaches here — a start carrying one is refused
/// ([`supplied_trace_header_refusal`]) before any execution is recorded — and the filter
/// stands so that nothing this service REPORTS through the modelled member can sit
/// outside the shape that member is reported through, whatever a caller sends.
pub fn effective_trace_header(
    parts: &::http::request::Parts,
    from_body: Option<String>,
) -> Option<String> {
    header_trace_header(parts)
        .filter(|value| value.chars().count() <= MAX_TRACE_HEADER_CHARS)
        .map(str::to_string)
        .or(from_body)
}

/// The tracing header the execution a start creates is ASSOCIATED with, and the one
/// value every report of that execution carries — for a run that belongs to a trace at
/// all ([`recorded_trace_header`], which is what a start records).
///
/// Every traced execution belongs to ONE trace chain: the chain the caller named, where the
/// start supplied a header in X-Ray's own form
/// ([`::service_common::xray_trace::tracing_header`] — the one reading of that form this
/// workspace has), and a chain STARTED for the run where the caller named none. A start
/// that sent no header, sent the empty value the modelled `TraceHeader` (len 0..256)
/// admits, or sent text naming no chain at all has named none, so what is reported is
/// never empty and a reader can always take the run's chain back out of it.
///
/// The sampling decision is the caller's where its header took one — a decision a client
/// takes travels the whole chain — and otherwise the one the run is recorded under:
/// `recorded` is whether the configuration this run was started with has X-Ray tracing
/// enabled ([`super::reported_tracing_configuration`]).
///
/// The chain named here is the chain the run's own segment is recorded under
/// ([`super::xray_tracing`]), which is what makes the reported header the correlation it
/// exists for: the trace the header names is the trace the run's work is in.
pub fn associated_trace_header(
    parts: &::http::request::Parts,
    from_body: Option<String>,
    recorded: bool,
    started: std::time::SystemTime,
) -> String {
    let supplied = effective_trace_header(parts, from_body);
    if let Some(named) = supplied
        .as_deref()
        .and_then(::service_common::xray_trace::tracing_header)
    {
        return named.to_string();
    }
    let sampled = supplied
        .as_deref()
        .and_then(::service_common::xray_trace::sampling_decision)
        .unwrap_or(recorded);
    started_chain_header(
        &::service_common::xray_trace::mint_trace_id(started),
        sampled,
    )
}

/// The trace header the execution a start creates RECORDS, and so the one every report
/// of that execution carries — or `None` for a run that belongs to no trace at all.
///
/// `traceHeader` is an OPTIONAL member of every report of an execution
/// (`smithy_query(query="operation",operation="DescribeExecution,StartSyncExecution")`),
/// and what it reports is the trace the run is correlated by: a run correlated by none
/// has no value for it to carry, so the member is absent rather than naming a trace no
/// segment belongs to. A run HAS one when the configuration it ran under records it at
/// X-Ray (`recorded`, [`super::reported_tracing_configuration`]) — the state machine then
/// tracing the runs it is asked about ([`super::xray_tracing`]) — or when the start was
/// GIVEN a tracing context, the caller's own chain travelling with the run it was handed
/// to whatever the state machine is configured for. Only a start that was given NO value
/// for the member, in neither source it may arrive through, was given no context: the
/// modelled `TraceHeader` admits every string of 0..256 ASCII characters, the empty one
/// included, so a start that supplies one has supplied a value whatever its length, and
/// the run it starts is correlated by a trace exactly as one given text that names no
/// chain is.
///
/// The value itself, for a run that has one, is the chain the run belongs to
/// ([`associated_trace_header`]), which is never empty — so a value naming no chain, of
/// whatever length, is reported as the chain started for the run rather than echoed into
/// a member a reader can take no trace out of.
pub fn recorded_trace_header(
    parts: &::http::request::Parts,
    from_body: Option<String>,
    recorded: bool,
    started: std::time::SystemTime,
) -> Option<String> {
    let supplied = effective_trace_header(parts, from_body.clone()).is_some();
    (recorded || supplied)
        .then(|| associated_trace_header(parts, from_body, recorded, started))
}

/// The tracing header of a chain this service STARTED: the chain's own trace id and the
/// sampling decision it was started under, in the fields X-Ray writes them in.
///
/// A chain that begins here names no parent span, which is what tells it apart from the
/// header a HOP of an existing chain stamps
/// ([`::service_common::xray_trace::stamped_tracing_header`]): the run is the beginning of
/// the chain, so no earlier span's work is its parent.
fn started_chain_header(root: &str, sampled: bool) -> String {
    let decision = u8::from(sampled);
    format!("Root={root};Sampled={decision}")
}
