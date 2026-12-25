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
Issue-Commit: fe8bddfe92a79942761a85b6337c0c2760a015aa

# rum GetAppMonitor reports a vended CwLogGroup name that diverges from the recorded log group

> _Note: this issue was identified against the code base at commit `fe8bddfe92a79942761a85b6337c0c2760a015aa`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetAppMonitor

## Description
Cause 1 of 1: GetAppMonitor answers 200 with an AppMonitor whose $.AppMonitor.DataStorage.CwLog.CwLogGroup is a name the recorded run's log-group value for that same app monitor does not resolve to. The status, the envelope and every other member of AppMonitor agree with the recording; only the vended CloudWatch Logs group name diverges, and it diverges in BOTH app-monitor fixtures that read a monitor with CloudWatch Logs delivery on (fixture rum-app-monitor-full-configuration step task#2 and fixture rum-basic-app-monitor-lifecycle step task#4).

AWS: recorded behavior only. The Smithy model (services/service-com-amazonaws-rum-rum/smithy-model/com-amazonaws-rum-rum.json) documents CwLog$CwLogGroup only as "The name of the log group where the copies are stored" (CwLog is a plain structure of CwLogEnabled: Boolean and CwLogGroup: String, no @pattern, no @length), and GetAppMonitor is GET /appmonitor/{Name} -> 200 with output AppMonitor. So the model states NO spelling rule for the name at all; the only authority for it is the recording, and the recording reports, for an app monitor whose delivery is on, a vended-logs group under the prefix /aws/vendedlogs/RUMService_ whose service-chosen trailing token the replay carries as the fixture's own log-group value rather than as a literal (the step's expected value for this path is the fixture variable {{cw_log_group}}). The fixed part of the name is the /aws/vendedlogs/RUMService_ prefix followed by the app monitor's own Name; the variable part is the service-chosen token that follows it, which is per-monitor and per-run and must therefore be whatever value the recording binds for that monitor, never a literal from one run.

Emulator: GetAppMonitor reports the record's stored vended_log_group verbatim (services/service-com-amazonaws-rum-rum/src/ops/get_app_monitor.rs, handle -> AppMonitorRecord::to_app_monitor, which fills CwLog.CwLogGroup from AppMonitorRecord::cw_log_group()). That stored string is composed once by CreateAppMonitor from crate::state::cw_log_group_name(name, id) as CW_LOG_GROUP_PREFIX + <AppMonitorName> + cw_log_group_suffix(<AppMonitorId>), where the suffix is the LAST 12 hex characters of the monitor's UUID Id, lower-cased with the hyphens stripped and concatenated with no separator (services/service-com-amazonaws-rum-rum/src/state.rs: CW_LOG_GROUP_PREFIX, CW_LOG_GROUP_SUFFIX_LEN = 12, cw_log_group_name, cw_log_group_suffix). The replayed step therefore answered a name of the form /aws/vendedlogs/RUMService_<AppMonitorName><last-12-hex-of-Id> where the recording's bound log-group value for that monitor was expected, and the two do not reconcile for either fixture.

Hypothesis: the emulator makes the whole group name a pure function of the monitor's Name and Id, so the service-chosen token is predictable from values the monitor already reports. Real RUM's token is not that function of the Id the create answered, which is why the recorded name for the same monitor and the emulated name differ in exactly that trailing token while the prefix and the embedded app monitor name agree.

