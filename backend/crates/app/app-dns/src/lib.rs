//! `DnsService`: `PowerDNS` servers, zones, records, reverse zones, DNS plans,
//!
//! The panel is the source of truth for the desired DNS state. Every mutation
//! of a zone is pushed to the configured `PowerDNS` backend before the service
//! answers, so a backend failure leaves the stored zone unchanged.

use std::net::Ipv4Addr;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use domain_networking::{
    ConnectivityResult, DnsBackend, DnsRecord, DnsRecordId, DnsServer, DnsServerId,
    DnsServerRepository, DnsZone, DnsZoneId, DnsZoneRepository, DomainForwarding,
    DomainForwardingId, DomainForwardingRepository, ForwardProtocol, IpPoolId, IpPoolRepository,
    RecordType, SecretCipher,
};
use domain_platform::{DnsPlan, DnsPlanId, DnsPlanRepository};
use domain_servers::{ServerOwner, ServerRepository};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{ServerId, UserId};

/// What a caller supplies to register a `PowerDNS` server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewDnsServer {
    /// The display name.
    pub name: String,
    /// The address.
    pub address: String,
    /// The database port.
    pub port: u16,
    /// The database name.
    pub database: String,
    /// The database username.
    pub username: String,
    /// The plaintext password, encrypted before storage.
    pub password: String,
}

/// What a caller supplies to add a forwarding entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewForwarding {
    /// The server the domain forwards to.
    pub server_id: ServerId,
    /// The forwarded domain.
    pub domain: String,
    /// The protocol.
    pub protocol: ForwardProtocol,
    /// The target port.
    pub port: u16,
    /// The target address.
    pub target: Ipv4Addr,
}

/// DNS use cases over the domain ports.
pub struct DnsService {
    servers: Arc<dyn DnsServerRepository>,
    zones: Arc<dyn DnsZoneRepository>,
    forwardings: Arc<dyn DomainForwardingRepository>,
    plans: Arc<dyn DnsPlanRepository>,
    pools: Arc<dyn IpPoolRepository>,
    machines: Arc<dyn ServerRepository>,
    backend: Arc<dyn DnsBackend>,
    cipher: Arc<dyn SecretCipher>,
}

