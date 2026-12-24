Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__medical-imaging.deploy-healthimaging-datastore-provisions-active-store
Issue-Key: cloudformation__medical-imaging.deploy-healthimaging-datastore-provisions-active-store|run#16|AssertionError|assert (out["CreatedAt"], out["UpdatedAt"]) == stamps, (
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.medicalimaging#AHIGatewayService
Issue-Commit: de2ca7cac0a5f29aff72e5da8ce85076e9f1079b

# cloudformation__medical-imaging: Fn::GetAtt CreatedAt/UpdatedAt on AWS::HealthImaging::Datastore drops trailing zeros from the millisecond field

> _Note: this issue was identified against the code base at commit `de2ca7cac0a5f29aff72e5da8ce85076e9f1079b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeStacks

## Description
Cause 1 of 1: the string CloudFormation publishes for the AWS::HealthImaging::Datastore CreatedAt / UpdatedAt attributes is not rendered with a fixed three-digit millisecond field.

AWS: medical-imaging GetDatastore returns datastoreProperties.createdAt and datastoreProperties.updatedAt as timestamps (Smithy: com.amazonaws.medicalimaging#DatastoreProperties$createdAt and $updatedAt both target the `Date` timestamp shape). CloudFormation exposes the same two values as the read-only String attributes CreatedAt and UpdatedAt of AWS::HealthImaging::Datastore, and renders them — recorded behavior only; the Smithy model does not fix the GetAtt string form — as an ISO-8601 UTC instant with a FIXED three-digit fractional-second field and a 'Z' suffix: `YYYY-MM-DDTHH:MM:SS.mmmZ`. The fixed text of the template is the `-`/`T`/`:`/`.`/`Z` punctuation and the three-digit millisecond field; the digits themselves are values taken from the service's stored timestamp for that data store, so only the WIDTH of the fractional field is the requirement, never the particular digits of one run. Trailing zeros are therefore significant: a timestamp whose milliseconds are 930 renders `.930Z`, not `.93Z`.

Emulator: the Outputs of the stack (read back with DescribeStacks after `!GetAtt Store.CreatedAt` / `!GetAtt Store.UpdatedAt`) carry the value with trailing zeros stripped from the fractional second — the replay observed `('2026-12-23T22:05:27.93Z', '2026-12-23T22:05:28.43Z')` where the live store read through medical-imaging GetDatastore gives the same two instants as `('2026-12-23T22:05:27.930Z', '2026-12-23T22:05:28.430Z')`. Everything else about the data store matches (Ref, DatastoreArn, DatastoreStatus, tags), so the divergence is purely the fractional-second rendering: the two sides disagree about the same instant.

Why: a client that reads a stack output and compares it to, or parses it alongside, the value medical-imaging itself serves gets a mismatch for every data store whose millisecond component ends in zero — roughly one store in ten for the last digit alone. Any consumer that treats the attribute as a fixed-width ISO-8601 instant (string equality against GetDatastore, a sort key, a regex or a strptime with `%f` over exactly three digits) breaks, and it breaks non-deterministically, only for the subset of timestamps with trailing zeros.

Fix: the serializer that renders the CreatedAt/UpdatedAt attribute strings for the AWS::HealthImaging::Datastore resource handler — it must zero-pad the fractional second to exactly three digits rather than formatting the value with its trailing zeros trimmed.

Traces: the failing behavioral check listed in trace_ids, under the suite heading `### cloudformation__medical-imaging`.

## Evidence
Check: cloudformation__medical-imaging.deploy-healthimaging-datastore-provisions-active-store [mismatch]

The check deploys a stack whose only resource is
  Store:
    Type: AWS::HealthImaging::Datastore
    Properties: { DatastoreName: <name>, Tags: {...} }
and whose Outputs include `CreatedAt: !GetAtt Store.CreatedAt` and `UpdatedAt: !GetAtt Store.UpdatedAt`. It then reads the live store with medical-imaging GetDatastore and renders createdAt/updatedAt as UTC with milliseconds.

Expected (AWS), for the same instants: ('<...>T<...>.930Z', '<...>T<...>.430Z') — a three-digit millisecond field.
Actual (emulator): ('<...>T<...>.93Z', '<...>T<...>.43Z')

Replay assertion:
  AssertionError: GetAtt CreatedAt/UpdatedAt ('2026-12-23T22:05:27.93Z', '2026-12-23T22:05:28.43Z') != ('2026-12-23T22:05:27.930Z', '2026-12-23T22:05:28.430Z')

(The date, time and digits above are this run's values; the requirement they violate is the fixed three-digit fractional-second field, not those particular digits.)

Status/error: the stack reaches CREATE_COMPLETE and DescribeStacks answers 200 — there is no refusal, only a wrong published string.

## Steps to Reproduce
1. Boot the emulator; create a stack with a single AWS::HealthImaging::Datastore resource and Outputs `!GetAtt Store.CreatedAt` and `!GetAtt Store.UpdatedAt`.
2. Wait for CREATE_COMPLETE, then read the stack Outputs with cloudformation DescribeStacks.
3. Call medical-imaging GetDatastore for the same datastoreId and format datastoreProperties.createdAt/updatedAt as UTC ISO-8601 with exactly three fractional digits and a 'Z'.
4. Compare: whenever the instant's millisecond component ends in one or more zeros, the GetAtt output string is shorter than the formatted service timestamp (e.g. '.93Z' vs '.930Z'). Equivalently, replay cloudformation__medical-imaging.deploy-healthimaging-datastore-provisions-active-store.
