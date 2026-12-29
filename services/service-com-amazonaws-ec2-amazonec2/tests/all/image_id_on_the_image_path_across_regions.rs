// SPDX-License-Identifier: CC0-1.0

//! How an AMI identifier is read on the image path, in the Region the request was signed for.
//!
//! RULE 1, the SCREEN: an operation that RESOLVES one `ImageId` asks the FORM question before
//! the EXISTENCE one. A value this service cannot READ as an AMI id — the printed long form
//! whose obfuscated identifier the AMI mint never allotted included — is refused before any
//! image is looked up, HTTP 400 `InvalidAMIID.Malformed`, "The image ID '<id>' is malformed".
//! A value it CAN read is looked up among the images OF THE REGION THE REQUEST WAS SIGNED FOR
//! — an AMI is a resource of one Region — so an id that Region holds no image under is refused
//! HTTP 400 `InvalidAMIID.NotFound`, "The image id '[<id>]' does not exist", whether no image
//! anywhere carries it or another Region's image does. Only an id this Region resolves is
//! served.
//!
//! RULE 2, the IDENTITY: "The ID of the AMI used to launch the instance" (`Instance$ImageId`)
//! is the id the LAUNCH was given, kept on the instance and reported unchanged by every read of
//! it through the Region the instance runs in. Nothing re-derives it from that Region's own
//! image catalog, so the same id launched in two Regions is reported by both instances and an
//! id this account holds no image for is still the id its instance was launched from.
//!
//! The rows differ along what the two rules generalise over: the REGION the request is signed
//! for, the OPERATION that resolves the id (two operations of the strict image validator, one a
//! create and one a report), and WHICH class the value falls in — unreadable, readable with no
//! image anywhere, held by another Region, held here. The single-Region halves of both rules
//! are pinned in `tests/all/store_image_task_refusal_order.rs`,
//! `tests/all/id_screening_verdicts.rs` and `tests/all/instance_reports_its_launch_image.rs`;
//! this suite is about what the REGION of the request adds to them.
//!
//! Nothing here asserts a value this emulator invented: the unreadable identifier is derived
//! from the AMI mint's own run, the ids that resolve are the ones the store allotted, and every
//! expected message is built from the id the request sent.
//!
//! WHICH reading of "an AMI id" a validator makes is a fact of the OPERATION, recorded per
//! operation, which is why the two rules below hold different values against different halves
//! of rule 1: the operations that RESOLVE one image decode the long form's obfuscated
//! identifier before they look anything up, so a long-form value this service issued to nothing
//! is no AMI id (`ec2::state::image_id_is_readable`, whose reasoning and recorded refusals live
//! with it), while the LAUNCH validator reads the printed issued form alone
//! (`ec2::state::issued_image_id_is_well_formed`) and answers about the IMAGE the id names — so
//! rule 2 can launch from an id of that form the account holds no image for, which is the case
//! the identity rule is really about.

use ec2::state::{
    ComAmazonawsEc2Amazonec2State as Ec2State, IMAGE_IDENTIFIER_SPACING,
    LONG_RESOURCE_ID_DIGITS, STORE_IMAGE_OBJECT_KEY_SUFFIX,
};
use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{
    call, element, elements, error_code, error_message, filters, indexed, launch_type_for_image,
};

/// The Regions every row of this suite is driven through: two Regions of the same partition,
/// so the Region of the REQUEST is what tells the rows apart.
const REGIONS: [&str; 2] = ["us-west-2", "eu-west-1"];

/// The HTTP status every refusal here carries: a fault of the request.
const REFUSAL: u16 = 400;

/// The two halves of the id rule, as EC2 codes them.
const MALFORMED: &str = "InvalidAMIID.Malformed";
const NOT_FOUND: &str = "InvalidAMIID.NotFound";

/// A value in the retired SHORT id form, which carries no identifier to decode, so it is read
/// as an AMI id and looked up in every Region.
const SHORT_FORM: &str = "ami-12345678";

