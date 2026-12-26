#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-or-later
# Fails when a text of the user interface, of the settings module or of the
# speech output has no German translation, or one that is marked as uncertain
# (fuzzy).
#   check-catalog.sh <ui directory>
set -e
cd "$1"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
export LC_ALL=C.UTF-8
bad=0
find src qml kcm -name '*.cpp' -o -name '*.h' -o -name '*.qml' | sort > "$tmp/files"
xgettext --from-code=UTF-8 -C --kde -ci18n -ki18n:1 -ki18nc:1c,2 -ki18np:1,2 -ki18ncp:1c,2,3 -ki18nd:2 -ki18ndc:2c,3 \
	-ki18ndp:2,3 -ki18ndcp:2c,3,4 -f "$tmp/files" -o "$tmp/linauto.pot" 2> "$tmp/log" || { cat "$tmp/log"; exit 1; }
for po in po/*/linauto.po; do
	msgfmt -c -o /dev/null "$po" 2> "$tmp/log" || { cat "$tmp/log"; bad=1; }
	msgmerge -q --no-fuzzy-matching "$po" "$tmp/linauto.pot" -o "$tmp/new.po"
	msgattrib --untranslated --no-obsolete "$tmp/new.po" > "$tmp/missing"
	msgattrib --only-fuzzy --no-obsolete "$po" > "$tmp/fuzzy"
	for what in missing fuzzy; do
		# Without the first block, the header
		if sed '1,/^$/d' "$tmp/$what" | grep '^#: \|^msg\|^"'; then
			echo "^ $what in $po"
			bad=1
		fi
	done
done
exit $bad