impl DnsService {
    /// Build the service over its ports.
    #[expect(
        clippy::too_many_arguments,
        reason = "the DNS service composes every DNS port in one place"
    )]
    #[must_use]
    pub fn new(
        servers: Arc<dyn DnsServerRepository>,
        zones: Arc<dyn DnsZoneRepository>,
        forwardings: Arc<dyn DomainForwardingRepository>,
        plans: Arc<dyn DnsPlanRepository>,
        pools: Arc<dyn IpPoolRepository>,
        machines: Arc<dyn ServerRepository>,
        backend: Arc<dyn DnsBackend>,
        cipher: Arc<dyn SecretCipher>,
    ) -> Self {
        Self {
            servers,
            zones,
            forwardings,
            plans,
            pools,
            machines,
            backend,
            cipher,
        }
    }

    // --- `PowerDNS` servers --------------------------------------------------

    /// Register a `PowerDNS` server with its password encrypted.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for missing fields or an invalid
    /// address, and the cipher's failure.
    pub async fn register_server(&self, new: NewDnsServer) -> Result<DnsServer, DomainError> {
        let ciphertext = self.cipher.encrypt(&new.password)?;
        let server = DnsServer::new(
            DnsServerId::new(),
            new.name,
            &new.address,
            new.port,
            new.database,
            new.username,
            ciphertext,
        )?;
        self.servers.create(&server).await?;
        Ok(server)
    }

    /// Every registered `PowerDNS` server.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn list_servers(&self) -> Result<Vec<DnsServer>, DomainError> {
        self.servers.list().await
    }

    /// Remove a registered server.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown server.
    pub async fn delete_server(&self, id: DnsServerId) -> Result<(), DomainError> {
        self.servers
            .find_by_id(id)
            .await?
            .ok_or_else(|| DomainError::not_found("dns server"))?;
        self.servers.delete(id).await
    }

    /// Test connectivity and authentication of a server.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown server, and the
    /// backend's or cipher's failure.
    pub async fn test_server(&self, id: DnsServerId) -> Result<ConnectivityResult, DomainError> {
        let server = self
            .servers
            .find_by_id(id)
            .await?
            .ok_or_else(|| DomainError::not_found("dns server"))?;
        let password = self.cipher.decrypt(server.password_ciphertext())?;
        self.backend.probe(&server, &password).await
    }

    // --- Zones and records ---------------------------------------------------

    /// Create a DNS zone for a domain and push it to its server.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Conflict`] when no DNS server is registered, the
    /// user's plan zone cap is reached, or the domain already exists;
    /// [`DomainError::Validation`] for an invalid domain.
    pub async fn create_zone(
        &self,
        domain: String,
        owner: Option<UserId>,
        plan_id: Option<DnsPlanId>,
    ) -> Result<DnsZone, DomainError> {
        let servers = self.servers.list().await?;
        let Some(server) = servers.first() else {
            return Err(DomainError::conflict("no dns server is registered"));
        };
        let plan = self.resolve_plan(plan_id).await?;
        if let Some(plan) = &plan
            && let Some(owner) = owner
        {
            let current = self
                .zones
                .list()
                .await?
                .iter()
                .filter(|zone| zone.owner() == Some(owner))
                .count();
            plan.check_zone_cap(u32::try_from(current).unwrap_or(u32::MAX))?;
        }
        let normalized = domain.trim().trim_end_matches('.').to_ascii_lowercase();
        if self
            .zones
            .list()
            .await?
            .iter()
            .any(|zone| zone.domain().eq_ignore_ascii_case(&normalized))
        {
            return Err(DomainError::conflict("the dns zone already exists"));
        }
        let ttl = plan.as_ref().map_or(300, DnsPlan::default_ttl);
        let zone = DnsZone::new(DnsZoneId::new(), server.id(), &domain, owner, ttl)?;
        self.push_zone(server, &zone).await?;
        self.zones.create(&zone).await?;
        Ok(zone)
    }
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn list_zones(
        &self,
        actor: UserId,
        admin: bool,
    ) -> Result<Vec<DnsZone>, DomainError> {
        let zones = self.zones.list().await?;
        if admin {
            return Ok(zones);
        }
        Ok(zones
            .into_iter()
            .filter(|zone| zone.owner() == Some(actor))
            .collect())
    }

    /// Add a record to a zone and push the updated zone.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown zone,
    /// [`DomainError::Validation`] for an invalid record or a system record
    /// type, [`DomainError::Conflict`] for a duplicate record or a plan cap.
    pub async fn add_record(
        &self,
        zone_id: DnsZoneId,
        name: String,
        kind: RecordType,
        value: String,
        ttl: Option<u32>,
        plan_id: Option<DnsPlanId>,
    ) -> Result<DnsZone, DomainError> {
        let mut zone = self
            .zones
            .find_by_id(zone_id)
            .await?
            .ok_or_else(|| DomainError::not_found("dns zone"))?;
        let plan = self.resolve_plan(plan_id).await?;
        if let Some(plan) = &plan {
            plan.check_record_cap(u32::try_from(zone.records().len()).unwrap_or(u32::MAX))?;
            plan.check_domain_record_cap(u32::try_from(zone.records().len()).unwrap_or(u32::MAX))?;
        }
        let record = DnsRecord::new(
            DnsRecordId::new(),
            name,
            kind,
            value,
            ttl.unwrap_or_else(|| zone.ttl()),
        )?;
        zone.add_record(record)?;
        let server = self.server_for(zone.server_id()).await?;
        self.push_zone(&server, &zone).await?;
        self.zones.update(&zone).await?;
        Ok(zone)
    }

    /// Remove a record from a zone and push the updated zone.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown zone or record.
    pub async fn remove_record(
        &self,
        zone_id: DnsZoneId,
        record_id: DnsRecordId,
    ) -> Result<DnsZone, DomainError> {
        let mut zone = self
            .zones
            .find_by_id(zone_id)
            .await?
            .ok_or_else(|| DomainError::not_found("dns zone"))?;
        zone.remove_record(record_id)?;
        let server = self.server_for(zone.server_id()).await?;
        self.push_zone(&server, &zone).await?;
        self.zones.update(&zone).await?;
        Ok(zone)
    }

    /// Delete a zone from the panel and its server.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown zone, and the backend's
    /// failure.
    pub async fn delete_zone(&self, zone_id: DnsZoneId) -> Result<(), DomainError> {
        let zone = self
            .zones
            .find_by_id(zone_id)
            .await?
            .ok_or_else(|| DomainError::not_found("dns zone"))?;
        if let Ok(server) = self.server_for(zone.server_id()).await {
            let password = self.cipher.decrypt(server.password_ciphertext())?;
            self.backend.delete_zone(&server, &password, &zone).await?;
        }
        self.zones.delete(zone_id).await
    }

    // --- Reverse DNS ---------------------------------------------------------

    /// Enable reverse DNS for an IP pool, creating its reverse zone.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown pool,
    /// [`DomainError::Conflict`] when no DNS server is registered.
    pub async fn enable_reverse_dns(
        &self,
        pool_id: IpPoolId,
        ttl: u32,
    ) -> Result<DnsZone, DomainError> {
        let mut pool = self
            .pools
            .find_by_id(pool_id)
            .await?
            .ok_or_else(|| DomainError::not_found("ip pool"))?;
        let servers = self.servers.list().await?;
        let Some(server) = servers.first() else {
            return Err(DomainError::conflict("no dns server is registered"));
        };
        let zone_name =
            domain_networking::reverse_zone_name(pool.cidr().network(), pool.cidr().prefix());
        if let Some(existing) = self
            .zones
            .list()
            .await?
            .into_iter()
            .find(|zone| zone.domain() == zone_name)
        {
            pool.set_reverse_dns(true);
            self.pools.update(&pool).await?;
            return Ok(existing);
        }
        let zone = DnsZone::reverse_for_pool(DnsZoneId::new(), server.id(), &pool, ttl)?;
        self.push_zone(server, &zone).await?;
        self.zones.create(&zone).await?;
        pool.set_reverse_dns(true);
        self.pools.update(&pool).await?;
        Ok(zone)
    }

    /// Set the PTR name for an address in a pool, keeping the reverse zone in
    /// sync when reverse DNS is enabled.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown pool or address, and
    /// [`DomainError::Validation`] for a blank name.
    pub async fn set_ptr(
        &self,
        pool_id: IpPoolId,
        address: Ipv4Addr,
        ptr: String,
    ) -> Result<domain_networking::IpPool, DomainError> {
        let mut pool = self
            .pools
            .find_by_id(pool_id)
            .await?
            .ok_or_else(|| DomainError::not_found("ip pool"))?;
        pool.set_ptr(address, ptr.clone())?;
        self.pools.update(&pool).await?;

        if pool.reverse_dns_enabled()
            && let Some(zone) = self
                .zones
                .list()
                .await?
                .into_iter()
                .find(|zone| zone.is_reverse() && zone.covers(address))
        {
            let mut updated = zone.clone();
            updated.sync_ptr(address, &ptr)?;
            let server = self.server_for(updated.server_id()).await?;
            self.push_zone(&server, &updated).await?;
            self.zones.update(&updated).await?;
        }
        Ok(pool)
    }

    // --- DNS plans -----------------------------------------------------------

    /// Create a DNS plan, refusing when no `PowerDNS` server is registered.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Conflict`] when no server is registered or the
    /// name is taken, and [`DomainError::Validation`] for invalid fields.
    pub async fn create_plan(
        &self,
        name: String,
        max_zones: u32,
        max_records_per_domain: u32,
        default_ttl: u32,
    ) -> Result<DnsPlan, DomainError> {
        let servers = self.servers.list().await?;
        let Some(server) = servers.first() else {
            return Err(DomainError::conflict("no dns server is registered"));
        };
        if self
            .plans
            .list()
            .await?
            .iter()
            .any(|plan| plan.name().eq_ignore_ascii_case(&name))
        {
            return Err(DomainError::conflict("a dns plan with this name exists"));
        }
        let plan = DnsPlan::configure(
            DnsPlanId::new(),
            name,
            max_zones,
            max_records_per_domain,
            default_ttl,
            server.id().as_uuid(),
        )?;
        self.plans.create(&plan).await?;
        Ok(plan)
    }

    /// Every DNS plan.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn list_plans(&self) -> Result<Vec<DnsPlan>, DomainError> {
        self.plans.list().await
    }

    // --- Domain forwarding ---------------------------------------------------

    /// Add a forwarding entry from a domain to a server's address and port.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown server,
    /// [`DomainError::Conflict`] for a duplicate domain and port on the node,
    /// and [`DomainError::Validation`] for invalid fields.
    pub async fn add_forwarding(
        &self,
        actor: UserId,
        admin: bool,
        new: NewForwarding,
        now: jiff::Timestamp,
    ) -> Result<DomainForwarding, DomainError> {
        let server = self
            .machines
            .find_by_id(new.server_id)
            .await?
            .ok_or_else(|| DomainError::not_found("server"))?;
        if !admin && server.owner() != ServerOwner::User(actor) {
            return Err(DomainError::not_found("server"));
        }
        let node = server.node_id();
        for existing in self.forwardings.list_by_node(node).await? {
            if existing.collides_with(node, new.domain.trim(), new.port) {
                return Err(DomainError::conflict(
                    "the domain and port are already forwarded on this node",
                ));
            }
        }
        let entry = DomainForwarding::new(
            DomainForwardingId::new(),
            node,
            new.server_id,
            &new.domain,
            new.protocol,
            new.port,
            std::net::IpAddr::V4(new.target),
            now,
        )?;
        self.forwardings.create(&entry).await?;
        Ok(entry)
    }

    /// Forwarding entries visible to a caller.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn list_forwardings(
        &self,
        actor: UserId,
        admin: bool,
    ) -> Result<Vec<DomainForwarding>, DomainError> {
        let entries = self.forwardings.list().await?;
        if admin {
            return Ok(entries);
        }
        let mut visible = Vec::new();
        for entry in entries {
            if let Some(server) = self.machines.find_by_id(entry.server_id()).await?
                && server.owner() == ServerOwner::User(actor)
            {
                visible.push(entry);
            }
        }
        Ok(visible)
    }

    /// Remove a forwarding entry.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown entry or one the actor
    /// may not see.
    pub async fn remove_forwarding(
        &self,
        actor: UserId,
        admin: bool,
        id: DomainForwardingId,
    ) -> Result<(), DomainError> {
        let entry = self
            .forwardings
            .find_by_id(id)
            .await?
            .ok_or_else(|| DomainError::not_found("domain forwarding"))?;
        if !admin {
            let server = self
                .machines
                .find_by_id(entry.server_id())
                .await?
                .ok_or_else(|| DomainError::not_found("domain forwarding"))?;
            if server.owner() != ServerOwner::User(actor) {
                return Err(DomainError::not_found("domain forwarding"));
            }
        }
        self.forwardings.delete(id).await
    }

    // --- Helpers -------------------------------------------------------------

    async fn server_for(&self, id: DnsServerId) -> Result<DnsServer, DomainError> {
        self.servers
            .find_by_id(id)
            .await?
            .ok_or_else(|| DomainError::not_found("dns server"))
    }

    async fn push_zone(&self, server: &DnsServer, zone: &DnsZone) -> Result<(), DomainError> {
        let password = self.cipher.decrypt(server.password_ciphertext())?;
        self.backend.push_zone(server, &password, zone).await
    }

    async fn resolve_plan(
        &self,
        plan_id: Option<DnsPlanId>,
    ) -> Result<Option<DnsPlan>, DomainError> {
        let plans = self.plans.list().await?;
        if let Some(id) = plan_id {
            return plans
                .into_iter()
                .find(|plan| plan.id() == id)
                .map(Some)
                .ok_or_else(|| DomainError::not_found("dns plan"));
        }
        Ok(plans.into_iter().next())
    }
}

