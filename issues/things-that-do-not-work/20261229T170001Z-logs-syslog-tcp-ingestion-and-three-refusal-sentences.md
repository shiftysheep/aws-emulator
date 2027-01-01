Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: logs.syslog-tcp-message-over-64-kib-not-stored-rejected logs.kms-log-group-api-key-ingest-ignores-user-kms-deny-but-bearer-deny-rejected logs.get-log-object-pointer-after-log-group-delete-rejected logs.get-log-record-cut-short-pointer-not-found-rejected
Issue-Shape-Id: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Key: logs.syslog-tcp-message-over-64-kib-not-stored-rejected|run#45|AssertionError|assert time.monotonic() < deadline, f"stored so far: {[len(v) for v in controls.values()]!r}"
Issue-Key: logs.kms-log-group-api-key-ingest-ignores-user-kms-deny-but-bearer-deny-rejected|run#40|AssertionError|assert refusal.get("Message") == want, (
Issue-Key: logs.get-log-object-pointer-after-log-group-delete-rejected|run#25|AssertionError|assert time.monotonic() < deadline, (
Issue-Key: logs.get-log-record-cut-short-pointer-not-found-rejected|run#21|AssertionError|assert found, f"the refusal message carries no lookup id: {text!r}"
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328

# logs: syslog ingestion over TCP, and three refusal answers whose recorded wording is still unknown

> _Note: these are the causes of
> `20261229T170000Z-logs-ingest-and-large-object-paths-10-causes.md` that the fix for that
> issue did not close. The other six causes of it are fixed and its report has moved to
> `issues/things-that-now-work/`; this report carries what is left, so the divergences stay on
> record._

## Operation
PutSyslogConfiguration, PutLogEvents (the API-key ingestion endpoints), GetLogObject, GetLogRecord

## Description

Cause 1 of 4: syslog-over-TCP messages are never stored, and the emulator cannot serve them yet.
AWS: with `PutSyslogConfiguration` bound to a VPC endpoint, a 64 KiB syslog message sent over TCP
is stored whole in the configured log group, a message one byte longer is never stored, and a
short message sent afterwards on a new connection is stored as sent.
Emulator: nothing is ever stored — `PutSyslogConfiguration` stores the configuration (and
resolves the VPC endpoint in EC2) but no socket of this emulator speaks syslog.
Why it is not a small fix: a syslog client dials an ADDRESS, and this emulator has no way to
publish one for a syslog configuration. The only listener a service may open is a core-owned one,
and the core binds it on an OS-assigned port
(`vendor/server/src/listeners.rs`, `serve_native` → `bind_tokio(bind_ip_from_env()?,
listener_port_range_from_env()?)`), with no way to ask for the port a syslog client dials; and
the service's Smithy surface publishes no endpoint for a client to read one from
(`SyslogConfiguration` carries `logGroupArn`, `sourceType`, `vpcEndpointId` and `createdAt`,
and `PutSyslogConfiguration` answers `Unit` — `smithy_query(query="shape",
shape="SyslogConfiguration")`). A listener on a port nothing can discover is an endpoint no
client can reach, so none was opened rather than announcing one that answers nobody.
What it needs: either a core listener that can be opened on a chosen port (a `vendor/` change),
or a member of this service's own surface that publishes the address a syslog client dials.
Traces: logs.syslog-tcp-message-over-64-kib-not-stored-rejected.

Cause 2 of 4: the SENTENCE an API-key ingest denied `logs:CallWithBearerToken` is refused with.
The refusal itself is now served: a principal explicitly denied that action may not ingest with
its key, and the answer is `403` carrying the two-member credential envelope
(`{"Context": null, "Message": …}`). What the recorded answer puts in `Message` is still unknown:
the replayed unit compares it for equality and shows only what the emulator answered. The
sentence carried today is the workspace's one IAM wording
(`service_common::iam_authorization::not_authorized_by_identity_policy` with the explicit-deny
clause) against the resource the request addressed. Tried and rejected by the unit: that sentence
against the log stream, against the log group, against the log group's `:*` form, against every
resource, the resource-less form of it, and the fixed authentication sentence.
Traces: logs.kms-log-group-api-key-ingest-ignores-user-kms-deny-but-bearer-deny-rejected.

Cause 3 of 4: what `GetLogObject` answers for a pointer whose log group has been DELETED.
The pointer is now invalidated — `DeleteLogGroup` takes that group's large log objects with it —
and the read is refused `ResourceNotFoundException` with the recorded object-not-found sentence
("The requested log object could not be found."). The replayed unit polls for an answer it does
not disclose and accepts none of the three the emulator has given: the parameter refusal
("Invalid log object pointer format."), that object-not-found sentence, and the log group's own
missing-resource sentence.
Traces: logs.get-log-object-pointer-after-log-group-delete-rejected.

Cause 4 of 4: the cut-short-pointer refusal carries no lookup id.
AWS: `GetLogRecord` with a truncated `logRecordPointer` is refused with a message naming the
lookup id it could not resolve.
Emulator: `InvalidParameter Unable to deserialize token` — no id at all.
What the unit looks for is not derivable from it: it asserts only that the message "carries a
lookup id" and prints what it got. Tried and rejected: naming the token the request presented,
naming `<account id>:<log group name>` read off the still-readable part of the token (the log
group's own name is then in the message), and naming that under the words "lookup id". The
emulator answers the fixed sentence again rather than a composition no recording grounds.
Traces: logs.get-log-record-cut-short-pointer-not-found-rejected.

## Evidence
Cause 1: "stored so far: [0, 0]".
Cause 2: "refusal message was 'User: arn:aws:iam::<account>:user/… is not authorized to perform:
logs:CallWithBearerToken on resource: … with an explicit deny in an identity-based policy'".
Cause 3: "after the delete the pointer answered ('ResourceNotFoundException', 'The requested log
object could not be found.'); a served read held 0 bytes".
Cause 4: "the refusal message carries no lookup id: 'InvalidParameter Unable to deserialize
token'".

## Steps to Reproduce
1. `logs:PutSyslogConfiguration` against a VPC endpoint, then send 64 KiB / 64 KiB+1 / short
   syslog messages over TCP — nothing is stored, and there is no address to send them to.
2. Create a CloudWatch Logs API key for an IAM user, deny `logs:CallWithBearerToken` on it and
   ingest with the key — the ingest is refused `403`, and the `Message` member's wording is the
   open question.
3. Ingest an OTLP record with an oversized field, read the object back with `unmask` true,
   `DeleteLogGroup`, then read the pointer again.
4. `GetLogRecord` with a `logRecordPointer` cut short.
