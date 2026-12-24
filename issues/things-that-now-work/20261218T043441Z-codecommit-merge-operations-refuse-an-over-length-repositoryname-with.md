Issue-Source: trace-sweep-divergence
Issue-Trace: codecommit-get-merge-conflicts-repository-name-length-edge
Issue-Step: task#6
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: codecommit-get-merge-conflicts-repository-name-length-edge codecommit-batch-describe-merge-conflicts-repository-name-length-edge codecommit-describe-merge-conflicts-repository-name-length-edge codecommit-get-merge-commit-repository-name-length-edge codecommit-unreferenced-merge-commit-repository-name-length-edge
Issue-Shape-Id: com.amazonaws.codecommit#CodeCommit_20150413
Issue-Key: codecommit|GetMergeConflicts|4xx->4xx|$.message
Issue-Key: codecommit|BatchDescribeMergeConflicts|4xx->4xx|$.message
Issue-Key: codecommit|DescribeMergeConflicts|4xx->4xx|$.message
Issue-Key: codecommit|GetMergeCommit|4xx->4xx|$.message
Issue-Key: codecommit|CreateUnreferencedMergeCommit|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.codecommit#CodeCommit_20150413
Issue-Trace-Services: com.amazonaws.codecommit#CodeCommit_20150413
Issue-Commit: 889e0823b1614be8147bbf8bf4712c835182aed2

# Merge operations refuse an over-length repositoryName with the character-set message (5 causes)

