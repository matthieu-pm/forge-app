// The pinned EVE runtime supplies the implicit tool contract and task prompt.
import { readFileSync, writeFileSync } from "node:fs"
import { AGENT_TOOL_DEFINITION } from "../services/agent-runtime/node_modules/eve/dist/src/runtime/framework-tools/agent.js"
import { buildFinalOutputTool } from "../services/agent-runtime/node_modules/eve/dist/src/runtime/framework-tools/final-output.js"
import { formatSubagentInput } from "../services/agent-runtime/node_modules/eve/dist/src/execution/subagent-invocation.js"
import { serializeInputSchema } from "../services/agent-runtime/node_modules/eve/dist/src/shared/tool-schema.js"

function save(filename, value) {
  const url = new URL("../rust/crates/forge-agent-runtime/data/" + filename, import.meta.url)
  const raw = JSON.stringify(value, null, 2) + "\n"
  if (process.argv.includes("--check")) {
    if (readFileSync(url, "utf8") !== raw) throw Error("Child agent reference changed: " + filename)
  } else writeFileSync(url, raw)
}
const { name, description, inputSchema } = AGENT_TOOL_DEFINITION
save("subagent-tool.json", { type: "function", name, description, inputSchema: serializeInputSchema(inputSchema) })
const message = "Review the milestones.\nPreserve the current UI."
const prompt = formatSubagentInput({ type: "runtime", name: "agent", persistentSession: false, message }).message
const inputs = [null, {}, { message: "" }, { message, outputSchema: {} }, { message, outputSchema: [] }, { message, agentId: null }]
const validations = [
  [{ type: "integer" }, [4, 4.5, "4", null]],
  [{ type: "null" }, [null, {}]],
  [{ properties: { value: { type: "string" } }, required: ["value"] }, [{ value: 4 }, null, {}]],
  [{ type: "string", enum: [4, true] }, [4, true, "word"]],
  [{ type: "object", properties: { digit: { type: "number" } }, required: ["unknown"] }, [{}]],
  [{ type: "array", items: { type: "string" }, minItems: 1 }, [[], ["ok"], [42]]],
  [{ type: "object", properties: { result: { type: "integer" }, ok: { type: "boolean", default: true } }, required: ["result"], additionalProperties: false }, [{}, { result: 2 }, { result: 2, ok: false }, { result: 2, more: "unknown" }]],
  [{ anyOf: [{ type: "boolean" }, { type: "string", minLength: 2 }] }, [true, 54, "", "abc"]],
  [{ definitions: { result: { type: "number", maximum: 1 } }, $ref: "#/definitions/result" }, [1, 2]],
  [{ type: "array", items: [{ type: "integer" }, { type: "string" }] }, [[3], [3, "ok"], [3, "ok", false]]],
  [{ type: "object", properties: { when: { if: { type: "number" }, then: { minimum: 2 } } } }, [false, { when: 0 }]],
  [{ $ref: "https://invalid.example/no-retrieval" }, [null, 42]],
]
const outputCases = []
for (const [schema, values] of validations) {
  const tool = buildFinalOutputTool(schema)
  for (const value of values) {
    const parsed = await tool.inputSchema["~standard"].validate(value)
    outputCases.push({ schema, value, valid: !parsed.issues, ...(!parsed.issues ? { output: parsed.value } : {}) })
  }
}
save("subagent-reference.json", {
  message, prompt, finalDescription: buildFinalOutputTool({ type: "null" }).description,
  inputs: inputs.map(input => ({ input, valid: inputSchema.safeParse(input).success })),
  outputCases,
})
