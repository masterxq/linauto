#!/bin/bash
# SPDX-License-Identifier: GPL-3.0-or-later
#
# debian/build.sh [--voices] [OUT]: build the Debian packages of the
# committed HEAD in a throwaway debian:forky container, into OUT (default ../linauto-deb). ARCH
# (default: this machine's architecture) is the architecture of the packages.
# A foreign ARCH is cross-built: the container runs natively and
# dpkg-buildpackage -a ARCH uses the Debian cross toolchain and the ARCH
# libraries installed through multiarch. EMULATE=1 builds a foreign ARCH
# natively in an ARCH container under qemu-user instead, which is very slow.
# Uncommitted changes are not part of the build.
#
# The version is <workspace version>+git<commit date UTC, YYYYMMDD.HHMMSS>
# .g<commit>, so every later commit builds a higher version. The crates named
# in Cargo.lock are fetched from crates.io once (cache: LINAUTO_CRATES,
# default OUT/crates), checked against Cargo.lock and put into
# vendor/; cargo then builds without network access (debian/rules). The
# container fetches only the Debian build dependencies. DEB_BUILD_PROFILES
# is passed on (pkg.linauto.generic: without the tuxling extensions).
# LINAUTO_DOCKER_OPTS adds options to docker run (e.g. --memory=6g).
#
# --voices builds the source package linauto-voices instead (tools/voices):
# the voices linauto-voice-<language>, architecture independent. Their
# files are downloaded during the build, pinned by SHA-256. The version is
# that of tools/voices/debian/changelog with the last commit that changed
# tools/voices, so other commits leave it as it is.
set -euo pipefail
cd "$(dirname "$0")/.."
VOICES=0
[ "${1:-}" != --voices ] || { VOICES=1; shift; }
NATIVE=$(case $(uname -m) in aarch64) echo arm64 ;; x86_64) echo amd64 ;; *) uname -m ;; esac)
ARCH=${ARCH:-$NATIVE}
if [ "$ARCH" = "$NATIVE" ] || [ "${EMULATE:-0}" = 1 ]; then
	PLATFORM=$ARCH CROSS=
else
	PLATFORM=$NATIVE CROSS=$ARCH
fi
SUITE=${SUITE:-forky}
OUT=$(mkdir -p "${1:-../linauto-deb}" && cd "${1:-../linauto-deb}" && pwd)
CRATES=${LINAUTO_CRATES:-$OUT/crates}
fail() { echo "build.sh: $*" >&2; exit 1; }

[ -z "$(git status --porcelain --untracked-files=no)" ] \
	|| echo "build.sh: uncommitted changes are left out, building HEAD" >&2
if [ $VOICES = 1 ]; then
	P=linauto-voices PKGDIR=tools/voices/debian BUILD=source,all BUILDDEP=--indep-only
	PLATFORM=$NATIVE CROSS='' ARCH=all
	C=$(git log -1 --format=%H HEAD -- tools/voices)
	[ -n "$C" ] || fail "no commit with tools/voices"
	up=$(sed -n '1s/^linauto-voices (\(.*\)).*/\1/p' $PKGDIR/changelog)
	[ -n "$up" ] || fail "no version in $PKGDIR/changelog"
else
	P=linauto PKGDIR=debian BUILD=source,any BUILDDEP=--arch-only
	C=$(git rev-parse HEAD)
	up=$(sed -n '/^\[workspace\.package\]/,/^\[/s/^version = "\(.*\)"$/\1/p' Cargo.toml)
	[ -n "$up" ] || fail "no workspace version in Cargo.toml"
fi
stamp=$(TZ=UTC git log -1 --date=format-local:%Y%m%d.%H%M%S --format=%cd "$C")
rev=$(git rev-parse --short=7 "$C")
V=$up+git$stamp.g$rev
echo "$P $V for $ARCH${CROSS:+ (cross build on $NATIVE)}"

W=$(mktemp -d)
trap 'rm -rf "$W"' EXIT
S=$W/$P-$V
mkdir -p "$S"
if [ $VOICES = 1 ]; then
	git archive "$C" tools/voices | tar -x -C "$S"
	mv "$S/tools/voices/debian" "$S/debian"
else
	git archive HEAD | tar -x -C "$S"
fi

