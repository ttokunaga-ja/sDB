"""Regression tests for search-term generation exclusions."""

from __future__ import annotations

import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

from build_search_terms import build_department_terms, build_faculty_terms, build_institution_terms


class SearchTermExclusionTest(unittest.TestCase):
    def test_hidden_fallbacks_and_presentation_wrappers_do_not_produce_search_terms(self) -> None:
        for name_source in ("canonical_fallback_hidden", "presentation_wrapper"):
            with self.subTest(name_source=name_source):
                faculty_terms = build_faculty_terms([
                    {
                        "public_id": "FACFALL01",
                        "display_name": "未区分",
                        "name_source": name_source,
                    }
                ])
                department_terms = build_department_terms([
                    {
                        "public_id": "DEPTFALL1",
                        "display_name": "未区分",
                        "name_source": name_source,
                    }
                ])

                self.assertEqual(faculty_terms.rows, [])
                self.assertEqual(department_terms.rows, [])

    def test_selectable_rows_still_produce_search_terms(self) -> None:
        faculty_terms = build_faculty_terms([
            {"public_id": "FACSEL01", "display_name": "音楽学部", "name_source": "official"}
        ])
        department_terms = build_department_terms([
            {"public_id": "DEPTSEL1", "display_name": "音楽科", "name_source": "official"}
        ])

        self.assertNotEqual(faculty_terms.rows, [])
        self.assertNotEqual(department_terms.rows, [])

    def test_closed_rows_do_not_produce_search_terms(self) -> None:
        row = {"public_id": "CLOSED01", "display_name": "旧大学", "deleted_at": "2025-05-01T00:00:00+09:00"}
        for build in (build_institution_terms, build_faculty_terms, build_department_terms):
            self.assertEqual(build([row]).rows, [])


if __name__ == "__main__":
    unittest.main()
