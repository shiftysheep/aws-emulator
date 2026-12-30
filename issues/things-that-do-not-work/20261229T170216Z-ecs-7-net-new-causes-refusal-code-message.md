Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs.pid-mode-outside-host-and-task-rejected ecs.register-task-definition-ipc-mode-outside-host-task-none-rejected ecs.register-task-definition-volume-name-over-255-characters-rejected ecs.register-task-definition-without-a-family-rejected ecs.tag-resource-short-form-service-arn-rejected ecs.create-service-volume-configuration-on-a-volume-not-configured-at-launch-rejected ecs.container-start-timeout-under-two-seconds-rejected
Issue-Shape-Id: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Key: ecs.pid-mode-outside-host-and-task-rejected|run#12|AssertionError|assert got == want, f"pidMode 'container': got {got!r}, expected {want!r}"
Issue-Key: ecs.register-task-definition-ipc-mode-outside-host-task-none-rejected|run#11|AssertionError|assert got == expected, f"ipcMode=shared was refused with {got!r}, expected {expected!r}"
Issue-Key: ecs.register-task-definition-volume-name-over-255-characters-rejected|run#17|AssertionError|assert got == want, f"a {_LIMIT + 1}-character volume name gave {got!r}, expected {want!r}"
Issue-Key: ecs.register-task-definition-without-a-family-rejected|run#9|AssertionError|assert omitted == ("InvalidParameterException", _BLANK), (
Issue-Key: ecs.tag-resource-short-form-service-arn-rejected|run#19|AssertionError|assert got == ("InvalidParameterException", _EXPECTED_MESSAGE), (
Issue-Key: ecs.create-service-volume-configuration-on-a-volume-not-configured-at-launch-rejected|run#17|AssertionError|assert got == ("InvalidParameterException", _NOT_CONFIGURABLE), (
Issue-Key: ecs|RegisterTaskDefinition|ClientException
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: 6dd8c415b7c6c1662cda403bd0952b754e616442

# ecs: 7 net-new causes — refusal code/message templates diverge on RegisterTaskDefinition (pidMode, ipcMode, volume.name, family), TagResource and CreateService, and a bogus Fargate startTimeout cap refuses a value AWS accepts

> _Note: this issue was identified against the code base at commit `6dd8c415b7c6c1662cda403bd0952b754e616442`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RegisterTaskDefinition

## Description
Seven net-new root causes under the `### ecs` heading of this replay. Six are refusals that happen at the right moment but carry the wrong error code, the wrong message template, or another operation's message; the seventh is a cap the emulator invented, which refuses a registration AWS accepts. None of the listed failing checks carried an ALREADY FILED or an OWNED by marker.

=== Cause 1 of 7: an out-of-enum pidMode is refused with the wrong error code and an emulator-authored message. Failing check: ecs.pid-mode-outside-host-and-task-rejected.
AWS:      Smithy (com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113) models RegisterTaskDefinition.pidMode: PidMode, an enum whose only values are host and task; ClientException and InvalidParameterException are both modeled 400s. Recorded behavior: pidMode='container' is refused with HTTP 400 ClientException and the message `container is not a valid value for pidMode. The value must be one of [task,host]` — the template is `<value sent> is not a valid value for pidMode. The value must be one of [task,host]`, where the only variable part is the rejected value copied from the request, the member name and the bracketed list (in that order, no spaces) are fixed text, and there is no trailing period.
Emulator: HTTP 400 InvalidParameterException with `pid mode should be one of [host,task]` — the wrong error code (InvalidParameterException, not ClientException), prose that neither names the member as the API spells it (`pid mode` vs `pidMode`) nor echoes the rejected value, and the enum list in the opposite order.
Why:      a client branches on the error CODE first; it will not match its ClientException handler, so a mistyped namespace mode surfaces as a generic parameter error. The message is also what CloudFormation/CDK surface verbatim in stack events, so stack output carries wording no AWS runbook recognises, and the rejected value — the one piece of information a user needs — is lost.
Fix:      the RegisterTaskDefinition input validation in the ecs service (the pidMode enum check) — raise ClientException with AWS's exact template, interpolating the request's value.
Traces:   ecs.pid-mode-outside-host-and-task-rejected.

