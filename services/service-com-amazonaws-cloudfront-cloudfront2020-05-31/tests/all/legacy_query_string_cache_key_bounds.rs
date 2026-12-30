// SPDX-License-Identifier: CC0-1.0

//! The BOUNDS on the legacy cache key's query string parameters, end to end over HTTP.
//!
//! RULE under test: `ForwardedValues$QueryStringCacheKeys` is the deprecated list of "the query
//! string parameters that you want CloudFront to use as a basis for caching for a cache behavior"
//! (`smithy_query(query="shape",shape="QueryStringCacheKeys")`, whose list member carries no
//! `@length` and whose wrapper carries no quota), and CloudFront publishes TWO bounds for it, both
//! per cache behaviour: how MANY parameters one behaviour may key on
//! (`state::MAX_QUERY_STRING_CACHE_KEYS`) and how LONG one parameter's name may be
//! (`state::MAX_QUERY_STRING_CACHE_KEY_NAME`). A configuration past either describes a cache key
//! the service does not keep, so every call that writes a whole `DistributionConfig` refuses it —
//! the count under `TooManyQueryStringParameters` (400), the name's length under `InvalidArgument`
//! (400) naming the parameter the list arrived in — and stores nothing, while a configuration ON
//! either bound is stored and reports the list it submitted.
//!
//! Because the rule is about the CONFIGURATION rather than about the call that carries one, every
//! row is driven through all three write paths — `CreateDistribution`,
//! `CreateDistributionWithTags` and `UpdateDistribution` — so no path may admit what another
//! refuses, and a refused create leaves the `CallerReference` it carried free for the next one.
//!
//! The rows differ along what the rule generalises over: WHICH bound is passed (the count, a
//! name's length), by HOW MUCH (inside it, exactly on it, one past it, far past it), WHERE the
//! long name sits in the list (alone, and behind names inside the bound), on WHICH behaviour it is
//! stated (the default one and an ordered one), and in which CHARACTERS the name is written (ASCII
//! and multi-byte, since a published maximum on a name counts characters).
//!
//! The refusal sentences are LITERALS below rather than the crate's own constants, so a reworded
//! refusal fails this suite. The harness — the router, the request helpers and the second create
//! path's own writer ([`crate::lambda_edge_association::create_distribution_with_tags`]) — is the
//! one the per-resource suites use, reused rather than copied.

use service_com_amazonaws_cloudfront_cloudfront2020_05_31::state::{
    MAX_QUERY_STRING_CACHE_KEYS, MAX_QUERY_STRING_CACHE_KEY_NAME,
};

use crate::distribution_lifecycle::{
    create_distribution, emulator, get_distribution, update_distribution, Answer, API_VERSION,
};
use crate::lambda_edge_association::create_distribution_with_tags;

/// The sentence CloudFront refuses a behaviour keying on more query string parameters than the
/// published per-behaviour quota with.
const TOO_MANY_KEYS: &str = "Your request contains more Querystring Parameters in Cache Key \
                             Settings than are allowed per CacheBehavior.";

/// The sentence it refuses a behaviour keying on a parameter NAME longer than the published
/// maximum with: it names the parameter the list arrived in and nothing of the request.
const KEYS_INVALID: &str = "The parameter QueryStringCacheKeys settings are invalid.";

/// What a configuration is answered with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Expect {
    /// The configuration is stored: 201 on a create, 200 on an update.
    Accepted,
    /// The configuration is refused: 400 under this code, carrying this sentence.
    Refused(&'static str, &'static str),
}

/// Which cache behaviour of the document states the row's cache key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Where {
    Default,
    Ordered,
}

/// One row: the query string parameter names one cache behaviour keys on, where that behaviour
/// sits, and the answer the configuration earns.
#[derive(Debug, Clone)]
struct Case {
    case: &'static str,
    keys: Vec<String>,
    placed: Where,
    expect: Expect,
}

