// SPDX-License-Identifier: CC0-1.0

//! What a `GeoMatchStatement` says about where one request came from: the labels it adds
//! to every request it inspects, and the country its criterion is evaluated against.
//!
//! `GeoMatchStatement` is "a rule statement that LABELS web requests by country and region
//! and that matches against web requests based on country code. A geo match rule labels
//! every request that it inspects regardless of whether it finds a match" — so the labels
//! are not a side effect of matching, they are the statement's first job, and the
//! documented way to write a geo policy is "configure your geo match rule with Count action
//! so that it only labels requests. Then, add one or more label match rules to run after
//! the geo match rule and configure them to match against the geographic labels".
//!
//! The label texts are the member's own: "if you use the web request origin, the label
//! formats are `awswaf:clientip:geo:region:<ISO country code>-<ISO region code>` and
//! `awswaf:clientip:geo:country:<ISO country code>`. If you use a forwarded IP address, the
//! label formats are `awswaf:forwardedip:geo:region:…` and
//! `awswaf:forwardedip:geo:country:…`" — a fixed namespace of WAF's own rather than the web
//! ACL's, which is what a `LabelMatchStatement` keyed on `awswaf:clientip:geo:country`
//! resolves against.
//!
//! WHERE the address is is the one thing this emulator cannot look up: it holds no
//! geolocation database, and inventing a country per address would make every rule written
//! on a specific country match by accident. The one address it does know the location of is
//! the one its own endpoint accepted the connection from: a web ACL belongs to one Region,
//! and every request this emulator serves arrives at that Region's endpoint from this
//! machine, so the location reported for that address is the location of that Region
//! ([`REGION_LOCATIONS`]), which is published data rather than a guess. A Region whose
//! location this emulator does not state yields no location at all.
//!
//! Any OTHER address a statement reads — an address a client FORWARDS in the header a
//! `ForwardedIPConfig` names, which names some host this process knows nothing about — is
//! an address whose country cannot be determined here. WAF has a code for exactly that
//! case, so such a request is labelled with the country [`UNDETERMINED_COUNTRY`] and no
//! region: `CountryCode`'s own vocabulary holds the ISO 3166-1 alpha-2 codes and not that
//! one (`smithy_query(query="shape",shape="CountryCode")`), so no `CountryCodes` entry can
//! name it and the statement's criterion cannot be evaluated against the address at all.
//! What the statement does with such a request is therefore what its configuration says to
//! do when the position it reads holds no address it can judge — its `FallbackBehavior`,
//! "the match status to assign to the web request if the request doesn't have a valid IP
//! address in the specified position" — and a rule acts on the country through the label
//! WAF added, which is the documented way to write a geo policy. A statement with no
//! address to read at all labels nothing and is decided by the same fallback.

use super::*;

/// The namespace the labels of a statement reading the request ORIGIN carry.
const CLIENT_IP_GEO_NAMESPACE: &str = "awswaf:clientip:geo:";

/// The namespace the labels of a statement reading a FORWARDED address carry.
const FORWARDED_IP_GEO_NAMESPACE: &str = "awswaf:forwardedip:geo:";

/// The label naming the country: `<namespace>country:<ISO country code>`.
const COUNTRY_LABEL: &str = "country:";

/// The label naming the region: `<namespace>region:<ISO country code>-<ISO region code>`.
const REGION_LABEL: &str = "region:";

/// The country code WAF labels a request with when it cannot determine where the address
/// it read came from.
///
/// It is not one of the alpha-2 codes `CountryCodes` matches against — the model's
/// `CountryCode` lists the ISO 3166-1 codes and not this one — so no country criterion can
/// be evaluated for such a request, and a rule acts on it through the label.
pub(super) const UNDETERMINED_COUNTRY: &str = "XX";

/// Where one request came from, as the ISO 3166 codes a geo match statement labels it by.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Location {
    /// The ISO 3166-1 alpha-2 country code (`CountryCode`'s own vocabulary).
    pub country: &'static str,
    /// The ISO 3166-2 subdivision code of the region within that country, without its
    /// country prefix; empty for a location whose country states no subdivision.
    pub region: &'static str,
}

