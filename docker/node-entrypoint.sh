#!/usr/bin/env bash
# Runs one isolated node service in the foreground so its logs reach Docker.
# A single service is exec'd as PID 1; `--supervise COMMAND...` starts several
# commands and stops them together on TERM or INT. Wings renders its runtime
# config from the mounted template and the mounted node credential instead of
# rewriting /etc/pelican/config.yml with a hardcoded development token.
set -euo pipefail
umask 077

log() {
    printf 'node-entrypoint: %s\n' "$*" >&2
}

require_socket() {
    local socket="${LEAF_REQUIRE_SOCKET:-}"
    if [ -n "$socket" ] && [ ! -S "$socket" ]; then
        log "required socket $socket is missing; run the host setup or start the host daemon"
        exit 1
    fi
}

check_node_pki() {
    local pki_dir="${AGENT_PKI_DIR:-/etc/leaf/pki}"
    if [ ! -d "$pki_dir" ]; then
        return 0
    fi
    if [ -e "$pki_dir/ca-key.pem" ]; then
        log "deployment CA private key $pki_dir/ca-key.pem must not be mounted in the node"
        exit 1
    fi
    local node_id="${AGENT_NODE_ID:-node-1}"
    local expected="$pki_dir/$node_id-key.pem"
    for key in "$pki_dir"/*-key.pem; do
        [ -e "$key" ] || continue
        if [ "$key" != "$expected" ]; then
            log "unexpected private key $key; the node receives only $expected"
            exit 1
        fi
    done
}

render_wings_config() {
    local template="${LEAF_WINGS_TEMPLATE:-/etc/pelican/config.yml}"
    local credential="${LEAF_WINGS_CREDENTIAL_FILE:-/run/secrets/wings-credential}"
    local output="${LEAF_WINGS_CONFIG:-/tmp/leaf-wings/config.yml}"
    local remote="${LEAF_WINGS_REMOTE:-http://game-executor:8081}"
    local token_id="${LEAF_WINGS_TOKEN_ID:-${AGENT_NODE_ID:-node-1}}"

    if [ ! -r "$template" ]; then
        log "Wings config template $template is missing"
        exit 1
    fi

    # The agent generates the node-local credential on first start; Wings can
    # start first in the compose graph, so wait briefly for the shared file.
    local waited=0
    while [ ! -e "$credential" ] && [ "$waited" -lt 60 ]; do
        sleep 1
        waited=$((waited + 1))
    done
    if [ ! -e "$credential" ]; then
        log "Wings credential file $credential is missing"
        exit 1
    fi

    local mode
    mode="$(stat -c '%a' "$credential" 2>/dev/null || true)"
    if [ -n "$mode" ] && [ "$mode" != "600" ]; then
        log "Wings credential file $credential must be mode 0600, got $mode"
        exit 1
    fi
    if [ ! -r "$credential" ]; then
        log "Wings credential file $credential is not readable"
        exit 1
    fi

    local token
    token="$(tr -d '\r\n' < "$credential")"
    if [ -z "$token" ]; then
        log "Wings credential file $credential is empty"
        exit 1
    fi
    mkdir -p "$(dirname "$output")"
    # Wings always starts its SFTP listener and defaults it to 0.0.0.0:2022.
    # Wings' own SFTP is not the node's user endpoint, so force it to loopback;
    # the node's capability-authenticated SFTP endpoint serves users instead.
    REMOTE="$remote" TOKEN_ID="$token_id" TOKEN="$token" awk '
        BEGIN {
            remote = ENVIRON["REMOTE"]
            token_id = ENVIRON["TOKEN_ID"]
            token = ENVIRON["TOKEN"]
            saw_remote = 0
            saw_token_id = 0
            saw_token = 0
            in_system = 0
            in_sftp = 0
            saw_sftp = 0
            saw_sftp_bind = 0
        }
        /^remote:[[:space:]]/ {
            print "remote: " remote
            saw_remote = 1
            next
        }
        /^token_id:[[:space:]]/ {
            print "token_id: " token_id
            saw_token_id = 1
            next
        }
        /^token:[[:space:]]/ {
            print "token: " token
            saw_token = 1
            next
        }
        /^system:[[:space:]]*$/ {
            in_system = 1
            in_sftp = 0
            saw_sftp = 0
            saw_sftp_bind = 0
            print
            next
        }
        in_system && /^[^[:space:]]/ {
            if (in_sftp && !saw_sftp_bind) {
                print "    bind_address: 127.0.0.1"
            }
            if (!saw_sftp) {
                print "  sftp:"
                print "    bind_address: 127.0.0.1"
            }
            in_system = 0
            in_sftp = 0
            print
            next
        }
        in_system && /^  sftp:[[:space:]]*$/ {
            in_sftp = 1
            saw_sftp = 1
            saw_sftp_bind = 0
            print
            next
        }
        in_sftp && /^    bind_address:/ {
            print "    bind_address: 127.0.0.1"
            saw_sftp_bind = 1
            next
        }
        in_sftp && /^  [^[:space:]]/ {
            if (!saw_sftp_bind) {
                print "    bind_address: 127.0.0.1"
            }
            in_sftp = 0
            print
            next
        }
        { print }
        END {
            if (in_system) {
                if (in_sftp && !saw_sftp_bind) {
                    print "    bind_address: 127.0.0.1"
                }
                if (!saw_sftp) {
                    print "  sftp:"
                    print "    bind_address: 127.0.0.1"
                }
            }
            if (!saw_remote) {
                print "remote: " remote
            }
            if (!saw_token_id) {
                print "token_id: " token_id
            }
            if (!saw_token) {
                print "token: " token
            }
        }
    ' "$template" > "$output"
    chmod 600 "$output"
}

# Private IPC volumes are shared by services that run as different UIDs. Each
# directory holds one node-local token file created atomically on first use
# (0644 so the other service users in the private volume can read it); the
# matching token variable is exported when the deployment did not set one.
ensure_token_file() {
    local directory="$1"
    local file="$directory/token"
    if [ -s "$file" ]; then
        return 0
    fi
    ( umask 022; mkdir -p "$directory" ) 2>/dev/null || true
    local generated
    generated="$(od -An -tx1 -N32 /dev/urandom | tr -d ' \n')"
    if [ -z "$generated" ]; then
        log "cannot generate a node-local IPC token for $directory"
        exit 1
    fi
    # Noclobber makes the create atomic: the first service to start wins.
    ( umask 022; set -C; printf '%s\n' "$generated" > "$file" ) 2>/dev/null || true
    if [ ! -s "$file" ]; then
        log "cannot create the node-local IPC token file $file"
        exit 1
    fi
}

export_socket_token() {
    local socket_env="$1"
    local token_env="$2"
    local socket_path="${!socket_env:-}"
    if [ -z "$socket_path" ]; then
        return 0
    fi
    local directory
    directory="$(dirname "$socket_path")"
    ensure_token_file "$directory"
    if [ -z "${!token_env:-}" ]; then
        local token
        token="$(tr -d '\r\n' < "$directory/token")"
        if [ -z "$token" ]; then
            log "token file $directory/token is empty"
            exit 1
        fi
        export "$token_env=$token"
    fi
}

export_ipc_tokens() {
    export_socket_token LEAF_FIREWALL_IPC LEAF_FIREWALL_EXECUTOR_TOKEN
    export_socket_token LEAF_FIREWALL_SOCKET LEAF_FIREWALL_EXECUTOR_TOKEN
    export_socket_token LEAF_INCUS_IPC LEAF_INCUS_EXECUTOR_TOKEN
    export_socket_token LEAF_INCUS_SOCKET LEAF_INCUS_EXECUTOR_TOKEN
    export_socket_token LEAF_DOCKER_BROKER_SOCKET LEAF_DOCKER_POLICY_BROKER_TOKEN
    export_socket_token LEAF_HOST_FACTS_IPC LEAF_HOST_FACTS_TOKEN
    export_socket_token LEAF_HOST_FACTS_SOCKET LEAF_HOST_FACTS_TOKEN
    local docker_host="${DOCKER_HOST:-}"
    if [ "${docker_host#unix://}" != "$docker_host" ]; then
        local directory
        directory="$(dirname "${docker_host#unix://}")"
        ensure_token_file "$directory"
        if [ -z "${LEAF_DOCKER_POLICY_BROKER_TOKEN:-}" ]; then
            local token
            token="$(tr -d '\r\n' < "$directory/token")"
            if [ -z "$token" ]; then
                log "token file $directory/token is empty"
                exit 1
            fi
            export LEAF_DOCKER_POLICY_BROKER_TOKEN="$token"
        fi
    fi
}

require_socket
check_node_pki
export_ipc_tokens

if [ "${1:-}" = "--supervise" ]; then
    shift
    if [ "$#" -eq 0 ]; then
        log "usage: node-entrypoint.sh --supervise COMMAND..."
        exit 2
    fi
    pids=()
    for command in "$@"; do
        "$command" &
        pids+=("$!")
    done
    trap 'kill -TERM "${pids[@]}" 2>/dev/null || true' TERM INT
    status=0
    for pid in "${pids[@]}"; do
        wait "$pid" || status=$?
    done
    exit "$status"
fi

if [ "$#" -eq 0 ]; then
    log "usage: node-entrypoint.sh COMMAND [ARGS...]"
    exit 2
fi

if [ "$(basename "$1")" = "wings" ]; then
    wings_bin="$1"
    render_wings_config
    output="${LEAF_WINGS_CONFIG:-/tmp/leaf-wings/config.yml}"
    shift
    set -- "$wings_bin" --config "$output" "$@"
fi

exec "$@"
