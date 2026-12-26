# Data Pipeline Documentation

sDB publishes the source code for a reproducible local data pipeline, but it does not publish downloaded source files or generated CSV files.

## What Is Not Tracked

The following are intentionally excluded from Git:

- downloaded MEXT Excel files
- downloaded MEXT CSV files
- downloaded MEXT PDF files
- generated CSV outputs
- database dumps and import SQL
- API keys and credentials

The repository `.gitignore` excludes `data/`, `*.csv`, `*.tsv`, `*.xlsx`, `*.xls`, `*.xlsm`, `*.pdf`, and `*.sql`.

## Source Materials

The scripts target public MEXT materials, including:

- university, junior-college, technical-college, and school-corporation list pages
- school-code CSV files
- high-school department classification materials

Important links:

- [MEXT Website Terms of Use](https://www.mext.go.jp/b_menu/1351168.htm)
- [MEXT Website Terms of Use Appendix](https://www.mext.go.jp/b_menu/1366610.htm)
- [MEXT School Code](https://www.mext.go.jp/b_menu/toukei/mext_01087.html)

## Commands

The `sdb` command-line tool (Rust, in `cli/`) downloads the source files and converts them to CSV. It needs a recent stable Rust toolchain; the reading and romanization step also needs Python.

```bash
make setup
. .venv/bin/activate
make data-fetch   # sdb fetch: download the source files to data/raw
make data         # sdb build, then the search terms: write data/csv
```

Install the tool to run it from any directory. It reads and writes `data/` in the current directory:

```bash
cargo install --locked --git https://github.com/ttokunaga-ja/sDB sdb
sdb fetch
sdb build
```

- `sdb fetch` downloads the latest fiscal year of each higher-education list and every published confirmed school-code release.
  - `--all-years` downloads every published year of the higher-education lists, which extends the history.
  - `--status provisional` uses the latest provisional school-code release instead of the confirmed one.
- `sdb build` converts the downloaded files. It does not access the network.

Files are always downloaded again, because MEXT corrects published files under the same name. SHA-256 hashes are recorded in each `manifest.csv`. A download that fails, or a release with a missing prefecture, school type, or part, stops the run before that source's files are replaced.

Run the tests (no downloaded file is needed) with `make check`, and remove all downloaded and generated data with `make clean-data`.

## Output

| File in `data/csv/`                                    | Content                                                                                                                                                                 |
| ------------------------------------------------------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `institutions.csv`, `faculties.csv`, `departments.csv` | The latest fiscal year of each kind of school                                                                                                                           |
| `institution_prefectures.csv`                          | Every prefecture in which an institution has a campus                                                                                                                   |
| `history/*.csv`                                        | One row per institution, faculty, or department and downloaded fiscal year                                                                                              |
| `school_codes.csv`                                     | High schools, vocational schools, universities, junior colleges, and technical colleges in every downloaded school-code release, with closure dates and successor codes |
| `excluded_sources.csv`                                 | Downloaded lists that are not converted, with the reason                                                                                                                |
| `*_terms.csv`                                          | Search terms written by `scripts/build_search_terms.py`                                                                                                                 |

A row whose `name_source` is `presentation_wrapper` is a level added to group departments (such as `本科`), not a faculty named in the source. High-school rows are marked `inferred_from_school_name` or `default_general_course`.

Files are parsed in parallel and joined in manifest order, so the same input always gives the same bytes. An unknown column heading, an unreadable list title, or a checksum mismatch stops the run.

## Source Layout

- `cli/src/excel_sources.rs`, `school_code_sources.rs`, `http.rs`: discovery, download, and completeness checks
- `cli/src/workbook.rs`: higher-education Excel lists. Columns are read by their headings, so establishment dates and admission quotas are never taken for department names.
- `cli/src/school_codes.rs`: school-code CSV files in the CP932 and UTF-8 formats
- `cli/src/academic_field.rs`: keyword rules for academic field and track
- `cli/src/model.rs`, `history.rs`: CSV columns, public IDs, and yearly rows
- `scripts/build_search_terms.py`: readings and romanization

## Processing Content

The pipeline performs these transformations:

- extracts institution, faculty, and department-like records from public source materials
- normalizes display names and language/region fields
- derives deterministic public IDs from source values: the same input always gives the same ID
- restores characters that MEXT published as `?` in school-code names and addresses, using the same school's text from another release when it differs only at those positions; otherwise the published text is kept
- maps Japanese prefectures to `JP-xx` codes
- classifies academic field and academic track with deterministic keyword rules
- generates reading and romanization search terms with `pykakasi`
- builds prefecture indexes for search filtering

The tool does not follow renames. A generated `public_id` therefore changes when a name it is derived from changes. The sDB service uses this tool for everything up to the CSV files, then maps the rows to permanent IDs and loads them into its database outside this repository, so its `publicId` can differ from the generated one. `school_codes.csv` is the official evidence for following an institution across renames.

High-school department data has a source limitation: the MEXT school-code CSV contains school names and addresses, but not school-specific department offerings. The tool therefore uses MEXT department classification materials as a catalog and defaults or heuristically infers faculty-like labels from school names. This is processed data, not proof of school-specific department offerings.

## Attribution

Use attribution whenever generated data or API responses are published:

> Source: Ministry of Education, Culture, Sports, Science and Technology (MEXT) public materials. Processed by sDB.

Japanese:

> 出典: 文部科学省公開資料を加工して作成

## Disclaimer

The pipeline can produce stale, incomplete, or incorrectly parsed data. Heuristic classifications are approximate. Always verify important records against the latest official MEXT source. This repository does not provide legal advice.
