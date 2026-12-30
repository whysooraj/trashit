#!/usr/bin/env bash
set -euo pipefail

REPO="whysooraj/trashit"
BIN_NAME="trashit"
DEFAULT_PREFIX="${HOME}/.local/bin"
CONFIG_DIR="${XDG_CONFIG_HOME:-${HOME}/.config}/trashit"
CONFIG_PATH="${CONFIG_DIR}/config.toml"
GLINT_SCENES_DIR="${XDG_DATA_HOME:-${HOME}/.local/share}/glint/scenes"

PREFIX="${DEFAULT_PREFIX}"
FROM_SOURCE=0
VERSION=""
THEME="obsidian"
DEFAULT_SORT="size_desc"
TRACK_HISTORY=1
SOURCES_CSV="native,aur,flatpak,cargo,pipx,npm,appimage"
INIT_CONFIG=0
FORCE_CONFIG=0
MODIFY_PATH=""
INSTALL_GLINT_SCENE=0
DO_UNINSTALL=0
DRY_RUN=0
ASSUME_YES=0
FORCE_INTERACTIVE=0
NO_BANNER=0
QUIET=0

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

Customizable installer for trashit (verified GitHub release binary or source build).

One-line install:
  curl -fsSL https://raw.githubusercontent.com/whysooraj/trashit/main/install.sh | bash
  curl -fsSL https://raw.githubusercontent.com/whysooraj/trashit/main/install.sh | bash -s -- --theme nord --init-config -y

Install Options:
  --prefix <dir>          Install directory (default: ~/.local/bin)
  --from-source           Build with cargo --release --locked instead of downloading
  --version <tag>         Install a specific release tag (e.g. v1.0.0)
  --modify-path           Append PATH export to detected shell rc if missing
  --no-modify-path        Never edit shell rc files
  --install-glint-scene   Link trashit animated glint scene if glint is installed
  --uninstall             Remove installed binary from --prefix
  --dry-run               Preview all actions without changing disk

Customization Options:
  --theme <name>          Default TUI theme: obsidian|amber|nord|catppuccin|mono
  --sort <mode>           Default sort: size_desc|size_asc|name_asc|date_oldest|date_newest|usage_asc|source
  --sources <csv>         Enabled sources (default: native,aur,flatpak,cargo,pipx,npm,appimage)
  --no-history            Disable shell history usage tracking in generated config
  --init-config           Write ~/.config/trashit/config.toml with chosen options
  --force-config          Overwrite existing config.toml when using --init-config

UX Options:
  -i, --interactive       Force interactive setup wizard
  -y, --yes               Non-interactive mode (accept flags/defaults)
  --no-banner             Suppress ASCII banner
  -q, --quiet             Minimize log output
  -h, --help              Show this help message
EOF
}

die() {
  printf 'error: %s\n' "$*" >&2
  exit 1
}

info() {
  if [[ "${QUIET}" -eq 0 ]]; then
    printf '%s\n' "$*" >&2
  fi
}

print_banner() {
  if [[ "${NO_BANNER}" -eq 1 || "${QUIET}" -eq 1 ]]; then
    return 0
  fi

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

validate_theme() {
  case "$1" in
    obsidian|amber|nord|catppuccin|mono) ;;
    *) die "invalid --theme '$1' (expected: obsidian, amber, nord, catppuccin, mono)" ;;
  esac
}

validate_sort() {
  case "$1" in
    size_desc|size_asc|name_asc|date_oldest|date_newest|usage_asc|source) ;;
    *) die "invalid --sort '$1' (expected: size_desc, size_asc, name_asc, date_oldest, date_newest, usage_asc, source)" ;;
  esac
}

validate_sources() {
  local csv="$1"
  local item
  IFS=',' read -r -a items <<< "${csv}"
  for item in "${items[@]}"; do
    item="${item//[[:space:]]/}"
    case "${item}" in
      native|aur|flatpak|cargo|pipx|npm|appimage) ;;
      *) die "invalid source '${item}' in --sources (allowed: native,aur,flatpak,cargo,pipx,npm,appimage)" ;;
    esac
  done
}

validate_prefix() {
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
}

