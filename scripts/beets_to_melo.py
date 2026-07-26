import sqlite3
from pathlib import Path


def migrate(beets_path: str, melo_path: str) -> None:
    """将精简版 beets 数据库迁移到 Melo 数据库。

    参数:
    - beets_path: 源 beets SQLite 数据库路径
    - melo_path: 目标 Melo SQLite 数据库路径

    返回:
    - None
    """
    src = sqlite3.connect(beets_path)
    dst = sqlite3.connect(melo_path)

    # 目标库可能已由 melo db init 建好完整 schema（无 DEFAULT），
    # 也可能是空库。IF NOT EXISTS + 显式时间戳，两种场景都能写。
    dst.executescript(
        """
        CREATE TABLE IF NOT EXISTS artists (
            id INTEGER PRIMARY KEY,
            name TEXT NOT NULL,
            sort_name TEXT,
            search_name TEXT NOT NULL,
            created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
            updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
        );
        CREATE TABLE IF NOT EXISTS albums (
            id INTEGER PRIMARY KEY,
            title TEXT NOT NULL,
            album_artist_id INTEGER,
            year INTEGER,
            source_dir TEXT,
            created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
            updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
        );
        CREATE TABLE IF NOT EXISTS songs (
            id INTEGER PRIMARY KEY,
            path TEXT NOT NULL UNIQUE,
            title TEXT NOT NULL,
            artist_id INTEGER,
            album_id INTEGER,
            track_no INTEGER,
            disc_no INTEGER,
            duration_seconds REAL,
            genre TEXT,
            lyrics TEXT,
            lyrics_source_kind TEXT NOT NULL DEFAULT 'embedded',
            lyrics_source_path TEXT,
            lyrics_format TEXT,
            lyrics_updated_at TEXT,
            format TEXT,
            bitrate INTEGER,
            sample_rate INTEGER,
            bit_depth INTEGER,
            channels INTEGER,
            file_size INTEGER NOT NULL DEFAULT 0,
            file_mtime INTEGER NOT NULL DEFAULT 0,
            added_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
            scanned_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
            organized_at TEXT,
            last_organize_rule TEXT,
            updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
        );
        """
    )

    artist_map: dict[str, int] = {}
    album_map: dict[int, int] = {}

    for (artist,) in src.execute(
        "SELECT DISTINCT artist FROM items WHERE artist IS NOT NULL AND artist != ''"
    ):
        dst.execute(
            """
            INSERT INTO artists (name, sort_name, search_name, created_at, updated_at)
            VALUES (?, ?, ?, datetime('now'), datetime('now'))
            """,
            (artist, artist, artist.lower()),
        )
        artist_map[artist] = dst.execute("SELECT last_insert_rowid()").fetchone()[0]

    for album_id, title, year, artpath in src.execute(
        "SELECT id, album, year, artpath FROM albums"
    ):
        source_dir = str(Path(artpath).parent) if artpath else None
        dst.execute(
            """
            INSERT INTO albums (title, year, source_dir, created_at, updated_at)
            VALUES (?, ?, ?, datetime('now'), datetime('now'))
            """,
            (title, year, source_dir),
        )
        album_map[album_id] = dst.execute("SELECT last_insert_rowid()").fetchone()[0]

    for row in src.execute(
        "SELECT path, album_id, title, artist, track, disc, length, genre, lyrics, format, bitrate, samplerate, bitdepth, channels FROM items"
    ):
        (
            path,
            album_id,
            title,
            artist,
            track,
            disc,
            length,
            genre,
            lyrics,
            fmt,
            bitrate,
            samplerate,
            bitdepth,
            channels,
        ) = row
        dst.execute(
            """
            INSERT INTO songs (
                path, title, artist_id, album_id, track_no, disc_no, duration_seconds,
                genre, lyrics, lyrics_source_kind, format, bitrate, sample_rate, bit_depth,
                channels, file_size, file_mtime, added_at, scanned_at, updated_at
            ) VALUES (
                ?, ?, ?, ?, ?, ?, ?, ?, ?, 'embedded', ?, ?, ?, ?, ?, 0, 0,
                datetime('now'), datetime('now'), datetime('now')
            )
            """,
            (
                path,
                title,
                artist_map.get(artist),
                album_map.get(album_id),
                track,
                disc,
                length,
                genre,
                lyrics,
                fmt,
                bitrate,
                samplerate,
                bitdepth,
                channels,
            ),
        )

    dst.commit()
    src.close()
    dst.close()


def main() -> None:
    """命令行入口：供 `melo db import-beets` 薄包装调用。

    参数:
    - 无（从 argv 读取）

    返回:
    - None
    """
    import argparse
    import json
    import sys

    parser = argparse.ArgumentParser(description="Migrate a beets SQLite library into Melo")
    parser.add_argument("--src", required=True, help="source beets.db path")
    parser.add_argument("--dest", required=True, help="destination melo.db path")
    parser.add_argument(
        "--dry-run",
        action="store_true",
        help="print plan only; do not write the destination database",
    )
    args = parser.parse_args()

    src = Path(args.src)
    dest = Path(args.dest)
    if not src.is_file():
        print(f"beets database not found: {src}", file=sys.stderr)
        raise SystemExit(2)

    if args.dry_run:
        print(
            json.dumps(
                {
                    "ok": True,
                    "dry_run": True,
                    "src": str(src),
                    "dest": str(dest),
                },
                ensure_ascii=False,
            )
        )
        return

    migrate(str(src), str(dest))
    print(
        json.dumps(
            {
                "ok": True,
                "dry_run": False,
                "src": str(src),
                "dest": str(dest),
            },
            ensure_ascii=False,
        )
    )


if __name__ == "__main__":
    main()
