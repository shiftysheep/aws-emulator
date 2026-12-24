Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatch__firehose__s3.metric-stream-opentelemetry07-lands-one-minute-double-summary-with-string-labels
Issue-Key: cloudwatch__firehose__s3.metric-stream-opentelemetry07-lands-one-minute-double-summary-with-string-labels|_points#30|TypeError|"count": struct.unpack("<Q", _sub(dp, 4)[0])[0],
Issue-Finder-Service: com.amazonaws.firehose#Firehose_20150804
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.firehose#Firehose_20150804 com.amazonaws.s3#AmazonS3
Issue-Commit: cffae02eb28fd1f721e1982a3bb98266b014e477

# cloudwatch__firehose__s3: an OpenTelemetry 0.7 metric-stream record encodes DoubleSummaryDataPoint.count as a varint instead of fixed64

> _Note: this issue was identified against the code base at commit `cffae02eb28fd1f721e1982a3bb98266b014e477`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutMetricStream

## Description
Cause 1 of 1: the OTLP 0.7 summary data point is serialized with the wrong protobuf wire type for its count field.
AWS (recorded behavior only — the metric-stream payload is not described by the Smithy model): a metric stream with OutputFormat 'opentelemetry0.7' delivers, through Firehose, varint-length-prefixed ExportMetricsServiceRequest messages whose DoubleSummaryDataPoint carries start_time_unix_nano (field 2), time_unix_nano (field 3) and count (field 4) as 64-bit fixed-width values (protobuf wire type 1, 8 bytes) and sum (field 5) as a double, so a decoder reads each of those four fields as 8 bytes.
Emulator: fields 2 and 3 decode as 8-byte values, but field 4 arrives as protobuf wire type 0 (a varint), so a decoder that unpacks '<Q' from it is handed an int and fails with TypeError: a bytes-like object is required, not 'int'. The record is therefore not a valid OTLP 0.7 DoubleSummaryDataPoint.
Why: any OpenTelemetry consumer of the stream — the protobuf-generated reader included — mis-parses the data point from field 4 onward, so the count, sum and quantile values of every one-minute summary are unreadable or wrong; a client cannot consume the emulator's metric-stream output with a real OTLP decoder at all.
Fix: the CloudWatch metric-stream OTLP 0.7 serializer (the DoubleSummaryDataPoint encoder's count field), which must emit a fixed64 as it already does for the two timestamp fields.
Traces: cloudwatch__firehose__s3.metric-stream-opentelemetry07-lands-one-minute-double-summary-with-string-labels.

## Evidence
cloudwatch__firehose__s3.metric-stream-opentelemetry07-lands-one-minute-double-summary-with-string-labels:
TypeError: a bytes-like object is required, not 'int'
  at "count": struct.unpack("<Q", _sub(dp, 4)[0])[0]
The decoder reads every protobuf field generically (wire type 1 -> 8 bytes, wire type 0 -> int); fields 2 (start) and 3 (time) unpacked as '<Q' without error in the same data point, so only field 4 (count) was written as a varint. Expected: field 4 delivered as an 8-byte fixed64, like the two timestamps.

## Steps to Reproduce
1. Create an S3 bucket, a Firehose ExtendedS3 delivery stream and the metric-stream role.
2. PutMetricStream with OutputFormat 'opentelemetry0.7' pointing at that stream; publish a one-minute double-summary metric with string-valued dimensions via PutMetricData.
3. Read the delivered object from S3, split it into its varint-length-prefixed ExportMetricsServiceRequest messages and walk resource_metrics -> instrumentation_library_metrics -> metric -> double_summary -> data_points.
4. Decode the data point's fields: fields 2 and 3 arrive as 8-byte fixed64, field 4 (count) arrives as a varint, so unpacking '<Q' from it fails.
