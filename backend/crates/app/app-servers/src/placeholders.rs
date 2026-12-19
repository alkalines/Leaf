//! Placeholder substitution shared by startup rendering and node configuration.

use domain_eggs::EggVariable;
use domain_servers::{Allocation, Server};

/// The marker substituted for a variable the caller may not view.
pub const HIDDEN_VALUE: &str = "<hidden>";

/// The server's primary allocation, preferring the flagged allocation and then
/// the lowest port.
pub(crate) fn primary_allocation<'a>(
    server: &Server,
    allocations: &'a [Allocation],
) -> Option<&'a Allocation> {
    allocations
        .iter()
        .filter(|allocation| allocation.server_id() == Some(server.id()))
        .min_by_key(|allocation| (u8::from(!allocation.is_primary()), allocation.port()))
}

/// Substitute server values and egg variables into a template.
///
/// With `hide_non_viewable`, variables the caller may not view resolve to
/// [`HIDDEN_VALUE`]. Node configuration passes `false` because the node needs
/// the real values.
pub(crate) fn resolve_placeholders(
    template: &str,
    server: &Server,
    allocations: &[Allocation],
    variables: &[EggVariable],
    hide_non_viewable: bool,
) -> String {
    let primary = primary_allocation(server, allocations);
    let mut resolved = template.to_owned();
    resolved = resolved.replace("{{SERVER_MEMORY}}", &server.spec().memory_mb().to_string());
    resolved = resolved.replace(
        "{{SERVER_PORT}}",
        &primary.map_or_else(String::new, |allocation| allocation.port().to_string()),
    );
    resolved = resolved.replace(
        "{{SERVER_IP}}",
        &primary.map_or_else(String::new, |allocation| allocation.ip().to_string()),
    );
    resolved = resolved.replace("{{SERVER_UUID}}", &server.id().to_string());
    for variable in variables {
        let value = server
            .variable_value(variable.env_variable())
            .unwrap_or_else(|| variable.default_value());
        let shown = if hide_non_viewable && !variable.user_viewable() {
            HIDDEN_VALUE
        } else {
            value
        };
        resolved = resolved.replace(&format!("{{{{{}}}}}", variable.env_variable()), shown);
    }
    resolved
}
