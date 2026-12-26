//! 学校コード一覧を取得し、欠けた分冊がないことを確かめる。
//!
//! ページには年度と暫定・確定の別ごとに複数の版があり、各版は任意の数の CSV に分かれている。
//! 分冊の役割はページ上の位置ではなく内容 (学校種と都道府県) で決める。
//!
//! 過去の確定版も年度履歴のために残す。大学等の一覧は暫定版も残す。学校コードは改称しても
//! 変わらないため、同じコードが名乗ってきた名称が改称の公式な根拠になる。

use std::collections::{BTreeSet, HashSet};
use std::path::Path;
use std::sync::LazyLock;

use anyhow::{Context, Result, bail, ensure};
use clap::ValueEnum;
use regex::Regex;
use scraper::{Html, Node};
use serde::{Deserialize, Serialize};
use url::Url;

use crate::http::{Fetch, now};
use crate::model::{sha256_hex, write_csv};
use crate::school_codes::{School, parse};

const INDEX: &str = "https://www.mext.go.jp/b_menu/toukei/mext_01087.html";

static HEADING: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"令和(\d+)年(\d+)月(\d+)日時点（(暫定|確定)版）|【([^】]+)】").expect("valid pattern")
});

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, ValueEnum, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    #[default]
    Confirmed,
    Provisional,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Coverage {
    #[default]
    K12,
    Higher,
}

struct Release {
    as_of: String,
    status: Status,
    /// (URL, 直前の【】見出し)。見出しが無い表形式では空文字。
    files: Vec<(Url, String)>,
}

#[derive(Default, Serialize)]
struct Record {
    as_of: String,
    status: Status,
    coverage: Coverage,
    source_url: String,
    output_path: String,
    sha256: String,
    bytes_written: usize,
    downloaded_at: String,
}

fn releases(html: &str, base: &Url) -> Result<Vec<Release>> {
    let mut found: Vec<Release> = Vec::new();
    let mut group = String::new();
    for node in Html::parse_document(html).tree.root().descendants() {
        match node.value() {
            Node::Text(text) => {
                let text: String = text.split_whitespace().collect();
                for heading in HEADING.captures_iter(&text) {
                    if let Some(name) = heading.get(5) {
                        group = name.as_str().into();
                        continue;
                    }
                    let (year, month, day): (u32, u32, u32) =
                        (heading[1].parse()?, heading[2].parse()?, heading[3].parse()?);
                    let status = if &heading[4] == "確定" { Status::Confirmed } else { Status::Provisional };
                    let as_of = format!("{}-{month:02}-{day:02}", 2018 + year);
                    found.push(Release { as_of, status, files: Vec::new() });
                    group.clear();
                }
            }
            Node::Element(element) if element.name() == "a" => {
                let url = element.attr("href").and_then(|href| base.join(href).ok());
                if let (Some(url), Some(release)) = (url, found.last_mut())
                    && url.path().to_lowercase().ends_with(".csv")
                {
                    release.files.push((url, group.clone()));
                }
            }
            _ => {}
        }
    }
    found.retain(|release| !release.files.is_empty());
    Ok(found)
}

fn coverage(schools: &[School]) -> Result<Coverage> {
    let has = |kind| schools.iter().any(|school| school.kind == kind);
    match (has("D1"), has("F1")) {
        (true, false) => Ok(Coverage::K12),
        (false, true) => Ok(Coverage::Higher),
        _ => bail!("cannot classify the school-code CSV by its school types"),
    }
}

/// 分冊の欠落を大量の廃止と取り違えないよう、不完全な版は受け付けない。
fn validate(parts: &[(Coverage, Vec<School>)]) -> Result<()> {
    let higher = parts.iter().filter(|(coverage, _)| *coverage == Coverage::Higher).count();
    ensure!(higher == 1, "release must contain exactly one higher-education list, found {higher}");
    let mut codes = HashSet::new();
    for school in parts.iter().flat_map(|(_, schools)| schools) {
        ensure!(codes.insert(&school.code), "duplicate school code across parts: {}", school.code);
    }
    for kind in ["D1", "H1", "F1"] {
        let found: BTreeSet<&str> = parts
            .iter()
            .flat_map(|(_, schools)| schools)
            .filter(|school| school.kind == kind)
            .map(|school| school.prefecture.as_str())
            .collect();
        ensure!(found.len() == 47, "{kind} must cover 47 prefectures, found {}", found.len());
    }
    Ok(())
}

