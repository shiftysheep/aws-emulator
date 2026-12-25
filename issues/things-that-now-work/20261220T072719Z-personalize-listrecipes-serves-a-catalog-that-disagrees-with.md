Issue-Source: trace-sweep-divergence
Issue-Trace: personalize-catalog-list-recipes
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: personalize-catalog-list-recipes
Issue-Shape-Id: com.amazonaws.personalize#AmazonPersonalize
Issue-Key: personalize|ListRecipes|2xx->2xx|$.recipes[name="aws-ecomm-customers-who-viewed-x-also-viewed"].lastUpdatedDateTime
Issue-Key: personalize|ListRecipes|2xx->2xx|$.recipes[name="aws-ecomm-frequently-bought-together"].lastUpdatedDateTime
Issue-Key: personalize|ListRecipes|2xx->2xx|$.recipes[name="aws-ecomm-popular-items-by-purchases"].lastUpdatedDateTime
Issue-Key: personalize|ListRecipes|2xx->2xx|$.recipes[name="aws-ecomm-popular-items-by-views"].lastUpdatedDateTime
Issue-Key: personalize|ListRecipes|2xx->2xx|$.recipes[name="aws-ecomm-recommended-for-you"].lastUpdatedDateTime
Issue-Key: personalize|ListRecipes|2xx->2xx|$.recipes[name="aws-item-affinity"].creationDateTime
Issue-Key: personalize|ListRecipes|2xx->2xx|$.recipes[name="aws-item-affinity"].lastUpdatedDateTime
Issue-Key: personalize|ListRecipes|2xx->2xx|$.recipes[name="aws-item-attribute-affinity"].creationDateTime
Issue-Key: personalize|ListRecipes|2xx->2xx|$.recipes[name="aws-item-attribute-affinity"].lastUpdatedDateTime
Issue-Key: personalize|ListRecipes|2xx->2xx|$.recipes[name="aws-next-best-action"]
Issue-Key: personalize|ListRecipes|2xx->2xx|$.recipes[name="aws-personalized-ranking"].lastUpdatedDateTime
Issue-Key: personalize|ListRecipes|2xx->2xx|$.recipes[name="aws-personalized-ranking-v2"].creationDateTime
Issue-Key: personalize|ListRecipes|2xx->2xx|$.recipes[name="aws-personalized-ranking-v2"].lastUpdatedDateTime
Issue-Key: personalize|ListRecipes|2xx->2xx|$.recipes[name="aws-popularity-count"].lastUpdatedDateTime
Issue-Key: personalize|ListRecipes|2xx->2xx|$.recipes[name="aws-semantic-similarity"].creationDateTime
Issue-Key: personalize|ListRecipes|2xx->2xx|$.recipes[name="aws-semantic-similarity"].lastUpdatedDateTime
Issue-Key: personalize|ListRecipes|2xx->2xx|$.recipes[name="aws-similar-items"].creationDateTime
Issue-Key: personalize|ListRecipes|2xx->2xx|$.recipes[name="aws-similar-items"].lastUpdatedDateTime
Issue-Key: personalize|ListRecipes|2xx->2xx|$.recipes[name="aws-sims"].lastUpdatedDateTime
Issue-Key: personalize|ListRecipes|2xx->2xx|$.recipes[name="aws-trending-now"].creationDateTime
Issue-Key: personalize|ListRecipes|2xx->2xx|$.recipes[name="aws-trending-now"].lastUpdatedDateTime
Issue-Key: personalize|ListRecipes|2xx->2xx|$.recipes[name="aws-user-personalization"].creationDateTime
Issue-Key: personalize|ListRecipes|2xx->2xx|$.recipes[name="aws-user-personalization"].lastUpdatedDateTime
Issue-Key: personalize|ListRecipes|2xx->2xx|$.recipes[name="aws-user-personalization-v2"].creationDateTime
Issue-Key: personalize|ListRecipes|2xx->2xx|$.recipes[name="aws-user-personalization-v2"].lastUpdatedDateTime
Issue-Key: personalize|ListRecipes|2xx->2xx|$.recipes[name="aws-user-segmentation"]
Issue-Key: personalize|ListRecipes|2xx->2xx|$.recipes[name="aws-vod-because-you-watched-x"].lastUpdatedDateTime
Issue-Key: personalize|ListRecipes|2xx->2xx|$.recipes[name="aws-vod-more-like-x"].lastUpdatedDateTime
Issue-Key: personalize|ListRecipes|2xx->2xx|$.recipes[name="aws-vod-most-popular"].lastUpdatedDateTime
Issue-Key: personalize|ListRecipes|2xx->2xx|$.recipes[name="aws-vod-top-picks"].lastUpdatedDateTime
Issue-Key: personalize|ListRecipes|2xx->2xx|$.recipes[name="aws-vod-trending-now"].lastUpdatedDateTime
Issue-Finder-Service: com.amazonaws.personalize#AmazonPersonalize
Issue-Trace-Services: com.amazonaws.personalize#AmazonPersonalize
Issue-Commit: 968588ffe0e3031cc54e1faf262663f315bdc1c9