/// Where each AWS Region is, as the ISO 3166 codes of its published location.
///
/// Source: the location AWS publishes for each Region of its global infrastructure (the
/// city or area named beside the Region code), rendered as the ISO 3166-1 alpha-2 code of
/// its country and the ISO 3166-2 subdivision code of that location. A subdivision is
/// stated only where the country has one for the published location; a country whose
/// published location sits in no subdivision states none, and the region label is then not
/// composed at all.
const REGION_LOCATIONS: &[(&str, Location)] = &[
    // US East (N. Virginia), US East (Ohio), US West (N. California), US West (Oregon).
    ("us-east-1", Location { country: "US", region: "VA" }),
    ("us-east-2", Location { country: "US", region: "OH" }),
    ("us-west-1", Location { country: "US", region: "CA" }),
    ("us-west-2", Location { country: "US", region: "OR" }),
    // Canada (Central) is in Montréal, Québec; Canada West (Calgary) in Alberta.
    ("ca-central-1", Location { country: "CA", region: "QC" }),
    ("ca-west-1", Location { country: "CA", region: "AB" }),
    // South America (São Paulo), Mexico (Central) in Mexico City.
    ("sa-east-1", Location { country: "BR", region: "SP" }),
    ("mx-central-1", Location { country: "MX", region: "CMX" }),
    // Europe (Ireland) in Dublin, (London), (Paris), (Frankfurt), (Stockholm), (Milan),
    // (Zurich), (Spain) in Aragón.
    ("eu-west-1", Location { country: "IE", region: "D" }),
    ("eu-west-2", Location { country: "GB", region: "LND" }),
    ("eu-west-3", Location { country: "FR", region: "IDF" }),
    ("eu-central-1", Location { country: "DE", region: "HE" }),
    ("eu-central-2", Location { country: "CH", region: "ZH" }),
    ("eu-north-1", Location { country: "SE", region: "AB" }),
    ("eu-south-1", Location { country: "IT", region: "MI" }),
    ("eu-south-2", Location { country: "ES", region: "AR" }),
    // Africa (Cape Town) in the Western Cape, Israel (Tel Aviv), Middle East (UAE) in
    // Dubai, Middle East (Bahrain), whose country states no subdivision here.
    ("af-south-1", Location { country: "ZA", region: "WC" }),
    ("il-central-1", Location { country: "IL", region: "TA" }),
    ("me-central-1", Location { country: "AE", region: "DU" }),
    ("me-south-1", Location { country: "BH", region: "" }),
    // Asia Pacific: Tokyo, Osaka, Seoul, Mumbai, Hyderabad, Singapore, Sydney,
    // Melbourne, Jakarta, Hong Kong. Singapore and Hong Kong state no subdivision.
    ("ap-northeast-1", Location { country: "JP", region: "13" }),
    ("ap-northeast-3", Location { country: "JP", region: "27" }),
    ("ap-northeast-2", Location { country: "KR", region: "11" }),
    ("ap-south-1", Location { country: "IN", region: "MH" }),
    ("ap-south-2", Location { country: "IN", region: "TG" }),
    ("ap-southeast-1", Location { country: "SG", region: "" }),
    ("ap-southeast-2", Location { country: "AU", region: "NSW" }),
    ("ap-southeast-4", Location { country: "AU", region: "VIC" }),
    ("ap-southeast-3", Location { country: "ID", region: "JK" }),
    ("ap-east-1", Location { country: "HK", region: "" }),
];

/// Where the Region `region` is, or `None` for a Region this emulator states no location
/// for.
pub(super) fn location_of_region(region: &str) -> Option<Location> {
    REGION_LOCATIONS
        .iter()
        .find(|(named, _)| named.eq_ignore_ascii_case(region))
        .map(|(_, location)| *location)
}

/// What a geo match statement determined about where the request it inspects came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Geolocation {
    /// The statement read no address at all — its configured header carries none — so WAF
    /// "doesn't apply the rule to the web request" on an address, and its
    /// `FallbackBehavior` decides the match status ([`fallback_matches`]). Nothing is
    /// labelled: the labels state where the request came from, and no address was read.
    NoAddress,
    /// An address whose country cannot be determined here ([`UNDETERMINED_COUNTRY`]): the
    /// request is labelled with that country, and the same `FallbackBehavior` decides the
    /// match status, because no country criterion can be evaluated against it.
    Undetermined,
    /// The address's location.
    At(Location),
}

