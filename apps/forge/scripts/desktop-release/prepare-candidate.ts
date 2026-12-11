import { createHash } from "node:crypto"
import {
  copyFile,
  mkdir,
  readFile,
  readdir,
  stat,
  writeFile,
} from "node:fs/promises"
import { basename, extname, join, resolve } from "node:path"
import { execa } from "execa"
import { validateReleaseEnvironment } from "../lib/script-environment"

validateReleaseEnvironment("prepare")

type Architecture = "arm64" | "x64"
type ArtifactKind = "dmg" | "zip" | "tar.gz"

// The Tauri host's Rust target for each Electron architecture name.
const tauriTargets: Record<Architecture, string> = {
  arm64: "aarch64-apple-darwin",
  x64: "x86_64-apple-darwin",
}

function argument(name: string) {
  const index = process.argv.indexOf(name)
  return index >= 0 ? process.argv[index + 1] : undefined
}

async function filesUnder(directory: string): Promise<Array<string>> {
  const entries = await readdir(directory, { withFileTypes: true })
  const files = await Promise.all(
    entries.map((entry) => {
      const path = join(directory, entry.name)
      return entry.isDirectory() ? filesUnder(path) : [path]
    })
  )
  return files.flat()
}

async function sha256(path: string) {
  return createHash("sha256")
    .update(await readFile(path))
    .digest("hex")
}

const architecture = argument("--arch")
if (architecture !== "arm64" && architecture !== "x64") {
  throw new Error("--arch must be arm64 or x64.")
}
const host = argument("--host") ?? "electron"
if (host !== "electron" && host !== "tauri") {
  throw new Error("--host must be electron or tauri.")
}

const packageRoot = resolve(import.meta.dirname, "../..")
const packageJson = JSON.parse(
  await readFile(resolve(packageRoot, "package.json"), "utf8")
) as { version: string }
const version = packageJson.version
if (!/^\d+\.\d+\.\d+$/.test(version)) {
  throw new Error("The Forge package version must be semantic.")
}

// `tauri build --target <triple>` writes the bundles under the workspace target.
const tauriBundleRoot = resolve(
  argument("--bundle-dir") ??
    resolve(packageRoot, "../../target", tauriTargets[architecture], "release/bundle")
)
const packagedApp =
  host === "tauri"
    ? resolve(tauriBundleRoot, "macos", "Forge.app")
    : resolve(packageRoot, "out", `Forge-darwin-${architecture}`, "Forge.app")
const packagedInfoPlist = resolve(packagedApp, "Contents", "Info.plist")
const { stdout: packagedVersion } = await execa("plutil", [
  "-extract",
  "CFBundleShortVersionString",
  "raw",
  "-o",
  "-",
  packagedInfoPlist,
])
if (packagedVersion.trim() !== version) {
  throw new Error(
    `The packaged Forge version ${packagedVersion.trim()} does not match ${version}.`
  )
}

const outputFiles = await filesUnder(
  host === "tauri" ? tauriBundleRoot : resolve(packageRoot, "out/make")
)
const candidateDirectory = resolve(
  packageRoot,
  "release-candidate/darwin",
  architecture
)
await mkdir(candidateDirectory, { recursive: true })

function singleOutput(kind: ArtifactKind) {
  const suffix = kind === "tar.gz" ? ".app.tar.gz" : `.${kind}`
  const matches = outputFiles.filter((path) =>
    kind === "tar.gz"
      ? path.toLowerCase().endsWith(suffix)
      : extname(path).toLowerCase() === suffix
  )
  if (matches.length !== 1) {
    throw new Error(
      `Expected one ${kind.toUpperCase()} for ${architecture}, found ${matches.length}: ${matches
        .map((path) => basename(path))
        .join(", ")}`
    )
  }
  return matches[0]
}

// The Tauri bundler makes no ZIP. Squirrel.Mac clients of the Electron app
// update through this one, so it holds the Tauri app, archived as
// electron-forge's ZIP maker does.
async function tauriZip(destination: string) {
  await execa("ditto", [
    "-c",
    "-k",
    "--sequesterRsrc",
    "--keepParent",
    packagedApp,
    destination,
  ])
}

const kinds: Array<ArtifactKind> =
  host === "tauri" ? ["dmg", "zip", "tar.gz"] : ["dmg", "zip"]
const artifacts = []
for (const kind of kinds) {
  const extension = kind === "tar.gz" ? "app.tar.gz" : kind
  const fileName = `Forge-${version}-${architecture}.${extension}`
  const destination = resolve(candidateDirectory, fileName)
  if (host === "tauri" && kind === "zip") {
    await tauriZip(destination)
  } else {
    await copyFile(singleOutput(kind), destination)
  }
  // The updater verifies this minisign signature with its embedded key.
  const signature =
    kind === "tar.gz"
      ? (await readFile(`${singleOutput(kind)}.sig`, "utf8")).trim()
      : undefined
  const fileStat = await stat(destination)
  const checksum = await sha256(destination)
  const objectKey = `desktop/v${version}/darwin/${architecture}/${fileName}`

  artifacts.push({
    platform: "darwin" as const,
    architecture: architecture as Architecture,
    kind,
    fileName,
    objectKey,
    sha256: checksum,
    sizeBytes: fileStat.size,
    notarizationRef:
      process.env.FORGE_NOTARIZATION_REF ?? process.env.CI_JOB_URL ?? undefined,
    signature,
  })
}

await writeFile(
  resolve(candidateDirectory, "metadata.json"),
  `${JSON.stringify({ version, artifacts }, null, 2)}\n`
)
await writeFile(
  resolve(candidateDirectory, "SHA256SUMS"),
  `${artifacts.map((artifact) => `${artifact.sha256}  ${artifact.fileName}`).join("\n")}\n`
)

console.log(`Prepared Forge v${version} (${host}) for ${architecture}.`)
