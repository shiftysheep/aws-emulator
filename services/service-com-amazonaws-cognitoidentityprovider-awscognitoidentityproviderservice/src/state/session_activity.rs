// SPDX-License-Identifier: CC0-1.0

//! What the request behind a session's most recent ACTIVITY was made from: the device it
//! was made with, the address it came from, and the place that address resolves to.
//!
//! A session listing reports those three signals beside the session's own ids and instants:
//! `DeviceType` is "a description of the device associated with the most recent activity on
//! the session, derived from the parsed user agent (operating system and browser or app)",
//! `LastIPAddress` is "the IP address associated with the most recent activity on the
//! session" and `LastLocation` is "the geographic location of the most recent activity on
//! the session, derived from the IP address" (`SessionDescriptionType` in this service's
//! model). Each is a property of a REQUEST rather than of the stored session, so it is read
//! off the request that performs the activity and recorded with it — "Amazon Cognito
//! overwrites this value on each sign-in, refresh, and rotation" (the same shape), which is
//! exactly the generations a token session's records are written by.
//!
//! A signal the request carries nothing to derive is reported as the fallback the model
//! documents for it ([`UNKNOWN_SESSION_SIGNAL`]) rather than left out: the members describe
//! where and from what a session is active, and a reader that filters or alerts on them has
//! to find them on every active session.

use super::*;

/// What a session signal this service could not derive is reported as: the device
/// description "can be `unknown`" and the location's country "can be `unknown` if geo-IP
/// resolution fails" (`SessionDescriptionType.DeviceType` and `SessionLocationType.Country`
/// in this service's model), so the one literal those members name is what an underivable
/// signal carries.
pub const UNKNOWN_SESSION_SIGNAL: &str = "unknown";

/// The header a request names the client it was made with in, which the device description
/// is parsed from.
pub const USER_AGENT_HEADER: &str = "user-agent";

/// The longest a device description is: `SessionDeviceType` is modelled with a maximum
/// length of 1024 (`smithy_query(query="shape",shape="SessionDeviceType")`), and an agent
/// is text a caller writes, so a description derived from one is held to it.
const MAX_DEVICE_DESCRIPTION_LENGTH: usize = 1024;

/// What one request observed about the session it acted on.
///
/// Read off the request itself rather than off a member it carries: both are facts of the
/// call that reached this service, the same way a device record reads where its
/// registration came from ([`DeviceOrigin`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionActivity {
    /// The device the request was made with, as `SessionDescriptionType.DeviceType`
    /// describes it ([`device_description`]).
    pub device_type: String,
    /// The address the request came from, which `SessionDescriptionType.LastIPAddress`
    /// reports ([`request_source_address`], the one reading of a request's source address
    /// this service takes).
    pub ip_address: String,
}

impl SessionActivity {
    /// What the request stating `user_agent` and forwarded for `forwarded_for` observed.
    ///
    /// Both are read as headers rather than as members, so a request served on any of this
    /// service's surfaces — a modelled operation, the hosted sign-in pages, the token
    /// endpoint — reports the activity the same way.
    #[must_use]
    pub fn of(user_agent: Option<&str>, forwarded_for: Option<&str>) -> Self {
        Self {
            device_type: device_description(user_agent),
            ip_address: source_address_of(forwarded_for),
        }
    }

    /// What the request `parts` belong to observed.
    #[must_use]
    pub fn of_request(parts: &::http::request::Parts) -> Self {
        let header = |name: &str| {
            parts
                .headers
                .get(name)
                .and_then(|value| value.to_str().ok())
        };
        Self::of(header(USER_AGENT_HEADER), header(FORWARDED_FOR_HEADER))
    }

    /// What a record no served request wrote observed: nothing, so both signals carry the
    /// fallback ([`UNKNOWN_SESSION_SIGNAL`]) rather than a device or an address nothing was
    /// seen from. It is what a token issued to an app client rather than to a user holds,
    /// which belongs to no session at all.
    #[must_use]
    pub fn unobserved() -> Self {
        Self {
            device_type: UNKNOWN_SESSION_SIGNAL.to_string(),
            ip_address: UNKNOWN_SESSION_SIGNAL.to_string(),
        }
    }

