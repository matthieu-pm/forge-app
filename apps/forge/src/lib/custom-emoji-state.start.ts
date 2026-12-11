import { createServerFn } from "@tanstack/react-start"
import { z } from "zod"
import { customEmojiInputSchema } from "./custom-emoji-contract"
import { provideStart } from "@/lib/server-transport/transport"
import {
  listCustomEmojis,
  uploadCustomEmoji,
  removeCustomEmoji,
} from "./custom-emoji-state"

export const listCustomEmojisOnStart = createServerFn({
  method: "GET",
}).handler(async () => {
  const [{ getRequest }, { requireSessionActor }, { listEmojis }] =
    await Promise.all([
      import("@tanstack/react-start/server"),
      import("@/adapters/auth/session-actor.server"),
      import("@/application/emojis/emojis.server"),
    ])
  return listEmojis(await requireSessionActor(getRequest()))
})

export const uploadCustomEmojiOnStart = createServerFn({ method: "POST" })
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

export const removeCustomEmojiOnStart = createServerFn({ method: "POST" })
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

provideStart(listCustomEmojis, listCustomEmojisOnStart)
provideStart(uploadCustomEmoji, uploadCustomEmojiOnStart)
provideStart(removeCustomEmoji, removeCustomEmojiOnStart)
