use super::{INVALID, Result, State, Value};
use serde_json::{Map, json};

const MAX: u64 = 9_007_199_254_740_991;
const COUNTERS: [&str; 5] = [
    "inputTokens",
    "outputTokens",
    "cacheReadTokens",
    "cacheWriteTokens",
    "reasoningTokens",
];

/// High-water marks live for exactly one physical provider request. Charges
/// themselves live in the guarded journal. A replacement worker starts a new
/// request, so its provider may legitimately report the same amounts again.
#[derive(Default)]
pub(super) struct AttemptUsage {
    counters: [u64; COUNTERS.len()],
    cost_micros: u64,
}

impl AttemptUsage {
    pub fn charged(&self) -> bool {
        self.cost_micros != 0 || self.counters.iter().any(|n| *n != 0)
    }

    pub fn increment(&mut self, cumulative: &Value) -> Result<Map<String, Value>> {
        if !cumulative.is_object() {
            return Err(INVALID);
        }
        let mut increment = Map::new();
        for (key, previous) in COUNTERS.into_iter().zip(&mut self.counters) {
            if let Some(value) = cumulative.get(key).filter(|v| !v.is_null()) {
                let total = value.as_u64().filter(|n| *n <= MAX).ok_or(INVALID)?;
                if total > *previous {
                    increment.insert(key.to_owned(), json!(total - *previous));
                    *previous = total;
                }
            }
        }
        if let Some(value) = cumulative.get("costUsd").filter(|v| !v.is_null()) {
            let usd = value.as_f64().filter(|n| *n >= 0.).ok_or(INVALID)?;
            let micros = (usd * 1_000_000.).round();
            if !micros.is_finite() || micros > MAX as f64 {
                return Err(INVALID);
            }
            let total = micros as u64;
            if total > self.cost_micros {
                // Each public usage receipt rounds to micros independently.
                // Differencing rounded totals keeps their sum exactly equal to
                // the provider's last observed bill in the application's units.
                increment.insert(
                    "costUsd".into(),
                    json!((total - self.cost_micros) as f64 / 1_000_000.),
                );
                self.cost_micros = total;
            }
        }
        Ok(increment)
    }
}

impl State {
    pub(super) fn charge_model(&mut self, increment: &Map<String, Value>) -> Result<()> {
        for (key, total) in [
            ("inputTokens", &mut self.input_tokens),
            ("outputTokens", &mut self.output_tokens),
        ] {
            if let Some(value) = increment.get(key) {
                *total = total
                    .checked_add(value.as_u64().ok_or(INVALID)?)
                    .filter(|n| *n <= MAX)
                    .ok_or(INVALID)?;
            }
        }
        self.validate_budget()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeated_reports_and_fractional_costs_charge_only_new_public_micros() {
        let mut attempt = AttemptUsage::default();
        let first = json!({"inputTokens":6,"costUsd":0.0000006});
        let next = json!({"inputTokens":6,"outputTokens":3,"costUsd":0.0000012});
        let final_receipt = json!({"inputTokens":6,"outputTokens":3,"costUsd":0.0000018});
        assert_eq!(
            Value::Object(attempt.increment(&first).unwrap()),
            json!({"inputTokens":6,"costUsd":0.000001})
        );
        assert!(attempt.increment(&first).unwrap().is_empty());
        assert_eq!(
            Value::Object(attempt.increment(&next).unwrap()),
            json!({"outputTokens":3})
        );
        assert_eq!(
            Value::Object(attempt.increment(&final_receipt).unwrap()),
            json!({"costUsd":0.000001})
        );
        assert!(attempt.increment(&final_receipt).unwrap().is_empty());
    }
}
