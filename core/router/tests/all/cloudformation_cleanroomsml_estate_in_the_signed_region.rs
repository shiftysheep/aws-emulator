// SPDX-License-Identifier: CC0-1.0

//! A Clean Rooms ML training dataset deployed by a stack over an Amazon S3 bucket the SAME stack
//! declares reaches its terminal status in the Region its caller addressed — in every Region, not
//! only the default one — on an emulator that VERIFIES request signatures.
//!
//! RULE under test: **a stack's declared resources are provisioned by calls addressed at, and
//! signed for, the endpoint of the Region the stack belongs to, so a bucket a template declares is
//! created in THAT Region and every later call on it is authorized and served there.** A SigV4
//! credential scope is part of the signing key, so it states which endpoint a request was built
//! for: Amazon S3 answers a request whose scope names another Region than the endpoint it reached
//! with HTTP 400 `AuthorizationHeaderMalformed` ("The authorization header is malformed; the
//! region '<signed>' is wrong; expecting '<expected>'"), and a request reaching another Region's
//! endpoint than the bucket's own with a redirect to the bucket's Region. A provisioning call that
//! earns either is a call built for one endpoint and sent to another; the resource fails, the stack
//! rolls back, and the types declared BEHIND the bucket are never reached at all.
//!
//! The reported case deployed a template holding an `AWS::S3::Bucket`, an `AWS::Glue::Database`
//! and an `AWS::CleanRoomsML::TrainingDataset` from a `us-west-2` endpoint and got
//! `ROLLBACK_COMPLETE` with the bucket `CREATE_FAILED` for that refusal — on the positive arm and
//! on the arm probing the EMPTY-location refusal alike, so that arm could no longer attribute its
//! failure to the location it was probing.
//!
//! Request authentication is ON, as the emulator serves traffic: the Region judgement under test
//! is made only for a request whose signature this process can reproduce, so a router with
//! authentication off cannot see it, and every call below is signed with the published key pair
//! the way an SDK signs. Each row proves the judgement is in force before it reads anything from
//! it: a read of the row's own bucket, at the row's endpoint but signed for ANOTHER Region, must
//! earn that refusal word for word.
//!
//! The rows differ along what the rule generalises over — the Region the caller addresses: the
//! default one (the control, which could never show the defect), the Region of the reported case,
//! and two Regions of other geographies. Each row drives the whole estate in its Region: the
//! bucket, the Glue catalog and the Glue table are deployed by a stack there, the records are
//! staged in that bucket at that Region's own endpoint — which a bucket held in any OTHER Region
//! would answer with a redirect, so the write landing is what says where the bucket is — the
//! training dataset is added over them and read back out of Clean Rooms ML's own control plane at
//! that Region's endpoint, and a SECOND stack there declares a dataset over a location nothing was
//! staged under, which must fail on Clean Rooms ML's own refusal with the bucket beside it
//! `CREATE_COMPLETE`.
//!
//! What a bucket's own `GetBucketLocation` reports per Region is pinned by
//! `cloudformation_bucket_stack_deploys_in_every_region`, so it is not read a second time here;
//! what is new here is the Clean Rooms ML estate standing on a stack-declared bucket. Four crates
//! have to agree for the rule to hold (CloudFormation submits the template and makes the calls,
//! Amazon S3 holds the bucket, AWS Glue the catalog and table, and Clean Rooms ML serves the
//! dataset over them), so the suite lives here: a crate-local test can only ever see one side of
//! it.
//!
//! Nothing is waited out: each stack is polled to the status it settles on, against a deadline far
//! longer than the spans this emulator gives those transitions. Every expected value is computed
//! from what the row declares, from the Region each request is signed for and from the account
//! every ARN this emulator mints carries — never read back out of the answer being checked.
//!
//! Assembling services costs stack, so the router is built — and the requests driven — on an
//! explicitly sized thread.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

