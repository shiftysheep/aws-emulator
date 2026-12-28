// SPDX-License-Identifier: CC0-1.0

//! How the TAG operations report an ARN of a stage no record of the account answers to.
//!
//! The tag operations are addressed by a `resourceArn` rather than by the `restApiId` /
//! `stageName` path labels of the stage operations ("the ARN of a resource that can be
//! tagged", `GetTagsRequest$resourceArn`), so the record they could not find is reported by its
//! modelled resource type and the identifiers the ARN itself carried — the way the sibling
//! usage-plan sentence does ([`super::tagged_usage_plan_not_found`]) — instead of the fixed
//! identifier sentence the stage operations answer ([`super::NO_SUCH_STAGE`]), which names
//! neither the stage nor the API the caller addressed.
//!
//! A stage cannot exist without the API that holds it, so an ARN whose API portion names no
//! stored API names no stage either: one sentence covers both, which is why it carries both
//! halves of the pair the ARN spelled.

/// The `NotFoundException` message the tag operations answer for a stage ARN that no stored
/// stage answers to, with the stage name and the REST API id read off the submitted ARN.
///
/// Reached through [`super::ComAmazonawsApigatewayBackplanecontrolserviceState::tags_of`] /
/// [`super::ComAmazonawsApigatewayBackplanecontrolserviceState::tags_of_mut`], the one lookup
/// that resolves an ARN to a stored record, so every tag operation says the same thing about
/// the same ARN.
#[must_use]
pub fn tagged_stage_not_found(rest_api_id: &str, stage_name: &str) -> String {
    format!("Stage {stage_name} on RestApi {rest_api_id} was not found")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the sentence is fixed text carrying the pair the ARN spelled, in the order the
    /// ARN spells it — the stage's own name first, then the API that would hold it.
    #[test]
    fn the_sentence_carries_the_pair_the_arn_spelled() {
        // Rows differ along the pair: an ordinary pair, one whose halves could be confused
        // with each other, and the empty halves an ARN can spell.
        let rows = [
            ("an ordinary pair", "abcd123456", "prod", "Stage prod on RestApi abcd123456 was not found"),
            ("a stage named like an api", "stage", "abcd123456", "Stage abcd123456 on RestApi stage was not found"),
            ("an empty stage name", "abcd123456", "", "Stage  on RestApi abcd123456 was not found"),
        ];
        for (case, rest_api_id, stage_name, expected) in rows {
            let answered = tagged_stage_not_found(rest_api_id, stage_name);
            assert_eq!(
                answered, expected,
                "case {case:?}: expected {expected:?}, got {answered:?}"
            );
        }
    }
}
