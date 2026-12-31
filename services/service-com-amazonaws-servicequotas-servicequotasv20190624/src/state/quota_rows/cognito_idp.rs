// SPDX-License-Identifier: CC0-1.0

//! Amazon Cognito User Pools' published default-quota catalog.

use super::*;

/// The `AWS/Usage` display name Amazon Cognito User Pools publishes its call counts
/// under, which is the `Service` dimension of every metered `cognito-idp` quota.
const COGNITO_USER_POOL_USAGE_SERVICE: &str = "Cognito User Pool";

/// The plane suffix of a category rate served for ONE USER POOL: none, because the
/// quota's name states the category alone.
const PER_USER_POOL: &str = "";

/// The plane suffix AWS adds to the name of a category rate it serves for the WHOLE
/// ACCOUNT rather than for one user pool.
const PER_ACCOUNT: &str = " per account";

/// One Amazon Cognito User Pools CATEGORY request-rate quota: the combined calls per
/// second served for every API operation of one category, on the plane AWS serves that
/// category's rate on ([`PER_USER_POOL`] or [`PER_ACCOUNT`], which the quota's own name
/// states).
///
/// Cognito User Pools throttles its API by CATEGORY rather than per operation, so the
/// quota's name, window, usage metric and description are all fixed text around the
/// category's own name, and whether AWS lets the rate be provisioned decides both the
/// `Adjustable` flag and which of the two sentences the row carries. One constructor
/// fills the class so two rows of it cannot drift apart.
///
/// SOURCE: AWS's published Service Quotas data for the `cognito-idp` service code (the
/// "Quotas in Amazon Cognito" chapter of the Amazon Cognito Developer Guide, whose
/// category table is what that data publishes), and the recorded default-quota listing of
/// that code for which `QuotaCode` names which category on which plane, for the
/// one-second window and the `AWS/Usage` `CallCount` metric of the category, and for both
/// sentences.
fn cognito_user_pool_category_rate(
    code: &str,
    category: &str,
    name_plane: &str,
    requests_per_second: f64,
    adjustable: bool,
) -> QuotaRow {
    // The two sentences differ in ONE fact: whether the rate can be provisioned within
    // the quota, which is the same fact `Adjustable` reports.
    let description = if adjustable {
        format!(
            "The maximum combined call rate (requests per second) you can request for all API \
             operations in the {category} category. Provision your rate limit within this quota \
             from the Amazon Cognito console or APIs. For the list of included operations, see \
             https://docs.aws.amazon.com/cognito/latest/developerguide/limits.html#category_operations."
        )
    } else {
        format!(
            "The maximum combined call rate (requests per second) for all API operations in the \
             {category} category. All operations within a category share the same quota. For the \
             list of included operations, see \
             https://docs.aws.amazon.com/cognito/latest/developerguide/limits.html#category_operations."
        )
    };
    let row = quota(
        format!("Rate of {category} requests{name_plane}"),
        requests_per_second,
    )
    .code(code)
    .period(1, "SECOND")
    .metric(call_count_metric(COGNITO_USER_POOL_USAGE_SERVICE, category))
    .describe(&description);
    if adjustable {
        row
    } else {
        row.fixed()
    }
}

