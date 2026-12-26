// SPDX-License-Identifier: CC0-1.0

//! What ONE rule statement has to satisfy in its OWN settings, end to end over the wire.
//!
//! Three rules are asserted here, each a judgement about a single statement that no member
//! can make on its own, and each made by every operation that takes a rule list — the four
//! that SAVE one and the one that PRICES one, because a rule list WAF would refuse to store
//! is not one it quotes a capacity for either.
//!
//! 1. `PositionalConstraint` `CONTAINS_WORD` reads `SearchString` as a WORD, so that string
//!    "must contain only alphanumeric characters or underscore (A-Z, a-z, 0-9, or _)"
//!    (`smithy_query(query="doc",shape="ByteMatchStatement",member="PositionalConstraint")`).
//!    A string holding any other character is refused with `WAFInvalidParameterException`
//!    naming `BYTE_MATCH_STATEMENT`/`ByteMatchStatement` and a reason quoting the rejected
//!    string and the request component it was to be searched in; the SAME string is accepted
//!    under every other constraint, which matches the bytes wherever they appear.
//! 2. Each of the three MATCH PATTERNS is a filter over the entries of one request
//!    component and names exactly one selector: "you must specify exactly one setting:
//!    either `All`, `IncludedCookies`, or `ExcludedCookies`"
//!    (`smithy_query(query="shape",shape="CookieMatchPattern")`), the same for the headers'
//!    pattern, and "you must specify either this setting or the `IncludedPaths` setting, but
//!    not both" for the JSON body's. A pattern naming none or several is refused with
//!    `WAFInvalidParameterException` naming that pattern.
//! 3. A `RateBasedStatement$CustomKeys` list may not aggregate on the request's address
//!    alone: "when you specify an IP or forwarded IP in the custom key settings, you must
//!    also specify at least one other key to use. You can aggregate on only the IP address
//!    by specifying `IP` in your rate-based statement's `AggregateKeyType`"
//!    (`smithy_query(query="shape",shape="RateBasedStatementCustomKey")`).
//!
//! Each rule is asserted over a TABLE spanning what it generalises over rather than over the
//! one request that exposed it: every value `PositionalConstraint` declares beside every way
//! a character can fall outside the word class, every request component the refusal can name,
//! every selector of every match pattern in every cardinality, and every custom key the model
//! declares. A refused SAVE is then shown to have stored nothing and rotated no lock token.
//!
//! Every call goes through the same front door a real client uses (the `Waf` harness in
//! [`crate::web_acl_lifecycle`]), so what these tests observe is what an SDK observes.

use serde_json::{json, Value};
use service_com_amazonaws_wafv2_awswaf_20190729::ops::types::POSITIONAL_CONSTRAINT_VALUES;

use crate::parameter_validation::error_message;
use crate::web_acl_lifecycle::{base64_of, create_web_acl, rule, visibility, Waf};

/// The error type every refusal below answers.
const INVALID_PARAMETER: &str = "WAFInvalidParameterException";

/// The one `PositionalConstraint` that reads its search string as a word.
const CONTAINS_WORD: &str = "CONTAINS_WORD";

/// The `ParameterExceptionField` value naming a `ByteMatchStatement`
/// (`smithy_query(query="shape",shape="ParameterExceptionField")` lists
/// `BYTE_MATCH_STATEMENT`), spelled out here rather than imported so this suite pins the
/// value and not merely its reuse.
const FIELD_BYTE_MATCH_STATEMENT: &str = "BYTE_MATCH_STATEMENT";

/// A `ByteMatchStatement` searching `field` for `search_string` under
/// `positional_constraint`. A blob travels base64-encoded in an awsJson body.
fn byte_match(positional_constraint: &str, search_string: &str, field: Value) -> Value {
    json!({
        "ByteMatchStatement": {
            "SearchString": base64_of(search_string),
            "FieldToMatch": field,
            "TextTransformations": [{ "Priority": 0, "Type": "NONE" }],
            "PositionalConstraint": positional_constraint,
        }
    })
}

