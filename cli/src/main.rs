//! 文部科学省の公開資料を取得し、教育機関・学部・学科の CSV へ変換する。
//!
//! 作業ディレクトリの `data/raw` に原本と manifest を置き、`data/csv` へ書く。

mod academic_field;
mod excel_sources;
mod history;
mod http;
mod model;
mod school_code_sources;
mod school_codes;
mod workbook;

use std::path::Path;

use anyhow::Result;
use clap::{Parser, Subcommand};

use crate::model::{Table, write_csv};
use crate::school_code_sources::Status;

const EXCELS: &str = "data/raw/mext_excels";
const SCHOOL_CODES: &str = "data/raw/mext_school_codes";
const OUTPUT: &str = "data/csv";

/// 文部科学省の公開資料から、日本の教育機関・学部・学科の CSV を作る
#[derive(Parser)]
#[command(version)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// 公開資料を data/raw へ取得する
    Fetch {
        /// 大学・短期大学・高等専門学校の一覧を、最新年度だけでなく公開中の全年度分取得する
        #[arg(long)]
        all_years: bool,
        /// 学校コード一覧の版 (確定版または暫定版)
        #[arg(long, value_enum, default_value_t = Status::Confirmed)]
        status: Status,
    },
    /// 取得済みの資料を data/csv へ変換する
    Build,
}

fn main() -> Result<()> {
    match Cli::parse().command {
        Command::Fetch { all_years, status } => {
            excel_sources::download(&http::get, Path::new(EXCELS), all_years)?;
            school_code_sources::download(&http::get, Path::new(SCHOOL_CODES), status)
        }
        Command::Build => build(Path::new(OUTPUT)),
    }
}

fn build(output: &Path) -> Result<()> {
    let (workbooks, schools) = rayon::join(
        || workbook::build(&Path::new(EXCELS).join("manifest.csv")),
        || school_codes::build(&Path::new(SCHOOL_CODES).join("manifest.csv")),
    );
    let (workbooks, schools) = (workbooks?, schools?);
    let mut latest: Table = workbooks.latest;
    latest.extend(schools.latest);
    latest.write(output)?;
    write_csv(&output.join("excluded_sources.csv"), &workbooks.excluded)?;
    write_csv(&output.join("school_codes.csv"), &schools.codes)?;
    workbooks.history.write(schools.history, &output.join("history"))
}
