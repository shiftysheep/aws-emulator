Issue-Source: trace-sweep-divergence
Issue-Trace: license-manager-create-license-validity-begin-length
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: license-manager-create-license-validity-begin-length license-manager-create-license-validity-end-offset-grammar
Issue-Shape-Id: com.amazonaws.licensemanager#AWSLicenseManager
Issue-Key: license-manager|GetLicense|2xx->2xx|$.License.Validity.Begin
Issue-Key: license-manager|GetLicense|2xx->2xx|$.License.Validity.End
Issue-Finder-Service: com.amazonaws.licensemanager#AWSLicenseManager
Issue-Trace-Services: com.amazonaws.licensemanager#AWSLicenseManager
Issue-Commit: d187cd762d4e36d5493388cdb91e1009fda10cd0

# license-manager re-renders Validity bounds in UTC, dropping the zone offset the license was created with

> _Note: this issue was identified against the code base at commit `d187cd762d4e36d5493388cdb91e1009fda10cd0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetLicense

## Description
One fault, reported by the corpus as two clusters (one per bound of DatetimeRange). Both must be closed before this issue is submitted.

Cause 1 of 2: Validity.Begin is rewritten to UTC (fixture license-manager-create-license-validity-begin-length, step task#4, GetLicense).
Cause 2 of 2: Validity.End is rewritten to UTC the same way (fixture license-manager-create-license-validity-end-offset-grammar, step task#3, GetLicense).

AWS: Smithy: License.Validity is a DatetimeRange whose Begin (@required) and End target ISO8601DateTime — a STRING shape (@length 0..50) whose pattern explicitly admits either a 'Z' or a '+hh:mm'/'-hh:mm' zone offset as the final group. It is not a timestamp shape, so the service has no modelled licence to re-render it. The recording shows AWS reporting each bound as the CreateLicense request wrote it: a bound submitted with a non-UTC offset comes back carrying that same offset and the same local time-of-day.
Emulator: GetLicense parses each bound and re-renders it as a Z-suffixed UTC instant at millisecond precision, so a bound submitted as '<date>T08:30:00.000+02:00' is reported as the shifted UTC text '<date>T06:30:00.000Z'. Status is 200 in both the recording and the emulator; only the member value diverges. The rewriting is deliberate in state::license_validity / rendered_range_bound, which document it as a service-wide normalisation the model does not support.
Why: a client that round-trips, string-compares or re-submits the validity it created (and any UI showing the licence's local validity window) sees a different string and a different wall-clock time than AWS returns; equality against the value the client supplied fails on every license created with a non-UTC offset.
Fix: the License read-shape serializer in this service's state module — report the stored bound text verbatim (store it as submitted) rather than parsing and re-rendering it in UTC. Only genuinely service-minted instants (License.CreateTime) are the service's own to format.
Traces: license-manager-create-license-validity-begin-length#task#4, license-manager-create-license-validity-end-offset-grammar#task#3.

## Evidence
Cluster 1 — fixture license-manager-create-license-validity-begin-length, step task#4, GetLicense, expected 200 / actual 200:
  $.License.Validity.Begin: expected '2026-03-01T08:30:00.000+02:00', got '2026-03-01T06:30:00.000Z' (the date and the +02:00 offset are that run's request values; the requirement is that the offset and local time-of-day the request supplied are preserved).
Cluster 2 — fixture license-manager-create-license-validity-end-offset-grammar, step task#3, GetLicense, expected 200 / actual 200:
  $.License.Validity.End: expected '2098-03-15T08:00:00.000+05:30', got '2098-03-15T02:30:00.000Z'.
Model: smithy_query shape=DatetimeRange,ISO8601DateTime — ISO8601DateTime is type 'string', @length 0..50, pattern '...(Z|[+-](?:2[ 0-3]|[0-1][0-9]):[0-5][0-9])+$' (an offset is admitted); DatetimeRange.Begin is @required.
Code: services/service-com-amazonaws-licensemanager-awslicensemanager/src/state.rs lines 2837-2858 — license_validity() maps each bound through rendered_range_bound(), which parses the instant and re-renders it via service_common::date_time_json at millisecond precision in UTC; CreateLicense (src/ops/create_license.rs line 229) stores input.validity verbatim, so the rewriting is on the read/serialize side.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus).
2. Replay fixture license-manager-create-license-validity-begin-length through step task#4: CreateLicense with Validity.Begin carrying a non-UTC offset (e.g. '<date>T08:30:00.000+02:00'), then GetLicense on the minted ARN and compare $.License.Validity.Begin with the text submitted.
3. Replay fixture license-manager-create-license-validity-end-offset-grammar through step task#3 for the same check on $.License.Validity.End.
