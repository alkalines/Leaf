//! Parser for the Linux Containers simplestreams image catalog.
//!
//! The catalog at `https://images.linuxcontainers.org/streams/v1/images.json`
//! lists every published image with its aliases and file types. The provider
//! filters it to the node's architecture and reduces each product to the
//! fields the panel shows.

use std::collections::BTreeSet;

use agent_core::media::OsImage;
use serde_json::Value;

/// The Linux Containers simplestreams server hosting the image catalog.
pub(crate) const IMAGES_SERVER: &str = "https://images.linuxcontainers.org";

/// Map an Incus architecture name to the simplestreams name.
pub(crate) fn simplestreams_arch(incus: &str) -> &str {
    match incus {
        "x86_64" => "amd64",
        "aarch64" => "arm64",
        "armv7l" | "armhf" => "armhf",
        "riscv64" => "riscv64",
        "loongarch64" => "loong64",
        "ppc64le" => "ppc64el",
        "s390x" => "s390x",
        other => other,
    }
}

/// Read the node's architecture from an Incus `/1.0` environment response.
///
/// Incus reports the supported architectures as an array and the running
/// kernel architecture beside it; older fixtures carry a single `architecture`
/// field, which is accepted as a last fallback.
pub(crate) fn node_architecture(info: &Value) -> Option<&str> {
    [
        "/metadata/environment/architectures/0",
        "/metadata/environment/kernel_architecture",
        "/metadata/environment/architecture",
    ]
    .into_iter()
    .find_map(|pointer| {
        info.pointer(pointer)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|architecture| !architecture.is_empty())
    })
}

/// Parse a simplestreams catalog body into the images matching `architecture`.
///
/// # Errors
///
/// Returns a description of why the body is not a usable catalog.
pub(crate) fn parse_images(body: &[u8], architecture: &str) -> Result<Vec<OsImage>, String> {
    let catalog: Value = serde_json::from_slice(body)
        .map_err(|error| format!("the incus image catalog is not valid JSON: {error}"))?;
    let products = catalog
        .get("products")
        .and_then(Value::as_object)
        .ok_or_else(|| "the incus image catalog carries no products object".to_owned())?;

    let mut images: Vec<OsImage> = products
        .values()
        .filter_map(|product| image_of(product, architecture))
        .collect();
    images.sort_by(|left, right| {
        left.distribution
            .to_lowercase()
            .cmp(&right.distribution.to_lowercase())
            .then_with(|| left.release.cmp(&right.release))
            .then_with(|| left.variant.cmp(&right.variant))
            .then_with(|| left.alias.cmp(&right.alias))
    });
    let mut seen = BTreeSet::new();
    images.retain(|image| seen.insert(image.alias.clone()));

    Ok(images)
}

/// Read one product as an image when it matches the architecture and carries a
/// supported file type.
fn image_of(product: &Value, architecture: &str) -> Option<OsImage> {
    if product.get("arch").and_then(Value::as_str) != Some(architecture) {
        return None;
    }
    let alias = canonical_alias(product.get("aliases").and_then(Value::as_str)?)?;
    let distribution = string_field(product, "os");
    let release_title = string_field(product, "release_title");
    let release = if release_title.is_empty() {
        string_field(product, "release")
    } else {
        release_title
    };
    let variant = string_field(product, "variant");
    let versions = product.get("versions").and_then(Value::as_object)?;
    let latest = versions.keys().max()?;
    let items = versions
        .get(latest)
        .and_then(|version| version.get("items"))
        .and_then(Value::as_object)?;

    let mut vm = false;
    let mut container = false;
    for item in items.values() {
        match item.get("ftype").and_then(Value::as_str) {
            Some("disk-kvm.img") => vm = true,
            Some("root.tar.xz" | "squashfs") => container = true,
            _ => {}
        }
    }
    if !vm && !container {
        return None;
    }

    Some(OsImage {
        alias,
        distribution,
        release,
        variant,
        architecture: architecture.to_owned(),
        vm,
        container,
    })
}

/// The shortest comma-separated alias, keeping the first on a tie.
fn canonical_alias(aliases: &str) -> Option<String> {
    aliases
        .split(',')
        .map(str::trim)
        .filter(|alias| !alias.is_empty())
        .fold(None, |best: Option<&str>, alias| match best {
            Some(current) if current.len() <= alias.len() => Some(current),
            _ => Some(alias),
        })
        .map(str::to_owned)
}

