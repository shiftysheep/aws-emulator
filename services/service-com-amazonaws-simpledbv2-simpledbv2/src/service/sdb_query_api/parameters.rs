// SPDX-License-Identifier: CC0-1.0

//! The parameters of one Amazon SimpleDB 2009-04-15 request, read off the form it
//! arrived in.
//!
//! The AWS Query API carries its parameters as `application/x-www-form-urlencoded`
//! fields: in the BODY of a POST and in the QUERY STRING of a GET, which are the two
//! forms the API accepts. The decoding itself is the framework's
//! (`aws_smithy_schema_server::parse_form_urlencoded`, the same reader the query
//! protocols route on), so nothing here parses the wire format a second time: this
//! module only says what the decoded fields MEAN.
//!
//! A LIST parameter is indexed — `Attribute.0.Name`, `Attribute.1.Value`,
//! `AttributeName.2` — and the API documents the index as "N", with no requirement that
//! the indexes be contiguous or start anywhere in particular. So an indexed group is read
//! by its index whatever the numbers are, in index order, and a parameter whose shape
//! does not fit the group is simply not part of it.

use std::collections::BTreeMap;

use aws_smithy_runtime_api::http::Request as RtRequest;

/// The decoded fields of one request, in the order they arrived.
#[derive(Debug, Default)]
pub struct QueryParameters {
    fields: Vec<(String, String)>,
}

impl QueryParameters {
    /// The parameters of `req`: its form-urlencoded body when it carries one, else its
    /// query string.
    ///
    /// The router buffers every request before any seam that reads one, so the body is
    /// available here as bytes; an empty body is a GET-style request whose parameters are
    /// in the URI.
    pub fn of(req: &RtRequest) -> Self {
        let body = req.body().bytes().unwrap_or_default();
        if !body.is_empty() {
            return Self {
                fields: ::aws_smithy_schema_server::parse_form_urlencoded(body),
            };
        }
        let query = req
            .uri()
            .split_once('?')
            .map_or("", |(_, query)| query)
            .split('#')
            .next()
            .unwrap_or_default();
        Self {
            fields: ::aws_smithy_schema_server::parse_form_urlencoded(query.as_bytes()),
        }
    }

    /// EVERY decoded field, in the order it arrived — what a reader has to see when the
    /// whole parameter set is the subject rather than one named parameter, which is the
    /// case for the Signature Version 2 signature the 2009-04-15 API publishes: that
    /// signature is computed over all of a request's own parameters
    /// ([`super::signature_version_2`]).
    pub fn fields(&self) -> &[(String, String)] {
        &self.fields
    }

    /// The value of `name`, or `None` when the request carries no such parameter.
    ///
    /// The FIRST occurrence decides: a parameter sent twice is one parameter with one
    /// value, and reading the first is what makes a repeat unable to change a decision
    /// already taken on it.
    pub fn value(&self, name: &str) -> Option<&str> {
        self.fields
            .iter()
            .find(|(field, _)| field == name)
            .map(|(_, value)| value.as_str())
    }

    /// What the request STATED under `name`, trimmed, or `None` when it stated nothing —
    /// because it carried no such parameter, or carried it with no characters
    /// ([`states_nothing`]).
    ///
    /// This is the reading for every parameter whose PRESENCE a decision is taken on: the
    /// action a request calls, the API version it names, the credential it presents, the
    /// page it asks for. A parameter whose characters are the data the call carries — an
    /// item or domain name, a pair a write submits — is read off [`Self::value`] instead,
    /// since there the characters are the subject rather than evidence that the request
    /// stated anything.
    pub fn stated(&self, name: &str) -> Option<&str> {
        self.value(name)
            .map(str::trim)
            .filter(|value| !states_nothing(value))
    }

