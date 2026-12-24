Issue-Severity: LOW
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: accessanalyzer__dynamodb.statement-without-effect-flagged-and-refused-as-table-policy-rejected
Issue-Key: accessanalyzer__dynamodb.statement-without-effect-flagged-and-refused-as-table-policy-rejected|run#12|AssertionError|assert flagged == [("ERROR", "MISSING_EFFECT", _EFFECT_ADVICE)], (
Issue-Finder-Service: com.amazonaws.accessanalyzer#AccessAnalyzer
Issue-Trace-Services: com.amazonaws.accessanalyzer#AccessAnalyzer com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Commit: bc8b625f1f3b1b063daeb9945a737bde908b5219

# accessanalyzer ValidatePolicy reports MISSING_EFFECT with its own wording instead of the service's findingDetails sentence

> _Note: this issue was identified against the code base at commit `bc8b625f1f3b1b063daeb9945a737bde908b5219`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ValidatePolicy

## Description
Cause 1 of 1: the MISSING_EFFECT finding's findingDetails text is not the service's.
Operation: ValidatePolicy (POST /policy/validation) with policyType=RESOURCE_POLICY and validatePolicyResourceType=AWS::DynamoDB::Table.
AWS: recorded behavior only for the sentence (the Smithy model types findingDetails as a plain String and documents no wording; the policy-check reference at https://docs.aws.amazon.com/IAM/latest/UserGuide/access-analyzer-reference-policy-checks.html documents the MISSING_EFFECT check). A statement with no Effect element draws exactly one finding: findingType ERROR, issueCode MISSING_EFFECT, findingDetails "Add an Effect element to the policy statement with a value of Allow or Deny." — that sentence is entirely fixed text for this finding class; it interpolates nothing from the request.
Emulator: reports the right finding count, findingType (ERROR) and issueCode (MISSING_EFFECT), but findingDetails reads "The statement has no Effect element. Add \"Effect\": \"Allow\" or \"Effect\": \"Deny\"." — a different, self-authored sentence.
Why: a client that surfaces or matches on findingDetails (a policy gate quoting the finding to a user, a test asserting the service's guidance, a translation/lookup table keyed on the sentence) does not get Access Analyzer's text, so the finding reads as coming from something other than AWS.
Fix: the MISSING_EFFECT finding's details string in the ValidatePolicy linter (the statement-level general policy checks, alongside the other general issueCodes) — replace the emulator's sentence with the fixed service sentence above; the finding's type, code and location are already correct.
Note: the open issue 20261127T121250Z-accessanalyzer-validatepolicy-dynamodb-finding-details-wording.md reports the same class of defect for DYNAMODB_ATTRIBUTES_WITHOUT_SELECT and DYNAMODB_WRONG_CONDITION_FOR_ACTION; it does not name MISSING_EFFECT and does not cover this check, which the suite did not mark owned.
Traces: accessanalyzer__dynamodb.statement-without-effect-flagged-and-refused-as-table-policy-rejected.

## Evidence
accessanalyzer__dynamodb.statement-without-effect-flagged-and-refused-as-table-policy-rejected:
  expected findings for the no-Effect document: [('ERROR', 'MISSING_EFFECT', 'Add an Effect element to the policy statement with a value of Allow or Deny.')]
  actual:   [('ERROR', 'MISSING_EFFECT', 'The statement has no Effect element. Add "Effect": "Allow" or "Effect": "Deny".')]
  harness: AssertionError: a statement without Effect should draw exactly the MISSING_EFFECT error; got [...]

Only the sentence diverges: the number of findings, the findingType ERROR and the issueCode MISSING_EFFECT all match. The check fails at its first assertion, so the later assertions of the same check (the same statement WITH Effect Allow drawing no finding, DynamoDB PutResourcePolicy refusing the no-Effect document with ValidationException "One or more parameter values were invalid: Invalid policy document: Missing required field Effect", and GetResourcePolicy then answering PolicyNotFoundException) were never reached and are unverified.

## Steps to Reproduce
1. Call accessanalyzer ValidatePolicy (POST /policy/validation) with policyType=RESOURCE_POLICY, validatePolicyResourceType=AWS::DynamoDB::Table and policyDocument {"Version":"2012-10-17","Statement":[{"Sid":"OwnAccountReads","Principal":{"AWS":"arn:aws:iam::<account>:root"},"Action":"dynamodb:GetItem","Resource":"<table arn>"}]} (no Effect member).
2. Read the single finding: findingType ERROR, issueCode MISSING_EFFECT.
3. Compare findingDetails with "Add an Effect element to the policy statement with a value of Allow or Deny." — the emulator returns its own sentence instead.
4. Re-run with "Effect": "Allow" added to the statement and confirm no findings are reported.
