Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__sqs.deploy-import-of-queuepolicy-rejected-while-its-queue-imports
Issue-Key: cloudformation__sqs.deploy-import-of-queuepolicy-rejected-while-its-queue-imports|run#10|AssertionError|assert got == ("ValidationError",
Issue-Finder-Service: com.amazonaws.sqs#AmazonSQS
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.sqs#AmazonSQS
Issue-Commit: c1c2f570dbfb40a992e2211ddc48793770563bf8

# cloudformation__sqs: the IMPORT change set refusal for an unimportable resource type is an emulator-authored sentence keyed off the logical id instead of AWS's ResourceTypes [...] are not supported for Import

> _Note: this issue was identified against the code base at commit `c1c2f570dbfb40a992e2211ddc48793770563bf8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateChangeSet

## Description
ONE root cause (Cause 1 of 1), grounded in the single failing behavioral check under the suite heading `### cloudformation__sqs` that this run's replay report marks neither "ALREADY FILED" nor "OWNED by" (the four siblings under that heading are OWNED by 20261110T165732Z-cloudformation-sqs-3-net-new-causes-the-post.md and 20261216T220230Z-cloudformation-sqs-sqs-handler-failures-are-classified-invalidrequest.md and were skipped).

PER-SERVICE BOOTSTRAP GATE: get_bootstrap_status() reports `pending: []` — nothing is pending at all — and the crates behind this check (services/service-com-amazonaws-cloudformation-cloudformation and services/service-com-amazonaws-sqs-amazonsqs) are both in the bootstrapped set and answering: the emulator served CreateQueue, GetQueueAttributes and CreateChangeSet in this check. The gate's crate-form tokens never join a composite suite heading (`cloudformation__sqs`) by exact equality, so the heading was resolved to its component crates, both bootstrapped. Filed as a fidelity finding, not a bootstrap gap.

Cause 1 of 1 — CreateChangeSet with ChangeSetType=IMPORT whose ResourcesToImport names a resource type that does not support import refuses with the right error code and status but with a message the emulator authors itself. Failing check id: cloudformation__sqs.deploy-import-of-queuepolicy-rejected-while-its-queue-imports.

AWS:      recorded behavior only for the message — CreateChangeSet's Smithy signature (com.amazonaws.cloudformation#CloudFormation, awsQuery) declares only AlreadyExistsException / InsufficientCapabilitiesException / LimitExceededException (all errorKind client, httpError 400, each with an awsQueryError code), so the ValidationError used for this refusal is CloudFormation's query-protocol common Sender error and carries no modeled message. The recording shows HTTP 400 with Type Sender, Code `ValidationError` and the message `ResourceTypes [AWS::SQS::QueuePolicy] are not supported for Import`. Its fixed text is `ResourceTypes [` … `] are not supported for Import`; the only variable part is the bracketed, comma-separated list of the unsupported `ResourceType` values taken verbatim from the request's ResourcesToImport entries. The message is keyed on the TYPE, never on the LogicalResourceId, because the rule is a property of the resource type's registry support for import, not of one template entry. The refusal is immediate and leaves no REVIEW_IN_PROGRESS stack behind, so a following DescribeStacks on that name answers ValidationError `Stack with id <StackName> does not exist`.

Emulator: the same code and status (ValidationError) but the message `Resource with logical id Grant is of type AWS::SQS::QueuePolicy, which does not support import operations` — an emulator-authored sentence that leads with the template's logical id (`Grant` here is a per-run template label, not part of any requirement), names the type mid-sentence and ends with `which does not support import operations`. Nothing of AWS's fixed text survives. The check asserts on the (Code, Message) pair and fails at that assertion, so the remaining legs — that the refused import leaves no stack (DescribeStacks ValidationError `Stack with id <name> does not exist`), that importing the queue ALONE computes a CREATE_COMPLETE change set with exactly one ('Adopted','Import') change, that neither import touches the queue's tags, and that no Policy was attached to the queue — were never reached and are ungraded by this run.

Why:      a client that classifies an import refusal by message — CDK/SAM import flows, migration tooling and runbooks all match the `are not supported for Import` sentence to tell "this type cannot be imported, drop it from the import set" apart from "this resource identifier is wrong" — gets no match and treats the refusal as unclassified, and tooling that extracts the unsupported type list from the bracketed group parses nothing. Because the emulator's wording blames one logical id instead of the type, a user is also pointed at the wrong remedy (rename/relabel the resource) rather than the real one (exclude that resource type from the import).

