#!/bin/zsh
# Usage: ./sync-board.sh <board_id> <limit> <outdir> [with_subitems]
B=$1; L=$2; OUT=$3; SUB=$4; mkdir -p $OUT
CV='column_values { id type text value ... on MirrorValue { display_value } ... on BoardRelationValue { linked_item_ids display_value } ... on FormulaValue { display_value } ... on DependencyValue { linked_item_ids display_value } }'
FIELDS="id name state created_at updated_at group { id } creator_id $CV"
[[ -n $SUB ]] && FIELDS="$FIELDS subitems { $FIELDS }"
start=$(perl -MTime::HiRes=time -e 'printf "%.3f", time')
./q.sh "{ boards(ids:[$B]) { items_page(limit:$L) { cursor items { $FIELDS } } } complexity { query after } }" $OUT/page-0.json
cursor=$(jq -r '.data.boards[0].items_page.cursor // empty' $OUT/page-0.json); n=1
jq -c '{page:0, items:(.data.boards[0].items_page.items|length), cost:.data.complexity.query, errors}' $OUT/page-0.json
while [[ -n $cursor ]]; do
  ./q.sh "{ next_items_page(limit:$L, cursor:\"$cursor\") { cursor items { $FIELDS } } complexity { query after } }" $OUT/page-$n.json
  jq -c "{page:$n, items:(.data.next_items_page.items|length), cost:.data.complexity.query, errors}" $OUT/page-$n.json
  cursor=$(jq -r '.data.next_items_page.cursor // empty' $OUT/page-$n.json); n=$((n+1))
done
end=$(perl -MTime::HiRes=time -e 'printf "%.3f", time')
echo "pages=$n seconds=$(( end - start )) bytes=$(cat $OUT/page-*.json | wc -c)"
