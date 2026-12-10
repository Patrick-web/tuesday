#!/bin/zsh
./q.sh "{ boards(ids:[$1]) { id name type columns { id type settings_str } items_page(limit:100) { items { id column_values { id type text value ... on MirrorValue { display_value } ... on BoardRelationValue { linked_item_ids display_value } ... on FormulaValue { display_value } ... on DependencyValue { linked_item_ids display_value } } } } } }" fixtures/samples/$1.json
