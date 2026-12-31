#!/usr/bin/env bash
# Deploy the docs to gh-pages: deploy-docs.sh <version> [alias]
#
# With an alias, the alias also becomes the site's default version.
#
# The benchmark jobs in ci.yml push to gh-pages too, so the branch can move
# while the docs build. A rejected push is retried on top of the new tip. Any
# other failure, such as a broken build, stops the script right away.
set -euo pipefail

attempts=5
for ((attempt = 1; attempt <= attempts; attempt++)); do
  # Drop the commits of a rejected attempt; mike starts from origin/gh-pages
  # when there is no local branch.
  git update-ref -d refs/heads/gh-pages
  git fetch origin +refs/heads/gh-pages:refs/remotes/origin/gh-pages

  uv run -- mike deploy --update-aliases "$@"
  if [ "$#" -gt 1 ]; then
    uv run -- mike set-default "$2"
  fi

  if git push origin refs/heads/gh-pages:refs/heads/gh-pages; then
    exit 0
  fi
  echo "Push to gh-pages failed (attempt $attempt of $attempts)"
  sleep $((attempt * 2))
done

exit 1
