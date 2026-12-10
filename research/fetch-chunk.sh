#!/bin/zsh
ids=$(paste -sd, - < $1); ./q.sh "{ items(ids:[$ids], limit:100) { id name state updated_at group { id } column_values { id type value } } }" fixtures/by-chunk/$(basename $1).json
