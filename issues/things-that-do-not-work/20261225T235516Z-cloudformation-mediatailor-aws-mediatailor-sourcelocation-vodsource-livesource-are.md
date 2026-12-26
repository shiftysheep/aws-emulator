Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__mediatailor.deploy-mediatailor-source-location-live-source-vod-source-round-trip-and-delete
Issue-Key: cloudformation__mediatailor.deploy-mediatailor-source-location-live-source-vod-source-round-trip-and-delete|run#13|AssertionError|assert got == [(outputs["SourceLocationRef"], outputs["SourceLocationArn"],
Issue-Finder-Service: com.amazonaws.mediatailor#MediaTailor
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.mediatailor#MediaTailor
Issue-Commit: d1e4956fb903b21e31c4afc405d73ca9bf04196f

# cloudformation__mediatailor: AWS::MediaTailor::SourceLocation/VodSource/LiveSource are declared-only — the stack reaches CREATE_COMPLETE but nothing is created in MediaTailor

> _Note: this issue was identified against the code base at commit `d1e4956fb903b21e31c4afc405d73ca9bf04196f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: a stack declaring AWS::MediaTailor::SourceLocation, ::VodSource and ::LiveSource deploys to CREATE_COMPLETE and resolves every Ref and Fn::GetAtt the template asks for, but no source location, vod source or live source is ever created in MediaTailor. Failing check: cloudformation__mediatailor.deploy-mediatailor-source-location-live-source-vod-source-round-trip-and-delete.

AWS: when CloudFormation deploys a stack it calls the OWNING service's create API once per declared resource. For these three types that is MediaTailor's own CreateSourceLocation (Smithy: POST /sourceLocation/{SourceLocationName}, HttpConfiguration required), CreateVodSource (POST /sourceLocation/{SourceLocationName}/vodSource/{VodSourceName}, HttpPackageConfigurations required) and CreateLiveSource (POST /sourceLocation/{SourceLocationName}/liveSource/{LiveSourceName}, HttpPackageConfigurations required), each carrying the declaration's Tags plus the tags CloudFormation propagates from the stack. Once the stack completes, the resources are readable through MediaTailor itself and independently of CloudFormation: ListSourceLocations (Smithy: GET /sourceLocations, Items -> __listOfSourceLocation) reports the location with the SourceLocationName the Ref returns, the Arn Fn::GetAtt "Arn" returns and the template's HttpConfiguration ({"BaseUrl": <the template's BaseUrl>}); ListVodSources (GET /sourceLocation/{SourceLocationName}/vodSources) and ListLiveSources (GET /sourceLocation/{SourceLocationName}/liveSources) report their entries with the same Arn their Fn::GetAtt returns and the HttpPackageConfigurations the template declared; ListTagsForResource (GET /tags/{ResourceArn}) on each ARN reports the declaration's own tags beside the propagated stack tag (CloudFormation's aws:* tags aside). Recorded behavior only for the Ref forms of the child types: a VodSource's Ref is "<SourceLocationName>|<VodSourceName>" and a LiveSource's Ref is "<LiveSourceName>|<SourceLocationName>". A later deployment that DROPS both child resources deletes them in MediaTailor — both lists then read empty — while the location itself still answers DescribeSourceLocation with the same Arn; deleting the stack deletes the location, after which DescribeSourceLocation answers NotFoundException with the message "The specified source-location doesn't exist." (fixed text, no value from the request; recorded behavior only, the model declares no error on DescribeSourceLocation).

Emulator: the stack is accepted, settles CREATE_COMPLETE and its Outputs resolve, but MediaTailor knows nothing about any of it — ListSourceLocations has no entry whose SourceLocationName is the template's SourceLocationName, so the check fails with "AssertionError: ListSourceLocations entries []" on the very first read. MediaTailor's own handlers are not at fault: services/service-com-amazonaws-mediatailor-mediatailor/src/ops/create_source_location.rs persists a SourceLocationRecord into crate::state and src/ops/list_source_locations.rs pages it back out of that same store, and the mediatailor suite passes 7/7. The resources are left DECLARED-ONLY by CloudFormation: the per-type catalogue carries no AWS::MediaTailor::* arm at all, so StoredResource::materialised stays false, nothing is asked of MediaTailor, and the stack still completes.

Why: a client that deploys MediaTailor content sources through CloudFormation gets a stack that reports CREATE_COMPLETE and Outputs holding ARNs and ids for resources that do not exist. Every subsequent MediaTailor call against them diverges — the location, vod source and live source are absent from the list reads, their ARNs have no tags, DescribeSourceLocation answers NotFoundException for a resource the stack says it created, and a stack UPDATE that drops the child sources or a DeleteStack silently has nothing to delete. Any playback path wired to those sources is broken while CloudFormation reports success.

Fix: the CloudFormation per-type provisioner catalogue — an owner_for/provisioner_for arm for AWS::MediaTailor::SourceLocation, ::VodSource and ::LiveSource naming MediaTailor's CreateSourceLocation/CreateVodSource/CreateLiveSource as the create, the matching Delete* calls as the delete (children before the location on stack delete, and on an update that drops them), and the tag propagation that type's resources take; the generic reconcile/delete algorithm needs no change.

Traces: check cloudformation__mediatailor.deploy-mediatailor-source-location-live-source-vod-source-round-trip-and-delete (file and line citations: services/service-com-amazonaws-cloudformation-cloudformation/src/state/provisioner.rs lines 1-26 state that a type with no entry here is left declared-only and that file contains no MediaTailor arm; src/state/provisioning.rs lines 88-97 state that such a resource still carries the computed physical id and attributes so a stack's Outputs can name it).

## Evidence
Check cloudformation__mediatailor.deploy-mediatailor-source-location-live-source-vod-source-round-trip-and-delete [mismatch]:
  Expected: after the stack reaches CREATE_COMPLETE, ListSourceLocations filtered to the template's SourceLocationName == [(<SourceLocationRef output>, <SourceLocationArn output>, {"BaseUrl": "https://example.com"})]; then ListVodSources == [(<VodSourceArn output>, [{"Path": "/vod/index", "SourceGroup": "sg1", "Type": "HLS"}])] with Ref "<sl>|<vs>"; ListLiveSources == [(<LiveSourceArn output>, [{"Path": "/live/index", "SourceGroup": "sg1", "Type": "HLS"}])] with Ref "<ls>|<sl>"; ListTagsForResource on each ARN == {"sim2real": <stack name>, <the declaration's own tag>}; after an update dropping both child resources, both child lists == [] while DescribeSourceLocation still answers the same Arn; after DeleteStack, DescribeSourceLocation -> NotFoundException "The specified source-location doesn't exist."
  Actual: the stack reaches CREATE_COMPLETE and its Outputs resolve, then
    AssertionError: ListSourceLocations entries []
  raised at check line 222, i.e. the first independent MediaTailor read. Nothing was created, so every later assertion in the check is unreachable.

Smithy (services/service-com-amazonaws-mediatailor-mediatailor/smithy-model/com-amazonaws-mediatailor-mediatailor.json): CreateSourceLocation POST /sourceLocation/{SourceLocationName} with HttpConfiguration and SourceLocationName required, answering Arn/CreationTime/LastModifiedTime/HttpConfiguration/Tags; CreateVodSource POST /sourceLocation/{SourceLocationName}/vodSource/{VodSourceName} with HttpPackageConfigurations required; CreateLiveSource POST /sourceLocation/{SourceLocationName}/liveSource/{LiveSourceName} with HttpPackageConfigurations required; ListSourceLocations GET /sourceLocations (paginated, Items/NextToken); ListVodSources GET /sourceLocation/{SourceLocationName}/vodSources; ListLiveSources GET /sourceLocation/{SourceLocationName}/liveSources; ListTagsForResource GET /tags/{ResourceArn}.

Not covered by the open issues on this pair: 20261109T113214Z-cloudformation-mediatailor-createstack-refuses-every-aws-mediatailor-resource.md reports CreateStack REFUSING MediaTailor types as unrecognized (these three are now accepted, so the stack gets past validation), and 20261220T065346Z-cloudformation-mediatailor-2-net-new-causes-aws-mediatailor.md reports missing property-schema validation on ::Channel and ::PlaybackConfiguration (a refusal path). Neither covers a well-formed template that completes while no resource is created.

## Steps to Reproduce
1. CreateStack with a template whose Resources are: SourceLocation = AWS::MediaTailor::SourceLocation {SourceLocationName: <unique>, HttpConfiguration: {BaseUrl: "https://example.com"}, Tags: [{Key: sim2real-sl, Value: <name>}]}; VodSource = AWS::MediaTailor::VodSource {SourceLocationName: {Ref: SourceLocation}, VodSourceName: <unique>, HttpPackageConfigurations: [{Path: /vod/index, SourceGroup: sg1, Type: HLS}]}; LiveSource = AWS::MediaTailor::LiveSource {SourceLocationName: {Ref: SourceLocation}, LiveSourceName: <unique>, HttpPackageConfigurations: [{Path: /live/index, SourceGroup: sg1, Type: HLS}]}; with Outputs taking each resource's Ref and Fn::GetAtt "Arn". Tag the stack {sim2real: <stack name>}. Poll DescribeStacks until terminal.
   - Both: CREATE_COMPLETE, Outputs resolved.
2. Call MediaTailor ListSourceLocations and filter to the template's SourceLocationName.
   - AWS: one entry, with that name, the Arn the stack's Fn::GetAtt returned, and HttpConfiguration {"BaseUrl": "https://example.com"}.
   - Emulator: no entry at all (Items holds nothing for that name).
3. Call ListVodSources / ListLiveSources with SourceLocationName=<the name>, and ListTagsForResource on each resource ARN from the stack Outputs.
   - AWS: each child lists with its Arn and its HttpPackageConfigurations, and each ARN carries the declaration's tag plus the propagated sim2real stack tag.
   - Emulator: nothing is listed; the ARNs name resources MediaTailor does not hold.
4. UpdateStack with the same template minus the VodSource and LiveSource resources; poll to UPDATE_COMPLETE, then read both child lists and DescribeSourceLocation.
   - AWS: both lists empty, DescribeSourceLocation still answers with the original Arn.
   - Emulator: the lists were already empty and the location never existed.
5. DeleteStack and wait for DELETE_COMPLETE, then DescribeSourceLocation on the name.
   - AWS: NotFoundException "The specified source-location doesn't exist."
   - Emulator: the same refusal, but only because the resource was never created — the delete removed nothing.
