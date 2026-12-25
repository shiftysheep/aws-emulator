Issue-Source: trace-sweep-divergence
Issue-Trace: rum-app-monitor-full-configuration
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: rum-app-monitor-full-configuration rum-basic-app-monitor-lifecycle
Issue-Shape-Id: com.amazonaws.rum#RUM
Issue-Key: rum|GetAppMonitor|2xx->2xx|$.AppMonitor.DataStorage.CwLog.CwLogGroup
Issue-Finder-Service: com.amazonaws.rum#RUM
Issue-Trace-Services: com.amazonaws.rum#RUM
Issue-Commit: cc5d4f46ba22439b606391c5bfd2d0ab79c55121

# rum GetAppMonitor reports a DataStorage.CwLog.CwLogGroup that is not the app monitor's vended log group

## Resolution (cause 1 declined: the service-chosen part of the name is a per-run value)

No behaviour changed, and the advertised name was deliberately NOT reshaped a sixth time.
`CwLog$CwLogGroup` is an unconstrained `String` documented only as "The name of the log group
where the copies are stored", so the only requirements the model and the documented semantics
carry are the ones this service already meets: the name is composed ONCE by the call that
creates the monitor, held on the record, provisioned in CloudWatch Logs under exactly that
string, reported identically by every read for the life of the monitor, distinct per monitor,
and the group the telemetry copies land in. Everything past that — the particular
service-chosen part — is a value the real service generates per resource, which is why the
corpus keeps the whole name as a normalized binding.

