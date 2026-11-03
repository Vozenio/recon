#!/bin/sh
# Build on the target Linux system so native libraries and the ELF target agree.
set -eu
cd "$(dirname "$0")/.."

if [ "$(uname -s)" != Linux ]; then
    echo 'Run this script on Linux, not macOS or Windows.' >&2
    exit 1
fi
case "$(uname -m)" in
    x86_64) architecture=x86_64; machine='Advanced Micro Devices X86-64' ;;
    aarch64) architecture=aarch64; machine=AArch64 ;;
    *) echo 'Unsupported Linux CPU architecture.' >&2; exit 1 ;;
esac

cargo build --release --locked
binary=target/release/recon
# Reject a stale or cross-compiled executable before it can be labelled as native.
LC_ALL=C readelf -h "$binary" | grep -F "$machine" >/dev/null
libraries=$(LC_ALL=C ldd "$binary")
if printf '%s\n' "$libraries" | grep -F 'not found' >/dev/null; then
    printf 'Missing runtime libraries:\n%s\n' "$libraries" >&2
    exit 1
fi

version=$(python3 -c 'import tomllib; print(tomllib.load(open("Cargo.toml", "rb"))["package"]["version"])')
dist=target/linux-dist
mkdir -p "$dist"
staging=$(mktemp -d target/linux-package.XXXXXX)
trap 'rm -rf "$staging"' EXIT HUP INT TERM
mkdir -p "$staging/Recon"
install -m 755 "$binary" "$staging/Recon/recon"
install -m 644 icon/recon.png "$staging/Recon/recon.png"
cat > "$staging/Recon/README.txt" <<EOF
Recon $version for Linux $architecture

Extract this archive and run ./Recon/recon in a graphical Wayland or X11 session.
No Rust or Node.js installation is needed. A working Vulkan graphics driver and
the native shared libraries listed in runtime-libraries.txt are required.
This x86_64 package was built on the machine that ran this script; other distributions
are not verified. This is a portable archive, not a system installer.

Linux desktop integration is experimental. Automatic updates are unavailable;
download a new archive and replace the application to upgrade. Settings and
projects are stored outside the application directory and are preserved.
Primary shortcuts use Ctrl; Repeater tabs use Alt+1 through Alt+9.
Import proxy certificates explicitly using your distribution/browser's tools.

Downloads and help: https://recon.vozen.io
Issues: https://github.com/Vozenio/recon/issues
EOF
printf '%s\n' "$libraries" > "$staging/Recon/runtime-libraries.txt"

archive="Recon-$version-linux-$architecture.tar.gz"
alias="Recon-linux-$architecture.tar.gz"
# Only replace this architecture's generated packages, including older versions.
rm -f "$dist"/Recon-*-linux-"$architecture".tar.gz "$dist/$alias"
tar -czf "$dist/$archive" -C "$staging" Recon
tar -tzf "$dist/$archive" >/dev/null
cp "$dist/$archive" "$dist/$alias"
(
    cd "$dist"
    sha256sum "$archive" "$alias" > SHA256SUMS-linux.txt
    sha256sum --check SHA256SUMS-linux.txt
)
echo "built $dist/$archive"
