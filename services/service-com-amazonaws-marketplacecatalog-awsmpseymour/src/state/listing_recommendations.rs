// SPDX-License-Identifier: CC0-1.0

//! What a control of [`FRAMEWORK_LISTING_RECOMMENDATIONS`] PRODUCES: the
//! `ControlSummary` the model declares for a control that recommends something
//! about a listing.
//!
//! `ControlSummary` is "a summary of what a control produced" whose one member
//! is `ListingRecommendations`, "the recommendations that a listing
//! recommendations control produced for the listing", and that union is
//! "exactly one member … corresponding to the control: content recommendations
//! for a product, content recommendations for a solution, or feature
//! recommendations" (`smithy_query(query="shape",
//! shape="ControlSummary,ListingRecommendations")`) — so the framework has one
//! control per kind of recommendation, each reporting what it produced over the
//! listing the catalog holds.

use super::*;

/// The control of [`FRAMEWORK_LISTING_RECOMMENDATIONS`] that recommends the
/// CONTENT of a listing: it reports one `ContentRecommendation` per field of
/// [`LISTING_FIELDS`] that needs one, which is what
/// `ListingRecommendations$ProductContentRecommendations` carries.
pub const CONTROL_LISTING_CONTENT_RECOMMENDATIONS: &str = "ListingContentRecommendations";

/// The control of [`FRAMEWORK_LISTING_RECOMMENDATIONS`] that recommends the
/// FEATURES to use with a listing: `ListingRecommendations$FeatureRecommendations`
/// is "the recommendations for AWS Marketplace features to use with the
/// listing".
pub const CONTROL_LISTING_FEATURE_RECOMMENDATIONS: &str = "ListingFeatureRecommendations";

/// The controls of [`FRAMEWORK_LISTING_RECOMMENDATIONS`], in the order an
/// assessment reports them: one per kind of recommendation the model's
/// `ListingRecommendations` union declares for a PRODUCT listing.
///
/// The union's third member, `SolutionContentRecommendations`, recommends the
/// content of "a solution listing"; `StartAssessment` assesses "a product
/// entity" ("the unique ID of the product entity to assess"), so no control of
/// this catalog produces one — reported by nothing rather than filled with a
/// solution's content for a product.
pub const LISTING_RECOMMENDATIONS_CONTROLS: &[&str] = &[
    CONTROL_LISTING_CONTENT_RECOMMENDATIONS,
    CONTROL_LISTING_FEATURE_RECOMMENDATIONS,
];

/// A `ContentRecommendationStatus`: "`INSUFFICIENT_CONTEXT` - the service
/// couldn't propose a value. The follow-up questions say what is missing."
///
/// Every content recommendation this catalog produces carries it: the emulator
/// reports what the listing it holds is missing and asks for it, and proposes no
/// text of its own — the other status, "`GENERATED` - the service proposed
/// values for the field", would claim values nothing authored.
pub const CONTENT_INSUFFICIENT_CONTEXT: &str = "INSUFFICIENT_CONTEXT";

/// A `RecommendedFeatureStatus`: "`PASS` - the listing already has the
/// feature."
pub const FEATURE_PASS: &str = "PASS";

/// The other `RecommendedFeatureStatus`: "`FAIL` - the feature is one to turn
/// on."
pub const FEATURE_FAIL: &str = "FAIL";

/// An `ErrorScope$Name` for a fault about the features a listing offers.
pub const SCOPE_LISTING_FEATURES: &str = "FEATURES";

/// One AWS Marketplace feature this catalog recommends for a listing, with the
/// details member that says the listing offers it and why it is recommended.
#[derive(Debug, Clone, Copy)]
pub struct ListingFeature {
    /// A `RecommendedFeatureId` (`RECOMMENDED_FEATURE_ID_VALUES`).
    pub id: &'static str,
    /// The details member a listing declares the feature in. The model declares
    /// no shape for a listing's details, so the member is named for the feature
    /// it offers, as every other member this catalog reads out of a change's
    /// details is.
    pub member: &'static str,
    /// `FeatureRecommendation$Rationale`: "why the feature is recommended."
    pub rationale: &'static str,
}

