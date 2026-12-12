import { createRoot } from "react-dom/client"
import { RouterProvider, createRouter } from "@tanstack/react-router"
import { routeTree } from "./routeTree.gen"
import { appRouterOptions, connectRouterToSession } from "@/app-router"
import { AppFrame, Route as rootRoute } from "@/routes/__root"
import "./styles.css"

// The Start shell renders <html>; here the static index.html owns the document,
// so the root route renders only the body content around the routes.
// `shellComponent` is a root-only option the generated route types omit.
Object.assign(rootRoute.options, { shellComponent: AppFrame })

const router = createRouter({ routeTree, ...appRouterOptions })
connectRouterToSession(router)
const container = document.getElementById("forge-app")
if (!container) throw new Error("The Forge app container is missing.")
createRoot(container).render(<RouterProvider router={router} />)