if [ $VOICES = 0 ]; then
	# The crates of Cargo.lock, each checked against its checksum there
	if grep '^source = ' Cargo.lock | grep -qv '^source = "registry+https://github.com/rust-lang/crates.io-index"$'; then
		fail "Cargo.lock names sources other than crates.io"
	fi
	mkdir -p "$CRATES" "$S/vendor"
	awk '/^\[\[package\]\]/ {if (n != "" && c != "") print n, v, c; n = v = c = ""}
		/^name = / {gsub(/"/, "", $3); n = $3} /^version = / {gsub(/"/, "", $3); v = $3}
		/^checksum = / {gsub(/"/, "", $3); c = $3} END {if (n != "" && c != "") print n, v, c}' \
		"$S/Cargo.lock" > "$W/crates"
	while read -r n v c; do
		f=$CRATES/$n-$v.crate
		if ! echo "$c  $f" | sha256sum -c --status 2>/dev/null; then
			curl -fsSL --retry 3 -o "$f.part" "https://static.crates.io/crates/$n/$n-$v.crate" || fail "crate $n $v not loadable"
			mv "$f.part" "$f"
			echo "$c  $f" | sha256sum -c --status || fail "crate $n $v does not match Cargo.lock"
		fi
		mkdir -p "$S/vendor/$n-$v"
		tar -xzf "$f" -C "$S/vendor/$n-$v" --strip-components=1
		printf '{"files":{},"package":"%s"}\n' "$c" > "$S/vendor/$n-$v/.cargo-checksum.json"
	done < "$W/crates"
	echo "$(wc -l < "$W/crates") crates in vendor/"
fi

# This build's changelog entry, dated by the commit
branch=$(git rev-parse --abbrev-ref HEAD)
{
	printf '%s (%s) %s; urgency=medium\n\n' "$P" "$V" "$SUITE"
	printf '  * Build of %s at %s.\n\n' "$branch" "$C"
	printf ' -- %s  %s\n\n' "$(sed -n 's/^Maintainer: //p' "$PKGDIR/control")" "$(git log -1 --format=%cD "$C")"
	cat "$PKGDIR/changelog"
} > "$S/debian/changelog"

docker run --rm --platform "linux/$PLATFORM" ${LINAUTO_DOCKER_OPTS:-} -e P="$P" -e V="$V" -e BUILD="$BUILD" -e BUILDDEP="$BUILDDEP" -e HUID="$(id -u)" -e HGID="$(id -g)" -e PROFILES="${DEB_BUILD_PROFILES:-}" -e CROSS="$CROSS" \
	-v "$W:/b" -v "$OUT:/out" "debian:$SUITE" sh -c '
set -eu
trap "chown -R \$HUID:\$HGID /out /b" EXIT
export DEBIAN_FRONTEND=noninteractive LC_ALL=C.UTF-8
[ -z "$CROSS" ] || dpkg --add-architecture "$CROSS"
apt-get update -qq > /tmp/apt.log 2>&1 || { tail -20 /tmp/apt.log; exit 1; }
apt-get install -y -qq --no-install-recommends build-essential dpkg-dev fakeroot ca-certificates xz-utils \
	${CROSS:+crossbuild-essential-$CROSS} >> /tmp/apt.log 2>&1 || { tail -20 /tmp/apt.log; exit 1; }
cd /b/$P-$V
apt-get build-dep -y $BUILDDEP --no-install-recommends ${CROSS:+-a $CROSS} ./ >> /tmp/apt.log 2>&1 \
	|| { tail -40 /tmp/apt.log; exit 1; }
export DEB_BUILD_OPTIONS="nocheck noautodbgsym parallel=$(nproc)" DEB_BUILD_PROFILES="$PROFILES"
dpkg-buildpackage --build=$BUILD -us -uc ${CROSS:+-a $CROSS} > /b/build.log 2>&1 || { tail -80 /b/build.log; exit 1; }
cd /b
cp ./*_$V*.deb ${P}_$V.dsc ${P}_$V.tar.* ${P}_$V*.buildinfo /out/
cp build.log /out/${P}_${V}_build.log'

cd "$OUT"
if [ $VOICES = 1 ]; then
	for l in de en; do
		[ -f "linauto-voice-${l}_${V}_all.deb" ] || fail "no linauto-voice-${l}_${V}_all.deb"
		dpkg-deb -c "linauto-voice-${l}_${V}_all.deb" > "$W/contents"
		for f in voice.onnx voice.onnx.json; do
			grep -q " \./usr/share/linauto/voices/$l/$f\$" "$W/contents" || fail "linauto-voice-$l: no $f"
		done
	done
	sha256sum -- linauto-voice*_"$V"* > SHA256SUMS."$V"
	cp SHA256SUMS."$V" SHA256SUMS
	echo "version=$V" > VERSION
	cat SHA256SUMS
	exit 0
fi
for p in linauto linauto-ui linauto-speech liblinauto-car-dev linauto-car-demo; do
	[ -f "${p}_${V}_$ARCH.deb" ] || fail "no ${p}_${V}_$ARCH.deb"
done
dpkg-deb -x "linauto_${V}_$ARCH.deb" "$W/deb"
for b in usr/bin/linauto-session usr/bin/linauto-compositor usr/sbin/linauto-usbd; do
	[ -x "$W/deb/$b" ] || fail "linauto_${V}_$ARCH.deb: $b missing"
done
sha256sum -- linauto*_"$V"* liblinauto*_"$V"* > SHA256SUMS."$V"
cp SHA256SUMS."$V" SHA256SUMS
echo "version=$V" > VERSION
cat SHA256SUMS
