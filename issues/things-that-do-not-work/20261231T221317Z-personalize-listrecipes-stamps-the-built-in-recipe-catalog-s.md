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
Issue-Commit: 486ec05b1a523b6f2ddb3b07258574a9ccd75ac4

# ListRecipes stamps the built-in recipe catalog's lastUpdatedDateTime with the current clock

> _Note: this issue was identified against the code base at commit `486ec05b1a523b6f2ddb3b07258574a9ccd75ac4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListRecipes

## Description
Cause 1 of 1: ListRecipes returns the service-managed recipe catalog with a lastUpdatedDateTime that is read from the clock at response/boot time instead of the catalog's own static value (fixture personalize-catalog-list-recipes, step task#1).

AWS: ListRecipes returns a list of RecipeSummary for Amazon Personalize's built-in (service-managed) recipes. Smithy: ListRecipes -> ListRecipesResponse.recipes: list<RecipeSummary>; RecipeSummary.creationDateTime and RecipeSummary.lastUpdatedDateTime both target `Date` (timestamp), documented as "The date and time (in Unix time) that the recipe was created / was last updated". The built-in recipes are a static catalog owned by the service, not per-account resources: a caller never creates or mutates them, so their creationDateTime/lastUpdatedDateTime are fixed catalog metadata and are identical from one call to the next. Recorded behavior confirms this: in the fixture both timestamp members carry a single stable catalog value for every recipe entry (aws-sims, aws-user-personalization, aws-user-personalization-v2, aws-similar-items, aws-trending-now, aws-personalized-ranking(-v2), aws-popularity-count, aws-item-affinity, aws-item-attribute-affinity, aws-semantic-similarity, and the aws-ecomm-* / aws-vod-* domain recipes). Status 200, no error.

Emulator: the emulator answers 200 with the right recipe names, ARNs, domains and a matching creationDateTime -- creationDateTime is NOT among the diverging keys -- but populates lastUpdatedDateTime for every one of the 21+ catalog entries from the current clock. Replay reports, for each recipe, `$.recipes[name="<recipe>"].lastUpdatedDateTime: value_mismatch (expected <static catalog value>, got <replay-time value>)`, with the identical clock-derived value repeated across all entries, i.e. one timestamp taken once at serve/boot time rather than the per-recipe constant the rest of the record uses. The divergence is therefore not replay noise in a per-run field of a message: it is an internal inconsistency in the emulator's own catalog, which serves a fixed creationDateTime beside a synthesized lastUpdatedDateTime for the same immutable entry.

Why: a client that relies on AWS's behavior sees the built-in recipe catalog appear to change on every emulator restart. Anything that caches recipe metadata and invalidates on lastUpdatedDateTime, snapshots/diffs ListRecipes output, or asserts creationDateTime <= lastUpdatedDateTime against a known catalog date gets a spurious "recipes were updated" signal and re-fetches or fails; in real AWS these values are stable constants, and the two timestamp members of a service-managed recipe agree.

Fix: the ListRecipes handler's built-in recipe catalog / seed data for the personalize service -- give each catalog RecipeSummary a constant lastUpdatedDateTime from the same static catalog definition that already supplies its name, recipeArn, status, domain and creationDateTime, instead of evaluating "now" when the catalog is materialized or serialized. DescribeRecipe reads from the same catalog and should return the same constant for the same recipe.

Traces: personalize-catalog-list-recipes#task#1 (ListRecipes, expected 200 / actual 200, all recipes' lastUpdatedDateTime diverge). No open issue covers ListRecipes or the recipe catalog; the open personalize issues concern CreateDataset/CreateRecommender/DescribeRecommender message wording, metric attributions and events ingestion.

## Evidence
Fixture personalize-catalog-list-recipes, step task#1, operation ListRecipes.
Expected status 200, actual status 200 -- the divergence is in the body.
Replay detail (abridged, one line per recipe, same shape for all 21+ entries):
  $.recipes[name="aws-sims"].lastUpdatedDateTime: value_mismatch (expected 1787926370.79, got 1798754819.402)
  $.recipes[name="aws-user-personalization"].lastUpdatedDateTime: value_mismatch (expected 1787926370.79, got 1798754819.402)
  $.recipes[name="aws-ecomm-popular-items-by-views"].lastUpdatedDateTime: value_mismatch (expected 1787926370.79, got 1798754819.402)
  ... same for aws-ecomm-*, aws-vod-*, aws-personalized-ranking(-v2), aws-similar-items, aws-item-affinity, aws-item-attribute-affinity, aws-semantic-similarity, aws-popularity-count, aws-trending-now, aws-user-personalization-v2
The literal epoch numbers above are this environment's values and are NOT the requirement; the requirement is that lastUpdatedDateTime is a constant drawn from the static catalog definition (the same one creationDateTime already comes from, which matched) and is therefore identical across calls and across emulator restarts, rather than the serve-time clock. $.recipes[*].creationDateTime, name, recipeArn, status and domain all matched, so only the lastUpdatedDateTime member is at fault.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay fixture personalize-catalog-list-recipes, step task#1 (POST / with X-Amz-Target AmazonPersonalize.ListRecipes, empty request body).
2. Observe the 200 response: every entry in $.recipes carries a lastUpdatedDateTime equal to the emulator's current/boot time, while creationDateTime carries the static catalog value.
3. Restart the emulator and call ListRecipes again: creationDateTime is unchanged, lastUpdatedDateTime has moved to the new clock value -- a service-managed recipe appears to have been updated although nothing can mutate it.
4. Expected: lastUpdatedDateTime is the recipe's fixed catalog timestamp, stable across calls and restarts, as recorded in the fixture.