/// Amazon Cognito User Pools' published default-quota catalog.
///
/// SOURCE: AWS's published Service Quotas data for the `cognito-idp` service code, and
/// the recorded default-quota listing of that code for which `QuotaCode` names which
/// category's rate, on which plane, at how many requests per second and whether that rate
/// can be provisioned ([`cognito_user_pool_category_rate`]), and for the name, default
/// value, adjustability and published sentence of the RESOURCE COUNTS beside those rates.
/// The remaining codes that listing reports name quotas no source available here states,
/// and a code identifies ONE quota, so those rows are left to the default-quota-set gap
/// rather than published under a binding this catalog would be guessing at (see
/// [`crate::state::descriptive_quota_code`]).
pub(in crate::state) fn cognito_idp_quotas() -> Vec<QuotaRow> {
    vec![
        // The USER AUTHENTICATION category, whose rate AWS serves for ONE USER POOL at 120
        // requests per second and lets an account provision within the quota: the plane,
        // value and adjustability the recorded listing reports under this code, so the row
        // carries the provisionable sentence of the class, its one-second window and the
        // category's own call count.
        cognito_user_pool_category_rate(
            "L-026ADBA3",
            "UserAuthentication",
            PER_USER_POOL,
            120.0,
            true,
        ),
        // The app-client management category, whose rate AWS serves for the WHOLE ACCOUNT
        // as a fixed 15 requests per second — the plane the recorded listing reports under
        // this code, at the value and adjustability it reports for the account-plane
        // pool-management rates (`L-B7575496` below).
        cognito_user_pool_category_rate(
            "L-12C4D74A",
            "UserPoolClientUpdate",
            PER_ACCOUNT,
            15.0,
            false,
        ),
        // The IDENTITY PROVIDERS one user pool may hold, under the code the recorded listing
        // binds that plane to, at the limit and with the adjustability it states for it. A
        // count is not a rate, so the row carries neither the one-second window nor a
        // category's call count. That listing states no sentence for the row, so it carries
        // the counted-plane form this service's sourced resource rows are published in
        // (`L-66E6DF30`, `L-7CDAF993`) around this plane's own phrase, and is replaced the
        // moment its own sentence can be sourced.
        quota("Identity providers per user pool", 300.0)
            .code("L-1B44D826")
            .describe(&format!(
                "{}.",
                maximum_number_phrase("identity providers per user pool")
            )),
        // requests per second: the plane, value and adjustability the recorded listing
        // reports under this code, so the row carries the shared-quota sentence of the
        // class.
        cognito_user_pool_category_rate("L-259E3368", "UserList", PER_USER_POOL, 30.0, false),
        // The LIMIT MANAGEMENT category, whose rate the recorded listing reports under
        // this code as one request per second, on the plane the quota's own name states
        // (no account suffix). That listing does not state whether the rate can be
        // provisioned, so the row carries the NOT-provisionable adjustability of the
        // class — the form every category rate this listing states adjustability for
        // except the three provisionable ones carries — and is replaced the moment this
        // code's own adjustability can be sourced.
        cognito_user_pool_category_rate("L-2D4120F0", "LimitManagement", PER_USER_POOL, 1.0, false),
        // The USER-RESOURCE READ category, whose rate the recorded listing reports under this
        // code at 50 requests per second, on the plane the quota's own name states (no
        // account suffix), and which it reports as one of the categories an account may
        // PROVISION a rate limit within — so the row carries the provisionable sentence of the
        // class.
        cognito_user_pool_category_rate(
            "L-55545DC8",
            "UserResourceRead",
            PER_USER_POOL,
            50.0,
            true,
        ),
        cognito_user_pool_category_rate(
            "L-574C86AE",
            "UserResourceUpdate",
            PER_USER_POOL,
            25.0,
            false,
        ),
        cognito_user_pool_category_rate("L-5987B8A0", "UserCreation", PER_USER_POOL, 50.0, true),
        // The pool-management category, whose rate AWS serves for ONE USER POOL as a fixed
        // 15 requests per second: the whole record the recorded listing reports under this
        // code.
        cognito_user_pool_category_rate("L-60A0B411", "UserPoolUpdate", PER_USER_POOL, 15.0, false),
        // The USER-UPDATE category, whose plane and adjustability the recorded listing reports
        // under this code — NOT provisionable, so the row carries the shared-quota sentence of
        // the class. That listing does not state the rate itself, so the row carries the
        // figure this service publishes for the user-UPDATE class — the rate its sourced
        // `UserResourceUpdate` row carries — rather than a number chosen here, and is replaced
        // the moment this code's own figure can be sourced.
        cognito_user_pool_category_rate("L-6621E65D", "UserUpdate", PER_USER_POOL, 25.0, false),
        // The two RESOURCE COUNTS this catalog can cite: how many user pools the account
        // holds, and how many resource servers one of those pools holds. A count is not a
        // rate, so neither carries the one-second window of the category rates nor a
        // category's call count — but each carries the sentence the service publishes for
        // THAT quota, counting the resources of its own plane, cited from the recorded
        // default-quota listing of this service code rather than worded here.
        quota("User pools per account", 1000.0)
            .code("L-66E6DF30")
            .describe(&format!(
                "{}.",
                maximum_number_phrase("user pools that you can create in this account per region")
            )),
        // The USER IMPORT JOBS of one user pool, under the code the recorded listing binds
        // that plane to, at the limit and with the adjustability it states for it. A count is
        // not a rate, so the row carries neither the one-second window nor a category's call
        // count. That listing states no sentence for the row, so it carries the counted-plane
        // form this service's sourced resource rows are published in (`L-66E6DF30`,
        // `L-7CDAF993`) around this plane's own phrase, and is replaced the moment its own
        // sentence can be sourced.
        quota("User import jobs per user pool", 1000.0)
            .code("L-681BB884")
            .describe(&format!(
                "{}.",
                maximum_number_phrase("user import jobs per user pool")
            )),
        // The CLIENT AUTHENTICATION category, whose rate AWS serves for the WHOLE ACCOUNT
        // at 150 requests per second — the plane its own name states and the value the
        // recorded listing reports under this code. That listing reports the rate as NOT
        // provisionable, so the row carries the fixed adjustability and the shared-quota
        // sentence of the class rather than the provisionable one.
        cognito_user_pool_category_rate(
            "L-74D3DD04",
            "ClientAuthentication",
            PER_ACCOUNT,
            150.0,
            false,
        ),
        quota("Resource servers per user pool", 100.0)
            .code("L-7CDAF993")
            .describe(&format!(
                "{}. A resource server is a server for access-protected resources.",
                maximum_number_phrase("resource servers per user pool")
            )),
        cognito_user_pool_category_rate(
            "L-7D6E8ED3",
            "UserAccountRecovery",
            PER_USER_POOL,
            30.0,
            false,
        ),
        // The pool-RESOURCE READ category, whose rate AWS serves for the WHOLE ACCOUNT at 20
        // requests per second: the category, the plane its own name states, the value and the
        // one-second window the recorded listing reports under this code. That listing does
        // not state whether the rate can be provisioned, so the row carries the
        // NOT-provisionable adjustability of the class — the form every account-plane
        // pool-management rate of this service carries (`L-B7575496`, `L-A412573D`,
        // `L-12C4D74A`) — with the shared-quota sentence that goes with it, and is replaced
        // the moment this code's own adjustability can be sourced.
        cognito_user_pool_category_rate(
            "L-A01C9633",
            "UserPoolResourceRead",
            PER_ACCOUNT,
            20.0,
            false,
        ),
        // The app-client READ category, whose rate AWS serves for the WHOLE ACCOUNT as a
        // fixed 15 requests per second: the plane, value, adjustability, one-second window
        // and category call count the recorded listing reports under this code, so the row
        // carries the shared-quota sentence of the class.
        cognito_user_pool_category_rate(
            "L-A412573D",
            "UserPoolClientRead",
            PER_ACCOUNT,
            15.0,
            false,
        ),
        cognito_user_pool_category_rate(
            "L-B7575496",
            "UserPoolResourceUpdate",
            PER_ACCOUNT,
            15.0,
            false,
        ),
        // The USER FEDERATION category, whose rate AWS serves for ONE USER POOL at 25
        // requests per second and lets an account provision within the quota: the plane,
        // value and adjustability the recorded listing reports under this code, so the row
        // carries the provisionable sentence of the class, its one-second window and the
        // category's own call count.
        cognito_user_pool_category_rate("L-BB3E7CCF", "UserFederation", PER_USER_POOL, 25.0, true),
        // The pool-READ category, whose rate the recorded listing reports under this code on
        // the plane the quota's own name states (no account suffix) and as NOT
        // provisionable, so the row carries the shared-quota sentence of the class. That
        // listing does not state the rate itself, so the row carries the figure this service
        // publishes for the pool-management CLASS — the rate its sourced `UserPoolUpdate`,
        // `UserPoolResourceUpdate` and `UserPoolClientRead` rows carry — rather than a number
        // chosen here, and is replaced the moment this code's own figure can be sourced.
        cognito_user_pool_category_rate("L-CFFBE34A", "UserPoolRead", PER_USER_POOL, 15.0, false),
        cognito_user_pool_category_rate("L-D6BD5178", "UserRead", PER_USER_POOL, 120.0, true),
        // The USER TOKEN category, whose rate the recorded listing reports under this code
        // as one an account may PROVISION a rate limit within — so the row carries the
        // provisionable sentence of the class — on the plane the quota's own name states (no
        // account suffix). That listing does not state the rate itself, so the row carries the
        // figure this service publishes for the AUTHENTICATION plane the token category
        // belongs to — the rate its sourced `UserAuthentication` row (`L-026ADBA3`) carries —
        // rather than a number chosen here, and is replaced the moment this code's own figure
        // can be sourced.
        cognito_user_pool_category_rate("L-F21F8BB4", "UserToken", PER_USER_POOL, 120.0, true),
    ]
}
