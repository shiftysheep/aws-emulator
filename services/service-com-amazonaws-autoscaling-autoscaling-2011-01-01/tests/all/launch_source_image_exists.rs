// SPDX-License-Identifier: CC0-1.0

//! WHETHER THE IMAGE a group's launch source names is one a launch could run.
//!
//! RULE under test: Amazon EC2 Auto Scaling resolves the launch-template version a request
//! points a group's launch source at and reads the image its launch parameters name, so a
//! request pointing a group at a version whose `ImageId` names NO image is refused — HTTP 400,
//! `ValidationError`, this service's preamble for a launch source it cannot use followed by the
//! owning service's sentence for an AMI id it resolves no image for — and nothing the refused
//! request asked for takes effect: the create stores no group and the name it asked for stays
//! free, the update leaves the group on the launch source it already had, and the refresh
//! starts nothing.
//!
//! Which references name no image is the question the service that OWNS images answers, and
//! Auto Scaling asks it exactly as that service's own launch does:
//!
//! * a value outside the id FORM that service issues an AMI id in names no image that could
//!   ever exist — the retired 8-digit form is the one such value a launch template can carry,
//!   because that service's own writer refuses every other shape outright;
//! * an id whose image that service holds in ANOTHER Region names no image a launch from this
//!   Region could run, since an AMI is a resource of one Region.
//!
//! An id in the issued form the store holds no image under is SERVED: this emulator keeps no
//! images for other accounts, and a launch of the owning service is served from such a
//! reference, so Auto Scaling does not report absent an image a launch of the group would run.
//! An `ImageId` naming a Systems Manager parameter is served too — it "will resolve to an AMI
//! ID ON LAUNCH" (`RequestLaunchTemplateData$ImageId`), so it names no image to resolve while
//! the group is being configured.
//!
//! The rows span what the rule generalises over: WHICH request carries the reference (the
//! create, the update, the refresh's desired configuration), WHERE the reference is carried
//! (the group's own `LaunchTemplate`, the launch template of a `MixedInstancesPolicy`, the one
//! an override of that policy names), and WHAT the `ImageId` names (a value outside the issued
//! form, an image of another Region, an image this account registered, an image AWS publishes,
//! an id in the issued form no image of this store answers to, and a parameter reference). A
//! second table spans the VERSION SELECTOR a specification states — a number, `$Default`,
//! `$Latest` and no selector at all — over one template whose versions differ in the image
//! they name, so the verdict follows the version the selector resolves to rather than the
//! template.
//!
//! Auto Scaling and Amazon EC2 are mounted on ONE engine and driven over their own wire
//! protocols — awsQuery and ec2Query — so every image and template this suite registers and
//! reads is written where a client writes it, and every long-form AMI id asserted is one
//! Amazon EC2 minted.

use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_ec2_amazonec2::state as ec2;

use crate::support::{
    borrowed, ec2_query, emulator, form_encode, p, query, tag_value, tag_values, xml_unescape,
    REGION, SEEDED_IMAGE_ID,
};

/// The error code AWS answers a request whose launch source it will not take.
const VALIDATION_ERROR: &str = "ValidationError";

/// The FIXED text of the refusal, written out here as the real service words it rather than
/// taken from either implementation: this service's preamble for a launch source it cannot use,
/// then the owning service's sentence for an AMI id it resolves no image for, whose one
/// variable part is the id the resolved version named.
fn absent_image_message(image_id: &str) -> String {
    format!(
        "You must use a valid fully-formed launch template. The image id '[{image_id}]' does not \
         exist"
    )
}

/// The instance type every launch template in this suite names: a group that is not a mixed
/// instances group takes the type its instances launch as from its version.
const INSTANCE_TYPE: &str = "t3.micro";

/// The architecture every image this suite registers is built for, and the one [`INSTANCE_TYPE`]
/// runs — so a row that is served is served on the image's existence rather than on the pair.
const ARCHITECTURE: &str = "x86_64";

