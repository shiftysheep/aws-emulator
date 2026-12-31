Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: personalize.recommender-recipe-of-another-domain-rejected
Issue-Shape-Id: com.amazonaws.personalize#AmazonPersonalize
Issue-Key: personalize.recommender-recipe-of-another-domain-rejected|run#53|AssertionError|assert got == ("InvalidInputException",
Issue-Finder-Service: com.amazonaws.personalize#AmazonPersonalize
Issue-Trace-Services: com.amazonaws.personalize#AmazonPersonalize
Issue-Commit: 42f085386e59099780ce91956a10db5976386dc3

# CreateRecommender words the domain-mismatch refusal with an invented sentence instead of the schema/recipe domain-match message

> _Note: this issue was identified against the code base at commit `42f085386e59099780ce91956a10db5976386dc3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateRecommender

## Description
Cause 1 of 1: the message carried by InvalidInputException when CreateRecommender is asked for a recipe whose domain is not the destination Domain dataset group's domain is invented wording rather than the sentence Amazon Personalize answers. Failing check: personalize.recommender-recipe-of-another-domain-rejected.

AWS: Smithy (com.amazonaws.personalize#CreateRecommender) models recipeArn as required (Arn, len 0..256, pattern ^arn:([a-z\d-]+):personalize:.*:.*:.+$) and documents it as "For a recommender, a recipe is a Domain dataset group use case. Only Domain dataset group use cases can be used to create a recommender"; InvalidInputException (HTTP 400) is the modeled refusal and the model says nothing about its text, so the wording is recorded behavior only. The recording shows AWS refusing a use-case recipe of the wrong domain with HTTP 400, code InvalidInputException and the message template:

  "Schema <interactionsSchemaArn> domain must match recipe <recipeArn> domain."

Fixed text: "Schema ", " domain must match recipe ", " domain." — AWS frames the mismatch against the SCHEMA of the group's Interactions dataset, not against the group or its domain string, and names neither domain value. Variable parts: <interactionsSchemaArn> is the schemaArn of the Interactions dataset registered in the dataset group named by datasetGroupArn, and <recipeArn> is the request's recipeArn verbatim. Neither domain name appears in the message at all.

Emulator: the same request is refused with the right code (InvalidInputException) but this message instead:

  "Recipe <recipeArn> is a <recipeDomain> use case and cannot be used in a dataset group of domain <groupDomain>."

The replay recorded ('InvalidInputException', 'Recipe arn:aws:personalize:::recipe/aws-vod-top-picks is a VIDEO_ON_DEMAND use case and cannot be used in a dataset group of domain ECOMMERCE.') where AWS answers the "Schema ... domain must match recipe ... domain." sentence. Every clause of the emulator's sentence is invented: it leads with "Recipe" rather than "Schema", it names the recipe's domain and the group's domain (AWS names neither), and it never mentions the Interactions schema ARN that AWS's message is built around.

Why: the domain-mismatch refusal is the message a client reads when it wires a Domain dataset group to a use case. A client that matches on AWS's sentence (or extracts the schema ARN from it to point a user at the schema that has to change) finds neither the wording nor the schema ARN, so error-text matching fails and remediation guidance built from the message is wrong. The message is also the only place AWS reveals WHICH schema the service judged, so the emulator's text drops information a caller depends on.

Note: because this assertion aborts the check, the three later refusals of the same check (a VIDEO_ON_DEMAND recipe carrying a system tag key, the system-tag ValidationException on a matching ECOMMERCE recipe, and the "Recommender creation with <customRecipeArn> recipe is not supported." refusal of a custom recipe) were never exercised; they may hold further divergences behind this one.

Fix: the message builder for this refusal, `recipe_of_another_domain_message` in services/service-com-amazonaws-personalize-amazonpersonalize/src/state/recommenders.rs, and its call site in the CreateRecommender handler, which must resolve the destination dataset group's Interactions dataset schemaArn and pass it instead of the two domain names.

Traces: personalize.recommender-recipe-of-another-domain-rejected.

## Evidence
Failing check: [mismatch] personalize.recommender-recipe-of-another-domain-rejected
Assertion (check line 243): assert got == ("InvalidInputException", f"Schema {schema_arn} domain must match recipe {_VIDEO_RECIPE} domain.")
AssertionError: a VIDEO_ON_DEMAND recipe on the ECOMMERCE group answered ('InvalidInputException', 'Recipe arn:aws:personalize:::recipe/aws-vod-top-picks is a VIDEO_ON_DEMAND use case and cannot be used in a dataset group of domain ECOMMERCE.')

Expected (AWS, HTTP 400 / InvalidInputException): message = "Schema " + <interactions schema ARN of the dataset group> + " domain must match recipe " + <request recipeArn> + " domain."
Actual (emulator, HTTP 400 / InvalidInputException): message = "Recipe " + <request recipeArn> + " is a " + <recipe domain> + " use case and cannot be used in a dataset group of domain " + <group domain> + "."

Code and status agree; only the message text diverges. Emulator source: services/service-com-amazonaws-personalize-amazonpersonalize/src/ops/create_recommender.rs lines 258-264 build the refusal via recipe_of_another_domain_message(&input.recipe_arn, recipe_domain, &group_domain), defined in services/service-com-amazonaws-personalize-amazonpersonalize/src/state/recommenders.rs — the handler never resolves the group's Interactions schema ARN that AWS's message is worded around.

## Steps to Reproduce
1. Create an Interactions schema for the ECOMMERCE domain and a dataset group with domain="ECOMMERCE"; wait for ACTIVE.
2. CreateDataset(datasetType="Interactions") in that group with the schema above; wait for ACTIVE, then run a CreateDatasetImportJob to ACTIVE so the group holds records (otherwise the earlier "Dataset group must contain an INTERACTIONS dataset..." refusal fires first).
3. Call CreateRecommender(name=<any valid name>, datasetGroupArn=<the ECOMMERCE group>, recipeArn="arn:aws:personalize:::recipe/aws-vod-top-picks") — a VIDEO_ON_DEMAND use case against an ECOMMERCE group.
4. Observe the refusal: HTTP 400 InvalidInputException with message "Recipe arn:aws:personalize:::recipe/aws-vod-top-picks is a VIDEO_ON_DEMAND use case and cannot be used in a dataset group of domain ECOMMERCE." AWS answers "Schema <interactionsSchemaArn> domain must match recipe arn:aws:personalize:::recipe/aws-vod-top-picks domain."

Replay: run_behavioral_suite, check personalize.recommender-recipe-of-another-domain-rejected.