/// `count` distinct parameter names, each well inside the published length.
fn names(count: usize) -> Vec<String> {
    (0..count).map(|index| format!("key-{index}")).collect()
}

/// One parameter name of `length` characters written in `character`.
fn name_of(character: char, length: usize) -> String {
    character.to_string().repeat(length)
}

/// The table: both bounds, either side of each, on both behaviour positions.
fn cases() -> Vec<Case> {
    let count_quota = MAX_QUERY_STRING_CACHE_KEYS;
    let name_bound = MAX_QUERY_STRING_CACHE_KEY_NAME;
    vec![
        Case {
            case: "one parameter well inside both bounds",
            keys: names(1),
            placed: Where::Default,
            expect: Expect::Accepted,
        },
        Case {
            case: "parameters exactly on the published count",
            keys: names(count_quota),
            placed: Where::Default,
            expect: Expect::Accepted,
        },
        Case {
            case: "one parameter past the published count",
            keys: names(count_quota + 1),
            placed: Where::Default,
            expect: Expect::Refused("TooManyQueryStringParameters", TOO_MANY_KEYS),
        },
        Case {
            case: "one parameter past the published count, on an ordered behaviour",
            keys: names(count_quota + 1),
            placed: Where::Ordered,
            expect: Expect::Refused("TooManyQueryStringParameters", TOO_MANY_KEYS),
        },
        Case {
            case: "far past the published count",
            keys: names(count_quota * 3),
            placed: Where::Default,
            expect: Expect::Refused("TooManyQueryStringParameters", TOO_MANY_KEYS),
        },
        Case {
            case: "a parameter named one character inside the bound",
            keys: vec![name_of('n', name_bound - 1)],
            placed: Where::Default,
            expect: Expect::Accepted,
        },
        Case {
            case: "a parameter named exactly on the bound",
            keys: vec![name_of('n', name_bound)],
            placed: Where::Default,
            expect: Expect::Accepted,
        },
        Case {
            case: "a parameter named one character past the bound",
            keys: vec![name_of('n', name_bound + 1)],
            placed: Where::Default,
            expect: Expect::Refused("InvalidArgument", KEYS_INVALID),
        },
        Case {
            case: "a parameter named far past the bound",
            keys: vec![name_of('n', name_bound * 4)],
            placed: Where::Default,
            expect: Expect::Refused("InvalidArgument", KEYS_INVALID),
        },
        Case {
            case: "a parameter named past the bound, on an ordered behaviour",
            keys: vec![name_of('n', name_bound + 1)],
            placed: Where::Ordered,
            expect: Expect::Refused("InvalidArgument", KEYS_INVALID),
        },
        Case {
            case: "a parameter named past the bound behind names inside it",
            keys: {
                let mut keys = names(2);
                keys.push(name_of('n', name_bound + 1));
                keys
            },
            placed: Where::Default,
            expect: Expect::Refused("InvalidArgument", KEYS_INVALID),
        },
        Case {
            // A published maximum on a NAME counts characters, so a name written in characters
            // several bytes wide reaches the same bound as an ASCII one.
            case: "a multi-byte parameter name exactly on the bound",
            keys: vec![name_of('é', name_bound)],
            placed: Where::Default,
            expect: Expect::Accepted,
        },
        Case {
            case: "a multi-byte parameter name one character past the bound",
            keys: vec![name_of('é', name_bound + 1)],
            placed: Where::Default,
            expect: Expect::Refused("InvalidArgument", KEYS_INVALID),
        },
    ]
}

/// The legacy cache key a behaviour states: `QueryString` true, no cookies, and the parameter
/// names `keys` — followed by the `MinTTL` the deprecated group travels with.
fn cache_key(keys: &[String]) -> String {
    let items: String = keys
        .iter()
        .map(|name| format!("<Name>{name}</Name>"))
        .collect();
    let list = if keys.is_empty() {
        String::new()
    } else {
        format!(
            "<QueryStringCacheKeys><Quantity>{}</Quantity><Items>{items}</Items>\
             </QueryStringCacheKeys>",
            keys.len()
        )
    };
    format!(
        "<ForwardedValues><QueryString>true</QueryString>\
         <Cookies><Forward>none</Forward></Cookies>{list}</ForwardedValues><MinTTL>0</MinTTL>"
    )
}

