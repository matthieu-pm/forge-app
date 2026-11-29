//! Runtime schemas never fetch URLs or files. EVE passes values through when
//! its local schema converter cannot construct a validator. Invalid values for
//! a supported schema still fail the tool call.
use crate::{Error, Result};
use serde_json::{Value, json};
use std::collections::HashSet;

const MISMATCH: Error = Error("The final output does not match the requested schema.");
const TOO_LARGE: Error = Error("The structured agent output exceeds its limits.");
const LIMIT: usize = 8 * 1024 * 1024;

pub(crate) fn validate_final(schema: &Value, value: &Value) -> Result<Value> {
    if schema.as_object().is_none_or(|object| object.is_empty()) {
        return Err(MISMATCH);
    }
    let Some(local) = local_schema(schema) else {
        return Ok(value.clone());
    };
    // The installed source converter also tries its alternate draft before
    // falling back for unsupported constructions. Both tuple spellings were
    // normalized to draft 7 above.
    let validator = jsonschema::draft7::options()
        .should_validate_formats(true)
        .with_pattern_options(jsonschema::PatternOptions::fancy_regex().backtrack_limit(100_000))
        .build(&local);
    let Ok(validator) = validator else {
        return Ok(value.clone());
    };
    let mut parsed = value.clone();
    let mut bytes_left = LIMIT
        .checked_sub(forge_core::canonical::javascript_stringify(value).len())
        .ok_or(TOO_LARGE)?;
    apply_defaults(
        &local,
        &local,
        &mut parsed,
        0,
        &mut bytes_left,
        &mut HashSet::new(),
    )?;
    if !validator.is_valid(&parsed) {
        return Err(MISMATCH);
    }
    Ok(parsed)
}

// Keep schema positions separate from instance-valued annotations. For example,
// a key named "if" inside an enum or default is ordinary user data.
fn local_schema(schema: &Value) -> Option<Value> {
    let Some(source) = schema.as_object() else {
        return schema.is_boolean().then(|| schema.clone());
    };
    if source.contains_key("not") && schema["not"] != json!({})
        || [
            "unevaluatedItems",
            "unevaluatedProperties",
            "if",
            "then",
            "else",
            "dependentSchemas",
            "dependentRequired",
        ]
        .iter()
        .any(|key| source.contains_key(*key))
    {
        return None;
    }
    let mut result = schema.clone();
    let target = result.as_object_mut()?;
    // A local reference in the source is scoped to the supplied schema.
    // Identifiers must never change resolution to a file or another resource.
    for key in [
        "$schema",
        "$id",
        "id",
        "$anchor",
        "$dynamicAnchor",
        "$dynamicRef",
        "$recursiveRef",
        "dependencies",
        "contains",
        "minContains",
        "maxContains",
        "uniqueItems",
        "minProperties",
        "maxProperties",
    ] {
        target.remove(key);
    }
    // Zod gives literal and enum schemas precedence over typed constraints.
    // With no declared type its base schema accepts any JSON value. Only the
    // explicit combinators (or a local reference) then narrow that base.
    if source.contains_key("enum") || source.contains_key("const") || !source.contains_key("type") {
        let enum_schema = source.contains_key("enum");
        target.retain(|key, _| {
            matches!(
                key.as_str(),
                "definitions" | "$defs" | "$ref" | "allOf" | "oneOf" | "anyOf" | "not" | "default"
            ) || key == "enum"
                || key == "const" && !enum_schema
        });
        if target
            .get("enum")
            .is_some_and(|v| v.as_array().is_some_and(Vec::is_empty))
        {
            target.remove("enum");
            target.insert("not".into(), json!({}));
        }
    }
    if let Some(reference) = source.get("$ref") {
        let reference = reference.as_str()?;
        if reference != "#"
            && !reference.starts_with("#/definitions/")
            && !reference.starts_with("#/$defs/")
        {
            return None;
        }
    }
    for key in ["properties", "patternProperties", "definitions", "$defs"] {
        if let Some(children) = target.get_mut(key) {
            for child in children.as_object_mut()?.values_mut() {
                *child = local_schema(child)?;
            }
        }
    }
    for key in [
        "additionalProperties",
        "additionalItems",
        "propertyNames",
        "items",
        "allOf",
        "anyOf",
        "oneOf",
        "prefixItems",
    ] {
        if let Some(child) = target.get_mut(key) {
            if let Some(entries) = child.as_array_mut() {
                for entry in entries {
                    *entry = local_schema(entry)?;
                }
            } else {
                *child = local_schema(child)?;
            }
        }
    }
    // The pinned converter represents both prefixItems and the draft-7 array
    // of item schemas as a fixed tuple. Only a schema-valued tail permits rest.
    if let Some(prefix) = target.remove("prefixItems") {
        let rest = target
            .remove("items")
            .filter(Value::is_object)
            .unwrap_or(Value::Bool(false));
        target.insert("items".into(), prefix);
        target.insert("additionalItems".into(), rest);
    }
    if let Some(prefix) = target.get("items").and_then(Value::as_array) {
        let minimum =
            (prefix.len() as u64).max(target.get("minItems").and_then(Value::as_u64).unwrap_or(0));
        target.insert("minItems".into(), json!(minimum));
        if !target.get("additionalItems").is_some_and(Value::is_object) {
            target.insert("additionalItems".into(), Value::Bool(false));
        }
    } else if schema["type"] == "array" && !source.contains_key("items") {
        target.remove("minItems");
        target.remove("maxItems");
    }
    if schema["type"] == "object"
        && let Some(required) = target.get_mut("required")
    {
        required.as_array_mut()?.retain(|name| {
            name.as_str()
                .is_some_and(|n| schema["properties"].get(n).is_some())
        });
    }
    Some(result)
}

