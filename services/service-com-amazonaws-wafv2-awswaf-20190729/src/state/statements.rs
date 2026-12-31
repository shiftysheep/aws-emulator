// SPDX-License-Identifier: CC0-1.0

//! What ONE rule statement has to satisfy on its own, wherever in a rule list it
//! sits: where a statement kind may be written, which values an enumerated setting
//! may take, which request components a setting of a statement is defined for, and
//! which alternatives a setting of a statement that is a one-of names.
//!
//! Each of these is a judgement about a single statement rather than about the list
//! that holds it ([`rule_set`](super::rule_set) holds the whole-list ones), and none
//! of them reads the store — so one walk serves every operation that takes a rule
//! list, whether it SAVES the list or only PRICES it: a rule list WAF would refuse to
//! store is not a rule list it will quote a capacity for either.
//!
//! They are all refusals of the modelled `WAFInvalidParameterException` (client,
//! HTTP 400), whose `Field` names the settings at fault, `Parameter` the member or the
//! value the request wrote and `Reason` what WAF makes of it
//! ([`invalid_parameter_exception`]).

use super::*;
use crate::ops::types::{
    ManagedRuleGroupConfig, PreParseTextTransformation, RateBasedStatementCustomKey,
};

/// The `ParameterExceptionField` value naming a `RateBasedStatement`
/// (`RATE_BASED_STATEMENT`, as
/// `smithy_query(query="shape",shape="ParameterExceptionField")` spells it). See
/// [`FIELD_RESOURCE_ARN`].
pub const FIELD_RATE_BASED_STATEMENT: &str = "RATE_BASED_STATEMENT";

/// The `ParameterExceptionField` value naming a `ByteMatchStatement`
/// (`BYTE_MATCH_STATEMENT`). See [`FIELD_RESOURCE_ARN`].
pub const FIELD_BYTE_MATCH_STATEMENT: &str = "BYTE_MATCH_STATEMENT";

/// The shape name a refusal about a byte match statement carries in `Parameter`: the
/// statement at fault, as the model names it.
pub const PARAMETER_BYTE_MATCH_STATEMENT: &str = "ByteMatchStatement";

/// The `ParameterExceptionField` value naming a `CookieMatchPattern`
/// (`COOKIE_MATCH_PATTERN`). See [`FIELD_RESOURCE_ARN`].
pub const FIELD_COOKIE_MATCH_PATTERN: &str = "COOKIE_MATCH_PATTERN";

/// The `ParameterExceptionField` value naming a `HeaderMatchPattern`
/// (`HEADER_MATCH_PATTERN`). See [`FIELD_RESOURCE_ARN`].
pub const FIELD_HEADER_MATCH_PATTERN: &str = "HEADER_MATCH_PATTERN";

/// The `ParameterExceptionField` value naming a `JsonMatchPattern`
/// (`JSON_MATCH_PATTERN`). See [`FIELD_RESOURCE_ARN`].
pub const FIELD_JSON_MATCH_PATTERN: &str = "JSON_MATCH_PATTERN";

/// The `ParameterExceptionField` value naming a `PreParseTextTransformation`
/// (`PRE_PARSE_TEXT_TRANSFORMATION`). See [`FIELD_RESOURCE_ARN`].
pub const FIELD_PRE_PARSE_TEXT_TRANSFORMATION: &str = "PRE_PARSE_TEXT_TRANSFORMATION";

/// The shape name a refusal about a pre-parse text transformation carries in
/// `Parameter`: the setting at fault, as the model names it.
pub const PARAMETER_PRE_PARSE_TEXT_TRANSFORMATION: &str = "PreParseTextTransformation";

/// The `ParameterExceptionField` value naming the Amazon Bedrock Guardrails setting of
/// a managed rule group's configuration (`BEDROCK_GUARDRAILS`, as
/// `smithy_query(query="shape",shape="ParameterExceptionField")` spells it). See
/// [`FIELD_RESOURCE_ARN`].
pub const FIELD_BEDROCK_GUARDRAILS: &str = "BEDROCK_GUARDRAILS";

