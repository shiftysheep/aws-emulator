// SPDX-License-Identifier: CC0-1.0

//! Which LISTING a Data Catalog continuation token resumes, and the page it serves while
//! resuming it.
//!
//! RULE: a continuation token of this Data Catalog names a position in the set ONE request
//! paged, so it is honoured only against a request that pages that same set — and the set a
//! Data Catalog getter pages is the REGION's own, because a Data Catalog belongs to one
//! Region and the same name names a different database, holding different tables and
//! functions, in another. A token offered to a listing of another Region's catalog therefore
//! names no position and is refused with `InvalidInputException` and the catalog's own
//! sentence, rather than resumed against a name that happens to sort somewhere; and while a
//! listing IS resumed, every response it serves carries at most the `MaxResults` the listing
//! was started with and a `NextToken` exactly while the set holds a record after it.
//!
//! That rule is the CATALOG's, not one operation's: `GetDatabases`, `GetTables` and
//! `GetUserDefinedFunctions` are each `@paginated` with `inputToken`/`outputToken`
//! `NextToken` and `pageSize` `MaxResults`
//! (`smithy_query(query="operation",operation="GetDatabases,GetTables,GetUserDefinedFunctions")`),
//! and each pages a set a Region's catalog holds. The rows below differ along what the rule
//! generalises over: which getter hands the token out — and so which set it names a position
//! in (the catalog's databases, one database's tables, one database's functions) — how many
//! records that set holds, and the page size the listing is started with.
//!
//! Every record of the OTHER Region is created under the same name as the one it mirrors,
//! deliberately: a token honoured outside the Region it was minted for would then resume at a
//! plausible position and silently pass over records instead of failing loudly.
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness, so what is
//! asserted is HTTP behaviour and not a direct call into a handler.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::wire::{
    call, call_in_region, emulator, error_code, error_message, ACCOUNT_ID, REGION,
};

/// The sentence a Data Catalog getter refuses a `NextToken` it did not issue for the listing
/// with (`service_com_amazonaws_glue_awsglue::state::messages::INVALID_TOKEN_VALUE`): entirely
/// fixed text, with nothing of the offered value echoed.
const INVALID_TOKEN_VALUE: &str = "Invalid token value";

/// The Region whose catalog mirrors the one under test, record for record and name for name.
const OTHER_REGION: &str = "us-west-2";

/// The database the TABLE rows page the contents of. Created in BOTH Regions, so the two
/// listings differ only in the Region their requests are signed for.
const TABLE_DATABASE: &str = "cursor_region_warehouse";

/// The database the FUNCTION rows page the contents of — its own, so a row that creates both
/// sets on one catalog creates each database once.
const FUNCTION_DATABASE: &str = "cursor_region_library";

/// The database every account's Data Catalog carries from the moment it exists, which no
/// `CreateDatabase` wrote and which the database listing reports beside the created ones
/// (`service_com_amazonaws_glue_awsglue::state::CATALOG_DEFAULT_DATABASE`).
const CARRIED_DATABASE: &str = "default";

/// The Data Catalog getters this suite pages, one per set a token can name a position in.
#[derive(Clone, Copy, Debug)]
enum Listing {
    /// The databases of one Region's Data Catalog.
    Databases,
    /// The tables of one database.
    Tables,
    /// The user-defined functions of one database.
    Functions,
}

