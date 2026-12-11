//! A minimal issue collector reproducing the installed Zod v4 messages and
//! ordering for the offline evidence schemas. Inputs are trusted QA files;
//! the messages are part of the reviewed command output.
use serde_json::{Map, Value};

pub(crate) struct Issue {
    pub path: Vec<String>,
    pub message: String,
    pub aborts: bool,
}

pub(crate) struct Parser {
    pub issues: Vec<Issue>,
    path: Vec<String>,
}

pub(crate) type Rule<'a> = &'a dyn Fn(&mut Parser, Option<&Value>) -> Option<Value>;

pub(crate) fn received(value: Option<&Value>) -> &'static str {
    match value {
        None => "undefined",
        Some(Value::Null) => "null",
        Some(Value::Bool(_)) => "boolean",
        Some(Value::Number(_)) => "number",
        Some(Value::String(_)) => "string",
        Some(Value::Array(_)) => "array",
        Some(Value::Object(_)) => "object",
    }
}

impl Parser {
    pub fn new() -> Self {
        Self {
            issues: Vec::new(),
            path: Vec::new(),
        }
    }
    pub fn issue(&mut self, message: String, aborts: bool) {
        self.issues.push(Issue {
            path: self.path.clone(),
            message,
            aborts,
        });
    }
    fn expected(&mut self, kind: &str, value: Option<&Value>) {
        self.issue(
            format!(
                "Invalid input: expected {kind}, received {}",
                received(value)
            ),
            true,
        );
    }
    pub fn at<T>(&mut self, key: &str, run: impl FnOnce(&mut Self) -> T) -> T {
        self.path.push(key.into());
        let result = run(self);
        self.path.pop();
        result
    }
    pub fn object(&mut self, value: Option<&Value>, fields: &[(&str, Rule<'_>)]) -> Option<Value> {
        let Some(Value::Object(input)) = value else {
            self.expected("object", value);
            return None;
        };
        let before = self.issues.len();
        let mut output = Map::new();
        for (key, rule) in fields {
            if let Some(parsed) = self.at(key, |p| rule(p, input.get(*key))) {
                output.insert((*key).into(), parsed);
            }
        }
        let unknown: Vec<_> = input
            .keys()
            .filter(|k| !fields.iter().any(|(f, _)| f == k))
            .map(|k| format!("\"{k}\""))
            .collect();
        if !unknown.is_empty() {
            let plural = if unknown.len() == 1 { "key" } else { "keys" };
            self.issue(
                format!("Unrecognized {plural}: {}", unknown.join(", ")),
                false,
            );
        }
        (self.issues.len() == before).then_some(Value::Object(output))
    }
    pub fn array(&mut self, value: Option<&Value>, item: Rule<'_>) -> Option<Value> {
        let Some(Value::Array(items)) = value else {
            self.expected("array", value);
            return None;
        };
        let before = self.issues.len();
        let output: Vec<_> = items
            .iter()
            .enumerate()
            .filter_map(|(i, v)| self.at(&i.to_string(), |p| item(p, Some(v))))
            .collect();
        (self.issues.len() == before).then_some(Value::Array(output))
    }
    pub fn string<'v>(&mut self, value: Option<&'v Value>) -> Option<&'v str> {
        match value {
            Some(Value::String(s)) => Some(s),
            _ => {
                self.expected("string", value);
                None
            }
        }
    }
    /// `z.string().trim().min(1)`.
    pub fn label(&mut self, value: Option<&Value>) -> Option<Value> {
        let text = crate::text::trim(self.string(value)?);
        if crate::text::length(text) < 1 {
            self.issue(
                "Too small: expected string to have >=1 characters".into(),
                false,
            );
            return None;
        }
        Some(Value::String(text.into()))
    }
    pub fn hex(&mut self, value: Option<&Value>, len: usize) -> Option<Value> {
        let text = self.string(value)?;
        if !super::is_hex(text, len, false) {
            self.issue(
                format!("Invalid string: must match pattern /^[a-f0-9]{{{len}}}$/"),
                false,
            );
            return None;
        }
        Some(Value::String(text.into()))
    }
    pub fn datetime(&mut self, value: Option<&Value>) -> Option<Value> {
        let text = self.string(value)?;
        if crate::contract::datetime(Value::String(text.into())).is_err() {
            self.issue("Invalid ISO datetime".into(), false);
            return None;
        }
        Some(Value::String(text.into()))
    }
    pub fn literal(&mut self, value: Option<&Value>, expected: &Value) -> Option<Value> {
        if value != Some(expected) {
            self.issue(format!("Invalid input: expected {expected}"), true);
            return None;
        }
        Some(expected.clone())
    }
    pub fn option(&mut self, value: Option<&Value>, options: &[&str]) -> Option<Value> {
        match value.and_then(Value::as_str) {
            Some(s) if options.contains(&s) => Some(Value::String(s.into())),
            _ => {
                let list = options
                    .iter()
                    .map(|o| format!("\"{o}\""))
                    .collect::<Vec<_>>()
                    .join("|");
                self.issue(format!("Invalid option: expected one of {list}"), true);
                None
            }
        }
    }
    fn number(&mut self, value: Option<&Value>) -> Option<f64> {
        match value.and_then(Value::as_f64) {
            Some(n) => Some(n),
            None => {
                self.expected("number", value);
                None
            }
        }
    }
    /// `z.number().nonnegative()`.
    pub fn duration(&mut self, value: Option<&Value>) -> Option<Value> {
        let n = self.number(value)?;
        if n < 0. {
            self.issue("Too small: expected number to be >=0".into(), false);
            return None;
        }
        value.cloned()
    }
    /// `z.number().int().nonnegative().safe()`, optionally `.positive()`.
    pub fn count(&mut self, value: Option<&Value>, positive: bool) -> Option<Value> {
        let n = self.number(value)?;
        if n.fract() != 0. {
            self.issue("Invalid input: expected int, received number".into(), true);
            return None;
        }
        let before = self.issues.len();
        if n < 0. {
            self.issue("Too small: expected number to be >=0".into(), false);
        }
        if n > 9_007_199_254_740_991. {
            for _ in 0..2 {
                self.issue(
                    "Too big: expected int to be <=9007199254740991".into(),
                    false,
                );
            }
        }
        if positive && n <= 0. {
            self.issue("Too small: expected number to be >0".into(), false);
        }
        (self.issues.len() == before)
            .then(|| value.cloned())
            .flatten()
    }
    pub fn problems(&self) -> Vec<String> {
        self.issues
            .iter()
            .map(|issue| {
                let path = issue.path.join(".");
                format!(
                    "{}: {}",
                    if path.is_empty() { "evidence" } else { &path },
                    issue.message
                )
            })
            .collect()
    }
}
