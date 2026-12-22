//! Media payloads: templates, ISOs, catalog images, downloads and ISO slots.

use serde::{Deserialize, Serialize};

use crate::instance::InstanceKind;

/// Which kind of media record an operation addresses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MediaKind {
    /// An Incus image alias.
    Template,
    /// A custom ISO volume.
    Iso,
}

/// One template or ISO a node reports.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MediaEntry {
    /// The provider's media id.
    pub id: String,
    /// The display name.
    pub name: String,
    /// The media kind.
    pub kind: MediaKind,
    /// Whether the media is ready to use.
    pub available: bool,
    /// Size in bytes.
    pub size_bytes: u64,
}

/// Request to list media of one kind.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListMediaRequest {
    /// The media kind.
    pub kind: MediaKind,
}

/// The listed media entries.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListMediaResponse {
    /// The entries.
    pub entries: Vec<MediaEntry>,
}

/// One operating system image from the curated catalog.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OsImage {
    /// The catalog alias.
    pub alias: String,
    /// The distribution name.
    pub distribution: String,
    /// The release name.
    pub release: String,
    /// The variant, for example `cloud`.
    pub variant: String,
    /// The CPU architecture.
    pub architecture: String,
    /// Whether a virtual-machine image exists.
    pub vm: bool,
    /// Whether a container image exists.
    pub container: bool,
}

/// Request to download one media item; the action answers an operation handle.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DownloadMediaRequest {
    /// The media kind.
    pub kind: MediaKind,
    /// The panel's media id.
    pub id: String,
    /// The name to store it under.
    pub name: String,
    /// The download source.
    pub source: String,
    /// Where the source comes from: `url`, `file`, or `incus`.
    pub source_kind: String,
    /// The instance kind the media must back; absent for ISOs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instance_kind: Option<InstanceKind>,
}

/// Request to delete one media item.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeleteMediaRequest {
    /// The media kind.
    pub kind: MediaKind,
    /// The provider's media id.
    pub id: String,
}

/// Request to snapshot an instance into a template; answers an operation handle.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreateTemplateRequest {
    /// The instance to snapshot.
    pub provider_id: String,
    /// The template name.
    pub name: String,
    /// The template description.
    pub description: String,
}

/// Request to attach an ISO to an instance's CD-ROM slot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AttachIsoRequest {
    /// The provider's instance id.
    pub provider_id: String,
    /// The ISO's media id.
    pub iso_id: String,
    /// The CD-ROM slot (`primary` or `secondary`).
    pub slot: String,
    /// Whether the instance boots from the ISO.
    #[serde(default)]
    pub boot: bool,
}

/// Request to detach an ISO from an instance's CD-ROM slot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DetachIsoRequest {
    /// The provider's instance id.
    pub provider_id: String,
    /// The CD-ROM slot.
    pub slot: String,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn media_entries_and_kinds_round_trip() {
        let response = ListMediaResponse {
            entries: vec![MediaEntry {
                id: "abc".to_owned(),
                name: "alpine".to_owned(),
                kind: MediaKind::Template,
                available: true,
                size_bytes: 1024,
            }],
        };
        let encoded = serde_json::to_value(&response).expect("encoded");
        assert_eq!(encoded["entries"][0]["kind"], "template");
        let decoded: ListMediaResponse = serde_json::from_value(encoded).expect("decoded");
        assert_eq!(decoded, response);
    }

    #[test]
    fn a_download_request_keeps_an_optional_instance_kind() {
        let request = DownloadMediaRequest {
            kind: MediaKind::Template,
            id: "tpl-1".to_owned(),
            name: "alpine".to_owned(),
            source: "alpine/3.22".to_owned(),
            source_kind: "incus".to_owned(),
            instance_kind: Some(InstanceKind::Container),
        };
        let encoded = serde_json::to_value(&request).expect("encoded");
        assert_eq!(encoded["instance_kind"], "container");
        let decoded: DownloadMediaRequest = serde_json::from_value(encoded).expect("decoded");
        assert_eq!(decoded, request);

        let iso: DownloadMediaRequest = serde_json::from_value(json!({
            "kind": "iso",
            "id": "iso-1",
            "name": "rescue.iso",
            "source": "https://example.invalid/rescue.iso",
            "source_kind": "url",
        }))
        .expect("decoded");
        assert_eq!(iso.instance_kind, None);
    }

    #[test]
    fn os_images_carry_their_vm_and_container_support() {
        let image = OsImage {
            alias: "alpine/3.22".to_owned(),
            distribution: "alpine".to_owned(),
            release: "3.22".to_owned(),
            variant: "cloud".to_owned(),
            architecture: "amd64".to_owned(),
            vm: true,
            container: true,
        };
        let encoded = serde_json::to_value(&image).expect("encoded");
        assert_eq!(encoded["vm"], true);
        assert_eq!(encoded["container"], true);
        let decoded: OsImage = serde_json::from_value(encoded).expect("decoded");
        assert_eq!(decoded, image);
    }

    #[test]
    fn iso_requests_round_trip() {
        let attach = AttachIsoRequest {
            provider_id: "leaf-1".to_owned(),
            iso_id: "iso-1".to_owned(),
            slot: "primary".to_owned(),
            boot: true,
        };
        let decoded: AttachIsoRequest =
            serde_json::from_value(serde_json::to_value(&attach).expect("encoded"))
                .expect("decoded");
        assert_eq!(decoded, attach);
        let detach = DetachIsoRequest {
            provider_id: "leaf-1".to_owned(),
            slot: "secondary".to_owned(),
        };
        let decoded: DetachIsoRequest =
            serde_json::from_value(serde_json::to_value(&detach).expect("encoded"))
                .expect("decoded");
        assert_eq!(decoded, detach);
    }
}
