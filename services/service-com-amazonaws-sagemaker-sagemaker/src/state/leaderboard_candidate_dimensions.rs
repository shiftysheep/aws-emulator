// SPDX-License-Identifier: CC0-1.0

//! The DIMENSIONS contract of a leaderboard candidate's customer-model configuration: which
//! keys `Dimensions` supports, which of them require one another, what each one's value may
//! be, and the sentence each of those rules is refused with.
//!
//! One submodule beside [`crate::state::leaderboard_candidate`] rather than more lines in it,
//! because this is the INPUT contract of the configuration rather than the record derived from
//! it: a reader looking for what a dimension set must satisfy finds all of it here, and the
//! writer that holds a request against it ([`validate_leaderboard_candidate_dimensions`]) does
//! so before anything is stored.
//!
//! The contract is stated on the configuration shape itself
//! (`smithy_query(query="doc",shape="LeaderboardCustomerModelConfig")`): "`Dimensions`
//! supports the following keys. If you specify another key, `AddCandidate` returns a
//! `ValidationException` error", each supported key's own value form, "you must specify
//! `RAG_KNOWLEDGE_BASE_ARN` and `RAG_NUMBER_OF_RESULTS` together", "each key can appear only
//! once" and "dimension values can't contain whitespace, control characters, format
//! characters, or the `|` character".
//!
//! Dimensions are part of a candidate's IDENTITY — "two candidates that differ only in their
//! dimensions are distinct candidates"
//! (`smithy_query(query="doc",shape="LeaderboardCustomerModelConfig",member="Dimensions")`) —
//! so a set that breaks any of these rules is refused rather than minting a candidate the
//! service would never have created.

use ::std::sync::OnceLock;

use crate::ops::types::LeaderboardCandidateConfig;

/// The ARN of the Bedrock knowledge base a RAG candidate retrieves from.
pub const DIMENSION_RAG_KNOWLEDGE_BASE_ARN: &str = "RAG_KNOWLEDGE_BASE_ARN";

/// The versioned ARN of the Bedrock prompt used as the RAG prompt template.
pub const DIMENSION_RAG_PROMPT_TEMPLATE_ARN: &str = "RAG_PROMPT_TEMPLATE_ARN";

/// How many passages the knowledge base is asked for.
pub const DIMENSION_RAG_NUMBER_OF_RESULTS: &str = "RAG_NUMBER_OF_RESULTS";

/// When the knowledge base's settings or synced content last changed.
pub const DIMENSION_RAG_KNOWLEDGE_BASE_LAST_MODIFIED_TIME: &str =
    "RAG_KNOWLEDGE_BASE_LAST_MODIFIED_TIME";

/// The ARN of the candidate's prompt template — "this is the same as `PromptTemplateArn`".
pub const DIMENSION_PROMPT_TEMPLATE_ARN: &str = "PROMPT_TEMPLATE_ARN";

/// The configuration member `PROMPT_TEMPLATE_ARN` states the same value as, as the model
/// spells it (`LeaderboardCustomerModelConfig$PromptTemplateArn`).
pub const PROMPT_TEMPLATE_ARN_MEMBER: &str = "PromptTemplateArn";

/// The keys `Dimensions` supports, in the order the refusal that names the supported set
/// lists them. Any other key is refused ([`dimension_key_unsupported`]).
pub const LEADERBOARD_DIMENSION_KEYS: [&str; 5] = [
    DIMENSION_RAG_KNOWLEDGE_BASE_ARN,
    DIMENSION_RAG_PROMPT_TEMPLATE_ARN,
    DIMENSION_RAG_NUMBER_OF_RESULTS,
    DIMENSION_RAG_KNOWLEDGE_BASE_LAST_MODIFIED_TIME,
    DIMENSION_PROMPT_TEMPLATE_ARN,
];

/// Why a dimension set naming a key the configuration does not support is refused: the key the
/// request carried, then the supported set in the order [`LEADERBOARD_DIMENSION_KEYS`] holds
/// them, so a caller fixes the request from the sentence alone.
pub fn dimension_key_unsupported(key: &str) -> String {
    format!(
        "Unsupported dimension key: {key}. Supported keys: {}.",
        LEADERBOARD_DIMENSION_KEYS.join(", ")
    )
}