/// The shape name a refusal about that setting carries in `Parameter`: the setting the
/// one-of is, as the model names it.
pub const PARAMETER_BEDROCK_GUARDRAILS: &str = "BedrockGuardrails";

/// The `ErrorReason` WAF carries when a statement is written somewhere the kind of
/// statement it is may not appear, as the recorded WAF responses word it.
///
/// One sentence for the whole class — the `Field` member names the kind of statement
/// that was misplaced, so the reason does not have to. It is the reason
/// `WAFInvalidParameterException`'s own documentation describes this case with
/// ("Your nested statement isn't valid. You might have tried to nest a statement
/// that can't be nested").
pub const STATEMENT_REFERENCE_NOT_VALID_REASON: &str =
    "A reference in your rule statement is not valid.";

/// The `ErrorReason` WAF carries when a setting's value is outside the set of values
/// that setting accepts, as the recorded WAF responses word it — WAF's own wording,
/// grammatical slip included.
///
/// One sentence for the whole class: the `Field` member names the settings the
/// rejected value was written in and `Parameter` carries the value itself, so the
/// reason does not have to name either.
pub const PARAMETER_NOT_VALID_REASON: &str = "Your request in not valid.";

/// The `ErrorReason` WAF carries when a statement applies pre-parse text
/// transformations to a request component they are not defined for: the rule the
/// request broke, in the words WAF states it in.
pub const PRE_PARSE_UNSUPPORTED_FIELD_REASON: &str =
    "PreParseTextTransformations is only supported for SingleQueryArgument and \
     AllQueryArguments field to match types.";

/// The `PositionalConstraint` under which a `SearchString` is read as a WORD rather
/// than as a span of bytes (`smithy_query(query="shape",shape="PositionalConstraint")`
/// declares it among the five values).
pub const POSITIONAL_CONSTRAINT_CONTAINS_WORD: &str = "CONTAINS_WORD";

/// The `ErrorReason` WAF carries when a `CONTAINS_WORD` search string holds a
/// character a word cannot hold: the rejected string, the request component the
/// statement inspects and the rule it broke.
///
/// Both variable parts come from the call — the `SearchString` exactly as the request
/// wrote it, and the `FieldToMatch` member it was to be searched in, named the way a
/// member is named on the wire ([`member_path`]) — and the text around them is fixed.
/// WAF states the rule here rather than leaving the reason generic because the whole
/// point of the refusal is which characters the constraint admits.
pub fn contains_word_search_string_reason(search_string: &str, component: &str) -> String {
    format!(
        "Invalid search string '{search_string}' for {POSITIONAL_CONSTRAINT_CONTAINS_WORD} \
         constraint on field '{component}'. Only alphanumeric characters and underscores \
         are allowed."
    )
}

/// The `ErrorReason` WAF carries when a setting whose members are MUTUALLY EXCLUSIVE
/// CONDITIONS — the three match patterns, each a filter that selects the subset of a
/// request component to inspect — names other than exactly one of them, as the recorded
/// WAF responses word it.
///
/// A token rather than a sentence, which is how WAF words this one: the `Field` member
/// names which pattern is at fault and `Parameter` the shape it is, so the reason says
/// only what was required of it.
pub const EXACTLY_ONE_CONDITION_REQUIRED_REASON: &str = "EXACTLY_ONE_CONDITION_REQUIRED";

