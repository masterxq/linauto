#!/bin/sh
# crate-licenses.sh <crate dir>...: license field and license files of every crate in the given
# directories (vendor/, third_party/), for
# /usr/share/doc/linauto/crate-licenses.txt (the binary links the crates statically).
set -eu
for d in $(for top in "$@"; do printf '%s\n' "$top"/*/; done); do
	d=${d%/}
	l=$(sed -n '/^\[package\]/,/^\[/s/^license = "\(.*\)"$/\1/p' "$d/Cargo.toml" | sed -n 1p)
	printf '==== %s (%s)\n' "$(basename "$d")" "${l:-see license file}"
	found=0
	for f in "$d"/LICEN[CS]E* "$d"/COPYING* "$d"/UNLICENSE* "$d"/license* "$d"/NOTICE*; do
		[ -f "$f" ] || continue
		printf -- '---- %s\n' "${f#"$d"/}"
		cat "$f"
		found=1
	done
	[ $found = 1 ] || echo "(no license file in the crate)"
	echo
done