prompt_line() {
  local label="$1"
  local default_val="$2"
  local reply=""
  printf '%s [%s]: ' "${label}" "${default_val}" >&2
  if ! IFS= read -r reply < /dev/tty; then
    reply=""
  fi
  if [[ -z "${reply}" ]]; then
    printf '%s' "${default_val}"
  else
    printf '%s' "${reply}"
  fi
}

prompt_yn() {
  local label="$1"
  local default_yn="$2"
  local reply=""
  printf '%s [%s]: ' "${label}" "${default_yn}" >&2
  if ! IFS= read -r reply < /dev/tty; then
    reply=""
  fi
  reply="${reply,,}"
  if [[ -z "${reply}" ]]; then
    reply="${default_yn,,}"
  fi
  case "${reply}" in
    y|yes|y/n) return 0 ;;
    *) return 1 ;;
  esac
}

run_wizard() {
  info "Interactive setup (press Enter to accept defaults):"
  PREFIX="$(prompt_line "Install directory" "${PREFIX}")"
  validate_prefix

  local mode_choice
  if [[ "${FROM_SOURCE}" -eq 1 ]]; then
    mode_choice="$(prompt_line "Install mode (release/source)" "source")"
  else
    mode_choice="$(prompt_line "Install mode (release/source)" "release")"
  fi
  case "${mode_choice,,}" in
    source|s) FROM_SOURCE=1 ;;
    *) FROM_SOURCE=0 ;;
  esac

  THEME="$(prompt_line "Default TUI theme (obsidian/amber/nord/catppuccin/mono)" "${THEME}")"
  validate_theme "${THEME}"

  DEFAULT_SORT="$(prompt_line "Default sort (size_desc/size_asc/name_asc/date_oldest/date_newest/usage_asc/source)" "${DEFAULT_SORT}")"
  validate_sort "${DEFAULT_SORT}"

  if prompt_yn "Track shell history usage heuristics? (y/n)" "Y/n"; then
    TRACK_HISTORY=1
  else
    TRACK_HISTORY=0
  fi

  SOURCES_CSV="$(prompt_line "Enabled sources (csv)" "${SOURCES_CSV}")"
  validate_sources "${SOURCES_CSV}"

  if prompt_yn "Write ${CONFIG_PATH} with these settings? (y/n)" "Y/n"; then
    INIT_CONFIG=1
  fi

  if [[ -z "${MODIFY_PATH}" ]]; then
    case ":${PATH}:" in
      *":${PREFIX}:"*) MODIFY_PATH="no" ;;
      *)
        if prompt_yn "Add ${PREFIX} to your shell PATH config? (y/n)" "Y/n"; then
          MODIFY_PATH="yes"
        else
          MODIFY_PATH="no"
        fi
        ;;
    esac
  fi

  if command -v glint >/dev/null 2>&1 || [[ -d "${GLINT_SCENES_DIR}" ]]; then
    if prompt_yn "Install animated glint scene symlink? (y/n)" "Y/n"; then
      INSTALL_GLINT_SCENE=1
    fi
  fi
  info ""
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
  validate_prefix
  mkdir -p -- "${PREFIX}" || die "cannot create directory '${PREFIX}' (no sudo used; choose a writable --prefix)"
  [[ -w "${PREFIX}" ]] || die "directory '${PREFIX}' is not writable (no sudo used; choose a writable --prefix)"

  STAGE_BIN="$(mktemp "${PREFIX}/.${BIN_NAME}.XXXXXX")"
  cp -- "${src_bin}" "${STAGE_BIN}"
  chmod 0755 -- "${STAGE_BIN}"
  mv -f -- "${STAGE_BIN}" "${PREFIX}/${BIN_NAME}"
  STAGE_BIN=""
}