// The account every ARN this emulator mints carries, owned once by the suite about a completed
// stack's outputs.
use crate::cloudformation_completed_stack_output_values::ACCOUNT;
// The Clean Rooms ML estate — the declared `TrainingData`, AWS's own wording for what that service
// refuses and the readings of a failure reason — owned once by the sibling suite about the body an
// update submits.
use crate::cloudformation_provisions_cleanroomsml_training_datasets::{
    asserted_sentence, no_records_sentence, quoted_and_class, training_data, ACTIVE, ARN_ATTRIBUTE,
    ARN_ATTRIBUTE_MEMBER, ARN_OUTPUT, DATABASE, DATASET, INVALID_REQUEST, RECORDS, REF_OUTPUT,
    ROLE_ARN, STATUS_ATTRIBUTE, STATUS_OUTPUT, TABLE,
};
// The form encoder and the XML readers this test crate writes ONCE.
use crate::query_wire::{elements, form_encode, members_of, opt_element, outputs_of};

/// Keep this at or above the size the other assembling suites use.
const BOOT_STACK_SIZE: usize = 64 * 1024 * 1024;

/// How long a row waits for a stack to reach a terminal status, and how often it looks meanwhile.
/// Generous: what is asserted is which status the stack settles at, never how fast the host runs.
const TERMINAL_WAIT: Duration = Duration::from_secs(120);
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// The statuses the rule is stated about.
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";
const UPDATE_COMPLETE: &str = "UPDATE_COMPLETE";
const ROLLBACK_COMPLETE: &str = "ROLLBACK_COMPLETE";

/// The CloudFormation wire a stack operation is submitted over.
const CLOUDFORMATION: &str = "cloudformation";
const CLOUDFORMATION_VERSION: &str = "2010-05-15";

/// The signing names of the two services a row calls directly beside CloudFormation.
const S3: &str = "s3";
const CLEANROOMSML: &str = "cleanrooms-ml";

/// The code and status Amazon S3 answers a request whose credential scope names another Region
/// than the endpoint it reached with.
const MALFORMED_AUTHORIZATION_HEADER: &str = "AuthorizationHeaderMalformed";
const MALFORMED_AUTHORIZATION_STATUS: u16 = 400;

/// The logical id the bucket is declared under, beside the `DATABASE`, `TABLE` and `DATASET` ids
/// the sibling suite owns.
const BUCKET: &str = "DataBucket";

/// The key the records are staged under, inside the prefix the deployed table names.
const PART_KEY: &str = "part-00000.csv";

/// The prefix a row's table stores its data under, and the one the probing arm's table names and
/// nothing is ever staged under.
const DATA_PREFIX: &str = "data/";
const EMPTY_PREFIX: &str = "unstaged/";

/// The schema every declaration below carries. The column types are `ColumnType`'s own values
/// (`smithy_query(query="shape",shape="ColumnType")`: `USER_ID`, `ITEM_ID`, `TIMESTAMP`,
/// `CATEGORICAL_FEATURE`, `NUMERICAL_FEATURE`).
const SCHEMA: &[(&str, &str)] = &[
    ("user_id", "USER_ID"),
    ("item_id", "ITEM_ID"),
    ("timestamp", "TIMESTAMP"),
];

/// One row: the Region the caller addresses, the Region a control call signs for instead — any
/// Region but the row's own, which is what the refusal is about — and the slug the names of the
/// row's estate are built from.
struct Row {
    case: &'static str,
    region: &'static str,
    signs_for_instead: &'static str,
    slug: &'static str,
}

/// The Regions the rule is read over. `us-east-1` is the emulator's default and the Region every
/// other Clean Rooms ML suite of this target deploys in, so it is the control: a deployment there
/// reaches the same endpoint whether or not the rule holds.
const ROWS: &[Row] = &[
    Row {
        case: "the default Region, where the endpoint and the credential scope agree either way",
        region: "us-east-1",
        signs_for_instead: "us-west-2",
        slug: "default",
    },
    Row {
        case: "the Region of the reported deployment",
        region: "us-west-2",
        signs_for_instead: "us-east-1",
        slug: "west",
    },
    Row {
        case: "a Region of another geography",
        region: "eu-central-1",
        signs_for_instead: "us-east-1",
        slug: "central",
    },
    Row {
        case: "a Region on the other side of the world",
        region: "ap-southeast-2",
        signs_for_instead: "eu-central-1",
        slug: "southeast",
    },
];

