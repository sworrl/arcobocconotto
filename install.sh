#!/usr/bin/env sh
set -eu

REPO_SLUG="sworrl/arcobocconotto"
VERSION="latest"
INSTALL_DIR="${HOME}/.local/bin"
NO_START=0
FROM_SOURCE=0
UNINSTALL=0

while [ "$#" -gt 0 ]; do
    case "$1" in
        --version)
            VERSION="$2"
            shift 2
            ;;
        --dir)
            INSTALL_DIR="$2"
            shift 2
            ;;
        --no-start)
            NO_START=1
            shift
            ;;
        --from-source)
            FROM_SOURCE=1
            shift
            ;;
        --uninstall)
            UNINSTALL=1
            shift
            ;;
        -h|--help)
            echo "Usage: install.sh [--version TAG] [--dir PATH] [--no-start] [--from-source] [--uninstall]"
            exit 0
            ;;
        *)
            echo "Unknown option: $1" >&2
            exit 1
            ;;
    esac
done

if [ "$UNINSTALL" -eq 1 ]; then
    systemctl --user disable --now rgb-tray.service arcobocconotto.service 2>/dev/null || true
    rm -f "${HOME}/.config/systemd/user/arcobocconotto.service" \
          "${HOME}/.config/systemd/user/rgb-tray.service" \
          "${HOME}/.local/share/applications/rgb-tray.desktop" \
          "${HOME}/.config/autostart/rgb-tray.desktop"
    systemctl --user daemon-reload 2>/dev/null || true
    for bin in arcobocconotto rgb-tray rgbctl redragon-bridge arcobocconotto.ico; do
        rm -f "${INSTALL_DIR}/${bin}"
    done
    echo "Removed arcobocconotto from ${INSTALL_DIR}"
    exit 0
fi

OS="$(uname -s)"
ARCH="$(uname -m)"
if [ "$OS" != "Linux" ]; then
    echo "install.sh targets Linux. On Windows, run:" >&2
    echo "  irm https://raw.githubusercontent.com/${REPO_SLUG}/main/install.ps1 | iex" >&2
    exit 1
fi

TMPDIR_WORK="$(mktemp -d "${TMPDIR:-/tmp}/arcobocconotto-install.XXXXXX")"
trap 'rm -rf "$TMPDIR_WORK"' EXIT INT TERM

install_from_source() {
    command -v git >/dev/null 2>&1 || { echo "git is required for source build." >&2; exit 1; }
    command -v cargo >/dev/null 2>&1 || { echo "cargo (Rust toolchain) is required for source build." >&2; exit 1; }
    echo "Building arcobocconotto from source..."
    git clone --depth 1 "https://github.com/${REPO_SLUG}.git" "${TMPDIR_WORK}/src"
    if [ "$NO_START" -eq 1 ]; then
        bash "${TMPDIR_WORK}/src/rust/dist/install.sh" --install --dir "$INSTALL_DIR" --no-start
    else
        bash "${TMPDIR_WORK}/src/rust/dist/install.sh" --install --dir "$INSTALL_DIR"
    fi
}

if [ "$FROM_SOURCE" -eq 1 ] || [ "$ARCH" != "x86_64" ]; then
    install_from_source
    exit 0
fi

if [ "$VERSION" = "latest" ]; then
    BASE_URL="https://github.com/${REPO_SLUG}/releases/latest/download"
else
    BASE_URL="https://github.com/${REPO_SLUG}/releases/download/${VERSION}"
fi

TAR_NAME="arcobocconotto-linux-x86_64.tar.gz"
SETUP_NAME="arcobocconotto-setup-linux-x86_64"
SUMS_NAME="SHA256SUMS-linux.txt"

DOWNLOADED=0
if curl -fsSL -o "${TMPDIR_WORK}/${TAR_NAME}" "${BASE_URL}/${TAR_NAME}" 2>/dev/null; then
    DOWNLOADED=1
fi

if [ "$DOWNLOADED" -eq 0 ]; then
    echo "No prebuilt Linux release tarball found at ${BASE_URL}/${TAR_NAME}; falling back to source build."
    install_from_source
    exit 0
fi

if curl -fsSL -o "${TMPDIR_WORK}/${SUMS_NAME}" "${BASE_URL}/${SUMS_NAME}" 2>/dev/null && command -v sha256sum >/dev/null 2>&1; then
    EXPECTED="$(awk -v f="$TAR_NAME" '$2 == f {print $1}' "${TMPDIR_WORK}/${SUMS_NAME}")"
    if [ -n "$EXPECTED" ]; then
        ACTUAL="$(sha256sum "${TMPDIR_WORK}/${TAR_NAME}" | awk '{print $1}')"
        if [ "$ACTUAL" != "$EXPECTED" ]; then
            echo "SHA-256 mismatch for ${TAR_NAME} (expected ${EXPECTED}, got ${ACTUAL})" >&2
            exit 1
        fi
        echo "SHA-256 verified (${ACTUAL})"
    fi
fi

mkdir -p "${TMPDIR_WORK}/extract" "$INSTALL_DIR"
tar -xzf "${TMPDIR_WORK}/${TAR_NAME}" -C "${TMPDIR_WORK}/extract"

if curl -fsSL -o "${TMPDIR_WORK}/${SETUP_NAME}" "${BASE_URL}/${SETUP_NAME}" 2>/dev/null; then
    chmod 0755 "${TMPDIR_WORK}/${SETUP_NAME}"
    if [ "$NO_START" -eq 1 ]; then
        "${TMPDIR_WORK}/${SETUP_NAME}" install --quiet --dir "$INSTALL_DIR" --from-dir "${TMPDIR_WORK}/extract" --no-start
    else
        "${TMPDIR_WORK}/${SETUP_NAME}" install --quiet --dir "$INSTALL_DIR" --from-dir "${TMPDIR_WORK}/extract"
    fi
else
    for bin in arcobocconotto rgb-tray rgbctl redragon-bridge; do
        if [ -f "${TMPDIR_WORK}/extract/${bin}" ]; then
            install -m 0755 "${TMPDIR_WORK}/extract/${bin}" "${INSTALL_DIR}/${bin}"
        fi
    done
    if [ -f "${TMPDIR_WORK}/extract/arcobocconotto.ico" ]; then
        cp -f "${TMPDIR_WORK}/extract/arcobocconotto.ico" "${INSTALL_DIR}/arcobocconotto.ico"
    fi
    echo "Installed binaries to ${INSTALL_DIR}"
fi

echo "Done. WebUI: http://127.0.0.1:8000/"
