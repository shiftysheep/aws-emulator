Issue-Source: trace-sweep-divergence
Issue-Trace: elasticbeanstalk-compose-environments-version-labels-length-range
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: elasticbeanstalk-compose-environments-version-labels-length-range elasticbeanstalk-describe-environments-environment-names-length-range elasticbeanstalk-update-tags-for-resource-tags-to-remove-key-length
Issue-Shape-Id: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Key: elasticbeanstalk|ComposeEnvironments|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: elasticbeanstalk|DescribeEnvironments|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: elasticbeanstalk|UpdateTagsForResource|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Finder-Service: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Trace-Services: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Commit: cc9472d8da91af39517e21ef776dc6fd2e6ca342

# List-member length validation reports only the violated clause instead of AWS's full constraint clause list

> _Note: this issue was identified against the code base at commit `cc9472d8da91af39517e21ef776dc6fd2e6ca342`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ComposeEnvironments

## Description
3 causes sharing one fault: when a list member violates a length constraint, AWS's "Member must satisfy constraint: [...]" bracket enumerates EVERY constraint declared on that member shape, not just the one that failed. The emulator emits a single-element bracket containing only the failing clause, so the message text diverges on every list-member validation path.

The message template AWS uses is fixed text "<n> validation error(s) detected: Value '[<members>]' at '<memberName>' failed to satisfy constraint: Member must satisfy constraint: [<clause>, <clause>, ...]". The count, the bracketed member values and the member name are taken from the request; the clause list is a property of the member shape and is therefore part of the requirement, not of any one recording.

Cause 1 of 3 — ComposeEnvironments.VersionLabels.
AWS: Smithy: ComposeEnvironments.VersionLabels targets VersionLabels, whose member targets VersionLabel with @length min 1 max 100; the recording additionally shows a pattern clause. HTTP 400 with the clause list "[Member must have length less than or equal to 100, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: [^/]+]".
Emulator: HTTP 400, same leading text, but the clause list is "[Member must have length less than or equal to 100]" — the min-length and pattern clauses are dropped.
Why: a client or test that asserts on AWS's validation text, or that parses the clause list to surface the applicable rules to a user, is given an incomplete rule set and concludes the emulator enforces a different contract than AWS.
Fix: the ComposeEnvironments input validator's message builder — emit all clauses modelled on the member shape, in AWS's order (max length, min length, pattern), rather than only the violated one.
Traces: elasticbeanstalk-compose-environments-version-labels-length-range#task#3 (cluster also covers task#4).

Cause 2 of 3 — DescribeEnvironments.EnvironmentNames.
AWS: Smithy: DescribeEnvironments.EnvironmentNames targets EnvironmentNamesList, whose member targets EnvironmentName with @length min 4 max 40. HTTP 400 with clause list "[Member must have length less than or equal to 40, Member must have length greater than or equal to 4]".
Emulator: HTTP 400 with "[Member must have length greater than or equal to 4]" — the max-length clause is dropped.
Why: as cause 1.
Fix: the DescribeEnvironments input validator's message builder.
Traces: elasticbeanstalk-describe-environments-environment-names-length-range#task#3 (cluster also covers task#5).

Cause 3 of 3 — UpdateTagsForResource.TagsToRemove.
AWS: Smithy: UpdateTagsForResource.TagsToRemove targets TagKeyList, whose member targets TagKey with @length min 1 max 128. HTTP 400 with clause list "[Member must have length less than or equal to 128, Member must have length greater than or equal to 1]".
Emulator: HTTP 400 with "[Member must have length less than or equal to 128]" — the min-length clause is dropped.
Why: as cause 1.
Fix: the UpdateTagsForResource input validator's message builder; all three belong in one shared list-member validation helper.
Traces: elasticbeanstalk-update-tags-for-resource-tags-to-remove-key-length#task#2 (cluster also covers task#3).

## Evidence
Cause 1 (ComposeEnvironments, HTTP 400 both sides) — expected Error.Message "1 validation error detected: Value '[<label>]' at 'versionLabels' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 100, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: [^/]+]"; actual "... Member must satisfy constraint: [Member must have length less than or equal to 100]".
Cause 2 (DescribeEnvironments, HTTP 400 both sides) — expected "... at 'environmentNames' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 40, Member must have length greater than or equal to 4]"; actual "... [Member must have length greater than or equal to 4]".
Cause 3 (UpdateTagsForResource, HTTP 400 both sides) — expected "... at 'tagsToRemove' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1]"; actual "... [Member must have length less than or equal to 128]".
Smithy: VersionLabels.member -> VersionLabel @length 1..100; EnvironmentNamesList.member -> EnvironmentName @length 4..40; TagKeyList.member -> TagKey @length 1..128.

## Steps to Reproduce
1. Replay elasticbeanstalk-compose-environments-version-labels-length-range step task#3 — ComposeEnvironments with a VersionLabels member longer than 100 characters; compare the bracketed clause list in Error.Message.
2. Replay elasticbeanstalk-describe-environments-environment-names-length-range step task#3 — DescribeEnvironments with EnvironmentNames=['eb3']; expect both the max-40 and min-4 clauses.
3. Replay elasticbeanstalk-update-tags-for-resource-tags-to-remove-key-length step task#2 — UpdateTagsForResource with a TagsToRemove key longer than 128 characters; expect both the max-128 and min-1 clauses.
