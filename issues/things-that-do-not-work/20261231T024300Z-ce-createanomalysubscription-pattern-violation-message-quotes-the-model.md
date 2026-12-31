Issue-Source: trace-sweep-divergence
Issue-Trace: cost-explorer-subscription-threshold-cost-category-key
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cost-explorer-subscription-threshold-cost-category-key cost-explorer-subscription-threshold-product-attribute-values
Issue-Shape-Id: com.amazonaws.costexplorer#AWSInsightsIndexService
Issue-Key: ce|CreateAnomalySubscription|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.costexplorer#AWSInsightsIndexService
Issue-Trace-Services: com.amazonaws.costexplorer#AWSInsightsIndexService
Issue-Commit: d584c2cb85ad757410fb9d9efdc81202d8ee7943

# ce CreateAnomalySubscription pattern-violation message quotes the model's CostCategoryName regex instead of the regex Cost Explorer enforces (colon omitted)

> _Note: this issue was identified against the code base at commit `d584c2cb85ad757410fb9d9efdc81202d8ee7943`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAnomalySubscription

## Description
One cause, one fault: when CreateAnomalySubscription refuses a ThresholdExpression key that violates the cost-category key pattern, the emulator renders the regex straight out of the on-disk Smithy shape, while Cost Explorer reports a wider regex that also admits the colon character. The sentence is otherwise identical, so only the quoted pattern diverges.

Cause 1 of 1: the quoted regular expression in the ValidationException message is missing ':' from its character class.
AWS: Smithy (services/service-com-amazonaws-costexplorer-awsinsightsindexservice): CreateAnomalySubscription.AnomalySubscription -> AnomalySubscription.ThresholdExpression -> Expression; Expression.CostCategories -> CostCategoryValues.Key -> CostCategoryName (@length 1..50, @pattern ^(?! )[\p{L}\p{N}\p{Z}-_]*(?<! )$), and Expression.ProductAttributes -> ProductAttributeValues reached the same way. CreateAnomalySubscription declares NO ValidationException in the model (its modeled errors are LimitExceededException and UnknownMonitorException), so the refusal is framework-level and its wording is recorded behavior only. The recording shows Cost Explorer answering 400 with __type ValidationException and the sentence "1 validation error detected: Value '<value>' at '<member path>' failed to satisfy constraint: Member must satisfy regular expression pattern: ^(?! )[\p{L}\p{N}\p{Z}-_:]*(?<! )$" - i.e. the service enforces and reports a character class that ALSO contains ':', which the checked-in model shape does not carry. Fixed text of the message: "1 validation error detected: Value '", "' at '", "' failed to satisfy constraint: Member must satisfy regular expression pattern: " and the regex literal itself. Variable parts taken from the request: the rejected value (recorded as 'probe!key') and the member path (recorded as 'anomalySubscription.thresholdExpression.costCategories.key'; the product-attribute fixture supplies the corresponding productAttributes path) - neither recorded value is part of the requirement.
Emulator: answers the same 400/ValidationException and the same leading clause, but ends the sentence with the model's narrower regex "^(?! )[\p{L}\p{N}\p{Z}-_]*(?<! )$" (no ':'). Because the emulator validates against that narrower class too, a key that legitimately contains ':' would additionally be refused outright where AWS accepts it.
Why: a client that matches, logs or re-surfaces the constraint text sees a pattern that disagrees with the service's documented/enforced one, and any client whose cost-category or product-attribute keys contain ':' (a character AWS admits) is refused a subscription AWS creates - so threshold-expression subscriptions built from such keys cannot be provisioned against the emulator.
Fix: CreateAnomalySubscription's request validation for the ThresholdExpression Expression members (and the pattern literal it renders into the framework ValidationException sentence) - the enforced/reported character class must include ':'.
Traces: cost-explorer-subscription-threshold-cost-category-key#task#3 (cluster of 4; also #task#4, #task#5 and cost-explorer-subscription-threshold-product-attribute-values#task#3).

Related but NOT covering this: open issue 20261229T143141Z-ce-cost-explorer-query-validation-is-replaced-by-generic.md covers GetCostAndUsage/GetCostCategories query-validation wording; it does not carry this fixture/step and does not concern the quoted regex on CreateAnomalySubscription.

## Evidence
Fixture cost-explorer-subscription-threshold-cost-category-key step task#3, CreateAnomalySubscription, status 400 expected and got, $.message value_mismatch:
  expected: "1 validation error detected: Value 'probe!key' at 'anomalySubscription.thresholdExpression.costCategories.key' failed to satisfy constraint: Member must satisfy regular expression pattern: ^(?! )[\\p{L}\\p{N}\\p{Z}-_:]*(?<! )$"
  actual:   "1 validation error detected: Value 'probe!key' at 'anomalySubscription.thresholdExpression.costCategories.key' failed to satisfy constraint: Member must satisfy regular expression pattern: ^(?! )[\\p{L}\\p{N}\\p{Z}-_]*(?<! )$"
The only textual difference is the ':' inside the character class. Cluster key service=ce|CreateAnomalySubscription|status=400->400|keys=$.message, 4 affected steps: cost-explorer-subscription-threshold-cost-category-key#task#3, #task#4, #task#5 and cost-explorer-subscription-threshold-product-attribute-values#task#3.

Model evidence (smithy_query): CreateAnomalySubscription errors = LimitExceededException (400), UnknownMonitorException (404) - no ValidationException; CostCategoryName = string @length 1..50 @pattern ^(?! )[\p{L}\p{N}\p{Z}-_]*(?<! )$, i.e. the narrower class the emulator echoes.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1.
2. Replay fixture cost-explorer-subscription-threshold-cost-category-key step task#3: CreateAnomalySubscription with AnomalySubscription.ThresholdExpression.CostCategories.Key set to a value containing a character outside the key pattern (recorded: 'probe!key').
3. Compare $.message with the recorded sentence: the trailing regex must be ^(?! )[\p{L}\p{N}\p{Z}-_:]*(?<! )$ (colon inside the class); the emulator emits ^(?! )[\p{L}\p{N}\p{Z}-_]*(?<! )$.
4. Repeat for #task#4, #task#5 and cost-explorer-subscription-threshold-product-attribute-values#task#3 (same sentence via the ProductAttributes path).
5. Additionally, send a key that contains ':' and is otherwise valid: AWS accepts it; the emulator refuses it with the same pattern violation.
