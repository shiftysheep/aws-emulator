Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bcm-pricing-calculator.create-workload-estimate-client-token-reused-with-other-name-rejected bcm-pricing-calculator.batch-create-workload-estimate-usage-reused-client-token-other-body-rejected bcm-pricing-calculator.create-workload-estimate-duplicate-name-rejected bcm-pricing-calculator.get-usage-lines-estimated-cost-totals-priced-lines-only bcm-pricing-calculator.usage-lines-estimated-cost-scales-with-amount bcm-pricing-calculator.usage-lines-estimated-cost-scales-with-amount-and-matches-workload-estimate bcm-pricing-calculator.batch-delete-workload-estimate-usage-unknown-id-is-ignored
Issue-Shape-Id: com.amazonaws.bcmpricingcalculator#AWSBCMPricingCalculator
Issue-Key: bcm-pricing-calculator.create-workload-estimate-client-token-reused-with-other-name-rejected|run#11|AssertionError|assert got == (
Issue-Key: bcm-pricing-calculator.batch-create-workload-estimate-usage-reused-client-token-other-body-rejected|run#15|AssertionError|assert got == ("ConflictException", _TOKEN_REUSED), (
Issue-Key: bcm-pricing-calculator.create-workload-estimate-duplicate-name-rejected|_refused_create#9|AssertionError|raise AssertionError(f"expected a refusal, but the create succeeded with {made!r}")
Issue-Key: bcm-pricing-calculator.get-usage-lines-estimated-cost-totals-priced-lines-only|run#13|AssertionError|assert got == (
Issue-Key: bcm-pricing-calculator.usage-lines-estimated-cost-scales-with-amount|run#23|AssertionError|assert (stray["errorCode"], stray["errorMessage"]) == ("BAD_REQUEST", NO_MATCH), (
Issue-Key: bcm-pricing-calculator.usage-lines-estimated-cost-scales-with-amount-and-matches-workload-estimate|run#12|AssertionError|assert (err["errorCode"], err["errorMessage"]) == (
Issue-Key: bcm-pricing-calculator.batch-delete-workload-estimate-usage-unknown-id-is-ignored|run#18|AssertionError|assert mixed["errors"] == [], f"deleting an added and a never-added id returned errors: {mixed['errors']!r}"
Issue-Finder-Service: com.amazonaws.bcmpricingcalculator#AWSBCMPricingCalculator
Issue-Trace-Services: com.amazonaws.bcmpricingcalculator#AWSBCMPricingCalculator
Issue-Commit: 95575a83040054b9aaf991f1bdac476cfbb5d186

# bcm-pricing-calculator: four fidelity defects — client-token conflict message, missing duplicate-name ConflictException, wrong per-line unpriceable error code/message, and BatchDelete reporting unknown ids

> _Note: this issue was identified against the code base at commit `95575a83040054b9aaf991f1bdac476cfbb5d186`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateWorkloadEstimate, BatchCreateWorkloadEstimateUsage, GetUsageLinesEstimatedCost, BatchDeleteWorkloadEstimateUsage

## Description
Four distinct root causes in the bcm-pricing-calculator emulator, all grounded in failing behavioral checks. Each must be closed before this issue is submitted. (A fifth failure, bcm-pricing-calculator.tag-resource-reserved-prefix-key-rejected, is already OWNED by 20261029T234207Z-bcm-pricing-calculator-tagresource-s-reserved-aws-prefix-validationexception-carries-an.md and is NOT part of this issue.)

=== Cause 1 of 4: the reused-client-token ConflictException carries an emulator-authored message ===
Failing checks: bcm-pricing-calculator.create-workload-estimate-client-token-reused-with-other-name-rejected, bcm-pricing-calculator.batch-create-workload-estimate-usage-reused-client-token-other-body-rejected
AWS: Smithy: CreateWorkloadEstimate.clientToken and BatchCreateWorkloadEstimateUsage.clientToken are @idempotencyToken members (ClientToken, @length 1-64, pattern ^[\u0021-\u007E]+$); both operations model ConflictException (errorKind client, httpError 409, required member `message`). Replaying a token with a DIFFERENT request body is refused with HTTP 409, error code ConflictException, and the message "The client token provided was used in a previous different request. Update the client token and try again." That message is entirely FIXED text for this error class — it has no variable parts: it names neither the token, nor the operation, nor the resource.
Emulator: returns ConflictException (code correct) but with its own wording. For CreateWorkloadEstimate: "this clientToken was already used for a different CreateWorkloadEstimate request". For BatchCreateWorkloadEstimateUsage: "this clientToken was already used for a different BatchCreateWorkloadEstimateUsage request". The emulator is interpolating the operation name into a message whose AWS form is constant.
Why: the error message is part of the contract. Clients and SDK retry/idempotency helpers that match on the documented text (and humans reading logs) see a message real AWS never emits, so token-reuse handling branches differently against the emulator than against AWS.
Fix: the shared idempotency/client-token conflict path used by the CreateWorkloadEstimate handler and the BatchCreateWorkloadEstimateUsage handler must emit the fixed AWS text instead of formatting the operation name into it. Both operations are one template, so fix it once in that shared refusal helper.