/// The prefix an `ImageId` carries when it names a Systems Manager parameter instead of an AMI,
/// written out as `RequestLaunchTemplateData$ImageId` documents it.
const ALIAS_PREFIX: &str = "resolve:ssm:";

/// The public parameter AWS publishes the current Amazon Linux 2023 build's id under, which the
/// parameter row's reference names.
///
/// SOURCE: the `/aws/service/ami-amazon-linux-latest/` hierarchy Systems Manager publishes.
const PUBLISHED_ALIAS: &str =
    "/aws/service/ami-amazon-linux-latest/al2023-ami-kernel-default-x86_64";

/// Another Amazon EC2 Region, for the row whose image is registered there instead of here.
const OTHER_REGION: &str = "us-east-1";

/// The group every update and refresh row drives, created from a template whose image a launch
/// could run.
const GROUP: &str = "image-exists-group";

/// The template that group launches from.
const HELD_TEMPLATE: &str = "image-exists-held-template";

/// The zone the groups here place instances in: the first of the Region's own catalog, read
/// from Amazon EC2 rather than written out.
fn zone() -> String {
    ec2::availability_zones_in_region(REGION)
        .first()
        .map(|zone| zone.zone_name.clone())
        .expect("the Region has Availability Zones")
}

/// POST one ec2Query action signed for `region`, for the row that registers its image in
/// another Region — the shared harness posts to [`REGION`] alone, and an AMI is a resource of
/// the Region the request that created it was signed for.
async fn ec2_query_in(
    router: &MultiServiceRouter,
    region: &str,
    action: &str,
    params: &[(String, String)],
) -> (u16, String) {
    let mut body = format!("Action={action}&Version=2016-11-15");
    for (key, value) in params {
        body.push('&');
        body.push_str(key);
        body.push('=');
        body.push_str(&form_encode(value));
    }
    let request = http::Request::builder()
        .method("POST")
        .uri(format!("https://ec2.{region}.amazonaws.com/"))
        .header("content-type", "application/x-www-form-urlencoded")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20240101/{region}/ec2/aws4_request, \
                 SignedHeaders=host, Signature=abc"
            ),
        )
        .body(bytes::Bytes::from(body))
        .expect("a valid request");
    let response = router.dispatch(request).await;
    (
        response.status().as_u16(),
        String::from_utf8_lossy(response.body()).to_string(),
    )
}