/// A `DistributionConfig` under `reference` whose default behaviour and one ordered behaviour each
/// state a legacy cache key — the row's on the behaviour it names, and an empty one on the other.
fn config_xml(reference: &str, row: &Case) -> String {
    let (default_key, ordered_key) = match row.placed {
        Where::Default => (cache_key(&row.keys), cache_key(&[])),
        Where::Ordered => (cache_key(&[]), cache_key(&row.keys)),
    };
    format!(
        "<DistributionConfig xmlns=\"http://cloudfront.amazonaws.com/doc/{API_VERSION}/\">\
         <CallerReference>{reference}</CallerReference>\
         <Origins><Quantity>1</Quantity><Items>\
         <Origin><Id>primary</Id><DomainName>primary.example.com</DomainName>\
         <CustomOriginConfig><HTTPPort>80</HTTPPort><HTTPSPort>443</HTTPSPort>\
         <OriginProtocolPolicy>https-only</OriginProtocolPolicy></CustomOriginConfig>\
         </Origin></Items></Origins>\
         <DefaultCacheBehavior><TargetOriginId>primary</TargetOriginId>\
         <ViewerProtocolPolicy>allow-all</ViewerProtocolPolicy>{default_key}\
         </DefaultCacheBehavior>\
         <CacheBehaviors><Quantity>1</Quantity><Items><CacheBehavior>\
         <PathPattern>/assets/*</PathPattern><TargetOriginId>primary</TargetOriginId>\
         <ViewerProtocolPolicy>allow-all</ViewerProtocolPolicy>{ordered_key}\
         </CacheBehavior></Items></CacheBehaviors>\
         <Comment>{reference}</Comment>\
         <PriceClass>PriceClass_All</PriceClass>\
         <Enabled>false</Enabled>\
         </DistributionConfig>"
    )
}

/// The parameter names a read reports for the behaviour `row` states its cache key on.
fn stored_keys(read: &Answer, row: &Case) -> Vec<String> {
    let behavior = match row.placed {
        Where::Default => read.root().at("DistributionConfig/DefaultCacheBehavior"),
        Where::Ordered => read
            .root()
            .at("DistributionConfig/CacheBehaviors/Items/CacheBehavior"),
    };
    behavior
        .and_then(|behavior| behavior.at("ForwardedValues/QueryStringCacheKeys/Items"))
        .map(|items| {
            items
                .children_named("Name")
                .iter()
                .map(|name| name.text().to_string())
                .collect()
        })
        .unwrap_or_default()
}

/// Assert one refusal: the status, the code and the sentence it carries, and that it reports no
/// distribution at all.
fn assert_refusal(answer: &Answer, case: &str, code: &str, message: &str) {
    assert_eq!(
        answer.status, 400,
        "case {case:?}: expected HTTP 400, got {} with {}",
        answer.status, answer.raw
    );
    assert_eq!(
        answer.error_code(),
        code,
        "case {case:?}: expected the code {code:?}, got {:?}",
        answer.error_code()
    );
    let actual = answer.root().find_text("Message").unwrap_or_default();
    assert_eq!(
        actual, message,
        "case {case:?}: expected the sentence {message:?}, got {actual:?}"
    );
    assert!(
        answer.root().descendant("Distribution").is_none(),
        "case {case:?}: the refusal carries a distribution: {}",
        answer.raw
    );
}