/// The features this catalog recommends, in the ranked order
/// `FeatureRecommendations$Recommendations` reports them ("the recommended
/// features, in ranked order. The list has at most one entry for each feature
/// and up to 5 entries") — the five values `RecommendedFeatureId` publishes
/// ("valid values are `REQUEST_PRIVATE_OFFER`, `REQUEST_A_DEMO`,
/// `PROMOTIONAL_MEDIA`, `FREE_TRIAL`, and `QUICK_LAUNCH`"), each read off the
/// listing itself.
pub const LISTING_FEATURES: &[ListingFeature] = &[
    ListingFeature {
        id: "REQUEST_PRIVATE_OFFER",
        member: "PrivateOffers",
        rationale: "A buyer who needs terms of their own can ask the seller for them \
                    instead of leaving the listing.",
    },
    ListingFeature {
        id: "REQUEST_A_DEMO",
        member: "Demos",
        rationale: "A buyer evaluating the product can be shown it before buying.",
    },
    ListingFeature {
        id: "PROMOTIONAL_MEDIA",
        member: "PromotionalMedia",
        rationale: "A listing that shows the product says more about it than its text \
                    alone does.",
    },
    ListingFeature {
        id: "FREE_TRIAL",
        member: "FreeTrial",
        rationale: "A buyer can try the product before paying for it.",
    },
    ListingFeature {
        id: "QUICK_LAUNCH",
        member: "QuickLaunch",
        rationale: "A buyer can deploy the product without assembling its \
                    infrastructure first.",
    },
];

/// Whether the listing `details` declares the feature its member names: the
/// member is carried, with a value that says the listing offers it rather than
/// one that says nothing (`null`, `false`, or an empty text, list or object).
pub fn declares_feature(details: &Map<String, Value>, member: &str) -> bool {
    match details.get(member) {
        None | Some(Value::Null) => false,
        Some(Value::Bool(offered)) => *offered,
        Some(Value::String(text)) => !text.trim().is_empty(),
        Some(Value::Array(entries)) => !entries.is_empty(),
        Some(Value::Object(members)) => !members.is_empty(),
        Some(_) => true,
    }
}

/// The recommendation for one listing field that needs one: the catalog could
/// propose no value for it, so the recommendation carries the empty
/// alternatives the model states for that status, the questions whose answers
/// would let one be proposed, and the checklist of criteria the field passes and
/// fails.
fn content_recommendation(
    field: &ListingField,
    content: &FieldContent,
    missed: &str,
) -> ContentRecommendation {
    ContentRecommendation {
        status: CONTENT_INSUFFICIENT_CONTEXT.to_string(),
        alternatives: field.no_alternatives(),
        follow_up_questions: vec![FollowUpQuestion {
            question: format!("What should {} say about this listing?", field.member),
            justification: format!(
                "{missed} Answer this and the catalog has what it needs to recommend a \
                 value for it."
            ),
        }],
        findings: field_findings(field, content),
    }
}

/// Carry `recommendation` under the `ProductContentRecommendations` member of
/// the field it belongs to — "one member for each listing field", so the member
/// set is the field the recommendation is for.
fn carry_content_recommendation(
    recommendations: &mut ProductContentRecommendations,
    field: &ListingField,
    recommendation: ContentRecommendation,
) {
    let slot = match field.control {
        CONTROL_LISTING_PRODUCT_TITLE => &mut recommendations.product_title,
        CONTROL_LISTING_SHORT_DESCRIPTION => &mut recommendations.short_description,
        CONTROL_LISTING_LONG_DESCRIPTION => &mut recommendations.long_description,
        CONTROL_LISTING_SUPPORT_DESCRIPTION => &mut recommendations.support_description,
        CONTROL_LISTING_HIGHLIGHTS => &mut recommendations.highlights,
        CONTROL_LISTING_SEARCH_KEYWORDS => &mut recommendations.search_keywords,
        CONTROL_LISTING_CATEGORIES => &mut recommendations.categories,
        CONTROL_LISTING_ADDITIONAL_RESOURCES => &mut recommendations.additional_resources,
        // Every field of `LISTING_FIELDS` names one of the members above; a
        // field the shape has no member for is carried by no member rather than
        // by another field's.
        _ => return,
    };
    *slot = Some(recommendation);
}

