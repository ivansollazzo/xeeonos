//! Download files from an OCI artifact on a container registry (ghcr.io),
//! anonymously, using the OCI Distribution API over HTTPS:
//!
//! 1. GET https://<registry>/token?scope=repository:<repo>:pull
//!    -> a short-lived anonymous token for public packages
//! 2. GET https://<registry>/v2/<repo>/manifests/<tag>
//!    -> the manifest: one "layer" per file, with its digest and its file
//!    name in the `org.opencontainers.image.title` annotation (that is how
//!    `oras push` stores files)
//! 3. GET https://<registry>/v2/<repo>/blobs/<digest>
//!    -> the content of one file
//!
//! Integrity is not checked here: the caller verifies the signed SHA256SUMS.

use std::collections::HashMap;
use std::fs;
use std::path::Path;

use serde_json::Value;

use crate::manifest::{download_large, download_with, is_plain_file_name};
use xctl_core::config::REGISTRY_MOVED;
use xctl_core::util::{Result, err};

/// The same reference at the registry's previous address, if it has one
/// (config::REGISTRY_MOVED): `<new>` or `<new>:<tag>` -> the same at `<old>`.
fn old_address(reference: &str) -> Option<String> {
    REGISTRY_MOVED.iter().find_map(|(new, old)| {
        let rest = reference.strip_prefix(new)?;
        (rest.is_empty() || rest.starts_with(':')).then(|| format!("{old}{rest}"))
    })
}

/// A reference like `ghcr.io/ivansollazzo/xeeonos:testing`, split up.
#[derive(Debug, PartialEq)]
struct Reference {
    registry: String,
    repository: String,
    tag: String,
}

fn parse_reference(reference: &str) -> Result<Reference> {
    let bad = || {
        err(format!(
            "invalid OCI reference: {reference} (expected registry/name:tag)"
        ))
    };
    let (registry, rest) = reference.split_once('/').ok_or_else(bad)?;
    let (repository, tag) = rest.rsplit_once(':').ok_or_else(bad)?;
    if registry.is_empty() || repository.is_empty() || tag.is_empty() {
        return Err(bad());
    }
    Ok(Reference {
        registry: registry.to_string(),
        repository: repository.to_string(),
        tag: tag.to_string(),
    })
}

/// An opened artifact: we know its files and can download them.
pub struct Artifact {
    base: String,                                  // https://<registry>/v2/<repo>
    auth: Vec<String>,                             // the Authorization header, if any
    files: HashMap<String, (String, Option<u64>)>, // file name -> blob digest, size
}

impl Artifact {
    /// Open the artifact `reference`; if it cannot be read there and the
    /// registry moved, at its previous address.
    pub fn open(reference: &str) -> Result<Artifact> {
        match Self::open_at(reference) {
            Ok(a) => Ok(a),
            Err(e) => match old_address(reference) {
                Some(old) => Self::open_at(&old).map_err(|_| e),
                None => Err(e),
            },
        }
    }

    fn open_at(reference: &str) -> Result<Artifact> {
        let r = parse_reference(reference)?;
        let tmp = std::env::temp_dir().join(format!("xctl-oci-{}", std::process::id()));
        fs::create_dir_all(&tmp)?;
        // Run the steps in a closure so the temporary directory is removed
        // whatever happens.
        let result = (|| {
            // 1. Anonymous token (public packages need no account).
            let auth = token(&r.registry, &r.repository, &tmp)?;

            // 2. The manifest of the tag.
            let base = format!("https://{}/v2/{}", r.registry, r.repository);
            let manifest_file = tmp.join("manifest.json");
            let mut headers = auth.clone();
            headers.push("Accept: application/vnd.oci.image.manifest.v1+json".to_string());
            download_with(
                &format!("{base}/manifests/{}", r.tag),
                &manifest_file,
                &headers,
            )
            .map_err(|e| err(format!("cannot read {reference}: {e}")))?;
            let manifest = fs::read_to_string(&manifest_file)?;

            Ok(Artifact {
                base,
                auth,
                files: files_in_manifest(&manifest)?,
            })
        })();
        let _ = fs::remove_dir_all(&tmp);
        result
    }

    /// The size of the file called `name`, if the registry says.
    pub fn size(&self, name: &str) -> Option<u64> {
        self.files.get(name).and_then(|(_, size)| *size)
    }

    /// The address of the file called `name`, and the headers it needs (for
    /// downloading parts of it: delta updates).
    pub fn url(&self, name: &str) -> Option<(String, Vec<String>)> {
        let (digest, _) = self.files.get(name)?;
        Some((format!("{}/blobs/{digest}", self.base), self.auth.clone()))
    }

    /// Download the file called `name` into `to`.
    pub fn download(&self, name: &str, to: &Path) -> Result<()> {
        let (digest, size) = self
            .files
            .get(name)
            .ok_or_else(|| err(format!("the update has no file named {name}")))?;
        download_large(
            &format!("{}/blobs/{digest}", self.base),
            to,
            &self.auth,
            *size,
        )
    }
}

/// An anonymous pull token for `repository`, as an Authorization header
/// (none if the registry gives no token).
fn token(registry: &str, repository: &str, tmp: &Path) -> Result<Vec<String>> {
    let token_file = tmp.join("token.json");
    download_with(
        &format!("https://{registry}/token?scope=repository:{repository}:pull"),
        &token_file,
        &[],
    )?;
    let token: Value = serde_json::from_str(&fs::read_to_string(&token_file)?)
        .map_err(|e| err(format!("unexpected answer from {registry}: {e}")))?;
    Ok(token["token"]
        .as_str()
        .map(|t| vec![format!("Authorization: Bearer {t}")])
        .unwrap_or_default())
}

