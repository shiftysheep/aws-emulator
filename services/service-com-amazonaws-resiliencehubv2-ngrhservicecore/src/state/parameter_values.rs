// SPDX-License-Identifier: CC0-1.0

//! The VALUE grammar a test template declares for one of its parameters, and the refusal a
//! value outside it is answered with.
//!
//! A template's parameter schema states more than which keys a test may be configured with:
//! each parameter also accepts values of one FORM, which is what the template publishes about
//! it ([`super::test_template_catalog`]) and what the service holds a configuration to. The
//! modelled `TestParameters` map constrains cardinality and key syntax only
//! (`smithy_query(query="shape", shape="TestParameters")`), so the per-parameter form lives
//! here, declared on the catalog row that publishes the parameter
//! ([`super::TestTemplateParameterSpec::value_grammar`]) and enforced wherever a parameter map
//! is graded ([`super::parameter_rejection`]) — on the create that states a test's whole
//! configuration and on the update that patches it alike.
//!
//! A parameter declaring NO grammar accepts any value its type admits: nothing published about
//! it fixes a form, and a form nothing published is not this emulator's to invent.

/// The form a parameter's values take, for the parameters whose template publishes one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParameterValueGrammar {
    /// A DEPENDENCY the test blocks traffic to — the value of a `dependencies` parameter,
    /// published as the "DNS domain names" a run drops traffic to. The service accepts such a
    /// dependency written as a DNS hostname, as an IPv4 address, or as an IPv4 CIDR block, and
    /// refuses every other value with [`Self::refusal`].
    DependencyTarget,
}

impl ParameterValueGrammar {
    /// Whether `value` is of this form.
    pub fn accepts(self, value: &str) -> bool {
        match self {
            Self::DependencyTarget => {
                is_ipv4_address(value) || is_ipv4_cidr(value) || is_dns_hostname(value)
            }
        }
    }

    /// The sentence a value outside this form is refused with — fixed text for the error
    /// class, naming what the parameter accepts and no part of the value that was sent.
    pub fn refusal(self) -> &'static str {
        match self {
            Self::DependencyTarget => INVALID_DEPENDENCY_MESSAGE,
        }
    }
}

/// The refusal MESSAGE for a dependency value that is none of the three forms a dependency is
/// written in. Entirely fixed text: a caller fixes this by writing the dependency in one of
/// the forms the sentence names, so neither the value nor the parameter is in it.
pub const INVALID_DEPENDENCY_MESSAGE: &str =
    "Invalid dependency value. Must be a valid DNS hostname, IPv4 address, or IPv4 CIDR.";

/// The longest a DNS name is in the form it is WRITTEN in: a name is at most 255 octets on the
/// wire, of which the root label and the length octet of the first label take two, so 253
/// characters of dot-separated labels (RFC 1035 §2.3.4, "the total number of octets that
/// represent a domain name ... is limited to 255").
const MAX_DNS_NAME_LENGTH: usize = 253;

/// The longest ONE label of a DNS name is, as the tree states it once
/// ([`::service_common::data_plane_addressing::MAX_DNS_LABEL_LENGTH`], RFC 1035's 63 octets).
/// It is the bound a long name breaks first, and the reason a value of one very long run of
/// characters is no hostname however long the whole of it is.
const MAX_DNS_LABEL_LENGTH: usize = ::service_common::data_plane_addressing::MAX_DNS_LABEL_LENGTH;

/// Whether `value` is an IPv4 address in dotted-quad form, read by the standard library's own
/// parser so that leading zeros, a missing octet and an octet above 255 are each refused the
/// way every other reader of an IPv4 address refuses them.
fn is_ipv4_address(value: &str) -> bool {
    value.parse::<::std::net::Ipv4Addr>().is_ok()
}

/// Whether `value` is an IPv4 CIDR block — an address and a prefix length — read by the `ipnet`
/// crate, which is the maintained reading of an IP prefix this tree takes rather than a second
/// hand-written one. A value carrying no `/` is an address rather than a block, so it is read
/// as one ([`is_ipv4_address`]).
fn is_ipv4_cidr(value: &str) -> bool {
    value.contains('/') && value.parse::<::ipnet::Ipv4Net>().is_ok()
}