/// The estate one row deploys: the names its stacks give the bucket, the catalog, the table and
/// the dataset, all built from the row's own slug so no row addresses another's resources.
struct Estate {
    stack: String,
    bucket: String,
    database: String,
    table: String,
    dataset: String,
}

impl Estate {
    /// The estate the row's POSITIVE arm deploys, and the one its probing arm does — each with its
    /// own stack and its own bucket, since a bucket name names one bucket.
    fn of(row: &Row, arm: &str) -> Self {
        Self {
            stack: format!("cleanroomsml-{}-{arm}", row.slug),
            bucket: format!("cleanroomsml-{}-{arm}-store", row.slug),
            database: format!("cleanroomsml_{}_{arm}_catalog", row.slug),
            table: format!("{arm}_events"),
            dataset: format!("{}-{arm}-training-dataset", row.slug),
        }
    }

    /// Where this estate's table stores its data, which is also the location a refusal names: the
    /// table's own stored value, character for character.
    fn location(&self, prefix: &str) -> String {
        format!("s3://{}/{prefix}", self.bucket)
    }
}

/// One request this suite makes: where it is addressed, what Region its credential scope names,
/// and the bytes it carries.
///
/// Held as one value rather than passed as seven arguments, so the two REGIONS of a call — the one
/// whose endpoint it reaches and the one it signs for — are named at every call site: they are the
/// pair the rule under test is about.
struct Call<'a> {
    signing_name: &'a str,
    /// The Region whose endpoint the request is ADDRESSED at, which its host names.
    endpoint_region: &'a str,
    /// The Region its credential SCOPE names, which is the Region it was signed for.
    scope_region: &'a str,
    method: &'a str,
    path: &'a str,
    content_type: Option<&'a str>,
    body: Vec<u8>,
}

impl<'a> Call<'a> {
    /// A call addressed at `region`'s endpoint and signed for that same Region, which is every
    /// call a correctly built client makes.
    fn at(signing_name: &'a str, region: &'a str, method: &'a str, path: &'a str) -> Self {
        Self {
            signing_name,
            endpoint_region: region,
            scope_region: region,
            method,
            path,
            content_type: None,
            body: Vec::new(),
        }
    }

    /// The same call signed for ANOTHER Region than the endpoint it reaches — the one call shape a
    /// correctly built client never makes, which is what the refusal under test is about.
    fn signed_for(mut self, region: &'a str) -> Self {
        self.scope_region = region;
        self
    }

    /// The same call carrying a body of the stated media type.
    fn carrying(mut self, content_type: &'a str, body: Vec<u8>) -> Self {
        self.content_type = Some(content_type);
        self.body = body;
        self
    }
}

/// The emulator this suite drives: the four services over one engine, and the key pair every call
/// it makes is signed with.
struct Emulator {
    router: MultiServiceRouter,
    /// The access key id this process published once request authentication was turned on. The
    /// secret beside it is used to sign and is written nowhere.
    key_id: String,
    secret: String,
}

impl Emulator {
    /// One signed request, answered as it was answered: the status and the body verbatim.
    async fn send(&self, call: Call<'_>) -> (u16, String) {
        let host = format!("{}.{}.amazonaws.com", call.signing_name, call.endpoint_region);
        let mut builder = http::Request::builder()
            .method(call.method)
            .uri(format!("https://{host}{}", call.path))
            .header("host", &host);
        if let Some(media_type) = call.content_type {
            builder = builder.header("content-type", media_type);
        }
        // The digest the service verifies the body against, as an Amazon S3 client states it.
        let digest = hex::encode(<sha2::Sha256 as sha2::Digest>::digest(&call.body));
        builder = builder.header("x-amz-content-sha256", digest);
        let built = builder
            .body(call.body)
            .expect("the test request is well formed");
        let signed = crate::sigv4_request_signing::signed_request(
            built,
            call.signing_name,
            call.scope_region,
            &self.key_id,
            &self.secret,
        );
        let (parts, payload) = signed.into_parts();
        let request = http::Request::from_parts(parts, Bytes::from(payload));
        let response = Box::pin(self.router.dispatch(request)).await;
        let status = response.status().as_u16();
        (status, String::from_utf8_lossy(response.body()).into_owned())
    }