fn apply_defaults(
    root: &Value,
    schema: &Value,
    value: &mut Value,
    depth: usize,
    bytes_left: &mut usize,
    visited: &mut HashSet<(*const Value, *const Value)>,
) -> Result<()> {
    if depth > 256 {
        return Err(TOO_LARGE);
    }
    let key = (std::ptr::from_ref(schema), std::ptr::from_ref(&*value));
    if !visited.insert(key) {
        return Ok(());
    }
    if let Some(reference) = schema["$ref"]
        .as_str()
        .and_then(|r| r.strip_prefix('#'))
        .and_then(|path| root.pointer(path))
    {
        apply_defaults(root, reference, value, depth + 1, bytes_left, visited)?;
    }
    if let (Some(object), Some(properties)) =
        (value.as_object_mut(), schema["properties"].as_object())
    {
        for (name, property) in properties {
            if let Some(existing) = object.get_mut(name) {
                apply_defaults(root, property, existing, depth + 1, bytes_left, visited)?;
            } else if let Some(default) = property.get("default") {
                let size =
                    forge_core::canonical::javascript_stringify(default).len() + name.len() + 4;
                *bytes_left = bytes_left.checked_sub(size).ok_or(TOO_LARGE)?;
                object.insert(name.clone(), default.clone());
            }
        }
    }
    if let Some(array) = value.as_array_mut() {
        for (index, item) in array.iter_mut().enumerate() {
            let items = &schema["items"];
            let item_schema = items
                .as_array()
                .map(|tuple| tuple.get(index).unwrap_or(&schema["additionalItems"]))
                .unwrap_or(items);
            if item_schema.is_object() {
                apply_defaults(root, item_schema, item, depth + 1, bytes_left, visited)?;
            }
        }
    }
    if let Some(members) = schema["allOf"].as_array() {
        for member in members {
            apply_defaults(root, member, value, depth + 1, bytes_left, visited)?;
        }
    }
    visited.remove(&key);
    Ok(())
}
