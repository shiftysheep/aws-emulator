// SPDX-License-Identifier: CC0-1.0

//! The BACKEND IDENTITY an integration over an HTTPS endpoint is performed under: whether the
//! certificate the endpoint presents NAMES the host the integration's `uri` addresses.
//!
//! An integration naming an `https` endpoint reaches it over TLS, and a TLS client completes a
//! handshake only where the certificate the server presented names the host it dialled — the
//! match RFC 6125 states, where a certificate name whose leftmost label is `*` covers exactly
//! ONE label in that position. So a host that carries TWO OR MORE labels in front of the
//! endpoint the certificate was issued for is named by no certificate at that endpoint, the
//! handshake cannot complete, and the integration reaches no backend at all. That is the one
//! thing decided here, and it is decided BEFORE any request is carried onward: an integration
//! whose backend cannot be identified is answered as an integration this stage could not
//! perform — the same answer an address nothing answers at earns — rather than by passing a
//! backend's own status, headers and body off as the method response.
//!
//! WHICH NAMES an endpoint's certificate covers is the endpoint's own fact. For a host AWS
//! itself publishes an endpoint under
//! (`service_common::data_plane_addressing::AWS_ENDPOINT_DNS_SUFFIXES`), the certificate is
//! issued for the endpoint's own domain name and for the single-label wildcard above it —
//! which is what lets a resource addressed as ONE label in front of an endpoint
//! (`{bucket}.s3.{region}.amazonaws.com`, `{api-id}.execute-api.{region}.amazonaws.com`) be
//! reached over TLS while a name spanning several labels in that same position is not. Those
//! two names are also the names AWS publishes such an endpoint's own private DNS entry under,
//! so the shape is the endpoint's and not this module's invention
//! ([`endpoint_certificate_names`]).
//!
//! A host whose endpoint domain this emulator CANNOT place — one outside the zones AWS
//! publishes endpoints in, an address rather than a name, a value carrying no label in front
//! of its zone — states nothing about any certificate, so no identity failure is answered for
//! it: what is refused here is only what is certainly named by no certificate at the endpoint
//! addressed.
//!
//! `tlsConfig.insecureSkipVerification` does not change any of it. Its own documentation is
//! that it "skips verification that the certificate for an integration endpoint is issued by a
//! supported certificate authority", and that with it enabled "API Gateway still performs
//! basic certificate validation, which includes checking the certificate's expiration date,
//! hostname, and presence of a root certificate authority" — so it waives the AUTHORITY check
//! alone and never the hostname one. The flag is therefore read for what the stage's execution
//! log reports about the failure and for nothing else.

use super::*;

/// The scheme an integration's `uri` reaches its backend over TLS under, and so the one whose
/// endpoint presents a certificate at all: a `http` endpoint presents none, so there is no
/// identity to verify for it.
const TLS_SCHEME: &str = "https";

/// Why NO certificate at the endpoint `addressed` names the host that address dials, or `None`
/// where one does — and for every address whose certificate this emulator states nothing about
/// (see this module's header).
///
/// `addressed` is the address the request would be made at, with the integration's own path
/// parameters already applied, so the host judged is the host that would be dialled rather
/// than the stored spelling.
///
/// A PRIVATE integration is not judged here at all: `Integration$uri` says that "for a private
/// HTTP integration, the URI is not used for routing", so the connection is made to the link's
/// own targets and the `uri`'s host names no endpoint a certificate would be presented at.
pub(super) fn unnamed_by_the_endpoint_certificate(
    addressed: &str,
    integration: &GetIntegrationOutput,
) -> Option<String> {
    let private = integration
        .connection_type
        .as_deref()
        .is_some_and(|declared| declared == VPC_LINK_CONNECTION_TYPE);
    if private {
        return None;
    }
    let (scheme, _rest) = addressed.split_once("://")?;
    if !scheme.eq_ignore_ascii_case(TLS_SCHEME) {
        return None;
    }
    let host = ::service_common::data_plane_addressing::host_only(authority_of(addressed)?)
        .to_ascii_lowercase();
    let names = endpoint_certificate_names(&host)?;
    let covered = names.iter().any(|name| {
        ::service_common::acm_certificate_key_material::name_covers(name, &host)
    });
    if covered {
        return None;
    }
    // Read for the report alone: what the flag waives is the AUTHORITY check, so a failure of
    // the HOSTNAME check is reported the same way whether it is set or not, and the log says
    // so rather than leaving a developer who set it wondering why it changed nothing.
    let waived = integration
        .tls_config
        .as_ref()
        .is_some_and(|tls| tls.insecure_skip_verification);
    Some(format!(
        "the certificate the endpoint presents is issued for {}, which does not name the host \
         {host} the integration's uri addresses, so the connection to the backend cannot be \
         completed{}",
        names.join(" or "),
        if waived {
            ", and insecureSkipVerification waives the certificate authority check alone"
        } else {
            ""
        }
    ))
}

