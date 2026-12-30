Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: budgets.budget-action-iam-roles-over-100-rejected
Issue-Shape-Id: com.amazonaws.budgets#AWSBudgetServiceGateway
Issue-Key: budgets.budget-action-iam-roles-over-100-rejected|run#22|AssertionError|assert got == ("ValidationException", _OVER_MESSAGE), f"101 roles answered {got!r}"
Issue-Finder-Service: com.amazonaws.budgets#AWSBudgetServiceGateway
Issue-Trace-Services: com.amazonaws.budgets#AWSBudgetServiceGateway
Issue-Commit: a5a1ceb100279bb4617592d0b000b6eba1ff2a95

# budgets: CreateBudgetAction's roles length-constraint message injects a "'101 items'" value where AWS prints no value at all

> _Note: this issue was identified against the code base at commit `a5a1ceb100279bb4617592d0b000b6eba1ff2a95`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateBudgetAction

## Description
Cause 1 of 1: the ValidationException message the emulator serves for an over-length Definition.IamActionDefinition.Roles list is not AWS's wording — it renders the offending collection as a synthetic value token ("'101 items'") in the "Value ... at '<path>'" clause, where AWS emits the clause with no value at all for this constraint class.

AWS: Smithy (com.amazonaws.budgets) — CreateBudgetAction.Definition -> IamActionDefinition.Roles targets the list shape `Roles` with @length(min 1, max 100); its member `Role` is @length(1,576) with pattern ^([\u0021-\u007F]+\u002F)?[\w+=,.@-]+$. The model also documents "A list of roles to be attached. There must be at least one role." The model does not state the refusal wording, so the message itself is recorded behavior only: AWS refuses a 101-element Roles list with HTTP 400, error code `ValidationException`, and the message
  1 validation error detected: Value at 'definition.iamActionDefinition.roles' failed to satisfy constraint: Member must have length less than or equal to 100
Fixed text of that template: "<N> validation error(s) detected: Value at '", "' failed to satisfy constraint: Member must have length less than or equal to ". Variable parts taken from the request and the model: the error count, the lowerCamel input member path of the violating member ('definition.iamActionDefinition.roles'), and the modeled maximum (100). For a list-length violation AWS prints NO value between "Value" and "at" — the request's list is not echoed in any form.

Emulator: the same status and code, but the message is
  1 validation error detected: Value '101 items' at 'definition.iamActionDefinition.roles' failed to satisfy constraint: Member must have length less than or equal to 100
i.e. it inserts a quoted item-count rendering of the list ('<n> items') into the value slot that AWS leaves empty. Everything else in the refusal (400 / ValidationException / the member path / the limit) matches, and the positive arm of the check (100 roles accepted, stored and read back with Status STANDBY) passes, so only the message rendering diverges.

Why: a client asserting on the validation message — the common pattern of matching the documented "Value at '<member>' failed to satisfy constraint" text, or surfacing it to a user — sees a message AWS never produces, and the "<n> items" placeholder leaks an internal rendering of collection arguments. Any consumer parsing the value slot out of the message gets a count where AWS gives nothing.

Fix: the shared constraint-validation message formatter used by the budgets CreateBudgetAction handler's input validation (the path that renders @length violations on list-typed members). The value slot must be omitted for collection-length violations rather than filled with an item count; the member path and the limit are already correct. Note a sibling symptom already filed against another service, 20261229T120216Z-...-servicecatalog-provisionproduct-s-notificationarns-length-constraint-message-renders.md (ProvisionProduct NotificationArns renders "6 items"); that issue does not cover this one — it is a different service, operation and expected rendering — but a fixer should expect a shared formatter behind both.

Traces: budgets.budget-action-iam-roles-over-100-rejected (mismatch; the assertion reports the emulator's full message against the expected one).

## Evidence
Check budgets.budget-action-iam-roles-over-100-rejected, assertion at line 181:
  assert got == ("ValidationException", _OVER_MESSAGE)
Expected (code, message):
  ("ValidationException", "1 validation error detected: Value at 'definition.iamActionDefinition.roles' failed to satisfy constraint: Member must have length less than or equal to 100")
Actual from the emulator:
  ('ValidationException', "1 validation error detected: Value '101 items' at 'definition.iamActionDefinition.roles' failed to satisfy constraint: Member must have length less than or equal to 100")
Difference: the literal fragment " '101 items' " ... the emulator writes "Value '<n> items' at '<path>'", AWS writes "Value at '<path>'". Status (400) and code (ValidationException) agree. The 100-role control arm of the same check passed: the action was created, DescribeBudgetAction returned all 100 role names and Status == 'STANDBY'.

## Steps to Reproduce
1. budgets.CreateBudget(AccountId=<account>, Budget={BudgetName=<name>, BudgetType=COST, TimeUnit=MONTHLY, BudgetLimit={Amount=1000000, Unit=USD}}).
2. Create an IAM policy and an execution role assumable by budgets.amazonaws.com.
3. budgets.CreateBudgetAction(AccountId=<account>, BudgetName=<name>, NotificationType=ACTUAL, ActionType=APPLY_IAM_POLICY, ActionThreshold={ActionThresholdValue=90.0, ActionThresholdType=PERCENTAGE}, Definition={IamActionDefinition={PolicyArn=<policy>, Roles=[<101 distinct role names>]}}, ExecutionRoleArn=<role>, ApprovalModel=MANUAL, Subscribers=[{SubscriptionType=EMAIL, Address=budget-actions@example.com}]).
4. Read the ClientError's Code and Message. Expected code ValidationException with the message "1 validation error detected: Value at 'definition.iamActionDefinition.roles' failed to satisfy constraint: Member must have length less than or equal to 100"; the emulator inserts "'101 items'" after "Value".