/// A bucket name inside Amazon S3's general purpose naming rules, so no row of the screen is
/// answered for its storage location.
const WELL_FORMED_BUCKET: &str = "my-stored-amis";

/// AMI ids of the form EC2 issues that this account holds no image for, in any Region: a launch
/// takes one, and what its instance reports is what rule 2 is about. The two differ in every
/// digit, so no row can pass by reading the other's instance.
const UNHELD_AMI: &str = "ami-0a1b2c3d4e5f60718";
const OTHER_UNHELD_AMI: &str = "ami-0f0e0d0c0b0a09080";

/// A third such id, launched in BOTH Regions: the id an instance reports is the launch's, not
/// one derived from the Region it runs in.
const SHARED_UNHELD_AMI: &str = "ami-0abcdef9876543210";

/// A `(key, value)` request parameter.
fn p(key: &str, value: impl Into<String>) -> (String, String) {
    (key.to_string(), value.into())
}

/// EC2's sentence for a value the strict image validator cannot read.
fn malformed_message(image_id: &str) -> String {
    format!("The image ID '{image_id}' is malformed")
}

/// EC2's sentence for a readable id the Region holds no image under.
fn not_found_message(image_id: &str) -> String {
    format!("The image id '[{image_id}]' does not exist")
}

/// Store one AMI of the calling account IN `region`, through the store's own writer — what a
/// register or a copy of an image calls — and answer the id it was allotted.
fn seed_image(engine: &engine::InMemoryEngine, region: &str, name: &str) -> String {
    engine
        .state::<Ec2State>()
        .lock()
        .insert_image(ec2::state::ImageSpec {
            name: name.to_string(),
            description: format!("the image-path suite's {name}"),
            region: Some(region.to_string()),
            ..ec2::state::ImageSpec::default()
        })
}

/// A long-form AMI id whose identifier NO mint of this store ever allotted, derived from the
/// mints' own runs and the ceiling they allot under rather than written here: past the top of
/// the block the AMI mint last allotted from AND past the whole space the mints allot out of
/// ([`ec2::state::HIGHEST_ALLOTTED_IDENTIFIER`]), so no later allotment of this suite's own
/// fixtures can climb onto it either.
fn never_allotted_image_id(engine: &engine::InMemoryEngine) -> String {
    let state = engine.state::<Ec2State>();
    let store = state.lock();
    let highest = store
        .images
        .keys()
        .filter_map(|image_id| ec2::state::long_form_identifier(image_id))
        .max()
        .expect("the store must hold at least one image to read the mint's run off");
    let past_the_image_run = highest + u128::from(IMAGE_IDENTIFIER_SPACING);
    let past_every_run = u128::from(ec2::state::HIGHEST_ALLOTTED_IDENTIFIER) + 1;
    format!(
        "ami-{:0width$x}",
        past_the_image_run.max(past_every_run),
        width = LONG_RESOURCE_ID_DIGITS
    )
}

/// What a request naming one `ImageId` is due.
enum Due {
    /// Refused with this code and sentence, both read off the id the request sent.
    Refused {
        code: &'static str,
        message: String,
    },
    /// Served, reporting `value` under the element `element`.
    Served {
        element: &'static str,
        value: String,
    },
}

