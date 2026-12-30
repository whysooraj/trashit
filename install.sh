#!/usr/bin/env bash
set -euo pipefail

REPO="whysooraj/trashit"
BIN_NAME="trashit"
DEFAULT_PREFIX="${HOME}/.local/bin"

PREFIX="${DEFAULT_PREFIX}"
FROM_SOURCE=0
VERSION=""
TMP_DIR=""
STAGE_BIN=""
ARTIFACT=""

cleanup() {
  if [[ -n "${STAGE_BIN}" && -e "${STAGE_BIN}" ]]; then
    rm -f -- "${STAGE_BIN}"
  fi
  if [[ -n "${TMP_DIR}" && -d "${TMP_DIR}" ]]; then
    rm -rf -- "${TMP_DIR}"
  fi
}
trap cleanup EXIT INT TERM

usage() {
  cat <<'EOF'
Usage: install.sh [OPTIONS]

Install trashit from a verified GitHub release binary, or build from source.

Options:
  --prefix <dir>    Install directory (default: ~/.local/bin)
  --from-source     Build with cargo --release --locked instead of downloading
  --version <tag>   Install a specific release tag (e.g. v1.0.0)
  -h, --help        Show this help message
EOF
}

die() {
  printf 'error: %s\n' "$*" >&2
  exit 1
}

info() {
  printf '%s\n' "$*" >&2
}

print_banner() {
  local script_dir=""
  if [[ -n "${BASH_SOURCE[0]:-}" && -f "${BASH_SOURCE[0]}" ]]; then
    script_dir="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
  fi

  local use_ansi=0
  if [[ -t 1 && -z "${NO_COLOR:-}" && "${TERM:-dumb}" != "dumb" ]]; then
    case "${COLORTERM:-}" in
      truecolor|24bit) use_ansi=1 ;;
    esac
  fi

  if [[ "${use_ansi}" -eq 1 && -n "${script_dir}" && -f "${script_dir}/assets/banner.ansi" ]]; then
    cat -- "${script_dir}/assets/banner.ansi"
  elif [[ -n "${script_dir}" && -f "${script_dir}/assets/banner.txt" ]]; then
    cat -- "${script_dir}/assets/banner.txt"
  else
    cat <<'EOF'
  █████████░ ███████▄     ████░    ▄███████░ ███░ ███░ ███░ █████████░
   ▀▀███▀▀░░ ███░░███░   ▄████▄   ███░░░░░░░ ███░ ███░ ███░  ▀▀███▀▀░░
     ███░    ███████▀░   ██████░  ▀██████▄   ████████░ ███░    ███░
     ███░    ███▀███░   ▄██████▄    ▀▀▀▀███░ ███▀▀███░ ███░    ███░
     ███░    ███░▀██▄   ███▀▀███░ ▄▄▄▄▄▄██▀░ ███░ ███░ ███░    ███░
     ▀▀▀░    ▀▀▀░ ▀▀▀░  ▀▀▀░ ▀▀▀░ ▀▀▀▀▀▀▀▀░  ▀▀▀░ ▀▀▀░ ▀▀▀░    ▀▀▀░
EOF
  fi
  printf '  safe disk bloat triage for Linux package managers\n\n'
}

validate_version() {
  local v="$1"
  if [[ ! "${v}" =~ ^v[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.-]+)?$ ]]; then
    die "invalid --version '${v}' (expected format like v1.0.0)"
  fi
}

detect_target() {
  local os arch
  os="$(uname -s)"
  arch="$(uname -m)"
  if [[ "${os}" == "Linux" && "${arch}" == "x86_64" ]]; then
    printf '%s' "x86_64-unknown-linux-gnu"
  else
    printf ''
  fi
}

