// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving of one rule, kept because `automod` declares
//! one module per `.rs` file under `tests/all/` and this target refuses a file it cannot
//! declare.
//!
//! It drove a pod whose image comes from an Amazon ECR PULL THROUGH CACHE rule over the
//! ASSEMBLED router: the first pull of a reference under the rule's `ecrRepositoryPrefix`
//! materialising the mirrored repository in the private registry, the kubelet making that pull
//! as the node group's IAM role, and the container then running the program it declares so the
//! pod reports the phase that program's exit status decides, over the two spellings the pod can
//! address the registry by and two programs.
//!
//! Every rule it held is stated and spanned elsewhere, each over a table rather than over the
//! one estate this file stood up:
//! [`crate::eks_stack_deployed_nodegroup_pulls_its_cached_image`] owns the cached pull on an
//! estate CloudFormation declares — with IAM, Amazon EC2 and Amazon EC2 Auto Scaling owning the
//! instance the node is, and its rows differing along the registry spelling the pod's image
//! names — both over the assembled router and over the BUILT binary; and the owning service
//! crate pins the pull itself over the forms it generalises over, with Amazon ECR and IAM
//! mounted beside it on the one shared engine
//! (`service-com-amazonaws-eks-awswesleyfrontend/tests/all/nodegroup_node_pulls_its_cached_image.rs`
//! for the prefix forms, tags and programs, `.../node_role_decides_the_cached_image_pull.rs`
//! for which grant decides the pull, and
//! `.../nodegroup_deploy_and_pull_reaches_a_verdict.rs` for the whole deploy-and-pull flow in
//! one client session). So what this file held was a second driving of those rules.
//!
//! Why it is empty: this one test target links every service crate of the workspace, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release. A second driving of rules
//! the owning suites already span is where that reach is bought most cheaply. It asserts
//! nothing, on purpose.
