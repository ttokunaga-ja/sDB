export const site = "https://sdb.takumi-tokunaga.com";
export const searchDescription =
  "文部科学省の公開資料をもとに、日本の学校・大学を都道府県や学校名で検索し、学部・研究科・学科を調べられます。";
export function metadata(
  route: string,
  name: string,
  description: string,
  inLanguage = "ja",
) {
  return {
    "@context": "https://schema.org",
    "@type":
      route === "/"
        ? "WebApplication"
        : route === "/api/"
          ? "TechArticle"
          : "WebPage",
    name,
    description,
    url: site + route,
    inLanguage,
  };
}
