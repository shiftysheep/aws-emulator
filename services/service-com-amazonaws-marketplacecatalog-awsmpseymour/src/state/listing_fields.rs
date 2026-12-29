// SPDX-License-Identifier: CC0-1.0

//! The fields of a listing this catalog assesses, the criteria each one is
//! judged by, the control that reports them, and the quality tier a listing
//! reaches.
//!
//! The two listing frameworks ([`FRAMEWORK_LISTING_QUALITY`],
//! [`FRAMEWORK_LISTING_RECOMMENDATIONS`]) assess the LISTING rather than a
//! delivery form: what they read is what the entity's own details declare about
//! the product, which is what the model's own content-recommendation shapes
//! enumerate field by field.

use super::*;

/// How a listing field carries its value — which is also which
/// `ContentAlternatives` member proposes values for it, since that union's
/// members name the fields they belong to: `Text` is "the proposed values for a
/// text field, such as `ProductTitle` or `LongDescription`", `TextList` "the
/// proposed values for `Highlights`, `SearchKeywords`, or `Categories`", and
/// `AdditionalResources` "the proposed values for `AdditionalResources`"
/// (`smithy_query(query="shape", shape="ContentAlternatives")`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ListingFieldKind {
    /// One text value.
    Text,
    /// A list of text values.
    TextList,
    /// A list of resources, each linking to where the resource is.
    Resources,
}

/// The fewest characters a text field of a listing has to carry to say
/// something about the product.
///
/// Neither the model nor the service's documentation publishes a length for a
/// listing field — `FieldText` bounds the proposed value of one at 5000
/// characters and states no minimum — so this is the emulator's OWN criterion
/// rather than a claim about AWS's, and it is reported as a criterion
/// (`ListingFinding`) with the severity the model keeps for advice
/// ([`SEVERITY_ADVISORY`]) rather than as a requirement of the listing.
pub const LISTING_TEXT_MINIMUM: usize = 20;

/// The fewest entries a list field of a listing has to name, on the same
/// footing as [`LISTING_TEXT_MINIMUM`]: a buyer reading one entry learns less
/// about the product than the listing has to tell.
pub const LISTING_ENTRIES_MINIMUM: usize = 3;

/// The member of one `AdditionalResources` entry that says where the resource
/// is: `AdditionalResource$Url`, "the HTTPS URL of the source"
/// (`smithy_query(query="shape", shape="AdditionalResource")`).
pub const ADDITIONAL_RESOURCE_URL_MEMBER: &str = "Url";

/// A control of [`FRAMEWORK_LISTING_QUALITY`], named for the listing field it
/// reads.
///
/// `ControlAssessment$ControlId` is a `ResourceId` the model constrains in
/// syntax only (`^[\w\-]+$`) and whose values this service publishes nowhere, so
/// these ids are the emulator's OWN — one control per field the model's own
/// `ProductContentRecommendations` names, which is the one place this service
/// enumerates the fields a listing is made of. Each control is a check the
/// emulator can actually RUN over what the listing declares, and reports `PASS`
/// only when every criterion of its field HELD.
pub const CONTROL_LISTING_PRODUCT_TITLE: &str = "ListingProductTitleContent";

/// A control of [`FRAMEWORK_LISTING_QUALITY`] — see
/// [`CONTROL_LISTING_PRODUCT_TITLE`].
pub const CONTROL_LISTING_SHORT_DESCRIPTION: &str = "ListingShortDescriptionContent";

/// A control of [`FRAMEWORK_LISTING_QUALITY`] — see
/// [`CONTROL_LISTING_PRODUCT_TITLE`].
pub const CONTROL_LISTING_LONG_DESCRIPTION: &str = "ListingLongDescriptionContent";

/// A control of [`FRAMEWORK_LISTING_QUALITY`] — see
/// [`CONTROL_LISTING_PRODUCT_TITLE`].
pub const CONTROL_LISTING_SUPPORT_DESCRIPTION: &str = "ListingSupportDescriptionContent";

/// A control of [`FRAMEWORK_LISTING_QUALITY`] — see
/// [`CONTROL_LISTING_PRODUCT_TITLE`].
pub const CONTROL_LISTING_HIGHLIGHTS: &str = "ListingHighlightsContent";

/// A control of [`FRAMEWORK_LISTING_QUALITY`] — see
/// [`CONTROL_LISTING_PRODUCT_TITLE`].
pub const CONTROL_LISTING_SEARCH_KEYWORDS: &str = "ListingSearchKeywordsContent";

