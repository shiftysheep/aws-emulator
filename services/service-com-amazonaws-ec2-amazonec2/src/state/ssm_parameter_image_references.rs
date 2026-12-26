// SPDX-License-Identifier: CC0-1.0

//! WHICH SYSTEMS MANAGER PARAMETERS REFERENCE AN IMAGE, asked of the service that OWNS
//! parameters.
//!
//! "Describes your Amazon Web Services resources that are referencing the specified images"
//! (`DescribeImageReferences`) lists `ssm:Parameter` among the resource types it checks, and a
//! parameter references an image by DECLARING that it holds one: "when you create a String
//! parameter and specify `aws:ec2:image`, Amazon Web Services Systems Manager validates the
//! parameter value is in the required format … and that the specified AMI is available in your
//! Amazon Web Services account" (`PutParameter$DataType`). So the parameters that reference an
//! image are the ones of that data type whose value is that image's id — the same declaration
//! an `ImageId` of the `resolve:ssm:` form stands on ([`super::ssm_image_aliases`]).
//!
//! Those parameters are Parameter Store's records and not this store's, so they are ASKED of
//! the service that holds them: a metadata listing narrowed by that data type names the
//! candidates, and a read of their values says which of them hold one of the images in
//! question. Both asks go over the in-process callback every emulated service reaches another
//! through ([`smithy_server_runtime::OperationContext::callback`]), through the ONE
//! construction of that client this workspace has ([`::service_common::ssm_client`]): this
//! crate names no other service's crate, no socket is opened and no caller-supplied value
//! becomes a destination. The ARN each reference is reported under is the one THAT service
//! answers for the parameter, so a resource this service reports for another is one the owning
//! service's own read returns.
//!
//! An emulator assembled WITHOUT a Systems Manager holds no parameters at all, and the
//! transport's own refusal says nothing about any: such a call contributes NO reference, which
//! is what a type whose resources cannot be enumerated contributes anyway.
//!
//! A READ throughout: both asks are reads of Parameter Store and neither writes anything, so a
//! reference report changes nothing a later caller of either service sees.

use super::ssm_image_aliases::{names_no_parameter_store, SSM_IMAGE_DATA_TYPE};

/// The filter key a metadata listing narrows by data type with: "for `DescribeParameters`, all
/// of the listed patterns are valid except `Label`"
/// (`smithy_query(query="shape",shape="ParameterStringFilter",model_path="services/service-com-amazonaws-ssm-amazonssm/smithy-model/com-amazonaws-ssm-amazonssm.json")`,
/// whose `Key` pattern lists `DataType`).
const DATA_TYPE_FILTER_KEY: &str = "DataType";

/// The filter option that holds a value to exactly that key: "for all filters used with
/// `DescribeParameters`, valid options include `Equals` and `BeginsWith`"
/// (`ParameterStringFilter$Option`).
const EQUALS_FILTER_OPTION: &str = "Equals";

/// How many candidate parameters one listing page carries: the largest page that operation
/// serves (`DescribeParametersRequest$MaxResults`, range 1..50).
const LISTING_PAGE: i32 = 50;

/// How many of those pages one report walks.
///
/// EMULATOR BOUND, not a published AWS limit: the work one report costs has to be bounded by
/// something, and a report walks the account's image-typed parameters rather than its whole
/// Parameter Store. [`LISTING_PAGE`] parameters a page over this many pages is far above what
/// an account holds of that data type here, and far below what would cost this process
/// anything noticeable.
const MAX_LISTING_PAGES: usize = 20;

/// How many parameters one value read asks for: "the names or Amazon Resource Names (ARNs) of
/// the parameters that you want to query" (`GetParametersRequest$Names`) carries
/// `@length(min: 1, max: 10)`, so the candidates are read in batches of that bound.
const VALUE_READ_BATCH: usize = 10;

/// One parameter that references one image: the image its value names, and the ARN the service
/// that OWNS the parameter answers for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParameterImageReference {
    /// The id of the image the parameter's value names, which is one of the ids asked about.
    pub image_id: String,
    /// "The Amazon Resource Name (ARN) of the parameter" (`Parameter$ARN`), as that service
    /// reported it.
    pub arn: String,
}

