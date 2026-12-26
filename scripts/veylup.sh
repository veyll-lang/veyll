#!/usr/bin/env sh
# veylup — Official Veyll toolchain installer for Linux and macOS.
set -eu

VERSION="${VEYLL_VERSION:-latest}"
PREFIX="${VEYLL_PREFIX:-$HOME/.veyll}"

while [ "$#" -gt 0 ]; do
  case "$1" in
    --version) VERSION="$2"; shift 2 ;;
    --prefix)  PREFIX="$2"; shift 2 ;;
    *) echo "Unknown option: $1" >&2; exit 1 ;;
  esac
done

OS="$(uname -s)"
ARCH="$(uname -m)"

case "$OS" in
  Linux)  OS_TAG="unknown-linux-gnu" ;;
  Darwin) OS_TAG="apple-darwin" ;;
  *) echo "Unsupported OS: $OS" >&2; exit 1 ;;
esac

case "$ARCH" in
  x86_64|amd64) ARCH_TAG="x86_64" ;;
  arm64|aarch64) ARCH_TAG="aarch64" ;;
  *) echo "Unsupported architecture: $ARCH" >&2; exit 1 ;;
esac

TARGET="${ARCH_TAG}-${OS_TAG}"
if [ "$VERSION" = "latest" ]; then
  VERSION="$(curl -fsSLI -o /dev/null -w '%{url_effective}' https://github.com/veyll-lang/veyll/releases/latest | sed 's|.*/tag/||')"
fi
BASE_URL="https://github.com/veyll-lang/veyll/releases/download/${VERSION}"
ARCHIVE="veyll-${VERSION}-${TARGET}.tar.gz"

TMP_DIR="$(mktemp -d)"
trap 'rm -rf "$TMP_DIR"' EXIT

echo "Downloading ${BASE_URL}/${ARCHIVE}..."
curl -fsSL "${BASE_URL}/${ARCHIVE}" -o "${TMP_DIR}/${ARCHIVE}"
curl -fsSL "${BASE_URL}/SHA256SUMS" -o "${TMP_DIR}/SHA256SUMS"

(cd "$TMP_DIR" && sha256sum -c --ignore-missing SHA256SUMS)

mkdir -p "${PREFIX}/bin"
tar -xzf "${TMP_DIR}/${ARCHIVE}" -C "${PREFIX}" --strip-components=1
mv "${PREFIX}/veyl" "${PREFIX}/bin/veyl" 2>/dev/null || true
mv "${PREFIX}/veylc" "${PREFIX}/bin/veylc" 2>/dev/null || true
chmod +x "${PREFIX}/bin/veyl" "${PREFIX}/bin/veylc"

echo ""
echo "  ● Veyll installed to ${PREFIX}/bin"
echo "  Add to PATH: export PATH=\"${PREFIX}/bin:\$PATH\""