/// Whether `byte` is a character a WORD is made of, for the `CONTAINS_WORD` constraint.
///
/// "`SearchString` must contain only alphanumeric characters or underscore (A-Z, a-z,
/// 0-9, or _)" for that constraint
/// (`smithy_query(query="doc",shape="ByteMatchStatement",member="PositionalConstraint")`),
/// and the word BOUNDARY the same constraint matches on is the absence of one of those on
/// either side of the match. ONE reading for both, so the save-time refusal
/// ([`is_word_search_string`]) and the edge-time match
/// (`crate::service::edge::contains_word`) can never disagree about which bytes form a
/// word.
pub fn is_word_character(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

/// Whether `search_string` is one a `CONTAINS_WORD` byte match may search for.
///
/// The constraint matches the string as a WORD — it has to be preceded and followed by a
/// character that is not one of those ([`is_word_character`]) — so a string that itself
/// holds one of those boundary characters can never be a word. The same bytes are legal
/// under `CONTAINS`, which matches them wherever they appear.
pub fn is_word_search_string(search_string: &[u8]) -> bool {
    search_string.iter().copied().all(is_word_character)
}

/// The request component `field` names, as the MODEL names that member — `None` for a
/// `FieldToMatch` naming none.
///
/// Read by DESTRUCTURING `FieldToMatch`, so a component the model adds to it has to be
/// named here before this crate compiles again rather than silently becoming a
/// component no refusal can report.
pub fn field_to_match_component(field: &FieldToMatch) -> Option<&'static str> {
    let FieldToMatch {
        single_header,
        single_query_argument,
        all_query_arguments,
        uri_path,
        query_string,
        body,
        method,
        json_body,
        headers,
        cookies,
        header_order,
        ja3_fingerprint,
        ja4_fingerprint,
        uri_fragment,
    } = field;
    [
        ("SingleHeader", single_header.is_some()),
        ("SingleQueryArgument", single_query_argument.is_some()),
        ("AllQueryArguments", all_query_arguments.is_some()),
        ("UriPath", uri_path.is_some()),
        ("QueryString", query_string.is_some()),
        ("Body", body.is_some()),
        ("Method", method.is_some()),
        ("JsonBody", json_body.is_some()),
        ("Headers", headers.is_some()),
        ("Cookies", cookies.is_some()),
        ("HeaderOrder", header_order.is_some()),
        ("JA3Fingerprint", ja3_fingerprint.is_some()),
        ("JA4Fingerprint", ja4_fingerprint.is_some()),
        ("UriFragment", uri_fragment.is_some()),
    ]
    .into_iter()
    .find_map(|(named, carried)| carried.then_some(named))
}

/// The refusal a `ByteMatchStatement` earns from the pair `PositionalConstraint` and
/// `SearchString` make, or `None` when the string is one the constraint can search for.
///
/// The one judgement of that pair, applied wherever a byte match statement may be
/// written: `CONTAINS_WORD` reads the string as a word
/// ([`is_word_search_string`]), so a string holding any other character is one no
/// request could ever match it by, and WAF refuses the save rather than storing a rule
/// whose evaluation is undefined. Every other constraint matches the bytes as they are
/// and admits the same string.
///
/// `Field` is [`FIELD_BYTE_MATCH_STATEMENT`] (the settings the pair was written in) and
/// `Parameter` the statement's own shape name, with the rejected string and the
/// component it was to be searched in in the `Reason`
/// ([`contains_word_search_string_reason`]).
fn byte_match_search_string_refusal(
    statement: &crate::ops::types::ByteMatchStatement,
) -> Option<WAFInvalidParameterException> {
    if statement.positional_constraint != POSITIONAL_CONSTRAINT_CONTAINS_WORD
        || is_word_search_string(&statement.search_string)
    {
        return None;
    }
    // A search string is a blob on the wire and text in the refusal, which is how WAF
    // quotes it; a byte sequence that is no text at all is quoted by the replacement
    // the lossy reading gives it rather than dropped from the sentence.
    let search_string = String::from_utf8_lossy(&statement.search_string);
    let component = field_to_match_component(&statement.field_to_match)
        .map(member_path)
        .unwrap_or_else(|| ABSENT_VALUE_RENDERING.to_string());
    Some(invalid_parameter_exception(
        FIELD_BYTE_MATCH_STATEMENT,
        PARAMETER_BYTE_MATCH_STATEMENT,
        &contains_word_search_string_reason(&search_string, &component),
    ))
}

