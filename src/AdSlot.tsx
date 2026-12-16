import Box from "@mui/material/Box";
import { useEffect, useRef } from "react";

const slot = import.meta.env.VITE_ADSENSE_SLOT?.trim();
const client = "ca-pub-7697644211260095";

export function AdSlot() {
  const unit = useRef<HTMLModElement>(null);
  useEffect(() => {
    if (!unit.current || unit.current.dataset.requested) return;
    unit.current.dataset.requested = "true";
    if (
      !document.querySelector(
        'script[src^="https://pagead2.googlesyndication.com/pagead/js/adsbygoogle.js"]',
      )
    ) {
      const script = document.createElement("script");
      script.async = true;
      script.crossOrigin = "anonymous";
      script.src = `https://pagead2.googlesyndication.com/pagead/js/adsbygoogle.js?client=${client}`;
      document.head.appendChild(script);
    }
    const target = window as Window & { adsbygoogle?: object[] };
    (target.adsbygoogle ??= []).push({});
  }, []);

  if (!slot || !/^\d{10}$/.test(slot)) return null;
  return (
    <Box
      component="ins"
      ref={unit}
      className="adsbygoogle"
      aria-label="広告"
      sx={{
        display: "block",
        mt: 6,
        mx: "auto",
        textAlign: "center",
        width: "100%",
        "& iframe": { display: "block", mx: "auto" },
        '&[data-ad-status="unfilled"]': { display: "none !important" },
      }}
      data-ad-client={client}
      data-ad-slot={slot}
      data-ad-format="horizontal"
      data-full-width-responsive="true"
    />
  );
}
