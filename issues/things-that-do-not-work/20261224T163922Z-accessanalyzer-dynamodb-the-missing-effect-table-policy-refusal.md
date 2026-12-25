Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: accessanalyzer__dynamodb.statement-without-effect-flagged-and-refused-as-table-policy-rejected
Issue-Key: accessanalyzer__dynamodb.statement-without-effect-flagged-and-refused-as-table-policy-rejected|run#16|AssertionError|assert got == ("ValidationException", "One or more parameter values were invalid: "
Issue-Finder-Service: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Trace-Services: com.amazonaws.accessanalyzer#AccessAnalyzer com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Commit: e64faf43ad29f361fe52acbaefedcf3d5c3b4045

# accessanalyzer__dynamodb: the missing-Effect table policy refusal carries emulator-authored wording instead of AWS's invalid-policy-document message

> _Note: this issue was identified against the code base at commit `e64faf43ad29f361fe52acbaefedcf3d5c3b4045`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutResourcePolicy

## Description
THIS BUNDLE CONTAINS 1 CAUSE. It must be closed before this issue is submitted; the failing check id is named with it.

Cause 1 of 1: DynamoDB PutResourcePolicy refuses a resource policy whose statement omits Effect with the right error code but a message the emulator authored itself.
Failing check ids: accessanalyzer__dynamodb.statement-without-effect-flagged-and-refused-as-table-policy-rejected.
AWS: Smithy PutResourcePolicy takes ResourceArn and Policy (ResourcePolicy, required) and models LimitExceededException, PolicyNotFoundException, ResourceInUseException, ResourceNotFoundException, InternalServerError and InvalidEndpointException — a malformed policy document is not one of them, so it is reported with DynamoDB's common ValidationException at HTTP 400. Recorded behavior for that class: the refusal message is "One or more parameter values were invalid: Invalid policy document: Missing required field Effect". The whole sentence is fixed text for this class: the leading "One or more parameter values were invalid: " clause is DynamoDB's standard parameter-validation preamble and "Invalid policy document: Missing required field <field>" names the IAM policy element the submitted document omits (here Effect, taken from the request's document). The same check confirms Access Analyzer's view of the same document — ValidatePolicy returns exactly one ERROR finding with issueCode MISSING_EFFECT — and that part of the check passes; only DynamoDB's refusal wording diverges.
Emulator: PutResourcePolicy answers ValidationException (code and status correct) with the message "Each Statement must carry an Effect of Allow or Deny" — a sentence AWS never emits, with neither the parameter-validation preamble nor the "Invalid policy document: Missing required field <field>" clause that names the offending element.
Why: the error message is the only place the refusal says WHICH policy element is wrong. A client (or an operator reading a CI log) that matches on AWS's wording, or that parses out the named field to point a user at the statement to repair, gets nothing it can use; and a policy linter that treats unknown wording as an unexpected service fault reports the wrong defect to the user.
Fix: the policy-document validation in DynamoDB's PutResourcePolicy handler — the refusal message built for a statement that is missing a required element. The error class (ValidationException, 400) is already right; only the message text has to be the service's.
Traces: accessanalyzer__dynamodb.statement-without-effect-flagged-and-refused-as-table-policy-rejected. Related already-open issue 20261127T121250Z-accessanalyzer-validatepolicy-dynamodb-finding-details-wording.md covers ValidatePolicy findingDetails wording for other DynamoDB table-policy findings and does not carry this check id or this operation; the fixed issue 20261108T051530Z-dynamodb-6-net-new-resource-policy-causes-putresourcepolicy.md covered four other emulator-authored resource-policy refusal messages but not this one.

## Evidence
Behavioral suite replay. Check accessanalyzer__dynamodb.statement-without-effect-flagged-and-refused-as-table-policy-rejected, at the PutResourcePolicy step:

AssertionError: attaching a statement without Effect should be refused; got ('ValidationException', 'Each Statement must carry an Effect of Allow or Deny')

Expected (code, message): ('ValidationException', 'One or more parameter values were invalid: Invalid policy document: Missing required field Effect').
Got (code, message): ('ValidationException', 'Each Statement must carry an Effect of Allow or Deny').

The preceding ValidatePolicy assertions passed: the same document draws exactly [('ERROR', 'MISSING_EFFECT', 'Add an Effect element to the policy statement with a value of Allow or Deny.')] and the same statement with Effect Allow draws no finding. The table name, ARN and account in the request are per-run values and are not part of the expected message.

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. CreateTable with BillingMode PAY_PER_REQUEST and a single HASH key, wait for ACTIVE, and read its TableArn.
3. Call dynamodb PutResourcePolicy on that ARN with a policy document whose single statement carries Sid/Principal/Action/Resource but no Effect, e.g. {"Version":"2012-10-17","Statement":[{"Sid":"OwnAccountReads","Principal":{"AWS":"arn:aws:iam::<account>:root"},"Action":"dynamodb:GetItem","Resource":"<table arn>"}]}.
4. Observe the error code and message: the code is ValidationException as AWS gives, but the message is 'Each Statement must carry an Effect of Allow or Deny' instead of 'One or more parameter values were invalid: Invalid policy document: Missing required field Effect'.
5. Or replay the check id in trace_ids.
