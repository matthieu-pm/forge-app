//! Workspace custom emoji contract shared with the retained React settings.
use crate::contract::{ContractError, Object, Result, pattern, text, uuid};
use serde_json::Value;

/// A validated emoji upload: lowercase name and PNG data URL.
pub fn input(v: Value) -> Result<(String, String)> {
    let mut o = Object::new(v, &["name", "image"], true)?;
    o.required("name", |v| {
        let name = text(v, 0, usize::MAX, true)?;
        pattern(
            Value::String(name.as_str().unwrap_or_default().to_lowercase()),
            r"^[a-z0-9][a-z0-9_-]{0,63}$",
        )
    })?;
    o.required("image", |v| {
        pattern(
            text(v, 0, 350_000, false)?,
            r"^data:image/png;base64,iVBORw0KGgo[A-Za-z0-9+/]*={0,2}$",
        )
    })?;
    let value = o.finish();
    match (value["name"].as_str(), value["image"].as_str()) {
        (Some(name), Some(image)) => Ok((name.to_owned(), image.to_owned())),
        _ => Err(ContractError("emoji")),
    }
}

/// The removal target.
pub fn removal(v: Value) -> Result<String> {
    let mut o = Object::new(v, &["id"], true)?;
    o.required("id", uuid)?;
    Ok(o.finish()["id"].as_str().unwrap_or_default().to_owned())
}

/// The composer token for an emoji id.
pub fn value(id: &str) -> String {
    format!(
        ":e_{}:",
        id.replace('-', "").chars().take(24).collect::<String>()
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn normalizes_names_and_rejects_other_images() {
        let png = "data:image/png;base64,iVBORw0KGgoAAAA=";
        assert_eq!(
            input(json!({"name":"  Party_Parrot ","image":png})).unwrap(),
            ("party_parrot".into(), png.into())
        );
        for bad in [
            json!({"name":"-lead","image":png}),
            json!({"name":"ok","image":"data:image/jpeg;base64,AAAA"}),
            json!({"name":"ok","image":png,"extra":true}),
        ] {
            assert!(input(bad).is_err());
        }
        assert!(removal(json!({"id":"not-a-uuid"})).is_err());
        assert_eq!(
            value("0f8fad5b-d9cb-469f-a165-70867728950e"),
            ":e_0f8fad5bd9cb469fa1657086:"
        );
    }
}
