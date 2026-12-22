#!/usr/bin/env python3
"""DB向けCSVビルダー共通の dataclass・public_id 生成・テキスト正規化。

institutions / faculties / departments の列定義 (= CSV ヘッダ) は、大学系
(build_mext_db_csv.py) と高校/専門学校系 (build_high_school_db_csv.py /
build_vocational_school_db_csv.py) で**完全に一致**している必要がある。
merge_db_csv_dirs.py がヘッダ不一致を検出して落とすため、各スクリプトで個別に
定義すると暗黙の同期契約になってしまう。ここを単一定義にして構造的に保証する。

public_id は sha256 ベースの決定的 base62 (8桁)。namespace でテーブルを分け、
同じ入力からは常に同じ id を返すため、再生成しても出力はバイト単位で一致する。
"""

from __future__ import annotations

import csv
import hashlib
import io
import re
from dataclasses import dataclass
from pathlib import Path
from typing import Any

REGION_CODE = "JP"
DISPLAY_LANGUAGE = "ja"
PUBLIC_ID_ALPHABET = "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz"


def normalize_text(value: Any) -> str:
    if value is None:
        return ""
    return re.sub(r"\s+", " ", str(value)).strip()


def to_base62(number: int, length: int = 8) -> str:
    base = len(PUBLIC_ID_ALPHABET)
    chars: list[str] = []
    for _ in range(length):
        number, remainder = divmod(number, base)
        chars.append(PUBLIC_ID_ALPHABET[remainder])
    return "".join(reversed(chars))


def public_id(namespace: str, natural_key: str) -> str:
    digest = hashlib.sha256(f"{namespace}:{natural_key}".encode("utf-8")).digest()
    # to_base62(length=8) は下位 8 桁 (= number mod 62**8) しか使わないので、
    # 上位ビットの切り捨ては暗黙の剰余になる。明示の % は不要。
    return to_base62(int.from_bytes(digest[:8], "big"))


def leading_code(value: str) -> str:
    match = re.match(r"(\d+)", value)
    return match.group(1) if match else ""


SCHOOL_CODE_COLUMNS = (
    "学校コード", "学校種", "都道府県番号", "設置区分", "本分校", "学校名", "学校所在地",
    "属性情報廃止年月日", "移行後の学校コード",
)


def parse_school_code_csv(data: bytes, source: str) -> list[dict[str, str]]:
    """学校コード CSV を読む。

    令和7年までは CP932、令和8年からは UTF-8 BOM + タイトル行 + 改行入り列名で公開されて
    いるため、ヘッダ行は位置ではなく「学校コード」列で特定し、列名の空白を除いて照合する。
    """
    text = data.decode("utf-8-sig" if data.startswith(b"\xef\xbb\xbf") else "cp932")
    reader = csv.reader(io.StringIO(text, newline=""))
    for row in reader:
        header = [re.sub(r"\s+", "", name) for name in row]
        if header and header[0] == "学校コード":
            break
    else:
        raise RuntimeError(f"school-code header not found: {source}")
    missing = [name for name in SCHOOL_CODE_COLUMNS if name not in header]
    if missing:
        raise RuntimeError(f"school-code columns missing in {source}: {missing}")
    rows = []
    for row in reader:
        if not any(row):
            continue
        if len(row) != len(header):
            raise RuntimeError(f"school-code column count mismatch in {source}: {row[:6]}")
        rows.append(dict(zip(header, row)))
    return rows


@dataclass(frozen=True)
class SchoolCodeSource:
    path: Path
    as_of: str
    status: str

    @property
    def fiscal_year_ad(self) -> str:
        return self.as_of[:4]

    @property
    def fiscal_year_label(self) -> str:
        return f"令和{int(self.as_of[:4]) - 2018}年度"

    @property
    def file_label(self) -> str:
        year, month, day = (int(part) for part in self.as_of.split("-"))
        return f"令和{year - 2018}年{month}月{day}日時点 学校コード一覧"


def load_school_code_rows(input_dir: Path, coverage: str) -> list[tuple[SchoolCodeSource, dict[str, str]]]:
    """manifest に記録された分冊を記載順に読む (coverage: k12 | higher)。"""
    rows: list[tuple[SchoolCodeSource, dict[str, str]]] = []
    with (input_dir / "manifest.csv").open(encoding="utf-8", newline="") as file:
        for item in csv.DictReader(file):
            if item["coverage"] != coverage:
                continue
            source = SchoolCodeSource(Path(item["output_path"]), item["as_of"], item["status"])
            data = source.path.read_bytes()
            if hashlib.sha256(data).hexdigest() != item["sha256"]:
                raise RuntimeError(f"checksum mismatch: {source.path}")
            rows.extend((source, row) for row in parse_school_code_csv(data, item["output_path"]))
    return rows


@dataclass
class InstitutionRow:
    public_id: str
    name: str
    display_name: str
    display_language: str
    region_code: str
    institution_type: str
    prefecture_code: str
    address: str
    website_url: str
    deleted_at: str
    source_fiscal_year_label: str
    source_fiscal_year_ad: str
    source_category: str
    source_file_label: str
    source_workbook_path: str
    source_sheet_name: str
    source_title: str
    source_name_prefix: str
    source_name_english: str
    name_source: str


@dataclass
class FacultyRow:
    public_id: str
    institution_public_id: str
    name: str
    display_name: str
    display_language: str
    region_code: str
    academic_field: str
    deleted_at: str
    source_section: str
    source_row: int
    source_fiscal_year_label: str
    source_category: str
    source_file_label: str
    source_workbook_path: str
    source_sheet_name: str
    name_source: str


@dataclass
class DepartmentRow:
    public_id: str
    faculty_public_id: str
    name: str
    display_name: str
    display_language: str
    region_code: str
    academic_field: str
    academic_track: str
    deleted_at: str
    source_section: str
    source_row: int
    source_prefecture_code: str
    source_prefecture_name: str
    source_city: str
    source_fiscal_year_label: str
    source_category: str
    source_file_label: str
    source_workbook_path: str
    source_sheet_name: str
    name_source: str
