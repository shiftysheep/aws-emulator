Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.marketplacecatalog#AWSMPSeymour
Issue-Commit: 9e20975ecd78594b50decb07ed9178775731fe1c

# ListAssessments refuses FrameworkId=ListingQuality/ListingRecommendations instead of serving the empty page its own rule promises

_Filed: 2026-12-22T14:12:12Z_
_Operation: ListAssessments | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `9e20975ecd78594b50decb07ed9178775731fe1c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`ListAssessments` judges `FrameworkId` against `crate::state::ASSESSMENT_FRAMEWORKS`, which holds only `AMISecurity` and `ContainerSecurity`. The handler's own comment states the rule it means to apply: a value naming one of the frameworks the model's `FrameworkSummary` / `FrameworkFilters` members name "narrows the page — an empty one while no assessment of that framework is held — while a value naming no framework at all names nothing an assessment can have been performed against and is refused".

`ListingQuality` and `ListingRecommendations` ARE frameworks the model's `FrameworkSummary` union names (`ListingQualitySummary`, `ListingRecommendationsSummary`), so by the handler's own stated rule they must narrow the page (to an empty one while no such assessment is held). Instead `POST /ListAssessments` with `FrameworkId: "ListingQuality"` answers HTTP 422 `ValidationException` quoting `["AMISecurity", "ContainerSecurity"]` as the published set — the treatment the comment reserves for "a value naming no framework at all". A paginating client that scopes a listing to one of those two modelled frameworks gets a hard client error rather than an empty `AssessmentSummaryList`.

## Evidence

Smithy model (smithy_query query="shape" shape="FrameworkSummary") declares four framework members, two of which the crate never admits:

```
"ListingQualitySummary": {"doc": "<p>The details of the resource assessed under the Listing Quality framework.</p>"},
"ListingRecommendationsSummary": {"doc": "<p>The details of the resource assessed under the Listing Recommendations framework.</p>"}
```

The handler's own rule, `services/service-com-amazonaws-marketplacecatalog-awsmpseymour/src/ops/list_assessments.rs:182-198`:
```rust
// "The unique identifier of a framework. When specified, only assessments
// performed against this framework are returned" — the frameworks this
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

The set that rule reads, `services/service-com-amazonaws-marketplacecatalog-awsmpseymour/src/state.rs:969-976`:
```rust
/// The frameworks this catalog assesses against, named by the `FrameworkSummary`
/// and `FrameworkFilters` union members the model declares ...
pub const ASSESSMENT_FRAMEWORKS: &[&str] =
    &[FRAMEWORK_AMI_SECURITY, FRAMEWORK_CONTAINER_SECURITY];
```

So `is_assessment_framework_id("ListingQuality")` is false (state.rs:3881-3891, 3909-3911) and the call is refused, contradicting the comment two lines above the refusal.

Test coverage: `tests/all/framework_id_validation.rs:313-368` asserts the 422 only for values that match no modelled framework at all (`AMISecurty`, `FooSecurity`, `AMISecurityFilters`, `AmiProduct`, `CIS`, casings and malformed version suffixes); neither `ListingQuality` nor `ListingRecommendations` appears in any row, and `tests/all/framework_filters_scope.rs` exercises only the two `FrameworkFilters` members the model declares.

## Steps to Reproduce

1. Start the emulator.
2. POST /ListAssessments with {"Catalog":"AWSMarketplace","MaxResults":100,"FrameworkId":"ListingQuality"}.
3. Observe HTTP 422 ValidationException naming the published frameworks as ["AMISecurity", "ContainerSecurity"].
4. Expected per the handler's own comment (src/ops/list_assessments.rs:182-190): because FrameworkSummary$ListingQualitySummary names the Listing Quality framework, the request should narrow the page and answer 200 with an empty AssessmentSummaryList.
5. Repeat with "FrameworkId":"ListingRecommendations" — same 422.