pub fn download(fetch: &Fetch, output_dir: &Path, status: Status) -> Result<()> {
    let index = Url::parse(INDEX)?;
    let releases = releases(&String::from_utf8(fetch(INDEX)?.body)?, &index)?;
    let selected = releases
        .iter()
        .filter(|release| release.status == status)
        .max_by(|a, b| a.as_of.cmp(&b.as_of))
        .with_context(|| format!("no {status:?} school-code release found on {INDEX}"))?;

    let mut files = Vec::new();
    let mut parts = Vec::new();
    for release in &releases {
        let is_selected = std::ptr::eq(release, selected);
        if !is_selected && release.as_of == selected.as_of {
            continue; // 同じ年度の暫定版と確定版を混ぜない
        }
        let higher_only = !is_selected && release.status != Status::Confirmed;
        for (url, group) in &release.files {
            if higher_only && group.contains("幼稚園") {
                continue;
            }
            let body = fetch(url.as_str())?.body;
            let schools = parse(&body).with_context(|| url.to_string())?;
            let coverage = coverage(&schools).with_context(|| url.to_string())?;
            if is_selected {
                parts.push((coverage, schools));
            } else if higher_only && coverage != Coverage::Higher {
                continue;
            }
            let name = url.path_segments().and_then(|mut segments| segments.next_back()).unwrap_or_default();
            let status = if release.status == Status::Confirmed { "confirmed" } else { "provisional" };
            let path = output_dir.join(format!("{}_{status}_{name}", release.as_of));
            files.push((
                Record {
                    as_of: release.as_of.clone(),
                    status: release.status,
                    coverage,
                    source_url: url.to_string(),
                    output_path: path.to_str().context("output path is not UTF-8")?.into(),
                    sha256: sha256_hex(&body),
                    bytes_written: body.len(),
                    downloaded_at: now(),
                },
                body,
            ));
        }
    }
    validate(&parts)?;

    std::fs::create_dir_all(output_dir)?;
    for (record, body) in &files {
        std::fs::write(&record.output_path, body)?;
        println!("{} {:?} {:?}: {}", record.as_of, record.status, record.coverage, record.output_path);
    }
    let records: Vec<Record> = files.into_iter().map(|(record, _)| record).collect();
    write_csv(&output_dir.join("manifest.csv"), &records)
}

#[cfg(test)]
mod tests {
    use std::ops::RangeInclusive;

    use super::*;
    use crate::http::Response;

    const PAGE: &str = r#"
        <h2>2．学校コード一覧</h2><p>〇令和8年5月1日時点（暫定版）</p>
        <table><tr><td><a href="/c/r8_e1.csv">csv形式（1）</a><a href="/c/r8_e2.csv">csv形式（2）</a>
        <a href="/c/r8_h.csv">csv形式</a></td></tr><tr><td><a href="/c/r8_w.csv">csv形式</a></td></tr></table>
        <p>〇令和7年5月1日時点（確定版）【幼稚園、高等学校、専修学校】・東日本：<a href="/c/r7_e.csv">csv</a>
        ・西日本：<a href="/c/r7_w.csv">csv</a>【大学、短期大学、高等専門学校】<a href="/c/r7_h.csv">csv</a></p>
        <h2>4．変更履歴</h2><p>令和9年5月1日時点の学校コード（暫定版）を公表しました。</p>"#;

