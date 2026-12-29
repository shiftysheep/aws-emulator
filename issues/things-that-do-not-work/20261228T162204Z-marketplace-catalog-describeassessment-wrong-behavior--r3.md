Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.marketplacecatalog#AWSMPSeymour
Issue-Commit: 7ccc5ecf37af1026bca47bd5a054b6a8d6c39027

# state.rs's record of where an AssessmentRecord comes from names only the change-set path, while StartAssessment writes one directly and three of the struct's own fields only ever come from there

_Filed: 2026-12-28T16:22:04Z_
_Operation: DescribeAssessment | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `7ccc5ecf37af1026bca47bd5a054b6a8d6c39027`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`state.rs` states, in two places, that the ONLY thing that creates an entry in `self.assessments` is a succeeded `Intent=APPLY` change set, and that "every value" of an `AssessmentRecord` is computed from what that change submitted. Both statements are contradicted by code in the same crate:

1. `StartAssessment` constructs an `AssessmentRecord` and stores it directly through `store_assessment` (`src/ops/start_assessment.rs:428-449`) — no change set is involved, and the record it writes is the one `DescribeAssessment` and `ListAssessments` then report.
2. Three fields of that very struct are only ever non-`None` on the StartAssessment path: `tier` and `entity_revision` (set at `start_assessment.rs:415-416`, hardcoded `None` on the change-set path at `state.rs:2989-2990`), and `runs_until`, whose own doc TEN lines below the claim explicitly contrasts "an assessment a caller started" with "an assessment a change set PRODUCED" (`state.rs:2141-2151`). So the struct's own field documentation already knows about a second creator that the struct's header census denies.
3. The two listing frameworks (`ListingQuality`, `ListingRecommendations`) can only ever be reached through `StartAssessment`: `apply_changes` resolves its framework through `delivery_option_framework` (`state.rs:2883`), which answers only the two SECURITY frameworks (`state.rs:1072-1078`). So half of `ASSESSMENT_FRAMEWORKS` is unreachable by the one creator the census names.

Two further symptoms of the same divergence sit in the same doc blocks: both of them, plus the `apply_changes` doc, link to `[`entity_framework`]` — an item this crate does not define at all. The helpers that answer that question are `delivery_option_framework` (`state.rs:1072`) and `entity_frameworks` (`state.rs:1093`). And the module header of the same file says "The two records below are the one copy of each that every handler of this crate reads and writes, plus the projections the model asks for (`ChangeSummary`, `ChangeSetSummaryListItem`, `EntitySummary`)" while the file declares a THIRD such record — `AssessmentRecord` (`state.rs:2102`), read and written by `StartAssessment`, `DescribeAssessment`, `ListAssessments`, `TagResource`, `UntagResource` and `ListTagsForResource` — with projections of its own (`AssessmentSummary`, `AssessmentTargetSummary`, `FrameworkSummary`, `ControlAssessment`) that the census does not name.

No response changes today; the defect is that this crate's own record of its state no longer describes the code beneath it, so a reader (or a later fixer) is told that an assessment can only exist as the by-product of a change set.

## Evidence

The claim, on the store field — `services/service-com-amazonaws-marketplacecatalog-awsmpseymour/src/state.rs:2438-2441`:
```
    /// Every assessment, keyed by its id. A succeeded `Intent=APPLY` change set
    /// that submits a delivery option of a product one of this catalog's
    /// frameworks covers is what creates one — see [`AssessmentRecord`].
    pub assessments: BTreeMap<String, AssessmentRecord>,
```

The same claim, on the record it points at — `src/state.rs:2088-2100`:
```
/// Security"), and what submits a product to such an evaluation is a change set:
/// a succeeded `Intent=APPLY` change set that adds or updates a delivery option
/// of a product one of this catalog's frameworks covers ([`entity_framework`])
/// is what creates a record here, one per delivery option it submitted, as
/// [`ComAmazonawsMarketplacecatalogAwsmpseymourState::apply_changes`] applies
/// that change.
///
/// Every value below is COMPUTED from what the change submitted: the controls
/// are the framework's own checks run over the delivery option's details
```

