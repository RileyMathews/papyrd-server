release:
    #!/usr/bin/env bash
    set -euo pipefail

    release_date=$(date +%Y.%m.%d)
    commit=$(git rev-parse HEAD)
    local_tags=$(git for-each-ref --format='%(refname)' refs/tags)
    remote_tags=$(git ls-remote --tags --refs origin "refs/tags/$release_date" "refs/tags/$release_date-*")
    date_ref="refs/tags/${release_date//./\\.}"
    latest=-1

    while read -r ref; do
        if [[ $ref == "refs/tags/$release_date" && $latest == -1 ]]; then
            latest=0
        elif [[ $ref =~ ^$date_ref-([1-9][0-9]*)$ ]]; then
            suffix=${BASH_REMATCH[1]}
            if (( suffix > latest )); then
                latest=$suffix
            fi
        fi
    done <<< "$local_tags"$'\n'"$(cut -f2 <<< "$remote_tags")"

    tag=$release_date
    if (( latest >= 0 )); then
        tag="$release_date-$((latest + 1))"
    fi

    git push origin "$commit:refs/tags/$tag"
    git tag "$tag" "$commit"
