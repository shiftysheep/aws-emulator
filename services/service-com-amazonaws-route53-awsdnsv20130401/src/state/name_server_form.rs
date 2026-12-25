// SPDX-License-Identifier: CC0-1.0

//! The FORM of a Route 53 name server's host name: which names belong to Route 53's own
//! name-server namespace, and which of those are a name server it actually publishes.
//!
//! The Route 53 Developer Guide ("NS and SOA Records that Route 53 Creates for a Hosted
//! Zone") describes a zone's delegation set as four name servers named
//! `ns-<n>.awsdns-<n>.<tld>`, one in each of the `com`, `net`, `org` and `co.uk` top-level
//! domains — which is what
//! [`crate::state::ComAmazonawsRoute53Awsdnsv20130401State::mint_name_servers`] mints, out of
//! [`TLDS`] below.
//!
//! Two readings of that form are needed, and they are not the same question:
//!
//! * [`in_the_namespace`] — whether a name CLAIMS to be a Route 53 name server at all,
//!   which is the subject of the guardrail that "rejects an NS record whose value looks like
//!   a Route 53 name server but isn't one" (`ChangeGuardrail$Name`);
//! * [`is_well_formed`] — whether it is one of the names Route 53 publishes, which is the
//!   other half of that guardrail and the precondition of the guardrail that "rejects an NS
//!   record that delegates a subdomain to Route 53 name servers that don't host it".
//!
//! Both read the name alone; WHICH zone a well-formed name server actually serves is a fact
//! of the store, read where that guardrail is evaluated
//! ([`crate::state::change_guardrails`]).

/// The top-level domains Route 53's name servers stand in, one per name server of a
/// delegation set.
pub const TLDS: [&str; 4] = ["com", "net", "org", "co.uk"];

/// The FORMS Route 53 publishes its name servers under, as the service's own refusal of a
/// malformed one states them ([`crate::state::change_guardrails`]).
///
/// A name server's name is `ns-<num>.<operator label>-<num>.<tld>`: the operator label names
/// the partition whose name servers it is one of (`awsdns` in the commercial partition,
/// `awsdns-cn` in China, `awsdns-eusc` in the European sovereign partition, `awsdns-us-gov` in
/// GovCloud), and the top-level domain is one of the ones Route 53 publishes them in. The set
/// is WIDER than [`TLDS`], the four a delegation set of THIS emulator is minted out of: the
/// grammar is what the service tells a caller is acceptable across its partitions, while
/// [`TLDS`] is what one delegation set uses.
///
/// Stated as the refusal states it, with the alternatives in the order the service lists them,
/// because the grammar IS the actionable content of that refusal: it is what tells a caller
/// which forms are accepted.
pub const VALID_FORMATS: &str = "ns-{num}.{awsdns|awsdns-cn|awsdns-eusc|awsdns-us-gov}-{num}.\
                                 {biz|cn|co.uk|com|de|eu|fr|net|nl|org|us}";

/// The first label of a Route 53 name server's name.
const HOST_LABEL_PREFIX: &str = "ns-";

/// The second label's prefix, which is what puts a name in Route 53's name-server namespace.
const NAMESPACE_LABEL_PREFIX: &str = "awsdns";

/// The labels of `name`, with a trailing dot and letter case dropped, so a value written in
/// any spelling of the same name reads as the same labels.
fn labels(name: &str) -> Vec<String> {
    name.trim_end_matches('.')
        .split('.')
        .map(str::to_ascii_lowercase)
        .collect()
}

/// Whether `name` CLAIMS to be a Route 53 name server: its second label stands in Route 53's
/// own name-server namespace (`awsdns…`).
///
/// This is the net the format guardrail casts — a name that claims nothing about Route 53 is
/// some other operator's name server and no business of that check — and it is deliberately
/// wider than [`is_well_formed`]: the names it catches that are not well formed are exactly
/// the ones that "look like a Route 53 name server but aren't one".
#[must_use]
pub fn in_the_namespace(name: &str) -> bool {
    labels(name)
        .get(1)
        .is_some_and(|label| label.starts_with(NAMESPACE_LABEL_PREFIX))
}

/// Whether `name` is one of the name-server names Route 53 publishes:
/// `ns-<digits>.awsdns-<digits>.<tld>`, with `tld` one of [`TLDS`].
#[must_use]
pub fn is_well_formed(name: &str) -> bool {
    let labels = labels(name);
    let numbered = |label: &str, prefix: &str| {
        label
            .strip_prefix(prefix)
            .is_some_and(|digits| !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()))
    };
    let Some(host) = labels.first() else {
        return false;
    };
    let Some(namespace) = labels.get(1) else {
        return false;
    };
    let tld = labels[2.min(labels.len())..].join(".");
    numbered(host, HOST_LABEL_PREFIX)
        && numbered(namespace, &format!("{NAMESPACE_LABEL_PREFIX}-"))
        && TLDS.contains(&tld.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A name Route 53 publishes is well formed and in the namespace; a name that claims the
    /// namespace without being one of those names is in the namespace and NOT well formed;
    /// and a name that claims nothing about Route 53 is neither.
    #[test]
    fn the_two_readings_of_a_name_server_name() {
        // (case, the name, in the namespace, well formed)
        let rows: [(&str, &str, bool, bool); 12] = [
            ("a published name server", "ns-1.awsdns-00.com", true, true),
            ("one in the two-label TLD", "ns-2048.awsdns-63.co.uk", true, true),
            ("one written fully qualified and upper case", "NS-7.AWSDNS-12.ORG.", true, true),
            ("one in the remaining TLD", "ns-512.awsdns-01.net", true, true),
            ("a host label that is not numbered", "nsone.awsdns-00.com", true, false),
            ("a namespace label that is not numbered", "ns-1.awsdns-xx.com", true, false),
            ("a namespace label with no number at all", "ns-1.awsdns.com", true, false),
            ("a TLD Route 53 does not use", "ns-1.awsdns-00.io", true, false),
            ("a longer name under the namespace", "ns-1.awsdns-00.example.com", true, false),
            ("another operator's name server", "ns1.example.net", false, false),
            ("a bare host name", "localhost", false, false),
            ("the zone's own apex", "example.com", false, false),
        ];
        for (case, name, namespaced, well_formed) in rows {
            assert_eq!(
                in_the_namespace(name),
                namespaced,
                "case {case:?} ({name:?}): expected in_the_namespace {namespaced}, got {}",
                in_the_namespace(name)
            );
            assert_eq!(
                is_well_formed(name),
                well_formed,
                "case {case:?} ({name:?}): expected is_well_formed {well_formed}, got {}",
                is_well_formed(name)
            );
        }
    }
}