=== Cause 2 of 7: an out-of-enum ipcMode is refused with the wrong error code and an emulator-authored message. Failing check: ecs.register-task-definition-ipc-mode-outside-host-task-none-rejected.
AWS:      Smithy models RegisterTaskDefinition.ipcMode: IpcMode, an enum of host|task|none. Recorded behavior: ipcMode='shared' is refused with HTTP 400 ClientException and `shared is not a valid value for ipcMode. The value must be one of [task,host,none]` — same template as Cause 1 with this member's own bracketed list; only the rejected value is interpolated.
Emulator: HTTP 400 InvalidParameterException with `ipc mode should be one of [host,none,task]` — wrong code, wrong template, wrong list order, and the value sent is not echoed.
Why:      same as Cause 1. The two messages share a shape (`<member spelled with a space> should be one of [...]`), which suggests one generic enum-validator is answering for every enum member on this path, so every enum refusal of RegisterTaskDefinition will diverge the same way.
Fix:      the RegisterTaskDefinition input validation in the ecs service (the ipcMode enum check) — same correction as Cause 1; both are worth fixing in the shared enum-refusal helper rather than per member.
Traces:   ecs.register-task-definition-ipc-mode-outside-host-task-none-rejected.

=== Cause 3 of 7: a volume name longer than 255 characters is refused as containing invalid characters. Failing check: ecs.register-task-definition-volume-name-over-255-characters-rejected.
AWS:      Smithy models Volume.name with the doc "Up to 255 letters (uppercase and lowercase), numbers, underscores, and hyphens are allowed." Recorded behavior: a 256-character name built only from allowed characters is refused with HTTP 400 ClientException and `volume.name should be 255 characters or less.` — the whole sentence is fixed text, with the documented limit as the number; a 255-character name is accepted and reads back whole, with the container's mountPoint referencing it.
Emulator: HTTP 400 ClientException with `volume.name contains invalid characters.` — the right code, but the message of the CHARACTER-SET rule, not the LENGTH rule.
Why:      the two rules have different remedies (shorten the name vs. remove a character). A client told its name contains invalid characters will strip characters from an already-legal name and keep failing, and any test that asserts the length rule can never pass.
Fix:      the RegisterTaskDefinition volumes validation in the ecs service — evaluate the length rule and the character-set rule separately and emit each one's own sentence.
Traces:   ecs.register-task-definition-volume-name-over-255-characters-rejected.

=== Cause 4 of 7: a RegisterTaskDefinition with no family answers a generic constraint-violation message instead of AWS's sentence. Failing check: ecs.register-task-definition-without-a-family-rejected.
AWS:      Smithy models RegisterTaskDefinition.family: String required. Recorded behavior: a request sent with family omitted is refused with HTTP 400 InvalidParameterException and `Family can not be blank.` — entirely fixed text, including the spaced "can not".
Emulator: HTTP 400 InvalidParameterException with `1 validation error detected: Value null at 'family' failed to satisfy constraint: Member must not be null` — the generic framework-level required-member template, not this operation's message.
Why:      the code matches, so a client reaches its handler, but anything that matches on the message (log scrapers, user-facing surfacing, CloudFormation stack events) sees a sentence AWS never emits for this operation; the generic shape also implies every required-member refusal on this path reports the framework template rather than the service's own wording.
Fix:      the RegisterTaskDefinition input validation in the ecs service — emit AWS's `Family can not be blank.` for a missing or blank family, ahead of the generic required-member check.
Traces:   ecs.register-task-definition-without-a-family-rejected.

