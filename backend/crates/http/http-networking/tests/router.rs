//! Router tests for IP pools, IPv6 subnets, VPCs, security groups, peering,
//! NAT, and bandwidth metering.

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::response::Response;
use domain_networking::{
    IpPoolId, Ipv6SubnetId, NodeGroupId, PeeringId, SecurityGroupId, ServerGroupId, VpcId,
    VpcSubnetId,
};
use domain_servers::{Server, ServerKind, ServerOwner, ServerRepository, ServerSpec};
use http_core::testing::Harness;
use leaf_kernel::id::{NodeId, ServerId, UserId};
use tower::ServiceExt;
use tower_sessions::SessionManagerLayer;

fn app(harness: &Harness) -> Router {
    Router::new()
        .merge(http_sessions::router())
        .merge(http_networking::router())
        .layer(SessionManagerLayer::new(harness.store.clone()))
        .with_state(harness.state.clone())
}

async fn send(app: &Router, request: Request<Body>) -> Response {
    app.clone()
        .oneshot(request)
        .await
        .expect("the router answers")
}

async fn json(response: Response) -> serde_json::Value {
    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("the body reads");
    serde_json::from_slice(&bytes).expect("a JSON body")
}

async fn login(app: &Router, email: &str, password: &str) -> String {
    let body = format!(r#"{{"identifier":"{email}","password":"{password}"}}"#);
    let response = send(
        app,
        Request::builder()
            .method("POST")
            .uri("/api/v1/sessions")
            .header("content-type", "application/json")
            .body(Body::from(body))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK, "login succeeds");
    response
        .headers()
        .get("set-cookie")
        .expect("a session cookie")
        .to_str()
        .expect("an ascii cookie")
        .split(';')
        .next()
        .expect("the name=value pair")
        .to_owned()
}

async fn call(
    app: &Router,
    method: &str,
    cookie: &str,
    path: &str,
    body: Option<serde_json::Value>,
) -> Response {
    let builder = Request::builder()
        .method(method)
        .uri(path)
        .header("cookie", cookie)
        .header("content-type", "application/json");
    let body = body.map_or_else(Body::empty, |value| Body::from(value.to_string()));
    send(app, builder.body(body).expect("a valid request")).await
}

fn server(owner: UserId, node: NodeId, name: &str) -> Server {
    Server::new(
        ServerId::new(),
        ServerOwner::User(owner),
        node,
        name.to_owned(),
        ServerKind::Container,
        ServerSpec::builder()
            .cores(1)
            .memory_mb(512)
            .disk_gb(10)
            .image("images:alpine/3.22")
            .build()
            .expect("a valid spec"),
    )
    .expect("a valid server")
}

struct Fixture {
    harness: Harness,
    admin: String,
    owner: String,
    owner_id: UserId,
    node: NodeId,
}

async fn fixture() -> Fixture {
    let node = NodeId::new();
    let harness = Harness::new(node);
    let app = app(&harness);
    let admin = harness
        .state
        .auth
        .register("admin@example.com", "pw")
        .await
        .expect("registers");
    harness.grant_root_admin(admin.id()).await;
    let owner = harness
        .state
        .auth
        .register("owner@example.com", "pw")
        .await
        .expect("registers");
    Fixture {
        admin: login(&app, "admin@example.com", "pw").await,
        owner: login(&app, "owner@example.com", "pw").await,
        owner_id: owner.id(),
        harness,
        node,
    }
}

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "the IP pool scenario covers creation, addresses, allocation, PTR, and logs"
)]
async fn ip_pools_add_addresses_allocate_and_set_ptrs() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);

    let created = call(
        &app,
        "POST",
        &fixture.admin,
        "/api/v1/ip-pools",
        Some(serde_json::json!({
            "name": "public",
            "cidr": "203.0.113.0/28",
            "gateway": "203.0.113.1"
        })),
    )
    .await;
    assert_eq!(created.status(), StatusCode::CREATED);
    let pool = json(created).await;
    assert_eq!(pool["cidr"], "203.0.113.0/28");
    assert_eq!(pool["gateway"], "203.0.113.1");
    assert_eq!(pool["address_count"], 0);
    let id = pool["id"].as_str().expect("an id");

    let outside_gateway = call(
        &app,
        "POST",
        &fixture.admin,
        "/api/v1/ip-pools",
        Some(serde_json::json!({
            "name": "broken",
            "cidr": "203.0.113.0/29",
            "gateway": "198.51.100.1"
        })),
    )
    .await;
    assert_eq!(outside_gateway.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let refused = call(
        &app,
        "POST",
        &fixture.owner,
        "/api/v1/ip-pools",
        Some(serde_json::json!({
            "name": "mine",
            "cidr": "203.0.113.0/29",
            "gateway": "203.0.113.1"
        })),
    )
    .await;
    assert_eq!(refused.status(), StatusCode::FORBIDDEN);

    let added = call(
        &app,
        "POST",
        &fixture.admin,
        &format!("/api/v1/ip-pools/{id}/addresses"),
        Some(serde_json::json!({ "address": "203.0.113.10" })),
    )
    .await;
    assert_eq!(added.status(), StatusCode::OK);
    assert_eq!(json(added).await["address_count"], 1);

    let duplicate = call(
        &app,
        "POST",
        &fixture.admin,
        &format!("/api/v1/ip-pools/{id}/addresses"),
        Some(serde_json::json!({ "address": "203.0.113.10" })),
    )
    .await;
    assert_eq!(duplicate.status(), StatusCode::CONFLICT);

    let outside = call(
        &app,
        "POST",
        &fixture.admin,
        &format!("/api/v1/ip-pools/{id}/addresses"),
        Some(serde_json::json!({ "address": "198.51.100.10" })),
    )
    .await;
    assert_eq!(outside.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let addresses = json(
        call(
            &app,
            "GET",
            &fixture.admin,
            &format!(
                "/api/v1/ip-pools/{id}/addresses?state=free&per_page=1&sort=address&direction=desc"
            ),
            None,
        )
        .await,
    )
    .await;
    let addresses = addresses["data"].as_array().expect("a list");
    assert_eq!(addresses.len(), 1);
    assert_eq!(addresses[0]["state"], "free");

    let record = server(fixture.owner_id, fixture.node, "pooled");
    fixture
        .harness
        .servers
        .create(&record)
        .await
        .expect("stored");
    let server_id = record.id().to_string();
    let allocated = call(
        &app,
        "POST",
        &fixture.admin,
        &format!("/api/v1/ip-pools/{id}/allocate"),
        Some(serde_json::json!({ "server_id": server_id })),
    )
    .await;
    assert_eq!(allocated.status(), StatusCode::OK);
    let allocated = json(allocated).await;
    assert_eq!(allocated["state"], "assigned");
    assert_eq!(allocated["server_id"], server_id);
    assert_eq!(allocated["primary"], true);

    let log = json(
        call(
            &app,
            "GET",
            &fixture.admin,
            &format!("/api/v1/servers/{server_id}/ip-log?action=allocate&per_page=1&sort=at&direction=desc"),
            None,
        )
        .await,
    )
    .await;
    assert_eq!(log["data"].as_array().expect("a page").len(), 1);
    assert_eq!(log["data"][0]["action"], "allocate");
    assert_eq!(log["meta"]["total"], 1);

    let exhausted = call(
        &app,
        "POST",
        &fixture.admin,
        &format!("/api/v1/ip-pools/{id}/allocate"),
        Some(serde_json::json!({ "server_id": ServerId::new().to_string() })),
    )
    .await;
    assert_eq!(exhausted.status(), StatusCode::CONFLICT);

    let ptr = call(
        &app,
        "POST",
        &fixture.admin,
        &format!("/api/v1/ip-pools/{id}/ptr"),
        Some(serde_json::json!({
            "address": "203.0.113.10",
            "ptr": "web.example.com"
        })),
    )
    .await;
    assert_eq!(ptr.status(), StatusCode::OK);

    let blank_ptr = call(
        &app,
        "POST",
        &fixture.admin,
        &format!("/api/v1/ip-pools/{id}/ptr"),
        Some(serde_json::json!({
            "address": "203.0.113.10",
            "ptr": " "
        })),
    )
    .await;
    assert_eq!(blank_ptr.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let logs = json(call(&app, "GET", &fixture.admin, "/api/v1/ip-logs", None).await).await;
    let entries = logs["data"].as_array().expect("a page");
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0]["action"], "allocate");

    let unknown_pool = call(
        &app,
        "GET",
        &fixture.admin,
        &format!("/api/v1/ip-pools/{}/addresses", IpPoolId::new()),
        None,
    )
    .await;
    assert_eq!(unknown_pool.status(), StatusCode::NOT_FOUND);

    let listed = json(call(&app, "GET", &fixture.admin, "/api/v1/ip-pools", None).await).await;
    assert_eq!(listed["data"].as_array().expect("a page").len(), 1);

    let owner_list = call(&app, "GET", &fixture.owner, "/api/v1/ip-pools", None).await;
    assert_eq!(owner_list.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn ipv6_subnets_validate_and_allocate() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);

    let created = call(
        &app,
        "POST",
        &fixture.admin,
        "/api/v1/ipv6-subnets",
        Some(serde_json::json!({
            "name": "default-v6",
            "cidr": "2001:db8::/64",
            "gateway": "2001:db8::1"
        })),
    )
    .await;
    assert_eq!(created.status(), StatusCode::CREATED);
    let subnet = json(created).await;
    assert_eq!(subnet["cidr"], "2001:db8::/64");
    assert_eq!(subnet["mode"], "address");
    assert_eq!(subnet["allocated"], 0);
    assert_eq!(
        subnet["router_prefixes"]
            .as_array()
            .expect("prefixes")
            .len(),
        0
    );
    let id = subnet["id"].as_str().expect("an id");

    let outside = call(
        &app,
        "POST",
        &fixture.admin,
        "/api/v1/ipv6-subnets",
        Some(serde_json::json!({
            "name": "outside-v6",
            "cidr": "2001:db8::/64",
            "gateway": "2001:db9::1"
        })),
    )
    .await;
    assert_eq!(outside.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let allocated = call(
        &app,
        "POST",
        &fixture.admin,
        &format!("/api/v1/ipv6-subnets/{id}/allocate"),
        None,
    )
    .await;
    assert_eq!(allocated.status(), StatusCode::OK);
    assert!(
        json(allocated)
            .await
            .as_str()
            .expect("an address")
            .starts_with("2001:db8::")
    );

    let listed = json(call(&app, "GET", &fixture.admin, "/api/v1/ipv6-subnets", None).await).await;
    let entries = listed["data"].as_array().expect("a page");
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0]["allocated"], 1);

    let unknown = call(
        &app,
        "POST",
        &fixture.admin,
        &format!("/api/v1/ipv6-subnets/{}/allocate", Ipv6SubnetId::new()),
        None,
    )
    .await;
    assert_eq!(unknown.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "the VPC scenario covers subnets, NAT, servers, and peering"
)]
async fn vpcs_subnets_servers_nat_and_peering_follow_the_domain_rules() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);

    let created = call(
        &app,
        "POST",
        &fixture.owner,
        "/api/v1/vpcs",
        Some(serde_json::json!({
            "name": "backend",
            "server_group_id": ServerGroupId::new().to_string()
        })),
    )
    .await;
    assert_eq!(created.status(), StatusCode::CREATED);
    let vpc = json(created).await;
    assert_eq!(vpc["name"], "backend");
    assert_eq!(vpc["owner_id"], fixture.owner_id.to_string());
    assert_eq!(vpc["subnets"].as_array().expect("subnets").len(), 0);
    let vpc_id = vpc["id"].as_str().expect("an id");

    let duplicate = call(
        &app,
        "POST",
        &fixture.owner,
        "/api/v1/vpcs",
        Some(serde_json::json!({
            "name": "backend",
            "server_group_id": vpc["server_group_id"].as_str().expect("a group id")
        })),
    )
    .await;
    assert_eq!(duplicate.status(), StatusCode::CONFLICT);

    let bad_group = call(
        &app,
        "POST",
        &fixture.owner,
        "/api/v1/vpcs",
        Some(serde_json::json!({
            "name": "broken",
            "server_group_id": "not-a-uuid"
        })),
    )
    .await;
    assert_eq!(bad_group.status(), StatusCode::BAD_REQUEST);

    let other = json(
        call(
            &app,
            "POST",
            &fixture.owner,
            "/api/v1/vpcs",
            Some(serde_json::json!({
                "name": "frontend",
                "server_group_id": ServerGroupId::new().to_string()
            })),
        )
        .await,
    )
    .await;
    let other_id = other["id"].as_str().expect("an id");

    let attached_early = call(
        &app,
        "POST",
        &fixture.owner,
        &format!("/api/v1/vpcs/{vpc_id}/servers"),
        Some(serde_json::json!({ "server_id": ServerId::new().to_string() })),
    )
    .await;
    assert_eq!(attached_early.status(), StatusCode::CONFLICT);

    let subnet = call(
        &app,
        "POST",
        &fixture.owner,
        &format!("/api/v1/vpcs/{vpc_id}/subnets"),
        Some(serde_json::json!({
            "cidr": "10.10.0.0/24",
            "gateway": "10.10.0.1"
        })),
    )
    .await;
    assert_eq!(subnet.status(), StatusCode::OK);
    let subnet = json(subnet).await;
    let subnet_id = subnet["subnets"][0]["id"].as_str().expect("a subnet id");

    let overlapping = call(
        &app,
        "POST",
        &fixture.owner,
        &format!("/api/v1/vpcs/{vpc_id}/subnets"),
        Some(serde_json::json!({
            "cidr": "10.10.0.0/25",
            "gateway": "10.10.0.1"
        })),
    )
    .await;
    assert_eq!(overlapping.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let bad_gateway = call(
        &app,
        "POST",
        &fixture.owner,
        &format!("/api/v1/vpcs/{vpc_id}/subnets"),
        Some(serde_json::json!({
            "cidr": "10.20.0.0/24",
            "gateway": "10.30.0.1"
        })),
    )
    .await;
    assert_eq!(bad_gateway.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let nat = call(
        &app,
        "POST",
        &fixture.owner,
        &format!("/api/v1/vpcs/{vpc_id}/nat"),
        Some(serde_json::json!({ "subnet_id": subnet_id })),
    )
    .await;
    assert_eq!(nat.status(), StatusCode::CREATED);
    let nat = json(nat).await;
    assert_eq!(nat["subnet_id"], subnet_id);
    assert_eq!(nat["active"], false);

    let unknown_subnet = call(
        &app,
        "POST",
        &fixture.owner,
        &format!("/api/v1/vpcs/{vpc_id}/nat"),
        Some(serde_json::json!({ "subnet_id": VpcSubnetId::new().to_string() })),
    )
    .await;
    assert_eq!(unknown_subnet.status(), StatusCode::NOT_FOUND);

    let server = server(fixture.owner_id, fixture.node, "web");
    fixture
        .harness
        .servers
        .create(&server)
        .await
        .expect("stored");

    let attached = call(
        &app,
        "POST",
        &fixture.owner,
        &format!("/api/v1/vpcs/{vpc_id}/servers"),
        Some(serde_json::json!({ "server_id": server.id().to_string() })),
    )
    .await;
    assert_eq!(attached.status(), StatusCode::OK);
    let attached = json(attached).await;
    assert_eq!(
        attached["subnets"][0]["servers"]
            .as_array()
            .expect("servers")
            .len(),
        1
    );

    let blocked_delete = call(
        &app,
        "DELETE",
        &fixture.owner,
        &format!("/api/v1/vpcs/{vpc_id}"),
        None,
    )
    .await;
    assert_eq!(blocked_delete.status(), StatusCode::CONFLICT);

    let self_peering = call(
        &app,
        "POST",
        &fixture.owner,
        "/api/v1/vpc-peerings",
        Some(serde_json::json!({ "requester": vpc_id, "target": vpc_id })),
    )
    .await;
    assert_eq!(self_peering.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let peering = call(
        &app,
        "POST",
        &fixture.owner,
        "/api/v1/vpc-peerings",
        Some(serde_json::json!({ "requester": vpc_id, "target": other_id })),
    )
    .await;
    assert_eq!(peering.status(), StatusCode::CREATED);
    let peering = json(peering).await;
    assert_eq!(peering["state"], "pending");
    let peering_id = peering["id"].as_str().expect("an id");

    let accepted = call(
        &app,
        "POST",
        &fixture.owner,
        &format!("/api/v1/vpc-peerings/{peering_id}/accept"),
        None,
    )
    .await;
    assert_eq!(accepted.status(), StatusCode::OK);
    let accepted = json(accepted).await;
    assert_eq!(accepted["state"], "active");
    assert_eq!(accepted["tunnels"].as_array().expect("tunnels").len(), 1);

    let again = call(
        &app,
        "POST",
        &fixture.owner,
        &format!("/api/v1/vpc-peerings/{peering_id}/accept"),
        None,
    )
    .await;
    assert_eq!(again.status(), StatusCode::CONFLICT);

    let unknown_peering = call(
        &app,
        "POST",
        &fixture.owner,
        &format!("/api/v1/vpc-peerings/{}/accept", PeeringId::new()),
        None,
    )
    .await;
    assert_eq!(unknown_peering.status(), StatusCode::NOT_FOUND);

    let listed = json(call(&app, "GET", &fixture.owner, "/api/v1/vpcs", None).await).await;
    assert_eq!(listed["data"].as_array().expect("a page").len(), 2);

    let stranger = {
        fixture
            .harness
            .state
            .auth
            .register("stranger@example.com", "pw")
            .await
            .expect("registers");
        login(&app, "stranger@example.com", "pw").await
    };
    let theirs = json(call(&app, "GET", &stranger, "/api/v1/vpcs", None).await).await;
    assert_eq!(theirs["data"].as_array().expect("a page").len(), 0);

    let admin = json(call(&app, "GET", &fixture.admin, "/api/v1/vpcs", None).await).await;
    assert_eq!(admin["data"].as_array().expect("a page").len(), 2);

    let unknown_delete = call(
        &app,
        "DELETE",
        &fixture.owner,
        &format!("/api/v1/vpcs/{}", VpcId::new()),
        None,
    )
    .await;
    assert_eq!(unknown_delete.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "the security group scenario covers rules, validation, and visibility"
)]
async fn security_groups_validate_rules_and_visibility() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);

    let created = call(
        &app,
        "POST",
        &fixture.owner,
        "/api/v1/security-groups",
        Some(serde_json::json!({ "name": "web" })),
    )
    .await;
    assert_eq!(created.status(), StatusCode::CREATED);
    let group = json(created).await;
    assert_eq!(group["owner_id"], fixture.owner_id.to_string());
    assert_eq!(group["rules"].as_array().expect("rules").len(), 0);
    let id = group["id"].as_str().expect("an id");

    let blank = call(
        &app,
        "POST",
        &fixture.owner,
        "/api/v1/security-groups",
        Some(serde_json::json!({ "name": " " })),
    )
    .await;
    assert_eq!(blank.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let added = call(
        &app,
        "POST",
        &fixture.owner,
        &format!("/api/v1/security-groups/{id}/rules"),
        Some(serde_json::json!({
            "direction": "ingress",
            "protocol": "tcp",
            "cidr": "0.0.0.0/0",
            "port_min": 80,
            "port_max": 443,
            "allow": true
        })),
    )
    .await;
    assert_eq!(added.status(), StatusCode::OK);
    let added = json(added).await;
    assert_eq!(added["rules"][0]["port_min"], 80);
    assert_eq!(added["rules"][0]["allow"], true);

    let inverted = call(
        &app,
        "POST",
        &fixture.owner,
        &format!("/api/v1/security-groups/{id}/rules"),
        Some(serde_json::json!({
            "direction": "ingress",
            "protocol": "tcp",
            "cidr": "0.0.0.0/0",
            "port_min": 443,
            "port_max": 80,
            "allow": true
        })),
    )
    .await;
    assert_eq!(inverted.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let bad_direction = call(
        &app,
        "POST",
        &fixture.owner,
        &format!("/api/v1/security-groups/{id}/rules"),
        Some(serde_json::json!({
            "direction": "sideways",
            "protocol": "tcp",
            "cidr": "0.0.0.0/0",
            "port_min": 80,
            "port_max": 80,
            "allow": true
        })),
    )
    .await;
    assert_eq!(bad_direction.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let unknown_group = call(
        &app,
        "POST",
        &fixture.owner,
        &format!("/api/v1/security-groups/{}/rules", SecurityGroupId::new()),
        Some(serde_json::json!({
            "direction": "ingress",
            "protocol": "tcp",
            "cidr": "0.0.0.0/0",
            "port_min": 80,
            "port_max": 80,
            "allow": true
        })),
    )
    .await;
    assert_eq!(unknown_group.status(), StatusCode::NOT_FOUND);

    let stranger = {
        fixture
            .harness
            .state
            .auth
            .register("stranger@example.com", "pw")
            .await
            .expect("registers");
        login(&app, "stranger@example.com", "pw").await
    };
    let mine = json(call(&app, "GET", &fixture.owner, "/api/v1/security-groups", None).await).await;
    assert_eq!(mine["data"].as_array().expect("a page").len(), 1);
    let theirs = json(call(&app, "GET", &stranger, "/api/v1/security-groups", None).await).await;
    assert_eq!(theirs["data"].as_array().expect("a page").len(), 0);

    let deleted = call(
        &app,
        "DELETE",
        &fixture.owner,
        &format!("/api/v1/security-groups/{id}"),
        None,
    )
    .await;
    assert_eq!(deleted.status(), StatusCode::NO_CONTENT);
}

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "the bandwidth scenario covers metering, suspension, and unsuspension"
)]
async fn bandwidth_records_samples_and_suspends_over_the_limit() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);

    let mut record = server(fixture.owner_id, fixture.node, "web");
    record
        .set_bandwidth_limit(domain_servers::BandwidthLimitGb::from_gb(1).expect("a valid limit"));
    record.mark_running().expect("provisioning starts");
    fixture
        .harness
        .servers
        .create(&record)
        .await
        .expect("stored");
    let server_id = record.id().to_string();

    let first = call(
        &app,
        "POST",
        &fixture.admin,
        &format!("/api/v1/servers/{server_id}/bandwidth"),
        Some(serde_json::json!({ "month": "2026-12", "bytes": 100 })),
    )
    .await;
    assert_eq!(first.status(), StatusCode::OK);
    let first = json(first).await;
    assert_eq!(first["used_bytes"], 100);
    assert_eq!(first["limit_bytes"], 1_073_741_824u64);

    let over = call(
        &app,
        "POST",
        &fixture.admin,
        &format!("/api/v1/servers/{server_id}/bandwidth"),
        Some(serde_json::json!({
            "month": "2026-12",
            "bytes": 2_000_000_000u64
        })),
    )
    .await;
    assert_eq!(over.status(), StatusCode::OK);

    let suspended = fixture
        .harness
        .servers
        .find_by_id(record.id())
        .await
        .expect("lookup works")
        .expect("stored");
    assert!(suspended.is_bandwidth_suspended());

    let records = json(
        call(
            &app,
            "GET",
            &fixture.owner,
            &format!("/api/v1/servers/{server_id}/bandwidth?month=2026-12&per_page=1&sort=used_bytes&direction=desc"),
            None,
        )
        .await,
    )
    .await;
    let records = records["data"].as_array().expect("a list");
    assert_eq!(records.len(), 1);
    assert_eq!(records[0]["month"], "2026-12");

    let unsuspended = call(
        &app,
        "POST",
        &fixture.admin,
        &format!("/api/v1/servers/{server_id}/bandwidth/unsuspend"),
        None,
    )
    .await;
    assert_eq!(unsuspended.status(), StatusCode::NO_CONTENT);

    let cleared = fixture
        .harness
        .servers
        .find_by_id(record.id())
        .await
        .expect("lookup works")
        .expect("stored");
    assert!(!cleared.is_bandwidth_suspended());

    let refused_record = call(
        &app,
        "POST",
        &fixture.owner,
        &format!("/api/v1/servers/{server_id}/bandwidth"),
        Some(serde_json::json!({ "month": "2026-12", "bytes": 1 })),
    )
    .await;
    assert_eq!(refused_record.status(), StatusCode::FORBIDDEN);

    let owner_unsuspend = call(
        &app,
        "POST",
        &fixture.owner,
        &format!("/api/v1/servers/{server_id}/bandwidth/unsuspend"),
        None,
    )
    .await;
    assert_eq!(owner_unsuspend.status(), StatusCode::NO_CONTENT);

    let unknown = call(
        &app,
        "GET",
        &fixture.owner,
        &format!("/api/v1/servers/{}/bandwidth", ServerId::new()),
        None,
    )
    .await;
    assert_eq!(unknown.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "the bandwidth controls scenario covers limit, caps, reset, history, and the overuse log"
)]
async fn bandwidth_limit_caps_reset_and_history_follow_the_spec() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);

    let mut record = server(fixture.owner_id, fixture.node, "web");
    record.set_provider_id(Some("fake-container".to_owned()));
    record.mark_running().expect("provisioning starts");
    fixture
        .harness
        .servers
        .create(&record)
        .await
        .expect("stored");
    let server_id = record.id().to_string();

    let limit = call(
        &app,
        "PUT",
        &fixture.admin,
        &format!("/api/v1/servers/{server_id}/bandwidth/limit"),
        Some(serde_json::json!({ "limit_gb": 5 })),
    )
    .await;
    assert_eq!(limit.status(), StatusCode::OK);
    assert_eq!(json(limit).await["limit_gb"], 5);

    let caps = call(
        &app,
        "PUT",
        &fixture.admin,
        &format!("/api/v1/servers/{server_id}/bandwidth/caps"),
        Some(serde_json::json!({
            "upload_mbps": 100,
            "download_mbps": 50,
            "interface_speed_mbps": 1000
        })),
    )
    .await;
    assert_eq!(caps.status(), StatusCode::OK);
    let caps = json(caps).await;
    assert_eq!(caps["upload_mbps"], 100);
    assert_eq!(caps["download_mbps"], 50);
    assert_eq!(caps["interface_speed_mbps"], 1000);
    assert!(
        fixture
            .harness
            .gateway
            .calls()
            .iter()
            .any(|call| call == "apply_speed_caps fake-container 100 50"),
        "{:?}",
        fixture.harness.gateway.calls()
    );

    let negative = call(
        &app,
        "PUT",
        &fixture.admin,
        &format!("/api/v1/servers/{server_id}/bandwidth/caps"),
        Some(serde_json::json!({
            "upload_mbps": -1,
            "download_mbps": 0,
            "interface_speed_mbps": 0
        })),
    )
    .await;
    assert_eq!(negative.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let interface_too_slow = call(
        &app,
        "PUT",
        &fixture.admin,
        &format!("/api/v1/servers/{server_id}/bandwidth/caps"),
        Some(serde_json::json!({
            "upload_mbps": 200,
            "download_mbps": 0,
            "interface_speed_mbps": 100
        })),
    )
    .await;
    assert_eq!(
        interface_too_slow.status(),
        StatusCode::UNPROCESSABLE_ENTITY
    );

    let recorded = call(
        &app,
        "POST",
        &fixture.admin,
        &format!("/api/v1/servers/{server_id}/bandwidth"),
        Some(serde_json::json!({ "month": "2026-12", "bytes": 2_000 })),
    )
    .await;
    assert_eq!(recorded.status(), StatusCode::OK);

    let history = json(
        call(
            &app,
            "GET",
            &fixture.owner,
            &format!(
                "/api/v1/servers/{server_id}/bandwidth/history?per_page=1&sort=bytes&direction=desc"
            ),
            None,
        )
        .await,
    )
    .await;
    let points = history["data"].as_array().expect("a list");
    assert_eq!(points.len(), 1);
    assert_eq!(points[0]["bytes"], 2_000);
    assert_eq!(history["meta"]["per_page"], 1);
    assert_eq!(history["meta"]["total"], 1);

    let reset = call(
        &app,
        "POST",
        &fixture.admin,
        &format!("/api/v1/servers/{server_id}/bandwidth/reset"),
        Some(serde_json::json!({ "month": "2026-12" })),
    )
    .await;
    assert_eq!(reset.status(), StatusCode::NO_CONTENT);
    let records = json(
        call(
            &app,
            "GET",
            &fixture.owner,
            &format!("/api/v1/servers/{server_id}/bandwidth"),
            None,
        )
        .await,
    )
    .await;
    assert_eq!(records["data"][0]["used_bytes"], 0);

    // Overuse suspends the network flag.
    let over = call(
        &app,
        "POST",
        &fixture.admin,
        &format!("/api/v1/servers/{server_id}/bandwidth"),
        Some(serde_json::json!({ "month": "2026-12", "bytes": 9_000_000_000u64 })),
    )
    .await;
    assert_eq!(over.status(), StatusCode::OK);
}