/// The names the certificate presented at the endpoint `host` is issued for — the endpoint's
/// own domain name and the single-label wildcard above it — or `None` for a host whose
/// endpoint domain this emulator cannot place.
///
/// `host` carries no userinfo and no port (see [`unnamed_by_the_endpoint_certificate`]) and is
/// lower-cased.
fn endpoint_certificate_names(host: &str) -> Option<Vec<String>> {
    let zone = ::service_common::data_plane_addressing::AWS_ENDPOINT_DNS_SUFFIXES
        .into_iter()
        .find(|suffix| host.ends_with(suffix))?;
    let in_front = host.strip_suffix(zone)?;
    if in_front.is_empty() {
        return None;
    }
    let labels: Vec<&str> = in_front.split('.').collect();
    let start = endpoint_domain_start(&labels)?;
    let endpoint = format!("{}{zone}", labels.get(start..)?.join("."));
    Some(vec![format!("*.{endpoint}"), endpoint])
}

/// WHICH LABEL of an AWS endpoint host the endpoint's own domain name begins at: everything in
/// front of it addresses a RESOURCE at that endpoint, which is what the endpoint's wildcard
/// name covers one label of.
///
/// `labels` is the host's labels in front of the zone AWS publishes the endpoint in, and the
/// answer is an index into them. The endpoint's domain is placed by its REGION label, since
/// that is the one part of an endpoint name whose spelling is fixed by a grammar rather than by
/// a service's own choice of label ([`names_a_region`]): the endpoint's own SERVICE label is
/// the one in front of the Region, past any endpoint-variant label AWS publishes between the
/// two ([`ENDPOINT_VARIANT_LABELS`]) — `{bucket}.s3.{region}`,
/// `{bucket}.s3.dualstack.{region}`, `{endpoint-id}.execute-api.{region}.vpce` — and
/// everything behind the Region belongs to the zone the endpoint is published in. A host
/// carrying no Region label at all is a GLOBAL endpoint, whose last label in front of the zone
/// is its service's (`iam.amazonaws.com`, `s3.amazonaws.com`).
///
/// `None` for a host carrying no label in front of the endpoint domain that reading places,
/// and for a host with no label at all to name a service by: nothing is then established about
/// which names a certificate there would carry, and nothing is refused for it.
fn endpoint_domain_start(labels: &[&str]) -> Option<usize> {
    let Some(region) = labels.iter().position(|label| names_a_region(label)) else {
        return labels.len().checked_sub(1);
    };
    let mut service = region;
    while service > 0
        && labels
            .get(service - 1)
            .is_some_and(|label| ENDPOINT_VARIANT_LABELS.contains(label))
    {
        service -= 1;
    }
    service.checked_sub(1)
}

/// The labels AWS publishes an endpoint VARIANT of a service under, between that service's own
/// label and the Region's.
///
/// AWS's endpoint variants are the FIPS and the dual-stack ones, and a variant is spelled
/// either into the service's own label (`s3-fips`, which needs nothing here) or as a label of
/// its own, which is these. Source: the private DNS names AWS publishes for a Region's own
/// endpoint services, which carry the dual-stack spelling of each endpoint beside the plain one
/// (`*.s3` and `*.s3.dualstack`).
const ENDPOINT_VARIANT_LABELS: &[&str] = &["dualstack", "fips"];

/// Whether `label` is an AWS REGION label.
///
/// The grammar is the one every Region AWS publishes an endpoint for is spelled in: a
/// geography, one or more direction or purpose parts, and a number, separated by hyphens
/// (`us-west-2`, `ap-southeast-1`, `us-gov-east-1`, `us-iso-east-1`). The label's characters
/// are the ones a Region label is composed of at all
/// (`service_common::arn::region_label`, `[a-z0-9-]` within its own bound), so a value this
/// answers `true` for is a Region label in that reading too.
fn names_a_region(label: &str) -> bool {
    if ::service_common::arn::region_label(label).is_none() {
        return false;
    }
    let mut parts = label.split('-');
    let geography = parts.next().unwrap_or_default();
    let rest: Vec<&str> = parts.collect();
    let (Some(number), Some(middle)) = (rest.last(), rest.len().checked_sub(1)) else {
        return false;
    };
    // At least one part between the geography and the number, every one of them alphabetic,
    // and a number that is digits alone: `us-west-2` is a Region and `execute-api`,
    // `s3-accesspoint` and `dualstack` are not.
    middle >= 1
        && !geography.is_empty()
        && geography.bytes().all(|byte| byte.is_ascii_lowercase())
        && rest[..middle]
            .iter()
            .all(|part| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_lowercase()))
        && !number.is_empty()
        && number.bytes().all(|byte| byte.is_ascii_digit())
}

