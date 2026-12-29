Issue-Source: trace-sweep-divergence
Issue-Trace: personalize-catalog-list-recipes
Issue-Step: task#1
Issue-Severity: LOW
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: personalize-catalog-list-recipes
Issue-Shape-Id: com.amazonaws.personalize#AmazonPersonalize
Issue-Key: personalize|ListRecipes|2xx->2xx|$.recipes[name="aws-ecomm-customers-who-viewed-x-also-viewed"].lastUpdatedDateTime
Issue-Key: personalize|ListRecipes|2xx->2xx|$.recipes[name="aws-ecomm-frequently-bought-together"].lastUpdatedDateTime
Issue-Key: personalize|ListRecipes|2xx->2xx|$.recipes[name="aws-ecomm-popular-items-by-purchases"].lastUpdatedDateTime
Issue-Key: personalize|ListRecipes|2xx->2xx|$.recipes[name="aws-ecomm-popular-items-by-views"].lastUpdatedDateTime
Issue-Key: personalize|ListRecipes|2xx->2xx|$.recipes[name="aws-ecomm-recommended-for-you"].lastUpdatedDateTime
Issue-Key: personalize|ListRecipes|2xx->2xx|$.recipes[name="aws-item-affinity"].lastUpdatedDateTime
Issue-Key: personalize|ListRecipes|2xx->2xx|$.recipes[name="aws-item-attribute-affinity"].lastUpdatedDateTime
Issue-Key: personalize|ListRecipes|2xx->2xx|$.recipes[name="aws-personalized-ranking"].lastUpdatedDateTime
Issue-Key: personalize|ListRecipes|2xx->2xx|$.recipes[name="aws-personalized-ranking-v2"].lastUpdatedDateTime
Issue-Key: personalize|ListRecipes|2xx->2xx|$.recipes[name="aws-popularity-count"].lastUpdatedDateTime
Issue-Key: personalize|ListRecipes|2xx->2xx|$.recipes[name="aws-semantic-similarity"].lastUpdatedDateTime
Issue-Key: personalize|ListRecipes|2xx->2xx|$.recipes[name="aws-similar-items"].lastUpdatedDateTime
Issue-Key: personalize|ListRecipes|2xx->2xx|$.recipes[name="aws-sims"].lastUpdatedDateTime
Issue-Key: personalize|ListRecipes|2xx->2xx|$.recipes[name="aws-trending-now"].creationDateTime
Issue-Key: personalize|ListRecipes|2xx->2xx|$.recipes[name="aws-trending-now"].lastUpdatedDateTime
Issue-Key: personalize|ListRecipes|2xx->2xx|$.recipes[name="aws-user-personalization"].lastUpdatedDateTime
Issue-Key: personalize|ListRecipes|2xx->2xx|$.recipes[name="aws-user-personalization-v2"].lastUpdatedDateTime
Issue-Key: personalize|ListRecipes|2xx->2xx|$.recipes[name="aws-vod-because-you-watched-x"].lastUpdatedDateTime
Issue-Key: personalize|ListRecipes|2xx->2xx|$.recipes[name="aws-vod-more-like-x"].lastUpdatedDateTime
Issue-Key: personalize|ListRecipes|2xx->2xx|$.recipes[name="aws-vod-most-popular"].lastUpdatedDateTime
Issue-Key: personalize|ListRecipes|2xx->2xx|$.recipes[name="aws-vod-top-picks"].lastUpdatedDateTime
Issue-Key: personalize|ListRecipes|2xx->2xx|$.recipes[name="aws-vod-trending-now"].lastUpdatedDateTime
Issue-Finder-Service: com.amazonaws.personalize#AmazonPersonalize
Issue-Trace-Services: com.amazonaws.personalize#AmazonPersonalize
Issue-Commit: 557e7db266743d7edd9e5ae1546edac1c284620e

# ListRecipes reports wrong published catalog timestamps for the service recipe catalog