/// Whether `value` is a DNS hostname: a name of at least two labels in DNS's preferred name
/// syntax, within the length a name and each of its labels is published under.
///
/// The syntax itself is the tree's ONE reading of a name a DNS zone is published under
/// ([`::service_common::email_address::is_preferred_domain_name`]) — labels of letters, digits
/// and interior hyphens, with a top-level label carrying a letter — so this service and every
/// other one holding a caller to a domain name answer alike. The LENGTHS are added on top of
/// it, because a name longer than DNS carries, or carrying a label longer than one, is not a
/// name any resolver could answer for however well formed its characters are.
fn is_dns_hostname(value: &str) -> bool {
    value.len() <= MAX_DNS_NAME_LENGTH
        && value
            .split('.')
            .all(|label| label.len() <= MAX_DNS_LABEL_LENGTH)
        && ::service_common::email_address::is_preferred_domain_name(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The widest an IPv4 CIDR block's prefix length is: an IPv4 address is 32 bits, so `/32`
    /// is one address and `/0` is every address. The rows below sit either side of it.
    const MAX_IPV4_PREFIX_LENGTH: u8 = 32;

    /// RULE: a dependency is accepted exactly when it is a DNS hostname, an IPv4 address or an
    /// IPv4 CIDR block, whichever of the three forms it is written in.
    #[test]
    fn a_dependency_is_one_of_the_three_published_forms() {
        let long_label = "d".repeat(MAX_DNS_LABEL_LENGTH + 1);
        let longest_label = "d".repeat(MAX_DNS_LABEL_LENGTH);
        // Two names whose labels are all well inside the label bound, so only the NAME's own
        // length decides them: one exactly at the published bound and one a character past it.
        let longest_name = format!("{}a.example.com", "sub.".repeat(60));
        let over_long_name = format!("{}aa.example.com", "sub.".repeat(60));
        assert_eq!(
            (longest_name.len(), over_long_name.len()),
            (MAX_DNS_NAME_LENGTH, MAX_DNS_NAME_LENGTH + 1),
            "the two length cases must sit on either side of the bound"
        );
        let rows: [(&str, String, bool); 20] = [
            ("a two-label hostname", "example.com".to_string(), true),
            (
                "a hostname of several labels",
                "api.checkout.example.com".to_string(),
                true,
            ),
            (
                "a hostname with interior hyphens and digits",
                "db-01.eu-west-1.example.net".to_string(),
                true,
            ),
            (
                "a label at the published length bound",
                format!("{longest_label}.example.com"),
                true,
            ),
            (
                "a label one past that bound",
                format!("{long_label}.example.com"),
                false,
            ),
            (
                "one run of characters, no label separator",
                "d".repeat(MAX_DNS_LABEL_LENGTH * 3),
                false,
            ),
            ("a name at the published name bound", longest_name, true),
            (
                "a name one past the published name bound",
                over_long_name,
                false,
            ),
            ("a single label", "localhost".to_string(), false),
            ("an empty value", String::new(), false),
            ("a label that is only a hyphen", "-.com".to_string(), false),
            (
                "a label ending in a hyphen",
                "checkout-.example.com".to_string(),
                false,
            ),
            ("an IPv4 address", "10.0.4.17".to_string(), true),
            ("the broadcast address", "255.255.255.255".to_string(), true),
            ("an octet above 255", "10.0.4.256".to_string(), false),
            ("an IPv4 CIDR block", "10.0.0.0/16".to_string(), true),
            ("a CIDR at the widest prefix", "0.0.0.0/0".to_string(), true),
            (
                "a CIDR at the narrowest prefix",
                format!("10.0.4.17/{MAX_IPV4_PREFIX_LENGTH}"),
                true,
            ),
            (
                "a prefix one past the widest",
                format!("10.0.0.0/{}", MAX_IPV4_PREFIX_LENGTH + 1),
                false,
            ),
            ("a block with no prefix at all", "10.0.0.0/".to_string(), false),
        ];
        for (case, value, expected) in rows {
            let accepted = ParameterValueGrammar::DependencyTarget.accepts(&value);
            assert_eq!(
                accepted, expected,
                "case {case:?}: expected {expected:?}, got {accepted:?} for {value:?}"
            );
        }
    }

    /// RULE: the refusal states the form, and nothing of the value that was sent.
    #[test]
    fn the_refusal_states_the_accepted_forms_alone() {
        let message = ParameterValueGrammar::DependencyTarget.refusal();
        assert_eq!(
            message,
            "Invalid dependency value. Must be a valid DNS hostname, IPv4 address, or IPv4 \
             CIDR.",
            "unexpected wording {message:?}"
        );
    }
}
