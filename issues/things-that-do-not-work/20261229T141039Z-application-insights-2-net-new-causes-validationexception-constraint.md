Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: application-insights.create-application-tag-key-over-128-or-value-over-256-rejected application-insights.tag-resource-value-over-256-rejected application-insights.update-component-configuration-unknown-tier-rejected
Issue-Shape-Id: com.amazonaws.applicationinsights#EC2WindowsBarleyService
Issue-Key: application-insights.create-application-tag-key-over-128-or-value-over-256-rejected|run#14|AssertionError|assert got == (
Issue-Key: application-insights.tag-resource-value-over-256-rejected|run#14|AssertionError|assert got == (
Issue-Key: application-insights.update-component-configuration-unknown-tier-rejected|run#20|AssertionError|code == "ValidationException" and message.startswith(prefix) and message.endswith("]")
Issue-Finder-Service: com.amazonaws.applicationinsights#EC2WindowsBarleyService
Issue-Trace-Services: com.amazonaws.applicationinsights#EC2WindowsBarleyService
Issue-Commit: 1b9141039065f1dec25a3839dc0bc7321450b856

# application-insights: 2 net-new causes — ValidationException constraint messages echo the rejected value (with a '… [N bytes]' truncation marker), where the service prints no value at all for length and enum violations

> _Note: this issue was identified against the code base at commit `1b9141039065f1dec25a3839dc0bc7321450b856`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateApplication

## Description
Application Insights serves 400 ValidationException for constraint violations with a message that NEVER echoes the rejected value: the sentence is `1 validation error detected: Value at '<path>' failed to satisfy constraint: <constraint sentence>`. The emulator inserts the rejected value into the sentence (`Value '<value>' at '<path>' ...`), and for long values it also appends an emulator-authored truncation marker. Two independent validators in the service's request walk are affected.

Cause 1 of 2: length-constraint (@length) violations on Tags echo the rejected value.
AWS: Smithy model of this service — Tag.Key -> TagKey @length min 1 max 128, Tag.Value -> TagValue @length min 0 max 256; error ValidationException (errorKind client, httpError 400, member Message). Recorded behavior for the refusal sentence: code `ValidationException`, message `1 validation error detected: Value at 'tags.1.member.key' failed to satisfy constraint: Member must have length less than or equal to 128` and, for the value member, `1 validation error detected: Value at 'tags.1.member.value' failed to satisfy constraint: Member must have length less than or equal to 256`. Fixed text: `1 validation error detected: Value at '`, `' failed to satisfy constraint: Member must have length less than or equal to `. Variable parts taken from the request: the member path (`tags.<1-based index>.member.key` / `.member.value`) and the limit from the model (128 for the key, 256 for the value). The rejected string itself is NOT part of the template.
Emulator: for a 129-character tag key on CreateApplication it answers `('ValidationException', "1 validation error detected: Value 'kkkk…kkk' at 'tags.1.member.key' failed to satisfy constraint: Member must have length less than or equal to 128")` — i.e. an extra `Value '<the 129 characters>'` clause; and for a 257-character tag value on TagResource it answers `"1 validation error detected: Value 'xxxx…xxx... [257 bytes]' at 'tags.1.member.value' failed to satisfy constraint: Member must have length less than or equal to 256"`, adding both the value and a `... [<n> bytes]` truncation marker that AWS never emits. The status (400) and the error code (ValidationException) are correct; only the message diverges.
Why: a client that matches on, logs, or asserts the validation sentence (and every SDK surfaces it verbatim) sees a different message than AWS produces, and a tag value can be echoed back in full into logs and error paths that AWS keeps free of request payload. Anything keying off the refusal text — retry classifiers, test assertions, user-facing error rendering — diverges.
Fix: the shared constraint-violation message formatter used by this service's centralized request walk (deserialize -> validate -> handle, see the `@op` preamble of services/service-com-amazonaws-applicationinsights-ec2windowsbarleyservice/src/ops/create_application.rs); the length-constraint branch must render `Value at '<path>'` with no rejected-value clause and no byte-count marker.
Traces: application-insights.create-application-tag-key-over-128-or-value-over-256-rejected (CreateApplication, key >128 and value >256), application-insights.tag-resource-value-over-256-rejected (TagResource, value >256).