Fix:      the IMPORT validation inside CreateChangeSet's handler in the cloudformation crate — the unsupported-type check must word its ValidationError as `ResourceTypes [<types>] are not supported for Import`, collecting every unsupported ResourceType from ResourcesToImport into one bracketed list, and must not interpolate the LogicalResourceId at all.

Traces:   cloudformation__sqs.deploy-import-of-queuepolicy-rejected-while-its-queue-imports — run (check source line 97, the `assert got == ("ValidationError", ...)` the report prints). The queue name, the logical ids (`Adopted`, `Grant`), the stack names and the account id in the recording are per-run values filling the template, not part of the requirement.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator built from this checkout (emulator serving; bootstrap_signal false — 2094/2245 passed, 93.3%; Mismatched 119, Errored 32, Skipped 0). Per-service line: `cloudformation__sqs 54/59 (92%) 5 failed`; the other four failures are OWNED by open issues and were skipped.

#### [mismatch] cloudformation__sqs.deploy-import-of-queuepolicy-rejected-while-its-queue-imports
  File "run.py", line 462, in <lambda> -> body = calls.in_phase(calls.BODY, lambda: fn(ctx))
  File "check_cloudformation__sqs_deploy_import_of_queuepolicy_rejected_while_its_queue_imports.py", line 97, in run -> assert got == ("ValidationError",
  AssertionError: importing a QueuePolicy was answered ('ValidationError', 'Resource with logical id Grant is of type AWS::SQS::QueuePolicy, which does not support import operations')

Request that produced it (from the check source the report prints): cloudformation:CreateChangeSet with ChangeSetType='IMPORT', a TemplateBody holding an AWS::SQS::Queue ('Adopted', DeletionPolicy Retain) plus an AWS::SQS::QueuePolicy ('Grant', DeletionPolicy Retain) whose Queues is [{Ref: Adopted}], and ResourcesToImport = [{ResourceType: 'AWS::SQS::Queue', LogicalResourceId: 'Adopted', ResourceIdentifier: {QueueUrl: <url>}}, {ResourceType: 'AWS::SQS::QueuePolicy', LogicalResourceId: 'Grant', ResourceIdentifier: {Id: 'sim2real-import-probe'}}].

Expected (AWS): HTTP 400, Code `ValidationError`, Message `ResourceTypes [AWS::SQS::QueuePolicy] are not supported for Import`.
Actual (emulator): HTTP 400, Code `ValidationError`, Message `Resource with logical id Grant is of type AWS::SQS::QueuePolicy, which does not support import operations`.

The code and status agree; only the message diverges. Everything after that assertion in the check (no review stack left behind, the queue-only IMPORT computing CREATE_COMPLETE with one ('Adopted','Import') change, the queue's tags untouched, no Policy attached) was never exercised.

## Steps to Reproduce
1. git_clone the repo, then run_behavioral_suite (it builds and boots the emulator).
2. Re-replay the check id in trace_ids: cloudformation__sqs.deploy-import-of-queuepolicy-rejected-while-its-queue-imports.
3. Or drive it by hand: sqs:CreateQueue a queue and note its QueueUrl.
4. cloudformation:CreateChangeSet --change-set-type IMPORT --stack-name <new-name> --change-set-name <name> with a template declaring an AWS::SQS::Queue (logical id Adopted, DeletionPolicy Retain) and an AWS::SQS::QueuePolicy (logical id Grant, DeletionPolicy Retain) on it, and --resources-to-import naming BOTH the queue (ResourceIdentifier QueueUrl=<url>) and the queue policy (ResourceIdentifier Id=<anything>).
   Expected: HTTP 400 ValidationError with message `ResourceTypes [AWS::SQS::QueuePolicy] are not supported for Import`.
   Actual: HTTP 400 ValidationError with message `Resource with logical id Grant is of type AWS::SQS::QueuePolicy, which does not support import operations`.
5. Confirm the refusal left no stack: cloudformation:DescribeStacks --stack-name <that name> must answer ValidationError `Stack with id <that name> does not exist`.
6. Re-issue step 4 with the SAME template minus the QueuePolicy and only the queue in --resources-to-import; it must compute a change set whose Status is CREATE_COMPLETE with exactly one change ('Adopted','Import'), and the queue's tags and Policy attribute must be untouched throughout.
