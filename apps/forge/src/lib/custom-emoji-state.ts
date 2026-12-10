import { createServerFn } from "@tanstack/react-start"
import { z } from "zod"
import { customEmojiInputSchema } from "./custom-emoji-contract"
import {
  serverCall,
  rustRequest,
  type CallData,
  type CallResult,
} from "@/lib/server-transport/transport"

const listCustomEmojisOnStart = createServerFn({ method: "GET" }).handler(
  async () => {
    const [{ getRequest }, { requireSessionActor }, { listEmojis }] =
      await Promise.all([
        import("@tanstack/react-start/server"),
        import("@/adapters/auth/session-actor.server"),
        import("@/application/emojis/emojis.server"),
      ])
    return listEmojis(await requireSessionActor(getRequest()))
  }
)
export const listCustomEmojis = serverCall(
  listCustomEmojisOnStart,
  listCustomEmojisOnRust
)
const uploadCustomEmojiOnStart = createServerFn({ method: "POST" })
  .validator(customEmojiInputSchema)
  .handler(async ({ data }) => {
    const [{ getRequest }, { requireSessionActor }, { addEmoji }] =
      await Promise.all([
        import("@tanstack/react-start/server"),
        import("@/adapters/auth/session-actor.server"),
        import("@/application/emojis/emojis.server"),
      ])
    return addEmoji(await requireSessionActor(getRequest()), data)
  })
export const uploadCustomEmoji = serverCall(
  uploadCustomEmojiOnStart,
  uploadCustomEmojiOnRust
)
const removeCustomEmojiOnStart = createServerFn({ method: "POST" })
  .validator(z.object({ id: z.uuid() }).strict())
  .handler(async ({ data }) => {
    const [{ getRequest }, { requireSessionActor }, { removeEmoji }] =
      await Promise.all([
        import("@tanstack/react-start/server"),
        import("@/adapters/auth/session-actor.server"),
        import("@/application/emojis/emojis.server"),
      ])
    return removeEmoji(await requireSessionActor(getRequest()), data.id)
  })
export const removeCustomEmoji = serverCall(
  removeCustomEmojiOnStart,
  removeCustomEmojiOnRust
)

async function listCustomEmojisOnRust(): Promise<
  CallResult<typeof listCustomEmojisOnStart>
> {
  return rustRequest("GET", "/api/workspace/emojis")
}

async function uploadCustomEmojiOnRust({
  data,
}: {
  data: CallData<typeof uploadCustomEmojiOnStart>
}): Promise<CallResult<typeof uploadCustomEmojiOnStart>> {
  return rustRequest("POST", "/api/workspace/emojis", { body: data })
}

async function removeCustomEmojiOnRust({
  data,
}: {
  data: CallData<typeof removeCustomEmojiOnStart>
}): Promise<CallResult<typeof removeCustomEmojiOnStart>> {
  return rustRequest("POST", "/api/workspace/emojis/remove", {
    body: { id: data.id },
  })
}
