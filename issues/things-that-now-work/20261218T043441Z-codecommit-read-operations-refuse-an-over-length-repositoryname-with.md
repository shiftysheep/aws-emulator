Issue-Source: trace-sweep-divergence
Issue-Trace: codecommit-get-repository-name-length-edge
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: codecommit-get-repository-name-length-edge codecommit-branch-read-name-length-limits codecommit-get-commit-repository-name-length-edge codecommit-get-differences-repository-name-length-edge codecommit-get-file-repository-name-length-edge codecommit-get-folder-repository-name-length-edge codecommit-get-repository-triggers-name-length-edge codecommit-compared-commit-comments-repository-name-length-limit codecommit-pull-request-comments-repository-name-length-edge
Issue-Shape-Id: com.amazonaws.codecommit#CodeCommit_20150413
Issue-Key: codecommit|GetRepository|4xx->4xx|$.message
Issue-Key: codecommit|GetBranch|4xx->4xx|$.message
Issue-Key: codecommit|GetCommit|4xx->4xx|$.message
Issue-Key: codecommit|GetDifferences|4xx->4xx|$.message
Issue-Key: codecommit|GetFile|4xx->4xx|$.message
Issue-Key: codecommit|GetFolder|4xx->4xx|$.message
Issue-Key: codecommit|GetRepositoryTriggers|4xx->4xx|$.message
Issue-Key: codecommit|GetCommentsForComparedCommit|4xx->4xx|$.message
Issue-Key: codecommit|GetCommentsForPullRequest|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.codecommit#CodeCommit_20150413
Issue-Trace-Services: com.amazonaws.codecommit#CodeCommit_20150413
Issue-Commit: 889e0823b1614be8147bbf8bf4712c835182aed2

# Read operations refuse an over-length repositoryName with the character-set message (9 causes)