    /// Where the address this activity came from is, as `SessionDescriptionType.LastLocation`
    /// reports it.
    ///
    /// The location is "derived from the IP address" through a geo-IP database
    /// (`SessionLocationType` in this service's model). This emulator consults none — it
    /// holds no geolocation data and makes no outbound call — so the resolution of every
    /// address finds nothing, which is the case the model itself words: the country "can be
    /// `unknown` if geo-IP resolution fails", and the city is reported with the same
    /// literal, so a reader of either member finds the stated fallback instead of a place
    /// nothing resolved.
    #[must_use]
    pub fn location(&self) -> SessionLocationType {
        SessionLocationType {
            city: Some(UNKNOWN_SESSION_SIGNAL.to_string()),
            country: Some(UNKNOWN_SESSION_SIGNAL.to_string()),
        }
    }
}

/// The device the agent `user_agent` names, as a session's `DeviceType` describes it: the
/// operating system and the app, in that order, separated by a comma.
///
/// The agent is READ rather than echoed, through the one reading this crate takes of the
/// AWS SDKs and Tools user-agent format ([`stated_platform_and_product`], the fields the
/// SDK a device records is read from too): that format states the operating system in its
/// own metadata, which is the "operating system" half the model asks for. An agent of any
/// other form states no platform this service reads, and a request that sends no agent at
/// all states nothing: both describe the unknown device ([`UNKNOWN_SESSION_SIGNAL`]) rather
/// than a device nothing named — "the value can be `unknown`"
/// (`SessionDescriptionType.DeviceType`).
#[must_use]
pub fn device_description(user_agent: Option<&str>) -> String {
    let described = user_agent
        .map(str::trim)
        .filter(|agent| !agent.is_empty())
        .and_then(stated_platform_and_product)
        .unwrap_or_else(|| UNKNOWN_SESSION_SIGNAL.to_string());
    described
        .chars()
        .take(MAX_DEVICE_DESCRIPTION_LENGTH)
        .collect()
}

/// What the AWS SDKs and Tools user-agent format states in `agent`: the platform its
/// `os/<name>[#<version>]` metadata names and the app it leads with (`<name>/<version>`, the
/// SDK or the tool that wrote the request), and `None` for an agent that states no platform
/// of that format at all.
///
/// That format is what a request made by an SDK, the CLI or another AWS tool carries, and
/// the app it names is the "app" half of the description the model asks for. Its fields are
/// read through the one reading this crate takes of them ([`agent_products`] and
/// [`agent_metadata`], which the SDK a device records is read with too), so one agent is
/// read the same way wherever this service reads one.
fn stated_platform_and_product(agent: &str) -> Option<String> {
    let stated = agent_metadata(agent, OS_METADATA_PREFIX)?.replace('#', " ");
    let platform = (!stated.is_empty()).then_some(stated);
    let product = agent_products(agent)
        .find(|(name, version)| !name.is_empty() && !version.is_empty())
        .map(|(name, version)| format!("{name} {version}"));
    described(platform, product)
}

/// The prefix the `os/<name>[#<version>]` metadata of an AWS SDK user agent carries, which
/// names the operating system the request was made on.
const OS_METADATA_PREFIX: &str = "os/";

