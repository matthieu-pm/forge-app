//! The root implicit delegate and the structured result tool offered to a child.
mod schema;

use crate::{Error, Result};
use serde_json::{Value, json};
use std::sync::LazyLock;

const INVALID: Error = Error("Invalid child agent tool input.");
const FINAL_DESCRIPTION: &str = "Deliver your final answer in the required structure by calling this tool. Call it exactly once, when you are done; do not answer in prose.";

pub(crate) fn agent_descriptor() -> Value {
    static DESCRIPTOR: LazyLock<Value> = LazyLock::new(|| {
        serde_json::from_str(include_str!("../../data/subagent-tool.json"))
            .expect("built-in agent descriptor")
    });
    DESCRIPTOR.clone()
}

pub(crate) fn agent_input(value: Value) -> Result<Value> {
    let input = value.as_object().ok_or(INVALID)?;
    if !value["message"].is_string()
        || input.get("outputSchema").is_some_and(|v| !v.is_object())
        || input
            .keys()
            .any(|key| key != "message" && key != "outputSchema")
    {
        return Err(INVALID);
    }
    Ok(value)
}

pub(crate) fn child_prompt(message: &str) -> String {
    format!(
        "You are the subagent \"agent\".\n\nThe caller delegated the following task to you. Complete it and return the final result directly.\n\nCaller message:\n{message}"
    )
}

pub(crate) fn final_descriptor(schema: &Value) -> Value {
    let mut schema = schema.clone();
    if let Some(object) = schema.as_object_mut() {
        object.remove("$schema");
    }
    json!({"type":"function","name":"final_output","description":FINAL_DESCRIPTION,"inputSchema":schema})
}

pub(crate) use schema::validate_final;

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn implicit_tool_and_structured_output_match_installed_runtime() {
        let reference: Value =
            serde_json::from_str(include_str!("../../data/subagent-reference.json")).unwrap();
        assert_eq!(
            child_prompt(reference["message"].as_str().unwrap()),
            reference["prompt"]
        );
        assert_eq!(
            final_descriptor(&json!({"type":"null"}))["description"],
            reference["finalDescription"]
        );
        for example in reference["inputs"].as_array().unwrap() {
            assert_eq!(
                agent_input(example["input"].clone()).is_ok(),
                example["valid"],
                "{example}"
            );
        }
        for example in reference["outputCases"].as_array().unwrap() {
            let result = validate_final(&example["schema"], &example["value"]);
            assert_eq!(result.is_ok(), example["valid"], "{example}");
            if let Ok(output) = result {
                assert_eq!(output, example["output"], "{example}");
            }
        }
    }
}
