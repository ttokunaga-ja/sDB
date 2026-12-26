# sDB

sDB は、日本の教育機関（大学・短期大学・高等専門学校・高等学校・専修学校など）を検索するページと、その元になる文部科学省の公開資料を取得・CSV 変換するプログラムを公開するリポジトリです。

**公開しているのはプログラムと文書だけです。** 取得した Excel・CSV・PDF、生成した CSV、データベースのダンプや投入 SQL、API サーバー、API キーは含みません。

- `src/`、`content/`: Cloudflare Workers で配信する検索画面と、各ページの本文
- `cli/`: 文部科学省の公開資料を取得し、CSV へ変換するコマンド `sdb`（Rust）
- `scripts/`: 画面のビルド・検査用スクリプト
- `docs/`: API、データ処理、出典表示などの文書

sDB の API が返すデータも、取得から CSV への変換まではこの `sdb` で処理しています。その後の恒久 ID との照合、検索用の読み・ローマ字の生成、データベースへの反映、API サーバー、API キーの発行は、このリポジトリの外で運用しています。

## API

`https://sdb.api.takumi-tokunaga.com` で教育機関・学部・学科の情報を提供しています。利用には API キーが必要です。

- `year` を省略すると最新のデータを、`year=2022` のように指定するとその年度に公表された内容を返します。指定できる年度は `GET /v1/fiscal-years` で学校種別ごとに確認できます。
- 文部科学省の学校コード（`schoolCode`）でも教育機関を検索できます。
- 教育機関の `publicId` は改称しても変わりません。廃止された教育機関・学部・学科も `publicId` を指定すれば `deletedAt` 付きで取得できます。

検索画面は常に最新のデータを使います。詳しい仕様は [API ドキュメント](content/ja/api.md)（[英語版](docs/API.md)）を参照してください。

## 検索画面

React と MUI で作り、Cloudflare Workers で配信しています。`/` は検索フォームだけのページで、説明は次のページに分けています。

- `/overview/`: 概要と使い方
- `/api/`: API ドキュメント
- `/notices/`: 出典と注意事項

手元で動かすには次を実行し、`http://localhost:5173` を開きます。接続先の API は常に `https://sdb.api.takumi-tokunaga.com` です。

```bash
npm install
make frontend-serve
```

