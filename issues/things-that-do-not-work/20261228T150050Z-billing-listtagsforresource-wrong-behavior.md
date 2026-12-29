Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.billing#AWSBilling
Issue-Commit: 3c64ad55cf480e60abedd5bf8fa25b7898691cba

# The crate's one home for the optional-list projection asserts "all of them" report an unrecorded list as ABSENT, while ListTagsForResource (and the allocation read) report a present empty list

_Filed: 2026-12-28T15:00:50Z_
_Operation: ListTagsForResource | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `3c64ad55cf480e60abedd5bf8fa25b7898691cba`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`src/state/list_projection.rs` is the crate's single home for "what a stored list projects to when the member the model carries it on is optional", and it states the rule as a UNIVERSAL over this service's reads: every such read reports an unrecorded list as an ABSENT member rather than as an empty list, "so no two reads can report an unrecorded list two ways". Two handler comments repeat that universal verbatim as "the one reading of an unrecorded list every projection of this crate shares".

Two projections in the same crate do the opposite, on members the model leaves optional:

* `ListTagsForResource` reports `resourceTags` as `Some(...)` unconditionally, so a CUSTOM billing view carrying no tags answers a PRESENT, EMPTY list — and its own module header states that as its rule ("A taggable resource with no tags answers an empty list."). `ListTagsForResourceResponse$resourceTags` is NOT `@required`, so it is squarely one of the "member[s] the model leaves optional" the shared home is about, and `view.tags` is squarely "a list of entries beside a record".
* `GetCreditAllocationHistory` reports `failedMonths` as `Some(Vec::new())` on the same kind of optional member.

The defect is the shared home's (and the two citing comments') claim, not either handler's answer: `ListTagsForResource`'s empty list is stated in its own doc and pinned by an existing test, and `failedMonths: []` is pinned by a test with a stated reason, so neither response should move. What is wrong is that the crate's ONE place for this decision tells the next author of a projecting read that this service has a single, exceptionless reading, when it has two — which is exactly the drift that place exists to prevent. The fix is to state in `list_projection.rs` (and in the two comments that cite it as universal) which members take which reading, leaving every response and every existing test unchanged.

## Evidence

The universal claim, in the crate's one home for the rule — services/service-com-amazonaws-billing-awsbilling/src/state/list_projection.rs:6-19:
```
//! Several reads of this service hold a list of entries beside a record and
//! report it on a member the model leaves optional, and all of them report the
//! same thing about a record with nothing recorded in that list: the member is
//! ABSENT rather than an empty list, because "nothing recorded" is what an empty
//! stored list means and what an absent optional member says
...
//! Which members a read projects this way stays beside that read, next to the
//! modelled member they are reported on; what an empty stored list projects to
//! is this one computation, so no two reads can report an unrecorded list two
//! ways.
```

Repeated as universal by two handlers — src/ops/get_contract_information.rs:167-170:
```
        // "An empty or absent value indicates that no restrictions apply", so a
        // contract carrying none reports the member as absent — the one reading
        // of an unrecorded list every projection of this crate shares.
        contract_restrictions: crate::state::optional_list(contract.contract_restrictions.clone()),
```
...and src/ops/list_contractual_investment_attestations.rs:334-338:
```
            // "This value is present only when `attestationStatus` is
            // `REJECTED`": an attestation nothing has rejected records no
            // reason, and an unrecorded list is an absent member — the one
            // reading every projection of this crate shares.
            rejection_reasons: crate::state::optional_list(stored.rejection_reasons.clone()),
```

The projection that does NOT share it — src/ops/list_tags_for_resource.rs:211-220:
```
        Ok(ListTagsForResourceOutput {
            resource_tags: Some(
                view.tags
                    .iter()
                    .map(|(key, value)| ResourceTag {
                        key: key.clone(),
                        value: value.clone(),
                    })
                    .collect(),
            ),
        })
```
...with its own contradicting rule stated in the same file, src/ops/list_tags_for_resource.rs:10-11:
```
//! resource with `ResourceNotFoundException` (404). A taggable resource with no tags
//! answers an empty list.
```

That the member really is optional (so the shared home's scope covers it) — `smithy_query(query="operation", operation="ListTagsForResource")`: `resourceTags` carries no `required`, only `{"target": "ResourceTagList", "length": {"min": 0, "max": 200}}`; and `smithy_query(query="doc", shape="ListTagsForResourceResponse", member="resourceTags")` says only "A list of tag key value pairs that are associated with the resource."

A second counter-example to the universal, on another optional list member — src/ops/get_credit_allocation_history.rs:618-623:
```
            // Every requested month is answered from this emulator's own store,
            // so no month can fail to return data: `partialResults` is false and
            // `failedMonths` — "non-empty only when partialResults is true" — is
            // empty.
            partial_results: false,
            failed_months: Some(Vec::new()),
```

The shared helper the universal describes, and its four callers — src/state/list_projection.rs:23-29 (`optional_list`), called only from src/ops/list_contractual_investments.rs:317,326, src/ops/list_contractual_investment_attestations.rs:321,338, src/ops/get_credits.rs:318,326,339 and src/ops/get_contract_information.rs:170.

Test coverage that pins the responses as they are (so neither must move): tests/all/untag_resource.rs:33-50 reads the answer through `body["resourceTags"].as_array().unwrap_or_else(|| panic!("ListTagsForResource({arn}) answered no resourceTags: {body:?}"))` and the table row at tests/all/untag_resource.rs:113-117 ("every key the view carries") removes every tag, so the empty list must be PRESENT; tests/all/credit_allocation_history.rs:373-378 asserts `body["failedMonths"] == json!([])` with the stated reason "failedMonths is non-empty only when partialResults is true".

## Steps to Reproduce

1. Read services/service-com-amazonaws-billing-awsbilling/src/state/list_projection.rs:6-19 and note the claim that, of the reads that report a stored list on an optional modelled member, "all of them" report an unrecorded one as ABSENT, "so no two reads can report an unrecorded list two ways".
2. Read src/ops/get_contract_information.rs:167-170 and src/ops/list_contractual_investment_attestations.rs:334-338, which cite that as "the one reading ... every projection of this crate shares".
3. Confirm with smithy_query(query="operation", operation="ListTagsForResource") that `resourceTags` is an OPTIONAL output member targeting a 0..200 list — i.e. inside the scope the shared home claims to cover.
4. Read src/ops/list_tags_for_resource.rs:211-220: the handler builds `resource_tags: Some(...)` unconditionally, so a CUSTOM billing view with no tags answers `"resourceTags": []` — a PRESENT empty list — and src/ops/list_tags_for_resource.rs:10-11 states that as its own rule.
5. Read src/ops/get_credit_allocation_history.rs:618-623 for the second counter-example, `failed_months: Some(Vec::new())` on another optional list member.
6. Over the wire: CreateBillingView a CUSTOM view with no `resourceTags`, then call ListTagsForResource on its ARN — the answer carries `"resourceTags": []`, not an absent member, contradicting the shared home's universal while matching the handler's own doc and tests/all/untag_resource.rs:33-50.