    /// One CloudFormation action over its awsQuery wire, addressed at and signed for `region`.
    async fn cloudformation(
        &self,
        region: &str,
        action: &str,
        members: &[(&str, &str)],
    ) -> (u16, String) {
        let mut body = format!("Action={action}&Version={CLOUDFORMATION_VERSION}");
        for (key, value) in members {
            body.push('&');
            body.push_str(&form_encode(key));
            body.push('=');
            body.push_str(&form_encode(value));
        }
        self.send(
            Call::at(CLOUDFORMATION, region, "POST", "/").carrying(
                "application/x-www-form-urlencoded",
                body.into_bytes(),
            ),
        )
        .await
    }

    /// Submit one stack operation in `region`, asserting the submission itself was accepted and
    /// that it answers the stack it addressed.
    async fn submitted(&self, case: &str, region: &str, action: &str, members: &[(&str, &str)]) {
        let (status, body) = self.cloudformation(region, action, members).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from {action} in {region}, got {status} with {body}"
        );
        assert!(
            opt_element(&body, "StackId").is_some_and(|id| !id.is_empty()),
            "case {case:?}: expected {action} to answer the stack it addressed, got {body}"
        );
    }

    /// Poll `stack` in `region` until it reports a status that is not `*_IN_PROGRESS`, and answer
    /// that status with the `DescribeStacks` body it was read from.
    ///
    /// The wait is on the CONDITION — the deployment reaching a terminal status — so nothing here
    /// sleeps a fixed span on a service's behalf.
    async fn settled(&self, case: &str, region: &str, stack: &str) -> (String, String) {
        let giving_up_at = Instant::now() + TERMINAL_WAIT;
        loop {
            let (status, body) = self
                .cloudformation(region, "DescribeStacks", &[("StackName", stack)])
                .await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected HTTP 200 from DescribeStacks, got {status} with {body}"
            );
            let reported = opt_element(&body, "StackStatus").unwrap_or_default();
            if (!reported.is_empty() && !reported.ends_with("_IN_PROGRESS"))
                || Instant::now() >= giving_up_at
            {
                return (reported, body);
            }
            tokio::time::sleep(POLL_INTERVAL).await;
        }
    }

    /// Every event `stack` recorded in `region`, as `(LogicalResourceId, ResourceStatus,
    /// ResourceStatusReason)` in document order — the reason empty where the event carries none.
    async fn events(&self, case: &str, region: &str, stack: &str) -> Vec<(String, String, String)> {
        let (status, body) = self
            .cloudformation(region, "DescribeStackEvents", &[("StackName", stack)])
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from DescribeStackEvents, got {status} with {body}"
        );
        members_of(&body)
            .into_iter()
            .filter_map(|member| {
                let logical = elements(member, "LogicalResourceId").into_iter().next()?;
                Some((
                    logical,
                    elements(member, "ResourceStatus")
                        .into_iter()
                        .next()
                        .unwrap_or_default(),
                    elements(member, "ResourceStatusReason")
                        .into_iter()
                        .next()
                        .unwrap_or_default(),
                ))
            })
            .collect()
    }

    /// Every resource failure `stack` recorded in `region`, with the reason it gave — what a row
    /// that did not reach the status it must quotes.
    async fn failures(&self, case: &str, region: &str, stack: &str) -> Vec<String> {
        self.events(case, region, stack)
            .await
            .into_iter()
            .filter(|(_, status, _)| status.contains("FAILED"))
            .map(|(logical, status, reason)| format!("{logical} {status}: {reason}"))
            .collect()
    }
}

/// The estate's own template: the bucket the records live in, the Glue catalog, and the table
/// whose location names them.
fn estate_template(estate: &Estate, prefix: &str, retain_bucket: bool) -> Value {
    let mut bucket = json!({
        "Type": "AWS::S3::Bucket",
        "Properties": { "BucketName": estate.bucket },
    });
    if retain_bucket {
        // The objects a row stages are not removed by the stack that made the bucket, so the
        // bucket outlives it rather than holding its deletion up.
        bucket["DeletionPolicy"] = json!("Retain");
    }
    json!({
        "Description": "the bucket, catalog and table a training dataset is declared over",
        "Resources": {
            BUCKET: bucket,
            DATABASE: {
                "Type": "AWS::Glue::Database",
                "Properties": { "DatabaseInput": { "Name": estate.database } },
            },
            TABLE: {
                "Type": "AWS::Glue::Table",
                "Properties": {
                    "DatabaseName": { "Ref": DATABASE },
                    "TableInput": {
                        "Name": estate.table,
                        "TableType": "EXTERNAL_TABLE",
                        "StorageDescriptor": {
                            "Location": estate.location(prefix),
                            "Columns": SCHEMA
                                .iter()
                                .map(|(name, _)| json!({ "Name": name, "Type": "string" }))
                                .collect::<Vec<Value>>(),
                        },
                    },
                },
            },
        },
    })
}

