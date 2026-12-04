use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", content = "id", rename_all = "snake_case")]
pub enum AppearanceTarget {
    Offline,
    Instance(String),
    Account(String),
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SkinModel {
    #[default]
    Classic,
    Slim,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AppearanceSource {
    Default,
    Local,
    Account,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppearanceSnapshot {
    pub target: AppearanceTarget,
    pub display_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_uuid: Option<String>,
    pub model: SkinModel,
    pub source: AppearanceSource,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub png: Option<Vec<u8>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdateAppearanceRequest {
    pub target: AppearanceTarget,
    pub model: SkinModel,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub png: Option<Vec<u8>>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_appearance_round_trips_without_changing_existing_account_contracts() {
        let snapshot = AppearanceSnapshot {
            target: AppearanceTarget::Account("msa-fixture".to_string()),
            display_name: "Fixture player".to_string(),
            default_uuid: None,
            model: SkinModel::Slim,
            source: AppearanceSource::Local,
            png: Some(vec![137, 80, 78, 71]),
        };
        let encoded = serde_json::to_value(&snapshot).unwrap();
        assert_eq!(encoded["target"]["kind"], "account");
        assert_eq!(encoded["target"]["id"], "msa-fixture");
        assert_eq!(encoded["model"], "slim");
        assert_eq!(encoded["source"], "local");
        assert_eq!(
            serde_json::from_value::<AppearanceSnapshot>(encoded).unwrap(),
            snapshot
        );

        let reset = serde_json::json!({
            "target": { "kind": "offline" },
            "model": "classic"
        });
        assert!(UpdateAppearanceRequest::deserialize(reset)
            .unwrap()
            .png
            .is_none());
    }
}