compute_sha256() {
  local file="$1"
  if command -v sha256sum >/dev/null 2>&1; then
    sha256sum -- "${file}" | awk '{print tolower($1)}'
  elif command -v shasum >/dev/null 2>&1; then
    shasum -a 256 -- "${file}" | awk '{print tolower($1)}'
  else
    die "missing sha256sum or shasum; cannot verify release checksum"
  fi
}

verify_checksum() {
  local bin_file="$1"
  local sums_file="$2"
  local asset_name="$3"

  local matches count expected actual
  matches="$(awk -v name="${asset_name}" '
    {
      sub(/\r$/, "")
      file = $2
      sub(/^\*/, "", file)
      if (NF == 2 && $1 ~ /^[0-9a-fA-F]{64}$/ && file == name) {
        print tolower($1)
      }
    }
  ' "${sums_file}")"

  if [[ -z "${matches}" ]]; then
    die "SHA256SUMS does not contain a valid entry for ${asset_name}"
  fi

  count="$(printf '%s\n' "${matches}" | wc -l | tr -d ' ')"
  if [[ "${count}" != "1" ]]; then
    die "SHA256SUMS contains duplicate entries for ${asset_name}"
  fi

  expected="${matches}"
  actual="$(compute_sha256 "${bin_file}")"
  if [[ "${expected}" != "${actual}" ]]; then
    die "checksum mismatch for ${asset_name} (expected ${expected}, got ${actual})"
  fi
}

download_release() {
  local target="$1"
  local asset="${BIN_NAME}-${target}"
  local base_url

  if [[ -n "${VERSION}" ]]; then
    base_url="https://github.com/${REPO}/releases/download/${VERSION}"
  else
    base_url="https://github.com/${REPO}/releases/latest/download"
  fi

  if ! command -v curl >/dev/null 2>&1; then
    info "curl not found; falling back to source build."
    return 2
  fi

  local bin_out="${TMP_DIR}/${asset}"
  local sums_out="${TMP_DIR}/SHA256SUMS"

  info "Downloading ${asset} from ${base_url}..."
  if ! curl --proto '=https' --proto-redir '=https' --tlsv1.2 --connect-timeout 15 --max-time 120 -fsSL -o "${bin_out}" "${base_url}/${asset}"; then
    info "Release binary unavailable at ${base_url}/${asset}; falling back to source build."
    return 2
  fi
  if ! curl --proto '=https' --proto-redir '=https' --tlsv1.2 --connect-timeout 15 --max-time 120 -fsSL -o "${sums_out}" "${base_url}/SHA256SUMS"; then
    die "downloaded ${asset} but failed to fetch SHA256SUMS; refusing unverified binary"
  fi

  verify_checksum "${bin_out}" "${sums_out}" "${asset}"
  info "SHA256 checksum verified."
  ARTIFACT="${bin_out}"
  return 0
}

build_from_source() {
  command -v cargo >/dev/null 2>&1 || die "cargo not found. Install Rust via https://rustup.rs and re-run with --from-source."

  local script_dir=""
  local src_dir=""
  if [[ -n "${BASH_SOURCE[0]:-}" && -f "${BASH_SOURCE[0]}" ]]; then
    script_dir="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
  fi

  if [[ -n "${script_dir}" && -f "${script_dir}/Cargo.toml" ]] && grep -Eq '^[[:space:]]*name[[:space:]]*=[[:space:]]*"trashit"' "${script_dir}/Cargo.toml"; then
    src_dir="${script_dir}"
    info "Building ${BIN_NAME} from local checkout (${src_dir})..."
  else
    command -v git >/dev/null 2>&1 || die "git not found and no local trashit checkout detected."
    src_dir="${TMP_DIR}/src"
    local clone_args=(clone --depth 1)
    if [[ -n "${VERSION}" ]]; then
      clone_args+=(--branch "${VERSION}")
    fi
    clone_args+=("https://github.com/${REPO}.git" "${src_dir}")
    info "Cloning https://github.com/${REPO}.git..."
    git "${clone_args[@]}"
    info "Building ${BIN_NAME} from source..."
  fi

  (cd -- "${src_dir}" && cargo build --release --locked)
  local built="${src_dir}/target/release/${BIN_NAME}"
  [[ -f "${built}" ]] || die "expected built binary at ${built} was not found"
  ARTIFACT="${built}"
}