/// The estate PLUS the training dataset declared over its table, publishing both of the type's
/// return values and the status its owning service reports.
fn with_dataset(estate: &Estate, prefix: &str, retain_bucket: bool) -> String {
    let mut body = estate_template(estate, prefix, retain_bucket);
    body["Resources"][DATASET] = json!({
        "Type": "AWS::CleanRoomsML::TrainingDataset",
        "DependsOn": TABLE,
        "Properties": {
            "Name": estate.dataset,
            "RoleArn": ROLE_ARN,
            "TrainingData": training_data(&estate.table, true, SCHEMA),
        },
    });
    body["Outputs"] = json!({
        REF_OUTPUT: { "Value": { "Ref": DATASET } },
        ARN_OUTPUT: { "Value": { "Fn::GetAtt": [DATASET, ARN_ATTRIBUTE] } },
        STATUS_OUTPUT: { "Value": { "Fn::GetAtt": [DATASET, STATUS_ATTRIBUTE] } },
    });
    body.to_string()
}

/// The ARN prefix a training dataset of this account carries in `region` (`TrainingDatasetArn`:
/// `^arn:aws[-a-z]*:cleanrooms-ml:[-a-z0-9]+:[0-9]{12}:training-dataset/[-a-zA-Z0-9_/.]+$`).
fn arn_prefix(region: &str) -> String {
    format!("arn:aws:cleanrooms-ml:{region}:{ACCOUNT}:training-dataset/")
}

/// The sentence Amazon S3 refuses a request whose credential scope names another Region than the
/// endpoint it reached with: fixed text, with the Region it signed for and the Region that
/// endpoint expects. Spelled out here, so the suite pins AWS's wording and not the
/// implementation's.
fn wrong_region_sentence(signed_for: &str, expected: &str) -> String {
    format!(
        "The authorization header is malformed; the region '{signed_for}' is wrong; expecting \
         '{expected}'"
    )
}

/// RULE: a stack deployed through a Region's endpoint installs its bucket, its Glue catalog and
/// table and the Clean Rooms ML training dataset declared over them in THAT Region, whatever
/// Region it is — and the only thing an arm over an empty location is refused for is the location.
#[test]
fn a_training_dataset_over_a_stack_declared_bucket_deploys_in_every_region() {
    std::thread::Builder::new()
        .name("cleanroomsml-estate-regions".to_string())
        .stack_size(BOOT_STACK_SIZE)
        .spawn(|| {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_time()
                .build()
                .expect("build a current-thread runtime");
            runtime.block_on(drive());
        })
        .expect("spawn the sized thread")
        .join()
        .expect("the suite thread runs to completion");
}

/// The four services this suite exercises, mounted on ONE engine exactly as `core/router/src/lib.rs`
/// mounts them, with request authentication ON — the stack's declared resources are really created
/// in the services that own them, and Clean Rooms ML resolves the Glue table and the objects its
/// location holds through those services' own state.
fn emulator() -> Emulator {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(true);
    router.register_service(
        service_com_amazonaws_cloudformation_cloudformation::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_cleanroomsml_awsstarkcontrolservice::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(service_com_amazonaws_glue_awsglue::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        engine,
    ));
    let published = ::emulator_server::SigV4Authenticator::minted_credentials()
        .expect("turning authentication on publishes this process's keys");
    Emulator {
        router,
        key_id: published.access_key_id.clone(),
        secret: published.secret_access_key.clone(),
    }
}

