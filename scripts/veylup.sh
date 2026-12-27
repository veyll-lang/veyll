#!/usr/bin/env sh
# veylup — Official Veyll + Trace toolchain installer & upgrader for Linux and macOS.
set -eu

VERSION="${VEYLL_VERSION:-latest}"
TRACE_VERSION="${VEYLL_TRACE_VERSION:-latest}"
LOOM_VERSION="${VEYLL_LOOM_VERSION:-latest}"
NO_TRACE="${VEYLL_NO_TRACE:-0}"
WITH_LOOM="${VEYLL_WITH_LOOM:-}"
NO_LOOM="${VEYLL_NO_LOOM:-0}"
FORCE="${VEYLL_FORCE:-0}"
PREFIX="${VEYLL_PREFIX:-$HOME/.veyll}"

while [ "$#" -gt 0 ]; do
  case "$1" in
    --version)       VERSION="$2"; shift 2 ;;
    --trace-version) TRACE_VERSION="$2"; shift 2 ;;
    --loom-version)  LOOM_VERSION="$2"; shift 2 ;;
    --no-trace)      NO_TRACE=1; shift 1 ;;
    --with-loom)     WITH_LOOM=1; NO_LOOM=0; shift 1 ;;
    --no-loom)       NO_LOOM=1; WITH_LOOM=0; shift 1 ;;
    --force)         FORCE=1; shift 1 ;;
    --prefix)        PREFIX="$2"; shift 2 ;;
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
BIN_DIR="${PREFIX}/bin"
mkdir -p "$BIN_DIR"

if [ "$VERSION" = "latest" ]; then
  VERSION="$(curl -fsSLI -o /dev/null -w '%{url_effective}' https://github.com/veyll-lang/veyll/releases/latest | sed 's|.*/tag/||')"
fi
if [ "$NO_TRACE" != "1" ] && [ "$TRACE_VERSION" = "latest" ]; then
  TRACE_VERSION="$(curl -fsSLI -o /dev/null -w '%{url_effective}' https://github.com/veyll-lang/trace/releases/latest | sed 's|.*/tag/||' || true)"
  if [ -z "$TRACE_VERSION" ]; then
    echo "  ! Could not resolve veyll-lang/trace latest release; skipping trace."
    NO_TRACE=1
  fi
fi

# Prompt whether to install Veyll Loom when not explicitly specified
if [ "$NO_LOOM" != "1" ] && [ -z "$WITH_LOOM" ]; then
  if [ -t 0 ]; then
    printf "  ? Install Veyll Loom package manager (loom, loom-server)? [Y/n] "
    read -r LOOM_ANS || LOOM_ANS=""
  elif [ -r /dev/tty ]; then
    printf "  ? Install Veyll Loom package manager (loom, loom-server)? [Y/n] " >/dev/tty
    read -r LOOM_ANS </dev/tty || LOOM_ANS=""
  else
    LOOM_ANS="n"
  fi
  case "$LOOM_ANS" in
    [nN]|[nN][oO]) NO_LOOM=1; WITH_LOOM=0 ;;
    *) WITH_LOOM=1 ;;
  esac
fi

if [ "$WITH_LOOM" = "1" ] && [ "$OS" = "Darwin" ]; then
  echo "  ▲ Prebuilt loom binaries for macOS are scheduled for v2.0.0; skipping loom."
  NO_LOOM=1
  WITH_LOOM=0
fi

if [ "$WITH_LOOM" = "1" ] && [ "$NO_LOOM" != "1" ] && [ "$LOOM_VERSION" = "latest" ]; then
  LOOM_VERSION="$(curl -fsSLI -o /dev/null -w '%{url_effective}' https://github.com/veyll-lang/loom/releases/latest | sed 's|.*/tag/||' || true)"
  if [ -z "$LOOM_VERSION" ] || [ "$LOOM_VERSION" = "https://github.com/veyll-lang/loom/releases" ]; then
    echo "  ! Could not resolve veyll-lang/loom latest release; skipping loom."
    NO_LOOM=1
    WITH_LOOM=0
  fi
fi

