// SPDX-License-Identifier: CC0-1.0

//! What the request that CREATES a Reachability Analyzer path stated, for the refusals this
//! front door words ahead of that operation's handler.
//!
//! Two of this surface's refusals are about the request as a WHOLE rather than about the one
//! member the framework's constraint walk reports:
//!
//! * a path names its destination by the resource at that end OR by the address the source
//!   reaches it at, so whether a request names one at all is a fact of two members together —
//!   and EC2 answers a request that names neither for the destination it is missing rather than
//!   for the form of the legacy address it did state
//!   ([`crate::state::NETWORK_INSIGHTS_PATH_DESTINATION_REQUIRED_MESSAGE`]);
//! * a port range a filter scopes an end by is a STRUCTURE, so a port of one outside the
//!   published range makes the RANGE the member whose value is wrong, and the refusal renders
//!   the whole range — including the end that is inside the bound, which the walk reports no
//!   violation for ([`crate::state::network_insights_filter_port_range_message`]).
//!
//! Both are read off the request's own parameter list here, where the request is at hand, and
//! read back where the framework asks this service to word a violation
//! ([`super::parameter_refusals`]) — which is handed the violations alone.
//!
//! # The invariant this rests on
//!
//! The same one [`super::resolution_order`] holds the resource a request names under: this
//! front door reads the request in front of dispatch, and the framework's sequence then builds
//! the input, walks it against the model's rules and asks the service to word any violation it
//! found without yielding (`smithy_server_runtime::run_operation_http`), so what is read back
//! belongs to the call being refused. The run about to serve a call CLEARS the slot
//! ([`forget_stated_path`]) before anything is read, and an empty slot — which is what every
//! other operation of this service leaves — words every refusal exactly as it was worded
//! before, never from another call's request.

use ::std::cell::RefCell;

use aws_smithy_runtime_api::http::Request as RtRequest;

/// The operation whose request this module reads: the one create of a Reachability Analyzer
/// path, named as its routing key names it.
const CREATE_NETWORK_INSIGHTS_PATH: &str = "CreateNetworkInsightsPath";

/// The request field naming the resource at the destination end of the path
/// (`CreateNetworkInsightsPathRequest$Destination`).
const DESTINATION_FIELD: &str = "Destination";

/// The request field naming the address the SOURCE reaches the destination at, inside the
/// filter scoping the path at its source (`PathRequestFilter$DestinationAddress`), as ec2Query
/// keys a member of a nested structure.
const FILTER_AT_SOURCE_DESTINATION_ADDRESS_FIELD: &str = "FilterAtSource.DestinationAddress";

/// The members one port range carries, as the model declares them
/// (`RequestFilterPortRange$FromPort` and `$ToPort`) and so as ec2Query keys them inside the
/// range.
const PORT_RANGE_ENDPOINT_FIELDS: [&str; 2] = ["FromPort", "ToPort"];

/// What one create of a path stated, as the refusals above read it.
#[derive(Debug, Clone)]
struct StatedPath {
    /// Whether the request names a destination for the path at all
    /// ([`crate::state::names_a_network_insights_path_destination`]).
    names_a_destination: bool,
    /// The two ends the request stated under each port range either filter scopes an end by, in
    /// the order [`crate::state::NETWORK_INSIGHTS_FILTER_PORT_RANGE_PATHS`] names the ranges.
    port_ranges: Vec<StatedPortRange>,
}

/// One such range: the range as the constraint walk paths it, and what the request stated under
/// each of its two ends — `None` for an end the request left out.
#[derive(Debug, Clone)]
struct StatedPortRange {
    path: &'static str,
    from_port: Option<String>,
    to_port: Option<String>,
}

thread_local! {
    /// The create this thread is answering, held from the read of the request until the call is
    /// answered — and `None` for every request that names another operation.
    static STATED_PATH: RefCell<Option<StatedPath>> = const { RefCell::new(None) };
}

/// Forget whatever create this thread may still hold, before a call is served.
pub fn forget_stated_path() {
    STATED_PATH.with(|slot| *slot.borrow_mut() = None);
}

/// Hold what `req` stated, for a request naming the create of a path.
///
/// `operation` is the operation's own name, which is the routing key the request named and only
/// for a key the routing table serves, so nothing here can be reached by a value the body chose.
pub fn reading_path_request(operation: &str, req: &RtRequest) {
    if operation != CREATE_NETWORK_INSIGHTS_PATH {
        return;
    }
    // The one reading of an ec2Query parameter list this front door's gates share, under the
    // bound they all read it with ([`super::request_parameters`]).
    let fields: Vec<(String, String)> = super::request_parameters::request_parameters(
        req,
        super::request_parameters::MAX_PARAMETERS_READ,
    )
    .map(|(name, value)| (name.into_owned(), value.into_owned()))
    .collect();
    // A field is matched without regard to case, the way this front door reads every request
    // key, and a field stated with no value at all states no PORT.
    let stated = |field: &str| {
        fields
            .iter()
            .find(|(name, value)| name.eq_ignore_ascii_case(field) && !value.is_empty())
            .map(|(_, value)| value.clone())
    };
    // Whether the request INCLUDES a field at all, which is what the destination requirement is
    // about: a parameter carried with a value nothing can be made of is that parameter's own
    // refusal, not a destination the request never named. The value under it decides nothing
    // here, so the one reading of the requirement is asked with the member as PRESENT.
    let includes = |field: &str| {
        fields
            .iter()
            .any(|(name, _)| name.eq_ignore_ascii_case(field))
    };
    let names_a_destination = crate::state::names_a_network_insights_path_destination(
        includes(DESTINATION_FIELD).then_some(""),
        includes(FILTER_AT_SOURCE_DESTINATION_ADDRESS_FIELD).then_some(""),
    );
    let [from_port_field, to_port_field] = PORT_RANGE_ENDPOINT_FIELDS;
    let port_ranges = crate::state::NETWORK_INSIGHTS_FILTER_PORT_RANGE_PATHS
        .iter()
        .map(|path| {
            // The walk paths a member in lowerCamel while ec2Query keys it as the model declares
            // it, so the field this range's ends arrive under is the declared spelling of the
            // very path the refusal is worded from ([`crate::state::declared_member_name`]).
            let declared = crate::state::declared_member_name(path);
            StatedPortRange {
                path,
                from_port: stated(&format!("{declared}.{from_port_field}")),
                to_port: stated(&format!("{declared}.{to_port_field}")),
            }
        })
        .collect();
    let held = StatedPath {
        names_a_destination,
        port_ranges,
    };
    STATED_PATH.with(|slot| *slot.borrow_mut() = Some(held));
}

/// Whether the call this thread is answering is a create of a path that names NO destination —
/// `false` for every request that names one, and for every call this module holds nothing for.
pub fn names_no_destination() -> bool {
    STATED_PATH.with(|slot| {
        slot.borrow()
            .as_ref()
            .is_some_and(|stated| !stated.names_a_destination)
    })
}

/// The two ends the request stated under the port range `path` names, as the walk paths that
/// range — `None` when this module holds no create for the call being answered, which leaves the
/// refusal worded from the violation alone.
pub fn stated_port_range(path: &str) -> Option<(Option<String>, Option<String>)> {
    STATED_PATH.with(|slot| {
        let held = slot.borrow();
        let range = held
            .as_ref()?
            .port_ranges
            .iter()
            .find(|range| range.path == path)?;
        Some((range.from_port.clone(), range.to_port.clone()))
    })
}