検索するには、発行済みの API キーを画面に入力します。キーは `X-API-Key` ヘッダーで送信し、表示中のページのメモリにだけ保持します。ブラウザーの保存領域には書き込まず、ページを移動すると消えます。キーを持っていない場合は、[ポートフォリオの Contact ページ](https://takumi-tokunaga.com/contact/)から取得できます。

### 環境変数

Firebase と AuthAPI の変数を設定すると、Google ログインで API キーを発行して入力するボタンが表示されます。手元では `.env.local` に、本番のビルドでは同じ名前の GitHub リポジトリ変数に設定します。

- `VITE_AUTHAPI_URL`
- `VITE_FIREBASE_API_KEY`
- `VITE_FIREBASE_AUTH_DOMAIN`
- `VITE_FIREBASE_PROJECT_ID`
- `VITE_FIREBASE_APP_ID`
- `VITE_FIREBASE_STORAGE_BUCKET`（任意）
- `VITE_FIREBASE_MESSAGING_SENDER_ID`（任意）

Cloudflare にはビルド済みの `dist` を送るため、Cloudflare Workers 側の環境変数だけを設定しても反映されません。

### ページ本文の編集

説明ページの本文は Markdown で管理しています。編集後に `npm run build` を実行すると反映されます。

- `content/ja/overview.md`: 概要と使い方
- `content/ja/api.md`: API ドキュメント
- `content/ja/notices.md`: 出典、加工内容、規約リンク、免責事項
- `content/en/`: 上記 3 ページの英語版

`docs/API.md` は、リポジトリで読むための英語の API ドキュメントです。`content/en/api.md` と内容を揃えてください。

## データの取得と CSV 変換

Rust で書いたコマンド `sdb` が、文部科学省の公開資料を取得して CSV に変換します。macOS・Linux（x64）・Windows（x64）用の実行ファイルを [Releases](https://github.com/ttokunaga-ja/sDB/releases) で配布しています。Rust の安定版があれば、ソースからも導入できます。

```bash
cargo install --locked --git https://github.com/ttokunaga-ja/sDB sdb
```

```bash
sdb fetch   # 公開資料を data/raw へ取得
sdb build   # data/csv へ変換（通信なし）
```

- `sdb fetch --all-years`: 大学などの一覧を、最新年度だけでなく公開中の全年度分取得します。
- `sdb fetch --status provisional`: 学校コード一覧の確定版の代わりに、最新の暫定版を使います。

入出力はどちらも、実行したディレクトリの `data/` です。`data/csv/` には次のファイルができます。

- `institutions.csv` / `faculties.csv` / `departments.csv`: 学校種別ごとの最新年度の教育機関・学部・学科
- `institution_prefectures.csv`: 教育機関の拠点がある都道府県
- `history/`: 取得した全年度の教育機関・学部・学科
- `school_codes.csv`: 各時点の学校コード、廃止年月日、移行先

対象は、文部科学省が公開している大学・短期大学・高等専門学校の一覧と、学校コード一覧（高等学校・専修学校など）です。高等学校の学科は資料に含まれないため、学校名から推定しています。学問分野も名称からの推定です。

リポジトリを取得した場合は、`make data-fetch` と `make data` でも同じ処理を実行できます。

取得したファイルと生成した CSV は Git の対象になりません。`data/`、`*.csv`、`*.xlsx`、`*.xls`、`*.pdf`、`*.sql` はコミットしないでください。

`sdb` は改称を追跡しないため、生成される `public_id` は sDB API の `publicId` と異なる場合があります。出力の詳細と制約は[データ処理の文書](docs/DATA_PIPELINE.md)（英語）を参照してください。

## 検証

```bash
make check               # 画面のビルドと、データ処理の検査・テスト（取得済みファイルは不要）
npm run lint
npm run typecheck
npm run test             # Playwright と axe によるアクセシビリティ検査
npm run lighthouse:a11y
```

方針は[アクセシビリティ](docs/accessibility.md)と[描画方式](docs/rendering-strategy.md)（いずれも英語）にまとめています。

## デプロイ

`master` へ push すると、GitHub Actions が検証とビルドを行い、Cloudflare Workers へ配信します。再配信は `gh workflow run deploy.yml --ref master` で行います。

`sdb` コマンドは、`cli/Cargo.toml` の版と同じタグ（`v0.1.0` など）を push すると、実行ファイルを作って Releases に公開します。

- Workers のプロジェクト: `sdb`
- 公開先: `https://sdb.takumi-tokunaga.com`
- 配信するディレクトリ: `dist`（`npm run build` で生成）

GitHub の `production` 環境に、次の Secret が必要です。

- `CLOUDFLARE_ACCOUNT_ID`
- `CLOUDFLARE_API_TOKEN`

ビルド時に、各ページを静的な HTML として書き出し、公開ページの一覧から `robots.txt` と `sitemap.xml` を生成します。`/sources/` は `/notices/` の別名で、サイトマップには含めません。キャッシュは `public/_headers` で制御します。

### 広告

リポジトリ変数 `VITE_ADSENSE_SLOT` に発行済みの広告ユニット ID を記録しています。設定しても検索フォームの下に非表示で置くだけで、検索画面では広告や同意管理のスクリプトを読み込みません。広告を配信する場合は、API キーや検索フォームに触れない別の公開ページを使い、サイトの承認と同意管理の動作を確認してください。

## ライセンス

プログラムと文書は [MIT License](LICENSE) で公開しています。文部科学省の資料と、それを加工したデータには、次の利用条件が適用されます。

## 出典と利用条件

このリポジトリは、文部科学省の Excel・PDF・CSV も、それを加工した CSV も再配布しません。API を運用する場合や加工したデータを公開する場合は、出典と加工した旨を表示し、文部科学省の公式サービスや公式データと誤解されないようにしてください。

> 出典: 文部科学省公開資料を加工して作成

文部科学省のウェブサイトの内容は、出典の記載や、編集・加工した旨の表示などの条件のもとで、複製・公衆送信・翻案や商用利用ができるとされています。利用前に最新の規約を確認してください。

- [文部科学省ウェブサイト利用規約](https://www.mext.go.jp/b_menu/1351168.htm)
- [文部科学省ウェブサイト利用規約 別記](https://www.mext.go.jp/b_menu/1366610.htm)
- [文部科学省 学校コード](https://www.mext.go.jp/b_menu/toukei/mext_01087.html)

表示する文言の例は [Notices](docs/NOTICES.md)（英語）にあります。

## 免責事項

sDB は文部科学省と提携・承認・運営の関係にありません。プログラムと検索画面は、処理を再現できるようにする目的で公開しています。生成されるデータには、解析の誤り、古い情報、推定による分類、最新の公式資料との差異が含まれる可能性があります。このリポジトリは法的助言を提供しません。
