#!/bin/zsh
# Usage: research/q.sh '<graphql query>' [outfile]  — token read from Keychain, never printed
TOKEN=$(security find-generic-password -s tuesday-monday -a api -w) || exit 1
BODY=$(jq -n --arg q "$1" '{query:$q}')
if [[ -n "$2" ]]; then
  curl -sS https://api.monday.com/v2 -H "Authorization: $TOKEN" -H 'Content-Type: application/json' -d "$BODY" -D "$2.headers" -o "$2"
else
  curl -sS https://api.monday.com/v2 -H "Authorization: $TOKEN" -H 'Content-Type: application/json' -d "$BODY"
fi
