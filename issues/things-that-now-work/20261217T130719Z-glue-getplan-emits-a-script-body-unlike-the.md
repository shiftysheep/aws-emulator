Issue-Source: trace-sweep-divergence
Issue-Trace: glue-get-plan-script-generation
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-get-plan-script-generation glue-plan-language-enum-edge
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|GetPlan|2xx->2xx|$.PythonScript
Issue-Key: glue|GetPlan|2xx->4xx|$.ScalaCode
Issue-Key: glue|GetPlan|2xx->4xx|status
Issue-Key: glue|GetPlan|2xx->2xx|$.ScalaCode
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: c153ed9d85eeee575bb763b69d4d6f848ac6732f

# Glue GetPlan emits a script body unlike the recorded Python and Scala templates

> _Note: this issue was identified against the code base at commit `c153ed9d85eeee575bb763b69d4d6f848ac6732f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetPlan

## Description
3 causes in GetPlan's script generation.

Cause 1 of 3: the generated PythonScript body diverges.
AWS (recorded behavior only): GetPlan returns a PySpark script with the fixed preamble (`import sys`, `from awsglue.transforms import *`, `from awsglue.utils import getResolvedOptions`, `from pyspark.context import SparkContext`, `from awsglue.context import GlueContext`, `from awsglue.job import Job`), the `## @params: [JOB_NAME]` block, then one annotated stanza per plan node - `## @type: DataSource` / `## @args: [...]` / `## @return:` / `## @inputs:` followed by the `glueContext.create_dynamic_frame.from_catalog(...)` call, the ApplyMapping stanza with the mapping tuples, the DataSink stanza with `glueContext.write_dynamic_frame.from_options(...)`, and a closing `job.commit()`. Database, table, mapping tuples and the S3 path come from the request.
Emulator: HTTP 200 but a different script body (the recorded text and the emulator's diverge after the preamble).
Why: GetPlan exists so a caller can take the script and run it; a body that does not match the service's template produces a script a client cannot use or diff against the real service.
Fix: the GetPlan handler's script generator.
Traces: glue-get-plan-script-generation#task#3.

Cause 2 of 3: Language=SCALA is refused. AWS: HTTP 200 with `ScalaCode` carrying the Scala template (the `com.amazonaws.services.glue.*` imports, `object GlueApp`, `GlueArgParser.getResolvedOptions`, `glueContext.getCatalogSource(...)`, `applyMapping(...)`, `getSinkWithFormat(...)`). Emulator: HTTP 400 with `ScalaCode` absent. Why: a Scala plan cannot be obtained at all. Traces: glue-plan-language-enum-edge#task#4.

Cause 3 of 3: where ScalaCode is returned, its body diverges from the recorded Scala template in the same way cause 1 diverges for Python. Traces: glue-plan-language-enum-edge#task#5.

## Evidence
Cause 1 - expected the recorded PySpark script (preamble, `## @type:`/`## @args:`/`## @return:`/`## @inputs:` stanzas per node, `job.commit()`); actual a different `PythonScript` body, status 200 both sides.
Cause 2 - expected HTTP 200 with `ScalaCode` present; actual HTTP 400 with `ScalaCode` missing.
Cause 3 - expected the recorded Scala template in `ScalaCode`; actual a different body, status 200 both sides.

## Steps to Reproduce
Replay glue-get-plan-script-generation step task#3 and glue-plan-language-enum-edge steps task#4 and task#5: call GetPlan for the recorded mapping with Language PYTHON and SCALA and diff `PythonScript`/`ScalaCode` against the recording.
