Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__databrew.deploy-databrew-recipe-and-schedule-round-trip-and-delete
Issue-Key: cloudformation__databrew.deploy-databrew-recipe-and-schedule-round-trip-and-delete|run#11|AssertionError|assert listed == [out["RecipeRef"]], f"ListRecipes named {recipe_name!r}: {listed!r}"
Issue-Finder-Service: com.amazonaws.databrew#AWSGlueDataBrew
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.databrew#AWSGlueDataBrew
Issue-Commit: e5112b1e1508f2e2e00ac92352f16b2e143d2996

# cloudformation__databrew: AWS::DataBrew::Recipe and ::Schedule are stub-provisioned — the stack reaches CREATE_COMPLETE and resolves Ref, but ListRecipes/ListSchedules never see the resources

> _Note: this issue was identified against the code base at commit `e5112b1e1508f2e2e00ac92352f16b2e143d2996`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
One root cause (Cause 1 of 1), grounded in the single surviving failing check of this service: a CloudFormation stack that declares AWS::DataBrew::Recipe and AWS::DataBrew::Schedule settles CREATE_COMPLETE and resolves each resource's Ref, but nothing is ever written into DataBrew state, so DataBrew's own read APIs do not see the resources.

Failing check id: cloudformation__databrew.deploy-databrew-recipe-and-schedule-round-trip-and-delete

Related open issue (does NOT cover this check — the suite reports this failure as unowned): 20261109T155800Z-cloudformation-databrew-2-net-new-causes-aws-databrew.md. Its Cause 2 (databrew ListRecipes answering NotImplemented) is the failure this same check used to hit and has since been fixed (20261216T214511Z-databrew-listrecipes-stub.md, status fixed): ListRecipes now answers 200. This is NOT a reopen of that fix — the operation is no longer refused; it answers successfully with a list that is missing the stack-created recipe. The now-visible defect behind it is the CloudFormation-side provisioning of the DataBrew resource types, which that fix did not touch, and which this check's replay key is not carried by any open issue.

AWS: a CloudFormation resource type's create handler calls the owning service's control-plane API, so once a stack reports CREATE_COMPLETE its AWS::DataBrew::Recipe / AWS::DataBrew::Schedule are first-class DataBrew resources, visible through DataBrew's own reads, with the Ref resolving to the resource Name. Smithy (com-amazonaws-databrew-awsgluedatabrew): ListRecipes -> GET /recipes, HTTP 200, output member `Recipes` @required (RecipeList), paginated {inputToken: NextToken, outputToken: NextToken, items: Recipes, pageSize: MaxResults}, input RecipeVersion as the `recipeVersion` query parameter, only modeled error ValidationException (400). ListSchedules -> GET /schedules, HTTP 200, output member `Schedules` @required (ScheduleList), paginated the same way, only modeled error ValidationException (400). DescribeRecipe -> GET /recipes/{Name} with `recipeVersion` query, 200 with @required Name plus Steps/Tags (errors ResourceNotFoundException 404, ValidationException 400); DescribeSchedule -> GET /schedules/{Name}, 200 with @required Name plus CronExpression/Tags (same errors). So, for a stack whose AWS::DataBrew::Recipe is named N and whose AWS::DataBrew::Schedule is named S, AWS answers ListRecipes(RecipeVersion="LATEST_WORKING") with exactly one entry whose Name is N (equal to the resource's Ref output), ListSchedules with one entry named S, and the matching Describe* calls with 200 carrying the templated Steps/CronExpression plus the propagated stack tag and the template's own resource Tags.

Emulator: the DataBrew resource types are registered well enough that CreateStack is accepted, the stack settles CREATE_COMPLETE and the stack Outputs carry resolved RecipeRef and ScheduleRef — but no recipe or schedule is written into DataBrew state. Replay evidence: immediately after CREATE_COMPLETE, ListRecipes paged in full (RecipeVersion="LATEST_WORKING") contains no entry for the stack's recipe name — AssertionError: ListRecipes named 'sim2real-dbrecipe-<suffix>': [] where exactly [<the RecipeRef output>] is required. ListRecipes itself answers 200 with the required `Recipes` member; the list is simply empty. The check dies at that assertion before the DescribeRecipe / ListSchedules / DescribeSchedule readbacks and before the post-delete ResourceNotFoundException contract, so the schedule path and the tag/property readbacks are untestable but provisioned by the same handlers and presumed to have the same gap.

Why: a client that deploys DataBrew estate through CloudFormation gets a green stack and a usable Ref, and then every DataBrew call against that identifier returns nothing or refuses. Recipes and schedules cannot be enumerated, described, attached to jobs or scheduled; infrastructure-as-code pipelines that assert on post-deploy readback break while CloudFormation reports success; and teardown verification is meaningless because the post-delete ResourceNotFoundException (DescribeRecipe: fixed text "The recipe " + " for version " + " wasn't found." with the Name and RecipeVersion taken from the request; DescribeSchedule: fixed text "Schedule " + " not found" with the Name taken from the request) is indistinguishable from the create having silently done nothing.

