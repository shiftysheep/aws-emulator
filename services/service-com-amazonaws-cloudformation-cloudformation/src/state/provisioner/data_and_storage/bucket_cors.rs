// SPDX-License-Identifier: CC0-1.0

//! The CROSS-ORIGIN RESOURCE SHARING configuration an `AWS::S3::Bucket` declares, as the
//! Amazon S3 request that puts it on the bucket.
//!
//! `CorsConfiguration` is no member of `CreateBucket`'s payload, so it is installed on the
//! created bucket by the ONE call Amazon S3 publishes for it: `PutBucketCors` ("sets the
//! `cors` configuration for your bucket"). Without that call the deployed bucket has no
//! cross-origin configuration at all — `GetBucketCors` answers `NoSuchCORSConfiguration` and
//! a preflight request is answered as a bucket with no rules is — so a stack that declares
//! one would complete reporting a configuration Amazon S3 was never asked for.
//!
//! The template's spelling is not quite the API's, and the translation is what this module is
//! for: the container's list is `CorsRules` where the API carries `CORSConfiguration$CORSRules`,
//! and inside one rule `Id` is the API's `CORSRule$ID`, `ExposedHeaders` its `ExposeHeaders`
//! and `MaxAge` its `MaxAgeSeconds`
//! (`smithy_query(query="shape",shape="CORSRule")` of the `s3` model names those three).
//! `AllowedHeaders`, `AllowedMethods` and `AllowedOrigins` are spelled the same on both sides.
//! Every value travels as the template wrote it, so Amazon S3's own deserializer and handler
//! are what judge it — the published method set, the rule count, the length of an id and the
//! wildcards a pattern may carry among them.
//!
//! A declaration missing a member Amazon S3 REQUIRES is REFUSED rather than sent incomplete:
//! `CORSConfiguration$CORSRules`, `CORSRule$AllowedMethods` and `CORSRule$AllowedOrigins` are
//! each required, so a declaration stating the container without them is refused here. The
//! stack must not complete with a bucket whose cross-origin configuration the deployment
//! never set.

use super::*;

/// The property an `AWS::S3::Bucket` declares its cross-origin configuration under.
pub(in crate::state) const CORS_CONFIGURATION: &str = "CorsConfiguration";

/// The one member that container carries: the rules themselves, which the API takes as
/// `CORSConfiguration$CORSRules`.
///
/// Visible to the rest of this service's state because the schema catalogue that holds a rule's
/// `Id` to the length Amazon S3 publishes for it
/// ([`crate::state::property_validation::bounded_properties`]) names the same member chain this
/// reading walks, so the two cannot drift apart.
pub(in crate::state) const CORS_RULES: &str = "CorsRules";

/// The member of one rule that identifies it, which the API takes as `CORSRule$ID` — named here
/// for that same catalogue.
pub(in crate::state) const CORS_RULE_ID: &str = "Id";

/// The members of one rule that are spelled the same in the template and in the API.
const ALLOWED_HEADERS: &str = "AllowedHeaders";
const ALLOWED_METHODS: &str = "AllowedMethods";
const ALLOWED_ORIGINS: &str = "AllowedOrigins";

/// ...and the two the template spells differently: `CORSRule$ExposeHeaders` and
/// `CORSRule$MaxAgeSeconds` (the third, `CORSRule$ID`, is [`CORS_RULE_ID`] above).
const EXPOSED_HEADERS: &str = "ExposedHeaders";
const MAX_AGE: &str = "MaxAge";

