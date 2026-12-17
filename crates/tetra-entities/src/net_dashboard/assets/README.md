# Bundled dashboard assets

- `leaflet.js`, `leaflet.css` — Leaflet 1.9.4 (https://leafletjs.com), BSD-2-Clause,
  pinned and vendored so the LST/LIP location map works on an off-grid station with
  no internet. Served by the dashboard at `/assets/leaflet.js` and `/assets/leaflet.css`.
  Upstream: https://unpkg.com/leaflet@1.9.4/dist/
- `brand-mark.png` — TETRA Voxcaster servo-skull, served at `/assets/brand-mark.png`
  (public, so the login page can show it before a session exists).
