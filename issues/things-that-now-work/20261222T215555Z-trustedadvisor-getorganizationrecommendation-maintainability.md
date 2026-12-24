Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.trustedadvisor#TrustedAdvisor
Issue-Commit: bcd3bf8473ce2ed8d7ecb2368b0c46f36fbeb9c1

# The "identifier names nothing in the store" 404 refusal is built in seven handlers, although the crate already names one home for a refusal worded from the resource noun

_Filed: 2026-12-22T21:55:55Z_
_Operation: GetOrganizationRecommendation | Class: maintainability_

> _Note: this issue was identified against the code base at commit `bcd3bf8473ce2ed8d7ecb2368b0c46f36fbeb9c1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Seven handlers of this crate each decide and WORD the same refusal inline: an identifier that resolves to no stored entry is a `ResourceNotFoundException` whose message is "no <noun> with the identifier <arn>". The sentence differs between the copies only in the noun — "recommendation" (3 copies) versus "organization recommendation" (4 copies) — and that is exactly the noun the crate ALREADY declares once per stored entry type, as `LifecycleWritable::RESOURCE_NOUN`, so that the other refusal of this crate (`lifecycle_update_conflict`'s 409) can be worded from the entry rather than once per handler.

So one rule has one home at the 409 and seven copies at the 404, and the copies can drift: a change to how this service names a missing resource (the noun, the sentence, or the decision to refuse at all for an entry type) must be made in seven places, and two handlers resolving the SAME identifier — `GetOrganizationRecommendation` and `UpdateOrganizationRecommendationLifecycle`, or `GetRecommendation` and `ListRecommendationResources` — could then answer differently for one absent entry while every current test still passes.

The fix is confined to this crate and changes no response byte: give the refusal one builder beside `lifecycle_update_conflict` in `crate::state` (it can take the identifier and read the noun from the same `RESOURCE_NOUN` the 409 reads, or take the noun directly for the two read-only entry types), and have the seven handlers construct their `ResourceNotFoundException` through it. The sentences stay character-for-character what they are today.

## Evidence

The crate's existing ONE home for a refusal worded from the resource noun — services/service-com-amazonaws-trustedadvisor-trustedadvisor/src/state.rs:776 and :798:
```
impl LifecycleWritable for RecommendationEntry {
    const RESOURCE_NOUN: &'static str = "recommendation";
```
```
impl LifecycleWritable for OrganizationRecommendationEntry {
    const RESOURCE_NOUN: &'static str = "organization recommendation";
```
and state.rs:827-840, which states why that noun exists at all:
```
/// The message is built from the entry: it names the type that makes the
/// operation inapplicable and the resource it was asked for.
pub fn lifecycle_update_conflict<Entry: LifecycleWritable>(
    entry: &Entry,
) -> Option<ConflictException> {
    (!is_priority(entry.recommendation_type())).then(|| ConflictException {
        message: format!(
            "the lifecycle of the {} {} {} cannot be updated: this operation only supports \
             prioritized recommendations",
            entry.recommendation_type(),
            Entry::RESOURCE_NOUN,
            entry.arn(),
        ),
```

The seven copies of the 404 refusal, each stating the noun and the sentence for itself:

1. src/ops/get_organization_recommendation.rs:259-270:
```
        let Some(entry) = state.organization_recommendations.get(identifier) else {
            return Err(
                GetOrganizationRecommendationErrorModeled::ResourceNotFoundException(
                    ResourceNotFoundException {
                        message: format!(
                            "no organization recommendation with the identifier {identifier}"
                        ),
```
2. src/ops/list_organization_recommendation_accounts.rs:286-293:
```
        if !state.organization_recommendations.contains_key(identifier) {
            return Err(
                ListOrganizationRecommendationAccountsErrorModeled::ResourceNotFoundException(
                    ResourceNotFoundException {
                        message: format!(
                            "no organization recommendation with the identifier {identifier}"
                        ),
```
3. src/ops/list_organization_recommendation_resources.rs:268-277:
```
        let Some(entry) = state.organization_recommendations.get(identifier) else {
            return Err(
                ListOrganizationRecommendationResourcesErrorModeled::ResourceNotFoundException(
                    ResourceNotFoundException {
                        message: format!(
                            "no organization recommendation with the identifier {identifier}"
                        ),
```
4. src/ops/update_organization_recommendation_lifecycle.rs:229-241:
```
        let Some(entry) = state
            .organization_recommendations
            .get_mut(&input.organization_recommendation_identifier)
        else {
            return Err(
                UpdateOrganizationRecommendationLifecycleErrorModeled::ResourceNotFoundException(
                    ResourceNotFoundException {
                        message: format!(
                            "no organization recommendation with the identifier {}",
                            input.organization_recommendation_identifier
                        ),
```
5. src/ops/get_recommendation.rs:282-289:
```
        let Some(entry) = state.recommendations.get(&input.recommendation_identifier) else {
            return Err(GetRecommendationErrorModeled::ResourceNotFoundException(
                ResourceNotFoundException {
                    message: format!(
                        "no recommendation with the identifier {}",
                        input.recommendation_identifier
                    ),
```
6. src/ops/list_recommendation_resources.rs:268-279:
```
        if !state
            .recommendations
            .contains_key(&input.recommendation_identifier)
        {
            return Err(
                ListRecommendationResourcesErrorModeled::ResourceNotFoundException(
                    ResourceNotFoundException {
                        message: format!(
                            "no recommendation with the identifier {}",
                            input.recommendation_identifier
                        ),
```
7. src/ops/update_recommendation_lifecycle.rs:243-254:
```
        let Some(entry) = state
            .recommendations
            .get_mut(&input.recommendation_identifier)
        else {
            return Err(
                UpdateRecommendationLifecycleErrorModeled::ResourceNotFoundException(
                    ResourceNotFoundException {
                        message: format!(
                            "no recommendation with the identifier {}",
                            input.recommendation_identifier
                        ),
```

Test coverage that pins the behaviour of all seven copies, so the consolidation is verifiable without a response change (each asserts the 404 status and the `ResourceNotFoundException` shape name, not a re-spelling of the sentence):
* tests/all/recommendation_loop.rs:803, :811, :819 — the account-level 404s (`GetRecommendation`, `ListRecommendationResources`, `UpdateRecommendationLifecycle`);
* tests/all/organization_prioritized_only.rs:223, :296 — the organization-level 404s for an identifier the store holds nothing for;
* tests/all/organization_recommendation_accounts.rs:686, tests/all/organization_recommendation_resources.rs:943, tests/all/organization_recommendation_lifecycle.rs:692 — the same 404 per organization operation;
* tests/all/support_level_gate_request_independence.rs:207, :238, :276 and tests/all/support_level_gate.rs:464 — that the 404 is what an ENTITLED caller gets for an unknown identifier, on every support plan.

## Steps to Reproduce

1. Open services/service-com-amazonaws-trustedadvisor-trustedadvisor/src/state.rs and read lines 774-817: `LifecycleWritable::RESOURCE_NOUN` is declared once per stored entry type ("recommendation", "organization recommendation").
2. Read state.rs:819-841: `lifecycle_update_conflict` is the crate's ONE home for a refusal worded from that noun and the entry's ARN — the 409 of both `Update*Lifecycle` operations.
3. Run `grep -rn 'with the identifier' services/service-com-amazonaws-trustedadvisor-trustedadvisor/src/ops` and observe seven handler-local copies of the 404 sentence: three reading "no recommendation with the identifier …" and four reading "no organization recommendation with the identifier …".
4. Observe that the two wordings differ only by the noun `RESOURCE_NOUN` already declares, and that no helper in `crate::state` builds this refusal, unlike the 409 beside it.
5. Observe that a change to how a missing resource is named must be made in seven places, and that two handlers resolving the same identifier could disagree about one absent entry while every existing test (which asserts only the 404 status and the shape name) still passes.