/// Every row, each against an emulator of its own: a row deploys its estate under names of its
/// own, and a fresh engine is what keeps one Region's buckets and datasets out of another's reads.
async fn drive() {
    for row in ROWS {
        let case = row.case;
        let region = row.region;
        let emulator = emulator();
        let estate = Estate::of(row, "deployed");

        // 1. The estate deploys in the Region its caller addressed: the bucket, the catalog and
        // the table are created there, and no resource of it is refused for the endpoint the
        // deployment's own calls reached.
        emulator
            .submitted(
                case,
                region,
                "CreateStack",
                &[
                    ("StackName", &estate.stack),
                    (
                        "TemplateBody",
                        &estate_template(&estate, DATA_PREFIX, true).to_string(),
                    ),
                ],
            )
            .await;
        let (settled, described) = emulator.settled(case, region, &estate.stack).await;
        assert_eq!(
            settled,
            CREATE_COMPLETE,
            "case {case:?}: expected the estate deployed at {region}'s endpoint to reach \
             {CREATE_COMPLETE}, got {settled:?}; the failures it reported: {:?}; last answer \
             {described}",
            emulator.failures(case, region, &estate.stack).await
        );
        let failed = emulator.failures(case, region, &estate.stack).await;
        assert!(
            failed.is_empty(),
            "case {case:?}: expected no resource of the estate to be refused in {region}, got \
             {failed:?}"
        );

        // 2. The Region judgement really is in force on this emulator, so what the row reads from
        // it below could have failed: the row's own bucket, read at the row's endpoint but signed
        // for ANOTHER Region, earns Amazon S3's refusal of the authorization header, word for
        // word, naming the Region signed for and the Region that endpoint expects.
        let (status, refused) = emulator
            .send(
                Call::at(
                    S3,
                    region,
                    "GET",
                    &format!("/{}?location", estate.bucket),
                )
                .signed_for(row.signs_for_instead),
            )
            .await;
        assert_eq!(
            status, MALFORMED_AUTHORIZATION_STATUS,
            "case {case:?}: expected HTTP {MALFORMED_AUTHORIZATION_STATUS} for a read of \
             {region}'s endpoint signed for {}, got {status} with {refused}",
            row.signs_for_instead
        );
        assert_eq!(
            opt_element(&refused, "Code").as_deref(),
            Some(MALFORMED_AUTHORIZATION_HEADER),
            "case {case:?}: expected {MALFORMED_AUTHORIZATION_HEADER}, got {refused}"
        );
        // Read through the reader that DECODES the entities the serializer escaped: the sentence
        // quotes both Region names, and a quote travels as an entity reference.
        assert_eq!(
            elements(&refused, "Message").into_iter().next(),
            Some(wrong_region_sentence(row.signs_for_instead, region)),
            "case {case:?}: expected the sentence naming both Regions, got {refused}"
        );

        // 3. The records are staged in that bucket at that Region's own endpoint — a bucket held
        // in any other Region answers this write with a redirect to the Region that holds it, so
        // the write landing is what says the stack created the bucket where it was addressed.
        let (status, staged) = emulator
            .send(
                Call::at(
                    S3,
                    region,
                    "PUT",
                    &format!("/{}/{DATA_PREFIX}{PART_KEY}", estate.bucket),
                )
                .carrying("application/octet-stream", RECORDS.to_vec()),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected Amazon S3 at {region}'s endpoint to hold the records of the \
             bucket the stack created there, got {status} with {staged}"
        );

        // 4. The dataset declared over those records deploys in that Region too, and the stack
        // publishes the identity and the status the owning service reports for it.
        emulator
            .submitted(
                case,
                region,
                "UpdateStack",
                &[
                    ("StackName", &estate.stack),
                    ("TemplateBody", &with_dataset(&estate, DATA_PREFIX, true)),
                ],
            )
            .await;
        let (settled, described) = emulator.settled(case, region, &estate.stack).await;
        assert_eq!(
            settled,
            UPDATE_COMPLETE,
            "case {case:?}: expected the dataset added in {region} to reach {UPDATE_COMPLETE}, got \
             {settled:?}; the failures it reported: {:?}; last answer {described}",
            emulator.failures(case, region, &estate.stack).await
        );
        let outputs = outputs_of(&described);
        let published = outputs.get(ARN_OUTPUT).cloned().unwrap_or_default();
        let prefix = arn_prefix(region);
        assert!(
            published.starts_with(&prefix),
            "case {case:?}: expected the dataset's ARN to name the Region it was created in \
             ({prefix:?}), got {outputs:?}"
        );
        assert_eq!(
            outputs.get(REF_OUTPUT).map(String::as_str),
            Some(published.as_str()),
            "case {case:?}: expected Ref to return the training dataset ARN, got {outputs:?}"
        );
        assert_eq!(
            outputs.get(STATUS_OUTPUT).map(String::as_str),
            Some(ACTIVE),
            "case {case:?}: expected Fn::GetAtt {STATUS_ATTRIBUTE} to read the status the owning \
             service reports, got {outputs:?}"
        );

        // ...and the dataset really is in Clean Rooms ML, at that Region's own endpoint. The ARN
        // travels as a single path segment, so its own `:` and `/` address one dataset rather than
        // another path.
        let (status, read) = emulator
            .send(
                Call::at(
                    CLEANROOMSML,
                    region,
                    "GET",
                    &format!("/training-dataset/{}", form_encode(&published)),
                )
                .carrying("application/json", Vec::new()),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected Clean Rooms ML at {region}'s endpoint to hold the dataset the \
             stack reported as created, got {status} with {read}"
        );
        let reported: Value = serde_json::from_str(&read).unwrap_or(Value::Null);
        for (member, expected) in [
            (ARN_ATTRIBUTE_MEMBER, published.clone()),
            ("name", estate.dataset.clone()),
            ("status", ACTIVE.to_string()),
        ] {
            assert_eq!(
                reported.get(member).and_then(Value::as_str),
                Some(expected.as_str()),
                "case {case:?}: expected {member:?} to be {expected:?}, got {reported}"
            );
        }

        // 5. The arm probing the EMPTY-location refusal is refused by Clean Rooms ML and by
        // nothing else: the bucket beside it is created, and the dataset is the only resource that
        // fails.
        let probing = Estate::of(row, "unstaged");
        emulator
            .submitted(
                case,
                region,
                "CreateStack",
                &[
                    ("StackName", &probing.stack),
                    ("TemplateBody", &with_dataset(&probing, EMPTY_PREFIX, false)),
                ],
            )
            .await;
        let (settled, described) = emulator.settled(case, region, &probing.stack).await;
        assert_eq!(
            settled,
            ROLLBACK_COMPLETE,
            "case {case:?}: expected a dataset over a location holding nothing to roll the create \
             in {region} back, got {settled:?}; the failures it reported: {:?}; last answer \
             {described}",
            emulator.failures(case, region, &probing.stack).await
        );
        let recorded = emulator.events(case, region, &probing.stack).await;
        let bucket_events: Vec<&(String, String, String)> = recorded
            .iter()
            .filter(|(logical, _, _)| logical == BUCKET)
            .collect();
        assert!(
            bucket_events
                .iter()
                .any(|(_, status, _)| status == CREATE_COMPLETE),
            "case {case:?}: expected the bucket of the probing stack to be created in {region}, \
             got {bucket_events:?}"
        );
        assert!(
            bucket_events
                .iter()
                .all(|(_, status, _)| !status.contains("FAILED")),
            "case {case:?}: expected the bucket to be refused nothing in {region} \u{2014} only \
             the location the dataset probes may fail \u{2014} got {bucket_events:?}"
        );
        let reason = recorded
            .iter()
            .find(|(logical, status, _)| logical == DATASET && status.contains("FAILED"))
            .map(|(_, _, reason)| reason.clone())
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: expected the dataset to be the resource that failed in \
                     {region}, got {recorded:?}"
                )
            });
        let (quoted, class) = quoted_and_class(case, &reason);
        assert_eq!(
            class, INVALID_REQUEST,
            "case {case:?}: expected the refusal of the request to be reported under \
             {INVALID_REQUEST}, got {reason:?}"
        );
        assert_eq!(
            asserted_sentence(case, &quoted),
            no_records_sentence(&probing.location(EMPTY_PREFIX)),
            "case {case:?}: expected Clean Rooms ML's own refusal of the location the table \
             states, got {reason:?}"
        );
    }
}
