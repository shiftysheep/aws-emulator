Issue-Source: trace-sweep-divergence
Issue-Trace: schemas-catalog-list-schemas
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: schemas-catalog-list-schemas
Issue-Shape-Id: com.amazonaws.schemas#schemas
Issue-Key: schemas|ListSchemas|2xx->2xx|$.Schemas[*]
Issue-Finder-Service: com.amazonaws.schemas#schemas
Issue-Trace-Services: com.amazonaws.schemas#schemas
Issue-Commit: 3b51edfffdbfd5131b27630c48788235edde0b6e

# schemas ListSchemas serves the AWS-managed catalog with synthesized LastModified times and a missing source group (2 causes)

> _Note: this issue was identified against the code base at commit `3b51edfffdbfd5131b27630c48788235edde0b6e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListSchemas

## Description
Paging the service-owned `aws.events` registry with ListSchemas diverges on EVERY page: 55 divergence clusters covering 210 of the 289 replayed steps of fixture `schemas-catalog-list-schemas` mismatch, all at HTTP 200 -> 200, so the shape and status are right and only the served catalogue data is wrong. Two distinct causes are bundled here; both live in the seeded AWS-managed catalogue, which is why they surface together on the same fixture.

Cause 1 of 2 - SchemaSummary.LastModified is derived from the entry's position in the seed, not from the schema's own modification time (fixture `schemas-catalog-list-schemas`, representative step `task#1`; the same fault repeats on all 55 clusters, e.g. task#2, task#3, task#6, task#9, task#14, task#16, task#193, task#203).
  AWS: Smithy `ListSchemas` -> GET /v1/registries/name/{RegistryName}/schemas, output `ListSchemasResponse.Schemas: list<SchemaSummary>`; `SchemaSummary.LastModified` targets `__timestampIso8601` with `@timestampFormat date-time` and is documented "The date and time that schema was modified." The model does not fix the VALUE, so for the service-owned catalogue this is recorded behavior only: the recording shows each AWS-managed schema carrying its own modification instant, distinct per schema and clustered by when that source group was last published (e.g. the `aws.a4b@*` and `aws.acm@*` entries carry mid-2026-07-08 instants that differ schema-by-schema, `aws.a4b@RoomStateChange` carries an older 2025-07-19 instant, and the newer `aws.agent-registry@*` group carries 2026-08-28 instants). Two schemas that were published together share a value; two that were not, do not.
  Emulator: every entry's `SchemaName`, `VersionCount` and `tags` match, but `LastModified` is a single synthetic monotonic sequence over the whole catalogue - a fixed base instant incremented by one second per seeded entry. Consecutive `aws.a4b` entries come back as ...01:00:02Z / ...01:00:03Z / ...01:00:05Z, the `aws.agent-registry` group continues at ...01:00:42Z..01:00:47Z, and the sequence runs on to the end of the catalogue (...01:26:00Z at the last page). The replay therefore reports each entry as both "missing" and "extra" at its index, because the summary differs only in that one member.
  Why: a client that polls the registry and compares `LastModified` against a cached copy to decide whether to re-download a schema or regenerate a code binding never sees a value that matches AWS, and the ordering of "most recently changed" schemas it derives reflects only the emulator's seed order. Change-detection and cache invalidation built on this member are wrong for every AWS-managed schema.
  Fix: the seeded AWS-managed catalogue in the schemas service's state (`aws_managed_schemas` / `ComAmazonawsSchemasSchemasState` in the service crate's `src/state.rs`) must store each managed schema's own recorded modification instant instead of synthesizing one from the entry index; the ListSchemas handler then serializes that stored value unchanged (date-time, second precision, `Z`), as it already does.
  Traces: schemas-catalog-list-schemas#task#1 (representative), plus task#2, task#3, task#6, task#9, task#14, task#16, task#193, task#203 and the remaining clusters of the same fixture.

Cause 2 of 2 - the catalogue omits the `aws.waf-regional` source group, so a page serves different schema NAMES than AWS does (fixture `schemas-catalog-list-schemas`, step `task#206`).
  AWS: recorded behavior only - the `aws.events` registry contains an `aws.waf-regional@*` source group alongside `aws.waf@*` and `aws.wafv2@*`; the recorded page returns `aws.waf-regional@AWSAPICallviaCloudTrail`, `@AWSConsoleActionviaCloudTrail`, `@AWSConsoleSignInviaCloudTrail`, `@AWSInsightviaCloudTrail`, `@AWSNetworkActivityEventviaCloudTrail`, `@AWSServiceEventviaCloudTrail` at indices 0-5, followed by the `aws.wafv2@*` entries. The listing is ordered by schema name, and under byte order `aws.waf-regional@` precedes `aws.waf@`.
  Emulator: the same page returns `aws.waf@AWSAPICallviaCloudTrail`, `aws.waf@AWSConsoleActionviaCloudTrail`, ... at those indices - i.e. the names themselves diverge, not just the timestamp. Hypothesis: the seeded catalogue has no `aws.waf-regional` schemas at all, so the `aws.waf@*` group slides up into their slots.
  Why: a client enumerating the registry to find the event schema for a WAF-regional event finds nothing, and a subsequent DescribeSchema/ExportSchema/GetCodeBindingSource for `aws.waf-regional@...` in `aws.events` cannot resolve a schema the emulator never lists. Pagination offsets past the gap also no longer line up with AWS's, so a client that resumes with a recorded NextToken lands on a different window of the catalogue.
  Fix: the same seeded catalogue in the service's state must include the missing `aws.waf-regional` source group (and any other absent group) so the name-ordered listing and its page boundaries match the registry AWS serves.
  Traces: schemas-catalog-list-schemas#task#206.

