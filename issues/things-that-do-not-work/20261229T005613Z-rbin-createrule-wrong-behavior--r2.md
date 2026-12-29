Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.rbin#AmazonRecycleBin
Issue-Commit: 7e25f02993f2f364ccd59bb04fde3491e31dfbdc

# The constraint-refusal suite's census says its table spans "six of the ten operations", while the table it introduces spans eight

_Filed: 2026-12-29T00:56:13Z_
_Operation: CreateRule | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `7e25f02993f2f364ccd59bb04fde3491e31dfbdc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`tests/all/error_response_bodies.rs` is the suite that owns rule 1 of this crate's error bodies — "A request that violates a constraint the MODEL declares is refused with the modelled `ValidationException`" — and it states the class its table generalises over by counting the operations the rows reach. Both the module header and the inline comment immediately above the table state that count as SIX. The table underneath them carries rows naming EIGHT distinct operations: CreateRule, GetRule, DeleteRule, UpdateRule, LockRule, ListRules, TagResource and ListTagsForResource.

The census is the only statement of which operations this refusal class is pinned across (the rows themselves are case strings, not an enumeration), so a reader extending or pruning the table is told the wrong span: two of the operations actually covered — the two ARN-addressed ones, TagResource and ListTagsForResource, whose `resourceArn` @httpLabel pattern rows are the newest shape of row in the table — are outside the count the suite claims for itself, and a later change that drops them would still satisfy the stated census. The same miscount is written twice, once in the header a reader finds first and once in the comment that introduces `rows`, so neither copy corrects the other.

## Evidence

The census, stated twice:

services/service-com-amazonaws-rbin-amazonrecyclebin/tests/all/error_response_bodies.rs:13-15 —
```
//!    the requirement, with the submitted value NOT quoted back. Asserted across range,
//!    pattern, enum and required-member constraints, in the body and in a URI label, on
//!    six operations.
```

services/service-com-amazonaws-rbin-amazonrecyclebin/tests/all/error_response_bodies.rs:179-182 —
```
    // One row per constraint CLASS the model declares (range at both bounds, pattern,
    // enum value set, absent required member), reached in a body member, in a nested
    // member, and in a URI label, across six of the ten operations. A refusal is a
    // property of the INPUT SHAPE, so the class spans operations rather than naming one.
```

The table those two sentences introduce (`let rows: Vec<ConstraintRow> = vec![` at :183), by the `case:` string of each row:
* :185 `"CreateRule: retention period one day past the maximum"`
* :198 `"CreateRule: retention period one day short of the minimum"`
* :211 `"CreateRule: a resource type the enum does not name"`
* :225 `"CreateRule: a description holding a character its pattern forbids"`
* :239 `"GetRule: an identifier shorter than the pattern allows"`
* :249 `"DeleteRule: an 11-character identifier outside the pattern's alphabet"`
* :259 `"UpdateRule: an identifier longer than the pattern allows"`
* :269 `"LockRule: an unlock delay one day past the maximum"`
* :281 `"LockRule: an unlock delay one day short of the minimum"`
* :293 `"ListRules: a page size one past the maximum"`
* :306 `"ListRules: a page size one short of the minimum"`
* :319 `"ListRules: a page token outside its pattern's alphabet"`
* :332 `"TagResource: a resource ARN that is not an ARN at all"`
* :342 `"ListTagsForResource: a resource ARN of another service"`
* :355 `"CreateRule: the required retention period absent"`
* :363 `"LockRule: the required lock configuration absent"`

Distinct operations named: CreateRule, GetRule, DeleteRule, UpdateRule, LockRule, ListRules, TagResource, ListTagsForResource = 8, not the "six of the ten" both sentences claim. Sibling censuses in the same file are exact and show the convention the count is held to — :19-20 "the `Identifier` member for the five operations that bind one, and the identifier the `ResourceArn` names for the three that address the rule by ARN", which matches the five @httpLabel `Identifier` operations (DeleteRule, GetRule, LockRule, UnlockRule, UpdateRule) and the three `ResourceArn` ones (ListTagsForResource, TagResource, UntagResource) exactly.

## Steps to Reproduce

1. Open services/service-com-amazonaws-rbin-amazonrecyclebin/tests/all/error_response_bodies.rs and read the header claim at lines 13-15 ("on six operations") and the comment at lines 179-182 ("across six of the ten operations").
2. Read the `rows` table those sentences introduce, lines 183-370, and list the operation each row's `case:` string names.
3. Count the distinct operations: CreateRule, GetRule, DeleteRule, UpdateRule, LockRule, ListRules, TagResource, ListTagsForResource — eight, not six.
4. Compare with the exact sibling census at lines 19-20 of the same file, which counts the five `Identifier`-bound and three `ResourceArn`-bound operations correctly, to see that the count is meant to be the true span of the table.