> _Note: this issue was identified against the code base at commit `889e0823b1614be8147bbf8bf4712c835182aed2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetRepository

## Description
NINE net-new root causes, one per read operation. CodeCommit distinguishes TWO InvalidRepositoryNameException refusal classes: a name that breaks the character-set/pattern rule, and a name that is merely too long. Each class has its own leading sentence. On all nine read paths below the emulator returns the correct HTTP status (400) and the correct error code, but emits the CHARACTER-SET sentence where AWS emits the OVER-LENGTH one. A fixer must close ALL NINE.

Shared AWS requirement for every cause: Smithy RepositoryName @length min 1 max 100, pattern ^[\w\.-]+$; every operation below models InvalidRepositoryNameException (client, httpError 400 [defaulted]). For a repositoryName that satisfies the pattern but exceeds 100 characters the recorded AWS response is HTTP 400, __type 'InvalidRepositoryNameException', message 'The repository name exceeds the maximum number of allowed characters. Repository names can be any valid combination of letters, numbers, periods, underscores, and dashes between 1 and 100 characters in length. Names are case sensitive. For more information, see Limits in the AWS CodeCommit User Guide.' That message is ENTIRELY fixed text - 1 and 100 are the modeled bounds, and no value from the request or from state appears in it.

Shared emulator behavior: HTTP 400 and the modeled error code are right; the message is 'The repository name is not valid. Repository names can be any valid combination of letters, numbers, periods, underscores, and dashes between 1 and 100 characters in length. Names are case sensitive. For more information, see Limits in the AWS CodeCommit User Guide.' - i.e. only the leading sentence differs, and it is AWS's wording for the pattern violation.

Shared why: the leading sentence is the only thing that separates the two refusal classes. A client that surfaces the message tells its user the name contains illegal characters when it is only too long, and a client that branches on the message text cannot pick a remedy (strip characters vs truncate). AWS deliberately words them apart.

Shared fix: the repositoryName validator shared by these handlers must select the over-length sentence when the ONLY rule broken is @length max 100, and keep the character-set sentence for a pattern violation. If one formatter backs all of them, one correction closes all nine - but every fixture/step listed must be re-replayed, because each handler reaches the validator on its own path.

=== Cause 1 of 9: GetRepository ===
AWS: as above, for GetRepository (errors include InvalidRepositoryNameException, client, 400).
Emulator: character-set sentence instead of the over-length sentence.
Why / Fix: as above, in the GetRepository handler's input validation.
Traces: codecommit-get-repository-name-length-edge#task#2.

=== Cause 2 of 9: GetBranch ===
AWS: as above, for GetBranch.
Emulator: character-set sentence.
Why / Fix: as above, in the GetBranch handler's input validation.
Traces: codecommit-branch-read-name-length-limits#task#4 (and task#5 in the same cluster).

=== Cause 3 of 9: GetCommit ===
AWS: as above, for GetCommit.
Emulator: character-set sentence.
Why / Fix: as above, in the GetCommit handler's input validation.
Traces: codecommit-get-commit-repository-name-length-edge#task#4.

=== Cause 4 of 9: GetDifferences ===
AWS: as above, for GetDifferences.
Emulator: character-set sentence.
Why / Fix: as above, in the GetDifferences handler's input validation.
Traces: codecommit-get-differences-repository-name-length-edge#task#5.

=== Cause 5 of 9: GetFile ===
AWS: as above, for GetFile.
Emulator: character-set sentence.
Why / Fix: as above, in the GetFile handler's input validation.
Traces: codecommit-get-file-repository-name-length-edge#task#4.

=== Cause 6 of 9: GetFolder ===
AWS: as above, for GetFolder.
Emulator: character-set sentence.
Why / Fix: as above, in the GetFolder handler's input validation.
Traces: codecommit-get-folder-repository-name-length-edge#task#3.

=== Cause 7 of 9: GetRepositoryTriggers ===
AWS: as above, for GetRepositoryTriggers.
Emulator: character-set sentence.
Why / Fix: as above, in the GetRepositoryTriggers handler's input validation. (Note: the open issue 20261022T171422Z-codecommit-getrepositorytriggers-stub.md describes the operation as an unimplemented stub; on this replay the operation answers 400 with the modeled code, so the surviving defect is the message, and that issue carries no wire replay key for it.)
Traces: codecommit-get-repository-triggers-name-length-edge#task#2.

=== Cause 8 of 9: GetCommentsForComparedCommit ===
AWS: as above, for GetCommentsForComparedCommit.
Emulator: character-set sentence.
Why / Fix: as above, in the GetCommentsForComparedCommit handler's input validation.
Traces: codecommit-compared-commit-comments-repository-name-length-limit#task#4.

=== Cause 9 of 9: GetCommentsForPullRequest ===
AWS: as above, for GetCommentsForPullRequest.
Emulator: character-set sentence.
Why / Fix: as above, in the GetCommentsForPullRequest handler's input validation.
Traces: codecommit-pull-request-comments-repository-name-length-edge#task#8.

Not covered by any open issue: 20261216T212543Z-codecommit-10-validation-refusals-carry-an-error-message.md names this same message split only for UpdateRepositoryName (a behavioral check) and carries no wire replay key for any operation here; 20261216T154844Z-codecommit-required-parameter-refusals-carry-an-error-message.md concerns ABSENT required members on GetBlob/GetMergeOptions, not over-length ones.

## Evidence
Wire corpus replay 'simparity-wire-aws-v1' against the emulator built from this checkout (emulator_up true, bootstrap_signal false, 1216 steps, 1141 passed, 75 mismatched, score 93.8%). Every cause below is verdict 'mismatch' with expected_status 400 and actual_status 400; the single diverging key is $.message.

expected $.message (all nine causes): 'The repository name exceeds the maximum number of allowed characters. Repository names can be any valid combination of letters, numbers, periods, underscores, and dashes between 1 and 100 characters in length. Names are case sensitive. For more information, see Limits in the AWS CodeCommit User Guide.'
actual   $.message (all nine causes): 'The repository name is not valid. Repository names can be any valid combination of letters, numbers, periods, underscores, and dashes between 1 and 100 characters in length. Names are case sensitive. For more information, see Limits in the AWS CodeCommit User Guide.'

1. GetRepository - codecommit-get-repository-name-length-edge#task#2
2. GetBranch - codecommit-branch-read-name-length-limits#task#4 (cluster also covers #task#5)
3. GetCommit - codecommit-get-commit-repository-name-length-edge#task#4
4. GetDifferences - codecommit-get-differences-repository-name-length-edge#task#5
5. GetFile - codecommit-get-file-repository-name-length-edge#task#4
6. GetFolder - codecommit-get-folder-repository-name-length-edge#task#3
7. GetRepositoryTriggers - codecommit-get-repository-triggers-name-length-edge#task#2
8. GetCommentsForComparedCommit - codecommit-compared-commit-comments-repository-name-length-limit#task#4
9. GetCommentsForPullRequest - codecommit-pull-request-comments-repository-name-length-edge#task#8

Model consulted: services/service-com-amazonaws-codecommit-codecommit-20150413/smithy-model/com-amazonaws-codecommit-codecommit-20150413.json - RepositoryName @length min 1 max 100, pattern ^[\w\.-]+$; GetRepository/GetBranch/GetCommit/GetDifferences/GetFile/GetFolder/GetRepositoryTriggers/GetCommentsForComparedCommit/GetCommentsForPullRequest all list InvalidRepositoryNameException (errorKind client, httpError 400 [defaulted]).

## Steps to Reproduce
1. git clone the repo, build and boot the emulator from this checkout.
2. Point an AWS client at the emulator's data listener.
3. For each operation, call it with repositoryName set to 101 characters drawn only from the legal set (e.g. 'a' * 101) and otherwise valid arguments:
   get_repository, get_branch, get_commit, get_differences, get_file, get_folder, get_repository_triggers, get_comments_for_compared_commit, get_comments_for_pull_request.
4. Each returns HTTP 400 with __type 'InvalidRepositoryNameException'. Compare $.message with the expected text in Evidence: the emulator's message begins 'The repository name is not valid.' where AWS's begins 'The repository name exceeds the maximum number of allowed characters.'
5. Re-replay the representative fixture step codecommit-get-repository-name-length-edge#task#2 and every fixture#step in trace_ids; all must pass.
