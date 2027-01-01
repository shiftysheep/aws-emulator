// SPDX-License-Identifier: CC0-1.0

//! The refusal `DescribeStoreImageTasks` answers a request that names BOTH a page size and an
//! explicit AMI selection, driven over the wire the service speaks — `ec2Query`, through the
//! crate's shared [`super::ec2_query`] harness.
//!
//! ONE rule: "you cannot specify this parameter and the `ImageIds` parameter in the same call"
//! (`DescribeStoreImageTasksRequest$MaxResults`,
//! `smithy_query(query="shape",shape="DescribeStoreImageTasksRequest")`) — a request that NAMES
//! the AMIs it wants is not walking the account's store tasks — and this read answers that pair
//! with the sentence that states what the caller is to DO about it, under EC2's generic
//! invalid-request code, naming each parameter by the hyphenated wire parameter name the request
//! carried (`MaxResults` reaches the wire as `MaxResults` and the selection as `ImageId.N`) with
//! the PAGE SIZE first and the id selection second.
//!
//! The rows differ along what the rule generalises over: how many AMIs the request names, whether
//! the account holds a store task for them, and which page size it asks for — each published
//! bound of that page size and one between them — so no row is the specification. The
//! counter-rows hold the rest in place: either member ALONE is served, so what is refused is the
//! PAIR and not either parameter.
//!
//! The sentence is spelled out here as a literal rather than read from the service's own code: a
//! suite that imported the handler's format string would pass by agreeing with itself.

use ec2::state::{ComAmazonawsEc2Amazonec2State as Ec2State, ImageSpec};
use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, elements, emulator, error_code, error_message, indexed};

/// The Region every call here is signed for. A store task carries no Region member, so the
/// Region only selects the ec2Query envelope.
const REGION: &str = "us-west-2";

/// The HTTP status EC2 answers this refusal with.
const REFUSAL_STATUS: u16 = 400;

/// The code EC2 answers a request whose SHAPE it cannot carry out, which is what a pair of
/// members that select mutually exclusively is.
const EXPECTED_CODE: &str = "InvalidRequest";

/// The sentence AWS words this class with, with the two parameters this read names: the page
/// size first, the AMI selection second, each in the hyphenated wire parameter form.
const EXPECTED_MESSAGE: &str = "Invalid parameter combination: You can't include both \
     \"max-results\" and \"image-id\" in the same call. Remove either \"max-results\" or \
     \"image-id\", and try again.";

/// The `(minimum, maximum)` page size this read publishes: the `@range` of
/// `DescribeStoreImageTasksRequestMaxResults`
/// (`smithy_query(query="shape",shape="DescribeStoreImageTasksRequest")` reports `range 1..200`).
const PAGE_SIZE_RANGE: (i32, i32) = (1, 200);

/// The bucket every store task here targets. Which bucket a task stored to has no bearing on
/// the rule.
const BUCKET: &str = "ami-archive";

/// The most AMI ids one request may name: "up to 20 AMI IDs can be included in a request"
/// (`DescribeStoreImageTasksRequest$ImageIds`), so a row of that many is the largest selection
/// this read takes at all.
const MAX_IMAGE_IDS: usize = 20;

/// A `(key, value)` request parameter.
fn p(key: &str, value: impl Into<String>) -> (String, String) {
    (key.to_string(), value.into())
}

/// One `DescribeStoreImageTasks` call.
async fn describe(router: &MultiServiceRouter, params: &[(String, String)]) -> (u16, String) {
    call(router, REGION, "DescribeStoreImageTasks", params).await
}

/// Write `count` AMIs of the calling account into the engine's store, the way a register
/// operation would, and report the ids they were given.
fn seed_images(engine: &engine::InMemoryEngine, count: usize) -> Vec<String> {
    let store = engine.state::<Ec2State>();
    let mut guard = store.lock();
    (0..count)
        .map(|index| {
            guard.insert_image(ImageSpec {
                name: format!("store-image-pair-{index}"),
                ..ImageSpec::default()
            })
        })
        .collect()
}

/// How many store tasks the store holds.
fn stored_count(engine: &engine::InMemoryEngine) -> usize {
    engine.state::<Ec2State>().lock().store_image_tasks.len()
}