/// The refusal the MATCH PATTERN of a request component `field` inspects earns when it
/// names other than exactly one of the selectors it declares, or `None` when each one it
/// carries names exactly one.
///
/// Each of the three patterns is a filter over the entries of one component, and each
/// states the same precondition: "you must specify exactly one setting: either `All`,
/// `IncludedCookies`, or `ExcludedCookies`"
/// (`smithy_query(query="shape",shape="CookieMatchPattern")`), the same sentence for the
/// headers' pattern, and "you must specify either this setting or the `IncludedPaths`
/// setting, but not both" for the JSON body's
/// (`smithy_query(query="shape",shape="JsonMatchPattern")`). A pattern naming none says
/// nothing about which entries are inspected and one naming several says two things, so
/// neither is a pattern WAF stores or prices — the same judgement every other one-of of
/// this service gets, worded with this class's own reason
/// ([`EXACTLY_ONE_CONDITION_REQUIRED_REASON`]).
///
/// One arm per component that carries a pattern, so a component the model grows one on
/// belongs here.
fn match_pattern_refusal(field: &FieldToMatch) -> Option<WAFInvalidParameterException> {
    [
        field.cookies.as_ref().map(|cookies| {
            let pattern = &cookies.match_pattern;
            (
                FIELD_COOKIE_MATCH_PATTERN,
                "CookieMatchPattern",
                alternatives_set(&[
                    pattern.all.is_some(),
                    pattern.included_cookies.is_some(),
                    pattern.excluded_cookies.is_some(),
                ]),
            )
        }),
        field.headers.as_ref().map(|headers| {
            let pattern = &headers.match_pattern;
            (
                FIELD_HEADER_MATCH_PATTERN,
                "HeaderMatchPattern",
                alternatives_set(&[
                    pattern.all.is_some(),
                    pattern.included_headers.is_some(),
                    pattern.excluded_headers.is_some(),
                ]),
            )
        }),
        field.json_body.as_ref().map(|json_body| {
            let pattern = &json_body.match_pattern;
            (
                FIELD_JSON_MATCH_PATTERN,
                "JsonMatchPattern",
                alternatives_set(&[pattern.all.is_some(), pattern.included_paths.is_some()]),
            )
        }),
    ]
    .into_iter()
    .flatten()
    .find(|(_, _, named)| *named != 1)
    .map(|(field, parameter, _)| {
        invalid_parameter_exception(field, parameter, EXACTLY_ONE_CONDITION_REQUIRED_REASON)
    })
}

/// The `Parameter` the refusal of a `CustomKeys` list made only of address keys
/// carries: the rule the list broke, in the words WAF states it in.
///
/// This refusal reports no `Field` — `ParameterExceptionField` names the settings a
/// value lives in and the value here is the WHOLE list rather than one setting of it —
/// so what WAF puts in `Parameter` is the requirement itself
/// ([`invalid_parameter_exception_without_field`]).
pub const PARAMETER_DEPENDENT_CUSTOM_KEYS: &str =
    "IP or ForwardedIP can't be independent keys for CUSTOM_KEYS when type is CUSTOM_KEYS";

/// Whether one custom aggregation key names the request's ORIGINATING ADDRESS, which is
/// the aggregation a rate-based statement already has a setting of its own for.
fn is_address_custom_key(key: &RateBasedStatementCustomKey) -> bool {
    key.ip.is_some() || key.forwarded_ip.is_some()
}

/// Whether one custom aggregation key names a request component WAF can aggregate on
/// BY ITSELF — every key but the two address ones.
///
/// Read by DESTRUCTURING `RateBasedStatementCustomKey`, so a key the model adds has to
/// be classified here before this crate compiles again.
fn is_independent_custom_key(key: &RateBasedStatementCustomKey) -> bool {
    let RateBasedStatementCustomKey {
        header,
        cookie,
        query_argument,
        query_string,
        http_method,
        // The two keys that may not stand alone; see [`is_address_custom_key`].
        forwarded_ip: _,
        ip: _,
        label_namespace,
        uri_path,
        ja3_fingerprint,
        ja4_fingerprint,
        asn,
    } = key;
    [
        header.is_some(),
        cookie.is_some(),
        query_argument.is_some(),
        query_string.is_some(),
        http_method.is_some(),
        label_namespace.is_some(),
        uri_path.is_some(),
        ja3_fingerprint.is_some(),
        ja4_fingerprint.is_some(),
        asn.is_some(),
    ]
    .iter()
    .any(|named| *named)
}