# Personalize ListRecipes serves a catalog that disagrees with AWS: wrong recipe creationDateTime values and two recipes AWS does not list

> _Note: this issue was identified against the code base at commit `968588ffe0e3031cc54e1faf262663f315bdc1c9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListRecipes

## Description
Cause 1 of 1: the published recipe catalog `ListRecipes` serves is not AWS's published catalog — several entries report a `creationDateTime` that is not the instant AWS reports for that recipe, and the listing contains two recipe entries the recorded AWS listing does not contain at all. Fixture `personalize-catalog-list-recipes`, step `task#1`.

AWS: `ListRecipes` (Smithy: com.amazonaws.personalize#ListRecipes -> ListRecipesResponse$recipes : Recipes, @length 0..100, members of RecipeSummary {name, recipeArn, status, creationDateTime: Date, lastUpdatedDateTime: Date, domain}) "Returns a list of available recipes. The response provides the properties for each recipe, including the recipe's Amazon Resource Name (ARN)." `RecipeSummary$creationDateTime` is documented as "The date and time (in Unix time) that the recipe was created". A recipe is the SERVICE's resource — no caller creates one — so each entry's name/ARN and its creationDateTime are fixed published catalog facts, identical for every caller and every account, not per-request values. The model does not enumerate the catalog itself, so the membership and the per-recipe instants are recorded behavior only: the recording of a plain `ListRecipes` (no `domain`, no `recipeProvider`) is the statement of which recipes AWS publishes and what creation instant each one reports. HTTP status is 200 in both the recording and the emulator; there is no error involved.

Emulator: status 200, but the body's recipe set and per-entry dates diverge from the recording:
  * creationDateTime is drawn from a handful of coarse per-release constants instead of each recipe's own publication instant, so entries that AWS reports with distinct instants all collapse onto one release date. Replay reports, per recipe (expected -> actual, Unix seconds): aws-item-affinity 1626307200.0 -> 1638144000; aws-item-attribute-affinity 1629849600.0 -> 1638144000; aws-similar-items 1560124800.0 -> 1638144000; aws-personalized-ranking-v2 1704067200.0 -> 1701043200; aws-semantic-similarity 1715040000.0 -> 1733097600; and further creationDateTime mismatches on aws-trending-now, aws-user-personalization and aws-user-personalization-v2. The pattern is that three recipes with different AWS creation instants are all stamped with the single `PUBLISHED_WITH_USER_SEGMENTATION` constant, and the v2/semantic entries are stamped with release constants that are not the instants AWS reports.
  * the listing carries two entries the recorded AWS listing does not: `aws-next-best-action` and `aws-user-segmentation` are reported as whole-element divergences (the element itself, not one of its members, so it is a presence difference), and they do not appear in the sorted expected-side member mismatches — the emulator serves them, the recording does not.
  * every entry's `lastUpdatedDateTime` also differs (expected 1787926370.79 for every recipe, actual a single constant 1735689600). NOTE for the fixer: the expected value is identical across all recipes and carries sub-second precision close to the capture instant, so it is a per-run capture-time value and is NOT itself a requirement — do not chase that literal number. What it does show is that AWS reports one shared catalog-revision instant for every entry, which the emulator also does, so only the membership and creationDateTime divergences above are actionable here.

Why: the recipe catalog is what a client reads to choose a `recipeArn` for `CreateSolution` and to present the available recipes. A client that enumerates recipes gets two recipes AWS does not publish in this listing, so a solution created against them succeeds in the emulator and fails against AWS; and any client, test or snapshot that keys on a recipe's published creationDateTime (ordering recipes by publication, asserting catalog contents, caching on the pair name+creationDateTime) sees instants that are wrong and, worse, collided onto one date for three distinct recipes.

Fix: the service's state — the static recipe catalog this operation reads, not the handler. The catalog entries and their publication-instant constants belong in the Personalize crate's pipeline state module; the `ListRecipes` handler itself only pages and maps the catalog through `recipe_summary_of`, so the entries' `published_seconds_since_epoch` values must be per-recipe publication instants rather than shared release constants, and the two entries AWS does not list must not be served by the default (undomained) listing.

Traces: fixture `personalize-catalog-list-recipes` step `task#1` (ListRecipes, expected 200 / actual 200, body divergence on $.recipes[*].creationDateTime and on the presence of $.recipes[name="aws-next-best-action"] and $.recipes[name="aws-user-segmentation"]).

No open issue covers this: the existing Personalize issues cover not-found text (20261217T103745Z), tag/solution-version read-after-write (20261215T002133Z), minted ARN/date shape (20261210T064126Z), ListFilters and DeleteCampaign stubs, and none of them touches the recipe catalog.

## Evidence
Replay of fixture `personalize-catalog-list-recipes`, step `task#1`, operation ListRecipes, verdict mismatch, expected_status 200 / actual_status 200.

Body divergences reported by the replay:
  $.recipes[name="aws-item-affinity"].creationDateTime: expected 1626307200.0, got 1638144000
  $.recipes[name="aws-item-attribute-affinity"].creationDateTime: expected 1629849600.0, got 1638144000
  $.recipes[name="aws-similar-items"].creationDateTime: expected 1560124800.0, got 1638144000
  $.recipes[name="aws-personalized-ranking-v2"].creationDateTime: expected 1704067200.0, got 1701043200
  $.recipes[name="aws-semantic-similarity"].creationDateTime: expected 1715040000.0, got 1733097600
  (plus creationDateTime mismatches on aws-trending-now, aws-user-personalization, aws-user-personalization-v2)
  $.recipes[name="aws-next-best-action"]: whole-element divergence (presence)
  $.recipes[name="aws-user-segmentation"]: whole-element divergence (presence)
  $.recipes[*].lastUpdatedDateTime: expected 1787926370.79, got 1735689600 — capture-time value, excluded as a requirement (see description)

Model citation: smithy_query(query="operation", operation="ListRecipes") -> output recipes: Recipes (@length 0..100); smithy_query(query="shape", shape="RecipeSummary") -> creationDateTime: Date "The date and time (in Unix time) that the recipe was created", lastUpdatedDateTime: Date, domain: Domain "The domain of the recipe (if the recipe is a Domain dataset group use case)". The model does not enumerate the catalog, so catalog membership and per-recipe instants are recorded behavior only.

Emulator source backing the diagnosis: the handler maps a static catalog (`crate::state::pipeline::RECIPES`) through `recipe_summary_of`; each entry carries a `published_seconds_since_epoch` taken from shared release constants (e.g. `PUBLISHED_WITH_USER_SEGMENTATION` = 1_638_144_000, `PUBLISHED_WITH_V2_RECIPES`, `PUBLISHED_AT_GENERAL_AVAILABILITY`) and `lastUpdatedDateTime` from one `recipe_catalog_last_updated()` constant; the catalog includes entries for `arn:aws:personalize:::recipe/aws-next-best-action` and `arn:aws:personalize:::recipe/aws-user-segmentation`.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay fixture `personalize-catalog-list-recipes`, step `task#1`.
2. Or directly: POST the Personalize JSON-RPC target `AmazonPersonalize.ListRecipes` with an empty body `{}` (no `domain`, no `recipeProvider`, no `maxResults`).
3. Compare the returned `recipes` list against the recorded AWS listing: the emulator returns 200 but (a) `creationDateTime` for aws-item-affinity, aws-item-attribute-affinity, aws-similar-items, aws-personalized-ranking-v2, aws-semantic-similarity, aws-trending-now, aws-user-personalization and aws-user-personalization-v2 does not match the instant AWS reports (three of them collapse onto the single value 1638144000), and (b) the listing contains `aws-next-best-action` and `aws-user-segmentation`, which the recorded AWS listing does not contain.