/// A development backend that keeps zones in memory without a `PowerDNS` server.
#[derive(Debug, Default)]
pub struct LocalDnsBackend {
    zones: Mutex<Vec<(DnsServerId, DnsZone)>>,
}

impl LocalDnsBackend {
    fn lock(&self) -> MutexGuard<'_, Vec<(DnsServerId, DnsZone)>> {
        self.zones.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[async_trait::async_trait]
impl DnsBackend for LocalDnsBackend {
    async fn probe(
        &self,
        _server: &DnsServer,
        password: &str,
    ) -> Result<ConnectivityResult, DomainError> {
        Ok(ConnectivityResult {
            reachable: true,
            authenticated: !password.is_empty(),
            detail: "local zone store".to_owned(),
        })
    }

    async fn push_zone(
        &self,
        server: &DnsServer,
        _password: &str,
        zone: &DnsZone,
    ) -> Result<(), DomainError> {
        let mut zones = self.lock();
        zones.retain(|(server_id, stored)| {
            !(*server_id == server.id() && stored.domain() == zone.domain())
        });
        zones.push((server.id(), zone.clone()));
        Ok(())
    }

    async fn delete_zone(
        &self,
        server: &DnsServer,
        _password: &str,
        zone: &DnsZone,
    ) -> Result<(), DomainError> {
        self.lock().retain(|(server_id, stored)| {
            !(*server_id == server.id() && stored.domain() == zone.domain())
        });
        Ok(())
    }
}

/// A `PowerDNS` authoritative HTTP API adapter.
pub struct PowerDnsHttpBackend {
    client: reqwest::Client,
}

impl Default for PowerDnsHttpBackend {
    fn default() -> Self {
        Self {
            client: reqwest::Client::new(),
        }
    }
}

impl PowerDnsHttpBackend {
    fn base(server: &DnsServer) -> String {
        format!("http://{}:{}", server.address(), server.port())
    }
}

/// Select the DNS backend for a deployment.
///
/// `Some("local")` selects the in-memory development store; every other value,
/// including `None`, selects the `PowerDNS` HTTP adapter the panel runs
/// against in production.
#[must_use]
pub fn select_backend(mode: Option<&str>) -> Arc<dyn DnsBackend> {
    match mode {
        Some("local") => Arc::new(LocalDnsBackend::default()),
        _ => Arc::new(PowerDnsHttpBackend::default()),
    }
}

#[async_trait::async_trait]
impl DnsBackend for PowerDnsHttpBackend {
    async fn probe(
        &self,
        server: &DnsServer,
        password: &str,
    ) -> Result<ConnectivityResult, DomainError> {
        let response = self
            .client
            .get(format!("{}/api/v1/servers/localhost", Self::base(server)))
            .header("X-API-Key", password)
            .send()
            .await;
        match response {
            Ok(response) => {
                let reachable = true;
                let authenticated = response.status().is_success();
                Ok(ConnectivityResult {
                    reachable,
                    authenticated,
                    detail: format!("HTTP {}", response.status()),
                })
            }
            Err(error) => Ok(ConnectivityResult {
                reachable: false,
                authenticated: false,
                detail: error.to_string(),
            }),
        }
    }