/// Whether `keys` aggregates on a request's address and on NOTHING ELSE.
///
/// "When you specify an IP or forwarded IP in the custom key settings, you must also
/// specify at least one other key to use. You can aggregate on only the IP address by
/// specifying `IP` in your rate-based statement's `AggregateKeyType`"
/// (`smithy_query(query="shape",shape="RateBasedStatementCustomKey")`, members `IP` and
/// `ForwardedIP`): aggregating on the address alone is what the `IP` and `FORWARDED_IP`
/// settings of `AggregateKeyType` already are, so a custom-key list that asks for it is
/// asking for an aggregation the custom-key setting does not express.
pub fn aggregates_on_an_address_alone(keys: &[RateBasedStatementCustomKey]) -> bool {
    keys.iter().any(is_address_custom_key) && !keys.iter().any(is_independent_custom_key)
}

/// Every evaluation window a rate-based statement may look back over, in seconds.
///
/// `RateBasedStatement$EvaluationWindowSec` is "the amount of time, in seconds, that
/// WAF should include in its request counts, looking back from the current time",
/// and the member's own doc enumerates what it accepts: "Valid settings are 60, 120,
/// 300, and 600." The member carries no `@range` narrowing the numeric domain, so
/// this is an enumerated service rule rather than a bound: a value inside the domain
/// but outside this set is refused ([`statement_settings_refusal`]).
///
/// The member's modelled zero-value default is `0`, which is not one of these, so a
/// request that omits it is not judged against them and gets the window its doc
/// publishes instead ([`DEFAULT_EVALUATION_WINDOW_SEC`]).
pub const VALID_EVALUATION_WINDOWS_SEC: &[i64] = &[60, 120, 300, 600];

/// The statements of this model that INSPECT a request component, as the `FieldToMatch`
/// each one inspects paired with the transformations it applies to the raw query string
/// before that component is parsed.
///
/// Every statement that inspects a request component also carries
/// `PreParseTextTransformations`, and the model states the SAME restrictions on all of
/// them (the one `PreParseTextTransformation` documents, and the one every match pattern
/// documents), so one accessor covers every statement kind the judgements below have to
/// reach.
///
/// One arm per statement kind that inspects a component: the component it inspects and
/// the pre-parse transformations it applies to the raw query string first. A statement
/// kind the model grows the member on belongs here, so every judgement and the charge
/// all reach it.
pub fn inspections(
    statement: &Statement,
) -> Vec<(&FieldToMatch, Option<&Vec<PreParseTextTransformation>>)> {
    [
        statement.byte_match_statement.as_ref().map(|statement| {
            (
                &statement.field_to_match,
                statement.pre_parse_text_transformations.as_ref(),
            )
        }),
        statement.sqli_match_statement.as_ref().map(|statement| {
            (
                &statement.field_to_match,
                statement.pre_parse_text_transformations.as_ref(),
            )
        }),
        statement.xss_match_statement.as_ref().map(|statement| {
            (
                &statement.field_to_match,
                statement.pre_parse_text_transformations.as_ref(),
            )
        }),
        statement.size_constraint_statement.as_ref().map(|statement| {
            (
                &statement.field_to_match,
                statement.pre_parse_text_transformations.as_ref(),
            )
        }),
        statement.regex_match_statement.as_ref().map(|statement| {
            (
                &statement.field_to_match,
                statement.pre_parse_text_transformations.as_ref(),
            )
        }),
        statement
            .regex_pattern_set_reference_statement
            .as_ref()
            .map(|statement| {
                (
                    &statement.field_to_match,
                    statement.pre_parse_text_transformations.as_ref(),
                )
            }),
    ]
    .into_iter()
    .flatten()
    .collect()
}

/// The statements of `statement` that carry `PreParseTextTransformations`, over
/// [`inspections`]: a statement that carries the member not at all applies no
/// transformation to anything, so it is not one this reading reports.
pub fn pre_parse_inspections(
    statement: &Statement,
) -> Vec<(&FieldToMatch, &[PreParseTextTransformation])> {
    inspections(statement)
        .into_iter()
        .filter_map(|(field_to_match, pre_parse)| {
            pre_parse.map(|transformations| (field_to_match, transformations.as_slice()))
        })
        .collect()
}