Why: a client that reads DataStorage.CwLog.CwLogGroup from GetAppMonitor and then addresses that group in CloudWatch Logs (GetLogEvents/FilterLogEvents on the delivered telemetry, a retention policy, a subscription filter, a Logs Insights query, or an IAM policy scoped to the group's ARN) is handed a name the real service does not vend for that monitor. Anything that carries the name across a recorded/real boundary -- a fixture assertion, a stored name, infrastructure that was told the name by the real service -- addresses a group that does not exist here, and the client sees an empty log group rather than its telemetry. Because the emulator provisions the group under the same spelling it advertises, the fault is invisible inside the emulator and only shows up against a recording.

Fix: the group-name composition in this service's state -- crate::state::cw_log_group_name / cw_log_group_suffix in services/service-com-amazonaws-rum-rum/src/state.rs -- which is the single definition CreateAppMonitor stores, UpdateAppMonitor provisions and GetAppMonitor advertises. Keep the one stored-value design (the advertised name and the provisioned name must stay one string, and the name must stay stable across reads and across toggling delivery off and on); change only how the service-chosen token is derived so a replayed read reports the group the recording binds for that monitor instead of a token recomputed from the monitor's Id.

Traces: rum-app-monitor-full-configuration#task#2 (GetAppMonitor, 200 vs 200, $.AppMonitor.DataStorage.CwLog.CwLogGroup value_mismatch) and rum-basic-app-monitor-lifecycle#task#4 (same operation, same path), the two members of divergence cluster service=rum|GetAppMonitor|status=200->200|keys=$.AppMonitor.DataStorage.CwLog.CwLogGroup. The one other rum divergence in this sweep (GetAppMonitorData, $.Events[0]) is already owned by the open issue 20261221T042247Z-rum-getappmonitordata-overwrites-the-client-supplied-rum-event.md and is NOT part of this one.

## Evidence
Replay of trace set simparity-wire-aws-v1 (47 fixtures, 283 steps, 280 passed, 3 mismatched, score 98.9%).

Cluster: service=rum|GetAppMonitor|status=200->200|keys=$.AppMonitor.DataStorage.CwLog.CwLogGroup
verdict: mismatch; expected_status 200, actual_status 200 (status and error-free envelope agree)
fixture_id: rum-app-monitor-full-configuration, step_key: task#2
affected (2): rum-app-monitor-full-configuration#task#2, rum-basic-app-monitor-lifecycle#task#4

detail as reported by the replay:
  $.AppMonitor.DataStorage.CwLog.CwLogGroup: value_mismatch (expected '{{cw_log_group}}', got '/aws/vendedlogs/RUMService_sim2real-probe-rum-rum-fullcfg-d17644080e2215bdd8bb')

Expected: the path carries the fixture's bound log-group value for the app monitor under test ({{cw_log_group}} -- the recording's own value, not a literal), under the fixed prefix /aws/vendedlogs/RUMService_ followed by the app monitor's Name.
Actual: the emulator's composed name, /aws/vendedlogs/RUMService_<AppMonitorName><last 12 hex characters of the monitor's Id>, with no separator between the two. The quoted value above is ONE run's instance of that template -- the monitor name and the 12-hex token in it are per-run values, not requirements.

Emulator code that produces the actual value:
  services/service-com-amazonaws-rum-rum/src/state.rs -- CW_LOG_GROUP_PREFIX = "/aws/vendedlogs/RUMService_", CW_LOG_GROUP_SUFFIX_LEN = 12, fn cw_log_group_name(app_monitor_name, app_monitor_id), fn cw_log_group_suffix(app_monitor_id)
  services/service-com-amazonaws-rum-rum/src/state.rs -- AppMonitorRecord::cw_log_group() / AppMonitorRecord::to_app_monitor()
  services/service-com-amazonaws-rum-rum/src/ops/create_app_monitor.rs -- composes and stores vended_log_group
  services/service-com-amazonaws-rum-rum/src/ops/get_app_monitor.rs -- reports record.to_app_monitor()

Model consulted: smithy_query(query="shape", shape="CwLog,DataStorage,AppMonitor") and smithy_query(query="operation", operation="GetAppMonitor,CreateAppMonitor,UpdateAppMonitor") on services/service-com-amazonaws-rum-rum/smithy-model/com-amazonaws-rum-rum.json -- CwLog$CwLogGroup is an unconstrained String documented as "The name of the log group where the copies are stored"; no format trait, so the name's spelling is recorded behavior only.

## Steps to Reproduce
1. git clone the repo and build/boot the emulator from this checkout.
2. Replay the wire corpus (trace set simparity-wire-aws-v1) and watch fixture rum-app-monitor-full-configuration step task#2, and fixture rum-basic-app-monitor-lifecycle step task#4.
3. Equivalently, by hand against the emulator's rum endpoint:
   a. CreateAppMonitor with a Name, a Domain and CwLogEnabled=true (POST /appmonitor) -- note the Id it answers.
   b. GetAppMonitor with that Name (GET /appmonitor/{Name}) and read $.AppMonitor.DataStorage.CwLog.CwLogGroup.
4. Observe the returned group name is exactly "/aws/vendedlogs/RUMService_" + the Name sent in step 3a + the last 12 hex characters of the Id from step 3a (hyphens stripped, lower-cased), i.e. fully predictable from the two values the monitor reports. The replayed step compares it against the log-group value the recording bound for that monitor and reports value_mismatch at that path while both sides return 200.
5. For the lifecycle variant, create the monitor with CwLogEnabled absent/false and then UpdateAppMonitor with CwLogEnabled=true (PATCH /appmonitor/{Name}) before the GetAppMonitor: the same stored name is provisioned and advertised, so the same mismatch is reported.