install_binary() {
  local src_bin="$1"

  [[ -n "${PREFIX}" ]] || die "--prefix must not be empty"
  if [[ "${PREFIX}" =~ [[:cntrl:]] ]]; then
    die "--prefix contains invalid control characters"
  fi
  if [[ "${PREFIX}" != "/" ]]; then
    PREFIX="${PREFIX%/}"
  fi
  if [[ -e "${PREFIX}" && ! -d "${PREFIX}" ]]; then
    die "install prefix '${PREFIX}' exists and is not a directory"
  fi

  mkdir -p -- "${PREFIX}" || die "cannot create directory '${PREFIX}' (no sudo used; choose a writable --prefix)"
  [[ -w "${PREFIX}" ]] || die "directory '${PREFIX}' is not writable (no sudo used; choose a writable --prefix)"

  STAGE_BIN="$(mktemp "${PREFIX}/.${BIN_NAME}.XXXXXX")"
  cp -- "${src_bin}" "${STAGE_BIN}"
  chmod 0755 -- "${STAGE_BIN}"
  mv -f -- "${STAGE_BIN}" "${PREFIX}/${BIN_NAME}"
  STAGE_BIN=""
}

parse_args() {
  while [[ $# -gt 0 ]]; do
    case "$1" in
      --from-source)
        FROM_SOURCE=1
        shift
        ;;
      --prefix)
        [[ $# -ge 2 ]] || die "--prefix requires a directory argument"
        PREFIX="$2"
        shift 2
        ;;
      --prefix=*)
        PREFIX="${1#--prefix=}"
        shift
        ;;
      --version)
        [[ $# -ge 2 ]] || die "--version requires a tag argument (e.g. v1.0.0)"
        VERSION="$2"
        validate_version "${VERSION}"
        shift 2
        ;;
      --version=*)
        VERSION="${1#--version=}"
        validate_version "${VERSION}"
        shift
        ;;
      -h|--help)
        usage
        exit 0
        ;;
      *)
        die "unknown option: $1 (try --help)"
        ;;
    esac
  done
}

main() {
  parse_args "$@"
  print_banner

  TMP_DIR="$(mktemp -d "${TMPDIR:-/tmp}/trashit-install.XXXXXX")"

  ARTIFACT=""
  if [[ "${FROM_SOURCE}" -eq 0 ]]; then
    local target
    target="$(detect_target)"
    if [[ -n "${target}" ]]; then
      local rc=0
      download_release "${target}" || rc=$?
      if [[ "${rc}" -eq 1 ]]; then
        exit 1
      fi
    else
      info "No prebuilt release binary for $(uname -s)/$(uname -m); building from source."
    fi
  fi

  if [[ -z "${ARTIFACT}" ]]; then
    build_from_source
  fi

  install_binary "${ARTIFACT}"
  info "Installed ${BIN_NAME} to ${PREFIX}/${BIN_NAME}"

  case ":${PATH}:" in
    *":${PREFIX}:"*) ;;
    *)
      local quoted_prefix
      quoted_prefix="'${PREFIX//\'/\'\\\'\'}'"
      printf '\nNote: %s is not in PATH. Add it to your shell profile:\n' "${PREFIX}"
      printf '  export PATH=%s:"$PATH"\n' "${quoted_prefix}"
      ;;
  esac

  cat <<'EOF'

Next steps:
  trashit               Launch the interactive TUI
  trashit doctor        Check detected package managers and history files
  trashit scan --top 15 Inspect largest installed packages
  trashit config init   Create ~/.config/trashit/config.toml
EOF
}

main "$@"