    /// The members of the indexed group `prefix`, in index order: for `Attribute`, every
    /// `Attribute.<N>.<Member>` field, grouped by `<N>`, each group paired with its own
    /// index so a refusal can name the parameter the request actually sent.
    ///
    /// The index is read as a number, so `Attribute.10` sorts after `Attribute.9` rather
    /// than between `Attribute.1` and `Attribute.2`. A member sent twice under one index
    /// keeps its first value, for the reason [`Self::value`] gives.
    ///
    /// This is [`Self::indexed_group`] — the one reading of an indexed group — kept to the
    /// fields that carry a member segment, which is the shape of this group.
    pub fn indexed_members(&self, prefix: &str) -> Vec<(u32, BTreeMap<&str, &str>)> {
        let mut groups: BTreeMap<u32, BTreeMap<&str, &str>> = BTreeMap::new();
        for ((index, member), value) in self.indexed_group(prefix) {
            let Some(member) = member else {
                continue;
            };
            groups.entry(index).or_default().insert(member, value);
        }
        groups.into_iter().collect()
    }

    /// The values of the indexed group `prefix` whose members are the values themselves:
    /// for `AttributeName`, every `AttributeName.<N>` field, in index order, each paired
    /// with its own index so a refusal can name the parameter the request actually sent —
    /// exactly as [`Self::indexed_members`] pairs a group with its index.
    ///
    /// Exactly as, because it is the same reading ([`Self::indexed_group`]), kept here to
    /// the fields whose index is their last segment, which is the shape of this group.
    pub fn indexed_values(&self, prefix: &str) -> Vec<(u32, &str)> {
        self.indexed_group(prefix)
            .into_iter()
            .filter(|((_, member), _)| member.is_none())
            .map(|((index, _), value)| (index, value))
            .collect()
    }

    /// The indexed group `prefix`, read ONCE by the rule this module states for every
    /// indexed group of this wire, whichever shape the group takes.
    ///
    /// A field belongs to the group when its first segment is the group's prefix and its
    /// second parses as a number — whatever the numbers are — and it is keyed by that
    /// index together with the member segment that follows the index, which is `None` for
    /// a field whose index is its last segment (the shape of a group whose members are the
    /// values themselves). The index leads the key, so the map's own order IS the numeric
    /// index order; the first occurrence of a key keeps the value, for the reason
    /// [`Self::value`] gives; and a field of any other shape is simply not in the map.
    ///
    /// Both readers above are this one reading narrowed to the shape they report, so
    /// neither can read a group by a rule the other does not.
    fn indexed_group(&self, prefix: &str) -> BTreeMap<(u32, Option<&str>), &str> {
        let mut group: BTreeMap<(u32, Option<&str>), &str> = BTreeMap::new();
        for (field, value) in &self.fields {
            let mut parts = field.split('.');
            let (Some(name), Some(index), member, None) =
                (parts.next(), parts.next(), parts.next(), parts.next())
            else {
                continue;
            };
            let Ok(index) = index.parse::<u32>() else {
                continue;
            };
            if name != prefix {
                continue;
            }
            group.entry((index, member)).or_insert(value.as_str());
        }
        group
    }
}

/// Whether a parameter carrying `value` states NOTHING: one carrying no characters at all,
/// or nothing but blanks.
///
/// The wire form this API arrives in has no way to leave a parameter out while still
/// sending its name — `Expected.0.Exists=`, and a bare `Expected.0.Exists`, both decode to
/// that name with an empty value — so a field with no characters in it is a field the
/// request stated nothing under, and is read exactly as one the request did not carry. The
/// one statement of that rule for this wire: every reader that asks whether the request
/// stated a parameter asks it here, so no two of them can disagree about what a request
/// carrying an empty field presented.
pub fn states_nothing(value: &str) -> bool {
    value.trim().is_empty()
}

/// Whether `value` is the Query API's spelling of true.
///
/// The API documents a boolean parameter as `true` or `false`; the comparison is
/// case-insensitive so a client that sends `True` is not read as having sent false.
/// Anything else is not true.
///
/// For `Replace` and `ConsistentRead` that is also the parameter's own default, so a call
/// stating neither is served exactly as one stating `false`. `Expected.Exists` has no such
/// default here: this API refuses a condition that states no value for an `Exists` it does
/// not state as false (`IncompleteExpectedExpression`), so WHETHER the request stated that
/// parameter is read first ([`states_nothing`]) and only a parameter it did state is read
/// here.
pub fn is_true(value: &str) -> bool {
    value.trim().eq_ignore_ascii_case("true")
}

#[cfg(test)]
mod tests {
    use super::*;
    use aws_smithy_types::body::SdkBody;

