// SPDX-License-Identifier: CC0-1.0

//! Cover for `ListRecipes`: the listing of the recipes this account holds, each reported
//! at ONE version — the view the request's `RecipeVersion` alias addresses.
//!
//! The rule pinned here: a listing that reports one version per versioned resource
//! addresses that version by the same alias a read of the resource does, so it reports
//! exactly the resources that HOLD a version of the addressed view, each carrying that
//! version's own definition and audit beside the members belonging to the resource as a
//! whole, in name order, one bounded page at a time — and an identifier outside the set
//! the view's parameter publishes is refused rather than answered with a page. For this
//! operation the views are the two aliases, an omitted identifier asks for the
//! latest-published one ("If `RecipeVersion` is omitted, `ListRecipes` returns all of the
//! `LATEST_PUBLISHED` recipe versions. Valid values: `LATEST_WORKING` |
//! `LATEST_PUBLISHED`", model: `ListRecipesRequest$RecipeVersion`), and a recipe no
//! publish has frozen a version of is therefore absent from that default view.
//!
//! The tables span what the rule generalises over: how much publish history a recipe has
//! (none, one version, several), whether its draft has moved on since the last publish,
//! whether it carries tags, the alias the request addressed, the page size asked for
//! (each published bound of `MaxResults` and one past it), and the form of a version
//! identifier the parameter does not publish.
//!
//! Every case drives the real wire path, so what is asserted is the HTTP status, the
//! error code and the JSON body a client sees.

use serde_json::{json, Value};

use crate::databrew_harness::{label, Emulator, Reply, ARN_PREFIX, CALLER_PRINCIPAL};

/// The alias naming the version development continues on, and the one naming the newest
/// version a publish froze (model: `ListRecipesRequest$RecipeVersion`).
const LATEST_WORKING: &str = "LATEST_WORKING";
const LATEST_PUBLISHED: &str = "LATEST_PUBLISHED";

/// `CreateRecipe`: `POST /recipes`.
async fn create_recipe(
    emulator: &Emulator,
    name: &str,
    description: Option<&str>,
    steps: &Value,
    tags: Option<Value>,
) -> Reply {
    let mut body = json!({"Name": name, "Steps": steps.clone()});
    if let Some(description) = description {
        body["Description"] = json!(description);
    }
    if let Some(tags) = tags {
        body["Tags"] = tags;
    }
    emulator.call("POST", "/recipes", Some(body)).await
}

/// `PublishRecipe`: `POST /recipes/{Name}/publishRecipe`, freezing the draft as the next
/// published version.
async fn publish_recipe(emulator: &Emulator, name: &str, description: Option<&str>) -> Reply {
    let body = match description {
        Some(description) => json!({"Description": description}),
        None => json!({}),
    };
    emulator
        .call(
            "POST",
            &format!("/recipes/{}/publishRecipe", label(name)),
            Some(body),
        )
        .await
}

/// `UpdateRecipe`: `PUT /recipes/{Name}`, which moves the working draft on.
async fn update_recipe(
    emulator: &Emulator,
    name: &str,
    description: Option<&str>,
    steps: &Value,
) -> Reply {
    let mut body = json!({"Steps": steps.clone()});
    if let Some(description) = description {
        body["Description"] = json!(description);
    }
    emulator
        .call("PUT", &format!("/recipes/{}", label(name)), Some(body))
        .await
}

/// `DescribeRecipe` of one recipe at the view `alias` addresses, or at the view an
/// omitted identifier asks for when `alias` is `None`.
async fn describe_recipe(emulator: &Emulator, name: &str, alias: Option<&str>) -> Reply {
    let uri = match alias {
        Some(alias) => format!("/recipes/{}?recipeVersion={alias}", label(name)),
        None => format!("/recipes/{}", label(name)),
    };
    emulator.call("GET", &uri, None).await
}

/// `ListRecipes`: `GET /recipes` (model: `smithy_query(query="operation",
/// operation="ListRecipes")`), with the query string a case asks for.
async fn list_recipes(emulator: &Emulator, query: &str) -> Reply {
    let uri = match query {
        "" => "/recipes".to_string(),
        query => format!("/recipes?{query}"),
    };
    emulator.call("GET", &uri, None).await
}