/// Register one AMI of the account in `region`, over Amazon EC2's own wire, and answer the id
/// EC2 minted for it.
async fn register_image_in(
    router: &MultiServiceRouter,
    case: &str,
    region: &str,
    name: &str,
) -> String {
    let (status, body) = ec2_query_in(
        router,
        region,
        "RegisterImage",
        &[
            p("Name", name),
            p("Architecture", ARCHITECTURE),
            p("RootDeviceName", "/dev/xvda"),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: RegisterImage for {name:?} in {region} expected 200, got {status}: {body}"
    );
    let image_id = tag_value(&body, "imageId");
    assert!(
        !image_id.is_empty(),
        "case {case:?}: RegisterImage must report the image's id, got {body}"
    );
    image_id
}

/// Register one AMI in the Region this suite's groups are created in.
async fn register_image(router: &MultiServiceRouter, case: &str, name: &str) -> String {
    register_image_in(router, case, REGION, name).await
}

/// The id of one image AWS ITSELF publishes in this Region, read out of the account's own
/// Amazon EC2 catalog rather than written out here: the published images are the ones a client
/// discovers by their public launch permission.
async fn published_image(router: &MultiServiceRouter, case: &str) -> String {
    let (status, body) = ec2_query(
        router,
        "DescribeImages",
        &[
            p("Filter.1.Name", "is-public"),
            p("Filter.1.Value.1", "true"),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeImages expected 200, got {status}: {body}"
    );
    let published = tag_values(&body, "imageId");
    published
        .first()
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: the Region must publish an image, got {body}"))
}

/// Whether the account's own Amazon EC2 reports an image under `image_id` in [`REGION`].
async fn account_sees_image(router: &MultiServiceRouter, case: &str, image_id: &str) -> bool {
    let (status, body) = ec2_query(router, "DescribeImages", &[p("ImageId.1", image_id)]).await;
    if status == 200 {
        return tag_values(&body, "imageId").iter().any(|id| id == image_id);
    }
    assert_eq!(
        status, 400,
        "case {case:?}: DescribeImages for {image_id:?} answered {status}: {body}"
    );
    false
}

/// Create one launch template over Amazon EC2's own wire, whose version names `image_id`.
async fn create_template(router: &MultiServiceRouter, case: &str, name: &str, image_id: &str) {
    let (status, body) = ec2_query(
        router,
        "CreateLaunchTemplate",
        &[
            p("LaunchTemplateName", name),
            p("LaunchTemplateData.ImageId", image_id),
            p("LaunchTemplateData.InstanceType", INSTANCE_TYPE),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateLaunchTemplate for {name:?} naming {image_id:?} expected 200 — the \
         service that owns launch templates stores a reference without resolving the image — got \
         {status}: {body}"
    );
    assert!(
        !tag_value(&body, "launchTemplateId").is_empty(),
        "case {case:?}: CreateLaunchTemplate must report the template's id, got {body}"
    );
}

/// Add one version to a launch template, naming `image_id`, and answer the version number
/// Amazon EC2 allocated for it.
async fn create_template_version(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    image_id: &str,
) -> String {
    let (status, body) = ec2_query(
        router,
        "CreateLaunchTemplateVersion",
        &[
            p("LaunchTemplateName", name),
            p("LaunchTemplateData.ImageId", image_id),
            p("LaunchTemplateData.InstanceType", INSTANCE_TYPE),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateLaunchTemplateVersion for {name:?} expected 200, got {status}: \
         {body}"
    );
    let version = tag_value(&body, "versionNumber");
    assert!(
        !version.is_empty(),
        "case {case:?}: CreateLaunchTemplateVersion must report the version number, got {body}"
    );
    version
}

/// Make `version` the template's default version, through the service that owns it.
async fn set_default_version(router: &MultiServiceRouter, case: &str, name: &str, version: &str) {
    let (status, body) = ec2_query(
        router,
        "ModifyLaunchTemplate",
        &[
            p("LaunchTemplateName", name),
            p("SetDefaultVersion", version),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: ModifyLaunchTemplate for {name:?} expected 200, got {status}: {body}"
    );
}

/// Create the group the update and refresh rows drive, from a template whose image a launch
/// could run.
async fn create_group(router: &MultiServiceRouter, case: &str) {
    let zone = zone();
    let params = vec![
        p("AutoScalingGroupName", GROUP),
        p("MinSize", "0"),
        p("MaxSize", "1"),
        p("DesiredCapacity", "0"),
        p("AvailabilityZones.member.1", zone.as_str()),
        p("LaunchTemplate.LaunchTemplateName", HELD_TEMPLATE),
    ];
    let (status, body) = query(router, "CreateAutoScalingGroup", &borrowed(&params)).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the group the row drives must be created, got {status}: {body}"
    );
}

/// Whether `DescribeAutoScalingGroups` reports a group under `name`.
async fn group_exists(router: &MultiServiceRouter, name: &str) -> bool {
    let (status, body) = query(
        router,
        "DescribeAutoScalingGroups",
        &[("AutoScalingGroupNames.member.1", name)],
    )
    .await;
    assert_eq!(
        status, 200,
        "DescribeAutoScalingGroups must answer 200, got {status}: {body}"
    );
    !tag_values(&body, "AutoScalingGroupName").is_empty()
}

/// The launch template name the group reports for its launch source.
async fn reported_template(router: &MultiServiceRouter) -> String {
    let (status, body) = query(
        router,
        "DescribeAutoScalingGroups",
        &[("AutoScalingGroupNames.member.1", GROUP)],
    )
    .await;
    assert_eq!(
        status, 200,
        "DescribeAutoScalingGroups must answer 200, got {status}: {body}"
    );
    tag_value(&body, "LaunchTemplateName")
}

/// How many instance refreshes the group holds.
async fn refresh_count(router: &MultiServiceRouter) -> usize {
    let (status, body) = query(
        router,
        "DescribeInstanceRefreshes",
        &[("AutoScalingGroupName", GROUP)],
    )
    .await;
    assert_eq!(
        status, 200,
        "DescribeInstanceRefreshes must answer 200, got {status}: {body}"
    );
    tag_values(&body, "InstanceRefreshId").len()
}

/// Which request the row drives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Request {
    /// `CreateAutoScalingGroup`, under a name nothing holds yet.
    Create,
    /// `UpdateAutoScalingGroup`, on the group created from the held template.
    Update,
    /// `StartInstanceRefresh`, whose `DesiredConfiguration` carries the launch source.
    Refresh,
}

/// Where the row's request carries the launch-template specification.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Carried {
    /// The group's own `LaunchTemplate`.
    Own,
    /// The launch template of a `MixedInstancesPolicy`.
    PolicyTemplate,
    /// The template an OVERRIDE of that policy names.
    PolicyOverride,
}

/// What the row's launch-template version names as its image.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Image {
    /// A value in the retired 8-digit id form, which the owning service issues no AMI id in —
    /// so it names no image that could ever exist.
    OutsideTheIssuedForm,
    /// An AMI this suite registered in ANOTHER Region, which this Region holds no image under.
    OfAnotherRegion,
    /// An AMI this suite registered in this Region.
    Registered,
    /// An AMI AWS itself publishes in this Region.
    Published,
    /// An id in the form the owning service issues that this store holds no image under: the
    /// AMI of an account this emulator keeps no images for, which a launch is served from.
    IssuedFormWithoutARecord,
    /// A Systems Manager parameter reference, which resolves to an AMI on launch.
    Parameter,
}

/// One row of the table.
struct Row {
    case: &'static str,
    request: Request,
    carried: Carried,
    image: Image,
    /// The retired-form id an `OutsideTheIssuedForm` row names, so no two rows share a value.
    ///
    /// SOURCE: the owning service's own reading of an AMI id, which accepts `ami-` and 8
    /// hexadecimal digits as the RETIRED short form while every id it issues carries 17 — so a
    /// launch template may hold such a value and no image of any account answers to it.
    retired_form_id: &'static str,
}

const ROWS: &[Row] = &[
    Row {
        case: "a create on a version naming a retired-form id",
        request: Request::Create,
        carried: Carried::Own,
        image: Image::OutsideTheIssuedForm,
        retired_form_id: "ami-12345678",
    },
    Row {
        case: "a create whose mixed instances policy names such a version",
        request: Request::Create,
        carried: Carried::PolicyTemplate,
        image: Image::OutsideTheIssuedForm,
        retired_form_id: "ami-0000beef",
    },
    Row {
        case: "a create whose policy override names such a version",
        request: Request::Create,
        carried: Carried::PolicyOverride,
        image: Image::OutsideTheIssuedForm,
        retired_form_id: "ami-abcdef01",
    },
    Row {
        case: "a create on a version naming an image of another Region",
        request: Request::Create,
        carried: Carried::Own,
        image: Image::OfAnotherRegion,
        retired_form_id: "ami-12345678",
    },
    Row {
        case: "a create on a version naming an image this account registered",
        request: Request::Create,
        carried: Carried::Own,
        image: Image::Registered,
        retired_form_id: "ami-12345678",
    },
    Row {
        case: "a create on a version naming an image AWS publishes",
        request: Request::Create,
        carried: Carried::Own,
        image: Image::Published,
        retired_form_id: "ami-12345678",
    },
    Row {
        case: "a create on a version naming an issued-form id this store holds no image under",
        request: Request::Create,
        carried: Carried::Own,
        image: Image::IssuedFormWithoutARecord,
        retired_form_id: "ami-12345678",
    },
    Row {
        case: "a create on a version naming a Systems Manager parameter",
        request: Request::Create,
        carried: Carried::Own,
        image: Image::Parameter,
        retired_form_id: "ami-12345678",
    },
    Row {
        case: "an update moving a group onto a version naming a retired-form id",
        request: Request::Update,
        carried: Carried::Own,
        image: Image::OutsideTheIssuedForm,
        retired_form_id: "ami-87654321",
    },
    Row {
        case: "an update whose mixed instances policy names such a version",
        request: Request::Update,
        carried: Carried::PolicyTemplate,
        image: Image::OutsideTheIssuedForm,
        retired_form_id: "ami-deadbeef",
    },
    Row {
        case: "an update moving a group onto a version naming an image of another Region",
        request: Request::Update,
        carried: Carried::Own,
        image: Image::OfAnotherRegion,
        retired_form_id: "ami-87654321",
    },
    Row {
        case: "an update moving a group onto a version naming a registered image",
        request: Request::Update,
        carried: Carried::Own,
        image: Image::Registered,
        retired_form_id: "ami-87654321",
    },
    Row {
        case: "an update moving a group onto a version naming a Systems Manager parameter",
        request: Request::Update,
        carried: Carried::Own,
        image: Image::Parameter,
        retired_form_id: "ami-87654321",
    },
    Row {
        case: "a refresh whose desired configuration names a retired-form id",
        request: Request::Refresh,
        carried: Carried::Own,
        image: Image::OutsideTheIssuedForm,
        retired_form_id: "ami-00000009",
    },
    Row {
        case: "a refresh whose desired configuration names a registered image",
        request: Request::Refresh,
        carried: Carried::Own,
        image: Image::Registered,
        retired_form_id: "ami-00000009",
    },
];

/// The parameter prefix the row's launch-template specification is carried under.
fn prefix(request: Request, carried: Carried) -> String {
    let root = match request {
        Request::Refresh => "DesiredConfiguration.",
        Request::Create | Request::Update => "",
    };
    let tail = match carried {
        Carried::Own => "LaunchTemplate",
        Carried::PolicyTemplate => {
            "MixedInstancesPolicy.LaunchTemplate.LaunchTemplateSpecification"
        }
        Carried::PolicyOverride => {
            "MixedInstancesPolicy.LaunchTemplate.Overrides.member.1.LaunchTemplateSpecification"
        }
    };
    format!("{root}{tail}")
}

/// A request that configures a group against a launch-template version whose `ImageId` names no
/// image is refused with the service's sentence for it and takes no effect; one naming an image
/// a launch could run, or a parameter that resolves to one on launch, is served.
#[tokio::test]
async fn a_launch_source_naming_no_image_is_refused_wherever_it_is_carried() {
    for (at, row) in ROWS.iter().enumerate() {
        let case = row.case;
        // One emulator per row: each row is its own account, so the images of one row never
        // explain another's.
        let (router, _engine) = emulator();
        // The group every update and refresh row drives launches from an image this account
        // registered, so a refusal below is about the version the row names and nothing else.
        let held_image = register_image(&router, case, "image-exists-held-image").await;
        create_template(&router, case, HELD_TEMPLATE, &held_image).await;

        // What the row's version names as its image.
        let image_id = match row.image {
            Image::OutsideTheIssuedForm => row.retired_form_id.to_string(),
            Image::OfAnotherRegion => {
                register_image_in(&router, case, OTHER_REGION, "image-exists-foreign-image").await
            }
            Image::Registered => register_image(&router, case, "image-exists-row-image").await,
            Image::Published => published_image(&router, case).await,
            Image::IssuedFormWithoutARecord => SEEDED_IMAGE_ID.to_string(),
            Image::Parameter => format!("{ALIAS_PREFIX}{PUBLISHED_ALIAS}"),
        };
        let refused = matches!(
            row.image,
            Image::OutsideTheIssuedForm | Image::OfAnotherRegion
        );
        // The precondition each row rests on, asked of the service that owns images: this
        // Region reports an image under the id exactly for the rows whose image is one of its
        // own.
        if row.image != Image::Parameter {
            let seen = account_sees_image(&router, case, &image_id).await;
            assert_eq!(
                seen,
                matches!(row.image, Image::Registered | Image::Published),
                "case {case:?}: Amazon EC2 in this Region reporting {image_id:?} must match what \
                 the row is about, got {seen}"
            );
        }
        let template = format!("image-exists-row-template-{at}");
        create_template(&router, case, &template, &image_id).await;

        let zone = zone();
        let created_name = format!("{GROUP}-created-{at}");
        let mut params = match row.request {
            Request::Create => vec![
                p("AutoScalingGroupName", created_name.as_str()),
                p("MinSize", "0"),
                p("MaxSize", "1"),
                p("DesiredCapacity", "0"),
                p("AvailabilityZones.member.1", zone.as_str()),
            ],
            Request::Update | Request::Refresh => {
                create_group(&router, case).await;
                vec![p("AutoScalingGroupName", GROUP)]
            }
        };
        params.push(p(
            &format!("{}.LaunchTemplateName", prefix(row.request, row.carried)),
            template.as_str(),
        ));
        if row.carried == Carried::PolicyOverride {
            // An override names the instance type it overrides, beside the template it launches
            // that type from, and the policy carries a launch template of its own — one whose
            // image this account registered, so the row rests on the override's template.
            params.push(p(
                "MixedInstancesPolicy.LaunchTemplate.LaunchTemplateSpecification.\
                 LaunchTemplateName",
                HELD_TEMPLATE,
            ));
            params.push(p(
                "MixedInstancesPolicy.LaunchTemplate.Overrides.member.1.InstanceType",
                INSTANCE_TYPE,
            ));
        }
        let action = match row.request {
            Request::Create => "CreateAutoScalingGroup",
            Request::Update => "UpdateAutoScalingGroup",
            Request::Refresh => "StartInstanceRefresh",
        };

        let (status, body) = query(&router, action, &borrowed(&params)).await;
        if refused {
            assert_eq!(
                status, 400,
                "case {case:?}: a launch source naming no image must be refused, got {status}: \
                 {body}"
            );
            assert_eq!(
                tag_value(&body, "Code"),
                VALIDATION_ERROR,
                "case {case:?}: expected {VALIDATION_ERROR}, got {body}"
            );
            let answered = xml_unescape(&tag_value(&body, "Message"));
            let expected = absent_image_message(&image_id);
            assert_eq!(
                answered, expected,
                "case {case:?}: expected {expected:?}, got {answered:?}"
            );
        } else {
            assert_eq!(
                status, 200,
                "case {case:?}: a launch source whose image a launch could run must be served, \
                 got {status}: {body}"
            );
        }

        // What the refused request left behind: nothing. A served one took effect.
        match row.request {
            Request::Create => assert_eq!(
                group_exists(&router, &created_name).await,
                !refused,
                "case {case:?}: a refused create must leave no group and a served one must leave \
                 the group it created"
            ),
            Request::Update => {
                let reported = reported_template(&router).await;
                let expected = if refused { HELD_TEMPLATE } else { &template };
                assert_eq!(
                    &reported, expected,
                    "case {case:?}: expected the group on the template {expected:?}, got \
                     {reported:?}"
                );
            }
            Request::Refresh => {
                let started = refresh_count(&router).await;
                assert_eq!(
                    started,
                    usize::from(!refused),
                    "case {case:?}: a refused refresh must leave no instance refresh and a served \
                     one must leave its own, got {started}"
                );
            }
        }
    }
}

/// Which version selector the row's specification states.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Selector {
    /// The number of the version naming no image.
    AbsentNumber,
    /// The number of the version naming the registered image.
    RegisteredNumber,
    /// `$Default`, with the template's default version set to the one naming no image.
    Default,
    /// `$Latest`, the version naming no image being the newest one.
    Latest,
    /// No `Version` member at all, which "the default value is `$Default`" makes the default
    /// version (`LaunchTemplateSpecification$Version`).
    Absent,
}