/// A well-formed AMI id — the prefix and seventeen hexadecimal digits, the form EC2 mints —
/// that no image and no store task of the account is held under.
fn unheld_image_id(seed: u64) -> String {
    format!("ami-{seed:017x}")
}

/// RULE: a page size beside an explicit AMI selection is refused as the pair it is, with the
/// code and the sentence this read answers that class with — and nothing is stored or dropped.
#[tokio::test]
async fn a_page_size_beside_an_image_selection_is_refused_with_the_sentence_this_read_words_it_with()
{
    let (router, engine) = emulator();

    // Two AMIs the account holds a store task for, so a row can name AMIs whose tasks this read
    // would otherwise have reported.
    let stored: Vec<String> = seed_images(&engine, 2);
    for image_id in &stored {
        let (status, body) = call(
            &router,
            REGION,
            "CreateStoreImageTask",
            &[p("ImageId", image_id.as_str()), p("Bucket", BUCKET)],
        )
        .await;
        assert_eq!(
            status, 200,
            "seeding a store task for {image_id}: expected HTTP 200, got {status} with body \
             {body}"
        );
    }
    let before = stored_count(&engine);
    assert_eq!(before, 2, "expected two seeded store tasks, got {before}");

    let (smallest_page, largest_page) = PAGE_SIZE_RANGE;
    let twenty: Vec<String> = (0..MAX_IMAGE_IDS as u64).map(unheld_image_id).collect();

    // (case, the AMIs the request names, the page size it asks for)
    let rows: Vec<(&str, Vec<String>, i32)> = vec![
        (
            "one AMI the account has a task for, at the smallest published page",
            vec![stored[0].clone()],
            smallest_page,
        ),
        (
            "both AMIs the account has tasks for, at the largest published page",
            stored.clone(),
            largest_page,
        ),
        (
            "an AMI no task was ever started for, which is not what is refused",
            vec![unheld_image_id(0xfff)],
            (smallest_page + largest_page) / 2,
        ),
        (
            "the most AMIs a request may name at all",
            twenty.clone(),
            smallest_page,
        ),
    ];

    for (case, ids, page_size) in rows {
        let named: Vec<&str> = ids.iter().map(String::as_str).collect();
        let mut params = indexed("ImageId", &named);
        params.push(p("MaxResults", page_size.to_string()));
        let (status, body) = describe(&router, &params).await;
        assert_eq!(
            status, REFUSAL_STATUS,
            "case {case:?}: expected HTTP {REFUSAL_STATUS}, got {status} with body {body}"
        );
        let code = error_code(&body);
        assert_eq!(
            code, EXPECTED_CODE,
            "case {case:?}: expected the code {EXPECTED_CODE:?}, got {code:?} in body {body}"
        );
        let message = error_message(&body);
        assert_eq!(
            message, EXPECTED_MESSAGE,
            "case {case:?}: expected the message {EXPECTED_MESSAGE:?}, got {message:?}"
        );
    }

    // Either member ON ITS OWN is served, so what the rows above refuse is the PAIR.
    let named: Vec<&str> = stored.iter().map(String::as_str).collect();
    let (status, body) = describe(&router, &indexed("ImageId", &named)).await;
    assert_eq!(
        status, 200,
        "the AMI selection alone: expected HTTP 200, got {status} with body {body}"
    );
    let mut reported = elements(&body, "amiId");
    reported.sort();
    let mut expected = stored.clone();
    expected.sort();
    assert_eq!(
        reported, expected,
        "the AMI selection alone: expected the tasks of {expected:?}, got {reported:?}"
    );

    for page_size in [smallest_page, largest_page] {
        let (status, body) = describe(&router, &[p("MaxResults", page_size.to_string())]).await;
        assert_eq!(
            status, 200,
            "a page of {page_size} alone: expected HTTP 200, got {status} with body {body}"
        );
    }

    // A refused read neither starts a task nor drops one.
    let after = stored_count(&engine);
    assert_eq!(
        after, before,
        "expected the store to still hold {before} tasks, got {after}"
    );
}