Cause 2 of 2: enum-constraint violations on UpdateComponentConfiguration.Tier echo the rejected value.
AWS: Smithy model — Tier is an enum with the 23 values [CUSTOM, DEFAULT, DOT_NET_CORE, DOT_NET_WORKER, DOT_NET_WEB_TIER, DOT_NET_WEB, SQL_SERVER, SQL_SERVER_ALWAYSON_AVAILABILITY_GROUP, MYSQL, POSTGRESQL, JAVA_JMX, ORACLE, SAP_HANA_MULTI_NODE, SAP_HANA_SINGLE_NODE, SAP_HANA_HIGH_AVAILABILITY, SAP_ASE_SINGLE_NODE, SAP_ASE_HIGH_AVAILABILITY, SQL_SERVER_FAILOVER_CLUSTER_INSTANCE, SHAREPOINT, ACTIVE_DIRECTORY, SAP_NETWEAVER_STANDARD, SAP_NETWEAVER_DISTRIBUTED, SAP_NETWEAVER_HIGH_AVAILABILITY]; refusal is ValidationException (400). Recorded message: `1 validation error detected: Value at 'tier' failed to satisfy constraint: Member must satisfy enum value set: [<the model's values, server-ordered>]`. Fixed text: `1 validation error detected: Value at '`, `' failed to satisfy constraint: Member must satisfy enum value set: [`, `]`. Variable parts: the member path (`tier`) and the model's enum value list. The rejected value is not rendered.
Emulator: an UpdateComponentConfiguration with Tier=`WEB_TIER_UNLISTED` answers `ValidationException`: `1 validation error detected: Value 'WEB_TIER_UNLISTED' at 'tier' failed to satisfy constraint: Member must satisfy enum value set: [CUSTOM, DEFAULT, ...]` — the enum value set itself is right, but the sentence carries the extra `Value 'WEB_TIER_UNLISTED'` clause, so the message does not start with AWS's prefix.
Why: same as above — the refusal is classified correctly but worded differently, so clients asserting on or parsing the validation sentence for a bad Tier diverge from AWS.
Fix: the enum-constraint branch of the same shared constraint-violation message formatter behind UpdateComponentConfiguration's validate step (services/service-com-amazonaws-applicationinsights-ec2windowsbarleyservice/src/ops/update_component_configuration.rs).
Traces: application-insights.update-component-configuration-unknown-tier-rejected.

Note: open issues report the same family of rejected-value-clause divergences in other services (e.g. 20261229T133308Z-budgets-createbudgetaction-s-roles-length-constraint-message-injects.md, 20261229T133854Z-bcm-dashboards-listdashboards-maxresults-range-validationexception-message-drops--r2.md, 20261229T134454Z-mwaa-constraint-violation-messages-diverge-from-aws-wording.md). Those are different services and none of them covers application-insights; the shared formatter may well be the common root.

## Evidence
Cause 1 — CreateApplication, 129-character tag key:
  expected: ('ValidationException', "1 validation error detected: Value at 'tags.1.member.key' failed to satisfy constraint: Member must have length less than or equal to 128")
  actual:   ('ValidationException', "1 validation error detected: Value 'kkkkkkkk…(129 k's)' at 'tags.1.member.key' failed to satisfy constraint: Member must have length less than or equal to 128")
Cause 1 — TagResource, 257-character tag value:
  expected: ('ValidationException', "1 validation error detected: Value at 'tags.1.member.value' failed to satisfy constraint: Member must have length less than or equal to 256")
  actual:   ('ValidationException', "1 validation error detected: Value 'xxxxxxxx…... [257 bytes]' at 'tags.1.member.value' failed to satisfy constraint: Member must have length less than or equal to 256")
  (the `... [257 bytes]` marker is emulator-authored; AWS emits no such marker because it emits no value)
Cause 2 — UpdateComponentConfiguration, Tier='WEB_TIER_UNLISTED':
  expected prefix: "1 validation error detected: Value at 'tier' failed to satisfy constraint: Member must satisfy enum value set: ["
  actual:          "1 validation error detected: Value 'WEB_TIER_UNLISTED' at 'tier' failed to satisfy constraint: Member must satisfy enum value set: [CUSTOM, DEFAULT, DOT_NET_CORE, DOT_NET_WORKER, DOT_NET_WEB_TIER, DOT_NET_WEB, SQL_SERVER, SQL_SERVER_ALWAYSON_AVAILABILITY_GROUP, MYSQL, POSTGRESQL, JAVA_JMX, ORACLE, SAP_HANA_MULTI_NODE, SAP_HANA_SINGLE_NODE, SAP_HANA_HIGH_AVAILABILITY, SAP_ASE_SINGLE_NODE, SAP_ASE_HIGH_AVAILABILITY, SQL_SERVER_FAILOVER_CLUSTER_INSTANCE, SHAREPOINT, ACTIVE_DIRECTORY, SAP_NETWEAVER_STANDARD, SAP_NETWEAVER_DISTRIBUTED, SAP_NETWEAVER_HIGH_AVAILABILITY]"
In all three cases the HTTP status (400) and the error code (ValidationException) match AWS; the divergence is the message text only. The enum value set matches the model exactly.

## Steps to Reproduce
1. Create a Resource Groups group (TAG_FILTERS_1_0 query).
2. Cause 1a: call application-insights CreateApplication(ResourceGroupName=<group>, AutoConfigEnabled=false, Tags=[{Key: 'k'*129, Value: 'owner'}]) and read the ValidationException message — it carries a `Value '<129 k's>'` clause AWS omits. Repeat with Tags=[{Key:'owner', Value:'v'*257}] for the value path.
3. Cause 1b: create the application with a valid tag, then call TagResource(ResourceARN=arn:<partition>:applicationinsights:<region>:<account>:application/resource-group/<group>, Tags=[{Key:'too-long', Value:'x'*257}]) — the message carries the value plus a `... [257 bytes]` marker.
4. Cause 2: with a discovered component (e.g. a tagged S3 bucket in the group), call UpdateComponentConfiguration(ResourceGroupName=<group>, ComponentName=<component arn>, Monitor=true, Tier='WEB_TIER_UNLISTED') — the message carries a `Value 'WEB_TIER_UNLISTED'` clause before `at 'tier'`.
5. In every case expect the message to begin `1 validation error detected: Value at '<path>' failed to satisfy constraint: ...` with no rejected value anywhere in the sentence.
