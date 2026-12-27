Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatch__dynamodb.obs-dynamodb-3-transaction-conflict-sum-equals-client-rejected-count
Issue-Key: cloudwatch__dynamodb.obs-dynamodb-3-transaction-conflict-sum-equals-client-rejected-count|_await_exact#23|AssertionError|raise AssertionError(
Issue-Finder-Service: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Commit: 3f9268096d7ce99affe2f9b97bb0c7ca7932a35d

# cloudwatch__dynamodb: cancelled transactions publish no AWS/DynamoDB TransactionConflict metric — the series never appears in ListMetrics for the table

> _Note: this issue was identified against the code base at commit `3f9268096d7ce99affe2f9b97bb0c7ca7932a35d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
TransactWriteItems

## Description
THIS BUNDLE CONTAINS 1 CAUSE.

Cause 1 of 1: DynamoDB cancels concurrent single-item TransactWriteItems with TransactionCanceledException / reason TransactionConflict exactly as AWS does, but it publishes no AWS/DynamoDB TransactionConflict metric for the table, so the conflict count a client observed is unobservable in CloudWatch.
Failing check ids: cloudwatch__dynamodb.obs-dynamodb-3-transaction-conflict-sum-equals-client-rejected-count.

AWS: recorded behavior only — the metric is not part of either Smithy model (CloudWatch's ListMetrics/GetMetricStatistics take Namespace, MetricName and Dimensions as free-form strings). AWS publishes TransactionConflict in namespace AWS/DynamoDB with the single dimension set {TableName: <table>} (https://docs.aws.amazon.com/amazondynamodb/latest/developerguide/metrics-dimensions.html), and its Sum over the window equals the number of TransactWriteItems the client saw cancelled for the TransactionConflict reason on that table. The dimension set is exactly [("TableName", <table>)] — the table name is a value from the request, the namespace "AWS/DynamoDB" and the metric name "TransactionConflict" are fixed text.
Emulator: the data-plane half matched — racing single-item unconditional TransactWriteItems were cancelled with the exact message "Transaction cancelled, please refer cancellation reasons for specific reasons [TransactionConflict]" and reason {Code: TransactionConflict, Message: "Transaction is ongoing for the item"}, at least one racer committed, and the item reflected only the commits. But ListMetrics(Namespace="AWS/DynamoDB", MetricName="TransactionConflict", Dimensions=[{Name: TableName, Value: <table>}]) never reports the exact dimension set [("TableName", <table>)] for the whole 900 s wait ceiling (last reading False), so GetMetricStatistics can never sum it either. ConsumedWriteCapacityUnits for the same tables is published, so the emulator's AWS/DynamoDB metric pipeline exists and this metric name is simply never emitted.
Why: a client cannot alarm on, graph or budget transaction contention. Dashboards and CloudWatch alarms built on AWS/DynamoDB TransactionConflict stay permanently in INSUFFICIENT_DATA against the emulator, and any retry/contention tuning verified against it is verified against a silent metric.
Fix: metric emission on the TransactWriteItems cancellation path in the dynamodb service — a cancellation whose reason is TransactionConflict must publish one datapoint of AWS/DynamoDB TransactionConflict with dimension TableName (the same publisher that already emits ConsumedWriteCapacityUnits), so it becomes listable and summable through CloudWatch.
Traces: cloudwatch__dynamodb.obs-dynamodb-3-transaction-conflict-sum-equals-client-rejected-count.

## Evidence
Behavioral suite replay, service cloudwatch__dynamodb: 18/19 (95%), 1 failed.

[mismatch] cloudwatch__dynamodb.obs-dynamodb-3-transaction-conflict-sum-equals-client-rejected-count
  AssertionError: list_metrics(AWS/DynamoDB, TransactionConflict, TableName='sim2real-xsvc-ddbm-tch-99c8ca2c986b') exact dimension set: never equalled True before the wait ceiling; last reading False
  (the table name is a per-run generated value; the requirement is the namespace/metric name/dimension name)
  What matched first: 10 rounds of 2 racers issuing TransactWriteItems [{Update: {Key {pk: HOT}, UpdateExpression "ADD hits :one"}}] with total_max_attempts=1 produced commits plus cancellations carrying exactly TransactionCanceledException, message "Transaction cancelled, please refer cancellation reasons for specific reasons [TransactionConflict]" and CancellationReasons [{Code: TransactionConflict, Message: "Transaction is ongoing for the item"}]; the item's hits equalled the commit count.
  Expected: because the client counted > 0 conflicts, ListMetrics must report AWS/DynamoDB TransactionConflict with the exact dimension set [("TableName", <table>)], and GetMetricStatistics Sum over the window must equal that client-side conflict count.
  Actual: the metric is never listed for the table at all, for the full wait budget.

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. CreateTable(TableName=<t>, BillingMode=PAY_PER_REQUEST, KeySchema=[{pk, HASH}]) and wait for it to exist.
3. From two threads released through a barrier, repeatedly issue the same single-item unconditional TransactWriteItems [{Update: {TableName: <t>, Key: {pk: {S: HOT}}, UpdateExpression: "ADD hits :one", ExpressionAttributeValues: {":one": {N: "1"}}}}] with a client configured for exactly one attempt. Count the TransactionCanceledException responses whose reason Code is TransactionConflict.
4. With at least one such cancellation counted, call cloudwatch.ListMetrics(Namespace="AWS/DynamoDB", MetricName="TransactionConflict", Dimensions=[{Name: "TableName", Value: <t>}]). Observe no metric is returned.
5. Call cloudwatch.GetMetricStatistics for the same namespace/metric/dimension with Period=60, Statistics=["Sum"] over the window. Observe no datapoints, instead of a Sum equal to the counted cancellations.
