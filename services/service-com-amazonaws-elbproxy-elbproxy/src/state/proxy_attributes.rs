// SPDX-License-Identifier: CC0-1.0

//! The ATTRIBUTES a proxy carries: the attributes this service defines, the value each one
//! has when nothing has been written to it, and the one reading of a write of them.
//!
//! A proxy's attributes are a FIXED set rather than a free key-value bag: `GetProxyAttributes`
//! answers "the attributes for the proxy ... including their default values"
//! (`ProxyAttributeDetailsList`), and every answer the model's own examples carry lists the
//! same keys whichever one of them a request wrote
//! (`smithy_query(query="operation",operation="GetProxyAttributes,UpdateProxyAttributes")`,
//! whose examples are the source of [`PROXY_ATTRIBUTES`] below). So a read reports every
//! attribute this service defines — the value last written for it, or the one it has until
//! something is — and a write names attributes out of that same set.
//!
//! The stored side is the proxy's own [`super::Proxy::attributes`] map, which holds ONLY the
//! keys a caller has written: everything else a read reports is the attribute's own default,
//! so a value a write never set cannot be mistaken for one it did.

use std::collections::BTreeMap;

use crate::ops::types::AttributeDetails;

use super::Proxy;

/// The two values a yes/no attribute carries, in the spelling the attributes' own defaults
/// and the model's examples write them in.
pub const BOOLEAN_ATTRIBUTE_VALUES: &[&str] = &["true", "false"];

/// The attribute that decides whether a proxy may be DELETED.
pub const DELETION_PROTECTION_ENABLED: &str = "deletion_protection.enabled";

/// The value an attribute of [`BOOLEAN_ATTRIBUTE_VALUES`] carries when it is ON.
pub const ATTRIBUTE_ON: &str = "true";

/// One attribute a proxy carries.
#[derive(Debug)]
pub struct ProxyAttributeSpec {
    /// The key a write names this attribute by and a read reports it under.
    pub key: &'static str,
    /// The value this attribute has until something is written to it, as the
    /// `defaultValue` a read reports beside it — and `None` for an attribute this service
    /// reports no default for, whose unwritten value is the empty string
    /// ([`ProxyAttributeSpec::unwritten_value`]).
    pub default_value: Option<&'static str>,
    /// The values this attribute admits, for an attribute whose value set is a closed one,
    /// and `None` for one whose value is free text.
    pub admitted_values: Option<&'static [&'static str]>,
}

impl ProxyAttributeSpec {
    /// The value this attribute has while nothing has been written to it: its default, or
    /// the empty string when it has none — `value` is `@required` of every entry a read
    /// reports (`smithy_query(query="shape",shape="AttributeDetails")`), so an attribute
    /// nobody has written still reports a value.
    pub fn unwritten_value(&self) -> &'static str {
        self.default_value.unwrap_or_default()
    }

    /// The refusal `value` earns on this attribute, or `None` when this attribute may carry
    /// it.
    pub fn value_refusal(&self, value: &str) -> Option<String> {
        let admitted = self.admitted_values?;
        (!admitted.contains(&value)).then(|| attribute_value_message(value, admitted))
    }
}

/// Every attribute a proxy carries, in the key order a read reports them in.
///
/// Source: the answers the model's own examples carry for `GetProxyAttributes` and
/// `UpdateProxyAttributes`
/// (`smithy_query(query="operation",operation="GetProxyAttributes,UpdateProxyAttributes")`,
/// `examples_available`), each of which lists these keys with these defaults — and lists
/// them in key order, which is the order this collection is written in and therefore the
/// order [`attribute_details_of`] reports.
pub static PROXY_ATTRIBUTES: &[ProxyAttributeSpec] = &[
    ProxyAttributeSpec {
        key: "ddos_protection.syn_cookie.mode",
        default_value: Some("reactive"),
        admitted_values: None,
    },
    ProxyAttributeSpec {
        key: DELETION_PROTECTION_ENABLED,
        default_value: Some("false"),
        admitted_values: Some(BOOLEAN_ATTRIBUTE_VALUES),
    },
    ProxyAttributeSpec {
        key: "envoy.component_log_level",
        default_value: Some(""),
        admitted_values: None,
    },
    ProxyAttributeSpec {
        key: "envoy.log_level",
        default_value: Some("warn"),
        admitted_values: None,
    },
    ProxyAttributeSpec {
        key: "waf.fail_open.enabled",
        default_value: Some("false"),
        admitted_values: Some(BOOLEAN_ATTRIBUTE_VALUES),
    },
    ProxyAttributeSpec {
        key: "waf.web_acl_arn",
        default_value: None,
        admitted_values: None,
    },
];