/// The whole `CorsConfiguration` a bucket's declaration states, as the `PutBucketCors` payload
/// Amazon S3 takes — `None` for a declaration that states none, which leaves the bucket with no
/// cross-origin configuration, the state every bucket is created in.
pub(in crate::state) fn declared_cors_configuration(
    declared: &Value,
) -> Result<Option<::aws_sdk_s3::types::CorsConfiguration>, Refusal> {
    use ::aws_sdk_s3::types::{CorsConfiguration, CorsRule};

    let Some(stated) = declared.get(CORS_CONFIGURATION) else {
        return Ok(None);
    };
    let listed = stated
        .get(CORS_RULES)
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default();
    if listed.is_empty() {
        return Err(missing(CORS_RULES));
    }
    let mut rules = Vec::with_capacity(listed.len());
    for rule in listed {
        // The two lists Amazon S3 REQUIRES of every rule: "an HTTP method that you allow the
        // origin to execute" and "one or more origins you want customers to be able to access
        // the bucket from" (`CORSRule$AllowedMethods`, `CORSRule$AllowedOrigins`). WHICH methods
        // and origins those may be is Amazon S3's to judge, so the entries travel as the
        // template wrote them.
        let methods = declared_text_list(rule, ALLOWED_METHODS);
        if methods.is_empty() {
            return Err(missing(&format!("{CORS_RULES}.{ALLOWED_METHODS}")));
        }
        let origins = declared_text_list(rule, ALLOWED_ORIGINS);
        if origins.is_empty() {
            return Err(missing(&format!("{CORS_RULES}.{ALLOWED_ORIGINS}")));
        }
        rules.push(
            CorsRule::builder()
                .set_allowed_headers(listed_or_none(declared_text_list(rule, ALLOWED_HEADERS)))
                .set_allowed_methods(Some(methods))
                .set_allowed_origins(Some(origins))
                .set_expose_headers(listed_or_none(declared_text_list(rule, EXPOSED_HEADERS)))
                .set_id(declared_text(rule, CORS_RULE_ID))
                .set_max_age_seconds(whole_number(rule.get(MAX_AGE)))
                .build()
                .map_err(|error| not_sendable(CORS_RULES, &error))?,
        );
    }
    Ok(Some(
        CorsConfiguration::builder()
            .set_cors_rules(Some(rules))
            .build()
            .map_err(|error| not_sendable(CORS_CONFIGURATION, &error))?,
    ))
}

/// One optional list of a rule as the API takes it: the entries the declaration states, or
/// `None` where it states none — an absent list and an empty one ask for the same thing, which
/// is a rule that names no header of that kind at all.
fn listed_or_none(entries: Vec<String>) -> Option<Vec<String>> {
    (!entries.is_empty()).then_some(entries)
}

/// The refusal for a `CorsConfiguration` declaration missing a member Amazon S3 REQUIRES.
fn missing(member: &str) -> Refusal {
    Refusal {
        code: MISSING_PROPERTY_CODE.to_string(),
        message: format!("the {CORS_CONFIGURATION} of {S3_BUCKET} declares no {member}"),
    }
}