/// The `Reason` WAF words a rejected `CONTAINS_WORD` search string with, spelled out here
/// rather than imported so this suite pins the sentence.
fn word_search_string_reason(search_string: &str, component: &str) -> String {
    format!(
        "Invalid search string '{search_string}' for CONTAINS_WORD constraint on field \
         '{component}'. Only alphanumeric characters and underscores are allowed."
    )
}

/// The request components a byte match can inspect that this suite names in a refusal,
/// each as `(the FieldToMatch the request carries, the member name the refusal reports)`.
///
/// The reported name is the Smithy member name in lowerCamel, which is how every clause and
/// refusal of this API names a member.
fn components() -> Vec<(Value, &'static str)> {
    vec![
        (json!({ "SingleHeader": { "Name": "user-agent" } }), "singleHeader"),
        (json!({ "UriPath": {} }), "uriPath"),
        (json!({ "QueryString": {} }), "queryString"),
        (json!({ "Method": {} }), "method"),
        (json!({ "AllQueryArguments": {} }), "allQueryArguments"),
        (
            json!({ "SingleQueryArgument": { "Name": "tenant" } }),
            "singleQueryArgument",
        ),
    ]
}

/// The search strings the word class admits and the ones it does not, each differing in a
/// different way: the classes of character the rule names, and each way a character can fall
/// outside them.
fn search_strings() -> Vec<(&'static str, &'static str, bool)> {
    vec![
        ("letters only", "badbot", true),
        ("letters and digits", "BadBot9", true),
        ("an underscore inside", "bad_bot", true),
        ("one underscore", "_", true),
        ("one digit", "9", true),
        ("a hyphen", "bad-bot", false),
        ("a space", "bad bot", false),
        ("a dot", "bad.bot", false),
        ("a slash", "bad/bot", false),
        ("a percent sign", "bad%bot", false),
        ("a trailing semicolon", "badbot;", false),
        ("a leading colon", ":badbot", false),
        ("a letter outside ASCII", "bädbot", false),
    ]
}

/// RULE: under `CONTAINS_WORD` a search string may hold only alphanumerics and underscores,
/// and under every other `PositionalConstraint` the same string is accepted — asserted over
/// every value the enum declares, through the operation that PRICES a rule list, which makes
/// the same judgement as the four that save one.
#[tokio::test]
async fn a_contains_word_search_string_admits_only_word_characters() {
    let waf = Waf::new();
    for constraint in POSITIONAL_CONSTRAINT_VALUES {
        for (case, search_string, admitted) in search_strings() {
            let case = format!("{constraint} with a search string holding {case}");
            // Only the word constraint judges the string; every other one matches the
            // bytes as they are.
            let expected = admitted || *constraint != CONTAINS_WORD;
            let body = json!({
                "Scope": "REGIONAL",
                "Rules": [rule(
                    "byte-match",
                    byte_match(constraint, search_string, json!({ "UriPath": {} })),
                )],
            });
            let (status, answered) = waf.call("CheckCapacity", body).await;
            assert_eq!(
                status == 200,
                expected,
                "case {case:?}: expected the rule list to be {}, got status {status} and \
                 body {answered}",
                if expected { "priced" } else { "refused" }
            );
            if expected {
                continue;
            }
            let reason = word_search_string_reason(search_string, "uriPath");
            assert_eq!(
                (
                    answered["__type"].as_str().unwrap_or_default(),
                    answered["Field"].as_str(),
                    answered["Parameter"].as_str(),
                    answered["Reason"].as_str(),
                ),
                (
                    INVALID_PARAMETER,
                    Some(FIELD_BYTE_MATCH_STATEMENT),
                    Some("ByteMatchStatement"),
                    Some(reason.as_str()),
                ),
                "case {case:?}: expected the byte match statement reported with WAF's own \
                 reason, got {answered}"
            );
            assert_eq!(
                error_message(&answered),
                format!(
                    "Error reason: {reason}, field: {FIELD_BYTE_MATCH_STATEMENT}, parameter: \
                     ByteMatchStatement"
                ),
                "case {case:?}: the message must be composed from Reason, Field and \
                 Parameter, got {answered}"
            );
        }
    }
}

