Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kafka.configuration-name-held-while-deleting-then-reusable-with-new-arn kafka.update-configuration-after-delete-completes-rejected
Issue-Shape-Id: com.amazonaws.kafka#Kafka
Issue-Key: kafka.configuration-name-held-while-deleting-then-reusable-with-new-arn|run#22|AssertionError|assert got == _SUPERSEDED, f"{what} on the deleted ARN after its name was reused answered {got!r}"
Issue-Key: kafka.update-configuration-after-delete-completes-rejected|run#16|AssertionError|assert late_list == _REVISIONS_GONE, f"ListConfigurationRevisions after the delete gave {late_list!r}"
Issue-Finder-Service: com.amazonaws.kafka#Kafka
Issue-Trace-Services: com.amazonaws.kafka#Kafka
Issue-Commit: 4edaac62163d5265abf82b6c251c7ad551b9fc33

# MSK configuration not-found refusals use the BadRequestException form where AWS answers 404 NotFoundException (2 causes)

> _Note: this issue was identified against the code base at commit `4edaac62163d5265abf82b6c251c7ad551b9fc33`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeConfiguration

## Description
TWO net-new root causes on the emulated kafka (MSK) configuration surface. Both are failing behavioral checks under the `### kafka` heading that the report marks neither ALREADY FILED nor OWNED by an open issue. They share one component: the refusal the configuration read/write paths raise when the ARN no longer resolves.

Background the model gives for both: Smithy (services/service-com-amazonaws-kafka-kafka/smithy-model/com-amazonaws-kafka-kafka.json) binds BOTH BadRequestException (httpError 400) and NotFoundException (httpError 404) to DescribeConfiguration (GET /v1/configurations/{Arn}), DescribeConfigurationRevision, UpdateConfiguration (PUT /v1/configurations/{Arn}) and ListConfigurationRevisions (GET /v1/configurations/{Arn}/revisions); each error shape carries Message (jsonName message) and InvalidParameter (jsonName invalidParameter). The model does not say WHICH of the two a given miss uses, so the selection rule below is recorded behavior only: real MSK answers 400 BadRequestException with the fixed text "Configuration ARN does not exist." only while the ARN is merely absent from the ARN-keyed configuration store, and answers 404 NotFoundException with the fixed text "The requested resource doesn’t exist." (note the U+2019 apostrophe) on the paths below. Both messages are entirely fixed text: they interpolate nothing from the request, so no per-run value belongs in them.

Cause 1 of 2: a deleted configuration ARN whose NAME has since been reused keeps answering the merely-absent refusal. Sequence: CreateConfiguration(Name=N) -> DeleteConfiguration -> the old ARN reads DELETING, then stops resolving -> CreateConfiguration(Name=N) again succeeds under a NEW ARN (new uuid-<n> id segment, revision 1) -> read/write the OLD ARN.
AWS: once the name has been taken over by a new configuration, DescribeConfiguration, DescribeConfigurationRevision and UpdateConfiguration on the superseded ARN answer HTTP 404, Error Code NotFoundException, Message "The requested resource doesn’t exist." (the check itself documents the two forms: a deleted configuration answers either, depending on whether its name was reused).
Emulator: all three answer HTTP 400, Error Code BadRequestException, Message "Configuration ARN does not exist." — the pre-reuse form, on an ARN that has been superseded.
Why: a client that distinguishes "gone" (404 NotFoundException, retire the handle) from "bad input" (400 BadRequestException, a client bug) does the wrong thing: SDK retry/raise policies and infrastructure tools treat 400 as a malformed request, so a configuration handle that has legitimately been replaced surfaces as a caller error instead of a missing resource, and no code path that catches NotFoundException ever runs.
Fix: the not-found refusal selection in the kafka crate's configuration handlers (DescribeConfiguration / DescribeConfigurationRevision / UpdateConfiguration) and the configuration state that records whether a deleted ARN's name has been re-created — the ARN must be remembered as superseded rather than simply absent.
Traces: kafka.configuration-name-held-while-deleting-then-reusable-with-new-arn.

Cause 2 of 2: ListConfigurationRevisions on a deleted configuration ARN uses the BadRequestException form. Sequence: CreateConfiguration -> UpdateConfiguration to revision 2 -> DeleteConfiguration -> poll until DescribeConfiguration stops resolving -> ListConfigurationRevisions(Arn=<deleted arn>).
AWS: ListConfigurationRevisions on the deleted ARN answers HTTP 404, Error Code NotFoundException, Message "The requested resource doesn’t exist.", while on the SAME ARN DescribeConfiguration and UpdateConfiguration answer HTTP 400 / BadRequestException / "Configuration ARN does not exist." — the per-operation split is the contract, and the emulator already gets the Describe and Update legs right in this check (both assertions passed).
Emulator: ListConfigurationRevisions answers HTTP 400, Error Code BadRequestException, Message "Configuration ARN does not exist."
Why: same client consequence as Cause 1, on the revision-listing path — a tool that enumerates revisions to decide whether a configuration still exists sees a 400 caller error and cannot conclude the configuration is gone.
Fix: the ListConfigurationRevisions handler in the kafka crate must raise the 404 NotFoundException form for an unresolvable Arn rather than deferring to the shared BadRequestException used by DescribeConfiguration/UpdateConfiguration.
Traces: kafka.update-configuration-after-delete-completes-rejected.

Neither cause is covered by an existing issue: the open configuration-family issues 20261102T083811Z-kafka-createconfiguration-s-unsupported-kafkaversions-refusal-message-is-the.md (CreateConfiguration KafkaVersions refusal wording), 20261114T065925Z-kafka-msk-asynchronous-lifecycles-never-settle-channel-configuration-delete.md (DELETING never settles) and 20261229T143122Z-iam-kafka-msk-configuration-operations-are-served-without-iam-authorization.md (missing IAM gate) are neighbours only, and none carries either check's replay key.

