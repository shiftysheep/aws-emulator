Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.marketplacemetering#AWSMPMeteringService
Issue-Commit: 7577f6098e0d15c5a939632e09e78666dc0af4ef

# service.rs declares required_members as holding members to "the constraints its shape declares, and nothing beside them", contradicting the module it heads and the PRODUCT_CODE_MIN_LENGTH it carries

_Filed: 2026-12-30T09:30:23Z_
_Operation: MeterUsage | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `7577f6098e0d15c5a939632e09e78666dc0af4ef`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`src/service.rs` is the one file of this crate the scaffold tells a maintainer to EDIT (`//! EDIT THIS FILE. It is emitted once with working defaults and is never regenerated`, src/service.rs:6-8), and the doc comment it attaches to the `required_members` module states the OPPOSITE rule from the module itself.

`src/service.rs:55-56` says this service holds a `@required` member to "the constraints its shape declares, and nothing beside them". The module it heads says, in its very first sentence, "and the one requirement the API enforces beyond them", spends a whole paragraph stating that requirement, and ships it as a public constant — `PRODUCT_CODE_MIN_LENGTH: i64 = 1`, documented as "Not a bound the published shape declares — it states a floor of none — but the one the API enforces for a usage report". Both metering handlers then enforce exactly that extra requirement before anything else (`src/ops/meter_usage.rs:293-298`, `src/ops/batch_meter_usage.rs:321-328`).

The statement is not merely stale wording: it is the summary a maintainer reads when deciding whether the crate adds anything of its own on top of the model's boundary walk. Taken at its word it licenses deleting the `unnamed_product_clause` guard from the two usage-reporting handlers — which is precisely the gap a previously fixed issue closed (`20261223T145252Z-meteringmarketplace-2-causes-productCode request validation is skipped, so domain errors answer malformed BatchMeterUsage/MeterUsage requests`). Every other module declaration in the same file restates its module's own header faithfully (`caller_platform`, `product_code`, `submitted_collections`); `required_members` is the only one that inverts it.

A secondary, smaller citation error of the same kind sits in `src/state/allocation_tags.rs:13-15`, which cites the model as `Tags` being `@length` 0..5 where the model declares `min: 1, max: 5`. Nothing in the crate depends on the 0 floor (`allocation_tag_set` treats an absent list and an empty one alike), so no response changes, but the parenthetical is the crate's stated justification for not re-checking the tag count in the handler and it misquotes the bound it leans on.

Fix: restate `src/service.rs:55-56` as the module itself states it ("…the constraints its shape declares, and the one requirement the API enforces beyond them"), and correct the `Tags` citation to `@length` 1..5. No handler, response, or test changes.

## Evidence

The declaration — `src/service.rs:55-57`:
```
/// What a `@required` member of this service is held to: the constraints its shape declares,
/// and nothing beside them.
pub mod required_members;
```

The module it heads — `src/service/required_members.rs:3-4`:
```
//! What a `@required` member of this service is held to: the constraints its shape declares,
//! and the one requirement the API enforces beyond them.
```
and `src/service/required_members.rs:16-22`:
```
//! Beyond that walk, the two operations that REPORT usage hold the member naming the metered
//! product to a value of at least one character. The published shape does not state that
//! requirement — `smithy_query(query="shape", shape="ProductCode")` declares `@length(0..255)`
//! and `^[-a-zA-Z0-9/=:_.@]*$`, which both admit a value of no characters, and
//! `BatchMeterUsageRequest$ProductCode` carries a `""` `@addedDefault` — and the API enforces
//! it: a usage report whose product-naming member carries nothing is refused as the malformed
//! request it is
```
and the constant that requirement ships as — `src/service/required_members.rs:44-48`:
```
/// The fewest characters the product-naming member of a usage report may carry.
///
/// Not a bound the published shape declares — it states a floor of none — but the one the API
/// enforces for a usage report, which is what the clause below quotes.
pub const PRODUCT_CODE_MIN_LENGTH: i64 = 1;
```

The handlers that enforce it, so the "nothing beside them" claim is false of running code — `src/ops/meter_usage.rs:293-298`:
```
        if let Some(clause) = crate::service::required_members::unnamed_product_clause(
            crate::service::required_members::PRODUCT_CODE_MEMBER,
            Some(input.product_code.as_str()),
        ) {
            return Err(MeterUsageError::validation(clause));
        }
```
and `src/ops/batch_meter_usage.rs:321-328` (the same guard, same helper).

The contrast with every sibling declaration in the same file — `src/service.rs:47-53,59-60`:
```
/// Whether the caller is metering from a platform this service meters from, and the sentences
/// the two operations that require one refuse it with.
pub mod caller_platform;

/// What the `ProductCode` of a request is held to, and what answers a code that names no
/// published product.
pub mod product_code;
...
/// The facts this service states about its own boundary constraint clauses.
pub mod submitted_collections;
```
each of which matches its module's own header verbatim.

Secondary — `src/state/allocation_tags.rs:13-15`:
```
//! How MANY tags one allocation may carry, and what each key and value may say, the model
//! already states (`Tags` is `@length` 0..5 and `TagKey` / `TagValue` carry `@pattern`s), so
//! the boundary walk refuses those and they never reach here.
```
against the model, `smithy_query(query="shape", shape="UsageAllocation")`, member `Tags`:
```
"Tags": {"target": "TagList", "length": {"min": 1, "max": 5}, "type": "list"}
```

Test coverage that must stay green and unchanged: `src/service/required_members.rs::the_clause_states_the_constraint_the_submitted_form_broke` (pins the clause for the absent and the empty form, `src/service/required_members.rs:261-327`), `src/service/required_members.rs::the_product_naming_clause_is_answered_before_the_caller_and_the_catalog`, `src/service/product_code.rs::a_batch_naming_no_product_is_refused_for_the_form_the_member_arrived_in`, and the wire suite `tests/all/metering_loop.rs`.

## Steps to Reproduce

1. Open `services/service-com-amazonaws-marketplacemetering-awsmpmeteringservice/src/service.rs` at lines 55-57 and read the doc comment on `pub mod required_members;` — "the constraints its shape declares, and nothing beside them".
2. Open `src/service/required_members.rs` at lines 3-4 and read the module's own first sentence — "and the one requirement the API enforces beyond them" — then lines 16-22 and 44-48, where that extra requirement is stated and shipped as `PRODUCT_CODE_MIN_LENGTH: i64 = 1`.
3. Confirm the extra requirement is live, not aspirational: `src/ops/meter_usage.rs:293-298` and `src/ops/batch_meter_usage.rs:321-328` both call `unnamed_product_clause` before anything else, and `src/service/product_code.rs::a_batch_naming_no_product_is_refused_for_the_form_the_member_arrived_in` asserts the 400 it produces for `ProductCode: ""` — a value the published `ProductCode` shape (`@length(0..255)`, `^[-a-zA-Z0-9/=:_.@]*$`) admits.
4. Compare the three sibling declarations in the same file (`src/service.rs:47-53` and `59-60`), each of which restates its module's header faithfully — `required_members` is the only one that inverts it.
5. Secondary: read `src/state/allocation_tags.rs:13-15`, which cites `Tags` as `@length` 0..5, then run `smithy_query(query="shape", shape="UsageAllocation")` and read the `Tags` member's `"length": {"min": 1, "max": 5}`.
