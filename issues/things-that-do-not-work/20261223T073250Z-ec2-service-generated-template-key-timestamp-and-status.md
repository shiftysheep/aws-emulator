Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-flow-log-athena-integration-template
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-flow-log-athena-integration-template ec2-instance-event-window-and-application-status-check-lifecycle
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|GetFlowLogsIntegrationTemplate|2xx->2xx|$.GetFlowLogsIntegrationTemplateResponse.result
Issue-Key: ec2|CreateApplicationStatusCheck|2xx->2xx|$.CreateApplicationStatusCheckResponse.applicationStatusCheck.applicationStatusCheckId
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: 105e7e79d0f8ad9edb876ce942240b732ad60ce6

# ec2 service-generated template key timestamp and status-check id formats diverge

> _Note: this issue was identified against the code base at commit `105e7e79d0f8ad9edb876ce942240b732ad60ce6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetFlowLogsIntegrationTemplate

## Description
TWO net-new causes in this service, both about a string the EC2 service itself mints into a successful response. A fixer must close both before submitting. Neither replay key is carried by an open issue (replay reports owned_by: [] for both).

Cause 1 of 2: GetFlowLogsIntegrationTemplate names the generated CloudFormation template object with the wrong timestamp format (fixture ec2-flow-log-athena-integration-template, step task#5).
AWS: recorded behavior only. Smithy: GetFlowLogsIntegrationTemplate takes FlowLogId (VpcFlowLogId, required), ConfigDeliveryS3DestinationArn (String, required) and IntegrateServices (required) and returns a single output member Result (xmlName 'result', String) with no modeled pattern; the naming rule is therefore only in the recording. The recorded response's Result is the HTTPS URL of an object the service wrote under the configured bucket, with key 'templates/VPCFlowLogsIntegrationTemplate_<flow-log-id>_<timestamp>.yml', where <timestamp> is rendered in the Java Date.toString() form 'EEE MMM d HH:mm:ss zzz yyyy' — fixed structure: day-of-week, month, day, HH:mm:ss, zone 'UTC', year, separated by single spaces and percent-encoded in the URL ('%20' for space, '%3A' for colon). The instant itself is per-run and is NOT a requirement; the FORMAT and the surrounding key template are.
Emulator: answers 200 but renders the timestamp as a compact ISO-8601 basic form, 'yyyyMMddTHHmmssZ' (e.g. '...fl-00000000000000098_20261223T072232Z.yml'), so the key contains no spaces or colons and no day-of-week/month name at all.
Why: the returned URL is the only handle a client has on the template object, and tooling that parses the key back (to recover the generation time, to match objects written by repeated calls, or to assert on the documented naming convention) cannot parse it; the key written into S3 differs from AWS's too, so a later ListObjectsV2/GetObject against the recorded key 404s.
Fix: the GetFlowLogsIntegrationTemplate handler's object-key construction (services/service-com-amazonaws-ec2-amazonec2/src/ops/get_flow_logs_integration_template.rs) — it must format the generation instant in AWS's Date.toString() form before building the key and the returned URL, and must write the object under that same key. Hostname, bucket name and the instant itself are environment-dependent and are not part of the requirement.
Traces: ec2-flow-log-athena-integration-template#task#5. The same wrong key is then observed in S3 at ec2-flow-log-athena-integration-template#task#6, filed separately under the s3 service.

Cause 2 of 2: CreateApplicationStatusCheck returns an applicationStatusCheckId that does not match the id shape the recorded response carries (fixture ec2-instance-event-window-and-application-status-check-lifecycle, step task#5).
AWS: recorded behavior only. Smithy: CreateApplicationStatusCheck returns ApplicationStatusCheck (ApplicationStatusCheckResponseObject) whose ApplicationStatusCheckId targets com.amazonaws.ec2#ApplicationStatusCheckId, a plain string with no @pattern or @length — so the id's form is fixed only by what AWS emits. Elsewhere in this same corpus the recorded ids for this resource are 'asc-' followed by 17 lowercase hex characters (e.g. asc-012f11ff74e21a675, asc-03990b1655dd977e0, asc-0399d6d0fc5e70f75). The fixture does not assert the literal value at this step — the recorded value is shape-asserted ('<shaped-not-asserted>') — and the emulator's value fails that shape assertion while every other member of the created check matches.
Emulator: answers 200 with applicationStatusCheck.applicationStatusCheckId = 'asc-0363cf140751ec909', which the step's shape assertion rejects; the step is the only divergence in that response.
Why: a client that validates or round-trips the id (passing it to AssociateApplicationStatusCheck / DescribeApplicationStatusChecks, or matching it against the documented EC2 resource-id form) is handed an id that does not have AWS's shape for this resource, so id-shape checks and ARN/id parsers fail against the emulator but pass against AWS.
Fix: the id mint used by CreateApplicationStatusCheck — store.mint_application_status_check_id(), called at services/service-com-amazonaws-ec2-amazonec2/src/ops/create_application_status_check.rs:538 — must produce the 'asc-' + 17-lowercase-hex form AWS uses for application status checks, from the same minting primitive the other EC2 resource ids use. The handler's validation and serialization are fine; only the minted value diverges.
Traces: ec2-instance-event-window-and-application-status-check-lifecycle#task#5.

## Evidence
Replay of trace set simparity-wire-aws-v1 (score 82.1%), two clusters, both verdict=mismatch, both status 200 vs 200, both with stub_path empty and owned_by empty.

Cause 1 — fixture ec2-flow-log-athena-integration-template, step task#5, operation GetFlowLogsIntegrationTemplate:
  $.GetFlowLogsIntegrationTemplateResponse.result: host_not_own
    expected 'https://<bucket>.s3.us-west-2.amazonaws.com/templates/VPCFlowLogsIntegrationTemplate_fl-00000000000000098_Mon%20Nov%2030%2021%3A31%3A27%20UTC%202026.yml'
    got      'https://<bucket>.s3.us-west-2.amazonaws.com/templates/VPCFlowLogsIntegrationTemplate_fl-00000000000000098_20261223T072232Z.yml'
  Fixed text of the key: 'templates/VPCFlowLogsIntegrationTemplate_', '_' and '.yml'. Variable parts taken from the request/state: the flow log id (fl-...) and the generation instant. The divergence is purely in how that instant is rendered — 'Mon Nov 30 21:31:27 UTC 2026' (percent-encoded) vs '20261223T072232Z'. The clock values themselves differ per run and are not asserted.

Cause 2 — fixture ec2-instance-event-window-and-application-status-check-lifecycle, step task#5, operation CreateApplicationStatusCheck:
  $.CreateApplicationStatusCheckResponse.applicationStatusCheck.applicationStatusCheckId: value_mismatch (expected '<shaped-not-asserted>', got 'asc-0363cf140751ec909')
  Corroborating recorded ids for this resource elsewhere in the same corpus: asc-012f11ff74e21a675, asc-03990b1655dd977e0, asc-0399d6d0fc5e70f75 ('asc-' + 17 lowercase hex).
  No other member of the created check diverged at this step.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1.
2. Cause 1: replay fixture ec2-flow-log-athena-integration-template through step task#5 — CreateFlowLogs followed by GetFlowLogsIntegrationTemplate with the flow log id and a ConfigDeliveryS3DestinationArn — and inspect GetFlowLogsIntegrationTemplateResponse.result: the object key's trailing timestamp segment is 'yyyyMMddTHHmmssZ' instead of AWS's 'EEE MMM d HH:mm:ss UTC yyyy' (percent-encoded) form.
3. Cause 2: replay fixture ec2-instance-event-window-and-application-status-check-lifecycle through step task#5 — CreateApplicationStatusCheck — and inspect applicationStatusCheck.applicationStatusCheckId; it fails the step's id-shape assertion while every other member matches.