/// Whether `field_to_match` is a request component pre-parse text transformations are
/// defined for.
///
/// A pre-parse text transformation normalizes "the raw query string before WAF parses
/// it into individual query arguments", so it is defined only for the components that
/// ARE parsed out of that query string: "pre-parse text transformations are only
/// supported when `FieldToMatch` is `SingleQueryArgument` or `AllQueryArguments`"
/// (`smithy_query(query="shape",shape="PreParseTextTransformation")`). Any other
/// component is reached without parsing the query string, so there is nothing for the
/// transformation to normalize.
pub fn supports_pre_parse_text_transformations(field_to_match: &FieldToMatch) -> bool {
    field_to_match.single_query_argument.is_some() || field_to_match.all_query_arguments.is_some()
}

/// The refusal the CONFIGURATIONS a managed rule group statement carries earn from a
/// setting of one that is a one-of, or `None` when every such setting names exactly one
/// of its alternatives.
///
/// A `ManagedRuleGroupConfig` is "additional information that's used by a managed rule
/// group", and a setting of one whose own documentation states which of its members may
/// be set is the same judgement every other one-of of this service gets
/// ([`EXACTLY_ONE_CONDITION_REQUIRED_REASON`]): the AI security rule group's
/// `BedrockGuardrails` is
/// "specify exactly one of the following settings: `Disable`, `ProtectRequestOnly`, or
/// `ProtectRequestAndResponse`"
/// (`smithy_query(query="shape",shape="BedrockGuardrails")`), so a configuration naming
/// none of the three says nothing about whether the rule group inspects with Amazon
/// Bedrock Guardrails and one naming several says two things, and neither is a
/// configuration WAF stores or prices. The `Field` is the value
/// `ParameterExceptionField` carries for the setting ([`FIELD_BEDROCK_GUARDRAILS`]) and
/// the `Parameter` the setting's own shape name, like every other one-of refusal.
///
/// One arm per configuration setting that is a one-of, so a setting the model grows
/// belongs here — and the configurations of ONE statement are judged together, because
/// the list is "additional information" about that one statement.
fn managed_rule_group_config_refusal(
    configs: &[ManagedRuleGroupConfig],
) -> Option<WAFInvalidParameterException> {
    configs
        .iter()
        .filter_map(|config| config.aws_managed_rules_ai_security_rule_set.as_ref())
        .any(|ai_security| {
            let guardrails = &ai_security.bedrock_guardrails;
            alternatives_set(&[
                guardrails.disable.is_some(),
                guardrails.protect_request_only.is_some(),
                guardrails.protect_request_and_response.is_some(),
            ]) != 1
        })
        .then(|| {
            invalid_parameter_exception(
                FIELD_BEDROCK_GUARDRAILS,
                PARAMETER_BEDROCK_GUARDRAILS,
                EXACTLY_ONE_CONDITION_REQUIRED_REASON,
            )
        })
}