    async fn push_zone(
        &self,
        server: &DnsServer,
        password: &str,
        zone: &DnsZone,
    ) -> Result<(), DomainError> {
        let zone_name = format!("{}.", zone.domain());
        let zone_url = format!(
            "{}/api/v1/servers/localhost/zones/{zone_name}",
            Self::base(server)
        );

        // Create the zone when it does not exist yet; PowerDNS answers 404 to
        // a PATCH on a missing zone.
        let existing = self
            .client
            .get(&zone_url)
            .header("X-API-Key", password)
            .send()
            .await
            .map_err(|error| DomainError::unavailable(format!("powerdns: {error}")))?;
        let existing_rrsets: Vec<serde_json::Value> =
            if existing.status() == reqwest::StatusCode::NOT_FOUND {
                let create = serde_json::json!({
                    "name": zone_name,
                    "kind": "Native",
                    "nameservers": [format!("ns1.{}.", zone.domain())],
                });
                let response = self
                    .client
                    .post(format!(
                        "{}/api/v1/servers/localhost/zones",
                        Self::base(server)
                    ))
                    .header("X-API-Key", password)
                    .json(&create)
                    .send()
                    .await
                    .map_err(|error| DomainError::unavailable(format!("powerdns: {error}")))?;
                if !response.status().is_success() {
                    return Err(DomainError::unavailable(format!(
                        "powerdns answered {} creating the zone",
                        response.status()
                    )));
                }
                Vec::new()
            } else if existing.status().is_success() {
                existing
                    .json::<serde_json::Value>()
                    .await
                    .ok()
                    .and_then(|value| value.get("rrsets").cloned())
                    .and_then(|value| value.as_array().cloned())
                    .unwrap_or_default()
            } else {
                return Err(DomainError::unavailable(format!(
                    "powerdns answered {} reading the zone",
                    existing.status()
                )));
            };

        let desired = zone_rrsets(zone);
        let mut rrsets = desired.clone();
        for existing in &existing_rrsets {
            let name = existing
                .get("name")
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default();
            let kind = existing
                .get("type")
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default();
            let kept = desired.iter().any(|wanted| {
                wanted.get("name").and_then(serde_json::Value::as_str) == Some(name)
                    && wanted.get("type").and_then(serde_json::Value::as_str) == Some(kind)
            });
            if !kept && kind != "NS" && kind != "SOA" {
                rrsets.push(serde_json::json!({
                    "name": name,
                    "type": kind,
                    "changetype": "DELETE",
                    "records": [],
                }));
            }
        }

        let body = serde_json::json!({ "rrsets": rrsets });
        let response = self
            .client
            .patch(&zone_url)
            .header("X-API-Key", password)
            .json(&body)
            .send()
            .await
            .map_err(|error| DomainError::unavailable(format!("powerdns: {error}")))?;
        if !response.status().is_success() {
            return Err(DomainError::unavailable(format!(
                "powerdns answered {}",
                response.status()
            )));
        }
        Ok(())
    }