/// One operation of the strict image validator, and how it names the image it resolves.
struct Screen {
    /// What this screen is, named in every assertion of it.
    case: &'static str,
    /// The `Action` the request carries.
    action: &'static str,
    /// The request members, built around the id under test.
    params: fn(&str) -> Vec<(String, String)>,
    /// The element a served call reports the image through, and the value it must carry.
    served: fn(&str) -> (&'static str, String),
}

/// The screens the rule is asked of: a CREATE that resolves the AMI it is to store, and a
/// REPORT that resolves the AMI it describes — so the rule is the validator's rather than one
/// operation's.
fn screens() -> Vec<Screen> {
    vec![
        Screen {
            case: "CreateStoreImageTask's ImageId",
            action: "CreateStoreImageTask",
            params: |image_id| {
                vec![
                    p("ImageId", image_id),
                    p("Bucket", WELL_FORMED_BUCKET),
                ]
            },
            served: |image_id| {
                (
                    "objectKey",
                    format!("{image_id}{STORE_IMAGE_OBJECT_KEY_SUFFIX}"),
                )
            },
        },
        Screen {
            case: "DescribeImageAttribute's ImageId",
            action: "DescribeImageAttribute",
            params: |image_id| vec![p("ImageId", image_id), p("Attribute", "description")],
            served: |image_id| ("imageId", image_id.to_string()),
        },
    ]
}

/// RULE 1: every screen asks the FORM question before the EXISTENCE one, and asks the existence
/// one of the Region the request was signed for.
#[tokio::test]
async fn the_image_id_screen_asks_form_before_existence_in_every_region() {
    let (router, engine) = super::ec2_query::emulator();
    // One AMI of the account in each Region, so every Region has an id that resolves there and
    // an id another Region holds.
    let held: Vec<(&str, String)> = REGIONS
        .iter()
        .map(|region| {
            (
                *region,
                seed_image(&engine, region, &format!("image-path-screen-{region}")),
            )
        })
        .collect();
    let never_allotted = never_allotted_image_id(&engine);

    for screen in screens() {
        for (region, image_id) in &held {
            let elsewhere = held
                .iter()
                .find(|(other, _)| other != region)
                .map(|(_, id)| id.clone())
                .expect("the suite seeds an image in more than one Region");

            // (what the row probes, the id the request carries, what the request is due)
            let rows: Vec<(&str, String, Due)> = vec![
                (
                    "a long-form identifier the AMI mint never allotted",
                    never_allotted.clone(),
                    Due::Refused {
                        code: MALFORMED,
                        message: malformed_message(&never_allotted),
                    },
                ),
                (
                    "the retired short form, which carries no identifier to decode",
                    SHORT_FORM.to_string(),
                    Due::Refused {
                        code: NOT_FOUND,
                        message: not_found_message(SHORT_FORM),
                    },
                ),
                (
                    "an AMI another Region holds",
                    elsewhere.clone(),
                    Due::Refused {
                        code: NOT_FOUND,
                        message: not_found_message(&elsewhere),
                    },
                ),
                ("the AMI this Region holds", image_id.clone(), {
                    let (element, value) = (screen.served)(image_id);
                    Due::Served { element, value }
                }),
            ];

            for (row, id, due) in rows {
                let case = format!("{} in {region}: {row}", screen.case);
                let params = (screen.params)(&id);
                let (status, body) = call(&router, region, screen.action, &params).await;
                match due {
                    Due::Refused { code, message } => {
                        assert_eq!(
                            (status, error_code(&body).as_str()),
                            (REFUSAL, code),
                            "case {case:?} ({id}): expected {REFUSAL} {code}, got {status} with \
                             body {body}"
                        );
                        assert_eq!(
                            error_message(&body),
                            message,
                            "case {case:?} ({id}): expected the message {message:?}, got body \
                             {body}"
                        );
                    }
                    Due::Served { element: name, value } => {
                        assert_eq!(
                            status, 200,
                            "case {case:?} ({id}): expected HTTP 200, got {status} with body \
                             {body}"
                        );
                        assert_eq!(
                            element(&body, name).as_deref(),
                            Some(value.as_str()),
                            "case {case:?} ({id}): expected <{name}> to carry {value:?}, got \
                             body {body}"
                        );
                    }
                }
            }
        }
    }
}

/// Launch one instance in `region` from `image_id`, and answer `(instanceId, the imageId the
/// launch reported)`.
async fn launch(
    case: &str,
    router: &MultiServiceRouter,
    region: &str,
    image_id: &str,
) -> (String, String) {
    let mut params = vec![
        p("ImageId", image_id),
        p("MinCount", "1"),
        p("MaxCount", "1"),
    ];
    params.extend(launch_type_for_image(router, region, case, image_id).await);
    let (status, body) = call(router, region, "RunInstances", &params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from RunInstances, got {status} with body {body}"
    );
    let instance_id = element(&body, "instanceId")
        .unwrap_or_else(|| panic!("case {case:?}: no <instanceId> in {body}"));
    let reported = element(&body, "imageId")
        .unwrap_or_else(|| panic!("case {case:?}: no <imageId> in {body}"));
    (instance_id, reported)
}

/// The `imageId` every instance a `DescribeInstances` in `region` naming `instance_id` reports.
async fn described_image_ids(
    case: &str,
    router: &MultiServiceRouter,
    region: &str,
    instance_id: &str,
) -> Vec<String> {
    let (status, body) = call(
        router,
        region,
        "DescribeInstances",
        &indexed("InstanceId", &[instance_id]),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from DescribeInstances, got {status} with body {body}"
    );
    elements(&body, "imageId")
}

/// The instances a `DescribeInstances` in `region` narrowed by the `image-id` filter reports.
async fn selected_by_image_id(
    case: &str,
    router: &MultiServiceRouter,
    region: &str,
    image_id: &str,
) -> Vec<String> {
    let (status, body) = call(
        router,
        region,
        "DescribeInstances",
        &filters(&[("image-id", &[image_id])]),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from DescribeInstances, got {status} with body {body}"
    );
    elements(&body, "instanceId")
}

/// RULE 2: the AMI an instance reports is the one its LAUNCH named, read back through the
/// Region the instance runs in — never one derived from that Region's image catalog.
#[tokio::test]
async fn an_instance_reports_the_ami_its_launch_named_in_the_region_it_runs_in() {
    let (router, _engine) = super::ec2_query::emulator();

    // The rows differ along the Region the launch is signed for and the id it names, the last
    // two naming ONE id in both Regions.
    let rows: Vec<(&str, &str)> = vec![
        (REGIONS[0], UNHELD_AMI),
        (REGIONS[1], OTHER_UNHELD_AMI),
        (REGIONS[0], SHARED_UNHELD_AMI),
        (REGIONS[1], SHARED_UNHELD_AMI),
    ];

    // (the Region, the id the launch named, the instance it minted)
    let mut launched: Vec<(&str, &str, String)> = Vec::new();
    for (region, image_id) in &rows {
        let case = format!("a launch in {region} from {image_id}");
        let (instance_id, reported) = launch(&case, &router, region, image_id).await;
        assert_eq!(
            &reported, image_id,
            "case {case:?}: expected the launch to report {image_id:?}, got {reported:?}"
        );
        let read_back = described_image_ids(&case, &router, region, &instance_id).await;
        assert_eq!(
            read_back,
            vec![(*image_id).to_string()],
            "case {case:?}: expected DescribeInstances to report {image_id:?}, got {read_back:?}"
        );
        launched.push((region, image_id, instance_id));
    }

    // The value the launch stored is what the `image-id` filter selects on, in the Region the
    // instance runs in and in no other: each filter reports exactly the instances launched in
    // that Region from that AMI.
    for (region, image_id, _) in &launched {
        let case = format!("the image-id filter in {region} on {image_id}");
        let mut selected = selected_by_image_id(&case, &router, region, image_id).await;
        selected.sort();
        let mut expected: Vec<String> = launched
            .iter()
            .filter(|(other_region, other_image, _)| {
                other_region == region && other_image == image_id
            })
            .map(|(_, _, instance_id)| instance_id.clone())
            .collect();
        expected.sort();
        assert_eq!(
            selected, expected,
            "case {case:?}: expected the instances launched there from that AMI {expected:?}, \
             got {selected:?}"
        );
    }
}
