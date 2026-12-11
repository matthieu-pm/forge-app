import {
  serverCall,
  rustRequest,
  type CallData,
  type CallResult,
} from "@/lib/server-transport/transport"
import type * as Start from "./custom-emoji-state.start"
export const listCustomEmojis = serverCall<
  typeof Start.listCustomEmojisOnStart
>(listCustomEmojisOnRust)
export const uploadCustomEmoji = serverCall<
  typeof Start.uploadCustomEmojiOnStart
>(uploadCustomEmojiOnRust)
export const removeCustomEmoji = serverCall<
  typeof Start.removeCustomEmojiOnStart
>(removeCustomEmojiOnRust)

async function listCustomEmojisOnRust(): Promise<
  CallResult<typeof Start.listCustomEmojisOnStart>
> {
  return rustRequest("GET", "/api/workspace/emojis")
}

async function uploadCustomEmojiOnRust({
  data,
}: {
  data: CallData<typeof Start.uploadCustomEmojiOnStart>
}): Promise<CallResult<typeof Start.uploadCustomEmojiOnStart>> {
  return rustRequest("POST", "/api/workspace/emojis", { body: data })
}

async function removeCustomEmojiOnRust({
  data,
}: {
  data: CallData<typeof Start.removeCustomEmojiOnStart>
}): Promise<CallResult<typeof Start.removeCustomEmojiOnStart>> {
  return rustRequest("POST", "/api/workspace/emojis/remove", {
    body: { id: data.id },
  })
}