=== Cause 5 of 7: TagResource on a short-form service ARN answers 'Service not found.' instead of the long-ARN requirement. Failing check: ecs.tag-resource-short-form-service-arn-rejected.
AWS:      Smithy models TagResource{resourceArn: String required, tags: Tags required} with errors ClientException, ClusterNotFoundException, InvalidParameterException, ResourceNotFoundException (all client 400) besides AccessDeniedException/ServerException. Recorded behavior: tagging a service by its SHORT-form ARN (`arn:<partition>:ecs:<region>:<account>:service/<service-name>`, with no cluster segment) is refused with HTTP 400 InvalidParameterException and the message `Long arn format must be used for tagging operations` — entirely fixed text, no trailing period — while the same call on the long-form ARN (`.../service/<cluster>/<service-name>`) succeeds.
Emulator: HTTP 400 InvalidParameterException with `Service not found.` — the right code, but the message of a nonexistent resource, so the emulator reports the service as absent rather than the ARN form as unsupported.
Why:      the two conditions call for opposite actions. Told the service is not found, a client re-creates it or treats the tag as unapplicable; told the long ARN form is required, it rewrites the ARN and succeeds. This refusal is also the one tag-propagation tooling hits first when it has only a short ARN.
Fix:      the TagResource handler/validation in the ecs service — classify the ARN form before resolving the resource and emit AWS's long-ARN sentence for a short-form service ARN.
Traces:   ecs.tag-resource-short-form-service-arn-rejected.