/// A control of [`FRAMEWORK_LISTING_QUALITY`] — see
/// [`CONTROL_LISTING_PRODUCT_TITLE`].
pub const CONTROL_LISTING_CATEGORIES: &str = "ListingCategoriesContent";

/// A control of [`FRAMEWORK_LISTING_QUALITY`] — see
/// [`CONTROL_LISTING_PRODUCT_TITLE`].
pub const CONTROL_LISTING_ADDITIONAL_RESOURCES: &str = "ListingAdditionalResourcesContent";

/// The controls of [`FRAMEWORK_LISTING_QUALITY`], in the order an assessment
/// reports them: one per field of [`LISTING_FIELDS`].
pub const LISTING_QUALITY_CONTROLS: &[&str] = &[
    CONTROL_LISTING_PRODUCT_TITLE,
    CONTROL_LISTING_SHORT_DESCRIPTION,
    CONTROL_LISTING_LONG_DESCRIPTION,
    CONTROL_LISTING_SUPPORT_DESCRIPTION,
    CONTROL_LISTING_HIGHLIGHTS,
    CONTROL_LISTING_SEARCH_KEYWORDS,
    CONTROL_LISTING_CATEGORIES,
    CONTROL_LISTING_ADDITIONAL_RESOURCES,
];

/// A `ListingQualityTier` value: `ListingQualitySummary$Tier` is "the quality
/// tier of the listing. Valid values are `NEEDS_IMPROVEMENT`, `BASIC`, `STRONG`,
/// and `EXCELLENT`" (`LISTING_QUALITY_TIER_VALUES`).
pub const TIER_NEEDS_IMPROVEMENT: &str = "NEEDS_IMPROVEMENT";

/// A `ListingQualityTier` value — see [`TIER_NEEDS_IMPROVEMENT`].
pub const TIER_BASIC: &str = "BASIC";

/// A `ListingQualityTier` value — see [`TIER_NEEDS_IMPROVEMENT`].
pub const TIER_STRONG: &str = "STRONG";

/// A `ListingQualityTier` value — see [`TIER_NEEDS_IMPROVEMENT`].
pub const TIER_EXCELLENT: &str = "EXCELLENT";

/// A `RecommendationSeverity`: "how much the criterion blocks the listing …
/// valid values are `BLOCKING` and `ADVISORY`" — the severity of a criterion a
/// listing cannot be read without meeting.
pub const SEVERITY_BLOCKING: &str = "BLOCKING";

/// The other `RecommendationSeverity`: the severity of a criterion that makes a
/// listing say more without being one it has to meet.
pub const SEVERITY_ADVISORY: &str = "ADVISORY";

/// A `ListingFindingStatus`: "`PASS` - the criterion is met and no action is
/// needed".
pub const FINDING_PASS: &str = "PASS";

/// The other `ListingFindingStatus`: "`FAIL` - the criterion isn't met or wasn't
/// scored".
pub const FINDING_FAIL: &str = "FAIL";

/// One field of a listing, as the two listing frameworks read it.
#[derive(Debug, Clone, Copy)]
pub struct ListingField {
    /// The details member the listing carries the field in. The product title
    /// is the member the catalog already reads an entity's name from
    /// ([`PRODUCT_TITLE_DETAIL_MEMBER`]); the rest are the members the model's
    /// `ProductContentRecommendations` names, one per listing field.
    pub member: &'static str,
    /// The control of [`FRAMEWORK_LISTING_QUALITY`] that reports this field.
    pub control: &'static str,
    /// The `ErrorScope$Name` a fault about this field names: "the name of the
    /// resource field the error applies to (for example, `AMI_ID`, `FILE_PATH`,
    /// or `PACKAGE_NAME`)" — the member's name in the form that doc spells.
    pub scope: &'static str,
    /// How the field carries its value.
    pub kind: ListingFieldKind,
}