> _Note: this issue was identified against the code base at commit `557e7db266743d7edd9e5ae1546edac1c284620e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListRecipes

## Description
Cause 1 of 1: ListRecipes returns the right recipes, the right ARNs, names, domains and statuses, and the right HTTP 200 — but the two timestamp members of every RecipeSummary it emits are taken from hand-written catalog constants that do not agree with what Amazon Personalize publishes, so the whole listing's date metadata diverges in one response.

AWS: Smithy: ListRecipes -> ListRecipesResponse$recipes (Recipes, len 0..100) of RecipeSummary; RecipeSummary$creationDateTime and RecipeSummary$lastUpdatedDateTime both target Date (timestamp), documented as "The date and time (in Unix time) that the recipe was created" / "... that the recipe was last updated". The model enumerates neither the recipe catalog nor its dates (recipeArn is a plain Arn string), so the published values are recorded behavior only. The recording shows, at HTTP 200: (a) a creationDateTime for the recipe aws-trending-now of 1664582400.0 (2022-10-01T00:00:00Z); (b) a lastUpdatedDateTime that is the SAME value for every one of the 22 enumerated recipes, carried with sub-second precision (1787926370.79 in that capture) and later than every entry's own creationDateTime. Every other recipe's creationDateTime in the listing matches, so only these two facets diverge.

Emulator: services/service-com-amazonaws-personalize-amazonpersonalize/src/state/pipeline.rs hard-codes the catalog instants. PUBLISHED_TRENDING_NOW = 1_698_796_800 (2023-11-01T00:00:00Z) is reported as aws-trending-now's creationDateTime instead of the published 2022-10-01T00:00:00Z — a wrong constant, not a clock effect, and reproducible on every call. RECIPE_CATALOG_REVISED_SECONDS_SINCE_EPOCH = 1_735_689_600 (2025-01-01T00:00:00Z, whole seconds) is returned as lastUpdatedDateTime for all 22 recipes, so every entry of the listing diverges on that member too. The replay reports all of these under one step as value_mismatch with expected/actual status both 200 — the shape and the status are correct, only the values are wrong.

Hypothesis (facet b): because the recorded lastUpdatedDateTime is identical across every recipe AND carries a fractional second, Amazon Personalize appears to stamp this member at response time rather than serve a stored per-entry revision date; that would make the specific recorded number a capture-time value that no fixed constant can ever match. The requirement is therefore NOT the literal 1787926370.79 from this capture (a per-run instant is never a requirement) but that the member not be pinned to a 2025-01-01 constant that is already in the past relative to the recordings; facet (a), by contrast, is a static published catalog fact and must be corrected to 2022-10-01T00:00:00Z exactly.

Why: a client that reads recipe metadata to decide whether its cached view of the catalog is stale, or that renders/compares recipe publication dates, gets a catalog whose entries all claim one stale revision instant and whose Trending-Now entry claims to have been published a year after it actually was. Ordering recipes by creationDateTime places aws-trending-now after the user-segmentation entries instead of before the next-generation ones, and any staleness check against lastUpdatedDateTime resolves the wrong way for every recipe in the catalog.

Fix: the service recipe catalog's date constants and the accessor that derives them, i.e. RecipeEntry::creation_date_time / recipe_catalog_last_updated and the PUBLISHED_* / RECIPE_CATALOG_REVISED_SECONDS_SINCE_EPOCH constants that feed recipe_summary_of; the ListRecipes handler itself (src/ops/list_recipes.rs) only maps the catalog and needs no change. DescribeRecipe reads the same catalog, so correcting it there fixes both reads consistently.

Traces: personalize-catalog-list-recipes step task#1 (ListRecipes, 200 vs 200, value_mismatch on $.recipes[name="aws-trending-now"].creationDateTime and on $.recipes[*].lastUpdatedDateTime for all 22 entries). Code: services/service-com-amazonaws-personalize-amazonpersonalize/src/state/pipeline.rs lines 146-192 (the catalog instants) and line 259 onward (the aws-trending-now entry).

No open personalize issue covers this: the open ones concern the control-plane/event-tracker wiring, DeleteCampaign being an unimplemented 501 scaffold, CreateDatasetImportJob completing synchronously, and personalize-runtime GetActionRecommendations validation — none touches the recipe catalog's reported dates.

## Evidence
Replay of fixture personalize-catalog-list-recipes, step task#1, verdict mismatch, expected_status 200 / actual_status 200.

Expected (recorded AWS response):
  $.recipes[name="aws-trending-now"].creationDateTime = 1664582400.0 (2022-10-01T00:00:00Z)
  $.recipes[*].lastUpdatedDateTime = 1787926370.79 for all 22 recipes (uniform, sub-second precision)

Actual (emulator):
  $.recipes[name="aws-trending-now"].creationDateTime = 1698796800 (2023-11-01T00:00:00Z)
  $.recipes[*].lastUpdatedDateTime = 1735689600 (2025-01-01T00:00:00Z) for all 22 recipes

Affected recipe entries on the lastUpdatedDateTime member: aws-ecomm-customers-who-viewed-x-also-viewed, aws-ecomm-frequently-bought-together, aws-ecomm-popular-items-by-purchases, aws-ecomm-popular-items-by-views, aws-ecomm-recommended-for-you, aws-item-affinity, aws-item-attribute-affinity, aws-personalized-ranking, aws-personalized-ranking-v2, aws-popularity-count, aws-semantic-similarity, aws-similar-items, aws-sims, aws-trending-now, aws-user-personalization, aws-user-personalization-v2, aws-vod-because-you-watched-x, aws-vod-more-like-x, aws-vod-most-popular, aws-vod-top-picks, aws-vod-trending-now (plus the remaining enumerated entry).

Source of the diverging values in the emulator:
  pipeline.rs: const PUBLISHED_TRENDING_NOW: u64 = 1_698_796_800;
  pipeline.rs: const RECIPE_CATALOG_REVISED_SECONDS_SINCE_EPOCH: u64 = 1_735_689_600;
  pipeline.rs: fn recipe_catalog_last_updated() -> SystemTime { catalog_instant(RECIPE_CATALOG_REVISED_SECONDS_SINCE_EPOCH) }

No divergence on status, error code, recipe set, ARNs, names, domains, recipeType or paging — only on the two timestamp members.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay fixture personalize-catalog-list-recipes, step task#1 (POST / with X-Amz-Target AmazonPersonalize.ListRecipes and an empty body, i.e. no domain, no maxResults, no nextToken).
2. Read the 200 response body's $.recipes array.
3. Observe $.recipes[name="aws-trending-now"].creationDateTime is 1698796800 (2023-11-01T00:00:00Z) where the published catalog entry is 2022-10-01T00:00:00Z.
4. Observe every entry's lastUpdatedDateTime is the single whole-second constant 1735689600 (2025-01-01T00:00:00Z) rather than the later, sub-second-precision instant the recorded AWS response carries uniformly across all entries.
5. Call DescribeRecipe for arn:aws:personalize:::recipe/aws-trending-now to confirm the same catalog constants back the single-entry read.
