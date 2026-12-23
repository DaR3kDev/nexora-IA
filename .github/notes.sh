#!/bin/sh
# Escribe la parte de CHANGELOG.md de una versión; falla si no hay nada escrito.
# Uso: sh .github/notes.sh 0.2.0
notes=$(awk -v v="$1" '
    { sub(/\r$/, "") }
    /^## / { on = ($2 == v); next }
    on { print }
' CHANGELOG.md | sed '/./,$!d')
if [ -z "$notes" ]; then
    echo "::error::CHANGELOG.md no cuenta nada de la versión $1" >&2
    exit 1
fi
printf '%s\n' "$notes"