/// All the tags of a repository, e.g. `ghcr.io/ivansollazzo/xeeonos`
/// (GET /v2/<repo>/tags/list, a page at a time: `last` is where the
/// previous page ended).
pub fn tags(repository: &str) -> Result<Vec<String>> {
    match tags_at(repository) {
        Ok(t) => Ok(t),
        Err(e) => match old_address(repository) {
            Some(old) => tags_at(&old).map_err(|_| e),
            None => Err(e),
        },
    }
}

fn tags_at(repository: &str) -> Result<Vec<String>> {
    let (registry, repo) = repository
        .split_once('/')
        .ok_or_else(|| err(format!("invalid repository: {repository}")))?;
    let tmp = std::env::temp_dir().join(format!("xctl-tags-{}", std::process::id()));
    fs::create_dir_all(&tmp)?;
    let result = (|| {
        let auth = token(registry, repo, &tmp)?;
        let page_file = tmp.join("tags.json");
        let mut all: Vec<String> = Vec::new();
        loop {
            let mut url = format!("https://{registry}/v2/{repo}/tags/list?n={PAGE}");
            if let Some(last) = all.last() {
                url.push_str(&format!("&last={last}"));
            }
            download_with(&url, &page_file, &auth)
                .map_err(|e| err(format!("cannot read the channels on {registry}: {e}")))?;
            let page = tags_in_page(&fs::read_to_string(&page_file)?)?;
            let full = page.len() >= PAGE;
            all.extend(page);
            if !full {
                return Ok(all);
            }
        }
    })();
    let _ = fs::remove_dir_all(&tmp);
    result
}

const PAGE: usize = 1000;

/// The tags in one page of /tags/list: `{"name": ..., "tags": [...]}`
/// (`"tags": null` after the last page).
fn tags_in_page(json: &str) -> Result<Vec<String>> {
    let json: Value =
        serde_json::from_str(json).map_err(|e| err(format!("invalid tag list: {e}")))?;
    Ok(json["tags"]
        .as_array()
        .map(|tags| {
            tags.iter()
                .filter_map(|t| t.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default())
}

/// File name -> digest, from an OCI image manifest (JSON).
fn files_in_manifest(manifest: &str) -> Result<HashMap<String, (String, Option<u64>)>> {
    let json: Value =
        serde_json::from_str(manifest).map_err(|e| err(format!("invalid OCI manifest: {e}")))?;
    let layers = json["layers"]
        .as_array()
        .ok_or_else(|| err("invalid OCI manifest: no layers"))?;

    let mut files = HashMap::new();
    for layer in layers {
        let (Some(name), Some(digest)) = (
            layer["annotations"]["org.opencontainers.image.title"].as_str(),
            layer["digest"].as_str(),
        ) else {
            continue; // a layer that is not a named file: not ours, skip it
        };
        let digest_ok = digest
            .strip_prefix("sha256:")
            .is_some_and(|hex| hex.len() == 64 && hex.chars().all(|c| c.is_ascii_hexdigit()));
        if !is_plain_file_name(name) || !digest_ok {
            return Err(err(format!(
                "invalid file in OCI manifest: {name} ({digest})"
            )));
        }
        files.insert(
            name.to_string(),
            (digest.to_string(), layer["size"].as_u64()),
        );
    }
    Ok(files)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moved_registry() {
        assert_eq!(
            old_address("ghcr.io/xeeonos/os:testing").as_deref(),
            Some("ghcr.io/ivansollazzo/xeeonos:testing")
        );
        assert_eq!(
            old_address("ghcr.io/xeeonos/extensions").as_deref(),
            Some("ghcr.io/ivansollazzo/xeeonos-extensions")
        );
        assert_eq!(old_address("ghcr.io/xeeonos/osx:1"), None);
        assert_eq!(old_address("ghcr.io/someone/else:1"), None);
    }

    #[test]
    fn references() {
        assert_eq!(
            parse_reference("ghcr.io/ivansollazzo/xeeonos:testing").unwrap(),
            Reference {
                registry: "ghcr.io".into(),
                repository: "ivansollazzo/xeeonos".into(),
                tag: "testing".into()
            }
        );
        assert!(parse_reference("xeeonos").is_err());
        assert!(parse_reference("ghcr.io/xeeonos").is_err());
    }

    #[test]
    fn tag_pages() {
        let page = r#"{"name":"a/b","tags":["testing","26.12-testing.58"]}"#;
        assert_eq!(
            tags_in_page(page).unwrap(),
            vec!["testing", "26.12-testing.58"]
        );
        assert!(
            tags_in_page(r#"{"name":"a/b","tags":null}"#)
                .unwrap()
                .is_empty()
        );
        assert!(tags_in_page("not json").is_err());
    }

    #[test]
    fn manifest() {
        let digest = format!("sha256:{}", "a".repeat(64));
        let m = format!(
            r#"{{"schemaVersion":2,"layers":[
                {{"digest":"{digest}","size":1234,"annotations":{{"org.opencontainers.image.title":"SHA256SUMS"}}}},
                {{"digest":"{digest}"}}
            ]}}"#
        );
        let files = files_in_manifest(&m).unwrap();
        assert_eq!(files.len(), 1);
        assert_eq!(files["SHA256SUMS"], (digest.clone(), Some(1234)));

        let evil = format!(
            r#"{{"layers":[{{"digest":"{digest}","annotations":{{"org.opencontainers.image.title":"../x"}}}}]}}"#
        );
        assert!(files_in_manifest(&evil).is_err());
    }
}