Fix: the CloudFormation resource provisioners for AWS::DataBrew::Recipe and AWS::DataBrew::Schedule (the resource-type registry's create/update/delete handlers in the cloudformation service crate) must drive the real DataBrew control-plane operations — CreateRecipe/CreateSchedule on create, UpdateRecipe/UpdateSchedule on update, DeleteRecipe/DeleteSchedule on delete — writing into the databrew crate's state store rather than synthesizing a physical id and returning CREATE_COMPLETE. Tag handling belongs in the same place: the stack-level tag propagated to every taggable resource plus the template's own resource Tags must read back through DescribeRecipe/DescribeSchedule, and the stack delete must leave DataBrew answering the exact ResourceNotFoundException wording above for those names.

Traces: cloudformation__databrew.deploy-databrew-recipe-and-schedule-round-trip-and-delete.

## Evidence
Suite: 30/42 passed. Per-service: cloudformation__databrew 0/9 (0%), databrew 28/29, databrew__kms 1/3, cloudtrail__databrew 1/1 ✓.

Check `cloudformation__databrew.deploy-databrew-recipe-and-schedule-round-trip-and-delete` [mismatch]:
  1. CreateStack with a template declaring {"Recipe": AWS::DataBrew::Recipe {Name: <r>, Steps: [{Action: {Operation: "UPPER_CASE", Parameters: {sourceColumn: "col1"}}}], Tags: [{Key: sim2real-recipe, Value: <r>}]}, "Schedule": AWS::DataBrew::Schedule {Name: <s>, CronExpression: "cron(0 12 * * ? *)", Tags: [{Key: sim2real-schedule, Value: <s>}]}} and Outputs RecipeRef/ScheduleRef Ref-ing each; stack tag sim2real=<stack>.
  2. The stack settles CREATE_COMPLETE and Outputs resolve RecipeRef and ScheduleRef.
  Expected (AWS): databrew.ListRecipes(RecipeVersion="LATEST_WORKING"), all pages, filtered on Name == <r>, yields exactly [<RecipeRef output>].
  Actual (emulator): [] — AssertionError: ListRecipes named 'sim2real-dbrecipe-02ad18c90672': []   (the per-run suffix in the name is not part of the requirement).
  ListRecipes itself returns HTTP 200 with the @required `Recipes` member present, so the divergence is the missing resource, not a refusal: the earlier NotImplemented refusal of ListRecipes (fixed issue 20261216T214511Z-databrew-listrecipes-stub.md) is gone.
  Not reached, same provisioning path, same expectation: DescribeRecipe(Name=<r>, RecipeVersion="LATEST_WORKING") -> 200 with Steps == [{Action: {Operation: "UPPER_CASE", Parameters: {sourceColumn: "col1"}}, ConditionExpressions: []}] and Tags {sim2real: <stack>, sim2real-recipe: <r>}; ListSchedules -> exactly [<ScheduleRef output>]; DescribeSchedule(Name=<s>) -> 200 with CronExpression "cron(0 12 * * ? *)" and Tags {sim2real: <stack>, sim2real-schedule: <s>}; after DeleteStack, DescribeRecipe -> ResourceNotFoundException "The recipe <r> for version LATEST_WORKING wasn't found." and DescribeSchedule -> ResourceNotFoundException "Schedule <s> not found".

## Steps to Reproduce
1. cloudformation.CreateStack(StackName=<stack>, Tags=[{Key: "sim2real", Value: <stack>}], TemplateBody=a template whose Resources are {"Recipe": {"Type": "AWS::DataBrew::Recipe", "Properties": {"Name": <r>, "Steps": [{"Action": {"Operation": "UPPER_CASE", "Parameters": {"sourceColumn": "col1"}}}], "Tags": [{"Key": "sim2real-recipe", "Value": <r>}]}}, "Schedule": {"Type": "AWS::DataBrew::Schedule", "Properties": {"Name": <s>, "CronExpression": "cron(0 12 * * ? *)", "Tags": [{"Key": "sim2real-schedule", "Value": <s>}]}}} and Outputs {"RecipeRef": {"Value": {"Ref": "Recipe"}}, "ScheduleRef": {"Value": {"Ref": "Schedule"}}}.
2. Poll cloudformation.DescribeStacks(StackName=<StackId>) until CREATE_COMPLETE (it reaches it) and read the Outputs — RecipeRef and ScheduleRef resolve.
3. databrew.ListRecipes(RecipeVersion="LATEST_WORKING") across all pages and filter on Name == <r>: the list is empty instead of containing exactly the RecipeRef value.
4. Likewise databrew.ListSchedules filtered on Name == <s>, and databrew.DescribeRecipe(Name=<r>, RecipeVersion="LATEST_WORKING") / databrew.DescribeSchedule(Name=<s>), which do not resolve the stack-created resources.
