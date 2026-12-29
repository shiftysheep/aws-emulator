Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.connectcampaignsv2#AmazonConnectCampaignServiceV2
Issue-Commit: 3b3f2e2269bfefe7eba769233da74e08912dbfb3

# The refusal-wording census miscounts its own rule list in both homes: validation.rs says "Four things" over five bullets and validation_refusal_wording.rs says "Three rules" over four

_Filed: 2026-12-26T01:27:37Z_
_Operation: CreateCampaign | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `3b3f2e2269bfefe7eba769233da74e08912dbfb3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`src/service/validation.rs` is the one place this service's refusal wording lives — every handler-side clause reaches it through `crate::service::validation::stated` (which `crate::state::enum_value_violation`, `tag_keys_violation`, `communication_limits_violation`, `map_keys_violation` and `tag_key_list_violation` all call, and which `CreateCampaign` is the first operation on this service's surface to reach), and every boundary refusal reaches it through `refusal`. Its module header is the readable statement of what that module owns, and it opens by COUNTING the rules: "Four things about a clause are this API's own, and they are all this module holds". Five bullets follow, each naming a distinct helper that exists in the file: `unanchored` (:59), `carries_connect_instance_id` (:73), `elides_the_submitted_value` (:233), `enum_value_set` (:219) and `input_schemas` (:95). The count and the list in the same doc comment cannot both be right.

The suite that pins the same rule set over the wire, `tests/all/validation_refusal_wording.rs`, has drifted the same way in the other direction: its header says "Three rules, each held over a table of members and operations" and then lists FOUR bullets (pattern body, instance id never echoed, list-element clause, missing-parameter sentence). So the service holds two statements of one rule set and neither agrees with the list printed directly beneath it.

There is no wire-visible divergence — the helpers and their suites all exist and pass, which is why this is LOW. The defect is that the two documents written to be the authoritative inventory of this API's own clause rules both under-count the inventory they print, in the same comment. A reader or author who takes the count at face value treats the trailing bullet as something other than one of this module's rules — the exact drift that leaves a clause rule implemented without an entry in either home, as the service's other census drifts already show. The fix is doc-only: make each count match the bullets under it (five in `src/service/validation.rs:20`, four in `tests/all/validation_refusal_wording.rs:8`). No handler, no response and no existing assertion changes.

NOT covered by any open issue for this service: the open backlog cites `state.rs`'s instance-sentence enumeration, the union-borne-check census, the instance-mutation audit census, the date-time census, `campaign_lifecycle.rs`'s header and `accepts_configuration_change`'s membership rule — none of them cites `src/service/validation.rs` or `tests/all/validation_refusal_wording.rs`.

## Evidence

THE FALSE COUNT, HOME ONE — services/service-com-amazonaws-connectcampaignsv2-amazonconnectcampaignservicev2/src/service/validation.rs:20-40 (module header), where the count says four and the bullets number five:

```
//! anything. Four things about a clause are this API's own, and they are all this module
//! holds:
//!
//! * a `@pattern` is quoted as the expression BODY, without the anchors the model writes
//!   around it ([`::service_common::validation::unanchored`], re-exported here as
//!   [`unanchored`] for the handler-side clauses and the suites that pin them);
//! * the Amazon Connect instance id is never echoed: the member that carries one is named,
//!   its value is not ([`carries_connect_instance_id`]);
//! * a value the refusal cannot state as the caller SENT it — one the framework's own walk
//!   elided into a prefix plus its byte count, because it is too long to quote — is not
//!   stated at all: the clause names the member and the requirement alone
//!   ([`elides_the_submitted_value`]);
//! * a value outside an ENUMERATED type's set is refused by naming the member and the set
//!   alone, with the set stated in ascending order and the rejected value not echoed
//!   ([`enum_value_set`]);
//! * a violation of a constraint on an ELEMENT of a list of scalars is reported against the
//!   LIST member, quoting the list and nesting the element shape's whole constraint set,
//!   which the shared renderer reads off this service's own input schemas
//!   ([`input_schemas`]) ...
```

ALL FIVE NAMED HELPERS EXIST IN THAT FILE — validation.rs:59 `pub use ::service_common::validation::unanchored;`, :73 `fn carries_connect_instance_id(path: &str) -> bool {`, :95 `fn input_schemas() -> Vec<&'static Schema> {`, :219 `fn enum_value_set(violation: &Violation) -> Violation {`, :233 `fn elides_the_submitted_value(violation: &Violation) -> bool {`.

THE FALSE COUNT, HOME TWO — tests/all/validation_refusal_wording.rs:8-23 (module header), where the count says three and the bullets number four:

```
//! the handlers together. Three rules, each held over a table of members and
//! operations rather than over the one request that showed it:
//!
//! * a `@pattern` is stated as the expression BODY — the `^`/`$` the model anchors it
//!   with are not part of what the refusal reports;
//! * the Amazon Connect instance id is never echoed: the member that carries one is
//!   named, its value is not;
//! * a violation of a constraint on an ELEMENT of a list of scalars is reported
//!   against the LIST member, with the list rendered in brackets and the element
//!   shape's whole constraint set stated as one composite requirement ...
//! * a parameter a request MUST name for the request it carries, and does not, is
//!   refused with the service's missing-parameter sentence — fixed text around the NAME
//!   of that parameter and nothing else ...
```

THE OPERATION CITED REACHES THIS MODULE — src/ops/create_campaign.rs:208-218 calls `crate::state::enum_value_violation("type", EXTERNAL_CAMPAIGN_TYPE_VALUES, ...)`, and src/state.rs:626 ends that helper with `crate::service::validation::stated(std::slice::from_ref(&violation))`; src/service/validation.rs:312 defines `pub fn stated(violations: &[Violation]) -> Option<String> {`.

TEST COVERAGE (why this is doc-only and LOW): every bullet of both lists is driven over real HTTP by `tests/all/validation_refusal_wording.rs` (and the enum-set and elided-value rules by `tests/all/enum_catalog_is_one_rule.rs` and `tests/all/tag_key_refusal.rs`), so correcting the two counts changes no clause, no response and no assertion.

## Steps to Reproduce

1. Read services/service-com-amazonaws-connectcampaignsv2-amazonconnectcampaignservicev2/src/service/validation.rs:20-21: "Four things about a clause are this API's own, and they are all this module holds:".
2. Count the bullets that follow at :23, :26, :28, :32 and :35 — there are FIVE.
3. Run `grep -n '^\(pub \)\?fn \|^pub use' src/service/validation.rs`: all five named helpers exist (`unanchored` :59, `carries_connect_instance_id` :73, `input_schemas` :95, `enum_value_set` :219, `elides_the_submitted_value` :233), so no bullet is describing something the module does not hold.
4. Read tests/all/validation_refusal_wording.rs:8-9: "Three rules, each held over a table of members and operations rather than over the one request that showed it:".
5. Count the bullets that follow at :11, :13, :15 and :20 — there are FOUR.
6. Read src/ops/create_campaign.rs:208-218 and src/state.rs:611-627: the create's enum backstop composes its clause through `crate::service::validation::stated`, so this module is the one every handler-side refusal of this service is worded by.
7. Run `cargo test -p service-com-amazonaws-connectcampaignsv2-amazonconnectcampaignservicev2 validation_refusal_wording`: it passes over all four bullets, confirming both corrections are doc-only.