INSTALLED_VEYL=""
if [ -x "${BIN_DIR}/veyl" ]; then
  INSTALLED_VEYL="v$("${BIN_DIR}/veyl" --version 2>/dev/null | sed -n 's/.*\([0-9][0-9]*\.[0-9][0-9]*\.[0-9][0-9]*\).*/\1/p' | head -n1)"
fi

INSTALLED_TRACE=""
if [ -x "${BIN_DIR}/veyl-trace" ]; then
  INSTALLED_TRACE="v$("${BIN_DIR}/veyl-trace" --version 2>/dev/null | sed -n 's/.*\([0-9][0-9]*\.[0-9][0-9]*\.[0-9][0-9]*\).*/\1/p' | head -n1)"
fi

INSTALLED_LOOM=""
if [ -x "${BIN_DIR}/loom" ]; then
  INSTALLED_LOOM="v$("${BIN_DIR}/loom" --version 2>/dev/null | sed -n 's/.*\([0-9][0-9]*\.[0-9][0-9]*\.[0-9][0-9]*\).*/\1/p' | head -n1)"
fi

TMP_DIR="$(mktemp -d)"
trap 'rm -rf "$TMP_DIR"' EXIT

# 1. Install or upgrade Veyll core (veyl, veylc, std/)
if [ "$FORCE" != "1" ] && [ "$INSTALLED_VEYL" = "$VERSION" ] && [ -x "${BIN_DIR}/veylc" ]; then
  echo "  ● veyl ${VERSION} is already up to date"
else
  if [ -n "$INSTALLED_VEYL" ] && [ "$INSTALLED_VEYL" != "v" ]; then
    echo "  ▲ Upgrading veyl ${INSTALLED_VEYL} -> ${VERSION}..."
  else
    echo "  ▲ Installing veyl ${VERSION} (${TARGET})..."
  fi
  BASE_URL="https://github.com/veyll-lang/veyll/releases/download/${VERSION}"
  ARCHIVE="veyll-${VERSION}-${TARGET}.tar.gz"
  curl -fsSL "${BASE_URL}/${ARCHIVE}" -o "${TMP_DIR}/${ARCHIVE}"
  curl -fsSL "${BASE_URL}/SHA256SUMS" -o "${TMP_DIR}/SHA256SUMS.veyll"
  (cd "$TMP_DIR" && sha256sum -c --ignore-missing SHA256SUMS.veyll)

  mkdir -p "${TMP_DIR}/veyll-extract"
  tar -xzf "${TMP_DIR}/${ARCHIVE}" -C "${TMP_DIR}/veyll-extract" --strip-components=1
  cp "${TMP_DIR}/veyll-extract/veyl" "${BIN_DIR}/veyl"
  cp "${TMP_DIR}/veyll-extract/veylc" "${BIN_DIR}/veylc"
  chmod +x "${BIN_DIR}/veyl" "${BIN_DIR}/veylc"
  if [ -d "${TMP_DIR}/veyll-extract/std" ]; then
    rm -rf "${PREFIX}/std"
    cp -r "${TMP_DIR}/veyll-extract/std" "${PREFIX}/std"
  fi
fi

# 2. Install or upgrade Trace (veyl-trace, veyl-trace-dap)
if [ "$NO_TRACE" != "1" ]; then
  if [ "$FORCE" != "1" ] && [ "$INSTALLED_TRACE" = "$TRACE_VERSION" ]; then
    echo "  ● veyl-trace ${TRACE_VERSION} is already up to date"
  else
    if [ -n "$INSTALLED_TRACE" ] && [ "$INSTALLED_TRACE" != "v" ]; then
      echo "  ▲ Upgrading veyl-trace ${INSTALLED_TRACE} -> ${TRACE_VERSION}..."
    else
      echo "  ▲ Installing veyl-trace ${TRACE_VERSION} (${TARGET})..."
    fi
    T_BASE_URL="https://github.com/veyll-lang/trace/releases/download/${TRACE_VERSION}"
    T_ARCHIVE="veyl-trace-${TRACE_VERSION}-${TARGET}.tar.gz"
    curl -fsSL "${T_BASE_URL}/${T_ARCHIVE}" -o "${TMP_DIR}/${T_ARCHIVE}"
    curl -fsSL "${T_BASE_URL}/SHA256SUMS" -o "${TMP_DIR}/SHA256SUMS.trace"
    (cd "$TMP_DIR" && sha256sum -c --ignore-missing SHA256SUMS.trace)

    mkdir -p "${TMP_DIR}/trace-extract"
    tar -xzf "${TMP_DIR}/${T_ARCHIVE}" -C "${TMP_DIR}/trace-extract"
    find "${TMP_DIR}/trace-extract" -type f -name 'veyl-trace*' ! -name '*.1' -exec cp {} "${BIN_DIR}/" \;
    chmod +x "${BIN_DIR}"/veyl-trace* 2>/dev/null || true
  fi