/// Why a dimension set carrying one key twice is refused: "each key can appear only once".
pub fn dimension_key_repeated(key: &str) -> String {
    format!("Dimension key {key} appears more than once.")
}

/// Why a dimension whose value does not satisfy the form its key documents is refused. The
/// value itself is not echoed — the key is what tells the caller which form to read.
pub fn dimension_value_invalid(key: &str) -> String {
    format!("Dimension {key} has an invalid value.")
}

/// Why a dimension set naming `given` without the key `required` it depends on is refused:
/// `RAG_NUMBER_OF_RESULTS` is "required when you specify `RAG_KNOWLEDGE_BASE_ARN`", the two are
/// "specified together", and the other RAG keys each "require `RAG_KNOWLEDGE_BASE_ARN`" — one
/// per-key requirement each way, so the sentence names the key that is MISSING and the key
/// whose presence requires it, whichever of the two arrived.
pub fn dimension_required_with(required: &str, given: &str) -> String {
    format!("Dimension {required} is required when {given} is set.")
}

/// Why a configuration stating the candidate's prompt template TWICE, differently, is
/// refused: `PROMPT_TEMPLATE_ARN` "is the same as `PromptTemplateArn`. If you specify both,
/// they must have the same value", so the sentence names the dimension key and the
/// configuration member that disagree rather than calling either value malformed.
pub fn dimension_disagrees_with_member(key: &str, member: &str) -> String {
    format!("Dimension {key} and {member} must have the same value.")
}

/// What every dimension VALUE may be made of, whatever its key: "dimension values can't
/// contain whitespace, control characters, format characters, or the `|` character".
const DIMENSION_VALUE_PATTERN: &str = r"^[^|\s\p{Cc}\p{Cf}]+$";

/// The form `RAG_KNOWLEDGE_BASE_ARN` documents: "`arn:partition:bedrock:region:account-id:
/// knowledge-base/knowledge-base-id`. The partition is `aws`, `aws-cn`, or `aws-us-gov`, the
/// account ID is 12 digits, and the knowledge base ID is 10 letters or digits. You can add a
/// revision suffix, a colon followed by 12 lowercase hexadecimal characters."
const KNOWLEDGE_BASE_ARN_PATTERN: &str = concat!(
    r"^arn:(aws|aws-cn|aws-us-gov):bedrock:[a-z0-9\-]+:[0-9]{12}:",
    r"knowledge-base/[a-zA-Z0-9]{10}(:[0-9a-f]{12})?$"
);

/// The form `RAG_PROMPT_TEMPLATE_ARN` documents: "the versioned ARN of the Amazon Bedrock
/// prompt … `arn:partition:bedrock:region:account-id:prompt/prompt-id:version`. The prompt ID
/// is 10 letters or digits, and the version number (1 to 5 digits) is required."
const RAG_PROMPT_TEMPLATE_ARN_PATTERN: &str = concat!(
    r"^arn:(aws|aws-cn|aws-us-gov):bedrock:[a-z0-9\-]+:[0-9]{12}:",
    r"prompt/[a-zA-Z0-9]{10}:[0-9]{1,5}$"
);

/// The form `RAG_KNOWLEDGE_BASE_LAST_MODIFIED_TIME` documents: "an RFC 3339 timestamp in UTC
/// that ends in `Z`, such as `2026-11-20T18:30:00Z`. A fractional second can have 1 to 9
/// digits, without trailing zeros."
const KNOWLEDGE_BASE_LAST_MODIFIED_PATTERN: &str =
    r"^[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{2}:[0-9]{2}:[0-9]{2}(\.[0-9]{1,9})?Z$";

/// The length `PROMPT_TEMPLATE_ARN` documents: "the ARN of the candidate's prompt template,
/// from 20 to 2048 characters", the same bound `PromptTemplateArn` itself carries.
const PROMPT_TEMPLATE_ARN_LENGTH: ::std::ops::RangeInclusive<usize> = 20..=2048;

