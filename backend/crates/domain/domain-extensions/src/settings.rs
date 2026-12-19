//! The settings form an administrator views and saves for one extension.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// One field of an extension settings form.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExtensionSettingField {
    /// Machine key used in saved settings and environment variables.
    pub key: String,
    /// Human label shown in the settings form.
    pub label: String,
    /// Value used until an administrator saves a replacement.
    pub default: Option<String>,
    /// Current effective value.
    pub value: String,
}

/// The settings form an administrator views and saves for one extension.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExtensionSettingsForm {
    /// Identifier of the extension the form belongs to.
    pub extension: String,
    /// Fields in the order the manifest declares them.
    pub fields: Vec<ExtensionSettingField>,
}

impl ExtensionSettingsForm {
    /// The values currently shown in the form, keyed by setting name.
    #[must_use]
    pub fn values(&self) -> BTreeMap<String, String> {
        self.fields
            .iter()
            .map(|field| (field.key.clone(), field.value.clone()))
            .collect()
    }

    /// Whether the extension declares no settings.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.fields.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_map_every_field_key() {
        let form = ExtensionSettingsForm {
            extension: "greeter".into(),
            fields: vec![
                ExtensionSettingField {
                    key: "greeting".into(),
                    label: "Greeting".into(),
                    default: Some("hello".into()),
                    value: "hi".into(),
                },
                ExtensionSettingField {
                    key: "loud".into(),
                    label: "Loud".into(),
                    default: None,
                    value: "true".into(),
                },
            ],
        };
        let values = form.values();
        assert_eq!(values.get("greeting").map(String::as_str), Some("hi"));
        assert_eq!(values.get("loud").map(String::as_str), Some("true"));
        assert!(!form.is_empty());
    }
}