/// What running the content-recommendations control over the members `details`
/// found: one `ContentRecommendation` per field of the listing that misses a
/// criterion ("a member is absent if nothing is recommended for that field"),
/// and the errors naming those fields.
///
/// The control reports `PASS` only when every field of the listing meets every
/// criterion, so there is nothing to recommend; the recommendations themselves
/// are reported either way, since the summary is what the control PRODUCED and
/// not whether it passed.
pub fn listing_content_recommendations_control(details: &Map<String, Value>) -> ControlAssessment {
    let mut recommendations = ProductContentRecommendations {
        // "The sources that the recommendations are based on … the list is
        // empty if there are none": every recommendation here is read off the
        // listing the catalog holds, which is no source to cite.
        citations: Vec::new(),
        ..ProductContentRecommendations::default()
    };
    let mut errors: Vec<ControlError> = Vec::new();
    for field in LISTING_FIELDS {
        let held = field_content(field, details);
        let Some((code, message, value)) = field_defect(field, &held) else {
            continue;
        };
        carry_content_recommendation(
            &mut recommendations,
            field,
            content_recommendation(field, &held, &message),
        );
        errors.push(ControlError {
            code: Some(code.to_string()),
            message: Some(message),
            scope: Some(vec![ErrorScope {
                name: Some(field.scope.to_string()),
                value,
            }]),
        });
    }
    let result = if errors.is_empty() {
        CONTROL_PASS
    } else {
        CONTROL_FAIL
    };
    ControlAssessment {
        control_id: Some(CONTROL_LISTING_CONTENT_RECOMMENDATIONS.to_string()),
        control_assessment_result: Some(result.to_string()),
        verification_source: Some(VERIFICATION_AWS_VERIFIED.to_string()),
        errors: (!errors.is_empty()).then_some(errors),
        control_summary: Some(ControlSummary::ListingRecommendations(
            ListingRecommendations::ProductContentRecommendations(recommendations),
        )),
    }
}

/// What running the feature-recommendations control over the members `details`
/// found: one recommendation per feature of [`LISTING_FEATURES`], each saying
/// whether the listing already offers it ("`PASS` - the listing already has the
/// feature", "`FAIL` - the feature is one to turn on").
///
/// Every recommendation carries [`SEVERITY_ADVISORY`]: `Severity` is "how much
/// the recommendation blocks the listing", and a feature is an addition to a
/// listing rather than something a listing has to offer, so no feature
/// recommendation of this catalog blocks one. The control's own result is the
/// other axis — whether the condition it checks HELD, which is the listing
/// offering every feature the catalog recommends.
pub fn listing_feature_recommendations_control(details: &Map<String, Value>) -> ControlAssessment {
    let mut absent: Vec<&'static str> = Vec::new();
    let recommendations: Vec<FeatureRecommendation> = LISTING_FEATURES
        .iter()
        .map(|feature| {
            let offered = declares_feature(details, feature.member);
            if !offered {
                absent.push(feature.member);
            }
            FeatureRecommendation {
                feature_id: feature.id.to_string(),
                action: if offered {
                    format!(
                        "No action is needed: the listing declares {}.",
                        feature.member
                    )
                } else {
                    format!("Declare {} in the listing to offer it.", feature.member)
                },
                rationale: feature.rationale.to_string(),
                severity: SEVERITY_ADVISORY.to_string(),
                status: if offered {
                    FEATURE_PASS.to_string()
                } else {
                    FEATURE_FAIL.to_string()
                },
            }
        })
        .collect();
    let summary = Some(ControlSummary::ListingRecommendations(
        ListingRecommendations::FeatureRecommendations(FeatureRecommendations { recommendations }),
    ));
    if absent.is_empty() {
        return ControlAssessment {
            control_summary: summary,
            ..control_passed(CONTROL_LISTING_FEATURE_RECOMMENDATIONS)
        };
    }
    let quoted = absent.join(", ");
    ControlAssessment {
        control_summary: summary,
        ..control_failed(
            CONTROL_LISTING_FEATURE_RECOMMENDATIONS,
            CONTROL_ERROR_MISSING_VALUE,
            format!("The assessed listing does not offer: {quoted}."),
            SCOPE_LISTING_FEATURES,
            Some(scope_text(&quoted)),
        )
    }
}
