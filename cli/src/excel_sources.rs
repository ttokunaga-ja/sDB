//! 大学・短期大学・高等専門学校・学校法人の一覧 (Excel) を探して取得する。
//!
//! 索引ページから年度別のページ、年度別のページから Excel へのリンクをたどる。資料は同じ名前の
//! まま訂正されることがあるため、手元に同名のファイルがあっても必ず取得し直す。

use std::collections::HashMap;
use std::path::Path;
use std::sync::LazyLock;

use anyhow::{Context, Result, ensure};
use rayon::prelude::*;
use regex::Regex;
use scraper::{Html, Selector};
use serde::Serialize;
use url::Url;

use crate::http::{Fetch, now};
use crate::model::{normalize, sha256_hex, write_csv};

const INDEX: &str = "https://www.mext.go.jp/a_menu/koutou/ichiran/mext_01853.html";
const DETAIL_PREFIX: &str = "https://www.mext.go.jp/a_menu/koutou/ichiran/";

fn pattern(pattern: &str) -> Regex {
    Regex::new(pattern).expect("valid pattern")
}

static YEAR: LazyLock<Regex> = LazyLock::new(|| pattern(r"令和(\d+)年度"));
static SIZE_NOTE: LazyLock<Regex> = LazyLock::new(|| pattern(r"\s*\(Excel:[^)]+\)\s*$"));
static LABEL_SEQUENCE: LazyLock<Regex> = LazyLock::new(|| pattern(r"^([0-9]+(?:-[0-9]+)?)"));
static FILE_SEQUENCE: LazyLock<Regex> = LazyLock::new(|| pattern(r"_([0-9]+(?:-[0-9]+)?)$"));

#[derive(Clone, Default, Serialize)]
struct Record {
    index: usize,
    category: &'static str,
    category_label: &'static str,
    fiscal_year_label: String,
    fiscal_year_ad: u32,
    source_page_title: String,
    source_page_url: String,
    file_label: String,
    file_sequence: String,
    url: String,
    output_path: String,
    content_type: String,
    last_modified: String,
    bytes_written: usize,
    sha256: String,
    downloaded_at: String,
}

struct Link {
    text: String,
    url: Url,
}

struct Page {
    category: &'static str,
    category_label: &'static str,
    reiwa: u32,
    title: String,
    url: Url,
}

fn links(html: &str, base: &Url) -> Vec<Link> {
    let anchors = Selector::parse("a[href]").expect("valid selector");
    Html::parse_document(html)
        .select(&anchors)
        .filter_map(|anchor| {
            let url = base.join(anchor.value().attr("href")?).ok()?;
            Some(Link { text: normalize(&anchor.text().collect::<String>()), url })
        })
        .collect()
}

/// 「高等専門学校」と「短期大学」は「大学」より先に判定する。
fn category(title: &str) -> Option<(&'static str, &'static str)> {
    [
        ("短期大学", ("junior_college", "短期大学")),
        ("高等専門学校", ("kosen", "高等専門学校")),
        ("学校法人", ("corporation", "文部科学大臣所轄学校法人")),
        ("大学", ("university", "大学")),
    ]
    .into_iter()
    .find_map(|(word, category)| title.contains(word).then_some(category))
}

/// 読めない年度別ページを黙って飛ばすと、その年度が欠けたまま変換されるため失敗にする。
fn detail_pages(html: &str, base: &Url) -> Result<Vec<Page>> {
    let mut pages: Vec<Page> = Vec::new();
    for link in links(html, base) {
        let url = link.url.as_str();
        if !(url.starts_with(DETAIL_PREFIX) && url.ends_with(".html") && link.text.contains("年度"))
            || pages.iter().any(|page| page.url == link.url)
        {
            continue;
        }
        let (category, category_label) =
            category(&link.text).with_context(|| format!("unknown kind of list: {}", link.text))?;
        let year = YEAR.captures(&link.text).with_context(|| format!("unknown fiscal year: {}", link.text))?;
        pages.push(Page { category, category_label, reiwa: year[1].parse()?, title: link.text, url: link.url });
    }
    ensure!(!pages.is_empty(), "no yearly lists found on {base}");
    Ok(pages)
}

