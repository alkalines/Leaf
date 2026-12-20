//! Egg catalog fetching over HTTP.

use domain_eggs::{
    DEFAULT_EGG_CATALOG_URL, EggCatalogSource, GithubRepository, GithubSource, RepositoryDocument,
    parse_github_source,
};
use futures::stream::{self, StreamExt};
use leaf_kernel::error::DomainError;
use serde::Deserialize;

/// How many repository documents are fetched at once.
const REPOSITORY_CONCURRENCY: usize = 8;

/// Fetches the catalog index from a configured URL and egg documents by URL.
pub struct HttpEggCatalogSource {
    client: reqwest::Client,
    index_url: Option<String>,
    github_token: Option<String>,
}

impl HttpEggCatalogSource {
    /// Build the source; without an index URL the Pelican default index is
    /// used.
    #[must_use]
    pub fn new(index_url: Option<String>) -> Self {
        Self {
            client: reqwest::Client::new(),
            index_url: Some(index_url.unwrap_or_else(|| DEFAULT_EGG_CATALOG_URL.to_owned())),
            github_token: std::env::var("LEAF_GITHUB_TOKEN")
                .ok()
                .filter(|token| !token.trim().is_empty()),
        }
    }
}

#[async_trait::async_trait]
impl EggCatalogSource for HttpEggCatalogSource {
    fn default_index_url(&self) -> Option<String> {
        self.index_url.clone()
    }

    async fn fetch_index(&self) -> Result<String, DomainError> {
        let Some(url) = &self.index_url else {
            return Err(DomainError::unavailable("egg catalog index"));
        };
        fetch(&self.client, url, None).await
    }

    async fn fetch_index_from(&self, url: &str) -> Result<String, DomainError> {
        fetch(&self.client, url, None).await
    }

    async fn fetch_document(&self, url: &str) -> Result<String, DomainError> {
        let url = raw_document_url(url);
        fetch(&self.client, &url, None).await
    }

    async fn fetch_repository_documents(
        &self,
        url: &str,
    ) -> Result<Vec<RepositoryDocument>, DomainError> {
        let source = parse_github_source(url)
            .ok_or_else(|| DomainError::validation("url", "not a GitHub repository URL"))?;
        let raw_urls = match source {
            GithubSource::Owner { owner } => self.organization_raw_urls(&owner).await?,
            GithubSource::Repository(repository) => self.repository_raw_urls(repository).await?,
        };
        let client = self.client.clone();
        let mut documents: Vec<RepositoryDocument> = stream::iter(raw_urls)
            .map(|url| {
                let client = client.clone();
                async move {
                    let result = fetch(&client, &url, None).await;
                    (url, result)
                }
            })
            .buffer_unordered(REPOSITORY_CONCURRENCY)
            .filter_map(|(url, result)| async move {
                result
                    .ok()
                    .map(|document| RepositoryDocument { url, document })
            })
            .collect()
            .await;
        documents.sort_by(|left, right| left.url.cmp(&right.url));
        Ok(documents)
    }
}

impl HttpEggCatalogSource {
    async fn repository_raw_urls(
        &self,
        repository: GithubRepository,
    ) -> Result<Vec<String>, DomainError> {
        let branch = match repository.branch {
            Some(branch) => branch,
            None => {
                self.default_branch(&repository.owner, &repository.name)
                    .await?
            }
        };
        let tree_url = format!(
            "https://api.github.com/repos/{}/{}/git/trees/{}?recursive=1",
            repository.owner, repository.name, branch
        );
        let tree = fetch(&self.client, &tree_url, self.github_token.as_deref()).await?;
        let raw_base = format!(
            "https://raw.githubusercontent.com/{}/{}/{}/",
            repository.owner, repository.name, branch
        );
        Ok(candidate_paths(&tree, repository.path.as_deref())?
            .into_iter()
            .map(|path| format!("{raw_base}{path}"))
            .collect())
    }

    async fn organization_raw_urls(&self, owner: &str) -> Result<Vec<String>, DomainError> {
        let mut raw_urls = Vec::new();
        for repository in self.repositories(owner).await? {
            let tree_url = format!(
                "https://api.github.com/repos/{owner}/{}/git/trees/{}?recursive=1",
                repository.name, repository.default_branch
            );
            let Some(tree) =
                fetch_optional(&self.client, &tree_url, self.github_token.as_deref()).await?
            else {
                continue;
            };
            let raw_base = format!(
                "https://raw.githubusercontent.com/{owner}/{}/{}/",
                repository.name, repository.default_branch
            );
            for path in candidate_paths(&tree, None)? {
                raw_urls.push(format!("{raw_base}{path}"));
            }
        }
        Ok(raw_urls)
    }

