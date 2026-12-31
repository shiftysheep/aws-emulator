Issue-Source: trace-sweep-divergence
Issue-Trace: api-resource-tagging-workflow
Issue-Step: task#9
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: api-resource-tagging-workflow api-tag-resource-tag-list-length-edge
Issue-Shape-Id: com.amazonaws.ecrpublic#SpencerFrontendService
Issue-Key: ecr-public|TagResource|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.ecrpublic#SpencerFrontendService
Issue-Trace-Services: com.amazonaws.ecrpublic#SpencerFrontendService
Issue-Commit: 36778dbba30cfce6841bbf5af1a07c74c5567ac9

# ECR Public TagResource refuses a system tag with a generic message instead of the end-user system-tag refusal

> _Note: this issue was identified against the code base at commit `36778dbba30cfce6841bbf5af1a07c74c5567ac9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
TagResource

## Description
Wire replay of simparity-wire-aws-v1 against this checkout (73 fixtures, 425 steps, 331 passed, score 77.9%; emulator_up=true, bootstrap_signal=false; ecr-public IS bootstrapped as service-com-amazonaws-ecrpublic-spencerfrontendservice, so this is NOT a bootstrap gap). ONE cause.

=== Cause 1 of 1: TagResource system-tag refusal message (fixture api-resource-tagging-workflow, step task#9) ===
AWS: Smithy TagResource input members resourceArn -> Arn (required, @length 1..2048) and tags -> TagList (required, @length 0..200); modelled errors InvalidParameterException, InvalidTagParameterException (client, httpError 400 defaulted, "An invalid parameter has been specified. Tag keys can have a maximum character length of 128 characters, and tag values can have a maximum length of 256 characters."), RepositoryNotFoundException, TooManyTagsException, ServerException, UnsupportedCommandException. The model does not state the refusal text, so for the message this is recorded behavior only: a caller that is an ordinary IAM principal (not an AWS service principal) attempting to set a RESERVED system tag — a tag whose key is in the aws: reserved namespace — is refused 400 with the fixed message "Caller is an end user and not allowed to mutate system tags". That message is entirely fixed text: it has no variable parts, so it does not embed the tag key, the resourceArn or the caller identity. It is a distinct refusal class from a tag that is merely malformed (key/value length or character violations), which keeps the generic tag-parameter message.
Emulator: returns the correct status 400 and the same error code as the recording (only $.message diverges in the replay diff), but the body carries "Tag parameters are invalid" — the generic malformed-tag text — for the system-tag case. The emulator therefore does not distinguish the reserved aws: namespace from an ordinary tag-validation failure, and most likely does not implement a system-tag rule at all: it simply rejects or generically validates the whole tag list.
Why: a client cannot tell "you may not touch aws:-prefixed tags, drop them and retry" from "your tag key/value is malformed, fix it". Both are 400 with the same code, so the message is the only discriminator; retry and tag-reconciliation logic (a tooling layer that strips system tags on a retry) keys on exactly this text and will instead loop or surface a wrong diagnosis to the user. It also means the emulator never asserts the reserved-namespace rule, so a caller can appear to succeed at setting aws: tags on other paths.
Fix: TagResource's tag validation in the ecr-public handler must classify the tag list before the generic length/pattern checks: a key in the reserved aws: namespace, submitted by a non-service caller, must be refused 400 with the fixed message "Caller is an end user and not allowed to mutate system tags", while malformed-but-unreserved tags keep the existing generic tag-parameter refusal. The same classification belongs wherever UntagResource and the tags members of CreateRepository / CreatePremiumRepository validate tags.
Traces: api-resource-tagging-workflow#task#9, api-tag-resource-tag-list-length-edge#task#2.

## Evidence
Replay simparity-wire-aws-v1: steps_total 425, steps_passed 331, steps_mismatched 94, steps_errored 0, steps_blocked 0, score_pct 77.9, divergence_count 18, emulator_up true (/__admin/health 200, :39201 data listener accepts), bootstrap_signal false. This cluster carries no stub_path and no owned_by.

[mismatch] api-resource-tagging-workflow#task#9 (TagResource), 2 steps in cluster, divergence_key service=ecr-public|TagResource|status=400->400|keys=$.message; expected_status 400, actual_status 400 (the error code matched — only $.message is in the diff).
  expected $.message "Caller is an end user and not allowed to mutate system tags"
  actual   $.message "Tag parameters are invalid"
Second cluster member: api-tag-resource-tag-list-length-edge#task#2 — same operation, same divergence key, same expected/actual message pair.

Model corroboration (smithy_query on services/service-com-amazonaws-ecrpublic-spencerfrontendservice/smithy-model/com-amazonaws-ecrpublic-spencerfrontendservice.json): TagResource input {resourceArn: Arn required @length 1..2048, tags: TagList required @length 0..200}; errors InvalidParameterException, InvalidTagParameterException, RepositoryNotFoundException, TooManyTagsException, ServerException, UnsupportedCommandException — all client errors at httpError 400 except ServerException (500). The model documents InvalidTagParameterException only as a tag key/value length constraint and says nothing about reserved system tags, hence the "recorded behavior only" basis for the message above.

## Steps to Reproduce
1. Clone this checkout, build and boot the emulator, then replay the simparity-wire-aws-v1 wire corpus (replay_wire_corpus).
2. Replay fixture api-resource-tagging-workflow step task#9: create a repository, then call TagResource on its ARN with a tag whose key is in the reserved aws: namespace, as an ordinary (non-service) caller.
3. Assert HTTP 400 with the same error code the recording carries and the body message exactly "Caller is an end user and not allowed to mutate system tags" (fixed text, no substituted tag key / ARN / caller id).
4. Replay api-tag-resource-tag-list-length-edge step task#2 and assert the same refusal.
5. Assert the classes stay separate: TagResource with an unreserved tag whose key or value breaks the modelled length limits must still be refused with the existing generic tag-parameter message, not the system-tag message.
6. Regression guard: the 331 currently passing steps must still pass — in particular the successful TagResource / UntagResource / ListTagsForResource legs of api-resource-tagging-workflow.
