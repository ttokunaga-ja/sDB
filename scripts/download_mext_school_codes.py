#!/usr/bin/env python3
"""Download one complete MEXT school-code release and validate its coverage.

The page lists several releases (year x provisional/confirmed). Each release is split
into an arbitrary number of CSV parts, so a part's role is decided from its content
(school types and prefectures), never from its position on the page.

Higher-education lists of every published release are kept as well: school codes are
permanent, so the names a code has carried over the years are the official evidence
for renames.
"""

from __future__ import annotations

import argparse
import csv
import hashlib
import re
from collections import Counter
from dataclasses import asdict, dataclass, field
from html.parser import HTMLParser
from pathlib import Path
from urllib.parse import urljoin, urlparse

from download_mext_excels import fetch_bytes, now_utc
from mext_common import leading_code, parse_school_code_csv

START_URL = "https://www.mext.go.jp/b_menu/toukei/mext_01087.html"
DEFAULT_OUTPUT_DIR = Path("data/raw/mext_school_codes")
RELEASE_HEADING = re.compile(r"令和(\d+)年(\d+)月(\d+)日時点（(暫定|確定)版）")
STATUSES = {"暫定": "provisional", "確定": "confirmed"}
ALL_PREFECTURES = {f"{number:02d}" for number in range(1, 48)}


@dataclass
class Release:
    as_of: str
    status: str
    # (url, 直前の【】見出し)。見出しが無い表形式では空文字。
    urls: list[tuple[str, str]] = field(default_factory=list)


@dataclass
class SourceFile:
    as_of: str
    status: str
    coverage: str  # k12 | higher
    source_url: str
    output_path: str
    sha256: str
    bytes_written: int
    downloaded_at: str


class ReleaseParser(HTMLParser):
    def __init__(self, base_url: str) -> None:
        super().__init__()
        self.base_url = base_url
        self.releases: list[Release] = []
        self._group = ""

    def handle_data(self, data: str) -> None:
        text = re.sub(r"\s+", "", data)
        for match in re.finditer(rf"{RELEASE_HEADING.pattern}|【([^】]+)】", text):
            if match.group(5):
                self._group = match.group(5)
                continue
            year, month, day = (int(value) for value in match.group(1, 2, 3))
            self.releases.append(Release(f"{2018 + year}-{month:02d}-{day:02d}", STATUSES[match.group(4)]))
            self._group = ""

    def handle_starttag(self, tag: str, attrs: list[tuple[str, str | None]]) -> None:
        href = dict(attrs).get("href") or ""
        if tag == "a" and urlparse(href).path.lower().endswith(".csv") and self.releases:
            self.releases[-1].urls.append((urljoin(self.base_url, href), self._group))


def parse_releases(html: str, base_url: str) -> list[Release]:
    parser = ReleaseParser(base_url)
    parser.feed(html)
    return [release for release in parser.releases if release.urls]


def fetch(url: str) -> bytes:
    return fetch_bytes(url)[0]


def coverage_of(rows: list[dict[str, str]], url: str) -> str:
    kinds = {row["学校種"][:2] for row in rows}
    if "D1" in kinds and "F1" not in kinds:
        return "k12"
    if "F1" in kinds and "D1" not in kinds:
        return "higher"
    raise RuntimeError(f"cannot classify school-code CSV {url}: school types {sorted(kinds)}")


def validate_release(parts: list[tuple[str, list[dict[str, str]]]]) -> None:
    """Reject a partial release: a missing part must never look like mass closure."""
    if [coverage for coverage, _ in parts].count("higher") != 1:
        raise RuntimeError("release must contain exactly one higher-education list")
    codes = Counter(row["学校コード"] for _, rows in parts for row in rows)
    duplicates = [code for code, count in codes.items() if count > 1]
    if duplicates:
        raise RuntimeError(f"duplicate school codes across parts: {duplicates[:5]}")
    for coverage, kinds in (("k12", ("D1", "H1")), ("higher", ("F1",))):
        for kind in kinds:
            found = {
                leading_code(row["都道府県番号"])
                for part_coverage, rows in parts if part_coverage == coverage
                for row in rows if row["学校種"].startswith(kind)
            }
            if found != ALL_PREFECTURES:
                raise RuntimeError(f"{kind} must cover 47 prefectures; missing {sorted(ALL_PREFECTURES - found)}")


def download(start_url: str, output_dir: Path, status: str) -> list[SourceFile]:
    releases = parse_releases(fetch(start_url).decode("utf-8"), start_url)
    selected = max((r for r in releases if r.status == status), key=lambda r: r.as_of, default=None)
    if selected is None:
        raise RuntimeError(f"no {status} school-code release found on {start_url}")

    files: list[tuple[SourceFile, bytes]] = []
    selected_parts: list[tuple[str, list[dict[str, str]]]] = []
    for release in releases:
        for url, group in release.urls:
            if release is not selected and "幼稚園" in group:
                continue
            data = fetch(url)
            rows = parse_school_code_csv(data, url)
            coverage = coverage_of(rows, url)
            if release is selected:
                selected_parts.append((coverage, rows))
            elif coverage != "higher":
                continue
            path = output_dir / f"{release.as_of}_{release.status}_{Path(urlparse(url).path).name}"
            files.append((SourceFile(release.as_of, release.status, coverage, url, str(path),
                                     hashlib.sha256(data).hexdigest(), len(data), now_utc()), data))
    validate_release(selected_parts)

    output_dir.mkdir(parents=True, exist_ok=True)
    for record, data in files:
        Path(record.output_path).write_bytes(data)
    with (output_dir / "manifest.csv").open("w", encoding="utf-8", newline="") as file:
        writer = csv.DictWriter(file, fieldnames=list(SourceFile.__dataclass_fields__))
        writer.writeheader()
        writer.writerows(asdict(record) for record, _ in files)
    return [record for record, _ in files]


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--start-url", default=START_URL)
    parser.add_argument("--output-dir", type=Path, default=DEFAULT_OUTPUT_DIR)
    parser.add_argument("--status", choices=sorted(STATUSES.values()), default="confirmed")
    args = parser.parse_args()
    for record in download(args.start_url, args.output_dir, args.status):
        print(f"{record.as_of} {record.status} {record.coverage}: {record.output_path} ({record.bytes_written} bytes)")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