impl Listing {
    /// The operation that serves this listing.
    fn operation(self) -> &'static str {
        match self {
            Self::Databases => "GetDatabases",
            Self::Tables => "GetTables",
            Self::Functions => "GetUserDefinedFunctions",
        }
    }

    /// The output member the page travels in.
    fn member(self) -> &'static str {
        match self {
            Self::Databases => "DatabaseList",
            Self::Tables => "TableList",
            Self::Functions => "UserDefinedFunctions",
        }
    }

    /// The member each element of that page carries its own name in.
    fn name_member(self) -> &'static str {
        match self {
            Self::Functions => "FunctionName",
            Self::Databases | Self::Tables => "Name",
        }
    }

    /// The database whose contents this listing pages, for the getters that page one.
    fn database(self) -> Option<&'static str> {
        match self {
            Self::Databases => None,
            Self::Tables => Some(TABLE_DATABASE),
            Self::Functions => Some(FUNCTION_DATABASE),
        }
    }

    /// The request that starts this listing, before a page size or a token is put on it.
    fn request(self) -> Value {
        let mut request = json!({ "CatalogId": ACCOUNT_ID });
        if let Some(database) = self.database() {
            request["DatabaseName"] = json!(database);
        }
        if let Self::Functions = self {
            // `GetUserDefinedFunctionsRequest$Pattern` is `@required`
            // (`smithy_query(query="operation",operation="GetUserDefinedFunctions")`), and this
            // listing reads it as a regular expression, so the expression matching any run of
            // characters selects every function the database holds.
            request["Pattern"] = json!(".*");
        }
        request
    }

    /// Create `records` as this listing's own records in `region`, through the catalog's own
    /// writes — so every precondition is one a client could have established.
    async fn given(self, router: &MultiServiceRouter, region: &str, records: &[&str]) {
        if let Some(database) = self.database() {
            given_database(router, region, database).await;
        }
        for record in records {
            let (operation, body) = match self {
                Self::Databases => (
                    "CreateDatabase",
                    json!({ "CatalogId": ACCOUNT_ID, "DatabaseInput": { "Name": record } }),
                ),
                Self::Tables => (
                    "CreateTable",
                    json!({
                        "CatalogId": ACCOUNT_ID,
                        "DatabaseName": TABLE_DATABASE,
                        "TableInput": { "Name": record },
                    }),
                ),
                Self::Functions => (
                    "CreateUserDefinedFunction",
                    json!({
                        "CatalogId": ACCOUNT_ID,
                        "DatabaseName": FUNCTION_DATABASE,
                        "FunctionInput": {
                            "FunctionName": record,
                            "ClassName": "com.example.Cursor",
                            "OwnerName": "platform",
                            "OwnerType": "USER",
                        },
                    }),
                ),
            };
            let (status, answered) = call_in_region(router, region, operation, &body).await;
            assert_eq!(
                status, 200,
                "{operation} {record:?} in {region} must answer 200, got {status} with \
                 {answered}"
            );
        }
    }

    /// Every record this listing reports in `region`, in the order it reports them — the whole
    /// set, read in one response, which is what a walk of it has to add up to.
    async fn whole(self, router: &MultiServiceRouter, region: &str) -> Vec<String> {
        self.page(router, region, None, None).await.0
    }

    /// One page: the records it reports and the token it hands back, for a request of
    /// `page_size` continued from `token` where either is given.
    async fn page(
        self,
        router: &MultiServiceRouter,
        region: &str,
        page_size: Option<usize>,
        token: Option<&str>,
    ) -> (Vec<String>, Option<String>) {
        let mut body = self.request();
        if let Some(page_size) = page_size {
            body["MaxResults"] = json!(page_size);
        }
        if let Some(token) = token {
            body["NextToken"] = json!(token);
        }
        let (status, answered) = call_in_region(router, region, self.operation(), &body).await;
        assert_eq!(
            status,
            200,
            "{} in {region} must answer 200, got {status} with {answered}",
            self.operation()
        );
        let names = answered
            .get(self.member())
            .and_then(Value::as_array)
            .unwrap_or_else(|| {
                panic!(
                    "{} must report a {} list, got {answered}",
                    self.operation(),
                    self.member()
                )
            })
            .iter()
            .map(|element| {
                element
                    .get(self.name_member())
                    .and_then(Value::as_str)
                    .unwrap_or_else(|| {
                        panic!(
                            "every element of {} carries a {}, got {element}",
                            self.member(),
                            self.name_member()
                        )
                    })
                    .to_string()
            })
            .collect();
        let next = answered
            .get("NextToken")
            .and_then(Value::as_str)
            .map(str::to_string);
        (names, next)
    }
}

/// Create `name` as a database of `region`'s Data Catalog.
async fn given_database(router: &MultiServiceRouter, region: &str, name: &str) {
    let (status, answered) = call_in_region(
        router,
        region,
        "CreateDatabase",
        &json!({ "CatalogId": ACCOUNT_ID, "DatabaseInput": { "Name": name } }),
    )
    .await;
    assert_eq!(
        status, 200,
        "CreateDatabase {name:?} in {region} must answer 200, got {status} with {answered}"
    );
}

/// One row of the table below.
struct CursorCase {
    /// The getter the row pages, named in every assertion it drives.
    listing: Listing,
    /// The records each Region's catalog holds, created in this order.
    stored: &'static [&'static str],
    /// The page size the listing is started with.
    page_size: usize,
}

/// The rows: each catalog getter, over a set small enough to walk and large enough to leave
/// records after the first page, at a page size that divides it and one that does not.
const CURSORS: &[CursorCase] = &[
    CursorCase {
        listing: Listing::Databases,
        // Created out of name order, so the listing's own order is what the walk asserts.
        stored: &["beta_db", "alpha_db", "charlie_db"],
        page_size: 1,
    },
    CursorCase {
        listing: Listing::Tables,
        stored: &["cloudfront_access_logs", "elb_logs", "vpc_flow_logs"],
        page_size: 2,
    },
    CursorCase {
        listing: Listing::Functions,
        stored: &["alpha_one", "alpha_two", "beta_one"],
        page_size: 1,
    },
];