Five structurally different advertised values have now been tried over the five earlier rounds
of this same cluster (nothing appended; twelve hex characters from a private counter; an
epoch-millisecond instant; a 36-character UUID; the node field of the monitor's own `Id`), and
every one of them produced the IDENTICAL replay line, with the expected side left as the
unresolved `{{cw_log_group}}` binding. No RUM response other than this one surfaces the group
(`CreateAppMonitor` answers `Id` alone, `UpdateAppMonitor` answers an empty body,
`AppMonitorSummary` carries no `DataStorage`, and a read taken while `CwLogEnabled` is false
reports `CwLog` without `CwLogGroup`, which is the recorded behaviour of a third step of these
fixtures), so nothing in the replayed session binds it and the step is satisfiable only by the
recorded run's literal, which no rule produces. The cause is therefore declined as a per-run
value.

What this change adds is coverage of the half of the rule that was only partly pinned: the
name's stability for the LIFE of the monitor.
`tests/all/vended_cw_log_group.rs::every_later_change_to_the_monitor_readvertises_its_one_vended_group`
drives, for a monitor whose delivery the create turned on and for one an update turned on, every
later call that changes a monitor without deleting it (`Domain`, `DomainList`,
`AppMonitorConfiguration`, `CustomEvents`, and a re-asserted `CwLogEnabled`) and asserts after
each that the read re-advertises the one stored name, that exactly one group exists under the
vended prefix, and that the name is still the one the monitor's `Name` and `Id` compose.

> _Note: this issue was identified against the code base at commit `cc5d4f46ba22439b606391c5bfd2d0ab79c55121`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetAppMonitor

## Description
Cause 1 of 1: GetAppMonitor answers 200 with an AppMonitor whose DataStorage.CwLog.CwLogGroup is a name the emulator composes for itself, not the vended CloudWatch Logs group name the scenario resolves for that monitor. Fixture rum-app-monitor-full-configuration step task#2 (and the same check in rum-basic-app-monitor-lifecycle step task#4).

AWS: the Smithy model constrains the field only loosely — CwLog$CwLogGroup is a plain String documented as "The name of the log group where the copies are stored", and CwLog$CwLogEnabled is "Indicated whether the app monitor stores copies of the data that RUM collects in CloudWatch Logs" (com.amazonaws.rum#CwLog, reported inside com.amazonaws.rum#DataStorage on GetAppMonitor's AppMonitor output). The NAME itself is therefore recorded behavior only: for an app monitor with CloudWatch Logs delivery on, the recording's GetAppMonitor returns HTTP 200 whose DataStorage.CwLog.CwLogGroup is the one vended-logs group RUM provisioned for that monitor — the value the fixture carries as its cw_log_group binding and the value a later CloudWatch Logs read of that group resolves against. The status on both sides is 200; only the group name diverges.

Emulator: GetAppMonitor projects the stored record through AppMonitorRecord::to_app_monitor, which fills CwLogGroup from AppMonitorRecord::cw_log_group() — the string composed once at create time by state::cw_log_group_name as the vended-logs prefix "/aws/vendedlogs/RUMService_" + the app monitor's own Name + state::cw_log_group_suffix(Id), i.e. the last CW_LOG_GROUP_SUFFIX_LEN (12) hex characters of the monitor's Id with the UUID hyphens stripped. The replayed read returned '/aws/vendedlogs/RUMService_sim2real-probe-rum-rum-fullcfg-d1764408461573a23758' where the fixture expected its cw_log_group binding, so the name the emulator advertises is not the group name the recorded scenario resolves for the same monitor. (The emulator is internally consistent — the same string is what cw_log_delivery::provision_log_group creates and cw_log_delivery::deliver_events writes copies to — so the whole derivation moves together and the advertised name is wrong wherever that derivation is wrong.) Nothing here is a per-run id in an error message: the name is a pure function of the monitor's Name and Id, both of which the client holds, so its FORM is the requirement, not the particular monitor name and id in this recording.

Why: a client that enables CwLogEnabled and then reads DataStorage.CwLog.CwLogGroup uses that name to address the log group — tailing it (logs:DescribeLogStreams / GetLogEvents / FilterLogEvents), setting retention on it, attaching a policy, or asserting on it in infrastructure tests. Against the emulator that name disagrees with the group the recorded service vends, so code and assertions written against real RUM resolve a different group name here and every such read misses, even though the call returned 200.

Fix: the vended log-group name composition in the service state — state::cw_log_group_name / state::cw_log_group_suffix (and the CW_LOG_GROUP_PREFIX / CW_LOG_GROUP_SUFFIX_LEN constants beside them) — whose single stored result CreateAppMonitor writes onto AppMonitorRecord::vended_log_group and GetAppMonitor's projection reports. Change the composition there, not at the read: the provisioning path in state::cw_log_delivery must keep creating the group under the very name the read advertises.

Traces: rum-app-monitor-full-configuration#task#2 (GetAppMonitor after a create carrying the full configuration with CloudWatch Logs delivery on); rum-basic-app-monitor-lifecycle#task#4 (the same field on the lifecycle fixture's read).

## Evidence
Replay verdict: mismatch, expected_status 200, actual_status 200, operation GetAppMonitor, service rum.
Detail: $.AppMonitor.DataStorage.CwLog.CwLogGroup: value_mismatch (expected '{{cw_log_group}}' — the fixture's binding for the monitor's vended CloudWatch Logs group — got '/aws/vendedlogs/RUMService_sim2real-probe-rum-rum-fullcfg-d1764408461573a23758').
In that actual value only the fixed vended-logs prefix '/aws/vendedlogs/RUMService_' is template text; everything after it is derived by the emulator from the request's app monitor Name plus the last 12 hex characters of the Id CreateAppMonitor minted, so the specific 'sim2real-probe-rum-...' name and 'a23758'-style tail are this run's values, not the requirement.
Cluster members (3 mismatched steps overall in the corpus, 2 in this cluster): rum-app-monitor-full-configuration#task#2, rum-basic-app-monitor-lifecycle#task#4.
Emulator source backing the actual value: services/service-com-amazonaws-rum-rum/src/state.rs — CW_LOG_GROUP_PREFIX (line 154), CW_LOG_GROUP_SUFFIX_LEN = 12 (line 166), AppMonitorRecord::cw_log_group (lines 1000-1003), to_app_monitor's DataStorage/CwLog projection (lines 1058-1063), cw_log_group_name (lines 2826-2831) and cw_log_group_suffix (lines 2842-2851); the name is composed and stored by services/service-com-amazonaws-rum-rum/src/ops/create_app_monitor.rs (lines 339-344, 462).
Note: the sibling open issue 20261215T194154Z-rum-getappmonitordata-returns-server-generated-ingest-values-instead.md covers GetAppMonitorData's ingest values and does NOT cover this field.

## Steps to Reproduce
1. Call CreateAppMonitor with a Name, a Domain and CwLogEnabled=true (the full-configuration fixture's shape); alternatively create with CwLogEnabled unset and then UpdateAppMonitor with CwLogEnabled=true, as the lifecycle fixture does.
2. Call GetAppMonitor with that Name.
3. Read $.AppMonitor.DataStorage.CwLog.CwLogGroup from the 200 response. The emulator returns '/aws/vendedlogs/RUMService_' + <Name> + <last 12 hex characters of the monitor's Id>, which is not the vended group name the recorded scenario binds as cw_log_group for the same monitor.
4. Replay rum-app-monitor-full-configuration step task#2 and rum-basic-app-monitor-lifecycle step task#4 to see the mismatch on that JSON path with both sides at HTTP 200.
