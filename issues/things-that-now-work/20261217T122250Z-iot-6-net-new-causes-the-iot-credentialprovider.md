Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iot.snapshot-group-job-withholds-a-thing-added-later-while-a-continuous-twin-reaches-it iot.list-jobs-summary-agrees-with-describe-job-once-completed iot.deleted-thing-leaves-its-groups-and-recreated-name-joins-none iot.create-thing-conflicting-type-fails iot.create-thing-unknown-billing-group-rejected-known-group-read-back iot.list-thing-types-item-agrees-with-describe-through-deprecation iot.list-things-item-agrees-with-describe-thing iot.thing-type-create-properties-read-back-member-by-member iot.thing-type-create-response-identifies-the-type iot.thing-type-mqtt5-configuration-update-preserves-other-properties iot.update-thing-type-unknown-name-rejected
Issue-Shape-Id: com.amazonaws.iot#AWSIotService
Issue-Key: iot.snapshot-group-job-withholds-a-thing-added-later-while-a-continuous-twin-reaches-it|_latency#13|Timeout|time.sleep(poll_s)
Issue-Key: iot.list-jobs-summary-agrees-with-describe-job-once-completed|run#9|Timeout|time.sleep(2)
Issue-Key: iot.deleted-thing-leaves-its-groups-and-recreated-name-joins-none|_converge#18|Timeout|time.sleep(2)
Issue-Finder-Service: com.amazonaws.iot#AWSIotService
Issue-Trace-Services: com.amazonaws.iot#AWSIotService
Issue-Commit: 8d6f761c2c5f4ef419d0f48181a9990a8c596336

# iot: 6 net-new causes — the iot:CredentialProvider endpoint answers 404 UnknownService, fleet provisioning over MQTT never replies on $aws/certificates/create/cbor, and four job/thing-group scenarios never converge

> _RESOLUTION: four of the six causes are closed — Cause 3 (a CONTINUOUS group job reaching a thing added
> later), Cause 4 (a SNAPSHOT job over an empty thing group never completing), Cause 5 (DeleteThing leaving a
> thing in its groups) and Cause 6 (the conflicting-thing-type create) — and their replay keys pass. Cause 1
> (the iot:CredentialProvider credential exchange) and Cause 2 (the CBOR half of the reserved
> fleet-provisioning topics) are NOT closed: both need the X.509 client certificate of a device's connection,
> which no handler in this emulator can be given while the core's one rustls server configuration is built
> `with_no_client_auth()` (`vendor/server/src/tls_certificate_authority.rs:92-100`) and the in-band upgrader
> drops the connection that would carry it (`vendor/server/src/listeners.rs:264-279`). Those two are SPLIT OUT
> and kept open, with this report's three still-failing replay keys, in
> `issues/things-that-do-not-work/20261217T122250Z-iot-the-credential-provider-exchange-and-the-cbor-fleet-provisioning-half-are-blocked.md`;
> nothing here claims them as fixed._

> _Note: this issue was identified against the code base at commit `8d6f761c2c5f4ef419d0f48181a9990a8c596336`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeEndpoint

## Description
Six independent root causes in the iot service, all on paths where the emulator answers nothing usable rather than answering wrongly. Each must be closed separately.