/// The fields a listing of this catalog is made of, in the order the model's
/// `ProductContentRecommendations` declares its members
/// (`smithy_query(query="shape", shape="ProductContentRecommendations")`):
/// `ProductTitle`, `ShortDescription`, `LongDescription`, `SupportDescription`,
/// `Highlights`, `SearchKeywords`, `Categories`, `AdditionalResources` — "one
/// member for each listing field".
///
/// That shape is where this service enumerates the fields of a listing, so it
/// is what the listing frameworks read: the quality framework reports one
/// control per field ([`LISTING_QUALITY_CONTROLS`]) and the recommendations
/// framework fills the member of the same name for a field that needs one.
pub const LISTING_FIELDS: &[ListingField] = &[
    ListingField {
        member: PRODUCT_TITLE_DETAIL_MEMBER,
        control: CONTROL_LISTING_PRODUCT_TITLE,
        scope: "PRODUCT_TITLE",
        kind: ListingFieldKind::Text,
    },
    ListingField {
        member: "ShortDescription",
        control: CONTROL_LISTING_SHORT_DESCRIPTION,
        scope: "SHORT_DESCRIPTION",
        kind: ListingFieldKind::Text,
    },
    ListingField {
        member: "LongDescription",
        control: CONTROL_LISTING_LONG_DESCRIPTION,
        scope: "LONG_DESCRIPTION",
        kind: ListingFieldKind::Text,
    },
    ListingField {
        member: "SupportDescription",
        control: CONTROL_LISTING_SUPPORT_DESCRIPTION,
        scope: "SUPPORT_DESCRIPTION",
        kind: ListingFieldKind::Text,
    },
    ListingField {
        member: "Highlights",
        control: CONTROL_LISTING_HIGHLIGHTS,
        scope: "HIGHLIGHTS",
        kind: ListingFieldKind::TextList,
    },
    ListingField {
        member: "SearchKeywords",
        control: CONTROL_LISTING_SEARCH_KEYWORDS,
        scope: "SEARCH_KEYWORDS",
        kind: ListingFieldKind::TextList,
    },
    ListingField {
        member: "Categories",
        control: CONTROL_LISTING_CATEGORIES,
        scope: "CATEGORIES",
        kind: ListingFieldKind::TextList,
    },
    ListingField {
        member: "AdditionalResources",
        control: CONTROL_LISTING_ADDITIONAL_RESOURCES,
        scope: "ADDITIONAL_RESOURCES",
        kind: ListingFieldKind::Resources,
    },
];

/// The listing field the control `control` reports, and `None` for a control of
/// another framework.
pub fn listing_field(control: &str) -> Option<&'static ListingField> {
    LISTING_FIELDS.iter().find(|field| field.control == control)
}

impl ListingField {
    /// What the criterion beyond declaring the field asks for, in the sentence
    /// `ListingFinding$Description` carries ("what the criterion asks for. The
    /// text is the same for every listing").
    pub fn detail_criterion(&self) -> String {
        let member = self.member;
        match self.kind {
            ListingFieldKind::Text => {
                format!("{member} is at least {LISTING_TEXT_MINIMUM} characters long.")
            }
            ListingFieldKind::TextList => {
                format!("{member} names at least {LISTING_ENTRIES_MINIMUM} entries.")
            }
            ListingFieldKind::Resources => {
                format!("Every entry of {member} links to the resource it names.")
            }
        }
    }

    /// What to do to meet that criterion, in the sentence
    /// `ListingFinding$Action` carries ("what you should do to meet the
    /// criterion").
    pub fn detail_action(&self) -> String {
        let member = self.member;
        match self.kind {
            ListingFieldKind::Text => {
                format!("Expand {member} to at least {LISTING_TEXT_MINIMUM} characters.")
            }
            ListingFieldKind::TextList => {
                format!("Name at least {LISTING_ENTRIES_MINIMUM} entries in {member}.")
            }
            ListingFieldKind::Resources => format!(
                "Give every entry of {member} a {ADDITIONAL_RESOURCE_URL_MEMBER}."
            ),
        }
    }

    /// The criterion the listing has to meet before the field says anything at
    /// all, which is the one a listing is not read without meeting.
    pub fn declared_criterion(&self) -> String {
        format!("The listing declares {}.", self.member)
    }

    /// What to do to meet that criterion.
    pub fn declared_action(&self) -> String {
        format!("Declare {} in the listing.", self.member)
    }

    /// The `ContentAlternatives` member that proposes values for this field,
    /// carrying the EMPTY list the model states for a recommendation the
    /// service could propose no value for ("the list in that member is empty if
    /// the status of the recommendation is `INSUFFICIENT_CONTEXT`").
    pub fn no_alternatives(&self) -> ContentAlternatives {
        match self.kind {
            ListingFieldKind::Text => ContentAlternatives::Text(Vec::new()),
            ListingFieldKind::TextList => ContentAlternatives::TextList(Vec::new()),
            ListingFieldKind::Resources => ContentAlternatives::AdditionalResources(Vec::new()),
        }
    }
}