/// (拡張子を除いた名前, 小文字の拡張子)。Excel でなければ None。
fn workbook_name(url: &Url) -> Option<(&str, String)> {
    let (stem, extension) = url.path_segments()?.next_back()?.rsplit_once('.')?;
    let extension = extension.to_lowercase();
    matches!(extension.as_str(), "xls" | "xlsx" | "xlsm").then_some((stem, extension))
}

fn sequence(label: &str, stem: &str) -> String {
    let found = LABEL_SEQUENCE.captures(label).or_else(|| FILE_SEQUENCE.captures(stem));
    found.map_or_else(|| "unknown".into(), |found| found[1].to_owned())
}

fn discover(fetch: &Fetch, output_dir: &Path) -> Result<Vec<Record>> {
    let html = |url: &Url| Ok::<_, anyhow::Error>(String::from_utf8(fetch(url.as_str())?.body)?);
    let index = Url::parse(INDEX)?;
    let pages = detail_pages(&html(&index)?, &index)?;
    let contents: Vec<String> = pages.par_iter().map(|page| html(&page.url)).collect::<Result<_>>()?;
    let mut records = Vec::new();
    for (page, content) in pages.iter().zip(&contents) {
        let before = records.len();
        for link in links(content, &page.url) {
            let Some((stem, extension)) = workbook_name(&link.url) else { continue };
            let index = records.len() + 1;
            let label = normalize(&SIZE_NOTE.replace(&link.text, ""));
            let sequence = sequence(&label, stem);
            // manifest は OS によらず同じ内容にするため、区切りは常に「/」にする。
            let output_path = format!(
                "{}/files/{}/r{:02}/{index:03}_{}_{stem}.{extension}",
                output_dir.display(),
                page.category,
                page.reiwa,
                sequence.replace('-', "_")
            );
            records.push(Record {
                index,
                category: page.category,
                category_label: page.category_label,
                fiscal_year_label: format!("令和{}年度", page.reiwa),
                fiscal_year_ad: 2018 + page.reiwa,
                source_page_title: page.title.clone(),
                source_page_url: page.url.to_string(),
                file_label: label,
                file_sequence: sequence,
                url: link.url.to_string(),
                output_path,
                ..Default::default()
            });
        }
        ensure!(records.len() > before, "no Excel files found on {} ({})", page.url, page.title);
    }
    Ok(records)
}

/// 公開時期は区分で異なるため、最新年度は区分ごとに選ぶ。
fn latest_per_category(records: Vec<Record>) -> Vec<Record> {
    let mut latest: HashMap<&str, u32> = HashMap::new();
    for record in &records {
        let year = latest.entry(record.category).or_default();
        *year = record.fiscal_year_ad.max(*year);
    }
    records.into_iter().filter(|record| record.fiscal_year_ad == latest[record.category]).collect()
}