=== Cause 2 of 4: CreateWorkloadEstimate accepts a name the account already holds ===
Failing check: bcm-pricing-calculator.create-workload-estimate-duplicate-name-rejected
AWS: workload-estimate names are unique per account. A second CreateWorkloadEstimate under a name the account already holds is refused with HTTP 409 / ConflictException and the message "A WorkloadEstimate with the provided name already exists for this account. Update the name of your estimate and try again." (fixed text, no variable parts — it does not quote the name). Smithy: CreateWorkloadEstimate.name is required (WorkloadEstimateName, @length max 64, pattern ^[a-zA-Z0-9-]+$) and the operation models ConflictException (409). Once the holding estimate is deleted the same name is accepted again, so the constraint is over LIVE estimates only.
Emulator: the second create SUCCEEDS with HTTP 200 and returns a brand-new estimate under the duplicate name (status VALID), leaving two live estimates sharing one name. No refusal at all.
Why: a client that relies on name uniqueness — looking an estimate up by name via ListWorkloadEstimates with a NAME filter, or using create-under-a-fixed-name as a guard — silently gets duplicates on the emulator and a 409 on AWS. Code paths that handle the conflict are never exercised, and name-keyed lookups become ambiguous.
Fix: the CreateWorkloadEstimate handler's validation/state layer must check the account's live workload estimates for the requested name before inserting, and refuse with ConflictException / 409 and the message above; a name freed by DeleteWorkloadEstimate must become available again.

=== Cause 3 of 4: an unpriceable usage line is reported as NOT_FOUND with an emulator-authored message instead of BAD_REQUEST with AWS's text ===
Failing checks: bcm-pricing-calculator.get-usage-lines-estimated-cost-totals-priced-lines-only, bcm-pricing-calculator.usage-lines-estimated-cost-scales-with-amount, bcm-pricing-calculator.usage-lines-estimated-cost-scales-with-amount-and-matches-workload-estimate
AWS: GetUsageLinesEstimatedCost does not fail the request for a line it cannot price; it reports that line under `errors` as a GetUsageLinesEstimatedCostError. Smithy: GetUsageLinesEstimatedCostError requires key, serviceCode, usageType, operation, errorCode (enum GetUsageLinesEstimatedCostErrorCode: BAD_REQUEST | NOT_FOUND | CONFLICT | INTERNAL_SERVER_ERROR) and errorMessage. For a serviceCode/usageType/operation triple that matches no priced usage, AWS sets errorCode = BAD_REQUEST and errorMessage = "No matching usage found for the provided ServiceCode, UsageType, and Operation. Check your inputs and try again." — fixed text with NO variable parts: AWS deliberately does not interpolate the request's serviceCode/usageType/operation into the message (those values are already echoed in the error entry's own serviceCode/usageType/operation members).
Emulator: sets errorCode = NOT_FOUND (wrong enum value) and authors a message that interpolates the request values, e.g. "A price was not found for serviceCode AmazonEC2, usageType NoSuchUsageTypeForPricing and operation RunInstances. Check the usage line and try again." Observed across three different triples (AmazonEC2/NoSuchUsageTypeForPricing/RunInstances, AmazonEC2/sim2real-NoUsage/sim2real-NoOp, AmazonEC2/BoxUsage:zz9.nosuchsize/RunInstances), so it is the emulator's single unmatched-price template, not one recording's value. The echoed serviceCode/usageType/operation members and the key are correct; only errorCode and errorMessage diverge.
Why: a client classifying per-line failures on errorCode sees NOT_FOUND where AWS says BAD_REQUEST and so routes an un-pricable input into a retry/resource-missing branch instead of an input-correction branch; message matching fails too.
Fix: the GetUsageLinesEstimatedCost handler's pricing-lookup path, where it builds the per-line error entry — emit errorCode BAD_REQUEST and the fixed AWS message, stop formatting request values into the text.

=== Cause 4 of 4: BatchDeleteWorkloadEstimateUsage reports an error for an id the estimate never held ===
Failing check: bcm-pricing-calculator.batch-delete-workload-estimate-usage-unknown-id-is-ignored
AWS: BatchDeleteWorkloadEstimateUsage is idempotent (Smithy: @idempotent; input ids is a required list, @length 1-25, each a ResourceId UUID). Deleting a well-formed usage-line id the estimate never held — or one already deleted — is IGNORED: the response's `errors` list comes back EMPTY, and the ids that do exist are removed. `errors` carries BatchDeleteWorkloadEstimateUsageError entries (errorCode enum WorkloadEstimateUpdateUsageErrorCode) only for lines that genuinely failed to delete.
Emulator: for a batch mixing one real line id with one never-added UUID, it deletes the real line but returns an error entry for the unknown id: {"id": "<unknown uuid>", "errorCode": "NOT_FOUND", "errorMessage": "this workload estimate holds no usage line <id>"} — an emulator-authored message with the id interpolated, for an outcome AWS does not report at all.
Why: callers treat a non-empty `errors` list as a partial failure. Retry/reconciliation logic that re-sends a delete (the idempotent retry AWS explicitly supports) gets a spurious failure on every repeat against the emulator, and a mixed batch is reported as partially failed when AWS reports full success.
Fix: the BatchDeleteWorkloadEstimateUsage handler's state lookup — an id absent from the estimate's usage lines must be a no-op, not an error entry. Reserve `errors` for real deletion failures.

