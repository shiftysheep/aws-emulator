Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.marketplacecatalog#AWSMPSeymour
Issue-Commit: 160d70561d22c03fe7184e301c55db8074ecde60

# The listing tier is computed from the stored listing while attested controls are judged from the caller's input, so one assessment publishes a tier that contradicts its own control results

_Filed: 2026-12-25T20:04:42Z_
_Operation: StartAssessment | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `160d70561d22c03fe7184e301c55db8074ecde60`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

For the two listing frameworks (`ListingQuality`, `ListingRecommendations`) `StartAssessment` reports two things computed from the SAME per-field criteria: the `ControlAssessments` (one control per listing field) and the `FrameworkSummary` `Tier` (the share of fields that meet every criterion).

The control results honour `StartAssessmentRequest$Controls` — a control the request supplies input for is assessed over THAT input and reported `SELF_ATTESTED`. The tier is not: it is computed only over `submitted`, the listing members the stored entity holds. So for every control the request attests to, the tier counts that field by the entity's stored value while the published control result for the same field reports the attested verdict.

The consequence is a single `DescribeAssessment` / `ListAssessments` answer that disagrees with itself: e.g. six of eight listing-field controls report `PASS` (five AWS_VERIFIED, one SELF_ATTESTED) while `FrameworkSummary.ListingQualitySummary.Tier` is `BASIC`, the tier for five of eight — the very disagreement the helper's own documentation says cannot occur. Both the handler comment above the tier computation and `listing_tier`'s own doc state that the tier and those controls are computed from the same thing; the code under them is not.

## Evidence

The handler states the rule it then breaks — services/service-com-amazonaws-marketplacecatalog-awsmpseymour/src/ops/start_assessment.rs:409-415:

```
        // `ListingQualitySummary$Tier` / `ListingRecommendationsSummary$Tier`:
        // the quality tier of the listing, at the revision this run read it —
        // computed from the same listing members the controls are run over, and
        // reported by the two listing frameworks alone, since the summary
        // members of the security frameworks carry no tier.
        let listing = crate::state::LISTING_FRAMEWORKS.contains(&framework);
        let tier = listing.then(|| crate::state::listing_tier(&submitted).to_string());
```

but the controls are NOT all run over `submitted` — start_assessment.rs:417-425:

```
        let assessed: Vec<ControlAssessment> = controls
            .iter()
            .filter_map(|control| match provided.get(*control) {
                Some(input) => {
                    crate::state::assess_control(control, input).map(crate::state::self_attested)
                }
                None => crate::state::assess_control(control, &submitted),
            })
            .collect();
```

The helper's own doc makes the same claim explicitly — services/service-com-amazonaws-marketplacecatalog-awsmpseymour/src/state/listing_fields.rs:458-462:

```
/// ... What they are computed from is the listing the catalog holds —
/// the same criteria the quality framework's controls report
/// ([`listing_field_control`]), so the tier and those controls can never
/// disagree.
pub fn listing_tier(details: &Map<String, Value>) -> &'static str {
```

and both sides really do read the same per-field criterion function, so the only difference is WHICH map they read: `listing_tier` calls `field_content(field, details)` (listing_fields.rs:470-473) and the control path reaches `listing_field_control(field, details)` -> `field_content(field, details)` (listing_fields.rs:437-448) through `assess_control`'s fall-through arm (src/state/assessment_controls.rs:180-183).

The model member whose input is honoured for one half and ignored for the other: `StartAssessmentRequest$Controls` — "The controls to provide input for. Every control in the framework is included in the assessment, and a control that you don't specify gets no input." (smithy_query doc, StartAssessmentRequest$Controls).

Test coverage: the attested-control rule is pinned only for a SECURITY framework, which carries no tier — tests/all/started_assessments.rs:556-563 (`a_control_given_input_is_assessed_from_it_and_reported_self_attested`, every row starts `"AMISecurity"`, line 608). The listing-framework tier test never supplies `Controls` at all — tests/all/listing_frameworks.rs:383-391 (`A start against a listing framework runs that framework over the LISTING the entity holds and reports ... the tier the listing reached`). So no existing test pins the combination, and none would change if the tier were computed from the same per-control inputs the control results are.

## Steps to Reproduce

1. POST /StartChangeSet with Catalog=AWSMarketplace and one change ChangeType=CreateProduct, Entity.Type=AmiProduct@1.0, whose Details declare exactly five of the eight listing fields (ProductTitle, ShortDescription, LongDescription, SupportDescription, Highlights) so that every criterion of those five holds, and leave SearchKeywords, Categories and AdditionalResources absent.
2. Poll GET /DescribeChangeSet?catalog=AWSMarketplace&changeSetId=<id> until Status=SUCCEEDED, and read the created entity id from POST /ListChangeSets (ChangeSetSummaryList[].EntityIdList).
3. POST /StartAssessment with {"Catalog":"AWSMarketplace","FrameworkId":"ListingQuality","EntityId":"<entity>","Controls":[{"ControlId":"ListingSearchKeywordsContent","Input":{"SearchKeywords":["alpha","beta","gamma"]}}]}.
4. Poll POST /DescribeAssessment with {"Catalog":"AWSMarketplace","AssessmentIdentifier":"<assessment id>"} until AssessmentResult is present (the run has finished).
5. Observe ControlAssessments: six of the eight controls report PASS — the five AWS_VERIFIED fields plus ListingSearchKeywordsContent, reported PASS with VerificationSource=SELF_ATTESTED.
6. Observe FrameworkSummary.ListingQualitySummary.Tier: it is BASIC, the tier for five fields of eight, not the STRONG that six of eight reaches — the tier counted SearchKeywords as failing although the same answer publishes a PASS for it.