#[cfg(test)]
mod tests {
    use crate::ops::types::TlsConfig;

    use super::*;

    /// One HTTPS backend host and whether the certificate presented at the endpoint it
    /// addresses NAMES it.
    struct Dialled {
        case: &'static str,
        host: &'static str,
        /// Whether the connection to it can be completed: `true` where a certificate at that
        /// endpoint covers the host, and for every host this emulator places no endpoint
        /// certificate for at all.
        named: bool,
    }

    /// RULE: a certificate name's leftmost `*` label covers exactly ONE label, so an endpoint's
    /// certificate — its own domain name and that wildcard above it — names a host carrying at
    /// most one label in front of the endpoint and no host carrying more.
    ///
    /// The rows span what the rule generalises over: how many labels the name in front of the
    /// endpoint spans (none, one, two, three), which service and which Region the endpoint
    /// belongs to, the zones AWS publishes endpoints in, the dual-stack spelling of an
    /// endpoint, an endpoint published in the private zone an interface endpoint's own DNS
    /// name sits in, a global endpoint with no Region label at all, the case the host is
    /// written in, and the hosts no endpoint certificate is placed for.
    #[test]
    fn an_endpoints_certificate_names_one_label_in_front_of_it() {
        let rows: &[Dialled] = &[
            Dialled {
                case: "the endpoint's own regional host",
                host: "s3.us-west-2.amazonaws.com",
                named: true,
            },
            Dialled {
                case: "one label in front of the endpoint",
                host: "quarterly-reports.s3.us-west-2.amazonaws.com",
                named: true,
            },
            Dialled {
                case: "a name spanning two labels in front of the endpoint",
                host: "quarterly.reports.s3.us-west-2.amazonaws.com",
                named: false,
            },
            Dialled {
                case: "a name spanning three labels in front of the endpoint",
                host: "a.b.c.s3.eu-central-1.amazonaws.com",
                named: false,
            },
            Dialled {
                case: "one label in front of another service's endpoint",
                host: "a1b2c3d4e5.execute-api.ap-southeast-1.amazonaws.com",
                named: true,
            },
            Dialled {
                case: "two labels in front of another service's endpoint",
                host: "stage.a1b2c3d4e5.execute-api.ap-southeast-1.amazonaws.com",
                named: false,
            },
            Dialled {
                case: "one label in front of an endpoint in another zone",
                host: "pxl4kq2.lambda-url.us-east-1.on.aws",
                named: true,
            },
            Dialled {
                case: "two labels in front of an endpoint in another zone",
                host: "pxl4kq2.extra.lambda-url.us-east-1.on.aws",
                named: false,
            },
            Dialled {
                case: "one label in front of a dual-stack endpoint",
                host: "quarterly-reports.s3.dualstack.us-west-2.amazonaws.com",
                named: true,
            },
            Dialled {
                case: "two labels in front of a dual-stack endpoint",
                host: "quarterly.reports.s3.dualstack.us-west-2.amazonaws.com",
                named: false,
            },
            Dialled {
                case: "the dual-stack endpoint's own host",
                host: "s3.dualstack.us-west-2.amazonaws.com",
                named: true,
            },
            Dialled {
                case: "one label in front of a FIPS endpoint spelled as a label of its own",
                host: "quarterly-reports.s3.fips.us-west-2.amazonaws.com",
                named: true,
            },
            Dialled {
                case: "one label in front of a FIPS endpoint spelled into the service's label",
                host: "quarterly-reports.s3-fips.us-west-2.amazonaws.com",
                named: true,
            },
            Dialled {
                case: "two labels in front of a FIPS endpoint",
                host: "quarterly.reports.s3-fips.us-west-2.amazonaws.com",
                named: false,
            },
            Dialled {
                case: "one label in front of an endpoint published in a private zone",
                host: "vpce-0123456789abcdef0.execute-api.us-east-1.vpce.amazonaws.com",
                named: true,
            },
            Dialled {
                case: "two labels in front of an endpoint published in a private zone",
                host: "extra.vpce-0123456789abcdef0.execute-api.us-east-1.vpce.amazonaws.com",
                named: false,
            },
            Dialled {
                case: "a global endpoint's own host",
                host: "iam.amazonaws.com",
                named: true,
            },
            Dialled {
                case: "one label in front of a global endpoint",
                host: "quarterly-reports.s3.amazonaws.com",
                named: true,
            },
            Dialled {
                case: "two labels in front of a global endpoint",
                host: "quarterly.reports.s3.amazonaws.com",
                named: false,
            },
            Dialled {
                case: "the host written in another case",
                host: "QUARTERLY.REPORTS.s3.US-WEST-2.amazonaws.com",
                named: false,
            },
            Dialled {
                case: "a host outside the zones AWS publishes endpoints in",
                host: "a.b.c.example.com",
                named: true,
            },
            Dialled {
                case: "an address rather than a name",
                host: "192.0.2.10",
                named: true,
            },
            Dialled {
                case: "a zone with no label in front of it",
                host: "amazonaws.com",
                named: true,
            },
        ];
        for row in rows {
            let addressed = format!("https://{}/x", row.host);
            let refused =
                unnamed_by_the_endpoint_certificate(&addressed, &GetIntegrationOutput::default());
            assert_eq!(
                refused.is_none(),
                row.named,
                "case {:?}: expected the endpoint's certificate to name the host: {}, got \
                 {refused:?}",
                row.case,
                row.named
            );
        }
    }