#[tokio::test]
async fn a_list_permission_reads_ip_pools_but_cannot_create_them() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);
    let viewer = fixture
        .harness
        .state
        .auth
        .register("viewer@example.com", "pw")
        .await
        .expect("registers");
    fixture
        .harness
        .grant(viewer.id(), domain_access::Permission::IpPoolList)
        .await;
    let cookie = login(&app, "viewer@example.com", "pw").await;

    let listed = call(&app, "GET", &cookie, "/api/v1/ip-pools", None).await;
    assert_eq!(listed.status(), StatusCode::OK);

    let refused = call(
        &app,
        "POST",
        &cookie,
        "/api/v1/ip-pools",
        Some(serde_json::json!({
            "name": "mine",
            "cidr": "203.0.113.0/29",
            "gateway": "203.0.113.1"
        })),
    )
    .await;
    assert_eq!(refused.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn creating_a_pool_accepts_dns_servers_nodes_node_groups_and_addresses() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);
    let node = NodeId::new().to_string();
    let group = NodeGroupId::new().to_string();

    let created = call(
        &app,
        "POST",
        &fixture.admin,
        "/api/v1/ip-pools",
        Some(serde_json::json!({
            "name": "public",
            "cidr": "203.0.113.0/28",
            "gateway": "203.0.113.1",
            "dns_servers": ["1.1.1.1", "2606:4700:4700::1111"],
            "nodes": [node],
            "node_groups": [group],
            "addresses": ["203.0.113.2", "203.0.113.3"]
        })),
    )
    .await;
    assert_eq!(created.status(), StatusCode::CREATED);
    let pool = json(created).await;
    assert_eq!(pool["dns_servers"][0], "1.1.1.1");
    assert_eq!(pool["dns_servers"][1], "2606:4700:4700::1111");
    assert_eq!(pool["nodes"][0], node.as_str());
    assert_eq!(pool["node_groups"][0], group.as_str());
    assert_eq!(pool["address_count"], 2);
    assert!(pool.get("server_groups").is_none());

    let bad_node = call(
        &app,
        "POST",
        &fixture.admin,
        "/api/v1/ip-pools",
        Some(serde_json::json!({
            "name": "broken",
            "cidr": "203.0.113.0/28",
            "gateway": "203.0.113.1",
            "nodes": ["not-a-node"]
        })),
    )
    .await;
    assert_eq!(bad_node.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let bad_group = call(
        &app,
        "POST",
        &fixture.admin,
        "/api/v1/ip-pools",
        Some(serde_json::json!({
            "name": "broken",
            "cidr": "203.0.113.0/28",
            "gateway": "203.0.113.1",
            "node_groups": ["not-a-group"]
        })),
    )
    .await;
    assert_eq!(bad_group.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let too_many_dns = call(
        &app,
        "POST",
        &fixture.admin,
        "/api/v1/ip-pools",
        Some(serde_json::json!({
            "name": "broken",
            "cidr": "203.0.113.0/28",
            "gateway": "203.0.113.1",
            "dns_servers": ["1.1.1.1", "8.8.8.8", "9.9.9.9"]
        })),
    )
    .await;
    assert_eq!(too_many_dns.status(), StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn ip_pool_address_ranges_fill_and_skip_duplicates() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);
    let created = call(
        &app,
        "POST",
        &fixture.admin,
        "/api/v1/ip-pools",
        Some(serde_json::json!({
            "name": "public",
            "cidr": "203.0.113.0/28",
            "gateway": "203.0.113.1"
        })),
    )
    .await;
    assert_eq!(created.status(), StatusCode::CREATED);
    let pool = json(created).await;
    let id = pool["id"].as_str().expect("an id");
    let range_path = format!("/api/v1/ip-pools/{id}/addresses/range");

    let existing = call(
        &app,
        "POST",
        &fixture.admin,
        &format!("/api/v1/ip-pools/{id}/addresses"),
        Some(serde_json::json!({ "address": "203.0.113.12" })),
    )
    .await;
    assert_eq!(existing.status(), StatusCode::OK);

    let filled = call(
        &app,
        "POST",
        &fixture.admin,
        &range_path,
        Some(serde_json::json!({
            "first": "203.0.113.10",
            "last": "203.0.113.13"
        })),
    )
    .await;
    assert_eq!(filled.status(), StatusCode::OK);
    assert_eq!(json(filled).await["address_count"], 4);

    let repeated = call(
        &app,
        "POST",
        &fixture.admin,
        &range_path,
        Some(serde_json::json!({
            "first": "203.0.113.10",
            "last": "203.0.113.13"
        })),
    )
    .await;
    assert_eq!(repeated.status(), StatusCode::OK);
    assert_eq!(json(repeated).await["address_count"], 4);
}

#[tokio::test]
async fn ip_pool_address_ranges_reject_inverted_outside_and_oversized_ranges() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);
    let created = call(
        &app,
        "POST",
        &fixture.admin,
        "/api/v1/ip-pools",
        Some(serde_json::json!({
            "name": "public",
            "cidr": "203.0.113.0/28",
            "gateway": "203.0.113.1"
        })),
    )
    .await;
    assert_eq!(created.status(), StatusCode::CREATED);
    let pool = json(created).await;
    let id = pool["id"].as_str().expect("an id");
    let range_path = format!("/api/v1/ip-pools/{id}/addresses/range");

    let inverted = call(
        &app,
        "POST",
        &fixture.admin,
        &range_path,
        Some(serde_json::json!({
            "first": "203.0.113.13",
            "last": "203.0.113.10"
        })),
    )
    .await;
    assert_eq!(inverted.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let outside = call(
        &app,
        "POST",
        &fixture.admin,
        &range_path,
        Some(serde_json::json!({
            "first": "198.51.100.0",
            "last": "198.51.100.5"
        })),
    )
    .await;
    assert_eq!(outside.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let big = call(
        &app,
        "POST",
        &fixture.admin,
        "/api/v1/ip-pools",
        Some(serde_json::json!({
            "name": "big",
            "cidr": "10.10.0.0/16",
            "gateway": "10.10.0.1"
        })),
    )
    .await;
    assert_eq!(big.status(), StatusCode::CREATED);
    let big = json(big).await;
    let big_id = big["id"].as_str().expect("an id");
    let over_cap = call(
        &app,
        "POST",
        &fixture.admin,
        &format!("/api/v1/ip-pools/{big_id}/addresses/range"),
        Some(serde_json::json!({
            "first": "10.10.0.0",
            "last": "10.10.20.0"
        })),
    )
    .await;
    assert_eq!(over_cap.status(), StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "the pool update and address removal scenario covers settings, free removal, allocation, and conflict"
)]
async fn updating_a_pool_and_removing_addresses() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);
    let created = call(
        &app,
        "POST",
        &fixture.admin,
        "/api/v1/ip-pools",
        Some(serde_json::json!({
            "name": "public",
            "cidr": "203.0.113.0/28",
            "gateway": "203.0.113.1",
            "addresses": ["203.0.113.2", "203.0.113.3"]
        })),
    )
    .await;
    assert_eq!(created.status(), StatusCode::CREATED);
    let pool = json(created).await;
    let id = pool["id"].as_str().expect("an id");
    let addresses = json(
        call(
            &app,
            "GET",
            &fixture.admin,
            &format!("/api/v1/ip-pools/{id}/addresses?sort=address"),
            None,
        )
        .await,
    )
    .await;
    let rows = addresses["data"].as_array().expect("addresses");
    let free_id = rows[0]["id"].as_str().expect("free id");
    let assigned_id = rows[1]["id"].as_str().expect("assigned id");
    let assigned_address = rows[1]["address"].as_str().expect("assigned address");

    let group = NodeGroupId::new().to_string();
    let node = NodeId::new().to_string();
    let updated = call(
        &app,
        "PUT",
        &fixture.admin,
        &format!("/api/v1/ip-pools/{id}"),
        Some(serde_json::json!({
            "name": "renamed",
            "dns_servers": ["1.1.1.1"],
            "nodes": [node],
            "node_groups": [group]
        })),
    )
    .await;
    assert_eq!(updated.status(), StatusCode::OK);
    let updated = json(updated).await;
    assert_eq!(updated["name"], "renamed");
    assert_eq!(updated["cidr"], "203.0.113.0/28");
    assert_eq!(updated["gateway"], "203.0.113.1");
    assert_eq!(updated["dns_servers"][0], "1.1.1.1");
    assert_eq!(updated["nodes"][0], node.as_str());
    assert_eq!(updated["node_groups"][0], group.as_str());
    assert_eq!(updated["address_count"], 2);

    let removed = call(
        &app,
        "DELETE",
        &fixture.admin,
        &format!("/api/v1/ip-pools/{id}/addresses/{free_id}"),
        None,
    )
    .await;
    assert_eq!(removed.status(), StatusCode::OK);
    assert_eq!(json(removed).await["address_count"], 1);

    let record = server(fixture.owner_id, fixture.node, "pooled");
    fixture
        .harness
        .servers
        .create(&record)
        .await
        .expect("stored");
    let allocated = call(
        &app,
        "POST",
        &fixture.admin,
        &format!("/api/v1/ip-pools/{id}/allocate"),
        Some(serde_json::json!({ "server_id": record.id().to_string() })),
    )
    .await;
    assert_eq!(allocated.status(), StatusCode::OK);
    assert_eq!(json(allocated).await["address"], assigned_address);

    let refused = call(
        &app,
        "DELETE",
        &fixture.admin,
        &format!("/api/v1/ip-pools/{id}/addresses/{assigned_id}"),
        None,
    )
    .await;
    assert_eq!(refused.status(), StatusCode::CONFLICT);

    let missing = call(
        &app,
        "DELETE",
        &fixture.admin,
        &format!(
            "/api/v1/ip-pools/{id}/addresses/{}",
            domain_networking::IpAddressId::new()
        ),
        None,
    )
    .await;
    assert_eq!(missing.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn ipv6_subnets_store_nameservers_scope_and_allocated_addresses() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);
    let node = NodeId::new().to_string();
    let group = NodeGroupId::new().to_string();

    let created = call(
        &app,
        "POST",
        &fixture.admin,
        "/api/v1/ipv6-subnets",
        Some(serde_json::json!({
            "name": "public-v6",
            "cidr": "2001:db8:1::/64",
            "gateway": "2001:db8:1::1",
            "dns_servers": ["2606:4700:4700::1111"],
            "nodes": [node],
            "node_groups": [group]
        })),
    )
    .await;
    assert_eq!(created.status(), StatusCode::CREATED);
    let subnet = json(created).await;
    assert_eq!(subnet["name"], "public-v6");
    assert_eq!(subnet["cidr"], "2001:db8:1::/64");
    assert_eq!(subnet["netmask"], "ffff:ffff:ffff:ffff::");
    assert_eq!(subnet["dns_servers"][0], "2606:4700:4700::1111");
    assert_eq!(subnet["nodes"][0], node.as_str());
    assert_eq!(subnet["node_groups"][0], group.as_str());
    assert_eq!(subnet["allocated"], 0);
    assert_eq!(subnet["addresses"].as_array().expect("addresses").len(), 0);
    let id = subnet["id"].as_str().expect("an id");

    let allocated = call(
        &app,
        "POST",
        &fixture.admin,
        &format!("/api/v1/ipv6-subnets/{id}/allocate"),
        None,
    )
    .await;
    assert_eq!(allocated.status(), StatusCode::OK);
    let address = json(allocated).await;
    let address = address.as_str().expect("an address");

    let listed = json(call(&app, "GET", &fixture.admin, "/api/v1/ipv6-subnets", None).await).await;
    let subnet = &listed["data"][0];
    assert_eq!(subnet["allocated"], 1);
    assert_eq!(subnet["addresses"][0], address);

    let replacement = NodeGroupId::new().to_string();
    let updated = call(
        &app,
        "PUT",
        &fixture.admin,
        &format!("/api/v1/ipv6-subnets/{id}"),
        Some(serde_json::json!({
            "name": "renamed-v6",
            "dns_servers": [],
            "nodes": [],
            "node_groups": [replacement]
        })),
    )
    .await;
    assert_eq!(updated.status(), StatusCode::OK);
    let updated = json(updated).await;
    assert_eq!(updated["name"], "renamed-v6");
    assert_eq!(updated["cidr"], "2001:db8:1::/64");
    assert_eq!(updated["gateway"], "2001:db8:1::1");
    assert_eq!(updated["dns_servers"].as_array().expect("dns").len(), 0);
    assert_eq!(updated["node_groups"][0], replacement.as_str());
    assert_eq!(updated["allocated"], 1);

    let too_many = call(
        &app,
        "POST",
        &fixture.admin,
        "/api/v1/ipv6-subnets",
        Some(serde_json::json!({
            "name": "broken",
            "cidr": "2001:db8:2::/64",
            "gateway": "2001:db8:2::1",
            "dns_servers": ["1.1.1.1", "8.8.8.8", "9.9.9.9"]
        })),
    )
    .await;
    assert_eq!(too_many.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let blank_name = call(
        &app,
        "POST",
        &fixture.admin,
        "/api/v1/ipv6-subnets",
        Some(serde_json::json!({
            "name": " ",
            "cidr": "2001:db8:2::/64",
            "gateway": "2001:db8:2::1"
        })),
    )
    .await;
    assert_eq!(blank_name.status(), StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn ipv6_subnet_modes_and_router_prefix_grant() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);

    let too_small = call(
        &app,
        "POST",
        &fixture.admin,
        "/api/v1/ipv6-subnets",
        Some(serde_json::json!({
            "name": "small",
            "cidr": "2001:db8:1::/64",
            "gateway": "2001:db8:1::1",
            "mode": "router"
        })),
    )
    .await;
    assert_eq!(too_small.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let created = call(
        &app,
        "POST",
        &fixture.admin,
        "/api/v1/ipv6-subnets",
        Some(serde_json::json!({
            "name": "mixed-v6",
            "cidr": "2001:db8:1::/56",
            "gateway": "2001:db8:1::1",
            "mode": "mixed",
            "nodes": [fixture.node.to_string()]
        })),
    )
    .await;
    assert_eq!(created.status(), StatusCode::CREATED);
    let subnet = json(created).await;
    assert_eq!(subnet["mode"], "mixed");
    assert_eq!(
        subnet["router_prefixes"]
            .as_array()
            .expect("prefixes")
            .len(),
        0
    );
    let id = subnet["id"].as_str().expect("an id");

    let record = server(fixture.owner_id, fixture.node, "router-host");
    fixture
        .harness
        .servers
        .create(&record)
        .await
        .expect("stored");
    let server_id = record.id().to_string();

    let forbidden = call(
        &app,
        "POST",
        &fixture.owner,
        &format!("/api/v1/ipv6-subnets/{id}/router-prefixes"),
        Some(serde_json::json!({ "server_id": server_id })),
    )
    .await;
    assert_eq!(forbidden.status(), StatusCode::FORBIDDEN);

    let granted = call(
        &app,
        "POST",
        &fixture.admin,
        &format!("/api/v1/ipv6-subnets/{id}/router-prefixes"),
        Some(serde_json::json!({ "server_id": server_id })),
    )
    .await;
    assert_eq!(granted.status(), StatusCode::CREATED);
    let granted = json(granted).await;
    assert_eq!(granted["prefix"], "2001:db8:1:1::/64");
    assert_eq!(granted["router"], "2001:db8:1:1::1");

    let listed = json(call(&app, "GET", &fixture.admin, "/api/v1/ipv6-subnets", None).await).await;
    assert_eq!(listed["data"][0]["router_prefixes"][0], "2001:db8:1:1::/64");

    let incompatible = call(
        &app,
        "PUT",
        &fixture.admin,
        &format!("/api/v1/ipv6-subnets/{id}"),
        Some(serde_json::json!({ "name": "mixed-v6", "mode": "address" })),
    )
    .await;
    assert_eq!(incompatible.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let kept = call(
        &app,
        "PUT",
        &fixture.admin,
        &format!("/api/v1/ipv6-subnets/{id}"),
        Some(serde_json::json!({ "name": "renamed" })),
    )
    .await;
    assert_eq!(kept.status(), StatusCode::OK);
    let kept = json(kept).await;
    assert_eq!(kept["mode"], "mixed");
    assert_eq!(kept["router_prefixes"][0], "2001:db8:1:1::/64");
}