/// What a listing declares for one field, as its criteria read it.
#[derive(Debug, Clone)]
pub struct FieldContent {
    /// Whether the listing carries the member at all.
    pub present: bool,
    /// Whether what it carries is a value of the field's own kind that says
    /// something — the criterion a listing is not read without meeting.
    pub declared: bool,
    /// Whether what it declares also meets the criterion beyond declaring it.
    pub detailed: bool,
    /// The declared value, as an `ErrorScope$Value` quotes it.
    pub quoted: Option<String>,
}

impl FieldContent {
    /// Whether every criterion of the field holds — what the field's control
    /// reports `PASS` for, and what the tier counts.
    pub fn meets_every_criterion(&self) -> bool {
        self.declared && self.detailed
    }
}

/// What the listing `details` declares for `field`.
pub fn field_content(field: &ListingField, details: &Map<String, Value>) -> FieldContent {
    let Some(value) = details.get(field.member) else {
        return FieldContent {
            present: false,
            declared: false,
            detailed: false,
            quoted: None,
        };
    };
    let (declared, detailed) = match field.kind {
        ListingFieldKind::Text => {
            let text = value.as_str().unwrap_or_default().trim();
            (
                !text.is_empty(),
                text.chars().count() >= LISTING_TEXT_MINIMUM,
            )
        }
        ListingFieldKind::TextList => {
            let entries = listed_text(value);
            (
                !entries.is_empty(),
                entries.len() >= LISTING_ENTRIES_MINIMUM,
            )
        }
        ListingFieldKind::Resources => {
            let entries = value.as_array().map(Vec::as_slice).unwrap_or_default();
            let linked = entries.iter().all(|entry| {
                entry
                    .get(ADDITIONAL_RESOURCE_URL_MEMBER)
                    .and_then(Value::as_str)
                    .is_some_and(|url| !url.trim().is_empty())
            });
            (!entries.is_empty(), !entries.is_empty() && linked)
        }
    };
    FieldContent {
        present: true,
        declared,
        // A field that declares nothing meets no criterion beyond it either:
        // there is no value to have said enough.
        detailed: declared && detailed,
        quoted: Some(scope_value(value)),
    }
}

/// The non-blank text entries a submitted list field names.
pub fn listed_text(value: &Value) -> Vec<&str> {
    value
        .as_array()
        .map(|entries| {
            entries
                .iter()
                .filter_map(Value::as_str)
                .filter(|entry| !entry.trim().is_empty())
                .collect()
        })
        .unwrap_or_default()
}

/// The checklist of criteria for `field`, in ranked order, each row saying
/// whether the listing meets it: `ContentRecommendation$Findings` is "the
/// checklist of criteria for the field, in ranked order. It includes the
/// criteria that the field passes and the criteria that it fails".
pub fn field_findings(field: &ListingField, content: &FieldContent) -> Vec<ListingFinding> {
    vec![
        ListingFinding {
            action: field.declared_action(),
            description: field.declared_criterion(),
            severity: SEVERITY_BLOCKING.to_string(),
            status: finding_status(content.declared),
        },
        ListingFinding {
            action: field.detail_action(),
            description: field.detail_criterion(),
            severity: SEVERITY_ADVISORY.to_string(),
            status: finding_status(content.detailed),
        },
    ]
}

/// The `ListingFindingStatus` of a criterion that did or did not hold.
pub fn finding_status(holds: bool) -> String {
    if holds {
        FINDING_PASS.to_string()
    } else {
        FINDING_FAIL.to_string()
    }
}

/// The fault a listing field that misses a criterion is reported with: the
/// `ControlError$Code` that says how it misses it, the sentence, and the value
/// the criterion was read over.
///
/// `None` when every criterion of the field holds, which is what a control
/// reporting `PASS` and a recommendation member left absent both read.
pub fn field_defect(
    field: &ListingField,
    content: &FieldContent,
) -> Option<(&'static str, String, Option<String>)> {
    let member = field.member;
    if !content.present {
        return Some((
            CONTROL_ERROR_MISSING_VALUE,
            format!("The assessed listing does not declare {member}."),
            None,
        ));
    }
    if !content.declared {
        return Some((
            CONTROL_ERROR_INVALID_VALUE,
            format!("{member} of the assessed listing names no value."),
            content.quoted.clone(),
        ));
    }
    if !content.detailed {
        return Some((
            CONTROL_ERROR_INVALID_VALUE,
            format!(
                "{member} of the assessed listing does not meet a criterion: {}",
                field.detail_criterion()
            ),
            content.quoted.clone(),
        ));
    }
    None
}