/// 全件を取得できたときだけ書く。途中で失敗しても、前回の原本と manifest は変わらない。
pub fn download(fetch: &Fetch, output_dir: &Path, all_years: bool) -> Result<()> {
    let mut records = discover(fetch, output_dir)?;
    if !all_years {
        records = latest_per_category(records);
    }
    println!("downloading {} workbooks", records.len());
    // 配信元に負荷をかけないよう、同時接続は4本までにする。
    let pool = rayon::ThreadPoolBuilder::new().num_threads(4).build()?;
    let bodies: Vec<Vec<u8>> = pool.install(|| {
        records
            .par_iter_mut()
            .map(|record| {
                let response = fetch(&record.url)?;
                record.content_type = response.content_type;
                record.last_modified = response.last_modified;
                record.bytes_written = response.body.len();
                record.sha256 = sha256_hex(&response.body);
                record.downloaded_at = now();
                Ok(response.body)
            })
            .collect::<Result<_>>()
    })?;
    for (record, body) in records.iter().zip(bodies) {
        let path = Path::new(&record.output_path);
        std::fs::create_dir_all(path.parent().expect("output path has a parent"))?;
        std::fs::write(path, body)?;
    }
    write_csv(&output_dir.join("manifest.csv"), &records)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::http::Response;

    const PAGE: &str = r#"
        <a href="/a_menu/koutou/ichiran/u7.html">令和7年度全国大学一覧</a>
        <a href="/a_menu/koutou/ichiran/u6.html">令和6年度全国大学一覧</a>
        <a href="/a_menu/koutou/ichiran/j6.html"><span>令和6年度</span>全国短期大学一覧</a>
        <a href="/a_menu/koutou/ichiran/u7.html">令和7年度全国大学一覧</a>
        <a href="/a_menu/other.html">令和7年度予算</a>"#;

    fn fake(url: &str) -> Result<Response> {
        let body = match url.rsplit('/').next().unwrap() {
            "mext_01853.html" => PAGE.into(),
            "u7.html" => r#"<a href="/content/a_01.xlsx">01国立大学一覧 (Excel:8MB)</a><a href="/content/b_03-1.XLSX">私立</a><a href="x.pdf">PDF</a>"#.into(),
            "u6.html" | "j6.html" => r#"<a href="/content/c.xlsx">01一覧</a>"#.into(),
            name => format!("body of {name}"),
        };
        Ok(Response { body: body.into_bytes(), ..Default::default() })
    }

    fn manifest(directory: &Path) -> Vec<csv::StringRecord> {
        csv::Reader::from_path(directory.join("manifest.csv")).unwrap().records().map(Result::unwrap).collect()
    }

    #[test]
    fn latest_year_is_selected_per_category() {
        let directory = tempfile::tempdir().unwrap();
        download(&fake, directory.path(), false).unwrap();
        let rows = manifest(directory.path());
        let found: Vec<_> = rows.iter().map(|row| (&row[1], &row[4], &row[7], &row[8])).collect();
        assert_eq!(
            found,
            [
                ("university", "2025", "01国立大学一覧", "01"),
                ("university", "2025", "私立", "03-1"),
                ("junior_college", "2024", "01一覧", "01"),
            ]
        );
        assert!(rows[1][10].ends_with("files/university/r07/002_03_1_b_03-1.xlsx"));
        assert_eq!(std::fs::read_to_string(&rows[0][10]).unwrap(), "body of a_01.xlsx");
        download(&fake, directory.path(), true).unwrap();
        assert_eq!(manifest(directory.path()).len(), 4);
    }

    #[test]
    fn a_correction_under_the_same_name_replaces_the_file_and_a_failure_changes_nothing() {
        let directory = tempfile::tempdir().unwrap();
        download(&fake, directory.path(), false).unwrap();
        let before = manifest(directory.path());
        let failing = |url: &str| if url.ends_with("c.xlsx") { anyhow::bail!("unavailable") } else { corrected(url) };
        assert!(download(&failing, directory.path(), false).is_err());
        assert_eq!(manifest(directory.path()), before);
        assert_eq!(std::fs::read_to_string(&before[0][10]).unwrap(), "body of a_01.xlsx");
        download(&corrected, directory.path(), false).unwrap();
        assert_eq!(std::fs::read_to_string(&before[0][10]).unwrap(), "corrected");
        assert_eq!(manifest(directory.path())[0][14], sha256_hex(b"corrected"));
    }

    fn corrected(url: &str) -> Result<Response> {
        if url.ends_with("a_01.xlsx") {
            return Ok(Response { body: b"corrected".to_vec(), ..Default::default() });
        }
        fake(url)
    }

    #[test]
    fn unreadable_lists_are_errors_rather_than_missing_years() {
        let base = Url::parse(INDEX).unwrap();
        for text in ["平成30年度全国大学一覧", "令和8年度全国一覧"] {
            assert!(detail_pages(&format!(r#"<a href="x.html">{text}</a>"#), &base).is_err());
        }
        assert!(detail_pages("", &base).is_err());
        let empty = |url: &str| if url.ends_with("u6.html") { Ok(Response::default()) } else { fake(url) };
        assert!(discover(&empty, Path::new("x")).is_err());
    }
}