=== Cause 6 of 7: CreateService's volumeConfigurations refusal answers UpdateService's sentence. Failing check: ecs.create-service-volume-configuration-on-a-volume-not-configured-at-launch-rejected.
AWS:      Smithy models CreateService.volumeConfigurations: ServiceVolumeConfigurations, whose shape is documented as "The configuration for a volume specified in the task definition as a volume that is configured at launch time", and Volume.configuredAtLaunch as the task-definition side of the same contract; InvalidParameterException is a modeled client 400. Recorded behavior: CreateService naming a volumeConfigurations entry for a volume the task definition does not declare with configuredAtLaunch=true is refused with HTTP 400 InvalidParameterException and the message `Volume configuration provided but no matching configuredAtLaunch volume found in task definition.` — entirely fixed text; nothing from the request is interpolated. This is NOT the sentence UpdateService uses for the same mistake (UpdateService answers `The volume name '<name>' in your request does not have a matching volume in your Task Definition that is configurable at launch.`); the two operations word this refusal differently.
Emulator: HTTP 400 InvalidParameterException with `The volume name 'workdisk' in your request does not have a matching volume in your Task Definition that is configurable at launch.` — UpdateService's template (with the request's volume name interpolated) served from CreateService. ('workdisk' is this run's volume name; the requirement is the surrounding fixed text, not that value.) Note: the resolved issue 20261226T180919Z-ecs-7-net-new-causes-continueservicedeployment-refuses-a corrected the UpdateService wording; this check is net-new and shows the corrected UpdateService sentence now also answering for CreateService, where AWS uses a different one.
Fix:      the CreateService volumeConfigurations validation in the ecs service — give CreateService its own sentence rather than sharing UpdateService's template, and keep the refusal ahead of any state change (no service record may be created).
Why:      a client that matches the documented CreateService message never recognises the refusal, and anyone reading the stack/API error is pointed at the request's volume name when the actual defect is a missing configuredAtLaunch flag in the task definition.
Traces:   ecs.create-service-volume-configuration-on-a-volume-not-configured-at-launch-rejected.

=== Cause 7 of 7: a Fargate container startTimeout above 120 seconds is refused by a cap AWS does not apply, and the under-2-second refusal cannot be reached at all. Failing check: ecs.container-start-timeout-under-two-seconds-rejected.
AWS:      Smithy models ContainerDefinition.startTimeout: BoxedInteger, documented as "Time duration (in seconds) to wait before giving up on resolving dependencies for a container" — it carries no range trait and no 120-second ceiling (the 120-second maximum AWS documents belongs to stopTimeout on Fargate, a different member). Recorded behavior: on a FARGATE-requiring revision, startTimeout values of 2, 120 AND 121 are all accepted and read back unchanged through DescribeTaskDefinition, as is 2 on an EC2-only revision; only values BELOW 2 are refused, with HTTP 400 ClientException and `Granular start timeout on container '<container name>' must be at least 2 seconds.` — the fixed text is `Granular start timeout on container '` and `' must be at least 2 seconds.`, and the only variable part is the container's own name from the request.
Emulator: the check dies on a raw botocore error out of RegisterTaskDefinition — `An error occurred (ClientException) when calling the RegisterTaskDefinition operation: Tasks using the Fargate launch type must have a container start timeout of less than 120 seconds.` — i.e. the emulator applies a <120s ceiling to startTimeout on Fargate and refuses a value AWS accepts. Because the refusal lands on a setup registration, the whole scenario stops before the genuine lower-bound refusal (startTimeout of 1 and 0) is ever exercised, so the correctness of that message is unverified here too.
Why:      a valid dependency timeout is rejected: a client that sets a start timeout above two minutes (perfectly legal on AWS, and common for slow init containers) cannot register its task definition at all against the emulator, and the wording also mis-attributes a stopTimeout rule to startTimeout, so the message points at the wrong member.
Fix:      the RegisterTaskDefinition container-definition validation in the ecs service — drop the invented startTimeout upper bound (keep any genuine stopTimeout ceiling on its own member) and keep only the at-least-2-seconds rule, with AWS's sentence and the container name interpolated.
Traces:   ecs.container-start-timeout-under-two-seconds-rejected.

## Evidence
Cause 1 — [mismatch] ecs.pid-mode-outside-host-and-task-rejected
  expected: ('ClientException', 'container is not a valid value for pidMode. The value must be one of [task,host]')
  actual:   ('InvalidParameterException', 'pid mode should be one of [host,task]')
  AssertionError: pidMode 'container': got ('InvalidParameterException', 'pid mode should be one of [host,task]')
  Smithy: PidMode enum values [host, task]; ClientException errorKind client, httpError 400.

Cause 2 — [mismatch] ecs.register-task-definition-ipc-mode-outside-host-task-none-rejected
  expected: ('ClientException', 'shared is not a valid value for ipcMode. The value must be one of [task,host,none]')
  actual:   ('InvalidParameterException', 'ipc mode should be one of [host,none,task]')
  Smithy: IpcMode enum values [host, task, none].

Cause 3 — [mismatch] ecs.register-task-definition-volume-name-over-255-characters-rejected
  expected: ('ClientException', 'volume.name should be 255 characters or less.')
  actual:   ('ClientException', 'volume.name contains invalid characters.')
  AssertionError: a 256-character volume name gave ('ClientException', 'volume.name contains invalid characters.')
  Smithy: Volume.name doc "Up to 255 letters (uppercase and lowercase), numbers, underscores, and hyphens are allowed."

Cause 4 — [mismatch] ecs.register-task-definition-without-a-family-rejected
  expected: ('InvalidParameterException', 'Family can not be blank.')
  actual:   ('InvalidParameterException', "1 validation error detected: Value null at 'family' failed to satisfy constraint: Member must not be null")
  Smithy: RegisterTaskDefinition.family required.

Cause 5 — [mismatch] ecs.tag-resource-short-form-service-arn-rejected
  expected: ('InvalidParameterException', 'Long arn format must be used for tagging operations')
  actual:   ('InvalidParameterException', 'Service not found.')
  AssertionError: tagging the service by its short ARN was refused with ('InvalidParameterException', 'Service not found.')

Cause 6 — [mismatch] ecs.create-service-volume-configuration-on-a-volume-not-configured-at-launch-rejected
  expected: ('InvalidParameterException', 'Volume configuration provided but no matching configuredAtLaunch volume found in task definition.')
  actual:   ('InvalidParameterException', "The volume name 'workdisk' in your request does not have a matching volume in your Task Definition that is configurable at launch.")
  ('workdisk' is this run's request value; the divergence is the surrounding fixed text, which is UpdateService's.)

Cause 7 — [error] ecs.container-start-timeout-under-two-seconds-rejected
  botocore.errorfactory.ClientException: An error occurred (ClientException) when calling the RegisterTaskDefinition operation: Tasks using the Fargate launch type must have a container start timeout of less than 120 seconds.
  The check registers startTimeout 2, 120 and 121 on a FARGATE revision expecting all three to be accepted and to read back unchanged, then expects ('ClientException', "Granular start timeout on container 'warmup' must be at least 2 seconds.") for 1 and 0. The emulator refuses one of the accepted values, so the scenario aborts in setup.
  Smithy: ContainerDefinition.startTimeout is BoxedInteger with no range constraint; the documented 120-second Fargate maximum applies to stopTimeout.

## Steps to Reproduce
Each cause is a single refused call; assert the (code, message) pair exactly and confirm the refused call changed nothing.

1. Cause 1: RegisterTaskDefinition(family=F, containerDefinitions=[{name,image,memory:128}], pidMode='container') -> expect 400 ClientException 'container is not a valid value for pidMode. The value must be one of [task,host]'; then pidMode='task' is accepted as the NEXT revision number (the refusal consumes none).
2. Cause 2: same with ipcMode='shared' -> expect 400 ClientException 'shared is not a valid value for ipcMode. The value must be one of [task,host,none]'; ListTaskDefinitions(familyPrefix=F) must still show only the accepted revisions.
3. Cause 3: RegisterTaskDefinition with volumes=[{'name': 'a'*255}] and a mountPoint referencing it -> accepted, name reads back whole; repeat with 'a'*256 -> expect 400 ClientException 'volume.name should be 255 characters or less.'
4. Cause 4: RegisterTaskDefinition with family omitted (parameter validation disabled client-side) -> expect 400 InvalidParameterException 'Family can not be blank.'
5. Cause 5: create a cluster and a service in it; TagResource(resourceArn='arn:<partition>:ecs:<region>:<account>:service/<service-name>', tags=[{key,value}]) -> expect 400 InvalidParameterException 'Long arn format must be used for tagging operations'; the same call on '.../service/<cluster>/<service-name>' must succeed and the tag must be listable.
6. Cause 6: register two EC2/bridge revisions of one family — a plain one, and one declaring volumes=[{'name':'workdisk','configuredAtLaunch':true}] — then CreateService(cluster, serviceName, taskDefinition=<the revision WITHOUT configuredAtLaunch>, volumeConfigurations=[{'name':'workdisk','managedEBSVolume':{...,'roleArn':<ecs.amazonaws.com role>}}]) -> expect 400 InvalidParameterException 'Volume configuration provided but no matching configuredAtLaunch volume found in task definition.' and DescribeServices must report the service MISSING (nothing created).
7. Cause 7: RegisterTaskDefinition(requiresCompatibilities=['FARGATE'], networkMode='awsvpc', cpu='256', memory='512', containerDefinitions=[{name:'warmup', startTimeout:121, ...}, {name:'app', dependsOn:[{containerName:'warmup',condition:'COMPLETE'}]}]) -> must be ACCEPTED, and DescribeTaskDefinition must read startTimeout back as 121; same for 2 and 120, and for 2 on an EC2-only revision. Then startTimeout=1 and startTimeout=0 -> expect 400 ClientException "Granular start timeout on container 'warmup' must be at least 2 seconds." on both Fargate and EC2 families, with no revision stored.
8. Re-replay all seven checks listed in trace_ids.
