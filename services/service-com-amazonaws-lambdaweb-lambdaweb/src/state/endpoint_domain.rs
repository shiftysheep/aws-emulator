// SPDX-License-Identifier: CC0-1.0

//! The DOMAIN NAME a web function endpoint is published under: the value every endpoint
//! reader reports as `domainName`.
//!
//! RULE: `domainName` is a DNS NAME — "the domain name assigned to the endpoint", modelled
//! `@length(4..256)` and `@pattern("^([a-z0-9-]+\.)+[a-z]+$")` (source:
//! `smithy_query(query="shape", shape="DomainName")`, targeted by
//! `FunctionEndpointSummary$domainName`, `RegionalEndpoint$domainName` and the three
//! endpoint responses' own member). A dotted name of that form carries no port and no `:`,
//! so the `host:port` of a socket is not a value the member admits however the environment
//! assigns the host and the port: a client that builds `https://<domainName>/…` out of one
//! gets a malformed URL, and client-side validation of the modelled pattern rejects it.
//!
//! So the name is COMPOSED here, from the identity of the endpoint it names — the endpoint,
//! its web function, the Region and this service's own label — under a zone this emulator
//! may announce a name of its own in
//! (`service_common::data_plane_addressing::announced_zone_of_authority`, the tree's one
//! reading of that question, which answers the zone RFC 6761 reserves for the loopback
//! interface for an address that names no zone of its own). A name in the zone AWS serves
//! its own endpoints in is never announced: it resolves nowhere near this process or, worse,
//! at genuine infrastructure.
//!
//! The PORT the endpoint's own listener answers on is carried OUTSIDE this member, where a
//! dotted name cannot hold it: the address is kept on the stored endpoint record
//! ([`super::Endpoint::published_authority`]) and in the engine-wide registers of what
//! answers where (`service_common::published_data_planes`,
//! `service_common::dialable_data_planes` — see [`super::endpoint_plane`]), so a client
//! inside this emulator that is handed the published name reaches the endpoint's own
//! handler, and the name resolves to the interface that listener is bound on.

use ::service_common::data_plane_addressing::{
    announced_zone_of_authority, dns_label, reached_emulator_endpoint, served_endpoint_authority,
    LOOPBACK_ZONE,
};

/// The label naming THIS API inside a published endpoint host, which is this service's own
/// ARN namespace and signing name ([`super::ARN_NAMESPACE`]).
const SERVICE_LABEL: &str = super::ARN_NAMESPACE;

/// The label a name whose own part of the host folds to nothing falls back to, so a
/// published name is always a name of the modelled form.
const EMPTY_LABEL: &str = "x";

/// The fewest characters the modelled `DomainName` admits.
const MIN_DOMAIN_NAME_LENGTH: usize = 4;

/// The most characters the modelled `DomainName` admits.
const MAX_DOMAIN_NAME_LENGTH: usize = 256;

/// The `domainName` the endpoint `endpoint_name` of the web function `function_name` in
/// `region` is published under: `<endpoint>.<function>.<region>.lambda.<zone>`, with `zone`
/// the zone this emulator may announce a name of its own in.
///
/// Every part a caller supplies is folded to ONE DNS label
/// (`service_common::data_plane_addressing::dns_label`), so a name carrying a character no
/// label holds cannot make the published value name an authority or a path the caller chose.
/// A composed name the modelled pattern would not admit — which is what a zone of a shape no
/// DNS name has would make — is published under the loopback zone instead, so the member
/// always carries a value of the modelled form.
#[must_use]
pub fn endpoint_domain_name(
    parts: &::http::request::Parts,
    served_base: &str,
    region: &str,
    function_name: &str,
    endpoint_name: &str,
) -> String {
    let zone = emulator_authority(parts, served_base)
        .as_deref()
        .map_or_else(|| LOOPBACK_ZONE.to_string(), announced_zone_of_authority);
    let composed = composed_domain_name(&zone, region, function_name, endpoint_name);
    match is_a_modelled_domain_name(&composed) {
        true => composed,
        false => composed_domain_name(LOOPBACK_ZONE, region, function_name, endpoint_name),
    }
}

/// The address this emulator answers on for the client that made this request: the
/// emulator's own endpoint the request reached, else the address this process is served at,
/// and `None` for a request that addressed one of AWS's own hosts on an emulator served on
/// no port at all — which has no address of its own to read a zone off.
fn emulator_authority(parts: &::http::request::Parts, served_base: &str) -> Option<String> {
    reached_emulator_endpoint(
        &parts.uri.to_string(),
        parts
            .headers
            .get(::http::header::HOST)
            .and_then(|value| value.to_str().ok()),
    )
    .or_else(|| served_endpoint_authority(served_base))
}

/// The name itself, from the parts it is composed of: one label each for the endpoint, its
/// function and the Region, then this service's own label and the zone.
fn composed_domain_name(
    zone: &str,
    region: &str,
    function_name: &str,
    endpoint_name: &str,
) -> String {
    format!(
        "{}.{}.{}.{SERVICE_LABEL}.{zone}",
        label(endpoint_name),
        label(function_name),
        label(region)
    )
}

/// `value` as one DNS label, and [`EMPTY_LABEL`] where it folds to nothing.
fn label(value: &str) -> String {
    let folded = dns_label(value);
    match folded.is_empty() {
        true => EMPTY_LABEL.to_string(),
        false => folded,
    }
}