/// Hold `config`'s `Dimensions` against the contract its shape documents, answering the
/// sentence the first broken rule is refused with.
///
/// Every rule is a rule of the SET, so the whole set is held against all of them before a
/// caller is told it is good: the keys are the supported ones, each appears once, each value
/// satisfies the form its key documents, and the keys that depend on one another are given
/// together. A configuration carrying no dimensions at all satisfies the contract — the list
/// is modelled `@length 0..50`.
pub fn validate_leaderboard_candidate_dimensions(
    config: &LeaderboardCandidateConfig,
) -> Result<(), String> {
    let Some(model) = config.customer_model_config.as_ref() else {
        return Ok(());
    };
    let dimensions = model.dimensions.as_deref().unwrap_or_default();

    // Walked in the order the request carried them, so the refusal names the first dimension
    // that breaks a rule rather than one the caller has to hunt for.
    let mut seen: Vec<&str> = Vec::with_capacity(dimensions.len());
    for dimension in dimensions {
        let key = dimension.key.as_str();
        if !LEADERBOARD_DIMENSION_KEYS.contains(&key) {
            return Err(dimension_key_unsupported(key));
        }
        if seen.contains(&key) {
            return Err(dimension_key_repeated(key));
        }
        seen.push(key);
        if !dimension_value_is_well_formed(key, &dimension.value) {
            return Err(dimension_value_invalid(key));
        }
    }

    let present = |key: &str| seen.contains(&key);
    // "You must specify RAG_KNOWLEDGE_BASE_ARN and RAG_NUMBER_OF_RESULTS together", and the
    // other RAG keys each "require RAG_KNOWLEDGE_BASE_ARN": a dimension that describes the
    // retrieval has nothing to describe without the knowledge base it retrieves from, and the
    // count the knowledge base is read with is required with it ("specify the value even if
    // it's the default"). Each requirement names the key that is MISSING.
    let dependencies = [
        (
            DIMENSION_RAG_NUMBER_OF_RESULTS,
            DIMENSION_RAG_KNOWLEDGE_BASE_ARN,
        ),
        (
            DIMENSION_RAG_KNOWLEDGE_BASE_ARN,
            DIMENSION_RAG_NUMBER_OF_RESULTS,
        ),
        (
            DIMENSION_RAG_KNOWLEDGE_BASE_ARN,
            DIMENSION_RAG_PROMPT_TEMPLATE_ARN,
        ),
        (
            DIMENSION_RAG_KNOWLEDGE_BASE_ARN,
            DIMENSION_RAG_KNOWLEDGE_BASE_LAST_MODIFIED_TIME,
        ),
    ];
    for (required, given) in dependencies {
        if present(given) && !present(required) {
            return Err(dimension_required_with(required, given));
        }
    }

    // "This is the same as PromptTemplateArn. If you specify both, they must have the same
    // value": a configuration stating the candidate's prompt template twice, differently,
    // states two different candidates.
    let stated_twice = dimensions
        .iter()
        .find(|dimension| dimension.key == DIMENSION_PROMPT_TEMPLATE_ARN)
        .zip(model.prompt_template_arn.as_deref())
        .is_some_and(|(dimension, member)| dimension.value != member);
    if stated_twice {
        return Err(dimension_disagrees_with_member(
            DIMENSION_PROMPT_TEMPLATE_ARN,
            PROMPT_TEMPLATE_ARN_MEMBER,
        ));
    }
    Ok(())
}

