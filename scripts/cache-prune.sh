#!/usr/bin/env bash
# Prune obsolete Cargo target artifacts and keep a target directory under a
# size budget. Safe to run before Cargo starts; skips when a Cargo lock is held.
set -euo pipefail

target=""
max_size="15G"
max_age_days=14
if_older_minutes=0
quiet=0
dry_run=0

usage() {
    echo "usage: cache-prune.sh --target-dir DIR [--max-size 15G] [--max-age-days 14] [--if-older-minutes 60] [--quiet] [--dry-run]"
}

while [ "$#" -gt 0 ]; do
    case "$1" in
        --target-dir)
            target="${2:?--target-dir needs a path}"
            shift 2
            ;;
        --max-size)
            max_size="${2:?--max-size needs a value}"
            shift 2
            ;;
        --max-age-days)
            max_age_days="${2:?--max-age-days needs a number}"
            shift 2
            ;;
        --if-older-minutes)
            if_older_minutes="${2:?--if-older-minutes needs a number}"
            shift 2
            ;;
        --quiet)
            quiet=1
            shift
            ;;
        --dry-run)
            dry_run=1
            shift
            ;;
        -h|--help)
            usage
            exit 0
            ;;
        *)
            echo "cache-prune: unknown option: $1" >&2
            usage >&2
            exit 2
            ;;
    esac
done

if [ -z "$target" ]; then
    usage >&2
    exit 2
fi
if [ ! -d "$target" ]; then
    exit 0
fi

parse_size_kib() {
    local value="$1"
    case "$value" in
        *[Gg]) echo $(( ${value%[Gg]} * 1024 * 1024 )) ;;
        *[Mm]) echo $(( ${value%[Mm]} * 1024 )) ;;
        *[Kk]) echo "${value%[Kk]}" ;;
        *) echo $(( value / 1024 )) ;;
    esac
}

max_size_kib="$(parse_size_kib "$max_size")"
marker="${target}/.leaf-cache-prune"

if [ "$if_older_minutes" -gt 0 ] && [ -f "$marker" ]; then
    if [ -n "$(find "$marker" -mmin -"$if_older_minutes" -print -quit 2>/dev/null)" ]; then
        exit 0
    fi
fi

if command -v flock >/dev/null 2>&1; then
    for lock in "$target"/.cargo-lock "$target"/*/.cargo-lock; do
        [ -e "$lock" ] || continue
        if ! flock -n "$lock" -c true 2>/dev/null; then
            [ "$quiet" = 1 ] || echo "cache-prune: $target is locked by Cargo; skipping"
            exit 0
        fi
    done
fi

remove_path() {
    local path="$1"
    [ -e "$path" ] || return 0
    if [ "$dry_run" = 1 ]; then
        echo "would remove $path"
    else
        rm -rf -- "$path"
        [ "$quiet" = 1 ] || echo "removed $path"
    fi
}

# Incremental directories are disabled in the dev profile; any surviving ones
# are leftovers from older builds.
for incremental in "$target"/incremental "$target"/*/incremental; do
    [ -d "$incremental" ] || continue
    remove_path "$incremental"
done

if [ "$max_age_days" -gt 0 ]; then
    while IFS= read -r -d '' path; do
        remove_path "$path"
    done < <(find "$target" -mindepth 4 -maxdepth 4 -type d -path '*/build/*/*' -mtime +"$max_age_days" -print0 2>/dev/null)

    while IFS= read -r -d '' path; do
        remove_path "$path"
    done < <(find "$target" -mindepth 3 -maxdepth 3 -type f -path '*/deps/*' -mtime +"$max_age_days" -print0 2>/dev/null)

    while IFS= read -r -d '' path; do
        remove_path "$path"
    done < <(find "$target" -mindepth 3 -maxdepth 3 -path '*/fingerprint/*' -mtime +"$max_age_days" -print0 2>/dev/null)
fi

current_kib="$(du -sk "$target" 2>/dev/null | awk '{print $1}')"
if [ "${current_kib:-0}" -gt "$max_size_kib" ]; then
    candidates="$(mktemp)"
    find "$target" -mindepth 4 -maxdepth 4 -type d -path '*/build/*/*' -printf '%T@\t%p\n' 2>/dev/null >> "$candidates"
    find "$target" -mindepth 3 -maxdepth 3 \( -type f -o -type d \) -path '*/deps/*' -printf '%T@\t%p\n' 2>/dev/null >> "$candidates"
    find "$target" -mindepth 3 -maxdepth 3 -path '*/fingerprint/*' -printf '%T@\t%p\n' 2>/dev/null >> "$candidates"

    while IFS=$'\t' read -r _mtime path; do
        [ "$current_kib" -gt "$max_size_kib" ] || break
        [ -e "$path" ] || continue
        size_kib="$(du -sk -- "$path" 2>/dev/null | awk '{print $1}')"
        remove_path "$path"
        current_kib=$(( current_kib - ${size_kib:-0} ))
    done < <(sort -n "$candidates")
    rm -f "$candidates"
fi

if [ "$dry_run" = 0 ]; then
    touch "$marker"
fi