## Evidence
Suite: bcm-pricing-calculator 17/25 (68%), 8 failed, all mismatches (no errors/unloadable); the emulator is serving, so every failure below is a fidelity divergence.

Cause 1 — expected (code, message) vs got:
  CreateWorkloadEstimate: expected ('ConflictException', 'The client token provided was used in a previous different request. Update the client token and try again.'); got ('ConflictException', 'this clientToken was already used for a different CreateWorkloadEstimate request')
  BatchCreateWorkloadEstimateUsage (same token, usage amount changed 8.0 -> 16.0): expected ('ConflictException', 'The client token provided was used in a previous different request. Update the client token and try again.'); got ('ConflictException', 'this clientToken was already used for a different BatchCreateWorkloadEstimateUsage request')

Cause 2 — expected a refusal ('ConflictException', 'A WorkloadEstimate with the provided name already exists for this account. Update the name of your estimate and try again.'); got HTTP 200 and a new estimate, e.g. {'id': <uuid>, 'name': <the already-held name>, 'rateType': 'BEFORE_DISCOUNTS', 'status': 'VALID', 'totalCost': -0.0, 'costCurrency': 'USD', ResponseMetadata.HTTPStatusCode: 200} — two live estimates then share the one name. (ids/timestamps are per-run values, not requirements.)

Cause 3 — per-line error entry in GetUsageLinesEstimatedCost.errors:
  expected ('BAD_REQUEST', 'No matching usage found for the provided ServiceCode, UsageType, and Operation. Check your inputs and try again.')
  got ('NOT_FOUND', 'A price was not found for serviceCode AmazonEC2, usageType NoSuchUsageTypeForPricing and operation RunInstances. Check the usage line and try again.')
  got ('NOT_FOUND', 'A price was not found for serviceCode AmazonEC2, usageType sim2real-NoUsage and operation sim2real-NoOp. Check the usage line and try again.')
  got ('NOT_FOUND', 'A price was not found for serviceCode AmazonEC2, usageType BoxUsage:zz9.nosuchsize and operation RunInstances. Check the usage line and try again.')
  (three distinct triples -> one template; the wrong enum value NOT_FOUND is constant across all three)

Cause 4 — BatchDeleteWorkloadEstimateUsage(workloadEstimateId=<estimate>, ids=[<added line>, <never-added uuid>]):
  expected errors == []
  got errors == [{'id': '<never-added uuid>', 'errorMessage': 'this workload estimate holds no usage line <never-added uuid>', 'errorCode': 'NOT_FOUND'}]

## Steps to Reproduce
Cause 1a: CreateWorkloadEstimate(name=N, clientToken=T); then CreateWorkloadEstimate(name=N+'-b', clientToken=T) -> observe the ConflictException message.
Cause 1b: CreateWorkloadEstimate -> BatchCreateWorkloadEstimateUsage(workloadEstimateId=E, usage=[line amount 8.0], clientToken=T); replay with usage=[same line amount 16.0], clientToken=T -> observe the ConflictException message.
Cause 2: CreateWorkloadEstimate(name=N, clientToken=T1); CreateWorkloadEstimate(name=N, clientToken=T2) -> the second must be refused 409 ConflictException; the emulator returns 200. Then DeleteWorkloadEstimate the holder and re-create under N -> must be accepted again.
Cause 3: GetUsageLinesEstimatedCost(rateType='BEFORE_DISCOUNTS', usage=[{serviceCode:'AmazonEC2', usageType:'BoxUsage:t3.micro', operation:'RunInstances', key:'base', amount:24.0}, {serviceCode:'AmazonEC2', usageType:'NoSuchUsageTypeForPricing', operation:'RunInstances', key:'unknown', amount:5.0}]) -> inspect errors[0].errorCode and errorMessage.
Cause 4: CreateWorkloadEstimate; BatchCreateWorkloadEstimateUsage one priceable line (id U); BatchDeleteWorkloadEstimateUsage(ids=[U, <a fresh random UUID>]) -> inspect errors (must be []); then BatchDeleteWorkloadEstimateUsage(ids=[U]) again -> errors must still be [].

Replay the checks listed in trace_ids to confirm.