/// The attribute `key` names, or `None` when this service defines no attribute under that
/// key.
pub fn proxy_attribute(key: &str) -> Option<&'static ProxyAttributeSpec> {
    PROXY_ATTRIBUTES.iter().find(|spec| spec.key == key)
}

/// The message a write naming an attribute this service does not define is refused with:
/// the key the request named, which is the one thing the caller can act on.
pub fn unrecognized_attribute_key_message(key: &str) -> String {
    format!("Proxy attribute key '{key}' is not recognized")
}

/// The message a value outside an attribute's own value set is refused with: the value sent
/// and the values that attribute admits.
pub fn attribute_value_message(value: &str, admitted: &[&str]) -> String {
    format!("'{value}' must be one of [{}]", admitted.join(", "))
}

/// The refusal a write of the attributes `written` yields earns, or `None` when every
/// entry names an attribute this service defines and carries a value that attribute admits.
///
/// The WHOLE write is refused rather than the offending entry dropped from it, so a call
/// carrying one leaves the proxy's attributes exactly as they were. One reading for every
/// operation that writes attributes — `CreateProxy` as well as `UpdateProxyAttributes` —
/// because which attributes a proxy HAS is a fact about the proxy rather than about the
/// call that set one.
pub fn attribute_write_refusal<'a>(
    mut written: impl Iterator<Item = (&'a str, &'a str)>,
) -> Option<String> {
    written.find_map(|(key, value)| match proxy_attribute(key) {
        None => Some(unrecognized_attribute_key_message(key)),
        Some(spec) => spec.value_refusal(value),
    })
}

/// Every attribute of a proxy whose written attributes are `held`, as a read reports them:
/// each attribute this service defines, the value written for it or the one it carries
/// until something is, and the default it has where it has one.
pub fn attribute_details_of(held: &BTreeMap<String, String>) -> Vec<AttributeDetails> {
    PROXY_ATTRIBUTES
        .iter()
        .map(|spec| AttributeDetails {
            key: spec.key.to_string(),
            value: held
                .get(spec.key)
                .map_or(spec.unwritten_value(), String::as_str)
                .to_string(),
            default_value: spec.default_value.map(str::to_string),
        })
        .collect()
}

/// The message a delete of a proxy whose deletion protection is ON is refused with: the
/// proxy it was aimed at, under the rule it broke.
///
/// The proxy is named by its NAME, which is what distinguishes it to the caller that chose
/// it, rather than by the identifier the request echoed — the sentence states the attribute
/// that stopped the delete and what has to change for it to go through.
pub fn deletion_protection_message(name: &str) -> String {
    format!("Proxy {name} has deletion protection enabled and cannot be deleted.")
}

impl Proxy {
    /// The value this proxy carries for the attribute `key` names: what was written for it,
    /// or the value it has until something is. An empty string for a key this service
    /// defines no attribute under, which no caller can write.
    pub fn attribute(&self, key: &str) -> &str {
        self.attributes.get(key).map_or_else(
            || proxy_attribute(key).map_or("", ProxyAttributeSpec::unwritten_value),
            String::as_str,
        )
    }

    /// This proxy's attributes as a read reports them ([`attribute_details_of`]).
    pub fn attribute_details(&self) -> Vec<AttributeDetails> {
        attribute_details_of(&self.attributes)
    }