    /// One address an integration states, with what that integration states about the
    /// connection to it, and whether the connection can be made.
    struct Stated {
        case: &'static str,
        addressed: &'static str,
        /// The integration's `tlsConfig.insecureSkipVerification`, for the rows that state a
        /// `tlsConfig` at all.
        insecure_skip_verification: Option<bool>,
        /// The integration's `connectionType`.
        connection_type: Option<&'static str>,
        reachable: bool,
    }

    /// RULE: the hostname check is performed on the TLS scheme alone, is not waived by
    /// `insecureSkipVerification` — which waives the certificate-authority check only — and is
    /// not applied to a private integration, whose `uri` "is not used for routing".
    #[test]
    fn the_hostname_check_is_waived_by_nothing_an_integration_states() {
        let rows: &[Stated] = &[
            Stated {
                case: "a host no certificate at the endpoint names",
                addressed: "https://quarterly.reports.s3.us-west-2.amazonaws.com/",
                insecure_skip_verification: None,
                connection_type: None,
                reachable: false,
            },
            Stated {
                case: "the same host with insecureSkipVerification set",
                addressed: "https://quarterly.reports.s3.us-west-2.amazonaws.com/",
                insecure_skip_verification: Some(true),
                connection_type: None,
                reachable: false,
            },
            Stated {
                case: "the same host with insecureSkipVerification explicitly off",
                addressed: "https://quarterly.reports.s3.us-west-2.amazonaws.com/",
                insecure_skip_verification: Some(false),
                connection_type: None,
                reachable: false,
            },
            Stated {
                case: "the same host over a connectionType of INTERNET",
                addressed: "https://quarterly.reports.s3.us-west-2.amazonaws.com/",
                insecure_skip_verification: Some(true),
                connection_type: Some("INTERNET"),
                reachable: false,
            },
            Stated {
                case: "the same host reached over a private connection",
                addressed: "https://quarterly.reports.s3.us-west-2.amazonaws.com/",
                insecure_skip_verification: Some(true),
                connection_type: Some(VPC_LINK_CONNECTION_TYPE),
                reachable: true,
            },
            Stated {
                case: "the same host over a scheme that presents no certificate",
                addressed: "http://quarterly.reports.s3.us-west-2.amazonaws.com/",
                insecure_skip_verification: None,
                connection_type: None,
                reachable: true,
            },
            Stated {
                case: "a host with a port the endpoint's certificate names",
                addressed: "https://quarterly-reports.s3.us-west-2.amazonaws.com:8443/",
                insecure_skip_verification: None,
                connection_type: None,
                reachable: true,
            },
            Stated {
                case: "a host with a port that no certificate there names",
                addressed: "https://quarterly.reports.s3.us-west-2.amazonaws.com:8443/",
                insecure_skip_verification: None,
                connection_type: None,
                reachable: false,
            },
        ];
        for row in rows {
            let integration = GetIntegrationOutput {
                tls_config: row
                    .insecure_skip_verification
                    .map(|insecure_skip_verification| TlsConfig {
                        insecure_skip_verification,
                    }),
                connection_type: row.connection_type.map(str::to_string),
                ..GetIntegrationOutput::default()
            };
            let refused = unnamed_by_the_endpoint_certificate(row.addressed, &integration);
            assert_eq!(
                refused.is_none(),
                row.reachable,
                "case {:?}: expected the connection to be made: {}, got {refused:?}",
                row.case,
                row.reachable
            );
        }
    }
}