/// The query string addressing the view `alias`, empty when the case names none.
fn view_query(alias: Option<&str>) -> String {
    match alias {
        Some(alias) => format!("recipeVersion={alias}"),
        None => String::new(),
    }
}

/// The `Name` of every recipe a listing reported, in the order it reported them.
fn listed_names(reply: &Reply) -> Vec<String> {
    reply.body["Recipes"]
        .as_array()
        .map(|recipes| {
            recipes
                .iter()
                .map(|recipe| recipe["Name"].as_str().unwrap_or_default().to_string())
                .collect()
        })
        .unwrap_or_default()
}

/// The `(Name, RecipeVersion)` pair of every recipe a listing reported.
fn listed_versions(reply: &Reply) -> Vec<(String, String)> {
    reply.body["Recipes"]
        .as_array()
        .map(|recipes| {
            recipes
                .iter()
                .map(|recipe| {
                    (
                        recipe["Name"].as_str().unwrap_or_default().to_string(),
                        recipe["RecipeVersion"]
                            .as_str()
                            .unwrap_or_default()
                            .to_string(),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The one item of `name` a listing reported, or `None` when it reported none.
fn listed_recipe(reply: &Reply, name: &str) -> Option<Value> {
    reply.body["Recipes"]
        .as_array()?
        .iter()
        .find(|recipe| recipe["Name"].as_str() == Some(name))
        .cloned()
}

/// Every shape a `RecipeStepList` takes in these cases: one step, and several with a
/// condition expression (model: `smithy_query(query="shape", shape="RecipeStep")`).
fn one_step(column: &str) -> Value {
    json!([{ "Action": { "Operation": "UPPER_CASE", "Parameters": { "sourceColumn": column } } }])
}

fn two_steps(column: &str) -> Value {
    json!([
        { "Action": { "Operation": "UPPER_CASE", "Parameters": { "sourceColumn": column } } },
        {
            "Action": { "Operation": "RENAME", "Parameters": { "sourceColumn": column, "targetColumn": "renamed" } },
            "ConditionExpressions": [{ "Condition": "IS_NOT_MISSING", "TargetColumn": column }],
        },
    ])
}

/// One seeded recipe: its name, how much of its history a publish froze, and whether its
/// draft moved on afterwards.
struct Seeded {
    name: &'static str,
    /// How many times the recipe was published, so how many versions it holds frozen.
    publishes: usize,
    /// Whether the draft was updated after the last publish, so that the working view and
    /// the published one carry different definitions.
    draft_moved_on: bool,
    tags: Option<Value>,
}

/// Seed one recipe as the row describes it, asserting each call that builds it was served.
async fn given_recipe(emulator: &Emulator, seeded: &Seeded) {
    let created = create_recipe(
        emulator,
        seeded.name,
        Some("the definition the create carried"),
        &one_step("name"),
        seeded.tags.clone(),
    )
    .await;
    assert_eq!(
        created.status, 200,
        "case {:?}: the recipe must be created, got {} {:?}",
        seeded.name, created.status, created.body
    );
    for publish in 0..seeded.publishes {
        let published = publish_recipe(
            emulator,
            seeded.name,
            Some(&format!("published for the {publish} time")),
        )
        .await;
        assert_eq!(
            published.status, 200,
            "case {:?}: publish {publish} must be served, got {} {:?}",
            seeded.name, published.status, published.body
        );
    }
    if seeded.draft_moved_on {
        let updated = update_recipe(
            emulator,
            seeded.name,
            Some("the definition the draft carries now"),
            &two_steps("name"),
        )
        .await;
        assert_eq!(
            updated.status, 200,
            "case {:?}: the draft update must be served, got {} {:?}",
            seeded.name, updated.status, updated.body
        );
    }
}

/// The rows every case of this suite seeds: a recipe with no publish history, one with a
/// single published version, one published twice, one whose draft moved on after its
/// publish, and one carrying tags.
fn seeded_rows() -> Vec<Seeded> {
    vec![
        Seeded {
            name: "alpha",
            publishes: 0,
            draft_moved_on: false,
            tags: None,
        },
        Seeded {
            name: "bravo recipe",
            publishes: 1,
            draft_moved_on: false,
            tags: None,
        },
        Seeded {
            name: "Charlie.2",
            publishes: 2,
            draft_moved_on: false,
            tags: None,
        },
        Seeded {
            name: "delta-9",
            publishes: 1,
            draft_moved_on: true,
            tags: Some(json!({"team": "data", "env": "test"})),
        },
        Seeded {
            name: "echo",
            publishes: 0,
            draft_moved_on: true,
            tags: Some(json!({"team": "data"})),
        },
    ]
}

/// Seed every row of [`seeded_rows`] in an order that is NOT their name order, so a
/// listing's order is the stored names' rather than the creates'.
async fn given_every_recipe(emulator: &Emulator) -> Vec<Seeded> {
    let rows = seeded_rows();
    for index in [4usize, 1, 3, 0, 2] {
        given_recipe(emulator, &rows[index]).await;
    }
    rows
}

/// Every page of the listing of one view, followed to the end, as the names it reported —
/// asserting on the way that no page is larger than `page_size` asked for.
async fn walk_every_page(
    emulator: &Emulator,
    case: &str,
    alias: Option<&str>,
    page_size: Option<i32>,
) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    let mut token: Option<String> = None;
    // A listing of a bounded store terminates in a bounded number of pages; the bound is
    // generous so a correct emulator never reaches it.
    for _ in 0..100 {
        let mut query: Vec<String> = Vec::new();
        let view = view_query(alias);
        if !view.is_empty() {
            query.push(view);
        }
        if let Some(page_size) = page_size {
            query.push(format!("maxResults={page_size}"));
        }
        if let Some(token) = &token {
            query.push(format!("nextToken={token}"));
        }
        let listed = list_recipes(emulator, &query.join("&")).await;
        assert_eq!(
            listed.status, 200,
            "case {case:?}: expected ListRecipes to answer 200, got {} {:?}",
            listed.status, listed.body
        );
        let page = listed_names(&listed);
        if let Some(page_size) = page_size {
            assert!(
                page.len() <= page_size as usize,
                "case {case:?}: a page must carry at most {page_size} recipes, got {page:?}"
            );
        }
        names.extend(page);
        let next = listed.text("NextToken");
        token = (!next.is_empty()).then_some(next);
        if token.is_none() {
            return names;
        }
    }
    panic!("case {case:?}: the listing must end, it reported {names:?} and asked for more");
}

/// The default view holds exactly the recipes a publish has frozen a version of, and the
/// working view holds every recipe — each item reported at the version its view resolves.
///
/// The rows differ along how much publish history a recipe has and whether its draft moved
/// on since: the published view of a recipe with no frozen version resolves nothing, so
/// the listing leaves that recipe out rather than reporting its draft, while the working
/// view resolves one for every recipe that exists.
#[tokio::test]
async fn the_default_view_holds_only_recipes_a_publish_has_frozen() {
    let emulator = Emulator::new();

    // A store with nothing in it: `Recipes` is required, so the listing reports an empty
    // list rather than omitting the member, and there is nothing to resume after.
    for (case, alias) in [
        ("an account with no recipe, default view", None),
        ("an account with no recipe, published view", Some(LATEST_PUBLISHED)),
        ("an account with no recipe, working view", Some(LATEST_WORKING)),
    ] {
        let empty = list_recipes(&emulator, &view_query(alias)).await;
        assert_eq!(
            empty.status, 200,
            "case {case:?}: expected 200, got {} {:?}",
            empty.status, empty.body
        );
        assert_eq!(
            empty.member("Recipes"),
            json!([]),
            "case {case:?}: expected an empty list, got {:?}",
            empty.body
        );
        assert!(
            empty.is_absent("NextToken"),
            "case {case:?}: expected no NextToken, got {:?}",
            empty.body["NextToken"]
        );
    }

    let rows = given_every_recipe(&emulator).await;

    // The published view: one item per recipe that holds a frozen version, at the NEWEST
    // of them — major X.0 after X publishes.
    let mut published_expected: Vec<(String, String)> = rows
        .iter()
        .filter(|row| row.publishes > 0)
        .map(|row| (row.name.to_string(), format!("{}.0", row.publishes)))
        .collect();
    published_expected.sort();
    // The working view: one item per recipe, each at the draft's own number, which is the
    // first minor revision on top of the latest published major.
    let mut working_expected: Vec<(String, String)> = rows
        .iter()
        .map(|row| (row.name.to_string(), format!("{}.1", row.publishes)))
        .collect();
    working_expected.sort();

    for (case, alias, expected) in [
        ("no RecipeVersion: the default view", None, &published_expected),
        (
            "the published view asked for by name",
            Some(LATEST_PUBLISHED),
            &published_expected,
        ),
        ("the working view", Some(LATEST_WORKING), &working_expected),
    ] {
        let listed = list_recipes(&emulator, &view_query(alias)).await;
        assert_eq!(
            listed.status, 200,
            "case {case:?}: expected 200, got {} {:?}",
            listed.status, listed.body
        );
        assert_eq!(
            &listed_versions(&listed),
            expected,
            "case {case:?}: unexpected listing, got {:?}",
            listed.body["Recipes"]
        );
    }

    // The listing is a READ: the same request served again answers the same page, and the
    // views the store holds are unchanged by having been listed.
    let first = list_recipes(&emulator, "").await;
    let again = list_recipes(&emulator, "").await;
    assert_eq!(
        again.body, first.body,
        "case \"the same listing twice\": a listing must change nothing, got {:?} then {:?}",
        first.body, again.body
    );
}

/// A recipe read out of a listing carries what a read of that recipe at the same view
/// reports, for every shape a recipe can take.
///
/// The rows differ along the publish history, whether the draft moved on since the last
/// publish, and whether the recipe carries tags: a `Recipe` item is one VERSION of a
/// recipe (model: `smithy_query(query="shape", shape="Recipe")`), so a client reading one
/// out of a listing learns what a read of that version would say.
#[tokio::test]
async fn a_listed_recipe_reports_what_a_read_of_the_same_view_reports() {
    let emulator = Emulator::new();
    let rows = given_every_recipe(&emulator).await;

    for row in &rows {
        for alias in [None, Some(LATEST_PUBLISHED), Some(LATEST_WORKING)] {
            let case = format!("{} at {:?}", row.name, alias.unwrap_or("the default view"));
            let listed = list_recipes(&emulator, &view_query(alias)).await;
            let described = describe_recipe(&emulator, row.name, alias).await;
            let item = listed_recipe(&listed, row.name);

            // The view resolves a version only where the recipe holds one, and the two
            // reads agree about that: the recipe the listing leaves out is the recipe a
            // read of the same view answers `ResourceNotFoundException` for.
            let holds_view = alias == Some(LATEST_WORKING) || row.publishes > 0;
            assert_eq!(
                item.is_some(),
                holds_view,
                "case {case:?}: the listing must report this recipe only where the view \
                 resolves a version, got {:?}",
                listed.body["Recipes"]
            );
            assert_eq!(
                described.status == 200,
                holds_view,
                "case {case:?}: a read of the same view must resolve exactly what the \
                 listing reports, got {} {:?}",
                described.status,
                described.body
            );
            let Some(item) = item else {
                assert_eq!(
                    described.error_type.as_deref(),
                    Some("ResourceNotFoundException"),
                    "case {case:?}: expected the read to answer a miss, got {:?}",
                    described.body
                );
                continue;
            };

            // Every member the listed shape shares with the read of one version.
            for member in [
                "Name",
                "RecipeVersion",
                "Description",
                "Steps",
                "ResourceArn",
                "CreatedBy",
                "CreateDate",
                "LastModifiedBy",
                "LastModifiedDate",
                "PublishedBy",
                "PublishedDate",
                "ProjectName",
            ] {
                assert_eq!(
                    item.get(member).cloned().unwrap_or(Value::Null),
                    described.member(member),
                    "case {case:?}: the listed {member} must be the one a read of that \
                     view reports, got {:?} and {:?}",
                    item.get(member),
                    described.member(member)
                );
            }
            assert_eq!(
                item["ResourceArn"].as_str().unwrap_or_default(),
                format!("{ARN_PREFIX}recipe/{}", row.name),
                "case {case:?}: unexpected ResourceArn, got {:?}",
                item["ResourceArn"]
            );
            assert_eq!(
                item["CreatedBy"].as_str().unwrap_or_default(),
                CALLER_PRINCIPAL,
                "case {case:?}: expected CreatedBy to name the calling principal, got {:?}",
                item["CreatedBy"]
            );
            // The tags belong to the recipe as a whole, whichever of its versions is
            // reported; a recipe carrying none leaves the member out of the item.
            assert_eq!(
                item.get("Tags").cloned(),
                row.tags.clone(),
                "case {case:?}: unexpected Tags, got {:?}",
                item.get("Tags")
            );
            // A version no publish froze reports no publish of its own, and one a publish
            // froze reports both members.
            let published_view = alias != Some(LATEST_WORKING) && row.publishes > 0;
            for member in ["PublishedBy", "PublishedDate"] {
                assert_eq!(
                    item.get(member).is_some(),
                    published_view,
                    "case {case:?}: unexpected {member}, got {:?}",
                    item.get(member)
                );
            }
        }
    }

    // The published view is the recipe AS PUBLISHED, so its description is the one the
    // publish carried, while the working view reports the draft definition's own: the two
    // differ for a recipe whose draft moved on after its publish.
    let moved_on = rows
        .iter()
        .find(|row| row.draft_moved_on && row.publishes > 0)
        .expect("a row whose draft moved on after a publish");
    let published = list_recipes(&emulator, &view_query(Some(LATEST_PUBLISHED))).await;
    let working = list_recipes(&emulator, &view_query(Some(LATEST_WORKING))).await;
    let published_item =
        listed_recipe(&published, moved_on.name).expect("the published view holds this recipe");
    let working_item =
        listed_recipe(&working, moved_on.name).expect("the working view holds this recipe");
    assert_ne!(
        published_item["Steps"], working_item["Steps"],
        "case {:?}: the frozen definition must not follow the draft, got {:?} and {:?}",
        moved_on.name, published_item["Steps"], working_item["Steps"]
    );
    assert_ne!(
        published_item["Description"], working_item["Description"],
        "case {:?}: the published view reports the publish's description and the working \
         view the draft's, got {:?} and {:?}",
        moved_on.name, published_item["Description"], working_item["Description"]
    );
}

/// The listing walks every recipe of a view in name order, whatever page size it is asked
/// for, and the token resumes after the page it was handed out with.
///
/// The rows differ along the page size — each published bound of `MaxResults` (range
/// 1..100, model: `smithy_query(query="operation", operation="ListRecipes")`), a size
/// inside it, and no `MaxResults` at all, which the server sizes itself — and along the
/// view, since a page of the default view is filled from the recipes that hold a frozen
/// version rather than thinned by the ones that do not.
#[tokio::test]
async fn a_recipe_listing_walks_every_recipe_of_its_view_in_name_order() {
    let emulator = Emulator::new();
    let rows = given_every_recipe(&emulator).await;

    let mut published_names: Vec<String> = rows
        .iter()
        .filter(|row| row.publishes > 0)
        .map(|row| row.name.to_string())
        .collect();
    published_names.sort();
    let mut every_name: Vec<String> = rows.iter().map(|row| row.name.to_string()).collect();
    every_name.sort();

    for (view_case, alias, expected) in [
        ("the default view", None, &published_names),
        ("the working view", Some(LATEST_WORKING), &every_name),
    ] {
        for (size_case, page_size) in [
            ("the smallest published page", Some(1)),
            ("a page inside the published range", Some(2)),
            ("the largest published page", Some(100)),
            ("no MaxResults: the page the server sizes", None),
        ] {
            let case = format!("{view_case}, {size_case}");
            assert_eq!(
                &walk_every_page(&emulator, &case, alias, page_size).await,
                expected,
                "case {case:?}: the pages together must report every recipe of the view \
                 in name order"
            );
        }
    }

    // A page carries at most what was asked for, and the token resumes AFTER it rather
    // than restarting — in the default view, whose page is filled past the recipes it
    // does not report.
    let first = list_recipes(&emulator, "maxResults=1").await;
    assert_eq!(
        listed_names(&first),
        published_names[..1].to_vec(),
        "case \"the first page of one\": unexpected page, got {:?}",
        first.body["Recipes"]
    );
    let token = first.text("NextToken");
    assert!(
        !token.is_empty(),
        "case \"the first page of one\": expected a NextToken, got {:?}",
        first.body
    );
    let second = list_recipes(&emulator, &format!("maxResults=1&nextToken={token}")).await;
    assert_eq!(
        listed_names(&second),
        published_names[1..2].to_vec(),
        "case \"the page after the token\": unexpected page, got {:?}",
        second.body["Recipes"]
    );

    // The last page of a view names nothing to resume after.
    let whole = list_recipes(&emulator, "maxResults=100").await;
    assert!(
        whole.is_absent("NextToken"),
        "case \"the last page\": expected no NextToken, got {:?}",
        whole.body["NextToken"]
    );
}

/// A `MaxResults` outside the published range is refused, and each published bound is
/// served.
///
/// Source: `MaxResults100` ranges 1..100 (model: `smithy_query(query="operation",
/// operation="ListRecipes")`), so each bound is tried, and one value past it.
#[tokio::test]
async fn a_max_results_outside_the_published_range_is_refused() {
    let emulator = Emulator::new();
    given_recipe(
        &emulator,
        &Seeded {
            name: "only",
            publishes: 1,
            draft_moved_on: false,
            tags: None,
        },
    )
    .await;

    for (case, max_results) in [("the smallest published value", 1), ("the largest", 100)] {
        let listed = list_recipes(&emulator, &format!("maxResults={max_results}")).await;
        assert_eq!(
            listed.status, 200,
            "case {case:?} (maxResults {max_results}): expected 200, got {} {:?}",
            listed.status, listed.body
        );
        assert_eq!(
            listed_names(&listed),
            vec!["only".to_string()],
            "case {case:?}: unexpected listing, got {:?}",
            listed.body["Recipes"]
        );
    }

    for (case, max_results) in [("below the minimum", 0), ("above the maximum", 101)] {
        let refused = list_recipes(&emulator, &format!("maxResults={max_results}")).await;
        assert_eq!(
            refused.status, 400,
            "case {case:?} (maxResults {max_results}): expected 400, got {} {:?}",
            refused.status, refused.body
        );
        assert_eq!(
            refused.error_type.as_deref(),
            Some("ValidationException"),
            "case {case:?}: expected ValidationException, got {:?}",
            refused.error_type
        );
    }
}

/// A `RecipeVersion` outside the set this parameter publishes is refused with the modelled
/// `ValidationException` (HTTP 400), and the refused call leaves the listing as it was.
///
/// Source: "Valid values: `LATEST_WORKING` | `LATEST_PUBLISHED`" (model:
/// `smithy_query(query="doc", shape="ListRecipesRequest", member="RecipeVersion")`), so
/// the rows span the forms an identifier outside that set takes: a numeric version, which
/// names one version of one recipe rather than a view every recipe has, the two aliases in
/// another casing, a truncated one, and text that is no identifier at all.
#[tokio::test]
async fn a_recipe_version_the_parameter_does_not_publish_is_refused() {
    let emulator = Emulator::new();
    let rows = given_every_recipe(&emulator).await;
    let before = list_recipes(&emulator, "").await;

    for (case, requested) in [
        ("a numeric version", "1.0"),
        ("the first numeric version", "0.1"),
        ("a numeric version no recipe holds", "9.9"),
        ("the working alias in another casing", "latest_working"),
        ("a truncated alias", "LATEST"),
        ("text that is no identifier at all", "newest"),
    ] {
        let refused = list_recipes(&emulator, &format!("recipeVersion={requested}")).await;
        assert_eq!(
            refused.status, 400,
            "case {case:?} (recipeVersion {requested:?}): expected 400, got {} {:?}",
            refused.status, refused.body
        );
        assert_eq!(
            refused.error_type.as_deref(),
            Some("ValidationException"),
            "case {case:?}: expected ValidationException, got {:?}",
            refused.error_type
        );
        assert_eq!(
            refused.error_message(),
            format!(
                "RecipeVersion must be {LATEST_WORKING} or {LATEST_PUBLISHED}: \
                 {requested} is not supported by this operation"
            ),
            "case {case:?}: unexpected message, got {:?}",
            refused.body
        );
    }

    // The two the parameter does publish are served, and so is the request that names
    // none.
    for alias in [None, Some(LATEST_PUBLISHED), Some(LATEST_WORKING)] {
        let listed = list_recipes(&emulator, &view_query(alias)).await;
        assert_eq!(
            listed.status, 200,
            "case {alias:?}: a published value must be served, got {} {:?}",
            listed.status, listed.body
        );
    }

    let after = list_recipes(&emulator, "").await;
    assert_eq!(
        after.body, before.body,
        "a refused identifier must leave the listing as it was, got {:?} then {:?}",
        before.body, after.body
    );
    // And it leaves the stored recipes as they were: each one still reads back at the
    // view it held.
    for row in &rows {
        let described = describe_recipe(&emulator, row.name, Some(LATEST_WORKING)).await;
        assert_eq!(
            described.status, 200,
            "case {:?}: the recipe must still read back, got {} {:?}",
            row.name, described.status, described.body
        );
    }
}

/// A `NextToken` this listing never issued is refused with the modelled
/// `ValidationException` (HTTP 400) naming that token, and the token it DID issue resumes
/// after its page.
///
/// The rows span the forms such a token takes: text that is no token at all, a truncated
/// one, one whose bytes are not a name, and one in another format's encoding.
#[tokio::test]
async fn a_next_token_this_listing_never_issued_is_refused() {
    let emulator = Emulator::new();
    given_every_recipe(&emulator).await;

    for (case, token) in [
        ("text that is no token at all", "not-a-token"),
        ("a truncated token", "abc"),
        ("bytes that are not a name", "ff"),
        ("a token in another format's encoding", "bmV4dC1wYWdl"),
    ] {
        let refused = list_recipes(&emulator, &format!("nextToken={token}")).await;
        assert_eq!(
            refused.status, 400,
            "case {case:?} (nextToken {token:?}): expected 400, got {} {:?}",
            refused.status, refused.body
        );
        assert_eq!(
            refused.error_type.as_deref(),
            Some("ValidationException"),
            "case {case:?}: expected ValidationException, got {:?}",
            refused.error_type
        );
        assert_eq!(
            refused.error_message(),
            format!("Invalid next token: {token}"),
            "case {case:?}: unexpected message, got {:?}",
            refused.body
        );
    }

    // The positive control: a token one view issued resumes that view's listing.
    let first = list_recipes(&emulator, "recipeVersion=LATEST_WORKING&maxResults=2").await;
    let token = first.text("NextToken");
    let resumed = list_recipes(
        &emulator,
        &format!("recipeVersion=LATEST_WORKING&nextToken={token}"),
    )
    .await;
    assert_eq!(
        resumed.status, 200,
        "case \"the token this listing issued\": expected 200, got {} {:?}",
        resumed.status, resumed.body
    );
    let served: Vec<String> = listed_names(&first)
        .into_iter()
        .chain(listed_names(&resumed))
        .collect();
    let mut expected: Vec<String> = seeded_rows()
        .iter()
        .map(|row| row.name.to_string())
        .collect();
    expected.sort();
    assert_eq!(
        served, expected,
        "case \"the token this listing issued\": the two pages together must report every \
         recipe once, got {served:?}"
    );
}