    async fn repositories(&self, owner: &str) -> Result<Vec<OrgRepository>, DomainError> {
        let mut repositories = Vec::new();
        for page in 1..=10 {
            let url =
                format!("https://api.github.com/users/{owner}/repos?per_page=100&page={page}");
            let document = fetch(&self.client, &url, self.github_token.as_deref()).await?;
            let batch = parse_repositories(&document)?;
            let count = batch.len();
            repositories.extend(batch.into_iter().filter(is_active_repository));
            if count < 100 {
                break;
            }
        }
        Ok(repositories)
    }

    async fn default_branch(&self, owner: &str, name: &str) -> Result<String, DomainError> {
        let info_url = format!("https://api.github.com/repos/{owner}/{name}");
        let document = fetch(&self.client, &info_url, self.github_token.as_deref()).await?;
        serde_json::from_str::<RepositoryInfo>(&document)
            .map(|info| info.default_branch)
            .map_err(|error| DomainError::unavailable(format!("egg repository: {error}")))
    }
}

#[derive(Debug, Deserialize)]
struct RepositoryInfo {
    default_branch: String,
}

#[derive(Debug, Deserialize)]
struct OrgRepository {
    #[serde(default)]
    name: String,
    #[serde(default)]
    default_branch: String,
    #[serde(default)]
    archived: bool,
}

fn parse_repositories(document: &str) -> Result<Vec<OrgRepository>, DomainError> {
    serde_json::from_str(document)
        .map_err(|error| DomainError::unavailable(format!("egg repositories: {error}")))
}

/// Whether an organization repository is crawled: active, named, and not a
/// dot repository such as `.github`.
fn is_active_repository(repository: &OrgRepository) -> bool {
    !repository.archived
        && !repository.name.is_empty()
        && !repository.name.starts_with('.')
        && !repository.default_branch.is_empty()
}

#[derive(Debug, Deserialize)]
struct TreeResponse {
    #[serde(default)]
    tree: Vec<TreeEntry>,
}

#[derive(Debug, Deserialize)]
struct TreeEntry {
    #[serde(default)]
    path: String,
    #[serde(rename = "type", default)]
    kind: String,
}

/// Keep the JSON and YAML blobs of a repository tree, optionally under a
/// subdirectory.
fn candidate_paths(tree: &str, prefix: Option<&str>) -> Result<Vec<String>, DomainError> {
    let tree: TreeResponse = serde_json::from_str(tree)
        .map_err(|error| DomainError::unavailable(format!("egg repository tree: {error}")))?;
    let prefix = prefix.map(|path| format!("{}/", path.trim_matches('/')));
    let mut paths: Vec<String> = tree
        .tree
        .into_iter()
        .filter(|entry| entry.kind == "blob")
        .map(|entry| entry.path)
        .filter(|path| !path.starts_with(".github/"))
        .filter(|path| match &prefix {
            Some(prefix) => path.starts_with(prefix.as_str()),
            None => true,
        })
        .filter(|path| {
            path.rsplit_once('.').is_some_and(|(_, extension)| {
                matches!(
                    extension.to_ascii_lowercase().as_str(),
                    "json" | "yaml" | "yml"
                )
            })
        })
        .collect();
    paths.sort();
    Ok(paths)
}

/// Convert a GitHub blob page URL into its raw document URL.
fn raw_document_url(url: &str) -> String {
    let trimmed = url.trim();
    let Some(rest) = trimmed
        .strip_prefix("https://github.com/")
        .or_else(|| trimmed.strip_prefix("http://github.com/"))
    else {
        return trimmed.to_owned();
    };
    let mut segments = rest.splitn(5, '/');
    let (Some(owner), Some(name), Some("blob"), Some(branch), Some(path)) = (
        segments.next(),
        segments.next(),
        segments.next(),
        segments.next(),
        segments.next(),
    ) else {
        return trimmed.to_owned();
    };
    format!("https://raw.githubusercontent.com/{owner}/{name}/{branch}/{path}")
}

async fn fetch(
    client: &reqwest::Client,
    url: &str,
    github_token: Option<&str>,
) -> Result<String, DomainError> {
    let response = send(client, url, github_token).await?;
    if !response.status().is_success() {
        return Err(DomainError::unavailable(format!(
            "egg catalog answered {}",
            response.status()
        )));
    }
    read_text(response).await
}

