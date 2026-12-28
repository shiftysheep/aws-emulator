Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.partnercentralbenefits#PartnerCentralBenefitsService
Issue-Commit: bc2f5ece18cd9f9f571ef58fc5ba2cbed8a88e13

# The benefit (and allocation) not-found refusal is hand-rolled in the handlers, although every other lookup of this crate pairs lookup and refusal in one construction

_Filed: 2026-12-28T04:18:20Z_
_Operation: GetBenefit | Class: maintainability_

> _Note: this issue was identified against the code base at commit `bc2f5ece18cd9f9f571ef58fc5ba2cbed8a88e13`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate states, for every resource it resolves, that the lookup and the refusal a failed lookup is answered with are ONE step, built in one place, so two handlers cannot word the same failure differently. It holds that line for the catalog (`state::catalog` / `catalog_refusal`), for the benefit application (`state::require_application` / `require_application_mut`, paired through the private `application_not_found`) and for the tagging resource (`state::require_taggable_resource` / `..._mut`, paired through the private `taggable_resource_not_found`).

The BENEFIT lookup is the one resource left out, and its refusal is written out TWICE: `GetBenefit` and `CreateBenefitApplication` each construct their own `ResourceNotFoundException { message: not_found_message(BENEFIT_KIND, <identifier>) }` at the call site. `GetBenefitAllocation` does the same for the allocation lookup. `state.rs` exposes the lookups (`benefit()`, `allocation()`) as bare `Option`-returning accessors with no refusal beside them, so each caller re-states the rule "the kind the sentence names is BENEFIT_KIND and the identifier it quotes is the one the REQUEST wrote" for itself — exactly the drift the sibling `application_not_found` doc says the single construction exists to prevent.

`CreateBenefitApplication` additionally re-implements the LOOKUP half: `catalog.resolve_benefit_id(..).and_then(|id| catalog.benefits.get(&id))` is the body of `state::benefit` written a second time (`resolve_benefit_id` has already confirmed `benefits.contains_key(&id)` before the handler looks the same key up again).

The fix is the one the crate has already applied three times for the other resources: pair each lookup with its refusal in `state.rs` (a `require_benefit` / `require_allocation` beside `require_application`) and have the three handlers `map_err` that single construction. Every message, status and error shape stays byte-for-byte what it is today, and every existing test keeps passing.

## Evidence

Copy 1 — services/.../src/ops/get_benefit.rs:200-210:
        let Some(benefit) = store.benefit(&input.catalog, &region, &input.identifier) else {
            return Err(GetBenefitErrorModeled::ResourceNotFoundException(
                ResourceNotFoundException {
                    message: crate::state::not_found_message(
                        crate::state::BENEFIT_KIND,
                        &input.identifier,
                    ),
                },
            )
            .into());
        };

Copy 2 — services/.../src/ops/create_benefit_application.rs:408-423 (and the lookup re-implemented on 408-410):
            let Some(benefit) = catalog
                .resolve_benefit_id(&input.catalog, &region, &input.benefit_identifier)
                .and_then(|id| catalog.benefits.get(&id))
            else {
                return Err(
                    CreateBenefitApplicationErrorModeled::ResourceNotFoundException(
                        ResourceNotFoundException {
                            message: crate::state::not_found_message(
                                crate::state::BENEFIT_KIND,
                                &input.benefit_identifier,
                            ),
                        },
                    )
                    .into(),
                );
            };

Same shape for the allocation — services/.../src/ops/get_benefit_allocation.rs:280-290:
        let Some(allocation) = store.allocation(&input.catalog, &region, &input.identifier) else {
            return Err(GetBenefitAllocationErrorModeled::ResourceNotFoundException(
                ResourceNotFoundException {
                    message: crate::state::not_found_message(
                        crate::state::ALLOCATION_KIND,
                        &input.identifier,
                    ),
                },
            )
            .into());
        };