/// Whether `value` satisfies the form `key` documents for its value, and the character set
/// every dimension value is drawn from.
fn dimension_value_is_well_formed(key: &str, value: &str) -> bool {
    static CHARACTERS: OnceLock<::regex::Regex> = OnceLock::new();
    static KNOWLEDGE_BASE_ARN: OnceLock<::regex::Regex> = OnceLock::new();
    static RAG_PROMPT_TEMPLATE_ARN: OnceLock<::regex::Regex> = OnceLock::new();

    if !compiled(&CHARACTERS, DIMENSION_VALUE_PATTERN).is_match(value) {
        return false;
    }
    match key {
        DIMENSION_RAG_KNOWLEDGE_BASE_ARN => {
            compiled(&KNOWLEDGE_BASE_ARN, KNOWLEDGE_BASE_ARN_PATTERN).is_match(value)
        }
        DIMENSION_RAG_PROMPT_TEMPLATE_ARN => {
            compiled(&RAG_PROMPT_TEMPLATE_ARN, RAG_PROMPT_TEMPLATE_ARN_PATTERN).is_match(value)
        }
        DIMENSION_RAG_NUMBER_OF_RESULTS => number_of_results_is_well_formed(value),
        DIMENSION_RAG_KNOWLEDGE_BASE_LAST_MODIFIED_TIME => last_modified_time_is_well_formed(value),
        DIMENSION_PROMPT_TEMPLATE_ARN => PROMPT_TEMPLATE_ARN_LENGTH.contains(&value.chars().count()),
        // A key the supported set does not hold is refused before its value is read.
        _ => false,
    }
}

/// Whether `value` is a count of passages `RAG_NUMBER_OF_RESULTS` admits: "from 1 to 100, with
/// no leading zeros", so it is the decimal digits of a number in that range and nothing else —
/// no sign, no padding, no fraction.
fn number_of_results_is_well_formed(value: &str) -> bool {
    !value.is_empty()
        && !value.starts_with('0')
        && value.bytes().all(|byte| byte.is_ascii_digit())
        && value
            .parse::<u32>()
            .is_ok_and(|results| (1..=100).contains(&results))
}

/// Whether `value` is an instant `RAG_KNOWLEDGE_BASE_LAST_MODIFIED_TIME` admits: the RFC 3339
/// spelling in UTC ending in `Z`, whose fractional second — where it carries one — has 1 to 9
/// digits and no trailing zero, and which names a real instant on the calendar.
fn last_modified_time_is_well_formed(value: &str) -> bool {
    static FORM: OnceLock<::regex::Regex> = OnceLock::new();

    if !compiled(&FORM, KNOWLEDGE_BASE_LAST_MODIFIED_PATTERN).is_match(value) {
        return false;
    }
    let fraction_has_trailing_zero = value
        .trim_end_matches('Z')
        .split_once('.')
        .is_some_and(|(_, fraction)| fraction.ends_with('0'));
    !fraction_has_trailing_zero && ::chrono::DateTime::parse_from_rfc3339(value).is_ok()
}

