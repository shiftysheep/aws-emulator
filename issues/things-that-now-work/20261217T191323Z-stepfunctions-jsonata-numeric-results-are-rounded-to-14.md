Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: stepfunctions.jsonata-max-min-abs-ceil-power-sqrt-compute-from-execution-input
Issue-Shape-Id: com.amazonaws.sfn#AWSStepFunctions
Issue-Key: stepfunctions.jsonata-max-min-abs-ceil-power-sqrt-compute-from-execution-input|run#11|AssertionError|assert key in got and got[key] == expected, (
Issue-Finder-Service: com.amazonaws.sfn#AWSStepFunctions
Issue-Trace-Services: com.amazonaws.sfn#AWSStepFunctions
Issue-Commit: 1bb98662aff452177dcdf89bae4c94c72075c876

# stepfunctions: JSONata numeric results are rounded to 14 significant digits, so $power/$sqrt outputs lose IEEE-754 double precision

> _Note: this issue was identified against the code base at commit `1bb98662aff452177dcdf89bae4c94c72075c876`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartExecution

## Description
One net-new root cause in the Step Functions JSONata evaluator's numeric handling. It is net-new relative to the open issues 20261217T075200Z-stepfunctions-8-causes-the-jsonata-function-library-is.md, 20261127T221043Z-stepfunctions-10-causes-the-jsonata-evaluator-is-missing.md and 20261217T075200Z-stepfunctions-8-causes-in-jsonata-evaluation-semantics-and.md — none of them carries this check id, and none of them concerns the precision of a numeric result that the evaluator does compute (here $max, $min, $abs, $ceil and the integral $power/$sqrt cases all evaluate and are correct).

Cause 1 of 1: a non-terminating JSONata numeric result is emitted rounded to 14 significant digits instead of the full double.
AWS: the JSONata dialect of Step Functions computes numbers as IEEE-754 doubles and serialises them into the state output with the full (shortest round-trip) representation of that double, so $power(base, -2) for base=3 yields 0.1111111111111111 and $sqrt of a non-square yields the full 17-significant-digit double. recorded behavior only — Smithy models the ASL program only as the opaque CreateStateMachine.definition string (target Definition), and DescribeExecution.output as an opaque SensitiveData string, so the numeric format is not in the model; the recording shows the full-precision double in the execution output and in the PassStateExited output.
Emulator: the same expression returns a value truncated/rounded to 14 significant digits — $power($states.input.base, -2) with base=3 gave 0.11111111111111 where AWS gives 0.1111111111111111. The execution still SUCCEEDEDs, so this is a silent value divergence, not a refusal; every irrational or non-terminating result ($sqrt of a non-square, $power with a negative or fractional exponent, any division-like computation) is affected the same way, while integral results are unaffected. Fixed part of the behavior: the output member names and the SUCCEEDED status; variable parts: the operand values, which come from the execution input.
Why: a client that recomputes or compares the number (a checksum, a unit-price or rate computed in the workflow, a value echoed back and re-asserted downstream, or a Choice/JSONata comparison against a locally computed double) sees a different number than AWS produces. Equality checks against a double computed by the caller fail, and accumulated rounding drifts over iterations of a Map or a loop.
Fix: the JSONata evaluator's numeric result serialisation in the Step Functions engine (the number formatting applied when an evaluated JSONata value is written into a state's Output / the execution output and history events) — carry and emit the full IEEE-754 double (shortest representation that round-trips) rather than formatting to a fixed 14 significant digits.
Traces: stepfunctions.jsonata-max-min-abs-ceil-power-sqrt-compute-from-execution-input.

## Evidence
Check stepfunctions.jsonata-max-min-abs-ceil-power-sqrt-compute-from-execution-input, STANDARD state machine with QueryLanguage JSONata and a single Pass state whose Output holds {"powNeg": "{% $power($states.input.base, -2) %}", ...}.
Expected (AWS): the execution output member powNeg == 0.1111111111111111 for base 3 — the full double of base**-2.
Actual (emulator): the execution SUCCEEDED and powNeg == 0.11111111111111 (14 significant digits).
Assertion from the replay: AssertionError: $power($states.input.base, -2) over {'nums': [94, -91.5, 22.75, 183], 'base': 3, 'exp': 6, 'neg': -91.75, 'frac': 91.125, 'square': 8649} gave 0.11111111111111, expected 0.1111111111111111.
The operand values above are one run's per-run operand set (the check derives them from a seed); only the precision of the returned double is the requirement. The sibling members computed from the same input ($max, $min, $abs, $ceil, the integral $power/$sqrt) matched, which localises the divergence to the formatting of non-terminating results rather than to the functions themselves.

## Steps to Reproduce
1. CreateStateMachine (type STANDARD) with definition {"QueryLanguage":"JSONata","StartAt":"Compute","States":{"Compute":{"Type":"Pass","Output":{"powNeg":"{% $power($states.input.base, -2) %}","sqrtIrr":"{% $sqrt($states.input.base) %}"},"End":true}}}.
2. StartExecution with input {"base": 3} and poll DescribeExecution until the status is terminal.
3. The status is SUCCEEDED; parse output and compare powNeg to the double 1/9. The emulator returns 0.11111111111111 (14 significant digits) where AWS returns 0.1111111111111111; sqrtIrr is truncated the same way. GetExecutionHistory's PassStateExited output carries the same truncated value.