/// Read one string field from a JSON object.
fn string_field(value: &Value, field: &str) -> String {
    value
        .get(field)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn incus_architectures_map_to_simplestreams_names() {
        assert_eq!(simplestreams_arch("x86_64"), "amd64");
        assert_eq!(simplestreams_arch("aarch64"), "arm64");
        assert_eq!(simplestreams_arch("armv7l"), "armhf");
        assert_eq!(simplestreams_arch("armhf"), "armhf");
        assert_eq!(simplestreams_arch("riscv64"), "riscv64");
        assert_eq!(simplestreams_arch("loongarch64"), "loong64");
        assert_eq!(simplestreams_arch("ppc64le"), "ppc64el");
        assert_eq!(simplestreams_arch("s390x"), "s390x");
        assert_eq!(simplestreams_arch("sparc64"), "sparc64");
    }

    #[test]
    fn node_architecture_reads_the_incus_environment_shape() {
        let info = json!({
            "metadata": {
                "environment": {
                    "architectures": ["x86_64", "i686"],
                    "kernel_architecture": "x86_64"
                }
            }
        });

        assert_eq!(node_architecture(&info), Some("x86_64"));
        assert_eq!(node_architecture(&json!({ "metadata": {} })), None);
    }

    fn sample_catalog() -> Value {
        json!({
            "products": {
                "debian:12:amd64:default": {
                    "arch": "amd64",
                    "os": "Debian",
                    "release": "12",
                    "release_title": "Bookworm",
                    "variant": "default",
                    "aliases": "debian/bookworm, debian/12 ",
                    "versions": {
                        "20240101": {
                            "items": {
                                "disk-kvm.img": { "ftype": "disk-kvm.img" },
                                "root.tar.xz": { "ftype": "root.tar.xz" }
                            }
                        }
                    }
                },
                "debian:12:arm64:default": {
                    "arch": "arm64",
                    "os": "Debian",
                    "release": "12",
                    "release_title": "Bookworm",
                    "variant": "default",
                    "aliases": "debian/12",
                    "versions": {
                        "20240101": {
                            "items": {
                                "disk-kvm.img": { "ftype": "disk-kvm.img" }
                            }
                        }
                    }
                },
                "alpine:3.22:amd64:default": {
                    "arch": "amd64",
                    "os": "Alpine",
                    "release": "3.22",
                    "release_title": "",
                    "variant": "cloud",
                    "aliases": "alpine/3.22/cloud,alpine/3.22",
                    "versions": {
                        "20240701": {
                            "items": {
                                "squashfs": { "ftype": "squashfs" }
                            }
                        }
                    }
                },
                "ubuntu:24.04:amd64:cloud": {
                    "arch": "amd64",
                    "os": "Ubuntu",
                    "release": "24.04",
                    "release_title": "Noble Numbat",
                    "variant": "cloud",
                    "aliases": "ubuntu/24.04/cloud",
                    "versions": {
                        "20240101": {
                            "items": {
                                "disk-kvm.img": { "ftype": "disk-kvm.img" }
                            }
                        },
                        "20250101": {
                            "items": {
                                "root.tar.xz": { "ftype": "root.tar.xz" }
                            }
                        }
                    }
                },
                "no-aliases:1:amd64:default": {
                    "arch": "amd64",
                    "os": "NoAliases",
                    "release": "1",
                    "variant": "default",
                    "aliases": " ",
                    "versions": {
                        "20240101": {
                            "items": {
                                "disk-kvm.img": { "ftype": "disk-kvm.img" }
                            }
                        }
                    }
                },
                "metadata-only:1:amd64:default": {
                    "arch": "amd64",
                    "os": "MetadataOnly",
                    "release": "1",
                    "variant": "default",
                    "aliases": "metadata-only/1",
                    "versions": {
                        "20240101": {
                            "items": {
                                "lxd.tar.xz": { "ftype": "lxd.tar.xz" }
                            }
                        }
                    }
                }
            }
        })
    }

    #[test]
    fn a_product_reduces_to_its_shortest_alias_and_flags() {
        let catalog = sample_catalog();
        let images = parse_images(catalog.to_string().as_bytes(), "amd64").expect("parsed");

        assert_eq!(
            images,
            vec![
                OsImage {
                    alias: "alpine/3.22".to_owned(),
                    distribution: "Alpine".to_owned(),
                    release: "3.22".to_owned(),
                    variant: "cloud".to_owned(),
                    architecture: "amd64".to_owned(),
                    vm: false,
                    container: true,
                },
                OsImage {
                    alias: "debian/12".to_owned(),
                    distribution: "Debian".to_owned(),
                    release: "Bookworm".to_owned(),
                    variant: "default".to_owned(),
                    architecture: "amd64".to_owned(),
                    vm: true,
                    container: true,
                },
                OsImage {
                    alias: "ubuntu/24.04/cloud".to_owned(),
                    distribution: "Ubuntu".to_owned(),
                    release: "Noble Numbat".to_owned(),
                    variant: "cloud".to_owned(),
                    architecture: "amd64".to_owned(),
                    vm: false,
                    container: true,
                },
            ]
        );
    }

    #[test]
    fn equal_length_aliases_keep_the_first_and_duplicates_collapse() {
        let catalog = json!({
            "products": {
                "first": {
                    "arch": "amd64",
                    "os": "Example",
                    "release": "1",
                    "variant": "default",
                    "aliases": "ab,cd",
                    "versions": {
                        "20240101": {
                            "items": {
                                "disk-kvm.img": { "ftype": "disk-kvm.img" }
                            }
                        }
                    }
                },
                "second": {
                    "arch": "amd64",
                    "os": "Example",
                    "release": "1",
                    "variant": "other",
                    "aliases": "ab",
                    "versions": {
                        "20240101": {
                            "items": {
                                "squashfs": { "ftype": "squashfs" }
                            }
                        }
                    }
                }
            }
        });

        let images = parse_images(catalog.to_string().as_bytes(), "amd64").expect("parsed");

        assert_eq!(images.len(), 1);
        assert_eq!(images[0].alias, "ab");
        assert_eq!(images[0].variant, "default");
    }

    #[test]
    fn a_body_without_products_is_an_error() {
        assert!(parse_images(b"not json", "amd64").is_err());
        assert!(parse_images(br#"{"metadata": {}}"#, "amd64").is_err());
    }
}
