// SPDX-License-Identifier: CC0-1.0

//! WHICH address families a proxy answers on, and what that makes it.
//!
//! `ProxyIpAddressingConfiguration` carries one setting per address family —
//! `ipv4Addressability` and `ipv6Addressability`, both `@required`, each `off`,
//! `internet-facing` or `internal`
//! (`smithy_query(query="shape",shape="ProxyIpv4Addressability")`). Two questions are read off
//! that pair, and both are read HERE so no operation can answer either of them differently:
//!
//! * whether the proxy is ADDRESSABLE AT ALL — a proxy whose every family is `off` ("the proxy
//!   is not IPv4-addressable" / "...not IPv6-addressable") has no address a client could reach
//!   it on, so a request asking for one is refused rather than served
//!   ([`unaddressable_refusal`]);
//! * whether its clients are INTERNAL ONLY — `internal` is "addressable for internal clients
//!   only" while `internet-facing` is "addressable for both internet-facing and internal
//!   clients", so a proxy is internal exactly when some family is on and none of them is
//!   internet-facing ([`is_internal`]). That is the scheme the published DNS name states
//!   (`published_dns_name`).

use crate::ops::types::ProxyIpAddressingConfiguration;

/// `ProxyIpv4Addressability`/`ProxyIpv6Addressability`'s `off`: "the proxy is not
/// IPv4-addressable" / "...not IPv6-addressable".
pub const ADDRESSABILITY_OFF: &str = "off";

/// `ProxyIpv4Addressability`/`ProxyIpv6Addressability`'s `internet-facing`: the proxy is
/// "addressable for both internet-facing and internal clients" on that family.
pub const ADDRESSABILITY_INTERNET_FACING: &str = "internet-facing";

/// `ProxyIpv4Addressability`/`ProxyIpv6Addressability`'s `internal`: the proxy is
/// "addressable for internal clients only" on that family.
pub const ADDRESSABILITY_INTERNAL: &str = "internal";

/// Whether `configuration` leaves the proxy addressable on at least one family, which is what
/// a proxy a client can reach needs.
#[must_use]
pub fn is_addressable(configuration: &ProxyIpAddressingConfiguration) -> bool {
    [
        configuration.ipv4_addressability.as_str(),
        configuration.ipv6_addressability.as_str(),
    ]
    .iter()
    .any(|family| *family != ADDRESSABILITY_OFF)
}

/// Whether a proxy addressed as `configuration` says is reachable by INTERNAL clients only:
/// some family is on, and none of them is `internet-facing`.
///
/// `internet-facing` on either family makes the proxy "addressable for both internet-facing
/// and internal clients", so one such family is enough to make the whole proxy
/// internet-facing; a proxy that is addressable only on `internal` families is reachable from
/// inside its VPC alone.
#[must_use]
pub fn is_internal(configuration: &ProxyIpAddressingConfiguration) -> bool {
    let families = [
        configuration.ipv4_addressability.as_str(),
        configuration.ipv6_addressability.as_str(),
    ];
    !families.contains(&ADDRESSABILITY_INTERNET_FACING)
        && families.contains(&ADDRESSABILITY_INTERNAL)
}

/// The sentence a request asking for a proxy that is addressable on NO family is refused
/// with, or `None` for one that leaves at least one family on.
///
/// The model cannot state the rule — each member is an independent `@required` enum that
/// admits `off` — so it is checked here, as the `ValidationException` every operation that
/// takes an IP addressing configuration declares. The fixed text is
/// `IP addressing configuration is invalid. IPv4 Addressability: ` and
/// `, IPv6 Addressability: `; the two values are the request's own, reported as it wrote
/// them, because they are what the caller has to change.
#[must_use]
pub fn unaddressable_refusal(configuration: &ProxyIpAddressingConfiguration) -> Option<String> {
    (!is_addressable(configuration)).then(|| {
        format!(
            "IP addressing configuration is invalid. IPv4 Addressability: {}, \
             IPv6 Addressability: {}",
            configuration.ipv4_addressability, configuration.ipv6_addressability
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One addressing pairing: how it is spelled, and what the two readings make of it.
    fn addressing(ipv4: &str, ipv6: &str) -> ProxyIpAddressingConfiguration {
        ProxyIpAddressingConfiguration {
            ipv4_addressability: ipv4.to_string(),
            ipv6_addressability: ipv6.to_string(),
        }
    }

    /// RULE: a proxy is addressable exactly when some family is not `off`, and internal
    /// exactly when some family is `internal` and none is `internet-facing`.
    ///
    /// The rows are every pairing of the three values
    /// `ProxyIpv4Addressability`/`ProxyIpv6Addressability` admit
    /// (`smithy_query(query="shape",shape="ProxyIpv4Addressability")`), both orders included.
    #[test]
    fn every_addressability_pairing_is_read_the_same_way() {
        let values = [
            ADDRESSABILITY_OFF,
            ADDRESSABILITY_INTERNET_FACING,
            ADDRESSABILITY_INTERNAL,
        ];
        for ipv4 in values {
            for ipv6 in values {
                let case = format!("{ipv4}/{ipv6}");
                let configuration = addressing(ipv4, ipv6);
                let expected_addressable =
                    ipv4 != ADDRESSABILITY_OFF || ipv6 != ADDRESSABILITY_OFF;
                assert_eq!(
                    is_addressable(&configuration),
                    expected_addressable,
                    "case {case:?}: expected addressable {expected_addressable}, got {:?}",
                    is_addressable(&configuration)
                );
                let expected_internal = ipv4 != ADDRESSABILITY_INTERNET_FACING
                    && ipv6 != ADDRESSABILITY_INTERNET_FACING
                    && (ipv4 == ADDRESSABILITY_INTERNAL || ipv6 == ADDRESSABILITY_INTERNAL);
                assert_eq!(
                    is_internal(&configuration),
                    expected_internal,
                    "case {case:?}: expected internal {expected_internal}, got {:?}",
                    is_internal(&configuration)
                );
                assert_eq!(
                    unaddressable_refusal(&configuration).is_some(),
                    !expected_addressable,
                    "case {case:?}: a refusal is worded exactly for an unaddressable proxy, \
                     got {:?}",
                    unaddressable_refusal(&configuration)
                );
            }
        }
    }

    /// RULE: the refusal names the member that is wrong and the two values the request wrote,
    /// so a caller can see which setting to change.
    #[test]
    fn the_refusal_reports_the_requests_own_values() {
        let configuration = addressing(ADDRESSABILITY_OFF, ADDRESSABILITY_OFF);
        assert_eq!(
            unaddressable_refusal(&configuration).unwrap_or_default(),
            "IP addressing configuration is invalid. IPv4 Addressability: off, \
             IPv6 Addressability: off",
            "the refusal must carry both requested values"
        );
    }
}