/// Where the request `geo` reads an address of came from.
///
/// The address is located only when it is the one this endpoint accepted the request's
/// connection from, whose location is the deciding Region's (see the module docs); an
/// address a client forwarded is [`Geolocation::Undetermined`].
pub(super) fn located(
    request: &InspectedRequest,
    region: &str,
    geo: &GeoMatchStatement,
) -> Geolocation {
    let Some(address) = judged_address(request, geo) else {
        return Geolocation::NoAddress;
    };
    located_address(&address, request, region)
}

/// Where the address `address` of `request` came from, which is the ONE reading of an
/// address's location in this crate: the address the request's connection was accepted
/// from is at the deciding Region's published location, and any other address — one a
/// client forwarded, naming a host this process knows nothing about — is at none that can
/// be determined.
fn located_address(address: &str, request: &InspectedRequest, region: &str) -> Geolocation {
    if address != request.client_ip {
        return Geolocation::Undetermined;
    }
    match location_of_region(region) {
        Some(location) => Geolocation::At(location),
        None => Geolocation::Undetermined,
    }
}

/// The country the address the request ORIGINATED from resolves to, as the two-letter ISO
/// 3166-1 alpha-2 code WAF reports a request's country by, or `None` for an origin this
/// resolves to no country.
///
/// What WAF REPORTS about where a request came from — `HTTPRequest$Country`, "the
/// two-letter country code for the country that the request originated from", and the
/// same field of a log record — is where the ORIGIN address is, never the address a client
/// forwarded: that header is the client's own claim. It is the same reading a
/// `GeoMatchStatement` over the request origin is evaluated by ([`located_address`]), so
/// what a report says about a request and what a geo match rule decides about it cannot
/// differ. An origin address no service stated, and one accepted in a Region whose
/// location this emulator does not state, resolve to no country.
pub(super) fn origin_country(request: &InspectedRequest, region: &str) -> Option<&'static str> {
    if request.client_ip.is_empty() {
        return None;
    }
    match located_address(&request.client_ip, request, region) {
        Geolocation::At(location) => Some(location.country),
        Geolocation::NoAddress | Geolocation::Undetermined => None,
    }
}

/// The address `geo` judges the request by: the one the request's origin reports, or the
/// forwarded address its `ForwardedIPConfig` names — "the configuration for inspecting IP
/// addresses in an HTTP header that you specify, instead of using the IP address that's
/// reported by the web request origin".
///
/// `None` when the position that configuration reads holds no valid address — "WAF only
/// evaluates the first IP address found in the specified HTTP header"
/// (`smithy_query(query="doc",shape="ForwardedIPConfig")`), so an entry further along the
/// chain never stands in for a first entry that is not an address
/// ([`forwarded_ip_config_address`]) — which is the case the configuration's own
/// `FallbackBehavior` decides ([`fallback_matches`]).
fn judged_address(request: &InspectedRequest, geo: &GeoMatchStatement) -> Option<String> {
    let Some(config) = geo.forwarded_ip_config.as_ref() else {
        return Some(request.client_ip.clone());
    };
    forwarded_ip_config_address(request, &config.header_name)
}

/// Whether a geo match statement that could not judge the address at the position it reads
/// matches: `FallbackBehavior` is "the match status to assign to the web request if the
/// request doesn't have a valid IP address in the specified position".
///
/// Both cases the position can fail in are decided by it — a position holding nothing that
/// parses as an address ([`Geolocation::NoAddress`]) and one holding an address whose
/// country cannot be determined ([`Geolocation::Undetermined`]), which leaves the
/// statement's country criterion with nothing to be evaluated against either way. A
/// statement reading the request ORIGIN configures no fallback, so it matches nothing when
/// its criterion cannot be evaluated.
pub(super) fn fallback_matches(geo: &GeoMatchStatement) -> bool {
    geo.forwarded_ip_config
        .as_ref()
        .is_some_and(|config| config.fallback_behavior == "MATCH")
}