/// The refusal for a declared member the SDK will not build into the request shape, worded the
/// way every other sub-resource of this type words one.
fn not_sendable(member: &str, error: &dyn ::std::fmt::Display) -> Refusal {
    Refusal {
        code: UNIDENTIFIED_FAILURE.to_string(),
        message: format!(
            "the {member} of the {CORS_CONFIGURATION} of {S3_BUCKET} cannot be sent to Amazon \
             S3: {error}"
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One rule of the payload, as the assertions below read it back: the id, the methods, the
    /// origins, the allowed and exposed headers, and the cache age.
    type ReportedRule = (
        Option<String>,
        Vec<String>,
        Vec<String>,
        Vec<String>,
        Vec<String>,
        Option<i32>,
    );

    /// The payload's rules in the order the declaration listed them.
    fn reported(configuration: &::aws_sdk_s3::types::CorsConfiguration) -> Vec<ReportedRule> {
        configuration
            .cors_rules()
            .iter()
            .map(|rule| {
                (
                    rule.id().map(str::to_string),
                    rule.allowed_methods().to_vec(),
                    rule.allowed_origins().to_vec(),
                    rule.allowed_headers().to_vec(),
                    rule.expose_headers().to_vec(),
                    rule.max_age_seconds(),
                )
            })
            .collect()
    }

    /// One row of the table: the case, the declaration judged, and the payload's rules — or the
    /// member a refused declaration's sentence must name.
    type Row = (
        &'static str,
        ::serde_json::Value,
        Result<Vec<ReportedRule>, &'static str>,
    );

    /// RULE: every rule a declaration lists becomes one rule of the payload Amazon S3 is given,
    /// in the declaration's own order, with each template member under the API's name for it;
    /// a declaration stating no container asks for no call at all, and one missing a member the
    /// API requires is refused.
    ///
    /// The rows differ along what the rule generalises over: how many rules are listed, which
    /// optional members a rule states, which spelling a whole number arrives in, and which
    /// required member is absent.
    #[test]
    fn every_declared_rule_becomes_one_rule_of_the_payload() {
        let rows: &[Row] = &[
            (
                "one rule stating only the two required lists",
                ::serde_json::json!({"CorsConfiguration": {"CorsRules": [
                    {"AllowedMethods": ["GET"], "AllowedOrigins": ["*"]}
                ]}}),
                Ok(vec![(
                    None,
                    vec!["GET".to_string()],
                    vec!["*".to_string()],
                    Vec::new(),
                    Vec::new(),
                    None,
                )]),
            ),
            (
                "one rule stating every member the structure publishes",
                ::serde_json::json!({"CorsConfiguration": {"CorsRules": [{
                    "Id": "reports",
                    "AllowedHeaders": ["x-amz-*"],
                    "AllowedMethods": ["GET", "PUT"],
                    "AllowedOrigins": ["https://example.com"],
                    "ExposedHeaders": ["ETag", "x-amz-request-id"],
                    "MaxAge": 3000
                }]}}),
                Ok(vec![(
                    Some("reports".to_string()),
                    vec!["GET".to_string(), "PUT".to_string()],
                    vec!["https://example.com".to_string()],
                    vec!["x-amz-*".to_string()],
                    vec!["ETag".to_string(), "x-amz-request-id".to_string()],
                    Some(3000),
                )]),
            ),
            (
                "several rules, kept in the order the declaration lists them",
                ::serde_json::json!({"CorsConfiguration": {"CorsRules": [
                    {"Id": "first", "AllowedMethods": ["HEAD"], "AllowedOrigins": ["*"]},
                    {"Id": "second", "AllowedMethods": ["POST"], "AllowedOrigins": ["*"]},
                    {"Id": "third", "AllowedMethods": ["DELETE"], "AllowedOrigins": ["*"]}
                ]}}),
                Ok(vec![
                    (
                        Some("first".to_string()),
                        vec!["HEAD".to_string()],
                        vec!["*".to_string()],
                        Vec::new(),
                        Vec::new(),
                        None,
                    ),
                    (
                        Some("second".to_string()),
                        vec!["POST".to_string()],
                        vec!["*".to_string()],
                        Vec::new(),
                        Vec::new(),
                        None,
                    ),
                    (
                        Some("third".to_string()),
                        vec!["DELETE".to_string()],
                        vec!["*".to_string()],
                        Vec::new(),
                        Vec::new(),
                        None,
                    ),
                ]),
            ),
            (
                "a cache age written as the text a quoted scalar leaves behind",
                ::serde_json::json!({"CorsConfiguration": {"CorsRules": [
                    {"AllowedMethods": ["GET"], "AllowedOrigins": ["*"], "MaxAge": "600"}
                ]}}),
                Ok(vec![(
                    None,
                    vec!["GET".to_string()],
                    vec!["*".to_string()],
                    Vec::new(),
                    Vec::new(),
                    Some(600),
                )]),
            ),
            (
                "a method outside the published set, left to Amazon S3 to judge",
                ::serde_json::json!({"CorsConfiguration": {"CorsRules": [
                    {"AllowedMethods": ["PATCH"], "AllowedOrigins": ["*"]}
                ]}}),
                Ok(vec![(
                    None,
                    vec!["PATCH".to_string()],
                    vec!["*".to_string()],
                    Vec::new(),
                    Vec::new(),
                    None,
                )]),
            ),
            (
                "a bucket declaring no cross-origin configuration at all",
                ::serde_json::json!({"BucketName": "assets"}),
                Ok(Vec::new()),
            ),
            (
                "the container listing no rule",
                ::serde_json::json!({"CorsConfiguration": {"CorsRules": []}}),
                Err(CORS_RULES),
            ),
            (
                "the container without the list it carries",
                ::serde_json::json!({"CorsConfiguration": {}}),
                Err(CORS_RULES),
            ),
            (
                "a rule naming no allowed method",
                ::serde_json::json!({"CorsConfiguration": {"CorsRules": [
                    {"AllowedOrigins": ["*"]}
                ]}}),
                Err(ALLOWED_METHODS),
            ),
            (
                "a rule naming no allowed origin",
                ::serde_json::json!({"CorsConfiguration": {"CorsRules": [
                    {"AllowedMethods": ["GET"]}
                ]}}),
                Err(ALLOWED_ORIGINS),
            ),
        ];
        for (case, declared, expected) in rows {
            let read = declared_cors_configuration(declared);
            match (&read, expected) {
                (Ok(answered), Ok(rules)) => {
                    let payload = answered.as_ref().map(reported).unwrap_or_default();
                    assert_eq!(
                        &payload, rules,
                        "case {case:?}: expected {rules:?}, got {payload:?}"
                    );
                }
                (Err(refusal), Err(member)) => {
                    assert!(
                        refusal.message.contains(member),
                        "case {case:?}: the refusal must name {member:?}, got {:?}",
                        refusal.message
                    );
                }
                (answered, _) => panic!(
                    "case {case:?}: expected {expected:?}, got {:?}",
                    answered.as_ref().map(Option::is_some)
                ),
            }
        }
    }
}
