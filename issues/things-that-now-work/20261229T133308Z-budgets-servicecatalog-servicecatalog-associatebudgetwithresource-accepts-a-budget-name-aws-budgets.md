Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: budgets__servicecatalog.associate-budget-absent-from-budgets-rejected
Issue-Key: budgets__servicecatalog.associate-budget-absent-from-budgets-rejected|_refused#17|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {answer!r}")
Issue-Finder-Service: com.amazonaws.budgets#AWSBudgetServiceGateway
Issue-Trace-Services: com.amazonaws.budgets#AWSBudgetServiceGateway com.amazonaws.servicecatalog#AWS242ServiceCatalogService
Issue-Commit: a5a1ceb100279bb4617592d0b000b6eba1ff2a95

# servicecatalog: AssociateBudgetWithResource accepts a budget name AWS Budgets does not hold, returning 200 instead of ResourceNotFoundException

> _Note: this issue was identified against the code base at commit `a5a1ceb100279bb4617592d0b000b6eba1ff2a95`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AssociateBudgetWithResource

## Description
Cause 1 of 1: Service Catalog does not look the budget up in AWS Budgets before recording an association, so associating a budget name that AWS Budgets does not hold succeeds instead of being refused.

AWS: Smithy (com.amazonaws.servicecatalog) — AssociateBudgetWithResource(BudgetName @length(1,100) required, ResourceId @length(1,100) pattern ^[a-zA-Z0-9_\\-]*$ required) returns an empty output and models ResourceNotFoundException (client, HTTP 400) among its errors. The refusal wording is recorded behavior only: when the named budget does not exist in AWS Budgets for the caller's account, Service Catalog refuses the call with HTTP 400, error code `ResourceNotFoundException`, and the message
  Unable to get budget: <BudgetName> - the budget doesn't exist.
Fixed text of that template: "Unable to get budget: " and " - the budget doesn't exist."; the only variable part is the BudgetName copied verbatim from the request. Nothing is recorded: the portfolio's ListBudgetsForResource stays empty and DescribePortfolio reports no Budgets.

Emulator: the identical call returns HTTP 200 with an empty JSON body ({}), i.e. the association is accepted for a budget name that no DescribeBudget would resolve. The emulator never consults Budgets state for the account; the positive arms of the check (associating a budget that does exist, and listing it back) pass, so the gap is purely the missing existence check and its refusal.

Why: a client relying on Service Catalog to validate the cross-service reference gets a portfolio carrying an association to a budget that does not exist — a dangling reference AWS makes impossible — and loses the error that tells it the budget name was wrong or not yet created (typo, wrong account, create-ordering bug). Negative-path code that expects ResourceNotFoundException never fires, and the subsequent ListBudgetsForResource/DescribePortfolio reads report a budget that cannot be resolved.

Fix: the servicecatalog AssociateBudgetWithResource handler — it must resolve BudgetName against the AWS Budgets state for the caller's account before mutating portfolio state, and return ResourceNotFoundException with the message above (leaving the resource's budget list untouched) when it does not resolve.

Traces: budgets__servicecatalog.associate-budget-absent-from-budgets-rejected (mismatch; the refusal helper reports the 200 response the emulator returned where a ClientError was expected).

## Evidence
Check budgets__servicecatalog.associate-budget-absent-from-budgets-rejected, line 121 via _refused() at line 51:
  AssertionError: the call was expected to be refused but returned {'ResponseMetadata': {'HTTPStatusCode': 200, 'HTTPHeaders': {'content-type': 'application/x-amz-json-1.1', 'content-length': '2', ...}, 'RetryAttempts': 0}}
Expected (code, message):
  ("ResourceNotFoundException", "Unable to get budget: <BudgetName> - the budget doesn't exist.")  [HTTP 400]
Actual: HTTP 200, empty body (content-length 2 == "{}"), association recorded.
The check's positive control passed first — a budget created in AWS Budgets and confirmed visible via DescribeBudget associated to a twin portfolio and read back through ListBudgetsForResource — so the failure is specific to the nonexistent-budget arm. The per-run budget name in the recorded message is a value from the request, not part of the template.

## Steps to Reproduce
1. servicecatalog.CreatePortfolio(DisplayName=<name>, ProviderName='cost-office', IdempotencyToken=<uuid>) -> port-XXXX.
2. Choose a budget name that was never created in AWS Budgets for the account (budgets.DescribeBudget on it answers NotFoundException).
3. servicecatalog.AssociateBudgetWithResource(BudgetName=<that absent name>, ResourceId=<portfolio id>).
4. Expected: ClientError with HTTP 400, Code 'ResourceNotFoundException', Message "Unable to get budget: <that name> - the budget doesn't exist.", and no association recorded. Observed: HTTP 200 with an empty body.
5. servicecatalog.ListBudgetsForResource(ResourceId=<portfolio id>) and DescribePortfolio(Id=<portfolio id>) — AWS reports no budgets; the emulator records the association made in step 3.
