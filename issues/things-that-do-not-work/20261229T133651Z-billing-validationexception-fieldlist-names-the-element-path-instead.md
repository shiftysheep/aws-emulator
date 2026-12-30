Issue-Source: trace-sweep-divergence
Issue-Trace: billing-create-billing-view-cost-category-value-length-rejected
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: billing-create-billing-view-cost-category-value-length-rejected billing-create-billing-view-dimension-value-charset-and-length billing-get-billing-preferences-filter-value-charset-rejected billing-get-billing-preferences-filter-value-length-bound-rejected billing-get-billing-preferences-unlisted-feature-rejected billing-untag-resource-key-length-and-foreign-arn-refused billing-untag-resource-tag-key-length-bound-rejected billing-update-billing-preferences-unlisted-feature-rejected
Issue-Shape-Id: com.amazonaws.billing#AWSBilling
Issue-Key: billing|CreateBillingView|4xx->4xx|$.fieldList[*]
Issue-Key: billing|CreateBillingView|4xx->4xx|$.message
Issue-Key: billing|GetBillingPreferences|4xx->4xx|$.fieldList[*]
Issue-Key: billing|GetBillingPreferences|4xx->4xx|$.message
Issue-Key: billing|GetBillingPreferences|4xx->4xx|$.fieldList[*].message
Issue-Key: billing|GetBillingPreferences|4xx->4xx|$.fieldList[*].name
Issue-Key: billing|UntagResource|4xx->4xx|$.fieldList[*]
Issue-Key: billing|UntagResource|4xx->4xx|$.message
Issue-Key: billing|UpdateBillingPreferences|4xx->4xx|$.fieldList[*].message
Issue-Key: billing|UpdateBillingPreferences|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.billing#AWSBilling
Issue-Trace-Services: com.amazonaws.billing#AWSBilling
Issue-Commit: a5a1ceb100279bb4617592d0b000b6eba1ff2a95

# billing ValidationException fieldList names the element path instead of the collection and lists constraints singly

> _Note: this issue was identified against the code base at commit `a5a1ceb100279bb4617592d0b000b6eba1ff2a95`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateBillingView

## Description
FIVE net-new causes, all one shared fault in how the billing crate renders a constraint violation into ValidationException.message and ValidationException.fieldList. The status (400) and the error code (ValidationException) are right in every one of these; the TEXT of the refusal is wrong. AWS renders a member-constraint violation with (a) the name of the CONSTRAINED COLLECTION, not the path of the offending element, and (b) ONE field entry per collection whose message enumerates the member's WHOLE constraint set as a bracketed clause list, not one entry per individual constraint. The emulator instead names the element it walked to and emits one entry per constraint predicate it happened to fail.