/// Every parameter of `region` that references one of `image_ids`, asked of the service that
/// holds them.
///
/// The candidates are the account's parameters DECLARED to hold an image
/// ([`SSM_IMAGE_DATA_TYPE`]); which of them references one of these images is what their
/// values say. A parameter whose value is no id among them references none of these images and
/// is not reported, and an account with no such parameter contributes nothing — which is also
/// what an endpoint that answers nothing at all contributes.
pub async fn parameter_image_references(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    image_ids: &[&str],
) -> Vec<ParameterImageReference> {
    if image_ids.is_empty() {
        return Vec::new();
    }
    let client = ::service_common::ssm_client::ssm_client(ctx.callback(), region);
    let candidates = image_typed_parameter_names(&client).await;
    let mut references: Vec<ParameterImageReference> = Vec::new();
    for batch in candidates.chunks(VALUE_READ_BATCH) {
        let read = client
            .get_parameters()
            .set_names(Some(batch.to_vec()))
            .send()
            .await;
        let answer = match read {
            Ok(answer) => answer,
            Err(error) => {
                report_unanswered(&error, "what these image-typed parameters hold");
                continue;
            }
        };
        for parameter in answer.parameters() {
            // The declaration is read off the ANSWER as well as asked for in the listing: what
            // makes a parameter a reference to an image is the data type its own record
            // carries.
            if parameter.data_type() != Some(SSM_IMAGE_DATA_TYPE) {
                continue;
            }
            let (Some(value), Some(arn)) = (parameter.value(), parameter.arn()) else {
                continue;
            };
            if !image_ids.contains(&value) {
                continue;
            }
            references.push(ParameterImageReference {
                image_id: value.to_string(),
                arn: arn.to_string(),
            });
        }
    }
    references
}

/// Report an ask the service that owns parameters did not answer: at debug when this emulator
/// holds no Parameter Store at all ([`names_no_parameter_store`]), which is the assembly that
/// has no parameter to report and no defect to look at, and at warning for a refusal Parameter
/// Store itself worded, which is one — either way the report goes on with the references it
/// has, because a report is about the resources that answered.
fn report_unanswered(error: &impl ::aws_sdk_ssm::error::ProvideErrorMetadata, asked: &str) {
    if names_no_parameter_store(error.code()) {
        ::tracing::debug!(
            code = error.code(),
            "no Systems Manager answered {asked}, so no parameter references an image here"
        );
        return;
    }
    ::tracing::warn!(
        code = error.code(),
        message = error.message(),
        "Systems Manager refused to answer {asked}, so its parameters are left out of this \
         image reference report"
    );
}

/// The names of the account's parameters declared to hold an image, read through the metadata
/// listing of the service that holds them, over at most [`MAX_LISTING_PAGES`] pages.
async fn image_typed_parameter_names(client: &::aws_sdk_ssm::Client) -> Vec<String> {
    let Ok(filter) = ::aws_sdk_ssm::types::ParameterStringFilter::builder()
        .key(DATA_TYPE_FILTER_KEY)
        .option(EQUALS_FILTER_OPTION)
        .values(SSM_IMAGE_DATA_TYPE)
        .build()
    else {
        return Vec::new();
    };
    let mut names: Vec<String> = Vec::new();
    let mut next_token: Option<String> = None;
    for page in 0..MAX_LISTING_PAGES {
        let listing = client
            .describe_parameters()
            .parameter_filters(filter.clone())
            .max_results(LISTING_PAGE)
            .set_next_token(next_token.take())
            .send()
            .await;
        let answer = match listing {
            Ok(answer) => answer,
            Err(error) => {
                report_unanswered(&error, "which of its parameters reference an image");
                break;
            }
        };
        names.extend(
            answer
                .parameters()
                .iter()
                .filter_map(|parameter| parameter.name().map(str::to_string)),
        );
        next_token = answer.next_token().map(str::to_string);
        if next_token.is_none() {
            break;
        }
        // The walk stopped at its own bound with parameters still to come, so the report it
        // feeds is of the candidates walked and not of every one the account holds.
        if page.saturating_add(1) == MAX_LISTING_PAGES {
            ::tracing::debug!(
                walked = names.len(),
                "the image-typed parameters of this account reach past the pages one image \
                 reference report walks"
            );
        }
    }
    names
}
