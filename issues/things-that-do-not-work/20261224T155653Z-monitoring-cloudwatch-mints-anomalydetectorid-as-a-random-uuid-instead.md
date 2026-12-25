Issue-Source: trace-sweep-divergence
Issue-Trace: cw-anomaly-detector-adaptation-speed-out-of-enum-refused
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cw-anomaly-detector-adaptation-speed-out-of-enum-refused cwp-delete-anomaly-detector-describe-empty cwa-range-operator-threshold-metric-id
Issue-Shape-Id: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Key: monitoring|PutAnomalyDetector|2xx->2xx|$.AnomalyDetectorId
Issue-Key: monitoring|DescribeAnomalyDetectors|2xx->2xx|$.AnomalyDetectors[*].AnomalyDetectorId
Issue-Finder-Service: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Commit: 1de6b5de5af2315fb6b30878f96aba218db6c46c

# CloudWatch mints AnomalyDetectorId as a random UUID instead of AWS's identifier shape

> _Note: this issue was identified against the code base at commit `1de6b5de5af2315fb6b30878f96aba218db6c46c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutAnomalyDetector

## Description
2 causes, one shared fault: the identifier this service mints for an anomaly detection model is not of the shape AWS's identifier has, and both the write that mints it and the read that reports it hand that shape back.

Cause 1 of 2: PutAnomalyDetector's AnomalyDetectorId. AWS: recorded behavior only for the FORM of the value — Smithy (cloudwatch 2010-08-01) constrains PutAnomalyDetectorOutput.AnomalyDetectorId only as AnomalyDetectorId @length(min 1, max 128) @pattern("^[A-Za-z0-9_./:%()+-]+$") and documents it as 'The unique identifier of the anomaly detector that you created or updated.' The corpus asserts the recorded identifier's SHAPE and not its literal value (reported as '<shaped-not-asserted>'), and the emulator's value fails that assertion, so AWS's identifier is not the canonical hyphenated uuid text. Emulator: 200, and the identifier is a version-4 UUID in canonical 8-4-4-4-12 lowercase-hex form, 36 characters — minted by `minted_anomaly_detector_id` (src/state/anomaly_detector_reads.rs:193), which the surrounding comment (:169-181) states is a deliberate choice of the uuid rendering this service uses for every minted id. Why: the identifier is the handle a client stores and passes back wherever an operation takes an anomaly-detector id; a client that validates or classifies the id's form, or that keys records by a value of AWS's shape, diverges from a real account, and any test pinning the identifier's form fails. Fix: the rendering inside `minted_anomaly_detector_id` in the CloudWatch crate's anomaly-detector state. Only the rendering changes: the identifier's lifecycle is already right — it is stable for the model for as long as the model stands (PutAnomalyDetector re-reports the stored id for a second write of the same detector key), so this is not a state or handler defect. Traces: cw-anomaly-detector-adaptation-speed-out-of-enum-refused#task#1 (2 affected steps, incl. cwp-delete-anomaly-detector-describe-empty#task#1).

Cause 2 of 2: DescribeAnomalyDetectors reports the same wrong-shaped identifier on AnomalyDetectors[].AnomalyDetectorId. AWS: AnomalyDetector.AnomalyDetectorId carries the same target and constraints ('The unique identifier of the anomaly detector.'); the corpus again asserts shape only. Emulator: 200, with the uuid the write minted echoed back from the store. Why: the read is where a client that did not keep the write's output picks the identifier up, so the wrong form propagates into everything downstream of a describe-then-act flow. Fix: the same minting function — the read reports what the store holds and must not carry a second rendering of its own. Traces: cwa-range-operator-threshold-metric-id#task#7 (2 affected steps, incl. cwp-delete-anomaly-detector-describe-empty#task#2).

## Evidence
Replay (simparity-wire-aws-v1), 2 clusters, both status 200 -> 200 with only the identifier member diverging.
1. PutAnomalyDetector, cw-anomaly-detector-adaptation-speed-out-of-enum-refused#task#1: $.AnomalyDetectorId value_mismatch — expected a value of the recorded SHAPE ('<shaped-not-asserted>'), got 'a0b4c4bb-8400-4a1e-9c5d-76d3ea4fd228'. 2 affected steps.
2. DescribeAnomalyDetectors, cwa-range-operator-threshold-metric-id#task#7: $.AnomalyDetectors[0].AnomalyDetectorId value_mismatch — got 'bbcadb01-2c16-4279-90eb-3dc11f40d37d'. 2 affected steps.
The specific hex digits in each value are this run's and are not the requirement; the FORM — a 36-character canonical uuid — is what diverges, and it diverges on every identifier this service mints for a detector. Everything else about both responses matches, so the detector's definition, state and training are reported correctly.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the simparity-wire-aws-v1 corpus.
2. PutAnomalyDetector with a SingleMetricAnomalyDetector (namespace, metric name, Stat) (cw-anomaly-detector-adaptation-speed-out-of-enum-refused#task#1) and read $.AnomalyDetectorId — it is a canonical 36-character uuid.
3. DescribeAnomalyDetectors for that namespace/metric (cwa-range-operator-threshold-metric-id#task#7) and read $.AnomalyDetectors[0].AnomalyDetectorId — the same uuid comes back.
4. Compare both against the shape the recorded responses carry for this member.