fi

# 3. Install or upgrade Loom (loom, loom-server) when selected
if [ "$WITH_LOOM" = "1" ] && [ "$NO_LOOM" != "1" ]; then
  if [ "$FORCE" != "1" ] && [ "$INSTALLED_LOOM" = "$LOOM_VERSION" ] && [ -x "${BIN_DIR}/loom-server" ]; then
    echo "  ● loom ${LOOM_VERSION} is already up to date"
  else
    if [ -n "$INSTALLED_LOOM" ] && [ "$INSTALLED_LOOM" != "v" ]; then
      echo "  ▲ Upgrading loom ${INSTALLED_LOOM} -> ${LOOM_VERSION}..."
    else
      echo "  ▲ Installing loom ${LOOM_VERSION} (${TARGET})..."
    fi
    L_BASE_URL="https://github.com/veyll-lang/loom/releases/download/${LOOM_VERSION}"
    L_ARCHIVE="loom-${LOOM_VERSION}-${TARGET}.tar.gz"
    curl -fsSL "${L_BASE_URL}/${L_ARCHIVE}" -o "${TMP_DIR}/${L_ARCHIVE}"
    curl -fsSL "${L_BASE_URL}/SHA256SUMS" -o "${TMP_DIR}/SHA256SUMS.loom"
    (cd "$TMP_DIR" && sha256sum -c --ignore-missing SHA256SUMS.loom)

    mkdir -p "${TMP_DIR}/loom-extract"
    tar -xzf "${TMP_DIR}/${L_ARCHIVE}" -C "${TMP_DIR}/loom-extract"
    find "${TMP_DIR}/loom-extract" -type f \( -name 'loom' -o -name 'loom-server' \) -exec cp {} "${BIN_DIR}/" \;
    chmod +x "${BIN_DIR}/loom" "${BIN_DIR}/loom-server" 2>/dev/null || true
  fi
fi

# 4. Write toolchain metadata & verify binaries
cat > "${PREFIX}/toolchain.json" <<EOF
{
  "target": "${TARGET}",
  "veyl": "${VERSION}",
  "trace": "$([ "$NO_TRACE" = "1" ] && echo "null" || echo "${TRACE_VERSION}")",
  "loom": "$([ "$WITH_LOOM" = "1" ] && [ "$NO_LOOM" != "1" ] && echo "${LOOM_VERSION}" || echo "null")"
}
EOF

cat > "${PREFIX}/update-check.json" <<EOF
{
  "latest_veyl": "${VERSION}",
  "latest_trace": "$([ "$NO_TRACE" = "1" ] && echo "null" || echo "${TRACE_VERSION}")",
  "latest_loom": "$([ "$WITH_LOOM" = "1" ] && [ "$NO_LOOM" != "1" ] && echo "${LOOM_VERSION}" || echo "null")"
}
EOF

echo ""
echo "  ● Verified $("${BIN_DIR}/veyl" --version)"
echo "  ● Verified $("${BIN_DIR}/veylc" --version)"
if [ "$NO_TRACE" != "1" ] && [ -x "${BIN_DIR}/veyl-trace" ]; then
  echo "  ● Verified $("${BIN_DIR}/veyl-trace" --version)"
fi
if [ "$WITH_LOOM" = "1" ] && [ "$NO_LOOM" != "1" ] && [ -x "${BIN_DIR}/loom" ]; then
  echo "  ● Verified $("${BIN_DIR}/loom" --version)"
fi
echo "  Toolchain installed to ${BIN_DIR}"
echo "  Add to PATH: export PATH=\"${BIN_DIR}:\$PATH\""