/// `pattern` as an expression, compiled once per process into the cell beside its caller —
/// the way this crate's other form checks hold a documented pattern.
fn compiled<'form>(form: &'form OnceLock<::regex::Regex>, pattern: &str) -> &'form ::regex::Regex {
    form.get_or_init(|| ::regex::Regex::new(pattern).expect("the documented form compiles"))
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::ops::types::{LeaderboardCandidateDimension, LeaderboardCustomerModelConfig};

    /// The `(Key, Value)` pairs one case sends as `Dimensions`, in request order.
    type Dimensions = Vec<(&'static str, &'static str)>;

    /// One row of the accepted table: what it varies, its dimensions, and the configuration's
    /// own `PromptTemplateArn` where the row states one.
    type AcceptedCase = (&'static str, Dimensions, Option<&'static str>);

    /// One row of the refused table: an [`AcceptedCase`] plus the sentence it is refused with.
    type RefusedCase = (&'static str, Dimensions, Option<&'static str>, String);

    /// A knowledge base ARN of the documented form, so a row that varies another member is
    /// not refused for this one.
    const KNOWLEDGE_BASE: &str = "arn:aws:bedrock:us-west-2:000000000000:knowledge-base/ABCDE12345";

    /// A configuration carrying `dimensions` and, where `prompt_template_arn` is given, the
    /// configuration member of the same name.
    fn config(
        dimensions: &[(&str, &str)],
        prompt_template_arn: Option<&str>,
    ) -> LeaderboardCandidateConfig {
        LeaderboardCandidateConfig {
            customer_model_config: Some(LeaderboardCustomerModelConfig {
                model_ref: "model-under-test".to_string(),
                dataset_arn: None,
                eval_criteria_arn:
                    "arn:aws:sagemaker:us-west-2:000000000000:hub-content/hub/JsonDoc/criteria"
                        .to_string(),
                prompt_template_arn: prompt_template_arn.map(str::to_string),
                dimensions: Some(
                    dimensions
                        .iter()
                        .map(|(key, value)| LeaderboardCandidateDimension {
                            key: (*key).to_string(),
                            value: (*value).to_string(),
                        })
                        .collect(),
                ),
            }),
        }
    }

    /// RULE: a dimension set the contract admits is accepted — the supported keys, each at
    /// most once, each value in the form its key documents, and the keys that depend on one
    /// another given together.
    #[test]
    fn a_documented_dimension_set_is_accepted() {
        // Rows differ along WHICH supported keys the set holds and along the published bounds
        // of the value forms (the first and last count of results, a fractional second of one
        // and of nine digits, a revision suffix on the knowledge base).
        let cases: &[AcceptedCase] = &[
            ("no dimensions at all", vec![], None),
            (
                "the pair, the first count of results",
                vec![
                    (DIMENSION_RAG_KNOWLEDGE_BASE_ARN, KNOWLEDGE_BASE),
                    (DIMENSION_RAG_NUMBER_OF_RESULTS, "1"),
                ],
                None,
            ),
            (
                "the pair, the last count of results",
                vec![
                    (DIMENSION_RAG_KNOWLEDGE_BASE_ARN, KNOWLEDGE_BASE),
                    (DIMENSION_RAG_NUMBER_OF_RESULTS, "100"),
                ],
                None,
            ),
            (
                "a knowledge base with a revision suffix",
                vec![
                    (
                        DIMENSION_RAG_KNOWLEDGE_BASE_ARN,
                        "arn:aws-us-gov:bedrock:us-gov-west-1:000000000000:\
                         knowledge-base/ABCDE12345:0123456789ab",
                    ),
                    (DIMENSION_RAG_NUMBER_OF_RESULTS, "7"),
                ],
                None,
            ),
            (
                "every supported key, a one-digit fractional second",
                vec![
                    (DIMENSION_RAG_KNOWLEDGE_BASE_ARN, KNOWLEDGE_BASE),
                    (DIMENSION_RAG_NUMBER_OF_RESULTS, "20"),
                    (
                        DIMENSION_RAG_PROMPT_TEMPLATE_ARN,
                        "arn:aws:bedrock:us-west-2:000000000000:prompt/PROMPT1234:7",
                    ),
                    (
                        DIMENSION_RAG_KNOWLEDGE_BASE_LAST_MODIFIED_TIME,
                        "2026-11-20T18:30:00.5Z",
                    ),
                    (
                        DIMENSION_PROMPT_TEMPLATE_ARN,
                        "arn:aws:sagemaker:us-west-2:000000000000:hub-content/hub/Prompt/p",
                    ),
                ],
                // The same value the dimension states, which is what "they must have the
                // same value" asks for.
                Some("arn:aws:sagemaker:us-west-2:000000000000:hub-content/hub/Prompt/p"),
            ),
            (
                "a nine-digit fractional second without a trailing zero",
                vec![
                    (DIMENSION_RAG_KNOWLEDGE_BASE_ARN, KNOWLEDGE_BASE),
                    (DIMENSION_RAG_NUMBER_OF_RESULTS, "99"),
                    (
                        DIMENSION_RAG_KNOWLEDGE_BASE_LAST_MODIFIED_TIME,
                        "2026-11-20T18:30:00.123456789Z",
                    ),
                ],
                None,
            ),
        ];
        for (case, dimensions, prompt_template_arn) in cases {
            let held =
                validate_leaderboard_candidate_dimensions(&config(dimensions, *prompt_template_arn));
            assert_eq!(
                held,
                Ok(()),
                "case {case:?}: expected the set to be accepted, got {held:?}"
            );
        }
    }

    /// RULE: every documented rule of the set is refused with its own sentence — an
    /// unsupported key naming the supported set, a repeated key, a value outside the form its
    /// key documents, and a key given without the one it depends on.
    #[test]
    fn a_dimension_set_breaking_a_documented_rule_is_refused_with_its_sentence() {
        let supported = LEADERBOARD_DIMENSION_KEYS.join(", ");
        // Rows differ along WHICH rule is broken and, within a rule, along the form the
        // breakage takes: a key outside the set, a key twice, each value form at and past its
        // published bounds, and each dependency in both directions.
        let cases: &[RefusedCase] = &[
            (
                "a key the set does not hold",
                vec![("RAG_TOP_K", "8")],
                None,
                format!("Unsupported dimension key: RAG_TOP_K. Supported keys: {supported}."),
            ),
            (
                "a supported key spelled in another case",
                vec![("rag_number_of_results", "4")],
                None,
                format!(
                    "Unsupported dimension key: rag_number_of_results. Supported keys: \
                     {supported}."
                ),
            ),
            (
                "one key twice",
                vec![
                    (DIMENSION_RAG_KNOWLEDGE_BASE_ARN, KNOWLEDGE_BASE),
                    (DIMENSION_RAG_NUMBER_OF_RESULTS, "4"),
                    (DIMENSION_RAG_NUMBER_OF_RESULTS, "9"),
                ],
                None,
                "Dimension key RAG_NUMBER_OF_RESULTS appears more than once.".to_string(),
            ),
            (
                "a count of results below the first",
                vec![
                    (DIMENSION_RAG_KNOWLEDGE_BASE_ARN, KNOWLEDGE_BASE),
                    (DIMENSION_RAG_NUMBER_OF_RESULTS, "0"),
                ],
                None,
                "Dimension RAG_NUMBER_OF_RESULTS has an invalid value.".to_string(),
            ),
            (
                "a count of results past the last",
                vec![
                    (DIMENSION_RAG_KNOWLEDGE_BASE_ARN, KNOWLEDGE_BASE),
                    (DIMENSION_RAG_NUMBER_OF_RESULTS, "101"),
                ],
                None,
                "Dimension RAG_NUMBER_OF_RESULTS has an invalid value.".to_string(),
            ),
            (
                "a count of results with a leading zero",
                vec![
                    (DIMENSION_RAG_KNOWLEDGE_BASE_ARN, KNOWLEDGE_BASE),
                    (DIMENSION_RAG_NUMBER_OF_RESULTS, "05"),
                ],
                None,
                "Dimension RAG_NUMBER_OF_RESULTS has an invalid value.".to_string(),
            ),
            (
                "a count of results that is not a number",
                vec![
                    (DIMENSION_RAG_KNOWLEDGE_BASE_ARN, KNOWLEDGE_BASE),
                    (DIMENSION_RAG_NUMBER_OF_RESULTS, "ten"),
                ],
                None,
                "Dimension RAG_NUMBER_OF_RESULTS has an invalid value.".to_string(),
            ),
            (
                "a knowledge base that is not one of its ARNs",
                vec![
                    (
                        DIMENSION_RAG_KNOWLEDGE_BASE_ARN,
                        "arn:aws:bedrock:us-west-2:000000000000:knowledge-base/TOOSHORT",
                    ),
                    (DIMENSION_RAG_NUMBER_OF_RESULTS, "4"),
                ],
                None,
                "Dimension RAG_KNOWLEDGE_BASE_ARN has an invalid value.".to_string(),
            ),
            (
                "a RAG prompt template with no version",
                vec![
                    (DIMENSION_RAG_KNOWLEDGE_BASE_ARN, KNOWLEDGE_BASE),
                    (DIMENSION_RAG_NUMBER_OF_RESULTS, "4"),
                    (
                        DIMENSION_RAG_PROMPT_TEMPLATE_ARN,
                        "arn:aws:bedrock:us-west-2:000000000000:prompt/PROMPT1234",
                    ),
                ],
                None,
                "Dimension RAG_PROMPT_TEMPLATE_ARN has an invalid value.".to_string(),
            ),
            (
                "a last-modified time that is not in UTC",
                vec![
                    (DIMENSION_RAG_KNOWLEDGE_BASE_ARN, KNOWLEDGE_BASE),
                    (DIMENSION_RAG_NUMBER_OF_RESULTS, "4"),
                    (
                        DIMENSION_RAG_KNOWLEDGE_BASE_LAST_MODIFIED_TIME,
                        "2026-11-20T18:30:00+01:00",
                    ),
                ],
                None,
                "Dimension RAG_KNOWLEDGE_BASE_LAST_MODIFIED_TIME has an invalid value."
                    .to_string(),
            ),
            (
                "a last-modified time whose fraction has a trailing zero",
                vec![
                    (DIMENSION_RAG_KNOWLEDGE_BASE_ARN, KNOWLEDGE_BASE),
                    (DIMENSION_RAG_NUMBER_OF_RESULTS, "4"),
                    (
                        DIMENSION_RAG_KNOWLEDGE_BASE_LAST_MODIFIED_TIME,
                        "2026-11-20T18:30:00.50Z",
                    ),
                ],
                None,
                "Dimension RAG_KNOWLEDGE_BASE_LAST_MODIFIED_TIME has an invalid value."
                    .to_string(),
            ),
            (
                "a last-modified time that is not a day of the calendar",
                vec![
                    (DIMENSION_RAG_KNOWLEDGE_BASE_ARN, KNOWLEDGE_BASE),
                    (DIMENSION_RAG_NUMBER_OF_RESULTS, "4"),
                    (
                        DIMENSION_RAG_KNOWLEDGE_BASE_LAST_MODIFIED_TIME,
                        "2026-02-30T18:30:00Z",
                    ),
                ],
                None,
                "Dimension RAG_KNOWLEDGE_BASE_LAST_MODIFIED_TIME has an invalid value."
                    .to_string(),
            ),
            (
                "a prompt template ARN shorter than its bound",
                vec![(DIMENSION_PROMPT_TEMPLATE_ARN, "arn:aws:sagemaker")],
                None,
                "Dimension PROMPT_TEMPLATE_ARN has an invalid value.".to_string(),
            ),
            (
                "a prompt template stated twice, differently",
                vec![(
                    DIMENSION_PROMPT_TEMPLATE_ARN,
                    "arn:aws:sagemaker:us-west-2:000000000000:hub-content/hub/Prompt/one",
                )],
                Some("arn:aws:sagemaker:us-west-2:000000000000:hub-content/hub/Prompt/two"),
                "Dimension PROMPT_TEMPLATE_ARN and PromptTemplateArn must have the same value."
                    .to_string(),
            ),
            (
                "the knowledge base without the count of results",
                vec![(DIMENSION_RAG_KNOWLEDGE_BASE_ARN, KNOWLEDGE_BASE)],
                None,
                "Dimension RAG_NUMBER_OF_RESULTS is required when RAG_KNOWLEDGE_BASE_ARN is \
                 set."
                    .to_string(),
            ),
            (
                "the count of results without the knowledge base",
                vec![(DIMENSION_RAG_NUMBER_OF_RESULTS, "4")],
                None,
                "Dimension RAG_KNOWLEDGE_BASE_ARN is required when RAG_NUMBER_OF_RESULTS is \
                 set."
                    .to_string(),
            ),
            (
                "the RAG prompt template without the knowledge base",
                vec![(
                    DIMENSION_RAG_PROMPT_TEMPLATE_ARN,
                    "arn:aws:bedrock:us-west-2:000000000000:prompt/PROMPT1234:7",
                )],
                None,
                "Dimension RAG_KNOWLEDGE_BASE_ARN is required when RAG_PROMPT_TEMPLATE_ARN is \
                 set."
                    .to_string(),
            ),
            (
                "the knowledge base's last-modified time without the knowledge base",
                vec![(
                    DIMENSION_RAG_KNOWLEDGE_BASE_LAST_MODIFIED_TIME,
                    "2026-11-20T18:30:00Z",
                )],
                None,
                "Dimension RAG_KNOWLEDGE_BASE_ARN is required when \
                 RAG_KNOWLEDGE_BASE_LAST_MODIFIED_TIME is set."
                    .to_string(),
            ),
        ];
        for (case, dimensions, prompt_template_arn, expected) in cases {
            let held =
                validate_leaderboard_candidate_dimensions(&config(dimensions, *prompt_template_arn));
            assert_eq!(
                held,
                Err(expected.clone()),
                "case {case:?}: expected that refusal, got {held:?}"
            );
        }
    }
}