/// RULE, on both create paths: a legacy cache key past either published bound is refused with the
/// error the model binds for that bound and creates nothing, and one on either bound is stored and
/// reports the parameters it submitted.
#[tokio::test]
async fn a_legacy_cache_key_past_a_published_bound_is_refused_on_every_create_path() {
    let router = emulator();

    for (index, row) in cases().into_iter().enumerate() {
        for (path, with_tags) in [
            ("CreateDistribution", false),
            ("CreateDistributionWithTags", true),
        ] {
            let case = format!("{} ({path})", row.case);
            let reference = format!("cache-key-bound-{index}-{path}");
            let body = config_xml(&reference, &row);
            let answer = if with_tags {
                create_distribution_with_tags(&router, &body).await
            } else {
                create_distribution(&router, &body).await
            };

            match row.expect {
                Expect::Accepted => {
                    assert_eq!(
                        answer.status, 201,
                        "case {case:?}: expected HTTP 201, got {} with {}",
                        answer.status, answer.raw
                    );
                    let id = answer
                        .root()
                        .find_text("Id")
                        .unwrap_or_else(|| {
                            panic!("case {case:?}: the stored distribution reports an id")
                        })
                        .to_string();
                    let read = get_distribution(&router, &id).await;
                    let reported = stored_keys(&read, &row);
                    assert_eq!(
                        reported, row.keys,
                        "case {case:?}: expected the stored cache keys {:?}, got {reported:?}",
                        row.keys
                    );
                }
                Expect::Refused(code, message) => {
                    assert_refusal(&answer, &case, code, message);
                    // The refusal stored nothing, so the caller reference it carried is still
                    // free: a create that follows under that very reference is served.
                    let repaired = config_xml(
                        &reference,
                        &Case {
                            keys: names(1),
                            ..row.clone()
                        },
                    );
                    let served = if with_tags {
                        create_distribution_with_tags(&router, &repaired).await
                    } else {
                        create_distribution(&router, &repaired).await
                    };
                    assert_eq!(
                        served.status, 201,
                        "case {case:?}: expected the caller reference to be free, got {} with {}",
                        served.status, served.raw
                    );
                }
            }
        }
    }
}

/// RULE, on the update path: the same bounds hold for the payload that REPLACES a configuration,
/// and a refused update leaves the stored cache key and the version token where they were.
#[tokio::test]
async fn a_legacy_cache_key_past_a_published_bound_is_refused_on_the_update_path() {
    let router = emulator();

    // The one distribution every row below tries to replace the configuration of, keyed on a
    // single parameter.
    let stored_row = Case {
        case: "the distribution the bound rows try to replace",
        keys: names(1),
        placed: Where::Default,
        expect: Expect::Accepted,
    };
    let reference = "cache-key-bound-update";
    let created = create_distribution(&router, &config_xml(reference, &stored_row)).await;
    assert_eq!(
        created.status, 201,
        "expected HTTP 201 from CreateDistribution, got {} with {}",
        created.status, created.raw
    );
    let id = created
        .root()
        .find_text("Id")
        .expect("the stored distribution reports an id")
        .to_string();
    let etag = created.header("etag").to_string();

    for row in cases() {
        let Expect::Refused(code, message) = row.expect else {
            continue;
        };
        let attempted = config_xml(reference, &row);
        let answer = update_distribution(&router, &id, &attempted, Some(&etag)).await;
        assert_refusal(&answer, row.case, code, message);

        // Nothing moved: the stored cache key and the version token it stands at are the ones the
        // create handed out.
        let read = get_distribution(&router, &id).await;
        assert_eq!(
            read.status, 200,
            "case {:?}: expected the stored distribution to survive, got {} with {}",
            row.case, read.status, read.raw
        );
        assert_eq!(
            read.header("etag"),
            etag,
            "case {:?}: expected the stored version token {etag:?}, got {:?}",
            row.case,
            read.header("etag")
        );
    }

    // And the stored cache key is still the one it was created with, read through the resource.
    let read = get_distribution(&router, &id).await;
    let reported = stored_keys(&read, &stored_row);
    assert_eq!(
        reported, stored_row.keys,
        "expected the stored cache keys {:?} after every refused update, got {reported:?}",
        stored_row.keys
    );
}