/// The labels `geo` adds to the request it inspects, whether or not it matches, fully
/// qualified under WAF's own geographic namespace.
///
/// A statement that read no address labels nothing, which is the one case it labels
/// nothing at all: the labels state where the request came from, and nothing here states a
/// location for an address it never read. An address whose country could not be determined
/// is labelled with [`UNDETERMINED_COUNTRY`] and with no region, because no subdivision is
/// known for a country that is not.
pub(super) fn labels_of(
    request: &InspectedRequest,
    region: &str,
    geo: &GeoMatchStatement,
) -> Vec<String> {
    let namespace = if geo.forwarded_ip_config.is_some() {
        FORWARDED_IP_GEO_NAMESPACE
    } else {
        CLIENT_IP_GEO_NAMESPACE
    };
    let location = match located(request, region, geo) {
        Geolocation::NoAddress => return Vec::new(),
        Geolocation::Undetermined => {
            return vec![format!("{namespace}{COUNTRY_LABEL}{UNDETERMINED_COUNTRY}")]
        }
        Geolocation::At(location) => location,
    };
    let mut labels = vec![format!(
        "{namespace}{COUNTRY_LABEL}{}",
        location.country
    )];
    if !location.region.is_empty() {
        labels.push(format!(
            "{namespace}{REGION_LABEL}{}-{}",
            location.country, location.region
        ));
    }
    labels
}

#[cfg(test)]
mod tests {
    //! The country a report of a request states it came from. What a geo match statement
    //! does with the same reading is pinned end to end over the wire in
    //! `tests/all/geo_country_labels.rs`, and what a log record shows in
    //! `tests/all/log_record_origin_country.rs`.

    use super::*;

    /// One row: the case, the Region the deciding web ACL enforces in, the origin address
    /// the host service stated, and the country code a report of the request carries.
    type CountryRow = (&'static str, &'static str, &'static str, Option<&'static str>);

    /// The origin address a request served in process is accepted from
    /// ([`super::super::IN_PROCESS_CLIENT_IP`]).
    const ORIGIN: &str = super::super::IN_PROCESS_CLIENT_IP;

    #[test]
    fn the_origin_country_is_the_alpha_2_code_of_the_location_the_address_resolves_to() {
        // The rows differ along what the rule generalises over: a Region whose published
        // location states a subdivision and one that states none, Regions on three
        // continents, a Region this emulator states no location for, and a request whose
        // origin address no host service stated. The expected codes are the ones
        // [`REGION_LOCATIONS`] carries for those Regions.
        let rows: Vec<CountryRow> = vec![
            ("a Region in the United States", "us-west-2", ORIGIN, Some("US")),
            ("a Region in Europe", "eu-west-2", ORIGIN, Some("GB")),
            (
                "a Region whose published location states no subdivision",
                "ap-southeast-1",
                ORIGIN,
                Some("SG"),
            ),
            ("a Region in South America", "sa-east-1", ORIGIN, Some("BR")),
            ("the Region named in another case", "EU-CENTRAL-1", ORIGIN, Some("DE")),
            (
                "a Region this emulator states no location for",
                "eu-test-0",
                ORIGIN,
                None,
            ),
            (
                "a request no host service stated an origin address for",
                "us-west-2",
                "",
                None,
            ),
        ];
        for (case, region, client_ip, expected) in rows {
            let request = InspectedRequest {
                client_ip: client_ip.to_string(),
                ..InspectedRequest::default()
            };
            let got = origin_country(&request, region);
            assert_eq!(
                got, expected,
                "case {case:?}: expected the origin country {expected:?}, got {got:?}"
            );
        }
    }

    #[test]
    fn an_address_a_client_forwarded_resolves_to_no_country_while_the_origin_does() {
        // The country a report states is the ORIGIN's, so a request CARRYING a forwarded
        // address still reports the origin's country, while the forwarded address itself
        // resolves to none ([`located`] with a statement reading that header).
        let header = "X-Forwarded-For";
        let request = InspectedRequest {
            client_ip: ORIGIN.to_string(),
            headers: vec![(header.to_string(), "203.0.113.7".to_string())],
            ..InspectedRequest::default()
        };
        let region = "us-west-2";
        let got = origin_country(&request, region);
        assert_eq!(
            got,
            Some("US"),
            "case a request carrying a forwarded address: expected the origin's country \
             Some(\"US\"), got {got:?}"
        );
        let forwarded = GeoMatchStatement {
            country_codes: Some(vec!["US".to_string()]),
            forwarded_ip_config: Some(ForwardedIPConfig {
                header_name: header.to_string(),
                fallback_behavior: "NO_MATCH".to_string(),
            }),
        };
        let located = located(&request, region, &forwarded);
        assert_eq!(
            located,
            Geolocation::Undetermined,
            "case the forwarded address itself: expected it to resolve to no location, got \
             {located:?}"
        );
    }
}
