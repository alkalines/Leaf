//! Architecture, format, and source value objects for templates and ISOs.

use std::fmt;
use std::str::FromStr;

use leaf_kernel::error::DomainError;
use serde::{Deserialize, Serialize};

/// The CPU architecture an image targets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Architecture {
    /// x86-64.
    X86_64,
    /// 64-bit ARM.
    Aarch64,
    /// 32-bit x86.
    X86,
}

impl Architecture {
    /// Every architecture, in declaration order.
    #[must_use]
    pub fn all() -> [Self; 3] {
        [Self::X86_64, Self::Aarch64, Self::X86]
    }

    /// The wire form of the architecture.
    #[must_use]
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::X86_64 => "x86_64",
            Self::Aarch64 => "aarch64",
            Self::X86 => "x86",
        }
    }
}

impl fmt::Display for Architecture {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl FromStr for Architecture {
    type Err = DomainError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        match text {
            "x86_64" => Ok(Self::X86_64),
            "aarch64" => Ok(Self::Aarch64),
            "x86" => Ok(Self::X86),
            other => Err(DomainError::validation(
                "architecture",
                format!("unknown architecture `{other}`"),
            )),
        }
    }
}

/// The on-disk format of a template image.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TemplateFormat {
    /// QCOW2 disk image.
    Qcow2,
    /// Raw disk image.
    Raw,
    /// VMDK disk image.
    Vmdk,
    /// `SquashFS` root filesystem.
    Squashfs,
    /// A tar archive.
    Tar,
}

impl TemplateFormat {
    /// Every format, in declaration order.
    #[must_use]
    pub fn all() -> [Self; 5] {
        [
            Self::Qcow2,
            Self::Raw,
            Self::Vmdk,
            Self::Squashfs,
            Self::Tar,
        ]
    }

    /// The wire form of the format.
    #[must_use]
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Qcow2 => "qcow2",
            Self::Raw => "raw",
            Self::Vmdk => "vmdk",
            Self::Squashfs => "squashfs",
            Self::Tar => "tar",
        }
    }
}

impl fmt::Display for TemplateFormat {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl FromStr for TemplateFormat {
    type Err = DomainError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        match text {
            "qcow2" => Ok(Self::Qcow2),
            "raw" => Ok(Self::Raw),
            "vmdk" => Ok(Self::Vmdk),
            "squashfs" => Ok(Self::Squashfs),
            "tar" => Ok(Self::Tar),
            other => Err(DomainError::validation(
                "format",
                format!("unknown template format `{other}`"),
            )),
        }
    }
}

/// Where a template or ISO comes from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum MediaSource {
    /// Downloaded from an HTTP(S) URL.
    Url(String),
    /// A file already present on the panel host.
    File(String),
    /// An image alias pulled from the node's Incus catalog.
    Incus(String),
}

impl MediaSource {
    /// Build a URL source, rejecting a blank or non-HTTP URL.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the URL is blank or does not
    /// start with `http://` or `https://`.
    pub fn url(url: String) -> Result<Self, DomainError> {
        if url.trim().is_empty() {
            return Err(DomainError::validation("source", "blank"));
        }
        if !url.starts_with("http://") && !url.starts_with("https://") {
            return Err(DomainError::validation(
                "source",
                "url must be http or https",
            ));
        }

        Ok(Self::Url(url))
    }

    /// Build a file source, rejecting a blank path.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the path is blank.
    pub fn file(path: String) -> Result<Self, DomainError> {
        if path.trim().is_empty() {
            return Err(DomainError::validation("source", "blank"));
        }

        Ok(Self::File(path))
    }

    /// Build an Incus image source from an alias, rejecting a blank alias.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the alias is blank.
    pub fn incus(alias: String) -> Result<Self, DomainError> {
        if alias.trim().is_empty() {
            return Err(DomainError::validation("source", "blank"));
        }

        Ok(Self::Incus(alias))
    }

    /// The wire name of the source kind: `url`, `file`, or `incus`.
    #[must_use]
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Url(_) => "url",
            Self::File(_) => "file",
            Self::Incus(_) => "incus",
        }
    }

    /// Whether the source is a download that runs as a task.
    #[must_use]
    pub fn is_download(&self) -> bool {
        matches!(self, Self::Url(_) | Self::Incus(_))
    }

    /// The location as text.
    #[must_use]
    pub fn location(&self) -> &str {
        match self {
            Self::Url(location) | Self::File(location) | Self::Incus(location) => location,
        }
    }
}

/// How a template or ISO download is progressing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum MediaStatus {
    /// Registered but not yet downloaded or confirmed by a node.
    Pending,
    /// A download task is running.
    Downloading,
    /// The media is available in the catalog.
    Available,
    /// The download or snapshot failed with a reason.
    Failed(String),
}

impl MediaStatus {
    /// Whether the media can be used to create a server.
    #[must_use]
    pub fn is_available(&self) -> bool {
        matches!(self, Self::Available)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_architecture_and_format_round_trips() {
        for architecture in Architecture::all() {
            assert_eq!(
                Architecture::from_str(architecture.as_str()).expect("known"),
                architecture
            );
        }
        for format in TemplateFormat::all() {
            assert_eq!(
                TemplateFormat::from_str(format.as_str()).expect("known"),
                format
            );
        }
    }

    #[test]
    fn unknown_values_are_rejected() {
        assert!(Architecture::from_str("riscv").is_err());
        assert!(TemplateFormat::from_str("iso").is_err());
    }

    #[test]
    fn source_rejects_blank_and_non_http_urls() {
        assert!(MediaSource::url(" ".to_owned()).is_err());
        assert!(MediaSource::url("ftp://example.test/a.qcow2".to_owned()).is_err());
        let url = MediaSource::url("https://example.test/a.qcow2".to_owned()).expect("valid");
        assert!(url.is_download());
        assert_eq!(url.kind(), "url");
        assert_eq!(url.location(), "https://example.test/a.qcow2");

        let file = MediaSource::file("/var/lib/leaf/iso/a.iso".to_owned()).expect("valid");
        assert!(!file.is_download());
        assert_eq!(file.kind(), "file");

        assert!(MediaSource::incus(" ".to_owned()).is_err());
        let incus = MediaSource::incus("images:debian/12".to_owned()).expect("valid");
        assert!(incus.is_download());
        assert_eq!(incus.kind(), "incus");
        assert_eq!(incus.location(), "images:debian/12");
    }
}