## Evidence
Suite simparity-behavioral-aws-v1: 241/298 passed (80.9%), 54 mismatched, 3 errored, 0 skipped, 0 unloadable. Service heading `### kafka`: 234/277 (84%), 43 failed — 36 of them marked OWNED by an open issue and skipped.

[mismatch] kafka.configuration-name-held-while-deleting-then-reusable-with-new-arn
  Detail, verbatim (tail): File "check_kafka_configuration_name_held_while_deleting_then_reusable_with_new_arn.py", line 142, in run / assert got == _SUPERSEDED, f"{what} on the deleted ARN after its name was reused answered {got!r}" / AssertionError: DescribeConfiguration on the deleted ARN after its name was reused answered (400, 'BadRequestException', 'Configuration ARN does not exist.')
  Expected (AWS): (404, 'NotFoundException', 'The requested resource doesn’t exist.') for DescribeConfiguration, DescribeConfigurationRevision(Revision=1) and UpdateConfiguration on the superseded ARN.
  Actual (emulator): (400, 'BadRequestException', 'Configuration ARN does not exist.').
  Everything before this assertion passed: the create answered ACTIVE with an ARN of the form arn:<partition>:kafka:<region>:<account>:configuration/<name>/<uuid>-<n>, DeleteConfiguration answered State DELETING, re-using the name while DELETING was refused (409, 'ConflictException', 'A resource with this name already exists.'), the old ARN then stopped resolving with (400, 'BadRequestException', 'Configuration ARN does not exist.'), and the re-created configuration came back ACTIVE at revision 1 under a new ARN id segment.

[mismatch] kafka.update-configuration-after-delete-completes-rejected
  Detail, verbatim (tail): File "check_kafka_update_configuration_after_delete_completes_rejected.py", line 87, in run / assert late_list == _REVISIONS_GONE, f"ListConfigurationRevisions after the delete gave {late_list!r}" / AssertionError: ListConfigurationRevisions after the delete gave ('BadRequestException', 'Configuration ARN does not exist.')
  Expected (AWS): ('NotFoundException', 'The requested resource doesn’t exist.') — HTTP 404.
  Actual (emulator): ('BadRequestException', 'Configuration ARN does not exist.') — HTTP 400.
  Earlier legs passed: UpdateConfiguration moved the live configuration to revision 2 holding message.max.bytes=2097164, DescribeConfiguration after the delete gave ('BadRequestException', 'Configuration ARN does not exist.'), and UpdateConfiguration after the delete gave the same BadRequestException form — so only the revision-listing leg diverges.

Per-run values that are NOT requirements: the generated configuration names, the ARN uuid-<n> id segments, the account id, region, timestamps and request ids. The two messages quoted above are FIXED TEXT in full — they interpolate nothing from the request or state.

Model evidence: services/service-com-amazonaws-kafka-kafka/smithy-model/com-amazonaws-kafka-kafka.json — DescribeConfiguration GET /v1/configurations/{Arn} code 200, errors BadRequestException 400, ForbiddenException 403, InternalServerErrorException 500, NotFoundException 404, ServiceUnavailableException 503, UnauthorizedException 401; ListConfigurationRevisions GET /v1/configurations/{Arn}/revisions code 200, same error set; UpdateConfiguration PUT /v1/configurations/{Arn} code 200, same error set. Both error shapes carry Message (jsonName message) and InvalidParameter (jsonName invalidParameter).

## Steps to Reproduce
1. Boot the emulator from this checkout with kafka mounted and confirm the kafka service answers.
2. Cause 1: CreateConfiguration(Name=N, KafkaVersions=['3.9.x'], ServerProperties=b'num.partitions=2\n') -> note ARN_OLD. DeleteConfiguration(Arn=ARN_OLD) and confirm it answers State DELETING. While DELETING, CreateConfiguration(Name=N, ...) again and confirm the 409 ConflictException 'A resource with this name already exists.'. Poll DescribeConfiguration(Arn=ARN_OLD) until it refuses.
3. CreateConfiguration(Name=N, KafkaVersions=['3.9.x'], ServerProperties=b'num.partitions=5\nlog.retention.hours=12\n') -> ARN_NEW with a different uuid-<n> id segment, State ACTIVE, LatestRevision.Revision 1.
4. Now call DescribeConfiguration(Arn=ARN_OLD), DescribeConfigurationRevision(Arn=ARN_OLD, Revision=1) and UpdateConfiguration(Arn=ARN_OLD, ServerProperties=...). Each must answer HTTP 404 / NotFoundException / 'The requested resource doesn’t exist.'; observe HTTP 400 / BadRequestException / 'Configuration ARN does not exist.'
5. Cause 2: CreateConfiguration(Name=M, KafkaVersions=['3.9.x'], ServerProperties=b'message.max.bytes=1048588\n') -> UpdateConfiguration to revision 2 -> DeleteConfiguration -> poll DescribeConfiguration until it refuses with 400/BadRequestException/'Configuration ARN does not exist.'
6. Call ListConfigurationRevisions(Arn=<that deleted ARN>). It must answer HTTP 404 / NotFoundException / 'The requested resource doesn’t exist.'; observe HTTP 400 / BadRequestException / 'Configuration ARN does not exist.'
7. Re-replay kafka.configuration-name-held-while-deleting-then-reusable-with-new-arn and kafka.update-configuration-after-delete-completes-rejected and confirm both pass.
