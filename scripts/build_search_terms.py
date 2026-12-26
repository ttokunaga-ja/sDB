#!/usr/bin/env python3
"""機関・学部・学科の CSV から、検索用語の CSV を作る。

外部 API を使わず、名称から決定的に生成する。

  - primary     : 正式名称 (漢字の表示名。英語名は language_code='en')
  - alias       : 読み (pykakasi のひらがな / カタカナ) と ローマ字 (hepburn, language_code='ja-Latn')
  - abbreviation: 接尾辞 (大学 / 大学院 / 専門学校 等) を除いた略称

出力は institution_terms.csv / faculty_terms.csv / department_terms.csv
(<entity>_public_id, term, term_type, language_code, weight)。廃止済み (deleted_at) の行、学科を
束ねるために補った階層、sDB の DB が補う非表示の行は、検索対象にならないため除く。
"""

from __future__ import annotations

import argparse
import csv
from pathlib import Path

try:
    import pykakasi
except ModuleNotFoundError as exc:  # pragma: no cover - environment guard
    raise SystemExit(
        "pykakasi is required. Install it with `python3 -m pip install -r requirements.txt`."
    ) from exc

DEFAULT_DIR = Path("data/csv")

# 機関名の接尾辞 (長い/具体的なものを先に判定)
INSTITUTION_SUFFIXES = [
    "大学院", "短期大学", "高等専門学校", "高等専修学校", "高等学校",
    "専門学校", "専修学校", "大学校", "大学", "学院", "学校",
]

# 学科を束ねるために補った階層と、sDB の DB が欠けた階層に補う非表示の行。
NOT_SEARCHABLE = {"presentation_wrapper", "canonical_fallback_hidden"}

_kks = pykakasi.kakasi()


def to_hira(text: str) -> str:
    return "".join(part["hira"] for part in _kks.convert(text)).strip()


def to_kana(text: str) -> str:
    return "".join(part["kana"] for part in _kks.convert(text)).strip()


def to_roma(text: str) -> str:
    return "".join(part["hepburn"] for part in _kks.convert(text)).strip().lower()


def abbreviation(name: str) -> str:
    for suffix in INSTITUTION_SUFFIXES:
        if name.endswith(suffix) and len(name) - len(suffix) >= 2:
            return name[: -len(suffix)]
    return ""


def load_csv(path: Path) -> list[dict[str, str]]:
    with path.open(encoding="utf-8", newline="") as file:
        return list(csv.DictReader(file))


class TermWriter:
    """(entity_id, term, language_code) で重複排除しつつ行を集める。"""

    def __init__(self, id_field: str) -> None:
        self.id_field = id_field
        self.rows: list[dict[str, str]] = []
        self._seen: set[tuple[str, str, str]] = set()

    def add(self, entity_id: str, term: str, term_type: str, language_code: str, weight: float) -> None:
        term = term.strip()
        if not term or len(term) > 255:
            return
        key = (entity_id, term, language_code)
        if key in self._seen:
            return
        self._seen.add(key)
        self.rows.append({
            self.id_field: entity_id,
            "term": term,
            "term_type": term_type,
            "language_code": language_code,
            "weight": f"{weight:g}",
        })

    def write(self, path: Path) -> None:
        fields = [self.id_field, "term", "term_type", "language_code", "weight"]
        path.parent.mkdir(parents=True, exist_ok=True)
        with path.open("w", encoding="utf-8", newline="") as file:
            writer = csv.DictWriter(file, fieldnames=fields)
            writer.writeheader()
            writer.writerows(self.rows)


def build_institution_terms(rows: list[dict[str, str]]) -> TermWriter:
    w = TermWriter("institution_public_id")
    for r in rows:
        if r.get("deleted_at"):  # 廃止済みは検索対象にしない (マスターには残る)
            continue
        pid = r["public_id"]
        display = r.get("display_name", "")
        name_en = r.get("name", "")
        # primary: 漢字表示名
        w.add(pid, display, "primary", "ja", 1.0)
        # primary: 英語名 (display と異なる場合のみ)
        if name_en and name_en != display:
            w.add(pid, name_en, "primary", "en", 1.0)
            w.add(pid, name_en.lower(), "alias", "en", 0.6)
        # alias: 読み (ひらがな / カタカナ) と ローマ字
        w.add(pid, to_hira(display), "alias", "ja", 0.6)
        w.add(pid, to_kana(display), "alias", "ja-Kana", 0.6)
        w.add(pid, to_roma(display), "alias", "ja-Latn", 0.6)
        # abbreviation: 接尾辞除去 + その読み
        abbr = abbreviation(display)
        if abbr:
            w.add(pid, abbr, "abbreviation", "ja", 0.4)
            w.add(pid, to_hira(abbr), "alias", "ja", 0.4)
            w.add(pid, to_kana(abbr), "alias", "ja-Kana", 0.4)
            w.add(pid, to_roma(abbr), "alias", "ja-Latn", 0.4)
    return w


def build_faculty_terms(rows: list[dict[str, str]]) -> TermWriter:
    w = TermWriter("faculty_public_id")
    for r in rows:
        if r.get("deleted_at") or r.get("name_source") in NOT_SEARCHABLE:
            continue
        pid = r["public_id"]
        display = r.get("display_name", "")
        w.add(pid, display, "primary", "ja", 1.0)
        w.add(pid, to_hira(display), "alias", "ja", 0.6)
        w.add(pid, to_kana(display), "alias", "ja-Kana", 0.6)
        w.add(pid, to_roma(display), "alias", "ja-Latn", 0.6)
    return w


def build_department_terms(rows: list[dict[str, str]]) -> TermWriter:
    w = TermWriter("department_public_id")
    for r in rows:
        if r.get("deleted_at") or r.get("name_source") in NOT_SEARCHABLE:
            continue
        pid = r["public_id"]
        display = r.get("display_name", "")
        w.add(pid, display, "primary", "ja", 1.0)
        w.add(pid, to_hira(display), "alias", "ja", 0.6)
        w.add(pid, to_kana(display), "alias", "ja-Kana", 0.6)
        w.add(pid, to_roma(display), "alias", "ja-Latn", 0.6)
    return w


def parse_args() -> argparse.Namespace:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--data-dir", type=Path, default=DEFAULT_DIR,
                        help="institutions.csv / faculties.csv / departments.csv があるディレクトリ")
    parser.add_argument("--output-dir", type=Path, default=None,
                        help="出力先 (既定は --data-dir と同じ)")
    return parser.parse_args()


def main() -> int:
    args = parse_args()
    out = args.output_dir or args.data_dir

    institutions = load_csv(args.data_dir / "institutions.csv")
    faculties = load_csv(args.data_dir / "faculties.csv")
    departments = load_csv(args.data_dir / "departments.csv")

    inst_terms = build_institution_terms(institutions)
    fac_terms = build_faculty_terms(faculties)
    dept_terms = build_department_terms(departments)

    inst_terms.write(out / "institution_terms.csv")
    fac_terms.write(out / "faculty_terms.csv")
    dept_terms.write(out / "department_terms.csv")

    print(
        f"institutions={len(institutions)} -> institution_terms={len(inst_terms.rows)}\n"
        f"faculties={len(faculties)} -> faculty_terms={len(fac_terms.rows)}\n"
        f"departments={len(departments)} -> department_terms={len(dept_terms.rows)}\n"
        f"output_dir={out}"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