/// The description the two halves make: the operating system first and the app after it, as
/// the model's own parenthetical orders them, and `None` when neither half was read.
fn described(platform: Option<String>, product: Option<String>) -> Option<String> {
    match (platform, product) {
        (Some(platform), Some(product)) => Some(format!("{platform}, {product}")),
        (Some(one), None) | (None, Some(one)) => Some(one),
        (None, None) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a session's device description is the operating system and the app the
    /// request's agent states, read out of the user-agent format that states them, and the
    /// documented unknown device for an agent that states neither.
    ///
    /// The rows span what the rule generalises over: the AWS SDKs and Tools form of the
    /// header (an SDK product with its platform metadata, the CLI behind other products, an
    /// agent stating a platform and no product), a form that states no platform of that
    /// kind (a browser's agent, an agent naming only a product), text that states nothing,
    /// an empty agent and a request that sent none.
    #[test]
    fn a_device_description_names_what_the_agent_states() {
        // (case, the agent, what the description has to name)
        let rows: &[(&str, Option<&str>, &[&str])] = &[
            (
                "an AWS SDK naming its platform",
                Some("aws-sdk-rust/1.2.0 os/linux#6.1 lang/rust#1.86"),
                &["linux 6.1", "aws-sdk-rust 1.2.0"],
            ),
            (
                "the CLI, behind the products it states",
                Some("aws-cli/2.15.0 md/Botocore#1.34.0 os/macos#14.4 lang/python#3.11.8"),
                &["macos 14.4", "aws-cli 2.15.0"],
            ),
            (
                "an agent stating a platform and no product",
                Some("os/windows#11"),
                &["windows 11"],
            ),
            (
                "a browser's agent, which states no platform of that format",
                Some(
                    "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 \
                     (KHTML, like Gecko) Chrome/142.0.0.0 Safari/537.36",
                ),
                &[UNKNOWN_SESSION_SIGNAL],
            ),
            (
                "an agent naming only a product",
                Some("emulator-suite/1"),
                &[UNKNOWN_SESSION_SIGNAL],
            ),
            ("text that names nothing", Some("-"), &[UNKNOWN_SESSION_SIGNAL]),
            ("an empty agent", Some("   "), &[UNKNOWN_SESSION_SIGNAL]),
            ("no agent at all", None, &[UNKNOWN_SESSION_SIGNAL]),
        ];
        for (case, agent, named) in rows {
            let described = device_description(*agent);
            for part in *named {
                assert!(
                    described.contains(part),
                    "case {case:?}: expected a description naming {part:?}, got {described:?}"
                );
            }
            assert!(
                !described.is_empty()
                    && described.chars().count() <= MAX_DEVICE_DESCRIPTION_LENGTH,
                "case {case:?}: expected at most {MAX_DEVICE_DESCRIPTION_LENGTH} characters \
                 and never nothing, got {described:?}"
            );
        }
    }

    /// RULE: a description derived from an agent longer than the modelled maximum is held to
    /// it, so no activity can report more than `SessionDeviceType` carries.
    #[test]
    fn a_description_stays_inside_the_modelled_maximum() {
        let agent = format!("{}/1 os/{}", "a".repeat(4_000), "b".repeat(4_000));
        let described = device_description(Some(&agent));
        assert_eq!(
            described.chars().count(),
            MAX_DEVICE_DESCRIPTION_LENGTH,
            "case \"an agent longer than the modelled maximum\": expected the description \
             clipped to {MAX_DEVICE_DESCRIPTION_LENGTH} characters, got {} characters",
            described.chars().count()
        );
    }

    /// RULE: the activity of a request reports the address that request came from, and the
    /// place a failed geo-IP resolution leaves — the documented unknown — for every address.
    ///
    /// The rows span what the rule generalises over: a request that stated the hop it was
    /// forwarded for, one whose chain leads with another address, one whose header states no
    /// address at all, and one that stated none.
    #[test]
    fn an_activity_reports_the_address_the_request_came_from() {
        // (case, the forwarded-for chain, the address reported)
        let rows: &[(&str, Option<&str>, &str)] = &[
            ("a stated client address", Some("198.51.100.7"), "198.51.100.7"),
            (
                "a chain of hops, whose first entry is the client's",
                Some("203.0.113.9, 198.51.100.7"),
                "203.0.113.9",
            ),
            ("an IPv6 client", Some("2001:db8::1"), "2001:db8::1"),
            ("a header stating no address", Some("unknown"), "127.0.0.1"),
            ("no stated hop at all", None, "127.0.0.1"),
        ];
        for (case, forwarded_for, expected) in rows {
            let activity = SessionActivity::of(Some("aws-cli/2.15.0 os/linux#6.1"), *forwarded_for);
            assert_eq!(
                activity.ip_address, *expected,
                "case {case:?}: expected the address {expected:?}, got {:?}",
                activity.ip_address
            );
            let location = activity.location();
            assert_eq!(
                (location.city.as_deref(), location.country.as_deref()),
                (
                    Some(UNKNOWN_SESSION_SIGNAL),
                    Some(UNKNOWN_SESSION_SIGNAL)
                ),
                "case {case:?}: expected the documented fallback for a resolution that finds \
                 nothing, got {location:?}"
            );
        }
    }
}
