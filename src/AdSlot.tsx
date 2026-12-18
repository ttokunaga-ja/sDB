const slot = import.meta.env.VITE_ADSENSE_SLOT?.trim();

export function AdSlot() {
  if (!slot || !/^\d{10}$/.test(slot)) return null;
  return <ins hidden data-ad-slot={slot} />;
}
