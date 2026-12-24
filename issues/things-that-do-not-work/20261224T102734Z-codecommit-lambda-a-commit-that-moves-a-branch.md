Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codecommit__lambda.trigger-combining-all-with-another-event-rejected-while-all-alone-delivers codecommit__lambda.trigger-custom-data-reaches-the-function-and-leaves-with-the-configuration codecommit__lambda.trigger-to-a-function-granted-only-to-another-repository-rejected
Issue-Key: codecommit__lambda.trigger-combining-all-with-another-event-rejected-while-all-alone-delivers|_poll_tags#20|AssertionError|raise AssertionError(f"{what} never reached the function; its tags were {seen!r}")
Issue-Key: codecommit__lambda.trigger-custom-data-reaches-the-function-and-leaves-with-the-configuration|_poll_tags#14|AssertionError|raise AssertionError(f"{what} never reached the function; its tags were {seen!r}")
Issue-Key: codecommit__lambda.trigger-to-a-function-granted-only-to-another-repository-rejected|_poll_tags#21|AssertionError|raise AssertionError(f"{what} never reached the function; its tags were {seen!r}")
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.codecommit#CodeCommit_20150413 com.amazonaws.lambda#AWSGirApiService
Issue-Commit: f1a60bc95e5651fb52e743146e3737e1383d6cf3

# codecommit__lambda: a commit that moves a branch tip is delivered to a Lambda trigger with created=true, so every reference UPDATE is reported as a reference CREATION