=== Cause 1 of 6: the published iot:CredentialProvider address serves no credential exchange ===
AWS: recorded behavior only — DescribeEndpoint(endpointType='iot:CredentialProvider') returns a host that serves GET /role-aliases/{roleAlias}/credentials over mutual TLS. With an ACTIVE certificate carrying a policy that grants iot:AssumeRoleWithCertificate on the alias ARN, the exchange answers HTTP 200 with a credentials object (accessKeyId, secretAccessKey, sessionToken, expiration), and the credential lifetime equals the alias's credentialDurationSeconds (900 s, then 1800 s after UpdateRoleAlias). When the alias's credentialDurationSeconds exceeds the role's MaxSessionDuration the exchange answers HTTP 400 with body message "The requested CredentialDurationSeconds exceeds the MaxSessionDuration set for the role" and no credentials member, while the alias itself keeps the duration it was created with.
Emulator: every request to that path answers HTTP 404 with body {"__type":"UnknownService","message":"could not resolve a target service from the request (no SigV4 credential scope, X-Amz-Target, or Host header)"} — the generic no-service-resolved response of the front door, so the credentials-provider API is not routed at the address DescribeEndpoint publishes. Neither the 200 control exchange nor the 400 over-max refusal can occur.
Why: no device can obtain temporary AWS credentials from its certificate, and a client cannot tell "duration too long" from "endpoint does not exist".
Fix: the request router for the published iot:CredentialProvider address, plus the role-alias credential-exchange handler (duration bound against the role's MaxSessionDuration). The open issues 20261216T210048Z-iam-iot-sts-iot-the-iot-credentials-provider-endpoint-is-not.md, 20261111T093215Z-iot-3-net-new-causes-the-published-endpoint.md and 20261114T082236Z-iot-credential-provider-mtls-exchange-is-vendor-blocked.md describe the same unrouted endpoint from other suites but do not carry these two checks' replay keys.
Traces: iot.role-alias-duration-above-role-max-session-rejected, iot.role-alias-duration-sets-vended-credential-expiry.

=== Cause 2 of 6: fleet provisioning over MQTT never replies on $aws/certificates/create/cbor ===
AWS: recorded behavior only — a claim-authenticated MQTT session that publishes to the reserved topic $aws/certificates/create/cbor receives a CBOR reply on $aws/certificates/create/cbor/accepted carrying certificatePem, certificateId and certificateOwnershipToken; a publish in an unknown payload format is answered on the .../rejected topic.
Emulator: no reply arrives on $aws/certificates/create/cbor within 30 s, so neither the CBOR acceptance nor the unknown-format rejection can be observed.
Why: a device cannot provision itself over MQTT using the CBOR fleet-provisioning API at all.
Fix: the broker's reserved-topic handling for the fleet-provisioning MQTT API — serve $aws/certificates/create/cbor (and its JSON twin) with accepted/rejected replies.
Traces: iot.register-thing-over-mqtt-serves-cbor-and-rejects-an-unknown-payload-format.

=== Cause 3 of 6: a CONTINUOUS group job does not roll out to a thing added to its target group later ===
AWS: a CONTINUOUS job targeting a thing group creates a QUEUED execution for a thing added to that group after the job was created, while a SNAPSHOT twin on the same group does not; the continuous job's jobProcessDetails.numberOfQueuedThings reaches 2 and the snapshot job's stays 1.
Emulator: the check reaches no verdict — it is killed at its 60 s budget while polling ListJobExecutionsForThing for the late-added thing (the check's own convergence budget is 180 s). The only evidence is the timeout: nothing ever showed the continuous job reaching the added thing.
Why: group-targeted continuous rollouts, the mechanism for enrolling new devices into an in-flight job, cannot be relied on.
Fix: the job rollout/state that evaluates CONTINUOUS targetSelection against thing-group membership changes (AddThingToThingGroup must enqueue executions for continuous jobs on that group).
Traces: iot.snapshot-group-job-withholds-a-thing-added-later-while-a-continuous-twin-reaches-it.

=== Cause 4 of 6: a SNAPSHOT job on an empty thing group never reaches COMPLETED ===
AWS: a SNAPSHOT job whose target thing group has no members completes by itself; DescribeJob then reports status COMPLETED with completedAt >= createdAt and isConcurrent absent/false, and the ListJobs summary agrees with DescribeJob on every shared member including lastUpdatedAt.
Emulator: the check reaches no verdict — killed at its 60 s budget while polling DescribeJob/ListJobs for COMPLETED (its own budget is 120 s). The only evidence is the timeout: the job was never observed completing.
Why: a job with nothing to do never terminates, so any caller that waits for a job to finish hangs.
Fix: the job state machine — a snapshot job with zero executions must transition to COMPLETED and stamp completedAt, and ListJobs must mirror DescribeJob.
Traces: iot.list-jobs-summary-agrees-with-describe-job-once-completed.

=== Cause 5 of 6: thing-group and billing-group listings do not settle after DeleteThing and re-create ===
AWS: deleting a thing drops it from ListThingsInThingGroup and ListThingsInBillingGroup (leaving the other member listed), and a thing re-created under the same name reads back with no billingGroupName and no thing groups, while the untouched thing keeps its group.
Emulator: the check reaches no verdict — killed at its 60 s budget while polling those listings (its own convergence budget is 90 s). The only evidence is the timeout: the listings were never observed reaching the post-delete state.
Why: a caller cannot tell whether a deleted thing's group memberships are released, and a re-created name may inherit the deleted thing's memberships.
Fix: DeleteThing's state — drop the thing from every thing group and its billing group, and keep the group listings consistent with that.
Traces: iot.deleted-thing-leaves-its-groups-and-recreated-name-joins-none.

=== Cause 6 of 6: the conflicting-thing-type create check never completes ===
AWS: CreateThing on an existing thing name with a different thingTypeName is refused with ResourceAlreadyExistsException "Thing <thingName> already exists in account with different attributes", and DescribeThing afterwards still reports no thingTypeName. The scenario also exercises DeprecateThingType followed by DeleteThingType.
Emulator: the check reaches no verdict — its process outlived the 60 s budget and was killed. The body itself is a handful of calls, so the stall is in the DeprecateThingType/DeleteThingType sequence the scenario drives (the loop retries DeleteThingType on InvalidRequestException). The only evidence is the timeout, so the refusal's code and message and the post-refusal DescribeThing were never graded.
Why: neither the conflicting-create refusal nor the thing-type deprecate/delete lifecycle can be confirmed.
Fix: CreateThing's conflict validation and the DeprecateThingType/DeleteThingType handlers — one of these calls does not return in bounded time.
Traces: iot.create-thing-conflicting-type-fails.

## Evidence
Cause 1 — GET <iot:CredentialProvider host>/role-aliases/<alias>/credentials: expected HTTP 200 with credentials.accessKeyId and a lifetime within 60 s of the alias's credentialDurationSeconds (900, then 1800), and HTTP 400 with message 'The requested CredentialDurationSeconds exceeds the MaxSessionDuration set for the role' for the over-max alias; actual HTTP 404 '{"__type":"UnknownService","message":"could not resolve a target service from the request (no SigV4 credential scope, X-Amz-Target, or Host header)"}' (lifetime None).

Cause 2 — 'no reply to \'$aws/certificates/create/cbor\' within 30.0s'.

Cause 3 — 'Check timed out after 60.0s' while polling ListJobExecutionsForThing for the continuous job's execution on the thing added to the target group after the job was created.

Cause 4 — 'Check timed out after 60.0s' while polling DescribeJob/ListJobs for status COMPLETED on a snapshot job over an empty thing group.

Cause 5 — 'Check timed out after 60.0s' while polling ListThingsInThingGroup / ListThingsInBillingGroup after DeleteThing.

Cause 6 — 'the check timed out: its process outlived its 60s budget and was killed'.

## Steps to Reproduce
1. Boot the emulator and replay the behavioral suite.
2. Cause 1: create a role, role alias (credentialDurationSeconds=900) and an ACTIVE certificate with a policy granting iot:AssumeRoleWithCertificate on the alias ARN; resolve DescribeEndpoint(endpointType='iot:CredentialProvider') and GET /role-aliases/<alias>/credentials over mTLS. Repeat with an alias whose credentialDurationSeconds (7200) exceeds the role's MaxSessionDuration.
3. Cause 2: open a claim-certificate MQTT session, subscribe to $aws/certificates/create/cbor/accepted and /rejected, and publish an empty CBOR payload to $aws/certificates/create/cbor.
4. Cause 3: create a thing group with one member, create a SNAPSHOT job and a CONTINUOUS job on the group ARN, then AddThingToThingGroup a second thing and poll ListJobExecutionsForThing on it.
5. Cause 4: CreateThingGroup with no members, CreateJob targeting its ARN with targetSelection='SNAPSHOT', then poll DescribeJob and ListJobs for COMPLETED.
6. Cause 5: put two things in a thing group and a billing group, DeleteThing one of them, poll ListThingsInThingGroup / ListThingsInBillingGroup, then CreateThing the same name again and read DescribeThing / ListThingGroupsForThing.
7. Cause 6: CreateThingType, CreateThing(name), then CreateThing(name, thingTypeName=<type>); afterwards DeprecateThingType and DeleteThingType.