The rule the crate states for every OTHER resource it resolves — services/.../src/state.rs:3531-3543:
    /// The refusal an application lookup fails with: [`APPLICATION_KIND`] paired with the
    /// identifier the REQUEST named it with, through [`not_found_message`].
    ///
    /// One construction for every operation that resolves an application, reached through
    /// [`...::require_application`]
    /// and its writing counterpart, so the kind the sentence names and the identifier it
    /// quotes are the same in all of them
    fn application_not_found(identifier: &str) -> crate::ops::types::ResourceNotFoundException {

services/.../src/state.rs:3545-3555:
    /// The refusal a tagging operation's resource lookup fails with.
    ///
    /// One construction for every tagging operation (`TagResource`, `UntagResource`,
    /// `ListTagsForResource`), reached through
    /// [`...::require_taggable_resource`]
    /// and its writing counterpart, so a `resourceArn` resolving to no resource is answered in
    /// the same words whichever of them was called.
    fn taggable_resource_not_found() -> crate::ops::types::ResourceNotFoundException {

services/.../src/state.rs:1845-1849 (the pairing the benefit lookup lacks):
    /// ONE resolution for every reporting operation that binds an application identifier:
    /// the lookup ([`Self::application`]) and the refusal it fails with are the same step,
    /// so no operation can pick a different resource kind for the message or quote a
    /// different identifier than the one the request named.
    pub fn require_application(

And the two accessors that are handed out WITHOUT a refusal beside them — services/.../src/state.rs:1987 `pub fn benefit(&self, catalog: &str, region: &str, identifier: &str) -> Option<&Benefit>` and services/.../src/state.rs:2021 `pub fn allocation(`.

Test coverage that pins today's responses (so a centralisation must not change them): tests/all/get_benefit.rs:386 and :451 assert `not_found_message(BENEFIT_KIND, identifier)` for `GetBenefit`; tests/all/service_error_rules.rs:1027 and :1038 assert `BENEFIT_KIND` for the create path; tests/all/arn_identifier_fields.rs:192, :359, :693, :731 assert it for ARN-spelled benefit identifiers on both operations; tests/all/get_benefit_allocation.rs:585 asserts `not_found_message(ALLOCATION_KIND, identifier)`.

## Steps to Reproduce

1. Open services/service-com-amazonaws-partnercentralbenefits-partnercentralbenefitsservice/src/state.rs:3539 and :3555 and read the two private not-found constructions, each documented as the ONE construction every operation resolving that resource reaches.
2. Grep the handlers for in-handler exception construction: `rg '(ResourceNotFoundException)\s*\{' services/service-com-amazonaws-partnercentralbenefits-partnercentralbenefitsservice/src/ops` — it returns create_benefit_application.rs:414, get_benefit.rs:202 and get_benefit_allocation.rs:282, i.e. the benefit lookup's refusal written twice and the allocation lookup's once, while no handler constructs the application or tagging refusal at all.
3. Confirm state.rs offers no paired form for these two: state.rs:1987 `pub fn benefit(..) -> Option<&Benefit>` and state.rs:2021 `pub fn allocation(..)` return a bare Option, unlike state.rs:1849 `require_application` and state.rs:2239 `require_taggable_resource`.
4. Confirm the duplicated lookup: create_benefit_application.rs:408-410 re-does `resolve_benefit_id(..).and_then(|id| catalog.benefits.get(&id))`, which is the body of state.rs:1987 `benefit()`, and repeats the existence check `resolve_benefit_id` already made (state.rs:1599-1607 `self.benefits.contains_key(&id).then_some(id)`).
5. Run the suites that pin the wording — tests/all/get_benefit.rs, tests/all/get_benefit_allocation.rs, tests/all/service_error_rules.rs, tests/all/arn_identifier_fields.rs — and observe they assert the same `not_found_message(KIND, identifier)` on every path, so pairing the lookups with one construction leaves every response and every test unchanged.