No existing open issue covers ListSchemas: `20261118T060835Z-schemas-response-payload-framing-still-diverges-from-aws.md` owns GetCodeBindingSource framing and the TagResource 204, and `20261122T071708Z-schemas-aws-managed-cloudtrail-document-still-diverges-on.md` owns the DescribeSchema/ExportSchema CloudTrail document - both of those clusters were reported as already owned in this replay and are not re-filed here.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator: score 27.3%, 210/289 steps mismatched, 58 divergence clusters, 55 of them `service=schemas|ListSchemas|status=200->200`.

Cause 1 (step task#1, expected 200, actual 200):
  $.Schemas[2]: expected {'SchemaName': 'aws.a4b@AWSConsoleSignInviaCloudTrail', 'LastModified': '2026-07-08T18:16:03Z', 'VersionCount': 1, 'tags': {}}
                got      {'SchemaName': 'aws.a4b@AWSConsoleSignInviaCloudTrail', 'LastModified': '2019-12-01T01:00:02Z', 'VersionCount': 1, 'tags': {}}
  $.Schemas[3]: expected LastModified '2026-07-08T18:15:40Z', got '2019-12-01T01:00:03Z'
  $.Schemas[5]: expected LastModified '2026-07-08T18:16:03Z', got '2019-12-01T01:00:05Z'
  $.Schemas[7] (aws.a4b@RoomStateChange): expected '2025-07-19T02:19:20Z', got '2019-12-01T01:27:10Z'
Same shape at task#2 (aws.abuse@*: expected 2026-07-08T18:0x/18:1xZ, got 2019-12-01T01:00:06Z..01:00:11Z), task#9 (aws.agent-registry@*: expected 2026-08-28T22:41:44Z..23:07:11Z, got 2019-12-01T01:00:42Z..01:00:47Z) and task#193 (aws.ssm@*: expected 2026-07-08T18:0x-18:2xZ, got 2019-12-01T01:24:06Z..01:24:11Z). Only LastModified differs; SchemaName, VersionCount and tags are equal in every one of these pairs, which is why each entry is listed as both missing and extra at its index.

Cause 2 (step task#206, expected 200, actual 200):
  $.Schemas[0]: expected {'SchemaName': 'aws.waf-regional@AWSAPICallviaCloudTrail', 'LastModified': '2026-07-08T18:12:16Z', 'VersionCount': 1, 'tags': {}}
                got      {'SchemaName': 'aws.waf@AWSAPICallviaCloudTrail', 'LastModified': '2019-12-01T01:25:54Z', 'VersionCount': 1, 'tags': {}}
  $.Schemas[1..5]: expected the remaining aws.waf-regional@* entries, got the aws.waf@* entries
  $.Schemas[6]: expected 'aws.wafv2@AWSAPICallviaCloudTrail'
Here the SchemaName itself diverges, so this is a catalogue-membership gap rather than the timestamp fault of cause 1.

Model references: ListSchemas http GET /v1/registries/name/{RegistryName}/schemas, @paginated(inputToken NextToken, outputToken NextToken, items Schemas, pageSize Limit); SchemaSummary.LastModified -> __timestampIso8601, @timestampFormat date-time.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay wire fixture `schemas-catalog-list-schemas` (210 steps).
2. Cause 1: step `task#1` issues GET /v1/registries/name/aws.events/schemas with a limit/nextToken page over the service-owned registry and compares SchemaSummary entries. Every page step (task#1..task#206) returns the recorded SchemaName/VersionCount/tags with a LastModified drawn from the emulator's synthetic 2019-12-01T01:00:00Z+N-seconds sequence instead of the schema's recorded modification instant.
3. Cause 2: step `task#206` pages to the tail of the catalogue; AWS returns the six aws.waf-regional@* summaries ahead of aws.wafv2@*, the emulator returns aws.waf@* in those slots.
4. After fixing, re-replay the whole fixture `schemas-catalog-list-schemas`: all 55 ListSchemas clusters (210 steps) of this fixture must pass, not only the steps named in Traces.