    fn posted(body: &'static str) -> RtRequest {
        let mut req = RtRequest::new(SdkBody::from(body));
        req.set_uri("/").expect("a valid uri");
        req
    }

    #[test]
    fn a_posted_form_is_read_as_the_parameters() {
        let params = posted("Action=CreateDomain&DomainName=my-domain&Version=2009-04-15");
        let params = QueryParameters::of(&params);
        assert_eq!(
            params.value("Action"),
            Some("CreateDomain"),
            "case a posted form: Action must be read from the body"
        );
        assert_eq!(
            params.value("DomainName"),
            Some("my-domain"),
            "case a posted form: DomainName must be read from the body"
        );
        assert_eq!(
            params.value("ItemName"),
            None,
            "case a posted form: a parameter the form does not carry is absent"
        );
    }

    #[test]
    fn a_query_string_is_read_when_there_is_no_body() {
        let mut req = RtRequest::new(SdkBody::empty());
        req.set_uri("/?Action=DeleteDomain&DomainName=gone")
            .expect("a valid uri");
        let params = QueryParameters::of(&req);
        assert_eq!(
            params.value("Action"),
            Some("DeleteDomain"),
            "case a GET-style request: Action must be read from the query string"
        );
    }

    #[test]
    fn indexed_members_are_grouped_by_their_index_in_numeric_order() {
        let params = QueryParameters::of(&posted(
            "Attribute.10.Name=late&Attribute.10.Value=ten&Attribute.2.Name=early\
             &Attribute.2.Value=two&Attribute.2.Replace=true&Nonsense.x.Name=skipped",
        ));
        let groups = params.indexed_members("Attribute");
        let names: Vec<(u32, Option<&&str>)> = groups
            .iter()
            .map(|(index, group)| (*index, group.get("Name")))
            .collect();
        assert_eq!(
            names,
            vec![(2, Some(&"early")), (10, Some(&"late"))],
            "case indexes 2 and 10: groups must be ordered numerically and keep their \
             index, got {groups:?}"
        );
        assert_eq!(
            groups.first().and_then(|(_, group)| group.get("Replace")),
            Some(&"true"),
            "case index 2: every member of one index belongs to one group, got {groups:?}"
        );
    }

    #[test]
    fn indexed_values_read_a_list_whose_members_are_the_values() {
        let params = QueryParameters::of(&posted(
            "AttributeName.1=colour&AttributeName.0=size&AttributeName.bad=skipped",
        ));
        assert_eq!(
            params.indexed_values("AttributeName"),
            vec![(0, "size"), (1, "colour")],
            "case AttributeName.0 and .1: the values must be read in index order, each with \
             the index the request sent it under"
        );
    }

    #[test]
    fn the_boolean_spelling_is_case_insensitive_and_nothing_else_is_true() {
        for case in ["true", "TRUE", " True "] {
            assert!(is_true(case), "case {case:?}: must read as true");
        }
        for case in ["false", "", "1", "yes"] {
            assert!(!is_true(case), "case {case:?}: must not read as true");
        }
    }

    #[test]
    fn a_parameter_carrying_no_characters_states_nothing() {
        for case in ["", " ", "\t", "  \t ", "\n"] {
            assert!(
                states_nothing(case),
                "case {case:?}: a field carrying no characters must state nothing"
            );
        }
        for case in ["false", "0", "a", " a ", "-"] {
            assert!(
                !states_nothing(case),
                "case {case:?}: a field carrying characters must state them"
            );
        }
    }

    #[test]
    fn a_stated_parameter_is_the_one_the_request_carried_characters_under() {
        let params = QueryParameters::of(&posted(
            "Action=&Version= 2009-04-15 &NextToken=   &MaxNumberOfDomains=7",
        ));
        for (name, expected) in [
            ("Action", None),
            ("NextToken", None),
            ("ItemName", None),
            ("Version", Some("2009-04-15")),
            ("MaxNumberOfDomains", Some("7")),
        ] {
            assert_eq!(
                params.stated(name),
                expected,
                "case {name}: expected {expected:?} as the stated value, got {:?}",
                params.stated(name)
            );
        }
        assert_eq!(
            params.value("Action"),
            Some(""),
            "case Action: the raw reading must still report the field the request carried"
        );
    }
}