write_config() {
  if [[ "${INIT_CONFIG}" -ne 1 ]]; then
    return 0
  fi
  if [[ -e "${CONFIG_PATH}" && "${FORCE_CONFIG}" -ne 1 ]]; then
    info "Config already exists at ${CONFIG_PATH} (use --force-config to overwrite)."
    return 0
  fi

  local history_bool="true"
  if [[ "${TRACK_HISTORY}" -eq 0 ]]; then
    history_bool="false"
  fi

  local src_native="false" src_aur="false" src_flatpak="false" src_cargo="false" src_pipx="false" src_npm="false" src_appimage="false"
  local item
  IFS=',' read -r -a items <<< "${SOURCES_CSV}"
  for item in "${items[@]}"; do
    case "${item//[[:space:]]/}" in
      native) src_native="true" ;;
      aur) src_aur="true" ;;
      flatpak) src_flatpak="true" ;;
      cargo) src_cargo="true" ;;
      pipx) src_pipx="true" ;;
      npm) src_npm="true" ;;
      appimage) src_appimage="true" ;;
    esac
  done

  if [[ "${DRY_RUN}" -eq 1 ]]; then
    info "[dry-run] Would write ${CONFIG_PATH} (theme=${THEME}, sort=${DEFAULT_SORT}, track_shell_history=${history_bool}, sources=${SOURCES_CSV})"
    return 0
  fi

  mkdir -p -- "${CONFIG_DIR}"
  local tmp_cfg
  tmp_cfg="$(mktemp "${CONFIG_DIR}/.config.toml.XXXXXX")"
  cat > "${tmp_cfg}" <<EOF
theme = "${THEME}"
default_sort = "${DEFAULT_SORT}"
track_shell_history = ${history_bool}

[enabled_sources]
native = ${src_native}
aur = ${src_aur}
flatpak = ${src_flatpak}
cargo = ${src_cargo}
pipx = ${src_pipx}
npm = ${src_npm}
appimage = ${src_appimage}
EOF
  chmod 0600 -- "${tmp_cfg}"
  mv -f -- "${tmp_cfg}" "${CONFIG_PATH}"
  info "Wrote config to ${CONFIG_PATH}"
}

update_shell_path() {
  case ":${PATH}:" in
    *":${PREFIX}:"*) return 0 ;;
  esac

  local quoted_prefix
  quoted_prefix="'${PREFIX//\'/\'\\\'\'}'"

  if [[ "${MODIFY_PATH}" != "yes" ]]; then
    printf '\nNote: %s is not in PATH. Add it to your shell profile:\n' "${PREFIX}"
    printf '  export PATH=%s:"$PATH"\n' "${quoted_prefix}"
    return 0
  fi

  local shell_name rc_file line
  shell_name="$(basename -- "${SHELL:-sh}")"
  case "${shell_name}" in
    zsh) rc_file="${HOME}/.zshrc"; line="export PATH=${quoted_prefix}:\"\$PATH\"" ;;
    fish) rc_file="${XDG_CONFIG_HOME:-${HOME}/.config}/fish/config.fish"; line="fish_add_path ${quoted_prefix}" ;;
    *) rc_file="${HOME}/.bashrc"; line="export PATH=${quoted_prefix}:\"\$PATH\"" ;;
  esac

  if [[ "${DRY_RUN}" -eq 1 ]]; then
    info "[dry-run] Would append PATH entry to ${rc_file}: ${line}"
    return 0
  fi

  mkdir -p -- "$(dirname -- "${rc_file}")"
  if [[ -f "${rc_file}" ]] && grep -Fq "# added by trashit installer" "${rc_file}"; then
    info "PATH entry already present in ${rc_file}"
    return 0
  fi
  printf '\n# added by trashit installer\n%s\n' "${line}" >> "${rc_file}"
  info "Added ${PREFIX} to ${rc_file}"
}

install_glint_scene() {
  if [[ "${INSTALL_GLINT_SCENE}" -ne 1 ]]; then
    return 0
  fi
  local script_dir=""
  if [[ -n "${BASH_SOURCE[0]:-}" && -f "${BASH_SOURCE[0]}" ]]; then
    script_dir="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
  fi
  local scene_src="${script_dir}/assets/glint_trashit.py"
  if [[ ! -f "${scene_src}" ]]; then
    info "Skipping glint scene (assets/glint_trashit.py not found locally)."
    return 0
  fi
  if [[ "${DRY_RUN}" -eq 1 ]]; then
    info "[dry-run] Would symlink ${scene_src} -> ${GLINT_SCENES_DIR}/trashit.py"
    return 0
  fi
  mkdir -p -- "${GLINT_SCENES_DIR}"
  ln -sf -- "${scene_src}" "${GLINT_SCENES_DIR}/trashit.py"
  info "Linked glint scene at ${GLINT_SCENES_DIR}/trashit.py (run: glint show trashit)"
}

