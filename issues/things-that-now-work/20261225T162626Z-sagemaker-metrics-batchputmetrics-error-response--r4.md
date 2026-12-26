Issue-Severity: MEDIUM
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.sagemakermetrics#SageMakerMetricsService
Issue-Commit: b17fc6fe3c2041a5b7a67d0521518afc70c7595f

# Report a blank MetricName / non-numeric Value as VALIDATION_ERROR, not the modelled INTERNAL_ERROR

_Filed: 2026-12-25T16:26:26Z_
_Operation: BatchPutMetrics | Class: error-response_

> _Note: this issue was identified against the code base at commit `b17fc6fe3c2041a5b7a67d0521518afc70c7595f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`BatchPutMetrics` reports the modelled per-index code `INTERNAL_ERROR` for two faults that live entirely in the DATA THE CALLER SENT: a `MetricName` with no non-blank character, and a `Value` that is not a number. The model documents `INTERNAL_ERROR` as "An internal error occured." and documents a separate code, `VALIDATION_ERROR`, as "The metric data failed validation." — which is the code this same handler already reports for every other point whose own values lie outside what `RawMetricData` declares.

Nothing internal fails for these points: the request is read, served at HTTP 200, and every sibling point is ingested; only the one point is dropped. So a client branching on the modelled code is told to retry a call that can never succeed, instead of being told its metric data was rejected.

The crate contradicts itself on the same value. `crate::service::metric_name` is documented as "the one reading of that member's modelled constraints this service takes, wherever it judges one", and its own unit test classifies an EMPTY name as a modelled-constraint violation (`Violation::Pattern`) — i.e. metric data that failed validation — while classifying a name of ONE BLANK as admitted by every modelled constraint. Yet `batch_put_metrics.rs` checks `states_no_value` BEFORE `fails_modelled_validation`, so neither value ever reaches that shared reading: the empty name is answered `INTERNAL_ERROR` although the crate itself calls it a constraint violation, and the single-blank name is answered `INTERNAL_ERROR` although the crate itself says every modelled constraint admits it.

A second symptom of the same class on the same operation: `state.record` answers `RecordRejection::MetricLimitExceeded` — surfaced as the modelled `METRIC_LIMIT_EXCEEDED`, documented as "The maximum amount of metrics per resource is exceeded." — for a point whose `TrialComponentName` or `MetricName` is merely LONGER than `MAX_NAME_BYTES`, which is a name-size fault and not an amount-of-metrics-per-resource fault.

## Evidence

Smithy, `BatchPutMetricsError$Code` (smithy_query query="shape" shape="BatchPutMetricsError"), verbatim:
  "<code>INTERNAL_ERROR</code>: An internal error occured."
  "<code>VALIDATION_ERROR</code>: The metric data failed validation."
  "<code>METRIC_LIMIT_EXCEEDED</code>: The maximum amount of metrics per resource is exceeded."

Handler, services/service-com-amazonaws-sagemakermetrics-sagemakermetricsservice/src/ops/batch_put_metrics.rs:305-310:
```
            if raw.value.is_nan()
                || crate::service::member_text::states_no_value(&raw.metric_name)
            {
                errors.push(failure(CODE_INTERNAL_ERROR, index));
                continue;
            }
```
and its own header, batch_put_metrics.rs:49-54: "`INTERNAL_ERROR` — the point never became a measurement: a `Value` that is NOT A NUMBER ... or a `MetricName` with no non-blank character, which names no series to store it in."

The crate's own reading of the same member contradicts that classification — src/service/metric_name.rs:3-20: "What a `MetricName` that STATES a value is held to — the one reading of that member's modelled constraints this service takes, wherever it judges one. ... The member carries `@length 1..255` and `@pattern ^.+$` ... A member taken off that walk is judged HERE instead"; and its test rows, metric_name.rs:124 and metric_name.rs:154:
```
            ("one blank", " ", None),
            ("nothing at all", "", Some(Violation::Pattern)),
```
so "" is a modelled-constraint violation (the model's VALIDATION_ERROR sentence) and " " is admitted by every modelled constraint — yet batch_put_metrics.rs:305 short-circuits both to INTERNAL_ERROR before fails_modelled_validation (batch_put_metrics.rs:231-234) can call `metric_name::admits`.

Name-length symptom, src/state.rs:164-166:
```
        if trial_component_name.len() > MAX_NAME_BYTES || metric_name.len() > MAX_NAME_BYTES {
            return Err(RecordRejection::MetricLimitExceeded);
        }
```

Test coverage that pins today's codes (the reason they state is about naming a series, not about the model's own sentence): tests/all/metric_name_as_sent.rs:216-217 (`("nothing at all", "", 7.5, Fate::Refused("INTERNAL_ERROR"))`, `("one space", " ", 8.5, Fate::Refused("INTERNAL_ERROR"))`), tests/all/modelled_input_constraints.rs:467 and its doc at :393 ("a name that states no value is the `INTERNAL_ERROR` this service already reports, which is judged ahead of the modelled bounds"), tests/all/envelope_and_per_item_reporting.rs:904.

## Steps to Reproduce

1. PUT /BatchPutMetrics with {"TrialComponentName":"tc-codes","MetricData":[{"MetricName":"","Timestamp":1700000000,"Step":0,"Value":1.0}]}
2. Observe HTTP 200 with Errors=[{"Code":"INTERNAL_ERROR","MetricIndex":0}] — the model documents that code as "An internal error occured.", while the crate's own crate::service::metric_name::violation("") returns Violation::Pattern, i.e. metric data that failed the member's modelled @pattern, which the model documents VALIDATION_ERROR for
3. Repeat with "MetricName":" " (one space): still INTERNAL_ERROR at index 0, although metric_name.rs:124 asserts that value is admitted by every modelled constraint
4. Repeat with "Value":"NaN" and a well-formed MetricName: again INTERNAL_ERROR, for a fault that is wholly in the submitted metric data
5. Contrast with "MetricName" of 256 characters, which the same handler reports as VALIDATION_ERROR (tests/all/modelled_input_constraints.rs:438) — two readings of one member's modelled constraints answered under two different modelled codes