> _Note: this issue was identified against the code base at commit `889e0823b1614be8147bbf8bf4712c835182aed2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetMergeConflicts

## Description
FIVE net-new root causes, one per merge-family operation. CodeCommit distinguishes TWO InvalidRepositoryNameException refusal classes - a name that breaks the character-set/pattern rule, and a name that is merely too long - and gives each its own leading sentence. On all five merge paths below the emulator returns the correct HTTP status (400) and the correct error code but emits the CHARACTER-SET sentence where AWS emits the OVER-LENGTH one. A fixer must close ALL FIVE.

Shared AWS requirement: Smithy RepositoryName @length min 1 max 100, pattern ^[\w\.-]+$; every operation below models InvalidRepositoryNameException (client, httpError 400 [defaulted]). For a repositoryName that satisfies the pattern but exceeds 100 characters the recorded AWS response is HTTP 400, __type 'InvalidRepositoryNameException', message 'The repository name exceeds the maximum number of allowed characters. Repository names can be any valid combination of letters, numbers, periods, underscores, and dashes between 1 and 100 characters in length. Names are case sensitive. For more information, see Limits in the AWS CodeCommit User Guide.' - entirely fixed text (1 and 100 are the modeled bounds); no request or state value appears in it.

Shared emulator behavior: HTTP 400 and the modeled code are right; the message's leading sentence is 'The repository name is not valid.' - AWS's wording for the pattern violation - with the remainder identical.

Shared why: the leading sentence is the only signal separating the two refusal classes. A caller is told the name contains illegal characters when it is only too long, so neither a human remedy nor a message-driven retry can pick between stripping characters and truncating.

Shared fix: the repositoryName validator reached by these handlers must emit the over-length sentence when the only broken rule is @length max 100. If one formatter backs all five, one correction closes them all - but each fixture/step must still be re-replayed, as each handler reaches the validator on its own path.

=== Cause 1 of 5: GetMergeConflicts ===
AWS: as above, for GetMergeConflicts.
Emulator: character-set sentence instead of the over-length sentence.
Why / Fix: as above, in the GetMergeConflicts handler's input validation.
Traces: codecommit-get-merge-conflicts-repository-name-length-edge#task#6.

=== Cause 2 of 5: BatchDescribeMergeConflicts ===
AWS: as above, for BatchDescribeMergeConflicts.
Emulator: character-set sentence.
Why / Fix: as above, in the BatchDescribeMergeConflicts handler's input validation.
Traces: codecommit-batch-describe-merge-conflicts-repository-name-length-edge#task#6.

=== Cause 3 of 5: DescribeMergeConflicts ===
AWS: as above, for DescribeMergeConflicts.
Emulator: character-set sentence.
Why / Fix: as above, in the DescribeMergeConflicts handler's input validation. (Distinct from the missing-commit shape defect on the same operation, which is already owned by 20261209T140712Z-codecommit-pull-request-and-batch-operations-return-the.md.)
Traces: codecommit-describe-merge-conflicts-repository-name-length-edge#task#6.

=== Cause 4 of 5: GetMergeCommit ===
AWS: as above, for GetMergeCommit.
Emulator: character-set sentence.
Why / Fix: as above, in the GetMergeCommit handler's input validation.
Traces: codecommit-get-merge-commit-repository-name-length-edge#task#7.

=== Cause 5 of 5: CreateUnreferencedMergeCommit ===
AWS: as above, for CreateUnreferencedMergeCommit.
Emulator: character-set sentence.
Why / Fix: as above, in the CreateUnreferencedMergeCommit handler's input validation.
Traces: codecommit-unreferenced-merge-commit-repository-name-length-edge#task#2.

Not covered by any open issue: 20261216T212543Z-codecommit-10-validation-refusals-carry-an-error-message.md names this message split only for UpdateRepositoryName and carries no wire replay key for any merge operation.

## Evidence
Wire corpus replay 'simparity-wire-aws-v1' against the emulator built from this checkout (emulator_up true, bootstrap_signal false, 1216 steps, 1141 passed, 75 mismatched, score 93.8%). Every cause is verdict 'mismatch' with expected_status 400 and actual_status 400; the single diverging key is $.message.

expected $.message (all five causes): 'The repository name exceeds the maximum number of allowed characters. Repository names can be any valid combination of letters, numbers, periods, underscores, and dashes between 1 and 100 characters in length. Names are case sensitive. For more information, see Limits in the AWS CodeCommit User Guide.'
actual   $.message (all five causes): 'The repository name is not valid. Repository names can be any valid combination of letters, numbers, periods, underscores, and dashes between 1 and 100 characters in length. Names are case sensitive. For more information, see Limits in the AWS CodeCommit User Guide.'

1. GetMergeConflicts - codecommit-get-merge-conflicts-repository-name-length-edge#task#6
2. BatchDescribeMergeConflicts - codecommit-batch-describe-merge-conflicts-repository-name-length-edge#task#6
3. DescribeMergeConflicts - codecommit-describe-merge-conflicts-repository-name-length-edge#task#6
4. GetMergeCommit - codecommit-get-merge-commit-repository-name-length-edge#task#7
5. CreateUnreferencedMergeCommit - codecommit-unreferenced-merge-commit-repository-name-length-edge#task#2

Model consulted: services/service-com-amazonaws-codecommit-codecommit-20150413/smithy-model/com-amazonaws-codecommit-codecommit-20150413.json - RepositoryName @length min 1 max 100, pattern ^[\w\.-]+$; each of the five operations lists InvalidRepositoryNameException (errorKind client, httpError 400 [defaulted]).

## Steps to Reproduce
1. git clone the repo, build and boot the emulator from this checkout.
2. Point an AWS client at the emulator's data listener.
3. Call each of get_merge_conflicts, batch_describe_merge_conflicts, describe_merge_conflicts, get_merge_commit and create_unreferenced_merge_commit with repositoryName = 101 legal characters (e.g. 'a' * 101) and otherwise valid arguments.
4. Each answers HTTP 400 with __type 'InvalidRepositoryNameException'; compare $.message with the expected text in Evidence - the emulator's begins 'The repository name is not valid.' instead of 'The repository name exceeds the maximum number of allowed characters.'
5. Re-replay codecommit-get-merge-conflicts-repository-name-length-edge#task#6 and every fixture#step in trace_ids; all must pass.