    fn list(kinds: &[&str], prefectures: RangeInclusive<u32>) -> String {
        let mut csv = String::from(
            "\u{feff}学校コード,学校種,都道府県番号,設置区分,本分校,学校名,学校所在地,属性情報廃止年月日,移行後の学校コード\r\n",
        );
        for prefecture in prefectures {
            for kind in kinds {
                csv += &format!("{kind}{prefecture:02},{kind}(種),{prefecture:02}(県),2(公),1(本),学校,住所,,\r\n");
            }
        }
        csv
    }

    fn body(name: &str) -> String {
        let k12 = &["D1", "H1"][..];
        match name {
            "mext_01087.html" => PAGE.into(),
            "r8_e1.csv" => list(k12, 1..=21),
            "r8_e2.csv" => list(k12, 22..=24),
            "r7_e.csv" => list(k12, 1..=24),
            "r8_w.csv" | "r7_w.csv" => list(k12, 25..=47),
            "r8_h.csv" | "r7_h.csv" => list(&["F1"], 1..=47),
            _ => panic!("unexpected file {name}"),
        }
    }

    /// 取得した (時点, 版, 区分) を記載順に返す。replaced の内容だけを差し替える。
    fn fetched(status: Status, replaced: &[(&str, String)]) -> Result<Vec<[String; 3]>> {
        let replaced: Vec<(String, String)> =
            replaced.iter().map(|(name, body)| (name.to_string(), body.clone())).collect();
        let fetch = move |url: &str| {
            let name = url.rsplit('/').next().unwrap();
            let body =
                replaced.iter().find(|(key, _)| key == name).map_or_else(|| body(name), |(_, body)| body.clone());
            Ok(Response { body: body.into_bytes(), ..Default::default() })
        };
        let directory = tempfile::tempdir()?;
        let output = directory.path().join("codes");
        let result = download(&fetch, &output, status);
        assert_eq!(output.exists(), result.is_ok(), "a rejected release must leave no files");
        result?;
        let mut manifest = csv::Reader::from_path(output.join("manifest.csv"))?;
        manifest.records().map(|row| row.map(|row| [0, 1, 2].map(|i| row[i].to_owned())).map_err(Into::into)).collect()
    }

    fn rows(expected: &[(&str, &str, &str)]) -> Vec<[String; 3]> {
        expected.iter().map(|(a, b, c)| [a.to_string(), b.to_string(), c.to_string()]).collect()
    }

    #[test]
    fn confirmed_release_keeps_every_higher_education_list() {
        assert_eq!(
            fetched(Status::Confirmed, &[]).unwrap(),
            rows(&[
                ("2026-05-01", "provisional", "higher"),
                ("2025-05-01", "confirmed", "k12"),
                ("2025-05-01", "confirmed", "k12"),
                ("2025-05-01", "confirmed", "higher"),
            ])
        );
    }

    #[test]
    fn provisional_release_keeps_all_its_parts_and_the_confirmed_years() {
        let found = fetched(Status::Provisional, &[]).unwrap();
        let coverage: Vec<_> = found.iter().map(|row| (row[0].as_str(), row[2].as_str())).collect();
        assert_eq!(coverage[..4], ["k12", "k12", "higher", "k12"].map(|coverage| ("2026-05-01", coverage)));
        assert_eq!(coverage[4..], ["k12", "k12", "higher"].map(|coverage| ("2025-05-01", coverage)));
    }

    #[test]
    fn only_the_selected_release_of_one_year_is_read() {
        let page = PAGE.replace("令和7年5月1日時点（確定版）", "令和8年5月1日時点（確定版）");
        let found = fetched(Status::Provisional, &[("mext_01087.html", page)]).unwrap();
        assert!(found.iter().all(|row| row[1] == "provisional"));
    }

    #[test]
    fn incomplete_or_overlapping_releases_are_rejected() {
        let error = |file: &str, body: String| fetched(Status::Confirmed, &[(file, body)]).unwrap_err().to_string();
        assert!(error("r7_w.csv", list(&["D1", "H1"], 25..=46)).contains("47"));
        assert!(error("r7_w.csv", list(&["D1", "H1"], 24..=47)).contains("duplicate"));
        assert!(error("r7_w.csv", list(&["D1"], 25..=47)).contains("H1"));
    }
}