/// RULE, on the half of the sentence the request supplies: the refusal names the request
/// component the statement inspects, whichever component that is.
#[tokio::test]
async fn the_refusal_names_the_component_the_statement_inspects() {
    let waf = Waf::new();
    for (field, reported) in components() {
        let case = format!("a CONTAINS_WORD byte match on {reported}");
        let (status, answered) = waf
            .call(
                "CheckCapacity",
                json!({
                    "Scope": "REGIONAL",
                    "Rules": [rule(
                        "byte-match",
                        byte_match(CONTAINS_WORD, "bad-bot", field),
                    )],
                }),
            )
            .await;
        assert_eq!(
            status, 400,
            "case {case:?}: a non-word search string must be refused, got status {status} \
             and body {answered}"
        );
        assert_eq!(
            answered["Reason"].as_str(),
            Some(word_search_string_reason("bad-bot", reported).as_str()),
            "case {case:?}: the reason must name the component the statement inspects, got \
             {answered}"
        );
    }
}

/// RULE, over what a refusal LEAVES BEHIND: a create refused for the search string stores no
/// web ACL, and an update refused for it leaves the stored rule and the lock token exactly
/// as they were — on the saving operations, which is where there is something to leave.
#[tokio::test]
async fn a_refused_word_search_string_leaves_the_store_as_it_was() {
    let waf = Waf::new();
    let name = "word-search-acl";
    let accepted = json!([rule(
        "byte-match",
        byte_match(CONTAINS_WORD, "badbot", json!({ "UriPath": {} })),
    )]);
    let refused_rules = json!([rule(
        "byte-match",
        byte_match(CONTAINS_WORD, "bad-bot", json!({ "UriPath": {} })),
    )]);

    // A create that carries the rejected string stores nothing: no listing shows the name
    // it asked for.
    waf.refused(
        "CreateWebACL",
        json!({
            "Name": "refused-word-acl",
            "Scope": "REGIONAL",
            "DefaultAction": { "Allow": {} },
            "VisibilityConfig": visibility("refused-word-acl"),
            "Rules": refused_rules.clone(),
        }),
        INVALID_PARAMETER,
        "CreateWebACL with a non-word search string",
    )
    .await;
    let listed = waf.ok("ListWebACLs", json!({ "Scope": "REGIONAL" })).await;
    let names: Vec<&str> = listed["WebACLs"]
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item["Name"].as_str())
                .collect()
        })
        .unwrap_or_default();
    assert!(
        !names.contains(&"refused-word-acl"),
        "a refused create must store no web ACL, got {names:?}"
    );

    // An update that carries it leaves the stored rule and the lock token untouched.
    let (id, _arn, lock) = create_web_acl(&waf, "REGIONAL", name, accepted.clone()).await;
    waf.refused(
        "UpdateWebACL",
        json!({
            "Name": name,
            "Scope": "REGIONAL",
            "Id": &id,
            "LockToken": &lock,
            "DefaultAction": { "Allow": {} },
            "VisibilityConfig": visibility(name),
            "Rules": refused_rules,
        }),
        INVALID_PARAMETER,
        "UpdateWebACL with a non-word search string",
    )
    .await;
    let read = waf
        .ok(
            "GetWebACL",
            json!({ "Name": name, "Scope": "REGIONAL", "Id": &id }),
        )
        .await;
    assert_eq!(
        read["WebACL"]["Rules"][0]["Statement"],
        accepted[0]["Statement"],
        "a refused update must leave the stored rule, got {read}"
    );
    assert_eq!(
        read["LockToken"].as_str(),
        Some(lock.as_str()),
        "a refused update must not rotate the lock token, got {read}"
    );
}