/// RULE: the verdict follows the VERSION a specification resolves to, not the template: one
/// template whose versions name different images is refused through the selectors that resolve
/// to the version naming no image and served through the one that resolves to the version
/// naming an image a launch could run — and an update refused that way leaves the group on the
/// launch source it already had.
#[tokio::test]
async fn the_version_a_specification_resolves_to_decides_the_verdict() {
    let rows = [
        (Selector::AbsentNumber, true),
        (Selector::RegisteredNumber, false),
        (Selector::Default, true),
        (Selector::Latest, true),
        (Selector::Absent, true),
    ];
    for (at, (selector, refused)) in rows.iter().enumerate() {
        let case = format!("{selector:?}");
        let case = case.as_str();
        let (router, _engine) = emulator();
        let registered = register_image(&router, case, "image-exists-version-image").await;
        // Version 1 names an image this account registered; version 2, the newest, names a
        // retired-form id no image answers to. The default version is moved onto that newest
        // version, so `$Default`, `$Latest` and a specification stating no version all resolve
        // to it.
        create_template(&router, case, HELD_TEMPLATE, &registered).await;
        let template = "image-exists-version-template";
        create_template(&router, case, template, &registered).await;
        let absent_id = "ami-0badc0de";
        let absent_version = create_template_version(&router, case, template, absent_id).await;
        set_default_version(&router, case, template, &absent_version).await;
        create_group(&router, case).await;

        let version = match selector {
            Selector::AbsentNumber => Some(absent_version.clone()),
            Selector::RegisteredNumber => Some("1".to_string()),
            Selector::Default => Some("$Default".to_string()),
            Selector::Latest => Some("$Latest".to_string()),
            Selector::Absent => None,
        };
        let created_name = format!("{GROUP}-version-{at}");
        let zone = zone();
        let mut params = vec![
            p("AutoScalingGroupName", created_name.as_str()),
            p("MinSize", "0"),
            p("MaxSize", "1"),
            p("DesiredCapacity", "0"),
            p("AvailabilityZones.member.1", zone.as_str()),
            p("LaunchTemplate.LaunchTemplateName", template),
        ];
        let mut update = vec![
            p("AutoScalingGroupName", GROUP),
            p("LaunchTemplate.LaunchTemplateName", template),
        ];
        if let Some(version) = version.as_deref() {
            params.push(p("LaunchTemplate.Version", version));
            update.push(p("LaunchTemplate.Version", version));
        }

        let (status, body) = query(&router, "CreateAutoScalingGroup", &borrowed(&params)).await;
        let (update_status, update_body) =
            query(&router, "UpdateAutoScalingGroup", &borrowed(&update)).await;
        let expected_status = if *refused { 400 } else { 200 };
        for (operation, status, body) in [
            ("CreateAutoScalingGroup", status, &body),
            ("UpdateAutoScalingGroup", update_status, &update_body),
        ] {
            assert_eq!(
                status, expected_status,
                "case {case:?}/{operation}: expected HTTP {expected_status}, got {status}: {body}"
            );
            if *refused {
                assert_eq!(
                    tag_value(body, "Code"),
                    VALIDATION_ERROR,
                    "case {case:?}/{operation}: expected {VALIDATION_ERROR}, got {body}"
                );
                let answered = xml_unescape(&tag_value(body, "Message"));
                let expected = absent_image_message(absent_id);
                assert_eq!(
                    answered, expected,
                    "case {case:?}/{operation}: expected {expected:?}, got {answered:?}"
                );
            }
        }
        assert_eq!(
            group_exists(&router, &created_name).await,
            !*refused,
            "case {case:?}: a refused create must leave no group and a served one must leave the \
             group it created"
        );
        let reported = reported_template(&router).await;
        let expected_template = if *refused { HELD_TEMPLATE } else { template };
        assert_eq!(
            reported, expected_template,
            "case {case:?}: expected the group on the template {expected_template:?}, got \
             {reported:?}"
        );
    }
}
