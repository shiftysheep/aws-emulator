// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving of the Amazon ECR -> EventBridge ->
//! CodePipeline chain, kept because `automod` declares one module per `.rs` file under
//! `tests/all/` and this target refuses a file it cannot declare.
//!
//! What it held: an image push that an enabled rule's `EventPattern` matches being delivered to
//! that rule's CodePipeline target by starting ONE execution under the role the target names,
//! with the execution sourcing the pushed image's digest, and the two "nothing was started"
//! halves — a push the pattern does not match, and a target role that does not allow
//! `codepipeline:StartPipelineExecution` — each paired with a delivery observed on the same
//! wiring.
//!
//! Who holds that rule now: [`crate::ecr_push_triggers_its_pipeline`], which drives the same
//! chain over the same five crates and spans MORE of what the rule generalises over (the tag
//! the push carries against the tag the rule filters on, how many pushes are made and the
//! digest of each, whether the repository the push names is the one the pattern names, and the
//! topology in which two rules target the SAME pipeline and only one of the two target roles
//! carries the grant, so the grant is decided per target rather than per pipeline). This file's
//! own header named that sibling and recorded that it differed from it in ONE dimension.
//!
//! What is knowingly given up: that one dimension — the chain driven with the front door
//! VERIFYING every signature, so the publication Amazon ECR makes into EventBridge and the
//! `StartPipelineExecution` EventBridge makes into CodePipeline are accepted by an
//! authenticating front door. Signature verification over in-process calls is not unasserted:
//! the emulator is built, booted and served with request authentication ON by the merge gate's
//! own boot-and-serve check and by [`crate::boot_serve`], the started-binary suites drive signed
//! calls against that process, and the rule that a verifying front door admits exactly the
//! credentials it holds is spanned by
//! [`crate::apigateway_iam_authenticated_invoke`] on a router that verifies signatures.
//!
//! Why it is empty rather than deleted: this crate's one integration-test target links every
//! service crate of the workspace, and the x86-64 release refuses to link a binary whose code
//! reaches further than the limit the merge gate measures — a binary that does not link blocks
//! every release. A second driving of a chain a sibling already spans over a wider table is
//! where that reach is bought most cheaply. It asserts nothing, on purpose; the next change
//! that can delete a path should remove the file.
