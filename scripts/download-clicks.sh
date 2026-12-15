#!/usr/bin/env bash
# Download-button clicks on the site over the last N days (default 30).
# Needs `npx cf@latest auth login` once.
set -euo pipefail

days="${1:-30}"
cf() { npx --yes cf@latest "$@" 2>/dev/null | sed -n '/^[{[]/,$p'; }

if [[ -z "${CLOUDFLARE_ACCOUNT_ID:-}" ]]; then
  CLOUDFLARE_ACCOUNT_ID=$(cf zones list | python3 -c 'import json,sys; print(next(z["account"]["id"] for z in json.load(sys.stdin) if z["name"] == "danielguzman.io"))')
  export CLOUDFLARE_ACCOUNT_ID
fi

cf analytics-engine sql query --body "
  SELECT blob1 AS button, blob2 AS lang, blob3 AS country, SUM(_sample_interval) AS clicks
  FROM twiins_downloads
  WHERE timestamp > NOW() - INTERVAL '$days' DAY
  GROUP BY button, lang, country
  ORDER BY clicks DESC
  FORMAT JSON" | python3 -c '
import json, sys
rows = json.load(sys.stdin)["data"]
total = sum(int(row["clicks"]) for row in rows)
print("Download clicks, last %s days: %d" % (sys.argv[1], total))
for row in rows:
    print("  %5d  %-8s %-3s %s" % (int(row["clicks"]), row["button"], row["lang"] or "-", row["country"] or "-"))
' "$days"