/// What running the quality control of `field` over the members `details`
/// found: `PASS` when every criterion of the field held, and otherwise the one
/// error saying which criterion it missed and over what value.
pub fn listing_field_control(
    field: &ListingField,
    details: &Map<String, Value>,
) -> ControlAssessment {
    let content = field_content(field, details);
    match field_defect(field, &content) {
        None => control_passed(field.control),
        Some((code, message, value)) => {
            control_failed(field.control, code, message, field.scope, value)
        }
    }
}

/// The control of `framework` that reads the listing field `field` — the one
/// whose `Controls` input a request attests that field's content with.
///
/// The quality framework reports one control per field, so the control reading
/// a field is the field's own ([`listing_field_control`]); the recommendations
/// framework reads every field inside its content control
/// ([`listing_content_recommendations_control`]), so that one control carries
/// the input for all of them. A framework that assesses a delivery form reads
/// no listing field at all.
pub fn listing_field_input_control(
    framework: &str,
    field: &ListingField,
) -> Option<&'static str> {
    match framework {
        FRAMEWORK_LISTING_QUALITY => Some(field.control),
        FRAMEWORK_LISTING_RECOMMENDATIONS => Some(CONTROL_LISTING_CONTENT_RECOMMENDATIONS),
        _ => None,
    }
}

/// The listing the controls of `framework` were run over, field by field: the
/// input the request supplied for the control that reads a field
/// ([`listing_field_input_control`]) where it supplied one, and the listing the
/// catalog holds (`held`) for every other field.
///
/// "Every control in the framework is included in the assessment, and a control
/// that you don't specify gets no input" (`StartAssessmentRequest$Controls`), so
/// a control the request supplied input for is assessed over THAT input — and
/// the tier is the share of the same fields, judged by the same criteria, that
/// meet every one of them ([`listing_tier`]). Both therefore read this one
/// listing: a field whose control the caller attested to counts by the attested
/// input — including counting as undeclared when that input carries nothing for
/// it, which is what its own control then reports — and every other field counts
/// by what the catalog holds.
pub fn assessed_listing(
    framework: &str,
    held: &Map<String, Value>,
    attested: &BTreeMap<String, Map<String, Value>>,
) -> Map<String, Value> {
    let mut listing = held.clone();
    for field in LISTING_FIELDS {
        let Some(input) = listing_field_input_control(framework, field)
            .and_then(|control| attested.get(control))
        else {
            continue;
        };
        match input.get(field.member) {
            Some(value) => listing.insert(field.member.to_string(), value.clone()),
            None => listing.remove(field.member),
        };
    }
    listing
}

/// The tier the listing `details` reaches: the share of its fields
/// ([`LISTING_FIELDS`]) that meet every criterion, cut into the four tiers
/// `ListingQualityTier` publishes.
///
/// `ListingQualitySummary$Tier` is "the quality tier of the listing" and
/// neither the model nor the service's documentation publishes how the tiers
/// are reached, so the cuts are the emulator's OWN: a listing every field of
/// which meets every criterion is at the top tier, one meeting three quarters
/// of them at the next, one meeting half at the next, and one below that at the
/// bottom tier. What they are computed from is the listing the RUN assessed
/// ([`assessed_listing`]) — the same members, read by the same criteria, the
/// quality framework's controls report ([`listing_field_control`]), so the tier
/// and those controls can never disagree.
///
/// Both listing frameworks report a tier (`ListingRecommendationsSummary$Tier`
/// is the same member over the same `ListingQualityTier`), and both read it
/// from here: the tier is a property of the LISTING, not of the framework that
/// looked at it.
pub fn listing_tier(details: &Map<String, Value>) -> &'static str {
    let total = LISTING_FIELDS.len();
    let met = LISTING_FIELDS
        .iter()
        .filter(|field| field_content(field, details).meets_every_criterion())
        .count();
    if met >= total {
        TIER_EXCELLENT
    } else if met * 4 >= total * 3 {
        TIER_STRONG
    } else if met * 2 >= total {
        TIER_BASIC
    } else {
        TIER_NEEDS_IMPROVEMENT
    }
}
