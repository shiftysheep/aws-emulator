Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.freetier#AWSFreeTierService
Issue-Commit: cc4502b1b7b55d2d4d7bef811dc2a145e7f4637e

# shared_rules.rs's census says "Two rules ... reached from two handlers each", then lists three rules of which the third has one call site and a fourth test it does not list at all

_Filed: 2027-01-01T06:02:06Z_
_Operation: GetFreeTierUsage | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `cc4502b1b7b55d2d4d7bef811dc2a145e7f4637e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`tests/all/shared_rules.rs` exists for exactly one purpose, which its header states: the rules this crate states ONCE and that MORE THAN ONE operation serves, so the suite "assert[s] the handlers agree rather than that one of them happens to be right". The header then gives a census of those rules, and the census is wrong in three ways against the file under it:

* it counts "Two rules" and then numbers THREE;
* it claims each of them is "reached from two handlers each", while its own third entry names a single call site — "Driven through `GetFreeTierUsage` for every `Dimension` the model declares". That rule (`UsageRecord::dimension_value` / `usage_percentage`) has exactly one caller in the crate: `crate::ops::get_free_tier_usage`'s `matches_dimension`. There is no second handler for the suite to hold it against, so the premise the whole file is built on ("assert the handlers agree") does not hold for entry 3;
* the file carries a FOURTH test, `the_numeric_dimension_compares_a_hand_computed_share_of_the_limit`, which the numbered census does not mention.

The consequence is the same one the already-filed `state.rs` header census has: a reader (or a later editor) takes the header as the statement of what the suite covers, and is told both that there are two shared-handler rules and that the percentage rule is one of them. Whoever changes `UsageRecord::dimension_value` or `usage_percentage` reads "reached from two handlers each" and expects a second call site to catch a drift that in fact only `GetFreeTierUsage` exercises.

## Evidence

The census, `services/service-com-amazonaws-freetier-awsfreetierservice/tests/all/shared_rules.rs:3-29`:
```
//! The rules this crate states ONCE and more than one operation serves,
//! driven over the wire through an operation from every call site.
//!
//! Two rules live in `crate::state` and are reached from two handlers each, so
//! these tests assert the handlers agree rather than that one of them happens
//! to be right:
//!
//! 1. The page cut and the `nextToken` it issues (`crate::state::cut_page`, ...
//!    Driven through
//!    `ListAccountActivities` AND `GetFreeTierUsage`.
//! 2. The `languageCode` membership check
//!    (`crate::state::language_code_refusal`, ... Driven through `GetAccountActivity`
//!    AND `ListAccountActivities`.
//! 3. What a usage record is worth on one `Dimension`
//!    (`crate::state::UsageRecord::dimension_value`, and the percentage
//!    `UsageRecord::usage_percentage` computes for the one dimension whose
//!    value is a magnitude): a `Dimensions` comparison selects exactly the
//!    records that value matches. Driven through `GetFreeTierUsage` for every
//!    `Dimension` the model declares, ...
```
The count: the header says "Two rules" and the list runs `1.`, `2.`, `3.`.

The second handler entry 3 claims does not exist. The only caller of that rule in this crate is one handler — `src/ops/get_free_tier_usage.rs:629-641`:
```rust
fn matches_dimension(
    record: &crate::state::UsageRecord,
    comparison: &CheckedComparison<'_>,
) -> bool {
    record
        .dimension_value(comparison.key)
```
and `src/state.rs:401-404` names that single call site itself:
```
    /// This crate's one statement of the value the `USAGE_PERCENTAGE` dimension
    /// compares: [`Self::dimension_value`] answers that dimension with it, so
    /// `GetFreeTierUsage` evaluates every numeric comparison through it, ...
```
Accordingly the suite's own test for entry 3 drives ONE operation — `tests/all/shared_rules.rs:348-350`:
```rust
async fn every_dimension_filters_by_the_value_the_crate_states_for_it() {
    let router = harness().0;
    let records = whole_collection(&router, "GetFreeTierUsage", "freeTierUsages").await;
```
whereas the two genuinely shared rules do iterate two call sites — `shared_rules.rs:55-62`:
```rust
const PAGINATED: [(&str, &str); 2] = [
    ("ListAccountActivities", "activities"),
    ("GetFreeTierUsage", "freeTierUsages"),
];
...
const ACTIVITY_READERS: [&str; 2] = ["GetAccountActivity", "ListAccountActivities"];
```

The unlisted fourth test, `shared_rules.rs:463-464`:
```rust
async fn the_numeric_dimension_compares_a_hand_computed_share_of_the_limit() {
```

Test coverage that must stay unchanged: all four tests in `tests/all/shared_rules.rs` (`both_paginated_operations_page_by_one_rule`, `both_activity_readers_check_the_language_code_by_one_rule`, `every_dimension_filters_by_the_value_the_crate_states_for_it`, `the_numeric_dimension_compares_a_hand_computed_share_of_the_limit`). Only the header census changes.

## Steps to Reproduce

1. Open `services/service-com-amazonaws-freetier-awsfreetierservice/tests/all/shared_rules.rs` and read the module header, lines 3-29: it states "Two rules live in `crate::state` and are reached from two handlers each, so these tests assert the handlers agree rather than that one of them happens to be right", then numbers three entries.
2. Read entry 3 (lines 23-29): its own text names a single call site — "Driven through `GetFreeTierUsage` for every `Dimension` the model declares" — so it is not a rule reached from two handlers.
3. Confirm there is no second caller: grep the crate for `dimension_value(` and `usage_percentage(` — the only handler call is `src/ops/get_free_tier_usage.rs:633` (`record.dimension_value(comparison.key)`), and `src/state.rs:401-404` itself says "`GetFreeTierUsage` evaluates every numeric comparison through it".
4. Compare the two genuinely shared rules, which iterate a two-element table of call sites (`shared_rules.rs:55-58` `PAGINATED`, `:62` `ACTIVITY_READERS`), against entry 3's test `every_dimension_filters_by_the_value_the_crate_states_for_it` (`:348-350`), which calls only `GetFreeTierUsage`.
5. Count the `#[tokio::test]`/`#[test]` functions in the file: four (`:103`, `:193`, `:348`, `:464`), while the header's numbered census lists three rules and never mentions `the_numeric_dimension_compares_a_hand_computed_share_of_the_limit`.
