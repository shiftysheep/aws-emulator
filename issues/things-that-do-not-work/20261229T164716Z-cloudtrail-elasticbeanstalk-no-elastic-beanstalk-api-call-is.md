Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudtrail__elasticbeanstalk.eb-read-calls-on-an-application-are-recorded-naming-it cloudtrail__elasticbeanstalk.eb-list-tags-of-a-deleted-application-rejected-and-recorded-as-a-failed-read cloudtrail__elasticbeanstalk.eb-update-environment-of-an-unknown-environment-rejected-and-recorded-with-its-error
Issue-Key: cloudtrail__elasticbeanstalk.eb-read-calls-on-an-application-are-recorded-naming-it|_wait_for_records#14|AssertionError|raise AssertionError(
Issue-Key: cloudtrail__elasticbeanstalk.eb-list-tags-of-a-deleted-application-rejected-and-recorded-as-a-failed-read|_until#17|AssertionError|raise AssertionError(f"{what} did not hold within {cap:.0f}s")
Issue-Key: cloudtrail__elasticbeanstalk.eb-update-environment-of-an-unknown-environment-rejected-and-recorded-with-its-error|_await#17|AssertionError|raise AssertionError(f"no {event_name} record naming {marker!r} showed within {cap:.0f}s")
Issue-Finder-Service: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Trace-Services: com.amazonaws.cloudtrail#CloudTrail_20131101 com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Commit: 12bd91930609551ed0126f4bdf353dbd595e6c3c

# cloudtrail__elasticbeanstalk: no Elastic Beanstalk API call is ever recorded in CloudTrail event history — accepted reads, refused reads and refused writes all go unaudited

> _Note: this issue was identified against the code base at commit `12bd91930609551ed0126f4bdf353dbd595e6c3c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeApplications

## Description
Cause 1 of 1: Elastic Beanstalk calls produce no CloudTrail record.

AWS: every Elastic Beanstalk API call is recorded by CloudTrail under eventSource `elasticbeanstalk.amazonaws.com` (Smithy: awsService.cloudTrailEventSource = `elasticbeanstalk.amazonaws.com`) and is returned by LookupEvents within the event-history delivery delay, whatever its outcome. An accepted read (`DescribeApplications`, `ListTagsForResource`) is recorded with `readOnly: true`, no `errorCode`, and `requestParameters` naming the application (its name or its ARN). A read refused because the application was deleted (`ListTagsForResource` on a gone application ARN) is recorded twice over the pair of calls with the refusal's `errorCode` on the failed one. A write refused for an unknown environment (`UpdateEnvironment`) is recorded with `readOnly: false` and that refusal's `errorCode`, its `requestParameters` naming the submitted environment name. The record's variable parts (application name/ARN, environment name, error code) come from the request and the service's own refusal; the presence of the record does not depend on the outcome.

Emulator: event history holds nothing for this service. Three independent checks waited out their budget on LookupEvents and found zero records — no `DescribeApplications` record naming the application, no pair of `ListTagsForResource` records naming the application ARN, no `UpdateEnvironment` record naming the submitted environment name — even though the Elastic Beanstalk calls themselves (including the refusals) were served as expected.

Why: an account can neither audit nor react to Elastic Beanstalk activity. Nothing shows who created, read or tried to update an application or environment, failed attempts leave no trace, and every CloudTrail-driven control (compliance rules, security detections, audit fan-out) keyed on elasticbeanstalk.amazonaws.com is dead.

Fix: the CloudTrail recording path for the Elastic Beanstalk crate's operations — emitting an AwsApiCall record (eventSource elasticbeanstalk.amazonaws.com, eventName, readOnly, requestParameters, and errorCode on a refusal) for each served call, and its ingestion into event history.

Traces: cloudtrail__elasticbeanstalk.eb-read-calls-on-an-application-are-recorded-naming-it; cloudtrail__elasticbeanstalk.eb-list-tags-of-a-deleted-application-rejected-and-recorded-as-a-failed-read; cloudtrail__elasticbeanstalk.eb-update-environment-of-an-unknown-environment-rejected-and-recorded-with-its-error.

## Evidence
Three verdict mismatches, all after the Elastic Beanstalk calls themselves were served correctly:
- `AssertionError: event history held no DescribeApplications record naming the application after 30s`
- `AssertionError: two ListTagsForResource records naming the application ARN in event history did not hold within 30s`
- `AssertionError: no UpdateEnvironment record naming 's2r-nx-6b08340de050' showed within 30s` (the quoted name is this run's generated environment name; the requirement is that a record naming the submitted environment name exists)

Expected: LookupEvents returns, for each call, a record with eventSource `elasticbeanstalk.amazonaws.com`, the call's eventName, the correct readOnly flag, requestParameters naming the application/environment, and `errorCode` on the refused calls.
Actual: LookupEvents returns no Elastic Beanstalk records at all.

## Steps to Reproduce
1. Create an Elastic Beanstalk application and call elasticbeanstalk.describe_applications(ApplicationNames=[<name>]) and elasticbeanstalk.list_tags_for_resource(ResourceArn=<application ARN>).
2. Delete the application and call list_tags_for_resource on the same ARN again (refused).
3. Call elasticbeanstalk.update_environment(EnvironmentName=<a name never created>, ...) (refused).
4. Poll cloudtrail.lookup_events with LookupAttributes EventName=DescribeApplications / ListTagsForResource / UpdateEnvironment and StartTime a few minutes back.
5. AWS returns a record for every one of those calls; the emulator returns none.