parse_args() {
  while [[ $# -gt 0 ]]; do
    case "$1" in
      --from-source) FROM_SOURCE=1; shift ;;
      --prefix) [[ $# -ge 2 ]] || die "--prefix requires a directory"; PREFIX="$2"; shift 2 ;;
      --prefix=*) PREFIX="${1#--prefix=}"; shift ;;
      --version) [[ $# -ge 2 ]] || die "--version requires a tag"; VERSION="$2"; validate_version "${VERSION}"; shift 2 ;;
      --version=*) VERSION="${1#--version=}"; validate_version "${VERSION}"; shift ;;
      --theme) [[ $# -ge 2 ]] || die "--theme requires a name"; THEME="$2"; validate_theme "${THEME}"; shift 2 ;;
      --theme=*) THEME="${1#--theme=}"; validate_theme "${THEME}"; shift ;;
      --sort) [[ $# -ge 2 ]] || die "--sort requires a mode"; DEFAULT_SORT="$2"; validate_sort "${DEFAULT_SORT}"; shift 2 ;;
      --sort=*) DEFAULT_SORT="${1#--sort=}"; validate_sort "${DEFAULT_SORT}"; shift ;;
      --sources) [[ $# -ge 2 ]] || die "--sources requires a csv list"; SOURCES_CSV="$2"; validate_sources "${SOURCES_CSV}"; shift 2 ;;
      --sources=*) SOURCES_CSV="${1#--sources=}"; validate_sources "${SOURCES_CSV}"; shift ;;
      --no-history) TRACK_HISTORY=0; shift ;;
      --init-config) INIT_CONFIG=1; shift ;;
      --force-config) INIT_CONFIG=1; FORCE_CONFIG=1; shift ;;
      --modify-path) MODIFY_PATH="yes"; shift ;;
      --no-modify-path) MODIFY_PATH="no"; shift ;;
      --install-glint-scene) INSTALL_GLINT_SCENE=1; shift ;;
      --uninstall) DO_UNINSTALL=1; shift ;;
      --dry-run) DRY_RUN=1; shift ;;
      -i|--interactive) FORCE_INTERACTIVE=1; shift ;;
      -y|--yes) ASSUME_YES=1; shift ;;
      --no-banner) NO_BANNER=1; shift ;;
      -q|--quiet) QUIET=1; shift ;;
      -h|--help) usage; exit 0 ;;
      *) die "unknown option: $1 (try --help)" ;;
    esac
  done
}

main() {
  parse_args "$@"
  validate_prefix
  print_banner

  if [[ "${DO_UNINSTALL}" -eq 1 ]]; then
    local target_bin="${PREFIX}/${BIN_NAME}"
    if [[ ! -e "${target_bin}" && ! -L "${target_bin}" ]]; then
      info "Nothing to uninstall at ${target_bin}"
      exit 0
    fi
    if [[ "${DRY_RUN}" -eq 1 ]]; then
      info "[dry-run] Would remove ${target_bin}"
      exit 0
    fi
    rm -f -- "${target_bin}"
    info "Removed ${target_bin}"
    exit 0
  fi

  if [[ "${FORCE_INTERACTIVE}" -eq 1 ]] || { [[ "${ASSUME_YES}" -eq 0 && -r /dev/tty && -t 2 ]]; }; then
    run_wizard
  fi

  if [[ "${DRY_RUN}" -eq 1 ]]; then
    info "[dry-run] mode=$([[ ${FROM_SOURCE} -eq 1 ]] && echo source || echo release) prefix=${PREFIX} version=${VERSION:-latest}"
    write_config
    update_shell_path
    install_glint_scene
    exit 0
  fi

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

  write_config
  update_shell_path
  install_glint_scene

  if [[ "${QUIET}" -eq 0 ]]; then
    cat <<'EOF'

Next steps:
  trashit               Launch the interactive TUI
  trashit doctor        Check detected package managers and history files
  trashit scan --top 15 Inspect largest installed packages
  trashit config show   Inspect active configuration
EOF
  fi
}

main "$@"