    async fn delete_zone(
        &self,
        server: &DnsServer,
        password: &str,
        zone: &DnsZone,
    ) -> Result<(), DomainError> {
        let response = self
            .client
            .delete(format!(
                "{}/api/v1/servers/localhost/zones/{}.",
                Self::base(server),
                zone.domain()
            ))
            .header("X-API-Key", password)
            .send()
            .await
            .map_err(|error| DomainError::unavailable(format!("powerdns: {error}")))?;
        if !response.status().is_success() && response.status() != reqwest::StatusCode::NOT_FOUND {
            return Err(DomainError::unavailable(format!(
                "powerdns answered {}",
                response.status()
            )));
        }
        Ok(())
    }
}

/// Group a zone's records into `PowerDNS` `RRsets`: one entry per `(name, type)`,
/// so several records sharing a name and type are sent together instead of
/// overwriting each other.
fn zone_rrsets(zone: &DnsZone) -> Vec<serde_json::Value> {
    let mut groups: Vec<(String, String, u32, Vec<serde_json::Value>)> = Vec::new();
    for record in zone.records() {
        let name = if record.name() == "@" {
            format!("{}.", zone.domain())
        } else {
            format!("{}.{}.", record.name(), zone.domain())
        };
        let kind = record.kind().as_str().to_owned();
        let content = serde_json::json!({ "content": record.value(), "disabled": false });
        if let Some((_, _, _, records)) = groups
            .iter_mut()
            .find(|(group_name, group_kind, _, _)| group_name == &name && group_kind == &kind)
        {
            records.push(content);
        } else {
            groups.push((name, kind, record.ttl(), vec![content]));
        }
    }
    groups
        .into_iter()
        .map(|(name, kind, ttl, records)| {
            serde_json::json!({
                "name": name,
                "type": kind,
                "ttl": ttl,
                "changetype": "REPLACE",
                "records": records,
            })
        })
        .collect()
}

/// A [`SecretCipher`] for tests: reverses the bytes, so the stored value is
/// never the plaintext while still round-tripping.
#[derive(Debug, Default)]
pub struct ReverseCipher;

impl SecretCipher for ReverseCipher {
    fn encrypt(&self, plaintext: &str) -> Result<String, DomainError> {
        Ok(plaintext.chars().rev().collect())
    }