Shared message template AWS uses here: "<N> validation error(s) detected: Value <redacted-or-value> at '<fieldName>' failed to satisfy constraint: <constraint clause>". Its FIXED text is "validation error detected: Value ", " at '", "' failed to satisfy constraint: ", the pluralisation of "error"/"errors" against N, and the "; " joiner between violations. Its VARIABLE parts are N (the count of violations), <fieldName> (the member path taken from the request), and the constraint clause (taken from the member's modelled constraints). For a collection member with more than one constraint the clause is the composite form "Member must satisfy constraint: [<clause>, <clause>, ...]" with the inner clauses in the member's modelled order; for an enum member it is "Member must satisfy enum value set: [<values>]". fieldList carries one ValidationExceptionField per violation whose `name` equals the <fieldName> in the message and whose `message` is the "Value <redacted> failed to satisfy constraint: <clause>" tail.

Cause 1 of 5 — CreateBillingView, dataFilterExpression.costCategories.values.
AWS: Smithy com.amazonaws.billing#CostCategoryValues$values is the constrained member; the recorded refusal names the collection 'dataFilterExpression.costCategories.values' and carries ONE fieldList entry whose message is "Value [redacted] failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 1024, Member must have length greater than or equal to 0, Member must satisfy regular expression pattern: [\S\s]*]", with message "1 validation error detected: Value at 'dataFilterExpression.costCategories.values' failed to satisfy constraint: Member must satisfy constraint: [...]". The three inner clauses and the index-free field name are the requirement; the particular over-long value is not.
Emulator: names the walked element 'dataFilterExpression.costCategories.values.2.member' and emits only the single clause it tripped, "Member must have length less than or equal to 1024", both in fieldList[0] and in message.
Why: a client that keys off fieldList[].name to point the user at the offending INPUT FIELD gets a synthetic '.N.member' path that matches nothing in its request model, and a client that renders the constraint to the user is told only one of the three rules the value must satisfy.
Fix: the CreateBillingView validation path's ValidationException construction (collection-member constraint rendering), shared with the other causes below.
Traces: billing-create-billing-view-cost-category-value-length-rejected#task#2 (cluster representative), also billing-create-billing-view-dimension-value-charset-and-length#task#3.

Cause 2 of 5 — GetBillingPreferences, filters.1.member.value (charset).
AWS: Smithy com.amazonaws.billing#BillingFeatureFilter$value (target BillingFeatureFilterValues, @length min 1 max 10, member constrained @length 1..100 and @pattern [a-zA-Z0-9-/]+). Recorded refusal names 'filters.1.member.value' with the composite clause "Member must satisfy constraint: [Member must have length less than or equal to 100, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: [a-zA-Z0-9-/]+]".
Emulator: names 'filters.1.member.value.1.member' and emits only "Member must satisfy regular expression pattern: [a-zA-Z0-9-/]+".
Why: same as cause 1 — the reported field path descends one level past the field the caller sent.
Fix: the GetBillingPreferences filter validation path.
Traces: billing-get-billing-preferences-filter-value-charset-rejected#task#1 (cluster representative), also billing-get-billing-preferences-filter-value-length-bound-rejected#task#2, billing-get-billing-preferences-unlisted-feature-rejected#task#1 and #task#2.

Cause 3 of 5 — GetBillingPreferences, filters.1.member.value (length bound) is reported as TWO violations.
AWS: one violation per constrained COLLECTION, so N is 1 and the single clause is the composite set above.
Emulator: answers "2 validation errors detected: Value at 'filters.1.member.value.1.member' failed to satisfy constraint: Member must have length greater than or equal to 1; Value at 'filters.1.member.value.1.member' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z0-9-/]+" with two fieldList entries.
Why: the violation COUNT a client displays or logs is inflated, and a client that iterates fieldList sees the same field twice.
Fix: the GetBillingPreferences filter validation path — collapse a member's constraint predicates into one composite violation rather than fanning them out.
Traces: billing-get-billing-preferences-filter-value-length-bound-rejected#task#3.

Cause 4 of 5 — UntagResource, resourceTagKeys.
AWS: Smithy com.amazonaws.billing#ResourceTagKeyList (@length 0..200, member ResourceTagKey @length 1..128). Recorded refusal names the collection 'resourceTagKeys' with the composite clause "Member must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1]".
Emulator: names 'resourceTagKeys.1.member' with the single clause "Member must have length less than or equal to 128".
Why: same as cause 1.
Fix: the UntagResource validation path.
Traces: billing-untag-resource-key-length-and-foreign-arn-refused#task#1 (cluster representative), also billing-untag-resource-tag-key-length-bound-rejected#task#2 and #task#3.

Cause 5 of 5 — UpdateBillingPreferences, the `feature` enum value set is listed in the WRONG ORDER.
AWS: the recorded refusal enumerates the set as [CREDIT_PREFERENCE_OPTIONS, RI_SHARING_HISTORY, CREDIT_SHARING_HISTORY, RI_SHARING, CREDIT_SHARING, BENEFIT_LEVEL_SHARING, BILLING_ALERTS, CREDIT_LEVEL_SHARING]. This is recorded behavior only for the ORDER: the service's enum-set rendering is not the model's declaration order.
Emulator: enumerates Smithy com.amazonaws.billing#BillingFeature in its declared order, [RI_SHARING, RI_SHARING_HISTORY, CREDIT_SHARING, CREDIT_SHARING_HISTORY, CREDIT_LEVEL_SHARING, BILLING_ALERTS, CREDIT_PREFERENCE_OPTIONS, BENEFIT_LEVEL_SHARING], in both fieldList[0].message and message.
Why: the enum value set is part of the fixed error text for this error class, so a client (or test) comparing the refusal sentence against AWS's sees a mismatch on every out-of-enum feature. The members of the set are the requirement AND so is the order AWS prints them in.
Fix: the UpdateBillingPreferences validation path's enum-set rendering (the ordering the service publishes, not the model's declaration order).
Traces: billing-update-billing-preferences-unlisted-feature-rejected#task#1.

No open billing issue carries any of these replay keys; the nearest open items (20261226T100354Z-billing-createbillingview-validation--r3, the billing-getbillingpreferences wrong-behavior items) are about gates and ordering, not about the rendered constraint text.

## Evidence
Replay of simparity-wire-aws-v1 (77 fixtures, 212 steps, 174 passed, 38 mismatched, score 82.1%). All five clusters are verdict=mismatch with expected_status 400 == actual_status 400 — only the body text diverges.

