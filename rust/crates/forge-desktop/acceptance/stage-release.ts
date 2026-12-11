// Stages one version for `upload-candidate.ts`: the real arm64 candidate that
// `prepare-candidate.ts --host tauri` produced, plus x64 stand-ins. Only arm64
// is built here; a release needs both architectures, so the x64 DMG, ZIP and
// updater bundle are small placeholder files, signed with the same throwaway
// updater key. No x64 client exists in this acceptance run.
//
//   bun stage-release.ts <version> <arm64 candidate dir>
import { spawnSync } from "node:child_process"
import { createHash } from "node:crypto"
import { cpSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs"
import { resolve } from "node:path"

const [version, arm64Directory] = process.argv.slice(2)
if (!version || !arm64Directory) throw new Error("usage: stage-release.ts <version> <arm64 dir>")
const root = resolve(import.meta.dir, "../../../..")
const candidateRoot = resolve(root, "apps/forge/release-candidate/darwin")
rmSync(candidateRoot, { recursive: true, force: true })
mkdirSync(candidateRoot, { recursive: true })
cpSync(resolve(arm64Directory), resolve(candidateRoot, "arm64"), { recursive: true })

const x64 = resolve(candidateRoot, "x64")
mkdirSync(x64)
const artifacts = []
for (const kind of ["dmg", "zip", "tar.gz"] as const) {
  const fileName = `Forge-${version}-x64.${kind === "tar.gz" ? "app.tar.gz" : kind}`
  const path = resolve(x64, fileName)
  const bytes = Buffer.from(`Forge ${version} x64 ${kind} placeholder for local acceptance\n`)
  writeFileSync(path, bytes)
  let signature: string | undefined
  if (kind === "tar.gz") {
    const signed = spawnSync(resolve(root, "node_modules/.bin/tauri"), ["signer", "sign", path], {
      env: process.env,
      encoding: "utf8",
    })
    if (signed.status !== 0) throw new Error(`Signing the x64 placeholder failed: ${signed.stderr}`)
    signature = readFileSync(`${path}.sig`, "utf8").trim()
    rmSync(`${path}.sig`)
  }
  artifacts.push({
    platform: "darwin",
    architecture: "x64",
    kind,
    fileName,
    objectKey: `desktop/v${version}/darwin/x64/${fileName}`,
    sha256: createHash("sha256").update(bytes).digest("hex"),
    sizeBytes: bytes.byteLength,
    notarizationRef: "local-acceptance-placeholder",
    signature,
  })
}
writeFileSync(resolve(x64, "metadata.json"), `${JSON.stringify({ version, artifacts }, null, 2)}\n`)
writeFileSync(
  resolve(x64, "SHA256SUMS"),
  `${artifacts.map((artifact) => `${artifact.sha256}  ${artifact.fileName}`).join("\n")}\n`
)
console.log(`Staged Forge v${version}: real arm64 candidate, x64 placeholders.`)