/// Fetch a document, treating 404 and 409 as absent.
async fn fetch_optional(
    client: &reqwest::Client,
    url: &str,
    github_token: Option<&str>,
) -> Result<Option<String>, DomainError> {
    let response = send(client, url, github_token).await?;
    let status = response.status();
    if matches!(status.as_u16(), 404 | 409) {
        return Ok(None);
    }
    if !status.is_success() {
        return Err(DomainError::unavailable(format!(
            "egg catalog answered {status}"
        )));
    }
    read_text(response).await.map(Some)
}

async fn send(
    client: &reqwest::Client,
    url: &str,
    github_token: Option<&str>,
) -> Result<reqwest::Response, DomainError> {
    let url = url.trim();
    if !(url.starts_with("http://") || url.starts_with("https://")) {
        return Err(DomainError::validation(
            "url",
            "must be an http or https URL",
        ));
    }
    let mut request = client
        .get(url)
        .header(reqwest::header::USER_AGENT, "leaf-panel");
    if url.starts_with("https://api.github.com/") {
        request = request.header(reqwest::header::ACCEPT, "application/vnd.github+json");
        if let Some(token) = github_token {
            request = request.bearer_auth(token);
        }
    }
    request
        .send()
        .await
        .map_err(|error| DomainError::unavailable(format!("egg catalog: {error}")))
}

async fn read_text(response: reqwest::Response) -> Result<String, DomainError> {
    response
        .text()
        .await
        .map_err(|error| DomainError::unavailable(format!("egg catalog: {error}")))
}

#[cfg(test)]
mod tests {
    use super::{
        HttpEggCatalogSource, candidate_paths, is_active_repository, parse_repositories,
        raw_document_url,
    };
    use domain_eggs::{DEFAULT_EGG_CATALOG_URL, EggCatalogSource};

    #[test]
    fn the_default_index_is_the_pelican_catalog() {
        let source = HttpEggCatalogSource::new(None);
        assert_eq!(
            source.default_index_url(),
            Some(DEFAULT_EGG_CATALOG_URL.to_owned())
        );
    }

    #[test]
    fn candidate_paths_keep_json_and_yaml_blobs_under_the_prefix() {
        let tree = serde_json::json!({
            "tree": [
                { "path": ".github/ISSUE_TEMPLATE/bug-report.yml", "type": "blob" },
                { "path": "bun/egg-bun.yaml", "type": "blob" },
                { "path": "bun/README.md", "type": "blob" },
                { "path": "bun", "type": "tree" },
                { "path": "nodejs/egg-node.json", "type": "blob" },
                { "path": "bun/sub/egg-extra.YML", "type": "blob" }
            ]
        })
        .to_string();

        assert_eq!(
            candidate_paths(&tree, None).expect("paths"),
            [
                "bun/egg-bun.yaml",
                "bun/sub/egg-extra.YML",
                "nodejs/egg-node.json"
            ]
        );
        assert_eq!(
            candidate_paths(&tree, Some("bun")).expect("paths"),
            ["bun/egg-bun.yaml", "bun/sub/egg-extra.YML"]
        );
    }

    #[test]
    fn organization_repositories_skip_archived_and_dot_repositories() {
        let document = serde_json::json!([
            { "name": ".github", "default_branch": "main", "archived": false },
            { "name": "eggs", "default_branch": "master", "archived": true },
            { "name": "generic", "default_branch": "main", "archived": false },
            { "name": "minecraft", "default_branch": "main", "archived": false }
        ])
        .to_string();
        let repositories: Vec<String> = parse_repositories(&document)
            .expect("repositories")
            .into_iter()
            .filter(is_active_repository)
            .map(|repository| repository.name)
            .collect();
        assert_eq!(repositories, ["generic", "minecraft"]);
    }

    #[test]
    fn github_blob_urls_become_raw_urls() {
        assert_eq!(
            raw_document_url(
                "https://github.com/pelican-eggs/generic/blob/main/nodejs/egg-node-js-generic.json"
            ),
            "https://raw.githubusercontent.com/pelican-eggs/generic/main/nodejs/egg-node-js-generic.json"
        );
        assert_eq!(
            raw_document_url("https://raw.example/egg.yaml"),
            "https://raw.example/egg.yaml"
        );
    }
}
