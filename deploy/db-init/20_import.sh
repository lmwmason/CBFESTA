#!/bin/sh
# One-time data import on first start. SEED_SQL_GZ_B64 is a private env var (it holds password hashes), never committed.
[ -z "$SEED_SQL_GZ_B64" ] && exit 0
echo "$SEED_SQL_GZ_B64" | base64 -d | gunzip | psql -v ON_ERROR_STOP=1 -U "$POSTGRES_USER" -d "$POSTGRES_DB" -q