/// The refusal one STATEMENT of `rules` earns from its own settings, or `None` when
/// every statement in the list is one WAF accepts.
///
/// Run by every operation that takes a rule list — the four that save one and the one
/// that prices one — before anything is written or quoted, so a refused call stores
/// nothing and quotes nothing:
///
/// * a `RateBasedStatement` written anywhere other than as a rule's own top-level
///   `Statement`. The nestable statements are the ones the model says can be nested
///   ("you can use any statement that can be nested", `NotStatement$Statement` and
///   the two logical lists), and a rate-based statement is not one of them: it counts
///   the requests of a whole rule over time, which has no meaning as one operand of a
///   match. The `Field` names the statement kind and the `Parameter` the member it
///   was written as.
/// * a `RateBasedStatement$EvaluationWindowSec` outside the four windows the member
///   enumerates ([`VALID_EVALUATION_WINDOWS_SEC`]), with the rejected value itself as
///   the `Parameter`. The member's modelled zero-value default stands for an absent
///   member, which asks for the window the member documents instead
///   ([`DEFAULT_EVALUATION_WINDOW_SEC`]) and so is not judged against the set.
/// * a statement applying `PreParseTextTransformations` to a `FieldToMatch` they are
///   not defined for ([`supports_pre_parse_text_transformations`]). The member carries
///   no `@length(min 1)`, so a list that is present and EMPTY is well formed and
///   applies no transformation to anything, which is accepted.
/// * a `RateBasedStatement$CustomKeys` list that aggregates on the request's address
///   and on nothing else ([`aggregates_on_an_address_alone`]).
/// * a `ManagedRuleGroupStatement$ManagedRuleGroupConfigs` entry whose own one-of
///   setting names none or several of its alternatives
///   ([`managed_rule_group_config_refusal`]).
/// * a `ManagedRuleGroupStatement` that runs a group it carries no configuration for,
///   or whose anti-DDoS client-side action is configured outside the bounds that
///   setting takes ([`managed_rule_group_configuration_refusal`]).
/// * a `ByteMatchStatement` whose `SearchString` is not one its `PositionalConstraint`
///   can search for ([`byte_match_search_string_refusal`]).
/// * a statement inspecting a request component whose MATCH PATTERN names other than
///   exactly one of its selectors ([`match_pattern_refusal`]).
///
/// Walked with an explicit worklist, like every other walk over a caller-supplied
/// rule tree ([`validate_statement_nesting`]), and one rule at a time, so the refusal
/// is the first offending rule's in the order the request wrote them.
pub fn statement_settings_refusal(rules: &[Rule]) -> Option<WAFInvalidParameterException> {
    for rule in rules {
        let mut pending: Vec<(&Statement, bool)> = vec![(&rule.statement, true)];
        while let Some((statement, top_level)) = pending.pop() {
            if let Some(rate_based) = statement.rate_based_statement.as_deref() {
                if !top_level {
                    return Some(invalid_parameter_exception(
                        FIELD_RATE_BASED_STATEMENT,
                        PARAMETER_RATE_BASED_STATEMENT,
                        STATEMENT_REFERENCE_NOT_VALID_REASON,
                    ));
                }
                let window = rate_based.evaluation_window_sec;
                if window != 0 && !VALID_EVALUATION_WINDOWS_SEC.contains(&window) {
                    return Some(invalid_parameter_exception(
                        FIELD_RATE_BASED_STATEMENT,
                        &window.to_string(),
                        PARAMETER_NOT_VALID_REASON,
                    ));
                }
                if rate_based
                    .custom_keys
                    .as_deref()
                    .is_some_and(aggregates_on_an_address_alone)
                {
                    return Some(invalid_parameter_exception_without_field(
                        PARAMETER_DEPENDENT_CUSTOM_KEYS,
                        PARAMETER_VALUE_NOT_SUPPORTED_REASON,
                    ));
                }
            }
            if let Some(refusal) = statement
                .byte_match_statement
                .as_ref()
                .and_then(byte_match_search_string_refusal)
            {
                return Some(refusal);
            }
            if let Some(refusal) = inspections(statement)
                .into_iter()
                .find_map(|(field_to_match, _)| match_pattern_refusal(field_to_match))
            {
                return Some(refusal);
            }
            if let Some(refusal) = statement
                .managed_rule_group_statement
                .as_deref()
                .and_then(|managed| managed.managed_rule_group_configs.as_deref())
                .and_then(managed_rule_group_config_refusal)
            {
                return Some(refusal);
            }
            if let Some(refusal) = statement
                .managed_rule_group_statement
                .as_deref()
                .and_then(managed_rule_group_configuration_refusal)
            {
                return Some(refusal);
            }
            if pre_parse_inspections(statement)
                .into_iter()
                .any(|(field_to_match, pre_parse)| {
                    !pre_parse.is_empty() && !supports_pre_parse_text_transformations(field_to_match)
                })
            {
                return Some(invalid_parameter_exception(
                    FIELD_PRE_PARSE_TEXT_TRANSFORMATION,
                    PARAMETER_PRE_PARSE_TEXT_TRANSFORMATION,
                    PRE_PARSE_UNSUPPORTED_FIELD_REASON,
                ));
            }
            pending.extend(
                nested_statements(statement)
                    .into_iter()
                    .map(|nested| (nested, false)),
            );
        }
    }
    None
}