    /// Whether this proxy's deletion protection is on, which is what the attribute
    /// [`DELETION_PROTECTION_ENABLED`] carries.
    pub fn deletion_protection_enabled(&self) -> bool {
        self.attribute(DELETION_PROTECTION_ENABLED) == ATTRIBUTE_ON
    }

    /// Write `written` onto this proxy's attributes, leaving every attribute it does not
    /// name as it was: "attributes that you don't specify are unchanged"
    /// (`UpdateProxyAttributesRequest$attributes`).
    pub fn write_attributes(&mut self, written: impl Iterator<Item = (String, String)>) {
        for (key, value) in written {
            self.attributes.insert(key, value);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One row of the read table: the case, the attributes the proxy holds, and the keys
    /// whose reported value is the written one.
    type ReadRow = (
        &'static str,
        BTreeMap<String, String>,
        &'static [(&'static str, &'static str)],
    );

    /// One row of the refusal table: the case, the attributes the write names, and the
    /// refusal it earns.
    type RefusalRow = (
        &'static str,
        &'static [(&'static str, &'static str)],
        Option<String>,
    );

    /// RULE: the attributes a proxy carries are a fixed set, listed once, in the key order
    /// a read reports them in.
    #[test]
    fn the_catalog_is_in_key_order_and_names_each_attribute_once() {
        let keys: Vec<&str> = PROXY_ATTRIBUTES.iter().map(|spec| spec.key).collect();
        let mut sorted = keys.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(
            keys, sorted,
            "the catalog is in key order with no key twice, got {keys:?}"
        );
        for spec in PROXY_ATTRIBUTES {
            assert!(
                !spec.key.is_empty() && spec.key.len() <= 1024,
                "case {:?}: a key is 1..1024 characters (`ProxyAttributeKey`)",
                spec.key
            );
            if let Some(default) = spec.default_value {
                assert!(
                    default.len() <= 2048,
                    "case {:?}: a value is at most 2048 characters (`ProxyAttributeValue`)",
                    spec.key
                );
            }
        }
    }

    /// RULE: a read reports EVERY attribute this service defines — the value written for it
    /// where one was written and the value it carries until then where none was — whatever
    /// the proxy happens to hold.
    #[test]
    fn a_read_reports_every_attribute_with_the_written_value_or_the_unwritten_one() {
        let written = |pairs: &[(&str, &str)]| -> BTreeMap<String, String> {
            pairs
                .iter()
                .map(|(key, value)| (key.to_string(), value.to_string()))
                .collect()
        };
        // (case, what the proxy holds, the keys whose reported value is the written one)
        let rows: &[ReadRow] = &[
            ("nothing written", written(&[]), &[]),
            (
                "one attribute written",
                written(&[(DELETION_PROTECTION_ENABLED, "true")]),
                &[(DELETION_PROTECTION_ENABLED, "true")],
            ),
            (
                "an attribute written back to its own default",
                written(&[("envoy.log_level", "warn")]),
                &[("envoy.log_level", "warn")],
            ),
            (
                "the attribute this service reports no default for",
                written(&[(
                    "waf.web_acl_arn",
                    "arn:aws:wafv2:us-west-2:123456789012:regional/webacl/demo/1234",
                )]),
                &[(
                    "waf.web_acl_arn",
                    "arn:aws:wafv2:us-west-2:123456789012:regional/webacl/demo/1234",
                )],
            ),
            (
                "every attribute written",
                written(&[
                    ("ddos_protection.syn_cookie.mode", "reactive"),
                    (DELETION_PROTECTION_ENABLED, "false"),
                    ("envoy.component_log_level", "http:debug,router:debug"),
                    ("envoy.log_level", "debug"),
                    ("waf.fail_open.enabled", "true"),
                    ("waf.web_acl_arn", ""),
                ]),
                &[
                    ("ddos_protection.syn_cookie.mode", "reactive"),
                    (DELETION_PROTECTION_ENABLED, "false"),
                    ("envoy.component_log_level", "http:debug,router:debug"),
                    ("envoy.log_level", "debug"),
                    ("waf.fail_open.enabled", "true"),
                    ("waf.web_acl_arn", ""),
                ],
            ),
        ];

        for (case, held, expected_written) in rows {
            let reported = attribute_details_of(held);
            let keys: Vec<String> = reported.iter().map(|entry| entry.key.clone()).collect();
            let catalog: Vec<String> = PROXY_ATTRIBUTES
                .iter()
                .map(|spec| spec.key.to_string())
                .collect();
            assert_eq!(
                keys, catalog,
                "case {case:?}: expected every attribute this service defines, got {keys:?}"
            );
            for entry in &reported {
                let spec = proxy_attribute(&entry.key).expect("a reported key is a defined one");
                let expected = expected_written
                    .iter()
                    .find(|(key, _)| *key == entry.key)
                    .map_or(spec.unwritten_value(), |(_, value)| value);
                assert_eq!(
                    entry.value, expected,
                    "case {case:?}: expected {:?} to report {expected:?}, got {:?}",
                    entry.key, entry.value
                );
                assert_eq!(
                    entry.default_value.as_deref(),
                    spec.default_value,
                    "case {case:?}: expected {:?} to report default {:?}, got {:?}",
                    entry.key,
                    spec.default_value,
                    entry.default_value
                );
            }
        }
    }

    /// RULE: a write names an attribute this service defines and carries a value that
    /// attribute admits; anything else is refused whole, naming what it was.
    #[test]
    fn a_write_outside_the_catalog_is_refused_whole() {
        // (case, the attributes the write names, the refusal it earns)
        let rows: &[RefusalRow] = &[
            ("nothing at all", &[], None),
            (
                "one defined attribute",
                &[(DELETION_PROTECTION_ENABLED, "true")],
                None,
            ),
            (
                "free text on a free-text attribute",
                &[("envoy.component_log_level", "http:debug,router:debug")],
                None,
            ),
            (
                "every defined attribute at once",
                &[
                    ("ddos_protection.syn_cookie.mode", "reactive"),
                    (DELETION_PROTECTION_ENABLED, "false"),
                    ("envoy.component_log_level", ""),
                    ("envoy.log_level", "debug"),
                    ("waf.fail_open.enabled", "true"),
                    ("waf.web_acl_arn", ""),
                ],
                None,
            ),
            (
                "a key no attribute carries",
                &[("access_logs.s3.enabled", "false")],
                Some(unrecognized_attribute_key_message("access_logs.s3.enabled")),
            ),
            (
                "a key that differs only in case",
                &[("Deletion_Protection.Enabled", "true")],
                Some(unrecognized_attribute_key_message(
                    "Deletion_Protection.Enabled",
                )),
            ),
            (
                "an undefined key after a defined one",
                &[("envoy.log_level", "debug"), ("envoy.listeners", "2")],
                Some(unrecognized_attribute_key_message("envoy.listeners")),
            ),
            (
                "a value outside a yes/no attribute's set",
                &[(DELETION_PROTECTION_ENABLED, "yes")],
                Some(attribute_value_message("yes", BOOLEAN_ATTRIBUTE_VALUES)),
            ),
            (
                "a yes/no value in the wrong case",
                &[("waf.fail_open.enabled", "TRUE")],
                Some(attribute_value_message("TRUE", BOOLEAN_ATTRIBUTE_VALUES)),
            ),
            (
                "an empty value on a yes/no attribute",
                &[(DELETION_PROTECTION_ENABLED, "")],
                Some(attribute_value_message("", BOOLEAN_ATTRIBUTE_VALUES)),
            ),
        ];

        for (case, written, expected) in rows {
            let actual = attribute_write_refusal(written.iter().copied());
            assert_eq!(
                actual.as_deref(),
                expected.as_deref(),
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }
}
