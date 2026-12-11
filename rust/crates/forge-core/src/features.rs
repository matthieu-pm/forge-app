//! Source-owned feature ceilings and explicit workspace rollout configuration.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ProductFeature {
    Signals,
    Reviews,
    Insights,
    Billing,
    Applications,
    Integrations,
    PersonalPreferenceImport,
    ExternalImport,
    ExternalExport,
    Sla,
    TeamAgents,
    AgentGuidance,
    CycleRollover,
    RecurringIssues,
    ScheduledUpdates,
    ThreadSummaries,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FeatureMode {
    Disabled,
    Preview,
    Enabled,
}

impl ProductFeature {
    pub const ALL: [Self; 15] = [
        Self::Signals,
        Self::Reviews,
        Self::Insights,
        Self::Billing,
        Self::Applications,
        Self::Integrations,
        Self::PersonalPreferenceImport,
        Self::ExternalImport,
        Self::ExternalExport,
        Self::Sla,
        Self::TeamAgents,
        Self::AgentGuidance,
        Self::RecurringIssues,
        Self::ScheduledUpdates,
        Self::ThreadSummaries,
    ];
    fn ceiling(self) -> FeatureMode {
        match self {
            Self::Signals | Self::Reviews => FeatureMode::Preview,
            Self::Billing
            | Self::PersonalPreferenceImport
            | Self::Sla
            | Self::CycleRollover
            | Self::RecurringIssues => FeatureMode::Enabled,
            _ => FeatureMode::Disabled,
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Rollout {
    mode: FeatureMode,
    workspace_ids: Vec<String>,
}

#[derive(Debug, Default)]
pub struct FeatureRollouts(HashMap<ProductFeature, Rollout>);

#[derive(Debug, thiserror::Error)]
#[error("Invalid FORGE_FEATURE_ROLLOUTS configuration.")]
pub struct InvalidFeatureRollouts;

impl FeatureRollouts {
    pub fn parse(raw: Option<&str>) -> Result<Self, InvalidFeatureRollouts> {
        let Some(raw) = raw else {
            return Ok(Self::default());
        };
        let entries: HashMap<ProductFeature, Rollout> =
            serde_json::from_str(raw).map_err(|_| InvalidFeatureRollouts)?;
        for (feature, rollout) in &entries {
            if rollout.workspace_ids.len() > 1000
                || rollout
                    .workspace_ids
                    .iter()
                    .any(|id| id.is_empty() || id.trim() != id || id == "*")
                || rollout.mode == FeatureMode::Disabled
                || feature.ceiling() == FeatureMode::Disabled
                || (rollout.mode == FeatureMode::Enabled
                    && feature.ceiling() != FeatureMode::Enabled)
                || (*feature == ProductFeature::Billing && rollout.mode != FeatureMode::Enabled)
            {
                return Err(InvalidFeatureRollouts);
            }
        }
        Ok(Self(entries))
    }

    /// Workspaces explicitly rolled out at `enabled` for this feature.
    pub fn enabled_workspaces(&self, feature: ProductFeature) -> Vec<String> {
        self.0
            .get(&feature)
            .filter(|rollout| rollout.mode == FeatureMode::Enabled)
            .map(|rollout| rollout.workspace_ids.clone())
            .unwrap_or_default()
    }

    pub fn mode(
        &self,
        feature: ProductFeature,
        workspace_id: &str,
        billing_enabled: bool,
    ) -> FeatureMode {
        if workspace_id.is_empty() || (feature == ProductFeature::Billing && !billing_enabled) {
            return FeatureMode::Disabled;
        }
        self.0
            .get(&feature)
            .filter(|rollout| rollout.workspace_ids.iter().any(|id| id == workspace_id))
            .map(|rollout| rollout.mode)
            .unwrap_or(FeatureMode::Disabled)
    }

    /// Every feature's mode for one workspace, as the React feature snapshot.
    pub fn snapshot(
        &self,
        workspace_id: &str,
        billing_enabled: bool,
    ) -> serde_json::Map<String, serde_json::Value> {
        ProductFeature::ALL
            .iter()
            .map(|feature| {
                (
                    serde_json::to_value(feature)
                        .ok()
                        .and_then(|key| key.as_str().map(str::to_owned))
                        .unwrap_or_default(),
                    serde_json::json!(self.mode(*feature, workspace_id, billing_enabled)),
                )
            })
            .collect()
    }
}