> _Note: this issue was identified against the code base at commit `f1a60bc95e5651fb52e743146e3737e1383d6cf3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutRepositoryTriggers

## Description
ONE net-new root cause (Cause 1 of 1), grounded in three failing behavioral checks of the codecommit__lambda service. None of the three is marked ALREADY FILED or OWNED by the replay report.

Cause 1 of 1: the `created` flag on a delivered repository-trigger record is set for a commit that moves an existing/first branch tip, so an updateReference change arrives at the Lambda destination as a createReference change.
Failing check ids: codecommit__lambda.trigger-combining-all-with-another-event-rejected-while-all-alone-delivers, codecommit__lambda.trigger-custom-data-reaches-the-function-and-leaves-with-the-configuration, codecommit__lambda.trigger-to-a-function-granted-only-to-another-repository-rejected.

AWS:      Smithy (services/service-com-amazonaws-codecommit-codecommit-20150413): RepositoryTriggerEventEnum = all | updateReference | createReference | deleteReference; RepositoryTrigger.events is required and RepositoryTrigger.destinationArn names the Lambda function. The shape of the record CodeCommit delivers to that destination is not modeled, so for the record itself this is RECORDED BEHAVIOR ONLY: each element of `Records[].codecommit.references` carries the ref name and the commit it now points at, plus `created` only when the reference did not exist before the change and `deleted` only when it no longer exists after it; a push/PutFile that sets or moves a branch tip carries NEITHER flag and is therefore an update. The recording for all three checks shows a `put_file` against branch `main` arriving as an update of refs/heads/main (the check reads it back as the `<trigger>:updated:main` tag the recorder writes when neither flag is set).
Emulator: the same `put_file` arrives with `created` set. In the first two checks the recorder's tags hold only `<trigger>:created:main` = <the seed commit id> and never `<trigger>:updated:main`, so the check's poll for the update tag times out with 'the commit on main never reached the function' / 'the first commit on main never reached the function'. In the third check both keys are present, `<trigger>:created:main` carrying the commit `put_file` produced and `<trigger>:updated:main` carrying a different, later commit, so the poll for `updated:main == <the put_file commit>` never holds. The flag, not the delivery, is the whole divergence: the record reaches the function, names the right repository in eventSourceARN, and carries the right customData.
Why:      created/updated/deleted is the only thing in the record that tells a consumer what kind of reference change happened, and it is the reason the createReference and updateReference event types exist. A handler written against AWS routes an ordinary push down its branch-creation path (environment provisioning, policy bootstrap, first-commit automation) and never down its push path, and a trigger configured with events=['updateReference'] cannot be distinguished from one configured with events=['createReference'] by what its target observes.
Fix:      the reference-change notification assembly in the codecommit service's trigger-delivery path, where the record's references entry is built: `created` must be set only when the change has no old ref id and `deleted` only when it has no new ref id, with every other change carrying neither flag. This is the same field the open issue 20261216T212543Z-codecommit-lambda-a-branch-creation-is-delivered-to.md reports from the OTHER side (there CreateBranch was delivered WITHOUT created); that issue is open, does not carry these three check ids among the keys the replay report matched, and the behavior it describes has now inverted, so the two must be reconciled in one place rather than patched independently.
Traces:   the three check ids above; re-replay all three to confirm.

## Evidence
Behavioral suite replay against the emulator built from this checkout (3654/4305 passed, 84.9%; bootstrap_signal false; codecommit__lambda listed with 4 failures, one of which is OWNED by 20261216T212543Z-codecommit-lambda-a-branch-creation-is-delivered-to.md and is skipped here).

1. [mismatch] codecommit__lambda.trigger-combining-all-with-another-event-rejected-while-all-alone-delivers
   AssertionError: the commit on main never reached the function; its tags were {'everything:created:main': '2bb7824296f6d9215fd3cf6ab1cf41ddb09c1856', 'everything:custom': 'absent', 'everything:repo': 'sim2real-xsvc-ccal-repo-<id>', 'probe:custom': 'absent', 'probe:repo': 'none', 'sim2real': '...'}
   The check polls for `everything:updated:main` == the commit id PutFile returned. Expected: the record for refs/heads/main carries neither created nor deleted. Actual: it carries created, so only `everything:created:main` exists. Every earlier assertion (the mixed-'all' refusal and its message, the unchanged stored trigger set, 'all' alone stored) passed.

2. [mismatch] codecommit__lambda.trigger-custom-data-reaches-the-function-and-leaves-with-the-configuration
   AssertionError: the first commit on main never reached the function; its tags were {'notify:created:main': 'c58b3775934900bcc9fa742313e735880ad8a622', 'notify:custom': 'release-channel <id>', 'notify:repo': 'sim2real-xsvc-cccd-repo-<id>', 'probe:custom': 'absent', 'probe:repo': 'none', ...}
   Same shape: the customData and eventSourceARN are right, the kind is not.

3. [mismatch] codecommit__lambda.trigger-to-a-function-granted-only-to-another-repository-rejected
   AssertionError: the granted repository's commit never reached the function; its tags were {'to-recorder-g:repo': 'sim2real-xsvc-ccsc-granted-<id>', 'to-recorder-g:updated:main': '3c5435dbb9bd17e18d34b171d8d8176af9d33260', 'to-recorder-g:custom': 'absent', 'to-recorder-g:created:main': '7304a41e3c10c423e603ee7d2c3e9cc68e8f385c', 'probe:custom': 'absent', 'probe:repo': 'none', ...}
   Here BOTH keys exist for the same ref: the commit PutFile minted is filed under created:main while updated:main holds a different commit. The commit ids, repository names and tags above are per-run values and are not part of the requirement; the flag on the record is.

Model consulted: services/service-com-amazonaws-codecommit-codecommit-20150413/smithy-model/com-amazonaws-codecommit-codecommit-20150413.json — RepositoryTriggerEventEnum [all, updateReference, createReference, deleteReference]; RepositoryTrigger {name, destinationArn, customData, branches, events}. The delivered record's reference flags are not modeled, hence 'recorded behavior only'.

## Steps to Reproduce
1. Clone the repo, build and boot the emulator, point botocore at it.
2. Create a Lambda function (python3.13) that, for each element of Records[].codecommit.references, classifies the entry as deleted / created / updated from the ref's own flags and records it, and allow principal codecommit.amazonaws.com with SourceArn=<repository arn> to invoke it.
3. create_repository, then put_repository_triggers with one trigger {name, destinationArn=<function arn>, events=['all'], branches=[]}.
4. put_file(repositoryName=<repo>, branchName='main', filePath='seed.txt', fileContent=b'seed\n', commitMessage='seed').
5. Inspect the record the function received for refs/heads/main: expect an entry carrying neither `created` nor `deleted` (an update) with commit == the commitId put_file returned; observe an entry carrying `created`.
6. Re-replay the three check ids in trace_ids; all three must pass, and the already-OWNED CreateBranch-side check must stay passing.
