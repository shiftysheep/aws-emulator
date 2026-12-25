Issue-Severity: HIGH
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.marketplacecatalog#AWSMPSeymour
Issue-Commit: 9e20975ecd78594b50decb07ed9178775731fe1c

# StartAssessment refuses the ListingQuality and ListingRecommendations frameworks the model declares

_Filed: 2026-12-22T14:12:12Z_
_Operation: StartAssessment | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `9e20975ecd78594b50decb07ed9178775731fe1c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The model's `FrameworkSummary` union declares FOUR frameworks a resource can be assessed under — `AMISecuritySummary`, `ContainerSecuritySummary`, `ListingQualitySummary` and `ListingRecommendationsSummary` — each member's doc naming its framework explicitly. The crate's `ASSESSMENT_FRAMEWORKS` claims in its own doc comment to be "named by the `FrameworkSummary` and `FrameworkFilters` union members the model declares", but lists only TWO of those four. As a result `StartAssessment` with `FrameworkId: "ListingQuality"` (or `"ListingRecommendations"`, or either at `@1.0`) is refused with the modelled `ValidationException` (422) quoting a published set of just `["AMISecurity", "ContainerSecurity"]`, so two of the four modelled frameworks can never be assessed against at all.

Consequences that follow from the same omission inside this crate:

* `AssessmentRecord::framework_summary()` (state.rs:2045-2059) can only ever build `AMISecuritySummary` / `ContainerSecuritySummary`, so `DescribeAssessment`'s and `ListAssessments`'s `FrameworkSummary` output never carries `ListingQualitySummary` / `ListingRecommendationsSummary` — including their `@required` `Tier` member (`NEEDS_IMPROVEMENT | BASIC | STRONG | EXCELLENT`) and `EntityRevision`.
* `framework_controls()` (state/assessment_controls.rs:138-144) defines controls for the two security frameworks only, and `NO_CONTROL_SUMMARY = None` (assessment_controls.rs:278) is justified by "every control here is a check over a submitted value that produces a verdict and nothing else" — a claim that holds only because the listing-recommendations framework, whose control the model says PRODUCES a `ControlSummary$ListingRecommendations`, is absent.
* `entity_framework()` (state.rs:999-1004) pairs a framework with `AmiProduct` / `ContainerProduct` only, so no entity type is covered by either listing framework.

## Evidence

Smithy model (via smithy_query query="shape" shape="FrameworkSummary"):

```
"FrameworkSummary": {"type": "union", "members": {
   "AMISecuritySummary": ... ,
   "ContainerSecuritySummary": ... ,
   "ListingQualitySummary": {"doc": "<p>The details of the resource assessed under the Listing Quality framework.</p>"},
   "ListingRecommendationsSummary": {"doc": "<p>The details of the resource assessed under the Listing Recommendations framework.</p>"}},
 "doc": "<p>The framework-specific details of the assessed resource. Exactly one member is set, corresponding to the framework that was assessed.</p>"}
```

`ListingQualitySummary` itself declares `Tier` as `required: true` ("The quality tier of the listing. Valid values are NEEDS_IMPROVEMENT, BASIC, STRONG, and EXCELLENT") plus `EntityRevision`.

Both sides of the repo inconsistency:

`services/service-com-amazonaws-marketplacecatalog-awsmpseymour/src/state.rs:969-976`
```rust
/// The frameworks this catalog assesses against, named by the `FrameworkSummary`
/// and `FrameworkFilters` union members the model declares (`AMISecuritySummary`
/// / `AMISecurityFilters` -> `AMISecurity`, `ContainerSecuritySummary` /
/// `ContainerSecurityFilters` -> `ContainerSecurity`); ...
pub const ASSESSMENT_FRAMEWORKS: &[&str] =
    &[FRAMEWORK_AMI_SECURITY, FRAMEWORK_CONTAINER_SECURITY];
```
— the comment says the set is read off `FrameworkSummary`'s members, yet it names only two of that union's four members.

`services/service-com-amazonaws-marketplacecatalog-awsmpseymour/src/ops/start_assessment.rs:201-207`
```rust
let Some(framework) = crate::state::evaluated_assessment_framework(&input.framework_id)
else {
    return Err(StartAssessmentErrorModeled::ValidationException(
        crate::state::invalid_framework_id(&input.framework_id),
    )
    .into());
};
```
with `invalid_framework_id` = `invalid_choice("framework", framework_id, ASSESSMENT_FRAMEWORKS)` (state.rs:3945-3947) and `assessment_framework` filtering against `ASSESSMENT_FRAMEWORKS` (state.rs:3887-3890).

The gap is admitted in the crate's own test:
`services/service-com-amazonaws-marketplacecatalog-awsmpseymour/tests/all/assessments.rs:1065-1071`
```rust
// The two framework summaries of the LISTING frameworks carry no
// delivery option: this catalog assesses neither, so no record
// reports one of them.
Some(FrameworkSummary::ListingQualitySummary(_)) => ("ListingQuality", None),
Some(FrameworkSummary::ListingRecommendationsSummary(_)) => {
    ("ListingRecommendations", None)
}
```

Test coverage: `tests/all/framework_id_validation.rs:322-368` pins the 422 refusal only for names that genuinely match no modelled framework (`AMISecurty`, `FooSecurity`, `amisecurity`, `AMISecurityFilters`, `AmiProduct`, `CIS`, …) — `ListingQuality` and `ListingRecommendations` appear in no refusal row, so no test pins the current behaviour for them. `tests/all/started_assessments.rs` and `tests/all/start_assessment_framework_version.rs` cover the two security frameworks only.

## Steps to Reproduce

1. Start the emulator and create an entity via StartChangeSet (POST /StartChangeSet with Catalog=AWSMarketplace and a CreateProduct change), then wait for the change set to reach SUCCEEDED.
2. POST /StartAssessment with {"Catalog":"AWSMarketplace","FrameworkId":"ListingQuality","EntityId":"<the created entity id>"}.
3. Observe HTTP 422 ValidationException whose message quotes the published frameworks as ["AMISecurity", "ContainerSecurity"], even though the model's FrameworkSummary union declares ListingQualitySummary as "The details of the resource assessed under the Listing Quality framework".
4. Repeat with "FrameworkId":"ListingRecommendations" and with "ListingQuality@1.0" — each is refused the same way.
5. Confirm no assessment can ever report FrameworkSummary::ListingQualitySummary / ListingRecommendationsSummary: AssessmentRecord::framework_summary (src/state.rs:2045-2059) matches only FRAMEWORK_AMI_SECURITY and FRAMEWORK_CONTAINER_SECURITY and returns None otherwise.
