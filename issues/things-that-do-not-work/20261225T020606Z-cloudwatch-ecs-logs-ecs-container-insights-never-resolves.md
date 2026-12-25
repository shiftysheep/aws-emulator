Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatch__ecs__logs.obs-ecs-2-account-default-insights-inherited-explicit-disabled-publishes-nothing
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: 9f4367b367b4d8809ae584763be906c4102ad9b1

# cloudwatch__ecs__logs: ECS Container Insights never resolves from the account default — a bare cluster publishes no ECS/ContainerInsights metrics, so the inherited-enabled vs explicitly-disabled comparison reaches no verdict

> _Note: this issue was identified against the code base at commit `9f4367b367b4d8809ae584763be906c4102ad9b1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateCluster

## Description
Cause 1 of 1: a cluster created with no containerInsights setting of its own must inherit the account-level default and publish Container Insights metrics; the emulator never produces those metrics, and the check is killed after its full 600s budget.

AWS: ECS resolves containerInsights per cluster as cluster setting -> account setting -> service default. PutAccountSetting(name='containerInsights', value='enabled') makes ListAccountSettings(effectiveSettings=True) resolve exactly one containerInsights value, and a cluster created with no clusterSettings override inherits it: with a task running, ECS publishes the ECS/ContainerInsights namespace (TaskCount and peers) for that cluster, and creates the Insights log group. A sibling cluster created with an explicit clusterSettings containerInsights=disabled publishes no metric in that namespace and no log group until it is enabled. (Docs: cloudwatch-container-insights; Container Insights metrics are emitted on a 60s period, which is why this check carries a real-time timing budget.)

Emulator: the check exhausts its entire 600s budget — ten times the 60s metric period — without reaching a verdict, so the inherited-enabled cluster never publishes an ECS/ContainerInsights metric that ListMetrics/GetMetricData can see. The account-setting calls themselves (ListAccountSettings with and without effectiveSettings, DeleteAccountSetting, PutAccountSetting) are accepted and the effective value resolves; what never happens is the metric publication that the account default is supposed to switch on.

Why: Container Insights is the account-wide observability switch for ECS. A client that enables it once at the account level and then relies on every new cluster inheriting it gets dashboards and alarms with no data, and cannot tell an inheriting cluster from an explicitly disabled one — the exact distinction this check measures. Autoscaling or alerting keyed on ECS/ContainerInsights TaskCount never fires.

Fix: the ecs service's Container Insights publication path and its account-setting resolution — a cluster with no containerInsights clusterSetting must resolve the account default and, while tasks run, emit the ECS/ContainerInsights metrics (and the Insights log group) into the cloudwatch service's metric store; a cluster with an explicit disabled setting must emit nothing until it is enabled.

Traces: cloudwatch__ecs__logs.obs-ecs-2-account-default-insights-inherited-explicit-disabled-publishes-nothing.

## Evidence
Check cloudwatch__ecs__logs.obs-ecs-2-account-default-insights-inherited-explicit-disabled-publishes-nothing: 'the check timed out: its process outlived its 600s budget and was killed' (suite verdict: mismatch). The check first asserts ListAccountSettings(name='containerInsights', effectiveSettings=True) returns exactly one settings entry with a non-empty value (this part is satisfied), then creates a bare cluster and a sibling with clusterSettings containerInsights=disabled and waits for ECS/ContainerInsights TaskCount for the bare cluster only. No metric assertion was reached within 600s against a documented 60s metric period.

## Steps to Reproduce
1. ecs.delete_account_setting(name='containerInsights') if a principal-level one exists, then ecs.put_account_setting(name='containerInsights', value='enabled').
2. ecs.list_account_settings(name='containerInsights', effectiveSettings=True) -> one entry, value 'enabled'.
3. ecs.create_cluster(clusterName=<bare>) with NO clusterSettings; ecs.create_cluster(clusterName=<sibling>, settings=[{'name':'containerInsights','value':'disabled'}]).
4. Run a task on each cluster.
5. cloudwatch.list_metrics(Namespace='ECS/ContainerInsights') / get_metric_data for TaskCount dimensioned on <bare>. AWS publishes it within a couple of 60s periods; the emulator publishes nothing (and no Insights log group) for the whole 600s window.