    fn decrypt(&self, ciphertext: &str) -> Result<String, DomainError> {
        Ok(ciphertext.chars().rev().collect())
    }
}
#[cfg(test)]
mod rrset_tests {
    use super::*;

    #[test]
    fn records_sharing_a_name_and_type_land_in_one_rrset() {
        let mut zone = DnsZone::new(
            DnsZoneId::new(),
            DnsServerId::new(),
            "example.com",
            None,
            300,
        )
        .expect("a valid zone");
        zone.add_record(
            DnsRecord::new(
                DnsRecordId::new(),
                "www".to_owned(),
                RecordType::A,
                "192.0.2.1".to_owned(),
                300,
            )
            .expect("record one"),
        )
        .expect("stored");
        zone.add_record(
            DnsRecord::new(
                DnsRecordId::new(),
                "www".to_owned(),
                RecordType::A,
                "192.0.2.2".to_owned(),
                300,
            )
            .expect("record two"),
        )
        .expect("stored");
        zone.add_record(
            DnsRecord::new(
                DnsRecordId::new(),
                "@".to_owned(),
                RecordType::Mx,
                "10 mail.example.com".to_owned(),
                600,
            )
            .expect("mx record"),
        )
        .expect("stored");

        let rrsets = zone_rrsets(&zone);
        let www = rrsets
            .iter()
            .find(|rrset| rrset["name"] == "www.example.com.")
            .expect("the www rrset");
        assert_eq!(www["type"], "A");
        assert_eq!(www["records"].as_array().expect("records").len(), 2);
        let www_count = rrsets
            .iter()
            .filter(|rrset| rrset["name"] == "www.example.com.")
            .count();
        assert_eq!(www_count, 1, "one rrset per name and type: {rrsets:?}");
    }
}
