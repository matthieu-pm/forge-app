import {
  serverCall,
  rustRequest,
  type CallData,
  type CallResult,
} from "@/lib/server-transport/transport"
import type * as Start from "./issue-comment-state.start"
export const persistIssueComment = serverCall<
  typeof Start.persistIssueCommentOnStart
>(persistIssueCommentOnRust)
export const loadCommentMentions = serverCall<
  typeof Start.loadCommentMentionsOnStart
>(loadCommentMentionsOnRust)

async function persistIssueCommentOnRust({
  data,
}: {
  data: CallData<typeof Start.persistIssueCommentOnStart>
}): Promise<CallResult<typeof Start.persistIssueCommentOnStart>> {
  return JSON.stringify(
    await rustRequest("POST", "/api/workspace/issues/comment", { body: data })
  )
}

async function loadCommentMentionsOnRust({
  data,
}: {
  data: CallData<typeof Start.loadCommentMentionsOnStart>
}): Promise<CallResult<typeof Start.loadCommentMentionsOnStart>> {
  return rustRequest("POST", "/api/workspace/issues/mentions", { body: data })
}