/// Whether `value` is a value the modelled `DomainName` admits: within its length bound, and
/// matching its pattern `^([a-z0-9-]+\.)+[a-z]+$` — one or more labels of lowercase letters,
/// digits and hyphens, each followed by a dot, and a final label of lowercase letters alone.
#[must_use]
pub fn is_a_modelled_domain_name(value: &str) -> bool {
    let length = value.chars().count();
    if !(MIN_DOMAIN_NAME_LENGTH..=MAX_DOMAIN_NAME_LENGTH).contains(&length) {
        return false;
    }
    let mut labels = value.split('.');
    let Some(last) = labels.next_back() else {
        return false;
    };
    let leading: Vec<&str> = labels.collect();
    !leading.is_empty()
        && leading.iter().all(|label| {
            !label.is_empty()
                && label
                    .chars()
                    .all(|character| character.is_ascii_lowercase() || character.is_ascii_digit() || character == '-')
        })
        && !last.is_empty()
        && last.chars().all(|character| character.is_ascii_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A request as it reaches this service, carrying the `Host` a client stated.
    fn addressed(host: Option<&str>) -> ::http::request::Parts {
        let mut builder = ::http::Request::builder().method("PUT").uri("/web-functions");
        if let Some(host) = host {
            builder = builder.header(::http::header::HOST, host);
        }
        builder
            .body(())
            .expect("the request is well formed")
            .into_parts()
            .0
    }

    /// RULE: the `domainName` an endpoint is published under is a DNS name the modelled
    /// `DomainName` admits — never a `host:port` — and it names the endpoint it was composed
    /// for, so two endpoints are published under two names.
    ///
    /// The rows span what the composition generalises over: the address the request reached
    /// this emulator at (a loopback literal with a port, a bracketed IPv6 one, a name, a host
    /// of AWS's own, none at all), the Region, and the names a caller may write (hyphens,
    /// underscores, upper case, the longest a function name may be).
    #[test]
    fn a_published_endpoint_domain_name_is_a_dns_name_the_model_admits() {
        let longest = "f".repeat(super::super::FUNCTION_NAME_MAX_CHARS);
        // (case, the Host the request carried, region, function, endpoint)
        let rows: Vec<(&str, Option<&str>, &str, &str, &str)> = vec![
            ("a loopback address with a port", Some("127.0.0.1:9297"), "us-west-2", "orders", "prod"),
            ("a bracketed IPv6 address", Some("[::1]:9297"), "us-east-1", "orders", "prod"),
            ("a named host", Some("emulator.example.com:9297"), "eu-west-1", "orders", "prod"),
            ("a host of AWS's own", Some("lambda.us-west-2.amazonaws.com"), "us-west-2", "orders", "prod"),
            ("no host at all", None, "us-west-2", "orders", "prod"),
            ("a name carrying an underscore", Some("localhost:9297"), "us-west-2", "my_fn", "my_ep"),
            ("a name in upper case", Some("localhost:9297"), "ap-south-1", "Orders", "Prod"),
            ("the longest function name", Some("localhost:9297"), "us-west-2", longest.as_str(), "prod"),
        ];
        let mut published: Vec<(&str, String)> = Vec::new();
        for (case, host, region, function, endpoint) in &rows {
            let name = endpoint_domain_name(&addressed(*host), "https://127.0.0.1:9297", region, function, endpoint);
            assert!(
                is_a_modelled_domain_name(&name),
                "case {case:?}: expected a DomainName matching ^([a-z0-9-]+\\.)+[a-z]+$, got {name:?}"
            );
            assert!(
                !name.contains(':'),
                "case {case:?}: expected no port in the published name, got {name:?}"
            );
            published.push((case, name));
        }
        // The name identifies the endpoint it was composed for: the rows that differ in the
        // endpoint, the function or the Region are published under different names.
        for (index, (case, name)) in published.iter().enumerate() {
            let shared = published
                .iter()
                .enumerate()
                .filter(|(other, (_case, published))| *other != index && published == name)
                .count();
            let expected = rows
                .iter()
                .filter(|(other_case, _host, region, function, endpoint)| {
                    other_case != case
                        && (*region, *function, *endpoint)
                            == (rows[index].2, rows[index].3, rows[index].4)
                })
                .count();
            assert_eq!(
                shared, expected,
                "case {case:?}: expected {name:?} to be shared by {expected} other rows, got \
                 {shared}"
            );
        }
    }

    /// RULE: the predicate the composition is held to is the MODEL's own — the length bound
    /// and the pattern — so a value outside either is not one this service publishes.
    ///
    /// The rows span what the pattern decides: a well-formed name, a name of one label, one
    /// carrying a port, an empty label, an upper-case label, a final label carrying a digit,
    /// and the length bounds with one value past each of them.
    #[test]
    fn the_modelled_domain_name_predicate_is_the_models_own() {
        let shortest = "a.b";
        let longest = format!("{}.localhost", "a".repeat(MAX_DOMAIN_NAME_LENGTH - 10));
        let too_long = format!("{}.localhost", "a".repeat(MAX_DOMAIN_NAME_LENGTH - 9));
        // (case, the value, whether the model admits it)
        let rows: &[(&str, &str, bool)] = &[
            ("a published endpoint name", "prod.orders.us-west-2.lambda.localhost", true),
            ("the shortest admissible name", "a.bc", true),
            ("one label short of the bound", shortest, false),
            ("one label alone", "localhost", false),
            ("a host:port authority", "127.0.0.1:43179", false),
            ("an empty label", "prod..localhost", false),
            ("an upper-case label", "Prod.localhost", false),
            ("a final label carrying a digit", "prod.local2", false),
            ("the longest admissible name", longest.as_str(), true),
            ("one character past the bound", too_long.as_str(), false),
            ("nothing at all", "", false),
        ];
        for (case, value, admitted) in rows {
            let decided = is_a_modelled_domain_name(value);
            assert_eq!(
                decided, *admitted,
                "case {case:?}: expected the model to admit {value:?} {admitted}, got {decided}"
            );
        }
    }
}
