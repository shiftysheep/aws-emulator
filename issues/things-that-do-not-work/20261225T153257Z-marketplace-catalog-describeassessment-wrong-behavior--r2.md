Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.marketplacecatalog#AWSMPSeymour
Issue-Commit: 8e91add3e4e0199cb71321652d800a8e949438dc

# An assessment still running publishes its FrameworkSummary tier although the crate withholds every other finding of an unfinished run

_Filed: 2026-12-25T15:32:57Z_
_Operation: DescribeAssessment | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `8e91add3e4e0199cb71321652d800a8e949438dc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`AssessmentRecord` gates what a report may carry on whether the run has finished: `reported_result` and `reported_controls` both answer nothing while `is_running(now)` holds, and the crate's own doc for `is_published` states that a run still in flight "has published no finding a reader can be answered with". `FrameworkSummary` is the one projection of the same record that is NOT gated — `DescribeAssessment` and `ListAssessments` both read it through `record.framework_summary()`, which takes no `now` at all.

For the two listing frameworks that member carries `Tier` (`ListingQualityTier`) and `EntityRevision`, which are findings the run produced: `StartAssessment` computes the tier from the very listing members the framework's controls are run over, and `crate::state::listing_tier`'s own doc says the tier and those controls "can never disagree". While the run is in flight they do disagree in the answer the service serves: `ControlAssessments` is an empty list and `AssessmentResult` is absent, while `FrameworkSummary.ListingQualitySummary.Tier` already reports the verdict those suppressed controls were graded from. A caller polling `DescribeAssessment` can therefore read the assessment's quality verdict out of a run the same response says has produced no result and no control result yet.

The same ungated read is reached through `AssessmentRecord::to_summary(now)`, which gates `assessment_result` on `now` and leaves `framework_summary` beside it ungated, so `ListAssessments` reports the tier of an in-flight run as well.

## Evidence

The rule the crate states — `services/service-com-amazonaws-marketplacecatalog-awsmpseymour/src/state.rs:2216-2225`:

    /// Whether this assessment has PUBLISHED what it found as of `now`.
    ///
    /// A run that has finished reports its overall result and its control
    /// results ([`Self::reported_result`], [`Self::reported_controls`]); one
    /// still running reports neither, so it has published no finding a reader
    /// can be answered with — which is what a projection selecting an
    /// entity's published assessments asks.
    pub fn is_published(&self, now: SystemTime) -> bool {
        !self.is_running(now)
    }

and `src/state/listing_fields.rs:459-462`:

    /// bottom tier. What they are computed from is the listing the catalog holds —
    /// the same criteria the quality framework's controls report
    /// ([`listing_field_control`]), so the tier and those controls can never
    /// disagree.

The code that breaks it — `src/ops/describe_assessment.rs:271-288` reports the summary with no clock beside the two members that do consult it:

            assessment_target_summary: Some(record.target_summary()),
            framework_summary: record.framework_summary(),
            // "The assessment runs asynchronously": an assessment still running
            // has reached neither of the two results `AssessmentResult`
            // publishes, so it reports none, and the control results it will
            // report are not in yet.
            assessment_result: record.reported_result(now),

(the page at `src/ops/describe_assessment.rs:264-269` is built from `record.reported_controls(now)`, which returns `Vec::new()` for an unfinished run — `src/state.rs:2237-2241`).

`framework_summary` takes no instant at all — `src/state.rs:2166-2175`:

    pub fn framework_summary(&self) -> Option<FrameworkSummary> {
        match self.framework.as_str() {
            FRAMEWORK_LISTING_QUALITY => Some(FrameworkSummary::ListingQualitySummary(
                ListingQualitySummary {
                    tier: self.tier.clone()?,
                    entity_revision: self.entity_revision.clone(),
                },

and the tier it hands back was computed at start time for a record the same call marks as still running — `src/ops/start_assessment.rs:414-416` and `:446`:

        let listing = crate::state::LISTING_FRAMEWORKS.contains(&framework);
        let tier = listing.then(|| crate::state::listing_tier(&submitted).to_string());
        let entity_revision = listing.then(|| entity.revision.to_string());
    ...
            runs_until: Some(now + crate::state::ASSESSMENT_RUN),

The same ungated read in the list projection — `src/state.rs:2246-2256`:

            framework_summary: self.framework_summary(),
            assessment_result: self.reported_result(now),

Test coverage: `tests/all/started_assessments.rs:466-491` pins only that a running assessment reports neither `AssessmentResult` nor any `ControlAssessments` ("a running assessment must report its target and framework and neither a result nor a control result"); it never looks at `FrameworkSummary`. `tests/all/listing_frameworks.rs:492-533` asserts the tier only on `finished_assessment(...)`, so nothing pins the in-flight answer either way.

## Steps to Reproduce

1. StartChangeSet with Intent=APPLY carrying a CreateProduct change for an `AmiProduct@1.0` entity, and poll DescribeChangeSet until it reports SUCCEEDED so the entity exists.
2. Call StartAssessment with Catalog=AWSMarketplace, FrameworkId=ListingQuality and EntityId set to the entity the change set created, and note the AssessmentId it answers.
3. Immediately (inside crate::state::ASSESSMENT_RUN, before the run is due) call DescribeAssessment with that AssessmentIdentifier.
4. Observe the answer: `AssessmentResult` is absent and `ControlAssessments` is `[]` — the run has published no finding — while `FrameworkSummary.ListingQualitySummary.Tier` already carries the quality tier (and `EntityRevision` the revision it was read at) that those withheld controls were graded from.
5. Call ListAssessments for the same entity before the run is due and observe the same `FrameworkSummary` tier in the `AssessmentSummary` beside an absent `AssessmentResult`.
