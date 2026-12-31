Issue-Severity: LOW
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.account#Account
Issue-Commit: e51219381ca39dd3fe247a91d9f599e3b28f7204

# The three alternate-contact handlers decide their AlternateContactType refusal BEFORE the account target, inverting the order state.rs states as the crate's one rule

_Filed: 2026-12-29T11:09:53Z_
_Operation: GetAlternateContact | Class: error-response_

> _Note: this issue was identified against the code base at commit `e51219381ca39dd3fe247a91d9f599e3b28f7204`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`state.rs`'s module header states the account-target decision as absolute and first: "a handler resolves its account target before it decides any refusal of its own about another input member". `tests/all/account_target_composition_is_shared.rs` pins that order as a rule of the SERVICE, and `EnableRegion`, `DisableRegion`, `GetRegionOptStatus`, `PutContactInformation`, `ListRegions` and the primary-email handlers all follow it — each resolves the account target, then decides its own member refusal.

The three alternate-contact handlers do the opposite: `GetAlternateContact`, `PutAlternateContact` and `DeleteAlternateContact` each run `state::alternate_contact_type_target` — which `state.rs` itself calls "the counterpart of `region_opt_target` and `validated_contact_information`", the two rules the header names as coming AFTER the account target — before they touch the store or resolve the account id. So the crate applies its four "rules the model cannot express" in two different orders relative to the one decision its own header says is taken whole and first, and each of the three handlers asserts in a comment that it is taken "in the same place and the same order as every other operation carrying the member" while the siblings carrying the counterpart rules take theirs in the other place.

There is no behavioral impact today only because `AlternateContactType` is a modelled enum that the request boundary refuses first (`tests/all/enum_input_validation.rs` asserts HTTP 400 with the framework's enum clause for every inadmissible value on all three operations), which makes `alternate_contact_type_target`'s refusal unreachable. That is precisely why the inversion has gone unnoticed and why no row of `refusable_rows()` in `account_target_composition_is_shared.rs` covers `AlternateContactType`: the crate's own precedence suite cannot see it. The defect is the contradiction between the stated rule and the code under it, which will decide the wrong refusal the moment that member ever gains a handler-decided cause.

## Evidence

THE RULE — `services/service-com-amazonaws-account-account/src/state.rs:38-46`:
```
//! That decision is taken WHOLE
//! and FIRST: a handler resolves its account target before it decides any
//! refusal of its own about another input member (which Region a `RegionName`
//! names, which countries an address is admitted for, which page a token
//! resumes), so a request that is both an account-target refusal and carries
//! such a member answers the account-target refusal.
```
and `state.rs:658-663`, which classes the contact-type rule as a counterpart of the two rules that sentence places after the account target:
```
/// The ONE statement of that rule — the counterpart of [`region_opt_target`]
/// and [`validated_contact_information`] — so `PutAlternateContact`,
/// `GetAlternateContact` and `DeleteAlternateContact` all decide through it,
```

THE CODE THAT INVERTS IT — `services/service-com-amazonaws-account-account/src/ops/get_alternate_contact.rs:178-192`: the contact type at 178-180, the account target at 189-192:
```
        let contact_type =
            crate::state::alternate_contact_type_target(&input.alternate_contact_type)
                .map_err(GetAlternateContactErrorModeled::ValidationException)?;
        ...
        let store = state.lock();
        let account = store
            .target_account(input.account_id.as_deref())
            .map_err(GetAlternateContactErrorModeled::AccessDeniedException)?;
```
Same inversion at `src/ops/delete_alternate_contact.rs:197-211` and `src/ops/put_alternate_contact.rs:202-236`.

THE SIBLINGS THAT FOLLOW IT — `src/ops/enable_region.rs:211-226`: account target at 211-216, then `crate::state::region_opt_target(&region_name)` at 224; `src/ops/put_contact_information.rs:199-217`: account target at 199-204, then `crate::state::validated_contact_information(..)` at 213.

THE HANDLER COMMENT THE CODE BREAKS — `src/ops/get_alternate_contact.rs:174-177` (identical at `delete_alternate_contact.rs:193-196`):
```
        // Which contact this call names, through the ONE statement of the rule
        // the model cannot express (`state::alternate_contact_type_target`),
        // taken in the same place and the same order as every other operation
        // carrying the member.
```

TEST COVERAGE — the rule is pinned for every OTHER member: `tests/all/account_target_composition_is_shared.rs:497-503`:
```
/// The account-target rule is ONE decision, taken whole before any refusal the
/// handler itself decides: a request that is both an account-target refusal and
/// carries a member the handler would refuse answers the IDENTICAL 403 ...
```
whose `refusable_rows()` (`account_target_composition_is_shared.rs:395-482`) covers only `PrimaryEmail`, `NextToken` and `RegionName` — no `AlternateContactType` row. The boundary pre-emption that hides the inversion is pinned by `tests/all/enum_input_validation.rs:382-420`, which drives inadmissible `AlternateContactType` values at `/getAlternateContact`, `/deleteAlternateContact` and `/putAlternateContact` and asserts the framework's 400 enum clause.

## Steps to Reproduce

1. Read `services/service-com-amazonaws-account-account/src/state.rs:38-46` — the account target is resolved before any refusal the handler decides about another input member.
2. Read `src/ops/get_alternate_contact.rs:178-192`, `src/ops/delete_alternate_contact.rs:197-211` and `src/ops/put_alternate_contact.rs:202-236` — `state::alternate_contact_type_target` is decided first, before `target_account`/`target_account_mut`/`target_account_or_create`.
3. Compare with the two rules state.rs:658 calls its counterparts: `src/ops/enable_region.rs:211-226` and `src/ops/put_contact_information.rs:199-217` both resolve the account target first.
4. Note that `tests/all/account_target_composition_is_shared.rs:395-482` has no `AlternateContactType` row, so the service's own precedence suite never exercises the inverted pair.