/// One match pattern under test: the `FieldToMatch` it is carried in, the
/// `ParameterExceptionField` a refusal about it names, the shape name it carries in
/// `Parameter`, and the selectors it declares.
struct Pattern {
    case: &'static str,
    /// The `FieldToMatch` carrying `pattern` as its match pattern.
    field: fn(Value) -> Value,
    reported_field: &'static str,
    reported_parameter: &'static str,
    /// Each selector as `(member name, the value it takes)`.
    selectors: Vec<(&'static str, Value)>,
}

/// The three match patterns this model declares, with the selectors each one names.
fn patterns() -> Vec<Pattern> {
    vec![
        Pattern {
            case: "CookieMatchPattern",
            field: |pattern| {
                json!({
                    "Cookies": {
                        "MatchPattern": pattern,
                        "MatchScope": "ALL",
                        "OversizeHandling": "CONTINUE",
                    }
                })
            },
            reported_field: "COOKIE_MATCH_PATTERN",
            reported_parameter: "CookieMatchPattern",
            selectors: vec![
                ("All", json!({})),
                ("IncludedCookies", json!(["session"])),
                ("ExcludedCookies", json!(["tracking"])),
            ],
        },
        Pattern {
            case: "HeaderMatchPattern",
            field: |pattern| {
                json!({
                    "Headers": {
                        "MatchPattern": pattern,
                        "MatchScope": "ALL",
                        "OversizeHandling": "CONTINUE",
                    }
                })
            },
            reported_field: "HEADER_MATCH_PATTERN",
            reported_parameter: "HeaderMatchPattern",
            selectors: vec![
                ("All", json!({})),
                ("IncludedHeaders", json!(["user-agent"])),
                ("ExcludedHeaders", json!(["authorization"])),
            ],
        },
        Pattern {
            case: "JsonMatchPattern",
            field: |pattern| {
                json!({
                    "JsonBody": { "MatchPattern": pattern, "MatchScope": "ALL" }
                })
            },
            reported_field: "JSON_MATCH_PATTERN",
            reported_parameter: "JsonMatchPattern",
            selectors: vec![("All", json!({})), ("IncludedPaths", json!(["/dogs/0/name"]))],
        },
    ]
}

/// Every non-empty combination of `selectors`, as the pattern a request carries, paired
/// with how many selectors it names.
fn combinations(selectors: &[(&'static str, Value)]) -> Vec<(Vec<&'static str>, Value)> {
    let mut built: Vec<(Vec<&'static str>, Value)> = Vec::new();
    for mask in 1..(1_u32 << selectors.len()) {
        let mut named: Vec<&'static str> = Vec::new();
        let mut pattern = json!({});
        for (position, (member, value)) in selectors.iter().enumerate() {
            if mask & (1 << position) == 0 {
                continue;
            }
            named.push(member);
            pattern[*member] = value.clone();
        }
        built.push((named, pattern));
    }
    built
}

/// RULE: a match pattern names exactly one of its selectors — none and several are the same
/// failure — asserted over every pattern this model declares, every selector of each, and
/// every cardinality from zero to all of them.
#[tokio::test]
async fn a_match_pattern_must_name_exactly_one_selector() {
    let waf = Waf::new();
    for pattern in patterns() {
        // The empty pattern first: it names no selector at all, so it says nothing about
        // which entries are inspected.
        let mut cases: Vec<(String, Value, usize)> =
            vec![(format!("{} naming nothing", pattern.case), json!({}), 0)];
        for (named, written) in combinations(&pattern.selectors) {
            cases.push((
                format!("{} naming {}", pattern.case, named.join(" and ")),
                written,
                named.len(),
            ));
        }
        for (case, written, named) in cases {
            let (status, answered) = waf
                .call(
                    "CheckCapacity",
                    json!({
                        "Scope": "REGIONAL",
                        "Rules": [rule(
                            "match-pattern",
                            byte_match("CONTAINS", "seek", (pattern.field)(written)),
                        )],
                    }),
                )
                .await;
            assert_eq!(
                status == 200,
                named == 1,
                "case {case:?}: a pattern naming {named} selector(s) must be {}, got status \
                 {status} and body {answered}",
                if named == 1 { "accepted" } else { "refused" }
            );
            if named == 1 {
                continue;
            }
            assert_eq!(
                (
                    answered["__type"].as_str().unwrap_or_default(),
                    answered["Field"].as_str(),
                    answered["Parameter"].as_str(),
                    answered["Reason"].as_str(),
                ),
                (
                    INVALID_PARAMETER,
                    Some(pattern.reported_field),
                    Some(pattern.reported_parameter),
                    Some("EXACTLY_ONE_CONDITION_REQUIRED"),
                ),
                "case {case:?}: expected the pattern named with WAF's own reason, got \
                 {answered}"
            );
            assert_eq!(
                error_message(&answered),
                format!(
                    "Error reason: EXACTLY_ONE_CONDITION_REQUIRED, field: {}, parameter: {}",
                    pattern.reported_field, pattern.reported_parameter
                ),
                "case {case:?}: the message must be composed from Reason, Field and \
                 Parameter, got {answered}"
            );
        }
    }
}

/// RULE, over what a refused SAVE leaves behind: an update carrying a two-selector pattern
/// stores nothing and does not rotate the lock token.
#[tokio::test]
async fn a_refused_match_pattern_rotates_no_lock_token() {
    let waf = Waf::new();
    let name = "cookie-pattern-acl";
    let stored = json!([rule(
        "cookies",
        byte_match(
            "CONTAINS",
            "seek",
            json!({
                "Cookies": {
                    "MatchPattern": { "All": {} },
                    "MatchScope": "ALL",
                    "OversizeHandling": "CONTINUE",
                }
            }),
        ),
    )]);
    let (id, _arn, lock) = create_web_acl(&waf, "REGIONAL", name, stored.clone()).await;

    waf.refused(
        "UpdateWebACL",
        json!({
            "Name": name,
            "Scope": "REGIONAL",
            "Id": &id,
            "LockToken": &lock,
            "DefaultAction": { "Allow": {} },
            "VisibilityConfig": visibility(name),
            "Rules": [rule(
                "cookies",
                byte_match(
                    "CONTAINS",
                    "seek",
                    json!({
                        "Cookies": {
                            "MatchPattern": { "All": {}, "IncludedCookies": ["session"] },
                            "MatchScope": "ALL",
                            "OversizeHandling": "CONTINUE",
                        }
                    }),
                ),
            )],
        }),
        INVALID_PARAMETER,
        "UpdateWebACL with a two-selector cookie pattern",
    )
    .await;

    let read = waf
        .ok(
            "GetWebACL",
            json!({ "Name": name, "Scope": "REGIONAL", "Id": &id }),
        )
        .await;
    assert_eq!(
        read["WebACL"]["Rules"][0]["Statement"],
        stored[0]["Statement"],
        "a refused update must leave the stored pattern, got {read}"
    );
    assert_eq!(
        read["LockToken"].as_str(),
        Some(lock.as_str()),
        "a refused update must not rotate the lock token, got {read}"
    );
}

/// Every custom aggregation key the model declares, as `(member name, the value it takes,
/// whether it can stand on its own)`.
///
/// `IP` and `ForwardedIP` are the two that cannot: each of them documents "when you specify
/// an IP or forwarded IP in the custom key settings, you must also specify at least one
/// other key to use" (`smithy_query(query="shape",shape="RateBasedStatementCustomKey")`).
fn custom_keys() -> Vec<(&'static str, Value, bool)> {
    let transformations = json!([{ "Priority": 0, "Type": "NONE" }]);
    vec![
        (
            "Header",
            json!({ "Name": "x-tenant", "TextTransformations": transformations }),
            true,
        ),
        (
            "Cookie",
            json!({ "Name": "session", "TextTransformations": transformations }),
            true,
        ),
        (
            "QueryArgument",
            json!({ "Name": "tenant", "TextTransformations": transformations }),
            true,
        ),
        (
            "QueryString",
            json!({ "TextTransformations": transformations }),
            true,
        ),
        ("HTTPMethod", json!({}), true),
        (
            "LabelNamespace",
            json!({ "Namespace": "awswaf:managed:" }),
            true,
        ),
        (
            "UriPath",
            json!({ "TextTransformations": transformations }),
            true,
        ),
        ("JA3Fingerprint", json!({ "FallbackBehavior": "MATCH" }), true),
        ("JA4Fingerprint", json!({ "FallbackBehavior": "MATCH" }), true),
        ("ASN", json!({}), true),
        ("IP", json!({}), false),
        ("ForwardedIP", json!({}), false),
    ]
}

/// A `RateBasedStatement` aggregating on `keys` under `CUSTOM_KEYS`, with the forwarded-IP
/// header a forwarded-IP key needs.
fn custom_key_statement(keys: Value) -> Value {
    json!({
        "RateBasedStatement": {
            "Limit": 2000,
            "AggregateKeyType": "CUSTOM_KEYS",
            "CustomKeys": keys,
            "ForwardedIPConfig": { "HeaderName": "x-forwarded-for", "FallbackBehavior": "MATCH" },
        }
    })
}

/// RULE: a `CustomKeys` list may not aggregate on the request's address alone — every key the
/// model declares stands on its own except `IP` and `ForwardedIP`, each of which is accepted
/// beside another key and refused without one.
#[tokio::test]
async fn a_custom_key_list_may_not_aggregate_on_an_address_alone() {
    let waf = Waf::new();
    let companion = json!({ "HTTPMethod": {} });
    for (member, value, independent) in custom_keys() {
        let alone = json!([{ member: value.clone() }]);
        let beside = json!([{ member: value.clone() }, companion.clone()]);
        for (case, keys, accepted) in [
            (format!("{member} alone"), alone, independent),
            (format!("{member} beside HTTPMethod"), beside, true),
        ] {
            let (status, answered) = waf
                .call(
                    "CheckCapacity",
                    json!({
                        "Scope": "REGIONAL",
                        "Rules": [{
                            "Name": "rate-based",
                            "Priority": 0,
                            "Statement": custom_key_statement(keys),
                            "Action": { "Block": {} },
                            "VisibilityConfig": visibility("rate-based"),
                        }],
                    }),
                )
                .await;
            assert_eq!(
                status == 200,
                accepted,
                "case {case:?}: expected the rule list to be {}, got status {status} and \
                 body {answered}",
                if accepted { "priced" } else { "refused" }
            );
            if accepted {
                continue;
            }
            // What is wrong is the list rather than one setting of it, so WAF reports the
            // requirement itself and no field.
            assert_eq!(
                (
                    answered["__type"].as_str().unwrap_or_default(),
                    answered["Field"].as_str(),
                    answered["Parameter"].as_str(),
                    answered["Reason"].as_str(),
                ),
                (
                    INVALID_PARAMETER,
                    None,
                    Some(
                        "IP or ForwardedIP can't be independent keys for CUSTOM_KEYS when \
                         type is CUSTOM_KEYS"
                    ),
                    Some("The parameter value isn't supported."),
                ),
                "case {case:?}: expected WAF's own custom-key refusal, got {answered}"
            );
            assert_eq!(
                error_message(&answered),
                "Error reason: The parameter value isn't supported., field: null, parameter: \
                 IP or ForwardedIP can't be independent keys for CUSTOM_KEYS when type is \
                 CUSTOM_KEYS",
                "case {case:?}: the message must read the way WAF words it, got {answered}"
            );
        }
    }

    // Two address keys together are still only the address, so they are refused as well —
    // and a create carrying them stores no web ACL.
    waf.refused(
        "CreateWebACL",
        json!({
            "Name": "lone-ip-acl",
            "Scope": "REGIONAL",
            "DefaultAction": { "Allow": {} },
            "VisibilityConfig": visibility("lone-ip-acl"),
            "Rules": [{
                "Name": "rate-based",
                "Priority": 0,
                "Statement": custom_key_statement(json!([{ "IP": {} }, { "ForwardedIP": {} }])),
                "Action": { "Block": {} },
                "VisibilityConfig": visibility("rate-based"),
            }],
        }),
        INVALID_PARAMETER,
        "CreateWebACL aggregating on both address keys",
    )
    .await;
    let listed = waf.ok("ListWebACLs", json!({ "Scope": "REGIONAL" })).await;
    assert_eq!(
        listed["WebACLs"],
        json!([]),
        "a refused create must store no web ACL, got {listed}"
    );
}
