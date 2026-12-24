Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.marketplacecatalog#AWSMPSeymour
Issue-Commit: e9674c2427e4a92b38d9b0f798edb8fc88d9a860

# ListAssessments refuses FrameworkId=ListingQuality / ListingRecommendations, two frameworks the model names

_Filed: 2026-12-17T23:44:42Z_
_Operation: ListAssessments | Class: validation_

> _Note: this issue was identified against the code base at commit `e9674c2427e4a92b38d9b0f798edb8fc88d9a860`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`ListAssessments` narrows its page by `FrameworkId`, and the handler judges that member against `crate::state::ASSESSMENT_FRAMEWORKS`, which holds exactly two entries (`AMISecurity`, `ContainerSecurity`). The model, however, names FOUR frameworks an assessment can have been performed against: the `FrameworkSummary` union declares `AMISecuritySummary`, `ContainerSecuritySummary`, `ListingQualitySummary` and `ListingRecommendationsSummary`, and each member's own doc names its framework. So a request narrowing the list to the Listing Quality or Listing Recommendations framework is answered with the modelled `ValidationException` (422) saying it names no framework, where by the handler's own stated rule it should narrow the page — to an empty one, because this catalog holds no assessment of that framework.

This contradicts the crate twice over:

1. The constant's own doc says the set is "named by the `FrameworkSummary` and `FrameworkFilters` union members the model declares" — `FrameworkSummary` declares four, the constant holds two.
2. The sibling narrowing member of the same kind, `ListEntities$EntityType`, takes the UNION of the two places the model names entity types and serves an empty page for a type the catalog holds nothing of (`ENTITY_TYPES` holds `Seller`, `Solution`, `Audience`, … none of which any change type of this crate creates). `framework_id_validation.rs` itself calls `EntityType` the sibling "judged the same way". `FrameworkId` instead takes the INTERSECTION of `FrameworkSummary` and `FrameworkFilters`, refusing the two frameworks only `FrameworkSummary` names.
3. `evaluated_assessment_framework`'s doc already states the principle for the version half of the same member: "a selection by a version this catalog did not evaluate selects nothing rather than being refused". Selecting by a framework this catalog has evaluated nothing against is refused instead.

The same set is reached through `invalid_framework_id` from `StartAssessment` as well, so a caller is told `ListingQuality` is not a framework there too; the defect filed here is the narrowing member, where an empty page is the documented answer.

## Evidence

Smithy model (`smithy_query(query="shape", shape="FrameworkSummary")`) — the union doc: "The framework-specific details of the assessed resource. Exactly one member is set, corresponding to the framework that was assessed." and its members:
  "ListingQualitySummary": "<p>The details of the resource assessed under the Listing Quality framework.</p>"
  "ListingRecommendationsSummary": "<p>The details of the resource assessed under the Listing Recommendations framework.</p>"

services/service-com-amazonaws-marketplacecatalog-awsmpseymour/src/state.rs:914-921
```
/// The frameworks this catalog assesses against, named by the `FrameworkSummary`
/// and `FrameworkFilters` union members the model declares (`AMISecuritySummary`
/// / `AMISecurityFilters` -> `AMISecurity`, `ContainerSecuritySummary` /
/// `ContainerSecurityFilters` -> `ContainerSecurity`); ...
pub const ASSESSMENT_FRAMEWORKS: &[&str] =
    &[FRAMEWORK_AMI_SECURITY, FRAMEWORK_CONTAINER_SECURITY];
```

services/service-com-amazonaws-marketplacecatalog-awsmpseymour/src/ops/list_assessments.rs:182-198
```
// ... the frameworks this
// catalog assesses against are the ones the model's `FrameworkSummary` /
// `FrameworkFilters` members name (`crate::state::ASSESSMENT_FRAMEWORKS`),
// so a value naming one of them narrows the page — an empty one while no
// assessment of that framework is held — while a value naming no framework
// at all names nothing an assessment can have been performed against and is
// refused before anything is selected ...
if let Some(framework_id) = input.framework_id.as_deref() {
    if !crate::state::is_assessment_framework_id(framework_id) {
        return Err(ListAssessmentsErrorModeled::ValidationException(
            crate::state::invalid_framework_id(framework_id),
        )
        .into());
    }
}
```

The sibling rule it diverges from — state.rs:599-621:
```
/// A type the model names either way is one this catalog serves, so listing it
/// answers a page (empty while the catalog holds nothing of it) and a change set
/// may create one. ...
pub const ENTITY_TYPES: &[&str] = &[ "AmiProduct", "Audience", "BrandingSettings", ... "Seller", "Solution", "SubsidiaryAuthorization" ];
```
and state.rs:3853-3856:
```
/// A value naming a framework at ANY version still names a framework of this
/// catalog ([`assessment_framework`]), which is what SELECTING by framework
/// reads: a selection by a version this catalog did not evaluate selects
/// nothing rather than being refused.
```

Test coverage: `tests/all/framework_id_validation.rs:313-352` pins the refusal only for values that name no framework of the MODEL either ("AMISecurty", "FooSecurity", "amisecurity", "AMISecurityFilters", "AmiProduct", …) — no row names `ListingQuality` or `ListingRecommendations`, so nothing in the crate pins or justifies refusing them. `tests/all/documented_entity_types.rs` pins the sibling union rule for `EntityType`.

## Steps to Reproduce

1. Start the emulator and POST /ListAssessments with body {"Catalog": "AWSMarketplace", "FrameworkId": "ListingQuality"}.
2. Observe 422 ValidationException naming the published set ["AMISecurity", "ContainerSecurity"]; expected 200 with an empty AssessmentSummaryList, since `FrameworkSummary$ListingQualitySummary` declares Listing Quality as a framework an assessment is performed under and this catalog simply holds no assessment of it.
3. Repeat with {"Catalog": "AWSMarketplace", "FrameworkId": "ListingRecommendations"} — same 422.
4. Contrast the sibling narrowing member: POST /ListEntities with {"Catalog": "AWSMarketplace", "EntityType": "Seller"} answers 200 with an empty EntitySummaryList even though no change type of this crate ever creates a Seller entity.