The code that contradicts it — `src/ops/start_assessment.rs:427-449`:
```
        let id = store.mint_assessment_id();
        let record = crate::state::AssessmentRecord {
            arn: crate::state::assessment_arn(&region, &id),
            id: id.clone(),
...
            // The target of this assessment is the ENTITY the request named; no
            // change set submitted it.
            entity_id: Some(input.entity_id.clone()),
            change_set_id: None,
...
        store.store_assessment(record);
```
(note the handler's own comment at `:436-437`: "no change set submitted it".)

The struct's own field doc that already knows about that second creator — `src/state.rs:2141-2151`:
```
    /// The instant the RUN this assessment is finishes, for an assessment that
    /// was started and is still running; `None` for one that is finished.
    ///
    /// `StartAssessment` "returns the ID of the assessment immediately" and the
    /// assessment itself "runs asynchronously", so an assessment a caller
    /// started is not finished when the call answers...
    /// [`ASSESSMENT_RUN`]. An assessment a change set PRODUCED is the recorded
    /// result of applying that change, so it is finished as soon as it exists.
```

The two fields the change-set path can never fill — `src/state.rs:2986-2990`:
```
            // A delivery form's own `FrameworkSummary` member reports no tier
            // and no entity revision: both belong to the frameworks that assess
            // the LISTING.
            tier: None,
            entity_revision: None,
```
against `src/ops/start_assessment.rs:414-416`:
```
        let listing = crate::state::LISTING_FRAMEWORKS.contains(&framework);
        let tier = listing.then(|| crate::state::listing_tier(&submitted).to_string());
        let entity_revision = listing.then(|| entity.revision.to_string());
```

The dead doc link, twice — `src/state.rs:2090` and `src/state.rs:2808-2811`:
```
    /// Applying a change is also where the catalog EVALUATES what the change
    /// submitted: a delivery option of a product one of its security frameworks
    /// covers ([`entity_framework`]) is assessed against that framework, which
```
while `grep -n 'entity_framework' src/` in this crate answers only `state.rs:1020`, `state.rs:1093` (`pub fn entity_frameworks`), `state.rs:2090` and `state.rs:2810` — there is no `entity_framework`.

The module-header census — `src/state.rs:9-12`:
```
//! `DescribeEntity` / `ListEntities` report those entities. The two records
//! below are the one copy of each that every handler of this crate reads and
//! writes, plus the projections the model asks for (`ChangeSummary`,
//! `ChangeSetSummaryListItem`, `EntitySummary`).
```
against the third record it declares — `src/state.rs:2101-2102`:
```
#[derive(Debug, Clone)]
pub struct AssessmentRecord {
```

Test coverage: `tests/all/started_assessments.rs` and `tests/all/assessment_production.rs` exercise both creators side by side (a caller-started assessment and one a change set produced), and `tests/all/assessments.rs`, `tests/all/in_flight_assessment_findings.rs` and `tests/all/listing_frameworks.rs` cover the StartAssessment-only fields (`tier`, `entity_revision`, `runs_until`) — so the behaviour the doc denies is pinned by the suite while the doc still denies it.

## Steps to Reproduce

1. Open `services/service-com-amazonaws-marketplacecatalog-awsmpseymour/src/state.rs` and read the doc on the `assessments` field (lines 2438-2440): "A succeeded `Intent=APPLY` change set that submits a delivery option ... is what creates one".
2. Read the doc on `AssessmentRecord` (lines 2088-2100): the same claim, plus "Every value below is COMPUTED from what the change submitted".
3. Open `src/ops/start_assessment.rs` and read lines 427-449: the handler builds an `AssessmentRecord` with `change_set_id: None` and stores it through `store_assessment` — a second creator the two docs above do not name.
4. Read `src/state.rs:2141-2151` (the `runs_until` doc) and `src/state.rs:2986-2990` beside `src/ops/start_assessment.rs:414-416`: three fields of the struct are filled only on that second path, and the field doc itself distinguishes the two creators.
5. Confirm the listing frameworks are unreachable from the named creator: `src/state.rs:2883` resolves through `delivery_option_framework`, which returns only `AMISecurity`/`ContainerSecurity` (`src/state.rs:1072-1078`).
6. Grep the crate for `entity_framework`: the only hits are the two doc links (`state.rs:2090`, `state.rs:2810`) and `entity_frameworks` (`state.rs:1093`) — the linked item does not exist.
7. Read `src/state.rs:9-12` beside `src/state.rs:2102`: the header says "The two records below" while the file declares three.
