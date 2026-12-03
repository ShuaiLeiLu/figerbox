"""Back up the retired SQLite database and emit a checked PostgreSQL import."""

import re
import sqlite3
import sys
from pathlib import Path


def identifier(value):
    if not re.fullmatch(r"[a-z_][a-z0-9_]*", value):
        raise ValueError("Unexpected database identifier")
    return f'"{value}"'


def copy_value(value):
    if value is None:
        return r"\N"
    if isinstance(value, bytes):
        raise ValueError("Unexpected binary data in the legacy database")
    text = str(value)
    if "\x00" in text:
        raise ValueError("Legacy text contains an unsupported NUL character")
    return (
        text.replace("\\", "\\\\")
        .replace("\t", r"\t")
        .replace("\n", r"\n")
        .replace("\r", r"\r")
    )


def assert_count(table, expected):
    print(
        f'DO $$ BEGIN IF (SELECT COUNT(*) FROM {table}) <> {expected} THEN '
        f"RAISE EXCEPTION 'Unexpected row count in {table}'; END IF; END $$;"
    )


def migrate(source, backup):
    with sqlite3.connect(source.as_uri() + "?mode=ro", uri=True) as db:
        with sqlite3.connect(backup) as snapshot:
            db.backup(snapshot)
            if snapshot.execute("PRAGMA quick_check").fetchone() != ("ok",):
                raise ValueError("Legacy database integrity check failed")

            print("BEGIN; SET LOCAL ROLE fingerbox;")
            tables = snapshot.execute(
                "SELECT name FROM sqlite_master "
                "WHERE type = 'table' AND substr(name, 1, 7) != 'sqlite_' ORDER BY name"
            ).fetchall()
            total = 0
            for (name,) in tables:
                table = identifier(name)
                count = snapshot.execute(f"SELECT COUNT(*) FROM {table}").fetchone()[0]
                assert_count(table, 0)
                if not count:
                    continue
                rows = snapshot.execute(f"SELECT * FROM {table}")
                columns = ", ".join(identifier(column[0]) for column in rows.description)
                print(f"COPY {table} ({columns}) FROM STDIN;")
                for row in rows:
                    print("\t".join(map(copy_value, row)))
                print(r"\.")
                assert_count(table, count)
                if name in {"open_logs", "operation_logs", "rpa_logs"}:
                    print(
                        f"SELECT setval(pg_get_serial_sequence('{name}', 'id'), "
                        f"(SELECT MAX(id) FROM {table}));"
                    )
                total += count
            print("COMMIT;")
            print(f"Migrated {total} rows across {len(tables)} tables.", file=sys.stderr)


if __name__ == "__main__":
    migrate(Path(sys.argv[1]).resolve(strict=True), Path(sys.argv[2]))