/// A token minted while listing one Region's Data Catalog names no position in another's: the
/// catalog served there refuses it with the catalog's own sentence, and the records of neither
/// Region are passed over.
#[tokio::test]
async fn a_catalog_cursor_names_no_position_in_another_region() {
    for row in CURSORS {
        let case = format!("{:?} at MaxResults {}", row.listing, row.page_size);
        let router = emulator();
        // The two Regions hold the same records under the same names, so a token honoured
        // across them would resume at a plausible position rather than fail.
        for region in [REGION, OTHER_REGION] {
            row.listing.given(&router, region, row.stored).await;
        }

        let (first, token) = row
            .listing
            .page(&router, REGION, Some(row.page_size), None)
            .await;
        let token = token.unwrap_or_else(|| {
            panic!("case {case}: a page leaving records unreported hands out a token, got {first:?}")
        });

        let (status, answered) = {
            let mut body = row.listing.request();
            body["MaxResults"] = json!(row.page_size);
            body["NextToken"] = json!(token);
            call_in_region(&router, OTHER_REGION, row.listing.operation(), &body).await
        };
        assert_eq!(
            status, 400,
            "case {case}: a token minted in {REGION} must name no position in {OTHER_REGION}, \
             got {status} with {answered}"
        );
        assert!(
            error_code(&answered).ends_with("InvalidInputException"),
            "case {case}: expected InvalidInputException, got {} in {answered}",
            error_code(&answered)
        );
        assert_eq!(
            error_message(&answered),
            INVALID_TOKEN_VALUE,
            "case {case}: expected the catalog's own sentence, got {answered}"
        );

        // The other Region's listing is unharmed: started afresh it reports its own records
        // from the beginning, so the refusal above cost it nothing.
        let (elsewhere, _) = row
            .listing
            .page(&router, OTHER_REGION, Some(row.page_size), None)
            .await;
        let whole_elsewhere = row.listing.whole(&router, OTHER_REGION).await;
        assert_eq!(
            elsewhere,
            whole_elsewhere
                .iter()
                .take(row.page_size)
                .cloned()
                .collect::<Vec<String>>(),
            "case {case}: {OTHER_REGION}'s own listing must start at its own first record, got \
             {elsewhere:?} of {whole_elsewhere:?}"
        );
    }
}

/// While the listing IS resumed — in the Region that minted the token — every response carries
/// at most the page size the listing was started with and a token exactly while a record
/// remains, and the pages concatenate to the whole set exactly once.
#[tokio::test]
async fn a_resumed_catalog_listing_serves_the_page_size_it_was_started_with() {
    for row in CURSORS {
        let case = format!("{:?} at MaxResults {}", row.listing, row.page_size);
        let router = emulator();
        row.listing.given(&router, REGION, row.stored).await;

        let records = row.listing.whole(&router, REGION).await;
        assert!(
            records.len() > row.page_size,
            "case {case}: the set must hold more than one page, got {records:?}"
        );
        // Every record the catalog reports is one this suite created, beside the database every
        // Data Catalog carries.
        for record in &records {
            assert!(
                row.stored.contains(&record.as_str()) || record == CARRIED_DATABASE,
                "case {case}: the listing must report only what the catalog holds, got \
                 {record:?} in {records:?}"
            );
        }

        let mut walked: Vec<String> = Vec::new();
        let mut token: Option<String> = None;
        loop {
            // Every call after the first carries the token and NOTHING else of the paging: the
            // page size it is served is the one the listing was started with.
            let size = token.is_none().then_some(row.page_size);
            let (served, next) = row
                .listing
                .page(&router, REGION, size, token.as_deref())
                .await;
            assert!(
                served.len() <= row.page_size,
                "case {case}: a response must carry at most {} record(s), got {served:?}",
                row.page_size
            );
            walked.extend(served);
            let remaining = records.len().saturating_sub(walked.len());
            assert_eq!(
                next.is_some(),
                remaining > 0,
                "case {case}: a token comes back exactly while a record remains; {remaining} \
                 remain after {walked:?}, got {next:?}"
            );
            match next {
                Some(next) => token = Some(next),
                None => break,
            }
            assert!(
                walked.len() <= records.len(),
                "case {case}: the walk must terminate, listed {walked:?} so far"
            );
        }
        assert_eq!(
            walked, records,
            "case {case}: the pages must concatenate to the whole set exactly once, got \
             {walked:?}"
        );
    }
}

/// A token this store minted for one listing of one Region resumes THAT listing: offered to
/// another getter of the same Region it names no position either, so the Region is one half of
/// the binding and the set is the other.
#[tokio::test]
async fn a_catalog_cursor_names_no_position_in_another_listing_of_its_own_region() {
    let router = emulator();
    for row in CURSORS {
        row.listing.given(&router, REGION, row.stored).await;
    }

    for row in CURSORS {
        let (_, minted) = row.listing.page(&router, REGION, Some(1), None).await;
        let minted = minted.unwrap_or_else(|| {
            panic!(
                "{} over several records must hand back a token",
                row.listing.operation()
            )
        });
        for other in CURSORS {
            if other.listing.operation() == row.listing.operation() {
                continue;
            }
            let case = format!("{:?}'s token offered to {:?}", row.listing, other.listing);
            let mut body = other.listing.request();
            body["MaxResults"] = json!(1);
            body["NextToken"] = json!(minted);
            let (status, answered) = call(&router, other.listing.operation(), &body).await;
            assert_eq!(
                status, 400,
                "case {case}: a token of another listing must be refused, got {status} with \
                 {answered}"
            );
            assert_eq!(
                error_message(&answered),
                INVALID_TOKEN_VALUE,
                "case {case}: expected the catalog's own sentence, got {answered}"
            );
        }
    }
}