Cause 1 (service=billing|CreateBillingView|status=400->400|keys=$.fieldList[0],$.message):
  expected $.fieldList[0] = {"name": "dataFilterExpression.costCategories.values", "message": "Value [redacted] failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 1024, Member must have length greater than or equal to 0, Member must satisfy regular expression pattern: [\\S\\s]*]"}
  actual   $.fieldList[0] = {"name": "dataFilterExpression.costCategories.values.2.member", "message": "Value [redacted] failed to satisfy constraint: Member must have length less than or equal to 1024"}
  expected $.message = "1 validation error detected: Value at 'dataFilterExpression.costCategories.values' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 1024, Member must have length greater than or equal to 0, Member must satisfy regular expression pattern: [\\S\\s]*]"
  actual   $.message = "1 validation error detected: Value at 'dataFilterExpression.costCategories.values.2.member' failed to satisfy constraint: Member must have length less than or equal to 1024"
  affected_count 2.

Cause 2 (service=billing|GetBillingPreferences|status=400->400|keys=$.fieldList[0],$.message):
  expected name "filters.1.member.value", message clause "Member must satisfy constraint: [Member must have length less than or equal to 100, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: [a-zA-Z0-9-/]+]"
  actual   name "filters.1.member.value.1.member", message clause "Member must satisfy regular expression pattern: [a-zA-Z0-9-/]+"
  affected_count 4.

Cause 3 (keys=$.fieldList[0].message,$.fieldList[0].name,$.fieldList[1],$.message):
  expected $.message = "1 validation error detected: Value at 'filters.1.member.value' failed to satisfy constraint: Member must satisfy constraint: [...]" with ONE fieldList entry
  actual   $.message = "2 validation errors detected: Value at 'filters.1.member.value.1.member' failed to satisfy constraint: Member must have length greater than or equal to 1; Value at 'filters.1.member.value.1.member' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z0-9-/]+", with an EXTRA $.fieldList[1].

Cause 4 (service=billing|UntagResource|status=400->400|keys=$.fieldList[0],$.message):
  expected name "resourceTagKeys", clause "Member must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1]"
  actual   name "resourceTagKeys.1.member", clause "Member must have length less than or equal to 128"
  affected_count 3.

Cause 5 (service=billing|UpdateBillingPreferences|status=400->400|keys=$.fieldList[0].message,$.message):
  expected enum set [CREDIT_PREFERENCE_OPTIONS, RI_SHARING_HISTORY, CREDIT_SHARING_HISTORY, RI_SHARING, CREDIT_SHARING, BENEFIT_LEVEL_SHARING, BILLING_ALERTS, CREDIT_LEVEL_SHARING]
  actual   enum set [RI_SHARING, RI_SHARING_HISTORY, CREDIT_SHARING, CREDIT_SHARING_HISTORY, CREDIT_LEVEL_SHARING, BILLING_ALERTS, CREDIT_PREFERENCE_OPTIONS, BENEFIT_LEVEL_SHARING]

Model citations: smithy_query on services/service-com-amazonaws-billing-awsbilling/smithy-model/com-amazonaws-billing-awsbilling.json — CostCategoryValues$values (@length 1..200), BillingFeatureFilter$value (@length 1..10), ResourceTagKeyList (@length 0..200, member @length 1..128), BillingFeature enum values in declared order, ValidationExceptionField{name:FieldName @length max 100, message:ErrorMessage @length max 1024}.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay the simparity-wire-aws-v1 wire corpus.
3. Cause 1: fixture billing-create-billing-view-cost-category-value-length-rejected, step task#2 — CreateBillingView with a dataFilterExpression.costCategories.values element longer than 1024 chars. Compare $.fieldList[0].name and $.message against the recording.
4. Cause 2: fixture billing-get-billing-preferences-filter-value-charset-rejected, step task#1 — GetBillingPreferences with an off-charset filters[].value element.
5. Cause 3: fixture billing-get-billing-preferences-filter-value-length-bound-rejected, step task#3 — a filters[].value element violating both the length floor and the pattern; expect ONE composite violation, observe two.
6. Cause 4: fixture billing-untag-resource-key-length-and-foreign-arn-refused, step task#1 — UntagResource with a resourceTagKeys element longer than 128 chars.
7. Cause 5: fixture billing-update-billing-preferences-unlisted-feature-rejected, step task#1 — UpdateBillingPreferences with a `feature` outside BillingFeature; compare the enum value set ordering in $.message.
