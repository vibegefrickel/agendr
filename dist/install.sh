#!/bin/sh
# agendr installer, uploaded as a release asset by `just publish`.
# Generated from packaging/install.sh.in; 1.0.5 and 468b298e197e752dc6b5eb95af4f9e0ca3c07b93c4396ebe64068e1e8b8ee0db are filled in.
set -eu

main() {
  [ "$(uname -s)" = "Darwin" ] || { echo "agendr is macOS-only"; exit 1; }
  url="https://codeberg.org/webgefrickel/agendr/releases/download/v1.0.5/agendr-macos.tar.gz"
  prefix="${PREFIX:-$HOME/.local}"
  tmp=$(mktemp -d)
  trap 'rm -rf "$tmp"' EXIT
  curl -fsSL -o "$tmp/agendr.tar.gz" "$url" || {
    echo "agendr: download failed: $url" >&2
    exit 1
  }
  echo "468b298e197e752dc6b5eb95af4f9e0ca3c07b93c4396ebe64068e1e8b8ee0db  $tmp/agendr.tar.gz" | shasum -a 256 -c - >/dev/null 2>&1 || {
    echo "agendr: checksum mismatch for $url, nothing installed" >&2
    exit 1
  }
  # The archive is a prefix: bin/agendr finds its helper in ../libexec/agendr/.
  mkdir -p "$prefix"
  tar -xzf "$tmp/agendr.tar.gz" -C "$prefix" bin/agendr libexec/agendr/agendr-service
  echo "Installed agendr 1.0.5 to $prefix/bin"
  case ":$PATH:" in
    *":$prefix/bin:"*) ;;
    *) shown=$(printf '%s' "$prefix/bin" | sed "s#^$HOME#\\\$HOME#")
       echo "Note: $prefix/bin is not on your PATH; add this line to ~/.zshrc:"
       echo "  export PATH=\"$shown:\$PATH\"" ;;
  esac
  echo "Next: run 'agendr doctor', then 'agendr'. On first launch, macOS asks for Calendar access."
}

main "$@"
