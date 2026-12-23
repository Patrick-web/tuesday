#!/bin/zsh
g=$1; ./q.sh "{ boards(ids:[${BOARD_ID:?set BOARD_ID to the board to read}]) { groups(ids:[\"$g\"]) { items_page(limit:500) { cursor items { id name state updated_at group { id } column_values { id type value } } } } } }" fixtures/by-group/$g.json
